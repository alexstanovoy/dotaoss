//! What the client is told about Mars: the reach of his casts and the names/stacks of his buffs.

use dotaoss_core::effect_def;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Seat, SeatHandle, TestServer, UnitHandle, UnitSnap, arena_east,
};

#[test]
fn arena_of_blood_reach_includes_an_aether_lens() {
    let (mut s, [mars]) = TestServer::arena([Seat::rad(HeroId::MARS)
        .level(12)
        .learn(Ab::ARENA_OF_BLOOD, 1)])
    .build();
    let reach = |s: &TestServer| s.view(mars).ability(Ab::ARENA_OF_BLOOD).range();
    assert_eq!(reach(&s), Some(400));
    s.hero(mars).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(600));
}

#[test]
fn arena_of_blood_regen_modifier_has_the_name_of_dota() {
    // Live Dota 7029 `FindAllModifiers()` on an ally inside L25L Arena of Blood:
    // `modifier_mars_arena_of_blood_buff` (dur 0.50).
    let (mut s, [mars, ally]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(25)
            .learn(Ab::ARENA_OF_BLOOD, 3)
            .talent(TalentSlot::of::<6>()),
        Seat::rad(HeroId::SVEN).east(200),
    ])
    .passive()
    .build();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(200))
        .until_cast();
    s.advance(400.ms());
    let told = s
        .view(ally)
        .effect(Ef::MARS_ARENA_REGEN)
        .and_then(|row| effect_def(row.id))
        .map(|def| def.key);
    assert_eq!(told, Some("modifier_mars_arena_of_blood_buff"));
}

#[test]
fn dauntless_modifier_has_the_name_of_dota() {
    // Live Dota 7029 `FindAllModifiers()` on Mars with 2+ enemies in 900u:
    // `modifier_mars_dauntless_effect` (dur 0.50).
    let (mut s, [mars, _f1, _f2]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(1),
        Seat::dire(HeroId::LION).east(250),
        Seat::dire(HeroId::LINA).east(300),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    let told = s
        .view(mars)
        .effect(Ef::MARS_DAUNTLESS)
        .and_then(|row| effect_def(row.id))
        .map(|def| def.key);
    assert_eq!(told, Some("modifier_mars_dauntless_effect"));
}

#[test]
fn dauntless_modifier_tells_its_excess_enemy_stack_count() {
    // Live Dota 7029 `modifier_mars_dauntless_effect:GetStackCount()`:
    // 0 with 0..1 enemies, 1 with 2 enemies, 2 with 3 enemies within 900u.
    let (mut s, [mars, _f1, _f2, _f3]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(1),
        Seat::dire(HeroId::LION).east(250),
        Seat::dire(HeroId::LINA).east(300),
        Seat::dire(HeroId::SVEN).east(350),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    let row = s
        .view(mars)
        .effect(Ef::MARS_DAUNTLESS)
        .expect("control: Dauntless buff is active");
    assert_eq!(row.stacks, Some(2));
}

/// `mine` at the middle of the arena against a level 10 Lone Druid far off, whose Spirit Bear
/// stands `dx` to the east.
fn against_a_bear(mine: Seat, dx: i32) -> (TestServer, [SeatHandle; 2], UnitHandle) {
    let (mut s, [me, druid]) = TestServer::arena([
        mine,
        Seat::dire(HeroId::LONE_DRUID).offset(0, 1300).level(10),
    ])
    .passive()
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(dx)).hold();
    s.advance(100.ms());
    (s, [me, druid], bear)
}

/// The name Dota's clients know `effect` by, as the row of it that `unit` wears tells.
fn told_name(unit: UnitSnap<'_>, effect: Ef) -> Option<&'static str> {
    let row = unit.effect(effect)?;
    effect_def(row.id).map(|def| def.key)
}

#[test]
#[ignore = "pv3 RED: The Arena of Blood regeneration talent passes allied creeps by"]
fn arena_of_blood_regeneration_reaches_an_allied_lane_creep() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(25)
            .learn(Ab::ARENA_OF_BLOOD, 3)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(mars, Team::Radiant, arena_east(150));
    s.unit(creep).hold();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(100))
        .until_cast();
    s.advance(500.ms());
    // Control: Mars himself has it.
    s.observe(mars)
        .has_effect(Ef::MARS_ARENA_REGEN)
        .assert_true();
    s.observe(creep)
        .has_effect(Ef::MARS_ARENA_REGEN)
        .assert_true();
}

/// Mars with the Scepter in his own Arena, which holds an enemy Spirit Bear.
fn scepter_arena_over_a_bear() -> (TestServer, SeatHandle, UnitHandle) {
    let mars = Seat::rad(HeroId::MARS)
        .level(18)
        .learn(Ab::ARENA_OF_BLOOD, 3)
        .scepter();
    let (mut s, [mars, _druid], bear) = against_a_bear(mars, 200);
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(1))
        .until_cast();
    s.advance(300.ms());
    (s, mars, bear)
}

#[test]
#[ignore = "pv3 RED: The fall of a Spirit Bear in the Scepter's Arena feeds nobody"]
fn arena_of_blood_scepter_feeds_mars_when_a_spirit_bear_falls_inside() {
    let (mut s, mars, bear) = scepter_arena_over_a_bear();
    s.kill_unit_attributed(mars, bear);
    s.advance(200.ms());
    s.observe(mars)
        .has_effect(Ef::MARS_ARENA_KILL_BUFF)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: The Arena of Blood damage buff goes by a name Dota does not know"]
fn arena_of_blood_scepter_buff_has_the_name_of_dota() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(18)
            .learn(Ab::ARENA_OF_BLOOD, 3)
            .scepter(),
        Seat::dire(HeroId::LION).east(200),
    ])
    .passive()
    .build();
    s.hero(mars)
        .cast_on(Ab::ARENA_OF_BLOOD, arena_east(1))
        .until_cast();
    s.advance(300.ms());
    s.hero(mars).hit(foe, 5000, DamageKind::Pure);
    s.advance(200.ms());
    assert_eq!(
        told_name(*s.view(mars), Ef::MARS_ARENA_KILL_BUFF),
        Some("modifier_mars_arena_kill_buff")
    );
}

#[test]
#[ignore = "pv3 RED: The damage of God's Rebuke is told as that of a plain attack"]
fn gods_rebuke_is_the_damage_of_the_ability() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(18).learn(Ab::GODS_REBUKE, 4),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(20)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(Ab::GODS_REBUKE, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    // Control: he is hurt.
    s.observe_damage_since(mark, foe).assert_gt(0);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::GODS_REBUKE)
        .assert_gt(0);
}
