//! Migrated black-box E2E parity suite (originally `parity_v4_s11.rs`).
//!
//! Covers Dark Willow (Bramble Maze True Sight, Shadow Realm ally untargetability, Pixie Dust
//! inside Escape Act), Doom (Basic Dispel on cast, Devour auto-leveling at 15:00/30:00 — S11-05),
//! Morphling (Waveform OVERSHOOT, Adaptive Strike disjointable projectile, Attribute Shift STR vs
//! Eye of Skadi restoration reduction), Sand King (Burrowstrike inside Sand Storm, alt-cast
//! Burrowstrike, Sand Storm disjoint), Ringmaster Wheel of Wonder vs BKB, Witch Doctor (Scepter
//! Death Ward hero priority, L20 Maledict spread disjoint), Harmonizer (CD-scaled spell lifesteal
//! & 0-CD exclusion), GrownFrog wild Tendrils of the Deep 3-enemy gate, and live enemy `activity`
//! illusion disguise privacy.

use bota_core::{NeutralAbility, NeutralKind, item_by_key};
use bota_proto::{
    AbilityId, ActivityFlags, ControlKind, DamageKind, EffectId, EntityId, EventKind, HeroId,
    Inflictor, StatusFlags, TalentSlot, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, master_key_for_neutral, ms, secs,
};

/// S11-01: Bramble Maze provides True Sight over rooted invisible enemies.
#[test]
fn dark_willow_bramble_maze_reveals_rooted_invisible_enemy() {
    let maze_center = Vec2::from_ints(8150, 5000);
    let target_pos = Vec2::from_ints(8350, 5000);
    let (mut s, [dw, bh]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::DARK_WILLOW)
                .at(ARENA_WEST)
                .learn(AbilityId::BRAMBLE_MAZE, 1),
            SeatSpec::dire(HeroId::BOUNTY_HUNTER)
                .at(target_pos)
                .learn(AbilityId::SHADOW_WALK, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[dw, bh], secs(15.0));

    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.advance(secs(2.0));
    s.hero(bh).at(target_pos).hold();
    assert!(s.view(bh).is_invisible());
    assert!(s.entity_of(dw, bh).is_none());

    s.hero(dw).face_toward(maze_center);
    s.hero(dw)
        .cast_on(AbilityId::BRAMBLE_MAZE, maze_center)
        .until_cast();
    s.wait_for_effect(bh, EffectId::BRAMBLE_MAZE_ROOT, secs(2.0));
    assert!(
        s.entity_of(dw, bh).is_some(),
        "Bramble Maze must provide True Sight over rooted invisible enemies"
    );
}

/// S11-02: Shadow Realm blocks ally ability and item targeting while allowing self-targeting.
#[test]
fn dark_willow_shadow_realm_blocks_ally_ability_and_item_targeting() {
    let (mut s, [dw, lich, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_WILLOW)
                .at(ARENA_WEST)
                .learn(AbilityId::SHADOW_REALM, 1)
                .item("item_glimmer_cape"),
            SeatSpec::radiant(HeroId::LICH)
                .at(Vec2::from_ints(8180, 5000))
                .learn(AbilityId::FROST_SHIELD, 1)
                .item("item_glimmer_cape"),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9200, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[dw, lich, axe], secs(15.0));

    s.hero(dw).cast(AbilityId::SHADOW_REALM).until_cast();
    s.wait_for_effect(dw, EffectId::SHADOW_REALM_BUFF, secs(0.5));

    let _ = s.hero(lich).try_cast_on(AbilityId::FROST_SHIELD, dw);
    s.advance(secs(0.5));
    assert!(!s.view(dw).has_effect(EffectId::LICH_FROST_SHIELD));

    let _ = s.hero(lich).try_use_item_on("item_glimmer_cape", dw);
    s.advance(ms(200));
    assert!(!s.view(dw).has_effect(EffectId::GLIMMER_CAPE_FADE));

    // Self-casting Glimmer Cape during Shadow Realm remains allowed.
    s.hero(dw).use_item_on("item_glimmer_cape", dw).until_cast();
    s.wait_for_effect(dw, EffectId::GLIMMER_CAPE_FADE, secs(0.5));
}

/// S11-03: Pixie Dust empowers to 100% whenever Dark Willow becomes untargetable (Escape Act).
#[test]
fn dark_willow_pixie_dust_empowers_inside_ringmaster_escape_act() {
    let (mut s, [dw, rm, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_WILLOW)
                .at(ARENA_WEST)
                .learn(AbilityId::SHADOW_REALM, 1)
                .item("item_ring_of_tarrasque"),
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(Vec2::from_ints(8180, 5000))
                .learn(AbilityId::ESCAPE_ACT, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9200, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[dw, rm, axe], secs(20.0));

    let baseline_regen = s.view(dw).hp_regen;
    s.hero(dw).cast(AbilityId::SHADOW_REALM).until_cast();
    s.wait_for_effect(dw, EffectId::SHADOW_REALM_BUFF, secs(0.5));
    let realm_regen = s.view(dw).hp_regen;
    assert!(realm_regen > baseline_regen);

    s.wait_for_effect_end(dw, EffectId::SHADOW_REALM_BUFF, secs(6.0));
    assert_eq!(s.view(dw).hp_regen, baseline_regen);

    s.hero(rm).face_toward(dw);
    s.hero(rm).cast_on(AbilityId::ESCAPE_ACT, dw).until_cast();
    s.wait_for_effect(dw, EffectId::RINGMASTER_ESCAPE_ACT, secs(0.8));
    assert_eq!(s.view(dw).hp_regen, realm_regen);
}

/// S11-04: Doom ultimate applies a Basic Dispel on cast (purging Frost Shield).
#[test]
fn doom_ultimate_applies_basic_dispel_on_cast() {
    let (mut s, [doom, lich]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DOOM, 1),
            SeatSpec::dire(HeroId::LICH)
                .at(Vec2::from_ints(8250, 5000))
                .learn(AbilityId::FROST_SHIELD, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[doom, lich], secs(15.0));

    s.hero(lich)
        .cast_on(AbilityId::FROST_SHIELD, lich)
        .until_cast();
    s.wait_for_effect(lich, EffectId::LICH_FROST_SHIELD, secs(0.5));

    s.hero(doom).face_toward(lich);
    s.hero(doom).cast_on(AbilityId::DOOM, lich).until_cast();
    s.wait_for_effect(lich, EffectId::DOOM, secs(1.0));
    assert!(
        !s.view(lich).has_effect(EffectId::LICH_FROST_SHIELD),
        "Doom must apply Basic Dispel on cast and purge Frost Shield"
    );
}

/// S11-05: Neutral abilities stolen by Doom Devour auto-level at 15:00 (-> 2) and 30:00 (-> 3).
#[test]
fn doom_devoured_neutral_ability_auto_levels_at_fifteen_minutes() {
    let (mut s, [doom, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER)
                .at(ARENA_WEST)
                .level(8)
                .learn(AbilityId::DEVOUR, 4),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.hold_and_disarm_all(&[doom, axe], secs(15.0));
    s.start_game();
    s.set_game_time(65);
    s.spawn_neutrals();

    let (creep_id, creep_pos, stolen_ability) = s
        .view_of(doom)
        .units()
        .find_map(|unit| {
            let kind = unit.neutral_creep.and_then(NeutralKind::of)?;
            if kind.def().ancient {
                return None;
            }
            let ability = kind.neutral().abilities.iter().copied().find(|ab| {
                let def = &ab.entry().def;
                !def.hidden && def.max_level >= 2
            })?;
            Some((unit.id, unit.pos, ability.id()))
        })
        .expect("non-ancient neutral creep with scaling ability exists");
    let creep = s.unit_handle(doom, creep_id);
    s.hero(doom)
        .at(Vec2::from_ints(
            creep_pos.x.to_int() - 120,
            creep_pos.y.to_int(),
        ))
        .face_toward(creep_pos)
        .hold();

    s.hero(doom).cast_on(AbilityId::DEVOUR, creep).until_cast();
    s.wait_until(
        secs(1.0),
        "Doom acquires devoured ability at level 1",
        |s| {
            s.view(doom)
                .abilities
                .iter()
                .find(|ab| ab.id == stolen_ability)
                .and_then(|ab| ab.level)
                == Some(1)
        },
    );

    s.set_game_time(15 * 60 + 5);
    s.advance(secs(0.4));
    assert_eq!(
        s.view(doom)
            .abilities
            .iter()
            .find(|ab| ab.id == stolen_ability)
            .and_then(|ab| ab.level),
        Some(2)
    );

    let expected_30 = bota_core::ability_def(stolen_ability).map_or(3, |d| 3u8.min(d.max_level));
    s.set_game_time(30 * 60 + 5);
    s.advance(secs(0.4));
    assert_eq!(
        s.view(doom)
            .abilities
            .iter()
            .find(|ab| ab.id == stolen_ability)
            .and_then(|ab| ab.level),
        Some(expected_30)
    );
}

/// S11-06: Morphling Waveform OVERSHOOT casts immediately beyond range and clamps to rank-1 700u.
#[test]
fn morphling_waveform_overshoots_immediately_without_walking() {
    let (mut s, [morph, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .learn(AbilityId::WAVEFORM, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9500, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, axe], secs(15.0));

    let far_aim = Vec2::from_ints(9400, 5000);
    s.hero(morph).face_toward(far_aim);
    s.hero(morph).at(ARENA_WEST).hold();
    s.hero(morph).cast_on(AbilityId::WAVEFORM, far_aim);
    s.wait_for_effect(morph, EffectId::WAVEFORM, secs(0.5));
    s.wait_for_effect_end(morph, EffectId::WAVEFORM, secs(1.2));
    let moved_x = s.view(morph).pos.x.to_int() - ARENA_WEST.x.to_int();
    assert!(
        (moved_x - 700).abs() <= 20,
        "Waveform past 700 range must clamp to 700u, got moved_x={moved_x}"
    );
}

/// S11-07: Adaptive Strike emits a disjointable tracking projectile (~1150 u/s) dodged by Blink.
#[test]
fn morphling_adaptive_strike_is_a_disjointable_tracking_projectile() {
    let (mut s, [morph, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .learn(AbilityId::ADAPTIVE_STRIKE, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(Vec2::from_ints(8550, 5000))
                .item("item_blink"),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, axe], secs(15.0));

    let blink_dest = Vec2::from_ints(9500, 5000);
    s.hero(axe).face_toward(blink_dest).hold();
    let axe_hp_before = s.view(axe).hp;
    s.hero(morph).face_toward(axe);
    s.hero(morph)
        .cast_on(AbilityId::ADAPTIVE_STRIKE, axe)
        .until_cast();
    s.wait_until(
        secs(0.5),
        "Adaptive Strike projectile visible in flight",
        |s| {
            s.view_of(morph).projectiles.iter().any(|p| {
                p.inflictor == Some(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE))
                    && p.disjointable
            })
        },
    );
    let t0 = s.game_time();
    let p0 = s
        .view_of(morph)
        .projectiles
        .iter()
        .find(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE)))
        .unwrap()
        .pos;
    s.advance(ms(100));
    let t1 = s.game_time();
    let p1 = s
        .view_of(morph)
        .projectiles
        .iter()
        .find(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE)))
        .expect("projectile still in flight")
        .pos;
    let speed = (p1.x - p0.x).to_int() as f64 / (t1 - t0).as_secs_f64();
    assert!(
        (1050.0..=1250.0).contains(&speed),
        "Adaptive Strike projectile must travel at ~1150 u/s, got {speed:.1}"
    );

    let mark = s.checkpoint();
    s.hero(axe)
        .use_item_on("item_blink", blink_dest)
        .until_cast();
    s.advance(secs(1.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE))
        .assert_none();
    assert!(s.view(axe).hp >= axe_hp_before);
}

/// S11-08: Attribute Shift (Strength) HP gain respects Eye of Skadi's -50% Health Restoration.
#[test]
fn morphling_attribute_shift_strength_respects_negative_health_restoration() {
    let measure = |with_skadi: bool| {
        let mut axe_spec = SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9500, 5000));
        if with_skadi {
            axe_spec = axe_spec.item("item_skadi");
        }
        let (mut s, [morph, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::MORPHLING)
                    .at(ARENA_WEST)
                    .level(8)
                    .learn(AbilityId::ATTRIBUTE_SHIFT_AGI, 4),
                axe_spec,
            ])
            .build();
        s.hold_and_disarm_all(&[morph], secs(20.0));
        if !with_skadi {
            s.hold_and_disarm_all(&[axe], secs(20.0));
        } else {
            s.hero(axe).at(Vec2::from_ints(8120, 5000)).hold();
            s.hero(axe).attack(morph);
            s.wait_for_effect(morph, EffectId::SKADI_SLOW, secs(2.0));
            s.hold_and_disarm_all(&[axe], secs(20.0));
            s.hero(axe).at(Vec2::from_ints(9500, 5000)).hold();
        }
        s.hero(morph).set_pools(30, 100);
        let hp_before = s.view(morph).hp;
        let str_before = s.view(morph).attributes.strength;
        let regen_per_sec = s.view(morph).hp_regen.to_int();
        s.hero(morph)
            .cast(AbilityId::ATTRIBUTE_SHIFT_STR)
            .until_cast();
        s.advance(secs(1.0));
        (
            s.view(morph).hp - hp_before - regen_per_sec,
            s.view(morph).attributes.strength - str_before,
        )
    };

    let (base_gain, base_str) = measure(false);
    let (skadi_gain, skadi_str) = measure(true);
    assert!(base_str.to_int() >= 10 && base_gain >= 200);
    assert_eq!(skadi_str, base_str);
    let pct = skadi_gain * 100 / base_gain;
    assert!(
        (47..=53).contains(&pct),
        "Skadi -50% restoration must cut Attribute Shift STR HP gain to ~50% (base={base_gain}, skadi={skadi_gain}, pct={pct}%)"
    );
}

/// S11-09: Burrowstrike ending inside active Sand Storm immediately keeps invisibility.
#[test]
fn sand_king_burrowstrike_ending_inside_sand_storm_keeps_invisibility() {
    let (mut s, [sk, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA_WEST)
                .level(2)
                .learn(AbilityId::BURROWSTRIKE, 1)
                .learn(AbilityId::SAND_STORM, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9600, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[sk, axe], secs(15.0));

    s.hero(sk).cast(AbilityId::SAND_STORM).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(sk).has_effect(EffectId::SAND_STORM) && s.view(sk).is_invisible());

    let landing = Vec2::from_ints(8180, 5000);
    s.hero(sk).face_toward(landing);
    s.hero(sk)
        .cast_on(AbilityId::BURROWSTRIKE, landing)
        .until_cast();
    s.advance(secs(0.35));
    assert!(s.view(sk).pos.x.to_int() >= 8150 && s.view(sk).has_effect(EffectId::SAND_STORM));
    assert!(s.view(sk).is_invisible());
}

/// S11-10: Alt-cast Burrowstrike casts immediately past range and clamps to rank-1 550u.
#[test]
fn sand_king_burrowstrike_alt_cast_casts_immediately_without_walking() {
    let (mut s, [sk, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA_WEST)
                .learn(AbilityId::BURROWSTRIKE, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9600, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[sk, axe], secs(15.0));

    s.hero(sk).toggle_auto(AbilityId::BURROWSTRIKE);
    assert!(s.view(sk).ability(AbilityId::BURROWSTRIKE).on);

    let far_aim = Vec2::from_ints(9200, 5000);
    s.hero(sk).face_toward(far_aim);
    s.hero(sk)
        .cast_on(AbilityId::BURROWSTRIKE, far_aim)
        .until_cast();
    s.advance(secs(0.35));
    let moved_x = s.view(sk).pos.x.to_int() - ARENA_WEST.x.to_int();
    assert!(
        s.view(sk)
            .ability_cooldown_remaining(AbilityId::BURROWSTRIKE)
            > secs(0.0)
    );
    assert!((moved_x - 550).abs() <= 15);
}

/// S11-11: Casting Sand Storm disjoints incoming attack projectiles.
#[test]
fn sand_king_sand_storm_disjoints_incoming_projectile() {
    let (mut s, [sk, lich]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA_WEST)
                .learn(AbilityId::SAND_STORM, 1),
            SeatSpec::dire(HeroId::LICH).at(Vec2::from_ints(8550, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[sk], secs(15.0));

    let hp_before = s.view(sk).hp;
    let sk_id = s.view(sk).id;
    s.hero(lich).face_toward(sk);
    s.hero(lich).attack(sk);
    s.wait_until(secs(1.0), "Lich attack projectile in flight", |s| {
        s.view_of(sk)
            .projectiles
            .iter()
            .any(|p| p.target == Some(sk_id) && p.disjointable)
    });

    s.hold_and_disarm_all(&[lich], secs(15.0));
    s.hero(sk).cast(AbilityId::SAND_STORM).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(sk).hp >= hp_before);
}

/// S11-12: Ringmaster Wheel of Wonder does not slow, mesmerize, or prematurely detonate on BKB.
#[test]
fn ringmaster_wheel_of_wonder_does_not_slow_or_mesmerize_debuff_immune_enemy() {
    let origin = Vec2::from_ints(9000, 9000);
    let axe_spot = Vec2::from_ints(9920, 9000);
    let wheel_spot = Vec2::from_ints(10200, 9000);
    let (mut s, [rm, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(origin)
                .level(6)
                .learn(AbilityId::WHEEL_OF_WONDER, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(axe_spot)
                .item("item_black_king_bar"),
        ])
        .build();
    s.start_game();
    s.hold_and_disarm_all(&[rm, axe], secs(15.0));

    let base_ms = s.view(axe).move_speed;
    s.hero(axe).face_toward(wheel_spot);
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    assert!(s.view(axe).has_status(StatusFlags::DEBUFF_IMMUNE));

    let mark = s.checkpoint();
    s.hero(rm).face_toward(wheel_spot);
    let cast_time = s.game_time();
    s.hero(rm)
        .cast_on(AbilityId::WHEEL_OF_WONDER, wheel_spot)
        .until_cast();

    // Wheel cast point (0.2s) + 1200u roll at 1200 u/s (1.0s) = ~1.2s to arm, then full 4.0s
    // trap_duration -> detonation at ~5.2s from cast (vs premature ~4.2s if BKB mesmerized).
    s.wait_until(secs(6.0), "Wheel of Wonder detonates on Axe", |s| {
        if s.view(axe).has_status(StatusFlags::DEBUFF_IMMUNE) {
            assert!(
                s.view(axe).move_speed >= base_ms && !s.view(axe).is_taunted(),
                "BKB must block Wheel slow & taunt"
            );
        }
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::WHEEL_OF_WONDER))
            .amounts()
            .into_iter()
            .any(|amt| amt >= 40)
    });
    let elapsed = s.game_time() - cast_time;
    assert_duration_approx(
        elapsed,
        secs(5.2),
        ms(200),
        "BKB enemy must not trigger premature Wheel detonation (~4.2s vs full ~5.2s)",
    );
}

/// S11-13: Scepter Death Ward bounces prioritize heroes over closer enemy creeps.
#[test]
fn witch_doctor_scepter_death_ward_bounces_prioritize_heroes_over_creeps() {
    let (mut s, [wd, axe, lich]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(6)
                .scepter()
                .learn(AbilityId::DEATH_WARD, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8400, 5000)),
            SeatSpec::dire(HeroId::LICH).at(Vec2::from_ints(8750, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[wd, axe, lich], secs(15.0));

    s.create_creeps(wd, true, Vec2::from_ints(8550, 5000));
    let creeps: Vec<EntityId> = s
        .view_of(wd)
        .units()
        .filter(|u| u.team == Team::Dire && bota_core::kind_def(u.kind).creep)
        .map(|u| u.id)
        .collect();
    assert!(!creeps.is_empty());
    for cid in creeps {
        let c = s.unit_handle(wd, cid);
        s.hero(wd).control(c, ControlKind::Stun, secs(10.0));
    }

    let axe_id = s.entity_of(wd, axe).unwrap();
    let lich_id = s.entity_of(wd, lich).unwrap();
    let ward_pos = Vec2::from_ints(8100, 5000);
    let mark = s.checkpoint();
    s.hero(wd).face_toward(ward_pos);
    s.hero(wd)
        .cast_on(AbilityId::DEATH_WARD, ward_pos)
        .until_cast();

    s.wait_until(secs(2.0), "Death Ward bounces off Axe", |s| {
        s.events_for(wd).since(mark).raw().iter().any(|ev| {
            matches!(
                ev.kind,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::DEATH_WARD)),
                    amount,
                    ..
                } if amount > 0 && target != axe_id
            )
        })
    });
    let first_bounce = s
        .events_for(wd)
        .since(mark)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::DEATH_WARD)),
                amount,
                ..
            } if amount > 0 && target != axe_id => Some(target),
            _ => None,
        })
        .unwrap();
    assert_eq!(first_bounce, lich_id);
}

/// S11-14: Witch Doctor L20 Maledict spread talent launches disjointable projectiles dodged by Blink.
#[test]
fn witch_doctor_maledict_spread_talent_is_disjointable() {
    let axe_pos = Vec2::from_ints(8250, 5000);
    let lich_pos = Vec2::from_ints(8650, 5000);
    let (mut s, [wd, axe, lich]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::MALEDICT, 1)
                .talent(TalentSlot(5)),
            SeatSpec::dire(HeroId::AXE).at(axe_pos),
            SeatSpec::dire(HeroId::LICH).at(lich_pos).item("item_blink"),
        ])
        .build();
    s.hold_and_disarm_all(&[wd, axe, lich], secs(15.0));

    let blink_dest = Vec2::from_ints(9600, 5000);
    s.hero(lich).face_toward(blink_dest).hold();
    let lich_hp_before = s.view(lich).hp;
    s.hero(wd).face_toward(axe_pos);
    s.hero(wd)
        .cast_on(AbilityId::MALEDICT, axe_pos)
        .until_cast();
    s.wait_for_effect(axe, EffectId::MALEDICT, secs(0.8));
    assert!(!s.view(lich).has_effect(EffectId::MALEDICT));

    s.hero(wd).damage_on(axe, 400, DamageKind::Pure);
    let lich_id = s.view(lich).id;
    s.wait_until(
        secs(5.0),
        "Maledict spread projectile launches toward Lich",
        |s| {
            s.view_of(lich).projectiles.iter().any(|p| {
                p.target == Some(lich_id)
                    && p.inflictor == Some(Inflictor::Ability(AbilityId::MALEDICT))
            })
        },
    );
    let disjointable = s
        .view_of(lich)
        .projectiles
        .iter()
        .find(|p| {
            p.target == Some(lich_id)
                && p.inflictor == Some(Inflictor::Ability(AbilityId::MALEDICT))
        })
        .unwrap()
        .disjointable;
    s.hero(lich)
        .use_item_on("item_blink", blink_dest)
        .until_cast();
    s.advance(secs(1.0));
    assert!(disjointable && s.view(lich).hp >= lich_hp_before);
}

/// S11-15: Harmonizer grants 0% spell lifesteal at 0 CDs and +9% per ability on cooldown (18% at 2).
#[test]
fn harmonizer_spell_lifesteal_scales_per_ability_on_cooldown() {
    let harmonizer = item_by_key("item_harmonizer").expect("item_harmonizer");
    let seed = 1u64;
    let key = master_key_for_neutral(0, HeroId::LICH, seed, 3, harmonizer, None, false);
    let (mut s, [lich, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::FROST_BLAST, 1)
                .learn(AbilityId::FROST_SHIELD, 1)
                .learn(AbilityId::SINISTER_GAZE, 1)
                .item("item_dagon"),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8350, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[lich, axe], secs(30.0));
    s.hero(lich).craft_neutral_item(3, harmonizer, None, false);
    s.hero(lich).set_pools(40, 100);

    // 0 abilities on CD -> 0% spell lifesteal.
    let hp_before_zero = s.view(lich).hp;
    s.hero(lich).face_toward(axe);
    s.hero(lich).use_item_on("item_dagon", axe).until_hit();
    let gain_zero = s.view(lich).hp - hp_before_zero;

    // 2 abilities on CD (Frost Shield + Frost Blast) -> 18% spell lifesteal (~54 HP on 300 post-MR).
    s.hero(lich).refresh().set_pools(40, 100);
    s.hero(lich)
        .cast_on(AbilityId::FROST_SHIELD, lich)
        .until_cast();
    s.hero(lich)
        .cast_on(AbilityId::FROST_BLAST, axe)
        .until_cast();
    assert!(
        s.view(lich)
            .ability_cooldown_remaining(AbilityId::FROST_SHIELD)
            > secs(0.0)
    );
    assert!(
        s.view(lich)
            .ability_cooldown_remaining(AbilityId::FROST_BLAST)
            > secs(0.0)
    );

    s.hero(lich).set_pools(40, 100);
    let hp_before_two = s.view(lich).hp;
    s.hero(lich).use_item_on("item_dagon", axe).until_hit();
    let gain_two = s.view(lich).hp - hp_before_two;
    assert!(
        gain_zero <= 1 && (52..=56).contains(&gain_two),
        "Harmonizer spell lifesteal must be 0% at 0 CDs and 18% (~54) at 2 CDs (got zero={gain_zero}, two={gain_two})"
    );
}

/// S11-16: Harmonizer mana cost reduction ignores 0-cooldown abilities like Voodoo Restoration.
#[test]
fn harmonizer_mana_cost_reduction_ignores_zero_cooldown_abilities() {
    let harmonizer = item_by_key("item_harmonizer").expect("item_harmonizer");
    let seed = 1u64;
    let key = master_key_for_neutral(0, HeroId::WITCH_DOCTOR, seed, 3, harmonizer, None, false);
    let (mut s, [wd, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(3)
                .learn(AbilityId::PARALYZING_CASK, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9500, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[wd, axe], secs(20.0));
    s.hero(wd).craft_neutral_item(3, harmonizer, None, false);

    let cost_before = s.view(wd).ability_mana_cost(AbilityId::PARALYZING_CASK);
    s.hero(wd).learn(AbilityId::VOODOO_RESTORATION, 1);
    assert_eq!(
        s.view(wd).ability_mana_cost(AbilityId::PARALYZING_CASK),
        cost_before
    );
}

/// S11-17: Wild Croaker (`GrownFrog`) does not cast Tendrils of the Deep against a lone hero.
#[test]
fn grown_frog_does_not_cast_tendrils_of_the_deep_against_a_lone_hero() {
    let (mut s, [axe, _lich]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LICH).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.start_game();
    s.set_game_time(20 * 60 + 5);
    let (frog, frog_pos) = s.find_camp_neutral(axe, NeutralKind::GrownFrog);
    s.hero(axe).at(frog_pos).hold();

    let mark = s.checkpoint();
    s.hero(axe).attack(frog);
    s.advance(secs(4.0));
    let tendrils = NeutralAbility::TendrilsOfTheDeep.id();
    assert!(
        s.events_for(axe).since(mark).damaged(axe).any(),
        "wild GrownFrog camp must fight back against lone Axe"
    );
    assert!(
        !s.events_for(axe)
            .since(mark)
            .casts()
            .ability(tendrils)
            .any(),
        "wild GrownFrog must not cast Tendrils of the Deep against a lone hero"
    );
}

/// S11-18: Live enemy Fog-of-War `UnitView::activity` does not unmask disguising Manta illusions.
#[test]
fn live_enemy_view_activity_does_not_unmask_disguising_illusion() {
    let (mut s, [axe, lich]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_manta")
                .item("item_phase_boots"),
            SeatSpec::dire(HeroId::LICH).at(Vec2::from_ints(8400, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, lich], secs(15.0));

    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(secs(0.35));
    s.hero(axe).use_item("item_phase_boots").until_cast();
    s.advance(ms(100));

    let dire_axes: Vec<_> = s
        .view_of(lich)
        .units()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::AXE))
        .collect();
    assert_eq!(dire_axes.len(), 3);
    assert!(
        dire_axes
            .windows(2)
            .all(|pair| pair[0].move_speed == pair[1].move_speed)
    );
    let rates: Vec<(u32, ActivityFlags)> = dire_axes
        .iter()
        .map(|u| (u.activity.rate_bp, u.activity.modifiers))
        .collect();
    assert!(
        rates.windows(2).all(|pair| pair[0] == pair[1]),
        "UnitView::activity must not diverge between real hero and disguising illusions: {rates:?}"
    );
}
