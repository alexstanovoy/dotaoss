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
    Command, Entity, Event, MatchConfig, OrderDelay, World, perspective::visible_events,
};
use crate::local::LocalMatch;

const RADIANT: SlotId = SlotId(0);
const DIRE: SlotId = SlotId(1);

fn neutral_config(map: MapId, picks: Vec<Pick>, stream: u64) -> MatchConfig {
    let def = map_of(map);
    MatchConfig {
        map,
        picks,
        stream,
        cheats: true,
        neutral_items: true,
        objectives: def.default_objectives,
        runes: def.default_runes,
        ..config()
    }
}

fn duel_world(enabled: bool, stream: u64) -> World {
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

fn give(world: &mut World, slot: SlotId, order: Order) -> Vec<Event> {
    assert_eq!(world.validate_order(slot, None, &order), Ok(()));
    world.advance_trusted(&[cmd(slot, order)])
}

fn hero_of(world: &World, slot: SlotId) -> Entity {
    world.seat(slot).and_then(|s| s.unit).expect("hero unit")
}

fn start_game(world: &mut World) {
    give(
        world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::StartGame,
        },
    );
}

fn set_time(world: &mut World, seconds: u32) {
    give(
        world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::SetGameTime { seconds },
        },
    );
}

fn grant_madstone(world: &mut World, slot: SlotId, amount: u16) {
    give(
        world,
        slot,
        Order::Cheat {
            cheat: Cheat::Madstone { amount },
        },
    );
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
        !all.iter().any(|e| matches!(
            e,
            EventKind::NeutralCrafting(_) | EventKind::NeutralEquipped { .. }
        )),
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

#[test]
fn camp_clear_awards_primary_and_secondary_madstone_respects_cap_and_survives_death() {
    // 2 Radiant seats + 1 Dire seat on the full Dota map (which has Small/Medium/Large/Ancient camps).
    let cfg = neutral_config(
        MapId(0),
        vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId(2),
                team: Team::Dire,
                hero: HeroId::SHADOW_FIEND,
            },
        ],
        11,
    );
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    start_game(&mut world);
    give(
        &mut world,
        SlotId(0),
        Order::Cheat {
            cheat: Cheat::SpawnNeutrals,
        },
    );

    // Find one non-ancient camp and one ancient camp that spawned creeps.
    let camp_creeps = |world: &World, kind_match: fn(CampKind) -> bool| -> (u8, Vec<Entity>) {
        for (idx, camp) in world.map.camps.iter().enumerate() {
            if !kind_match(camp.kind) {
                continue;
            }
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
            if creeps.len() >= 2 {
                return (idx as u8, creeps);
            }
        }
        panic!("expected a spawned camp");
    };

    let (_, regular_creeps) = camp_creeps(&world, |k| k != CampKind::Ancient);
    let killer = hero_of(&world, SlotId(0));
    // Kill all creeps except the last: no Madstone yet.
    for &creep in &regular_creeps[..regular_creeps.len() - 1] {
        let mut ev = Vec::new();
        world.bury(vec![(creep, Some(killer))], &mut ev);
        assert_eq!(world.neutral_crafting.seats[0].madstone, 0);
        assert_eq!(world.neutral_crafting.seats[1].madstone, 0);
    }
    // Kill the last creep: killer gets 2 primary, teammate gets 1 secondary.
    let mut ev = Vec::new();
    world.bury(
        vec![(*regular_creeps.last().unwrap(), Some(killer))],
        &mut ev,
    );
    assert_eq!(world.neutral_crafting.seats[0].madstone, 2);
    assert_eq!(world.neutral_crafting.seats[1].madstone, 1);

    // Clear an Ancient camp: killer gets +3 (= 5), teammate gets +2 (= 3).
    let (_, ancient_creeps) = camp_creeps(&world, |k| k == CampKind::Ancient);
    for &creep in &ancient_creeps {
        let mut ev = Vec::new();
        world.bury(vec![(creep, Some(killer))], &mut ev);
    }
    assert_eq!(world.neutral_crafting.seats[0].madstone, 5);
    assert_eq!(world.neutral_crafting.seats[1].madstone, 3);

    // Clear another regular camp: killer hits Tier 1 cap of 6 (5 + 2 clamped to 6), teammate gets +1 (= 4).
    let (_, regular_2) = camp_creeps(&world, |k| k != CampKind::Ancient);
    for &creep in &regular_2 {
        let mut ev = Vec::new();
        world.bury(vec![(creep, Some(killer))], &mut ev);
    }
    assert_eq!(world.neutral_crafting.seats[0].madstone, 6);
    assert_eq!(world.neutral_crafting.seats[1].madstone, 4);

    // Madstone is kept across hero death and respawn.
    give(
        &mut world,
        SlotId(0),
        Order::Cheat {
            cheat: Cheat::Suicide,
        },
    );
    assert!(world.seats[0].dead());
    assert_eq!(world.neutral_crafting.seats[0].madstone, 6);
    give(
        &mut world,
        SlotId(0),
        Order::Cheat {
            cheat: Cheat::Respawn,
        },
    );
    assert!(!world.seats[0].dead());
    assert_eq!(world.neutral_crafting.seats[0].madstone, 6);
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
        let cfg = neutral_config(MapId(2), picks.clone(), stream);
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
        let cfg = neutral_config(MapId(2), mirror.clone(), s);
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
        MapId(2),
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
    give(
        &mut world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::Item {
                item: ItemId::BOOTS,
            },
        },
    );
    for _ in 0..5 {
        give(
            &mut world,
            RADIANT,
            Order::Cheat {
                cheat: Cheat::Item {
                    item: ItemId::IRON_BRANCH,
                },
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
    let t1_arts = NEUTRAL_CRAFTING.tiers[0].artifact_options;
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
    assert_eq!(
        arts.len(),
        usize::from(NEUTRAL_CRAFTING.tiers[0].artifact_options)
    );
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
    assert_eq!(equipped.enchantment, expected_ench.item);
    assert_eq!(equipped.enchantment_level, expected_ench.level);
    assert_eq!(equipped.tier, 1);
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
    assert_eq!(dire.neutral_slot(RADIANT), Some(equipped));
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
    give(
        &mut world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::Teleport {
                at: dire_pos + Vec2::from_ints(200, 0),
            },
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
    // Neutral-slot item PRD rolls must NOT land on BLOCK_PLACE (128).
    let block_slot_opened = world
        .crit
        .get(radiant.index().0 as usize)
        .and_then(Option::as_ref)
        .and_then(|rolls| rolls.sources().get(crate::game::BLOCK_PLACE))
        .and_then(Option::as_ref)
        .is_some();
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
    give(
        &mut world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::SpawnNeutrals,
        },
    );
    give(
        &mut world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::LearnAbility { slot: 0 },
        },
    );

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
    for (_, creeps) in &two_camps {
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
    assert!(
        regen < Fixed::ZERO,
        "Level 1 Shadow Fiend with Nimble L2 must have net negative hp_regen, got {regen:?}"
    );
    world.health.get_mut(sf).expect("health").hp = Fixed::from_int(2);
    run(&mut world, 150);
    let hp_after = world.health.get(sf).expect("health").hp;
    assert!(
        world.alive(sf),
        "negative regen must never kill the hero (hp={hp_after:?}, regen={regen:?})"
    );
    assert_eq!(
        hp_after,
        Fixed::ONE,
        "negative regen must floor living hero health at 1 HP, never <= 0"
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
    give(
        &mut world,
        RADIANT,
        Order::Cheat {
            cheat: Cheat::Suicide,
        },
    );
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
