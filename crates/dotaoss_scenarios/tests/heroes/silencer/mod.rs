//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Silencer (`npc_dota_hero_silencer`).

mod dotaoss_only;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{against_bear, against_lion};
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot,
};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

// =============================================================================
// Section A: Base Stats, Growth (L1..L30), and Brain Drain Innate
// =============================================================================

#[test]
fn silencer_base_stats_growth_l1_to_l30_and_brain_drain_suffer_in_silence() {
    // Silencer 7.42a (`build 7029`, Intelligence):
    // STR 19 (+2.2), AGI 22 (+2.2), INT 25 (+2.9), base armor 0, dmg 23..30 (avg 26.5 + floor(INT)),
    // MS 300, ranged attack range 600.
    // Brain Drain innate: level 1, permanent +1 INT (+2 if victim silenced) within 925u (even while
    // Broken!), skipped on Aegis; Suffer in Silence = +(5 + 0.5*lvl + 7 L10L)% damage dealt to AND
    // reduced from silenced enemies (disabled by Break).
    let (mut s, [sil, foe, victim, breaker]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER).level(1),
        Seat::dire(HeroId::SVEN)
            .east(220)
            .item(ItemId::RAPIER)
            .item("item_aegis")
            .item(ItemId::HEART), // 27% MR (0.73)
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(350), // 540 HP -> dies cleanly to Dagon 5
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .item(ItemId::SILVER_EDGE)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Exact stat progression L1, L6, L11, L21, L30 (clean, no stat items):
    s.observe(sil).max_hp.assert_eq(580);
    s.observe(sil).max_mana.assert_eq(375);
    s.observe(sil).move_speed.assert_eq(fx(300));
    s.observe(sil).attack_damage.assert_eq(51);
    s.observe(sil).ability(Ab::BRAIN_DRAIN).level.assert_eq(1);

    s.hero(sil).level(6);
    s.advance(100.ms());
    s.observe(sil).max_hp.assert_eq(800);
    s.observe(sil).max_mana.assert_eq(543);
    s.observe(sil).attack_damage.assert_eq(65);

    s.hero(sil).level(11);
    s.advance(100.ms());
    s.observe(sil).max_hp.assert_eq(1020);
    s.observe(sil).max_mana.assert_eq(723);

    s.hero(sil).level(21);
    s.advance(100.ms());
    s.observe(sil).max_hp.assert_eq(1460);
    s.observe(sil).max_mana.assert_eq(1071);

    s.hero(sil).level(30);
    s.advance(100.ms());
    s.observe(sil).max_hp.assert_eq(1840);
    s.observe(sil).max_mana.assert_eq(1383);
    s.observe(sil).attack_damage.assert_eq(135);

    // L30 + L10L (+7%): Suffer in Silence = 5 + 15 + 7 = 27% outgoing bonus & incoming reduction!
    s.hero(sil)
        .learn(Ab::GLOBAL_SILENCE, 3)
        .talent(TalentSlot::of::<0>()) // L10L +7% Brain Drain damage
        .item(ItemId::DAGON_5); // +10 all stats -> attack_damage 145
    s.advance(100.ms());
    s.observe(sil).attack_damage.assert_eq(145);

    // 1. Outgoing Dagon 5 unsilenced (800*0.73=584) vs silenced (+27% -> ~742)!
    let m_out0 = s.checkpoint();
    s.hero(sil).use_item_on(ItemId::DAGON_5, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_out0, foe)
        .by_item(ItemId::DAGON_5)
        .assert_in(Interval::data(
            "Unsilenced Dagon 5 (800*0.73=584)",
            574..=594,
        ));

    // Incoming Rapier attack from unsilenced Sven:
    let m_in0 = s.checkpoint();
    s.hero(foe).attack(sil).until_hit_on(sil);
    s.hero(foe).hold();
    s.observe_damage_since(m_in0, sil).assert_in(Interval::data(
        "Unsilenced Sven+Rapier hit on L30 Silencer",
        200..=300,
    ));

    // Cast Global Silence: outgoing Dagon 5 rises +27% (~742) AND incoming Sven hit drops -27%!
    s.hero(sil).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
    let m_out1 = s.checkpoint();
    s.hero(sil).use_item_on(ItemId::DAGON_5, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_out1, foe)
        .by_item(ItemId::DAGON_5)
        .assert_in(Interval::data(
            "Silenced Dagon 5 w/ L30+L10L +27% (~742)",
            726..=758,
        ));

    let m_in1 = s.checkpoint();
    s.hero(foe).attack(sil).until_hit_on(sil);
    s.hero(foe).hold();
    s.observe_damage_since(m_in1, sil).assert_in(Interval::data(
        "Silenced Sven+Rapier hit reduced -27%",
        145..=210,
    ));

    // 2. Silver Edge Break disables Suffer in Silence outgoing bonus (Dagon 5 drops back to ~584),
    //    while permanent INT steal STILL triggers (+2 INT when killing silenced victim while Broken)!
    s.hero(sil).refresh_hero(true, true);
    s.hero(breaker).use_item(ItemId::SILVER_EDGE);
    s.advance(150.ms());
    s.hero(breaker).attack(sil).until_hit_on(sil);
    s.hero(breaker).hold();
    s.advance(100.ms());
    s.observe(sil).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(sil).use_item_on(ItemId::DAGON_5, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_brk, foe)
        .by_item(ItemId::DAGON_5)
        .assert_in(Interval::data(
            "Broken Silencer Dagon 5 vs silenced drops back to ~584",
            574..=594,
        ));

    // 3. Aegis death on foe does NOT steal permanent INT (attack_damage stays 145);
    //    real kill of silenced victim steals +2 INT (attack_damage 145 -> 147)!
    s.hero(sil).hit(foe, 5000, DamageKind::Pure); // pops Aegis!
    s.advance(200.ms());
    s.observe(sil).attack_damage.assert_eq(145);

    s.hero(sil).refresh_hero(true, true);
    s.hero(sil)
        .use_item_on(ItemId::DAGON_5, victim)
        .until_cast();
    s.advance(200.ms());
    s.observe(victim).alive.assert_false();
    s.observe(sil).attack_damage.assert_eq(147);
}

#[test]
fn silencer_fractional_int_growth_l11_and_l21_attack_damage() {
    // Silencer INT = 25 + 2.9*(lvl-1): L11 = 54.0 (dmg 80), L21 = 83.0 (dmg 109).
    // Live Dota 7.42a (`build 7029`): L11 = 80, L21 = 109.
    let (mut s, [sil, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER).level(1),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // In-test control: L1 attack_damage = 51 matches in both engines.
    s.observe(sil).attack_damage.assert_eq(51);

    s.hero(sil).level(11);
    s.advance(100.ms());
    s.observe(sil).max_mana.assert_eq(723);
    s.observe(sil).attack_damage.assert_in(Interval::data(
        "L11 INT 25 + 10 float32 steps of 2.9 = 54.00.. -> 26 + 54",
        80..=80,
    ));

    s.hero(sil).level(21);
    s.advance(100.ms());
    s.observe(sil).max_mana.assert_eq(1071);
    s.observe(sil).attack_damage.assert_in(Interval::data(
        "L21 INT 25 + 20 float32 steps of 2.9 = 83.00.. -> 26 + 83",
        109..=109,
    ));
}

#[test]
fn brain_drain_does_not_steal_int_from_debuffed_victim_while_silencer_is_dead() {
    // Live Dota 7.42a (`build 7029`): Alive Silencer in 925u steals +1 INT (51 -> 52) when ally
    // kills foe1 (positive control), but when Silencer is dead and ally kills Arcane-Cursed foe2,
    // Silencer steals 0 INT (stays 52 after respawn).
    let (mut s, [sil, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(1)
            .skills(&[(Ab::ARCANE_CURSE, 1)]),
        Seat::rad(HeroId::SVEN).east(200).item(ItemId::DAGON_5),
        Seat::dire(HeroId::LION).east(350),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(-350),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(sil).attack_damage.assert_eq(51);

    // Positive control: alive Silencer in 925u steals +1 INT when ally kills foe1 -> 52!
    s.hero(ally).use_item_on(ItemId::DAGON_5, foe1).until_cast();
    s.advance(200.ms());
    s.observe(foe1).alive.assert_false();
    s.observe(sil).attack_damage.assert_in(Interval::data(
        "alive Silencer steals +1 INT: 26 + 25 + 1",
        52..=52,
    ));

    // Silencer curses foe2, Silencer dies, ally kills cursed foe2 -> wait for L1 respawn!
    s.hero(ally).refresh_hero(true, true);
    s.hero(sil)
        .cast_on(Ab::ARCANE_CURSE, arena_east(-350))
        .until_cast();
    s.advance(150.ms());
    s.hero(foe2).hit(sil, 5000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(sil).alive.assert_false();
    s.hero(ally).use_item_on(ItemId::DAGON_5, foe2).until_cast();
    s.advance(13.0.s());
    s.observe(sil).alive.assert_true();
    // Live Dota: stays 52 (+0).
    s.observe(sil).attack_damage.assert_in(Interval::data(
        "dead Silencer steals nothing: still 52",
        52..=52,
    ));
}

// =============================================================================
// Section B: Arcane Curse (Q)
// =============================================================================

#[test]
fn arcane_curse_app_dmg_dot_kaya_dynamic_bkb_dormant_pause_extend_l15l_gleipnir_and_dispel() {
    // R4 Arcane Curse: CD 16s, 80 app dmg + 40 DPS for 6s (+2s L15L = 8s), -25% slow,
    // Kaya dynamic, Basic dispel (Manta) clears, BKB takes Magical dmg with dormant slow waking after,
    // extends +2s (+1s L15L = +3s) on spell cast, Gleipnir widens radius 350 -> 410!
    let (mut s, [sil, foe, edge_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(18)
            .skills(&[(Ab::ARCANE_CURSE, 4), (Ab::GLOBAL_SILENCE, 3)])
            .item(ItemId::KAYA),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(6)
            .skills(&[(Ab::MEAT_HOOK, 1)])
            .item(ItemId::MANTA)
            .item(ItemId::HEART), // 28.25% MR (0.7175)
        Seat::dire(HeroId::AXE)
            .east(790) // 390u from (400,0): > 350+24=374 bare, < 410+24=434 Gleipnir!
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(250) // 150u from (400,0): inside bare 350u
            .item("item_black_king_bar")
            .item(ItemId::HEART), // 325 MS
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Bare R4 Arcane Curse w/ Kaya (+6%): app dmg 80*1.06*0.7175 = 60..61; misses edge_foe at 390u;
    //    backpack Kaya right after cast -> remaining 6 ticks run unamped (~234 total vs ~249 snap)!
    let m1 = s.checkpoint();
    s.hero(sil)
        .cast_on(Ab::ARCANE_CURSE, arena_east(400))
        .until_cast();
    s.observe(sil)
        .ability(Ab::ARCANE_CURSE)
        .cooldown
        .assert_in(Interval::data("R4 Arcane Curse CD 16s", 15.6.s()..=16.s()));
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::ARCANE_CURSE).assert_true();
    s.observe(edge_foe)
        .has_effect(Ef::ARCANE_CURSE)
        .assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::ARCANE_CURSE)
        .assert_in(Interval::data(
            "R4 Arcane Curse app dmg w/ Kaya (80*1.06*0.7175=61)",
            58..=64,
        ));
    s.hero(sil).backpack(ItemId::KAYA, 0);
    s.advance(6.2.s());
    s.observe(foe).has_effect(Ef::ARCANE_CURSE).assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::ARCANE_CURSE)
        .assert_in(Interval::data(
            "R4 Arcane Curse Kaya backpacked dynamically (61 + 6*29 = ~234)",
            228..=242,
        ));

    // 2. Gleipnir widens radius 350 -> 410 (hits edge_foe at 390u), L15L (+2s dur -> 8s, +1s penalty -> +3s),
    //    extend on Hook cast, BKB dormant slow wake, Basic dispel (Manta) clears!
    s.hero(sil)
        .talent(TalentSlot::of::<2>()) // L15L +2s duration, +1s penalty
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(7.0.s()); // ~2.0s left on 9s BKB
    let mb = s.checkpoint();
    s.hero(sil)
        .cast_on(Ab::ARCANE_CURSE, arena_east(400))
        .until_cast();
    s.advance(300.ms());
    s.observe(edge_foe)
        .has_effect(Ef::ARCANE_CURSE)
        .assert_true();
    // BKB Sven takes Magical app dmg (80*0.292=23) and slow is dormant (325 MS)!
    s.observe_damage_since(mb, bkb_foe)
        .by_ability(Ab::ARCANE_CURSE)
        .assert_in(Interval::data(
            "R4 Arcane Curse app dmg vs BKB (80*0.292=23)",
            24..=24,
        ));
    s.observe(bkb_foe).move_speed.assert_eq(fx(325));
    // Pudge casts Meat Hook -> extends 8s L15L Arcane Curse by +3s to 11s!
    s.hero(foe)
        .cast_on(Ab::MEAT_HOOK, arena_offset(400, 300))
        .until_cast();
    // Wait 2.2s -> BKB expires on bkb_foe -> dormant -25% slow wakes (325*0.75 = 243.75)!
    s.advance(2.2.s());
    s.observe(bkb_foe).move_speed.assert_in(Interval::data(
        "Arcane Curse dormant -25% slow wakes after BKB (325*0.75=243.75)",
        fx(242)..=fx(246),
    ));
    // At +8.5s (> 8s L15L base, < 11s extended by Hook!), edge_foe expired while foe is STILL cursed!
    s.advance(6.2.s());
    s.observe(edge_foe)
        .has_effect(Ef::ARCANE_CURSE)
        .assert_false();
    s.observe(foe).has_effect(Ef::ARCANE_CURSE).assert_true();
    // Basic dispel (Manta) clears Arcane Curse!
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::ARCANE_CURSE).assert_false();
}

// =============================================================================
// Section C: Glaives of Wisdom (W)
// =============================================================================

#[test]
fn glaives_of_wisdom_int_steal_l25r_bkb_victim_debuff_undispellable_and_shard_bounce() {
    // R4 Glaives: 80% (+30% L25R = 110%) INT as Magical bonus, steals +5 INT (+2 Shard = +7) BEFORE
    // computing bonus dmg, undispellable by Manta, victim BKB suppresses victim's INT-loss debuff
    // (303 -> 387 -> 303), Shard bounces 450u and skips Ethereal targets!
    let (mut s, [sil, foe, bounce_foe, eth_foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(25)
            .skills(&[(Ab::GLAIVES_OF_WISDOM, 4)])
            .shard(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::MANTA)
            .item("item_black_king_bar")
            .item(ItemId::HEART), // 28.25% MR (0.7175), 387 max_mana
        Seat::dire(HeroId::SVEN)
            .east(650) // 250u from foe (< 450 Shard bounce)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(-350)
            .item("item_ghost")
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(sil).talent(TalentSlot::of::<7>()); // L25R +30% Glaives INT dmg -> 110%!
    s.advance(100.ms());

    // L25 Silencer clean INT = 94 (max_mana = 1203).
    s.observe(sil).max_mana.assert_eq(1203);

    // 1. Cast R4+Shard+L25R Glaives on foe -> steals +7 INT (101 INT) + bounces to bounce_foe (+7 -> 108 INT, 1371 max_mana)!
    let m1 = s.checkpoint();
    s.hero(sil).cast_on(Ab::GLAIVES_OF_WISDOM, foe).until_cast();
    s.hero(sil).hold();
    s.advance(900.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::GLAIVES_OF_WISDOM)
        .assert_in(Interval::data(
            "L25R R4+Shard Glaives 110% INT Magical dmg (101*1.10*0.7175=80)",
            76..=85,
        ));
    s.observe_damage_since(m1, bounce_foe)
        .assert_in(Interval::data(
            "Shard bounce on Sven: dotaoss attack + Glaives (180) / live 177..193 (glaives_shard_bounce_deals_its_damage_as_one_glaives_instance)",
            170..=205,
        ));
    s.observe(sil).max_mana.assert_eq(1371);

    // 2. Basic dispel (Manta) does NOT remove Glaives temporary INT steal!
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(sil).max_mana.assert_eq(1371);

    // 3. Victim BKB suppresses victim's INT-loss debuff (303 -> 387), then restores on BKB expiry (303)!
    s.observe(foe).max_mana.assert_eq(303);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(200.ms());
    s.observe(foe).max_mana.assert_eq(387);
    s.advance(9.1.s());
    s.observe(foe).max_mana.assert_eq(303);

    // 4. Ghost Scepter Ethereal target cannot be struck by Glaives bounce!
    s.hero(eth_foe).use_item("item_ghost").until_cast();
    s.hero(bounce_foe)
        .at(arena_east(-250))
        .refresh_hero(true, true);
    s.advance(100.ms());
    let me = s.checkpoint();
    s.hero(sil)
        .cast_on(Ab::GLAIVES_OF_WISDOM, bounce_foe)
        .until_cast();
    s.hero(sil).hold();
    s.advance(800.ms());
    s.observe_damage_since(me, eth_foe).assert_eq(0);
}

#[test]
fn glaives_shard_bounce_deals_its_damage_as_one_glaives_instance() {
    let (mut s, [sil, foe, bounce_foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(25)
            .skills(&[(Ab::GLAIVES_OF_WISDOM, 4)])
            .shard(),
        Seat::dire(HeroId::PUDGE).east(400).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(650) // 250u from foe (< 450 Shard bounce)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(sil).talent(TalentSlot::of::<7>()); // L25R +30% Glaives INT dmg -> 110%
    s.advance(200.ms());

    let m = s.checkpoint();
    s.hero(sil).cast_on(Ab::GLAIVES_OF_WISDOM, foe).until_cast();
    s.hero(sil).hold();
    s.advance(900.ms());
    // Control: the primary glaive's bonus is its own Glaives instance in both engines.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::GLAIVES_OF_WISDOM)
        .assert_in(Interval::data(
            "L25R R4+Shard Glaives 110% INT Magical dmg (101*1.10*0.7175=80)",
            76..=85,
        ));
    s.observe_damage_since(m, bounce_foe)
        .by_ability(Ab::GLAIVES_OF_WISDOM)
        .assert_in(Interval::data(
            "the whole bounce (attack + 110% INT at 101..108 INT) is Glaives damage: live 177..193",
            170..=205,
        ));
}

#[test]
fn glaives_int_steal_buff_on_silencer_is_not_suppressed_by_victim_bkb() {
    // Live Dota 7.42a (`build 7029`): When a Glaives victim activates BKB, ONLY the victim's
    // INT-loss debuff is suppressed (303 -> 387); Silencer KEEPS his stolen INT buff (1287 -> 1287)!
    let (mut s, [sil, foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(25)
            .skills(&[(Ab::GLAIVES_OF_WISDOM, 4)])
            .shard(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::MANTA)
            .item("item_black_king_bar")
            .item(ItemId::HEART), // 387 max_mana
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(sil).max_mana.assert_eq(1203);
    s.observe(foe).max_mana.assert_eq(387);

    // Steal +7 INT -> Silencer 1287, foe 303 in both engines!
    s.hero(sil).cast_on(Ab::GLAIVES_OF_WISDOM, foe).until_cast();
    s.hero(sil).hold();
    s.advance(600.ms());
    s.observe(sil).max_mana.assert_eq(1287);
    s.observe(foe).max_mana.assert_eq(303);

    // Victim activates BKB: control proves victim's debuff IS suppressed (303 -> 387) in both engines,
    // while Silencer's own INT buff MUST stay 1287 (live)!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(200.ms());
    s.observe(foe).max_mana.assert_eq(387);
    s.observe(sil).max_mana.assert_eq(1287);
}

// =============================================================================
// Section D: Last Word (E)
// =============================================================================

#[test]
fn last_word_cast_vs_item_expiry_linkens_lotus_dispel_bkb_and_l20l_gleipnir() {
    // R4 Last Word: CD 10s, 240 + 2.5*INT_diff Magical dmg (amplified by Suffer in Silence since
    // silence applies before dmg resolves!), 4s debuff -> 6s silence on spell cast or expiry;
    // items (Dagon) do NOT trigger; Linken's blocks & Lotus reflects; Basic dispel clears before
    // trigger (0 dmg); BKB takes mitigated dmg + dormant silence wakes after BKB; L20L 250 AoE
    // widened to 310 by Gleipnir!
    let (mut s, [sil, foe, foe_aoe, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(20)
            .skills(&[(Ab::LAST_WORD, 4)]),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(6)
            .skills(&[(Ab::MEAT_HOOK, 1)])
            .item(ItemId::DAGON)
            .item(ItemId::MANTA)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb")
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(640) // 290u east of foe: > 250+24 bare L20L AoE, < 310+24 Gleipnir!
            .item(ItemId::HEART), // 18 INT, 27.25% MR
        Seat::dire(HeroId::SVEN)
            .offset(350, 150) // 150u from foe
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's blocks primary Last Word, Lotus reflects onto Silencer!
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(sil).cast_on(Ab::LAST_WORD, foe).until_cast();
    s.observe(sil)
        .ability(Ab::LAST_WORD)
        .cooldown
        .assert_in(Interval::data("R4 Last Word CD 10s", 9.6.s()..=10.s()));
    s.advance(150.ms());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD - 0.1s (live 13.9) / 0.17s (dotaoss 13.83, blocks 2 ticks earlier)",
            13.8.s()..=13.9.s(),
        ));
    s.observe(foe).has_effect(Ef::LAST_WORD).assert_false();
    s.observe(sil).has_effect(Ef::LAST_WORD).assert_true();
    s.advance(10.3.s()); // wait out 4s reflected Last Word + 6s silence!

    // 2. Item cast (Dagon) does NOT trigger Last Word; spell cast (Meat Hook) DOES trigger immediately!
    s.hero(sil).refresh_hero(true, true);
    s.hero(foe)
        .backpack(ItemId::LINKENS_SPHERE, 0)
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_cast = s.checkpoint();
    s.hero(sil).cast_on(Ab::LAST_WORD, foe).until_cast();
    s.advance(200.ms());
    s.hero(foe).use_item_on(ItemId::DAGON, sil).until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::LAST_WORD).assert_true();
    s.observe(foe).silenced.assert_false();
    s.hero(foe)
        .cast_on(Ab::MEAT_HOOK, arena_offset(350, 300))
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::LAST_WORD).assert_false();
    s.observe(foe).silenced.assert_true();
    s.observe_damage_since(m_cast, foe)
        .by_ability(Ab::LAST_WORD)
        .assert_in(Interval::data(
            "Last Word on the Hook cast: 240 + 2.5 * (80.1 - 41 INT) = 337.75, * 1.15 * 0.69875",
            272..=272,
        ));

    // 3. Basic dispel (Manta) removes Last Word BEFORE expiry -> 0 dmg, NOT silenced!
    s.advance(6.2.s()); // wait out 6s silence
    s.hero(sil).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_disp = s.checkpoint();
    s.hero(sil).cast_on(Ab::LAST_WORD, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::LAST_WORD).assert_true();
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(4.2.s());
    s.observe(foe).silenced.assert_false();
    s.observe_damage_since(m_disp, foe)
        .by_ability(Ab::LAST_WORD)
        .assert_eq(0);

    // 4. L20L (250 AoE) + Gleipnir (310 AoE hits foe_aoe at 290u) + BKB on foe_bkb + Suffer in Silence!
    s.hero(sil)
        .talent(TalentSlot::of::<0>()) // L10L +7% Brain Drain -> 22% Suffer in Silence!
        .talent(TalentSlot::of::<4>()) // L20L 250 AoE Last Word
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.advance(3.5.s()); // ~5.5s left on 9s BKB (expires 1.5s after 4s Last Word triggers!)
    let m_aoe = s.checkpoint();
    s.hero(sil)
        .cast_on(Ab::LAST_WORD, arena_east(350))
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_aoe).has_effect(Ef::LAST_WORD).assert_true();
    s.observe(foe_bkb).has_effect(Ef::LAST_WORD).assert_true();
    s.advance(4.1.s()); // expires!
    s.observe(foe_aoe).silenced.assert_true();
    s.observe(foe_bkb).silenced.assert_false(); // dormant during BKB!
    s.observe_damage_since(m_aoe, foe_aoe)
        .by_ability(Ab::LAST_WORD)
        .assert_in(Interval::data(
            "L20L+Gleipnir Last Word expiry w/ Suffer in Silence +22% (445*1.22*0.7275=395)",
            385..=406,
        ));
    s.observe_damage_since(m_aoe, foe_bkb)
        .by_ability(Ab::LAST_WORD)
        .assert_in(Interval::data(
            "Last Word expiry vs BKB (450*0.292=132)",
            125..=140,
        ));
    s.advance(2.0.s()); // BKB expires -> dormant Last Word silence wakes!
    s.observe(foe_bkb).silenced.assert_true();
}

// =============================================================================
// Section E: Global Silence (R)
// =============================================================================

#[test]
fn global_silence_bkb_cyclone_phase_shift_dispel_l15r_l25l_and_scepter_overlap() {
    // R3 Global Silence: CD 120s (-15s L15R = 105s), duration 6s (+2s L25L = 8s),
    // pierces BKB, hits Cyclone (invulnerable), skips Puck Phase Shift (out of world),
    // Basic dispel (Manta) clears, Scepter applies Arcane Curse globally & overlapping with direct
    // Arcane Curse ticks ONCE (1x DPS, NOT 2x)!
    let (mut s, [sil, foe_cyc, foe_bkb, foe_puck]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(25)
            .skills(&[(Ab::ARCANE_CURSE, 4), (Ab::GLOBAL_SILENCE, 3)])
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::CYCLONE)
            .item(ItemId::MANTA)
            .item(ItemId::HEART), // 28.25% MR (0.7175)
        Seat::dire(HeroId::SVEN)
            .east(-350)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUCK)
            .offset(400, 150)
            .level(7)
            .skills(&[(Ab::PHASE_SHIFT, 4)])
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(sil)
        .talent(TalentSlot::of::<3>()) // L15R -15s Global Silence CD -> 105s
        .talent(TalentSlot::of::<6>()); // L25L +2s Global Silence dur -> 8s
    s.advance(100.ms());

    s.hero(sil)
        .cast_on(Ab::ARCANE_CURSE, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    s.hero(foe_cyc)
        .use_item_on(ItemId::CYCLONE, foe_cyc)
        .until_cast();
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.hero(foe_puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(100.ms());
    s.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
    s.observe(sil)
        .ability(Ab::GLOBAL_SILENCE)
        .cooldown
        .assert_in(Interval::data(
            "L15R Global Silence CD 105s",
            104.6.s()..=105.s(),
        ));

    // Pierces BKB on foe_bkb immediately!
    s.observe(foe_bkb).silenced.assert_true();

    // Wait 2.6s for Cyclone (2.5s) to finish: Cyclone foe WAS silenced, Phase Shift Puck was SKIPPED!
    s.advance(2.6.s());
    s.observe(foe_cyc).silenced.assert_true();
    s.observe(foe_puck).silenced.assert_false();

    // Overlapping Scepter + direct Arcane Curse ticks ONCE (2 beats * 40 * 1.175 * 0.7175 = 67..68, NOT 136)!
    let m_ov = s.checkpoint();
    s.advance(2.1.s());
    s.observe_damage_since(m_ov, foe_cyc)
        .by_ability(Ab::ARCANE_CURSE)
        .assert_in(Interval::data(
            "Overlapping direct + Scepter Arcane Curse ticks 1x (~67..68, not 136)",
            68..=68,
        ));

    // At +6.8s (> 6s base, < 8s L25L!), Global Silence is STILL active on foe_cyc!
    s.advance(2.1.s());
    s.observe(foe_cyc).silenced.assert_true();
    // Basic dispel (Manta) removes Global Silence!
    s.hero(foe_cyc).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe_cyc).silenced.assert_false();
    let _ = Duration::ZERO;
}

#[test]
fn scepter_global_silence_with_unlearned_arcane_curse_deals_zero_damage() {
    // Live Dota 7.42a (`build 7029`): Casting Scepter Global Silence when Arcane Curse is level 0
    // deals ZERO (0) Arcane Curse damage over the full 6s duration.
    let (mut s, [sil, foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(18)
            .skills(&[(Ab::GLOBAL_SILENCE, 3)])
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(400).item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Arcane Curse is level 0 -> Scepter Global Silence silences foe (control) but deals 0 Curse dmg!
    s.observe(sil).ability(Ab::ARCANE_CURSE).level.assert_eq(0);
    let m0 = s.checkpoint();
    s.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
    s.advance(300.ms());
    s.observe(foe).silenced.assert_true();
    s.advance(6.0.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::ARCANE_CURSE)
        .assert_eq(0);

    // Positive control: once Arcane Curse R1 IS learned, Scepter Global Silence DOES deal Curse damage!
    s.hero(sil)
        .learn(Ab::ARCANE_CURSE, 1)
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::ARCANE_CURSE)
        .assert_in(Interval::data(
            "R1 Arcane Curse ticks over 2.5s of Global Silence (45 in both engines)",
            45..=45,
        ));
}

#[test]
fn arcane_curse_cast_again_on_its_victim_runs_beside_the_first() {
    let (mut s, [sil, foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(12)
            .learn(Ab::ARCANE_CURSE, 4)
            .item("item_refresher"),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    let first = s.checkpoint();
    s.hero(sil)
        .cast_on(Ab::ARCANE_CURSE, arena_east(400))
        .until_cast();
    s.advance(2.5.s());
    // Control: 80 + 2 * 40 Magical on L1 Pudge (27% MR), 58.4 + 2 * 29.2, each in whole HP.
    s.observe_damage_since(first, foe)
        .by_ability(Ab::ARCANE_CURSE)
        .assert_in(Interval::data(
            "80 and two beats of 40 in whole HP",
            119..=119,
        ));
    s.hero(sil)
        .use_item("item_refresher")
        .until_cast()
        .cast_on(Ab::ARCANE_CURSE, arena_east(400))
        .until_cast();
    let second = s.checkpoint();
    s.advance(2.3.s());
    s.observe_damage_since(second, foe)
        .by_ability(Ab::ARCANE_CURSE)
        .assert_in(Interval::data(
            "five beats of 40, 30 whole HP each",
            150..=150,
        ));
}

#[test]
fn glaives_of_wisdom_keeps_fractional_int_before_damage_pct() {
    // L2 Silencer has 27.9 INT (+2 INT stolen on first Glaive hit -> 29.9 INT).
    // R1 Glaives (20% INT) on 0%-MR target or L20 Silencer + R4 (60% INT) on Lion:
    // L11 Silencer has 25 + 10*2.9 = 54.0; L12 has 56.9 INT; R4 (60% INT) + L25R (+30% = 90%):
    // L12 with 56.9 INT + 5 stolen = 61.9 INT -> 61.9 * 0.60 = 37.14 raw vs trunc 61 * 60 / 100 = 36 raw.
    // On a 0%-MR melee creep (no INT steal): L12 has 56.9 INT -> 56.9 * 0.60 = 34.14 vs trunc 56 * 60 / 100 = 33!
    let (mut s, [sil, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(12)
            .learn(Ab::GLAIVES_OF_WISDOM, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(1200).held().no_auto_attack(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(sil, dotaoss_proto::Team::Dire, arena_east(350));
    s.unit(creep).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(sil)
        .cast_on(Ab::GLAIVES_OF_WISDOM, creep)
        .until_hit_on(creep);
    s.hero(sil).stop();
    s.advance(100.ms());
    // Control: creep took attack damage too.
    s.observe_damage_since(m, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Control: Silencer attack damage on creep",
            60..=100,
        ));
    // 56.9 * 0.80 = 45.52 (live: 46) vs dotaoss trunc(56.9) * 80 / 100 = 44.
    s.observe_damage_since(m, creep)
        .by_ability(Ab::GLAIVES_OF_WISDOM)
        .assert_eq(46);
}

#[test]
fn glaives_of_wisdom_steals_int_from_an_already_debuff_immune_enemy() {
    // Live Dota 7029: hitting an already-BKB'd enemy hero with Glaives still grants Silencer the
    // +5 INT buff (90.3 -> 95.3), keeps the BKB'd enemy's INT unchanged, and deals 40%-MR magic bonus.
    let (mut s, [sil, foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(12)
            .learn(Ab::GLAIVES_OF_WISDOM, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(foe).debuff_immune.assert_true();

    let m = s.checkpoint();
    s.hero(sil)
        .cast_on(Ab::GLAIVES_OF_WISDOM, foe)
        .until_hit_on(foe);
    s.hero(sil).stop();
    s.advance(150.ms());
    s.observe(sil)
        .has_effect(Ef::GLAIVES_INT_BUFF)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::GLAIVES_INT_DEBUFF)
        .assert_true();
    // 61.9 INT * 0.80 = 49.52 * 0.73 * 0.40 = 14.5 -> 15.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::GLAIVES_OF_WISDOM)
        .assert_in(Interval::data(
            "Glaives magic bonus through BKB 60% MR",
            14..=16,
        ));
}

#[test]
fn last_word_triggers_when_a_channeled_spell_is_cancelled_early() {
    // Channeled spell (Lion Mana Drain): Last Word waits while the channel runs (control: still
    // unsilenced 0.5s in), then triggers immediately when the channel is stopped early.
    let (mut s, [sil, chan]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(12)
            .learn(Ab::LAST_WORD, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(6)
            .learn(Ab::MANA_DRAIN, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Control: Lion starts channeling Mana Drain under Last Word -> still not silenced 0.5s in.
    s.hero(sil).cast_on(Ab::LAST_WORD, chan).until_cast();
    s.advance(200.ms());
    s.hero(chan).cast_on(Ab::MANA_DRAIN, sil).until_cast();
    s.advance(500.ms());
    s.observe(chan).silenced.assert_false();
    // Stopping the channel early triggers Last Word silence immediately.
    s.hero(chan).stop();
    s.advance(200.ms());
    s.observe(chan).silenced.assert_true();
}

#[test]
fn last_word_does_not_trigger_when_disruption_cancels_a_channel() {
    // Banishing/displacing a channeling victim with Shadow Demon Disruption cancels the channel
    // via forced displacement, not a player Stop/Hold order, so Last Word must stay unpopped
    // instead of prematurely silencing the victim.
    let (mut s, [sil, lion, demon]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(12)
            .learn(Ab::LAST_WORD, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(6)
            .learn(Ab::MANA_DRAIN, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SHADOW_DEMON)
            .offset(350, 300)
            .level(12)
            .learn(Ab::DISRUPTION, 4)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(sil).cast_on(Ab::LAST_WORD, lion).until_cast();
    s.advance(200.ms());
    s.hero(lion).cast_on(Ab::MANA_DRAIN, sil).until_cast();
    s.advance(300.ms());
    s.hero(demon).cast_on(Ab::DISRUPTION, lion).until_cast();
    s.advance(100.ms());

    s.observe(lion).has_effect(Ef::LAST_WORD).assert_true();
    s.observe(lion).silenced.assert_false();
}

#[test]
fn last_word_expiry_against_ready_aeon_disk() {
    // Ready Aeon Disk (after 6.5s initial CD): Last Word expiry drops target below 70% HP,
    // triggering Aeon Disk's strong dispel which clears Last Word's silence.
    let (mut s, [sil, aeon]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(12)
            .learn(Ab::LAST_WORD, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .level(1)
            .item("item_aeon_disk")
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(6.5.s());
    s.set_hp(aeon, 1300);
    s.hero(sil).cast_on(Ab::LAST_WORD, aeon).until_cast();
    s.advance(4.2.s());
    s.observe(aeon).has_effect(Ef::AEON_DISK_BUFF).assert_true();
    s.observe(aeon).silenced.assert_false();
}

#[test]
fn silencer_l10r_attack_speed_and_l20r_int_steal_duration() {
    // L10R (`special_bonus_attack_speed_25`): +25 attack speed.
    // L20R (`special_bonus_unique_silencer_5`): +40s Glaives INT steal duration (40s -> 80s at R4).
    let (mut s, [sil_ctrl, sil_tal, foe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(20)
            .learn(Ab::GLAIVES_OF_WISDOM, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SILENCER)
            .at(arena_offset(0, 220))
            .level(20)
            .learn(Ab::GLAIVES_OF_WISDOM, 4)
            .talent(TalentSlot::of::<1>()) // L10R +25 AS
            .talent(TalentSlot::of::<5>()) // L20R +40s INT steal duration
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Both hit foe once with R4 Glaives.
    s.hero(sil_ctrl)
        .cast_on(Ab::GLAIVES_OF_WISDOM, foe)
        .until_hit_on(foe);
    s.hero(sil_ctrl).stop();
    s.hero(sil_tal)
        .cast_on(Ab::GLAIVES_OF_WISDOM, foe)
        .until_hit_on(foe);
    s.hero(sil_tal).stop();
    s.advance(150.ms());
    s.observe(sil_ctrl)
        .has_effect(Ef::GLAIVES_INT_BUFF)
        .assert_true();
    s.observe(sil_tal)
        .has_effect(Ef::GLAIVES_INT_BUFF)
        .assert_true();

    // At +42s: control's 40s INT steal has expired; L20R's 80s INT steal is still active!
    s.advance(42.s());
    s.observe(sil_ctrl)
        .has_effect(Ef::GLAIVES_INT_BUFF)
        .assert_false();
    s.observe(sil_tal)
        .has_effect(Ef::GLAIVES_INT_BUFF)
        .assert_true();
}

/// The intelligence a Glaive of rank two steals goes back after 16.8 of its 20 seconds from a hero
/// with Sange and Yasha, to both of them at once.
#[test]
#[ignore = "pv3 RED: stolen intelligence goes back sooner from a resistant victim (live 16.8 s of 20 for both; dotaoss 20)"]
fn glaives_of_wisdom_give_back_intelligence_sooner_under_status_resistance() {
    let hero = Seat::rad(HeroId::SILENCER)
        .level(20)
        .learn(Ab::GLAIVES_OF_WISDOM, 2);
    let (mut s, [silencer, foe]) = against_lion(hero, &["item_sange_and_yasha"]);
    s.hero(silencer)
        .cast_on(Ab::GLAIVES_OF_WISDOM, foe)
        .until_hit_on(foe);
    s.hero(silencer).stop();
    s.advance(100.ms());
    s.observe(foe).max_mana.assert_eq(1095 - 3 * 12);
    s.observe(silencer).max_mana.assert_eq(1035 + 3 * 12);
    s.advance(18.s());
    s.observe(foe).max_mana.assert_eq(1095);
    s.observe(silencer).max_mana.assert_eq(1035);
}

/// A Glaive of rank four takes five intelligence, and so gives Silencer 60 mana, from a Spirit
/// Bear too.
#[test]
#[ignore = "pv3 RED: Glaives of Wisdom steal from a Spirit Bear (live 5 intelligence; dotaoss 0)"]
fn glaives_of_wisdom_steal_intelligence_from_a_spirit_bear() {
    let silencer = Seat::rad(HeroId::SILENCER)
        .level(20)
        .learn(Ab::GLAIVES_OF_WISDOM, 4);
    let (mut s, silencer, bear) = against_bear(silencer);
    s.observe(silencer).max_mana.assert_eq(1035);
    s.hero(silencer)
        .cast_on(Ab::GLAIVES_OF_WISDOM, bear)
        .until_hit_on(bear);
    s.hero(silencer).stop();
    s.advance(200.ms());
    s.observe(silencer).max_mana.assert_eq(1035 + 5 * 12);
}
