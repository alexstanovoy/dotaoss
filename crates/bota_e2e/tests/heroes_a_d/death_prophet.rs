//! Black-box causal E2E tests for Death Prophet (7.42a).

use std::cell::Cell;

use bota_core::{Talent, hero_def, rules};
use bota_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, ReplayRecord,
    ServerMsg, StatusFlags, Team, UnitKind, Vec2, WorldView,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, arena_east,
    arena_offset, assert_fixed_near, dist_units, east, offset,
};

use super::support::{ab_hits, duel, fx, pvs_pudge, vs_pudge, wait_ab_hits};

fn dp(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::DEATH_PROPHET, dx, lvl, skills)
}

fn pdp(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    pvs_pudge(HeroId::DEATH_PROPHET, dx, lvl, skills)
}

fn assert_needs_range_at_release(ab: Ab) {
    let (mut s, [d, _]) = dp(1600, 1, &[(ab, 1)]);
    s.hero(d).control(d, ControlKind::Root, 10.s());
    let mp = s.view(d).mana;
    s.hero(d).cast_on(ab, arena_east(4000));
    s.advance(0.6.s());
    assert_eq!(s.view(d).mana, mp);
    assert!(s.view(d).ability_ready(ab));
    s.hero(d).cast_on(ab, arena_east(300)).until_cast();
    assert!(!s.view(d).ability_ready(ab));
}

#[test]
fn death_prophet_spawns_universal_with_witchcraft() {
    let (s, [d, _]) = dp(400, 1, &[]);
    assert_eq!(hero_def(HeroId::DEATH_PROPHET).unwrap().unit.primary, None);
    let v = s.view(d);
    assert_eq!((v.primary, v.attack_damage_min), (None, 45));
    assert!(v.move_speed > fx(295));
}

#[test]
fn death_prophet_universal_damage_scales_with_str_agi_int() {
    let (mut s, [d, _]) = dp(400, 1, &[]);
    assert_eq!(s.view(d).attack_damage_min, 45);
    for (it, dmg) in [
        (ItemId::OGRE_AXE, 50),
        (ItemId::BLADE_OF_ALACRITY, 54),
        (ItemId::STAFF_OF_WIZARDRY, 59),
    ] {
        s.hero(d).item(it);
        assert_eq!(s.view(d).attack_damage_min, dmg);
    }
}

#[test]
fn crypt_swarm_cone_wave_l20_talent_and_shard_charges_slow() {
    let (mut s, [d, foe]) = dp(550, 20, &[(Ab::CRYPT_SWARM, 4)]);
    let (fpos, m) = (s.view(foe).pos, s.checkpoint());
    s.hero(d).cast_on(Ab::CRYPT_SWARM, fpos);
    s.advance(0.75.s());
    assert_eq!(ab_hits(&s, d, m, foe, Ab::CRYPT_SWARM), [238]);

    // L20 talent (+110) + Shard (2 charges, 1s use CD, 100% slow).
    let (mut s, [d, foe]) = pdp(550, 20, &[(Ab::CRYPT_SWARM, 4)]);
    s.hero(d).talent(Talent::CryptSwarmDamage).shard();
    let (pos2, m1) = (s.view(foe).pos, s.checkpoint());
    s.hero(d).cast_on(Ab::CRYPT_SWARM, pos2);
    s.advance(0.75.s());
    assert_eq!(ab_hits(&s, d, m1, foe, Ab::CRYPT_SWARM), [318]);
    s.expect_effect(foe, Ef::CRYPT_SWARM_SLOW);

    s.advance(0.6.s());
    let m2 = s.checkpoint();
    s.hero(d).cast_on(Ab::CRYPT_SWARM, pos2);
    s.advance(1.s());
    assert_eq!(ab_hits(&s, d, m2, foe, Ab::CRYPT_SWARM), [318]);
}

#[test]
fn silence_projectile_applies_aoe_silence_and_l15_aoe_talent() {
    let spot = arena_east(350 + 520);
    let (mut s, [d, foe]) = dp(350, 15, &[(Ab::SILENCE, 4)]);
    s.hero(d).cast_on(Ab::SILENCE, spot);
    s.advance(1.s());
    assert!(!s.view(foe).is_silenced());

    let (mut s, [d, foe]) = dp(350, 15, &[(Ab::SILENCE, 4)]);
    s.hero(d).talent(Talent::SilenceAoe);
    s.hero(d)
        .cast_on(Ab::SILENCE, spot)
        .until_effect(foe, Ef::DEATH_PROPHET_SILENCE);
    assert!(s.view(foe).is_silenced());
}

#[test]
fn spirit_siphon_drains_heals_breaks_on_range_and_scepter_steals_as() {
    let (mut s, [d, foe]) = pdp(350, 15, &[(Ab::SPIRIT_SIPHON, 4)]);
    s.hero(d).scepter();
    s.hero(foe).item("item_moon_shard");
    let max_hp = s.view(d).max_hp;
    s.set_hp(d, max_hp - 300);
    let (hp0, d_as0, f_as0) = (
        s.view(d).hp,
        s.view(d).attack_speed,
        s.view(foe).attack_speed,
    );

    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, foe)
        .until_effect(foe, Ef::SPIRIT_SIPHON_SLOW);
    s.expect_effect(d, Ef::SPIRIT_SIPHON);
    assert_eq!(
        (s.view(d).attack_speed, s.view(foe).attack_speed),
        (d_as0 + 120, f_as0 - 120)
    );

    s.advance(2.35.s());
    assert_eq!(ab_hits(&s, d, m, foe, Ab::SPIRIT_SIPHON), [21; 9]);
    assert!(s.view(d).hp > hp0);

    s.hero(foe).at(arena_east(900));
    s.wait_effect_end(foe, Ef::SPIRIT_SIPHON_SLOW);
}

#[test]
fn exorcism_spawns_spirits_damages_and_l25_unslowable() {
    let (mut s, [d, foe]) = pdp(200, 25, &[(Ab::EXORCISM, 3)]);
    s.hero(d)
        .talent(Talent::ExorcismSpirits)
        .talent(Talent::ExorcismUnslowable);
    s.hero(foe).learn(Ab::ROT, 1);
    let hp0 = s.view(foe).hp;
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);

    let ms0 = s.view(d).move_speed;
    s.hero(foe).cast(Ab::ROT);
    s.advance(0.5.s());
    assert_eq!(s.view(d).move_speed, ms0);
    s.wait_until(4.s(), "Exorcism damages foe", |s| s.view(foe).hp < hp0);
}

#[test]
fn witchcraft_ms_scales_with_level_and_attacks_launch_healing_ghosts() {
    let (mut s, [d, nyx]) = duel(HeroId::DEATH_PROPHET, HeroId::NYX_ASSASSIN, 350, 1, &[]);
    s.hero(nyx).level(6).learn(Ab::VENDETTA, 1);
    let ms1 = s.view(d).move_speed;
    s.hero(d).level(25).talent(Talent::WitchcraftSpirit);
    let ms25 = s.view(d).move_speed;
    assert_fixed_near(
        ms1,
        Fixed::from_ratio(296_475, 1000),
        Fixed::ZERO,
        "L1 Witchcraft MS",
    );
    assert_fixed_near(
        ms25,
        Fixed::from_ratio(331_875, 1000),
        Fixed::ZERO,
        "L25 Witchcraft MS",
    );

    s.hero(nyx)
        .at(arena_east(110))
        .cast(Ab::VENDETTA)
        .until_cast()
        .attack(d);
    s.wait_status(d, StatusFlags::BROKEN);
    s.hero(nyx).at(arena_east(350)).hold();
    assert_fixed_near(
        s.view(d).move_speed,
        fx(295),
        Fixed::ZERO,
        "Break suspends Witchcraft",
    );
    s.wait_status_end(d, StatusFlags::BROKEN);

    let max_hp = s.view(d).max_hp;
    s.set_hp(d, max_hp - 300);
    s.hero(nyx).control(nyx, ControlKind::Disarm, 10.s()).hold();
    let (hp0, m) = (s.view(d).hp, s.checkpoint());
    s.hero(d).attack(nyx);
    s.wait_until(3.5.s(), "Witchcraft ghosts heal DP", |s| {
        s.healed_on_by(d, d, Inflictor::Ability(Ab::WITCHCRAFT), m) > 0 && s.view(d).hp > hp0
    });
}

#[test]
fn l10_stat_talents_apply_hp_and_damage() {
    let (mut s, [d, _]) = dp(400, 10, &[]);
    let hp0 = s.view(d).max_hp;
    s.hero(d).talent(Talent::Hp200);
    assert_eq!(s.view(d).max_hp, hp0 + 200);

    s.hero(d).level(27);
    let dmg0 = s.view(d).attack_damage;
    s.hero(d).talent(Talent::AttackDamage20);
    assert_eq!(s.view(d).attack_damage, dmg0 + 20);
}

#[test]
fn exorcism_skips_ethereal_and_credits_only_post_mitigation_damage() {
    let (mut s, [d, foe]) = pdp(300, 18, &[(Ab::EXORCISM, 3)]);
    s.hero(foe)
        .item(ItemId::GHOST_SCEPTER)
        .use_item(ItemId::GHOST_SCEPTER);
    s.wait_until(0.5.s(), "foe ethereal", |s| s.view(foe).is_ethereal());
    let hp0 = s.view(foe).hp;

    s.hero(d).cast(Ab::EXORCISM);
    s.advance(3.s());
    assert_eq!(s.view(foe).hp, hp0);

    s.hero(foe).at(arena_east(4000));
    let max_hp = s.view(d).max_hp;
    s.set_hp(d, max_hp - 300);
    let m = s.checkpoint();
    s.wait_for_effect_end(d, Ef::EXORCISM, 45.s());
    assert_eq!(s.healed_on_by(d, d, Inflictor::Ability(Ab::EXORCISM), m), 0);
}

#[test]
fn death_clears_exorcism_spirits_and_siphon_across_immediate_buyback() {
    let (mut s, [d, foe]) = pdp(300, 18, &[(Ab::SPIRIT_SIPHON, 4), (Ab::EXORCISM, 3)]);
    s.hero(d)
        .scepter()
        .add_gold(10_000)
        .cast(Ab::EXORCISM)
        .until_cast()
        .cast_on(Ab::SPIRIT_SIPHON, foe)
        .until_effect(foe, Ef::SPIRIT_SIPHON_SLOW);
    s.expect_effect(d, Ef::EXORCISM);

    s.hero(d).suicide();
    s.wait_death(d);
    s.expect_no_effect(foe, Ef::SPIRIT_SIPHON_SLOW);
    s.hero(d).buyback();
    s.wait_until(1.s(), "DP bought back", |s| {
        s.try_view(d).is_some_and(|u| u.hp > 0)
    });
    s.expect_no_effect(d, Ef::EXORCISM);

    let fpos = s.view(foe).pos;
    s.hero(d).at(east(fpos, -250)).stop();
    let m = s.checkpoint();
    s.advance(1.5.s());
    assert!(ab_hits(&s, d, m, foe, Ab::EXORCISM).is_empty());
    assert!(ab_hits(&s, d, m, foe, Ab::SPIRIT_SIPHON).is_empty());
}

#[test]
fn charges_tick_while_dead_and_refresh_restores_them() {
    let (mut s, [d, foe]) = dp(300, 10, &[(Ab::SPIRIT_SIPHON, 1)]);
    s.hero(d).cast_on(Ab::SPIRIT_SIPHON, foe).until_cast();
    s.advance(0.3.s());
    let start = s.game_time();
    let rec0 = s
        .view(d)
        .ability_charge_restore_remaining(Ab::SPIRIT_SIPHON);
    assert!(rec0 > 1.s());

    s.hero(d).suicide();
    s.wait_death(d);
    s.advance(3.s());
    s.hero(d).respawn();
    s.wait_until(0.5.s(), "DP respawns", |s| s.try_view(d).is_some());
    let rec1 = s
        .view(d)
        .ability_charge_restore_remaining(Ab::SPIRIT_SIPHON);
    // The recharge clock includes time spent dead and both orders.
    assert_eq!(
        (rec0 - rec1).as_millis(),
        (s.game_time() - start).as_millis()
    );

    s.hero(d).refresh_hero(true, true);
    assert_eq!(s.view(d).ability(Ab::SPIRIT_SIPHON).charges, 1);
    assert_eq!(
        s.view(d)
            .ability_charge_restore_remaining(Ab::SPIRIT_SIPHON),
        0.s()
    );
}

#[test]
fn linken_blocked_spirit_siphon_spends_charge_and_shard_cd_preserved() {
    let (mut s, [d, foe]) = dp(300, 15, &[(Ab::CRYPT_SWARM, 4), (Ab::SPIRIT_SIPHON, 2)]);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(d).cast_on(Ab::SPIRIT_SIPHON, foe).until_cast();
    s.advance(0.3.s());
    s.expect_no_effect(foe, Ef::SPIRIT_SIPHON);
    assert_eq!(s.view(d).ability(Ab::SPIRIT_SIPHON).charges, 1);

    // Shard Crypt Swarm: charge restoring while 1s use-CD active must not wipe CD.
    s.hero(d).shard();
    let fpos = s.view(foe).pos;
    s.hero(d).cast_on(Ab::CRYPT_SWARM, fpos).until_cast();
    s.wait_until(8.s(), "charge restore near done", |s| {
        let r = s.view(d).ability_charge_restore_remaining(Ab::CRYPT_SWARM);
        r > 0.s() && r <= 0.4.s()
    });
    s.hero(d).cast_on(Ab::CRYPT_SWARM, fpos).until_cast();
    assert_eq!(s.view(d).ability(Ab::CRYPT_SWARM).charges, 0);
    s.wait_until(1.s(), "charge 0 -> 1", |s| {
        s.view(d).ability(Ab::CRYPT_SWARM).charges == 1
    });
    assert!(!s.view(d).ability_ready(Ab::CRYPT_SWARM));
}

#[test]
fn exorcism_tower_damage_and_per_spirit_return_heal() {
    let (mut s, [d, _]) = pdp(5000, 6, &[(Ab::EXORCISM, 1)]);
    let tower = s.tower(d, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(d).at(east(tpos, -300)).stop();

    let thp0 = s.unit_view(tower).hp;
    s.hero(d).cast(Ab::EXORCISM);
    s.wait_until(4.s(), "Exorcism hits T1", |s| s.unit_view(tower).hp < thp0);
    let hit = thp0 - s.unit_view(tower).hp;
    // Rank 1 spirits roll 62..68. Buildings take half, then the hero-vs-tower
    // multiplier (50%) and 12 armor divide that by a further 1.72.
    let vs_tower = |roll| {
        bota_core::Damage::whole(roll)
            .percent(25)
            .mitigate(
                bota_proto::DamageKind::Physical,
                s.unit_view(tower).armor,
                0,
            )
            .ceil()
    };
    assert!((vs_tower(62)..=vs_tower(68)).contains(&hit), "got {hit}");

    s.advance(3.s());
    s.hero(d).at(ARENA_WEST).stop();
    let max_hp = s.view(d).max_hp;
    s.set_hp(d, max_hp - 300);
    let hp0 = s.view(d).hp;
    s.wait_for_effect_end(d, Ef::EXORCISM, 45.s());
    s.wait_until(12.s(), "spirits heal DP", |s| s.view(d).hp > hp0 + 50);
}

#[test]
fn witchcraft_attack_spirit_travels_at_1300_and_is_disjointable() {
    assert_eq!(rules::WITCHCRAFT_ATTACK_SPIRIT_SPEED, 1300);
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET).level(6),
        Seat::dire(HeroId::PUDGE).east(450).passive(),
    ])
    .build();
    let m = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).stop();
    wait_ab_hits(&mut s, d, m, foe, Ab::WITCHCRAFT, 2.s());

    let mid = Vec2::from_ints(7000, 7000);
    let (mut s, [d, am]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET).at(mid).level(6).held(),
        Seat::dire(HeroId::ANTIMAGE)
            .at(offset(mid, 380, 380))
            .item(ItemId::BLINK_DAGGER)
            .passive(),
    ])
    .build();
    let m2 = s.checkpoint();
    s.hero(d).attack(am);
    s.wait_until(2.s(), "projectiles in flight", |s| {
        !s.view_of(d).projectiles.is_empty()
    });
    s.hero(d).hold();
    let am0 = s.view(am).pos;
    s.hero(am)
        .use_item_on(ItemId::BLINK_DAGGER, Vec2::from_ints(7950, 7950))
        .until_completed()
        .hold();
    s.advance(1.5.s());
    assert!(dist_units(s.view(am).pos, am0) > 500);
    assert!(ab_hits(&s, d, m2, am, Ab::WITCHCRAFT).is_empty());
}

#[test]
fn death_prophet_silence_requires_cast_range_at_release() {
    assert_needs_range_at_release(Ab::SILENCE);
}

#[test]
fn crypt_swarm_requires_cast_range_at_release() {
    assert_needs_range_at_release(Ab::CRYPT_SWARM);
}

#[test]
fn crypt_swarm_casts_at_eldwurms_edda_rank_and_outdamages_rank_four() {
    let dealt = |edda: bool| {
        let (mut s, [d, foe]) = dp(550, 20, &[(Ab::CRYPT_SWARM, 4)]);
        if edda {
            s.hero(d)
                .item(ItemId::ELDWURMS_EDDA)
                .consume_edda(Ab::CRYPT_SWARM);
        }
        let (at, m) = (s.view(foe).pos, s.checkpoint());
        s.hero(d).cast_on(Ab::CRYPT_SWARM, at);
        s.advance(0.75.s());
        ab_hits(&s, d, m, foe, Ab::CRYPT_SWARM)
    };
    assert_eq!((dealt(false), dealt(true)), (vec![238], vec![265]));
}

#[test]
fn spirit_siphon_drains_every_point_of_its_damage_per_second() {
    let (mut s, [d, _]) = pdp(1500, 15, &[(Ab::SPIRIT_SIPHON, 1)]);
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_east(300));
    s.unit(creep).hold();
    assert_eq!(s.unit_view(creep).magic_resist, Fixed::ZERO);
    let m = s.checkpoint();
    s.hero(d).cast_on(Ab::SPIRIT_SIPHON, creep);
    s.advance(7.5.s());
    assert_eq!(ab_hits(&s, d, m, creep, Ab::SPIRIT_SIPHON), [7; 24]);
}

#[test]
fn death_prophet_spirit_siphon_resumes_damage_after_self_cyclone() {
    let (mut s, [d, axe]) = duel(
        HeroId::DEATH_PROPHET,
        HeroId::AXE,
        200,
        1,
        &[(Ab::SPIRIT_SIPHON, 1)],
    );
    s.hero(axe).item(ItemId::CYCLONE);
    let m1 = s.checkpoint();
    s.hero(d).cast_on(Ab::SPIRIT_SIPHON, axe);
    wait_ab_hits(&mut s, axe, m1, axe, Ab::SPIRIT_SIPHON, 1.s());
    s.hero(axe).use_item_on(ItemId::CYCLONE, axe);
    s.wait_status(axe, StatusFlags::INVULNERABLE);
    s.wait_status_end(axe, StatusFlags::INVULNERABLE);
    let m2 = s.checkpoint();
    s.advance(0.6.s());
    assert!(!ab_hits(&s, axe, m2, axe, Ab::SPIRIT_SIPHON).is_empty());
}

#[test]
fn death_prophet_manta_illusion_summons_a_witchcraft_ghost_on_attack() {
    let (mut s, [d, axe]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET).item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    let ill = s.spawn_manta_illusions(d)[0];
    s.hero(d).stop();
    let m = s.checkpoint();
    s.unit(ill).attack(axe);
    s.advance(3.s());
    s.events_for(d)
        .since(m)
        .damaged(axe)
        .by_source(ill.id())
        .by_attack()
        .assert_any();
    assert!(!ab_hits(&s, d, m, axe, Ab::WITCHCRAFT).is_empty());
}

#[test]
fn scepter_spirit_siphon_reduces_lane_creep_attack_speed() {
    let (mut s, [d, _]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .learn(Ab::SPIRIT_SIPHON, 1)
            .scepter(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    s.create_creeps(d, true, ARENA_EAST);
    let dpos = s.view(d).pos;
    let creep = s.require_unit(d, |u| {
        u.team == Team::Dire
            && u.kind == UnitKind::CreepMelee
            && u.pos.within(dpos, rules::units(400))
    });
    let before = s.unit_view(creep).attack_speed;
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, creep)
        .until_effect(creep, Ef::SPIRIT_SIPHON_SLOW);
    assert_eq!(
        s.unit_view(creep).attack_speed,
        (before + (-120).max(rules::MIN_IAS)).max(rules::MIN_ATTACK_SPEED)
    );
}

#[test]
fn death_prophet_silence_flight_is_visible_live_and_in_replay() {
    let (mut s, [caster, axe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::DEATH_PROPHET)
                .at(ARENA_WEST)
                .learn(Ab::SILENCE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_offset(0, 700)),
        ])
        .build();
    let aim = s.view(axe).pos;
    let flying = |v: &WorldView| {
        v.projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::SILENCE)))
    };
    s.hero(caster).cast_on(Ab::SILENCE, aim);
    let live = s.observe_until_within(
        2.5.s(),
        "Silence hits enemy",
        |s| flying(&s.view_of(caster)),
        |s| s.view(axe).has_effect(Ef::DEATH_PROPHET_SILENCE),
    );
    let t_hit = s.game_time();
    let team_r = s
        .project_replay_views(Team::Radiant)
        .iter()
        .take_while(|&(&t, _)| t < t_hit)
        .any(|(_, v)| flying(v));
    let full_r = s
        .replay_records()
        .iter()
        .any(|r| matches!(r, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if flying(view)));
    assert!(
        live && full_r && team_r,
        "live={live}, full={full_r}, team={team_r}"
    );
}

#[test]
fn death_prophet_spirit_siphon_damage_pierces_debuff_immunity() {
    let dmg = |bkb: bool| {
        let (mut s, [d, axe]) = duel(
            HeroId::DEATH_PROPHET,
            HeroId::AXE,
            250,
            1,
            &[(Ab::SPIRIT_SIPHON, 1)],
        );
        s.hero(axe).root_self(15.s()).disarm_self(15.s());
        if bkb {
            s.activate_bkb(axe);
        }
        let m = s.checkpoint();
        s.hero(d).cast_on(Ab::SPIRIT_SIPHON, axe).until_cast();
        s.advance(1.05.s());
        s.ability_damage_since(d, m, Ab::SPIRIT_SIPHON, axe)
    };
    assert_eq!((dmg(false), dmg(true)), (20, 8));
}

#[test]
fn death_prophet_witchcraft_return_heal_scales_from_actual_damage_dealt() {
    let (mut s, [d, axe]) = duel(HeroId::DEATH_PROPHET, HeroId::AXE, 500, 15, &[]);
    s.hero(d).item(ItemId::RAPIER).set_pools(30, 100);
    s.hero(axe)
        .item("item_pavise")
        .root_self(15.s())
        .disarm_self(15.s());

    s.hero(d).attack(axe).until_hit();
    s.hero(d).stop();
    s.hero(axe).use_item_on("item_pavise", axe).until_cast();
    let (axe_hp0, m) = (s.view(axe).hp, s.checkpoint());
    let (prev, max_h, stop) = (
        Cell::new(s.view(d).hp),
        Cell::new(0i32),
        s.game_time() + 3.s(),
    );
    let hit = s.observe_until(
        "Witchcraft hits Pavise without healing DP",
        |s| {
            let hp = s.view(d).hp;
            max_h.set(max_h.get().max(hp - prev.get()));
            prev.set(hp);
            s.view(axe).barriers.iter().any(|b| b.remaining < b.maximum)
        },
        |s| s.game_time() >= stop,
    );
    assert!(hit && s.view(axe).hp >= axe_hp0);
    assert_eq!(
        s.healed_on_by(d, d, Inflictor::Ability(Ab::WITCHCRAFT), m),
        0
    );
    assert!(max_h.get() <= 3);
}
