//! Dota 7.42a (`build 7029`) parity tests for Dormant Curio (`item_dormant_curio`, Tier 1).

use dotaoss_proto::{Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

mod legacy_non_vscript;

#[test]
fn dormant_curio_grants_zero_passive_stats_and_is_inert_on_hero_and_manta_illusions() {
    // Dormant Curio (Tier 1, `item_potency: 30`% on next crafted neutral artifact):
    // - Carries ZERO direct stats of its own (HP, mana, armor, dmg, MS identical to bare hero
    //   when paired with the same Tier 1 enchantment!).
    // - Mute, Break, and Manta illusions leave all stats unchanged.
    // - Actual +30% Curio potency progression across crafting tiers is tested in `legacy_non_vscript.rs`
    //   because `vscript::recorder` does not yet serialize `curio_boost` or `Order::CraftNeutral`.
    let (mut s, [curio_hero, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .neutral(
                1,
                "item_dormant_curio",
                Some(item("item_enhancement_mystical")),
            )
            .item(ItemId::MANTA),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(200)
            .neutral(
                1,
                "item_polliwog_charm",
                Some(item("item_enhancement_mystical")),
            )
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // Lion L1 + Manta (+10 STR/INT, +26 AGI, +6% MS) + Mystical L1 (+0.8 mana regen):
    // Both heroes have identical max_hp = 760, max_mana = 423, armor = 22/3, avg dmg = 61, MS = 307.4!
    s.observe(curio_hero).max_hp.assert_eq(760);
    s.observe(ctrl).max_hp.assert_eq(760);
    s.observe(curio_hero).max_mana.assert_eq(423);
    s.observe(ctrl).max_mana.assert_eq(423);
    s.observe(curio_hero)
        .armor
        .assert_eq(Fixed::from_ratio(22, 3));
    s.observe(curio_hero).attack_damage.assert_eq(61);
    s.observe(curio_hero)
        .move_speed
        .assert_eq(Fixed::from_ratio(1537, 5)); // 290 * 1.06 = 307.4

    // Mute & Break leave stats untouched; Manta illusion matches control!
    s.hero(curio_hero).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(curio_hero).max_hp.assert_eq(760);
    s.observe(curio_hero).max_mana.assert_eq(423);
    s.advance(2.s());

    s.hero(curio_hero).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(curio_hero, 0);
    s.observe(ill).max_hp.assert_eq(760);
    s.observe(ill).max_mana.assert_eq(423);
}
