//! Phantom Assassin Phantom Strike (W) ranks, charges, talents, ally/enemy blink, collision
//! landing, BKB, Linken's, Lotus, and Root (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn phantom_assassin_phantom_strike_ranks_charges_as_talents_ally_dispel_and_dead_recharge() {
    // Build 7029 Phantom Strike:
    //   2 charges, restore = 21 / 18 / 15 / 12s, mana = 35 / 40 / 45 / 50,
    //   range = 650 / 750 / 850 / 950 (+200 with L20R -> 1150),
    //   bonus AS = +75 / +100 / +125 / +150 (+60 with L20L -> +210),
    //   duration = 3.0s (+0.5s with L10R -> 3.5s), Basic dispellable, ally blink grants NO AS buff.
    let (mut s, [pa, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(30)
            .item("item_refresher")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .offset(0, 350)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(550)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Verify R1..R4 apply PHANTOM_STRIKE buff and consume mana 35/40/45/50 (L30 PA max mana = 843).
    // Note: VScript ResetCooldowns calls EndCooldown() without RefreshCharges(), so use Refresher
    // Orb (0 max mana) to cleanly restore Phantom Strike's 2 charges on live Dota 7029 too.
    for mana_cost in [35, 40, 45, 50] {
        s.hero(pa)
            .learn(Ab::PHANTOM_STRIKE, 1)
            .at(ARENA_WEST)
            .stop()
            .dispel(false, true)
            .refresh_hero(true, true);
        s.hero(pa).use_item("item_refresher").until_cast();
        s.hero(pa).refresh_hero(true, true);
        s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, foe).until_cast();
        s.hero(pa).stop();
        s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_true();
        s.observe(pa).mana.assert_in(Interval::data(
            "L30 PA 843 max mana minus Phantom Strike rank cost",
            (843 - mana_cost)..=(843 - mana_cost + 4),
        ));
    }

    // Basic dispel removes Phantom Strike AS buff.
    s.hero(pa).dispel(false, true);
    s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_false();

    // Learn L10R (+0.5s dur -> 3.5s), L20L (+60 AS -> +210), L20R (+200 range -> 1150).
    s.hero(pa)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<5>())
        .at(ARENA_WEST)
        .stop()
        .refresh_hero(true, true);
    s.hero(pa).use_item("item_refresher").until_cast();
    s.hero(pa).refresh_hero(true, true);
    s.hero(foe).at(arena_east(1050)).stop();
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, foe).until_cast();
    s.hero(pa).stop();
    s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_true();
    s.observe(pa)
        .ability(Ab::PHANTOM_STRIKE)
        .charges
        .assert_eq(1);
    s.advance(3.2.s());
    s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_true();
    s.advance(0.5.s());
    s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_false();

    // Charge 2 onto allied Sven: moves to Sven, grants NO AS buff, leaves 0 charges.
    s.hero(pa).at(ARENA_WEST).stop();
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, ally).until_cast();
    s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_false();
    s.observe(pa)
        .ability(Ab::PHANTOM_STRIKE)
        .charges
        .assert_eq(0);
    s.observe(pa).pos.assert_within(
        arena_offset(0, 350),
        Interval::data(
            "Ally Phantom Strike arrives adjacent to Sven",
            fx(0)..=fx(65),
        ),
    );
}

#[test]
fn phantom_assassin_phantom_strike_bkb_linkens_lotus_and_root_disables() {
    // - Pierces BKB on enemy hero (blinks & grants AS buff).
    // - Linken's Sphere blocks Phantom Strike on cast (no blink, no AS buff).
    // - Lotus Orb reflects Phantom Strike back (enemy blinks onto PA & gains AS buff).
    // - Root disables Phantom Strike (ROOT_DISABLES).
    let (mut s, [pa, foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(10)
            .learn(Ab::PHANTOM_STRIKE, 4)
            .item("item_refresher")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(1)
            .items(["item_black_king_bar", "item_lotus_orb", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(220, 200)
            .learn(Ab::FROSTBITE, 2)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Pierces BKB.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, foe).until_cast();
    s.hero(pa).stop();
    s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_true();
    s.observe(pa).pos.assert_within(
        arena_east(500),
        Interval::data("PA blinks to BKB'd Lion", fx(0)..=fx(70)),
    );

    // 2. Linken's Sphere blocks Phantom Strike on cast.
    s.hero(pa)
        .at(ARENA_WEST)
        .stop()
        .dispel(false, true)
        .refresh_hero(true, true);
    s.hero(foe).dispel(false, true).item(ItemId::LINKENS_SPHERE);
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, foe).until_cast();
    s.observe(pa).pos.assert_eq(ARENA_WEST);
    s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_false();

    // 3. Lotus Orb reflects Phantom Strike back (Linken's is now on CD -> cast lands & reflects).
    s.hero(pa).refresh_hero(true, true);
    s.hero(pa).use_item("item_refresher").until_cast();
    s.hero(pa).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, foe).until_cast();
    s.hero(pa).stop();
    s.hero(foe).stop();
    s.observe(foe).has_effect(Ef::PHANTOM_STRIKE).assert_true();

    // 4. Root disables Phantom Strike.
    s.hero(foe).at(arena_east(500)).stop();
    s.hero(pa)
        .at(ARENA_WEST)
        .stop()
        .dispel(false, true)
        .refresh_hero(true, true);
    s.hero(cm).cast_on(Ab::FROSTBITE, pa).until_cast();
    s.observe(pa).rooted.assert_true();
    s.hero(pa)
        .try_cast_on(Ab::PHANTOM_STRIKE, foe)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(pa).pos.assert_eq(ARENA_WEST);
    s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_false();
}

/// In Dota 7.42a (build 6997), from both 300 and 600 away, Phantom Strike
/// leaves 56 to Sven and Axe, 47 to Hoodwink. Both collision radii plus 2.
#[test]
#[ignore = "pv3 RED: Phantom Strike ignores collision radii on ally blink"]
fn phantom_strike_lands_outside_the_allied_targets_collision_hull() {
    for (ally_hero, expected_dist) in [(HeroId::SVEN, 56), (HeroId::HOODWINK, 47)] {
        let (mut s, [pa, ally]) = TestServer::arena([
            Seat::rad(HeroId::PHANTOM_ASSASSIN)
                .level(7)
                .learn(Ab::PHANTOM_STRIKE, 4)
                .held()
                .no_auto_attack(),
            Seat::rad(ally_hero).east(600).held().no_auto_attack(),
        ])
        .build();
        s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, ally).until_cast();
        // Positive control: PA did blink to ally (within 65u) without gaining AS buff.
        s.observe(pa).has_effect(Ef::PHANTOM_STRIKE).assert_false();
        s.observe(pa).pos.assert_within(
            arena_east(600 - expected_dist),
            Interval::data(
                "exact collision_a + collision_b + 2 landing",
                Fixed::ZERO..=fx(1),
            ),
        );
    }
}
