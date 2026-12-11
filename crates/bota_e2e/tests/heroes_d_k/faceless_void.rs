//! Black-box causal end-to-end tests for Faceless Void (`npc_dota_hero_faceless_void`, Dota 7.42a).

use std::time::Duration;

use bota_proto::{
    AbilityId as Ab, DamageKind, DraftedKit, EffectId as Ef, EventKind, Fixed, HeroId, ItemId,
    Order, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, ScenarioBuilder, Seat, SeatHandle, SeatSpec, TestServer,
    arena_east, arena_offset, assert_duration_approx, dist_units,
};

fn fv_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID).level(lvl).skills(skills),
        Seat::dire(foe).east(dx),
    ])
    .passive()
    .build()
}

fn projectile_flight(
    s: &mut TestServer,
    shooter: SeatHandle,
    from: Vec2,
    target: Target,
) -> Duration {
    let shooter_id = s.view(shooter).id;
    s.hero(shooter).at(from);
    let mark = s.checkpoint();
    s.hero(shooter).order(Order::Attack { target });
    s.wait_until(3.s(), "projectile launched", |s| {
        s.events_for(shooter).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::ProjectileLaunched { source: Some(ref src), .. } if **src == shooter_id
            )
        })
    });
    let (missile, t0) = s
        .events_for(shooter)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::ProjectileLaunched {
                missile,
                source: Some(ref src),
                ..
            } if **src == shooter_id => Some((missile, e.time)),
            _ => None,
        })
        .unwrap();
    s.wait_until(3.s(), "projectile ended", |s| {
        s.events_for(shooter).since(mark).all().any(
            |e| matches!(e.kind, EventKind::ProjectileEnded { missile: m, .. } if m == missile),
        )
    });
    s.hero(shooter).stop();
    let t1 = s
        .events_for(shooter)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::ProjectileEnded { missile: m, .. } if m == missile => Some(e.time),
            _ => None,
        })
        .unwrap();
    t1.saturating_sub(t0)
}

#[test]
fn faceless_void_spawn_stats_and_distortion_field_innate() {
    let (mut s, [fv, sniper]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID),
        Seat::dire(HeroId::SNIPER).east(1200),
    ])
    .build();
    let v = s.view(fv);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence
        ),
        (
            Fixed::from_int(20),
            Fixed::from_int(24),
            Fixed::from_int(15)
        )
    );
    assert_eq!(
        (v.max_hp, v.max_mana, v.move_speed),
        (600, 255, Fixed::from_int(300))
    );
    assert_eq!((v.attack_damage_min, v.attack_damage_max), (58, 64));

    // Distortion Field slows enemy ranged attack projectiles within 500u by 40%, disabled by Break.
    s.hero(fv).disarm_self(20.s());
    let fv_target = Target::Unit(s.entity_of(sniper, fv).unwrap());
    let normal_flight = projectile_flight(&mut s, sniper, arena_east(450), fv_target);
    s.hero(fv).break_passives(5.s());
    s.expect_status(fv, StatusFlags::BROKEN);
    let broken_flight = projectile_flight(&mut s, sniper, arena_east(450), fv_target);
    assert!(
        normal_flight > broken_flight,
        "normal={normal_flight:?}, broken={broken_flight:?}"
    );
}

#[test]
fn time_walk_moves_without_backtracking_hp_under_ice_blast() {
    let (mut s, [fv, aa]) = fv_duel(6, &[(Ab::TIME_WALK, 1)], HeroId::ANCIENT_APPARITION, 700);
    s.hero(aa).level(6).skills(&[(Ab::ICE_BLAST, 1)]);

    s.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s.advance(500.ms());
    s.hero(aa)
        .cast(Ab::ICE_BLAST_RELEASE)
        .until_effect(fv, Ef::ICE_BLAST);

    s.hero(fv).damage(200, DamageKind::Pure);
    let hp_before = s.view(fv).hp;
    let aim = arena_east(400);
    s.hero(fv).cast_on(Ab::TIME_WALK, aim).until_cast();
    s.wait_within(fv, aim, 16);
    assert!(
        s.view(fv).hp <= hp_before,
        "Ice Blast prevents HP backtrack"
    );
}

#[test]
fn time_walk_dash_backtrack_scepter_reverse_and_talents() {
    let (mut s, [fv, foe]) = fv_duel(
        20,
        &[(Ab::TIME_WALK, 4), (Ab::TIME_LOCK, 4)],
        HeroId::PUDGE,
        1200,
    );

    let max_hp = s.view(fv).max_hp;
    s.hero(fv).damage(200, DamageKind::Pure);
    assert_eq!(s.view(fv).hp, max_hp - 200);

    let aim = arena_east(700);
    s.hero(fv).cast_on(Ab::TIME_WALK, aim).until_cast();
    let cd_base = s.view(fv).ability_cooldown_remaining(Ab::TIME_WALK);
    s.wait_within(fv, aim, 16);
    assert_eq!(s.view(fv).hp, max_hp, "Time Walk backtracks recent damage");

    // L20L talent reduces Time Walk cooldown by 1s (6s -> 5s).
    s.hero(fv)
        .talent(TalentSlot(4))
        .refresh()
        .cast_on(Ab::TIME_WALK, ARENA_WEST)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        cd_base.saturating_sub(s.view(fv).ability_cooldown_remaining(Ab::TIME_WALK)),
        1.s(),
        0.ms(),
        "L20L reduces Time Walk CD by 1s",
    );

    // Scepter: Time Walk applies Time Lock in 325 AoE on landing and unlocks Reverse Time Walk.
    s.hero(fv).at(ARENA_WEST).scepter().refresh();
    s.hero(foe).at(arena_east(400));
    let dmg = s
        .measure(fv, |s| {
            s.hero(fv)
                .cast_on(Ab::TIME_WALK, arena_east(400))
                .until_effect(fv, Ef::TIME_WALK_REVERSE_READY);
        })
        .damaged(foe)
        .by_ability(Ab::TIME_LOCK)
        .total();
    assert_eq!(dmg, 22, "Scepter landing deals L4 Time Lock Magical damage");

    s.hero(fv).cast(Ab::TIME_WALK_REVERSE).until_cast();
    s.wait_within(fv, ARENA_WEST, 60);
}

#[test]
fn time_dilation_cooldown_slowdown_dot_bkb_and_shard_self_buff() {
    let (mut s, [fv, lina]) = fv_duel(10, &[(Ab::TIME_DILATION, 4)], HeroId::LINA, 300);
    s.hero(fv).shard();
    s.hero(lina)
        .level(6)
        .skills(&[(Ab::DRAGON_SLAVE, 1), (Ab::LIGHT_STRIKE_ARRAY, 1)])
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast()
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(800))
        .until_cast();
    let (fv_ms0, lina_ms0) = (s.view(fv).move_speed, s.view(lina).move_speed);

    let mark = s.checkpoint();
    s.hero(fv)
        .cast(Ab::TIME_DILATION)
        .until_effect(lina, Ef::TIME_DILATION_SLOW);
    let cd_start = s
        .view(lina)
        .ability_cooldown_remaining(Ab::LIGHT_STRIKE_ARRAY);
    s.advance(1.1.s());

    s.expect_damaged_by(fv, mark, lina, Ab::TIME_DILATION);
    assert!(s.view(lina).move_speed < lina_ms0);
    s.expect_effect(fv, Ef::TIME_DILATION_SELFBUFF);
    assert!(s.view(fv).move_speed > fv_ms0);
    // 60% slower CD recovery -> over 1.1s, CD drops by ~0.44s (<= 0.6s), not 1.1s.
    let cd_recovered = cd_start.saturating_sub(
        s.view(lina)
            .ability_cooldown_remaining(Ab::LIGHT_STRIKE_ARRAY),
    );
    assert!(
        cd_recovered <= 600.ms(),
        "recovered {cd_recovered:?} in 1.1s"
    );
}

#[test]
fn time_lock_prng_bash_pierces_bkb_delayed_attack_and_break() {
    let (mut s, [fv, foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(15)
            .learn(Ab::TIME_LOCK, 4)
            .talent(TalentSlot(3)) // L15R: +35 Time Lock Damage
            .item("item_hyperstone"),
        Seat::dire(HeroId::PUDGE).east(120).level(25).passive(),
    ])
    .build();
    s.hero(foe).spell_immune(15.s());

    let mark = s.checkpoint();
    s.hero(fv).attack(foe);
    s.wait_for_effect(foe, Ef::TIME_LOCK_FREEZE, 10.s());
    s.hero(fv).stop();
    assert!(s.view(foe).is_stunned(), "Time Lock bash stun pierces BKB");
    s.advance(0.6.s());
    s.expect_damaged_by(fv, mark, foe, Ab::TIME_LOCK);
    assert!(
        s.events_for(fv)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .count()
            >= 2
    );

    // Break suppresses Time Lock across repeated attacks.
    s.wait_effect_end(foe, Ef::TIME_LOCK_FREEZE);
    s.hero(fv).break_passives(10.s());
    s.expect_status(fv, StatusFlags::BROKEN);
    let mark_b = s.checkpoint();
    s.hero(fv).attack(foe);
    s.wait_until(6.s(), "8 attacks under Break", |s| {
        s.events_for(fv)
            .since(mark_b)
            .damaged(foe)
            .by_attack()
            .count()
            >= 8
    });
    assert_eq!(s.ability_damage_since(fv, mark_b, Ab::TIME_LOCK, foe), 0);
}

#[test]
fn chronosphere_freezes_allies_and_bkb_enemies_hastens_caster_and_talents() {
    let (mut s, [fv, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(25)
            .learn(Ab::CHRONOSPHERE, 3)
            .talent(TalentSlot(5)) // L20R: +80 AS during Chronosphere
            .talent(TalentSlot(6)), // L25L: +125 Chronosphere AoE
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::PUDGE).east(250),
    ])
    .passive()
    .build();
    s.hero(foe).spell_immune(10.s());

    let as_before = s.view(fv).attack_speed;
    s.hero(fv)
        .cast_on(Ab::CHRONOSPHERE, arena_east(150))
        .until_effect(foe, Ef::CHRONOSPHERE_FREEZE);
    assert!(s.view(foe).is_stunned() && s.view(ally).is_stunned() && !s.view(fv).is_stunned());
    s.expect_effect(ally, Ef::CHRONOSPHERE_FREEZE);
    s.expect_effect(fv, Ef::CHRONOSPHERE_SELFBUFF);
    assert!(s.view(fv).move_speed >= Fixed::from_int(1000));
    assert_eq!(s.view(fv).attack_speed - as_before, 80);

    // ResetHero cleans up active Chronosphere domes and releases frozen units.
    s.hero(fv).reset_hero();
    s.wait_effect_end(foe, Ef::CHRONOSPHERE_FREEZE);
    s.expect_no_effect(ally, Ef::CHRONOSPHERE_FREEZE);
}

#[test]
fn faceless_void_l25_backtrack_negates_damage_deterministically() {
    let (mut s, [fv, foe]) = fv_duel(25, &[(Ab::TIME_WALK, 4)], HeroId::PUDGE, 400);
    s.hero(fv).talent(TalentSlot(7)); // L25R: 20% Backtrack
    s.hero(foe).item(ItemId::DAGON_5);

    let mut negated = 0;
    for _ in 0..25 {
        s.hero(fv).refresh();
        s.hero(foe).refresh();
        let hp0 = s.view(fv).hp;
        s.hero(foe).use_item_on(ItemId::DAGON_5, fv).until_cast();
        s.advance(50.ms());
        if s.view(fv).hp == hp0 {
            negated += 1;
        }
    }
    assert!(negated > 0 && negated < 25, "negated={negated}/25");
}

#[test]
fn time_dilation_uses_742a_damage_and_live_cooldowns_and_pauses_in_chronosphere() {
    let (mut s, [fv, lina]) = fv_duel(
        6,
        &[(Ab::TIME_DILATION, 1), (Ab::CHRONOSPHERE, 1)],
        HeroId::LINA,
        300,
    );
    s.hero(lina).level(6).skills(&[(Ab::DRAGON_SLAVE, 1)]);

    // 0 CDs -> 1 base stack (9 raw Magical -> 7 on Lina); then put 1 spell on CD -> increases DoT.
    let dmg_0cd = s
        .measure(fv, |s| {
            s.hero(fv)
                .cast(Ab::TIME_DILATION)
                .until_effect(lina, Ef::TIME_DILATION_SLOW);
            s.advance(1.05.s());
        })
        .damaged(lina)
        .by_ability(Ab::TIME_DILATION)
        .amounts()[0];
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    let dmg_1cd = s
        .measure(fv, |s| s.advance(1.05.s()))
        .damaged(lina)
        .by_ability(Ab::TIME_DILATION)
        .amounts()[0];
    assert!(dmg_1cd > dmg_0cd, "{dmg_0cd} -> {dmg_1cd}");

    // Chronosphere pauses Time Dilation duration while DoT continues ticking.
    let left_before = s
        .view(lina)
        .effect_remaining(Ef::TIME_DILATION_SLOW)
        .unwrap();
    let mark_c = s.checkpoint();
    s.hero(fv)
        .cast_on(Ab::CHRONOSPHERE, arena_east(300))
        .until_effect(lina, Ef::CHRONOSPHERE_FREEZE);
    s.advance(1.2.s());
    let left_during = s
        .view(lina)
        .effect_remaining(Ef::TIME_DILATION_SLOW)
        .unwrap();
    assert!(left_before.saturating_sub(left_during) <= 500.ms());
    s.expect_damaged_by(fv, mark_c, lina, Ab::TIME_DILATION);

    // Basic dispel (Lotus Orb) clears Time Dilation cleanly after Chrono ends.
    s.wait_effect_end(lina, Ef::CHRONOSPHERE_FREEZE);
    s.hero(fv)
        .refresh()
        .cast(Ab::TIME_DILATION)
        .until_effect(lina, Ef::TIME_DILATION_SLOW);
    s.activate_lotus(lina);
    s.expect_no_effect(lina, Ef::TIME_DILATION_SLOW);
}

#[test]
fn time_dilation_shard_bonus_fades_over_its_duration() {
    let (mut s, [fv, _]) = fv_duel(6, &[(Ab::TIME_DILATION, 1)], HeroId::PUDGE, 300);
    s.hero(fv).shard();

    let base_as = s.view(fv).attack_speed;
    s.hero(fv)
        .cast(Ab::TIME_DILATION)
        .until_effect(fv, Ef::TIME_DILATION_SELFBUFF);
    assert_eq!(s.view(fv).attack_speed - base_as, 17);
    s.advance(3.s());
    // At half the six-second duration, the remaining attack speed rounds down.
    assert_eq!(s.view(fv).attack_speed - base_as, 17 / 2);
    s.wait_effect_end(fv, Ef::TIME_DILATION_SELFBUFF);
    assert_eq!(s.view(fv).attack_speed, base_as);
}

#[test]
fn chronosphere_freezes_buildings_spares_distortion_field_and_detects_for_casters_team() {
    let (mut s, [fv, ally_nyx, foe_nyx, enemy_fv]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(6)
            .learn(Ab::CHRONOSPHERE, 1),
        Seat::rad(HeroId::NYX_ASSASSIN)
            .east(120)
            .level(6)
            .learn(Ab::VENDETTA, 1),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(180)
            .level(6)
            .learn(Ab::VENDETTA, 1),
        Seat::dire(HeroId::FACELESS_VOID).east(240),
    ])
    .with_fog()
    .with_spectator()
    .passive()
    .build();

    let tower = s
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .expect("Dire tower")
        .clone();
    s.hero(ally_nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(foe_nyx).cast(Ab::VENDETTA).until_cast();
    assert!(!s.can_see(fv, foe_nyx) && !s.can_see(enemy_fv, ally_nyx));

    s.hero(fv)
        .cast_on(Ab::CHRONOSPHERE, arena_east(180))
        .until_effect(foe_nyx, Ef::CHRONOSPHERE_FREEZE);
    s.advance(50.ms());
    s.expect_effect(ally_nyx, Ef::CHRONOSPHERE_FREEZE);
    s.expect_no_effect(enemy_fv, Ef::CHRONOSPHERE_FREEZE);
    s.expect_no_effect(enemy_fv, Ef::CHRONOSPHERE_SELFBUFF);
    assert!(s.can_see(fv, foe_nyx) && !s.can_see(enemy_fv, ally_nyx));

    // Chronosphere also freezes buildings (Dire tower).
    s.hero(fv)
        .refresh()
        .at(tower.pos - Vec2::from_ints(200, 0))
        .cast_on(Ab::CHRONOSPHERE, tower.pos)
        .until_cast();
    s.advance(100.ms());
    let tv = s.spectator().current().unwrap().unit(tower.id).unwrap();
    assert!(tv.effects.iter().any(|e| e.id == Ef::CHRONOSPHERE_FREEZE));
}

#[test]
fn distortion_field_checks_the_target_and_both_distances() {
    let base = arena_offset(-400, 0);
    let (mut s, [fv, near_ally, far_ally, lina]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID).at(base).passive(),
        Seat::rad(HeroId::SVEN)
            .at(base + Vec2::from_ints(100, 0))
            .passive(),
        Seat::rad(HeroId::PUDGE)
            .at(base + Vec2::from_ints(1350, 0))
            .passive(),
        Seat::dire(HeroId::LINA).at(base + Vec2::from_ints(450, 0)),
    ])
    .build();
    s.hero(lina).root_self(30.s());
    let creep_pos = base + Vec2::from_ints(100, 120);
    let creep = s.spawn_demo_melee_creep(fv, Team::Radiant, creep_pos);
    s.unit(creep)
        .root_self(30.s())
        .disarm_self(30.s())
        .at(creep_pos);

    let id_near = s.entity_of(lina, near_ally).unwrap();
    let id_far = s.entity_of(lina, far_ally).unwrap();
    let id_creep = s
        .require_unit(lina, |u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::CreepMelee
                && u.pos.within(creep_pos, Fixed::from_int(60))
        })
        .id();
    // Equal 350u flight distance: near_ally (<1200u), far_ally (1350u > 1200u), creep (non-hero).
    let slow_t = projectile_flight(
        &mut s,
        lina,
        base + Vec2::from_ints(450, 0),
        Target::Unit(id_near),
    );
    let far_t = projectile_flight(
        &mut s,
        lina,
        base + Vec2::from_ints(1700, 0),
        Target::Unit(id_far),
    );
    let creep_t = projectile_flight(
        &mut s,
        lina,
        base + Vec2::from_ints(450, 120),
        Target::Unit(id_creep),
    );
    assert!(
        slow_t > far_t && slow_t > creep_t,
        "near={slow_t:?}, far={far_t:?}, creep={creep_t:?}"
    );
}

#[test]
fn backtrack_checks_spell_block_and_break_before_rolling() {
    let (mut s, [fv, foe]) = fv_duel(25, &[(Ab::TIME_WALK, 1)], HeroId::SHADOW_DEMON, 400);
    s.hero(fv)
        .talent(TalentSlot(7))
        .item(ItemId::LINKENS_SPHERE);
    s.hero(foe).level(6).item(ItemId::DAGON_5);

    // Linken's Sphere blocks targeted spell before Backtrack rolls.
    let hp0 = s.view(fv).hp;
    s.hero(foe).use_item_on(ItemId::DAGON_5, fv).until_cast();
    s.advance(50.ms());
    assert_eq!(s.view(fv).hp, hp0);
    assert!(!s.view(fv).item_ready(ItemId::LINKENS_SPHERE));

    // Break suppresses Backtrack completely across repeated hits (drop Linken's so refresh won't re-arm it).
    s.hero(fv)
        .drop_item(ItemId::LINKENS_SPHERE, ARENA_WEST)
        .break_passives(10.s());
    s.expect_status(fv, StatusFlags::BROKEN);
    for iter in 0..12 {
        s.hero(fv).set_pools(100, 100);
        s.hero(foe).refresh();
        let before = s.view(fv).hp;
        s.hero(foe).use_item_on(ItemId::DAGON_5, fv).until_cast();
        s.advance(50.ms());
        assert!(
            s.view(fv).hp < before,
            "iter={iter} must not Backtrack under Break"
        );
    }
}

#[test]
fn time_lock_excludes_item_bash_in_normal_mode_and_allows_it_in_ability_draft() {
    // Normal mode: Skull Basher never procs when carrying Time Lock.
    let (mut s, [fv, foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(15)
            .learn(Ab::TIME_LOCK, 4)
            .item(ItemId::SKULL_BASHER)
            .item("item_hyperstone"),
        Seat::dire(HeroId::PUDGE).east(120).level(25).passive(),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(fv).attack(foe);
    s.wait_until(10.s(), "15 attacks in normal mode", |s| {
        s.events_for(fv)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .count()
            >= 15
    });
    assert!(s.view(fv).item_ready(ItemId::SKULL_BASHER));

    // Ability Draft mode: Skull Basher is allowed alongside Time Lock.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::TIME_WALK, Ab::TIME_DILATION, Ab::TIME_LOCK],
            Ab::CHRONOSPHERE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s2, [fv2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .level(15)
                .learn(Ab::TIME_LOCK, 4)
                .item(ItemId::SKULL_BASHER)
                .item("item_hyperstone"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(arena_east(120))
                .level(25)
                .passive(),
        ])
        .build();
    s2.hero(fv2).attack(foe2);
    s2.wait_until(12.s(), "Skull Basher procs in Ability Draft", |s| {
        !s.view(fv2).item_ready(ItemId::SKULL_BASHER)
    });
}

#[test]
fn chronosphere_preserves_target_evasion() {
    let (mut s, [fv, lina, wr]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(6)
            .learn(Ab::CHRONOSPHERE, 1),
        Seat::rad(HeroId::LINA).east(-300),
        Seat::dire(HeroId::WINDRUNNER)
            .east(150)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .passive(),
    ])
    .build();
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    s.hero(fv)
        .cast_on(Ab::CHRONOSPHERE, arena_east(150))
        .until_effect(wr, Ef::CHRONOSPHERE_FREEZE);

    let mark = s.checkpoint();
    s.hero(fv).attack(wr);
    s.hero(lina).attack(wr);
    s.wait_until(3.s(), "attacks miss Windrun inside Chronosphere", |s| {
        s.events_for(fv).since(mark).misses().any()
    });
    assert_eq!(s.attack_damage_since(wr, mark, wr), 0);
}

#[test]
fn time_dilation_advances_the_charge_clock_on_the_same_ticks_as_cooldowns() {
    let (mut s, [fv, sniper]) = fv_duel(10, &[(Ab::TIME_DILATION, 4)], HeroId::SNIPER, 300);
    s.hero(sniper)
        .level(6)
        .skills(&[(Ab::SHRAPNEL, 1), (Ab::ASSASSINATE, 1)]);

    for _ in 0..3 {
        s.hero(sniper)
            .cast_on(Ab::SHRAPNEL, arena_east(300))
            .until_cast();
        s.advance(1.1.s());
    }
    s.hero(sniper).cast_on(Ab::ASSASSINATE, fv).until_cast();
    s.advance(0.6.s());

    s.hero(fv)
        .cast(Ab::TIME_DILATION)
        .until_effect(sniper, Ef::TIME_DILATION_SLOW);
    let shrap0 = s
        .view(sniper)
        .ability_charge_restore_remaining(Ab::SHRAPNEL);
    let ult0 = s.view(sniper).ability_cooldown_remaining(Ab::ASSASSINATE);
    s.advance(1.s());
    let shrap_drop = shrap0.saturating_sub(
        s.view(sniper)
            .ability_charge_restore_remaining(Ab::SHRAPNEL),
    );
    let ult_drop = ult0.saturating_sub(s.view(sniper).ability_cooldown_remaining(Ab::ASSASSINATE));
    assert_eq!(shrap_drop, ult_drop);
    assert!(shrap_drop <= 500.ms());
}

#[test]
fn chronosphere_freezes_owned_courier_and_ward_without_hastening_them() {
    let (mut s, [fv, _]) = fv_duel(6, &[(Ab::CHRONOSPHERE, 1)], HeroId::PUDGE, 1200);
    s.hero(fv)
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, arena_offset(0, 100))
        .until_cast();
    let ward = s.require_unit(fv, |u| u.team == Team::Radiant && u.kind == UnitKind::Ward);
    let courier = s.require_unit(fv, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Courier
    });
    s.unit(courier).at(arena_east(100)).stop();
    // Wait out 3.0s fountain invulnerability linger after teleporting courier out of base.
    s.advance(3.5.s());
    s.unit(courier).at(arena_east(100)).stop();

    s.hero(fv)
        .cast_on(Ab::CHRONOSPHERE, ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    for unit in [ward, courier] {
        s.expect_effect(unit, Ef::CHRONOSPHERE_FREEZE);
        s.expect_no_effect(unit, Ef::CHRONOSPHERE_SELFBUFF);
    }
}

#[test]
fn chronosphere_geometry_is_published_while_the_dome_freezes_units() {
    let (mut s, [fv, axe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID).learn(Ab::CHRONOSPHERE, 1),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    let center = s.view(axe).pos;
    s.hero(fv)
        .cast_on(Ab::CHRONOSPHERE, center)
        .until_effect(axe, Ef::CHRONOSPHERE_FREEZE);
    let rad_v = s.view_of(fv);
    let dire_v = s.view_of(axe);
    let radiant = rad_v
        .ground_zones
        .iter()
        .find(|z| z.ability == Ab::CHRONOSPHERE);
    let dire = dire_v
        .ground_zones
        .iter()
        .find(|z| z.ability == Ab::CHRONOSPHERE);
    assert!(radiant.is_some_and(|z| z.center == center && z.remaining_ticks == 113));
    assert!(dire.is_some_and(|z| z.center == center && z.remaining_ticks == 0));
}

#[test]
fn recasting_time_dilation_leaves_the_first_debuff_active() {
    let (mut s, [fv, foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID).learn(Ab::TIME_DILATION, 1),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let casts = s
        .measure(fv, |s| {
            s.hero(fv)
                .cast(Ab::TIME_DILATION)
                .until_effect(foe, Ef::TIME_DILATION_SLOW)
                .refresh_hero(true, false)
                .cast(Ab::TIME_DILATION)
                .until_cast();
            s.advance(0.15.s());
        })
        .casts()
        .by_seat(fv)
        .ability(Ab::TIME_DILATION)
        .count();
    assert_eq!(casts, 2);
    assert_eq!(s.view(foe).effect_count(Ef::TIME_DILATION_SLOW), 2);
}

#[test]
fn faceless_void_shard_time_dilation_self_buff_pauses_in_chronosphere() {
    let (mut s, [fv, _]) = fv_duel(
        18,
        &[(Ab::TIME_DILATION, 4), (Ab::CHRONOSPHERE, 3)],
        HeroId::AXE,
        200,
    );
    s.hero(fv)
        .shard()
        .cast(Ab::TIME_DILATION)
        .until_effect(fv, Ef::TIME_DILATION_SELFBUFF)
        .cast_on(Ab::CHRONOSPHERE, ARENA_WEST)
        .until_effect(fv, Ef::CHRONOSPHERE_SELFBUFF);
    let left_before = s
        .view(fv)
        .effect_remaining(Ef::TIME_DILATION_SELFBUFF)
        .unwrap();
    s.advance(2.s());
    s.expect_effect(fv, Ef::CHRONOSPHERE_SELFBUFF);
    assert_eq!(
        s.view(fv).effect_remaining(Ef::TIME_DILATION_SELFBUFF),
        Some(left_before)
    );
}

#[test]
fn force_staff_cannot_push_unit_inside_chronosphere() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [fv, lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .at(RIVER + Vec2::from_ints(-100, 0))
            .level(6)
            .learn(Ab::CHRONOSPHERE, 1),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(-250, 0))
            .item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::SVEN).at(RIVER + Vec2::from_ints(100, 0)),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(fv)
        .cast_on(Ab::CHRONOSPHERE, RIVER + Vec2::from_ints(350, 0))
        .until_effect(sven, Ef::CHRONOSPHERE_FREEZE);
    s.expect_no_effect(lion, Ef::CHRONOSPHERE_FREEZE);

    let pos0 = s.view(sven).pos;
    let _ = s.hero(lion).try_use_item_on(ItemId::FORCE_STAFF, sven);
    s.advance(0.7.s());
    assert_eq!(dist_units(s.view(sven).pos, pos0), 0);
}
