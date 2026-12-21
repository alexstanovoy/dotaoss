//! Section D: W — Blood Rite (`bloodseeker_blood_bath`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::bs_passive_vs_axe;

#[test]
fn blood_rite_rank_sweep_mana_cd_delay_pure_damage_and_silence() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 90 / 100 / 110 / 120, CD = 15 / 14 / 13 / 12s, cast_point = 0.3s, delay = 2.6s.
    // Pure damage = 100 / 155 / 210 / 265, silence_duration = 3 / 4 / 5 / 6s.
    for (rank, mana_cost, cd_s, dmg, sil_s) in [
        (1u8, 90, 15u64, 100, 3u64),
        (2, 100, 14, 155, 4),
        (3, 110, 13, 210, 5),
        (4, 120, 12, 265, 6),
    ] {
        let (mut s, [bs, axe]) = bs_passive_vs_axe(7, &[(Ab::BLOOD_RITE, rank)], 500);
        s.hero(bs).set_vitals(None, Some(300));
        s.hero(axe)
            .item(ItemId::HEART)
            .item("item_cloak")
            .item("item_platemail");
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(bs)
            .cast_on(Ab::BLOOD_RITE, arena_east(500))
            .until_cast();
        s.observe(bs).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.3s cast-point regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(bs)
            .ability(Ab::BLOOD_RITE)
            .cooldown
            .assert_in(Interval::data(
                "Blood Rite CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Timeline: 0 damage & not silenced at 1.2s and 2.3s; lands at 2.6s!
        s.advance(1.2.s());
        s.observe_damage_since(m, axe)
            .by_ability(Ab::BLOOD_RITE)
            .assert_eq(0);
        s.observe(axe).silenced.assert_false();

        s.advance(1.1.s()); // 2.3s
        s.observe_damage_since(m, axe)
            .by_ability(Ab::BLOOD_RITE)
            .assert_eq(0);
        s.observe(axe).silenced.assert_false();

        // Lands by 2.8s (0.5s later): exact Pure damage (ignores Cloak & Platemail!) + Silence!
        s.advance(0.5.s());
        s.observe_damage_since(m, axe)
            .by_ability(Ab::BLOOD_RITE)
            .assert_eq(dmg);
        s.observe(axe).silenced.assert_true();

        // Silence persists until sil_s - 0.5s, expires by sil_s + 0.3s.
        s.advance(Duration::from_millis(sil_s * 1000 - 600));
        s.observe(axe).silenced.assert_true();
        s.advance(0.9.s());
        s.observe(axe).silenced.assert_false();
    }
}

#[test]
fn blood_rite_talents_l15l_damage_l25r_silence_and_bloodrage_spell_amp() {
    // L15L TalentSlot::of::<2>() (+100 dmg -> 365) + L25R TalentSlot::of::<7>() (+3s silence -> 9s)
    // + R4 Bloodrage (+24% spell amp -> 365 * 1.24 = 452.6 -> 453)!
    let (mut s, [bs, axe]) = bs_passive_vs_axe(25, &[(Ab::BLOODRAGE, 4), (Ab::BLOOD_RITE, 4)], 500);
    s.hero(bs)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<7>());
    s.hero(axe).item(ItemId::HEART);
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();

    let m = s.checkpoint();
    s.hero(bs)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(453);
    s.observe(axe).silenced.assert_true();

    // Still silenced at 8.3s (> base 6s), ended by 9.4s!
    s.advance(8.1.s());
    s.observe(axe).silenced.assert_true();
    s.advance(1.1.s());
    s.observe(axe).silenced.assert_false();
}

#[test]
fn blood_rite_aoe_radius_boundary_and_gleipnir_aoe_increase() {
    // radius = 600 (`affected_by_aoe_increase = 1`).
    // Cast at east(500): Axe at east(1080) is 580u away (hit);
    // Pudge at east(1145) is 645u away (> 600 + 24 hull -> miss without Gleipnir).
    // With Gleipnir (+60 AoE -> 660u): Pudge at 645u IS hit!
    let (mut s, [bs, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(7)
            .learn(Ab::BLOOD_RITE, 4),
        Seat::dire(HeroId::AXE).east(1080).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(1145).item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m1 = s.checkpoint();
    s.hero(bs)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(265);
    s.observe(axe).silenced.assert_true();
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(0);
    s.observe(pudge).silenced.assert_false();

    // Equip Gleipnir (+60 AoE -> 660u) and recast at east(500): Pudge at 645u IS hit!
    s.hero(bs).item("item_gungir").refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(bs)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m2, pudge)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(265);
    s.observe(pudge).silenced.assert_true();
}

#[test]
fn blood_rite_bkb_dispel_status_resist_walk_out_and_caster_death() {
    // 1. BKB blocks BOTH Pure damage and Silence (`pierces_immunity = false`).
    let (mut s, [bs, axe]) = bs_passive_vs_axe(7, &[(Ab::BLOOD_RITE, 4)], 500);
    s.hero(axe).item(ItemId::HEART).item("item_black_king_bar");
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(bs)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m_bkb, axe)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(0);
    s.observe(axe).silenced.assert_false();

    // 2. Basic dispel removes Silence; Status Resistance (SnY 16% -> 6.0*0.84 = 5.04s) shortens Silence.
    let (mut s2, [bs2, axe2]) = bs_passive_vs_axe(7, &[(Ab::BLOOD_RITE, 4)], 500);
    s2.hero(axe2)
        .item(ItemId::HEART)
        .item("item_sange_and_yasha");
    s2.hero(bs2)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s2.advance(2.8.s());
    s2.observe(axe2).silenced.assert_true();
    s2.advance(4.6.s()); // 4.8s < 5.04s
    s2.observe(axe2).silenced.assert_true();
    s2.advance(0.6.s()); // 5.4s > 5.04s (< base 6.0s)
    s2.observe(axe2).silenced.assert_false();

    // Basic dispel clears silence immediately.
    s2.hero(bs2)
        .refresh_hero(true, true)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s2.advance(2.8.s());
    s2.observe(axe2).silenced.assert_true();
    s2.hero(axe2).dispel(false, false);
    s2.advance(100.ms());
    s2.observe(axe2).silenced.assert_false();

    // 3. Caster dies during 2.6s delay: Blood Rite STILL detonates and silences!
    let (mut s3, [bs3, axe3]) = bs_passive_vs_axe(7, &[(Ab::BLOOD_RITE, 4)], 500);
    s3.hero(axe3).item(ItemId::HEART);
    let m3 = s3.checkpoint();
    s3.hero(bs3)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s3.hero(bs3).suicide();
    s3.wait_death(bs3);
    s3.advance(2.8.s());
    s3.observe_damage_since(m3, axe3)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(265);
    s3.observe(axe3).silenced.assert_true();

    // 4. Target steps out before 2.6s -> 0 damage; Refresher double cast deals 2 * 265 = 530!
    let (mut s4, [bs4, axe4]) = bs_passive_vs_axe(7, &[(Ab::BLOOD_RITE, 4)], 500);
    s4.hero(axe4).item(ItemId::HEART);
    let m4 = s4.checkpoint();
    s4.hero(bs4)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s4.advance(1.s());
    s4.hero(axe4).at(arena_east(1200)); // outside 600u
    s4.advance(2.s());
    s4.observe_damage_since(m4, axe4)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(0);
    s4.observe(axe4).silenced.assert_false();

    // Double cast via refresh: both detonate -> 530 Pure!
    s4.hero(axe4).at(arena_east(500));
    let m5 = s4.checkpoint();
    s4.hero(bs4)
        .refresh_hero(true, true)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s4.hero(bs4)
        .refresh_hero(true, true)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s4.advance(3.2.s());
    s4.observe_damage_since(m5, axe4)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(530);
    let _ = Ef::SILENCED;
}

#[test]
#[ignore = "pv3 RED: Blood Rite snapshots Spell Amp at cast instead of detonation (live Dota 7029: 329, dotaoss: 265)"]
fn blood_rite_mid_delay_bloodrage_spell_amp() {
    // Control: casting Bloodrage BEFORE Blood Rite amplifies Pure damage to 265 * 1.24 = 329 in both engines.
    let (mut s, [bs, axe]) = bs_passive_vs_axe(7, &[(Ab::BLOODRAGE, 4), (Ab::BLOOD_RITE, 4)], 500);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();
    let mc = s.checkpoint();
    s.hero(bs)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(mc, axe)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(329);

    // Wait for Bloodrage to expire, then cast Blood Rite FIRST and Bloodrage during the 2.6s delay.
    // Live Dota 7029 evaluates Spell Amp at detonation -> 329; dotaoss snapshots at cast -> 265.
    s.wait_for_effect_end(bs, Ef::BLOODRAGE, 7.s());
    s.hero(bs).refresh_hero(true, true);
    s.hero(axe).set_pools(100, 100);
    let m = s.checkpoint();
    s.hero(bs)
        .cast_on(Ab::BLOOD_RITE, arena_east(500))
        .until_cast();
    s.advance(1.s());
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();
    s.advance(2.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::BLOOD_RITE)
        .assert_eq(329);
}
