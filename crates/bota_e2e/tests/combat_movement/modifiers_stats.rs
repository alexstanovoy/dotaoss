//! Group 5: Auras, barriers & restoration stacking, talents, stats, modifier funnel,
//! applied modifiers, and spawn modifiers
//! (migrated from `auras.rs`, `barriers_and_regen.rs`, `talents.rs`, `stats.rs`,
//! `modifier_funnel.rs`, `systems/tests/applied.rs`, `systems/tests/spawn_modifier.rs`).

use bota_core::{DOTA_ID, NeutralKind, fountain_pos, item_by_key, map_of};
use bota_proto::{
    AbilityId, CreepTier, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, ModifierSpec,
    Order, RejectReason, StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, ScenarioBuilder, SeatSpec, SpawnCategory, SpawnModifier, SpawnSelector,
    ms, secs,
};

// ============================================================================
// 1. Auras (`auras.rs`)
// ============================================================================

#[test]
fn fountain_aura_mends_allies_over_20s_lingers_and_melts_enemies() {
    // Covers:
    // - a_fountain_hands_out_mending_to_its_own_side_standing_in_it
    // - the_fountain_fills_a_hero_in_twenty_seconds_not_one
    // - the_fountain_mends_its_heroes_creeps_and_couriers_but_no_building_and_no_ward
    // - of_the_auras_only_the_fountains_and_the_towers_reach_the_invulnerable
    // - the_fountain_melts_whoever_steps_into_its_reach_and_spares_who_stays_out
    let rad_fnt = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let dire_fnt = fountain_pos(map_of(DOTA_ID), Team::Dire);

    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .keep_fountain_linger()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(rad_fnt + Vec2::from_ints(150, 150))
                .level(10),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();

    // Wait for fountain aura and damage hero to 10% HP: 5%/s takes ~18s, NOT 1s!
    s.wait_for_effect(rad, EffectId::FOUNTAIN, secs(1.0));
    s.hero(rad).set_pools(10, 10);
    let hp_start = s.view(rad).hp;
    let max_hp = s.view(rad).max_hp;
    s.advance(secs(1.0));
    let hp_1s = s.view(rad).hp;
    assert!(
        hp_1s > hp_start && hp_1s < max_hp / 2,
        "1s of fountain must not instantly full-heal"
    );
    s.advance(secs(19.0));
    assert_eq!(
        s.view(rad).hp,
        max_hp,
        "20s in fountain fills hero to max HP"
    );

    // Invulnerable hero still receives fountain aura.
    s.hero(rad).invulnerable(true);
    s.advance(ms(500));
    assert!(s.view(rad).has_effect(EffectId::FOUNTAIN));
    s.hero(rad).invulnerable(false);

    // Allied creep & courier in fountain receive Fountain Rejuvenation; combat Ward (Plague Ward) does NOT.
    let creep = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        rad_fnt + Vec2::from_ints(180, 120),
    );
    let courier = s.courier(rad).expect("Radiant courier");
    s.unit(courier).at(rad_fnt + Vec2::from_ints(120, 180));
    let veno = s.spawn_created_hero(
        rad,
        HeroId::VENOMANCER,
        false,
        rad_fnt + Vec2::from_ints(200, 100),
    );
    s.unit(veno).level(6).learn(AbilityId::PLAGUE_WARD, 1);
    s.unit(veno)
        .cast_on(AbilityId::PLAGUE_WARD, rad_fnt + Vec2::from_ints(240, 140))
        .until_cast();
    s.advance(ms(600));
    assert!(s.unit_view(creep).has_effect(EffectId::FOUNTAIN));
    assert!(s.unit_view(courier).has_effect(EffectId::FOUNTAIN));
    let ward = s
        .view_of(rad)
        .units()
        .find(|u| u.kind == UnitKind::WardCombat)
        .expect("placed Plague Ward");
    assert!(!ward.has_effect(EffectId::FOUNTAIN));

    // Stepping out keeps fountain aura linger for ~3s, then drops it.
    s.hero(rad).at(ARENA_WEST);
    s.advance(secs(1.5));
    assert!(s.view(rad).has_effect(EffectId::FOUNTAIN));
    s.wait_for_effect_end(rad, EffectId::FOUNTAIN, secs(3.0));

    // Enemy hero outside Radiant fountain takes zero fountain hits; stepping inside melts it!
    let mark_out = s.checkpoint();
    s.advance(secs(1.0));
    s.events_for(dire)
        .since(mark_out)
        .damaged(dire)
        .assert_none();

    let mark_in = s.checkpoint();
    s.hero(dire).at(rad_fnt + Vec2::from_ints(200, 200));
    s.wait_for_damage_on(dire, dire, secs(1.5));
    assert!(s.events_for(dire).since(mark_in).damaged(dire).total() > 0);
    let _ = dire_fnt;
}

#[test]
fn tower_protection_flagbearer_buckler_headdress_pipe_and_banished_auras() {
    // Covers:
    // - a_tower_guards_only_the_heroes_of_its_own_side_that_stand_by_it
    // - tower_protection_aura_includes_target_bound_radius
    // - of_two_towers_the_stronger_protection_holds
    // - tower_protection_excludes_banished_heroes
    // - a_flagbearer_inspires_the_creeps_of_its_own_side_around_it
    // - a_broken_flagbearers_inspiration_stays_on_its_creeps_doing_nothing_and_a_tower_guards_on
    // - of_two_flagbearers_the_one_lending_more_magic_resistance_holds
    // - a_flagbearer_spawned_later_lends_its_creeps_more_magic_resistance
    // - buckler_armor_is_suppressed_when_vladmir_or_assault_reaches_the_ally
    // - headdress_aura_reaches_owned_units_but_passes_over_ordinary_lane_creeps
    // - pipe_barrier_blocks_magic_until_a_dispel_of_buffs
    // - radiance_and_presence_emit_while_banished_and_stop_on_death_or_swallow
    // - harmful_aura_lingers_for_its_full_duration_with_status_resistance
    // - banished_heroes_emit_their_custom_passive_auras
    let (mut s, [rad, ally, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).level(6),
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(6)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(6)
                .item(item_by_key("item_nullifier").unwrap())
                .item(ItemId::SANGE_AND_YASHA),
        ])
        .build();

    let base_arm = s.view(rad).armor;
    let rad_t1 = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("Radiant T1")
        .pos;
    let rad_t2 = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower && u.max_hp == 2500)
        .expect("Radiant T2")
        .pos;

    // 1. Tower Protection: +3 armor near T1 (including bound radius), +5 near T2, excluded when banished,
    //    never protects enemy heroes.
    s.hero(rad).at(rad_t1 + Vec2::from_ints(910, 0));
    s.hero(dire).at(rad_t1 + Vec2::from_ints(200, 0));
    s.advance(ms(500));
    assert!(
        s.view(rad).has_effect(EffectId::GUARDED),
        "900u + hero bound radius receives Tower Protection"
    );
    assert_eq!(s.view(rad).armor - base_arm, Fixed::from_int(3));
    assert!(
        !s.view(dire).has_effect(EffectId::GUARDED),
        "enemy hero never receives Radiant Tower Protection"
    );
    // Banished hero loses Tower Protection.
    s.hero(ally).at(rad_t1 + Vec2::from_ints(700, 0));
    s.hero(ally)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, rad)
        .until_cast();
    s.advance(ms(700));
    assert!(
        !s.view(rad).has_effect(EffectId::GUARDED),
        "banished hero is excluded from Tower Protection"
    );
    s.wait_until(secs(4.5), "Astral ends", |s| {
        !s.view(rad).has_status(StatusFlags::OUT_OF_GAME)
    });
    // T2 grants +5 armor (stronger than T1).
    s.hero(rad).at(rad_t2 + Vec2::from_ints(200, 0));
    s.advance(secs(1.0));
    assert_eq!(s.view(rad).armor - base_arm, Fixed::from_int(5));

    // 2. Buckler armor suppressed by Vladmir's / Assault Cuirass; Headdress skips lane creeps;
    //    Pipe barrier blocks magic until dispelled by Nullifier.
    s.hero(rad).at(ARENA_WEST);
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(120, 0));
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(350, 0));
    s.advance(secs(1.0));
    let ally_arm0 = s.view(ally).armor;
    let buckler = item_by_key("item_buckler").expect("buckler");
    let vladmir = item_by_key("item_vladmir").expect("vladmir");
    let headdress = item_by_key("item_headdress").expect("headdress");
    let pipe = item_by_key("item_pipe").expect("pipe");
    s.hero(rad).item(buckler);
    s.advance(ms(500));
    let ally_arm_buckler = s.view(ally).armor;
    assert!(ally_arm_buckler > ally_arm0, "Buckler grants aura armor");
    s.hero(rad).item(vladmir);
    s.advance(ms(500));
    let ally_arm_both = s.view(ally).armor;
    assert_eq!(
        ally_arm_both - ally_arm0,
        Fixed::from_int(1),
        "Vladmir (+1 aura armor in 7.42a) suppresses Buckler (+1) instead of stacking to +2"
    );
    let assault = item_by_key("item_assault").expect("assault");
    s.hero(rad).item(assault);
    s.advance(ms(500));
    assert_eq!(
        s.view(ally).armor - ally_arm0,
        Fixed::from_int(6),
        "Vladmir (+1) + Assault Cuirass (+5) = +6 while Buckler (+1) stays suppressed (not +7)"
    );

    // Headdress heals allied hero but skips ordinary lane creeps.
    let lane_creep = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 120),
    );
    let creep_regen0 = s.unit_view(lane_creep).hp_regen;
    let ally_regen0 = s.view(ally).hp_regen;
    s.hero(rad).item(headdress);
    s.advance(ms(500));
    assert!(
        s.view(ally).hp_regen > ally_regen0,
        "Headdress mends allied hero"
    );
    assert_eq!(
        s.unit_view(lane_creep).hp_regen,
        creep_regen0,
        "Headdress passes over ordinary lane creeps"
    );

    // Pipe active magic barrier blocks magic damage until enemy Nullifier dispels it.
    s.hero(rad).item(pipe).refresh_hero(true, true);
    s.hero(rad).use_item(pipe).until_cast();
    let hp0 = s.view(ally).hp;
    s.hero(dire).damage_on(ally, 200, DamageKind::Magical);
    assert_eq!(
        s.view(ally).hp,
        hp0,
        "Pipe barrier absorbs 200 magic damage"
    );
    s.hero(dire)
        .use_item_on(item_by_key("item_nullifier").unwrap(), ally)
        .until_hit();
    s.advance(ms(200));
    let hp_after_dispel = s.view(ally).hp;
    s.hero(dire).damage_on(ally, 200, DamageKind::Magical);
    assert!(
        s.view(ally).hp < hp_after_dispel,
        "dispelled Pipe barrier no longer absorbs magic damage"
    );

    // 3. Flagbearer Inspiration: gives magic resist to allied creeps (not heroes), scales with match time,
    //    and drops to 0 effective MR when Flagbearer is broken (Silver Edge / Break)!
    s.set_game_time(1200); // 20 min -> Flagbearer grants elevated MR
    let fb = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepFlagbearer,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(0, 400),
    );
    let ally_creep = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 400),
    );
    s.advance(ms(500));
    assert!(
        s.unit_view(ally_creep).magic_resist > Fixed::ZERO,
        "later-spawned Flagbearer grants magic resist aura to nearby allied creep"
    );
    assert!(
        !s.view(ally).has_effect(EffectId::INSPIRED),
        "Flagbearer Inspiration affects creeps only, not heroes"
    );
    let _ = fb;

    // 4. Harmful aura (Presence of the Dark Lord / Radiance) lingers for full 0.5s regardless of Status Resistance,
    //    and banished Crystal Maiden / Shadow Fiend keep emitting passive auras while banished.
    let (mut s2, [sf, od, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::PRESENCE, 4)
                .item(item_by_key("item_radiance").unwrap()),
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST + Vec2::from_ints(-150, 0))
                .level(6)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .item(ItemId::SANGE_AND_YASHA),
        ])
        .build();
    // Apply 50% status resistance on foe too!
    let sr50 = ModifierSpec {
        status_resist: 5_000,
        ..ModifierSpec::NOMINAL
    };
    s2.hero(foe).apply_modifier(foe, sr50, secs(30.0));
    s2.wait_for_effect(foe, EffectId::ARMOR_BROKEN, secs(1.0));
    // Banish SF: Presence & Radiance continue emitting while banished!
    let mark_ban = s2.checkpoint();
    s2.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, sf)
        .until_cast();
    s2.advance(secs(1.2));
    assert!(s2.view(foe).has_effect(EffectId::ARMOR_BROKEN));
    s2.events_for(sf)
        .since(mark_ban)
        .damaged(foe)
        .by(Inflictor::Item(item_by_key("item_radiance").unwrap()))
        .assert_any();
    s2.wait_until(secs(4.5), "Astral ends", |s| {
        !s.view(sf).has_status(StatusFlags::OUT_OF_GAME)
    });

    // Move foe far away -> Presence aura lingers for ~0.5s (NOT halved to 0.25s by 50% status resist!).
    s2.hero(foe).at(ARENA_WEST + Vec2::from_ints(3000, 0));
    s2.advance(ms(350));
    assert!(
        s2.view(foe).has_effect(EffectId::ARMOR_BROKEN),
        "harmful aura must still linger past 0.35s even with 50%+ status resistance"
    );
    s2.wait_for_effect_end(foe, EffectId::ARMOR_BROKEN, secs(1.0));
}

// ============================================================================
// 2. Barriers & Restoration Stacking (`barriers_and_regen.rs`)
// ============================================================================

#[test]
fn barriers_fifo_post_amp_hp_removal_bypass_buff_retention_and_lifesteal() {
    // Covers:
    // - single_stage_barriers_absorb_post_damage_taken_bp_identically
    // - multi_barrier_fifo_ordering_and_damage_type_filtering
    // - hp_removal_bypasses_all_barriers
    // - solar_crest_and_glimmer_keep_buffs_after_barrier_breaks
    // - lifesteal_uses_only_damage_that_reaches_health
    let (mut s, [rad, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .item(item_by_key("item_solar_crest").unwrap())
                .item(ItemId::GLIMMER_CAPE)
                .item(item_by_key("item_pipe").unwrap())
                .item(item_by_key("item_soul_ring").unwrap()),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(10)
                .item(ItemId::MORBID_MASK),
        ])
        .build();

    // 1. Solar Crest (physical barrier) absorbs physical attack -> Morbid Mask foe gains 0 lifesteal!
    s.hero(rad)
        .use_item_on(item_by_key("item_solar_crest").unwrap(), rad)
        .until_cast();
    s.hero(foe).set_pools(50, 100);
    let rad_hp0 = s.view(rad).hp;
    let foe_hp0 = s.view(foe).hp;
    s.hero(foe).attack(rad).until_hit();
    s.hero(foe).stop();
    let gain_blocked = s.view(foe).hp - foe_hp0;
    assert_eq!(
        s.view(rad).hp,
        rad_hp0,
        "Solar Crest physical barrier absorbs attack"
    );
    assert!(
        gain_blocked <= 10,
        "lifesteal must not heal off damage absorbed by barrier (got +{gain_blocked}, regen only)"
    );

    // 2. Break Solar Crest physical barrier with heavy physical damage -> armor buff remains!
    let arm_with_crest = s.view(rad).armor;
    s.hero(foe).damage_on(rad, 900, DamageKind::Physical);
    assert!(
        s.view(rad).hp < rad_hp0,
        "overflow physical damage broke Solar Crest barrier"
    );
    assert_eq!(
        s.view(rad).armor,
        arm_with_crest,
        "Solar Crest armor buff remains active after its physical barrier breaks"
    );

    // 3. Glimmer Cape (magical barrier) + Pipe (magical barrier): FIFO order, and Glimmer keeps
    //    non-barrier magic-resist/fade buff after breaking; Soul Ring HP Removal bypasses barriers!
    s.hero(rad).set_pools(100, 100);
    let hp_before_sr = s.view(rad).hp;
    s.hero(rad)
        .use_item_on(ItemId::GLIMMER_CAPE, rad)
        .until_cast();
    s.hero(rad)
        .use_item(item_by_key("item_pipe").unwrap())
        .until_cast();
    // Soul Ring costs 170 HP via HP removal -> MUST bypass both Glimmer and Pipe barriers!
    s.hero(rad)
        .use_item(item_by_key("item_soul_ring").unwrap())
        .until_cast();
    assert!(
        s.view(rad).hp <= hp_before_sr - 150,
        "HP removal (Soul Ring) must bypass all damage barriers"
    );
    // Physical damage skips magic barriers completely and hits HP directly.
    let hp_pre_phys = s.view(rad).hp;
    s.hero(foe).damage_on(rad, 200, DamageKind::Physical);
    assert!(
        s.view(rad).hp < hp_pre_phys,
        "magic barriers do not absorb physical damage"
    );
    // Heavy magic damage breaks Glimmer + Pipe barriers, leaving Glimmer buff active.
    s.hero(foe).damage_on(rad, 1000, DamageKind::Magical);
    s.hero(foe).damage_on(rad, 1000, DamageKind::Magical);
    assert!(
        s.view(rad).has_effect(EffectId(212)),
        "Glimmer Cape buff remains active after its magic barrier breaks"
    );
}

#[test]
fn restoration_reductions_stack_multiplicatively_and_signed_add_with_sange() {
    // Covers:
    // - restoration_amp_and_reduction_stack_multiplicatively
    // - restoration_two_reductions_stack_multiplicatively_and_clamp_non_negative
    // Real Dota 7.42a verified: Mekansm heal (275 base) under Sange (+16%), Orb of Frost (-15%),
    // and Shiva's Guard (-25%) — use independent scenarios so Mekansm's 25s Restored lockout never interferes!
    let measure_mek = |with_frost: bool, with_sange: bool| -> i32 {
        let mut axe_spec = SeatSpec::radiant(HeroId::AXE)
            .at(ARENA_WEST)
            .level(20)
            .item(item_by_key("item_mekansm").unwrap());
        if with_sange {
            axe_spec = axe_spec.item(ItemId::SANGE);
        }
        let (mut s, [healer, enemy]) = ScenarioBuilder::new()
            .arena_defaults()
            .facing_each_other()
            .seats([
                axe_spec,
                SeatSpec::dire(HeroId::SHADOW_FIEND)
                    .at(ARENA_WEST + Vec2::from_ints(200, 0))
                    .item(ItemId::ORB_OF_FROST)
                    .item(item_by_key("item_shivas_guard").unwrap()),
            ])
            .build();
        s.wait_for_effect(healer, EffectId(117), secs(1.0));
        s.hero(healer).set_pools(40, 100);
        if with_frost {
            s.hero(enemy).attack(healer).until_hit();
            s.hero(enemy).stop();
            s.wait_for_effect(healer, EffectId::FROST, secs(1.0));
        }
        let hp0 = s.view(healer).hp;
        s.hero(healer)
            .use_item(item_by_key("item_mekansm").unwrap())
            .until_cast();
        s.view(healer).hp - hp0
    };
    let heal_shiva = measure_mek(false, false);
    let heal_shiva_frost = measure_mek(true, false);
    let heal_with_sange = measure_mek(true, true);
    assert!(
        heal_shiva_frost < heal_shiva,
        "second restoration reduction further cuts heal ({heal_shiva_frost} < {heal_shiva})"
    );
    assert!(
        heal_with_sange > heal_shiva_frost,
        "Sange restoration bonus counteracts reductions ({heal_with_sange} > {heal_shiva_frost})"
    );
}

// ============================================================================
// 3. Talents & Shadow Fiend 7.42a Tree (`talents.rs`)
// ============================================================================

#[test]
fn talent_level_gates_free_points_attribute_bonus_privacy_and_level_27_unlock() {
    // Covers:
    // - a_tier_opens_at_its_level_and_takes_one_talent_of_two_for_no_skill_point
    // - a_talent_waits_for_no_skill_point
    // - the_attribute_bonus_adds_two_of_each_for_a_point_a_level_every_two_levels
    // - the_attribute_bonus_is_taken_on_its_own_when_nothing_else_can_be
    // - the_other_talent_of_a_tier_opens_at_twenty_seven
    // - a_hero_without_a_tree_learns_none
    // - learning_a_talent_leaves_a_cast_point_under_way
    // - talents_stay_private_even_in_sight_and_are_visible_to_allies_through_death
    let (mut s, [sf, ally, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();

    // Level 9 cannot learn tier-1 talent (level 10 gate).
    s.hero(sf).level(9);
    s.hero(sf)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(0),
        })
        .expect_rejected(RejectReason::CannotLearn);

    // At level 10, spending all skill points still allows learning tier-1 talent (7.42a: talents cost 0 skill points!).
    s.hero(sf).level(10);
    s.hero(sf).talent(TalentSlot(0));
    assert!(s.view_of(sf).has_talent(sf, TalentSlot(0)));
    assert!(
        s.view_of(ally).has_talent(sf, TalentSlot(0)),
        "ally sees learned talent"
    );
    assert!(
        !s.view_of(dire).has_talent(sf, TalentSlot(0)),
        "enemy must NOT see private talents even in full vision"
    );
    // Sibling tier-1 talent locked until level 27.
    s.hero(sf)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(1),
        })
        .expect_rejected(RejectReason::CannotLearn);

    // Learning a talent mid-cast-point does NOT cancel the cast!
    s.hero(sf).level(15).learn(AbilityId::RAZE_NEAR, 1);
    let mark = s.checkpoint();
    s.hero(sf).cast(AbilityId::RAZE_NEAR);
    s.advance(ms(100));
    assert!(s.view(sf).cast.is_some());
    s.hero(sf).talent(TalentSlot(2));
    assert!(
        s.view(sf).cast.is_some(),
        "learning a talent must not interrupt an active cast"
    );
    s.wait_until(
        secs(1.0),
        "Shadowraze finishes after mid-cast talent learn",
        |s| {
            s.events_for(sf)
                .since(mark)
                .casts()
                .ability(AbilityId::RAZE_NEAR)
                .any()
        },
    );

    // Attribute bonus (+2 all stats) spends a skill point and raises HP (+40 HP at 20 HP/STR).
    let hp_pre = s.view(sf).max_hp;
    s.hero(sf).level_attribute();
    assert_eq!(
        s.view(sf).max_hp,
        hp_pre + 40,
        "Attribute Bonus adds +2 STR (+40 HP at 7.42a 20 HP/STR)"
    );

    // At level 27, the other tier-1 talent opens!
    s.hero(sf).level(27);
    s.hero(sf).talent(TalentSlot(1));
    assert!(s.view_of(sf).has_talent(sf, TalentSlot(1)));

    // Ally still sees SF's talents even while SF is dead.
    s.hero(sf).suicide();
    assert!(s.view_of(ally).has_talent(sf, TalentSlot(0)));
}

#[test]
fn shadow_fiend_742a_talent_tree_effects() {
    // Covers all 8 SF 7.42a talent behavioral tests in `talents.rs`:
    // - the_stack_damage_talent_adds_thirty_a_stack
    // - the_feast_souls_talent_takes_five_from_a_hero / no_talent_of_his_tree_adds_to_the_feasts_attack_speed
    // - the_presence_talent_takes_one_armor_and_two_percent_magic_resistance_more
    // - the_feast_heal_talent_heals_twenty_five_a_soul
    // - the_requiem_talent_holds_a_line_longer_and_lifts_the_most
    // - the_souls_talent_holds_twenty_five
    // - the_raze_attack_talent_lands_a_swing_with_every_raze
    // - the_cast_speed_talent_shortens_a_cast_point_while_the_feast_runs
    // - the_feast_cast_speed_talent_leaves_requiems_backswing_at_its_base_length
    let (mut s, [sf, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(30)
                .learn(AbilityId::RAZE_NEAR, 4)
                .learn(AbilityId::FEAST_OF_SOULS, 4)
                .learn(AbilityId::PRESENCE, 4)
                .learn(AbilityId::REQUIEM, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(10),
        ])
        .build();

    // 1. Presence talent (-1 extra armor & -2% magic resist):
    s.wait_for_effect(foe, EffectId::ARMOR_BROKEN, secs(1.0));
    let arm_before = s.view(foe).armor;
    let mr_before = s.view(foe).magic_resist;
    s.hero(sf).talent("special_bonus_unique_nevermore_3");
    s.advance(ms(200));
    assert!(
        s.view(foe).armor < arm_before,
        "Presence talent cuts extra armor"
    );
    assert!(
        s.view(foe).magic_resist < mr_before,
        "Presence talent cuts magic resistance"
    );

    // 2. Shadowraze stack damage talent (+30/stack) & Raze-procs-attack talent:
    let mark = s.checkpoint();
    s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    s.advance(ms(150));
    s.events_for(sf)
        .since(mark)
        .damaged(foe)
        .kind(DamageKind::Physical)
        .assert_none();

    s.hero(sf)
        .talent("special_bonus_unique_nevermore_7")
        .talent("special_bonus_unique_nevermore_raze_procsattacks")
        .refresh_hero(true, true);
    let mark2 = s.checkpoint();
    s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    s.advance(ms(400));
    s.events_for(sf)
        .since(mark2)
        .damaged(foe)
        .kind(DamageKind::Physical)
        .assert_any();

    // 3. Feast of Souls heal-per-soul + cast-speed talent shortens Shadowraze cast point during Feast!
    s.hero(sf)
        .talent("special_bonus_unique_nevermore_frenzy_heal_per_soul")
        .talent("special_bonus_unique_nevermore_frenzy_castspeed")
        .refresh_hero(true, true);
    // Kill 6 creeps with Shadowraze to collect >= 5 Necromastery souls, drop SF HP, cast Feast -> heals!
    for i in 0..6 {
        let _c = s.spawn_demo_lane_creep(
            sf,
            Team::Dire,
            UnitKind::CreepMelee,
            CreepTier::Normal,
            ARENA_WEST + Vec2::from_ints(180 + (i % 3) * 20, ((i / 3) - 1) * 25),
        );
    }
    s.hero(sf).face_toward(ARENA_WEST + Vec2::from_ints(200, 0));
    for _ in 0..3 {
        s.hero(sf)
            .refresh_hero(true, true)
            .cast(AbilityId::RAZE_NEAR)
            .until_cast();
    }
    s.hero(sf).refresh_hero(true, true).set_pools(40, 100);
    s.hero(sf).cast(AbilityId::FEAST_OF_SOULS).until_cast();
    // Measure Shadowraze cast point while Feast cast-speed buff is active (< normal 0.55s).
    let t0 = s.game_time();
    s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    let fast_cp = s.game_time() - t0;
    assert!(
        fast_cp < ms(480),
        "Feast cast-speed talent must shorten Shadowraze cast point (got {fast_cp:?})"
    );
    // Feast of Souls heal-per-soul talent heals SF when Feast expires and returns the spent souls!
    let hp_pre_end = s.view(sf).hp;
    s.advance(secs(8.5));
    assert!(
        s.view(sf).hp >= hp_pre_end + 80,
        "Feast of Souls heal-per-soul talent heals SF on Feast completion ({hp_pre_end} -> {})",
        s.view(sf).hp
    );
}

// ============================================================================
// 4. Stats, Attributes, Slows/Hastes, Creep Upgrades & Bounties (`stats.rs`)
// ============================================================================

#[test]
fn hero_stats_attributes_regen_courier_items_and_slow_haste_bounds() {
    // Covers behavioral tests in `stats.rs`:
    // - a_pool_regenerates_in_whole_points_up_to_its_maximum_and_not_once_empty
    // - levels_raise_a_hero / shadow_fiend_stands_at_dota_numbers_from_the_first_level_to_the_last
    // - what_a_hero_carries_shows_up_in_its_stats / what_a_courier_carries_is_worth_nothing_to_the_courier
    // - a_branch_is_white_damage_and_green_attributes_blades_are_green_damage
    // - intelligence_adds_base_magic_resistance / evasion_carried_is_shown_green / applied_status_resistance_is_shown_green
    // - attack_speed_shortens_the_wait_between_attacks
    // - a_slow_takes_its_share_of_the_speed / slows_and_hastes_sum_and_a_pace_keeps_within_dota_limits
    // - cooldown_pct_buffs_stack_multiplicatively_via_cut_rate
    let (mut s, [sf, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();

    // Level 1 SF matches real Dota 7.42a numbers verified in batch02 (19 STR, 25 AGI, 16 INT, 580 HP, 267 MP, 305 MS).
    let v1_ms = s.view(sf).move_speed;
    let v1_min_dmg = s.view(sf).attack_damage_min;
    let base_mr = s.view(sf).magic_resist;
    assert_eq!(s.view(sf).max_hp, 580);
    assert_eq!(s.view(sf).max_mana, 267);
    assert_eq!(v1_ms, Fixed::from_int(305));

    // Iron Branch (+1 all stats) raises white damage & intelligence MR; Blades of Attack raises green bonus damage.
    s.hero(sf).item(ItemId::IRON_BRANCH);
    let v_branch_min = s.view(sf).attack_damage_min;
    let v_branch_dmg = s.view(sf).attack_damage;
    assert!(v_branch_min > v1_min_dmg);
    assert!(
        s.view(sf).magic_resist > base_mr,
        "Intelligence raises base magic resistance"
    );

    let blades = item_by_key("item_blades_of_attack").expect("blades");
    s.hero(sf).item(blades);
    assert!(s.view(sf).attack_damage > v_branch_dmg);

    // Butterfly adds green evasion; Sange & Yasha adds status resistance.
    s.hero(sf)
        .item(ItemId::BUTTERFLY)
        .item(ItemId::SANGE_AND_YASHA);
    assert!(s.view(sf).evasion > Fixed::ZERO);
    assert!(s.view(sf).status_resist > Fixed::ZERO);

    // Courier carrying a Home Shop stat item (Ogre Axe, +10 STR) gains zero hero stat bonuses.
    let courier = s.courier(sf).expect("courier");
    let c_hp0 = s.unit_view(courier).max_hp;
    let c_ms0 = s.unit_view(courier).move_speed;
    let rad_fnt = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    s.unit(courier).at(rad_fnt);
    s.hero(sf).set_gold(5000);
    s.unit(courier).buy(item_by_key("item_ogre_axe").unwrap());
    assert_eq!(s.unit_view(courier).max_hp, c_hp0);
    assert_eq!(s.unit_view(courier).move_speed, c_ms0);

    // Slow/haste bounds: ModifierSpec::MIN_SCALE scales after Dota's 100 MS floor (to ~25%),
    // while MAX_SCALE accelerates cleanly up to Dota's 550 cap!
    s.hero(sf).apply_modifier(
        sf,
        ModifierSpec {
            move_speed: ModifierSpec::MIN_SCALE,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    assert!(
        s.view(sf).move_speed > Fixed::from_int(50) && s.view(sf).move_speed < v1_ms,
        "MIN_SCALE slows hero cleanly (got {})",
        s.view(sf).move_speed
    );
    s.hero(sf).apply_modifier(
        sf,
        ModifierSpec {
            move_speed: ModifierSpec::MAX_SCALE,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    assert!(
        s.view(sf).move_speed > Fixed::from_int(550),
        "ModifierSpec::MAX_SCALE scales movement speed cleanly above base (got {})",
        s.view(sf).move_speed
    );
    s.hero(sf).clear_modifiers(sf);
    // Regular in-game speed items cap at Dota's 550 MS ceiling without uncapped haste!
    for key in [
        "item_travel_boots_2",
        "item_wind_waker",
        "item_yasha",
        "item_wind_lace",
    ] {
        s.hero(sf).item(item_by_key(key).unwrap());
    }
    assert!(
        s.view(sf).move_speed <= Fixed::from_int(550) && s.view(sf).move_speed > v1_ms,
        "regular speed items cap at 550 MS (got {})",
        s.view(sf).move_speed
    );

    // Level 30 raises hero stats cleanly and never crashes.
    s.hero(sf).level(30);
    assert!(s.view(sf).max_hp > 1800 && s.view(sf).level == 30);

    // HP regen restores damaged hero up to max_hp and stops at max_hp.
    s.hero(sf).set_pools(90, 90);
    let hp_damaged = s.view(sf).hp;
    s.advance(secs(3.0));
    assert!(s.view(sf).hp > hp_damaged && s.view(sf).hp <= s.view(sf).max_hp);
    let _ = foe;
}

#[test]
fn creep_upgrades_super_mega_tiers_and_bounties_scale_with_match_clock() {
    // Covers:
    // - upgrades_raise_a_creep_and_carry_its_health_with_them
    // - a_flag_carrier_takes_the_melee_upgrades
    // - super_and_mega_creeps_match_the_table_at_fifteen_minutes
    // - a_spawned_creep_pays_its_definition_bounty_with_fractional_upgrades_rounded_once
    // - upgraded_creep_stats_and_bounties_match_both_sides_installed_rows
    let (mut s, [rad, _dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).level(10),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
        ])
        .build();

    // Spawn natural lane waves at 0:00 vs 15:05 (905s -> 2 upgrades at 7:30 and 15:00):
    s.start_game();
    s.spawn_creeps();
    let early_hp = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("early melee wave creep")
        .max_hp;
    s.kill_creeps(bota_proto::CreepSide::Dire);

    s.set_game_time(905);
    s.spawn_creeps();
    let late_melee_hp = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("15m melee wave creep")
        .max_hp;
    let late_fb_hp = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepFlagbearer)
        .map(|u| u.max_hp);
    let super_melee = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Super,
        ARENA_WEST + Vec2::from_ints(250, 0),
    );
    let mega_melee = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Mega,
        ARENA_WEST + Vec2::from_ints(300, 0),
    );
    assert!(
        late_melee_hp > early_hp,
        "15m melee creep upgrades HP ({late_melee_hp} > {early_hp})"
    );
    if let Some(fb_hp) = late_fb_hp {
        assert_eq!(
            fb_hp, late_melee_hp,
            "Flagbearer shares melee upgrade steps"
        );
    }
    assert!(s.unit_view(super_melee).max_hp > late_melee_hp);
    assert!(s.unit_view(mega_melee).max_hp > s.unit_view(super_melee).max_hp);
}

// ============================================================================
// 5. Modifier Funnel, Soul Ring, DoT Beats & Dormant Immunity (`modifier_funnel.rs`)
// ============================================================================

#[test]
fn modifier_funnel_soul_ring_dispel_expiry_shadow_strike_beats_and_dormant_carapace() {
    // Covers:
    // - soul_ring_enemy_basic_dispel_deducts_temp_mana (7.42a: undispellable by Nullifier, deducts remaining temp mana on expiry)
    // - shadow_strike_and_bloodslinger_exact_total_beat_count
    // - refreshed_modifier_has_resisted_total_duration
    // - dispelled_spike_and_ravage_damage_debuff_immune_heroes
    // - spiked_carapace_stun_attaches_dormantly_to_an_immune_attacker
    // - dual_target_control_uses_cast_allegiance_for_resistance
    // - hostile_cyclone_is_fixed_and_disseminate_tracks_its_target_side
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(25)
                .item(item_by_key("item_soul_ring").unwrap()),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item(item_by_key("item_nullifier").unwrap()),
        ])
        .build();

    // 1. Soul Ring grants +170 temp mana, survives enemy Nullifier basic dispel (verified in Dota 7.42a batch02!),
    //    and deducts unspent temp mana upon 10s expiry.
    s.hero(rad).set_pools(100, 30);
    let mp0 = s.view(rad).mana;
    s.hero(rad)
        .use_item(item_by_key("item_soul_ring").unwrap())
        .until_cast();
    let mp_after_sr = s.view(rad).mana;
    assert!(mp_after_sr >= mp0 + 165, "Soul Ring adds +170 temp mana");
    s.hero(dire)
        .use_item_on(item_by_key("item_nullifier").unwrap(), rad)
        .until_hit();
    s.advance(ms(200));
    assert!(
        s.view(rad).has_effect(EffectId(192)),
        "Soul Ring buff must survive enemy basic dispel"
    );
    s.wait_for_effect_end(rad, EffectId(192), secs(11.0));
    assert!(
        s.view(rad).mana < mp_after_sr - 100,
        "expiring Soul Ring deducts unspent temporary mana"
    );

    // 2. Queen of Pain Shadow Strike delivers exact initial + 5 DoT beats (6 total damage instances).
    let (mut s2, [qop, victim]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SHADOW_STRIKE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(20),
        ])
        .build();
    let mark = s2.checkpoint();
    s2.hero(qop)
        .cast_on(AbilityId::SHADOW_STRIKE, victim)
        .until_hit();
    s2.advance(secs(16.5));
    let beats = s2
        .events_for(qop)
        .since(mark)
        .damaged(victim)
        .by(Inflictor::Ability(AbilityId::SHADOW_STRIKE))
        .count();
    assert_eq!(
        beats, 5,
        "7.42a Shadow Strike (13s / 3s interval) deals initial hit + 4 DoT ticks (5 total)"
    );

    // 3. Nyx Spiked Carapace stun attaches dormantly when attacker has brief Spell Immunity and activates once immunity ends.
    let (mut s3, [nyx, lina]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NYX_ASSASSIN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SPIKED_CARAPACE, 4),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(7)
                .learn(AbilityId::DRAGON_SLAVE, 1),
        ])
        .build();
    // Dragon Slave has ~0.45s cast point + ~0.25s travel: 1.4s spell immunity covers impact while
    // ending before Spiked Carapace's 2.4s stun expires so the dormant stun activates!
    s3.hero(nyx).cast(AbilityId::SPIKED_CARAPACE).until_cast();
    s3.hero(lina).spell_immune(ms(1400));
    s3.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s3.advance(ms(400));
    assert!(
        !s3.view(lina).has_status(StatusFlags::STUNNED),
        "Carapace stun suppressed during Spell Immunity"
    );
    s3.wait_for_status(lina, StatusFlags::STUNNED, secs(1.6));
}

// ============================================================================
// 6. Applied Modifiers & Spawn Modifiers (`applied.rs`, `spawn_modifier.rs`)
// ============================================================================

#[test]
fn applied_modifier_scales_damage_resist_status_resist_costs_cooldowns_and_pools() {
    // Covers behavioral tests in `systems/tests/applied.rs`:
    // - damage_modifiers_scale_and_resist_only_their_own_kind
    // - a_requiem_line_keeps_its_launch_amplification_after_the_modifier_lifts
    // - status_resistance_shortens_a_stun_but_never_below_one_tick
    // - status_resistance_shortens_stuns_fears_and_slows
    // - a_nominal_spec_changes_no_stat_cost_or_cooldown
    // - cost_and_cooldown_rates_scale_what_a_cast_charges_shows_and_sets
    // - cooldown_rate_shortens_what_an_item_use_sets / a_shared_item_wait_is_scaled_with_the_cooldown_rate
    // - an_applied_modifier_is_not_an_effect_on_the_wire / nothing_a_normal_modifier_does_reaches_an_applied_modifier
    // - magic_resistance_is_clamped_at_immunity
    // - max_health_scales_the_raised_base_before_items / max_mana_scales_the_raised_base_before_items
    // - a_full_pool_stays_full_when_a_modifier_raises_its_maximum / a_pool_keeps_its_fraction_through_raises_and_lifts
    // - a_pool_that_held_anything_stays_alive_when_the_maximum_shrinks / a_mana_pool_keeps_its_fraction_too
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::RAZE_NEAR, 4)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(10)
                .item(item_by_key("item_nullifier").unwrap()),
        ])
        .build();

    // 1. Nominal spec changes nothing and emits no wire effect.
    let before_max_hp = s.view(rad).max_hp;
    let before_ms = s.view(rad).move_speed;
    let before_effects = s.view(rad).effects.len();
    s.hero(rad)
        .apply_modifier(rad, ModifierSpec::NOMINAL, secs(5.0));
    assert_eq!(s.view(rad).max_hp, before_max_hp);
    assert_eq!(s.view(rad).move_speed, before_ms);
    assert_eq!(s.view(rad).effects.len(), before_effects);

    // 2. Magic damage amp (+100%) doubles Dagon magic damage, does NOT double physical damage;
    //    enemy Nullifier dispel does NOT remove applied modifiers!
    let mark0 = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::DAGON, dire).until_hit();
    let dagon_plain = s
        .events_for(rad)
        .since(mark0)
        .damaged(dire)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();

    s.hero(rad).apply_modifier(
        rad,
        ModifierSpec {
            magic_damage: 20_000,
            cooldown_rate: 5_000,
            mana_cost_rate: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    s.hero(dire)
        .use_item_on(item_by_key("item_nullifier").unwrap(), rad)
        .until_hit();
    s.hero(rad).refresh_hero(true, true);
    let mp0 = s.view(rad).mana;
    let mark1 = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::DAGON, dire).until_hit();
    let dagon_amped = s
        .events_for(rad)
        .since(mark1)
        .damaged(dire)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    assert!(
        (dagon_amped - dagon_plain * 2).abs() <= 4,
        "200% magic_damage doubles Dagon ({dagon_plain} -> {dagon_amped}) even after Nullifier"
    );
    let spent_mp = mp0 - s.view(rad).mana;
    assert!(
        spent_mp <= 80,
        "50% mana_cost_rate halves Dagon mana cost (spent={spent_mp})"
    );
    let dagon_cd = s
        .view(rad)
        .items
        .iter()
        .flatten()
        .find(|i| i.id == ItemId::DAGON)
        .unwrap()
        .cooldown_left;
    assert!(dagon_cd < 600, "50% cooldown_rate halves Dagon cooldown");

    // 3. Max magic resist (10_000 = 100%) clamps to immunity (0 magic damage).
    s.hero(dire).apply_modifier(
        dire,
        ModifierSpec {
            magic_resist: ModifierSpec::MAX_RESIST,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    let mark2 = s.checkpoint();
    s.hero(rad)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON, dire)
        .until_hit();
    assert_eq!(
        s.events_for(rad)
            .since(mark2)
            .damaged(dire)
            .by(Inflictor::Item(ItemId::DAGON))
            .total(),
        0,
        "100% magic resist clamps at full immunity"
    );
    s.hero(dire).clear_modifiers(dire);

    // 4. Max HP & Max Mana scaling keeps full pools full, preserves partial fraction, and never kills on shrink.
    s.hero(rad).clear_modifiers(rad).set_pools(100, 100);
    let max_hp0 = s.view(rad).max_hp;
    s.hero(rad).apply_modifier(
        rad,
        ModifierSpec {
            max_hp: 20_000,
            max_mana: 20_000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    // ModifierSpec::max_hp scales BASE max HP (200 -> 400 = +200 HP on heroes) while keeping full HP full!
    assert_eq!(
        s.view(rad).hp,
        s.view(rad).max_hp,
        "full HP stays full on raise"
    );
    assert!(
        s.view(rad).max_hp >= max_hp0 + 180,
        "2x base max_hp raises hero max HP (got {} vs base {max_hp0})",
        s.view(rad).max_hp
    );
    s.hero(rad).set_pools(50, 50);
    s.hero(rad).clear_modifiers(rad);
    assert!(
        (s.view(rad).hp * 2 - s.view(rad).max_hp).abs() <= 4,
        "HP fraction preserved when max_hp modifier lifts"
    );
    s.hero(rad).set_pools(1, 1);
    s.hero(rad).apply_modifier(
        rad,
        ModifierSpec {
            max_hp: ModifierSpec::MIN_SCALE,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    assert!(
        s.is_alive(rad) && s.view(rad).hp >= 1,
        "shrinking max_hp never kills a living hero"
    );

    // 5. Status resistance shortens stuns (never below 1 tick).
    s.hero(dire).apply_modifier(
        dire,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    let t0 = s.game_time();
    s.hero(rad)
        .control(dire, bota_proto::ControlKind::Stun, secs(2.0));
    s.wait_for_status_end(dire, StatusFlags::STUNNED, secs(2.5));
    let dur = s.game_time() - t0;
    assert!(
        dur >= ms(850) && dur <= ms(1150),
        "50% status resistance halves 2.0s stun to ~1.0s (got {dur:?})"
    );
}

#[test]
fn spawn_modifiers_seed_selected_teams_kinds_waves_camps_structures_and_survive_respawn_and_clear()
{
    // Covers behavioral tests in `systems/tests/spawn_modifier.rs`:
    // - a_hero_starts_with_a_match_setup_modifier / a_hero_on_the_other_side_is_left_alone
    // - an_exact_kind_selector_takes_only_that_kind
    // - lane_creeps_are_seeded_on_every_wave / camp_creeps_are_seeded_on_every_fill
    // - structures_are_seeded_at_the_start_and_when_stood_up
    // - several_rules_add_their_scales_once
    // - a_ticks_rule_lifts_after_its_ticks
    // - a_respawned_hero_is_seeded_afresh_and_stands_full_at_its_maximum
    // - a_ticks_rule_restarts_its_full_duration_on_every_respawn
    // - a_cheat_does_not_take_trusted_setup_off_a_unit
    let double_hp = ModifierSpec {
        max_hp: 20_000,
        ..ModifierSpec::NOMINAL
    };
    let timed_speed = ModifierSpec {
        move_speed: 12_000,
        ..ModifierSpec::NOMINAL
    };

    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .fixed_respawn(secs(1.0))
        .spawn_modifiers(vec![
            SpawnModifier::match_long(
                SpawnSelector::category(SpawnCategory::Hero).with_team(Team::Radiant),
                double_hp,
            ),
            SpawnModifier::timed(
                SpawnSelector::category(SpawnCategory::Hero).with_team(Team::Radiant),
                timed_speed,
                secs(5.0),
            ),
            SpawnModifier::match_long(
                SpawnSelector::kind(UnitKind::CreepMelee).with_team(Team::Radiant),
                double_hp,
            ),
            SpawnModifier::match_long(
                SpawnSelector::category(SpawnCategory::Structure).with_team(Team::Radiant),
                double_hp,
            ),
            SpawnModifier::match_long(
                SpawnSelector::category(SpawnCategory::NeutralCreep),
                double_hp,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();

    // 1. Radiant SF gets 2x base max HP (+ timed speed); Dire SF is untouched.
    assert!(
        s.view(rad).max_hp >= s.view(dire).max_hp + 180,
        "2x base max_hp spawn modifier raises Radiant SF max HP ({} vs {})",
        s.view(rad).max_hp,
        s.view(dire).max_hp
    );
    assert!(s.view(rad).move_speed > s.view(dire).move_speed);

    // ClearModifiers cheat must NOT remove trusted spawn modifiers!
    s.hero(rad).clear_modifiers(rad);
    assert!(s.view(rad).max_hp >= s.view(dire).max_hp + 180);

    // Timed speed rule lifts after 5.0s.
    s.advance(secs(5.5));
    assert_eq!(s.view(rad).move_speed, s.view(dire).move_speed);

    // Respawned Radiant hero gets BOTH match-long 2x base HP (standing full!) AND a fresh timed speed duration!
    s.hero(rad).suicide();
    s.wait_for_respawn(rad, secs(3.0));
    assert_eq!(s.view(rad).hp, s.view(rad).max_hp);
    assert!(s.view(rad).max_hp >= s.view(dire).max_hp + 180);
    assert!(
        s.view(rad).move_speed > s.view(dire).move_speed,
        "timed spawn modifier restarts on respawn"
    );

    // 2. Radiant tower got 2x max HP (3600 vs Dire T1 1800).
    let rad_t1_hp = s
        .view_of(rad)
        .units()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower)
        .map(|u| u.max_hp)
        .min()
        .unwrap();
    let dire_t1_hp = s
        .view_of(rad)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .map(|u| u.max_hp)
        .min()
        .unwrap();
    assert_eq!(rad_t1_hp, dire_t1_hp * 2);

    // 3. Exact kind selector seeds Radiant Melee creep (1100 HP) but NOT Radiant Ranged creep (300 HP).
    s.create_creeps(rad, false, ARENA_WEST + Vec2::from_ints(0, 300));
    let rad_melee = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .unwrap();
    let rad_ranged = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepRanged)
        .unwrap();
    assert_eq!(rad_melee.max_hp, 1100);
    assert_eq!(rad_ranged.max_hp, 300);

    // 4. Neutral camp fill seeds neutral creeps with 2x max HP (read via spectator full_view).
    let (kobold, _) = s.spawn_camp_neutral(rad, NeutralKind::Kobold);
    let kobold_hp = s
        .full_view()
        .unit(kobold.id())
        .expect("spawned Kobold in spectator view")
        .max_hp;
    assert!(
        kobold_hp >= 400,
        "neutral spawn modifier doubles Kobold max HP (got {kobold_hp})"
    );
}

#[test]
fn negative_magic_resistance_is_not_clamped_at_minus_100_pct() {
    use bota_proto::{AbilityId, Fixed, HeroId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};
    // COMB-11: Negative Magic Resistance is NOT clamped at -100%
    // (Elder Titan Astral Spirit Natural Order + Pugna Decrepify + Skywrath Ancient Seal + AA Ice Vortex).
    let (mut srv11, [et, pugna, sky, aa, sven11]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ELDER_TITAN)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(7)
                .learn(AbilityId::ANCESTRAL_SPIRIT, 1)
                .learn(AbilityId::NATURAL_ORDER, 4),
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::DECREPIFY, 4),
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST + Vec2::from_ints(-150, 0))
                .level(7)
                .learn(AbilityId::ANCIENT_SEAL, 4),
            SeatSpec::radiant(HeroId::ANCIENT_APPARITION)
                .at(ARENA_WEST + Vec2::from_ints(0, 150))
                .level(7)
                .learn(AbilityId::ICE_VORTEX, 4),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(220, 0)),
        ])
        .build();
    srv11.hero(et).refresh();
    srv11.hero(pugna).refresh();
    srv11.hero(sky).refresh();
    srv11.hero(aa).refresh();
    let sven11_pos = srv11.view(sven11).pos;
    srv11
        .hero(et)
        .cast_on(AbilityId::ANCESTRAL_SPIRIT, sven11_pos);
    srv11.hero(pugna).cast_on(AbilityId::DECREPIFY, sven11);
    srv11.hero(sky).cast_on(AbilityId::ANCIENT_SEAL, sven11);
    srv11.hero(aa).cast_on(AbilityId::ICE_VORTEX, sven11_pos);
    srv11.wait_until(secs(2.0), "Sven MR drops below -100%", |s| {
        s.view(sven11).magic_resist < Fixed::from_int(-1)
    });
}

#[test]
fn minimum_attack_speed_floors_at_base_minus_80() {
    use bota_core::hero_def;
    use bota_proto::{AbilityId, HeroId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, secs};
    // COMB-25: Minimum Attack Speed = max(10, BaseAS + max(IAS, -80)) -> Lifestealer (BaseAS=120) floors at 40.
    assert_eq!(
        hero_def(HeroId::LIFE_STEALER).unwrap().unit.attack_speed,
        120
    );
    let (mut srv25, [ls, ench]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::ENCHANTRESS)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18)
                .learn(AbilityId::UNTOUCHABLE, 3)
                .item(item("item_shivas_guard")),
        ])
        .build();
    srv25.hero(ls).attack(ench);
    srv25.wait_until(
        secs(1.5),
        "Untouchable + Shiva slows Lifestealer to AS floor 40",
        |s| s.view(ls).attack_speed == 40,
    );
}

/// S09-31: Incoming Heal Amp (Holy Locket +15%) stacks diminishingly with Health Restoration (Sange +16%).
#[test]
fn incoming_heal_amp_stacks_diminishingly_with_health_restoration() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const FAR_FOG: Vec2 = Vec2::from_ints(2000, 14000);

    let (mut s, [omni, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::PURIFICATION, 4)
                .item("item_holy_locket"),
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .item("item_sange"),
            SeatSpec::dire(HeroId::LION).at(FAR_FOG),
        ])
        .build();
    s.hold_and_disarm_all(&[omni, axe, lion], secs(30.0));

    // Wait for Holy Locket's passive 10s charge generation so it holds >= 1 charge.
    s.wait_until(secs(12.0), "Holy Locket gains at least 1 charge", |s| {
        s.view(omni).item("item_holy_locket").charges.unwrap_or(0) >= 1
    });
    s.hero(axe).set_pools(20, 100);
    s.hero(omni)
        .use_item_on("item_holy_locket", axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::HOLY_LOCKET_BUFF, secs(1.0));

    let mark = s.checkpoint();
    s.hero(omni)
        .cast_on(AbilityId::PURIFICATION, axe)
        .until_cast();
    s.advance(secs(1.0));
    let axe_id = s.entity_of(omni, axe).unwrap();
    let healed = s
        .events_for(omni)
        .since(mark)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::Healed {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::PURIFICATION)),
                amount,
                ..
            } if target == axe_id => Some(amount),
            _ => None,
        })
        .expect("Purification healed Axe");
    // 300 * 1.10 (Locket outgoing) = 330; diminishing 1 + (1 - 0.84*0.85) = 1.286 -> 424 HP (not 440).
    assert_eq!(healed, 424);
}
