//! Behavioral protocol tests for Hoodwink (`npc_dota_hero_hoodwink`, Dota 7.42a).

use bota_proto::{
    AbilityId, AbilitySlot, EffectId, Fixed, HeroId, Inflictor, ItemId, ModifierSpec, Order,
    StatusFlags, TalentSlot, Target, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn hoodwink_l1_stats_and_mistwoods_wayfarer_redirects_scaling_with_level() {
    // 1. L1 spawn stats match 7.42a: STR 16, AGI 22, INT 21, max_hp 520, max_mana 327, MS 315, innate L1.
    let (s, [hw, foe]) = TestServer::arena_duel_at(HeroId::HOODWINK, HeroId::PUDGE, 200);
    let st = s.view(hw);
    assert_eq!(st.attributes.strength, Fixed::from_int(16));
    assert_eq!(st.attributes.agility, Fixed::from_int(22));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(21));
    assert_eq!(st.max_hp, 520);
    assert_eq!(st.max_mana, 327);
    assert_eq!(st.move_speed, Fixed::from_int(315));
    assert_eq!(
        st.ability(AbilityId::HOODWINK_MISTWOODS_WAYFARER).level,
        Some(1)
    );
    let _ = foe;

    // 2. Mistwoods Wayfarer redirects attacks onto nearby non-Acorn trees (10% + 1%/lvl -> 11% at L1 vs 35% at L25).
    let count_redirects = |lvl: u8| {
        let (mut s, [hw, np, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::HOODWINK)
                    .at(ARENA_WEST)
                    .level(lvl),
                SeatSpec::radiant(HeroId::FURION)
                    .at(arena_offset(-300, 0))
                    .level(7)
                    .learn(AbilityId::SPROUT, 4),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(120)),
            ])
            .build();
        s.hero(hw)
            .root_self(secs(60.0))
            .disarm_self(secs(60.0))
            .at(ARENA_WEST);
        s.hero(np).root_self(secs(60.0)).disarm_self(secs(60.0));
        s.hero(foe)
            .root_self(secs(60.0))
            .item("item_monkey_king_bar")
            .item("item_hyperstone")
            .item("item_hyperstone")
            .item("item_hyperstone")
            .at(arena_east(120));
        let mut redirects = 0u32;
        for _ in 0..40 {
            if s.spectator().current().unwrap().planted_trees.is_empty() {
                s.hero(np)
                    .refresh()
                    .cast_on(AbilityId::SPROUT, ARENA_WEST)
                    .until_cast();
                s.wait_until(secs(1.0), "Sprout plants trees", |s| {
                    !s.spectator().current().unwrap().planted_trees.is_empty()
                });
            }
            s.hero(hw).set_pools(100, 100);
            let mark = s.checkpoint();
            s.hero(foe).attack(hw);
            s.wait_until(secs(2.0), "attack launches", |s| {
                s.events_for(foe)
                    .since(mark)
                    .all()
                    .any(|e| matches!(e.kind, bota_proto::EventKind::AttackLaunched { .. }))
            });
            s.hero(foe).stop();
            s.advance(ms(100));
            if s.events_for(hw)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, bota_proto::EventKind::TreeFelled { .. }))
            {
                redirects += 1;
            }
        }
        redirects
    };
    let r_l1 = count_redirects(1);
    let r_l25 = count_redirects(25);
    assert!(
        r_l25 > 0,
        "Mistwoods Wayfarer must redirect attacks onto nearby trees"
    );
    assert!(
        r_l25 > r_l1,
        "L25 Mistwoods Wayfarer (35%) must redirect more often than L1 (11%): L1={r_l1}, L25={r_l25}"
    );
}

#[test]
fn hoodwink_acorn_shot_plants_tree_bounces_alt_casts_and_skips_invisible_enemies() {
    // 1. Point-target Acorn Shot plants a temporary tree and bounces onto nearby enemy hero & creep.
    let (mut s, [hw, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::HOODWINK_ACORN_SHOT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(350)),
        ])
        .build();
    s.hero(hw).root_self(secs(20.0)).disarm_self(secs(20.0));
    s.hero(foe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(350));
    let creep = s.spawn_demo_melee_creep(hw, Team::Dire, arena_east(470));
    s.unit(creep).root_self(secs(20.0)).disarm_self(secs(20.0));

    let plant_pos = arena_east(250);
    let foe_hp0 = s.view(foe).hp;
    let creep_hp0 = s.unit_view(creep).hp;
    s.hero(hw)
        .cast_on(AbilityId::HOODWINK_ACORN_SHOT, plant_pos)
        .until_cast();
    s.advance(secs(1.2));
    assert!(
        s.spectator()
            .current()
            .unwrap()
            .planted_trees
            .iter()
            .any(|t| t.within(plant_pos, Fixed::from_int(64))),
        "Point-targeted Acorn Shot must plant a temporary tree"
    );
    assert!(
        s.view(foe).hp < foe_hp0 || s.unit_view(creep).hp < creep_hp0,
        "Acorn Shot must bounce from planted tree onto nearby enemies"
    );

    // 2. Alt-cast (ToggleAuto) unit-target Acorn Shot plants a tree at the unit's position.
    let (mut s2, [hw2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(ARENA_WEST)
                .level(1)
                .learn(AbilityId::HOODWINK_ACORN_SHOT, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(350)),
        ])
        .build();
    s2.hero(hw2).root_self(secs(15.0)).disarm_self(secs(15.0));
    s2.hero(foe2)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(350));
    let at = s2.view(foe2).pos;
    s2.hero(hw2).order(Order::ToggleAuto {
        slot: AbilitySlot(0),
    });
    s2.advance(ms(50));
    s2.hero(hw2)
        .cast_on(AbilityId::HOODWINK_ACORN_SHOT, foe2)
        .until_cast();
    s2.advance(secs(0.5));
    assert!(
        s2.spectator()
            .current()
            .unwrap()
            .planted_trees
            .iter()
            .any(|t| t.within(at, Fixed::from_int(64))),
        "Alt-cast unit-target Acorn Shot must plant a tree at target"
    );

    // 3. Acorn Shot bounce skips invisible enemies in fog.
    for invisible in [false, true] {
        let (mut sf, [hwf, foef]) = ScenarioBuilder::new()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::HOODWINK)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::HOODWINK_ACORN_SHOT, 4),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(350)),
            ])
            .build();
        sf.hero(hwf).root_self(secs(15.0)).disarm_self(secs(15.0));
        sf.hero(foef)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(350));
        if invisible {
            sf.hero(foef)
                .item(ItemId::SHADOW_BLADE)
                .use_item(ItemId::SHADOW_BLADE)
                .until_cast();
            sf.advance(secs(0.5));
        }
        let hp0 = sf.view(foef).hp;
        sf.hero(hwf)
            .cast_on(AbilityId::HOODWINK_ACORN_SHOT, arena_east(250))
            .until_cast();
        sf.advance(secs(1.2));
        assert_eq!(sf.view(foef).hp < hp0, !invisible, "invisible={invisible}");
    }
}

#[test]
fn hoodwink_bushwhack_trap_tree_fell_bkb_exact_rank_beats_and_status_resist() {
    // 1. Bushwhack near planted tree traps + deals Magical DoT; felling tree releases immediately; BKB takes mitigated dmg without trap.
    let (mut s, [hw, lina, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::HOODWINK_ACORN_SHOT, 1)
                .learn(AbilityId::HOODWINK_BUSHWHACK, 4),
            SeatSpec::radiant(HeroId::LINA)
                .at(arena_offset(0, 200))
                .level(7)
                .learn(AbilityId::LIGHT_STRIKE_ARRAY, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(350)),
        ])
        .build();
    for u in [hw, lina, foe] {
        s.hero(u).root_self(secs(30.0)).disarm_self(secs(30.0));
    }
    s.hero(foe).at(arena_east(350)).item("item_black_king_bar");
    let tree_spot = arena_east(450);
    s.hero(hw)
        .cast_on(AbilityId::HOODWINK_ACORN_SHOT, tree_spot)
        .until_cast();
    s.wait_until(secs(1.0), "Acorn plants tree", |s| {
        !s.spectator().current().unwrap().planted_trees.is_empty()
    });
    let hp0 = s.view(foe).hp;
    s.hero(hw)
        .cast_on(AbilityId::HOODWINK_BUSHWHACK, arena_east(350))
        .until_cast();
    s.wait_for_effect(foe, EffectId::HOODWINK_BUSHWHACK_TRAP, secs(1.5));
    s.advance(secs(0.6));
    assert!(s.view(foe).hp < hp0, "Bushwhack deals Magical DoT");

    // Fell the bound tree with Lina's Light Strike Array -> trap ends immediately!
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, tree_spot)
        .until_cast();
    s.wait_until(secs(1.2), "LSA fells tree and releases Bushwhack", |s| {
        s.spectator().current().unwrap().planted_trees.is_empty()
    });
    s.advance(ms(100));
    assert!(
        !s.view(foe).has_effect(EffectId::HOODWINK_BUSHWHACK_TRAP),
        "Felling bound tree must release Bushwhack immediately"
    );

    // Wait out LSA stun on foe before activating BKB, replant tree, and verify BKB takes mitigated Magical damage without trap.
    s.wait_until(secs(3.0), "LSA stun ends", |s| {
        !s.view(foe).has_status(StatusFlags::STUNNED)
    });
    s.hero(hw)
        .refresh()
        .cast_on(AbilityId::HOODWINK_ACORN_SHOT, tree_spot)
        .until_cast();
    s.wait_until(secs(1.0), "replanted tree", |s| {
        !s.spectator().current().unwrap().planted_trees.is_empty()
    });
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let hp_bkb0 = s.view(foe).hp;
    s.hero(hw)
        .cast_on(AbilityId::HOODWINK_BUSHWHACK, arena_east(350))
        .until_cast();
    s.advance(secs(0.8));
    assert!(!s.view(foe).has_effect(EffectId::HOODWINK_BUSHWHACK_TRAP));
    assert!(
        s.view(foe).hp < hp_bkb0,
        "7.42 BKB still takes mitigated Magical damage from Bushwhack"
    );

    // 2. Exact beat reports across all 4 ranks on 0% MR creep + 50% status resistance halving duration & damage once.
    let run_creep_bushwhack = |rank: u8, half_sr: bool| {
        let (mut sc, [hwc, foec]) = ScenarioBuilder::new()
            .arena_defaults()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::HOODWINK)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::HOODWINK_ACORN_SHOT, 1)
                    .learn(AbilityId::HOODWINK_BUSHWHACK, rank),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(2500)),
            ])
            .build();
        sc.hero(hwc).root_self(secs(25.0)).disarm_self(secs(25.0));
        sc.hero(foec).root_self(secs(25.0)).disarm_self(secs(25.0));
        let aim = arena_east(400);
        sc.hero(hwc)
            .cast_on(
                AbilityId::HOODWINK_ACORN_SHOT,
                aim + Vec2::from_ints(120, 0),
            )
            .until_cast();
        sc.wait_until(secs(1.0), "tree planted", |s| {
            !s.spectator().current().unwrap().planted_trees.is_empty()
        });
        let creep = sc.spawn_demo_melee_creep(hwc, Team::Dire, aim);
        sc.unit(creep).root_self(secs(25.0)).disarm_self(secs(25.0));
        let mut spec = ModifierSpec {
            max_hp: 40_000,
            ..ModifierSpec::NOMINAL
        };
        if half_sr {
            spec.status_resist = 5_000;
        }
        sc.hero(hwc).apply_modifier(creep, spec, secs(25.0));
        let mark = sc.checkpoint();
        sc.hero(hwc)
            .cast_on(AbilityId::HOODWINK_BUSHWHACK, aim)
            .until_cast();
        sc.wait_until(secs(1.5), "Bushwhack traps creep", |s| {
            s.unit_view(creep)
                .has_effect(EffectId::HOODWINK_BUSHWHACK_TRAP)
        });
        let ticks_total = sc
            .unit_view(creep)
            .effect(EffectId::HOODWINK_BUSHWHACK_TRAP)
            .unwrap()
            .ticks_total
            .unwrap();
        sc.advance(secs(3.0));
        assert!(
            !sc.unit_view(creep)
                .has_effect(EffectId::HOODWINK_BUSHWHACK_TRAP)
        );
        let reports = sc
            .events_for(hwc)
            .since(mark)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(AbilityId::HOODWINK_BUSHWHACK))
            .amounts();
        (ticks_total, reports)
    };

    for (rank, expected) in [
        (1u8, &[20, 20, 20, 20, 13][..]),
        (2, &[34, 34, 34, 34, 34, 12]),
        (3, &[45; 6]),
        (4, &[54, 54, 54, 54, 54, 54, 36]),
    ] {
        let (_, reports) = run_creep_bushwhack(rank, false);
        assert_eq!(reports, expected, "rank {rank}");
    }
    let (base_t, _) = run_creep_bushwhack(4, false);
    let (half_t, _) = run_creep_bushwhack(4, true);
    assert_eq!(
        half_t,
        base_t / 2,
        "50% status resist halves Bushwhack trap duration once"
    );
    let (_, sr_r1) = run_creep_bushwhack(1, true);
    assert_eq!(
        sr_r1,
        [20, 20, 7],
        "50% status resist halves L1 Bushwhack damage beats"
    );
}

#[test]
fn hoodwink_scurry_scepter_decoy_and_shard_hunters_boomerang() {
    // 1. Scurry (+32% MS, phased), Scepter Decoy (invis broken on attack, spawns decoy, enemy hitting decoy triggers Bushwhack),
    // Shard Hunter's Boomerang (dmg + HOODWINK_BOOMERANG_MARK +15% spell amp taken, physical unchanged).
    let (mut s, [hw, foe]) = TestServer::arena_duel_at(HeroId::HOODWINK, HeroId::PUDGE, 350);
    s.hero(hw)
        .level(18)
        .skills(&[
            (AbilityId::HOODWINK_ACORN_SHOT, 1),
            (AbilityId::HOODWINK_BUSHWHACK, 4),
            (AbilityId::HOODWINK_SCURRY, 4),
            (AbilityId::HOODWINK_SHARPSHOOTER, 3),
        ])
        .scepter()
        .shard()
        .item(ItemId::DAGON);
    s.hero(foe).root_self(secs(30.0)).at(arena_east(350));

    // Scurry L4: +32% MS + PHASED.
    let ms0 = s.view(hw).move_speed;
    s.hero(hw).cast(AbilityId::HOODWINK_SCURRY).until_cast();
    assert!(s.view(hw).has_effect(EffectId::HOODWINK_SCURRY_ACTIVE));
    assert_eq!(s.view(hw).move_speed, ms0.mul_ratio(132, 100));
    assert!(s.view(hw).has_status(StatusFlags::PHASED));

    // Scepter Decoy: invisibility breaks on attack, spawns illusion; foe attacking decoy detonates it -> Bushwhack trap!
    s.hero(hw).cast(AbilityId::HOODWINK_DECOY).until_cast();
    assert!(s.view(hw).has_effect(EffectId::HOODWINK_DECOY_INVIS));
    let decoy = s.illusions_on_team(hw, Team::Radiant)[0];
    s.hero(hw).attack(foe).until_hit();
    s.hero(hw).stop();
    assert!(!s.view(hw).has_effect(EffectId::HOODWINK_DECOY_INVIS));
    // Place decoy right next to foe and let foe attack decoy -> detonates and Bushwhacks foe!
    s.unit(decoy).root_self(secs(10.0)).at(arena_east(280));
    let decoy_wire = s
        .view_of(foe)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.pos.within(arena_east(280), Fixed::from_int(32)))
        .expect("foe sees decoy")
        .id;
    s.hero(foe).order(Order::Attack {
        target: Target::Unit(decoy_wire),
    });
    s.wait_for_effect(foe, EffectId::HOODWINK_BUSHWHACK_TRAP, secs(3.0));
    s.hero(foe).stop();
    assert!(
        s.illusions_on_team(hw, Team::Radiant).is_empty(),
        "Direct attack must detonate Decoy"
    );

    // Shard Hunter's Boomerang: damages foe, applies HOODWINK_BOOMERANG_MARK (+15% spell amp taken; physical unchanged).
    s.wait_for_effect_end(foe, EffectId::HOODWINK_BUSHWHACK_TRAP, secs(4.0));
    s.hero(foe).disarm_self(secs(20.0)).set_pools(100, 100);
    // Measure baseline Dagon damage before mark: 400 * 0.73 = 292.
    let m_base = s.checkpoint();
    s.hero(hw).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(ms(50));
    let dagon_base = s
        .events_for(hw)
        .since(m_base)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    assert_eq!(dagon_base, 292);

    let foe_hp0 = s.view(foe).hp;
    s.hero(hw)
        .cast_on(AbilityId::HOODWINK_HUNTERS_BOOMERANG, arena_east(350))
        .until_cast();
    s.wait_for_effect(foe, EffectId::HOODWINK_BOOMERANG_MARK, secs(2.0));
    assert!(s.view(foe).hp < foe_hp0);
    let m_mark = s.checkpoint();
    s.hero(hw)
        .refresh()
        .use_item_on(ItemId::DAGON, foe)
        .until_cast();
    s.advance(ms(50));
    let dagon_marked = s
        .events_for(hw)
        .since(m_mark)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    assert!(
        dagon_marked > dagon_base + 30,
        "Hunter's Boomerang mark adds +15% spell amp taken (base={dagon_base}, marked={dagon_marked})"
    );
}

#[test]
fn hoodwink_decoy_ignores_invisible_or_unlearned_and_bolt_survives_despawn_with_spell_amp() {
    // 1. Invisible enemy in fog -> Decoy fires no Sharpshooter bolt.
    let (mut s1, [hw1, foe1]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::HOODWINK_SHARPSHOOTER, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(400)),
        ])
        .build();
    s1.hero(hw1).root_self(secs(15.0)).disarm_self(secs(15.0));
    s1.hero(foe1)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .item(ItemId::SHADOW_BLADE)
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast();
    s1.advance(secs(0.5));
    let hp1_0 = s1.view(foe1).hp;
    s1.hero(hw1).cast(AbilityId::HOODWINK_DECOY).until_cast();
    s1.advance(secs(4.5));
    assert_eq!(
        s1.view(foe1).hp,
        hp1_0,
        "Decoy must not aim at invisible enemy"
    );

    // 2. Unlearned Sharpshooter -> Decoy fires no bolt.
    let (mut s2, [hw2, foe2]) = TestServer::arena_duel_at(HeroId::HOODWINK, HeroId::PUDGE, 400);
    s2.hero(hw2)
        .level(5)
        .skills(&[
            (AbilityId::HOODWINK_ACORN_SHOT, 2),
            (AbilityId::HOODWINK_BUSHWHACK, 2),
        ])
        .scepter()
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s2.hero(foe2).root_self(secs(15.0)).disarm_self(secs(15.0));
    let hp2_0 = s2.view(foe2).hp;
    s2.hero(hw2).cast(AbilityId::HOODWINK_DECOY).until_cast();
    s2.advance(secs(4.5));
    assert_eq!(
        s2.view(foe2).hp,
        hp2_0,
        "Decoy must not fire Sharpshooter when unlearned"
    );

    // 3. Decoy Sharpshooter bolt survives decoy destruction mid-flight AND uses Hoodwink's Kaya & Sange spell amp!
    let decoy_bolt_dmg = |with_kaya: bool| {
        let (mut sb, [hwb, foeb]) = ScenarioBuilder::new()
            .arena_defaults()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::HOODWINK)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(AbilityId::HOODWINK_SHARPSHOOTER, 3)
                    .scepter(),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(1400)),
            ])
            .build();
        sb.hero(hwb).root_self(secs(20.0)).disarm_self(secs(20.0));
        if with_kaya {
            sb.hero(hwb).item(ItemId::KAYA_AND_SANGE);
        }
        sb.hero(foeb)
            .root_self(secs(20.0))
            .disarm_self(secs(20.0))
            .at(arena_east(1400));
        let mark = sb.checkpoint();
        sb.hero(hwb).cast(AbilityId::HOODWINK_DECOY).until_cast();
        let decoy = sb.illusions_on_team(hwb, Team::Radiant)[0];
        // Wait until Decoy begins Sharpshooter windup, then releases the bolt, and immediately destroy decoy mid-flight!
        sb.wait_until(secs(2.0), "Decoy starts Sharpshooter windup", |s| {
            s.unit_view(decoy)
                .has_effect(EffectId::HOODWINK_SHARPSHOOTER_WINDUP)
        });
        sb.wait_until(secs(6.0), "Decoy releases Sharpshooter bolt", |s| {
            !s.unit_view(decoy)
                .has_effect(EffectId::HOODWINK_SHARPSHOOTER_WINDUP)
        });
        sb.hero(hwb).destroy(decoy);
        sb.advance(secs(1.2));
        sb.ability_damage_since(hwb, mark, AbilityId::HOODWINK_SHARPSHOOTER, foeb)
    };
    let plain = decoy_bolt_dmg(false);
    let amped = decoy_bolt_dmg(true);
    assert!(
        plain > 400,
        "Decoy bolt must still land after decoy dies ({plain})"
    );
    assert!(
        amped > plain + 30,
        "Decoy bolt must use Hoodwink's spell amp even after decoy dies: plain={plain}, amped={amped}"
    );
}

#[test]
fn hoodwink_sharpshooter_release_slot_rooted_no_recoil_pierce_break_and_recoil() {
    // 1. Release is hidden until Sharpshooter windup, follows Sharpshooter rank with 0 extra points;
    // while rooted with L20R vision talent, releases from visible slot without recoiling.
    let (mut s, [hw, foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::HOODWINK_SHARPSHOOTER, 3)
                .talent(TalentSlot(5)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1900)),
        ])
        .build();
    s.hero(foe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(1900));
    assert!(
        !s.view(hw)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::HOODWINK_SHARPSHOOTER_RELEASE),
        "Release must be hidden before windup"
    );
    let from = s.view(hw).pos;
    s.hero(hw).root_self(secs(5.0)).disarm_self(secs(15.0));
    s.hero(hw)
        .cast_on(AbilityId::HOODWINK_SHARPSHOOTER, arena_east(1900))
        .until_cast();
    s.advance(ms(100));
    assert!(
        s.view(hw)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::HOODWINK_SHARPSHOOTER_RELEASE),
        "Release must appear on HUD during windup"
    );
    // L20R vision talent reveals foe 1900u down the charge line in fog!
    assert!(
        s.entity_of(hw, foe).is_some(),
        "Sharpshooter charge sights must reveal enemy along aim line"
    );
    s.hero(hw)
        .cast(AbilityId::HOODWINK_SHARPSHOOTER_RELEASE)
        .until_cast();
    s.advance(ms(200));
    assert!(
        !s.view(hw)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::HOODWINK_SHARPSHOOTER_RELEASE)
    );
    assert_eq!(s.view(hw).pos, from, "rooted Sharpshooter must not recoil");

    // 2. Unrooted 2.0s charged Sharpshooter pierces creep (exact damage + Break), hits hero (>400 + Break), and recoils >200u!
    let (mut s2, [hw2, foe2]) = TestServer::arena_duel_at(HeroId::HOODWINK, HeroId::PUDGE, 500);
    s2.hero(hw2)
        .level(18)
        .skills(&[(AbilityId::HOODWINK_SHARPSHOOTER, 3)])
        .disarm_self(secs(20.0));
    s2.hero(foe2)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(500));
    let creep = s2.spawn_demo_melee_creep(hw2, Team::Dire, arena_east(240));
    s2.unit(creep).root_self(secs(20.0)).disarm_self(secs(20.0));

    let pos0 = s2.view(hw2).pos;
    let hp0 = s2.view(foe2).hp;
    let mark = s2.checkpoint();
    s2.hero(hw2)
        .cast_on(AbilityId::HOODWINK_SHARPSHOOTER, arena_east(500))
        .until_cast();
    assert!(
        s2.view(hw2)
            .has_effect(EffectId::HOODWINK_SHARPSHOOTER_WINDUP)
    );
    s2.advance(secs(2.0));
    s2.hero(hw2)
        .cast(AbilityId::HOODWINK_SHARPSHOOTER_RELEASE)
        .until_cast();
    assert!(
        !s2.view(hw2)
            .has_effect(EffectId::HOODWINK_SHARPSHOOTER_WINDUP)
    );
    s2.advance(secs(1.0));
    assert!(s2.view(foe2).hp < hp0 - 400);
    assert!(
        s2.view(foe2)
            .has_effect(EffectId::HOODWINK_SHARPSHOOTER_DEBUFF)
    );
    assert!(s2.view(foe2).has_status(StatusFlags::BROKEN));
    assert!(s2.unit_view(creep).has_status(StatusFlags::BROKEN));
    let creep_dmg = s2
        .events_for(hw2)
        .since(mark)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(AbilityId::HOODWINK_SHARPSHOOTER))
        .total();
    assert!(
        (420..=470).contains(&creep_dmg),
        "2.0s charged Sharpshooter pierces 0% MR creep for ~439 dmg (got {creep_dmg})"
    );
    assert!(
        s2.view(hw2).pos.x < pos0.x - Fixed::from_int(200),
        "Unrooted Sharpshooter must recoil Hoodwink backward >200u"
    );
}
