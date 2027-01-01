//! Oracle R (`oracle_false_promise`) tests: rank sweep, talents (L10L +8 armor, L20R -20s CD,
//! L25L +1.5s duration), Strong Dispel, 2x heal amp & Holy Locket, Shallow Grave, Manta/Astral
//! banish delay, non-lethal Purifying Flames, Ice Blast, Borrowed Time + Reaper's Scythe,
//! Axe Culling Blade execute, BKB/invulnerable/creep targeting, Refresher recast, and barriers.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, StatusFlags, Team, fixed,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::{duel, lina_foe, oracle_base, sven_ally, trio};

#[test]
fn false_promise_rank_sweep_duration_range_cooldown_and_mana() {
    // Ranks 1..3: duration 7.0/8.5/10.0s, range 800/850/900, CD 110/85/60s, mana 125/175/225.
    let expected: [(u8, u64, u64, i32, i32); 3] = [
        (1, 7_000, 110_000, 125, 800),
        (2, 8_500, 85_000, 175, 850),
        (3, 10_000, 60_000, 225, 900),
    ];
    for (rank, dur_ms, cd_ms, mana_cost, range) in expected {
        let (mut s, [oracle, ally, _]) = trio(
            oracle_base(18).learn(Ab::FALSE_PROMISE, rank),
            sven_ally(range + 80),
            lina_foe(1500),
        );
        // Out of rank cast range while rooted -> fails.
        s.hero(oracle).root_self(2.s());
        s.hero(oracle)
            .try_cast_on(Ab::FALSE_PROMISE, ally)
            .allow_rejected();
        s.advance(400.ms());
        s.observe(ally)
            .has_effect(Ef::ORACLE_FALSE_PROMISE)
            .assert_false();
        s.hero(oracle).stop();
        s.advance(1700.ms());

        // Inside rank cast range -> casts with exact mana, CD, and duration.
        s.hero(ally).at(arena_east(range - 40));
        s.hero(oracle).set_vitals(None, Some(400));
        s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
        s.observe(oracle).mana.assert_in(Interval::data(
            "False Promise rank mana",
            (400 - mana_cost - 2)..=(400 - mana_cost + 3),
        ));
        s.observe(oracle)
            .ability(Ab::FALSE_PROMISE)
            .cooldown
            .assert_in(Interval::data(
                "False Promise rank CD",
                (cd_ms - 200).ms()..=cd_ms.ms(),
            ));
        s.observe(ally)
            .has_effect(Ef::ORACLE_FALSE_PROMISE)
            .assert_true();
        s.advance((dur_ms - 300).ms());
        s.observe(ally)
            .has_effect(Ef::ORACLE_FALSE_PROMISE)
            .assert_true();
        s.advance(600.ms());
        s.observe(ally)
            .has_effect(Ef::ORACLE_FALSE_PROMISE)
            .assert_false();
    }
}

#[test]
fn false_promise_talents_l10l_armor_l20r_cd_and_l25l_duration() {
    // L10L (special_bonus_unique_oracle_9): +8 armor (L1 Sven exact 3 -> 11).
    // L20R (special_bonus_unique_oracle_6): -20s CD (60 -> 40s at L3).
    // L25L (special_bonus_unique_oracle): +1.5s duration (10.0 -> 11.5s at L3).
    let (mut s, [oracle, ally, _]) = trio(
        oracle_base(25).learn(Ab::FALSE_PROMISE, 3),
        sven_ally(250),
        lina_foe(600),
    );
    s.hero(oracle)
        .talent("special_bonus_unique_oracle_9")
        .talent("special_bonus_unique_oracle_6")
        .talent("special_bonus_unique_oracle");

    s.observe(ally).armor.assert_eq(fixed!(3));
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.observe(ally).armor.assert_eq(fixed!(11));
    s.observe(oracle)
        .ability(Ab::FALSE_PROMISE)
        .cooldown
        .assert_in(Interval::data(
            "60s - 20s = 40s CD",
            39800.ms()..=40000.ms(),
        ));

    // Still active at 11.1s, expired by 11.8s.
    s.advance(11100.ms());
    s.observe(ally)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();
    s.advance(700.ms());
    s.observe(ally)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_false();
    s.observe(ally).armor.assert_eq(fixed!(3));
}

#[test]
fn false_promise_strong_dispels_doubles_healing_and_kills_on_net_lethal() {
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(18).learn(Ab::FALSE_PROMISE, 1),
        sven_ally(250).item("item_mekansm"),
        lina_foe(400),
    );

    // 1) Strong Dispel removes stun on cast; 450 pure dmg vs 250 Mekansm (2x = 500) -> net heal.
    s.hero(foe).stun(ally, 4.s());
    s.observe(ally).stunned.assert_true();
    s.hero(ally).set_vitals(Some(300), None);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.observe(ally).stunned.assert_false();
    s.observe(ally)
        .hp
        .assert_in(Interval::data("frozen at ~300", 299..=305));

    s.hero(foe).damage_on(ally, 450, DamageKind::Pure);
    s.observe(ally).alive.assert_true();
    s.observe(ally)
        .hp
        .assert_in(Interval::data("still frozen", 299..=305));
    s.hero(ally).use_item("item_mekansm").until_cast();
    s.observe(ally)
        .hp
        .assert_in(Interval::data("heal frozen too", 299..=305));

    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 9.s());
    s.observe(ally).alive.assert_true();
    // 302 HP at cast + (500 - 450) + 78 banked double-regen = 430 (matches live replay).
    s.observe(ally).hp.assert_eq(430);

    // 2) Lethal net damage (1600 pure, 0 heal) kills ally on expiry.
    s.hero(oracle).refresh();
    s.hero(ally).set_vitals(Some(250), None);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe)
        .damage_on(ally, 800, DamageKind::Pure)
        .damage_on(ally, 800, DamageKind::Pure);
    s.observe(ally).alive.assert_true();
    s.wait_for_death(ally, 9.s());
    s.observe(ally).alive.assert_false();
}

#[test]
fn false_promise_settlement_amplified_by_oracles_holy_locket() {
    // Oracle holding Holy Locket (+10% outgoing heal amp) amplifies settled False Promise heal.
    // Omniknight L4 Purification (360 heal) during False Promise -> 720 base * 1.10 = 792 (+ regen).
    let (mut s, [oracle, omni, sven, _]) = TestServer::arena([
        oracle_base(18)
            .learn(Ab::FALSE_PROMISE, 1)
            .item("item_holy_locket"),
        Seat::rad(HeroId::OMNIKNIGHT)
            .east(150)
            .level(18)
            .learn(Ab::PURIFICATION, 4)
            .disarmed(),
        Seat::rad(HeroId::SVEN).east(250).level(18).disarmed(),
        lina_foe(900),
    ])
    .passive()
    .build();

    s.hero(sven).set_vitals(Some(500), None);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, sven).until_cast();
    s.hero(omni).cast_on(Ab::PURIFICATION, sven).until_cast();
    s.wait_for_effect_end(sven, Ef::ORACLE_FALSE_PROMISE, 9.s());
    s.observe(sven)
        .hp
        .assert_in(Interval::data("~1238 and 10% more healing", 1302..=1304));
}

#[test]
fn false_promise_shallow_grave_saves_at_one_hp() {
    let (mut s, [oracle, ally, dazzle, foe]) = TestServer::arena([
        oracle_base(8).learn(Ab::FALSE_PROMISE, 1),
        sven_ally(250),
        Seat::rad(HeroId::DAZZLE)
            .east(150)
            .level(7)
            .learn(Ab::SHALLOW_GRAVE, 4)
            .no_auto_attack(),
        lina_foe(1500),
    ])
    .passive()
    .build();

    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe)
        .damage_on(ally, 800, DamageKind::Pure)
        .damage_on(ally, 800, DamageKind::Pure);
    s.advance(6.s());
    s.hero(dazzle).cast_on(Ab::SHALLOW_GRAVE, ally).until_cast();
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 3.s());
    s.observe(ally).alive.assert_true();
    s.observe(ally).hp.assert_eq(1);
}

#[test]
fn false_promise_manta_and_astral_banish_delay_settlement() {
    // 1) Manta banish delays lethal False Promise settlement until banish completes.
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(8).learn(Ab::FALSE_PROMISE, 1),
        sven_ally(250).item(ItemId::MANTA),
        lina_foe(1500),
    );
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe)
        .damage_on(ally, 800, DamageKind::Pure)
        .damage_on(ally, 800, DamageKind::Pure);
    s.advance(6880.ms());
    s.hero(ally).use_item(ItemId::MANTA).until_cast();
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 2.s());
    s.wait_for_death(ally, 2.s());
    s.observe(ally).alive.assert_false();

    // 2) Astral Imprisonment delays non-lethal settlement until Astral ends.
    let (mut s2, [oracle2, od, foe2]) = trio(
        oracle_base(13).learn(Ab::FALSE_PROMISE, 2),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .east(250)
            .level(13)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4)
            .disarmed(),
        lina_foe(1500),
    );
    s2.hero(od).set_vitals(Some(900), None);
    s2.hero(oracle2).cast_on(Ab::FALSE_PROMISE, od).until_cast();
    s2.hero(foe2).damage_on(od, 500, DamageKind::Pure);
    s2.advance(7600.ms());
    s2.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, od)
        .until_effect(od, Ef::ASTRAL_IMPRISONMENT_PRISON);
    s2.wait_for_effect_end(od, Ef::ORACLE_FALSE_PROMISE, 3.s());
    // Still at ~900 HP while banished inside Astral.
    s2.observe(od).hp.assert_eq(902);
    s2.wait_for_effect_end(od, Ef::ASTRAL_IMPRISONMENT_PRISON, 5.s());
    s2.advance(200.ms());
    s2.observe(od)
        .hp
        .assert_in(Interval::data("900 - 500 and the banked regen", 510..=514));
}

/// Live Dota 7.42a (build 7029): when False Promise's timer runs out inside a banish (here OD's own
/// Astral Imprisonment), the settlement waits for the banish to end and OD's HP stays frozen until
/// then: 901 at the timer's end and still 901 two seconds later, then 514 once settled. Without
/// False Promise, OD regenerates inside Astral (501 -> 520 over 3s at 500 HP).
#[test]
fn false_promise_keeps_hp_frozen_while_banish_delays_settlement() {
    let (mut s, [oracle, od, foe]) = trio(
        oracle_base(13).learn(Ab::FALSE_PROMISE, 2),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .east(250)
            .level(13)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4)
            .disarmed(),
        lina_foe(1500),
    );
    s.hero(od).set_vitals(Some(900), None);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, od).until_cast();
    s.hero(foe).damage_on(od, 500, DamageKind::Pure);
    s.advance(7600.ms());
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, od)
        .until_effect(od, Ef::ASTRAL_IMPRISONMENT_PRISON);
    s.wait_for_effect_end(od, Ef::ORACLE_FALSE_PROMISE, 3.s());
    s.observe(od)
        .hp
        .assert_in(Interval::data("frozen at timer end", 901..=902));
    s.advance(2.s());
    s.observe(od)
        .hp
        .assert_in(Interval::data("still frozen inside Astral", 901..=902));
}

#[test]
fn false_promise_delayed_allied_purifying_flames_remains_non_lethal() {
    // Allied Purifying Flames damage (with HoT stripped by Nullifier) must NOT kill on False Promise expiry.
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(12).skills(&[(Ab::PURIFYING_FLAMES, 4), (Ab::FALSE_PROMISE, 2)]),
        sven_ally(250),
        lina_foe(400).item("item_nullifier"),
    );
    s.hero(ally).set_vitals(Some(100), None);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.hero(foe).use_item_on("item_nullifier", ally).until_hit();
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 10.s());
    s.observe(ally).alive.assert_true();
    s.observe(ally)
        .hp
        .assert_in(Interval::data("spared at 1..=80 HP", 1..=80));
}

#[test]
fn false_promise_ice_blast_blocks_banked_healing() {
    let (mut s, [oracle, aa]) = duel(
        oracle_base(8)
            .learn(Ab::FALSE_PROMISE, 1)
            .item("item_mekansm"),
        Seat::dire(HeroId::ANCIENT_APPARITION)
            .east(400)
            .level(6)
            .learn(Ab::ICE_BLAST, 1)
            .disarmed(),
    );
    s.hero(oracle).set_vitals(Some(300), None);
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, oracle)
        .until_cast();
    s.hero(oracle).use_item("item_mekansm").until_cast();
    s.advance(4500.ms());
    s.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s.advance(150.ms());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.wait_effect(oracle, Ef::ICE_BLAST);
    s.wait_for_effect_end(oracle, Ef::ORACLE_FALSE_PROMISE, 4.s());
    // Ice Blast blocks all banked Mekansm healing so HP does not rise above 300.
    s.observe(oracle).hp.assert_eq(295);
}

#[test]
fn false_promise_borrowed_time_reapers_scythe_banks_heal_and_sets_aeon_off() {
    let (mut s, [oracle, abaddon, necro]) = TestServer::arena([
        oracle_base(8).learn(Ab::FALSE_PROMISE, 1),
        Seat::rad(HeroId::ABADDON)
            .east(250)
            .level(18)
            .learn(Ab::BORROWED_TIME, 3)
            .item(ItemId::AEON_DISK)
            .disarmed(),
        Seat::dire(HeroId::NECROPHOS)
            .east(400)
            .level(6)
            .learn(Ab::REAPERS_SCYTHE, 1)
            .disarmed(),
    ])
    .passive()
    .build();

    // Dota puts a new Aeon Disk on a 6s cooldown.
    s.hero(abaddon).refresh_hero(true, true);
    s.hero(abaddon).set_vitals(Some(500), None);
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, abaddon)
        .until_cast();
    s.hero(abaddon).cast(Ab::BORROWED_TIME).until_cast();
    s.hero(necro)
        .cast_on(Ab::REAPERS_SCYTHE, abaddon)
        .until_cast();
    s.advance(2500.ms());
    // Aeon Disk goes off all the same (live 7029: 104.7s of its 105s left), and HP stays frozen.
    s.observe(abaddon)
        .item(ItemId::AEON_DISK)
        .cooldown
        .assert_in(Interval::data(
            "Aeon Disk goes off under Borrowed Time and False Promise",
            100.s()..=105.s(),
        ));
    s.observe(abaddon)
        .hp
        .assert_in(Interval::data("frozen at ~500", 495..=508));

    s.wait_for_effect_end(abaddon, Ef::ORACLE_FALSE_PROMISE, 6.s());
    s.observe(abaddon).alive.assert_true();
    s.observe(abaddon).hp.assert_eq(1750);
}

#[test]
fn false_promise_axe_culling_blade_executes_immediately() {
    let (mut s, [oracle, ally, axe]) = TestServer::arena([
        oracle_base(18).learn(Ab::FALSE_PROMISE, 3),
        sven_ally(250),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(18)
            .learn(Ab::CULLING_BLADE, 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(ally).set_vitals(Some(150), None);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(axe).cast_on(Ab::CULLING_BLADE, ally).until_cast();
    s.observe(ally).alive.assert_false();
}

#[test]
fn false_promise_pierces_ally_bkb_and_rejects_invulnerable_enemy_and_creeps() {
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(18).learn(Ab::FALSE_PROMISE, 3),
        sven_ally(250).items(["item_cyclone", "item_black_king_bar"]),
        lina_foe(400),
    );
    // Rejects enemy hero.
    s.hero(oracle)
        .try_cast_on(Ab::FALSE_PROMISE, foe)
        .expect_any_rejected();

    // Rejects allied creep.
    let creep = s.spawn_demo_melee_creep(oracle, Team::Radiant, arena_offset(0, 150));
    s.advance(100.ms());
    s.hero(oracle)
        .try_cast_on(Ab::FALSE_PROMISE, creep)
        .expect_any_rejected();

    // Rejects Cycloned (invulnerable) ally.
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.wait_status(ally, StatusFlags::INVULNERABLE);
    s.hero(oracle)
        .try_cast_on(Ab::FALSE_PROMISE, ally)
        .expect_any_rejected();
    s.wait_status_end(ally, StatusFlags::INVULNERABLE);

    // Pierces ally BKB!
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.observe(ally)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();
}

#[test]
fn false_promise_undispellable_persists_if_oracle_dies_and_refresher_recast() {
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(18)
            .learn(Ab::FALSE_PROMISE, 1)
            .item("item_refresher"),
        sven_ally(250).item("item_vitality_booster"), // 930 HP
        lina_foe(400).item("item_nullifier"),
    );

    s.hero(ally).set_vitals(Some(900), None);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    // Nullifier cannot dispel False Promise.
    s.hero(foe).use_item_on("item_nullifier", ally).until_hit();
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();

    // Bank 500 pure damage, wait 4s, Refresher recast False Promise: refreshes duration without settling early!
    s.hero(foe).damage_on(ally, 500, DamageKind::Pure);
    s.advance(4.s());
    s.hero(oracle).use_item("item_refresher").until_cast();
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.observe(ally)
        .hp
        .assert_in(Interval::data("did not settle early", 895..=908));

    // Kill Oracle while False Promise is active: still lasts full 7s from recast and settles the 500 dmg!
    s.hero(oracle).suicide();
    s.observe(oracle).alive.assert_false();
    s.advance(4.s());
    s.observe(ally)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 5.s());
    s.observe(ally).alive.assert_true();
    // 900 - 500 + banked double-regen: 475 on live Dota 7029.
    s.observe(ally).hp.assert_eq(475);
}

#[test]
fn false_promise_pipe_barrier_absorbs_magic_damage_before_banking() {
    // Pipe of Insight grants 425 magic barrier; a 360-dmg magic hit (263 post-MR on L1 Sven)
    // is fully absorbed by the barrier so False Promise banks 0 damage.
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(18).learn(Ab::FALSE_PROMISE, 1),
        sven_ally(250).item("item_pipe"),
        lina_foe(400),
    );
    s.hero(ally).set_vitals(Some(400), None);
    s.hero(ally).use_item("item_pipe").until_cast();
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe).damage_on(ally, 360, DamageKind::Magical);
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 9.s());
    // 0 damage banked -> banked regen lifts HP to 646 (live Dota 7029), never down to ~137.
    s.observe(ally).hp.assert_eq(646);
}

#[test]
fn false_promise_l10l_bonus_armor_reduces_banked_physical_damage() {
    // L1 Sven (base 3 armor -> 0.8475 phys mult); with L10L False Promise (+8 armor -> 11 armor ->
    // 1 / (1 + 0.06 * 11) = 0.6024 phys mult).
    // 500 physical damage: at 3 armor = 423.7 (500 - 424 + ~34 regen = ~110),
    // at 11 armor = 301.2 (500 - 301 + ~34 regen = ~233 -> strictly > 200).
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(18).learn(Ab::FALSE_PROMISE, 1),
        sven_ally(250).item("item_vitality_booster"),
        lina_foe(400),
    );
    s.hero(oracle).talent("special_bonus_unique_oracle_9");
    s.hero(ally).set_vitals(Some(500), None);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(foe).damage_on(ally, 500, DamageKind::Physical);
    s.wait_for_effect_end(ally, Ef::ORACLE_FALSE_PROMISE, 9.s());
    s.observe(ally).alive.assert_true();
    s.observe(ally)
        .hp
        .assert_in(Interval::data("500 - 301.2 + ~35 banked regen", 220..=255));
}

/// False Promise's ordinary allied-hero filter excludes invulnerable targets.
#[test]
fn skills_dotaoss_bug_false_promise_refuses_an_invulnerable_ally() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [oracle, ally]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(6)
            .learn(Ab::FALSE_PROMISE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN)
            .east(100)
            .item("item_cyclone")
            .passive(),
    ])
    .build();
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.observe(ally).invulnerable.assert_true();
    s.hero(oracle)
        .try_cast_on(Ab::FALSE_PROMISE, ally)
        .allow_rejected();
    s.advance(1.s());
    s.observe(oracle)
        .ability(Ab::FALSE_PROMISE)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn skills_false_promise_defers_lethal_damage_until_expiration() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::DamageKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [oracle, ally, sven]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(6)
            .learn(Ab::FALSE_PROMISE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.set_hp(ally, 100);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.deal_damage(sven, ally, 1000, DamageKind::Pure);
    s.observe(ally).alive.assert_true();
    s.advance(8.s());
    s.observe(ally).alive.assert_false();
}

#[test]
fn false_promise_euls_cyclone_defers_settlement_until_landing() {
    // Live Dota 7029: False Promise defers settlement while the target is invulnerable in Eul's
    // Scepter Cyclone, settling and killing the target as soon as Cyclone lands.
    let (mut s, [oracle, ally, ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(18)
            .learn(Ab::FALSE_PROMISE, 1)
            .item("item_refresher")
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .item("item_cyclone")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .offset(200, 150)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA).east(500).passive(),
    ])
    .build();

    s.hero(ally).set_vitals(Some(300), None);
    s.hero(ctrl).set_vitals(Some(300), None);
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.hero(oracle).use_item("item_refresher").until_cast();
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ctrl).until_cast();
    s.hero(foe).damage_on(ally, 900, DamageKind::Pure);
    s.hero(foe).damage_on(ctrl, 900, DamageKind::Pure);

    // At 5.7s into the 7.0s False Promise, ally self-casts Eul's Cyclone (2.5s -> lands ~8.2s).
    s.advance(5.7.s());
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    // Advance to 7.4s (past 7.0s False Promise expiry, still mid-Cyclone):
    // Positive control: non-cycloned ctrl has settled and died; cycloned ally is still alive & invulnerable!
    s.advance(1.7.s());
    s.observe(ctrl).alive.assert_false();
    s.observe(ally).alive.assert_true();
    s.observe(ally).invulnerable.assert_true();

    // Wait for Cyclone to land (~1.2s more): False Promise settles immediately and kills ally.
    s.advance(1.4.s());
    s.observe(ally).invulnerable.assert_false();
    s.observe(ally).alive.assert_false();
}

/// False Promise delays all damage its bearer takes, Heartstopper Aura's too.
#[test]
#[ignore = "pv3 RED: Heartstopper Aura wears a hero down through False Promise"]
fn false_promise_delays_heartstopper_aura() {
    let (mut s, [necro, foe, oracle]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(20)
            .learn(Ab::HEARTSTOPPER_AURA, 4),
        Seat::dire(HeroId::AXE).east(1500).level(20),
        Seat::dire(HeroId::ORACLE)
            .east(1700)
            .level(20)
            .learn(Ab::FALSE_PROMISE, 3),
    ])
    .passive()
    .build();
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, foe)
        .until_effect(foe, Ef::ORACLE_FALSE_PROMISE);
    s.hero(necro).at(arena_east(1200)).hold();
    s.hero(foe).set_vitals(Some(1000), None);
    s.advance(3.s());
    s.observe(foe).hp.assert_eq(1000);
}

/// Level 20 Sven at 1000 health under a rank 3 False Promise, holding `item`.
fn promised_sven(item: &str) -> (TestServer, SeatHandle) {
    let (mut s, [oracle, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(20)
            .learn(Ab::FALSE_PROMISE, 3),
        Seat::rad(HeroId::SVEN).east(300).level(20).item(item),
        Seat::dire(HeroId::LION).east(1600).level(20),
    ])
    .passive()
    .build();
    s.hero(ally).set_vitals(Some(1000), Some(100));
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    (s, ally)
}

/// The 170 health Soul Ring takes is delayed like any other loss, and settled as the Promise ends.
#[test]
#[ignore = "pv3 RED: a health cost is paid at once under False Promise"]
fn false_promise_delays_the_health_soul_ring_takes() {
    let (mut s, ally) = promised_sven("item_soul_ring");
    let before = s.observe(ally).hp;
    s.hero(ally).use_item("item_soul_ring").until_cast();
    s.advance(200.ms());
    (before - s.observe(ally).hp).assert_eq(0);
}

/// Fire Spirits costs 20 % of the current health: none of it is gone while the Promise lasts.
#[test]
#[ignore = "pv3 RED: a health cost is paid at once under False Promise"]
fn false_promise_delays_the_health_cost_of_fire_spirits() {
    let (mut s, [oracle, phoenix, _]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(20)
            .learn(Ab::FALSE_PROMISE, 3),
        Seat::rad(HeroId::PHOENIX)
            .east(300)
            .level(20)
            .learn(Ab::FIRE_SPIRITS, 4),
        Seat::dire(HeroId::LION).east(2600).level(20),
    ])
    .passive()
    .build();
    s.hero(phoenix).set_vitals(Some(1000), Some(500));
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, phoenix)
        .until_cast();
    let before = s.observe(phoenix).hp;
    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();
    s.advance(200.ms());
    (before - s.observe(phoenix).hp).assert_eq(0);
}
