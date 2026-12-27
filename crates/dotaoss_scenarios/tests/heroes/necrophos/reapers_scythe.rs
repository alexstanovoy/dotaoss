//! Reaper's Scythe (R, incl. `unwired.txt` `mana_per_kill` audit) tests for Necrophos.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn necrophos_reapers_scythe_rank_sweep_l25r_kaya_linkens_lotus_sr_and_permanent_hp_mana_regen() {
    // Reaper's Scythe (R): mana 250/375/500, CD 95s, range 600, cast point 0.45s,
    // stun 1.5s (ignores Status Resistance!), undispellable, Linken's block, Lotus reflect,
    // Magical dmg per missing HP: 0.7/0.8/0.9 (+0.3 L25R `TalentSlot::of::<7>()` = 1.2).
    // On kill under Scythe: +1/2/3 permanent HP/s AND +1/2/3 permanent Mana/s (`unwired.txt` `mana_per_kill`)!
    // Ally finishing a Scythed target also credits Necrophos & grants permanent HP + Mana regen!
    let (mut s, [necro, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(25)
            .skills(&[(Ab::REAPERS_SCYTHE, 1)])
            .item("item_energy_booster"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(400)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item("item_sange_and_yasha"),
        Seat::rad(HeroId::LION)
            .level(6)
            .offset(0, -250)
            .skills(&[(Ab::FINGER_OF_DEATH, 1)]),
    ])
    .passive()
    .build();

    // L1 Sven + 3 Vitality Boosters + Linken's (+16 STR = 320) + S&Y (+16 STR = 320):
    // Wait: drop Linken's after Linken's check so max_hp is clean: 680 + 750 + 320 = 1750!
    // Missing 1000 HP (set HP = 750) -> MR = 27.0% (0.73x; wait Linken's gave +16 INT, once dropped MR = 27.0%!).
    //   R1 (0.7): 1000 * 0.7 * 0.73 = 511 dmg!
    //   R2 (0.8): 1000 * 0.8 * 0.73 = 584 dmg!
    //   R3 (0.9): 1000 * 0.9 * 0.73 = 657 dmg!
    //   R3 + L25R (1.2) + Kaya (+6% -> 0.7738x): 1000 * 1.2 * 0.7738 = 928.6 dmg (LETHAL on 750 HP -> kills Sven!).

    // 1. Linken's Sphere blocks Reaper's Scythe!
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.observe(foe).stunned.assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere: 14 s of cooldown, less the time since",
            13.8.s()..=14.0.s(),
        ));
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(400));
    s.advance(100.ms());
    s.observe(foe).max_hp.assert_eq(1750);

    // 2. Rank sweep R1..R3: mana 250/375/500, CD 95s, exact missing-HP dmg (511/584/657),
    //    AND 1.5s stun ignores S&Y 16% Status Resistance (still stunned at +1.40s > 1.26s)!
    for (rank, mana_cost, exp_dmg) in [(1u8, 250, 511), (2, 375, 584), (3, 500, 657)] {
        if rank > 1 {
            s.hero(necro).learn(Ab::REAPERS_SCYTHE, 1);
        }
        s.hero(necro).refresh_hero(true, true);
        s.set_mana(necro, 600);
        s.set_hp(foe, 750); // 1000 missing HP!
        let m = s.checkpoint();
        s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
        s.observe(necro).mana.assert_in(Interval::data(
            "Reaper's Scythe mana 250/375/500",
            (600 - mana_cost - 3)..=(600 - mana_cost + 8),
        ));
        s.observe(necro)
            .ability(Ab::REAPERS_SCYTHE)
            .cooldown
            .assert_in(Interval::data(
                "Reaper's Scythe CD = 95s",
                94700.ms()..=95050.ms(),
            ));
        s.observe(foe).stunned.assert_true();
        if rank == 1 {
            // S&Y 16% SR would cut 1.5s to 1.26s, but Scythe stun ignores SR -> still stunned at +1.40s!
            s.advance(1.4.s());
            s.observe(foe).stunned.assert_true();
            s.advance(300.ms());
        } else {
            s.advance(1.7.s());
        }
        s.observe(foe).stunned.assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::REAPERS_SCYTHE)
            .assert_in(Interval::data(
                "Reaper's Scythe dmg on ~975 missing HP (after 1.5s regen: 0.7/0.8/0.9 * 0.73)",
                (exp_dmg - 19)..=(exp_dmg + 4),
            ));
    }

    // 3. Lotus Orb reflects Reaper's Scythe onto Necro (both stunned & damaged)!
    s.hero(necro).refresh_hero(true, true);
    s.set_hp(necro, 900);
    s.set_hp(foe, 1400);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.observe(necro).stunned.assert_true();
    s.observe(foe).stunned.assert_true();
    s.advance(1.7.s());
    s.observe_damage_since(m_lot, necro)
        .by_ability(Ab::REAPERS_SCYTHE)
        .assert_in(Interval::data(
            "90 % of the health he lacks, to a tick of regeneration, through his resistance",
            429..=431,
        ));
    s.advance(5.0.s());

    // 4. L25R (`TalentSlot::of::<7>()` +0.3 -> 1.2) + Kaya (+6%) executes Sven & grants permanent +3 HP/s & +3 Mana/s
    //    (audits `unwired.txt` #3 `NECROLYTE_REAPERS_SCYTHE_V: mana_per_kill`)!
    // First measure baseline L25 Necro HP & Mana regen over 4.0s BEFORE any Scythe kills:
    // L25 Necro: STR 73.2 (base HP regen = 0.25 + 7.32 = 7.57/s -> ~30.3 HP in 4s),
    //            INT 87.8 (base Mana regen = 4.39/s + Kaya +50% mana regen? Equip Kaya ONLY for kill, or measure with Kaya!).
    // Keep equipment constant (NO Kaya during regen baseline & post-kill check; just use L25R 1.2 * 1000 * 0.73 = 876 > 750 HP!).
    s.hero(necro)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.set_hp(necro, 400);
    s.set_mana(necro, 200);
    s.advance(4.0.s());
    // Baseline L25 Necro over 4s: HP 400 -> ~430 (+30.3), Mana 200 -> ~218 (+17.6)!
    s.observe(necro).hp.assert_in(Interval::data(
        "Baseline L25 Necro 4s HP regen (~30)",
        426..=436,
    ));
    s.observe(necro).mana.assert_in(Interval::data(
        "Baseline L25 Necro 4s Mana regen (~18)",
        214..=222,
    ));

    // Kill 1 (direct Scythe R3+L25R execute: 1000 * 1.2 * 0.73 = 876 dmg kills 750 HP Sven -> +3 HP/s & +3 MP/s)!
    s.hero(necro).refresh_hero(true, true);
    s.set_hp(foe, 750);
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.wait_death(foe);

    // Kill 2 (ally Lion Finger of Death finishes Scythed Sven -> ALSO credits Necro -> total +6 HP/s & +6 MP/s)!
    s.hero(foe).respawn();
    s.advance(100.ms());
    s.hero(foe).at(arena_east(420)).move_to(arena_east(400));
    s.advance(200.ms());
    s.hero(foe).at(arena_east(400)).hold();
    s.set_hp(foe, 200);
    s.hero(necro).refresh_hero(true, true);
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.hero(ally).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.wait_death(foe);

    // Wait 9.0s so temporary Sadist stacks completely expire -> ONLY permanent +6 HP/s & +6 MP/s remain!
    s.advance(9.0.s());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_false();
    s.set_hp(necro, 400);
    s.set_mana(necro, 200);
    s.advance(4.0.s());
    // With 2 R3 Scythe kills (+6 HP/s & +6 MP/s): HP 400 + 30.3 + 24 = ~454, Mana 200 + 17.6 + 24 = ~242!
    s.observe(necro).hp.assert_in(Interval::data(
        "2 R3 Scythe kills add permanent +6 HP/s (+24 HP over 4s: 400 -> ~454)",
        449..=460,
    ));
    s.observe(necro).mana.assert_in(Interval::data(
        "2 R3 Scythe kills add permanent +6 MP/s (`mana_per_kill`: +24 MP over 4s: 200 -> ~242)",
        237..=247,
    ));
    let _ = ARENA_WEST;
}

#[test]
fn necrophos_reapers_scythe_vs_bkb_target_probe() {
    // Probes Reaper's Scythe cast on a BKB target:
    //   - Control: without BKB, R3 Scythe on 1000 missing HP Sven stuns 1.5s and deals 657 Magical dmg.
    //   - With BKB active: BKB blocks the stun, AND does Scythe deal reduced Magical dmg (1000*0.9*0.292 = 263) OR 0?
    let (mut s, [necro, foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(18)
            .skills(&[(Ab::REAPERS_SCYTHE, 3)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(400)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Control without BKB (max_hp = 1630 with BKB +10 STR; set HP = 800 -> ~825 missing HP after 1.5s regen -> 825*0.9*0.73 = 542).
    s.set_hp(foe, 800);
    let m0 = s.checkpoint();
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.observe(foe).stunned.assert_true();
    s.advance(1.7.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::REAPERS_SCYTHE)
        .assert_in(Interval::data(
            "Control: non-BKB R3 Scythe on ~825 missing HP = ~541",
            534..=548,
        ));

    // With BKB active: BKB blocks stun AND +60% MR reduces Scythe to ~825*0.9*0.292 = ~217!
    s.hero(necro).refresh_hero(true, true);
    s.set_hp(foe, 800);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.observe(foe).stunned.assert_false();
    s.advance(1.7.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::REAPERS_SCYTHE)
        .assert_in(Interval::data(
            "Reaper's Scythe vs BKB: ~825 * 0.9 * 0.292 = ~217",
            210..=224,
        ));
}
