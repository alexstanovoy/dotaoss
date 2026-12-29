//! converter RED tests (DC-368..DC-377): clone charge-restore attribution,
//! single-candidate combat-log death validation, Corrosive Weaponry damage cut,
//! Silver Edge debuff immunity & Super Bloom precedence, Meepo Geomancy Break,
//! fractional pace slow StatusFlags::SLOWED, illusion Enchanter's Bauble amplification,
//! upgraded Roshan's Banner pip health, and Primal Beast Colossal Trample slow resistance.

use crate::support::{
    AbilitySpec, CLS_CREEP_LANE, DOTA_UM_COMBAT_LOG_BULK_DATA, DeltaEnt, ExtraTick, HERO_ALCHEMIST,
    HERO_ANTIMAGE, HERO_ARC_WARDEN, HERO_MEEPO, HERO_PRIMAL_BEAST, HERO_SNIPER, HERO_TREANT,
    HERO_VENOMANCER, HeroSpec, ItemSpec, ModSpec, NpcSpec, S2_DEBUFF_IMMUNE, S2_MAGIC_IMMUNE,
    S2_PASSIVES_DISABLED, ST_ACTIVE_MODIFIERS, SVC_UPDATE_STRING_TABLE, SyntheticDemo, TEAM_DIRE,
    TEAM_RADIANT, Val, convert_and_validate, encode_combat_log_ability, encode_combat_log_bulk,
    encode_combat_log_unit_death, update_string_table,
};
use dotadem::Handle;
use dotaoss_proto::{AbilityId, EntityId, EventKind, Fixed, StatusFlags, UnitKind};

/// DC-368: `bodies::cooling` only checks `held.cooldown_left.count() > 0` and omits
/// `held.charge_restore_left`. When a Tempest Double casts a charge-based ability that still
/// holds remaining charges (`cooldown_left == 0`, `charge_restore_left > 0`), `name_who_cast`
/// leaves `EventKind::AbilityCast::caster` on the primary hero instead of the Double.
#[test]
fn clone_charge_based_ability_cast_attributes_clone_via_charge_restore_left() {
    let mut demo = SyntheticDemo::new(HERO_ARC_WARDEN, HERO_ANTIMAGE);
    let primary_ab_idx = 40;
    let clone_ab_idx = 41;
    let shrapnel_name = demo.add_entity_name("sniper_shrapnel");

    let mut primary_ab = AbilitySpec::new(primary_ab_idx, shrapnel_name, 1);
    primary_ab.charges = 3;
    primary_ab.charge_restore = 0.0;
    demo.abilities.push(primary_ab);
    demo.rad_hero
        .abilities
        .push(Handle::new(primary_ab_idx, 1).raw());

    let mut clone_ab = AbilitySpec::new(clone_ab_idx, shrapnel_name, 1);
    clone_ab.charges = 3;
    clone_ab.charge_restore = 0.0;
    demo.abilities.push(clone_ab);

    let mut double = HeroSpec::new(12, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    double.pos = (400.0, 0.0);
    double.is_clone = true;
    double.abilities.push(Handle::new(clone_ab_idx, 1).raw());
    demo.extra_heroes.push(double);

    // Mark entity 12 with the Tempest Double modifier so converter classifies it as a
    // non-illusion clone (matching live Source 2 and `dotaoss_core::admission::readiness::clone_body`).
    let td_mod = demo.add_modifier_name("modifier_arc_warden_tempest_double");
    demo.modifiers
        .push(ModSpec::new(Handle::new(12, 1).raw(), 0, td_mod));

    demo.combat_log_names = vec!["", "npc_dota_hero_arc_warden", "sniper_shrapnel"];
    let cast_entry = encode_combat_log_ability(1, 2, TEAM_RADIANT as u32, 1, 100.07);
    let bulk = encode_combat_log_bulk(&[cast_entry]);

    // Tick 3002: Tempest Double spends 1 of 3 charges (cooldown remains 0, charge restore starts).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            clone_ab_idx,
            vec![(&[15], Val::I32(2)), (&[16], Val::F32(35.0))],
        )],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let decoded = convert_and_validate(demo.build());
    let primary_id = EntityId::new(10, 1);
    let double_id = EntityId::new(12, 1);

    let snap = decoded
        .snapshots
        .iter()
        .find(|s| {
            s.units.iter().any(|u| {
                u.id == double_id
                    && u.abilities
                        .iter()
                        .any(|a| a.id == AbilityId::SHRAPNEL && a.charge_restore_left().count() > 0)
            })
        })
        .expect("sanity: Tempest Double must show Shrapnel charge_restore_left > 0");
    let primary_shrapnel = snap
        .units
        .iter()
        .find(|u| u.id == primary_id)
        .and_then(|u| u.abilities.iter().find(|a| a.id == AbilityId::SHRAPNEL))
        .expect("sanity: primary hero holds Shrapnel");
    assert_eq!(
        primary_shrapnel.cooldown_left().count(),
        0,
        "sanity: primary Shrapnel cooldown_left must be 0"
    );
    assert_eq!(
        primary_shrapnel.charge_restore_left().count(),
        0,
        "sanity: primary Shrapnel charge_restore_left must be 0"
    );
    let double_shrapnel = snap
        .units
        .iter()
        .find(|u| u.id == double_id)
        .and_then(|u| u.abilities.iter().find(|a| a.id == AbilityId::SHRAPNEL))
        .expect("sanity: Tempest Double holds Shrapnel");
    assert_eq!(
        double_shrapnel.cooldown_left().count(),
        0,
        "sanity: charge-based cast with remaining charges keeps cooldown_left == 0"
    );

    let casters: Vec<EntityId> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|e| match *e {
            EventKind::AbilityCast {
                caster,
                ability: AbilityId::SHRAPNEL,
                ..
            } => Some(caster),
            _ => None,
        })
        .collect();
    assert_eq!(
        casters,
        vec![double_id],
        "charge-based ability cast with charge_restore_left > 0 must attribute Tempest Double, not primary hero"
    );
}

/// DC-369: `CombatUnits::resolve` takes the `[only]` single-candidate shortcut before
/// checking `fell_candidates` (`seen.tick < self.latest || at.health <= blow + HEALTH_SLACK`).
/// When one Radiant melee creep stands alive at full 550 HP and an unobserved second creep of
/// the same name dies, the converter emits a false `EventKind::Died` for the living 550-HP
/// creep and poisons `self.fallen` so its real subsequent death is dropped.
#[test]
fn combat_units_single_candidate_death_does_not_kill_living_full_hp_creep() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_SNIPER);
    let creep_idx = 30;
    let creep_name_idx = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    let mut creep = NpcSpec::new(creep_idx, CLS_CREEP_LANE, TEAM_RADIANT, (200.0, 0.0));
    creep.unit_name_idx = Some(creep_name_idx);
    creep.hp = 550;
    creep.max_hp = 550;
    demo.npcs.push(creep);

    demo.combat_log_names = vec!["", "npc_dota_hero_sniper", "npc_dota_creep_goodguys_melee"];
    let other_creep_death =
        encode_combat_log_unit_death(1, 2, TEAM_DIRE as u32, TEAM_RADIANT as u32, 100.07);
    let real_creep_death =
        encode_combat_log_unit_death(1, 2, TEAM_DIRE as u32, TEAM_RADIANT as u32, 100.13);

    // Tick 3002: creep 30 is untouched at full 550 HP while an unobserved namesake dies.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[other_creep_death]),
        )],
    });
    // Tick 3004: creep 30 actually dies and is removed.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Delete(creep_idx)],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[real_creep_death]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let creep_id = EntityId::new(creep_idx, 1);

    let alive_at_tick2 = decoded
        .snapshots
        .get(1)
        .and_then(|s| s.units.iter().find(|u| u.id == creep_id))
        .expect("sanity: creep 30 must still be alive in tick 1 snapshot");
    assert_eq!(
        alive_at_tick2.hp, 550,
        "sanity: creep 30 must still stand at full 550 HP when the unobserved namesake dies"
    );
    let tick_alive = decoded.snapshots[1].tick.index();
    let tick_dead = decoded.snapshots[2].tick.index();
    assert!(
        decoded.snapshots[2].units.iter().all(|u| u.id != creep_id),
        "sanity: creep 30 must be absent from tick 2 snapshot after deletion"
    );

    let died_ticks: Vec<u32> = decoded
        .events
        .iter()
        .flat_map(|(tick, evs)| {
            evs.iter().filter_map(move |e| match *e {
                EventKind::Died { unit, .. } if unit == creep_id => Some(*tick),
                _ => None,
            })
        })
        .collect();
    assert!(
        !died_ticks.contains(&tick_alive),
        "living 550-HP creep must not emit EventKind::Died at tick {tick_alive}; got {died_ticks:?}"
    );
    assert!(
        died_ticks.contains(&tick_dead),
        "creep's real death at tick {tick_dead} must not be dropped by poisoned fallen set; got {died_ticks:?}"
    );
}

/// DC-370: `modifier_alchemist_corrosive_weaponry_debuff` in `scripted_modifiers.rs` applies
/// only `slow_per_stack` to `delta.move_speed_bp` and completely omits `attack_dmg_per_stack`
/// from `delta.damage_bp`, leaving affected creeps at full unmodified attack damage.
#[test]
fn alchemist_corrosive_weaponry_reduces_creep_attack_damage() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_ALCHEMIST);
    let cw_ab = demo.give_dire_ability(40, "alchemist_corrosive_weaponry", 4);
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();

    let creep_name = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    let mut control = NpcSpec::new(30, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0));
    control.unit_name_idx = Some(creep_name);
    control.damage = Some((19, 23));
    let mut debuffed = NpcSpec::new(31, CLS_CREEP_LANE, TEAM_RADIANT, (200.0, 0.0));
    debuffed.unit_name_idx = Some(creep_name);
    debuffed.damage = Some((19, 23));
    demo.npcs.push(control);
    demo.npcs.push(debuffed);

    let cw_mod = demo.add_modifier_name("modifier_alchemist_corrosive_weaponry_debuff");
    let mut debuff = ModSpec::new(Handle::new(31, 1).raw(), 0, cw_mod);
    debuff.ability_level = 4;
    debuff.stack_count = 10;
    debuff.caster_handle = Some(dire_h);
    debuff.ability_handle = Some(cw_ab);
    demo.modifiers.push(debuff);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let ctrl = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(30, 1))
        .expect("control creep present");
    let hit = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(31, 1))
        .expect("debuffed creep present");

    assert!(
        ctrl.attack_damage > 0,
        "sanity: control melee creep must have positive base attack damage"
    );
    assert!(
        hit.move_speed < ctrl.move_speed,
        "sanity: Corrosive Weaponry debuff must slow debuffed creep ({} vs {})",
        hit.move_speed,
        ctrl.move_speed
    );
    // Level 4 Corrosive Weaponry has 4% attack_dmg_per_stack -> 10 stacks = -40% base damage.
    assert!(
        hit.attack_damage < ctrl.attack_damage,
        "10-stack level-4 Corrosive Weaponry (-40% attack damage) must reduce creep attack_damage below {} (got {})",
        ctrl.attack_damage,
        hit.attack_damage
    );
}

/// DC-371: `modifier_silver_edge_debuff` in `scripted_modifiers.rs` sets `self.most_pace = Some(200)`
/// unconditionally without checking `!context.debuff_immune`, even though Silver Edge Break is
/// suppressed by Debuff Immunity in `dotaoss_world`.
#[test]
fn silver_edge_move_speed_cap_suppressed_by_debuff_immunity() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_SNIPER);
    demo.rad_hero.move_speed = 315;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let se_item = demo.give_dire_item(40, 0, "item_silver_edge");

    let se_mod = demo.add_modifier_name("modifier_silver_edge_debuff");
    let bkb_mod = demo.add_modifier_name("modifier_black_king_bar_immune");

    let mut se = ModSpec::new(rad_h, 0, se_mod);
    se.caster_handle = Some(dire_h);
    se.ability_handle = Some(se_item);
    let se_blob = se.encode();
    demo.modifiers.push(se);

    let mut bkb = ModSpec::new(rad_h, 1, bkb_mod);
    bkb.caster_handle = Some(rad_h);
    let bkb_blob = bkb.encode();

    // Tick 3002: Anti-Mage activates BKB while Silver Edge debuff remains on him.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            vec![(&[4], Val::U64(S2_DEBUFF_IMMUNE | S2_MAGIC_IMMUNE))],
        )],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(
                ST_ACTIVE_MODIFIERS,
                &[(0, "0", Some(&se_blob)), (1, "1", Some(&bkb_blob))],
            ),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let rad_id = EntityId::new(10, 1);

    let before = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id == rad_id)
        .expect("rad hero tick 0");
    assert_eq!(
        before.move_speed,
        Fixed::from_int(200),
        "sanity: without Debuff Immunity, Silver Edge must cap Anti-Mage at 200 MS"
    );

    let after = decoded.snapshots[1]
        .units
        .iter()
        .find(|u| u.id == rad_id)
        .expect("rad hero tick 1");
    assert_ne!(
        after.statuses.bits & StatusFlags::DEBUFF_IMMUNE,
        0,
        "sanity: Anti-Mage must have DEBUFF_IMMUNE on tick 1"
    );
    assert_eq!(
        after.move_speed,
        Fixed::from_int(315),
        "Debuff Immunity must suppress Silver Edge's 200 MS cap and restore Anti-Mage's 315 MS"
    );
}

/// DC-372: `Pace::speed` returns `self.settled` before clamping against `self.most`.
/// In `dotaoss_world/src/game/systems/stats/speed.rs`, Treant's `SUPER_BLOOM` (`345` MS) runs
/// before `SilverEdgeBreak`'s `200` MS cap, so a Super Bloom Treant hit by Silver Edge must move
/// at `200` MS rather than `345` MS.
#[test]
fn silver_edge_cap_applies_after_treant_super_bloom_settled_speed() {
    let mut demo = SyntheticDemo::new(HERO_TREANT, HERO_SNIPER);
    demo.rad_hero.move_speed = 285;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let og_ab = demo.give_rad_ability(40, "treant_overgrowth", 3);
    let se_item = demo.give_dire_item(41, 0, "item_silver_edge");

    let bloom_mod = demo.add_modifier_name("modifier_treant_super_bloom");
    let se_mod = demo.add_modifier_name("modifier_silver_edge_debuff");

    let mut bloom = ModSpec::new(rad_h, 0, bloom_mod);
    bloom.caster_handle = Some(rad_h);
    bloom.ability_handle = Some(og_ab);
    bloom.has_scepter = true;
    let bloom_blob = bloom.encode();
    demo.modifiers.push(bloom);

    let mut se = ModSpec::new(rad_h, 1, se_mod);
    se.caster_handle = Some(dire_h);
    se.ability_handle = Some(se_item);
    let se_blob = se.encode();

    // Tick 3002: Dire applies Silver Edge debuff while Super Bloom remains active.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(
                ST_ACTIVE_MODIFIERS,
                &[(0, "0", Some(&bloom_blob)), (1, "1", Some(&se_blob))],
            ),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let rad_id = EntityId::new(10, 1);

    let bloom_only = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id == rad_id)
        .expect("Treant tick 0");
    assert_eq!(
        bloom_only.move_speed,
        Fixed::from_int(345),
        "sanity: Super Bloom alone must settle Treant's move speed to 345 MS"
    );

    let capped = decoded.snapshots[1]
        .units
        .iter()
        .find(|u| u.id == rad_id)
        .expect("Treant tick 1");
    assert_eq!(
        capped.move_speed,
        Fixed::from_int(200),
        "Silver Edge 200 MS cap (self.most) must apply after Super Bloom (self.settled)"
    );
}

/// DC-373: `modifier_meepo_geomancy` in `scripted_modifiers.rs` applies `told_pace` without
/// checking `!context.broken`, keeping Geomancy's passive move speed active while Meepo is Broken
/// (in `dotaoss_world/src/game/systems/stats/speed.rs:50`, Geomancy is gated on `!wearer.broken`).
#[test]
fn meepo_geomancy_move_speed_suppressed_under_break() {
    let mut demo = SyntheticDemo::new(HERO_MEEPO, HERO_SNIPER);
    demo.rad_hero.move_speed = 330;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let geo_ab = demo.give_rad_ability(40, "meepo_geomancy", 1);

    let geo_mod = demo.add_modifier_name("modifier_meepo_geomancy");
    let mut geo = ModSpec::new(rad_h, 0, geo_mod);
    geo.caster_handle = Some(rad_h);
    geo.ability_handle = Some(geo_ab);
    geo.channel_time = Some(20.0); // +20% MS -> 396 MS
    demo.modifiers.push(geo);

    // Tick 3002: Break Meepo via S2_PASSIVES_DISABLED.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            vec![(&[4], Val::U64(S2_PASSIVES_DISABLED))],
        )],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let rad_id = EntityId::new(10, 1);

    let normal = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id == rad_id)
        .expect("Meepo tick 0");
    assert_eq!(
        normal.move_speed,
        Fixed::from_int(396),
        "sanity: unbroken Meepo with +20% Geomancy must move at 396 MS"
    );

    let broken = decoded.snapshots[1]
        .units
        .iter()
        .find(|u| u.id == rad_id)
        .expect("Meepo tick 1");
    assert_ne!(
        broken.statuses.bits & StatusFlags::BROKEN,
        0,
        "sanity: Meepo must be Broken on tick 1"
    );
    assert_eq!(
        broken.move_speed,
        Fixed::from_int(330),
        "Break must suppress Meepo Geomancy passive move speed and return base 330 MS"
    );
}

/// DC-374: `DerivedStats::slowed` checks only `active.pace_slow.0 < 0 || mod_flags.has_slow`
/// and ignores `active.pace_slow_fraction < Fixed::ZERO`. Tabled fading slows that report via
/// `EffectStat::pace` without `"slow"` in their modifier name (e.g. Venomancer's
/// `modifier_venomancer_venomous_gale`) slow the unit's move speed while leaving
/// `StatusFlags::SLOWED` unset.
#[test]
fn fractional_pace_slow_venomous_gale_sets_slowed_status_flag() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_VENOMANCER);
    demo.rad_hero.move_speed = 310;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let gale_ab = demo.give_dire_ability(40, "venomancer_venomous_gale", 4);

    let gale_mod = demo.add_modifier_name("modifier_venomancer_venomous_gale");
    let mut gale = ModSpec::new(rad_h, 0, gale_mod);
    gale.ability_level = 4;
    gale.creation_time = 99.0;
    gale.duration = 15.0;
    gale.caster_handle = Some(dire_h);
    gale.ability_handle = Some(gale_ab);
    demo.modifiers.push(gale);

    let decoded = convert_and_validate(demo.build());
    let rad = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id == EntityId::new(10, 1))
        .expect("Anti-Mage tick 0");

    assert!(
        rad.move_speed < Fixed::from_int(310),
        "sanity: Venomous Gale must actively slow Anti-Mage below 310 MS (got {})",
        rad.move_speed
    );
    assert_ne!(
        rad.statuses.bits & StatusFlags::SLOWED,
        0,
        "Venomous Gale fractional pace slow must set StatusFlags::SLOWED"
    );
}

/// DC-375: `derived_stats::carried_stats` gates Enchanter's Bauble amplification on
/// `!is_illusion`, dropping the amplified neutral enchantment bonus on illusions even though
/// `dotaoss_world/src/game/systems/gear.rs:491` applies `ENCHANTERS_BAUBLE` amplification
/// to illusions as well as real heroes.
#[test]
fn enchanters_bauble_amplifies_neutral_enchantment_on_illusions() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_SNIPER);
    demo.rad_hero.move_speed = 315;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();

    let bauble_name = demo.add_entity_name("item_enchanters_bauble");
    let fleet_name = demo.add_entity_name("item_enhancement_fleetfooted");

    // Real hero carries Enchanter's Bauble (slot 16) + Fleetfooted level 1 (slot 17).
    demo.items.push(ItemSpec::new(40, bauble_name, 0));
    demo.items.push(ItemSpec::new(41, fleet_name, 0));
    demo.rad_hero.items.push((16, Handle::new(40, 1).raw()));
    demo.rad_hero.items.push((17, Handle::new(41, 1).raw()));

    // Illusion carries the identical neutral equipment pair.
    demo.items.push(ItemSpec::new(42, bauble_name, 0));
    demo.items.push(ItemSpec::new(43, fleet_name, 0));
    let mut illusion = HeroSpec::new(12, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    illusion.pos = (250.0, 0.0);
    illusion.move_speed = 315;
    illusion.is_phantom = true;
    illusion.replicating_hero = Some(rad_h);
    illusion.items.push((16, Handle::new(42, 1).raw()));
    illusion.items.push((17, Handle::new(43, 1).raw()));
    demo.extra_heroes.push(illusion);

    let ill_h = Handle::new(12, 1).raw();
    let bauble_mod = demo.add_modifier_name("modifier_item_enchanters_bauble");
    let ill_mod = demo.add_modifier_name("modifier_illusion");

    // Rank 2 Bauble (stack_count = 1 => 145% multiplier => Fleetfooted 115 * 1.45 = 166.75 MS).
    let mut hero_bauble = ModSpec::new(rad_h, 0, bauble_mod);
    hero_bauble.caster_handle = Some(rad_h);
    hero_bauble.stack_count = 1;
    demo.modifiers.push(hero_bauble);

    let mut ill_bauble = ModSpec::new(ill_h, 1, bauble_mod);
    ill_bauble.caster_handle = Some(ill_h);
    ill_bauble.stack_count = 1;
    demo.modifiers.push(ill_bauble);

    let ill_tag = ModSpec::new(ill_h, 2, ill_mod);
    demo.modifiers.push(ill_tag);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let hero = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(10, 1))
        .expect("real Anti-Mage present");
    let ill = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(12, 1))
        .expect("Anti-Mage illusion present");

    // Control: real hero gets base 315 + amplified Fleetfooted 166.75 = 481.75 MS.
    let expected = Fixed::from_ratio(1927, 4);
    assert_eq!(
        hero.move_speed, expected,
        "sanity: real hero with rank-2 Enchanter's Bauble + Fleetfooted L1 must move at 481.75 MS"
    );
    assert!(
        ill.move_speed > Fixed::from_int(315),
        "sanity: illusion must still receive unamplified Fleetfooted speed above 315 MS (got {})",
        ill.move_speed
    );
    assert_eq!(
        ill.move_speed, expected,
        "illusion carrying Enchanter's Bauble + Fleetfooted L1 must inherit amplified 481.75 MS, not unamplified {}",
        ill.move_speed
    );
}

/// DC-376: `unit_bodies::catalogue` inserts only `BANNERS[0]` (`max_hp = 24`, 6 pips) for
/// `"npc_dota_unit_roshans_banner"`, discarding `BANNERS[1]` (`32`, 8 pips) and `BANNERS[2]`
/// (`40`, 10 pips). Upgraded Level-2 Roshan's Banners with percentage-scaled HP (`m_iMaxHealth = 100`)
/// are clamped down to `24` instead of `32`.
#[test]
fn upgraded_roshans_banner_uses_level_scaled_pip_health() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_SNIPER);
    let banner_cls = demo.register_npc_class("CDOTA_Unit_Roshans_Banner");
    let banner_name = demo.add_unit_name("npc_dota_unit_roshans_banner");
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();

    let mut banner_l1 = NpcSpec::new(30, banner_cls, TEAM_RADIANT, (100.0, 0.0));
    banner_l1.unit_name_idx = Some(banner_name);
    banner_l1.owner_handle = rad_h;
    banner_l1.hp = 100;
    banner_l1.max_hp = 100;
    banner_l1.level = Some(1);

    let mut banner_l2 = NpcSpec::new(31, banner_cls, TEAM_RADIANT, (250.0, 0.0));
    banner_l2.unit_name_idx = Some(banner_name);
    banner_l2.owner_handle = rad_h;
    banner_l2.hp = 100;
    banner_l2.max_hp = 100;
    banner_l2.level = Some(2);

    demo.npcs.push(banner_l1);
    demo.npcs.push(banner_l2);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];

    let u1 = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(30, 1))
        .expect("Level-1 Banner present");
    assert_eq!(u1.kind, UnitKind::Banner, "sanity: Banner unit kind");
    assert_eq!(
        u1.max_hp, 24,
        "sanity: Level-1 Banner has 6 pips = 24 quarters"
    );
    assert_eq!(
        u1.hit_health,
        Some(Fixed::from_int(24)),
        "sanity: Level-1 Banner hit_health is 24"
    );

    let u2 = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(31, 1))
        .expect("Level-2 Banner present");
    assert_eq!(u2.kind, UnitKind::Banner, "sanity: Level-2 Banner kind");
    assert_eq!(
        u2.max_hp, 32,
        "Level-2 Roshan's Banner (8 pips = 32 quarters) must not be clamped to Level-1's 24"
    );
    assert_eq!(
        u2.hit_health,
        Some(Fixed::from_int(32)),
        "Level-2 Roshan's Banner hit_health must be 32 quarters"
    );
}

/// Live Dota (`dotaoss_scenarios/tests/heroes/primal_beast/stats_colossal.rs`) and
/// `NPC_DOTA_HERO_PRIMAL_BEAST.talents` confirm that
/// `special_bonus_unique_primal_beast_trample_unslowable` is a retired talent absent from Primal
/// Beast's talent tree; Trample is not unslowable, and the real L25R talent
/// `special_bonus_unique_primal_beast_colossal_trample` doubles Colossal slow resistance during
/// Trample instead.
#[test]
fn primal_beast_trample_retired_unslowable_talent_inactive_while_colossal_trample_doubles_slow_resist()
 {
    let run = |talent_key: &'static str, with_colossal: bool| -> (Fixed, Fixed) {
        let mut demo = SyntheticDemo::new(HERO_PRIMAL_BEAST, HERO_SNIPER);
        demo.rad_hero.move_speed = 305;
        demo.rad_hero.hp = 4000;
        demo.rad_hero.max_hp = 4000;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();

        let trample_ab = demo.give_rad_ability(40, "primal_beast_trample", 4);
        if with_colossal {
            demo.give_rad_hidden_ability(43, "primal_beast_colossal", 1);
        }
        demo.give_rad_hidden_ability(41, talent_key, 1);
        let shrapnel_ab = demo.give_dire_ability(42, "sniper_shrapnel", 4);

        let shrapnel_mod = demo.add_modifier_name("modifier_sniper_shrapnel_slow");
        let trample_mod = demo.add_modifier_name("modifier_primal_beast_trample");

        let mut slow = ModSpec::new(rad_h, 0, shrapnel_mod);
        slow.ability_level = 4;
        slow.caster_handle = Some(dire_h);
        slow.ability_handle = Some(shrapnel_ab);
        let slow_blob = slow.encode();
        demo.modifiers.push(slow);

        let mut trample = ModSpec::new(rad_h, 1, trample_mod);
        trample.ability_level = 4;
        trample.caster_handle = Some(rad_h);
        trample.ability_handle = Some(trample_ab);
        let trample_blob = trample.encode();

        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: Vec::new(),
            msgs: vec![(
                SVC_UPDATE_STRING_TABLE,
                update_string_table(
                    ST_ACTIVE_MODIFIERS,
                    &[(0, "0", Some(&slow_blob)), (1, "1", Some(&trample_blob))],
                ),
            )],
        });

        let decoded = convert_and_validate(demo.build());
        let rad_id = EntityId::new(10, 1);
        let before = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.id == rad_id)
            .expect("Primal Beast tick 0")
            .move_speed;
        let after = decoded.snapshots[1]
            .units
            .iter()
            .find(|u| u.id == rad_id)
            .expect("Primal Beast tick 1")
            .move_speed;
        (before, after)
    };

    // Retired talent key is absent from Primal Beast's talent tree and does not grant slow immunity.
    let (retired_before, retired_after) = run(
        "special_bonus_unique_primal_beast_trample_unslowable",
        false,
    );
    assert!(
        retired_before < Fixed::from_int(305),
        "sanity: Shrapnel slows Primal Beast below 305 MS (got {retired_before})"
    );
    assert_eq!(
        retired_after, retired_before,
        "retired trample_unslowable talent is not in Primal Beast's talent tree and leaves Trample slowed"
    );

    // Real L25R Colossal Trample doubles Colossal's slow resistance during Trample.
    let (colossal_before, colossal_after) =
        run("special_bonus_unique_primal_beast_colossal_trample", true);
    assert!(
        colossal_after > colossal_before && colossal_after < Fixed::from_int(305),
        "real L25R colossal_trample talent must double Colossal slow resistance during Trample (before={colossal_before}, after={colossal_after})"
    );
}
