//! Acquisition and loss, through the player order path, against build 6997 observations.

use dotaoss_core::{HEROES, SCEPTER_ITEM, ability_def, item_by_key};
use dotaoss_proto::{
    AbilityId, Cheat, HeroId, ItemId, ItemSlot, Order, Pick, SlotId, Target, Team, UpgradeKind,
};

use super::support::{LocalDriver, config_with_rules};
use crate::game::{Entity, World, wire_id};

fn game(hero: HeroId) -> LocalDriver<2> {
    let mut config = config_with_rules(dotaoss_core::DEMO_ID, dotaoss_proto::RulePreset::HeroDemo);
    config.cheats = true;
    config.picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Radiant,
            hero: HeroId::ALCHEMIST,
        },
    ];
    let mut game = LocalDriver::new(&config, false, false);
    for seat in &mut game.local.world_mut().seats {
        seat.gold = 100_000;
    }
    let shard = item_by_key("item_aghanims_shard").unwrap();
    game.local.world_mut().advance_shop_stock(
        dotaoss_core::item_def(shard)
            .unwrap()
            .stock
            .unwrap()
            .opens_ticks,
    );
    game.run(1);
    game
}

fn buy(game: &mut LocalDriver<2>, seat: usize, item: ItemId) {
    game.give(seat, None, Order::Buy { item });
    assert!(
        game.rejected[seat].is_empty(),
        "buy {item:?}: {:?}",
        game.rejected[seat]
    );
    game.run(2);
}

/// Brings a purchased upgrade into effect: at once for most heroes, and for one whose upgrade
/// offers numbered options, once its player chooses the first of them through the order path.
fn settle_upgrade(game: &mut LocalDriver<2>, hero: Entity, upgrade: UpgradeKind) {
    let has_effect = |game: &LocalDriver<2>| match upgrade {
        UpgradeKind::Scepter => game.local.world().has_scepter(hero),
        UpgradeKind::Shard => game.local.world().has_shard(hero),
    };
    if game.local.world().numbered_upgrade_options_of(hero) > 0 {
        assert!(
            !has_effect(game),
            "{upgrade:?} does nothing before its option is chosen"
        );
        game.give(
            0,
            None,
            Order::ChooseUpgrade {
                upgrade,
                option: core::num::NonZeroU8::new(1).expect("nonzero"),
            },
        );
        assert!(
            game.rejected[0].is_empty(),
            "choose {upgrade:?}: {:?}",
            game.rejected[0]
        );
        game.run(1);
    }
    assert!(has_effect(game), "{upgrade:?} in effect");
}

fn slot(world: &World, hero: Entity, item: ItemId) -> ItemSlot {
    ItemSlot::new(
        world
            .inventory
            .get(hero)
            .unwrap()
            .slots
            .iter()
            .position(|held| held.is_some_and(|stack| stack.id == item))
            .expect("purchased item") as u8,
    )
    .expect("item slot fits")
}

fn check(game: &LocalDriver<2>, hero: Entity, stage: usize, failures: &mut Vec<String>) {
    let world = game.local.world();
    let key = dotaoss_core::hero_def(*world.hero.get(hero).unwrap())
        .unwrap()
        .key;
    let player = game.view(0).player(SlotId::of::<0>()).unwrap();
    let abilities = player
        .kit
        .as_ref()
        .map(|kit| &kit.abilities)
        .or_else(|| {
            player
                .unit
                .and_then(|id| game.view(0).unit(id))
                .map(|unit| &unit.abilities)
        })
        .expect("own hero's kit");
    for (button, ability) in abilities
        .iter()
        .enumerate()
        .filter(|(_, ability)| ability.id != dotaoss_proto::AbilityId::EMPTY)
    {
        let order = Order::Cast {
            slot: dotaoss_proto::AbilitySlot::new(button as u8).expect("button fits"),
            target: Target::None,
        };
        let mapped = world
            .book_order(hero, order)
            .expect("HUD button maps to book");
        let crate::game::ResolvedOrder::Cast { slot, .. } = mapped else {
            unreachable!()
        };
        assert_eq!(
            world.abilities.get(hero).unwrap().slots[usize::from(slot.index())].id,
            ability.id,
            "{key} button {button}"
        );
    }
    let fixture = if world.seats[0].level == 30 {
        include_str!("agha_grants/levelled.txt")
    } else {
        include_str!("agha_grants/level_one.txt")
    };
    for ability in &world.abilities.get(hero).unwrap().slots {
        if ability_def(ability.id).is_some_and(|def| def.granted_by_scepter || def.granted_by_shard)
        {
            let ability_key = ability_def(ability.id).unwrap().key;
            assert!(
                fixture.lines().any(|line| {
                    let mut fields = line.split_whitespace();
                    fields.next() == Some(key) && fields.next() == Some(ability_key)
                }),
                "{key} {ability_key} needs an observed acquisition row"
            );
        }
    }
    for line in fixture.lines().filter(|line| !line.starts_with('#')) {
        let row: Vec<_> = line.split_whitespace().collect();
        if row[0] != key {
            continue;
        }
        let id = dotaoss_core::ABILITIES
            .iter()
            .find(|ability| ability.key == row[1])
            .unwrap()
            .id;
        let rank: u8 = row[2 + stage * 3].parse().unwrap();
        let hidden = row[3 + stage * 3] == "1";
        let position: i32 = row[4 + stage * 3].parse().unwrap();
        let actual = abilities
            .iter()
            .enumerate()
            .find(|(_, ability)| ability.id == id);
        if hidden != actual.is_none()
            || actual
                .is_some_and(|(at, ability)| at as i32 != position || ability.level != Some(rank))
        {
            failures.push(format!("{key} {} stage {stage}: expected rank {rank}, hidden {hidden}, slot {position}; got {actual:?}", row[1]));
        }
        if let Some(held) = world
            .abilities
            .get(hero)
            .unwrap()
            .slots
            .iter()
            .find(|held| held.id == id)
            && ability_def(id).is_some_and(|def| def.granted_by_shard || def.granted_by_scepter)
            && held.level != rank
        {
            failures.push(format!(
                "{key} {} stage {stage}: book rank {} != {rank}",
                row[1], held.level
            ));
        }
    }
    if world.seats[0].level == 30 {
        check_upgraded_properties(world, hero, stage, failures);
    }
}

fn check_upgraded_properties(
    world: &World,
    hero: Entity,
    stage: usize,
    failures: &mut Vec<String>,
) {
    let key = dotaoss_core::hero_def(*world.hero.get(hero).unwrap())
        .unwrap()
        .key;
    let column = match stage {
        1 | 3 => 4,
        4 => 6,
        5 => 5,
        _ => 3,
    };
    for line in include_str!("agha_grants/upgrades.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let row: Vec<_> = line.split_whitespace().collect();
        if row[0] != key {
            continue;
        }
        let def = dotaoss_core::ABILITIES
            .iter()
            .find(|ability| ability.key == row[1])
            .unwrap();
        let rank = world
            .abilities
            .get(hero)
            .unwrap()
            .slots
            .iter()
            .find(|held| held.id == def.id)
            .unwrap()
            .level;
        let (actual, expected) = match row[2] {
            "cooldown" => (
                world.ability_cooldown(hero, def.id, rank),
                dotaoss_core::Ms::secs(row[column]).ticks(),
            ),
            "mana" => (
                world.ability_mana_cost(hero, def.id, rank) as u32,
                row[column].parse().unwrap(),
            ),
            "range" => (
                world.ability_cast_range(hero, def.id, rank, false) as u32,
                row[column].parse().unwrap(),
            ),
            "passive" => (
                u32::from(dotaoss_core::ability_passive(
                    def.id,
                    world.effective_upgrades_of(hero),
                )),
                u32::from(row[column] == "true"),
            ),
            _ => unreachable!(),
        };
        if actual != expected {
            failures.push(format!(
                "{key} {} {} stage {stage}: {actual} != {expected}",
                row[1], row[2]
            ));
        }
    }
}

fn new_grant_state(game: &LocalDriver<2>, scepter: bool) {
    let player = game.view(0).player(SlotId::of::<0>()).unwrap();
    let unit = game.view(0).unit(player.unit.unwrap()).unwrap();
    for ability in &unit.abilities {
        let Some(def) = ability_def(ability.id) else {
            continue;
        };
        if ability.level == Some(0)
            || if scepter {
                !def.granted_by_scepter
            } else {
                !def.granted_by_shard
            }
        {
            continue;
        }
        assert_eq!(
            ability.cooldown_left,
            dotaoss_proto::Ticks::ZERO,
            "{} new grant has no running cooldown",
            def.key
        );
        assert_eq!(
            ability.charge_restore_left,
            dotaoss_proto::Ticks::ZERO,
            "{} new grant has no running recharge",
            def.key
        );
        if let Some(capacity) =
            dotaoss_core::ability_data(def.key).and_then(|data| data.find("AbilityCharges"))
        {
            assert_eq!(
                i32::from(ability.charges),
                capacity.at(0).int(),
                "{} initial charges",
                def.key
            );
        }
    }
}

#[test]
fn every_hero_buys_aghanim_upgrades_with_the_observed_grants_and_views() {
    let shard = item_by_key("item_aghanims_shard").unwrap();
    let blessing = item_by_key("item_ultimate_scepter_2").unwrap();
    let mut failures = Vec::new();
    for (hero, trained) in HEROES
        .into_iter()
        .flat_map(|hero| [false, true].map(|trained| (hero, trained)))
    {
        let mut game = game(hero.id);
        if trained {
            let world = game.local.world_mut();
            world.grant_xp(0, dotaoss_core::rules::XP_THRESHOLDS[29], &mut Vec::new());
            let unit = world.seats[0].unit.unwrap();
            for index in 0..world.abilities.get(unit).unwrap().slots.len() {
                while world.learn(unit, index) {}
            }
            game.run(1);
        }
        let unit = game.local.world().seats[0].unit.unwrap();
        check(&game, unit, 0, &mut failures);
        buy(&mut game, 0, SCEPTER_ITEM);
        settle_upgrade(&mut game, unit, UpgradeKind::Scepter);
        if matches!(hero.id, HeroId::DRAGON_KNIGHT | HeroId::BREWMASTER) {
            let world = game.local.world();
            let id = if hero.id == HeroId::DRAGON_KNIGHT {
                dotaoss_proto::AbilityId::ELDER_DRAGON_FORM
            } else {
                dotaoss_proto::AbilityId::PRIMAL_SPLIT
            };
            let index = world
                .abilities
                .get(unit)
                .unwrap()
                .slots
                .iter()
                .position(|held| held.id == id)
                .unwrap();
            let ability = world
                .ability_state(unit, crate::game::BookSlot::new(index as u8))
                .unwrap();
            assert_eq!(
                world.cast_blocked(unit, ability, ability_def(id).unwrap()),
                None,
                "{} Scepter grants a castable ultimate",
                hero.key
            );
        }
        check(&game, unit, 1, &mut failures);
        new_grant_state(&game, true);
        let world = game.local.world_mut();
        let cooldowns: Vec<_> = world
            .abilities
            .get(unit)
            .unwrap()
            .slots
            .iter()
            .filter(|held| {
                ability_def(held.id)
                    .is_some_and(|def| def.granted_by_scepter || def.granted_by_shard)
            })
            .map(|held| (held.id, held.cooldown))
            .collect();
        world.bury(vec![(unit, None)], &mut Vec::new());
        game.run(1);
        assert!(game.local.world().has_scepter(unit));
        check(&game, unit, 1, &mut failures);
        for (id, cooldown) in cooldowns {
            let held = game
                .local
                .world()
                .abilities
                .get(unit)
                .unwrap()
                .slots
                .iter()
                .find(|held| held.id == id)
                .unwrap();
            if held.cooldown != cooldown.saturating_sub(1) {
                failures.push(format!(
                    "{} {id:?} cooldown changed on death: {} != {}",
                    hero.key,
                    held.cooldown,
                    cooldown.saturating_sub(1)
                ));
            }
        }
        game.give_cheat(0, None, dotaoss_proto::Cheat::Respawn);
        game.run(1);
        let clock_start = game.local.tick();
        let clocks: Vec<_> = game
            .local
            .world_mut()
            .abilities
            .get_mut(unit)
            .unwrap()
            .slots
            .iter_mut()
            .filter(|held| {
                held.id == dotaoss_proto::AbilityId::TIME_LAPSE
                    || ability_def(held.id).is_some_and(|def| def.granted_by_scepter)
            })
            .map(|held| {
                held.cooldown = 900;
                held.id
            })
            .collect();
        let item_slot = slot(game.local.world(), unit, SCEPTER_ITEM);
        game.give(
            0,
            None,
            Order::Put {
                slot: item_slot,
                target: dotaoss_proto::PutTarget::None,
            },
        );
        game.run(2);
        assert!(!game.local.world().has_scepter(unit));
        check(&game, unit, 2, &mut failures);
        buy(&mut game, 0, SCEPTER_ITEM);
        check(&game, unit, 3, &mut failures);
        for id in clocks {
            let held = game
                .local
                .world()
                .abilities
                .get(unit)
                .unwrap()
                .slots
                .iter()
                .find(|held| held.id == id)
                .unwrap();
            let expected = 900 - (game.local.tick() - clock_start);
            if held.cooldown != expected {
                failures.push(format!(
                    "{} {id:?} cooldown across reacquisition: {} != {expected}",
                    hero.key, held.cooldown
                ));
            }
        }
        let item_slot = slot(game.local.world(), unit, SCEPTER_ITEM);
        game.give(0, None, Order::Sell { slot: item_slot });
        game.run(2);
        assert!(!game.local.world().has_scepter(unit));
        check(&game, unit, 2, &mut failures);
        buy(&mut game, 0, shard);
        settle_upgrade(&mut game, unit, UpgradeKind::Shard);
        check(&game, unit, 5, &mut failures);
        new_grant_state(&game, false);
        buy(&mut game, 0, blessing);
        assert!(game.local.world().upgrades_of(unit).scepter_blessing);
        check(&game, unit, 4, &mut failures);
        game.local.world_mut().abandon_seat(SlotId::of::<0>());
        game.run(1);
        assert!(
            game.local
                .world()
                .controlled_seat(SlotId::of::<1>(), wire_id(unit))
                .is_some()
        );
        let handle = game
            .view(1)
            .player(SlotId::of::<0>())
            .unwrap()
            .unit
            .unwrap();
        let controlled = game.view(1).unit(handle).unwrap();
        assert_eq!(
            controlled.abilities,
            game.view(0).unit(handle).unwrap().abilities
        );

        let mut gifted = self::game(hero.id);
        let recipient = gifted.local.world().seats[0].unit.unwrap();
        let alchemist = gifted.local.world().seats[1].unit.unwrap();
        buy(&mut gifted, 1, SCEPTER_ITEM);
        let at = slot(gifted.local.world(), alchemist, SCEPTER_ITEM);
        let recipient_handle = gifted
            .view(1)
            .player(SlotId::of::<0>())
            .unwrap()
            .unit
            .unwrap();
        gifted.give(
            1,
            None,
            Order::Use {
                slot: at,
                target: Target::Unit(recipient_handle),
            },
        );
        assert!(gifted.rejected[1].is_empty());
        gifted.run(30);
        assert!(gifted.local.world().upgrades_of(recipient).scepter_blessing);
        check(&gifted, recipient, 1, &mut failures);
    }
    assert!(
        failures.is_empty(),
        "{} discrepancies:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Sniper's book keeps Concussive Grenade, its Shard's, between Take Aim and Assassinate, and its
/// bar hides it until the Shard is bought: Assassinate is the fourth button but the sixth entry.
/// Every order of a seat names the button, the tester's cheat included.
#[test]
fn the_learn_ability_cheat_raises_the_ability_on_the_button_it_names() {
    let mut game = game(HeroId::SNIPER);
    let unit = game.local.world().seats[0].unit.unwrap();
    let button = game
        .view(0)
        .unit(
            game.view(0)
                .player(SlotId::of::<0>())
                .unwrap()
                .unit
                .unwrap(),
        )
        .unwrap()
        .abilities
        .iter()
        .position(|ability| ability.id == AbilityId::ASSASSINATE)
        .expect("the bar shows Assassinate");
    let entry = game
        .local
        .world()
        .abilities
        .get(unit)
        .unwrap()
        .slots
        .iter()
        .position(|held| held.id == AbilityId::ASSASSINATE)
        .expect("the book holds Assassinate");
    assert_ne!(button, entry, "the hidden Shard grant sits between them");
    game.give_cheat(
        0,
        None,
        Cheat::LearnAbility {
            slot: dotaoss_proto::AbilityListIndex::new(u8::try_from(button).unwrap()).unwrap(),
        },
    );
    assert!(game.rejected[0].is_empty(), "{:?}", game.rejected[0]);
    game.run(1);
    assert_eq!(
        game.local
            .world()
            .carried_level(unit, AbilityId::ASSASSINATE),
        1
    );
    let shown = game
        .view(0)
        .unit(
            game.view(0)
                .player(SlotId::of::<0>())
                .unwrap()
                .unit
                .unwrap(),
        )
        .unwrap()
        .abilities[button]
        .level;
    assert_eq!(shown, Some(1), "the button named is the one that rose");
}
