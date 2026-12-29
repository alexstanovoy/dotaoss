//! Echo Sabre (`item_echo_sabre`) parity checks not expressible via VScript export: `effect_stat`
//! tooltip rows and attacking placed enemy Observer Wards (no VScript ward-binder in testkit).
//! Both expectations were measured live on Dota 7.42a (`build 7029`).

use dotaoss_proto::{EffectId as Ef, HeroId, Team, Ticks};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset, item};

#[test]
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

#[test]
fn echo_sabre_haste_clears_when_item_leaves_active_inventory() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_echo_sabre"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(130))
            .item("item_heart"),
    ])
    .passive()
    .build();
    let base_as = s.view(axe).attack_speed;

    // 1. Drop Echo Sabre after proccing: haste and attack speed bonus end immediately.
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.hero(axe).stop();
    s.observe(axe)
        .has_effect(Ef::ECHO_SABRE_HASTE)
        .assert_true();
    assert!(s.view(axe).attack_speed > base_as);

    s.hero(axe).drop_item("item_echo_sabre", arena_east(40));
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::ECHO_SABRE_HASTE)
        .assert_false();
    assert_eq!(s.view(axe).attack_speed, base_as);

    // 2. Backpack Echo Sabre after proccing: haste ends immediately too.
    s.hero(axe).item("item_echo_sabre").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.hero(axe).stop();
    s.observe(axe)
        .has_effect(Ef::ECHO_SABRE_HASTE)
        .assert_true();

    s.hero(axe).backpack("item_echo_sabre", 0);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::ECHO_SABRE_HASTE)
        .assert_false();
    assert_eq!(s.view(axe).attack_speed, base_as);

    // 3. Disassemble Echo Sabre after proccing: haste ends immediately too.
    s.hero(axe).move_item(
        dotaoss_proto::ItemSlot::of::<6>(),
        dotaoss_proto::ItemSlot::of::<0>(),
    );
    s.advance(7.s());
    s.hero(axe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.hero(axe).stop();
    s.observe(axe)
        .has_effect(Ef::ECHO_SABRE_HASTE)
        .assert_true();

    s.hero(axe).disassemble("item_echo_sabre");
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::ECHO_SABRE_HASTE)
        .assert_false();
    assert_eq!(s.view(axe).attack_speed, base_as);
}
