//! converter RED parity tests (derived stats, Edda EffectStats, visibility, mana costs, pause freeze, melee fallback).
//!
//! Every test builds a self-contained synthetic Source 2 `.dem` recording, converts it through
//! `dotaoss_dem_convert::convert_reader`, validates full and team-projected views through
//! `ClientSession`, and asserts a specific converter bug against live-server semantics.

use crate::support::{
    AbilitySpec, CLS_CREEP_LANE, CLS_ROSHAN, DOTA_UM_COMBAT_LOG_BULK_DATA, DeltaEnt, ExtraTick,
    HERO_ANTIMAGE, HERO_AXE, HERO_LINA, HERO_MONKEY_KING, HERO_NYX_ASSASSIN, HERO_RIKI, HERO_SVEN,
    HERO_TROLL_WARLORD, HERO_VISAGE, HERO_WINTER_WYVERN, ItemSpec, ModSpec, NpcSpec, S2_INVISIBLE,
    SyntheticDemo, TEAM_DIRE, TEAM_NEUTRAL, TEAM_RADIANT, Val, convert_and_validate,
    encode_combat_log_bulk, encode_combat_log_damage_ex, encode_combat_log_death_ex,
};
use dotadem::Handle;
use dotaoss_proto::{AbilityId, EventKind, Fixed, HeroId, ObjectiveKind, SlotId, UnitKind};

// ---------------------------------------------------------------------------
// DC-127: Monkey King Tree Dance Perch lowers vision radius to 700/500
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: derived_stats omits modifier_monkey_king_bounce_perch vision override (700 day / 500 night), keeping static 1800 m_iDayTimeVisionRange"]
fn monkey_king_tree_dance_perch_lowers_vision_radius() {
    let mut demo = SyntheticDemo::new(HERO_MONKEY_KING, HERO_AXE);
    demo.rad_hero.vision = Some((1800, 800));
    let td_ab = demo.give_rad_ability(30, "monkey_king_tree_dance", 1);

    let perch_mod = demo.add_modifier_name("modifier_monkey_king_bounce_perch");
    let mut perch = ModSpec::new(Handle::new(10, 1).raw(), 0, perch_mod);
    perch.caster_handle = Some(Handle::new(10, 1).raw());
    perch.ability_handle = Some(td_ab);
    perch.duration = -1.0;
    demo.modifiers.push(perch);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let mk = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::MONKEY_KING))
        .expect("Monkey King unit");

    assert!(
        mk.effects
            .iter()
            .any(|e| e.id == dotaoss_proto::EffectId::TREE_DANCE_PERCH),
        "sanity: Monkey King must wear TREE_DANCE_PERCH effect"
    );
    assert_eq!(
        mk.vision_radius(),
        Some(Fixed::from_int(700)),
        "perched Monkey King daytime vision must drop to perched_day_vision (700), not static 1800"
    );
}

// ---------------------------------------------------------------------------
// DC-128: Eldwurm's Edda rank-5 EffectStat scales beyond rank 4
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: scripted_modifiers::add_tabled evaluates Lv::held_at_hero_level without dotaoss_core::edda_value, clamping 129 rank-5 EffectStats to rank 4"]
fn eldwurms_edda_rank_five_effect_stat_scales_beyond_rank_four() {
    let run = |warcry_level: i32| {
        let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
        let wc_ab = demo.give_rad_ability(30, "sven_warcry", warcry_level);

        let wc_mod = demo.add_modifier_name("modifier_sven_warcry");
        let mut wc = ModSpec::new(Handle::new(10, 1).raw(), 0, wc_mod);
        wc.caster_handle = Some(Handle::new(10, 1).raw());
        wc.ability_handle = Some(wc_ab);
        wc.ability_level = warcry_level;
        demo.modifiers.push(wc);

        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("snapshot");
        let sven = snap
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::SVEN))
            .expect("Sven unit");
        (sven.armor, sven.move_speed)
    };

    let (armor_r4, ms_r4) = run(4);
    let (armor_r5, ms_r5) = run(5);
    assert!(
        armor_r4 > Fixed::from_int(14),
        "sanity: rank-4 Warcry adds +14 armor (got {armor_r4:?})"
    );
    assert!(
        armor_r5 > armor_r4 && ms_r5 > ms_r4,
        "Eldwurm's Edda rank-5 Warcry must extrapolate beyond rank 4 (+15 armor / +16% MS vs +14 / +15%), got r4=({armor_r4:?}, {ms_r4:?}) r5=({armor_r5:?}, {ms_r5:?})"
    );
}

// ---------------------------------------------------------------------------
// DC-129: Foreign-owned unshareable item grants zero stats
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: derived_stats::carried_stats ignores item ownership and applies full stats from foreign-owned unshareable items"]
fn foreign_owned_unshareable_item_grants_no_stats() {
    let run = |item_owner_pid: Option<u32>| {
        let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_AXE);
        if let Some(owner_pid) = item_owner_pid {
            let plate_name = demo.add_entity_name("item_platemail");
            demo.items.push(ItemSpec::new(40, plate_name, owner_pid));
            demo.rad_hero.items.push((0, Handle::new(40, 1).raw()));
        }
        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("snapshot");
        snap.units
            .iter()
            .find(|u| u.hero == Some(HeroId::ANTIMAGE))
            .expect("Anti-Mage unit")
            .armor
    };

    let bare_armor = run(None);
    let own_plate_armor = run(Some(0));
    let foreign_plate_armor = run(Some(1));

    assert_eq!(
        own_plate_armor - bare_armor,
        Fixed::from_int(10),
        "sanity: own Plate Mail grants +10 armor"
    );
    assert_eq!(
        foreign_plate_armor, bare_armor,
        "foreign-owned unshareable Plate Mail must be muted and grant +0 armor (bare={bare_armor:?}, foreign={foreign_plate_armor:?})"
    );
}

// ---------------------------------------------------------------------------
// DC-130: Nyx Assassin Burrow grants 25% CDR in UnitView::cast_rates
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: derived_stats omits Nyx Assassin Burrow 25% cooldown reduction from UnitView::cast_rates"]
fn nyx_assassin_burrow_grants_cooldown_reduction_cast_rate() {
    let mut demo = SyntheticDemo::new(HERO_NYX_ASSASSIN, HERO_AXE);
    let burrow_ab = demo.give_rad_ability(30, "nyx_assassin_burrow", 1);

    let burrow_mod = demo.add_modifier_name("modifier_nyx_assassin_burrow");
    let mut burrow = ModSpec::new(Handle::new(10, 1).raw(), 0, burrow_mod);
    burrow.caster_handle = Some(Handle::new(10, 1).raw());
    burrow.ability_handle = Some(burrow_ab);
    burrow.duration = -1.0;
    demo.modifiers.push(burrow);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let nyx = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::NYX_ASSASSIN))
        .expect("Nyx Assassin unit");

    assert!(
        nyx.effects
            .iter()
            .any(|e| e.id == dotaoss_proto::EffectId::NYX_BURROW),
        "sanity: Nyx must wear NYX_BURROW effect"
    );
    assert_eq!(
        nyx.cast_rates(),
        Some((7500, 10_000)),
        "Nyx Assassin Burrow must project 25% cooldown reduction (7500 bp) in UnitView::cast_rates"
    );
}

// ---------------------------------------------------------------------------
// DC-131: Tinker Warp Grenade reduces AbilityView::range by 30%
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: kit::project_cast_ranges omits Tinker Warp Grenade percentage cast-range reduction"]
fn tinker_warp_grenade_reduces_ability_cast_range() {
    let run = |warped: bool| {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
        demo.rad_hero.attack_range = Some(670);
        demo.give_rad_ability(30, "lina_laguna_blade", 1);
        if warped {
            let warp_mod = demo.add_modifier_name("modifier_tinker_warp_grenade");
            let mut warp = ModSpec::new(Handle::new(10, 1).raw(), 0, warp_mod);
            warp.caster_handle = Some(Handle::new(11, 1).raw());
            demo.modifiers.push(warp);
        }
        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("snapshot");
        let lina = snap
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::LINA))
            .expect("Lina unit");
        let laguna = lina
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::LAGUNA_BLADE)
            .expect("Laguna Blade")
            .range()
            .expect("Laguna Blade range");
        (lina.attack_range, laguna)
    };

    let (base_atk, base_cast) = run(false);
    let (warped_atk, warped_cast) = run(true);
    assert!(
        warped_atk < base_atk,
        "sanity: Warp Grenade reduces attack_range ({base_atk:?} -> {warped_atk:?})"
    );
    assert!(
        warped_cast < base_cast,
        "Tinker Warp Grenade must also reduce Laguna Blade AbilityView::range by 30% (base={base_cast}, got {warped_cast})"
    );
}

// ---------------------------------------------------------------------------
// DC-132: Troll Warlord Scepter Whirling Axes mana cost reduction
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: mana_costs::COST_ROWS looks up \"AbilityManaCost\" instead of Troll Warlord's \"AbilityManacost\", leaving stale 50-mana cost unreduced with Scepter"]
fn troll_warlord_scepter_whirling_axes_applies_mana_cost_reduction() {
    let mut demo = SyntheticDemo::new(HERO_TROLL_WARLORD, HERO_AXE);
    let name_idx = demo.add_entity_name("troll_warlord_whirling_axes_ranged");
    let mut axes = AbilitySpec::new(30, name_idx, 4);
    axes.mana_cost = 50; // Stale Source 2 m_iManaCost prior to casting after buying Scepter
    demo.abilities.push(axes);
    demo.rad_hero.abilities.push(Handle::new(30, 1).raw());

    // Grant Aghanim's Scepter via consumed blessing modifier.
    let scep_mod = demo.add_modifier_name("modifier_item_ultimate_scepter_consumed");
    let mut scep = ModSpec::new(Handle::new(10, 1).raw(), 0, scep_mod);
    scep.caster_handle = Some(Handle::new(10, 1).raw());
    scep.duration = -1.0;
    demo.modifiers.push(scep);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let player = snap
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .expect("Troll player");
    assert_eq!(
        player.scepter_active(),
        Some(true),
        "sanity: Troll Warlord has active Scepter"
    );
    let troll = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::TROLL_WARLORD))
        .expect("Troll unit");
    let ranged = troll
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::WHIRLING_AXES_RANGED)
        .expect("Whirling Axes Ranged");
    assert_eq!(
        ranged.mana_cost(),
        Some(20),
        "Troll Warlord Scepter reduces Whirling Axes (Ranged) mana cost from 50 to 20, got {:?}",
        ranged.mana_cost()
    );
}

// ---------------------------------------------------------------------------
// DC-133: Visage alt-cast Summon Familiars reports 0 mana cost
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: mana_costs::settle_ability ignores alt-cast on SUMMON_FAMILIARS, reporting 150 mana instead of 0"]
fn visage_alt_cast_summon_familiars_reports_zero_mana_cost() {
    let mut demo = SyntheticDemo::new(HERO_VISAGE, HERO_AXE);
    let fam_name = demo.add_entity_name("visage_summon_familiars");
    let mut fam = AbilitySpec::new(30, fam_name, 1);
    fam.mana_cost = 150;
    fam.autocast = true;
    fam.altcast = true;
    demo.abilities.push(fam);
    demo.rad_hero.abilities.push(Handle::new(30, 1).raw());

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let visage = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::VISAGE))
        .expect("Visage unit");
    let summon = visage
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::SUMMON_FAMILIARS)
        .expect("Summon Familiars");
    assert!(
        summon.on,
        "sanity: alt-cast Summon Familiars must have on == true"
    );
    assert_eq!(
        summon.mana_cost(),
        Some(0),
        "alt-cast Summon Familiars (teleport familiars to Visage) must report 0 mana cost, not 150"
    );
}

// ---------------------------------------------------------------------------
// DC-134: Harmonizer ignores 0-cooldown Scepter Arctic Burn
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: mana_costs::harmonizer_cut calls static ability_cooldown without Scepter check, falsely counting 0-cooldown Scepter Arctic Burn"]
fn harmonizer_ignores_zero_cooldown_scepter_arctic_burn() {
    let mut demo = SyntheticDemo::new(HERO_WINTER_WYVERN, HERO_AXE);
    // Only Arctic Burn (0 cd with Scepter) and Splinter Blast (6s cd, 105 mana) are learned.
    demo.give_rad_ability(30, "winter_wyvern_arctic_burn", 1);
    let sb_name = demo.add_entity_name("winter_wyvern_splinter_blast");
    let mut sb = AbilitySpec::new(31, sb_name, 1);
    sb.mana_cost = 105;
    demo.abilities.push(sb);
    demo.rad_hero.abilities.push(Handle::new(31, 1).raw());

    // Equip Harmonizer in neutral slot 16 + Scepter Blessing.
    demo.give_rad_item(40, 16, "item_harmonizer");
    let scep_mod = demo.add_modifier_name("modifier_item_ultimate_scepter_consumed");
    let mut scep = ModSpec::new(Handle::new(10, 1).raw(), 0, scep_mod);
    scep.caster_handle = Some(Handle::new(10, 1).raw());
    scep.duration = -1.0;
    demo.modifiers.push(scep);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let ww = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::WINTER_WYVERN))
        .expect("Winter Wyvern unit");
    assert!(
        ww.neutral.is_some(),
        "sanity: Winter Wyvern holds Harmonizer"
    );
    let blast = ww
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::SPLINTER_BLAST)
        .expect("Splinter Blast");
    // Only 1 spell (Splinter Blast) has cooldown > 0: 7% discount -> cost_after(105, 9300) = 98.
    // Counting Scepter Arctic Burn gives 14% discount -> cost_after(105, 8600) = 90.
    let expected = dotaoss_core::cost_after(105, 9300);
    assert_eq!(
        blast.mana_cost(),
        Some(expected),
        "Scepter Arctic Burn has 0 cooldown and must not count as a ready Harmonizer spell (expected {expected}, got {:?})",
        blast.mana_cost()
    );
}

// ---------------------------------------------------------------------------
// DC-135: Pause freeze boundary hero death preserves DeathRecap
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: events_lost_at_freeze saves Died while retain_pause_legal clears combat_log_buf before RecapTracker runs, wiping Kit::recap"]
fn pause_freeze_boundary_hero_death_preserves_death_recap() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.combat_log_names = vec![
        "npc_dota_hero_antimage",
        "npc_dota_hero_lina",
        "lina_laguna_blade",
    ];

    // Tick 3002: game pauses right as Lina kills Anti-Mage on the freeze tick (100.067s -> 3002).
    let dmg = encode_combat_log_damage_ex(
        1,
        0,
        Some(2),
        450,
        2,
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.067,
    );
    let death = encode_combat_log_death_ex(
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
                1,
                vec![
                    (&[0, 1], Val::Bool(true)), // m_bGamePaused
                    (&[0, 3], Val::I32(3002)),  // m_nPauseStartTick
                ],
            ),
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

    // Tick 3004: game unpauses; Anti-Mage is still dead with respawn_left > 0.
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

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| matches!(ev, EventKind::Died { .. })),
        "sanity: freeze-boundary hero death must still emit EventKind::Died"
    );
    let snap = decoded.snapshots.last().expect("final snapshot");
    let am_player = snap
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .expect("Anti-Mage player");
    let kit = am_player
        .kit()
        .expect("sanity: dead Anti-Mage after unpause must expose Kit");
    assert!(
        kit.recap.as_ref().is_some_and(|r| r.total == 450),
        "hero death on pause freeze boundary must preserve DeathRecap (total=450), got {:?}",
        kit.recap
    );
}

// ---------------------------------------------------------------------------
// DC-136: Pause freeze boundary Roshan death preserves BossFell and LairView
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: freeze_death_victim only checks buildings and heroes, dropping Roshan BossFell and LairView update at a pause freeze boundary"]
fn pause_freeze_boundary_roshan_death_preserves_boss_fell_and_lair() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_AXE);
    let mut roshan = NpcSpec::new(20, CLS_ROSHAN, TEAM_NEUTRAL, (200.0, 0.0));
    roshan.hp = 6000;
    roshan.max_hp = 6000;
    demo.npcs.push(roshan);
    demo.combat_log_names = vec!["npc_dota_hero_antimage", "npc_dota_roshan"];

    // Tick 3002: Roshan dies on the pause freeze tick.
    let rosh_death = encode_combat_log_death_ex(
        0,
        1,
        None,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_NEUTRAL as u32,
        100.067,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                1,
                vec![(&[0, 1], Val::Bool(true)), (&[0, 3], Val::I32(3002))],
            ),
            DeltaEnt::Update(20, vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))]),
        ],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[rosh_death]),
        )],
    });

    // Tick 3004: unpause.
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

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots[0]
            .units
            .iter()
            .any(|u| u.kind == UnitKind::Roshan),
        "sanity: Roshan must be alive on opening snapshot"
    );
    let has_boss_fell = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::BossFell {
                    objective: ObjectiveKind::Roshan,
                    ..
                }
            )
        });
    let final_lair = decoded
        .snapshots
        .last()
        .and_then(|s| s.lairs.first())
        .expect("Roshan lair");
    assert!(
        has_boss_fell && final_lair.falls == 1 && final_lair.fell_at.is_some(),
        "Roshan death on pause freeze boundary must emit BossFell and update LairView (has_boss_fell={has_boss_fell}, lair={final_lair:?})"
    );
}

// ---------------------------------------------------------------------------
// DC-137: Melee attack fallback skips unseen invisible enemy
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: combat_state::nearest_melee_target ignores seen_by and invisibility, attributing a missed melee swing to an unseen invisible hero"]
fn melee_attack_fallback_skips_unseen_invisible_enemy() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_RIKI);
    demo.rad_hero.pos = (0.0, 0.0);
    // Invisible unseen Dire Riki stands 40 units from Anti-Mage.
    demo.dire_hero.pos = (40.0, 0.0);
    demo.dire_hero.state64 = S2_INVISIBLE;
    demo.rad_hidden_indices.push(11);

    // Visible Dire lane creep stands 120 units from Anti-Mage.
    let creep = NpcSpec::new(20, CLS_CREEP_LANE, TEAM_DIRE, (120.0, 0.0));
    demo.npcs.push(creep);

    // Tick 3002: Anti-Mage completes a melee swing (m_flLastAttackTime advances from 0.0 to 100.067)
    // with no Damaged event (e.g. missed uphill) and no explicit Attack order.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(10, vec![(&[22], Val::F32(100.067))])],
        msgs: vec![],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let am_id = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ANTIMAGE))
        .expect("Anti-Mage")
        .id;
    let riki = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::RIKI))
        .expect("Riki");
    let creep_id = snap
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepMelee)
        .expect("Dire melee creep")
        .id;
    assert_eq!(
        riki.seen_by.map(|s| s.radiant),
        Some(false),
        "sanity: invisible Dire Riki must not be seen by Radiant"
    );

    let targets: Vec<_> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::AttackLaunched { attacker, target } if attacker == am_id => Some(target),
            _ => None,
        })
        .collect();
    assert!(
        !targets.is_empty(),
        "sanity: advancing m_flLastAttackTime must emit EventKind::AttackLaunched"
    );
    assert_eq!(
        targets,
        vec![Some(creep_id)],
        "nearest_melee_target must skip unseen invisible Riki ({:?}) and pick visible Dire creep ({:?}), got {targets:?}",
        riki.id,
        creep_id
    );
}
