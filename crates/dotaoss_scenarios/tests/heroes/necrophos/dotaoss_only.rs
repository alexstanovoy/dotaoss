//! What the client is told about Necrophos: modifier stat rows, Sadist stack folding,
//! and told cast range with Aether Lens (read off live Dota 7.42a build 7029).

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, effect};

#[test]
fn necrophos_effects_have_the_numbers_their_tooltips_print() {
    use dotaoss_core::{EffectStat, Laying, effect_stat};

    // Stock `AbilityValues`: Ghost Shroud R4 (-20% MR, +75% heal amp), Ghost Shroud Aura R4
    // (-25% MS), Heartstopper Aura R4 (2.3% decay), Sadist (3.3 + 0.2/lvl regen),
    // Reaper's Scythe kill counter R3 (+3 HP & mana regen per kill).
    let ghost = effect_stat(
        effect("modifier_necrolyte_ghost_shroud_active"),
        &Laying::unbonused(3),
    );
    assert_eq!(
        ghost.map(|s| (s.delta.magic_resist_pct, s.delta.heal_amp_pct)),
        Some((-20, 75))
    );
    let aura = effect_stat(
        effect("modifier_necrolyte_ghost_shroud_aura_effect"),
        &Laying::unbonused(3),
    );
    assert_eq!(aura.map(|s| s.delta.move_speed_bp), Some(-2500));
    let heartstopper = effect_stat(
        effect("modifier_necrolyte_heartstopper_aura_effect"),
        &Laying::unbonused(3),
    );
    assert!(
        heartstopper.is_some_and(|s| s != EffectStat::ZERO),
        "expected non-zero Heartstopper Aura stat row, got {heartstopper:?}"
    );
    let sadist = effect_stat(
        effect("modifier_necrolyte_sadist_counter"),
        &Laying::unbonused(0).with_stacks(1).with_caster_level(1),
    );
    assert!(
        sadist.is_some_and(
            |s| s.delta.hp_regen_hundredths >= 300 || s.hp_regen > dotaoss_proto::Fixed::ZERO
        ),
        "expected positive Sadist regen stat row, got {sadist:?}"
    );
    let scythe = effect_stat(
        effect("modifier_necrolyte_reapers_scythe_kill_counter"),
        &Laying::unbonused(2).with_stacks(1),
    );
    assert_eq!(
        scythe.map(|s| (s.delta.hp_regen_hundredths, s.delta.mana_regen_hundredths)),
        Some((300, 300))
    );
}

#[test]
fn sadist_stacks_fold_into_one_counter_row() {
    // Live Dota 7029: killing a hero (4 stacks) and then a creep (1 stack) leaves ONE
    // `modifier_necrolyte_sadist_counter` row with `GetStackCount() == 5`, not two separate rows.
    let (mut s, [necro, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS).level(10),
        Seat::dire(HeroId::LION).east(300),
        Seat::dire(HeroId::SVEN).east(450),
    ])
    .passive()
    .build();

    s.kill_credited(necro, foe1);
    s.wait_death(foe1);
    s.advance(100.ms());
    // Control: after 1 kill, one Sadist counter row is shown with 4 stacks.
    let rows_one: Vec<_> = s
        .view(necro)
        .effects
        .iter()
        .filter(|e| e.id == Ef::NECROPHOS_SADIST_COUNTER)
        .copied()
        .collect();
    assert_eq!(rows_one.len(), 1);
    assert_eq!(rows_one[0].stacks, Some(4));

    s.kill_credited(necro, foe2);
    s.wait_death(foe2);
    s.advance(100.ms());
    let rows_two: Vec<_> = s
        .view(necro)
        .effects
        .iter()
        .filter(|e| e.id == Ef::NECROPHOS_SADIST_COUNTER)
        .copied()
        .collect();
    assert_eq!(rows_two.len(), 1);
    assert_eq!(rows_two[0].stacks, Some(8));
}

#[test]
fn reapers_scythe_and_death_seeker_told_reach_include_an_aether_lens() {
    // Live Dota 7029: `GetEffectiveCastRange` for Reaper's Scythe and Death Seeker is 600 bare
    // and 800 with an Aether Lens (+200).
    let (mut s, [necro, _]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(18)
            .learn(Ab::REAPERS_SCYTHE, 3)
            .shard(),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let ranges = |s: &TestServer| {
        [
            s.view(necro).ability(Ab::REAPERS_SCYTHE).range(),
            s.view(necro).ability(Ab::DEATH_SEEKER).range(),
        ]
    };
    // Control: bare cast range is 600 for both abilities.
    assert_eq!(ranges(&s), [Some(600), Some(600)]);

    s.hero(necro).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(ranges(&s), [Some(800), Some(800)]);
}

#[test]
#[ignore = "pv3 RED: Reaper's Scythe permanent kill counter uses an invented modifier key (live: modifier_necrolyte_reapers_scythe_respawn_time; dotaoss: modifier_necrolyte_reapers_scythe_kill_counter)"]
fn reapers_scythe_kill_counter_has_the_name_of_dota() {
    let (mut s, [necro, foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(18)
            .learn(Ab::REAPERS_SCYTHE, 3),
        Seat::dire(HeroId::LION).east(300),
    ])
    .passive()
    .build();
    s.set_hp(foe, 10);
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.wait_death(foe);
    s.advance(100.ms());
    // Control: the permanent Reaper's Scythe counter modifier is on Necrophos.
    assert!(
        s.view(necro)
            .has_effect(Ef::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER)
    );
    // Live Dota 7029: `modifier_necrolyte_reapers_scythe_respawn_time`.
    assert_eq!(
        effect_def(Ef::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER).map(|d| d.key),
        Some("modifier_necrolyte_reapers_scythe_respawn_time")
    );
}

#[test]
fn reapers_scythe_kill_counter_counts_kills_not_regen_points() {
    // Live Dota 7029: after 1 R3 Reaper's Scythe kill (+3 permanent HP/MP regen),
    // `modifier_necrolyte_reapers_scythe_respawn_time` reports `GetStackCount() == 1` (kills),
    // whereas dotaoss reports `Some(3)` (the accumulated HP regen amount).
    let (mut s, [necro, foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(18)
            .learn(Ab::REAPERS_SCYTHE, 3),
        Seat::dire(HeroId::LION).east(300),
    ])
    .passive()
    .build();
    s.set_hp(foe, 10);
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.wait_death(foe);
    s.advance(100.ms());
    assert!(
        s.view(necro)
            .has_effect(Ef::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER)
    );
    assert_eq!(
        s.view(necro)
            .effect_stacks(Ef::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER),
        Some(1)
    );
}

#[test]
#[ignore = "pv3 RED: Death Seeker mid-flight hide modifier uses an invented key (live: modifier_death_seeker_out_of_world; dotaoss: modifier_necrolyte_death_seeker)"]
fn death_seeker_hide_has_the_name_of_dota() {
    let (mut s, [necro, foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(12)
            .learn(Ab::DEATH_PULSE, 4)
            .shard(),
        Seat::dire(HeroId::SVEN).east(550),
    ])
    .passive()
    .build();
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, foe).until_cast();
    s.advance(150.ms());
    // Control: Necrophos carries the Death Seeker hide modifier mid-flight.
    assert!(s.view(necro).has_effect(Ef::NECROPHOS_DEATH_SEEKER_HIDE));
    // Live Dota 7029: `modifier_death_seeker_out_of_world`.
    assert_eq!(
        effect_def(Ef::NECROPHOS_DEATH_SEEKER_HIDE).map(|d| d.key),
        Some("modifier_death_seeker_out_of_world")
    );
}

#[test]
fn reapers_scythe_mixed_rank_kills_report_exact_accumulated_regen() {
    use dotaoss_core::{Laying, effect_stat};

    // Regression (`R3-490` / P2-4): 1 kill at Rank 1 (+1 regen) + 1 kill at Rank 3 (+3 regen)
    // yields +4/s permanent HP & mana regen (not 2 * 3 = 6/s). Passing accumulated regen via
    // `Laying::with_kept` reports exact 4.0/s in `effect_stat` and matches live world regen.
    let kept = [4];
    let mixed = effect_stat(
        Ef::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER,
        &Laying::unbonused(2).with_stacks(2).with_kept(&kept),
    );
    assert_eq!(
        mixed.map(|s| (s.delta.hp_regen_hundredths, s.delta.mana_regen_hundredths)),
        Some((400, 400))
    );

    let (mut s, [necro, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(18)
            .learn(Ab::REAPERS_SCYTHE, 1),
        Seat::dire(HeroId::LION).east(300),
        Seat::dire(HeroId::SVEN).east(420),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let base_hp_regen = s.view(necro).hp_regen;
    let base_mp_regen = s.view(necro).mana_regen;

    // Kill 1 at Rank 1 (+1 HP/MP regen).
    s.set_hp(foe1, 10);
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe1).until_cast();
    s.wait_death(foe1);
    // Let Sadist expire (8s) so only permanent Scythe regen remains, and level Scythe to Rank 3.
    s.advance(9.s());
    s.hero(necro)
        .learn(Ab::REAPERS_SCYTHE, 2)
        .refresh_hero(true, true);
    // Kill 2 at Rank 3 (+3 HP/MP regen -> total +4, not 2 * 3 = +6).
    s.set_hp(foe2, 10);
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe2).until_cast();
    s.wait_death(foe2);
    s.advance(9.s());

    assert_eq!(
        s.view(necro)
            .effect_stacks(Ef::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER),
        Some(2)
    );
    let hp_gain = s.view(necro).hp_regen - base_hp_regen;
    let mp_gain = s.view(necro).mana_regen - base_mp_regen;
    let lo = dotaoss_proto::Fixed::from_ratio(395, 100);
    let hi = dotaoss_proto::Fixed::from_ratio(405, 100);
    assert!(
        (lo..=hi).contains(&hp_gain),
        "expected +4.0 HP/s from 1 R1 + 1 R3 Scythe kill (not +6.0), got {hp_gain}"
    );
    assert!(
        (lo..=hi).contains(&mp_gain),
        "expected +4.0 MP/s from 1 R1 + 1 R3 Scythe kill (not +6.0), got {mp_gain}"
    );
}
