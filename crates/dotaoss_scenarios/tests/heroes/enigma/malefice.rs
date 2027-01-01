//! Section B: Q — Malefice (`enigma_malefice`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{enigma_passive_vs_pudge, fx};

#[test]
fn malefice_rank_sweep_mana_cd_range_damage_stun_and_timeline() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 100 / 110 / 120 / 130, CD = 20 / 18 / 16 / 14s, cast_point = 0.3s,
    // cast_range = 450 / 500 / 550 / 600, tick_rate = 2.0s, 3 procs (t=0, 2.0, 4.0s),
    // Magical dmg = 55 / 70 / 85 / 100 (on L1 Pudge 27% MR: 41 / 51 / 62 / 73 per proc),
    // stun = 0.3 / 0.5 / 0.7 / 0.9s.
    for (rank, mana_cost, cd_s, range, post_mr_dmg) in [
        (1u8, 100, 20u64, 450, 41),
        (2, 110, 18, 500, 52),
        (3, 120, 16, 550, 63),
        (4, 130, 14, 600, 73),
    ] {
        let (mut s, [enigma, pudge]) = enigma_passive_vs_pudge(7, &[(Ab::MALEFICE, rank)], range);
        s.hero(enigma).set_vitals(None, Some(300));
        s.hero(pudge).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(enigma).cast_on(Ab::MALEFICE, pudge).until_cast();
        s.observe(enigma).pos.assert_eq(ARENA_WEST);
        s.observe(enigma).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.3s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(enigma)
            .ability(Ab::MALEFICE)
            .cooldown
            .assert_in(Interval::data(
                "Malefice CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Proc 1 (t=0.15s): stunned + 1 * post_mr_dmg!
        s.advance(150.ms());
        s.observe(pudge)
            .has_effect(Ef::ENIGMA_MALEFICE)
            .assert_true();
        s.observe(pudge).stunned.assert_true();
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::MALEFICE)
            .assert_in(Interval::data(
                "Malefice proc 1",
                (post_mr_dmg - 1)..=(post_mr_dmg + 1),
            ));

        // Proc 2 (t=2.15s): 2 * post_mr_dmg!
        s.advance(2.0.s());
        s.observe(pudge).stunned.assert_true();
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::MALEFICE)
            .assert_in(Interval::data(
                "Malefice procs 1..2",
                (2 * post_mr_dmg - 2)..=(2 * post_mr_dmg + 2),
            ));

        // Proc 3 (t=4s, late by a few ticks in one live run of 8): 3 * post_mr_dmg; expired by t=5.25s!
        s.advance(2.3.s());
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::MALEFICE)
            .assert_in(Interval::data(
                "Malefice procs 1..3",
                (3 * post_mr_dmg - 2)..=(3 * post_mr_dmg + 2),
            ));
        s.advance(800.ms());
        s.observe(pudge)
            .has_effect(Ef::ENIGMA_MALEFICE)
            .assert_false();
        s.observe(pudge).stunned.assert_false();
    }
}

#[test]
fn malefice_l25r_instances_shard_stun_dispel_linkens_lotus_and_bkb_dormancy() {
    // 1. L25R TalentSlot::of::<7>() (+4 instances -> 7 procs total) + Shard (+0.3s stun -> 1.2s at R4).
    //    Pudge carries Linken's (+16 INT -> 28.6% MR -> 71 dmg/proc).
    let (mut s, [enigma, pudge]) = enigma_passive_vs_pudge(25, &[(Ab::MALEFICE, 4)], 450);
    s.hero(enigma).talent(TalentSlot::of::<7>()).shard();
    s.hero(pudge)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_lotus_orb");
    s.advance(100.ms());

    // Linken's blocks Malefice completely.
    let m_lk = s.checkpoint();
    s.hero(enigma).cast_on(Ab::MALEFICE, pudge).until_cast();
    s.advance(200.ms());
    s.observe(pudge)
        .has_effect(Ef::ENIGMA_MALEFICE)
        .assert_false();
    s.observe_damage_since(m_lk, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_eq(0);

    // Lotus reflects Malefice onto Enigma; basic dispel removes Malefice from Enigma!
    s.hero(enigma).refresh_hero(true, true);
    s.hero(pudge)
        .use_item_on("item_lotus_orb", pudge)
        .until_cast();
    let m_lot = s.checkpoint();
    s.hero(enigma).cast_on(Ab::MALEFICE, pudge).until_cast();
    s.advance(1.05.s()); // Shard 0.9 + 0.3 = 1.2s stun -> Pudge still stunned at 1.05s!
    s.observe(pudge)
        .has_effect(Ef::ENIGMA_MALEFICE)
        .assert_true();
    s.observe(pudge).stunned.assert_true();
    s.observe(enigma)
        .has_effect(Ef::ENIGMA_MALEFICE)
        .assert_true();
    s.hero(enigma).dispel(false, false);
    s.advance(100.ms());
    s.observe(enigma)
        .has_effect(Ef::ENIGMA_MALEFICE)
        .assert_false();

    // L25R gives 7 procs (t=0,2,4,6,8,10,12s): at t=6.3s (> base 4s), 4 procs landed (4*71=284)!
    s.advance(5.2.s());
    s.observe(pudge)
        .has_effect(Ef::ENIGMA_MALEFICE)
        .assert_true();
    s.observe_damage_since(m_lot, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_in(Interval::data(
            "L25R Malefice 4 procs vs Linken's 28.6% MR = 284",
            282..=286,
        ));

    // 2. BKB dormancy: R4 Malefice (0.9s stun) cast when BKB has ~0.5s left deals BKB-mitigated
    //    Magical dmg (~29) without stunning during BKB, then stuns once BKB expires!
    let (mut s2, [e2, f2]) = enigma_passive_vs_pudge(7, &[(Ab::MALEFICE, 4)], 450);
    s2.hero(f2).item(ItemId::HEART).item("item_black_king_bar");
    s2.hero(f2).use_item("item_black_king_bar").until_cast();
    s2.advance(8.2.s()); // 0.8s left on 9.0s BKB -> 0.3s cast point leaves 0.5s BKB!
    let m_b = s2.checkpoint();
    s2.hero(e2).cast_on(Ab::MALEFICE, f2).until_cast();
    s2.advance(100.ms());
    s2.observe(f2).debuff_immune.assert_true();
    s2.observe(f2).stunned.assert_false();
    s2.observe_damage_since(m_b, f2)
        .by_ability(Ab::MALEFICE)
        .assert_in(Interval::data(
            "R4 Malefice through BKB 60% MR = 29..30",
            28..=31,
        ));
    s2.advance(550.ms()); // BKB expired at +0.5s, dormant 0.9s stun takes hold until +0.9s!
    s2.observe(f2).debuff_immune.assert_false();
    s2.observe(f2).stunned.assert_true();
}

#[test]
fn malefice_kaya_drop_updates_dynamically() {
    let (mut s, [enigma, pudge]) = enigma_passive_vs_pudge(25, &[(Ab::MALEFICE, 4)], 450);
    s.hero(enigma)
        .talent(TalentSlot::of::<7>())
        .item("item_kaya");
    s.hero(pudge).item(ItemId::HEART);
    s.advance(100.ms());

    // In-test control: proc 1 with Kaya active deals 77..78 in both engines.
    let m0 = s.checkpoint();
    s.hero(enigma).cast_on(Ab::MALEFICE, pudge).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m0, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_in(Interval::data(
            "Proc 1 with Kaya = 78 (live 78 in 2 runs)",
            78..=78,
        ));

    // Drop Kaya adjacent, wait 0.5s, measure procs 2..4 (t=2,4,6s):
    // Live Dota 7029 updates dynamically (3 * 73 = 219).
    s.hero(enigma)
        .drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(500.ms());
    let m_after = s.checkpoint();
    s.advance(6.0.s());
    s.observe_damage_since(m_after, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_in(Interval::data(
            "3 post-drop unamped Malefice procs = 3 * 73 = 219 (snapshotted Kaya would be 3 * 78 = 234)",
            219..=219,
        ));
}

#[test]
fn enigma_malefice_during_tp_scroll_completes_tp_and_defers_cast() {
    let (mut s, [enigma, pudge]) = enigma_passive_vs_pudge(7, &[(Ab::MALEFICE, 4)], 450);
    s.hero(enigma)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    // In-test control: TP Scroll starts channeling cleanly at ARENA_WEST spending 75 mana.
    s.hero(enigma).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(enigma).pos.assert_eq(ARENA_WEST);
    s.observe(enigma)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    s.hero(enigma)
        .try_cast_on(Ab::MALEFICE, pudge)
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(enigma).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(pudge)
        .has_effect(Ef::ENIGMA_MALEFICE)
        .assert_false();
}

#[test]
fn malefice_keeps_ticking_after_enigma_dies() {
    // R4 Malefice: 3 instances of 100 Magical every 2.0s on Heart Pudge (27% MR -> 73 each).
    // Enigma dies 0.5s after the cast; the two later instances still land in both engines.
    let (mut s, [enigma, pudge, lion]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).level(7).learn(Ab::MALEFICE, 4),
        Seat::dire(HeroId::PUDGE).east(450).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(0, 300)
            .item(ItemId::HEART)
            .item("item_dagon_5"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let m0 = s.checkpoint();
    s.hero(enigma).cast_on(Ab::MALEFICE, pudge).until_cast();
    s.advance(300.ms());
    s.set_hp(enigma, 100);
    s.hero(lion)
        .use_item_on("item_dagon_5", enigma)
        .until_cast();
    s.advance(200.ms());
    s.observe(enigma).alive.assert_false();
    let m_dead = s.checkpoint();
    s.advance(5.0.s());
    s.observe_damage_since(m0, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_in(Interval::data(
            "All 3 R4 Malefice instances = 3 * 73",
            219..=219,
        ));
    s.observe_damage_since(m_dead, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_in(Interval::data(
            "2 Malefice instances after Enigma's death = 2 * 73",
            146..=146,
        ));
}

#[test]
fn malefice_cast_again_on_its_victim_keeps_its_beat() {
    // R4: 100 Magical on L1 Pudge (27% MR) = 73, at once and every 2 s.
    let (mut s, [enigma, pudge]) = enigma_passive_vs_pudge(12, &[(Ab::MALEFICE, 4)], 400);
    s.hero(pudge).item(ItemId::HEART);
    s.hero(enigma).item("item_refresher");
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(enigma).cast_on(Ab::MALEFICE, pudge).until_cast();
    s.advance(500.ms());
    // Control: the first beat comes with the first cast.
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_eq(73);
    s.hero(enigma)
        .use_item("item_refresher")
        .until_cast()
        .cast_on(Ab::MALEFICE, pudge)
        .until_cast();
    s.advance(200.ms());
    // Control: the second cast went off.
    s.observe(enigma)
        .ability(Ab::MALEFICE)
        .cooldown
        .assert_in(Interval::data(
            "R4 14 s cooldown, begun again 0.2 s ago",
            13.6.s()..=13.9.s(),
        ));
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_eq(73);
}

#[test]
fn malefice_shard_does_not_spawn_eidolon_when_demonic_conversion_unlearned() {
    // Enigma has Aghanim's Shard and Malefice R4, but Demonic Conversion is level 0 (unlearned).
    // Control: after learning Demonic Conversion R1, Malefice DOES spawn an Eidolon that attacks.
    let (mut s, [enigma, pudge]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(10)
            .learn(Ab::MALEFICE, 4)
            .shard()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(1)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();
    s.advance(100.ms());

    // Without Demonic Conversion learned: Malefice ticks, but spawns 0 Eidolons -> 0 attack dmg.
    let m0 = s.checkpoint();
    s.hero(enigma).cast_on(Ab::MALEFICE, pudge).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m0, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_eq(146);
    s.observe_damage_since(m0, pudge).by_attack().assert_eq(0);

    // Control: learn Demonic Conversion R1, wait for Malefice to clear, cast again -> Eidolon attacks!
    s.advance(3.s());
    s.hero(enigma)
        .learn(Ab::DEMONIC_CONVERSION, 1)
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(enigma).cast_on(Ab::MALEFICE, pudge).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m1, pudge)
        .by_attack()
        .assert_in(Interval::data("R1 Shard Eidolon attacks Pudge", 10..=200));
}

#[test]
fn malefice_shard_continues_spawning_eidolons_after_enigma_dies() {
    // Enigma has Shard + Malefice R4 + Demonic Conversion R2. Cast Malefice (spawns Eidolon #0
    // on tick 1), immediately kill Enigma, destroy Eidolon #0, and read at t=3.6s (cleanly after
    // tick 2 at t=2.0s and before tick 3 at t=4.0s) so only post-death tick-2 spawns can attack.
    let (mut s, [enigma, pudge]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(10)
            .learn(Ab::MALEFICE, 4)
            .learn(Ab::DEMONIC_CONVERSION, 2)
            .shard()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .passive(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(enigma).cast_on(Ab::MALEFICE, pudge).until_cast();
    s.advance(200.ms());
    // Bind and remove the tick-1 Eidolon so only post-death tick 2 can deal attack damage.
    let eid0 = s.summoned(enigma, Ab::DEMONIC_CONVERSION, "npc_dota_eidolon", 0);
    s.observe(eid0).alive.assert_true();
    s.hero(enigma).destroy(eid0);
    s.hero(enigma).suicide();
    s.wait_death(enigma);
    s.observe(enigma).alive.assert_false();

    let m_after = s.checkpoint();
    s.advance(3.4.s());
    // Control: Malefice tick 2 (at t=2.0s) still dealt 73 spell damage after Enigma's death.
    s.observe_damage_since(m_after, pudge)
        .by_ability(Ab::MALEFICE)
        .assert_eq(73);
    // Live 7029 spawns an R2 Eidolon on tick 2 after Enigma dies and it attacks Pudge
    // (1+ Pierce hits at 24..30 * 0.5 vs Hero armor -> >= 8 dmg; dotaoss spawns 0 -> 0 dmg).
    s.observe_damage_since(m_after, pudge)
        .by_attack()
        .assert_in(Interval::data(
            "post-death Shard Eidolon attacks Pudge after tick 2",
            8..=250,
        ));
}

/// The Shard "creates an Eidolon next to enemy Hero targets every instance of Malefice stun".
#[test]
#[ignore = "pv3 RED: Malefice's Shard calls its Eidolons for a Spirit Bear (live they strike it for 90 to 106; dotaoss 0)"]
fn malefice_shard_calls_an_eidolon_beside_a_spirit_bear() {
    let (mut s, [enigma, druid]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(20)
            .learn(Ab::MALEFICE, 4)
            .learn(Ab::DEMONIC_CONVERSION, 4)
            .shard(),
        Seat::dire(HeroId::LONE_DRUID).east(1500).level(20),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(400));
    let mark = s.checkpoint();
    s.hero(enigma).cast_on(Ab::MALEFICE, bear).until_cast();
    s.hero(enigma).hold();
    s.advance(3500.ms());
    s.observe_damage_since(mark, bear).by_attack().assert_gt(0);
}
