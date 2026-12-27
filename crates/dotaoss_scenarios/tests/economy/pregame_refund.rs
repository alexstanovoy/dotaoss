//! How long what was bought before the start sells for its full price.

use dotaoss_proto::{HeroId, Ticks};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// What the shop pays for Blades of Attack (450) bought at the second `bought`, at each of the
/// seconds `sold` of the time before the start.
fn paid<const N: usize>(bought: u64, sold: [f64; N]) -> [Option<i32>; N] {
    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = Ticks::new(90 * 30))
        .seats([Seat::rad(HeroId::AXE).gold(1000)])
        .build();
    s.advance(bought.s());
    s.hero(axe).buy("item_blades_of_attack");
    let start = bought as f64 + 0.034;
    let mut now = start;
    sold.map(|at| {
        s.advance((at - now).s());
        now = at;
        s.view(axe).item("item_blades_of_attack").sell_price()
    })
}

#[test]
#[ignore = "pv3 RED: what the first 30 s bought loses its full price at the 30th second (live act: 450 paid at 9, 11, 20 and 38 s and 225 at 41 s; dotaoss 225 from 30 s on)"]
fn what_the_first_seconds_bought_sells_in_full_until_the_fortieth() {
    // Live 7029 counts what was bought before the 30th second as bought then, and gives the
    // usual ten seconds from there: `sold - max(bought, 30) <= 10`.
    assert_eq!(
        paid(5, [20.0, 29.0, 31.0, 39.5, 40.5]),
        [450, 450, 450, 450, 225].map(Some)
    );
}

/// The other half of the rule, which holds: ten seconds for what is bought later.
#[test]
fn what_is_bought_after_the_thirtieth_second_sells_in_full_for_ten() {
    assert_eq!(paid(32, [41.5, 42.5]), [450, 225].map(Some));
}
