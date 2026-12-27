//! Leap (E) and Moonlight Shadow (R) scenarios for Mirana.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, mirana_passive_vs_axe, use_bkb};

#[test]
fn mirana_leap_all_ranks_distance_ms_and_charges() {
    // Leap R1..R4:
    // charges: 2, mana: 50, distance: 650 (+150 L10L -> 800),
    // MS bonus: +6/12/18/24% (285 * 1.06/1.24 = 302.1/353.4), duration 5.0s!
    let (mut s, [mirana, _foe]) = mirana_passive_vs_axe(15, &[(Ab::LEAP, 1)], 900);

    // Face east before leaping!
    s.hero(mirana).move_to(arena_east(50));
    s.advance(150.ms());
    s.hero(mirana).stop();
    s.hero(mirana).at(ARENA_WEST).hold();
    s.advance(100.ms());

    // 1. Check 2 base charges, 650u distance, R1 +6% MS (302.1) and 5.0s expiry back to 285!
    s.observe(mirana).ability(Ab::LEAP).charges.assert_eq(2);
    s.hero(mirana).cast(Ab::LEAP).until_cast();
    s.advance(0.7.s());
    s.observe(mirana).ability(Ab::LEAP).charges.assert_eq(1);
    s.observe(mirana).pos.assert_within(
        arena_east(650),
        Interval::data("R1 Leap lands 650u east", Fixed::ZERO..=fx(30)),
    );
    s.observe(mirana)
        .move_speed
        .assert_in(Interval::data("R1 Leap +6% MS (302.1)", fx(301)..=fx(303)));
    s.advance(4.6.s());
    s.observe(mirana).move_speed.assert_eq(fx(285));

    // 2. R4 Leap + L10L (+150 distance -> 800u) + L15L (+100 AS) uses 2nd charge!
    s.hero(mirana)
        .at(ARENA_WEST)
        .hold()
        .learn(Ab::LEAP, 3)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.hero(mirana).cast(Ab::LEAP).until_cast();
    s.advance(0.8.s());
    s.observe(mirana).ability(Ab::LEAP).charges.assert_eq(0);
    s.observe(mirana).pos.assert_within(
        arena_east(800),
        Interval::data("L10L +150 Leap lands 800u east", Fixed::ZERO..=fx(30)),
    );
    s.observe(mirana)
        .move_speed
        .assert_in(Interval::data("R4 Leap +24% MS (353.4)", fx(353)..=fx(354)));
    s.advance(4.6.s());
    s.observe(mirana).move_speed.assert_eq(fx(285));
}

#[test]
fn mirana_leap_cyclone_interrupt_and_root_disables() {
    // 1. Eul's Cyclone interrupts Leap mid-flight (Mirana stops short of 800u)!
    // 2. Root (Crystal Maiden Frostbite) disables Leap!
    let (mut s, [mirana, foe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(15)
            .learn(Ab::LEAP, 4)
            .talent(TalentSlot::of::<0>()),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(300)
            .level(7)
            .learn(Ab::FROSTBITE, 4)
            .item(ItemId::HEART)
            .item("item_cyclone"),
    ])
    .passive()
    .build();

    // Face east before leaping!
    s.hero(mirana).move_to(arena_east(50));
    s.advance(150.ms());
    s.hero(mirana).stop();
    s.hero(mirana).at(ARENA_WEST).hold();
    s.advance(100.ms());

    // 1. Eul's Cyclone interrupts 800u Leap mid-flight!
    s.hero(mirana).cast(Ab::LEAP).until_cast();
    s.advance(66.ms());
    s.hero(foe).use_item_on("item_cyclone", mirana).until_cast();
    s.advance(0.6.s());
    s.observe(mirana).pos.assert_within(
        ARENA_WEST,
        Interval::data("Eul's Cyclone stops 800u Leap short", Fixed::ZERO..=fx(620)),
    );

    // 2. Wait Cyclone out, reset Mirana to ARENA_WEST, Root disables Leap (Mirana still has 1 Leap charge left!)!
    s.advance(2.3.s());
    s.hero(mirana).at(ARENA_WEST).hold();
    s.advance(100.ms());
    s.observe(mirana).ability(Ab::LEAP).charges.assert_eq(1);
    s.hero(foe).cast_on(Ab::FROSTBITE, mirana).until_cast();
    s.advance(100.ms());
    s.observe(mirana).rooted.assert_true();
    s.hero(mirana).try_cast(Ab::LEAP).expect_any_rejected();
}

#[test]
fn mirana_leap_buff_dispelled_by_enemy_cyclone() {
    // Leap KV says SPELL_DISPELLABLE_YES (Basic Dispel).
    // In dotaoss (`definition.rs:23`), MIRANA_LEAP_BUFF is `fleeting` (`Dispel::No`)!
    // Probe enemy Eul's Cyclone (applies Basic Dispel to enemy buff!) on Mirana during R4 Leap buff!
    let (mut s, [mirana, foe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).level(7).learn(Ab::LEAP, 4),
        Seat::dire(HeroId::AXE)
            .east(450)
            .level(1)
            .item("item_cyclone")
            .item("item_mystic_staff"),
    ])
    .passive()
    .build();

    // Control: R4 Leap grants +24% MS (353.4) in both engines!
    s.hero(mirana).cast(Ab::LEAP).until_cast();
    s.advance(0.7.s());
    s.observe(mirana).move_speed.assert_in(Interval::data(
        "Control: R4 Leap +24% MS (353.4)",
        fx(353)..=fx(354),
    ));

    // Enemy uses Eul's Cyclone on Mirana (2.5s cyclone + enemy Basic Dispel -> wait 2.7s < 5.0s Leap buff)!
    s.hero(foe).use_item_on("item_cyclone", mirana).until_cast();
    s.advance(2.7.s());
    // Probe: 285 if Cyclone dispelled Leap buff, 353.4 if Leap buff survived Cyclone!
    s.observe(mirana).move_speed.assert_eq(fx(285));
}

#[test]
fn mirana_shard_leap_temporary_quiver_charges_stack_and_expire() {
    // Shard grants +1 Leap charge (2 -> 3) AND each Leap grants +3 temporary Celestial Quiver charges
    // stacking across multiple Leaps while Leap buff lasts (L1 Mirana: 2 -> 5 -> 8 -> 2 after 5s)!
    let (mut s, [mirana, _foe]) = mirana_passive_vs_axe(1, &[(Ab::LEAP, 4)], 900);
    s.hero(mirana).shard().refresh_hero(true, true);
    s.advance(100.ms());

    s.observe(mirana).ability(Ab::LEAP).charges.assert_eq(3);
    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .charges
        .assert_eq(2);

    s.hero(mirana).cast(Ab::LEAP).until_cast();
    s.advance(0.7.s());
    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .charges
        .assert_eq(5);

    s.hero(mirana).cast(Ab::LEAP).until_cast();
    s.advance(0.7.s());
    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .charges
        .assert_eq(8);

    // Wait past 5.0s Leap buff -> temporary Quiver charges expire back to 2!
    s.advance(4.8.s());
    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .charges
        .assert_eq(2);
}

#[test]
fn mirana_moonlight_shadow_ranks_fade_ms_refade_outgoing_amp_l25l_and_bkb() {
    // Moonlight Shadow R1..R3:
    // mana: 125, cd: 120/110/100 (-30s L25L TalentSlot::of::<6>() -> 70s), duration 18.0s, undispellable,
    // fade_delay: 2.5/2.0/1.5s, MS bonus: +9/12/15% ONLY once invisible (NOT during fade!),
    // outgoing damage amp: +9/12/15% CASTER ONLY (not ally!), affects BKB'd allies globally!
    let (mut s, [mirana, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(25)
            .skills(&[(Ab::STARFALL, 1), (Ab::MOONLIGHT_SHADOW, 1)])
            .item(ItemId::DAGON),
        Seat::rad(HeroId::AXE)
            .offset(0, 250)
            .level(1)
            .item(ItemId::DAGON)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Dagon 1 (400 Magical) on L1 Axe (18 INT -> 27.25% MR -> 0.7275) = ~291 from BOTH Mirana and ally!
    let m_m0 = s.checkpoint();
    s.hero(mirana).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_m0, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Control: Mirana Dagon 1 bare (~291)",
            288..=294,
        ));

    let m_a0 = s.checkpoint();
    s.hero(ally).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_a0, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Control: Ally Dagon 1 bare (~291)",
            288..=294,
        ));

    // 1. R1 Moonlight Shadow (fade 2.5s, CD 120s): during fade (t=1.0s), NOT invisible & MS STILL 285!
    s.hero(mirana).cast(Ab::MOONLIGHT_SHADOW).until_cast();
    s.observe(mirana)
        .ability(Ab::MOONLIGHT_SHADOW)
        .cooldown
        .assert_in(Interval::data(
            "R1 Moonlight Shadow 120s CD",
            119.7.s()..=120.0.s(),
        ));
    s.advance(1.0.s());
    s.observe(mirana).invisible.assert_false();
    s.observe(mirana).move_speed.assert_eq(fx(285));
    // After 2.5s fade (t=2.8s): invisible & +9% MS (285 * 1.09 = 310.65)!
    s.advance(1.8.s());
    s.observe(mirana).invisible.assert_true();
    s.observe(mirana).move_speed.assert_in(Interval::data(
        "R1 Moonlight Shadow +9% MS (310.65)",
        fx(310)..=fx(311),
    ));

    // Wait out R1 Moonlight Shadow (18s total) so R3 creates a fresh R3 buff cleanly!
    s.advance(15.6.s());
    s.observe(mirana)
        .has_effect(Ef::MOONLIGHT_SHADOW)
        .assert_false();

    // 2. R3 + L25L (-30s CD -> 70s) + BKB'd ally + Strong Dispel resistance + caster-only +15% outgoing amp + re-fade!
    s.hero(mirana)
        .learn(Ab::MOONLIGHT_SHADOW, 2)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(ally).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    use_bkb(&mut s, ally);

    s.hero(mirana).cast(Ab::MOONLIGHT_SHADOW).until_cast();
    s.observe(mirana)
        .ability(Ab::MOONLIGHT_SHADOW)
        .cooldown
        .assert_in(Interval::data(
            "R3 + L25L 70s Moonlight Shadow CD",
            69.7.s()..=70.0.s(),
        ));
    s.advance(1.8.s());
    // Both Mirana and BKB'd ally are invisible; Mirana has +15% MS (285 * 1.15 = 327.75)!
    s.observe(mirana).invisible.assert_true();
    s.observe(ally).invisible.assert_true();
    s.observe(mirana).move_speed.assert_in(Interval::data(
        "R3 Moonlight Shadow +15% MS (327.75)",
        fx(327)..=fx(328),
    ));

    // Undispellable by Strong Dispel!
    s.hero(mirana).dispel(true, false);
    s.advance(100.ms());
    s.observe(mirana)
        .has_effect(Ef::MOONLIGHT_SHADOW)
        .assert_true();

    // Caster-only +15% outgoing amp: Mirana Dagon = 400 * 1.15 * 0.7275 = ~335; Ally Dagon = ~291!
    let m_m1 = s.checkpoint();
    s.hero(mirana).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_m1, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Mirana Dagon 1 +15% Moonlight amp (~335)",
            331..=339,
        ));

    // Casting Dagon broke Mirana's invis -> re-fades back to invisible after 1.5s!
    s.observe(mirana).invisible.assert_false();
    let m_a1 = s.checkpoint();
    s.hero(ally).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_a1, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Ally Dagon 1 unamped under Moonlight (~291)",
            288..=294,
        ));

    s.advance(1.6.s());
    s.observe(mirana).invisible.assert_true();
}

#[test]
#[ignore = "pv3 RED: Moonlight Shadow buffs allied Manta illusions instead of real allied heroes only: illusion modifier_mirana_moonlight_shadow live act false, dotaoss true"]
fn moonlight_shadow_does_not_affect_allied_illusions() {
    // Moonlight Shadow only buffs allied real heroes, not allied Manta illusions.
    let (mut s, [mirana, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(18)
            .learn(Ab::MOONLIGHT_SHADOW, 3),
        Seat::rad(HeroId::AXE).offset(0, 200).item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .passive()
    .build();
    s.hero(ally).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(ally, 0);
    let ill1 = s.illusion(ally, 1);
    s.unit(ill0).hold();
    s.unit(ill1).hold();

    s.hero(mirana).cast(Ab::MOONLIGHT_SHADOW).until_cast();
    s.advance(2.0.s());

    // Control: the allied hero itself turns invisible under Moonlight Shadow.
    s.observe(ally)
        .has_effect(Ef::MOONLIGHT_SHADOW)
        .assert_true();
    s.observe(ally).invisible.assert_true();

    // Allied Manta illusions receive NO Moonlight Shadow buff and do NOT turn invisible.
    s.observe(ill0)
        .has_effect(Ef::MOONLIGHT_SHADOW)
        .assert_false();
    s.observe(ill0).invisible.assert_false();
}

#[test]
fn moonlight_shadow_invisibility_breaks_when_using_bkb() {
    // Activating an item (Black King Bar) while invisible under Moonlight Shadow breaks
    // invisibility and restarts the fade delay.
    let (mut s, [mirana, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(18)
            .learn(Ab::MOONLIGHT_SHADOW, 3)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .passive()
    .build();

    s.hero(mirana).cast(Ab::MOONLIGHT_SHADOW).until_cast();
    s.advance(2.0.s());
    // Control: invisible after 1.5s fade delay.
    s.observe(mirana).invisible.assert_true();

    s.hero(mirana).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(mirana).invisible.assert_false();

    // Re-fades back to invisible after 1.5s fade delay.
    s.advance(1.7.s());
    s.observe(mirana).invisible.assert_true();
}
