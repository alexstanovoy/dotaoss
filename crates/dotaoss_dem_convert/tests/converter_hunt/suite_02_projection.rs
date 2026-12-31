//! Failing converter parity contracts for cast range, targeting, objectives, deny eligibility,
//! slow resistance, and illusion vision projection.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{AbilityId, Aim, DenyEligibility, EffectId, Fixed, ItemId, UnitKind};

fn unit_by_index(replay: &DecodedDemo, snap_idx: usize, ent_idx: u32) -> &dotaoss_proto::UnitView {
    replay.snapshots[snap_idx]
        .units
        .iter()
        .find(|u| u.id.index() == ent_idx)
        .unwrap_or_else(|| panic!("expected entity {ent_idx} in snapshot {snap_idx}"))
}

#[test]
fn morphling_ebb_and_flow_strength_adds_cast_range_bonus_to_abilities() {
    let run = |strength: f32| {
        let mut demo = SyntheticDemo::new(HERO_MORPHLING, HERO_LINA);
        demo.rad_hero.strength = strength;
        demo.give_rad_ability(50, "morphling_waveform", 4);
        demo.give_rad_ability(51, "morphling_ebb_and_flow", 1);

        let replay = convert_and_validate(demo.build());
        let unit = unit_by_index(&replay, 0, 10);
        unit.abilities
            .iter()
            .find(|a| a.id == AbilityId::WAVEFORM)
            .expect("Waveform slot")
            .range()
            .expect("Waveform range")
    };

    let low_str_range = run(20.0);
    let high_str_range = run(100.0);
    // Ebb and Flow grants `cast_range_per_str = 25` (0.25 per STR): +80 STR => +20 cast range.
    assert_eq!(
        high_str_range - low_str_range,
        20,
        "Morphling Ebb and Flow must add strength * 25 / 100 cast range (+20 for +80 STR); \
         low={low_str_range}, high={high_str_range}"
    );
}

#[test]
fn helm_of_the_hivemind_stacks_add_cast_range_bonus_to_abilities() {
    let run = |stacks: i32| {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.give_rad_ability(50, "lina_dragon_slave", 4);
        let helm = demo.give_rad_item(60, 16, "item_helm_of_the_hivemind");

        if stacks > 0 {
            let rad_h = Handle::new(10, 1).raw();
            let helm_mod = demo.add_modifier_name("modifier_item_helm_of_the_hivemind");
            for i in 0..stacks {
                let mut m = ModSpec::new(rad_h, i, helm_mod);
                m.caster_handle = Some(rad_h);
                m.ability_handle = Some(helm);
                m.duration = -1.0;
                demo.modifiers.push(m);
            }
        }

        let replay = convert_and_validate(demo.build());
        let unit = unit_by_index(&replay, 0, 10);
        unit.abilities
            .iter()
            .find(|a| a.id == AbilityId::DRAGON_SLAVE)
            .expect("Dragon Slave slot")
            .range()
            .expect("Dragon Slave range")
    };

    let base_helm_range = run(0);
    let two_stack_range = run(2);
    // Helm of the Hivemind grants +80 `bonus_cast_range` per assimilated stack via Stat::CastRangeBonus.
    assert_eq!(
        two_stack_range - base_helm_range,
        160,
        "2 stacks of modifier_item_helm_of_the_hivemind must add +160 cast range beyond base \
         artifact range; base={base_helm_range}, two_stacks={two_stack_range}"
    );
}

#[test]
fn helm_of_the_hivemind_stacks_scale_with_dormant_curio_potency() {
    let run = |stacks: i32| {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.give_rad_ability(50, "lina_dragon_slave", 4);
        let helm = demo.give_rad_item(60, 16, "item_helm_of_the_hivemind");
        // Dormant Curio signals 130% neutral artifact potency via m_iLevel > 1.
        demo.items.last_mut().unwrap().level = 2;

        if stacks > 0 {
            let rad_h = Handle::new(10, 1).raw();
            let helm_mod = demo.add_modifier_name("modifier_item_helm_of_the_hivemind");
            for i in 0..stacks {
                let mut m = ModSpec::new(rad_h, i, helm_mod);
                m.caster_handle = Some(rad_h);
                m.ability_handle = Some(helm);
                m.duration = -1.0;
                demo.modifiers.push(m);
            }
        }

        let replay = convert_and_validate(demo.build());
        let unit = unit_by_index(&replay, 0, 10);
        unit.abilities
            .iter()
            .find(|a| a.id == AbilityId::DRAGON_SLAVE)
            .expect("Dragon Slave slot")
            .range()
            .expect("Dragon Slave range")
    };

    let base_helm_range = run(0);
    let two_stack_range = run(2);
    // At 130% Dormant Curio potency, each +80 stack scales to +104 (+208 for 2 stacks).
    assert_eq!(
        two_stack_range - base_helm_range,
        208,
        "2 stacks of Dormant Curio-boosted Helm of the Hivemind must add +208 cast range; \
         base={base_helm_range}, two_stacks={two_stack_range}"
    );
}

#[test]
fn armor_power_ability_enables_chainmail_consumption_on_any_hero() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.give_rad_ability(50, "rattletrap_armor_power", 1);
    demo.give_rad_item(60, 0, "item_chainmail");

    let replay = convert_and_validate(demo.build());
    let lina = unit_by_index(&replay, 0, 10);
    let chainmail = lina
        .items
        .iter()
        .flatten()
        .find(|it| it.id == ItemId::CHAINMAIL)
        .expect("Chainmail item");
    assert_eq!(
        chainmail.aim,
        Some(Aim::Unit),
        "any alive non-illusion hero holding ARMOR_POWER (e.g. Ability Draft) must project \
         Chainmail with Aim::Unit, got {:?}",
        chainmail.aim
    );
}

#[test]
fn single_live_team_twin_gate_endpoint_is_not_ready() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let mut gate = NpcSpec::new(25, CLS_TWIN_GATE, TEAM_RADIANT, (0.0, 0.0));
    gate.owner_handle = Handle::new(10, 1).raw();
    gate.player_id = 0;
    demo.npcs.push(gate);

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 25);
    assert_eq!(unit.kind, UnitKind::TwinGate);
    let ready = unit.objective_ready.expect("TwinGate objective_ready");
    assert!(
        !ready.radiant && !ready.dire,
        "a team-owned Fiend's Gate with only one live endpoint cannot be traversed and must \
         report ready=false, got {ready:?}"
    );
}

#[test]
fn clockwerk_power_cog_reports_deny_only_for_its_owner() {
    let mut demo = SyntheticDemo::new(HERO_CLOCKWERK, HERO_LINA);
    let cog_unit_name = demo.add_unit_name("npc_dota_rattletrap_cog");
    let mut cog = NpcSpec::new(25, CLS_ADDITIVE, TEAM_RADIANT, (100.0, 0.0));
    cog.hp = 200;
    cog.max_hp = 200;
    cog.owner_handle = Handle::new(10, 1).raw();
    cog.player_id = 0;
    cog.unit_name_idx = Some(cog_unit_name);
    demo.npcs.push(cog);

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 25);
    assert!(
        matches!(
            unit.deny(),
            Some(DenyEligibility::Only(issuers)) if issuers.iter().any(|id| id.index() == 10)
        ),
        "Clockwerk's own full-HP Power Cog must report DenyEligibility::Only([clockwerk]), \
         matching live server project_deny_eligibility; got {:?}",
        unit.deny()
    );
}

#[test]
fn bristleback_scepter_activation_mana_cost_is_projected_when_wire_reports_zero() {
    let mut demo = SyntheticDemo::new(HERO_BRISTLEBACK, HERO_LINA);
    let bb_name = demo.add_entity_name("bristleback_bristleback");
    let mut bb_ab = AbilitySpec::new(50, bb_name, 4);
    bb_ab.mana_cost = 0;
    demo.abilities.push(bb_ab);
    demo.rad_hero.abilities.push(Handle::new(50, 1).raw());

    let rad_h = Handle::new(10, 1).raw();
    let scepter_mod = demo.add_modifier_name("modifier_item_ultimate_scepter_consumed");
    let mut scep = ModSpec::new(rad_h, 0, scepter_mod);
    scep.caster_handle = Some(rad_h);
    scep.duration = -1.0;
    demo.modifiers.push(scep);

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 10);
    let bb = unit
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::BRISTLEBACK)
        .expect("Bristleback slot");
    assert_eq!(
        bb.mana_cost(),
        Some(125),
        "Bristleback with Scepter must project activation mana cost 125 even when Source 2 \
         reports m_iManaCost = 0; got {:?}",
        bb.mana_cost()
    );
}

#[test]
fn visage_stone_form_self_cast_alt_cast_switches_aim_to_point() {
    let mut demo = SyntheticDemo::new(HERO_VISAGE, HERO_LINA);
    let sf_name = demo.add_entity_name("visage_stone_form_self_cast");
    let mut sf_ab = AbilitySpec::new(50, sf_name, 1);
    sf_ab.altcast = true;
    demo.abilities.push(sf_ab);
    demo.rad_hero.abilities.push(Handle::new(50, 1).raw());

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 10);
    let sf = unit
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::STONE_FORM_SELF_CAST)
        .expect("Stone Form Self Cast slot");
    assert!(sf.on, "expected m_bAltCastState=true to project on=true");
    assert_eq!(
        sf.aim,
        Aim::Point,
        "Visage STONE_FORM_SELF_CAST with alt-cast on must project Aim::Point matching live \
         server project_familiar_command; got {:?}",
        sf.aim
    );
}

#[test]
fn vengeful_spirit_vengeance_illusion_preserves_full_hero_vision() {
    let mut demo = SyntheticDemo::new(HERO_VENGEFUL, HERO_LINA);
    demo.rad_hero.life_state = 2; // main hero dead while Scepter Vengeance illusion is active
    demo.rad_hero.hp = 0;

    let mut v_ill = HeroSpec::new(25, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    v_ill.pos = (100.0, 0.0);
    v_ill.vision = Some((1800, 800));
    demo.extra_heroes.push(v_ill);

    let ill_h = Handle::new(25, 1).raw();
    let rad_h = Handle::new(10, 1).raw();
    let ill_mod = demo.add_modifier_name("modifier_illusion");
    let veng_mod = demo.add_modifier_name("modifier_vengefulspirit_hybrid_special");
    let mut m1 = ModSpec::new(ill_h, 0, ill_mod);
    m1.caster_handle = Some(rad_h);
    m1.duration = -1.0;
    let mut m2 = ModSpec::new(ill_h, 1, veng_mod);
    m2.caster_handle = Some(rad_h);
    m2.duration = -1.0;
    demo.modifiers.extend([m1, m2]);

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 25);
    assert_eq!(
        unit.vision_radius(),
        Some(Fixed::from_int(1800)),
        "Vengeful Spirit Scepter Vengeance illusion has full_vision=true (1800 day vision) \
         matching live server; got {:?}",
        unit.vision_radius()
    );
}

/// The client lays the damage an illusion deals on it as a modifier of its own, beside the one that
/// makes it an illusion. Both are the one effect of the server.
#[test]
fn an_illusions_damage_modifier_is_part_of_its_illusion_effect() {
    let mut demo = SyntheticDemo::new(HERO_ALCHEMIST, HERO_LINA);
    let mut ill = HeroSpec::new(25, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    ill.pos = (100.0, 0.0);
    demo.extra_heroes.push(ill);
    let ill_h = Handle::new(25, 1).raw();
    let rad_h = Handle::new(10, 1).raw();
    for (at, name) in ["modifier_illusion", "modifier_illusion_damage"]
        .into_iter()
        .enumerate()
    {
        let name = demo.add_modifier_name(name);
        let mut laid = ModSpec::new(ill_h, at as i32, name);
        laid.caster_handle = Some(rad_h);
        laid.duration = -1.0;
        demo.modifiers.push(laid);
    }

    let (replay, stats, _) = convert_and_validate_full(demo.build());
    let shown: Vec<_> = unit_by_index(&replay, 0, 25)
        .effects
        .iter()
        .map(|effect| effect.id)
        .collect();
    assert_eq!(shown, [EffectId::ILLUSION]);
    assert_eq!(stats.effects_unmapped, 0);
}

#[test]
fn alchemist_scepter_projects_unit_aim_matching_sim_rules() {
    // 1. Alive Alchemist with Aghanim's Scepter in active inventory (slot 0) and backpack (slot 6)
    //    projects Aim::Unit, while stash (slot 9), illusion, and non-Alchemist project None.
    let mut demo = SyntheticDemo::new(HERO_ALCHEMIST, HERO_LINA);
    demo.give_rad_ability(50, "alchemist_goblins_greed", 1);
    demo.give_rad_item(60, 0, "item_ultimate_scepter");
    demo.give_rad_item(61, 6, "item_ultimate_scepter");
    demo.give_rad_item(62, 9, "item_ultimate_scepter");
    demo.give_dire_item(63, 0, "item_ultimate_scepter");

    let mut ill = HeroSpec::new(25, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    ill.pos = (100.0, 0.0);
    let ill_item_name = demo.add_entity_name("item_ultimate_scepter");
    demo.items.push(ItemSpec::new(64, ill_item_name, 0));
    ill.items.push((0, Handle::new(64, 1).raw()));
    demo.extra_heroes.push(ill);
    let ill_h = Handle::new(25, 1).raw();
    let rad_h = Handle::new(10, 1).raw();
    let ill_mod = demo.add_modifier_name("modifier_illusion");
    let mut m_ill = ModSpec::new(ill_h, 0, ill_mod);
    m_ill.caster_handle = Some(rad_h);
    m_ill.duration = -1.0;
    demo.modifiers.push(m_ill);

    let replay = convert_and_validate(demo.build());
    let alch = unit_by_index(&replay, 0, 10);
    assert_eq!(
        alch.items[0].as_ref().expect("slot 0 scepter").aim,
        Some(Aim::Unit),
        "Alchemist active inventory Aghanim's Scepter must project Aim::Unit"
    );
    assert_eq!(
        alch.items[6].as_ref().expect("slot 6 scepter").aim,
        Some(Aim::Unit),
        "Alchemist backpack Aghanim's Scepter must project Aim::Unit"
    );
    let rad_seat = replay.snapshots[0]
        .players
        .iter()
        .find(|p| p.unit == Some(alch.id))
        .expect("Radiant seat");
    let stash_scepter = rad_seat
        .stash()
        .expect("Radiant stash")
        .iter()
        .flatten()
        .find(|it| it.id == dotaoss_core::SCEPTER_ITEM)
        .expect("stash scepter");
    assert_eq!(
        stash_scepter.aim, None,
        "stashed Aghanim's Scepter must keep base aim None"
    );
    let alch_ill = unit_by_index(&replay, 0, 25);
    assert_eq!(
        alch_ill.items[0].as_ref().expect("illusion scepter").aim,
        None,
        "Alchemist illusion Aghanim's Scepter must project None"
    );
    let lina = unit_by_index(&replay, 0, 11);
    assert_eq!(
        lina.items[0].as_ref().expect("Lina scepter").aim,
        None,
        "non-Alchemist Aghanim's Scepter must project None"
    );

    // 2. Broken Alchemist cannot synth Scepter -> aim reverts to None.
    let mut broken = SyntheticDemo::new(HERO_ALCHEMIST, HERO_LINA);
    broken.give_rad_ability(50, "alchemist_goblins_greed", 1);
    broken.give_rad_item(60, 0, "item_ultimate_scepter");
    broken.rad_hero.state64 = S2_PASSIVES_DISABLED;
    let broken_replay = convert_and_validate(broken.build());
    let broken_alch = unit_by_index(&broken_replay, 0, 10);
    assert_eq!(
        broken_alch.items[0].as_ref().expect("broken scepter").aim,
        None,
        "broken Alchemist Aghanim's Scepter must project None"
    );
}
