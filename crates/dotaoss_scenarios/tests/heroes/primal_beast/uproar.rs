//! Primal Beast Uproar (E) & Scepter breaking waves scenarios (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Vec2,
};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn primal_beast_uproar_ranks_allied_dmg_l15l_l20l_dispel_bkb_slow_and_break() {
    // Build 7029 Uproar:
    //   damage_limit = 50, stack_limit = 6, bonus_damage_per_stack = 10/20/30/40,
    //   roared_bonus_armor = 2/3/4/5 (+6 L15L -> 8/9/10/11), roar_duration = 7s (CD = 7s),
    //   move_slow_per_stack = 4/6/8/10% for 3.0s (Basic dispellable, dormant under BKB),
    //   L20L Basic self-dispel on roar, Break prevents gaining stacks.
    let (mut s, [pb, ally, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(20)
            .learn(Ab::UPROAR, 4)
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>())
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::ORACLE)
            .offset(-200, 0)
            .level(7)
            .learn(Ab::PURIFYING_FLAMES, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(260)
            .level(15)
            .learn(Ab::VOID, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(260, 160)
            .level(1)
            .items(["item_black_king_bar", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Break prevents gaining Uproar stacks from incoming hero damage (cannot roar at 0 stacks).
    s.break_passives(pb, 2.s());
    s.hero(ally).cast_on(Ab::PURIFYING_FLAMES, pb).until_cast();
    s.hero(pb).try_cast(Ab::UPROAR).allow_rejected();
    s.observe(pb).has_effect(Ef::UPROAR_ROAR).assert_false();
    s.advance(2.2.s());

    // 2. Allied hero spell (Purifying Flames) + 2x enemy hero spells (Void) build 3 stacks!
    s.hero(ally)
        .refresh_hero(true, true)
        .cast_on(Ab::PURIFYING_FLAMES, pb)
        .until_cast();
    for _ in 0..2 {
        s.hero(foe)
            .refresh_hero(true, true)
            .cast_on(Ab::VOID, pb)
            .until_cast();
        s.advance(200.ms());
    }
    s.observe(pb)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();

    // 3. Roar with 3 stacks: +120 atk dmg (149 -> 269), +33 armor (7.67 -> 40.67), 7s CD,
    //    L20L Basic self-dispel removes Void, enemy slowed -30%, BKB'd enemy gets dormant slow.
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(pb).cast(Ab::UPROAR).until_cast();
    s.observe(pb).has_effect(Ef::UPROAR_ROAR).assert_true();
    s.observe(pb)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_false();
    s.observe(pb)
        .ability(Ab::UPROAR)
        .cooldown
        .assert_in(Interval::data(
            "Uproar 7.0s cooldown on cast",
            6.5.s()..=7.0.s(),
        ));
    s.observe(pb)
        .attack_damage
        .assert_in(Interval::data("L20 PB + 3x40 Uproar dmg = ~269", 265..=273));
    s.observe(pb).armor.assert_in(Interval::data(
        "L20 PB + 3x11 L15L Uproar armor = ~40.67",
        fx(40)..=fx(42),
    ));
    s.observe(foe).has_effect(Ef::UPROAR_SLOW).assert_true();
    s.observe(bkb_foe).has_effect(Ef::UPROAR_SLOW).assert_true();
    s.observe(bkb_foe).move_speed.assert_eq(fx(290));

    // Basic dispel removes Uproar slow on enemy; roar buff persists past 6.5s and expires by 7.4s.
    s.hero(foe).dispel(false, false);
    s.observe(foe).has_effect(Ef::UPROAR_SLOW).assert_false();
    s.advance(6.5.s());
    s.observe(pb).has_effect(Ef::UPROAR_ROAR).assert_true();
    s.advance(0.9.s());
    s.observe(pb).has_effect(Ef::UPROAR_ROAR).assert_false();
}

#[test]
fn primal_beast_uproar_scepter_waves_damage_break_bkb_and_dispel() {
    // Scepter Uproar: 3 radial waves of 2 projectiles/stack (85 Magical dmg, 2.5s Basic-dispellable Break).
    // Waves deal reduced Magical damage through BKB, apply Break to non-BKB enemies (NOT BKB enemies).
    let (mut s, [pb, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::UPROAR, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(220)
            .level(1)
            .items(["item_dagon_5", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(-220, 0)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Build 3 stacks so waves cover all cardinal directions reliably (6 projectiles/wave).
    for _ in 0..3 {
        s.hero(foe)
            .refresh_hero(true, true)
            .use_item_on("item_dagon_5", pb)
            .until_cast();
    }
    s.hero(pb).refresh_hero(false, true);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();

    let m = s.checkpoint();
    s.hero(pb).cast(Ab::UPROAR).until_cast();
    s.wait_status(foe, StatusFlags::BROKEN);
    s.advance(100.ms());
    s.observe(foe).broken.assert_true();
    s.observe(bkb_foe).broken.assert_false();
    // Basic dispel removes Scepter Uproar Break.
    s.hero(foe).dispel(false, false);
    s.observe(foe).broken.assert_false();

    // Wait for waves to pass bkb_foe -> reduced Magical damage hits through BKB!
    s.advance(600.ms());
    s.observe_damage_since(m, bkb_foe)
        .by_ability(Ab::UPROAR)
        .assert_in(Interval::data(
            "Scepter Uproar wave hits BKB'd foe",
            18..=90,
        ));
}

#[test]
#[ignore = "pv3 RED: Scepter Uproar Break maps to non-existent modifier_primal_beast_uproar_break instead of modifier_break"]
fn primal_beast_uproar_scepter_break_uses_generic_modifier_break() {
    // Live Dota 7029: Scepter Uproar waves apply the generic `modifier_break` (NOT
    // `modifier_primal_beast_uproar_break`, which does not exist in live Dota).
    // DotaOSS `ids.txt:1381` maps `Ef::UPROAR_BREAK` to `modifier_primal_beast_uproar_break`.
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::UPROAR, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(220)
            .level(1)
            .items(["item_dagon_5", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    for _ in 0..3 {
        s.hero(foe)
            .refresh_hero(true, true)
            .use_item_on("item_dagon_5", pb)
            .until_cast();
    }
    s.hero(pb).refresh_hero(false, true);
    s.hero(pb).cast(Ab::UPROAR).until_cast();
    s.wait_status(foe, StatusFlags::BROKEN);
    s.advance(100.ms());
    // Positive control: foe IS Broken in both engines.
    s.observe(foe).broken.assert_true();
    // Live Dota 7029 uses `modifier_break`, so `modifier_primal_beast_uproar_break` is false!
    s.observe(foe).has_effect(Ef::UPROAR_BREAK).assert_false();
}

#[test]
fn primal_beast_uproar_and_trample_do_not_cancel_tp_scroll() {
    // Build 7029 Uproar and Trample are NO_TARGET | IMMEDIATE | IGNORE_CHANNEL: casting either one
    // mid TP Scroll keeps the channel, and Primal Beast still lands ~11600u away at the fountain.
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(10)
            .learn(Ab::UPROAR, 4)
            .learn(Ab::TRAMPLE, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1500).held().no_auto_attack(),
    ])
    .build();
    let start_pos = arena_east(0);
    let radiant_fountain = Vec2::from_ints(1760, 2278);

    // Two 120 Pure hits grant Uproar stacks (damage_limit = 50) so Uproar is castable.
    s.hero(foe).hit(pb, 120, DamageKind::Pure);
    s.hero(foe).hit(pb, 120, DamageKind::Pure);
    s.advance(100.ms());
    s.hero(pb).refresh_hero(true, true);
    s.hero(pb)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, radiant_fountain);
    s.advance(1.s());
    s.hero(pb).cast(Ab::UPROAR).until_cast();
    s.observe(pb).has_effect(Ef::UPROAR_ROAR).assert_true();
    s.advance(3.s());
    s.observe(pb).pos.assert_outside(start_pos, fx(2000));

    s.hero(pb)
        .at(start_pos)
        .stop()
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s.hero(pb)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, radiant_fountain);
    s.advance(1.s());
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    s.advance(3.s());
    s.observe(pb).pos.assert_outside(start_pos, fx(2000));
}
