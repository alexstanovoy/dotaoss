//! Section F: R — Flaming Lasso (`batrider_flaming_lasso`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{axe_l1_magic, bat_passive_vs_axe};
use dotaoss_scenarios::helpers::ab_key;
use dotaoss_scenarios::helpers::fx;
use dotaoss_testkit::SeatHandle;

#[test]
fn flaming_lasso_rank_sweep_mana_cd_duration_and_statuses() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 125 / 150 / 175, CD = 90 / 75 / 60s, cast_point = 0.3s, cast_range = 200.
    // Duration = 2.25 / 2.75 / 3.25s.
    // Victim is stunned + phased; Batrider has FLAMING_LASSO_SELF and is disarmed.
    for (rank, mana_cost, cd_s, dur_ms) in [
        (1u8, 125, 90u64, 2250u64),
        (2, 150, 75, 2750),
        (3, 175, 60, 3250),
    ] {
        let (mut s, [bat, axe]) = bat_passive_vs_axe(18, &[(Ab::FLAMING_LASSO, rank)], 150);
        s.hero(bat).set_vitals(None, Some(400));
        s.hero(axe).item(ItemId::HEART);
        s.advance(100.ms());

        s.hero(bat).cast_on(Ab::FLAMING_LASSO, axe).until_cast();

        // Mana spent = mana_cost (plus 0.3s cast-point mana regen ~1..2).
        s.observe(bat).mana.assert_in(Interval::data(
            "400 - mana_cost + 0.3s cast-point regen",
            (400 - mana_cost)..=(400 - mana_cost + 2),
        ));
        s.observe(bat)
            .ability(Ab::FLAMING_LASSO)
            .cooldown
            .assert_in(Interval::data(
                "Flaming Lasso CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Statuses active: victim stunned + phased + FLAMING_LASSO; Batrider disarmed + FLAMING_LASSO_SELF.
        s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_true();
        s.observe(axe).stunned.assert_true();
        s.observe(axe).phased.assert_true();
        s.observe(bat)
            .has_effect(Ef::FLAMING_LASSO_SELF)
            .assert_true();
        s.observe(bat).disarmed.assert_true();

        // Still active 250ms before expiry.
        s.advance(Duration::from_millis(dur_ms - 250));
        s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_true();
        s.observe(axe).stunned.assert_true();

        // Ended 250ms after expiry -> statuses cleared!
        s.advance(500.ms());
        s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_false();
        s.observe(axe).stunned.assert_false();
        s.observe(axe).phased.assert_false();
        s.observe(bat)
            .has_effect(Ef::FLAMING_LASSO_SELF)
            .assert_false();
    }
}

#[test]
fn flaming_lasso_delivers_listed_total_damage_across_all_ranks() {
    // Dota 7.42a build 7029 Valve bug: Flaming Lasso KV lists total damage 125/250/375 across
    // duration 2.25/2.75/3.25s with tick_rate 0.5s, but Dota divides damage by (duration/0.5)
    // and only fires floor(duration/0.5) = 4/5/6 ticks (losing the final 0.25s = 84/170/252 instead
    // of 95/184/277). With L25R (+0.75s -> 4.00s, exact multiple of 0.5s), both engines deliver full 375!
    // dotaoss intentionally delivers the full listed total damage at every rank.
    for (rank, dur_ms, expected_total) in [
        (1u8, 2250u64, 5 * axe_l1_magic(25)),
        (2, 2750, 4 * axe_l1_magic(41) + 2 * axe_l1_magic(43)),
        (3, 3250, 3 * axe_l1_magic(53) + 4 * axe_l1_magic(54)),
    ] {
        let (mut s, [bat, axe]) = bat_passive_vs_axe(18, &[(Ab::FLAMING_LASSO, rank)], 150);
        s.hero(axe).item(ItemId::HEART);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(bat).cast_on(Ab::FLAMING_LASSO, axe).until_cast();
        s.advance(Duration::from_millis(dur_ms + 300));
        s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_false();
        s.observe_damage_since(m, axe)
            .by_ability(Ab::FLAMING_LASSO)
            .expect_dota_bug(
                "dota-742a-7029-flaming-lasso-floor-tick-truncation",
                "Dota 7.42a build 7029 fires only floor(duration/0.5) = 4/5/6 ticks of damage/(duration/0.5), losing the last 0.25s of listed 125/250/375 total damage",
            )
            .assert_eq(expected_total);
    }

    // Control with L25R (+0.75s -> 4.0s, exact multiple of 0.5s = 8 ticks): check total damage on live Dota 7029!
    let (mut s4, [bat4, axe4]) = bat_passive_vs_axe(25, &[(Ab::FLAMING_LASSO, 3)], 150);
    s4.hero(bat4).talent(TalentSlot::of::<7>());
    s4.hero(axe4).item(ItemId::HEART);
    s4.advance(100.ms());
    let m4 = s4.checkpoint();
    s4.hero(bat4).cast_on(Ab::FLAMING_LASSO, axe4).until_cast();
    s4.advance(4.4.s());
    s4.observe(axe4)
        .has_effect(Ef::FLAMING_LASSO)
        .assert_false();
    // 8 ticks dividing 375 raw = 46/47 raw each -> 34/35 post-MR -> sum = 279.
    s4.observe_damage_since(m4, axe4)
        .by_ability(Ab::FLAMING_LASSO)
        .assert_eq(axe_l1_magic(46) + 7 * axe_l1_magic(47));
}

#[test]
fn flaming_lasso_drag_gap_force_staff_and_blink_break_threshold() {
    // 1. Walking EAST along the flat arena line keeps drag_distance = 300u gap behind Batrider.
    let (mut s, [bat, axe]) = bat_passive_vs_axe(18, &[(Ab::FLAMING_LASSO, 3)], 150);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, axe)
        .until_effect(axe, Ef::FLAMING_LASSO);
    s.hero(bat).move_to(arena_east(1200));
    s.advance(2.0.s());
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_true();
    // Batrider walked ~620u east (to ~+620); Axe starts at +150 and is dragged to ~+320 (at least 100u east of +150!).
    s.observe(axe).pos.assert_outside(arena_east(150), fx(120));
    s.observe(axe).pos.assert_within(
        arena_east(320),
        Interval::data("dragged Axe east within 40u of +320", Fixed::ZERO..=fx(40)),
    );

    // 2. Force Staff (600u over 0.4s -> < 425u/tick) drags victim WITHOUT breaking Lasso!
    let (mut s2, [bat2, axe2]) = bat_passive_vs_axe(18, &[(Ab::FLAMING_LASSO, 3)], 150);
    s2.hero(bat2).item(ItemId::FORCE_STAFF);
    s2.hero(axe2).item(ItemId::HEART);
    s2.hero(bat2).face_toward(arena_east(1000));
    s2.advance(100.ms());
    s2.hero(bat2)
        .cast_on(Ab::FLAMING_LASSO, axe2)
        .until_effect(axe2, Ef::FLAMING_LASSO);
    s2.hero(bat2)
        .use_item_on(ItemId::FORCE_STAFF, bat2)
        .until_cast();
    s2.advance(0.6.s());
    s2.observe(axe2).has_effect(Ef::FLAMING_LASSO).assert_true();
    s2.observe(axe2)
        .pos
        .assert_outside(arena_east(150), fx(100));

    // 3. Blink > 425u (`break_distance = 425`) breaks Lasso immediately!
    let (mut s3, [bat3, axe3]) = bat_passive_vs_axe(18, &[(Ab::FLAMING_LASSO, 3)], 150);
    s3.hero(bat3).item("item_blink");
    s3.hero(axe3).item(ItemId::HEART);
    s3.hero(bat3)
        .cast_on(Ab::FLAMING_LASSO, axe3)
        .until_effect(axe3, Ef::FLAMING_LASSO);
    s3.hero(bat3)
        .use_item_on("item_blink", arena_east(700))
        .until_cast();
    s3.advance(0.2.s());
    s3.observe(axe3)
        .has_effect(Ef::FLAMING_LASSO)
        .assert_false();
    s3.observe(axe3).stunned.assert_false();
    s3.observe(bat3)
        .has_effect(Ef::FLAMING_LASSO_SELF)
        .assert_false();

    // 4. Short Blink <= 400u (< 425u break_distance) keeps Lasso AND drags victim!
    let (mut s4, [bat4, axe4]) = bat_passive_vs_axe(18, &[(Ab::FLAMING_LASSO, 3)], 150);
    s4.hero(bat4).item("item_blink");
    s4.hero(axe4).item(ItemId::HEART);
    s4.hero(bat4)
        .cast_on(Ab::FLAMING_LASSO, axe4)
        .until_effect(axe4, Ef::FLAMING_LASSO);
    s4.hero(bat4)
        .use_item_on("item_blink", arena_east(350))
        .until_cast();
    s4.advance(0.2.s());
    s4.observe(axe4).has_effect(Ef::FLAMING_LASSO).assert_true();
    s4.observe(axe4).stunned.assert_true();
}

#[test]
fn flaming_lasso_l25r_duration_talent_and_status_resistance() {
    // 1. L25R TalentSlot::of::<7>() (`special_bonus_unique_batrider_1`, +0.75s): R3 3.25s -> 4.0s!
    let (mut s, [bat, axe]) = bat_passive_vs_axe(25, &[(Ab::FLAMING_LASSO, 3)], 150);
    s.hero(bat).talent(TalentSlot::of::<7>());
    s.hero(axe).item(ItemId::HEART);
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, axe)
        .until_effect(axe, Ef::FLAMING_LASSO);
    s.advance(3.6.s());
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_true();
    s.observe(axe).stunned.assert_true();
    s.advance(0.7.s());
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_false();

    // 2. Status Resistance (Sange & Yasha +16% SR): R3 3.25s * 0.84 = 2.73s!
    let (mut s2, [bat2, axe2]) = bat_passive_vs_axe(18, &[(Ab::FLAMING_LASSO, 3)], 150);
    s2.hero(axe2)
        .item(ItemId::HEART)
        .item("item_sange_and_yasha");
    s2.hero(bat2)
        .cast_on(Ab::FLAMING_LASSO, axe2)
        .until_effect(axe2, Ef::FLAMING_LASSO);
    s2.advance(2.4.s());
    s2.observe(axe2).has_effect(Ef::FLAMING_LASSO).assert_true();
    s2.advance(0.6.s()); // 3.0s > 2.73s (still < base 3.25s)
    s2.observe(axe2)
        .has_effect(Ef::FLAMING_LASSO)
        .assert_false();
}

#[test]
fn flaming_lasso_scepter_secondary_hero_radius_gleipnir_aoe_and_creep_exclusion() {
    // 1. Scepter grabs closest secondary enemy HERO within 650u of PRIMARY (NOT Batrider!),
    //    ignores closer enemy creeps, drags & damages secondary!
    let (mut s, [bat, axe, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3)
            .scepter(),
        Seat::dire(HeroId::AXE).east(180).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(780).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(bat, Team::Dire, offset(ARENA_WEST, 280, 0));
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, axe)
        .until_effect(axe, Ef::FLAMING_LASSO);
    s.observe(sven).has_effect(Ef::FLAMING_LASSO).assert_true();
    s.observe(sven).stunned.assert_true();
    s.observe(creep)
        .has_effect(Ef::FLAMING_LASSO)
        .assert_false();
    s.observe(pudge)
        .has_effect(Ef::FLAMING_LASSO)
        .assert_false();

    s.advance(0.6.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::FLAMING_LASSO)
        .assert_in(Interval::data(
            "Scepter secondary Lasso damage (2 pulses)",
            60..=100,
        ));

    // 2. Gleipnir (+60 AoE) widens grab_radius_scepter from 650u to 710u (`affected_by_aoe_increase = 1`):
    //    secondary at 690u from primary (east(180) + 690 = east(870)) IS grabbed with Gleipnir!
    let (mut s2, [bat2, axe2, sven2]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3)
            .scepter()
            .item("item_gungir"),
        Seat::dire(HeroId::AXE).east(180).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(870).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(bat2)
        .cast_on(Ab::FLAMING_LASSO, axe2)
        .until_effect(axe2, Ef::FLAMING_LASSO);
    s2.observe(sven2)
        .has_effect(Ef::FLAMING_LASSO)
        .assert_true();
}

#[test]
fn flaming_lasso_scepter_secondary_survives_primary_strong_dispel() {
    // Live Dota 7029: strong-dispelling the primary Lasso target keeps the Scepter secondary
    // tethered.
    let (mut s, [bat, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3)
            .scepter(),
        Seat::dire(HeroId::AXE).east(180).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(450).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: both primary and secondary are lassoed, and strong dispel frees primary.
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, axe)
        .until_effect(axe, Ef::FLAMING_LASSO);
    s.observe(sven).has_effect(Ef::FLAMING_LASSO).assert_true();

    s.hero(axe).dispel(true, false);
    s.advance(0.2.s());
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_false();
    // Secondary stays tethered in live Dota 7029!
    s.observe(sven).has_effect(Ef::FLAMING_LASSO).assert_true();
}

#[test]
fn flaming_lasso_bkb_dispels_linkens_and_lotus() {
    // 1. Linken's Sphere blocks Lasso (14s CD, no Scepter secondary grab, Batrider not disarmed).
    let (mut s, [bat, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3)
            .scepter(),
        Seat::dire(HeroId::AXE)
            .east(150)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bat).cast_on(Ab::FLAMING_LASSO, axe).until_cast();
    s.advance(100.ms());
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_false();
    s.observe(sven).has_effect(Ef::FLAMING_LASSO).assert_false();
    s.observe(bat)
        .has_effect(Ef::FLAMING_LASSO_SELF)
        .assert_false();
    s.observe(axe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's 14s CD", 13.5.s()..=14.0.s()));

    // 2. Pierces BKB (stuns & tethers BKB'd enemy!).
    s.hero(bat).refresh_hero(true, true);
    s.hero(axe).item("item_black_king_bar");
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, axe)
        .until_effect(axe, Ef::FLAMING_LASSO);
    s.observe(axe).stunned.assert_true();
    s.observe(sven).has_effect(Ef::FLAMING_LASSO).assert_true();

    // 3. Basic dispel does NOT remove Flaming Lasso; Strong dispel DOES remove it on primary!
    s.hero(axe).dispel(false, false);
    s.advance(100.ms());
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_true();
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_false();

    // 4. Lotus Orb reflects Flaming Lasso onto Batrider!
    let (mut s2, [bat2, axe2]) = bat_passive_vs_axe(18, &[(Ab::FLAMING_LASSO, 3)], 150);
    s2.hero(bat2).item(ItemId::HEART);
    s2.hero(axe2).item(ItemId::HEART).item("item_lotus_orb");
    s2.hero(axe2)
        .use_item_on("item_lotus_orb", axe2)
        .until_cast();
    s2.hero(bat2).cast_on(Ab::FLAMING_LASSO, axe2).until_cast();
    s2.advance(150.ms());
    s2.observe(bat2).has_effect(Ef::FLAMING_LASSO).assert_true();
    s2.observe(bat2).stunned.assert_true();
}

#[test]
fn flaming_lasso_edge_cases_creep_death_recast_force_override_banish_and_napalm() {
    // 1. Puck Phase Shift during 0.3s cast point leaves no tether and no disarm.
    let (mut s, [bat, puck]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3),
        Seat::dire(HeroId::PUCK)
            .east(150)
            .level(7)
            .learn(Ab::PHASE_SHIFT, 4),
    ])
    .passive()
    .build();
    s.hero(bat).cast_on(Ab::FLAMING_LASSO, puck);
    s.advance(50.ms());
    s.hero(puck).cast(Ab::PHASE_SHIFT);
    s.advance(0.6.s());
    s.observe(puck).has_effect(Ef::FLAMING_LASSO).assert_false();
    s.observe(bat)
        .has_effect(Ef::FLAMING_LASSO_SELF)
        .assert_false();

    // 2. Grabs enemy during active Force Staff push (overrides forced movement).
    let (mut s2, [bat2, axe2]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(6)
            .learn(Ab::FLAMING_LASSO, 1)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(380)
            .item(ItemId::FORCE_STAFF)
            .no_auto_attack(),
    ])
    .build();
    s2.hero(axe2).move_to(ARENA_WEST);
    s2.hero(bat2).move_to(arena_east(380));
    s2.advance(200.ms());
    s2.hero(bat2).stop();
    s2.hero(axe2).use_item_on(ItemId::FORCE_STAFF, axe2);
    s2.hero(bat2).cast_on(Ab::FLAMING_LASSO, axe2).until_cast();
    s2.advance(400.ms());
    s2.observe(axe2).has_effect(Ef::FLAMING_LASSO).assert_true();

    // 3. Can target enemy lane creep (`target_types = HERO | BASIC`), Lasso damage ticks trigger
    //    Sticky Napalm, and caster death immediately releases Lasso victim!
    let (mut s3, [bat3, axe3]) =
        bat_passive_vs_axe(18, &[(Ab::STICKY_NAPALM, 4), (Ab::FLAMING_LASSO, 3)], 150);
    s3.hero(axe3).item(ItemId::HEART).item(ItemId::HEART);
    let creep = s3.spawn_demo_melee_creep(bat3, Team::Dire, offset(ARENA_WEST, 0, 150));
    s3.advance(100.ms());
    s3.hero(bat3)
        .cast_on(Ab::FLAMING_LASSO, creep)
        .until_effect(creep, Ef::FLAMING_LASSO);
    s3.observe(creep).stunned.assert_true();
    s3.wait_for_effect_end(creep, Ef::FLAMING_LASSO, 4.s());

    // Sticky Napalm triggers on Lasso damage ticks, and caster death releases victim!
    s3.hero(bat3).refresh_hero(true, true);
    s3.hero(bat3)
        .cast_on(Ab::STICKY_NAPALM, arena_east(150))
        .until_cast();
    s3.advance(100.ms());
    let m_nap = s3.checkpoint();
    s3.hero(bat3)
        .cast_on(Ab::FLAMING_LASSO, axe3)
        .until_effect(axe3, Ef::FLAMING_LASSO);
    s3.advance(0.6.s());
    // 2 Lasso pulses landed -> 2 Napalm procs (2 * 24 raw)!
    s3.observe_damage_since(m_nap, axe3)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(2 * axe_l1_magic(24));

    // Caster death immediately releases Flaming Lasso on Axe!
    s3.hero(bat3).suicide();
    s3.wait_death(bat3);
    s3.advance(100.ms());
    s3.observe(axe3)
        .has_effect(Ef::FLAMING_LASSO)
        .assert_false();
    s3.observe(axe3).stunned.assert_false();
}

#[test]
fn flaming_lasso_recast_keeps_first_target_tethered() {
    // Live Dota 7029: recasting Flaming Lasso (e.g. via Refresher) on a second target keeps the
    // first target lassoed simultaneously!
    let (mut s, [bat, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3),
        Seat::dire(HeroId::AXE).east(150).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).offset(0, 150).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: both targets can be lassoed cleanly.
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, axe)
        .until_effect(axe, Ef::FLAMING_LASSO);
    s.hero(bat).refresh_hero(true, true);
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, sven)
        .until_effect(sven, Ef::FLAMING_LASSO);
    s.observe(sven).has_effect(Ef::FLAMING_LASSO).assert_true();
    // Live Dota 7029: Axe remains lassoed!
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_true();
}

#[test]
fn flaming_lasso_force_staff_on_victim_keeps_lasso_active() {
    // Live Dota 7029: casting Force Staff on a Flaming Lasso victim does NOT cancel Flaming Lasso
    // (victim keeps `modifier_batrider_flaming_lasso`, Batrider keeps `modifier_batrider_flaming_lasso_self`).
    let (mut s, [bat, axe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3)
            .item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::AXE).east(150).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Flaming Lasso holds cleanly before Force Staff.
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, axe)
        .until_effect(axe, Ef::FLAMING_LASSO);
    s.advance(200.ms());
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_true();
    s.observe(bat)
        .has_effect(Ef::FLAMING_LASSO_SELF)
        .assert_true();

    // Cast Force Staff directly on the lassoed victim: Lasso stays active through the push.
    s.hero(bat)
        .use_item_on(ItemId::FORCE_STAFF, axe)
        .until_cast();
    s.advance(500.ms());
    s.observe(axe).has_effect(Ef::FLAMING_LASSO).assert_true();
    s.observe(axe).stunned.assert_true();
    s.observe(bat)
        .has_effect(Ef::FLAMING_LASSO_SELF)
        .assert_true();
}

#[test]
fn flaming_lasso_scepter_primary_death_releases_secondary() {
    // Live Dota 7029: killing the primary Flaming Lasso target also ends the Scepter secondary tether.
    let (mut s, [bat, primary, secondary]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3)
            .scepter()
            .item("item_dagon_5"),
        Seat::dire(HeroId::LION).east(150),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, primary)
        .until_effect(primary, Ef::FLAMING_LASSO);
    s.observe(secondary)
        .has_effect(Ef::FLAMING_LASSO)
        .assert_true();

    // Kill primary with Dagon 5 (800 Magical kills L1 560 HP Lion).
    s.hero(bat)
        .use_item_on("item_dagon_5", primary)
        .until_cast();
    s.wait_death(primary);
    s.advance(150.ms());
    s.observe(secondary)
        .has_effect(Ef::FLAMING_LASSO)
        .assert_false();
    s.observe(bat)
        .has_effect(Ef::FLAMING_LASSO_SELF)
        .assert_false();
}

#[test]
fn sticky_napalm_procs_on_witch_blade_periodic_damage() {
    // Live Dota 7029: Witch Blade periodic Magical ticks are NOT excluded from Sticky Napalm
    // and trigger Sticky Napalm bonus Magical damage on every tick!
    // L1 Batrider (22 INT + 12 Witch Blade = 34 INT -> floor(34*0.75) = 25 raw/tick -> 4 * 18.2 = ~73 on L1 Axe).
    let (mut s, [bat, axe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(7)
            .learn(Ab::STICKY_NAPALM, 4)
            .item("item_witch_blade")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.hero(bat)
        .attack(axe)
        .until_effect(axe, Ef::WITCH_BLADE_SLOW);
    s.hero(bat).hold();
    let m = s.checkpoint();
    s.advance(4.4.s());
    // L7 Batrider: 22 + 6*2.9 + 12 = 51 INT -> floor(51*0.75)=38 raw/tick * 4 * 0.7275 = ~111 (or 4*28=112).
    s.observe_damage_since(m, axe)
        .by_item("item_witch_blade")
        .assert_in(Interval::data("4 Witch Blade ticks on L1 Axe", 104..=120));
    // 4 Witch Blade ticks + 2..3 Smoldering Resin ticks -> 6..7 Sticky Napalm procs * 18 = 108..126!
    s.observe_damage_since(m, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_in(Interval::data(
            "4 Witch Blade + 2..3 Smoldering Resin ticks trigger Sticky Napalm (108..130)",
            100..=135,
        ));
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: Axe stayed in the lasso all through Disruption, was dragged 660 units behind Batrider
/// while hidden, and took no damage of it until the Disruption was over.
#[test]
#[ignore = "pv3 RED: Disruption frees the victim of Flaming Lasso"]
fn flaming_lasso_drags_a_disrupted_victim_on() {
    let (mut s, [bat, foe, demon]) = arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3),
        Seat::dire(HeroId::AXE)
            .east(180)
            .level(18)
            .item("item_heart"),
        Seat::dire(HeroId::SHADOW_DEMON)
            .offset(400, 200)
            .level(7)
            .max_abilities(),
    ]);
    let disruption = ab_key("shadow_demon_disruption");
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, foe)
        .until_effect(foe, Ef::FLAMING_LASSO);
    s.hero(demon).cast_on(disruption, foe).until_cast();
    s.hero(bat).move_to(arena_east(-1500));
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_DISRUPTION)
        .assert_true();
    s.observe(foe).has_effect(Ef::FLAMING_LASSO).assert_true();
    s.observe(bat)
        .has_effect(Ef::FLAMING_LASSO_SELF)
        .assert_true();
}

/// Live: the lasso was off on the tick Nether Swap took its victim away, an enemy's or an ally's,
/// and he stayed where he was put. Glimpse, Reality Rift and X Marks the Spot end it as well.
#[test]
#[ignore = "pv3 RED: Flaming Lasso drags its victim back out of a Nether Swap"]
fn nether_swap_takes_its_victim_out_of_flaming_lasso() {
    let (mut s, [batrider, foe, savior]) = arena([
        Seat::rad(HeroId::BATRIDER)
            .level(20)
            .learn(Ab::FLAMING_LASSO, 3),
        Seat::dire(HeroId::AXE)
            .east(190)
            .level(25)
            .item("item_heart"),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .offset(300, 700)
            .level(25)
            .max_abilities(),
    ]);
    s.hero(batrider)
        .cast_on(Ab::FLAMING_LASSO, foe)
        .until_effect(foe, Ef::FLAMING_LASSO);
    s.hero(savior)
        .cast_on(ab_key("vengefulspirit_nether_swap"), foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::FLAMING_LASSO).assert_false();
}
