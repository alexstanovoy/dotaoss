//! Pangolier (`npc_dota_hero_pangolier`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, StatusFlags,
    Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, assert_duration_approx, ms, secs};

const FOE_120: Vec2 = Vec2::from_ints(8120, 5000);
const FOE_150: Vec2 = Vec2::from_ints(8150, 5000);
const FOE_250: Vec2 = Vec2::from_ints(8250, 5000);
const FOE_500: Vec2 = Vec2::from_ints(8500, 5000);
const FOE_FAR: Vec2 = Vec2::from_ints(10_000, 5000);

#[test]
fn pangolier_spawn_stats_slots_and_fortune_favors_the_bold_innate() {
    let (mut s, [pango, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_500),
        ])
        .build();
    let st = s.view(pango);
    assert_eq!(st.attributes.strength, Fixed::from_int(20));
    assert_eq!(st.attributes.agility, Fixed::from_int(17));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(16));
    assert_eq!(st.move_speed, Fixed::from_int(300));

    // Roll Up is Shard-only and hidden from bar until Shard is acquired.
    assert_eq!(
        st.ability_bar(),
        vec![
            Ab::SWASHBUCKLE,
            Ab::SHIELD_CRASH,
            Ab::LUCKY_SHOT,
            Ab::GYROSHELL
        ]
    );

    // Fortune Favors the Bold aura debuff applies to nearby enemy and stops under Break.
    s.wait_for_effect(foe, Ef::FORTUNE_FAVORS_THE_BOLD, secs(1.0));
    s.apply_pure_break(pango);
    s.wait_for_effect_end(foe, Ef::FORTUNE_FAVORS_THE_BOLD, secs(2.0));
}

#[test]
fn pangolier_swashbuckle_lands_at_anchor_and_slashes_perpendicular_to_dash() {
    let (mut s, [pango, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(12)
                .learn(Ab::SWASHBUCKLE, 4)
                .learn(Ab::LUCKY_SHOT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(8220, 5380)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    let anchor = ARENA_WEST + Vec2::from_ints(220, 0);
    let foe_pos = s.view(foe).pos;
    let hp_before = s.view(foe).hp;
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, anchor, foe_pos)
        .until_cast();
    s.wait_until(secs(1.0), "Swashbuckle dash lands at anchor", |s| {
        s.view(pango).dist_to(anchor) <= 30.0
    });
    s.advance(secs(0.6));
    assert!(
        hp_before - s.view(foe).hp > 100,
        "Swashbuckle 4 slashes must deal substantial Physical damage"
    );
    assert!(
        s.view(foe).has_effect(Ef::SWASHBUCKLE_SLOW),
        "Swashbuckle must apply slow debuff"
    );
}

#[test]
fn pangolier_lucky_shot_procs_on_attacks_and_ability_damage_and_respects_break_and_bkb() {
    let (mut s, [pango, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::SHIELD_CRASH, 1)
                .learn(Ab::LUCKY_SHOT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_150)
                .level(15)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));
    let base_armor = s.view(foe).armor;

    // Auto-attacks proc Lucky Shot (-8 armor, -140 AS floored at 20).
    for _ in 0..25 {
        s.hero(pango).attack(foe).until_hit();
        if s.view(foe).has_effect(Ef::LUCKY_SHOT) {
            break;
        }
    }
    assert!(s.view(foe).has_effect(Ef::LUCKY_SHOT));
    assert_eq!(base_armor - s.view(foe).armor, Fixed::from_int(8));
    assert_eq!(s.view(foe).attack_speed, 20);

    // L10R talent raises armor reduction to 10; Shield Crash ability damage procs it.
    s.hero(pango)
        .talent("special_bonus_unique_pangolier_luckyshot_armor");
    s.wait_for_effect_end(foe, Ef::LUCKY_SHOT, secs(6.0));
    for _ in 0..25 {
        s.hero(pango).at(ARENA_WEST).refresh().face_toward(foe);
        s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
        s.advance(ms(500));
        if s.view(foe).has_effect(Ef::LUCKY_SHOT) {
            break;
        }
    }
    assert_eq!(
        base_armor - s.view(foe).armor,
        Fixed::from_int(10),
        "L10R talent must increase Lucky Shot armor reduction to 10"
    );

    // Break on Pangolier and BKB on enemy both prevent Lucky Shot procs.
    s.wait_for_effect_end(foe, Ef::LUCKY_SHOT, secs(6.0));
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    for _ in 0..10 {
        s.hero(pango).at(ARENA_WEST).refresh().face_toward(foe);
        s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
        s.advance(ms(500));
    }
    assert!(
        !s.view(foe).has_effect(Ef::LUCKY_SHOT),
        "BKB blocks Lucky Shot"
    );

    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.apply_pure_break(pango);
    for _ in 0..6 {
        s.hero(pango).at(ARENA_WEST).refresh().face_toward(foe);
        s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
        s.advance(ms(450));
    }
    assert!(
        !s.view(foe).has_effect(Ef::LUCKY_SHOT),
        "Break skips Lucky Shot"
    );
}

#[test]
fn pangolier_shield_crash_hop_damage_barrier_and_scepter_slashes() {
    let run = |scepter: bool| {
        let mut spec = SeatSpec::radiant(HeroId::PANGOLIER)
            .at(ARENA_WEST)
            .level(12)
            .learn(Ab::SWASHBUCKLE, 4)
            .learn(Ab::SHIELD_CRASH, 4);
        if scepter {
            spec = spec.scepter();
        }
        let (mut s, [pango, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .facing_each_other()
            .seats([spec, SeatSpec::dire(HeroId::PUDGE).at(FOE_250).level(15)])
            .build();
        s.hero(foe).control(foe, ControlKind::Disarm, secs(5.0));
        let start = s.view(pango).pos;
        let hp0 = s.view(foe).hp;
        s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
        s.advance(secs(0.8));
        assert_ne!(s.view(pango).pos, start, "Shield Crash must hop forward");
        assert!(s.view(pango).has_effect(Ef::SHIELD_CRASH_BUFF));
        assert!(s.view(pango).barrier_total() > 0);
        hp0 - s.view(foe).hp
    };
    let base_dmg = run(false);
    let scep_dmg = run(true);
    assert!(base_dmg > 0);
    assert!(
        scep_dmg > base_dmg,
        "Scepter Shield Crash must deal extra Swashbuckle damage ({scep_dmg} > {base_dmg})"
    );
}

#[test]
fn pangolier_rolling_thunder_dispel_stun_rollup_pause_mr_and_stop() {
    let (mut s, [pango, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .shard(),
            SeatSpec::dire(HeroId::NIGHT_STALKER)
                .at(FOE_250)
                .level(15)
                .learn(Ab::VOID, 4),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    assert_eq!(s.view(pango).ability_level(Ab::ROLLUP), Some(1));

    // Apply Basic-dispellable Void slow before Rolling Thunder (wait out Void mini-stun).
    s.hero(foe).cast_on(Ab::VOID, pango).until_cast();
    s.wait_for_status_end(pango, StatusFlags::STUNNED, secs(1.0));
    assert!(s.view(pango).has_effect(Ef::NIGHT_STALKER_VOID));

    let foe_hp0 = s.view(foe).hp;
    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    assert!(s.view(pango).is_debuff_immune());
    assert!(
        !s.view(pango).has_effect(Ef::NIGHT_STALKER_VOID),
        "Rolling Thunder must Basic Dispel on cast"
    );
    let mr_roll = s.view(pango).magic_resist_bp();

    // Rolling collision damages and stuns foe.
    s.wait_for_effect(foe, Ef::GYROSHELL_STUNNED, secs(2.0));
    assert!(s.view(foe).hp < foe_hp0);

    // Cast Roll Up during Rolling Thunder: pauses duration & does not stack magic resist.
    let rem_before = s
        .view(pango)
        .effect_remaining(Ef::GYROSHELL)
        .expect("Gyroshell buff active");
    s.hero(pango).cast(Ab::ROLLUP).until_cast();
    assert!(s.view(pango).has_effect(Ef::ROLLUP));
    assert_eq!(
        s.view(pango).magic_resist_bp(),
        mr_roll,
        "Roll Up must not stack Rolling Thunder magic resistance"
    );
    s.advance(secs(1.0));

    // Stop Roll Up -> Rolling Thunder resumes with its paused remaining duration preserved!
    s.wait_until(secs(0.5), "ROLLUP_STOP available", |s| {
        s.view(pango).try_ability(Ab::ROLLUP_STOP).is_some()
    });
    s.hero(pango).cast(Ab::ROLLUP_STOP).until_cast();
    assert!(!s.view(pango).has_effect(Ef::ROLLUP));
    let rem_resumed = s
        .view(pango)
        .effect_remaining(Ef::GYROSHELL)
        .expect("Gyroshell resumed after Roll Up");
    assert!(
        rem_resumed + ms(250) >= rem_before,
        "Roll Up must pause Rolling Thunder remaining duration ({rem_resumed:?} vs {rem_before:?})"
    );

    s.wait_until(secs(0.5), "GYROSHELL_STOP available", |s| {
        s.view(pango).try_ability(Ab::GYROSHELL_STOP).is_some()
    });
    s.hero(pango).cast(Ab::GYROSHELL_STOP).until_cast();
    assert!(!s.view(pango).has_effect(Ef::GYROSHELL));
    assert!(!s.view(pango).ability_ready(Ab::GYROSHELL));
}

#[test]
fn pangolier_rolling_thunder_and_reactive_rollup_damage_scaling_and_unlearned_rollup() {
    // 1. Rolling Thunder collision damage scales with +80% attack damage (Divine Rapier +350 -> +280).
    let gyro_collision = |rapier: bool| {
        let mut spec = SeatSpec::radiant(HeroId::PANGOLIER)
            .at(ARENA_WEST)
            .level(6)
            .learn(Ab::GYROSHELL, 1);
        if rapier {
            spec = spec.item(ItemId::RAPIER);
        }
        let (mut s, [pango, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .facing_each_other()
            .seats([spec, SeatSpec::dire(HeroId::PUDGE).at(FOE_120).level(15)])
            .build();
        s.hero(foe).control(foe, ControlKind::Disarm, secs(5.0));
        let mark = s.checkpoint();
        s.hero(pango).cast(Ab::GYROSHELL).until_cast();
        s.wait_for_damage_on(pango, foe, secs(2.0));
        s.events_for(pango)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::GYROSHELL))
            .total()
    };
    assert!(
        gyro_collision(true) > gyro_collision(false) + 150,
        "Rolling Thunder collision damage must scale with attack damage"
    );

    // 2. Reactive Roll Up rolls away from attacker, stuns without damage when Gyroshell unlearned,
    //    and reactive collision damage is independent of attack damage when Gyroshell is learned.
    let mid_open = Vec2::from_ints(9000, 9000);
    let (mut s_un, [pango_un, foe_un]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER).at(mid_open).shard(),
            SeatSpec::dire(HeroId::PUDGE).at(mid_open + Vec2::from_ints(110, 0)),
        ])
        .build();
    let start_x = s_un.view(pango_un).pos.x;
    s_un.hero(pango_un).cast(Ab::ROLLUP).until_cast();
    let mark_un = s_un.checkpoint();
    s_un.hero(foe_un).attack(pango_un).until_hit();
    s_un.wait_for_effect(foe_un, Ef::GYROSHELL_STUNNED, secs(1.5));
    s_un.advance(ms(150));
    assert!(
        s_un.view(pango_un).pos.x < start_x,
        "Roll Up must roll away from attacker (start={start_x:?}, now={:?})",
        s_un.view(pango_un).pos.x
    );
    s_un.events_for(pango_un)
        .since(mark_un)
        .damaged(foe_un)
        .assert_none();

    let reactive_rollup_dmg = |rapier: bool| {
        let mut spec = SeatSpec::radiant(HeroId::PANGOLIER)
            .at(ARENA_WEST)
            .level(6)
            .learn(Ab::GYROSHELL, 1)
            .shard();
        if rapier {
            spec = spec.item(ItemId::RAPIER);
        }
        let (mut s, [pango, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([spec, SeatSpec::dire(HeroId::PUDGE).at(FOE_120).level(15)])
            .build();
        s.hero(pango).cast(Ab::ROLLUP).until_cast();
        let mark = s.checkpoint();
        s.hero(foe).attack(pango).until_hit();
        s.wait_for_damage_on(pango, foe, secs(1.5));
        s.events_for(pango)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::ROLLUP))
            .total()
    };
    assert_eq!(
        reactive_rollup_dmg(true),
        reactive_rollup_dmg(false),
        "Reactive Roll Up collision damage must be independent of attack damage"
    );
}

#[test]
fn pangolier_swashbuckle_cancels_roll_octarine_cdr_rollup_movement_and_hostile_root() {
    // 1. Swashbuckle cancels Rolling Thunder and applies 60% item potency (Desolator corruption).
    let (mut s, [pango, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::SWASHBUCKLE, 1)
                .learn(Ab::GYROSHELL, 1)
                .item(ItemId::DESOLATOR),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(8300, 5000)),
        ])
        .build();
    let armor0 = s.view(foe).armor;
    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    assert!(s.view(pango).has_effect(Ef::GYROSHELL));
    let foe_pos = s.view(foe).pos;
    let at = s.view(pango).pos;
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, at, foe_pos)
        .until_cast();
    assert!(
        !s.view(pango).has_effect(Ef::GYROSHELL),
        "Swashbuckle must cancel Rolling Thunder"
    );
    s.advance(secs(0.6));
    // Desolator (-6 armor) at 60% item potency = -3.6 armor (strictly less reduction than full -6).
    let armor_loss = f64::from((armor0 - s.view(foe).armor).to_f32());
    assert!(
        armor_loss > 3.0 && armor_loss < 4.5,
        "Swashbuckle Desolator must apply 60% item potency (~3.6 armor loss, got {armor_loss:.2})"
    );

    // 2. Octarine Core (20% CDR) reduces Swashbuckle (10->8s), Shield Crash (6->4.8s), Gyroshell (80->64s).
    let (mut s2, [pango2, _]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::SWASHBUCKLE, 4)
                .learn(Ab::SHIELD_CRASH, 4)
                .learn(Ab::GYROSHELL, 3)
                .item(ItemId::OCTARINE_CORE),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();
    let away = ARENA_WEST + Vec2::from_ints(300, 0);
    s2.hero(pango2)
        .cast_vector(Ab::SWASHBUCKLE, away, away + Vec2::from_ints(200, 0))
        .until_cast();
    assert_duration_approx(
        s2.view(pango2).ability_cooldown_remaining(Ab::SWASHBUCKLE),
        secs(8.0),
        ms(150),
        "Octarine Swashbuckle CD",
    );
    s2.advance(secs(1.0));
    s2.hero(pango2).cast(Ab::SHIELD_CRASH).until_cast();
    assert_duration_approx(
        s2.view(pango2).ability_cooldown_remaining(Ab::SHIELD_CRASH),
        secs(4.8),
        ms(150),
        "Octarine Shield Crash CD",
    );
    s2.advance(secs(1.0));
    s2.hero(pango2).cast(Ab::GYROSHELL).until_cast();
    s2.wait_until(secs(0.5), "GYROSHELL_STOP available", |s| {
        s.view(pango2).try_ability(Ab::GYROSHELL_STOP).is_some()
    });
    s2.hero(pango2).cast(Ab::GYROSHELL_STOP).until_cast();
    assert_duration_approx(
        s2.view(pango2).ability_cooldown_remaining(Ab::GYROSHELL),
        secs(64.0),
        secs(1.5),
        "Octarine Gyroshell CD",
    );

    // 3. Roll Up holds still against Move orders, allows Shield Crash and Rolling Thunder;
    //    hostile Root still bars Rolling Thunder.
    let (mut s3, [pango3, foe3]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::SHIELD_CRASH, 4)
                .learn(Ab::GYROSHELL, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();
    s3.hero(pango3).cast(Ab::ROLLUP).until_cast();
    let locked_pos = s3.view(pango3).pos;
    let _ = s3
        .hero(pango3)
        .try_move_to(locked_pos + Vec2::from_ints(400, 0));
    s3.advance(ms(400));
    assert_eq!(s3.view(pango3).pos, locked_pos, "Roll Up is immobile");
    s3.hero(pango3).cast(Ab::SHIELD_CRASH).until_cast();
    s3.advance(secs(0.6));
    s3.hero(pango3).cast(Ab::GYROSHELL).until_cast();
    s3.wait_until(secs(0.5), "GYROSHELL_STOP available", |s| {
        s.view(pango3).try_ability(Ab::GYROSHELL_STOP).is_some()
    });

    s3.hero(pango3).cast(Ab::GYROSHELL_STOP).until_cast();
    s3.hero(pango3).refresh();
    s3.hero(foe3).control(pango3, ControlKind::Root, secs(3.0));
    s3.hero(pango3)
        .try_cast(Ab::GYROSHELL)
        .expect_any_rejected();
}

#[test]
fn pangolier_fortune_reduces_brewmaster_fire_stance_crit_proc_chance() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ModifierSpec;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let crits = |defender: HeroId| -> usize {
        let (mut s, [brew, foe]) = TestServer::builder()
            .arena_defaults()
            .wtf(true)
            .seed(3)
            .master_key([3; 32])
            .seats([
                SeatSpec::radiant(HeroId::BREWMASTER)
                    .at(ARENA_WEST)
                    .level(8)
                    .max_abilities(),
                SeatSpec::dire(defender).at(ARENA_WEST + Vec2::from_ints(170, 0)),
            ])
            .build();
        s.hero(brew).cast(AbilityId::DRUNKEN_BRAWLER);
        s.advance(secs(0.27));
        let storm_as = s.view(brew).attack_speed;
        s.hero(brew).cast(AbilityId::DRUNKEN_BRAWLER);
        s.advance(secs(0.27));
        assert!(s.view(brew).attack_speed > storm_as);
        s.hero(brew).apply_modifier(
            brew,
            ModifierSpec {
                physical_damage: 2500,
                attack_speed: 600,
                ..ModifierSpec::NOMINAL
            },
            secs(40.0),
        );
        s.hero(foe)
            .apply_modifier(
                foe,
                ModifierSpec {
                    max_hp: 40_000,
                    ..ModifierSpec::NOMINAL
                },
                secs(40.0),
            )
            .set_pools(100, 100);
        let mark = s.checkpoint();
        s.hero(brew).attack(foe);
        s.advance(secs(28.0));
        let from = s.view(brew).id;
        let to = s.entity_of(brew, foe).unwrap();
        let attacks: Vec<bool> = s
            .events_for(brew)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    critical,
                    inflictor: None,
                    ..
                } if src == from && target == to => Some(critical),
                _ => None,
            })
            .take(60)
            .collect();
        assert_eq!(attacks.len(), 60);
        attacks.into_iter().filter(|&c| c).count()
    };
    let ordinary = crits(HeroId::AXE);
    let pango = crits(HeroId::PANGOLIER);
    assert!(pango < ordinary, "Axe={ordinary}/60, Pangolier={pango}/60");
}

/// S09-16: Pangolier Shield Crash barrier is a flat 240 at rank 4 regardless of hero count hit.
#[test]
fn pangolier_shield_crash_barrier_does_not_multiply_by_heroes_hit() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [pango, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SHIELD_CRASH, 4)
                .facing(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(225, 0)),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(225, 60)),
        ])
        .build();
    s.hold_and_disarm_all(&[pango, axe, lion], secs(15.0));

    s.hero(pango).cast(AbilityId::SHIELD_CRASH).until_cast();
    s.wait_for_effect(pango, EffectId::SHIELD_CRASH_BUFF, secs(2.0));
    let barrier = s
        .view(pango)
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::SHIELD_CRASH_BUFF))
        .expect("Shield Crash barrier present")
        .maximum;
    assert_eq!(
        barrier, 240,
        "L4 Shield Crash hitting 2 enemy heroes must grant flat 240 barrier, got {barrier}"
    );
}

/// S09-17: Pangolier is disarmed while Rolling Thunder (Gyroshell) is active.
#[test]
fn pangolier_rolling_thunder_disarms_caster() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [pango, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PANGOLIER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::GYROSHELL, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));
    s.hero(pango).hold();

    s.hero(pango).cast(AbilityId::GYROSHELL).until_cast();
    s.wait_for_effect(pango, EffectId::GYROSHELL, secs(2.0));
    assert!(
        s.view(pango).is_disarmed(),
        "Pangolier must be disarmed during Rolling Thunder"
    );
}
