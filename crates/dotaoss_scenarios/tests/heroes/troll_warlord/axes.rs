//! Whirling Axes (Ranged & Melee) E2E scenarios for Troll Warlord (Dota 7.42a build 7029).

use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{fx, me};

const RADIANT_FOUNTAIN: Vec2 = Vec2::from_ints(1760, 2278);

#[test]
fn whirling_axes_ranged_rank_sweep_talents_scepter_gleipnir_linkens_and_bkb() {
    // R1..R4: 60/80/100/120 Magic (+160 L20L = 280), mana 50 (20 Scepter), CD 9s (4s Scepter),
    // 40% slow for 2.5/3.0/3.5/4.0s (+2.5s L10R = 6.5s), Basic-dispellable, ignores Linken's/Lotus,
    // Scepter Basic-dispels enemy Ghost Scepter BEFORE damage, Gleipnir widens axe_width (+75),
    // BKB takes 60% MR magic damage and only L25R pierces BKB for the slow.
    let (mut s, [troll, foe, foe2]) = TestServer::arena([
        me().level(25).no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(200, 100))
            .level(15)
            .skills(&[(Ab::WARCRY, 4)])
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    for &(rank, dmg) in &[(1, 40), (2, 54), (3, 67), (4, 80)] {
        s.hero(troll)
            .learn(Ab::WHIRLING_AXES_RANGED, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(troll)
            .cast_on(Ab::WHIRLING_AXES_RANGED, arena_east(350))
            .until_cast();
        s.advance(400.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::WHIRLING_AXES_RANGED)
            .assert_eq(dmg);
        s.observe(troll).mana.assert_eq(469);
        s.observe(troll)
            .ability(Ab::WHIRLING_AXES_RANGED)
            .cooldown
            .assert_in(Interval::data(
                "Ranged Axes 9s CD - 0.4s elapsed (±3 ticks)",
                Duration::from_millis(8450)..=Duration::from_millis(8750),
            ));
        s.observe(foe)
            .has_effect(Ef::WHIRLING_AXES_SLOW)
            .assert_true();
        s.observe(foe).move_speed.assert_eq(fx(174));
        if rank == 4 {
            s.advance(3.3.s());
            s.observe(foe)
                .has_effect(Ef::WHIRLING_AXES_SLOW)
                .assert_true();
            s.advance(500.ms());
            s.observe(foe)
                .has_effect(Ef::WHIRLING_AXES_SLOW)
                .assert_false();
        } else {
            s.dispel(foe, false, false);
            s.advance(100.ms());
            s.observe(foe)
                .has_effect(Ef::WHIRLING_AXES_SLOW)
                .assert_false();
        }
    }

    // L20L (+160 dmg -> 280 * 0.668 = 187), L10R (+2.5s slow -> 6.5s).
    s.hero(troll)
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    let m = s.checkpoint();
    s.hero(troll)
        .cast_on(Ab::WHIRLING_AXES_RANGED, arena_east(350))
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_AXES_RANGED)
        .assert_eq(187);
    s.advance(5.8.s());
    s.observe(foe)
        .has_effect(Ef::WHIRLING_AXES_SLOW)
        .assert_true();
    s.advance(900.ms());
    s.observe(foe)
        .has_effect(Ef::WHIRLING_AXES_SLOW)
        .assert_false();

    // Scepter: mana 20 (519 -> 499), CD 4s, Basic-dispels enemy Ghost Scepter BEFORE damage.
    s.hero(troll).scepter().refresh_hero(true, true);
    s.hero(foe)
        .item("item_ghost")
        .use_item("item_ghost")
        .until_cast();
    s.advance(100.ms());
    s.observe(foe).ethereal.assert_true();
    let m = s.checkpoint();
    s.hero(troll)
        .cast_on(Ab::WHIRLING_AXES_RANGED, arena_east(350))
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_AXES_RANGED)
        .assert_eq(185);
    s.observe(foe).ethereal.assert_false();
    s.observe(troll).mana.assert_eq(499);
    s.observe(troll)
        .ability(Ab::WHIRLING_AXES_RANGED)
        .cooldown
        .assert_in(Interval::data(
            "Scepter Ranged Axes 4s CD - 0.4s elapsed (±3 ticks)",
            Duration::from_millis(3450)..=Duration::from_millis(3750),
        ));

    // Linken's Sphere and Lotus Orb are ignored on unit-targeted Ranged Whirling Axes.
    s.hero(troll).refresh_hero(true, true);
    s.hero(foe)
        .item("item_sphere")
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(troll)
        .cast_on(Ab::WHIRLING_AXES_RANGED, foe)
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_AXES_RANGED)
        .assert_eq(179);
    s.observe(foe).item("item_sphere").cooldown.assert_eq(0.s());
    s.observe(troll)
        .has_effect(Ef::WHIRLING_AXES_SLOW)
        .assert_false();

    // BKB without L25R: takes 60% MR magic damage (72) and slow is blocked (MS stays 290).
    // With L25R (`TalentSlot::of::<7>()`): slow pierces BKB (MS drops to 174).
    s.dispel(foe, false, false);
    s.hero(troll).refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(troll)
        .cast_on(Ab::WHIRLING_AXES_RANGED, arena_east(350))
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_AXES_RANGED)
        .assert_eq(72);
    s.observe(foe).move_speed.assert_eq(fx(290));

    s.hero(troll)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.dispel(foe, false, false);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(troll)
        .cast_on(Ab::WHIRLING_AXES_RANGED, arena_east(350))
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_AXES_RANGED)
        .assert_eq(72);
    s.observe(foe).move_speed.assert_eq(fx(174));

    // Gleipnir (+75 AoE) widens Ranged axe_width: Troll at (0,-100) aims east -> foe2 at (200,100)
    // misses bare (0) and is hit with Gleipnir (198 on Sven).
    s.hero(troll)
        .at(arena_offset(0, -100))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe2)
        .at(arena_offset(200, 100))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(troll)
        .cast_on(Ab::WHIRLING_AXES_RANGED, arena_offset(400, -100))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m, foe2)
        .by_ability(Ab::WHIRLING_AXES_RANGED)
        .assert_eq(0);

    s.hero(troll).item("item_gungir").refresh_hero(true, true);
    let m = s.checkpoint();
    s.hero(troll)
        .cast_on(Ab::WHIRLING_AXES_RANGED, arena_offset(400, -100))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m, foe2)
        .by_ability(Ab::WHIRLING_AXES_RANGED)
        .assert_eq(198);
}

#[test]
#[ignore = "pv3 RED: Whirling Axes (Ranged) snapshots Kaya spell amp on cast in dotaoss (198 vs live dynamic 187 when Kaya backpacked mid-flight)"]
fn whirling_axes_ranged_kaya_spell_amp_is_dynamic_not_snapshotted() {
    let (mut s, [troll, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::WHIRLING_AXES_RANGED, 4)
            .item(ItemId::KAYA)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(850)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.hero(troll).talent(TalentSlot::of::<4>());
    s.advance(200.ms());

    // Positive control: Kaya kept equipped -> +6% amplified damage (198) in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(troll)
        .cast_on(Ab::WHIRLING_AXES_RANGED, arena_east(850))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::WHIRLING_AXES_RANGED)
        .assert_eq(198);

    // Backpacking Kaya mid-flight (~0.57s flight to 850u, backpacked at +0.2s):
    // live Dota 7029 evaluates spell amp dynamically on impact (187); dotaoss snapshots (198).
    s.hero(troll).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_dyn = s.checkpoint();
    s.hero(troll)
        .cast_on(Ab::WHIRLING_AXES_RANGED, arena_east(850))
        .until_cast();
    s.advance(200.ms());
    s.hero(troll).backpack(ItemId::KAYA, 0);
    s.advance(700.ms());
    s.observe_damage_since(m_dyn, foe)
        .by_ability(Ab::WHIRLING_AXES_RANGED)
        .assert_eq(187);
}

#[test]
fn whirling_axes_melee_rank_sweep_scepter_refresher_gleipnir_bkb_and_death() {
    // Tested at 400u (where both engines hit cleanly by t=1.6s; the 250u inner-hole bug and
    // 530u/618u outer-overreach bug are isolated in dedicated RED tests below).
    let (mut s, [troll, foe, foe2]) = TestServer::arena([
        me().level(25).no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(490)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // R1..R4 Melee damage (75/120/165/210 * ~0.668 = 50/80/110/140), mana 50, CD 9s, 60% blind 5.0s,
    // hits each target only ONCE over full 3.0s whirl, Basic-dispellable.
    for &(rank, dmg) in &[(1, 50), (2, 80), (3, 110), (4, 140)] {
        s.hero(troll)
            .learn(Ab::WHIRLING_AXES_RANGED, 1)
            .refresh_hero(true, true);
        s.hero(troll).cast(Ab::SWITCH_STANCE);
        s.advance(200.ms());
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
        s.observe(troll).mana.assert_eq(469);
        s.advance(1.6.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::WHIRLING_AXES_MELEE)
            .assert_eq(dmg);
        s.observe(troll)
            .ability(Ab::WHIRLING_AXES_MELEE)
            .cooldown
            .assert_in(Interval::data(
                "Melee Axes 9s CD - 1.6s elapsed (±3 ticks)",
                Duration::from_millis(7250)..=Duration::from_millis(7550),
            ));
        s.observe(foe)
            .has_effect(Ef::WHIRLING_AXES_BLIND)
            .assert_true();
        if rank == 4 {
            let m_rest = s.checkpoint();
            s.advance(1.8.s());
            s.observe_damage_since(m_rest, foe)
                .by_ability(Ab::WHIRLING_AXES_MELEE)
                .assert_eq(0);
            s.advance(1.2.s());
            s.observe(foe)
                .has_effect(Ef::WHIRLING_AXES_BLIND)
                .assert_true();
            s.advance(2.2.s());
            s.observe(foe)
                .has_effect(Ef::WHIRLING_AXES_BLIND)
                .assert_false();
        } else {
            s.advance(1.6.s());
            s.dispel(foe, false, false);
            s.hero(troll).cast(Ab::SWITCH_STANCE);
            s.advance(200.ms());
            s.observe(foe)
                .has_effect(Ef::WHIRLING_AXES_BLIND)
                .assert_false();
        }
    }

    // L20L (+160 -> 370 * 0.668 = 247), L10R (+2.5s blind -> 7.5s), Gleipnir reaches 490u (foe2).
    s.hero(troll)
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<1>())
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(247);
    s.observe_damage_since(m, foe2)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(261);
    s.advance(4.8.s());
    s.observe(foe)
        .has_effect(Ef::WHIRLING_AXES_BLIND)
        .assert_true();
    s.advance(2.2.s());
    s.observe(foe)
        .has_effect(Ef::WHIRLING_AXES_BLIND)
        .assert_false();

    // Scepter Melee: mana 25, CD 4s, Basic-dispels self Root (Atos); Refresher double-cast hits twice!
    s.hero(troll)
        .scepter()
        .item("item_refresher")
        .refresh_hero(true, true);
    s.hero(foe)
        .item("item_rod_of_atos")
        .refresh_hero(true, true)
        .use_item_on("item_rod_of_atos", troll)
        .until_effect(troll, Ef::ROD_OF_ATOS_DEBUFF);
    s.observe(troll).rooted.assert_true();
    let m = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(1.6.s());
    s.observe(troll).rooted.assert_false();
    s.hero(troll).use_item("item_refresher").until_cast();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(1.8.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(480);
    s.advance(2.0.s());

    // BKB takes reduced 60% MR magic damage (96) and Melee whirl stops immediately on Troll death.
    s.hero(troll).refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(1.8.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(96);
    s.advance(1.6.s());

    s.hero(troll).refresh_hero(true, true);
    s.hero(foe2)
        .at(arena_offset(800, 100))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_dead = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(200.ms());
    s.hero(foe).hit(troll, 50_000, Dk::Pure);
    s.advance(200.ms());
    s.hero(foe2).at(arena_offset(400, 100)).hold();
    s.advance(1.8.s());
    s.observe_damage_since(m_dead, foe2)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Whirling Axes (Melee) misses close enemies at 250u in dotaoss (0 dmg / no blind vs live 140 dmg + blind)"]
fn whirling_axes_melee_hits_close_enemy_at_250u() {
    let (mut s, [troll, foe_close, foe_ring]) = TestServer::arena([
        me().level(25)
            .learn(Ab::WHIRLING_AXES_RANGED, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(400, 100))
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());

    let m = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(1.8.s());

    // Control at (400, 100) (~412u): hits in both engines (140).
    s.observe_damage_since(m, foe_ring)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(140);

    // Live Dota 7029 hits close enemy at 250u (140 dmg + blind); dotaoss leaves a hollow donut (0).
    s.observe_damage_since(m, foe_close)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(140);
    s.observe(foe_close)
        .has_effect(Ef::WHIRLING_AXES_BLIND)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Whirling Axes (Melee) over-reaches outer radius by hit_radius (100u) in dotaoss, hitting 530u bare and 618u with Gleipnir (live 0 dmg)"]
fn whirling_axes_melee_does_not_overreach_outer_radius_bare_or_with_gleipnir() {
    let (mut s, [troll, foe_in, foe_out]) = TestServer::arena([
        me().level(25)
            .learn(Ab::WHIRLING_AXES_RANGED, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(440)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(520, 100))
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());

    // Bare (max_range 450): 440u hits in both (140 control); (520,100) (~530u) is 0 live vs 148 dotaoss.
    let m1 = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(3.2.s());
    s.observe_damage_since(m1, foe_in)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(140);
    s.observe_damage_since(m1, foe_out)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(0);

    // Gleipnir (+75 AoE -> 525): 490u hits in both (140 control); (610,100) (~618u) is 0 live vs 148 dotaoss.
    s.hero(troll).item("item_gungir").refresh_hero(true, true);
    s.hero(foe_out)
        .at(arena_offset(610, 100))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe_in)
        .at(arena_east(490))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(3.2.s());
    s.observe_damage_since(m2, foe_in)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(140);
    s.observe_damage_since(m2, foe_out)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Whirling Axes (Melee) snapshots Kaya spell amp on cast in dotaoss (149 vs live dynamic 140 when Kaya backpacked mid-whirl)"]
fn whirling_axes_melee_kaya_spell_amp_is_dynamic_not_snapshotted() {
    let (mut s, [troll, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::WHIRLING_AXES_RANGED, 4)
            .item(ItemId::KAYA)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());

    // Positive control: Kaya kept equipped -> +6% amplified damage (149) in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(1.8.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(149);
    s.advance(1.6.s());

    // Backpacking Kaya mid-whirl before foe enters 400u:
    // live Dota 7029 evaluates spell amp dynamically on impact (140); dotaoss snapshots (149).
    s.hero(troll).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(800))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_dyn = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(200.ms());
    s.hero(troll).backpack(ItemId::KAYA, 0);
    s.advance(200.ms());
    s.hero(foe).at(arena_east(400)).hold();
    s.advance(1.8.s());
    s.observe_damage_since(m_dyn, foe)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(140);
}

#[test]
#[ignore = "pv3 RED: an IMMEDIATE Whirling Axes (Melee) order issued mid-TP Scroll channel is dropped by live Dota 7029 (no whirl, no cooldown, TP completes); dotaoss (match_world.rs immediate-cast path) cancels the TP and whirls in place"]
fn whirling_axes_melee_order_mid_tp_scroll_is_dropped_and_tp_completes() {
    let (mut s, [troll, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::WHIRLING_AXES_RANGED, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());

    // Control: the same order outside a channel whirls and hits the foe at 400u in both engines.
    let m = s.checkpoint();
    s.hero(troll).cast(Ab::WHIRLING_AXES_MELEE).until_cast();
    s.advance(3.2.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_AXES_MELEE)
        .assert_eq(140);

    s.hero(troll).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(troll)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, RADIANT_FOUNTAIN);
    s.advance(500.ms());
    s.hero(troll)
        .try_cast(Ab::WHIRLING_AXES_MELEE)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(troll)
        .ability(Ab::WHIRLING_AXES_MELEE)
        .cooldown
        .assert_eq(0.s());
    s.advance(3.1.s());
    s.observe(troll).pos.assert_outside(ARENA_WEST, fx(500));
}
