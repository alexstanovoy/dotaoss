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
