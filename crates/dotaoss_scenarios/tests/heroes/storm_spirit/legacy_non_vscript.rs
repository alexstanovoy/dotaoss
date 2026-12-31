//! Non-oracle-replayable legacy tests for Storm Spirit:
//! - Fog of war unobstructed vision tests (`.with_fog()`).
//! - Ability Draft Meepo clone Galvanized death-loss test.
//! - ResetHero teardown, mid-zip attack windup phase wire check, exact Q16.16 `mana_regen` field check,
//!   and Brewmaster Storm Brewling dispel test parked in this hero module.

use dotaoss_core::rules;
use dotaoss_proto::{ActionPhase, DraftedKit, SlotId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::STORM_SPIRIT)
}

#[test]
fn storm_can_attack_mid_zip() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18).learn(Ab::BALL_LIGHTNING, 3).refresh(),
        pudge_at(300).passive(),
    ]);

    s.hero(hero)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(1500))
        .until_effect(hero, Ef::BALL_LIGHTNING);
    let mark = s.checkpoint();
    s.hero(hero).attack(foe);
    let swung = s.observe_until(
        "Storm swings mid-zip",
        |s| {
            matches!(
                s.view(hero).action.map(|p| p.phase),
                Some(ActionPhase::AttackWindup | ActionPhase::AttackBackswing)
            )
        },
        |s| !s.view(hero).has_effect(Ef::BALL_LIGHTNING),
    );
    let launched = s.events_for(hero).since(mark).attack_launched().any();
    assert!(swung || launched, "Storm must be able to swing mid-zip");
}

#[test]
fn ball_lightning_rejects_an_invulnerable_unit_target() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(6).learn(Ab::BALL_LIGHTNING, 1),
        pudge_at(500).item("item_cyclone"),
    ]);
    s.hero(foe).use_item_on("item_cyclone", foe).until_cast();
    let start_pos = s.view(hero).pos;
    let foe_id = s.entity_of(hero, foe).unwrap();
    s.measure(hero, |s| {
        s.hero(hero)
            .try_cast_on(Ab::BALL_LIGHTNING, Target::Unit(foe_id))
            .allow_rejected();
        s.advance(200.ms());
    })
    .casts()
    .ability(Ab::BALL_LIGHTNING)
    .assert_none();
    assert_eq!(s.view(hero).pos, start_pos);
    s.expect_no_effect(hero, Ef::BALL_LIGHTNING);
}

#[test]
fn dotaoss_bug_galvanized_level_milestones_grant_only_temporary_regen() {
    let (mut s, [hero, _]) = duel(me(), pudge_at(1500));
    for level in [3, 6, 9] {
        let needed = rules::XP_THRESHOLDS[level - 1] - s.player(hero).xp();
        s.hero(hero).experience(needed as u32);
        let v = s.view(hero);
        assert_eq!(usize::from(v.level), level);
        // A twentieth of the intelligence a second, taken of all of it and cut once.
        let base = v.attributes.intelligence.mul_ratio(1, 20 * 30);
        let charge = Fixed::from_ratio((level / 3) as i32, 4 * 30);
        assert_eq!(v.mana_regen, (base + charge).mul_ratio(30, 1));
    }
}

#[test]
fn galvanized_keeps_earned_regen_through_break_and_loses_temp_stacks_on_death() {
    let (mut s, [hero, foe]) = TestServer::arena([me().level(10), pudge_at(300)])
        .fixed_respawn(0.5.s())
        .facing_each_other()
        .passive()
        .build();
    let regen_base = s.view(hero).mana_regen;

    for _ in 0..3 {
        s.hero(foe).at(arena_east(300));
        s.kill_credited(hero, foe);
        s.wait_death(foe);
        s.wait_respawn(foe);
    }
    let regen_after_kill = s.view(hero).mana_regen;
    assert!(regen_after_kill > regen_base);

    s.hero(foe).at(arena_east(300));
    s.break_passives(hero, 5.s());
    assert_eq!(s.view(hero).mana_regen, regen_after_kill);

    s.deal_damage(foe, hero, 10_000, Dk::Pure);
    s.wait_death(hero);
    s.wait_respawn(hero);
    s.hero(hero).at(ARENA_WEST);
    s.advance(3.5.s());
    let regen_after_death = s.view(hero).mana_regen;
    assert!(regen_after_death > regen_base && regen_after_death < regen_after_kill);
}

#[test]
fn storm_spirit_talents_and_reset_teardown_work_cleanly() {
    let (mut s, [hero, _foe]) = duel(me().level(25).learn(Ab::STATIC_REMNANT, 4), pudge_at(800));
    s.hero(hero).cast(Ab::STATIC_REMNANT).until_cast();
    let cd_before = s.view(hero).ability_cooldown_remaining(Ab::STATIC_REMNANT);

    s.hero(hero)
        .talent(TalentSlot::of::<4>())
        .refresh()
        .cast(Ab::STATIC_REMNANT)
        .until_cast();
    let cd_after = s.view(hero).ability_cooldown_remaining(Ab::STATIC_REMNANT);
    assert!(cd_after < cd_before && cd_after >= 2230.ms() && cd_after <= 2270.ms());

    s.hero(hero).reset_hero();
    s.advance(1.s());
}

#[test]
fn drafted_galvanized_loses_main_heros_temporary_charge_when_clone_dies() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [Ab::STATIC_REMNANT, Ab::ELECTRIC_VORTEX, Ab::OVERLOAD],
            Ab::DIVIDED_WE_STAND,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [main, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(0.5.s())
        .ability_draft(kits)
        .facing_each_other()
        .passive()
        .seats([
            me().at(ARENA_WEST).level(12).learn(Ab::DIVIDED_WE_STAND, 1),
            pudge_at(300),
        ])
        .build();
    let clone = s.require_unit(main, |u| {
        !u.is_illusion && u.hero == Some(Hero::STORM_SPIRIT)
    });

    let regen0 = s.view(main).mana_regen;
    for _ in 0..3 {
        s.hero(foe).at(arena_east(300));
        s.kill_credited(main, foe);
        s.wait_death(foe);
        s.wait_respawn(foe);
    }
    let regen_after_kill = s.view(main).mana_regen;
    s.expect_effect(main, Ef::GALVANIZED);
    assert!(regen_after_kill > regen0);

    s.hero(foe).at(arena_east(300));
    s.deal_damage(foe, clone, 10_000, Dk::Pure);
    s.wait_death(main);
    s.wait_respawn(main);
    s.hero(main).at(ARENA_WEST);
    s.advance(3.5.s());
    assert!(s.view(main).mana_regen > regen0 && s.view(main).mana_regen < regen_after_kill);
}

#[test]
fn storm_brewling_dispel_magic_dispels_invulnerable_cyclone_target() {
    let (mut s, [brew, axe]) = arena_of([
        Seat::rad(Hero::BREWMASTER)
            .level(18)
            .learn(Ab::PRIMAL_SPLIT, 3),
        axe_at(250).passive(),
    ]);
    s.hero(axe).root_self(20.s());
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let storm = s.wait_spawn(brew, "Storm Brewling", |u| {
        u.abilities.iter().any(|a| a.id == Ab::STORM_CYCLONE)
    });
    s.unit(storm)
        .cast_on(Ab::STORM_CYCLONE, axe)
        .until_effect(axe, Ef::STORM_CYCLONE);
    let axe_pos = s.view(axe).pos;
    s.unit(storm)
        .cast_on(Ab::DISPEL_MAGIC, axe_pos)
        .until_cast();
    s.wait_effect_end(axe, Ef::STORM_CYCLONE);
}

#[test]
fn static_remnant_and_ball_lightning_grant_unobstructed_vision() {
    let (mut s, [storm, axe]) =
        TestServer::arena([me().level(8).learn(Ab::STATIC_REMNANT, 4), axe_at(460)])
            .with_fog()
            .build();
    let (remnant_spot, loot_spot) = (arena_east(400), arena_east(460));
    s.hero(axe)
        .item("item_branches")
        .at(loot_spot)
        .drop_item("item_branches", loot_spot);
    s.wait_for_loot(axe, "item_branches", 2.s());
    s.hero(axe).at(arena_east(-400));

    s.hero(storm)
        .at(remnant_spot)
        .cast_on(Ab::STATIC_REMNANT, remnant_spot)
        .until_cast();
    s.advance(150.ms());
    s.hero(storm).at(east(loot_spot, 1900));
    s.advance(350.ms());
    assert!(
        s.view_of(storm)
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)))
    );

    s.hero(storm).learn(Ab::BALL_LIGHTNING, 1);
    s.time_of_day(true);
    let zip_loot = arena_offset(1500, 250);
    s.hero(axe)
        .item("item_branches")
        .at(zip_loot)
        .drop_item("item_branches", zip_loot);
    s.wait_for_loot(axe, "item_branches", 2.s());
    s.hero(axe).at(arena_east(-400));
    s.hero(storm)
        .at(arena_east(2000))
        .refresh()
        .cast_on(Ab::BALL_LIGHTNING, arena_east(1000))
        .until_cast();
    s.wait_until(1.5.s(), "Ball Lightning flight reveals loot", |s| {
        s.view_of(storm)
            .loot
            .iter()
            .any(|l| l.pos.within(zip_loot, Fixed::from_int(32)))
    });
}
