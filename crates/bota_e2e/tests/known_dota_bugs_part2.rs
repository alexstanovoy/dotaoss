//! Valve regressions confirmed on Dota 7.42a (build 6997).

use bota_proto::{AbilityId as Ab, HeroId};
use bota_testkit::{DurationExt, Seat, TestServer};

/// Dota 7.42a wrongly lets Echo Shell apply a reflected Sunder to a debuff-immune enemy.
/// The 7.33c patch rules out this target. `bota` enforces that rule in
/// `crates/bota_server/src/game/systems/terrorblade.rs:547` and settles only the original swap.
/// This is a spell reflection eligibility bug.
#[test]
fn dota_bug_echo_shell_sunder_respects_debuff_immunity() {
    let (mut s, [terrorblade, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::SUNDER, 3)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .level(18)
            .hp(400)
            .item("item_lotus_orb")
            .passive(),
    ])
    .build();
    s.hero(terrorblade)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(axe).use_item_on("item_lotus_orb", axe).until_cast();
    s.hero(terrorblade).cast_on(Ab::SUNDER, axe).until_cast();
    s.advance(450.ms());
    s.observe(terrorblade).debuff_immune.assert_true();
    s.observe(axe)
        .hp
        .assert_gt(s.observe(axe).max_hp.value() / 2);
    s.observe(terrorblade)
        .hp
        .expect_dota_bug(
            "dota-742a-echo-shell-sunder-debuff-immunity",
            "Echo Shell applies Sunder to a debuff-immune enemy and changes the original swap",
        )
        .assert_lt(s.observe(terrorblade).max_hp.value() / 2);
}
