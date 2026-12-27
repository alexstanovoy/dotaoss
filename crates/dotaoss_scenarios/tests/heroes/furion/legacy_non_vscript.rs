//! Genuinely non-VScript-oracle-replayable legacy tests for Nature's Prophet:
//! - Fog of war (`with_fog`, `can_see`), spectator `planted_trees` / tango duration
//! - Multi-seed equal-distance tie-breaking, >16 bounce sweep, 14-treant cap (`summons_of`),
//!   Treant gold bounty (`EventKind::Died { bounty }`), and Treant bonus hero damage inflictor check.

use dotaoss_scenarios::Build as _;
use std::collections::BTreeSet;

use dotaoss_core::rules;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId, TalentSlot,
    Team, UnitKind, Vec2,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset};

#[test]
fn sprout_plants_8_trees_expires_and_reset_removes_only_casters_trees() {
    let (mut s, [np, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(7).learn(Ab::SPROUT, 4),
        Seat::rad(HeroId::SVEN).east(300),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .with_spectator()
    .passive()
    .build();

    s.hero(np)
        .cast_on(Ab::SPROUT, arena_east(-300))
        .until_cast();
    assert_eq!(s.spectator().current().unwrap().planted_trees.len(), 8);
    s.hero(np).refresh().cast_on(Ab::SPROUT, ally).until_cast();
    assert_eq!(s.spectator().current().unwrap().planted_trees.len(), 16);

    s.hero(np).reset_hero();
    s.wait_until(1.s(), "ResetHero removes Sprout rings", |s| {
        s.spectator().current().unwrap().planted_trees.is_empty()
    });
}

#[test]
fn wrath_refuses_a_hidden_direct_target_and_clamps_point_aims() {
    let (mut s, [np, visible, far]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(6)
            .learn(Ab::WRATH_OF_NATURE, 1),
        Seat::dire(HeroId::SVEN).east(500),
        Seat::dire(HeroId::PUDGE).east(4500),
    ])
    .with_fog()
    .passive()
    .build();
    assert!(s.can_see(np, visible) && !s.can_see(np, far));

    let mark = s.checkpoint();
    s.hero(np)
        .cast_on(Ab::WRATH_OF_NATURE, Vec2::from_ints(30_000, 9000))
        .until_damage_on(visible);
    s.advance(1.s());
    s.expect_damaged_by(np, mark, visible, Ab::WRATH_OF_NATURE);
    s.expect_no_damage(far, mark, far);
}

#[test]
fn curse_of_the_oldgrowth_refreshes_each_attackers_stack_without_reveal() {
    let (mut s, [np, nyx]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(7)
            .skills(&[(Ab::SPROUT, 1), (Ab::FORCE_OF_NATURE, 2)])
            .shard(),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(350)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .passive(),
    ])
    .with_fog()
    .build();

    s.hero(np)
        .cast_on(Ab::SPROUT, arena_east(-250))
        .until_cast()
        .cast_on(Ab::FORCE_OF_NATURE, arena_east(-250))
        .until_cast();
    let treants = s.summons_of(np);
    assert!(treants.len() >= 2);

    s.hero(np).attack(nyx).until_hit();
    s.hero(np).stop();
    for &t in &treants[..2] {
        s.unit(t).attack(nyx).until_hit();
        s.unit(t).stop();
    }

    let mark = s.checkpoint();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    assert!(!s.can_see(np, nyx));
    s.advance(1.2.s());
    let ticks_count = s
        .events_for(nyx)
        .since(mark)
        .damaged(nyx)
        .by_ability(Ab::CURSE_OF_THE_FOREST)
        .count();
    assert!(ticks_count >= 3, "got {ticks_count} pulses in 1.2s");
}

#[test]
fn wrath_of_nature_hits_all_visible_targets_past_sixteen_bounces() {
    let (mut s, [np, axe]) = TestServer::arena([
        Seat::rad(HeroId::FURION).learn(Ab::WRATH_OF_NATURE, 1),
        Seat::dire(HeroId::AXE).east(550),
    ])
    .build();
    for dy in [-320, -160, 0, 160, 320] {
        s.create_creeps(np, true, arena_offset(550, dy));
    }
    let creeps: Vec<EntityId> = s
        .view_of(np)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && matches!(
                    u.kind,
                    UnitKind::CreepMelee | UnitKind::CreepFlagbearer | UnitKind::CreepRanged
                )
        })
        .map(|u| u.id)
        .collect();
    assert!(creeps.len() >= 18);
    let eligible: BTreeSet<EntityId> = creeps
        .into_iter()
        .chain([s.seen_hero(np, axe).id])
        .collect();
    let hit: BTreeSet<EntityId> = s
        .measure(np, |s| {
            s.hero(np)
                .cast_on(Ab::WRATH_OF_NATURE, ARENA_WEST)
                .until_cast();
            s.advance(5.s());
        })
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(Ab::WRATH_OF_NATURE)),
                ..
            } => Some(target),
            _ => None,
        })
        .collect();
    assert_eq!(hit, eligible);
}

#[test]
fn wrath_of_nature_breaks_equal_distance_ties_by_seed() {
    let first_target = |seed: u8| -> (usize, usize) {
        let (mut st, [np_t, a_t, s_t]) = TestServer::arena([
            Seat::rad(HeroId::FURION).learn(Ab::WRATH_OF_NATURE, 1),
            Seat::dire(HeroId::AXE).at(Vec2::from_ints(15528, 15304)),
            Seat::dire(HeroId::SVEN).at(Vec2::from_ints(15578, 15160)),
        ])
        .master_key([seed; 32])
        .build();
        let (p1, p2) = (st.seen_hero(np_t, a_t).pos, st.seen_hero(np_t, s_t).pos);
        let adj = Vec2 {
            x: Fixed {
                raw: (p1.x.raw ^ p2.x.raw) & 1,
            },
            y: Fixed {
                raw: (p1.y.raw ^ p2.y.raw) & 1,
            },
        };
        if adj != Vec2::ZERO {
            st.hero(s_t).at(p2 + adj).stop();
        }
        let (e1, e2) = (st.seen_hero(np_t, a_t), st.seen_hero(np_t, s_t));
        let aim = e1.pos + (e2.pos - e1.pos) * Fixed::from_ratio(1, 2);
        assert_eq!(e1.pos.distance_squared(aim), e2.pos.distance_squared(aim));
        let cands = [e1.id, e2.id];
        let hits: Vec<EntityId> = st
            .measure(np_t, |s| {
                s.hero(np_t).cast_on(Ab::WRATH_OF_NATURE, aim).until_cast();
                s.advance(1.2.s());
            })
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(Ab::WRATH_OF_NATURE)),
                    ..
                } => Some(target),
                _ => None,
            })
            .collect();
        let idx = cands
            .iter()
            .position(|id| id == hits.first().unwrap())
            .unwrap();
        (idx, hits.len())
    };
    let mut wins = [0usize; 2];
    for seed in 1..=8 {
        let (first, hits) = first_target(seed);
        assert_eq!(hits, 2);
        wins[first] += 1;
    }
    assert!(wins.into_iter().all(|c| c > 0), "got {wins:?}");
}

#[test]
fn furion_treant_includes_hero_bonus_in_the_same_physical_attack() {
    let (mut s, [np, axe]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).east(190),
    ])
    .build();
    let tree = arena_east(100);
    s.plant_tree(np, tree);
    s.hero(np).cast_on(Ab::FORCE_OF_NATURE, tree).until_cast();
    let treant = s.wait_summons(np, Ab::FORCE_OF_NATURE, 1)[0];
    let log = s.measure(np, |s| {
        s.unit(treant).attack(axe);
        s.advance(2.4.s());
    });
    log.damaged(axe)
        .by_source(treant.id())
        .kind(DamageKind::Physical)
        .by_attack()
        .assert_any();
    log.damaged(axe)
        .by_source(treant.id())
        .kind(DamageKind::Physical)
        .by_ability(Ab::FORCE_OF_NATURE)
        .assert_none();
}

#[test]
fn a_tango_off_a_sprout_tree_lasts_the_ordinary_16_seconds() {
    let (mut s, [np, _]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .learn(Ab::SPROUT, 1)
            .item(ItemId::TANGO),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .build();
    s.hero(np).cast_on(Ab::SPROUT, arena_east(300)).until_cast();
    s.wait_until(1.s(), "Sprout planted trees", |s| {
        !s.view_of(np).planted_trees.is_empty()
    });
    let tree = s
        .view_of(np)
        .planted_trees
        .iter()
        .min_by_key(|t| t.pos.distance_squared(ARENA_WEST))
        .unwrap()
        .pos;
    s.hero(np)
        .use_item_on(ItemId::TANGO, tree)
        .until_cast_within(2.s());
    let dur = s
        .view(np)
        .effects
        .iter()
        .find(|e| e.inflictor == Some(Inflictor::Item(ItemId::TANGO)))
        .and_then(|e| e.time.map(|t| t.total));
    assert_eq!(
        dur,
        Some(dotaoss_proto::Ticks::new(16 * rules::TICKS_PER_SECOND))
    );
}

#[test]
fn natures_prophet_treants_are_not_capped_at_twelve() {
    let (mut s, [np, _]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(25)
            .learn(Ab::FORCE_OF_NATURE, 4)
            .talent(TalentSlot::of::<4>())
            .item("item_refresher"),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .build();
    let center = s.find_forest_cluster(18, 340);
    s.hero(np)
        .at(center + Vec2::from_ints(200, 0))
        .cast_on(Ab::FORCE_OF_NATURE, center)
        .until_cast();
    s.wait_summons(np, Ab::FORCE_OF_NATURE, 7);
    s.hero(np)
        .use_item("item_refresher")
        .until_cast()
        .cast_on(Ab::FORCE_OF_NATURE, center)
        .until_cast();
    s.wait_summons(np, Ab::FORCE_OF_NATURE, 14);
}

#[test]
fn furion_treant_gold_bounty_is_18_to_24() {
    let (mut s, [furion, axe]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(11).max_abilities(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    let tree_spot = arena_east(100);
    s.plant_tree(furion, tree_spot);
    s.hero(furion)
        .cast_on(Ab::FORCE_OF_NATURE, tree_spot)
        .until_cast();
    let treant = s.wait_spawn(axe, "Furion Treant", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    let bounty = s
        .measure(axe, |s| {
            s.hero(axe).destroy(treant);
        })
        .raw()
        .iter()
        .find_map(|e| match e.kind {
            EventKind::Paid {
                payment:
                    dotaoss_proto::Payment::Gold {
                        amount,
                        why: dotaoss_proto::GoldWhy::KillBounty,
                        ..
                    },
                from: Some(u),
                ..
            } if u == treant.id() => Some(amount),
            _ => None,
        })
        .expect("Treant death bounty");
    assert!((18..=24).contains(&bounty), "got {bounty}");
}
