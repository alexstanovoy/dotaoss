//! converter RED contracts (`DC-036`..`DC-047`): vision, summon resistance sharing,
//! scripted modifier immunity/deduplication/stacking, caster talent lag, Harmonizer cost
//! reduction, and non-hero True Sight settlement.

use crate::support::{
    CLS_COSMIC_HORROR, CLS_SPIRIT_BEAR, HERO_ALCHEMIST, HERO_ANTIMAGE, HERO_BEX, HERO_DOOM,
    HERO_LONE_DRUID, HERO_LUNA, HERO_RAZOR, HERO_SHADOW_FIEND, HERO_VIPER, HERO_WEAVER, ModSpec,
    NpcSpec, S2_DEBUFF_IMMUNE, S2_MAGIC_IMMUNE, S2_PASSIVES_DISABLED, SyntheticDemo, TEAM_RADIANT,
    convert_and_validate,
};
use dotadem::Handle;
use dotaoss_proto::{AbilityId, Fixed, Team, UnitKind, UnitView};

fn find_hero(view: &dotaoss_proto::WorldView, team: Team) -> &UnitView {
    view.units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == team)
        .expect("hero present")
}

/// DC-036: Luna's innate Lunar Blessing (`modifier_luna_lunar_blessing_aura`) adds
/// `200 + 20 * hero_level` night vision at night, which Source 2 does not bake into
/// `m_iNightTimeVisionRange`.
#[test]
fn luna_lunar_blessing_night_vision_bonus() {
    let mut demo = SyntheticDemo::new(HERO_LUNA, HERO_ANTIMAGE);
    // Horn is at 90s; server tick 12_000 is 400s (5:10 game time = first night).
    demo.base_server_tick = 12_000;
    demo.rad_hero.level = 10;
    demo.rad_hero.vision = Some((1800, 800));
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let blessing_ab = demo.give_rad_ability(30, "luna_lunar_blessing", 1);
    let mod_cls = demo.add_modifier_name("modifier_luna_lunar_blessing_aura");
    let mut m = ModSpec::new(rad_h, 0, mod_cls);
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(blessing_ab);
    m.creation_time = 390.0;
    m.duration = -1.0;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let luna = find_hero(&decoded.snapshots[0], Team::Radiant);
    // Level 10 Luna at night: 800 base + (225 + 25 * 10) = 1275.
    assert_eq!(
        luna.vision_radius(),
        Some(Fixed::from_int(1275)),
        "expected Lunar Blessing to grant +475 night vision at level 10 (total 1275), got {:?}",
        luna.vision_radius()
    );
}

/// DC-037: Bex's Cosmic Horrors dynamically inherit 50% of Bex's armor and magic resistance
/// (multiplicatively combined with their own 20% base MR), which Source 2 does not network on
/// `CDOTA_Unit_Bex_CosmicHorror`.
#[test]
#[ignore = "pv3 RED: Bex Cosmic Horror omits 50% shared armor and magic resistance from Bex"]
fn bex_cosmic_horror_shared_armor_and_magic_resist() {
    let mut demo = SyntheticDemo::new(HERO_BEX, HERO_ANTIMAGE);
    demo.rad_hero.level = 15;
    demo.rad_hero.agility = 30.0;
    demo.rad_hero.intelligence = 30.0;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    // Give Bex Platemail (+10 armor) and Cloak (+20% MR) so Bex has large armor & MR.
    demo.give_rad_item(40, 0, "item_platemail");
    demo.give_rad_item(41, 1, "item_cloak");
    let horrors_ab = demo.give_rad_ability(30, "bex_cosmic_horrors", 4);

    let horror_name_idx = demo.add_unit_name("npc_dota_bex_cosmic_horror");
    let mut horror = NpcSpec::new(50, CLS_COSMIC_HORROR, TEAM_RADIANT, (100.0, 100.0));
    horror.owner_handle = rad_h;
    horror.player_id = 0;
    horror.unit_name_idx = Some(horror_name_idx);
    demo.npcs.push(horror);

    let horror_h = Handle::new(50, 1).raw();
    let beh_cls = demo.add_modifier_name("modifier_bex_cosmic_horror_behavior");
    let mut m = ModSpec::new(horror_h, 0, beh_cls);
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(horrors_ab);
    m.ability_level = 4;
    m.duration = -1.0;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let view = &decoded.snapshots[0];
    let bex = find_hero(view, Team::Radiant);
    let horror_view = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Summon && u.team == Team::Radiant)
        .expect("Cosmic Horror unit present");
    let bex_armor = bex.armor;
    let horror_armor = horror_view.armor;
    let horror_mr = horror_view.magic_resist;
    assert!(
        bex_armor > Fixed::from_int(10),
        "sanity: Bex should have >10 armor with Platemail, got {bex_armor:?}"
    );
    assert!(
        horror_armor > Fixed::from_int(6),
        "Cosmic Horror should inherit 50% of Bex's armor ({bex_armor:?}), got {horror_armor:?}"
    );
    assert!(
        horror_mr > Fixed::from_ratio(30, 100),
        "Cosmic Horror should combine 50% of Bex's magic resistance with its 20% base MR, got {horror_mr:?}"
    );
}

/// DC-038: Live Source 2 applies `modifier_bex_eldritch_grasp` (not `modifier_bex_eldritch_grasp_latch`)
/// on enemy victims of Eldritch Grasp, so the converter drops the entire 25..40% move-speed slow.
#[test]
fn bex_eldritch_grasp_enemy_debuff_applies_slow() {
    let mut demo = SyntheticDemo::new(HERO_BEX, HERO_ANTIMAGE);
    demo.dire_hero.move_speed = 310;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let grasp_ab = demo.give_rad_ability(30, "bex_eldritch_grasp", 4);
    let mod_cls = demo.add_modifier_name("modifier_bex_eldritch_grasp");
    let mut m = ModSpec::new(dire_h, 0, mod_cls);
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(grasp_ab);
    m.ability_level = 4;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let dire = find_hero(&decoded.snapshots[0], Team::Dire);
    assert!(
        dire.move_speed < Fixed::from_int(250),
        "level-4 Eldritch Grasp on an enemy should apply -40% MS slow (~186), got {:?}",
        dire.move_speed
    );
}

/// DC-039: Self-cast breakable neutral auras (e.g., Devoured `mudgolem_cloak_aura` /
/// `modifier_mudgolem_cloak_aura_bonus`) must be suppressed when the bearer is Broken.
#[test]
fn breakable_neutral_cloak_aura_suppressed_under_break() {
    let mut demo = SyntheticDemo::new(HERO_DOOM, HERO_ANTIMAGE);
    demo.rad_hero.intelligence = 0.0;
    demo.rad_hero.state64 = S2_PASSIVES_DISABLED;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let cloak_ab = demo.give_rad_ability(30, "mudgolem_cloak_aura", 1);

    let cloak_cls = demo.add_modifier_name("modifier_mudgolem_cloak_aura_bonus");
    let mut m_cloak = ModSpec::new(rad_h, 0, cloak_cls);
    m_cloak.caster_handle = Some(rad_h);
    m_cloak.ability_handle = Some(cloak_ab);
    m_cloak.aura = true;
    m_cloak.duration = -1.0;
    demo.modifiers.push(m_cloak);

    let break_cls = demo.add_modifier_name("modifier_silver_edge_debuff");
    let mut m_break = ModSpec::new(rad_h, 1, break_cls);
    m_break.caster_handle = Some(dire_h);
    demo.modifiers.push(m_break);

    let decoded = convert_and_validate(demo.build());
    let doom = find_hero(&decoded.snapshots[0], Team::Radiant);
    let mr = doom.magic_resist;
    assert!(
        (mr.raw - Fixed::from_ratio(25, 100).raw).abs() <= 4,
        "Broken Doom should not keep self-cast mudgolem_cloak_aura_bonus (+10% MR); expected ~25%, got {mr:?}"
    );
}

/// DC-040: Viper with Aghanim's Scepter standing in his own Nethertoxin ramps Corrosive Skin's
/// magic resistance bonus by +50% over 4 seconds (`25% -> 37.5%`).
#[test]
fn viper_scepter_corrosive_skin_nethertoxin_mr_ramp() {
    let mut demo = SyntheticDemo::new(HERO_VIPER, HERO_ANTIMAGE);
    demo.rad_hero.intelligence = 0.0;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    demo.give_rad_ability(30, "viper_corrosive_skin", 4);
    let toxin_ab = demo.give_rad_ability(31, "viper_nethertoxin", 4);
    let scepter_item = demo.give_rad_item(40, 0, "item_ultimate_scepter");

    let scepter_cls = demo.add_modifier_name("modifier_item_ultimate_scepter");
    let mut m_scep = ModSpec::new(rad_h, 0, scepter_cls);
    m_scep.caster_handle = Some(rad_h);
    m_scep.ability_handle = Some(scepter_item);
    m_scep.duration = -1.0;
    demo.modifiers.push(m_scep);

    // Standing in own Nethertoxin for 5s (> 4s ramp) at tick 3000 (now = 100.0s).
    let toxin_cls = demo.add_modifier_name("modifier_viper_nethertoxin");
    let mut m_tox = ModSpec::new(rad_h, 1, toxin_cls);
    m_tox.caster_handle = Some(rad_h);
    m_tox.ability_handle = Some(toxin_ab);
    m_tox.ability_level = 4;
    m_tox.creation_time = 95.0;
    m_tox.duration = 8.0;
    demo.modifiers.push(m_tox);

    let decoded = convert_and_validate(demo.build());
    let viper = find_hero(&decoded.snapshots[0], Team::Radiant);
    let mr = viper.magic_resist;
    // Base 25% + Scepter-ramped Corrosive Skin 37.5% => 1 - 0.75 * 0.625 = 53.125%.
    // Without the ramp, 1 - 0.75 * 0.75 = 43.75%.
    let expected = dotaoss_core::MagicResist::basis_points(2_500)
        .both(dotaoss_core::MagicResist::basis_points(3_750))
        .shown();
    assert_eq!(
        mr, expected,
        "Viper with Scepter in own Nethertoxin must ramp MR to exact {expected:?} (53.125%), got {mr:?}"
    );
}

/// DC-041: Drum of Endurance and Boots of Bearing belong to the same `buff_family` where Boots of
/// Bearing outranks Drum; their move speed auras must not stack.
#[test]
fn drum_and_boots_of_bearing_auras_do_not_stack() {
    let run = |with_drum: bool| {
        let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LUNA);
        demo.rad_hero.move_speed = 315;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let boots_h = demo.give_rad_item(40, 0, "item_boots_of_bearing");
        let boots_cls = demo.add_modifier_name("modifier_item_boots_of_bearing_aura");
        let mut m_boots = ModSpec::new(rad_h, 0, boots_cls);
        m_boots.caster_handle = Some(rad_h);
        m_boots.ability_handle = Some(boots_h);
        m_boots.aura = true;
        m_boots.duration = -1.0;
        demo.modifiers.push(m_boots);

        if with_drum {
            let drum_h = demo.give_rad_item(41, 1, "item_ancient_janggo");
            let drum_cls = demo.add_modifier_name("modifier_item_ancient_janggo_aura");
            let mut m_drum = ModSpec::new(rad_h, 1, drum_cls);
            m_drum.caster_handle = Some(rad_h);
            m_drum.ability_handle = Some(drum_h);
            m_drum.aura = true;
            m_drum.duration = -1.0;
            demo.modifiers.push(m_drum);
        }
        find_hero(
            &convert_and_validate(demo.build()).snapshots[0],
            Team::Radiant,
        )
        .move_speed
    };

    let boots_only = run(false);
    let both = run(true);
    assert_eq!(
        both, boots_only,
        "Boots of Bearing aura should outrank Drum aura instead of stacking both (+15 twice): boots_only={boots_only:?}, both={both:?}"
    );
}

/// DC-042: Source 2 never populates `m_iStackCount` on `modifier_weaver_swarm_debuff`; beetles
/// bite immediately on latch and every `attack_rate` seconds, so rejecting `stacks == 0` drops
/// 100% of Swarm armor reduction.
#[test]
fn weaver_swarm_debuff_applies_armor_reduction_without_stack_count() {
    let build_demo = |with_swarm: bool| {
        let mut demo = SyntheticDemo::new(HERO_WEAVER, HERO_ANTIMAGE);
        demo.dire_hero.agility = 0.0;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let swarm_ab = demo.give_rad_ability(30, "weaver_the_swarm", 4);
        if with_swarm {
            let cls = demo.add_modifier_name("modifier_weaver_swarm_debuff");
            let mut m = ModSpec::new(dire_h, 0, cls);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(swarm_ab);
            m.ability_level = 4;
            m.stack_count = 0; // Matches live Source 2 replays (stack_count absent).
            m.creation_time = 95.0; // Latched 5.0s before tick 3000 (100.0s).
            m.duration = 16.0;
            demo.modifiers.push(m);
        }
        convert_and_validate(demo.build())
    };

    let base_armor = find_hero(&build_demo(false).snapshots[0], Team::Dire).armor;
    let swarm_armor = find_hero(&build_demo(true).snapshots[0], Team::Dire).armor;
    assert!(
        swarm_armor <= base_armor - Fixed::from_int(5),
        "5s of level-4 Swarm (0.8s attack rate) should reduce armor by ~7 (base {base_armor:?}, got {swarm_armor:?})"
    );
}

/// DC-043: `observe_casters` reads `self.prev_talents` (from the prior tick) before `build_units`
/// scans current-tick learned talents, causing a 1-tick lag on caster-talented modifiers.
#[test]
#[ignore = "pv3 RED: CasterFacts.talents lags by 1 tick and misses newly learned caster talents"]
fn caster_facts_talents_apply_on_same_tick_without_one_tick_lag() {
    let mut demo = SyntheticDemo::new(HERO_SHADOW_FIEND, HERO_ANTIMAGE);
    demo.rad_hero.level = 15;
    demo.dire_hero.agility = 0.0;
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let dark_lord_ab = demo.give_rad_ability(30, "nevermore_dark_lord", 4);
    // Level-15 talent adds extra Presence armor reduction.
    demo.give_rad_ability(31, "special_bonus_unique_nevermore_3", 1);

    let mod_cls = demo.add_modifier_name("modifier_nevermore_presence");
    let mut m = ModSpec::new(dire_h, 0, mod_cls);
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(dark_lord_ab);
    m.ability_level = 4;
    m.aura = true;
    m.duration = -1.0;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 2,
        "need at least two ticks to compare tick 0 against tick 1"
    );
    let tick0_armor = find_hero(&decoded.snapshots[0], Team::Dire).armor;
    let tick1_armor = find_hero(&decoded.snapshots[1], Team::Dire).armor;
    assert_eq!(
        tick0_armor, tick1_armor,
        "Shadow Fiend's already-learned Presence talent must apply on tick 0 ({tick0_armor:?}) just as on tick 1 ({tick1_armor:?})"
    );
}

/// Contextual bar swaps move `alchemist_unstable_concoction` off `UnitView::abilities` into
/// `hidden_abilities` while brewing (replaced by 0-cooldown `alchemist_unstable_concoction_throw`),
/// so Harmonizer counts only the visible ready cooling ability (`alchemist_acid_spray`).
#[test]
fn harmonizer_ignores_hidden_abilities_in_ready_count() {
    let mut demo = SyntheticDemo::new(HERO_ALCHEMIST, HERO_ANTIMAGE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    demo.give_rad_ability(30, "alchemist_acid_spray", 1);
    let brew_ab = demo.give_rad_ability(31, "alchemist_unstable_concoction", 1);
    demo.give_rad_ability(32, "alchemist_unstable_concoction_throw", 1);
    demo.give_rad_item(40, 16, "item_harmonizer");

    // While UNSTABLE_CONCOCTION_BREW is active, `alchemist_unstable_concoction` is swapped off
    // the visible bar by `alchemist_unstable_concoction_throw` (0 cooldown), leaving only 1
    // visible ready cooling spell (`alchemist_acid_spray`).
    let brew_cls = demo.add_modifier_name("modifier_alchemist_unstable_concoction");
    let mut m = ModSpec::new(rad_h, 0, brew_cls);
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(brew_ab);
    m.duration = 5.5;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let alch = find_hero(&decoded.snapshots[0], Team::Radiant);
    assert!(
        alch.abilities
            .iter()
            .all(|a| a.id != AbilityId::UNSTABLE_CONCOCTION)
            && alch
                .abilities
                .iter()
                .any(|a| a.id == AbilityId::UNSTABLE_CONCOCTION_THROW),
        "sanity: alchemist_unstable_concoction must be swapped off the bar by Throw while brewing"
    );
    let acid = alch
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::ACID_SPRAY)
        .expect("acid spray present");
    // Base Acid Spray lv1 mana cost is 120. With 1 visible ready spell and 7% per spell:
    // 120 * 93 / 100 = 112 (rounded/truncated), whereas counting the hidden spell gives 14% off (~103).
    let base_cost = dotaoss_core::ability_mana_cost(AbilityId::ACID_SPRAY, 1);
    let one_ready_cost = dotaoss_core::cost_after(base_cost, dotaoss_core::rules::NOMINAL_BP - 700);
    assert_eq!(
        acid.mana_cost(),
        Some(one_ready_cost),
        "Harmonizer should discount by 1 visible ready spell ({one_ready_cost}), not 2 (counting hidden Unstable Concoction), got {:?}",
        acid.mana_cost()
    );
}

/// DC-045: `unit_bodies::settle` unconditionally overwrites `true_sight_radius` with
/// `def.true_sight` for every non-hero unit, wiping Spirit Bear's Gem of True Sight back to 0.
#[test]
fn spirit_bear_carrying_gem_preserves_true_sight_radius() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_ANTIMAGE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let gem_name = demo.add_entity_name("item_gem");
    demo.items
        .push(crate::support::ItemSpec::new(40, gem_name, 0));
    let gem_h = Handle::new(40, 1).raw();

    let bear_name = demo.add_unit_name("npc_dota_lone_druid_bear1");
    let mut bear = NpcSpec::new(50, CLS_SPIRIT_BEAR, TEAM_RADIANT, (120.0, 120.0));
    bear.owner_handle = rad_h;
    bear.player_id = 0;
    bear.unit_name_idx = Some(bear_name);
    bear.items.push((0, gem_h));
    demo.npcs.push(bear);

    let decoded = convert_and_validate(demo.build());
    let bear_view = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero && u.team == Team::Radiant)
        .expect("Spirit Bear present");
    assert_eq!(
        bear_view.true_sight_radius(),
        Some(Fixed::from_int(900)),
        "Spirit Bear carrying Gem of True Sight should have 900 true sight radius, got {:?}",
        bear_view.true_sight_radius()
    );
}

#[test]
fn ancient_and_outpost_without_gem_have_zero_true_sight_while_tower_and_gem_bear_keep_theirs() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_ANTIMAGE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let fort_cls = demo.register_npc_class("CDOTA_BaseNPC_Fort");
    let gem_name = demo.add_entity_name("item_gem");
    demo.items
        .push(crate::support::ItemSpec::new(40, gem_name, 0));
    let gem_h = Handle::new(40, 1).raw();

    let bear_name = demo.add_unit_name("npc_dota_lone_druid_bear1");
    let mut bear = NpcSpec::new(50, CLS_SPIRIT_BEAR, TEAM_RADIANT, (120.0, 120.0));
    bear.owner_handle = rad_h;
    bear.player_id = 0;
    bear.unit_name_idx = Some(bear_name);
    bear.items.push((0, gem_h));
    demo.npcs.push(bear);

    let mut ancient = NpcSpec::new(51, fort_cls, TEAM_RADIANT, (-5800.0, -5300.0));
    ancient.hp = 4500;
    ancient.max_hp = 4500;
    demo.npcs.push(ancient);

    let mut outpost = NpcSpec::new(
        52,
        crate::support::CLS_OUTPOST,
        TEAM_RADIANT,
        (-2000.0, -2000.0),
    );
    outpost.hp = 100;
    outpost.max_hp = 100;
    demo.npcs.push(outpost);

    let tower_name = demo.add_unit_name("npc_dota_goodguys_tower1_mid");
    let mut tower = NpcSpec::new(
        53,
        crate::support::CLS_TOWER,
        TEAM_RADIANT,
        (-1500.0, -1400.0),
    );
    tower.unit_name_idx = Some(tower_name);
    tower.hp = 1800;
    tower.max_hp = 1800;
    demo.npcs.push(tower);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let bear_view = snap
        .units
        .iter()
        .find(|u| u.id.index() == 50)
        .expect("Spirit Bear present");
    let ancient_view = snap
        .units
        .iter()
        .find(|u| u.id.index() == 51)
        .expect("Radiant Ancient present");
    let outpost_view = snap
        .units
        .iter()
        .find(|u| u.id.index() == 52)
        .expect("Radiant Outpost present");
    let tower_view = snap
        .units
        .iter()
        .find(|u| u.id.index() == 53)
        .expect("Radiant Tower present");

    assert_eq!(
        bear_view.true_sight_radius(),
        Some(Fixed::from_int(900)),
        "Gem-carrying Spirit Bear must keep 900 True Sight"
    );
    assert_eq!(
        ancient_view.true_sight_radius(),
        Some(Fixed::ZERO),
        "Ancient without Gem must have 0 True Sight, got {:?}",
        ancient_view.true_sight_radius()
    );
    assert_eq!(
        outpost_view.true_sight_radius(),
        Some(Fixed::ZERO),
        "Outpost without Gem must have 0 True Sight, got {:?}",
        outpost_view.true_sight_radius()
    );
    assert_eq!(
        tower_view.true_sight_radius(),
        Some(Fixed::from_int(dotaoss_core::tower_def(1).true_sight)),
        "Tower must preserve its intrinsic UnitDef True Sight, got {:?}",
        tower_view.true_sight_radius()
    );
}

/// DC-046: Non-piercing hand-listed enemy debuffs in `add_scripted_modifier`
/// (`modifier_razor_plasma_field_slow`, `modifier_hoodwink_hunters_mark`,
/// `modifier_item_meteor_hammer_burn`, `modifier_venomancer_noxious_plague_secondary`,
/// `modifier_riki_smoke_screen`) omit `!context.debuff_immune` and erroneously slow Debuff-Immune
/// targets.
#[test]
fn scripted_non_piercing_debuffs_suppressed_by_debuff_immunity() {
    let run = |with_debuffs: bool| {
        let mut demo = SyntheticDemo::new(HERO_RAZOR, HERO_ANTIMAGE);
        demo.dire_hero.move_speed = 315;
        demo.dire_hero.state64 = S2_DEBUFF_IMMUNE | S2_MAGIC_IMMUNE;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let plasma_ab = demo.give_rad_ability(30, "razor_plasma_field", 4);
        let hammer_item = demo.give_rad_item(40, 0, "item_meteor_hammer");

        let bkb_cls = demo.add_modifier_name("modifier_black_king_bar_immune");
        let mut m_bkb = ModSpec::new(dire_h, 0, bkb_cls);
        m_bkb.caster_handle = Some(dire_h);
        demo.modifiers.push(m_bkb);

        if with_debuffs {
            let plasma_cls = demo.add_modifier_name("modifier_razor_plasma_field_slow");
            let mut m_plasma = ModSpec::new(dire_h, 1, plasma_cls);
            m_plasma.caster_handle = Some(rad_h);
            m_plasma.ability_handle = Some(plasma_ab);
            m_plasma.ability_level = 4;
            m_plasma.stack_count = 40;
            demo.modifiers.push(m_plasma);

            let burn_cls = demo.add_modifier_name("modifier_item_meteor_hammer_burn");
            let mut m_burn = ModSpec::new(dire_h, 2, burn_cls);
            m_burn.caster_handle = Some(rad_h);
            m_burn.ability_handle = Some(hammer_item);
            demo.modifiers.push(m_burn);
        }
        find_hero(&convert_and_validate(demo.build()).snapshots[0], Team::Dire).move_speed
    };

    let base_ms = run(false);
    let debuffed_ms = run(true);
    assert_eq!(
        debuffed_ms, base_ms,
        "Debuff-immune hero must ignore non-piercing Plasma Field and Meteor Hammer slows: base={base_ms:?}, got={debuffed_ms:?}"
    );
}

/// DC-047: When expanding and contracting rings of Plasma Field leave two simultaneous
/// `modifier_razor_plasma_field_slow` instances on a victim, `PLASMA_FIELD_SLOW` has neither a
/// catalogued item entry nor `row.stat`, so it bypasses `self.applied` deduplication and sums both
/// slows (`-10% + -40% = -50%`) instead of applying only the single strongest slow (`-40%`).
#[test]
fn duplicate_razor_plasma_field_slow_does_not_stack_both_rings() {
    let run = |with_first_ring: bool| {
        let mut demo = SyntheticDemo::new(HERO_RAZOR, HERO_ANTIMAGE);
        demo.dire_hero.move_speed = 315;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let plasma_ab = demo.give_rad_ability(30, "razor_plasma_field", 4);
        let plasma_cls = demo.add_modifier_name("modifier_razor_plasma_field_slow");

        if with_first_ring {
            let mut m_weak = ModSpec::new(dire_h, 0, plasma_cls);
            m_weak.caster_handle = Some(rad_h);
            m_weak.ability_handle = Some(plasma_ab);
            m_weak.ability_level = 4;
            m_weak.stack_count = 10;
            m_weak.creation_time = 98.0;
            demo.modifiers.push(m_weak);
        }

        let mut m_strong = ModSpec::new(dire_h, 1, plasma_cls);
        m_strong.caster_handle = Some(rad_h);
        m_strong.ability_handle = Some(plasma_ab);
        m_strong.ability_level = 4;
        m_strong.stack_count = 40;
        m_strong.creation_time = 99.0;
        demo.modifiers.push(m_strong);

        find_hero(&convert_and_validate(demo.build()).snapshots[0], Team::Dire).move_speed
    };

    let single_40 = run(false);
    let stacked_10_and_40 = run(true);
    assert_eq!(
        stacked_10_and_40, single_40,
        "two simultaneous Plasma Field slows (10% and 40%) must not sum to -50%: single_40={single_40:?}, stacked={stacked_10_and_40:?}"
    );
}
