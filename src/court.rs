//! A Grifball court from its map file: where the goals, the ball and each team's spawns are.

use filmshell::map_variant::MapVariant;
use filmshell::{SpawnKind, ZoneArea, game};
use serde::Serialize;

/// The court format's version. A reader refuses a file with another one.
pub const FORMAT: u32 = 1;

/// The Forge object a team scores at.
const GOAL: &str = "Flag Delivery Plate";
/// The Forge objects the ball starts on, the first one a map has.
const BALL: [&str; 2] = ["Ball Stand", "Generic Ball"];
/// A goal's radius, in feet, when the map gives it no shape.
const GOAL_RADIUS: f64 = 5.0;

/// What a viewer draws of a court. Positions are feet, as in a replay.
#[derive(Serialize, Debug, PartialEq)]
pub struct Court {
    /// [`FORMAT`].
    pub format: u32,
    /// The level the map is built on, like `fo11_blank`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// How many objects the map has: a court built of none is an empty level.
    pub objects: usize,
    pub goals: Vec<Goal>,
    /// Where the ball starts: `[x, y, z]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ball: Option<[f64; 3]>,
    /// The spawn points a team owns.
    pub spawns: Vec<Spawn>,
}

/// A goal: the plate at a team's own end, where the other team scores.
#[derive(Serialize, Debug, PartialEq)]
pub struct Goal {
    pub team: u8,
    pub at: [f64; 3],
    pub radius: f64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Spawn {
    pub team: u8,
    pub at: [f64; 3],
    /// The match's first spawns, not the ones after a death.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub initial: bool,
}

/// One object of a map, as the court reads it.
#[derive(Clone, Debug, Default)]
pub struct Placed {
    pub name: Option<&'static str>,
    pub team: Option<u8>,
    pub at: [f64; 3],
    pub radius: Option<f64>,
    /// `Some(true)` for a spawn point of the match's first spawns, `Some(false)` for one after a death.
    pub initial_spawn: Option<bool>,
}

fn round(feet: f64) -> f64 {
    // Adding zero turns a negative zero into zero
    (feet * 100.0).round() / 100.0 + 0.0
}

fn spot(at: [f64; 3]) -> [f64; 3] {
    at.map(round)
}

/// The court among a map's objects.
pub fn court(level: Option<String>, objects: &[Placed]) -> Court {
    let mut goals: Vec<Goal> = objects
        .iter()
        .filter(|o| o.name == Some(GOAL))
        .filter_map(|o| {
            Some(Goal {
                team: o.team?,
                at: spot(o.at),
                radius: round(o.radius.unwrap_or(GOAL_RADIUS)),
            })
        })
        .collect();
    goals.sort_by_key(|g| g.team);
    let ball = BALL
        .iter()
        .find_map(|name| objects.iter().find(|o| o.name == Some(name)))
        .map(|o| spot(o.at));
    let mut spawns: Vec<Spawn> = objects
        .iter()
        .filter_map(|o| {
            Some(Spawn {
                team: o.team?,
                at: spot(o.at),
                initial: o.initial_spawn?,
            })
        })
        .collect();
    spawns.sort_by(|a, b| {
        (a.team, a.initial, a.at[1])
            .partial_cmp(&(b.team, b.initial, b.at[1]))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Court {
        format: FORMAT,
        level,
        objects: objects.len(),
        goals,
        ball,
        spawns,
    }
}

/// A map file's court.
pub fn read(map: &MapVariant) -> Court {
    let objects: Vec<Placed> = map
        .objects
        .iter()
        .map(|o| Placed {
            name: o.name(),
            team: o.team.map(|t| t.0),
            at: [o.position.x, o.position.y, o.position.z.unwrap_or(0.0)],
            radius: o.shape.as_ref().and_then(|s| match s.area {
                ZoneArea::Cylinder { radius, .. } => Some(radius),
                _ => None,
            }),
            initial_spawn: o.spawn.map(|kind| kind == SpawnKind::Initial),
        })
        .collect();
    court(game::level(map.level).map(|l| l.name.to_owned()), &objects)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &'static str, team: Option<u8>, at: [f64; 3]) -> Placed {
        Placed {
            name: Some(name),
            team,
            at,
            ..Placed::default()
        }
    }

    #[test]
    fn a_court_has_each_teams_goal_the_ball_and_the_spawns_a_team_owns() {
        let objects = [
            named("Flag Delivery Plate", Some(1), [140.0, 0.0, 499.8]),
            Placed {
                radius: Some(6.0),
                ..named("Flag Delivery Plate", Some(0), [-140.0, 0.0, 499.8])
            },
            named("Ball Stand", None, [0.0, 0.0, 499.756]),
            named("Generic Ball", None, [0.0, 0.0, 500.7]),
            Placed {
                initial_spawn: Some(false),
                ..named("Spawn Point [Respawn]", Some(1), [140.0, 20.0, 500.3])
            },
            Placed {
                initial_spawn: Some(false),
                ..named("Spawn Point [Respawn]", Some(0), [-140.0, 50.0, 500.3])
            },
            Placed {
                initial_spawn: Some(false),
                ..named("Spawn Point [Respawn]", Some(0), [-140.0, -50.0, 500.3])
            },
            // A spawn point no team owns is anybody's: not part of the court's ends
            Placed {
                initial_spawn: Some(true),
                ..named("Spawn Point [Initial]", None, [131.3, 75.4, 500.3])
            },
            named("Primitive Block", None, [10.0, 10.0, 490.0]),
        ];

        let court = court(Some("fo11_blank".into()), &objects);

        assert_eq!(court.format, FORMAT);
        assert_eq!(court.level.as_deref(), Some("fo11_blank"));
        assert_eq!(court.objects, 9);
        assert_eq!(
            court.goals,
            vec![
                Goal {
                    team: 0,
                    at: [-140.0, 0.0, 499.8],
                    radius: 6.0
                },
                Goal {
                    team: 1,
                    at: [140.0, 0.0, 499.8],
                    radius: GOAL_RADIUS
                }
            ]
        );
        assert_eq!(
            court.ball,
            Some([0.0, 0.0, 499.76]),
            "The stand, not the ball on it, rounded to hundredths"
        );
        assert_eq!(
            court.spawns.iter().map(|s| (s.team, s.at[1], s.initial)).collect::<Vec<_>>(),
            vec![(0, -50.0, false), (0, 50.0, false), (1, 20.0, false)]
        );
    }

    #[test]
    fn a_spot_just_short_of_zero_is_zero_not_minus_zero() {
        let court = court(None, &[named("Ball Stand", None, [-0.001, 0.004, -0.0])]);

        assert_eq!(serde_json::to_string(&court.ball).unwrap(), "[0.0,0.0,0.0]");
    }

    #[test]
    fn a_map_without_a_stand_starts_the_ball_where_the_ball_is() {
        let court = court(None, &[named("Generic Ball", None, [1.0, 2.0, 3.0])]);

        assert_eq!(court.ball, Some([1.0, 2.0, 3.0]));
    }

    #[test]
    fn a_map_that_is_no_court_has_no_goals_or_ball() {
        let court = court(
            None,
            &[
                named("Primitive Block", None, [0.0; 3]),
                named("Flag Delivery Plate", None, [0.0; 3]),
            ],
        );

        assert_eq!((court.goals.len(), court.ball, court.spawns.len(), court.objects), (0, None, 0, 2));
    }
}
