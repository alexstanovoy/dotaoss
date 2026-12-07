//! End-to-end causal tests for Batrider.

use bota_core::{Damage, rules as r};
use bota_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, dist_units, east, ms, offset, secs};

fn mr_keep_bp(magic_resist: Fixed) -> i32 {
    r::NOMINAL_BP
        - (i64::from(magic_resist.raw) * i64::from(r::NOMINAL_BP) / i64::from(Fixed::ONE.raw))
            as i32
}

fn report_napalm(raw: i32, keep: i32) -> i32 {
    Damage::whole(raw).basis_points(keep).ceil()
}

#[test]
fn napalm_casts_without_turning_and_only_earlier_stacks_amplify_application() {
    let mid = bota_proto::Vec2::from_ints(7000, 7000);
    let (mut s, [bat, foe]) = TestServer::arena_duel_at(HeroId::BATRIDER, HeroId::PUDGE, 300);
    s.hero(bat)
        .at(mid)
        .level(18)
        .learn(Ab::STICKY_NAPALM, 4)
        .control(bat, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe).at(offset(mid, 100, 100)).hold();

    // Face Batrider SW (away from foe) on dry open mid lane, staying well inside 525u Napalm range.
    s.hero(bat).move_to(offset(mid, -200, -200));
    s.advance(ms(300));
    s.hero(bat).hold();
    s.advance(ms(100));
    let facing = s.view(bat).facing;
    let keep = mr_keep_bp(s.view(foe).magic_resist);

    let m1 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(bat).cast_on(Ab::STICKY_NAPALM, __v1).until_cast();
    assert_eq!(
        s.view(bat).facing,
        facing,
        "Sticky Napalm casts without turning"
    );
    s.hero(bat).hold();
    s.advance(ms(70));
    assert!(s.view(foe).has_effect(Ef::STICKY_NAPALM));
    assert_eq!(
        s.events_for(bat)
            .since(m1)
            .damaged(foe)
            .by_source_seat(bat)
            .kind(bota_proto::DamageKind::Magical)
            .total(),
        report_napalm(28, keep),
        "first cast deals base application damage without self-amplification"
    );

    // Second cast gets amplified by the 1 earlier stack (+24 raw).
    let m2 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(bat)
        .refresh_hero(true, true)
        .cast_on(Ab::STICKY_NAPALM, __v1)
        .until_cast();
    s.advance(ms(70));
    assert_eq!(
        s.events_for(bat)
            .since(m2)
            .damaged(foe)
            .by_source_seat(bat)
            .kind(bota_proto::DamageKind::Magical)
            .total(),
        report_napalm(28, keep) + report_napalm(24, keep)
    );
}

#[test]
fn napalm_excludes_radiance_and_uses_each_casters_stacks() {
    let (mut s, [bat1, foe, bat2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 300)),
            SeatSpec::radiant(HeroId::BATRIDER).at(offset(ARENA_WEST, 0, 100)),
        ])
        .build();
    s.hero(bat1)
        .level(18)
        .learn(Ab::STICKY_NAPALM, 4)
        .learn(Ab::FLAMEBREAK, 1)
        .control(bat1, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(bat2)
        .level(18)
        .learn(Ab::STICKY_NAPALM, 1)
        .learn(Ab::FLAMEBREAK, 1)
        .control(bat2, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe).item(ItemId::HEART).hold();

    let foe_pos = s.view(foe).pos;
    s.hero(bat1)
        .cast_on(Ab::STICKY_NAPALM, foe_pos)
        .until_cast();
    s.hero(bat2)
        .cast_on(Ab::STICKY_NAPALM, foe_pos)
        .until_cast();
    s.advance(ms(70));
    let keep = mr_keep_bp(s.view(foe).magic_resist);

    // Radiance burn must NOT trigger Sticky Napalm bonus damage.
    s.hero(bat1).item("item_radiance");
    let mr = s.checkpoint();
    s.wait_until(secs(2.0), "Radiance burns foe", |s| {
        s.events_for(bat1)
            .since(mr)
            .damaged(foe)
            .by(Inflictor::Item(
                bota_core::item_by_key("item_radiance").expect("radiance"),
            ))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(bat1)
            .since(mr)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::STICKY_NAPALM))
            .total(),
        0,
        "Radiance excluded from Sticky Napalm"
    );

    // Bat1 Flamebreak triggers Bat1's L4 (+24) stack; Bat2 Flamebreak triggers Bat2's L1 (+6) stack.
    let m1 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(bat1).cast_on(Ab::FLAMEBREAK, __v1).until_cast();
    s.wait_until(secs(1.5), "Bat1 Flamebreak lands", |s| {
        s.events_for(bat1)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FLAMEBREAK))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(bat1)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::STICKY_NAPALM))
            .amounts()[0],
        report_napalm(24, keep)
    );

    let m2 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(bat2).cast_on(Ab::FLAMEBREAK, __v1).until_cast();
    s.wait_until(secs(1.5), "Bat2 Flamebreak lands", |s| {
        s.events_for(bat2)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FLAMEBREAK))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(bat2)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::STICKY_NAPALM))
            .amounts()[0],
        report_napalm(6, keep)
    );
}

#[test]
fn flamebreak_knockback_takes_time_and_stops_at_a_valid_landing() {
    let (mut s, [bat, foe]) = TestServer::arena_duel_at(HeroId::BATRIDER, HeroId::PUDGE, 400);
    s.hero(bat).level(18).learn(Ab::FLAMEBREAK, 4).hold();
    s.hero(foe).hold();

    let from = s.view(foe).pos;
    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, east(from, -50))
        .until_cast();
    s.wait_until(secs(1.5), "Flamebreak knockback starts", |s| {
        s.view(foe).forced.is_some()
    });
    let at_start = s.view(foe).pos;
    s.advance(secs(0.14));
    let during = s.view(foe).pos;
    assert_eq!(during.y, from.y);
    assert!(during.x > at_start.x && during.x < east(from, 250).x);

    s.wait_until(secs(1.0), "Flamebreak knockback ends", |s| {
        s.view(foe).forced.is_none()
    });
    assert_eq!(s.view(foe).pos, east(from, 250));
    assert!(s.view(foe).has_effect(Ef::FLAMEBREAK_BURN));
}

#[test]
fn firefly_ramps_speed_and_burns_the_start_of_a_long_path_after_death() {
    let (mut s, [bat, foe]) = TestServer::arena_duel_at(HeroId::BATRIDER, HeroId::PUDGE, 150);
    s.hero(bat).level(18).learn(Ab::FIREFLY, 4).hold();
    s.hero(foe).hold();

    let start = s.view(bat).pos;
    s.plant_tree(bat, offset(start, 0, 40));
    let trees_before = s.view_of(bat).planted_trees.len();
    let base_ms = s.view(bat).move_speed;

    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    assert_eq!(s.view(bat).move_speed, base_ms);
    assert!(
        s.view_of(bat).planted_trees.len() < trees_before,
        "Firefly fells adjacent tree"
    );

    s.hero(bat).move_to(east(start, 4100));
    s.advance(secs(6.67));
    let midway = s.view(bat).move_speed;
    assert!(
        (midway.to_f32() - 350.3).abs() < 2.0,
        "Firefly speed ramps toward +30%, got {midway}"
    );
    assert!(dist_units(s.view(bat).pos, start) > 1600);

    // Kill Batrider; trail at start still burns foe, then expires.
    s.hero(bat).suicide();
    s.wait_for_death(bat, secs(1.0));
    let m1 = s.checkpoint();
    s.advance(secs(0.55));
    assert_eq!(
        s.events_for(bat)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FIREFLY))
            .total(),
        30
    );
    s.advance(secs(9.0));
    let m2 = s.checkpoint();
    s.advance(secs(0.6));
    assert_eq!(
        s.events_for(bat)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FIREFLY))
            .total(),
        0
    );
}

#[test]
fn firefly_burns_shortly_after_cast_then_every_half_second() {
    let (mut s, [bat, foe]) = TestServer::arena_duel_at(HeroId::BATRIDER, HeroId::PUDGE, 150);
    s.hero(bat).level(18).learn(Ab::FIREFLY, 4).hold();
    s.hero(foe).hold();

    let mark = s.checkpoint();
    let t0 = s.game_time();
    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    s.advance(secs(1.65));

    let burns: Vec<_> = s
        .events_for(bat)
        .since(mark)
        .all()
        .filter_map(|ev| match ev.kind {
            bota_proto::EventKind::Damaged {
                amount,
                inflictor: Some(Inflictor::Ability(Ab::FIREFLY)),
                ..
            } if amount > 0 => Some((ev.time.saturating_sub(t0), amount)),
            _ => None,
        })
        .collect();
    assert!(burns.len() >= 3, "expected at least 3 burns, got {burns:?}");
    assert!(burns.iter().all(|&(_, amt)| amt == 30), "{burns:?}");
    assert!(
        burns[0].0 < secs(0.25),
        "first burn fires ~0.1s after cast: {:?}",
        burns[0]
    );
    for w in burns.windows(2) {
        let gap = w[1].0.saturating_sub(w[0].0);
        assert!(
            gap >= secs(0.45) && gap <= secs(0.55),
            "subsequent burns spaced by 0.5s, got {gap:?}"
        );
    }
}

#[test]
fn flaming_lasso_delivers_the_listed_total_and_recast_keeps_the_new_tether() {
    for (level, raw_total) in [(1, 125), (2, 250), (3, 375)] {
        let (mut s, [bat, foe]) = TestServer::arena_duel_at(HeroId::BATRIDER, HeroId::PUDGE, 150);
        s.wtf(true);
        s.hero(bat).level(18).learn(Ab::FLAMING_LASSO, level).hold();
        s.hero(foe).hold();
        let keep = mr_keep_bp(s.view(foe).magic_resist);

        let mark = s.checkpoint();
        s.hero(bat).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
        s.wait_for_effect_end(foe, Ef::FLAMING_LASSO, secs(5.0));
        let total = s
            .events_for(bat)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FLAMING_LASSO))
            .total();
        let expected_approx = raw_total * keep / r::NOMINAL_BP;
        assert!(
            (total - expected_approx).abs() <= 10,
            "L{level} Lasso total={total}, expected ~{expected_approx}"
        );

        // Recasting while active preserves the new tether.
        s.hero(bat).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
        assert!(s.view(foe).has_effect(Ef::FLAMING_LASSO));
        s.hero(bat).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
        assert!(s.view(foe).has_effect(Ef::FLAMING_LASSO));
    }
}

#[test]
fn lasso_pierces_immunity_tethers_two_and_consumes_linkens() {
    let (mut s, [bat, foe, secondary]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 150)),
            SeatSpec::dire(HeroId::SVEN).at(offset(ARENA_WEST, 220, 80)),
        ])
        .build();
    s.hero(bat)
        .level(18)
        .learn(Ab::FLAMING_LASSO, 3)
        .scepter()
        .hold();
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_black_king_bar")
        .hold();
    s.hero(secondary).hold();

    s.hero(bat).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
    assert!(!s.view(foe).has_effect(Ef::FLAMING_LASSO));
    let lk_cd = s.ticks_to_dur(s.view(foe).item(ItemId::LINKENS_SPHERE).cooldown_left);
    assert!(
        lk_cd > secs(13.5) && lk_cd <= secs(14.0),
        "Linken's 14s cd, got {lk_cd:?}"
    );

    s.hero(bat).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar");
    s.hero(bat).cast_on(Ab::FLAMING_LASSO, foe).until_cast();
    assert!(s.view(foe).is_stunned());
    assert!(s.view(secondary).has_effect(Ef::FLAMING_LASSO));

    let victim_start = s.view(foe).pos;
    s.hero(bat).move_to(east(ARENA_WEST, -500));
    s.advance(secs(1.5));
    assert!(dist_units(s.view(foe).pos, s.view(bat).pos) <= 312);
    assert!(s.view(foe).pos.x < victim_start.x - Fixed::from_int(100));
    assert!(s.view(bat).is_disarmed());

    s.hero(bat).reset_hero();
    assert!(!s.view(foe).has_effect(Ef::FLAMING_LASSO));
    assert!(!s.view(secondary).has_effect(Ef::FLAMING_LASSO));
}

#[test]
fn recasting_firefly_keeps_each_trails_damage_until_its_own_expiry() {
    let (mut s, [bat, foe]) = TestServer::arena_duel_at(HeroId::BATRIDER, HeroId::PUDGE, 150);
    s.wtf(true);
    s.hero(bat).level(18).learn(Ab::FIREFLY, 1).hold();
    s.hero(foe).hold();

    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    s.advance(secs(0.5));
    s.hero(bat)
        .at(east(ARENA_WEST, 500))
        .learn(Ab::FIREFLY, 3)
        .cast(Ab::FIREFLY)
        .until_cast();

    let m1 = s.checkpoint();
    s.advance(secs(0.55));
    assert_eq!(
        s.events_for(bat)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FIREFLY))
            .total(),
        8,
        "foe in L1 trail takes L1 burn (8)"
    );

    s.hero(foe).at(east(ARENA_WEST, 640));
    let m2 = s.checkpoint();
    s.advance(secs(0.55));
    assert_eq!(
        s.events_for(bat)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FIREFLY))
            .total(),
        38,
        "overlapping L1 + L4 trails deal 8 + 30 = 38"
    );
}

#[test]
fn lasso_against_a_banished_or_motion_immune_victim_leaves_no_tether() {
    // 1. Victim banishes itself during Lasso cast point (Puck Phase Shift).
    let (mut s, [bat, puck]) = TestServer::arena_duel_at(HeroId::BATRIDER, HeroId::PUCK, 150);
    s.hero(bat).level(18).learn(Ab::FLAMING_LASSO, 3).hold();
    s.hero(puck).level(7).learn(Ab::PHASE_SHIFT, 4).hold();
    s.hero(bat).cast_on(Ab::FLAMING_LASSO, puck);
    s.advance(ms(50));
    s.hero(puck).cast(Ab::PHASE_SHIFT);
    s.advance(secs(0.6));
    assert!(!s.view(puck).has_effect(Ef::FLAMING_LASSO));
    assert!(!s.view(bat).is_disarmed());

    // 2. Motion-immune victim (Roshan, after popping Spell Block).
    let (mut s2, [bat2, _foe]) = TestServer::builder()
        .arena_defaults()
        .rule(|r| r.objectives = bota_proto::ObjectiveSet::of(bota_proto::ObjectiveKind::Roshan))
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 150)),
        ])
        .build();
    let (roshan, rpos) = s2.find_roshan_in_pit(bat2);
    s2.hero(bat2)
        .level(18)
        .learn(Ab::FLAMING_LASSO, 3)
        .item(ItemId::DAGON)
        .at(rpos)
        .hold();
    s2.hero(bat2)
        .use_item_on(ItemId::DAGON, roshan)
        .until_cast();
    s2.advance(ms(100));
    let _ = s2.hero(bat2).try_cast_on(Ab::FLAMING_LASSO, roshan);
    s2.advance(secs(0.5));
    assert!(!s2.unit_view(roshan).has_effect(Ef::FLAMING_LASSO));
    assert!(!s2.view(bat2).is_disarmed());
}

#[test]
fn napalm_triggers_on_an_attack_and_the_seed_damage_it_causes() {
    let (mut s, [bat, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            bota_proto::DraftedKit::new(
                bota_proto::SlotId(0),
                vec![
                    Ab::STICKY_NAPALM,
                    Ab::LEECH_SEED,
                    Ab::FLAMEBREAK,
                    Ab::FLAMING_LASSO,
                ],
            ),
            bota_proto::DraftedKit::new(
                bota_proto::SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 110)),
        ])
        .build();
    s.hero(bat)
        .level(18)
        .learn(Ab::STICKY_NAPALM, 4)
        .learn(Ab::LEECH_SEED, 4)
        .hold();
    s.hero(foe).hold();

    let keep = mr_keep_bp(s.view(foe).magic_resist);
    let __v1 = s.view(foe).pos;
    s.hero(bat).cast_on(Ab::STICKY_NAPALM, __v1).until_cast();
    let mark = s.checkpoint();
    s.hero(bat).cast_on(Ab::LEECH_SEED, foe).until_cast();
    s.wait_until(secs(1.5), "Leech Seed damage lands", |s| {
        s.events_for(bat)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::LEECH_SEED))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(bat)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::LEECH_SEED))
            .total(),
        report_napalm(80, keep)
    );
    assert_eq!(
        s.events_for(bat)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::STICKY_NAPALM))
            .total(),
        2 * report_napalm(24, keep)
    );
}

#[test]
fn batrider_smoldering_resin_deals_physical_damage_after_attack() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [bat, lina]) = TestServer::arena_duel_held(HeroId::BATRIDER, HeroId::LINA, 250);
    s.hold_and_disarm_all(&[lina], secs(15.0));

    s.hero(bat).attack(lina);
    s.wait_for_effect(lina, EffectId::SMOLDERING_RESIN, secs(4.0));
    s.hero(bat).hold();

    let mark = s.checkpoint();
    s.wait_until(secs(2.0), "Smoldering Resin ticks on Lina", |s| {
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by(Inflictor::Ability(AbilityId::SMOLDERING_RESIN))
            .any()
    });
    assert!(
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by(Inflictor::Ability(AbilityId::SMOLDERING_RESIN))
            .kind(DamageKind::Physical)
            .any()
    );
}

#[test]
fn batrider_sticky_napalm_first_cast_deals_only_application_damage() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [bat, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(ARENA_WEST)
                .learn(AbilityId::STICKY_NAPALM, 1),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[bat, lina], secs(15.0));

    let mark = s.checkpoint();
    let lina_pos = s.view(lina).pos;
    s.hero(bat)
        .cast_on(AbilityId::STICKY_NAPALM, lina_pos)
        .until_cast();
    s.advance(secs(1.0));
    s.events_for(lina)
        .since(mark)
        .damaged(lina)
        .by(Inflictor::Ability(
            AbilityId::STICKY_NAPALM_APPLICATION_DAMAGE,
        ))
        .assert_any();
    s.events_for(lina)
        .since(mark)
        .damaged(lina)
        .by(Inflictor::Ability(AbilityId::STICKY_NAPALM))
        .assert_none();
}

#[test]
fn flaming_lasso_keeps_its_kv_gap_while_batrider_walks() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [bat, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::FLAMING_LASSO, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hero(bat)
        .cast_on(AbilityId::FLAMING_LASSO, axe)
        .until_effect(axe, EffectId::FLAMING_LASSO);
    s.hero(bat).move_to(ARENA_WEST - Vec2::from_ints(850, 0));
    s.advance(secs(1.07));
    assert!(s.view(axe).has_effect(EffectId::FLAMING_LASSO));
    let distance = bota_core::isqrt64(s.view(axe).pos.distance_squared(s.view(bat).pos));
    let gap = Fixed {
        raw: distance as i32,
    };
    assert!(
        (gap - Fixed::from_int(300)).abs() <= Fixed::from_ratio(1, 256),
        "Flaming Lasso gap must be 300, got {gap:?}"
    );
}

#[test]
fn batrider_flaming_lasso_grabs_enemy_during_force_staff_push() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [bat, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(ARENA)
                .level(6)
                .learn(Ab::FLAMING_LASSO, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(380))
                .item("item_force_staff"),
        ])
        .build();
    s.hero(axe).move_to(ARENA);
    s.hero(bat).move_to(arena_east(380));
    s.advance(ms(200));
    s.hero(bat).stop();
    s.hero(axe).use_item_on("item_force_staff", axe);
    s.hero(bat).cast_on(Ab::FLAMING_LASSO, axe).until_cast();
    s.advance(ms(400));
    assert!(
        s.view(axe).has_effect(Ef::FLAMING_LASSO),
        "Flaming Lasso grabs enemy during Force Staff forced movement"
    );
}
