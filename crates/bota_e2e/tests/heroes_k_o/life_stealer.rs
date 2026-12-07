//! Lifestealer (`npc_dota_hero_life_stealer`, Dota 7.42a) black-box causal E2E tests.

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, ControlKind, EffectId, Fixed, HeroId, Inflictor, ItemId, RejectReason, StatusFlags,
    TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, ms, secs};

#[test]
fn rage_basic_dispel_debuff_immunity_80_mr_and_movespeed() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::RAGE, 4),
            SeatSpec::dire(HeroId::LICH)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(7)
                .learn(AbilityId::FROST_BLAST, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, foe], secs(15.0));

    // Apply a basic-dispellable slow via Lich Frost Blast.
    s.hero(foe)
        .cast_on(AbilityId::FROST_BLAST, ls)
        .until_effect(ls, EffectId::LICH_FROSTNOVA_SLOW);
    let ms_slowed = s.view(ls).move_speed;

    s.hero(ls)
        .cast(AbilityId::RAGE)
        .until_effect(ls, EffectId::RAGE);
    let v = s.view(ls);
    assert!(
        !v.has_effect(EffectId::LICH_FROSTNOVA_SLOW),
        "Rage basic-dispels slow"
    );
    assert!(v.is_debuff_immune());
    assert_eq!(
        v.magic_resist_bp(),
        8_578,
        "Rage grants +80% MR over base+INT"
    );
    assert!(v.move_speed > ms_slowed + Fixed::from_int(100));
}

#[test]
fn open_wounds_decaying_slow_allied_lifesteal_and_scaling_cast_range() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::OPEN_WOUNDS, 1)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(550, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, foe], secs(20.0));

    // L1 Open Wounds has 300 cast range (at 550u Lifestealer must walk closer to cast);
    // L4 Open Wounds has 600 cast range (casts immediately from 550u without moving).
    s.hero(ls).hold().at(ARENA_WEST);
    s.hero(foe).hold().at(ARENA_WEST + Vec2::from_ints(550, 0));
    let start_pos = s.view(ls).pos;
    s.hero(ls).cast_on(AbilityId::OPEN_WOUNDS, foe);
    s.advance(ms(150));
    assert!(
        s.view(ls).pos.x > start_pos.x,
        "L1 Open Wounds (300 range) must walk toward 550u foe"
    );
    s.hero(ls)
        .hold()
        .at(start_pos)
        .learn(AbilityId::OPEN_WOUNDS, 3);
    let l4_start = s.view(ls).pos;
    s.hero(ls)
        .cast_on(AbilityId::OPEN_WOUNDS, foe)
        .until_effect(foe, EffectId::OPEN_WOUNDS);
    assert!(
        s.view(ls).pos.within(l4_start, Fixed::from_int(30)),
        "L4 Open Wounds (600 range) casts at 550u without walking closer ({:?} vs {:?})",
        s.view(ls).pos,
        l4_start
    );
    assert_eq!(
        s.view(foe).move_speed.to_int(),
        140,
        "starts at -50% off 280"
    );
    s.advance(secs(4.0));
    assert_eq!(
        s.view(foe).move_speed.to_int(),
        224,
        "eases to -20% after 4s"
    );

    // Lifestealer heals for 50% of spell damage dealt to Open Wounds target.
    s.hero(ls).set_pools(30, 100);
    let hp_before = s.view(ls).hp;
    let mark = s.checkpoint();
    s.hero(ls).use_item_on(ItemId::DAGON, foe).until_hit();
    let dealt = s.events_for(ls).since(mark).damaged(foe).total();
    let healed = s.view(ls).hp - hp_before;
    assert!(
        (dealt / 2 - 2..=dealt / 2 + 10).contains(&healed),
        "Open Wounds heals 50% of {dealt} dealt (healed {healed})"
    );
}

#[test]
fn feast_max_hp_damage_lifesteal_permanent_hp_on_kill_and_break() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::FEAST, 4)
                .item(ItemId::DAGON_5),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(140, 0))
                .level(20),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));
    s.hero(ls).set_pools(40, 100);

    // Unbroken attack heals and deals Feast max-HP bonus damage.
    let hp_before = s.view(ls).hp;
    let m1 = s.checkpoint();
    s.hero(ls).attack(foe).until_hit();
    s.hero(ls).stop();
    let feast_hit = s.events_for(ls).since(m1).damaged(foe).by_attack().total();
    assert!(s.view(ls).hp > hp_before + 30, "Feast heals on attack");

    // Break suppresses Feast bonus damage & lifesteal.
    s.apply_silver_edge_break(ls);
    s.hero(ls).set_pools(40, 100);
    let hp_brk = s.view(ls).hp;
    let m2 = s.checkpoint();
    s.hero(ls).attack(foe).until_hit();
    s.hero(ls).stop();
    let broken_hit = s.events_for(ls).since(m2).damaged(foe).by_attack().total();
    assert!(
        broken_hit + 25 < feast_hit,
        "Break suppresses Feast damage ({broken_hit} vs {feast_hit})"
    );
    assert!(
        s.view(ls).hp <= hp_brk + 15,
        "Break suppresses Feast lifesteal"
    );
    s.wait_for_status_end(ls, StatusFlags::BROKEN, secs(6.0));

    // Killing an enemy creep grants permanent +1 max HP.
    let max_hp0 = s.view(ls).max_hp;
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, ARENA_WEST + Vec2::from_ints(120, 0));
    s.hero(ls).use_item_on(ItemId::DAGON_5, creep).until_cast();
    s.wait_for_unit_gone(creep, secs(1.0));
    assert!(s.view(ls).has_effect(EffectId::FEAST));
    assert_eq!(s.view(ls).max_hp, max_hp0 + 1);
}

#[test]
fn ghoul_frenzy_innate_scales_with_hero_level_and_respects_break() {
    let (mut s, [ls, _foe]) =
        TestServer::arena_duel_held(HeroId::LIFE_STEALER, bota_proto::HeroId::PUDGE, 300);
    assert_eq!(s.view(ls).attack_speed, 139, "L1: 120 + 15 AGI + 4");
    s.hero(ls).level(15);
    assert_eq!(s.view(ls).attack_speed, 221, "L15: 120 + 41.6 AGI + 60");
    s.apply_silver_edge_break(ls);
    assert_eq!(
        s.view(ls).attack_speed,
        161,
        "Break suppresses Ghoul Frenzy"
    );
}

#[test]
fn infest_and_consume_creep_scepter_enemy_hero_shard_dot_and_teardown() {
    // 1. Infest regenerates inside, Consume kills creep, bursts 292 Magical, applies Shard Open Wounds + Infest DoT.
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::INFEST, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, foe], secs(20.0));
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, ARENA_WEST + Vec2::from_ints(100, 0));
    s.hero(ls).set_pools(20, 100);
    let normal_regen = s.view(ls).hp_regen;

    s.hero(ls)
        .cast_on(AbilityId::INFEST, creep)
        .until_effect(ls, EffectId::INFEST);
    let hp_in = s.view(ls).hp;
    s.advance(secs(1.0));
    // L3 Infest regenerates an extra 4% max HP/s on top of normal regen.
    let expected_gain = normal_regen.to_int() + s.view(ls).max_hp * 4 / 100;
    assert!(
        (s.view(ls).hp - hp_in - expected_gain).abs() <= 5,
        "Infest regen inside host: gained {} vs expected {expected_gain}",
        s.view(ls).hp - hp_in
    );

    let mark = s.checkpoint();
    s.hero(ls).cast(AbilityId::CONSUME).until_cast();
    s.wait_for_unit_gone(creep, secs(1.0));
    assert!(!s.view(ls).has_effect(EffectId::INFEST));
    assert_eq!(
        s.events_for(ls)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::INFEST))
            .amounts(),
        [292]
    );
    assert!(s.view(foe).has_effect(EffectId::INFEST_DOT));

    // 2. Scepter Infest on enemy hero: 400 cast range, does NOT disarm enemy (7.42a), attacks from inside, auto-exits at 4s.
    let (mut s2, [ls2, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::INFEST, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(20),
        ])
        .build();
    s2.hold_all(&[ls2, foe2]);
    s2.hero(ls2).at(ARENA_WEST);
    s2.hero(foe2).at(ARENA_WEST + Vec2::from_ints(350, 0));
    let ls2_start = s2.view(ls2).pos;
    let foe2_hp0 = s2.view(foe2).hp;
    // Scepter raises Infest cast range to 400 (casts in place on enemy hero at 350u!).
    s2.hero(ls2)
        .cast_on(AbilityId::INFEST, foe2)
        .until_effect(ls2, EffectId::INFEST);
    assert!(
        ls2_start.distance_squared(s2.view(foe2).pos) >= 300 * 300,
        "Scepter Infest cast from >=300u range (vs base 150u)"
    );
    s2.advance(secs(1.5));
    assert!(
        !s2.view(foe2).is_disarmed(),
        "7.42a Scepter Infest does NOT disarm enemy hero"
    );
    assert!(
        s2.view(foe2).hp < foe2_hp0,
        "Scepter Infest attacks from inside"
    );
    s2.wait_for_effect_end(ls2, EffectId::INFEST, secs(3.5));

    // 3. ResetHero cleans all Lifestealer state.
    s2.hero(ls2).reset_hero();
    assert!(!s2.view(ls2).has_effect(EffectId::INFEST));
}

#[test]
fn feast_stacks_survive_respawn_and_clear_on_reset_hero() {
    let (mut s, [ls, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FEAST, 1)
                .item(ItemId::DAGON_5),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let base_hp = s.view(ls).max_hp;
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, ARENA_WEST + Vec2::from_ints(150, 0));
    s.hero(ls).use_item_on(ItemId::DAGON_5, creep).until_cast();
    s.wait_for_unit_gone(creep, secs(1.0));
    assert_eq!(s.view(ls).max_hp, base_hp + 1);

    s.hero(ls).suicide();
    s.hero(ls).respawn();
    assert!(s.view(ls).has_effect(EffectId::FEAST));
    assert_eq!(s.view(ls).max_hp, base_hp + 1);

    s.hero(ls).reset_hero();
    assert!(!s.view(ls).has_effect(EffectId::FEAST));
}

#[test]
fn infest_hides_and_disables_the_passenger_and_scales_the_hosts_health_once() {
    let (mut s, [ls, ally, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::RAGE, 1)
                .learn(AbilityId::INFEST, 3),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    let old_max = s.view(ally).max_hp;
    s.hero(ally).set_pools(50, 100);
    s.hero(ls)
        .cast_on(AbilityId::INFEST, ally)
        .until_effect(ls, EffectId::INFEST);

    let new_max = old_max + 1200;
    assert_eq!(s.view(ally).max_hp, new_max);
    assert!(
        (s.view(ally).hp - new_max / 2).abs() <= 15,
        "Infest scales current HP proportionally with +1200 max HP ({} vs ~{})",
        s.view(ally).hp,
        new_max / 2
    );
    let v = s.view(ls);
    assert!(v.is_out_of_game() && v.is_invulnerable() && v.is_phased());

    // Moving host moves passenger with it; Rage cannot be cast while infesting.
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(250, 0));
    assert_eq!(s.view(ls).pos, s.view(ally).pos);
    s.hero(ls).try_cast(AbilityId::RAGE).expect_any_rejected();
    assert!(!s.view(ls).has_effect(EffectId::RAGE));

    s.hero(ls).cast(AbilityId::CONSUME).until_cast();
    assert!(!s.view(ls).is_out_of_game());
}

fn verify_controlled_infest_host(
    s: &mut TestServer,
    ls: SeatHandle,
    host: UnitHandle,
    foe: SeatHandle,
    bonus_ms_pct: i32,
    expected_max_hp: i32,
) {
    let ls_ms = s.view(ls).move_speed;
    let expected_speed = ls_ms.mul_ratio(100 + bonus_ms_pct, 100);
    // Check Lifestealer cannot steer host before Infest.
    let pre_dir = s.unit_view(host).pos + Vec2::from_ints(600, 0);
    s.unit(host)
        .try_order(bota_proto::Order::MoveDirection { toward: pre_dir })
        .expect_rejected(RejectReason::NotYourUnit);

    s.hero(ls)
        .cast_on(AbilityId::INFEST, host)
        .until_effect(ls, EffectId::INFEST);
    let hv = s.unit_view(host);
    assert_eq!(hv.team, Team::Radiant);
    assert!(
        hv.move_speed >= expected_speed - Fixed::from_int(1),
        "host MS {:?} must be at least expected {:?} (may include Kobold Foreman aura)",
        hv.move_speed,
        expected_speed
    );
    assert_eq!(hv.max_hp, expected_max_hp);

    let start = hv.pos;
    let move_goal = start + Vec2::from_ints(0, 300);
    s.unit(host).move_to(move_goal);
    s.wait_until(secs(1.5), "Infest lets Lifestealer steer creep host", |s| {
        s.unit_view(host).pos.distance_squared(start) >= 25 * 25
    });
    let foe_id = s.entity_of(ls, foe).unwrap();
    s.unit(host)
        .try_order(bota_proto::Order::Attack {
            target: bota_proto::Target::Unit(foe_id),
        })
        .expect_accepted();
}

#[test]
fn infest_automatically_controls_an_enemy_creep_until_consume() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::INFEST, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
        ])
        .build();
    let host = s.spawn_wave_creep_at(ls, true, ARENA_WEST + Vec2::from_ints(100, 0));
    verify_controlled_infest_host(&mut s, ls, host, foe, 15, 950);

    s.hero(ls).cast(AbilityId::CONSUME).until_cast();
    s.wait_for_unit_gone(host, secs(1.0));
    assert!(!s.view(ls).has_effect(EffectId::INFEST));
}

#[test]
fn infest_automatically_controls_a_neutral_creep_and_restores_it_on_reset() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::INFEST, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
        ])
        .build();
    let (_host_spec, pos) = s.spawn_camp_neutral(ls, NeutralKind::Kobold);
    s.hero(ls).hold().at(pos + Vec2::from_ints(120, 0));
    s.hero(foe).hold().at(pos + Vec2::from_ints(500, 0));
    let host_ls = s.require_unit(ls, |u| {
        u.neutral_creep == Some(NeutralKind::Kobold.id()) && u.pos.within(pos, Fixed::from_int(80))
    });
    verify_controlled_infest_host(&mut s, ls, host_ls, foe, 15, 680);

    s.hero(ls).reset_hero();
    let restored = s.unit_view(host_ls);
    assert_eq!(restored.team, Team::Neutral);
    assert!(restored.move_speed >= Fixed::from_int(290));
    assert!(restored.try_ability(AbilityId::CONSUME).is_none());
}

#[test]
fn losing_infest_restores_the_living_host_without_consuming_it() {
    // Rubick steals Infest from Lifestealer, infests an enemy creep, then loses Infest when
    // Spell Steal expires -> exits cleanly and restores the living host without consuming it.
    let (mut s, [rubick, ls, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SPELL_STEAL, 1),
            SeatSpec::dire(HeroId::LIFE_STEALER)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(6)
                .learn(AbilityId::INFEST, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[rubick, ls, foe], secs(240.0));
    s.hero(ls)
        .cast_on(AbilityId::INFEST, foe)
        .until_effect(ls, EffectId::INFEST);
    s.hero(ls).cast(AbilityId::CONSUME).until_cast();
    s.hero(rubick)
        .cast_on(AbilityId::SPELL_STEAL, ls)
        .until_cast();
    s.wait_until(secs(2.0), "Rubick steals Infest", |s| {
        s.view(rubick).ability_level(AbilityId::INFEST) == Some(1)
    });

    // Wait until ~5s before L1 Spell Steal (180s) expires, then infest host so it stays alive across expiry.
    s.advance(secs(175.0));
    let host = s.spawn_wave_creep_at(rubick, true, ARENA_WEST + Vec2::from_ints(100, 0));
    s.hero(rubick)
        .cast_on(AbilityId::INFEST, host)
        .until_effect(rubick, EffectId::INFEST);
    assert_eq!(s.unit_view(host).team, Team::Radiant);
    assert_eq!(s.unit_view(host).max_hp, 950);

    s.wait_until(
        secs(15.0),
        "Spell Steal expires and Rubick loses Infest",
        |s| s.view(rubick).ability_level(AbilityId::INFEST).is_none(),
    );
    assert!(!s.view(rubick).is_out_of_game());
    let restored = s.unit_view(host);
    assert_eq!(restored.team, Team::Dire);
    assert_eq!(restored.max_hp, 550);
    assert_eq!(restored.move_speed, Fixed::from_int(325));
}

#[test]
fn infested_allied_lane_creep_steers_drains_and_can_cast_consume() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::INFEST, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[foe], secs(20.0));
    let host = s.spawn_wave_creep_at(ls, false, ARENA_WEST + Vec2::from_ints(100, 0));
    verify_controlled_infest_host(&mut s, ls, host, foe, 15, 950);
    s.unit(host).hold();

    // Acquiring Boots while inside raises host speed proportionally to Lifestealer's new MS * 1.15.
    let ms_before_boots = s.unit_view(host).move_speed;
    s.hero(ls).item(ItemId::BOOTS);
    s.advance(ms(100));
    let expected_boots = s.view(ls).move_speed.mul_ratio(115, 100);
    assert!(s.unit_view(host).move_speed > ms_before_boots + Fixed::from_int(45));
    assert!((s.unit_view(host).move_speed.raw - expected_boots.raw).abs() <= 256);

    // Allied creep drains 1.5% of 950 max HP per second (15 reported damage on 1st beat).
    let mark = s.checkpoint();
    s.wait_until(secs(1.5), "allied Infest creep drain beat", |s| {
        s.events_for(ls).since(mark).damaged_unit(host.id()).any()
    });
    assert_eq!(
        s.events_for(ls)
            .since(mark)
            .damaged_unit(host.id())
            .amounts()[0],
        15
    );

    // Host itself carries Consume and can cast it directly (Consume kills host on the same tick)!
    s.unit(host).cast(AbilityId::CONSUME);
    s.wait_for_unit_gone(host, secs(1.0));
    assert!(!s.view(ls).has_effect(EffectId::INFEST));
}

#[test]
fn infest_takes_an_already_owned_allied_creep_then_restores_its_player() {
    let (mut s, [ls, chen, foe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::INFEST, 2),
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST - Vec2::from_ints(140, 0))
                .level(7)
                .learn(AbilityId::HOLY_PERSUASION, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    let (_host_spec, pos) = s.spawn_camp_neutral(ls, NeutralKind::Kobold);
    s.hero(ls).hold().at(pos + Vec2::from_ints(120, 0));
    s.hero(chen).hold().at(pos + Vec2::from_ints(180, 0));
    s.hero(foe).hold().at(pos + Vec2::from_ints(600, 0));
    let host_ls = s.require_unit(ls, |u| {
        u.neutral_creep == Some(NeutralKind::Kobold.id()) && u.pos.within(pos, Fixed::from_int(80))
    });
    let host_chen = s.require_unit(chen, |u| {
        u.neutral_creep == Some(NeutralKind::Kobold.id()) && u.pos.within(pos, Fixed::from_int(80))
    });

    // Chen converts Kobold via Holy Persuasion.
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, host_chen)
        .until_cast();
    let chen_base_hp = s.unit_view(host_chen).max_hp;
    let chen_base_ms = s.unit_view(host_chen).move_speed;
    let move_ord = bota_proto::Order::MoveDirection { toward: pos };
    s.unit(host_chen).try_order(move_ord).expect_accepted();

    // Lifestealer Infests Chen's creep -> takes control (+800 HP, +20% MS); Chen loses control.
    verify_controlled_infest_host(&mut s, ls, host_ls, foe, 20, chen_base_hp + 800);
    s.unit(host_chen)
        .try_order(move_ord)
        .expect_rejected(RejectReason::NotYourUnit);

    // ResetHero restores Kobold to Chen with Chen's stats (309 base MS, or 346 under Foreman aura).
    s.hero(ls).reset_hero();
    s.unit(host_chen).try_order(move_ord).expect_accepted();
    let restored_ms = s.unit_view(host_chen).move_speed;
    assert!(
        restored_ms >= Fixed::from_int(309) && restored_ms <= chen_base_ms,
        "restored Chen Kobold MS {restored_ms:?} expected in [309, {chen_base_ms:?}]"
    );
    assert_eq!(s.unit_view(host_chen).max_hp, chen_base_hp);
}

#[test]
fn infest_controls_ordinary_summons_but_does_not_take_the_allied_golems_player() {
    // 1. Ordinary summon (Lycan Wolf) transfers control to Lifestealer.
    let (mut s, [ls, lycan, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::INFEST, 1),
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST + Vec2::from_ints(100, 0))
                .level(1)
                .learn(AbilityId::SUMMON_WOLVES, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    let wolf_id = s
        .view(lycan)
        .allied_summons_by(Inflictor::Ability(AbilityId::SUMMON_WOLVES))
        .next()
        .expect("wolf summoned")
        .id;
    let wolf = s.unit_handle(ls, wolf_id);
    let wolf_hp = s.unit_view(wolf).max_hp;
    verify_controlled_infest_host(&mut s, ls, wolf, foe, 15, wolf_hp + 400);

    // 2. Allied Warlock Golem (creep-hero) keeps Warlock's control and does NOT drain or die on Consume.
    let (mut g, [ls2, warlock, _foe2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::INFEST, 1),
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(ARENA_WEST - Vec2::from_ints(300, 0))
                .level(6)
                .learn(AbilityId::CHAOTIC_OFFERING, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    g.hero(warlock)
        .cast_on(
            AbilityId::CHAOTIC_OFFERING,
            ARENA_WEST + Vec2::from_ints(100, 0),
        )
        .until_cast();
    g.wait_until(secs(1.5), "allied Warlock golem spawns", |g| {
        g.view(warlock)
            .allied_summons_by(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING))
            .next()
            .is_some()
    });
    let golem_id = g
        .view(warlock)
        .allied_summons_by(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING))
        .next()
        .expect("golem")
        .id;
    let golem_ls = g.unit_handle(ls2, golem_id);
    let golem_wl = g.unit_handle(warlock, golem_id);
    g.hero(ls2)
        .cast_on(AbilityId::INFEST, golem_ls)
        .until_effect(ls2, EffectId::INFEST);
    let mv = bota_proto::Order::MoveDirection { toward: ARENA_WEST };
    g.unit(golem_ls)
        .try_order(mv)
        .expect_rejected(RejectReason::NotYourUnit);
    g.unit(golem_wl).try_order(mv).expect_accepted();
    assert_eq!(g.unit_view(golem_wl).max_hp, 1900);
    assert_eq!(g.unit_view(golem_wl).move_speed, Fixed::from_int(368));
    g.advance(secs(1.0));
    assert_eq!(
        g.unit_view(golem_wl).hp,
        1900,
        "creep-hero host does not drain"
    );
    g.hero(ls2).cast(AbilityId::CONSUME).until_cast();
    assert_eq!(g.unit_view(golem_wl).max_hp, 1500);
    assert_eq!(g.unit_view(golem_wl).move_speed, Fixed::from_int(320));
}

#[test]
fn spirit_bear_uses_hero_eligibility_and_never_transfers_its_owner() {
    for side in [Team::Radiant, Team::Dire] {
        let (mut s, [ls, druid, _foe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LIFE_STEALER)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::INFEST, 1),
                SeatSpec::new(side, HeroId::LONE_DRUID)
                    .at(ARENA_WEST - Vec2::from_ints(300, 0))
                    .level(1),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
            ])
            .build();
        s.hero(druid).cast(AbilityId::SPIRIT_BEAR).until_cast();
        let bear_ld = s.require_unit(druid, |u| u.kind == UnitKind::CreepHero);
        s.unit(bear_ld)
            .hold()
            .at(ARENA_WEST + Vec2::from_ints(100, 0));
        let bear_ls = s.unit_handle(ls, bear_ld.id());

        if side == Team::Dire {
            s.hero(ls).cast_on(AbilityId::INFEST, bear_ls);
            s.advance(ms(300));
            assert!(
                !s.view(ls).has_effect(EffectId::INFEST),
                "enemy Spirit Bear requires Scepter"
            );
            s.hero(ls).scepter();
        }
        s.hero(ls)
            .cast_on(AbilityId::INFEST, bear_ls)
            .until_effect(ls, EffectId::INFEST);
        let mv = bota_proto::Order::MoveDirection { toward: ARENA_WEST };
        s.unit(bear_ls)
            .try_order(mv)
            .expect_rejected(RejectReason::NotYourUnit);
        s.unit(bear_ld).try_order(mv).expect_accepted();
        let bv = s.unit_view(bear_ld);
        if side == Team::Radiant {
            assert_eq!(bv.max_hp, 1900);
            assert_eq!(bv.move_speed, Fixed::from_ratio(713, 2));
        } else {
            assert_eq!(bv.max_hp, 1500);
            assert_eq!(bv.move_speed, Fixed::from_int(310));
        }
        s.hero(ls).cast(AbilityId::CONSUME).until_cast();
        assert!(s.try_unit_view(bear_ld).is_some());
    }
}

#[test]
fn scepter_enables_infest_on_an_enemy_warlock_golem_without_control() {
    let (mut s, [ls, warlock]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::INFEST, 1),
            SeatSpec::dire(HeroId::WARLOCK)
                .at(ARENA_WEST - Vec2::from_ints(300, 0))
                .level(6)
                .learn(AbilityId::CHAOTIC_OFFERING, 1),
        ])
        .build();
    s.hero(warlock)
        .cast_on(
            AbilityId::CHAOTIC_OFFERING,
            ARENA_WEST + Vec2::from_ints(100, 0),
        )
        .until_cast();
    s.wait_until(secs(1.5), "enemy Warlock golem spawns", |s| {
        s.view(warlock)
            .allied_summons_by(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING))
            .next()
            .is_some()
    });
    let golem_id = s
        .view(warlock)
        .allied_summons_by(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING))
        .next()
        .expect("enemy golem")
        .id;
    s.wait_for_status_end(ls, StatusFlags::STUNNED, secs(2.0));
    let golem_ls = s.unit_handle(ls, golem_id);
    s.hero(ls).cast_on(AbilityId::INFEST, golem_ls);
    s.advance(ms(300));
    assert!(
        !s.view(ls).has_effect(EffectId::INFEST),
        "enemy Warlock Golem requires Scepter"
    );

    s.hero(ls).scepter();
    s.hero(ls)
        .cast_on(AbilityId::INFEST, golem_ls)
        .until_effect(ls, EffectId::INFEST);
    let gv = s.unit_view(golem_ls);
    assert_eq!(gv.team, Team::Dire);
    assert_eq!(gv.max_hp, 1500);
    assert_eq!(gv.move_speed, Fixed::from_int(320));
}

#[test]
fn helm_dominated_hosts_follow_hero_eligibility_and_keep_the_dominators_control() {
    for side in [Team::Radiant, Team::Dire] {
        let (mut s, [ls, dom, _foe]) = TestServer::builder()
            .arena_defaults()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::LIFE_STEALER)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::INFEST, 1),
                SeatSpec::new(side, HeroId::WARLOCK)
                    .at(ARENA_WEST - Vec2::from_ints(150, 0))
                    .item("item_helm_of_the_dominator"),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
            ])
            .build();
        let (_host_spec, pos) = s.spawn_camp_neutral(ls, NeutralKind::Kobold);
        s.hero(ls).hold().at(pos + Vec2::from_ints(120, 0));
        s.hero(dom).hold().at(pos + Vec2::from_ints(180, 0));
        let host_ls = s.require_unit(ls, |u| {
            u.neutral_creep == Some(NeutralKind::Kobold.id())
                && u.pos.within(pos, Fixed::from_int(80))
        });
        let host_dom = s.require_unit(dom, |u| {
            u.neutral_creep == Some(NeutralKind::Kobold.id())
                && u.pos.within(pos, Fixed::from_int(80))
        });

        s.hero(dom)
            .use_item_on("item_helm_of_the_dominator", host_dom)
            .until_completed();
        assert_eq!(s.unit_view(host_dom).team, side);

        if side == Team::Dire {
            s.hero(ls).cast_on(AbilityId::INFEST, host_ls);
            s.advance(ms(300));
            assert!(
                !s.view(ls).has_effect(EffectId::INFEST),
                "enemy dominated creep requires Scepter"
            );
            s.hero(ls).scepter();
        }
        s.hero(ls)
            .cast_on(AbilityId::INFEST, host_ls)
            .until_effect(ls, EffectId::INFEST);
        let mv = bota_proto::Order::MoveDirection { toward: pos };
        s.unit(host_ls)
            .try_order(mv)
            .expect_rejected(RejectReason::NotYourUnit);
        s.unit(host_dom).try_order(mv).expect_accepted();
        let hv = s.unit_view(host_dom);
        if side == Team::Radiant {
            assert_eq!(hv.max_hp, 1400);
            assert!(
                hv.move_speed >= Fixed::from_ratio(851, 2),
                "Infested dominated Kobold MS {:?} must be >= 425.5 (may include Kobold Foreman aura)",
                hv.move_speed
            );
        } else {
            assert_eq!(hv.max_hp, 1000);
            assert!(
                hv.move_speed >= Fixed::from_int(370),
                "Enemy dominated Kobold MS {:?} must be >= 370 (may include Kobold Foreman aura)",
                hv.move_speed
            );
        }
        s.hero(ls).cast(AbilityId::CONSUME).until_cast();
        assert!(s.try_unit_view(host_dom).is_some());
    }
}

#[test]
fn scepter_infest_is_absorbed_by_echo_shell() {
    let (mut s, [ls, reflector]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::INFEST, 3)
                .scepter()
                .item(ItemId::LOTUS_ORB),
            SeatSpec::dire(HeroId::LIFE_STEALER)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(18)
                .learn(AbilityId::INFEST, 3)
                .scepter()
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s.hero(ls)
        .use_item_on(ItemId::LOTUS_ORB, ls)
        .until_completed();
    s.hero(reflector)
        .use_item_on(ItemId::LOTUS_ORB, reflector)
        .until_completed();

    s.hero(ls)
        .cast_on(AbilityId::INFEST, reflector)
        .until_cast();
    s.advance(ms(300));
    assert!(!s.view(ls).has_effect(EffectId::INFEST));
    assert!(!s.view(reflector).has_effect(EffectId::INFEST));
}

#[test]
fn consume_tracks_infest_levels_without_costing_points() {
    let (mut s, [ls, ally, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    s.hold_all(&[ls, ally, _foe]);
    assert_eq!(s.view(ls).ability_level(AbilityId::CONSUME), None);
    for level in 1..=3u8 {
        s.hero(ls).learn_ability_order(AbilityId::INFEST);
        s.hero(ls)
            .cast_on(AbilityId::INFEST, ally)
            .until_effect(ls, EffectId::INFEST);
        assert_eq!(s.view(ls).ability_level(AbilityId::CONSUME), Some(level));
        assert_eq!(
            s.view(ls).ability(AbilityId::CONSUME).learnable,
            Some(false)
        );
        s.hero(ls).cast(AbilityId::CONSUME).until_cast();
        s.hero(ls).refresh();
    }
}

#[test]
fn feast_uses_the_allied_creep_deny_threshold_and_excludes_roshan() {
    let (mut s, [ls, _foe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .at_game_time(1)
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::FEAST, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let creep = s.spawn_demo_melee_creep(ls, Team::Radiant, ARENA_WEST + Vec2::from_ints(100, 0));
    let creep_max = s.unit_view(creep).max_hp;
    // Above 50% HP (~60%): attacking allied creep does not damage (follows instead of denying).
    s.hero(ls).damage_on(
        creep,
        (creep_max * 40 / 100) as u16,
        bota_proto::DamageKind::Pure,
    );
    let m0 = s.checkpoint();
    s.hero(ls).attack(creep);
    s.advance(secs(1.0));
    s.events_for(ls)
        .since(m0)
        .damaged_unit(creep.id())
        .assert_none();

    // Below 50% HP (~35%): deny attack lands with NO Feast bonus damage (Feast heals half on deny only).
    s.hero(ls).damage_on(
        creep,
        (creep_max * 25 / 100) as u16,
        bota_proto::DamageKind::Pure,
    );
    let m1 = s.checkpoint();
    s.hero(ls).attack(creep).until_hit();
    s.hero(ls).stop();
    let deny_dmg = s
        .events_for(ls)
        .since(m1)
        .damaged_unit(creep.id())
        .by_attack()
        .total();
    assert!(
        deny_dmg < s.view(ls).attack_damage_max + 5,
        "Feast adds no bonus dmg to ally creep"
    );

    // Roshan: Feast adds no lifesteal or bonus damage.
    let rosh_pos = s
        .spectator()
        .current()
        .expect("spectator view")
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan on map")
        .pos;
    // Step 80u toward map center (8000, 8000) so Lifestealer lands inside the open mouth of Roshan's pit.
    let dx = if rosh_pos.x.to_int() < 8000 { 80 } else { -80 };
    let dy = if rosh_pos.y.to_int() < 8000 { 80 } else { -80 };
    s.hero(ls).hold().at(rosh_pos + Vec2::from_ints(dx, dy));
    let roshan = s.require_unit(ls, |u| u.kind == UnitKind::Roshan);
    s.hero(ls).set_pools(40, 100);
    let hp_before = s.view(ls).hp;
    let rm = s.checkpoint();
    s.hero(ls).attack(roshan).until_hit();
    s.hero(ls).stop();
    let rosh_dmg = s
        .events_for(ls)
        .since(rm)
        .damaged_unit(roshan.id())
        .by_attack()
        .total();
    assert!(
        rosh_dmg <= s.view(ls).attack_damage_max,
        "Feast adds no max-HP damage to Roshan"
    );
    assert!(
        s.view(ls).hp <= hp_before + 15,
        "Feast does not lifesteal off Roshan"
    );
}

#[test]
fn open_wounds_resumes_after_immunity_and_does_not_heal_reflected_damage() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::OPEN_WOUNDS, 4)
                .talent(TalentSlot(2))
                .item("item_blade_mail")
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item(ItemId::DAGON),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, foe], secs(20.0));
    s.hero(foe).spell_immune(secs(2.0));
    s.hero(ls)
        .cast_on(AbilityId::OPEN_WOUNDS, foe)
        .until_effect(foe, EffectId::OPEN_WOUNDS);

    // No heal while target is debuff immune.
    s.hero(ls).set_pools(30, 100);
    let hp_bkb = s.view(ls).hp;
    s.hero(ls).use_item_on(ItemId::DAGON, foe).until_hit();
    assert!(
        s.view(ls).hp <= hp_bkb + 5,
        "no Open Wounds heal through debuff immunity"
    );

    // Once immunity ends: reflected Blade Mail damage does NOT heal Lifestealer.
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(3.0));
    s.hero(ls).use_item("item_blade_mail").until_completed();
    s.hero(ls).set_pools(50, 100);
    let hp_pre_refl = s.view(ls).hp;
    let rm = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, ls).until_hit();
    assert!(
        s.events_for(ls).since(rm).damaged(foe).any(),
        "Blade Mail reflected to foe"
    );
    assert!(
        s.view(ls).hp < hp_pre_refl,
        "reflected damage must not heal via Open Wounds"
    );

    // Non-reflected spell damage DOES heal 50% once immunity ended.
    s.hero(ls).refresh();
    s.hero(ls).set_pools(30, 100);
    let hp_norm = s.view(ls).hp;
    let nm = s.checkpoint();
    s.hero(ls).use_item_on(ItemId::DAGON, foe).until_hit();
    let dealt = s.events_for(ls).since(nm).damaged(foe).total();
    assert!(s.view(ls).hp - hp_norm >= dealt / 2 - 3);
}

#[test]
fn infest_shard_burn_ticks_only_after_debuff_immunity_ends() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::INFEST, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, foe], secs(15.0));
    let host = s.spawn_demo_neutral_at(
        ls,
        NeutralKind::EnragedWildkin,
        ARENA_WEST + Vec2::from_ints(100, 0),
    );
    s.hero(foe).spell_immune(secs(1.5));

    s.hero(ls)
        .cast_on(AbilityId::INFEST, host)
        .until_effect(ls, EffectId::INFEST);
    s.hero(ls).cast(AbilityId::CONSUME).until_cast();
    s.wait_for_unit_gone(host, secs(1.0));
    assert!(s.view(foe).has_effect(EffectId::INFEST_DOT));

    let dot_mark = s.checkpoint();
    s.advance(secs(1.0));
    s.events_for(ls)
        .since(dot_mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::INFEST))
        .assert_none();

    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(1.0));
    let post_bkb = s.checkpoint();
    s.advance(secs(1.1));
    assert!(
        s.events_for(ls)
            .since(post_bkb)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::INFEST))
            .total()
            > 50
    );
}

#[test]
fn feast_heals_at_half_strength_when_an_allied_creep_is_denied() {
    let (mut s, [ls, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::FEAST, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1000, 0)),
        ])
        .build();
    let creep = s.spawn_demo_melee_creep(ls, Team::Radiant, ARENA_WEST + Vec2::from_ints(100, 0));
    let creep_max = s.unit_view(creep).max_hp;
    s.hero(ls)
        .damage_on(creep, (creep_max - 10) as u16, bota_proto::DamageKind::Pure);
    s.hero(ls).set_pools(40, 100);
    let hp0 = s.view(ls).hp;

    s.hero(ls).attack(creep).until_hit();
    s.wait_for_unit_gone(creep, secs(2.0));
    let expected = creep_max * 325 / 20_000;
    let gained = s.view(ls).hp - hp0;
    assert!(
        (expected..=expected + 5).contains(&gained),
        "deny Feast heal: gained {gained}, expected ~{expected}"
    );
}

#[test]
fn open_wounds_starts_at_its_first_slow_step_through_status_resistance() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::OPEN_WOUNDS, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.set_status_resist(foe, 5000, secs(20.0));
    s.hero(ls)
        .cast_on(AbilityId::OPEN_WOUNDS, foe)
        .until_effect(foe, EffectId::OPEN_WOUNDS);
    // Shortened by 50% SR, yet still begins at -50% (140 MS off Pudge's 280).
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(140));
}

#[test]
fn open_wounds_eases_its_slow_one_listed_step_each_second() {
    let (mut s, [ls, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::OPEN_WOUNDS, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.hero(ls)
        .cast_on(AbilityId::OPEN_WOUNDS, foe)
        .until_effect(foe, EffectId::OPEN_WOUNDS);

    let mut speeds = Vec::new();
    for _ in 0..7 {
        s.advance(ms(100));
        speeds.push(s.view(foe).move_speed.to_int());
        s.advance(ms(900));
    }
    // Pudge base 280 * (100 - step)% for steps [50, 50, 40, 30, 20, 10, 10].
    assert_eq!(speeds, [140, 140, 168, 196, 224, 252, 252]);
    s.advance(ms(100));
    assert!(!s.view(foe).has_effect(EffectId::OPEN_WOUNDS));
}

#[test]
fn feast_adds_its_max_hp_damage_to_an_ordinary_swing() {
    let swing = |ranks: u8| -> i32 {
        let mut spec = SeatSpec::radiant(HeroId::LIFE_STEALER)
            .at(ARENA_WEST)
            .level(10);
        if ranks > 0 {
            spec = spec.learn(AbilityId::FEAST, ranks);
        }
        let (mut s, [ls, foe]) = TestServer::builder()
            .arena_defaults()
            .seed(11)
            .facing_each_other()
            .seats([
                spec,
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(140, 0)),
            ])
            .build();
        s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
        let mark = s.checkpoint();
        s.hero(ls).attack(foe).until_hit();
        s.events_for(ls)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .total()
    };
    let plain = swing(0);
    let feasting = swing(4);
    assert!(
        feasting > plain + 10,
        "Feast adds max-HP damage to ordinary swing ({plain} -> {feasting})"
    );
}

#[test]
fn lifestealer_shard_applies_open_wounds_on_exit_from_an_allied_hero() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn leave_allied_hero_with_shard() -> (TestServer, [SeatHandle; 3]) {
        let (mut s, [ls, sven, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LIFE_STEALER)
                    .at(ARENA_WEST)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(100, 0)),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            ])
            .build();
        s.hold_and_disarm_all(&[ls, sven, axe], secs(15.0));
        assert!(
            s.player(ls).upgrades.is_some_and(|u| u.shard),
            "Lifestealer has Shard"
        );

        s.hero(ls).cast_on(AbilityId::INFEST, sven).until_cast();
        s.wait_for_effect(ls, EffectId::INFEST, secs(0.8));

        let mark = s.checkpoint();
        s.hero(ls).cast(AbilityId::CONSUME).until_cast();
        s.wait_for_effect_end(ls, EffectId::INFEST, secs(0.5));
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::INFEST))
            .assert_any();
        (s, [ls, sven, axe])
    }

    let (s, [_ls, _sven, axe]) = leave_allied_hero_with_shard();
    assert!(s.view(axe).has_effect(EffectId::OPEN_WOUNDS));
}

#[test]
fn lifestealer_shard_reserves_infest_burn_for_consumed_creeps() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn leave_allied_hero_with_shard() -> (TestServer, [SeatHandle; 3]) {
        let (mut s, [ls, sven, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LIFE_STEALER)
                    .at(ARENA_WEST)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(100, 0)),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            ])
            .build();
        s.hold_and_disarm_all(&[ls, sven, axe], secs(15.0));
        assert!(
            s.player(ls).upgrades.is_some_and(|u| u.shard),
            "Lifestealer has Shard"
        );

        s.hero(ls).cast_on(AbilityId::INFEST, sven).until_cast();
        s.wait_for_effect(ls, EffectId::INFEST, secs(0.8));

        let mark = s.checkpoint();
        s.hero(ls).cast(AbilityId::CONSUME).until_cast();
        s.wait_for_effect_end(ls, EffectId::INFEST, secs(0.5));
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::INFEST))
            .assert_any();
        (s, [ls, sven, axe])
    }

    let (s, [_ls, _sven, axe]) = leave_allied_hero_with_shard();
    assert!(!s.view(axe).has_effect(EffectId::INFEST_DOT));
}

#[test]
fn lifestealer_shard_infest_burn_scales_with_the_consumed_wildkins_health() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let burn = |hp_pct: u8| -> i32 {
        let (mut s, [ls, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LIFE_STEALER)
                    .at(ARENA_WEST)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(380, 0))
                    .level(18),
            ])
            .build();
        s.hold_and_disarm_all(&[ls, axe], secs(15.0));

        let wildkin = s.spawn_demo_neutral_at(
            ls,
            NeutralKind::Wildkin,
            ARENA_WEST + Vec2::from_ints(120, 0),
        );
        s.hero(ls).cast_on(AbilityId::INFEST, wildkin).until_cast();
        s.wait_for_effect(ls, EffectId::INFEST, secs(0.6));
        s.unit(wildkin).set_pools(hp_pct, 100);

        s.hero(ls).cast(AbilityId::CONSUME).until_cast();
        s.wait_for_unit_gone(wildkin, secs(0.5));
        s.wait_for_effect(axe, EffectId::INFEST_DOT, secs(0.5));

        let mark = s.checkpoint();
        s.advance(secs(3.0));
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::INFEST))
            .total()
    };

    let full = burn(80);
    let wounded = burn(25);
    assert!(
        full > wounded && wounded > 0,
        "Gorestorm must burn more from healthier consumed Wildkin (80%: {full}, 25%: {wounded})"
    );
}

#[test]
fn lifestealer_scepter_infest_cannot_enter_debuff_immune_enemy_hero() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ls, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, axe], secs(15.0));

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(axe, StatusFlags::MAGIC_IMMUNE, secs(0.5));
    let _ = s.hero(ls).try_cast_on(AbilityId::INFEST, axe);
    s.advance(secs(0.5));
    assert!(!s.view(ls).has_effect(EffectId::INFEST));
    assert!(!s.view(axe).has_effect(EffectId::INFEST_EFFECT));
}

#[test]
fn lifestealer_shard_infest_dot_is_undispellable() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [ls, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .shard(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(180, 0))
                .level(18)
                .item("item_lotus_orb"),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, axe], secs(15.0));

    let creep = s.spawn_wave_creep_at(ls, true, ARENA_WEST + Vec2::from_ints(80, 0));
    s.hero(ls).control(creep, ControlKind::Stun, secs(4.0));
    s.hero(ls).cast_on(AbilityId::INFEST, creep).until_cast();
    s.wait_for_effect(ls, EffectId::INFEST, secs(0.5));

    s.hero(ls).cast(AbilityId::CONSUME).until_cast();
    s.wait_for_effect(axe, EffectId::INFEST_DOT, secs(0.5));

    s.hero(axe).use_item_on("item_lotus_orb", axe).until_cast();
    s.advance(ms(100));
    assert!(
        s.view(axe).has_effect(EffectId::INFEST_DOT),
        "Shard Infest DoT must be undispellable"
    );
}

#[test]
fn lifestealer_casting_infest_applies_basic_dispel_to_self() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ls, cm, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(18)
                .max_abilities(),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(80, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, cm, sven], secs(15.0));

    let ls_pos = s.view(ls).pos;
    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, ls_pos)
        .until_cast();
    s.wait_for_effect(ls, EffectId::CRYSTAL_NOVA, secs(0.5));

    s.hero(ls).cast_on(AbilityId::INFEST, sven).until_cast();
    s.wait_for_effect(ls, EffectId::INFEST, secs(0.5));
    assert!(!s.view(ls).has_effect(EffectId::CRYSTAL_NOVA));
}

/// H2-072: Lifestealer Scepter Infest on an enemy hero must NOT disarm the target (live Dota 7.42a confirmed).
#[test]
fn lifestealer_scepter_infest_does_not_disarm_enemy_hero() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [ls, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(12)
            .learn(AbilityId::INFEST, 2)
            .scepter(),
        Seat::rad(HeroId::SVEN).east(320),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(ls).cast_on(AbilityId::INFEST, axe).until_cast();
    let sven_hp0 = s.view(sven).hp;
    s.hero(axe).attack(sven).until_hit_on(sven);
    assert!(
        s.view(sven).hp < sven_hp0,
        "Lifestealer Scepter Infest disarmed enemy Axe so Axe could not attack Sven (H2-072)"
    );
}
