//! Pudge (`npc_dota_hero_pudge`) black-box causal E2E tests (covers legacy `pudge.rs` and
//! `pudge_talents.rs`).

use std::cell::Cell;

use dotaoss_core::{Dec, Ms, NeutralKind, rules};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EntityId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ItemSlot, Order, RejectReason, RuneKind, StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, IntoItem, PlayerSnap, Seat, SeatHandle, TeamView, TestServer,
    arena_east, dist_units,
};

use dotaoss_scenarios::helpers::{
    HOME, RIVER, arena, assert_no_dmg_by, dmg_by, fx, home_at, home_dx, pt, solo_mid,
};

fn pudge() -> Seat {
    Seat::rad(HeroId::PUDGE).at(HOME)
}

fn sf(dx: i32) -> Seat {
    Seat::dire(HeroId::SHADOW_FIEND).at(home_dx(dx))
}

fn pudge_spec_duel(p: Seat, foe: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([p, foe]).with_spectator().build()
}

fn hook_duel(foe_dx: i32) -> (TestServer, [SeatHandle; 2]) {
    pudge_spec_duel(pudge().learn(Ab::MEAT_HOOK, 1), sf(foe_dx))
}

fn shop_world(p: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .no_creeps()
        .with_spectator()
        .seats([p, sf(3000)])
        .build()
}

fn is_lane_creep(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::CreepMelee
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepRanged
            | UnitKind::CreepSiege
    )
}

fn hook_projectiles(s: &TestServer) -> usize {
    s.full_view()
        .projectiles
        .iter()
        .filter(|p| p.inflictor == Some(Inflictor::Ability(Ab::MEAT_HOOK)))
        .count()
}

fn hook_flying(s: &TestServer) -> bool {
    hook_projectiles(s) > 0
}

fn wait_hook_launched(s: &mut TestServer) {
    s.wait_until(2.s(), "Meat Hook launches", hook_flying);
}

fn wait_hook_returned(s: &mut TestServer) {
    s.wait_until(3.5.s(), "Meat Hook returns", |s| !hook_flying(s));
}

fn hook_cycle(s: &mut TestServer, p: SeatHandle, target: Vec2) {
    let _ = s.hero(p).cast_on(Ab::MEAT_HOOK, target);
    wait_hook_launched(s);
    wait_hook_returned(s);
}

fn ability_proj_pos(s: &TestServer, ab: Ab) -> Option<Vec2> {
    s.full_view()
        .projectiles
        .iter()
        .find(|p| p.inflictor == Some(Inflictor::Ability(ab)))
        .map(|p| p.pos)
}

fn full_player(s: &TestServer, seat: SeatHandle) -> PlayerSnap<'_> {
    s.full_view().seat_player(seat).expect("spectator player")
}

/// Spawns a lane wave at `at`, removes all creeps except the closest one to `viewer`, and stuns it.
fn spawn_isolated_lane_creep(
    s: &mut TestServer,
    viewer: SeatHandle,
    enemy: bool,
    at: Vec2,
) -> (EntityId, Vec2) {
    s.create_creeps(viewer, enemy, at);
    let want_team = if enemy { Team::Dire } else { Team::Radiant };
    let origin = s.view(viewer).pos;
    let wave: Vec<_> = s
        .view_of(viewer)
        .units()
        .filter(|u| u.team == want_team && is_lane_creep(u.kind) && u.pos.within(at, fx(300)))
        .map(|u| (u.id, u.pos))
        .collect();
    let &(creep, pos) = wave
        .iter()
        .min_by_key(|(_, p)| p.distance_squared(origin))
        .expect("spawned lane creep");
    for &(id, _) in &wave {
        if id != creep {
            s.hero(viewer).destroy(id);
        }
    }
    s.hero(viewer).stun(creep, 5.s());
    (creep, pos)
}

fn pudge_talented(apart: i32, talent: Option<&str>) -> (TestServer, SeatHandle, SeatHandle) {
    let mut spec = pudge().level(30).skills(&[
        (Ab::MEAT_HOOK, 1),
        (Ab::ROT, 1),
        (Ab::MEAT_SHIELD, 1),
        (Ab::DISMEMBER, 1),
    ]);
    if let Some(t) = talent {
        spec = spec.talent(t);
    }
    let (s, [p, f]) = pudge_spec_duel(spec, sf(apart).level(20).no_auto_attack());
    (s, p, f)
}

#[test]
fn pudge_base_mana_regen_is_intelligence_only() {
    let (mut s, [p, _]) = arena([pudge(), sf(3000)]);
    s.hero(p).set_pools(100, 0);
    s.advance(10.s());
    // 16 intelligence at 0.05 mana/s for 10 seconds. The pool order also advances one frame.
    assert_eq!(s.view(p).mana, 8);
}

#[test]
fn meat_hook_travels_full_range_across_aims_and_returns_with_chain() {
    for offset in [
        Vec2::ZERO,
        pt(20, 0),
        pt(100, 100),
        pt(0, -200),
        pt(1300, 0),
        pt(1500, 0),
        Vec2 {
            x: Fixed::EPSILON,
            y: Fixed::EPSILON,
        },
    ] {
        let (mut s, [p, _]) = hook_duel(3000);
        let home = s.view(p).pos;
        let _ = s.hero(p).cast_on(Ab::MEAT_HOOK, home + offset);
        wait_hook_launched(&mut s);
        let launch_pos = s.view(p).pos;
        let (furthest_sq, saw_full_chain) = (Cell::new(0i64), Cell::new(false));
        s.wait_until(3.s(), "hook flies out and returns", |s| {
            let count = hook_projectiles(s);
            if count == rules::HOOK_LINKS + 1 {
                saw_full_chain.set(true);
            }
            for pr in &s.full_view().projectiles {
                if pr.inflictor == Some(Inflictor::Ability(Ab::MEAT_HOOK)) {
                    furthest_sq.set(furthest_sq.get().max(launch_pos.distance_squared(pr.pos)));
                }
            }
            count == 0
        });
        assert!(saw_full_chain.get(), "offset={offset:?}");
        assert!(
            furthest_sq.get() <= fx(1300).squared_raw()
                && furthest_sq.get() >= fx(1240).squared_raw(),
            "offset={offset:?}"
        );
        assert_eq!(hook_projectiles(&s), 0);
        assert!(s.is_alive(p));
    }
}

#[test]
fn meat_hook_cost_cooldown_pure_damage_and_drags_to_throw_origin() {
    let (mut s, [p, foe]) =
        pudge_spec_duel(pudge().learn(Ab::MEAT_HOOK, 1), sf(600).no_auto_attack());
    let (home, mana_before, foe_hp_before) = (s.view(p).pos, s.view(p).mana, s.view(foe).hp);
    let m = s.checkpoint();
    let _ = s.hero(p).cast_on(Ab::MEAT_HOOK, home_dx(600));
    wait_hook_launched(&mut s);
    let thrown_at = s.game_time();
    assert_eq!(mana_before - s.view(p).mana, 120);

    s.wait_until(2.s(), "hook latches onto foe", |s| {
        s.events_for(p)
            .since(m)
            .damaged(foe)
            .by(Ab::MEAT_HOOK)
            .any()
    });
    assert_eq!(
        s.events_for(p)
            .since(m)
            .damaged(foe)
            .by(Ab::MEAT_HOOK)
            .kind(DamageKind::Pure)
            .total(),
        150
    );
    assert!(foe_hp_before - s.view(foe).hp >= 148);

    // Freed by latch, Pudge walks south while foe is still dragged to the original cast spot.
    s.hero(p).move_to(home + pt(0, -200));
    wait_hook_returned(&mut s);
    assert!(s.view(foe).pos.within(home + pt(50, 0), fx(30)));
    assert!(!s.view(p).pos.within(home, fx(80)));
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(p).ability_cooldown_remaining(Ab::MEAT_HOOK)
            + s.game_time().saturating_sub(thrown_at),
        18.s(),
        "L1 Meat Hook cooldown is 18s from throw"
    );
}

#[test]
fn meat_hook_executes_lane_creep_via_hp_removal_with_bounty() {
    let (mut s, [p, _]) = hook_duel(3000);
    let (lane_creep, creep_pos) = spawn_isolated_lane_creep(&mut s, p, true, home_dx(600));
    let p_id = s.view(p).id;
    let log = s.measure(p, |s| hook_cycle(s, p, creep_pos));
    assert!(log.raw().iter().any(|e| matches!(
        &e.kind,
        EventKind::Died { unit, killer: Some(k), bounty: Some(_), .. }
            if *unit == lane_creep && *k == p_id
    )));
    log.damaged_unit(lane_creep).by(Ab::MEAT_HOOK).assert_none();
    assert!(s.view_of(p).unit(lane_creep).is_none());
}

#[test]
fn meat_hook_executes_non_ancient_neutrals_and_passes_ancients() {
    for (kind, is_ancient) in [
        (NeutralKind::Kobold, false),
        (NeutralKind::CentaurKhan, false),
        (NeutralKind::BlackDragon, true),
        (NeutralKind::GraniteGolem, true),
    ] {
        let (mut s, [p, _]) = hook_duel(3000);
        let neutral = s.spawn_demo_neutral_at(p, kind, home_dx(600));
        s.hero(p).stun(neutral, 6.s());
        let (hp0, pos0, nid) = {
            let v = s.unit_view(neutral);
            (v.hp, v.pos, v.id)
        };
        hook_cycle(&mut s, p, pos0);
        if is_ancient {
            let after = s.view_of(p).unit(nid).expect("Ancient survives");
            assert_eq!((after.hp, after.pos), (hp0, pos0), "{kind:?}");
        } else {
            assert!(s.view_of(p).unit(nid).is_none(), "{kind:?}");
        }
    }
}

#[test]
fn meat_hook_instantly_kills_enemy_illusion() {
    let (mut s, [p, foe]) = pudge_spec_duel(
        pudge().learn(Ab::MEAT_HOOK, 1),
        sf(600).level(30).item(ItemId::MANTA),
    );
    let ills = s.spawn_manta_illusions(foe);
    let (target_ill, ill_pos) = (ills[0], s.unit_view(ills[0]).pos);
    s.hero(foe).at(home_dx(3000));
    for &other in &ills[1..] {
        s.hero(foe).destroy(other);
    }
    s.hero(foe).stun(target_ill, 5.s());
    hook_cycle(&mut s, p, ill_pos);
    assert!(s.try_unit_view(target_ill).is_none());
}

#[test]
fn meat_hook_passes_invulnerable_hero_and_fortified_creep() {
    let (mut s, [p, foe]) = hook_duel(600);
    s.hero(foe).invulnerable(true);
    let inv_pos = s.view(foe).pos;
    hook_cycle(&mut s, p, inv_pos);
    assert_eq!(s.view(foe).pos, inv_pos);

    // Glyph first charge arrives at 3:00 post-horn.
    s.start_game();
    s.advance(181.s());
    s.hero(foe).at(home_dx(3000));
    let (fort_creep, _) = spawn_isolated_lane_creep(&mut s, p, true, home_dx(600));
    s.hero(p).refresh_hero(true, true);
    s.hero(foe).glyph();
    let fort_pos = s.view_of(p).unit(fort_creep).expect("creep").pos;
    hook_cycle(&mut s, p, fort_pos);
    assert_eq!(
        s.view_of(p).unit(fort_creep).expect("survives").pos,
        fort_pos
    );
}

#[test]
fn meat_hook_execution_leaves_camp_mates_asleep_while_damage_wakes_them() {
    for by_hook in [true, false] {
        let (mut s, [p, _]) = pudge_spec_duel(
            pudge()
                .level(10)
                .learn(Ab::MEAT_HOOK, 1)
                .item(ItemId::DAGON)
                .no_auto_attack(),
            sf(3000),
        );
        let (_, victim_pos) = s.spawn_camp_neutral(p, NeutralKind::Kobold);
        s.time_of_day(true);

        let victim_id = [
            (-350, 0),
            (350, 0),
            (0, -350),
            (0, 350),
            (-280, -280),
            (280, 280),
            (-280, 280),
            (280, -280),
            (-220, 0),
            (220, 0),
        ]
        .into_iter()
        .find_map(|(dx, dy)| {
            s.hero(p).at(victim_pos + pt(dx, dy));
            s.advance(100.ms());
            let pos = s.view(p).pos;
            s.view_of(p)
                .units()
                .filter(|u| u.kind == UnitKind::CreepNeutral)
                .min_by_key(|u| u.pos.distance_squared(pos))
                .map(|u| u.id)
        })
        .expect("visible Kobold");
        let mates: Vec<_> = s
            .view_of(p)
            .units()
            .filter(|u| {
                u.kind == UnitKind::CreepNeutral
                    && u.id != victim_id
                    && u.pos.within(victim_pos, fx(400))
            })
            .map(|u| (u.id, u.pos))
            .collect();
        assert!(!mates.is_empty());

        let aim_pos = s.view_of(p).unit(victim_id).expect("kobold").pos;
        if by_hook {
            hook_cycle(&mut s, p, aim_pos);
        } else {
            s.hero(p).use_item_on(ItemId::DAGON, victim_id).until_cast();
            if s.view_of(p).unit(victim_id).is_some() {
                s.hero(p)
                    .refresh_hero(true, true)
                    .use_item_on(ItemId::DAGON, victim_id)
                    .until_cast();
            }
        }
        assert!(s.view_of(p).unit(victim_id).is_none());
        s.advance(1.s());
        let any_moved = mates.iter().any(|&(id, orig)| {
            s.view_of(p)
                .unit(id)
                .is_some_and(|u| !u.pos.within(orig, fx(15)))
        });
        assert_eq!(any_moved, !by_hook, "by_hook={by_hook}");
    }
}

#[test]
fn meat_hook_saves_ally_hero_and_creep_without_damage_stun_or_shard_refund() {
    let (mut s, [p, ally, _]) = TestServer::arena([
        pudge().learn(Ab::MEAT_HOOK, 1).shard(),
        Seat::rad(HeroId::SHADOW_FIEND).at(home_dx(600)),
        Seat::dire(HeroId::PUDGE).at(home_dx(3000)),
    ])
    .with_spectator()
    .build();
    let (home, ally_hp0) = (s.view(p).pos, s.view(ally).hp);
    let _ = s.hero(p).cast_on(Ab::MEAT_HOOK, home_dx(600));
    wait_hook_launched(&mut s);
    let thrown_at = s.game_time();
    let ever_stunned = Cell::new(false);
    s.wait_until(3.s(), "hook returns with ally", |s| {
        if s.view(ally).is_stunned() {
            ever_stunned.set(true);
        }
        !hook_flying(s)
    });
    assert!(!ever_stunned.get() && s.view(ally).hp >= ally_hp0);
    assert!(s.view(ally).pos.within(home + pt(50, 0), fx(30)));
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(p).ability_cooldown_remaining(Ab::MEAT_HOOK)
            + s.game_time().saturating_sub(thrown_at),
        18.s(),
        "Shard ally hook must NOT refund 50% cooldown in 7.42a"
    );

    s.hero(ally).at(home_dx(3000));
    let (ally_creep, c_pos0) = spawn_isolated_lane_creep(&mut s, p, false, home_dx(600));
    let c_hp0 = s.view_of(p).unit(ally_creep).expect("creep").hp;
    s.hero(p).refresh_hero(true, true);
    hook_cycle(&mut s, p, c_pos0);
    let after = s.view_of(p).unit(ally_creep).expect("survives");
    assert!(after.hp >= c_hp0 && after.pos.within(home, fx(120)));
}

#[test]
fn meat_hook_followthrough_disables_until_expiry() {
    let (mut s, [p, _]) = pudge_spec_duel(
        pudge()
            .level(3)
            .skills(&[(Ab::MEAT_HOOK, 1), (Ab::ROT, 1)])
            .item(ItemId::CLARITY),
        sf(3000),
    );
    let home = s.view(p).pos;
    let _ = s.hero(p).cast_on(Ab::MEAT_HOOK, home + pt(600, 0));
    wait_hook_launched(&mut s);
    let facing0 = s.view(p).facing;

    // Dota 7.42a build 6997: Meat Hook followthrough roots, mutes, and disarms Pudge (no stun or
    // silence), so items and movement/turning are disabled until expiry while Rot stays castable.
    s.expect_status(
        p,
        StatusFlags::ROOTED | StatusFlags::MUTED | StatusFlags::DISARMED,
    );
    assert!(!s.view(p).has_status(StatusFlags::STUNNED));
    s.hero(p)
        .try_use_item_on(ItemId::CLARITY, p)
        .expect_rejected(RejectReason::Disabled);
    s.hero(p).move_to(home - pt(600, 0));
    s.advance(300.ms());
    assert_eq!((s.view(p).pos, s.view(p).facing), (home, facing0));

    s.advance(350.ms());
    assert_ne!(s.view(p).facing, facing0);
    s.advance(400.ms());
    assert!(s.view(p).pos.x < home.x);
    s.hero(p).cast(Ab::ROT).until_effect(p, Ef::ROT);
    s.hero(p).use_item_on(ItemId::CLARITY, p).until_cast();
}

#[test]
fn meat_hook_latch_immediately_lifts_followthrough() {
    let (mut s, [p, foe]) =
        pudge_spec_duel(pudge().learn(Ab::MEAT_HOOK, 1), sf(250).no_auto_attack());
    let home = s.view(p).pos;
    let m = s.checkpoint();
    let _ = s.hero(p).cast_on(Ab::MEAT_HOOK, home_dx(250));
    wait_hook_launched(&mut s);
    let launched_at = s.game_time();
    s.wait_until(1.s(), "hook latches near foe", |s| {
        s.events_for(p)
            .since(m)
            .damaged(foe)
            .by(Ab::MEAT_HOOK)
            .any()
    });
    let facing = s.view(p).facing;
    s.hero(p).move_to(home - pt(600, 0));
    s.advance(150.ms());
    assert!(s.game_time().saturating_sub(launched_at) < 480.ms());
    assert_ne!(s.view(p).facing, facing);
}

#[test]
fn meat_hook_latch_grants_4s_flying_vision() {
    let (mut s, [p, mark, watcher]) = TestServer::arena([
        pudge().learn(Ab::MEAT_HOOK, 1),
        sf(1200),
        Seat::dire(HeroId::SHADOW_FIEND).at(home_at(1200, 300)),
    ])
    .with_spectator()
    .with_fog()
    .night()
    .build();
    s.hero(watcher).stun(watcher, 15.s());
    s.hero(mark).stun(mark, 15.s());
    s.advance(100.ms());
    let (mark_pos, mark_hp0) = (s.view(mark).pos, s.view(mark).hp);
    assert!(!s.can_see(p, watcher));

    let _ = s.hero(p).cast_on(Ab::MEAT_HOOK, mark_pos);
    s.wait_until(2.s(), "hook latches on mark", |s| {
        s.view(mark).hp < mark_hp0
    });
    assert!(s.can_see(p, watcher));
    s.advance(3.6.s());
    assert!(s.can_see(p, watcher));
    s.wait_until(1.s(), "4s latch vision expires", |s| !s.can_see(p, watcher));
}

#[test]
fn meat_hook_tether_clips_to_enemy_fog_without_leaking_origin() {
    let (mut s, [p, foe]) = TestServer::arena([
        pudge().learn(Ab::MEAT_HOOK, 1),
        Seat::dire(HeroId::SHADOW_FIEND).at(home_at(950, 200)),
    ])
    .with_spectator()
    .with_fog()
    .night()
    .build();
    s.advance(100.ms());
    let origin = s.view(p).pos;
    let _ = s.hero(p).cast_on(Ab::MEAT_HOOK, origin + pt(1200, 0));
    wait_hook_launched(&mut s);

    let (clip_seen, first_tip, last_tip) = (Cell::new(false), Cell::new(None), Cell::new(None));
    s.wait_until(2.5.s(), "hook flies through foe vision", |s| {
        let view = s.view_of(foe);
        for tether in &view.tethers {
            for span in &tether.spans {
                assert!(span.start.x > origin.x && span.end.x > origin.x);
                if span.start != span.end {
                    clip_seen.set(true);
                }
            }
            if let Some(head) = tether.head {
                assert_eq!(head.origin, None);
                if let Some(proj) = view.projectile(tether.id) {
                    if first_tip.get().is_none() {
                        first_tip.set(Some(proj.pos));
                    }
                    last_tip.set(Some(proj.pos));
                }
            }
        }
        !hook_flying(s)
    });
    assert!(clip_seen.get());
    assert!(
        first_tip
            .get()
            .zip(last_tip.get())
            .is_some_and(|(a, b)| a != b)
    );
}

#[test]
fn meat_hook_drags_rune_refunds_mana_and_preserves_expiry() {
    let (mut s, [p, foe]) = hook_duel(3000);
    let spot = dotaoss_core::map_of(dotaoss_proto::MapId(0)).rune_spots[0].at;
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = *s
        .full_view()
        .runes
        .iter()
        .min_by_key(|r| r.pos.distance_squared(spot))
        .expect("spawned haste rune");
    let home = rune.pos - pt(700, 0);
    s.hero(p).at(home).refresh_hero(true, true);
    s.hero(foe).at(rune.pos - pt(350, 140));
    s.advance(100.ms());

    let mana0 = s.view(p).mana;
    let log = s.measure(p, |s| hook_cycle(s, p, rune.pos));
    assert!(
        !log.raw()
            .iter()
            .any(|e| matches!(&e.kind, EventKind::RuneActivated { .. }))
    );
    assert_eq!(s.view(p).mana, mana0);
    let landed = *s
        .full_view()
        .runes
        .iter()
        .find(|r| r.id == rune.id)
        .expect("rune lies at throw origin");
    assert!(landed.pos.within(home, fx(30)) && landed.expires_at == rune.expires_at);

    s.hero(foe).at(landed.pos + pt(50, 0));
    s.advance(100.ms());
    let foe_rune_id = s
        .view_of(foe)
        .runes
        .iter()
        .min_by_key(|r| r.pos.distance_squared(landed.pos))
        .expect("foe sees landed rune")
        .id;
    let m = s.checkpoint();
    s.hero(foe).take(foe_rune_id);
    s.wait_until(1.s(), "enemy activates landed rune", |s| {
        s.events_for(foe)
            .since(m)
            .raw()
            .iter()
            .any(|e| matches!(&e.kind, EventKind::RuneActivated { .. }))
    });
}

#[test]
fn meat_hook_aether_lens_range_and_shard_distance_bonus_damage() {
    let (mut s, [p, _]) = pudge_spec_duel(
        pudge().learn(Ab::MEAT_HOOK, 1).item(ItemId::AETHER_LENS),
        sf(3000),
    );
    let home = s.view(p).pos;
    let _ = s.hero(p).cast_on(Ab::MEAT_HOOK, home + pt(1400, 0));
    wait_hook_launched(&mut s);
    let furthest_sq = Cell::new(0i64);
    s.wait_until(3.s(), "lens hook returns", |s| {
        for pr in &s.full_view().projectiles {
            if pr.inflictor == Some(Inflictor::Ability(Ab::MEAT_HOOK)) {
                furthest_sq.set(furthest_sq.get().max(home.distance_squared(pr.pos)));
            }
        }
        !hook_flying(s)
    });
    assert!(
        furthest_sq.get() >= fx(1460).squared_raw() && furthest_sq.get() <= fx(1505).squared_raw()
    );

    // Shard adds 20% of pull distance (distance - 50) as bonus Pure damage, floor of 10.
    let hook_dmg = |apart: i32, shard: bool| -> (i32, i32) {
        let spec = pudge().learn(Ab::MEAT_HOOK, 1);
        let (mut sh, [p, f]) = pudge_spec_duel(
            if shard { spec.shard() } else { spec },
            sf(apart).no_auto_attack(),
        );
        sh.hero(f).root_self(10.s());
        let dist = (sh.view(f).pos.x - sh.view(p).pos.x).to_int();
        (
            dist,
            dmg_by(&mut sh, p, f, Ab::MEAT_HOOK, |s| {
                hook_cycle(s, p, home_dx(1200))
            }),
        )
    };
    let (far_dist, far_shard) = hook_dmg(1200, true);
    assert_eq!(far_shard - hook_dmg(1200, false).1, (far_dist - 50) / 5);
    assert_eq!(hook_dmg(90, true).1 - hook_dmg(90, false).1, 10);
}

#[test]
fn rot_burns_slows_lingers_half_second_and_never_kills_owner() {
    let (mut s, [p, foe]) = arena([pudge().learn(Ab::ROT, 1), sf(150).no_auto_attack()]);
    let ms0 = s.view(foe).move_speed;
    let log = s.measure(p, |s| {
        s.hero(p).cast(Ab::ROT).until_effect(p, Ef::ROT);
        s.advance(500.ms());
    });
    assert!(log.damaged(p).by(Ab::ROT).count() >= 3 && log.damaged(foe).by(Ab::ROT).count() >= 3);

    let (pv, fv) = (s.view(p), s.view(foe));
    let rot_count = |u: &dotaoss_proto::UnitView| {
        u.effects
            .iter()
            .filter(|e| e.inflictor == Some(Inflictor::Ability(Ab::ROT)))
            .count()
    };
    assert_eq!((rot_count(&pv), rot_count(&fv)), (1, 1));
    assert!(pv.has_effect(Ef::ROT) && pv.ability(Ab::ROT).on);
    assert!(fv.has_status(StatusFlags::SLOWED | StatusFlags::DOT) && fv.move_speed < ms0);

    // Stepping out of Rot: slow lingers ~0.5s with ZERO further burn damage.
    s.hero(foe).at(home_dx(600));
    assert_no_dmg_by(&mut s, p, foe, Ab::ROT, |s| {
        s.advance(350.ms());
        s.expect_effect(foe, Ef::ROT);
        s.advance(300.ms());
        s.expect_no_effect(foe, Ef::ROT);
    });

    // Toggle off clears self buff; L2 Rot never kills owner (clamps at >= 1 HP).
    let _ = s.hero(p).cast(Ab::ROT);
    s.wait_effect_end(p, Ef::ROT);
    assert!(!s.view(p).ability(Ab::ROT).on);
    s.hero(p)
        .level(5)
        .learn(Ab::ROT, 2)
        .set_pools(2, 100)
        .cast(Ab::ROT)
        .until_effect(p, Ef::ROT);
    s.advance(3.s());
    assert!(s.is_alive(p) && s.view(p).hp >= 1);
}

#[test]
fn rot_cloud_stick_invis_and_rapid_toggle_anti_abuse() {
    let (mut s, [p, foe]) = pudge_spec_duel(
        pudge()
            .level(7)
            .skills(&[(Ab::ROT, 4), (Ab::MEAT_SHIELD, 1)]),
        sf(150).item(ItemId::MAGIC_STICK).no_auto_attack(),
    );

    // 1. Toggling Rot tracks cloud, burns once, gives 0 Stick charges; Meat Shield gives 1 charge.
    let quick_hits = s
        .measure(p, |s| {
            let _ = s.hero(p).cast(Ab::ROT);
            s.advance(40.ms());
            assert_eq!(ability_proj_pos(s, Ab::ROT), Some(s.view(p).pos));
            s.hero(p).at(home_at(0, 80));
            s.advance(50.ms());
            assert_eq!(ability_proj_pos(s, Ab::ROT), Some(s.view(p).pos));
            let _ = s.hero(p).cast(Ab::ROT);
            s.advance(80.ms());
            assert_eq!(ability_proj_pos(s, Ab::ROT), None);
        })
        .damaged(p)
        .by(Ab::ROT)
        .count();
    assert!(quick_hits >= 1 && s.view(foe).item(ItemId::MAGIC_STICK).charges == Some(0));
    s.hero(p).cast(Ab::MEAT_SHIELD).until_cast();
    assert_eq!(s.view(foe).item(ItemId::MAGIC_STICK).charges, Some(1));

    // 2. Rapidly toggling Rot over 1s cannot exceed 0.2s burn beat rate (<= 6 hits/sec).
    s.hero(p).at(HOME);
    let spam_beats = s
        .measure(p, |s| {
            for _ in 0..10 {
                let _ = s.hero(p).cast(Ab::ROT);
                s.advance(100.ms());
            }
        })
        .damaged(foe)
        .by(Ab::ROT)
        .count();
    assert!(spam_beats <= 6, "rapid Rot beats={spam_beats}");
    if s.view(p).ability(Ab::ROT).on {
        let _ = s.hero(p).cast(Ab::ROT);
        s.wait_effect_end(p, Ef::ROT);
    }

    // 3. Toggling Rot breaks Invisibility Rune; death clears cloud.
    s.hero(foe).at(home_dx(500));
    s.grant_rune(p, RuneKind::Invisibility);
    s.wait_until(3.5.s(), "invisibility rune fades", |s| {
        s.view(p).is_invisible() && s.view(p).has_effect(Ef::RUNE_INVISIBILITY)
    });
    s.hero(p).cast(Ab::ROT).until_effect(p, Ef::ROT);
    s.advance(100.ms());
    s.expect_no_effect(p, Ef::RUNE_INVISIBILITY);
    assert!(!s.view(p).is_invisible());
    s.hero(p).suicide();
    s.wait_until(1.s(), "Rot cloud clears on death", |s| {
        ability_proj_pos(s, Ab::ROT).is_none()
    });
}

#[test]
fn rot_scepter_widens_radius_boosts_dps_and_reduces_restoration() {
    for scepter in [false, true] {
        let spec = pudge().learn(Ab::ROT, 1);
        let (mut s, [p, foe]) = arena([
            if scepter { spec.scepter() } else { spec },
            sf(rules::ROT_RADIUS + 100).no_auto_attack(),
        ]);
        let hp0 = s.view(foe).hp;
        s.hero(p).cast(Ab::ROT).until_effect(p, Ef::ROT);
        s.advance(300.ms());
        assert_eq!(s.view(foe).has_effect(Ef::ROT), scepter);
        if scepter {
            assert!(s.view(foe).hp < hp0);
            s.hero(foe).set_pools(30, 100).item("item_mekansm");
            let pre = s.view(foe).hp;
            s.hero(foe).use_item("item_mekansm").until_cast();
            assert!(s.view(foe).hp - pre < 225);
        }
    }

    let beat_dmg = |scepter: bool| {
        let spec = pudge().learn(Ab::ROT, 1);
        let (mut s, [p, foe]) = arena([
            if scepter { spec.scepter() } else { spec },
            sf(150).no_auto_attack(),
        ]);
        dmg_by(&mut s, p, foe, Ab::ROT, |s| {
            s.hero(p).cast(Ab::ROT).until_effect(p, Ef::ROT);
            s.advance(500.ms());
        })
    };
    assert!(beat_dmg(true) >= beat_dmg(false) * 3);
}

#[test]
fn meat_shield_blocks_every_damage_instance_for_four_seconds() {
    let (mut s, [p, _]) = arena([pudge().learn(Ab::MEAT_SHIELD, 1).pools(50, 80), sf(3000)]);
    let mana0 = s.view(p).mana;
    s.hero(p).cast(Ab::MEAT_SHIELD).until_cast();
    assert_eq!(mana0 - s.view(p).mana, 65);

    let probe = |s: &mut TestServer, amounts: &[u16]| {
        s.measure(p, |s| {
            for &amt in amounts {
                s.hero(p).damage_on(p, amt, DamageKind::Pure);
            }
            s.advance(100.ms());
        })
        .damaged(p)
        .total()
    };
    assert_eq!(probe(&mut s, &[30, 5]), 22);
    s.advance(3.4.s());
    assert_eq!(probe(&mut s, &[30]), 22);
    s.advance(0.8.s());
    assert_eq!(probe(&mut s, &[30]), 30);
}

#[test]
fn flesh_heap_stacking_filters_immediate_hp_break_and_death_persistence() {
    let (mut s, [p, ally, foe_near, foe_far, breaker]) = arena([
        pudge(),
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(home_at(0, 200))
            .no_auto_attack(),
        sf(200).item(ItemId::MANTA).no_auto_attack(),
        sf(700).no_auto_attack(),
        Seat::dire(HeroId::VIPER)
            .at(home_dx(3000))
            .level(6)
            .learn(Ab::VIPER_STRIKE, 1)
            .no_auto_attack(),
    ]);
    let (str0, max_hp0, mr0) = {
        let v = s.view(p);
        (v.attributes.strength, v.max_hp, v.magic_resist_bp())
    };

    // 1. Creep, allied hero, far enemy hero, and enemy illusion deaths grant 0 stacks.
    s.create_creeps(p, true, home_dx(200));
    let creep_id = s
        .view_of(p)
        .units()
        .find(|u| {
            u.team == Team::Dire && is_lane_creep(u.kind) && u.pos.within(home_dx(200), fx(250))
        })
        .expect("creep")
        .id;
    s.hero(p).destroy(creep_id);
    s.hero(ally).suicide();
    s.hero(foe_far).suicide();
    for ill in s.spawn_manta_illusions(foe_near) {
        s.hero(foe_near).destroy(ill);
    }
    s.advance(100.ms());
    assert_eq!(s.view(p).attributes.strength, str0);

    // 2. Nearby enemy hero death grants +2 STR, +40 max/current HP, unchanged MR; Break keeps STR.
    s.hero(p).refresh_hero(false, true);
    s.hero(foe_near).suicide();
    s.advance(100.ms());
    let pv = s.view(p);
    assert_eq!(
        (
            pv.attributes.strength,
            pv.max_hp,
            pv.hp,
            pv.magic_resist_bp()
        ),
        (str0 + fx(2), max_hp0 + 40, max_hp0 + 40, mr0)
    );
    let str_with_stack = pv.attributes.strength;
    s.hero(breaker)
        .at(home_dx(300))
        .cast_on(Ab::VIPER_STRIKE, p)
        .until_hit();
    assert!(s.view(p).is_broken() && s.view(p).attributes.strength == str_with_stack);

    // 3. Dead Pudge gains NO stack and keeps existing stack across respawn.
    s.hero(foe_near).respawn().at(home_dx(200));
    s.hero(p).suicide();
    s.advance(100.ms());
    s.hero(foe_near).suicide();
    s.advance(100.ms());
    s.hero(p).respawn();
    s.advance(100.ms());
    assert_eq!(s.view(p).attributes.strength, str_with_stack);
}

#[test]
fn dismember_bites_six_times_pulls_heals_pre_mitigation_and_aether_lens() {
    let (mut s, [p, foe]) = pudge_spec_duel(
        pudge().level(6).learn(Ab::DISMEMBER, 1).pools(30, 100),
        sf(190).level(15).no_auto_attack(),
    );
    let bite = dotaoss_core::dismember_bite_damage(
        Dec::of("80"),
        Dec::of("0.3"),
        s.view(p).attributes.strength,
        Ms::secs("2.75"),
        6,
    );
    let p_hp0 = s.view(p).hp;
    let bites = s
        .measure(p, |s| {
            s.hero(p).cast_on(Ab::DISMEMBER, foe).until_cast();
            s.wait_status(foe, StatusFlags::STUNNED);
            assert!(ability_proj_pos(s, Ab::DISMEMBER).is_some());
            assert!(s.view(p).hp - p_hp0 >= bite - 2);
            s.wait_for_channel_end(p, 4.s());
            s.advance(100.ms());
        })
        .damaged(foe)
        .by(Ab::DISMEMBER)
        .count();
    assert_eq!(bites, rules::DISMEMBER_BITES as usize);
    assert!(s.view(p).hp - p_hp0 >= bite * 6 - 3);
    assert_eq!(dist_units(s.view(p).pos, s.view(foe).pos), 125);
    assert_eq!(ability_proj_pos(&s, Ab::DISMEMBER), None);

    // Stop cancels Dismember channel and clears hold mark.
    s.hero(p)
        .refresh_hero(true, true)
        .cast_on(Ab::DISMEMBER, foe)
        .until_cast();
    s.wait_status(foe, StatusFlags::STUNNED);
    s.hero(p).stop();
    s.wait_for_channel_end(p, 1.s());
    assert_eq!(ability_proj_pos(&s, Ab::DISMEMBER), None);

    // Aether Lens (+200 cast range) lets Pudge Dismember at 300u without walking in.
    for lens in [true, false] {
        let spec = pudge().level(6).learn(Ab::DISMEMBER, 1);
        let (mut sl, [pl, fl]) = arena([
            if lens {
                spec.item(ItemId::AETHER_LENS)
            } else {
                spec
            },
            sf(300).no_auto_attack(),
        ]);
        let stood = sl.view(pl).pos;
        let _ = sl.hero(pl).cast_on(Ab::DISMEMBER, fl);
        let walked = Cell::new(false);
        sl.wait_until(2.s(), "Dismember holds", |s| {
            if s.view(pl).pos != stood {
                walked.set(true);
            }
            s.view(fl).is_stunned()
        });
        assert_eq!(walked.get(), !lens);
    }
}

#[test]
fn dismember_ends_when_creep_is_fortified_by_glyph() {
    let (mut s, [p, foe]) = arena([pudge().level(6).learn(Ab::DISMEMBER, 1), sf(3000)]);
    s.start_game();
    s.advance(181.s());
    let (creep, _) = spawn_isolated_lane_creep(&mut s, p, true, home_dx(150));
    s.hero(p).cast_on(Ab::DISMEMBER, creep).until_cast();
    s.wait_until(1.s(), "channeling on creep", |s| s.view(p).is_channeling());
    s.hero(foe).glyph();
    s.wait_for_channel_end(p, 1.s());
    assert!(!s.view(p).is_channeling());
}

#[test]
fn dismember_ends_when_target_is_strong_dispelled() {
    let (mut s, [p, victim, abaddon]) = arena([
        pudge().level(6).learn(Ab::DISMEMBER, 1),
        sf(150).no_auto_attack(),
        Seat::dire(HeroId::ABADDON)
            .at(home_dx(300))
            .level(3)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .no_auto_attack(),
    ]);
    s.hero(p).cast_on(Ab::DISMEMBER, victim).until_cast();
    s.wait_status(victim, StatusFlags::STUNNED);
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, victim)
        .until_cast();
    s.wait_for_channel_end(p, 1.s());
    assert!(!s.view(p).is_channeling());
}

#[test]
fn dismember_reveals_invisible_target_with_true_sight() {
    let (mut s, [p, foe]) = TestServer::arena([
        pudge().level(6).learn(Ab::DISMEMBER, 1),
        sf(150).no_auto_attack(),
    ])
    .with_fog()
    .build();
    s.grant_rune(foe, RuneKind::Invisibility);
    s.hero(p).cast_on(Ab::DISMEMBER, foe).until_cast();
    s.advance(2.3.s());
    assert!(s.view(p).is_channeling() && s.can_see(p, foe));
}

#[test]
fn dismember_refuses_tower_and_rot_ignores_tower() {
    let (mut s, [p, _]) = arena([
        pudge()
            .level(7)
            .skills(&[(Ab::ROT, 4), (Ab::DISMEMBER, 1)])
            .no_auto_attack(),
        sf(3000),
    ]);
    let (tower_id, tower_pos, tower_hp0) = {
        let t = s
            .view_of(p)
            .units()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && !u.is_invulnerable())
            .expect("vulnerable enemy T1 tower");
        (t.id, t.pos, t.hp)
    };
    s.hero(p).at(tower_pos + pt(-180, 0));
    s.hero(p)
        .try_cast_on(Ab::DISMEMBER, tower_id)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(p).cast(Ab::ROT).until_effect(p, Ef::ROT);
    s.advance(1.s());
    let after = s.view_of(p).unit(tower_id).expect("tower alive");
    assert_eq!(after.hp, tower_hp0);
    assert!(!after.has_effect(Ef::ROT));
}

#[test]
fn courier_is_spell_immune_to_hook_and_rot_but_held_by_dismember() {
    let (mut s, [p, foe]) = pudge_spec_duel(
        pudge()
            .level(6)
            .skills(&[(Ab::MEAT_HOOK, 1), (Ab::ROT, 1), (Ab::DISMEMBER, 1)])
            .no_auto_attack(),
        sf(3000),
    );
    let courier = s.courier(foe).expect("enemy courier");
    let courier_pos = home_dx(150);
    s.unit(courier).at(courier_pos).stop();
    s.wait_until(4.s(), "courier fountain linger expires", |s| {
        !s.unit_view(courier).has_status(StatusFlags::INVULNERABLE)
    });
    assert!(s.unit_view(courier).has_status(StatusFlags::MAGIC_IMMUNE));

    // 1. Meat Hook passes courier and executes creep behind it.
    let (creep, creep_pos) = spawn_isolated_lane_creep(&mut s, p, true, home_dx(600));
    hook_cycle(&mut s, p, creep_pos);
    assert_eq!(s.unit_view(courier).pos, courier_pos);
    assert!(s.view_of(p).unit(creep).is_none());

    // 2. Rot neither slows nor debuffs courier.
    let pace = s.unit_view(courier).move_speed;
    s.hero(p).cast(Ab::ROT).until_effect(p, Ef::ROT);
    s.advance(1.s());
    assert!(!s.unit_view(courier).has_effect(Ef::ROT) && s.unit_view(courier).move_speed == pace);
    let _ = s.hero(p).cast(Ab::ROT);
    s.wait_effect_end(p, Ef::ROT);

    // 3. Dismember holds courier (pierces spell immunity) with 0 HP lost.
    let c_hp = s.unit_view(courier).hp;
    s.hero(p).cast_on(Ab::DISMEMBER, courier).until_cast();
    s.wait_until(1.s(), "courier Dismembered", |s| {
        s.unit_view(courier).is_stunned()
    });
    s.advance(1.s());
    assert!(s.unit_view(courier).is_stunned() && s.unit_view(courier).hp == c_hp);
}

#[test]
fn shard_shop_stock_consumption_privacy_and_death_persistence() {
    let shard = "item_aghanims_shard".resolve_item();
    let (mut s, [p, foe]) = shop_world(Seat::rad(HeroId::PUDGE).gold(9000).learn(Ab::MEAT_HOOK, 1));
    s.hero(p)
        .try_order(Order::Buy { item: shard })
        .expect_rejected(RejectReason::OutOfStock);
    s.set_game_time(901);
    s.advance(100.ms());

    let (gold0, nw0, bb0) = {
        let pl = full_player(&s, p);
        (pl.gold(), pl.current_net_worth.unwrap(), pl.buyback_cost())
    };
    s.hero(p).buy(shard);
    s.advance(100.ms());
    let pa = full_player(&s, p);
    assert_eq!(
        (pa.gold(), pa.current_net_worth, pa.buyback_cost()),
        (gold0 - 1400, Some(nw0), bb0)
    );
    assert!(s.player(p).has_shard() && !s.view(p).has_item(shard));
    assert_eq!(s.view_of(foe).seat_player(p).unwrap().upgrades, None);
    assert_eq!(s.view(p).ability(Ab::MEAT_HOOK).range, Some(1400));
    s.hero(p)
        .try_order(Order::Buy { item: shard })
        .expect_rejected(RejectReason::ItemRestricted);

    // Visible enemy still cannot read upgrades or effective Hook range.
    s.hero(p).at(HOME);
    s.hero(foe).at(home_dx(250));
    s.advance(100.ms());
    assert_eq!(s.view_of(foe).seat_player(p).unwrap().upgrades, None);
    let pid = s.view(p).id;
    assert_eq!(
        s.view_of(foe)
            .unit(pid)
            .expect("visible Pudge")
            .try_ability(Ab::MEAT_HOOK)
            .and_then(|a| a.range),
        None
    );

    // Survives death and dead kit still reports 1400 range.
    s.hero(p).suicide();
    s.advance(100.ms());
    assert!(s.player(p).has_shard());
    let dead_range = s
        .player(p)
        .kit
        .as_ref()
        .expect("dead kit")
        .abilities
        .iter()
        .find(|a| a.id == Ab::MEAT_HOOK)
        .unwrap()
        .range;
    assert_eq!(dead_range, Some(1400));
}

#[test]
fn scepter_bag_backpack_blessing_and_buying_shard_while_dead() {
    let shard = "item_aghanims_shard".resolve_item();
    let scepter = "item_ultimate_scepter".resolve_item();
    let blessing_recipe = "item_recipe_ultimate_scepter_2".resolve_item();
    let (mut s, [p, foe]) = shop_world(Seat::rad(HeroId::PUDGE).gold(9000));
    s.set_game_time(901);
    s.advance(100.ms());
    assert_eq!(s.player(p).scepter_active, Some(false));
    s.hero(p).item(scepter);
    assert_eq!(s.player(p).scepter_active, Some(true));
    s.hero(p).move_item_to(scepter, ItemSlot(6));
    s.advance(100.ms());
    assert_eq!(s.player(p).scepter_active, Some(false));
    s.hero(p).move_item_to(scepter, ItemSlot(0));
    s.advance(100.ms());

    let (g0, nw0) = (
        full_player(&s, p).gold(),
        full_player(&s, p).current_net_worth.unwrap(),
    );
    s.hero(p).buy(blessing_recipe);
    s.advance(100.ms());
    assert_eq!(
        (
            full_player(&s, p).gold(),
            full_player(&s, p).current_net_worth
        ),
        (g0 - 1600, Some(nw0))
    );
    assert!(s.player(p).has_scepter_blessing() && s.player(p).scepter_active == Some(true));
    assert_eq!(s.view_of(foe).seat_player(p).unwrap().scepter_active, None);
    assert!(s.view(p).items.iter().all(Option::is_none));

    s.hero(p).suicide();
    s.advance(100.ms());
    let g_dead = full_player(&s, p).gold();
    s.hero(p).buy(shard);
    s.advance(100.ms());
    assert_eq!(full_player(&s, p).gold(), g_dead - 1400);
    assert!(s.player(p).has_shard());
}

#[test]
fn scepter_blessing_parts_in_stash_assemble_on_shop_return() {
    let scepter = "item_ultimate_scepter".resolve_item();
    let blessing_recipe = "item_recipe_ultimate_scepter_2".resolve_item();
    let (mut s, [p, _]) = shop_world(Seat::rad(HeroId::PUDGE).gold(9000));
    let home = s.view(p).pos;
    s.hero(p)
        .item(scepter)
        .move_item_to(scepter, ItemSlot(9))
        .at(HOME);
    s.advance(50.ms());
    s.hero(p).buy(blessing_recipe);
    s.advance(100.ms());
    assert!(!s.player(p).has_scepter_blessing());
    s.hero(p).at(home);
    s.advance(100.ms());
    assert!(s.player(p).has_scepter_blessing());
}

#[test]
fn roshan_free_upgrades_keep_net_worth_and_transfer_to_ally() {
    for (item, value) in [
        ("item_aghanims_shard_roshan".resolve_item(), 1400),
        ("item_ultimate_scepter_roshan".resolve_item(), 5800),
    ] {
        let (mut s, [giver, recipient, _]) =
            TestServer::arena([pudge(), Seat::rad(HeroId::PUDGE).at(home_dx(100)), sf(3000)])
                .with_spectator()
                .build();
        let nw0 = full_player(&s, giver).current_net_worth.unwrap();
        s.hero(giver).item(item);
        assert_eq!(full_player(&s, giver).current_net_worth, Some(nw0 + value));
        s.hero(giver).use_item(item).until_cast();
        assert_eq!(
            (
                full_player(&s, giver).current_net_worth,
                full_player(&s, giver).buyback_cost(),
            ),
            (Some(nw0 + value), Some(200 + (nw0 + value) / 13))
        );
        s.hero(giver)
            .item(item)
            .try_use_item(item)
            .expect_rejected(RejectReason::ItemRestricted);
        s.hero(giver).put_item(item, recipient);
        s.wait_until(2.s(), "ally receives Roshan upgrade", |s| {
            s.view(recipient).has_item(item)
                || s.player(recipient).has_shard()
                || s.player(recipient).has_scepter_blessing()
        });
        if s.view(recipient).has_item(item) {
            s.hero(recipient).use_item(item).until_cast();
        }
        assert!(s.player(recipient).has_shard() || s.player(recipient).has_scepter_blessing());
    }
}

#[test]
fn pudge_talent_learn_order_armor_and_rot_slow() {
    let (mut s, [p, _]) = arena([pudge().level(10), sf(3000)]);
    let armor_pre = s.view(p).armor;
    s.hero(p).order(Order::LearnTalent {
        talent: TalentSlot(1), // special_bonus_armor_5
    });
    s.advance(50.ms());
    assert_eq!(s.view(p).armor - armor_pre, fx(5));

    let rot_ms = |talent: Option<&str>| {
        let (mut s, p, f) = pudge_talented(150, talent);
        s.hero(p).cast(Ab::ROT).until_effect(f, Ef::ROT);
        s.view(f).move_speed
    };
    assert!(rot_ms(Some("special_bonus_unique_pudge_4")) < rot_ms(None) - fx(20));
}

#[test]
fn pudge_talents_hook_damage_and_cooldown() {
    let (mut sd, pd, fd) = pudge_talented(600, Some("special_bonus_unique_pudge_7"));
    let fd_pos = sd.view(fd).pos;
    assert_eq!(
        dmg_by(&mut sd, pd, fd, Ab::MEAT_HOOK, |s| hook_cycle(
            s, pd, fd_pos
        )),
        300
    );

    let (mut sc, pc, _) = pudge_talented(3000, Some("special_bonus_unique_pudge_5"));
    let _ = sc.hero(pc).cast_on(Ab::MEAT_HOOK, home_dx(600));
    wait_hook_launched(&mut sc);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        sc.view(pc).ability_cooldown_remaining(Ab::MEAT_HOOK),
        14.s(),
        "-4s Hook cooldown talent gives 14s CD at L1"
    );
}

#[test]
fn pudge_talents_flesh_heap_and_dismember_duration() {
    let (mut sd, pd, fd) = pudge_talented(150, Some("special_bonus_unique_pudge_6"));
    let bites = sd
        .measure(pd, |s| {
            s.hero(pd).cast_on(Ab::DISMEMBER, fd).until_cast();
            s.wait_for_channel_end(pd, 4.5.s());
            s.advance(100.ms());
        })
        .damaged(fd)
        .by(Ab::DISMEMBER)
        .count();
    assert_eq!(bites, 8);

    let (mut sf, pf, ff) = pudge_talented(150, Some("special_bonus_unique_pudge_1"));
    let str0 = sf.view(pf).attributes.strength;
    sf.hero(pf).destroy(ff);
    sf.advance(100.ms());
    assert_eq!(sf.view(pf).attributes.strength - str0, fx(3));
    sf.hero(pf).cast(Ab::MEAT_SHIELD).until_cast();
    let blocked = sf
        .measure(pf, |s| {
            s.hero(pf).damage_on(pf, 30, DamageKind::Pure);
            s.advance(100.ms());
        })
        .damaged(pf)
        .total();
    assert_eq!(blocked, 18);
}

#[test]
fn pudge_talents_dismember_damage_and_spell_lifesteal() {
    let first_bite_and_heal = |talent: Option<&str>| {
        let (mut s, p, f) = pudge_talented(150, talent);
        s.hero(p).set_pools(30, 100);
        let p_hp0 = s.view(p).hp;
        let dmg = dmg_by(&mut s, p, f, Ab::DISMEMBER, |s| {
            let m = s.checkpoint();
            s.hero(p).cast_on(Ab::DISMEMBER, f).until_cast();
            s.wait_until(1.s(), "first bite lands", |s| {
                s.events_for(p).since(m).damaged(f).by(Ab::DISMEMBER).any()
            });
        });
        (dmg, s.view(p).hp - p_hp0)
    };
    let (dmg_base, heal_base) = first_bite_and_heal(None);
    assert!(first_bite_and_heal(Some("special_bonus_unique_pudge_3")).0 >= dmg_base + dmg_base / 3);
    let heal_ls = first_bite_and_heal(Some("special_bonus_spell_lifesteal_8")).1;
    // The talent adds 8% of the fractional bite. The damage packet ceils,
    // and subtracting the two whole HP readings can floor or ceil the extra heal.
    assert!(
        ((dmg_base - 1) * 8 / 100..=(dmg_base * 8 + 99) / 100).contains(&(heal_ls - heal_base)),
        "bite {dmg_base}, extra {}",
        heal_ls - heal_base
    );
}

#[test]
fn pudge_meat_hook_followthrough_stun_matches_live_and_team_replay() {
    let (mut s, [p, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1),
        Seat::dire(HeroId::AXE).offset(0, 650),
    ])
    .with_replay_parity()
    .build();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(450))
        .until_cast();
    // Dota 7.42a build 6997: Meat Hook followthrough roots, mutes, and disarms Pudge without
    // stunning him, and its hidden modifier is omitted from both sides' effect lists.
    s.wait_status(p, StatusFlags::ROOTED);

    let followthrough = |v: TeamView<'_>| {
        let u = v.hero(HeroId::PUDGE).expect("Pudge visible");
        (
            u.has_status(StatusFlags::ROOTED | StatusFlags::MUTED | StatusFlags::DISARMED),
            u.has_status(StatusFlags::STUNNED),
            u.has_effect(Ef::HOOK_FOLLOWTHROUGH),
        )
    };
    assert_eq!(followthrough(s.view_of(p)), (true, false, false));
    assert_eq!(followthrough(s.view_of(axe)), (true, false, false));
    s.assert_replay_view_matches_at_current(Team::Radiant, followthrough);
    s.assert_replay_view_matches_at_current(Team::Dire, followthrough);
}

#[test]
fn pudge_meat_hook_does_not_instantly_execute_dominated_creep() {
    let (mut s, [p, axe]) = arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1),
        Seat::dire(HeroId::AXE).east(500),
    ]);
    let wolf = s.dominate_neutral(axe, NeutralKind::GiantWolf, arena_east(450));
    assert!(s.unit_view(wolf).max_hp >= 1000);
    s.hero(axe).at(ARENA_WEST + pt(0, 700)).stop();
    s.advance(150.ms());

    let wolf_pos = s.unit_view(wolf).pos;
    let wolf_for_rad = s
        .view_of(p)
        .units()
        .find(|u| u.neutral_creep == Some(NeutralKind::GiantWolf.id()))
        .expect("Radiant sees dominated wolf")
        .id;
    let hook_dmg = s
        .measure(p, |s| {
            s.hero(p).cast_on(Ab::MEAT_HOOK, wolf_pos).until_cast();
            s.advance(1.5.s());
        })
        .damaged_unit(wolf_for_rad)
        .by(Ab::MEAT_HOOK)
        .kind(DamageKind::Pure)
        .total();
    assert_eq!(hook_dmg, 150);
    assert!(s.unit_view(wolf).hp > 500);
}

/// H3-007 (M12): `pudge_dismember` Aghanim's Shard ally-swallow was removed in patch 7.38.
#[test]
fn pudge_shard_dismember_cannot_swallow_allied_hero() {
    let (mut s, [p, axe, _]) = solo_mid(
        38,
        [
            Seat::rad(HeroId::PUDGE)
                .at(RIVER)
                .level(15)
                .max_abilities()
                .shard(),
            Seat::rad(HeroId::AXE).at(RIVER + pt(120, 0)).level(15),
            Seat::dire(HeroId::SVEN).at(RIVER + pt(1500, 0)).level(15),
        ],
    );
    s.hero(p)
        .try_cast_on(Ab::DISMEMBER, axe)
        .expect_any_rejected();
    s.advance(0.5.s());
    s.expect_no_effect(axe, Ef::PUDGE_SWALLOW_HIDE);
}

#[test]
fn pudge_dismember_sets_phased_while_pulling() {
    let (mut s, [pudge, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(18)
            .learn(Ab::DISMEMBER, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(200).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(pudge).cast_on(Ab::DISMEMBER, axe);
    s.advance(0.6.s());

    s.observe(axe).stunned.assert_true();
    s.observe(axe).phased.assert_true();
}

#[test]
fn meat_hook_frees_pudge_once_it_latches() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1).passive(),
        Seat::dire(HeroId::SVEN).east(600).passive(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(600))
        .until_damage_on(sven);
    s.advance(100.ms());
    s.observe(pudge).muted.assert_false();
    s.observe(pudge).rooted.assert_false();
}

/// While the hook flies (65% of its flight, `self_stun_duration_percent`), Dota roots, mutes
/// and disarms Pudge without stunning him. DotaOSS stuns and mutes him.
#[test]
fn dotaoss_bug_meat_hook_roots_pudge_in_flight_instead_of_stunning_him() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [pudge, _]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1).passive(),
        Seat::dire(HeroId::SVEN).offset(0, 1500).passive(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1300))
        .until_cast();
    s.advance(200.ms());
    s.observe(pudge).muted.assert_true();
    s.observe(pudge).stunned.assert_false();
    s.observe(pudge).rooted.assert_true();
    s.observe(pudge).disarmed.assert_true();
}

/// Dota phases the hooked hero while it is dragged back. DotaOSS leaves it stunned only.
#[test]
fn dotaoss_bug_meat_hook_phases_its_dragged_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1).passive(),
        Seat::dire(HeroId::SVEN).east(800).passive(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_damage_on(sven);
    s.advance(200.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// The hooked hero comes back at hook speed (1600, 53 units a tick) from where it was
/// caught. Dota leaves it at the latch point on the next tick; DotaOSS's first drag step jumps it
/// 161 units, three ticks of hook travel at once.
#[test]
fn dotaoss_bug_meat_hook_drag_starts_without_a_jump() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1).passive(),
        Seat::dire(HeroId::SVEN).east(800).passive(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_damage_on(sven);
    s.advance(33.ms());
    s.observe(sven).pos.assert_eq(arena_east(800));
}
