//! Internal world-hash fingerprint & ECS slot-recycling invariants for item visibility.
//! Behavioral fog redaction, invisibility disjoint, and replay parity tests live in
//! `crates/dotaoss_scenarios/tests/items_shop/`.

use dotaoss_proto::{Team, Vec2};

use crate::game::World;

fn spawn_test_bolt(
    world: &mut World,
    owner: crate::game::Entity,
    target: crate::game::Entity,
    ability: dotaoss_proto::AbilityId,
    speed: i32,
) {
    let from = world.pos(owner).expect("owner");
    let to = world.pos(target).expect("target");
    let payload = crate::game::TrackingPayload::SpellHit {
        ability,
        damage: 100,
        damage_kind: dotaoss_proto::DamageKind::Magical,
        damage_amp_bp: dotaoss_core::rules::NOMINAL_BP,
        stun_ticks: 0,
        modifier: None,
        modifier_ticks: 0,
        aoe_radius: 0,
        pierces_bkb: false,
        blockable: true,
        reflected: false,
        source_team: Team::Radiant,
        lance_summon: None,
    };
    world.spawn_tracking_projectile(
        from,
        Team::Radiant,
        crate::game::TrackingProjectile {
            owner,
            target,
            last_pos: to,
            speed,
            disjointable: true,
            payload,
        },
    );
}

fn apply_faded_invis(world: &mut World, unit: crate::game::Entity) {
    use dotaoss_core::ModifierKind;
    world.put_modifier(
        unit,
        crate::game::Modifier::new(ModifierKind::RuneInvisibility, Some(unit), None, Some(300)),
    );
    for held in world.modifiers.get_mut(unit).expect("mods").iter_mut() {
        if held.kind == ModifierKind::RuneInvisibility {
            held.ticks_left =
                crate::game::OptTicks::some(300 - dotaoss_core::INVISIBILITY_FADE_TICKS);
        }
    }
}

#[test]
fn hidden_and_pathing_transition_history_moves_the_world_fingerprint() {
    use dotaoss_proto::{AbilityId, HeroId, SlotId};

    let mut world = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let caster = world.spawn_hero(Team::Radiant, origin, SlotId::of::<0>(), HeroId::SVEN);
    let puck = world.spawn_hero(
        Team::Dire,
        origin + Vec2::from_ints(600, 0),
        SlotId::of::<1>(),
        HeroId::PUCK,
    );
    world.settle();
    spawn_test_bolt(&mut world, caster, puck, AbilityId::STORM_BOLT, 1000);
    apply_faded_invis(&mut world, puck);

    let mut cloned = world.clone();
    assert_eq!(world.hash(), cloned.hash());
    cloned.item_wave_c.hidden_entities.push(puck);
    assert_ne!(
        world.hash(),
        cloned.hash(),
        "hidden transition history must be part of the world fingerprint"
    );
    cloned.item_wave_c.hidden_entities.clear();
    cloned
        .item_wave_c
        .pathing_caps
        .push(crate::game::PathingCapState {
            entity: puck,
            caps: 1,
            tree_radius: 0,
            last_valid: None,
        });
    assert_ne!(
        world.hash(),
        cloned.hash(),
        "pathing capability history must be part of the world fingerprint"
    );
}

#[test]
fn corrosive_haze_on_neutral_retains_sight_when_source_slot_recycled_before_first_pass() {
    use dotaoss_core::{ModFlags, ModifierKind};
    use dotaoss_proto::{EffectId, HeroId, SlotId};

    let mut world = World::new();
    let far_radiant = Vec2::from_ints(1000, 1000);
    let creep_pos = Vec2::from_ints(9000, 9000);
    let probe_pos = creep_pos + Vec2::from_ints(150, 0);
    let slardar = world.spawn_hero(
        Team::Radiant,
        far_radiant,
        SlotId::of::<0>(),
        HeroId::SLARDAR,
    );
    let neutral = world.spawn_unit(&dotaoss_core::MELEE_CREEP, Team::Neutral, creep_pos);
    let bystander = world.spawn_unit(&dotaoss_core::MELEE_CREEP, Team::Neutral, probe_pos);
    let haze = ModifierKind::state(EffectId::SLARDAR_AMPLIFY_DAMAGE, ModFlags::NONE);
    world.put_modifier(
        neutral,
        crate::game::Modifier::from_delta(haze, Some(slardar), None, Some(300)),
    );
    let old_index = slardar.index();
    world.despawn(slardar);
    let recycled = world.spawn_unit(
        &dotaoss_core::MELEE_CREEP,
        Team::Dire,
        Vec2::from_ints(1500, 1500),
    );
    assert_eq!(
        recycled.index(),
        old_index,
        "source entity slot was recycled"
    );

    world.settle();
    assert!(
        world.can_see(Team::Radiant, bystander),
        "Radiant must retain mark vision even if source despawned and its slot was recycled before first sight pass"
    );
    assert!(
        !world.can_see(Team::Dire, bystander),
        "recycled Dire tenant must not steal the mark reveal"
    );
}
