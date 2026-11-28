//! End-to-end tests for the Tier 1 neutral artifacts (ids 164-175): a real match with the knob
//! on, the artifact crafted and used through orders, its numbers read from the imported data.

use super::neutral_items::{
    DIRE, RADIANT, cheat, duel_world, give, grant_madstone, hero_of, set_time, start_game,
};
use super::support::thinking_creep_of;
use crate::game::{Entity, ItemStack, Purpose, World, perspective::visible_events, wire_id};
use bota_core::{MELEE_CREEP, OBSERVER_WARDS, item_by_key, item_def, mitigate, rules};
use bota_proto::{
    Cheat, ControlKind, CreepSide, DamageKind, EffectId, EventKind, Fixed, Inflictor, ItemId,
    ItemSlot, Order, RejectReason, SlotId, Target, Team, UnitKind, Vec2,
};

const MID: Vec2 = Vec2::from_ints(7500, 7500);
/// Center of the mid river, well outside both Tier 1 mid towers' 700-unit attack range.
const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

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
    cheat(world, RADIANT, Cheat::SetPools { health, mana });
}

/// Both heroes in the mid river, outside tower range, with lane creeps suppressed.
fn duel_at_river(world: &mut World) {
    cheat(world, RADIANT, Cheat::CreepSpawning { on: false });
    cheat(
        world,
        RADIANT,
        Cheat::KillCreeps {
            which: CreepSide::All,
        },
    );
    for (slot, at) in [(RADIANT, RIVER), (DIRE, RIVER + Vec2::from_ints(150, 0))] {
        cheat(world, slot, Cheat::Teleport { at });
    }
}

/// Both heroes at mid, side by side, the Dire one unable to attack.
fn duel_at_mid(world: &mut World) {
    for (slot, at) in [(RADIANT, MID), (DIRE, MID + Vec2::from_ints(150, 0))] {
        cheat(world, slot, Cheat::Teleport { at });
    }
}

fn disarm_dire(world: &mut World, ticks: u32) {
    cheat(
        world,
        DIRE,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Disarm,
            ticks,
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
    disarm_dire(&mut world, 600);
    duel_at_river(&mut world);
    assert_eq!(
        heal_on_next_landed_attack(&mut world, hero, enemy),
        Some(value(mask, "lifesteal"))
    );
}

#[test]
fn artifact01_possessed_mask_stops_healing_when_recrafted_away() {
    let (mut world, mask) = world_with_tier1_artifact("item_possessed_mask");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    disarm_dire(&mut world, 600);
    duel_at_river(&mut world);
    assert_eq!(
        heal_on_next_landed_attack(&mut world, hero, enemy),
        Some(value(mask, "lifesteal")),
        "the mask heals before the recraft"
    );
    recraft_away_from(&mut world, RADIANT, mask);
    disarm_dire(&mut world, 600);
    duel_at_river(&mut world);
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
    let expected = mitigate(
        value(vest, "damage_return_hero"),
        DamageKind::Physical,
        world.stats.get(enemy).expect("enemy stats").armor,
        0,
    );
    let returned = returned_by(&mut world, (hero, enemy), vest, 150);
    assert!(
        !returned.is_empty(),
        "the carrier's attacker takes damage back"
    );
    assert!(
        returned.iter().all(|&amount| amount == expected),
        "{returned:?} expected {expected}"
    );
}

#[test]
fn artifact02_chipped_vest_returns_its_creep_damage_to_a_creep_attacker() {
    let (mut world, vest) = world_with_tier1_artifact("item_chipped_vest");
    let hero = hero_of(&world, RADIANT);
    duel_at_mid(&mut world);
    let creep = thinking_creep_of(&mut world, Team::Dire, MID + Vec2::from_ints(100, 0));
    world.settle();
    let expected = mitigate(
        value(vest, "damage_return_creep"),
        DamageKind::Physical,
        world.stats.get(creep).expect("creep stats").armor,
        0,
    );
    let returned = returned_by(&mut world, (hero, creep), vest, 200);
    assert!(
        !returned.is_empty(),
        "the carrier's creep attacker takes damage back"
    );
    assert!(
        returned.iter().all(|&amount| amount == expected),
        "{returned:?} expected {expected}"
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
    world.settle();
    assert_eq!(
        world.validate_order(RADIANT, None, &neutral_use(Target::Unit(wire_id(foe)))),
        Err(RejectReason::WrongTargetKind)
    );
    assert!(!world.use_item(
        hero,
        bota_proto::NEUTRAL_SLOT,
        Target::Unit(wire_id(foe)),
        &mut Vec::new()
    ));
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
        cheat(
            world,
            RADIANT,
            Cheat::Damage {
                target: Target::None,
                amount,
                kind: bota_proto::DamageKind::Physical,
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

fn first_tower(world: &World, team: Team) -> Entity {
    world
        .entities
        .iter()
        .find(|&e| {
            world.kind.get(e) == Some(&UnitKind::Tower)
                && world.team.get(e) == Some(&team)
                && world.alive(e)
        })
        .expect("a living tower")
}

#[test]
fn artifact04_polliwog_charm_walks_into_range_when_target_is_past_cast_range() {
    let (mut world, charm) = world_with_tier1_artifact("item_polliwog_charm");
    let hero = hero_of(&world, RADIANT);
    duel_at_mid(&mut world);
    let range = item_def(charm).expect("charm").cast_range;
    let ally = world.spawn_unit(
        &MELEE_CREEP,
        Team::Radiant,
        MID + Vec2::from_ints(range + 300, 0),
    );
    world.settle();
    world.health.get_mut(ally).expect("health").hp = Fixed::from_int(100);
    let start = world.pos(hero).expect("start");
    give(
        &mut world,
        RADIANT,
        neutral_use(Target::Unit(wire_id(ally))),
    );
    // Hero must walk into cast range (1000) and apply Mending + cooldown.
    run_ticks(&mut world, 120);
    let end = world.pos(hero).expect("end");
    assert_ne!(
        end, start,
        "Polliwog Charm past cast range must walk the hero toward the ally"
    );
    let has_mend = world.modifiers.get(ally).is_some_and(|m| {
        m.active()
            .any(|held| matches!(held.kind, bota_core::ModifierKind::Mending { .. }))
    });
    assert!(
        has_mend,
        "ally must receive Mending after hero walks into range"
    );
    assert!(
        neutral_stack(&world, hero).cooldown > 0,
        "Polliwog Charm cooldown must start once cast lands"
    );
}

#[test]
fn artifact04_polliwog_charm_rejects_tower_ward_and_enemy_and_does_not_mend_them() {
    let (mut world, _) = world_with_tier1_artifact("item_polliwog_charm");
    let hero = hero_of(&world, RADIANT);
    let tower = first_tower(&world, Team::Radiant);
    let tower_pos = world.pos(tower).expect("tower pos");
    cheat(
        &mut world,
        RADIANT,
        Cheat::Teleport {
            at: tower_pos + Vec2::from_ints(200, 0),
        },
    );
    let ward = world.spawn_unit(
        OBSERVER_WARDS[0].unit(),
        Team::Radiant,
        tower_pos + Vec2::from_ints(100, 100),
    );
    let enemy = world.spawn_unit(
        &MELEE_CREEP,
        Team::Dire,
        tower_pos + Vec2::from_ints(150, -100),
    );
    world.settle();
    world.health.get_mut(tower).expect("tower health").hp = Fixed::from_int(500);

    for (label, target) in [
        ("allied tower", tower),
        ("allied ward", ward),
        ("enemy", enemy),
    ] {
        assert_eq!(
            world.validate_order(RADIANT, None, &neutral_use(Target::Unit(wire_id(target)))),
            Err(RejectReason::WrongTargetKind),
            "Polliwog Charm targeting {label} must be refused with WrongTargetKind"
        );
        let used = world.use_item(
            hero,
            bota_proto::NEUTRAL_SLOT,
            Target::Unit(wire_id(target)),
            &mut Vec::new(),
        );
        assert!(
            !used,
            "mend_with must refuse {label} even if invoked directly"
        );
        let has_mend = world.modifiers.get(target).is_some_and(|m| {
            m.active()
                .any(|held| matches!(held.kind, bota_core::ModifierKind::Mending { .. }))
        });
        assert!(!has_mend, "{label} must not gain Mending");
        assert_eq!(
            neutral_stack(&world, hero).cooldown,
            0,
            "targeting {label} must not trigger cooldown"
        );
    }
}

#[test]
fn artifact01_possessed_mask_does_not_heal_against_tower_ward_or_fortified_target() {
    let (mut world, mask) = world_with_tier1_artifact("item_possessed_mask");
    let hero = hero_of(&world, RADIANT);
    duel_at_mid(&mut world);
    disarm_dire(&mut world, 900);

    // 1. Fortified (Glyphed) enemy lane creep takes 0 damage -> must heal 0 HP.
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Dire, MID + Vec2::from_ints(120, 0));
    world.settle();
    world.glyphs[1].charges = 1;
    world.glyphs[1].usable_at = 0;
    give(&mut world, DIRE, Order::Glyph);
    pools(&mut world, 50, 100);
    give(
        &mut world,
        RADIANT,
        Order::Attack {
            target: Target::Unit(wire_id(creep)),
        },
    );
    let mut regen_only = None;
    let mut fortified_heal = None;
    for _ in 0..150 {
        let before = world.health.get(hero).expect("hero health").hp;
        let events = world.advance_trusted(&[]);
        let delta = world.health.get(hero).expect("hero health").hp - before;
        let landed = visible_events(&events, None).into_iter().any(|event| {
            matches!(
                event,
                EventKind::Damaged {
                    source: Some(by),
                    target: on,
                    amount: 0,
                    inflictor: None,
                    ..
                } if by == wire_id(hero) && on == wire_id(creep)
            )
        });
        if landed {
            fortified_heal = regen_only.map(|regen| (delta - regen).to_int());
            break;
        }
        regen_only = Some(delta);
    }
    assert_eq!(
        fortified_heal,
        Some(0),
        "Possessed Mask must not heal when hitting a Fortified/0-damage target"
    );

    // 2. Enemy ward -> heals 0 HP.
    let ward = world.spawn_unit(
        OBSERVER_WARDS[0].unit(),
        Team::Dire,
        MID + Vec2::from_ints(-120, 0),
    );
    world.spawn_unit(
        bota_core::SENTRY_WARDS[0].unit(),
        Team::Radiant,
        MID + Vec2::from_ints(-120, 0),
    );
    world.settle();
    assert_eq!(
        heal_on_next_landed_attack(&mut world, hero, ward),
        Some(0),
        "Possessed Mask must not heal against a ward"
    );

    // 3. Enemy tower -> heals 0 HP.
    let dire_tower = first_tower(&world, Team::Dire);
    let tower_pos = world.pos(dire_tower).expect("dire tower pos");
    cheat(
        &mut world,
        RADIANT,
        Cheat::Teleport {
            at: tower_pos + Vec2::from_ints(-250, 0),
        },
    );
    assert_eq!(
        heal_on_next_landed_attack(&mut world, hero, dire_tower),
        Some(0),
        "Possessed Mask must not heal against an enemy tower"
    );

    // 4. Normal enemy hero with dealt > 0 -> heals 7 HP.
    duel_at_mid(&mut world);
    let enemy = hero_of(&world, DIRE);
    assert_eq!(
        heal_on_next_landed_attack(&mut world, hero, enemy),
        Some(value(mask, "lifesteal")),
        "Possessed Mask must still heal 7 HP on a normal damaging attack"
    );
}

#[test]
fn artifact02_chipped_vest_returns_physical_damage_mitigated_and_blocked_by_barrier_not_towers() {
    let (mut world, vest) = world_with_tier1_artifact("item_chipped_vest");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    duel_at_river(&mut world);
    dire_attacks_radiant(&mut world);
    let enemy_armor = world.stats.get(enemy).expect("enemy stats").armor;
    assert!(
        enemy_armor > Fixed::ZERO,
        "Dire hero has positive armor to distinguish Physical from Pure"
    );
    let expected = mitigate(
        value(vest, "damage_return_hero"),
        DamageKind::Physical,
        enemy_armor,
        0,
    );
    assert!(
        expected < value(vest, "damage_return_hero"),
        "armor must reduce physical return below raw 40"
    );
    let mut saw = None;
    for _ in 0..150 {
        let events = world.advance_trusted(&[]);
        for event in visible_events(&events, None) {
            if let EventKind::Damaged {
                source: Some(by),
                target,
                amount,
                kind,
                inflictor: Some(Inflictor::Item(used)),
                ..
            } = event
                && by == wire_id(hero)
                && target == wire_id(enemy)
                && used == vest
            {
                saw = Some((amount, kind));
                break;
            }
        }
        if saw.is_some() {
            break;
        }
    }
    assert_eq!(
        saw,
        Some((expected, DamageKind::Physical)),
        "Chipped Vest must return Physical damage mitigated by attacker armor"
    );

    assert_chipped_vest_spends_physical_barrier(&mut world, hero, enemy, vest, expected + 1);
    assert_chipped_vest_ignores_attacking_towers(world, hero, vest);
}

fn assert_chipped_vest_spends_physical_barrier(
    world: &mut World,
    hero: Entity,
    enemy: Entity,
    vest: ItemId,
    expected: i32,
) {
    // Physical barrier (Ash Legion Shield) must absorb Chipped Vest physical return damage.
    // Disarm Radiant so ONLY Chipped Vest's returned physical damage hits Dire's barrier.
    cheat(
        world,
        RADIANT,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Disarm,
            ticks: 300,
        },
    );
    let shield = item_by_key("item_ash_legion_shield").expect("shield");
    let shield_def = item_def(shield).expect("shield def");
    let barrier_effect = shield_def.modifiers[0].effect;
    world.put_modifier(
        enemy,
        crate::game::Modifier::new(
            shield_def.modifiers[0].kind(shield, 0, world.tick, false),
            Some(enemy),
            Some(Inflictor::Item(shield)),
            Some(shield_def.modifiers[0].ticks),
        ),
    );
    let barrier_before = barrier_left(world, enemy, barrier_effect).expect("barrier placed");
    let enemy_hp_before = world.health.get(enemy).expect("hp").hp;
    // Wait for one more attack from Dire onto Radiant.
    for _ in 0..150 {
        let events = world.advance_trusted(&[]);
        if visible_events(&events, None).into_iter().any(|event| {
            matches!(
                event,
                EventKind::Damaged {
                    source: Some(by),
                    target,
                    inflictor: Some(Inflictor::Item(used)),
                    ..
                } if by == wire_id(hero) && target == wire_id(enemy) && used == vest
            )
        }) {
            break;
        }
    }
    let barrier_after = barrier_left(world, enemy, barrier_effect).expect("barrier still stands");
    assert_eq!(
        barrier_before - barrier_after,
        expected,
        "the whole-point shield pays for the fractional remainder too"
    );
    assert!(
        world.health.get(enemy).expect("hp").hp >= enemy_hp_before,
        "attacker with physical barrier must lose no HP to Chipped Vest return"
    );
}

fn assert_chipped_vest_ignores_attacking_towers(mut world: World, hero: Entity, vest: ItemId) {
    let dire_tower = first_tower(&world, Team::Dire);
    let tower_pos = world.pos(dire_tower).expect("dire tower pos");
    cheat(
        &mut world,
        RADIANT,
        Cheat::Teleport {
            at: tower_pos + Vec2::from_ints(-250, 0),
        },
    );
    // Stop Radiant from attacking the tower so only tower shots happen.
    give(
        &mut world,
        RADIANT,
        Order::Move {
            target: Target::None,
        },
    );
    let tower_hp_before = world.health.get(dire_tower).expect("tower hp").hp;
    let tower_returned = returned_by(&mut world, (hero, dire_tower), vest, 120);
    assert!(
        tower_returned.is_empty(),
        "Chipped Vest must not return damage to attacking towers: {tower_returned:?}"
    );
    assert_eq!(
        world.health.get(dire_tower).expect("tower hp").hp,
        tower_hp_before
    );
}

#[test]
fn neutral_artifacts_illusions_do_not_inherit_mask_heal_dice_rolls_or_vest_return() {
    // Possessed Mask: illusions get attack_heal == 0.
    let (mut world, _) = world_with_tier1_artifact("item_possessed_mask");
    let hero = hero_of(&world, RADIANT);
    world.make_rune_illusions(hero);
    world.settle();
    let ill = world
        .entities
        .iter()
        .find(|&e| world.illusion.get(e).is_some_and(|i| i.of == hero))
        .expect("mask illusion");
    assert_eq!(
        world.stats.get(ill).expect("ill stats").attack_heal,
        0,
        "illusions must not inherit Possessed Mask attack_heal"
    );

    // Weighted Dice: illusions get roll_count == 1 and no bonus max damage spread.
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let hero = hero_of(&world, RADIANT);
    let hero_spread = world.stats.get(hero).expect("hero stats").damage_spread;
    world.make_rune_illusions(hero);
    world.settle();
    let ill = world
        .entities
        .iter()
        .find(|&e| world.illusion.get(e).is_some_and(|i| i.of == hero))
        .expect("dice illusion");
    let ill_stats = world.stats.get(ill).expect("ill stats");
    assert_eq!(
        ill_stats.roll_count, 1,
        "illusions must not inherit Weighted Dice roll_count"
    );
    assert_eq!(
        hero_spread - ill_stats.damage_spread,
        value(dice, "bonus_max_damage"),
        "illusions must not inherit Weighted Dice bonus_max_damage"
    );

    // Chipped Vest: attacking an illusion returns no damage.
    let (mut world, vest) = world_with_tier1_artifact("item_chipped_vest");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    duel_at_mid(&mut world);
    world.make_rune_illusions(hero);
    world.settle();
    let ill = world
        .entities
        .iter()
        .find(|&e| world.illusion.get(e).is_some_and(|i| i.of == hero))
        .expect("vest illusion");
    give(
        &mut world,
        DIRE,
        Order::Attack {
            target: Target::Unit(wire_id(ill)),
        },
    );
    assert!(
        returned_by(&mut world, (ill, enemy), vest, 150).is_empty(),
        "Chipped Vest illusion must not return attack damage"
    );
}

#[test]
fn artifact02_chipped_vest_reflected_physical_damage_grants_no_spell_lifesteal() {
    let (mut world, vest) = world_with_tier1_artifact("item_chipped_vest");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    cheat(
        &mut world,
        RADIANT,
        Cheat::Item {
            item: ItemId::VOODOO_MASK,
        },
    );
    duel_at_mid(&mut world);
    pools(&mut world, 50, 100);
    dire_attacks_radiant(&mut world);
    let mut saw_return = false;
    let mut regen_only = None;
    for _ in 0..150 {
        let before = world.health.get(hero).expect("hero hp").hp;
        let events = world.advance_trusted(&[]);
        let after = world.health.get(hero).expect("hero hp").hp;
        let evs = visible_events(&events, None);
        let returned = evs.iter().any(|event| {
            matches!(
                event,
                EventKind::Damaged {
                    source: Some(by),
                    target,
                    inflictor: Some(Inflictor::Item(used)),
                    ..
                } if *by == wire_id(hero) && *target == wire_id(enemy) && *used == vest
            )
        });
        let incoming: i32 = evs
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged { target, amount, .. } if *target == wire_id(hero) => {
                    Some(*amount)
                }
                _ => None,
            })
            .sum();
        if returned {
            let regen = regen_only.expect("previous regen tick");
            let net_gain = after - before + Fixed::from_int(incoming) - regen;
            assert!(
                net_gain.to_int() <= 0,
                "Chipped Vest physical return must not trigger Voodoo Mask spell lifesteal: net_gain={net_gain:?}"
            );
            saw_return = true;
            break;
        }
        if incoming == 0 {
            regen_only = Some(after - before);
        }
    }
    assert!(saw_return, "must observe Chipped Vest return hit");
}

#[test]
fn artifact09_weighted_dice_real_swings_roll_damage_twice_through_world_tick() {
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    disarm_dire(&mut world, 2_000);
    duel_at_river(&mut world);
    let stats = *world.stats.get(hero).expect("hero stats");
    assert_eq!(stats.roll_count, value(dice, "roll_count"));
    assert!(stats.damage_spread > 0);
    let span = u32::try_from(stats.damage_spread + 1).expect("span");
    let enemy_armor = world.stats.get(enemy).expect("enemy stats").armor;
    give(
        &mut world,
        RADIANT,
        Order::Attack {
            target: Target::Unit(wire_id(enemy)),
        },
    );

    let mut swings = 0;
    let mut second_roll_won = 0;
    let mut rng_probe = world.rng.clone();
    // Predict the next swing's two DamageRoll draws (each swing advances DamageRoll by 2).
    let next_draws = |probe: &mut crate::game::MatchRng| -> (i32, i32) {
        let r1 = probe.global(Purpose::DamageRoll).below(span) as i32;
        let r2 = probe.global(Purpose::DamageRoll).below(span) as i32;
        (r1, r2)
    };
    let mut expected_pair = next_draws(&mut rng_probe);

    for _ in 0..800 {
        // Keep enemy alive so Radiant swings repeatedly.
        world.health.get_mut(enemy).expect("enemy hp").hp =
            world.stats.get(enemy).expect("enemy stats").max_hp;
        let events = world.advance_trusted(&[]);
        for event in visible_events(&events, None) {
            if let EventKind::Damaged {
                source: Some(by),
                target,
                amount,
                inflictor: None,
                ..
            } = event
                && by == wire_id(hero)
                && target == wire_id(enemy)
            {
                let (r1, r2) = expected_pair;
                let single_dmg = mitigate(stats.damage + r1, DamageKind::Physical, enemy_armor, 0);
                let double_dmg = mitigate(
                    stats.damage + r1.max(r2),
                    DamageKind::Physical,
                    enemy_armor,
                    0,
                );
                assert_eq!(
                    amount, double_dmg,
                    "swing {swings} must use max(r1={r1}, r2={r2}) (double={double_dmg}, single={single_dmg})"
                );
                if double_dmg > single_dmg {
                    second_roll_won += 1;
                }
                swings += 1;
                expected_pair = next_draws(&mut rng_probe);
            }
        }
        if swings >= 15 && second_roll_won >= 3 {
            break;
        }
    }
    assert!(swings >= 10, "expected >=10 real swings, got {swings}");
    assert!(
        second_roll_won >= 1,
        "at least one real swing must strictly beat the first roll (would fail if roll_count were unwired)"
    );
}

#[test]
fn artifact09_weighted_dice_real_creep_last_hits_roll_bounty_twice_through_world_tick() {
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let hero = hero_of(&world, RADIANT);
    duel_at_river(&mut world);
    disarm_dire(&mut world, 3_000);
    assert_eq!(
        world.stats.get(hero).expect("stats").roll_count,
        value(dice, "roll_count")
    );
    let range = rules::MELEE_CREEP_BOUNTY;
    let span = u32::try_from(range.max - range.min + 1).expect("bounty span");

    let mut kills = 0;
    let mut second_roll_won = 0;
    for _ in 0..20 {
        let creep = world.spawn_unit(&MELEE_CREEP, Team::Dire, RIVER + Vec2::from_ints(120, 0));
        world.settle();
        world.health.get_mut(creep).expect("creep hp").hp = Fixed::from_int(1);
        // Snapshot RNG immediately before the kill so we know the exact two Bounty draws.
        let mut probe = world.rng.clone();
        let g1 = range.min + probe.global(Purpose::Bounty).below(span) as i32;
        let g2 = range.min + probe.global(Purpose::Bounty).below(span) as i32;
        give(
            &mut world,
            RADIANT,
            Order::Attack {
                target: Target::Unit(wire_id(creep)),
            },
        );
        let mut paid = None;
        for _ in 0..120 {
            let events = world.advance_trusted(&[]);
            for event in visible_events(&events, None) {
                if let EventKind::Died {
                    unit,
                    bounty: Some(amount),
                    ..
                } = event
                    && unit == wire_id(creep)
                {
                    paid = Some(amount);
                }
            }
            if paid.is_some() {
                break;
            }
        }
        let amount = paid.expect("creep kill bounty awarded");
        assert_eq!(
            amount,
            g1.max(g2),
            "creep last hit {kills} must pay max(g1={g1}, g2={g2})"
        );
        if g2 > g1 {
            second_roll_won += 1;
        }
        kills += 1;
    }
    assert_eq!(kills, 20);
    assert!(
        second_roll_won >= 1,
        "at least one real creep last hit must strictly beat the first bounty roll (would fail if roll_count were unwired)"
    );
}

#[test]
fn safety_bubble_absorbs_amplified_damage_on_an_illusion() {
    let mut world = duel_world(true, 19);
    start_game(&mut world);
    duel_at_river(&mut world);
    let hero = hero_of(&world, RADIANT);
    let enemy = hero_of(&world, DIRE);
    let bubble = item_by_key("item_safety_bubble").unwrap();
    world.inventory.get_mut(hero).unwrap().neutral = Some(crate::game::NeutralSlot {
        artifact: ItemStack::granted(bubble, RADIANT, 0, 1),
        enchantment: ItemStack::granted(bubble, RADIANT, 0, 1),
        tier: 2,
    });
    world.make_rune_illusions(hero);
    world.settle();
    let illusion = world
        .entities
        .iter()
        .find(|&unit| world.illusion.get(unit).is_some_and(|i| i.of == hero))
        .unwrap();
    let incoming = world.stats.get(illusion).unwrap().damage_taken_bp;
    assert!(incoming > rules::NOMINAL_BP);

    let damage = 5;
    world.push_hit(Some(enemy), illusion, damage, DamageKind::Pure, None);
    world.step();
    let left = world
        .neutral_items_rt
        .safety_bubbles
        .iter()
        .find(|entry| entry.entity == illusion)
        .unwrap()
        .left;
    assert_eq!(
        left,
        (value(bubble, "shield") - damage * incoming / rules::NOMINAL_BP)
            * crate::game::systems::neutral_items_rt::BUBBLE_SCALE
    );
}

fn mind_breaker_silence_ticks(
    enchantment: &str,
    curio: bool,
    potency: Option<bota_core::ItemPotency>,
) -> Option<u32> {
    let mut world = duel_world(true, 19);
    start_game(&mut world);
    duel_at_river(&mut world);
    let attacker = hero_of(&world, RADIANT);
    let victim = hero_of(&world, DIRE);
    let item = item_by_key("item_mind_breaker").unwrap();
    let enchantment = item_by_key(enchantment).unwrap();
    world.inventory.get_mut(attacker).unwrap().neutral = Some(crate::game::NeutralSlot {
        artifact: ItemStack::granted(item, RADIANT, 0, 1),
        enchantment: ItemStack::granted(enchantment, RADIANT, 0, 1),
        tier: 4,
    });
    if curio {
        world.neutral_items_rt.curio_boost.push((RADIANT, 30));
    }
    world.ensure_stats(attacker);
    let mut attack = crate::game::InstantAttackSpec::with_procs(attacker, victim);
    attack.can_miss = false;
    attack.item_potency = potency;
    world.perform_instant_attack(attack);
    world.step();

    world
        .modifiers
        .get(victim)
        .unwrap()
        .active()
        .find(|m| m.inflictor == Some(Inflictor::Item(item)))
        .unwrap()
        .ticks_total
}

#[test]
fn evolved_scales_mind_breaker_silence() {
    assert_eq!(
        mind_breaker_silence_ticks("item_enhancement_evolved", false, None),
        Some(72),
    );
}

#[test]
fn curio_and_evolved_multiply_mind_breaker_silence() {
    assert_eq!(
        mind_breaker_silence_ticks("item_enhancement_evolved", true, None),
        Some(94),
    );
}

#[test]
fn curio_and_explicit_attack_potency_multiply_mind_breaker_silence() {
    assert_eq!(
        mind_breaker_silence_ticks(
            "item_enhancement_brawny",
            true,
            Some(bota_core::ItemPotency::from_percent(50)),
        ),
        Some(39),
    );
}

/// Radiant at the river with `artifact` in its neutral slot (Quickened beside it), Dire 150 away,
/// and Dormant Curio's boost on Radiant when `curio`.
fn armed_duel(artifact: &str, curio: bool) -> (World, Entity, Entity, ItemId) {
    let mut world = duel_world(true, 19);
    start_game(&mut world);
    duel_at_river(&mut world);
    let hero = hero_of(&world, RADIANT);
    let foe = hero_of(&world, DIRE);
    let item = item_by_key(artifact).expect("registered artifact");
    let enchantment = item_by_key("item_enhancement_quickened").expect("registered enchantment");
    world.inventory.get_mut(hero).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: ItemStack::granted(item, RADIANT, 0, 1),
        enchantment: ItemStack::granted(enchantment, RADIANT, 0, 1),
        tier: 4,
    });
    if curio {
        world.neutral_items_rt.curio_boost.push((RADIANT, 30));
    }
    world.ensure_stats(hero);
    run_ticks(&mut world, 2);
    (world, hero, foe, item)
}

/// A lasting basic-dispellable stat change on a unit, its polarity that of `effect`.
fn put_dispellable(world: &mut World, on: Entity, effect: EffectId) {
    let delta = bota_core::StatDelta {
        move_speed_pct: if effect == EffectId::SLOWED { -20 } else { 20 },
        ..bota_core::StatDelta::ZERO
    };
    let kind = bota_core::ModifierKind::StatMod {
        effect,
        dispel: bota_core::Dispel::Basic,
        stackable: false,
        delta,
        flags: bota_core::ModFlags::NONE,
    };
    world.put_modifier(on, crate::game::Modifier::new(kind, None, None, Some(600)));
    world.ensure_stats(on);
}

/// The packets an item dealt over `ticks`, each with the tick it landed on.
fn item_packets(world: &mut World, item: ItemId, ticks: u32) -> Vec<(u32, i32, DamageKind)> {
    let mut packets = Vec::new();
    for _ in 0..ticks {
        for event in world.step() {
            if let EventKind::Damaged {
                amount,
                kind,
                inflictor: Some(Inflictor::Item(by)),
                ..
            } = event.kind()
                && by == item
            {
                packets.push((world.tick, amount, kind));
            }
        }
    }
    packets
}

#[test]
fn witchbane_cleanse_dispels_ally_debuffs_and_enemy_buffs() {
    let (mut world, hero, foe, item) = armed_duel("item_heavy_blade", false);
    put_dispellable(&mut world, hero, EffectId::SLOWED);
    put_dispellable(&mut world, foe, EffectId::RUNE_HASTE);
    let at = world.pos(foe).expect("standing");
    give(&mut world, RADIANT, neutral_use(Target::Pos(at)));
    run_ticks(&mut world, 2);
    assert!(!wears(&world, hero, EffectId::SLOWED));
    assert!(!wears(&world, foe, EffectId::RUNE_HASTE));
    assert_eq!(neutral_stack(&world, hero).id, item);
}

#[test]
fn witchbane_cleanse_deals_no_damage() {
    let (mut world, _, foe, item) = armed_duel("item_heavy_blade", false);
    let at = world.pos(foe).expect("standing");
    give(&mut world, RADIANT, neutral_use(Target::Pos(at)));
    assert_eq!(item_packets(&mut world, item, 10), Vec::new());
}

#[test]
fn brick_flies_and_lands_a_physical_packet_ticks_after_the_cast() {
    let (mut world, _, foe, item) = armed_duel("item_brick", false);
    let cast_tick = world.tick;
    give(&mut world, RADIANT, neutral_use(Target::Unit(wire_id(foe))));
    let packets = item_packets(&mut world, item, 30);
    assert_eq!(packets.len(), 1, "one packet: {packets:?}");
    let (landed, amount, kind) = packets[0];
    assert_eq!(kind, DamageKind::Physical);
    assert!(
        landed > cast_tick + 1,
        "the Brick travels: cast {cast_tick}, landed {landed}"
    );
    let armor = world.stats.get(foe).expect("stats").armor;
    assert_eq!(
        amount,
        mitigate(value(item, "damage"), DamageKind::Physical, armor, 0)
    );
}

#[test]
fn brick_and_headband_are_not_stopped_by_linkens_sphere() {
    for artifact in ["item_brick", "item_psychic_headband"] {
        let (mut world, _, foe, _) = armed_duel(artifact, false);
        let sphere = item_by_key("item_sphere").expect("Linken's Sphere");
        world.inventory.get_mut(foe).expect("bag").slots[0] =
            Some(ItemStack::granted(sphere, DIRE, 0, 0));
        world.ensure_stats(foe);
        run_ticks(&mut world, 1);
        give(&mut world, RADIANT, neutral_use(Target::Unit(wire_id(foe))));
        run_ticks(&mut world, 20);
        let sphere_wait = world.inventory.get(foe).expect("bag").slots[0]
            .expect("the sphere")
            .cooldown;
        assert_eq!(sphere_wait, 0, "{artifact} leaves Linken's Sphere ready");
    }
}

#[test]
fn brick_drains_magical_then_physical_then_all_damage_barriers() {
    use bota_core::BarrierKind;
    let (mut world, _, foe, item) = armed_duel("item_brick", false);
    let classes = [
        (EffectId::WARCRY_BARRIER, BarrierKind::All),
        (EffectId::BULLDOZE_BARRIER, BarrierKind::Physical),
        (EffectId::RESONANT_PULSE_BARRIER, BarrierKind::Magical),
    ];
    // Magical and physical barriers that the drain empties between them, and an all-damage
    // one laid first that only the physical packet reaches.
    let each = value(item, "barrier_damage") / 2;
    let whole = 1000;
    for (effect, kind) in classes {
        let barrier = bota_core::ModifierKind::Barrier {
            effect,
            dispel: bota_core::Dispel::No,
            kind,
            remaining: if kind == BarrierKind::All {
                whole
            } else {
                each
            },
        };
        world.put_modifier(
            foe,
            crate::game::Modifier::new(barrier, None, None, Some(900)),
        );
    }
    give(&mut world, RADIANT, neutral_use(Target::Unit(wire_id(foe))));
    run_ticks(&mut world, 30);
    let left: Vec<_> = world
        .modifiers
        .get(foe)
        .expect("modifiers")
        .active()
        .filter_map(|held| match held.kind {
            bota_core::ModifierKind::Barrier {
                kind, remaining, ..
            } => Some((kind, remaining)),
            _ => None,
        })
        .collect();
    assert_eq!(
        left.len(),
        1,
        "the drain empties the magical and physical barriers: {left:?}"
    );
    let (kind, remaining) = left[0];
    assert_eq!(kind, BarrierKind::All);
    assert!(
        remaining > whole - value(item, "barrier_damage"),
        "the drain does not reach the all-damage barrier: {remaining} left"
    );
}

#[test]
fn jidi_pollen_bag_leaves_its_victim_one_hit_point() {
    let (mut world, hero, foe, item) = armed_duel("item_jidi_pollen_bag", false);
    let disarmed = bota_core::ModifierKind::Control {
        control: bota_core::Control::Disarm,
        effect: EffectId::DISARMED,
    };
    for unit in [hero, foe] {
        world.put_modifier(
            unit,
            crate::game::Modifier::new(disarmed, None, None, Some(900)),
        );
        world.set_order(unit, crate::game::UnitOrder::Stand);
    }
    let apart = world.pos(hero).expect("standing") + Vec2::from_ints(600, 0);
    world.transform.get_mut(foe).expect("standing").pos = apart;
    run_ticks(&mut world, 1);
    give(&mut world, RADIANT, neutral_use(Target::None));
    let mut packets = Vec::new();
    for _ in 0..90 {
        // Below one pulse, so that only the floor can keep it standing.
        world.health.get_mut(foe).expect("hp").hp = Fixed::from_int(2);
        packets.extend(item_packets(&mut world, item, 1));
        assert!(world.alive(foe), "Pollinate is non-lethal: {packets:?}");
    }
    assert!(packets.len() >= 2, "Pollinate beats: {packets:?}");
    assert!(world.health.get(foe).expect("hp").hp >= Fixed::ONE);
}

#[test]
fn safety_bubble_lets_its_wearers_own_damage_through_and_keeps_its_rearm_clock() {
    let (mut world, hero, _, _) = armed_duel("item_safety_bubble", false);
    let bubble = |world: &World| {
        world
            .neutral_items_rt
            .safety_bubbles
            .iter()
            .find(|entry| entry.entity == hero)
            .copied()
            .expect("an armed bubble")
    };
    let before = bubble(&world);
    let hp = world.health.get(hero).expect("hp").hp;
    world.push_hit(Some(hero), hero, 40, DamageKind::Pure, None);
    world.step();
    assert_eq!(bubble(&world), before);
    assert!(world.health.get(hero).expect("hp").hp <= hp - Fixed::from_int(39));
}

/// A hit past 21.47 million hit points no longer fits `i32` in hundredths; the soak takes it in
/// `i64` and lets what the bubble cannot hold through, where it once overflowed.
#[test]
fn safety_bubble_soaks_a_hit_too_large_to_count_in_hundredths_as_i32() {
    let (mut world, hero, enemy, _) = armed_duel("item_safety_bubble", false);
    assert!(
        world
            .neutral_items_rt
            .safety_bubbles
            .iter()
            .any(|entry| entry.entity == hero && entry.left > 0)
    );
    world.push_hit(Some(enemy), hero, 30_000_000, DamageKind::Pure, None);
    world.step();
    assert!(!world.alive(hero));
}

#[test]
fn safety_bubble_with_dormant_curio_holds_one_hundred_sixty_two_and_a_half() {
    let (world, hero, _, item) = armed_duel("item_safety_bubble", true);
    let left = world
        .neutral_items_rt
        .safety_bubbles
        .iter()
        .find(|entry| entry.entity == hero)
        .expect("an armed bubble")
        .left;
    assert_eq!(value(item, "shield"), 125);
    assert_eq!(left, 16_250, "hundredths of a hit point");
}

#[test]
fn balmhook_mends_the_friendly_unit_a_spell_targets_at_its_curio_rate() {
    let (mut world, hero, _, item) = armed_duel("item_balmhook", true);
    let at = world.pos(hero).expect("standing");
    let friend = world.spawn_unit(&MELEE_CREEP, Team::Radiant, at + Vec2::from_ints(100, 0));
    world.ensure_stats(friend);
    world.fill_pools(friend);
    world.on_spell_cast_neutral(hero, 0, Target::Unit(wire_id(friend)));
    let mending = |unit| {
        world.modifiers.get(unit).and_then(|on_it| {
            on_it.active().find_map(|held| match held.kind {
                bota_core::ModifierKind::Mending { per_tick, .. }
                    if held.inflictor == Some(Inflictor::Item(item)) =>
                {
                    Some(per_tick)
                }
                _ => None,
            })
        })
    };
    let per_second = value(item, "bonus_health_regen") * 130;
    assert_eq!(
        mending(friend),
        Some(Fixed::from_ratio(
            per_second,
            100 * rules::TICKS_PER_SECOND as i32
        ))
    );
    assert_eq!(mending(hero), None, "the caster is not the recipient");
}

#[test]
fn minotaur_horn_lesser_avatar_lasts_longer_with_dormant_curio() {
    let lasting = |curio| {
        let (mut world, hero, _, item) = armed_duel("item_minotaur_horn", curio);
        give(&mut world, RADIANT, neutral_use(Target::None));
        run_ticks(&mut world, 1);
        world
            .modifiers
            .get(hero)
            .and_then(|on_it| {
                on_it
                    .active()
                    .find(|held| held.inflictor == Some(Inflictor::Item(item)))
                    .and_then(|held| held.ticks_total)
            })
            .expect("Lesser Avatar")
    };
    assert_eq!(lasting(false), 90);
    assert_eq!(lasting(true), 117);
}

/// How long a unit was given to live, if it lives on a clock.
fn timed_life_of(world: &World, unit: Entity) -> Option<u32> {
    world.modifiers.get(unit)?.active().find_map(|held| {
        (held.kind == bota_core::ModifierKind::TimedLife)
            .then_some(held.ticks_total)
            .flatten()
    })
}

#[test]
fn book_of_the_dead_summons_two_warriors_and_two_archers_for_sixty_five_seconds() {
    let (mut world, hero, _, item) = armed_duel("item_demonicon", false);
    let before: Vec<Entity> = world.entities.iter().collect();
    give(&mut world, RADIANT, neutral_use(Target::None));
    let summons: Vec<Entity> = world
        .entities
        .iter()
        .filter(|unit| !before.contains(unit) && timed_life_of(&world, *unit).is_some())
        .collect();
    let mut bodies: Vec<i32> = summons
        .iter()
        .map(|&unit| world.stats.get(unit).expect("stats").max_hp.to_int())
        .collect();
    bodies.sort_unstable();
    assert_eq!(bodies, vec![1300, 1300, 1600, 1600]);
    for &unit in &summons {
        assert_eq!(world.owner.get(unit), Some(&RADIANT));
        assert_eq!(world.team.get(unit), Some(&Team::Radiant));
        assert_eq!(
            timed_life_of(&world, unit),
            Some(65 * rules::TICKS_PER_SECOND)
        );
    }
    assert_eq!(
        neutral_stack(&world, hero).cooldown,
        item_def(item).expect("book").cooldown
    );
}

#[test]
fn only_flagged_artifact_values_receive_curio_potency() {
    let storm = item_by_key("item_stormcrafter").and_then(item_def).unwrap();
    let kit = item_by_key("item_foragers_kit").and_then(item_def).unwrap();
    let mana = item_by_key("item_mana_draught").and_then(item_def).unwrap();
    assert_eq!(
        storm.curio_value("damage", storm.value_int("damage"), 120),
        108
    );
    assert_eq!(
        kit.curio_value("gold_amount", kit.value_int("gold_amount"), 130),
        kit.value_int("gold_amount")
    );
    assert_eq!(
        mana.curio_value("mana_restore", mana.value_int("mana_restore"), 130),
        mana.value_int("mana_restore")
    );
    assert_eq!(mana.curio_value("mana_restore_pct", 100, 130), 130);
}

#[test]
fn curio_scales_helm_of_the_hiveminds_carried_cast_range() {
    let cast_range = |curio| {
        let (world, hero, _, _) = armed_duel("item_helm_of_the_hivemind", curio);
        world.stats.get(hero).unwrap().cast_range_bonus
    };
    let helm = bota_core::item_def(item_by_key("item_helm_of_the_hivemind").unwrap()).unwrap();
    let carried = helm.carried_at(false, 1).cast_range_bonus;
    assert_eq!(cast_range(true) - cast_range(false), carried * 30 / 100);
}

#[test]
fn prophets_pendulum_lethal_delayed_debt_kills_carrier() {
    let (mut world, hero, foe, _) = armed_duel("item_prophets_pendulum", false);
    world.set_order(foe, crate::game::UnitOrder::Stand);
    world.set_order(hero, crate::game::UnitOrder::Stand);
    world.transform.get_mut(foe).unwrap().pos = MID + Vec2::from_ints(1200, 0);
    world.health.get_mut(hero).unwrap().hp = Fixed::from_int(500);
    world.push_hit(Some(foe), hero, 700, DamageKind::Pure, None);
    world.step();
    assert!(
        world.alive(hero),
        "Pendulum must initially delay part of the 700 hit so carrier survives the initial tick"
    );
    for _ in 0..270 {
        world.step();
    }
    assert!(
        !world.alive(hero),
        "lethal damage delayed by Prophet's Pendulum must kill the carrier"
    );
}

fn collect_pendulum_repayment(
    world: &mut World,
    hero: Entity,
    pendulum: ItemId,
    ticks: u32,
) -> (i32, Vec<Option<bota_proto::EntityId>>) {
    let mut repaid = 0;
    let mut sources = Vec::new();
    for _ in 0..ticks {
        for ev in world.step() {
            if let EventKind::Damaged {
                source,
                target,
                amount,
                inflictor: Some(Inflictor::Item(item)),
                ..
            } = ev.kind()
                && target == wire_id(hero)
                && item == pendulum
            {
                repaid += amount;
                sources.push(source);
            }
        }
    }
    (repaid, sources)
}

#[test]
fn prophets_pendulum_repayment_ignores_incoming_amp_and_attacker_combo_breaker() {
    let (mut world, hero, foe, pendulum) = armed_duel("item_prophets_pendulum", false);
    world.set_order(foe, crate::game::UnitOrder::Stand);
    world.set_order(hero, crate::game::UnitOrder::Stand);
    world.transform.get_mut(foe).unwrap().pos = MID + Vec2::from_ints(1200, 0);
    world.stats.get_mut(hero).unwrap().max_hp = Fixed::from_int(3000);
    world.health.get_mut(hero).unwrap().hp = Fixed::from_int(2500);
    let amp_mod = bota_core::ModifierKind::StatMod {
        effect: EffectId::SHADOWRAZE,
        dispel: bota_core::Dispel::Basic,
        stackable: false,
        delta: bota_core::StatDelta {
            incoming_damage_pct: 50,
            ..bota_core::StatDelta::ZERO
        },
        flags: bota_core::ModFlags::NONE,
    };
    world.put_modifier(
        hero,
        crate::game::Modifier::new(amp_mod, Some(foe), None, Some(600)),
    );
    world.refresh_stats();

    // 100 Pure * 1.50 incoming = 150 post-mitigation; 30% delayed = 45.
    world.push_hit(Some(foe), hero, 100, DamageKind::Pure, None);
    world.step();
    world.put_modifier(
        foe,
        crate::game::Modifier::new(
            bota_core::ModifierKind::ComboBreaker,
            Some(foe),
            None,
            Some(600),
        ),
    );
    world.refresh_stats();
    let (repaid, _) = collect_pendulum_repayment(&mut world, hero, pendulum, 270);
    assert_eq!(
        repaid, 45,
        "Pendulum must repay exact 1x debt despite incoming amp and Combo Breaker"
    );

    world.push_hit(None, hero, 100, DamageKind::Pure, None);
    world.step();
    let (_, sources) = collect_pendulum_repayment(&mut world, hero, pendulum, 60);
    assert!(!sources.is_empty() && sources.iter().all(Option::is_none));
}
