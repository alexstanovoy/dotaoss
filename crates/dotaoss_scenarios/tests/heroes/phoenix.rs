//! Phoenix (`npc_dota_hero_phoenix`) black-box causal E2E tests.

use std::cell::Cell;

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, StatusFlags, UnitKind,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east};

use dotaoss_scenarios::helpers::{arena, fx, passive_arena};

fn phx() -> Seat {
    Seat::rad(HeroId::PHOENIX)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

fn wait_ab(s: &mut TestServer, hero: SeatHandle, ab: Ab) {
    s.wait_until(1.s(), "sub-ability available", |s| {
        s.view(hero).try_ability(ab).is_some()
    });
}

#[test]
fn phoenix_spawn_stats_slots_and_dying_light_innate() {
    let (mut s, [phoenix, foe]) = passive_arena([phx(), pudge(300)]);
    let st = s.view(phoenix);
    assert_eq!(
        (
            st.attributes.strength,
            st.attributes.agility,
            st.attributes.intelligence,
            st.move_speed,
        ),
        (fx(23), fx(12), fx(16), fx(280))
    );
    assert_eq!(
        st.ability_bar(),
        vec![
            Ab::ICARUS_DIVE,
            Ab::FIRE_SPIRITS,
            Ab::SUN_RAY,
            Ab::SUN_RAY_TOGGLE_MOVE,
            Ab::SUPERNOVA,
        ]
    );

    // Dying Light burns nearby enemy based on Phoenix's missing HP, and stops under Break.
    s.hero(phoenix).set_pools(45, 100);
    s.wait_for_damage_on(phoenix, foe, 2.s());
    s.apply_pure_break(phoenix);
    s.wait_effect_end(foe, Ef::DYING_LIGHT_DEBUFF);
}

#[test]
fn phoenix_icarus_dive_arc_stop_preserves_cooldown_burns_and_bkb_blocks_slow() {
    let (mut s, [phoenix, foe]) = arena([
        phx().level(7).learn(Ab::ICARUS_DIVE, 4),
        pudge(400).item("item_black_king_bar").no_auto_attack(),
    ]);
    let (start, hp0, foe_hp0) = (s.view(phoenix).pos, s.view(phoenix).hp, s.view(foe).hp);
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(400))
        .until_cast();
    s.advance(500.ms());
    assert!(s.view(phoenix).hp < hp0);
    wait_ab(&mut s, phoenix, Ab::ICARUS_DIVE_STOP);
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP).until_cast();
    assert_ne!(s.view(phoenix).pos, start);
    s.expect_cooldown(phoenix, Ab::ICARUS_DIVE);
    s.wait_until(2.s(), "Icarus Dive burn damages foe", |s| {
        s.view(foe).hp < foe_hp0
    });

    // BKB blocks Icarus Dive movement slow.
    s.hero(phoenix).at(ARENA_WEST).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let bkb_ms = s.view(foe).move_speed;
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(400))
        .until_cast();
    s.advance(1.s());
    assert_eq!(s.view(foe).move_speed, bkb_ms);
}

#[test]
fn phoenix_fire_spirits_five_charges_launch_attack_slow_and_cooldown() {
    let (mut s, [phoenix, foe]) = arena([
        phx().level(7).learn(Ab::FIRE_SPIRITS, 4),
        pudge(600).no_auto_attack(),
    ]);
    let hp0 = s.view(phoenix).hp;
    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();
    assert!(s.view(phoenix).hp < hp0);
    wait_ab(&mut s, phoenix, Ab::LAUNCH_FIRE_SPIRIT);

    let foe_hp0 = s.view(foe).hp;
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(600))
        .until_effect(foe, Ef::FIRE_SPIRIT_BURN);
    assert_eq!(s.view(foe).attack_speed, 20);
    s.wait_until(2.s(), "Fire Spirit DoT damages enemy", |s| {
        s.view(foe).hp < foe_hp0
    });

    for _ in 0..4 {
        s.hero(phoenix)
            .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(600))
            .until_cast();
    }
    wait_ab(&mut s, phoenix, Ab::FIRE_SPIRITS);
    s.expect_cooldown(phoenix, Ab::FIRE_SPIRITS);
}

#[test]
fn phoenix_sun_ray_ramping_damage_heal_toggle_move_and_stop() {
    let (mut s, [phoenix, ally, foe]) = arena([
        phx().level(7).learn(Ab::SUN_RAY, 4),
        Seat::rad(HeroId::AXE)
            .east(300)
            .pools(40, 100)
            .no_auto_attack(),
        pudge(500).no_auto_attack(),
    ]);
    let (start_pos, ally_hp0, foe_hp0, self_hp0) = (
        s.view(phoenix).pos,
        s.view(ally).hp,
        s.view(foe).hp,
        s.view(phoenix).hp,
    );
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(500))
        .until_cast();
    wait_ab(&mut s, phoenix, Ab::SUN_RAY_STOP);
    s.hero(phoenix).cast(Ab::SUN_RAY_TOGGLE_MOVE).until_cast();
    s.advance(1.s());
    assert!(
        s.view(phoenix).pos != start_pos
            && s.view(phoenix).hp < self_hp0
            && s.view(ally).hp > ally_hp0
            && s.view(foe).hp < foe_hp0
    );

    s.hero(phoenix).cast(Ab::SUN_RAY_STOP).until_cast();
    wait_ab(&mut s, phoenix, Ab::SUN_RAY);
    s.expect_cooldown(phoenix, Ab::SUN_RAY);
}

#[test]
fn phoenix_supernova_rebirth_bkb_piercing_stun_and_dying_light() {
    let (mut s, [phoenix, foe]) = arena([
        phx().level(18).max_abilities(),
        pudge(200)
            .level(18)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ]);
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(400))
        .until_cast();
    wait_ab(&mut s, phoenix, Ab::ICARUS_DIVE_STOP);
    s.hero(phoenix)
        .cast(Ab::ICARUS_DIVE_STOP)
        .until_cast()
        .at(ARENA_WEST)
        .set_pools(20, 100);
    s.hero(foe).use_item("item_black_king_bar").until_cast();

    let m = s.checkpoint();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    s.expect_status(phoenix, StatusFlags::OUT_OF_GAME);

    // Dying Light ticks while Phoenix is inside Supernova using missing HP at entry.
    s.wait_until(1.5.s(), "Dying Light damages foe during Supernova", |s| {
        s.events_for(phoenix)
            .since(m)
            .damaged(foe)
            .by(Ab::DYING_LIGHT)
            .any()
    });

    // Rebirth restores 100% HP, refreshes basic cooldowns, and stuns through BKB.
    s.wait_status_end(phoenix, StatusFlags::OUT_OF_GAME);
    assert!(s.is_alive(phoenix) && s.view(phoenix).hp == s.view(phoenix).max_hp);
    assert!(s.view(phoenix).ability_ready(Ab::ICARUS_DIVE));
    s.expect_status(foe, StatusFlags::STUNNED);
}

#[test]
fn phoenix_supernova_sun_destruction_credits_killer() {
    let (mut s, [phoenix, foe]) = arena([
        phx().level(6).learn(Ab::SUPERNOVA, 1),
        Seat::dire(HeroId::TROLL_WARLORD)
            .east(200)
            .level(18)
            .items(["item_moon_shard"; 2]),
    ]);
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    let sun = s.require_unit(foe, |u| {
        u.kind == UnitKind::WardCombat && u.team == phoenix.team()
    });
    s.measure(foe, |s| {
        s.hero(foe).attack(sun).until_death_of(phoenix);
    })
    .deaths()
    .of_seat(phoenix)
    .by_killer_seat(foe)
    .assert_any();
}

#[test]
fn phoenix_scepter_shard_talents_passenger_refresh_and_reset() {
    let (mut s, [phoenix, ally, _]) = arena([
        phx().level(25).max_abilities().scepter().shard(),
        Seat::rad(HeroId::VOID_SPIRIT)
            .east(240)
            .level(6)
            .max_abilities()
            .scepter(),
        pudge(1500),
    ]);
    let reg0 = s.view(phoenix).hp_regen;
    s.hero(phoenix)
        .talent("special_bonus_hp_regen_25")
        .talent("special_bonus_unique_phoenix_1");
    assert_eq!(
        s.view(phoenix).hp_regen - reg0,
        Fixed::from_ratio(25, 30).mul_ratio(30, 1),
        "L15L +25 HP regen"
    );

    s.hero(ally).cast(Ab::RESONANT_PULSE).until_cast();
    s.hero(ally)
        .cast_on(Ab::ASTRAL_STEP, arena_east(240))
        .until_cast();
    assert_eq!(
        (
            s.view(ally).ability_charges(Ab::RESONANT_PULSE),
            s.view(ally).ability_charges(Ab::ASTRAL_STEP),
        ),
        (1, 1)
    );
    s.hero(ally).stun_self(4.s());
    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();

    // Scepter Supernova on ally: strong-dispels stun, banishes both, 60-pip Sun, Shard Sun Ray.
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    s.expect_status(phoenix, StatusFlags::OUT_OF_GAME);
    s.expect_status(ally, StatusFlags::OUT_OF_GAME);
    s.expect_no_status(ally, StatusFlags::STUNNED);
    let sun = s.require_unit(phoenix, |u| {
        u.kind == UnitKind::WardCombat && u.team == phoenix.team()
    });
    assert_eq!(s.unit_view(sun).max_hp, 60);

    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(1500))
        .until_cast();
    wait_ab(&mut s, phoenix, Ab::SUN_RAY_STOP);
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP).until_cast();

    // Rebirth restores passenger basic charges (Resonant Pulse -> 2) but NOT ultimate (Astral Step = 1).
    s.wait_status_end(phoenix, StatusFlags::OUT_OF_GAME);
    assert_eq!(
        (
            s.view(ally).ability_charges(Ab::RESONANT_PULSE),
            s.view(ally).ability_charges(Ab::ASTRAL_STEP),
        ),
        (2, 1)
    );

    // Invulnerable ally (Eul's Cyclone) cannot be pulled into Scepter Supernova.
    s.hero(phoenix).refresh();
    s.hero(ally)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, ally)
        .until_cast();
    s.hero(phoenix)
        .try_cast_on(Ab::SUPERNOVA, ally)
        .expect_any_rejected();
}

#[test]
fn phoenix_supernova_forces_temporary_daytime_during_night() {
    // VIS-02: Phoenix Supernova forces temporary Daytime during Night.
    let (mut s, [phx, _]) = TestServer::arena([
        phx().level(6).learn(Ab::SUPERNOVA, 1),
        Seat::dire(HeroId::SVEN),
    ])
    .night()
    .build();
    assert!(s.is_night());
    let _ = s.hero(phx).cast(Ab::SUPERNOVA);
    s.wait_until(1.s(), "Supernova forces temporary Day", |s| !s.is_night());
}

#[test]
fn phoenix_fire_spirits_and_viper_nethertoxin_publish_linear_projectiles() {
    let (mut s, [phoenix, viper]) = arena([
        phx().learn(Ab::FIRE_SPIRITS, 1),
        Seat::dire(HeroId::VIPER)
            .east(950)
            .learn(Ab::NETHERTOXIN, 1),
    ]);
    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();
    wait_ab(&mut s, phoenix, Ab::LAUNCH_FIRE_SPIRIT);
    let _ = s
        .hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(950));
    let _ = s.hero(viper).cast_on(Ab::NETHERTOXIN, ARENA_WEST);
    let (saw_spirit, saw_toxin) = (Cell::new(false), Cell::new(false));
    s.wait_until(2.s(), "both linear projectiles published", |s| {
        for p in &s.view_of(phoenix).projectiles {
            if !p.homing && p.inflictor == Some(Inflictor::Ability(Ab::LAUNCH_FIRE_SPIRIT)) {
                saw_spirit.set(true);
            }
            if !p.homing && p.inflictor == Some(Inflictor::Ability(Ab::NETHERTOXIN)) {
                saw_toxin.set(true);
            }
        }
        saw_spirit.get() && saw_toxin.get()
    });
}

#[test]
fn phoenix_scepter_supernova_ally_cast_range_is_450() {
    let cast_at = |dist: i32| -> bool {
        let (mut s, [phoenix, axe, _]) = arena([
            phx().level(7).learn(Ab::SUPERNOVA, 1).scepter(),
            Seat::rad(HeroId::AXE).east(dist),
            Seat::dire(HeroId::SVEN).east(3000),
        ]);
        let _ = s.hero(phoenix).root_self(5.s()).cast_on(Ab::SUPERNOVA, axe);
        s.advance(70.ms());
        s.view_of(phoenix)
            .units()
            .any(|u| u.has_effect(Ef::PHOENIX_SUN))
    };
    // Range 450 to Axe's edge: 450 + his hull 24 = 474 (the cast reaches the target's hull,
    // not the caster's; `dotaoss_bug_unit_target_cast_starts_from_too_far_away`).
    assert!(cast_at(470) && !cast_at(480));
}

#[test]
fn phoenix_sun_ray_sets_disarmed_phased_and_zero_ms() {
    let (mut s, [phx, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).level(18).learn(Ab::SUN_RAY, 4),
        Seat::dire(HeroId::AXE).east(500).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(phx).cast_on(Ab::SUN_RAY, arena_east(500));
    s.advance(0.5.s());

    s.observe(phx).disarmed.assert_true();
    s.observe(phx).phased.assert_true();
    s.observe(phx).move_speed.assert_eq(Fixed::ZERO);
}

#[test]
fn phoenix_supernova_status_flags_not_debuff_immune_or_ethereal() {
    let (mut s, [phx, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).level(18).learn(Ab::SUPERNOVA, 3),
        Seat::dire(HeroId::AXE).east(500).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(phx).cast(Ab::SUPERNOVA);
    s.advance(0.5.s());

    s.observe(phx).invulnerable.assert_true();
    s.observe(phx).invisible.assert_true();
    s.observe(phx).phased.assert_true();
    s.observe(phx).muted.assert_true();
    s.observe(phx).rooted.assert_true();
    s.observe(phx).disarmed.assert_true();
    s.observe(phx).debuff_immune.assert_false();
    s.observe(phx).ethereal.assert_false();
}

/// Scepter changes Supernova to a unit-target ability, including an explicit self target.
/// A no-target order must leave the spell ready rather than creating an egg.
#[test]
fn skills_dotaoss_bug_scepter_supernova_requires_a_unit_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [phoenix, _]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(phoenix).try_cast(Ab::SUPERNOVA).allow_rejected();
    s.advance(1.s());
    s.observe(phoenix)
        .ability(Ab::SUPERNOVA)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn skills_supernova_protects_phoenix_and_rebirths_after_six_seconds() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [phoenix, _]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    s.advance(166.ms());
    s.observe(phoenix).invulnerable.assert_true();
    s.observe(phoenix).muted.assert_true();
    s.advance(7.s());
    s.observe(phoenix).alive.assert_true();
    s.observe(phoenix).invulnerable.assert_false();
}

#[test]
fn skills_rules_scepter_supernova_rebirths_an_allied_hero() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [phoenix, ally]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .scepter()
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    s.advance(166.ms());
    s.observe(ally).invulnerable.assert_true();
    s.observe(ally).muted.assert_true();
    s.advance(7.s());
    s.observe(ally).alive.assert_true();
    s.observe(ally).invulnerable.assert_false();
}

#[test]
fn skills_sun_six_hero_attacks_kill_the_rank_one_egg() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [phoenix, sven]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(100)
            .items([
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
            ])
            .passive(),
    ])
    .build();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    let sun = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    s.observe(sun).alive.assert_true();
    for _ in 0..5 {
        let before = s.observe(sun).hp;
        let _ = s.hero(sven).attack(sun);
        s.wait_health_decrease(sun, before);
        s.hero(sven).stop();
    }
    s.observe(sun).alive.assert_true();
    let before = s.observe(sun).hp;
    let _ = s.hero(sven).attack(sun);
    s.wait_health_decrease(sun, before);
    s.hero(sven).stop();
    s.observe(phoenix).alive.assert_false();
}

/// A normal creep removes one quarter of a pip. From six full pips, health fraction is
/// 23/24. The 0.01 allowance is the live Sun's integer-HP rounding quantum (max HP 100).
#[test]
fn skills_probe_supernova_preserves_quarter_pip_health_in_the_client_view() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [phoenix, chen]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::CHEN)
            .learn(Ab::HOLY_PERSUASION, 1)
            .east(600)
            .passive(),
    ])
    .build();
    let creep = s.spawn_demo_neutral_at(chen, dotaoss_core::NeutralKind::Kobold, arena_east(500));
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, creep)
        .until_cast();
    s.unit(creep).hold();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    let sun = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    let before = s.observe(sun).hp;
    let _ = s.unit(creep).attack(sun);
    s.wait_health_decrease(sun, before);
    s.unit(creep).stop();
    s.observe(sun).alive.assert_true();
    s.observe(sun)
        .health_fraction
        .assert_eq(dotaoss_proto::Fixed::from_ratio(23, 24));
}

/// Phoenix's Supernova restores full mana immediately upon entering the Egg.
///
/// - Dota `7.42a`: Casting Supernova immediately restores Phoenix's mana to full (~627/627) while
///   inside the Egg.
/// - `DotaOSS`: Supernova leaves Phoenix's mana spent (~378/627) until rebirth completes.
/// - Root cause: `crates/dotaoss_server/src/game/systems/phoenix.rs:673`.
/// - Bug class: Ability cast state / mana restoration timing.
#[test]
fn dotaoss_bug_phoenix_supernova_does_not_restore_mana_on_cast() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [phx, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_phoenix"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("phoenix_supernova"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(600)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(phx).set_vitals(Some(300), None);
    s.advance(0.2.s());
    s.hero(phx).cast(ab("phoenix_supernova"));
    s.advance(0.8.s());

    s.observe(phx).mana.assert_ge(600);
}
