//! Two-hero signature mechanic collisions (Soulbind channels/drains, Rubick stolen Scepter spells).

use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::EffectId as Ef;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_scenarios::helpers::hero_key as hero;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east;

/// Grimstroke Soulbind + Shadow Shaman Shackles must shackle both bound targets.
///
/// - Dota `7.42a`: Casting Shackles on a Soulbound enemy shackles and stuns both bound enemies.
/// - `DotaOSS`: `shackles_begins` unconditionally calls `self.shackles_ends`, so the Soulbind
///   duplicate tears down the primary shackle and breaks both (`stunned=false` on both targets).
/// - Root cause: `crates/dotaoss_server/src/game/systems/shadow_shaman.rs:192`.
/// - Bug class: Soulbind duplicate overwrites single-slot channel state.
#[test]
fn dotaoss_bug_grimstroke_soulbind_shadow_shaman_shackles_cancels_both() {
    let (mut s, [grim, ss, axe, sven]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_grimstroke"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("grimstroke_soul_chain"), 3)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_shadow_shaman"))
            .east(100)
            .level(18)
            .learn(ab("shadow_shaman_shackles"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_sven"))
            .east(400)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(grim).cast_on(ab("grimstroke_soul_chain"), axe);
    s.advance(0.5.s());
    s.hero(ss).cast_on(ab("shadow_shaman_shackles"), axe);
    s.advance(1.2.s());

    s.observe(axe).stunned.assert_true();
    s.observe(sven).stunned.assert_true();
}

/// Grimstroke Soulbind + Lion Mana Drain must keep draining and slowing the primary target.
///
/// - Dota `7.42a`: Casting Mana Drain on a Soulbound enemy drains and slows both bound enemies
///   (primary Axe loses mana to ~523/615 and is slowed to ~220.5 MS).
/// - `DotaOSS`: `cast_mana_drain` calls `mana_drain_ends` and overwrites `self.mana_drain` on the
///   Soulbind duplicate, dropping the primary target (Axe stays at 615/615 MP and 315.0 MS).
/// - Root cause: `crates/dotaoss_server/src/game/systems/lion.rs:229, 287`.
/// - Bug class: Soulbind duplicate tears down primary channel target.
#[test]
fn dotaoss_bug_grimstroke_soulbind_lion_mana_drain_drops_primary_target() {
    let (mut s, [grim, lion, axe, _sven]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_grimstroke"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("grimstroke_soul_chain"), 3)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_lion"))
            .east(100)
            .level(18)
            .learn(ab("lion_mana_drain"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_sven"))
            .east(500)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(grim).cast_on(ab("grimstroke_soul_chain"), axe);
    s.advance(0.5.s());
    s.hero(lion).cast_on(ab("lion_mana_drain"), axe);
    s.advance(1.2.s());

    let obs = s.observe(axe);
    obs.mana.assert_le(560);
    obs.move_speed.assert_eq(Fixed::from_ratio(2205, 10));
}

/// Grimstroke Soulbind + Pudge Dismember must also pull the Soulbound secondary target.
///
/// - Dota `7.42a`: Dismembering a Soulbound target pulls both bound enemies toward Pudge
///   (secondary Sven is pulled west from ~8537 to ~8470).
/// - `DotaOSS`: `dismember_keeps_holding` only calls `dismember_pulls` on the channel's single
///   primary target, leaving the secondary victim stationary at ~8537.
/// - Root cause: `crates/dotaoss_server/src/game/systems/pudge.rs:351`.
/// - Bug class: Soulbind channel tick ignores secondary bound target.
#[test]
fn dotaoss_bug_grimstroke_soulbind_pudge_dismember_does_not_pull_secondary() {
    let (mut s, [grim, pudge, axe, sven]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_grimstroke"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("grimstroke_soul_chain"), 3)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_pudge"))
            .east(180)
            .level(18)
            .learn(ab("pudge_dismember"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_sven"))
            .east(550)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(grim).cast_on(ab("grimstroke_soul_chain"), axe);
    s.advance(0.5.s());
    s.hero(pudge)
        .cast_on(ab("pudge_dismember"), axe)
        .until_cast();
    s.advance(1.s());
    // Pull 75 units/s. Thirty steps after release plus the release step
    // if the pull ran on it: x in [550 − 31 × 2.5, 550 − 30 × 2.5].
    s.observe(sven).pos.assert_within(
        arena_east(475)
            - dotaoss_proto::Vec2 {
                x: Fixed::from_ratio(5, 4),
                y: Fixed::ZERO,
            },
        dotaoss_testkit::Interval::data(
            "30..=31 ticks of 75 u/s Dismember pull",
            Fixed::ZERO..=Fixed::from_ratio(5, 4),
        ),
    );
}

/// Dota 7.42a disarms Bane while he channels Fiend's Grip on two Soulbound heroes.
/// `crates/dotaoss_server/src/game/systems/bane.rs:490` stores separate victim grips without
/// applying the caster disarm. Bug class: state for a duplicated channel.
#[test]
fn dotaoss_bug_soulbind_fiends_grip_disarms_caster() {
    let (mut s, [grim, bane, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .passive(),
        Seat::rad(HeroId::BANE)
            .offset(0, 140)
            .level(18)
            .learn(Ab::FIENDS_GRIP, 3)
            .passive(),
        Seat::dire(HeroId::AXE).east(260).level(18).passive(),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 160)
            .level(18)
            .passive(),
    ])
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, axe)
        .until_effect(axe, Ef::SOULBIND);
    s.advance(300.ms());
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, axe).until_cast();
    s.advance(400.ms());
    s.observe(axe).stunned.assert_true();
    s.observe(pudge).stunned.assert_true();
    s.observe(bane).disarmed.assert_true();
}

#[test]
fn skills_edges_stolen_laser_uses_rubicks_scepter() {
    for upgraded in [false, true] {
        let rubick = Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive();
        let (mut s, [rubick, tinker, sven]) = TestServer::arena([
            if upgraded { rubick.scepter() } else { rubick },
            Seat::dire(HeroId::TINKER)
                .level(6)
                .learn(Ab::LASER, 1)
                .east(300)
                .passive(),
            Seat::dire(HeroId::SVEN).east(200).passive(),
        ])
        .build();
        s.hero(tinker).cast_on(Ab::LASER, rubick).until_cast();
        s.hero(rubick).cast_on(Ab::SPELL_STEAL, tinker).until_cast();
        s.advance(1.s());
        s.observe(rubick).ability(Ab::LASER).level.assert_eq(1);
        s.hero(rubick).cast_on(Ab::LASER, sven).until_cast();
        // Scepter Laser reduces maximum health by 9%, truncated to integer HP.
        s.observe(sven)
            .max_hp
            .assert_eq(if upgraded { 618 } else { 680 });
    }
}
