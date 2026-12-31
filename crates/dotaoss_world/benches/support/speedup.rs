//! What the whole-match benches share: their command line, and the report of how many times faster than the game's own
//! clock a match is simulated (`×RT`, simulated time over wall time).

use std::process::ExitCode;
use std::time::Duration;

use dotaoss_core::rules::TICKS_PER_SECOND;
use dotaoss_proto::Team;
use serde_json::{Value, json};

/// A bench, and what it plays unless told otherwise.
pub struct Bench {
    pub name: &'static str,
    pub about: &'static str,
    pub seeds: &'static [u64],
    pub max_ticks: u32,
    /// The options that only this bench has, each with a value.
    pub own_options: &'static [&'static str],
    /// How the match of each default seed ends.
    pub pins: &'static [(u64, End)],
}

/// What a command line asks of a bench.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Help,
    /// The command names other benches than this one.
    Skip,
    /// A quick check that the bench works.
    Check,
    Measure(Options),
}

/// What a measurement plays, and how it is told.
#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub seeds: Vec<u64>,
    pub max_ticks: u32,
    own: Vec<(String, String)>,
    verify: bool,
    json: bool,
}

/// How a match ended: the same on every machine and in every build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    pub ticks: u32,
    pub winner: Option<Team>,
    pub world_hash: u64,
    /// What the bots did, in a match that has any.
    pub bots: Option<Bots>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bots {
    pub orders: u64,
    pub callback_failures: u64,
    pub orders_hash: u64,
}

/// The tick a match opens at, before any clock runs.
const OPENING_TICK: u32 = 1;

/// A match, and the wall time that its ticks took: never none, so that every speedup is a number.
#[derive(Clone, Copy, Debug)]
pub struct Played {
    seed: u64,
    pub end: End,
    wall: Duration,
}

/// The speedups of several matches, taken together.
#[derive(Debug)]
pub struct Summary {
    pub mean: f64,
    pub median: f64,
    pub aggregate: f64,
    simulated: Duration,
    wall: Duration,
}

/// Does what the command line asks for: see [`Request::parse`].
pub fn main(
    bench: &Bench,
    check: impl FnOnce() -> Result<(), String>,
    measure: impl FnOnce(&Options) -> Result<(), String>,
) -> ExitCode {
    let done = match Request::parse(bench, std::env::args().skip(1)) {
        Ok(Request::Help) => {
            println!("{}", usage(bench));
            Ok(())
        }
        Ok(Request::Skip) => {
            eprintln!(
                "{}: skipped, for the command names other benches",
                bench.name
            );
            Ok(())
        }
        Ok(Request::Check) => check().map(|()| println!("{}: ok", bench.name)),
        Ok(Request::Measure(options)) => measure(&options),
        Err(problem) => Err(problem),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{}: {problem}", bench.name);
            ExitCode::FAILURE
        }
    }
}

/// Plays every seed and reports each match as it ends, then all of them together. `setting` tells what else the numbers
/// depend on, such as the engine of the bots.
pub fn report(
    bench: &Bench,
    options: &Options,
    setting: &[(&str, String)],
    mut play: impl FnMut(u64) -> Result<Played, String>,
) -> Result<(), String> {
    // With --json the table goes where it leaves the document alone.
    let say = |line: &str| {
        if options.json {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    };
    say(&heading(bench, setting));
    let mut played = Vec::with_capacity(options.seeds.len());
    for &seed in &options.seeds {
        let one = play(seed)?;
        if played.is_empty() {
            say(columns(&one.end).trim_end());
        }
        say(&row(&one));
        played.push(one);
    }
    let summary = Summary::of(&played).ok_or("no match was played")?;
    say(&format!(
        "mean {:.2} ×RT | median {:.2} ×RT | aggregate {:.2} ×RT ({:.1} s simulated in {:.1} s)",
        summary.mean,
        summary.median,
        summary.aggregate,
        summary.simulated.as_secs_f64(),
        summary.wall.as_secs_f64(),
    ));
    if options.json {
        println!("{:#}", document(bench, setting, &played, &summary));
    }
    if options.verify {
        verify(bench.pins, &played)?;
        say(&format!("verified {} pinned matches", played.len()));
    }
    Ok(())
}

/// Runs `work` and tells how long it took.
#[allow(
    clippy::disallowed_types,
    reason = "a bench measures wall time; the crates whose bots may not read it build this module too"
)]
pub fn timed<T>(work: impl FnOnce() -> T) -> (T, Duration) {
    let began = std::time::Instant::now();
    let done = work();
    (done, began.elapsed())
}

impl Request {
    /// Reads a command line. As with criterion's benches, `--bench`, which `cargo bench` passes, measures, and without it,
    /// as under `cargo test`, or with `--test` the bench is only checked. An option of a measurement asks for one by itself.
    pub fn parse(bench: &Bench, words: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Options {
            seeds: bench.seeds.to_vec(),
            max_ticks: bench.max_ticks,
            own: Vec::new(),
            verify: false,
            json: false,
        };
        let (mut help, mut benches, mut tests) = (false, false, false);
        let (mut filters, mut measuring) = (Vec::new(), None);
        let mut words = words.into_iter();
        while let Some(word) = words.next() {
            match (word.as_str(), &measuring) {
                ("--help" | "-h", _) => help = true,
                ("--bench", _) => benches = true,
                ("--test", _) => tests = true,
                (option, _) if option.starts_with('-') => {
                    options.set(bench, option, &mut words)?;
                    measuring = Some(word);
                }
                (stray, Some(option)) => {
                    return Err(format!(
                        "{stray:?} after {option} is no option; a list is written 1,2"
                    ));
                }
                (_, None) => filters.push(word),
            }
        }
        let named = filters.is_empty()
            || filters
                .iter()
                .any(|name| bench.name.contains(name.as_str()));
        match measuring {
            _ if help => Ok(Self::Help),
            Some(option) if tests => {
                Err(format!("--test plays a fixed check and takes no {option}"))
            }
            Some(option) if !named => Err(format!(
                "{option} is given, but {filters:?} names other benches"
            )),
            _ if !named => Ok(Self::Skip),
            None if tests || !benches => Ok(Self::Check),
            _ => options.pinned(bench).map(Self::Measure),
        }
    }
}

impl Options {
    /// Takes one option of a measurement, and its value from the words after it.
    fn set(
        &mut self,
        bench: &Bench,
        option: &str,
        words: &mut impl Iterator<Item = String>,
    ) -> Result<(), String> {
        let mut value = || {
            words
                .next()
                .filter(|value| !value.starts_with('-'))
                .ok_or_else(|| format!("{option} needs a value"))
        };
        match option {
            "--seeds" => self.seeds = seeds(&value()?)?,
            "--max-ticks" => self.max_ticks = max_ticks(&value()?)?,
            "--verify" => self.verify = true,
            "--json" => self.json = true,
            own if bench.own_options.contains(&own) => self.own.push((own.to_owned(), value()?)),
            unknown => return Err(format!("unknown option {unknown}\n{}", usage(bench))),
        }
        Ok(())
    }

    /// With `--verify`, refuses what no pin can hold before anything is fetched or played.
    fn pinned(self, bench: &Bench) -> Result<Self, String> {
        for &seed in self.seeds.iter().filter(|_| self.verify) {
            let ticks = pin(bench.pins, seed)
                .ok_or_else(|| format!("--verify: seed {seed} has no pinned match"))?
                .ticks;
            if ticks > self.max_ticks {
                return Err(format!(
                    "--verify: the pinned match of seed {seed} lasts {ticks} ticks, more than --max-ticks {}",
                    self.max_ticks
                ));
            }
        }
        Ok(self)
    }

    /// The value given for one of [`Bench::own_options`], the last one if it was given twice.
    #[allow(dead_code, reason = "only some benches have options of their own")]
    pub fn own(&self, name: &str) -> Option<&str> {
        let given = self.own.iter().rev().find(|(option, _)| option == name);
        given.map(|(_, value)| value.as_str())
    }
}

fn seeds(list: &str) -> Result<Vec<u64>, String> {
    list.split(',')
        .map(|seed| {
            seed.trim()
                .parse()
                .map_err(|error| format!("--seeds {list}: {seed:?} is no seed: {error}"))
        })
        .collect()
}

fn max_ticks(count: &str) -> Result<u32, String> {
    match count.parse() {
        Ok(ticks) if ticks <= OPENING_TICK => Err(format!(
            "--max-ticks {ticks} plays nothing: a match opens at tick {OPENING_TICK}"
        )),
        Ok(ticks) => Ok(ticks),
        Err(error) => Err(format!("--max-ticks {count}: {error}")),
    }
}

fn usage(bench: &Bench) -> String {
    let own: String = bench
        .own_options
        .iter()
        .map(|option| format!(" [{option} VALUE]"))
        .collect();
    format!(
        "{}: {}\noptions: [--bench] [--seeds N,N,..] [--max-ticks N] [--verify] [--json]{own} | [--test]\n\
         --bench, or any option beside it, measures; --verify also compares every match with its pin\n\
         --test, or no option, only checks quickly that the bench works",
        bench.name, bench.about
    )
}

impl End {
    fn winner(&self) -> &'static str {
        match self.winner {
            Some(Team::Radiant) => "radiant",
            Some(Team::Dire) => "dire",
            Some(_) => "draw",
            None => "none",
        }
    }
}

impl std::fmt::Display for End {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (ticks, winner, world) = (self.ticks, self.winner(), self.world_hash);
        write!(
            formatter,
            "ticks {ticks}, winner {winner}, world {world:#018x}"
        )?;
        if let Some(bots) = &self.bots {
            write!(
                formatter,
                ", orders {} {:#018x}, callback failures {}",
                bots.orders, bots.orders_hash, bots.callback_failures
            )?;
        }
        Ok(())
    }
}

impl Played {
    /// Refuses a match of which nothing was timed.
    pub fn new(seed: u64, end: End, wall: Duration) -> Result<Self, String> {
        if end.ticks <= OPENING_TICK {
            return Err(format!("seed {seed}: the match ended as it opened: {end}"));
        }
        if wall.is_zero() {
            return Err(format!(
                "seed {seed}: the clock stood still for the whole match: {end}"
            ));
        }
        Ok(Self { seed, end, wall })
    }

    /// The game's time at the end. Its opening tick is counted though it was not timed: one in thousands.
    fn simulated(&self) -> Duration {
        Duration::from_secs(u64::from(self.end.ticks)) / TICKS_PER_SECOND
    }

    fn speedup(&self) -> f64 {
        self.simulated().div_duration_f64(self.wall)
    }

    fn ticks_per_second(&self) -> f64 {
        Duration::from_secs(u64::from(self.end.ticks)).div_duration_f64(self.wall)
    }
}

impl Summary {
    #[expect(
        clippy::float_arithmetic,
        reason = "a mean of measured times, which no simulation reads"
    )]
    /// None of no matches.
    pub fn of(played: &[Played]) -> Option<Self> {
        let mut speedups: Vec<f64> = played.iter().map(Played::speedup).collect();
        speedups.sort_by(f64::total_cmp);
        let low = *speedups.get(speedups.len().checked_sub(1)? / 2)?;
        let high = *speedups.get(speedups.len() / 2)?;
        let simulated: Duration = played.iter().map(Played::simulated).sum();
        let wall: Duration = played.iter().map(|one| one.wall).sum();
        Some(Self {
            mean: speedups.iter().sum::<f64>() / speedups.len() as f64,
            median: f64::midpoint(low, high),
            aggregate: simulated.div_duration_f64(wall),
            simulated,
            wall,
        })
    }
}

fn heading(bench: &Bench, setting: &[(&str, String)]) -> String {
    let setting: String = setting
        .iter()
        .map(|(name, value)| format!(" {name}={value}"))
        .collect();
    format!("{}:{setting} {}", bench.name, bench.about)
}

fn columns(end: &End) -> String {
    let bots = end.bots.map_or(String::new(), |_| {
        format!(" {:>8} {:>7} {:<18}", "orders", "cb_fail", "orders_hash")
    });
    format!(
        "{:>6} {:>9} {:>8} {:>9} {:>9} {:>8} {:<7} {:<18}{bots}",
        "seed", "×RT", "ticks", "sim_secs", "wall_secs", "ticks/s", "winner", "world_hash"
    )
}

fn row(one: &Played) -> String {
    let end = &one.end;
    let bots = end.bots.map_or(String::new(), |bots| {
        let Bots {
            orders,
            callback_failures,
            orders_hash,
        } = bots;
        format!(" {orders:>8} {callback_failures:>7} {orders_hash:#018x}")
    });
    format!(
        "{:>6} {:>9.2} {:>8} {:>9.1} {:>9.2} {:>8.0} {:<7} {:#018x}{bots}",
        one.seed,
        one.speedup(),
        end.ticks,
        one.simulated().as_secs_f64(),
        one.wall.as_secs_f64(),
        one.ticks_per_second(),
        end.winner(),
        end.world_hash,
    )
}

/// What `--json` prints.
pub fn document(
    bench: &Bench,
    setting: &[(&str, String)],
    played: &[Played],
    summary: &Summary,
) -> Value {
    let matches: Vec<Value> = played.iter().map(entry).collect();
    let setting: serde_json::Map<String, Value> = setting
        .iter()
        .map(|(name, value)| ((*name).to_owned(), json!(value)))
        .collect();
    json!({
        "bench": bench.name,
        "setting": setting,
        "matches": matches,
        "mean_speedup": summary.mean,
        "median_speedup": summary.median,
        "aggregate_speedup": summary.aggregate,
        "sim_secs": summary.simulated.as_secs_f64(),
        "wall_secs": summary.wall.as_secs_f64(),
    })
}

fn entry(one: &Played) -> Value {
    let hex = |hash: u64| format!("{hash:#018x}");
    let mut entry = json!({
        "seed": one.seed,
        "speedup": one.speedup(),
        "ticks": one.end.ticks,
        "sim_secs": one.simulated().as_secs_f64(),
        "wall_secs": one.wall.as_secs_f64(),
        "ticks_per_second": one.ticks_per_second(),
        "winner": one.end.winner(),
        "world_hash": hex(one.end.world_hash),
    });
    if let Some(bots) = &one.end.bots {
        entry["orders"] = json!(bots.orders);
        entry["callback_failures"] = json!(bots.callback_failures);
        entry["orders_hash"] = json!(hex(bots.orders_hash));
    }
    entry
}

fn pin(pins: &[(u64, End)], seed: u64) -> Option<&End> {
    pins.iter()
        .find_map(|(pinned, end)| (*pinned == seed).then_some(end))
}

/// Names every match that has no pin or did not end as pinned, with both ends.
pub fn verify(pins: &[(u64, End)], played: &[Played]) -> Result<(), String> {
    let moved: Vec<String> = played
        .iter()
        .filter_map(|one| match pin(pins, one.seed) {
            Some(pin) if *pin == one.end => None,
            Some(pin) => Some(format!(
                "seed {}\n  pinned: {pin}\n  played: {}",
                one.seed, one.end
            )),
            None => Some(format!(
                "seed {} has no pin\n  played: {}",
                one.seed, one.end
            )),
        })
        .collect();
    if moved.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the matches are not those pinned:\n{}",
        moved.join("\n")
    ))
}
