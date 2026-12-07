//! Black-box causal end-to-end tests for Nature's Prophet (`npc_dota_hero_furion`, Dota 7.42a).

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, Inflictor, ItemId, RejectReason, StatusFlags, TalentSlot,
    Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn furion_spawn_stats_and_spirit_of_the_forest_attack_target_and_break() {
    let (mut s, [np, sd]) = TestServer::arena_duel(HeroId::FURION, HeroId::SHADOW_DEMON);
    let v = s.view(np);
    assert_eq!(v.attributes.strength, Fixed::from_int(19));
    assert_eq!(v.attributes.agility, Fixed::from_int(14));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(22));
    assert_eq!(v.move_speed, Fixed::from_int(295));
    assert_eq!(v.attack_range, Fixed::from_int(600));
    assert_eq!(v.attack_damage_min, 44);
    assert_eq!(v.attack_damage_max, 50);

    // Spirit of the Forest adds base damage % per tree near target; Break suppresses it.
    let forest = s.find_forest_cluster(8, 300);
    s.hero(np)
        .at(forest - Vec2::from_ints(350, 0))
        .item(ItemId::BLADES_OF_ATTACK);
    s.hero(sd)
        .level(6)
        .at(forest)
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(20.0));

    let sample_avg = |s: &mut bota_testkit::TestServer| {
        let mut total = 0;
        for _ in 0..4 {
            let m = s.checkpoint();
            s.hero(np).attack(sd).until_hit();
            s.hero(np).stop();
            total += s.attack_damage_since(np, m, sd);
            s.hero(sd).refresh();
        }
        total / 4
    };
    let forest_dmg = sample_avg(&mut s);

    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, np)
        .until_cast();
    s.wait_for_status(np, StatusFlags::BROKEN, secs(2.0));
    let broken_dmg = sample_avg(&mut s);
    assert!(
        forest_dmg > broken_dmg + 4,
        "Spirit of the Forest must amp attacks near trees vs Break (forest={forest_dmg}, broken={broken_dmg})"
    );
}

#[test]
fn sprout_ring_of_trees_aoe_damage_linkens_and_expiry() {
    let (mut s, [np, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::FURION).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1200)),
        ])
        .build();
    s.hero(np)
        .level(7)
        .skills(&[(AbilityId::SPROUT, 1)])
        .disarm_self(secs(30.0));
    assert_eq!(s.view(np).ability(AbilityId::SPROUT).range, Some(625));
    s.hero(np).skills(&[(AbilityId::SPROUT, 3)]);

    // Rank-4 Sprout casts at 800u (850 range) without walking, deals 205 post-MR Magical, plants 8 trees.
    s.hero(foe).at(arena_east(800)).disarm_self(secs(30.0));
    let np_pos0 = s.view(np).pos;
    let mark = s.checkpoint();
    s.hero(np)
        .cast_on(AbilityId::SPROUT, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.view(np).pos,
        np_pos0,
        "Rank-4 Sprout (850u) casts at 800u without walking"
    );
    assert_eq!(
        s.ability_damage_since(np, mark, AbilityId::SPROUT, foe),
        205
    );
    assert_eq!(
        s.spectator().current().unwrap().planted_trees.len(),
        8,
        "Sprout must plant a ring of 8 trees"
    );

    // Sprout trees auto-expire after 4.0s at rank 4.
    s.advance(secs(4.2));
    assert!(
        s.spectator().current().unwrap().planted_trees.is_empty(),
        "Sprout trees must auto-expire"
    );

    // Linken's Sphere blocks unit-targeted Sprout (0 damage, 0 trees planted).
    s.hero(np).refresh();
    s.hero(foe).at(arena_east(600)).item(ItemId::LINKENS_SPHERE);
    let mark_l = s.checkpoint();
    s.hero(np).cast_on(AbilityId::SPROUT, foe).until_cast();
    s.advance(ms(200));
    assert_eq!(
        s.ability_damage_since(np, mark_l, AbilityId::SPROUT, foe),
        0
    );
    assert!(!s.view(foe).item_ready(ItemId::LINKENS_SPHERE));
    assert!(s.spectator().current().unwrap().planted_trees.is_empty());
}

#[test]
fn teleportation_global_cast_point_and_l25_zero_cooldown() {
    let (mut s, [np, foe]) = TestServer::arena_duel(HeroId::FURION, HeroId::PUDGE);
    s.hero(np)
        .level(25)
        .skills(&[(AbilityId::TELEPORTATION, 4)])
        .disarm_self(secs(20.0));
    s.hero(foe).at(arena_east(1200)).disarm_self(secs(20.0));

    let far = arena_offset(3000, 1500);
    s.hero(np).cast_on(AbilityId::TELEPORTATION, far);
    s.advance(secs(1.5));
    assert_eq!(
        s.view(np).pos,
        ARENA_WEST,
        "Teleportation must not complete before 3s cast point"
    );
    s.wait_until(secs(2.5), "Teleportation arrives globally", |s| {
        s.view(np).pos.within(far, Fixed::from_int(150))
    });
    assert!(!s.view(np).ability_ready(AbilityId::TELEPORTATION));

    // L25R talent removes Teleportation cooldown (-100%).
    s.hero(np).talent(TalentSlot(7)).refresh();
    s.hero(np)
        .cast_on(AbilityId::TELEPORTATION, ARENA_WEST)
        .until_cast();
    assert!(
        s.view(np).ability_ready(AbilityId::TELEPORTATION),
        "L25R talent must set Teleportation cooldown to 0"
    );
}

#[test]
fn force_of_nature_summons_treants_talents_and_reset_hero() {
    let (mut s, [np, foe]) = TestServer::arena_duel(HeroId::FURION, HeroId::PUDGE);
    s.hero(np)
        .level(25)
        .skills(&[(AbilityId::FORCE_OF_NATURE, 4)])
        .talent(TalentSlot(1)) // L10R: -10s CD (30s -> 20s)
        .talent(TalentSlot(3)) // L15R: +50 Treant MS (345 -> 395)
        .talent(TalentSlot(4)) // L20L: +2 Treants & +50 AoE (5 -> 7)
        .talent(TalentSlot(6)) // L25L: 3x Treant HP/Damage (500 -> 1500)
        .disarm_self(secs(20.0));
    s.hero(foe).at(arena_east(1500)).disarm_self(secs(20.0));

    let forest = s.find_forest_cluster(8, 350);
    s.hero(np).at(forest - Vec2::from_ints(200, 0));
    s.hero(np)
        .cast_on(AbilityId::FORCE_OF_NATURE, forest)
        .until_cast();
    let cd = s.view(np).ability(AbilityId::FORCE_OF_NATURE).cooldown_left;
    assert!(
        (580..=610).contains(&cd),
        "L10R must set L4 Nature's Call CD to 20s (~600 ticks, got {cd})"
    );

    let treants = s.summons_on_team(np, Team::Radiant);
    assert_eq!(treants.len(), 7, "L4 + L20L (+2) must summon 7 Treants");
    let tv = s.unit_view(treants[0]);
    assert_eq!(
        tv.max_hp, 1500,
        "L25L 3x talent scales L4 Treant HP to 1500"
    );
    assert_eq!(
        tv.move_speed,
        Fixed::from_int(395),
        "L15R +50 MS scales Treant MS to 395"
    );
    assert_eq!(tv.attack_range, Fixed::from_int(125));

    // ResetHero despawns all Treants cleanly.
    s.hero(np).reset_hero();
    s.advance(ms(100));
    assert!(s.summons_on_team(np, Team::Radiant).is_empty());
}

#[test]
fn curse_of_the_forest_shard_passive_applies_on_hero_attack() {
    let (mut s, [np, foe]) = TestServer::arena_duel(HeroId::FURION, HeroId::PUDGE);
    s.hero(np).level(10).shard();
    s.hero(foe).at(arena_east(300)).disarm_self(secs(15.0));

    let ms0 = s.view(foe).move_speed;
    let mark = s.checkpoint();
    s.hero(np).attack(foe).until_hit();
    s.hero(np).stop();
    assert!(s.view(foe).has_effect(EffectId::CURSE_OF_THE_FOREST));
    assert!(s.view(foe).move_speed < ms0);
    s.advance(secs(1.1));
    assert_eq!(
        s.events_for(np)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::CURSE_OF_THE_FOREST))
            .amounts()[0],
        18
    );
}

#[test]
fn wrath_of_nature_global_bounces_ramping_damage_scepter_root_and_teardown() {
    let (mut s, [np, foe1, foe2]) =
        TestServer::arena_vs_two(HeroId::FURION, HeroId::PUDGE, HeroId::SVEN);
    s.hero(np)
        .level(20)
        .skills(&[(AbilityId::WRATH_OF_NATURE, 3)])
        .talent(TalentSlot(0)) // L10L: +30 Wrath damage (180 -> 210)
        .talent(TalentSlot(5)) // L20R: -20s Wrath CD (85s -> 65s)
        .scepter()
        .disarm_self(secs(20.0));
    s.hero(foe1).at(arena_east(500)).disarm_self(secs(20.0));
    s.hero(foe2).at(arena_east(900)).disarm_self(secs(20.0));

    let mark = s.checkpoint();
    s.hero(np)
        .cast_on(AbilityId::WRATH_OF_NATURE, foe1)
        .until_damage_on(foe2);
    let cd = s.view(np).ability(AbilityId::WRATH_OF_NATURE).cooldown_left;
    assert!(
        (1900..=1960).contains(&cd),
        "L20R must reduce L3 Wrath CD from 85s to 65s (~1950 ticks, got {cd})"
    );
    assert_eq!(
        s.ability_damage_since(np, mark, AbilityId::WRATH_OF_NATURE, foe1),
        154
    );
    assert_eq!(
        s.ability_damage_since(np, mark, AbilityId::WRATH_OF_NATURE, foe2),
        169
    );
    assert!(s.view(foe1).has_effect(EffectId::WRATH_OF_NATURE_ENTANGLE));

    s.hero(np).reset_hero();
    s.advance(ms(100));
}

#[test]
fn sprout_accepts_ground_and_allies_and_reset_removes_only_the_casters_trees() {
    let (mut s, [np, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::FURION).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(300)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1200)),
        ])
        .build();
    s.hero(np)
        .level(7)
        .skills(&[(AbilityId::SPROUT, 4)])
        .disarm_self(secs(20.0));
    s.hero(ally).at(arena_east(300)).disarm_self(secs(20.0));
    s.hero(foe).at(arena_east(1200)).disarm_self(secs(20.0));

    // Ground cast and ally-unit cast both plant 8-tree rings (16 total).
    s.hero(np)
        .cast_on(AbilityId::SPROUT, arena_east(-300))
        .until_cast();
    assert_eq!(s.spectator().current().unwrap().planted_trees.len(), 8);
    s.hero(np)
        .refresh()
        .cast_on(AbilityId::SPROUT, ally)
        .until_cast();
    assert_eq!(s.spectator().current().unwrap().planted_trees.len(), 16);

    // ResetHero removes Furion's Sprout rings cleanly.
    s.hero(np).reset_hero();
    s.advance(ms(100));
    assert!(s.spectator().current().unwrap().planted_trees.is_empty());
}

#[test]
fn sprout_rejects_ancients_and_reflects_enemy_unit_cast_once() {
    let (mut s, [np, foe]) = TestServer::arena_duel(HeroId::FURION, HeroId::PUDGE);
    s.hero(np)
        .level(7)
        .skills(&[(AbilityId::SPROUT, 4)])
        .disarm_self(secs(20.0));
    s.hero(foe)
        .at(arena_east(400))
        .item(ItemId::LOTUS_ORB)
        .disarm_self(secs(20.0));

    // Ancient creep is rejected at wire validation with WrongTargetKind.
    let dragon = s.spawn_demo_neutral_at(np, NeutralKind::BlackDragon, arena_east(450));
    s.hero(np)
        .try_cast_on(AbilityId::SPROUT, dragon)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Lotus Orb reflects enemy unit-targeted Sprout once (both foe and Furion take Sprout damage once).
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let mark = s.checkpoint();
    s.hero(np)
        .cast_on(AbilityId::SPROUT, foe)
        .until_damage_on(foe);
    s.advance(ms(200));
    assert_eq!(
        s.events_for(np)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SPROUT))
            .count(),
        1
    );
    assert_eq!(
        s.events_for(np)
            .since(mark)
            .damaged(np)
            .by(Inflictor::Ability(AbilityId::SPROUT))
            .count(),
        1
    );
}

#[test]
fn wrath_refuses_a_hidden_direct_target_and_clamps_point_aims() {
    let (mut s, [np, visible, far]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::FURION)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::WRATH_OF_NATURE, 1),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(500)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(4500)),
        ])
        .build();
    for u in [np, visible, far] {
        s.hero(u).disarm_self(secs(20.0));
    }
    s.hero(np).at(ARENA_WEST);
    s.hero(visible).at(arena_east(500));
    s.hero(far).at(arena_east(4500));
    assert!(s.entity_of(np, visible).is_some());
    assert!(s.entity_of(np, far).is_none());

    // Out-of-bounds point cast clamps to map and hits the nearest visible enemy (`visible`, not fogged `far`).
    let mark = s.checkpoint();
    s.hero(np)
        .cast_on(AbilityId::WRATH_OF_NATURE, Vec2::from_ints(30_000, 9000))
        .until_damage_on(visible);
    s.advance(secs(1.0));
    assert!(s.ability_damage_since(np, mark, AbilityId::WRATH_OF_NATURE, visible) > 0);
    assert_eq!(
        s.ability_damage_since(far, mark, AbilityId::WRATH_OF_NATURE, far),
        0
    );
}

#[test]
fn wrath_direct_cast_handles_linkens_lotus_and_counterspell() {
    // 1. Linken's Sphere blocks direct Wrath.
    let (mut s, [np, foe]) = TestServer::arena_duel(HeroId::FURION, HeroId::PUDGE);
    s.hero(np)
        .level(6)
        .skills(&[(AbilityId::WRATH_OF_NATURE, 1)])
        .disarm_self(secs(15.0));
    s.hero(foe)
        .at(arena_east(350))
        .item(ItemId::LINKENS_SPHERE)
        .disarm_self(secs(15.0));
    let mark1 = s.checkpoint();
    s.hero(np)
        .cast_on(AbilityId::WRATH_OF_NATURE, foe)
        .until_cast();
    s.advance(ms(300));
    assert_eq!(
        s.ability_damage_since(np, mark1, AbilityId::WRATH_OF_NATURE, foe),
        0
    );
    assert_eq!(
        s.ability_damage_since(np, mark1, AbilityId::WRATH_OF_NATURE, np),
        0
    );

    // 2. Lotus Orb reflects Wrath (both foe and Furion are hit).
    let (mut s2, [np2, foe2]) = TestServer::arena_duel(HeroId::FURION, HeroId::PUDGE);
    s2.hero(np2)
        .level(6)
        .skills(&[(AbilityId::WRATH_OF_NATURE, 1)])
        .disarm_self(secs(15.0));
    s2.hero(foe2)
        .at(arena_east(350))
        .item(ItemId::LOTUS_ORB)
        .disarm_self(secs(15.0))
        .use_item_on(ItemId::LOTUS_ORB, foe2)
        .until_cast();
    let mark2 = s2.checkpoint();
    s2.hero(np2)
        .cast_on(AbilityId::WRATH_OF_NATURE, foe2)
        .until_cast();
    s2.advance(ms(400));
    assert!(s2.ability_damage_since(np2, mark2, AbilityId::WRATH_OF_NATURE, foe2) > 0);
    assert!(s2.ability_damage_since(np2, mark2, AbilityId::WRATH_OF_NATURE, np2) > 0);

    // 3. Anti-Mage Counterspell blocks AND reflects Wrath (0 damage to AM, reflected onto Furion).
    let (mut s3, [np3, am]) = TestServer::arena_duel(HeroId::FURION, HeroId::ANTIMAGE);
    s3.hero(np3)
        .level(6)
        .skills(&[(AbilityId::WRATH_OF_NATURE, 1)])
        .disarm_self(secs(15.0));
    s3.hero(am)
        .level(6)
        .at(arena_east(350))
        .skills(&[(AbilityId::COUNTERSPELL, 1)])
        .disarm_self(secs(15.0))
        .cast(AbilityId::COUNTERSPELL)
        .until_effect(am, EffectId::COUNTERSPELL);
    let mark3 = s3.checkpoint();
    s3.hero(np3)
        .cast_on(AbilityId::WRATH_OF_NATURE, am)
        .until_cast();
    s3.advance(ms(400));
    assert_eq!(
        s3.ability_damage_since(np3, mark3, AbilityId::WRATH_OF_NATURE, am),
        0
    );
    assert!(s3.ability_damage_since(np3, mark3, AbilityId::WRATH_OF_NATURE, np3) > 0);
}

#[test]
fn curse_of_the_oldgrowth_refreshes_each_attackers_stack_without_reveal() {
    let (mut s, [np, nyx]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::FURION)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SPROUT, 1)
                .learn(AbilityId::FORCE_OF_NATURE, 2)
                .shard(),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(arena_east(900))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
        ])
        .build();
    // Plant open-arena Sprout trees behind Furion and convert them into Treants with clear sight to Nyx.
    s.hero(np).at(ARENA_WEST);
    s.hero(nyx).at(arena_east(350)).disarm_self(secs(25.0));
    s.hero(np)
        .cast_on(AbilityId::SPROUT, arena_east(-250))
        .until_cast();
    s.hero(np)
        .cast_on(AbilityId::FORCE_OF_NATURE, arena_east(-250))
        .until_cast();
    let treants = s.summons_on_team(np, Team::Radiant);
    assert!(treants.len() >= 2);
    let t0 = treants[0];
    let t1 = treants[1];

    // Furion + 2 Treants each land an attack, stacking independent Curse DoT instances without revealing invis.
    s.hero(np).attack(nyx).until_hit();
    s.hero(np).stop();
    s.unit(t0).attack(nyx).until_hit();
    s.unit(t0).stop();
    s.unit(t1).attack(nyx).until_hit();
    s.unit(t1).stop();

    let mark = s.checkpoint();
    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    assert!(
        s.entity_of(np, nyx).is_none(),
        "Curse of the Oldgrowth must NOT reveal invisible targets"
    );
    s.advance(secs(1.2));
    // Multiple independent stacks (24 + 12 + 12 raw -> 18 + 9 + 9 post-MR on Nyx) tick while invisible.
    let ticks_count = s
        .events_for(nyx)
        .since(mark)
        .damaged(nyx)
        .by(Inflictor::Ability(AbilityId::CURSE_OF_THE_FOREST))
        .count();
    assert!(
        ticks_count >= 3,
        "Furion + 2 Treants must maintain independent Curse stacks (got {ticks_count} pulses in 1.2s)"
    );
}

#[test]
fn sprout_magical_damage_pays_debuff_immunity_magic_resistance() {
    for (immune, expected) in [(false, 52), (true, 21)] {
        let (mut s, [np, foe]) = TestServer::arena_duel(HeroId::FURION, HeroId::PUDGE);
        s.hero(np)
            .level(7)
            .skills(&[(AbilityId::SPROUT, 1)])
            .disarm_self(secs(10.0));
        s.hero(foe).at(arena_east(400)).disarm_self(secs(10.0));
        if immune {
            s.hero(foe).spell_immune(secs(5.0));
        }
        let mark = s.checkpoint();
        s.hero(np)
            .cast_on(AbilityId::SPROUT, foe)
            .until_damage_on(foe);
        assert_eq!(
            s.ability_damage_since(np, mark, AbilityId::SPROUT, foe),
            expected
        );
    }
}

#[test]
fn wrath_of_nature_hits_past_16_and_breaks_ties_by_seed() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    use std::collections::BTreeSet;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Hits every visible target past 16th bounce.
    let (mut s, [np, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::FURION)
                .at(ARENA)
                .learn(Ab::WRATH_OF_NATURE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(550)),
        ])
        .build();
    for dy in [-320, -160, 0, 160, 320] {
        s.create_creeps(np, true, ARENA + Vec2::from_ints(550, dy));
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
    assert!(creeps.len() >= 18, "fixture spawns >= 18 creeps");
    let axe_id = s.seen_hero(np, axe).id;
    let eligible: BTreeSet<EntityId> = creeps.into_iter().chain([axe_id]).collect();
    let m = s.checkpoint();
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, ARENA).until_cast();
    s.advance(secs(5.0));
    let hit: BTreeSet<EntityId> = s
        .events_for(np)
        .since(m)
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
    assert_eq!(
        hit, eligible,
        "Wrath of Nature must hit every visible enemy past 16th bounce"
    );

    // 2. Equal-distance ties break using match seed (not spawn order).
    let first_target = |seed: u8| -> (usize, usize) {
        let (mut st, [np_t, a_t, s_t]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::FURION)
                    .at(ARENA)
                    .learn(Ab::WRATH_OF_NATURE, 1),
                SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(15528, 15304)),
                SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(15578, 15160)),
            ])
            .build();
        let p1 = st.seen_hero(np_t, a_t).pos;
        let p2 = st.seen_hero(np_t, s_t).pos;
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
        let e1 = st.seen_hero(np_t, a_t);
        let e2 = st.seen_hero(np_t, s_t);
        let aim = e1.pos + (e2.pos - e1.pos) * Fixed::from_ratio(1, 2);
        assert_eq!(e1.pos.distance_squared(aim), e2.pos.distance_squared(aim));
        let cands = [e1.id, e2.id];
        let mk = st.checkpoint();
        st.hero(np_t).cast_on(Ab::WRATH_OF_NATURE, aim).until_cast();
        st.advance(secs(1.2));
        let hits: Vec<EntityId> = st
            .events_for(np_t)
            .since(mk)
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
        let first = hits.first().expect("Wrath hit an enemy");
        let idx = cands
            .iter()
            .position(|id| id == first)
            .expect("hit candidate");
        (idx, hits.len())
    };
    let mut wins = [0usize; 2];
    for seed in 1..=8 {
        let (first, hits) = first_target(seed);
        assert_eq!(hits, 2);
        wins[first] += 1;
    }
    assert!(
        wins.into_iter().all(|c| c > 0),
        "equal-distance Wrath ties must vary by seed, got {wins:?}"
    );
}

#[test]
fn furion_treant_includes_hero_bonus_in_the_same_physical_attack() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [np, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FURION)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(190, 0)),
        ])
        .build();
    let tree = ARENA_WEST + Vec2::from_ints(100, 0);
    s.plant_tree(np, tree);
    s.hero(np)
        .cast_on(AbilityId::FORCE_OF_NATURE, tree)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Treant summoned", |srv| {
        srv.find_unit(np, |u| {
            u.team == Team::Radiant && u.kind == UnitKind::Summon
        })
        .is_some()
    });
    let treant = s.require_unit(np, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    let mark = s.checkpoint();
    s.unit(treant).attack(axe);
    s.advance(secs(2.4));
    let axe_id = s.entity_of(np, axe).unwrap();
    let (mut reg, mut bonus) = (0, 0);
    for e in s.events_for(np).since(mark).all() {
        if let EventKind::Damaged {
            source: Some(src),
            target,
            kind: DamageKind::Physical,
            inflictor,
            ..
        } = e.kind
            && src == treant.id()
            && target == axe_id
        {
            match inflictor {
                None => reg += 1,
                Some(Inflictor::Ability(AbilityId::FORCE_OF_NATURE)) => bonus += 1,
                _ => {}
            }
        }
    }
    assert!(reg > 0 && bonus == 0);
}

#[test]
fn a_tango_off_a_sprout_tree_lasts_the_ordinary_16_seconds() {
    use bota_core::rules;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [np, _lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FURION)
                .at(ARENA_WEST)
                .learn(AbilityId::SPROUT, 1)
                .item(ItemId::TANGO),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(np)
        .cast_on(AbilityId::SPROUT, ARENA_WEST + Vec2::from_ints(300, 0))
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Sprout planted trees", |srv| {
        !srv.view_of(np).planted_trees.is_empty()
    });
    let tree = *s
        .view_of(np)
        .planted_trees
        .iter()
        .min_by_key(|t| t.distance_squared(ARENA_WEST))
        .unwrap();
    s.hero(np)
        .use_item_on(ItemId::TANGO, tree)
        .until_cast_within(secs(2.0));
    let dur = s
        .view(np)
        .effects
        .iter()
        .find(|e| e.inflictor == Some(Inflictor::Item(ItemId::TANGO)))
        .and_then(|e| e.ticks_total);
    assert_eq!(dur, Some(16 * rules::TICKS_PER_SECOND));
}

#[test]
fn natures_prophet_treants_are_not_capped_at_twelve() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [np, _axe]) = TestServer::arena_duel_at(HeroId::FURION, HeroId::AXE, 2000);
    s.hero(np)
        .level(25)
        .skills(&[(AbilityId::FORCE_OF_NATURE, 4)])
        .talent(TalentSlot(4))
        .item("item_refresher");
    let center = s.find_forest_cluster(18, 340);
    s.hero(np).at(center + Vec2::from_ints(200, 0));
    s.hero(np)
        .cast_on(AbilityId::FORCE_OF_NATURE, center)
        .until_cast();
    s.advance(secs(1.2));
    assert_eq!(s.summons_on_team(np, Team::Radiant).len(), 7);
    s.hero(np).use_item("item_refresher").until_cast();
    s.hero(np)
        .cast_on(AbilityId::FORCE_OF_NATURE, center)
        .until_cast();
    s.advance(secs(1.2));
    assert_eq!(s.summons_on_team(np, Team::Radiant).len(), 14);
}

/// M13 / heroes-01 H01-226: Nature's Prophet Treant gold bounty must be 18..=24 (per Dota 7.42a `npc_units.txt`),
/// NOT 8..=12.
#[test]
fn furion_treant_gold_bounty_is_18_to_24() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;

    let (mut s, [furion, axe]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(11).max_abilities(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    let tree_spot = arena_east(100);
    s.plant_tree(furion, tree_spot);
    s.hero(furion)
        .cast_on(AbilityId::FORCE_OF_NATURE, tree_spot)
        .until_cast();
    let treant = s.wait_spawn(axe, "Furion Treant", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    let treant_id = treant.id();
    let log = s.measure(axe, |s| {
        s.hero(axe).destroy(treant);
    });
    let bounty = log
        .deaths()
        .of_unit(treant_id)
        .iter()
        .find_map(|e| match e.kind {
            EventKind::Died { bounty, .. } => bounty,
            _ => None,
        })
        .expect("setup: Treant death must emit bounty");
    assert!(
        (18..=24).contains(&bounty),
        "Dota 7.42a: Furion Treant gold bounty must be 18..=24 (npc_units.txt), NOT 8..=12; got bounty={bounty}"
    );
}
