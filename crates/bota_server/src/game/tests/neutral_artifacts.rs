//! End-to-end tests for the Tier 1 neutral artifacts (ids 164-175): a real match with the knob
//! on, the artifact crafted and used through orders, its numbers read from the imported data.

use bota_core::{item_by_key, item_def};
use bota_proto::{Cheat, ControlKind, EventKind, ItemId, ItemSlot, Order, RejectReason, SlotId, Target, Vec2};
use super::neutral_items::{DIRE, RADIANT, duel_world, give, grant_madstone, hero_of, set_time, start_game};
use crate::game::{Entity, World, perspective::visible_events, wire_id};

const MID: Vec2 = Vec2::from_ints(7500, 7500);

/// A duel world, started, whose Tier 1 offer holds `artifact_key`, with it crafted (and the
/// first enchantment of the offer) for the Radiant seat.
fn world_with_tier1_artifact(artifact_key: &str) -> (World, ItemId) {
    let want = item_by_key(artifact_key).expect("registered artifact");
    for seed in 1..200_u64 {
        let mut world = duel_world(true, seed);
        start_game(&mut world);
        let offer = world.neutral_crafting.seats[0].offer.expect("tier 1 offer");
        if let Some(idx) = offer.artifacts().iter().position(|&id| id == want) {
            grant_madstone(&mut world, RADIANT, 6);
            give(
                &mut world,
                RADIANT,
                Order::CraftNeutral {
                    artifact: idx as u8,
                    enchantment: 0,
                },
            );
            return (world, want);
        }
    }
    panic!("no seed offered {artifact_key}");
}

/// Advances to Tier 2 (15:00), grants 10 Madstone and crafts an artifact other than `avoid`.
fn recraft_away_from(world: &mut World, slot: SlotId, avoid: ItemId) -> ItemId {
    set_time(world, 900);
    grant_madstone(world, slot, 10);
    let offer = world.neutral_crafting.seats[usize::from(slot.0)]
        .offer
        .expect("tier 2 offer");
    let idx = offer
        .artifacts()
        .iter()
        .position(|&id| id != avoid)
        .expect("a different tier 2 artifact");
    let next = offer.artifacts()[idx];
    give(
        world,
        slot,
        Order::CraftNeutral {
            artifact: idx as u8,
            enchantment: 0,
        },
    );
    next
}

/// The first level of one of an artifact's script values.
fn value(item: ItemId, key: &str) -> i32 {
    let def = item_def(item).expect("artifact");
    def.values
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, levels)| levels[0].int())
        .unwrap_or_else(|| panic!("{} has no value {key}", def.key))
}

fn neutral_use(target: Target) -> Order {
    Order::Use {
        slot: ItemSlot::NEUTRAL,
        target,
    }
}

fn pools(world: &mut World, health: u8, mana: u8) {
    give(
        world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::SetPools {
                health: health.into(),
                mana: mana.into(),
            },
        },
    );
}

/// Both heroes at mid, side by side, the Dire one unable to attack.
fn duel_at_mid(world: &mut World) {
    for (slot, at) in [(RADIANT, MID), (DIRE, MID + Vec2::from_ints(150, 0))] {
        give(
            world,
            slot,
            Order::Cheat {
                cheat: Cheat::Teleport { at },
            },
        );
    }
}

fn disarm_dire(world: &mut World, ticks: u32) {
    give(
        world,
        DIRE,
        Order::Cheat {
            cheat: Cheat::Control {
                target: Target::None,
                control: ControlKind::Disarm,
                ticks,
            },
        },
    );
}

/// The health the hero gains on the tick its attack at `target` lands, beyond what that tick's
/// regeneration gives (the tick before it measures that).
fn heal_on_next_landed_attack(world: &mut World, hero: Entity, target: Entity) -> Option<i32> {
    pools(world, 50, 100);
    give(
        world,
        RADIANT,
        Order::Attack {
            target: Target::Unit(wire_id(target)),
        },
    );
    let mut regen_only = None;
    for _ in 0..150 {
        let before = world.health.get(hero).expect("hero health").hp;
        let events = world.advance_trusted(&[]);
        let delta = world.health.get(hero).expect("hero health").hp - before;
        let landed = visible_events(&events, None).into_iter().any(|event| {
            matches!(event, EventKind::Damaged { source: Some(by), target: on, inflictor: None, .. }
                if by == wire_id(hero) && on == wire_id(target))
        });
        if landed {
            return regen_only.map(|regen| (delta - regen).to_int());
        }
        regen_only = Some(delta);
    }
    None
}

#[test]
fn artifact01_possessed_mask_cannot_be_used() {
    let (world, _) = world_with_tier1_artifact("item_possessed_mask");
    assert_eq!(
        world.validate_order(RADIANT, None, &neutral_use(Target::None)),
        Err(RejectReason::NotCastable)
    );
}

#[test]
fn artifact01_possessed_mask_heals_its_flat_amount_on_each_landed_attack() {
    let (mut world, mask) = world_with_tier1_artifact("item_possessed_mask");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    duel_at_mid(&mut world);
    disarm_dire(&mut world, 600);
    assert_eq!(
        heal_on_next_landed_attack(&mut world, hero, enemy),
        Some(value(mask, "lifesteal"))
    );
}

#[test]
fn artifact01_possessed_mask_stops_healing_when_recrafted_away() {
    let (mut world, mask) = world_with_tier1_artifact("item_possessed_mask");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    duel_at_mid(&mut world);
    disarm_dire(&mut world, 600);
    assert_eq!(
        heal_on_next_landed_attack(&mut world, hero, enemy),
        Some(value(mask, "lifesteal")),
        "the mask heals before the recraft"
    );
    recraft_away_from(&mut world, RADIANT, mask);
    duel_at_mid(&mut world);
    disarm_dire(&mut world, 600);
    assert_eq!(heal_on_next_landed_attack(&mut world, hero, enemy), Some(0));
}
