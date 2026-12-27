//! Deterministic synthetic `.dem` -> `.drp` tests for cosmetic/dummy additive filtering,
//! summon/ward classification & templates, Meat Hook tethers, hero control-modifier
//! attribution, extended forced movement, and illusion/dying-caster ability casts.

#![forbid(unsafe_code)]

mod parity_support;

use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, CreepTier, EffectId, EventKind, ForcedPhase, HeroId, Inflictor, StatusFlags,
    UnitKind, UnitTemplateId,
};
use parity_support::*;

#[test]
fn non_combat_additives_and_cosmetic_pets_are_excluded_from_units() {
    let mut m = SyntheticMatch::new(CLS_HERO_PUDGE, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (400.0, 0.0);
    let pudge_h = Handle::new(10, 1).raw();
    let en_add = m.add_entity_name("npc_dota_base_additive");
    let en_poogie = m.add_entity_name("npc_dota_poogie");
    let u_slark = m.add_unit_name("npc_dota_slark_visual");
    let u_vis = m.add_unit_name("npc_dota_invisible_vision_source");
    let u_troll = m.add_unit_name("npc_dota_troll_warlord_axe");
    let u_bm = m.add_unit_name("npc_dota_beastmaster_axe");
    let u_cog = m.add_unit_name("npc_dota_rattletrap_cog");
    let u_poogie = m.add_unit_name("npc_dota_poogie");

    for (idx, cls, en, un, hp) in [
        (50, CLS_ADDITIVE, en_add, u_slark, 100),
        (51, CLS_ADDITIVE, en_add, u_vis, 150),
        (52, CLS_ADDITIVE, en_add, u_troll, 100),
        (53, CLS_ADDITIVE, en_add, u_bm, 100),
        (54, CLS_ADDITIVE, en_add, u_cog, 8),
        (55, CLS_POOGIE, en_poogie, u_poogie, 150),
    ] {
        let mut npc = NpcSpec::new(idx, cls, TEAM_RADIANT, (50.0 + idx as f32, 0.0));
        npc.hp = hp;
        npc.max_hp = hp;
        npc.name_idx = Some(en);
        npc.unit_name_idx = Some(un);
        npc.owner_handle = pudge_h;
        m.npcs.push(npc);
    }
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![],
    });
    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let non_heroes: Vec<_> = snap
        .units
        .iter()
        .filter(|u| u.kind != UnitKind::Hero)
        .collect();
    assert_eq!(
        non_heroes.len(),
        1,
        "only genuine combat additive (cog) must appear, got: {non_heroes:?}"
    );
    assert_eq!(non_heroes[0].kind, UnitKind::WardCombat);
    assert_eq!(
        non_heroes[0].template,
        UnitTemplateId::of_key("npc_dota_rattletrap_cog")
    );
}

#[test]
fn static_remnant_marker_is_not_a_combat_unit() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let name = demo.add_unit_name("npc_dota_stormspirit_remnant");
    let mut remnant = NpcSpec::new(30, CLS_ADDITIVE, TEAM_RADIANT, (125.0, 0.0));
    remnant.unit_name_idx = Some(name);
    remnant.hp = 100;
    remnant.max_hp = 100;
    demo.npcs.push(remnant);
    let replay = convert_and_validate(demo.build());

    assert!(
        replay
            .snapshots
            .iter()
            .all(|view| view.units.iter().all(|unit| unit.id.index() != 30))
    );
}

/// The shooter of a missile that is of neither side: nobody stands behind the handle.
fn gone_shooter() -> Vec<u8> {
    pb_varint(14, u64::from(Handle::new(500, 1).raw()))
}

#[test]
fn static_remnant_marker_still_grants_sight_at_its_position() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let name = demo.add_unit_name("npc_dota_stormspirit_remnant");
    let mut remnant = NpcSpec::new(30, CLS_ADDITIVE, TEAM_RADIANT, (3000.0, 0.0));
    remnant.unit_name_idx = Some(name);
    remnant.hp = 100;
    remnant.max_hp = 100;
    demo.npcs.push(remnant);
    let point = |x| pb_msg(&[pb_f32(1, x), pb_f32(2, 0.0)]);
    let projectile = pb_msg(&[
        pb_bytes(1, &point(3000.0)),
        pb_i32(3, 900),
        pb_bytes(10, &point(3500.0)),
        gone_shooter(),
    ]);
    demo.tick1_msgs.push((
        dotadem::kinds::dota_user_messages::TE_PROJECTILE_LOC,
        projectile,
    ));
    let replay = convert_and_validate(demo.build());

    assert_eq!(replay.team_snapshots[0][0].projectiles.len(), 1);
    assert!(replay.team_snapshots[1][0].projectiles.is_empty());
}

fn largo_with_frogling() -> SyntheticMatch {
    let mut demo = SyntheticMatch::new(CLS_HERO_LARGO, CLS_HERO_LINA);
    let mut frogling = NpcSpec::new(30, CLS_LARGO_FROGLING, TEAM_RADIANT, (3000.0, 0.0));
    frogling.unit_name_idx = Some(demo.add_unit_name("npc_dota_largo_frogling"));
    frogling.owner_handle = Handle::new(10, 1).raw();
    frogling.hp = 100;
    frogling.max_hp = 100;
    frogling.state64 = S2_INVULNERABLE | (1 << 27) | (1 << 33);
    frogling.vision = Some((200, 200));
    demo.npcs.push(frogling);
    demo
}

#[test]
fn frogstomp_helpers_do_not_create_targetable_unit_rows() {
    let replay = convert_and_validate(largo_with_frogling().build());

    assert!(
        replay
            .snapshots
            .iter()
            .chain(replay.team_snapshots.iter().flatten())
            .all(|view| view.units.iter().all(|unit| unit.kind != UnitKind::Summon))
    );
}

#[test]
fn frogstomp_helpers_still_grant_their_replicated_sight() {
    let mut demo = largo_with_frogling();
    let point = |x| pb_msg(&[pb_f32(1, x), pb_f32(2, 0.0)]);
    for (start, end) in [(3000.0, 3150.0), (3500.0, 3650.0)] {
        let projectile = pb_msg(&[
            pb_bytes(1, &point(start)),
            pb_i32(3, 900),
            pb_bytes(10, &point(end)),
            gone_shooter(),
        ]);
        demo.tick1_msgs.push((
            dotadem::kinds::dota_user_messages::TE_PROJECTILE_LOC,
            projectile,
        ));
    }
    let replay = convert_and_validate(demo.build());

    assert_eq!(replay.team_snapshots[0][0].projectiles.len(), 1);
    assert!(replay.team_snapshots[1][0].projectiles.is_empty());
}

fn assert_additive_spell_has_no_combat_body(
    npc: &'static str,
    health: i32,
    state: u64,
    vision: (i32, i32),
) {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let mut marker = NpcSpec::new(30, CLS_ADDITIVE, TEAM_RADIANT, (3000.0, 0.0));
    marker.unit_name_idx = Some(demo.add_unit_name(npc));
    marker.owner_handle = Handle::new(10, 1).raw();
    marker.hp = health;
    marker.max_hp = health;
    marker.state64 = state;
    marker.vision = Some(vision);
    demo.npcs.push(marker);
    let replay = convert_and_validate(demo.build());

    assert!(
        replay
            .snapshots
            .iter()
            .chain(replay.team_snapshots.iter().flatten())
            .all(|view| view.units.iter().all(|unit| unit.kind != UnitKind::Summon))
    );
}

#[test]
fn aether_remnant_has_no_combat_body() {
    assert_additive_spell_has_no_combat_body(
        "npc_dota_aether_remnant",
        100,
        S2_INVULNERABLE,
        (250, 250),
    );
}

#[test]
fn wheel_of_wonder_has_no_combat_body() {
    assert_additive_spell_has_no_combat_body(
        "npc_dota_ringmaster_wheel",
        16,
        S2_ATTACK_IMMUNE | (1 << 5) | (1 << 9),
        (1800, 800),
    );
}

#[test]
fn chens_default_zealot_is_a_melee_creep_with_its_radiant_model() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_CHEN);
    let mut zealot = NpcSpec::new(30, CLS_CREEP_GENERIC, TEAM_DIRE, (125.0, 0.0));
    zealot.unit_name_idx = Some(demo.add_unit_name("npc_dota_chen_zealot"));
    zealot.owner_handle = Handle::new(11, 1).raw();
    zealot.player_id = 2;
    demo.npcs.push(zealot);
    let replay = convert_and_validate(demo.build());

    let view = &replay.snapshots[0];
    let chen = view
        .players
        .iter()
        .find(|player| player.hero == HeroId::CHEN)
        .unwrap();
    let zealot = view
        .units
        .iter()
        .find(|unit| unit.id.index() == 30)
        .unwrap();
    assert_eq!(zealot.owner, Some(chen.slot));
    assert_eq!(zealot.kind, UnitKind::CreepMelee);
    assert_eq!(zealot.creep_tier, Some(CreepTier::Normal));
    assert_eq!(
        zealot.template,
        UnitTemplateId::of_key("npc_dota_chen_zealot")
    );
}

#[test]
fn dooms_shard_golem_keeps_its_neutral_kind_and_doom_model() {
    let mut demo = SyntheticMatch::new(CLS_HERO_DOOM, CLS_HERO_LINA);
    let mut shard = NpcSpec::new(30, CLS_CREEP_NEUTRAL, TEAM_RADIANT, (125.0, 0.0));
    shard.unit_name_idx = Some(demo.add_unit_name("npc_dota_neutral_mud_golem_split_doom"));
    shard.owner_handle = Handle::new(10, 1).raw();
    shard.hp = 250;
    shard.max_hp = 250;
    demo.npcs.push(shard);
    let replay = convert_and_validate(demo.build());

    let view = &replay.snapshots[0];
    let doom = view
        .players
        .iter()
        .find(|player| player.hero == HeroId::DOOM_BRINGER)
        .unwrap();
    let shard = view
        .units
        .iter()
        .find(|unit| unit.id.index() == 30)
        .unwrap();
    assert_eq!(shard.owner, Some(doom.slot));
    assert_eq!(shard.kind, UnitKind::CreepNeutral);
    assert_eq!(
        shard.neutral_creep,
        Some(dotaoss_core::NeutralKind::MudGolemSplit.id())
    );
    assert_eq!(shard.hero, None);
    assert_eq!(
        shard.template,
        UnitTemplateId::of_key("npc_dota_hero_doom_bringer")
    );
}

#[test]
fn clinkz_skeleton_army_classifies_as_ward_combat_and_techies_mines_have_templates() {
    let mut m = SyntheticMatch::new(CLS_HERO_PUDGE, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (400.0, 0.0);
    let pudge_h = Handle::new(10, 1).raw();
    let en_skel = m.add_entity_name("npc_dota_clinkz_skeleton_archer");
    let en_mine = m.add_entity_name("npc_dota_techies_mines");
    let u_skel = m.add_unit_name("npc_dota_clinkz_skeleton_archer");
    let u_remote = m.add_unit_name("npc_dota_techies_remote_mine");
    let u_innate = m.add_unit_name("npc_dota_techies_innate_mine");
    for (idx, cls, x, hp, en, un) in [
        (60, CLS_CLINKZ_SKELETON, 100.0, 8, en_skel, u_skel),
        (61, CLS_TECHIES_MINE, 150.0, 200, en_mine, u_remote),
        (62, CLS_TECHIES_MINE, 200.0, 12, en_mine, u_innate),
    ] {
        let mut npc = NpcSpec::new(idx, cls, TEAM_RADIANT, (x, 0.0));
        npc.hp = hp;
        npc.max_hp = hp;
        npc.name_idx = Some(en);
        npc.unit_name_idx = Some(un);
        npc.owner_handle = pudge_h;
        m.npcs.push(npc);
    }
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![],
    });
    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let skel = snap
        .units
        .iter()
        .find(|u| u.max_hp == 8)
        .expect("skeleton archer");
    assert_eq!(skel.kind, UnitKind::WardCombat);
    assert_eq!(
        skel.template,
        UnitTemplateId::of_key("npc_dota_clinkz_skeleton_archer")
    );
    let land_mine_tpl = UnitTemplateId::of_key("npc_dota_techies_land_mine");
    let innate_mine_tpl = UnitTemplateId::of_key("npc_dota_techies_innate_mine");
    for (hp, expected_tpl) in [(200, land_mine_tpl), (12, innate_mine_tpl)] {
        let mine = snap
            .units
            .iter()
            .find(|u| u.max_hp == hp)
            .unwrap_or_else(|| panic!("techies mine hp={hp}"));
        assert_eq!(mine.kind, UnitKind::WardCombat);
        assert_eq!(mine.template, expected_tpl);
    }
}

#[test]
fn pudge_meat_hook_emits_world_tethers_for_outbound_and_caught_return() {
    let mut m = SyntheticMatch::new(CLS_HERO_PUDGE, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (600.0, 0.0);
    let hook_ab_en = m.add_entity_name("pudge_meat_hook");
    let hook_ab_h = Handle::new(20, 1).raw();
    m.abilities.push(AbilitySpec::new(20, hook_ab_en, 4));
    m.rad_hero.abilities.push(hook_ab_h);

    let cl_pudge = m.add_combat_log_name("npc_dota_hero_pudge");
    let cl_hook = m.add_combat_log_name("pudge_meat_hook");
    let mod_hook = m.add_modifier_name("modifier_pudge_meat_hook");
    let pudge_h = Handle::new(10, 1).raw();
    let sven_h = Handle::new(11, 1).raw();

    // Tick 3002: cast order + combat log pudge_meat_hook
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_cast_pos(5, 10, 20, 600.0, 0.0),
            ),
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_ability(
                    cl_pudge,
                    None,
                    cl_hook,
                    TEAM_RADIANT as u32,
                    false,
                    100.07,
                ),
            ),
        ],
    });
    // Tick 3004: outbound flight
    m.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![],
        msgs: vec![],
    });
    // Tick 3006: Sven caught via modifier_pudge_meat_hook in ActiveModifiers (table 5)
    let caught_blob = ModSpec {
        parent_handle: sven_h,
        index: 0,
        serial_num: 1,
        modifier_class: mod_hook,
        ability_level: 4,
        creation_time: 100.2,
        duration: 2.0,
        caster_handle: Some(pudge_h),
        ability_handle: Some(hook_ab_h),
    }
    .encode();
    m.extra_ticks.push(ExtraTick {
        server_tick: 3006,
        ops: vec![],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&caught_blob))]),
        )],
    });
    // Tick 3008: Sven dragged halfway back
    m.extra_ticks.push(ExtraTick {
        server_tick: 3008,
        ops: vec![DeltaEnt::Update(11, pos_updates(300.0, 0.0))],
        msgs: vec![],
    });
    // Tick 3010: modifier ends -> hook finishes
    m.extra_ticks.push(ExtraTick {
        server_tick: 3010,
        ops: vec![],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", None)]),
        )],
    });

    let res = convert_and_validate(m.build());
    let saw_outbound = res.snapshots.iter().any(|v| {
        v.tethers.iter().any(|t| {
            t.inflictor == Inflictor::Ability(AbilityId::MEAT_HOOK)
                && t.head.is_some_and(|h| !h.returning && h.caught.is_none())
                && !t.spans.is_empty()
        })
    });
    let saw_caught_return = res.snapshots.iter().any(|v| {
        let sven_id = v
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::SVEN))
            .map(|u| u.id);
        v.tethers.iter().any(|t| {
            t.inflictor == Inflictor::Ability(AbilityId::MEAT_HOOK)
                && t.head
                    .is_some_and(|h| h.returning && h.caught.is_some() && h.caught == sven_id)
        })
    });
    assert!(saw_outbound, "must emit outbound Meat Hook TetherView");
    assert!(
        saw_caught_return,
        "must emit returning Meat Hook TetherView with caught=Some(sven)"
    );
    assert!(
        res.snapshots.last().unwrap().tethers.is_empty(),
        "tether must clear after caught drag ends"
    );
}

#[test]
fn hero_self_control_modifiers_populate_effective_controls() {
    let mut m = SyntheticMatch::new(CLS_HERO_PL, CLS_HERO_EARTH_SPIRIT);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (300.0, 0.0);
    // Source 2 unit_state bits: 0=ROOTED, 1=DISARMED, 5=STUNNED
    m.rad_hero.state64 = (1 << 5) | (1 << 1);
    m.dire_hero.state64 = (1 << 0) | (1 << 1) | (1 << 3);
    let pl_h = Handle::new(10, 1).raw();
    let es_h = Handle::new(11, 1).raw();
    let m_doppel = m.add_modifier_name("modifier_phantom_lancer_doppelwalk_phase");
    let m_trample = m.add_modifier_name("modifier_primal_beast_trample");
    let m_rb = m.add_modifier_name("modifier_earth_spirit_rolling_boulder_caster");
    let m_clone = m.add_modifier_name("modifier_crystal_maiden_crystal_clone_statue");
    m.modifiers.push(ModSpec {
        parent_handle: pl_h,
        index: 0,
        serial_num: 1,
        modifier_class: m_doppel,
        ability_level: 1,
        creation_time: 100.0,
        duration: 1.5,
        caster_handle: Some(pl_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: pl_h,
        index: 1,
        serial_num: 2,
        modifier_class: m_trample,
        ability_level: 1,
        creation_time: 100.0,
        duration: 3.0,
        caster_handle: Some(pl_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: es_h,
        index: 0,
        serial_num: 3,
        modifier_class: m_rb,
        ability_level: 1,
        creation_time: 100.0,
        duration: 2.0,
        caster_handle: Some(es_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: es_h,
        index: 1,
        serial_num: 4,
        modifier_class: m_clone,
        ability_level: 1,
        creation_time: 100.0,
        duration: 2.0,
        caster_handle: Some(es_h),
        ability_handle: None,
    });
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![],
    });
    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let pl = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::PHANTOM_LANCER))
        .expect("PL");
    let doppel = pl
        .effects
        .iter()
        .find(|e| e.id == EffectId::DOPPELGANGER_PHASE)
        .expect("doppelwalk");
    assert_ne!(doppel.effective_controls & StatusFlags::STUNNED, 0);
    let trample = pl
        .effects
        .iter()
        .find(|e| e.id == EffectId::TRAMPLE)
        .expect("trample");
    assert_ne!(trample.effective_controls & StatusFlags::DISARMED, 0);

    let es = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::EARTH_SPIRIT))
        .expect("ES");
    let rb = es
        .effects
        .iter()
        .find(|e| e.id == EffectId::ROLLING_BOULDER_CASTER)
        .expect("rolling boulder");
    assert_eq!(
        rb.effective_controls & (StatusFlags::ROOTED | StatusFlags::DISARMED),
        StatusFlags::ROOTED | StatusFlags::DISARMED
    );
    let clone_statue = es
        .effects
        .iter()
        .find(|e| e.id == EffectId::CRYSTAL_CLONE_STATUE)
        .expect("crystal clone statue");
    assert_eq!(
        clone_statue.effective_controls & (StatusFlags::SILENCED | StatusFlags::DISARMED),
        StatusFlags::SILENCED | StatusFlags::DISARMED
    );
}

#[test]
fn additional_forced_movement_modifiers_emit_bounded_forced_view() {
    let mut m = SyntheticMatch::new(CLS_HERO_MONKEY_KING, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (300.0, 0.0);
    m.rad_hero.state64 = 1 << 5; // STUNNED
    m.dire_hero.state64 = 1 << 5; // STUNNED
    let mk_h = Handle::new(10, 1).raw();
    let sven_h = Handle::new(11, 1).raw();
    let m_leap = m.add_modifier_name("modifier_monkey_king_bounce_leap");
    let m_marci = m.add_modifier_name("modifier_marci_grapple_victim_motion");
    m.modifiers.push(ModSpec {
        parent_handle: mk_h,
        index: 0,
        serial_num: 1,
        modifier_class: m_leap,
        ability_level: 1,
        creation_time: 99.8,
        duration: 1.0,
        caster_handle: Some(mk_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: sven_h,
        index: 0,
        serial_num: 2,
        modifier_class: m_marci,
        ability_level: 1,
        creation_time: 99.8,
        duration: 0.8,
        caster_handle: Some(mk_h),
        ability_handle: None,
    });
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![],
    });
    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let mk = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::MONKEY_KING))
        .expect("MK");
    let mk_f = mk.forced.expect("MK Tree Dance leap must emit ForcedView");
    assert_eq!(
        mk_f.inflictor,
        Some(dotaoss_proto::Inflictor::Ability(AbilityId::TREE_DANCE))
    );
    assert_eq!(mk_f.phase, ForcedPhase::Airborne);

    let sven = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SVEN))
        .expect("Sven");
    let sven_f = sven
        .forced
        .expect("Marci Dispose motion must emit ForcedView");
    assert_eq!(
        sven_f.inflictor,
        Some(dotaoss_proto::Inflictor::Ability(AbilityId::MARCI_DISPOSE))
    );
    assert_eq!(sven_f.phase, ForcedPhase::Airborne);
}

#[test]
fn ability_cast_from_vengeance_illusion_or_dying_hero_has_valid_audience() {
    let mut m = SyntheticMatch::new(CLS_HERO_VENGEFUL, CLS_HERO_SVEN);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (350.0, 0.0);
    let vs_h = Handle::new(10, 1).raw();
    let ill_h = Handle::new(40, 1).raw();
    let mut ill = HeroSpec::new(40, CLS_HERO_VENGEFUL, TEAM_RADIANT, 0);
    ill.pos = (100.0, 0.0);
    ill.replicating_handle = vs_h;
    m.extra_heroes.push(ill);

    let m_ill = m.add_modifier_name("modifier_illusion");
    let m_veng = m.add_modifier_name("modifier_vengefulspirit_hybrid_special");
    m.modifiers.push(ModSpec {
        parent_handle: ill_h,
        index: 0,
        serial_num: 1,
        modifier_class: m_ill,
        ability_level: 1,
        creation_time: 99.0,
        duration: 20.0,
        caster_handle: Some(vs_h),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: ill_h,
        index: 1,
        serial_num: 2,
        modifier_class: m_veng,
        ability_level: 1,
        creation_time: 99.0,
        duration: 20.0,
        caster_handle: Some(vs_h),
        ability_handle: None,
    });
    let cl_vs = m.add_combat_log_name("npc_dota_hero_vengefulspirit");
    let cl_sven = m.add_combat_log_name("npc_dota_hero_sven");
    let cl_mm = m.add_combat_log_name("vengefulspirit_magic_missile");
    let cl_sb = m.add_combat_log_name("sven_storm_bolt");

    // Tick 3002: primary VS & Sven both die (life_state=2, hp=0); Vengeance Illusion casts Magic Missile,
    // and Sven casts Storm Bolt on the exact same tick he dies.
    m.extra_ticks.push(ExtraTick {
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
            DeltaEnt::Update(
                11,
                vec![
                    (&[5], Val::I32(2)),
                    (&[6], Val::I32(0)),
                    (&[20], Val::F32(130.0)),
                ],
            ),
        ],
        msgs: vec![
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_ability(
                    cl_vs,
                    Some(cl_sven),
                    cl_mm,
                    TEAM_RADIANT as u32,
                    true,
                    100.07,
                ),
            ),
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_ability(
                    cl_sven,
                    Some(cl_vs),
                    cl_sb,
                    TEAM_DIRE as u32,
                    false,
                    100.07,
                ),
            ),
        ],
    });

    let res = convert_and_validate(m.build());
    let snap = res.snapshots.last().expect("snapshot");
    let ill_id = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::VENGEFUL_SPIRIT) && u.is_illusion)
        .expect("live vengeance illusion")
        .id;
    let mut saw_mm = false;
    let mut saw_sb = false;
    for (_, evs) in &res.events {
        for ev in evs {
            if let EventKind::AbilityCast {
                caster,
                ability,
                audience,
                ..
            } = ev
            {
                if *ability == AbilityId::MAGIC_MISSILE {
                    saw_mm = true;
                    assert_eq!(
                        *caster, ill_id,
                        "Vengeance Illusion cast while primary hero is dead must attribute to live illusion"
                    );
                    assert!(
                        audience.is_some(),
                        "Vengeance Illusion cast must carry audience"
                    );
                } else if *ability == AbilityId::STORM_BOLT {
                    saw_sb = true;
                    assert!(
                        audience.is_some(),
                        "dying-hero same-tick cast must still carry SceneAudience"
                    );
                }
            }
        }
    }
    assert!(saw_mm, "expected Magic Missile AbilityCast");
    assert!(saw_sb, "expected Storm Bolt AbilityCast");
}
