//! Core attacks, range leeway, aborts, backswing cycle, uphill miss, attack classes,
//! attack-launch visibility, evasion, MKB/Javelin pierce, and disarm windup interruption.

use dotaoss_proto::Cheat;
use dotaoss_proto::EntityId;
use dotaoss_proto::EventKind;
use dotaoss_proto::ReplayRecord;
use dotaoss_proto::ServerMsg;
use dotaoss_proto::Target;
use dotaoss_scenarios::Build as _;
use std::cell::RefCell;
use std::collections::BTreeSet;

use dotaoss_core::{NeutralKind, cell_is_walkable, cell_tier, rules::GRID_CELL_SIZE};
use dotaoss_proto::{
    AbilityId, CreepTier, DamageKind, Fixed, HeroId, ItemId, ModifierSpec, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, IntoTarget, Seat, SeatHandle, TestServer, arena_east,
    arena_offset, assert_dota_prd_runs, dist, item, offset,
};

fn boost_attack_speed(s: &mut TestServer, caster: SeatHandle, target: impl IntoTarget) {
    s.hero(caster).apply_modifier(
        target,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        30.s(),
    );
}

#[test]
fn attack_leeway_escape_abort_stop_cancel_and_backswing_cycle() {
    let (mut s, [pudge, foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::SVEN).east(140)])
            .facing_each_other()
            .build();

    // 1. Melee attack leeway: target moves slightly outside range mid-windup (within 250u) -> still connects.
    let log = s.measure(pudge, |s| {
        s.hero(pudge).attack(foe);
        s.advance(150.ms());
        s.hero(foe).at(arena_east(260));
        s.wait_for_damage_on(pudge, foe, 1.2.s());
    });
    log.damaged(foe).by_attack().assert_any();

    // 2. Target escapes beyond leeway mid-windup -> swing is abandoned.
    s.hero(pudge).at(ARENA_WEST).stop();
    s.hero(foe).at(arena_east(140)).stop();
    s.advance(2.s());
    let log = s.measure(pudge, |s| {
        s.hero(pudge).attack(foe);
        s.advance(120.ms());
        s.hero(foe).at(arena_east(700));
        s.advance(700.ms());
    });
    log.damaged(foe).by_attack().assert_none();

    // 3. Stop mid-windup cancels the swing.
    s.hero(pudge).at(ARENA_WEST).stop();
    s.hero(foe).at(arena_east(140)).stop();
    s.advance(2.s());
    let log = s.measure(pudge, |s| {
        s.hero(pudge).attack(foe);
        s.advance(150.ms());
        s.hero(pudge).stop();
        s.advance(600.ms());
    });
    log.damaged(foe).by_attack().assert_none();

    // 4. Backswing cancel does not accelerate the next swing (~1.40–1.55s cycle at L1).
    let t_first = s
        .measure(pudge, |s| {
            s.hero(pudge).attack(foe).until_hit();
        })
        .damaged(foe)
        .first_time()
        .unwrap();
    s.hero(pudge).stop();
    let t_second = s
        .measure(pudge, |s| {
            s.hero(pudge).attack(foe).until_hit();
        })
        .damaged(foe)
        .first_time()
        .unwrap();
    let cycle = t_second - t_first;
    assert!(
        (1.2.s()..=1.8.s()).contains(&cycle),
        "backswing cancel must not accelerate attack cycle (got {cycle:?})"
    );
}

#[test]
fn attack_aborts_when_target_leaves_vision_in_fog() {
    let (mut s, [melee, runner]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE),
        Seat::dire(HeroId::RIKI)
            .east(140)
            .level(6)
            .learn(AbilityId::CLOAK_AND_DAGGER, 1),
    ])
    .with_fog()
    .facing_each_other()
    .build();

    let log = s.measure(melee, |s| {
        s.hero(melee).attack(runner);
        s.advance(120.ms());
        s.hero(runner).at(arena_east(2500));
        s.advance(700.ms());
    });
    log.damaged_any().by_attack().assert_none();
}

#[test]
fn ranged_uphill_attacks_miss_while_level_ground_hits() {
    let (mut s, [sf, target]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .item("item_soul_ring"),
        Seat::dire(HeroId::PUDGE).east(200).level(25),
    ])
    .with_spectator()
    .facing_each_other()
    .build();

    // Find a walkable low -> higher-elevation pair within ranged attack reach from wire terrain.
    let (low, high) = {
        let statics = s.spectator().statics();
        let axis = statics.metadata().terrain_cells as usize;
        let terrain = statics.terrain();
        let cell_pos = |cx: usize, cy: usize| {
            Vec2::from_ints(
                cx as i32 * GRID_CELL_SIZE + GRID_CELL_SIZE / 2,
                cy as i32 * GRID_CELL_SIZE + GRID_CELL_SIZE / 2,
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
                            let (lp, hp) = (cell_pos(sx, sy), cell_pos(tx, ty));
                            if (150.0..=420.0).contains(&dist(lp, hp)) {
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

    assert!(dist(low, high) <= f64::from(s.view(sf).attack_range.to_int()) + 50.0);
    let uphill_misses = s
        .sample_hero_swings(sf, target, 40)
        .iter()
        .filter(|o| !o.hit)
        .count();
    // Each swing rolls the 25% uphill miss on its own (true random): any count from 0 to 40 is in
    // the distribution. The seeded run is deterministic and checks both outcomes occur.
    assert!(
        (1..40).contains(&uphill_misses),
        "ranged uphill swings must miss some (~25%) and hit some (misses={uphill_misses}/40)"
    );
    s.hero(sf).at(offset(high, 200, 0));
    assert!(
        s.sample_hero_swings(sf, target, 20).iter().all(|o| o.hit),
        "level-ground swings with zero evasion must never miss"
    );
}

#[test]
fn attack_launched_visibility_and_post_launch_item_preserves_projectile() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_soul_ring"),
        Seat::dire(HeroId::PUDGE).east(3500),
    ])
    .with_fog()
    .with_spectator()
    .facing_each_other()
    .build();

    let creep = s.spawn_demo_melee_creep(rad, Team::Dire, arena_east(300));
    let m_launch = s.checkpoint();
    s.hero(rad).attack(creep).until_launched();
    // Instant item use AFTER attack launch must not roll back the flying projectile.
    s.hero(rad).use_item("item_soul_ring").until_cast();
    s.wait_until(
        1.5.s(),
        "launched projectile still hits after Soul Ring",
        |s| {
            s.events_for(rad)
                .since(m_launch)
                .damaged(creep)
                .by_attack()
                .any()
        },
    );
    s.events_for(rad)
        .since(m_launch)
        .attack_launched()
        .assert_any();

    // Attack a neutral creep while Dire cannot see Radiant -> Dire receives no AttackLaunched.
    let neutral = s.spawn_demo_neutral_at(rad, NeutralKind::Kobold, arena_offset(300, 100));
    s.hero(rad).destroy(creep);
    s.wait_until(
        3.5.s(),
        "Dire loses vision of Radiant hero after fog-attack reveal fades",
        |s| !s.can_see(dire, rad),
    );
    let m_hidden = s.checkpoint();
    s.hero(rad).attack(neutral).until_launched();
    s.events_for(dire)
        .since(m_hidden)
        .attack_launched()
        .assert_none();
}

#[test]
fn attack_classes_damage_range_and_siege_vs_melee_tower_shares() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
    ])
    .build();

    // 1. Hero swings draw evenly across [attack_damage_min, attack_damage_max].
    let dummy = s.spawn_demo_dummy_at(rad, arena_east(300));
    let (min_d, max_d) = (s.view(rad).attack_damage_min, s.view(rad).attack_damage_max);
    let outcomes = s.sample_swings_on(rad, dummy, 24);
    assert!(outcomes.iter().all(|o| o.hit));
    let mut distinct = BTreeSet::new();
    for o in &outcomes {
        assert!(
            o.damage >= min_d - 1 && o.damage <= max_d + 1,
            "0-armor dummy damage {} outside view range {min_d}..={max_d}",
            o.damage
        );
        distinct.insert(o.damage);
    }
    assert!(
        distinct.len() >= 3,
        "swings draw varied values across damage range"
    );

    // 2. Siege (250% vs Reinforced) dwarfs Melee (70% vs Reinforced) against Dire mid Tier 1 tower.
    let dire_t1 = s.tower(rad, Team::Dire, 1, 1);
    let t1_pos = s.unit_view(dire_t1).pos;
    let siege = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        offset(t1_pos, -250, 0),
    );
    let melee = s.spawn_demo_melee_creep(rad, Team::Radiant, offset(t1_pos, -120, 60));
    let siege_dmg = s
        .measure(rad, |s| {
            s.unit(siege).attack(dire_t1).until_hit();
        })
        .damaged(dire_t1)
        .by_source(siege.id())
        .total();
    let melee_dmg = s
        .measure(rad, |s| {
            s.unit(melee).attack(dire_t1).until_hit();
        })
        .damaged(dire_t1)
        .by_source(melee.id())
        .total();
    assert!(
        siege_dmg > melee_dmg * 4,
        "Siege (250% vs Reinforced) must dwarf Melee (70%): siege={siege_dmg} melee={melee_dmg}"
    );
}

#[test]
fn butterfly_evasion_prd_diminishing_stacking_and_spells_never_miss() {
    let (mut s, [attacker, defender]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(10).item(ItemId::DAGON),
        Seat::dire(HeroId::SVEN).east(120).level(20),
    ])
    .build();

    let (base_as, base_dmg) = (
        s.view(defender).attack_speed,
        s.view(defender).attack_damage,
    );
    assert!(
        s.sample_hero_swings(attacker, defender, 20)
            .iter()
            .all(|o| o.hit),
        "zero evasion never misses"
    );

    // 1x Butterfly: 30% evasion (7.42a) + AGI/DMG/AS stats.
    s.hero(defender).item(ItemId::BUTTERFLY);
    let bf = s.view(defender);
    assert!(bf.evasion > Fixed::ZERO && bf.attack_speed > base_as && bf.attack_damage > base_dmg);

    boost_attack_speed(&mut s, attacker, attacker);
    let misses: Vec<bool> = s
        .sample_hero_swings(attacker, defender, 80)
        .iter()
        .map(|o| !o.hit)
        .collect();
    assert_dota_prd_runs(&misses, 30, "1x Butterfly 30% evasion (7.42a)");

    // 2x Butterfly: 1 - 0.70^2 = 51% diminishing evasion.
    s.hero(defender).item(ItemId::BUTTERFLY);
    let misses2: Vec<bool> = s
        .sample_hero_swings(attacker, defender, 80)
        .iter()
        .map(|o| !o.hit)
        .collect();
    assert_dota_prd_runs(&misses2, 51, "2x Butterfly 51% diminishing evasion");

    // Spells (Dagon) never miss even against 6 Butterflies.
    s.hero(defender).items(&[ItemId::BUTTERFLY; 4]);
    let hit = s
        .hero(attacker)
        .use_item_on(ItemId::DAGON, defender)
        .until_hit_on(defender);
    hit.damaged(defender).by_item(ItemId::DAGON).assert_any();
}

#[test]
fn mkb_pierce_prd_unamplified_by_kaya_evasion_bypass_javelin_and_towers() {
    let (mut s, [striker, defender]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(10)
            .item(ItemId::MONKEY_KING_BAR),
        Seat::dire(HeroId::SVEN).east(120).level(20),
    ])
    .facing_each_other()
    .build();

    let dummy = s.spawn_demo_dummy_at(striker, arena_offset(120, 120));
    boost_attack_speed(&mut s, striker, striker);

    // Dota 7.42a build 6997: Kaya does NOT amplify MKB's 70 magic pierce. A pierce is the attack's
    // own damage and names no item (build 7029).
    let mkb_no_kaya = *s
        .sample_hero_swings(striker, defender, 20)
        .iter()
        .flat_map(|o| o.pierces.iter())
        .next()
        .expect("MKB must proc within 20 swings");

    s.hero(striker).item(ItemId::KAYA);
    let outcomes = s.sample_hero_swings(striker, defender, 50);
    let pierced: Vec<bool> = outcomes.iter().map(|o| !o.pierces.is_empty()).collect();
    assert_dota_prd_runs(&pierced, 80, "MKB 80% pierce");
    for &dmg in outcomes.iter().flat_map(|o| o.pierces.iter()) {
        assert_eq!(
            dmg, mkb_no_kaya,
            "Dota 7.42a: MKB pierce damage ({dmg}) must stay unamplified ({mkb_no_kaya}) with Kaya"
        );
    }
    assert!(outcomes.iter().all(|o| o.procs.is_empty()));

    // Pierced swing is never evaded (vs 6 Butterflies), 2x MKB pierces as one, Javelin rolls independently.
    s.hero(defender).items(&[ItemId::BUTTERFLY; 6]);
    s.hero(striker).item(ItemId::MONKEY_KING_BAR);
    for o in s.sample_hero_swings(striker, defender, 30) {
        let mkb_procs = o.pierces.len();
        assert!(
            mkb_procs <= 1,
            "two MKBs must pierce as one (got {mkb_procs})"
        );
        if mkb_procs > 0 {
            assert!(o.hit, "a pierced swing must never be evaded");
        }
    }

    // Of the two pierces of a swing one is MKB's 70 and the other a Javelin's 60.
    s.hero(striker).item("item_javelin");
    assert!(
        s.sample_swings_on(striker, dummy, 40)
            .iter()
            .any(|o| matches!(o.pierces[..], [one, other] if one != other)),
        "Javelin and MKB roll independently and can proc on the same swing"
    );

    // Structures are never pierced by MKB/Javelin.
    let dire_t1 = s.tower(striker, Team::Dire, 1, 1);
    let t1_pos = s.unit_view(dire_t1).pos;
    s.hero(striker).at(offset(t1_pos, -150, 0));
    assert!(
        s.sample_swings_on(striker, dire_t1, 10)
            .iter()
            .all(|o| o.procs.is_empty() && o.pierces.is_empty()),
        "structures must never be pierced by MKB/Javelin"
    );
}

#[test]
fn mkb_rune_illusion_pierces_at_forty_percent_potency() {
    // Illusion Rune illusion pierces with 40% item potency (32% chance, 30 raw magic = 22..=23 vs 25% MR dummy).
    let (mut s, [striker, _defender]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(10)
            .item(ItemId::MONKEY_KING_BAR),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .build();

    let dummy = s.spawn_demo_dummy_at(striker, arena_offset(120, -120));
    let ills = s.spawn_rune_illusions(striker);
    let ill = ills[0];
    s.unit(ills[1]).at(arena_offset(-400, 0)).hold();
    s.unit(ill).at(arena_offset(120, -40));
    boost_attack_speed(&mut s, striker, ill);
    s.unit(ill).attack(dummy);

    let mut ill_procs = Vec::with_capacity(50);
    for _ in 0..50 {
        if s.unit_view(dummy).hp * 4 < s.unit_view(dummy).max_hp * 3 {
            s.unit(dummy).set_pools(100, 100);
        }
        let m = s.checkpoint();
        s.wait_for_attack_outcome(striker, ill.id(), m, 3.s());
        let proc_dmg = s
            .events_for(striker)
            .since(m)
            .damaged(dummy)
            .by_attack()
            .kind(DamageKind::Magical)
            .total();
        if proc_dmg > 0 {
            // `bonus_chance_damage_illu` 30 Magical through the dummy's 25%: 22.5, whole 22 or 23.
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
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).facing(arena_east(500)),
        Seat::dire(HeroId::AXE)
            .east(120)
            .item("item_heavens_halberd"),
    ])
    .build();

    let sven_id = s.view(sven).id;
    s.hero(sven).attack(axe);
    s.wait_until(1.s(), "Sven enters attack windup", |s| {
        s.view_of(sven)
            .as_view()
            .aggro
            .iter()
            .any(|a| a.unit == sven_id && a.swing.is_some())
    });
    let axe_hp0 = s.view(axe).hp;
    s.hero(axe).use_item_on("item_heavens_halberd", sven);
    s.advance(700.ms());
    assert!(
        s.view(axe).hp >= axe_hp0,
        "Disarm during windup cancels in-progress attack"
    );
}

#[test]
fn spirit_bear_receives_hero_defense_class_against_piercing_ranged_creep() {
    let (mut s, [ld, _dire]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive().held(),
        Seat::dire(HeroId::AXE).east(900).passive().held(),
    ])
    .build();
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, AbilityId::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.hero(ld).at(arena_east(-300)).hold();
    s.unit(bear).at(ARENA_WEST).hold();
    let ranged = s.spawn_demo_lane_creep(
        ld,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        arena_east(250),
    );
    s.advance(33.ms());
    let mark = s.checkpoint();
    // Spirit Bear has innate 50% melee damage block (16), which can fully absorb a ranged creep's
    // 10..=14 Piercing hit; advance through several swings to observe unblocked hits and verify
    // each unblocked hit still matches Hero defense class (10..=14).
    s.unit(ranged).attack(bear);
    s.advance(12.s());
    s.unit(ranged).hold();
    let unblocked_hits: Vec<i32> = s
        .events_for(ld)
        .since(mark)
        .damaged(bear)
        .by_attack()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { amount, .. } if amount > 0 => Some(amount),
            _ => None,
        })
        .collect();
    assert!(
        !unblocked_hits.is_empty(),
        "ranged creep must land at least one unblocked hit on Spirit Bear over 12s"
    );
    let interval = Interval::data(
        "ranged creep 21..=26 × 50% Piercing-vs-Hero at L1 Spirit Bear -0.25 armor",
        10..=14,
    );
    for &hit in &unblocked_hits {
        interval.assert_contains(hit, "unblocked ranged creep hit on Spirit Bear");
    }
}

#[test]
fn visage_familiar_receives_hero_defense_class_against_piercing_ranged_creep() {
    let (mut s, [vis, _dire]) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .level(6)
            .learn(AbilityId::SUMMON_FAMILIARS, 1)
            .passive()
            .held(),
        Seat::dire(HeroId::AXE).east(900).passive().held(),
    ])
    .build();
    s.hero(vis).cast(AbilityId::SUMMON_FAMILIARS).until_cast();
    let fam = s.summoned(
        vis,
        AbilityId::SUMMON_FAMILIARS,
        "npc_dota_visage_familiar1",
        0,
    );
    s.hero(vis).at(arena_east(-300)).hold();
    s.unit(fam).at(ARENA_WEST).hold();
    let ranged = s.spawn_demo_lane_creep(
        vis,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        arena_east(250),
    );
    s.advance(33.ms());
    let mark = s.checkpoint();
    s.unit(ranged).attack(fam).until_damage_on(fam);
    s.unit(ranged).hold();
    s.observe_damage_since(mark, fam)
        .by_attack()
        .assert_in(Interval::data(
            "ranged creep 21..=26 × 50% Piercing-vs-Hero at 0..=2 armor",
            9..=13,
        ));
}

#[test]
fn brewmaster_earth_brewling_receives_hero_defense_class_against_piercing_ranged_creep() {
    let (mut s, [bm, _dire]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER)
            .level(6)
            .learn(AbilityId::PRIMAL_SPLIT, 1)
            .passive()
            .held(),
        Seat::dire(HeroId::AXE).east(900).passive().held(),
    ])
    .build();
    s.hero(bm).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    let earth = s.summoned(
        bm,
        AbilityId::PRIMAL_SPLIT,
        "npc_dota_brewmaster_earth_1",
        0,
    );
    s.unit(earth).at(ARENA_WEST).hold();
    let ranged = s.spawn_demo_lane_creep(
        bm,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        arena_east(250),
    );
    s.advance(33.ms());
    let mark = s.checkpoint();
    s.unit(ranged).attack(earth).until_damage_on(earth);
    s.unit(ranged).hold();
    s.observe_damage_since(mark, earth)
        .by_attack()
        .assert_in(Interval::data(
            "ranged creep 21..=26 × 50% Piercing-vs-Hero at L1 Earth Brewling 3 armor",
            8..=12,
        ));
}

#[test]
fn necronomicon_warrior_uses_runty_and_archer_uses_piercing_attack_class() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .item("item_demonicon")
            .passive()
            .held(),
        Seat::dire(HeroId::LION)
            .east(300)
            .pools(100, 0)
            .passive()
            .held(),
    ])
    .build();
    s.hero(sven).use_item("item_demonicon").until_cast();
    let warrior = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 0);
    let warrior2 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 1);
    let archer = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 0);
    let archer2 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 1);
    s.hero(sven).at(arena_east(-350)).hold();
    s.unit(warrior2).at(arena_east(-250)).hold();
    s.unit(archer2)
        .at(arena_east(-250) + Vec2::from_ints(0, 180))
        .hold();
    s.unit(archer).at(arena_east(-150)).hold();
    s.unit(warrior).at(arena_east(180)).hold();

    // 1. Necronomicon Warrior (Runty: 75% vs Hero) attacking 0-mana Lion (3.00 armor).
    let m1 = s.checkpoint();
    s.unit(warrior).attack(lion).until_damage_on(lion);
    s.unit(warrior)
        .at(arena_east(-150) + Vec2::from_ints(0, 180))
        .hold();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Necro Warrior 127..=142 × 75% Runty-vs-Hero at 3 armor",
            78..=92,
        ));

    // 2. Necronomicon Archer (Piercing: 50% vs Hero) attacking Lion (3.00 armor).
    s.unit(archer).at(ARENA_WEST).hold();
    let m2 = s.checkpoint();
    s.unit(archer).attack(lion).until_damage_on(lion);
    s.unit(archer).hold();
    s.observe_damage_since(m2, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Necro Archer 126..=136 × 50% Piercing-vs-Hero at 3 armor",
            51..=60,
        ));

    // 3. Necronomicon Archer (Piercing: 150% vs Basic) attacking Dire melee creep (2 armor).
    let creep = s.spawn_demo_lane_creep(
        sven,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(220, 220),
    );
    s.advance(33.ms());
    let m3 = s.checkpoint();
    s.unit(archer).attack(creep).until_damage_on(creep);
    s.unit(archer).hold();
    s.observe_damage_since(m3, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Necro Archer 126..=136 × 150% Piercing-vs-Basic at 2 armor",
            165..=186,
        ));
}

#[test]
fn venomancer_plague_ward_uses_piercing_attack_class() {
    let (mut s, [veno, lion]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(7)
            .learn(AbilityId::PLAGUE_WARD, 4)
            .passive()
            .held(),
        Seat::dire(HeroId::LION).east(300).passive().held(),
    ])
    .build();
    s.hero(veno)
        .cast_on(AbilityId::PLAGUE_WARD, arena_east(100))
        .until_cast();
    let ward = s.summoned(
        veno,
        AbilityId::PLAGUE_WARD,
        "npc_dota_venomancer_plague_ward",
        0,
    );

    // 1. Plague Ward (Piercing: 50% vs Hero) attacking Lion (3.00 armor).
    let m1 = s.checkpoint();
    s.unit(ward).attack(lion).until_damage_on(lion);
    s.unit(ward).hold();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Plague Ward L4 38..=42 × 50% Piercing-vs-Hero at 3 armor",
            15..=19,
        ));

    // 2. Plague Ward (Piercing: 150% vs Basic) attacking Dire melee creep (2 armor).
    let creep = s.spawn_demo_lane_creep(
        veno,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        arena_east(100) + Vec2::from_ints(0, 220),
    );
    s.advance(33.ms());
    let m2 = s.checkpoint();
    s.unit(ward).attack(creep).until_damage_on(creep);
    s.unit(ward).hold();
    s.observe_damage_since(m2, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Plague Ward L4 38..=42 × 150% Piercing-vs-Basic at 2 armor",
            50..=58,
        ));
}

const RIVER: Vec2 = Vec2::from_ints(8814, 9200);

const BANK: Vec2 = Vec2::from_ints(9214, 9470);

const RIVER_TOO: Vec2 = Vec2::from_ints(9014, 9400);

const MISS_BLOWS: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Blow {
    Landed,
    Missed,
}

struct MissOutcome {
    attacker_blows: Vec<Blow>,
    target_blows: Vec<Blow>,
    miss_only_hp_drops: usize,
    spectator_misses: usize,
    replay_misses: usize,
}

fn blows_for(events: &[EventKind], source: EntityId, target: EntityId) -> Vec<Blow> {
    events
        .iter()
        .filter_map(|e| match e {
            EventKind::Damaged {
                source: Some(by),
                target: at,
                ..
            } if *by == source && *at == target => Some(Blow::Landed),
            EventKind::Missed {
                source: Some(by),
                target: at,
            } if *by == source && *at == target => Some(Blow::Missed),
            _ => None,
        })
        .collect()
}

fn min_phys_damage(s: &mut TestServer, seat: SeatHandle) {
    s.hero(seat).invulnerable(true).cheat(Cheat::ApplyModifier {
        target: Target::None,
        spec: dotaoss_proto::BoundedModifierSpec::new(ModifierSpec {
            physical_damage: ModifierSpec::MIN_SCALE,
            ..ModifierSpec::NOMINAL
        })
        .expect("bounded spec"),
        ticks: dotaoss_proto::ModifierTicks::of::<{ dotaoss_proto::MAX_MODIFIER_TICKS }>(),
    });
}

fn play_miss_scene(attacker_at: Vec2, target_at: Vec2, target_items: &[ItemId]) -> MissOutcome {
    let target_spec = target_items
        .iter()
        .fold(Seat::dire(HeroId::SHADOW_FIEND).at(target_at), |sp, &it| {
            sp.item(it)
        });
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .with_replay_parity()
        .seed(5)
        .seats([Seat::rad(HeroId::SHADOW_FIEND).at(attacker_at), target_spec])
        .build();
    min_phys_damage(&mut s, rad);

    let (rad_me, rad_foe) = (
        s.entity_of(rad, rad).unwrap(),
        s.entity_of(rad, dire).unwrap(),
    );
    let (dire_me, dire_foe) = (
        s.entity_of(dire, dire).unwrap(),
        s.entity_of(dire, rad).unwrap(),
    );
    let (att_b, tgt_b) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
    let (miss_hp, spec_m) = (RefCell::new(0usize), RefCell::new(0usize));
    let last_hp = RefCell::new(s.view(dire).hp);
    let (r_seq, d_seq) = (RefCell::new(s.checkpoint()), RefCell::new(s.checkpoint()));

    s.hero(rad).attack(dire);
    s.wait_until(60.s(), "40 attack blows resolve", |s| {
        let (cur_hp, prev_hp) = (s.view(dire).hp, *last_hp.borrow());
        let r_ev: Vec<_> = s.events_for(rad).since(*r_seq.borrow()).all().map(|e| e.kind.clone()).collect();
        *r_seq.borrow_mut() = s.checkpoint();
        let r_step = blows_for(&r_ev, rad_me, rad_foe);
        if !r_step.is_empty() && r_step.iter().all(|b| *b == Blow::Missed) && cur_hp < prev_hp {
            *miss_hp.borrow_mut() += 1;
        }
        att_b.borrow_mut().extend(r_step);

        let d_ev: Vec<_> = s.events_for(dire).since(*d_seq.borrow()).all().map(|e| e.kind.clone()).collect();
        *d_seq.borrow_mut() = s.checkpoint();
        tgt_b.borrow_mut().extend(blows_for(&d_ev, dire_foe, dire_me));

        let heroes: Vec<EntityId> =
            s.full_view().units.iter().filter(|u| u.kind == UnitKind::Hero).map(|u| u.id).collect();
        *spec_m.borrow_mut() += s
            .spectator()
            .recent_events()
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Missed { source: Some(_), target } if heroes.contains(&target)))
            .count();
        *last_hp.borrow_mut() = cur_hp;
        att_b.borrow().len() >= MISS_BLOWS && tgt_b.borrow().len() >= MISS_BLOWS
    });

    let (mut att, mut tgt) = (att_b.into_inner(), tgt_b.into_inner());
    att.truncate(MISS_BLOWS);
    tgt.truncate(MISS_BLOWS);

    let mut replay_misses = 0usize;
    for rec in s.replay_records() {
        if let ReplayRecord::Msg(ServerMsg::Spectate(full)) = rec {
            let r_heroes: Vec<_> = full
                .view
                .units
                .iter()
                .filter(|u| u.kind == UnitKind::Hero)
                .map(|u| u.id)
                .collect();
            replay_misses += full
                .events
                .iter()
                .filter(|e| matches!(e, EventKind::Missed { source: Some(_), target } if r_heroes.contains(target)))
                .count();
        }
    }
    MissOutcome {
        attacker_blows: att,
        target_blows: tgt,
        miss_only_hp_drops: miss_hp.into_inner(),
        spectator_misses: spec_m.into_inner(),
        replay_misses,
    }
}

fn count_misses(o: &MissOutcome) -> usize {
    o.attacker_blows
        .iter()
        .filter(|b| **b == Blow::Missed)
        .count()
}

#[test]
fn a_ranged_hero_swinging_up_from_the_river_misses_a_quarter_and_both_seats_are_told() {
    let played = play_miss_scene(RIVER, BANK, &[]);
    let misses = count_misses(&played);
    // Central 99% of Binomial(40, 1/4). Uphill misses are independent.
    assert!((4..=17).contains(&misses), "misses={misses}");
    assert_eq!(played.target_blows, played.attacker_blows);
}

#[test]
fn a_miss_takes_no_health_and_lays_no_on_hit_debuff() {
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let played = play_miss_scene(RIVER, BANK, &[]);
    assert!(played.attacker_blows.contains(&Blow::Missed) && played.miss_only_hp_drops == 0);

    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seed(5)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND)
                .at(RIVER)
                .item(ItemId::BLIGHT_STONE),
            Seat::dire(HeroId::SHADOW_FIEND).at(BANK),
        ])
        .build();
    min_phys_damage(&mut s, rad);

    let base_armor = s.view(dire).armor.to_int();
    let (rad_me, rad_foe) = (
        s.entity_of(rad, rad).unwrap(),
        s.entity_of(rad, dire).unwrap(),
    );
    let (mut saw_clean_miss, mut saw_landed_cut) = (false, false);
    s.hero(rad).attack(dire);

    for _ in 0..40 {
        let mark = s.checkpoint();
        let blows = |s: &TestServer| {
            let ev: Vec<_> = s
                .events_for(rad)
                .since(mark)
                .all()
                .map(|e| e.kind.clone())
                .collect();
            blows_for(&ev, rad_me, rad_foe)
        };
        s.wait_until(3.s(), "next uphill blow resolves", |s| !blows(s).is_empty());
        let step_blows = blows(&s);
        if step_blows == [Blow::Missed] && s.view(dire).armor.to_int() == base_armor {
            saw_clean_miss = true;
        } else if step_blows.contains(&Blow::Landed) {
            assert!(s.view(dire).armor.to_int() < base_armor);
            if saw_clean_miss {
                saw_landed_cut = true;
                break;
            }
            s.hero(dire).clear_modifiers(dire);
            assert_eq!(s.view(dire).armor.to_int(), base_armor);
        }
    }
    assert!(saw_clean_miss && saw_landed_cut);
}

#[test]
fn a_spectator_and_the_replay_are_told_of_every_miss() {
    let played = play_miss_scene(RIVER, BANK, &[]);
    let misses = count_misses(&played);
    assert!(misses > 0 && played.spectator_misses >= misses && played.replay_misses >= misses);
}

#[test]
fn the_same_swings_across_level_river_ground_never_miss() {
    let played = play_miss_scene(RIVER, RIVER_TOO, &[]);
    assert!(!played.attacker_blows.contains(&Blow::Missed));
    assert!(!played.target_blows.contains(&Blow::Missed));
}

#[test]
fn a_butterfly_on_the_target_makes_level_swings_miss_and_both_seats_are_told() {
    use dotaoss_proto::ItemId;

    let played = play_miss_scene(RIVER, RIVER_TOO, &[ItemId::BUTTERFLY]);
    let misses = count_misses(&played);
    // Butterfly has 30% evasion. Central 99% of 40 PRD attempts, starting
    // at n=1 with P(evade) = min(1, n * 0.118949193). Each evade resets
    // n to one and each hit advances it.
    assert!((8..=16).contains(&misses), "misses={misses}");
    assert_eq!(played.target_blows, played.attacker_blows);
}

/// A swing slowed to a crawl is counted in whole beats a tick, so it outlasts the attack point its
/// client reads: the session has to take every timer the server tells, down to the slowest speed.
/// Hulking slows Techies by a share of the speed the flat slows leave, to fractions as low as 10.5.
#[test]
fn swings_at_crawling_attack_speeds_are_told_within_the_client_bound() {
    let (mut s, [techies, foe]) = TestServer::arena([
        Seat::rad(HeroId::TECHIES).neutral(
            4,
            "item_safety_bubble",
            Some(item("item_enhancement_hulking")),
        ),
        Seat::dire(HeroId::PUDGE).level(25).east(300),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let agility = s.view(techies).attributes.agility.to_int();
    let unslowed = dotaoss_core::hero_def(HeroId::TECHIES)
        .expect("Techies")
        .unit
        .attack_speed
        + agility;
    let mut told = Vec::new();
    for flat in 10..=30 {
        s.hero(techies).stop().apply_modifier(
            techies,
            ModifierSpec {
                attack_speed: flat - unslowed,
                ..ModifierSpec::NOMINAL
            },
            30.s(),
        );
        s.advance(100.ms());
        let (id, speed) = (s.view(techies).id, s.view(techies).attack_speed);
        told.push(speed);
        s.hero(techies).attack(foe);
        s.wait_until(1.s(), "the slowed swing begins", |s| {
            s.view_of(techies)
                .as_view()
                .aggro
                .iter()
                .any(|entry| entry.unit == id && entry.swing.is_some())
        });
    }
    assert_eq!(
        told[0],
        Fixed::from_int(dotaoss_core::rules::MIN_ATTACK_SPEED)
    );
    assert!(told.is_sorted(), "{told:?}");
    let crawling =
        |speed: &&Fixed| speed.to_int() < 12 && **speed != Fixed::from_int(speed.to_int());
    assert!(told.iter().filter(crawling).count() >= 2, "{told:?}");
}
