//! `film-replay`: turns a folder of Halo Infinite film chunks into a replay file.
//!
//! ```text
//! film-replay decode <film folder> [--out <file>] [--step <ticks>]
//! film-replay summary <film folder>
//! film-replay court <map file> [--out <file>]
//! ```
//!
//! The folder holds the film's chunks as downloaded, named `filmChunk0`,
//! `filmChunk1`, and so on. Exit codes: 0 done, 2 the film's version is not
//! one the decoder reads (keep the film and try again with a newer decoder),
//! 1 anything else.

mod ball;
mod court;
mod replay;
mod tracks;

use filmshell::map_variant::MapVariant;
use filmshell::{Error, Film};
use std::io::Write;
use std::process::ExitCode;

/// The libfilmshell commit in Cargo.toml, written into every replay.
pub const FILMSHELL: &str = "8002ad2ab491e5be298c3056e1122b6f496e7ef8";

/// Ticks between kept samples: 3 is 20 a second.
const DEFAULT_STEP: u32 = 3;

const USAGE: &str = "usage:
  film-replay decode <film folder> [--out <file>] [--step <ticks>]
  film-replay summary <film folder>
  film-replay court <map file> [--out <file>]
  film-replay --version";

enum Failure {
    Usage(String),
    UnsupportedVersion,
    Other(String),
}

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("{message}\n{USAGE}");
            ExitCode::from(1)
        }
        Err(Failure::UnsupportedVersion) => {
            eprintln!("this film's version is not one the decoder reads");
            ExitCode::from(2)
        }
        Err(Failure::Other(message)) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn read(folder: &str) -> Result<Film, Failure> {
    Film::from_folder(folder).map_err(|error| match error {
        Error::UnknownHeader => Failure::UnsupportedVersion,
        other => Failure::Other(other.to_string()),
    })
}

/// Writes `json` to `out`, or to standard output without one.
fn write(out: Option<&str>, json: &[u8]) -> Result<(), Failure> {
    match out {
        // Write beside the target and rename, so a reader never sees half a file.
        Some(path) => {
            let part = format!("{path}.part");
            std::fs::write(&part, json)
                .and_then(|()| std::fs::rename(&part, path))
                .map_err(|e| Failure::Other(format!("{path}: {e}")))
        }
        None => std::io::stdout().write_all(json).map_err(|e| Failure::Other(e.to_string())),
    }
}

fn run(args: Vec<String>) -> Result<(), Failure> {
    let mut words = args.iter().map(String::as_str);
    match words.next() {
        Some("--version") => {
            println!("{} {} (filmshell {FILMSHELL})", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("decode") => {
            let (mut folder, mut out, mut step) = (None, None, DEFAULT_STEP);
            while let Some(word) = words.next() {
                match word {
                    "--out" => out = Some(words.next().ok_or_else(|| Failure::Usage("--out needs a file".into()))?),
                    "--step" => {
                        step = words
                            .next()
                            .and_then(|s| s.parse().ok())
                            .filter(|s| (1..=60).contains(s))
                            .ok_or_else(|| Failure::Usage("--step needs a number of ticks from 1 to 60".into()))?;
                    }
                    other if folder.is_none() && !other.starts_with('-') => folder = Some(other),
                    other => return Err(Failure::Usage(format!("unexpected argument {other}"))),
                }
            }
            let folder = folder.ok_or_else(|| Failure::Usage("decode needs a film folder".into()))?;
            let film = read(folder)?;
            let json = serde_json::to_vec(&replay::build(&film, step)).map_err(|e| Failure::Other(e.to_string()))?;
            write(out, &json)
        }
        Some("court") => {
            let (mut file, mut out) = (None, None);
            while let Some(word) = words.next() {
                match word {
                    "--out" => out = Some(words.next().ok_or_else(|| Failure::Usage("--out needs a file".into()))?),
                    other if file.is_none() && !other.starts_with('-') => file = Some(other),
                    other => return Err(Failure::Usage(format!("unexpected argument {other}"))),
                }
            }
            let file = file.ok_or_else(|| Failure::Usage("court needs a map file".into()))?;
            let bytes = std::fs::read(file).map_err(|e| Failure::Other(format!("{file}: {e}")))?;
            let map = MapVariant::from_bytes(&bytes).map_err(|e| Failure::Other(format!("{file}: {e}")))?;
            let json = serde_json::to_vec(&court::read(&map)).map_err(|e| Failure::Other(e.to_string()))?;
            write(out, &json)
        }
        Some("summary") => {
            let folder = words.next().ok_or_else(|| Failure::Usage("summary needs a film folder".into()))?;
            let film = read(folder)?;
            let built = replay::build(&film, DEFAULT_STEP);
            let summary = serde_json::json!({
                "variant": built.film.variant,
                "level": built.map.level,
                "coordinates": built.map.coordinates,
                "seconds": f64::from(built.film.end) / f64::from(built.film.tick_rate),
                "players": built.players.len(),
                "lives": built.lives.len(),
                "kills": built.kills.len(),
                "medals": built.medals.len(),
                "ball_carries": built.ball.carries.len(),
                "rounds": built.score.rounds.len(),
                "quality": built.quality,
            });
            println!("{summary:#}");
            Ok(())
        }
        Some(other) => Err(Failure::Usage(format!("unknown command {other}"))),
        None => Err(Failure::Usage("no command".into())),
    }
}
