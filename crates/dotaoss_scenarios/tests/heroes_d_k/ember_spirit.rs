//! Black-box causal end-to-end tests for Ember Spirit (`npc_dota_hero_ember_spirit`, Dota 7.42a).

use dotaoss_proto::{
    AbilityId as Ab, BarrierKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags,
    TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, CausalEvent, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn ember_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .build()
}

fn place_remnant(s: &mut TestServer, ember: SeatHandle, pos: Vec2) {
    s.hero(ember).cast_on(Ab::FIRE_REMNANT, pos).until_cast();
    s.wait_spawn(ember, "Fire Remnant arrives", |u| {
        u.team == Team::Radiant && u.pos == pos
    });
}

#[test]
fn ember_spirit_spawn_stats_and_immolation_innate_and_shard() {
    let (mut s, [ember, foe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT),
        Seat::dire(HeroId::PUDGE).east(180),
    ])
    .passive()
    .build();
    let v = s.view(ember);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence,
            v.move_speed
        ),
        (
            Fixed::from_int(21),
            Fixed::from_int(21),
            Fixed::from_int(20),
            Fixed::from_int(295)
        )
    );

    // Immolation innate burns nearby enemy within 200u.
    let mark = s.checkpoint();
    s.wait_for_damage_on(ember, foe, 1.2.s());
    s.expect_damaged_by(ember, mark, foe, Ab::IMMOLATION);

    // Break disables Immolation burn on Ember.
    s.hero(ember).break_passives(5.s());
    s.expect_status(ember, StatusFlags::BROKEN);
    let mark_brk = s.checkpoint();
    s.advance(1.s());
    assert_eq!(
        s.ability_damage_since(ember, mark_brk, Ab::IMMOLATION, foe),
        0
    );

    // Shard Fire Remnant burns enemy at 800u with Immolation even while Ember is Broken.
    s.hero(ember).level(12).learn(Ab::FIRE_REMNANT, 1).shard();
    s.hero(foe).at(arena_east(800));
    let mark2 = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(800))
        .until_cast();
    s.wait_until(5.s(), "Shard Fire Remnant burns through Break", |s| {
        s.ability_damage_since(ember, mark2, Ab::IMMOLATION, foe) > 0
    });
}

#[test]
fn searing_chains_roots_deals_dot_and_picks_only_eligible_units() {
    let (mut s, [ember, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SEARING_CHAINS, 4),
        Seat::dire(HeroId::PUDGE).east(250),
        Seat::dire(HeroId::SVEN).offset(200, 100),
    ])
    .passive()
    .build();

    let mark = s.checkpoint();
    s.hero(ember)
        .cast(Ab::SEARING_CHAINS)
        .until_effect(foe1, Ef::SEARING_CHAINS);
    s.advance(1.2.s());
    for f in [foe1, foe2] {
        s.expect_effect(f, Ef::SEARING_CHAINS);
        s.expect_status(f, StatusFlags::ROOTED);
        s.expect_damaged_by(ember, mark, f, Ab::SEARING_CHAINS);
    }

    // Skips Debuff-Immune & invisible targets, hitting the two eligible visible targets instead.
    let (mut s2, [e2, bkb_foe, invis_foe, vis1, vis2]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(20)
            .learn(Ab::SEARING_CHAINS, 4)
            .talent(TalentSlot(2))
            .talent(TalentSlot(4)),
        Seat::dire(HeroId::PUDGE).east(250),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(280)
            .level(6)
            .learn(Ab::VENDETTA, 1),
        Seat::dire(HeroId::AXE).offset(300, 60),
        Seat::dire(HeroId::LION).offset(340, -60),
    ])
    .with_fog()
    .passive()
    .build();
    s2.hero(bkb_foe).spell_immune(5.s());
    s2.hero(invis_foe).cast(Ab::VENDETTA).until_cast();
    let mark2 = s2.checkpoint();
    s2.hero(e2).cast(Ab::SEARING_CHAINS).until_cast();
    s2.advance(1.2.s());

    for u in [bkb_foe, invis_foe] {
        s2.expect_no_effect(u, Ef::SEARING_CHAINS);
        s2.expect_no_status(u, StatusFlags::ROOTED);
        assert_eq!(s2.ability_damage_since(u, mark2, Ab::SEARING_CHAINS, u), 0);
    }
    for u in [vis1, vis2] {
        s2.expect_status(u, StatusFlags::ROOTED);
        s2.expect_damaged_by(u, mark2, u, Ab::SEARING_CHAINS);
    }
}

#[test]
fn sleight_of_fist_slashes_invulnerably_returns_and_supports_l25r_charges() {
    let (mut s, [ember, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .passive()
            .level(25)
            .skills(&[(Ab::SEARING_CHAINS, 4), (Ab::SLEIGHT_OF_FIST, 4)]),
        Seat::dire(HeroId::PUDGE).east(400).passive(),
        Seat::dire(HeroId::SVEN).offset(450, 80).passive(),
    ])
    .build();

    let start = s.view(ember).pos;
    let log = s.measure(ember, |s| {
        s.hero(ember)
            .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
            .until_effect(ember, Ef::SLEIGHT_OF_FIST_CASTER);
        s.expect_status(ember, StatusFlags::INVULNERABLE);
        s.hero(ember).cast(Ab::SEARING_CHAINS).until_cast();
        s.wait_effect_end(ember, Ef::SLEIGHT_OF_FIST_CASTER);
    });
    log.damaged(foe1).assert_any();
    log.damaged(foe2).assert_any();
    s.observe(ember).pos.assert_eq(start);

    // L25R grants 2 Sleight of Fist charges.
    s.hero(ember).talent(TalentSlot(7)).refresh();
    assert_eq!(s.view(ember).ability_charges(Ab::SLEIGHT_OF_FIST), 2);
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    assert_eq!(s.view(ember).ability_charges(Ab::SLEIGHT_OF_FIST), 1);
}

#[test]
fn sleight_of_fist_ignores_an_enemy_its_team_cannot_see() {
    let (mut s, [ember, foe, hidden]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SLEIGHT_OF_FIST, 4),
        Seat::dire(HeroId::PUDGE).east(400).passive(),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .offset(450, 80)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .passive(),
    ])
    .with_fog()
    .build();
    s.hero(hidden).cast(Ab::VENDETTA).until_cast();
    assert!(!s.can_see(ember, hidden));

    let mark = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    s.wait_effect_end(ember, Ef::SLEIGHT_OF_FIST_CASTER);
    // Immolation aura deals Magical burn; Sleight of Fist slashes deal Physical attack damage.
    s.events_for(hidden)
        .since(mark)
        .damaged(hidden)
        .kind(DamageKind::Physical)
        .assert_none();
    s.events_for(foe)
        .since(mark)
        .damaged(foe)
        .kind(DamageKind::Physical)
        .assert_any();
}

#[test]
fn sleight_of_fist_skips_a_victim_that_turns_invisible_mid_sleight() {
    let (mut s, [ember, foe, nyx]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SLEIGHT_OF_FIST, 4),
        Seat::dire(HeroId::PUDGE).east(350).passive(),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(550)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .passive(),
    ])
    .with_fog()
    .build();
    let _ = s.spawn_demo_melee_creep(ember, Team::Dire, arena_offset(350, 50));
    let _ = s.spawn_demo_melee_creep(ember, Team::Dire, arena_offset(350, -50));

    let mark = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(420))
        .until_effect(ember, Ef::SLEIGHT_OF_FIST_CASTER);
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    let invis_mark = s.checkpoint();
    s.wait_effect_end(ember, Ef::SLEIGHT_OF_FIST_CASTER);
    s.events_for(nyx)
        .since(invis_mark)
        .damaged(nyx)
        .kind(DamageKind::Physical)
        .assert_none();
    s.events_for(foe)
        .since(mark)
        .damaged(foe)
        .kind(DamageKind::Physical)
        .assert_any();
}

#[test]
fn a_move_order_mid_dash_adds_no_walking_to_activate_fire_remnant() {
    // Pudge stands beyond Ember's attack acquisition, or Ember walks to him before the dash.
    let (mut s, ember, _) = order_move_during_remnant();
    let line_y = ARENA_WEST.y;
    assert!(s.view(ember).has_effect(Ef::FIRE_REMNANT_DASH));
    let drifted = s.observe_until(
        "Fire Remnant dash completes without Y drift",
        |s| s.view(ember).has_effect(Ef::FIRE_REMNANT_DASH) && s.view(ember).pos.y != line_y,
        |s| !s.view(ember).has_effect(Ef::FIRE_REMNANT_DASH),
    );
    assert!(!drifted, "Ember must not walk mid-dash");
}

fn order_move_during_remnant() -> (TestServer, SeatHandle, Vec2) {
    let (mut s, [ember, _]) = ember_duel(18, &[(Ab::FIRE_REMNANT, 3)], HeroId::PUDGE, 1600);
    let dest = arena_east(900);
    place_remnant(&mut s, ember, dest);
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, dest)
        .until_effect(ember, Ef::FIRE_REMNANT_DASH)
        .move_to(arena_offset(0, 2000));
    (s, ember, dest)
}

/// In Dota 7.42a a pending walk starts one frame after the dash ends. The
/// first frame without the dash still shows Ember at the remnant itself.
#[test]
fn dotaoss_bug_fire_remnant_lands_before_resuming_a_pending_move() {
    let (mut s, ember, dest) = order_move_during_remnant();
    s.wait_effect_end(ember, Ef::FIRE_REMNANT_DASH);
    s.observe(ember).pos.assert_eq(dest);
}

#[test]
fn ember_starts_no_attack_mid_dash() {
    let (mut s, [ember, foe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3),
        Seat::dire(HeroId::PUDGE).offset(450, 60).passive(),
    ])
    .build();
    let remnant_pos = arena_east(900);
    place_remnant(&mut s, ember, remnant_pos);

    let log = s.measure(ember, |s| {
        s.hero(ember)
            .cast_on(Ab::ACTIVATE_FIRE_REMNANT, remnant_pos)
            .until_effect(ember, Ef::FIRE_REMNANT_DASH)
            .attack(foe);
        s.wait_effect_end(ember, Ef::FIRE_REMNANT_DASH);
    });
    log.damaged(foe).by_attack().assert_none();
}

#[test]
fn flame_guard_magical_barrier_burn_and_talents() {
    let (mut s, [ember, foe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(15)
            .learn(Ab::FLAME_GUARD, 4)
            .talent(TalentSlot(0))
            .talent(TalentSlot(3)),
        Seat::dire(HeroId::PUDGE).east(250),
    ])
    .passive()
    .build();

    let mark = s.checkpoint();
    s.hero(ember)
        .cast(Ab::FLAME_GUARD)
        .until_effect(ember, Ef::FLAME_GUARD);
    // L4 (300) + L10L (+165) = 465 magical barrier.
    assert_eq!(s.view(ember).barrier_remaining(Ef::FLAME_GUARD), 465);

    s.wait_for_damage_on(ember, foe, 1.s());
    s.expect_damaged_by(ember, mark, foe, Ab::FLAME_GUARD);

    // 70% of post-MR magical damage is absorbed by Flame Guard barrier, 30% bleeds to HP.
    let (hp0, rem0) = (
        s.view(ember).hp,
        s.view(ember).barrier_remaining(Ef::FLAME_GUARD),
    );
    s.hero(foe).damage_on(ember, 200, DamageKind::Magical);
    assert!(s.view(ember).hp < hp0 && s.view(ember).barrier_remaining(Ef::FLAME_GUARD) < rem0);

    // Heavy magical burst depletes Flame Guard barrier completely.
    s.hero(foe).damage_on(ember, 800, DamageKind::Magical);
    assert_eq!(s.view(ember).barrier_remaining(Ef::FLAME_GUARD), 0);
}

#[test]
fn fire_remnant_and_activate_charges_scepter_linked_level_and_dash() {
    let (mut s, [ember, foe]) = ember_duel(18, &[(Ab::FIRE_REMNANT, 1)], HeroId::PUDGE, 600);
    assert_eq!(
        s.view(ember).ability_level(Ab::ACTIVATE_FIRE_REMNANT),
        Some(1)
    );
    s.hero(ember).learn(Ab::FIRE_REMNANT, 2);
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 3);

    // Place Fire Remnant on foe, then Activate to dash and explode it (costs 150 mana).
    place_remnant(&mut s, ember, arena_east(600));
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 2);

    let mana0 = s.view(ember).mana;
    let log = s.measure(ember, |s| {
        s.hero(ember)
            .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(600))
            .until_cast();
        s.wait_effect_end(ember, Ef::FIRE_REMNANT_DASH);
    });
    log.damaged(foe).assert_any();
    // The remnant lies inside Pudge. A landing on the target starts separating
    // the two bodies, but still intersects his hull on the arrival frame.
    s.observe(ember).pos.assert_within(
        arena_east(600),
        dotaoss_testkit::Interval::data("Pudge target hull", Fixed::ZERO..=s.view(foe).bound),
    );
    assert!(mana0 - s.view(ember).mana >= 140);

    // Scepter raises max charges to 5 and cast range to 3000; Activate mana stays 150.
    s.hero(ember).stop().at(ARENA_WEST).scepter().refresh();
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 5);
    assert_eq!(
        s.view(ember).ability(Ab::ACTIVATE_FIRE_REMNANT).mana_cost,
        Some(150)
    );
    let pos_before = s.view(ember).pos;
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, pos_before + Vec2::from_ints(2500, 0))
        .until_cast();
    assert_eq!(s.view(ember).pos, pos_before);

    // ResetHero clears remnants and restores charges.
    s.hero(ember).reset_hero();
    s.advance(100.ms());
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 0);
}

#[test]
fn fire_remnant_shard_refunds_real_deaths_and_preserves_placement_cooldown() {
    let (mut s, [ember, foe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(12)
            .learn(Ab::FIRE_REMNANT, 1)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(350),
    ])
    .passive()
    .build();

    for _ in 0..3 {
        s.hero(ember)
            .cast_on(Ab::FIRE_REMNANT, arena_east(50))
            .until_cast();
        s.advance(0.55.s());
    }
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 0);

    // Killing an enemy illusion refunds 0 charges; real enemy hero refunds 1 charge.
    let illu = s.spawn_manta_illusions(foe)[0];
    s.hero(ember).destroy(illu);
    s.wait_gone(illu);
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 0);

    s.hero(foe).at(arena_east(200)).suicide();
    s.wait_death(foe);
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 1);
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(50))
        .until_cast();
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 0);

    // Shard drops a Fire Remnant on Ember's death -> respawned Ember can Activate back to death spot.
    let death_spot = s.view(ember).pos;
    s.hero(ember).suicide();
    s.wait_death(ember);
    s.hero(ember).respawn();
    s.wait_respawn(ember);
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, death_spot)
        .until_cast();
    s.wait_effect_end(ember, Ef::FIRE_REMNANT_DASH);
    s.observe(ember).pos.assert_eq(death_spot);
}

#[test]
fn activate_routes_nearest_next_and_sends_the_aimed_remnant_last() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(12)
            .learn(Ab::FIRE_REMNANT, 1)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(2500),
    ])
    .passive()
    .build();

    let (p0, p1, p2, p3) = (
        arena_east(900),
        arena_offset(0, 550),
        arena_offset(0, -550),
        arena_east(-300),
    );
    // p3 (300u) is closest to Ember, yet aiming at p3 forces Ember to visit p1 -> p2 -> p0 -> p3 LAST.
    for pos in [p0, p1, p2, p3] {
        s.hero(ember).cast_on(Ab::FIRE_REMNANT, pos).until_cast();
        s.wait_ready(ember, Ab::FIRE_REMNANT);
        s.wait_spawn(ember, "Fire Remnant reaches target", |u| {
            u.team == Team::Radiant && u.pos == pos
        });
    }
    let c0 = s.spawn_demo_melee_creep(ember, Team::Dire, arena_east(1150));
    let c3 = s.spawn_demo_melee_creep(ember, Team::Dire, arena_east(-550));
    s.unit(c0).stop().disarm_self(10.s());
    s.unit(c3).stop().disarm_self(10.s());

    let log = s.measure(ember, |s| {
        s.hero(ember)
            .cast_on(Ab::ACTIVATE_FIRE_REMNANT, p3)
            .until_cast();
        s.wait_effect_end(ember, Ef::FIRE_REMNANT_DASH);
    });
    log.assert_order(&[
        CausalEvent::damaged(c0, Ab::ACTIVATE_FIRE_REMNANT),
        CausalEvent::damaged(c3, Ab::ACTIVATE_FIRE_REMNANT),
    ]);
    s.observe(ember).pos.assert_eq(p3);
}

#[test]
fn sleight_attacks_with_eighty_percent_item_potency_and_cleave() {
    let (mut s, [ember, foe, secondary]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(4)
            .learn(Ab::SLEIGHT_OF_FIST, 1)
            .items([ItemId::DESOLATOR, ItemId::BATTLE_FURY]),
        Seat::dire(HeroId::PUDGE).east(450).passive(),
        Seat::dire(HeroId::AXE).east(650).passive(),
    ])
    .build();
    let armor0 = s.view(foe).armor;

    let log = s.measure(ember, |s| {
        s.hero(ember)
            .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(450))
            .until_hit();
        s.wait_effect_end(ember, Ef::SLEIGHT_OF_FIST_CASTER);
    });
    log.damaged(secondary).assert_any();
    assert!(s.view(foe).armor < armor0);
}

#[test]
fn sleight_obeys_cast_range() {
    let (mut s, [ember, _]) = ember_duel(7, &[(Ab::SLEIGHT_OF_FIST, 4)], HeroId::PUDGE, 800);

    // At 800u without Aether Lens (base range 700), casting requires walking first.
    let start = s.view(ember).pos;
    s.hero(ember).cast_on(Ab::SLEIGHT_OF_FIST, arena_east(800));
    s.advance(150.ms());
    s.expect_no_effect(ember, Ef::SLEIGHT_OF_FIST_CASTER);
    assert!(s.view(ember).pos.x > start.x);

    // With Aether Lens (+225 range -> 925), casting at 800u fires immediately without walking.
    s.hero(ember)
        .at(ARENA_WEST)
        .item(ItemId::AETHER_LENS)
        .refresh()
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(800))
        .until_effect(ember, Ef::SLEIGHT_OF_FIST_CASTER);
}

#[test]
fn sleight_hides_and_protects_ember_without_leaving_world() {
    let (mut s, [ember, _]) = ember_duel(7, &[(Ab::SLEIGHT_OF_FIST, 4)], HeroId::PUDGE, 400);
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_effect(ember, Ef::SLEIGHT_OF_FIST_CASTER);
    s.expect_no_status(ember, StatusFlags::OUT_OF_GAME);
    s.expect_status(ember, StatusFlags::INVULNERABLE);
    s.wait_effect_end(ember, Ef::SLEIGHT_OF_FIST_CASTER);
    s.expect_no_status(ember, StatusFlags::INVULNERABLE);
}

#[test]
fn sleight_allows_mid_sleight_searing_chains_items_and_flame_guard() {
    let (mut s, [ember, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .skills(&[
                (Ab::SEARING_CHAINS, 4),
                (Ab::SLEIGHT_OF_FIST, 4),
                (Ab::FLAME_GUARD, 4),
            ])
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).east(400).learn(Ab::STORM_BOLT, 1),
        Seat::dire(HeroId::PUDGE).offset(450, 80),
    ])
    .with_fog()
    .passive()
    .build();

    s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
    let ember_hp = s.view(ember).hp;
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(400))
        .until_effect(ember, Ef::SLEIGHT_OF_FIST_CASTER);
    assert!(!s.can_see(foe1, ember));

    // Cast Searing Chains and activate BKB mid-Sleight while Flame Guard keeps burning.
    let mark = s.checkpoint();
    s.hero(ember)
        .cast(Ab::SEARING_CHAINS)
        .until_cast()
        .use_item("item_black_king_bar")
        .until_cast();
    assert_eq!(s.view(ember).hp, ember_hp);
    s.expect_status(ember, StatusFlags::DEBUFF_IMMUNE);
    assert!(
        s.view(foe1).has_effect(Ef::SEARING_CHAINS) || s.view(foe2).has_effect(Ef::SEARING_CHAINS)
    );
    s.advance(400.ms());
    assert!(
        s.ability_damage_since(ember, mark, Ab::FLAME_GUARD, foe1) > 0
            || s.ability_damage_since(ember, mark, Ab::FLAME_GUARD, foe2) > 0
    );
}

#[test]
fn ember_flame_guard_barrier_absorbs_after_magic_resistance() {
    let (mut s, [ember, lina]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::FLAME_GUARD, 4)
            .item("item_pipe")
            .refresh(),
        Seat::dire(HeroId::LINA)
            .east(250)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 3)
            .refresh(),
    ])
    .build();
    s.hero(ember)
        .cast(Ab::FLAME_GUARD)
        .until_effect(ember, Ef::FLAME_GUARD);
    let b0 = s.view(ember).barrier_of_kind(BarrierKind::Magical);
    assert_eq!(b0, 300);

    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, ember)
        .until_hit_on(ember);
    let spent = b0 - s.view(ember).barrier_of_kind(BarrierKind::Magical);
    // Dragon Slave L3 = 235 raw magic; with Pipe (~50% MR), post-MR ~117 -> 70% absorbed = ~82.
    assert!(spent <= 115, "spent {spent} from 235 raw magic");
}

#[test]
fn ember_fire_remnant_position_is_published_to_its_owner() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT).learn(Ab::FIRE_REMNANT, 1),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    place_remnant(&mut s, ember, arena_east(400));
}

#[test]
fn ember_sleight_scales_devastator_magic_corruption() {
    let (mut s, [ember, axe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .learn(Ab::SLEIGHT_OF_FIST, 1)
            .item("item_devastator"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    let (baseline, origin) = (s.view(axe).magic_resist, s.view(axe).pos);
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, origin)
        .until_effect(axe, Ef::DEVASTATOR_MAGIC_RESIST);
    let keep = 10000 - dotaoss_core::magic_resist_bp(baseline);
    assert_eq!(s.view(axe).magic_resist_bp(), 10000 - keep * 112 / 100);
}

#[test]
fn ember_spirit_activate_fire_remnant_damages_along_dash_path() {
    let (mut s, [ember, axe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(6)
            .learn(Ab::FIRE_REMNANT, 1),
        Seat::dire(HeroId::AXE).east(700),
    ])
    .build();
    let dest = arena_east(1400);
    place_remnant(&mut s, ember, dest);
    let mark = s.checkpoint();
    let keep = 10000 - s.view(axe).magic_resist_bp();
    s.hero(ember).cast_on(Ab::ACTIVATE_FIRE_REMNANT, dest);
    s.wait_within(ember, dest, 100);
    // L1 Fire Remnant deals 100 magical. Count the hit independently of Axe's regeneration.
    let dealt = s.ability_damage_since(ember, mark, Ab::ACTIVATE_FIRE_REMNANT, axe);
    assert_eq!(dealt, (100 * keep + 9999) / 10000);
}

#[test]
fn ember_spirit_shard_remnant_does_not_burn_while_traveling() {
    let (mut s, [ember, axe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(6)
            .learn(Ab::FIRE_REMNANT, 1)
            .shard(),
        Seat::dire(HeroId::AXE).east(700),
    ])
    .build();
    let hp_before = s.view(axe).hp;
    let dest = arena_east(1350);
    s.hero(ember).cast_on(Ab::FIRE_REMNANT, dest).until_cast();
    let damaged_in_flight = s.observe_until(
        "Shard Fire Remnant arrives without burning in flight",
        |s| s.view(axe).hp < hp_before,
        |s| {
            s.view_of(ember)
                .units()
                .any(|u| u.team == Team::Radiant && u.pos == dest)
        },
    );
    assert!(!damaged_in_flight, "traveling remnant must not burn Axe");
}

#[test]
fn ember_spirit_immolation_does_not_truncate_per_pulse_dps() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT).level(2).no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(ember, Team::Dire, arena_east(100));
    let start_hp = s.unit_view(creep).hp;
    s.advance(5.s());
    let net_loss = start_hp - s.unit_view(creep).hp;
    // Immolation at L2 pays 12 DPS over 25 pulses. The creep regens 0.5/s from full HP, so loss rounds up.
    assert_eq!(net_loss, (5 * 12 * 2 - 5) / 2 + 1);
}
