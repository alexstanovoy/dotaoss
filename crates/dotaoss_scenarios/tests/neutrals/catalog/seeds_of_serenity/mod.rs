//! Dota 7.42a (`build 7029`) parity tests for Seeds of Serenity (`item_seeds_of_serenity`, Tier 1).

use dotaoss_proto::{ControlKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

mod legacy_non_vscript;

#[test]
fn seeds_of_serenity_ground_zone_radius_aoe_bonus_caster_regen_snapshot_timeline_and_controls() {
    // Seeds of Serenity (Tier 1 active neutral artifact):
    // - Active Verdurous Dale: 0 mana, 28.0s CD (Octarine reduces to 22.4s), 350 range, 400 radius
    //   (+40 AoE from Chasm Stone = 440!), 8.0s duration.
    // - Grants `modifier_item_seeds_of_serenity_active` to allied heroes in zone (NOT enemies!),
    //   healing `3 + 25% of CASTER'S HP regen` snapshotted at cast time!
    // - Silenced CAN cast; Muted CANNOT cast!
    let (mut s, [caster, ally_in, ally_edge, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item(ItemId::HEART)
            .neutral(
                1,
                "item_seeds_of_serenity",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::rad(HeroId::LION).level(1).east(200),
        Seat::rad(HeroId::LION).level(1).east(625), // 425u from east(200): outside 400u, inside 440u (Chasm Stone)!
        Seat::dire(HeroId::LION).level(1).east(280),
    ])
    .passive()
    .build();

    // 1. Cast at east(200) without Chasm Stone: 0 mana spent, 28.0s CD, ally_in gets aura,
    //    ally_edge (425u > 400u) does NOT, enemy foe (80u) does NOT!
    s.set_mana(caster, 200);
    s.set_hp(ally_in, 100);
    s.set_hp(foe, 100);
    s.hero(caster).use_neutral_on(arena_east(200)).until_cast();
    s.observe(caster).mana.assert_in(Interval::data(
        "Seeds of Serenity costs 0 mana (stays ~200)",
        200..=202,
    ));
    s.observe(caster)
        .item("item_seeds_of_serenity")
        .cooldown
        .assert_in(Interval::data(
            "Seeds of Serenity CD = 28.0s",
            27700.ms()..=28050.ms(),
        ));
    s.advance(200.ms());
    s.observe(ally_in)
        .has_effect(Ef::SEEDS_OF_SERENITY_AURA)
        .assert_true();
    s.observe(ally_edge)
        .has_effect(Ef::SEEDS_OF_SERENITY_AURA)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::SEEDS_OF_SERENITY_AURA)
        .assert_false();

    // 2. Drop caster's Heart right after cast -> zone keeps snapshotted Heart regen!
    //    ES L1 + Heart (1440 HP): caster regen = 3.2 + 4.0 (40 STR) + 1440*0.014 (20.16) = 27.36/s
    //    Seeds aura = 3.0 + 0.25 * 27.36 = +9.84/s!
    //    ally_in (L1 Lion base 2.3/s) + 9.84/s = 12.14/s -> over 4.0s from ~102 HP: ~150 HP!
    //    foe (L1 Lion base 2.3/s, no aura) -> over 4.0s from ~100 HP: ~109 HP!
    s.hero(caster).at(ARENA_WEST).stop();
    s.advance(100.ms());
    s.hero(caster).drop_item(ItemId::HEART, ARENA_WEST);
    s.advance(4.s());
    s.observe(ally_in)
        .has_effect(Ef::SEEDS_OF_SERENITY_AURA)
        .assert_true();
    s.observe(ally_in).hp.assert_in(Interval::data(
        "Seeds heals ally_in using caster's snapshotted regen (~147 HP at 4.3s)",
        146..=148,
    ));
    s.observe(foe).hp.assert_in(Interval::data(
        "Enemy foe receives no Seeds heal (~109-111 HP at 4.3s)",
        108..=112,
    ));

    // Timeline expiry: still active at +7.5s, expired at +9.0s (8.0s + 0.5s aura linger)!
    s.advance(3200.ms());
    s.observe(ally_in)
        .has_effect(Ef::SEEDS_OF_SERENITY_AURA)
        .assert_true();
    s.advance(1500.ms());
    s.observe(ally_in)
        .has_effect(Ef::SEEDS_OF_SERENITY_AURA)
        .assert_false();

    // 3. Chasm Stone (+40 AoE -> 440u) + Octarine Core (20% CDR -> 22.4s) + Silenced CAN cast!
    s.hero(caster)
        .item("item_chasm_stone")
        .item("item_octarine_core")
        .refresh_hero(true, true)
        .control(caster, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(caster).use_neutral_on(arena_east(200)).until_cast();
    s.observe(caster)
        .item("item_seeds_of_serenity")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR cuts Seeds CD: 28.0 * 0.80 = 22.4s",
            22100.ms()..=22450.ms(),
        ));
    s.advance(200.ms());
    s.observe(ally_edge)
        .has_effect(Ef::SEEDS_OF_SERENITY_AURA)
        .assert_true();

    // 4. Muted CANNOT cast Seeds of Serenity!
    s.advance(2.s());
    s.hero(caster).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_seeds_of_serenity", arena_east(200))
        .expect_any_rejected();
}

/// `items.txt` marks both `aura_health_regen = 3` and `aura_health_regen_pct = 25` with
/// `apply_curio_bonus = 1`: Dormant Curio makes them 3.9 and 32.5%. Cut to whole numbers, 3 and
/// 32%, they would mend 424 here.
#[test]
fn seeds_of_serenity_dormant_curio_mends_by_three_point_nine_and_thirty_two_and_a_half_percent() {
    let (mut s, [caster, ally]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .items([ItemId::HEART; 4])
            .neutral_curio(1, "item_seeds_of_serenity", None),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(200)
            .items(["item_vitality_booster"; 2]),
    ])
    .passive()
    .build();
    s.set_hp(ally, 100);
    s.hero(caster).use_neutral_on(arena_east(200)).until_cast();
    s.advance(500.ms());
    let before = s.observe(ally).hp;
    s.advance(7.s());
    (s.observe(ally).hp - before).assert_in(Interval::data(
        "7 s of 3.9 and 32.5% of the caster's regeneration, and Lion's own",
        435..=437,
    ));
}

/// When two overlapping Seeds of Serenity zones come from casters with different HP regeneration,
/// allies keep the stronger zone's healing rate instead of being downgraded by the later weaker zone.
#[test]
#[ignore = "pv3 RED: a weaker overlapping Seeds of Serenity zone overwrites a stronger earlier zone (live: 200 HP over 4s; dotaoss: 76 HP)"]
fn seeds_of_serenity_stronger_zone_is_not_overwritten_by_weaker_overlapping_zone() {
    let (mut s, [es_hi, es_lo, ally]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .items([ItemId::HEART; 4])
            .neutral(1, "item_seeds_of_serenity", None),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .offset(0, 120)
            .neutral(1, "item_seeds_of_serenity", None),
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .east(150)
            .items(["item_vitality_booster"; 2]),
    ])
    .passive()
    .build();

    // High-regen caster (4x Heart) casts first -> ally heals at ~50/s (~200 HP over 4s).
    s.set_hp(ally, 100);
    s.hero(es_hi).use_neutral_on(arena_east(150)).until_cast();
    s.advance(300.ms());
    // Control: ally wears the Seeds of Serenity aura.
    s.observe(ally)
        .has_effect(Ef::SEEDS_OF_SERENITY_AURA)
        .assert_true();

    // Low-regen caster (3.2/s -> Seeds +3.8/s) casts on the exact same spot 0.3s later.
    s.hero(es_lo).use_neutral_on(arena_east(150)).until_cast();
    s.advance(300.ms());

    // Measure 4.0s of healing under both overlapping zones:
    // Live keeps the stronger zone (200 HP); dotaoss overwrites with the weaker zone (76 HP).
    let hp0 = s.observe(ally).hp;
    s.advance(4.s());
    (s.observe(ally).hp - hp0).assert_in(Interval::data(
        "4s healing under overlapping high + low Seeds zones (live: 200, dotaoss: 76)",
        188..=214,
    ));
}

/// Seeds of Serenity heals allied lane creeps and persists after the caster dies.
#[test]
fn seeds_of_serenity_heals_allied_creeps_and_persists_on_caster_death() {
    use dotaoss_proto::{DamageKind, Team};

    let (mut s, [caster, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_refresher")
            .neutral(1, "item_seeds_of_serenity", None),
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .east(180)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(
        caster,
        Team::Radiant,
        dotaoss_testkit::arena_offset(180, -120),
    );
    s.advance(100.ms());
    s.unit(creep).root_self(15.s()).disarm_self(15.s());

    // ES L1 + Refresher (+14 HP/s): caster regen = 17.2/s -> Seeds = 3 + 0.25*17.2 = +7.3/s.
    // Allied melee creep (0.5 base + 7.3 = 7.8/s -> ~15.6 HP over 2s).
    // Allied AM (3.6 base + 7.3 = 10.9/s -> ~21.8 HP over 2s).
    s.set_hp(ally, 200);
    s.unit(creep).set_vitals(Some(200), None);
    s.hero(caster).use_neutral_on(arena_east(180)).until_cast();
    s.advance(200.ms());
    let ally_hp0 = s.observe(ally).hp;
    let creep_hp0 = s.observe(creep).hp;
    s.advance(2.s());
    (s.observe(creep).hp - creep_hp0).assert_in(Interval::data(
        "allied lane creep heals at 7.8/s over 2s (~15.6 HP)",
        14..=17,
    ));
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data(
        "ally heals at 10.9/s over 2s (~21.8 HP)",
        20..=24,
    ));

    // Killing caster mid-duration leaves the ground zone healing at the exact same 10.9/s rate.
    s.hero(caster).damage(1000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(caster).alive.assert_false();
    let ally_hp1 = s.observe(ally).hp;
    s.advance(2.s());
    (s.observe(ally).hp - ally_hp1).assert_in(Interval::data(
        "Seeds zone persists after caster death (10.9/s * 2s = ~21.8)",
        20..=24,
    ));
}

/// Recasting Seeds of Serenity while standing inside an existing Seeds of Serenity zone does not
/// feed the first zone's aura regeneration back into the second zone's snapshot.
#[test]
#[ignore = "pv3 RED: recasting Seeds of Serenity while standing in an active Seeds zone snapshots the first zone's aura regen into the second (live: 44 HP over 4s; dotaoss: 51 HP)"]
fn seeds_of_serenity_recast_inside_own_zone_does_not_compound_regen() {
    let (mut s, [caster, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_refresher")
            .neutral(1, "item_seeds_of_serenity", None),
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .east(180)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();

    // Control: first Seeds zone heals ally at 3.6 + (3 + 0.25*17.2) = 10.9/s (22 HP over 2s).
    s.set_hp(ally, 100);
    s.hero(caster).use_neutral_on(arena_east(180)).until_cast();
    s.advance(200.ms());
    let hp0 = s.observe(ally).hp;
    s.advance(2.s());
    (s.observe(ally).hp - hp0).assert_in(Interval::data(
        "first Seeds zone heals ~22 HP in 2s",
        20..=24,
    ));

    // Caster stands inside the active 400u zone (distance 180u) and casts a second Seeds on the
    // same spot: live keeps 10.9/s (44 HP over 4s), while dotaoss compounds 25% of +7.3/s into
    // 12.725/s (~51 HP over 4s).
    s.hero(caster).refresh_hero(true, true);
    s.hero(caster).use_neutral_on(arena_east(180)).until_cast();
    s.advance(200.ms());
    let hp1 = s.observe(ally).hp;
    s.advance(4.s());
    (s.observe(ally).hp - hp1).assert_in(Interval::data(
        "recast inside own Seeds zone keeps 10.9/s (44 HP over 4s, not compounded 51 HP)",
        41..=46,
    ));
}
