//! D (Aghanim's Scepter) — Tendril from Beyond (`bex_tendril` & `bex_tendril_strike`) scenarios.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{bex_passive_vs_axe, fx, use_bkb};

#[test]
fn bex_tendril_scepter_grant_pips_magic_immune_duration_and_scepter_drop() {
    // Scepter grants level 1, mana 250, CD 60s, 60 HP magic-immune pip ward (4/hero hit, 1/creep hit),
    // 22s lifetime. Dropping Scepter after spawning keeps Tendril alive while hiding/blocking recast!
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(12).held().no_auto_attack(),
        Seat::dire(HeroId::AXE).east(520).held().no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(520, 150)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(bex).ability(Ab::BEX_TENDRIL).level.assert_eq(0);
    s.hero(bex).item("item_ultimate_scepter");
    s.advance(100.ms());
    s.observe(bex).ability(Ab::BEX_TENDRIL).level.assert_eq(1);

    s.set_mana(bex, 500);
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    s.observe(bex).mana.assert_in(Interval::data(
        "Tendril mana 250 (500 -> 250 + 0.3s regen)",
        250..=253,
    ));
    s.observe(bex)
        .ability(Ab::BEX_TENDRIL)
        .cooldown
        .assert_eq(60.s());

    let tendril = s.summoned(bex, Ab::BEX_TENDRIL, "npc_dota_bex_tendril", 0);
    s.observe(tendril).max_hp.assert_eq(60);
    s.observe(tendril).hp.assert_eq(60);
    s.observe(tendril).debuff_immune.assert_true();

    // Magic immune: Lina's Dragon Slave deals 0 damage
    s.hero(lina).learn(Ab::DRAGON_SLAVE, 4);
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(400))
        .until_cast();
    s.advance(0.6.s());
    s.observe(tendril).hp.assert_eq(60);

    // Pip health (pip wards update HP directly without `entity_hurt`):
    // melee hero = 4 HP (60 -> 56), ranged hero = 4 HP (56 -> 52), lane creep = 1 HP (52 -> 51).
    s.hero(axe).attack(tendril);
    s.advance(1.1.s());
    s.hero(axe).stop();
    s.observe(tendril).hp.assert_eq(56);

    s.hero(lina).attack(tendril);
    s.advance(1.1.s());
    s.hero(lina).stop();
    s.observe(tendril).hp.assert_eq(52);

    let creep = s.spawn_demo_melee_creep(bex, Team::Dire, offset(arena_east(400), 0, -100));
    s.advance(100.ms());
    s.unit(creep).attack(tendril);
    s.advance(0.8.s());
    s.unit(creep).stop();
    s.observe(tendril).hp.assert_eq(51);

    // Drop Scepter adjacent to Bex: Tendril stays alive until 22s lifetime expiry!
    s.hero(bex).drop_item("item_ultimate_scepter", ARENA_WEST);
    s.advance(300.ms());
    s.observe(bex)
        .item("item_ultimate_scepter")
        .has
        .assert_false();
    s.observe(tendril).alive.assert_true();

    s.advance(16.s());
    s.observe(tendril).alive.assert_true();
    s.advance(7.s());
    s.observe(tendril).alive.assert_false();
}

#[test]
fn bex_tendril_strike_highest_madness_priority_damage_slow_repeat_and_owner_dead() {
    // Two enemies 300u from Tendril (east(400)): Sven (east(700), has Madness) vs Axe (east(100), 0 Madness).
    // Tendril slams East at Sven: 350 magical (~256 post-MR) + -100% slow (MS = 100 for 0.25s) + 0 dmg to Axe.
    // Second slam lands after 1.5s CD + 0.36s cast point (~512 total).
    // Even after Bex dies, Tendril continues slamming!
    let (mut s, [bex, axe_west, sven_east]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(12)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(100)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(700)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bex).attack(sven_east).until_hit_on(sven_east);
    s.hero(bex).at(ARENA_WEST).stop();
    s.observe(sven_east)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.observe(axe_west)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    let m = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    let _tendril = s.summoned(bex, Ab::BEX_TENDRIL, "npc_dota_bex_tendril", 0);

    s.wait_for_effect(sven_east, Ef::BEX_TENDRIL_SLOW, 3.5.s());
    s.observe(sven_east).move_speed.assert_eq(fx(100));
    s.observe_damage_since(m, sven_east)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data(
            "Tendril slam 350 magical vs Sven MR",
            252..=262,
        ));
    s.observe_damage_since(m, axe_west).assert_eq(0);

    // 0.25s slow expires cleanly by 0.5s
    s.advance(0.5.s());
    s.observe(sven_east)
        .has_effect(Ef::BEX_TENDRIL_SLOW)
        .assert_false();

    // 2nd slam lands after 1.5s CD + 0.36s cast point
    s.advance(2.s());
    s.observe_damage_since(m, sven_east)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data(
            "Two Tendril slams 700 magical vs Sven MR",
            504..=524,
        ));

    // Kill Bex while Tendril is alive: Tendril keeps slamming Sven for a 3rd hit!
    let m_dead = s.checkpoint();
    s.set_hp(bex, 10);
    s.hero(bex).damage(100, DamageKind::Pure);
    s.wait_death(bex);
    s.observe(bex).alive.assert_false();
    s.advance(2.2.s());
    s.observe_damage_since(m_dead, sven_east)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data("Tendril slams while Bex dead", 252..=262));
}

#[test]
fn bex_tendril_strike_range_800_and_bkb() {
    // 1. attack_range = 800: enemy at 920u (east(1320)) NOT struck; enemy at 720u (east(1120)) IS struck (~256)!
    // 2. BKB enemy takes 60%-MR-reduced damage (~102) and 0 slow/0 Madness!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(12, &[], 1320);
    s.hero(bex).scepter();
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    let m_out = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    let _t = s.summoned(bex, Ab::BEX_TENDRIL, "npc_dota_bex_tendril", 0);
    s.advance(2.5.s());
    s.observe_damage_since(m_out, axe).assert_eq(0);

    // Move Axe into 720u (east(1120)) -> struck for ~256
    s.hero(axe).at(arena_east(1120));
    let m_in = s.checkpoint();
    s.wait_for_effect(axe, Ef::BEX_TENDRIL_SLOW, 3.s());
    s.observe_damage_since(m_in, axe)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data(
            "Tendril slam at 720u (350 magic vs Axe MR)",
            250..=262,
        ));

    // Pop BKB on Axe -> takes 60% MR reduced damage (~102) and NO slow!
    s.advance(0.5.s());
    use_bkb(&mut s, axe);
    let m_bkb = s.checkpoint();
    s.advance(2.2.s());
    s.observe(axe)
        .has_effect(Ef::BEX_TENDRIL_SLOW)
        .assert_false();
    s.observe_damage_since(m_bkb, axe)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data(
            "Tendril slam vs BKB 60% MR (~102)",
            98..=108,
        ));
}

#[test]
#[ignore = "pv3 RED: Tendril Strike is NOT amplified by owner Bex's Kaya on live Dota 7029 (act 255 in 3/3 runs, = bare control 255) while dotaoss applies the owner's +6% spell amp (SOFT 270)"]
fn bex_tendril_strike_not_amplified_by_bex_kaya() {
    // Positive control: without Kaya, Tendril Strike deals 255..256 magical to L1 Axe in BOTH engines.
    // Failing contract: with Kaya (+6% spell amp) on Bex, live Dota 7029 ward still deals 255 (252..=260),
    // while dotaoss applies owner spell amp (`outgoing_spell_amp_bp(Some(owner))`) -> 270!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(12, &[], 700);
    s.hero(bex).scepter();
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    let m0 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    let _t = s.summoned(bex, Ab::BEX_TENDRIL, "npc_dota_bex_tendril", 0);
    s.wait_for_effect(axe, Ef::BEX_TENDRIL_SLOW, 3.s());
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data(
            "Control: Tendril slam 350 x (1 - 0.2725 Axe MR) = 254.6 without Kaya",
            254..=256,
        ));

    s.hero(bex).item(ItemId::KAYA);
    s.advance(0.5.s());
    let m1 = s.checkpoint();
    s.wait_for_effect(axe, Ef::BEX_TENDRIL_SLOW, 3.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data(
            "Tendril slam with Kaya on Bex stays unamped: 350 x 0.7275 = 254.6 (amped would be 270)",
            254..=256,
        ));
}
