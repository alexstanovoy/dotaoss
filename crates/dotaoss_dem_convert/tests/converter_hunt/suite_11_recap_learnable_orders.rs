//! converter RED parity tests (death recap, learnability, orders, multi-body, Ability Draft).
//!
//! Every test builds a self-contained synthetic Source 2 `.dem` recording, converts it through
//! `dotaoss_dem_convert::convert_reader`, validates full and team-projected views through
//! `ClientSession`, and asserts a specific converter bug against live-server semantics.

use crate::support::{
    AbilitySpec, CLS_NPC_SHOP, CLS_ROSHAN, DOTA_UM_COMBAT_LOG_BULK_DATA,
    DOTA_UM_SPECTATOR_UNIT_ORDERS, DeltaEnt, ExtraTick, HERO_ANTIMAGE, HERO_ARC_WARDEN, HERO_AXE,
    HERO_INVOKER, HERO_LINA, HERO_MEEPO, HERO_PUCK, HeroSpec, ItemSpec, ModSpec, NpcSpec,
    SyntheticDemo, TEAM_DIRE, TEAM_NEUTRAL, TEAM_RADIANT, Val, convert_and_validate,
    encode_combat_log_bulk, encode_combat_log_damage_ex, encode_combat_log_death_ex,
    encode_combat_log_item, encode_order_give_item,
};
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, EventKind, HeroId, ItemSlot, Order, RecapAttacker, RecordedOrder, SlotId, UnitKind,
};

const ABILITY_DRAFT_MODE: i32 = 18;

// ---------------------------------------------------------------------------
// DC-116: GIVE_ITEM targeting CDOTA_BaseNPC_Shop emits Order::Sell, not Put
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: unit_orders::GIVE_ITEM targeting CDOTA_BaseNPC_Shop falls through to Order::Put { target: PutTarget::None } instead of Order::Sell"]
fn give_item_onto_shopkeeper_emits_sell_order() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_AXE);
    demo.give_rad_item(40, 0, "item_blood_grenade");

    let shop = NpcSpec::new(25, CLS_NPC_SHOP, TEAM_RADIANT, (120.0, 0.0));
    demo.npcs.push(shop);

    let give = encode_order_give_item(5, &[demo.rad_hero.idx as i32], 25, 40);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, give)],
    });

    let decoded = convert_and_validate(demo.build());
    let rad_orders: Vec<&Order> = decoded
        .orders
        .iter()
        .filter(|so| so.slot == SlotId::of::<0>())
        .filter_map(|so| match &so.order {
            RecordedOrder::Unit { order, .. } => Some(order),
            _ => None,
        })
        .collect();
    assert!(
        !rad_orders.is_empty(),
        "sanity: dragging an item onto CDOTA_BaseNPC_Shop must emit an order"
    );
    assert!(
        rad_orders
            .iter()
            .any(|o| matches!(o, Order::Sell { slot } if *slot == ItemSlot::of::<0>())),
        "GIVE_ITEM targeting CDOTA_BaseNPC_Shop must emit Order::Sell {{ slot: 0 }}, not drop-on-ground Put: {rad_orders:?}"
    );
}

// ---------------------------------------------------------------------------
// DC-117: Linked sub-abilities omitted from is_non_learnable_sub_or_extra
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: kit::is_non_learnable_sub_or_extra omits 27 linked sub-abilities such as puck_ethereal_jaunt, reporting learnable=Some(true)"]
fn linked_sub_abilities_report_learnable_false_with_unspent_points() {
    let mut demo = SyntheticDemo::new(HERO_PUCK, HERO_AXE);
    demo.rad_hero.level = 6;
    demo.rad_hero.ability_points = 1;
    demo.give_rad_ability(30, "puck_illusory_orb", 1);
    demo.give_rad_ability(31, "puck_waning_rift", 1);
    demo.give_rad_ability(32, "puck_phase_shift", 1);
    demo.give_rad_ability(33, "puck_ethereal_jaunt", 1);
    demo.give_rad_ability(34, "puck_dream_coil", 0);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let puck = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::PUCK))
        .expect("Puck unit");

    let orb = puck
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::ILLUSORY_ORB)
        .expect("sanity: Illusory Orb on bar");
    assert_eq!(
        orb.learnable,
        Some(true),
        "sanity: Puck level 6 with 1 skill point can learn Illusory Orb rank 2"
    );

    let jaunt = puck
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::ETHEREAL_JAUNT)
        .expect("sanity: Ethereal Jaunt on bar");
    assert_eq!(
        jaunt.learnable,
        Some(false),
        "linked sub-ability Ethereal Jaunt cannot be learned directly and must project learnable=Some(false)"
    );
}

// ---------------------------------------------------------------------------
// DC-118: Invoker orb learnability uses ability_points_at(hero_level)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: compute_ability_learnable compares raw hero_level instead of ability_points_at(hero_level) for Invoker orbs"]
fn invoker_orbs_use_ability_points_floor_for_learnable() {
    let mut demo = SyntheticDemo::new(HERO_INVOKER, HERO_AXE);
    demo.rad_hero.level = 6;
    demo.rad_hero.ability_points = 1;
    demo.give_rad_ability(30, "invoker_quas", 3);
    demo.give_rad_ability(31, "invoker_wex", 2);
    demo.give_rad_ability(32, "invoker_exort", 1);
    demo.give_rad_ability(33, "invoker_invoke", 1);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let invoker = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::INVOKER))
        .expect("Invoker unit");

    let wex = invoker
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::WEX)
        .expect("sanity: Wex on bar");
    assert_eq!(
        wex.learnable,
        Some(true),
        "sanity: Invoker level 6 with 1 unspent point can raise Wex from 2 to 3"
    );

    let quas = invoker
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::QUAS)
        .expect("sanity: Quas on bar");
    assert_eq!(
        quas.learnable,
        Some(true),
        "at hero level 6 Invoker has ability_points_at(6)=7 >= level_floor(QUAS, 3)=7, so Quas must be learnable"
    );
}

// ---------------------------------------------------------------------------
// DC-119: Invoker Scepter-raised orb recomputes learnable after max_level=9
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: ScepterChoiceWatch::show_raised_maximum raises orb max_level to 9 without recomputing learnable"]
fn invoker_scepter_raised_orb_recomputes_learnable_at_eight_of_nine() {
    let mut demo = SyntheticDemo::new(HERO_INVOKER, HERO_AXE);
    demo.rad_hero.level = 22;
    demo.rad_hero.ability_points = 1;
    demo.rad_hero.total_ability_points = Some(23);
    // Tick 3000: spent = 22, orbs = [7, 8, 7] (sum 22 == paid 22).
    demo.give_rad_ability(30, "invoker_quas", 7);
    demo.give_rad_ability(31, "invoker_wex", 8);
    demo.give_rad_ability(32, "invoker_exort", 7);
    demo.give_rad_ability(33, "invoker_invoke", 1);

    // Tick 3002: Invoker chooses Scepter option 1 (Quas) -> Quas rises 7 -> 8 with 0 points spent.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(30, vec![(&[1], Val::I32(8))])],
        msgs: vec![],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let invoker = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::INVOKER))
        .expect("Invoker unit");

    let exort = invoker
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::EXORT)
        .expect("sanity: Exort on bar");
    assert_eq!(
        exort.learnable,
        Some(true),
        "sanity: Exort at 7/8 with 1 unspent skill point must be learnable"
    );

    let quas = invoker
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::QUAS)
        .expect("sanity: Quas on bar");
    assert_eq!(quas.level, Some(8), "sanity: Quas shows 7 paid + 1 Scepter");
    assert_eq!(
        quas.max_level, 9,
        "sanity: ScepterChoiceWatch must raise Quas max_level to 9"
    );
    assert_eq!(
        quas.learnable,
        Some(true),
        "Scepter-raised Quas at 8/9 (7 paid ranks) with 1 unspent point must recompute learnable=Some(true)"
    );
}

// ---------------------------------------------------------------------------
// DC-120: Meepo clone cascade DEATH preserves real DeathRecap
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: RecapTracker processes Meepo meepo_divided_we_stand clone cascade DEATH and overwrites frozen_recap with killer=Meepo total=0"]
fn meepo_clone_cascade_death_preserves_real_death_recap() {
    let mut demo = SyntheticDemo::new(HERO_MEEPO, HERO_LINA);
    demo.combat_log_names = vec![
        "npc_dota_hero_meepo",
        "npc_dota_hero_lina",
        "lina_laguna_blade",
        "meepo_divided_we_stand",
    ];

    let dmg = encode_combat_log_damage_ex(
        1,       // lina
        0,       // meepo
        Some(2), // lina_laguna_blade
        250,
        2, // magical
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    let real_death = encode_combat_log_death_ex(
        1, // lina
        0, // meepo
        Some(2),
        true,
        true,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    let clone_cascade = encode_combat_log_death_ex(
        0, // meepo
        0, // meepo
        Some(3),
        true,
        true,
        TEAM_RADIANT as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    let bulk = encode_combat_log_bulk(&[dmg, real_death, clone_cascade]);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (&[5], Val::I32(2)),      // m_lifeState = dead
                    (&[6], Val::I32(0)),      // m_iHealth = 0
                    (&[20], Val::F32(130.0)), // m_flRespawnTime
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(30))]),
        ],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let meepo_player = snap
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .expect("Meepo player");
    let recap = meepo_player
        .kit
        .as_ref()
        .and_then(|k| k.recap.as_ref())
        .expect("sanity: dead Meepo player must expose Kit::recap");

    assert_eq!(
        recap.killer.attacker,
        RecapAttacker::Hero(HeroId::LINA),
        "Meepo clone cascade DEATH must not overwrite real killer Lina with Meepo"
    );
    assert_eq!(
        recap.total, 250,
        "Meepo clone cascade DEATH must not wipe DeathRecap total damage to 0"
    );
}

// ---------------------------------------------------------------------------
// DC-121: DeathRecap retains pre-buyback blows within RECAP_WINDOW_TICKS
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: RecapTracker::observe_combat_entries calls ledger.blows.clear() on death, dropping pre-buyback blows within RECAP_WINDOW_TICKS"]
fn death_recap_retains_pre_buyback_blows_within_window() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.combat_log_names = vec![
        "npc_dota_hero_antimage",
        "npc_dota_hero_lina",
        "lina_dragon_slave",
        "lina_light_strike_array",
    ];

    // First death at tick 3002: Lina deals 300 with Dragon Slave.
    let dmg1 = encode_combat_log_damage_ex(
        1,
        0,
        Some(2),
        300,
        2,
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    let death1 = encode_combat_log_death_ex(
        1,
        0,
        Some(2),
        true,
        true,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (&[5], Val::I32(2)),
                    (&[6], Val::I32(0)),
                    (&[20], Val::F32(130.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(30))]),
        ],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[dmg1, death1]),
        )],
    });

    // Buyback 1s later at tick 3032.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3032,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (&[5], Val::I32(0)),
                    (&[6], Val::I32(1000)),
                    (&[20], Val::F32(0.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(0))]),
        ],
        msgs: vec![],
    });

    // Second death 2s after first death (tick 3062, well within 300-tick window): 200 damage.
    let dmg2 = encode_combat_log_damage_ex(
        1,
        0,
        Some(3),
        200,
        2,
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        102.067,
    );
    let death2 = encode_combat_log_death_ex(
        1,
        0,
        Some(3),
        true,
        true,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        102.067,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3062,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (&[5], Val::I32(2)),
                    (&[6], Val::I32(0)),
                    (&[20], Val::F32(150.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(50))]),
        ],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[dmg2, death2]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let recaps: Vec<_> = decoded
        .snapshots
        .iter()
        .filter_map(|s| {
            s.players
                .iter()
                .find(|p| p.slot == SlotId::of::<0>())
                .and_then(|p| p.kit.as_ref())
                .and_then(|k| k.recap.as_ref())
        })
        .collect();
    assert!(
        recaps.iter().any(|r| r.total == 300),
        "sanity: first death must record 300 total damage in DeathRecap"
    );
    let final_recap = recaps.last().expect("sanity: second death recap present");
    assert_eq!(
        final_recap.total, 500,
        "blows within RECAP_WINDOW_TICKS survive buyback and must total 300 + 200 = 500, got {}",
        final_recap.total
    );
}

// ---------------------------------------------------------------------------
// DC-122: Skeleton Warrior neutral classified as CreepNeutral in DeathRecap
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: recapped_unit checks name.contains(\"neutral\") before catalogue::neutral_by_key, misclassifying SkeletonWarrior as Summon"]
fn recap_classifies_skeleton_warrior_neutral_as_creep_neutral() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_AXE);
    demo.combat_log_names = vec![
        "npc_dota_hero_antimage",
        "npc_dota_dark_troll_warlord_skeleton_warrior",
    ];

    let dmg = encode_combat_log_damage_ex(
        1,
        0,
        None,
        120,
        1, // physical
        false,
        true,
        false,
        TEAM_NEUTRAL as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    let death = encode_combat_log_death_ex(
        1,
        0,
        None,
        false,
        true,
        TEAM_NEUTRAL as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (&[5], Val::I32(2)),
                    (&[6], Val::I32(0)),
                    (&[20], Val::F32(130.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(30))]),
        ],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[dmg, death]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let recap = snap
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .and_then(|p| p.kit.as_ref())
        .and_then(|k| k.recap.as_ref())
        .expect("sanity: dead hero must expose Kit::recap");
    assert_eq!(recap.total, 120, "sanity: recap damage total matches");

    assert_eq!(
        recap.killer.attacker,
        RecapAttacker::Unit {
            kind: UnitKind::CreepNeutral,
            neutral: Some(dotaoss_core::NeutralKind::SkeletonWarrior.id()),
            tier: None,
        },
        "Dark Troll Summoner Skeleton Warrior must be classified as CreepNeutral with NeutralKind::SkeletonWarrior, not Summon"
    );
}

// ---------------------------------------------------------------------------
// DC-123: RecapKiller::level preserves non-hero killer's own unit level
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: RecapTracker computes RecapKiller::level only from hero_levels[player], hardcoding 0 for non-player killers like Roshan"]
fn recap_killer_level_reflects_non_hero_unit_level() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_AXE);
    let mut roshan = NpcSpec::new(20, CLS_ROSHAN, TEAM_NEUTRAL, (200.0, 0.0));
    roshan.level = Some(30);
    roshan.hp = 6000;
    roshan.max_hp = 6000;
    demo.npcs.push(roshan);

    demo.combat_log_names = vec!["npc_dota_hero_antimage", "npc_dota_roshan"];
    let dmg = encode_combat_log_damage_ex(
        1,
        0,
        None,
        500,
        1,
        false,
        true,
        false,
        TEAM_NEUTRAL as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    let death = encode_combat_log_death_ex(
        1,
        0,
        None,
        false,
        true,
        TEAM_NEUTRAL as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (&[5], Val::I32(2)),
                    (&[6], Val::I32(0)),
                    (&[20], Val::F32(130.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(30))]),
        ],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[dmg, death]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let recap = snap
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .and_then(|p| p.kit.as_ref())
        .and_then(|k| k.recap.as_ref())
        .expect("sanity: dead hero must expose Kit::recap");
    assert_eq!(
        recap.killer.attacker,
        RecapAttacker::Unit {
            kind: UnitKind::Roshan,
            neutral: Some(dotaoss_core::NeutralKind::Roshan.id()),
            tier: None,
        },
        "sanity: Roshan must be identified as RecapKiller"
    );
    assert_eq!(
        recap.killer.level, 30,
        "Roshan kill recap must report Roshan's own level (30), not hardcoded 0"
    );
}

// ---------------------------------------------------------------------------
// DC-124: Arc Warden Tempest Double neutral artifact cast credits Double
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: bodies::cooling checks body.items and body.town_portal but omits body.neutral, misattributing Tempest Double neutral casts to main Arc Warden"]
fn tempest_double_active_neutral_item_cast_credits_double() {
    let mut demo = SyntheticDemo::new(HERO_ARC_WARDEN, HERO_AXE);
    let arc_cls = demo.rad_hero.class_id;

    // Main Arc Warden holds Kobold Cup off cooldown in neutral slot 16.
    let cup_name = demo.add_entity_name("item_kobold_cup");
    demo.items.push(ItemSpec::new(40, cup_name, 0));
    demo.rad_hero.items.push((16, Handle::new(40, 1).raw()));

    // Tempest Double holds Kobold Cup ON cooldown (ends at t=135.0, now=100.067).
    let mut double_cup = ItemSpec::new(41, cup_name, 0);
    double_cup.cooldown = 135.0;
    demo.items.push(double_cup);

    let mut double_hero = HeroSpec::new(12, arc_cls, TEAM_RADIANT, 0);
    double_hero.pos = (200.0, 0.0);
    double_hero.items.push((16, Handle::new(41, 1).raw()));
    demo.extra_heroes.push(double_hero);

    // Mark entity 12 as Tempest Double so converter classifies it as a non-illusion clone.
    let td_mod = demo.add_modifier_name("modifier_arc_warden_tempest_double");
    demo.modifiers
        .push(ModSpec::new(Handle::new(12, 1).raw(), 0, td_mod));

    demo.combat_log_names = vec!["npc_dota_hero_arc_warden", "item_kobold_cup"];
    let cast = encode_combat_log_item(0, 1, TEAM_RADIANT as u32, 100.067);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[cast]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let main_id = snap
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .and_then(|p| p.unit)
        .expect("sanity: main Arc Warden id");
    let double = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id)
        .expect("sanity: Tempest Double unit present");
    assert!(
        !double.is_illusion,
        "sanity: Tempest Double must be a non-illusion namesake body"
    );
    let cup_id = dotaoss_core::ITEMS
        .iter()
        .find(|i| i.key == "item_kobold_cup")
        .expect("item_kobold_cup in core")
        .id;
    assert!(
        double
            .neutral
            .is_some_and(|n| n.artifact == cup_id && !n.cooldown_left.is_zero()),
        "sanity: Tempest Double must hold Kobold Cup on cooldown: {:?}",
        double.neutral
    );

    let used_casters: Vec<_> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::ItemUsed { caster, item, .. } if item == cup_id => Some(caster),
            _ => None,
        })
        .collect();
    assert!(
        !used_casters.is_empty(),
        "sanity: EventKind::ItemUsed for Kobold Cup must be emitted"
    );
    assert_eq!(
        used_casters,
        vec![Some(double.id)],
        "Kobold Cup cast while only Tempest Double's neutral is cooling down must credit Tempest Double ({:?}), not main Arc Warden ({:?})",
        double.id,
        main_id
    );
}

// ---------------------------------------------------------------------------
// DC-125: Ability Draft Amphibian Rhapsody replaces slots 0, 1, 2 with songs
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: layout_hero_abilities_with_context only matches Largo songs to Catchy Lick/Frogstomp/Croak, failing to replace slots 0..3 in Ability Draft"]
fn ability_draft_amphibian_rhapsody_replaces_first_three_slots() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.game_mode = ABILITY_DRAFT_MODE;
    demo.rad_hero.level = 6;
    demo.give_rad_ability(30, "lina_dragon_slave", 1);
    demo.give_rad_ability(31, "lina_light_strike_array", 1);
    demo.give_rad_ability(32, "lina_fiery_soul", 1);

    // Drafted Amphibian Rhapsody active (toggled ON) + 3 song sub-abilities unhidden.
    let rhapsody_name = demo.add_entity_name("largo_amphibian_rhapsody");
    let mut rhapsody = AbilitySpec::new(33, rhapsody_name, 1);
    rhapsody.toggle_state = true;
    demo.abilities.push(rhapsody);
    demo.rad_hero.abilities.push(Handle::new(33, 1).raw());

    demo.give_rad_ability(34, "largo_song_fight_song", 1);
    demo.give_rad_ability(35, "largo_song_double_time", 1);
    demo.give_rad_ability(36, "largo_song_good_vibrations", 1);

    let rhapsody_mod = demo.add_modifier_name("modifier_largo_amphibian_rhapsody_self");
    demo.modifiers
        .push(ModSpec::new(Handle::new(10, 1).raw(), 0, rhapsody_mod));

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let lina = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Lina unit");
    assert!(
        lina.abilities
            .iter()
            .any(|a| a.id == AbilityId::AMPHIBIAN_RHAPSODY && a.on),
        "sanity: Amphibian Rhapsody must be active on Lina's bar: {:?}",
        lina.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );

    let first_three: Vec<AbilityId> = lina.abilities.iter().take(3).map(|a| a.id).collect();
    assert_eq!(
        first_three,
        vec![
            AbilityId::LARGO_SONG_FIGHT_SONG,
            AbilityId::LARGO_SONG_DOUBLE_TIME,
            AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
        ],
        "in Ability Draft active Amphibian Rhapsody must replace slots 0..3 with the three Largo songs"
    );
}

// ---------------------------------------------------------------------------
// DC-126: Ability Draft Whirling Axes alt-cast swaps to Melee without stance
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: layout_hero_abilities_with_context requires SWITCH_STANCE.on to swap WHIRLING_AXES_MELEE, ignoring alt-cast in Ability Draft"]
fn ability_draft_whirling_axes_altcast_swaps_to_melee_without_switch_stance() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.game_mode = ABILITY_DRAFT_MODE;
    demo.rad_hero.level = 6;

    // Drafted Whirling Axes (Ranged) without Berserker's Rage (SWITCH_STANCE), toggled to melee
    // via alt-cast / auto-cast.
    let ranged_name = demo.add_entity_name("troll_warlord_whirling_axes_ranged");
    let mut ranged = AbilitySpec::new(30, ranged_name, 1);
    ranged.autocast = true;
    ranged.altcast = true;
    demo.abilities.push(ranged);
    demo.rad_hero.abilities.push(Handle::new(30, 1).raw());

    let melee_name = demo.add_entity_name("troll_warlord_whirling_axes_melee");
    let melee = AbilitySpec::new(31, melee_name, 1);
    demo.abilities.push(melee);
    demo.rad_hero.abilities.push(Handle::new(31, 1).raw());

    demo.give_rad_ability(32, "lina_dragon_slave", 1);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let lina = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Lina unit");
    assert!(
        lina.abilities
            .iter()
            .all(|a| a.id != AbilityId::SWITCH_STANCE),
        "sanity: hero must not hold Berserker's Rage (SWITCH_STANCE)"
    );
    assert!(
        lina.abilities.first().is_some_and(|a| matches!(
            a.id,
            AbilityId::WHIRLING_AXES_RANGED | AbilityId::WHIRLING_AXES_MELEE
        )),
        "sanity: slot 0 must hold Whirling Axes: {:?}",
        lina.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );
    assert_eq!(
        lina.abilities[0].id,
        AbilityId::WHIRLING_AXES_MELEE,
        "alt-cast Whirling Axes without SWITCH_STANCE in Ability Draft must swap slot 0 to WHIRLING_AXES_MELEE"
    );
}
