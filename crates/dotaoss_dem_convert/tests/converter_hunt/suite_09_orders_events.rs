//! RED contracts: orders decoding, combat-log event projection,
//! public-loot attribution, and passive item-proc tracking (`DC-092`..`DC-104`).

use crate::support::*;
use dotadem::Handle;
#[cfg(feature = "viewer")]
use dotaoss_proto::EffectId;
use dotaoss_proto::{
    AbilityId, DamageKind, EventKind, Inflictor, ItemId, ItemSlot, NavTarget, Order, RecordedOrder,
    SeatOrder, SlotId, StashSlot, Target, Team,
};

#[test]
fn summoned_unit_kill_bounty_uses_gold_reason_22() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_LINA);
    let boar_name = demo.add_unit_name("npc_dota_beastmaster_boar");
    let mut boar = NpcSpec::new(25, CLS_SUMMON, TEAM_DIRE, (-6300.0, -6400.0));
    boar.unit_name_idx = Some(boar_name);
    boar.hp = 200;
    boar.max_hp = 200;
    demo.npcs.push(boar);

    demo.combat_log_names = vec![
        "npc_dota_hero_lone_druid",
        "npc_dota_beastmaster_boar",
        "npc_dota_hero_lina",
    ];
    let death = encode_combat_log_unit_death(0, 1, TEAM_RADIANT as u32, TEAM_DIRE as u32, 100.0);
    // DOTA_ModifyGold_SummonedUnit = 22: Beastmaster Boar awards 34g on kill.
    let gold = encode_combat_log_gold(0, 34, 22, 100.0);
    let bulk = encode_combat_log_bulk(&[death, gold]);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Delete(25)],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let replay = convert_and_validate(demo.build());
    let boar_paid = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::Paid {
                payment: dotaoss_proto::Payment::Gold { amount, gross, .. },
                from: Some(unit),
                ..
            } if unit.index() == 25 => Some((*amount, *gross)),
            _ => None,
        });
    assert_eq!(
        boar_paid,
        Some((34, 34)),
        "summon kill paired with gold_reason 22 (DOTA_ModifyGold_SummonedUnit) must report bounty 34"
    );
}

#[test]
fn self_hp_cost_spells_and_items_set_damage_removal_true() {
    let mut demo = SyntheticDemo::new(HERO_PHOENIX, HERO_BLOODSEEKER);
    demo.combat_log_names = vec![
        "npc_dota_hero_phoenix",
        "npc_dota_hero_bloodseeker",
        "phoenix_fire_spirits",
        "bloodseeker_bloodrage",
        "item_blood_grenade",
    ];
    let fire_spirits_self = encode_combat_log_damage_ex(
        0,
        0,
        Some(2),
        120,
        4,
        true,
        true,
        true,
        TEAM_RADIANT as u32,
        TEAM_RADIANT as u32,
        100.0,
    );
    let bloodrage_self = encode_combat_log_damage_ex(
        1,
        1,
        Some(3),
        25,
        4,
        true,
        true,
        true,
        TEAM_DIRE as u32,
        TEAM_DIRE as u32,
        100.0,
    );
    let grenade_self = encode_combat_log_damage_ex(
        0,
        0,
        Some(4),
        75,
        4,
        true,
        true,
        true,
        TEAM_RADIANT as u32,
        TEAM_RADIANT as u32,
        100.0,
    );
    let grenade_enemy = encode_combat_log_damage_ex(
        0,
        1,
        Some(4),
        50,
        2,
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.0,
    );
    let bulk = encode_combat_log_bulk(&[
        fire_spirits_self,
        bloodrage_self,
        grenade_self,
        grenade_enemy,
    ]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let replay = convert_and_validate(demo.build());
    let damages: Vec<(Option<Inflictor>, bool, bool)> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::Damaged {
                source,
                target,
                inflictor,
                removal,
                ..
            } => Some((inflictor, source == Some(target), removal)),
            _ => None,
        })
        .collect();
    assert_eq!(
        damages.len(),
        4,
        "expected 4 damage events, got {damages:?}"
    );
    assert!(
        damages[0].2 && damages[1].2 && damages[2].2,
        "self HP costs for Phoenix Fire Spirits, Bloodrage, and Blood Grenade must set removal=true: {damages:?}"
    );
    assert!(
        !damages[3].2,
        "enemy Blood Grenade magical damage must keep removal=false"
    );
}

#[test]
fn creep_execute_damage_type_zero_sets_removal_true() {
    let mut demo = SyntheticDemo::new(HERO_MIRANA, HERO_PUDGE);
    let creep_name = demo.add_unit_name("npc_dota_creep_badguys_melee");
    let mut creep = NpcSpec::new(25, CLS_CREEP_LANE, TEAM_DIRE, (-6300.0, -6400.0));
    creep.unit_name_idx = Some(creep_name);
    creep.hp = 550;
    creep.max_hp = 550;
    demo.npcs.push(creep);

    demo.combat_log_names = vec![
        "npc_dota_hero_mirana",
        "npc_dota_hero_pudge",
        "npc_dota_creep_badguys_melee",
        "mirana_arrow",
        "pudge_meat_hook",
    ];
    let arrow_creep = encode_combat_log_damage_ex(
        0,
        2,
        Some(3),
        550,
        0,
        true,
        false,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.0,
    );
    let arrow_hero = encode_combat_log_damage_ex(
        0,
        1,
        Some(3),
        200,
        2,
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.0,
    );
    let hook_creep = encode_combat_log_damage_ex(
        1,
        2,
        Some(4),
        550,
        0,
        true,
        false,
        false,
        TEAM_DIRE as u32,
        TEAM_DIRE as u32,
        100.0,
    );
    let bulk = encode_combat_log_bulk(&[arrow_creep, arrow_hero, hook_creep]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let replay = convert_and_validate(demo.build());
    let damages: Vec<(Option<Inflictor>, bool)> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::Damaged {
                inflictor, removal, ..
            } => Some((inflictor, removal)),
            _ => None,
        })
        .collect();
    assert_eq!(
        damages.len(),
        3,
        "expected 3 damage events, got {damages:?}"
    );
    assert!(
        damages[0].1 && !damages[1].1 && damages[2].1,
        "dtype==0 creep executes for Sacred Arrow and Meat Hook must set removal=true while hero hit stays false: {damages:?}"
    );
}

#[test]
fn warlock_imp_explode_damage_credits_eldritch_summoning() {
    let mut demo = SyntheticDemo::new(HERO_WARLOCK, HERO_LINA);
    demo.combat_log_names = vec![
        "npc_dota_hero_warlock",
        "npc_dota_hero_lina",
        "warlock_imp_explode",
    ];
    let imp_hit = encode_combat_log_damage_ex(
        0,
        1,
        Some(2),
        120,
        2,
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.0,
    );
    let bulk = encode_combat_log_bulk(&[imp_hit]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let replay = convert_and_validate(demo.build());
    let inflictor = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::Damaged { inflictor, .. } => inflictor,
            _ => None,
        });
    assert_eq!(
        inflictor,
        Some(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING)),
        "warlock_imp_explode must resolve to ELDRITCH_SUMMONING like live world combat"
    );
}

#[test]
fn damage_type_none_hp_removal_maps_to_pure_damage_kind() {
    let mut demo = SyntheticDemo::new(HERO_ANCIENT_APPARITION, HERO_LINA);
    demo.combat_log_names = vec![
        "npc_dota_hero_ancient_apparition",
        "npc_dota_hero_lina",
        "ancient_apparition_ice_blast",
    ];
    let shatter = encode_combat_log_damage_ex(
        0,
        1,
        Some(2),
        180,
        0, // DOTA_DAMAGE_TYPE_NONE (Ice Blast shatter HP removal)
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.0,
    );
    let bulk = encode_combat_log_bulk(&[shatter]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let replay = convert_and_validate(demo.build());
    let hit = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::Damaged { kind, removal, .. } => Some((kind, removal)),
            _ => None,
        })
        .expect("Ice Blast shatter must emit EventKind::Damaged");
    assert_eq!(
        hit,
        (DamageKind::Pure, true),
        "HP-removal damage_type==0 must emit DamageKind::Pure (not Physical)"
    );
}

#[test]
fn pause_retains_buyback_and_stash_eject_seat_orders() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    // Place an item in Radiant hero's stash slot 9 (`StashSlot::of::<9>()`).
    demo.give_rad_item(60, 9, "item_branches");

    let buyback = encode_order_buyback(5);
    let eject = encode_order_eject_from_stash(5, 60);

    // Tick 3002: enter pause (`m_bGamePaused = true` on GameRules entity 1) and issue Buyback + EjectFromStash.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 1], Val::Bool(true))])],
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, buyback),
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, eject),
        ],
    });
    // Tick 3004: stay paused for one more tick so retain_pause_legal runs across paused ticks.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![],
        msgs: vec![],
    });
    // Tick 3006: resume game (`m_bGamePaused = false`) so pause-legal orders drain.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3006,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 1], Val::Bool(false))])],
        msgs: vec![],
    });

    let replay = convert_and_validate(demo.build());
    let has_buyback = replay
        .orders
        .iter()
        .any(|o| matches!(o.order, RecordedOrder::Seat(SeatOrder::Buyback)));
    let has_eject = replay.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Seat(SeatOrder::EjectFromStash { slot }) if slot == StashSlot::of::<9>()
        )
    });
    assert!(
        has_buyback && has_eject,
        "pause-legal SeatOrder::Buyback and SeatOrder::EjectFromStash must survive pause; got orders {:?}",
        replay.orders
    );
}

#[test]
fn riki_scepter_tricks_of_the_trade_ally_cast_preserves_target_unit() {
    let mut demo = SyntheticDemo::new(HERO_RIKI, HERO_LINA);
    demo.give_rad_ability(50, "riki_tricks_of_the_trade", 4);
    demo.give_rad_item(60, 0, "item_ultimate_scepter");
    // Allied Radiant hero (slot 1, entity index 12) standing near Riki.
    let ally_cls = demo.register_hero_class(HERO_ANTIMAGE);
    let mut ally = HeroSpec::new(12, ally_cls, TEAM_RADIANT, 2);
    ally.pos = (-6300.0, -6400.0);
    demo.extra_heroes.push(ally);
    demo.extra_pr_fields.extend([
        (vec![0, 2, 0], Val::I32(TEAM_RADIANT)),
        (vec![0, 2, 1], Val::I32(2)),
        (vec![1, 2, 0], Val::I32(HERO_ANTIMAGE.valve_id)),
        (vec![1, 2, 1], Val::U32(Handle::new(12, 1).raw())),
        (vec![1, 2, 2], Val::I32(1)),
        (vec![1, 2, 3], Val::I32(1)),
    ]);

    let cast = encode_order_cast_target(5, &[10], 50, 12);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, cast)],
    });

    let replay = convert_and_validate(demo.build());
    let cast_target = replay.orders.iter().find_map(|o| match o.order {
        RecordedOrder::Unit {
            order: Order::Cast { target, .. },
            ..
        } => Some(target),
        _ => None,
    });
    assert!(
        matches!(cast_target, Some(Target::Unit(id)) if id.index() == 12),
        "Scepter Riki CAST_TARGET Tricks of the Trade on ally must preserve Target::Unit(ally), got {cast_target:?}"
    );
}

#[test]
fn opposing_actor_pickup_rune_order_is_filtered_out() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.runes.push((40, (-6400.0, -6400.0), 5)); // Bounty rune near heroes

    // Radiant seat 0 sends PICKUP_RUNE while Dire hero (entity 11) is selected in `units`.
    let order = encode_order_pickup_rune(5, &[11], 40);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order)],
    });

    let replay = convert_and_validate(demo.build());
    let commands_enemy = replay.orders.iter().any(|o| {
        o.slot == SlotId::of::<0>()
            && matches!(
                o.order,
                RecordedOrder::Unit {
                    unit: Some(u),
                    order: Order::Take { .. },
                    ..
                } if u.index() == 11
            )
    });
    assert!(
        !commands_enemy,
        "opposing unit selected during PICKUP_RUNE must not emit an Order::Take commanding the enemy hero; got {:?}",
        replay.orders
    );
}

#[test]
fn ability_draft_clone_train_ability_learns_drafted_spell() {
    let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LINA);
    demo.game_mode = 18; // Ability Draft
    // Main hero (Axe, entity 10) drafted `lina_dragon_slave` (entity 50).
    demo.give_rad_ability(50, "lina_dragon_slave", 1);

    // Clone of Axe (entity 12, same team/owner) holds its own copy `lina_dragon_slave` (entity 51).
    let clone_ab_name = demo.add_entity_name("lina_dragon_slave");
    demo.abilities.push(AbilitySpec::new(51, clone_ab_name, 1));
    let mut clone = HeroSpec::new(12, 30, TEAM_RADIANT, 0);
    clone.pos = (-6400.0, -6500.0);
    clone.abilities.push(Handle::new(51, 1).raw());
    demo.extra_heroes.push(clone);

    // Player clicks TRAIN_ABILITY while clone (12) is selected, naming clone's ability entity (51).
    let train = encode_order_train_ability(5, 12, 51);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, train)],
    });

    let replay = convert_and_validate(demo.build());
    let learned = replay.orders.iter().any(|o| {
        o.slot == SlotId::of::<0>()
            && matches!(
                o.order,
                RecordedOrder::Unit {
                    unit: None,
                    order: Order::Learn { .. },
                    ..
                }
            )
    });
    assert!(
        learned,
        "Ability Draft TRAIN_ABILITY on a clone's drafted ability must emit Order::Learn; got {:?}",
        replay.orders
    );
}

#[test]
fn consume_moon_shard_emits_unit_targeted_self_use() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.give_rad_item(60, 0, "item_moon_shard");

    let consume = encode_order_consume_item(5, 10, 60, None);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, consume)],
    });

    let replay = convert_and_validate(demo.build());
    let use_target = replay.orders.iter().find_map(|o| match o.order {
        RecordedOrder::Unit {
            order: Order::Use { slot, target },
            ..
        } if slot == ItemSlot::of::<0>() => Some(target),
        _ => None,
    });
    let moon_def = dotaoss_core::ITEMS
        .iter()
        .find(|d| d.key == "item_moon_shard")
        .expect("Moon Shard def");
    let target = use_target.expect("CONSUME_ITEM on Moon Shard must emit Order::Use");
    assert!(
        dotaoss_core::item_aimed_right(moon_def, moon_def.aim.expect("aim"), &target),
        "CONSUME_ITEM on Moon Shard must produce a target satisfying item_aimed_right (Target::Unit(self)), got {target:?}"
    );
}

#[test]
fn interact_order_on_non_unit_shop_falls_back_to_entity_pos() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.shops.push((45, (-5000.0, -5200.0)));

    let interact = encode_order_interact(5, 10, 45);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, interact)],
    });

    let (replay, stats, _) = convert_and_validate_full(demo.build());
    let has_move = replay.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Move {
                    target: NavTarget::Pos(_)
                },
                ..
            }
        )
    });
    assert!(
        has_move && stats.orders.unmapped_total == 0,
        "INTERACT targeting a non-unit shop entity without explicit position must fall back to target_entity_pos like MOVE_TO_TARGET; orders={:?}, unmapped={:?}",
        replay.orders,
        stats.orders.unmapped_detail
    );
}

#[test]
fn spirit_bear_public_loot_gem_pickup_emits_item_taken() {
    let run = |item_key: &'static str| {
        let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_LINA);
        let item_name = demo.add_entity_name(item_key);
        demo.items.push(ItemSpec::new(60, item_name, u32::MAX));
        let item_h = Handle::new(60, 1).raw();
        demo.ground_items.push(GroundItemSpec {
            idx: 40,
            pos: (-6400.0, -6400.0),
            item_handle: item_h,
        });

        let bear_name = demo.add_unit_name("npc_dota_lone_druid_bear1");
        let mut bear = NpcSpec::new(25, CLS_SPIRIT_BEAR, TEAM_RADIANT, (-6400.0, -6400.0));
        bear.unit_name_idx = Some(bear_name);
        bear.owner_handle = Handle::new(10, 1).raw();
        bear.player_id = 0;
        demo.npcs.push(bear);

        // Tick 3002: loot leaves the ground and enters Spirit Bear's `m_hItems[0]` (`&[15, 0]`).
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![
                DeltaEnt::Delete(40),
                DeltaEnt::Update(25, vec![(&[15, 0], Val::U32(item_h))]),
            ],
            msgs: vec![],
        });

        convert_and_validate(demo.build())
    };

    // Gem of True Sight (`public_loot = true`, `InventoryCarrier`) picked up by Spirit Bear emits ItemTaken.
    let gem_replay = run("item_gem");
    assert!(
        gem_replay.snapshots[0]
            .loot
            .iter()
            .any(|l| l.item == ItemId::GEM_OF_TRUE_SIGHT),
        "sanity: tick 0 must show Gem of True Sight on ground"
    );
    let bear_gem = gem_replay.snapshots[1]
        .units
        .iter()
        .find(|u| u.id.index() == 25)
        .expect("Spirit Bear on tick 1");
    assert!(
        bear_gem.items[0]
            .as_ref()
            .is_some_and(|i| i.id == ItemId::GEM_OF_TRUE_SIGHT),
        "sanity: tick 1 Spirit Bear slot 0 must hold Gem of True Sight"
    );
    let gem_taken = gem_replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::ItemTaken {
                    item: ItemId::GEM_OF_TRUE_SIGHT,
                    by,
                    team: Team::Radiant,
                } if *by == SlotId::of::<0>()
            )
        });
    assert!(
        gem_taken,
        "Spirit Bear picking up public_loot Gem of True Sight must emit EventKind::ItemTaken; events={:?}",
        gem_replay.events
    );

    // Cheese (`public_loot = false` in dotaoss_core/dotaoss_sim) does not emit public ItemTaken.
    let cheese_replay = run("item_cheese");
    let cheese_taken = cheese_replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::ItemTaken {
                    item: ItemId::CHEESE,
                    ..
                }
            )
        });
    assert!(
        !cheese_taken,
        "non-public_loot Cheese must not emit EventKind::ItemTaken; events={:?}",
        cheese_replay.events
    );
}

#[test]
fn courier_public_loot_gem_pickup_decodes_zigzag_player_id_for_radiant_and_dire() {
    let run = |player_id: u32,
               team: i32,
               team_slot: i32,
               expected_slot: SlotId,
               expected_team: Team| {
        let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_LINA);
        let extra_cls = demo.register_hero_class(HERO_AXE);
        let mut extra_hero = HeroSpec::new(12, extra_cls, team, player_id);
        extra_hero.pos = (-6400.0, -6400.0);
        let extra_hero_h = Handle::new(12, 1).raw();
        demo.extra_heroes.push(extra_hero);

        let pid_u16 = player_id as u16;
        demo.extra_pr_fields.extend([
            (vec![0, pid_u16, 0], Val::I32(team)),
            (vec![0, pid_u16, 1], Val::I32(2)),
            (vec![1, pid_u16, 0], Val::I32(HERO_AXE.valve_id)),
            (vec![1, pid_u16, 1], Val::U32(extra_hero_h)),
            (vec![1, pid_u16, 2], Val::I32(team_slot)),
            (vec![1, pid_u16, 3], Val::I32(1)),
            (vec![1, pid_u16, 4], Val::I32(0)),
        ]);
        // Also populate Radiant player 4 (team_slot=4) so an undecoded zigzag read
        // of player_id=2 (raw 4) would visibly misattribute to SlotId(4) instead of SlotId(2).
        if player_id == 2 {
            let decoy_cls = demo.register_hero_class(HERO_ANTIMAGE);
            let mut decoy = HeroSpec::new(13, decoy_cls, TEAM_RADIANT, 4);
            decoy.pos = (-5000.0, -5000.0);
            let decoy_h = Handle::new(13, 1).raw();
            demo.extra_heroes.push(decoy);
            demo.extra_pr_fields.extend([
                (vec![0, 4, 0], Val::I32(TEAM_RADIANT)),
                (vec![0, 4, 1], Val::I32(2)),
                (vec![1, 4, 0], Val::I32(HERO_ANTIMAGE.valve_id)),
                (vec![1, 4, 1], Val::U32(decoy_h)),
                (vec![1, 4, 2], Val::I32(4)),
                (vec![1, 4, 3], Val::I32(1)),
                (vec![1, 4, 4], Val::I32(0)),
            ]);
        }

        let gem_name = demo.add_entity_name("item_gem");
        demo.items.push(ItemSpec::new(60, gem_name, u32::MAX));
        let gem_h = Handle::new(60, 1).raw();
        demo.ground_items.push(GroundItemSpec {
            idx: 40,
            pos: (-6400.0, -6400.0),
            item_handle: gem_h,
        });

        // Courier leaves m_hOwnerEntity invalid (like real couriers owned by PlayerController),
        // relying on zigzag-encoded `m_nPlayerOwnerID` (`player_id << 1`).
        let mut courier = NpcSpec::new(25, CLS_COURIER, team, (-6400.0, -6400.0));
        courier.owner_handle = 0x00FF_FFFF;
        courier.player_id = player_id;
        demo.npcs.push(courier);

        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![
                DeltaEnt::Delete(40),
                DeltaEnt::Update(25, vec![(&[15, 0], Val::U32(gem_h))]),
            ],
            msgs: vec![],
        });

        let replay = convert_and_validate(demo.build());
        let taken: Vec<_> = replay
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .filter_map(|ev| match *ev {
                EventKind::ItemTaken {
                    item: ItemId::GEM_OF_TRUE_SIGHT,
                    by,
                    team,
                } => Some((by, team)),
                _ => None,
            })
            .collect();
        assert_eq!(
            taken,
            vec![(expected_slot, expected_team)],
            "courier owned by player_id={player_id} must attribute ItemTaken to ({expected_slot:?}, {expected_team:?}), got {taken:?}"
        );
    };

    // Player 2 (Radiant team_slot 2 -> SlotId(2)) and Player 6 (Dire team_slot 1 -> SlotId(6)).
    run(2, TEAM_RADIANT, 2, SlotId::of::<2>(), Team::Radiant);
    run(6, TEAM_DIRE, 1, SlotId::of::<6>(), Team::Dire);
}

#[test]
#[cfg(feature = "viewer")]
fn transferred_linkens_sphere_proc_on_spirit_bear_emits_item_proc() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_LINA);
    let bear_name = demo.add_unit_name("npc_dota_lone_druid_bear1");
    let mut bear = NpcSpec::new(25, CLS_SPIRIT_BEAR, TEAM_RADIANT, (-6400.0, -6400.0));
    bear.unit_name_idx = Some(bear_name);
    bear.owner_handle = Handle::new(10, 1).raw();
    bear.player_id = 0;
    demo.npcs.push(bear);

    let bear_h = Handle::new(25, 1).raw();
    let sphere_mod = demo.add_modifier_name("modifier_item_sphere_target");
    let mut m = ModSpec::new(bear_h, 0, sphere_mod);
    m.caster_handle = Some(Handle::new(10, 1).raw());
    demo.modifiers.push(m);

    // Tick 3002: transferred Linken's Sphere blocks a spell on Spirit Bear (`immunity_sphere.vpcf`
    // particle fires while `modifier_item_sphere_target` is removed from ActiveModifiers).
    let particle =
        encode_particle_create_on_entity(77, "particles/items_fx/immunity_sphere.vpcf", bear_h);
    let removed_blob = encode_modifier_removed(bear_h, 0, 1);
    let remove_mod = update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&removed_blob))]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            (SVC_UPDATE_STRING_TABLE, remove_mod),
            (DOTA_UM_PARTICLE_MANAGER, particle),
        ],
    });

    let replay = convert_and_validate(demo.build());
    let bear_t0 = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 25)
        .expect("Spirit Bear on tick 0");
    assert!(
        bear_t0
            .effects
            .iter()
            .any(|e| e.id == EffectId::SPHERE_TARGET),
        "sanity: tick 0 Spirit Bear must wear SPHERE_TARGET"
    );
    let bear_t1 = replay.snapshots[1]
        .units
        .iter()
        .find(|u| u.id.index() == 25)
        .expect("Spirit Bear on tick 1");
    assert!(
        !bear_t1
            .effects
            .iter()
            .any(|e| e.id == EffectId::SPHERE_TARGET),
        "sanity: tick 1 Spirit Bear must have consumed SPHERE_TARGET"
    );
    let has_proc = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::Proc {
                    inflictor: dotaoss_proto::Inflictor::Item(ItemId::LINKENS_SPHERE),
                    carrier: Some(c),
                    ..
                } if c.index() == 25
            )
        });
    assert!(
        has_proc,
        "transferred Linken's Sphere blocking a spell on Spirit Bear must emit EventKind::ItemProc; events={:?}",
        replay.events
    );
}
