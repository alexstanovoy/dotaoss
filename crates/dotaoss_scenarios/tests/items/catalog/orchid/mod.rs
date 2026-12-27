//! Dota 7.42a (`build 7029`) parity tests for Orchid Malevolence (`item_orchid`) and its recipe
//! (`item_recipe_orchid`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};
mod legacy_non_vscript;

#[test]
fn orchid_combine_stats_soul_burn_timeline_30pct_burst_recast_and_dispel() {
    // Orchid Malevolence = Oblivion Staff (1625) + Claymore (1350) + Recipe (300) = 3275g:
    // - Passive: +12 INT (+144 max mana, +1.5% MR, +12 base dmg on INT), +35 AS, +20 bonus dmg, +2.5 mana regen.
    // - Active Soul Burn (`modifier_orchid_malevolence_debuff`): 125 mana, 18.0s CD (shared "orchid"),
    //   900 cast range, 5.0s silence (blocks spells, allows items!), deals 30% of damage taken during
    //   Soul Burn as Magical damage at expiry (`by_item("item_orchid")`); Basic-dispellable (0 burst)!
    let (mut s, [lion, es]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(400)
            .item(ItemId::HEART)
            .item("item_phase_boots")
            .skills(&[(Ab::FISSURE, 1)]),
    ])
    .passive()
    .build();

    // Auto-combine from Oblivion Staff + Claymore + Recipe!
    s.hero(lion)
        .item("item_oblivion_staff")
        .item("item_claymore")
        .item("item_recipe_orchid");
    s.advance(100.ms());
    s.observe(lion).item("item_orchid").has.assert_true();
    s.observe(lion)
        .item("item_oblivion_staff")
        .has
        .assert_false();
    s.observe(lion).item("item_claymore").has.assert_false();
    s.observe(lion)
        .item("item_recipe_orchid")
        .has
        .assert_false();

    // Lion L1 + Orchid: max_mana = 303 + 144 = 447, avg dmg = 51 + 12 (INT) + 20 (bonus) = 83.
    s.observe(lion).max_mana.assert_eq(447);
    s.observe(lion).attack_damage.assert_eq(83);

    // 1. Cast Soul Burn: 125 mana spent (447 -> 322), 18.0s CD, silences ES (blocks Fissure, allows Phase Boots!).
    s.hero(lion).use_item_on("item_orchid", es).until_cast();
    s.observe(lion).mana.assert_in(Interval::data(
        "Soul Burn costs 125 mana (447 -> 322)",
        322..=324,
    ));
    s.observe(lion)
        .item("item_orchid")
        .cooldown
        .assert_in(Interval::data("Orchid CD = 18.0s", 17700.ms()..=18050.ms()));
    s.observe(es).silenced.assert_true();
    s.observe(es)
        .has_effect(Ef::ORCHID_MALEVOLENCE_DEBUFF)
        .assert_true();
    // Silence blocks spells (Fissure) but STILL allows items (Phase Boots)!
    s.hero(es)
        .try_cast_on(Ab::FISSURE, lion)
        .expect_any_rejected();
    s.hero(es).use_item("item_phase_boots").until_cast();
    s.observe(es).phased.assert_true();

    // Deal 400 Pure damage during Soul Burn -> mid-beat reads at +2.0s & +4.2s have 0 Orchid burst;
    // at expiry (+5.3s): 400 * 30% = 120 Magical * (1 - 0.2725) = 87.3 -> 87..88!
    let m_burn = s.checkpoint();
    s.hero(lion).damage_on(es, 400, DamageKind::Pure);
    s.advance(2.s());
    s.observe(es).silenced.assert_true();
    s.observe_damage_since(m_burn, es)
        .by_item("item_orchid")
        .assert_eq(0);
    s.advance(2200.ms());
    s.observe(es).silenced.assert_true();
    s.observe_damage_since(m_burn, es)
        .by_item("item_orchid")
        .assert_eq(0);
    s.advance(1100.ms());
    s.observe(es).silenced.assert_false();
    s.observe(es)
        .has_effect(Ef::ORCHID_MALEVOLENCE_DEBUFF)
        .assert_false();
    s.observe_damage_since(m_burn, es)
        .by_item("item_orchid")
        .assert_in(Interval::data(
            "Orchid 30% end-burst: 400 * 0.30 * (1 - 0.2725) = 87.3",
            87..=88,
        ));

    // 2. Basic dispel removes Soul Burn AND cancels the end-burst (0 Orchid damage)!
    s.hero(lion).refresh_hero(true, true);
    let m_disp = s.checkpoint();
    s.hero(lion).use_item_on("item_orchid", es).until_cast();
    s.hero(lion).damage_on(es, 400, DamageKind::Pure);
    s.advance(500.ms());
    s.dispel(es, false, false);
    s.observe(es).silenced.assert_false();
    s.observe(es)
        .has_effect(Ef::ORCHID_MALEVOLENCE_DEBUFF)
        .assert_false();
    s.advance(5.s());
    s.observe_damage_since(m_disp, es)
        .by_item("item_orchid")
        .assert_eq(0);

    // 3. Recast refresh mid-duration preserves accumulated damage until refreshed expiry!
    s.hero(lion).refresh_hero(true, true);
    let m_ref = s.checkpoint();
    s.hero(lion).use_item_on("item_orchid", es).until_cast();
    s.hero(lion).damage_on(es, 400, DamageKind::Pure);
    s.advance(2.s());
    s.hero(lion)
        .refresh_hero(true, true)
        .use_item_on("item_orchid", es)
        .until_cast();
    s.advance(3500.ms()); // past original 5.0s (5.5s total), still active from refresh (+3.5s < 5.0s)!
    s.observe(es)
        .has_effect(Ef::ORCHID_MALEVOLENCE_DEBUFF)
        .assert_true();
    s.observe_damage_since(m_ref, es)
        .by_item("item_orchid")
        .assert_eq(0);
    s.advance(1800.ms()); // past refreshed 5.0s -> pops 87..88!
    s.observe(es)
        .has_effect(Ef::ORCHID_MALEVOLENCE_DEBUFF)
        .assert_false();
    s.observe_damage_since(m_ref, es)
        .by_item("item_orchid")
        .assert_in(Interval::data(
            "Refreshed Orchid preserves accumulated 400 dmg and pops 87.3 at new expiry",
            87..=88,
        ));
}

#[test]
fn orchid_linkens_lotus_bkb_controls_backpack_cd_and_manta_illusion() {
    // 1. Manta illusions inherit +12 INT (+144 max mana), NOT +20 raw bonus damage!
    // 2. Linken's Sphere blocks Soul Burn; Lotus Orb reflects Soul Burn onto caster (silences + pops burst!).
    // 3. Popping BKB mid-Soul Burn dispels it (0 end-burst).
    // 4. Silenced CAN cast Orchid; backpack ticks 18s CD at 0.5x; Muted CANNOT cast Orchid!
    let (mut s, [lion, ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_orchid")
            .item(ItemId::HEART),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(-200)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(450)
            .item(ItemId::HEART)
            .item("item_sphere")
            .item("item_lotus_orb")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Manta illusion inherits +12 INT (423 + 144 = 567 max mana), NOT +20 bonus dmg!
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_ctrl2 = s.illusion(ctrl, 1);
    let ill_lion = s.illusion(lion, 0);
    let ill_lion2 = s.illusion(lion, 1);
    s.observe(ill_ctrl).max_mana.assert_eq(423);
    s.observe(ill_lion).max_mana.assert_eq(567);
    s.hero(ctrl).destroy(ill_ctrl);
    s.hero(ctrl).destroy(ill_ctrl2);
    s.hero(lion).destroy(ill_lion);
    s.hero(lion).destroy(ill_lion2);

    // 2. Linken's Sphere blocks Soul Burn!
    s.hero(lion).use_item_on("item_orchid", foe).until_cast();
    s.observe(foe).silenced.assert_false();
    s.observe(foe)
        .has_effect(Ef::ORCHID_MALEVOLENCE_DEBUFF)
        .assert_false();

    // 3. Lotus Orb reflects Soul Burn onto caster Lion (silences Lion & pops 30% burst on Lion)!
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m_lotus = s.checkpoint();
    s.hero(lion).use_item_on("item_orchid", foe).until_cast();
    s.observe(foe).silenced.assert_true();
    s.observe(lion).silenced.assert_true();
    s.hero(foe).damage_on(lion, 400, DamageKind::Pure);
    // Popping BKB on foe dispels foe's Soul Burn (0 burst on foe!), while reflected Soul Burn pops on Lion!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).silenced.assert_false();
    s.advance(5300.ms());
    s.observe_damage_since(m_lotus, foe)
        .by_item("item_orchid")
        .assert_eq(0);
    // Lion L1 + Manta (+10 INT) + Orchid (+12 INT) = 41 INT -> MR = 25 + 41*0.125 = 30.125% -> 120 * 0.69875 = 83.85!
    s.observe_damage_since(m_lotus, lion)
        .by_item("item_orchid")
        .assert_in(Interval::data(
            "Lotus-reflected Soul Burn pops on Lion: 120 * (1 - 0.30125) = 83.85",
            83..=85,
        ));

    // 4. Silenced CAN cast Orchid; backpack ticks 18s CD at 0.5x (4s -> ~16s left); Muted CANNOT cast!
    s.advance(4200.ms()); // wait past foe's 9.0s BKB (5.3 + 4.2 = 9.5s) while Linken's (14s CD) is still down!
    s.hero(lion)
        .refresh_hero(true, true)
        .control(lion, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_orchid", foe).until_cast();
    s.observe(foe).silenced.assert_true();
    s.hero(lion).backpack("item_orchid", 0);
    s.advance(4.s());
    s.observe(lion)
        .item("item_orchid")
        .cooldown
        .assert_in(Interval::data(
            "Backpack ticks Orchid 18s CD at 0.5x (4s -> ~16s left)",
            15600.ms()..=16200.ms(),
        ));
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>())
        .refresh_hero(true, true)
        .mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_orchid", foe)
        .expect_any_rejected();
}

#[test]
fn orchid_soul_burn_scales_with_kaya_and_status_resist_ignores_barrier_and_pops_if_dropped() {
    let (mut s, [caster_kaya, caster_drop, foe_kaya, foe_sr, foe_bar]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .items(["item_orchid", "item_kaya", "item_voodoo_mask"]),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .level(1)
            .item("item_orchid"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(350)
            .items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(HeroId::EARTHSHAKER).offset(350, 200).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_sange_and_yasha",
        ]),
        Seat::dire(HeroId::EARTHSHAKER).offset(350, -200).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_royale_with_cheese",
        ]),
    ])
    .passive()
    .build();

    // 1. Kaya (+10% spell amp) amplifies Soul Burn pop: 400 * 0.30 * 1.10 * 0.7275 = 96.03.
    let m_kaya = s.checkpoint();
    s.hero(caster_kaya)
        .use_item_on("item_orchid", foe_kaya)
        .until_cast();
    s.hero(caster_kaya)
        .damage_on(foe_kaya, 400, DamageKind::Pure);

    // 2. Sange & Yasha (+16% Status Resistance) shortens Soul Burn from 5.0s to 4.2s;
    //    dropping Orchid before expiry still pops the 30% burst (400 * 0.30 * 0.7275 = 87.3).
    let m_sr = s.checkpoint();
    s.hero(caster_drop)
        .use_item_on("item_orchid", foe_sr)
        .until_cast();
    s.hero(caster_drop).damage_on(foe_sr, 400, DamageKind::Pure);
    s.hero(caster_drop)
        .drop_item("item_orchid", dotaoss_testkit::arena_offset(40, 200));

    // 3. Damage fully absorbed by Block of Cheese 500 barrier does NOT contribute to Soul Burn pop.
    s.hero(foe_bar)
        .use_item("item_royale_with_cheese")
        .until_cast();
    s.hero(caster_kaya).refresh_hero(true, true);
    let m_bar = s.checkpoint();
    s.hero(caster_kaya)
        .use_item_on("item_orchid", foe_bar)
        .until_cast();
    s.hero(caster_kaya)
        .damage_on(foe_bar, 500, DamageKind::Pure);

    // At +4.5s: foe_sr (4.2s duration) has already popped; foe_kaya (5.0s) is still silenced.
    s.advance(4.5.s());
    s.observe(foe_sr)
        .has_effect(Ef::ORCHID_MALEVOLENCE_DEBUFF)
        .assert_false();
    s.observe_damage_since(m_sr, foe_sr)
        .by_item("item_orchid")
        .assert_in(Interval::data("dropped Orchid still pops 87.3", 86..=88));
    s.observe(foe_kaya)
        .has_effect(Ef::ORCHID_MALEVOLENCE_DEBUFF)
        .assert_true();

    // At +5.5s: foe_kaya pops for 96 (Kaya +10% amp); foe_bar pops for 0 (barrier absorbed all 500).
    s.advance(1.0.s());
    s.observe_damage_since(m_kaya, foe_kaya)
        .by_item("item_orchid")
        .assert_in(Interval::data(
            "Kaya +6% Soul Burn pop: 120 * 1.06 * 0.7275 = 92.5",
            92..=94,
        ));
    s.observe_damage_since(m_bar, foe_bar)
        .by_item("item_orchid")
        .assert_eq(0);
}
