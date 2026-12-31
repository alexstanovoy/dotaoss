//! The command line and the report that the whole-match benches share, checked without playing a match.

#![forbid(unsafe_code)]

#[allow(
    dead_code,
    reason = "the benches run what this target does not: the clock and the printed table"
)]
#[path = "../benches/support/speedup.rs"]
mod speedup;

use std::time::Duration;

use dotaoss_proto::Team;
use serde_json::Value;
use speedup::{Bench, Bots, End, Options, Played, Request, Summary, document, verify};

const BENCH: Bench = Bench {
    name: "whole_match",
    about: "a bench of these tests",
    seeds: &[1, 2],
    max_ticks: 900,
    own_options: &["--dir"],
    pins: &[(1, end(600)), (2, end(900))],
};

const fn end(ticks: u32) -> End {
    End {
        ticks,
        winner: Some(Team::Dire),
        world_hash: 0xabc,
        bots: None,
    }
}

fn asked(line: &str) -> Result<Request, String> {
    Request::parse(&BENCH, line.split_whitespace().map(str::to_owned))
}

#[track_caller]
fn measured(line: &str) -> Options {
    match asked(line) {
        Ok(Request::Measure(options)) => options,
        other => panic!("{line:?} asks for {other:?}"),
    }
}

#[track_caller]
fn refused(line: &str) -> String {
    asked(line).expect_err(line)
}

/// Ten seconds of play in `wall`.
fn played(seed: u64, wall: Duration) -> Played {
    Played::new(seed, end(300), wall).expect("a timed match")
}

fn summary(walls: &[u64]) -> Summary {
    let matches: Vec<Played> = walls
        .iter()
        .map(|&wall| played(1, Duration::from_secs(wall)))
        .collect();
    Summary::of(&matches).expect("some matches")
}

#[test]
fn cargo_bench_measures_the_defaults_and_cargo_test_only_checks() {
    let options = measured("--bench");
    assert_eq!((options.seeds, options.max_ticks), (vec![1, 2], 900));
    for line in ["", "--test", "--test --bench", "whole --test --bench"] {
        assert_eq!(asked(line), Ok(Request::Check), "{line:?}");
    }
    assert_eq!(asked("--bench --help"), Ok(Request::Help));
}

#[test]
fn an_option_of_a_measurement_asks_for_one_without_bench() {
    assert_eq!(measured("--seeds 7,8").seeds, [7, 8]);
    assert_eq!(measured("--max-ticks 2").max_ticks, 2);
    assert_eq!(measured("--dir /a --dir /b").own("--dir"), Some("/b"));
    assert_eq!(measured("--json").own("--dir"), None);
    measured("--verify");
}

#[test]
fn a_quick_check_takes_no_option_of_a_measurement() {
    for option in [
        "--verify",
        "--seeds 1",
        "--max-ticks 50",
        "--json",
        "--dir /a",
    ] {
        for line in [
            format!("--test {option}"),
            format!("{option} --test --bench"),
        ] {
            let name = option.split(' ').next().expect("a name");
            let told = format!("--test plays a fixed check and takes no {name}");
            assert_eq!(refused(&line), told, "{line:?}");
        }
    }
}

#[test]
fn a_bench_runs_when_any_filter_names_it_and_is_skipped_when_none_does() {
    for line in [
        "match --bench",
        "whole_match dummy --bench",
        "dummy whole_match --bench",
    ] {
        measured(line);
    }
    for line in ["dummy --bench", "dummy other --bench", "dummy"] {
        assert_eq!(asked(line), Ok(Request::Skip), "{line:?}");
    }
}

#[test]
fn a_word_that_a_typing_error_left_over_is_refused() {
    assert_eq!(
        refused("--seeds 1 2 --bench"),
        "\"2\" after --seeds is no option; a list is written 1,2"
    );
    assert_eq!(
        refused("seeds 1 --json --bench"),
        "--json is given, but [\"seeds\", \"1\"] names other benches"
    );
}

#[test]
fn a_value_that_cannot_be_played_is_refused() {
    for (line, told) in [
        (
            "--max-ticks 0",
            "--max-ticks 0 plays nothing: a match opens at tick 1",
        ),
        (
            "--max-ticks 1",
            "--max-ticks 1 plays nothing: a match opens at tick 1",
        ),
        ("--max-ticks -5", "--max-ticks needs a value"),
        (
            "--max-ticks x",
            "--max-ticks x: invalid digit found in string",
        ),
        ("--seeds --bench", "--seeds needs a value"),
        ("--dir", "--dir needs a value"),
        (
            "--seeds 1,,2",
            "--seeds 1,,2: \"\" is no seed: cannot parse integer from empty string",
        ),
    ] {
        assert_eq!(refused(line), told, "{line:?}");
    }
    let unknown = refused("--bench --sedes 1");
    assert!(unknown.starts_with("unknown option --sedes\n"), "{unknown}");
    assert!(unknown.contains("[--bench] [--seeds N,N,..]"), "{unknown}");
}

#[test]
fn verify_refuses_before_a_match_what_no_pin_can_hold() {
    assert_eq!(
        refused("--verify --seeds 1,3"),
        "--verify: seed 3 has no pinned match"
    );
    assert_eq!(
        refused("--verify --max-ticks 899"),
        "--verify: the pinned match of seed 2 lasts 900 ticks, more than --max-ticks 899"
    );
    measured("--verify --seeds 1 --max-ticks 600");
    measured("--seeds 3");
}

#[test]
fn the_median_is_the_middle_speedup_or_the_mean_of_the_middle_two() {
    // Speedups of 10, 5, 2 and 1.
    let odd = summary(&[10, 1, 5]);
    assert_eq!((odd.median, odd.aggregate), (2.0, 1.875));
    let even = summary(&[10, 1, 5, 2]);
    assert_eq!((even.mean, even.median), (4.5, 3.5));
    let one = summary(&[4]);
    assert_eq!((one.mean, one.median, one.aggregate), (2.5, 2.5, 2.5));
    assert!(Summary::of(&[]).is_none(), "no matches have no speedup");
}

#[test]
fn a_match_of_which_nothing_was_timed_is_refused() {
    let still = Played::new(5, end(300), Duration::ZERO).expect_err("no time passed");
    assert_eq!(
        still,
        "seed 5: the clock stood still for the whole match: ticks 300, winner dire, world 0x0000000000000abc"
    );
    let unplayed = Played::new(5, end(1), Duration::from_secs(1)).expect_err("no tick was played");
    assert!(
        unplayed.starts_with("seed 5: the match ended as it opened"),
        "{unplayed}"
    );
}

#[test]
fn verify_names_the_matches_that_moved_and_those_without_a_pin() {
    let second = Duration::from_secs(1);
    let as_pinned = Played::new(1, end(600), second).expect("a timed match");
    assert_eq!(verify(BENCH.pins, &[as_pinned]), Ok(()));
    let told = verify(
        BENCH.pins,
        &[as_pinned, played(2, second), played(3, second)],
    );
    assert_eq!(
        told.expect_err("two are not as pinned"),
        "the matches are not those pinned:\n\
         seed 2\n  pinned: ticks 900, winner dire, world 0x0000000000000abc\n  \
         played: ticks 300, winner dire, world 0x0000000000000abc\n\
         seed 3 has no pin\n  played: ticks 300, winner dire, world 0x0000000000000abc"
    );
}

#[test]
fn the_document_holds_a_number_for_every_measure() {
    let bots = Some(Bots {
        orders: 9,
        callback_failures: 0,
        orders_hash: 0xdef,
    });
    let fastest = Duration::from_nanos(1);
    let one = Played::new(1, End { bots, ..end(300) }, fastest).expect("a timed match");
    let summary = Summary::of(&[one]).expect("a match");
    let told = document(&BENCH, &[("engine", "interp".to_owned())], &[one], &summary);
    let entry = &told["matches"][0];
    for (place, name) in [
        (&told, "mean_speedup"),
        (&told, "median_speedup"),
        (&told, "aggregate_speedup"),
        (&told, "sim_secs"),
        (&told, "wall_secs"),
        (entry, "speedup"),
        (entry, "ticks_per_second"),
        (entry, "wall_secs"),
    ] {
        assert!(
            place[name].as_f64().is_some_and(f64::is_finite),
            "{name}: {told:#}"
        );
    }
    assert_eq!(told["setting"]["engine"], "interp");
    assert_eq!(
        (&entry["ticks"], &entry["orders"]),
        (&Value::from(300), &Value::from(9))
    );
    assert_eq!(entry["orders_hash"], "0x0000000000000def");
}
