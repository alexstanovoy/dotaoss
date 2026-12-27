//! The dummy tick loop, the Map2 skirmish and the micro cases
//! under them, measured with criterion.
//!
//! ```text
//! cargo bench -p dotaoss_world --features bench --bench dummy
//! ```

use std::hint::black_box;

use criterion::measurement::WallTime;
use criterion::{
    BatchSize, BenchmarkGroup, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main,
};
use dotaoss_core::isqrt64;
use dotaoss_world::bench_support::{
    self, CapsuleBench, DummyBench, PlanBench, SkirmishBench, TargetingBench, WARMUP_TICKS,
};

/// The windows the tick loop is measured over, in ticks.
const TICK_WINDOWS: [u32; 2] = [600, 3_000];

/// The world and view fingerprints of each measured tick window. Missiles that arrive at the edge of
/// their target and attackers that walk in to their range moved both. Exact attribute growth and
/// magic resistance finer than a basis point moved the world of the first window besides.
const TICK_WINDOW_DIGESTS: [(u32, u64, u64); 2] = [
    (600, 0x0994_fc72_5821_6f17, 0x664a_5962_7542_af13),
    (3000, 0x1589_f732_a5fe_473b, 0x68f4_7bf0_9a51_1e5c),
];

/// Ticks of the skirmish measured: the pregame and the lane
/// phase after it.
const SKIRMISH_TICKS: u32 = 9_000;

/// The world and handed-out fingerprints at the end of the skirmish.
/// Exact attribute growth, attack damage whose percentages scale each roll, and the flight of
/// missiles and walk of attackers moved both. What an item remembers of who has held it and the turn
/// a body has left to make moved the world alone.
const SKIRMISH_DIGEST: (u64, u64) = (0xf346_94fa_dda3_34bf, 0xad9c_6899_0fe7_d9eb);

/// The fingerprint of the fixed isqrt64 answers.
const ISQRT_DIGEST: u64 = 0x797c_0b4c_e20e_e1b1;
/// The fingerprint of the fixed capsule answers.
const CAPSULE_DIGEST: u64 = 0xea2c_1020_34cd_5ce5;
/// The fingerprint of the fixed plan-search answers.
const PLAN_DIGEST: u64 = 0x4347_ce7b_f84a_c270;
/// The fingerprint of the fixed targeting answers (reflects wards carrying their runtime 8u bound).
/// They ask about the bodies as the warmup leaves them, which the same motion set down elsewhere.
const TARGETING_DIGEST: u64 = 0xfe6c_f4bb_8872_98cc;

criterion_group!(benches, tick_loop, map2, micro);
criterion_main!(benches);

/// Measures the whole world tick over fixed windows of the dummy game.
fn tick_loop(c: &mut Criterion) {
    check_tick_windows();
    let mut group = c.benchmark_group("tick_loop");
    for &ticks in &TICK_WINDOWS {
        group.throughput(Throughput::Elements(u64::from(ticks)));
        group.bench_with_input(BenchmarkId::from_parameter(ticks), &ticks, |b, &ticks| {
            b.iter_batched(
                ready,
                |mut dummy| {
                    play(&mut dummy, ticks);
                    dummy.tick()
                },
                BatchSize::PerIteration,
            );
        });
    }
    group.finish();
}

/// Measures the tick: a Map2 skirmish advanced and seen by both
/// sides every tick.
fn map2(c: &mut Criterion) {
    check_skirmish();
    let mut group = c.benchmark_group("match");
    group.sample_size(10);
    group.throughput(Throughput::Elements(u64::from(SKIRMISH_TICKS)));
    group.bench_function(BenchmarkId::new("map2_skirmish", SKIRMISH_TICKS), |b| {
        b.iter_batched(
            || SkirmishBench::build_with(&dotaoss_world::KITS),
            |mut skirmish| {
                for _ in 0..SKIRMISH_TICKS {
                    skirmish.step();
                }
                skirmish.tick()
            },
            BatchSize::PerIteration,
        );
    });
    group.finish();
}

/// Plays the skirmish once and checks its fingerprints and that it lasts
/// the whole window.
fn check_skirmish() {
    let mut skirmish = SkirmishBench::build_with(&dotaoss_world::KITS);
    for _ in 0..SKIRMISH_TICKS {
        skirmish.step();
    }
    assert!(!skirmish.has_victor(), "the skirmish must last the window");
    assert_eq!(
        skirmish.digest(),
        SKIRMISH_DIGEST,
        "the skirmish moved: {:#x?}",
        skirmish.digest()
    );
}

/// Measures the isolated cases under the tick loop.
fn micro(c: &mut Criterion) {
    let mut group = c.benchmark_group("micro");
    bench_isqrt(&mut group);
    bench_capsule(&mut group);
    bench_plan(&mut group);
    bench_targeting(&mut group);
    group.finish();
}

/// A dummy warmed up and ready for a measured window.
fn ready() -> DummyBench {
    let mut dummy = DummyBench::build_with(&dotaoss_world::KITS, true);
    play(&mut dummy, WARMUP_TICKS);
    dummy
}

/// Ticks the dummy on.
fn play(dummy: &mut DummyBench, ticks: u32) {
    for _ in 0..ticks {
        dummy.step();
    }
}

/// Replays each measured window and checks its fingerprints and stage.
fn check_tick_windows() {
    for &(ticks, world, views) in &TICK_WINDOW_DIGESTS {
        let mut dummy = ready();
        play(&mut dummy, ticks);
        assert_eq!(dummy.digest(), (world, views), "the {ticks}-tick window");
        assert_eq!(dummy.reveal(), [true, true], "the observers must be seen");
        assert_eq!(
            dummy.sentries_hidden(),
            [true, true],
            "the sentries must stay hidden"
        );
    }
}

/// Measures [`isqrt64`] over a million fixed positive draws.
fn bench_isqrt(group: &mut BenchmarkGroup<'_, WallTime>) {
    let inputs = bench_support::isqrt_inputs();
    let answers = bench_support::isqrt_answers(&inputs);
    assert_eq!(
        bench_support::fingerprint(&answers),
        ISQRT_DIGEST,
        "the isqrt64 answers moved"
    );
    group.throughput(Throughput::Elements(inputs.len() as u64));
    group.bench_function("isqrt64", |b| {
        b.iter(|| {
            let mut sink = 0i64;
            for &n in &inputs {
                sink ^= black_box(isqrt64(black_box(n)));
            }
            black_box(sink)
        });
    });
}

/// Measures the clearance capsule test over fixed one-step lane segments.
fn bench_capsule(group: &mut BenchmarkGroup<'_, WallTime>) {
    let bench = CapsuleBench::new();
    assert_eq!(bench.digest(), CAPSULE_DIGEST, "the capsule answers moved");
    group.throughput(Throughput::Elements(bench.len()));
    group.bench_function("capsule_clear", |b| {
        b.iter(|| bench.run_once());
    });
}

/// Measures the local plan search from a fixed hero ask round fixed bodies.
fn bench_plan(group: &mut BenchmarkGroup<'_, WallTime>) {
    let mut bench = PlanBench::new_with(&dotaoss_world::KITS);
    assert_eq!(bench.digest(), PLAN_DIGEST, "the plan-search answers moved");
    group.throughput(Throughput::Elements(bench.len()));
    group.bench_function("plan_local", |b| {
        b.iter(|| bench.run_once());
    });
}

/// Measures reach and hostility between the dummy's bodies.
fn bench_targeting(group: &mut BenchmarkGroup<'_, WallTime>) {
    let bench = TargetingBench::new_with(&dotaoss_world::KITS);
    assert_eq!(
        bench.digest(),
        TARGETING_DIGEST,
        "the targeting answers moved"
    );
    group.throughput(Throughput::Elements(bench.pairs_len()));
    group.bench_function("reachable_hostile", |b| {
        b.iter(|| bench.run_reachable_hostile());
    });
    group.throughput(Throughput::Elements(bench.asks_len()));
    group.bench_function("best_valid_in_range", |b| {
        b.iter(|| bench.run_best_valid());
    });
}
