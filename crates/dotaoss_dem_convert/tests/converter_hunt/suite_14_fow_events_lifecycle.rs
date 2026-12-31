//! Converter RED contracts for projectile expiry, combat-log attribution,
//! FoW vision sources, status flags, mana costs, and lifecycle events.

use crate::support::{
    AbilitySpec, CLS_CREEP_LANE, CLS_SPIRIT_BEAR, CLS_TOWER, DOTA_UM_COMBAT_LOG_BULK_DATA,
    DOTA_UM_SPECTATOR_UNIT_ORDERS, DOTA_UM_TE_PROJECTILE, DeltaEnt, ExtraTick, HERO_ANTIMAGE,
    HERO_BOUNTY_HUNTER, HERO_CENTAUR, HERO_HUSKAR, HERO_LINA, HERO_LONE_DRUID, HERO_MEEPO,
    HERO_PHANTOM_ASSASSIN, HERO_RIKI, HERO_RUBICK, HERO_SNIPER, HERO_VIPER, HeroSpec, ModSpec,
    NpcSpec, S2_ATTACK_IMMUNE, S2_DISARMED, S2_INVULNERABLE, S2_OUT_OF_GAME, S2_ROOTED,
    ST_ACTIVE_MODIFIERS, SVC_UPDATE_STRING_TABLE, SyntheticDemo, TEAM_DIRE, TEAM_RADIANT, Val,
    convert_and_validate, encode_combat_log_attack_hit, encode_combat_log_bulk,
    encode_combat_log_death_ex, encode_combat_log_death_illusion, encode_combat_log_gold,
    encode_combat_log_unit_death, encode_modifier_removed, encode_order_cast_toggle_auto,
    encode_tracking_projectile, s2_pos, update_string_table,
};
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, Angle, EffectId, EventKind, FlightEnd, Inflictor, Order, RecordedOrder,
    RelocationCause, SlotId, StatusFlags,
};
#[cfg(feature = "viewer")]
use dotaoss_proto::{ItemId, Team, UnitKind};

/// `ActiveProjectile::advance` checks `!(scene.is_active)(handle)` when the target hero leaves
/// `view.units`, but dead Source 2 hero entities remain active (`is_active() == true`), causing
/// a tracking spell whose target died mid-flight to emit `FlightEnd::Impact` and `EventKind::Landed`
/// at the corpse instead of `FlightEnd::Expired` without `Landed`.
#[test]
fn tracking_spell_expires_without_landed_when_target_hero_dies_mid_flight() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    let ab_h = demo.give_rad_ability(40, "vengefulspirit_magic_missile", 1);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();

    // Tick 3002: launch Magic Missile (speed 800 -> ~0.5s / 15 ticks to travel 400u).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE,
            encode_tracking_projectile(rad_h, dire_h, 800, false, Some(ab_h), 777, 3002),
        )],
    });
    // Tick 3004: Dire Anti-Mage dies (`m_lifeState = 2`, `m_iHealth = 0`), entity remains active.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Update(
            11,
            vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
        )],
        msgs: Vec::new(),
    });
    // Advance through arrival (~tick 3017..3024).
    for srv in (3006..=3026).step_by(2) {
        demo.extra_ticks.push(ExtraTick {
            server_tick: srv,
            ops: Vec::new(),
            msgs: Vec::new(),
        });
    }

    let decoded = convert_and_validate(demo.build());
    let launched = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|e| {
            if let EventKind::ProjectileLaunched {
                missile,
                inflictor: Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE)),
                ..
            } = *e
            {
                Some(missile)
            } else {
                None
            }
        });
    let missile_id = launched.expect("Magic Missile ProjectileLaunched must be emitted");
    assert!(
        decoded
            .snapshots
            .iter()
            .skip(2)
            .all(|view| view.units.iter().all(|u| u.id.index() != 11)),
        "dead Dire hero must be absent from post-death snapshots"
    );
    let ended_reason = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|e| match *e {
            EventKind::ProjectileEnded {
                missile, reason, ..
            } if missile == missile_id => Some(reason),
            _ => None,
        })
        .expect("tracking spell must emit ProjectileEnded");
    let landed = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .any(|e| matches!(*e, EventKind::Landed { missile: Some(m), .. } if m == missile_id));

    assert_eq!(
        ended_reason,
        FlightEnd::Expired,
        "tracking spell whose target hero died mid-flight must end with FlightEnd::Expired"
    );
    assert!(
        !landed,
        "expired tracking spell targeting a dead hero must not emit EventKind::Landed"
    );
}

/// `award_unit_kill_gold` resolves `recipient` solely via `ctx.hero_slot_by_key`, omitting
/// `ctx.summon_owner_by_name`. When a player-owned summon (e.g. Lone Druid's Spirit Bear) last-hits
/// a creep and the matching `GOLD` entry credits the owning hero, `Died::{bounty, bounty_gross}`
/// remain `0` instead of the earned bounty.
#[test]
fn summon_creep_kill_bounty_attributes_gold_to_died_event() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_ANTIMAGE);
    let bear_uname = demo.add_unit_name("npc_dota_lone_druid_bear1");
    let creep_uname = demo.add_unit_name("npc_dota_creep_badguys_melee");

    let mut bear = NpcSpec::new(35, CLS_SPIRIT_BEAR, TEAM_RADIANT, (50.0, 0.0));
    bear.owner_handle = Handle::new(10, 1).raw();
    bear.player_id = 0;
    bear.unit_name_idx = Some(bear_uname);
    demo.npcs.push(bear);

    let mut creep = NpcSpec::new(36, CLS_CREEP_LANE, TEAM_DIRE, (100.0, 0.0));
    creep.hp = 40;
    creep.max_hp = 550;
    creep.unit_name_idx = Some(creep_uname);
    demo.npcs.push(creep);

    demo.combat_log_names = vec![
        "",
        "npc_dota_lone_druid_bear1",
        "npc_dota_creep_badguys_melee",
        "npc_dota_hero_lone_druid",
    ];
    let death_entry =
        encode_combat_log_unit_death(1, 2, TEAM_RADIANT as u32, TEAM_DIRE as u32, 100.066);
    let gold_entry = encode_combat_log_gold(3, 42, 13, 100.066);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Delete(36)],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[death_entry, gold_entry]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let killer = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|e| match *e {
            EventKind::Died { unit, killer, .. } if unit.index() == 36 => Some(killer),
            _ => None,
        })
        .expect("creep Died event must be emitted");
    assert_eq!(
        killer.map(|id| id.index()),
        Some(35),
        "Spirit Bear must be attributed as the creep's physical killer"
    );
    let paid = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|e| match *e {
            EventKind::Paid {
                payment: dotaoss_proto::Payment::Gold { amount, gross, .. },
                from: Some(unit),
                ..
            } if unit.index() == 36 => Some((amount, gross)),
            _ => None,
        });
    assert_eq!(
        paid,
        Some((42, 42)),
        "summon creep last-hit must emit EventKind::Paid from owner's GOLD row"
    );
}

/// `AttackHit::new` rejects every combat log entry with `is_attacker_illusion == Some(true)` or
/// `is_target_illusion == Some(true)`, unconditionally suppressing `EventKind::Damaged::critical`
/// even for unambiguous critical strikes on or by illusions.
#[test]
fn unambiguous_critical_strike_involving_illusion_sets_damaged_critical() {
    let mut demo = SyntheticDemo::new(HERO_PHANTOM_ASSASSIN, HERO_ANTIMAGE);
    let dire_cls = demo.dire_hero.class_id;
    let mut ill = HeroSpec::new(35, dire_cls, TEAM_DIRE, 1);
    ill.pos = (100.0, 0.0);
    ill.hp = 1000;
    ill.max_hp = 1000;
    ill.is_phantom = true;
    demo.extra_heroes.push(ill);
    let mod_ill = demo.add_modifier_name("modifier_illusion");
    demo.modifiers
        .push(ModSpec::new(Handle::new(35, 1).raw(), 0, mod_ill));

    demo.combat_log_names = vec![
        "",
        "npc_dota_hero_phantom_assassin",
        "npc_dota_hero_antimage",
    ];
    let crit_marker = encode_combat_log_attack_hit(
        39, // DOTA_COMBATLOG_CRITICAL_DAMAGE
        1,
        2,
        400,
        1000,
        false,
        true,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.066,
    );
    let dmg_entry = encode_combat_log_attack_hit(
        0, // DOTA_COMBATLOG_DAMAGE
        1,
        2,
        300,
        700,
        false,
        true,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.066,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(35, vec![(&[6], Val::I32(700))])],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[crit_marker, dmg_entry]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let critical = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|e| match *e {
            EventKind::Damaged {
                source: Some(src),
                target,
                amount: 300,
                critical,
                ..
            } if src.index() == 10 && target.index() == 35 => Some(critical),
            _ => None,
        })
        .expect("physical attack Damaged event on Dire illusion must be emitted");
    assert!(
        critical,
        "unambiguous critical strike against an enemy illusion must set Damaged::critical = true"
    );
}

/// `project_combat_log_batch` appends a `HeroDeath` whenever `target_name` resolves in
/// `hero_slot_by_key` without checking `is_target_illusion != Some(true)`. When an enemy hero
/// illusion dies in the same batch as a tower-killed enemy hero, `award_kill_gold` attaches
/// hero-kill `GoldAward` entries to the illusion's `Died` event and splits away the real hero's
/// kill gold.
#[test]
fn illusion_death_in_combat_log_batch_does_not_steal_hero_kill_gold() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let dire_cls = demo.dire_hero.class_id;
    let tower_uname = demo.add_unit_name("npc_dota_goodguys_tower1_mid");
    let mut tower = NpcSpec::new(36, CLS_TOWER, TEAM_RADIANT, (-200.0, 0.0));
    tower.unit_name_idx = Some(tower_uname);
    demo.npcs.push(tower);

    let mut ill = HeroSpec::new(35, dire_cls, TEAM_DIRE, 1);
    ill.pos = (50.0, 0.0);
    ill.hp = 50;
    ill.max_hp = 1000;
    ill.is_phantom = true;
    demo.extra_heroes.push(ill);
    let mod_ill = demo.add_modifier_name("modifier_illusion");
    demo.modifiers
        .push(ModSpec::new(Handle::new(35, 1).raw(), 0, mod_ill));

    demo.combat_log_names = vec![
        "",
        "npc_dota_goodguys_tower1_mid",
        "npc_dota_hero_antimage",
        "npc_dota_hero_lina",
    ];
    let real_death = encode_combat_log_death_ex(
        1,
        2,
        None,
        false,
        true,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.066,
    );
    let ill_death = encode_combat_log_death_illusion(
        1,
        2,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.066,
    );
    let team_gold = encode_combat_log_gold(3, 200, 12, 100.066);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(11, vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))]),
            DeltaEnt::Delete(35),
        ],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[real_death, ill_death, team_gold]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let mut real_total = 0i32;
    let mut ill_paid = Vec::new();
    let mut saw_real = false;
    let mut saw_ill = false;
    for ev in decoded.events.iter().flat_map(|(_, evs)| evs) {
        match ev {
            EventKind::Died { unit, .. } if unit.index() == 11 => saw_real = true,
            EventKind::Died { unit, .. } if unit.index() == 35 => saw_ill = true,
            EventKind::Paid {
                payment: dotaoss_proto::Payment::Gold { amount, .. },
                from: Some(unit),
                ..
            } if unit.index() == 11 => real_total += *amount,
            EventKind::Paid {
                payment: dotaoss_proto::Payment::Gold { amount, .. },
                from: Some(unit),
                ..
            } if unit.index() == 35 => ill_paid.push(*amount),
            _ => {}
        }
    }
    assert!(saw_real, "real Dire hero Died event must be emitted");
    assert!(saw_ill, "Dire hero illusion Died event must be emitted");
    assert!(
        ill_paid.is_empty(),
        "illusion death must never receive hero-kill Paid entries: {ill_paid:?}"
    );
    assert_eq!(
        real_total, 200,
        "real hero death must retain the full 200 kill gold without splitting onto the illusion"
    );
}

/// `kit::project_cast_ranges` indexes `RUBICK_ARCANE_SUPREMACY_V.cast_range` with `.at(level - 1)`
/// instead of `edda_value`, clamping Eldwurm's Edda rank-5 Arcane Supremacy cast range bonus to
/// rank 4 (`+200`) instead of extrapolating to `+250`.
#[test]
fn eldwurms_edda_rank_five_arcane_supremacy_extrapolates_cast_range() {
    let mut demo = SyntheticDemo::new(HERO_RUBICK, HERO_ANTIMAGE);
    demo.give_rad_ability(40, "rubick_fade_bolt", 4);
    demo.give_rad_ability(41, "rubick_arcane_supremacy", 5);

    let decoded = convert_and_validate(demo.build());
    let rubick = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Rubick must be present");
    let supremacy = rubick
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::ARCANE_SUPREMACY)
        .expect("Arcane Supremacy must be present");
    assert_eq!(supremacy.level, Some(5));
    let fade_bolt = rubick
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::FADE_BOLT)
        .expect("Fade Bolt must be present");
    assert_eq!(fade_bolt.level, Some(4));

    let cr = &dotaoss_core::heroes::rubick::data::RUBICK_ARCANE_SUPREMACY_V.cast_range;
    let edda_bonus = dotaoss_core::Dec::edda_at(cr.ranks(), 4, |r| cr.at(r)).trunc();
    assert!(
        edda_bonus > cr.at(3).int(),
        "sanity: Edda rank-5 Arcane Supremacy bonus ({edda_bonus}) must exceed rank-4 ({})",
        cr.at(3).int()
    );
    let base_range = dotaoss_core::ability_cast_range(AbilityId::FADE_BOLT, 4);
    assert!(
        fade_bolt.range().unwrap_or(0) > base_range,
        "Arcane Supremacy must add cast range bonus above base {base_range}"
    );
    assert_eq!(
        fade_bolt.range(),
        Some(base_range + edda_bonus),
        "rank-5 Eldwurm's Edda Arcane Supremacy must extrapolate +{edda_bonus} cast range (base {base_range})"
    );
}

/// `orders.rs` admits `CAST_TOGGLE_AUTO` for any autocastable ability without checking
/// `ability.level > 0`, emitting an illegal `Order::ToggleAuto` on an unlearned level-0 spell
/// that `dotaoss_world` rejects with `RejectReason::NotCastable`.
#[test]
fn unlearned_autocast_ability_toggle_auto_order_is_ignored() {
    let mut demo = SyntheticDemo::new(HERO_VIPER, HERO_ANTIMAGE);
    demo.rad_hero.level = 1;
    demo.give_rad_ability(40, "viper_poison_attack", 0);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_toggle_auto(5, 10, 40),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let viper = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Viper must be present");
    let poison = viper
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::POISON_ATTACK)
        .expect("Poison Attack must be present");
    assert_eq!(poison.level, Some(0), "Poison Attack must be unlearned");

    let emitted_toggle = decoded.orders.iter().any(|so| {
        matches!(
            so.order,
            RecordedOrder::Unit {
                order: Order::ToggleAuto { .. },
                ..
            }
        )
    });
    assert!(
        !emitted_toggle,
        "CAST_TOGGLE_AUTO on an unlearned level-0 ability must be ignored, not emitted as Order::ToggleAuto"
    );
}

/// Pass 4 FoW (`team_vision_sources`) applies Bounty Hunter Track's caster vision: target-only
/// (`radius = 1`) without the L25R vision talent (`special_bonus_unique_bounty_hunter_8`), and
/// full shared vision around the tracked target once the L25R talent is learned.
#[test]
fn tracked_enemy_caster_vision_reveals_nearby_fogged_rune() {
    let build_track_demo = |with_l25_vision: bool| {
        let mut demo = SyntheticDemo::new(HERO_BOUNTY_HUNTER, HERO_ANTIMAGE);
        // Keep Radiant Bounty Hunter far from the rune; place Tracked Dire Anti-Mage next to it.
        demo.rad_hero.pos = (-5000.0, -5000.0);
        demo.dire_hero.pos = (0.0, 0.0);
        if with_l25_vision {
            demo.rad_hero.level = 25;
            demo.give_rad_ability(30, "special_bonus_unique_bounty_hunter_8", 1);
        }
        let mod_track = demo.add_modifier_name("modifier_bounty_hunter_track");
        let mut track = ModSpec::new(Handle::new(11, 1).raw(), 0, mod_track);
        track.caster_handle = Some(Handle::new(10, 1).raw());
        demo.modifiers.push(track);
        // Haste rune 150u from Tracked Dire Anti-Mage (outside base Track radius 1, inside L25R).
        demo.runes.push((50, (150.0, 0.0), 1));
        convert_and_validate(demo.build())
    };

    // Without L25R vision talent: Track reveals only the tracked hero, NOT the fogged rune 150u away.
    let base_out = build_track_demo(false);
    let base_rune = base_out.snapshots[0]
        .runes
        .iter()
        .find(|r| r.id.index() == 50)
        .expect("ground rune must be present in full view");
    assert!(
        !base_rune.seen_by.is_some_and(|s| s.radiant),
        "Track without L25R vision talent must not reveal a fogged rune 150u from the tracked target"
    );

    // With L25R vision talent: Track grants shared vision revealing the nearby fogged rune.
    let decoded = build_track_demo(true);
    let view = &decoded.snapshots[0];
    let dire_am = view
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Dire Anti-Mage must be present");
    assert!(
        dire_am
            .effects
            .iter()
            .any(|e| e.id == EffectId::BOUNTY_HUNTER_TRACK
                && e.caster.map(|c| c.index()) == Some(10)),
        "Dire Anti-Mage must carry Bounty Hunter Track cast by Radiant Bounty Hunter"
    );
    let rune = view
        .runes
        .iter()
        .find(|r| r.id.index() == 50)
        .expect("ground rune must be present in full view");
    assert!(
        rune.seen_by.is_some_and(|s| s.radiant),
        "rune 150u from Tracked Dire hero must be visible to Radiant via Track's L25R vision talent"
    );
}

/// Pass 4 FoW (`PointSight::from_unit` + `point_seen_by_geom`) never applies `dotaoss_core::SightCone`
/// for Sniper's Take Aim (`EffectId::TAKE_AIM_BONUS` 120-degree forward vision cone), leaking
/// `seen_by.radiant == true` for a ground rune standing directly behind Sniper.
#[test]
fn sniper_take_aim_sight_cone_withholds_rune_behind_sniper() {
    let mut demo = SyntheticDemo::new(HERO_SNIPER, HERO_ANTIMAGE);
    // Sniper on flat open Radiant mid lane facing East (`Angle { brads: 0 }`); Dire hero far away.
    demo.rad_hero.pos = (-1200.0, -1200.0);
    demo.rad_hero.vision = Some((1800, 800));
    demo.dire_hero.pos = (5000.0, 5000.0);
    let mod_ta = demo.add_modifier_name("modifier_sniper_take_aim_bonus");
    let mut ta = ModSpec::new(Handle::new(10, 1).raw(), 0, mod_ta);
    ta.caster_handle = Some(Handle::new(10, 1).raw());
    demo.modifiers.push(ta);
    // Front rune 200u East (0 degrees off facing); rear rune 200u West (180 degrees behind).
    demo.runes.push((50, (-1000.0, -1200.0), 1));
    demo.runes.push((51, (-1400.0, -1200.0), 3));

    let decoded = convert_and_validate(demo.build());
    let view = &decoded.snapshots[0];
    let sniper = view
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Sniper must be present");
    assert_eq!(
        sniper.facing,
        Angle { brads: 0 },
        "Sniper must face East (+X)"
    );
    assert!(
        sniper
            .effects
            .iter()
            .any(|e| e.id == EffectId::TAKE_AIM_BONUS),
        "Sniper must wear TAKE_AIM_BONUS"
    );
    let front = view
        .runes
        .iter()
        .find(|r| r.id.index() == 50)
        .expect("front rune must exist");
    let rear = view
        .runes
        .iter()
        .find(|r| r.id.index() == 51)
        .expect("rear rune must exist");
    assert!(
        front.seen_by.is_some_and(|s| s.radiant),
        "rune directly in front of Take-Aiming Sniper must be visible"
    );
    assert!(
        !rear.seen_by.is_some_and(|s| s.radiant),
        "rune 200u directly behind Take-Aiming Sniper must be hidden outside the 120-degree SightCone"
    );
}

/// `compute_unit_status_bits` checks a hardcoded 7-effect ethereal list that omits `dotaoss_core`
/// `State::ETHEREAL` effects such as Meepo Dig (`EffectId::MEEPO_PETRIFY`), clearing
/// `StatusFlags::ETHEREAL` even when `unit_state::ATTACK_IMMUNE` is set on `m_nUnitState64`.
#[test]
fn meepo_dig_petrify_sets_ethereal_status_flag() {
    let mut demo = SyntheticDemo::new(HERO_MEEPO, HERO_ANTIMAGE);
    // Source 2 state bits for Meepo Dig: ATTACK_IMMUNE | INVULNERABLE | STUNNED | ROOTED.
    demo.rad_hero.state64 = S2_ATTACK_IMMUNE | (1 << 8) | (1 << 5) | (1 << 0);
    let mod_dig = demo.add_modifier_name("modifier_meepo_petrify");
    demo.modifiers
        .push(ModSpec::new(Handle::new(10, 1).raw(), 0, mod_dig));

    let decoded = convert_and_validate(demo.build());
    let meepo = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Meepo must be present");
    assert!(
        meepo
            .effects
            .iter()
            .any(|e| e.id == EffectId::MEEPO_PETRIFY),
        "Meepo must wear MEEPO_PETRIFY"
    );
    assert_ne!(
        meepo.statuses.bits & StatusFlags::INVULNERABLE,
        0,
        "Meepo Dig must project INVULNERABLE"
    );
    assert_ne!(
        meepo.statuses.bits & StatusFlags::ETHEREAL,
        0,
        "Meepo Dig (`State::ETHEREAL` in dotaoss_core) must project StatusFlags::ETHEREAL"
    );
}

/// Centaur Cart (`CENTAUR_CART`) and Riki Tricks of the Trade (`RIKI_TRICKS_OF_THE_TRADE_PHASE`)
/// neither make their bearer ethereal nor force `StatusFlags::DISARMED`, deferring disarm to
/// Source 2's own disarm bit.
#[test]
fn centaur_cart_and_riki_tricks_of_the_trade_preserve_demo_disarm_bit() {
    // 1. Centaur Cart passenger can attack while inside the cart: neither ETHEREAL nor DISARMED.
    let mut cart_demo = SyntheticDemo::new(HERO_LINA, HERO_CENTAUR);
    cart_demo.rad_hero.state64 = S2_ATTACK_IMMUNE | S2_INVULNERABLE | S2_ROOTED;
    let mod_cart = cart_demo.add_modifier_name("modifier_centaur_mounted");
    cart_demo
        .modifiers
        .push(ModSpec::new(Handle::new(10, 1).raw(), 0, mod_cart));

    let cart_decoded = convert_and_validate(cart_demo.build());
    let passenger = cart_decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant passenger must be present");
    assert!(
        passenger
            .effects
            .iter()
            .any(|e| e.id == EffectId::CENTAUR_CART),
        "passenger must wear CENTAUR_CART"
    );
    assert_eq!(
        passenger.statuses.bits & StatusFlags::ETHEREAL,
        0,
        "Centaur Cart passenger must not project StatusFlags::ETHEREAL"
    );
    assert_eq!(
        passenger.statuses.bits & StatusFlags::DISARMED,
        0,
        "Centaur Cart passenger must not be forced DISARMED when Source 2 clears S2_DISARMED"
    );

    // 2. Riki Tricks of the Trade with S2_DISARMED clear: neither ETHEREAL nor DISARMED.
    let mut riki_demo = SyntheticDemo::new(HERO_RIKI, HERO_ANTIMAGE);
    riki_demo.rad_hero.state64 = S2_ATTACK_IMMUNE | S2_INVULNERABLE | S2_OUT_OF_GAME;
    let mod_tricks = riki_demo.add_modifier_name("modifier_riki_tricks_of_the_trade_phase");
    riki_demo
        .modifiers
        .push(ModSpec::new(Handle::new(10, 1).raw(), 0, mod_tricks));

    let riki_decoded = convert_and_validate(riki_demo.build());
    let riki = riki_decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Riki must be present");
    assert!(
        riki.effects
            .iter()
            .any(|e| e.id == EffectId::RIKI_TRICKS_OF_THE_TRADE_PHASE),
        "Riki must wear RIKI_TRICKS_OF_THE_TRADE_PHASE"
    );
    assert_eq!(
        riki.statuses.bits & StatusFlags::ETHEREAL,
        0,
        "Riki Tricks of the Trade must not project StatusFlags::ETHEREAL"
    );
    assert_eq!(
        riki.statuses.bits & StatusFlags::DISARMED,
        0,
        "Riki Tricks of the Trade must not force DISARMED when Source 2 clears S2_DISARMED"
    );

    // 3. Riki Tricks of the Trade with explicit S2_DISARMED set: respects the demo's disarm bit.
    let mut disarmed_demo = SyntheticDemo::new(HERO_RIKI, HERO_ANTIMAGE);
    disarmed_demo.rad_hero.state64 =
        S2_ATTACK_IMMUNE | S2_INVULNERABLE | S2_OUT_OF_GAME | S2_DISARMED;
    let mod_tricks_d = disarmed_demo.add_modifier_name("modifier_riki_tricks_of_the_trade_phase");
    disarmed_demo
        .modifiers
        .push(ModSpec::new(Handle::new(10, 1).raw(), 0, mod_tricks_d));

    let disarmed_decoded = convert_and_validate(disarmed_demo.build());
    let disarmed_riki = disarmed_decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Riki must be present");
    assert_ne!(
        disarmed_riki.statuses.bits & StatusFlags::DISARMED,
        0,
        "Riki Tricks of the Trade must still project DISARMED when Source 2 sets S2_DISARMED"
    );
}

/// `ManaCosts::settle` never checks `def.free_without_mana` when `unit.max_mana <= 0`, leaving
/// Huskar's replicated `TWIN_GATE_WARP` at `Some(75)` instead of `Some(0)`.
#[test]
fn huskar_zero_max_mana_twin_gate_warp_reports_zero_mana_cost() {
    let mut demo = SyntheticDemo::new(HERO_HUSKAR, HERO_ANTIMAGE);
    demo.rad_hero.mana = (0.0, 0.0);
    demo.rad_hero.intelligence = 0.0;
    let name_idx = demo.add_entity_name("twin_gate_portal_warp");
    let mut warp = AbilitySpec::new(40, name_idx, 1);
    warp.mana_cost = 75;
    warp.hidden = true;
    demo.abilities.push(warp);
    demo.rad_hero.abilities.push(Handle::new(40, 1).raw());

    let decoded = convert_and_validate(demo.build());
    let huskar = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Huskar must be present");
    assert_eq!(huskar.max_mana, 0, "Huskar must have 0 max mana");
    let warp_ab = huskar
        .abilities
        .iter()
        .chain(huskar.hidden_abilities())
        .find(|a| a.id == AbilityId::TWIN_GATE_WARP)
        .expect("TWIN_GATE_WARP must be present on Huskar");
    assert_eq!(
        warp_ab.mana_cost(),
        Some(0),
        "free_without_mana TWIN_GATE_WARP must report 0 mana cost on zero-mana Huskar"
    );
}

/// `collect_relocation_causes` matches `EventKind::Teleported { slot, .. }` without checking
/// `landed == true`, so a cancelled TP (`landed: false`) paired with a non-teleport displacement
/// of at least 100 units (e.g. being pushed 200u out of TP channel, well below `jump_threshold = 350`)
/// fabricates a bogus `EventKind::PositionDiscontinuity { cause: Teleport, inflictor: TOWN_PORTAL_SCROLL }`.
#[test]
fn cancelled_tp_does_not_fabricate_teleport_position_discontinuity() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);

    let mod_tp = demo.add_modifier_name("modifier_teleporting");
    let mut tp = ModSpec::new(Handle::new(10, 1).raw(), 0, mod_tp);
    tp.v_end = Some((2000.0, 2000.0, 128.0));
    tp.creation_time = 99.0;
    tp.duration = 3.0;
    demo.modifiers.push(tp);

    let remove_tp = encode_modifier_removed(Handle::new(10, 1).raw(), 0, 1);
    // Hero is displaced 200u while cancelling TP (above the 100u explicit-cause floor, below 350u jump threshold).
    let (cx, cy, vx, vy) = s2_pos(200.0, 0.0);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            10,
            vec![
                (&[0, 0], Val::U32(cx)),
                (&[0, 1], Val::U32(cy)),
                (&[0, 2], Val::F32(vx)),
                (&[0, 3], Val::F32(vy)),
            ],
        )],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&remove_tp))]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let (_, tick_events) = decoded
        .events
        .iter()
        .find(|(_, evs)| {
            evs.iter().any(|e| {
                matches!(
                    *e,
                    EventKind::Teleported {
                        slot,
                        landed: false
                    } if slot == SlotId::of::<0>()
                )
            })
        })
        .expect("cancelled TP must emit Teleported { landed: false }");
    let bogus_tp_jump = tick_events.iter().find(|e| {
        matches!(
            **e,
            EventKind::PositionDiscontinuity {
                entity,
                cause: RelocationCause::Teleport,
                ..
            } if entity.index() == 10
        )
    });
    assert!(
        bogus_tp_jump.is_none(),
        "cancelled TP (landed: false) must not fabricate Teleport PositionDiscontinuity: {bogus_tp_jump:?}"
    );
}

/// `LifecycleAndJumpTracker::step` populates `EventKind::UnitSpawned::{source, inflictor}` solely
/// from `unit.summoned_by` (which is deliberately `None` for illusions), dropping `source` and
/// `inflictor` on own-team illusion `UnitSpawned` events even though `modifiers.illusion_birth`
/// already decoded the illusion's caster and origin inflictor.
#[cfg(feature = "viewer")]
#[test]
fn illusion_unit_spawned_preserves_source_and_origin_inflictor() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let rad_cls = demo.rad_hero.class_id;
    let manta_h = demo.give_rad_item(40, 0, "item_manta");
    let mod_ill = demo.add_modifier_name("modifier_illusion");

    let mut ill = HeroSpec::new(35, rad_cls, TEAM_RADIANT, 0);
    ill.pos = (100.0, 0.0);
    ill.is_phantom = true;

    let mut ill_mod = ModSpec::new(Handle::new(35, 1).raw(), 0, mod_ill);
    ill_mod.caster_handle = Some(Handle::new(10, 1).raw());
    ill_mod.ability_handle = Some(manta_h);
    ill_mod.creation_time = 100.066;
    ill_mod.duration = 20.0;
    let ill_mod_bytes = ill_mod.encode();

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Create(35, rad_cls, ill.fields())],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&ill_mod_bytes))]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let ill_unit = decoded
        .snapshots
        .iter()
        .flat_map(|v| &v.units)
        .find(|u| u.id.index() == 35)
        .expect("Manta illusion must appear in snapshot");
    assert!(
        ill_unit.is_illusion && ill_unit.kind == UnitKind::Hero && ill_unit.team == Team::Radiant,
        "spawned entity must be a Radiant hero illusion"
    );
    let (source, inflictor) = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|e| match e {
            EventKind::UnitSpawned {
                unit,
                source,
                inflictor,
                ..
            } if unit.index() == 35 => Some((source.as_deref().copied(), *inflictor)),
            _ => None,
        })
        .expect("UnitSpawned must be emitted for the newly created illusion");
    assert_eq!(
        source.map(|id| id.index()),
        Some(10),
        "illusion UnitSpawned must identify the spawning owner hero in source"
    );
    assert_eq!(
        inflictor,
        Some(Inflictor::Item(ItemId::MANTA)),
        "illusion UnitSpawned must identify the spawning item/ability in inflictor"
    );
}

#[cfg(feature = "viewer")]
#[test]
fn long_tp_with_landed_false_preserves_town_portal_scroll_inflictor() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);

    let mod_tp = demo.add_modifier_name("modifier_teleporting");
    let mut tp = ModSpec::new(Handle::new(10, 1).raw(), 0, mod_tp);
    // Landing target far (>800u) from the actual landing spot so diff_teleports emits landed=false
    // while the hero still teleports 5000u across the map.
    tp.v_end = Some((2000.0, 2000.0, 128.0));
    tp.creation_time = 99.0;
    tp.duration = 3.0;
    demo.modifiers.push(tp);

    let remove_tp = encode_modifier_removed(Handle::new(10, 1).raw(), 0, 1);
    let (cx, cy, vx, vy) = s2_pos(5000.0, 0.0);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            10,
            vec![
                (&[0, 0], Val::U32(cx)),
                (&[0, 1], Val::U32(cy)),
                (&[0, 2], Val::F32(vx)),
                (&[0, 3], Val::F32(vy)),
            ],
        )],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&remove_tp))]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let (_, tick_events) = decoded
        .events
        .iter()
        .find(|(_, evs)| {
            evs.iter().any(|e| {
                matches!(
                    *e,
                    EventKind::Teleported {
                        slot,
                        landed: false
                    } if slot == SlotId::of::<0>()
                )
            })
        })
        .expect("sanity: >800u off-target landing emits Teleported { landed: false }");
    let jump = tick_events.iter().find_map(|e| match *e {
        EventKind::PositionDiscontinuity {
            entity,
            cause,
            inflictor,
            ..
        } if entity.index() == 10 => Some((cause, inflictor)),
        _ => None,
    });
    assert_eq!(
        jump,
        Some((
            RelocationCause::Teleport,
            Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL)),
        )),
        "long teleport (>jump_threshold) with Teleported {{ landed: false }} must retain TOWN_PORTAL_SCROLL inflictor"
    );
}
