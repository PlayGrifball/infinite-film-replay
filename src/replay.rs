//! The replay file: what a viewer needs from a film, and nothing else.

use crate::tracks::{self, Others, Point, Track};
use filmshell::{ActionKind, Carried, Event, Film, Stat, StatOwner, TagId, Tick};
use serde::Serialize;

/// The replay format's version. A reader refuses a file with another one.
pub const FORMAT: u32 = 1;

/// A whole match, ready to draw.
#[derive(Serialize, Debug)]
pub struct Replay {
    /// [`FORMAT`].
    pub format: u32,
    /// What wrote the file, so files from an older decoder can be found and redone.
    pub decoder: Decoder,
    pub film: FilmInfo,
    pub map: Map,
    pub units: Units,
    /// The box every position lies in, in feet: `[min x, min y, min z, max x, max y, max z]`.
    pub bounds: [f64; 6],
    pub players: Vec<Player>,
    pub lives: Vec<Life>,
    pub kills: Vec<Kill>,
    pub actions: Actions,
    pub weapons: Vec<Held>,
    pub ball: Ball,
    pub score: Score,
    pub quality: Quality,
}

#[derive(Serialize, Debug)]
pub struct Decoder {
    pub tool: &'static str,
    pub version: &'static str,
    pub filmshell: &'static str,
}

#[derive(Serialize, Debug)]
pub struct FilmInfo {
    /// The game build that recorded the film.
    pub build: String,
    /// Ticks a second.
    pub tick_rate: u32,
    /// The film's last tick.
    pub end: u32,
    /// The tick the match starts on, after the intro.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub match_start: Option<u32>,
    /// The game mode's name, as the film has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct Map {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
    /// The level the map is built on, like `fo11_blank`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// How positions were placed on the map; `level_box` is exact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coordinates: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct Units {
    /// Feet per position step.
    pub position: f64,
    /// Radians per angle step.
    pub angle: f64,
}

#[derive(Serialize, Debug)]
pub struct Player {
    pub id: u8,
    /// The Xbox user id, as text (it does not fit a JavaScript number).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xuid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<u8>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bot: bool,
}

#[derive(Serialize, Debug)]
pub struct Life {
    pub player: u8,
    /// The tick the player died on; absent when the life ran to the end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub death: Option<u32>,
    #[serde(flatten)]
    pub track: Track,
}

#[derive(Serialize, Debug)]
pub struct Kill {
    pub tick: u32,
    pub victim: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub killer: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assist: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon: Option<String>,
    /// Where the victim died, in feet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub suicide: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub betrayal: bool,
}

/// What players did, each as `[tick, player]`; a melee with a lunge target is `[tick, player, target]`.
#[derive(Serialize, Debug, Default)]
pub struct Actions {
    pub jump: Vec<[u32; 2]>,
    pub melee: Vec<Vec<u32>>,
    pub thrust: Vec<[u32; 2]>,
    pub sprint: Vec<[u32; 2]>,
}

/// The weapon a player has out, from `tick` until their next entry.
#[derive(Serialize, Debug, PartialEq)]
pub struct Held {
    pub tick: u32,
    pub player: u8,
    /// The weapon's name; absent for empty hands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon: Option<String>,
}

#[derive(Serialize, Debug, Default)]
pub struct Ball {
    /// Who had the ball: `[player, first tick, last tick]`.
    pub carries: Vec<[u32; 3]>,
    /// The ball lying on the court.
    pub loose: Vec<Loose>,
}

#[derive(Serialize, Debug)]
pub struct Loose {
    pub from: u32,
    /// The tick it was picked up or removed; absent when it lay there to the end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<u32>,
    /// In feet.
    pub at: [f64; 2],
}

#[derive(Serialize, Debug, Default)]
pub struct Score {
    /// A team's score where it changes: `[tick, team, score]`.
    pub teams: Vec<[i64; 3]>,
    /// The tick each round starts on.
    pub rounds: Vec<u32>,
}

/// What the decoder had to repair or could not read.
#[derive(Serialize, Debug, Default)]
pub struct Quality {
    /// Samples dropped because they were another player's.
    pub copied_samples: usize,
    /// Lives those samples were in.
    pub copied_lives: usize,
    /// Lives with no player, left out.
    pub unowned_lives: usize,
    /// Samples as read from the film, and as written.
    pub samples_read: usize,
    pub samples_written: usize,
}

fn round(feet: f64) -> f64 {
    (feet * 100.0).round() / 100.0
}

fn name(tag: TagId) -> String {
    tag.name().map_or_else(|| format!("{:08x}", tag.get()), str::to_owned)
}

fn points(life: &filmshell::Life) -> Vec<Point> {
    life.samples
        .iter()
        .filter_map(|s| {
            let p = s.position?;
            Some(Point { tick: s.tick.get(), x: p.x, y: p.y, z: p.z, yaw: s.yaw, pitch: s.pitch, health: s.health, shield: s.shield })
        })
        .collect()
}

/// Builds a film's replay, keeping a sample every `step` ticks.
pub fn build(film: &Film, step: u32) -> Replay {
    let mut quality = Quality::default();
    let raw: Vec<Vec<Point>> = film.lives().iter().map(points).collect();
    let others = Others::new(&raw);

    let mut lives = Vec::new();
    let mut bounds = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
    for (index, life) in film.lives().iter().enumerate() {
        quality.samples_read += raw[index].len();
        let Some(player) = life.player else {
            quality.unowned_lives += 1;
            continue;
        };
        let (mut kept, copied) = tracks::one_per_tick(index, &raw[index], &others);
        if copied > 0 {
            quality.copied_samples += copied;
            quality.copied_lives += 1;
        }
        tracks::until(&mut kept, life.until.map(Tick::get));
        tracks::fill(&mut kept);
        let kept = tracks::thin(&kept, step);
        if kept.len() < 2 {
            continue;
        }
        for p in &kept {
            for (axis, v) in [Some(p.x), Some(p.y), p.z].into_iter().enumerate() {
                if let Some(v) = v {
                    bounds[axis] = bounds[axis].min(v);
                    bounds[axis + 3] = bounds[axis + 3].max(v);
                }
            }
        }
        quality.samples_written += kept.len();
        lives.push(Life { player: player.0, death: life.death.map(Tick::get), track: tracks::pack(&kept) });
    }
    for b in &mut bounds {
        *b = if b.abs() == f64::MAX { 0.0 } else { round(*b) };
    }

    let players = film
        .players()
        .iter()
        .map(|p| Player {
            id: p.id.0,
            xuid: p.xuid().map(|x| x.0.to_string()),
            name: p.name().map(str::to_owned),
            team: p.team.map(|t| t.0),
            bot: p.is_bot(),
        })
        .collect();

    let mut kills = Vec::new();
    let mut actions = Actions::default();
    for timed in film.events() {
        let tick = timed.tick.get();
        match &timed.event {
            Event::Kill(k) => kills.push(Kill {
                tick,
                victim: k.victim.0,
                killer: k.killer.map(|p| p.0),
                assist: k.assistant.map(|p| p.0),
                weapon: k.weapon.map(name),
                at: k.position.map(|p| [round(p.x), round(p.y)]),
                suicide: k.suicide,
                betrayal: k.betrayal,
            }),
            Event::Action(a) => {
                let who = u32::from(a.player.0);
                match a.kind {
                    ActionKind::Jump => actions.jump.push([tick, who]),
                    ActionKind::Thruster => actions.thrust.push([tick, who]),
                    ActionKind::Sprint => actions.sprint.push([tick, who]),
                    ActionKind::Melee { target, .. } => {
                        let mut swing = vec![tick, who];
                        swing.extend(target.map(|t| u32::from(t.0)));
                        actions.melee.push(swing);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    Replay {
        format: FORMAT,
        decoder: Decoder { tool: env!("CARGO_PKG_NAME"), version: env!("CARGO_PKG_VERSION"), filmshell: crate::FILMSHELL },
        film: FilmInfo {
            build: film.header().build.clone(),
            tick_rate: Tick::PER_SECOND,
            end: film.clock().end().get(),
            match_start: film.match_start().map(Tick::get),
            variant: film.variant().map(|v| v.name.clone()),
        },
        map: Map {
            asset_id: film.header().map_asset_id.map(|g| g.to_string()),
            version_id: film.header().map_version_id.map(|g| g.to_string()),
            level: film.level().map(|l| l.name.to_owned()),
            coordinates: film.coordinates().map(|c| format!("{:?}", c.source)),
        },
        units: Units { position: tracks::POSITION_UNIT, angle: tracks::ANGLE_UNIT },
        bounds,
        players,
        lives,
        kills,
        actions,
        weapons: held(film),
        ball: ball(film),
        score: score(film),
        quality,
    }
}

/// Every change of the weapon each player has out.
fn held(film: &Film) -> Vec<Held> {
    let mut out: Vec<Held> = Vec::new();
    for player in film.players() {
        let Some(state) = film.player_state(player.id) else { continue };
        let mut ticks: Vec<Tick> = state.held.iter().map(|h| h.tick).chain(state.weapons.iter().map(|w| w.tick)).collect();
        ticks.sort();
        ticks.dedup();
        let mut last: Option<Option<TagId>> = None;
        for tick in ticks {
            let now = state.weapon_at(tick);
            if last != Some(now) {
                out.push(Held { tick: tick.get(), player: player.id.0, weapon: now.map(name) });
                last = Some(now);
            }
        }
    }
    out.sort_by_key(|h| (h.tick, h.player));
    out
}

fn ball(film: &Film) -> Ball {
    let carries = film
        .carries()
        .into_iter()
        .filter(|c| c.item == Carried::Ball)
        .map(|c| [u32::from(c.player.0), c.from.get(), c.to.get()])
        .collect();
    let loose = film
        .ground_weapons()
        .iter()
        .filter(|g| Carried::from_item(g.tag) == Some(Carried::Ball))
        .map(|g| Loose { from: g.from.get(), to: g.removed.map(Tick::get), at: [round(g.position.x), round(g.position.y)] })
        .collect();
    Ball { carries, loose }
}

fn score(film: &Film) -> Score {
    let board = film.scoreboard();
    let teams = board
        .changes
        .iter()
        .filter(|c| c.slot == Stat::Score.slot())
        .filter_map(|c| match c.owner {
            StatOwner::Team(team) => Some([i64::from(c.tick.get()), i64::from(team.0), i64::from(c.value)]),
            StatOwner::Player(_) => None,
        })
        .collect();
    Score { teams, rounds: board.round_starts().into_iter().map(Tick::get).collect() }
}
