//! Echo Sabre (`item_echo_sabre`) parity checks not expressible via VScript export: `effect_stat`
//! tooltip rows and attacking placed enemy Observer Wards (no VScript ward-binder in testkit).
//! Both expectations were measured live on Dota 7.42a (`build 7029`).

use dotaoss_proto::{EffectId as Ef, HeroId, Team, Ticks};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset, item};

#[test]
#[ignore = "pv3 RED: Echo Sabre does not proc its 5s cooldown and follow-up haste on enemy Observer Wards (live 7029 cd 5.00s, haste true; dotaoss cd 0s, haste false)"]
fn echo_sabre_procs_cooldown_and_haste_on_enemy_observer_ward() {
    let (mut s, [axe, lion_ranged, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_echo_sabre")
            .item("item_gem"),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_offset(0, 140))
            .item("item_echo_sabre"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_ward_observer"),
    ])
    .passive()
    .build();

    s.hero(foe)
        .use_item_on("item_ward_observer", arena_east(130))
        .until_cast();
    s.advance(100.ms());
    let ward = *s
        .observer_wards(axe, Team::Dire)
        .first()
        .expect("Dire Observer Ward placed");
    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(100.ms());

    // Control: ranged hero attacking the Observer Ward does NOT trigger Echo Sabre.
    s.hero(lion_ranged).attack(ward).until_hit_on(ward);
    s.hero(lion_ranged).stop();
    let lion_cd = s
        .view(lion_ranged)
        .items
        .iter()
        .flatten()
        .find(|it| it.id == item("item_echo_sabre"))
        .expect("ranged Echo Sabre")
        .cooldown_left();
    assert_eq!(lion_cd, Ticks::ZERO);

    // Live Dota 7029: melee hero attacking an enemy Observer Ward triggers Echo Sabre's 5.0s CD
    // (150 ticks at 30 Hz) and grants modifier_temp_attack_speed_boosted (has_haste=true, cd=5.00s).
    s.hero(axe).attack(ward).until_hit_on(ward);
    s.hero(axe).stop();
    let axe_view = s.view(axe);
    let has_haste = axe_view
        .effects
        .iter()
        .any(|e| e.id == Ef::ECHO_SABRE_HASTE);
    let axe_cd = axe_view
        .items
        .iter()
        .flatten()
        .find(|it| it.id == item("item_echo_sabre"))
        .expect("melee Echo Sabre")
        .cooldown_left();
    assert!(
        has_haste && axe_cd >= Ticks::new(135),
        "Echo Sabre must proc haste and 5s CD on enemy Observer Ward (got has_haste={has_haste}, cd={axe_cd:?})"
    );
}
