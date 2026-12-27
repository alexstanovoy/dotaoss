//! Mist Coil (Q) tests for Abaddon: all ranks, ally/enemy effects, cast range & L10L, self-damage
//! pipeline, BKB/disjoint/dispel/Linken's/Lotus, and Scepter AoE + instant attack + drop mid-flight.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::abaddon_passive_vs;
use dotaoss_scenarios::helpers::fx;

#[test]
fn mist_coil_ranks_1_to_4_damage_self_damage_mana_cd_and_slow_timeline() {
    let (mut s, [a, foe]) = abaddon_passive_vs(HeroId::PUDGE, 400, 7, &[]);
    // Pudge base MS = 280; -60% slow = 280 * 0.4 = 112.
    s.observe(foe).move_speed.assert_eq(fx(280));

    let ranks: [(u8, i32, i32, i32, u64, u64); 4] = [
        // (rank, raw_dmg, self_dmg, mana_cost, cd_secs, dur_ms)
        (1, 95, 38, 50, 8, 700),
        (2, 170, 68, 55, 7, 800),
        (3, 245, 98, 60, 6, 900),
        (4, 320, 128, 65, 5, 1000),
    ];

    // L7 Abaddon INT = 19 + 6*2 = 31 -> max_mana = 75 + 31*12 = 447.
    for (_, raw_dmg, self_dmg, mana_cost, cd_secs, dur_ms) in ranks {
        s.hero(a).learn(Ab::MIST_COIL, 1).refresh_hero(true, true);
        let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(300));
        s.unit(creep).hold();

        let m_creep = s.checkpoint();
        s.hero(a).cast_on(Ab::MIST_COIL, creep).until_cast();
        s.observe(a).mana.assert_in(Interval::data(
            "447 max_mana - Mist Coil mana cost (+ up to 0.3s regen)",
            (447 - mana_cost)..=(447 - mana_cost + 2),
        ));
        s.observe(a)
            .ability(Ab::MIST_COIL)
            .cooldown
            .assert_in(Interval::data(
                "Mist Coil rank CD minus cast-frame elapsed",
                (cd_secs * 1000 - 200).ms()..=(cd_secs * 1000).ms(),
            ));
        s.advance(400.ms());
        s.observe_damage_since(m_creep, a)
            .by_ability(Ab::MIST_COIL)
            .assert_eq(self_dmg);
        s.observe_damage_since(m_creep, creep)
            .by_ability(Ab::MIST_COIL)
            .assert_eq(raw_dmg);
        s.hero(a).destroy(creep);

        // Cast on Pudge to verify slow amount (-60%: 280 -> 112) and duration timeline.
        s.hero(a).refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.hero(a)
            .cast_on(Ab::MIST_COIL, foe)
            .until_effect(foe, Ef::MIST_COIL_EFFECT);
        s.observe(foe).move_speed.assert_eq(fx(112));
        s.advance((dur_ms / 2).ms());
        s.observe(foe)
            .has_effect(Ef::MIST_COIL_EFFECT)
            .assert_true();
        s.observe(foe).move_speed.assert_eq(fx(112));
        s.advance((dur_ms / 2 + 250).ms());
        s.observe(foe)
            .has_effect(Ef::MIST_COIL_EFFECT)
            .assert_false();
        s.observe(foe).move_speed.assert_eq(fx(280));
    }
}

#[test]
fn mist_coil_cannot_target_self_rejects_order() {
    let (mut s, [a, foe]) = abaddon_passive_vs(HeroId::PUDGE, 400, 7, &[(Ab::MIST_COIL, 4)]);
    // Control: casting Mist Coil on enemy succeeds.
    s.hero(a)
        .cast_on(Ab::MIST_COIL, foe)
        .until_effect(foe, Ef::MIST_COIL_EFFECT);
    s.hero(a).refresh_hero(true, true);
    // A self-cast order leaves Mist Coil ready (checked before the hard rejection so it exports).
    s.hero(a).try_cast_on(Ab::MIST_COIL, a).allow_rejected();
    s.advance(300.ms());
    s.observe(a)
        .ability(Ab::MIST_COIL)
        .cooldown
        .assert_eq(0.s());
    s.hero(a)
        .try_cast_on(Ab::MIST_COIL, a)
        .expect_any_rejected();
}

#[test]
fn mist_coil_ally_heal_haste_bkb_ally_and_allied_summon() {
    let (mut s, [a, ally, inv, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(7)
            .learn(Ab::MIST_COIL, 4)
            .passive(),
        Seat::rad(HeroId::LION)
            .east(250)
            .level(10)
            .hp(200)
            .item("item_black_king_bar")
            .passive(),
        Seat::rad(HeroId::INVOKER)
            .offset(200, 220)
            .level(6)
            .skills(&[(Ab::QUAS, 1), (Ab::EXORT, 1)])
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1200).passive(),
    ])
    .build();

    // 1. Ally hero: +320 heal and +60% MS (Lion 290 -> 464) for 1.0s.
    s.observe(ally).move_speed.assert_eq(fx(290));
    let hp0 = s.observe(ally).hp;
    s.hero(a).cast_on(Ab::MIST_COIL, ally).until_cast();
    s.advance(350.ms());
    (s.observe(ally).hp - hp0).assert_in(Interval::data(
        "R4 Mist Coil 320 heal + ~0.55s Lion regen (~1..2)",
        320..=324,
    ));
    s.observe(ally).move_speed.assert_eq(fx(464));
    s.advance(1.1.s());
    s.observe(ally).move_speed.assert_eq(fx(290));

    // 2. BKB'd ally hero (SPELL_IMMUNITY_ALLIES_YES): still healed and hasted.
    s.hero(a).refresh_hero(true, true);
    s.set_hp(ally, 200);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.observe(ally).debuff_immune.assert_true();
    let hp_bkb = s.observe(ally).hp;
    s.hero(a).cast_on(Ab::MIST_COIL, ally).until_cast();
    s.advance(350.ms());
    (s.observe(ally).hp - hp_bkb).assert_in(Interval::data(
        "R4 Mist Coil 320 heal on BKB ally + regen",
        320..=324,
    ));
    s.observe(ally).move_speed.assert_eq(fx(464));

    // 3. Allied creep: +320 heal and +60% MS (325 -> 520).
    let creep = s.spawn_demo_melee_creep(a, Team::Radiant, arena_offset(150, -120));
    s.unit(creep).hold();
    s.set_hp(creep, 100);
    let chp0 = s.observe(creep).hp;
    s.hero(a)
        .refresh_hero(true, true)
        .cast_on(Ab::MIST_COIL, creep)
        .until_cast();
    s.advance(250.ms());
    (s.observe(creep).hp - chp0)
        .assert_in(Interval::data("R4 Mist Coil 320 heal on creep", 320..=322));
    s.observe(creep).move_speed.assert_eq(fx(520));
    s.hero(a).destroy(creep);

    // 4. Allied Forged Spirit summon: healed by Mist Coil.
    s.hero(inv).cast(Ab::EXORT);
    s.advance(100.ms());
    s.hero(inv).cast(Ab::EXORT);
    s.advance(100.ms());
    s.hero(inv).cast(Ab::QUAS);
    s.advance(100.ms());
    s.hero(inv).cast(Ab::INVOKE).until_cast();
    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    let sp = s.summoned(inv, Ab::FORGE_SPIRIT, "npc_dota_invoker_forged_spirit", 0);
    s.unit(sp).hold();
    s.set_hp(sp, 100);
    let shp0 = s.observe(sp).hp;
    s.hero(a)
        .refresh_hero(true, true)
        .cast_on(Ab::MIST_COIL, sp)
        .until_cast();
    s.advance(400.ms());
    (s.observe(sp).hp - shp0).assert_in(Interval::data(
        "R4 Mist Coil heals Forged Spirit to max 300 HP (+200)",
        198..=202,
    ));
}

#[test]
fn mist_coil_ally_haste_uses_mist_coil_effect_modifier() {
    let (mut s, [a, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(7)
            .learn(Ab::MIST_COIL, 4)
            .passive(),
        Seat::rad(HeroId::LION).east(250).level(10).passive(),
        Seat::dire(HeroId::PUDGE).east(1200).passive(),
    ])
    .build();
    // Control: ally Lion gets +60% MS (290 -> 464).
    s.observe(ally).move_speed.assert_eq(fx(290));
    s.hero(a).cast_on(Ab::MIST_COIL, ally).until_cast();
    s.advance(350.ms());
    s.observe(ally).move_speed.assert_eq(fx(464));
    // Live Dota 7029 applies `modifier_abaddon_mist_coil_effect` on allies too (no `_ally_buff` in libserver.so).
    s.observe(ally)
        .has_effect(Ef::MIST_COIL_EFFECT)
        .assert_true();
}

#[test]
fn mist_coil_cast_range_boundary_l10l_talent_and_aether_lens() {
    let (mut s, [a, foe]) = abaddon_passive_vs(HeroId::PUDGE, 620, 10, &[(Ab::MIST_COIL, 4)]);

    // 1. Bare 625 cast range: 620u casts without moving.
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.observe(a).pos.assert_eq(ARENA_WEST);

    // 2. 700u > 625 (+48 hulls = 673): walks before casting.
    s.hero(a).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(foe).at(arena_east(700)).hold();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.observe(a).pos.assert_outside(ARENA_WEST, fx(20));

    // 3. L10L (+125 -> 750): 740u casts without moving, 820u walks.
    s.hero(foe).set_pools(100, 100);
    s.hero(a)
        .at(ARENA_WEST)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(arena_east(740)).hold();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.observe(a).pos.assert_eq(ARENA_WEST);

    s.hero(foe).set_pools(100, 100);
    s.hero(a).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(foe).at(arena_east(820)).hold();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.observe(a).pos.assert_outside(ARENA_WEST, fx(20));

    // 4. + Aether Lens (+200 in 7.42a -> 950): 940u casts without moving, 1020u walks.
    s.hero(foe).set_pools(100, 100);
    s.hero(a)
        .at(ARENA_WEST)
        .item(ItemId::AETHER_LENS)
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(arena_east(940)).hold();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.observe(a).pos.assert_eq(ARENA_WEST);

    s.hero(foe).set_pools(100, 100);
    s.hero(a).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(foe).at(arena_east(1020)).hold();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.observe(a).pos.assert_outside(ARENA_WEST, fx(20));
}

#[test]
fn mist_coil_self_damage_floor_barrier_borrowed_time_and_incoming_amp() {
    let (mut s, [a, und]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .skills(&[
                (Ab::MIST_COIL, 4),
                (Ab::APHOTIC_SHIELD, 4),
                (Ab::BORROWED_TIME, 3),
            ])
            .passive(),
        Seat::dire(HeroId::UNDYING)
            .east(140)
            .level(18)
            .learn(Ab::FLESH_GOLEM, 3)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Aphotic Shield (210 barrier) absorbs 128 self-damage with 0 HP lost.
    s.set_hp(a, 500);
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let hp_sh = s.observe(a).hp;
    s.hero(a).cast_on(Ab::MIST_COIL, und).until_cast();
    s.advance(100.ms());
    s.observe(a).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    (s.observe(a).hp - hp_sh).assert_in(Interval::data("0 HP lost + ~0.35s regen (~2..3)", 0..=5));

    // 2. Borrowed Time converts 128 self-damage into +128 HP heal.
    s.dispel(a, true, true);
    s.hero(a).refresh_hero(true, true);
    s.set_hp(a, 500);
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    let hp_bt = s.observe(a).hp;
    s.hero(a).cast_on(Ab::MIST_COIL, und).until_cast();
    s.advance(100.ms());
    (s.observe(a).hp - hp_bt).assert_in(Interval::data(
        "Borrowed Time heals 128 Mist Coil self-damage + ~0.35s regen (~2..3)",
        128..=134,
    ));
    s.wait_effect_end(a, Ef::BORROWED_TIME);

    // 3. Non-lethal floor (tested before Undying casts Flesh Golem so no Flesh Golem zombie spawns):
    // at 50 HP with Borrowed Time off-CD, Mist Coil self-damage leaves Abaddon alive at 1 HP.
    s.hero(a).refresh_hero(true, true);
    s.set_hp(a, 50);
    s.hero(a).cast_on(Ab::MIST_COIL, und).until_hit_on(a);
    s.observe(a).alive.assert_true();
    s.observe(a).hp.assert_in(Interval::data(
        "Non-lethal floor 1 HP + 0..1 tick regen",
        1..=2,
    ));

    // 4. Incoming damage amp (Flesh Golem Lv3 +30%) amplifies self-damage: 128 * 1.3 = 166.4 -> 167.
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.hero(a).refresh_hero(true, true);
    s.hero(und)
        .cast(Ab::FLESH_GOLEM)
        .until_effect(und, Ef::FLESH_GOLEM)
        .attack(a)
        .until_effect(a, Ef::FLESH_GOLEM_PLAGUE)
        .hold();
    let m_fg = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, und).until_hit_on(a);
    s.observe_damage_since(m_fg, a)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(167);
}

#[test]
fn mist_coil_self_damage_amplified_by_kaya_spell_amp() {
    let (mut s, [a, _]) = abaddon_passive_vs(HeroId::PUDGE, 1200, 18, &[(Ab::MIST_COIL, 4)]);
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(250));
    s.unit(creep).hold();

    // Control: without Kaya, self-damage is 128 and creep damage is 320.
    let m0 = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, creep).until_hit_on(creep);
    s.observe_damage_since(m0, a)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(128);
    s.observe_damage_since(m0, creep)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(320);

    // With Kaya (+6% spell amp in 7.42a): creep takes 320 * 1.06 = 339.2 -> 340,
    // AND live Dota 7029 amplifies self-damage: 128 * 1.06 = 135.68 -> 136!
    s.hero(a).item("item_kaya").refresh_hero(true, true);
    let creep2 = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(250, 100));
    s.unit(creep2).hold();
    let m1 = s.checkpoint();
    s.hero(a)
        .cast_on(Ab::MIST_COIL, creep2)
        .until_hit_on(creep2);
    s.observe_damage_since(m1, creep2)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(340);
    s.observe_damage_since(m1, a)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(136);
}

#[test]
fn mist_coil_bkb_disjoint_dispel_and_lotus() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::MIST_COIL, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(550)
            .level(10)
            .item(ItemId::BLINK_DAGGER)
            .item(ItemId::MANTA)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // 1. Enemy BKB: magical damage reduced by BKB 60% MR (~90..94), slow suppressed (Manta MS stays 296.8).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "R4 Mist Coil vs L10 BKB Pudge (~27.8% base MR + 60% BKB)",
            89..=95,
        ));
    s.observe(foe).move_speed.assert_ratio(
        1484,
        5,
        "BKB suppresses Mist Coil slow; Manta MS = 296.8",
    );
    s.advance(9.2.s());
    s.observe(foe).debuff_immune.assert_false();

    // 2. Blink Dagger mid-flight disjoints Mist Coil (0 damage, no slow).
    s.hero(a).refresh_hero(true, true);
    let m_disj = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1100))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_disj, foe)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::MIST_COIL_EFFECT)
        .assert_false();

    // 3. Basic dispel (Manta) removes Mist Coil enemy slow.
    s.hero(foe).at(arena_east(400)).hold();
    s.hero(a)
        .refresh_hero(true, true)
        .cast_on(Ab::MIST_COIL, foe)
        .until_effect(foe, Ef::MIST_COIL_EFFECT);
    s.observe(foe).move_speed.assert_ratio(
        644,
        5,
        "Pudge with Manta (+6%) - Mist Coil (60%) = 128.8",
    );
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(Ef::MIST_COIL_EFFECT)
        .assert_false();
    s.observe(foe)
        .move_speed
        .assert_ratio(1484, 5, "Pudge with Manta (+6%) = 296.8");
    let ill0 = s.illusion(foe, 0);
    let ill1 = s.illusion(foe, 1);
    s.hero(foe).destroy(ill0);
    s.hero(foe).destroy(ill1);

    // 4. Lotus Orb reflects Mist Coil back to Abaddon (reflected coil damages & slows Abaddon).
    s.hero(foe).item(ItemId::LOTUS_ORB).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(a).refresh_hero(true, true);
    let m_lot = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    s.advance(500.ms());
    s.observe(a).has_effect(Ef::MIST_COIL_EFFECT).assert_true();
    s.observe_damage_since(m_lot, a)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "128 self + reflected R4 Mist Coil (~218..236)",
            340..=370,
        ));
}

#[test]
fn mist_coil_linkens_blocks_damage_and_check_slow() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::MIST_COIL, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(10)
            .item(ItemId::LINKENS_SPHERE)
            .passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m, a)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(128);
    s.observe_damage_since(m, foe)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(0);
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered (14s CD)",
            12.5.s()..=14.s(),
        ));
    // Valve 7.42a build 7029 bug: Linken's triggers (14s CD) and blocks Mist Coil's 320 damage,
    // yet still applies `modifier_abaddon_mist_coil_effect` and slows MS from 280 to 112.
    // DotaOSS cleanly blocks both damage and slow when Linken's absorbs Mist Coil.
    s.observe(foe)
        .has_effect(Ef::MIST_COIL_EFFECT)
        .expect_dota_bug(
            "dota-742a-abaddon-mist-coil-linkens-slow",
            "Dota 7.42a build 7029 applies Mist Coil slow modifier even when Linken's blocks Mist Coil",
        )
        .assert_false();
    s.observe(foe)
        .move_speed
        .expect_dota_bug(
            "dota-742a-abaddon-mist-coil-linkens-slow",
            "Dota 7.42a build 7029 slows target to 112 MS even when Linken's blocks Mist Coil",
        )
        .assert_eq(fx(280));
}

#[test]
fn mist_coil_scepter_aoe_gleipnir_and_instant_attack() {
    // Anchor Abaddon at (-350, 0) and Pudge at (-50, 0) so all targets sit inside clear walkable terrain.
    let origin = arena_east(-350);
    let (mut s, [a, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .at(origin)
            .level(18)
            .skills(&[(Ab::MIST_COIL, 4), (Ab::CURSE_OF_AVERNUS, 4)])
            .item("item_ultimate_scepter")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(-50))
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .at(arena_offset(-50, 180))
            .level(10)
            .hp(200)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Bare Scepter AoE = 400u (+24u creep hull = 424u):
    // c_in at (+290, +120) -> 360u from Pudge(-50, 0); c_out at (+400, -100) -> 461u from Pudge.
    // Wait 700ms after primary impact because live Dota 7029 fires separate 1300-speed projectiles
    // from Abaddon to every unit in the 400u AoE (650u / 1300 = 0.50s flight).
    // Assert total damage (320 spell + ~103 instant attack vs 2-armor creep); inflictor attribution
    // of the Scepter instant attack is pinned separately in `mist_coil_scepter_instant_attack_attributed_to_mist_coil`.
    let c_in = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(290, 120));
    let c_out = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(400, -100));
    s.unit(c_in).hold();
    s.unit(c_out).hold();

    let ally_hp0 = s.observe(ally).hp;
    let m1 = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    s.advance(700.ms());
    s.observe_damage_since(m1, c_in).assert_in(Interval::data(
        "R4 Mist Coil 320 + Scepter instant attack (102..112 vs 2-armor creep = 91..101) + 1 Curse tick (18) = 411..439",
        410..=445,
    ));
    s.observe_damage_since(m1, c_out).assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_true();
    s.observe(c_in)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_true();
    s.observe(c_out)
        .has_effect(Ef::CURSE_OF_AVERNUS_DEBUFF)
        .assert_false();
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data(
        "Scepter AoE heals ally Lion 320 + ~1s regen (~2..5)",
        320..=328,
    ));

    // 2. Gleipnir (+75 AoE -> 475u + 24 hull = 499u): c_out at 461u IS hit, c_far at (+470, +120 -> 534u) is NOT hit.
    s.hero(a).destroy(c_in);
    let c_far = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(470, 120));
    s.unit(c_far).hold();
    s.hero(a).item("item_gungir").refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    s.advance(700.ms());
    s.observe_damage_since(m2, c_out).assert_in(Interval::data(
        "R4 Mist Coil 320 + Scepter instant attack with Gleipnir + 1 Curse tick = 415..455",
        415..=455,
    ));
    s.observe_damage_since(m2, c_far).assert_eq(0);
}

#[test]
fn mist_coil_scepter_instant_attack_attributed_to_mist_coil() {
    let origin = arena_east(-350);
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .at(origin)
            .level(18)
            .learn(Ab::MIST_COIL, 4)
            .item("item_ultimate_scepter")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(-50))
            .level(10)
            .passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(100, 120));
    s.unit(creep).hold();

    // Control: total damage on 2-armor creep is 320 spell + ~100 instant attack.
    let m = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    s.advance(500.ms());
    s.observe_damage_since(m, creep).assert_in(Interval::data(
        "320 Mist Coil + L18 Scepter instant attack (102..112 vs 2 armor -> 91..101)",
        405..=430,
    ));
    // Live Dota 7029 attributes Scepter Mist Coil instant attack damage to `abaddon_death_coil`
    // (~410..430).
    s.observe_damage_since(m, creep)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "320 Mist Coil + Scepter instant attack attributed to abaddon_death_coil",
            405..=430,
        ));
}

/// Live Dota 7029: Scepter Mist Coil launches secondary projectiles on cast, so dropping Scepter
/// mid-flight still hits secondary units in 400u AoE.
#[test]
fn mist_coil_scepter_drop_mid_flight_still_hits_aoe() {
    let origin = arena_east(-350);
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .at(origin)
            .level(18)
            .learn(Ab::MIST_COIL, 4)
            .item("item_ultimate_scepter")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(200))
            .level(10)
            .passive(),
    ])
    .build();
    let c_drop = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(350, 100));
    s.unit(c_drop).hold();

    // Control: Scepter grants +295 max_mana (711 -> 1006), and dropping it adjacent immediately
    // drops max_mana back to 711 before projectile impact.
    s.observe(a).max_mana.assert_eq(1006);
    let m = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.hero(a).drop_item("item_ultimate_scepter", origin);
    s.advance(100.ms());
    s.observe(a).max_mana.assert_eq(711);
    s.advance(800.ms());
    // Primary still lands; secondary c_drop takes 320 on live Dota 7029.
    s.observe_damage_since(m, c_drop)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(320);
}

/// Live Dota 7029: Scepter Mist Coil launches separate projectiles to every unit in the 400u AoE
/// at cast time, so disjointing the primary target with Blink still delivers the secondary
/// projectile (320 Magical + instant attack) to nearby enemies.
#[test]
#[ignore = "pv3 RED: Scepter Mist Coil fans out AoE at primary impact instead of launching cast-time projectiles, so primary Blink disjoint cancels secondary hits (live act 307 on secondary Lion; dotaoss SOFT 0)"]
fn mist_coil_scepter_primary_blink_disjoint_still_hits_secondary_targets() {
    let origin = arena_east(-450);
    let (mut s, [a, foe, beside]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .at(origin)
            .level(18)
            .learn(Ab::MIST_COIL, 4)
            .item("item_ultimate_scepter")
            .passive(),
        Seat::dire(HeroId::LION)
            .at(arena_east(250))
            .level(10)
            .items([ItemId::HEART, ItemId::BLINK_DAGGER])
            .passive(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(350, 100))
            .level(10)
            .item(ItemId::HEART)
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Primary blinks west (in facing direction, zero turn delay) mid-flight: primary disjoints
    // (0 dmg), while secondary Lion STILL takes the cast-time Scepter projectile!
    let m_disj = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-850))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_disj, foe)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(0);
    s.observe_damage_since(m_disj, beside)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "Secondary Lion still struck by cast-time Scepter Mist Coil projectile",
            280..=325,
        ));

    // Control: without disjointing, both targets are struck by Scepter Mist Coil.
    s.hero(a).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true).at(arena_east(250));
    s.hero(beside)
        .refresh_hero(true, true)
        .at(arena_offset(350, 100));
    s.advance(100.ms());
    let m_ctrl = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    s.advance(600.ms());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "Control: primary Lion takes 320 Magical + instant attack",
            280..=325,
        ));
    s.observe_damage_since(m_ctrl, beside)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "Control: secondary Lion takes 320 Magical + instant attack",
            280..=325,
        ));
}

/// Live Dota 7029: when Linken's Sphere blocks the primary Scepter Mist Coil projectile,
/// secondary projectiles launched at cast time still strike nearby enemies in the 400u AoE.
#[test]
#[ignore = "pv3 RED: Scepter Mist Coil returns early when Linken's Sphere blocks primary projectile instead of letting cast-time secondary projectiles land (live act 303 on secondary Lion; dotaoss SOFT 0)"]
fn mist_coil_scepter_primary_linkens_still_hits_secondary_targets() {
    let origin = arena_east(-350);
    let (mut s, [a, foe, beside]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .at(origin)
            .level(18)
            .learn(Ab::MIST_COIL, 4)
            .item("item_ultimate_scepter")
            .passive(),
        Seat::dire(HeroId::LION)
            .at(arena_east(200))
            .level(10)
            .items([ItemId::HEART, ItemId::LINKENS_SPHERE])
            .passive(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(350, 100))
            .level(10)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.advance(900.ms());
    // Control: Linken's Sphere blocks primary target (0 dmg) and enters 14s cooldown in both engines.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::MIST_COIL)
        .assert_eq(0);
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's 14s CD", 12.s()..=14.s()));
    // Secondary target inside 400u AoE still takes 320 Magical + instant attack.
    s.observe_damage_since(m, beside)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "Secondary Lion still struck despite primary Linken's Sphere",
            280..=320,
        ));
}

/// Live Dota 7029: Scepter Mist Coil `potency = 80` scales Blight Stone's `-2` armor to `-1.6`
/// (`3.0 -> 1.4`), delivers its instant attack while Abaddon is Disarmed, and an allied Blink
/// disjoints Mist Coil's heal.
#[test]
fn mist_coil_scepter_potency_disarm_and_ally_blink_disjoint() {
    let (mut s, [a, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .at(ARENA_WEST)
            .level(18)
            .learn(Ab::MIST_COIL, 4)
            .items(["item_ultimate_scepter", "item_blight_stone", "item_rapier"])
            .passive(),
        Seat::dire(HeroId::LION)
            .at(arena_east(250))
            .level(1)
            .item(ItemId::HEART)
            .passive(),
        Seat::rad(HeroId::LION)
            .at(arena_east(-500))
            .level(10)
            .item(ItemId::BLINK_DAGGER)
            .passive(),
    ])
    .build();

    // 1. Scepter Mist Coil applies 80% potency Blight Stone (-1.6 armor: 3.0 -> 1.4) and still
    //    lands the instant attack with Divine Rapier damage while Abaddon is Disarmed.
    s.observe(foe).armor.assert_eq(fx(3));
    s.hero(a).disarm_self(3.s());
    s.advance(100.ms());
    let m_dis = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    s.advance(100.ms());
    s.observe(foe).armor.assert_in(Interval::data(
        "L1 Lion 3.0 - 1.6 (80% potency Blight Stone) = 1.4 armor",
        dotaoss_proto::Fixed::from_ratio(13_999, 10_000)
            ..=dotaoss_proto::Fixed::from_ratio(14_001, 10_000),
    ));
    // 320 * 0.72625 (~232) + (102..112 + 350) * (1 - 0.084/1.084 = 0.9225) (~417..426) = ~649..658.
    s.observe_damage_since(m_dis, foe)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "Disarmed Scepter Mist Coil still lands 320 Magical + Rapier instant attack",
            630..=675,
        ));

    // 2. Allied Blink mid-flight disjoints Mist Coil heal (300 HP stays ~300..308, NOT ~620).
    s.advance(3.5.s());
    s.hero(a).refresh_hero(true, true);
    s.hero(ally).set_vitals(Some(300), None);
    s.advance(100.ms());
    s.hero(a).cast_on(Ab::MIST_COIL, ally).until_cast();
    s.hero(ally)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-1500))
        .until_cast();
    s.advance(900.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "Allied Blink disjoints Mist Coil 320 heal (stays ~300 + regen)",
        298..=315,
    ));
}

/// Live 7029: Scepter Mist Coil's instant attack hits straight through 100% Windrun evasion,
/// whereas `abaddon.rs:184` inherits `can_miss: true` from `InstantAttackSpec::with_procs`.
#[test]
#[ignore = "pv3 RED: R4-080 Abaddon Scepter Mist Coil instant attack misses against Windrun 100% evasion (abaddon.rs:184)"]
fn abaddon_scepter_mist_coil_instant_attack_hits_through_windrun() {
    let (mut s, [a, wr]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(10)
            .learn(Ab::MIST_COIL, 4)
            .scepter()
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::WINDRUNNER)
            .east(350)
            .level(10)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, wr).until_cast();
    s.advance(600.ms());
    // Mist Coil R4 magical damage alone is ~230; with Rapier instant attack landing through Windrun
    // total Mist Coil damage exceeds 450!
    s.observe_damage_since(m, wr)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "Scepter Mist Coil magical + Rapier instant attack lands through 100% Windrun evasion",
            450..=700,
        ));
}
