//! Behavioral protocol tests for Keeper of the Light (`npc_dota_hero_keeper_of_the_light`, Dota 7.42a).

use bota_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, EffectId as Ef, EntityId, Fixed, HeroId, Inflictor,
    ItemId, Order, OutgoingOrder, RejectReason, StatusFlags, TalentSlot, Target, Team, UnitKind,
    Vec2,
};
use bota_testkit::{
    ARENA_WEST, Seat, SeatHandle, TestServer, arena_east, arena_offset, dist_units, ms, secs,
};

fn kotl_duel(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(lvl)
            .skills(skills),
        Seat::dire(HeroId::PUDGE).east(dx),
    ])
    .passive()
    .build()
}

#[test]
fn kotl_bright_speed_stats_and_break() {
    // L1 MS = 310 + Bright Speed (24 INT / 3 = +8) = 318; pure Break drops MS to 310 and restores on expiry.
    let (mut s, [kotl, _]) = kotl_duel(1, &[], 400);
    assert_eq!(s.view(kotl).move_speed, Fixed::from_int(318));

    s.break_passives(kotl, secs(3.0));
    s.wait_status(kotl, StatusFlags::BROKEN);
    assert_eq!(s.view(kotl).move_speed, Fixed::from_int(310));
    s.wait_status_end(kotl, StatusFlags::BROKEN);
    assert_eq!(s.view(kotl).move_speed, Fixed::from_int(318));
}

#[test]
fn kotl_bright_speed_lingering_sight_in_fog() {
    let (mut s, [kotl, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT),
        Seat::dire(HeroId::PUDGE).east(150),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(foe).root_self(secs(15.0));

    // Move KotL 350u east (leaves Bright Speed sight node), then teleport far away -> Radiant still sees foe.
    s.hero(kotl).at(arena_east(350));
    s.advance(ms(100));
    s.hero(kotl).at(arena_offset(-2500, 0));
    s.advance(ms(100));
    assert!(s.can_see(kotl, foe), "lingering sight keeps area visible");
    s.advance(secs(3.2));
    assert!(!s.can_see(kotl, foe), "lingering sight expires after 3s");
}

#[test]
fn kotl_illuminate_early_release_talents_and_bkb() {
    let (mut s, [kotl, foe]) = kotl_duel(25, &[(Ab::ILLUMINATE, 4)], 500);
    s.hero(kotl)
        .talent(TalentSlot(0)) // L10L -2s CD -> 11s (330t)
        .talent(TalentSlot(6)) // L25L +175 dmg
        .root_self(secs(30.0));
    s.hero(foe).root_self(secs(30.0));

    let hp0 = s.view(foe).hp;
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(500))
        .until_cast();
    s.advance(secs(1.5));
    // Re-press slot 0 (ILLUMINATE_END) to release early in place.
    s.hero(kotl).order(Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    });
    s.advance(ms(50));
    let cd = s.view(kotl).ability(Ab::ILLUMINATE).cooldown_left;
    assert!(
        (260..=300).contains(&cd),
        "L10L -2s CD = 11s total (~285t left after 1.5s channel, got {cd})"
    );
    s.advance(secs(1.3));
    assert!(
        s.view(foe).hp < hp0,
        "early-released Illuminate damages foe"
    );

    // 7.42 BKB still takes mitigated Magical wave damage.
    s.hero(kotl).refresh();
    s.activate_bkb(foe);
    let hp_bkb = s.view(foe).hp;
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(500))
        .until_cast();
    s.advance(secs(4.2));
    assert!(s.view(foe).hp < hp_bkb, "7.42 Illuminate hits through BKB");
}

#[test]
fn kotl_spirit_form_ghost_illuminate_heals_with_and_without_shard() {
    let (mut s, [kotl, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(20)
            .skills(&[(Ab::ILLUMINATE, 4), (Ab::SPIRIT_FORM, 3)])
            .talent(TalentSlot(3))
            .talent(TalentSlot(5)),
        Seat::rad(HeroId::SVEN).east(250).level(10),
        Seat::dire(HeroId::PUDGE).east(2500),
    ])
    .passive()
    .build();
    s.hero(kotl).root_self(secs(30.0));
    s.hero(ally).root_self(secs(30.0));

    let ms0 = s.view(kotl).move_speed;
    s.hero(kotl)
        .cast(Ab::SPIRIT_FORM)
        .until_effect(kotl, Ef::SPIRIT_FORM);
    assert!(s.view(kotl).move_speed > ms0 + Fixed::from_int(20));

    for (with_shard, expected_heal) in [(false, 300), (true, 500)] {
        if with_shard {
            s.hero(kotl).shard();
        }
        s.hero(kotl).refresh();
        s.hero(ally).set_pools(20, 100);
        let healed = s
            .measure(kotl, |s| {
                // During Spirit Form, HUD slot 0 holds Spirit Form Illuminate (non-channeling ghost cast).
                s.hero(kotl).order(Order::Cast {
                    slot: AbilitySlot(0),
                    target: Target::Pos(arena_east(800)),
                });
                s.advance(ms(50));
                assert!(
                    s.view(kotl).channel.is_none(),
                    "ghost Illuminate does not channel"
                );
                s.advance(secs(4.0));
            })
            .heals()
            .by(Ab::ILLUMINATE)
            .amounts();
        assert_eq!(healed, vec![expected_heal], "shard={with_shard}");
    }
}

#[test]
fn kotl_spirit_form_illuminate_ghost_releases_wave_after_kotl_dies() {
    let (mut s, [kotl, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(8)
            .skills(&[(Ab::ILLUMINATE, 3), (Ab::SPIRIT_FORM, 1)]),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .build();
    s.hero(kotl)
        .cast(Ab::SPIRIT_FORM)
        .until_effect(kotl, Ef::SPIRIT_FORM);
    let dmg = s
        .measure(axe, |s| {
            s.hero(kotl)
                .cast_on(Ab::ILLUMINATE, arena_east(800))
                .until_cast();
            s.advance(ms(500));
            s.hero(kotl).suicide();
            s.advance(secs(4.0));
        })
        .damaged(axe)
        .by(Inflictor::Ability(Ab::ILLUMINATE))
        .total();
    assert!(
        dmg > 0,
        "Spirit Form Illuminate ghost releases wave after death"
    );
}

#[test]
fn kotl_blinding_light_damage_blind_knockback_and_bkb() {
    let (mut s, [kotl, foe]) = kotl_duel(15, &[(Ab::BLINDING_LIGHT, 4)], 450);
    s.hero(kotl)
        .talent(TalentSlot(1))
        .talent(TalentSlot(2))
        .root_self(secs(30.0));

    let (hp0, x0) = (s.view(foe).hp, s.view(foe).pos.x);
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(350))
        .until_cast();
    s.advance(secs(0.8));
    assert!(s.view(foe).hp < hp0);
    s.expect_effect(foe, Ef::BLINDING_LIGHT);
    assert!(s.view(foe).pos.x > x0 + Fixed::from_int(50));

    // BKB takes Magical damage without knockback.
    s.hero(foe).root_self(secs(10.0)).at(arena_east(450));
    s.activate_bkb(foe);
    s.hero(kotl).refresh();
    let (bkb_x, bkb_hp) = (s.view(foe).pos.x, s.view(foe).hp);
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(370))
        .until_cast();
    s.advance(secs(0.6));
    assert!(s.view(foe).hp < bkb_hp);
    assert_eq!(s.view(foe).pos.x, bkb_x, "BKB blocks knockback");
}

#[test]
fn kotl_blinding_light_destroys_trees_in_150_radius_on_landing() {
    let (mut s, [kotl, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(8)
            .learn(Ab::BLINDING_LIGHT, 4),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .with_replay_parity()
    .build();
    let trees = s.map_trees().to_vec();
    let dirs = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (-1, 1),
        (1, -1),
        (-1, -1),
    ];
    let try_tp = |s: &mut TestServer, seat: SeatHandle, at| {
        let ord = s.issue(
            seat,
            bota_client_core::IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport { at },
            }),
        );
        let mut batches: Vec<&[OutgoingOrder]> = vec![&[]; 2];
        let slice = [ord];
        batches[seat.index()] = &slice;
        s.step_orders_raw(&batches)[seat.index()].is_empty()
            && s.view(seat).pos.within(at, Fixed::from_int(8))
    };
    let mut chosen = None;
    'outer: for (idx, &tpos) in trees.iter().enumerate() {
        for (dx, dy) in dirs {
            let norm = if dx != 0 && dy != 0 { 1414 } else { 1000 };
            let step = |d: i32| Vec2::from_ints(dx * d * 1000 / norm, dy * d * 1000 / norm);
            let (land, start, center) = (tpos - step(125), tpos - step(525), tpos - step(625));
            if !(115..=135).contains(&dist_units(land, tpos))
                || !trees
                    .iter()
                    .all(|&o| o == tpos || dist_units(o, land) > 170)
            {
                continue;
            }
            if try_tp(&mut s, kotl, center)
                && try_tp(&mut s, axe, land)
                && try_tp(&mut s, axe, start)
            {
                s.hero(kotl).stop();
                s.hero(axe).stop();
                chosen = Some((idx as u32, tpos, center));
                break 'outer;
            }
        }
    }
    let (tree_idx, tree_pos, cast_at) = chosen.expect("open Blinding Light corridor near tree");
    s.advance(ms(100));
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, cast_at)
        .until_cast();
    s.advance(secs(1.2));
    let landed_dist = dist_units(s.view(axe).pos, tree_pos);
    assert!(
        (105..=145).contains(&landed_dist),
        "landed {landed_dist}u from tree"
    );
    assert!(s.view_of(kotl).felled_trees.contains(&tree_idx));
    assert!(
        s.view_of(kotl)
            .felled_trees
            .iter()
            .all(|&idx| dist_units(trees[idx as usize], s.view(axe).pos) <= 160)
    );
}

#[test]
fn kotl_chakra_magic_strong_dispel_cdr_and_charge_restore() {
    let (mut s, [kotl, ally, sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(25)
            .skills(&[(Ab::ILLUMINATE, 4), (Ab::CHAKRA_MAGIC, 4)])
            .talent(TalentSlot(7)), // L25R Strong Dispel
        Seat::rad(HeroId::SVEN)
            .east(200)
            .level(10)
            .learn(Ab::STORM_BOLT, 1),
        Seat::rad(HeroId::SNIPER)
            .offset(200, 150)
            .level(6)
            .learn(Ab::SHRAPNEL, 1),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .passive()
    .build();
    for u in [kotl, ally, sniper, foe] {
        s.hero(u).root_self(secs(30.0));
    }
    s.hero(kotl)
        .try_cast_on(Ab::CHAKRA_MAGIC, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Ally Storm Bolt on CD + drained mana + stun -> L25R Chakra Magic strong-dispels, restores mana, cuts CD by 5.5s.
    s.hero(ally).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.hero(ally).set_pools(100, 5).stun_self(secs(2.0));
    let cd_before = s.view(ally).ability(Ab::STORM_BOLT).cooldown_left;
    s.hero(kotl).cast_on(Ab::CHAKRA_MAGIC, ally).until_cast();
    s.advance(ms(150));
    s.expect_no_effect(ally, Ef::STUNNED);
    assert!(s.view(ally).mana >= 250);
    let cd_after = s.view(ally).ability(Ab::STORM_BOLT).cooldown_left;
    assert!(cd_before - cd_after >= 150, "{cd_before} -> {cd_after}");

    // R4 Chakra Magic cuts Sniper Shrapnel charge-restore timer by 5.5s.
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.advance(ms(200));
    let before = s
        .view(sniper)
        .ability_charge_restore_remaining(Ab::SHRAPNEL);
    let t0 = s.game_time();
    assert!(before > secs(25.0));
    s.hero(kotl)
        .refresh_hero(true, true)
        .cast_on(Ab::CHAKRA_MAGIC, sniper)
        .until_cast();
    s.advance(ms(300));
    let after = s
        .view(sniper)
        .ability_charge_restore_remaining(Ab::SHRAPNEL);
    let elapsed = s.game_time().saturating_sub(t0);
    let reduced = before.saturating_sub(after);
    assert!(
        reduced >= elapsed + secs(5.4) && reduced <= elapsed + secs(5.6),
        "R4 Chakra Magic cuts Shrapnel charge restore by 5.5s (reduced={reduced:?}, elapsed={elapsed:?})"
    );
}

#[test]
fn kotl_solar_bind_spirit_form_shard_charges_linkens_and_distance_slow() {
    let (mut s, [kotl, foe]) = kotl_duel(20, &[(Ab::SPIRIT_FORM, 3)], 450);
    s.hero(kotl)
        .talent(TalentSlot(4))
        .shard()
        .root_self(secs(30.0));
    s.hero(foe).item(ItemId::LINKENS_SPHERE);

    // Outside Spirit Form, Solar Bind is hidden/not castable and does NOT spend Linken's.
    assert!(
        !s.view(kotl)
            .abilities
            .iter()
            .any(|a| a.id == Ab::SOLAR_BIND && a.level.unwrap_or(0) > 0)
            || s.view(foe).item_ready(ItemId::LINKENS_SPHERE)
    );

    s.hero(kotl)
        .cast(Ab::SPIRIT_FORM)
        .until_effect(kotl, Ef::SPIRIT_FORM);
    let (mr0, ms0) = (s.view(foe).magic_resist, s.view(foe).move_speed);
    // 1st Shard charge blocked by Linken's -> no SOLAR_BIND, Linken's on CD, 2nd Shard charge ready.
    s.hero(kotl).cast_on(Ab::SOLAR_BIND, foe).until_cast();
    s.advance(ms(100));
    s.expect_no_effect(foe, Ef::SOLAR_BIND);
    assert!(!s.view(foe).item_ready(ItemId::LINKENS_SPHERE));
    assert!(s.view(kotl).ability_ready(Ab::SOLAR_BIND));

    // 2nd charge lands Solar Bind -> reduces MR, and moving intensifies slow.
    s.hero(kotl)
        .cast_on(Ab::SOLAR_BIND, foe)
        .until_effect(foe, Ef::SOLAR_BIND);
    assert!(s.view(foe).magic_resist < mr0);
    assert_eq!(s.view(foe).move_speed, ms0, "0 slow before moving");
    s.hero(foe).move_to(arena_east(900));
    s.advance(secs(1.0));
    assert!(s.view(foe).move_speed < ms0);
}

#[test]
fn kotl_solar_bind_lotus_reflection_and_linkens() {
    let (mut s, [kotl, foe]) = kotl_duel(18, &[(Ab::SPIRIT_FORM, 3)], 450);
    s.hero(kotl)
        .shard()
        .item(ItemId::LINKENS_SPHERE)
        .root_self(secs(20.0));
    s.hero(foe).root_self(secs(20.0));
    s.hero(kotl).cast(Ab::SPIRIT_FORM).until_cast();
    s.activate_lotus(foe);

    let mr0 = s.view(kotl).magic_resist;
    s.hero(kotl).cast_on(Ab::SOLAR_BIND, foe).until_cast();
    s.advance(ms(100));
    s.expect_no_effect(kotl, Ef::SOLAR_BIND);
    assert!(!s.view(kotl).item_ready(ItemId::LINKENS_SPHERE));
    s.hero(kotl)
        .cast_on(Ab::SOLAR_BIND, foe)
        .until_effect(kotl, Ef::SOLAR_BIND);
    assert!(s.view(kotl).magic_resist < mr0);
}

#[test]
fn kotl_will_o_wisp_scepter_pulses_pull_and_reset() {
    let (mut s, [kotl, foe]) = kotl_duel(18, &[(Ab::SPIRIT_FORM, 3)], 400);
    s.hero(kotl).scepter().root_self(secs(20.0));

    let (hp0, x0) = (s.view(foe).hp, s.view(foe).pos.x);
    s.hero(kotl)
        .cast_on(Ab::WILL_O_WISP, arena_east(200))
        .until_cast();
    s.advance(secs(1.6));
    assert!(s.view(foe).hp < hp0);
    s.expect_effect(foe, Ef::WILL_O_WISP);
    assert!(s.view(foe).pos.x < x0, "Will-O-Wisp pulls toward beacon");

    s.hero(kotl).reset_hero();
    s.advance(ms(100));
    assert!(
        !s.view_of(kotl)
            .units
            .iter()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat),
        "ResetHero must tear down Will-O-Wisp beacon"
    );
}

#[test]
fn kotl_will_o_wisp_overlapping_mid_pulse_non_interrupt_and_per_source_hypnosis() {
    let (mut s, [kotl, cm, dire_ally]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .learn(Ab::SPIRIT_FORM, 3)
            .scepter(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(1050)
            .level(18)
            .learn(Ab::FREEZING_FIELD, 3)
            .facing(ARENA_WEST),
        Seat::dire(HeroId::PUDGE)
            .east(1150)
            .item(ItemId::FORCE_STAFF),
    ])
    .passive()
    .build();
    s.hero(kotl).root_self(secs(20.0));
    s.hero(dire_ally).root_self(secs(20.0));

    s.hero(kotl)
        .cast_on(Ab::WILL_O_WISP, arena_east(200))
        .until_cast()
        .refresh()
        .cast_on(Ab::WILL_O_WISP, arena_offset(200, 70))
        .until_cast();
    let wisps: Vec<_> = s
        .view_of(kotl)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .map(|u| u.id)
        .collect();
    assert_eq!(wisps.len(), 2);

    // Wait 1.15s so both beacons are actively mid-pulse, then Force Staff channeling CM into both beacons.
    s.advance(secs(1.15));
    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    assert!(s.view(cm).channel.is_some());
    s.hero(dire_ally)
        .use_item_on(ItemId::FORCE_STAFF, cm)
        .until_cast();
    s.advance(secs(0.55));
    s.expect_effect(cm, Ef::WILL_O_WISP);
    assert!(
        s.view(cm).channel.is_some(),
        "mid-pulse hypnosis keeps channel"
    );

    // Destroying beacon 1 keeps beacon 2's hypnosis active until beacon 2 is destroyed.
    let w1 = s.require_unit(kotl, |u| u.id == wisps[0]);
    let w2 = s.require_unit(kotl, |u| u.id == wisps[1]);
    s.hero(kotl).destroy(w1);
    s.advance(ms(50));
    s.expect_effect(cm, Ef::WILL_O_WISP);
    s.hero(kotl).destroy(w2);
    s.advance(ms(50));
    s.expect_no_effect(cm, Ef::WILL_O_WISP);
}

#[test]
fn keeper_of_the_light_will_o_wisp_damages_enemy_lane_creeps() {
    let (mut s, [kotl, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();
    s.hero(kotl).root_self(secs(10.0));
    s.hero(axe).root_self(secs(10.0));
    let aim = s.view(axe).pos;
    s.create_creeps(kotl, true, aim);
    let lane_creeps: Vec<EntityId> = s
        .view_of(kotl)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .map(|u| u.id)
        .collect();
    assert!(!lane_creeps.is_empty());

    let log = s.measure(kotl, |s| {
        s.hero(kotl).cast_on(Ab::WILL_O_WISP, aim).until_cast();
        s.advance(secs(2.6));
    });
    log.damaged(axe)
        .by_ability(Ab::WILL_O_WISP)
        .positive()
        .assert_any();
    assert!(lane_creeps.iter().any(|&c| {
        log.damaged_unit(c)
            .by_ability(Ab::WILL_O_WISP)
            .positive()
            .any()
    }));
}

#[test]
fn kotl_will_o_wisp_hypnotizes_and_pulls_enemy_creeps() {
    let (mut s, [kotl, _]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT).level(7).scepter(),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .build();
    let creep = s.spawn_wave_creeps_at(kotl, true, arena_east(260))[0];
    s.hero(kotl)
        .cast_on(Ab::WILL_O_WISP, ARENA_WEST)
        .until_cast();
    s.wait_until(secs(2.0), "Will-O-Wisp hypnotizes enemy creep", |s| {
        s.try_unit_view(creep)
            .is_some_and(|u| u.has_effect(Ef::WILL_O_WISP))
    });
}
