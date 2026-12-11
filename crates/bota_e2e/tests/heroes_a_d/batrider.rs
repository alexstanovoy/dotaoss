//! End-to-end causal tests for Batrider.

use bota_core::{Damage, rules as r};
use bota_proto::{
    AbilityId as Ab, DamageKind, DraftedKit, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ObjectiveKind, ObjectiveSet, SlotId, Vec2,
};
use bota_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, dist_units, east, item,
    offset,
};

use super::support::{ab_dmg, ab_hits_over, duel, fx, pduel, vs_pudge, wait_ab_hits};

fn bat(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::BATRIDER, dx, lvl, skills)
}

fn report_napalm(raw: i32, mr_bp: i32) -> i32 {
    Damage::whole(raw)
        .basis_points(r::NOMINAL_BP - mr_bp)
        .ceil()
}

#[test]
fn napalm_casts_without_turning_and_only_earlier_stacks_amplify_application() {
    let mid = Vec2::from_ints(7000, 7000);
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .at(mid)
            .level(18)
            .learn(Ab::STICKY_NAPALM, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).at(offset(mid, 100, 100)).held(),
    ])
    .build();
    s.hero(b).move_to(offset(mid, -200, -200));
    s.advance(300.ms());
    s.hero(b).hold();
    s.advance(100.ms());
    let (facing, mr_bp, fpos) = (
        s.view(b).facing,
        s.view(foe).magic_resist_bp(),
        s.view(foe).pos,
    );

    let m1 = s.checkpoint();
    s.hero(b).cast_on(Ab::STICKY_NAPALM, fpos).until_cast();
    assert_eq!(s.view(b).facing, facing);
    s.hero(b).hold();
    s.advance(70.ms());
    s.expect_effect(foe, Ef::STICKY_NAPALM);
    let d1 = s
        .events_for(b)
        .since(m1)
        .damaged(foe)
        .by_source_seat(b)
        .kind(DamageKind::Magical)
        .total();
    assert_eq!(d1, report_napalm(28, mr_bp));

    let m2 = s.checkpoint();
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::STICKY_NAPALM, fpos)
        .until_cast();
    s.advance(70.ms());
    let d2 = s
        .events_for(b)
        .since(m2)
        .damaged(foe)
        .by_source_seat(b)
        .kind(DamageKind::Magical)
        .total();
    assert_eq!(d2, report_napalm(28, mr_bp) + report_napalm(24, mr_bp));
}

#[test]
fn napalm_excludes_radiance_and_uses_each_casters_stacks() {
    let (mut s, [b1, foe, b2]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .skills(&[(Ab::STICKY_NAPALM, 4), (Ab::FLAMEBREAK, 1)])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::HEART)
            .held(),
        Seat::rad(HeroId::BATRIDER)
            .offset(0, 100)
            .level(18)
            .skills(&[(Ab::STICKY_NAPALM, 1), (Ab::FLAMEBREAK, 1)])
            .passive(),
    ])
    .build();
    let fpos = s.view(foe).pos;
    s.hero(b1).cast_on(Ab::STICKY_NAPALM, fpos).until_cast();
    s.hero(b2).cast_on(Ab::STICKY_NAPALM, fpos).until_cast();
    s.advance(70.ms());
    let mr_bp = s.view(foe).magic_resist_bp();

    // Radiance burn must NOT trigger Sticky Napalm bonus damage.
    s.hero(b1).item("item_radiance");
    let (rad, mr) = (item("item_radiance"), s.checkpoint());
    s.wait_until(2.s(), "Radiance burns", |s| {
        s.events_for(b1).since(mr).damaged(foe).by(rad).total() > 0
    });
    assert_eq!(ab_dmg(&s, b1, mr, foe, Ab::STICKY_NAPALM), 0);

    // Each Batrider's Flamebreak triggers only its own Napalm stack rate (+24 vs +6).
    for (b, raw) in [(b1, 24), (b2, 6)] {
        let (target, m) = (s.view(foe).pos, s.checkpoint());
        s.hero(b).cast_on(Ab::FLAMEBREAK, target).until_hit_on(foe);
        assert_eq!(
            ab_dmg(&s, b, m, foe, Ab::STICKY_NAPALM),
            report_napalm(raw, mr_bp)
        );
    }
}

#[test]
fn flamebreak_knockback_takes_time_and_stops_at_a_valid_landing() {
    let (mut s, [b, foe]) = bat(400, 18, &[(Ab::FLAMEBREAK, 4)]);
    let from = s.view(foe).pos;
    s.hero(b)
        .cast_on(Ab::FLAMEBREAK, east(from, -50))
        .until_cast();
    s.wait_forced_move(foe);
    let p0 = s.view(foe).pos;
    s.advance(0.14.s());
    let mid = s.view(foe).pos;
    assert!(mid.y == from.y && mid.x > p0.x && mid.x < east(from, 250).x);
    s.wait_forced_move_end(foe);
    assert_eq!(s.view(foe).pos, east(from, 250));
    s.expect_effect(foe, Ef::FLAMEBREAK_BURN);
}

#[test]
fn firefly_ramps_speed_and_burns_the_start_of_a_long_path_after_death() {
    let (mut s, [b, foe]) = bat(150, 18, &[(Ab::FIREFLY, 4)]);
    let start = s.view(b).pos;
    s.plant_tree(b, offset(start, 0, 40));
    let (trees0, ms0) = (s.view_of(b).planted_trees.len(), s.view(b).move_speed);
    s.hero(b).cast(Ab::FIREFLY).until_cast();
    assert!(s.view(b).move_speed == ms0 && s.view_of(b).planted_trees.len() < trees0);

    s.hero(b).move_to(east(start, 4100));
    s.advance(6.67.s());
    assert!(
        s.view(b).move_speed == bota_proto::Fixed::from_ratio(3503, 10)
            && dist_units(s.view(b).pos, start) > 1600
    );

    s.hero(b).suicide();
    s.wait_death(b);
    assert_eq!(ab_hits_over(&mut s, b, foe, Ab::FIREFLY, 0.55.s()), [30]);
    s.advance(9.s());
    assert!(ab_hits_over(&mut s, b, foe, Ab::FIREFLY, 0.6.s()).is_empty());
}

#[test]
fn firefly_burns_shortly_after_cast_then_every_half_second() {
    let (mut s, [b, _]) = bat(150, 18, &[(Ab::FIREFLY, 4)]);
    let (m, t0) = (s.checkpoint(), s.game_time());
    s.hero(b).cast(Ab::FIREFLY).until_cast();
    s.advance(1.65.s());
    let burns: Vec<_> = s
        .events_for(b)
        .since(m)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::Damaged {
                amount,
                inflictor: Some(Inflictor::Ability(Ab::FIREFLY)),
                ..
            } if amount > 0 => Some((ev.time.saturating_sub(t0), amount)),
            _ => None,
        })
        .collect();
    assert!(
        burns.len() >= 3 && burns.iter().all(|&(_, a)| a == 30) && burns[0].0 < 0.25.s(),
        "{burns:?}"
    );
    for w in burns.windows(2) {
        let gap = w[1].0.saturating_sub(w[0].0);
        assert!(gap >= 0.45.s() && gap <= 0.55.s(), "{gap:?}");
    }
}

#[test]
fn flaming_lasso_delivers_the_listed_total_and_recast_keeps_the_new_tether() {
    for (lvl, raw_total) in [(1, 125), (2, 250), (3, 375)] {
        let (mut s, [b, foe]) = bat(150, 18, &[(Ab::FLAMING_LASSO, lvl)]);
        s.wtf(true);
        let (keep, m) = (
            r::NOMINAL_BP - s.view(foe).magic_resist_bp(),
            s.checkpoint(),
        );
        s.hero(b).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
        s.wait_effect_end(foe, Ef::FLAMING_LASSO);
        let hits = crate::support::ab_hits(&s, b, m, foe, Ab::FLAMING_LASSO);
        // 0.5 s pulses. Divide the remaining whole damage over the remaining pulses,
        // carrying the remainder to the end. Each mitigated hit rounds up on the wire.
        let mut remaining = raw_total;
        for (i, &hit) in hits.iter().enumerate() {
            let raw = remaining / (hits.len() - i) as i32;
            remaining -= raw;
            assert_eq!(hit, (raw * keep + r::NOMINAL_BP - 1) / r::NOMINAL_BP);
        }
        assert_eq!(remaining, 0);
        s.hero(b).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
        s.expect_effect(foe, Ef::FLAMING_LASSO);
        s.hero(b).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
        s.expect_effect(foe, Ef::FLAMING_LASSO);
    }
}

#[test]
fn lasso_pierces_immunity_tethers_two_and_consumes_linkens() {
    let (mut s, [b, foe, sec]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3)
            .scepter()
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .item(ItemId::LINKENS_SPHERE)
            .held(),
        Seat::dire(HeroId::SVEN).offset(220, 80).held(),
    ])
    .build();
    s.hero(b).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
    s.expect_no_effect(foe, Ef::FLAMING_LASSO);
    let cd = s.view(foe).item_cooldown(ItemId::LINKENS_SPHERE);
    assert!(cd > 13.5.s() && cd <= 14.s());

    s.hero(b).refresh_hero(true, true);
    s.activate_bkb(foe);
    s.hero(b).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
    assert!(s.view(foe).is_stunned());
    s.expect_effect(sec, Ef::FLAMING_LASSO);

    let v0 = s.view(foe).pos;
    s.hero(b).move_to(arena_east(-500));
    s.advance(1.5.s());
    assert!(
        dist_units(s.view(foe).pos, s.view(b).pos) <= 312
            && s.view(foe).pos.x < v0.x - fx(100)
            && s.view(b).is_disarmed()
    );

    s.hero(b).reset_hero();
    s.expect_no_effect(foe, Ef::FLAMING_LASSO);
    s.expect_no_effect(sec, Ef::FLAMING_LASSO);
}

#[test]
fn recasting_firefly_keeps_each_trails_damage_until_its_own_expiry() {
    let (mut s, [b, foe]) = bat(150, 18, &[(Ab::FIREFLY, 1)]);
    s.wtf(true);
    s.hero(b).cast(Ab::FIREFLY).until_cast();
    s.advance(0.5.s());
    s.hero(b)
        .at(arena_east(500))
        .learn(Ab::FIREFLY, 3)
        .cast(Ab::FIREFLY)
        .until_cast();
    assert_eq!(
        ab_hits_over(&mut s, b, foe, Ab::FIREFLY, 0.55.s())
            .iter()
            .sum::<i32>(),
        8
    );
    s.hero(foe).at(arena_east(640));
    assert_eq!(
        ab_hits_over(&mut s, b, foe, Ab::FIREFLY, 0.55.s())
            .iter()
            .sum::<i32>(),
        38
    );
}

#[test]
fn lasso_against_a_banished_or_motion_immune_victim_leaves_no_tether() {
    // 1. Puck Phase Shifts during Lasso cast point.
    let (mut s, [b, puck]) = duel(
        HeroId::BATRIDER,
        HeroId::PUCK,
        150,
        18,
        &[(Ab::FLAMING_LASSO, 3)],
    );
    s.hero(puck).level(7).learn(Ab::PHASE_SHIFT, 4);
    s.hero(b).cast_on(Ab::FLAMING_LASSO, puck);
    s.advance(50.ms());
    s.hero(puck).cast(Ab::PHASE_SHIFT);
    s.advance(0.6.s());
    s.expect_no_effect(puck, Ef::FLAMING_LASSO);
    assert!(!s.view(b).is_disarmed());

    // 2. Motion-immune Roshan after popping Spell Block.
    let (mut s2, [b2, _]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3)
            .item(ItemId::DAGON)
            .held(),
        Seat::dire(HeroId::PUDGE).east(150),
    ])
    .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
    .build();
    let (roshan, rpos) = s2.find_roshan_in_pit(b2);
    s2.hero(b2)
        .at(rpos)
        .hold()
        .use_item_on(ItemId::DAGON, roshan)
        .until_cast();
    s2.advance(100.ms());
    let _ = s2.hero(b2).try_cast_on(Ab::FLAMING_LASSO, roshan);
    s2.advance(0.5.s());
    s2.expect_no_effect(roshan, Ef::FLAMING_LASSO);
    assert!(!s2.view(b2).is_disarmed());
}

#[test]
fn napalm_triggers_on_an_attack_and_the_seed_damage_it_causes() {
    let (mut s, [b, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::new(
                SlotId(0),
                vec![
                    Ab::STICKY_NAPALM,
                    Ab::LEECH_SEED,
                    Ab::FLAMEBREAK,
                    Ab::FLAMING_LASSO,
                ],
            ),
            DraftedKit::new(
                SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
        ])
        .seats([
            Seat::rad(HeroId::BATRIDER)
                .at(ARENA_WEST)
                .level(18)
                .skills(&[(Ab::STICKY_NAPALM, 4), (Ab::LEECH_SEED, 4)])
                .held(),
            Seat::dire(HeroId::PUDGE).east(110).held(),
        ])
        .build();
    let (mr_bp, fpos) = (s.view(foe).magic_resist_bp(), s.view(foe).pos);
    s.hero(b).cast_on(Ab::STICKY_NAPALM, fpos).until_cast();
    let m = s.checkpoint();
    s.hero(b).cast_on(Ab::LEECH_SEED, foe).until_hit_on(foe);
    assert_eq!(
        ab_dmg(&s, b, m, foe, Ab::LEECH_SEED),
        report_napalm(80, mr_bp)
    );
    assert_eq!(
        ab_dmg(&s, b, m, foe, Ab::STICKY_NAPALM),
        2 * report_napalm(24, mr_bp)
    );
}

#[test]
fn batrider_smoldering_resin_deals_physical_damage_after_attack() {
    let (mut s, [b, lina]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER).held(),
        Seat::dire(HeroId::LINA).east(250).passive(),
    ])
    .build();
    s.hero(b)
        .attack(lina)
        .until_effect(lina, Ef::SMOLDERING_RESIN)
        .hold();
    let m = s.checkpoint();
    wait_ab_hits(&mut s, lina, m, lina, Ab::SMOLDERING_RESIN, 2.s());
    assert!(
        s.events_for(lina)
            .since(m)
            .damaged(lina)
            .by(Ab::SMOLDERING_RESIN)
            .kind(DamageKind::Physical)
            .any()
    );
}

#[test]
fn batrider_sticky_napalm_first_cast_deals_only_application_damage() {
    let (mut s, [b, lina]) = pduel(
        HeroId::BATRIDER,
        HeroId::LINA,
        250,
        1,
        &[(Ab::STICKY_NAPALM, 1)],
    );
    let (lpos, m) = (s.view(lina).pos, s.checkpoint());
    s.hero(b).cast_on(Ab::STICKY_NAPALM, lpos).until_cast();
    s.advance(1.s());
    assert!(ab_dmg(&s, lina, m, lina, Ab::STICKY_NAPALM_APPLICATION_DAMAGE) > 0);
    assert_eq!(ab_dmg(&s, lina, m, lina, Ab::STICKY_NAPALM), 0);
}

#[test]
fn flaming_lasso_keeps_its_kv_gap_while_batrider_walks() {
    let (mut s, [b, axe]) = duel(
        HeroId::BATRIDER,
        HeroId::AXE,
        150,
        7,
        &[(Ab::FLAMING_LASSO, 1)],
    );
    s.hero(b)
        .cast_on(Ab::FLAMING_LASSO, axe)
        .until_effect(axe, Ef::FLAMING_LASSO)
        .move_to(arena_east(-850));
    s.advance(1.07.s());
    s.expect_effect(axe, Ef::FLAMING_LASSO);
    let gap = Fixed {
        raw: bota_core::isqrt64(s.view(axe).pos.distance_squared(s.view(b).pos)) as i32,
    };
    assert!(
        (gap - fx(300)).abs() <= Fixed::from_ratio(1, 256),
        "{gap:?}"
    );
}

#[test]
fn batrider_flaming_lasso_grabs_enemy_during_force_staff_push() {
    let (mut s, [b, axe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(6)
            .learn(Ab::FLAMING_LASSO, 1),
        Seat::dire(HeroId::AXE).east(380).item(ItemId::FORCE_STAFF),
    ])
    .build();
    s.hero(axe).move_to(ARENA_WEST);
    s.hero(b).move_to(arena_east(380));
    s.advance(200.ms());
    s.hero(b).stop();
    s.hero(axe).use_item_on(ItemId::FORCE_STAFF, axe);
    s.hero(b).cast_on(Ab::FLAMING_LASSO, axe).until_cast();
    s.advance(400.ms());
    s.expect_effect(axe, Ef::FLAMING_LASSO);
}

#[test]
fn batrider_flaming_lasso_sets_stunned_and_phased() {
    let (mut s, [bat, axe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(18)
            .learn(Ab::FLAMING_LASSO, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(140).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(bat).cast_on(Ab::FLAMING_LASSO, axe);
    s.advance(0.5.s());

    s.observe(axe).stunned.assert_true();
    s.observe(axe).phased.assert_true();
}
