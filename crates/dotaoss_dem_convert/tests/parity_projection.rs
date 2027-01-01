//! Deterministic synthetic `.dem` -> `.drp` projection parity tests verified through
//! `dotaoss_client_sdk` (`ClientSession`) and `dotaoss_core::projection` (`SideProjector`).

#![forbid(unsafe_code)]

mod parity_support;

use dotadem::Handle;
use dotaoss_core::AlternateAction;
#[cfg(feature = "viewer")]
use dotaoss_proto::ActivityFlags;
use dotaoss_proto::{
    AbilityId, ActionPhase, ActivityView, DenyEligibility, EntityId, EventKind, Inflictor, ItemId,
    ItemSlot, ObjectiveReadiness, ReplayRecord, ServerMsg, SlotId, Team, UnitTemplateId,
};
use parity_support::*;

fn prognosticate_replay(
    has_oracle: bool,
    can_see_rune: bool,
    can_see_roshan: bool,
) -> DecodedReplay {
    let radiant = if has_oracle {
        CLS_HERO_ORACLE
    } else {
        CLS_HERO_LINA
    };
    let mut demo = SyntheticMatch::new(radiant, CLS_HERO_ANTIMAGE);
    let rune_spawner = Handle::new(30, 1);
    let mut spawner_fields: Vec<FieldWrite> = vec![(&[0], Val::Bool(true))];
    spawner_fields.extend(pos_updates(128.0, -128.0));
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                3,
                vec![
                    (&[3], Val::U32(rune_spawner.raw())),
                    (&[4], Val::U32(1)),
                    (&[5], Val::F32(580.0)),
                ],
            ),
            DeltaEnt::Update(4, vec![(&[4], Val::U32(1)), (&[5], Val::F32(580.0))]),
            DeltaEnt::Create(
                23,
                CLS_DOTA_TEAM,
                vec![
                    (&[0], Val::U32(TEAM_RADIANT as u32)),
                    (&[1], Val::Bool(can_see_rune)),
                    (&[2], Val::Bool(can_see_roshan)),
                ],
            ),
            DeltaEnt::Create(30, CLS_POWER_RUNE_SPAWNER, spawner_fields),
            DeltaEnt::Create(
                31,
                CLS_DATA_SPECTATOR,
                vec![(&[4], Val::U32(1)), (&[5], Val::F32(580.0))],
            ),
        ],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![
            DeltaEnt::Update(3, vec![(&[4], Val::U32(2)), (&[5], Val::F32(140.0))]),
            DeltaEnt::Update(4, vec![(&[4], Val::U32(2)), (&[5], Val::F32(280.0))]),
            DeltaEnt::Update(31, vec![(&[4], Val::U32(2)), (&[5], Val::F32(140.0))]),
        ],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3006,
        ops: vec![
            DeltaEnt::Update(
                3,
                vec![
                    (&[3], Val::U32(Handle::new(30, 2).raw())),
                    (&[4], Val::U32(0)),
                ],
            ),
            DeltaEnt::Update(31, vec![(&[4], Val::U32(0))]),
        ],
        msgs: vec![],
    });
    convert_and_validate(demo.build())
}

#[test]
fn a_unit_that_another_holds_is_where_its_holder_is() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    demo.rad_hero.pos = (-4800.0, 2900.0);
    demo.dire_hero.pos = (-4500.0, 2700.0);
    // In the grip its numbers are small: they count from the hand of the holder.
    let mut held = pos_updates(60.0, 42.0);
    held.push((&[0, 4], Val::U32(Handle::new(11, 1).raw())));
    let mut free = pos_updates(-4700.0, 2950.0);
    free.push((&[0, 4], Val::U32(0x00FF_FFFF)));
    for (server_tick, fields) in [(3002, held), (3004, free)] {
        demo.extra_ticks.push(ExtraTick {
            server_tick,
            ops: vec![DeltaEnt::Update(10, fields)],
            msgs: vec![],
        });
    }
    let replay = convert_and_validate(demo.build());

    let place = |snapshot: usize, index: u32| {
        let units = &replay.snapshots[snapshot].units;
        units
            .iter()
            .find(|unit| unit.id.index() == index)
            .unwrap()
            .pos
    };
    assert_eq!(place(1, 10), place(1, 11));
    assert_eq!(place(1, 11), place(0, 11));
    assert!(place(2, 10) != place(2, 11));
    assert!(
        place(2, 10).distance_squared(place(0, 10)) < place(2, 10).distance_squared(place(2, 11))
    );
}

#[test]
fn oracle_rune_forecast_resolves_its_spawner_and_stays_on_oracles_side() {
    let replay = prognosticate_replay(true, true, true);
    let position = dotaoss_proto::Vec2::from_ints(9344, 9088);
    assert_eq!(replay.snapshots[1].predicted_power_rune, Some(position));
    assert_eq!(
        replay.team_snapshots[0][1].predicted_power_rune,
        Some(position)
    );
    assert_eq!(replay.snapshots[3].predicted_power_rune, None);
    assert!(
        replay.team_snapshots[1]
            .iter()
            .all(|view| view.predicted_power_rune.is_none())
    );
}

#[test]
fn oracle_roshan_forecast_uses_the_exact_window_and_replay_clock() {
    let replay = prognosticate_replay(true, true, true);
    assert_eq!(replay.snapshots[1].lairs[0].predicted_respawn_at, None);
    assert_eq!(
        replay.team_snapshots[0][2].lairs[0].predicted_respawn_at,
        Some(dotaoss_proto::Tick::new(4200))
    );
    assert_eq!(replay.snapshots[3].lairs[0].predicted_respawn_at, None);
    assert!(
        replay.team_snapshots[1]
            .iter()
            .all(|view| view.lairs[0].predicted_respawn_at.is_none())
    );
}

#[test]
fn source_team_permissions_gate_each_forecast_independently() {
    let replay = prognosticate_replay(true, false, true);
    assert_eq!(replay.snapshots[2].predicted_power_rune, None);
    assert_eq!(
        replay.snapshots[2].lairs[0].predicted_respawn_at,
        Some(dotaoss_proto::Tick::new(4200))
    );

    let replay = prognosticate_replay(true, true, false);
    assert!(replay.snapshots[2].predicted_power_rune.is_some());
    assert_eq!(replay.snapshots[2].lairs[0].predicted_respawn_at, None);
}

#[test]
fn spectator_roshan_countdown_uses_its_own_exact_forecast() {
    let replay = prognosticate_replay(false, false, false);
    assert_eq!(replay.snapshots[1].lairs[0].predicted_respawn_at, None);
    assert_eq!(
        replay.snapshots[2].lairs[0].predicted_respawn_at,
        Some(dotaoss_proto::Tick::new(4200))
    );
    assert_eq!(replay.snapshots[3].lairs[0].predicted_respawn_at, None);
    assert!(
        replay
            .team_snapshots
            .iter()
            .flatten()
            .all(|view| view.lairs[0].predicted_respawn_at.is_none())
    );
}

#[test]
fn player_death_cost_and_death_time_match_economy_rules() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    m.rad_hero.level = 12;
    m.rad_hero.respawn_penalty = 25;
    m.rad_gold = (500, 1200, 8000); // death_cost = min(8000 / 40, 1200) = 200
    m.dire_hero.level = 6;
    m.dire_gold = (500, 40, 8000); // capped by unreliable gold = 40

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let rad = view.player(SlotId::of::<0>()).expect("Radiant seat");
    let dire = view
        .players
        .iter()
        .find(|p| p.team == Team::Dire)
        .expect("Dire seat");

    assert_eq!(dotaoss_core::player_death_cost(rad), Some(200));
    assert_eq!(dotaoss_core::player_death_cost(dire), Some(40));
    assert_eq!(
        dotaoss_core::respawn_wait(
            rad.level,
            rad.buyback().map_or(0, |b| b.respawn_penalty.count()),
            false,
        ),
        dotaoss_core::respawn_wait(12, 25 * 30, false)
    );
    assert_eq!(
        dotaoss_core::respawn_wait(
            dire.level,
            dire.buyback().map_or(0, |b| b.respawn_penalty.count()),
            false,
        ),
        dotaoss_core::respawn_wait(6, 0, false)
    );
}

#[test]
fn unit_deny_eligibility_matches_creep_tower_and_hero_debuff_rules() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let creep_name = m.add_entity_name("npc_dota_creep_goodguys_melee");
    let tower_name = m.add_entity_name("npc_dota_goodguys_tower1_mid");
    let strike_mod = m.add_modifier_name("modifier_queenofpain_shadow_strike");
    let doom_mod = m.add_modifier_name("modifier_doom_bringer_doom");

    // Low-HP Radiant lane creep (<50%) -> deniable by any ally.
    let mut low_creep = NpcSpec::new(20, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0));
    low_creep.hp = 200;
    low_creep.max_hp = 550;
    low_creep.name_idx = Some(creep_name);
    // Healthy Radiant lane creep (>=50%) -> not deniable.
    let mut full_creep = NpcSpec::new(21, CLS_CREEP_LANE, TEAM_RADIANT, (200.0, 0.0));
    full_creep.hp = 500;
    full_creep.max_hp = 550;
    full_creep.name_idx = Some(creep_name);
    // Low-HP Radiant tower (<10%) -> deniable by any ally.
    let mut low_tower = NpcSpec::new(22, CLS_TOWER, TEAM_RADIANT, (-1544.0, -1408.0));
    low_tower.hp = 150;
    low_tower.max_hp = 1800;
    low_tower.name_idx = Some(tower_name);
    // Attack-immune low creep -> not AnyAlly.
    let mut immune_creep = NpcSpec::new(23, CLS_CREEP_LANE, TEAM_RADIANT, (300.0, 0.0));
    immune_creep.hp = 100;
    immune_creep.max_hp = 550;
    immune_creep.state64 = S2_ATTACK_IMMUNE;
    immune_creep.name_idx = Some(creep_name);
    m.npcs = vec![low_creep, full_creep, low_tower, immune_creep];

    // Radiant hero <25% HP with Shadow Strike -> deniable by any ally. Doom's data still names a
    // threshold, which the game no longer reads, so the Dire hero is not.
    m.rad_hero.hp = 200;
    m.rad_hero.max_hp = 1000;
    m.dire_hero.hp = 200;
    m.dire_hero.max_hp = 1000;
    for (bearer, caster, modifier_class) in [(10, 11, strike_mod), (11, 10, doom_mod)] {
        m.modifiers.push(ModSpec {
            parent_handle: Handle::new(bearer, 1).raw(),
            index: 0,
            serial_num: 1,
            modifier_class,
            ability_level: 1,
            creation_time: 99.0,
            duration: 16.0,
            caster_handle: Some(Handle::new(caster, 1).raw()),
            ability_handle: None,
        });
    }

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let deny_of = |idx: u32| {
        view.units
            .iter()
            .find(|u| u.id.index() == idx)
            .expect("unit present")
            .deny()
            .cloned()
    };

    assert_eq!(deny_of(20), Some(DenyEligibility::AnyAlly));
    assert_eq!(deny_of(21), None);
    assert_eq!(deny_of(22), Some(DenyEligibility::AnyAlly));
    assert_eq!(deny_of(23), None);
    assert_eq!(deny_of(10), Some(DenyEligibility::AnyAlly));
    assert_eq!(deny_of(11), None);
}

#[test]
fn a_scepter_that_an_alchemist_gave_is_a_blessing_of_its_hero() {
    let blessing_of = |modifier: &'static str| {
        let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
        let modifier_class = m.add_modifier_name(modifier);
        m.modifiers.push(ModSpec {
            parent_handle: Handle::new(10, 1).raw(),
            index: 0,
            serial_num: 1,
            modifier_class,
            ability_level: 1,
            creation_time: 99.0,
            duration: -1.0,
            caster_handle: Some(Handle::new(10, 1).raw()),
            ability_handle: None,
        });
        let replay = convert_and_validate(m.build());
        let seat = replay.snapshots[0].player(SlotId::of::<0>());
        let seat = seat.expect("Radiant seat");
        let unit = replay.snapshots[0]
            .units
            .iter()
            .find(|u| Some(u.id) == seat.unit)
            .expect("Radiant hero");
        let upgrades = seat.upgrades().expect("the full view tells them");
        (unit.upgrades.scepter, upgrades.scepter_blessing)
    };
    assert_eq!(blessing_of("modifier_item_kaya"), (false, false));
    assert_eq!(
        blessing_of("modifier_item_ultimate_scepter_consumed_alchemist"),
        (true, true)
    );
}

#[test]
fn objective_readiness_covers_shrine_outpost_watcher_and_twin_gate() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    // 7:10 game time -> shrines activated once (7:00 = 420s after 90s horn = 510s).
    m.base_server_tick = 520 * 30;
    m.game_start_time = 90.0;

    let guard_mod = m.add_modifier_name("modifier_watch_tower_invulnerable");
    let lamp_off_mod = m.add_modifier_name("modifier_lamp_off");

    let shrine = NpcSpec::new(30, CLS_SHRINE, TEAM_NEUTRAL, (500.0, 500.0));
    let mut open_outpost = NpcSpec::new(31, CLS_OUTPOST, TEAM_RADIANT, (600.0, 500.0));
    open_outpost.state64 = S2_INVULNERABLE;
    let mut guarded_outpost = NpcSpec::new(32, CLS_OUTPOST, TEAM_DIRE, (700.0, 500.0));
    guarded_outpost.state64 = S2_INVULNERABLE;
    let mut lit_watcher = NpcSpec::new(33, CLS_WATCHER, TEAM_NEUTRAL, (800.0, 500.0));
    lit_watcher.fow_team = TEAM_RADIANT;
    let off_watcher = NpcSpec::new(34, CLS_WATCHER, TEAM_NEUTRAL, (900.0, 500.0));
    let gate_a = NpcSpec::new(35, CLS_TWIN_GATE, TEAM_NEUTRAL, (-6000.0, 6000.0));
    let gate_b = NpcSpec::new(36, CLS_TWIN_GATE, TEAM_NEUTRAL, (6000.0, -6000.0));
    m.npcs = vec![
        shrine,
        open_outpost,
        guarded_outpost,
        lit_watcher,
        off_watcher,
        gate_a,
        gate_b,
    ];
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(32, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: guard_mod,
        ability_level: 0,
        creation_time: 90.0,
        duration: -1.0,
        caster_handle: None,
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(34, 1).raw(),
        index: 1,
        serial_num: 2,
        modifier_class: lamp_off_mod,
        ability_level: 0,
        creation_time: 515.0,
        duration: 120.0,
        caster_handle: None,
        ability_handle: None,
    });

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let ready_of = |idx: u32| {
        view.units
            .iter()
            .find(|u| u.id.index() == idx)
            .expect("objective present")
            .objective_ready
    };

    assert_eq!(
        ready_of(30),
        Some(ObjectiveReadiness {
            radiant: true,
            dire: true,
        })
    );
    assert_eq!(
        ready_of(31),
        Some(ObjectiveReadiness {
            radiant: false,
            dire: true,
        })
    );
    assert_eq!(
        ready_of(32),
        Some(ObjectiveReadiness {
            radiant: false,
            dire: false,
        })
    );
    assert_eq!(
        ready_of(33),
        Some(ObjectiveReadiness {
            radiant: false,
            dire: true,
        })
    );
    assert_eq!(
        ready_of(34),
        Some(ObjectiveReadiness {
            radiant: false,
            dire: false,
        })
    );
    assert_eq!(
        ready_of(35),
        Some(ObjectiveReadiness {
            radiant: true,
            dire: true,
        })
    );
}

#[test]
fn item_sell_price_and_alternate_action_match_shop_rules() {
    let mut m = SyntheticMatch::new(CLS_HERO_CLOCKWERK, CLS_HERO_LINA);
    m.base_server_tick = 200 * 30; // now_secs = 200.0
    m.game_start_time = 90.0;

    let blink_name = m.add_entity_name("item_blink");
    let force_name = m.add_entity_name("item_force_staff");
    let chainmail_name = m.add_entity_name("item_chainmail");
    let tp_name = m.add_entity_name("item_tpscroll");

    // Fresh Blink (bought 2s ago -> full 2250g refund, Fountain alternate action).
    let mut blink = ItemSpec::new(40, blink_name, 0);
    blink.purchased_price = 2250;
    blink.purchase_time = 198.0;
    // Stale Force Staff (bought 40s ago -> 50% refund = 1100g, SelfUnit alternate action).
    let mut force = ItemSpec::new(41, force_name, 0);
    force.purchased_price = 2200;
    force.purchase_time = 160.0;
    // Clockwerk Chainmail -> promoted to Aim::Unit + SelfUnit alternate action.
    let mut chainmail = ItemSpec::new(42, chainmail_name, 0);
    chainmail.purchased_price = 550;
    chainmail.purchase_time = 150.0;
    // Free TP scroll (valueless_charges = 1, force_unsellable = true -> sell_price: None, Fountain alt).
    let mut tp = ItemSpec::new(43, tp_name, 0);
    tp.charges = 1;
    tp.initial_charges = 1;
    tp.valueless_charges = 1;
    tp.force_unsellable = true;

    m.items = vec![blink, force, chainmail, tp];
    m.rad_hero.items = vec![
        (0, Handle::new(40, 1).raw()),
        (1, Handle::new(41, 1).raw()),
        (2, Handle::new(42, 1).raw()),
        (15, Handle::new(43, 1).raw()),
    ];

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let hero = view
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Clockwerk");

    let item0 = hero.items[0].as_ref().expect("Blink");
    assert_eq!(item0.sell_price(), Some(2250));
    assert_eq!(
        dotaoss_core::item_view_alternate_action(item0),
        Some(AlternateAction::Fountain)
    );

    let item1 = hero.items[1].as_ref().expect("Force Staff");
    assert_eq!(item1.sell_price(), Some(1100));
    assert_eq!(
        dotaoss_core::item_view_alternate_action(item1),
        Some(AlternateAction::SelfUnit)
    );

    let item2 = hero.items[2].as_ref().expect("Chainmail");
    assert_eq!(item2.sell_price(), Some(275));
    assert_eq!(
        dotaoss_core::item_view_alternate_action(item2),
        Some(AlternateAction::SelfUnit)
    );

    let tp_view = hero.town_portal.as_ref().expect("TP scroll");
    assert_eq!(tp_view.sell_price(), None);
    assert_eq!(
        dotaoss_core::item_view_alternate_action(tp_view),
        Some(AlternateAction::Fountain)
    );
}

#[test]
fn a_stack_of_scrolls_sells_once_no_charge_of_it_is_free() {
    let price = |charges, free| {
        let mut m = SyntheticMatch::new(CLS_HERO_CLOCKWERK, CLS_HERO_LINA);
        m.base_server_tick = 200 * 30;
        m.game_start_time = 90.0;
        let scroll = m.add_entity_name("item_tpscroll");
        let mut scrolls = ItemSpec::new(43, scroll, 0);
        scrolls.charges = charges;
        scrolls.initial_charges = 1;
        scrolls.valueless_charges = free;
        scrolls.purchased_price = 100;
        scrolls.purchase_time = 150.0;
        m.items = vec![scrolls];
        m.rad_hero.items = vec![(15, Handle::new(43, 1).raw())];
        let replay = convert_and_validate(m.build());
        let mut units = replay.snapshots[0].units.iter();
        let hero = units.find(|unit| unit.id.index() == 10).expect("Clockwerk");
        hero.town_portal.as_ref().expect("a scroll").sell_price()
    };
    assert_eq!(price(3, 0), Some(150));
    assert_eq!(price(3, 1), None);
}

#[test]
fn ability_enabled_and_alternate_action_reflect_activation_and_targeting() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_JUGGERNAUT);
    let am_break = m.add_entity_name("antimage_mana_break");
    let am_blink = m.add_entity_name("antimage_blink");
    let jugg_spin = m.add_entity_name("juggernaut_blade_fury");
    let jugg_omni = m.add_entity_name("juggernaut_omni_slash");

    // Passive ability -> enabled: Some(false)
    let ab_break = AbilitySpec::new(50, am_break, 1);
    // Learned active Blink -> enabled: Some(true), alternate_action: Some(Fountain)
    let ab_blink = AbilitySpec::new(51, am_blink, 2);
    // Unlearned Blade Fury (level 0) -> enabled: Some(false)
    let ab_spin = AbilitySpec::new(52, jugg_spin, 0);
    // Learned Omnislash deactivated by server (`m_bActivated = false`) -> enabled: Some(false)
    let mut ab_omni = AbilitySpec::new(53, jugg_omni, 1);
    ab_omni.activated = false;

    m.abilities = vec![ab_break, ab_blink, ab_spin, ab_omni];
    m.rad_hero.abilities = vec![Handle::new(50, 1).raw(), Handle::new(51, 1).raw()];
    m.dire_hero.abilities = vec![Handle::new(52, 1).raw(), Handle::new(53, 1).raw()];

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let am = view.units.iter().find(|u| u.id.index() == 10).expect("AM");
    let jugg = view
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Jugg");

    let find_ab = |u: &dotaoss_proto::UnitView, id: AbilityId| {
        u.abilities
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .expect("ability present")
    };

    assert_eq!(find_ab(am, AbilityId::MANA_BREAK).enabled(), Some(false));
    let am_blink = find_ab(am, AbilityId::ANTIMAGE_BLINK);
    assert_eq!(am_blink.enabled(), Some(true));
    assert_eq!(
        dotaoss_core::unit_ability_alternate_action(view, am, &am_blink),
        Some(AlternateAction::Fountain)
    );
    assert_eq!(find_ab(jugg, AbilityId::BLADE_FURY).enabled(), Some(false));
    assert_eq!(find_ab(jugg, AbilityId::OMNISLASH).enabled(), Some(false));
}

#[test]
fn unit_action_phase_active_item_and_activity_reflect_combat_and_movement() {
    let mut m = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    m.base_server_tick = 100 * 30; // now_secs = 100.0
    m.game_start_time = 90.0;

    let tp_name = m.add_entity_name("item_tpscroll");
    let mut tp = ItemSpec::new(40, tp_name, 0);
    tp.charges = 1;
    tp.channel_start = 99.5; // channeling TP for 0.5s = 15 ticks

    m.items = vec![tp];
    m.rad_hero.items = vec![(15, Handle::new(40, 1).raw())];
    m.rad_hero.move_speed = 550;
    m.rad_hero.state64 = S2_FLYING;

    // Dire AM is mid-attack windup (`m_NetworkActivity = 1503`, last attack was long ago).
    m.dire_hero.network_activity = 1503;
    m.dire_hero.last_attack_time = 90.0;

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let lina = view
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Lina");
    let am = view.units.iter().find(|u| u.id.index() == 11).expect("AM");

    assert_eq!(lina.active_item(), Some(ItemSlot::of::<15>()));
    assert_eq!(lina.action.map(|p| p.phase), Some(ActionPhase::Channel));
    #[cfg(feature = "viewer")]
    {
        assert_ne!(lina.activity.modifiers.bits & ActivityFlags::FLYING, 0);
        assert_ne!(lina.activity, ActivityView::default());
    }
    #[cfg(not(feature = "viewer"))]
    assert_eq!(lina.activity, ActivityView::default());

    assert_eq!(am.action.map(|p| p.phase), Some(ActionPhase::AttackWindup));
    #[cfg(feature = "viewer")]
    assert_ne!(am.activity, ActivityView::default());
    #[cfg(not(feature = "viewer"))]
    assert_eq!(am.activity, ActivityView::default());
}

#[test]
fn unit_template_and_summoned_by_identify_models_and_causes() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let creep_name = m.add_entity_name("npc_dota_creep_goodguys_melee");
    let tower_name = m.add_entity_name("npc_dota_goodguys_tower1_mid");
    let obs_name = m.add_entity_name("npc_dota_observer_wards");
    let plague_name = m.add_entity_name("npc_dota_venomancer_plague_ward_1");
    let plague_ab_name = m.add_entity_name("venomancer_plague_ward");
    let kill_mod = m.add_modifier_name("modifier_kill");

    let mut creep = NpcSpec::new(20, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0));
    creep.name_idx = Some(creep_name);
    let mut tower = NpcSpec::new(21, CLS_TOWER, TEAM_RADIANT, (-1544.0, -1408.0));
    tower.name_idx = Some(tower_name);
    let mut ward = NpcSpec::new(22, CLS_WARD_OBS, TEAM_RADIANT, (200.0, 0.0));
    ward.name_idx = Some(obs_name);
    ward.owner_handle = Handle::new(10, 1).raw();
    let mut plague = NpcSpec::new(23, CLS_PLAGUE_WARD, TEAM_RADIANT, (300.0, 0.0));
    plague.name_idx = Some(plague_name);
    plague.owner_handle = Handle::new(10, 1).raw();

    m.npcs = vec![creep, tower, ward, plague];
    m.abilities = vec![AbilitySpec::new(50, plague_ab_name, 1)];
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(23, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: kill_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: 40.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: Some(Handle::new(50, 1).raw()),
    });

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let unit = |idx: u32| {
        view.units
            .iter()
            .find(|u| u.id.index() == idx)
            .expect("unit")
    };

    assert_eq!(
        unit(10).template,
        UnitTemplateId::of_key("npc_dota_hero_antimage")
    );
    assert_eq!(
        unit(20).template,
        UnitTemplateId::of_key("npc_dota_creep_goodguys_melee")
    );
    assert_eq!(
        unit(21).template,
        UnitTemplateId::of_key("npc_dota_goodguys_tower1_mid")
    );
    assert_eq!(
        unit(22).summoned_by,
        Some(Inflictor::Item(ItemId::OBSERVER_WARD))
    );
    assert_eq!(
        unit(23).summoned_by,
        Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
    );
}

#[test]
fn illusion_emits_side_facts_images_before_snapshot() {
    let mut m = SyntheticMatch::new(CLS_HERO_PL, CLS_HERO_LINA);
    let ill_mod = m.add_modifier_name("modifier_illusion");

    // Cross-hero illusion on Radiant replicating Dire's Lina (idx 11).
    let mut ill = HeroSpec::new(12, CLS_HERO_LINA, TEAM_RADIANT, 0);
    ill.pos = (200.0, 200.0);
    ill.replicating_handle = Handle::new(11, 1).raw();
    m.extra_heroes.push(ill);
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(12, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: ill_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: 20.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: None,
    });

    let replay = convert_and_validate(m.build());
    assert!(
        !replay.side_facts.is_empty(),
        "illusion tick must emit ReplayRecord::SideFacts"
    );
    let first_tick = replay.snapshots[0].tick;
    let facts = replay
        .side_facts
        .iter()
        .find(|f| f.tick == first_tick)
        .expect("SideFacts matching snapshot tick");
    assert_eq!(
        facts.images,
        vec![(EntityId::new(12, 1), EntityId::new(11, 1))]
    );

    let facts_pos = replay
        .records
        .iter()
        .position(|r| matches!(r, ReplayRecord::SideFacts(f) if f.tick == first_tick))
        .expect("SideFacts record");
    let snap_pos = replay
        .records
        .iter()
        .position(
            |r| matches!(r, ReplayRecord::Msg(ServerMsg::Spectate(rec)) if rec.tick == first_tick),
        )
        .expect("Spectate record");
    assert_eq!(
        facts_pos + 1,
        snap_pos,
        "SideFacts must immediately precede its Snapshot"
    );
}

#[test]
fn shrine_and_lotus_pool_populate_gathering_progress() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    // 7:10 game time -> Shrine ready, Lotus pool has a lotus item.
    m.base_server_tick = 520 * 30;
    m.game_start_time = 90.0;

    let lotus_name = m.add_entity_name("item_famango");
    let mut lotus_item = ItemSpec::new(45, lotus_name, 0);
    lotus_item.charges = 1;
    m.items.push(lotus_item);

    // Radiant hero stands right next to Shrine; Dire hero stands right next to Lotus Pool.
    m.rad_hero.pos = (500.0, 500.0);
    m.dire_hero.pos = (-500.0, -500.0);
    let shrine = NpcSpec::new(30, CLS_SHRINE, TEAM_NEUTRAL, (500.0, 500.0));
    let mut pool = NpcSpec::new(31, CLS_LOTUS_POOL, TEAM_NEUTRAL, (-500.0, -500.0));
    pool.items = vec![(0, Handle::new(45, 1).raw())];
    m.npcs = vec![shrine, pool];

    m.extra_ticks.push(ExtraTick {
        server_tick: 520 * 30 + 2,
        ops: Vec::new(),
        msgs: Vec::new(),
    });
    m.extra_ticks.push(ExtraTick {
        server_tick: 520 * 30 + 4,
        ops: Vec::new(),
        msgs: Vec::new(),
    });

    let replay = convert_and_validate(m.build());
    let last = replay.snapshots.last().expect("snapshot");
    let shrine_u = last
        .units
        .iter()
        .find(|u| u.id.index() == 30)
        .expect("Shrine");
    let pool_u = last
        .units
        .iter()
        .find(|u| u.id.index() == 31)
        .expect("Pool");

    let sg = shrine_u.gathering.expect("Shrine gathering progress");
    assert_eq!(sg.side, Team::Radiant);
    assert!(sg.progress.count() > 0 && sg.progress <= sg.ticks);
    assert_eq!(sg.ticks.count(), dotaoss_core::SHRINE_COUNTDOWN_TICKS);

    let pg = pool_u.gathering.expect("Lotus Pool gathering progress");
    assert_eq!(pg.side, Team::Dire);
    assert!(pg.progress.count() > 0 && pg.progress <= pg.ticks);
    assert_eq!(pg.ticks.count(), dotaoss_core::FIRST_PLUCK_TICKS);
}

#[test]
fn a_used_item_sells_for_the_charges_it_has_left() {
    let mut m = SyntheticMatch::new(CLS_HERO_CLOCKWERK, CLS_HERO_LINA);
    m.base_server_tick = 200 * 30;
    m.game_start_time = 90.0;
    let sold = [
        ("item_tango", 1, 3, 15),
        ("item_tango", 3, 3, 45),
        ("item_infused_raindrop", 3, 6, 56),
        ("item_clarity", 2, 1, 60),
        ("item_magic_wand", 4, 0, 230),
    ];
    for (slot, (index, (name, charges, initial_charges, _))) in (40..).zip(sold).enumerate() {
        let mut item = ItemSpec::new(index, m.add_entity_name(name), 0);
        item.charges = charges;
        item.initial_charges = initial_charges;
        m.items.push(item);
        m.rad_hero.items.push((slot, Handle::new(index, 1).raw()));
    }

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let hero = view
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("hero");
    let told: Vec<_> = hero
        .items
        .iter()
        .flatten()
        .map(|item| item.sell_price())
        .collect();
    assert_eq!(told, sold.map(|(.., price)| Some(price)));
}

#[test]
fn a_lotus_pool_tells_its_countdown_though_its_entity_carries_no_lotuses() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    // 7:10 game time: the pool has grown twice.
    m.base_server_tick = 520 * 30;
    m.game_start_time = 90.0;
    m.dire_hero.pos = (-500.0, -500.0);
    m.npcs = vec![NpcSpec::new(
        31,
        CLS_LOTUS_POOL,
        TEAM_NEUTRAL,
        (-500.0, -500.0),
    )];
    m.extra_ticks.push(ExtraTick {
        server_tick: 520 * 30 + 2,
        ops: Vec::new(),
        msgs: Vec::new(),
    });

    let replay = convert_and_validate(m.build());
    let last = replay.snapshots.last().expect("snapshot");
    assert_eq!(last.pools[0].lotuses, 2);
    let pool = last.unit(last.pools[0].id).expect("Pool");
    let gathering = pool.gathering.expect("Lotus Pool gathering progress");
    assert_eq!(gathering.side, Team::Dire);
    assert_eq!(gathering.ticks.count(), dotaoss_core::FIRST_PLUCK_TICKS);
}

#[test]
fn ability_cast_event_populates_spatial_details_and_pause_tracks_pauser() {
    let mut m = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    m.base_server_tick = 100 * 30;
    m.game_start_time = 90.0;

    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let laguna_cl = m.add_combat_log_name("lina_laguna_blade");

    // Emit CombatLog ABILITY with target, level=2, location=(400, 300), visible to both teams.
    let cl_ability = pb_msg(&[
        pb_varint(1, 5), // DOTA_COMBATLOG_ABILITY
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(laguna_cl)),
        pb_varint(8, 1),  // is_attacker_hero
        pb_varint(10, 1), // is_target_hero
        pb_varint(11, 1), // visible radiant
        pb_varint(12, 1), // visible dire
        pb_f32(15, 100.0),
        pb_varint(20, 2), // ability_level = 2
        pb_f32(21, 400.0),
        pb_f32(22, 300.0),
        pb_varint(28, TEAM_RADIANT as u64),
        pb_varint(29, TEAM_DIRE as u64),
    ]);
    m.tick1_msgs
        .push((DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_ability));

    // Tick 2: player 0 sends ChatEvent PAUSED and game enters pause.
    let chat_paused = pb_msg(&[
        pb_varint(1, 34), // CHAT_MESSAGE_PAUSED
        pb_sint32(3, 0),  // playerid_1 = 0 -> SlotId::of::<0>()
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 100 * 30 + 2,
        ops: vec![DeltaEnt::Update(
            1,
            vec![
                (&[0, 1], Val::Bool(true)),
                (&[0, 3], Val::I32(100 * 30 + 2)),
            ],
        )],
        msgs: vec![(DOTA_UM_CHAT_EVENT, chat_paused)],
    });
    // Tick 3: unpause.
    m.extra_ticks.push(ExtraTick {
        server_tick: 100 * 30 + 62,
        ops: vec![DeltaEnt::Update(
            1,
            vec![
                (&[0, 1], Val::Bool(false)),
                (&[0, 2], Val::I32(60)),
                (&[0, 3], Val::I32(0)),
            ],
        )],
        msgs: Vec::new(),
    });

    let replay = convert_and_validate(m.build());
    let cast_ev = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::AbilityCast {
                ability,
                point,
                target,
                facing,
                level,
                audience,
                ..
            } if *ability == AbilityId::LAGUNA_BLADE => Some((
                *point,
                target.as_deref().copied(),
                *facing,
                *level,
                audience.as_deref().copied(),
            )),
            _ => None,
        })
        .expect("AbilityCast event for Laguna Blade");

    assert!(cast_ev.0.is_some(), "AbilityCast must carry cast point");
    assert_eq!(
        cast_ev.1,
        Some(EntityId::new(11, 1)),
        "AbilityCast must resolve target unit"
    );
    assert!(cast_ev.2.is_some(), "AbilityCast must carry caster facing");
    assert_eq!(cast_ev.3, Some(2), "AbilityCast must carry ability level");
    assert!(cast_ev.4.is_some(), "AbilityCast must carry SceneAudience");

    assert!(
        replay.pauses.len() >= 2,
        "pause entry and unpause must emit pause views"
    );
    assert_eq!(
        replay.pauses[0].1.paused_by,
        Some(SlotId::of::<0>()),
        "pause entry must attribute paused_by from CHAT_MESSAGE_PAUSED"
    );
    assert_eq!(
        replay.pauses[1].1.paused_by,
        Some(SlotId::of::<0>()),
        "pause resume must preserve paused_by"
    );
}

#[test]
fn pre_tick_pause_before_first_snapshot_is_preserved() {
    let mut m = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    m.base_server_tick = 100 * 30;
    m.game_start_time = 90.0;
    m.start_paused = true;
    let chat_paused = pb_msg(&[
        pb_varint(1, 34), // CHAT_MESSAGE_PAUSED
        pb_sint32(3, 0),  // SlotId::of::<0>()
    ]);
    m.tick1_msgs.push((DOTA_UM_CHAT_EVENT, chat_paused));
    // Unpause on the next tick so a real tick snapshot follows the pre-tick pause.
    m.extra_ticks.push(ExtraTick {
        server_tick: 100 * 30 + 60,
        ops: vec![DeltaEnt::Update(
            1,
            vec![
                (&[0, 1], Val::Bool(false)),
                (&[0, 2], Val::I32(60)),
                (&[0, 3], Val::I32(0)),
            ],
        )],
        msgs: Vec::new(),
    });
    let replay = convert_and_validate(m.build());
    assert!(
        replay.pauses.len() >= 2,
        "pre-tick pause entry and unpause must be preserved in replay, got {:?}",
        replay.pauses
    );
    assert_eq!(replay.pauses[0].0, replay.pauses[1].0);
    assert_eq!(
        replay.pauses[0].1.resume_countdown,
        dotaoss_proto::Ticks::ZERO
    );
    assert!(replay.pauses[1].1.resume_countdown > dotaoss_proto::Ticks::ZERO);
}

fn build_rich_buffered_test_demo() -> Vec<u8> {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let lsa_ent = m.add_entity_name("lina_light_strike_array");
    let ward_ent = m.add_entity_name("npc_dota_venomancer_plague_ward_3");
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");
    let lsa_cl = m.add_combat_log_name("lina_light_strike_array");
    let blink_cl = m.add_combat_log_name("item_blink");

    m.rad_hero.pos = (0.0, 0.0);
    m.rad_hero.network_activity = 1503;
    m.dire_hero.pos = (400.0, 0.0);
    m.abilities.push(AbilitySpec::new(50, lsa_ent, 2));
    m.dire_hero.abilities = vec![Handle::new(50, 1).raw()];

    // Tick 1 (server_tick 3000): Lina deals damage to AM.
    let dmg = pb_msg(&[
        pb_varint(1, 0), // DAMAGE
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(lsa_cl)),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_varint(13, 250),
        pb_f32(15, 100.0),
        pb_varint(28, TEAM_DIRE as u64),
        pb_varint(29, TEAM_RADIANT as u64),
        pb_varint(49, 2), // MAGICAL
    ]);
    m.tick1_msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, dmg));

    // Tick 2 (server_tick 3002): Dire Lina casts Light Strike Array + AM blinks + summon spawns.
    let cast_ord = encode_order_cast_pos(6, 11, 50, 100.0, 0.0);
    let cl_lsa = encode_combat_log_ability(lina_cl, None, lsa_cl, TEAM_DIRE as u32, false, 100.06);
    let cl_blink = pb_msg(&[
        pb_varint(1, 6), // ITEM
        pb_varint(4, u64::from(am_cl)),
        pb_varint(6, u64::from(blink_cl)),
        pb_varint(8, 1),
        pb_f32(15, 100.06),
        pb_varint(28, TEAM_RADIANT as u64),
    ]);
    let mut ward = NpcSpec::new(25, CLS_PLAGUE_WARD, TEAM_RADIANT, (200.0, 100.0));
    ward.name_idx = Some(ward_ent);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Create(25, CLS_PLAGUE_WARD, ward.fields()),
            DeltaEnt::Update(10, pos_updates(1100.0, 0.0)),
        ],
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, cast_ord),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_lsa),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_blink),
        ],
    });

    // Tick 3 (server_tick 3004): AM dies to Lina (triggers Died + viewer DeathPose & DeathRecap).
    let cl_death = pb_msg(&[
        pb_varint(1, 4), // DEATH
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(lsa_cl)),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_f32(15, 100.13),
        pb_varint(28, TEAM_DIRE as u64),
        pb_varint(29, TEAM_RADIANT as u64),
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (HERO_LIFE_STATE, Val::I32(2)),
                    (HERO_HP, Val::I32(0)),
                    (HERO_RESPAWN_TIME, Val::F32(120.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(20))]),
        ],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_death)],
    });

    // Tick 4 (server_tick 3960, +32s later): crosses the 30-second keyframe interval.
    m.extra_ticks.push(ExtraTick {
        server_tick: 3960,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (HERO_LIFE_STATE, Val::I32(0)),
                    (HERO_HP, Val::I32(1000)),
                    (HERO_RESPAWN_TIME, Val::F32(0.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(0))]),
        ],
        msgs: Vec::new(),
    });

    m.build()
}

fn decode_drp_bytes_and_validate(bytes: &[u8]) -> (Vec<ReplayRecord>, usize) {
    use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
    use dotaoss_core::projection::SideProjector;
    use dotaoss_proto::FrameReader;
    use dotaoss_replay::reader::UnpackedReplay;
    use std::io::{Cursor, Read};

    let mut unpacked = UnpackedReplay::new(Cursor::new(bytes.to_vec()));
    let mut reader = FrameReader::new();
    let mut chunk = vec![0u8; 64 * 1024];
    let mut full_session: Option<ClientSession> = None;
    let mut projectors = [
        SideProjector::for_replay(Team::Radiant),
        SideProjector::for_replay(Team::Dire),
    ];
    let mut team_sessions: Option<[ClientSession; 2]> = None;
    let mut join = dotaoss_replay::keyframes::JoinSkip::default();
    let mut records = Vec::new();
    let mut keyframes = 0usize;

    loop {
        let Some(record) = reader
            .next_message::<ReplayRecord>()
            .expect("decode record")
        else {
            let limit = chunk.len().min(reader.remaining_room());
            let n = unpacked.read(&mut chunk[..limit]).expect("decompress");
            if n == 0 {
                assert!(reader.is_empty(), "trailing partial frame");
                break;
            }
            reader.push(&chunk[..n]).expect("push");
            continue;
        };
        if matches!(record, ReplayRecord::Keyframe { .. }) {
            keyframes += 1;
        }
        if !join.admits(&record) {
            continue;
        }
        records.push(record.clone());

        for (side, projector) in projectors.iter_mut().enumerate() {
            let Some(message) = projector.project_record(&record) else {
                continue;
            };
            if let Some(sessions) = team_sessions.as_mut() {
                sessions[side]
                    .ingest(message, &mut ())
                    .expect("team ClientSession must validate");
            }
        }
        if let ReplayRecord::Msg(msg) = record {
            if let ServerMsg::MatchStart { ref info } = msg {
                let st = MatchStatic::new(info).expect("MatchStatic");
                let dire_slot = st
                    .roster()
                    .iter()
                    .find(|p| p.team == Team::Dire)
                    .expect("dire pick")
                    .slot;
                full_session = Some(ClientSession::spectator(
                    st.clone(),
                    SessionOptions::default(),
                ));
                team_sessions = Some([
                    ClientSession::seat(
                        st.clone(),
                        SlotId::of::<0>(),
                        None,
                        SessionOptions::default(),
                    )
                    .expect("rad seat"),
                    ClientSession::seat(st, dire_slot, None, SessionOptions::default())
                        .expect("dire seat"),
                ]);
            } else if let Some(s) = full_session.as_mut() {
                s.ingest(msg, &mut ())
                    .expect("full ClientSession must validate");
            }
        }
    }

    (records, keyframes)
}

#[test]
fn convert_reader_buffered_matches_file_and_skips_trailer_and_keyframes_when_disabled() {
    use dotaoss_dem_convert::{
        ConvertOptions, convert_buffered, convert_file, convert_reader_buffered,
    };
    use dotaoss_proto::{REPLAY_HEADER_LEN, ReplayHeader, decode_replay_header};
    use std::io::Cursor;

    let dem = build_rich_buffered_test_demo();
    let dir = std::env::temp_dir().join(format!(
        "dotaoss-buffered-reader-test-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let dem_path = dir.join("sample.dem");
    let drp_path = dir.join("sample.drp");
    std::fs::write(&dem_path, &dem).expect("write dem");

    // 1. `trailer: true` — in-memory reader output is byte-identical to `convert_buffered` and
    //    `convert_file`, carries the current `BUILD_ID`, and embeds an `Origin::DotaDem` trailer.
    let with_trailer = ConvertOptions {
        max_input_bytes: dotaoss_dem_convert::DEFAULT_MAX_INPUT_BYTES,
        max_unpacked_dem_bytes: dotaoss_dem_convert::DEFAULT_MAX_UNPACKED_DEM_BYTES,
        max_drp_bytes: None,
        max_ticks: dotaoss_dem_convert::DEFAULT_MAX_TICKS,
        trailer: true,
        meta_path: None,
        anonymize_names: true,
        dota_highlights: None,
    };
    let (reader_stats, reader_bytes) =
        convert_reader_buffered(Cursor::new(&dem), &with_trailer).expect("reader buffered");
    let (file_stats, file_buf) =
        convert_buffered(&dem_path, &with_trailer).expect("convert_buffered");
    convert_file(&dem_path, &drp_path, &with_trailer).expect("convert_file");
    let disk_bytes = std::fs::read(&drp_path).expect("read disk drp");

    assert!(!reader_stats.truncated);
    assert_eq!(reader_stats.match_id, file_stats.match_id);
    assert_eq!(reader_stats.input_bytes, dem.len() as u64);
    assert_eq!(reader_stats.output_drp_bytes, reader_bytes.len() as u64);
    assert_eq!(
        reader_stats.output_unpacked_bytes,
        file_stats.output_unpacked_bytes
    );

    assert_eq!(
        decode_replay_header(
            reader_bytes[..REPLAY_HEADER_LEN]
                .try_into()
                .expect("replay header len"),
        ),
        Ok(ReplayHeader::current(dotaoss_core::BUILD_ID)),
        "buffered replay must carry current BUILD_ID header"
    );
    assert_eq!(reader_bytes, file_buf.replay);
    assert_eq!(reader_bytes, disk_bytes);

    let trailer = dotaoss_replay::trailer::find(&mut Cursor::new(&reader_bytes))
        .expect("scan trailer")
        .expect("embedded trailer");
    let meta = dotaoss_replay::meta::decode(&trailer).expect("decode trailer meta");
    assert_eq!(meta.origin, dotaoss_replay::meta::Origin::DotaDem);
    let (_, keyframes_with_trailer) = decode_drp_bytes_and_validate(&reader_bytes);
    assert!(
        keyframes_with_trailer >= 1,
        "spanning >30s with trailer=true must emit at least one join keyframe"
    );

    // 2. `trailer: false` — skips embedded trailer and 30s keyframe buffer cloning while
    //    producing a valid `.drp` stream accepted by UnpackedReplay + SideProjector + ClientSession.
    let no_trailer = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let (fast_stats, fast_bytes) =
        convert_reader_buffered(Cursor::new(&dem), &no_trailer).expect("fast reader buffered");
    let (fast_file_stats, fast_file_buf) =
        convert_buffered(&dem_path, &no_trailer).expect("fast buffered");
    assert_eq!(fast_bytes, fast_file_buf.replay);
    assert!(
        fast_file_buf.meta.is_empty(),
        "trailer=false in buffered mode skips metadata recording"
    );
    assert!(!fast_stats.truncated);
    assert_eq!(fast_stats.match_id, fast_file_stats.match_id);
    assert_eq!(fast_stats.input_bytes, dem.len() as u64);
    assert_eq!(fast_stats.output_drp_bytes, fast_bytes.len() as u64);
    assert_eq!(
        decode_replay_header(
            fast_bytes[..REPLAY_HEADER_LEN]
                .try_into()
                .expect("replay header len"),
        ),
        Ok(ReplayHeader::current(dotaoss_core::BUILD_ID))
    );
    assert!(
        dotaoss_replay::trailer::find(&mut Cursor::new(&fast_bytes))
            .expect("scan fast trailer")
            .is_none(),
        "trailer=false must omit the embedded trailer"
    );
    let (records, keyframes_no_trailer) = decode_drp_bytes_and_validate(&fast_bytes);
    assert_eq!(
        keyframes_no_trailer, 0,
        "trailer=false in buffered mode must skip 30s keyframe emission"
    );
    assert!(
        records
            .iter()
            .any(|r| matches!(r, ReplayRecord::Msg(ServerMsg::Spectate(..)))),
        "buffered stream without trailer must still contain validated snapshots"
    );

    std::fs::remove_dir_all(&dir).expect("cleanup temp dir");
}

#[test]
fn minimal_and_viewer_builds_emit_identical_gameplay_stream() {
    use dotaoss_dem_convert::{ConvertOptions, convert_reader_buffered};
    use sha2::{Digest, Sha256};
    use std::io::Cursor;

    let dem = build_rich_buffered_test_demo();
    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let (stats, bytes) =
        convert_reader_buffered(Cursor::new(&dem), &opts).expect("convert buffered");
    assert!(!stats.truncated);
    assert_eq!(stats.input_bytes, dem.len() as u64);
    let (records, keyframes) = decode_drp_bytes_and_validate(&bytes);
    assert_eq!(keyframes, 0);

    let is_viewer_only_event = |ev: &EventKind| {
        matches!(
            ev,
            EventKind::Proc { .. }
                | EventKind::UnitSpawned { .. }
                | EventKind::UnitRespawned { .. }
                | EventKind::PositionDiscontinuity { .. }
        )
    };

    let mut viewer_cameras = 0usize;
    let mut viewer_events = 0usize;
    let mut viewer_activities = 0usize;
    let mut viewer_recaps = 0usize;
    let mut gameplay_snapshots = 0usize;
    let mut gameplay_orders = 0usize;
    let mut gameplay_damaged = 0usize;
    let mut gameplay_died = 0usize;
    let mut gameplay_casts = 0usize;

    let mut hasher = Sha256::new();
    let mut buf = Vec::new();
    for record in records {
        match record {
            ReplayRecord::Camera { .. } => {
                viewer_cameras += 1;
                continue;
            }
            ReplayRecord::Orders { ref orders, .. } => {
                gameplay_orders += orders.len();
                buf.clear();
                dotaoss_proto::encode_frame(&record, &mut buf).expect("encode orders");
                hasher.update(&buf);
            }
            ReplayRecord::Msg(ServerMsg::Spectate(mut full)) => {
                gameplay_snapshots += 1;
                for unit in &mut full.view.units {
                    if unit.activity != ActivityView::default() {
                        viewer_activities += 1;
                        unit.activity = ActivityView::default();
                    }
                }
                for player in &mut full.view.players {
                    if let Some(kit) = player.kit_mut()
                        && kit.recap.take().is_some()
                    {
                        viewer_recaps += 1;
                    }
                }
                let mut gameplay_evs = Vec::with_capacity(full.events.len());
                for mut ev in full.events {
                    if is_viewer_only_event(&ev) {
                        viewer_events += 1;
                        continue;
                    }
                    match &mut ev {
                        EventKind::Damaged { .. } => gameplay_damaged += 1,
                        EventKind::Died { pose, audience, .. } => {
                            if pose.take().is_some() {
                                viewer_events += 1;
                            }
                            *audience = None;
                            gameplay_died += 1;
                        }
                        EventKind::AbilityCast { .. } => gameplay_casts += 1,
                        _ => {}
                    }
                    gameplay_evs.push(ev);
                }
                full.events = gameplay_evs;
                buf.clear();
                dotaoss_proto::encode_frame(
                    &ReplayRecord::Msg(ServerMsg::Spectate(full)),
                    &mut buf,
                )
                .expect("encode canonical spectate");
                hasher.update(&buf);
            }
            other => {
                buf.clear();
                dotaoss_proto::encode_frame(&other, &mut buf).expect("encode gameplay record");
                hasher.update(&buf);
            }
        }
    }

    assert!(gameplay_snapshots >= 4, "must emit snapshots across ticks");
    assert!(gameplay_orders >= 1, "must emit gameplay orders");
    assert!(gameplay_damaged >= 1, "must emit gameplay Damaged events");
    assert!(gameplay_died >= 1, "must emit gameplay Died events");
    assert!(gameplay_casts >= 1, "must emit gameplay AbilityCast events");

    #[cfg(feature = "viewer")]
    {
        assert!(
            viewer_activities > 0,
            "viewer build must emit non-default unit activity"
        );
        assert!(
            viewer_events >= 3,
            "viewer build must emit UnitSpawned/PositionDiscontinuity/UnitDeathPose, got {viewer_events}"
        );
        assert!(
            viewer_recaps >= 1,
            "viewer build must populate dead-hero death recap"
        );
    }

    #[cfg(not(feature = "viewer"))]
    {
        assert_eq!(
            viewer_cameras, 0,
            "minimal build must emit zero Camera records"
        );
        assert_eq!(
            viewer_events, 0,
            "minimal build must emit zero viewer-only events"
        );
        assert_eq!(
            viewer_activities, 0,
            "minimal build must leave UnitView::activity defaulted"
        );
        assert_eq!(
            viewer_recaps, 0,
            "minimal build must leave dead-hero Kit::recap None"
        );
    }

    // Pinned canonical SHA-256 over `(MatchStart, Orders, SideFacts, WorldView [without
    // activity/recap], gameplay Events, MatchOver)` — guarantees `--no-default-features` and
    // `feature = "viewer"` emit bit-identical gameplay streams!
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    const EXPECTED_GAMEPLAY_DIGEST: &str =
        "d08070b84af7521fbfb1dd892c0b08aa852174c859932d50aa9e64e0f072fa1c";
    assert_eq!(
        digest, EXPECTED_GAMEPLAY_DIGEST,
        "canonical gameplay stream digest must match identically under minimal and viewer builds (viewer_cameras={viewer_cameras})"
    );
}

#[test]
fn convert_reader_buffered_surfaces_truncation_and_match_id_in_stats() {
    use dotaoss_dem_convert::{ConvertOptions, convert_reader_buffered};
    use std::io::Cursor;

    let dem = build_rich_buffered_test_demo();
    let full_opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let (full_stats, full_bytes) =
        convert_reader_buffered(Cursor::new(&dem), &full_opts).expect("full buffered");
    assert!(!full_stats.truncated);
    assert!(full_bytes.len() > 256);

    // Cap output far below the full `.drp` size so ReplayWriter truncates mid-stream.
    let capped_opts = ConvertOptions {
        trailer: false,
        max_drp_bytes: Some(256),
        ..ConvertOptions::default()
    };
    let (capped_stats, capped_bytes) =
        convert_reader_buffered(Cursor::new(&dem), &capped_opts).expect("capped buffered");
    assert!(
        capped_stats.truncated,
        "convert_reader_buffered must surface ReplayWriter truncation via ConvertStats::truncated"
    );
    assert_eq!(capped_stats.match_id, full_stats.match_id);
    assert_eq!(capped_stats.output_drp_bytes, capped_bytes.len() as u64);
    assert!(capped_bytes.len() <= 256);
}

#[test]
fn convert_reader_buffered_enforces_max_input_bytes_on_empty_zstd_frames() {
    use dotaoss_dem_convert::{ConvertError, ConvertOptions, convert_reader_buffered};
    use std::io::Cursor;

    // Repeated valid empty Zstandard frames decompress to 0 unpacked bytes, so an unpacked-byte
    // cap alone would never trip; the compressed-input `BoundedReader` must reject them.
    let empty_frame = zstd::stream::encode_all(&[][..], 3).expect("encode empty zstd frame");
    assert!(!empty_frame.is_empty());
    let mut bomb = Vec::new();
    while bomb.len() <= 1024 {
        bomb.extend_from_slice(&empty_frame);
    }

    let opts = ConvertOptions {
        max_input_bytes: 256,
        trailer: false,
        ..ConvertOptions::default()
    };
    let err = convert_reader_buffered(Cursor::new(&bomb), &opts)
        .expect_err("compressed stream past max_input_bytes must fail");
    assert!(
        matches!(
            err,
            ConvertError::InputTooLarge {
                size: 257,
                limit: 256
            }
        ),
        "expected InputTooLarge {{ size: 257, limit: 256 }}, got {err:?}"
    );
}
