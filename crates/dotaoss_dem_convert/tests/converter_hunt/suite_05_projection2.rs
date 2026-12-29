//! converter RED contracts (`DC-048`..`DC-058`): live-server projection parity across
//! mana costs, fallen kits, deny eligibility (Ethereal, Feast, Pierce the Veil), ground loot
//! charges, dynamic cast ranges, Scepter ability levels, opposing ability-bar redaction, and
//! Leviathan's Catch fish projection.

use crate::support::{
    AbilitySpec, CLS_CREEP_LANE, CLS_TOWER, DeltaEnt, ExtraTick, GroundItemSpec,
    HERO_ANCIENT_APPARITION, HERO_ANTIMAGE, HERO_BRISTLEBACK, HERO_DRAGON_KNIGHT,
    HERO_LIFE_STEALER, HERO_MORPHLING, HERO_MUERTA, HERO_OBSIDIAN_DESTROYER, HERO_TIDEHUNTER,
    HERO_VISAGE, ItemSpec, ModSpec, NpcSpec, S2_ATTACK_IMMUNE, SyntheticDemo, TEAM_RADIANT, Val,
    convert_and_validate,
};
use dotadem::Handle;
use dotaoss_proto::{AbilityId, DenyEligibility, ItemId, Team, UnitKind, UnitView};

fn find_hero(view: &dotaoss_proto::WorldView, team: Team) -> &UnitView {
    view.units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == team)
        .expect("hero present")
}

/// DC-048: Unlearned (`level == 0`) Bristleback without Aghanim's Scepter is priced by
/// `mana_costs::settle_ability` using `EVERY_UPGRADE` and ungated `activation_manacost = [125]`,
/// assigning `125` mana to an unlearned passive when the hero has no Scepter.
#[test]
fn unlearned_bristleback_without_scepter_has_zero_mana_cost() {
    let mut demo = SyntheticDemo::new(HERO_BRISTLEBACK, HERO_ANTIMAGE);
    let name_idx = demo.add_entity_name("bristleback_bristleback");
    let mut ab = AbilitySpec::new(30, name_idx, 0);
    ab.mana_cost = 0;
    demo.abilities.push(ab);
    demo.rad_hero.abilities.push(Handle::new(30, 1).raw());

    let decoded = convert_and_validate(demo.build());
    let bb = find_hero(&decoded.snapshots[0], Team::Radiant);
    let passive = bb
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::BRISTLEBACK)
        .expect("bristleback passive present");
    assert_eq!(
        passive.mana_cost(),
        Some(0),
        "level-0 Bristleback without Aghanim's Scepter must cost 0 mana, got {:?}",
        passive.mana_cost()
    );
}

/// DC-049: `ManaCosts::settle` settles `kit.abilities`, `kit.items`, and `kit.town_portal` on a
/// fallen hero's `PlayerView::kit`, but omits `kit.neutral.mana_cost`.
#[test]
fn fallen_hero_kit_settles_neutral_artifact_mana_cost() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_VISAGE);
    demo.give_rad_item(40, 0, "item_kaya_and_sange");
    let xbow_name = demo.add_entity_name("item_crippling_crossbow");
    let mut xbow = ItemSpec::new(41, xbow_name, 0);
    xbow.mana_cost = 50;
    demo.items.push(xbow);
    demo.rad_hero.items.push((16, Handle::new(41, 1).raw()));

    // Tick 1: hero dies so `PlayerView::kit` is populated.
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(30))]),
            DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
            ),
        ],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    assert!(decoded.snapshots.len() >= 2, "need alive and dead ticks");
    let alive_cost = find_hero(&decoded.snapshots[0], Team::Radiant)
        .neutral
        .expect("alive neutral present")
        .mana_cost();
    let dead_cost = decoded.snapshots[1]
        .players
        .iter()
        .find(|p| p.team == Team::Radiant)
        .and_then(|p| p.kit())
        .and_then(|kit| kit.neutral)
        .expect("fallen kit neutral present")
        .mana_cost();
    assert_eq!(
        dead_cost, alive_cost,
        "fallen hero's kit.neutral.mana_cost must apply Kaya and Sange's 25% reduction ({alive_cost:?}), got {dead_cost:?}"
    );
}

/// DC-050: An Ethereal deniable ally must emit `DenyEligibility::Only([muerta])` when an allied
/// Muerta can attack Ethereal units (learned/active Pierce the Veil), rather than `None`.
#[test]
fn ethereal_deniable_ally_emits_only_muerta() {
    let mut demo = SyntheticDemo::new(HERO_MUERTA, HERO_ANTIMAGE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let veil_ab = demo.give_rad_ability(30, "muerta_pierce_the_veil", 1);
    let veil_cls = demo.add_modifier_name("modifier_muerta_pierce_the_veil_buff");
    let mut m_veil = ModSpec::new(rad_h, 0, veil_cls);
    m_veil.caster_handle = Some(rad_h);
    m_veil.ability_handle = Some(veil_ab);
    demo.modifiers.push(m_veil);

    // Friendly lane creep below 50% HP and Ethereal (Ghost / Decrepify).
    let creep_name = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    let mut creep = NpcSpec::new(50, CLS_CREEP_LANE, TEAM_RADIANT, (150.0, 0.0));
    creep.hp = 200;
    creep.max_hp = 550;
    creep.state64 = S2_ATTACK_IMMUNE;
    creep.unit_name_idx = Some(creep_name);
    demo.npcs.push(creep);

    let creep_h = Handle::new(50, 1).raw();
    let ghost_cls = demo.add_modifier_name("modifier_ghost_state");
    let mut m_ghost = ModSpec::new(creep_h, 1, ghost_cls);
    m_ghost.caster_handle = Some(rad_h);
    demo.modifiers.push(m_ghost);

    let decoded = convert_and_validate(demo.build());
    let view = &decoded.snapshots[0];
    let muerta_id = find_hero(view, Team::Radiant).id;
    let creep_view = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Radiant)
        .expect("lane creep present");
    assert_eq!(
        creep_view.deny(),
        Some(&DenyEligibility::Only(vec![muerta_id])),
        "Ethereal deniable creep must be deniable only by allied Muerta ({muerta_id:?}), got {:?}",
        creep_view.deny()
    );
}

/// DC-051 (refuted by live Dota and `dotaoss_data` `heroes/life_stealer/data.rs:109`,
/// `dotaoss_scenarios/tests/heroes/life_stealer/mod.rs:582-591`): Lifestealer Feast's
/// `creep_deny_percent` is 50 (not 75), so an allied lane creep at 60% HP (330/550) is NOT
/// deniable by Lifestealer and must emit `None`.
#[test]
fn lifestealer_feast_does_not_enable_creep_deny_above_50_pct() {
    let mut demo = SyntheticDemo::new(HERO_LIFE_STEALER, HERO_ANTIMAGE);
    demo.give_rad_ability(30, "life_stealer_feast", 4);

    let creep_name = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    let mut creep = NpcSpec::new(50, CLS_CREEP_LANE, TEAM_RADIANT, (150.0, 0.0));
    creep.hp = 330; // 60% of 550: above Feast's 50% creep_deny_percent threshold.
    creep.max_hp = 550;
    creep.unit_name_idx = Some(creep_name);
    demo.npcs.push(creep);

    let decoded = convert_and_validate(demo.build());
    let view = &decoded.snapshots[0];
    let creep_view = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Radiant)
        .expect("lane creep present");
    assert_eq!(
        creep_view.deny(),
        None,
        "60%-HP allied lane creep must not be deniable when Feast creep_deny_percent is 50, got {:?}",
        creep_view.deny()
    );
}

/// DC-052: A deniable allied Tower (<10% HP) must not emit `DenyEligibility::AnyAlly` while an
/// allied Muerta is in Pierce the Veil (which forbids attacking structures).
#[test]
fn deniable_tower_excludes_muerta_under_pierce_the_veil() {
    let mut demo = SyntheticDemo::new(HERO_MUERTA, HERO_ANTIMAGE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let veil_ab = demo.give_rad_ability(30, "muerta_pierce_the_veil", 1);
    let veil_cls = demo.add_modifier_name("modifier_muerta_pierce_the_veil_buff");
    let mut m_veil = ModSpec::new(rad_h, 0, veil_cls);
    m_veil.caster_handle = Some(rad_h);
    m_veil.ability_handle = Some(veil_ab);
    demo.modifiers.push(m_veil);

    let tower_name = demo.add_unit_name("npc_dota_goodguys_tower1_mid");
    let mut tower = NpcSpec::new(50, CLS_TOWER, TEAM_RADIANT, (-1500.0, -1400.0));
    tower.hp = 90; // 5% of 1800 (< 10% deny threshold).
    tower.max_hp = 1800;
    tower.unit_name_idx = Some(tower_name);
    demo.npcs.push(tower);

    let decoded = convert_and_validate(demo.build());
    let tower_view = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Radiant)
        .expect("Radiant tower present");
    // Muerta is the sole Radiant hero and cannot attack structures while under Pierce the Veil.
    assert_ne!(
        tower_view.deny(),
        Some(&DenyEligibility::AnyAlly),
        "deniable tower must not emit AnyAlly when allied Muerta is blocked by Pierce the Veil"
    );
}

/// DC-053: `LootView::charges` must preserve `Some(0)` for empty chargeable ground items (such as
/// an empty Bottle or Magic Wand), matching `dotaoss_world::World::project_loot`.
#[test]
fn empty_chargeable_ground_item_preserves_zero_charges() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_VISAGE);
    let bottle_name = demo.add_entity_name("item_bottle");
    let mut bottle = ItemSpec::new(40, bottle_name, 0);
    bottle.current_charges = 0;
    demo.items.push(bottle);
    demo.ground_items.push(GroundItemSpec {
        idx: 50,
        pos: (100.0, 100.0),
        item_handle: Handle::new(40, 1).raw(),
    });

    let decoded = convert_and_validate(demo.build());
    let loot = decoded.snapshots[0]
        .loot
        .iter()
        .find(|l| l.item == ItemId::BOTTLE)
        .expect("ground bottle present");
    assert_eq!(
        loot.charges,
        Some(0),
        "empty Bottle on the ground should report charges = Some(0), got {:?}",
        loot.charges
    );
}

#[test]
fn ground_single_use_consumables_report_one_charge_while_empty_wand_and_bottle_report_zero() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_VISAGE);

    let cases = [
        (40u32, 50u32, "item_branches", (100.0, 100.0)),
        (41u32, 51u32, "item_roshans_banner", (150.0, 100.0)),
        (42u32, 52u32, "item_magic_wand", (200.0, 100.0)),
        (43u32, 53u32, "item_bottle", (250.0, 100.0)),
        (44u32, 54u32, "item_blink", (300.0, 100.0)),
    ];
    for (item_idx, ground_idx, name, pos) in cases {
        let name_idx = demo.add_entity_name(name);
        let mut item = ItemSpec::new(item_idx, name_idx, 0);
        item.current_charges = 0;
        demo.items.push(item);
        demo.ground_items.push(GroundItemSpec {
            idx: ground_idx,
            pos,
            item_handle: Handle::new(item_idx, 1).raw(),
        });
    }

    let decoded = convert_and_validate(demo.build());
    let loot = &decoded.snapshots[0].loot;
    let charges_of = |id: ItemId| {
        loot.iter()
            .find(|l| l.item == id)
            .unwrap_or_else(|| panic!("ground item {id:?} missing from loot"))
            .charges
    };

    assert_eq!(
        charges_of(ItemId::IRON_BRANCH),
        Some(1),
        "ground Iron Branch with m_iCurrentCharges=0 must report synthetic single charge Some(1)"
    );
    assert_eq!(
        charges_of(ItemId::ROSHANS_BANNER),
        Some(1),
        "ground Roshan's Banner with m_iCurrentCharges=0 must report synthetic single charge Some(1)"
    );
    assert_eq!(
        charges_of(ItemId::MAGIC_WAND),
        Some(0),
        "empty ground Magic Wand must report Some(0)"
    );
    assert_eq!(
        charges_of(ItemId::BOTTLE),
        Some(0),
        "empty ground Bottle must report Some(0)"
    );
    assert_eq!(
        charges_of(ItemId::BLINK_DAGGER),
        None,
        "non-chargeable ground Blink Dagger must report None"
    );
}

/// DC-054: Dragon Knight's Elder Dragon Form adds `bonus_ability_cast_range` (`+350`) to
/// non-attack abilities (such as Dragon Tail `150 -> 500` and Breathe Fire `1000 -> 1350`).
#[test]
fn dragon_knight_elder_dragon_form_extends_ability_cast_range() {
    let mut demo = SyntheticDemo::new(HERO_DRAGON_KNIGHT, HERO_ANTIMAGE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    demo.give_rad_ability(30, "dragon_knight_dragon_tail", 4);
    let edf_ab = demo.give_rad_ability(31, "dragon_knight_elder_dragon_form", 3);
    let edf_cls = demo.add_modifier_name("modifier_dragon_knight_dragon_form");
    let mut m = ModSpec::new(rad_h, 0, edf_cls);
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(edf_ab);
    m.ability_level = 3;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let dk = find_hero(&decoded.snapshots[0], Team::Radiant);
    let tail = dk
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::DRAGON_TAIL)
        .expect("dragon tail present");
    // Base 150 + Elder Dragon Form bonus_ability_cast_range 350 = 500.
    assert_eq!(
        tail.range(),
        Some(500),
        "Dragon Tail in Elder Dragon Form should have 500 cast range (150 + 350), got {:?}",
        tail.range()
    );
}

/// DC-055: Aghanim's Scepter raises `max_level` on Dragon Knight's Elder Dragon Form and
/// Brewmaster's Primal Split (`base_max + 1 = 4`) while keeping Source 2's reported `m_iLevel`
/// (which already includes the Scepter +1 rank) without double-counting, and computes `learnable`
/// from `paid_level = level - scepter_bonus` so rank 2 paid (server level 3) stays learnable at
/// hero level 18.
#[test]
fn dragon_knight_scepter_raises_elder_dragon_form_level_and_max_level() {
    let run = |server_level: i32, with_scepter: bool| {
        let mut demo = SyntheticDemo::new(HERO_DRAGON_KNIGHT, HERO_ANTIMAGE);
        demo.rad_hero.level = 18;
        demo.rad_hero.ability_points = 1;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        demo.give_rad_ability(30, "dragon_knight_elder_dragon_form", server_level);
        if with_scepter {
            let scep_item = demo.give_rad_item(40, 0, "item_ultimate_scepter");
            let scep_cls = demo.add_modifier_name("modifier_item_ultimate_scepter");
            let mut m = ModSpec::new(rad_h, 0, scep_cls);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(scep_item);
            m.duration = -1.0;
            demo.modifiers.push(m);
        }

        let decoded = convert_and_validate(demo.build());
        let dk = find_hero(&decoded.snapshots[0], Team::Radiant);
        let edf = dk
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::ELDER_DRAGON_FORM)
            .expect("elder dragon form present");
        (edf.level, edf.max_level, edf.learnable())
    };

    // Without Scepter: rank 3 of 3 is maxed (not learnable).
    assert_eq!(run(3, false), (Some(3), 3, Some(false)));
    // With Scepter and 3 paid ranks (server reports m_iLevel = 4): 4/4, not learnable.
    assert_eq!(
        run(4, true),
        (Some(4), 4, Some(false)),
        "Scepter with server level 4 (3 paid + 1 Scepter) must report (4, 4, learnable=false)"
    );
    // With Scepter and 2 paid ranks (server reports m_iLevel = 3): 3/4 (not double-counted to 4/4!)
    // and still learnable at hero level 18.
    assert_eq!(
        run(3, true),
        (Some(3), 4, Some(true)),
        "Scepter with server level 3 (2 paid + 1 Scepter) must report (3, 4, learnable=true) without double-counting"
    );
}

/// DC-056: Outworld Destroyer's Arcane Orb cast range tracks the hero's live `attack_range`
/// (including Dragon Lance `+140` attack range), not static base `450`.
#[test]
fn outworld_destroyer_arcane_orb_range_tracks_attack_range() {
    let mut demo = SyntheticDemo::new(HERO_OBSIDIAN_DESTROYER, HERO_ANTIMAGE);
    demo.rad_hero.attack_range = Some(450);
    demo.give_rad_ability(30, "obsidian_destroyer_arcane_orb", 4);
    demo.give_rad_item(40, 0, "item_dragon_lance");

    let decoded = convert_and_validate(demo.build());
    let od = find_hero(&decoded.snapshots[0], Team::Radiant);
    let orb = od
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::ARCANE_ORB)
        .expect("arcane orb present");
    let expected = od.attack_range.to_int();
    assert_eq!(
        orb.range(),
        Some(expected),
        "Arcane Orb range should match OD's attack_range ({expected} with Dragon Lance), got {:?}",
        orb.range()
    );
}

#[test]
fn dead_hero_kit_preserves_dynamic_attack_and_ebb_and_flow_cast_ranges() {
    // 1. Dead Outworld Destroyer with Dragon Lance retains dynamic Arcane Orb range.
    {
        let mut demo = SyntheticDemo::new(HERO_OBSIDIAN_DESTROYER, HERO_ANTIMAGE);
        demo.rad_hero.attack_range = Some(450);
        demo.give_rad_ability(30, "obsidian_destroyer_arcane_orb", 4);
        demo.give_rad_item(40, 0, "item_dragon_lance");
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3030,
            ops: vec![DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
            )],
            msgs: vec![],
        });
        let decoded = convert_and_validate(demo.build());
        let alive_range = find_hero(&decoded.snapshots[0], Team::Radiant)
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::ARCANE_ORB)
            .and_then(|a| a.range());
        let dead_range = decoded.snapshots[1]
            .players
            .iter()
            .find(|p| p.slot == dotaoss_proto::SlotId::of::<0>())
            .and_then(|p| p.kit())
            .and_then(|kit| kit.abilities.iter().find(|a| a.id == AbilityId::ARCANE_ORB))
            .and_then(|a| a.range());
        assert_eq!(
            dead_range, alive_range,
            "dead OD PlayerView::kit Arcane Orb range must match living range ({alive_range:?}), got {dead_range:?}"
        );
    }

    // 2. Dead Morphling retains Ebb and Flow strength cast-range bonus on Waveform.
    {
        let mut demo = SyntheticDemo::new(HERO_MORPHLING, HERO_ANTIMAGE);
        demo.rad_hero.strength = 100.0;
        demo.give_rad_ability(30, "morphling_waveform", 4);
        demo.give_rad_ability(31, "morphling_ebb_and_flow", 1);
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3030,
            ops: vec![DeltaEnt::Update(
                demo.rad_hero.idx,
                vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
            )],
            msgs: vec![],
        });
        let decoded = convert_and_validate(demo.build());
        let alive_range = find_hero(&decoded.snapshots[0], Team::Radiant)
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::WAVEFORM)
            .and_then(|a| a.range());
        let dead_range = decoded.snapshots[1]
            .players
            .iter()
            .find(|p| p.slot == dotaoss_proto::SlotId::of::<0>())
            .and_then(|p| p.kit())
            .and_then(|kit| kit.abilities.iter().find(|a| a.id == AbilityId::WAVEFORM))
            .and_then(|a| a.range());
        assert_eq!(
            dead_range, alive_range,
            "dead Morphling PlayerView::kit Waveform range must retain Ebb and Flow bonus ({alive_range:?}), got {dead_range:?}"
        );
    }
}

/// DC-057: `opposing_ability_bar` omits `BarRule::WhileCompanionReady` sub-abilities (such as
/// `ICE_BLAST_RELEASE`, `KUNKKA_RETURN`, `CONVERGE`, `NIGHTMARE_END`), leaking hidden companion
/// readiness (e.g., an Ice Blast tracer flying in fog) onto the enemy's `WorldView`.
#[test]
fn opposing_ability_bar_redacts_companion_ready_sub_abilities_from_enemy_view() {
    let mut demo = SyntheticDemo::new(HERO_ANCIENT_APPARITION, HERO_ANTIMAGE);
    // Ancient Apparition has launched Ice Blast: ICE_BLAST is hidden, ICE_BLAST_RELEASE is shown.
    demo.give_rad_hidden_ability(30, "ancient_apparition_ice_blast", 1);
    demo.give_rad_ability(31, "ancient_apparition_ice_blast_release", 1);

    let decoded = convert_and_validate(demo.build());
    let own_aa = find_hero(&decoded.rad_views[0], Team::Radiant);
    assert!(
        own_aa
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::ICE_BLAST_RELEASE),
        "sanity: Radiant's own view shows ICE_BLAST_RELEASE while Ice Blast is in flight"
    );
    let enemy_aa = find_hero(&decoded.dire_views[0], Team::Radiant);
    assert!(
        !enemy_aa
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::ICE_BLAST_RELEASE),
        "Dire's enemy view must not see Radiant AA's private ICE_BLAST_RELEASE companion button: {:?}",
        enemy_aa.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );
}

/// DC-058: Tidehunter's Leviathan's Catch fish is networked in Source 2 as a `CDOTA_Item_Physical`
/// holding `CDOTA_Item_Tidehunter_Fish`, whereas `dotaoss_world` projects it as a destructible
/// `UnitKind::Ward` unit; the converter silently drops it from both `units` and `loot`.
#[test]
fn tidehunter_leviathans_catch_fish_projected_as_destructible_ward_unit() {
    let mut demo = SyntheticDemo::new(HERO_TIDEHUNTER, HERO_ANTIMAGE);
    let fish_name = demo.add_entity_name("item_tidehunter_fish");
    demo.fish_items.push((40, fish_name));
    demo.ground_items.push(GroundItemSpec {
        idx: 50,
        pos: (250.0, 250.0),
        item_handle: Handle::new(40, 1).raw(),
    });

    let decoded = convert_and_validate(demo.build());
    let view = &decoded.snapshots[0];
    let has_fish_unit = view
        .units
        .iter()
        .any(|u| matches!(u.kind, UnitKind::Ward | UnitKind::WardCombat) && u.max_hp == 1);
    assert!(
        has_fish_unit,
        "Tidehunter's Leviathan's Catch fish should be projected as a 1-hit Ward unit, got units={:?}, loot={:?}",
        view.units
            .iter()
            .map(|u| (u.id, u.kind, u.max_hp))
            .collect::<Vec<_>>(),
        view.loot
    );
}
