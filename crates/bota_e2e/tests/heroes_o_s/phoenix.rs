//! Phoenix (`npc_dota_hero_phoenix`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, StatusFlags,
    UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, ms, secs};

const FOE_200: Vec2 = Vec2::from_ints(8200, 5000);
const FOE_300: Vec2 = Vec2::from_ints(8300, 5000);
const FOE_400: Vec2 = Vec2::from_ints(8400, 5000);
const FOE_600: Vec2 = Vec2::from_ints(8600, 5000);
const FOE_FAR: Vec2 = Vec2::from_ints(9500, 5000);

#[test]
fn phoenix_spawn_stats_slots_and_dying_light_innate() {
    let (mut s, [phoenix, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHOENIX).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_300),
        ])
        .build();
    s.hero(phoenix)
        .control(phoenix, ControlKind::Disarm, secs(10.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    let st = s.view(phoenix);
    assert_eq!(st.attributes.strength, Fixed::from_int(23));
    assert_eq!(st.attributes.agility, Fixed::from_int(12));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(16));
    assert_eq!(st.move_speed, Fixed::from_int(280));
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
    let hp_before = s.view(foe).hp;
    s.advance(secs(1.2));
    assert!(s.view(foe).hp < hp_before, "Dying Light burns nearby enemy");

    s.apply_pure_break(phoenix);
    s.wait_for_effect_end(foe, Ef::DYING_LIGHT_DEBUFF, secs(2.0));
}

#[test]
fn phoenix_icarus_dive_arc_stop_preserves_cooldown_burns_and_bkb_blocks_slow() {
    let (mut s, [phoenix, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHOENIX)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::ICARUS_DIVE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_400)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    let start = s.view(phoenix).pos;
    let hp_before = s.view(phoenix).hp;
    let foe_hp_before = s.view(foe).hp;
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, FOE_400)
        .until_cast();
    s.advance(ms(500));
    assert!(
        s.view(phoenix).hp < hp_before,
        "Icarus Dive costs current HP"
    );
    s.wait_until(secs(1.0), "ICARUS_DIVE_STOP available", |s| {
        s.view(phoenix).try_ability(Ab::ICARUS_DIVE_STOP).is_some()
    });
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP).until_cast();
    assert_ne!(s.view(phoenix).pos, start, "Phoenix stops mid-arc");
    assert!(!s.view(phoenix).ability_ready(Ab::ICARUS_DIVE));
    s.advance(secs(1.5));
    assert!(
        s.view(foe).hp < foe_hp_before,
        "Icarus Dive burn damages enemy"
    );

    // BKB blocks Icarus Dive movement slow.
    s.hero(phoenix).at(ARENA_WEST).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let bkb_ms = s.view(foe).move_speed;
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, FOE_400)
        .until_cast();
    s.advance(secs(1.0));
    assert_eq!(
        s.view(foe).move_speed,
        bkb_ms,
        "Icarus Dive must not slow BKB target"
    );
}

#[test]
fn phoenix_fire_spirits_five_charges_launch_attack_slow_and_cooldown() {
    let (mut s, [phoenix, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHOENIX)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::FIRE_SPIRITS, 4),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_600),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    let hp0 = s.view(phoenix).hp;
    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();
    assert!(s.view(phoenix).hp < hp0, "Fire Spirits costs current HP");
    s.wait_until(secs(0.5), "LAUNCH_FIRE_SPIRIT available", |s| {
        s.view(phoenix)
            .try_ability(Ab::LAUNCH_FIRE_SPIRIT)
            .is_some()
    });

    // Launch first spirit: applies burn + -140 AS (floored at 20) + DoT damage.
    let foe_hp0 = s.view(foe).hp;
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, FOE_600)
        .until_cast();
    s.wait_for_effect(foe, Ef::FIRE_SPIRIT_BURN, secs(2.0));
    assert_eq!(s.view(foe).attack_speed, 20);
    s.advance(secs(1.0));
    assert!(s.view(foe).hp < foe_hp0, "Fire Spirit DoT damages enemy");

    // Launch remaining 4 spirits: after 5th charge, slot swaps back to FIRE_SPIRITS on cooldown.
    for _ in 0..4 {
        s.hero(phoenix)
            .cast_on(Ab::LAUNCH_FIRE_SPIRIT, FOE_600)
            .until_cast();
    }
    s.wait_until(secs(0.5), "FIRE_SPIRITS returns after 5th charge", |s| {
        s.view(phoenix).try_ability(Ab::FIRE_SPIRITS).is_some()
    });
    assert!(!s.view(phoenix).ability_ready(Ab::FIRE_SPIRITS));
}

#[test]
fn phoenix_sun_ray_ramping_damage_heal_toggle_move_and_stop() {
    let (mut s, [phoenix, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHOENIX)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::SUN_RAY, 4),
            SeatSpec::radiant(HeroId::AXE).at(FOE_300),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(8500, 5000)),
        ])
        .build();
    s.hero(ally).control(ally, ControlKind::Disarm, secs(10.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    s.hero(ally).set_pools(40, 100);

    let start_pos = s.view(phoenix).pos;
    let ally_hp0 = s.view(ally).hp;
    let foe_hp0 = s.view(foe).hp;
    let self_hp0 = s.view(phoenix).hp;

    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, Vec2::from_ints(8500, 5000))
        .until_cast();
    s.wait_until(secs(0.5), "SUN_RAY_STOP available", |s| {
        s.view(phoenix).try_ability(Ab::SUN_RAY_STOP).is_some()
    });
    s.hero(phoenix).cast(Ab::SUN_RAY_TOGGLE_MOVE).until_cast();
    s.advance(secs(1.0));

    assert_ne!(
        s.view(phoenix).pos,
        start_pos,
        "Sun Ray toggle move moves forward"
    );
    assert!(
        s.view(phoenix).hp < self_hp0,
        "Sun Ray drains Phoenix current HP"
    );
    assert!(s.view(ally).hp > ally_hp0, "Sun Ray heals ally in beam");
    assert!(s.view(foe).hp < foe_hp0, "Sun Ray damages enemy in beam");

    s.hero(phoenix).cast(Ab::SUN_RAY_STOP).until_cast();
    s.wait_until(secs(0.5), "SUN_RAY returns after stop", |s| {
        s.view(phoenix).try_ability(Ab::SUN_RAY).is_some()
    });
    assert!(!s.view(phoenix).ability_ready(Ab::SUN_RAY));
}

#[test]
fn phoenix_supernova_rebirth_bkb_piercing_stun_dying_light_and_sun_destruction() {
    // 1. Rebirth path: restores 100% HP, refreshes basic cooldowns, pierces BKB with stun,
    //    and Dying Light uses entry missing HP during Supernova.
    let (mut s, [phoenix, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHOENIX)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_200)
                .level(18)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, FOE_400)
        .until_cast();
    s.wait_until(secs(0.5), "ICARUS_DIVE_STOP", |s| {
        s.view(phoenix).try_ability(Ab::ICARUS_DIVE_STOP).is_some()
    });
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP).until_cast();
    s.hero(phoenix).at(ARENA_WEST).set_pools(20, 100);
    s.hero(foe).use_item("item_black_king_bar").until_cast();

    let nova_mark = s.checkpoint();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    assert!(s.view(phoenix).is_out_of_game());

    // Dying Light ticks while Phoenix is inside Supernova using missing HP at entry.
    s.wait_until(secs(1.5), "Dying Light damages foe during Supernova", |s| {
        s.events_for(phoenix)
            .since(nova_mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::DYING_LIGHT))
            .any()
    });

    // Wait for 6s rebirth: 100% HP, Icarus Dive refreshed, BKB foe stunned!
    s.wait_for_status_end(phoenix, StatusFlags::OUT_OF_GAME, secs(7.0));
    assert!(s.is_alive(phoenix));
    assert_eq!(s.view(phoenix).hp, s.view(phoenix).max_hp);
    assert!(
        s.view(phoenix).ability_ready(Ab::ICARUS_DIVE),
        "Supernova rebirth refreshes basic cooldowns"
    );
    assert!(
        s.view(foe).is_stunned(),
        "Supernova explosion stun must pierce BKB"
    );

    // 2. Destruction path: enemy hero attacks destroying the Sun kill Phoenix with kill credit.
    let (mut s2, [phoenix2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHOENIX)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::SUPERNOVA, 1),
            SeatSpec::dire(HeroId::TROLL_WARLORD)
                .at(FOE_200)
                .level(18)
                .item("item_moon_shard")
                .item("item_moon_shard"),
        ])
        .build();
    s2.hero(phoenix2).cast(Ab::SUPERNOVA).until_cast();
    let sun_id = s2
        .view_of(foe2)
        .units()
        .find(|u| u.kind == UnitKind::WardCombat && u.team == phoenix2.team())
        .expect("Phoenix Supernova Sun")
        .id;
    let death_mark = s2.checkpoint();
    let _ = s2.hero(foe2).attack(sun_id);
    s2.wait_for_death(phoenix2, secs(5.5));
    s2.events_for(foe2)
        .since(death_mark)
        .deaths()
        .of_seat(phoenix2)
        .by_killer_seat(foe2)
        .assert_any();
}

#[test]
fn phoenix_scepter_shard_talents_passenger_refresh_and_reset() {
    let (mut s, [phoenix, ally, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHOENIX)
                .at(ARENA_WEST)
                .level(25)
                .max_abilities()
                .scepter()
                .shard(),
            SeatSpec::radiant(HeroId::VOID_SPIRIT)
                .at(ARENA_WEST + Vec2::from_ints(240, 0))
                .level(6)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();

    // L15L (+25 HP regen talent) raises hp_regen by 25/s.
    let reg_before = s.view(phoenix).hp_regen.to_f32();
    s.hero(phoenix)
        .talent("special_bonus_hp_regen_25")
        .talent("special_bonus_unique_phoenix_1");
    assert!(
        (s.view(phoenix).hp_regen.to_f32() - reg_before - 25.0).abs() < 0.5,
        "L15L must add +25 HP regen"
    );

    // Spend 1 charge of Void Spirit's basic (Resonant Pulse) and ultimate (Astral Step), stun ally,
    // and activate Phoenix's Fire Spirits before Scepter Supernova on ally.
    s.hero(ally).cast(Ab::RESONANT_PULSE).until_cast();
    s.hero(ally)
        .cast_on(Ab::ASTRAL_STEP, ARENA_WEST + Vec2::from_ints(240, 0))
        .until_cast();
    assert_eq!(s.view(ally).ability_charges(Ab::RESONANT_PULSE), 1);
    assert_eq!(s.view(ally).ability_charges(Ab::ASTRAL_STEP), 1);
    s.hero(ally).stun(ally, secs(4.0));
    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();

    // Scepter Supernova on ally: strong-dispels stun, banishes both, 15 hero-attack Sun (60 pip HP),
    // Shard allows casting Sun Ray during Supernova.
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    assert!(s.view(phoenix).is_out_of_game());
    assert!(s.view(ally).is_out_of_game());
    assert!(
        !s.view(ally).is_stunned(),
        "Scepter Supernova dispels ally stun"
    );
    let sun_max_hp = s
        .view_of(phoenix)
        .units()
        .find(|u| u.kind == UnitKind::WardCombat && u.team == phoenix.team())
        .expect("Scepter Supernova Sun")
        .max_hp;
    assert_eq!(sun_max_hp, 60, "Scepter + L25R Sun has 60 pip HP");

    s.hero(phoenix).cast_on(Ab::SUN_RAY, FOE_FAR).until_cast();
    s.wait_until(secs(0.5), "Shard Sun Ray active during Supernova", |s| {
        s.view(phoenix).try_ability(Ab::SUN_RAY_STOP).is_some()
    });
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP).until_cast();

    // After rebirth: passenger basic charges (Resonant Pulse) restored to 2, ultimate (Astral Step) stays 1.
    s.wait_for_status_end(phoenix, StatusFlags::OUT_OF_GAME, secs(7.0));
    assert_eq!(s.view(ally).ability_charges(Ab::RESONANT_PULSE), 2);
    assert_eq!(s.view(ally).ability_charges(Ab::ASTRAL_STEP), 1);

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
    use bota_proto::{AbilityId, HeroId};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};
    // VIS-02: Phoenix Supernova forces temporary Daytime during Night.
    let (mut srv2, [phx, _]) = TestServer::builder()
        .arena_defaults()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::PHOENIX)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SUPERNOVA, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    assert!(srv2.is_night());
    srv2.hero(phx).cast(AbilityId::SUPERNOVA);
    srv2.wait_until(secs(1.0), "Supernova forces temporary Day", |s| {
        !s.is_night()
    });
}

#[test]
fn phoenix_fire_spirits_and_viper_nethertoxin_publish_linear_projectiles() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;

    let (mut s, [phoenix, viper]) = TestServer::arena_duel_at(HeroId::PHOENIX, HeroId::VIPER, 950);
    s.hero(phoenix)
        .learn(AbilityId::FIRE_SPIRITS, 1)
        .cast(AbilityId::FIRE_SPIRITS);
    s.hero(viper).learn(AbilityId::NETHERTOXIN, 1);
    s.advance(ms(70));
    s.hero(phoenix)
        .cast_on(AbilityId::LAUNCH_FIRE_SPIRIT, east(ARENA_WEST, 950));
    s.hero(viper).cast_on(AbilityId::NETHERTOXIN, ARENA_WEST);
    let mut saw_spirit = false;
    let mut saw_toxin = false;
    for _ in 0..25 {
        s.advance(ms(34));
        for p in &s.view_of(phoenix).projectiles {
            if !p.homing && p.inflictor == Some(Inflictor::Ability(AbilityId::LAUNCH_FIRE_SPIRIT)) {
                saw_spirit = true;
            }
            if !p.homing && p.inflictor == Some(Inflictor::Ability(AbilityId::NETHERTOXIN)) {
                saw_toxin = true;
            }
        }
    }
    assert!(saw_spirit && saw_toxin);
}

#[test]
fn phoenix_scepter_supernova_ally_cast_range_is_450() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let cast_at = |dist: i32| -> bool {
        let (mut s, [phoenix, axe, _sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::PHOENIX)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::SUPERNOVA, 1)
                    .scepter(),
                SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, dist)),
                SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 3000)),
            ])
            .build();
        s.hero(phoenix)
            .control(phoenix, bota_proto::ControlKind::Root, secs(5.0))
            .cast_on(AbilityId::SUPERNOVA, axe);
        s.advance(ms(70));
        s.view_of(phoenix)
            .units()
            .any(|u| u.has_effect(EffectId::PHOENIX_SUN))
    };
    assert!(cast_at(490));
    assert!(!cast_at(510));
}
