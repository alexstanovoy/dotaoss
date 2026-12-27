//! Genuinely non-VScript-replayable legacy Beastmaster tests preserved intact:
//! 1. `raptors_turn_invisible_with_a_shadow_bladed_beastmaster` — requires `.with_fog()` (unsupported in VScript).
//! 2. `thunderhide_lizard_missile_model_and_wild_axes_tree_felling_and_reset_teardown` — checks
//!    `ProjectileModel::Neutral`, `planted_trees.len()`, and `Cheat::ResetHero` (all non-VScript internals).

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, Inflictor, ItemId, ProjectileModel, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn raptors_turn_invisible_with_a_shadow_bladed_beastmaster() {
    let (mut s, [b, lion]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            Seat::rad(HeroId::BEASTMASTER)
                .at(ARENA_WEST)
                .learn(Ab::SUMMON_RAPTOR, 1)
                .item(ItemId::SHADOW_BLADE),
            Seat::dire(HeroId::LION).east(-500),
        ])
        .build();
    s.hero(b).cast(Ab::SUMMON_RAPTOR).until_cast();
    let seen = |s: &TestServer| {
        s.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .count()
    };
    s.wait_until(2.s(), "Lion sees raptors", |s| seen(s) > 0);
    s.hero(b).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_until(3.s(), "Shadow Blade hides BM + Raptors", |s| {
        s.entity_of(lion, b).is_none() && seen(s) == 0
    });
}

#[test]
fn thunderhide_lizard_missile_wild_axes_planted_trees_and_reset_teardown() {
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(18)
            .skills(&[
                (Ab::WILD_AXES, 4),
                (Ab::SUMMON_RAZORBACK, 4),
                (Ab::SUMMON_RAPTOR, 4),
            ])
            .scepter()
            .held(),
        Seat::dire(HeroId::PUDGE).east(350).held(),
    ])
    .build();

    // Planted tree felled by Wild Axes.
    s.plant_tree(b, arena_east(180));
    let trees0 = s.view_of(b).planted_trees.len();
    let fpos = s.view(foe).pos;
    s.hero(b).cast_on(Ab::WILD_AXES, fpos).until_hit_on(foe);
    assert!(s.view_of(b).planted_trees.len() < trees0);
    s.expect_effect(foe, Ef::WILD_AXES_AMP);

    // Thunderhide shoots BigThunderLizard projectile model.
    s.hero(b)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_RAPTOR)
        .until_cast()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let hide = s.find_units(b, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SUMMON_THUNDERHIDE)) && u.hp > 0
    })[0];
    s.unit(hide).attack(foe);
    s.wait_until(2.s(), "Thunderhide projectile", |s| {
        s.view_of(b)
            .projectiles
            .iter()
            .any(|p| p.model == Some(ProjectileModel::Neutral(NeutralKind::BigThunderLizard.id())))
    });

    // ResetHero cleans up all summons cleanly.
    s.hero(b).reset_hero();
    assert!(s.summons_of(b).is_empty());
}
