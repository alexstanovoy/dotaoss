//! RED contracts covering dominated creep armor, Hoodwink Acorn Shot ground zones,
//! match-start net worth and buyback cost clamping, Invoker Scepter option kit propagation,
//! Weaver Scepter Time Lapse Ally mana cost, modifier-signaled passive item procs, and Lotus
//! Pool full-bag gathering eligibility (`DC-208`..`DC-214`).

use crate::support::{
    CLS_CREEP_NEUTRAL, CLS_LOTUS_POOL, CLS_TEMP_TREE, CLS_THINKER, DeltaEnt, ExtraTick, HERO_AXE,
    HERO_HOODWINK, HERO_INVOKER, HERO_LINA, HERO_SVEN, HERO_WEAVER, ItemSpec, ModSpec, NpcSpec,
    ST_ACTIVE_MODIFIERS, SVC_UPDATE_STRING_TABLE, SyntheticDemo, TEAM_NEUTRAL, TEAM_RADIANT, Val,
    convert_and_validate, s2_pos, update_string_table,
};
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, Aim, EffectId, EventKind, Fixed, HeroId, HeroUpgrades, ItemId, SlotId, TreeKind,
};

// ---------------------------------------------------------------------------
// DC-208: Dominated creep bonus armor from Helm of the Dominator / Overlord
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: derived_stats omits Helm of the Dominator (+4) and Helm of the Overlord (+7) creep_bonus_armor for modifier_dominated"]
fn helm_of_the_dominator_and_overlord_add_creep_bonus_armor() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    let dom_item = demo.give_rad_item(30, 0, "item_helm_of_the_dominator");
    let overlord_item = demo.give_rad_item(31, 1, "item_helm_of_the_overlord");
    let satyr_name = demo.add_unit_name("npc_dota_neutral_satyr_hellcaller");
    let dom_mod = demo.add_modifier_name("modifier_dominated");

    let mut dom_creep = NpcSpec::new(25, CLS_CREEP_NEUTRAL, TEAM_RADIANT, (200.0, 0.0));
    dom_creep.unit_name_idx = Some(satyr_name);
    dom_creep.owner_handle = Handle::new(10, 1).raw();
    dom_creep.physical_armor = Some(2.0);
    demo.npcs.push(dom_creep);

    let mut overlord_creep = NpcSpec::new(26, CLS_CREEP_NEUTRAL, TEAM_RADIANT, (350.0, 0.0));
    overlord_creep.unit_name_idx = Some(satyr_name);
    overlord_creep.owner_handle = Handle::new(10, 1).raw();
    overlord_creep.physical_armor = Some(2.0);
    demo.npcs.push(overlord_creep);

    let mut m_dom = ModSpec::new(Handle::new(25, 1).raw(), 0, dom_mod);
    m_dom.caster_handle = Some(Handle::new(10, 1).raw());
    m_dom.ability_handle = Some(dom_item);
    demo.modifiers.push(m_dom);

    let mut m_overlord = ModSpec::new(Handle::new(26, 1).raw(), 1, dom_mod);
    m_overlord.caster_handle = Some(Handle::new(10, 1).raw());
    m_overlord.ability_handle = Some(overlord_item);
    demo.modifiers.push(m_overlord);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");

    let dom_unit = snap
        .units
        .iter()
        .find(|u| u.id.index() == 25)
        .expect("sanity: Dominator creep present");
    let overlord_unit = snap
        .units
        .iter()
        .find(|u| u.id.index() == 26)
        .expect("sanity: Overlord creep present");

    assert!(
        dom_unit.effects.iter().any(|e| e.id == EffectId::DOMINATED),
        "sanity: Dominator creep wears EffectId::DOMINATED"
    );
    assert!(
        overlord_unit
            .effects
            .iter()
            .any(|e| e.id == EffectId::DOMINATED),
        "sanity: Overlord creep wears EffectId::DOMINATED"
    );

    let dom_bonus = dotaoss_core::item_def(ItemId::HELM_OF_THE_DOMINATOR)
        .expect("Dominator def")
        .value_int("creep_bonus_armor");
    let overlord_bonus = dotaoss_core::item_def(ItemId::HELM_OF_THE_OVERLORD)
        .expect("Overlord def")
        .value_int("creep_bonus_armor");
    assert_eq!(dom_bonus, 4, "sanity: Dominator grants +4 creep armor");
    assert_eq!(overlord_bonus, 7, "sanity: Overlord grants +7 creep armor");

    assert_eq!(
        dom_unit.armor,
        Fixed::from_int(2 + dom_bonus),
        "Helm of the Dominator must add +4 creep_bonus_armor on top of raw base armor (2 -> 6); got {:?}",
        dom_unit.armor
    );
    assert_eq!(
        overlord_unit.armor,
        Fixed::from_int(2 + overlord_bonus),
        "Helm of the Overlord must add +7 creep_bonus_armor on top of raw base armor (2 -> 9); got {:?}",
        overlord_unit.armor
    );
}

// ---------------------------------------------------------------------------
// DC-209: Hoodwink Acorn Shot tree does not emit a zero-radius GroundZoneView
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: modifiers::ground_zone_spec maps modifier_hoodwink_acorn_shot_tree_thinker to Fixed(0), emitting a spurious zero-radius GroundZoneView"]
fn hoodwink_acorn_shot_tree_does_not_emit_zero_radius_ground_zone() {
    let mut demo = SyntheticDemo::new(HERO_HOODWINK, HERO_AXE);
    let acorn_ab = demo.give_rad_ability(30, "hoodwink_acorn_shot", 4);
    let thinker_mod = demo.add_modifier_name("modifier_hoodwink_acorn_shot_tree_thinker");

    let thinker = NpcSpec::new(25, CLS_THINKER, TEAM_RADIANT, (300.0, 0.0));
    demo.npcs.push(thinker);

    let mut m = ModSpec::new(Handle::new(25, 1).raw(), 0, thinker_mod);
    m.caster_handle = Some(Handle::new(10, 1).raw());
    m.ability_handle = Some(acorn_ab);
    m.ability_level = 4;
    m.creation_time = 99.0;
    m.duration = 20.0;
    demo.modifiers.push(m);

    let (cx, cy, vx, vy) = s2_pos(300.0, 0.0);
    let tree_fields = vec![
        (&[0][..], Val::Bool(true)),
        (&[0, 0][..], Val::U32(cx)),
        (&[0, 1][..], Val::U32(cy)),
        (&[0, 2][..], Val::F32(vx)),
        (&[0, 3][..], Val::F32(vy)),
    ];
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Create(60, CLS_TEMP_TREE, tree_fields)],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");

    assert!(
        snap.planted_trees
            .iter()
            .any(|tree| tree.kind == TreeKind::Acorn),
        "sanity: Acorn Shot thinker must classify the planted tree as TreeKind::Acorn; planted={:?}",
        snap.planted_trees
    );
    assert!(
        !snap.ground_zones.iter().any(|z| {
            let r = match z.shape {
                dotaoss_proto::ZoneShape::Circle { radius } => radius,
                dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
                dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
            };
            z.inflictor == dotaoss_proto::Inflictor::Ability(AbilityId::HOODWINK_ACORN_SHOT)
                || r <= 0
        }),
        "Acorn Shot planted tree must not emit a spurious zero-radius GroundZoneView; zones={:?}",
        snap.ground_zones
    );
}

// ---------------------------------------------------------------------------
// DC-210: Lagging m_iNetWorth must not fall below gold or under-price buyback
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: tick_passes emits lagging m_iNetWorth=0 below carried gold=600 and under-prices BuybackView::cost"]
fn lagging_net_worth_clamped_to_gold_for_net_worth_and_buyback_cost() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_reliable_gold = 0;
    demo.rad_unreliable_gold = 600;
    demo.rad_net_worth = 0;

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.first().expect("initial snapshot");
    let player = snap
        .player(SlotId::of::<0>())
        .expect("sanity: Radiant player present");

    assert_eq!(
        player.gold(),
        Some(600),
        "sanity: carried gold must equal reliable + unreliable (600)"
    );
    let nw = player
        .current_net_worth()
        .expect("sanity: current_net_worth present");
    let _bb = player.buyback().expect("sanity: buyback view present");
    let expected_min_bb = dotaoss_core::buyback_cost(600);
    let derived_bb = dotaoss_core::buyback_cost(nw);

    assert!(
        nw >= 600,
        "current_net_worth must never fall below carried gold (600); got {nw}"
    );
    assert!(
        derived_bb >= expected_min_bb,
        "buyback_cost(net_worth) must reflect at least carried gold ({expected_min_bb}); got {derived_bb}"
    );
}

// ---------------------------------------------------------------------------
// DC-211: Invoker Scepter option 1 updates Ice Wall targeting and cast range
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: tick_passes never feeds detected scepter_option into read_hero_kit, leaving Invoker Scepter Option-1 Ice Wall at Aim::Own and range 0"]
fn invoker_scepter_option_one_updates_ice_wall_targeting_and_range() {
    let mut demo = SyntheticDemo::new(HERO_INVOKER, HERO_AXE);
    demo.rad_hero.level = 24;
    demo.rad_hero.ability_points = 0;
    demo.rad_hero.total_ability_points = Some(24);

    let scepter = demo.give_rad_item(40, 0, "item_ultimate_scepter");
    let scepter_mod = demo.add_modifier_name("modifier_item_ultimate_scepter");
    let mut ms = ModSpec::new(Handle::new(10, 1).raw(), 0, scepter_mod);
    ms.caster_handle = Some(Handle::new(10, 1).raw());
    ms.ability_handle = Some(scepter);
    demo.modifiers.push(ms);

    // Tick 3000: orbs [8, 8, 8] (24 paid ranks).
    demo.give_rad_ability(30, "invoker_quas", 8);
    demo.give_rad_ability(31, "invoker_wex", 8);
    demo.give_rad_ability(32, "invoker_exort", 8);
    demo.give_rad_ability(33, "invoker_invoke", 1);
    demo.give_rad_ability(34, "invoker_ice_wall", 1);

    // Tick 3002: Scepter option 1 raises Quas 8 -> 9 with 0 ability points spent.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(30, vec![(&[1], Val::I32(9))])],
        msgs: Vec::new(),
    });
    // Tick 3004: Subsequent tick after Scepter option 1 is already observed.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: Vec::new(),
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let player = snap
        .player(SlotId::of::<0>())
        .expect("sanity: Invoker player");
    let upgrades = player.upgrades().expect("sanity: player upgrades present");
    assert_eq!(
        upgrades.scepter_option, 1,
        "sanity: ScepterChoiceWatch must detect Invoker Scepter option 1 (Quas)"
    );

    let invoker = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::INVOKER))
        .expect("sanity: Invoker unit present");
    let ice_wall = invoker
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::ICE_WALL)
        .expect("sanity: Ice Wall on ability bar");

    let expected_upgrades = HeroUpgrades {
        scepter_blessing: true,
        scepter_option: 1,
        ..HeroUpgrades::default()
    };
    let expected_aim = dotaoss_core::ability_aim(AbilityId::ICE_WALL, expected_upgrades);
    let expected_range =
        dotaoss_core::ability_range_for(AbilityId::ICE_WALL, expected_upgrades, false);
    assert_eq!(
        expected_aim,
        Aim::Vector,
        "sanity: core expects Aim::Vector"
    );
    assert!(
        expected_range > 0,
        "sanity: core expects positive Ice Wall vector range; got {expected_range}"
    );

    assert_eq!(
        ice_wall.aim, expected_aim,
        "Invoker Scepter Option-1 Ice Wall must switch aim to Aim::Vector; got {:?}",
        ice_wall.aim
    );
    assert_eq!(
        ice_wall.range(),
        Some(expected_range),
        "Invoker Scepter Option-1 Ice Wall must expose vector cast range {expected_range}; got {:?}",
        ice_wall.range()
    );
}

// ---------------------------------------------------------------------------
// DC-212: Weaver Scepter TIME_LAPSE_ALLY inherits TIME_LAPSE level mana cost
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: mana_costs fails to resolve TIME_LAPSE_ALLY cost from TIME_LAPSE's table and learned rank, leaving stale rank-1 mana_cost"]
fn weaver_scepter_time_lapse_ally_inherits_time_lapse_mana_cost() {
    let mut demo = SyntheticDemo::new(HERO_WEAVER, HERO_AXE);
    let scepter = demo.give_rad_item(40, 0, "item_ultimate_scepter");
    let scepter_mod = demo.add_modifier_name("modifier_item_ultimate_scepter");
    let mut ms = ModSpec::new(Handle::new(10, 1).raw(), 0, scepter_mod);
    ms.caster_handle = Some(Handle::new(10, 1).raw());
    ms.ability_handle = Some(scepter);
    demo.modifiers.push(ms);

    // Time Lapse learned at level 2 (mana cost 75), while Scepter-granted Time Lapse Ally
    // sits at level 1 with stale Source 2 wire m_iManaCost=150.
    demo.give_rad_ability(30, "weaver_time_lapse", 2);
    demo.abilities.last_mut().unwrap().mana_cost = 75;
    demo.give_rad_ability(31, "weaver_time_lapse_ally", 1);
    demo.abilities.last_mut().unwrap().mana_cost = 150;

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let weaver = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::WEAVER))
        .expect("sanity: Weaver unit");

    let time_lapse = weaver
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::TIME_LAPSE)
        .expect("sanity: Time Lapse present");
    assert_eq!(
        time_lapse.mana_cost(),
        Some(75),
        "sanity: rank-2 Time Lapse costs 75 mana"
    );

    let time_lapse_ally = weaver
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::TIME_LAPSE_ALLY)
        .expect("sanity: Time Lapse Ally present");
    assert_eq!(
        time_lapse_ally.mana_cost(),
        Some(75),
        "TIME_LAPSE_ALLY must inherit TIME_LAPSE's carried rank-2 mana cost (75); got {:?}",
        time_lapse_ally.mana_cost()
    );
}

// ---------------------------------------------------------------------------
// DC-213: Modifier-signaled passive item procs emit EventKind::ItemProc
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: ItemProcs::observe_modifier only tracks BASHED and AEON_DISK_BUFF, dropping Starforge and Stormcrafter passive ItemProc events"]
fn modifier_signaled_passive_item_procs_emit_item_proc_events() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    let starforge = demo.give_rad_item(30, 0, "item_starforge");
    let stormcrafter = demo.give_rad_item(31, 16, "item_stormcrafter");

    let burn_cls = demo.add_modifier_name("modifier_item_starforge_frostfire_burn");
    let zap_cls = demo.add_modifier_name("modifier_item_stormcrafter_slow");

    let mut burn_mod = ModSpec::new(Handle::new(11, 1).raw(), 0, burn_cls);
    burn_mod.caster_handle = Some(Handle::new(10, 1).raw());
    burn_mod.ability_handle = Some(starforge);
    burn_mod.creation_time = 100.066_666;
    burn_mod.duration = 4.0;

    let mut zap_mod = ModSpec::new(Handle::new(11, 1).raw(), 1, zap_cls);
    zap_mod.caster_handle = Some(Handle::new(10, 1).raw());
    zap_mod.ability_handle = Some(stormcrafter);
    zap_mod.creation_time = 100.066_666;
    zap_mod.duration = 0.5;

    let burn_bytes = burn_mod.encode();
    let zap_bytes = zap_mod.encode();
    let mod_update = (
        SVC_UPDATE_STRING_TABLE,
        update_string_table(
            ST_ACTIVE_MODIFIERS,
            &[
                (0, "0", Some(burn_bytes.as_slice())),
                (1, "1", Some(zap_bytes.as_slice())),
            ],
        ),
    );
    for server_tick in [3002, 3004] {
        demo.extra_ticks.push(ExtraTick {
            server_tick,
            ops: Vec::new(),
            msgs: vec![mod_update.clone()],
        });
    }

    let decoded = convert_and_validate(demo.build());
    let rad_id = decoded.snapshots[0]
        .player(SlotId::of::<0>())
        .unwrap()
        .unit
        .unwrap();
    let dire_id = decoded.snapshots[0]
        .player(SlotId::of::<5>())
        .unwrap()
        .unit
        .unwrap();

    let dire_after = decoded.snapshots[1]
        .unit(dire_id)
        .expect("sanity: Dire hero on tick 1");
    assert!(
        dire_after
            .effects
            .iter()
            .any(|e| e.id == EffectId::STARFORGE_FROSTFIRE_BURN),
        "sanity: Dire hero wears EffectId::STARFORGE_FROSTFIRE_BURN"
    );
    assert!(
        dire_after
            .effects
            .iter()
            .any(|e| e.id == EffectId::STORMCRAFTER_SLOW),
        "sanity: Dire hero wears EffectId::STORMCRAFTER_SLOW"
    );

    let procs: Vec<_> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .filter(|e| matches!(e, EventKind::Proc { .. }))
        .cloned()
        .collect();

    assert!(
        procs.contains(&EventKind::Proc {
            inflictor: dotaoss_proto::Inflictor::Item(ItemId::STARFORGE),
            carrier: Some(rad_id),
            target: Some(dire_id),
        }),
        "Starforge passive Frostfire Burn modifier must emit EventKind::Proc; got {procs:?}"
    );
    assert!(
        procs.contains(&EventKind::Proc {
            inflictor: dotaoss_proto::Inflictor::Item(ItemId::STORMCRAFTER),
            carrier: Some(rad_id),
            target: None,
        }),
        "Stormcrafter passive slow modifier must emit EventKind::Proc; got {procs:?}"
    );
}

// ---------------------------------------------------------------------------
// DC-214: Lotus Pool gathering rejects maxed-stack or foreign-owned lotuses
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: GatheringTracker checks only item.id == lotus without verifying stack_limit or item.owner, falsely gathering for full-bag heroes"]
fn lotus_pool_gathering_rejects_full_bag_with_maxed_or_foreign_lotus() {
    let run_case = |lotus_owner_pid: u32, lotus_charges: i32| {
        let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
        demo.base_server_tick = 520 * 30;
        demo.game_start_time = 90.0;
        demo.rad_hero.pos = (500.0, 500.0);
        demo.dire_hero.pos = (-2000.0, -2000.0);

        // Fill slots 0..8 with Iron Branches so only slot 8 holds a Healing Lotus.
        for slot in 0usize..8 {
            demo.give_rad_item(40 + slot as u32, slot, "item_branches");
        }
        let lotus_name = demo.add_entity_name("item_famango");
        let mut held_lotus = ItemSpec::new(48, lotus_name, lotus_owner_pid);
        held_lotus.current_charges = lotus_charges;
        demo.items.push(held_lotus);
        demo.rad_hero.items.push((8, Handle::new(48, 1).raw()));

        // Pool holding 1 Healing Lotus at Radiant hero's exact position.
        let mut pool_lotus = ItemSpec::new(50, lotus_name, 0);
        pool_lotus.current_charges = 1;
        demo.items.push(pool_lotus);
        let mut pool = NpcSpec::new(31, CLS_LOTUS_POOL, TEAM_NEUTRAL, (500.0, 500.0));
        pool.items = vec![(0, Handle::new(50, 1).raw())];
        demo.npcs.push(pool);

        demo.extra_ticks.push(ExtraTick {
            server_tick: 520 * 30 + 2,
            ops: Vec::new(),
            msgs: Vec::new(),
        });
        demo.extra_ticks.push(ExtraTick {
            server_tick: 520 * 30 + 4,
            ops: Vec::new(),
            msgs: Vec::new(),
        });

        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("final snapshot").clone();
        let rad = snap
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::SVEN))
            .expect("sanity: Radiant hero")
            .clone();
        let pool_unit = snap
            .units
            .iter()
            .find(|u| u.id.index() == 31)
            .expect("sanity: Lotus Pool unit")
            .clone();
        let pool_view = *snap
            .pools
            .iter()
            .find(|p| p.id == pool_unit.id)
            .expect("sanity: PoolView present");
        assert!(
            pool_view.lotuses >= 1,
            "sanity: Lotus Pool holds at least 1 lotus; pool={pool_view:?}"
        );
        (rad, pool_unit)
    };

    // Case A: All 9 slots occupied; slot 8 holds a full 3/3 Healing Lotus stack (stack_limit == 3).
    let (rad_maxed, pool_maxed) = run_case(0, 3);
    let slot8_maxed = rad_maxed.items[8].as_ref().expect("sanity: slot 8 lotus");
    assert_eq!(slot8_maxed.id, ItemId::HEALING_LOTUS);
    assert_eq!(slot8_maxed.charges, Some(3), "sanity: 3/3 full stack");
    assert_eq!(
        pool_maxed.gathering, None,
        "hero with 9 full slots and a maxed 3/3 Healing Lotus stack cannot pluck another lotus; got {:?}",
        pool_maxed.gathering
    );

    // Case B: All 9 slots occupied; slot 8 holds 1 Healing Lotus owned by Dire (owner mismatch).
    let (rad_foreign, pool_foreign) = run_case(1, 1);
    let slot8_foreign = rad_foreign.items[8].as_ref().expect("sanity: slot 8 lotus");
    assert_eq!(slot8_foreign.id, ItemId::HEALING_LOTUS);
    assert_ne!(
        Some(slot8_foreign.owner),
        rad_foreign.owner,
        "sanity: slot 8 lotus belongs to another seat"
    );
    assert_eq!(
        pool_foreign.gathering, None,
        "hero with 9 full slots and a foreign-owned Healing Lotus cannot merge-pluck another lotus; got {:?}",
        pool_foreign.gathering
    );
}
