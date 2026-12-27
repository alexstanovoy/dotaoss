//! What the client is told about Mars: the reach of his casts and the names/stacks of his buffs.

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 600 with an Aether Lens, dotaoss 400"]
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
#[ignore = "pv3 RED: L25L Arena of Blood regen buff goes by a name Dota 7029 gives to none: live modifier_mars_arena_of_blood_buff, dotaoss modifier_mars_arena_of_blood_regen"]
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
#[ignore = "pv3 RED: Mars Dauntless active buff goes by the emitter name instead of Dota 7029's buff key: live modifier_mars_dauntless_effect, dotaoss modifier_mars_dauntless"]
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
#[ignore = "pv3 RED: Mars Dauntless buff row reports no stack count for excess nearby enemies: live 2 with 3 enemies in 900u, dotaoss None"]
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
