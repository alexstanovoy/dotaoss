//! Converter : stacking barrier effect stacks, DoT and slow status flags,
//! debuff-immunity status suppression, Ability Draft Rubick mana discount, hidden ability range
//! and targeting projection, allied-hero Infest control_host, non-hero heals, Razor Unstable
//! Current ability gating, and Mars Shard / Luna Scepter ground zones (`DC-278`..`DC-287`).

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, Aim, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, StatusFlags, Team,
    UnitKind,
};

#[allow(clippy::too_many_arguments)]
fn encode_combat_log_heal(
    attacker_name_idx: u32,
    target_name_idx: u32,
    inflictor_name_idx: Option<u32>,
    value: u32,
    is_attacker_hero: bool,
    is_target_hero: bool,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    let mut fields = vec![
        pb_varint(1, 1), // DOTA_COMBATLOG_HEAL
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(8, u64::from(is_attacker_hero)),
        pb_varint(10, u64::from(is_target_hero)),
        pb_varint(13, u64::from(value)),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
    ];
    if let Some(infl) = inflictor_name_idx {
        fields.push(pb_varint(6, u64::from(infl)));
    }
    pb_msg(&fields)
}

#[test]
#[ignore = "pv3 RED: effect_terms::count_what_barriers_have_left calls barriers.iter().find(...) from index 0 for every EffectView, overwriting distinct remaining amounts on stacking Crystal Maiden Glacial Guard barriers with the first barrier's remaining value"]
fn crystal_maiden_independent_barriers_preserve_distinct_effect_stacks() {
    let mut demo = SyntheticDemo::new(HERO_CRYSTAL_MAIDEN, HERO_AXE);
    let cm_h = Handle::new(10, 1).raw();
    let nova_h = demo.give_rad_ability(30, "crystal_maiden_crystal_nova", 4);
    let barrier_mod = demo.add_modifier_name("modifier_crystal_maiden_crystal_nova_barrier");

    let mut first = ModSpec::new(cm_h, 0, barrier_mod);
    first.serial_num = 1;
    first.caster_handle = Some(cm_h);
    first.ability_handle = Some(nova_h);
    first.ability_level = 4;
    first.damage = Some(150);
    first.armor = Some(120);
    demo.modifiers.push(first);

    let mut second = ModSpec::new(cm_h, 1, barrier_mod);
    second.serial_num = 2;
    second.caster_handle = Some(cm_h);
    second.ability_handle = Some(nova_h);
    second.ability_level = 4;
    second.damage = Some(150);
    second.armor = Some(75);
    demo.modifiers.push(second);

    let decoded = convert_and_validate(demo.build());
    let cm = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: Crystal Maiden present");

    let mut barrier_rem: Vec<u32> = cm
        .barriers
        .iter()
        .filter(|b| b.effect == Some(EffectId::CRYSTAL_NOVA_BARRIER))
        .map(|b| b.remaining)
        .collect();
    barrier_rem.sort_unstable();
    assert_eq!(
        barrier_rem,
        vec![75, 120],
        "sanity: both independent Glacial Guard BarrierViews must project distinct remaining shields"
    );

    let mut effect_stacks: Vec<Option<u32>> = cm
        .effects
        .iter()
        .filter(|e| e.id == EffectId::CRYSTAL_NOVA_BARRIER)
        .map(|e| e.stacks)
        .collect();
    assert_eq!(
        effect_stacks.len(),
        2,
        "sanity: both independent CRYSTAL_NOVA_BARRIER EffectViews must be present"
    );
    effect_stacks.sort_unstable();
    assert_eq!(
        effect_stacks,
        vec![Some(75), Some(120)],
        "each independent CRYSTAL_NOVA_BARRIER EffectView::stacks must reflect its own barrier remaining shield"
    );
}

#[test]
#[ignore = "pv3 RED: catalogue::wears_health_down omits EffectId::POISON_ATTACK (Orb of Venom) and enemy EffectId::SHADOW_WORD (Warlock Shadow Word), leaving StatusFlags::DOT unset on victims"]
fn orb_of_venom_and_enemy_shadow_word_set_dot_status_flag() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_WARLOCK);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let oov_h = demo.give_rad_item(30, 0, "item_orb_of_venom");
    let sw_h = demo.give_dire_ability(31, "warlock_shadow_word", 4);

    let oov_mod = demo.add_modifier_name("modifier_item_orb_of_venom_slow");
    let sw_mod = demo.add_modifier_name("modifier_warlock_shadow_word");

    let mut poison = ModSpec::new(dire_h, 0, oov_mod);
    poison.caster_handle = Some(rad_h);
    poison.ability_handle = Some(oov_h);
    poison.duration = 3.0;
    demo.modifiers.push(poison);

    let mut word = ModSpec::new(rad_h, 0, sw_mod);
    word.caster_handle = Some(dire_h);
    word.ability_handle = Some(sw_h);
    word.ability_level = 4;
    word.duration = 12.0;
    demo.modifiers.push(word);

    let decoded = convert_and_validate(demo.build());
    let rad = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: Radiant hero present");
    let dire = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero)
        .expect("sanity: Dire hero present");

    assert!(
        dire.effects.iter().any(|e| e.id == EffectId::POISON_ATTACK),
        "sanity: Orb of Venom must project EffectId::POISON_ATTACK"
    );
    assert!(
        rad.effects.iter().any(|e| e.id == EffectId::SHADOW_WORD),
        "sanity: enemy Shadow Word must project EffectId::SHADOW_WORD"
    );

    assert!(
        dire.statuses.bits & StatusFlags::DOT != 0,
        "Orb of Venom poison must set StatusFlags::DOT on the poisoned hero"
    );
    assert!(
        rad.statuses.bits & StatusFlags::DOT != 0,
        "enemy Warlock Shadow Word must set StatusFlags::DOT on the cursed hero"
    );
}

#[test]
#[ignore = "pv3 RED: convert.rs::compute_unit_status_bits computes StatusFlags::DOT and StatusFlags::SLOWED without suppressing non-piercing enemy debuffs while DEBUFF_IMMUNE is set"]
fn debuff_immune_hero_suppresses_non_piercing_dot_and_slowed_status_flags() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_QUEEN_OF_PAIN);
    demo.rad_hero.state64 = S2_DEBUFF_IMMUNE | S2_MAGIC_IMMUNE;
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let ss_h = demo.give_dire_ability(30, "queenofpain_shadow_strike", 4);
    let ss_mod = demo.add_modifier_name("modifier_queenofpain_shadow_strike");

    let mut debuff = ModSpec::new(rad_h, 0, ss_mod);
    debuff.caster_handle = Some(dire_h);
    debuff.ability_handle = Some(ss_h);
    debuff.ability_level = 4;
    debuff.duration = 15.0;
    demo.modifiers.push(debuff);

    let decoded = convert_and_validate(demo.build());
    let lina = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: Radiant hero present");

    assert!(
        lina.statuses.bits & StatusFlags::DEBUFF_IMMUNE != 0,
        "sanity: Radiant hero must have StatusFlags::DEBUFF_IMMUNE"
    );
    assert!(
        lina.effects
            .iter()
            .any(|e| e.id == EffectId::QOP_SHADOW_STRIKE),
        "sanity: Shadow Strike EffectView must still be projected on the debuff-immune hero"
    );
    assert_eq!(
        lina.move_speed,
        Fixed::from_int(310),
        "sanity: derived_stats already suppresses non-piercing Shadow Strike movement slow under debuff immunity"
    );

    assert!(
        lina.statuses.bits & StatusFlags::DOT == 0,
        "non-piercing Shadow Strike must not set StatusFlags::DOT while DEBUFF_IMMUNE"
    );
    assert!(
        lina.statuses.bits & StatusFlags::SLOWED == 0,
        "non-piercing Shadow Strike must not set StatusFlags::SLOWED while DEBUFF_IMMUNE"
    );
}

#[test]
#[ignore = "pv3 RED: modifiers::is_slow_modifier_name matches .contains(\"slow\") without excluding non-movement-slow modifiers modifier_item_orb_of_venom_slow and modifier_death_prophet_spirit_siphon_slow, falsely setting StatusFlags::SLOWED"]
fn non_movement_slow_modifiers_do_not_set_slowed_status_flag() {
    let mut demo = SyntheticDemo::new(HERO_DEATH_PROPHET, HERO_AXE);
    demo.rad_hero.move_speed = 310;
    demo.dire_hero.move_speed = 315;
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let siphon_h = demo.give_rad_ability(30, "death_prophet_spirit_siphon", 4);
    let oov_h = demo.give_dire_item(31, 0, "item_orb_of_venom");

    let oov_mod = demo.add_modifier_name("modifier_item_orb_of_venom_slow");
    let siphon_mod = demo.add_modifier_name("modifier_death_prophet_spirit_siphon_slow");

    let mut poison = ModSpec::new(rad_h, 0, oov_mod);
    poison.caster_handle = Some(dire_h);
    poison.ability_handle = Some(oov_h);
    poison.duration = 3.0;
    demo.modifiers.push(poison);

    let mut siphon = ModSpec::new(dire_h, 0, siphon_mod);
    siphon.caster_handle = Some(rad_h);
    siphon.ability_handle = Some(siphon_h);
    siphon.ability_level = 4;
    siphon.duration = 6.0;
    demo.modifiers.push(siphon);

    let decoded = convert_and_validate(demo.build());
    let dp = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: Death Prophet present");
    let axe = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero)
        .expect("sanity: Axe present");

    assert!(
        dp.effects.iter().any(|e| e.id == EffectId::POISON_ATTACK),
        "sanity: Orb of Venom must project on Death Prophet"
    );
    assert_eq!(
        dp.move_speed,
        Fixed::from_int(310),
        "sanity: Orb of Venom applies no movement slow in 7.42a"
    );
    assert_eq!(
        axe.move_speed,
        Fixed::from_int(315),
        "sanity: Spirit Siphon applies no movement slow in 7.42a"
    );

    assert!(
        dp.statuses.bits & StatusFlags::SLOWED == 0,
        "Orb of Venom (pure DoT) must not set StatusFlags::SLOWED"
    );
    assert!(
        axe.statuses.bits & StatusFlags::SLOWED == 0,
        "Spirit Siphon attack-speed-only slow must not set StatusFlags::SLOWED"
    );
}

#[test]
#[ignore = "pv3 RED: convert/mana_costs.rs treats any non-Rubick ability on Rubick as stolen without checking m_bIsStolen or SPELL_STEAL, falsely applying the -40% stolen-spell mana talent to drafted Ability Draft spells"]
fn rubick_ability_draft_non_stolen_spell_omits_stolen_mana_reduction() {
    let mut demo = SyntheticDemo::new(HERO_RUBICK, HERO_AXE);
    demo.game_mode = 18; // DOTA_GAMEMODE_ABILITY_DRAFT
    demo.rad_hero.level = 25;

    let ds_name = demo.add_entity_name("lina_dragon_slave");
    let mut ds = AbilitySpec::new(30, ds_name, 4);
    ds.mana_cost = 120;
    ds.stolen = false;
    demo.abilities.push(ds);
    demo.rad_hero.abilities.push(Handle::new(30, 1).raw());

    // Rubick's -40% stolen-spell mana cost talent (`special_bonus_unique_rubick_6`).
    demo.give_rad_ability(31, "special_bonus_unique_rubick_6", 1);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let rubick = snap
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: Rubick present");
    let tal = snap
        .talents
        .iter()
        .find(|t| t.slot == rubick.owner.expect("sanity: owner"))
        .expect("sanity: Rubick TalentView present");
    let rubick_keys = dotaoss_core::hero_talent_keys(HeroId::RUBICK).expect("Rubick talent keys");
    assert!(
        dotaoss_core::has_talent_key_in(rubick_keys, tal.learned, "special_bonus_unique_rubick_6"),
        "sanity: special_bonus_unique_rubick_6 must be learned"
    );
    let ds_view = rubick
        .abilities
        .iter()
        .find(|ab| ab.id == AbilityId::DRAGON_SLAVE)
        .expect("sanity: drafted Dragon Slave present on Rubick bar");
    assert_eq!(
        ds_view.level,
        Some(4),
        "sanity: Dragon Slave must be level 4"
    );

    assert_eq!(
        ds_view.mana_cost(),
        Some(120),
        "drafted non-stolen Dragon Slave (m_bIsStolen=false, no SPELL_STEAL) must keep full 120 mana cost instead of Rubick's -40% stolen-spell discount (72)"
    );
}

#[test]
#[ignore = "pv3 RED: kit.rs::read_hero_kit runs effective_targeting only on raw_visible and project_cast_ranges only on abilities, leaving UnitView::hidden_abilities with stale level-1 static range and un-updated alt-cast aim"]
fn hidden_abilities_project_cast_ranges_and_alt_cast_targeting() {
    let mut demo = SyntheticDemo::new(HERO_KEZ, HERO_MORPHLING);
    // Radiant Kez in Katana stance carrying Aether Lens (+225 cast range) with hidden rank-4 Sai Talon Toss.
    demo.give_rad_ability(30, "kez_echo_slash", 4);
    demo.give_rad_ability(31, "kez_grappling_claw", 4);
    demo.give_rad_ability(32, "kez_kazurai_katana", 4);
    demo.give_rad_ability(33, "kez_switch_weapons", 1);
    demo.give_rad_ability(34, "kez_raptor_dance", 1);
    demo.give_rad_hidden_ability(35, "kez_falcon_rush", 4);
    demo.give_rad_hidden_ability(36, "kez_talon_toss", 4);
    demo.give_rad_hidden_ability(37, "kez_shodo_sai", 4);
    demo.give_rad_hidden_ability(38, "kez_ravens_veil", 1);
    demo.give_rad_item(39, 0, "item_aether_lens");

    // Dire Morphling holding hidden alt-cast-enabled Psionic Trap Spring (`templar_assassin_trap`).
    demo.give_dire_ability(40, "morphling_waveform", 4);
    demo.give_dire_ability(41, "morphling_adaptive_strike_agi", 4);
    demo.give_dire_ability(42, "morphling_morph_agi", 4);
    demo.give_dire_ability(43, "morphling_morph_str", 4);
    demo.give_dire_ability(44, "morphling_replicate", 1);
    let spring_name = demo.add_entity_name("templar_assassin_trap");
    let mut spring = AbilitySpec::new(45, spring_name, 1);
    spring.hidden = true;
    spring.altcast = true;
    demo.abilities.push(spring);
    demo.dire_hero.abilities.push(Handle::new(45, 1).raw());

    let decoded = convert_and_validate(demo.build());
    let kez = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: Kez present");
    let morph = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero)
        .expect("sanity: Morphling present");

    assert_eq!(
        kez.items[0].map(|it| it.id),
        Some(ItemId::AETHER_LENS),
        "sanity: Kez must carry Aether Lens"
    );
    let talon = kez
        .hidden_abilities()
        .iter()
        .find(|ab| ab.id == AbilityId::TALON_TOSS)
        .expect("sanity: off-stance Talon Toss must appear in Kez hidden_abilities");
    assert_eq!(
        talon.level,
        Some(4),
        "sanity: hidden Talon Toss must be rank 4"
    );

    let spring_view = morph
        .hidden_abilities()
        .iter()
        .find(|ab| ab.id == AbilityId::PSIONIC_TRAP_SPRING)
        .expect("sanity: hidden Psionic Trap Spring must appear in Morphling hidden_abilities");
    assert!(
        spring_view.on,
        "sanity: alt-cast toggle state must be set on hidden Psionic Trap Spring"
    );

    // Rank-4 Talon Toss base cast range is 950; with Aether Lens (+225), expected range is 1175.
    assert_eq!(
        talon.range(),
        Some(1175),
        "hidden Talon Toss must run project_cast_ranges (950 rank-4 base + 225 Aether Lens = 1175)"
    );
    assert_eq!(
        spring_view.aim,
        Aim::Point,
        "hidden Psionic Trap Spring with alt-cast enabled must run effective_targeting (Aim::Point)"
    );
}

#[test]
#[ignore = "pv3 RED: projection::populate_control_hosts sets control_host for every unit carrying INFEST_EFFECT regardless of host kind, falsely marking an allied hero host as controlled by Lifestealer"]
fn lifestealer_infesting_allied_hero_does_not_set_control_host() {
    let mut demo = SyntheticDemo::new(HERO_LIFE_STEALER, HERO_LINA);
    let ls_h = Handle::new(10, 1).raw();
    let infest_h = demo.give_rad_ability(30, "life_stealer_infest", 1);

    // Add allied Radiant Axe as seat 2 (player_id 2, team_slot 1).
    let axe_cls = demo.register_hero_class(HERO_AXE);
    let mut ally = HeroSpec::new(12, axe_cls, TEAM_RADIANT, 2);
    ally.pos = (100.0, 0.0);
    let ally_h = Handle::new(12, 1).raw();
    demo.extra_heroes.push(ally);
    demo.extra_pr_fields.extend([
        (vec![0, 2, 0], Val::I32(TEAM_RADIANT)),
        (vec![0, 2, 1], Val::I32(2)),
        (vec![1, 2, 0], Val::I32(HERO_AXE.valve_id)),
        (vec![1, 2, 1], Val::U32(ally_h)),
        (vec![1, 2, 2], Val::I32(1)),
        (vec![1, 2, 3], Val::I32(1)),
        (vec![1, 2, 4], Val::I32(0)),
    ]);

    let infest_eff_mod = demo.add_modifier_name("modifier_life_stealer_infest_effect");
    let mut on_ally = ModSpec::new(ally_h, 0, infest_eff_mod);
    on_ally.caster_handle = Some(ls_h);
    on_ally.ability_handle = Some(infest_h);
    on_ally.duration = -1.0;
    demo.modifiers.push(on_ally);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let ls = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LIFE_STEALER))
        .expect("sanity: Lifestealer present");
    let axe = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::AXE))
        .expect("sanity: allied Axe present");

    assert!(
        axe.effects
            .iter()
            .any(|e| e.id == EffectId::INFEST_EFFECT && e.caster == Some(ls.id)),
        "sanity: allied Axe must carry EffectId::INFEST_EFFECT cast by Lifestealer"
    );

    assert_eq!(
        ls.host, None,
        "Lifestealer infesting an allied hero does not control the hero and must report host == None"
    );
}

#[test]
#[ignore = "pv3 RED: events::restoration_parties returns None for non-hero targets (is_target_hero=false), dropping EventKind::Healed for lane creeps and summons despite CombatUnits resolving target_unit"]
fn non_hero_lane_creep_and_summon_heals_emit_healed_events() {
    let mut demo = SyntheticDemo::new(HERO_WARLOCK, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.give_rad_ability(30, "warlock_shadow_word", 4);

    let creep_unit_name = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    let mut creep = NpcSpec::new(20, CLS_CREEP_LANE, TEAM_RADIANT, (120.0, 0.0));
    creep.unit_name_idx = Some(creep_unit_name);
    creep.hp = 300;
    creep.max_hp = 550;
    demo.npcs.push(creep);

    demo.combat_log_names.push("npc_dota_hero_warlock");
    demo.combat_log_names.push("npc_dota_creep_goodguys_melee");
    demo.combat_log_names.push("warlock_shadow_word");

    let heal_msg = encode_combat_log_heal(
        0,
        1,
        Some(2),
        120,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_RADIANT as u32,
        100.07,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, heal_msg)],
    });

    let decoded = convert_and_validate(demo.build());
    let warlock_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::WARLOCK))
        .expect("sanity: Warlock present")
        .id;
    let creep_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Radiant)
        .expect("sanity: Radiant lane creep present")
        .id;

    let creep_heal = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find(|ev| matches!(ev, EventKind::Healed { target, .. } if *target == creep_id));

    assert_eq!(
        creep_heal,
        Some(&EventKind::Healed {
            source: Some(warlock_id),
            target: creep_id,
            amount: 120,
            mana: 0,
            inflictor: Some(Inflictor::Ability(AbilityId::SHADOW_WORD)),
        }),
        "healing a standing lane creep must emit EventKind::Healed targeting that creep"
    );
}

#[test]
#[ignore = "pv3 RED: derived_stats::compute_derived_stats skips Mark::UnstableCurrent and unconditionally injects modifier_razor_unstable_current whenever hero_id == HeroId::RAZOR, ignoring Ability Draft ownership"]
fn razor_unstable_current_follows_ability_and_modifier_not_hero_identity() {
    let mut demo = SyntheticDemo::new(HERO_RAZOR, HERO_AXE);
    demo.game_mode = 18; // DOTA_GAMEMODE_ABILITY_DRAFT
    demo.rad_hero.level = 10;
    demo.rad_hero.move_speed = 285;
    demo.dire_hero.level = 10;
    demo.dire_hero.move_speed = 315;

    // Radiant Razor does NOT hold Unstable Current; Dire Axe drafts it and wears its modifier.
    let dire_h = Handle::new(11, 1).raw();
    let uc_h = demo.give_dire_ability(30, "razor_unstable_current", 1);
    let uc_mod = demo.add_modifier_name("modifier_razor_unstable_current");
    let mut on_axe = ModSpec::new(dire_h, 0, uc_mod);
    on_axe.caster_handle = Some(dire_h);
    on_axe.ability_handle = Some(uc_h);
    on_axe.duration = -1.0;
    demo.modifiers.push(on_axe);

    let decoded = convert_and_validate(demo.build());
    let razor = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::RAZOR))
        .expect("sanity: Razor present");
    let axe = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::AXE))
        .expect("sanity: Axe present");

    assert!(
        !razor
            .abilities
            .iter()
            .any(|ab| ab.id == AbilityId::UNSTABLE_CURRENT),
        "sanity: Razor holds no Unstable Current ability"
    );
    assert!(
        axe.abilities
            .iter()
            .any(|ab| ab.id == AbilityId::UNSTABLE_CURRENT),
        "sanity: Dire Axe holds drafted Unstable Current"
    );

    let pct = dotaoss_core::unstable_current_move_pct(10);
    assert!(
        pct > 0,
        "sanity: level-10 Unstable Current must grant positive move speed pct"
    );
    let expected_axe_ms = Fixed::from_int(315).scale_pct(100 + pct);

    assert_eq!(
        razor.move_speed,
        Fixed::from_int(285),
        "Razor without Unstable Current must stay at base 285 move speed"
    );
    assert_eq!(
        axe.move_speed, expected_axe_ms,
        "non-Razor hero carrying drafted modifier_razor_unstable_current must receive +{pct}% move speed"
    );
}

#[test]
#[ignore = "pv3 RED: modifiers::ground_zone_spec omits modifier_mars_spear_shard_fire_trail and ground thinker modifier_luna_eclipse, dropping WorldView::ground_zones for Mars Shard fire trails and Luna Scepter ground Eclipse"]
fn mars_spear_shard_fire_trail_and_luna_ground_eclipse_emit_ground_zones() {
    let mut demo = SyntheticDemo::new(HERO_MARS, HERO_LUNA);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let spear_h = demo.give_rad_ability(30, "mars_spear", 4);
    let eclipse_h = demo.give_dire_ability(31, "luna_eclipse", 2);

    let shard_mod = demo.add_modifier_name("modifier_item_aghanims_shard");
    let scepter_mod = demo.add_modifier_name("modifier_item_ultimate_scepter");
    let trail_mod = demo.add_modifier_name("modifier_mars_spear_shard_fire_trail");
    let eclipse_mod = demo.add_modifier_name("modifier_luna_eclipse");

    let mut mars_shard = ModSpec::new(rad_h, 0, shard_mod);
    mars_shard.caster_handle = Some(rad_h);
    mars_shard.duration = -1.0;
    demo.modifiers.push(mars_shard);

    let mut luna_scepter = ModSpec::new(dire_h, 0, scepter_mod);
    luna_scepter.caster_handle = Some(dire_h);
    luna_scepter.duration = -1.0;
    demo.modifiers.push(luna_scepter);

    // Mars Shard fire trail thinker (`CDOTA_BaseNPC`) at (400, 200).
    let mars_thinker = NpcSpec::new(20, CLS_THINKER, TEAM_RADIANT, (400.0, 200.0));
    let mars_thinker_h = Handle::new(20, 1).raw();
    demo.npcs.push(mars_thinker);
    let mut trail = ModSpec::new(mars_thinker_h, 0, trail_mod);
    trail.caster_handle = Some(rad_h);
    trail.ability_handle = Some(spear_h);
    trail.ability_level = 4;
    trail.duration = 10.0;
    demo.modifiers.push(trail);

    // Luna Scepter ground Eclipse thinker (`CDOTA_BaseNPC`) at (-400, -200).
    let luna_thinker = NpcSpec::new(21, CLS_THINKER, TEAM_DIRE, (-400.0, -200.0));
    let luna_thinker_h = Handle::new(21, 1).raw();
    demo.npcs.push(luna_thinker);
    let mut eclipse = ModSpec::new(luna_thinker_h, 0, eclipse_mod);
    eclipse.caster_handle = Some(dire_h);
    eclipse.ability_handle = Some(eclipse_h);
    eclipse.ability_level = 2;
    eclipse.duration = 10.0;
    demo.modifiers.push(eclipse);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    assert!(
        snap.units.iter().any(|u| u.hero == Some(HeroId::MARS))
            && snap.units.iter().any(|u| u.hero == Some(HeroId::LUNA)),
        "sanity: Mars and Luna must stand in snapshot"
    );

    let mars_zone = snap.ground_zones.iter().find(|z| {
        z.inflictor == Inflictor::Ability(AbilityId::MARS_SPEAR) && z.team == Team::Radiant
    });
    let luna_zone = snap
        .ground_zones
        .iter()
        .find(|z| z.inflictor == Inflictor::Ability(AbilityId::ECLIPSE) && z.team == Team::Dire);
    let zone_r = |z: &dotaoss_proto::GroundZoneView| match z.shape {
        dotaoss_proto::ZoneShape::Circle { radius } => radius,
        dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
        dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
    };

    assert_eq!(
        mars_zone.map(zone_r),
        Some(200),
        "Mars Spear Shard fire trail thinker must project a 200-radius MARS_SPEAR GroundZoneView"
    );
    assert_eq!(
        luna_zone.map(zone_r),
        Some(675),
        "Luna Scepter ground Eclipse thinker must project a 675-radius ECLIPSE GroundZoneView"
    );
}
