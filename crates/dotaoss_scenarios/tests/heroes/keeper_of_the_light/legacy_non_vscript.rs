//! Preserved legacy non-VScript tests for Keeper of the Light:
//! Fog-of-War Bright Speed lingering sight, Blinding Light 150u tree destruction with replay parity,
//! ResetHero beacon teardown, Chakra Magic wrong-target rejection, and Force Staff mid-pulse
//! Will-O-Wisp non-interrupt channel + per-source hypnosis.

use dotaoss_proto::{
    AbilityId as Ab, Cheat, EffectId as Ef, Fixed, HeroId, ItemId, Order, OutgoingOrder,
    RejectReason, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset, dist_units,
};

#[test]
fn kotl_legacy_bright_speed_lingering_sight_in_fog() {
    let (mut s, [kotl, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT),
        Seat::dire(HeroId::PUDGE).east(150),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(foe).root_self(15.s());

    s.hero(kotl).at(arena_east(350));
    s.advance(100.ms());
    s.hero(kotl).at(arena_offset(-2500, 0));
    s.advance(100.ms());
    assert!(s.can_see(kotl, foe), "lingering sight keeps area visible");
    s.advance(3.2.s());
    assert!(!s.can_see(kotl, foe), "lingering sight expires after 3s");
}

#[test]
fn kotl_legacy_blinding_light_destroys_trees_in_150_radius_on_landing() {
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
    let try_tp = |s: &mut TestServer, seat: dotaoss_testkit::SeatHandle, at| {
        let ord = s.issue(
            seat,
            dotaoss_client::IssuedOrder::hero(Order::Cheat {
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
            if !(124..=125).contains(&dist_units(land, tpos))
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
                chosen = Some((idx as u32, tpos, center, dist_units(land, tpos)));
                break 'outer;
            }
        }
    }
    let (tree_idx, tree_pos, cast_at, expected) =
        chosen.expect("open Blinding Light corridor near tree");
    s.advance(100.ms());
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, cast_at)
        .until_cast();
    s.advance(1.2.s());
    let landed_dist = dist_units(s.view(axe).pos, tree_pos);
    assert_eq!(landed_dist, expected);
    assert!(s.view_of(kotl).felled_trees.contains(&tree_idx));
    assert!(
        s.view_of(kotl)
            .felled_trees
            .iter()
            .all(|&idx| dist_units(trees[idx as usize], s.view(axe).pos) <= 160)
    );
}

#[test]
fn kotl_legacy_chakra_enemy_rejection_wisp_reset_and_overlapping_mid_pulse_non_interrupt() {
    // 1. Chakra Magic rejects enemy target with WrongTargetKind, and ResetHero tears down Will-O-Wisp.
    let (mut s, [kotl, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .skills(&[(Ab::CHAKRA_MAGIC, 4), (Ab::SPIRIT_FORM, 3)])
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.hero(kotl).root_self(20.s());
    s.hero(kotl)
        .try_cast_on(Ab::CHAKRA_MAGIC, foe)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(kotl)
        .cast_on(Ab::WILL_O_WISP, arena_east(200))
        .until_cast();
    s.hero(kotl).reset_hero();
    s.advance(100.ms());
    assert!(
        !s.view_of(kotl)
            .units
            .iter()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat),
        "ResetHero must tear down Will-O-Wisp beacon"
    );

    // 2. Two overlapping Will-O-Wisp beacons: Force Staff mid-pulse does not interrupt CM channel,
    //    and destroying beacon 1 keeps beacon 2's hypnosis active until beacon 2 is destroyed.
    let (mut s2, [k2, cm, dire_ally]) = TestServer::arena([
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
    s2.hero(k2).root_self(20.s());
    s2.hero(dire_ally).root_self(20.s());
    s2.hero(k2)
        .cast_on(Ab::WILL_O_WISP, arena_east(200))
        .until_cast()
        .refresh()
        .cast_on(Ab::WILL_O_WISP, arena_offset(200, 70))
        .until_cast();
    let wisps: Vec<_> = s2
        .view_of(k2)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .map(|u| u.id)
        .collect();
    assert_eq!(wisps.len(), 2);

    s2.advance(1.15.s());
    s2.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    assert!(s2.view(cm).channel.is_some());
    s2.hero(dire_ally)
        .use_item_on(ItemId::FORCE_STAFF, cm)
        .until_cast();
    s2.advance(0.55.s());
    s2.expect_effect(cm, Ef::WILL_O_WISP);
    assert!(
        s2.view(cm).channel.is_some(),
        "mid-pulse hypnosis keeps channel"
    );

    let w1 = s2.require_unit(k2, |u| u.id == wisps[0]);
    let w2 = s2.require_unit(k2, |u| u.id == wisps[1]);
    s2.hero(k2).destroy(w1);
    s2.advance(50.ms());
    s2.expect_effect(cm, Ef::WILL_O_WISP);
    s2.hero(k2).destroy(w2);
    s2.advance(50.ms());
    s2.expect_no_effect(cm, Ef::WILL_O_WISP);

    // 3. R4 Chakra Magic cuts Sniper Shrapnel charge-restore timer by 5.5s (non-VScript charge-restore read).
    let (mut s3, [k3, sniper, _]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(10)
            .skills(&[(Ab::CHAKRA_MAGIC, 4)]),
        Seat::rad(HeroId::SNIPER)
            .offset(200, 150)
            .level(6)
            .learn(Ab::SHRAPNEL, 1),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .passive()
    .build();
    s3.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s3.advance(200.ms());
    let before = s3
        .view(sniper)
        .ability_charge_restore_remaining(Ab::SHRAPNEL);
    let t0 = s3.game_time();
    assert!(before > 25.s());
    s3.hero(k3)
        .refresh_hero(true, true)
        .cast_on(Ab::CHAKRA_MAGIC, sniper)
        .until_cast();
    s3.advance(300.ms());
    let after = s3
        .view(sniper)
        .ability_charge_restore_remaining(Ab::SHRAPNEL);
    let elapsed = s3.game_time().saturating_sub(t0);
    let reduced = before.saturating_sub(after);
    assert!(
        reduced >= elapsed + 5.4.s() && reduced <= elapsed + 5.6.s(),
        "R4 Chakra Magic cuts Shrapnel charge restore by 5.5s (reduced={reduced:?}, elapsed={elapsed:?})"
    );
}
