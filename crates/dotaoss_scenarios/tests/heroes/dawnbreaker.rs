//! End-to-end causal tests for Dawnbreaker.

use std::cell::Cell;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, Inflictor, ItemId, StatusFlags,
    TalentSlot, Team,
};
use dotaoss_testkit::{
    DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset, dist_units, east,
};

use dotaoss_scenarios::helpers::{ab_dmg, ab_hits, duel, fx, vs_pudge, wait_ab_hits};

fn db(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::DAWNBREAKER, dx, lvl, skills)
}

#[test]
fn break_of_dawn_daytime_decay_solar_day_and_break() {
    let (mut s, [d, _]) = db(400, 10, &[]);
    s.advance(100.ms());
    s.expect_no_effect(d, Ef::BREAK_OF_DAWN);

    // Sunrise (0s): +18% dmg (100 min), +15% vision (2070); Noon (150s): half (1935); Dusk (298s): decays.
    s.start_game();
    s.advance(150.ms());
    s.expect_effect(d, Ef::BREAK_OF_DAWN);
    assert_eq!(
        (
            s.view(d).vision_radius.map(|v| v.to_int()),
            s.view(d).attack_damage_min
        ),
        (Some(2070), 100)
    );

    s.set_game_time(150);
    s.advance(150.ms());
    assert_eq!(s.view(d).vision_radius.map(|v| v.to_int()), Some(1935));
    // At noon the bonus has decayed to 9% of the base minimum.
    assert_eq!(s.view(d).attack_damage_min, 85 + 85 * 9 / 100);

    s.set_game_time(298);
    s.advance(150.ms());
    // Two seconds remain of the 300s daytime. The vision bonus rounds to whole units.
    assert_eq!(
        s.view(d).vision_radius.unwrap().to_int(),
        1800 + (270 * 2 + 150) / 300
    );

    // Break suppresses Break of Dawn at next sunrise (601s).
    s.set_game_time(601);
    s.advance(150.ms());
    assert_eq!(s.view(d).attack_damage_min, 100);
    s.apply_silver_edge_break(d);
    s.advance(150.ms());
    s.expect_no_effect(d, Ef::BREAK_OF_DAWN);
    assert_eq!(s.view(d).attack_damage_min, 85);
}

#[test]
fn starbreaker_three_stage_combo_smash_stun_blocks_walk_and_shard_immunity() {
    let (mut s, [d, foe]) = db(
        140,
        10,
        &[
            (Ab::STARBREAKER, 4),
            (Ab::CELESTIAL_HAMMER, 2),
            (Ab::SOLAR_GUARDIAN, 1),
        ],
    );
    assert!(
        s.view(d)
            .try_ability(Ab::CONVERGE)
            .is_none_or(|a| a.learnable == Some(false))
    );
    assert!(
        s.view(d)
            .try_ability(Ab::DAWNBREAKER_LAND)
            .is_none_or(|a| a.learnable == Some(false))
    );

    let (p0, fpos, m) = (s.view(d).pos, s.view(foe).pos, s.checkpoint());
    s.hero(d).cast_on(Ab::STARBREAKER, fpos);
    s.advance(100.ms());
    s.hero(d).move_to(east(p0, 1500));
    s.wait_effect(foe, Ef::STARBREAKER_SMASH_STUN);
    assert!(s.view(foe).is_stunned());
    let hits = s
        .events_for(d)
        .since(m)
        .damaged(foe)
        .by_source_seat(d)
        .kind(DamageKind::Physical)
        .amounts();
    assert_eq!(hits.len(), 3, "{hits:?}");
    assert!((s.view(d).pos.x - p0.x).to_int() < 320);

    // Shard grants Debuff Immunity during Starbreaker.
    s.wait_status_end(d, StatusFlags::STUNNED);
    let fpos2 = s.view(foe).pos;
    s.hero(d)
        .shard()
        .refresh_hero(true, true)
        .cast_on(Ab::STARBREAKER, fpos2);
    s.wait_status(d, StatusFlags::DEBUFF_IMMUNE);
}

#[test]
fn celestial_hammer_outbound_converge_fire_trail_and_bkb_damage() {
    let (mut s, [d, foe]) = db(500, 12, &[(Ab::CELESTIAL_HAMMER, 4)]);
    let (p0, fpos, m1) = (s.view(d).pos, s.view(foe).pos, s.checkpoint());
    s.hero(d)
        .cast_on(Ab::CELESTIAL_HAMMER, east(fpos, 300))
        .until_cast();
    assert_eq!(
        wait_ab_hits(&mut s, d, m1, foe, Ab::CELESTIAL_HAMMER, 1.5.s()),
        [103]
    );

    let m2 = s.checkpoint();
    s.hero(d).cast(Ab::CONVERGE).until_cast();
    s.advance(1.s());
    assert!(s.view(d).pos.x > p0.x + fx(100) && s.events_for(d).since(m2).damaged(foe).any());

    // BKB: Magical hammer damage (41) still hits.
    let (mut s2, [d2, f2]) = db(400, 12, &[(Ab::CELESTIAL_HAMMER, 4)]);
    s2.activate_bkb(f2);
    s2.hero(f2).hold();
    let (fpos2, m3) = (s2.view(f2).pos, s2.checkpoint());
    s2.hero(d2)
        .cast_on(Ab::CELESTIAL_HAMMER, fpos2)
        .until_cast();
    assert_eq!(
        wait_ab_hits(&mut s2, d2, m3, f2, Ab::CELESTIAL_HAMMER, 1.5.s()),
        [41]
    );
}

#[test]
fn luminosity_crits_and_heals_self_and_allies_and_l20_talent() {
    let (mut s, [d, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(20)
            .learn(Ab::LUMINOSITY, 4)
            .item("item_hyperstone")
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(20)
            .item(ItemId::HEART)
            .held(),
        Seat::rad(HeroId::SVEN).east(100).held(),
    ])
    .build();
    s.set_hp(d, 300);
    s.set_hp(ally, 300);

    let m1 = s.checkpoint();
    s.hero(d).attack(foe);
    s.wait_until(8.s(), "Luminosity heals ally on 4th attack", |s| {
        s.healed_on_by(d, ally, Inflictor::Ability(Ab::LUMINOSITY), m1) > 0
    });
    s.hero(d).hold();

    // L20L (-1 attack count) procs on <=3 attacks.
    s.hero(d).talent(TalentSlot(4));
    s.set_hp(ally, 300);
    let m2 = s.checkpoint();
    s.hero(d).attack(foe);
    s.wait_until(6.s(), "L20 Luminosity procs", |s| {
        s.healed_on_by(d, ally, Inflictor::Ability(Ab::LUMINOSITY), m2) > 0
    });
    assert!(
        s.events_for(d)
            .since(m2)
            .damaged(foe)
            .by_source_seat(d)
            .by_attack()
            .count()
            <= 3
    );
}

#[test]
fn solar_guardian_global_channel_pulses_scepter_land_forced_day_and_reset() {
    let (mut s, [d, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::SOLAR_GUARDIAN, 3)
            .scepter()
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(2000)
            .item(ItemId::HEART)
            .held(),
        Seat::rad(HeroId::SVEN).east(2080).held(),
    ])
    .build();
    s.set_hp(ally, 250);
    s.expect_no_effect(d, Ef::BREAK_OF_DAWN);
    let (fpos, m1) = (s.view(foe).pos, s.checkpoint());
    s.hero(d)
        .cast_on(Ab::SOLAR_GUARDIAN, fpos)
        .until_effect(d, Ef::SOLAR_GUARDIAN_AIR);
    assert!(s.view(d).is_out_of_game());
    s.expect_effect(d, Ef::BREAK_OF_DAWN);
    assert!(s.healed_on_by(d, ally, Inflictor::Ability(Ab::SOLAR_GUARDIAN), m1) > 0);
    let pulses = ab_hits(&s, d, m1, foe, Ab::SOLAR_GUARDIAN);
    assert!(
        pulses.len() >= 3 && pulses.iter().all(|&p| p == 52),
        "{pulses:?}"
    );

    s.hero(d).cast(Ab::DAWNBREAKER_LAND).until_cast();
    s.expect_no_effect(d, Ef::SOLAR_GUARDIAN_AIR);
    assert!(dist_units(s.view(d).pos, fpos) <= 400);
    s.expect_effect(foe, Ef::SOLAR_GUARDIAN_STUN);

    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_east(900));
    s.hero(d).destroy(creep);
    s.advance(100.ms());
    s.expect_effect(d, Ef::BREAK_OF_DAWN);
    s.hero(d).reset_hero();
    s.advance(100.ms());
    s.expect_no_effect(d, Ef::BREAK_OF_DAWN);
}

#[test]
fn dawnbreaker_celestial_hammer_leaves_a_fire_trail_on_automatic_return() {
    let (mut s, [d, _]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER).learn(Ab::CELESTIAL_HAMMER, 1),
        Seat::dire(HeroId::AXE).at(arena_offset(750, 500)),
    ])
    .passive()
    .build();
    s.hero(d)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(650))
        .until_cast();
    s.wait_until(5.5.s(), "automatic return fire trail", |s| {
        s.view_of(d)
            .ground_zones
            .iter()
            .any(|z| z.ability == Ab::CELESTIAL_HAMMER)
    });
}

#[test]
fn solar_guardian_recalls_celestial_hammer_before_takeoff() {
    let (mut s, [d, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .skills(&[(Ab::CELESTIAL_HAMMER, 1), (Ab::SOLAR_GUARDIAN, 1)]),
        Seat::rad(HeroId::AXE).east(500),
        Seat::dire(HeroId::SVEN).east(-1600),
    ])
    .build();
    s.hero(d)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(650))
        .until_cast();
    assert!(s.view(d).try_ability(Ab::CONVERGE).is_some());
    let apos = s.view(axe).pos;
    s.hero(d).cast_on(Ab::SOLAR_GUARDIAN, apos);
    s.wait_until(1.s(), "Solar Guardian channeling", |s| {
        s.view(d)
            .channel
            .is_some_and(|c| c.ability == Ab::SOLAR_GUARDIAN)
    });
    s.hero(d).stop();
    assert!(
        s.view(d).channel.is_none()
            && s.view(d).try_ability(Ab::CONVERGE).is_none()
            && s.view(d).try_ability(Ab::CELESTIAL_HAMMER).is_some()
    );
}

#[test]
fn dawnbreaker_l10_celestial_hammer_ally_trail_grants_movespeed_not_heal() {
    let (mut s, [d, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::CELESTIAL_HAMMER, 1)
            .talent("special_bonus_unique_dawnbreaker_celestial_hammer_targets_allies"),
        Seat::rad(HeroId::AXE).east(250),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .build();
    s.hero(axe).damage(250, DamageKind::Pure);
    let (ms0, m) = (s.view(axe).move_speed, s.checkpoint());
    s.hero(d)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(600))
        .until_cast();
    s.advance(0.5.s());
    s.hero(d).cast(Ab::CONVERGE);
    let (max_ms, stop) = (Cell::new(ms0), s.game_time() + 1.5.s());
    let _ = s.observe_until(
        "track max ally MS",
        |s| {
            max_ms.set(max_ms.get().max(s.view(axe).move_speed));
            false
        },
        |s| s.game_time() >= stop,
    );
    let heals = s.healed_on_by(axe, axe, Inflictor::Ability(Ab::CELESTIAL_HAMMER), m);
    assert!(max_ms.get() == ms0.mul_ratio(124, 100) && heals == 0);
}

#[test]
fn dawnbreaker_starbreaker_cannot_be_cast_while_hammer_is_out() {
    let (mut s, [d, _]) = duel(
        HeroId::DAWNBREAKER,
        HeroId::AXE,
        800,
        1,
        &[(Ab::STARBREAKER, 1), (Ab::CELESTIAL_HAMMER, 1)],
    );
    s.hero(d)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(950))
        .until_cast();
    s.hero(d)
        .try_cast_on(Ab::STARBREAKER, arena_east(200))
        .allow_rejected();
    s.advance(0.4.s());
    s.expect_no_effect(d, Ef::STARBREAKER_CASTER);
    assert_eq!(s.view(d).ability_cooldown_remaining(Ab::STARBREAKER), 0.s());
}

#[test]
fn dawnbreaker_shard_starbreaker_blocks_celestial_hammer_during_combo() {
    let (mut s, [d, _]) = duel(
        HeroId::DAWNBREAKER,
        HeroId::AXE,
        500,
        1,
        &[(Ab::STARBREAKER, 1), (Ab::CELESTIAL_HAMMER, 1)],
    );
    s.hero(d)
        .shard()
        .cast_on(Ab::STARBREAKER, arena_east(200))
        .until_effect(d, Ef::STARBREAKER_CASTER);
    s.hero(d)
        .try_cast_on(Ab::CELESTIAL_HAMMER, arena_east(500))
        .allow_rejected();
    s.advance(0.3.s());
    assert_eq!(
        s.view(d).ability_cooldown_remaining(Ab::CELESTIAL_HAMMER),
        0.s()
    );
}

#[test]
fn dawnbreaker_shard_starbreaker_respects_215_movespeed_floor() {
    let (mut s, [d, _]) = duel(
        HeroId::DAWNBREAKER,
        HeroId::AXE,
        500,
        1,
        &[(Ab::STARBREAKER, 1)],
    );
    s.hero(d).shard();
    assert_eq!(s.view(d).move_speed, fx(300));
    s.hero(d)
        .cast_on(Ab::STARBREAKER, arena_east(200))
        .until_effect(d, Ef::STARBREAKER_CASTER);
    assert_eq!(s.view(d).move_speed, fx(215));
}

#[test]
fn dawnbreaker_solar_guardian_scepter_aura_follows_dawnbreaker_after_landing() {
    let (land, blink, lpos) = (arena_east(1000), arena_east(1900), arena_east(2050));
    let (mut s, [d, _, lion]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .scepter()
            .learn(Ab::SOLAR_GUARDIAN, 1)
            .item(ItemId::BLINK_DAGGER),
        Seat::rad(HeroId::AXE).at(land),
        Seat::dire(HeroId::LION).at(lpos),
    ])
    .build();
    s.hero(d).cast_on(Ab::SOLAR_GUARDIAN, land);
    s.wait_until(6.5.s(), "Dawnbreaker lands", |s| {
        let v = s.view(d);
        dist_units(v.pos, land) < 120 && !v.has_effect(Ef::SOLAR_GUARDIAN_AIR)
    });
    let m = s.checkpoint();
    s.hero(d)
        .use_item_on(ItemId::BLINK_DAGGER, blink)
        .until_cast();
    assert!(dist_units(s.view(d).pos, lpos) < 300);
    s.advance(2.s());
    assert!(ab_dmg(&s, lion, m, lion, Ab::SOLAR_GUARDIAN) > 0);
}

#[test]
fn dawnbreaker_celestial_hammer_fire_trail_does_not_stack_overlapping_burn() {
    let (mut s, [d, axe]) = duel(
        HeroId::DAWNBREAKER,
        HeroId::AXE,
        100,
        1,
        &[(Ab::CELESTIAL_HAMMER, 1)],
    );
    s.hero(d)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
        .until_cast();
    s.advance(0.6.s());
    let m = s.checkpoint();
    s.hero(d).cast(Ab::CONVERGE);
    s.advance(3.s());
    let q = s
        .events_for(axe)
        .since(m)
        .damaged(axe)
        .by(Ab::CELESTIAL_HAMMER);
    let (total, times) = (q.total(), q.times());
    let ok = times.windows(2).all(|w| {
        let g = w[1].saturating_sub(w[0]);
        g >= 460.ms() && g <= 540.ms()
    });
    assert!(
        !times.is_empty() && total <= 45 && ok,
        "total={total}, times={times:?}"
    );
}

#[test]
fn dawnbreaker_converge_movement_capped_at_celestial_hammer_cast_range() {
    // Axe stands west, off Dawnbreaker's flight back from the east.
    let (mut s, [d, _]) = duel(
        HeroId::DAWNBREAKER,
        HeroId::AXE,
        -300,
        1,
        &[(Ab::CELESTIAL_HAMMER, 1)],
    );
    s.hero(d)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
        .until_cast();
    s.advance(0.7.s());
    // 1500 from the hammer: the two would meet 750 out, beyond the 700 she may fly.
    s.hero(d).at(arena_east(2200));
    let p0 = s.view(d).pos;
    s.hero(d).cast(Ab::CONVERGE);
    s.advance(3.s());
    assert_eq!(dist_units(p0, s.view(d).pos), 700);
}

#[test]
fn dawnbreaker_starbreaker_applies_self_stun_recovery_after_final_smash() {
    let (mut s, [d, _]) = duel(
        HeroId::DAWNBREAKER,
        HeroId::AXE,
        500,
        1,
        &[(Ab::STARBREAKER, 1)],
    );
    s.hero(d)
        .cast_on(Ab::STARBREAKER, arena_east(200))
        .until_effect(d, Ef::STARBREAKER_CASTER);
    s.wait_effect_end(d, Ef::STARBREAKER_CASTER);
    let p0 = s.view(d).pos;
    s.hero(d).move_to(east(p0, 600));
    s.advance(130.ms());
    assert_eq!(dist_units(p0, s.view(d).pos), 0);
    s.advance(200.ms());
    s.hero(d).move_to(east(p0, 600));
    s.advance(200.ms());
    assert!(dist_units(p0, s.view(d).pos) > 20);
}

#[test]
fn dawnbreaker_starbreaker_smash_stun_does_not_pierce_debuff_immunity() {
    let (mut s, [d, axe]) = duel(HeroId::DAWNBREAKER, HeroId::AXE, 150, 11, &[]);
    s.hero(d).max_abilities();
    s.hero(axe).level(11).max_abilities();
    s.activate_bkb(axe);
    let apos = s.view(axe).pos;
    s.hero(d).cast_on(Ab::STARBREAKER, apos).until_cast();
    let stop = s.game_time() + 2.s();
    let stunned = s.observe_until(
        "Starbreaker under BKB",
        |s| s.view(axe).is_debuff_immune() && s.view(axe).is_stunned(),
        |s| s.game_time() >= stop,
    );
    assert!(!stunned);
}

#[test]
fn dawnbreaker_solar_guardian_casts_around_self_without_ally() {
    let (mut s, [db, axe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::SOLAR_GUARDIAN, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(220).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let hp_before = s.observe(axe).hp;
    let mana_before = s.observe(db).mana.value();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(100));
    s.advance(1.s());

    // Solo Dawnbreaker casts Solar Guardian around herself (costs 250 mana, pulses damage onto Axe).
    s.observe(db).mana.assert_le(mana_before - 200);
    (hp_before - s.observe(axe).hp).assert_eq(91);
}

/// Dawnbreaker Starbreaker (no Shard) sets `disarmed=true, phased=true, silenced=false`
/// in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_dawnbreaker_starbreaker_not_silenced_and_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [db, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dawnbreaker"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dawnbreaker_fire_wreath"), 4),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(250)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.hero(db)
        .cast_on(ab("dawnbreaker_fire_wreath"), arena_east(250));
    s.advance(0.5.s());

    let obs = s.observe(db);
    obs.disarmed.assert_true();
    obs.silenced.assert_false();
    obs.phased.assert_true();
}

/// Dawnbreaker Solar Guardian airborne sets `debuff_immune, muted, silenced, stunned, phased`
/// and leaves `invulnerable` and `invisible` clear in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_dawnbreaker_solar_guardian_airborne_flags() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [db, _ally, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dawnbreaker"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dawnbreaker_solar_guardian"), 3)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(600)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(db)
        .cast_on(ab("dawnbreaker_solar_guardian"), arena_east(600));
    s.advance(2.0.s());

    let obs = s.observe(db);
    obs.debuff_immune.assert_true();
    obs.silenced.assert_true();
    obs.muted.assert_true();
    obs.stunned.assert_true();
    obs.invisible.assert_false();
}
