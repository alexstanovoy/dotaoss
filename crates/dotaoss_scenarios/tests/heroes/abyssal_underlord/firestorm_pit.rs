//! Q — Firestorm (`abyssal_underlord_firestorm`) and W — Pit of Malice (`abyssal_underlord_pit_of_malice`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, EventKind, HeroId, Inflictor, ItemId, TalentSlot, Team,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::{DIRE_FOUNTAIN, fx};

// =============================================================================
// Section B: Q — Firestorm (`abyssal_underlord_firestorm`)
// =============================================================================

#[test]
fn firestorm_rank_sweep_mana_cd_wave_and_burn_timeline() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana: 110 / 125 / 140 / 155, CD: 16 / 15 / 14 / 13s, cast_point = 0.5s, 6 waves every 1.0s.
    // wave_damage: 30 / 55 / 80 / 105 Magical; burn_damage: 1.5 / 2.0 / 2.5 / 3.0% max HP every 1.0s for 2.0s.
    // Live Dota 7029 ticks burn immediately at t=0 on wave 1 impact (and on every subsequent second for 8 ticks total):
    // On L1 Sven (680 HP, 27% MR):
    // R1: +0.2s = 30 (21.9 + 7.4), +1.3s = 60, total = 196
    // R2: +0.2s = 51 (40.2 + 9.9), +1.3s = 102, total = 326
    // R3: +0.2s = 72 (58.4 + 12.4), +1.3s = 144, total = 458
    // R4: +0.2s = 92 (76.7 + 14.9), +1.3s = 184, total = 582
    let (mut s, [ul, sven]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(7)
            .item("item_shivas_guard"),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(sven).max_hp.assert_eq(680);

    for (mana_cost, cd_s, t0_lo, t0_hi, mid_lo, mid_hi, tot_lo, tot_hi) in [
        (110, 16u64, 29, 31, 58, 62, 192, 200),
        (125, 15, 49, 52, 99, 104, 322, 330),
        (140, 14, 70, 73, 141, 147, 453, 463),
        (155, 13, 90, 93, 181, 187, 577, 587),
    ] {
        s.hero(ul).learn(Ab::FIRESTORM, 1).refresh_hero(true, true);
        s.hero(sven).refresh_hero(true, true);
        s.hero(ul).set_vitals(None, Some(300));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(ul)
            .cast_on(Ab::FIRESTORM, arena_east(250))
            .until_cast();

        // Control: mana cost, CD, and burn debuff presence!
        s.observe(ul).mana.assert_in(Interval::data(
            "Firestorm mana cost + regen over 0.5s cast point",
            (300 - mana_cost)..=(300 - mana_cost + 5),
        ));
        s.observe(ul)
            .ability(Ab::FIRESTORM)
            .cooldown
            .assert_in(Interval::data(
                "Firestorm CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Timeline read 1 (+0.2s): wave 1 + t=0 burn tick!
        s.advance(0.2.s());
        s.observe(sven).has_effect(Ef::FIRESTORM_BURN).assert_true();
        s.observe_damage_since(m, sven)
            .by_ability(Ab::FIRESTORM)
            .assert_in(Interval::data(
                "Firestorm wave 1 + t=0 burn tick",
                t0_lo..=t0_hi,
            ));

        // Timeline read 2 (+1.3s): 2 waves + 2 burn ticks!
        s.advance(1.1.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::FIRESTORM)
            .assert_in(Interval::data(
                "Firestorm 2 waves + 2 burn ticks",
                mid_lo..=mid_hi,
            ));

        // Full storm (6 waves + 8 burn ticks); keep Sven alive mid-storm!
        s.advance(2.5.s());
        s.hero(sven).set_vitals(Some(680), None);
        s.advance(4.2.s());
        s.observe(sven)
            .has_effect(Ef::FIRESTORM_BURN)
            .assert_false();
        s.observe_damage_since(m, sven)
            .by_ability(Ab::FIRESTORM)
            .assert_in(Interval::data(
                "Firestorm full 6 waves + 8 burn ticks",
                tot_lo..=tot_hi,
            ));
    }
}

#[test]
fn firestorm_talents_kaya_aoe_gleipnir_and_cast_cancel() {
    // 1. Cast cancel during 0.5s windup spends no CD/damage.
    // 2. Bare AoE boundary 425 (+24 = 449): hits inside_foe (420u), misses outside_foe (475u, offset Y for spacing!).
    // 3. L15L (-5s CD: 13 -> 8s), L20R (+0.6% burn: 3.0 -> 3.6%), Kaya (+10% amp), Gleipnir (+60 AoE -> 485 + 24 = 509).
    let (mut s, [ul, inside_foe, outside_foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(20)
            .skills(&[(Ab::FIRESTORM, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(420) // inside 425 + 24 = 449
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(475, 120) // dist = 490u: outside 449 bare, inside 509 with Gleipnir!
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Cast cancel during 0.5s windup: stop at 0.2s -> no cooldown, no damage!
    let m_cancel = s.checkpoint();
    s.hero(ul).cast_on(Ab::FIRESTORM, ARENA_WEST);
    s.advance(0.2.s());
    s.hero(ul).stop();
    s.advance(0.6.s());
    s.observe(ul)
        .ability(Ab::FIRESTORM)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe_damage_since(m_cancel, inside_foe).assert_eq(0);

    // Bare AoE boundary at ARENA_WEST: hits inside_foe (420u), misses outside_foe (490u)!
    let m_bare = s.checkpoint();
    s.hero(ul).cast_on(Ab::FIRESTORM, ARENA_WEST).until_cast();
    s.advance(0.2.s());
    s.observe(inside_foe)
        .has_effect(Ef::FIRESTORM_BURN)
        .assert_true();
    s.observe(outside_foe)
        .has_effect(Ef::FIRESTORM_BURN)
        .assert_false();
    s.observe_damage_since(m_bare, outside_foe).assert_eq(0);

    // Wait out storm, add L15L (-5s CD -> 8s), L20R (+0.6% burn -> 3.6%), Kaya (+10% amp), Gleipnir (+60 AoE):
    s.advance(7.5.s());
    s.hero(ul)
        .talent(TalentSlot::of::<2>()) // L15L -5s CD
        .talent(TalentSlot::of::<5>()) // L20R +0.6% burn
        .item(ItemId::KAYA)
        .item("item_gungir")
        .refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(ul).cast_on(Ab::FIRESTORM, ARENA_WEST).until_cast();
    // L15L CD: 13 - 5 = 8.0s!
    s.observe(ul)
        .ability(Ab::FIRESTORM)
        .cooldown
        .assert_in(Interval::data("L15L Firestorm CD = 8s", 7.5.s()..=8.0.s()));
    s.advance(0.2.s());
    // Gleipnir widens radius 425 -> 485 (+24 = 509): now hits outside_foe at 490u!
    s.observe(outside_foe)
        .has_effect(Ef::FIRESTORM_BURN)
        .assert_true();
    // Measure 1 full wave + 1 burn cycle from +0.2s to +1.3s (decouples from t=0 burn bug):
    // Wave (105 * 1.08 * 0.73 = 82.8) + L20R burn (1480 * 3.6% * 1.08 * 0.73 = 42.0) = 124.8 -> 123..126!
    let m_cycle = s.checkpoint();
    s.advance(1.1.s());
    s.observe_damage_since(m_cycle, inside_foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "1 wave + 1 L20R burn with Kaya (+8% amp) on 1480 HP Sven = 124.8",
            122..=127,
        ));
    s.observe_damage_since(m_cycle, outside_foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "1 wave + 1 L20R burn with Kaya (+8% amp) on 1500 HP Pudge = 125.4",
            122..=128,
        ));
}

#[test]
fn firestorm_shard_waves_burn_clock_ally_follow_and_enemy_target_rejected() {
    // Shard (`abyssal_underlord_firestorm`):
    // +3 waves (9 total), -25% wave_interval (0.75s), burn_interval/duration reduced by 25% (0.75s / 1.5s),
    // `can_target_units = 1`: targets allied hero and follows them; enemy hero unit-target is rejected (0 dmg)!
    let (mut s, [ul, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(7)
            .skills(&[(Ab::FIRESTORM, 4)])
            .shard(),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::PUDGE).east(800).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Enemy hero unit-target does NOT cast on enemy (Pudge at 800u is also outside 675u; test at 350u first)!
    s.hero(foe).at(arena_east(350));
    s.advance(100.ms());
    let m_en = s.checkpoint();
    s.hero(ul).try_cast_on(Ab::FIRESTORM, foe).allow_rejected();
    s.advance(0.7.s());
    s.observe_damage_since(m_en, foe).assert_eq(0);
    s.observe(ul)
        .ability(Ab::FIRESTORM)
        .cooldown
        .assert_eq(Duration::ZERO);

    // Move Pudge to east(800), cast Shard Firestorm directly on allied Sven at east(200)!
    s.hero(foe).at(arena_east(800));
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(ul).cast_on(Ab::FIRESTORM, ally).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m, foe).assert_eq(0);

    // Move ally Sven to east(700) near Pudge (east(800)) -> waves at t=0.75s and t=1.5s follow Sven & hit Pudge!
    s.hero(ally).at(arena_east(700));
    s.advance(1.6.s());
    s.observe(foe).has_effect(Ef::FIRESTORM_BURN).assert_true();
    // 2 waves (2 * 105 * 0.73 = 153) + 2 Shard burns (t=0 on landing and +0.75s: 2 * 3% * 1500 * 0.73 = 66, total ~220).
    s.observe_damage_since(m, foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "Shard Firestorm followed ally onto Pudge: 2 waves + 2 burns (~220)",
            217..=222,
        ));

    // Move ally away to clear arena spot east(-300) (1100u from Pudge) -> check burn duration = 1.5s!
    s.hero(ally).at(arena_east(-300));
    s.advance(0.9.s());
    s.observe(foe).has_effect(Ef::FIRESTORM_BURN).assert_true();
    s.advance(0.9.s());
    s.observe(foe).has_effect(Ef::FIRESTORM_BURN).assert_false();
}

#[test]
fn firestorm_shard_targets_and_follows_allied_creep() {
    // Control: Shard Firestorm cast on allied hero Lion follows Lion and hits Sven. Live Dota 7029:
    // Shard Firestorm ALSO targets & follows allied melee creep (2 waves+burns = 220 dmg on Sven).
    let (mut s, [ul, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(7)
            .skills(&[(Ab::FIRESTORM, 4)])
            .shard(),
        Seat::rad(HeroId::LION).east(200),
        Seat::dire(HeroId::SVEN).east(1100).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(ul, Team::Radiant, arena_offset(120, 120));
    s.advance(100.ms());

    // Control: Shard Firestorm follows allied hero Lion onto foe at east(1100) (move ally after 0.1s)!
    let m0 = s.checkpoint();
    s.hero(ul).cast_on(Ab::FIRESTORM, ally).until_cast();
    s.advance(0.1.s());
    s.hero(ally).at(arena_east(980));
    s.advance(1.6.s());
    // 2 waves at t=0.75s & t=1.5s (153) + Shard burns on 1480 HP Sven, the first on landing (2 burns).
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "Control: Shard Firestorm follows allied hero: 2 waves + 2 burns (live 220)",
            217..=220,
        ));

    // Wait out first storm, then cast Shard Firestorm on allied melee creep and move creep to east(980)!
    s.hero(ally).at(arena_east(-300));
    s.advance(6.5.s());
    s.hero(ul).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(ul)
        .try_cast_on(Ab::FIRESTORM, creep)
        .allow_rejected();
    s.advance(0.6.s());
    s.unit(creep).at(arena_east(980));
    s.advance(1.6.s());
    // The storm followed the creep onto Sven.
    s.observe(foe).has_effect(Ef::FIRESTORM_BURN).assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "Shard Firestorm follows allied creep: 2 waves + burns as on the hero (live 220)",
            217..=220,
        ));
}

#[test]
fn firestorm_shard_followed_ally_death_continues_remaining_waves() {
    // Control: Shard Firestorm cast on allied Lion lands wave 1 on nearby Sven. Live Dota 7029:
    // killing Lion mid-storm leaves remaining waves falling at Lion's death spot (330 dmg in 2.5s).
    let (mut s, [ul, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(7)
            .skills(&[(Ab::FIRESTORM, 4)])
            .shard(),
        Seat::rad(HeroId::LION).east(200),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(ul).cast_on(Ab::FIRESTORM, ally).until_cast();
    s.advance(0.2.s());
    s.observe(foe).has_effect(Ef::FIRESTORM_BURN).assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "Control: wave 1 (105 * 0.73 = 77) + Sven's landing burn tick (33)",
            108..=110,
        ));

    s.hero(ally).suicide();
    let m2 = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "waves 2..4 (3 * 105 * 0.73 = 230) + burns at 0.75/1.5/2.25s (3 * 3% * 1480 * 0.73 = 97) after Lion died (live 330)",
            324..=336,
        ));
}

#[test]
fn firestorm_bkb_dispel_ethereal_invis_and_death_persist() {
    // All 3 enemy heroes spaced >= 120u apart within 425u of arena_east(260)!
    let (mut s, [ul, bkb_foe, eth_foe, nyx]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(13)
            .skills(&[(Ab::FIRESTORM, 4)])
            .item("item_refresher"),
        Seat::dire(HeroId::SVEN)
            .offset(260, -140)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(260, 0)
            .item("item_ghost")
            .item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .offset(260, 140)
            .level(6)
            .skills(&[(Ab::VENDETTA, 1)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(eth_foe).use_item("item_ghost").until_cast();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(100.ms());
    s.observe(bkb_foe).debuff_immune.assert_true();
    s.observe(eth_foe).ethereal.assert_true();
    s.observe(nyx).invisible.assert_true();

    s.hero(ul)
        .cast_on(Ab::FIRESTORM, arena_east(260))
        .until_cast();
    s.advance(0.2.s());

    // Measure 2 full waves + 2 burns from +0.2s to +2.4s while UL dies right after checkpoint
    // (decoupled from t=0 burn bug; dispel tested cleanly afterwards)!
    // BKB Sven (1680 HP, 27% MR + 60% BKB MR -> *0.292): 2 * (105 + 50.4) * 0.292 = 90.8 -> 90..94!
    // Ethereal Pudge (1600 HP, *0.948): 2 * (105 + 48) * 0.948 = 290 -> 285..296!
    // Invisible Nyx (1600 HP, 27% MR): 2 * (105 + 48) * 0.73 = 223 -> 214..228!
    let m_dead = s.checkpoint();
    s.hero(ul).suicide();
    s.advance(2.2.s());
    s.observe_damage_since(m_dead, bkb_foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "BKB Sven takes 60%-MR-reduced 2 waves + 2 burns",
            88..=96,
        ));
    s.observe_damage_since(m_dead, eth_foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "Ethereal Pudge takes +40% amp 2 waves + 2 burns",
            280..=298,
        ));
    s.observe_damage_since(m_dead, nyx)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "Invisible Nyx takes full 2 waves + 2 burns after UL death",
            214..=228,
        ));

    // Basic dispel clears Firestorm burn on eth_foe!
    s.observe(eth_foe)
        .has_effect(Ef::FIRESTORM_BURN)
        .assert_true();
    s.hero(eth_foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(eth_foe)
        .has_effect(Ef::FIRESTORM_BURN)
        .assert_false();
}

#[test]
fn firestorm_refresher_second_storm_stacks_waves_but_shares_one_burn() {
    // Refresher recast over the same spot: both storms keep dropping waves (one each per second),
    // while the burn stays one modifier on its first clock (refreshed, never doubled).
    let (mut s, [ul, sven]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(13)
            .skills(&[(Ab::FIRESTORM, 4)])
            .item("item_refresher"),
        Seat::dire(HeroId::SVEN).east(250).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(ul)
        .cast_on(Ab::FIRESTORM, arena_east(250))
        .until_cast();
    s.hero(ul).use_item("item_refresher").until_cast();
    // Mana for the recast only (a vitals refill leaves every cooldown as the Refresher left it).
    s.hero(ul).set_vitals(None, Some(600));
    s.hero(ul)
        .cast_on(Ab::FIRESTORM, arena_east(250))
        .until_cast();
    s.observe(ul)
        .ability(Ab::FIRESTORM)
        .cooldown
        .assert_in(Interval::data(
            "Refreshed Firestorm back on its 13s R4 cooldown",
            12.s()..=13.s(),
        ));
    // Second storm's first wave just landed (~0.5s after the first storm's): a 1.0s window holds
    // one wave of each storm and the single burn's tick on the first storm's clock.
    s.advance(100.ms());
    let m = s.checkpoint();
    s.advance(1.0.s());
    s.observe(sven).has_effect(Ef::FIRESTORM_BURN).assert_true();
    s.observe_damage_since(m, sven)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "2 waves (2 * 105 * 0.73 = 153) + 1 burn (3% * 1480 * 0.73 = 32) = 186",
            184..=188,
        ));
}

// =============================================================================
// Section C: W — Pit of Malice (`abyssal_underlord_pit_of_malice`)
// =============================================================================

#[test]
fn pit_of_malice_rank_sweep_mana_cd_damage_root_and_reroot_timeline() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana: 110 / 120 / 130 / 140, CD: 30 / 25 / 20 / 15s, cast_point = 0.25s, radius = 400.
    // pit_duration = 12.0s, pit_interval = 3.6s, pit_damage = 20/30/40/50, ensnare_duration = 1.5/1.6/1.7/1.8s.
    // Wait 16s between ranks (past 12s pit + 3.6s target root cooldown!) so each rank starts fresh.
    let (mut s, [ul, sven]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(7)
            .item("item_shivas_guard"),
        Seat::dire(HeroId::SVEN).east(250).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    for (mana_cost, cd_s, dmg_raw, root_ms) in [
        (110, 30u64, 20, 1500u64),
        (120, 25, 30, 1600),
        (130, 20, 40, 1700),
        (140, 15, 50, 1800),
    ] {
        s.hero(ul)
            .learn(Ab::PIT_OF_MALICE, 1)
            .refresh_hero(true, true);
        s.hero(ul).set_vitals(None, Some(300));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(ul)
            .cast_on(Ab::PIT_OF_MALICE, arena_east(250))
            .until_cast();
        s.observe(ul).mana.assert_in(Interval::data(
            "Pit of Malice mana cost + regen",
            (300 - mana_cost)..=(300 - mana_cost + 4),
        ));
        s.observe(ul)
            .ability(Ab::PIT_OF_MALICE)
            .cooldown
            .assert_in(Interval::data(
                "Pit of Malice CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Immediately rooted + dealt pit_damage * 0.73!
        s.advance(100.ms());
        s.observe(sven).rooted.assert_true();
        s.observe(sven)
            .has_effect(Ef::PIT_OF_MALICE_ROOT)
            .assert_true();
        let dmg_net = (dmg_raw * 73) / 100;
        s.observe_damage_since(m, sven)
            .by_ability(Ab::PIT_OF_MALICE)
            .assert_in(Interval::data(
                "Pit of Malice first root damage",
                (dmg_net - 1)..=(dmg_net + 2),
            ));

        // Still rooted 0.2s before root_ms, unrooted 0.2s after root_ms!
        s.advance(Duration::from_millis(root_ms - 300));
        s.observe(sven).rooted.assert_true();
        s.advance(0.4.s()); // root_ms + 200ms
        s.observe(sven).rooted.assert_false();

        // Re-roots at t = 3.6s (check at t = 3.8s -> rooted again + 2nd damage instance)!
        s.advance(Duration::from_millis(3800 - (root_ms + 200)));
        s.observe(sven).rooted.assert_true();
        s.observe_damage_since(m, sven)
            .by_ability(Ab::PIT_OF_MALICE)
            .assert_in(Interval::data(
                "Pit of Malice 2nd root damage",
                (2 * dmg_net - 2)..=(2 * dmg_net + 3),
            ));

        // Wait until pit + final 10.8s root cooldown (10.8 + 3.6 = 14.4s) completely finish!
        s.advance(12.0.s());
        s.observe(sven).rooted.assert_false();
    }
}

#[test]
fn pit_of_malice_refresher_shares_root_cooldown_per_target() {
    // Control: 1st Pit roots Sven (+37 dmg), Basic Dispel clears root. Live Dota 7029: Refresher +
    // 2nd Pit immediately at t=0.5s does NOT root or damage Sven (shared 3.6s target CD).
    let (mut s, [ul, sven]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(15)
            .skills(&[(Ab::PIT_OF_MALICE, 4)])
            .item("item_refresher"),
        Seat::dire(HeroId::SVEN).east(250).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1st Pit roots Sven -> Basic Dispel clears root -> Refresher + 2nd Pit at t=0.5s!
    s.hero(ul)
        .cast_on(Ab::PIT_OF_MALICE, arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.observe(sven).rooted.assert_true();
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven).rooted.assert_false();

    let m2 = s.checkpoint();
    s.hero(ul).use_item("item_refresher").until_cast();
    s.hero(ul)
        .cast_on(Ab::PIT_OF_MALICE, arena_east(250))
        .until_cast();
    s.advance(150.ms());
    s.observe(sven).rooted.assert_false();
    s.observe_damage_since(m2, sven)
        .by_ability(Ab::PIT_OF_MALICE)
        .assert_eq(0);
}

#[test]
fn pit_of_malice_talents_sny_dispel_aoe_gleipnir_and_invis() {
    // All enemies spaced >= 120u apart!
    let (mut s, [ul, sny_sven, outside_pudge, nyx]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(25)
            .skills(&[(Ab::PIT_OF_MALICE, 4)]),
        Seat::dire(HeroId::SVEN)
            .offset(250, -120) // dist = 277u (inside 424)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(450) // dist = 450u: outside 424 bare, inside 484 with Gleipnir!
            .item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .offset(250, 120) // dist = 277u (inside 424)
            .level(6)
            .skills(&[(Ab::VENDETTA, 1)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(ul)
        .talent(TalentSlot::of::<3>()) // L15R -20% MS slow
        .talent(TalentSlot::of::<7>()); // L25R +0.4s root -> 2.2s!
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(100.ms());
    s.observe(nyx).invisible.assert_true();

    // Cast Pit at ARENA_WEST: hits sny_sven (277u) and invisible nyx (277u), misses outside_pudge (450u)!
    s.hero(ul)
        .cast_on(Ab::PIT_OF_MALICE, ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    s.observe(sny_sven).rooted.assert_true();
    s.observe(nyx).rooted.assert_true();
    s.observe(outside_pudge).rooted.assert_false();
    s.observe(sny_sven)
        .has_effect(Ef::PIT_OF_MALICE_SLOW)
        .assert_true();
    // L15R -20% slow on SnY Sven (Sange 25% Slow Resist -> -15% net; 325 * (1 + 0.10 - 0.15) = 308.75..312 MS)!
    s.observe(sny_sven).move_speed.assert_in(Interval::data(
        "L15R -20% slow on SnY Sven with Sange Slow Resist",
        fx(308)..=fx(315),
    ));

    // SnY 16% SR shortens L25R 2.2s root to 1.848s; Nyx has full 2.2s!
    s.advance(1.5.s());
    s.observe(sny_sven).rooted.assert_true();
    s.observe(nyx).rooted.assert_true();
    s.advance(0.4.s()); // t=2.0s: SnY Sven unrooted, Nyx still rooted!
    s.observe(sny_sven).rooted.assert_false();
    s.observe(nyx).rooted.assert_true();
    s.observe(sny_sven)
        .has_effect(Ef::PIT_OF_MALICE_SLOW)
        .assert_true();
    s.advance(0.4.s());
    s.observe(nyx).rooted.assert_false();

    // Wait past pit + root cooldown, equip Gleipnir (+60 AoE -> 460 + 24 = 484): now roots outside_pudge at 450u!
    s.advance(13.0.s());
    s.hero(ul).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ul)
        .cast_on(Ab::PIT_OF_MALICE, ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    s.observe(outside_pudge).rooted.assert_true();
    s.hero(outside_pudge).dispel(false, false);
    s.advance(300.ms());
    s.observe(outside_pudge).rooted.assert_false();
}

#[test]
fn pit_of_malice_bkb_dormant_root_tp_interrupt_and_death_persist() {
    // Enemies spaced 160u apart in Y!
    let (mut s, [ul, foe, bkb_foe, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(15)
            .skills(&[(Ab::PIT_OF_MALICE, 4)]),
        Seat::dire(HeroId::SVEN)
            .offset(270, -120)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(270, 0)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(270, 120)
            .item(ItemId::TOWN_PORTAL_SCROLL),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(foe).spell_immune(1.3.s());
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(tp_foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(0.4.s());
    let m = s.checkpoint();
    s.hero(ul)
        .cast_on(Ab::PIT_OF_MALICE, arena_east(270))
        .until_cast();
    s.advance(100.ms());

    s.observe(tp_foe).rooted.assert_true();
    s.observe(foe).rooted.assert_false();
    s.observe(bkb_foe).rooted.assert_false();
    // Real BKB grants 60% MR: 50 * 0.73 * 0.40 = 14.6 -> 14..16 dmg!
    s.observe_damage_since(m, bkb_foe)
        .by_ability(Ab::PIT_OF_MALICE)
        .assert_in(Interval::data(
            "Pit damage through real BKB Avatar (50 * 0.73 * 0.40 = 14.6)",
            14..=16,
        ));

    // Kill Underlord -> Pit stays active; short spell_immune expires -> dormant root activates on foe!
    s.hero(ul).suicide();
    s.advance(0.9.s());
    s.observe(foe).rooted.assert_true();
    s.advance(3.5.s());
    s.observe(tp_foe).pos.assert_within(
        arena_offset(270, 120),
        Interval::data("Cancelled TP leaves Pudge in arena", fx(0)..=fx(20)),
    );
}

#[test]
fn pit_of_malice_root_reveals_invisible_enemies() {
    // Pit of Malice root provides True Sight over the rooted target on live Dota 7029:
    // an invisible Bounty Hunter in Shadow Walk becomes revealed (`invisible == false`) while
    // rooted inside the Pit.
    let (mut s, [ul, bh]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(15)
            .learn(Ab::PIT_OF_MALICE, 4),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .level(15)
            .east(250)
            .learn(Ab::SHADOW_WALK, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Bounty Hunter enters Shadow Walk and is invisible before Pit of Malice.
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(1.2.s());
    s.observe(bh).invisible.assert_true();

    // Cast Pit of Malice onto Bounty Hunter: Pit roots him and reveals his invisibility.
    s.hero(ul)
        .cast_on(Ab::PIT_OF_MALICE, arena_east(250))
        .until_cast();
    s.advance(200.ms());
    s.observe(bh).rooted.assert_true();
    s.observe(bh).invisible.assert_false();
}

/// Live 7029: Firestorm burn (`2.0s`) ignores Status Resistance (stays active past
/// `1.68s` against Sange & Yasha; `abyssal_underlord/definition.rs` omits `.with_fixed_duration()`).
#[test]
fn firestorm_burn_ignores_status_resistance() {
    let (mut s, [ul, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(7)
            .learn(Ab::FIRESTORM, 4),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    // Cast Firestorm so wave 1 hits Axe, then move Axe out of the waves immediately.
    s.hero(ul)
        .cast_on(Ab::FIRESTORM, arena_east(300))
        .until_effect(foe, Ef::FIRESTORM_BURN);
    s.hero(foe).at(arena_east(1200)).hold();
    // 2.0s fixed duration: at +1.82s (> 1.68s SR-cut), burn must still be active!
    s.advance(1.82.s());
    s.observe(foe).has_effect(Ef::FIRESTORM_BURN).assert_true();
}

#[test]
#[ignore = "pv3 RED: the burn keeps the health its victim had when it was laid"]
fn firestorm_burns_by_the_max_health_its_victim_has_at_each_beat() {
    let (mut s, [underlord, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(20)
            .learn(Ab::FIRESTORM, 4),
        Seat::dire(HeroId::SVEN).level(20).east(400),
    ])
    .passive()
    .build();
    s.hero(underlord)
        .cast_on(Ab::FIRESTORM, arena_east(400))
        .until_effect(foe, Ef::FIRESTORM_BURN);
    s.advance(100.ms());
    s.hero(foe).at(arena_east(2000));
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    let mark = s.checkpoint();
    s.advance(1.s());
    s.observe(foe).max_hp.assert_eq(3600);
    // 3% of 3600 is 108 a beat, and Sven's 40 intelligence and base 25% leave 0.7 of it.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FIRESTORM)
        .assert_in(Interval::data(
            "3% of 3600 through Sven's resistance",
            75..=76,
        ));
}

/// How often `viewer` was told since `start` that `ability` landed somewhere.
fn landings(
    s: &TestServer,
    viewer: SeatHandle,
    start: dotaoss_testkit::Checkpoint,
    ability: Ab,
) -> usize {
    s.events_for(viewer)
        .since(start)
        .raw()
        .iter()
        .filter(|told| {
            matches!(told.kind, EventKind::Landed { inflictor, .. }
                if inflictor == Inflictor::Ability(ability))
        })
        .count()
}

/// Dota: six waves a second apart, the first at once.
#[test]
#[ignore = "pv3 RED: no client is told of the waves of a Firestorm"]
fn firestorm_tells_each_of_its_six_waves() {
    let (mut s, [underlord, _]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(10)
            .learn(Ab::FIRESTORM, 4),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    let start = s.checkpoint();
    s.hero(underlord)
        .cast_on(Ab::FIRESTORM, arena_east(400))
        .until_cast();
    s.advance(6.s());
    assert_eq!(landings(&s, underlord, start, Ab::FIRESTORM), 6);
}
