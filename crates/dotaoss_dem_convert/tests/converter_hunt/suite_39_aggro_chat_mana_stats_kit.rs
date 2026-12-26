//! converter RED parity tests (aggro on wards, zero-cost mana settlement, pre-match chat
//! drain, debuff-immune ethereal MR suppression, allied missing-hero chat wheel filter, OD
//! Equilibrium post-fold move speed, Ability Draft contextual sub-ability swaps, destroyed ground
//! public loot events, Invoker pre-choice Scepter activation, and planted TempTree move orders).

use crate::support::{
    ABILITY_HIDDEN, AbilitySpec, CLS_SPIRIT_BEAR, CLS_TEMP_TREE, DOTA_UM_CHAT_EVENT,
    DOTA_UM_CHAT_MESSAGE, DOTA_UM_CHAT_WHEEL, DOTA_UM_SPECTATOR_UNIT_ORDERS, DeltaEnt, ExtraTick,
    GroundItemSpec, HERO_ANTIMAGE, HERO_INVOKER, HERO_LINA, HERO_LONE_DRUID,
    HERO_OBSIDIAN_DESTROYER, HERO_SNAPFIRE, HERO_WEAVER, ItemSpec, ModSpec, NpcSpec, SyntheticDemo,
    TEAM_DIRE, TEAM_RADIANT, Val, convert_and_validate, encode_chat_event, encode_chat_message,
    encode_chat_wheel, encode_order_move_target, s2_pos,
};
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, Body, EventKind, Fixed, HeroId, ItemId, NavTarget, Order, RecordedOrder, RuneKind,
    Team, TeamCall, UnitActionPhase, UnitKind, UnitView, WorldView,
};

fn find_hero(snapshots: &[WorldView], idx: usize, hero: HeroId) -> &UnitView {
    snapshots[idx]
        .units
        .iter()
        .find(|u| u.hero == Some(hero))
        .unwrap_or_else(|| panic!("hero {hero:?} missing in snapshot {idx}"))
}

// ============================================================================
// DC-398: Hero attack windup facing an enemy Observer Ward projects aggro target and swing
// ============================================================================

/// `dotaoss_world/src/game/project.rs:662` projects `AggroView::target` and `swing` when a hero
/// winds up an attack against an enemy Observer Ward (`UnitKind::Ward`).
/// `convert/aggro.rs:396` (`nearest_faced`) explicitly filters `other.kind != UnitKind::Ward`,
/// dropping both `target` and `swing` when a hero attacks an enemy ward.
#[test]
#[ignore = "pv3 RED: aggro::nearest_faced excludes UnitKind::Ward, leaving AggroView::target and swing None when a hero winds up an attack facing an enemy Observer Ward"]
fn hero_attack_windup_facing_enemy_observer_ward_sets_aggro_target_and_swing() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    // Keep enemy hero far out of reach so only the enemy Observer Ward is attackable.
    demo.dire_hero.pos = (5000.0, 5000.0);

    let obs_cls = demo.register_npc_class("CDOTA_NPC_Observer_Ward");
    let ward_idx = 60u32;
    let mut ward = NpcSpec::new(ward_idx, obs_cls, TEAM_DIRE, (100.0, 0.0));
    ward.hp = 200;
    ward.max_hp = 200;
    demo.npcs.push(ward);
    // Reveal the enemy Observer Ward to Radiant via True Sight so it is attackable.
    let truesight_mod = demo.add_modifier_name("modifier_truesight");
    let mut ts = ModSpec::new(Handle::new(ward_idx, 1).raw(), 0, truesight_mod);
    ts.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    ts.aura = true;
    ts.aura_owner = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    ts.duration = -1.0;
    demo.modifiers.push(ts);

    // Tick 1: Radiant Anti-Mage enters attack windup (`m_NetworkActivity = 1503`) facing East.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            vec![(&[21], Val::I32(1503))],
        )],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    assert!(decoded.snapshots.len() >= 2, "expected windup snapshot");
    let snap = &decoded.snapshots[1];
    let am = find_hero(&decoded.snapshots, 1, HeroId::ANTIMAGE);
    let ward_unit = snap
        .units
        .iter()
        .find(|u| u.id.index() == ward_idx)
        .expect("Dire Observer Ward must be projected");

    assert_eq!(
        ward_unit.kind,
        UnitKind::Ward,
        "sanity control: enemy ward must classify as UnitKind::Ward"
    );
    assert!(
        ward_unit.seen_by.is_some_and(|seen| seen.radiant),
        "sanity control: enemy ward must be visible to Radiant"
    );
    assert_eq!(
        am.action_phase().map(|p| p.phase),
        Some(UnitActionPhase::AttackWindup),
        "sanity control: Anti-Mage must be in AttackWindup"
    );

    let am_aggro = snap
        .aggro
        .iter()
        .find(|a| a.unit == am.id)
        .expect("Anti-Mage must emit an AggroView while winding up on the enemy ward");
    assert_eq!(
        am_aggro.target,
        Some(ward_unit.id),
        "AggroView::target must resolve to the faced enemy Observer Ward, got {am_aggro:?}"
    );
    assert!(
        am_aggro.swing.is_some(),
        "AggroView::swing must be populated while winding up on the enemy Observer Ward"
    );
}

// ============================================================================
// DC-399: Zero-cost rank-3 Time Lapse overwrites stale non-zero Source 2 mana cost
// ============================================================================

/// `dotaoss_core` gives Weaver `TIME_LAPSE` mana costs `[150, 75, 0]`, so rank 3 costs `0` mana.
/// `convert/mana_costs.rs:356` (`own_cost`) returns `None` whenever `cost <= 0`, causing
/// `settle_ability` to skip overwriting a stale non-zero Source 2 `m_iManaCost` (e.g. `75`).
#[test]
#[ignore = "pv3 RED: mana_costs::own_cost returns None when cost <= 0, leaving stale non-zero Source 2 m_iManaCost on zero-cost abilities like rank-3 Weaver Time Lapse"]
fn rank_three_weaver_time_lapse_clears_stale_nonzero_source2_mana_cost() {
    let mut demo = SyntheticDemo::new(HERO_WEAVER, HERO_LINA);
    demo.rad_hero.level = 18;

    let shukuchi_name = demo.add_entity_name("weaver_shukuchi");
    let mut shukuchi = AbilitySpec::new(40, shukuchi_name, 2);
    shukuchi.mana_cost = 99; // stale S2 value; table cost at level 2 is 65
    demo.abilities.push(shukuchi);
    demo.rad_hero.abilities.push(Handle::new(40, 1).raw());

    let lapse_name = demo.add_entity_name("weaver_time_lapse");
    let mut lapse = AbilitySpec::new(41, lapse_name, 3);
    lapse.mana_cost = 75; // stale rank-2 S2 value; rank-3 table cost is 0
    demo.abilities.push(lapse);
    demo.rad_hero.abilities.push(Handle::new(41, 1).raw());

    let decoded = convert_and_validate(demo.build());
    let weaver = find_hero(&decoded.snapshots, 0, HeroId::WEAVER);

    let shukuchi_view = weaver
        .abilities
        .iter()
        .find(|ab| ab.id == AbilityId::SHUKUCHI)
        .expect("Weaver Shukuchi must be projected");
    let expected_shukuchi = dotaoss_core::ability_mana_cost(AbilityId::SHUKUCHI, 2);
    assert_eq!(
        shukuchi_view.mana_cost(),
        Some(expected_shukuchi),
        "sanity control: ManaCosts::settle must overwrite stale non-zero Shukuchi cost"
    );

    let lapse_view = weaver
        .abilities
        .iter()
        .find(|ab| ab.id == AbilityId::TIME_LAPSE)
        .expect("Weaver Time Lapse must be projected");
    assert_eq!(
        lapse_view.level,
        Some(3),
        "sanity control: Time Lapse must be rank 3"
    );
    assert_eq!(
        dotaoss_core::ability_mana_cost(AbilityId::TIME_LAPSE, 3),
        0,
        "sanity control: rank-3 Time Lapse table cost is 0"
    );
    assert_eq!(
        lapse_view.mana_cost(),
        Some(0),
        "rank-3 Time Lapse must settle mana_cost to Some(0) instead of keeping stale Some(75)"
    );
}

// ============================================================================
// DC-400: Pre-match chat messages are discarded and do not leak onto PRE_GAME tick 0
// ============================================================================

/// Every non-playable early return in `Converter::on_tick_end` (`convert.rs:3154`) clears
/// `source_events`, `rune_pickups`, `pings`, `combat_log_buf`, and `orders`, but omits
/// `self.said.clear()`, leaking pre-match `ChatMessage` lines onto the first playable tick.
#[test]
#[ignore = "pv3 RED: Converter::on_tick_end omits self.said.clear() on non-playable pre-match early returns, leaking HERO_SELECTION chat messages onto the first playable PRE_GAME tick"]
fn pre_match_chat_messages_do_not_leak_onto_first_playable_tick() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.initial_game_state = 2; // DOTA_STATE_HERO_SELECTION (pre-match)
    demo.base_server_tick = 2400;
    demo.game_start_time = 90.0;

    // Tick 1 (still HERO_SELECTION): player 0 sends a pre-match All-chat message.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 2402,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_CHAT_MESSAGE,
            encode_chat_message(0, 11, "glhf from draft"),
        )],
    });

    // Tick 2: transition into playable PRE_GAME (`m_nGameState = 4`) on entity 1 (`CDOTAGamerulesProxy`).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 2700,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 0], Val::I32(4))])],
        msgs: Vec::new(),
    });

    // Tick 3: send an actual in-game chat message to prove ChatMessage decoding works end-to-end.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 2704,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_CHAT_MESSAGE,
            encode_chat_message(0, 11, "playable hello"),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        !decoded.snapshots.is_empty(),
        "sanity control: playable PRE_GAME snapshots must be emitted"
    );
    let texts: Vec<&str> = decoded
        .heard
        .iter()
        .filter_map(|h| match &h.line.body {
            Body::Text(s) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        texts.contains(&"playable hello"),
        "sanity control: playable-tick chat message must be emitted, got {texts:?}"
    );
    assert!(
        !texts.contains(&"glhf from draft"),
        "pre-match HERO_SELECTION chat message must not leak into playable Heard records, got {texts:?}"
    );
}

// ============================================================================
// DC-401: Spirit Bear rune denial attributes EventKind::RuneDenied::unit to Spirit Bear
// ============================================================================

/// `dotaoss_world/src/game/systems/target.rs:351` & `handling.rs:526` allow Spirit Bear (and
/// other owned attackable units) to deny runes and emit `EventKind::RuneDenied { unit: wire_id(unit), .. }`
/// for the denying unit. `convert/source_events.rs:274, 286` matches the rune denial site using
/// owned non-primary unit positions but hardcodes `EventKind::RuneDenied::unit` to the seat's
/// primary hero (`p.unit`), even when the hero is thousands of units away.
#[test]
#[ignore = "pv3 RED: source_events::project_objective_chats hardcodes EventKind::RuneDenied::unit to the primary hero p.unit instead of the owned unit (Spirit Bear) that denied the rune"]
fn spirit_bear_rune_denial_attributes_rune_denied_to_spirit_bear() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_LINA);
    // Primary Lone Druid stands far away at (-4000, -4000); Spirit Bear stands right on the rune.
    demo.rad_hero.pos = (-4000.0, -4000.0);
    demo.dire_hero.pos = (4000.0, 4000.0);

    let bear_idx = 55u32;
    let mut bear = NpcSpec::new(bear_idx, CLS_SPIRIT_BEAR, TEAM_RADIANT, (-1600.0, 1100.0));
    bear.owner_handle = Handle::new(demo.rad_hero.idx, 1).raw();
    bear.player_id = 0;
    demo.npcs.push(bear);

    let rune_idx = 56u32;
    // Rune type 1 = Haste at (-1600, 1100), right next to Spirit Bear and 5,600u from Lone Druid.
    demo.runes.push((rune_idx, (-1600.0, 1100.0), 1));

    // Tick 1: Spirit Bear denies the Haste rune (`CHAT_MESSAGE_RUNE_DENY = 114`, value = 1 Haste, pid = 0).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Delete(rune_idx)],
        msgs: vec![(DOTA_UM_CHAT_EVENT, encode_chat_event(114, 1, 0))],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots[0]
            .runes
            .iter()
            .any(|r| r.kind == RuneKind::Haste),
        "sanity control: Haste rune must be present on tick 0"
    );
    let bear_id = decoded.snapshots[1]
        .units
        .iter()
        .find(|u| u.id.index() == bear_idx)
        .expect("Spirit Bear must be present on tick 1")
        .id;
    let druid_id = find_hero(&decoded.snapshots, 1, HeroId::LONE_DRUID).id;

    let denied_units: Vec<dotaoss_proto::EntityId> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|e| match *e {
            EventKind::RuneDenied {
                unit,
                kind: RuneKind::Haste,
                ..
            } => Some(unit),
            _ => None,
        })
        .collect();
    assert_eq!(
        denied_units.len(),
        1,
        "sanity control: exactly one Haste RuneDenied event must be emitted, got {denied_units:?}"
    );
    assert_eq!(
        denied_units[0], bear_id,
        "Spirit Bear denying a Haste rune must attribute EventKind::RuneDenied::unit to Spirit Bear ({bear_id:?}), not primary Lone Druid ({druid_id:?})"
    );
}

// ============================================================================
// DC-402: ChatWheel Missing hero call must ignore allied heroes
// ============================================================================

/// `dotaoss_world/src/chat.rs:225` restricts `TeamCall::Missing { hero: Some(hero), .. }` to
/// opposing-team heroes (`seat.team != team`). `convert.rs:3672` (`project_said`) looks up
/// `self.last_seen` without checking that the named hero belongs to the opposing team, emitting
/// `TeamCall::Missing` for allied heroes as well.
#[test]
#[ignore = "pv3 RED: Converter::project_said emits TeamCall::Missing for allied heroes recorded in last_seen without checking seat.team != speaker_team"]
fn chat_wheel_missing_hero_ignores_allied_heroes() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    // Both heroes visible to each other on tick 0 so `remember_sightings` records both in `last_seen`.
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (300.0, 0.0);

    // Tick 1: Radiant player 0 sends ChatWheel 71 (Missing) for enemy Lina (valve_id=25) and
    // for allied Radiant Anti-Mage (valve_id=1).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![
            (
                DOTA_UM_CHAT_WHEEL,
                encode_chat_wheel(71, 0, Some(HERO_LINA.valve_id)),
            ),
            (
                DOTA_UM_CHAT_WHEEL,
                encode_chat_wheel(71, 0, Some(HERO_ANTIMAGE.valve_id)),
            ),
        ],
    });

    let decoded = convert_and_validate(demo.build());
    let missing_heroes: Vec<HeroId> = decoded
        .heard
        .iter()
        .filter_map(|h| match h.line.body {
            Body::Call(TeamCall::Missing {
                hero: Some(hero), ..
            }) => Some(hero),
            _ => None,
        })
        .collect();

    assert!(
        missing_heroes.contains(&HeroId::LINA),
        "sanity control: ChatWheel Missing for opposing Dire Lina must be emitted, got {missing_heroes:?}"
    );
    assert!(
        !missing_heroes.contains(&HeroId::ANTIMAGE),
        "ChatWheel Missing must ignore allied Radiant Anti-Mage, got {missing_heroes:?}"
    );
}

// ============================================================================
// DC-403: OD Equilibrium mana-to-MS bonus applies post-fold, unaffected by percentage slows
// ============================================================================

/// `dotaoss_world/src/game/systems/stats/mod.rs:2195` applies Outworld Destroyer's `EQUILIBRIUM`
/// (`mana_as_ms`) after `settle_movement_speed()`, so percentage slows do not reduce it.
/// `derived_stats.rs:500` adds it to pre-fold `self.attribute_pace`, causing movement slows to
/// scale down Equilibrium's movement speed bonus.
#[test]
#[ignore = "pv3 RED: derived_stats::apply_passives adds OD Equilibrium mana_as_ms into pre-fold attribute_pace instead of post-fold MoveFold::post_flat, causing slows to reduce the bonus MS"]
fn od_equilibrium_mana_move_speed_is_unaffected_by_percentage_slow() {
    let run_od = |current_mana: f32, slowed: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_OBSIDIAN_DESTROYER, HERO_LINA);
        demo.rad_hero.level = 15;
        demo.rad_hero.mana = (current_mana, 5000.0);
        demo.give_rad_ability(40, "obsidian_destroyer_equilibrium", 4);
        demo.give_rad_ability(41, "special_bonus_unique_outworld_devourer_3", 1);

        if slowed {
            let od_h = Handle::new(demo.rad_hero.idx, 1).raw();
            let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
            let nova_mod = demo.add_modifier_name("modifier_crystal_maiden_crystal_nova");
            let mut m = ModSpec::new(od_h, 0, nova_mod);
            m.caster_handle = Some(dire_h);
            m.ability_level = 4; // -50% MS slow
            m.creation_time = 95.0;
            m.duration = 5.0;
            demo.modifiers.push(m);
        }

        let decoded = convert_and_validate(demo.build());
        find_hero(&decoded.snapshots, 0, HeroId::OBSIDIAN_DESTROYER).move_speed
    };

    let unslowed_zero = run_od(0.0, false);
    let unslowed_full = run_od(5000.0, false);
    let unslowed_gain = unslowed_full - unslowed_zero;
    // 5000 mana * 0.8% = +40 MS
    assert_eq!(
        unslowed_gain,
        Fixed::from_int(40),
        "sanity control: unslowed OD Equilibrium talent at 5000 mana must add +40 MS (got {unslowed_gain:?})"
    );

    let slowed_zero = run_od(0.0, true);
    let slowed_full = run_od(5000.0, true);
    assert!(
        slowed_zero < unslowed_zero,
        "sanity control: Crystal Nova must slow OD ({slowed_zero:?} vs {unslowed_zero:?})"
    );
    let slowed_gain = slowed_full - slowed_zero;
    assert_eq!(
        slowed_gain, unslowed_gain,
        "post-fold OD Equilibrium MS bonus must remain +40 MS under a percentage slow, got {slowed_gain:?} (slowed_zero={slowed_zero:?}, slowed_full={slowed_full:?})"
    );
}

// ============================================================================
// DC-404: Ability Draft Gobble Up swaps Spit Creep onto its parent HUD slot
// ============================================================================

/// `dotaoss_world/src/game/ability_draft.rs:1417` & `project.rs:3445, 3457` contextually swap
/// Ability Draft sub-abilities (`SPIT_CREEP` -> `GOBBLE_UP`, `TIME_WALK_REVERSE` -> `TIME_WALK`,
/// `JETPACK_TOGGLE` -> `JETPACK`) onto their parent button slot. `kit.rs:922`
/// (`hidden_sub_ability_parent`) omits all three, shifting the Ability Draft HUD bar when the
/// parent is hidden and the sub-ability becomes active.
#[test]
#[ignore = "pv3 RED: kit::hidden_sub_ability_parent omits SPIT_CREEP, TIME_WALK_REVERSE, and JETPACK_TOGGLE, shifting the Ability Draft ability bar instead of swapping onto the parent slot"]
fn ability_draft_spit_creep_swaps_onto_gobble_up_parent_slot() {
    let mut demo = SyntheticDemo::new(HERO_SNAPFIRE, HERO_LINA);
    demo.game_mode = 18; // DOTA_GAMEMODE_ABILITY_DRAFT

    // Tick 0 (at rest): Jetpack sits before Blink/Mana Void/Gobble Up, with Jetpack Toggle and
    // Spit Creep hidden off the bar.
    let jetpack_idx = 40u32;
    let blink_idx = 41u32;
    let void_idx = 42u32;
    let gobble_idx = 43u32;
    let jetpack_toggle_idx = 44u32;
    let spit_idx = 45u32;
    demo.give_rad_ability(jetpack_idx, "rattletrap_jetpack", 1);
    demo.give_rad_ability(blink_idx, "antimage_blink", 1);
    demo.give_rad_ability(void_idx, "antimage_mana_void", 1);
    demo.give_rad_ability(gobble_idx, "snapfire_gobble_up", 1);
    demo.give_rad_hidden_ability(jetpack_toggle_idx, "rattletrap_jetpack_toggle", 1);
    demo.give_rad_hidden_ability(spit_idx, "snapfire_spit_creep", 1);

    // Tick 1: Source 2 hides Jetpack & Gobble Up and reveals Jetpack Toggle & Spit Creep.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(jetpack_idx, vec![(ABILITY_HIDDEN, Val::Bool(true))]),
            DeltaEnt::Update(jetpack_toggle_idx, vec![(ABILITY_HIDDEN, Val::Bool(false))]),
            DeltaEnt::Update(gobble_idx, vec![(ABILITY_HIDDEN, Val::Bool(true))]),
            DeltaEnt::Update(spit_idx, vec![(ABILITY_HIDDEN, Val::Bool(false))]),
        ],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    assert!(decoded.snapshots.len() >= 2, "expected post-swap tick");

    let ids_tick0: Vec<AbilityId> = find_hero(&decoded.snapshots, 0, HeroId::SNAPFIRE)
        .abilities
        .iter()
        .map(|a| a.id)
        .collect();
    let jetpack_slot = ids_tick0
        .iter()
        .position(|&id| id == AbilityId::JETPACK)
        .unwrap_or_else(|| {
            panic!("sanity control: Jetpack must be visible at rest, got {ids_tick0:?}")
        });
    let gobble_slot = ids_tick0
        .iter()
        .position(|&id| id == AbilityId::GOBBLE_UP)
        .unwrap_or_else(|| {
            panic!("sanity control: Gobble Up must be visible at rest, got {ids_tick0:?}")
        });

    let ids_tick1: Vec<AbilityId> = find_hero(&decoded.snapshots, 1, HeroId::SNAPFIRE)
        .abilities
        .iter()
        .map(|a| a.id)
        .collect();
    assert_eq!(
        ids_tick1.get(jetpack_slot).copied(),
        Some(AbilityId::JETPACK_TOGGLE),
        "active Jetpack Toggle must swap onto Jetpack's slot {jetpack_slot} instead of shifting the bar, got {ids_tick1:?}"
    );
    assert_eq!(
        ids_tick1.get(gobble_slot).copied(),
        Some(AbilityId::SPIT_CREEP),
        "active Spit Creep must swap onto Gobble Up's slot {gobble_slot} instead of shifting the bar, got {ids_tick1:?}"
    );
}

// ============================================================================
// DC-405: Destroyed ground public loot (Cheese) emits EventKind::ItemDestroyed
// ============================================================================

/// `dotaoss_world/src/game/systems/fight.rs:475-491` emits `EventKind::ItemDestroyed` whenever any
/// `public_loot` item (`Aegis`, `Cheese`, `Refresher Shard`, `Roshan's Banner`) is destroyed on the
/// ground. `convert/source_events.rs:509` (`GroundPickups::step`) only emits `ItemDestroyed` for
/// `DENIED_AEGIS`, silently dropping destroyed ground `Cheese` after 3 ticks.
#[test]
#[ignore = "pv3 RED: GroundPickups::step silently expires destroyed ground public_loot items like Cheese after 3 ticks without emitting EventKind::ItemDestroyed"]
fn destroyed_ground_cheese_emits_item_destroyed_event() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let cheese_item_idx = 60u32;
    let cheese_phys_idx = 61u32;
    let cheese_name = demo.add_entity_name("item_cheese");
    demo.items
        .push(ItemSpec::new(cheese_item_idx, cheese_name, 0));
    demo.ground_items.push(GroundItemSpec {
        idx: cheese_phys_idx,
        pos: (120.0, 0.0),
        item_handle: Handle::new(cheese_item_idx, 1).raw(),
    });

    // Tick 1: ground Cheese is destroyed (both physical wrapper and item entity deleted; nobody picks it up).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Delete(cheese_phys_idx),
            DeltaEnt::Delete(cheese_item_idx),
        ],
        msgs: Vec::new(),
    });
    // Advance past GroundPickups::gone's 3-tick pickup grace window.
    for tick in [3004, 3006, 3008, 3010, 3012] {
        demo.extra_ticks.push(ExtraTick {
            server_tick: tick,
            ops: Vec::new(),
            msgs: Vec::new(),
        });
    }

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots[0]
            .loot
            .iter()
            .any(|l| l.item == ItemId::CHEESE),
        "sanity control: Cheese must be present in tick 0 WorldView::loot"
    );
    assert!(
        decoded.snapshots[1..]
            .iter()
            .all(|s| s.loot.iter().all(|l| l.item != ItemId::CHEESE)),
        "sanity control: Cheese must be gone from tick 1+ WorldView::loot"
    );
    let all_events: Vec<&EventKind> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .collect();
    assert!(
        !all_events.iter().any(|e| matches!(
            e,
            EventKind::ItemTaken {
                item: ItemId::CHEESE,
                ..
            }
        )),
        "sanity control: destroyed Cheese must not emit ItemTaken"
    );
    assert!(
        all_events.iter().any(|e| matches!(
            e,
            EventKind::ItemDestroyed {
                item: ItemId::CHEESE,
                ..
            }
        )),
        "destroying ground Cheese must emit EventKind::ItemDestroyed {{ item: ItemId::CHEESE, .. }}, got {all_events:?}"
    );
}

// ============================================================================
// DC-406: Invoker scepter_active stays false while awaiting numbered Scepter choice
// ============================================================================

/// `dotaoss_world/src/game/systems/gear.rs:792` & `invoker.rs:332` define `has_scepter` as
/// `holds_scepter && !awaits_upgrade_choice`: until Invoker selects a numbered Scepter orb option
/// (`upgrades.scepter_option > 0`), `PlayerView::scepter_active` must be `Some(false)`.
/// `convert/tick_passes.rs:3282, 3345` emits `Some(true)` directly from `mod_flags.scepter_active`.
#[test]
#[ignore = "pv3 RED: build_players_and_slot_stats emits PlayerView::scepter_active = Some(true) for Invoker holding Aghanim's Scepter before choosing a numbered Scepter option (scepter_option == 0)"]
fn invoker_scepter_active_is_false_before_scepter_option_is_chosen() {
    let mut demo = SyntheticDemo::new(HERO_INVOKER, HERO_LINA);
    demo.rad_hero.level = 12;
    demo.rad_hero.total_ability_points = Some(12);
    demo.rad_hero.ability_points = 0;

    demo.give_rad_ability(40, "invoker_quas", 4);
    demo.give_rad_ability(41, "invoker_wex", 4);
    demo.give_rad_ability(42, "invoker_exort", 4);
    demo.give_rad_ability(43, "invoker_invoke", 1);
    let scepter_h = demo.give_rad_item(44, 0, "item_ultimate_scepter");

    // Source 2 grants modifier_item_ultimate_scepter immediately on equipping the Scepter, before
    // any orb receives the free +1 level from choosing a numbered Scepter option.
    let invoker_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let scepter_mod = demo.add_modifier_name("modifier_item_ultimate_scepter");
    let mut m = ModSpec::new(invoker_h, 0, scepter_mod);
    m.ability_handle = Some(scepter_h);
    m.caster_handle = Some(invoker_h);
    m.duration = -1.0;
    demo.modifiers.push(m);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("expected Invoker snapshot");
    let invoker_unit = find_hero(
        &decoded.snapshots,
        decoded.snapshots.len() - 1,
        HeroId::INVOKER,
    );
    assert!(
        invoker_unit
            .items
            .iter()
            .flatten()
            .any(|it| it.id == dotaoss_core::SCEPTER_ITEM),
        "sanity control: Invoker must carry Aghanim's Scepter"
    );
    let player = snap
        .players
        .iter()
        .find(|p| p.team == Team::Radiant && p.hero == HeroId::INVOKER)
        .expect("Invoker PlayerView must exist");
    assert_eq!(
        player.upgrades().map(|u| u.scepter_option),
        Some(0),
        "sanity control: Invoker has not yet chosen a numbered Scepter option"
    );
    assert_eq!(
        player.scepter_active(),
        Some(false),
        "Invoker awaiting Scepter option choice (scepter_option == 0) must report scepter_active = Some(false), got {:?}",
        player.scepter_active()
    );
}

// ============================================================================
// DC-407: MoveToTarget on planted CDOTA_TempTree falls back to Pos, not phantom Unit
// ============================================================================

/// `convert.rs:2774` (`decode_order`) excludes `Ignore | PlayerController | PointVision` (and
/// non-combat `Additive`) when minting `EntityId`s for order targets, but lets `ClassKind::TempTree`
/// fall through `_ => true`. Right-clicking a planted `CDOTA_TempTree` therefore mints a phantom
/// `EntityId` and emits `Order::Move { target: NavTarget::Unit(phantom) }` (referencing no unit,
/// loot, or rune in `WorldView`) instead of falling back to `NavTarget::Pos(tree_pos)`.
#[test]
#[ignore = "pv3 RED: Converter::decode_order mints a phantom EntityId for ClassKind::TempTree, emitting Order::Move(NavTarget::Unit) instead of falling back to NavTarget::Pos"]
fn move_to_target_on_planted_temp_tree_emits_position_not_phantom_unit() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let tree_idx = 60u32;
    let (cx, cy, vx, vy) = s2_pos(300.0, 200.0);
    let tree_fields = vec![
        (&[0][..], Val::Bool(true)),
        (&[0, 0][..], Val::U32(cx)),
        (&[0, 1][..], Val::U32(cy)),
        (&[0, 2][..], Val::F32(vx)),
        (&[0, 3][..], Val::F32(vy)),
    ];

    // Tick 1: plant a temporary Iron Branch tree at (300, 200).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Create(tree_idx, CLS_TEMP_TREE, tree_fields)],
        msgs: Vec::new(),
    });
    // Tick 2: Radiant player 0 (controller entity index 5) issues MOVE_TO_TARGET on the TempTree.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_move_target(5, demo.rad_hero.idx as i32, tree_idx as i32),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded
            .snapshots
            .iter()
            .any(|s| !s.planted_trees.is_empty()),
        "sanity control: planted CDOTA_TempTree must appear in WorldView::planted_trees"
    );
    assert!(
        decoded.snapshots.iter().all(|s| {
            s.units.iter().all(|u| u.id.index() != tree_idx)
                && s.loot.iter().all(|l| l.id.index() != tree_idx)
                && s.runes.iter().all(|r| r.id.index() != tree_idx)
        }),
        "sanity control: CDOTA_TempTree entity index must never appear as a Unit, Loot, or Rune EntityId"
    );

    let move_orders: Vec<NavTarget> = decoded
        .orders
        .iter()
        .filter_map(|so| match so.order {
            RecordedOrder::Unit {
                order: Order::Move { target },
                ..
            } => Some(target),
            _ => None,
        })
        .collect();
    assert!(
        !move_orders.is_empty(),
        "sanity control: MOVE_TO_TARGET on planted tree must emit an Order::Move"
    );
    assert!(
        move_orders.iter().all(|t| matches!(t, NavTarget::Pos(_))),
        "MOVE_TO_TARGET on a planted CDOTA_TempTree must fall back to NavTarget::Pos, not a phantom NavTarget::Unit; got {move_orders:?}"
    );
}
