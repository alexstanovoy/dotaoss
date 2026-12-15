//! Black-box causal end-to-end tests for Nature's Prophet (`npc_dota_hero_furion`, Dota 7.42a).

use std::collections::BTreeSet;

use dotaoss_core::{NeutralKind, rules};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EntityId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, RejectReason, StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn np_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::FURION).level(lvl).skills(skills),
        Seat::dire(foe).east(dx),
    ])
    .passive()
    .build()
}

#[test]
fn furion_spawn_stats_and_spirit_of_the_forest_attack_target_and_break() {
    let (mut s, [np, sd]) = TestServer::arena([
        Seat::rad(HeroId::FURION),
        Seat::dire(HeroId::SHADOW_DEMON).east(350).passive(),
    ])
    .build();
    let v = s.view(np);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence
        ),
        (
            Fixed::from_int(19),
            Fixed::from_int(14),
            Fixed::from_int(22)
        )
    );
    assert_eq!(
        (v.move_speed, v.attack_range),
        (Fixed::from_int(295), Fixed::from_int(600))
    );
    assert_eq!((v.attack_damage_min, v.attack_damage_max), (44, 50));

    // Spirit of the Forest adds base damage % per tree near target; Break suppresses it.
    let forest = s.find_forest_cluster(8, 300);
    s.hero(np)
        .at(forest - Vec2::from_ints(350, 0))
        .item(ItemId::BLADES_OF_ATTACK);
    s.hero(sd).level(6).at(forest);

    let sample_avg = |s: &mut TestServer| {
        (0..4)
            .map(|_| {
                let m = s.checkpoint();
                s.hero(np).attack(sd).until_hit();
                s.hero(np).stop();
                let d = s.attack_damage_since(np, m, sd);
                s.hero(sd).refresh();
                d
            })
            .sum::<i32>()
            / 4
    };
    let forest_dmg = sample_avg(&mut s);
    s.hero(np).break_passives(10.s());
    s.expect_status(np, StatusFlags::BROKEN);
    let broken_dmg = sample_avg(&mut s);
    assert!(
        forest_dmg > broken_dmg + 4,
        "forest={forest_dmg}, broken={broken_dmg}"
    );
}

#[test]
fn sprout_ring_of_trees_aoe_damage_linkens_and_expiry() {
    let (mut s, [np, foe]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(7).learn(Ab::SPROUT, 1),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .with_spectator()
    .passive()
    .build();
    assert_eq!(s.view(np).ability_range(Ab::SPROUT), 625);
    s.hero(np).skills(&[(Ab::SPROUT, 3)]);

    // Rank-4 Sprout casts at 800u (850 range) without walking, deals 205 post-MR Magical, plants 8 trees.
    let np_pos0 = s.view(np).pos;
    let dmg = s
        .measure(np, |s| {
            s.hero(np).cast_on(Ab::SPROUT, foe).until_damage_on(foe);
        })
        .damaged(foe)
        .by_ability(Ab::SPROUT)
        .total();
    assert_eq!((s.view(np).pos, dmg), (np_pos0, 205));
    assert_eq!(s.spectator().current().unwrap().planted_trees.len(), 8);

    // Sprout trees auto-expire after 4.0s at rank 4.
    s.advance(4.2.s());
    assert!(s.spectator().current().unwrap().planted_trees.is_empty());

    // Linken's Sphere blocks unit-targeted Sprout (0 damage, 0 trees planted).
    s.hero(np).refresh();
    s.hero(foe).at(arena_east(600)).item(ItemId::LINKENS_SPHERE);
    let mark_l = s.checkpoint();
    s.hero(np).cast_on(Ab::SPROUT, foe).until_cast();
    s.advance(200.ms());
    s.expect_no_damage(np, mark_l, foe);
    assert!(!s.view(foe).item_ready(ItemId::LINKENS_SPHERE));
    assert!(s.spectator().current().unwrap().planted_trees.is_empty());
}

#[test]
fn teleportation_global_cast_point_and_l25_zero_cooldown() {
    let (mut s, [np, _]) = np_duel(25, &[(Ab::TELEPORTATION, 4)], HeroId::PUDGE, 1200);
    let far = arena_offset(3000, 1500);
    s.hero(np).cast_on(Ab::TELEPORTATION, far);
    s.advance(1.5.s());
    assert_eq!(s.view(np).pos, ARENA_WEST, "3s cast point not done yet");
    s.wait_within(np, far, 150);
    s.expect_cooldown(np, Ab::TELEPORTATION);

    // L25R talent removes Teleportation cooldown (-100%).
    s.hero(np)
        .talent(TalentSlot(7))
        .refresh()
        .cast_on(Ab::TELEPORTATION, ARENA_WEST)
        .until_cast();
    assert!(s.view(np).ability_ready(Ab::TELEPORTATION));
}

#[test]
fn force_of_nature_summons_treants_talents_and_reset_hero() {
    let (mut s, [np, _]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(25)
            .learn(Ab::FORCE_OF_NATURE, 4)
            .talent(TalentSlot(1)) // L10R: -10s CD (30s -> 20s)
            .talent(TalentSlot(3)) // L15R: +50 Treant MS (345 -> 395)
            .talent(TalentSlot(4)) // L20L: +2 Treants & +50 AoE (5 -> 7)
            .talent(TalentSlot(6)), // L25L: 3x Treant HP/Damage (500 -> 1500)
        Seat::dire(HeroId::PUDGE).east(1500),
    ])
    .passive()
    .build();

    let forest = s.find_forest_cluster(8, 350);
    s.hero(np)
        .at(forest - Vec2::from_ints(200, 0))
        .cast_on(Ab::FORCE_OF_NATURE, forest)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(np).ability_cooldown_remaining(Ab::FORCE_OF_NATURE),
        20.s(),
        "L10R sets L4 Nature's Call CD to 20s"
    );

    let treants = s.summons_of(np);
    assert_eq!(treants.len(), 7);
    let tv = s.unit_view(treants[0]);
    assert_eq!(
        (tv.max_hp, tv.move_speed, tv.attack_range),
        (1500, Fixed::from_int(395), Fixed::from_int(125))
    );

    s.hero(np).reset_hero();
    s.wait_until(1.s(), "ResetHero despawns Treants", |s| {
        s.summons_of(np).is_empty()
    });
}

#[test]
fn curse_of_the_forest_shard_passive_applies_on_hero_attack() {
    let (mut s, [np, foe]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(10).shard(),
        Seat::dire(HeroId::PUDGE).east(300).passive(),
    ])
    .build();
    let ms0 = s.view(foe).move_speed;
    let mark = s.checkpoint();
    s.hero(np).attack(foe).until_hit();
    s.hero(np).stop();
    s.expect_effect(foe, Ef::CURSE_OF_THE_FOREST);
    assert!(s.view(foe).move_speed < ms0);
    s.advance(1.1.s());
    assert_eq!(
        s.events_for(np)
            .since(mark)
            .damaged(foe)
            .by_ability(Ab::CURSE_OF_THE_FOREST)
            .amounts()[0],
        18
    );
}

#[test]
fn wrath_of_nature_global_bounces_ramping_damage_scepter_root_and_teardown() {
    let (mut s, [np, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(20)
            .learn(Ab::WRATH_OF_NATURE, 3)
            .talent(TalentSlot(0)) // L10L: +30 Wrath damage (180 -> 210)
            .talent(TalentSlot(5)) // L20R: -20s Wrath CD (85s -> 65s)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(500),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();

    let mark = s.checkpoint();
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, foe1).until_cast();
    // Read the cooldown at cast completion, before the bounce delay to foe2.
    assert_eq!(
        s.view(np).ability_cooldown_remaining(Ab::WRATH_OF_NATURE),
        65.s()
    );
    s.wait_for_damage_on(np, foe2, 1.s());
    assert_eq!(
        s.ability_damage_since(np, mark, Ab::WRATH_OF_NATURE, foe1),
        154
    );
    assert_eq!(
        s.ability_damage_since(np, mark, Ab::WRATH_OF_NATURE, foe2),
        169
    );
    s.expect_effect(foe1, Ef::WRATH_OF_NATURE_ENTANGLE);

    s.hero(np).reset_hero();
    s.advance(100.ms());
}

#[test]
fn sprout_accepts_ground_and_allies_and_reset_removes_only_the_casters_trees() {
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
fn sprout_rejects_ancients_and_reflects_enemy_unit_cast_once() {
    let (mut s, [np, foe]) = np_duel(7, &[(Ab::SPROUT, 4)], HeroId::PUDGE, 400);
    let dragon = s.spawn_demo_neutral_at(np, NeutralKind::BlackDragon, arena_east(450));
    s.hero(np)
        .try_cast_on(Ab::SPROUT, dragon)
        .expect_rejected(RejectReason::WrongTargetKind);

    s.activate_lotus(foe);
    let log = s.measure(np, |s| {
        s.hero(np).cast_on(Ab::SPROUT, foe).until_damage_on(foe);
        s.advance(200.ms());
    });
    assert_eq!(log.damaged(foe).by_ability(Ab::SPROUT).count(), 1);
    assert_eq!(log.damaged(np).by_ability(Ab::SPROUT).count(), 1);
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

    // Out-of-bounds point cast clamps to map and hits nearest visible enemy (`visible`, not fogged `far`).
    let mark = s.checkpoint();
    s.hero(np)
        .cast_on(Ab::WRATH_OF_NATURE, Vec2::from_ints(30_000, 9000))
        .until_damage_on(visible);
    s.advance(1.s());
    s.expect_damaged_by(np, mark, visible, Ab::WRATH_OF_NATURE);
    s.expect_no_damage(far, mark, far);
}

#[test]
fn wrath_direct_cast_blocked_by_linkens() {
    let (mut s, [np, foe]) = np_duel(6, &[(Ab::WRATH_OF_NATURE, 1)], HeroId::PUDGE, 350);
    s.hero(foe).level(6).item(ItemId::LINKENS_SPHERE);
    let mark = s.checkpoint();
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, foe).until_cast();
    s.advance(300.ms());
    s.expect_no_damage(np, mark, foe);
    s.expect_no_damage(np, mark, np);
}

#[test]
fn wrath_direct_cast_reflected_by_lotus_orb() {
    let (mut s, [np, foe]) = np_duel(6, &[(Ab::WRATH_OF_NATURE, 1)], HeroId::PUDGE, 350);
    s.hero(foe).level(6);
    s.activate_lotus(foe);
    let mark = s.checkpoint();
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, foe).until_cast();
    s.advance(400.ms());
    s.expect_damaged_by(np, mark, foe, Ab::WRATH_OF_NATURE);
    s.expect_damaged_by(np, mark, np, Ab::WRATH_OF_NATURE);
}

#[test]
fn wrath_direct_cast_blocked_and_reflected_by_counterspell() {
    let (mut s, [np, am]) = np_duel(6, &[(Ab::WRATH_OF_NATURE, 1)], HeroId::ANTIMAGE, 350);
    s.hero(am)
        .level(6)
        .learn(Ab::COUNTERSPELL, 1)
        .cast(Ab::COUNTERSPELL)
        .until_effect(am, Ef::COUNTERSPELL);
    let mark = s.checkpoint();
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, am).until_cast();
    s.advance(400.ms());
    s.expect_no_damage(np, mark, am);
    s.expect_damaged_by(np, mark, np, Ab::WRATH_OF_NATURE);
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

    // Furion + 2 Treants stack independent Curse DoT instances without revealing invis.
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
fn sprout_magical_damage_pays_debuff_immunity_magic_resistance() {
    for (immune, expected) in [(false, 52), (true, 21)] {
        let (mut s, [np, foe]) = np_duel(7, &[(Ab::SPROUT, 1)], HeroId::PUDGE, 400);
        if immune {
            s.hero(foe).spell_immune(5.s());
        }
        let hit = s.hero(np).cast_on(Ab::SPROUT, foe).until_hit_on(foe);
        assert_eq!(
            hit.events().damaged(foe).by_ability(Ab::SPROUT).total(),
            expected
        );
    }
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
    let tree = *s
        .view_of(np)
        .planted_trees
        .iter()
        .min_by_key(|t| t.distance_squared(ARENA_WEST))
        .unwrap();
    s.hero(np)
        .use_item_on(ItemId::TANGO, tree)
        .until_cast_within(2.s());
    let dur = s
        .view(np)
        .effects
        .iter()
        .find(|e| e.inflictor == Some(Inflictor::Item(ItemId::TANGO)))
        .and_then(|e| e.ticks_total);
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
            .talent(TalentSlot(4))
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
        .deaths()
        .of_unit(treant.id())
        .iter()
        .find_map(|e| match e.kind {
            EventKind::Died { bounty, .. } => bounty,
            _ => None,
        })
        .expect("Treant death bounty");
    // npc_dota_furion_treant_large BountyGoldMin and BountyGoldMax.
    assert!((18..=24).contains(&bounty), "got {bounty}");
}
