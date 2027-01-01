//! Reference-engine conventions Workshop packs rely on: optional `Vector` components, minions,
//! invisibility sources, whole-circle visibility and a dead hero's health pool.
use super::guard_tests::{Rig, add_body};
use crate::state::Snapshot;
use dotaoss_proto::{AbilityId, EffectId, EffectView, EntityId, ItemView, SlotId, UnitKind};

const SUMMON: u32 = 70_001;
const ILLUSION: u32 = 70_002;
const COURIER: u32 = 70_003;
const LANE_CREEP: u32 = 70_004;
const WARD: u32 = 70_005;

fn entity(idx: u32) -> EntityId {
    EntityId::new(idx, 1)
}

/// Publishes the handle of a body as the Lua global `name`.
fn publish(rig: &mut Rig, name: &str, id: EntityId) {
    let handle = crate::engine::with_vm(&mut rig.lua, |vm| {
        rig.state.borrow_mut().handle(vm, Some(id))
    })
    .expect("handle");
    rig.lua.set_global(name, handle).expect("global");
}

fn unit_mut(snapshot: &mut Snapshot, id: EntityId) -> &mut dotaoss_proto::UnitView {
    &mut snapshot
        .units
        .iter_mut()
        .find(|known| known.unit.id == id)
        .expect("body")
        .unit
}

fn item(key: &str) -> ItemView {
    let id = dotaoss_core::item_by_key(key).expect("item");
    ItemView {
        id,
        charges: None,
        mode: None,
        on: None,
        aim: dotaoss_core::item_def(id).and_then(|def| def.aim),
        owner: SlotId::of::<0>(),
        dispenser: None,
        rune: None,
        expires_in: None,
        level: 1,
        own: Some(dotaoss_proto::OwnItemView::default()),
    }
}

#[test]
fn vector_components_left_out_or_nil_are_zero_and_given_ones_stay_checked() {
    let mut rig = Rig::new(|_, _| {});
    rig.run(
        "assert(Vector() == Vector(0, 0, 0)) assert(Vector(5) == Vector(5, 0, 0)) \
         assert(Vector(1, 2) == Vector(1, 2, 0)) assert(Vector(nil, 2) == Vector(0, 2, 0))",
    )
    .expect("optional components");
    let wrong = rig.error("return Vector({}, 1)");
    assert!(wrong.contains("bad argument #1"), "{wrong}");
    // Dota's vector holds plain floats, so a NaN component is kept, not refused.
    rig.run("local v = Vector(1, 0/0) assert(v.x == 1 and v.y ~= v.y and v.z == 0)")
        .expect("a NaN component");
}

fn minion_rig() -> Rig {
    let mut rig = Rig::new(|snapshot, own| {
        let slot = unit_mut(snapshot, own).owner;
        for (id, kind) in [
            (SUMMON, UnitKind::CreepNeutral),
            (ILLUSION, UnitKind::Hero),
            (COURIER, UnitKind::Courier),
            (LANE_CREEP, UnitKind::CreepMelee),
            (WARD, UnitKind::Ward),
        ] {
            add_body(snapshot, own, id, kind, dotaoss_proto::Team::Radiant, 100);
            if id != LANE_CREEP {
                unit_mut(snapshot, entity(id)).owner = slot;
            }
        }
        unit_mut(snapshot, entity(ILLUSION))
            .effects
            .push(EffectView {
                effective_controls: 0,
                id: EffectId::ILLUSION,
                key: 0,
                time: Some(dotaoss_proto::CooldownView {
                    left: dotaoss_proto::Ticks::new(300),
                    total: dotaoss_proto::Ticks::new(300),
                }),
                stacks: None,
                caster: None,
                inflictor: None,
            });
    });
    for (name, id) in [
        ("summon", SUMMON),
        ("illusion", ILLUSION),
        ("courier", COURIER),
        ("creep", LANE_CREEP),
        ("ward", WARD),
    ] {
        publish(&mut rig, name, entity(id));
    }
    rig
}

#[test]
fn minions_are_the_owned_units_besides_heroes_couriers_and_wards() {
    let mut rig = minion_rig();
    rig.run(
        "assert(summon:IsMinion()) assert(illusion:IsMinion()) \
         assert(not GetBot():IsMinion()) assert(not courier:IsMinion()) \
         assert(not creep:IsMinion()) assert(ward:IsMinion())",
    )
    .expect("minion classes");
}

#[test]
fn invisibility_comes_from_a_learned_ability_or_an_inventory_item() {
    let mut rig = Rig::new(|snapshot, own| {
        for id in [SUMMON, ILLUSION, WARD] {
            add_body(
                snapshot,
                own,
                id,
                UnitKind::Hero,
                dotaoss_proto::Team::Dire,
                200,
            );
        }
        let mut walk = unit_mut(snapshot, own).abilities[0];
        walk.id = AbilityId::SHADOW_WALK;
        walk.level = Some(1);
        walk.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        unit_mut(snapshot, entity(SUMMON)).abilities.push(walk);

        let backpack = unit_mut(snapshot, entity(ILLUSION));
        backpack.items = vec![None; 9];
        backpack.items[6] = Some(item("item_shadow_amulet"));

        let carrier = unit_mut(snapshot, entity(WARD));
        carrier.items = vec![None; 9];
        carrier.items[0] = Some(item("item_shadow_amulet"));
    });
    publish(&mut rig, "walker", entity(SUMMON));
    publish(&mut rig, "packer", entity(ILLUSION));
    publish(&mut rig, "carrier", entity(WARD));
    rig.run(
        "assert(walker:HasInvisibility(false)) assert(walker:HasInvisibility(true)) \
         assert(carrier:HasInvisibility(false)) assert(carrier:HasInvisibility(true)) \
         assert(not packer:HasInvisibility(false)) assert(not packer:HasInvisibility(true)) \
         assert(not GetBot():HasInvisibility(false)) assert(not GetBot():HasInvisibility(true))",
    )
    .expect(
        "learned ability and inventory item count when ready; backpack item and bare hero do not",
    );

    {
        let mut state = rig.state.borrow_mut();
        let snapshot = state.snapshot.as_mut().expect("snapshot");
        unit_mut(snapshot, entity(SUMMON))
            .abilities
            .last_mut()
            .expect("shadow walk")
            .set_cooldown_left(dotaoss_proto::Ticks::new(150));
        unit_mut(snapshot, entity(WARD)).items[0]
            .as_mut()
            .expect("shadow amulet")
            .set_cooldown_left(dotaoss_proto::Ticks::new(150));
    }
    rig.run(
        "assert(walker:HasInvisibility(false)) assert(not walker:HasInvisibility(true)) \
         assert(carrier:HasInvisibility(false)) assert(not carrier:HasInvisibility(true))",
    )
    .expect(
        "HasInvisibility(true) must return false while invisibility ability or item is on cooldown",
    );

    // Ready off cooldown, but silenced / muted must still report HasInvisibility(true) == false.
    {
        let mut state = rig.state.borrow_mut();
        let snapshot = state.snapshot.as_mut().expect("snapshot");
        let walker = unit_mut(snapshot, entity(SUMMON));
        walker
            .abilities
            .last_mut()
            .expect("shadow walk")
            .set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        walker.statuses.bits |= dotaoss_proto::StatusFlags::SILENCED;
        let carrier = unit_mut(snapshot, entity(WARD));
        carrier.items[0]
            .as_mut()
            .expect("shadow amulet")
            .set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        carrier.statuses.bits |= dotaoss_proto::StatusFlags::MUTED;
    }
    rig.run(
        "assert(walker:HasInvisibility(false)) assert(not walker:HasInvisibility(true)) \
         assert(carrier:HasInvisibility(false)) assert(not carrier:HasInvisibility(true))",
    )
    .expect("HasInvisibility(true) must respect silence and mute via core readiness");
}

#[test]
fn a_circle_is_visible_when_its_centre_and_rim_are() {
    let mut rig = Rig::new(|_, _| {});
    rig.run(
        "local at = GetBot():GetLocation() \
         assert(IsRadiusVisible(at, 0) == IsLocationVisible(at)) \
         assert(IsRadiusVisible(at, 100)) assert(not IsRadiusVisible(at, 20000))",
    )
    .expect("circle visibility");
}

#[test]
fn a_dead_hero_keeps_the_health_pool_its_seat_last_knew() {
    let mut rig = Rig::new(|snapshot, own| {
        let max_hp = unit_mut(snapshot, own).max_hp;
        // 7.42 patch notes: base hero health 200, 20 health per point of strength; Shadow Fiend has 19.
        assert_eq!(max_hp, 580);
        snapshot.units.retain(|known| known.unit.id != own);
        let player = snapshot
            .players
            .iter_mut()
            .find(|player| player.unit == Some(own))
            .expect("own seat");
        player.respawn_left = 300;
        assert_eq!(player.statistics.expect("own statistics").max_hp, max_hp);
    });
    let max_hp = rig.number("return GetBot():GetMaxHealth()");
    assert_eq!(max_hp, 580.0);
    assert_eq!(rig.number("return GetBot():GetHealth()"), 0.0);
    assert_eq!(
        rig.number("return GetBot():GetHealth() / GetBot():GetMaxHealth()"),
        0.0
    );
}
