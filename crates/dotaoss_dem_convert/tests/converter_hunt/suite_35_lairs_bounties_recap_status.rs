//! converter RED contracts (`DC-358`..`DC-367`): same-tick Roshan lair death updates,
//! Flagbearer Creep bounty awards, allied true-sight Observer Ward deward bounties, death recap
//! Pure (`damage_type == 0`) classification and golden neutral IDs, Meepo clone Lotus Pool
//! plucks, teleport fallback target filtering, feared status implications, disassembly window
//! expiry on hero death, and spectator power-rune forecast fallback.

use crate::support::{
    CLS_CREEP_LANE, CLS_CREEP_NEUTRAL, CLS_LOTUS_POOL, CLS_ROSHAN, CLS_TOWER,
    DOTA_UM_COMBAT_LOG_BULK_DATA, DeltaEnt, ExtraTick, HERO_AXE, HERO_LINA, HERO_MEEPO,
    HERO_NECROPHOS, HERO_SNIPER, HeroSpec, ItemSpec, ModSpec, NpcSpec, S2_FEARED, S2_HEXED,
    SyntheticDemo, TEAM_DIRE, TEAM_NEUTRAL, TEAM_RADIANT, Val, convert_and_validate,
    encode_combat_log_bulk, encode_combat_log_damage_ex, encode_combat_log_death,
    encode_combat_log_gold, encode_combat_log_unit_death, s2_pos,
};
use dotadem::Handle;
use dotaoss_proto::{
    Disassembly, EffectId, EventKind, Fixed, GoldWhy, ItemId, ObjectiveKind, Payment,
    RecapAttacker, SeenBy, SlotId, StatusFlags, Team, UnitKind, UnitView, Vec2, WorldView,
};

fn find_hero(view: &WorldView, team: Team) -> &UnitView {
    view.units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == team)
        .expect("hero present")
}

/// DC-358: `tick_passes::step_combat_and_objectives` constructs `WorldView::lairs[0]` before
/// `Converter::on_tick_end` inspects `EventKind::BossFell { objective: Roshan }` and updates
/// `roshan_falls`, `roshan_fell_at`, and `roshan_alive_seen` without patching `view.lairs[0]`
/// in-place, leaving `LairView` one tick stale on Roshan's death tick.
#[test]
#[ignore = "pv3 RED: Roshan BossFell updates roshan_falls/fell_at/alive_seen after WorldView::lairs is built, leaving LairView stale on the death tick"]
fn roshan_boss_fell_updates_lair_view_on_death_tick() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (6500.0, 6200.0);
    demo.dire_hidden_indices.push(25);

    let rosh_unit_name = demo.add_unit_name("npc_dota_roshan");
    let mut rosh = NpcSpec::new(25, CLS_ROSHAN, TEAM_NEUTRAL, (150.0, 0.0));
    rosh.hp = 6000;
    rosh.max_hp = 6000;
    rosh.unit_name_idx = Some(rosh_unit_name);
    demo.npcs.push(rosh);

    demo.combat_log_names = vec!["", "npc_dota_hero_lina", "npc_dota_roshan"];
    let t1_secs = (demo.base_server_tick + 2) as f32 / 30.0;
    let death_entry =
        encode_combat_log_unit_death(1, 2, TEAM_RADIANT as u32, TEAM_NEUTRAL as u32, t1_secs);
    let bulk = encode_combat_log_bulk(&[death_entry]);

    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![DeltaEnt::Delete(25)],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 2,
        "expected pre-death and death snapshots"
    );

    // Sanity control: on tick 0 Roshan stands alive and visible to Radiant.
    let lair0 = decoded.snapshots[0]
        .lairs
        .first()
        .expect("Roshan lair on tick 0");
    assert_eq!(lair0.falls, 0, "sanity: Roshan has not fallen on tick 0");
    assert_eq!(
        lair0.fell_at, None,
        "sanity: fell_at must be None before death"
    );
    assert!(
        lair0.alive_known_by.radiant,
        "sanity: Radiant saw Roshan alive on tick 0"
    );

    // Sanity control: BossFell { objective: Roshan } is emitted on tick 1.
    let death_tick = decoded.snapshots[1].tick;
    let boss_fell_on_tick1 = decoded.events.iter().any(|(tick, evs)| {
        *tick == death_tick.index()
            && evs.iter().any(|ev| {
                matches!(
                    ev,
                    EventKind::BossFell {
                        objective: ObjectiveKind::Roshan,
                        ..
                    }
                )
            })
    });
    assert!(
        boss_fell_on_tick1,
        "sanity: EventKind::BossFell for Roshan must be emitted on tick 1"
    );

    // Target: WorldView::lairs[0] on the exact BossFell tick must already reflect the fall.
    let lair1 = decoded.snapshots[1]
        .lairs
        .first()
        .expect("Roshan lair on tick 1");
    assert_eq!(
        lair1.falls, 1,
        "LairView::falls must increment to 1 on the exact Roshan BossFell tick, got {}",
        lair1.falls
    );
    assert_eq!(
        lair1.fell_at,
        Some(death_tick),
        "LairView::fell_at must equal the death tick on BossFell, got {:?}",
        lair1.fell_at
    );
    assert_eq!(
        lair1.alive_known_by,
        SeenBy::default(),
        "LairView::alive_known_by must clear immediately on BossFell, got {:?}",
        lair1.alive_known_by
    );
}

/// DC-359: `events::award_unit_kill_gold` matches only the first `DOTA_COMBATLOG_GOLD` entry to
/// the killing hero and never emits `EventKind::Died::awards` with
/// `GoldAwardKind::FlagbearerBonus`. When a Flagbearer Creep dies, Dota 7.42a logs the killer's
/// creep bounty (`reason = 13`), the killer's Flagbearer bonus (`reason = 13`), and each nearby
/// ally's Flagbearer bonus (`reason = 13`) at the same timestamp.
#[test]
fn flagbearer_creep_kill_emits_flagbearer_bonus_awards_and_total_bounty() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);

    // Add allied Radiant Sniper (player_id = 2, team_slot = 1, slot = 1).
    let sniper_cls = demo.register_hero_class(HERO_SNIPER);
    let mut sniper = HeroSpec::new(12, sniper_cls, TEAM_RADIANT, 2);
    sniper.pos = (200.0, 0.0);
    let sniper_h = Handle::new(sniper.idx, 1).raw();
    demo.extra_heroes.push(sniper);
    demo.extra_pr_fields.extend([
        (vec![0, 2, 0], Val::I32(TEAM_RADIANT)),
        (vec![0, 2, 1], Val::I32(2)),
        (vec![1, 2, 0], Val::I32(HERO_SNIPER.valve_id)),
        (vec![1, 2, 1], Val::U32(sniper_h)),
        (vec![1, 2, 2], Val::I32(1)),
        (vec![1, 2, 3], Val::I32(1)),
        (vec![1, 2, 4], Val::I32(0)),
    ]);

    let fb_name = demo.add_unit_name("npc_dota_creep_badguys_flagbearer");
    let mut fb = NpcSpec::new(30, CLS_CREEP_LANE, TEAM_DIRE, (120.0, 0.0));
    fb.hp = 100;
    fb.max_hp = 550;
    fb.unit_name_idx = Some(fb_name);
    demo.npcs.push(fb);

    demo.combat_log_names = vec![
        "",
        "npc_dota_hero_lina",
        "npc_dota_hero_sniper",
        "npc_dota_creep_badguys_flagbearer",
    ];
    let t1_secs = (demo.base_server_tick + 2) as f32 / 30.0;
    let g_kill = encode_combat_log_gold(1, 36, 13, t1_secs);
    let death = encode_combat_log_unit_death(1, 3, TEAM_RADIANT as u32, TEAM_DIRE as u32, t1_secs);
    let g_flag_killer = encode_combat_log_gold(1, 48, 13, t1_secs);
    let g_flag_ally = encode_combat_log_gold(2, 48, 13, t1_secs);
    let bulk = encode_combat_log_bulk(&[g_kill, death, g_flag_killer, g_flag_ally]);

    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![DeltaEnt::Delete(30)],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let decoded = convert_and_validate(demo.build());
    let fb_eid = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepFlagbearer)
        .expect("sanity: Flagbearer creep must stand on tick 0")
        .id;

    assert!(
        decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == fb_eid)),
        "sanity: Flagbearer creep Died event must be emitted"
    );
    let paid: Vec<_> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::Paid {
                to,
                payment: Payment::Gold { amount, gross, why },
                from: Some(unit),
                ..
            } if unit == fb_eid => Some((to, why, amount, gross)),
            _ => None,
        })
        .collect();
    assert!(
        paid.contains(&(SlotId::of::<0>(), GoldWhy::KillBounty, 36, 36)),
        "paid must contain KillBounty(36) for Lina, got {paid:?}"
    );
    assert!(
        paid.contains(&(SlotId::of::<0>(), GoldWhy::FlagbearerBonus, 48, 48)),
        "paid must contain FlagbearerBonus(48) for Lina, got {paid:?}"
    );
    assert!(
        paid.contains(&(SlotId::of::<1>(), GoldWhy::FlagbearerBonus, 48, 48)),
        "paid must contain FlagbearerBonus(48) for nearby ally Sniper, got {paid:?}"
    );
}

#[test]
fn two_creeps_killed_in_one_blow_pair_each_preceding_gold_line() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);

    let melee_name = demo.add_unit_name("npc_dota_creep_badguys_melee");
    let ranged_name = demo.add_unit_name("npc_dota_creep_badguys_ranged");
    let mut melee = NpcSpec::new(30, CLS_CREEP_LANE, TEAM_DIRE, (120.0, 0.0));
    melee.hp = 100;
    melee.max_hp = 550;
    melee.unit_name_idx = Some(melee_name);
    let mut ranged = NpcSpec::new(31, CLS_CREEP_LANE, TEAM_DIRE, (180.0, 0.0));
    ranged.hp = 100;
    ranged.max_hp = 300;
    ranged.unit_name_idx = Some(ranged_name);
    demo.npcs.push(melee);
    demo.npcs.push(ranged);

    demo.combat_log_names = vec![
        "",
        "npc_dota_hero_lina",
        "npc_dota_creep_badguys_melee",
        "npc_dota_creep_badguys_ranged",
    ];
    let t1_secs = (demo.base_server_tick + 2) as f32 / 30.0;
    let g_melee = encode_combat_log_gold(1, 36, 13, t1_secs);
    let d_melee =
        encode_combat_log_unit_death(1, 2, TEAM_RADIANT as u32, TEAM_DIRE as u32, t1_secs);
    let g_ranged = encode_combat_log_gold(1, 50, 13, t1_secs);
    let d_ranged =
        encode_combat_log_unit_death(1, 3, TEAM_RADIANT as u32, TEAM_DIRE as u32, t1_secs);
    let bulk = encode_combat_log_bulk(&[g_melee, d_melee, g_ranged, d_ranged]);

    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![DeltaEnt::Delete(30), DeltaEnt::Delete(31)],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let decoded = convert_and_validate(demo.build());
    let melee_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 30)
        .expect("sanity: melee creep on tick 0")
        .id;
    let ranged_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 31)
        .expect("sanity: ranged creep on tick 0")
        .id;

    let paid_for = |victim| {
        decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .find_map(|ev| match *ev {
                EventKind::Paid {
                    payment:
                        Payment::Gold {
                            amount,
                            why: GoldWhy::KillBounty,
                            ..
                        },
                    from: Some(unit),
                    ..
                } if unit == victim => Some(amount),
                _ => None,
            })
    };
    assert_eq!(
        (paid_for(melee_id), paid_for(ranged_id)),
        (Some(36), Some(50)),
        "each creep must receive the GOLD line immediately preceding its DEATH"
    );
}

/// DC-360: `events::award_unit_kill_gold` requires the `DOTA_COMBATLOG_GOLD` recipient to match
/// `death.attacker_name`. When Hero A destroys an enemy Observer Ward revealed by allied Hero B's
/// True Sight, Dota 7.42a credits the `WardKill` (`gold_reason = 20`) gold line to Hero B, causing
/// `award_unit_kill_gold` to miss the gold entry and report `bounty: Some(0)`.
#[test]
fn allied_truesight_observer_deward_credits_ward_bounty_to_died_event() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);

    let sniper_cls = demo.register_hero_class(HERO_SNIPER);
    let mut sniper = HeroSpec::new(12, sniper_cls, TEAM_RADIANT, 2);
    sniper.pos = (200.0, 0.0);
    let sniper_h = Handle::new(sniper.idx, 1).raw();
    demo.extra_heroes.push(sniper);
    demo.extra_pr_fields.extend([
        (vec![0, 2, 0], Val::I32(TEAM_RADIANT)),
        (vec![0, 2, 1], Val::I32(2)),
        (vec![1, 2, 0], Val::I32(HERO_SNIPER.valve_id)),
        (vec![1, 2, 1], Val::U32(sniper_h)),
        (vec![1, 2, 2], Val::I32(1)),
        (vec![1, 2, 3], Val::I32(1)),
        (vec![1, 2, 4], Val::I32(0)),
    ]);

    let obs_cls = demo.register_npc_class("CDOTA_NPC_Observer_Ward");
    let obs_name = demo.add_unit_name("npc_dota_observer_wards");
    let mut ward1 = NpcSpec::new(30, obs_cls, TEAM_DIRE, (100.0, 0.0));
    ward1.hp = 2;
    ward1.max_hp = 8;
    ward1.unit_name_idx = Some(obs_name);
    demo.npcs.push(ward1);

    let mut ward2 = NpcSpec::new(31, obs_cls, TEAM_DIRE, (150.0, 0.0));
    ward2.hp = 2;
    ward2.max_hp = 8;
    ward2.unit_name_idx = Some(obs_name);
    demo.npcs.push(ward2);

    demo.combat_log_names = vec![
        "",
        "npc_dota_hero_lina",
        "npc_dota_hero_sniper",
        "npc_dota_observer_wards",
    ];

    // Tick 1 (sanity control): Lina destroys ward1 and receives the WardKill (reason=20) gold.
    let t1_secs = (demo.base_server_tick + 2) as f32 / 30.0;
    let d1 = encode_combat_log_unit_death(1, 3, TEAM_RADIANT as u32, TEAM_DIRE as u32, t1_secs);
    let g1 = encode_combat_log_gold(1, 168, 20, t1_secs);
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![DeltaEnt::Delete(30)],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[d1, g1]),
        )],
    });

    // Tick 2 (target): Lina destroys ward2, while allied Sniper (True Sight provider) receives the
    // WardKill (reason=20) gold line.
    let t2_secs = (demo.base_server_tick + 4) as f32 / 30.0;
    let d2 = encode_combat_log_unit_death(1, 3, TEAM_RADIANT as u32, TEAM_DIRE as u32, t2_secs);
    let g2 = encode_combat_log_gold(2, 168, 20, t2_secs);
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 4,
        ops: vec![DeltaEnt::Delete(31)],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[d2, g2]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let tick1 = decoded.snapshots[1].tick;
    let tick2 = decoded.snapshots[2].tick;

    let bounty_on = |tick: dotaoss_proto::Tick| {
        decoded
            .events
            .iter()
            .filter(|(t, _)| *t == tick.index())
            .flat_map(|(_, evs)| evs.iter())
            .find_map(|ev| match *ev {
                EventKind::Paid {
                    payment: Payment::Gold { amount, gross, .. },
                    ..
                } => Some((amount, gross)),
                _ => None,
            })
    };

    assert_eq!(
        bounty_on(tick1),
        Some((168, 168)),
        "sanity: self-deward WardKill gold must emit 168 on EventKind::Paid"
    );
    assert_eq!(
        bounty_on(tick2),
        Some((168, 168)),
        "allied True-Sight Observer Ward deward must emit Sniper's 168 WardKill gold on EventKind::Paid"
    );
}

/// DC-361: `RecapTracker::observe_combat_entries` maps `damage_type == Some(0)`
/// (`DOTA_DAMAGE_TYPE_NONE`, used by Dota 7.42a HP-removal / Pure spells such as Heartstopper
/// Aura) to `DamageKind::Physical`, reporting pure damage in `DeathRecap::physical` instead of
/// `DeathRecap::pure`.
#[test]
#[ignore = "pv3 RED: RecapTracker classifies damage_type == 0 as DamageKind::Physical instead of DamageKind::Pure"]
fn death_recap_classifies_damage_type_zero_as_pure_not_physical() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_NECROPHOS);
    demo.combat_log_names = vec![
        "",
        "npc_dota_hero_lina",
        "npc_dota_hero_necrolyte",
        "necrolyte_heartstopper_aura",
        "necrolyte_death_pulse",
    ];

    let t1_secs = (demo.base_server_tick + 2) as f32 / 30.0;
    let pure_hp_rem = encode_combat_log_damage_ex(
        2,
        1,
        Some(3),
        250,
        0, // DOTA_DAMAGE_TYPE_NONE (Pure / HP removal in Dota 7.42a)
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        t1_secs,
    );
    let magical_hit = encode_combat_log_damage_ex(
        2,
        1,
        Some(4),
        300,
        2, // Magical
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        t1_secs,
    );
    let death = encode_combat_log_death(2, 1, t1_secs);
    let bulk = encode_combat_log_bulk(&[pure_hp_rem, magical_hit, death]);

    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(25))]),
            DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
            ),
        ],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let decoded = convert_and_validate(demo.build());
    let recap = decoded.snapshots[1]
        .players
        .iter()
        .find(|p| p.team == Team::Radiant)
        .and_then(|p| p.kit())
        .and_then(|k| k.recap.as_ref())
        .expect("sanity: fallen Radiant hero must carry DeathRecap");

    assert_eq!(recap.total, 550, "sanity: recap total must equal 250 + 300");
    assert_eq!(recap.magical, 300, "sanity: recap magical must equal 300");
    assert_eq!(
        (recap.pure, recap.physical),
        (250, 0),
        "damage_type == 0 Heartstopper damage must count as Pure (250) and not Physical (0), got pure={} physical={}",
        recap.pure,
        recap.physical
    );
}

/// DC-362: `combat_state::recapped_unit` resolves neutral IDs with `catalogue().neutral_by_key`
/// without stripping the `_gold` suffix (unlike `tick_passes`), dropping `NeutralId` to `None`
/// when a golden neutral creep (`npc_dota_neutral_*_gold`) damages or kills a hero.
#[test]
#[ignore = "pv3 RED: combat_state::recapped_unit does not strip _gold suffix on golden neutral creeps, reporting neutral=None in DeathRecap"]
fn golden_neutral_creep_death_recap_preserves_neutral_id() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let normal_unit = demo.add_unit_name("npc_dota_neutral_centaur_khan");
    let mut normal_centaur = NpcSpec::new(30, CLS_CREEP_NEUTRAL, TEAM_NEUTRAL, (150.0, 0.0));
    normal_centaur.unit_name_idx = Some(normal_unit);
    demo.npcs.push(normal_centaur);

    let gold_unit = demo.add_unit_name("npc_dota_neutral_centaur_khan_gold");
    let mut gold_centaur = NpcSpec::new(31, CLS_CREEP_NEUTRAL, TEAM_NEUTRAL, (200.0, 0.0));
    gold_centaur.unit_name_idx = Some(gold_unit);
    demo.npcs.push(gold_centaur);

    demo.combat_log_names = vec![
        "",
        "npc_dota_hero_lina",
        "npc_dota_hero_axe",
        "npc_dota_neutral_centaur_khan",
        "npc_dota_neutral_centaur_khan_gold",
    ];
    let t1_secs = (demo.base_server_tick + 2) as f32 / 30.0;
    let normal_hit = encode_combat_log_damage_ex(
        3,
        1,
        None,
        100,
        1,
        false,
        true,
        false,
        TEAM_NEUTRAL as u32,
        TEAM_RADIANT as u32,
        t1_secs,
    );
    let gold_hit = encode_combat_log_damage_ex(
        4,
        1,
        None,
        200,
        1,
        false,
        true,
        false,
        TEAM_NEUTRAL as u32,
        TEAM_RADIANT as u32,
        t1_secs,
    );
    let axe_finish = encode_combat_log_damage_ex(
        2,
        1,
        None,
        150,
        1,
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        t1_secs,
    );
    let death = encode_combat_log_death(2, 1, t1_secs);
    let bulk = encode_combat_log_bulk(&[normal_hit, gold_hit, axe_finish, death]);

    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(25))]),
            DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
            ),
        ],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let decoded = convert_and_validate(demo.build());
    let expected_centaur_id = dotaoss_core::NEUTRALS
        .iter()
        .find(|n| n.unit == "npc_dota_neutral_centaur_khan")
        .expect("centaur khan in NEUTRALS")
        .kind
        .id();
    // Sanity: tick_passes strips `_gold`, so both live neutral units resolve `neutral_creep`.
    let live_gold = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 31)
        .expect("golden centaur standing on tick 0");
    assert_eq!(
        live_gold.neutral_creep,
        Some(expected_centaur_id),
        "sanity: live golden neutral unit must resolve CentaurConqueror NeutralId"
    );

    let recap = decoded.snapshots[1]
        .players
        .iter()
        .find(|p| p.team == Team::Radiant)
        .and_then(|p| p.kit())
        .and_then(|k| k.recap.as_ref())
        .expect("sanity: fallen hero must have DeathRecap");
    assert_eq!(
        recap.total, 450,
        "sanity: recap total must equal 100 + 200 + 150"
    );

    let unmapped_neutral = recap.rows.iter().find(|r| {
        matches!(
            r.attacker,
            RecapAttacker::Unit {
                kind: UnitKind::CreepNeutral,
                neutral: None,
                ..
            }
        )
    });
    assert!(
        unmapped_neutral.is_none(),
        "golden neutral creep must resolve NeutralId instead of neutral=None in DeathRecap; rows={:?}",
        recap.rows
    );
    let centaur_row = recap
        .rows
        .iter()
        .find(|r| {
            r.attacker
                == RecapAttacker::Unit {
                    kind: UnitKind::CreepNeutral,
                    neutral: Some(expected_centaur_id),
                    tier: None,
                }
        })
        .expect("CentaurConqueror row present");
    assert_eq!(
        centaur_row.total, 300,
        "regular (100) and golden (200) Centaur Conqueror blows must fold into one NeutralId row of 300"
    );
}

/// DC-363: `Converter::step_lotus_pools` resolves pluck position and actor solely via
/// `self.hero_entity_id.get(&seat.slot)` (the primary hero) without checking non-illusion Meepo
/// clones. When a Meepo clone plucks a lotus from the top pool while primary Meepo stands near the
/// bottom pool, `step_lotus_pools` decrements the wrong pool and attributes `LotusPlucked::unit`
/// to the primary Meepo instead of the clone.
#[test]
#[ignore = "pv3 RED: step_lotus_pools uses only primary hero_entity_id, decrementing the wrong Lotus Pool and misattributing LotusPlucked::unit when a Meepo clone plucks"]
fn meepo_clone_lotus_pluck_decrements_clone_pool_and_attributes_clone() {
    let mut demo = SyntheticDemo::new(HERO_MEEPO, HERO_AXE);
    // Start at 3:10 post-horn (horn at 90s = tick 2700 -> 3:00 growth at tick 8100).
    demo.game_start_time = 90.0;
    demo.base_server_tick = 8_400;

    // Primary Meepo stands 500u from bottom Lotus Pool (outside the 175u pluck radius, inside
    // step_lotus_pools' 1600u fallback window).
    demo.rad_hero.pos = (6000.0, -5000.0);

    // Meepo clone stands right inside top Lotus Pool at (-6000, 5000).
    let dws_ab = demo.give_rad_ability(30, "meepo_divided_we_stand", 2);
    let clone_idx = 20u32;
    let mut clone = HeroSpec::new(clone_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    clone.pos = (-6000.0, 5000.0);
    clone.is_clone = true;
    clone.abilities.push(dws_ab);
    demo.extra_heroes.push(clone);

    let pool_a_idx = 50u32;
    let pool_b_idx = 51u32;
    let mut pool_a = NpcSpec::new(pool_a_idx, CLS_LOTUS_POOL, TEAM_NEUTRAL, (6500.0, -5000.0));
    pool_a.hp = 100;
    pool_a.max_hp = 100;
    demo.npcs.push(pool_a);

    let mut pool_b = NpcSpec::new(pool_b_idx, CLS_LOTUS_POOL, TEAM_NEUTRAL, (-6000.0, 5000.0));
    pool_b.hp = 100;
    pool_b.max_hp = 100;
    demo.npcs.push(pool_b);

    // Tick 1: initialize `m_iLotusesTaken = 0`; Tick 2: increment to 1 as the clone plucks from pool_b.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 8_402,
        ops: vec![DeltaEnt::Update(3, vec![(&[2, 0, 5], Val::I32(0))])],
        msgs: Vec::new(),
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 8_404,
        ops: vec![DeltaEnt::Update(3, vec![(&[2, 0, 5], Val::I32(1))])],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 3,
        "expected baseline, initialized, and pluck snapshots"
    );

    // Sanity control: on tick 1 both pools hold 1 grown lotus and the Meepo clone stands alive.
    let snap1 = &decoded.snapshots[1];
    let clone_eid = snap1
        .units
        .iter()
        .find(|u| u.id.index() == clone_idx && !u.is_illusion)
        .expect("sanity: Meepo clone must be projected as a real Hero unit")
        .id;
    let pool_a_1 = snap1
        .pools
        .iter()
        .find(|p| p.id.index() == pool_a_idx)
        .expect("sanity: bottom pool present");
    let pool_b_1 = snap1
        .pools
        .iter()
        .find(|p| p.id.index() == pool_b_idx)
        .expect("sanity: top pool present");
    assert_eq!(
        (pool_a_1.lotuses, pool_b_1.lotuses),
        (1, 1),
        "sanity: both Lotus Pools must hold 1 grown lotus at 3:10 post-horn"
    );

    let plucked = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::LotusPlucked { pool, unit, .. } => Some((pool, unit)),
            _ => None,
        })
        .expect("sanity: EventKind::LotusPlucked must be emitted when m_iLotusesTaken increments");

    // Target: plucking at pool_b must decrement pool_b (leaving pool_a at 1) and attribute clone.
    let snap2 = &decoded.snapshots[2];
    let pool_a_2 = snap2
        .pools
        .iter()
        .find(|p| p.id.index() == pool_a_idx)
        .expect("bottom pool on tick 2");
    let pool_b_2 = snap2
        .pools
        .iter()
        .find(|p| p.id.index() == pool_b_idx)
        .expect("top pool on tick 2");
    assert_eq!(
        (pool_a_2.lotuses, pool_b_2.lotuses),
        (1, 0),
        "Meepo clone pluck at top pool must decrement top pool to 0 and leave bottom pool at 1, got (bottom={}, top={})",
        pool_a_2.lotuses,
        pool_b_2.lotuses
    );
    assert_eq!(
        plucked,
        (pool_b_2.id, Some(clone_eid)),
        "LotusPlucked must name top pool ({:?}) and Meepo clone ({:?}), got {:?}",
        pool_b_2.id,
        clone_eid,
        plucked
    );
}

/// DC-364: `Converter::build_teleports` resolves a missing `custom_entity_handle` by scanning
/// allied units with `kind_def(u.kind).structure` instead of `kind_def(u.kind).takes_scrolls`,
/// attributing `TeleportView::building` to a closer non-teleportable `UnitKind::Filler` (Effigy)
/// instead of the allied Tower.
#[test]
#[ignore = "pv3 RED: build_teleports fallback scans kind_def.structure instead of takes_scrolls, picking non-teleportable Filler over Tower"]
fn teleport_fallback_building_skips_non_teleportable_filler_for_tower() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (-4000.0, -4000.0);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();

    let filler_cls = demo.register_npc_class("CDOTA_BaseNPC_Filler");
    let filler_name = demo.add_unit_name("npc_dota_goodguys_fillers");
    let mut filler = NpcSpec::new(30, filler_cls, TEAM_RADIANT, (1000.0, 0.0));
    filler.unit_name_idx = Some(filler_name);
    demo.npcs.push(filler);

    let tower_name = demo.add_unit_name("npc_dota_goodguys_tower3_mid");
    let mut tower = NpcSpec::new(31, CLS_TOWER, TEAM_RADIANT, (1250.0, 0.0));
    tower.unit_name_idx = Some(tower_name);
    demo.npcs.push(tower);

    let tp_cls = demo.add_modifier_name("modifier_teleporting");
    let base_secs = demo.base_server_tick as f32 / 30.0;
    let mut tp = ModSpec::new(rad_h, 0, tp_cls);
    tp.creation_time = base_secs;
    tp.duration = 3.0;
    tp.caster_handle = Some(rad_h);
    // Destination lies 50u from the Filler and 200u from the Tower (within 575u scroll reach).
    tp.v_end = Some((1050.0, 0.0, 0.0));
    demo.modifiers.push(tp);

    let decoded = convert_and_validate(demo.build());
    let view = &decoded.snapshots[0];
    let filler_unit = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Filler)
        .expect("sanity: Filler present");
    let tower_unit = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower)
        .expect("sanity: Tower present");
    assert!(
        !dotaoss_core::kind_def(filler_unit.kind).takes_scrolls,
        "sanity: Filler has takes_scrolls == false"
    );
    assert!(
        dotaoss_core::kind_def(tower_unit.kind).takes_scrolls,
        "sanity: Tower has takes_scrolls == true"
    );

    let tp_view = view
        .teleports
        .iter()
        .find(|t| t.slot == SlotId::of::<0>())
        .expect("sanity: TeleportView emitted");
    assert_eq!(
        tp_view.building, tower_unit.id,
        "TeleportView::building fallback must select scroll-eligible Tower ({:?}) and skip non-teleportable Filler ({:?}), got {:?}",
        tower_unit.id, filler_unit.id, tp_view.building
    );
}

/// DC-365: `convert::compute_unit_status_bits` implies `SILENCED | DISARMED | MUTED` for
/// `unit_state::HEXED` but omits those implied controls for `unit_state::FEARED` (contrary to
/// `dotaoss_core::State::with_implied`), clearing them from both `UnitView::statuses` and the fear
/// effect's `EffectView::effective_controls`.
#[test]
#[ignore = "pv3 RED: compute_unit_status_bits omits SILENCED|DISARMED|MUTED implied controls for unit_state::FEARED"]
fn feared_unit_status_flags_imply_silenced_disarmed_and_muted() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.state64 = S2_FEARED;
    demo.dire_hero.state64 = S2_HEXED;

    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let fear_cls = demo.add_modifier_name("modifier_nevermore_requiem_fear");
    let base_secs = demo.base_server_tick as f32 / 30.0;
    let mut fear = ModSpec::new(rad_h, 0, fear_cls);
    fear.creation_time = base_secs;
    fear.duration = 2.0;
    fear.caster_handle = Some(dire_h);
    demo.modifiers.push(fear);

    let decoded = convert_and_validate(demo.build());
    let view = &decoded.snapshots[0];
    let implied = StatusFlags::SILENCED | StatusFlags::DISARMED | StatusFlags::MUTED;

    // Sanity control: HEXED already implies SILENCED | DISARMED | MUTED.
    let axe = find_hero(view, Team::Dire);
    assert_eq!(
        axe.statuses.bits & (StatusFlags::HEXED | implied),
        StatusFlags::HEXED | implied,
        "sanity: HEXED must imply SILENCED|DISARMED|MUTED"
    );

    // Target: FEARED must likewise imply SILENCED | DISARMED | MUTED on statuses and effect.
    let lina = find_hero(view, Team::Radiant);
    let expected_fear_bits = StatusFlags::FEARED | implied;
    assert_eq!(
        lina.statuses.bits & expected_fear_bits,
        expected_fear_bits,
        "FEARED unit must imply SILENCED|DISARMED|MUTED in UnitView::statuses, got {:#x}",
        lina.statuses.bits
    );
    let fear_eff = lina
        .effects
        .iter()
        .find(|e| e.id == EffectId::FEARED)
        .expect("sanity: EffectId::FEARED present");
    assert_eq!(
        fear_eff.effective_controls, expected_fear_bits,
        "EffectId::FEARED effective_controls must equal FEARED|SILENCED|DISARMED|MUTED, got {:#x}",
        fear_eff.effective_controls
    );
}

/// DC-366: `kit::compute_disassembly` checks only `m_flAssembledTime` against `now_secs` without
/// terminating the 10-second disassembly window when the carrier dies (`dotaoss_world`
/// `fight.rs:861`: `"the window ends with its carrier"`), leaving `Disassembly::Window` active on
/// items inside a fallen hero's `PlayerView::kit`.
#[test]
#[ignore = "pv3 RED: kit::compute_disassembly ignores hero death, preserving Disassembly::Window in fallen PlayerView::kit"]
fn hero_death_clears_item_disassembly_window_in_fallen_kit() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let base_secs = demo.base_server_tick as f32 / 30.0;
    let lotus_name = demo.add_entity_name("item_lotus_orb");
    let mut lotus = ItemSpec::new(40, lotus_name, 0);
    lotus.purchased_price = 3850;
    lotus.purchase_time = base_secs - 2.0;
    lotus.disassemblable = true;
    lotus.assembled_time = base_secs - 2.0;
    demo.items.push(lotus);
    demo.rad_hero.items.push((0, Handle::new(40, 1).raw()));

    // Tick 1 (+1s): Lina dies while still within 10s of `m_flAssembledTime`.
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 30,
        ops: vec![
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(25))]),
            DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
            ),
        ],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 2,
        "expected alive and dead ticks"
    );

    // Sanity control: while alive on tick 0, Lotus Orb is within its 10s disassembly window.
    let alive_lotus = find_hero(&decoded.snapshots[0], Team::Radiant)
        .items
        .iter()
        .flatten()
        .find(|it| it.id == ItemId::LOTUS_ORB)
        .expect("sanity: Lotus Orb present while alive");
    assert!(
        matches!(alive_lotus.disassembly(), Some(Disassembly::Window { .. })),
        "sanity: fresh Lotus Orb while alive must report Disassembly::Window, got {:?}",
        alive_lotus.disassembly()
    );

    // Target: after hero death on tick 1, the disassembly window ends immediately.
    let dead_lotus = decoded.snapshots[1]
        .players
        .iter()
        .find(|p| p.team == Team::Radiant)
        .and_then(|p| p.kit())
        .and_then(|kit| {
            kit.items
                .iter()
                .flatten()
                .find(|it| it.id == ItemId::LOTUS_ORB)
        })
        .expect("sanity: Lotus Orb present in fallen kit");
    assert_eq!(
        dead_lotus.disassembly(),
        None,
        "hero death must terminate Disassembly::Window on carried items in PlayerView::kit, got {:?}",
        dead_lotus.disassembly()
    );
}

/// DC-367: `Converter::project_forecasts` falls back to `CDOTA_DataSpectator` for Roshan's
/// `predicted_respawn_at` when no team has Oracle, but computes `WorldView::predicted_power_rune`
/// solely over Oracle-entitled teams, leaving `predicted_power_rune == None` in non-Oracle
/// matches even when `CDOTA_DataSpectator.m_hNextPowerRuneSpawner` is populated.
#[test]
#[ignore = "pv3 RED: project_forecasts omits CDOTA_DataSpectator fallback for WorldView::predicted_power_rune in non-Oracle matches"]
fn spectator_power_rune_forecast_populated_without_oracle() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let spawner_cls = demo.register_npc_class("CDOTA_Item_RuneSpawner_Powerup");
    let spec_cls = demo.register_npc_class("CDOTA_DataSpectator");

    let spawner_pos = (-1640.0_f32, 984.0_f32);
    let (scx, scy, svx, svy) = s2_pos(spawner_pos.0, spawner_pos.1);
    let spawner_h = Handle::new(35, 1).raw();
    let t1_secs = (demo.base_server_tick + 2) as f32 / 30.0;

    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![
            DeltaEnt::Create(
                35,
                spawner_cls,
                vec![
                    (&[0], Val::Bool(true)),
                    (&[0, 0], Val::U32(scx)),
                    (&[0, 1], Val::U32(scy)),
                    (&[0, 2], Val::F32(svx)),
                    (&[0, 3], Val::F32(svy)),
                ],
            ),
            DeltaEnt::Create(
                36,
                spec_cls,
                vec![
                    (&[0], Val::U32(spawner_h)),
                    (&[1], Val::U32(2)), // ROSHAN_RESPAWN_WINDOW
                    (&[2], Val::F32(t1_secs + 60.0)),
                ],
            ),
        ],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let view = &decoded.snapshots[1];

    // Sanity control: CDOTA_DataSpectator is observed and read by project_forecasts for Roshan.
    let lair = view.lairs.first().expect("Roshan lair present");
    assert!(
        lair.predicted_respawn_at.is_some(),
        "sanity: CDOTA_DataSpectator Roshan respawn forecast must populate LairView::predicted_respawn_at"
    );

    // Target: CDOTA_DataSpectator.m_hNextPowerRuneSpawner must also populate predicted_power_rune.
    let expected = Vec2 {
        x: Fixed::from_int(9216 - 1640),
        y: Fixed::from_int(9216 + 984),
    };
    assert_eq!(
        view.predicted_power_rune,
        Some(expected),
        "non-Oracle full WorldView must populate predicted_power_rune from CDOTA_DataSpectator, got {:?}",
        view.predicted_power_rune
    );
}
