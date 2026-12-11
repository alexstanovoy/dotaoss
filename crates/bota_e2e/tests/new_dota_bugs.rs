//! Intended-copy rules with tagged live divergences submitted for a Dota-bug ruling.

use bota_proto::{AbilityId as Ab, HeroId};
use bota_testkit::{Seat, TestServer, arena_east};

/// Proposed ruling: Dota's behavior is wrong when the otherwise identical level-18 double
/// gains six free points in every attribute. A perfect copy must retain its source's maximum health and mana.
/// This classification is submitted for the coordinator's ruling.
/// The source pools are 200 + 20*floor(20 + 17*2.2) = 1340 HP and
/// 75 + 12*floor(24 + 17*2.6) = 891 mana, before any attribute bonus ranks.
#[test]
fn skills_dota_bug_tempest_double_does_not_gain_free_attributes() {
    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(18)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.observe(arc).max_hp.assert_eq(1340);
    s.observe(arc).max_mana.assert_eq(891);
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(double)
        .max_hp
        .expect_dota_bug(
            "tempest-double-free-attributes",
            "Dota adds six free Strength points to the perfect copy",
        )
        .assert_eq(1340);
    s.observe(double)
        .max_mana
        .expect_dota_bug(
            "tempest-double-free-attributes",
            "Dota adds six free Intelligence points to the perfect copy",
        )
        .assert_eq(891);
}
