//! RED parity contracts for `dotaoss_dem_convert`:
//! item procs (Abyssal Blade active false positive, MagicBlock passive procs),
//! borrowed-ability learnability, Shrine aura teardown, lane creep and Escape Act
//! aggro projection, death recap attribution/fallback, and pause-freeze building bounty.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, EffectId, EventKind, Inflictor, ItemId, ObjectiveReadiness, Order, RecordedOrder,
    StatusFlags, Team, Ticks, UnitKind,
};
#[cfg(feature = "viewer")]
use dotaoss_proto::{HeroId, RecapAttacker, SlotId};

// ============================================================================
// DC-248: Active Abyssal Blade cast (Overwhelm) applying modifier_bashed must
//         not emit a false-positive passive EventKind::ItemProc
//         (`convert/item_procs.rs:475`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: item_procs::modifier_proc emits a false passive ItemProc alongside ItemUsed when active Abyssal Blade Overwhelm applies modifier_bashed"]
fn active_abyssal_blade_cast_does_not_emit_false_item_proc() {
    let abyssal = dotaoss_core::item_by_key("item_abyssal_blade").expect("abyssal id");
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let abyssal_h = demo.give_rad_item(40, 0, "item_abyssal_blade");
    let bash_cls = demo.add_modifier_name("modifier_bashed");
    demo.combat_log_names = vec![
        "npc_dota_hero_antimage",
        "npc_dota_hero_lina",
        "item_abyssal_blade",
    ];

    let mut bash = ModSpec::new(Handle::new(11, 1).raw(), 1, bash_cls);
    bash.caster_handle = Some(Handle::new(10, 1).raw());
    bash.ability_handle = Some(abyssal_h);
    bash.creation_time = 100.067;
    bash.duration = 1.6;
    let bash_blob = bash.encode();

    let item_log = encode_combat_log_item_ex(
        0,
        Some(1),
        2,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.067,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(11, vec![(&[4], Val::U64(S2_STUNNED))])],
        msgs: vec![
            (
                SVC_UPDATE_STRING_TABLE,
                update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&bash_blob))]),
            ),
            (
                DOTA_UM_COMBAT_LOG_BULK_DATA,
                encode_combat_log_bulk(&[item_log]),
            ),
        ],
    });

    let replay = convert_and_validate(demo.build());
    let used = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::ItemUsed { item, caster: Some(c), .. }
                    if *item == abyssal && c.index() == 10
            )
        });
    assert!(
        used,
        "setup sanity: active Abyssal Blade must emit EventKind::ItemUsed"
    );
    let lina_bashed = replay.snapshots.iter().any(|snap| {
        snap.units.iter().any(|u| {
            u.id.index() == 11
                && u.effects.iter().any(|e| {
                    e.id == EffectId::BASHED && e.inflictor == Some(Inflictor::Item(abyssal))
                })
        })
    });
    assert!(
        lina_bashed,
        "setup sanity: target Lina must wear modifier_bashed inflicted by Abyssal Blade"
    );

    let false_procs: Vec<_> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter(|ev| {
            matches!(
                ev,
                EventKind::Proc {
                    inflictor: dotaoss_proto::Inflictor::Item(item),
                    ..
                } if *item == abyssal
            )
        })
        .collect();
    assert!(
        false_procs.is_empty(),
        "active Abyssal Blade cast must not also emit passive EventKind::ItemProc, got {false_procs:?}"
    );
}

// ============================================================================
// DC-249: Infused Raindrops and Dandelion Amulet passive MagicBlock activations
//         must emit EventKind::ItemProc (`convert/item_procs.rs:350`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: ItemProcs omits passive MagicBlock charge-drop and cooldown detection, dropping EventKind::ItemProc for Infused Raindrops and Dandelion Amulet"]
fn infused_raindrops_and_dandelion_amulet_magic_block_emit_item_proc() {
    let dandelion = dotaoss_core::item_by_key("item_dandelion_amulet").expect("dandelion id");
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let raindrop_name = demo.add_entity_name("item_infused_raindrop");
    let mut raindrop = ItemSpec::new(40, raindrop_name, 0);
    raindrop.current_charges = 6;
    raindrop.cooldown = 0.0;
    demo.items.push(raindrop);
    demo.rad_hero.items.push((0, Handle::new(40, 1).raw()));

    let dandelion_name = demo.add_entity_name("item_dandelion_amulet");
    let mut amu = ItemSpec::new(41, dandelion_name, 0);
    amu.cooldown = 0.0;
    demo.items.push(amu);
    demo.rad_hero.items.push((16, Handle::new(41, 1).raw()));

    demo.combat_log_names = vec![
        "npc_dota_hero_lina",
        "npc_dota_hero_antimage",
        "lina_dragon_slave",
    ];
    let magic_hit = encode_combat_log_damage_ex(
        0,
        1,
        Some(2),
        120,
        2, // DOTA_DAMAGE_TYPE_MAGICAL
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.067,
    );

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                40,
                vec![(&[2], Val::F32(7.0)), (&[4], Val::I32(5))], // cooldown + charge drop 6 -> 5
            ),
            DeltaEnt::Update(41, vec![(&[2], Val::F32(12.0))]), // cooldown activation
        ],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[magic_hit]),
        )],
    });

    let replay = convert_and_validate(demo.build());
    assert!(
        replay.snapshots.len() >= 2,
        "setup sanity: at least two snapshots emitted"
    );
    let before = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("rad before");
    let after = replay.snapshots[1]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("rad after");
    assert_eq!(
        before.items[0].as_ref().and_then(|i| i.charges),
        Some(6),
        "setup sanity: Raindrops starts at 6 charges"
    );
    assert_eq!(
        after.items[0].as_ref().and_then(|i| i.charges),
        Some(5),
        "setup sanity: Raindrops drops to 5 charges"
    );
    assert!(
        after.items[0]
            .as_ref()
            .is_some_and(|i| i.cooldown_left().count() > 0),
        "setup sanity: Raindrops enters cooldown"
    );
    assert!(
        after
            .neutral
            .is_some_and(|n| n.artifact == Some(dandelion) && n.cooldown_left().count() > 0),
        "setup sanity: Dandelion Amulet enters cooldown"
    );
    assert!(
        replay
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| matches!(ev, EventKind::Damaged { target, .. } if target.index() == 10)),
        "setup sanity: magical damage hit emitted"
    );

    let proc_items: Vec<ItemId> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::Proc {
                inflictor: dotaoss_proto::Inflictor::Item(item),
                carrier: Some(c),
                ..
            } if c.index() == 10 => Some(item),
            _ => None,
        })
        .collect();
    assert!(
        proc_items.contains(&ItemId::INFUSED_RAINDROP) && proc_items.contains(&dandelion),
        "passive MagicBlock activations must emit EventKind::ItemProc for Infused Raindrops and Dandelion Amulet, got {proc_items:?}"
    );
}

// ============================================================================
// DC-250: Rubick stolen (`m_bStolen`) and Morphling morphed (`m_bReplicated`)
//         abilities must report `learnable: Some(false)` (`kit.rs:1299`).
// ============================================================================

#[test]
fn rubick_stolen_and_morphling_morphed_abilities_report_learnable_false() {
    let mut demo = SyntheticDemo::new(HERO_RUBICK, HERO_MORPHLING);
    demo.rad_hero.level = 10;
    demo.rad_hero.ability_points = 1;
    demo.give_rad_ability(30, "rubick_telekinesis", 1);
    demo.give_rad_ability(31, "rubick_fade_bolt", 1);
    demo.give_rad_ability(32, "rubick_arcane_supremacy", 1);
    demo.give_rad_ability(33, "rubick_spell_steal", 1);
    let stolen_name = demo.add_entity_name("lina_dragon_slave");
    let mut stolen = AbilitySpec::new(34, stolen_name, 1);
    stolen.stolen = true;
    demo.abilities.push(stolen);
    demo.rad_hero.abilities.push(Handle::new(34, 1).raw());

    demo.dire_hero.level = 10;
    demo.dire_hero.ability_points = 1;
    demo.give_dire_ability(35, "morphling_waveform", 1);
    demo.give_dire_ability(36, "morphling_replicate", 1);
    let morph_toggle_name = demo.add_entity_name("morphling_morph_replicate");
    let mut morph_toggle = AbilitySpec::new(37, morph_toggle_name, 1);
    morph_toggle.hidden = false;
    demo.abilities.push(morph_toggle);
    demo.dire_hero.abilities.push(Handle::new(37, 1).raw());

    let replicated_name = demo.add_entity_name("lina_light_strike_array");
    let mut replicated = AbilitySpec::new(38, replicated_name, 1);
    replicated.replicated = true;
    demo.abilities.push(replicated);
    demo.dire_hero.abilities.push(Handle::new(38, 1).raw());

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.last().expect("snapshot");

    let rubick = snap
        .units
        .iter()
        .find(|u| u.id.index() == 10 && u.kind == UnitKind::Hero)
        .expect("Rubick");
    let fade_bolt = rubick
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::FADE_BOLT)
        .expect("setup sanity: Rubick native Fade Bolt");
    assert_eq!(
        fade_bolt.learnable(),
        Some(true),
        "setup sanity: Rubick native level-1 Fade Bolt is learnable with 1 unspent point"
    );
    let stolen_view = rubick
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::DRAGON_SLAVE)
        .expect("setup sanity: stolen Dragon Slave appears on Rubick bar");

    let morphling = snap
        .units
        .iter()
        .find(|u| u.id.index() == 11 && u.kind == UnitKind::Hero)
        .expect("Morphling");
    let morphed_view = morphling
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::LIGHT_STRIKE_ARRAY)
        .expect("setup sanity: replicated Light Strike Array appears on Morphling bar");

    assert_eq!(
        stolen_view.learnable(),
        Some(false),
        "Rubick stolen spell must report learnable: Some(false)"
    );
    assert_eq!(
        morphed_view.learnable(),
        Some(false),
        "Morphling replicated spell must report learnable: Some(false)"
    );
}

// ============================================================================
// DC-251: Claimed Shrine of Wisdom must strip EffectId::XP_FOUNTAIN_AURA on
//         the exact EventKind::ShrineActivated tick (`convert.rs:3461`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: convert.rs clears objective_ready and gathering on ShrineActivated without removing EffectId::XP_FOUNTAIN_AURA previously added by settle_objective"]
fn claimed_shrine_of_wisdom_strips_xp_fountain_aura_on_activation_tick() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    // 7:10 game time (430s after game_start_time=90s -> server_tick = 15600 = 520s) so Shrine is ready.
    demo.base_server_tick = 15_600;
    demo.game_start_time = 90.0;
    demo.rad_hero.pos = (100.0, 0.0);

    let shrine_cls = demo.register_npc_class("CDOTA_BaseNPC_XP_Fountain");
    let mut shrine = NpcSpec::new(50, shrine_cls, TEAM_NEUTRAL, (100.0, 0.0));
    shrine.hp = 100;
    shrine.max_hp = 100;
    demo.npcs.push(shrine);

    // Tick 15602: Radiant hero claims the Shrine (m_iWisdomShrinesTaken 0 -> 1 + chat announcement).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 15_602,
        ops: vec![DeltaEnt::Update(3, vec![(&[2, 0, 4], Val::I32(1))])],
        msgs: vec![(DOTA_UM_CHAT_EVENT, encode_chat_event_wisdom(0, 280))],
    });

    let replay = convert_and_validate(demo.build());
    assert!(
        replay.snapshots.len() >= 2,
        "setup sanity: at least two snapshots emitted"
    );

    let before_shrine = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 50 && u.kind == UnitKind::Shrine)
        .expect("setup sanity: Shrine of Wisdom on snapshot 0");
    assert_eq!(
        before_shrine.objective_ready,
        Some(ObjectiveReadiness {
            radiant: true,
            dire: true,
        }),
        "setup sanity: Shrine is ready before activation"
    );
    assert!(
        before_shrine
            .effects
            .iter()
            .any(|e| e.id == EffectId::XP_FOUNTAIN_AURA),
        "setup sanity: ready Shrine wears XP_FOUNTAIN_AURA before activation"
    );

    let activated_idx = replay
        .events
        .iter()
        .position(|(_, evs)| {
            evs.iter().any(|ev| {
                matches!(
                    ev,
                    EventKind::ShrineActivated { unit, team: Team::Radiant, xp: 280, .. }
                        if unit.index() == 50
                )
            })
        })
        .expect("setup sanity: EventKind::ShrineActivated must be emitted");

    let claimed_shrine = replay.snapshots[activated_idx]
        .units
        .iter()
        .find(|u| u.id.index() == 50 && u.kind == UnitKind::Shrine)
        .expect("Shrine on activation snapshot");
    assert_eq!(
        claimed_shrine.objective_ready,
        Some(ObjectiveReadiness {
            radiant: false,
            dire: false,
        }),
        "setup sanity: activation tick clears objective_ready"
    );
    assert!(
        !claimed_shrine
            .effects
            .iter()
            .any(|e| e.id == EffectId::XP_FOUNTAIN_AURA),
        "claimed Shrine of Wisdom must strip EffectId::XP_FOUNTAIN_AURA on the ShrineActivated tick"
    );
}

// ============================================================================
// DC-252: Enemy hero inside Ringmaster Escape Act must not provoke
//         AggroView::aggressive (`convert/aggro.rs:433`).
// ============================================================================

#[test]
fn ringmaster_escape_act_boxed_enemy_does_not_provoke_aggressive_stance() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (100.0, 0.0);
    // Escape Act applies SILENCED | MUTED | DISARMED without INVULNERABLE/UNTARGETABLE/OUT_OF_GAME.
    demo.dire_hero.state64 = S2_SILENCED | S2_MUTED | S2_DISARMED;

    let box_cls = demo.add_modifier_name("modifier_ringmaster_the_box_buff");
    let mut boxed = ModSpec::new(Handle::new(11, 1).raw(), 1, box_cls);
    boxed.duration = 3.2;
    demo.modifiers.push(boxed);

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.last().expect("snapshot");
    let lina = snap
        .units
        .iter()
        .find(|u| u.id.index() == 11 && u.kind == UnitKind::Hero)
        .expect("Dire Lina");
    assert!(
        lina.effects
            .iter()
            .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT),
        "setup sanity: Dire Lina wears RINGMASTER_ESCAPE_ACT"
    );
    assert_eq!(
        lina.statuses.bits
            & (StatusFlags::INVULNERABLE | StatusFlags::UNTARGETABLE | StatusFlags::OUT_OF_GAME),
        0,
        "setup sanity: Escape Act does not set INVULNERABLE/UNTARGETABLE/OUT_OF_GAME"
    );

    let am_aggro = snap.aggro.iter().find(|a| a.unit.index() == 10);
    assert!(
        !am_aggro.is_some_and(|a| a.aggressive),
        "enemy hero boxed in Ringmaster Escape Act must not set AggroView::aggressive = true, got {am_aggro:?}"
    );
}

// ============================================================================
// DC-253: Pre-5:00 isolated lane creep must not gain AggroView::held_for > 0
//         from an enemy hero attack order (`convert/aggro.rs:129`).
// ============================================================================

#[test]
fn pre_five_minute_isolated_lane_creep_does_not_gain_aggro_hold() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    // 0:15 game time (15s after game_start_time=90s -> server_tick = 3150 = 105s < 5:00 free_aggro).
    demo.base_server_tick = 3150;
    demo.game_start_time = 90.0;
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (600.0, 0.0);

    // Isolated Dire melee lane creep within 500u of Radiant hero, with no enemy creeps or T1 tower nearby.
    let creep_unit = demo.add_unit_name("npc_dota_creep_badguys_melee");
    let mut creep = NpcSpec::new(50, CLS_CREEP_LANE, TEAM_DIRE, (120.0, 0.0));
    creep.unit_name_idx = Some(creep_unit);
    demo.npcs.push(creep);

    // Tick 3152: Radiant hero issues ATTACK_TARGET on Dire hero while the Dire creep launches an attack
    // at Radiant hero so the creep has an active AggroView row whose held_for is inspected directly.
    let order = encode_order_attack_target(5, 10, 11);
    let swing = encode_tracking_projectile(
        Handle::new(50, 1).raw(),
        Handle::new(10, 1).raw(),
        900,
        true,
        None,
        1,
        3152,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3152,
        ops: vec![],
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, order),
            (DOTA_UM_TE_PROJECTILE, swing),
        ],
    });

    let replay = convert_and_validate(demo.build());
    assert!(
        replay.orders.iter().any(|o| matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(t)
                },
                ..
            } if t.index() == 11
        )),
        "setup sanity: Radiant ATTACK_TARGET order decoded"
    );
    let snap = replay.snapshots.get(1).expect("order tick snapshot");
    assert!(
        snap.tick.index() < dotaoss_core::rules::Schedule::of(2700).free_aggro(),
        "setup sanity: snapshot is before 5:00 free_aggro ({:?})",
        snap.tick
    );
    let creep_aggro = snap
        .aggro
        .iter()
        .find(|a| a.unit.index() == 50)
        .expect("setup sanity: lane creep AggroView row present");
    assert_eq!(
        creep_aggro.target.map(|id| id.index()),
        Some(10),
        "setup sanity: lane creep targets Radiant hero"
    );
    assert_eq!(
        creep_aggro.held_for,
        Some(Ticks::ZERO),
        "pre-5:00 isolated lane creep (!aggroable_yet) must not gain aggro hold ticks, got {:?}",
        creep_aggro.held_for
    );
}

// ============================================================================
// DC-254: Post-5:00 drawn enemy lane creep must immediately project
//         AggroView::{target, held_for} before reaching melee windup
//         (`convert/aggro.rs:129`).
// ============================================================================

#[test]
fn post_five_minute_drawn_lane_creep_projects_target_and_hold_before_swing() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    // 6:00 game time (360s after game_start_time=90s -> server_tick = 13500 = 450s > 5:00 free_aggro).
    demo.base_server_tick = 13_500;
    demo.game_start_time = 90.0;
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (600.0, 0.0);

    // Enemy lane creep 350u away (inside 500u aggro radius, outside melee swing range).
    let creep_unit = demo.add_unit_name("npc_dota_creep_badguys_melee");
    let mut creep = NpcSpec::new(50, CLS_CREEP_LANE, TEAM_DIRE, (350.0, 0.0));
    creep.unit_name_idx = Some(creep_unit);
    demo.npcs.push(creep);

    // Tick 13502: Radiant hero issues ATTACK_TARGET on Dire hero; creep has not swung yet.
    let order = encode_order_attack_target(5, 10, 11);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 13_502,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order)],
    });

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.get(1).expect("order tick snapshot");
    assert!(
        snap.tick.index() >= dotaoss_core::rules::Schedule::of(2700).free_aggro(),
        "setup sanity: snapshot is after 5:00 free_aggro ({:?})",
        snap.tick
    );
    let rad_aggro = snap
        .aggro
        .iter()
        .find(|a| a.unit.index() == 10)
        .expect("setup sanity: Radiant hero has AggroView");
    assert!(
        rad_aggro.draw_wait.is_some_and(|t| t.count() > 0),
        "setup sanity: draw_bystanders triggered draw_wait cooldown on Radiant hero"
    );

    let creep_aggro = snap.aggro.iter().find(|a| a.unit.index() == 50);
    assert!(
        creep_aggro.is_some_and(|a| {
            a.target.map(|id| id.index()) == Some(10) && a.held_for.is_some_and(|t| t.count() > 0)
        }),
        "drawn post-5:00 enemy lane creep must immediately project target=Radiant hero and held_for>0 before melee windup, got {creep_aggro:?}"
    );
}

#[test]
fn in_progress_melee_creep_swing_attributes_to_faced_creep_not_newly_drawn_hero() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    // 6:00 game time (post-5:00 free aggro).
    demo.base_server_tick = 13_500;
    demo.game_start_time = 90.0;
    // Radiant hero stands ~80 degrees off Dire creep's East facing, inside 500u aggro range.
    demo.rad_hero.pos = (20.0, 113.0);
    demo.dire_hero.pos = (600.0, 0.0);

    // Dire melee creep at (0, 0) facing East (default yaw=0), directly facing Radiant creep at (100, 0).
    let dire_creep_name = demo.add_unit_name("npc_dota_creep_badguys_melee");
    let mut dire_creep = NpcSpec::new(50, CLS_CREEP_LANE, TEAM_DIRE, (0.0, 0.0));
    dire_creep.unit_name_idx = Some(dire_creep_name);
    demo.npcs.push(dire_creep);

    let rad_creep_name = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    let mut rad_creep = NpcSpec::new(51, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0));
    rad_creep.unit_name_idx = Some(rad_creep_name);
    demo.npcs.push(rad_creep);

    // Tick 13502: Radiant hero issues ATTACK_TARGET on Dire hero (drawing Dire creep 50), while
    // Dire creep 50 finishes its already-in-progress swing (m_flLastAttackTime advances).
    let order = encode_order_attack_target(5, 10, 11);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 13_502,
        ops: vec![DeltaEnt::Update(50, vec![(&[10], Val::F32(450.067))])],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order)],
    });

    let replay = convert_and_validate(demo.build());
    let strike_target = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::AttackLaunched { attacker, target } if attacker.index() == 50 => target,
            _ => None,
        })
        .expect("advancing m_flLastAttackTime must emit AttackLaunched");
    assert_eq!(
        strike_target.index(),
        51,
        "in-progress melee creep swing must attribute to faced enemy creep (51), not newly drawn hero at 80 deg (10)"
    );
}

// ============================================================================
// DC-255: RecapTracker maps Warlock Golem spells (`warlock_golem_flaming_fists`,
//         `warlock_golem_permanent_immolation`) to `AbilityId::CHAOTIC_OFFERING`
//         (`convert/combat_state.rs:594`).
// ============================================================================

#[cfg(feature = "viewer")]
#[test]
fn death_recap_maps_warlock_golem_spells_to_chaotic_offering() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_WARLOCK);
    demo.combat_log_names = vec![
        "npc_dota_hero_antimage",
        "npc_dota_hero_warlock",
        "npc_dota_warlock_golem_1",
        "warlock_golem_permanent_immolation",
        "warlock_golem_flaming_fists",
    ];

    let immol = encode_combat_log_damage_with_source(
        2,
        1,
        0,
        Some(3),
        120,
        2, // magical
        false,
        true,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    let fists = encode_combat_log_damage_with_source(
        2,
        1,
        0,
        Some(4),
        90,
        2, // magical
        false,
        true,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    let death = encode_combat_log_death_ex(
        1,
        0,
        None,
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
            encode_combat_log_bulk(&[immol, fists, death]),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.last().expect("final snapshot");
    let am_player = snap
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .expect("Radiant player");
    let recap = am_player
        .kit()
        .and_then(|k| k.recap.as_ref())
        .expect("setup sanity: dead Anti-Mage must have DeathRecap");
    assert_eq!(
        recap.total, 210,
        "setup sanity: recap total equals 120 + 90"
    );
    let golem_row = recap
        .rows
        .iter()
        .find(|r| r.total == 210)
        .expect("setup sanity: Warlock Golem recap row present");

    let offering_entry = golem_row
        .entries
        .iter()
        .find(|e| e.source == Inflictor::Ability(AbilityId::CHAOTIC_OFFERING));
    assert!(
        offering_entry.is_some_and(|e| e.damage == 210) && golem_row.attack == 0,
        "Warlock Golem immolation and flaming fists must map to CHAOTIC_OFFERING (210) with attack=0, got entries={:?} attack={:?}",
        golem_row.entries,
        golem_row.attack
    );
}

// ============================================================================
// DC-256: RecapTracker falls back to the fallen hero itself when a death entry
//         has no attacker name (`convert/combat_state.rs:619`).
// ============================================================================

#[cfg(feature = "viewer")]
#[test]
fn death_recap_falls_back_to_fallen_hero_when_killer_unknown() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.rad_hero.level = 12;
    demo.combat_log_names = vec![
        "npc_dota_hero_antimage",
        "npc_dota_hero_lina",
        "lina_dragon_slave",
    ];

    let dmg = encode_combat_log_damage_ex(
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
    let death = encode_combat_log_death_no_attacker(0, TEAM_RADIANT as u32, 100.067);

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

    let replay = convert_and_validate(demo.build());
    assert!(
        replay
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| matches!(ev, EventKind::Died { unit, .. } if unit.index() == 10)),
        "setup sanity: Anti-Mage death emitted EventKind::Died"
    );
    let snap = replay.snapshots.last().expect("final snapshot");
    let am_player = snap
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .expect("Radiant player");
    let kit = am_player
        .kit()
        .expect("setup sanity: dead Anti-Mage exposes Kit");

    let recap = kit.recap.as_ref().expect(
        "hero death without an attacker name must still emit DeathRecap with the fallen hero as killer",
    );
    assert_eq!(
        recap.killer.attacker,
        RecapAttacker::Hero(HeroId::ANTIMAGE),
        "unknown-attacker hero death must attribute killer to the fallen hero itself"
    );
    assert_eq!(recap.killer.player, Some(SlotId::of::<0>()));
    assert_eq!(recap.total, 300);
}

// ============================================================================
// DC-257: Pause freeze boundary building destruction preserves GOLD(11)
//         bounty on EventKind::Died (`convert.rs:3886`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: events_lost_at_freeze filters only gold_reason=12 and projects each frozen building death without GOLD(11) entries, zeroing Died::bounty to Some(0)"]
fn pause_freeze_boundary_building_death_preserves_bounty_gold() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let tower_name = demo.add_entity_name("npc_dota_badguys_tower1_mid");
    let mut tower = NpcSpec::new(50, CLS_TOWER, TEAM_DIRE, (200.0, 0.0));
    tower.entity_name_idx = Some(tower_name);
    tower.hp = 1800;
    tower.max_hp = 1800;
    demo.npcs.push(tower);

    demo.combat_log_names = vec!["npc_dota_hero_antimage", "npc_dota_badguys_tower1_mid"];

    // Tick 3002: Dire T1 Mid Tower falls on the pause freeze tick with GOLD(11) bounty 220.
    let tower_death =
        encode_combat_log_building_death(0, 1, TEAM_RADIANT as u32, TEAM_DIRE as u32, 100.067);
    let tower_gold = encode_combat_log_gold(0, 220, 11, 100.067);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                1,
                vec![
                    (&[0, 1], Val::Bool(true)), // m_bGamePaused
                    (&[0, 3], Val::I32(3002)),  // m_nPauseStartTick
                ],
            ),
            DeltaEnt::Update(50, vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))]),
        ],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[tower_death, tower_gold]),
        )],
    });

    // Tick 3004: game unpauses so staged pause-boundary events flush.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Update(
            1,
            vec![
                (&[0, 1], Val::Bool(false)),
                (&[0, 2], Val::I32(2)),
                (&[0, 3], Val::I32(0)),
            ],
        )],
        msgs: vec![],
    });

    let replay = convert_and_validate(demo.build());
    let paid = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::Paid {
                payment: dotaoss_proto::Payment::Gold { amount, gross, .. },
                from: Some(unit),
                ..
            } if unit.index() == 50 => Some((amount, gross)),
            _ => None,
        });

    assert_eq!(
        paid,
        Some((220, 220)),
        "pause-freeze building destruction must preserve GOLD(11) bounty on EventKind::Paid"
    );
}
