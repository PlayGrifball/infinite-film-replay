//! The ball while nobody has it: its way through the air and over the floor, and who struck it out of the air.
//!
//! Everything here works on plain numbers, so it is tested without a film.

use crate::tracks::{GLIDE_TICKS, POSITION_UNIT};
use serde::Serialize;

pub type Vector = [f64; 3];

/// Where the ball was at a tick, in feet, and how it went, in feet a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub tick: u32,
    pub at: Vector,
    pub going: Option<Vector>,
}

/// A path in columns, as a life's: `t` ticks, and `x`, `y`, `z` steps of `units.position`, each column its first value
/// and then each change from the one before. Between two entries the ball goes straight; after the last it lies.
#[derive(Serialize, Debug, Default, PartialEq)]
pub struct Path {
    pub t: Vec<i64>,
    pub x: Vec<i64>,
    pub y: Vec<i64>,
    pub z: Vec<i64>,
}

/// A place this near (feet) the straight line between two others needs no entry of its own.
const STRAIGHT: f64 = 0.1;

fn between(a: &Moment, b: &Moment, tick: u32) -> Vector {
    let share = f64::from(tick - a.tick) / f64::from((b.tick - a.tick).max(1));
    [0, 1, 2].map(|k| a.at[k] + (b.at[k] - a.at[k]) * share)
}

fn far(a: Vector, b: Vector) -> f64 {
    length([0, 1, 2].map(|k| a[k] - b[k]))
}

fn length(v: Vector) -> f64 {
    dot(v, v).sqrt()
}

fn dot(a: Vector, b: Vector) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The path of a ball whose `moments` these are. The film says nothing while it lies, so a gap longer than a moving
/// thing leaves is one in which it stayed where it was.
pub fn path(moments: &[Moment]) -> Path {
    let mut whole: Vec<Moment> = Vec::with_capacity(moments.len());
    for m in moments {
        if let Some(last) = whole.last().copied() {
            if m.tick <= last.tick {
                continue;
            }
            if m.tick - last.tick > GLIDE_TICKS {
                whole.push(Moment { tick: m.tick - 1, ..last });
            }
        }
        whole.push(*m);
    }
    let mut kept: Vec<Moment> = Vec::new();
    let mut from = 0;
    while from < whole.len() {
        kept.push(whole[from]);
        let mut to = from + 1;
        while to + 1 < whole.len()
            && whole[from + 1..=to]
                .iter()
                .all(|m| far(m.at, between(&whole[from], &whole[to + 1], m.tick)) <= STRAIGHT)
        {
            to += 1;
        }
        from = to;
    }
    let steps = |of: &dyn Fn(&Moment) -> i64| {
        let mut before = 0;
        kept.iter().map(|m| of(m) - std::mem::replace(&mut before, of(m))).collect()
    };
    let axis = |k: usize| move |m: &Moment| (m.at[k] / POSITION_UNIT).round() as i64;
    Path {
        t: steps(&|m| i64::from(m.tick)),
        x: steps(&axis(0)),
        y: steps(&axis(1)),
        z: steps(&axis(2)),
    }
}

/// How the ball is turned from tick to tick: `t` as a path's, and for each four whole numbers in a row, a thousand times
/// the x, y, z and w of the quaternion that turns the ball's own axes (x its forward, z its up) to the film's. Between
/// two entries it turns evenly, the shorter way; after the last it lies.
#[derive(Serialize, Debug, Default, PartialEq)]
pub struct Turns {
    pub t: Vec<i64>,
    pub q: Vec<i64>,
}

type Quaternion = [f64; 4];
/// A turn this near (degrees) the even one between two others needs no entry of its own.
const EVEN: f64 = 3.0;
/// No two entries are further apart than this (degrees): near half a turn there is no shorter way.
const FURTHEST_TURN: f64 = 105.0;

/// The turn that takes the axes x and z to these unit vectors.
fn turn_to([forward, up]: [Vector; 2]) -> Quaternion {
    let side = [
        up[1] * forward[2] - up[2] * forward[1],
        up[2] * forward[0] - up[0] * forward[2],
        up[0] * forward[1] - up[1] * forward[0],
    ];
    // The matrix's columns are the three
    let m = |row: usize, column: usize| [forward, side, up][column][row];
    let size = |a: f64, b: f64, c: f64| (1.0 + a + b + c).max(0.0).sqrt() / 2.0;
    let (x, y, z) = (m(0, 0), m(1, 1), m(2, 2));
    let q = [
        size(x, -y, -z).copysign(m(2, 1) - m(1, 2)),
        size(-x, y, -z).copysign(m(0, 2) - m(2, 0)),
        size(-x, -y, z).copysign(m(1, 0) - m(0, 1)),
        size(x, y, z),
    ];
    let long = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    q.map(|v| v / long)
}

/// The angle between two turns, in degrees.
fn apart(a: Quaternion, b: Quaternion) -> f64 {
    let along: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    2.0 * along.abs().min(1.0).acos().to_degrees()
}

/// The turn a share of the shorter way from one to another.
fn evenly(a: Quaternion, b: Quaternion, share: f64) -> Quaternion {
    let along: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let (b, angle) = (b.map(|v| v * along.signum()), along.abs().min(1.0).acos());
    if angle < 1e-4 {
        return b;
    }
    let (from, to) = (((1.0 - share) * angle).sin() / angle.sin(), (share * angle).sin() / angle.sin());
    [0, 1, 2, 3].map(|k| a[k] * from + b[k] * to)
}

/// The turns of a ball whose forward and up axes these were at each tick, in order.
pub fn turns(told: &[(u32, [Vector; 2])]) -> Turns {
    let mut whole: Vec<(u32, Quaternion)> = Vec::with_capacity(told.len());
    for &(tick, axes) in told {
        if let Some(&(last, lay)) = whole.last() {
            if tick <= last {
                continue;
            }
            if tick - last > GLIDE_TICKS {
                whole.push((tick - 1, lay));
            }
        }
        whole.push((tick, turn_to(axes)));
    }
    let mut out = Turns::default();
    let (mut from, mut before) = (0, 0);
    while from < whole.len() {
        let (tick, turn) = whole[from];
        out.t.push(i64::from(tick) - before);
        before = i64::from(tick);
        out.q.extend(turn.map(|v| (v * 1000.0).round() as i64));
        let mut to = from + 1;
        while to + 1 < whole.len() && apart(turn, whole[to + 1].1) < FURTHEST_TURN && {
            let (last, end) = whole[to + 1];
            whole[from + 1..=to]
                .iter()
                .all(|&(at, q)| apart(q, evenly(turn, end, f64::from(at - tick) / f64::from(last - tick))) <= EVEN)
        } {
            to += 1;
        }
        from = to;
    }
    out
}

/// A swing of a hammer: when, and by whom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swing {
    pub tick: u32,
    pub player: u32,
}

/// Where a player stands and which way they aim (a unit vector).
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    pub at: Vector,
    pub aim: Vector,
}

/// The ball struck out of the air: when it was sent off, by whom, and how fast it flew until then (feet a second).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    pub tick: u32,
    pub player: u32,
    pub speed: f64,
}

/// The mode's own script (Grifball's Forge nodes): a hammer swung at a loose ball within this many feet of its bearer
/// and this many degrees of their aim, which flies at 30 feet a second or more, sends it off along the aim,
/// `(REACH_SPEED - distance) * SCALE` feet a second faster than it flew.
const REACH: f64 = 28.0;
const CONE: f64 = 50.0;
const REACH_SPEED: f64 = 75.0;
const SCALE: f64 = 1.25 * 1.05;
/// The ball is sent off as the hammer's blast lands, this many ticks after the swing. MEASURED on 24 of them in 17
/// matches: 35 or 36.
const AFTER: std::ops::RangeInclusive<u32> = 34..=38;
/// What the film's places may be off by: a tick of a fast ball's flight.
const REACH_SLACK: f64 = 1.5;
const CONE_SLACK: f64 = 3.0;
/// How far what the ball was given may be from what the script gives, in feet a second. MEASURED: 2 to 5 for every ball
/// that flew at 60 or more. A wall, or the blast's own push (some 35), gives something else.
const OFF_BY: f64 = 12.0;
/// Two speeds told further apart than this many ticks say nothing of what happened at once.
const TOLD_WITHIN: u32 = 4;

/// Finds where the script sent a flying ball off: its speed changes at once by just what the script gives, as the blast
/// of a swing lands that had it in reach. `stance` tells how a player stands at a tick.
pub fn strikes(moments: &[Moment], swings: &[Swing], stance: impl Fn(u32, u32) -> Option<Stance>) -> Vec<Strike> {
    let mut out = Vec::new();
    // The film says how fast it goes every other tick or so
    let told: Vec<&Moment> = moments.iter().filter(|m| m.going.is_some()).collect();
    for pair in told.windows(2) {
        let (before, now) = (pair[0], pair[1]);
        let (Some(was), Some(is)) = (before.going, now.going) else {
            continue;
        };
        if now.tick - before.tick > TOLD_WITHIN {
            continue;
        }
        let given = [0, 1, 2].map(|k| is[k] - was[k]);
        let off_by = |s: &Swing| {
            let who = stance(s.player, now.tick)?;
            let to = [0, 1, 2].map(|k| before.at[k] - who.at[k]);
            let distance = length(to);
            let aside = (dot(to, who.aim) / distance.max(1e-6)).clamp(-1.0, 1.0).acos().to_degrees();
            let gives = (REACH_SPEED - distance) * SCALE;
            let off = length([0, 1, 2].map(|k| given[k] - who.aim[k] * gives));
            (distance <= REACH + REACH_SLACK && aside <= CONE + CONE_SLACK && off <= OFF_BY).then_some((off, s.player))
        };
        let best = swings
            .iter()
            .filter(|s| s.tick <= now.tick && AFTER.contains(&(now.tick - s.tick)))
            .filter_map(off_by)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, player)) = best {
            out.push(Strike {
                tick: now.tick,
                player,
                speed: length(was),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(tick: u32, at: Vector, going: Vector) -> Moment {
        Moment {
            tick,
            at,
            going: Some(going),
        }
    }

    #[test]
    fn a_path_keeps_its_corners_and_leaves_out_what_lies_on_the_way() {
        // Ahead for 10 ticks at a foot a tick, then up
        let moments: Vec<Moment> = (0..=20)
            .map(|t| at(100 + t, [f64::from(t.min(10)), 0.0, f64::from(t.saturating_sub(10))], [0.0; 3]))
            .collect();

        let path = path(&moments);

        assert_eq!((path.t, path.x, path.z), (vec![100, 10, 10], vec![0, 200, 0], vec![0, 0, 200]));
        assert_eq!(path.y, vec![0, 0, 0]);
    }

    #[test]
    fn a_ball_that_turns_evenly_needs_an_entry_each_hundred_degrees_or_so() {
        // 10 degrees a tick about the film's up
        let spun: Vec<(u32, [Vector; 2])> = (0..=20)
            .map(|k| {
                let (s, c) = (f64::from(k) * 10.0).to_radians().sin_cos();
                (50 + k, [[c, s, 0.0], [0.0, 0.0, 1.0]])
            })
            .collect();

        let turns = turns(&spun);

        assert_eq!(turns.t, vec![50, 10, 10]);
        assert_eq!(turns.q[..4], [0, 0, 0, 1000]);
        // 100 degrees: the sine and cosine of half of it
        assert_eq!(turns.q[4..8], [0, 0, 766, 643]);
    }

    #[test]
    fn a_turn_takes_the_balls_own_axes_to_the_films() {
        for axes in [
            [[0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]],
            [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            [[0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
        ] {
            let [x, y, z, w] = turn_to(axes);
            // The quaternion's own first and third columns
            let forward = [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)];
            let up = [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)];
            assert!(far(forward, axes[0]) < 1e-9 && far(up, axes[1]) < 1e-9, "{axes:?}");
        }
        assert_eq!(turns(&[]), Turns::default());
        // It lay turned one way until it was pushed
        let lay = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        assert_eq!(turns(&[(5, lay), (90, [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])]).t, vec![5, 84, 1]);
    }

    #[test]
    fn a_ball_that_lay_and_was_pushed_stays_until_it_is() {
        let moments = [at(10, [1.0, 2.0, 0.0], [0.0; 3]), at(100, [2.0, 2.0, 0.0], [0.0; 3])];

        assert_eq!(path(&moments).t, vec![10, 89, 1]);
        assert_eq!(path(&moments).x, vec![20, 0, 20]);
        assert_eq!(path(&[]), Path::default());
    }

    /// A ball that flies at `speed` toward a player at the origin who aims along +x, and is sent back at tick 136, 15 feet away.
    fn thrown_back(speed: f64, given: Vector) -> Vec<Moment> {
        (100..=140)
            .map(|t| {
                let toward = f64::from(135 - t.min(135)) / 60.0 * speed;
                let going = if t < 136 {
                    [-speed, 0.0, 0.0]
                } else {
                    [given[0] - speed, given[1], given[2]]
                };
                at(t, [15.0 + toward, 0.0, 0.0], going)
            })
            .collect()
    }
    const SWING: [Swing; 1] = [Swing { tick: 100, player: 4 }];
    fn ahead(_: u32, _: u32) -> Option<Stance> {
        Some(Stance {
            at: [0.0; 3],
            aim: [1.0, 0.0, 0.0],
        })
    }

    #[test]
    fn a_ball_sent_off_as_the_script_does_was_struck_at_the_speed_it_flew() {
        let found = strikes(&thrown_back(80.0, [76.0, 3.0, 0.0]), &SWING, ahead);

        assert_eq!(
            found,
            vec![Strike {
                tick: 136,
                player: 4,
                speed: 80.0
            }]
        );
    }

    #[test]
    fn a_ball_whose_speed_is_told_every_other_tick_is_found_as_well() {
        let every_other: Vec<Moment> = thrown_back(80.0, [76.0, 0.0, 0.0])
            .into_iter()
            .map(|m| Moment {
                going: m.going.filter(|_| m.tick % 2 == 1),
                ..m
            })
            .collect();

        assert_eq!(strikes(&every_other, &SWING, ahead).len(), 1);
    }

    #[test]
    fn a_blow_alone_a_bounce_and_a_ball_out_of_reach_are_none() {
        // The hammer's own push
        assert!(strikes(&thrown_back(20.0, [35.0, 0.0, 0.0]), &SWING, ahead).is_empty());
        // Nobody swung lately
        assert!(strikes(&thrown_back(80.0, [76.0, 0.0, 0.0]), &[Swing { tick: 60, player: 4 }], ahead).is_empty());
        // Off to a side, as a wall sends it
        assert!(strikes(&thrown_back(80.0, [76.0, 40.0, 0.0]), &SWING, ahead).is_empty());
        // Too far away, behind the one who swung, or one who is not there
        let away = |_, _| {
            Some(Stance {
                at: [-16.0, 0.0, 0.0],
                aim: [1.0, 0.0, 0.0],
            })
        };
        assert!(strikes(&thrown_back(80.0, [76.0, 0.0, 0.0]), &SWING, away).is_empty());
        let behind = |_, _| {
            Some(Stance {
                at: [29.0, 0.0, 0.0],
                aim: [1.0, 0.0, 0.0],
            })
        };
        assert!(strikes(&thrown_back(80.0, [76.0, 0.0, 0.0]), &SWING, behind).is_empty());
        assert!(strikes(&thrown_back(80.0, [76.0, 0.0, 0.0]), &SWING, |_, _| None).is_empty());
    }

    #[test]
    fn a_ball_the_film_says_no_speed_of_was_not_struck() {
        let silent: Vec<Moment> = thrown_back(80.0, [76.0, 0.0, 0.0])
            .into_iter()
            .map(|m| Moment { going: None, ..m })
            .collect();
        assert!(strikes(&silent, &SWING, ahead).is_empty());
    }
}
