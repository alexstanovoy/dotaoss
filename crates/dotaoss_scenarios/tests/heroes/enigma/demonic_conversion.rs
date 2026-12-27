//! Section C: W — Demonic Summoning (`enigma_demonic_conversion`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{enigma_passive_vs_pudge, fx};

#[test]
fn demonic_conversion_rank_sweep_mana_cd_hp_cost_and_non_lethal_floor() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 70 / 80 / 90 / 100, flat HP cost = 75 / 100 / 125 / 150 (NO damage event!),
    // CD = 45 / 40 / 35 / 30s, cast_point = 0.3s, range = 400!
    for (rank, mana_cost, hp_cost, cd_s) in [
        (1u8, 70, 75, 45u64),
        (2, 80, 100, 40),
        (3, 90, 125, 35),
        (4, 100, 150, 30),
    ] {
        let (mut s, [enigma, _pudge]) =
            enigma_passive_vs_pudge(7, &[(Ab::DEMONIC_CONVERSION, rank)], 900);
        s.hero(enigma).set_vitals(Some(600), Some(300));
        s.advance(100.ms());

        let hp0 = s.observe(enigma).hp;
        let m = s.checkpoint();
        s.hero(enigma)
            .cast_on(Ab::DEMONIC_CONVERSION, arena_east(140))
            .until_cast();
        s.observe(enigma).pos.assert_eq(ARENA_WEST);
        s.observe(enigma).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.3s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(enigma)
            .ability(Ab::DEMONIC_CONVERSION)
            .cooldown
            .assert_in(Interval::data(
                "Demonic Summoning CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        // Flat HP cost paid cleanly with ZERO damage event!
        (hp0 - s.observe(enigma).hp).assert_in(Interval::data(
            "Demonic Summoning flat HP cost minus 0.3s regen",
            (hp_cost - 2)..=hp_cost,
        ));
        s.observe_damage_since(m, enigma).assert_eq(0);
    }

    // Non-lethal HP cost floor: R4 (150 HP cost) at 50 HP floors at 1 HP without dying!
    let (mut s2, [e2, _p2]) = enigma_passive_vs_pudge(7, &[(Ab::DEMONIC_CONVERSION, 4)], 900);
    s2.hero(e2).set_vitals(Some(50), Some(300));
    s2.advance(100.ms());
    s2.hero(e2)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(140))
        .until_cast();
    s2.observe(e2).alive.assert_true();
    s2.observe(e2)
        .hp
        .assert_in(Interval::data("Non-lethal HP floor = 1..2", 1..=2));
}

#[test]
fn demonic_conversion_r2_eidolon_stats_l20l_damage_l25l_extra_spawns_and_hp_scaling() {
    // R2 Eidolon (`npc_dota_eidolon` matches both dotaoss and live Dota 7029):
    // Base HP = 200 + 3% of Enigma's HP after cost, MS = 310, armor = 3, dmg = 27 (+25 L20L = 52),
    // L25L TalentSlot::of::<6>() spawns 3 + 4 = 7 Eidolons (indices 0..=6)!
    let (mut s, [enigma, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(25)
            .learn(Ab::DEMONIC_CONVERSION, 2)
            .talent(TalentSlot::of::<4>()) // L20L +25 Eidolon damage
            .talent(TalentSlot::of::<6>()) // L25L +4 Eidolons -> 7 total
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.hero(enigma).set_vitals(Some(1100), None);
    s.advance(100.ms());

    // After 100 HP cost -> 1000 HP -> 3% = +30 HP -> Eidolon max_hp = 230!
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, ARENA_WEST)
        .until_cast();
    let eid0 = s.summoned(enigma, Ab::DEMONIC_CONVERSION, "npc_dota_eidolon", 0);
    let eid6 = s.summoned(enigma, Ab::DEMONIC_CONVERSION, "npc_dota_eidolon", 6);
    s.observe(eid0).max_hp.assert_in(Interval::data(
        "R2 Eidolon 200 + 3% of 1000 HP = 230",
        229..=234,
    ));
    s.observe(eid0).move_speed.assert_eq(fx(310));
    s.observe(eid0).armor.assert_eq(fx(3));
    s.observe(eid0).attack_damage.assert_eq(27 + 25);
    s.observe(eid6).alive.assert_true();
    s.observe(eid6).attack_damage.assert_eq(27 + 25);
}
