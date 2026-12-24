//! Dota 7.42a (`build 7029`) parity tests for Seeds of Serenity (`item_seeds_of_serenity`, Tier 1).

use dotaoss_proto::{ControlKind, EffectId as Ef, HeroId, ItemId};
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
