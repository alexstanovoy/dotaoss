//! Section C: W — Brain Sap (`bane_brain_sap`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::bane_passive_vs_sven;

#[test]
fn brain_sap_rank_sweep_mana_cd_pure_damage_heal_and_bkb_pierce() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 105 / 120 / 135 / 150, CD = 17 / 15 / 13 / 11s, cast_point = 0.2s,
    // cast_range = 625, Pure BKB-piercing damage & self-heal = 90 / 160 / 230 / 300.
    for (rank, mana_cost, cd_s, dmg) in [
        (1u8, 105, 17u64, 90),
        (2, 120, 15, 160),
        (3, 135, 13, 230),
        (4, 150, 11, 300),
    ] {
        let (mut s, [bane, sven]) = bane_passive_vs_sven(7, &[(Ab::BRAIN_SAP, rank)], 625);
        s.hero(bane).set_vitals(Some(200), Some(300));
        s.hero(sven).item(ItemId::HEART).item("item_black_king_bar");
        s.hero(sven).use_item("item_black_king_bar").until_cast();
        s.advance(100.ms());

        let hp0 = s.observe(bane).hp;
        let m = s.checkpoint();
        s.hero(bane).cast_on(Ab::BRAIN_SAP, sven).until_cast();
        s.observe(bane).pos.assert_eq(ARENA_WEST);
        s.observe(bane).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.2s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(bane)
            .ability(Ab::BRAIN_SAP)
            .cooldown
            .assert_in(Interval::data(
                "Brain Sap CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe_damage_since(m, sven)
            .by_ability(Ab::BRAIN_SAP)
            .assert_eq(dmg);
        (s.observe(bane).hp - hp0).assert_in(Interval::data(
            "Brain Sap self-heal == dmg + 0.2s regen",
            dmg..=(dmg + 4),
        ));
    }
}

#[test]
fn brain_sap_l10r_range_l25r_damage_shard_aoe_gleipnir_and_secondary_heal() {
    // L10R TalentSlot::of::<1>(): +125 range (625 -> 750).
    // L25R TalentSlot::of::<7>(): +275 damage (300 -> 575).
    // Shard: -4s CD (11 -> 7s), 550 AoE (widened by Gleipnir +60 -> 610), 30% secondary heal!
    let (mut s, [bane, primary, sec_in, sec_out]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(25)
            .learn(Ab::BRAIN_SAP, 4)
            .talent(TalentSlot::of::<1>())
            .talent(TalentSlot::of::<7>())
            .shard()
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(750).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(750 + 530)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(750 + 600).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bane).set_vitals(Some(300), None);
    s.advance(100.ms());

    // Bare Shard (550 AoE): casts from ARENA_WEST onto 750u without walking, hits primary & sec_in (530u),
    // misses sec_out (600u), CD = 7s, heals 575 + 30% of 575 (172.5) = 747..748!
    let hp0 = s.observe(bane).hp;
    let m1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, primary).until_cast();
    s.observe(bane).pos.assert_eq(ARENA_WEST);
    s.observe(bane)
        .ability(Ab::BRAIN_SAP)
        .cooldown
        .assert_in(Interval::data("Shard Brain Sap R4 CD = 7s", 6.s()..=7.s()));
    s.observe_damage_since(m1, primary)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(575);
    s.observe_damage_since(m1, sec_in)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(575);
    s.observe_damage_since(m1, sec_out)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(0);
    (s.observe(bane).hp - hp0).assert_in(Interval::data(
        "Shard Brain Sap heal = 575 + 172.5 + Heart regen",
        745..=775,
    ));

    // Equip Gleipnir (+60 AoE -> 610): sec_out at 600u from primary is NOW hit for 575 Pure!
    s.hero(bane).item("item_gungir").refresh_hero(true, true);
    s.hero(primary).set_pools(100, 100);
    s.hero(sec_in).set_pools(100, 100);
    s.hero(sec_out).set_pools(100, 100);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, primary).until_cast();
    s.observe_damage_since(m2, sec_out)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(575);
}

#[test]
fn brain_sap_overkill_heal_kaya_amp_anti_heal_ethereal_linkens_and_lotus() {
    // 1. Overkill heal probe: kill a 50 HP enemy creep with R4 Brain Sap (300 Pure):
    //    Does Bane heal full 300 HP or only 50 HP (`health_lost`)?
    let (mut s, [bane, sven]) = bane_passive_vs_sven(7, &[(Ab::BRAIN_SAP, 4)], 450);
    let creep = s.spawn_demo_melee_creep(bane, Team::Dire, arena_east(250));
    s.hero(bane).set_vitals(Some(200), None);
    s.unit(creep).set_vitals(Some(50), None);
    s.advance(100.ms());

    let hp0 = s.observe(bane).hp;
    s.hero(bane).cast_on(Ab::BRAIN_SAP, creep).until_cast();
    s.observe(creep).alive.assert_false();
    // Confirmed on live Dota 7029: Brain Sap heals by actual HP lost (~50 + regen), not overkill 300!
    (s.observe(bane).hp - hp0).assert_in(Interval::data(
        "Brain Sap overkill heal on 50 HP creep == actual HP lost",
        50..=54,
    ));

    // 2. Kaya (+6% spell amp -> 300 * 1.06 = 318 Pure) + Ethereal (Ghost Scepter on Sven: Pure ignores Ethereal!).
    s.hero(bane)
        .item("item_kaya")
        .refresh_hero(true, true)
        .set_vitals(Some(200), None);
    s.hero(sven).item(ItemId::HEART).item("item_ghost");
    s.hero(sven).use_item("item_ghost").until_cast();
    s.advance(100.ms());
    let hp_k = s.observe(bane).hp;
    let m_k = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, sven).until_cast();
    s.observe_damage_since(m_k, sven)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(318);
    // Brain Sap heals for actual health lost (Kaya-amped 318 + 0.2s regen).
    (s.observe(bane).hp - hp_k).assert_in(Interval::data(
        "Brain Sap + Kaya heal == 318 + 0.2s regen",
        318..=322,
    ));

    // 3. Linken's blocks Brain Sap; Lotus reflects Brain Sap onto Bane!
    s.hero(bane).refresh_hero(true, true);
    s.hero(sven)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_lotus_orb");
    s.advance(100.ms());
    let m_lk = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, sven).until_cast();
    s.observe_damage_since(m_lk, sven)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(0);

    s.hero(bane).refresh_hero(true, true);
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    let m_lot = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, sven).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_lot, sven)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(318);
    s.observe_damage_since(m_lot, bane)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(300);
}

#[test]
fn brain_sap_heal_against_aphotic_shield_barrier() {
    // Bane holds Aether Lens (850u range) and casts from 720u away (> 675u Aphotic Shield burst
    // radius) so Shield's explosion cannot confound Bane's heal delta.
    let (mut s, [bane, sven, aba]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .item("item_aether_lens"),
        Seat::dire(HeroId::SVEN).east(720).item(ItemId::HEART),
        Seat::dire(HeroId::ABADDON)
            .east(820)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
    ])
    .passive()
    .build();

    s.hero(aba)
        .cast_on(Ab::APHOTIC_SHIELD, sven)
        .until_effect(sven, dotaoss_proto::EffectId::APHOTIC_SHIELD);
    s.hero(bane).set_vitals(Some(200), Some(300));
    s.advance(100.ms());

    // Brain Sap deals 300 Pure; R4 Aphotic Shield absorbs 210 barrier, leaving 90 HP lost on Sven.
    let m = s.checkpoint();
    let hp_before = s.observe(bane).hp;
    s.hero(bane).cast_on(Ab::BRAIN_SAP, sven).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(90);
    (s.observe(bane).hp - hp_before).assert_in(Interval::data(
        "Brain Sap heal vs 210 barrier (90 HP lost vs 300 full)",
        88..=95,
    ));
}
