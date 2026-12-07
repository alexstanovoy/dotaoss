//! Protocol-only causal E2E tests for Skywrath Mage (`npc_dota_hero_skywrath_mage`, Dota 7.42a).

use bota_proto::{
    AbilityId, BarrierKind, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId,
    TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, ms, secs};

#[test]
fn arcane_bolt_int_scaling_vision_linkens_shard_scepter_and_talents() {
    let (mut s, [hero, foe]) =
        TestServer::arena_duel_fog(HeroId::SKYWRATH_MAGE, HeroId::PUDGE, 400);
    s.hero(hero).level(10).learn(AbilityId::ARCANE_BOLT, 4);
    s.disarm_all(&[hero, foe], secs(20.0));

    // Base cast range at L4 is 875.
    assert_eq!(
        s.view(hero).ability(AbilityId::ARCANE_BOLT).range,
        Some(875)
    );

    // 150 + 1.5 * (25 + 9 * 4.1) = 242.85 through Pudge's 27% MR -> 178.
    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_BOLT, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ARCANE_BOLT))
            .total(),
        178
    );

    // Linken's Sphere blocks Arcane Bolt on impact.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(hero).refresh();
    let hp_blocked = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_BOLT, foe)
        .until_launched();
    s.wait_for_no_projectiles(hero, secs(3.0));
    assert!(s.view(foe).hp >= hp_blocked);

    // L10L (+125 cast range -> 1000 & pierces debuff immunity) + L25R (+1.5x INT multiplier).
    let drop_at = s.view(foe).pos;
    s.hero(foe).drop_item(ItemId::LINKENS_SPHERE, drop_at);
    s.hero(hero)
        .level(25)
        .talent("special_bonus_unique_skywrath_6")
        .talent("special_bonus_unique_skywrath_2")
        .refresh();
    // Verify 1000u cast range behaviorally: rooted Skywrath casts Arcane Bolt at 960u (> base 875u).
    let saved_foe_pos = s.view(foe).pos;
    s.hero(foe)
        .level(20)
        .set_pools(100, 100)
        .at(ARENA_WEST + Vec2::from_ints(960, 0));
    // Place an allied vision helper near foe since fog/trees can block 960u sightline.
    let spotter = s.spawn_created_hero(
        hero,
        HeroId::AXE,
        false,
        ARENA_WEST + Vec2::from_ints(860, 0),
    );
    s.hero(foe).control(hero, ControlKind::Root, secs(2.0));
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_BOLT, foe)
        .until_launched();
    s.wait_for_no_projectiles(hero, secs(3.0));
    s.unit(spotter).remove_hero();
    s.hero(foe).set_pools(100, 100).at(saved_foe_pos);
    s.hero(hero).refresh();

    // With L10L talent, Arcane Bolt targets and damages BKB foe!
    s.activate_bkb(foe);
    let m_bkb = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_BOLT, foe)
        .until_damage_on(foe);
    let bkb_dmg = s
        .events_for(hero)
        .since(m_bkb)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::ARCANE_BOLT))
        .total();
    assert!(
        bkb_dmg > 100,
        "L10L Arcane Bolt damages BKB target, got {bkb_dmg}"
    );

    // Without BKB, Shard (+2) + Scepter (+1) fire extra bolts hitting nearby hero and creep!
    s.wait_until(secs(10.0), "BKB expires", |srv| {
        !srv.view(foe).is_debuff_immune()
    });
    let foe2 = s.spawn_created_hero(
        hero,
        HeroId::SVEN,
        true,
        ARENA_WEST + Vec2::from_ints(450, 100),
    );
    let creep = s.spawn_demo_melee_creep(hero, Team::Dire, ARENA_WEST + Vec2::from_ints(450, 50));
    s.hero(hero).shard().scepter().refresh();
    let foe2_hp = s.unit_view(foe2).hp;
    let creep_hp = s.unit_view(creep).hp;
    let m_multi = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_BOLT, foe)
        .until_damage_on(foe);
    s.wait_for_no_projectiles(hero, secs(1.5));
    assert!(
        s.events_for(hero)
            .since(m_multi)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ARCANE_BOLT))
            .total()
            > 250
    );
    assert!(s.unit_view(foe2).hp < foe2_hp);
    assert!(s.try_unit_view(creep).is_none_or(|u| u.hp < creep_hp));
}

#[test]
fn concussive_shot_hero_priority_aoe_slow_scepter_and_talents() {
    let (mut s, [hero, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::CONCUSSIVE_SHOT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(700, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2650, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, foe2], secs(20.0));
    let near_creep =
        s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(300, 0));
    let creep_near_foe =
        s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(750, 0));
    let near_creep_hp = s.unit_view(near_creep).hp;
    let creep_near_hp = s.unit_view(creep_near_foe).hp;
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(280));

    let m0 = s.checkpoint();
    s.hero(hero)
        .cast(AbilityId::CONCUSSIVE_SHOT)
        .until_effect(foe, EffectId::CONCUSSIVE_SHOT_SLOW);
    assert_eq!(
        s.unit_view(near_creep).hp,
        near_creep_hp,
        "Concussive Shot must prioritize enemy hero over closer creep"
    );
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::CONCUSSIVE_SHOT))
            .total(),
        219
    );
    assert_eq!(creep_near_hp - s.unit_view(creep_near_foe).hp, 300);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(168));

    // Basic dispel removes Concussive Shot slow.
    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::CONCUSSIVE_SHOT_SLOW));

    // L15L (+25% slow -> 65%, hits 100 floor) + L20R (global range) + Scepter (2nd shot at nearby foe2).
    s.hero(hero)
        .talent(TalentSlot(2))
        .talent(TalentSlot(5))
        .scepter()
        .refresh();
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(2500, 0));
    s.hero(hero)
        .cast(AbilityId::CONCUSSIVE_SHOT)
        .until_effect(foe, EffectId::CONCUSSIVE_SHOT_SLOW);
    s.wait_for_effect(foe2, EffectId::CONCUSSIVE_SHOT_SLOW, secs(1.5));
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(100));
}

#[test]
fn ancient_seal_silence_mr_reduction_scepter_and_talents() {
    let (mut s, [hero, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::ANCIENT_SEAL, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, foe2], secs(15.0));
    assert_fixed_near(
        s.view(foe).magic_resist,
        Fixed::from_ratio(27, 100),
        bota_proto::Fixed { raw: 8 },
        "Pudge base 27% MR",
    );

    s.hero(hero)
        .cast_on(AbilityId::ANCIENT_SEAL, foe)
        .until_effect(foe, EffectId::ANCIENT_SEAL);
    assert!(s.view(foe).is_silenced());
    // L4 -28% MR: 1 - 0.73 * 1.28 = 0.0656.
    assert_fixed_near(
        s.view(foe).magic_resist,
        Fixed::from_ratio(656, 10_000),
        bota_proto::Fixed { raw: 16 },
        "L4 Ancient Seal MR",
    );

    // L15R (-5s CD: 14s -> 9s) + L20L (-8% MR -> 0.0072) + Scepter (hits secondary foe2 within 500u).
    s.hero(hero)
        .talent(TalentSlot(3))
        .talent(TalentSlot(4))
        .scepter()
        .refresh();
    s.hero(hero)
        .cast_on(AbilityId::ANCIENT_SEAL, foe)
        .until_effect(foe2, EffectId::ANCIENT_SEAL);
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::ANCIENT_SEAL),
        secs(9.0)
    );
    assert_fixed_near(
        s.view(foe).magic_resist,
        Fixed::from_ratio(72, 10_000),
        bota_proto::Fixed { raw: 16 },
        "L20L Ancient Seal MR",
    );
}

#[test]
fn shield_of_the_scion_innate_barrier_int_stacks_break_and_l10_talent() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::ARCANE_BOLT, 4)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));
    let int_before = s.view(hero).attributes.intelligence;

    // Dagon item damage does NOT trigger Shield of the Scion!
    s.hero(hero)
        .use_item_on(ItemId::DAGON, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.view(hero)
            .barrier_remaining(EffectId::SHIELD_OF_THE_SCION_BARRIER),
        0,
        "Dagon must not trigger Shield of the Scion"
    );

    // Arcane Bolt hero damage grants 28 magical barrier and +1 INT stack at L10.
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_BOLT, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.view(hero)
            .barrier_remaining(EffectId::SHIELD_OF_THE_SCION_BARRIER),
        28
    );
    assert_eq!(
        s.view(hero)
            .effects
            .iter()
            .filter(|e| e.id == EffectId::SHIELD_OF_THE_SCION_STACK)
            .count(),
        1
    );
    assert_eq!(
        s.view(hero).attributes.intelligence,
        int_before + Fixed::ONE
    );

    // Magical barrier absorbs 20 Magical damage whole.
    let m_abs = s.checkpoint();
    s.hero(foe).damage_on(hero, 20, DamageKind::Magical);
    assert_eq!(s.events_for(hero).since(m_abs).damaged(hero).total(), 0);
    assert!(
        s.view(hero)
            .barrier_remaining(EffectId::SHIELD_OF_THE_SCION_BARRIER)
            < 28
    );

    // L10R (+5 barrier per stack -> 33 after dispelling prior barrier).
    s.hero(hero).talent(TalentSlot(1)).refresh();
    s.basic_dispel_buffs_on(foe, hero);
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_BOLT, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.view(hero)
            .barrier_remaining(EffectId::SHIELD_OF_THE_SCION_BARRIER),
        33
    );
    assert_eq!(
        s.view(hero)
            .effects
            .iter()
            .filter(|e| e.id == EffectId::SHIELD_OF_THE_SCION_STACK)
            .count(),
        2
    );

    // Break disables gaining new Shield of the Scion stacks.
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    s.hero(hero).refresh();
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_BOLT, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.view(hero)
            .effects
            .iter()
            .filter(|e| e.id == EffectId::SHIELD_OF_THE_SCION_STACK)
            .count(),
        2
    );
    let _ = BarrierKind::Magical;
}

#[test]
fn mystic_flare_even_damage_split_scepter_and_l25_talent() {
    // 1. Single hero takes full L3 damage (20 beats of 50 = 1000).
    let (mut s1, [hero1, foe1]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MYSTIC_FLARE, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(25),
        ])
        .build();
    s1.disarm_all(&[hero1, foe1], secs(10.0));
    s1.hero(hero1).control(foe1, ControlKind::Root, secs(5.0));
    let foe_pos = s1.view(foe1).pos;
    let hp_before1 = s1.view(foe1).hp;
    let m1 = s1.checkpoint();
    s1.hero(hero1)
        .cast_on(AbilityId::MYSTIC_FLARE, foe_pos)
        .until_cast();
    s1.advance(secs(2.35));
    assert_eq!(
        s1.events_for(hero1)
            .since(m1)
            .damaged(foe1)
            .by(Inflictor::Ability(AbilityId::MYSTIC_FLARE))
            .amounts(),
        [50; 20]
    );
    let solo_dealt = hp_before1 - s1.view(foe1).hp;
    assert!((950..=1120).contains(&solo_dealt));

    // 2. Two heroes inside same Mystic Flare split damage evenly (20 beats of 25 each).
    let (mut s2, [hero2, f2a, f2b]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MYSTIC_FLARE, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(25),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(520, 0))
                .level(25),
        ])
        .build();
    s2.disarm_all(&[hero2, f2a, f2b], secs(10.0));
    s2.hero(hero2).control(f2a, ControlKind::Root, secs(5.0));
    s2.hero(hero2).control(f2b, ControlKind::Root, secs(5.0));
    let m2 = s2.checkpoint();
    s2.hero(hero2)
        .cast_on(AbilityId::MYSTIC_FLARE, foe_pos)
        .until_cast();
    s2.advance(secs(2.35));
    assert_eq!(
        s2.events_for(hero2)
            .since(m2)
            .damaged(f2a)
            .by(Inflictor::Ability(AbilityId::MYSTIC_FLARE))
            .amounts(),
        [25; 20]
    );
    assert_eq!(
        s2.events_for(hero2)
            .since(m2)
            .damaged(f2b)
            .by(Inflictor::Ability(AbilityId::MYSTIC_FLARE))
            .amounts(),
        [25; 20]
    );

    // 3. Scepter on solo enemy spawns ONLY 1 flare (never 2x overlapping damage).
    let (mut s3, [hero3, foe3]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MYSTIC_FLARE, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(25),
        ])
        .build();
    s3.disarm_all(&[hero3, foe3], secs(10.0));
    s3.hero(hero3).control(foe3, ControlKind::Root, secs(5.0));
    let hp3 = s3.view(foe3).hp;
    s3.hero(hero3)
        .cast_on(AbilityId::MYSTIC_FLARE, foe_pos)
        .until_cast();
    s3.advance(ms(300));
    assert_eq!(s3.ground_zone_count(hero3, AbilityId::MYSTIC_FLARE), 1);
    s3.advance(secs(2.05));
    assert_eq!(hp3 - s3.view(foe3).hp, solo_dealt);

    // 4. Scepter spawns 2nd flare on separate enemy at 850u, and L25L adds +350 damage.
    let (mut s4, [hero4, foe4, far4]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::MYSTIC_FLARE, 3)
                .talent(TalentSlot(6))
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(25),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(850, 0))
                .level(25),
        ])
        .build();
    s4.disarm_all(&[hero4, foe4, far4], secs(10.0));
    s4.hero(hero4).control(foe4, ControlKind::Root, secs(5.0));
    s4.hero(hero4).control(far4, ControlKind::Root, secs(5.0));
    let hp_main = s4.view(foe4).hp;
    let hp_second = s4.view(far4).hp;
    s4.hero(hero4)
        .cast_on(AbilityId::MYSTIC_FLARE, foe_pos)
        .until_cast();
    s4.advance(secs(2.35));
    assert!(hp_main - s4.view(foe4).hp > solo_dealt);
    assert!(hp_second - s4.view(far4).hp > 900);
}

#[test]
fn skywrath_shield_of_the_scion_expires_arcane_bolt_int_independently() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 2. Skywrath Shield of the Scion expires +1 INT independently per Arcane Bolt (25s).
    let (mut sw, [sky, axes]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA)
                .learn(Ab::ARCANE_BOLT, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    let int0 = sw.view(sky).attributes.intelligence;
    let m1 = sw.checkpoint();
    sw.hero(sky).cast_on(Ab::ARCANE_BOLT, axes).until_cast();
    sw.wait_until(secs(2.0), "first Arcane Bolt lands", |s| {
        s.events_for(sky)
            .since(m1)
            .damaged(axes)
            .by(Inflictor::Ability(Ab::ARCANE_BOLT))
            .any()
    });
    let t_hit1 = sw.game_time();
    assert_eq!(
        sw.view(sky).attributes.intelligence - int0,
        Fixed::from_int(1)
    );
    sw.advance(secs(4.0));
    sw.hero(sky).refresh_hero(true, true);
    let m2 = sw.checkpoint();
    sw.hero(sky).cast_on(Ab::ARCANE_BOLT, axes).until_cast();
    sw.wait_until(secs(2.0), "second Arcane Bolt lands", |s| {
        s.events_for(sky)
            .since(m2)
            .damaged(axes)
            .by(Inflictor::Ability(Ab::ARCANE_BOLT))
            .any()
    });
    assert_eq!(
        sw.view(sky).attributes.intelligence - int0,
        Fixed::from_int(2)
    );
    let remaining = (t_hit1 + secs(25.1)).saturating_sub(sw.game_time());
    sw.advance(remaining);
    assert_eq!(
        sw.view(sky).attributes.intelligence - int0,
        Fixed::from_int(1),
        "first Arcane Bolt INT stack expires while second remains"
    );
}

#[test]
fn skywrath_shield_of_the_scion_does_not_trigger_from_dagon() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;

    let (mut s, [sky, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_dagon")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(sky)
        .use_item_on("item_dagon", axe)
        .until_damage_on(axe);
    s.events_for(sky)
        .since(mark)
        .damaged(axe)
        .by_item("item_dagon")
        .assert_any();
    assert!(
        !s.view(sky)
            .has_effect(EffectId::SHIELD_OF_THE_SCION_BARRIER)
    );
}

#[test]
fn skywrath_shield_of_the_scion_keeps_each_arcane_bolt_barrier_on_its_own_timer() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sky, axe]) = TestServer::arena_duel_at(HeroId::SKYWRATH_MAGE, HeroId::AXE, 250);
    s.hero(sky).level(18).max_abilities().refresh();
    let barrier =
        |s: &TestServer| -> u32 { s.view(sky).barriers.iter().map(|b| b.remaining).sum() };
    s.hero(sky).cast_on(AbilityId::ARCANE_BOLT, axe).until_hit();
    let one_stack = barrier(&s);
    assert!(one_stack > 0);
    s.advance(secs(2.8));
    s.hero(sky)
        .refresh()
        .cast_on(AbilityId::ARCANE_BOLT, axe)
        .until_hit();
    s.advance(secs(7.2));
    assert_eq!(barrier(&s), one_stack);
}

#[test]
fn skywrath_mystic_flare_destroys_manta_illusions_even_beside_a_real_hero() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [sky, axe]) = TestServer::arena_duel_at(HeroId::SKYWRATH_MAGE, HeroId::AXE, 1200);
    s.hero(sky)
        .level(18)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe).item(ItemId::MANTA).at(arena_east(350)).stop();
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Axe Manta illusions spawn", |s| {
        s.illusions_on_team(axe, Team::Dire).len() == 2
    });
    let illus = s.illusions_on_team(axe, Team::Dire);
    for &ill in &illus {
        s.unit(ill).root_self(secs(10.0)).disarm_self(secs(10.0));
    }
    s.hero(sky)
        .cast_on(AbilityId::MYSTIC_FLARE, arena_east(350))
        .until_cast();
    s.advance(ms(700));
    let surviving = illus
        .iter()
        .filter(|&&ill| s.try_unit_view(ill).is_some_and(|u| u.hp > 0))
        .count();
    assert_eq!(surviving, 0);
}

#[test]
fn skywrath_ancient_seal_silences_a_centaur_without_amplifying_spell_damage() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn camp_neutral_id(
        s: &bota_testkit::TestServer,
        viewer: bota_testkit::SeatHandle,
        kind: NeutralKind,
        near: Vec2,
    ) -> EntityId {
        s.view_of(viewer)
            .units
            .iter()
            .filter(|u| u.neutral_creep == Some(kind.id()))
            .min_by_key(|u| u.pos.distance_squared(near))
            .expect("neutral visible to hero")
            .id
    }

    let (mut s, [sky, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(sky).level(18).max_abilities().item(ItemId::DAGON);
    let (_cent_h, cent_pos) = s.spawn_camp_neutral(sky, NeutralKind::CentaurKhan);
    s.hero(sky)
        .at(cent_pos + Vec2::from_ints(-250, 0))
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    let cid = camp_neutral_id(&s, sky, NeutralKind::CentaurKhan, cent_pos);

    let m1 = s.checkpoint();
    s.hero(sky).use_item_on(ItemId::DAGON, cid).until_cast();
    s.advance(ms(300));
    let before = s
        .events_for(sky)
        .since(m1)
        .damaged_unit(cid)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];

    s.hero(sky).refresh();
    s.hero(sky)
        .cast_on(AbilityId::ANCIENT_SEAL, cid)
        .until_cast();
    s.advance(ms(350));
    assert!(
        s.view_of(sky)
            .unit(cid)
            .expect("Centaur visible")
            .effects
            .iter()
            .any(|e| e.id == EffectId::ANCIENT_SEAL)
    );
    let m2 = s.checkpoint();
    s.hero(sky).use_item_on(ItemId::DAGON, cid).until_cast();
    s.advance(ms(300));
    let after = s
        .events_for(sky)
        .since(m2)
        .damaged_unit(cid)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    assert_eq!(after, before);
}

/// H3-105 (M12): `skywrath_mage_arcane_bolt` Aghanim's Scepter no longer fires an extra bolt
/// (extra bolts moved to Aghanim's Shard in 7.36).
#[test]
fn skywrath_mage_scepter_without_shard_fires_only_one_arcane_bolt() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sky, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .scepter(), // Scepter ONLY (no Shard)
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(300, 150))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(40)
    .passive()
    .build();

    let sec_hp_before = s.view(sven).hp;
    s.hero(sky)
        .cast_on(AbilityId::ARCANE_BOLT, axe)
        .until_hit_on(axe);
    s.advance(secs(0.5));
    assert!(
        s.view(axe).hp < s.view(axe).max_hp,
        "precondition: primary Arcane Bolt must hit Axe"
    );
    assert_eq!(
        s.view(sven).hp,
        sec_hp_before,
        "Dota 7.42a: Scepter without Shard must NOT fire a second Arcane Bolt"
    );
}
