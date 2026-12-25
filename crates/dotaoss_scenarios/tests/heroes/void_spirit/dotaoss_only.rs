//! What the client is told about Void Spirit: `effect_stat` rows and buff-bar metadata.
//! `observe()` does not read these, so every expected value below was read off live Dota 7029.

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: modifier_void_spirit_dissimilate_phase reports 35 ticks instead of 1.1s: live 1.1s, Rust Some(1.166666667s)"]
fn dissimilate_phase_duration_is_1_1_seconds_in_view() {
    // Live Dota 7029: `modifier_void_spirit_dissimilate_phase` reports `GetDuration() == 1.1` (33
    // ticks), not 35 ticks (`1167ms`).
    let (mut s, [vs, _foe]) = arena_of([
        Seat::rad(Hero::VOID_SPIRIT)
            .level(10)
            .learn(Ab::DISSIMILATE, 4)
            .held()
            .no_auto_attack(),
        dire(Hero::LION, 500).held().no_auto_attack(),
    ]);
    s.hero(vs).cast(Ab::DISSIMILATE).until_cast();
    s.advance(100.ms());
    let view = s.view(vs);
    // Control: phase modifier is active on Void Spirit.
    assert!(view.has_effect(Ef::DISSIMILATE_PHASE));
    assert_eq!(view.effect_duration(Ef::DISSIMILATE_PHASE), Some(1100.ms()));
}

#[test]
#[ignore = "pv3 RED: modifier_void_spirit_resonant_pulse_physical_buff exposes barrier pool as stacks: live GetStackCount=0, Rust 100"]
fn resonant_pulse_barrier_shows_zero_stacks_in_view() {
    // Live Dota 7029: `modifier_void_spirit_resonant_pulse_physical_buff` reports
    // `GetStackCount() == 0` (the barrier pool is not exposed as a stack counter).
    let (mut s, [vs, _foe]) = arena_of([
        Seat::rad(Hero::VOID_SPIRIT)
            .level(10)
            .learn(Ab::RESONANT_PULSE, 4)
            .held()
            .no_auto_attack(),
        dire(Hero::LION, 200).held().no_auto_attack(),
    ]);
    s.hero(vs).cast(Ab::RESONANT_PULSE).until_cast();
    s.advance(300.ms());
    let row = s
        .view(vs)
        .effect(Ef::RESONANT_PULSE_BARRIER)
        .expect("barrier active");
    // Control: 10s duration matches live.
    assert_eq!(
        s.view(vs).effect_duration(Ef::RESONANT_PULSE_BARRIER),
        Some(10.s())
    );
    assert_eq!(row.stacks.unwrap_or(0), 0);
}
