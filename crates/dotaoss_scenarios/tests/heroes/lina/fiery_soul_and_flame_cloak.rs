//! Fiery Soul (E) and Aghanim's Scepter Flame Cloak (D) scenarios for Lina.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, lina_passive_vs_axe};

#[test]
fn lina_fiery_soul_per_target_stacks_fractional_ms_l20l_break_and_items() {
    // Fiery Soul R4: +28 AS and +2.5% MS per stack (max 7 stacks -> +17.5% MS: 290 * 1.175 = 340.75).
    // L20L TalentSlot::of::<4>(): +10 AS & +1% MS per stack (38 AS, 3.5% MS -> 7 stacks = +24.5% MS: 290 * 1.245 = 361.05).
    // Grants 1 stack PER enemy unit hit by a Lina ability; items (Dagon) and 0-target casts grant 0 stacks!
    // Silver Edge Break caps MS at 200 and prevents gaining new Fiery Soul stacks!
    let (mut s, [lina, foe1, _foe2]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(20)
            .skills(&[(Ab::DRAGON_SLAVE, 4), (Ab::FIERY_SOUL, 4)])
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::SILVER_EDGE),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Item damage (Dagon) and 0-target Dragon Slave west do NOT grant Fiery Soul stacks!
    s.hero(lina).use_item_on(ItemId::DAGON, foe1).until_cast();
    s.advance(150.ms());
    s.observe(lina).move_speed.assert_eq(fx(290));

    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, offset(ARENA_WEST, -500, 0))
        .until_cast();
    s.advance(0.6.s());
    s.observe(lina).move_speed.assert_eq(fx(290));

    // 2. Break blocks gaining new stacks: Silver Edge hits Lina (MS capped at 200 during 5s Break),
    // Lina casts Dragon Slave hitting both foes while Broken, then after Break ends MS is STILL 290!
    s.hero(foe1).at(arena_east(120)).hold();
    s.advance(100.ms());
    s.hero(foe1).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe1, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe1).attack(lina).until_hit_on(lina);
    s.hero(foe1).stop();
    s.observe(lina).broken.assert_true();
    s.observe(lina).move_speed.assert_eq(fx(200));
    s.hero(lina)
        .refresh_hero(true, true)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(500))
        .until_cast();
    s.advance(5.2.s());
    s.observe(lina).broken.assert_false();
    s.observe(lina).move_speed.assert_eq(fx(290));

    // 3. Single Dragon Slave hitting BOTH foe1 and foe2 grants 2 stacks (+5% MS -> 290 * 1.05 = 304.5)!
    s.hero(foe1).at(arena_east(350)).hold();
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(500))
        .until_cast();
    s.advance(0.6.s());
    s.observe(lina).move_speed.assert_in(Interval::data(
        "2 Fiery Soul stacks (+5% MS: 304.5)",
        fx(304)..=fx(305),
    ));

    // 4. Build up to 7 stacks (3 more casts hitting 2 foes -> capped at 7 -> 290 * 1.175 = 340.75)!
    for _ in 0..3 {
        s.hero(lina)
            .refresh_hero(true, true)
            .cast_on(Ab::DRAGON_SLAVE, arena_east(500))
            .until_cast();
        s.advance(0.6.s());
    }
    s.observe(lina).move_speed.assert_in(Interval::data(
        "7 Fiery Soul stacks R4 (+17.5% MS: 340.75)",
        fx(340)..=fx(341),
    ));

    // 5. Learn L20L TalentSlot::of::<4>() (+1% MS/stack -> 7 * 3.5% = +24.5% -> 290 * 1.245 = 361.05)!
    s.hero(lina).talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(lina).move_speed.assert_in(Interval::data(
        "L20L 7 stacks (+24.5% MS: 361.05)",
        fx(360)..=fx(362),
    ));
}

#[test]
fn lina_fiery_soul_manta_illusion_does_not_inherit_stacks() {
    // Probes whether Manta illusions inherit Fiery Soul MS bonus or only base + Manta MS (290 * 1.06 = 307.4)!
    let (mut s, [lina, foe]) =
        lina_passive_vs_axe(10, &[(Ab::DRAGON_SLAVE, 4), (Ab::FIERY_SOUL, 4)], 350);
    s.hero(lina).item(ItemId::MANTA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Build 4 Fiery Soul stacks on Lina (+10% MS + 6% Manta = +16% -> 290 * 1.16 = 336.4)!
    for _ in 0..4 {
        s.hero(lina)
            .refresh_hero(true, true)
            .cast_on(Ab::DRAGON_SLAVE, arena_east(350))
            .until_cast();
        s.advance(0.6.s());
    }
    s.observe(lina).move_speed.assert_in(Interval::data(
        "Lina 4 Fiery Soul + Manta (+16%: 336.4)",
        fx(336)..=fx(337),
    ));

    s.hero(lina).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(lina, 0);
    let illu1 = s.illusion(lina, 1);
    s.unit(illu0).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());
    // Probe: does Manta illusion get 307.4 (no Fiery Soul) or 336.4 (copied Fiery Soul)?
    s.observe(illu0).move_speed.assert_in(Interval::data(
        "Manta illusion MS (probe 307.4 vs 336.4)",
        fx(307)..=fx(308),
    ));
}

#[test]
fn lina_scepter_flame_cloak_mr_spell_amp_no_fiery_soul_and_scepter_drop() {
    // Scepter grants Flame Cloak (`lina_flame_cloak`):
    // mana 50, cd 25s, duration 8.0s, +40% MR (multiplicative!), +30% spell amp, undispellable,
    // does NOT grant Fiery Soul stacks!
    let (mut s, [lina, foe]) =
        lina_passive_vs_axe(12, &[(Ab::DRAGON_SLAVE, 4), (Ab::FIERY_SOUL, 4)], 400);
    s.hero(lina).item("item_ultimate_scepter");
    s.hero(foe).item(ItemId::HEART).item(ItemId::DAGON);
    s.advance(100.ms());

    // L12 Lina INT = 28 + 11*4 + 10 Scepter = 82 -> max_mana = 75 + 82*12 + 175 = 1234.
    // Base MR = 25% + 82 * 0.125% = 35.25% -> 400 * 0.6475 = 259!
    s.observe(lina).ability(Ab::FLAME_CLOAK).level.assert_eq(1);
    s.observe(lina).max_mana.assert_eq(1234);

    let m_d0 = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, lina).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_d0, lina)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Control: Dagon 1 before Flame Cloak (259)",
            256..=262,
        ));

    // Cast Flame Cloak: 50 mana, 25s CD, NO Fiery Soul stack (MS stays 290!), +40% mult MR, +30% spell amp!
    s.hero(lina).cast(Ab::FLAME_CLOAK).until_cast();
    s.observe(lina)
        .mana
        .assert_in(Interval::data("Flame Cloak 50 mana from 1234", 1182..=1188));
    s.observe(lina)
        .ability(Ab::FLAME_CLOAK)
        .cooldown
        .assert_in(Interval::data("Flame Cloak 25s CD", 24.7.s()..=25.0.s()));
    s.observe(lina)
        .has_effect(Ef::LINA_FLAME_CLOAK)
        .assert_true();
    s.observe(lina).move_speed.assert_eq(fx(290));

    // Enemy Dagon 1 during Flame Cloak (+40% mult MR -> 0.6475 * 0.6 = 0.3885 -> 155.4 -> 156)!
    s.hero(foe).refresh_hero(true, true);
    s.hero(lina).set_pools(100, 100);
    s.advance(100.ms());
    let m_d1 = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, lina).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_d1, lina)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Dagon 1 during Flame Cloak +40% MR (155..156)",
            153..=158,
        ));

    // Dragon Slave R4 during Flame Cloak (+30% spell amp -> 245 * 1.30 * 0.7275 = ~232; Axe +6 INT Dagon -> 230)!
    let m_ds = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(400))
        .until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m_ds, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Dragon Slave R4 + Flame Cloak +30% amp (~230)",
            227..=234,
        ));

    // Dropping Scepter mid-Flame Cloak keeps Flame Cloak active until 8.0s expiry!
    s.hero(lina)
        .drop_item("item_ultimate_scepter", offset(ARENA_WEST, -60, 0));
    s.advance(0.4.s());
    s.observe(lina)
        .has_effect(Ef::LINA_FLAME_CLOAK)
        .assert_true();
    s.advance(7.2.s());
    s.observe(lina)
        .has_effect(Ef::LINA_FLAME_CLOAK)
        .assert_false();
}

#[test]
fn lina_scepter_flame_cloak_immediate_does_not_cancel_tp_scroll() {
    // Flame Cloak is IMMEDIATE | NO_TARGET WITHOUT IGNORE_CHANNEL!
    // Control: bare TP Scroll completes to fountain (outside ARENA_WEST by >800u).
    // Test: ordering Flame Cloak mid-TP Scroll keeps TP channeling on live Dota 7029.
    let (mut s, [lina, _foe]) = lina_passive_vs_axe(12, &[], 800);
    s.hero(lina)
        .item("item_ultimate_scepter")
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());

    // Control: plain TP Scroll completes.
    s.hero(lina)
        .use_item_on("item_tpscroll", arena_east(-1800))
        .until_cast();
    s.advance(3.6.s());
    s.observe(lina).pos.assert_outside(ARENA_WEST, fx(800));

    // Return to ARENA_WEST, grant fresh TP Scroll targeting Radiant Fountain (far from previous TP so no multi-TP penalty!).
    s.hero(lina)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_tpscroll", Vec2::from_ints(2200, 2200))
        .until_cast();
    s.advance(0.6.s());
    s.hero(lina).try_cast(Ab::FLAME_CLOAK).allow_rejected();
    s.advance(3.6.s());
    s.observe(lina).pos.assert_outside(ARENA_WEST, fx(800));
    // Live defers the order: the ability casts right after the 3.0s TP completes (25 - 1.1 = 23.9s
    // left at +3.6s).
    s.observe(lina)
        .ability(Ab::FLAME_CLOAK)
        .cooldown
        .assert_in(Interval::data(
            "Scepter Flame Cloak deferred until the TP completes: 25s CD cast ~3.1s after the TP order (live act 23.9s in 2 runs)",
            23800.ms()..=24000.ms(),
        ));

    // Positive control (same order outside a channel): it casts and enters its 25s cooldown in BOTH engines.
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lina).cast(Ab::FLAME_CLOAK).until_cast();
    s.observe(lina)
        .ability(Ab::FLAME_CLOAK)
        .cooldown
        .assert_in(Interval::data(
            "Control: Scepter Flame Cloak 25s CD right after the cast",
            24800.ms()..=25000.ms(),
        ));
}

/// Live Dota 7029: Break stops Lina from gaining new Fiery Soul stacks, while already-accumulated
/// stacks keep their full movement speed and attack speed while Broken.
#[test]
#[ignore = "pv3 RED: Fiery Soul uses BreakPolicy::SuppressEffect, stripping existing stacks under Break instead of only blocking new stacks (live act 297.25 MS; dotaoss SOFT 290)"]
fn lina_fiery_soul_existing_stacks_persist_under_break() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(18)
            .skills(&[(Ab::DRAGON_SLAVE, 4), (Ab::FIERY_SOUL, 4)]),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: bare MS is 290; hitting Lion with Dragon Slave grants 1 Fiery Soul stack (+2.5% -> 297.25).
    s.observe(lina).move_speed.assert_eq(fx(290));
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(350))
        .until_cast();
    s.advance(600.ms());
    s.observe(lina)
        .move_speed
        .assert_eq(dotaoss_proto::Fixed::from_ratio(29725, 100));

    // Break Lina: existing Fiery Soul stack keeps its 297.25 MS while Broken!
    s.hero(lina).break_passives(4.s());
    s.advance(150.ms());
    s.observe(lina).broken.assert_true();
    s.observe(lina)
        .move_speed
        .assert_eq(dotaoss_proto::Fixed::from_ratio(29725, 100));
}
