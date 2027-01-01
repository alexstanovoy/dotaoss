//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Dust of Appearance (`item_dust`).
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::{dire, duel};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn dust_reveals_damages_invisible_only_slows_and_lingers() {
    // Dust of Appearance (`item_dust`, cost 80):
    //   CD 30.0s, radius 1050 (AoE-scalable), zone duration 12.0s, linger 8.0s,
    //   slow -20% (ONLY while invisible!), damage 25 Magical (ONLY to invisible enemies!).
    // Lion L1: MS 290, MR 27.375% -> 25 magic = 25 * 0.72625 = 18.15 -> 18..19.
    // Visible enemy inside Dust zone: gets `modifier_item_dustofappearance`, takes 0 damage, NOT slowed (290 MS)!
    let (mut s, [caster, inv_foe, vis_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dust"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_shadow_amulet"),
        Seat::dire(HeroId::LION).level(1).east(500),
    ])
    .passive()
    .build();

    s.observe(caster).item("item_dust").charges.assert_eq(1);

    // Put inv_foe into Shadow Amulet invisibility (1.25s fade -> invisible at 1.5s, MS 188.5).
    s.hero(inv_foe)
        .use_item_on("item_shadow_amulet", inv_foe)
        .until_cast();
    s.advance(1.5.s());
    s.observe(inv_foe).invisible.assert_true();

    // Cast Dust at ARENA_WEST -> consumes single charge.
    let m = s.checkpoint();
    s.hero(caster).use_item("item_dust").until_cast();
    s.advance(100.ms());
    s.observe(caster).item("item_dust").has.assert_false();

    // Both foes in 1050u receive `modifier_item_dustofappearance`.
    s.observe(inv_foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();
    s.observe(vis_foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();

    // Invisible foe took 25 magical dmg (18..19 after 27.375% MR) and is slowed by extra -20% (-55% total = 130.5 MS).
    s.observe_damage_since(m, inv_foe)
        .by_item("item_dust")
        .assert_in(Interval::data(
            "Dust 25 magical on invisible Lion (27.375% MR) = 18.15",
            18..=19,
        ));
    s.observe(inv_foe).move_speed.assert_in(Interval::data(
        "Invisible Lion under Shadow Amulet (-35%) + Dust (-20%) = 290 * 0.45 = 130.5",
        Fixed::from_ratio(129, 1)..=Fixed::from_ratio(132, 1),
    ));

    // Visible foe took 0 damage and is NOT slowed (290 MS)!
    s.observe_damage_since(m, vis_foe).assert_eq(0);
    s.observe(vis_foe).move_speed.assert_eq(fx(290));

    // Move vis_foe outside the 1050u zone (to east 1400): Dust lingers for 8.0s, then expires!
    s.hero(vis_foe).at(arena_east(1400));
    s.advance(4.s());
    s.observe(vis_foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();
    s.advance(4.5.s());
    s.observe(vis_foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_false();
}

#[test]
fn dust_aoe_scaling_zone_reentry_dispel_and_sharing() {
    // 1. Dust radius (1050u) scales with AoE bonus (Gleipnir +60 -> 1110u):
    //    enemy at east(1080) is OUTSIDE base 1050u (control), INSIDE Gleipnir 1110u!
    // 2. Basic dispel removes `modifier_item_dustofappearance`, and re-entering the active 12s
    //    zone re-applies it.
    // 3. Dust is fully shareable (`give_item` to ally -> ally can cast it).
    let (mut s, [caster, ally, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dust"),
        Seat::rad(HeroId::LION).level(1).east(100),
        Seat::dire(HeroId::LION).level(1).east(1080),
    ])
    .passive()
    .build();

    // Control without AoE bonus: enemy at 1080u (>1050u) is NOT dusted.
    s.hero(caster).use_item("item_dust").until_cast();
    s.advance(100.ms());
    s.observe(far_foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_false();

    // With Gleipnir (+60 AoE -> 1110u): grant new Dust THEN refresh so its 30s CD is cleared!
    s.hero(caster)
        .item("item_gungir")
        .item("item_dust")
        .refresh();
    s.advance(100.ms());
    s.hero(caster).use_item("item_dust").until_cast();
    s.advance(100.ms());
    s.observe(far_foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();

    // Move far_foe out of zone -> basic dispel cleanly strips Dust debuff.
    s.hero(far_foe).at(arena_east(1400));
    s.advance(100.ms());
    s.dispel(far_foe, false, false);
    s.advance(100.ms());
    s.observe(far_foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_false();

    // Walk back into active 12s zone (at east 500) -> zone re-applies Dust debuff!
    s.hero(far_foe).at(arena_east(500));
    s.advance(200.ms());
    s.observe(far_foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();

    // Shareability: give Dust to ally -> ally holds and casts it.
    s.hero(caster).item("item_dust").refresh();
    s.advance(100.ms());
    s.hero(caster).put_item("item_dust", ally);
    s.advance(500.ms());
    s.observe(ally).item("item_dust").has.assert_true();
    s.hero(ally).use_item("item_dust").until_cast();
    s.observe(ally).item("item_dust").has.assert_false();
}

#[test]
fn dust_silence_allows_mute_blocks_and_last_charge_consumes() {
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dust"),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    // Silenced -> CAN cast Dust, last charge consumes item.
    s.hero(caster)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(caster).use_item("item_dust").until_cast();
    s.observe(caster).item("item_dust").has.assert_false();
    s.observe(foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();

    // Muted -> Dust refused (hard-stopping check last).
    s.hero(caster).item("item_dust").refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item("item_dust")
        .expect_any_rejected();
    s.observe(caster).item("item_dust").has.assert_true();
}

#[test]
fn dust_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`IMMEDIATE | NO_TARGET` without `IGNORE_CHANNEL`): the item stays unused
    // mid-channel and the caster teleports, then the order runs.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dust")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    s.hero(lion).use_item("item_dust").until_cast();
    s.observe(lion).item("item_dust").has.assert_false();
    s.hero(lion).item("item_dust");
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_item("item_dust");
    s.advance(800.ms());
    s.observe(lion).item("item_dust").has.assert_true();
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}

/// Dust on a visible enemy who THEN turns invisible (Shadow Blade), plus Dust on an invisible
/// BKB enemy, plus 12s ground zone expiry.
#[test]
fn dust_delayed_invis_bkb_interaction_and_zone_expiry() {
    let (mut s, [caster, late_inv, bkb_inv]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dust"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_invis_sword"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(450)
            .item("item_invis_sword")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Put bkb_inv into BKB FIRST, then Shadow Blade (+20% MS -> 348) so BKB doesn't break invis!
    s.hero(bkb_inv).use_item("item_black_king_bar").until_cast();
    s.hero(bkb_inv).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(bkb_inv).invisible.assert_true();
    s.observe(bkb_inv).debuff_immune.assert_true();

    // Cast Dust: late_inv is visible (0 dmg, 290 MS); bkb_inv is invisible + BKB!
    let m0 = s.checkpoint();
    s.hero(caster).use_item("item_dust").until_cast();
    s.advance(100.ms());
    s.observe(late_inv)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();
    s.observe_damage_since(m0, late_inv).assert_eq(0);
    s.observe(late_inv).move_speed.assert_eq(fx(290));

    // Check bkb_inv: Dust applies debuff and mitigated 25 magic through BKB (25 * 0.72625 * 0.4 = 7.26 -> 7..8),
    // while BKB blocks the -20% slow so Shadow Blade (+16% MS) keeps MS at 290 * 1.16 = 336.4!
    s.observe(bkb_inv)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();
    s.observe_damage_since(m0, bkb_inv)
        .by_item("item_dust")
        .assert_in(Interval::data("Dust 25 magic through BKB (7..8)", 7..=8));
    s.observe(bkb_inv)
        .move_speed
        .assert_eq(Fixed::from_ratio(3364, 10));

    // Now late_inv pops Shadow Blade (+16% MS) WHILE already dusted: Dust reveals it
    // (invisible = false), applies -20% slow (290 * 0.96 = 278.4 MS), and deals 0 delayed damage.
    let m_late = s.checkpoint();
    s.hero(late_inv).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(late_inv).invisible.assert_false();
    s.observe(late_inv)
        .move_speed
        .assert_eq(Fixed::from_ratio(2784, 10));
    s.observe_damage_since(m_late, late_inv)
        .by_item("item_dust")
        .assert_eq(0);

    // Move late_inv out, wait past 12.0s zone expiry -> re-entering cast spot does NOT re-dust!
    s.hero(late_inv).at(arena_east(1500));
    s.advance(12.2.s());
    s.observe(late_inv)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_false();
    s.hero(late_inv).at(arena_east(200));
    s.advance(300.ms());
    s.observe(late_inv)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_false();
}

/// Basic-dispelling Dust while still standing inside the 12s Dust area re-applies
/// `modifier_item_dustofappearance`, but does NOT deal a second instance of 25 magic reveal damage.
#[test]
fn dust_standing_zone_reapply_after_dispel_deals_no_second_damage() {
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dust"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_invis_sword"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: initial Dust cast on invisible Lion applies debuff and deals 18..19 magic damage.
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    let m0 = s.checkpoint();
    s.hero(caster).use_item("item_dust").until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();
    s.observe_damage_since(m0, foe)
        .by_item("item_dust")
        .assert_in(Interval::data(
            "Control: first Dust reveal 25 magic (18..19)",
            18..=19,
        ));

    // Subject: basic-dispel Dust while still standing inside the 12s zone -> debuff re-applies,
    // but live Dota 7029 deals 0 additional magic damage (dotaoss deals 19).
    let m1 = s.checkpoint();
    s.dispel(foe, false, false);
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(EffectId::DUST_OF_APPEARANCE)
        .assert_true();
    s.observe_damage_since(m1, foe)
        .by_item("item_dust")
        .assert_eq(0);
}

const SHADOW_BLADE: &str = "item_invis_sword";

/// Dust of Appearance takes the invisibility of a hero no debuff can touch, though not his speed.
#[test]
#[ignore = "pv3 RED: Dust of Appearance leaves a debuff-immune hero invisible"]
fn dust_reveals_an_invisible_hero_who_is_debuff_immune() {
    let (mut s, [sven, foe]) = duel(
        Seat::rad(HeroId::SVEN).level(10).item("item_dust"),
        dire(HeroId::PUDGE, 600).items(["item_black_king_bar", SHADOW_BLADE]),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).use_item(SHADOW_BLADE).until_cast();
    s.advance(600.ms());
    s.observe(foe).invisible.assert_true();
    s.hero(sven).use_item("item_dust").until_cast();
    s.advance(200.ms());
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe).invisible.assert_false();
}

/// How many zones of `inflictor` `viewer` sees.
fn zones(s: &TestServer, viewer: SeatHandle, inflictor: Inflictor) -> usize {
    s.view_of(viewer)
        .ground_zones
        .iter()
        .filter(|zone| zone.inflictor == inflictor)
        .count()
}

#[test]
#[ignore = "pv3 RED: no client is shown the cloud of a Dust of Appearance"]
fn a_cloud_of_dust_is_a_zone_while_it_hangs() {
    let (mut s, [user, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::DUST_OF_APPEARANCE),
        Seat::dire(HeroId::AXE).east(700),
    ])
    .passive()
    .build();
    s.hero(user)
        .use_item(ItemId::DUST_OF_APPEARANCE)
        .until_cast();
    s.advance(100.ms());
    let dust = Inflictor::Item(ItemId::DUST_OF_APPEARANCE);
    assert_eq!(zones(&s, user, dust), 1);
}
