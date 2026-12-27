//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Yasha (`item_yasha`)
//! and its paid recipe (`item_recipe_yasha`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, Fixed, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Yasha (`item_yasha`, 2000g = Blade of Alacrity 1000 + Band of Elvenskin 450 + Recipe 550):
/// +16 AGI (+2.6667 armor, +16 AS, +16 base dmg on AGI hero / +7.2 on Universal), +15 bonus AS,
/// +6% movement speed (non-stacking across Yasha lineage: 2x Yasha, SnY, YnK, Manta).
#[test]
fn yasha_auto_combine_stats_lineage_stacking_backpack_and_drop() {
    let (mut s, [am, abaddon, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1).at(ARENA_WEST),
        Seat::rad(HeroId::ABADDON).level(1).at(arena_offset(0, 140)),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(500)),
    ])
    .passive()
    .build();

    // L1 Anti-Mage (AGI): base AGI 25, armor 2 + 25/6 = 6.1667, dmg 29..33 + 25 = 54..58 (avg 56), MS 315.
    // L1 Abaddon (Universal): 21+22+19=62 attrs -> floor(62*0.45)=27 -> base avg 27+27=54, MS 325.
    s.observe(am).attack_damage.assert_eq(56);
    s.observe(am).move_speed.assert_eq(Fixed::from_int(315));
    s.observe(am).armor.assert_in(Interval::data(
        "L1 AM base armor 2 + 25/6 = 6.1667",
        Fixed::from_ratio(614, 100)..=Fixed::from_ratio(620, 100),
    ));
    s.observe(abaddon).attack_damage.assert_eq(54);

    // Auto-combine from Blade of Alacrity + Band of Elvenskin + Recipe Yasha -> Yasha!
    s.hero(am)
        .item("item_blade_of_alacrity")
        .item("item_boots_of_elves")
        .item("item_recipe_yasha");
    s.hero(abaddon).item("item_yasha");
    s.advance(100.ms());
    s.observe(am).item("item_yasha").has.assert_true();
    s.observe(am).item("item_recipe_yasha").has.assert_false();

    // 1x Yasha on AM: AGI 41 -> armor 2 + 41/6 = 8.8333, dmg 56+16 = 72, MS 315 * 1.06 = 333.9.
    s.observe(am).attack_damage.assert_eq(72);
    s.observe(am)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 106, 100));
    s.observe(am).armor.assert_in(Interval::data(
        "AM + 1x Yasha armor 2 + 41/6 = 8.8333",
        Fixed::from_ratio(880, 100)..=Fixed::from_ratio(887, 100),
    ));
    // Universal Abaddon + 16 AGI -> 78 attrs -> floor(78*0.45)=35 -> 27+35=62 dmg (+8), MS 325*1.06=344.5.
    s.observe(abaddon).attack_damage.assert_eq(62);
    s.observe(abaddon)
        .move_speed
        .assert_eq(Fixed::from_ratio(325 * 106, 100));

    // 2x Yasha on AM: AGI stacks (+32 -> dmg 88, armor 2 + 57/6 = 11.5), % MS does NOT stack (still 333.9!).
    s.hero(am).item("item_yasha");
    s.advance(100.ms());
    s.observe(am).attack_damage.assert_eq(88);
    s.observe(am)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 106, 100));
    s.observe(am).armor.assert_in(Interval::data(
        "AM + 2x Yasha armor 2 + 57/6 = 11.5",
        Fixed::from_ratio(1147, 100)..=Fixed::from_ratio(1153, 100),
    ));

    // Break & Mute do NOT disable Yasha stats or % MS.
    s.hero(axe).control(am, ControlKind::Break, 1.s());
    s.hero(axe).control(am, ControlKind::Mute, 1.s());
    s.advance(100.ms());
    s.observe(am).attack_damage.assert_eq(88);
    s.observe(am)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 106, 100));
    s.advance(1.1.s());

    // Yasha + Sange and Yasha (+10% MS): takes max 10% (315 * 1.10 = 346.5), NOT 16%!
    s.hero(am).item("item_sange_and_yasha");
    s.advance(100.ms());
    s.observe(am)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 110, 100));

    // Backpack slot 0 Yasha -> loses 16 AGI immediately (dmg 88+16(SnY)-16 = 88); wait 5.5s -> return -> 6s mute.
    s.hero(am)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(am).attack_damage.assert_eq(88);
    s.hero(am)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(am).attack_damage.assert_eq(88);
    s.advance(3.2.s());
    s.observe(am).attack_damage.assert_eq(104);

    // Drop Yasha adjacent -> loses 16 AGI (back to 88).
    s.hero(am).drop_item("item_yasha", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(am).attack_damage.assert_eq(88);
}

/// Yasha +31 total attack speed (+16 AGI + 15 bonus AS) accelerates attack cadence; Manta illusions
/// inherit Yasha's AGI, AS, and % MS (non-stacking with Manta's own 6% MS); foreign-owned Yasha is muted.
#[test]
fn yasha_attack_cadence_illusion_inheritance_and_foreign_mute() {
    let (mut s, [am, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1).at(ARENA_WEST),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 110)),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(140))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control cadence without Yasha: L1 AM BAT 1.4, base AS 100 + 25 AGI = 125 AS -> interval = 1.4/1.25 = 1.12s.
    // Starting from first landed hit, 3.0s window lands floor(3.0 / 1.12) = 2 follow-up hits (3 hits total; 54..58 * 0.8475 = 45..50/hit -> 135..150).
    let m0 = s.checkpoint();
    s.hero(am).attack(lion).until_hit_on(lion);
    s.advance(3.s());
    s.hero(am).stop();
    s.observe_damage_since(m0, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Control 3 hits in 3.0s at 125 AS (1.12s period): 3 * 45..50",
            135..=150,
        ));

    // With 2x Yasha (+32 AGI + 30 AS = +62 AS -> 187 AS; BAT 1.4/1.87 = 0.7487s; avg dmg 88 -> 72..77/hit).
    // Over 3.15s from first landed hit (clear of 4*0.7487=2.995s and below 4*0.814=3.256s):
    // 5 hits total (360..385)!
    s.hero(am).item("item_yasha").item("item_yasha");
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(am).attack(lion).until_hit_on(lion);
    s.advance(3.15.s());
    s.hero(am).stop();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "2x Yasha 5 hits in 3.15s at 187 AS (0.749s period): 5 * 72..77",
            360..=385,
        ));

    // Manta + Yasha: illusion inherits +16 AGI armor & non-stacking 6% MS (315 * 1.06 = 333.9).
    // AM (25) + 2x Yasha (32) + Manta (26) = 83 AGI -> armor = 2 + 83/6 = 15.8333.
    s.hero(am).item("item_manta");
    s.advance(100.ms());
    s.hero(am).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(am, 0);
    s.observe(ill)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 106, 100));
    s.observe(ill).armor.assert_in(Interval::data(
        "Illusion inherits 2x Yasha + Manta AGI armor = 2 + 83/6 = 15.8333",
        Fixed::from_ratio(1580, 100)..=Fixed::from_ratio(1587, 100),
    ));

    // Give Yasha to ally Lion (base MS 290, armor 3.0): foreign-owned -> muted!
    s.observe(ally).move_speed.assert_eq(Fixed::from_int(290));
    s.hero(am).put_item("item_yasha", ally);
    s.advance(500.ms());
    s.observe(ally).item("item_yasha").has.assert_true();
    s.observe(ally).move_speed.assert_eq(Fixed::from_int(290));
    s.observe(ally).armor.assert_eq(Fixed::from_int(3));
}
