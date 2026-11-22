//! End-to-end tests for the Tier 1 neutral artifacts (ids 164-175): a real match with the knob
//! on, the artifact crafted and used through orders, its numbers read from the imported data.

use super::neutral_items::{
    DIRE, RADIANT, duel_world, give, grant_madstone, hero_of, set_time, start_game,
};
use super::support::thinking_creep_of;
use crate::game::{Entity, ItemStack, World, perspective::visible_events, wire_id};
use bota_core::{MELEE_CREEP, item_by_key, item_def, rules};
use bota_proto::{
    Cheat, ControlKind, EffectId, EventKind, Fixed, Inflictor, ItemId, ItemSlot, Order,
    RejectReason, SlotId, Target, Team, Vec2,
};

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

fn neutral_stack(world: &World, hero: Entity) -> ItemStack {
    world
        .inventory
        .get(hero)
        .and_then(|bag| bag.neutral)
        .expect("a crafted neutral artifact")
        .artifact
}

fn pools(world: &mut World, health: u8, mana: u8) {
    give(
        world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::SetPools { health, mana },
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

fn wears(world: &World, unit: Entity, effect: EffectId) -> bool {
    world.modifiers.get(unit).is_some_and(|modifiers| {
        modifiers
            .active()
            .any(|held| held.kind.effect_id() == effect)
    })
}

fn run_ticks(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.advance_trusted(&[]);
    }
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

/// The damage `from` deals `to` through `item` within `ticks`, in the order it lands.
fn returned_by(
    world: &mut World,
    (from, to): (Entity, Entity),
    item: ItemId,
    ticks: u32,
) -> Vec<i32> {
    let mut returned = Vec::new();
    for _ in 0..ticks {
        let events = world.advance_trusted(&[]);
        for event in visible_events(&events, None) {
            if let EventKind::Damaged {
                source: Some(by),
                target,
                amount,
                inflictor: Some(Inflictor::Item(used)),
                ..
            } = event
                && by == wire_id(from)
                && target == wire_id(to)
                && used == item
            {
                returned.push(amount);
            }
        }
    }
    returned
}

fn dire_attacks_radiant(world: &mut World) {
    give(
        world,
        DIRE,
        Order::Attack {
            target: Target::Unit(wire_id(hero_of(world, RADIANT))),
        },
    );
}

#[test]
fn artifact02_chipped_vest_returns_its_hero_damage_to_a_hero_attacker() {
    let (mut world, vest) = world_with_tier1_artifact("item_chipped_vest");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    duel_at_mid(&mut world);
    dire_attacks_radiant(&mut world);
    let returned = returned_by(&mut world, (hero, enemy), vest, 150);
    assert!(
        !returned.is_empty(),
        "the carrier's attacker takes damage back"
    );
    assert!(
        returned
            .iter()
            .all(|&amount| amount == value(vest, "damage_return_hero")),
        "{returned:?}"
    );
}

#[test]
fn artifact02_chipped_vest_returns_its_creep_damage_to_a_creep_attacker() {
    let (mut world, vest) = world_with_tier1_artifact("item_chipped_vest");
    let hero = hero_of(&world, RADIANT);
    duel_at_mid(&mut world);
    let creep = thinking_creep_of(&mut world, Team::Dire, MID + Vec2::from_ints(100, 0));
    let returned = returned_by(&mut world, (hero, creep), vest, 200);
    assert!(
        !returned.is_empty(),
        "the carrier's creep attacker takes damage back"
    );
    assert!(
        returned
            .iter()
            .all(|&amount| amount == value(vest, "damage_return_creep")),
        "{returned:?}"
    );
}

/// What a hero attacking the vest's carrier for a while takes back through the vest, with the
/// vest recrafted away first or not.
fn returned_over_a_fight(recrafted: bool) -> Vec<i32> {
    let (mut world, vest) = world_with_tier1_artifact("item_chipped_vest");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    if recrafted {
        recraft_away_from(&mut world, RADIANT, vest);
    }
    duel_at_mid(&mut world);
    dire_attacks_radiant(&mut world);
    returned_by(&mut world, (hero, enemy), vest, 150)
}

#[test]
fn artifact02_chipped_vest_returns_damage_while_it_is_the_neutral_artifact() {
    assert!(!returned_over_a_fight(false).is_empty());
}

#[test]
fn artifact02_chipped_vest_returns_nothing_once_recrafted_away() {
    assert_eq!(returned_over_a_fight(true), Vec::<i32>::new());
}

#[test]
fn artifact03_kobold_cup_hastens_allies_within_its_radius_for_its_duration() {
    let (mut world, cup) = world_with_tier1_artifact("item_kobold_cup");
    let hero = hero_of(&world, RADIANT);
    duel_at_mid(&mut world);
    let radius = value(cup, "buff_radius");
    let near = world.spawn_unit(
        &MELEE_CREEP,
        Team::Radiant,
        MID + Vec2::from_ints(radius - 100, 0),
    );
    let far = world.spawn_unit(
        &MELEE_CREEP,
        Team::Radiant,
        MID - Vec2::from_ints(radius + 100, 0),
    );
    world.settle();
    let effect = item_def(cup).expect("cup").modifiers[0].effect;
    let before = world.stats.get(near).expect("stats").move_speed;
    pools(&mut world, 100, 100);
    give(&mut world, RADIANT, neutral_use(Target::None));
    run_ticks(&mut world, 2);
    assert!(wears(&world, hero, effect), "the user is hastened");
    assert!(wears(&world, near, effect), "an ally in the radius is");
    assert!(!wears(&world, far, effect), "an ally past it is not");
    assert!(
        !wears(&world, hero_of(&world, DIRE), effect),
        "a foe is not"
    );
    let after = world.stats.get(near).expect("stats").move_speed;
    let gain = after - before;
    let expected = Fixed {
        raw: before.raw * value(cup, "movespeed_pct") / 100,
    };
    assert!(
        (gain - expected).raw.abs() <= 64,
        "gain {gain:?} of {expected:?}"
    );
    let seconds = value(cup, "buff_duration") as u32;
    run_ticks(&mut world, seconds * rules::TICKS_PER_SECOND);
    assert!(!wears(&world, near, effect), "it wears off");
}

#[test]
fn artifact03_kobold_cup_costs_its_mana_and_waits_its_cooldown() {
    let (mut world, cup) = world_with_tier1_artifact("item_kobold_cup");
    let hero = hero_of(&world, RADIANT);
    pools(&mut world, 100, 100);
    let mana = world.mana.get(hero).expect("mana").mana;
    give(&mut world, RADIANT, neutral_use(Target::None));
    let spent = (mana - world.mana.get(hero).expect("mana").mana).to_int();
    let def = item_def(cup).expect("cup");
    assert!(
        (def.mana_cost - 1..=def.mana_cost).contains(&spent),
        "spent {spent}"
    );
    let wait = neutral_stack(&world, hero).cooldown;
    assert!(
        (def.cooldown - 2..=def.cooldown).contains(&wait),
        "waits {wait} of {}",
        def.cooldown
    );
}

#[test]
fn artifact03_kobold_cup_is_refused_during_its_cooldown() {
    let (mut world, _) = world_with_tier1_artifact("item_kobold_cup");
    pools(&mut world, 100, 100);
    give(&mut world, RADIANT, neutral_use(Target::None));
    assert_eq!(
        world.validate_order(RADIANT, None, &neutral_use(Target::None)),
        Err(RejectReason::OnCooldown)
    );
}

#[test]
fn artifact03_kobold_cup_is_refused_without_the_mana() {
    let (mut world, _) = world_with_tier1_artifact("item_kobold_cup");
    pools(&mut world, 100, 0);
    assert_eq!(
        world.validate_order(RADIANT, None, &neutral_use(Target::None)),
        Err(RejectReason::NotEnoughMana)
    );
}

#[test]
fn artifact03_kobold_cup_is_gone_with_a_recraft() {
    let (mut world, cup) = world_with_tier1_artifact("item_kobold_cup");
    let hero = hero_of(&world, RADIANT);
    let next = recraft_away_from(&mut world, RADIANT, cup);
    assert_eq!(neutral_stack(&world, hero).id, next);
}

#[test]
fn artifact04_polliwog_charm_heals_the_ally_it_is_aimed_at_over_its_duration() {
    let (mut world, charm) = world_with_tier1_artifact("item_polliwog_charm");
    let hero = hero_of(&world, RADIANT);
    duel_at_mid(&mut world);
    let at = MID + Vec2::from_ints(-300, 0);
    let (healed, control) = (
        world.spawn_unit(&MELEE_CREEP, Team::Radiant, at),
        world.spawn_unit(&MELEE_CREEP, Team::Radiant, at + Vec2::from_ints(0, 200)),
    );
    world.settle();
    for creep in [healed, control] {
        world.health.get_mut(creep).expect("health").hp = Fixed::from_int(100);
    }
    give(
        &mut world,
        RADIANT,
        neutral_use(Target::Unit(wire_id(healed))),
    );
    let seconds = value(charm, "duration") as u32;
    run_ticks(&mut world, (seconds + 1) * rules::TICKS_PER_SECOND);
    let gained = (world.health.get(healed).expect("health").hp
        - world.health.get(control).expect("health").hp)
        .to_int();
    let expected = value(charm, "regen_boost") * value(charm, "duration");
    assert!(
        (expected - 2..=expected + 2).contains(&gained),
        "gained {gained} of {expected}"
    );
    let def = item_def(charm).expect("charm");
    let wait = neutral_stack(&world, hero).cooldown;
    assert!(wait > 0 && wait <= def.cooldown, "waits {wait}");
}

#[test]
fn artifact04_polliwog_charm_is_refused_without_a_target_unit() {
    let (world, _) = world_with_tier1_artifact("item_polliwog_charm");
    assert_eq!(
        world.validate_order(RADIANT, None, &neutral_use(Target::None)),
        Err(RejectReason::WrongTargetKind)
    );
}

#[test]
fn artifact04_polliwog_charm_spends_nothing_on_a_foe() {
    let (mut world, _) = world_with_tier1_artifact("item_polliwog_charm");
    let hero = hero_of(&world, RADIANT);
    duel_at_mid(&mut world);
    let foe = world.spawn_unit(&MELEE_CREEP, Team::Dire, MID + Vec2::from_ints(-300, 0));
    give(&mut world, RADIANT, neutral_use(Target::Unit(wire_id(foe))));
    run_ticks(&mut world, 10);
    assert_eq!(neutral_stack(&world, hero).cooldown, 0);
}

/// A unit the Radiant seat controls, standing `dx` units east of mid.
fn controlled_creep(world: &mut World, dx: i32) -> Entity {
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Radiant, MID + Vec2::from_ints(dx, 0));
    world.owner.insert(creep, RADIANT);
    creep
}

/// What the barrier a unit wears has left, if it wears one of the effect.
fn barrier_left(world: &World, unit: Entity, effect: EffectId) -> Option<i32> {
    world
        .modifiers
        .get(unit)?
        .active()
        .find_map(|held| match held.kind {
            bota_core::ModifierKind::ItemBuff { amount, .. } if held.kind.effect_id() == effect => {
                Some(amount)
            }
            _ => None,
        })
}

fn shield_world() -> (World, ItemId, [Entity; 4]) {
    let (mut world, shield) = world_with_tier1_artifact("item_ash_legion_shield");
    duel_at_mid(&mut world);
    let radius = value(shield, "block_radius");
    let near_owned = controlled_creep(&mut world, radius - 100);
    let far_owned = controlled_creep(&mut world, -(radius + 100));
    let near_lane = world.spawn_unit(
        &MELEE_CREEP,
        Team::Radiant,
        MID + Vec2::from_ints(0, radius - 100),
    );
    world.settle();
    let hero = hero_of(&world, RADIANT);
    (world, shield, [hero, near_owned, far_owned, near_lane])
}

#[test]
fn artifact07_ash_legion_shield_walls_the_units_a_player_controls_within_its_radius() {
    let (mut world, shield, [hero, near_owned, far_owned, near_lane]) = shield_world();
    let barrier = item_def(shield).expect("shield").modifiers[0].effect;
    give(&mut world, RADIANT, neutral_use(Target::None));
    run_ticks(&mut world, 2);
    let amount = value(shield, "block_amount");
    assert_eq!(
        barrier_left(&world, hero, barrier),
        Some(amount),
        "its user"
    );
    assert_eq!(barrier_left(&world, near_owned, barrier), Some(amount));
    assert_eq!(
        barrier_left(&world, far_owned, barrier),
        None,
        "past radius"
    );
    assert_eq!(
        barrier_left(&world, near_lane, barrier),
        None,
        "no player's"
    );
    let foe = hero_of(&world, DIRE);
    assert_eq!(barrier_left(&world, foe, barrier), None, "a foe");
}

#[test]
fn artifact07_ash_legion_shield_slows_only_its_user() {
    let (mut world, shield, [hero, near_owned, ..]) = shield_world();
    let (hero_before, creep_before) = (
        world.stats.get(hero).expect("stats").move_speed,
        world.stats.get(near_owned).expect("stats").move_speed,
    );
    give(&mut world, RADIANT, neutral_use(Target::None));
    run_ticks(&mut world, 2);
    let lost = hero_before - world.stats.get(hero).expect("stats").move_speed;
    let expected = Fixed {
        raw: hero_before.raw * value(shield, "slow") / 100,
    };
    assert!(
        (lost - expected).raw.abs() <= 64,
        "lost {lost:?} of {expected:?}"
    );
    assert_eq!(
        world.stats.get(near_owned).expect("stats").move_speed,
        creep_before
    );
}

#[test]
fn artifact07_ash_legion_shield_takes_physical_damage_before_health_and_is_spent() {
    let (mut world, shield, [hero, ..]) = shield_world();
    let barrier = item_def(shield).expect("shield").modifiers[0].effect;
    give(&mut world, RADIANT, neutral_use(Target::None));
    let full = world.health.get(hero).expect("health").hp;
    let hit = |world: &mut World, amount| {
        give(
            world,
            RADIANT,
            Order::Cheat {
                cheat: Cheat::Damage {
                    target: Target::None,
                    amount,
                    kind: bota_proto::DamageKind::Physical,
                },
            },
        );
    };
    hit(&mut world, 100);
    assert_eq!(world.health.get(hero).expect("health").hp, full, "soaked");
    let left = barrier_left(&world, hero, barrier).expect("the barrier stands");
    assert!(left < value(shield, "block_amount"), "it took the blow");
    hit(&mut world, 500);
    assert!(
        world.health.get(hero).expect("health").hp < full,
        "overflow"
    );
    assert_eq!(barrier_left(&world, hero, barrier), None, "it is spent");
}

#[test]
fn artifact07_ash_legion_shield_waits_its_cooldown_and_lapses_after_its_duration() {
    let (mut world, shield, [hero, ..]) = shield_world();
    let barrier = item_def(shield).expect("shield").modifiers[0].effect;
    give(&mut world, RADIANT, neutral_use(Target::None));
    let wait = neutral_stack(&world, hero).cooldown;
    let def = item_def(shield).expect("shield");
    assert!(
        (def.cooldown - 2..=def.cooldown).contains(&wait),
        "waits {wait}"
    );
    assert_eq!(
        world.validate_order(RADIANT, None, &neutral_use(Target::None)),
        Err(RejectReason::OnCooldown)
    );
    let seconds = value(shield, "duration") as u32;
    run_ticks(&mut world, (seconds + 1) * rules::TICKS_PER_SECOND);
    assert_eq!(barrier_left(&world, hero, barrier), None);
}

#[test]
fn artifact09_weighted_dice_sets_its_rolls_and_raises_the_most_a_swing_can_deal() {
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let hero = hero_of(&world, RADIANT);
    let with = *world.stats.get(hero).expect("stats");
    world.inventory.get_mut(hero).expect("bag").neutral = None;
    world.settle();
    let without = *world.stats.get(hero).expect("stats");
    assert_eq!(without.roll_count, 1);
    assert_eq!(with.roll_count, value(dice, "roll_count"));
    assert_eq!(
        with.damage_spread - without.damage_spread,
        value(dice, "bonus_max_damage")
    );
}

/// The mean of `draws` rolls of `0..=spread` drawn `rolls` times each, the highest kept.
fn mean_damage_roll(world: &mut World, (spread, rolls): (i32, i32), draws: i32) -> i32 {
    let total: i32 = (0..draws).map(|_| world.roll_damage(spread, rolls)).sum();
    total / draws
}

#[test]
fn artifact09_weighted_dice_keep_the_higher_of_two_damage_rolls() {
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let rolls = value(dice, "roll_count");
    let single = mean_damage_roll(&mut world, (100, 1), 600);
    let double = mean_damage_roll(&mut world, (100, rolls), 600);
    // The mean of the higher of two even draws is two thirds of the spread; of one, a half.
    assert!((45..=55).contains(&single), "one roll averages {single}");
    assert!((61..=72).contains(&double), "two rolls average {double}");
}

#[test]
fn artifact09_weighted_dice_keep_the_higher_of_two_bounty_rolls() {
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let rolls = value(dice, "roll_count");
    let range = bota_core::GoldRange { min: 0, max: 100 };
    let mean = |world: &mut World, rolls| {
        (0..600)
            .map(|_| world.roll_gold_times(range, rolls))
            .sum::<i32>()
            / 600
    };
    let (single, double) = (mean(&mut world, 1), mean(&mut world, rolls));
    assert!((45..=55).contains(&single), "one roll averages {single}");
    assert!((61..=72).contains(&double), "two rolls average {double}");
}
