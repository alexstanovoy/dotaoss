//! converter RED parity tests (allied Fate's Edict under Debuff Immunity, Haste Rune slow
//! behavior above 550 MS, Morphling morphed into Katana-stance Kez stance effect, Rubick stolen
//! Invoker Alacrity scaling, attack order aggro on ground runes, displaced cancelled nearby TP,
//! Crella's Crozier ethereal status flags, Kez Shodo Sai Parry Cancel HUD swap, overlapping
//! non-stacking aura deduplication, and deleted neutral caster debuff immunity).

use crate::support::{
    AbilitySpec, CLS_CREEP_NEUTRAL, CLS_TOWER, DOTA_UM_SPECTATOR_UNIT_ORDERS, DeltaEnt, ExtraTick,
    HERO_ANTIMAGE, HERO_BLOODSEEKER, HERO_CRYSTAL_MAIDEN, HERO_INVOKER, HERO_KEZ, HERO_LINA,
    HERO_MORPHLING, HERO_RUBICK, HERO_VENOMANCER, HeroClass, HeroSpec, ItemSpec, ModSpec, NpcSpec,
    ST_ACTIVE_MODIFIERS, SVC_UPDATE_STRING_TABLE, SyntheticDemo, TEAM_NEUTRAL, TEAM_RADIANT, Val,
    convert_and_validate, encode_modifier_removed, encode_order_attack_target, s2_pos,
    update_string_table,
};
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, AttackTarget, EffectId, EventKind, Fixed, HeroId, Order, RecordedOrder, StatusFlags,
    UnitView, WorldView,
};

const HERO_ORACLE: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Oracle",
    valve_id: 111,
};

const UNIT_STATE_ATTACK_IMMUNE: u64 = 1u64 << 2;
const UNIT_STATE_DEBUFF_IMMUNE: u64 = 1u64 << 56;

fn s2_move_fields(x: f32, y: f32) -> Vec<(&'static [u16], Val)> {
    let (cx, cy, vx, vy) = s2_pos(x, y);
    vec![
        (&[0, 0], Val::U32(cx)),
        (&[0, 1], Val::U32(cy)),
        (&[0, 2], Val::F32(vx)),
        (&[0, 3], Val::F32(vy)),
    ]
}

fn find_hero(snapshots: &[WorldView], idx: usize, hero: HeroId) -> &UnitView {
    snapshots[idx]
        .units
        .iter()
        .find(|u| u.hero == Some(hero))
        .unwrap_or_else(|| panic!("hero {hero:?} missing in snapshot {idx}"))
}

// ============================================================================
// DC-408: Allied Oracle Fate's Edict grants +100% magic resistance through Debuff Immunity
// ============================================================================

/// `dotaoss_core/src/heroes/oracle/definition.rs` marks `ORACLE_FATES_EDICT` with
/// `dynamic_allegiance: true` and `ImmunityPolicy::HeldOff`, granting `+100%` magic resistance
/// when cast on an allied hero even while the ally is Debuff Immune (BKB).
/// `derived_stats/scripted_modifiers.rs:411` (`held_back`) returns `true` for
/// `ImmunityPolicy::HeldOff` whenever `context.debuff_immune` is true without checking
/// `modifier.caster_team_is_enemy`, stripping Fate's Edict's `+100%` magic resistance on a
/// Debuff Immune ally.
#[test]
#[ignore = "pv3 RED: scripted_modifiers::held_back omits caster_team_is_enemy for ImmunityPolicy::HeldOff, stripping allied Oracle Fate's Edict magic resistance on a Debuff Immune ally"]
fn allied_oracle_fates_edict_grants_magic_resist_through_debuff_immunity() {
    let build_mr = |debuff_immune: bool| {
        let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
        let oracle_cls = demo.register_hero_class(HERO_ORACLE);
        let oracle = HeroSpec::new(12, oracle_cls, TEAM_RADIANT, 2);
        demo.extra_heroes.push(oracle);

        let am_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let oracle_h = Handle::new(12, 1).raw();
        let edict_cls = demo.add_modifier_name("modifier_oracle_fates_edict");
        let mut edict = ModSpec::new(am_h, 0, edict_cls);
        edict.caster_handle = Some(oracle_h);
        edict.ability_level = 1;
        edict.duration = 4.0;
        demo.modifiers.push(edict);

        if debuff_immune {
            demo.rad_hero.state64 = UNIT_STATE_DEBUFF_IMMUNE;
            let bkb_cls = demo.add_modifier_name("modifier_black_king_bar_immune");
            let mut bkb = ModSpec::new(am_h, 1, bkb_cls);
            bkb.caster_handle = Some(am_h);
            bkb.duration = 6.0;
            demo.modifiers.push(bkb);
        }

        let decoded = convert_and_validate(demo.build());
        let am = find_hero(&decoded.snapshots, 0, HeroId::ANTIMAGE);
        assert!(
            am.effects
                .iter()
                .any(|e| e.id == EffectId::ORACLE_FATES_EDICT),
            "sanity control: Anti-Mage must wear EffectId::ORACLE_FATES_EDICT"
        );
        if debuff_immune {
            assert_ne!(
                am.statuses.bits & StatusFlags::DEBUFF_IMMUNE,
                0,
                "sanity control: Anti-Mage must have StatusFlags::DEBUFF_IMMUNE"
            );
        }
        am.magic_resist
    };

    let mr_without_bkb = build_mr(false);
    assert_eq!(
        mr_without_bkb,
        Fixed::ONE,
        "sanity control: allied Fate's Edict without BKB must grant 100% magic resistance"
    );

    let mr_with_bkb = build_mr(true);
    assert_eq!(
        mr_with_bkb,
        Fixed::ONE,
        "allied Fate's Edict must preserve 100% magic resistance on a Debuff Immune ally, got {mr_with_bkb:?}"
    );
}

// ============================================================================
// DC-409: Haste Rune enforces 550 MS floor without granting unslowable above 550 MS
// ============================================================================

/// `dotaoss_world/src/game/systems/rune.rs` applies `ModifierKind::RuneHaste` with only a 550 MS
/// floor (`min_pace_floor = 550`, NOT `ModFlags::UNSLOWABLE`), unlike Centaur Stampede.
/// On an unbounded-speed hero (such as Bloodseeker with Thirst above 550 MS), an enemy percentage
/// slow reduces speed down toward the 550 floor.
/// `derived_stats/scripted_modifiers.rs:1254` shares the `"modifier_centaur_stampede"` arm for
/// `"modifier_rune_haste"` and sets `self.unslowable = true`, completely ignoring enemy slows.
#[test]
#[ignore = "pv3 RED: scripted_modifiers sets unslowable=true on modifier_rune_haste, ignoring enemy percentage slows above the 550 MS haste floor on unbounded-speed heroes"]
fn haste_rune_does_not_block_slows_above_haste_floor_on_unbounded_hero() {
    let build_ms = |with_enemy_slow: bool| {
        let mut demo = SyntheticDemo::new(HERO_BLOODSEEKER, HERO_VENOMANCER);
        let bs_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let veno_h = Handle::new(demo.dire_hero.idx, 1).raw();

        let thirst_name = demo.add_entity_name("bloodseeker_thirst");
        demo.abilities.push(AbilitySpec::new(40, thirst_name, 4));
        demo.rad_hero.abilities.push(Handle::new(40, 1).raw());

        // Thirst level 4 with 200 stacks => +96% MS + unbounded (~588 MS on 300 base MS).
        let thirst_cls = demo.add_modifier_name("modifier_bloodseeker_thirst");
        let mut thirst = ModSpec::new(bs_h, 0, thirst_cls);
        thirst.caster_handle = Some(bs_h);
        thirst.ability_handle = Some(Handle::new(40, 1).raw());
        thirst.ability_level = 4;
        thirst.stack_count = 200;
        thirst.duration = -1.0;
        demo.modifiers.push(thirst);

        let haste_cls = demo.add_modifier_name("modifier_rune_haste");
        let mut haste = ModSpec::new(bs_h, 1, haste_cls);
        haste.caster_handle = Some(bs_h);
        haste.duration = 22.0;
        demo.modifiers.push(haste);

        if with_enemy_slow {
            // Venomous Gale level 1: -50% MS slow at t=0, bringing +96% down to +46% (438 -> 550 floor).
            let gale_cls = demo.add_modifier_name("modifier_venomancer_venomous_gale");
            let mut gale = ModSpec::new(bs_h, 2, gale_cls);
            gale.caster_handle = Some(veno_h);
            gale.ability_level = 1;
            gale.creation_time = 100.0;
            gale.duration = 15.0;
            demo.modifiers.push(gale);
        }

        let decoded = convert_and_validate(demo.build());
        let bs = find_hero(&decoded.snapshots, 0, HeroId::BLOODSEEKER);
        assert!(
            bs.effects.iter().any(|e| e.id == EffectId::RUNE_HASTE),
            "sanity control: Bloodseeker must wear EffectId::RUNE_HASTE"
        );
        bs.move_speed
    };

    let ms_unslowed = build_ms(false);
    assert!(
        ms_unslowed > Fixed::from_int(550),
        "sanity control: Bloodseeker with Thirst + Haste must exceed 550 MS, got {ms_unslowed:?}"
    );

    let ms_slowed = build_ms(true);
    assert_eq!(
        ms_slowed,
        Fixed::from_int(550),
        "Haste Rune must not block enemy slow above 550 MS floor (expected 550, unslowed was {ms_unslowed:?}, got {ms_slowed:?})"
    );
}

// ============================================================================
// DC-410: Morphling morphed into Katana-stance Kez omits spurious KEZ_SAI_STANCE
// ============================================================================

/// `dotaoss_world/src/game/systems/kez.rs:193` (`adopt_kez_stance`) grants `EffectId::KEZ_SAI_STANCE`
/// only in Sai stance and omits it when Morphling is morphed into Katana-stance Kez.
/// `convert/tick_passes.rs:1681` strips `EffectId::KEZ_SAI_STANCE` when `!fights_with_sai` and
/// `modifier_kez_katana` is active ONLY if `hero_opt == Some(HeroId::KEZ)`, leaving a spurious
/// `EffectId::KEZ_SAI_STANCE` on `HeroId::MORPHLING`.
#[test]
#[ignore = "pv3 RED: tick_passes gates Katana stance suppression of EffectId::KEZ_SAI_STANCE on hero_opt == Some(HeroId::KEZ), leaving spurious KEZ_SAI_STANCE on Morphling morphed into Katana Kez"]
fn morphling_morphed_into_katana_kez_omits_kez_sai_stance_effect() {
    let mut demo = SyntheticDemo::new(HERO_MORPHLING, HERO_KEZ);
    let morph_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let kez_h = Handle::new(demo.dire_hero.idx, 1).raw();

    let n_echo = demo.add_entity_name("kez_echo_slash");
    let n_claw = demo.add_entity_name("kez_grappling_claw");
    let n_katana = demo.add_entity_name("kez_kazurai_katana");
    let n_switch = demo.add_entity_name("kez_switch_weapons");
    let n_raptor = demo.add_entity_name("kez_raptor_dance");
    let n_rep = demo.add_entity_name("morphling_morph_replicate");

    // Replicated Katana-stance abilities on Morphling.
    for (idx, name_idx) in [(40, n_echo), (41, n_claw), (42, n_katana)] {
        let mut ab = AbilitySpec::new(idx, name_idx, 1);
        ab.replicated = true;
        demo.abilities.push(ab);
        demo.rad_hero.abilities.push(Handle::new(idx, 1).raw());
    }
    demo.abilities.push(AbilitySpec::new(43, n_rep, 1));
    demo.rad_hero.abilities.push(Handle::new(43, 1).raw());

    // Control: native Katana-stance Kez on Dire.
    for (idx, name_idx) in [
        (50, n_echo),
        (51, n_claw),
        (52, n_katana),
        (53, n_switch),
        (54, n_raptor),
    ] {
        demo.abilities.push(AbilitySpec::new(idx, name_idx, 1));
        demo.dire_hero.abilities.push(Handle::new(idx, 1).raw());
    }

    // Both Katana and Sai weapon passive modifiers lie on Kez and morphed Morphling in Source 2.
    let katana_cls = demo.add_modifier_name("modifier_kez_katana");
    let sai_cls = demo.add_modifier_name("modifier_kez_sai");
    for (parent, base_idx) in [(morph_h, 0), (kez_h, 10)] {
        let mut mk = ModSpec::new(parent, base_idx, katana_cls);
        mk.caster_handle = Some(parent);
        mk.duration = -1.0;
        demo.modifiers.push(mk);
        let mut ms = ModSpec::new(parent, base_idx + 1, sai_cls);
        ms.caster_handle = Some(parent);
        ms.duration = -1.0;
        demo.modifiers.push(ms);
    }

    let decoded = convert_and_validate(demo.build());
    let kez = find_hero(&decoded.snapshots, 0, HeroId::KEZ);
    let morph = find_hero(&decoded.snapshots, 0, HeroId::MORPHLING);

    assert!(
        !kez.effects.iter().any(|e| e.id == EffectId::KEZ_SAI_STANCE),
        "sanity control: native Katana-stance Kez must omit EffectId::KEZ_SAI_STANCE"
    );
    assert!(
        morph
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::ECHO_SLASH),
        "sanity control: morphed Morphling must carry replicated Katana ability ECHO_SLASH, got {:?}",
        morph.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );
    assert!(
        !morph
            .effects
            .iter()
            .any(|e| e.id == EffectId::KEZ_SAI_STANCE),
        "Morphling morphed into Katana-stance Kez must not retain spurious EffectId::KEZ_SAI_STANCE"
    );
}

// ============================================================================
// DC-411: Rubick stolen Invoker Alacrity scales attack speed by stolen level
// ============================================================================

/// `dotaoss_world/src/game/systems/invoker.rs` evaluates stolen Invoker spells on Rubick using
/// the donor's orb level (carried on `modifier_invoker_alacrity.ability_level` in Source 2).
/// `convert/tick_passes.rs:2522` computes `orb_levels` by scanning `modifier.caster_handle`
/// (Rubick) for `modifier_invoker_{quas,wex,exort}_intrinsic`, returning `Some([0, 0, 0])` for
/// Rubick; `scripted_modifiers.rs:799` then overrides `at = rank - 1` with `levels[orb].max(1) - 1 = 0`,
/// clamping Rubick's stolen Alacrity attack speed to Wex level 1 (+10) instead of level 7 (+82).
#[test]
#[ignore = "pv3 RED: tick_passes returns orb_levels=Some([0,0,0]) for Rubick stolen Invoker spells, clamping Alacrity attack speed bonus to level 1 (+10) instead of level 7 (+82)"]
fn rubick_stolen_invoker_alacrity_scales_attack_speed_by_ability_level() {
    let build_as = |with_alacrity: bool| {
        let mut demo = SyntheticDemo::new(HERO_RUBICK, HERO_INVOKER);
        let rubick_h = Handle::new(demo.rad_hero.idx, 1).raw();

        if with_alacrity {
            let n_alac = demo.add_entity_name("invoker_alacrity");
            let mut alac_ab = AbilitySpec::new(40, n_alac, 7);
            alac_ab.stolen = true;
            demo.abilities.push(alac_ab);
            demo.rad_hero.abilities.push(Handle::new(40, 1).raw());

            let alac_cls = demo.add_modifier_name("modifier_invoker_alacrity");
            let mut alac = ModSpec::new(rubick_h, 0, alac_cls);
            alac.caster_handle = Some(rubick_h);
            alac.ability_handle = Some(Handle::new(40, 1).raw());
            alac.ability_level = 7;
            alac.duration = 9.0;
            demo.modifiers.push(alac);
        }

        let decoded = convert_and_validate(demo.build());
        let rubick = find_hero(&decoded.snapshots, 0, HeroId::RUBICK);
        if with_alacrity {
            assert!(
                rubick.effects.iter().any(|e| e.id == EffectId::ALACRITY),
                "sanity control: Rubick must wear EffectId::ALACRITY"
            );
        }
        rubick.attack_speed
    };

    let base_as = build_as(false);
    let buffed_as = build_as(true);
    let bonus = buffed_as - base_as;
    assert!(
        bonus > Fixed::ZERO,
        "sanity control: stolen Alacrity must increase Rubick attack_speed (base={base_as}, buffed={buffed_as})"
    );
    // `INVOKER_ALACRITY_V.bonus_attack_speed` = [10, 22, 34, 46, 58, 70, 82, 94, 106].
    assert_eq!(
        bonus,
        Fixed::from_int(82),
        "level-7 stolen Invoker Alacrity must grant +82 attack speed, got +{bonus}"
    );
}

// ============================================================================
// DC-412: Attack order on a ground rune preserves AggroView::target
// ============================================================================

/// In Dota 2 and `dotaoss_world`, heroes can attack-deny a ground rune (`CDOTA_Item_Rune`).
/// `convert/aggro.rs:442` (`attackable`) only checks `view.unit(target)` and `view.loot`,
/// omitting `view.runes`, so `AggroTracker::forget` immediately wipes `Order::Attack` targeting a
/// ground rune and drops `AggroView::target`.
#[test]
#[ignore = "pv3 RED: aggro::attackable omits WorldView::runes, wiping AggroView::target immediately after an attack order targets a ground rune"]
fn attack_order_on_ground_rune_preserves_aggro_target() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (5000.0, 5000.0);
    demo.runes.push((60, (300.0, 0.0), 0));

    let attack_rune = encode_order_attack_target(5, demo.rad_hero.idx as i32, 60);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, attack_rune)],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(decoded.snapshots.len() >= 2, "expected post-order snapshot");
    let snap = &decoded.snapshots[1];
    let lina = find_hero(&decoded.snapshots, 1, HeroId::LINA);
    let rune = snap
        .runes
        .iter()
        .find(|r| r.id.index() == 60)
        .expect("sanity control: ground rune must be projected in WorldView::runes");

    let saw_order = decoded.orders.iter().any(|so| {
        matches!(
            so.order,
            RecordedOrder::Unit {
                order: Order::Attack {
                    target: AttackTarget::Unit(t),
                },
                ..
            } if t == rune.id
        )
    });
    assert!(
        saw_order,
        "sanity control: Order::Attack targeting rune {} must be recorded",
        rune.id.index()
    );

    let lina_aggro =
        snap.aggro.iter().find(|a| a.unit == lina.id).expect(
            "Lina must retain an AggroView entry after issuing Order::Attack on a ground rune",
        );
    assert_eq!(
        lina_aggro.target,
        Some(rune.id),
        "AggroView::target must preserve the attacked ground rune entity, got {lina_aggro:?}"
    );
}

// ============================================================================
// DC-413: Displaced early-cancelled nearby TP does not emit EventKind::Teleported { landed: true }
// ============================================================================

/// `convert.rs:4875` (`diff_teleports`) decides `landed` solely from
/// `!pos.within(before, 32) && pos.within(prev.view.destination, 800)` without checking
/// `prev.view.ticks_left`. A hero channeling TP to a nearby tower (`< 800` units away) who is
/// displaced `> 32` units (e.g. Force Staff / Hook / Swap) with `> 75` ticks left while
/// cancelling the TP is falsely reported as `EventKind::Teleported { landed: true }`.
#[test]
#[ignore = "pv3 RED: diff_teleports ignores prev.view.ticks_left, reporting EventKind::Teleported { landed: true } when a nearby TP is cancelled early while displaced >32 units"]
fn displaced_cancelled_nearby_teleport_does_not_report_landed_true() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (4000.0, 4000.0);

    // Allied Radiant tower 500 units away (< 800u landing radius).
    let tower_idx = 50u32;
    let mut tower = NpcSpec::new(tower_idx, CLS_TOWER, TEAM_RADIANT, (500.0, 0.0));
    tower.hp = 1800;
    tower.max_hp = 1800;
    demo.npcs.push(tower);

    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let tower_h = Handle::new(tower_idx, 1).raw();
    let tp_cls = demo.add_modifier_name("modifier_teleporting");
    let mut tp = ModSpec::new(rad_h, 0, tp_cls);
    tp.creation_time = 100.0;
    tp.duration = 3.0;
    tp.caster_handle = Some(rad_h);
    tp.v_end = Some((500.0, 0.0, 128.0));
    tp.custom_entity = Some(tower_h);
    demo.modifiers.push(tp);

    // Tick 3004 (~2.87s / ~86 ticks still left!): hero is forcibly displaced 200u east and TP cancels.
    let removed = encode_modifier_removed(rad_h, 0, 1);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            s2_move_fields(200.0, 0.0),
        )],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&removed))]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let active_tp = decoded.snapshots[0]
        .teleports
        .iter()
        .find(|t| t.slot.index() == 0)
        .expect("sanity control: active TeleportView must project on tick 0");
    assert!(
        active_tp.ticks_left.count() >= 75,
        "sanity control: TP must still have >=75 ticks left when cancelled, got {}",
        active_tp.ticks_left.count()
    );

    let landed = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::Teleported { slot, landed } if slot.index() == 0 => Some(landed),
            _ => None,
        })
        .expect("sanity control: removing modifier_teleporting must emit EventKind::Teleported");
    assert!(
        !landed,
        "early-cancelled TP with {} ticks remaining must report landed=false even after a 200u displacement",
        active_tp.ticks_left.count()
    );
}

// ============================================================================
// DC-414: Crella's Crozier active sets StatusFlags::ETHEREAL and DISARMED
// ============================================================================

/// `dotaoss_core/src/data/item_mechanics.rs` (`ITEM_CRELLAS_CROZIER`) grants an ethereal form
/// alongside `EffectId::CRELLAS_CROZIER_ACTIVE`, setting `StatusFlags::ETHEREAL | DISARMED`.
/// `modifiers.rs:584` (`ModFlagTag::Ethereal`) and `convert.rs:6202` (`compute_unit_status_bits`)
/// both omit `modifier_item_crellas_crozier_active` / `EffectId::CRELLAS_CROZIER_ACTIVE`, leaving
/// `StatusFlags::ETHEREAL` and ethereal `StatusFlags::DISARMED` clear even while Source 2 sets
/// `ATTACK_IMMUNE`.
#[test]
#[ignore = "pv3 RED: ModFlagTag::Ethereal and compute_unit_status_bits omit modifier_item_crellas_crozier_active, dropping StatusFlags::ETHEREAL and DISARMED during Crella's Crozier active"]
fn crellas_crozier_active_sets_ethereal_and_disarmed_status_flags() {
    let build_status = |mod_name: &'static str, item_key: &'static str| {
        let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
        demo.rad_hero.state64 = UNIT_STATE_ATTACK_IMMUNE;
        let am_h = Handle::new(demo.rad_hero.idx, 1).raw();

        let item_name = demo.add_entity_name(item_key);
        demo.items.push(ItemSpec::new(40, item_name, 0));
        demo.rad_hero.items.push((0, Handle::new(40, 1).raw()));

        let cls = demo.add_modifier_name(mod_name);
        let mut m = ModSpec::new(am_h, 0, cls);
        m.caster_handle = Some(am_h);
        m.ability_handle = Some(Handle::new(40, 1).raw());
        m.duration = 4.0;
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let am = find_hero(&decoded.snapshots, 0, HeroId::ANTIMAGE);
        (am.statuses.bits, am.effects.clone())
    };

    let (ghost_bits, _) = build_status("modifier_ghost_state", "item_ghost");
    assert_ne!(
        ghost_bits & StatusFlags::ETHEREAL,
        0,
        "sanity control: Ghost Scepter must set StatusFlags::ETHEREAL"
    );
    assert_ne!(
        ghost_bits & StatusFlags::DISARMED,
        0,
        "sanity control: Ghost Scepter must set ethereal StatusFlags::DISARMED"
    );

    let (crozier_bits, crozier_effects) = build_status(
        "modifier_item_crellas_crozier_active",
        "item_crellas_crozier",
    );
    assert!(
        crozier_effects
            .iter()
            .any(|e| e.id == EffectId::CRELLAS_CROZIER_ACTIVE),
        "sanity control: Crella's Crozier must project EffectId::CRELLAS_CROZIER_ACTIVE"
    );
    assert_ne!(
        crozier_bits & StatusFlags::ETHEREAL,
        0,
        "Crella's Crozier active must set StatusFlags::ETHEREAL, got bits=0x{crozier_bits:x}"
    );
    assert_ne!(
        crozier_bits & StatusFlags::DISARMED,
        0,
        "Crella's Crozier active must set ethereal StatusFlags::DISARMED, got bits=0x{crozier_bits:x}"
    );
}

// ============================================================================
// DC-415: Kez active Shodo Sai Parry swaps SHODO_SAI_PARRY_CANCEL onto HUD slot 2
// ============================================================================

/// In `dotaoss_world`, active Shodo Sai Parry replaces HUD slot 2 (`SHODO_SAI`) with
/// `SHODO_SAI_PARRY_CANCEL`.
/// `kit.rs:965` (`should_keep_hero_ability_in_raw_visible`) rejects `SHODO_SAI_PARRY_CANCEL`
/// because `ability_bar::takes_anothers_button` returns `true` and it is not in `KATANA`/`SAI`,
/// routing it into `hidden_sub_entities`. `kit.rs:2338` then strips its view before calling
/// `layout_kez_hud`, which searches only `raw_visible`, so slot 2 never swaps to
/// `SHODO_SAI_PARRY_CANCEL`.
#[test]
#[ignore = "pv3 RED: read_hero_kit routes SHODO_SAI_PARRY_CANCEL into hidden_sub_entities while layout_kez_hud only searches raw_visible, never swapping Parry Cancel onto Kez HUD slot 2"]
fn kez_active_shodo_sai_parry_swaps_parry_cancel_onto_hud_slot_two() {
    let mut demo = SyntheticDemo::new(HERO_KEZ, HERO_LINA);

    let specs = [
        (40, "kez_echo_slash", true),
        (41, "kez_grappling_claw", true),
        (42, "kez_kazurai_katana", true),
        (43, "kez_switch_weapons", false),
        (44, "kez_raptor_dance", true),
        (45, "kez_falcon_rush", false),
        (46, "kez_talon_toss", false),
        (47, "kez_shodo_sai", true),
        (48, "kez_ravens_veil", false),
        (49, "kez_shodo_sai_parry_cancel", false),
    ];
    for (idx, key, hidden) in specs {
        let name_idx = demo.add_entity_name(key);
        let mut ab = AbilitySpec::new(idx, name_idx, 1);
        ab.hidden = hidden;
        demo.abilities.push(ab);
        demo.rad_hero.abilities.push(Handle::new(idx, 1).raw());
    }

    let decoded = convert_and_validate(demo.build());
    let kez = find_hero(&decoded.snapshots, 0, HeroId::KEZ);

    assert_eq!(
        kez.abilities.len(),
        6,
        "sanity control: Kez HUD must project 6 discipline slots"
    );
    assert_eq!(
        kez.abilities[0].id,
        AbilityId::FALCON_RUSH,
        "sanity control: Kez must be in Sai stance (slot 0 = FALCON_RUSH)"
    );
    assert_eq!(
        kez.abilities[3].id,
        AbilityId::SWITCH_DISCIPLINE,
        "sanity control: slot 3 must be SWITCH_DISCIPLINE"
    );
    assert_eq!(
        kez.abilities[2].id,
        AbilityId::SHODO_SAI_PARRY_CANCEL,
        "active Shodo Sai Parry must swap SHODO_SAI_PARRY_CANCEL onto HUD slot 2, got {:?}",
        kez.abilities[2].id
    );
}

// ============================================================================
// DC-416: Overlapping non-stacking aura instances deduplicate on UnitView::effects
// ============================================================================

/// In `dotaoss_world`, `StackPolicy::Replace` auras such as `EffectId::VLADMIR_AURA` appear at
/// most once on `UnitView::effects` even when two allied carriers overlap.
/// `modifiers.rs:2102` (`one_of_each_held_in_parts`) gates `keeps_to_one` deduplication behind
/// `in_parts(effect.id)` (requiring distinct Source 2 `modifier_class` values), emitting duplicate
/// `EffectView` rows whenever two sources apply the same non-stacking aura modifier class.
#[test]
#[ignore = "pv3 RED: one_of_each_held_in_parts gates keeps_to_one deduplication on distinct Source 2 modifier classes, emitting duplicate EffectView rows for overlapping StackPolicy::Replace auras"]
fn overlapping_non_stacking_aura_instances_deduplicate_on_unit_effects() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let ally1_cls = demo.register_hero_class(HERO_CRYSTAL_MAIDEN);
    let ally2_cls = demo.register_hero_class(HERO_RUBICK);
    demo.extra_heroes
        .push(HeroSpec::new(12, ally1_cls, TEAM_RADIANT, 2));
    demo.extra_heroes
        .push(HeroSpec::new(13, ally2_cls, TEAM_RADIANT, 3));

    let am_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let vlad_cls = demo.add_modifier_name("modifier_item_vladmir_aura");
    for (idx, caster) in [(0, 12u32), (1, 13u32)] {
        let mut aura = ModSpec::new(am_h, idx, vlad_cls);
        aura.caster_handle = Some(Handle::new(caster, 1).raw());
        aura.aura = true;
        aura.aura_owner = Some(Handle::new(caster, 1).raw());
        aura.duration = -1.0;
        demo.modifiers.push(aura);
    }

    let decoded = convert_and_validate(demo.build());
    let am = find_hero(&decoded.snapshots, 0, HeroId::ANTIMAGE);
    let vlad_count = am
        .effects
        .iter()
        .filter(|e| e.id == EffectId::VLADMIR_AURA)
        .count();

    assert!(
        vlad_count >= 1,
        "sanity control: Anti-Mage must wear EffectId::VLADMIR_AURA"
    );
    assert_eq!(
        vlad_count, 1,
        "StackPolicy::Replace aura EffectId::VLADMIR_AURA must be deduplicated to 1 EffectView, got {vlad_count}"
    );
}

// ============================================================================
// DC-417: Deleted neutral/summon caster debuff remains blocked by Debuff Immunity
// ============================================================================

/// In `dotaoss_world`, a modifier's hostility is fixed when laid, so killing and despawning the
/// neutral creep, summon, or illusion that applied a non-piercing debuff does not make that
/// debuff suddenly bypass Black King Bar (`StatusFlags::DEBUFF_IMMUNE`).
/// `convert/tick_passes.rs:2549` resolves `caster_team_is_enemy` solely from live entities in
/// `collected.handle_to_team`, flipping it from `true` to `false` the tick the neutral caster is
/// deleted so `scripted_modifiers.rs:645` stops holding off the non-piercing slow through BKB.
#[test]
#[ignore = "pv3 RED: tick_passes resolves caster_team_is_enemy solely from live handle_to_team, flipping it to false once a neutral or summon caster is deleted so its non-piercing slow bypasses Debuff Immunity"]
fn deleted_neutral_caster_debuff_remains_blocked_by_debuff_immunity() {
    let build_demo = |debuff_immune: bool| {
        let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
        let ghost_idx = 50u32;
        let ghost = NpcSpec::new(ghost_idx, CLS_CREEP_NEUTRAL, TEAM_NEUTRAL, (200.0, 0.0));
        demo.npcs.push(ghost);

        let am_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let ghost_h = Handle::new(ghost_idx, 1).raw();

        let frost_cls = demo.add_modifier_name("modifier_ghost_frost_attack_slow");
        let mut frost = ModSpec::new(am_h, 0, frost_cls);
        frost.caster_handle = Some(ghost_h);
        frost.ability_level = 1;
        frost.creation_time = 100.0;
        frost.duration = 5.0;
        demo.modifiers.push(frost);

        if debuff_immune {
            demo.rad_hero.state64 = UNIT_STATE_DEBUFF_IMMUNE;
            let bkb_cls = demo.add_modifier_name("modifier_black_king_bar_immune");
            let mut bkb = ModSpec::new(am_h, 1, bkb_cls);
            bkb.caster_handle = Some(am_h);
            bkb.duration = 6.0;
            demo.modifiers.push(bkb);
        }

        // Tick 3004: the Neutral Ghost is killed and deleted while Frost Attack slow lingers.
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3004,
            ops: vec![DeltaEnt::Delete(ghost_idx)],
            msgs: Vec::new(),
        });

        convert_and_validate(demo.build())
    };

    let without_bkb = build_demo(false);
    let am_slowed = find_hero(&without_bkb.snapshots, 0, HeroId::ANTIMAGE);
    assert!(
        am_slowed.move_speed < Fixed::from_int(315),
        "sanity control: Ghost Frost Attack without BKB must slow Anti-Mage below 315 MS, got {:?}",
        am_slowed.move_speed
    );

    let with_bkb = build_demo(true);
    let am_tick0 = find_hero(&with_bkb.snapshots, 0, HeroId::ANTIMAGE);
    let am_tick1 = find_hero(&with_bkb.snapshots, 1, HeroId::ANTIMAGE);
    assert!(
        am_tick1.effects.iter().any(|e| e.id == EffectId(28)),
        "sanity control: Anti-Mage must still wear Frost Attack slow on tick 1"
    );
    assert_eq!(
        am_tick0.move_speed,
        Fixed::from_int(315),
        "sanity control: while Neutral Ghost is alive, BKB must block Frost Attack slow (got {:?})",
        am_tick0.move_speed
    );
    assert_eq!(
        am_tick1.move_speed,
        Fixed::from_int(315),
        "after Neutral Ghost is deleted, BKB must still block its lingering Frost Attack slow (got {:?})",
        am_tick1.move_speed
    );
}
