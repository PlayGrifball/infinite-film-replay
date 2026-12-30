# infinite-film-replay

`film-replay` turns a Halo Infinite theater film into one compact replay file: who was where, when, and what
happened, ready for a 2D or 3D viewer to draw.

It reads films with [libfilmshell](https://github.com/OpenSpartan/libfilmshell) (from the [PlayGrifball fork](https://github.com/PlayGrifball/libfilmshell), which carries one fix until the upstream pull request that has it is merged: [OpenSpartan/libfilmshell#19](https://github.com/OpenSpartan/libfilmshell/pull/19)) and does no downloading: you give it
a folder of film chunks.

## Use

```sh
film-replay decode <film folder> --out match.replay.json
film-replay summary <film folder>
film-replay court <map file> --out court.json
film-replay --version
```

The folder holds the film's chunks as downloaded, named `filmChunk0`, `filmChunk1`, and so on (the names in the
film's manifest). `decode` writes the replay to `--out`, or to standard output without it. `--step <ticks>` sets how
many ticks apart kept samples are (default 3: 20 a second). `summary` prints counts and what the decoder had to
repair. `court` reads a map file (a map variant's `map.mvar`, as Halo serves it) and writes where its goals, ball and
team spawns are.

| Exit code | Meaning |
|:----------|:--------|
| 0 | Done |
| 2 | The film's version is not one the decoder reads. Keep the film and try again with a newer decoder |
| 1 | Anything else; the reason is on standard error |

Films before version 41 are not read.

## The replay file

One JSON object. Times are ticks, 60 a second from the film's first frame. Positions are in feet; `x` and `y` are
the ground plane and `z` is up. Angles are radians from `+x` toward `+y`.

| Field | What it holds |
|:------|:--------------|
| `format` | The format's version, `1`. Refuse a file with another one |
| `decoder` | The tool, its version and the libfilmshell commit that wrote the file |
| `film` | `build`, `tick_rate` (60), `end` (last tick), `match_start` (tick the match starts on), `restart` (tick it was started over on, absent when it wasn't: the lives and deaths before it are in the file, and Halo's match stats leave them out), `variant` (the mode's name) |
| `map` | `asset_id` and `version_id` of the map, the `level` it is built on, and `coordinates`: how positions were placed (`LevelBox` is exact) |
| `units` | `position`: feet per position step. `angle`: radians per angle step |
| `bounds` | `[min x, min y, min z, max x, max y, max z]` of every position, in feet |
| `players` | `id`, `xuid` (text), `name`, `team`, `bot` |
| `lives` | One entry per life: `player`, `death` (tick, absent when the life ran to the end) and the path columns below |
| `kills` | `tick`, `victim`, `killer`, `assist`, `cause`, `weapon`, `at` (`[x, y]` in feet), `suicide`, `betrayal`, `unscored` |
| `medals` | `[tick, player, medal]`: the medal's place in the game's own medal list, from 0 (0 Double Kill, 1 Triple Kill, 2 Overkill) |
| `actions` | `jump`, `thrust`, `sprint`: `[tick, player]`. `melee`: `[tick, player]` or `[tick, player, lunge target]` |
| `weapons` | The weapon each player has out: `tick`, `player`, `weapon` (absent for empty hands), until that player's next entry |
| `ball` | `carries`: `[player, first tick, last tick]`. `loose`: the ball while nobody has it, see below. `strikes`: `[tick, player, feet a second]`, each time a flying ball was struck out of the air with a hammer as Grifball's own script does it, and how fast it flew until then (the announcer calls one over 50 a rejection) |
| `score` | `teams`: `[tick, team, score]` where a team's score changes (rounds won in a mode with rounds). `rounds`: the tick each round starts on |
| `quality` | What was repaired; see below |

### A loose ball

`from`, `to` (absent when it lay there to the end) and `at`, where it came to rest (`[x, y]` in feet). `path` is its way there: `t`, `x`, `y` and
`z`, stored as a life's. Between two entries the ball goes straight; after the last it lies. `turns` is how it was turned: `t`, stored the same way,
and `q`, four numbers for each, a thousand times the `x`, `y`, `z` and `w` of the quaternion that turns the ball's own axes (`x` forward, `z` up) to
the film's. Between two entries it turns evenly, the shorter way.

### A life's path

The columns of a life all have one entry per kept sample.

| Column | Unit | How it is stored |
|:-------|:-----|:-----------------|
| `t` | ticks | The first value, then each change from the sample before |
| `x`, `y`, `z` | `units.position` steps | The first value, then each change from the sample before |
| `yaw`, `pitch` | `units.angle` steps | Every value as it is |
| `vitals` | | `[tick, health, shield]` (0 to 100) where either changes |

`z`, `yaw`, `pitch` and `vitals` are left out when the film has none for that life. To rebuild a column of changes,
add them up:

```js
const sums = (column) => { let value = 0; return column.map((change) => (value += change)); };
const x = sums(life.x).map((steps) => steps * replay.units.position);
```

A viewer draws a straight line between one sample and the next. A moving player has a sample every `--step` ticks;
a longer gap means the player stood still, and the sample before the gap is always kept.

### Quality

A film is the game's own recording and has no published format, so some of it reads wrong. The decoder repairs what
it can and counts it:

| Field | Meaning |
|:------|:--------|
| `copied_samples`, `copied_lives` | A life can hold a stretch of another player's samples: two on one tick, one of them a copy of the other player's track. The copy is dropped |
| `misread_samples` | Samples dropped because they lay far off the map, or leapt off the path and straight back |
| `unset_heights` | Heights dropped because they were the film's marker for none: the lowest its level allows, far under the floor. The sample takes the height before it in the life |
| `unowned_lives` | Lives the film ties to no player, left out |
| `samples_read`, `samples_written` | Samples in the film and in the file |

Known differences from the game's own match stats: the team score matches; a film can hold a death or two more per
player than the stats count.

## The court file

`court` writes one JSON object, with positions in feet as in a replay (`[x, y, z]`).

| Field | What it holds |
|:------|:--------------|
| `format` | The format's version, `1` |
| `level` | The level the map is built on |
| `objects` | How many objects the map has |
| `goals` | Each team's goal: `team`, `at`, `radius`. The plate at a team's own end, where the other team scores |
| `ball` | Where the ball starts |
| `spawns` | The spawn points a team owns: `team`, `at`, and `initial` for the match's first spawns |

A map that is no Grifball court has no goals and no ball.

## Build

```sh
cargo test
cargo build --release
```

`rust-toolchain.toml` pins the toolchain. Films hold players' names, so none are in this repository: the tests build
their own samples.

## Releases

A tag `v<version>` (the version in `Cargo.toml`) publishes `film-replay-x86_64` and `film-replay-aarch64` for Linux
with a `SHA256SUMS`. Both are static (musl), so the one file runs on any distribution. Pin a download by its sha256.

## Licenses

MIT, see [LICENSE](LICENSE). The libraries it is built from are listed in [THIRD-PARTY.md](THIRD-PARTY.md).

Halo Infinite and its films belong to Microsoft. This project is not affiliated with or endorsed by Microsoft or Halo
Studios.
