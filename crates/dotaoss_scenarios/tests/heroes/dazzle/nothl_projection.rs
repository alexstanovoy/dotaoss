//! Nothl Projection (R) oracle tests: the body that stays, the soul that goes, what they share,
//! and TP Scroll, Aegis, Refresher and cross-mechanic interactions for Dazzle.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{dazzle_passive_vs_axe, fx, nothl_soul};

#[test]
fn dazzle_nothl_projection_ranks_mana_cd_and_l20l_talent() {
    // Nothl Projection R1/R2/R3: mana 100/150/200, cd 70/60/50 (-15s L20L TalentSlot::of::<4>() -> 35s).
    // L20 Dazzle max_mana = 1143.
    let (mut s, [dazzle, _foe]) = dazzle_passive_vs_axe(20, &[], 800);
    s.observe(dazzle).max_mana.assert_eq(1143);

    for (_rank, mana, cd_s) in [(1u8, 100i32, 70u64), (2, 150, 60), (3, 200, 50)] {
        s.hero(dazzle)
            .learn(Ab::NOTHL_PROJECTION, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());

        s.hero(dazzle)
            .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
            .until_cast();
        s.observe(dazzle).mana.assert_in(Interval::data(
            "Nothl Projection mana remaining from 1143 with cast-point regen",
            (1143 - mana)..=(1143 - mana + 5),
        ));
        s.observe(dazzle)
            .ability(Ab::NOTHL_PROJECTION)
            .cooldown
            .assert_in(Interval::data(
                "Nothl Projection cooldown right after cast",
                (cd_s * 1000 - 300).ms()..=(cd_s * 1000).ms(),
            ));

        s.advance(13.0.s());
    }

    s.hero(dazzle)
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
        .until_cast();
    s.observe(dazzle)
        .ability(Ab::NOTHL_PROJECTION)
        .cooldown
        .assert_in(Interval::data(
            "Nothl Projection R3 -15s L20L cooldown (35s)",
            34700.ms()..=35000.ms(),
        ));
}

#[test]
fn dazzle_nothl_projection_cast_range_bare_450_and_shard_650() {
    // Cast range = 450 bare, +200 with Shard (650).
    let (mut s, [dazzle, _foe]) = dazzle_passive_vs_axe(18, &[(Ab::NOTHL_PROJECTION, 1)], 1200);

    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(600))
        .until_cast();
    s.advance(13.0.s());
    s.observe(dazzle).pos.assert_within(
        arena_east(150),
        Interval::data("bare 450u cast walked ~150u east", fx(0)..=fx(50)),
    );

    s.hero(dazzle)
        .at(ARENA_WEST)
        .hold()
        .shard()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(600))
        .until_cast();
    s.advance(13.0.s());
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);
}

#[test]
#[ignore = "pv3 RED: Nothl Projection clamps soul launch distance to bare 450u and ignores Aether Lens (+200): soul distance from east(600) live 0.0u, dotaoss 150.0u (clamped at east(450))"]
fn dazzle_nothl_projection_aether_lens_extends_cast_range() {
    // Bare cast_range = 450; Aether Lens (+200) extends Nothl Projection cast range to 650.
    let (mut s, [dazzle, _foe]) = dazzle_passive_vs_axe(18, &[(Ab::NOTHL_PROJECTION, 1)], 1200);

    // Control: without Aether Lens, casting at 600u walks Dazzle ~150u east.
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(600))
        .until_cast();
    s.advance(13.0.s());
    s.observe(dazzle).pos.assert_within(
        arena_east(150),
        Interval::data("Control: bare 450u cast walked ~150u east", fx(0)..=fx(50)),
    );

    // With Aether Lens (+200 -> 650u), casting at 600u casts without walking AND launches soul to 600u.
    s.hero(dazzle)
        .at(ARENA_WEST)
        .hold()
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(600))
        .until_cast();
    let soul = nothl_soul(&mut s, dazzle);
    s.advance(1.2.s());
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);
    s.observe(soul).pos.assert_within(
        arena_east(600),
        Interval::data("Soul reaches 600u target with Aether Lens", fx(0)..=fx(30)),
    );
}

#[test]
fn dazzle_nothl_projection_soul_cannot_cast_while_gliding_home() {
    let (mut s, [dazzle, _foe]) =
        dazzle_passive_vs_axe(18, &[(Ab::SHADOW_WAVE, 4), (Ab::NOTHL_PROJECTION, 3)], 1200);

    // During the 0.5s End Projection glide back to the body, the soul cannot cast spells.
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(400))
        .until_cast();
    let soul = nothl_soul(&mut s, dazzle);
    s.advance(1.2.s());
    s.unit(soul).cast(Ab::NOTHL_PROJECTION_END);
    s.advance(100.ms());
    s.unit(soul)
        .try_cast_on(Ab::SHADOW_WAVE, dazzle)
        .allow_rejected();
    s.wait_effect_end(dazzle, Ef::NOTHL_PROJECTION_BODY);
    s.advance(100.ms());
    s.observe(dazzle)
        .ability(Ab::SHADOW_WAVE)
        .cooldown
        .assert_eq(0.ms());

    // Control: before End Projection, the soul can cast Shadow Wave on its body (3.5s halved CD).
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(400))
        .until_cast();
    let soul2 = nothl_soul(&mut s, dazzle);
    s.advance(1.2.s());
    s.unit(soul2).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.observe(soul2)
        .ability(Ab::SHADOW_WAVE)
        .cooldown
        .assert_in(Interval::data(
            "Control: active soul casts Shadow Wave (3.5s CD)",
            3.0.s()..=3.6.s(),
        ));
}

/// Dazzle's hero stays behind: stunned, and neither invulnerable, debuff immune nor phased.
#[test]
fn dotaoss_bug_dazzle_nothl_projection_body_flags() {
    let (mut s, [dazzle, _axe]) = dazzle_passive_vs_axe(18, &[(Ab::NOTHL_PROJECTION, 3)], 800);

    let pre = s.observe(dazzle);
    pre.stunned.assert_false();
    pre.invulnerable.assert_false();
    pre.phased.assert_false();

    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
        .until_cast();
    s.advance(0.8.s());

    let obs = s.observe(dazzle);
    obs.stunned.assert_true();
    obs.invulnerable.assert_false();
    obs.debuff_immune.assert_false();
    obs.phased.assert_false();
}

#[test]
fn dazzle_nothl_projection_physical_body_takes_dagon_damage_while_projected() {
    let (mut s, [dazzle, axe]) = dazzle_passive_vs_axe(18, &[(Ab::NOTHL_PROJECTION, 3)], 300);
    s.hero(axe).item(ItemId::DAGON);
    s.advance(100.ms());

    let m_pre = s.checkpoint();
    s.hero(axe).use_item_on(ItemId::DAGON, dazzle).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_pre, dazzle)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Control: pre-projection Dagon hits Dazzle",
            250..=270,
        ));

    s.hero(axe).refresh_hero(true, true);
    s.hero(dazzle)
        .set_pools(100, 100)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
        .until_cast();
    s.advance(0.8.s());

    let m_proj = s.checkpoint();
    s.hero(axe)
        .try_use_item_on(ItemId::DAGON, dazzle)
        .allow_rejected();
    s.advance(200.ms());
    s.observe_damage_since(m_proj, dazzle)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Dagon hits physical body rad_0 during Nothl Projection",
            250..=270,
        ));
}

#[test]
fn nothl_projection_soul_is_an_invulnerable_body_that_moves_and_shares_its_bodys_health() {
    let (mut s, [dazzle, _axe]) = dazzle_passive_vs_axe(18, &[(Ab::NOTHL_PROJECTION, 3)], 1200);
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
        .until_cast();
    let soul = nothl_soul(&mut s, dazzle);
    s.advance(0.8.s());
    s.observe(soul).invulnerable.assert_true();
    s.observe(soul).stunned.assert_false();

    s.set_hp(dazzle, 500);
    s.advance(200.ms());
    s.observe(soul).hp.assert_in(Interval::data(
        "the soul has its body's 500 HP and what that regenerates in 0.2 s",
        500..=503,
    ));

    s.unit(soul).move_to(arena_east(600));
    s.advance(1.5.s());
    s.observe(soul).pos.assert_within(
        arena_east(600),
        Interval::data("the soul walked", fx(0)..=fx(20)),
    );
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);
}

#[test]
fn nothl_projection_soul_casts_on_its_body_and_not_on_itself() {
    let (mut s, [dazzle, _axe]) = dazzle_passive_vs_axe(
        18,
        &[
            (Ab::SHADOW_WAVE, 4),
            (Ab::SHALLOW_GRAVE, 4),
            (Ab::NOTHL_PROJECTION, 3),
        ],
        1200,
    );
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
        .until_cast();
    let soul = nothl_soul(&mut s, dazzle);
    s.advance(1.0.s());
    s.set_hp(dazzle, 500);
    s.advance(100.ms());

    // An invulnerable unit is nobody's target, its own neither.
    s.unit(soul)
        .try_cast_on(Ab::SHADOW_WAVE, soul)
        .allow_rejected();
    s.advance(0.6.s());
    s.observe(soul)
        .ability(Ab::SHADOW_WAVE)
        .cooldown
        .assert_eq(0.ms());

    s.unit(soul).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(100.ms());
    s.observe(dazzle).hp.assert_in(Interval::data(
        "500 HP, one heal of 145 and a second's regeneration",
        645..=655,
    ));
    s.unit(soul).cast_on(Ab::SHALLOW_GRAVE, dazzle).until_cast();
    s.advance(100.ms());
    s.observe(dazzle)
        .has_effect(Ef::SHALLOW_GRAVE)
        .assert_true();
}

#[test]
fn nothl_projection_return_keeps_the_longer_cooldowns_and_the_heros_own_mana() {
    let (mut s, [dazzle, axe]) = dazzle_passive_vs_axe(
        18,
        &[
            (Ab::POISON_TOUCH, 4),
            (Ab::SHALLOW_GRAVE, 4),
            (Ab::NOTHL_PROJECTION, 3),
        ],
        600,
    );
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, dazzle)
        .until_effect(dazzle, Ef::SHALLOW_GRAVE);
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
        .until_cast();
    let soul = nothl_soul(&mut s, dazzle);
    let mana = s.observe(dazzle).mana;
    s.advance(0.5.s());
    s.unit(soul).cast_on(Ab::POISON_TOUCH, axe).until_cast();
    s.advance(100.ms());
    // Its casts take from a pool of its own.
    s.observe(soul).mana.assert_in(Interval::data(
        "what he had, less Poison Touch's 140, and 0.7s of regeneration",
        (mana.value() - 140)..=(mana.value() - 135),
    ));
    s.advance(0.8.s());
    s.unit(soul).cast(Ab::NOTHL_PROJECTION_END);
    s.advance(1.0.s());

    s.observe(dazzle).stunned.assert_false();
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);
    s.observe(dazzle).mana.assert_in(Interval::data(
        "what he had, and the 2.5s of regeneration since",
        (mana.value() + 10)..=(mana.value() + 15),
    ));
    s.observe(dazzle)
        .ability(Ab::POISON_TOUCH)
        .cooldown
        .assert_in_10hz(Interval::data(
            "the soul's Poison Touch, 15 s, cast 1.9 s ago and the orders' ticks",
            12.5.s()..=13.1.s(),
        ));
    s.observe(dazzle)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_in(Interval::data(
            "the hero's own Shallow Grave, 18 s, still runs",
            13.5.s()..=15.5.s(),
        ));
}

#[test]
fn nothl_projection_soul_falls_with_its_body() {
    let (mut s, [dazzle, axe]) = dazzle_passive_vs_axe(18, &[(Ab::NOTHL_PROJECTION, 3)], 700);
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
        .until_cast();
    let soul = nothl_soul(&mut s, dazzle);
    s.advance(0.5.s());
    s.observe(soul).alive.assert_true();
    s.kill_credited(axe, dazzle);
    s.wait_death(dazzle);
    s.advance(100.ms());
    s.observe(soul).alive.assert_false();
}

#[test]
fn dazzle_death_and_aegis_cleanup_of_poison_touch_and_weave() {
    // 1. Dazzle dying while Poison Touch is active on enemy leaves Poison Touch ticking.
    // 2. Enemy dying with Aegis clears Poison Touch and Weave upon reincarnation.
    let (mut s, [dazzle, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .skills(&[(Ab::POISON_TOUCH, 4)]),
        Seat::rad(HeroId::SVEN).east(-150).level(1),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::AEGIS)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.advance(200.ms());
    let m = s.checkpoint();
    s.set_hp(dazzle, 10);
    s.deal_damage(foe, dazzle, 500, DamageKind::Pure);
    s.wait_death(dazzle);

    // Poison Touch keeps ticking after Dazzle's death (at least 1 periodic tick = ~50).
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::POISON_TOUCH)
        .assert_in(Interval::data(
            "Poison Touch keeps ticking after Dazzle dies",
            45..=105,
        ));

    // Kill enemy with Aegis via living ally Sven -> reincarnates cleanly without Poison Touch or Weave.
    s.set_hp(foe, 10);
    s.deal_damage(ally, foe, 500, DamageKind::Pure);
    s.advance(5.5.s());
    s.observe(foe).alive.assert_true();
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();
}

#[test]
fn dazzle_tp_scroll_and_refresher_interactions() {
    // 1. Stun interrupts TP Scroll channel.
    // 2. Refresher refreshes Shallow Grave cooldown cleanly.
    // 3. Uninterrupted TP Scroll (targeting >=1600u away to avoid multi-TP penalty) completes cleanly.
    let (mut s, [dazzle, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(18)
            .skills(&[
                (Ab::POISON_TOUCH, 4),
                (Ab::SHALLOW_GRAVE, 4),
                (Ab::SHADOW_WAVE, 4),
                (Ab::NOTHL_PROJECTION, 3),
            ])
            .shard()
            .item("item_tpscroll")
            .item("item_refresher"),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(350)
            .level(7)
            .skills(&[(Ab::MAGIC_MISSILE, 4)]),
    ])
    .passive()
    .build();
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());

    // 1. Stun interrupts TP Scroll channel.
    s.hero(dazzle)
        .use_item_on("item_tpscroll", arena_east(-1800))
        .until_cast();
    s.advance(500.ms());
    s.hero(foe).cast_on(Ab::MAGIC_MISSILE, dazzle).until_cast();
    s.advance(3.5.s());
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);

    // 2. Refresher refreshes Shallow Grave cooldown cleanly.
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, dazzle)
        .until_effect(dazzle, Ef::SHALLOW_GRAVE);
    s.observe(dazzle)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_in(Interval::data("R4 Shallow Grave CD", 17.5.s()..=18.0.s()));
    s.hero(dazzle).use_item("item_refresher").until_cast();
    s.observe(dazzle)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_eq(0.ms());

    // 3. Uninterrupted TP Scroll to Radiant fountain (far >1600u from first TP target) completes cleanly.
    s.hero(dazzle)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .use_item_on("item_tpscroll", Vec2::from_ints(2200, 2200))
        .until_cast();
    s.advance(3.5.s());
    s.observe(dazzle).pos.assert_outside(ARENA_WEST, fx(800));
}
