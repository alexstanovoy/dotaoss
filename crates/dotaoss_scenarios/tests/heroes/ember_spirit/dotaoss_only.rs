//! What Ember Spirit's client is told, read off live Dota 7.42a (build 7029) with
//! `FindAllModifiers`, `GetStackCount` and `GetDuration`.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_offset};

/// Live holds one `modifier_ember_spirit_fire_remnant_timer`, "Fire Remnants expire after 45
/// seconds", for each Remnant.
#[test]
#[ignore = "pv3 RED: no effect tells when a Fire Remnant runs out: live counts 45 s down for each of two, dotaoss for none"]
fn each_fire_remnant_counts_down_on_ember() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    for dx in [300, 600] {
        s.hero(ember)
            .cast_on(Ab::FIRE_REMNANT, arena_offset(dx, 200))
            .until_cast();
        s.advance(700.ms());
    }
    // Control: two of the three charges are out.
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 1);
    let clocks: Vec<u32> = s
        .view(ember)
        .as_view()
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(Inflictor::Ability(Ab::FIRE_REMNANT)))
        .filter_map(|e| e.ticks_total)
        .map(|t| t.count())
        .collect();
    assert_eq!(clocks, [45 * 30; 2]);
}

/// What is left of a barrier is told by `barriers`; Dota's icon has no number.
#[test]
#[ignore = "pv3 RED: Flame Guard's icon is told what is left of its barrier as a count of stacks: live reads 0, dotaoss 300"]
fn flame_guard_is_not_told_as_stacked() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::FLAME_GUARD, 4),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
    s.advance(300.ms());
    // Control: the barrier is told where it belongs.
    assert!(s.view(ember).barrier_remaining(Ef::FLAME_GUARD) > 0);
    assert_eq!(s.view(ember).effect_stacks(Ef::FLAME_GUARD).unwrap_or(0), 0);
}
