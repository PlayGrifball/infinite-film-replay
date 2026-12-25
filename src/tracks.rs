//! Cleans one life's samples and packs them into columns.
//!
//! Everything here works on plain numbers, so it is tested without a film.

use serde::Serialize;
use std::collections::HashMap;

/// One reading of where a player is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub tick: u32,
    pub x: f64,
    pub y: f64,
    pub z: Option<f64>,
    pub yaw: Option<f64>,
    pub pitch: Option<f64>,
    pub health: Option<f64>,
    pub shield: Option<f64>,
}

/// World units (feet) per position step in a replay file.
pub const POSITION_UNIT: f64 = 0.05;
/// Radians per angle step in a replay file.
pub const ANGLE_UNIT: f64 = 0.005;
/// The longest a moving player goes without a sample. A longer gap means the
/// player stood still, so the sample before it is always kept.
pub const GLIDE_TICKS: u32 = 6;

/// Two readings this close (feet) are the same reading.
const SAME_SPOT: f64 = 0.3;
/// What a reading that copies another player's costs against one that doesn't.
const COPY_PENALTY: f64 = 1.0e6;

/// Where every life's unambiguous samples are, by tick, to spot a sample that
/// is really another life's.
#[derive(Default)]
pub struct Others {
    by_tick: HashMap<u32, Vec<(usize, f64, f64)>>,
}

impl Others {
    /// Indexes the samples of `lives` that are the only one on their tick.
    pub fn new(lives: &[Vec<Point>]) -> Others {
        let mut by_tick: HashMap<u32, Vec<(usize, f64, f64)>> = HashMap::new();
        for (life, points) in lives.iter().enumerate() {
            for (k, p) in points.iter().enumerate() {
                let twin = (k > 0 && points[k - 1].tick == p.tick) || points.get(k + 1).is_some_and(|n| n.tick == p.tick);
                if !twin {
                    by_tick.entry(p.tick).or_default().push((life, p.x, p.y));
                }
            }
        }
        Others { by_tick }
    }

    /// Whether another life than `life` has a sample at this spot on this tick.
    fn copies(&self, life: usize, p: &Point) -> bool {
        self.by_tick.get(&p.tick).is_some_and(|at| {
            at.iter()
                .any(|&(other, x, y)| other != life && (x - p.x).hypot(y - p.y) <= SAME_SPOT)
        })
    }
}

/// Keeps one sample a tick.
///
/// A film can hold a stretch of another player's samples inside a life: two
/// samples on the same tick, one of them a copy of the other player's own
/// track. The copy is dropped: of the samples on a tick, the one kept is the
/// one that is not another life's and lies closest to the sample kept before
/// it. Returns the samples and how many were dropped.
pub fn one_per_tick(life: usize, points: &[Point], others: &Others) -> (Vec<Point>, usize) {
    let mut groups: Vec<&[Point]> = Vec::new();
    let mut start = 0;
    for k in 1..=points.len() {
        if k == points.len() || points[k].tick != points[start].tick {
            groups.push(&points[start..k]);
            start = k;
        }
    }
    if groups.iter().all(|g| g.len() == 1) {
        return (points.to_vec(), 0);
    }

    let cost = |p: &Point, near: Option<&Point>| {
        let copy = if others.copies(life, p) { COPY_PENALTY } else { 0.0 };
        copy + near.map_or(0.0, |n| (n.x - p.x).hypot(n.y - p.y))
    };
    let pick = |group: &[Point], near: Option<&Point>| -> Point {
        *group
            .iter()
            .min_by(|a, b| cost(a, near).total_cmp(&cost(b, near)))
            .expect("a group has a sample")
    };

    // Start from a tick with one sample when there is one, and work outwards.
    let anchor = groups.iter().position(|g| g.len() == 1).unwrap_or(0);
    let mut kept: Vec<Option<Point>> = vec![None; groups.len()];
    kept[anchor] = Some(pick(groups[anchor], None));
    for k in anchor + 1..groups.len() {
        kept[k] = Some(pick(groups[k], kept[k - 1].as_ref()));
    }
    for k in (0..anchor).rev() {
        kept[k] = Some(pick(groups[k], kept[k + 1].as_ref()));
    }
    let kept: Vec<Point> = kept.into_iter().flatten().collect();
    let dropped = points.len() - kept.len();
    (kept, dropped)
}

/// When a match really starts: the tick its clock runs from.
///
/// A match can be started over in its first round, and what came before
/// counts for nothing: the scoreboard starts from zero, and Halo's match stats
/// leave it out. That is the clock stopping and running again before anything
/// is decided (`decided`: the first score, or the second round), with every
/// life of before gone. A pause gives the players their lives back.
///
/// `clock` is each change of the clock and whether it runs then, `lives` each
/// life's first and last tick, both in order. None when the clock never runs.
pub fn match_start(clock: &[(u32, bool)], decided: Option<u32>, lives: &[(u32, u32)]) -> Option<u32> {
    let mut start = None;
    let mut stopped = None;
    for &(tick, runs) in clock {
        match (runs, start, stopped) {
            (true, None, _) => start = Some(tick),
            (true, Some(_), Some(stop)) => {
                let undecided = decided.is_none_or(|d| tick + ROUND_ROWS_TICKS < d);
                let lived_on = lives.iter().any(|&(from, to)| from < stop && to >= tick);
                if !undecided || lived_on {
                    break;
                }
                start = Some(tick);
                stopped = None;
            }
            (false, Some(_), None) => stopped = Some(tick),
            _ => {}
        }
    }
    start
}

/// How far after a round's clock starts its first scoreboard row can come.
const ROUND_ROWS_TICKS: u32 = 60;

/// Gives a life with one sample a second one at `end`, where the first is.
///
/// A player who never moves after spawning sends only where they spawned, and
/// stands there until the life ends. A life a round's end cut off as it began
/// lasts a tick.
pub fn stand_until(points: &mut Vec<Point>, end: u32) {
    if let [only] = points[..] {
        points.push(Point { tick: end.max(only.tick + 1), ..only });
    }
}

/// How far (feet) past where nearly all of a film's samples lie a sample may be.
const FIELD_MARGIN: f64 = 60.0;

/// The box a film's samples are played in: where all but the outermost 1 in 200 lie on each axis, plus a
/// margin. `[min x, min y, max x, max y]`, or `None` with no samples.
pub fn field(lives: &[Vec<Point>]) -> Option<[f64; 4]> {
    let range = |get: fn(&Point) -> f64| -> Option<(f64, f64)> {
        let mut values: Vec<f64> = lives.iter().flatten().map(get).collect();
        if values.is_empty() {
            return None;
        }
        values.sort_by(f64::total_cmp);
        let cut = values.len() / 200;
        Some((values[cut] - FIELD_MARGIN, values[values.len() - 1 - cut] + FIELD_MARGIN))
    };
    let (x, y) = (range(|p| p.x)?, range(|p| p.y)?);
    Some([x.0, y.0, x.1, y.1])
}

/// Drops the samples outside `field`: a position the film never set reads as a spot far off the map. Returns
/// how many were dropped.
pub fn inside(points: &mut Vec<Point>, field: [f64; 4]) -> usize {
    let before = points.len();
    points.retain(|p| p.x >= field[0] && p.y >= field[1] && p.x <= field[2] && p.y <= field[3]);
    before - points.len()
}

/// A height this far (feet) under the film's usual one is no height at all.
const UNSET_DROP: f64 = 10.0;
/// The marker's heights lie within this (feet) of the lowest: a step or two of the film's rounding.
const UNSET_SPREAD: f64 = 0.25;

/// The height a film gives a sample it has none for: the lowest its level allows, far under the floor.
///
/// A position's height is a step count from the bottom of the level, and a sample with no height reads as step zero.
/// So the film's lowest height, when many samples share it exactly and it lies well under the usual height, is that
/// marker. Gives the height at and under which a sample has none; `None` when the film has no such value.
pub fn unset_height(lives: &[Vec<Point>]) -> Option<f64> {
    let mut heights: Vec<f64> = lives.iter().flatten().filter_map(|p| p.z).collect();
    if heights.len() < 100 {
        return None;
    }
    heights.sort_by(f64::total_cmp);
    let lowest = heights[0];
    let usual = heights[heights.len() / 2];
    let marker = lowest + UNSET_SPREAD;
    let shared = heights.iter().take_while(|&&z| z <= marker).count();
    (usual - marker > UNSET_DROP && shared * 200 >= heights.len()).then_some(marker)
}

/// Clears the heights at and under `unset` ([`unset_height`]): the film's marker for none. Returns how many.
pub fn clear_unset_heights(points: &mut [Point], unset: f64) -> usize {
    let mut cleared = 0;
    for p in points.iter_mut() {
        if p.z.is_some_and(|z| z <= unset) {
            p.z = None;
            cleared += 1;
        }
    }
    cleared
}

/// A leap this long (feet) and straight back is a misread sample, not a move.
const SPIKE: f64 = 25.0;
/// How close (feet) the samples around a spike are to each other.
const SPIKE_RETURN: f64 = 10.0;

/// Drops a sample that leaps away from the path and straight back within a few ticks: a misread position.
/// A hammer blast throws a player far too, but the player stays thrown. Returns how many were dropped.
pub fn despike(points: &mut Vec<Point>) -> usize {
    let before = points.len();
    let mut k = 1;
    while k + 1 < points.len() {
        let (a, b, c) = (points[k - 1], points[k], points[k + 1]);
        let away = (b.x - a.x).hypot(b.y - a.y);
        let back = (c.x - b.x).hypot(c.y - b.y);
        let around = (c.x - a.x).hypot(c.y - a.y);
        if away > SPIKE && back > SPIKE && around < SPIKE_RETURN && c.tick - a.tick <= 2 * GLIDE_TICKS {
            points.remove(k);
        } else {
            k += 1;
        }
    }
    before - points.len()
}

/// Drops samples after `until` (a life's samples can run on past its death).
pub fn until(points: &mut Vec<Point>, until: Option<u32>) {
    if let Some(end) = until {
        points.retain(|p| p.tick <= end);
    }
}

/// Fills in heights and angles a sample lacks from its neighbours in the life:
/// the last one before it, else the first one after it.
pub fn fill(points: &mut [Point]) {
    fn each(points: &mut [Point], get: fn(&Point) -> Option<f64>, set: fn(&mut Point, f64)) {
        let first = points.iter().find_map(get);
        let mut last = first;
        for p in points.iter_mut() {
            match get(p) {
                Some(v) => last = Some(v),
                None => {
                    if let Some(v) = last {
                        set(p, v);
                    }
                }
            }
        }
    }
    each(points, |p| p.z, |p, v| p.z = Some(v));
    each(points, |p| p.yaw, |p, v| p.yaw = Some(v));
    each(points, |p| p.pitch, |p, v| p.pitch = Some(v));
    each(points, |p| p.health, |p, v| p.health = Some(v));
    each(points, |p| p.shield, |p, v| p.shield = Some(v));
}

/// Keeps a sample every `step` ticks, plus the last one and the one before
/// every standstill, so a viewer that draws straight lines between samples
/// shows the same path.
pub fn thin(points: &[Point], step: u32) -> Vec<Point> {
    let mut out = Vec::new();
    let mut next = 0;
    for (k, p) in points.iter().enumerate() {
        let last = k + 1 == points.len();
        let before_standstill = points.get(k + 1).is_some_and(|n| n.tick - p.tick > GLIDE_TICKS);
        if p.tick >= next || last || before_standstill {
            out.push(*p);
            next = p.tick + step;
        }
    }
    out
}

/// A life's path in columns. `t`, `x`, `y` and `z` hold a first value and then
/// the change from the sample before; `yaw` and `pitch` hold each value.
#[derive(Serialize, Debug, Default, PartialEq)]
pub struct Track {
    /// Ticks (60 a second from the film's first frame).
    pub t: Vec<i64>,
    /// East-west, in [`POSITION_UNIT`] steps.
    pub x: Vec<i64>,
    /// North-south, in [`POSITION_UNIT`] steps.
    pub y: Vec<i64>,
    /// Height, in [`POSITION_UNIT`] steps. Empty when the film has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub z: Vec<i64>,
    /// Aim left-right, in [`ANGLE_UNIT`] steps from +x toward +y. Empty when the film has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub yaw: Vec<i64>,
    /// Aim up-down, in [`ANGLE_UNIT`] steps. Empty when the film has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pitch: Vec<i64>,
    /// Health and shield where they change: tick, health, shield (0 to 100).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub vitals: Vec<[i64; 3]>,
}

fn steps(value: f64, unit: f64) -> i64 {
    (value / unit).round() as i64
}

fn deltas(values: impl Iterator<Item = i64>) -> Vec<i64> {
    let mut last = 0;
    values
        .map(|v| {
            let d = v - last;
            last = v;
            d
        })
        .collect()
}

/// Packs cleaned samples into a [`Track`].
pub fn pack(points: &[Point]) -> Track {
    let all = |get: fn(&Point) -> Option<f64>| points.iter().all(|p| get(p).is_some()) && !points.is_empty();
    let column = |get: fn(&Point) -> Option<f64>, unit: f64| -> Vec<i64> {
        if all(get) {
            points.iter().map(|p| steps(get(p).unwrap_or(0.0), unit)).collect()
        } else {
            Vec::new()
        }
    };
    let mut vitals: Vec<[i64; 3]> = Vec::new();
    for p in points {
        if let (Some(h), Some(s)) = (p.health, p.shield) {
            let now = [(h * 100.0).round() as i64, (s * 100.0).round() as i64];
            if vitals.last().is_none_or(|v| v[1..] != now) {
                vitals.push([i64::from(p.tick), now[0], now[1]]);
            }
        }
    }
    Track {
        t: deltas(points.iter().map(|p| i64::from(p.tick))),
        x: deltas(points.iter().map(|p| steps(p.x, POSITION_UNIT))),
        y: deltas(points.iter().map(|p| steps(p.y, POSITION_UNIT))),
        z: deltas(column(|p| p.z, POSITION_UNIT).into_iter()),
        yaw: column(|p| p.yaw, ANGLE_UNIT),
        pitch: column(|p| p.pitch, ANGLE_UNIT),
        vitals,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(tick: u32, x: f64, y: f64) -> Point {
        Point {
            tick,
            x,
            y,
            z: None,
            yaw: None,
            pitch: None,
            health: None,
            shield: None,
        }
    }

    #[test]
    fn a_match_started_over_starts_at_its_second_start() {
        let clock = [(90, false), (1650, true), (2320, false), (3840, true), (9900, false), (10570, true)];
        let lives = [(1690, 2298), (1690, 2090), (2598, 4800), (4900, 9880)];
        assert_eq!(match_start(&clock, Some(9999), &lives), Some(3840));
    }

    #[test]
    fn a_second_round_is_not_a_match_started_over() {
        // Won, or run out of time: the second round's rows come with its start.
        let clock = [(90, false), (1650, true), (8690, false), (9354, true)];
        let lives = [(1690, 8680), (9171, 9771)];
        assert_eq!(match_start(&clock, Some(8640), &lives), Some(1650));
        assert_eq!(match_start(&clock, Some(9356), &lives), Some(1650));
    }

    #[test]
    fn a_pause_is_not_a_match_started_over() {
        let clock = [(1650, true), (2320, false), (3840, true)];
        assert_eq!(match_start(&clock, None, &[(1690, 4000)]), Some(1650));
        assert_eq!(match_start(&[(90, false)], None, &[]), None);
    }

    #[test]
    fn a_player_who_never_moves_stands_until_the_life_ends() {
        let mut points = vec![at(100, 5.0, 6.0)];
        stand_until(&mut points, 400);
        assert_eq!(points, [at(100, 5.0, 6.0), at(400, 5.0, 6.0)]);
    }

    #[test]
    fn a_life_cut_off_as_it_began_lasts_a_tick() {
        let mut points = vec![at(400, 5.0, 6.0)];
        stand_until(&mut points, 400);
        assert_eq!(points, [at(400, 5.0, 6.0), at(401, 5.0, 6.0)]);
    }

    #[test]
    fn standing_still_changes_no_other_life() {
        let mut moving = vec![at(100, 0.0, 0.0), at(103, 1.0, 0.0)];
        stand_until(&mut moving, 400);
        assert_eq!(moving.len(), 2);
        let mut none = Vec::new();
        stand_until(&mut none, 400);
        assert!(none.is_empty());
    }

    #[test]
    fn a_life_with_one_sample_a_tick_is_left_alone() {
        let life = vec![at(1, 0.0, 0.0), at(2, 1.0, 0.0), at(3, 2.0, 0.0)];
        let others = Others::new(std::slice::from_ref(&life));

        let (kept, dropped) = one_per_tick(0, &life, &others);

        assert_eq!(kept, life);
        assert_eq!(dropped, 0);
    }

    #[test]
    fn another_players_samples_at_the_start_of_a_life_are_dropped() {
        // The other player walks along y = 50; this life starts with a copy of that walk on every tick.
        let other = vec![at(1, 10.0, 50.0), at(2, 11.0, 50.0), at(3, 12.0, 50.0), at(4, 13.0, 50.0)];
        let life = vec![
            at(1, 0.0, 0.0),
            at(1, 10.0, 50.0),
            at(2, 1.0, 0.0),
            at(2, 11.0, 50.0),
            at(3, 2.0, 0.0),
            at(4, 3.0, 0.0),
        ];
        let lives = vec![other, life.clone()];
        let others = Others::new(&lives);

        let (kept, dropped) = one_per_tick(1, &life, &others);

        assert_eq!(kept, vec![at(1, 0.0, 0.0), at(2, 1.0, 0.0), at(3, 2.0, 0.0), at(4, 3.0, 0.0)]);
        assert_eq!(dropped, 2);
    }

    #[test]
    fn a_copy_listed_first_on_its_tick_is_still_the_one_dropped() {
        let other = vec![at(5, 40.0, 40.0), at(6, 41.0, 40.0)];
        let life = vec![
            at(4, 0.0, 0.0),
            at(5, 40.0, 40.0),
            at(5, 1.0, 0.0),
            at(6, 41.0, 40.0),
            at(6, 2.0, 0.0),
        ];
        let lives = vec![other, life.clone()];
        let others = Others::new(&lives);

        let (kept, _) = one_per_tick(1, &life, &others);

        assert_eq!(kept, vec![at(4, 0.0, 0.0), at(5, 1.0, 0.0), at(6, 2.0, 0.0)]);
    }

    #[test]
    fn with_no_other_life_to_compare_the_sample_nearest_the_path_is_kept() {
        let life = vec![
            at(1, 0.0, 0.0),
            at(2, 1.0, 0.0),
            at(2, 30.0, 30.0),
            at(3, 2.0, 0.0),
            at(3, 31.0, 30.0),
        ];
        let others = Others::new(&[]);

        let (kept, dropped) = one_per_tick(0, &life, &others);

        assert_eq!(kept, vec![at(1, 0.0, 0.0), at(2, 1.0, 0.0), at(3, 2.0, 0.0)]);
        assert_eq!(dropped, 2);
    }

    #[test]
    fn two_players_passing_through_each_other_keep_their_own_paths() {
        // Both walk through (5, 0) on tick 3; the life must not leave on the other player's path.
        let other = vec![
            at(1, 5.0, -2.0),
            at(2, 5.0, -1.0),
            at(3, 5.0, 0.0),
            at(4, 5.0, 1.0),
            at(5, 5.0, 2.0),
        ];
        let life = vec![
            at(1, 3.0, 0.0),
            at(1, 5.0, -2.0),
            at(2, 4.0, 0.0),
            at(2, 5.0, -1.0),
            at(3, 5.0, 0.0),
            at(3, 5.0, 0.0),
            at(4, 6.0, 0.0),
            at(4, 5.0, 1.0),
            at(5, 7.0, 0.0),
            at(5, 5.0, 2.0),
        ];
        let lives = vec![other, life.clone()];
        let others = Others::new(&lives);

        let (kept, _) = one_per_tick(1, &life, &others);

        assert_eq!(
            kept.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>(),
            vec![(3.0, 0.0), (4.0, 0.0), (5.0, 0.0), (6.0, 0.0), (7.0, 0.0)]
        );
    }

    #[test]
    fn samples_far_outside_where_the_film_is_played_are_dropped() {
        // 2,000 samples across a 100 ft court, and three unset positions far away, one after another.
        let mut life: Vec<Point> = (0..2000).map(|k| at(k, f64::from(k % 100), f64::from(k % 50))).collect();
        life.extend([at(2000, 2270.0, -2309.0), at(2001, 2270.0, -2309.0), at(2002, 2270.0, -2309.0)]);
        let field = field(std::slice::from_ref(&life)).expect("the film has samples");

        let dropped = inside(&mut life, field);

        assert_eq!(dropped, 3);
        assert_eq!(life.len(), 2000);
    }

    #[test]
    fn a_film_with_no_samples_has_no_field() {
        assert_eq!(field(&[]), None);
    }

    #[test]
    fn the_height_many_samples_share_far_under_the_floor_is_the_films_marker_for_none() {
        // 900 samples on a floor at 500 ft, 80 in the air, and 60 with no height, which read as the level's bottom
        // (a few of them a rounding step lower).
        let mut life: Vec<Point> = (0..900)
            .map(|k| Point {
                z: Some(499.93),
                ..at(k, 0.0, 0.0)
            })
            .collect();
        life.extend((900..980).map(|k| Point {
            z: Some(508.0),
            ..at(k, 0.0, 0.0)
        }));
        life.extend((980..1035).map(|k| Point {
            z: Some(474.72),
            ..at(k, 0.0, 0.0)
        }));
        life.extend((1035..1040).map(|k| Point {
            z: Some(474.63),
            ..at(k, 0.0, 0.0)
        }));

        let unset = unset_height(std::slice::from_ref(&life));
        let cleared = clear_unset_heights(&mut life, unset.expect("the film has a marker"));

        assert_eq!(unset, Some(474.63 + UNSET_SPREAD));
        assert_eq!(cleared, 60);
        assert_eq!(life.iter().filter(|p| p.z.is_none()).count(), 60);
        assert_eq!(life[0].z, Some(499.93));
    }

    #[test]
    fn a_film_whose_lowest_height_is_a_real_one_has_no_marker() {
        // One player falls off the court once: a low height, but not one many samples share.
        let mut fall: Vec<Point> = (0..500)
            .map(|k| Point {
                z: Some(499.93),
                ..at(k, 0.0, 0.0)
            })
            .collect();
        fall.push(Point {
            z: Some(470.0),
            ..at(500, 0.0, 0.0)
        });
        // Everyone stands on one floor: the lowest height is the usual one.
        let flat: Vec<Point> = (0..500)
            .map(|k| Point {
                z: Some(499.93),
                ..at(k, 0.0, 0.0)
            })
            .collect();
        let few: Vec<Point> = (0..50)
            .map(|k| Point {
                z: Some(1.0),
                ..at(k, 0.0, 0.0)
            })
            .collect();

        assert_eq!(unset_height(&[fall]), None);
        assert_eq!(unset_height(&[flat]), None);
        assert_eq!(unset_height(&[few]), None, "Too few samples to tell");
        assert_eq!(unset_height(&[]), None);
    }

    #[test]
    fn a_sample_that_leaps_away_and_straight_back_is_dropped() {
        let mut life = vec![
            at(1, 0.0, 0.0),
            at(2, 1.0, 0.0),
            at(3, 900.0, -400.0),
            at(4, 2.0, 0.0),
            at(5, 3.0, 0.0),
        ];

        let dropped = despike(&mut life);

        assert_eq!(dropped, 1);
        assert_eq!(life.iter().map(|p| p.tick).collect::<Vec<_>>(), vec![1, 2, 4, 5]);
    }

    #[test]
    fn a_player_thrown_far_who_stays_there_is_kept() {
        let mut life = vec![
            at(1, 0.0, 0.0),
            at(2, 1.0, 0.0),
            at(3, 40.0, 0.0),
            at(4, 44.0, 0.0),
            at(5, 47.0, 0.0),
        ];

        assert_eq!(despike(&mut life), 0);
        assert_eq!(life.len(), 5);
    }

    #[test]
    fn samples_after_the_life_ends_are_dropped() {
        let mut life = vec![at(1, 0.0, 0.0), at(2, 1.0, 0.0), at(3, 2.0, 0.0)];

        until(&mut life, Some(2));

        assert_eq!(life.len(), 2);
    }

    #[test]
    fn a_missing_height_takes_the_one_before_it_or_the_first_after() {
        let mut life = vec![
            at(1, 0.0, 0.0),
            Point {
                z: Some(4.0),
                ..at(2, 0.0, 0.0)
            },
            at(3, 0.0, 0.0),
        ];

        fill(&mut life);

        assert_eq!(life.iter().map(|p| p.z).collect::<Vec<_>>(), vec![Some(4.0), Some(4.0), Some(4.0)]);
    }

    #[test]
    fn thinning_keeps_the_last_sample_and_the_one_before_a_standstill() {
        // Moving on ticks 0 to 4, standing still until 60, then moving to 63.
        let life: Vec<Point> = [0, 1, 2, 3, 4, 60, 61, 62, 63].iter().map(|&t| at(t, f64::from(t), 0.0)).collect();

        let kept = thin(&life, 3);

        assert_eq!(kept.iter().map(|p| p.tick).collect::<Vec<_>>(), vec![0, 3, 4, 60, 63]);
    }

    #[test]
    fn a_track_holds_a_first_value_then_changes() {
        let life = vec![
            Point {
                z: Some(10.0),
                yaw: Some(1.0),
                pitch: Some(0.0),
                health: Some(1.0),
                shield: Some(1.0),
                ..at(100, 1.0, -1.0)
            },
            Point {
                z: Some(10.5),
                yaw: Some(1.5),
                pitch: Some(0.1),
                health: Some(1.0),
                shield: Some(1.0),
                ..at(103, 2.0, -1.0)
            },
            Point {
                z: Some(10.5),
                yaw: Some(-3.0),
                pitch: Some(0.1),
                health: Some(1.0),
                shield: Some(0.25),
                ..at(106, 2.0, -3.0)
            },
        ];

        let track = pack(&life);

        assert_eq!(track.t, vec![100, 3, 3]);
        assert_eq!(track.x, vec![20, 20, 0]);
        assert_eq!(track.y, vec![-20, 0, -40]);
        assert_eq!(track.z, vec![200, 10, 0]);
        assert_eq!(track.yaw, vec![200, 300, -600]);
        assert_eq!(track.pitch, vec![0, 20, 20]);
        assert_eq!(track.vitals, vec![[100, 100, 100], [106, 100, 25]]);
    }

    #[test]
    fn a_track_leaves_out_a_column_the_film_lacks() {
        let track = pack(&[at(1, 0.0, 0.0), at(2, 1.0, 0.0)]);

        assert!(track.z.is_empty() && track.yaw.is_empty() && track.pitch.is_empty() && track.vitals.is_empty());
    }
}
