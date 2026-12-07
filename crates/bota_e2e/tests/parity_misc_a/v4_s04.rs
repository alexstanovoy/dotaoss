//! Causal, protocol-only migration of `parity_v4_s04` (33 tests).

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, CreepTier, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Order, Target,
    Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, dist_units, east, master_key_for_neutral, ms, secs,
};

#[test]
fn dark_seer_shard_surge_trail_overlapping_zones_do_not_stack_dps() {
    let (mut s, [ds, axe]) = TestServer::arena_duel_at(HeroId::DARK_SEER, HeroId::AXE, 200);
    s.hero(ds).shard().learn(AbilityId::SURGE, 1);
    let mark = s.checkpoint();
    s.hero(ds).cast_on(AbilityId::SURGE, ds).until_cast();
    s.hero(ds).move_to(east(ARENA_WEST, 520));
    s.advance(secs(2.0));
    let q = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::SURGE));
    let total = q.total();
    let times = q.times();
    assert!(!times.is_empty(), "Shard Surge Trail must damage Axe");
    let spacing_ok = times
        .windows(2)
        .all(|w| w[1].saturating_sub(w[0]) >= ms(460) && w[1].saturating_sub(w[0]) <= ms(540));
    assert!(total <= 60 && spacing_ok, "total={total}, times={times:?}");
}

#[test]
fn dark_seer_vacuum_strong_dispel_stops_pull() {
    let center = east(ARENA_WEST, 100);
    let (mut s, [ds, axe, ab]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .at(east(ARENA_WEST, -200))
                .learn(AbilityId::VACUUM, 4),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 450)),
            SeatSpec::dire(HeroId::ABADDON)
                .at(east(ARENA_WEST, 750))
                .learn(AbilityId::APHOTIC_SHIELD, 1)
                .facing(east(ARENA_WEST, 450)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(ds)
        .cast_on(AbilityId::VACUUM, center)
        .until_effect(axe, EffectId::DARK_SEER_VACUUM);
    s.hero(ab)
        .cast_on(AbilityId::APHOTIC_SHIELD, axe)
        .until_cast();
    s.advance(secs(0.8));
    let dist = dist_units(s.view(axe).pos, center);
    let hits = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::VACUUM))
        .count();
    assert!(dist > 80 && hits > 0, "dist={dist}, hits={hits}");
}

#[test]
fn dawnbreaker_l10_celestial_hammer_ally_trail_grants_movespeed_not_heal() {
    let (mut s, [db, axe, _lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::CELESTIAL_HAMMER, 1)
                .talent("special_bonus_unique_dawnbreaker_celestial_hammer_targets_allies"),
            SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, 250)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 1500)),
        ])
        .build();
    s.hero(axe).damage(250, DamageKind::Pure);
    let base_ms = s.view(axe).move_speed;
    let mark = s.checkpoint();
    s.hero(db)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 600))
        .until_cast();
    s.advance(secs(0.5));
    s.hero(db).cast(AbilityId::CONVERGE);
    let mut max_ms = base_ms;
    for _ in 0..30 {
        s.advance(ms(50));
        max_ms = max_ms.max(s.view(axe).move_speed);
    }
    let heals = s.healed_on_by(
        axe,
        axe,
        Inflictor::Ability(AbilityId::CELESTIAL_HAMMER),
        mark,
    );
    let expected = Fixed::from_ratio(base_ms.to_int() * 124, 100);
    assert!(
        (max_ms.raw - expected.raw).abs() <= 1 && heals == 0,
        "base={base_ms}, max={max_ms}, expected={expected}, heals={heals}"
    );
}

#[test]
fn dawnbreaker_starbreaker_cannot_be_cast_while_hammer_is_out() {
    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 800);
    s.hero(db)
        .learn(AbilityId::STARBREAKER, 1)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 950))
        .until_cast();
    let _ = s
        .hero(db)
        .try_cast_on(AbilityId::STARBREAKER, east(ARENA_WEST, 200));
    s.advance(secs(0.4));
    assert!(!s.view(db).has_effect(EffectId::STARBREAKER_CASTER));
    assert_eq!(
        s.view(db)
            .ability_cooldown_remaining(AbilityId::STARBREAKER),
        secs(0.0)
    );
}

#[test]
fn dawnbreaker_shard_starbreaker_blocks_celestial_hammer_during_combo() {
    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 500);
    s.hero(db)
        .shard()
        .learn(AbilityId::STARBREAKER, 1)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::STARBREAKER, east(ARENA_WEST, 200))
        .until_effect(db, EffectId::STARBREAKER_CASTER);
    let _ = s
        .hero(db)
        .try_cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 500));
    s.advance(secs(0.3));
    assert_eq!(
        s.view(db)
            .ability_cooldown_remaining(AbilityId::CELESTIAL_HAMMER),
        secs(0.0)
    );
}

#[test]
fn dawnbreaker_shard_starbreaker_respects_215_movespeed_floor() {
    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 500);
    s.hero(db).shard().learn(AbilityId::STARBREAKER, 1);
    assert_eq!(s.view(db).move_speed, Fixed::from_int(300));
    s.hero(db)
        .cast_on(AbilityId::STARBREAKER, east(ARENA_WEST, 200))
        .until_effect(db, EffectId::STARBREAKER_CASTER);
    assert_eq!(s.view(db).move_speed, Fixed::from_int(215));
}

#[test]
fn dawnbreaker_break_of_dawn_vision_bonus_decays_through_day() {
    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 400);
    s.set_game_time(5);
    s.advance(ms(70));
    let early = s.view(db).vision_radius.expect("vision radius");
    assert!(early > Fixed::from_int(1800));
    s.set_game_time(270);
    s.advance(ms(70));
    let late = s.view(db).vision_radius.expect("vision radius");
    assert!(late < early - Fixed::from_int(150));
}

#[test]
fn dawnbreaker_solar_guardian_scepter_aura_follows_dawnbreaker_after_landing() {
    let land_spot = east(ARENA_WEST, 1000);
    let blink_spot = east(ARENA_WEST, 1900);
    let lion_spot = east(ARENA_WEST, 2050);
    let (mut s, [db, _axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER)
                .at(ARENA_WEST)
                .scepter()
                .learn(AbilityId::SOLAR_GUARDIAN, 1)
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::radiant(HeroId::AXE).at(land_spot),
            SeatSpec::dire(HeroId::LION).at(lion_spot),
        ])
        .build();
    s.hero(db).cast_on(AbilityId::SOLAR_GUARDIAN, land_spot);
    s.wait_until(secs(6.5), "Dawnbreaker lands from Solar Guardian", |s| {
        let v = s.view(db);
        dist_units(v.pos, land_spot) < 120 && !v.has_effect(EffectId::SOLAR_GUARDIAN_AIR)
    });
    let mark = s.checkpoint();
    s.hero(db)
        .use_item_on(ItemId::BLINK_DAGGER, blink_spot)
        .until_cast();
    assert!(dist_units(s.view(db).pos, lion_spot) < 300);
    s.advance(secs(2.0));
    s.events_for(lion)
        .since(mark)
        .damaged(lion)
        .by(Inflictor::Ability(AbilityId::SOLAR_GUARDIAN))
        .assert_any();
}

#[test]
fn dawnbreaker_celestial_hammer_fire_trail_does_not_stack_overlapping_burn() {
    let (mut s, [db, axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 100);
    s.hero(db)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 700))
        .until_cast();
    s.advance(secs(0.6));
    let mark = s.checkpoint();
    s.hero(db).cast(AbilityId::CONVERGE);
    s.advance(secs(3.0));
    let q = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::CELESTIAL_HAMMER));
    let total = q.total();
    let times = q.times();
    assert!(!times.is_empty());
    let spacing_ok = times
        .windows(2)
        .all(|w| w[1].saturating_sub(w[0]) >= ms(460) && w[1].saturating_sub(w[0]) <= ms(540));
    assert!(total <= 45 && spacing_ok, "total={total}, times={times:?}");
}

#[test]
fn dawnbreaker_converge_movement_capped_at_celestial_hammer_cast_range() {
    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 1500);
    s.hero(db)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 700))
        .until_cast();
    s.advance(secs(0.7));
    let far_west = east(ARENA_WEST, -2400);
    s.hero(db).at(far_west);
    let before = s.view(db).pos;
    s.hero(db).cast(AbilityId::CONVERGE);
    s.advance(secs(3.0));
    let traveled = dist_units(before, s.view(db).pos);
    assert!((699..=701).contains(&traveled), "traveled={traveled}");
}

#[test]
fn dawnbreaker_starbreaker_applies_self_stun_recovery_after_final_smash() {
    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 500);
    s.hero(db)
        .learn(AbilityId::STARBREAKER, 1)
        .cast_on(AbilityId::STARBREAKER, east(ARENA_WEST, 200))
        .until_effect(db, EffectId::STARBREAKER_CASTER);
    s.wait_for_effect_end(db, EffectId::STARBREAKER_CASTER, secs(2.0));
    let pos_at_smash = s.view(db).pos;
    s.hero(db).move_to(east(pos_at_smash, 600));
    s.advance(ms(130));
    assert_eq!(dist_units(pos_at_smash, s.view(db).pos), 0);
    s.advance(ms(200));
    s.hero(db).move_to(east(pos_at_smash, 600));
    s.advance(ms(200));
    assert!(dist_units(pos_at_smash, s.view(db).pos) > 20);
}

#[test]
fn lion_l25_aoe_hex_talent_allows_ground_target_cast() {
    let (mut s, [lion, axe]) = TestServer::arena_duel_at(HeroId::LION, HeroId::AXE, 300);
    s.hero(lion)
        .level(25)
        .learn(AbilityId::HEX, 1)
        .talent("special_bonus_unique_lion_4");
    s.hero(lion)
        .try_cast_on(AbilityId::HEX, east(ARENA_WEST, 360))
        .expect_accepted();
    s.wait_for_effect(axe, EffectId::LION_VOODOO, secs(0.5));
}

#[test]
fn lion_mana_drain_rejects_zero_mana_melee_creeps() {
    let (mut s, [lion, _axe]) = TestServer::arena_duel_at(HeroId::LION, HeroId::AXE, 2000);
    s.hero(lion).learn(AbilityId::MANA_DRAIN, 1);
    let creep = s.spawn_demo_lane_creep(
        lion,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 250),
    );
    assert_eq!(s.unit_view(creep).max_mana, 0);
    let _ = s.hero(lion).try_cast_on(AbilityId::MANA_DRAIN, creep);
    s.advance(secs(0.5));
    assert!(!s.unit_view(creep).has_effect(EffectId::LION_MANA_DRAIN));
    assert_eq!(
        s.view(lion)
            .ability_cooldown_remaining(AbilityId::MANA_DRAIN),
        secs(0.0)
    );
}

#[test]
fn medusa_split_shot_reduces_primary_target_attack_damage() {
    let (mut s, [medusa, lion]) = TestServer::arena_duel_at(HeroId::MEDUSA, HeroId::LION, 300);
    s.hero(medusa).learn(AbilityId::SPLIT_SHOT, 1);

    let m1 = s.checkpoint();
    s.hero(medusa).attack(lion).until_hit();
    s.hero(medusa).stop();
    let off_dmg = s.events_for(lion).since(m1).damaged(lion).amounts()[0];
    s.advance(secs(0.7));

    s.hero(medusa).cast(AbilityId::SPLIT_SHOT);
    s.wait_for_effect(medusa, EffectId::MEDUSA_SPLIT_SHOT, secs(0.5));
    let m2 = s.checkpoint();
    s.hero(medusa).attack(lion).until_hit();
    let on_dmg = s.events_for(lion).since(m2).damaged(lion).amounts()[0];
    let expected = off_dmg / 2;
    assert!(
        (on_dmg - expected).abs() <= 4 && on_dmg * 100 <= off_dmg * 56,
        "off={off_dmg}, on={on_dmg}"
    );
}

#[test]
fn medusa_illusions_created_with_split_shot_active_inherit_split_shot() {
    let (mut s, [medusa, _axe]) = TestServer::arena_duel_at(HeroId::MEDUSA, HeroId::AXE, 400);
    s.hero(medusa)
        .learn(AbilityId::SPLIT_SHOT, 1)
        .item(ItemId::MANTA)
        .cast(AbilityId::SPLIT_SHOT);
    s.wait_for_effect(medusa, EffectId::MEDUSA_SPLIT_SHOT, secs(0.5));
    s.hero(medusa).use_item(ItemId::MANTA);
    s.wait_until(secs(0.5), "2 Medusa illusions", |s| {
        s.illusions_of(medusa).len() == 2
    });
    assert!(
        s.illusions_of(medusa)
            .iter()
            .all(|&u| s.unit_view(u).has_effect(EffectId::MEDUSA_SPLIT_SHOT))
    );
}

#[test]
fn medusa_mystic_snake_projectile_speed_increases_per_jump() {
    let (mut s, [medusa, axe, lion, zeus]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .learn(AbilityId::MYSTIC_SNAKE, 4),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 800)),
            SeatSpec::dire(HeroId::ZEUS).at(east(ARENA_WEST, 1200)),
        ])
        .build();
    for seat in [axe, lion, zeus] {
        s.hero(seat).stun(seat, secs(6.0));
    }
    let mark = s.checkpoint();
    s.hero(medusa).cast_on(AbilityId::MYSTIC_SNAKE, axe);
    let snake = Inflictor::Ability(AbilityId::MYSTIC_SNAKE);
    s.wait_until(secs(6.0), "Mystic Snake hits Zeus", |s| {
        s.events_for(zeus).since(mark).damaged(zeus).by(snake).any()
    });
    let t0 = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(snake)
        .first_time()
        .expect("Axe hit");
    let t1 = s
        .events_for(lion)
        .since(mark)
        .damaged(lion)
        .by(snake)
        .first_time()
        .expect("Lion hit");
    let t2 = s
        .events_for(zeus)
        .since(mark)
        .damaged(zeus)
        .by(snake)
        .first_time()
        .expect("Zeus hit");
    let leg1 = t1.saturating_sub(t0);
    let leg2 = t2.saturating_sub(t1);
    assert!(
        leg2 < leg1 && (ms(590)..=ms(750)).contains(&leg1) && (ms(490)..=ms(650)).contains(&leg2),
        "leg1={leg1:?}, leg2={leg2:?}"
    );
}

#[test]
fn medusa_gorgons_grasp_volleys_advance_forward_by_volley_spread() {
    let (mut s, [medusa, axe]) = TestServer::arena_duel_at(HeroId::MEDUSA, HeroId::AXE, 800);
    s.hero(medusa).learn(AbilityId::GORGON_GRASP, 1);
    s.hero(axe).stun(axe, secs(4.0));
    let mark = s.checkpoint();
    let t_start = s.game_time();
    s.hero(medusa)
        .cast_on(AbilityId::GORGON_GRASP, east(ARENA_WEST, 400));
    s.wait_until(secs(3.0), "Gorgon's Grasp hits Axe at +800u", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::GORGON_GRASP))
            .any()
    });
    let hit_time = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::GORGON_GRASP))
        .first_time()
        .expect("hit time");
    let elapsed = hit_time.saturating_sub(t_start);
    assert!(
        elapsed >= ms(1150) && s.view(axe).has_effect(EffectId::GORGON_GRASP_ROOT),
        "elapsed={elapsed:?}"
    );
}

#[test]
fn shadow_fiend_l25_shadowraze_attack_damage_not_amplified_by_kaya_or_spell_rapier() {
    let (mut s, [sf, axe]) = TestServer::arena_duel_at(HeroId::SHADOW_FIEND, HeroId::AXE, 200);
    s.hero(sf)
        .level(25)
        .learn(AbilityId::RAZE_NEAR, 4)
        .talent("special_bonus_unique_nevermore_raze_procsattacks")
        .item(ItemId::KAYA)
        .item(ItemId::RAPIER)
        .use_item(ItemId::RAPIER)
        .until_cast();
    let sf_max_atk = s.view(sf).attack_damage_max;
    let axe_armor = s.view(axe).armor;
    let scale = 100 * i64::from(Fixed::ONE.raw);
    let armor_term = 6 * i64::from(axe_armor.raw).abs();
    let max_unamped_phys = if axe_armor.raw >= 0 {
        (i64::from(sf_max_atk) * scale / (scale + armor_term)) as i32 + 3
    } else {
        sf_max_atk + 3
    };
    let mr = s.view(axe).magic_resist;
    let expected_magic = 270 * 135 / 100 * (Fixed::ONE.raw - mr.raw) / Fixed::ONE.raw;

    let mark = s.checkpoint();
    s.hero(sf)
        .face_toward(axe)
        .cast(AbilityId::RAZE_NEAR)
        .until_hit();
    let raze = Inflictor::Ability(AbilityId::RAZE_NEAR);
    let phys = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(raze)
        .kind(DamageKind::Physical)
        .amounts();
    let magic = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(raze)
        .kind(DamageKind::Magical)
        .amounts();
    assert!(!phys.is_empty() && !magic.is_empty());
    assert!(
        (magic[0] - expected_magic).abs() <= 5,
        "magic={}, exp={expected_magic}",
        magic[0]
    );
    assert!(
        phys[0] <= max_unamped_phys,
        "phys={}, max={max_unamped_phys}",
        phys[0]
    );
}

#[test]
fn phantom_lancer_phantom_rush_view_on_flag_matches_enabled_state() {
    let (mut s, [pl, _axe]) = TestServer::arena_duel_at(HeroId::PHANTOM_LANCER, HeroId::AXE, 300);
    s.hero(pl).learn(AbilityId::PHANTOM_RUSH, 1);
    let initial = s
        .view(pl)
        .try_ability(AbilityId::PHANTOM_RUSH)
        .expect("rush")
        .on;
    s.hero(pl).cast(AbilityId::PHANTOM_RUSH);
    let toggled = s
        .view(pl)
        .try_ability(AbilityId::PHANTOM_RUSH)
        .expect("rush")
        .on;
    assert_eq!((initial, toggled), (true, false));
}

#[test]
fn phantom_lancer_illusory_armaments_not_disabled_by_break() {
    let (mut s, [pl, axe]) = TestServer::arena_duel_at(HeroId::PHANTOM_LANCER, HeroId::AXE, 120);
    s.hero(pl).learn(AbilityId::SPIRIT_LANCE, 1);
    s.apply_silver_edge_break(pl);
    s.hero(pl).cast_on(AbilityId::SPIRIT_LANCE, axe);
    s.wait_until(secs(1.0), "Spirit Lance spawns illusion", |s| {
        !s.illusions_of(pl).is_empty()
    });
    assert!(
        s.illusions_of(pl)
            .iter()
            .any(|&u| s.unit_view(u).has_effect(EffectId::ILLUSORY_ARMAMENTS_BUFF))
    );
}

#[test]
fn phantom_lancer_scepter_phantom_rush_illusions_do_not_spawn_juxtapose() {
    let (mut s, [pl, axe]) = TestServer::arena_duel_at(HeroId::PHANTOM_LANCER, HeroId::AXE, 1050);
    let axe_spot = east(ARENA_WEST, 1050);
    s.hero(pl)
        .scepter()
        .learn(AbilityId::PHANTOM_RUSH, 4)
        .learn(AbilityId::JUXTAPOSE, 1)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA);
    s.hero(axe).stun(axe, secs(4.0));
    s.wait_until(secs(0.5), "Manta spawns illusions", |s| {
        !s.illusions_of(pl).is_empty()
    });
    s.hero(pl).at(east(ARENA_WEST, -2500));
    let ill = s.illusions_of(pl)[0];
    let init_ills = s.illusions_of(pl).len();
    s.unit(ill).attack(axe);
    let mut rushed = false;
    let mut max_ills = init_ills;
    for _ in 0..45 {
        s.advance(ms(34));
        if let Some(u) = s.try_unit_view(ill) {
            if u.has_effect(EffectId::PHANTOM_RUSH_BOOST) {
                rushed = true;
            }
            max_ills = max_ills.max(s.illusions_of(pl).len());
            if dist_units(u.pos, axe_spot) < 200 {
                break;
            }
        }
    }
    assert!(rushed);
    assert_eq!(max_ills, init_ills);
}

#[test]
fn rubick_spell_steal_can_steal_toggle_abilities_such_as_pulse_nova() {
    let (mut s, [rubick, leshrac]) =
        TestServer::arena_duel_at(HeroId::RUBICK, HeroId::LESHRAC, 300);
    s.hero(rubick).learn(AbilityId::SPELL_STEAL, 1);
    s.hero(leshrac)
        .level(6)
        .learn(AbilityId::PULSE_NOVA, 1)
        .cast(AbilityId::PULSE_NOVA)
        .until_effect(leshrac, EffectId::LESHRAC_PULSE_NOVA);
    s.hero(rubick).cast_on(AbilityId::SPELL_STEAL, leshrac);
    s.wait_until(secs(1.0), "Rubick steals Pulse Nova", |s| {
        s.view(rubick).try_ability(AbilityId::PULSE_NOVA).is_some()
    });
}

#[test]
fn rubick_l25_stolen_spell_amp_applies_to_stolen_shadowraze() {
    let run = |with_l25: bool| -> i32 {
        let (mut s, [rubick, sf]) =
            TestServer::arena_duel_at(HeroId::RUBICK, HeroId::SHADOW_FIEND, 200);
        s.hero(rubick).level(25).learn(AbilityId::SPELL_STEAL, 3);
        if with_l25 {
            s.hero(rubick).talent("special_bonus_unique_rubick_5");
        }
        s.hero(sf)
            .learn(AbilityId::RAZE_NEAR, 4)
            .cast(AbilityId::RAZE_NEAR)
            .until_cast();
        s.hero(rubick).cast_on(AbilityId::SPELL_STEAL, sf);
        s.wait_until(secs(1.0), "Rubick steals Shadowraze", |s| {
            s.view(rubick).try_ability(AbilityId::RAZE_NEAR).is_some()
        });
        s.hero(rubick).face_toward(sf);
        let mark = s.checkpoint();
        s.hero(rubick).cast(AbilityId::RAZE_NEAR).until_hit();
        s.events_for(sf)
            .since(mark)
            .damaged(sf)
            .by(Inflictor::Ability(AbilityId::RAZE_NEAR))
            .total()
    };
    let base = run(false);
    let boosted = run(true);
    assert!(base > 0);
    assert!(
        (boosted - base * 130 / 100).abs() <= 5,
        "base={base}, boosted={boosted}"
    );
}

#[test]
fn rubick_spell_steal_uses_150ms_cast_point_for_non_normal_when_stolen_spells() {
    let (mut s, [rubick, sf]) =
        TestServer::arena_duel_at(HeroId::RUBICK, HeroId::SHADOW_FIEND, 200);
    s.hero(rubick).learn(AbilityId::SPELL_STEAL, 1);
    s.hero(sf)
        .learn(AbilityId::RAZE_NEAR, 1)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast();
    s.hero(rubick).cast_on(AbilityId::SPELL_STEAL, sf);
    s.wait_until(secs(1.0), "Rubick steals Shadowraze", |s| {
        s.view(rubick).try_ability(AbilityId::RAZE_NEAR).is_some()
    });
    s.hero(rubick).face_toward(sf);
    let mark = s.checkpoint();
    let t0 = s.game_time();
    s.hero(rubick).cast(AbilityId::RAZE_NEAR).until_hit();
    let hit = s
        .events_for(sf)
        .since(mark)
        .damaged(sf)
        .by(Inflictor::Ability(AbilityId::RAZE_NEAR))
        .first_time()
        .expect("stolen raze hit");
    let elapsed = hit.saturating_sub(t0);
    assert!(
        (ms(120)..=ms(220)).contains(&elapsed),
        "expected ~150ms stolen cast point, got {elapsed:?}"
    );
}

#[test]
fn rubick_stolen_celestial_hammer_exposes_usable_converge_companion() {
    let (mut s, [rubick, db]) = TestServer::arena_duel_at(HeroId::RUBICK, HeroId::DAWNBREAKER, 400);
    s.hero(rubick).learn(AbilityId::SPELL_STEAL, 1);
    s.hero(db)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 900))
        .until_cast();
    s.hero(rubick).cast_on(AbilityId::SPELL_STEAL, db);
    s.wait_until(secs(1.0), "Rubick steals Celestial Hammer", |s| {
        s.view(rubick)
            .try_ability(AbilityId::CELESTIAL_HAMMER)
            .is_some()
    });
    s.hero(rubick)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 700))
        .until_cast();
    s.advance(ms(100));
    assert_eq!(s.view(rubick).abilities[3].id, AbilityId::CONVERGE);
}

#[test]
fn spirit_breaker_charge_primary_target_receives_charged_greater_bash_damage() {
    let (mut s, [sb, axe]) = TestServer::arena_duel_at(HeroId::SPIRIT_BREAKER, HeroId::AXE, 1600);
    s.hero(sb)
        .learn(AbilityId::CHARGE_OF_DARKNESS, 4)
        .learn(AbilityId::GREATER_BASH, 4);
    let mark = s.checkpoint();
    s.hero(sb).cast_on(AbilityId::CHARGE_OF_DARKNESS, axe);
    let bash = Inflictor::Ability(AbilityId::GREATER_BASH);
    s.wait_until(secs(4.0), "Charge arrives and bashes Axe", |s| {
        s.events_for(axe).since(mark).damaged(axe).by(bash).any()
    });
    let dmg = s.events_for(axe).since(mark).damaged(axe).by(bash).total();
    assert!(dmg >= 190, "dmg={dmg}");
}

#[test]
fn spirit_breaker_planar_pocket_redirects_enemy_ally_spell() {
    let (mut s, [sb, axe, ds]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 300)),
            SeatSpec::dire(HeroId::DARK_SEER)
                .at(east(ARENA_WEST, 450))
                .learn(AbilityId::SURGE, 1),
        ])
        .build();
    s.hero(sb)
        .cast_on(AbilityId::PLANAR_POCKET, axe)
        .until_effect(axe, EffectId::PLANAR_POCKET_AURA);
    s.hero(ds).cast_on(AbilityId::SURGE, axe).until_cast();
    assert!(s.view(sb).has_effect(EffectId::DARK_SEER_SURGE));
    assert!(!s.view(axe).has_effect(EffectId::DARK_SEER_SURGE));
}

#[test]
fn spirit_breaker_planar_pocket_redirects_enemy_targeted_item_dagon() {
    let (mut s, [sb, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .shard(),
            SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, 250)),
            SeatSpec::dire(HeroId::LION)
                .at(east(ARENA_WEST, 500))
                .item(ItemId::DAGON_2),
        ])
        .build();
    s.hero(sb)
        .cast_on(AbilityId::PLANAR_POCKET, axe)
        .until_effect(axe, EffectId::PLANAR_POCKET_AURA);
    let mark = s.checkpoint();
    s.hero(lion).use_item_on(ItemId::DAGON_2, axe).until_cast();
    let dagon = Inflictor::Item(ItemId::DAGON_2);
    s.events_for(sb)
        .since(mark)
        .damaged(sb)
        .by(dagon)
        .assert_any();
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(dagon)
        .assert_none();
}

#[test]
fn spirit_breaker_scepter_cascading_bash_deals_20_pct_damage_to_creeps() {
    let (mut s, [sb, axe]) = TestServer::arena_duel_at(HeroId::SPIRIT_BREAKER, HeroId::AXE, 200);
    s.hero(sb)
        .level(18)
        .scepter()
        .learn(AbilityId::GREATER_BASH, 4)
        .learn(AbilityId::NETHER_STRIKE, 3);
    s.hero(axe).hold();
    s.create_creeps(sb, true, east(ARENA_WEST, 330));
    let creep_ids: Vec<_> = s
        .view_of(sb)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .map(|u| u.id)
        .collect();
    assert!(!creep_ids.is_empty());
    let mark = s.checkpoint();
    s.hero(sb)
        .cast_on(AbilityId::NETHER_STRIKE, axe)
        .until_cast();
    s.advance(secs(1.5));
    let dmgs: Vec<i32> = creep_ids
        .iter()
        .flat_map(|&cid| {
            s.events_for(sb)
                .since(mark)
                .damaged_unit(cid)
                .by(Inflictor::Ability(AbilityId::GREATER_BASH))
                .amounts()
        })
        .collect();
    assert!(!dmgs.is_empty());
    assert!((18..=28).contains(&dmgs[0]), "creep_bash_dmg={}", dmgs[0]);
}

#[test]
fn zeus_nimbus_does_not_fire_lightning_bolt_when_bolt_is_unlearned() {
    let (mut s, [zeus, axe]) = TestServer::arena_duel_at(HeroId::ZEUS, HeroId::AXE, 300);
    s.hero(zeus).scepter();
    assert_eq!(
        s.view(zeus).ability_level(AbilityId::LIGHTNING_BOLT),
        Some(0)
    );
    let mark = s.checkpoint();
    s.hero(zeus)
        .cast_on(AbilityId::NIMBUS, east(ARENA_WEST, 300))
        .until_cast();
    s.advance(secs(0.7));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::LIGHTNING_BOLT))
        .assert_none();
}

#[test]
fn meteor_hammer_impact_destroys_trees_in_400_radius() {
    let (mut s, [lion, _axe]) = TestServer::arena_duel_at(HeroId::LION, HeroId::AXE, 800);
    let (tree_idx, tree_pos) = s.nearest_tree(ARENA_WEST);
    let approach = bota_core::move_towards(tree_pos, ARENA_WEST, Fixed::from_int(350));
    s.hero(lion).at(approach).item(ItemId::METEOR_HAMMER);
    assert!(!s.view_of(lion).felled_trees.contains(&tree_idx));
    s.hero(lion).use_item_on(ItemId::METEOR_HAMMER, tree_pos);
    s.wait_until(secs(3.2), "Meteor Hammer fells tree", |s| {
        s.view_of(lion).felled_trees.contains(&tree_idx)
    });
}

#[test]
fn stonefeather_satchel_scales_greater_bash_knockback_distance() {
    let measure = |rocks_mode: bool| -> i64 {
        let key = master_key_for_neutral(
            1,
            HeroId::AXE,
            7,
            1,
            "item_stonefeather_satchel",
            None,
            false,
        );
        let (mut s, [sb, axe]) = TestServer::builder()
            .arena_defaults()
            .seed(7)
            .master_key(key)
            .seats([
                SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                    .at(ARENA_WEST)
                    .learn(AbilityId::GREATER_BASH, 4)
                    .learn(AbilityId::NETHER_STRIKE, 3),
                SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 200)),
            ])
            .build();
        s.hero(axe)
            .craft_neutral_item(1, "item_stonefeather_satchel", None, false);
        if rocks_mode {
            s.hero(axe).use_neutral();
            s.advance(ms(70));
        }
        let start = s.view(axe).pos;
        s.hero(sb)
            .cast_on(AbilityId::NETHER_STRIKE, axe)
            .until_cast();
        s.advance(secs(1.5));
        dist_units(start, s.view(axe).pos)
    };
    let feathers = measure(false);
    let rocks = measure(true);
    assert!(
        feathers >= 370 && (195..=235).contains(&rocks),
        "feathers={feathers}, rocks={rocks}"
    );
    assert!(
        feathers * 100 >= rocks * 180 && feathers * 100 <= rocks * 192,
        "ratio feathers={feathers}, rocks={rocks}"
    );
}

#[test]
fn odobenus_frostmage_snowball_shot_does_not_bounce_to_spell_immune_courier() {
    let (mut s, [chen, axe]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::AXE, 2500);
    s.hero(chen).learn(AbilityId::HOLY_PERSUASION, 4);
    let courier = s.courier(axe).expect("Dire courier");
    let axe_spot = east(ARENA_WEST, 450);
    let courier_spot = east(ARENA_WEST, 550);
    s.unit(courier)
        .move_to(courier_spot)
        .until_arrived_within(secs(60.0));
    s.hero(axe).at(axe_spot).stun(axe, secs(4.0));
    assert!(dist_units(s.unit_view(courier).pos, s.view(axe).pos) < 250);

    let mage = s.spawn_demo_neutral_at(chen, NeutralKind::OdobenusFrostmage, ARENA_WEST);
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, mage)
        .until_cast();
    s.wait_until(secs(1.0), "Chen dominates Frostmage", |s| {
        s.unit_view(mage).team == Team::Radiant
    });
    s.hero(chen).at(east(ARENA_WEST, -1500));

    let mark = s.checkpoint();
    let axe_for_chen = s.entity_of(chen, axe).expect("Chen sees Axe");
    s.unit(mage).order(Order::Cast {
        slot: bota_proto::AbilitySlot(0),
        target: Target::Unit(axe_for_chen),
    });
    s.advance(secs(0.4));
    s.unit(mage).move_to(east(ARENA_WEST, -600));
    s.wait_until(secs(2.5), "Snowball Shot hits Axe", |s| {
        s.events_for(axe).since(mark).damaged(axe).any()
    });
    s.advance(secs(1.0));
    let courier_slowed = s.unit_view(courier).effects.iter().any(|e| {
        bota_core::effect_def(e.id)
            .is_some_and(|d| d.key == "modifier_warpine_raider_seed_shot_slow")
    });
    assert!(!courier_slowed);
    s.events_for(axe)
        .since(mark)
        .damaged_unit(courier.id())
        .assert_none();
}
