//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Brick (`item_brick`, Tier 2 neutral artifact).
//!
//! Build 7029 KV: `ItemIsNeutralActiveDrop = 1`, `ItemPurchasable = 0`, `ItemSellable = 0`,
//! `AbilityBehavior = UNIT_TARGET`, `AbilityUnitDamageType = DAMAGE_TYPE_PHYSICAL`,
//! `AbilityCooldown = 30`, `AbilityCastRange = 600`, `damage = 150` (`apply_curio_bonus = 1`),
//! `barrier_damage = 200` (`apply_curio_bonus = 1`), `projectile_speed = 1400`.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

/// Brick launches a `1400 u/s` physical projectile (`30s` CD, `600` cast range) that deals `150`
/// physical damage (armor-mitigated, credited to `item_brick`), ignores Linken's Sphere, pierces
/// BKB (physical), drains Pipe/Pavise barriers before touching HP, is blocked by Mute (not
/// Silence), and ignores Break.
#[test]
fn brick_projectile_timeline_physical_dmg_barrier_drain_linkens_bkb_mute_and_silence() {
    // Target: ranged L1 Lina (armor 3.5 exact -> phys mult 1/1.21 = 0.82645).
    // Linken's target: ranged L1 Lion (zero melee damage block! Base AGI 15 + Linken's 16 = 31 AGI
    // -> armor 31/6 = 5.1667 -> phys mult 1/1.31 = 0.76336 -> 150 * 0.76336 = 114.5)!
    // Brick 150 physical dmg on 3.5-armor Lina: 150 * 0.82645 = 123.97 -> 124 (123..=125)!
    // Flight 500u at 1400 u/s = 0.357s -> mid-flight at 0.15s: 0 dmg; at 0.55s: landed!
    let (mut s, [mars, lina, lion]) = TestServer::arena([
        Seat::rad(HeroId::MARS).neutral(2, "item_brick", Some(item("item_enhancement_mystical"))),
        Seat::dire(HeroId::LINA)
            .east(500)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();

    // 1. Throw Brick at 3.5-armor Lina at 500u: enters 30s CD, mid-flight 0 dmg, lands for ~124!
    let m_hit = s.checkpoint();
    s.hero(mars).use_neutral_on(lina).until_cast();
    s.observe(mars)
        .item("item_brick")
        .cooldown
        .assert_in(Interval::data("Brick 30s CD", 29.5.s()..=30.0.s()));
    s.advance(150.ms());
    s.observe_damage_since(m_hit, lina)
        .by_item("item_brick")
        .assert_eq(0);
    s.advance(400.ms());
    s.observe_damage_since(m_hit, lina)
        .by_item("item_brick")
        .assert_in(Interval::data(
            "Brick 150 physical on 3.5-armor Lina (150/1.21 = 123.97)",
            123..=125,
        ));

    // 2. Brick drains barriers (Pipe + Pavise -> 200 barrier drain + 150 physical absorbed by
    // Pipe 425 magical barrier + Pavise 300 physical barrier) so Lina's HP stays untouched!
    s.hero(mars).refresh_hero(true, true);
    s.hero(lina)
        .item("item_pipe")
        .item("item_pavise")
        .set_pools(100, 100);
    s.advance(100.ms());
    s.hero(lina).use_item("item_pipe").until_cast();
    s.hero(lina).use_item_on("item_pavise", lina).until_cast();
    s.advance(100.ms());
    // Check HP stays at full max HP (Lina 620 + BKB +10 STR (+200) + Pavise (+175) = 995; check
    // exact live max HP once Pavise is equipped!).
    s.hero(mars).use_neutral_on(lina).until_cast();
    s.advance(600.ms());
    s.observe(lina).hp.assert_in(Interval::data(
        "Brick fully absorbed by Pipe + Pavise barriers (Lina + BKB + Pavise = 995)",
        990..=1000,
    ));

    // 3. Brick ignores Linken's Sphere (Linken's CD stays 0, ranged Lion takes exact Brick damage!).
    s.hero(mars).refresh_hero(true, true);
    let m_link = s.checkpoint();
    s.hero(mars).use_neutral_on(lion).until_cast();
    s.advance(500.ms());
    s.observe(lion)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    // Lion (base armor 3.0 + Linken's 16/6 = 5.667 -> mult 1/1.34 = 0.7463 -> 150 * 0.7463 = 111.94)!
    s.observe_damage_since(m_link, lion)
        .by_item("item_brick")
        .assert_in(Interval::data(
            "Brick pierces Linken's on ranged 5.67-armor Lion: 111.94",
            111..=113,
        ));

    // 4. Mute blocks Brick; Silence & Break allow Brick, and physical Brick pierces active BKB!
    s.hero(mars).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_brick", lion)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(mars).item("item_brick").cooldown.assert_eq(0.s());

    s.advance(2.1.s());
    s.hero(lina)
        .dispel(false, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(mars)
        .control(mars, ControlKind::Silence, 2.s())
        .control(mars, ControlKind::Break, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(mars).use_neutral_on(lina).until_cast();
    s.advance(600.ms());
    // Lina with Pavise (+3 armor -> 6.5 armor -> mult 1/(1+0.39) = 0.7194 -> 150 * 0.7194 = 107.9)!
    s.observe_damage_since(m_bkb, lina)
        .by_item("item_brick")
        .assert_in(Interval::data(
            "Brick physical pierces BKB on 6.5-armor Lina: 107.9",
            106..=110,
        ));
}

#[test]
#[ignore = "pv3 RED: Brick BarrierSpend::Shatter bypasses Refraction instance cap and drains all 6 instances plus HP: live dmg=0 absorb=true, dotaoss dmg=105 absorb=false"]
fn brick_consumes_only_two_refraction_instances_without_damaging_hp() {
    // Live Dota 7029: Brick (`barrier_damage = 200`, `damage = 150` physical) against Templar
    // Assassin's R4 Refraction (6 instances x 30 barrier) consumes only 2 instances (1 from
    // barrier_damage, 1 from physical damage -> 4 remaining) and deals 0 HP damage!
    let (mut s, [mars, ta, ctrl]) = TestServer::arena([
        Seat::rad(HeroId::MARS).neutral(2, "item_brick", Some(item("item_enhancement_mystical"))),
        Seat::dire(HeroId::TEMPLAR_ASSASSIN)
            .east(350)
            .level(7)
            .learn(dotaoss_proto::AbilityId::REFRACTION, 4),
        Seat::dire(HeroId::LINA).east(450),
    ])
    .passive()
    .build();

    // Control: bare Brick deals ~124 physical HP damage to Lina in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(mars).use_neutral_on(ctrl).until_cast();
    s.advance(550.ms());
    s.observe_damage_since(m_ctrl, ctrl)
        .by_item("item_brick")
        .assert_in(Interval::data(
            "control: bare Brick deals ~124 to Lina",
            123..=125,
        ));

    // TA casts R4 Refraction (6 instances): Brick consumes only 2 instances (leaving 4!) and 0 HP dmg!
    s.hero(mars).refresh_hero(true, true);
    s.hero(ta)
        .cast(dotaoss_proto::AbilityId::REFRACTION)
        .until_cast();
    s.advance(100.ms());
    let hp_pre = s.observe(ta).hp;
    let m_ta = s.checkpoint();
    s.hero(mars).use_neutral_on(ta).until_cast();
    s.advance(550.ms());
    s.observe_damage_since(m_ta, ta)
        .by_item("item_brick")
        .assert_eq(0);
    (s.observe(ta).hp - hp_pre).assert_in(Interval::data(
        "TA HP untouched by Brick (only 0.55s regen)",
        0..=3,
    ));
    s.observe(ta)
        .has_effect(dotaoss_proto::EffectId::REFRACTION_ABSORB)
        .assert_true();
}

#[test]
fn brick_shattering_ethereal_aphotic_shield_breaks_and_explodes() {
    // Live Dota 7029: even when Abaddon is Ethereal (Ghost Scepter blocks Brick's 150 Physical),
    // Brick's 200 barrier_damage shatters L1 Aphotic Shield (120 barrier), removing the modifier
    // and triggering Aphotic Shield's AoE Magical explosion onto nearby Mars (~79 Magical).
    let (mut s, [mars, aba, ctrl_aba]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_heart").neutral(
            2,
            "item_brick",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::ABADDON)
            .east(350)
            .level(1)
            .learn(dotaoss_proto::AbilityId::APHOTIC_SHIELD, 1)
            .item("item_ghost"),
        Seat::dire(HeroId::ABADDON)
            .offset(350, 250)
            .level(1)
            .learn(dotaoss_proto::AbilityId::APHOTIC_SHIELD, 1),
    ])
    .passive()
    .build();

    // Control: Brick shatters non-Ethereal L1 Aphotic Shield and triggers its ~79 Magical burst.
    s.hero(ctrl_aba)
        .cast_on(dotaoss_proto::AbilityId::APHOTIC_SHIELD, ctrl_aba)
        .until_cast();
    s.advance(100.ms());
    let m_ctrl = s.checkpoint();
    s.hero(mars).use_neutral_on(ctrl_aba).until_cast();
    s.advance(550.ms());
    s.observe(ctrl_aba)
        .has_effect(dotaoss_proto::EffectId::APHOTIC_SHIELD)
        .assert_false();
    s.observe_damage_since(m_ctrl, mars)
        .by_ability(dotaoss_proto::AbilityId::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "control: Brick shattering non-Ethereal L1 Aphotic Shield explodes (~79 Magical)",
            75..=84,
        ));

    // Ethereal Abaddon with L1 Aphotic Shield: Brick's 200 barrier_damage STILL breaks and
    // explodes Aphotic Shield even though Ethereal blocks Brick's 150 Physical damage!
    s.hero(mars).refresh_hero(true, true);
    s.hero(aba)
        .cast_on(dotaoss_proto::AbilityId::APHOTIC_SHIELD, aba)
        .until_cast();
    s.advance(100.ms());
    s.hero(aba).use_item("item_ghost").until_cast();
    s.advance(100.ms());
    let m_eth = s.checkpoint();
    s.hero(mars).use_neutral_on(aba).until_cast();
    s.advance(550.ms());
    s.observe(aba)
        .has_effect(dotaoss_proto::EffectId::APHOTIC_SHIELD)
        .assert_false();
    s.observe_damage_since(m_eth, mars)
        .by_ability(dotaoss_proto::AbilityId::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "Brick shattering Ethereal L1 Aphotic Shield explodes (~79 Magical)",
            75..=84,
        ));
}

#[test]
#[ignore = "pv3 RED: Brick BarrierSpend::Shatter skips HitTrigger::BarrierAbsorbed so Shard Aphotic Shield omits absorbed-damage reflection: live 235, dotaoss 139"]
fn brick_shattering_shard_aphotic_shield_reflects_absorbed_damage() {
    // Live Dota 7029: Abaddon's Aghanim's Shard reflects 75% of damage absorbed by Aphotic Shield
    // (`absorb_to_damage = 75%`). When Brick's 200 barrier_damage breaks R4 Aphotic Shield (200),
    // Mars takes both the 200 explosion AND the Shard absorbed-damage reflection (~235 total),
    // just as when a normal Rapier melee hit breaks it.
    let (mut s, [mars, ctrl_aba, aba]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .items(["item_rapier", "item_heart", "item_heart"])
            .neutral(2, "item_brick", Some(item("item_enhancement_mystical"))),
        Seat::dire(HeroId::ABADDON)
            .offset(120, 0)
            .level(7)
            .learn(dotaoss_proto::AbilityId::APHOTIC_SHIELD, 4)
            .shard(),
        Seat::dire(HeroId::ABADDON)
            .offset(350, 0)
            .level(7)
            .learn(dotaoss_proto::AbilityId::APHOTIC_SHIELD, 4)
            .shard(),
    ])
    .passive()
    .build();

    // Control: melee Rapier hit breaking Shard R4 Aphotic Shield deals explosion + Shard reflect (~235..260).
    s.hero(ctrl_aba)
        .cast_on(dotaoss_proto::AbilityId::APHOTIC_SHIELD, ctrl_aba)
        .until_cast();
    s.advance(100.ms());
    let m_ctrl = s.checkpoint();
    s.hero(mars).attack(ctrl_aba).until_hit();
    s.hero(mars).hold();
    s.advance(100.ms());
    s.observe(ctrl_aba)
        .has_effect(dotaoss_proto::EffectId::APHOTIC_SHIELD)
        .assert_false();
    s.observe_damage_since(m_ctrl, mars)
        .by_ability(dotaoss_proto::AbilityId::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "control: melee break of Shard R4 Aphotic Shield deals explosion + Shard reflect",
            230..=265,
        ));

    // Brick shattering Shard R4 Aphotic Shield (200 barrier_damage) also triggers Shard reflect!
    s.hero(aba)
        .cast_on(dotaoss_proto::AbilityId::APHOTIC_SHIELD, aba)
        .until_cast();
    s.advance(100.ms());
    let m_br = s.checkpoint();
    s.hero(mars).use_neutral_on(aba).until_cast();
    s.advance(550.ms());
    s.observe(aba)
        .has_effect(dotaoss_proto::EffectId::APHOTIC_SHIELD)
        .assert_false();
    // 200 explosion alone on 27.6% MR Mars = ~139; with Shard 75% reflect (+150 raw) = ~235..265.
    s.observe_damage_since(m_br, mars)
        .by_ability(dotaoss_proto::AbilityId::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "Brick vs Shard R4 Aphotic Shield (200 explosion + 150 Shard reflect)",
            230..=265,
        ));
}

#[test]
fn brick_pavise_partial_absorb_kaya_amp_ethereal_and_blink_disjoint() {
    // Live Dota 7029:
    // 1. Pavise (250 phys barrier): Brick drains 200 -> 50 left, then 150 phys on 6.5-armor Lina
    //    (107.9) deals ~58 HP damage!
    // 2. Kaya (+6% spell amp) amplifies Brick physical damage on 3.5-armor Lina (124 -> 131..132).
    // 3. Ethereal (Ghost Scepter) blocks Brick's physical damage (0 dmg).
    // 4. Blink Dagger disjoints Brick mid-flight (0 dmg).
    let (mut s, [mars, lina_pav, lina_kaya, lina_ghost, lina_blink]) = TestServer::arena([
        Seat::rad(HeroId::MARS).neutral(2, "item_brick", Some(item("item_enhancement_mystical"))),
        Seat::dire(HeroId::LINA).offset(350, 0).item("item_pavise"),
        Seat::dire(HeroId::LINA).offset(350, 200),
        Seat::dire(HeroId::LINA)
            .offset(350, -200)
            .item("item_ghost"),
        Seat::dire(HeroId::LINA).offset(550, 0).item("item_blink"),
    ])
    .passive()
    .build();

    // 1. Pavise (250 barrier) -> 50 barrier remains after 200 drain -> 107.9 - 50 = ~58 dmg.
    s.hero(lina_pav)
        .use_item_on("item_pavise", lina_pav)
        .until_cast();
    s.advance(100.ms());
    let m_pav = s.checkpoint();
    s.hero(mars).use_neutral_on(lina_pav).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_pav, lina_pav)
        .by_item("item_brick")
        .assert_in(Interval::data(
            "Brick through 250 Pavise deals ~58 HP dmg",
            56..=60,
        ));

    // 2. Kaya +6% spell amp on 3.5-armor Lina: 150 * 1.06 / 1.21 = 131.4 (131..=132).
    s.hero(mars).refresh_hero(true, true).item("item_kaya");
    s.advance(100.ms());
    let m_k = s.checkpoint();
    s.hero(mars).use_neutral_on(lina_kaya).until_cast();
    s.advance(550.ms());
    s.observe_damage_since(m_k, lina_kaya)
        .by_item("item_brick")
        .assert_in(Interval::data(
            "Brick + Kaya +6% on 3.5-armor Lina = 131.4",
            130..=133,
        ));

    // 3. Ethereal blocks Brick physical damage.
    s.hero(mars).refresh_hero(true, true);
    s.hero(lina_ghost).use_item("item_ghost").until_cast();
    s.advance(100.ms());
    let m_g = s.checkpoint();
    s.hero(mars).use_neutral_on(lina_ghost).until_cast();
    s.advance(550.ms());
    s.observe_damage_since(m_g, lina_ghost)
        .by_item("item_brick")
        .assert_eq(0);

    // 4. Blink Dagger disjoints Brick mid-flight (550u at 1400 u/s = 0.39s -> blink at 0.1s).
    s.hero(mars).refresh_hero(true, true);
    let m_b = s.checkpoint();
    s.hero(mars).use_neutral_on(lina_blink).until_cast();
    s.advance(100.ms());
    s.hero(lina_blink)
        .use_item_on("item_blink", dotaoss_testkit::arena_east(1400))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_b, lina_blink)
        .by_item("item_brick")
        .assert_eq(0);
}
