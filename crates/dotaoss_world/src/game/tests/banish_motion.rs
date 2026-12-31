//! Regression tests for AR-4: unified `out_of_world` banish state, Cyclone dispellability +
//! wire `ForcedView` height arc, breakable `PounceLeash`, and forced-motion interruption for
//! `Pounce` and `CrystalCloneHop`.

use dotaoss_core::{ModifierKind, rules};
use dotaoss_proto::{AbilityId, EffectId, Fixed, HeroId, Inflictor, ItemId, Target, Vec2};

use super::support::HeroTestFixture;
use crate::game::{Modifier, UnitOrder, wire_id};

fn test_push(
    source: crate::game::Entity,
    from: Vec2,
    inflictor: Inflictor,
    kind: crate::game::PushKind,
    phase: crate::game::PushPhase,
    aim_dx: i32,
) -> crate::game::Push {
    crate::game::Push {
        source,
        inflictor,
        team: dotaoss_proto::Team::Dire,
        aim: from + Vec2::from_ints(aim_dx, 0),
        speed: Fixed::from_int(1200),
        clear: from,
        effect: None,
        kind,
        phase,
        began: 0,
        lasts: 0,
        landing_tree_radius: 0,
    }
}

fn setup_blocked_kez_grapple() -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::KEZ, 550);
    fx.set_level_and_skills(fx.hero, 7, [1, 4, 4, 1]);
    let origin = fx.pos(fx.hero);
    let mut grid = dotaoss_core::CellGrid::open();
    for x in (origin.x.to_int() + 140..=origin.x.to_int() + 400).step_by(32) {
        for y in (origin.y.to_int() - 256..=origin.y.to_int() + 256).step_by(32) {
            if let Some((cx, cy)) = dotaoss_core::CellGrid::cell_of(Vec2::from_ints(x, y)) {
                grid.close_cell(cx, cy);
            }
        }
    }
    fx.world.clearance = Box::new(crate::game::Clearance::from_cells(grid.clone()));
    fx.world.tree_clearance = Box::new(crate::game::Clearance::from_cells(grid));
    assert!(fx.world.landing_clear(fx.hero, fx.pos(fx.hero)));
    assert!(fx.world.landing_clear(fx.foe, fx.pos(fx.foe)));

    let slot = fx.projected_slot(AbilityId::GRAPPLING_CLAW);
    assert!(fx.world.begin_ability(
        fx.hero,
        crate::game::BookSlot::from_hud(slot),
        Target::Unit(wire_id(fx.foe))
    ));
    for _ in 0..8 {
        fx.step(1);
        if !fx.world.landing_clear(fx.hero, fx.pos(fx.hero)) {
            break;
        }
    }
    assert!(
        !fx.world.landing_clear(fx.hero, fx.pos(fx.hero)),
        "Kez must be mid-pull over blocked terrain"
    );
    fx
}

#[test]
fn grappling_claw_direct_cancel_and_replacement_over_blocked_terrain_land_safely() {
    use crate::game::{PushKind, PushPhase};

    let mut fx = setup_blocked_kez_grapple();
    fx.world.cancel_displaced_motion(fx.hero);
    fx.step(1);
    assert!(fx.world.motion_assist.grapple_pulls.is_empty());
    assert!(!fx.world.push.contains(fx.hero));
    assert!(
        fx.world.landing_clear(fx.hero, fx.pos(fx.hero)),
        "direct cancel_displaced_motion over blocked cells must not strand Kez"
    );

    let mut fx2 = setup_blocked_kez_grapple();
    let blocked_pos = fx2.pos(fx2.hero);
    let replacement = test_push(
        fx2.foe,
        blocked_pos,
        Inflictor::Item(ItemId::FORCE_STAFF),
        PushKind::Displace,
        PushPhase::Ground,
        0,
    );
    assert!(fx2.world.start_forced_motion(fx2.hero, replacement));
    let installed = fx2.world.push.get(fx2.hero).copied().expect("installed");
    assert!(
        fx2.world.landing_clear(fx2.hero, installed.clear),
        "replacement forced motion must preserve prior clear-ground fallback"
    );
    fx2.step(2);
    assert!(
        fx2.world.landing_clear(fx2.hero, fx2.pos(fx2.hero)),
        "replacement forced motion finishing over blocked cells must land Kez clearly"
    );
}

#[test]
fn free_pathing_fallback_never_writes_blocked_fountain_point() {
    use dotaoss_core::{ModFlags, StatDelta};

    let mut fx = HeroTestFixture::new(HeroId::WINTER_WYVERN, 600);
    let mut blocked = dotaoss_core::CellGrid::open();
    for cy in 0..rules::GRID_CELLS {
        for cx in 0..rules::GRID_CELLS {
            blocked.close_cell(cx, cy);
        }
    }
    *fx.world.clearance = crate::game::Clearance::from_cells(blocked.clone());
    *fx.world.tree_clearance = crate::game::Clearance::from_cells(blocked);
    let start = fx.pos(fx.hero);
    fx.world.set_order(fx.hero, UnitOrder::Stand);
    let home = dotaoss_core::fountain_landing_aim(fx.world.map, dotaoss_proto::Team::Radiant);
    assert!(!fx.world.landing_clear(fx.hero, home));

    fx.world.put_modifier(
        fx.hero,
        Modifier::from_delta(
            ModifierKind::stat_mod(
                EffectId::ARCTIC_BURN_FLIGHT,
                StatDelta::ZERO,
                ModFlags::FLIES,
            ),
            Some(fx.hero),
            None,
            Some(30),
        ),
    );
    fx.world.refresh_stats();
    fx.step(1);
    fx.world
        .remove_modifiers_where(fx.hero, crate::game::RemovalReason::Expired, |m| {
            m.kind.effect_id() == EffectId::ARCTIC_BURN_FLIGHT
        });
    fx.step(1);
    assert_ne!(
        fx.pos(fx.hero),
        home,
        "free-pathing fallback must never write a blocked fountain coordinate"
    );
    assert_eq!(
        fx.pos(fx.hero),
        start,
        "when every landing candidate is blocked, unit keeps its position with pending settlement"
    );
}

fn put_timed_effect(
    fx: &mut HeroTestFixture,
    target: crate::game::Entity,
    effect: EffectId,
    ab: AbilityId,
) {
    use dotaoss_core::{ModFlags, StatDelta};
    fx.world.put_modifier(
        target,
        Modifier::from_delta(
            ModifierKind::stat_mod(effect, StatDelta::ZERO, ModFlags::STUNNED),
            Some(fx.hero),
            Some(Inflictor::Ability(ab)),
            Some(30),
        ),
    );
}

#[test]
fn display_only_knockups_project_airborne_without_changing_interrupt_set() {
    use dotaoss_proto::ForcedPhase;

    let mut fx = HeroTestFixture::new(HeroId::RUBICK, 300);
    let target = fx.foe;
    let origin = fx.pos(target);

    // Telekinesis projects airborne for display without joining `is_airborne_knocked_up`.
    put_timed_effect(
        &mut fx,
        target,
        EffectId::TELEKINESIS,
        AbilityId::TELEKINESIS,
    );
    fx.world.rubick.lifts.push(crate::game::TelekinesisLift {
        caster: fx.hero,
        target,
        side: dotaoss_proto::Team::Radiant,
        origin,
        land: origin,
        last_pos: origin,
        max_land: 375,
        radius: 325,
        fall_ticks: 30,
        stun_ticks: 30,
        landing_damage: 0,
        cast_origin: crate::game::CastOrigin::Primary,
        friendly: false,
    });
    let tele = fx.world.hero_forced_view(target).expect("Telekinesis view");
    assert_eq!(tele.phase, ForcedPhase::Airborne);
    assert_eq!(
        tele.inflictor,
        Some(Inflictor::Ability(AbilityId::TELEKINESIS))
    );
    assert!(!fx.world.is_airborne_knocked_up(target));

    // Stacking a base vertical knockup alongside Telekinesis still reports knocked up.
    put_timed_effect(&mut fx, target, EffectId::TORRENT_STUN, AbilityId::TORRENT);
    assert!(fx.world.is_airborne_knocked_up(target));

    // Burrowstrike projects airborne for display without joining `is_airborne_knocked_up`.
    fx.world.rubick.lifts.clear();
    fx.world
        .remove_modifiers_where(target, crate::game::RemovalReason::Expired, |m| {
            matches!(
                m.effect_id(),
                EffectId::TELEKINESIS | EffectId::TORRENT_STUN
            )
        });
    put_timed_effect(
        &mut fx,
        target,
        EffectId::BURROWSTRIKE_STUN,
        AbilityId::BURROWSTRIKE,
    );
    let burrow = fx
        .world
        .hero_forced_view(target)
        .expect("Burrowstrike view");
    assert_eq!(burrow.phase, ForcedPhase::Airborne);
    assert_eq!(
        burrow.inflictor,
        Some(Inflictor::Ability(AbilityId::BURROWSTRIKE))
    );
    assert!(!fx.world.is_airborne_knocked_up(target));
}
