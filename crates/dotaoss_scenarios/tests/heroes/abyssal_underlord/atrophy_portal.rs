//! E — Atrophy Aura (`abyssal_underlord_atrophy_aura`) and R — Fiend's Gate (`abyssal_underlord_dark_portal`).

use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

// =============================================================================
// Section D: E — Atrophy Aura (`abyssal_underlord_atrophy_aura`)
// =============================================================================

#[test]
fn atrophy_aura_ranks_base_only_reduction_l20l_and_gleipnir_radius() {
    // Atrophy Aura reduces base+attribute damage only (keeps bonus damage from Demon Edge +40 and Sven's innate):
    // L1 Sven + Demon Edge = 105 avg dmg (60 base + 5 innate bonus + 40 Demon Edge):
    // R1 (8%): 101, R2 (16%): 96, R3 (24%): 91, R4 (32%): 86, L20L (42%): 79!
    let (mut s, [ul, sven]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD).level(20),
        Seat::dire(HeroId::SVEN).east(300).item(ItemId::DEMON_EDGE),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.observe(sven).attack_damage.assert_eq(105);

    for expected in [101, 96, 91, 86] {
        s.hero(ul).learn(Ab::ATROPHY_AURA, 1);
        s.advance(200.ms());
        s.observe(sven)
            .has_effect(Ef::ATROPHY_AURA_DEBUFF)
            .assert_true();
        s.observe(sven).attack_damage.assert_eq(expected);
    }

    // L20L TalentSlot::of::<4>(): +10% reduction (32 -> 42%): 105 - 26 = 79..80!
    s.hero(ul).talent(TalentSlot::of::<4>());
    s.advance(200.ms());
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "L20L 42% Atrophy reduction on Sven + Demon Edge",
        79..=80,
    ));

    // Radius boundary: 900 bare (935u outside after 0.7s linger!), Gleipnir +60 (960u reaches 935u)!
    s.hero(sven).at(arena_east(935));
    s.advance(700.ms());
    s.observe(sven)
        .has_effect(Ef::ATROPHY_AURA_DEBUFF)
        .assert_false();
    s.observe(sven).attack_damage.assert_eq(105);

    s.hero(ul).item("item_gungir");
    s.advance(400.ms());
    s.observe(sven)
        .has_effect(Ef::ATROPHY_AURA_DEBUFF)
        .assert_true();
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "Gleipnir widens Atrophy Aura to 960u (reaches 935u)",
        79..=80,
    ));
}

#[test]
fn atrophy_aura_creep_hero_bear_l20l_and_independent_stack_durations() {
    // Space all units >= 120u apart!
    let (mut s, [ul, foe, ld]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(20)
            .skills(&[(Ab::ATROPHY_AURA, 1)]),
        Seat::dire(HeroId::LION).offset(250, -140),
        Seat::dire(HeroId::LONE_DRUID).offset(350, 140).level(10),
    ])
    .passive()
    .build();
    let creep1 = s.spawn_demo_melee_creep(ul, Team::Dire, arena_east(220));
    s.advance(300.ms());

    s.observe(ul)
        .attack_damage
        .assert_in(Interval::data("L20 Underlord base avg dmg", 125..=126));

    // Natural kill on Dire creep under R1 Atrophy Aura -> +2 bonus dmg!
    s.hero(ul).hit(creep1, 2000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ul)
        .has_effect(Ef::ATROPHY_AURA_DAMAGE)
        .assert_true();
    s.observe(ul)
        .attack_damage
        .assert_in(Interval::data("L20 UL + 1 R1 creep stack (+2)", 127..=128));

    // Spirit Bear dies naturally under R1 Atrophy Aura -> counts as HERO (+30 -> total +32)!
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned_by_template(ld, "npc_dota_lone_druid_bear1", 0);
    s.advance(300.ms());
    s.hero(ul).hit(bear, 5000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ul).attack_damage.assert_in(Interval::data(
        "L20 UL + creep (+2) + Spirit Bear hero (+30) = +32",
        157..=158,
    ));

    // Real enemy hero Lion dies naturally under R1 Atrophy Aura (+30 -> total +62)!
    s.hero(ul).hit(foe, 5000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ul)
        .attack_damage
        .assert_in(Interval::data("L20 UL +62 total", 187..=188));

    // Wait 5s, learn L10L (+15s duration) + R4 + L20L (+10% creep/hero bonus), kill creep2 naturally!
    s.advance(5.s());
    s.hero(ul)
        .learn(Ab::ATROPHY_AURA, 3)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<4>());
    let creep2 = s.spawn_demo_melee_creep(ul, Team::Dire, arena_east(220));
    s.advance(300.ms());
    s.hero(ul).hit(creep2, 2000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ul).attack_damage.assert_in(Interval::data(
        "L20 UL +62 + R4+L20L creep (+8..9) = +70..71",
        195..=197,
    ));

    // Advance 26s (t=31s since first 3 stacks -> +62 expired, newer creep2 stack persists!):
    s.advance(26.s());
    s.observe(ul)
        .has_effect(Ef::ATROPHY_AURA_DAMAGE)
        .assert_true();
    s.observe(ul).attack_damage.assert_in(Interval::data(
        "Older 30s stacks expired independently; newer creep2 stack (+8..9) still active",
        133..=135,
    ));
}

#[test]
fn atrophy_aura_bkb_illusion_aegis_and_break_suppression() {
    // Single Underlord (L10: exact avg dmg 93 in both engines):
    // 1. Enemy Sven dying under BKB (+ Aegis) grants 0 stacks.
    // 2. Enemy lane creep dying grants +8 stacks (93 -> 101).
    // 3. Enemy Manta illusion dying grants 0 stacks (stays 101).
    // 4. Break suppresses Atrophy Aura emission & new stack gain (existing +8 stays 101, new creep gives 0!).
    let (mut s, [ul, foe, manta_foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(10)
            .skills(&[(Ab::ATROPHY_AURA, 4)]),
        Seat::dire(HeroId::SVEN)
            .offset(280, -120)
            .item("item_black_king_bar")
            .item("item_aegis"),
        Seat::dire(HeroId::LION).offset(280, 120).item("item_manta"),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.observe(ul).attack_damage.assert_eq(93);

    // 1. Enemy Sven under BKB dies -> 0 stacks!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(ul).hit(foe, 5000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ul).attack_damage.assert_eq(93);

    // 2. Enemy creep dies naturally -> +8 bonus dmg (101)!
    let creep = s.spawn_demo_melee_creep(ul, Team::Dire, arena_east(220));
    s.advance(300.ms());
    s.hero(ul).hit(creep, 2000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ul).attack_damage.assert_eq(101);

    // 3. Enemy Manta illusion dies naturally -> 0 stacks (stays 101)!
    s.hero(manta_foe).use_item("item_manta").until_cast();
    s.advance(250.ms());
    let illu = s.illusion(manta_foe, 0);
    s.advance(300.ms());
    s.hero(ul).hit(illu, 5000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ul).attack_damage.assert_eq(101);

    // 4. Break UL -> existing +8 stays (101), new creep death after aura linger grants 0 stacks!
    s.hero(ul).break_passives(3.s());
    s.advance(700.ms());
    s.observe(ul).attack_damage.assert_eq(101);
    let creep2 = s.spawn_demo_melee_creep(ul, Team::Dire, arena_east(220));
    s.advance(300.ms());
    s.hero(ul).hit(creep2, 2000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ul).attack_damage.assert_eq(101);
}

#[test]
#[ignore = "pv3 RED: Atrophy Aura bonus attack damage stacks persist through Underlord's death and respawn in live Dota 7029 (101 dmg), whereas dotaoss wipes stacks on death (93 dmg)"]
fn atrophy_aura_stacks_persist_through_underlord_death_and_respawn() {
    // Control (passes in both engines): L10 Underlord kills Dire creep under R4 Atrophy Aura -> +8 dmg (93 -> 101).
    // Live Dota 7029: after Underlord dies and respawns, Atrophy Aura damage buff persists (101 dmg).
    // dotaoss (`teardown_underlord` & `tick_atrophy_stacks`) clears all stacks on death (93 dmg).
    let (mut s, [ul, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(10)
            .skills(&[(Ab::ATROPHY_AURA, 4)]),
        Seat::dire(HeroId::SVEN).east(1200),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(ul, Team::Dire, arena_east(220));
    s.advance(300.ms());
    s.observe(ul).attack_damage.assert_eq(93);

    s.hero(ul).hit(creep, 2000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ul).attack_damage.assert_eq(101);

    s.hero(ul).suicide();
    s.advance(200.ms());
    s.hero(ul).respawn();
    s.advance(200.ms());
    s.observe(ul).attack_damage.assert_eq(101);
}

// =============================================================================
// Section E: R — Fiend's Gate (`abyssal_underlord_dark_portal`)
// =============================================================================

#[test]
fn dark_portal_rank_sweep_mana_cd_min_distance_scepter_and_l25l_dps() {
    // Place Underlord at east(-300), far_foe at east(1450) -> dist = 1750u (>1500 min_dist),
    // BOTH inside the guaranteed clear arena line [-400..+1600]!
    let (mut s, [ul, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .at(arena_east(-300))
            .level(25)
            .skills(&[(Ab::PIT_OF_MALICE, 4), (Ab::DARK_PORTAL, 1)]),
        Seat::dire(HeroId::SVEN).east(100).item(ItemId::HEART), // 400u from entry (-300)
        Seat::dire(HeroId::PUDGE).east(1450).item(ItemId::HEART), // at exit (1450)
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Target closer than minimum_distance (1500u): cast fails, CD stays 0!
    s.hero(ul)
        .try_cast_on(Ab::DARK_PORTAL, arena_east(500)) // 800u < 1500u
        .allow_rejected();
    s.advance(300.ms());
    s.observe(ul)
        .ability(Ab::DARK_PORTAL)
        .cooldown
        .assert_eq(Duration::ZERO);

    // Rank 1..3 mana (175) & CD (115 / 105 / 95s); entry spawns 120u ahead so dist=1750-120=1630 >= 1500!
    for (rank, cd_s) in [(1u8, 115u64), (2, 105), (3, 95)] {
        if rank > 1 {
            s.hero(ul).learn(Ab::DARK_PORTAL, 1);
        }
        s.hero(ul)
            .refresh_hero(true, true)
            .set_vitals(None, Some(300));
        s.advance(100.ms());
        s.hero(ul)
            .cast_on(Ab::DARK_PORTAL, arena_east(1450))
            .until_cast()
            .stop();
        s.observe(ul)
            .mana
            .assert_in(Interval::data("Dark Portal 175 mana cost", 124..=127));
        s.observe(ul)
            .ability(Ab::DARK_PORTAL)
            .cooldown
            .assert_in(Interval::data(
                "Dark Portal base CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        // Wait 21s so previous portal pair expires cleanly before next rank!
        s.advance(21.s());
    }

    // Scepter (-20s CD: 95 -> 75s) + L25L (160 DPS in 700u around portals) + Pit at exit only!
    s.hero(ul)
        .scepter()
        .talent(TalentSlot::of::<6>()) // L25L 160 DPS, 700 radius
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ul)
        .cast_on(Ab::DARK_PORTAL, arena_east(1450))
        .until_cast()
        .stop();
    s.observe(ul)
        .ability(Ab::DARK_PORTAL)
        .cooldown
        .assert_in(Interval::data(
            "Scepter R3 Dark Portal CD = 75s",
            74.s()..=75.s(),
        ));
    // Measure 1 full 1.0s DPS tick from +0.2s to +1.3s (decoupled from t=0 tick bug)!
    s.advance(0.2.s());
    s.observe(far_foe).rooted.assert_true();
    s.observe(near_foe).rooted.assert_false();
    let m_tick = s.checkpoint();
    s.advance(1.1.s());
    // 160 * 0.73 = 116.8 -> 116..118 on BOTH near_foe (entry) and far_foe (exit)!
    s.observe_damage_since(m_tick, near_foe)
        .by_ability(Ab::DARK_PORTAL)
        .assert_in(Interval::data(
            "L25L 160 DPS tick at entry portal (160 * 0.73 = 116.8)",
            115..=119,
        ));
    s.observe_damage_since(m_tick, far_foe)
        .by_ability(Ab::DARK_PORTAL)
        .assert_in(Interval::data(
            "L25L 160 DPS tick at exit portal (160 * 0.73 = 116.8)",
            115..=119,
        ));
}

#[test]
#[ignore = "pv3 RED: L25L Fiend's Gate 160 DPS aura ticks immediately at t=0 on cast in live Dota 7029 (117 dmg at +0.2s, 234 at +1.3s), whereas dotaoss waits 1.0s (0 at +0.2s, 117 at +1.3s)"]
fn dark_portal_l25l_dps_ticks_immediately_on_cast() {
    // Control (passes in both engines): R3 Fiend's Gate puts ability on 95s CD and deals 117 dmg
    // during [+0.2s..+1.3s].
    // Live Dota 7029: L25L 160 DPS ticks immediately at t=0 (117 dmg by +0.2s, 234 by +1.3s).
    // dotaoss (`dps_tick = 30`) deals 0 dmg by +0.2s and 117 by +1.3s.
    let (mut s, [ul, near_foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .at(arena_east(-300))
            .level(25)
            .skills(&[(Ab::DARK_PORTAL, 3)]),
        Seat::dire(HeroId::SVEN).east(100).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ul).talent(TalentSlot::of::<6>()); // L25L 160 DPS
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(ul)
        .cast_on(Ab::DARK_PORTAL, arena_east(1450))
        .until_cast()
        .stop();
    s.observe(ul)
        .ability(Ab::DARK_PORTAL)
        .cooldown
        .assert_in(Interval::data(
            "Control: R3 Dark Portal CD = 95s",
            94.s()..=95.s(),
        ));
    s.advance(0.2.s());
    s.observe_damage_since(m0, near_foe)
        .by_ability(Ab::DARK_PORTAL)
        .assert_in(Interval::data(
            "Immediate t=0 L25L DPS tick (live Dota: 117, dotaoss: 0)",
            115..=119,
        ));
    s.advance(1.1.s());
    s.observe_damage_since(m0, near_foe)
        .by_ability(Ab::DARK_PORTAL)
        .assert_in(Interval::data(
            "2 L25L DPS ticks by +1.3s (live Dota: 234, dotaoss: 117)",
            231..=237,
        ));
}

#[test]
fn dark_portal_persists_after_underlord_death() {
    // Underlord death keeps active Fiend's Gate portals alive (L25L 160 DPS keeps ticking!).
    let (mut s, [ul, exit1_foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .at(arena_east(-300))
            .level(25)
            .skills(&[(Ab::DARK_PORTAL, 3)]),
        Seat::dire(HeroId::SVEN)
            .at(arena_east(1450))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ul).talent(TalentSlot::of::<6>());
    s.advance(100.ms());

    s.hero(ul)
        .cast_on(Ab::DARK_PORTAL, arena_east(1450))
        .until_cast()
        .stop();
    s.advance(0.2.s());
    let m1 = s.checkpoint();
    s.hero(ul).suicide();
    s.advance(1.1.s());
    s.observe_damage_since(m1, exit1_foe)
        .by_ability(Ab::DARK_PORTAL)
        .assert_in(Interval::data(
            "Fiend's Gate keeps dealing L25L 160 DPS after Underlord dies (116.8)",
            115..=119,
        ));
}

#[test]
#[ignore = "pv3 RED: Refresher recasting Fiend's Gate does NOT close the previous portal pair in live Dota 7029 (old exit keeps dealing L25L DPS), whereas dotaoss calls close_owned_fiends_gates (0 dmg)"]
fn dark_portal_refresher_coexists_with_previous_portals() {
    // Control (passes in both engines): casting Fiend's Gate #1 hits exit1_foe, Refresher + casting
    // Fiend's Gate #2 at mid river (9216, 9216) hits exit2_foe.
    // Live Dota 7029: portal pair #1 stays open and keeps dealing L25L DPS to exit1_foe (117+ dmg).
    // dotaoss (`open_fiends_gate`) calls `close_owned_fiends_gates(owner)`, dropping exit1_foe dmg to 0!
    let exit2_pos = Vec2::from_ints(9216, 9216);
    let (mut s, [ul, exit1_foe, exit2_foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .at(arena_east(-300))
            .level(25)
            .skills(&[(Ab::DARK_PORTAL, 3)])
            .item("item_refresher"),
        Seat::dire(HeroId::SVEN)
            .at(arena_east(1450))
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).at(exit2_pos).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ul).talent(TalentSlot::of::<6>());
    s.advance(100.ms());

    s.hero(ul)
        .cast_on(Ab::DARK_PORTAL, arena_east(1450))
        .until_cast()
        .stop();
    s.advance(0.2.s());
    let m0 = s.checkpoint();
    s.advance(1.1.s());
    s.observe_damage_since(m0, exit1_foe)
        .by_ability(Ab::DARK_PORTAL)
        .assert_in(Interval::data(
            "Control: exit1 deals 1 L25L tick (116.8)",
            115..=119,
        ));
    s.observe_damage_since(m0, exit2_foe).assert_eq(0);

    // Refresher + cast Fiend's Gate #2 at mid river!
    s.hero(ul).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.hero(ul)
        .cast_on(Ab::DARK_PORTAL, exit2_pos)
        .until_cast()
        .stop();
    s.advance(0.2.s());
    let m2 = s.checkpoint();
    s.advance(1.1.s());
    s.observe_damage_since(m2, exit2_foe)
        .by_ability(Ab::DARK_PORTAL)
        .assert_in(Interval::data(
            "Control: exit2 deals 1 L25L tick (116.8)",
            115..=119,
        ));
    s.observe_damage_since(m2, exit1_foe)
        .by_ability(Ab::DARK_PORTAL)
        .assert_in(Interval::data(
            "Portal #1 stays open and keeps dealing L25L DPS (live Dota: 117, dotaoss: 0)",
            115..=119,
        ));
}

#[test]
#[ignore = "pv3 RED: Scepter Fiend's Gate spawns a Level 1 Pit of Malice even when Pit of Malice is unlearned (level 0) in dotaoss (live Dota 7029: rooted=false, dotaoss: rooted=true)"]
fn dark_portal_scepter_unlearned_pit_does_not_spawn_and_no_slow_shots() {
    // Control (passes in both engines): Scepter R1 Dark Portal cooldown reduced by -20s (115 -> 95s) and
    // shot_foe 700u from exit keeps untouched 280 MS (no Scepter slow shots).
    // Live Dota 7029: with Pit of Malice unlearned (level 0), Scepter Dark Portal spawns NO Pit (`rooted == false`).
    // dotaoss (`abyssal_underlord.rs:404`) does `0.saturating_sub(1) == 0`, spawning a Level 1 Pit (`rooted == true`)!
    let (mut s, [ul, pit_foe, shot_foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .at(arena_east(-300))
            .level(6)
            .skills(&[(Ab::DARK_PORTAL, 1)]) // Pit of Malice intentionally level 0!
            .scepter(),
        Seat::dire(HeroId::SVEN)
            .at(arena_east(1450))
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(750)) // 700u from exit (>400 Pit, <1200 aura_radius)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(shot_foe).move_speed.assert_eq(fx(280));

    s.hero(ul)
        .cast_on(Ab::DARK_PORTAL, arena_east(1450))
        .until_cast();
    // Positive control that Scepter is live in both engines: R1 CD 115 - 20 = 95s!
    s.observe(ul)
        .ability(Ab::DARK_PORTAL)
        .cooldown
        .assert_in(Interval::data(
            "Scepter R1 Dark Portal CD = 95s",
            94.s()..=95.s(),
        ));
    s.advance(0.3.s());
    s.observe(pit_foe).rooted.assert_false();
    s.advance(2.0.s());
    s.observe(shot_foe).move_speed.assert_eq(fx(280));
}
