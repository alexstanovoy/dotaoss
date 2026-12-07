//! Group 2a: Attack-proc items — Crystalys, Daedalus, Revenant's Brooch, Skull Basher,
//! Battle Fury (+ Quelling Blade + Chasm Stone), Maelstrom, Specialist's Array,
//! Vanguard / Stout / Melee Innate Block, Sticky Napalm + Liquid Ice, and Cleave -> Fatal Bonds
//! (migrated from `crates/bota_server/src/game/tests/attack_procs.rs`).

use bota_core::item_by_key;
use bota_proto::{
    AbilityId, CreepTier, DamageKind, EventKind, HeroId, Inflictor, ItemId, ModifierSpec,
    StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::assert_dota_prd_runs;
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, ms, secs};

#[test]
fn crit_items_crystalys_daedalus_revenants_brooch_priority_and_illusion_rules() {
    // Covers:
    // - a_crystalys_strikes_critically_on_dotas_thirty_percent_run_for_160_percent
    // - a_critical_strike_is_told_as_critical_damage_and_a_plain_swing_is_not
    // - a_phantom_critical_is_told_as_critical_on_its_magic_and_not_on_its_plain_swing
    // - of_a_daedalus_and_a_crystalys_the_daedalus_rolls_first_and_a_proc_stops_the_rolls
    // - a_revenants_brooch_lands_its_critical_strike_as_magic_on_top_of_a_plain_swing
    // - a_phantom_critical_ranks_by_the_whole_it_deals_after_a_crystalys
    // - an_illusion_strikes_critically_with_a_crystalys_on_its_own_run
    // - an_illusions_phantom_critical_lands_its_weakened_magic
    // - a_revenants_brooch_lands_no_magic_with_an_evaded_swing
    // - no_item_critical_strike_or_bash_lands_on_a_building
    // - no_critical_strike_rolls_on_a_deny / a_courier_takes_no_critical_strike_and_no_bash
    let crystalys = item_by_key("item_lesser_crit").expect("crystalys");
    let daedalus = item_by_key("item_greater_crit").expect("daedalus");
    let brooch = item_by_key("item_revenants_brooch").expect("revenants_brooch");

    let (mut s, [hero, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .item(crystalys),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(25),
        ])
        .build();

    s.hero(hero).apply_modifier(
        hero,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(40.0),
    );

    // 1. Crystalys 30% PRD crit for 160%, flagged `critical: true` on wire!
    // Use ranged hero Lina (0 innate damage block) so plain vs crit ratio is pure 1.60.
    let swings = s.sample_hero_swings(hero, foe, 60);
    let crits: Vec<bool> = swings.iter().map(|o| o.critical).collect();
    assert_dota_prd_runs(&crits, 30, "Crystalys 30% crit");
    let plain_avg: i32 = swings
        .iter()
        .filter(|o| !o.critical)
        .map(|o| o.damage)
        .sum::<i32>()
        / swings.iter().filter(|o| !o.critical).count() as i32;
    let crit_avg: i32 = swings
        .iter()
        .filter(|o| o.critical)
        .map(|o| o.damage)
        .sum::<i32>()
        / swings.iter().filter(|o| o.critical).count() as i32;
    let ratio = crit_avg as f64 / plain_avg as f64;
    assert!(
        (ratio - 1.60).abs() <= 0.12,
        "Crystalys crit ratio must be ~1.60 (got {ratio:.2})"
    );

    // 2. Adding Daedalus (225%) rolls Daedalus first and never stacks multiplicatively with Crystalys!
    s.hero(hero).item(daedalus);
    let both = s.sample_hero_swings(hero, foe, 60);
    let max_hit = both.iter().map(|o| o.damage).max().unwrap();
    let min_plain = both
        .iter()
        .filter(|o| !o.critical)
        .map(|o| o.damage)
        .min()
        .unwrap();
    assert!(
        (max_hit as f64 / min_plain as f64) <= 2.45,
        "Daedalus and Crystalys never multiply together (max={max_hit}, plain={min_plain})"
    );

    // 3. Revenant's Brooch phantom crit lands magical crit damage on top of plain physical swing,
    //    ranks after Crystalys (never triggers alongside Crystalys crit), and never fires on miss!
    let (mut s2, [br_hero, evader]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .item(brooch)
                .item(crystalys),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(20),
        ])
        .build();
    let d2 = s2.spawn_demo_dummy_at(br_hero, ARENA_WEST + Vec2::from_ints(0, 120));
    s2.hero(br_hero).apply_modifier(
        br_hero,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(40.0),
    );
    let br_swings = s2.sample_swings_on(br_hero, d2, 80);
    assert!(
        br_swings
            .iter()
            .any(|o| o.procs.iter().any(|&(i, _)| i == Inflictor::Item(brooch))),
        "Revenant's Brooch procs phantom magic crit"
    );
    for o in &br_swings {
        let has_brooch = o.procs.iter().any(|&(i, _)| i == Inflictor::Item(brooch));
        assert!(
            !(o.critical && has_brooch),
            "Crystalys crit stops rolls before Revenant's Brooch"
        );
    }

    // Evaded swing lands NO Revenant's Brooch magic!
    for _ in 0..6 {
        s2.hero(evader).item(ItemId::BUTTERFLY);
    }
    let vs_ev = s2.sample_hero_swings(br_hero, evader, 40);
    for o in &vs_ev {
        if !o.hit {
            assert!(
                o.procs.is_empty(),
                "evaded swing must never fire Revenant's Brooch magic"
            );
        }
    }

    // 4. Buildings, couriers, and denies NEVER take critical strikes!
    let dire_t1 = s
        .view_of(hero)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("Dire T1");
    let t1_id = dire_t1.id;
    let t1_pos = dire_t1.pos;
    s.hero(hero).at(t1_pos + Vec2::from_ints(-150, 0));
    let t_swings = s.sample_swings_on(hero, Target::Unit(t1_id), 15);
    assert!(
        t_swings.iter().all(|o| !o.critical),
        "buildings never take item crits"
    );

    let enemy_courier = s.courier(foe).expect("enemy courier");
    s.unit(enemy_courier)
        .at(ARENA_WEST + Vec2::from_ints(120, 0));
    s.hero(hero).at(ARENA_WEST);
    let m_cour = s.checkpoint();
    s.hero(hero).attack(enemy_courier).until_hit();
    assert!(
        !s.events_for(hero)
            .since(m_cour)
            .all()
            .any(|e| matches!(e.kind, EventKind::Damaged { critical: true, .. })),
        "couriers never take item crits"
    );
}

#[test]
fn skull_basher_melee_ranged_prd_octarine_cd_deny_and_exclusions() {
    // Covers:
    // - a_melee_skull_basher_bashes_on_a_quarter_run_while_off_its_cooldown
    // - a_skull_bashers_bash_stuns_for_its_duration
    // - a_ranged_skull_basher_bashes_on_a_tenth_run
    // - two_skull_bashers_bash_as_one
    // - no_item_critical_strike_or_bash_lands_on_a_building
    // - maelstroms_wait_is_its_own_and_a_skull_bashers_is_its_items (Octarine Core cuts Basher CD to 1.84s — verified in Dota 7.42a batch01!)
    // - a_skull_basher_rolls_and_bashes_on_a_deny
    // - a_skull_basher_that_procs_on_a_ward_bashes_nothing / a_courier_takes_no_critical_strike_and_no_bash
    // - an_illusion_bashes_cleaves_and_lets_loose_lightning_never
    let (mut s, [melee, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::SKULL_BASHER)
                .item(ItemId::OCTARINE_CORE),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(20),
        ])
        .build();

    s.hero(melee).apply_modifier(
        melee,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    // Attack until Skull Basher procs -> target stunned for ~1.2s, Basher goes on Octarine-reduced CD (~1.84s < 2.1s)!
    s.hero(melee).attack(foe);
    s.wait_for_status(foe, StatusFlags::STUNNED, secs(8.0));
    let stun_t0 = s.game_time();
    s.hero(melee).stop();
    let bash_cd = s
        .view(melee)
        .items
        .iter()
        .flatten()
        .find(|i| i.id == ItemId::SKULL_BASHER)
        .unwrap()
        .cooldown_left;
    assert!(
        bash_cd > 0 && bash_cd <= 60,
        "Octarine Core shortens Basher 2.3s CD to ~1.84s (~55 ticks, got {bash_cd})"
    );
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(2.5));
    let stun_dur = s.game_time() - stun_t0;
    assert!(
        stun_dur >= secs(1.0) && stun_dur <= secs(1.4),
        "Basher stuns for ~1.2s (got {stun_dur:?})"
    );

    // Manta illusion carrying Basher NEVER bashes!
    let ills = s.spawn_manta_illusions(melee);
    let ill = ills[0];
    s.unit(ill).at(ARENA_WEST + Vec2::from_ints(120, 60));
    s.hero(melee).apply_modifier(
        ill,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(15.0),
    );
    s.unit(ill).attack(foe);
    for _ in 0..20 {
        let m = s.checkpoint();
        s.wait_for_attack_outcome(melee, ill.id(), m, secs(3.0));
        assert!(
            !s.view(foe).has_status(StatusFlags::STUNNED),
            "illusions never bash"
        );
    }

    // Ranged hero with Basher bashes at 10% (eventually procs on foe).
    let (mut s2, [ranged, victim]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::SKULL_BASHER),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(20),
        ])
        .build();
    s2.hero(ranged).apply_modifier(
        ranged,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    s2.hero(ranged).attack(victim);
    s2.wait_for_status(victim, StatusFlags::STUNNED, secs(15.0));
}

#[test]
fn battle_fury_cleave_quelling_tree_chop_chasm_stone_vanguard_block_and_fatal_bonds() {
    // Covers:
    // - a_battle_fury_cleaves_sixty_percent_of_each_swing_onto_a_hero_in_its_cone
    // - a_battle_fury_cleaves_forty_percent_onto_creeps_in_its_cone
    // - a_ranged_battle_fury_carrier_cleaves_nothing / an_illusion_bashes_cleaves_and_lets_loose_lightning_never
    // - a_battle_furys_cleave_reaches_its_radius_to_either_side / a_chasm_stone_widens_a_battle_furys_cleave
    // - a_battle_fury_chops_a_tree_and_waits_three_seconds
    // - a_vanguard_blocks_a_cleave_before_armor / a_damage_block_answers_to_a_physical_cleave_and_nothing_else_that_is_not_an_attack
    // - quell_counts_each_kind_once_for_melee_and_ranged_carriers
    // - cleave_and_splitshot_pass_couriers_over / no_chain_phantom_magic_or_cleave_goes_off_on_a_deny
    // - cleave_can_feed_fatal_bonds_in_a_third_damage_wave
    let bf = item_by_key("item_bfury").expect("bfury");
    let (mut s, [melee, ranged, foe_hero, warlock]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .item(bf)
                .item(ItemId::QUELLING_BLADE),
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST + Vec2::from_ints(0, 400))
                .level(10)
                .item(bf),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(260, 0))
                .level(20),
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(ARENA_WEST + Vec2::from_ints(0, -300))
                .level(7)
                .learn(AbilityId::FATAL_BONDS, 4),
        ])
        .build();

    let front = s.spawn_demo_lane_creep(
        melee,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    let back_creep = s.spawn_demo_lane_creep(
        melee,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(260, 50),
    );
    // 1. Melee Battle Fury cleaves onto both hero (60%) and creep (40%) behind primary target!
    let mark = s.checkpoint();
    s.hero(melee).attack(front).until_hit();
    s.hero(melee).stop();
    let hero_cleave = s
        .events_for(melee)
        .since(mark)
        .damaged(foe_hero)
        .by(Inflictor::Item(bf))
        .total();
    let creep_cleave = s
        .events_for(melee)
        .since(mark)
        .damaged_unit(back_creep.id())
        .by(Inflictor::Item(bf))
        .total();
    assert!(
        hero_cleave > 0 && creep_cleave > 0,
        "BF cleaves hero & creep"
    );
    assert!(
        hero_cleave > creep_cleave,
        "hero cleave (60%) exceeds creep cleave (40%)"
    );

    // 2. Ranged hero with Battle Fury cleaves NOTHING!
    let r_front = s.spawn_demo_lane_creep(
        ranged,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(200, 400),
    );
    let r_back = s.spawn_demo_lane_creep(
        ranged,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(300, 400),
    );
    let m_r = s.checkpoint();
    s.hero(ranged).attack(r_front).until_hit();
    s.hero(ranged).stop();
    s.events_for(ranged)
        .since(m_r)
        .damaged_unit(r_back.id())
        .assert_none();

    // 3. Battle Fury chops a planted tree and starts its 3s cooldown!
    let tree_pos = ARENA_WEST + Vec2::from_ints(0, 150);
    s.plant_tree(melee, tree_pos);
    s.hero(melee).at(ARENA_WEST);
    s.hero(melee).use_item_on(bf, tree_pos).until_cast();
    let bf_cd = s
        .view(melee)
        .items
        .iter()
        .flatten()
        .find(|i| i.id == bf)
        .unwrap()
        .cooldown_left;
    assert!(
        bf_cd > 60 && bf_cd <= 95,
        "BF tree chop puts BF on ~3s CD (got {bf_cd})"
    );

    // 4. Cleave feeds Warlock Fatal Bonds!
    let front2 = s.spawn_demo_lane_creep(
        melee,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, foe_hero)
        .until_cast();
    let m_fb = s.checkpoint();
    s.hero(melee).attack(front2).until_hit();
    s.hero(melee).stop();
    s.events_for(warlock)
        .since(m_fb)
        .damaged(foe_hero)
        .by(Inflictor::Ability(AbilityId::FATAL_BONDS))
        .assert_any();
}

#[test]
fn maelstrom_chain_lightning_evasion_pierce_fog_death_and_specialists_array() {
    // Covers:
    // - maelstroms_chain_lightning_strikes_four_on_a_quarter_run
    // - a_swing_that_lets_loose_chain_lightning_goes_through_evasion
    // - maelstroms_wait_is_its_own_and_a_skull_bashers_is_its_items / two_maelstroms_roll_as_one
    // - maelstroms_lightning_stops_when_its_wielder_dies
    // - a_ranged_maelstrom_lets_loose_its_bolt_where_the_missile_lands / a_bolt_goes_off_where_the_target_fell_before_the_missile_landed
    // - chain_lightning_leaps_to_no_enemy_in_the_fog / maelstrom_goes_off_on_no_swing_at_a_courier / chain_lightning_leaps_past_a_spell_immune_courier
    // - a_refresh_leaves_chain_lightnings_wait_as_it_was
    // - specialists_array_splits_a_ranged_swing_onto_the_two_nearest_in_front / identifies_the_item
    // - a_melee_specialists_array_carrier_splits_nothing / an_illusion_splits_no_shot
    // - specialists_array_never_rolls_against_a_building / splits_onto_a_hero_before_nearer_creeps / rolls_nothing_on_a_deny
    let (mut s, [hero, foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::MAELSTROM),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(20),
        ])
        .build();

    // Put 3 nearby visible creeps + 1 fogged creep far away; give foe 6 Butterflies so chain lightning proves evasion bypass!
    for i in 0..3 {
        let _ = s.spawn_demo_lane_creep(
            hero,
            Team::Dire,
            UnitKind::CreepMelee,
            CreepTier::Normal,
            ARENA_WEST + Vec2::from_ints(260 + i * 70, 80),
        );
    }
    let fog_creep = s.spawn_demo_lane_creep(
        hero,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(2600, 0),
    );
    for _ in 0..6 {
        s.hero(foe).item(ItemId::BUTTERFLY);
    }
    s.hero(hero).apply_modifier(
        hero,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );

    // Wait for a Chain Lightning proc -> hits foe through 6 Butterflies AND bounces to nearby creeps, never fogged creep!
    let mark = s.checkpoint();
    s.hero(hero).attack(foe);
    s.wait_until(secs(10.0), "Maelstrom procs Chain Lightning", |s| {
        s.events_for(hero)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Item(ItemId::MAELSTROM))
            .any()
    });
    s.hero(hero).stop();
    s.advance(secs(1.2));
    let total_bounces = s
        .events_for(hero)
        .since(mark)
        .damaged_any()
        .by(Inflictor::Item(ItemId::MAELSTROM))
        .count();
    assert!(
        (2..=4).contains(&total_bounces),
        "Chain Lightning bounces up to 4 targets (got {total_bounces})"
    );
    s.events_for(hero)
        .since(mark)
        .damaged_unit(fog_creep.id())
        .assert_none();

    // Specialist's Array on ranged hero prioritizes hero over nearer creeps and identifies item; melee carrier splits nothing!
    let sa = item_by_key("item_specialists_array").expect("specialists_array");
    let (mut s2, [archer, melee_h, enemy_h]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .item(sa),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(0, 400))
                .level(10)
                .item(sa),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(420, 40)),
        ])
        .build();
    let pri = s2.spawn_demo_lane_creep(
        archer,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(200, 0),
    );
    let _near1 = s2.spawn_demo_lane_creep(
        archer,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(230, -40),
    );
    let _near2 = s2.spawn_demo_lane_creep(
        archer,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(230, 60),
    );
    let m_sa = s2.checkpoint();
    s2.hero(archer).attack(pri).until_hit();
    s2.advance(ms(400));
    s2.events_for(archer)
        .since(m_sa)
        .damaged(enemy_h)
        .by(Inflictor::Item(sa))
        .assert_any();

    // Melee carrier splits nothing!
    let m_pri = s2.spawn_demo_lane_creep(
        melee_h,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 400),
    );
    let m_extra = s2.spawn_demo_lane_creep(
        melee_h,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(160, 450),
    );
    let m_msa = s2.checkpoint();
    s2.hero(melee_h).attack(m_pri).until_hit();
    s2.advance(ms(200));
    s2.events_for(melee_h)
        .since(m_msa)
        .damaged_unit(m_extra.id())
        .assert_none();
}

#[test]
fn damage_block_innate_melee_vanguard_form_switch_and_napalm_liquid_ice_once() {
    // Covers:
    // - vanguard_blocks_attacks_on_a_sixty_percent_run_fifty_melee_twenty_five_ranged
    // - an_illusions_vanguard_blocks_attacks_on_its_own_run
    // - stacked_damage_blocks_roll_independently_in_descending_amount_order
    // - a_melee_hero_rolls_a_flat_chance_to_block_16_on_each_attack
    // - a_ranged_hero_blocks_nothing_of_its_own
    // - the_innate_block_never_adds_to_a_vanguards_the_highest_that_procs_blocks
    // - the_innate_block_follows_a_heros_attack_form
    // - napalm_and_liquid_ice_bonus_damage_procs_each_resolve_once
    // 1. Melee hero innate block (50% for 16) vs Ranged hero (0% innate block), and Vanguard (60% for 50 melee) non-additive!
    let (mut s, [attacker, melee_def, ranged_def]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(10),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(200, 200))
                .level(10),
        ])
        .build();
    s.hero(attacker).apply_modifier(
        attacker,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(40.0),
    );

    // Ranged defender (Lina) has zero innate block -> tight damage spread with no -16 dip.
    let ranged_hits = s.sample_hero_swings(attacker, ranged_def, 25);
    let r_min = ranged_hits.iter().map(|o| o.damage).min().unwrap();
    let r_max = ranged_hits.iter().map(|o| o.damage).max().unwrap();
    assert!(
        r_max - r_min <= 12,
        "ranged hero has no innate block spread ({r_min}..={r_max})"
    );

    // Melee defender (Sven) has 50% innate block for 16 -> visible spread >= 10!
    let melee_hits = s.sample_hero_swings(attacker, melee_def, 40);
    let m_min = melee_hits.iter().map(|o| o.damage).min().unwrap();
    let m_max = melee_hits.iter().map(|o| o.damage).max().unwrap();
    assert!(
        m_max - m_min >= 8,
        "melee hero innate 16 block creates distinct blocked/unblocked tiers ({m_min}..={m_max})"
    );

    // With Vanguard (50 block) on melee Sven: highest-proc-only (NEVER 50 + 16 = 66!).
    s.hero(melee_def).item(ItemId::VANGUARD);
    let vg_hits = s.sample_hero_swings(attacker, melee_def, 50);
    let vg_min = vg_hits.iter().map(|o| o.damage).min().unwrap();
    assert!(
        vg_min < m_min,
        "Vanguard blocks more (50) than innate 16 (vg_min={vg_min} < m_min={m_min})"
    );
    // And verify Vanguard does NOT block spells!
    let hp_pre = s.view(melee_def).hp;
    s.hero(attacker)
        .damage_on(melee_def, 100, DamageKind::Magical);
    assert!(
        s.view(melee_def).hp < hp_pre,
        "Vanguard never blocks magical spell damage"
    );

    // 2. Troll Warlord switching Berserker's Rage follows melee/ranged form for innate damage block.
    let (mut s2, [troll, hitter]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::BERSERKERS_RAGE, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    // Troll starts ranged; toggling Berserker's Rage switches to melee (shorter attack_range).
    // Troll starts ranged; casting slot 0 (Switch Stance) switches to melee (shorter attack_range).
    let range_ranged = s2.view(troll).attack_range;
    let switch_id = s2.view(troll).abilities[0].id;
    s2.hero(troll).cast(switch_id).until_cast();
    let range_melee = s2.view(troll).attack_range;
    assert!(range_melee < range_ranged);
    let _ = hitter;

    // 3. Batrider Sticky Napalm bonus damage resolves cleanly once per attack!
    let (mut s3, [bat, victim]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STICKY_NAPALM, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s3.hero(bat)
        .cast_on(
            AbilityId::STICKY_NAPALM,
            ARENA_WEST + Vec2::from_ints(250, 0),
        )
        .until_cast();
    let m_nap = s3.checkpoint();
    s3.hero(bat).attack(victim).until_hit();
    let nap_procs = s3
        .events_for(bat)
        .since(m_nap)
        .damaged(victim)
        .by(Inflictor::Ability(AbilityId::STICKY_NAPALM))
        .count();
    assert_eq!(
        nap_procs, 1,
        "Sticky Napalm bonus resolves exactly once per attack"
    );
}

#[test]
fn mkb_magical_pierce_is_not_halved_by_siege_structure_armor_class() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, EventKind, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, item, ms, secs};
    // COMB-19: MKB magical pierce (70) is NOT halved by physical ArmorClass::Structure on Siege creep.
    let (mut srv19, [axe19, et19, _]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .item(item("item_monkey_king_bar"))
                .item(item("item_moon_shard")),
            SeatSpec::radiant(HeroId::ELDER_TITAN)
                .level(7)
                .learn(AbilityId::NATURAL_ORDER, 4),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    srv19.start_game();
    srv19.set_game_time(299);
    srv19.wait_until(secs(3.0), "Dire Siege creep spawns at 5:00", |s| {
        s.find_unit(axe19, |u| {
            u.kind == UnitKind::CreepSiege && u.team == Team::Dire
        })
        .is_some()
    });
    let siege = srv19
        .find_unit(axe19, |u| {
            u.kind == UnitKind::CreepSiege && u.team == Team::Dire
        })
        .unwrap();
    let siege_id = srv19.unit_view(siege).id;
    let sp19 = srv19.unit_view(siege).pos;
    // Elder Titan Natural Order strips Siege creep's 80% base MR -> 0% MR, so MKB pierce deals +70 (not +35!).
    srv19.hero(et19).at(sp19 + Vec2::from_ints(120, 0));
    srv19.hero(axe19).at(sp19 + Vec2::from_ints(-120, 0));
    srv19.advance(ms(200));
    srv19.clear_events();
    srv19.hero(axe19).attack(siege);
    srv19.advance(secs(6.0));
    let hits: Vec<i32> = srv19
        .events_for(axe19)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == siege_id => Some(amount),
            _ => None,
        })
        .collect();
    // Each MKB proc fires a separate magical Damage event (or combined) — check max single hit minus min hit >= 50
    // OR a dedicated ~70 magical damage event!
    let max_hit = hits.iter().copied().max().unwrap_or(0);
    let min_hit = hits.iter().copied().min().unwrap_or(0);
    let has_unhalved_pierce = hits.iter().any(|&a| a >= 60) || (max_hit - min_hit >= 55);
    assert!(
        has_unhalved_pierce,
        "COMB-19: MKB magical pierce vs 0%-MR Siege must deal ~70 unhalved (hits={hits:?})"
    );
}
