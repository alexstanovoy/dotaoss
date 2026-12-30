//! What a push does where it ends.

use dotaoss_proto::{Fixed, HeroId, Inflictor, ItemId, Team, Vec2};

use crate::game::tests::support::HeroTestFixture;
use crate::game::{ArenaOfBlood, Entity, Push, PushKind, PushPhase};

/// An Arena of Blood of the other side about `center`.
fn arena(owner: Entity, center: Vec2, radius: i32) -> ArenaOfBlood {
    ArenaOfBlood {
        owner,
        team: Team::Dire,
        center,
        radius: Fixed::from_int(radius),
        formation_left: 0,
        remaining_ticks: 100,
        spear_damage: 0,
        spear_wall_dist: Fixed::ZERO,
        spear_interval: 30,
        health_regen_tenths: 0,
        scepter: false,
        kill_buff_ticks: 0,
        kill_buff_damage_bp: 0,
        kill_buff_heal_pct: 0,
        trapped: Vec::new(),
        spear_cooldowns: Vec::new(),
        zone_id: 1,
    }
}

/// Ends a push of the hero 400 to the east of where it stands, and tells whether the tree there
/// still stands.
fn tree_outlasts_push(walled: bool) -> bool {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 900);
    let (hero, foe, from) = (f.hero, f.foe, f.pos(f.hero));
    let aim = from + Vec2::from_ints(400, 0);
    f.world.trees.plant(aim, 600);
    f.world.lay_forest();
    if walled {
        // Its wall stands 150 to the east of the hero, who is within.
        let center = from - Vec2::from_ints(400, 0);
        f.world.mars.arenas.push(arena(foe, center, 550));
    }
    let push = Push {
        source: foe,
        inflictor: Inflictor::Item(ItemId::FORCE_STAFF),
        team: Team::Dire,
        aim,
        speed: Fixed::from_int(1_200),
        clear: from,
        effect: None,
        kind: PushKind::Displace,
        phase: PushPhase::Ground,
        began: 0,
        lasts: 0,
        landing_tree_radius: 0,
    };
    f.world.push.insert(hero, push);
    let landed = f.world.finish_push_position(hero, aim);
    assert_eq!(landed.x - from.x <= Fixed::from_int(150), walled);
    !f.world.trees.planted().is_empty()
}

#[test]
fn a_push_fells_the_trees_it_ends_among() {
    assert!(!tree_outlasts_push(false));
}

#[test]
fn a_push_stopped_by_a_wall_leaves_the_trees_behind_it() {
    assert!(tree_outlasts_push(true));
}
