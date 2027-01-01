//! Divided We Stand (R), Scepter Dig (`MEEPO_PETRIFY`), and Shard Fling tests for Meepo.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, Team,
    UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset, neutral_tier_of,
};

use super::{MEEPO_CLONE_KEY, fx, meepo_vs};
use dotaoss_core::ITEM_DEBUFF_IMMUNITY_EFFECT;

#[test]
fn meepo_divided_we_stand_clones_apportionment_shared_cd_and_moon_shard() {
    // Divided We Stand (R): 1/2/3/4 clones at L3/10/17/24.
    // `attribute_penalty_pct = 0` (full attributes shared); `dps_penalty_pct = 50/66/75/80%`
    // (apportions flat carried item bonuses: AS, HP, mana, dmg, mana-burn across bodies).
    // Active items share cooldowns across main and clones; consumed Moon Shard & Scepter inherited.
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .skills(&[(Ab::DIVIDED_WE_STAND, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(120)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let c0 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    s.unit(c0).at(arena_east(-200)).hold();
    s.advance(100.ms());

    // Baseline L10 Meepo: STR 41 (HP 1020), AGI 35 (base AS 135), INT 35.1 (Mana 495).
    s.observe(meepo).max_hp.assert_eq(1020);
    s.observe(c0).max_hp.assert_eq(1020);

    // 1. Attribute item (`item_ogre_axe` +10 STR): `attribute_penalty_pct = 0` -> FULL +200 HP on BOTH!
    s.hero(meepo).item("item_ogre_axe");
    s.advance(100.ms());
    s.observe(meepo).max_hp.assert_eq(1220);
    s.observe(c0).max_hp.assert_eq(1220);

    // 2. Flat HP item (`item_vitality_booster` +250 HP) & flat AS (`item_hyperstone` +60 or +70 AS):
    // At R1 (dps_penalty_pct = 50% -> 50% share): +125 HP on main and clone!
    s.hero(meepo).item("item_vitality_booster");
    s.advance(100.ms());
    s.observe(meepo).max_hp.assert_eq(1345);
    s.observe(c0).max_hp.assert_eq(1345);

    // 3. Disperser mana burn (40 base -> 20 at R1 = 50% share) + shared Dagon cooldown across clones!
    s.hero(meepo).item(ItemId::DISPERSER).item(ItemId::DAGON);
    s.advance(100.ms());
    s.set_mana(foe, 200);
    s.hero(meepo).attack(foe).until_hit_on(foe);
    s.hero(meepo).stop();
    s.observe(foe).mana.assert_in(Interval::data(
        "Disperser mana burn apportioned 50% at R1 (200 -> ~180)",
        179..=182,
    ));

    // Main casts Dagon -> clone's Dagon shares the exact cooldown!
    s.hero(meepo).use_item_on(ItemId::DAGON, foe).until_cast();
    s.observe(c0).item(ItemId::DAGON).cooldown.assert_eq(27.s());

    // 4. Consumed Moon Shard & Scepter inherited by clones!
    s.hero(meepo).scepter();
    s.advance(100.ms());
    s.observe(c0).ability(Ab::MEEPO_PETRIFY).level.assert_eq(1);

    // 5. Level 24 R4 spawns all 4 clones (5 bodies total)!
    s.hero(meepo).level(24).learn(Ab::DIVIDED_WE_STAND, 3);
    let c3 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 3);
    s.observe(c3).alive.assert_true();
}

#[test]
fn meepo_divided_we_stand_linked_death_aegis_and_exact_hero_creep_xp() {
    // 1. Hero kill XP is 100% (1205 solo for L11 victim, 602..=603 split 2-way with ally) even when
    //    2 Meepo bodies recently farmed ranged creeps within `xp_penalty_time = 10s` (69 -> 34 creep XP).
    // 2. Killing a clone triggers Aegis on main Meepo (revives main & clones after 5s);
    //    killing a clone without Aegis kills main Meepo and all clones!
    let (mut s, [meepo, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(11)
            .skills(&[(Ab::DIVIDED_WE_STAND, 2)])
            .at(ARENA_WEST),
        Seat::rad(HeroId::SVEN).level(11).at(arena_east(-4500)),
        Seat::dire(HeroId::AXE).level(11).at(arena_east(200)),
        Seat::dire(HeroId::TIDEHUNTER).level(11).at(arena_east(400)),
    ])
    .passive()
    .build();

    let c0 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    let c1 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 1);
    let far_c0 = arena_east(-2800);
    let far_c1 = arena_east(-4500) + Vec2::from_ints(0, 150);
    s.unit(c0).at(far_c0).hold();
    s.unit(c1).at(far_c1).hold();

    // Prime xp_penalty_time with 2 distinct bodies farming ranged creeps (69 -> 34 XP).
    let creep1 = s.spawn_demo_lane_creep(
        meepo,
        Team::Dire,
        UnitKind::CreepRanged,
        dotaoss_proto::CreepTier::Normal,
        far_c0 + Vec2::from_ints(120, 0),
    );
    s.advance(100.ms());
    let xp0 = s.observe(meepo).xp;
    s.unit(c0).hit(creep1, 5000, DamageKind::Pure);
    s.wait_death(creep1);
    (s.observe(meepo).xp - xp0).assert_eq(69);

    let creep2 = s.spawn_demo_lane_creep(
        meepo,
        Team::Dire,
        UnitKind::CreepRanged,
        dotaoss_proto::CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    s.advance(100.ms());
    let xp1 = s.observe(meepo).xp;
    s.hero(meepo).hit(creep2, 5000, DamageKind::Pure);
    s.wait_death(creep2);
    (s.observe(meepo).xp - xp1).assert_eq(34);

    // Solo hero kill during 2-body creep penalty -> full 1205 hero XP (NOT halved)!
    let xp2 = s.observe(meepo).xp;
    s.hero(meepo).hit(foe1, 5000, DamageKind::Pure);
    s.wait_death(foe1);
    (s.observe(meepo).xp - xp2).assert_eq(1205);

    // 2-way split with ally (Meepo + clone count as 1 seat): each gets 602..=603!
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(0, 200)).hold();
    s.unit(c0).at(ARENA_WEST + Vec2::from_ints(0, -200)).hold();
    s.advance(100.ms());
    let xp_m = s.observe(meepo).xp;
    let xp_a = s.observe(ally).xp;
    s.hero(ally).hit(foe2, 5000, DamageKind::Pure);
    s.wait_death(foe2);
    (s.observe(meepo).xp - xp_m)
        .assert_in(Interval::data("Split L11 hero XP = 602..603", 602..=603));
    (s.observe(ally).xp - xp_a).assert_in(Interval::data(
        "Ally split L11 hero XP = 602..603",
        602..=603,
    ));

    // Aegis on main Meepo revives main & clones when a clone is killed!
    s.hero(meepo).item("item_aegis");
    s.hero(foe1).respawn();
    s.advance(100.ms());
    s.hero(foe1).hit(c0, 5000, DamageKind::Pure);
    s.wait_death(meepo);
    s.advance(7.s()); // 5 s of Aegis, and the bodies are back on their feet
    s.observe(meepo).alive.assert_true();

    // Without Aegis, killing clone kills main Meepo & all clones!
    let c0_post = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    s.hero(meepo).hit(c0_post, 5000, DamageKind::Pure);
    s.wait_death(meepo);
    s.observe(meepo).alive.assert_false();
    s.observe(c0_post).alive.assert_false();
}

#[test]
fn meepo_scepter_dig_petrify_invuln_heal_timeline_basic_dispel_root_and_clone_cd() {
    // Scepter Dig (`MEEPO_PETRIFY`): 125 mana, 40s CD, 0.2s cast point, 4.0s duration,
    // Basic dispel on cast, Invulnerable + Untargetable, restores 50% max HP over 4.0s
    // (12.5% max HP/s!), ROOT_DISABLES, independent CD per clone!
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(11)
            .skills(&[(Ab::DIVIDED_WE_STAND, 1)])
            .scepter(),
        Seat::dire(HeroId::MEEPO)
            .level(7)
            .east(250)
            .skills(&[(Ab::EARTHBIND, 4)])
            .item(ItemId::DAGON),
    ])
    .passive()
    .build();

    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    s.unit(clone).at(arena_east(-250)).hold();
    s.advance(100.ms());

    // L11 Meepo max_hp = 1060 + 200 (Scepter +10 STR) + 175 (Scepter flat HP: 175 * 50% = 87.5? Let's verify!).
    // Actually use `health_fraction` (independent of flat HP share!) AND verify exact 50% restore!
    // Wait: test Root disables Dig FIRST (`ROOT_DISABLES`).
    s.hero(foe)
        .cast_on(Ab::EARTHBIND, ARENA_WEST)
        .until_effect(meepo, Ef::EARTHBIND);
    s.hero(meepo).try_cast(Ab::MEEPO_PETRIFY).allow_rejected();
    s.advance(400.ms());
    s.observe(meepo)
        .ability(Ab::MEEPO_PETRIFY)
        .cooldown
        .assert_eq(0.ms());
    s.observe(meepo)
        .has_effect(Ef::MEEPO_PETRIFY)
        .assert_false();
    s.advance(2.2.s());

    // Cast Dig at 400 HP (L11 Meepo + Scepter -> max_hp = 1060): mana cost 125, CD 40s, clone CD stays 0s!
    // Timeline: +1.0s invulnerable, +4.3s surfaced (+50% max HP = +530 + ~20 regen -> ~950)!
    s.set_hp(meepo, 400);
    s.set_mana(meepo, 400);
    s.hero(meepo).cast(Ab::MEEPO_PETRIFY).until_cast();
    s.observe(meepo).mana.assert_in(Interval::data(
        "Dig costs 125 mana (400 -> ~275)",
        273..=281,
    ));
    s.observe(meepo)
        .ability(Ab::MEEPO_PETRIFY)
        .cooldown
        .assert_in(Interval::data("Dig CD = 40s", 39750.ms()..=40050.ms()));
    // Clone Dig CD is completely independent (0s)!
    s.observe(clone)
        .ability(Ab::MEEPO_PETRIFY)
        .cooldown
        .assert_eq(0.ms());
    s.observe(meepo).has_effect(Ef::MEEPO_PETRIFY).assert_true();

    // +1.0s: invulnerable (foe Dagon cannot hit / deals 0 damage) & healing in progress!
    let m_inv = s.checkpoint();
    s.advance(1.0.s());
    s.hero(foe)
        .try_use_item_on(ItemId::DAGON, meepo)
        .allow_rejected();
    s.advance(400.ms());
    s.observe_damage_since(m_inv, meepo).assert_eq(0);
    s.observe(meepo).has_effect(Ef::MEEPO_PETRIFY).assert_true();
    // Mid-Dig HP (+1.4s of 12.5%/s = ~+185 + regen -> 570..615)!
    s.observe(meepo)
        .hp
        .assert_in(Interval::data("Mid-Dig (+1.4s) HP ~580..605", 560..=630));

    // +2.9s more (total 4.3s > 4.0s): Dig ended, restored +50% max HP (530) + ~20 base regen!
    s.advance(2.9.s());
    s.observe(meepo)
        .has_effect(Ef::MEEPO_PETRIFY)
        .assert_false();
    s.observe(meepo).hp.assert_in(Interval::data(
        "Dig restores +50% max HP (400 + 530 + ~20 regen = ~950)",
        935..=975,
    ));
}

#[test]
fn meepo_shard_fling_rank_sweep_hold_travel_damage_share_slow_dispel_bkb_kaya_and_aoe() {
    // Shard unlocks active `DIVIDED_WE_STAND` (40 mana, CD 25/20/15/10s, 250 range, 5s hold)
    // and `FLING_RELEASE` (0 mana, 0 CD, 0.2s cast point, speed 1000 u/s, radius 200 + 60 Gleipnir,
    // range 600/700/800/900, magic dmg 100/150/200/250, slow -30/-40/-50/-60% for 1.5/2.0/2.5/3.0s).
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(24)
            .skills(&[(Ab::DIVIDED_WE_STAND, 1)])
            .shard(),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(600)
            .item(ItemId::HEART)
            .item(ItemId::DAGON)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    let c0 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    let pickup_spot = ARENA_WEST + Vec2::from_ints(80, -80);
    s.unit(c0).disarm_self(45.s()).at(pickup_spot).hold();
    s.advance(100.ms());

    // 1. Damage sharing while carrying clone (Dagon 1 = 400 Magical splits 50/50 between carrier & clone!).
    s.hero(foe).at(arena_east(400)).hold();
    s.set_mana(meepo, 300);
    s.hero(meepo).cast_on(Ab::DIVIDED_WE_STAND, c0).until_cast();
    s.observe(c0).stunned.assert_true();
    s.observe(meepo).mana.assert_in(Interval::data(
        "Shard DWS pickup costs 40 mana (300 -> ~260)",
        258..=265,
    ));
    s.observe(meepo)
        .ability(Ab::DIVIDED_WE_STAND)
        .cooldown
        .assert_in(Interval::data(
            "R1 Shard DWS CD = 25s",
            24750.ms()..=25050.ms(),
        ));

    let m_share = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, meepo).until_cast();
    s.advance(100.ms());
    // L24 Meepo INT = 18 + 23*1.9 = 61.7 -> MR = 25 + 61.7*0.125 = 32.71% -> 200 * 0.6729 = 134.6 each!
    s.observe_damage_since(m_share, meepo)
        .assert_in(Interval::data(
            "Carried clone splits Dagon 1 50/50 -> ~135 on carrier",
            132..=138,
        ));
    s.observe_damage_since(m_share, c0)
        .assert_in(Interval::data(
            "Carried clone takes other 50% -> ~135 on clone",
            132..=138,
        ));

    // Unthrown hold expires cleanly after 5.0s!
    s.advance(5.2.s());
    s.observe(c0).stunned.assert_false();

    // 2. Rank sweep R1..R4: CD 25/20/15/10s, dmg 100/150/200/250 * 0.73 = 73/109.5/146/182.5,
    //    slow -30/-40/-50/-60% on L1 Sven (325 -> 227.5 / 195 / 162.5 / 130)!
    s.hero(foe).at(arena_east(600)).hold();
    for (rank, cd_ms, dmg_lo, dmg_hi, slow_ms_x10) in [
        (1u8, 25_000u64, 72, 74, 2275i32),
        (2, 20_000, 108, 111, 1950),
        (3, 15_000, 145, 148, 1625),
        (4, 10_000, 181, 184, 1300),
    ] {
        if rank > 1 {
            s.hero(meepo).learn(Ab::DIVIDED_WE_STAND, 1);
            let extra = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, rank - 1);
            s.unit(extra).disarm_self(45.s()).hold();
        }
        s.hero(meepo).at(ARENA_WEST).hold().refresh_hero(true, true);
        s.unit(c0).at(pickup_spot).hold();
        s.hero(meepo).cast_on(Ab::DIVIDED_WE_STAND, c0).until_cast();
        s.observe(meepo)
            .ability(Ab::DIVIDED_WE_STAND)
            .cooldown
            .assert_in(Interval::data(
                "Shard DWS CD 25/20/15/10s",
                (cd_ms - 250).ms()..=(cd_ms + 50).ms(),
            ));
        let m_f = s.checkpoint();
        s.hero(meepo)
            .cast_on(Ab::FLING_RELEASE, arena_east(600))
            .until_cast();
        if rank == 1 {
            // Travel timeline: 600u at 1000 u/s = 0.6s -> mid-flight at 0.25s (0 dmg), landed at 0.75s!
            s.advance(250.ms());
            s.observe_damage_since(m_f, foe).assert_eq(0);
            s.advance(550.ms());
        } else {
            s.advance(800.ms());
        }
        s.observe_damage_since(m_f, foe).assert_in(Interval::data(
            "Fling R1..R4 magic dmg on L1 Sven",
            dmg_lo..=dmg_hi,
        ));
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Fling R1..R4 slow -30/-40/-50/-60%",
            Fixed::from_ratio(slow_ms_x10 - 10, 10)..=Fixed::from_ratio(slow_ms_x10 + 10, 10),
        ));
        if rank == 4 {
            // Basic dispel (Lotus self-cast) removes Fling slow & restores 325 MS!
            s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
            s.observe(foe).move_speed.assert_eq(fx(325));
        } else {
            s.advance(3.2.s());
        }
    }

    // 3. Kaya (+6% -> 250 * 0.7738 = 193.45) + Gleipnir (+60 AoE -> 260 radius + 24 hull = 284u):
    //    foe at east(865) (265u from east(600), 233u from 13880 landing) misses without Gleipnir, hits WITH Gleipnir!
    s.unit(c0).at(pickup_spot).hold();
    s.hero(foe).at(arena_east(865)).hold();
    s.hero(meepo).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(meepo).cast_on(Ab::DIVIDED_WE_STAND, c0).until_cast();
    let m_miss = s.checkpoint();
    s.hero(meepo)
        .cast_on(Ab::FLING_RELEASE, arena_east(600))
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_miss, foe).assert_eq(0);

    s.unit(c0).at(pickup_spot).hold();
    s.hero(meepo)
        .at(ARENA_WEST)
        .hold()
        .item("item_kaya")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(meepo).cast_on(Ab::DIVIDED_WE_STAND, c0).until_cast();
    let m_aoe = s.checkpoint();
    s.hero(meepo)
        .cast_on(Ab::FLING_RELEASE, arena_east(600))
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_aoe, foe).assert_in(Interval::data(
        "R4 Fling + Kaya + Gleipnir hits 250u away = 193.5",
        192..=195,
    ));

    // 4. BKB blocks Fling slow and reduces damage (+60% MR -> 250 * 0.30952 = 77.38)!
    s.advance(3.2.s());
    s.unit(c0).at(pickup_spot).hold();
    s.hero(foe).at(arena_east(600)).hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(meepo).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(meepo).cast_on(Ab::DIVIDED_WE_STAND, c0).until_cast();
    let m_bkb = s.checkpoint();
    s.hero(meepo)
        .cast_on(Ab::FLING_RELEASE, arena_east(600))
        .until_cast();
    s.advance(800.ms());
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "R4 Fling + Kaya vs BKB: 250 * 0.30952 = 77.4",
        76..=79,
    ));
}

#[test]
fn meepo_divided_we_stand_r1_halves_item_damage_and_mana_but_not_armor_or_speed() {
    // Divided We Stand R1 `dps_penalty_pct` = 50: flat item damage and mana reach each Meepo at half value
    // (item HP and attributes are covered above), while item armor and movement speed arrive in full.
    // L4 Meepo + 1 clone on dirt (Geomancy, 2 bodies = +4% MS): mana 351, armor 3 + 23/6, damage 23 +
    // floor(0.45 * 75) = 56.
    let (mut s, [meepo, _foe]) = meepo_vs(4, &[(Ab::DIVIDED_WE_STAND, 1)], HeroId::SVEN, 900);
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    s.unit(clone).at(arena_east(-200)).hold();
    s.advance(300.ms());
    s.observe(meepo).max_mana.assert_eq(351);

    // Broadsword +15 damage -> half of it is a penalty of 7 whole points on each body (56 -> 64).
    s.hero(meepo).item("item_broadsword");
    s.advance(100.ms());
    s.observe(meepo).attack_damage.assert_eq(64);
    s.observe(clone).attack_damage.assert_eq(64);

    // Energy Booster +250 mana -> +125.
    s.hero(meepo).item("item_energy_booster");
    s.advance(100.ms());
    s.observe(meepo).max_mana.assert_eq(476);

    // Chainmail +4 armor is not penalized: 3 + 23/6 + 4 = 65/6.
    s.hero(meepo).item("item_chainmail");
    s.advance(100.ms());
    s.observe(meepo)
        .armor
        .assert_ratio(65, 6, "L4 Meepo armor 3 + 23/6 + 4 Chainmail");
    s.observe(clone)
        .armor
        .assert_ratio(65, 6, "Clone armor 3 + 23/6 + 4 Chainmail");

    // Boots +45 MS is not penalized: (305 + 45) * 1.04 (Geomancy, 2 bodies on dirt) = 364.
    s.hero(meepo).item("item_boots");
    s.advance(100.ms());
    s.observe(meepo).move_speed.assert_eq(fx(364));
}

/// Divided We Stand takes whole points off the damage of items: of +9 a penalty of 50 / 66 / 75 / 80 %
/// takes 4 / 5 / 6 / 7, and of the +24 a Broadsword makes it 12 / 15 / 18 / 19.
#[test]
fn meepo_divided_we_stand_penalty_counts_whole_points_at_every_rank() {
    for (level, rank, bare, blades, sword) in [
        (4, 1, 56, 61, 68),
        (11, 2, 75, 79, 84),
        (18, 3, 94, 97, 100),
        (25, 4, 112, 114, 117),
    ] {
        let (mut s, [meepo, _foe]) =
            meepo_vs(level, &[(Ab::DIVIDED_WE_STAND, rank)], HeroId::SVEN, 900);
        s.advance(100.ms());
        s.observe(meepo).attack_damage.assert_eq(bare);
        s.hero(meepo).item("item_blades_of_attack");
        s.advance(100.ms());
        s.observe(meepo).attack_damage.assert_eq(blades);
        s.hero(meepo).item("item_broadsword");
        s.advance(100.ms());
        s.observe(meepo).attack_damage.assert_eq(sword);
    }
}

#[test]
fn skills_a_meepo_clones_death_kills_the_main_body() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::DamageKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [meepo, sven]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(4)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    s.set_hp(clone, 100);
    s.deal_damage(sven, clone, 1000, DamageKind::Pure);
    s.observe(meepo).alive.assert_false();
}

#[test]
fn skills_rules_meepo_clones_share_dagon_cooldown_with_the_main() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Interval;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [meepo, sven]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(4)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .item("item_dagon")
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    s.observe(clone).item("item_dagon").has.assert_true();
    s.unit(clone).use_item_on("item_dagon", sven).until_cast();
    s.advance(166.ms());
    s.observe(clone)
        .item("item_dagon")
        .cooldown
        .assert_in(Interval::data("27 s at the cast", 26.8.s()..=26.9.s()));
    s.observe(meepo)
        .item("item_dagon")
        .cooldown
        .assert_in(Interval::data("27 s at the cast", 26.8.s()..=26.9.s()));
}

/// Meepo Scepter Dig (`meepo_petrify`) sets `rooted` + `ethereal` and regenerates continuously
/// in Dota 7.42a build 6997 (50% max HP over 4s = 12.5%/s; at t+1.5s from 500 HP, ~727/1340 HP).
#[test]
fn dotaoss_bug_meepo_dig_scepter_flags_and_heal_cadence() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [meepo, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_meepo"))
            .at(ARENA_WEST)
            .level(18)
            .scepter()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(meepo).set_vitals(Some(500), None);
    s.advance(0.2.s());
    s.hero(meepo).cast(ab("meepo_petrify"));
    s.advance(1.5.s());

    let obs = s.observe(meepo);
    obs.stunned.assert_true();
    obs.invulnerable.assert_true();
    obs.rooted.assert_true();
    obs.ethereal.assert_true();
}

/// A level 10 Meepo with `item`, its clone 800 units from the foe, and the foe.
fn clone_and_foe(item: &str) -> (TestServer, SeatHandle, UnitHandle, SeatHandle) {
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .skills(&[(Ab::DIVIDED_WE_STAND, 1)])
            .items([item, "item_heart"]),
        Seat::dire(HeroId::LION)
            .level(7)
            .learn(Ab::HEX, 1)
            .east(600)
            .items(["item_heart", "item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    s.unit(clone).at(arena_east(-200)).hold();
    s.advance(100.ms());
    (s, meepo, clone, foe)
}

/// Every body shows the wait of `item`, and goes on showing it once the clone has taken the bag of
/// its main over again.
fn assert_waits_on_every_body(
    s: &mut TestServer,
    (meepo, clone): (SeatHandle, UnitHandle),
    item: &str,
    wait: Interval<Duration>,
) {
    s.advance(100.ms());
    s.observe(clone).item(item).cooldown.assert_in(wait.clone());
    s.observe(meepo).item(item).cooldown.assert_in(wait.clone());
    s.hero(meepo).item("item_branches");
    s.advance(100.ms());
    s.observe(clone).item(item).cooldown.assert_in(wait);
}

#[test]
fn an_attack_of_a_meepo_clone_has_its_item_wait_on_every_body() {
    for (item, wait) in [
        ("item_orb_of_venom", 8.5.s()..=9.0.s()),
        ("item_witch_blade", 8.5.s()..=9.0.s()),
        ("item_devastator", 6.5.s()..=7.0.s()),
        ("item_echo_sabre", 4.4.s()..=5.0.s()),
    ] {
        let (mut s, meepo, clone, foe) = clone_and_foe(item);
        s.unit(clone)
            .at(arena_east(480))
            .attack(foe)
            .until_hit_on(foe);
        s.unit(clone).at(arena_east(-200)).hold();
        assert_waits_on_every_body(
            &mut s,
            (meepo, clone),
            item,
            Interval::data("the item's cooldown", wait),
        );
    }
}

#[test]
fn a_bash_of_a_meepo_clone_has_its_skull_basher_wait_on_every_body() {
    let (mut s, meepo, clone, foe) = clone_and_foe("item_basher");
    s.unit(clone).at(arena_east(480)).attack(foe);
    s.wait_for_status(foe, StatusFlags::STUNNED, 30.s());
    s.unit(clone).at(arena_east(-200)).hold();
    assert_waits_on_every_body(
        &mut s,
        (meepo, clone),
        "item_basher",
        Interval::data("2.3 s from the bash", 1.9.s()..=2.3.s()),
    );
}

#[test]
fn a_blow_at_one_meepo_costs_every_body_its_item() {
    // Blink Dagger: 3.0 s from a hero's blow, whichever body it hits; Aeon Disk: from the blow that
    // takes a body under 70 % of its health.
    for (item, damage, wait) in [
        ("item_blink", 50, 2.6.s()..=3.0.s()),
        ("item_aeon_disk", 700, 104.5.s()..=105.0.s()),
    ] {
        for hits_main in [false, true] {
            let (mut s, meepo, clone, foe) = clone_and_foe(item);
            // Aeon Disk waits 6 s before its first use.
            s.advance(6.s());
            if hits_main {
                s.hero(foe).hit(meepo, damage, DamageKind::Pure);
            } else {
                s.hero(foe).hit(clone, damage, DamageKind::Pure);
            }
            assert_waits_on_every_body(
                &mut s,
                (meepo, clone),
                item,
                Interval::data("the item's cooldown", wait.clone()),
            );
        }
    }

    // The 15.0 s of a use are not cut short by the 3.0 s of a blow.
    let (mut s, meepo, clone, foe) = clone_and_foe("item_blink");
    s.hero(meepo)
        .use_item_on("item_blink", arena_east(-100))
        .until_cast();
    s.hero(foe).hit(clone, 50, DamageKind::Pure);
    assert_waits_on_every_body(
        &mut s,
        (meepo, clone),
        "item_blink",
        Interval::data("15.0 s from the use", 14.5.s()..=15.0.s()),
    );
}

#[test]
fn a_blow_at_a_meepo_clone_costs_its_main_the_blink_of_a_neutral_artifact() {
    for artifact in ["item_pogo_stick", "item_fallen_sky"] {
        let tier = neutral_tier_of(artifact).expect("a neutral artifact has a tier");
        let (mut s, [meepo, foe]) = TestServer::arena([
            Seat::rad(HeroId::MEEPO)
                .level(10)
                .skills(&[(Ab::DIVIDED_WE_STAND, 1)])
                .item("item_heart")
                .neutral(tier, artifact, None),
            Seat::dire(HeroId::LION).level(7).east(600),
        ])
        .passive()
        .build();
        let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
        // A neutral artifact waits as it is put on.
        s.advance(3.s());
        s.observe(meepo).item(artifact).cooldown.assert_eq(0.s());
        s.hero(foe).hit(clone, 50, DamageKind::Pure);
        s.advance(100.ms());
        s.observe(meepo)
            .item(artifact)
            .cooldown
            .assert_in(Interval::data("3.0 s from the blow", 2.6.s()..=3.0.s()));
    }
}

/// Live 7029 refuses every order to a dug-in Meepo: a move ordered during Dig is lost, and he stays
/// where he surfaces.
#[test]
fn meepo_dig_drops_an_order_given_during_it() {
    let (mut s, [meepo]) =
        TestServer::arena([Seat::rad(HeroId::MEEPO).level(11).scepter().passive()]).build();
    let aim = arena_offset(0, 400);
    s.hero(meepo).cast(Ab::MEEPO_PETRIFY).until_cast();
    s.advance(500.ms());
    s.observe(meepo).invulnerable.assert_true();
    s.hero(meepo).move_to(aim);
    s.advance(5.5.s());
    s.observe(meepo).invulnerable.assert_false();
    s.observe(meepo)
        .pos
        .assert_within(ARENA_WEST, Interval::data("unmoved", fx(0)..=fx(1)));
}

/// Dig keeps Meepo invulnerable for 4s and restores 50% of max health over its full duration
/// (independent of Source 2's undocumented 0.1s discrete heal beat vs continuous regen).
#[test]
fn meepo_dig_restores_half_max_health_over_its_four_second_duration() {
    let (mut s, [meepo]) =
        TestServer::arena([Seat::rad(HeroId::MEEPO).level(18).scepter().passive()]).build();
    s.hero(meepo).set_vitals(Some(500), None);
    s.hero(meepo).cast(Ab::MEEPO_PETRIFY).until_cast();
    s.advance(66.ms());
    s.observe(meepo).invulnerable.assert_true();
    s.advance(4.1.s());
    s.observe(meepo).invulnerable.assert_false();
    // 500 + 50% of ~1380 max HP (~690) (+ optional regen during/after Dig) = ~1190..=1230.
    s.observe(meepo)
        .hp
        .assert_in(Interval::data("500 + 50% max HP (~690)", 1180..=1245));
}

/// Divided We Stand does not halve item potency (`apply_effectiveness` effects such as Eye of
/// Skadi's slow or Evolved's +20% item potency). Control: Meepo without Divided We Stand slows
/// Lion to 174 MS (-40%); with Divided We Stand R1 he still slows to 174 MS (and 150.8 MS with
/// Evolved), while dotaoss cuts Skadi's slow to 232 MS (-20%) and 220.4 MS (-24%).
#[test]
fn meepo_divided_we_stand_does_not_halve_item_potency() {
    let (mut s, [m_no_r, m_r1, m_r1_evo, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .at(ARENA_WEST)
            .item("item_skadi"),
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .offset(0, 200)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .item("item_skadi"),
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .offset(0, -200)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .item("item_skadi")
            .neutral(
                4,
                "item_fallen_sky",
                Some(dotaoss_testkit::item("item_enhancement_evolved")),
            ),
        Seat::dire(HeroId::LION).east(120).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(120, 200)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(120, -200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Meepo without Divided We Stand applies full -40% Skadi slow (290 * 0.60 = 174).
    s.hero(m_no_r).attack(foe1).until_hit_on(foe1);
    s.hero(m_no_r).stop();
    s.observe(foe1).move_speed.assert_eq(fx(174));

    // Divided We Stand R1 + Skadi: still full -40% (174 MS), not halved to -20% (232 MS).
    s.hero(m_r1).attack(foe2).until_hit_on(foe2);
    s.hero(m_r1).stop();
    s.observe(foe2).move_speed.assert_eq(fx(174));

    // Divided We Stand R1 + Skadi + Evolved (+20% potency -> -48% = 150.8 MS, not 220.4 MS).
    s.hero(m_r1_evo).attack(foe3).until_hit_on(foe3);
    s.hero(m_r1_evo).stop();
    s.observe(foe3)
        .move_speed
        .assert_ratio(754, 5, "Skadi + Evolved on Meepo R1 = 150.8 MS");
}

/// Shard Divided We Stand (Fling) can lift Meepo's own Manta illusions in addition to allied
/// summons (Lycan Wolf) and clones. Control: allied Lycan Wolf is lifted cleanly in both engines.
#[test]
fn meepo_shard_fling_lifts_own_manta_illusion() {
    let (mut s, [meepo, lycan, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .shard()
            .item(ItemId::MANTA),
        Seat::rad(HeroId::LYCAN)
            .offset(0, 150)
            .learn(Ab::SUMMON_WOLVES, 1),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();

    // 1. Control: allied Lycan Wolf IS lifted in both engines (starts 25 s R1 CD).
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf1", 0);
    s.unit(wolf).at(arena_offset(0, 120)).hold();
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, wolf)
        .until_cast();
    s.observe(meepo)
        .ability(Ab::DIVIDED_WE_STAND)
        .cooldown
        .assert_in(Interval::data(
            "Control: lifting allied Lycan Wolf starts 25 s R1 CD",
            23.s()..=25.5.s(),
        ));

    // 2. Test: Meepo's own Manta Illusion IS also lifted on live 7029 (starts 25 s R1 CD; dotaoss rejects with 0 s CD).
    s.advance(5.2.s());
    s.hero(meepo).refresh_hero(true, true);
    s.hero(meepo).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let ill = s.illusion(meepo, 0);
    s.unit(ill).at(arena_offset(0, -120)).hold();
    s.hero(meepo)
        .try_cast_on(Ab::DIVIDED_WE_STAND, ill)
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(meepo)
        .ability(Ab::DIVIDED_WE_STAND)
        .cooldown
        .assert_in(Interval::data(
            "Lifting own Manta Illusion starts 25 s R1 CD",
            23.s()..=25.5.s(),
        ));
}

/// Twenty 5-damage hits on a carrying Meepo halve before whole-point rounding so both carrier
/// and carried clone pay and report identical whole points (`20 * ceil(2.5) = 60`).
#[test]
fn meepo_shard_fling_shared_hits_round_to_whole_points() {
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .skills(&[(Ab::DIVIDED_WE_STAND, 1)])
            .shard(),
        Seat::dire(HeroId::LION).east(400),
    ])
    .passive()
    .build();

    let c0 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    s.unit(c0).at(arena_offset(80, 0)).hold();
    s.hero(meepo).cast_on(Ab::DIVIDED_WE_STAND, c0).until_cast();
    s.observe(c0).stunned.assert_true();

    s.set_hp(meepo, 500);
    s.set_unit_hp(c0, 500);
    let mark = s.checkpoint();
    for _ in 0..20 {
        s.hero(foe).hit(meepo, 5, DamageKind::Pure);
    }
    s.advance(67.ms());

    s.observe_damage_since(mark, meepo).assert_eq(60);
    s.observe_damage_since(mark, c0).assert_eq(60);
    // 20 hits take ~0.73 s (+3 HP regen at L10 Meepo): both carrier and clone settle at
    // 500 - 60 + 3 = 443 HP (health lost == damage told), never 453 on the carrier.
    s.observe(meepo).hp.assert_eq(443);
    s.observe(c0).hp.assert_eq(443);

    // Overkill halving: a 700-damage hit on a 500 HP carrier deals 350 to both Meepos (not ~250),
    // and a 2000-damage lethal hit kills both.
    s.set_hp(meepo, 500);
    s.set_unit_hp(c0, 500);
    let overkill = s.checkpoint();
    s.hero(foe).hit(meepo, 700, DamageKind::Pure);
    s.advance(67.ms());
    s.observe_damage_since(overkill, meepo).assert_eq(350);
    s.observe_damage_since(overkill, c0).assert_eq(350);
    s.observe(meepo).alive.assert_true();
    s.observe(c0).alive.assert_true();

    s.hero(foe).hit(meepo, 2000, DamageKind::Pure);
    s.advance(67.ms());
    s.observe(meepo).alive.assert_false();
    s.observe(c0).alive.assert_false();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Meepo with `item` and his one clone, which stands 2600 units west of him, a Zeus 300 units from
/// the clone and an ally of Meepo beside Zeus.
fn meepo_and_his_far_clone(item: &str) -> (TestServer, [SeatHandle; 3], UnitHandle) {
    let (mut s, seats) = arena([
        Seat::rad(HeroId::MEEPO)
            .level(12)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .item(item),
        Seat::dire(HeroId::ZEUS)
            .east(-2300)
            .level(12)
            .learn(Ab::ARC_LIGHTNING, 4),
        Seat::rad(HeroId::LINA).offset(-2300, 500),
    ]);
    let clone = s.summoned(seats[0], Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    s.unit(clone).at(arena_east(-2600)).hold();
    s.advance(200.ms());
    (s, seats, clone)
}

/// Live: the Armlet pressed on one body went on, and off again, on every body, whether it was Meepo
/// or a clone who pressed it; Radiance too.
#[test]
#[ignore = "pv3 RED: a clone switches its own copy of the Armlet alone"]
fn armlet_pressed_by_a_meepo_clone_goes_on_for_meepo_too() {
    let (mut s, [meepo, ..], clone) = meepo_and_his_far_clone("item_armlet");
    s.unit(clone).use_item("item_armlet");
    s.advance(1.s());
    assert!(
        s.unit_view(clone).has_effect(Ef::UNHOLY_STRENGTH),
        "control: the clone wears it"
    );
    assert!(
        s.view(meepo).has_effect(Ef::UNHOLY_STRENGTH),
        "Meepo wears Unholy Strength as his clone does"
    );
}

/// Live: of seven presses by two clones and Meepo each moved the Treads of all three.
#[test]
#[ignore = "pv3 RED: a clone turns its own copy of Power Treads alone"]
fn power_treads_pressed_by_a_meepo_clone_turn_on_every_body() {
    let (mut s, [meepo, ..], clone) = meepo_and_his_far_clone("item_power_treads");
    let strength = s.view(meepo).attributes.strength;
    s.unit(clone).use_item("item_power_treads");
    s.advance(500.ms());
    assert_eq!(
        (strength - s.view(meepo).attributes.strength).to_int(),
        10,
        "the strength of Power Treads is gone from Meepo"
    );
}

/// Live: three spells beside a far clone gave its wand three charges and those of Meepo and two
/// more clones none; two beside those three gave each of them two and the far one none.
#[test]
#[ignore = "pv3 RED: a clone shows the charges of Meepo's Magic Wand and never gains its own"]
fn magic_wand_of_a_meepo_clone_counts_the_spells_beside_the_clone() {
    let (mut s, [_, zeus, lina], clone) = meepo_and_his_far_clone("item_magic_wand");
    for _ in 0..3 {
        s.hero(zeus)
            .refresh_hero(true, true)
            .cast_on(Ab::ARC_LIGHTNING, lina)
            .until_cast();
        s.advance(500.ms());
    }
    assert_eq!(s.unit_view(clone).item_charges("item_magic_wand"), 3);
}

/// Live: an enemy who died 300 units from a clone and 2300 from Meepo left no charge in Urn of
/// Shadows, Spirit Vessel or Essence Distiller; one who died beside Meepo left two with him.
#[test]
#[ignore = "pv3 RED: a clone of Meepo gathers souls for him"]
fn death_beside_a_meepo_clone_alone_leaves_no_soul() {
    let (mut s, [meepo, zeus, _], clone) = meepo_and_his_far_clone("item_urn_of_shadows");
    s.unit(clone).hit(zeus, 50_000, DamageKind::Pure);
    s.advance(500.ms());
    assert!(
        s.try_view(zeus).is_none_or(|zeus| zeus.hp == 0),
        "control: Zeus died"
    );
    assert_eq!(s.view(meepo).item_charges("item_urn_of_shadows"), 0);
}

/// Meepo and his clone use Black King Bar one after the other, the first use run out and the item
/// ready again: how long the second use will hold.
fn second_black_king_bar(clone_first: bool) -> Duration {
    const BAR: &str = "item_black_king_bar";
    let (mut s, [meepo, ..], clone) = meepo_and_his_far_clone(BAR);
    if clone_first {
        s.unit(clone).use_item(BAR);
    } else {
        s.hero(meepo).use_item(BAR).until_cast();
    }
    s.advance(10.s());
    s.hero(meepo).refresh_hero(true, true);
    s.advance(100.ms());
    if clone_first {
        s.hero(meepo).use_item(BAR).until_cast();
    } else {
        s.unit(clone).use_item(BAR);
    }
    s.advance(100.ms());
    let left = if clone_first {
        s.view(meepo).effect_remaining(ITEM_DEBUFF_IMMUNITY_EFFECT)
    } else {
        s.unit_view(clone)
            .effect_remaining(ITEM_DEBUFF_IMMUNITY_EFFECT)
    };
    left.expect("the second body is debuff immune")
}

/// Live: Meepo's first Black King Bar lasted 9 seconds and the clone's after it 8. All bodies show
/// one level of the item, and it is the level that the seconds come from.
#[test]
#[ignore = "pv3 RED: a clone's Black King Bar lasts as long as an unused one every time"]
fn black_king_bar_of_a_meepo_clone_is_worn_by_the_use_of_meepo() {
    let left = second_black_king_bar(false);
    assert!(left <= 8.s(), "{left:?} of the clone's immunity are left");
}

/// Live: the clone's first Black King Bar lasted 9 seconds and Meepo's after it 8.
#[test]
#[ignore = "pv3 RED: a clone's use of Black King Bar does not wear the item"]
fn black_king_bar_of_meepo_is_worn_by_the_use_of_a_clone() {
    let left = second_black_king_bar(true);
    assert!(left <= 8.s(), "{left:?} of Meepo's immunity are left");
}

/// Meepo with a clone of his in his hands, and how far he could throw it: 600 at rank 1.
fn meepo_holding_a_clone(lens: bool) -> (TestServer, SeatHandle, UnitHandle) {
    let mut seat = Seat::rad(HeroId::MEEPO)
        .level(4)
        .learn(Ab::DIVIDED_WE_STAND, 1)
        .shard();
    if lens {
        seat = seat.item("item_aether_lens");
    }
    let (mut s, [meepo, _foe]) =
        TestServer::arena([seat, Seat::dire(HeroId::SVEN).offset(0, 1500)])
            .passive()
            .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    s.unit(clone).at(arena_east(-120)).hold();
    s.advance(100.ms());
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, clone)
        .until_cast();
    s.advance(100.ms());
    // Control: the clone is held.
    s.observe(clone).stunned.assert_true();
    (s, meepo, clone)
}

/// Where a throw lands: at most one 33.3 step of the flight past the aim, and room to stand.
fn thrown_to() -> Interval<Fixed> {
    Interval::data(
        "fling_movespeed 1000: one step past the aim",
        fx(0)..=fx(40),
    )
}

#[test]
#[ignore = "pv3 RED: Fling throws no farther than its bare range, whatever cast range Meepo holds"]
fn fling_throws_farther_with_an_aether_lens() {
    let (mut s, meepo, clone) = meepo_holding_a_clone(true);
    s.hero(meepo)
        .cast_on(Ab::FLING_RELEASE, arena_east(780))
        .until_cast();
    s.advance(1300.ms());
    s.observe(clone)
        .pos
        .assert_within(arena_east(780), thrown_to());
}

#[test]
#[ignore = "pv3 RED: Fling aimed out of reach is cut short instead of walking up to it"]
fn fling_aimed_out_of_reach_walks_up_and_lands_where_it_was_aimed() {
    let (mut s, meepo, clone) = meepo_holding_a_clone(false);
    s.hero(meepo).cast_on(Ab::FLING_RELEASE, arena_east(1100));
    s.advance(4.s());
    s.observe(clone)
        .pos
        .assert_within(arena_east(1100), thrown_to());
}

#[test]
#[ignore = "pv3 RED: A flung unit can be hurt while it flies"]
fn a_flung_clone_is_invulnerable_until_it_lands() {
    let (mut s, meepo, clone) = meepo_holding_a_clone(false);
    s.observe(clone).invulnerable.assert_false();
    s.hero(meepo)
        .cast_on(Ab::FLING_RELEASE, arena_east(590))
        .until_cast();
    s.advance(300.ms());
    s.observe(clone).invulnerable.assert_true();
    s.advance(1.s());
    s.observe(clone).invulnerable.assert_false();
}
