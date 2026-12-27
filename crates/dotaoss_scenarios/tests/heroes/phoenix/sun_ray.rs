//! Sun Ray (E) + Toggle Move + Stop tests for Phoenix:
//! - Ranks 1..=4 mana (90/105/120/135), 30s CD, disarmed/phased/~0 MS while active,
//!   ramping Magical damage timeline (`>=3` mid-beat reads, 1x->2x over 6s), L20R (+1.25% max HP),
//!   ramping ally heal (including BKB ally), 5% current HP/s self-cost & 2 HP floor,
//!   Toggle Move forward motion (250 MS), Stop preserves CD, Gleipnir width (130->205),
//!   BKB enemy damage, undispellable, and Stun/Silence/Cyclone interrupts.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

#[test]
fn sun_ray_ranks_1_to_4_ramping_damage_heal_timeline_l20r_toggle_move_stop_and_gleipnir() {
    let (mut s, [phoenix, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).level(20).passive(),
        Seat::rad(HeroId::AXE)
            .east(300)
            .level(15)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(550)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // L20 Phoenix max_mana = 75 + 50*12 = 675. Mana costs: 90/105/120/135.
    // L15 Pudge + 2 Hearts: max_hp ~3340, MR ~29.2% (0.708 mult).
    for (mana, dmg_1s_lo, dmg_1s_hi) in [
        (90, 42, 66),
        (105, 76, 106),
        (120, 110, 148),
        (135, 145, 192),
    ] {
        s.hero(phoenix)
            .learn(Ab::SUN_RAY, 1)
            .at(ARENA_WEST)
            .hold()
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(phoenix)
            .cast_on(Ab::SUN_RAY, arena_east(550))
            .until_effect(phoenix, Ef::SUN_RAY);
        s.observe(phoenix).mana.assert_in(Interval::data(
            "Sun Ray mana cost",
            (675 - mana - 1)..=(675 - mana + 3),
        ));
        s.observe(phoenix).disarmed.assert_true();
        s.observe(phoenix).phased.assert_true();
        s.observe(phoenix).move_speed.assert_in(Interval::data(
            "Sun Ray locks MS to ~0 (live 0.001, dotaoss 0)",
            Fixed::ZERO..=Fixed::from_ratio(1, 100),
        ));
        s.advance(1.05.s());
        s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
        s.advance(100.ms());
        s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_false();
        s.observe(phoenix)
            .ability(Ab::SUN_RAY)
            .cooldown
            .assert_in(Interval::data(
                "Sun Ray 30s CD after 1.15s",
                28.2.s()..=29.2.s(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SUN_RAY)
            .assert_in(Interval::data(
                "Sun Ray 1.05s ramping damage",
                dmg_1s_lo..=dmg_1s_hi,
            ));
    }

    // Full 6s ramping timeline at R4 + L20R (+1.25% -> 7.25% max HP/s) + BKB ally heal!
    s.hero(phoenix)
        .talent(TalentSlot::of::<5>())
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(ally)
        .set_vitals(Some(500), None)
        .use_item("item_black_king_bar")
        .until_cast();
    let m_tl = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(550))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(1.05.s());
    s.observe_damage_since(m_tl, foe)
        .by_ability(Ab::SUN_RAY)
        .assert_in(Interval::data("R4+L20R Sun Ray at 1.05s", 175..=245));
    s.advance(2.0.s());
    s.observe_damage_since(m_tl, foe)
        .by_ability(Ab::SUN_RAY)
        .assert_in(Interval::data("R4+L20R Sun Ray at 3.05s", 620..=790));
    s.advance(2.0.s());
    s.observe_damage_since(m_tl, foe)
        .by_ability(Ab::SUN_RAY)
        .assert_in(Interval::data("R4+L20R Sun Ray at 5.05s", 1190..=1460));
    s.advance(1.3.s());
    s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_false();
    s.observe_damage_since(m_tl, foe)
        .by_ability(Ab::SUN_RAY)
        .assert_in(Interval::data(
            "R4+L20R Sun Ray full 6s: 29 or 30 beats",
            1611..=1685,
        ));
    s.observe(ally).hp.assert_in(Interval::data(
        "Sun Ray heals BKB ally Axe over 6s (~930)",
        850..=1080,
    ));

    // Toggle Move advances Phoenix forward at 250 MS!
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(550))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(100.ms());
    s.hero(phoenix).cast(Ab::SUN_RAY_TOGGLE_MOVE);
    s.advance(1.0.s());
    s.observe(phoenix).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Sun Ray forward move ~250u in 1s",
            Fixed::ZERO..=Fixed::from_int(55),
        ),
    );
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
    s.advance(100.ms());

    // Self-HP cost (5% current HP/s) at 2 HP floor is non-lethal.
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .set_vitals(Some(2), None);
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(550))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(1.0.s());
    s.observe(phoenix).alive.assert_true();
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
    s.advance(100.ms());

    // Gleipnir widens Sun Ray radius (130 -> 205): enemy at lateral offset (550, 175) misses bare, hits w/ Gleipnir!
    s.hero(foe).at(arena_offset(550, 175)).hold();
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    let m_miss = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(550))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(650.ms());
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
    s.advance(100.ms());
    s.observe_damage_since(m_miss, foe)
        .by_ability(Ab::SUN_RAY)
        .assert_eq(0);

    s.hero(phoenix).item("item_gungir").refresh_hero(true, true);
    let m_hit = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(550))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(650.ms());
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
    s.advance(100.ms());
    s.observe_damage_since(m_hit, foe)
        .by_ability(Ab::SUN_RAY)
        .assert_in(Interval::data(
            "Gleipnir widened Sun Ray hits at 175u offset",
            80..=170,
        ));
}

#[test]
fn sun_ray_bkb_undispellable_interrupts_and_kaya_drop() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(15)
            .learn(Ab::SUN_RAY, 4)
            .item(ItemId::CYCLONE)
            .item(ItemId::KAYA)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // 1. Basic dispel does NOT stop Sun Ray (Dispel::No).
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(500))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.dispel(phoenix, false, true);
    s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_true();

    // 2. Stun interrupts Sun Ray.
    s.hero(phoenix).stun_self(1.s());
    s.advance(100.ms());
    s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_false();
    s.advance(1.1.s());

    // 3. Silence interrupts Sun Ray.
    s.hero(phoenix).refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(500))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.hero(foe).use_item_on("item_orchid", phoenix).until_cast();
    s.advance(100.ms());
    s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_false();
    s.dispel(phoenix, false, false);

    // 4. Cyclone interrupts Sun Ray by the beam's next 0.2 s beat.
    s.hero(phoenix).refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(500))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.hero(phoenix)
        .use_item_on(ItemId::CYCLONE, phoenix)
        .until_effect(phoenix, Ef::CYCLONE);
    s.advance(250.ms());
    s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_false();
    s.wait_effect_end(phoenix, Ef::CYCLONE);

    // 5. BKB enemy takes 60% reduced Magical Sun Ray damage (R4 + Kaya 8%).
    s.hero(phoenix).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(500))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(1.05.s());
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SUN_RAY)
        .assert_in(Interval::data("Sun Ray vs BKB 1.05s (~72..88)", 58..=98));
}

/// Sun Ray beam width (130u) includes the victim's 24u collision hull (154u total reach), hitting
/// an enemy hero standing 145u laterally off the beam centerline on live Dota 7029 (`146` damage),
/// whereas `dotaoss` tests center-to-segment `<= 130` without victim hull (`0` damage).
#[test]
#[ignore = "pv3 RED: Sun Ray beam width omits victim collision hull (130u vs 130u+24u): enemy at 145u lateral offset takes live 146, dotaoss 0"]
fn sun_ray_beam_width_includes_victim_hull() {
    let (mut s, [phoenix, inside_foe, hull_foe, outside_foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(15)
            .learn(Ab::SUN_RAY, 4)
            .item(ItemId::KAYA)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .offset(500, -100) // 100u lateral (< 130u bare beam radius): control inside
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .offset(500, 145) // 145u lateral (> 130u beam radius, < 130+24=154u): subject
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .offset(500, 200) // 200u lateral (> 154u): control outside
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(600))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(850.ms());
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
    s.advance(100.ms());

    // Controls: 100u lateral hero is hit (~146), 200u lateral hero is missed (0) in both engines.
    s.observe_damage_since(m, inside_foe)
        .by_ability(Ab::SUN_RAY)
        .assert_in(Interval::data(
            "Control: 100u lateral inside bare 130u beam (142..150)",
            142..=150,
        ));
    s.observe_damage_since(m, outside_foe)
        .by_ability(Ab::SUN_RAY)
        .assert_eq(0);

    // Subject: 145u lateral hero is hit by beam+hull on live Dota 7029 (146), missed in dotaoss (0).
    s.observe_damage_since(m, hull_foe)
        .by_ability(Ab::SUN_RAY)
        .assert_in(Interval::data(
            "Subject: 145u lateral hit via 130u beam + 24u hero hull (142..150)",
            142..=150,
        ));
}

/// Sun Ray beam length scales with Aether Lens (+200u -> hits enemy at 1300u), and Fear (Savage
/// Roar) interrupts Sun Ray.
#[test]
fn sun_ray_aether_lens_length_and_fear_interrupt() {
    let (mut s, [phoenix, far_foe, ld]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(15)
            .learn(Ab::SUN_RAY, 4)
            .item(ItemId::AETHER_LENS)
            .item(ItemId::KAYA)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(1300) // > 1200 base length, < 1400 with Aether Lens
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::LONE_DRUID)
            .offset(0, 200)
            .level(7)
            .learn(Ab::LONE_DRUID_SAVAGE_ROAR, 4)
            .passive(),
    ])
    .build();
    s.advance(100.ms());

    // 1. Aether Lens extends Sun Ray beam to 1400u, hitting enemy at 1300u for 150 dmg.
    let m1 = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(600))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(850.ms());
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
    s.advance(100.ms());
    s.observe_damage_since(m1, far_foe)
        .by_ability(Ab::SUN_RAY)
        .assert_eq(150);

    // 2. Savage Roar (Fear) cancels active Sun Ray.
    s.hero(phoenix).refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(600))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(200.ms());
    s.hero(ld).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s.advance(200.ms());
    s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_false();
}

/// Sun Ray slow turn rate (cannot sweep 90 deg in 1.5s) and casting Sun Ray mid-Icarus Dive does
/// not cancel the dive.
#[test]
fn sun_ray_turn_rate_and_cast_during_icarus_dive() {
    let (mut s, [phoenix, north_foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(15)
            .skills(&[(Ab::ICARUS_DIVE, 4), (Ab::SUN_RAY, 4)])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .offset(0, 500) // 90 deg north of initial east aim
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();
    s.advance(100.ms());

    // Cast Sun Ray east, steer north for 1.5s: 25 deg/s only turns ~37.5 deg -> 0 damage at 90 deg.
    let m_turn = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(600))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.hero(phoenix).move_to(arena_offset(0, 600));
    s.advance(1.5.s());
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
    s.advance(100.ms());
    s.observe_damage_since(m_turn, north_foe)
        .by_ability(Ab::SUN_RAY)
        .assert_eq(0);

    // Ordering Sun Ray mid-Icarus Dive leaves Icarus Dive active and does not start Sun Ray.
    s.hero(phoenix)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_effect(phoenix, Ef::ICARUS_DIVE);
    s.advance(250.ms());
    s.hero(phoenix)
        .try_cast_on(Ab::SUN_RAY, arena_east(600))
        .allow_rejected();
    s.advance(250.ms());
    s.observe(phoenix).has_effect(Ef::ICARUS_DIVE).assert_true();
    s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_false();
}
