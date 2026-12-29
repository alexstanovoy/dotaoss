//! The other side cannot tell a hero from its illusions by anything it is
//! told; the hero's own side can.

use dotaoss_core::{ModifierKind, rules};
use dotaoss_proto::{EventKind, Team, Vec2};

use crate::game::{Entity, Illusion, Modifier, UnitOrder, World};

/// How long a stand-in illusion lasts.
const STAND_IN_TICKS: u32 = 20 * dotaoss_core::rules::TICKS_PER_SECOND;

/// A stand-in for what an illusion maker makes: a body of the hero's seat
/// and kind at `at`, with the hero's level, abilities, items, modifiers
/// (its souls among them), health and mana, facing as it does and standing
/// still, an illusion of it for [`STAND_IN_TICKS`], the other side's aims at
/// the hero called off.
pub fn stand_in_illusion(world: &mut World, hero: Entity, at: Vec2) -> Entity {
    let team = *world.team.get(hero).expect("a side");
    let slot = *world.owner.get(hero).expect("a seat");
    let kind = *world.hero.get(hero).expect("a hero");
    let illusion = world.spawn_hero(team, at, slot, kind);
    let level = *world.level.get(hero).expect("a level");
    let book = world.abilities.get(hero).expect("a kit").clone();
    let bag = world.inventory.get(hero).expect("a bag").clone();
    let modifiers = world.modifiers.get(hero).cloned();
    let health = *world.health.get(hero).expect("health");
    let mana = *world.mana.get(hero).expect("mana");
    let facing = world.transform.get(hero).expect("standing").facing;
    world.level.insert(illusion, level);
    world.abilities.insert(illusion, book);
    world.inventory.insert(illusion, bag);
    if let Some(modifiers) = modifiers {
        world.modifiers.insert(illusion, modifiers);
    }
    world.health.insert(illusion, health);
    world.mana.insert(illusion, mana);
    world.transform.get_mut(illusion).expect("standing").facing = facing;
    world.set_order(illusion, UnitOrder::Stand);
    world.illusion.insert(
        illusion,
        Illusion {
            of: hero,
            controller: None,
            made: world.tick,
            dealt_bp: rules::NOMINAL_BP,
            taken_bp: rules::NOMINAL_BP,
            item_potency: dotaoss_core::ItemPotency::ILLUSION,
            strong: false,
            full_vision: false,
            snapshot_scepter: false,
            snapshot_shard: false,
            snapshot_hero: None,
        },
    );
    world.put_modifier(
        illusion,
        Modifier::new(
            ModifierKind::Illusion,
            Some(hero),
            None,
            Some(STAND_IN_TICKS),
        ),
    );
    world.call_off_aims_at(hero);
    world.settle();
    illusion
}

#[test]
fn hidden_dealer_non_hero_death_clears_credited_hero() {
    use crate::game::{Event, EventVisibility};
    use dotaoss_proto::EntityId;

    let id = |idx| EntityId::new(idx, 1);
    let events = [Event::Fact {
        kind: EventKind::Died {
            unit: id(10),
            killer: Some(id(1)),
            denied: false,
            assists: 0b10,
            credited_hero: Some(Box::new(id(2))),
            pose: None,
            audience: None,
        },
        visible_to: EventVisibility::Everyone,
        gold_hidden_from: Some(Team::Dire),
        source_told_to: EventVisibility::of(true, false),
    }];
    let dire = crate::game::perspective::visible_events(&events, Some(Team::Dire));
    let Some(EventKind::Died {
        killer,
        assists,
        credited_hero,
        ..
    }) = dire.first()
    else {
        panic!("expected Died event");
    };
    assert_eq!(
        (*killer, *assists, credited_hero.as_deref()),
        (None, 0, None)
    );
}

/// The illusions of one hero all wear the sheet the other side's view shows of that hero,
/// projected once for them all, while the hero's own side sees each illusion as it is.
#[test]
fn illusions_in_a_5v5_wear_their_seen_heros_sheet_and_their_side_sees_their_own() {
    use dotaoss_proto::{
        AbilitySlot, EffectId, HeroId, Order, Pick, SlotId, Target, Team, UnitView, Vec2,
    };

    let sheet = |unit: &UnitView| {
        (
            unit.level,
            unit.max_mana,
            unit.attributes,
            unit.abilities.clone(),
        )
    };
    let heroes = [
        HeroId::PHANTOM_LANCER,
        HeroId::NAGA_SIREN,
        HeroId::CRYSTAL_MAIDEN,
        HeroId::TERRORBLADE,
        HeroId::LINA,
        HeroId::CHAOS_KNIGHT,
        HeroId::AXE,
        HeroId::SNIPER,
        HeroId::PUDGE,
        HeroId::LION,
    ];
    let cfg = crate::game::MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id: 7,
        stream: 7,
        master_key: [3; 32],
        picks: heroes
            .iter()
            .enumerate()
            .map(|(slot, &hero)| Pick {
                slot: SlotId::new(slot as u8).expect("slot fits"),
                team: if slot % 2 == 0 {
                    Team::Radiant
                } else {
                    Team::Dire
                },
                hero,
            })
            .collect(),
        map: dotaoss_core::DOTA_ID,
        rules: dotaoss_core::rules_for(dotaoss_core::DOTA_ID, dotaoss_proto::RulePreset::SoloMid),
        mode: dotaoss_proto::TickMode::Lockstep,
        ack_timeout_ticks: 30,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        catalogue: dotaoss_core::Catalogue::FULL,
    };
    let mut world = crate::game::World::for_match(&crate::KITS, &cfg, cfg.rng());
    for hero in world
        .seats
        .iter()
        .filter_map(|seat| seat.unit)
        .collect::<Vec<_>>()
    {
        for slot in 0..4 {
            if let Some(ab) = world.abilities.get_mut(hero)
                && let Some(entry) = ab.slots.get_mut(slot)
            {
                entry.level = 1;
            }
        }
    }
    let mut state = 0x5eed_5555_0000_0001u64;
    let mut draw = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut crowded_ticks = 0;
    for _ in 0..2_400 {
        let mut commands = Vec::new();
        if world.tick.is_multiple_of(3) {
            let [radiant, dire] = world.map.fountains;
            let middle = Vec2::from_ints(
                (radiant.x.to_int() + dire.x.to_int()) / 2,
                (radiant.y.to_int() + dire.y.to_int()) / 2,
            );
            for seat in 0..world.seats.len() {
                let slot = world.seats[seat].slot;
                let order = match draw() % 8 {
                    0 => Order::Cast {
                        slot: AbilitySlot::new((draw() % 4) as u8).expect("slot fits"),
                        target: Target::None,
                    },
                    1 => {
                        let dx = (draw() % 1601) as i32 - 800;
                        let dy = (draw() % 1601) as i32 - 800;
                        Order::Cast {
                            slot: AbilitySlot::new((draw() % 4) as u8).expect("slot fits"),
                            target: Target::Pos(Vec2::from_ints(
                                middle.x.to_int() + dx,
                                middle.y.to_int() + dy,
                            )),
                        }
                    }
                    _ => {
                        let dx = (draw() % 1601) as i32 - 800;
                        let dy = (draw() % 1601) as i32 - 800;
                        Order::Attack {
                            target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(
                                middle.x.to_int() + dx,
                                middle.y.to_int() + dy,
                            )),
                        }
                    }
                };
                if world.validate_order(slot, None, &order).is_ok() {
                    commands.push(
                        crate::game::Command::unit(
                            slot,
                            None,
                            order,
                            dotaoss_proto::QueueMode::Now,
                            0,
                        )
                        .into(),
                    );
                }
            }
        }
        world.advance_trusted(&commands);
        let views = [Team::Radiant, Team::Dire].map(|team| world.view(team));
        let shown = |view: &dotaoss_proto::WorldView, entity| {
            view.unit(crate::game::wire_id(entity)).cloned()
        };
        let mut worn = Vec::new();
        for (body, illusion) in world.illusion.iter() {
            let Some(&side) = world.team.get(illusion.of) else {
                continue;
            };
            if world.shows_as(body) != illusion.of {
                continue;
            }
            let [own, other] = match side {
                Team::Radiant => [&views[0], &views[1]],
                _ => [&views[1], &views[0]],
            };
            let own_body = shown(own, body).expect("its side sees its own");
            assert!(
                own_body.effects.iter().any(|e| e.id == EffectId::ILLUSION),
                "its own side knows the illusion for one"
            );
            if let (Some(hero), Some(body_seen)) = (shown(other, illusion.of), shown(other, body)) {
                assert_eq!(sheet(&body_seen), sheet(&hero), "tick {}", world.tick);
                assert!(body_seen.effects.iter().all(|e| e.id != EffectId::ILLUSION));
                worn.push(illusion.of);
            }
        }
        worn.sort_unstable();
        crowded_ticks += usize::from(worn.windows(2).any(|pair| pair[0] == pair[1]));
    }
    assert!(
        crowded_ticks > 100,
        "two illusions of one hero wore its sheet on {crowded_ticks} ticks"
    );
}
