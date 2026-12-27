//! Preserved DotaOSS-only legacy Enchantress tests exercising modes that `ScenarioRecorder` marks
//! `UnsupportedReason` (`AbilityDraft` + Edda rank 5, `FogOfWar`, `ResetHero`).
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_proto::{AbilityId as Ab, DraftedKit, EffectId as Ef, Fixed, HeroId, SlotId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, ScenarioBuilder, Seat, SeatHandle, SeatSpec, TestServer,
    arena_east,
};

fn edda_wyvern(q: Ab) -> (TestServer, [SeatHandle; 2]) {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [q, Ab::SPLINTER_BLAST, Ab::COLD_EMBRACE],
            Ab::WINTERS_CURSE,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    ScenarioBuilder::new()
        .arena_defaults()
        .at_game_time(605)
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA_WEST)
                .level(7)
                .learn(q, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(900)),
        ])
        .build()
}

#[test]
fn edda_rank_five_impetus_deals_twenty_two_and_a_half_percent_of_distance() {
    let (mut s, [ww, foe]) = edda_wyvern(Ab::IMPETUS);
    let origin = dotaoss_proto::Vec2::from_ints(7200, 7200);
    s.hero(foe)
        .root_self(10.s())
        .disarm_self(20.s())
        .at(origin + dotaoss_proto::Vec2::from_ints(400, 0));
    s.hero(ww)
        .root_self(10.s())
        .at(origin)
        .consume_edda(Ab::IMPETUS);
    s.observe(ww).ability(Ab::IMPETUS).level.assert_eq(5);
    let m = s.checkpoint();
    s.hero(ww).cast_on(Ab::IMPETUS, foe).until_cast();
    s.wait_for_damage_on(ww, foe, 1.5.s());
    s.hero(ww).stop();
    // Rank 5 Impetus: 22.5% of 400u = 90 Pure damage.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(90);
}

#[test]
fn edda_rank_five_natures_attendants_heals_nine_hp_per_wisp_each_pulse() {
    let (mut s, [ww, _]) = edda_wyvern(Ab::NATURES_ATTENDANTS);
    s.hero(ww).consume_edda(Ab::NATURES_ATTENDANTS);
    s.set_hp(ww, 100);
    s.observe(ww)
        .ability(Ab::NATURES_ATTENDANTS)
        .level
        .assert_eq(5);
    s.hero(ww).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.advance(600.ms());
    // Rank 5: 18 HP/s/wisp = 9/pulse/wisp * 9 wisps = 81 HP (+ ~2 regen).
    s.observe(ww).hp.assert_in(Interval::data(
        "Edda rank-5 Nature's Attendants 1 pulse (81) + regen",
        181..=186,
    ));
}

#[test]
fn little_friends_keeps_last_seen_position_when_a_victim_enters_fog() {
    let (mut s, [ench, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(12)
            .skills(&[(Ab::ENCHANT, 4), (Ab::UNTOUCHABLE, 1)])
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(480),
    ])
    .with_fog()
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(ench, Team::Radiant, arena_east(200));

    s.hero(ench)
        .cast_on(Ab::LITTLE_FRIENDS, foe)
        .until_effect(foe, Ef::LITTLE_FRIENDS_ROOT);
    s.observe(creep)
        .has_effect(Ef::LITTLE_FRIENDS)
        .assert_true();

    s.hero(foe).at(arena_east(3200));
    let m = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(m, foe).assert_eq(0);
    s.observe(creep).pos.assert_within(
        arena_east(200),
        Interval::data(
            "creep does not track into fog past 1000u",
            Fixed::from_int(0)..=Fixed::from_int(800),
        ),
    );
}

#[test]
fn enchantress_reset_hero_despawns_converted_units() {
    let (mut s, [ench, _]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(12)
            .skills(&[(Ab::ENCHANT, 4), (Ab::NATURES_ATTENDANTS, 4)]),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(200));
    s.hero(ench)
        .cast_on(Ab::ENCHANT, creep)
        .until_cast()
        .cast(Ab::NATURES_ATTENDANTS)
        .until_cast();
    s.observe(creep).alive.assert_true();
    s.hero(ench).reset_hero();
    s.advance(100.ms());
    s.observe(creep).alive.assert_false();
}
