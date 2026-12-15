//! End-to-end causal tests for Crystal Maiden.

use std::cell::Cell;
use std::time::Duration;

use dotaoss_core::Talent;
use dotaoss_proto::{
    AbilityId as Ab, CreepTier, DraftedKit, EffectId as Ef, Fixed, HeroId, ItemId, SlotId,
    StatusFlags, Team, UnitKind,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle,
    arena_east, dist_units, east, offset,
};

use dotaoss_scenarios::helpers::{ab_hits, cast_on_hits, duel, fx, pduel, vs_pudge, wait_ab_hits};

fn cm(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::CRYSTAL_MAIDEN, dx, lvl, skills)
}

fn find_clone(s: &TestServer, c: SeatHandle) -> Option<UnitHandle> {
    let cid = s.view(c).id;
    s.find_units(c, |u| u.id != cid && u.max_hp == 150 && u.hp > 0)
        .into_iter()
        .next()
}

#[test]
fn crystal_maiden_l10_stat_talents() {
    let (mut s, [c, _]) = cm(400, 10, &[]);
    let int0 = s.view(c).attributes.intelligence.to_int();
    s.hero(c).talent(Talent::Intelligence12);
    assert_eq!(s.view(c).attributes.intelligence.to_int(), int0 + 12);

    s.hero(c).level(27);
    let hp0 = s.view(c).max_hp;
    s.hero(c).talent(Talent::Hp200);
    assert_eq!(s.view(c).max_hp, hp0 + 200);
}

#[test]
fn crystal_nova_damage_slow_flying_vision_dispel_and_talents() {
    let (mut s, [c, foe]) = cm(500, 15, &[(Ab::CRYSTAL_NOVA, 4)]);
    s.all_vision(false);
    let (fpos, ms0, as0) = (
        s.view(foe).pos,
        s.view(foe).move_speed,
        s.view(foe).attack_speed,
    );
    assert_eq!(cast_on_hits(&mut s, c, Ab::CRYSTAL_NOVA, fpos, foe), [190]);
    s.expect_effect(foe, Ef::CRYSTAL_NOVA);
    assert!(s.view(foe).move_speed < ms0 && s.view(foe).attack_speed == as0 - 75);

    // Flying vision persists when CM moves 2500u away; basic dispel removes slow.
    s.hero(c).at(arena_east(-2500)).hold();
    s.advance(100.ms());
    assert!(s.view_of(c).seat_hero(foe).is_some());
    s.hero(c).at(ARENA_WEST).hold();
    s.activate_lotus(foe);
    s.wait_effect_end(foe, Ef::CRYSTAL_NOVA);

    // L15L (-4.5s CD -> 3.5s) & L25L (+300 dmg -> 409 after 27% MR).
    s.hero(c)
        .level(25)
        .talent(Talent::CrystalNovaCooldown)
        .talent(Talent::CrystalNovaDamage)
        .refresh_hero(true, true);
    assert_eq!(cast_on_hits(&mut s, c, Ab::CRYSTAL_NOVA, fpos, foe), [409]);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(c).ability_cooldown_remaining(Ab::CRYSTAL_NOVA),
        3.5.s(),
        "L15L CD"
    );
}

#[test]
fn frostbite_root_disarm_true_sight_dot_creep_4x_and_talents() {
    let (mut s, [c, foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(15)
            .learn(Ab::FROSTBITE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::SHADOW_BLADE)
            .held(),
    ])
    .build();
    s.all_vision(false);
    let m1 = s.checkpoint();
    s.hero(c).cast_on(Ab::FROSTBITE, foe).until_cast();
    s.expect_effect(foe, Ef::FROSTBITE);
    assert!(s.view(foe).is_rooted() && s.view(foe).is_disarmed());
    s.hero(foe).use_item(ItemId::SHADOW_BLADE);
    s.advance(0.6.s());
    assert!(s.view_of(c).seat_hero(foe).is_some());
    s.all_vision(true);

    s.wait_effect_end(foe, Ef::FROSTBITE);
    assert_eq!(ab_hits(&s, c, m1, foe, Ab::FROSTBITE), [19; 12]);
    // All-vision lifts the fog, not invisibility: Pudge is a target again once he shows.
    s.wait_for_status_end(foe, StatusFlags::INVISIBLE, 15.s());

    // Lane creep takes 4x damage (100/beat).
    let creep = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(300));
    s.unit(creep).hold();
    let mc = s.checkpoint();
    s.hero(c)
        .refresh_hero(true, true)
        .cast_on(Ab::FROSTBITE, creep)
        .until_cast();
    s.advance(0.35.s());
    assert_eq!(ab_hits(&s, c, mc, creep, Ab::FROSTBITE)[0], 100);

    // Linken's Sphere blocks Frostbite.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(c)
        .refresh_hero(true, true)
        .cast_on(Ab::FROSTBITE, foe)
        .until_cast();
    s.expect_no_effect(foe, Ef::FROSTBITE);

    // L15R (+100 cast range: 600 -> 700) & L25R (+1.0s duration: 3s -> 4s).
    s.hero(c)
        .at(ARENA_WEST)
        .level(25)
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(arena_east(650)).hold();
    s.hero(c).cast_on(Ab::FROSTBITE, foe).until_cast();
    assert!(s.view(c).pos.x > ARENA_WEST.x);
    s.wait_effect_end(foe, Ef::FROSTBITE);
    s.hero(foe).at(arena_east(1500)).hold();
    s.hero(c)
        .stop()
        .at(ARENA_WEST)
        .hold()
        .talent(Talent::FrostbiteCastRange)
        .talent(Talent::FrostbiteDuration)
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(arena_east(650)).hold();
    s.hero(c).cast_on(Ab::FROSTBITE, foe).until_cast();
    assert_eq!(s.view(c).pos, ARENA_WEST);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(foe).effect_duration(Ef::FROSTBITE).unwrap(),
        4.s(),
        "L25R 4s"
    );
}

#[test]
fn arcane_aura_global_proximity_self_amp_death_and_break() {
    let (mut s, [c, _, near, far]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN).level(7).held(),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::rad(HeroId::SVEN).east(400).held(),
        Seat::rad(HeroId::SVEN).east(3000).held(),
    ])
    .build();
    let (n0, f0, c0) = (
        s.view(near).mana_regen,
        s.view(far).mana_regen,
        s.view(c).mana_regen,
    );
    s.hero(c).learn(Ab::BRILLIANCE_AURA, 4);
    s.wait_effect(near, Ef::BRILLIANCE_AURA_EFFECT);
    s.wait_effect(far, Ef::BRILLIANCE_AURA_EFFECT);
    let (ng, fg) = (s.view(near).mana_regen - n0, s.view(far).mana_regen - f0);
    assert!(ng > fg * fx(2) && s.view(c).mana_regen > c0 + ng);

    s.apply_silver_edge_break(c);
    s.advance(150.ms());
    assert_eq!((s.view(far).mana_regen, s.view(c).mana_regen), (f0, c0));
    s.wait_status_end(c, StatusFlags::BROKEN);
    s.wait_effect(near, Ef::BRILLIANCE_AURA_EFFECT);

    s.hero(c).suicide();
    s.wait_death(c);
    s.wait_effect_end(near, Ef::BRILLIANCE_AURA_EFFECT);
    assert_eq!(s.view(near).mana_regen, n0);

    let (mut s2, [sven, _]) = duel(HeroId::SVEN, HeroId::PUDGE, 400, 1, &[]);
    s2.advance(200.ms());
    s2.expect_no_effect(sven, Ef::BRILLIANCE_AURA_EFFECT);
}

#[test]
fn glacial_guard_innate_barrier_scaling_soak_dispel_break_and_l20_talent() {
    let (mut s, [c, oracle]) = duel(
        HeroId::CRYSTAL_MAIDEN,
        HeroId::ORACLE,
        400,
        10,
        &[(Ab::CRYSTAL_NOVA, 4)],
    );
    s.hero(oracle).level(7).learn(Ab::FORTUNES_END, 4);
    let dispel = |s: &mut TestServer| {
        s.hero(oracle)
            .refresh_hero(true, true)
            .cast_on(Ab::FORTUNES_END, c)
            .until_cast()
            .stop();
        s.wait_until(1.5.s(), "barrier dispelled", |s| {
            s.view(c).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER) == 0
        });
    };

    // L10: 50% of 175 mana = 87 physical barrier; soaks physical attack with 0 HP loss.
    let opos = s.view(oracle).pos;
    s.hero(c).cast_on(Ab::CRYSTAL_NOVA, opos).until_cast();
    assert_eq!(s.view(c).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER), 87);
    let hp0 = s.view(c).hp;
    s.hero(oracle).attack(c);
    s.wait_until(2.s(), "barrier absorbs attack", |s| {
        s.view(c).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER) < 87
    });
    s.hero(oracle).hold();
    assert_eq!(s.view(c).hp, hp0);
    dispel(&mut s);

    // L20R (+20% mana multiplier) and Break suppression.
    s.hero(c)
        .level(20)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_NOVA, opos)
        .until_cast();
    let b20 = s.view(c).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER);
    dispel(&mut s);
    s.hero(c)
        .talent(Talent::GlacialGuardManaMultiplier)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_NOVA, opos)
        .until_cast();
    assert_eq!(
        s.view(c).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER),
        b20 + 175 * 20 / 100
    );

    dispel(&mut s);
    s.apply_silver_edge_break(c);
    s.hero(c)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_NOVA, opos)
        .until_cast();
    assert_eq!(s.view(c).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER), 0);
}

#[test]
fn freezing_field_channel_slow_explosions_scepter_mobile_frostbite_and_stop_bar() {
    let (mut s, [c, foe]) = cm(300, 20, &[(Ab::FROSTBITE, 4), (Ab::FREEZING_FIELD, 3)]);
    s.hero(c).talent(Talent::FreezingFieldDamage);
    s.hero(foe).level(25).item(ItemId::HEART);

    let m1 = s.checkpoint();
    s.hero(c).cast(Ab::FREEZING_FIELD).until_cast();
    s.advance(1.5.s());
    assert!(s.view(c).is_channeling());
    s.expect_effect(foe, Ef::FREEZING_FIELD_SLOW);
    s.hero(c).stop();
    s.advance(100.ms());
    assert!(!s.view(c).is_channeling());

    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::FREEZING_FIELD)
        .until_cast();
    wait_ab_hits(&mut s, c, m1, foe, Ab::FREEZING_FIELD, 4.s());
    s.hero(c).stop();

    // Scepter: mobile (-75% MS), swaps FREEZING_FIELD_STOP onto bar, applies Frostbite after 2.0s.
    s.hero(c).scepter().refresh_hero(true, true);
    assert!(
        s.view(c).try_ability(Ab::FREEZING_FIELD_STOP).is_none()
            && s.view(c).ability(Ab::FREEZING_FIELD).visible
    );
    let (c0, ms0) = (s.view(c).pos, s.view(c).move_speed);
    s.hero(c).cast(Ab::FREEZING_FIELD).until_cast();
    assert!(s.view(c).move_speed < ms0);
    assert!(
        s.view(c).ability(Ab::FREEZING_FIELD_STOP).visible
            && !s.view(c).ability(Ab::FREEZING_FIELD).visible
    );

    s.hero(c).move_to(offset(c0, 0, 300));
    s.advance(1.6.s());
    s.expect_no_effect(foe, Ef::FROSTBITE);
    s.wait_effect(foe, Ef::FROSTBITE);
    assert_ne!(s.view(c).pos, c0);

    s.hero(c).cast(Ab::FREEZING_FIELD_STOP).until_cast();
    assert!(
        s.view(c).try_ability(Ab::FREEZING_FIELD_STOP).is_none()
            && s.view(c).ability(Ab::FREEZING_FIELD).visible
    );

    // Enemy stun interrupts Scepter Freezing Field.
    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::FREEZING_FIELD)
        .until_cast();
    assert!(s.view(c).ability(Ab::FREEZING_FIELD_STOP).visible);
    s.hero(foe).stun(c, 1.s());
    s.advance(150.ms());
    assert!(s.view(c).try_ability(Ab::FREEZING_FIELD_STOP).is_none());
}

#[test]
fn crystal_clone_slide_during_channel_shatter_expiry_and_item_refusals() {
    let items = [
        ItemId::HAND_OF_MIDAS,
        ItemId::HELM_OF_THE_DOMINATOR,
        ItemId::HELM_OF_THE_OVERLORD,
    ];
    let (mut s, [c, foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(12)
            .skills(&[
                (Ab::CRYSTAL_NOVA, 4),
                (Ab::FROSTBITE, 4),
                (Ab::FREEZING_FIELD, 2),
            ])
            .shard()
            .held(),
        Seat::dire(HeroId::PUDGE).east(250).items(items).passive(),
    ])
    .build();
    let start = s.view(c).pos;
    s.hero(c).cast(Ab::FREEZING_FIELD).until_cast();
    assert!(s.view(c).is_channeling());
    s.hero(c)
        .cast_on(Ab::CRYSTAL_CLONE, offset(start, 0, 500))
        .until_cast();
    s.advance(0.5.s());
    assert!(s.view(c).is_channeling() && dist_units(s.view(c).pos, start) == 275);
    s.hero(c).stop();

    let clone = find_clone(&s, c).unwrap_or_else(|| {
        s.wait_effect_end(foe, Ef::FROSTBITE);
        s.hero(c)
            .at(ARENA_WEST)
            .hold()
            .refresh_hero(true, true)
            .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, 500))
            .until_cast();
        find_clone(&s, c).expect("Crystal Clone")
    });
    assert_eq!(s.unit_view(clone).max_hp, 150);

    // Statue rejects Midas, Dominator, and Overlord.
    let cpos = s.unit_view(clone).pos;
    let fid = s
        .view_of(foe)
        .units()
        .find(|u| u.team == Team::Radiant && dist_units(u.pos, cpos) <= 10)
        .unwrap()
        .id;
    let g0 = s.player(foe).gold();
    for it in items {
        s.hero(foe).use_item_on(it, fid);
        s.advance(0.3.s());
    }
    assert!(
        s.try_unit_view(clone).is_some()
            && s.unit_view(clone).team == Team::Radiant
            && s.player(foe).gold() == g0
    );

    // Shattering own clone Frostbites nearby foe; 5s expiry shatters and Frostbites too.
    s.hero(c).stop().cast_on(Ab::FROSTBITE, clone).until_cast();
    s.wait_gone(clone);
    s.expect_effect(foe, Ef::FROSTBITE);

    s.wait_effect_end(foe, Ef::FROSTBITE);
    let cpos2 = s.view(c).pos;
    s.hero(c)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_CLONE, offset(cpos2, 0, 500))
        .until_cast();
    let clone2 = find_clone(&s, c).expect("2nd clone");
    let p2 = s.unit_view(clone2).pos;
    s.hero(foe).at(east(p2, 200)).hold();
    s.wait_until(5.5.s(), "clone expires and Frostbites", |s| {
        s.try_unit_view(clone2).is_none() && s.view(foe).has_effect(Ef::FROSTBITE)
    });
}

#[test]
fn drafted_scepter_freezing_field_requires_learned_frostbite_and_edda_nova() {
    for (first, rank) in [(Ab::WARCRY, 0), (Ab::FROSTBITE, 0), (Ab::FROSTBITE, 4)] {
        let (mut s, [sven, foe]) = TestServer::builder()
            .arena_defaults()
            .ability_draft(vec![
                DraftedKit::new(
                    SlotId(0),
                    vec![
                        first,
                        Ab::CRYSTAL_NOVA,
                        Ab::BRILLIANCE_AURA,
                        Ab::FREEZING_FIELD,
                    ],
                ),
                DraftedKit::new(
                    SlotId(1),
                    vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
                ),
            ])
            .seats([
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(Ab::FREEZING_FIELD, 1)
                    .scepter(),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(arena_east(350))
                    .level(25)
                    .item(ItemId::HEART),
            ])
            .build();
        s.hero(sven).hold();
        s.hero(foe).hold();
        if rank > 0 {
            s.hero(sven).learn(Ab::FROSTBITE, rank);
        }
        s.hero(sven).cast(Ab::FREEZING_FIELD).until_cast();
        s.advance(2.4.s());
        s.expect_effect(foe, Ef::FREEZING_FIELD_SLOW);
        assert_eq!(s.view(foe).has_effect(Ef::FROSTBITE), rank > 0);
    }

    let (mut s, [c, foe]) = cm(500, 15, &[(Ab::CRYSTAL_NOVA, 4)]);
    let fpos = s.view(foe).pos;
    s.hero(c)
        .item("item_eldwurms_edda")
        .consume_edda(Ab::CRYSTAL_NOVA)
        .cast_on(Ab::CRYSTAL_NOVA, fpos)
        .until_cast();
    s.expect_effect(foe, Ef::CRYSTAL_NOVA);
}

#[test]
fn crystal_clone_does_not_apply_unlearned_frostbite_when_enemy_destroys_it() {
    let (mut s, [c, lina]) = duel(HeroId::CRYSTAL_MAIDEN, HeroId::LINA, 250, 1, &[]);
    s.hero(c).shard();
    s.hero(lina)
        .item(ItemId::DAGON_2)
        .root_self(10.s())
        .disarm_self(10.s());
    assert_eq!(s.view(c).ability_level(Ab::FROSTBITE), Some(0));
    s.hero(c)
        .cast_on(Ab::CRYSTAL_CLONE, arena_east(-240))
        .until_cast();
    s.advance(500.ms());
    let cid = s
        .view_of(lina)
        .units()
        .find(|u| u.effects.iter().any(|e| e.id == Ef::CRYSTAL_CLONE_STATUE))
        .unwrap()
        .id;
    s.hero(lina).use_item_on(ItemId::DAGON_2, cid).until_cast();
    s.advance(350.ms());
    assert!(s.view_of(lina).unit(cid).is_none_or(|u| u.hp == 0));
    s.expect_no_effect(lina, Ef::FROSTBITE);
}

#[test]
fn crystal_maiden_glacial_guard_barriers_keep_independent_eight_second_durations() {
    let (mut s, [c, axe]) = pduel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE, 250, 18, &[]);
    s.hero(c)
        .max_abilities()
        .cast_on(Ab::FROSTBITE, axe)
        .until_cast();
    s.advance(0.5.s());
    let b1 = s.view(c).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER);
    assert!(b1 > 0);

    s.advance(5.s());
    let apos = s.view(axe).pos;
    s.hero(c).cast_on(Ab::CRYSTAL_NOVA, apos).until_cast();
    s.advance(0.5.s());
    let b2 = s
        .view(c)
        .barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER)
        .saturating_sub(b1);
    assert!(b2 > 0);

    s.advance(3.5.s());
    assert_eq!(s.view(c).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER), b2);
}

#[test]
fn crystal_maiden_arcane_aura_grants_mana_regen_to_allied_lane_creeps() {
    let (mut s, [c, _]) = duel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE, 250, 1, &[]);
    let ranged = s.spawn_demo_lane_creep(
        c,
        Team::Radiant,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        arena_east(-100),
    );
    let mr0 = s.unit_view(ranged).mana_regen;
    s.hero(c).level(11).max_abilities();
    s.wait_until(2.s(), "creep mana regen", |s| {
        s.unit_view(ranged).mana_regen > mr0
    });
    let close = [12, 18, 24, 30].map(|n| Fixed::from_ratio(n, 10));
    let lvl = usize::from(s.view(c).ability_level(Ab::BRILLIANCE_AURA).unwrap());
    // Aura MP/s is paid in thirty truncated Q16.16 steps.
    assert_eq!(
        s.unit_view(ranged).mana_regen - mr0,
        close[lvl - 1].mul_ratio(1, 30).mul_ratio(30, 1)
    );
}

#[test]
fn crystal_maiden_scepter_freezing_field_frostbites_enemy_only_once() {
    let (mut s, [c, axe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE)
            .at(ARENA_EAST)
            .level(18)
            .max_abilities()
            .items([ItemId::HEART; 3]),
    ])
    .build();
    s.hero(c)
        .invulnerable(true)
        .cast(Ab::FREEZING_FIELD)
        .until_cast();
    let (apps, prev) = (Cell::new(0u32), Cell::new(None::<Duration>));
    let (stop, mut next_heal) = (s.game_time() + 6.s(), s.game_time() + 1.s());
    while s.game_time() < stop {
        let seg = next_heal.min(stop);
        let _ = s.observe_until(
            "observe Frostbite applications",
            |s| {
                match s.view(axe).effect_remaining(Ef::FROSTBITE) {
                    Some(rem) => {
                        if prev.get().is_none_or(|p| rem > p + 300.ms()) {
                            apps.set(apps.get() + 1);
                        }
                        prev.set(Some(rem));
                    }
                    None => prev.set(None),
                }
                false
            },
            |s| s.game_time() >= seg,
        );
        s.hero(axe).set_pools(100, 100);
        next_heal += 1.s();
    }
    assert_eq!(apps.get(), 1);
}

/// Refutes the DOTA_BUG candidate that Dota 7.42a slides Crystal Clone past its hop: on ground
/// where Dota keeps the hero, it slides exactly `hop_distance` 275 units, as DotaOSS does (the 304
/// came from the old arena spot, where Dota first moved the hero off blocked ground).
#[test]
fn crystal_clone_slides_its_hop_distance() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [cm, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .shard()
            .facing(arena_east(600))
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, arena_east(600))
        .until_cast();
    s.advance(600.ms());
    s.observe(cm).pos.assert_eq(arena_east(275));
}

/// Dota phases Crystal Maiden while Crystal Clone slides her.
/// `crates/dotaoss_server/src/game/systems/crystal_maiden.rs:427` schedules the slide without
/// the associated collision state. Rule class is forced-movement collision.
#[test]
fn dotaoss_bug_crystal_clone_phases_crystal_maiden_during_the_slide() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [maiden]) =
        TestServer::arena([Seat::rad(HeroId::CRYSTAL_MAIDEN).shard().passive()]).build();
    s.hero(maiden)
        .cast_on(Ab::CRYSTAL_CLONE, arena_east(275))
        .until_cast();
    s.advance(100.ms());
    s.observe(maiden).phased.assert_true();
}

/// Dota starts Freezing Field Stop's one-second cooldown as the upgraded field activates.
/// `crates/dotaoss_server/src/game/systems/crystal_maiden.rs:232` applies the field without
/// starting the stop ability's cooldown. Rule class is companion ability activation.
#[test]
fn dotaoss_bug_freezing_field_stop_starts_on_cooldown() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [maiden]) = TestServer::arena([Seat::rad(HeroId::CRYSTAL_MAIDEN)
        .level(6)
        .learn(Ab::FREEZING_FIELD, 1)
        .scepter()
        .passive()])
    .build();
    s.hero(maiden).cast(Ab::FREEZING_FIELD).until_cast();
    s.advance(166.ms());
    s.observe(maiden)
        .ability(Ab::FREEZING_FIELD_STOP)
        .cooldown
        .assert_gt(0.s());
}
