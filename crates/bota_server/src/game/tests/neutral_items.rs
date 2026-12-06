//! End-to-end tests for Dota 7.42 neutral items (Step 1: server mechanic, off by default).

use bota_client_core::{
    AckPolicy, ClientSession, MatchStatic, SessionOptions, order_legality::Verdict,
};
use bota_core::{CampKind, NEUTRAL_CRAFTING, item_by_key, item_def, map_of};
use bota_proto::{
    Cheat, DamageKind, EventKind, Fixed, HeroId, ItemId, ItemSlot, MapId, Order, OutgoingOrder,
    Pick, RejectReason, ReplayRecord, ServerMsg, SlotId, Target, Team, Vec2,
};

use super::local::mid_config;
use super::support::{config, run};
use crate::game::{
    Command, Entity, Event, MatchConfig, OrderDelay, World, perspective::visible_events, wire_id,
};
use crate::local::LocalMatch;

pub(super) const RADIANT: SlotId = SlotId(0);
pub(super) const DIRE: SlotId = SlotId(1);

fn neutral_config(map: MapId, picks: Vec<Pick>, stream: u64) -> MatchConfig {
    MatchConfig {
        map,
        rules: bota_core::default_rules(map_of(map)),
        picks,
        stream,
        cheats: true,
        neutral_items: true,
        ..config()
    }
}

fn solo_mid_neutral_config(picks: Vec<Pick>, stream: u64) -> MatchConfig {
    MatchConfig {
        map: bota_core::DOTA_ID,
        rules: bota_core::solo_mid_rules(map_of(bota_core::DOTA_ID)),
        picks,
        stream,
        cheats: true,
        neutral_items: true,
        ..config()
    }
}

pub(super) fn duel_world(enabled: bool, stream: u64) -> World {
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.neutral_items = enabled;
    cfg.stream = stream;
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    world
}

fn cmd(slot: SlotId, order: Order) -> Command {
    Command {
        slot,
        unit: None,
        order,
        queue: false,
        seq: 0,
    }
}

pub(super) fn give(world: &mut World, slot: SlotId, order: Order) -> Vec<Event> {
    assert_eq!(world.validate_order(slot, None, &order), Ok(()));
    world.advance_trusted(&[cmd(slot, order)])
}

pub(super) fn hero_of(world: &World, slot: SlotId) -> Entity {
    world.seat(slot).and_then(|s| s.unit).expect("hero unit")
}

pub(super) fn cheat(world: &mut World, slot: SlotId, cheat: Cheat) -> Vec<Event> {
    give(world, slot, Order::Cheat { cheat })
}

pub(super) fn start_game(world: &mut World) {
    cheat(world, RADIANT, Cheat::StartGame);
}

pub(super) fn set_time(world: &mut World, seconds: u32) {
    cheat(world, RADIANT, Cheat::SetGameTime { seconds });
}

pub(super) fn grant_madstone(world: &mut World, slot: SlotId, amount: u16) {
    cheat(world, slot, Cheat::Madstone { amount });
}

#[test]
fn knob_off_by_default_blocks_crafting_and_emits_no_neutral_events() {
    let cfg = mid_config();
    assert!(!cfg.neutral_items, "knob must be OFF by default");
    let mut world = duel_world(false, 1);
    start_game(&mut world);
    let events = world.advance_trusted(&[]);
    let all = visible_events(&events, None);
    assert!(
        !all.iter()
            .any(|e| matches!(e, EventKind::NeutralCrafting(_))),
        "knob-OFF match must emit no neutral crafting events"
    );
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            }
        ),
        Err(RejectReason::NeutralItemsDisabled)
    );
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::Cheat {
                cheat: Cheat::Madstone { amount: 6 },
            }
        ),
        Err(RejectReason::NeutralItemsDisabled)
    );
}

fn madstone_camps(heroes: &[(Team, HeroId)], seed: u64) -> World {
    let picks = heroes
        .iter()
        .enumerate()
        .map(|(slot, &(team, hero))| Pick {
            slot: SlotId(slot as u8),
            team,
            hero,
        })
        .collect();
    let cfg = neutral_config(MapId(0), picks, seed);
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    start_game(&mut world);
    give(
        &mut world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::SpawnNeutrals,
        },
    );
    world
}

fn occupied_camps(world: &World, kind: CampKind) -> impl Iterator<Item = Vec<Entity>> + '_ {
    world
        .map
        .camps
        .iter()
        .enumerate()
        .filter_map(move |(index, camp)| {
            if camp.kind != kind {
                return None;
            }
            let creeps: Vec<_> = world
                .entities
                .iter()
                .filter(|&unit| {
                    world.alive(unit)
                        && world
                            .camp_home
                            .get(unit)
                            .is_some_and(|home| home.camp == Some(index as u8))
                })
                .collect();
            (creeps.len() >= 2).then_some(creeps)
        })
}

fn defeat_camp(world: &mut World, killer: Entity, creeps: &[Entity]) {
    if let Some(pos) = creeps.first().and_then(|&c| world.pos(c))
        && let Some(tf) = world.transform.get_mut(killer)
    {
        tf.pos = pos;
    }
    for &creep in creeps {
        world.bury(vec![(creep, Some(killer))], &mut Vec::new());
    }
}

#[test]
fn camp_clear_awards_primary_and_secondary_madstone_respects_cap_and_survives_death() {
    let mut world = madstone_camps(
        &[
            (Team::Radiant, HeroId::PUDGE),
            (Team::Radiant, HeroId::SHADOW_FIEND),
            (Team::Dire, HeroId::SHADOW_FIEND),
        ],
        11,
    );
    let killer = hero_of(&world, RADIANT);
    let amounts = |world: &World| [0, 1].map(|i| world.neutral_crafting.seats[i].madstone);

    let regular = occupied_camps(&world, CampKind::Small).next().unwrap();
    let (&last, rest) = regular.split_last().unwrap();
    for &creep in rest {
        defeat_camp(&mut world, killer, &[creep]);
        assert_eq!(amounts(&world), [0, 0]);
    }
    defeat_camp(&mut world, killer, &[last]);
    assert_eq!(amounts(&world), [2, 1]);

    let ancient = occupied_camps(&world, CampKind::Ancient).next().unwrap();
    defeat_camp(&mut world, killer, &ancient);
    assert_eq!(amounts(&world), [6, 4]);

    let regular = occupied_camps(&world, CampKind::Small).next().unwrap();
    defeat_camp(&mut world, killer, &regular);
    assert_eq!(amounts(&world), [6, 6]);

    give(
        &mut world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::Suicide,
        },
    );
    assert!(world.seats[0].dead());
    assert_eq!(amounts(&world), [6, 6]);
    give(
        &mut world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::Respawn,
        },
    );
    assert!(!world.seats[0].dead());
    assert_eq!(amounts(&world), [6, 6]);
}

#[test]
fn madstone_cap_overflow_redistributes_primary_and_secondary_across_uncapped_allies() {
    let mut world = madstone_camps(
        &[
            (Team::Radiant, HeroId::PUDGE),
            (Team::Radiant, HeroId::SHADOW_FIEND),
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::SHADOW_FIEND),
        ],
        29,
    );
    let killer = hero_of(&world, RADIANT);
    let amounts = |world: &World| [0, 1, 2].map(|i| world.neutral_crafting.seats[i].madstone);

    world.neutral_crafting.seats[0].madstone = 5;
    let regular = occupied_camps(&world, CampKind::Small).next().unwrap();
    defeat_camp(&mut world, killer, &regular);
    assert_eq!(amounts(&world), [6, 1, 1]);

    let regular = occupied_camps(&world, CampKind::Small).next().unwrap();
    defeat_camp(&mut world, killer, &regular);
    let [killer_stones, ally_a, ally_b] = amounts(&world);
    assert_eq!(killer_stones, 6);
    assert_eq!(ally_a + ally_b, 5);

    for (seat, amount) in world.neutral_crafting.seats.iter_mut().zip([4, 1, 1]) {
        seat.madstone = amount;
    }
    let ancient = occupied_camps(&world, CampKind::Ancient).next().unwrap();
    defeat_camp(&mut world, killer, &ancient);
    let [killer_stones, ally_a, ally_b] = amounts(&world);
    assert_eq!(killer_stones, 6);
    assert_eq!(ally_a + ally_b, 7);
    assert!(ally_a > 1 && ally_b > 1);
}

#[test]
fn tier_timing_unlocks_and_recraft_cost_escalation_match_742() {
    // Full Dota map (MapId(0)) has no 20-minute duel cap so we can verify all 4 tiers through 50:00+.
    let cfg = neutral_config(
        MapId(0),
        vec![
            Pick {
                slot: RADIANT,
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: DIRE,
                team: Team::Dire,
                hero: HeroId::SHADOW_FIEND,
            },
        ],
        42,
    );
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    // Pregame (before horn): Tier 1 is still locked.
    assert!(world.clock() < world.schedule().horn);
    grant_madstone(&mut world, RADIANT, 6);
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            }
        ),
        Err(RejectReason::NeutralTierLocked)
    );

    // Horn (0:00): Tier 1 unlocks (cost 6).
    start_game(&mut world);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    assert_eq!(world.neutral_crafting.seats[0].crafted_tier, 1);
    assert_eq!(world.neutral_crafting.seats[0].madstone, 0);

    // 14:59 (899s): Tier 2 is still locked even with 10 Madstone.
    set_time(&mut world, 899);
    grant_madstone(&mut world, RADIANT, 10);
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            }
        ),
        Err(RejectReason::NeutralTierLocked)
    );

    // 15:00 (900s): Tier 2 unlocks (cost 10). (20-min 1v1 reaches Tiers 1 & 2 only.)
    set_time(&mut world, 900);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    assert_eq!(world.neutral_crafting.seats[0].crafted_tier, 2);

    // 20:00 (1200s): Tier 3 is still locked (unlocks at 30:00 = 1800s).
    set_time(&mut world, 1200);
    grant_madstone(&mut world, RADIANT, 10);
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            }
        ),
        Err(RejectReason::NeutralTierLocked)
    );

    // 30:00 (1800s): Tier 3 unlocks (cost 10).
    set_time(&mut world, 1800);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    assert_eq!(world.neutral_crafting.seats[0].crafted_tier, 3);

    // 50:00 (3000s): Tier 4 unlocks (cost 14).
    set_time(&mut world, 3000);
    grant_madstone(&mut world, RADIANT, 13);
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            }
        ),
        Err(RejectReason::NotEnoughMadstone)
    );
    grant_madstone(&mut world, RADIANT, 1);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    assert_eq!(world.neutral_crafting.seats[0].crafted_tier, 4);
    assert_eq!(world.neutral_crafting.seats[0].recrafts, 0);

    // Tier 4 recraft #1 costs 14 + 6 = 20.
    grant_madstone(&mut world, RADIANT, 19);
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            }
        ),
        Err(RejectReason::NotEnoughMadstone)
    );
    grant_madstone(&mut world, RADIANT, 1);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    assert_eq!(world.neutral_crafting.seats[0].recrafts, 1);
    assert_eq!(world.neutral_crafting.seats[0].madstone, 0);

    // Tier 4 recraft #2 costs 14 + 12 = 26.
    grant_madstone(&mut world, RADIANT, 25);
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            }
        ),
        Err(RejectReason::NotEnoughMadstone)
    );
    grant_madstone(&mut world, RADIANT, 1);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    assert_eq!(world.neutral_crafting.seats[0].recrafts, 2);
}

#[test]
fn deterministic_per_seed_and_per_player_offers_respect_primary_attribute() {
    let picks = vec![
        Pick {
            slot: RADIANT,
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        },
        Pick {
            slot: DIRE,
            team: Team::Dire,
            hero: HeroId::SHADOW_FIEND,
        },
    ];
    let run_offer = |stream: u64| {
        let cfg = solo_mid_neutral_config(picks.clone(), stream);
        let mut world = World::for_match(&cfg, cfg.rng());
        world.settle();
        start_game(&mut world);
        (
            world.neutral_crafting.seats[0]
                .offer
                .expect("radiant offer"),
            world.neutral_crafting.seats[1].offer.expect("dire offer"),
        )
    };
    let (a0, a1) = run_offer(100);
    let (b0, b1) = run_offer(100);
    assert_eq!(a0, b0, "same seed reproduces Radiant offer");
    assert_eq!(a1, b1, "same seed reproduces Dire offer");

    // Different seeds produce different offers across at least one of the draws.
    let (c0, c1) = run_offer(101);
    assert!(a0 != c0 || a1 != c1, "different seed changes offers");

    // Same hero on both seats in one match gets independent per-player offers.
    let mirror = vec![
        Pick {
            slot: RADIANT,
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        },
        Pick {
            slot: DIRE,
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let mut found_diff = false;
    for s in 1..10 {
        let cfg = solo_mid_neutral_config(mirror.clone(), s);
        let mut world = World::for_match(&cfg, cfg.rng());
        world.settle();
        start_game(&mut world);
        if world.neutral_crafting.seats[0].offer != world.neutral_crafting.seats[1].offer {
            found_diff = true;
            break;
        }
    }
    assert!(found_diff, "players draw independent per-seat offers");

    // Primary-attribute filtering: Pudge (Strength) gets no Agility-only `alert`; Shadow Fiend
    // (Agility) gets no Strength-only `tough`.
    let alert_id = item_by_key("item_enhancement_alert").expect("alert");
    let tough_id = item_by_key("item_enhancement_tough").expect("tough");
    assert!(
        !a0.enchantments().iter().any(|e| e.item == alert_id),
        "Strength hero must not be offered Agility-only Alert"
    );
    assert!(
        !a1.enchantments().iter().any(|e| e.item == tough_id),
        "Agility hero must not be offered Strength-only Tough"
    );
}

#[test]
fn craft_equips_neutral_slot_applies_and_replaces_stats_and_enforces_slot_restrictions() {
    // Use Pudge (Strength) so Tier 1 always offers all 4 of {quickened, vital, brawny, tough}.
    let cfg = neutral_config(
        MapId(0),
        vec![
            Pick {
                slot: RADIANT,
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            },
            Pick {
                slot: DIRE,
                team: Team::Dire,
                hero: HeroId::SHADOW_FIEND,
            },
        ],
        7,
    );
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    start_game(&mut world);

    // Fill all 6 inventory slots (Boots of Speed + 5 Iron Branches) to verify neutral crafting
    // uses the dedicated neutral slot and does not require a free inventory slot.
    cheat(
        &mut world,
        RADIANT,
        Cheat::Item {
            item: ItemId::BOOTS,
        },
    );
    for _ in 0..5 {
        cheat(
            &mut world,
            RADIANT,
            Cheat::Item {
                item: ItemId::IRON_BRANCH,
            },
        );
    }
    let hero = hero_of(&world, RADIANT);
    let inv_before = world.inventory.get(hero).expect("bag").slots.clone();
    let stats_before = *world.stats.get(hero).expect("stats");

    // Find Quickened (+14 flat move speed at L1, stacks on top of Boots of Speed!) in Tier 1 offer.
    let offer_t1 = world.neutral_crafting.seats[0].offer.expect("t1 offer");
    let quickened_id = item_by_key("item_enhancement_quickened").expect("quickened");
    let brawny_id = item_by_key("item_enhancement_brawny").expect("brawny");
    let q_idx = offer_t1
        .enchantments()
        .iter()
        .position(|e| e.item == quickened_id)
        .expect("Pudge Tier 1 offers all 4 Strength+Global enchantments including Quickened")
        as u8;
    let chosen_t1_artifact = offer_t1.artifacts()[0];

    grant_madstone(&mut world, RADIANT, 6);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: q_idx,
        },
    );

    // All 6 inventory slots unchanged; neutral slot holds chosen Tier 1 artifact + Quickened L1.
    let bag = world.inventory.get(hero).expect("bag");
    assert_eq!(bag.slots, inv_before);
    let slot_t1 = bag.neutral.expect("neutral slot populated");
    assert_eq!(slot_t1.artifact.id, chosen_t1_artifact);
    assert_eq!(slot_t1.enchantment.id, quickened_id);
    assert_eq!(slot_t1.enchantment.level, 1);
    assert_eq!(slot_t1.tier, 1);

    // Quickened L1 adds +14 flat movement speed ON TOP of Boots of Speed.
    let stats_t1 = *world.stats.get(hero).expect("stats");
    assert_eq!(
        stats_t1.move_speed.to_int() - stats_before.move_speed.to_int(),
        14,
        "Quickened L1 flat move speed stacks with Boots"
    );

    // Neutral slot enforces non-droppable, non-sellable, non-backpackable, non-disassemblable,
    // non-lockable rules.
    for forbidden in [
        Order::Sell {
            slot: ItemSlot::NEUTRAL,
        },
        Order::Put {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
        Order::Swap {
            from: ItemSlot::NEUTRAL,
            to: ItemSlot(0),
        },
        Order::Swap {
            from: ItemSlot(6),
            to: ItemSlot::NEUTRAL,
        },
        Order::Disassemble {
            slot: ItemSlot::NEUTRAL,
        },
        Order::SetCombineLock {
            slot: ItemSlot::NEUTRAL,
            locked: true,
        },
    ] {
        assert_eq!(
            world.validate_order(RADIANT, None, &forbidden),
            Err(RejectReason::ItemRestricted),
            "neutral slot must reject {forbidden:?}"
        );
    }

    // Advance to Tier 2 (15:00): offer includes the Tier 1 artifact as keep-current option (5th).
    set_time(&mut world, 900);
    let offer_t2 = world.neutral_crafting.seats[0].offer.expect("t2 offer");
    assert_eq!(
        offer_t2.artifacts().len(),
        usize::from(NEUTRAL_CRAFTING.tiers[1].artifact_options)
    );
    assert!(
        offer_t2.artifacts().contains(&chosen_t1_artifact),
        "Tier 2 offer includes keep-current-artifact option"
    );

    // Pick Brawny L2 (+170 HP, +4 HP regen) to replace Quickened L1.
    let b_idx = offer_t2
        .enchantments()
        .iter()
        .position(|e| e.item == brawny_id)
        .expect("Pudge Tier 2 offers Brawny L2") as u8;
    let b_level = offer_t2.enchantments()[usize::from(b_idx)].level;
    assert_eq!(b_level, 2);
    grant_madstone(&mut world, RADIANT, 10);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: b_idx,
        },
    );

    // Quickened's +14 move speed is REMOVED; Brawny L2's +170 max HP is APPLIED!
    let stats_t2 = *world.stats.get(hero).expect("stats");
    assert_eq!(
        stats_t2.move_speed, stats_before.move_speed,
        "replacing Quickened removes its +14 move speed"
    );
    assert_eq!(
        stats_t2.max_hp.to_int() - stats_before.max_hp.to_int(),
        170,
        "Brawny L2 adds +170 max HP"
    );
    let _ = item_def(brawny_id).expect("brawny def");
}

#[test]
fn untrusted_craft_and_cheat_bounds_return_exact_reject_reasons() {
    let mut world = duel_world(true, 99);
    start_game(&mut world);
    grant_madstone(&mut world, RADIANT, 6);

    // Boundary and out-of-bounds artifact & enchantment indices (including u8::MAX).
    // Tier 1 offers one artifact from each of its pools.
    let t1_arts = NEUTRAL_CRAFTING.tiers[0].artifact_pools.len() as u8;
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: t1_arts - 1,
                enchantment: 0,
            }
        ),
        Ok(())
    );
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: t1_arts,
                enchantment: 0,
            }
        ),
        Err(RejectReason::InvalidNeutralChoice)
    );
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: 0,
                enchantment: 4,
            }
        ),
        Err(RejectReason::InvalidNeutralChoice)
    );
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::CraftNeutral {
                artifact: u8::MAX,
                enchantment: u8::MAX,
            }
        ),
        Err(RejectReason::InvalidNeutralChoice)
    );

    // Cheat bounds.
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::Cheat {
                cheat: Cheat::Madstone { amount: 0 },
            }
        ),
        Err(RejectReason::BadCheat)
    );
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::Cheat {
                cheat: Cheat::Madstone { amount: 1001 },
            }
        ),
        Err(RejectReason::BadCheat)
    );
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::Cheat {
                cheat: Cheat::SetGameTime { seconds: 7201 },
            }
        ),
        Err(RejectReason::BadCheat)
    );
    set_time(&mut world, 900);
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::Cheat {
                cheat: Cheat::SetGameTime { seconds: 600 },
            }
        ),
        Err(RejectReason::BadCheat),
        "SetGameTime cannot move the clock backwards"
    );
    run(&mut world, 1);
}

#[test]
fn wire_hides_opponent_madstone_client_session_derives_legality_and_replay_reproduces_slot() {
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.neutral_items = true;
    let (mut local, opening) =
        LocalMatch::new_recorded(&cfg, &[OrderDelay::NONE, OrderDelay::NONE]).expect("match");
    let info = match &opening[0][0] {
        ServerMsg::MatchStart { info } => info.clone(),
        other => panic!("expected MatchStart, got {other:?}"),
    };
    assert!(info.neutral_items);
    let statics = MatchStatic::new(&info).expect("statics");
    let mut radiant = ClientSession::seat(
        statics.clone(),
        RADIANT,
        None,
        SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        },
    )
    .expect("radiant session");
    let mut dire = ClientSession::seat(
        statics.clone(),
        DIRE,
        None,
        SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        },
    )
    .expect("dire session");

    let send = |seq: u32, tick: u32, order: Order| OutgoingOrder {
        seq,
        unit: None,
        order,
        seen: tick,
        queue: false,
    };
    let ingest_all = |session: &mut ClientSession, msgs: &[ServerMsg]| {
        for msg in msgs {
            session.ingest(msg.clone(), &mut ()).expect("ingest");
        }
    };
    ingest_all(&mut radiant, &opening[0][1..]);
    ingest_all(&mut dire, &opening[1][1..]);

    // Start game and give Radiant 6 Madstone.
    let tick = local.tick();
    let streams = local
        .step(&[
            &[
                send(
                    1,
                    tick,
                    Order::Cheat {
                        cheat: Cheat::StartGame,
                    },
                ),
                send(
                    2,
                    tick,
                    Order::Cheat {
                        cheat: Cheat::Madstone { amount: 6 },
                    },
                ),
            ],
            &[],
        ])
        .expect("step 1");
    ingest_all(&mut radiant, &streams[0]);
    ingest_all(&mut dire, &streams[1]);

    // Radiant knows its own Madstone and offer; Dire knows NOTHING about Radiant's Madstone/offer.
    assert_eq!(radiant.my_madstone(), Some(6));
    let (tier, arts, enchs) = radiant.my_neutral_offer().expect("radiant offer");
    assert_eq!(tier, 1);
    assert_eq!(arts.len(), NEUTRAL_CRAFTING.tiers[0].artifact_pools.len());
    assert_eq!(enchs.len(), 4);
    assert_eq!(radiant.can_craft_neutral(0, 0), Verdict::Legal);
    assert_eq!(
        radiant.can_craft_neutral(99, 0),
        Verdict::Illegal(RejectReason::InvalidNeutralChoice)
    );
    assert_eq!(
        dire.neutral_crafting(RADIANT),
        None,
        "opponent must never see Radiant's Madstone or offer"
    );
    assert_eq!(dire.my_madstone(), Some(0));
    assert_eq!(
        dire.can_craft_neutral(0, 0),
        Verdict::Illegal(RejectReason::NotEnoughMadstone)
    );

    let expected_art = arts[0];
    let expected_ench = enchs[0];

    // Radiant crafts Tier 1 (index 0, 0) while at its own base (fogged from Dire).
    let streams = local
        .step(&[
            &[send(
                3,
                local.tick(),
                Order::CraftNeutral {
                    artifact: 0,
                    enchantment: 0,
                },
            )],
            &[],
        ])
        .expect("step 2");
    ingest_all(&mut radiant, &streams[0]);
    ingest_all(&mut dire, &streams[1]);

    assert_eq!(radiant.my_madstone(), Some(0));
    let equipped = radiant.my_neutral_slot().expect("radiant equipped slot");
    assert_eq!(equipped.artifact, expected_art);
    assert_eq!(equipped.enchantment, Some(expected_ench));
    // Radiant is hidden in fog at Radiant fountain: Dire must not see Radiant's equipped slot yet.
    assert_eq!(dire.neutral_slot(RADIANT), None);

    // Teleport Radiant right next to Dire so Dire sees Radiant's hero -> Dire sees equipped slot!
    let dire_pos = local
        .world()
        .pos(local.hero_of(1).expect("dire hero"))
        .expect("pos");
    let streams = local
        .step(&[
            &[send(
                4,
                local.tick(),
                Order::Cheat {
                    cheat: Cheat::Teleport {
                        at: dire_pos + Vec2::from_ints(150, 0),
                    },
                },
            )],
            &[],
        ])
        .expect("step 3");
    ingest_all(&mut radiant, &streams[0]);
    ingest_all(&mut dire, &streams[1]);
    let mut disclosed = equipped;
    bota_core::redact_neutral_runtime(&mut disclosed);
    assert_eq!(dire.neutral_slot(RADIANT), Some(disclosed));
    // Still never sees Radiant's Madstone/offer even when hero is visible!
    assert_eq!(dire.neutral_crafting(RADIANT), None);

    // Replaying the recorded ReplayRecords into a spectator ClientSession reproduces both the
    // CraftNeutral order record and the equipped neutral slot.
    let records = local.take_records();
    assert!(records.iter().any(|rec| matches!(
        rec,
        ReplayRecord::Orders { orders, .. }
            if orders.iter().any(|o| matches!(o.order, Order::CraftNeutral { artifact: 0, enchantment: 0 }))
    )));
    let mut replay = ClientSession::spectator(
        statics,
        SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        },
    );
    for rec in records {
        if let ReplayRecord::Msg(msg) = rec
            && !matches!(msg, ServerMsg::MatchStart { .. })
        {
            replay.ingest(msg, &mut ()).expect("replay ingest");
        }
    }
    assert_eq!(replay.neutral_slot(RADIANT), Some(equipped));
    assert!(replay.neutral_crafting(RADIANT).is_some());
    assert!(replay.neutral_crafting(DIRE).is_some());
}

/// What one seat's wire says about neutral items: every crafting state it is told, and how many
/// neutral artifacts its snapshots show on units.
struct NeutralTold {
    crafting: Vec<bota_proto::NeutralCraftingView>,
    equipped: usize,
}

impl NeutralTold {
    fn of(wire: &[ServerMsg]) -> Self {
        let mut told = NeutralTold {
            crafting: Vec::new(),
            equipped: 0,
        };
        for msg in wire {
            match msg {
                ServerMsg::Events { events, .. } => {
                    told.crafting
                        .extend(events.iter().filter_map(|event| match event {
                            EventKind::NeutralCrafting(view) => Some((**view).clone()),
                            _ => None,
                        }));
                }
                ServerMsg::Snapshot { view } => {
                    told.equipped += view
                        .units
                        .iter()
                        .filter(|unit| unit.neutral.is_some())
                        .count();
                }
                _ => {}
            }
        }
        told
    }

    /// Whether any crafting state told so far names an option of an offer.
    fn names_an_option(&self) -> bool {
        self.crafting
            .iter()
            .any(|view| !view.artifacts.is_empty() || !view.enchantments.is_empty())
    }
}

/// A recorded two-seat match with neutral items, and what each seat's wire carried so far.
struct NeutralWire {
    local: LocalMatch,
    told: [Vec<ServerMsg>; 2],
    seq: u32,
}

impl NeutralWire {
    fn new() -> Self {
        let mut cfg = mid_config();
        cfg.cheats = true;
        cfg.neutral_items = true;
        let (local, opening) =
            LocalMatch::new_recorded(&cfg, &[OrderDelay::NONE, OrderDelay::NONE]).expect("match");
        let told = [opening[0].clone(), opening[1].clone()];
        NeutralWire {
            local,
            told,
            seq: 0,
        }
    }

    /// One tick, the Radiant seat sending `orders`.
    fn step(&mut self, orders: &[Order]) {
        let tick = self.local.tick();
        let sent: Vec<_> = orders
            .iter()
            .map(|order| {
                self.seq += 1;
                OutgoingOrder {
                    seq: self.seq,
                    unit: None,
                    order: *order,
                    seen: tick,
                    queue: false,
                }
            })
            .collect();
        let streams = self.local.step(&[&sent, &[]]).expect("a tick");
        for (seat, stream) in streams.into_iter().enumerate() {
            self.told[seat].extend(stream);
        }
    }

    fn cheat(&mut self, cheat: Cheat) {
        self.step(&[Order::Cheat { cheat }]);
    }

    fn told(&self, seat: usize) -> NeutralTold {
        NeutralTold::of(&self.told[seat])
    }

    /// A client session of a seat that has been told everything its wire carried so far.
    fn client(&self, seat: usize) -> ClientSession {
        let ServerMsg::MatchStart { info } = &self.told[seat][0] else {
            panic!("a wire starts with the match");
        };
        let mut session = ClientSession::seat(
            MatchStatic::new(info).expect("statics"),
            SlotId(seat as u8),
            None,
            SessionOptions {
                ack: AckPolicy::Never,
                ..SessionOptions::default()
            },
        )
        .expect("session");
        for msg in &self.told[seat][1..] {
            session.ingest(msg.clone(), &mut ()).expect("ingest");
        }
        session
    }
}

#[test]
fn a_side_is_told_no_neutral_option_in_pregame_and_the_opponent_none_of_its_state_ever() {
    let mut wire = NeutralWire::new();
    assert!(wire.local.world().clock() < wire.local.world().schedule().horn);
    wire.step(&[]);
    wire.step(&[]);

    for (seat, own) in [(0, RADIANT), (1, DIRE)] {
        let told = wire.told(seat);
        assert!(
            !told.crafting.is_empty(),
            "seat {seat} is told its own Madstone state"
        );
        for view in &told.crafting {
            assert_eq!(view.slot, own, "seat {seat} is told nobody else's state");
            assert_eq!(view.offer_tier, Some(1));
            assert_eq!(view.craft_cost, Some(6));
            assert_eq!(view.madstone, 0);
        }
        assert!(
            !told.names_an_option(),
            "seat {seat} is told no option before it can craft"
        );
        assert_eq!(
            told.equipped, 0,
            "seat {seat} sees no neutral item on any unit"
        );
    }
}

#[test]
fn the_tier_one_options_are_told_once_the_horn_has_sounded_and_the_cost_is_in_hand_not_before() {
    let mut wire = NeutralWire::new();
    wire.cheat(Cheat::Madstone { amount: 6 });
    assert!(
        !wire.told(0).names_an_option(),
        "six Madstone in pregame: the tier is still locked"
    );
    wire.cheat(Cheat::StartGame);
    wire.step(&[]);
    let own = wire.told(0);
    let last = own.crafting.last().expect("told its state");
    assert_eq!(last.offer_tier, Some(1));
    assert_eq!(
        last.artifacts.len(),
        NEUTRAL_CRAFTING.tiers[0].artifact_pools.len()
    );
    assert_eq!(last.enchantments.len(), 4);
    assert!(
        !wire.told(1).names_an_option(),
        "the opponent is told nothing of the other side's options"
    );
}

#[test]
fn the_tier_one_options_wait_for_the_madstone_even_after_the_horn() {
    let mut wire = NeutralWire::new();
    wire.cheat(Cheat::StartGame);
    wire.step(&[]);
    assert!(
        !wire.told(0).names_an_option(),
        "no Madstone: nothing to craft yet"
    );
    wire.cheat(Cheat::Madstone { amount: 5 });
    assert!(!wire.told(0).names_an_option(), "five of six Madstone");
    wire.cheat(Cheat::Madstone { amount: 1 });
    assert!(
        wire.told(0).names_an_option(),
        "the sixth Madstone opens the offer"
    );
}

#[test]
fn a_later_tier_is_not_told_before_it_unlocks_though_the_cost_is_in_hand_and_then_is() {
    let mut wire = NeutralWire::new();
    wire.cheat(Cheat::StartGame);
    wire.cheat(Cheat::Madstone { amount: 6 });
    wire.step(&[Order::CraftNeutral {
        artifact: 0,
        enchantment: 0,
    }]);
    wire.cheat(Cheat::SetGameTime { seconds: 899 });
    wire.cheat(Cheat::Madstone { amount: 20 });
    let early = wire.told(0);
    let tier_two = early.crafting.last().expect("told its state");
    assert_eq!((tier_two.crafted_tier, tier_two.offer_tier), (1, Some(2)));
    assert!(
        tier_two.artifacts.is_empty() && tier_two.enchantments.is_empty(),
        "at 14:59 the tier-two options are not told: {tier_two:?}"
    );
    wire.cheat(Cheat::SetGameTime { seconds: 900 });
    wire.step(&[]);
    let opened = wire.told(0);
    let tier_two = opened.crafting.last().expect("told its state");
    assert_eq!(tier_two.offer_tier, Some(2));
    assert!(!tier_two.artifacts.is_empty() && !tier_two.enchantments.is_empty());
}

#[test]
fn a_client_can_show_a_later_tier_only_from_the_moment_it_can_craft_it() {
    let mut wire = NeutralWire::new();
    wire.cheat(Cheat::StartGame);
    wire.cheat(Cheat::Madstone { amount: 6 });
    wire.step(&[Order::CraftNeutral {
        artifact: 0,
        enchantment: 0,
    }]);
    wire.cheat(Cheat::SetGameTime { seconds: 899 });
    wire.cheat(Cheat::Madstone { amount: 20 });
    let early = wire.client(0);
    let tier_two = early.my_neutral_crafting().expect("told its state");
    assert_eq!((tier_two.crafted_tier, tier_two.offer_tier), (1, Some(2)));
    assert_eq!(
        early.my_neutral_offer(),
        None,
        "nothing of tier two to show at 14:59"
    );
    assert_eq!(
        early.can_craft_neutral(0, 0),
        Verdict::Illegal(RejectReason::NeutralTierLocked)
    );

    wire.cheat(Cheat::SetGameTime { seconds: 900 });
    wire.step(&[]);
    let opened = wire.client(0);
    let (tier, artifacts, enchantments) = opened.my_neutral_offer().expect("tier two at 15:00");
    assert_eq!(tier, 2);
    assert_eq!(
        artifacts.len(),
        NEUTRAL_CRAFTING.tiers[1].artifact_pools.len() + 1,
        "one option per pool, and the tier-one artifact in hand"
    );
    assert!(!enchantments.is_empty());
    assert_eq!(opened.can_craft_neutral(0, 0), Verdict::Legal);
}

#[test]
fn a_spectator_joining_early_is_told_no_option_and_a_late_one_the_options_of_a_craftable_offer() {
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.neutral_items = true;
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    let options = |world: &World, viewing| -> usize {
        world
            .neutral_crafting_catchup_events(viewing)
            .iter()
            .map(|event| match event {
                EventKind::NeutralCrafting(view) => view.artifacts.len() + view.enchantments.len(),
                _ => 0,
            })
            .sum()
    };
    assert_eq!(
        options(&world, None),
        0,
        "pregame, a spectator of the whole map"
    );
    assert_eq!(
        options(&world, Some(Team::Radiant)),
        0,
        "pregame, a spectator of one side"
    );
    start_game(&mut world);
    grant_madstone(&mut world, RADIANT, 6);
    assert_eq!(
        options(&world, Some(Team::Radiant)),
        NEUTRAL_CRAFTING.tiers[0].artifact_pools.len() + 4,
        "the side that can craft"
    );
    assert_eq!(
        options(&world, Some(Team::Dire)),
        0,
        "the side that cannot, and the fog of the other"
    );
}

#[test]
fn revenants_brooch_in_neutral_slot_procs_phantom_crit() {
    // Pick a seed where Tier 3 offers Revenant's Brooch (#121), craft it into the neutral slot,
    // and verify Phantom Crit (magical critical strike) actually procs on hero attacks.
    let (mut world, brooch_idx) = (1u64..100)
        .find_map(|stream| {
            let mut cfg = neutral_config(
                MapId(0),
                vec![
                    Pick {
                        slot: RADIANT,
                        team: Team::Radiant,
                        hero: HeroId::SHADOW_FIEND,
                    },
                    Pick {
                        slot: DIRE,
                        team: Team::Dire,
                        hero: HeroId::PUDGE,
                    },
                ],
                stream,
            );
            cfg.immortal_heroes = true;
            let mut world = World::for_match(&cfg, cfg.rng());
            world.settle();
            start_game(&mut world);
            grant_madstone(&mut world, RADIANT, 6);
            give(
                &mut world,
                RADIANT,
                Order::CraftNeutral {
                    artifact: 0,
                    enchantment: 0,
                },
            );
            set_time(&mut world, 900);
            grant_madstone(&mut world, RADIANT, 10);
            give(
                &mut world,
                RADIANT,
                Order::CraftNeutral {
                    artifact: 0,
                    enchantment: 0,
                },
            );
            set_time(&mut world, 1800);
            grant_madstone(&mut world, RADIANT, 10);
            let offer = world.neutral_crafting.seats[0].offer?;
            let idx = offer
                .artifacts()
                .iter()
                .position(|&id| id == ItemId::REVENANTS_BROOCH)?;
            Some((world, idx as u8))
        })
        .expect("a seed offering Revenant's Brooch at Tier 3");

    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: brooch_idx,
            enchantment: 0,
        },
    );
    let radiant = hero_of(&world, RADIANT);
    let dire = hero_of(&world, DIRE);
    assert_eq!(
        world
            .inventory
            .get(radiant)
            .and_then(|bag| bag.neutral)
            .map(|n| n.artifact.id),
        Some(ItemId::REVENANTS_BROOCH)
    );

    // Move Radiant next to Dire and attack continuously so 15% PRD Phantom Crit must proc.
    let dire_pos = world.pos(dire).expect("dire pos");
    cheat(
        &mut world,
        RADIANT,
        Cheat::Teleport {
            at: dire_pos + Vec2::from_ints(200, 0),
        },
    );
    give(
        &mut world,
        RADIANT,
        Order::Attack {
            target: Target::Unit(crate::game::wire_id(dire)),
        },
    );

    let dire_wire = crate::game::wire_id(dire);
    let mut magic_crits = 0u32;
    for _ in 0..900 {
        let events = world.advance_trusted(&[]);
        for ev in visible_events(&events, None) {
            if matches!(
                ev,
                EventKind::Damaged {
                    target,
                    kind: DamageKind::Magical,
                    critical: true,
                    amount,
                    ..
                } if target == dire_wire && amount > 0
            ) {
                magic_crits += 1;
            }
        }
    }
    assert!(
        magic_crits > 0,
        "Revenant's Brooch in NEUTRAL_SLOT must proc Phantom Crit magical critical strikes"
    );
    // Neutral-slot item PRD rolls must NOT touch the separate damage-block PRD slot.
    let block_slot_opened = world
        .prd
        .get(radiant)
        .is_some_and(|bank| bank.block.is_some());
    assert!(
        !block_slot_opened,
        "NEUTRAL_SLOT strike PRD place must not collide with BLOCK_PLACE"
    );

    // Cooldown-gated item strikes in the neutral slot must resolve through the unified carried
    // slot lookup (strike_ready / start_wait) and tick down in tick_gear.
    if let Some(bag) = world.inventory.get_mut(radiant)
        && let Some(neutral) = bag.neutral.as_mut()
    {
        neutral.artifact =
            crate::game::ItemStack::granted(ItemId::SKULL_BASHER, RADIANT, world.tick, 0);
    }
    world.settle();
    let mut saw_cooldown = false;
    let mut saw_cooled_down = false;
    for _ in 0..900 {
        world.advance_trusted(&[]);
        let cd = world
            .inventory
            .get(radiant)
            .and_then(|bag| bag.neutral)
            .map_or(0, |n| n.artifact.cooldown);
        if cd > 0 {
            saw_cooldown = true;
        } else if saw_cooldown {
            saw_cooled_down = true;
            break;
        }
    }
    assert!(
        saw_cooldown && saw_cooled_down,
        "neutral-slot cooldown strike must proc, enter cooldown via start_wait, and tick down in tick_gear"
    );
}

#[test]
fn aoe_same_tick_camp_clear_awards_once_per_camp_and_handles_two_camps_in_one_tick() {
    let cfg = neutral_config(
        MapId(0),
        vec![
            Pick {
                slot: RADIANT,
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            },
            Pick {
                slot: SlotId(2),
                team: Team::Dire,
                hero: HeroId::PUDGE,
            },
        ],
        21,
    );
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    start_game(&mut world);
    cheat(&mut world, RADIANT, Cheat::SpawnNeutrals);
    cheat(&mut world, RADIANT, Cheat::LearnAbility { slot: 0 });

    // Find a non-ancient camp with at least 2 living creeps so an AoE hit kills them together.
    let (camp_a, creeps_a) = (0..world.map.camps.len())
        .filter(|&i| world.map.camps[i].kind != CampKind::Ancient)
        .find_map(|idx| {
            let creeps: Vec<Entity> = world
                .entities
                .iter()
                .filter(|&e| {
                    world.alive(e)
                        && world
                            .camp_home
                            .get(e)
                            .is_some_and(|h| h.camp == Some(idx as u8))
                })
                .collect();
            (creeps.len() >= 2).then_some((idx as u8, creeps))
        })
        .expect("a multi-creep non-ancient camp");

    // Place Shadow Fiend 200 units west of the camp facing east so Shadowraze Near lands right on
    // `camp_pos` (radius 250 covers every creep in the camp), drop the camp's creeps to 10 HP,
    // and resolve a real Shadowraze AoE killing all of them in a single tick.
    let sf = hero_of(&world, RADIANT);
    let camp_pos = world.map.camps[usize::from(camp_a)].pos;
    let cast_from = camp_pos - Vec2::from_ints(200, 0);
    if let Some(tf) = world.transform.get_mut(sf) {
        tf.pos = cast_from;
        tf.facing = bota_proto::Angle { brads: 0 };
    }
    for &c in &creeps_a {
        if let Some(h) = world.health.get_mut(c) {
            h.hp = Fixed::from_int(10);
        }
    }
    assert!(world.cast_raze(sf, 0, 0), "Shadowraze Near casts");
    world.step();

    let survivors: Vec<_> = creeps_a
        .iter()
        .copied()
        .filter(|&c| world.entities.contains(c))
        .map(|c| (c, world.pos(c), world.health.get(c).map(|h| h.hp.to_int())))
        .collect();
    assert!(
        survivors.is_empty(),
        "all creeps of camp_a killed by raze; survivors={survivors:?}, sf_pos={:?}, camp_pos={camp_pos:?}",
        world.pos(sf)
    );
    assert_eq!(
        world.neutral_crafting.seats[0].madstone, 2,
        "clearing a multi-creep camp in one AoE tick must award primary Madstone once (2), not once per creep"
    );
    assert_eq!(
        world.neutral_crafting.seats[1].madstone, 1,
        "clearing a multi-creep camp in one AoE tick must award secondary Madstone once (1), not once per creep"
    );

    // Now unlock Tier 2 (higher cap) and clear TWO distinct non-ancient camps in a single tick.
    set_time(&mut world, 900);
    let two_camps: Vec<(u8, Vec<Entity>)> = (0..world.map.camps.len())
        .filter(|&i| i as u8 != camp_a && world.map.camps[i].kind != CampKind::Ancient)
        .filter_map(|idx| {
            let creeps: Vec<Entity> = world
                .entities
                .iter()
                .filter(|&e| {
                    world.alive(e)
                        && world
                            .camp_home
                            .get(e)
                            .is_some_and(|h| h.camp == Some(idx as u8))
                })
                .collect();
            (creeps.len() >= 2).then_some((idx as u8, creeps))
        })
        .take(2)
        .collect();
    assert_eq!(two_camps.len(), 2, "two more multi-creep non-ancient camps");
    let before_primary = world.neutral_crafting.seats[0].madstone;
    let before_secondary = world.neutral_crafting.seats[1].madstone;
    let mut fallen = Vec::new();
    let ally = hero_of(&world, SlotId(1));
    for (hero, (camp_idx, creeps)) in [sf, ally].into_iter().zip(&two_camps) {
        if let Some(tf) = world.transform.get_mut(hero) {
            tf.pos = world.map.camps[usize::from(*camp_idx)].pos;
        }
        for &c in creeps {
            if let Some(h) = world.health.get_mut(c) {
                h.hp = Fixed::ZERO;
            }
            fallen.push((c, Some(sf)));
        }
    }
    let mut events = Vec::new();
    world.bury(fallen, &mut events);
    assert_eq!(
        world.neutral_crafting.seats[0].madstone - before_primary,
        4,
        "clearing two distinct non-ancient camps in one tick must award 2 + 2 = 4 primary Madstone"
    );
    assert_eq!(
        world.neutral_crafting.seats[1].madstone - before_secondary,
        2,
        "clearing two distinct non-ancient camps in one tick must award 1 + 1 = 2 secondary Madstone"
    );
}

#[test]
fn negative_hp_regen_from_nimble_floors_at_one_hp_and_never_kills() {
    // Isolated world with no fountain aura, tower aura, creeps, or enemies so only Nimble L2's
    // negative health regeneration acts on the hero.
    let mut world = World::new();
    let sf = world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(5000, 5000),
        RADIANT,
        HeroId::SHADOW_FIEND,
    );
    let nimble = item_by_key("item_enhancement_nimble").expect("nimble");
    let vest = item_by_key("item_chipped_vest").expect("chipped vest");
    let mut ench = crate::game::ItemStack::granted(nimble, RADIANT, world.tick, 0);
    ench.level = 2; // -3 HP/s, exceeding Level 1 Shadow Fiend's ~2.15 HP/s base+STR regen.
    if let Some(bag) = world.inventory.get_mut(sf) {
        bag.neutral = Some(crate::game::NeutralSlot {
            artifact: crate::game::ItemStack::granted(vest, RADIANT, world.tick, 0),
            enchantment: ench,
            tier: 3,
        });
    }
    world.settle();
    let regen = world.stats.get(sf).expect("stats").hp_regen;
    assert_eq!(
        regen,
        Fixed::ZERO,
        "Nimble L2 cannot reduce HP regen below 0 (Dota 7.42a), got {regen:?}"
    );
    world.health.get_mut(sf).expect("health").hp = Fixed::from_int(2);
    run(&mut world, 150);
    let hp_after = world.health.get(sf).expect("health").hp;
    assert!(
        world.alive(sf),
        "clamped zero regen must never kill the hero (hp={hp_after:?}, regen={regen:?})"
    );
    assert_eq!(
        hp_after,
        Fixed::from_int(2),
        "clamped zero regen must leave hero HP unchanged at 2 HP"
    );
}

#[test]
fn craft_neutral_rejects_unowned_unit_validates_at_delay_door_and_works_while_dead() {
    // 1. Knob-OFF match refuses CraftNeutral immediately at the DelayLine door.
    let mut off_cfg = mid_config();
    off_cfg.cheats = true;
    off_cfg.neutral_items = false;
    let mut off_world = World::for_match(&off_cfg, off_cfg.rng());
    off_world.settle();
    start_game(&mut off_world);
    let mut off_line =
        crate::game::DelayLine::new(&off_cfg, &[OrderDelay { base: 5, jitter: 0 }; 2])
            .expect("delay line");
    assert_eq!(
        off_line.give(
            &off_world,
            cmd(
                RADIANT,
                Order::CraftNeutral {
                    artifact: 0,
                    enchantment: 0,
                }
            ),
            None,
        ),
        Err(RejectReason::NeutralItemsDisabled),
        "disabled CraftNeutral must be refused at the DelayLine door"
    );

    // 2. Knob-ON match rejects unowned named units in validate_order AND rejects invalid /
    // unaffordable crafts at the DelayLine door.
    let mut on_cfg = mid_config();
    on_cfg.cheats = true;
    on_cfg.neutral_items = true;
    let mut world = World::for_match(&on_cfg, on_cfg.rng());
    world.settle();
    start_game(&mut world);
    let mut line = crate::game::DelayLine::new(&on_cfg, &[OrderDelay { base: 5, jitter: 0 }; 2])
        .expect("delay line");
    assert_eq!(
        line.give(
            &world,
            cmd(
                RADIANT,
                Order::CraftNeutral {
                    artifact: 0,
                    enchantment: 0,
                }
            ),
            None,
        ),
        Err(RejectReason::NotEnoughMadstone),
        "unaffordable CraftNeutral must be refused at the DelayLine door"
    );

    grant_madstone(&mut world, RADIANT, 6);
    let dire_wire = crate::game::wire_id(hero_of(&world, DIRE));
    assert_eq!(
        world.validate_order(
            RADIANT,
            Some(dire_wire),
            &Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            }
        ),
        Err(RejectReason::NotYourUnit),
        "validate_order must reject CraftNeutral naming another seat's unit"
    );

    // 3. Crafting while the hero is dead succeeds (matching Dota 7.38+ and Order::Buy).
    cheat(&mut world, RADIANT, Cheat::Suicide);
    assert!(world.seats[0].dead());
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    assert!(
        world
            .inventory
            .get(hero_of(&world, RADIANT))
            .and_then(|bag| bag.neutral)
            .is_some(),
        "crafting while dead must equip the neutral slot"
    );
}

#[test]
fn every_new_neutral_item_and_level_propagates_its_carried_stats_to_the_hero() {
    let dummy_art = item_by_key("item_chipped_vest").expect("chipped vest");
    // Check all 66 newly imported neutral items (ItemId 164..=229) across every carried level on
    // both a ranged hero (Shadow Fiend) and a melee hero (Pudge), at both day and night.
    for raw_id in 164u16..=229 {
        let id = ItemId(raw_id);
        let def = item_def(id).unwrap_or_else(|| panic!("ItemId({raw_id}) must exist"));
        assert!(
            bota_core::is_neutral_item(id),
            "{} ({raw_id}) must belong to NEUTRAL_CRAFTING",
            def.key
        );
        let levels = def.carried_levels.len().max(1) as u8;
        for (hero_id, ranged) in [(HeroId::SHADOW_FIEND, true), (HeroId::PUDGE, false)] {
            for level in 1..=levels {
                let carried = def.carried_at(ranged, level);
                let mut world = World::new();
                // Shift clock to night when verifying night_vision so Stats.vision reads night.
                if carried.night_vision != 0 {
                    let now = world.time_of_day();
                    if !now.night {
                        world.clock_shift.day =
                            world.clock_shift.day.saturating_add(now.ticks_left);
                    }
                    assert!(world.time_of_day().night);
                }
                let hero =
                    world.spawn_hero(Team::Radiant, Vec2::from_ints(5000, 5000), RADIANT, hero_id);
                world.settle();
                let base = *world.stats.get(hero).expect("base stats");

                let mut stack = crate::game::ItemStack::granted(id, RADIANT, world.tick, 0);
                stack.level = level;
                // Equip in neutral slot as enchantment (with stat-free Chipped Vest artifact) so
                // every artifact or enchantment's carried stats propagate through Inventory.neutral.
                let art_stack = crate::game::ItemStack::granted(dummy_art, RADIANT, world.tick, 0);
                world.inventory.get_mut(hero).expect("bag").neutral =
                    Some(crate::game::NeutralSlot {
                        artifact: art_stack,
                        enchantment: stack,
                        tier: 1,
                    });
                world.settle();
                let after = *world.stats.get(hero).expect("after stats");
                let tag = format!("{} (id={raw_id}) L{level} ranged={ranged}", def.key);

                let mut expected_attr = base.attributes + carried.attributes;
                if carried.primary_stat != 0 {
                    match base.primary {
                        Some(bota_proto::Attribute::Strength) => {
                            expected_attr.strength += Fixed::from_int(carried.primary_stat);
                        }
                        Some(bota_proto::Attribute::Agility) => {
                            expected_attr.agility += Fixed::from_int(carried.primary_stat);
                        }
                        Some(bota_proto::Attribute::Intelligence) => {
                            expected_attr.intelligence += Fixed::from_int(carried.primary_stat);
                        }
                        None => {}
                    }
                }
                if carried.intelligence_pct != 0 {
                    expected_attr.intelligence = expected_attr.intelligence
                        * Fixed::from_ratio(100 + carried.intelligence_pct, 100);
                }
                let worth = AttributeWorth::between(base.attributes, expected_attr, base.primary);
                let (attr_hp_delta, attr_mana_delta) = (worth.health, worth.mana);
                let (attr_armor_delta, attr_as_delta) = (worth.armor, worth.attack_speed);
                let attr_dmg_delta = worth.damage;

                let mut expected_hp = base.max_hp + Fixed::from_int(carried.hp + attr_hp_delta);
                if carried.hp_pct != 0 {
                    expected_hp += expected_hp * Fixed::from_ratio(carried.hp_pct, 100);
                }
                assert_eq!(after.max_hp, expected_hp, "{tag}: max_hp");

                let mut expected_mana =
                    base.max_mana + Fixed::from_int(carried.mana + attr_mana_delta);
                if carried.mana_pct != 0 {
                    expected_mana += expected_mana * Fixed::from_ratio(carried.mana_pct, 100);
                }
                assert_eq!(after.max_mana, expected_mana, "{tag}: max_mana");

                if carried.hp_regen != Fixed::ZERO || carried.max_hp_regen_bp != 0 {
                    // `max_hp_regen_bp` basis points of the maximum health a second, a thirtieth
                    // of it a tick.
                    let share = Fixed {
                        raw: (i64::from(after.max_hp.raw) * i64::from(carried.max_hp_regen_bp)
                            / (10_000 * 30)) as i32,
                    };
                    let expected_regen =
                        (base.hp_regen + carried.hp_regen + share).max(Fixed::ZERO);
                    assert!(
                        (after.hp_regen.raw - expected_regen.raw).abs() <= 2,
                        "{tag}: hp_regen actual={:?} expected={expected_regen:?}",
                        after.hp_regen
                    );
                }
                if carried.mana_regen != Fixed::ZERO {
                    assert_eq!(
                        after.mana_regen - base.mana_regen,
                        carried.mana_regen,
                        "{tag}: mana_regen"
                    );
                }
                let main_dmg = base.damage + attr_dmg_delta;
                let expected_damage =
                    main_dmg + main_dmg * carried.base_damage_pct / 100 + carried.damage;
                assert_eq!(after.damage, expected_damage, "{tag}: damage");
                assert_eq!(
                    after.armor - base.armor,
                    carried.armor + attr_armor_delta,
                    "{tag}: armor"
                );
                let pre_pct_as =
                    base.attack_speed + Fixed::from_int(carried.attack_speed) + attr_as_delta;
                let expected_as = if carried.attack_speed_pct != 0 {
                    Fixed {
                        raw: (i64::from(pre_pct_as.raw) * i64::from(100 + carried.attack_speed_pct)
                            / 100) as i32,
                    }
                    .max(Fixed::from_int(bota_core::rules::MIN_ATTACK_SPEED))
                } else {
                    pre_pct_as
                };
                assert_eq!(after.attack_speed, expected_as, "{tag}: attack_speed");
                if carried.move_speed != 0
                    || carried.flat_move_speed != 0
                    || carried.move_speed_pct != 0
                {
                    let base_ms = base.move_speed
                        + Fixed::from_int(carried.move_speed + carried.flat_move_speed);
                    let expected_ms = Fixed {
                        raw: (i64::from(base_ms.raw) * i64::from(100 + carried.move_speed_pct)
                            / 100) as i32,
                    };
                    assert_eq!(
                        after.move_speed.to_int(),
                        expected_ms.to_int(),
                        "{tag}: move_speed"
                    );
                }
                if carried.night_vision != 0 {
                    assert_eq!(
                        after.vision - base.vision,
                        Fixed::from_int(carried.night_vision),
                        "{tag}: night_vision"
                    );
                }
                assert_eq!(
                    after.cast_range_bonus - base.cast_range_bonus,
                    carried.cast_range_bonus,
                    "{tag}: cast_range_bonus"
                );
                let expected_range = if ranged {
                    carried.ranged_range
                } else {
                    carried.melee_range
                };
                assert_eq!(
                    after.attack_range - base.attack_range,
                    Fixed::from_int(expected_range),
                    "{tag}: attack_range"
                );
                assert_eq!(after.evasion, carried.evasion, "{tag}: evasion");
                if carried.magic_resist_bp != 0 {
                    assert!(
                        after.magic_resist_bp > base.magic_resist_bp,
                        "{tag}: magic_resist_bp"
                    );
                }
                assert_eq!(
                    after.status_resist_bp, carried.status_resist_bp,
                    "{tag}: status_resist_bp"
                );
                if carried.cooldown_cut_bp != 0 {
                    assert_eq!(
                        after.cooldown_rate_bp,
                        bota_core::rules::NOMINAL_BP - carried.cooldown_cut_bp,
                        "{tag}: cooldown_rate_bp"
                    );
                }
                if carried.mana_cost_cut_bp != 0 {
                    assert_eq!(
                        after.mana_cost_rate_bp,
                        bota_core::rules::NOMINAL_BP - carried.mana_cost_cut_bp,
                        "{tag}: mana_cost_rate_bp"
                    );
                }
                assert_eq!(
                    after.spell_amp_pct, carried.spell_amp_pct,
                    "{tag}: spell_amp_pct"
                );
                assert_eq!(
                    after.cast_speed_pct, carried.cast_speed_pct,
                    "{tag}: cast_speed_pct"
                );
                assert_eq!(
                    after.cast_time_reduction_pct, carried.cast_time_reduction_pct,
                    "{tag}: cast_time_reduction_pct"
                );
                assert_eq!(
                    after.lifesteal_pct, carried.lifesteal_pct,
                    "{tag}: lifesteal_pct"
                );
                assert_eq!(
                    after.spell_lifesteal_pct, carried.spell_lifesteal_pct,
                    "{tag}: spell_lifesteal_pct"
                );
                assert_eq!(
                    after.restoration_bp - base.restoration_bp,
                    carried.restoration_amp_bp,
                    "{tag}: restoration_bp"
                );
            }
        }
    }

    // Fleetfooted (+115 boots-slot speed) does NOT stack with Boots of Speed (+45), while
    // Quickened (+14/+22/+30 flat_move_speed) DOES stack with Boots of Speed.
    let fleet = item_by_key("item_enhancement_fleetfooted").expect("fleetfooted");
    let quick = item_by_key("item_enhancement_quickened").expect("quickened");
    let mut world = World::new();
    let hero = world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(5000, 5000),
        RADIANT,
        HeroId::SHADOW_FIEND,
    );
    world.settle();
    let bare_ms = world.stats.get(hero).expect("stats").move_speed.to_int();
    let boots = crate::game::ItemStack::granted(ItemId::BOOTS, RADIANT, world.tick, 0);
    world.inventory.get_mut(hero).expect("bag").slots[0] = Some(boots);
    world.inventory.get_mut(hero).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: crate::game::ItemStack::granted(dummy_art, RADIANT, world.tick, 0),
        enchantment: crate::game::ItemStack::granted(fleet, RADIANT, world.tick, 0),
        tier: 4,
    });
    world.settle();
    assert_eq!(
        world.stats.get(hero).expect("stats").move_speed.to_int() - bare_ms,
        115,
        "Fleetfooted must use the boots speed slot and not stack with Boots of Speed (+45)"
    );
    let mut q3 = crate::game::ItemStack::granted(quick, RADIANT, world.tick, 0);
    q3.level = 3;
    world
        .inventory
        .get_mut(hero)
        .expect("bag")
        .neutral
        .as_mut()
        .expect("neutral")
        .enchantment = q3;
    world.settle();
    assert_eq!(
        world.stats.get(hero).expect("stats").move_speed.to_int() - bare_ms,
        45 + 30,
        "Quickened L3 flat_move_speed (+30) must stack with Boots of Speed (+45)"
    );
}

#[test]
fn post_65_minute_unlimited_madstone_cap_allows_camp_clear_earning_after_tier4() {
    let cfg = neutral_config(
        MapId(0),
        vec![
            Pick {
                slot: RADIANT,
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: DIRE,
                team: Team::Dire,
                hero: HeroId::SHADOW_FIEND,
            },
        ],
        77,
    );
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    start_game(&mut world);
    set_time(&mut world, 3000);
    // Craft Tiers 1..=4 so crafted_tier == 4 and madstone == 0.
    for cost in [6u16, 10, 10, 14] {
        grant_madstone(&mut world, RADIANT, cost);
        give(
            &mut world,
            RADIANT,
            Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            },
        );
    }
    assert_eq!(world.neutral_crafting.seats[0].crafted_tier, 4);
    assert_eq!(world.neutral_crafting.seats[0].madstone, 0);

    cheat(&mut world, RADIANT, Cheat::SpawnNeutrals);
    let sf = hero_of(&world, RADIANT);
    let non_ancient_camps: Vec<Vec<Entity>> = (0..world.map.camps.len())
        .filter(|&i| world.map.camps[i].kind != CampKind::Ancient)
        .filter_map(|idx| {
            let creeps: Vec<Entity> = world
                .entities
                .iter()
                .filter(|&e| {
                    world.alive(e)
                        && world
                            .camp_home
                            .get(e)
                            .is_some_and(|h| h.camp == Some(idx as u8))
                })
                .collect();
            (!creeps.is_empty()).then_some(creeps)
        })
        .take(2)
        .collect();
    assert_eq!(non_ancient_camps.len(), 2);

    // At 64:59 (3899s, before unlimited_after_seconds = 3900s), camp clears are capped at 0.
    set_time(&mut world, 3899);
    let mut events = Vec::new();
    if let Some(pos) = non_ancient_camps[0].first().and_then(|&c| world.pos(c))
        && let Some(tf) = world.transform.get_mut(sf)
    {
        tf.pos = pos;
    }
    let fallen: Vec<_> = non_ancient_camps[0]
        .iter()
        .map(|&c| (c, Some(sf)))
        .collect();
    world.bury(fallen, &mut events);
    assert_eq!(
        world.neutral_crafting.seats[0].madstone, 0,
        "before 65:00 with Tier 4 crafted, camp clear earns 0 Madstone"
    );

    // At 65:00 (3900s = unlimited_after_seconds), cap lifts and camp clear earns primary Madstone.
    set_time(&mut world, 3900);
    if let Some(pos) = non_ancient_camps[1].first().and_then(|&c| world.pos(c))
        && let Some(tf) = world.transform.get_mut(sf)
    {
        tf.pos = pos;
    }
    let fallen: Vec<_> = non_ancient_camps[1]
        .iter()
        .map(|&c| (c, Some(sf)))
        .collect();
    world.bury(fallen, &mut events);
    assert_eq!(
        world.neutral_crafting.seats[0].madstone, 2,
        "at 65:00+ unlimited cap lifts and clearing a regular camp earns 2 Madstone"
    );
}

#[test]
fn neutral_crafting_emits_only_on_change() {
    let mut world = duel_world(true, 9);
    let initial = cheat(&mut world, RADIANT, Cheat::StartGame);
    assert!(
        visible_events(&initial, Some(Team::Radiant))
            .iter()
            .any(|event| matches!(event, EventKind::NeutralCrafting(view) if view.slot == RADIANT))
    );
    let idle = world.advance_trusted(&[]);
    assert!(
        !visible_events(&idle, None)
            .iter()
            .any(|event| matches!(event, EventKind::NeutralCrafting(_)))
    );
}

#[test]
fn neutral_slot_use_order_and_root_disables_follow_inventory_item_rules() {
    let mut world = duel_world(true, 17);
    start_game(&mut world);
    // Empty neutral slot -> EmptySlot refusal when enabled.
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            }
        ),
        Err(RejectReason::EmptySlot)
    );
    // Equip a ROOT_DISABLES active item directly into NEUTRAL_SLOT and prove ROOT_DISABLES
    // applies to ItemSlot::NEUTRAL on the real Order::Use validation path.
    let sf = hero_of(&world, RADIANT);
    let pos = world.pos(sf).expect("sf pos");
    let tick = world.tick;
    let blink = ItemId::BLINK_DAGGER;
    let ench = item_by_key("item_enhancement_quickened").expect("quickened");
    world.inventory.get_mut(sf).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: crate::game::ItemStack::granted(blink, RADIANT, tick, 0),
        enchantment: crate::game::ItemStack::granted(ench, RADIANT, tick, 0),
        tier: 1,
    });
    let neutral_blink = Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::Pos(pos + Vec2::from_ints(200, 0)),
    };
    assert_eq!(
        world.validate_order(RADIANT, None, &neutral_blink),
        Ok(()),
        "unrooted ROOT_DISABLES item in NEUTRAL_SLOT must be accepted"
    );
    cheat(
        &mut world,
        RADIANT,
        Cheat::Control {
            target: Target::None,
            control: bota_proto::ControlKind::Root,
            ticks: 60,
        },
    );
    assert_eq!(
        world.validate_order(RADIANT, None, &neutral_blink),
        Err(RejectReason::Disabled),
        "ROOT_DISABLES item in NEUTRAL_SLOT must be refused with Disabled while rooted"
    );
    // Non-ROOT_DISABLES active neutral (Kobold Cup) in NEUTRAL_SLOT remains usable while rooted.
    let cup = item_by_key("item_kobold_cup").expect("kobold cup");
    world.inventory.get_mut(sf).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: crate::game::ItemStack::granted(cup, RADIANT, tick, 0),
        enchantment: crate::game::ItemStack::granted(ench, RADIANT, tick, 0),
        tier: 1,
    });
    assert_eq!(
        world.validate_order(
            RADIANT,
            None,
            &Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            }
        ),
        Ok(()),
        "non-ROOT_DISABLES active neutral item must remain usable while rooted"
    );
}

#[test]
fn neutral_slot_use_refused_at_door_when_disabled_and_invalid_slot_bytes_rejected() {
    // 1. Knob OFF: Order::Use on ItemSlot::NEUTRAL must be refused with NeutralItemsDisabled
    // both at the DelayLine door (check_incoming_order) and in validate_order (check_use).
    let mut off_cfg = mid_config();
    off_cfg.cheats = true;
    off_cfg.neutral_items = false;
    let mut off_world = World::for_match(&off_cfg, off_cfg.rng());
    off_world.settle();
    start_game(&mut off_world);
    let mut off_line =
        crate::game::DelayLine::new(&off_cfg, &[OrderDelay { base: 5, jitter: 0 }; 2])
            .expect("delay line");
    let use_neutral = Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::None,
    };
    assert_eq!(
        off_line.give(&off_world, cmd(RADIANT, use_neutral), None),
        Err(RejectReason::NeutralItemsDisabled),
        "knob-OFF Order::Use on NEUTRAL must be refused at DelayLine door"
    );
    assert_eq!(
        off_world.validate_order(RADIANT, None, &use_neutral),
        Err(RejectReason::NeutralItemsDisabled),
        "knob-OFF Order::Use on NEUTRAL must return NeutralItemsDisabled, not EmptySlot"
    );

    // 2. Arbitrary invalid slot byte (17..=255) must be rejected before inventory lookup,
    // both at the DelayLine door and in validate_order, whether knob is OFF or ON.
    let bad_slot = Order::Use {
        slot: ItemSlot(200),
        target: Target::None,
    };
    assert_eq!(
        off_line.give(&off_world, cmd(RADIANT, bad_slot), None),
        Err(RejectReason::WrongTargetKind),
        "invalid slot byte 200 must be refused at DelayLine door"
    );
    assert_eq!(
        off_world.validate_order(RADIANT, None, &bad_slot),
        Err(RejectReason::WrongTargetKind),
        "invalid slot byte 200 must return WrongTargetKind, not EmptySlot"
    );

    let mut on_cfg = mid_config();
    on_cfg.cheats = true;
    on_cfg.neutral_items = true;
    let mut on_world = World::for_match(&on_cfg, on_cfg.rng());
    on_world.settle();
    start_game(&mut on_world);
    let mut on_line = crate::game::DelayLine::new(&on_cfg, &[OrderDelay { base: 5, jitter: 0 }; 2])
        .expect("delay line");
    assert_eq!(
        on_line.give(&on_world, cmd(RADIANT, bad_slot), None),
        Err(RejectReason::WrongTargetKind),
        "knob-ON invalid slot byte 200 must be refused at DelayLine door"
    );
    assert_eq!(
        on_world.validate_order(RADIANT, None, &bad_slot),
        Err(RejectReason::WrongTargetKind),
        "knob-ON invalid slot byte 200 must return WrongTargetKind, not EmptySlot"
    );
}

fn world_offering_tier1_artifact(key: &str) -> (World, u64, usize, ItemId) {
    let want = item_by_key(key).expect("registered artifact");
    for seed in 1..200_u64 {
        let mut world = duel_world(true, seed);
        start_game(&mut world);
        let offer = world.neutral_crafting.seats[0].offer.expect("tier 1 offer");
        if let Some(idx) = offer.artifacts().iter().position(|&id| id == want) {
            return (world, seed, idx, want);
        }
    }
    panic!("no seed offered {key}");
}

fn neutral_equipment(
    world: &World,
    viewer: Option<Team>,
    body: Entity,
) -> Option<bota_proto::NeutralEquipmentView> {
    let view = viewer.map_or_else(|| world.view_full(), |team| world.view(team));
    view.unit(crate::game::wire_id(body))?.neutral
}

#[test]
fn crafting_starts_new_neutral_artifact_off_cooldown() {
    let (mut world, _, cup_idx, _) = world_offering_tier1_artifact("item_kobold_cup");
    grant_madstone(&mut world, RADIANT, 30);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: cup_idx as u8,
            enchantment: 0,
        },
    );
    let hero = hero_of(&world, RADIANT);
    set_time(&mut world, 900);
    world.all_vision = true;
    give(
        &mut world,
        RADIANT,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    let cooldown = |world: &World| {
        world
            .inventory
            .get(hero)
            .unwrap()
            .neutral
            .unwrap()
            .artifact
            .cooldown
    };
    // item_kobold_cup AbilityCooldown 40: whole on the tick of the use.
    assert_eq!(cooldown(&world), 40 * 30);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    assert_eq!(cooldown(&world), 0);
    let item = world
        .inventory
        .get(hero)
        .unwrap()
        .neutral
        .unwrap()
        .artifact
        .id;
    let mana_cost = item_def(item).unwrap().mana_cost;
    let own = neutral_equipment(&world, Some(Team::Radiant), hero).unwrap();
    assert_eq!(own.mana_cost, Some(mana_cost));
    assert_eq!(own.cooldown_left, 0);
    let mut enemy = own;
    bota_core::redact_neutral_runtime(&mut enemy);
    assert_eq!(
        neutral_equipment(&world, Some(Team::Dire), hero),
        Some(enemy)
    );
}

#[test]
fn recrafting_replaces_broken_regalia_but_an_enchantment_swap_does_not() {
    let mut world = duel_world(true, 104);
    start_game(&mut world);
    set_time(&mut world, 3900);
    let hero = hero_of(&world, RADIANT);
    let regalia = item_by_key("item_divine_regalia").unwrap();
    let flicker = item_by_key("item_flicker").unwrap();
    let vital = item_by_key("item_enhancement_vital").unwrap();
    let evolved = item_by_key("item_enhancement_evolved").unwrap();
    equip(
        &mut world,
        hero,
        "item_divine_regalia",
        "item_enhancement_vital",
    );
    world.bury(vec![(hero, None)], &mut Vec::new());
    assert!(world.neutral_items_rt.broken_regalia.contains(&hero));
    world.neutral_crafting.seats[0].crafted_tier = 4;
    world.ensure_neutral_offers();
    let mut offer = world.neutral_crafting.seats[0].offer.unwrap();
    offer.artifacts[..2].copy_from_slice(&[regalia, flicker]);
    offer.artifact_count = 2;
    let enchantment = offer
        .enchantments()
        .iter()
        .position(|choice| choice.item != vital && choice.item != evolved)
        .unwrap() as u8;
    let craft = |world: &mut World, artifact| {
        let seat = &mut world.neutral_crafting.seats[0];
        seat.offer = Some(offer);
        seat.madstone = bota_core::neutral_craft_cost(seat.crafted_tier, seat.recrafts).unwrap();
        give(
            world,
            RADIANT,
            Order::CraftNeutral {
                artifact,
                enchantment,
            },
        );
    };
    craft(&mut world, 0);
    assert!(world.neutral_items_rt.broken_regalia.contains(&hero));
    assert_eq!(world.stats.get(hero).unwrap().physical_amp_bp, 10_000);
    craft(&mut world, 1);
    assert!(!world.neutral_items_rt.broken_regalia.contains(&hero));
    craft(&mut world, 0);
    // Regalia whole again: its own outgoing damage, which no potency-raising enchantment scales.
    // item_divine_regalia `outgoing_damage` 25.
    assert_eq!(world.stats.get(hero).unwrap().physical_amp_bp, 12_500);
}

#[test]
fn unassisted_lane_creep_camp_clear_awards_no_global_madstone() {
    let cfg = neutral_config(
        MapId(0),
        vec![Pick {
            slot: RADIANT,
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        }],
        11,
    );
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    start_game(&mut world);
    cheat(&mut world, RADIANT, Cheat::SpawnNeutrals);
    let camp = 0;
    let creeps: Vec<_> = world
        .entities
        .iter()
        .filter(|&unit| {
            world
                .camp_home
                .get(unit)
                .is_some_and(|home| home.camp == Some(camp))
        })
        .collect();
    assert!(!creeps.is_empty());
    let lane = world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        world.map.camps[0].pos,
    );
    world.bury(
        creeps
            .into_iter()
            .map(|creep| (creep, Some(lane)))
            .collect(),
        &mut Vec::new(),
    );
    assert_eq!(world.neutral_crafting.seats[0].madstone, 0);
}

#[test]
fn neutral_equipment_snapshot_follows_craft_use_and_sight() {
    let (mut world, _, cup_idx, cup) = world_offering_tier1_artifact("item_kobold_cup");
    let hero = hero_of(&world, RADIANT);
    let home = world.pos(hero).expect("radiant home");
    grant_madstone(&mut world, RADIANT, 6);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: cup_idx as u8,
            enchantment: 0,
        },
    );
    let own = neutral_equipment(&world, Some(Team::Radiant), hero).expect("crafted slot");
    assert_eq!(own.artifact, cup);
    // item_kobold_cup AbilityManaCost 40.
    assert_eq!(own.mana_cost, Some(40));
    assert_eq!(own.cooldown_left, 0);
    assert!(own.active);
    assert!(neutral_equipment(&world, Some(Team::Dire), hero).is_none());

    give(
        &mut world,
        RADIANT,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    let used = neutral_equipment(&world, None, hero).expect("used slot");
    assert_eq!(used.cooldown_left, 40 * 30);
    world.advance_trusted(&[]);
    assert_eq!(
        neutral_equipment(&world, None, hero).unwrap().cooldown_left,
        used.cooldown_left - 1
    );

    let near_dire = world.pos(hero_of(&world, DIRE)).unwrap() + Vec2::from_ints(150, 0);
    let mut enemy = own;
    bota_core::redact_neutral_runtime(&mut enemy);
    for at in [near_dire, home, near_dire] {
        cheat(&mut world, RADIANT, Cheat::Teleport { at });
        assert_eq!(
            neutral_equipment(&world, Some(Team::Dire), hero),
            (at == near_dire).then_some(enemy)
        );
    }
}

#[test]
fn client_core_neutral_slot_apis_follow_server_lifecycle() {
    let (_, seed, cup_idx, cup) = world_offering_tier1_artifact("item_kobold_cup");
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.neutral_items = true;
    cfg.stream = seed;
    let (mut local, boot) = LocalMatch::new(&cfg, &[OrderDelay::NONE; 2]).expect("local match");
    let info = boot[0]
        .iter()
        .find_map(|msg| match msg {
            ServerMsg::MatchStart { info } => Some(info.clone()),
            _ => None,
        })
        .expect("match start");
    let statics = MatchStatic::new(&info).expect("statics");
    let mut session = ClientSession::seat(
        statics,
        RADIANT,
        None,
        SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        },
    )
    .expect("session");
    for msg in &boot[0][1..] {
        session.ingest(msg.clone(), &mut ()).expect("boot msg");
    }

    let mut seq = 1_u32;
    let mut send = |local: &mut LocalMatch, session: &mut ClientSession, order: Order| {
        let out = OutgoingOrder {
            seq,
            unit: None,
            order,
            queue: false,
            seen: local.tick(),
        };
        seq += 1;
        let streams = local.step(&[&[out], &[]]).expect("step");
        for msg in &streams[0] {
            session.ingest(msg.clone(), &mut ()).expect("msg");
        }
    };

    send(
        &mut local,
        &mut session,
        Order::Cheat {
            cheat: Cheat::StartGame,
        },
    );
    assert_eq!(session.my_neutral_item_view(), None);
    assert_eq!(session.neutral_active(RADIANT), None);
    assert_eq!(
        session.can_use_neutral(Target::None),
        Verdict::Illegal(RejectReason::EmptySlot)
    );

    // Craft Kobold Cup.
    send(
        &mut local,
        &mut session,
        Order::Cheat {
            cheat: Cheat::Madstone { amount: 6 },
        },
    );
    send(
        &mut local,
        &mut session,
        Order::CraftNeutral {
            artifact: cup_idx as u8,
            enchantment: 0,
        },
    );
    let view = session
        .my_neutral_item_view()
        .expect("synthesized Kobold Cup ItemView");
    assert_eq!(view.id, cup);
    assert_eq!(view.cooldown_left, 0);
    assert_eq!(view.mana_cost, 40, "item_kobold_cup AbilityManaCost");
    assert_eq!(session.neutral_active(RADIANT), Some(true));
    assert_eq!(session.can_use_neutral(Target::None), Verdict::Legal);
    assert_eq!(
        session.can_use_neutral(Target::Pos(Vec2::from_ints(7500, 7500))),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );

    // Direct OrderContext::check_use_neutral agrees on enabled vs disabled.
    let snap = session.current().expect("snapshot");
    let player = snap
        .players
        .iter()
        .find(|p| p.slot == RADIANT)
        .expect("player");
    let ctx = bota_client_core::order_legality::OrderContext::new(
        snap,
        player,
        map_of(info.map),
        info.rules,
        bota_core::Catalogue::FULL,
        true,
    );
    assert_eq!(
        ctx.check_use_neutral(false, None, Target::None, false),
        Verdict::Illegal(RejectReason::NeutralItemsDisabled)
    );
    assert_eq!(
        ctx.check_use_neutral(true, None, Target::None, false),
        Verdict::Legal
    );

    // Use Kobold Cup -> cooldown_left > 0 -> can_use_neutral becomes Illegal(OnCooldown).
    send(
        &mut local,
        &mut session,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    let after_use = session.my_neutral_item_view().expect("after use view");
    assert_eq!(after_use.cooldown_left, 40 * 30, "AbilityCooldown 40");
    assert_eq!(
        session.can_use_neutral(Target::None),
        Verdict::Illegal(RejectReason::OnCooldown)
    );

    // Polliwog Charm via OrderContext::check_use_neutral: accepts self, rejects allied tower and
    // seen enemy with WrongTargetKind.
    let charm = item_by_key("item_polliwog_charm").expect("charm");
    let charm_def = item_def(charm).expect("charm def");
    let mut snap = session.current().expect("snapshot").clone();
    let own_id = snap.player(RADIANT).unwrap().unit.unwrap();
    snap.units
        .iter_mut()
        .find(|unit| unit.id == own_id)
        .unwrap()
        .neutral = Some(bota_proto::NeutralEquipmentView {
        artifact: charm,
        enchantment: None,
        cooldown_left: 0,
        mana_cost: Some(charm_def.mana_cost),
        active: true,
    });
    let player = snap
        .players
        .iter()
        .find(|p| p.slot == RADIANT)
        .expect("player");
    let own_id = player.unit.expect("own hero id");
    let allied_tower = snap
        .units
        .iter()
        .find(|u| u.kind == bota_proto::UnitKind::Tower && u.team == Team::Radiant)
        .expect("allied tower in view")
        .id;
    let ctx = bota_client_core::order_legality::OrderContext::new(
        &snap,
        player,
        map_of(info.map),
        info.rules,
        bota_core::Catalogue::FULL,
        true,
    );
    assert_eq!(
        ctx.check_use_neutral(true, None, Target::Unit(own_id), false),
        Verdict::Legal,
        "Polliwog Charm targeting self must be Legal"
    );
    assert_eq!(
        ctx.check_use_neutral(true, None, Target::Unit(allied_tower), false),
        Verdict::Illegal(RejectReason::WrongTargetKind),
        "Polliwog Charm targeting allied tower must be Illegal(WrongTargetKind) in client_core"
    );
}

#[test]
fn enemy_neutral_slot_state_hides_cooldown_and_fog_craft() {
    let (mut world, _, cup_idx, cup) = world_offering_tier1_artifact("item_kobold_cup");
    // item_kobold_cup AbilityManaCost.
    let nominal_cost = 40;
    grant_madstone(&mut world, RADIANT, 30);
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: cup_idx as u8,
            enchantment: 0,
        },
    );
    let hero = hero_of(&world, RADIANT);
    let rad_home = world.pos(hero).expect("radiant home");
    let dire_pos = world.pos(hero_of(&world, DIRE)).expect("dire pos");
    // Apply Arcane Rune so the hero's effective mana cost is reduced below nominal.
    world.put_modifier(
        hero,
        crate::game::Modifier::new(
            bota_core::ModifierKind::RuneArcane,
            Some(hero),
            None,
            Some(900),
        ),
    );
    world.settle();
    let effective_cost = world.item_mana_cost(hero, cup);
    assert!(
        nominal_cost == 0 || effective_cost < nominal_cost,
        "Arcane Rune reduces mana cost when nominal > 0"
    );

    // Move Radiant into Dire vision and use Kobold Cup.
    let _ = cheat(
        &mut world,
        RADIANT,
        Cheat::Teleport {
            at: dire_pos + Vec2::from_ints(150, 0),
        },
    );
    assert!(world.shows(Team::Dire, hero));
    give(
        &mut world,
        RADIANT,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    let own = neutral_equipment(&world, Some(Team::Radiant), hero).unwrap();
    assert!(own.cooldown_left > 0);
    assert_eq!(own.mana_cost, Some(effective_cost));
    assert_eq!(neutral_equipment(&world, None, hero), Some(own));
    let mut enemy = own;
    bota_core::redact_neutral_runtime(&mut enemy);
    assert_eq!(
        neutral_equipment(&world, Some(Team::Dire), hero),
        Some(enemy)
    );

    // Leave a visible illusion in Dire vision while moving the real hero into fog.
    let illusion =
        super::illusions::stand_in_illusion(&mut world, hero, dire_pos + Vec2::from_ints(150, 0));
    let _ = cheat(&mut world, RADIANT, Cheat::Teleport { at: rad_home });
    set_time(&mut world, 900);
    let _ = world.advance_trusted(&[]);
    assert!(!world.shows(Team::Dire, hero) && world.shows(Team::Dire, illusion));

    // Craft a new neutral item on the fogged hero -> Dire must receive nothing.
    give(
        &mut world,
        RADIANT,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    let new_artifact = neutral_equipment(&world, None, hero).unwrap().artifact;
    assert_ne!(new_artifact, cup);
    assert!(neutral_equipment(&world, Some(Team::Dire), hero).is_none());
    assert_eq!(
        neutral_equipment(&world, Some(Team::Dire), illusion),
        Some(enemy)
    );

    cheat(
        &mut world,
        RADIANT,
        Cheat::Teleport {
            at: dire_pos + Vec2::from_ints(180, 0),
        },
    );
    let real = neutral_equipment(&world, Some(Team::Dire), hero).unwrap();
    assert_eq!(real.artifact, new_artifact);
    assert_eq!(
        neutral_equipment(&world, Some(Team::Dire), illusion),
        Some(real)
    );
}

// ── Wave F4b: Neutral Enchantments (7/7) & Tier 1-4 Neutral Artifacts ───────

fn equip(world: &mut World, hero: Entity, art_key: &str, ench_key: &str) {
    let slot = world.owner.get(hero).copied().unwrap_or(RADIANT);
    equip_neutral_pair(world, hero, slot, art_key, ench_key, 1);
}

fn equip_neutral_pair(
    world: &mut World,
    hero: Entity,
    slot: SlotId,
    art_key: &str,
    ench_key: &str,
    ench_level: u8,
) {
    let art_id = item_by_key(art_key).unwrap_or_else(|| panic!("missing {art_key}"));
    let ench_id = item_by_key(ench_key).unwrap_or_else(|| panic!("missing {ench_key}"));
    let mut art = crate::game::ItemStack::granted(art_id, slot, world.tick, 0);
    art.level = 1;
    let mut ench = crate::game::ItemStack::granted(ench_id, slot, world.tick, 0);
    ench.level = ench_level;
    world.inventory.get_mut(hero).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: art,
        enchantment: ench,
        tier: 1,
    });
    world.settle();
}

#[test]
fn foraged_consumable_is_ready_during_the_harvest_cooldown() {
    let (mut world, hero, food) = (0..16)
        .find_map(|seed| {
            let mut world = duel_world(true, seed);
            start_game(&mut world);
            let hero = hero_of(&world, RADIANT);
            equip(
                &mut world,
                hero,
                "item_foragers_kit",
                "item_enhancement_vital",
            );
            world.set_order(hero, crate::game::UnitOrder::Stand);
            let tree = world.pos(hero).unwrap() + Vec2::from_ints(50, 0);
            world.trees.plant(tree, world.tick + 120);
            for _ in 0..30 {
                world.step();
                if world
                    .inventory
                    .get(hero)
                    .unwrap()
                    .neutral
                    .unwrap()
                    .artifact
                    .cooldown
                    > 0
                {
                    let mut reward = world.rng.for_unit_at_tick(
                        crate::game::Purpose::Forage,
                        wire_id(hero),
                        world.tick,
                    );
                    let food = match reward.below(4) {
                        0 => return None,
                        1 => ItemId::FORAGERS_HEALTH,
                        2 => ItemId::FORAGERS_STATS,
                        _ => ItemId::FORAGERS_MANA,
                    };
                    return Some((world, hero, food));
                }
            }
            panic!("standing by a tree should complete Forage");
        })
        .expect("a seeded forage produces a consumable");

    run(&mut world, 4);
    let bag = world.inventory.get(hero).expect("hero bag");
    let stack = bag.slots[0].expect("food in the first free inventory slot");
    // Each foraged food starts with one charge in build-6997 items.txt.
    assert_eq!((stack.id, stack.charges), (food, 1));
    let harvest_cooldown = world
        .inventory
        .get(hero)
        .unwrap()
        .neutral
        .unwrap()
        .artifact
        .cooldown;
    assert!(harvest_cooldown > 0);
    assert_eq!(
        neutral_equipment(&world, Some(Team::Radiant), hero)
            .unwrap()
            .cooldown_left,
        harvest_cooldown
    );
    let target = if food == ItemId::FORAGERS_HEALTH {
        Target::Unit(wire_id(hero))
    } else {
        Target::None
    };
    let events = give(
        &mut world,
        RADIANT,
        Order::Use {
            slot: ItemSlot(0),
            target,
        },
    );
    assert!(events.iter().any(|event| matches!(
        event.kind(),
        EventKind::ItemUsed { item, .. } if item == food
    )));
    assert!(world.inventory.get(hero).expect("hero bag").slots[0].is_none());
    let after = world
        .inventory
        .get(hero)
        .unwrap()
        .neutral
        .unwrap()
        .artifact
        .cooldown;
    assert!(after > 0 && after <= harvest_cooldown);
    assert_eq!(
        neutral_equipment(&world, Some(Team::Radiant), hero)
            .unwrap()
            .cooldown_left,
        after
    );
}

#[test]
fn f4b_all_seven_broken_enchantments_work_end_to_end() {
    // 1. Greedy: +80 GPM reliable gold over 60s (1800 ticks).
    let mut world = duel_world(true, 101);
    start_game(&mut world);
    let rad = hero_of(&world, RADIANT);
    let dire = hero_of(&world, DIRE);
    equip(
        &mut world,
        rad,
        "item_chipped_vest",
        "item_enhancement_greedy",
    );
    assert_eq!(world.stats.get(rad).unwrap().bonus_gpm, 80);
    let rad_before = world.seats[0].gold;
    let dire_before = world.seats[1].gold;
    for _ in 0..1800 {
        world.tick += 1;
        world.passive_gold();
    }
    let rad_gain = world.seats[0].gold - rad_before;
    let dire_gain = world.seats[1].gold - dire_before;
    assert_eq!(
        rad_gain - dire_gain,
        80,
        "Greedy must grant exact +80 GPM over 60s"
    );

    // 2. Evolved: +20 primary stat + 20% bonus_potency.
    equip(
        &mut world,
        rad,
        "item_chipped_vest",
        "item_enhancement_evolved",
    );
    let evolved_st = *world.stats.get(rad).unwrap();
    assert_eq!(evolved_st.bonus_potency_pct, 20);
    let base_agi = world.stats.get(dire).unwrap().attributes.agility;
    assert_eq!(
        evolved_st.attributes.agility - base_agi,
        Fixed::from_int(20)
    );

    // 3. Timeless: +10% spell amp & +15% debuff amp.
    equip(
        &mut world,
        rad,
        "item_chipped_vest",
        "item_enhancement_timeless",
    );
    let timeless_st = *world.stats.get(rad).unwrap();
    assert_eq!(timeless_st.spell_amp_pct, 10);
    assert_eq!(timeless_st.debuff_amp_pct, 15);

    // 4. Audacious: +100 AS, +80 attack magic damage, +10% incoming damage amp.
    equip(
        &mut world,
        rad,
        "item_chipped_vest",
        "item_enhancement_audacious",
    );
    let aud_st = *world.stats.get(rad).unwrap();
    assert_eq!(aud_st.attack_magic_damage, 80);
    assert_eq!(aud_st.damage_taken_bp, 11_000);

    // 5. Crude: BAT reduction 7%/12% & -9% intelligence.
    let base_bat = world.stats.get(dire).unwrap().attack_time;
    equip_neutral_pair(
        &mut world,
        rad,
        RADIANT,
        "item_chipped_vest",
        "item_enhancement_crude",
        2,
    );
    let crude_st = *world.stats.get(rad).unwrap();
    assert_eq!(crude_st.attack_time, base_bat * 88 / 100);
    // `intelligence_pct` -9 of the level-1 Shadow Fiend's 16: 14.56, to the rounding of 0.91 as
    // a Fixed (16 of its raw units).
    let crude_int = crude_st.attributes.intelligence;
    assert!(
        (crude_int - Fixed::from_ratio(1456, 100)).raw.abs() <= 16,
        "{crude_int:?}"
    );

    // 6. Manic: -18% BAT, +20% cast speed, -20% vision.
    let base_vision = world.stats.get(dire).unwrap().vision;
    equip(
        &mut world,
        rad,
        "item_chipped_vest",
        "item_enhancement_manic",
    );
    let manic_st = *world.stats.get(rad).unwrap();
    assert_eq!(manic_st.attack_time, base_bat * 82 / 100);
    assert_eq!(manic_st.cast_time_reduction_pct, 20);
    assert_eq!(manic_st.vision, base_vision * Fixed::from_ratio(80, 100));

    // 7. Tough L3: 40% knockback resistance.
    equip_neutral_pair(
        &mut world,
        rad,
        RADIANT,
        "item_chipped_vest",
        "item_enhancement_tough",
        3,
    );
    assert_eq!(
        world.stats.get(rad).unwrap().enemy_knockback_resist_bp,
        4000
    );
}

#[test]
fn f4b_tier1_and_tier2_neutral_artifacts_work() {
    let mut world = duel_world(true, 102);
    start_game(&mut world);
    let rad = hero_of(&world, RADIANT);
    let dire = hero_of(&world, DIRE);
    let start_pos = world.pos(rad).unwrap();

    // Pogo Stick: leaps forward ~350u.
    equip(&mut world, rad, "item_pogo_stick", "item_enhancement_vital");
    assert!(world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::None));
    run(&mut world, 15);
    assert_ne!(
        world.pos(rad).unwrap(),
        start_pos,
        "Pogo Stick must move hero"
    );

    // Stonefeather Satchel: toggle Feathers (+15 MS, forced moves 30% longer) <-> Stones
    // (+5 armor, +30% KB resist).
    equip(
        &mut world,
        rad,
        "item_stonefeather_satchel",
        "item_enhancement_vital",
    );
    let feathers_ms = world.stats.get(rad).unwrap().move_speed;
    let feathers_armor = world.stats.get(rad).unwrap().armor;
    assert_eq!(world.stats.get(rad).unwrap().all_knockback_resist_bp, -3000);
    assert!(world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::None));
    world.settle();
    // `feather_movespeed` 15 is the Feathers' alone.
    assert_eq!(
        world.stats.get(rad).unwrap().move_speed,
        feathers_ms - Fixed::from_int(15)
    );
    assert_eq!(
        world.stats.get(rad).unwrap().armor - feathers_armor,
        Fixed::from_int(5)
    );
    assert_eq!(world.stats.get(rad).unwrap().all_knockback_resist_bp, 3000);

    // Forager's Kit starts its cooldown only after standing beside a tree.
    equip(
        &mut world,
        rad,
        "item_foragers_kit",
        "item_enhancement_vital",
    );
    world.set_order(rad, crate::game::UnitOrder::Stand);
    let at = world.pos(rad).unwrap() + Vec2::from_ints(50, 0);
    world.trees.plant(at, world.tick + 120);
    assert!(!world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::None));
    let cooldown = |world: &World| {
        world
            .inventory
            .get(rad)
            .unwrap()
            .neutral
            .unwrap()
            .artifact
            .cooldown
    };
    run(&mut world, 12);
    assert_eq!(cooldown(&world), 0, "Forage has not finished");
    run(&mut world, 12);
    assert!(cooldown(&world) > 0, "Forage finished at a standing tree");

    // Seeds of Serenity: spawns healing zone and heals damaged hero.
    equip(
        &mut world,
        rad,
        "item_seeds_of_serenity",
        "item_enhancement_vital",
    );
    world.health.get_mut(rad).unwrap().hp = Fixed::from_int(100);
    let pos = world.pos(rad).unwrap();
    assert!(world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::Pos(pos)));
    assert_eq!(world.owned_effects.records.ground_zones.len(), 1);
    run(&mut world, 30);
    assert!(world.health.get(rad).unwrap().hp > Fixed::from_int(100));

    // Mana Draught: restores mana over time.
    equip(
        &mut world,
        rad,
        "item_mana_draught",
        "item_enhancement_vital",
    );
    world.mana.get_mut(rad).unwrap().mana = Fixed::ZERO;
    assert!(world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::None));
    run(&mut world, 60);
    assert!(world.mana.get(rad).unwrap().mana > Fixed::from_int(20));

    // Safety Bubble: soaks up to 125 damage.
    equip(
        &mut world,
        rad,
        "item_safety_bubble",
        "item_enhancement_vital",
    );
    run(&mut world, 2);
    let hp_before = world.health.get(rad).unwrap().hp;
    world.push_hit(Some(dire), rad, 100, DamageKind::Pure, None);
    run(&mut world, 1);
    assert!(
        world.health.get(rad).unwrap().hp >= hp_before,
        "Safety Bubble must soak 100 Pure damage completely"
    );
    assert_eq!(
        world
            .neutral_items_rt
            .safety_bubbles
            .iter()
            .find(|b| b.entity == rad)
            .unwrap()
            .left,
        Fixed::from_int(25),
        "Safety Bubble must have 25 barrier left after soaking 100 of 125"
    );

    // Metamorphic Mandible: +40% MR, +15% MS, -30% base armor.
    equip(
        &mut world,
        rad,
        "item_metamorphic_mandible",
        "item_enhancement_vital",
    );
    let mr_before = world.stats.get(rad).unwrap().magic_resist_bp;
    assert!(world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::None));
    world.settle();
    // `bonus_magic_resistance` 40 keeps out 40% of what the hero's own resistance lets through.
    assert_eq!(
        world.stats.get(rad).unwrap().magic_resist_bp,
        10_000 - (10_000 - mr_before) * 60 / 100
    );
    // Partisan's Brand amplifies spells on player-controlled targets only (7.B1): its cases
    // live with that hit-time runtime, not in a carried physical amp.
}

#[test]
fn f4b_tier3_and_tier4_neutral_artifacts_and_broken_regalia() {
    let mut world = duel_world(true, 103);
    start_game(&mut world);
    let rad = hero_of(&world, RADIANT);
    let dire = hero_of(&world, DIRE);
    let rad_pos = world.pos(rad).unwrap();
    // Place Dire right next to Radiant for aura & combat tests.
    world.transform.get_mut(dire).unwrap().pos =
        Vec2::from_ints(rad_pos.x.to_int() + 200, rad_pos.y.to_int());
    world.settle();

    // Ceremonial Robe: -10% status resist & -10% magic resist enemy aura!
    let dire_mr_before = world.stats.get(dire).unwrap().magic_resist_bp;
    let dire_sr_before = world.stats.get(dire).unwrap().status_resist_bp;
    equip(
        &mut world,
        rad,
        "item_ceremonial_robe",
        "item_enhancement_vital",
    );
    run(&mut world, 2);
    assert!(
        world.stats.get(dire).unwrap().magic_resist_bp < dire_mr_before,
        "Ceremonial Robe aura must lower enemy magic resistance"
    );
    assert_eq!(
        world.stats.get(dire).unwrap().status_resist_bp,
        dire_sr_before - 1_000,
        "Ceremonial Robe aura (`status_resistance` 10) must lower enemy status resistance"
    );

    // Dandelion Amulet: blocks 300 magic damage >= 75 and stays in neutral slot!
    equip(
        &mut world,
        rad,
        "item_dandelion_amulet",
        "item_enhancement_vital",
    );
    let hp_before = world.health.get(rad).unwrap().hp;
    world.push_hit(Some(dire), rad, 200, DamageKind::Magical, None);
    run(&mut world, 1);
    assert_eq!(
        world.health.get(rad).unwrap().hp,
        hp_before,
        "Dandelion Amulet must block 200 magic damage completely"
    );
    assert!(
        world
            .inventory
            .get(rad)
            .unwrap()
            .neutral
            .as_ref()
            .unwrap()
            .artifact
            .cooldown
            > 0,
        "Dandelion Amulet must go on cooldown after blocking"
    );

    // Harmonizer's KV gives 7 percentage points per ready ability, and +9% spell lifesteal per
    // eligible ability on cooldown (0% when all abilities are off cooldown).
    equip(&mut world, rad, "item_harmonizer", "item_enhancement_vital");
    assert_eq!(world.mana_cost_rate_of(Some(rad)), 10_000);
    let slot = super::hero_harness::projected_slot(&world, rad, bota_proto::AbilityId::REQUIEM).0;
    cheat(&mut world, RADIANT, Cheat::LearnAbility { slot });
    assert_eq!(world.mana_cost_rate_of(Some(rad)), 9_300);
    assert_eq!(world.stats.get(rad).unwrap().spell_lifesteal_pct, 0);
    world
        .abilities
        .get_mut(rad)
        .unwrap()
        .slots
        .iter_mut()
        .find(|s| s.id == bota_proto::AbilityId::REQUIEM)
        .unwrap()
        .cooldown = 30;
    world.refresh_stats();
    assert_eq!(world.stats.get(rad).unwrap().spell_lifesteal_pct, 9);

    // Enchanter's Bauble: amplifies enchantment stats!
    equip(
        &mut world,
        rad,
        "item_chipped_vest",
        "item_enhancement_fleetfooted",
    );
    let ms_normal = world.stats.get(rad).unwrap().move_speed;
    equip(
        &mut world,
        rad,
        "item_enchanters_bauble",
        "item_enhancement_fleetfooted",
    );
    assert!(
        world.stats.get(rad).unwrap().move_speed > ms_normal,
        "Enchanter's Bauble must amplify enchantment movement speed"
    );

    // Minotaur Horn: grants Debuff Immunity + 60% MR for 3s!
    equip(
        &mut world,
        rad,
        "item_minotaur_horn",
        "item_enhancement_vital",
    );
    assert!(!world.stats.get(rad).unwrap().spell_immune);
    assert!(world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::None));
    world.settle();
    assert!(
        world.stats.get(rad).unwrap().spell_immune,
        "Minotaur Horn must grant Debuff Immunity"
    );

    // Giant's Ring: grants unobstructed movement WITHOUT flying vision!
    equip(
        &mut world,
        rad,
        "item_giants_ring",
        "item_enhancement_vital",
    );
    let gr_st = *world.stats.get(rad).unwrap();
    assert!(!gr_st.flies, "Giant's Ring must NOT grant flying vision");
    assert!(
        gr_st.unobstructed_movement && gr_st.tree_walking && gr_st.phased,
        "Giant's Ring must grant unobstructed movement, tree walking, and phased"
    );
    assert!(
        world.pathing_flight(rad),
        "Giant's Ring carrier must have pathing_flight for cliffs/trees"
    );

    // Helm of the Hivemind: +120 cast range, -8% max HP, +80 cast range aura.
    equip(
        &mut world,
        rad,
        "item_helm_of_the_hivemind",
        "item_enhancement_vital",
    );
    run(&mut world, 2);
    assert_eq!(world.stats.get(rad).unwrap().cast_range_bonus, 200);

    // Dezun Bloodrite: +20% AoE radius.
    equip(
        &mut world,
        rad,
        "item_dezun_bloodrite",
        "item_enhancement_vital",
    );
    assert_eq!(world.stats.get(rad).unwrap().aoe_pct, 20);
    assert_eq!(world.widened_of(rad, 500), Fixed::from_int(600));

    // Riftshadow Prism: spawns 1 illusion on use.
    equip(
        &mut world,
        rad,
        "item_riftshadow_prism",
        "item_enhancement_vital",
    );
    let count_before = world.entities.iter().count();
    assert!(world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::None));
    assert_eq!(world.entities.iter().count(), count_before + 1);

    // M4: Divine Regalia (+25% outgoing damage) breaks on hero death!
    equip(
        &mut world,
        rad,
        "item_divine_regalia",
        "item_enhancement_vital",
    );
    assert_eq!(world.stats.get(rad).unwrap().physical_amp_bp, 12_500);
    let mut ev = Vec::new();
    world.bury(vec![(rad, Some(dire))], &mut ev);
    world.settle();
    assert_eq!(
        world.stats.get(rad).unwrap().physical_amp_bp,
        10_000,
        "Divine Regalia must lose its +25% outgoing damage after hero death (M4)"
    );
}

#[test]
fn f4b_ro_review_regressions_coexistence_sr_bauble_ledger_cleanup_and_dispel() {
    let mut world = duel_world(true, 104);
    start_game(&mut world);
    let rad = hero_of(&world, RADIANT);
    let dire = hero_of(&world, DIRE);
    let rad_pos = world.pos(rad).unwrap();
    world.transform.get_mut(dire).unwrap().pos =
        Vec2::from_ints(rad_pos.x.to_int() + 200, rad_pos.y.to_int());
    world.settle();

    // 1. Ceremonial Robe negative status resistance actually extends debuff durations by +10%!
    equip(
        &mut world,
        rad,
        "item_ceremonial_robe",
        "item_enhancement_vital",
    );
    run(&mut world, 2);
    assert_eq!(world.stats.get(dire).unwrap().status_resist_bp, -1000);
    world.put_modifier(
        dire,
        crate::game::Modifier::new(bota_core::ModifierKind::Stunned, Some(rad), None, Some(100)),
    );
    let extended = world
        .modifiers
        .get(dire)
        .unwrap()
        .active()
        .find(|m| m.kind == bota_core::ModifierKind::Stunned)
        .and_then(|m| m.ticks_left);
    assert_eq!(
        extended,
        Some(110),
        "Ceremonial Robe -10% status resist must extend 100-tick stun to 110 ticks"
    );

    // 2. EffectId coexistence: Veil of Discord + Vile Phial AND Pavise + Idol of Scree'auk coexist!
    let veil_id = item_by_key("item_veil_of_discord").unwrap();
    let veil_def = item_def(veil_id).unwrap();
    let vile_id = item_by_key("item_vile_phial").unwrap();
    let vile_def = item_def(vile_id).unwrap();
    world.grant_modifier(rad, dire, (veil_id, veil_def), 0);
    world.grant_modifier(rad, dire, (vile_id, vile_def), 0);
    let dire_mods = world.modifiers.get(dire).unwrap();
    assert!(
        dire_mods.active().any(
            |m| matches!(m.kind, bota_core::ModifierKind::ItemBuff { item, .. } if item == veil_id)
        ) && dire_mods.active().any(
            |m| matches!(m.kind, bota_core::ModifierKind::ItemBuff { item, .. } if item == vile_id)
        ),
        "Veil of Discord and Vile Phial must coexist without overwriting each other"
    );

    let pavise_id = item_by_key("item_pavise").unwrap();
    let pavise_def = item_def(pavise_id).unwrap();
    let idol_id = item_by_key("item_idol_of_screeauk").unwrap();
    let idol_def = item_def(idol_id).unwrap();
    world.grant_modifier(rad, rad, (pavise_id, pavise_def), 0);
    world.grant_modifier(rad, rad, (idol_id, idol_def), 0);
    let rad_mods = world.modifiers.get(rad).unwrap();
    assert!(
        rad_mods
            .active()
            .any(|m| matches!(m.kind, bota_core::ModifierKind::ItemBuff { item, .. } if item == pavise_id))
            && rad_mods
                .active()
                .any(|m| matches!(m.kind, bota_core::ModifierKind::ItemBuff { item, .. } if item == idol_id)),
        "Pavise and Idol of Scree'auk must coexist without overwriting each other"
    );

    // 3. Enchanter's Bauble preserves & scales Quickened L3 evasion!
    equip_neutral_pair(
        &mut world,
        rad,
        RADIANT,
        "item_enchanters_bauble",
        "item_enhancement_quickened",
        3,
    );
    assert!(
        world.stats.get(rad).unwrap().evasion != bota_core::Odds::NEVER,
        "Enchanter's Bauble must not drop Quickened L3 evasion"
    );

    // 4. Red Ledger only pays bonus gold when target is marked!
    equip(&mut world, rad, "item_red_ledger", "item_enhancement_vital");
    let gold_unmarked_before = world.seats[0].gold;
    let fall = world.fallen_body(dire, dire, Some(rad), crate::game::DeathCause::Killed);
    world.on_hero_death_neutral(&fall, Some(rad), 0);
    assert_eq!(
        world.seats[0].gold, gold_unmarked_before,
        "Red Ledger must NOT pay bonus gold for an unmarked hero death"
    );
    assert!(world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::None));
    assert!(
        world
            .neutral_items_rt
            .red_ledger_marks
            .iter()
            .any(|&(s, t)| s == RADIANT && t == dire)
    );
    world.on_hero_death_neutral(&fall, Some(rad), 0);
    assert_eq!(
        world.seats[0].gold,
        gold_unmarked_before + 50,
        "Red Ledger must pay +50 base gold for a marked hero death"
    );

    // Basic dispel drops the periodic debuff and its remaining damage.
    equip(
        &mut world,
        rad,
        "item_jidi_pollen_bag",
        "item_enhancement_vital",
    );
    assert!(world.begin_item(rad, bota_proto::NEUTRAL_SLOT, Target::None));
    assert!(world.has_effect(dire, bota_proto::EffectId::JIDI_POLLEN_BAG));
    world.dispel(
        dire,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert!(!world.has_effect(dire, bota_proto::EffectId::JIDI_POLLEN_BAG));

    // 6. ResetHero clears all NeutralItemsState for the reset hero (incl. broken_regalia & curio_boost)!
    world.neutral_items_rt.broken_regalia.push(rad);
    world.neutral_items_rt.curio_boost.push((RADIANT, 30));
    cheat(&mut world, RADIANT, Cheat::ResetHero);
    assert!(!world.neutral_items_rt.broken_regalia.contains(&rad));
    assert!(
        !world
            .neutral_items_rt
            .curio_boost
            .iter()
            .any(|&(s, _)| s == RADIANT)
    );

    // 7. Crella's Crozier works cleanly alongside Helm of the Hivemind (EffectId 124)
    //    and Crippling Crossbow (EffectId 125) without colliding in put/grant/stack_item_buff!
    let rad_pos = world.pos(rad).unwrap();
    world.transform.get_mut(dire).unwrap().pos =
        Vec2::from_ints(rad_pos.x.to_int() + 150, rad_pos.y.to_int());
    equip(
        &mut world,
        rad,
        "item_helm_of_the_hivemind",
        "item_enhancement_vital",
    );
    run(&mut world, 2);
    let crossbow_id = item_by_key("item_crippling_crossbow").unwrap();
    let crossbow_def = item_def(crossbow_id).unwrap();
    world.grant_modifier(rad, dire, (crossbow_id, crossbow_def), 0);
    let crozier_id = item_by_key("item_crellas_crozier").unwrap();
    let crozier_def = item_def(crozier_id).unwrap();
    world.grant_modifier(rad, rad, (crozier_id, crozier_def), 1);
    let rad_mods = world.modifiers.get(rad).unwrap();
    assert!(
        rad_mods
            .active()
            .any(|m| matches!(m.kind, bota_core::ModifierKind::ItemBuff { item, .. } if item == crozier_id)),
        "Crella's Crozier active must coexist with Helm of the Hivemind aura"
    );
    let dire_mods = world.modifiers.get(dire).unwrap();
    assert!(
        dire_mods
            .active()
            .any(|m| matches!(m.kind, bota_core::ModifierKind::ItemBuff { item, .. } if item == crossbow_id))
            && dire_mods
                .active()
                .any(|m| matches!(m.kind, bota_core::ModifierKind::ItemBuff { item, .. } if item == crozier_id)),
        "Crella's Crozier movement-steal debuff must stack independently of Crippling Crossbow"
    );
}

#[test]
fn refresher_orb_and_shard_reset_abilities_but_keep_item_and_neutral_cooldowns() {
    for refresher_key in ["item_refresher", "item_refresher_shard"] {
        let mut world = duel_world(true, 101);
        let hero = hero_of(&world, RADIANT);
        equip_neutral_pair(
            &mut world,
            hero,
            RADIANT,
            "item_fallen_sky",
            "item_enhancement_greedy",
            1,
        );
        let refresher = if refresher_key == "item_refresher_shard" {
            let item = bota_core::item_by_key(refresher_key).unwrap();
            super::hero_harness::give_item_charges(&mut world, hero, 0, item, 1);
            item
        } else {
            super::hero_harness::give_item_key(&mut world, hero, 0, refresher_key)
        };
        super::hero_harness::give_item_key(&mut world, hero, 1, "item_blink");
        super::hero_harness::give_item_key(&mut world, hero, 2, "item_black_king_bar");
        super::hero_harness::give_item_key(&mut world, hero, 3, "item_dagon");
        if let Some(book) = world.abilities.get_mut(hero) {
            book.slots[0].level = 1;
            book.slots[0].cooldown = 600;
        }
        let bag = world.inventory.get_mut(hero).unwrap();
        bag.neutral.as_mut().unwrap().artifact.cooldown = 300;
        for slot in &mut bag.slots[1..=3] {
            slot.as_mut().unwrap().cooldown = 300;
        }
        world.mana.get_mut(hero).unwrap().mana = bota_proto::Fixed::from_int(1000);

        assert!(
            world.begin_item(hero, 0, Target::None),
            "{refresher_key} must cast"
        );
        assert_eq!(
            world.abilities.get(hero).unwrap().slots[0].cooldown,
            0,
            "{refresher_key} must reset hero ability cooldown"
        );
        let bag = world.inventory.get(hero).unwrap();
        assert_eq!(
            bag.neutral.unwrap().artifact.cooldown,
            300,
            "{refresher_key} must keep neutral artifact cooldown"
        );
        for (slot, held) in bag.slots.iter().enumerate().take(4).skip(1) {
            assert_eq!(
                held.unwrap().cooldown,
                300,
                "{refresher_key} must keep inventory item slot {slot} cooldown"
            );
        }
        if refresher_key == "item_refresher" {
            assert_eq!(bag.slots[0].unwrap().id, refresher);
            // item_refresher AbilityCooldown 180.
            assert_eq!(bag.slots[0].unwrap().cooldown, 180 * 30);
        } else {
            assert!(bag.slots[0].is_none(), "Refresher Shard is consumed");
        }
    }
}

#[test]
fn giants_ring_paths_over_obstacles_with_ground_vision() {
    let mut world = duel_world(true, 101);
    let hero = hero_of(&world, RADIANT);
    equip(
        &mut world,
        hero,
        "item_giants_ring",
        "item_enhancement_vital",
    );
    assert!(world.pathing_flight(hero));
    assert!(!world.stats.get(hero).unwrap().flying_vision);
}

#[test]
fn meepo_clone_death_shatters_main_meepos_divine_regalia() {
    use super::hero_harness::HeroTestFixture;
    let mut f = HeroTestFixture::new(HeroId::MEEPO, 2500);
    f.set_level_and_skills(f.hero, 4, [0, 0, 0, 0, 1, 1, 1]);
    equip(
        &mut f.world,
        f.hero,
        "item_divine_regalia",
        "item_enhancement_vital",
    );
    f.step(1);
    let clone = f.world.linked_members(f.hero).next().expect("Meepo clone");
    assert!(!f.world.neutral_items_rt.broken_regalia.contains(&f.hero));

    f.world.kill_by_hp_removal(f.foe, clone);
    assert!(!f.world.alive(f.hero));
    assert!(f.world.neutral_items_rt.broken_regalia.contains(&f.hero));
}

#[test]
fn curio_boosts_only_the_first_replacement_and_clears_on_the_following_craft() {
    let mut world = duel_world(true, 104);
    start_game(&mut world);
    set_time(&mut world, 3900);
    let hero = hero_of(&world, RADIANT);
    let curio = item_by_key("item_dormant_curio").unwrap();
    let bubble = item_by_key("item_safety_bubble").unwrap();
    let chalice = item_by_key("item_mana_draught").unwrap();
    equip(
        &mut world,
        hero,
        "item_dormant_curio",
        "item_enhancement_vital",
    );
    world.neutral_crafting.seats[0].crafted_tier = 4;
    world.ensure_neutral_offers();
    let mut offer = world.neutral_crafting.seats[0].offer.unwrap();
    offer.artifacts[..3].copy_from_slice(&[curio, bubble, chalice]);
    offer.artifact_count = 3;
    // Dota 7.42a: recrafting the same artifact preserves curio_boost; switching to a different one clears it.
    for (artifact, expected) in [(0, 100), (1, 130), (1, 130), (2, 100)] {
        let seat = &mut world.neutral_crafting.seats[0];
        seat.offer = Some(offer);
        seat.madstone = bota_core::neutral_craft_cost(seat.crafted_tier, seat.recrafts).unwrap();
        give(
            &mut world,
            RADIANT,
            Order::CraftNeutral {
                artifact,
                enchantment: 0,
            },
        );
        let multiplier = 100
            + world
                .neutral_items_rt
                .curio_boost
                .iter()
                .find_map(|&(slot, pct)| (slot == RADIANT).then_some(pct))
                .unwrap_or(0);
        assert_eq!(multiplier, expected);
    }
}

#[test]
fn divine_regalia_and_its_enchantment_stop_contributing_on_death() {
    let mut world = duel_world(true, 104);
    start_game(&mut world);
    let hero = hero_of(&world, RADIANT);
    let enemy = hero_of(&world, DIRE);
    let original = world.stats.get(hero).unwrap().attributes;
    equip(
        &mut world,
        hero,
        "item_divine_regalia",
        "item_enhancement_evolved",
    );
    assert_eq!(world.stats.get(hero).unwrap().physical_amp_bp, 12_500);
    assert_ne!(world.stats.get(hero).unwrap().attributes, original);
    world.kill_by_hp_removal(enemy, hero);
    assert_eq!(world.stats.get(hero).unwrap().physical_amp_bp, 10_000);
    assert_eq!(world.stats.get(hero).unwrap().attributes, original);
}

#[test]
fn transmute_awards_a_bundle_even_before_camp_clear_and_only_one_when_it_clears() {
    for last_member in [false, true] {
        let mut world = madstone_camps(
            &[
                (Team::Radiant, HeroId::PUDGE),
                (Team::Dire, HeroId::SHADOW_FIEND),
            ],
            11,
        );
        let hero = hero_of(&world, RADIANT);
        let camp = occupied_camps(&world, CampKind::Small).next().unwrap();
        let (&target, others) = camp.split_last().unwrap();
        if last_member {
            defeat_camp(&mut world, hero, others);
        }
        let at = world.pos(target).expect("camp member standing");
        world.transform.get_mut(hero).unwrap().pos = at + Vec2::from_ints(100, 0);
        world.all_vision = true;
        world.settle();
        assert!(world.cast_transmute(hero, Target::Unit(wire_id(target)), 600));
        // Dota 7.42a: transmuting the last camp member awards both the transmute bundle (2) and the camp clear (2).
        assert_eq!(
            world.neutral_crafting.seats[0].madstone,
            if last_member { 4 } else { 2 }
        );
        assert!(!world.alive(target));
    }
}

#[test]
fn capture_of_the_last_camp_member_awards_one_bundle() {
    let mut world = madstone_camps(
        &[
            (Team::Radiant, HeroId::PUDGE),
            (Team::Dire, HeroId::SHADOW_FIEND),
        ],
        11,
    );
    let hero = hero_of(&world, RADIANT);
    let camp = occupied_camps(&world, CampKind::Small).next().unwrap();
    let (&target, others) = camp.split_last().unwrap();
    defeat_camp(&mut world, hero, others);
    world.transform.get_mut(hero).unwrap().pos =
        world.pos(target).unwrap() + Vec2::from_ints(100, 0);
    world.all_vision = true;
    world.settle();
    let item = ItemId::HELM_OF_THE_DOMINATOR;
    assert!(world.use_effect(
        hero,
        0,
        (item, bota_core::item_def(item).unwrap()),
        Target::Unit(wire_id(target)),
    ));
    assert_eq!(world.neutral_crafting.seats[0].madstone, 2);
    assert!(!world.camp_home.contains(target));
    world.kill_by_hp_removal(hero, target);
    assert_eq!(world.neutral_crafting.seats[0].madstone, 2);
}

// Item review wave I3: crafting regressions.

fn craft_first() -> Order {
    Order::CraftNeutral {
        artifact: 0,
        enchantment: 0,
    }
}

#[test]
fn two_crafts_one_seat_sends_on_one_tick_spend_one_offer() {
    let mut world = duel_world(true, 7);
    start_game(&mut world);
    set_time(&mut world, 900);
    grant_madstone(&mut world, RADIANT, 16);
    let seat = &world.neutral_crafting.seats[0];
    assert_eq!((seat.crafted_tier, seat.madstone), (0, 16));
    world.advance_trusted(&[cmd(RADIANT, craft_first()), cmd(RADIANT, craft_first())]);
    let seat = &world.neutral_crafting.seats[0];
    assert_eq!(
        (seat.crafted_tier, seat.madstone),
        (1, 10),
        "the second order was aimed at the Tier 1 offer the first consumed"
    );
    world.advance_trusted(&[cmd(RADIANT, craft_first())]);
    let seat = &world.neutral_crafting.seats[0];
    assert_eq!(
        (seat.crafted_tier, seat.madstone),
        (2, 0),
        "a later tick crafts the next offer"
    );
}

#[test]
fn a_craft_for_a_seat_without_a_hero_spends_nothing() {
    let mut world = duel_world(true, 7);
    start_game(&mut world);
    grant_madstone(&mut world, RADIANT, 6);
    world.seats[0].unit = None;
    assert_eq!(
        world.check_craft_neutral(RADIANT, 0, 0),
        Err(RejectReason::HeroDead)
    );
    world.craft_neutral(RADIANT, 0, 0);
    let seat = &world.neutral_crafting.seats[0];
    assert_eq!((seat.crafted_tier, seat.madstone), (0, 6));
    assert!(seat.offer.is_some(), "the offer stays");
}

#[test]
fn a_craft_for_an_unknown_seat_is_not_reported_as_a_dead_hero() {
    let mut world = duel_world(true, 7);
    start_game(&mut world);
    assert_eq!(
        world.check_craft_neutral(SlotId(9), 0, 0),
        Err(RejectReason::NotYourUnit)
    );
}

/// Ticks Greedy's +80 gold per minute takes to pay 750 bonus gold: 9 minutes 22.5 seconds.
const GREEDY_RUN_TICKS: u32 = 16_875;

fn greedy_id() -> ItemId {
    item_by_key("item_enhancement_greedy").expect("Greedy")
}

/// What `ticks` of passive gold pay Radiant beyond what they pay Dire.
fn radiant_bonus_gold_over(world: &mut World, ticks: u32) -> i32 {
    let (radiant, dire) = (world.seats[0].gold, world.seats[1].gold);
    for _ in 0..ticks {
        world.tick += 1;
        world.passive_gold();
    }
    (world.seats[0].gold - radiant) - (world.seats[1].gold - dire)
}

/// Crafts Greedy into Radiant's neutral slot at `tier`, beside that tier's first artifact.
fn craft_greedy(world: &mut World, tier: u8) {
    let artifact = NEUTRAL_CRAFTING.tiers[usize::from(tier - 1)].artifact_pools[0].artifacts[0];
    let greedy = greedy_id();
    let mut offer = bota_core::NeutralOffer::EMPTY;
    offer.tier = tier;
    offer.artifacts[0] = artifact.item;
    offer.artifact_count = 1;
    offer.enchantments[0] = bota_proto::NeutralEnchantmentView {
        item: greedy,
        level: 1,
    };
    offer.enchantment_count = 1;
    let seat = &mut world.neutral_crafting.seats[0];
    seat.crafted_tier = tier - 1;
    seat.madstone = 100;
    seat.offer = Some(offer);
    world.craft_neutral(RADIANT, 0, 0);
    let hero = hero_of(world, RADIANT);
    let worn = world.inventory.get(hero).unwrap().neutral.unwrap();
    assert_eq!((worn.tier, worn.enchantment.id), (tier, greedy));
}

/// Crafts a non-Greedy enchantment into Radiant's neutral slot at `tier`.
fn craft_non_greedy(world: &mut World, tier: u8) {
    let artifact = NEUTRAL_CRAFTING.tiers[usize::from(tier - 1)].artifact_pools[0].artifacts[0];
    let other = item_by_key("item_enhancement_timeless").expect("Timeless");
    let mut offer = bota_core::NeutralOffer::EMPTY;
    offer.tier = tier;
    offer.artifacts[0] = artifact.item;
    offer.artifact_count = 1;
    offer.enchantments[0] = bota_proto::NeutralEnchantmentView {
        item: other,
        level: 1,
    };
    offer.enchantment_count = 1;
    let seat = &mut world.neutral_crafting.seats[0];
    seat.crafted_tier = tier - 1;
    seat.madstone = 100;
    seat.offer = Some(offer);
    world.craft_neutral(RADIANT, 0, 0);
    let hero = hero_of(world, RADIANT);
    let worn = world.inventory.get(hero).unwrap().neutral.unwrap();
    assert_eq!((worn.tier, worn.enchantment.id), (tier, other));
}

#[test]
fn greedy_keeps_paying_80_gpm_past_750_gold_until_replaced() {
    let mut world = duel_world(true, 101);
    start_game(&mut world);
    set_time(&mut world, 3000);
    let rad = hero_of(&world, RADIANT);
    let plain = *world.stats.get(rad).unwrap();
    craft_greedy(&mut world, 3);

    // 750 bonus gold in 9m 22.5s (16,875 ticks), then +160 more in the next 120s (3,600 ticks):
    // in Dota 7.42a build 6997 Greedy has no 750-gold cap.
    assert_eq!(radiant_bonus_gold_over(&mut world, GREEDY_RUN_TICKS), 750);
    assert_eq!(
        radiant_bonus_gold_over(&mut world, 3600),
        160,
        "Greedy must continue paying +80 GPM past 750 bonus gold"
    );

    // Keeps its -70 damage and +200 mana stats while equipped.
    world.refresh_stats();
    let active = world.stats.get(rad).unwrap();
    assert_eq!(active.damage - plain.damage, -70);
    assert_eq!(active.max_mana - plain.max_mana, Fixed::from_int(200));

    // Continues paying +80 GPM while the carrier is dead.
    cheat(&mut world, RADIANT, Cheat::Suicide);
    assert!(world.seats[0].dead());
    assert_eq!(
        radiant_bonus_gold_over(&mut world, 1800),
        80,
        "Greedy must continue paying +80 GPM while dead"
    );
    cheat(&mut world, RADIANT, Cheat::Respawn);
    assert!(!world.seats[0].dead());

    // Stops immediately once replaced by another enchantment at a later tier.
    craft_non_greedy(&mut world, 4);
    assert_eq!(
        radiant_bonus_gold_over(&mut world, 3600),
        0,
        "replacing Greedy with another enchantment must stop +80 GPM"
    );
}

#[test]
fn serrated_shiv_deals_fixed_200_damage_to_roshan() {
    let mut world = duel_world(true, 7);
    let rad = world.seats[0].unit.expect("radiant hero");
    equip(
        &mut world,
        rad,
        "item_serrated_shiv",
        "item_enhancement_brawny",
    );
    let pos = world.pos(rad).expect("hero pos") + Vec2::from_ints(120, 0);
    let roshan = world.spawn_unit(&bota_core::ROSHAN, Team::Neutral, pos);
    // Give Roshan low current HP (1000) so 10% current HP (100) != fixed 200 (L3).
    world.settle();
    world.health.get_mut(roshan).expect("rosh hp").hp = Fixed::from_int(1000);
    let hp_before = world.health.get(roshan).expect("hp").hp.to_int();

    let armor = world.stats.get(roshan).expect("Roshan stats").armor;
    let expected = super::hero_harness::reported_damage(200, DamageKind::Physical, armor, 0);
    let mut procced = false;
    for _ in 0..40 {
        world.perform_instant_attack(crate::game::InstantAttackSpec {
            damage_override: Some(0),
            true_strike: true,
            ..crate::game::InstantAttackSpec::with_procs(rad, roshan)
        });
        for event in world.step() {
            if let EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Item(item)),
                ..
            } = event.kind()
                && target == wire_id(roshan)
                && item == item_by_key("item_serrated_shiv").unwrap()
            {
                assert_eq!(
                    amount, expected,
                    "the hit uses Roshan's fixed 200-damage value"
                );
                procced = true;
            }
        }
        if procced {
            break;
        }
    }
    assert!(procced, "Serrated Shiv must proc on Roshan");
    assert!(world.health.get(roshan).expect("hp").hp.to_int() < hp_before);
}

/// What the attributes gained between `was` and `now` are worth by Dota 7.42's attribute
/// constants: per whole point of strength 20 health (7.42: "Health gained per point of Strength
/// decreased from 22 to 20"), per whole point of intelligence 12 mana, per point of agility 1/6
/// armor and 1 attack speed, per whole point of the primary attribute 1 damage (0.45 of every
/// point for a Universal hero).
struct AttributeWorth {
    health: i32,
    mana: i32,
    armor: Fixed,
    attack_speed: Fixed,
    damage: i32,
}

impl AttributeWorth {
    fn between(
        was: bota_proto::Attributes,
        now: bota_proto::Attributes,
        primary: Option<bota_proto::Attribute>,
    ) -> Self {
        let whole = |points: Fixed| points.to_int();
        let primary_points = |of: bota_proto::Attributes| match primary {
            Some(bota_proto::Attribute::Strength) => whole(of.strength),
            Some(bota_proto::Attribute::Agility) => whole(of.agility),
            Some(bota_proto::Attribute::Intelligence) => whole(of.intelligence),
            None => (of.strength + of.agility + of.intelligence).to_int() * 45 / 100,
        };
        Self {
            health: 20 * (whole(now.strength) - whole(was.strength)),
            mana: 12 * (whole(now.intelligence) - whole(was.intelligence)),
            armor: now.agility.mul_ratio(1, 6) - was.agility.mul_ratio(1, 6),
            attack_speed: now.agility - was.agility,
            damage: primary_points(now) - primary_points(was),
        }
    }
}
