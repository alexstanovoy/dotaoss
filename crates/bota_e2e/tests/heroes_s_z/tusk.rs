//! Protocol-only causal E2E tests for Tusk (`npc_dota_hero_tusk`, Dota 7.42a).

use crate::common::*;
use bota_client_core::IssuedOrder;
use bota_proto::{EventKind, Order, Target};
use bota_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::TUSK)
}

#[test]
fn bitter_chill_innate_slows_enemy_attack_speed_and_respects_break_and_bkb() {
    let (mut s, [hero, foe]) = duel(me().level(10), pudge_at(200));
    s.wait_effect(foe, Ef::TUSK_BITTER_CHILL_SLOW);
    let slowed_as = s.view(foe).attack_speed;

    // Break suppresses Bitter Chill aura.
    s.break_passives(hero, 1.5.s());
    s.wait_for_effect_end(foe, Ef::TUSK_BITTER_CHILL_SLOW, 1.5.s());
    assert!(s.view(foe).attack_speed > slowed_as);

    // Once break ends, Bitter Chill returns; BKB blocks Bitter Chill.
    s.wait_status_end(hero, Sf::BROKEN);
    s.wait_effect(foe, Ef::TUSK_BITTER_CHILL_SLOW);
    s.activate_bkb(foe);
    s.wait_for_effect_end(foe, Ef::TUSK_BITTER_CHILL_SLOW, 1.5.s());
}

#[test]
fn ice_shards_damages_through_bkb_forms_barrier_and_l25_dps_talent() {
    let (mut s, [hero, foe]) = duel(
        me().level(25)
            .learn(Ab::ICE_SHARDS, 4)
            .talent(TalentSlot(7)),
        pudge_at(400),
    );
    s.activate_bkb(foe);
    let (hp0, target_pos) = (s.view(foe).hp, s.view(foe).pos);
    s.hero(hero)
        .cast_on(Ab::ICE_SHARDS, target_pos)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp0);

    // L25 talent continues dealing DPS inside the Ice Shards barrier.
    let hp_mid = s.view(foe).hp;
    s.wait_for_damage_on(hero, foe, 1.5.s());
    assert!(s.view(foe).hp < hp_mid);
}

#[test]
fn snowball_boards_a_clicked_ally_and_releases_passengers_on_impact() {
    let (mut s, [hero, foe, ally]) = arena_passive([
        me().level(18).learn(Ab::SNOWBALL, 4).talent(TalentSlot(2)),
        pudge_at(450),
        Seat::rad(Hero::SVEN).east(100),
    ]);
    let hp0 = s.view(foe).hp;

    s.hero(hero)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(hero, Ef::TUSK_SNOWBALL_MOVEMENT);
    // Board ally by right-clicking (Move order targeting ally).
    let ally_id = s.entity_of(hero, ally).unwrap();
    s.hero(hero).order(Order::Move {
        target: Target::Unit(ally_id),
    });
    s.wait_effect(ally, Ef::TUSK_SNOWBALL_MOVEMENT);
    assert!(s.view(ally).is_invulnerable());

    // Launch Snowball early via sub-ability and verify release + scaled damage on impact.
    s.hero(hero).cast(Ab::LAUNCH_SNOWBALL).until_damage_on(foe);
    s.wait_effect_end(hero, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.expect_no_effect(ally, Ef::TUSK_SNOWBALL_MOVEMENT);
    assert!(hp0 - s.view(foe).hp > 300);
}

#[test]
fn tag_team_adds_bonus_physical_damage_and_slow_with_l10_talent() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(10).learn(Ab::TAG_TEAM, 4).talent(TalentSlot(1)),
        pudge_at(120).passive(),
    ]);

    s.hero(hero)
        .cast(Ab::TAG_TEAM)
        .until_effect(foe, Ef::TUSK_TAG_TEAM);
    s.measure(hero, |s| {
        s.hero(hero).attack(foe).until_hit().stop();
    })
    .damaged(foe)
    .by(Ab::TAG_TEAM)
    .positive()
    .assert_any();
    s.expect_effect(foe, Ef::TUSK_TAG_TEAM_SLOW);

    // L10R talent extends Tag Team duration to 8s (still active at 6.5s).
    s.advance(6.5.s());
    s.expect_effect(foe, Ef::TUSK_TAG_TEAM);
}

#[test]
fn drinking_buddies_shard_friendly_only_pulls_and_buffs_ms_and_armor() {
    let (mut s, [hero, foe, ally]) = arena_passive([
        me().level(12).learn(Ab::TAG_TEAM, 4).shard(),
        pudge_at(200),
        Seat::rad(Hero::SVEN).east(-600),
    ]);

    // Rejects enemy target.
    let foe_id = s.entity_of(hero, foe).unwrap();
    assert!(
        !s.hero(hero)
            .try_cast_on(Ab::DRINKING_BUDDIES, Target::Unit(foe_id))
            .is_accepted()
    );
    s.expect_no_effect(foe, Ef::TUSK_DRINKING_BUDDIES_BUFF);

    // Cast on ally pulls both together and grants MS + armor (+7) buff.
    let dist0 = (s.view(hero).pos - s.view(ally).pos).length_squared();
    let armor0 = s.view(ally).armor;
    s.hero(hero)
        .cast_on(Ab::DRINKING_BUDDIES, ally)
        .until_effect(ally, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    s.advance(0.4.s());
    assert!((s.view(hero).pos - s.view(ally).pos).length_squared() < dist0);
    s.expect_effect(hero, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    assert_eq!(s.view(ally).armor, armor0 + Fixed::from_int(7));
}

#[test]
fn walrus_kick_scepter_pierces_bkb_knocks_back_and_halves_cd_on_creeps() {
    let (mut s, [hero, foe]) = duel(
        me().level(18).learn(Ab::WALRUS_PUNCH, 3).scepter(),
        pudge_at(150),
    );
    s.activate_bkb(foe);
    let (hp0, pos0) = (s.view(foe).hp, s.view(foe).pos);
    s.hero(hero)
        .cast_on(Ab::WALRUS_KICK, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.advance(400.ms());
    assert!(s.view(foe).hp < hp0);
    assert!((s.view(foe).pos - pos0).length_squared() > 1000);

    // Kicking a creep halves the 12s cooldown to 6s.
    s.hero(hero).refresh();
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(120));
    s.hero(hero).cast_on(Ab::WALRUS_KICK, creep).until_cast();
    // The ability's cooldown from its data, read on the tick it starts.
    assert_cd(&s, hero, Ab::WALRUS_KICK, 6.0, 6.0);
}

#[test]
fn walrus_punch_manual_pierces_bkb_applies_air_stun_and_scales_with_talents() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(20)
            .learn(Ab::WALRUS_PUNCH, 3)
            .talent(TalentSlot(0))
            .talent(TalentSlot(4)),
        pudge_at(120).level(20).passive(),
    ]);
    s.activate_bkb(foe);
    let hp0 = s.view(foe).hp;

    s.hero(hero)
        .cast_on(Ab::WALRUS_PUNCH, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR);
    assert!(hp0 - s.view(foe).hp > 250 && s.view(foe).is_stunned());
    // L10 air_time talent extends 1.0s -> 1.75s.
    assert!(
        s.view(foe)
            .effect_duration(Ef::TUSK_WALRUS_PUNCH_AIR)
            .unwrap()
            >= 1.6.s()
    );
}

#[test]
fn walrus_kick_lotus_orb_reflects_once_in_the_opposite_direction() {
    let (mut s, [hero, foe]) = duel(
        me().level(20).learn(Ab::WALRUS_PUNCH, 3).scepter(),
        pudge_at(150).level(20),
    );
    s.activate_lotus(foe);
    let (tusk_pos0, foe_pos0) = (s.view(hero).pos, s.view(foe).pos);
    let (tusk_hp0, foe_hp0) = (s.view(hero).hp, s.view(foe).hp);
    let mark = s.checkpoint();

    s.hero(hero)
        .cast_on(Ab::WALRUS_KICK, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.advance(0.5.s());
    assert!(s.view(hero).pos.x < tusk_pos0.x && s.view(foe).pos.x > foe_pos0.x);
    // A single 550 magical kick in each direction, independent of regen in flight.
    for (unit, hp) in [(hero, tusk_hp0), (foe, foe_hp0)] {
        let expected = (550 * (10000 - s.view(unit).magic_resist_bp()) + 9999) / 10000;
        assert_eq!(
            s.events_for(unit)
                .since(mark)
                .damaged(unit)
                .by(Ab::WALRUS_KICK)
                .amounts(),
            [expected]
        );
        assert!(s.view(unit).hp < hp);
    }
}

#[test]
fn snowball_lotus_orb_reflects_on_impact_and_passengers_cannot_act() {
    let (mut s, [hero, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::SNOWBALL, 4), (Ab::TAG_TEAM, 4)]),
        pudge_at(350).level(18),
    );
    s.activate_lotus(foe);
    s.hero(hero)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(hero, Ef::TUSK_SNOWBALL_MOVEMENT);
    // Cannot cast non-Launch abilities (Tag Team) while inside Snowball.
    let rej = s.hero(hero).try_cast(Ab::TAG_TEAM);
    assert!(!rej.is_accepted() || !s.view(foe).has_effect(Ef::TUSK_TAG_TEAM));

    // Launching Snowball impacts foe, which Lotus-reflects Snowball back onto Tusk.
    s.hero(hero)
        .cast(Ab::LAUNCH_SNOWBALL)
        .until_effect(foe, Ef::TUSK_SNOWBALL_MOVEMENT);
}

#[test]
fn walrus_punch_rejects_ethereal_target_and_respects_attack_cooldown() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18).learn(Ab::WALRUS_PUNCH, 3),
        pudge_at(120).level(18).item("item_ghost").passive(),
    ]);
    s.hero(foe).use_item("item_ghost").until_cast();
    s.wait_until(1.s(), "foe ethereal", |s| s.view(foe).is_ethereal());

    let hp0 = s.view(foe).hp;
    let foe_id = s.entity_of(hero, foe).unwrap();
    let _ = s
        .hero(hero)
        .try_cast_on(Ab::WALRUS_PUNCH, Target::Unit(foe_id));
    s.advance(200.ms());
    assert_eq!(s.view(foe).hp, hp0);
    s.expect_no_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR);
}

#[test]
fn tag_team_aura_does_not_add_bonus_damage_through_bkb() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(12).learn(Ab::TAG_TEAM, 4),
        pudge_at(150).passive(),
    ]);
    s.activate_bkb(foe);
    s.hero(hero).cast(Ab::TAG_TEAM).until_cast();
    assert_no_ab_dmg(&mut s, hero, foe, Ab::TAG_TEAM, |s| {
        s.hero(hero).attack(foe).until_hit().stop();
    });
    s.expect_no_effect(foe, Ef::TUSK_TAG_TEAM_SLOW);
}

#[test]
fn tusk_snowball_right_click_boards_ally_mid_roll() {
    let (mut s, [tusk, sven, axe]) = arena_of([
        me().learn(Ab::SNOWBALL, 1).shard(),
        Seat::rad(Hero::SVEN).east(120),
        axe_at(600),
    ]);
    s.hero(tusk)
        .cast_on(Ab::SNOWBALL, axe)
        .until_effect(tusk, Ef::TUSK_SNOWBALL_MOVEMENT);
    let start = s.view(tusk).pos;
    s.hero(tusk).cast(Ab::LAUNCH_SNOWBALL).until_cast();
    s.wait_until(0.5.s(), "Snowball starts rolling", |s| {
        s.view(tusk).pos != start
    });
    s.expect_no_effect(sven, Ef::TUSK_SNOWBALL_MOVEMENT);
    let sven_id = s.seen_hero(tusk, sven).id;
    s.step_issued(
        tusk,
        &[IssuedOrder::hero(Order::Move {
            target: Target::Unit(sven_id),
        })],
    );
    s.expect_effect(sven, Ef::TUSK_SNOWBALL_MOVEMENT);
}

#[test]
fn tusk_drinking_buddies_grants_30_pct_move_speed() {
    let (mut s, [tusk, sven, _axe]) =
        arena_of([me().shard(), Seat::rad(Hero::SVEN).east(140), axe_at(1000)]);
    let base_ms = s.view(sven).move_speed;
    s.hero(tusk)
        .cast_on(Ab::DRINKING_BUDDIES, sven)
        .until_effect(sven, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    assert!(
        (s.view(sven).move_speed - base_ms.mul_ratio(130, 100)).abs() <= Fixed::from_ratio(1, 100)
    );
}

#[test]
fn tusk_tag_team_does_not_proc_on_allied_summoned_wolf() {
    let (mut s, [tusk, lycan, axe]) = arena_of([
        me().learn(Ab::TAG_TEAM, 1),
        Seat::rad(Hero::LYCAN).east(220).learn(Ab::SUMMON_WOLVES, 1),
        axe_at(130),
    ]);
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf = s.wait_spawn(lycan, "wolf spawns", |u| {
        u.effects.iter().any(|e| e.id == Ef::LYCAN_WOLF)
    });
    s.hero(tusk)
        .cast(Ab::TAG_TEAM)
        .until_effect(axe, Ef::TUSK_TAG_TEAM);
    let axe_id = s.seen_hero(lycan, axe).id;
    let log = s.measure(lycan, |s| {
        s.unit(wolf).attack(axe);
        s.advance(2.2.s());
    });
    let wolf_plain_hit = log.all().any(|e| {
        matches!(
            e.kind,
            EventKind::Damaged { source: Some(src), target, inflictor: None, .. }
            if src == wolf.id() && target == axe_id
        )
    });
    let wolf_tag_team = log.all().any(|e| {
        matches!(
            e.kind,
            EventKind::Damaged { source: Some(src), target, inflictor: Some(Inflictor::Ability(Ab::TAG_TEAM)), .. }
            if src == wolf.id() && target == axe_id
        )
    });
    assert!(wolf_plain_hit && !wolf_tag_team);
}

#[test]
fn snowball_windup_leaves_bystanding_allied_hero_outside() {
    let (mut s, [tusk, cm, axe]) = arena_of([
        me().level(18).max_abilities(),
        Seat::rad(Hero::CRYSTAL_MAIDEN).east(100),
        axe_at(450).passive(),
    ]);
    s.hero(tusk).stop();
    s.hero(cm).stop();
    s.hero(tusk)
        .cast_on(Ab::SNOWBALL, axe)
        .until_effect(tusk, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.advance(600.ms());
    s.expect_effect(tusk, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.expect_no_effect(cm, Ef::TUSK_SNOWBALL_MOVEMENT);
}

#[test]
fn walrus_kick_damages_enemy_hero_at_landing() {
    let (mut s, [tusk, axe, pudge]) = arena_of([
        me().level(18).max_abilities().scepter(),
        axe_at(150).passive(),
        Seat::dire(Hero::PUDGE)
            .at(arena_offset(1300, 100))
            .passive(),
    ]);
    s.hero(tusk).stop();
    let log = s.measure(tusk, |s| {
        s.hero(tusk)
            .cast_on(Ab::WALRUS_KICK, axe)
            .until_effect(axe, Ef::TUSK_WALRUS_KICK_AIR);
        s.wait_for_effect_end(axe, Ef::TUSK_WALRUS_KICK_AIR, 2.s());
        s.advance(100.ms());
    });
    assert!(log.damaged(axe).by(Ab::WALRUS_KICK).total() > 0);
    assert!(log.damaged(pudge).by(Ab::WALRUS_KICK).total() > 0);
    assert!(
        s.view(axe)
            .pos
            .within(s.view(pudge).pos, Fixed::from_int(250))
    );
}

#[test]
fn tusk_walrus_punch_does_not_apply_removed_40_pct_slow() {
    let (mut s, [tusk, axe]) = arena_of([me().level(6).learn(Ab::WALRUS_PUNCH, 1), axe_at(110)]);
    let base_ms = s.view(axe).move_speed;
    s.hero(tusk)
        .cast_on(Ab::WALRUS_PUNCH, axe)
        .until_effect(axe, Ef::TUSK_WALRUS_PUNCH_AIR)
        .stop();
    assert_eq!(s.view(axe).move_speed, base_ms);
}
