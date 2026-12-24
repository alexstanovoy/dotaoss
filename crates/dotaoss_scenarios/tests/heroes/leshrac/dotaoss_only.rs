//! What the client is told of Leshrac beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

/// The modifiers of Leshrac's told on a hero, in order.
fn told(s: &TestServer, seat: SeatHandle) -> Vec<&'static str> {
    s.view(seat)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("leshrac"))
        .collect()
}

#[test]
#[ignore = "pv3 RED: Nihilism is told under the names of Greater Lightning Storm, which no tooltip has: live Dota 7029 shows modifier_leshrac_decrepify_aura and modifier_leshrac_decrepify, dotaoss modifier_leshrac_greater_lightning_storm and modifier_leshrac_greater_lightning_storm_debuff"]
fn nihilism_goes_by_the_names_its_tooltips_have() {
    let (mut s, [leshrac, sven]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC).level(12).scepter(),
        Seat::dire(HeroId::SVEN).east(300),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(leshrac)
        .cast(Ab::GREATER_LIGHTNING_STORM)
        .until_cast();
    s.advance(500.ms());
    s.observe(sven).disarmed.assert_true();
    assert_eq!(
        [told(&s, leshrac), told(&s, sven)],
        [
            ["modifier_leshrac_decrepify_aura"],
            ["modifier_leshrac_decrepify"]
        ]
    );
}
