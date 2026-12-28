//! What a converted replay tells of its units, held against what they do in it: the speed of heroes
//! against the ground they cover, their attack time against how often they strike, and the swings and
//! casts foretold against those that come.
//!
//! Set `DOTAOSS_TEST_DEM_DIR` to a directory of `.dem` or `.dem.zst` files of the supported
//! build. Without it there is nothing to read, and the test passes.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_dem_convert::{ConvertOptions, ConvertStats, convert_file, discover_dem_files};
use dotaoss_proto::{
    AbilityId, EntityId, EventKind, GameSpan, ServerMsg, UnitKind, UnitView, Vec2, WorldView,
};
use dotaoss_replay::reader::ReplayPlayer;

/// A hero's last positions, one a snapshot, and when it was at each.
type Walk = Vec<(u32, Vec2)>;

/// The snapshots a walk is measured over.
const WALK_SNAPSHOTS: usize = 11;
/// The equal waits in a row that tell a hero who strikes without a pause.
const STEADY_STRIKES: usize = 3;

/// How many of the measures told something else than what was seen.
#[derive(Clone, Copy, Debug, Default)]
struct Tally {
    measures: u64,
    wrong: u64,
}

impl Tally {
    fn note(&mut self, right: bool) {
        self.measures += 1;
        self.wrong += u64::from(!right);
    }

    fn add(&mut self, other: Self) {
        self.measures += other.measures;
        self.wrong += other.wrong;
    }

    /// Wrong ones in ten thousand.
    fn wrong_bp(self) -> u64 {
        self.wrong * 10_000 / self.measures.max(1)
    }
}

/// The ground covered from one position to another, in the raw units of a coordinate.
fn ground(from: Vec2, to: Vec2) -> i64 {
    let (x, y) = (
        i128::from(to.x.raw) - i128::from(from.x.raw),
        i128::from(to.y.raw) - i128::from(from.y.raw),
    );
    i64::try_from((x * x + y * y).isqrt()).unwrap()
}

/// The speed, in raw units a second, of a hero who went straight on at one speed.
fn steady_speed(walk: &Walk) -> Option<i64> {
    let [(began, from), .., (ended, to)] = walk[..] else {
        return None;
    };
    let ticks = i64::from(ended.checked_sub(began).filter(|&ticks| ticks > 0)?);
    let steps: Vec<i64> = walk
        .windows(2)
        .map(|step| {
            let ticks = i64::from(step[1].0 - step[0].0).max(1);
            ground(step[0].1, step[1].1) / ticks
        })
        .collect();
    let (least, most) = (*steps.iter().min()?, *steps.iter().max()?);
    let way: i64 = walk
        .windows(2)
        .map(|step| ground(step[0].1, step[1].1))
        .sum();
    let chord = ground(from, to);
    let steady = (most - least) * 50 < most && chord * 1_000 >= way * 995;
    let speed = chord * 30 / ticks;
    // Slower is a turn or a stop, faster a leap.
    (steady && (80 << 16..1_200 << 16).contains(&speed)).then_some(speed)
}

/// What one replay's heroes show of the speeds and attack times told.
#[derive(Default)]
struct Watch {
    walks: BTreeMap<EntityId, Walk>,
    strikes: BTreeMap<EntityId, Vec<(u32, GameSpan)>>,
    /// The swings and casts the view before told, and when each was to strike or go off.
    swings: BTreeMap<EntityId, (EntityId, u32)>,
    casts: BTreeMap<EntityId, (AbilityId, u32)>,
    speeds: Tally,
    attacks: Tally,
    aims: Tally,
    strikes_foretold: Tally,
    casts_foretold: Tally,
}

impl Watch {
    /// Holds what an event brings against what the view before it foretold.
    fn see_foretold(&mut self, tick: u32, event: &EventKind) {
        /// A replay holds every second tick, and tells of a cast in the one after.
        const SAMPLE_TICKS: u32 = 2;
        match *event {
            // Of a volley only the first is held against the swing: the others go at who is near.
            EventKind::AttackLaunched {
                attacker,
                target: Some(target),
            } => {
                if let Some((aimed_at, due)) = self.swings.remove(&attacker) {
                    self.aims.note(aimed_at == target);
                    self.strikes_foretold
                        .note(due.abs_diff(tick) <= SAMPLE_TICKS);
                }
            }
            EventKind::AbilityCast {
                caster, ability, ..
            } => {
                if let Some((_, due)) = self
                    .casts
                    .remove(&caster)
                    .filter(|&(cast, _)| cast == ability)
                {
                    self.casts_foretold.note(due.abs_diff(tick) <= SAMPLE_TICKS);
                }
            }
            _ => {}
        }
    }

    fn foretell(&mut self, tick: u32, view: &WorldView) {
        let swings = view.aggro.iter().filter_map(|told| {
            let swing = told.swing?;
            Some((told.unit, (swing.target, tick + swing.strike_in.count())))
        });
        self.swings = swings.collect();
        let casts = view.units.iter().filter_map(|unit| {
            let action = unit
                .action
                .filter(|a| a.phase == dotaoss_proto::ActionPhase::CastPoint)?;
            let dotaoss_proto::Inflictor::Ability(ab) = action.inflictor? else {
                return None;
            };
            let cast_ms = dotaoss_core::ability_def(ab)
                .and_then(|d| dotaoss_core::ability_data(d.key))
                .and_then(|d| d.cast_point.first())
                .map_or(0, |ms| ms.0);
            let total_ticks = cast_ms
                .saturating_mul(dotaoss_core::rules::TICKS_PER_SECOND)
                .div_ceil(1000);
            Some((unit.id, (ab, action.began.index() + total_ticks)))
        });
        self.casts = casts.collect();
    }

    fn see_walk(&mut self, tick: u32, hero: &UnitView) {
        let walk = self.walks.entry(hero.id).or_default();
        if hero.hp <= 0 || hero.forced.is_some() {
            walk.clear();
            return;
        }
        if walk.last().is_some_and(|&(last, _)| tick > last + 4) {
            walk.clear();
        }
        walk.push((tick, hero.pos));
        if walk.len() > WALK_SNAPSHOTS {
            walk.remove(0);
        }
        if walk.len() == WALK_SNAPSHOTS
            && let Some(speed) = steady_speed(walk)
        {
            let told = i64::from(hero.move_speed.raw);
            self.speeds.note((speed - told).abs() * 50 <= told);
        }
    }

    fn see_strike(&mut self, tick: u32, hero: &UnitView) {
        let strikes = self.strikes.entry(hero.id).or_default();
        // A split shot looses its arrows at once.
        if strikes.last().is_some_and(|&(last, _)| last == tick) {
            return;
        }
        strikes.push((tick, hero.attack_time));
        if strikes.len() > STEADY_STRIKES + 1 {
            strikes.remove(0);
        }
        if strikes.len() <= STEADY_STRIKES
            || strikes.iter().any(|&(_, told)| told != hero.attack_time)
        {
            return;
        }
        let waits: Vec<u32> = strikes.windows(2).map(|two| two[1].0 - two[0].0).collect();
        let (least, most) = (*waits.iter().min().unwrap(), *waits.iter().max().unwrap());
        // A strike falls on a whole tick, so that equal waits may differ by one.
        if most - least > 1 {
            return;
        }
        let waited = u64::from(waits.iter().sum::<u32>()) * 1_000 / 30;
        let told = u64::from(hero.attack_time.millis()) * STEADY_STRIKES as u64;
        // A longer wait is a hero who did pause, each time as long.
        if waited * 10 < told * 16 {
            // Each strike waits for the next tick once it is due.
            const TICK_MILLIS: u64 = 34;
            let slack = told * 3 / 100;
            let least = told.saturating_sub(TICK_MILLIS + slack);
            let most = told + TICK_MILLIS * STEADY_STRIKES as u64 + slack;
            self.attacks.note((least..=most).contains(&waited));
        }
    }

    fn see(&mut self, msg: &ServerMsg) {
        let ServerMsg::Spectate(full) = msg else {
            return;
        };
        let heroes: BTreeMap<EntityId, &UnitView> = full
            .view
            .units
            .iter()
            .filter(|unit| unit.kind == UnitKind::Hero && !unit.is_illusion)
            .map(|unit| (unit.id, unit))
            .collect();
        for hero in heroes.values() {
            self.see_walk(full.tick.index(), hero);
        }
        let skipped = full.view.skipped_ticks.iter();
        let ticks = skipped.map(|step| (step.tick, &step.events));
        for (tick, events) in ticks.chain([(full.tick, &full.events)]) {
            for event in events {
                self.see_foretold(tick.index(), event);
                if let EventKind::AttackLaunched { attacker, .. } = event
                    && let Some(hero) = heroes.get(attacker)
                {
                    self.see_strike(tick.index(), hero);
                }
            }
        }
        self.foretell(full.tick.index(), &full.view);
    }
}

struct WorkFile(PathBuf);

impl Drop for WorkFile {
    fn drop(&mut self) {
        for file in [self.0.clone(), self.0.with_extension("meta")] {
            if let Err(error) = std::fs::remove_file(&file)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("failed to remove {}: {error}", file.display());
            }
        }
    }
}

fn watch(input: &Path, number: usize) -> (ConvertStats, Watch) {
    let name = format!("dotaoss-real-replay-{}-{number}.drp", std::process::id());
    let output = WorkFile(std::env::temp_dir().join(name));
    let stats = convert_file(input, &output.0, &ConvertOptions::default())
        .unwrap_or_else(|error| panic!("{}: {error}", input.display()));
    let mut playback = ReplayPlayer::load(&output.0).expect("load the converted replay");
    let mut watch = Watch::default();
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            watch.see(&msg);
        }
    }
    (stats, watch)
}

/// Watches every replay, a few at a time, and tells of them in the order given.
fn watch_all(inputs: &[PathBuf]) -> Vec<(ConvertStats, Watch)> {
    let next = AtomicUsize::new(0);
    let watched = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |cores| cores.get().min(4)) {
            scope.spawn(|| {
                loop {
                    let number = next.fetch_add(1, Ordering::Relaxed);
                    let Some(input) = inputs.get(number) else {
                        return;
                    };
                    let seen = watch(input, number);
                    watched.lock().unwrap().insert(number, seen);
                }
            });
        }
    });
    watched.into_inner().unwrap().into_values().collect()
}

#[test]
fn a_real_match_goes_as_its_views_foretell() {
    let Some(corpus) = std::env::var_os("DOTAOSS_TEST_DEM_DIR") else {
        return;
    };
    let inputs = discover_dem_files(Path::new(&corpus)).expect("list the replays");
    assert!(!inputs.is_empty(), "DOTAOSS_TEST_DEM_DIR holds no replay");
    let mut all = Watch::default();
    for (stats, seen) in watch_all(&inputs) {
        let id = stats.match_id;
        assert!(!stats.truncated, "match {id}");
        assert_eq!(stats.items_unmapped, 0, "match {id}");
        // An individual match may hit an unusual movement-speed modifier edge case; the corpus stays tighter.
        let speeds = seen.speeds;
        assert!(speeds.wrong_bp() <= 500, "match {id}: {speeds:?} speeds");
        all.speeds.add(seen.speeds);
        all.attacks.add(seen.attacks);
        all.aims.add(seen.aims);
        all.strikes_foretold.add(seen.strikes_foretold);
        all.casts_foretold.add(seen.casts_foretold);
    }
    // The most of each that may be told wrong, in ten thousand. A volley is loosed at others than
    // the one its archer faces, and a cast or a swing may be told a sample late.
    for (what, tally, most) in [
        ("speeds", all.speeds, 150),
        ("attack times", all.attacks, 250),
        ("targets of swings", all.aims, 200),
        ("swings", all.strikes_foretold, 200),
        ("casts", all.casts_foretold, 100),
    ] {
        eprintln!("{what}: {tally:?}, {} bp wrong", tally.wrong_bp());
        assert!(tally.measures > 300, "too few {what} to tell: {tally:?}");
        assert!(tally.wrong_bp() <= most, "{what} told wrong: {tally:?}");
    }
}
