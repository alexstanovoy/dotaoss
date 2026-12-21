//! Laguna Blade (R) ranks, 0.25s delay, L20R CD, Shard Supercharged 12->7 trim,
//! Linken's/Lotus/BKB/Eul's, and Flame Cloak dynamic amp scenarios for Lina.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval};

use super::{fx, lina_passive_vs_axe, lina_vs_axe, use_bkb};

#[test]
fn lina_laguna_blade_all_ranks_mana_cd_delay_l20r_and_shard_supercharged() {
    // Laguna Blade R1..R3:
    // mana: 150/300/450, cd: 70/60/50 (-20s L20R TalentSlot::of::<5>() -> 30s), damage: 360/525/690 Magical,
    // delay: 0.25s. Shard: grants 5.0s Supercharged + immediately sets Fiery Soul to 12 stacks (trims to 7 on expiry!).
    // L20 Lina INT = 28 + 19*4 = 104 -> max_mana = 75 + 104*12 = 1323.
    // L1 Axe (18 INT -> 27.25% MR -> 0.7275): R1 262, R2 382, R3 502.
    let (mut s, [lina, foe]) = lina_passive_vs_axe(20, &[(Ab::FIERY_SOUL, 4)], 450);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lina).max_mana.assert_eq(1323);

    for (mana, cd_s, exp_dmg) in [(150i32, 70u64, 262i32), (300, 60, 382), (450, 50, 502)] {
        s.hero(lina)
            .learn(Ab::LAGUNA_BLADE, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
        s.observe(lina).mana.assert_in(Interval::data(
            "Laguna Blade mana remaining from 1323",
            (1323 - mana)..=(1323 - mana + 6),
        ));
        s.observe(lina)
            .ability(Ab::LAGUNA_BLADE)
            .cooldown
            .assert_in(Interval::data(
                "Laguna Blade rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe(foe)
            .has_effect(Ef::LINA_LAGUNA_BLADE)
            .assert_true();

        // Mid-delay (t=0.10s < 0.25s): no damage yet!
        s.advance(100.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::LAGUNA_BLADE)
            .assert_eq(0);

        // Post-impact (t=0.40s): exact rank damage!
        s.advance(300.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::LAGUNA_BLADE)
            .assert_in(Interval::data(
                "Laguna Blade rank Magical damage",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
    }

    // L20R (-20s CD -> 30s) + Shard Supercharged (12 Fiery Soul stacks -> +30% MS: 290*1.30 = 377 -> trims to 7 stacks = 340.75 after 5s!):
    s.hero(lina)
        .talent(TalentSlot::of::<5>())
        .shard()
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());

    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.observe(lina)
        .ability(Ab::LAGUNA_BLADE)
        .cooldown
        .assert_in(Interval::data(
            "L20R -20s Laguna CD (30s)",
            29.7.s()..=30.0.s(),
        ));
    s.observe(lina)
        .has_effect(Ef::LINA_SUPER_CHARGED)
        .assert_true();
    s.observe(lina).move_speed.assert_in(Interval::data(
        "Shard Supercharged 12 stacks (+30% MS: 377)",
        fx(376)..=fx(378),
    ));

    // After 5.5s, Supercharged expires and Fiery Soul trims from 12 down to 7 (+17.5% MS = 340.75)!
    s.advance(5.5.s());
    s.observe(lina)
        .has_effect(Ef::LINA_SUPER_CHARGED)
        .assert_false();
    s.observe(lina).move_speed.assert_in(Interval::data(
        "Post-Supercharged 7 stacks (+17.5% MS: 340.75)",
        fx(340)..=fx(341),
    ));
}

#[test]
fn lina_laguna_blade_linkens_lotus_bkb_and_euls_dodge() {
    let (mut s, [lina, foe]) = lina_vs_axe(18, &[(Ab::LAGUNA_BLADE, 3)], 450);
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item("item_cyclone")
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Linken's Sphere blocks Laguna Blade!
    let m_link = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m_link, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_eq(0);

    // 2. Lotus Orb reflects Laguna Blade onto Lina!
    // L18 Lina INT = 96 -> MR = 25 + 96*0.125 = 37.0% -> 690 * 0.63 = 434.7 -> 435!
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m_lot, lina)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Lotus reflected R3 Laguna hits L18 Lina (435)",
            432..=438,
        ));

    // 3. BKB mitigates Laguna Blade R3 by 60% MR!
    // L1 Axe (18 + 16 Linken's + 10 Cyclone = 44 INT -> 30.5% MR) + BKB 60% -> 690 * 0.695 * 0.40 = 191.82 -> 192!
    s.hero(lina).refresh_hero(true, true).set_pools(100, 100);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Laguna Blade R3 vs BKB 60% MR (192)",
            189..=195,
        ));

    // 4. Eul's Scepter cyclone during 0.25s delay dodges Laguna Blade damage!
    s.advance(9.5.s());
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_eul = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.hero(foe).use_item_on("item_cyclone", foe).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m_eul, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_eq(0);
}

#[test]
fn lina_laguna_blade_linkens_block_with_shard_no_supercharged() {
    // Probes whether casting Shard Laguna Blade into Linken's Sphere still grants Supercharged on live!
    let (mut s, [lina, foe]) =
        lina_passive_vs_axe(18, &[(Ab::FIERY_SOUL, 4), (Ab::LAGUNA_BLADE, 3)], 450);
    s.hero(lina).shard();
    s.hero(foe).item(ItemId::LINKENS_SPHERE).item(ItemId::HEART);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_eq(0);
    s.observe(lina)
        .has_effect(Ef::LINA_SUPER_CHARGED)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Laguna Blade snapshots spell amp at cast in dotaoss (SOFT 502 when Flame Cloak is cast during the 0.25s damage delay) while live Dota 7029 applies Flame Cloak's amp at impact (act 653 in 3/3 runs, = pre-cast Flame Cloak control 653)"]
fn lina_laguna_blade_flame_cloak_cast_mid_delay_is_dynamic() {
    // Control: casting Laguna Blade R3 with Flame Cloak ALREADY active deals ~653 in both engines.
    // Test: casting Laguna Blade R3 bare then IMMEDIATELY casting IMMEDIATE Flame Cloak during 0.25s delay:
    // live evaluates amp dynamically at impact (653), while dotaoss snapshots at cast (502)!
    let (mut s, [lina, foe]) = lina_passive_vs_axe(18, &[(Ab::LAGUNA_BLADE, 3)], 450);
    s.hero(lina).item("item_ultimate_scepter");
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Positive control: Flame Cloak already active before Laguna Blade -> ~653!
    s.hero(lina).cast(Ab::FLAME_CLOAK).until_cast();
    let m_ctrl = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Control: Laguna Blade R3 with Flame Cloak active (~653)",
            648..=658,
        ));

    // Wait Flame Cloak out (8.0s total), refresh, cast Laguna Blade bare + Flame Cloak mid-delay!
    s.advance(7.8.s());
    s.observe(lina)
        .has_effect(Ef::LINA_FLAME_CLOAK)
        .assert_false();
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.hero(lina).cast(Ab::FLAME_CLOAK).until_cast();
    // Timeline control (both engines): Flame Cloak is already active while Laguna's 0.25s damage delay is pending.
    s.observe(lina)
        .has_effect(Ef::LINA_FLAME_CLOAK)
        .assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_eq(0);
    s.advance(0.5.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Laguna Blade + Flame Cloak cast mid-delay (live 653 vs dotaoss 502)",
            648..=658,
        ));
}
