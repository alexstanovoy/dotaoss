//! Torrent (`kunkka_torrent`) and Tidebringer (`kunkka_tidebringer`) tests (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, kk_passive_vs, kk_vs};

#[test]
fn torrent_all_four_ranks_timeline_delay_stun_slow_dispel_and_cast_cancel() {
    // Ranks 1..=4: damage [110, 180, 250, 320] over 1.4s stun (live 8 rounded-up ticks, dotaoss 7: RED below),
    // slow -40% for [1, 2, 3, 4]s (basic dispellable), delay 1.6s, CD [16, 14, 12, 10]s, mana 90, cast point 0.4s.
    let (mut s, [kunkka, foe]) = kk_passive_vs(HeroId::LION, 400, 18, &[(Ab::TORRENT, 1)]);
    s.hero(foe).item(ItemId::LOTUS_ORB).item(ItemId::HEART);

    // 1. Cast cancel during 0.4s cast point spends no mana and starts no CD.
    // L18 Kunkka INT = 18 + 17*1.8 = 48.6 -> 48 -> max mana = 75 + 48*12 = 651.
    s.observe(kunkka).mana.assert_eq(651);
    s.hero(kunkka).cast_on(Ab::TORRENT, arena_east(400));
    s.advance(200.ms());
    s.hero(kunkka).stop();
    s.advance(400.ms());
    s.observe(kunkka).mana.assert_eq(651);
    s.observe(kunkka)
        .ability(Ab::TORRENT)
        .cooldown
        .assert_eq(0.s());

    // 2. Ranks 1..=4 damage & CD on 0% MR melee creep: [dotaoss 7 ticks, live 8 rounded-up ticks] totals.
    for (rank, oss_dmg, live_dmg, cd_s) in [
        (1u8, 112, 112, 16u64),
        (2, 182, 184, 14),
        (3, 252, 256, 12),
        (4, 322, 320, 10),
    ] {
        if rank > 1 {
            s.hero(kunkka).learn(Ab::TORRENT, 1);
        }
        s.hero(kunkka).refresh();
        let creep = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(250));
        s.unit(creep).hold();
        let m = s.checkpoint();
        s.hero(kunkka)
            .cast_on(Ab::TORRENT, arena_east(250))
            .until_cast();
        s.observe(kunkka)
            .ability(Ab::TORRENT)
            .cooldown
            .assert_eq(DurationExt::s(cd_s));
        s.advance(3.4.s());
        s.observe_damage_since(m, creep)
            .by_ability(Ab::TORRENT)
            .assert_in(Interval::data(
                "Torrent rank total on 0% MR creep (dotaoss 7 ticks..=live 8 ticks: RED torrent_erupts_in_eight_rounded_up_ticks)",
                oss_dmg.min(live_dmg)..=oss_dmg.max(live_dmg),
            ));
        s.hero(kunkka).destroy(creep);
    }

    // 3. R4 timeline on Lion: not erupted at 1.1s, airborne + phased + mid-ticks at 2.1s,
    // full damage & slow after stun ends at 3.3s, basic dispellable slow cleared by Lotus!
    s.hero(kunkka).refresh();
    let m4 = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TORRENT, arena_east(400))
        .until_cast();
    s.advance(1.1.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::TORRENT)
        .assert_eq(0);

    s.advance(1.s()); // 2.1s (0.5s into 1.4s stun)
    s.observe(foe).stunned.assert_true();
    s.observe(foe).phased.assert_true();
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::TORRENT)
        .assert_in(Interval::data(
            "R4 Torrent mid-beat at 2.1s: 3 ticks (live 3 * 30 = 90, dotaoss 3 * 34 = 102: RED torrent_erupts_in_eight_rounded_up_ticks)",
            90..=102,
        ));

    s.advance(1.2.s()); // 3.3s: stun ended, slow active (-40% of 290 = 174), full damage ~232..=240!
    s.observe(foe).stunned.assert_false();
    s.observe(foe).has_effect(Ef::TORRENT_SLOW).assert_true();
    s.observe(foe).move_speed.assert_eq(fx(174));
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::TORRENT)
        .assert_in(Interval::data(
            "R4 Torrent full damage (320 raw vs Lion MR; live 8 * 30 = 240, dotaoss 238: RED torrent_erupts_in_eight_rounded_up_ticks)",
            238..=240,
        ));

    // Lotus Orb basic-dispels Torrent slow!
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::TORRENT_SLOW).assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));
}

#[test]
#[ignore = "pv3 RED: Torrent erupts in 7 ticks of 1.4s / 0.2s in dotaoss vs 8 ticks rounded up per tick on live 7029 (0% MR creep: R2 182 vs 184, R3 252 vs 256; R1 control = 112 in both)"]
fn torrent_erupts_in_eight_rounded_up_ticks() {
    // Live Dota 7029 splits torrent_damage into 8 ticks and rounds each tick up on a 0% MR melee creep:
    //   R1 110 / 8 = 13.75 -> 14 * 8 = 112, R2 180 / 8 = 22.5 -> 23 * 8 = 184, R3 250 / 8 = 31.25 -> 32 * 8 = 256
    //   (R3 probe: 8 hits of 32, creep HP lost 255 = 256 - 1 regen); dotaoss deals 7 ticks of 1.4s / 0.2s
    //   rounded up (R1 7 * 16 = 112, R2 7 * 26 = 182, R3 7 * 36 = 252), so only R1 agrees.
    let (mut s, [kunkka, _]) = kk_passive_vs(HeroId::LION, 1400, 18, &[(Ab::TORRENT, 1)]);
    for (rank, live_dmg, label) in [
        (
            1u8,
            112,
            "Control: R1 Torrent on 0% MR creep (8 * 14 = 7 * 16 = 112)",
        ),
        (
            2,
            184,
            "R2 Torrent on 0% MR creep: 8 ticks of ceil(180 / 8) = 23",
        ),
        (
            3,
            256,
            "R3 Torrent on 0% MR creep: 8 ticks of ceil(250 / 8) = 32",
        ),
    ] {
        if rank > 1 {
            s.hero(kunkka).learn(Ab::TORRENT, 1);
        }
        s.hero(kunkka).refresh();
        let creep = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(250));
        s.unit(creep).hold();
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(kunkka)
            .cast_on(Ab::TORRENT, arena_east(250))
            .until_cast();
        s.advance(3.4.s());
        s.observe_damage_since(m, creep)
            .by_ability(Ab::TORRENT)
            .assert_in(Interval::data(label, live_dmg..=live_dmg));
        s.hero(kunkka).destroy(creep);
    }
}

#[test]
fn torrent_bkb_takes_magical_damage_without_stun_or_active_slow() {
    let (mut s, [kunkka, foe]) = kk_passive_vs(HeroId::LION, 400, 7, &[(Ab::TORRENT, 4)]);
    s.hero(foe).item("item_black_king_bar").item(ItemId::HEART);

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TORRENT, arena_east(400))
        .until_cast();
    s.advance(2.1.s());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));
    s.advance(1.3.s());
    // 320 * 0.2905 (BKB Lion MRED torrent_erupts_in_eight_rounded_up_ticks) = 93: live 8 rounded-up ticks of 11.6 = 96, dotaoss 7 ticks = 98.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::TORRENT)
        .assert_in(Interval::data(
            "R4 Torrent deals BKB-mitigated Magical damage (live 96, dotaoss 98: RED torrent_erupts_in_eight_rounded_up_ticks)",
            96..=98,
        ));
}

#[test]
#[ignore = "pv3 RED: Torrent skips modifier_kunkka_torrent_slow on BKB enemy in dotaoss (false), whereas live 7029 applies it dormant during BKB (true; ms stays 290; un-BKB control = true)"]
fn torrent_applies_dormant_slow_debuff_during_bkb() {
    // Control: without BKB, Torrent applies modifier_kunkka_torrent_slow (true in both).
    // With BKB active: live Dota 7029 still places modifier_kunkka_torrent_slow (dormant, ms=290),
    // whereas dotaoss skips applying Ef::TORRENT_SLOW (false).
    let (mut s, [kunkka, foe_ctrl, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(7).learn(Ab::TORRENT, 4),
        Seat::dire(HeroId::LION).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(350, 120)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.hero(kunkka)
        .cast_on(Ab::TORRENT, arena_east(350))
        .until_cast();
    s.advance(2.1.s());
    s.observe(foe_ctrl)
        .has_effect(Ef::TORRENT_SLOW)
        .assert_true();
    s.observe(foe_bkb).move_speed.assert_eq(fx(290));
    s.observe(foe_bkb)
        .has_effect(Ef::TORRENT_SLOW)
        .assert_true();
}

#[test]
fn torrent_talents_l15_dmg_stun_l20_cd_l25_aoe_and_gleipnir() {
    // L15R (TalentSlot::of::<3>()): +25% Torrent dmg & stun (320 -> 400, 1.4 -> 1.75s).
    // L20R (TalentSlot::of::<5>()): -4s Torrent CD (10 -> 6s).
    // L25R (TalentSlot::of::<7>()): +75 Spell AoE (radius 250 -> 325); + Gleipnir (+75 -> 400).
    let (mut s, [kunkka, foe]) = kk_passive_vs(HeroId::LION, 370, 25, &[(Ab::TORRENT, 4)]);
    s.hero(foe).item(ItemId::HEART);

    let m0 = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TORRENT, arena_east(0))
        .until_cast();
    s.advance(3.3.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::TORRENT)
        .assert_eq(0);

    s.hero(kunkka)
        .item("item_gungir")
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<7>())
        .refresh();
    let m1 = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TORRENT, arena_east(0))
        .until_cast();
    s.observe(kunkka)
        .ability(Ab::TORRENT)
        .cooldown
        .assert_eq(6.s());
    s.advance(3.15.s());
    s.observe(foe).stunned.assert_true();
    s.advance(500.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::TORRENT)
        .assert_in(Interval::data(
            "L15R (+25%) + L25R + Gleipnir Torrent at 370u (400 raw vs Lion MR; live 300, dotaoss 296: RED torrent_erupts_in_eight_rounded_up_ticks)",
            296..=300,
        ));
}

#[test]
#[ignore = "pv3 RED: Torrent snapshots Kaya spell amp at cast (dotaoss=252, live 7029=240 dynamic; carried control=248 live / 252 dotaoss)"]
fn torrent_kaya_backpack_during_delay_spell_amp() {
    // Control: Kaya kept carried throughout 1.6s delay + eruption (248 live / 252 dotaoss).
    // Backpacking Kaya right after cast: live Dota 7029 reads dynamically (240 unamped),
    // whereas dotaoss snapshots at cast (252).
    let (mut s, [kunkka, foe]) = kk_passive_vs(HeroId::LION, 400, 7, &[(Ab::TORRENT, 4)]);
    s.hero(kunkka).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    let m_ctrl = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TORRENT, arena_east(400))
        .until_cast();
    s.advance(3.4.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::TORRENT)
        .assert_in(Interval::data(
            "Control: R4 Torrent with Kaya carried (+6%; live 248, dotaoss 252: RED torrent_erupts_in_eight_rounded_up_ticks)",
            248..=252,
        ));

    s.hero(kunkka).refresh();
    let m_bp = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TORRENT, arena_east(400))
        .until_cast();
    s.hero(kunkka).backpack(ItemId::KAYA, 0);
    s.advance(3.4.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::TORRENT)
        .assert_in(Interval::data(
            "Torrent reads Kaya dynamically during eruption (240 live vs 252 snapshotted)",
            228..=242,
        ));
}

#[test]
#[ignore = "pv3 RED: Tidebringer starts with autocast OFF when learned in dotaoss (cd=0, cleave=0), whereas live 7029 starts ON by default (cd=4s, cleave>180; manual cast control cleaves in both)"]
fn tidebringer_starts_with_autocast_on_when_learned() {
    // Control: manual cast_on(TIDEBRINGER, lion) cleaves onto behind hero in both engines.
    // Default autocast state: immediately after learning Tidebringer (WITHOUT toggling autocast),
    // plain attack(lion) triggers Tidebringer cleave & starts 4s CD on live Dota 7029, whereas
    // dotaoss defaults autocast to OFF (cd=0s, cleave=0)!
    let (mut s, [kunkka, lion, behind]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(7)
            .learn(Ab::TIDEBRINGER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: manual cast_on(TIDEBRINGER, lion) cleaves in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(kunkka).cast_on(Ab::TIDEBRINGER, lion);
    s.advance(800.ms());
    s.hero(kunkka).stop();
    s.observe_damage_since(m_ctrl, behind)
        .by_ability(Ab::TIDEBRINGER)
        .assert_in(Interval::data(
            "Control: manual Tidebringer cleaves behind Lion",
            240..=300,
        ));

    // Refresh CD (do NOT toggle autocast!) and issue plain attack: live 7029 autocasts Tidebringer!
    s.hero(kunkka).refresh();
    let m_auto = s.checkpoint();
    s.hero(kunkka).attack(lion).until_hit_on(lion);
    s.hero(kunkka).stop();
    s.observe(kunkka)
        .ability(Ab::TIDEBRINGER)
        .cooldown
        .assert_in(Interval::data(
            "Default-ON Tidebringer goes on 4s CD",
            3.s()..=4.2.s(),
        ));
    s.observe_damage_since(m_auto, behind)
        .by_ability(Ab::TIDEBRINGER)
        .assert_in(Interval::data(
            "Default-ON Tidebringer cleaves behind Lion",
            240..=300,
        ));
}

#[test]
fn tidebringer_manual_ranks_cleave_l10_slow_l15_dmg_l20_cleave_and_break() {
    // Use manual cast_on(TIDEBRINGER, lion) so both engines fire identically regardless of default autocast!
    // Ranks 1..=4: bonus damage [35, 70, 105, 140] (L15L Slot 2: +80 -> 220),
    // cleave 150% (L20L Slot 4: +80% -> 230%), CD [13, 10, 7, 4]s, L10L (Slot 0): -60% slow for 1.0s.
    let (mut s, [kunkka, lion, behind]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(20)
            .learn(Ab::TIDEBRINGER, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1: CD 13s, +35 bonus dmg. L20 Kunkka dmg 122..=128 + 35 = 157..=163; 150% cleave = 235..=245;
    // vs Lion 3 armor (mult 0.8475) = 199..=208!
    let m1 = s.checkpoint();
    s.hero(kunkka).cast_on(Ab::TIDEBRINGER, lion);
    s.advance(800.ms());
    s.hero(kunkka).stop();
    s.observe(kunkka)
        .ability(Ab::TIDEBRINGER)
        .cooldown
        .assert_in(Interval::data("R1 Tidebringer 13s CD", 11.5.s()..=13.5.s()));
    s.observe_damage_since(m1, behind)
        .by_ability(Ab::TIDEBRINGER)
        .assert_in(Interval::data(
            "R1 Tidebringer 150% cleave on 3-armor Lion",
            196..=212,
        ));

    // Upgrade to R4 + L10L (-60% slow 1s) + L15L (+80 dmg -> 220) + L20L (+80% cleave -> 230%)!
    // Wait past 1.7s attack swing cooldown before manual R4 swing!
    s.advance(1.2.s());
    s.hero(kunkka)
        .learn(Ab::TIDEBRINGER, 3)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .refresh();
    let m4 = s.checkpoint();
    s.hero(kunkka).cast_on(Ab::TIDEBRINGER, lion);
    s.advance(900.ms());
    s.hero(kunkka).stop();
    s.observe(kunkka)
        .ability(Ab::TIDEBRINGER)
        .cooldown
        .assert_in(Interval::data("R4 Tidebringer 4s CD", 2.8.s()..=4.2.s()));
    s.observe(lion)
        .has_effect(Ef::TIDEBRINGER_SLOW)
        .assert_true();
    s.observe(lion).move_speed.assert_eq(fx(116));
    s.observe_damage_since(m4, behind)
        .by_ability(Ab::TIDEBRINGER)
        .assert_in(Interval::data(
            "R4 + L15L + L20L Tidebringer 230% cleave on 3-armor Lion",
            660..=688,
        ));
    s.advance(1.2.s());
    s.observe(lion)
        .has_effect(Ef::TIDEBRINGER_SLOW)
        .assert_false();

    // Break suppresses Tidebringer cleave and keeps Tidebringer off CD!
    s.hero(kunkka).refresh();
    s.apply_silver_edge_break(kunkka);
    let m_brk = s.checkpoint();
    s.hero(kunkka).attack(lion).until_hit_on(lion);
    s.hero(kunkka).stop();
    s.observe_damage_since(m_brk, behind)
        .by_ability(Ab::TIDEBRINGER)
        .assert_eq(0);
    s.observe(kunkka)
        .ability(Ab::TIDEBRINGER)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn tidebringer_evasion_does_not_spend_cd_or_cleave() {
    // Evaded manual Tidebringer against Windrun (100% evasion): 0 damage, 0 cleave, CD stays 0!
    let (mut s, [kunkka, wr, behind]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(7)
            .learn(Ab::TIDEBRINGER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(120)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_ev = s.checkpoint();
    s.hero(kunkka).cast_on(Ab::TIDEBRINGER, wr);
    s.advance(900.ms());
    s.hero(kunkka).stop();
    s.observe_damage_since(m_ev, wr).by_attack().assert_eq(0);
    s.observe_damage_since(m_ev, behind)
        .by_ability(Ab::TIDEBRINGER)
        .assert_eq(0);
    s.observe(kunkka)
        .ability(Ab::TIDEBRINGER)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn tidebringer_l25_armor_pierce_increases_primary_damage_against_high_armor() {
    // Use manual cast_on(TIDEBRINGER, tank) so both engines fire Tidebringer identically!
    // L25L (TalentSlot::of::<6>()): +25% Tidebringer armor pierce on primary target!
    // Tank Lion armor = 3 + 15 (Assault) + 10 (Platemail) = 28 -> phys mult 0.3731 -> 104..=107 bare;
    // with L25L +25% pierce -> effective armor 21 -> mult 0.4425 -> ~125!
    let (mut s, [kunkka, tank]) = kk_vs(HeroId::LION, 120, 25, &[(Ab::TIDEBRINGER, 4)]);
    s.hero(tank)
        .item("item_assault")
        .item("item_platemail")
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(kunkka).cast_on(Ab::TIDEBRINGER, tank);
    s.advance(800.ms());
    s.hero(kunkka).stop();
    s.observe_damage_since(m0, tank)
        .by_attack()
        .assert_in(Interval::data(
            "Control: bare R4 Tidebringer vs 28-armor Lion (~106)",
            98..=114,
        ));

    s.hero(kunkka)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh();
    let m1 = s.checkpoint();
    s.hero(kunkka).cast_on(Ab::TIDEBRINGER, tank);
    s.advance(800.ms());
    s.hero(kunkka).stop();
    s.observe_damage_since(m1, tank)
        .by_attack()
        .assert_in(Interval::data(
            "L25L +25% armor pierce Tidebringer vs 28-armor Lion (~125 vs ~106)",
            118..=134,
        ));
}
