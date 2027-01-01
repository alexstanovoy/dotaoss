//! Avalanche and Toss rank sweeps, timelines, talents, Shard, and interactions for Tiny.

use dotaoss_core::NeutralKind;
use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, DemoUnit, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::helpers::fountain;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, ability, arena_east, arena_offset,
};

use super::fx;

fn tiny() -> Seat {
    Seat::rad(HeroId::TINY)
}

fn lina_at(x: i32) -> Seat {
    Seat::dire(HeroId::LINA).east(x)
}

#[test]
fn avalanche_rank_sweep_mana_cd_damage_talents_and_kaya() {
    // R1..R4: mana 105/120/135/150, CD 23/20/17/14s, raw dmg 90/180/270/360.
    // On L1 Lina (0.715 MR): 64.35 / 128.7 / 193.05 / 257.4.
    // L15L (+90 dmg, TalentSlot::of::<2>()): 450 * 0.715 = 321.75.
    // L25R (-8s CD, TalentSlot::of::<7>()): 6s CD.
    // Kaya (+6% spell amp): 450 * 1.06 * 0.715 = 341.05.
    let (mut s, [hero, lina]) = TestServer::arena([
        tiny().level(25),
        lina_at(260).items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L25 Tiny: INT = 19 + 24*2.4 = 76.6 -> 76 -> max_mana = 75 + 12*76 = 987.
    let cases = [
        (105, 23_000u64, 62..=67),
        (120, 20_000, 125..=132),
        (135, 17_000, 189..=197),
        (150, 14_000, 253..=262),
    ];
    for (mana, cd_ms, dmg_range) in cases {
        s.hero(hero)
            .learn(Ab::TINY_AVALANCHE, 1)
            .refresh_hero(true, true);
        s.hero(lina).refresh_hero(true, true);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(hero)
            .cast_on(Ab::TINY_AVALANCHE, arena_east(260))
            .until_cast();
        s.advance(100.ms());
        s.observe(hero)
            .ability(Ab::TINY_AVALANCHE)
            .cooldown
            .assert_in(Interval::data(
                "Avalanche cooldown right after cast",
                Duration::from_millis(cd_ms - 500)..=Duration::from_millis(cd_ms + 100),
            ));
        s.observe(hero).mana.assert_in(Interval::data(
            "Avalanche mana spent from 987",
            (987 - mana - 3)..=(987 - mana + 3),
        ));
        s.advance(1.9.s());
        s.observe_damage_since(mk, lina).assert_in(Interval::data(
            "Avalanche rank total damage on L1 Lina",
            dmg_range,
        ));
    }

    // L15L (+90 dmg) + L25R (-8s CD -> 6s).
    s.hero(hero)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_tal = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, arena_east(260))
        .until_cast();
    s.advance(100.ms());
    s.observe(hero)
        .ability(Ab::TINY_AVALANCHE)
        .cooldown
        .assert_in(Interval::data(
            "L25R Avalanche cooldown 6s",
            Duration::from_millis(5500)..=Duration::from_millis(6100),
        ));
    s.advance(1.9.s());
    s.observe_damage_since(mk_tal, lina)
        .assert_in(Interval::data(
            "L15L R4 Avalanche 450 * 0.715 = 321.75",
            318..=326,
        ));

    // Kaya (+6% spell amp -> 450 * 1.06 * 0.715 = 341.05).
    s.hero(hero).item("item_kaya").refresh_hero(true, true);
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_kaya = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, arena_east(260))
        .until_cast();
    s.advance(2.0.s());
    s.observe_damage_since(mk_kaya, lina)
        .assert_in(Interval::data(
            "L15L R4 Avalanche + Kaya 6% = 341.05",
            337..=345,
        ));
}

#[test]
fn avalanche_five_wave_timeline_boundary_and_l10r_range() {
    // R1 Avalanche: radius 325 (+24 hull = 349), speed 1500, 5 waves @ 0.3s (18 raw = 12.87/wave).
    // Cast at 300u -> travel 0.2s; waves at t=0.2, 0.5, 0.8, 1.1, 1.4s.
    // Inside Lina at 300u hit; outside Lina at 720u (420u from center) untouched.
    // Then learn L10R (+150 cast range -> 750u) and cast at 720u without walking.
    let (mut s, [hero, inside, outside]) = TestServer::arena([
        tiny().level(10).learn(Ab::TINY_AVALANCHE, 1),
        lina_at(300),
        lina_at(720),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, arena_east(300))
        .until_cast();

    s.advance(350.ms());
    s.observe(inside).stunned.assert_true();
    s.observe_damage_since(mk, inside)
        .assert_in(Interval::data("wave 1 R1 Avalanche ~12.87", 11..=15));

    s.advance(600.ms());
    s.observe(inside).stunned.assert_true();
    s.observe_damage_since(mk, inside)
        .assert_in(Interval::data("3 waves R1 Avalanche ~38.6", 39..=39));

    s.advance(950.ms());
    s.observe(inside).stunned.assert_false();
    s.observe_damage_since(mk, inside)
        .assert_in(Interval::data("5 waves R1 Avalanche ~64.35", 62..=67));
    s.observe_damage_since(mk, outside).assert_eq(0);

    // Learn L10R (+150 cast range -> 750u) and cast at outside (720u) from ARENA_WEST.
    s.hero(hero)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    let mk2 = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, arena_east(720))
        .until_cast();
    s.advance(2.1.s());
    s.observe(hero).pos.assert_within(
        ARENA_WEST,
        Interval::data("L10R casts at 720u without walking", fx(0)..=fx(10)),
    );
    s.observe_damage_since(mk2, outside)
        .assert_in(Interval::data("L10R Avalanche hits enemy at 720u", 62..=67));
}

#[test]
fn avalanche_bkb_strong_dispel_tp_cancel_and_no_toss_bonus() {
    // 1. BKB: 40% Magical dmg (R4 360 * 0.715 * 0.4 = 102.96), dormant stun (stunned=false).
    // 2. TP Scroll channel cancelled by Avalanche.
    // 3. Instant Strong Dispel mid-Avalanche clears stun transiently, next wave re-stuns!
    // 4. Tossed enemy takes 1x R4 Avalanche (360) + R1 Toss (90) = 450 * 0.715 = 321.75 (no 2x bonus).
    let (mut s, [hero, lina, anchor]) = TestServer::arena([
        tiny()
            .level(7)
            .skills(&[(Ab::TINY_AVALANCHE, 4), (Ab::TINY_TOSS, 1)]),
        lina_at(260).items([
            "item_black_king_bar",
            "item_tpscroll",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. BKB: 40% dmg, not stunned.
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let mk_bkb = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, arena_east(260))
        .until_cast();
    s.advance(400.ms());
    s.observe(lina).stunned.assert_false();
    s.advance(1.7.s());
    s.observe_damage_since(mk_bkb, lina)
        .assert_in(Interval::data(
            "R4 Avalanche vs BKB 40% Magical (102.96)",
            99..=107,
        ));

    // Wait out BKB (9s total, ~2.2s elapsed -> wait 7.2s).
    s.advance(7.2.s());
    s.hero(hero).refresh_hero(true, true);
    s.hero(lina).refresh_hero(true, true);

    // 2. TP cancel.
    s.hero(lina)
        .use_item_on("item_tpscroll", fountain(Team::Dire));
    s.advance(400.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, arena_east(260))
        .until_cast();
    s.advance(3.2.s());
    s.observe(lina).pos.assert_within(
        arena_east(260),
        Interval::data("Avalanche cancels enemy TP Scroll", fx(0)..=fx(32)),
    );

    // 3. Strong Dispel clears Avalanche stun once outside the rockslide zone.
    s.hero(hero).refresh_hero(true, true);
    s.hero(lina).refresh_hero(true, true);
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, arena_east(260))
        .until_cast();
    s.advance(250.ms());
    s.observe(lina).stunned.assert_true();
    s.hero(lina).at(arena_east(750));
    s.dispel(lina, true, false);
    s.advance(33.ms());
    s.observe(lina).stunned.assert_false();
    s.advance(1.5.s());

    // 4. Tossed Lina takes 1x R4 Avalanche (360) + R1 Toss (90) = 450 * 0.715 = 321.75 (no 2x bonus).
    s.hero(anchor).at(arena_east(180)).refresh_hero(true, true);
    s.hero(lina).at(arena_east(120)).refresh_hero(true, true);
    s.hero(hero).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_air = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, arena_east(150))
        .until_cast();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, anchor)
        .until_effect(lina, Ef::TINY_TOSS);
    s.advance(2.0.s());
    s.observe_damage_since(mk_air, lina)
        .assert_in(Interval::data(
            "Avalanche + Toss deals 1x Avalanche (360+90)*0.715 = 321.75, no 2x Toss bonus",
            317..=326,
        ));
}

#[test]
fn toss_rank_sweep_grow_scaling_airtime_and_kaya() {
    // Toss R1..R4: mana 125, CD 20/17/14/11s, base dmg 90/180/270/360.
    // On L1 Lina (0.715 MR): 64.35 / 128.7 / 193.05 / 257.4.
    // + R3 Grow (+350): R4+Grow3 = 710 * 0.715 = 507.65.
    // + Kaya (+6%): 710 * 1.06 * 0.715 = 538.11.
    // Airtime 1.1s: stunned=true, phased=true at t=0.5s; landed & unstunned at t=1.4s.
    let (mut s, [hero, lina, anchor]) = TestServer::arena([
        tiny().level(18),
        lina_at(120).items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L18 Tiny: INT = 19 + 17*2.4 = 59.8 -> 59 -> max_mana = 75 + 12*59 = 783.
    let cases = [
        (20_000u64, 62..=67),
        (17_000, 126..=132),
        (14_000, 190..=196),
        (11_000, 254..=261),
    ];
    for (cd_ms, dmg_range) in cases {
        s.hero(hero)
            .learn(Ab::TINY_TOSS, 1)
            .refresh_hero(true, true);
        s.hero(lina).at(arena_east(120)).refresh_hero(true, true);
        s.hero(anchor).at(arena_east(500)).refresh_hero(true, true);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(hero)
            .cast_on(Ab::TINY_TOSS, anchor)
            .until_effect(lina, Ef::TINY_TOSS);
        s.advance(100.ms());
        s.observe(hero)
            .ability(Ab::TINY_TOSS)
            .cooldown
            .assert_in(Interval::data(
                "Toss cooldown",
                Duration::from_millis(cd_ms - 500)..=Duration::from_millis(cd_ms + 100),
            ));
        s.observe(hero)
            .mana
            .assert_in(Interval::data("Toss spends 125 mana from 783", 655..=661));
        s.advance(400.ms());
        s.observe(lina).stunned.assert_true();
        s.observe(lina).phased.assert_true();
        s.advance(900.ms());
        s.observe(lina).stunned.assert_false();
        s.observe(lina).pos.assert_within(
            arena_east(500),
            Interval::data("Toss lands Lina at Sven", fx(0)..=fx(64)),
        );
        s.observe_damage_since(mk, lina)
            .assert_in(Interval::data("Toss rank damage on L1 Lina", dmg_range));
    }

    // Grow R3 (+350 -> 710 * 0.715 = 507.65).
    s.hero(hero)
        .learn(Ab::TINY_GROW, 3)
        .refresh_hero(true, true);
    s.hero(lina).at(arena_east(120)).refresh_hero(true, true);
    s.hero(anchor).at(arena_east(500)).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_grow = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, anchor)
        .until_effect(lina, Ef::TINY_TOSS);
    s.advance(1.4.s());
    s.observe_damage_since(mk_grow, lina)
        .assert_in(Interval::data(
            "R4 Toss + R3 Grow = 710 * 0.715 = 507.65",
            503..=512,
        ));

    // Kaya (+6% -> 710 * 1.06 * 0.715 = 538.11).
    s.hero(hero).item("item_kaya").refresh_hero(true, true);
    s.hero(lina).at(arena_east(120)).refresh_hero(true, true);
    s.hero(anchor).at(arena_east(500)).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_kaya = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, anchor)
        .until_effect(lina, Ef::TINY_TOSS);
    s.advance(1.4.s());
    s.observe_damage_since(mk_kaya, lina)
        .assert_in(Interval::data(
            "R4 Toss + R3 Grow + Kaya = 538.11",
            533..=543,
        ));
}

#[test]
fn toss_shard_radius_20pct_bonus_excludes_tossed_and_slow_is_basic_dispellable() {
    // R1 Toss (90) + R1 Grow (+50) = 140 base -> tossed Lina1 takes 140 * 0.715 = 100.1.
    // Shard: radius 400 (vs base 275), +20% landing dmg excluding tossed unit (168 * 0.715 = 120.12),
    // and -35% MS slow (290 * 0.65 = 188.5 MS) for 3s, Basic dispellable!
    let (mut s, [hero, tossed, splash, anchor]) = TestServer::arena([
        tiny()
            .level(7)
            .skills(&[(Ab::TINY_TOSS, 1), (Ab::TINY_GROW, 1)])
            .shard(),
        lina_at(100),
        lina_at(850).item("item_manta"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, anchor)
        .until_effect(tossed, Ef::TINY_TOSS);
    s.advance(1.25.s());

    s.observe_damage_since(mk, tossed).assert_in(Interval::data(
        "tossed Lina takes base 140 * 0.715 = 100.1",
        97..=103,
    ));
    s.observe_damage_since(mk, splash).assert_in(Interval::data(
        "splash Lina at 350u takes +20% Shard 168 * 0.715 = 120.12",
        117..=123,
    ));
    s.observe(tossed).move_speed.assert_in(Interval::data(
        "Shard Toss slow -35% on tossed Lina (188.5 MS)",
        fx(187)..=fx(190),
    ));
    // Splash Lina holds Manta Style (+6% MS -> 290 * (1 + 0.06 - 0.35) = 205.9 MS)!
    s.observe(splash).move_speed.assert_in(Interval::data(
        "Shard Toss slow -35% on splash Lina with Manta +6% (205.9 MS)",
        fx(205)..=fx(207),
    ));

    // Basic dispel (Manta Style) removes Shard slow -> MS returns to 290 * 1.06 = 307.4!
    s.hero(splash).use_item("item_manta").until_cast();
    s.advance(200.ms());
    s.observe(splash).move_speed.assert_ratio(
        3074,
        10,
        "Manta dispel restores 290 * 1.06 = 307.4 MS",
    );

    // Wait out full 3s duration on tossed Lina -> returns to 290 MS.
    s.advance(3.2.s());
    s.observe(tossed).move_speed.assert_eq(fx(290));
}

#[test]
fn toss_shard_slow_requires_grow_learned() {
    // Live Dota 7029: Shard Toss bonus damage (+20% on splash at 350u) works at Grow rank 0
    // (in-test controls passing in both engines: tossed 65, splash 78),
    // but the -35% MS slow is tied to Grow and does NOT apply until Grow is learned (290 MS live vs 188.5 dotaoss).
    let (mut s, [hero, tossed, splash, anchor]) = TestServer::arena([
        tiny().level(5).learn(Ab::TINY_TOSS, 1).shard(),
        lina_at(100),
        lina_at(850),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, anchor)
        .until_effect(tossed, Ef::TINY_TOSS);
    s.advance(1.25.s());
    s.observe_damage_since(mk, tossed).assert_in(Interval::data(
        "tossed Lina base R1 Toss 90 * 0.715 = 64.35",
        62..=67,
    ));
    s.observe_damage_since(mk, splash).assert_in(Interval::data(
        "splash Lina at 350u Shard +20% 108 * 0.715 = 77.22",
        74..=80,
    ));
    s.observe(tossed).move_speed.assert_eq(fx(290));
}

#[test]
fn toss_cannot_grab_debuff_immune_ally_or_enemy() {
    // In-test control passing in both engines: non-BKB ally at 180u IS grabbed when BKB enemy is at 100u.
    // Test: once the ally ALSO activates BKB, Toss grabs neither unit in live Dota 7029 (dotaoss grabs bkb_ally).
    let (mut s, [hero, bkb_foe, bkb_ally, anchor]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        lina_at(100).item("item_black_king_bar"),
        Seat::rad(HeroId::LINA)
            .east(180)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: BKB enemy at 100u skipped, non-BKB ally at 180u grabbed!
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, anchor)
        .until_effect(bkb_ally, Ef::TINY_TOSS);
    s.observe(bkb_foe).has_effect(Ef::TINY_TOSS).assert_false();
    s.advance(1.3.s());

    // Reset positions; now activate BKB on ally too -> neither unit is grabbed in live Dota 7029.
    s.hero(hero).refresh_hero(true, true);
    s.hero(bkb_ally)
        .at(arena_east(180))
        .refresh_hero(true, true);
    s.hero(bkb_ally)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());

    s.hero(hero).cast_on(Ab::TINY_TOSS, anchor);
    s.advance(300.ms());
    s.observe(bkb_foe).has_effect(Ef::TINY_TOSS).assert_false();
    s.observe(bkb_ally).has_effect(Ef::TINY_TOSS).assert_false();
}

#[test]
fn toss_ally_no_self_damage_and_talents_l20l_l25l() {
    // 1. Tossing an ally (even BKB ally) deals 0 damage to them and lands them at destination.
    // 2. L20L (TalentSlot::of::<4>()) enables ground-target Toss.
    // 3. L25L (TalentSlot::of::<6>()) grants 2 Toss charges (refilled via item_refresher).
    let (mut s, [hero, ally, anchor]) = TestServer::arena([
        tiny()
            .level(25)
            .learn(Ab::TINY_TOSS, 4)
            .item("item_refresher"),
        Seat::rad(HeroId::LINA).east(120),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk_ally = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, anchor)
        .until_effect(ally, Ef::TINY_TOSS);
    s.advance(1.3.s());
    s.observe_damage_since(mk_ally, ally).assert_eq(0);
    s.observe(ally).pos.assert_within(
        arena_east(500),
        Interval::data("tossed ally landed at anchor", fx(0)..=fx(64)),
    );

    // L20L ground-targeted Toss + L25L 2 charges (refill via item_refresher).
    s.hero(hero)
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(hero).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(hero).ability(Ab::TINY_TOSS).charges.assert_eq(2);

    s.hero(ally).at(arena_east(120));
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, arena_east(600))
        .until_effect(ally, Ef::TINY_TOSS);
    s.observe(hero).ability(Ab::TINY_TOSS).charges.assert_eq(1);
    s.advance(1.3.s());
    s.observe(ally).pos.assert_within(
        arena_east(600),
        Interval::data("L20L ground Toss landed at (600,0)", fx(0)..=fx(64)),
    );

    // Immediate second charge cast works!
    s.hero(ally).at(arena_east(120));
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, arena_east(500))
        .until_effect(ally, Ef::TINY_TOSS);
    s.observe(hero).ability(Ab::TINY_TOSS).charges.assert_eq(0);
}

#[test]
fn toss_linkens_blocks_and_tp_cancel() {
    // 1. Linken's Sphere on Toss destination enemy blocks Toss (0 dmg, grabbed not tossed).
    // 2. Grabbing an enemy channeling TP Scroll cancels their TP.
    let (mut s, [hero, grabbed, dest]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        lina_at(120).items(["item_tpscroll", "item_vitality_booster"]),
        Seat::dire(HeroId::SVEN).east(450).item("item_sphere"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk_link = s.checkpoint();
    s.hero(hero).cast_on(Ab::TINY_TOSS, dest).until_cast();
    s.advance(300.ms());
    s.observe(grabbed).has_effect(Ef::TINY_TOSS).assert_false();
    s.advance(1.1.s());
    s.observe_damage_since(mk_link, dest).assert_eq(0);

    // Backpack Linken's, verify Toss cancels enemy TP Scroll when grabbed.
    s.hero(dest).backpack("item_sphere", 0);
    s.hero(hero).refresh_hero(true, true);
    s.hero(grabbed).at(arena_east(120)).refresh_hero(true, true);
    s.hero(dest).at(arena_east(450)).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(grabbed)
        .use_item_on("item_tpscroll", fountain(Team::Dire));
    s.advance(400.ms());
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, dest)
        .until_effect(grabbed, Ef::TINY_TOSS);
    s.advance(3.2.s());
    s.observe(grabbed).pos.assert_within(
        arena_east(450),
        Interval::data("Toss cancels enemy TP Scroll", fx(0)..=fx(64)),
    );
}

#[test]
fn toss_lotus_orb_does_not_reflect_toss() {
    // Live Dota 7029: Toss onto an enemy with Lotus Orb Echo Shell still tosses Tiny's grabbed
    // unit (in-test control passing in both engines), and does NOT reflect Toss from dest onto Tiny!
    // dotaoss reflects Toss and throws dest_neighbor onto Tiny!
    let (mut s, [hero, grabbed, dest, dest_neighbor]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        lina_at(120).item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN).east(450).item("item_lotus_orb"),
        Seat::dire(HeroId::LINA).at(arena_offset(530, 80)),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(dest)
        .use_item_on("item_lotus_orb", dest)
        .until_cast();
    s.advance(100.ms());
    s.observe(dest)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_true();

    s.hero(hero).cast_on(Ab::TINY_TOSS, dest).until_cast();
    s.advance(300.ms());
    // In-test control passing in both engines: Tiny's original Toss still grabs `grabbed`.
    s.observe(grabbed).has_effect(Ef::TINY_TOSS).assert_true();
    // Live Dota 7029 does NOT reflect Toss: dest_neighbor stays grounded at (530, 80).
    s.observe(dest_neighbor)
        .has_effect(Ef::TINY_TOSS)
        .assert_false();
    s.advance(1.2.s());
    s.observe(dest_neighbor).pos.assert_within(
        arena_offset(530, 80),
        Interval::data(
            "Lotus Orb does not reflect Toss onto dest_neighbor",
            fx(0)..=fx(32),
        ),
    );
}

#[test]
fn toss_can_target_bkb_enemy_destination_and_deals_40pct_dmg() {
    // Tiny CAN target a BKB'd enemy as the Toss destination; Toss deals 40% Magical dmg through BKB.
    let (mut s, [hero, grabbed, bkb_dest]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        lina_at(120),
        Seat::dire(HeroId::LINA)
            .east(450)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(bkb_dest)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());
    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, bkb_dest)
        .until_effect(grabbed, Ef::TINY_TOSS);
    s.advance(1.3.s());
    s.observe_damage_since(mk, bkb_dest)
        .assert_in(Interval::data(
            "R4 Toss vs BKB destination 40% Magical (102.96)",
            99..=107,
        ));
}

#[test]
fn toss_can_grab_and_throw_friendly_summons() {
    // Live Dota 7029: Tiny Toss can grab and throw friendly summons (such as Lycan Wolves)
    // within `grab_radius` (300u), just as it grabs friendly heroes.
    let (mut s, [hero, lycan, dest]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        Seat::rad(HeroId::LYCAN)
            .east(120)
            .level(7)
            .learn(Ab::SUMMON_WOLVES, 4),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    // Control: Tiny grabs and tosses allied Lycan hero to Pudge in both engines.
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, dest)
        .until_effect(lycan, Ef::TINY_TOSS);
    s.advance(1.3.s());
    s.observe(lycan).pos.assert_within(
        arena_east(500),
        Interval::data(
            "control: tossed Lycan hero landed at Pudge",
            fx(0)..=fx(120),
        ),
    );

    // Summon Lycan Wolves right beside Tiny, then move Lycan out of Toss's 275u grab radius
    // so ONLY the friendly wolves remain in grab range!
    s.hero(hero).refresh_hero(true, true);
    s.hero(lycan).at(arena_east(100)).stop();
    s.advance(100.ms());
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf4", 0);
    let wolf1 = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf4", 1);
    s.unit(wolf).hold();
    s.unit(wolf1).hold();
    s.hero(lycan).at(arena_east(-350)).stop();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .try_cast_on(Ab::TINY_TOSS, dest)
        .allow_rejected();
    s.advance(1.4.s());
    s.observe_damage_since(mk, dest)
        .by_ability(Ab::TINY_TOSS)
        .assert_in(Interval::data(
            "R4 Toss landing dmg on Pudge (~263)",
            255..=270,
        ));
}

#[test]
fn toss_lands_aoe_damage_when_tossed_enemy_dies_mid_air() {
    // Live Dota 7029: if the grabbed enemy hero dies mid-flight during Toss, the landing AoE
    // Magical damage still strikes enemies at the destination (~263 on 27%-MR Pudge for R4 Toss).
    let (mut s, [hero, helper, grabbed, dest]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        Seat::rad(HeroId::LION).offset(0, 250).item("item_dagon_5"),
        lina_at(120),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: normal R4 Toss lands ~263 Magical damage on Pudge in both engines.
    let mk_ctrl = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, dest)
        .until_effect(grabbed, Ef::TINY_TOSS);
    s.advance(1.3.s());
    s.observe_damage_since(mk_ctrl, dest)
        .by_ability(Ab::TINY_TOSS)
        .assert_in(Interval::data(
            "control: normal R4 Toss deals ~263 Magical to Pudge",
            255..=270,
        ));

    // Reset, drop grabbed Lina to 100 HP, Toss her, and kill her mid-air with Dagon 5!
    s.hero(hero).refresh_hero(true, true);
    s.hero(helper).refresh_hero(true, true);
    s.hero(dest).refresh_hero(true, true);
    s.hero(grabbed)
        .at(arena_east(120))
        .set_vitals(Some(100), None);
    s.advance(100.ms());

    let mk_dead = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, dest)
        .until_effect(grabbed, Ef::TINY_TOSS);
    s.advance(300.ms());
    s.hero(helper)
        .use_item_on("item_dagon_5", grabbed)
        .until_cast();
    s.advance(100.ms());
    s.observe(grabbed).alive.assert_false();

    // Toss completes ~0.7s later and still delivers full R4 Toss AoE damage to Pudge!
    s.advance(1.0.s());
    s.observe_damage_since(mk_dead, dest)
        .by_ability(Ab::TINY_TOSS)
        .assert_in(Interval::data(
            "mid-air death still delivers R4 Toss ~263 Magical to Pudge",
            255..=270,
        ));
}

#[test]
fn toss_midair_death_and_buyback_keeps_hero_at_fountain_while_landing_aoe_fires() {
    // When a tossed enemy dies mid-flight and buys back at once, the revived hero must remain
    // at Dire fountain (never dragged back along the old Toss arc) while landing AoE still hits Pudge.
    let (mut s, [hero, helper, grabbed, dest]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        Seat::rad(HeroId::LION).offset(0, 250).item("item_dagon_5"),
        lina_at(120).gold(5000),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.hero(grabbed).set_vitals(Some(100), None);
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, dest)
        .until_effect(grabbed, Ef::TINY_TOSS);
    s.advance(200.ms());
    s.hero(helper)
        .use_item_on("item_dagon_5", grabbed)
        .until_cast();
    s.wait_death(grabbed);
    s.hero(grabbed).buyback();
    s.wait_until(1.s(), "Lina respawns at fountain", |s| {
        s.try_view(grabbed).is_some_and(|v| v.hp > 0)
    });
    let fountain_pos = s.view(grabbed).pos;
    s.advance(1.2.s());

    s.observe(grabbed).pos.assert_within(
        fountain_pos,
        Interval::data(
            "bought-back hero remains at fountain throughout Toss landing",
            fx(0)..=fx(64),
        ),
    );
    s.observe_damage_since(mk, dest)
        .by_ability(Ab::TINY_TOSS)
        .assert_in(Interval::data(
            "Toss landing AoE still deals ~263 Magical to Pudge",
            255..=270,
        ));
}

#[test]
fn toss_creep_dying_mid_air_still_delivers_landing_aoe_damage() {
    // If a tossed lane creep dies mid-flight (full teardown), the Toss flight must survive to
    // deliver full landing AoE damage to enemies at the destination.
    let (mut s, [hero, helper, dest]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        Seat::rad(HeroId::LION).offset(0, 250).item("item_dagon_5"),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(hero, Team::Dire, arena_east(100));
    s.unit(creep).hold();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero).cast_on(Ab::TINY_TOSS, dest).until_cast();
    s.advance(200.ms());
    s.hero(helper)
        .use_item_on("item_dagon_5", creep)
        .until_cast();
    s.advance(1.2.s());

    s.observe_damage_since(mk, dest)
        .by_ability(Ab::TINY_TOSS)
        .assert_in(Interval::data(
            "dead tossed creep still delivers R4 Toss ~263 Magical to Pudge",
            255..=270,
        ));
}

#[test]
fn toss_overrides_force_staff_started_before_toss() {
    // A Force Staff push that started BEFORE Toss must not override the newer Toss:
    // Lina is still carried to Pudge and deals full Toss landing damage.
    for delay_ms in [0u64, 100] {
        let (mut s, [hero, lina, dest]) = TestServer::arena([
            tiny().level(7).learn(Ab::TINY_TOSS, 4),
            lina_at(100).facing(arena_east(-600)).items([
                "item_force_staff",
                "item_heart",
                "item_heart",
            ]),
            Seat::dire(HeroId::PUDGE)
                .east(500)
                .items(["item_heart", "item_heart"]),
        ])
        .passive()
        .build();
        s.advance(100.ms());

        let mk = s.checkpoint();
        s.hero(lina)
            .use_item_on("item_force_staff", lina)
            .until_cast();
        if delay_ms > 0 {
            s.advance(Duration::from_millis(delay_ms));
        }
        s.hero(hero)
            .cast_on(Ab::TINY_TOSS, dest)
            .until_effect(lina, Ef::TINY_TOSS);
        s.advance(1.3.s());

        s.observe(lina).pos.assert_within(
            arena_east(500),
            Interval::data("Toss carries Force-Staffed Lina to Pudge", fx(0)..=fx(96)),
        );
        s.observe_damage_since(mk, dest)
            .by_ability(Ab::TINY_TOSS)
            .assert_in(Interval::data(
                "Toss deals full R4 landing damage (~263) to Pudge",
                255..=270,
            ));
    }
}

#[test]
fn toss_cancelled_by_euls_over_hero_lands_clear() {
    // Eul's cancelling Toss directly above a standing hero suppresses landing damage and
    // settles the tossed hero onto clear ground when Cyclone ends.
    let (mut s, [hero, lina, bystander, euls_caster, dest]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        lina_at(100).items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .items(["item_heart", "item_heart"]),
        Seat::rad(HeroId::LION)
            .at(arena_offset(300, -250))
            .item("item_cyclone"),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, dest)
        .until_effect(lina, Ef::TINY_TOSS);
    s.wait_until(1.s(), "Lina flies over bystander", |s| {
        s.view(lina).pos.x >= arena_east(290).x
    });
    s.hero(euls_caster)
        .use_item_on("item_cyclone", lina)
        .until_cast();
    s.advance(3.2.s());

    s.observe_damage_since(mk, dest)
        .by_ability(Ab::TINY_TOSS)
        .assert_eq(0);
    s.observe_damage_since(mk, bystander)
        .by_ability(Ab::TINY_TOSS)
        .assert_eq(0);
    s.observe(lina).pos.assert_outside(arena_east(300), fx(47));
}

#[test]
fn toss_pushed_onto_bystander_settles_on_clear_ground() {
    // A tossed hero redirected horizontally by Force Staff who still has vertical Toss flight left
    // settles onto clear ground (not stacked on a hero who stepped underneath her) when Toss lands.
    let (mut s, [hero, lina, bystander, dest]) = TestServer::arena([
        tiny().level(7).learn(Ab::TINY_TOSS, 4),
        lina_at(100)
            .facing(arena_offset(100, 600))
            .items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(-300, 600))
            .items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .items(["item_force_staff", "item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, dest)
        .until_effect(lina, Ef::TINY_TOSS);
    s.advance(100.ms());
    s.hero(dest)
        .use_item_on("item_force_staff", lina)
        .until_cast();
    // Wait for Force Staff's 0.4s push to finish while Lina is still airborne in Toss (1.3s),
    // then move Sven directly underneath her mid-air position.
    s.advance(500.ms());
    s.observe(lina).has_effect(Ef::TINY_TOSS).assert_true();
    let midair = s.view(lina).pos;
    s.hero(bystander).at(midair).hold();
    s.observe(lina).has_effect(Ef::TINY_TOSS).assert_true();
    s.observe(bystander).pos.assert_within(
        midair,
        Interval::data("Sven stands directly under mid-air Lina", fx(0)..=fx(35)),
    );
    s.advance(1.0.s());

    let bpos = s.view(bystander).pos;
    s.observe(lina).pos.assert_outside(bpos, fx(47));
}

#[test]
fn toss_nether_swap_mid_air_moves_landing_to_swap_spot() {
    // Live Dota 7.42a: Nether Swap on a hero mid-Toss wins horizontally — Lina lands where Swap
    // placed her (taking Toss damage there) while Pudge at the original Toss target takes 0.
    let (mut s, [hero, venge, lina, dest]) = TestServer::arena([
        tiny().level(18).learn(Ab::TINY_TOSS, 4),
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .at(arena_offset(0, 600))
            .level(18)
            .learn(Ab::NETHER_SWAP, 3),
        lina_at(100).items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, dest)
        .until_effect(lina, Ef::TINY_TOSS);
    s.advance(450.ms());
    s.hero(venge).cast_on(Ab::NETHER_SWAP, lina).until_cast();
    s.advance(1.2.s());

    s.observe(lina).pos.assert_within(
        arena_offset(0, 600),
        Interval::data("Lina stays at Venge's Swap spot", fx(0)..=fx(120)),
    );
    s.observe_damage_since(mk, lina)
        .by_ability(Ab::TINY_TOSS)
        .assert_in(Interval::data("Lina still takes R4 Toss damage", 240..=270));
    s.observe_damage_since(mk, dest)
        .by_ability(Ab::TINY_TOSS)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Toss picks up an invisible enemy nobody on Tiny's side sees"]
fn toss_passes_by_an_invisible_enemy_tiny_does_not_see() {
    let (mut s, [tiny, lion, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TINY).level(18).learn(Ab::TINY_TOSS, 4),
        Seat::dire(HeroId::LION)
            .offset(0, 130)
            .item("item_invis_sword"),
        Seat::rad(HeroId::SVEN).offset(0, -230),
        Seat::dire(HeroId::PUDGE).east(800).item(ItemId::HEART),
    ])
    .passive()
    .with_fog()
    .build();
    s.advance(100.ms());
    s.hero(lion).use_item("item_invis_sword").until_cast();
    s.advance(1.s());
    // Control: he is out of sight, and nearer than the ally.
    s.observe(lion).invisible.assert_true();
    s.hero(tiny).cast_on(Ab::TINY_TOSS, pudge).until_cast();
    s.advance(400.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(lion).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: Toss picks up an ancient creep"]
fn toss_passes_by_an_ancient_creep() {
    let (mut s, [tiny, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TINY).level(18).learn(Ab::TINY_TOSS, 4),
        Seat::rad(HeroId::SVEN).offset(0, -230),
        Seat::dire(HeroId::PUDGE).east(800).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let dragon = DemoUnit::Neutral {
        id: NeutralKind::BlackDragon.id(),
    };
    let dragon = s.spawn_unit(tiny, Team::Neutral, dragon, arena_offset(0, 150));
    s.advance(100.ms());
    s.hero(tiny).cast_on(Ab::TINY_TOSS, pudge).until_cast();
    s.advance(400.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(dragon).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: Toss picks up the familiars of Visage"]
fn toss_passes_by_a_familiar() {
    let familiars = ability("visage_summon_familiars");
    let (mut s, [tiny, visage, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TINY).level(18).learn(Ab::TINY_TOSS, 4),
        Seat::rad(HeroId::VISAGE)
            .level(6)
            .learn(familiars, 1)
            .east(-350),
        Seat::rad(HeroId::SVEN).offset(0, -260),
        Seat::dire(HeroId::PUDGE).east(700).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(visage).cast(familiars).until_cast();
    s.advance(300.ms());
    let familiar = s.summoned_by_template(visage, "npc_dota_visage_familiar1", 0);
    s.unit(familiar).at(arena_offset(0, 150)).hold();
    s.advance(100.ms());
    s.hero(tiny).cast_on(Ab::TINY_TOSS, pudge).until_cast();
    s.advance(400.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(familiar).stunned.assert_false();
}
