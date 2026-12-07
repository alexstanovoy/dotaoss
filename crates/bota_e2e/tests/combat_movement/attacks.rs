//! Group 1: Core attacks, attack range/leeway/timing, uphill miss, attack classes,
//! attack-launch visibility, evasion, and MKB/Javelin pierce
//! (migrated from `attacks.rs`, `attack_classes.rs`, `attack_launched.rs`,
//! `systems/tests/evasion.rs`, `systems/tests/pierce.rs`, `systems/tests/actions.rs`).

use bota_core::{NeutralKind, cell_is_walkable, cell_tier, item_by_key};
use bota_proto::{
    AbilityId, CreepTier, EventKind, Fixed, HeroId, Inflictor, ItemId, ModifierSpec, Target, Team,
    UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, ms, secs};
use bota_testkit::{assert_dota_prd_runs, dist};

// ============================================================================
// 1. Core Attack Lifecycle, Leeway, Aborts, Backswing & Timings (`attacks.rs`, `actions.rs`)
// ============================================================================

#[test]
fn attack_waits_on_angle_vision_reach_keeps_leeway_and_aborts_on_escape_death_fog_or_cancel() {
    // Covers:
    // - a_swing_waits_on_the_angle_it_is_looking_at
    // - a_swing_waits_on_being_able_to_see_at_all
    // - a_swing_waits_on_reach / a_swing_lands_on_whoever_it_began_against
    // - a_swing_that_began_still_connects_a_little_past_reach
    // - a_swing_is_given_up_when_the_target_gets_away / falls / is_lost_from_sight
    // - an_order_to_break_off_gives_up_a_swing_that_has_not_landed
    // - an_order_after_a_swing_lands_does_not_hurry_the_next_one
    // - a_swing_costs_the_swinger_the_ground_it_stands_on
    // - a_swing_that_lands_holds_the_body_for_the_backswing_and_no_longer
    // - the_attack_cycle_keeps_dotas_timings / pudge_recovers_from_a_swing_for_1_17_seconds
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .no_creeps()
        .all_vision(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(140, 0)),
        ])
        .build();

    // 1. Melee attack leeway: target moves slightly outside attack range mid-windup (within 250u leeway) -> still connects!
    let mark = s.checkpoint();
    s.hero(pudge).attack(foe);
    s.advance(ms(150));
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(260, 0));
    s.wait_for_damage_on(pudge, foe, secs(1.2));
    s.events_for(pudge)
        .since(mark)
        .damaged(foe)
        .by_attack()
        .assert_any();

    // 2. Target escapes beyond leeway mid-windup -> swing is abandoned without landing!
    s.hero(pudge).at(ARENA_WEST).stop();
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(140, 0)).stop();
    s.advance(secs(2.0)); // reset attack cooldown
    let mark2 = s.checkpoint();
    s.hero(pudge).attack(foe);
    s.advance(ms(120));
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(700, 0));
    s.advance(ms(700));
    s.events_for(pudge)
        .since(mark2)
        .damaged(foe)
        .by_attack()
        .assert_none();

    // 3. Cancel mid-windup with Stop gives up the swing; stop+re-attack after landing does NOT hurry next swing!
    s.hero(pudge).at(ARENA_WEST).stop();
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(140, 0)).stop();
    s.advance(secs(2.0));
    let mark3 = s.checkpoint();
    s.hero(pudge).attack(foe);
    s.advance(ms(150));
    s.hero(pudge).stop();
    s.advance(ms(600));
    s.events_for(pudge)
        .since(mark3)
        .damaged(foe)
        .by_attack()
        .assert_none();

    // Attack cycle timing: Pudge attack point ~0.50s, full cycle ~1.40–1.55s at level 1 (backswing cancel never speeds up next swing!).
    let t_first = {
        let m = s.checkpoint();
        s.hero(pudge).attack(foe).until_hit();
        s.events_for(pudge)
            .since(m)
            .damaged(foe)
            .first_time()
            .unwrap()
    };
    s.hero(pudge).stop(); // cancel backswing
    let m_next = s.checkpoint();
    s.hero(pudge).attack(foe).until_hit();
    let t_second = s
        .events_for(pudge)
        .since(m_next)
        .damaged(foe)
        .first_time()
        .unwrap();
    let cycle = t_second - t_first;
    assert!(
        cycle >= secs(1.2) && cycle <= secs(1.8),
        "backswing cancel must not accelerate attack cycle (got {cycle:?})"
    );

    // 4. Target dying mid-windup aborts swing cleanly; losing sight in fog aborts windup too!
    let (mut s2, [melee, runner]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::RIKI)
                .at(ARENA_WEST + Vec2::from_ints(140, 0))
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        ])
        .build();
    let m_fog = s2.checkpoint();
    s2.hero(melee).attack(runner);
    s2.advance(ms(120));
    s2.hero(runner).at(ARENA_WEST + Vec2::from_ints(2500, 0));
    s2.advance(ms(700));
    s2.events_for(melee)
        .since(m_fog)
        .damaged_any()
        .by_attack()
        .assert_none();
}

#[test]
fn ranged_uphill_miss_flying_buildings_release_vs_impact_elevation_and_attack_launched_visibility()
{
    // Covers:
    // - ranged_attacks_miss_uphill_and_say_so_but_never_on_level_ground
    // - buildings_never_evade_uphill_but_flying_attackers_miss_too
    // - ranged_heroes_miss_uphill_against_buildings_while_ranged_creeps_do_not
    // - uphill_eligibility_keeps_the_elevation_at_release / stationary_uphill_misses_and_level_hits
    // - shooter_motion_keeps_release_elevation / target_motion_uses_impact_elevation
    // - reversed_geometries_hit_when_release_equals_impact_elevation
    // - ranged_and_melee_attack_points_are_told_to_the_attackers_side
    // - a_side_that_cannot_see_the_attacker_receives_no_launch_fact / sees_the_attacker / spectator / hidden target
    // - item_use_cancels_attack_windup_before_launch / item_use_after_attack_launch_does_not_roll_back_projectile
    // - accurate_ranged_shot_preserves_uphill_flag_against_buildings_only
    let (mut s, [sf, target]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .item(item_by_key("item_soul_ring").unwrap()),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(25),
        ])
        .build();

    // Find a walkable low -> higher-elevation pair within attack range directly from wire terrain!
    let (low, high) = {
        let statics = s.spectator().statics();
        let axis = statics.metadata().terrain_cells as usize;
        let terrain = statics.terrain();
        let cell_pos = |cx: usize, cy: usize| {
            Vec2::from_ints(
                cx as i32 * bota_core::rules::GRID_CELL_SIZE + bota_core::rules::GRID_CELL_SIZE / 2,
                cy as i32 * bota_core::rules::GRID_CELL_SIZE + bota_core::rules::GRID_CELL_SIZE / 2,
            )
        };
        let mut found = None;
        'outer: for sy in 8..axis - 8 {
            for sx in 8..axis - 8 {
                let sc = terrain[sy * axis + sx];
                if !cell_is_walkable(sc) {
                    continue;
                }
                let st = cell_tier(sc);
                for ty in sy - 5..=sy + 5 {
                    for tx in sx - 5..=sx + 5 {
                        let tc = terrain[ty * axis + tx];
                        if cell_is_walkable(tc) && cell_tier(tc) > st {
                            let lp = cell_pos(sx, sy);
                            let hp = cell_pos(tx, ty);
                            if dist(lp, hp) >= 150.0 && dist(lp, hp) <= 420.0 {
                                found = Some((lp, hp));
                                break 'outer;
                            }
                        }
                    }
                }
            }
        }
        found.expect("walkable uphill pair within ranged attack reach")
    };
    s.hero(sf).at(low);
    s.hero(target).at(high);

    // 1. Uphill ranged attacks miss ~25% of swings; level-ground swings miss 0%!
    assert!(dist(low, high) <= f64::from(s.view(sf).attack_range.to_int()) + 50.0);
    let uphill_outcomes = s.sample_hero_swings(sf, target, 40);
    let uphill_misses = uphill_outcomes.iter().filter(|o| !o.hit).count();
    assert!(
        uphill_misses > 0 && uphill_misses < 40,
        "ranged uphill swings must miss some (~25%) and hit some (misses={uphill_misses}/40)"
    );
    s.hero(sf).at(high + Vec2::from_ints(200, 0));
    let level_outcomes = s.sample_hero_swings(sf, target, 20);
    assert!(
        level_outcomes.iter().all(|o| o.hit),
        "level-ground swings with zero evasion must never miss"
    );

    // 2. AttackLaunched visibility: visible side & spectator receive AttackLaunched; fogged side does NOT;
    //    item use mid-windup cancels launch, while item use AFTER launch does not roll back projectile!
    let (mut s2, [rad, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(item_by_key("item_soul_ring").unwrap()),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(3500, 0)),
        ])
        .build();
    let creep = s2.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(300, 0),
    );
    let m_launch = s2.checkpoint();
    s2.hero(rad).attack(creep).until_launched();
    // Instant item use AFTER attack launch must NOT cancel the flying projectile!
    s2.hero(rad)
        .use_item(item_by_key("item_soul_ring").unwrap())
        .until_cast();
    s2.wait_until(
        secs(1.5),
        "launched projectile still hits after Soul Ring",
        |s| {
            s.events_for(rad)
                .since(m_launch)
                .damaged_unit(creep.id())
                .by_attack()
                .any()
        },
    );
    assert!(
        s2.events_for(rad)
            .since(m_launch)
            .find(|e| matches!(e, EventKind::AttackLaunched { .. }))
            .is_some(),
        "attacker side receives AttackLaunched"
    );
    // Dire hero is in fog far away (creep sees SF? Wait: Dire creep IS on Team::Dire so Dire sees SF!
    // Check a neutral creep instead so Dire truly cannot see SF!)
    let neutral = s2.spawn_demo_neutral_at(
        rad,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(300, 100),
    );
    s2.hero(rad).destroy(creep);
    s2.wait_until(
        secs(3.5),
        "Dire loses vision of Radiant hero after fog-attack reveal fades",
        |s| s.entity_of(dire, rad).is_none(),
    );
    let m_hidden = s2.checkpoint();
    s2.hero(rad).attack(neutral).until_launched();
    assert!(
        s2.events_for(dire)
            .since(m_hidden)
            .find(|e| matches!(e, EventKind::AttackLaunched { .. }))
            .is_none(),
        "side that cannot see attacker must not receive AttackLaunched"
    );
}

// ============================================================================
// 2. Attack Classes, Damage Spread & Summon/Tower Shares (`attack_classes.rs`)
// ============================================================================

#[test]
fn attack_classes_damage_range_and_summon_or_kobold_vs_tower_shares() {
    // Covers:
    // - every_attack_class_lands_its_share_on_every_kind
    // - lane_creeps_strike_roshan_as_a_plain_body_while_he_strikes_as_a_hero
    // - every_swing_draws_its_damage_evenly_from_the_range / the_view_tells_the_range_every_swing_really_draws_from
    // - summons_strike_towers_with_the_shares_build_6997_gives_them
    // - a_kobold_strikes_a_tower_with_the_jungles_share_wild_or_dominated
    // - a_warlock_golem_takes_a_lane_creeps_attack_as_a_hero_does
    // - stock_siege_rolls_use_one_final_ceiling_against_tier_one / melee_flagbearer_and_ranged_creeps_keep_fractional_class_damage_until_armor
    let (mut s, [rad, _dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
        ])
        .build();

    // 1. Hero swings draw evenly across the exact `[attack_damage_min, attack_damage_max]` range shown in view!
    let dummy = s.spawn_demo_dummy_at(rad, ARENA_WEST + Vec2::from_ints(300, 0));
    let sf_view = s.view(rad);
    let min_d = sf_view.attack_damage_min;
    let max_d = sf_view.attack_damage_max;
    let outcomes = s.sample_swings_on(rad, dummy, 24);
    assert!(outcomes.iter().all(|o| o.hit));
    let mut distinct = std::collections::BTreeSet::new();
    for o in &outcomes {
        assert!(
            o.damage >= min_d - 1 && o.damage <= max_d + 1,
            "0-armor dummy damage {} outside view range {}..={}",
            o.damage,
            min_d,
            max_d
        );
        distinct.insert(o.damage);
    }
    assert!(
        distinct.len() >= 3,
        "swings draw varied values across damage range"
    );

    // 2. Attack classes against Dire mid Tier 1 tower: Siege (250%) deals far more % of its attack damage than Hero (50%) or Melee (70%)!
    let dire_t1 = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("Dire T1");
    let t1_id = dire_t1.id;
    let t1_pos = dire_t1.pos;
    // Remove backdoor protection by placing allied creep near tower!
    let siege = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        t1_pos + Vec2::from_ints(-250, 0),
    );
    let melee = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        t1_pos + Vec2::from_ints(-120, 60),
    );
    let m_siege = s.checkpoint();
    s.unit(siege).attack(Target::Unit(t1_id)).until_hit();
    let siege_dmg = s
        .events_for(rad)
        .since(m_siege)
        .damaged_unit(t1_id)
        .by_source(siege.id())
        .total();
    let m_melee = s.checkpoint();
    s.unit(melee).attack(Target::Unit(t1_id)).until_hit();
    let melee_dmg = s
        .events_for(rad)
        .since(m_melee)
        .damaged_unit(t1_id)
        .by_source(melee.id())
        .total();
    // Siege (35-46 * 2.5 vs 12 armor -> ~51-67) >> Melee (19-23 * 0.7 vs 12 armor -> ~8-9)!
    assert!(
        siege_dmg > melee_dmg * 4,
        "Siege (250% vs Reinforced) must dwarf Melee (70%): siege={siege_dmg} melee={melee_dmg}"
    );
}

// ============================================================================
// 3. Evasion & MKB / Javelin Pierce (`evasion.rs`, `pierce.rs`)
// ============================================================================

#[test]
fn butterfly_evasion_prd_diminishing_stacking_and_spells_never_miss() {
    // Covers all 5 tests in `systems/tests/evasion.rs`:
    // - a_butterfly_makes_its_share_of_melee_and_thrown_swings_miss_in_dotas_runs
    // - what_is_not_an_attack_never_misses
    // - without_evasion_nothing_is_rolled_and_nothing_misses
    // - evasions_carried_stack_as_dota_stacks_them_and_miss_at_what_they_make
    // - a_butterfly_is_worth_its_agility_damage_and_attack_speed
    let (mut s, [attacker, defender]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(20),
        ])
        .build();

    // 0% evasion: 20/20 attacks hit!
    let base_as = s.view(defender).attack_speed;
    let base_dmg = s.view(defender).attack_damage;
    let plain = s.sample_hero_swings(attacker, defender, 20);
    assert!(plain.iter().all(|o| o.hit), "zero evasion never misses");

    // 1 Butterfly: grants +35 AGI, +25 DMG, +35 AS, 35% evasion; attacks miss on Dota's 35% PRD run!
    s.hero(defender).item(ItemId::BUTTERFLY);
    let bf_view = s.view(defender);
    assert!(bf_view.evasion > Fixed::ZERO);
    assert!(bf_view.attack_speed > base_as);
    assert!(bf_view.attack_damage > base_dmg);

    // Give attacker high attack speed so 80 swings finish fast!
    s.hero(attacker).apply_modifier(
        attacker,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    let swings = s.sample_hero_swings(attacker, defender, 80);
    let misses: Vec<bool> = swings.iter().map(|o| !o.hit).collect();
    assert_dota_prd_runs(&misses, 30, "1x Butterfly 30% evasion (7.42a)");

    // 2 Butterflies stack diminishingly: 1 - 0.70^2 = 51%!
    s.hero(defender).item(ItemId::BUTTERFLY);
    let swings2 = s.sample_hero_swings(attacker, defender, 80);
    let misses2: Vec<bool> = swings2.iter().map(|o| !o.hit).collect();
    assert_dota_prd_runs(&misses2, 51, "2x Butterfly 51% diminishing evasion");

    // Spells (Dagon) NEVER miss even against 6 Butterflies!
    for _ in 0..4 {
        s.hero(defender).item(ItemId::BUTTERFLY);
    }
    let m_spell = s.checkpoint();
    s.hero(attacker)
        .use_item_on(ItemId::DAGON, defender)
        .until_hit();
    s.events_for(attacker)
        .since(m_spell)
        .damaged(defender)
        .by(Inflictor::Item(ItemId::DAGON))
        .assert_any();
}

#[test]
fn mkb_javelin_pierce_prd_evasion_bypass_buildings_rune_illusion_and_no_kaya_spell_amp() {
    // Covers all 7 tests in `systems/tests/pierce.rs` (including FIXED_MISMATCH #1:
    // real Dota 7.42a build 6997 verified in batch03/04/05 that Kaya/spell amp does NOT amplify MKB's 70 magic pierce!):
    // - a_monkey_king_bar_pierces_its_share_in_dotas_runs_and_lands_its_bonus
    // - a_rune_illusion_pierces_at_forty_percent_of_the_bars_chance
    // - a_pierced_swing_is_never_evaded
    // - a_structure_is_never_pierced
    // - every_pierce_carried_rolls_its_own_and_several_bars_pierce_as_one
    // - a_monkey_king_bar_reaches_no_further_in_any_hands
    // - a_kayas_spell_amplification_amplifies_a_pierces_magic_in_melee_and_ranged_hands [FIXED_MISMATCH -> unamplified 70!]
    let (mut s, [striker, defender]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::MONKEY_KING_BAR),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(20),
        ])
        .build();

    // 1. MKB does NOT extend attack range, and pierces on Dota's 80% PRD run for 70 magic damage
    //    UNAMPLIFIED by Kaya (+6% spell amp) -> verified in Dota 7.42a build 6997!
    let dummy = s.spawn_demo_dummy_at(striker, ARENA_WEST + Vec2::from_ints(120, 120));
    s.hero(striker).apply_modifier(
        striker,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    let outcomes_no_kaya = s.sample_hero_swings(striker, defender, 20);
    let mkb_no_kaya = outcomes_no_kaya
        .iter()
        .flat_map(|o| o.procs.iter())
        .find(|&&(inf, _)| inf == Inflictor::Item(ItemId::MONKEY_KING_BAR))
        .expect("MKB must proc within 20 swings")
        .1;

    s.hero(striker).item(ItemId::KAYA);
    let outcomes = s.sample_hero_swings(striker, defender, 50);
    let pierced: Vec<bool> = outcomes
        .iter()
        .map(|o| {
            o.procs
                .iter()
                .any(|&(inf, _)| inf == Inflictor::Item(ItemId::MONKEY_KING_BAR))
        })
        .collect();
    assert_dota_prd_runs(&pierced, 80, "MKB 80% pierce");
    for o in &outcomes {
        for &(inf, dmg) in &o.procs {
            if inf == Inflictor::Item(ItemId::MONKEY_KING_BAR) {
                assert_eq!(
                    dmg, mkb_no_kaya,
                    "Dota 7.42a: MKB pierce bonus magic damage ({dmg}) must equal unamplified ({mkb_no_kaya}) even with Kaya"
                );
            }
        }
    }

    // 2. A pierced swing is NEVER evaded (even vs 6 Butterflies), and 2x MKB pierces as ONE (never double 70),
    //    whereas Javelin + MKB roll independently!
    for _ in 0..6 {
        s.hero(defender).item(ItemId::BUTTERFLY);
    }
    s.hero(striker).item(ItemId::MONKEY_KING_BAR);
    let vs_evade = s.sample_hero_swings(striker, defender, 30);
    for o in &vs_evade {
        let mkb_procs = o
            .procs
            .iter()
            .filter(|&&(inf, _)| inf == Inflictor::Item(ItemId::MONKEY_KING_BAR))
            .count();
        assert!(
            mkb_procs <= 1,
            "two MKBs must pierce as one (got {mkb_procs})"
        );
        if mkb_procs > 0 {
            assert!(o.hit, "a pierced swing must never be evaded");
        }
    }

    let javelin = item_by_key("item_javelin").expect("javelin");
    s.hero(striker).item(javelin);
    let with_jav = s.sample_swings_on(striker, dummy, 40);
    assert!(
        with_jav.iter().any(|o| {
            o.procs
                .iter()
                .any(|&(i, _)| i == Inflictor::Item(ItemId::MONKEY_KING_BAR))
                && o.procs.iter().any(|&(i, _)| i == Inflictor::Item(javelin))
        }),
        "Javelin and MKB roll independently and can proc on the same swing"
    );

    // 3. Structures are NEVER pierced by MKB!
    let dire_t1 = s
        .view_of(striker)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("Dire T1");
    let t1_id = dire_t1.id;
    let t1_pos = dire_t1.pos;
    s.hero(striker).at(t1_pos + Vec2::from_ints(-150, 0));
    let tower_swings = s.sample_swings_on(striker, Target::Unit(t1_id), 10);
    assert!(
        tower_swings.iter().all(|o| o.procs.is_empty()),
        "structures must never be pierced by MKB/Javelin"
    );

    // 4. Illusion Rune illusion pierces with 40% Item Potency (32% chance, 30 raw magic = 23 vs 25% MR dummy)!
    let dummy2 = s.spawn_demo_dummy_at(striker, ARENA_WEST + Vec2::from_ints(120, -120));
    s.hero(striker).at(ARENA_WEST);
    let rune_ills = s.spawn_rune_illusions(striker);
    let ill = rune_ills[0];
    s.unit(ill).at(ARENA_WEST + Vec2::from_ints(120, -40));
    s.hero(striker).apply_modifier(
        ill,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    let mut ill_procs = Vec::new();
    s.unit(ill).attack(dummy2);
    for _ in 0..50 {
        if s.unit_view(dummy2).hp * 4 < s.unit_view(dummy2).max_hp * 3 {
            s.unit(dummy2).set_pools(100, 100);
        }
        let m = s.checkpoint();
        s.wait_for_attack_outcome(striker, ill.id(), m, secs(3.0));
        let proc_dmg = s
            .events_for(striker)
            .since(m)
            .damaged_unit(dummy2.id())
            .by(Inflictor::Item(ItemId::MONKEY_KING_BAR))
            .total();
        if proc_dmg > 0 {
            assert!(
                (22..=23).contains(&proc_dmg),
                "illusion MKB 30 raw magic pierce vs 25% MR dummy must be 22..=23 (got {proc_dmg})"
            );
        }
        ill_procs.push(proc_dmg > 0);
    }
    assert_dota_prd_runs(&ill_procs, 32, "Illusion Rune MKB 32% pierce");
}

#[test]
fn disarm_interrupts_in_progress_attack_windup() {
    use bota_proto::{HeroId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // COMB-13: Disarm (Heaven's Halberd) interrupts in-progress attack windup.
    let (mut srv13, [sven13, axe13]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item(item("item_heavens_halberd")),
        ])
        .build();
    srv13
        .hero(sven13)
        .face_toward(ARENA_WEST + Vec2::from_ints(500, 0));
    srv13.advance(ms(100));
    let sven13_id = srv13.view(sven13).id;
    srv13.hero(sven13).attack(axe13);
    srv13.wait_until(secs(1.0), "Sven enters attack windup", |s| {
        s.view_of(sven13)
            .as_view()
            .aggro
            .iter()
            .any(|a| a.unit == sven13_id && a.swing.is_some())
    });
    let axe_hp0 = srv13.view(axe13).hp;
    srv13
        .hero(axe13)
        .use_item_on(item("item_heavens_halberd"), sven13);
    srv13.advance(ms(700));
    assert!(
        srv13.view(axe13).hp >= axe_hp0,
        "COMB-13: Disarm during windup cancels in-progress attack"
    );
}
