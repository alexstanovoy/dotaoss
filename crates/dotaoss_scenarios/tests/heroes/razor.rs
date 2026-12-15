//! Razor (`npc_dota_hero_razor`) Dota 7.42 behavioral E2E tests.

use std::time::Duration;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, Team};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

use dotaoss_scenarios::helpers::{
    HOME, RIVER, arena, assert_dmg_by, assert_no_dmg_by, dmg_by, fx, home_at, home_dx,
    passive_arena, pt, solo_mid,
};

fn razor() -> Seat {
    Seat::rad(HeroId::RAZOR).at(HOME)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

#[test]
fn razor_base_stats_innate_unstable_current_break_and_generic_talents() {
    let (mut s, [razor, _]) = arena([razor(), pudge(1200)]);
    // Base 280 MS * (1 + 1% at L1) = 282.8.
    assert_eq!(s.view(razor).move_speed, Fixed::from_ratio(280 * 101, 100));

    // Level 20: +20% MS from Unstable Current -> 280 * 1.20 = 336.
    s.hero(razor).level(20).max_abilities();
    s.advance(50.ms());
    assert_eq!(s.view(razor).move_speed, fx(336));

    // Break suspends Unstable Current -> back to 280 MS, then restores.
    s.apply_pure_break(razor);
    assert_eq!(s.view(razor).move_speed, fx(280));
    s.wait_status_end(razor, StatusFlags::BROKEN);
    assert_eq!(s.view(razor).move_speed, fx(336));

    // Generic stat talents: L10 +4 Armor and L15 +12 Strength.
    let (armor0, str0) = (s.view(razor).armor, s.view(razor).attributes.strength);
    s.hero(razor)
        .talent("special_bonus_armor_4")
        .talent("special_bonus_strength_12");
    s.advance(50.ms());
    assert_eq!(s.view(razor).armor, armor0 + fx(4));
    assert_eq!(s.view(razor).attributes.strength, str0 + fx(12));
}

#[test]
fn razor_plasma_field_double_hit_distance_scaling_dispel_immunity_and_talents() {
    let (mut s, [razor, far, near, ally_dispeller]) = passive_arena([
        razor().level(12).learn(Ab::PLASMA_FIELD, 4),
        pudge(650).level(15).item("item_black_king_bar"),
        pudge(120).level(15),
        Seat::dire(HeroId::ABADDON)
            .at(home_dx(750))
            .level(3)
            .learn(Ab::APHOTIC_SHIELD, 1),
    ]);
    for seat in [razor, far, near, ally_dispeller] {
        s.hero(seat).root_self(15.s());
    }
    let (near_hp0, far_hp0) = (s.view(near).hp, s.view(far).hp);

    // Outward pass (~1.27s): far takes more damage than near; slow is basic dispellable.
    let _ = s.hero(razor).cast(Ab::PLASMA_FIELD);
    s.wait_until(1.6.s(), "far hit on outward pass", |s| {
        s.view(far).hp < far_hp0 && s.view(far).has_effect(Ef::PLASMA_FIELD_SLOW)
    });
    let (near_mid, far_mid) = (s.view(near).hp, s.view(far).hp);
    let (near_dmg1, far_dmg1) = (near_hp0 - near_mid, far_hp0 - far_mid);
    assert!(near_dmg1 > 0 && far_dmg1 > near_dmg1);
    s.hero(ally_dispeller)
        .cast_on(Ab::APHOTIC_SHIELD, far)
        .until_cast();
    s.advance(50.ms());
    s.expect_no_effect(far, Ef::PLASMA_FIELD_SLOW);

    // Inward pass hits both enemies a second time.
    assert_dmg_by(&mut s, far, far, Ab::PLASMA_FIELD, |s| s.advance(1.6.s()));
    assert!(s.view(near).hp < near_mid);

    // Under 7.42 Debuff Immunity (BKB): magical damage reduced (+60% MR), slow suppressed.
    s.hero(razor).refresh_hero(true, true);
    s.hero(far).use_item("item_black_king_bar").until_cast();
    s.advance(50.ms());
    let (immune_hp, immune_ms) = (s.view(far).hp, s.view(far).move_speed);
    let bkb_hits = dmg_by(&mut s, far, far, Ab::PLASMA_FIELD, |s| {
        let _ = s.hero(razor).cast(Ab::PLASMA_FIELD);
        s.advance(2.8.s());
    });
    assert!(bkb_hits > 0 && s.view(far).hp < immune_hp && bkb_hits < far_dmg1 * 2);
    assert_eq!(s.view(far).move_speed, immune_ms);

    // L10 slow duration (+0.75s -> 2.25s) + L25 second ring after 0.8s (-30% dmg).
    let (mut s2, [r2, f2]) = passive_arena([
        self::razor()
            .level(25)
            .learn(Ab::PLASMA_FIELD, 4)
            .talent("special_bonus_unique_razor_4")
            .talent("special_bonus_unique_razor_plasmafield_second_ring"),
        pudge(650).level(25),
    ]);
    s2.hero(r2).root_self(10.s());
    s2.hero(f2).root_self(10.s());
    let total_two_rings = dmg_by(&mut s2, f2, f2, Ab::PLASMA_FIELD, |s| {
        let _ = s.hero(r2).cast(Ab::PLASMA_FIELD);
        s.advance(3.5.s());
    });
    assert!(total_two_rings > far_dmg1 * 3);
    s2.expect_effect(f2, Ef::PLASMA_FIELD_SLOW);
}

#[test]
fn razor_plasma_field_ring_width_and_round_trip() {
    // Plasma Field reaches 700 + 200 ring width + 24 hero hull = 924u over ~1.27s out + ~1.27s back.
    let (mut s, [razor, edge, close, oor]) = passive_arena([
        razor().level(12).learn(Ab::PLASMA_FIELD, 4),
        pudge(910).level(15),
        Seat::dire(HeroId::PUDGE).at(home_at(0, 60)).level(15),
        pudge(960).level(15),
    ]);
    for seat in [razor, edge, close, oor] {
        s.hero(seat).root_self(10.s());
    }
    let (edge_hp0, oor_hp0) = (s.view(edge).hp, s.view(oor).hp);
    let m0 = s.checkpoint();
    let _ = s.hero(razor).cast(Ab::PLASMA_FIELD);
    s.advance(1.15.s());
    assert!(s.view(edge).hp >= edge_hp0);
    s.advance(300.ms());
    assert_eq!(
        s.events_for(edge)
            .since(m0)
            .damaged(edge)
            .by(Ab::PLASMA_FIELD)
            .count(),
        2
    );
    assert!(s.view(oor).hp >= oor_hp0);
    s.advance(700.ms());
    let close_mid = s.view(close).hp;
    s.advance(600.ms());
    assert!(s.view(close).hp < close_mid);
}

#[test]
fn razor_eye_of_the_storm_includes_victim_hull_reach() {
    // Eye of the Storm includes victim hull radius (500 + 24 = 524u).
    let (mut s, [razor, edge, far]) = arena([
        razor()
            .level(18)
            .learn(Ab::EYE_OF_THE_STORM, 3)
            .no_auto_attack(),
        pudge(515).level(15),
        pudge(535).level(15),
    ]);
    let (hp_edge, hp_far) = (s.view(edge).hp, s.view(far).hp);
    let _ = s.hero(razor).cast(Ab::EYE_OF_THE_STORM);
    s.advance(600.ms());
    assert!(s.view(edge).hp < hp_edge && s.view(far).hp >= hp_far);
}

#[test]
fn razor_static_link_drain_linger_break_immunity_talents_and_move_attack() {
    let (mut s, [razor, foe, abaddon]) = arena([
        razor()
            .level(25)
            .learn(Ab::STATIC_LINK, 4)
            .talent("special_bonus_unique_razor")
            .talent("special_bonus_unique_razor_static_link_aspd"),
        pudge(350)
            .level(20)
            .item("item_black_king_bar")
            .no_auto_attack(),
        Seat::dire(HeroId::ABADDON)
            .at(home_dx(450))
            .level(3)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .no_auto_attack(),
    ]);
    s.hero(foe).root_self(25.s());

    let (r_dmg0, r_as0, f_dmg0) = (
        s.view(razor).attack_damage,
        s.view(razor).attack_speed,
        s.view(foe).attack_damage,
    );
    s.hero(razor).cast_on(Ab::STATIC_LINK, foe).until_cast();
    s.advance(2.2.s());
    s.expect_effect(razor, Ef::STATIC_LINK_BUFF);
    s.expect_effect(foe, Ef::STATIC_LINK_DEBUFF);
    assert_eq!(
        (
            s.view(razor).attack_damage,
            s.view(razor).attack_speed,
            s.view(foe).attack_damage,
        ),
        (r_dmg0 + 60, r_as0 + 60, f_dmg0 - 60)
    );

    // Undispellable by Strong Dispel; persists through BKB.
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(50.ms());
    s.expect_effect(foe, Ef::STATIC_LINK_DEBUFF);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(50.ms());
    s.expect_effect(foe, Ef::STATIC_LINK_DEBUFF);

    // Move while attacking linked target.
    let start_pos = s.view(razor).pos;
    s.measure(foe, |s| {
        s.hero(razor).move_to(home_at(0, 400));
        s.advance(1.s());
    })
    .damaged(foe)
    .assert_any();
    assert!(s.view(razor).pos.y > start_pos.y + fx(150));

    // Break link by exceeding 800 break range -> buff lingers for 18s.
    let stolen = s.view(razor).attack_damage - r_dmg0;
    assert!(stolen >= 60);
    s.hero(foe).at(home_dx(1600));
    s.advance(100.ms());
    assert_eq!(s.view(razor).attack_damage, r_dmg0 + stolen);
    s.advance(16.5.s());
    s.expect_effect(razor, Ef::STATIC_LINK_BUFF);
    s.advance(2.s());
    s.expect_no_effect(razor, Ef::STATIC_LINK_BUFF);
    assert_eq!(s.view(razor).attack_damage, r_dmg0);
}

#[test]
fn razor_storm_surge_spell_target_attack_proc_break_l20_and_shard_in_storm() {
    let (mut s, [razor, sven]) = arena([
        razor()
            .level(20)
            .skills(&[(Ab::STORM_SURGE, 4), (Ab::EYE_OF_THE_STORM, 3)])
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .at(home_dx(350))
            .level(10)
            .learn(Ab::STORM_BOLT, 1),
    ]);
    s.hero(sven).disarm_self(3.s());
    let creeps: Vec<_> = (0..4)
        .map(|i| {
            let c = s.spawn_demo_neutral_at(razor, NeutralKind::Kobold, home_at(200 + i * 40, 80));
            s.hero(razor).stun(c, 30.s());
            c
        })
        .collect();

    // Unit-targeted Storm Bolt triggers 100% Storm Surge on <= 3 targets (Sven + 2 closest creeps).
    let sven_hp0 = s.view(sven).hp;
    s.hero(sven).cast_on(Ab::STORM_BOLT, razor).until_cast();
    s.wait_effect(sven, Ef::STORM_SURGE_SLOW);
    assert!(s.view(sven).hp < sven_hp0);
    assert_eq!(
        creeps
            .iter()
            .filter(|&&c| s.unit_view(c).has_effect(Ef::STORM_SURGE_SLOW))
            .count(),
        2
    );

    // Break disables Storm Surge on enemy attacks.
    s.advance(3.2.s());
    s.hero(sven).at(home_dx(120));
    s.apply_pure_break(razor);
    assert_no_dmg_by(&mut s, sven, sven, Ab::STORM_SURGE, |s| {
        let _ = s.hero(sven).attack(razor);
        s.advance(2.s());
    });

    // L20 talent + Shard during Eye of the Storm hits ALL enemies inside storm radius.
    s.wait_status_end(razor, StatusFlags::BROKEN);
    let _ = s
        .hero(razor)
        .talent("special_bonus_unique_razor_storm_surge_damage_and_slow")
        .shard()
        .cast(Ab::EYE_OF_THE_STORM);
    let _ = s.hero(sven).attack(razor);
    s.wait_until(
        10.s(),
        "Shard Storm Surge during Eye of the Storm strikes all creeps",
        |s| {
            creeps.iter().all(|&c| {
                s.try_unit_view(c)
                    .is_none_or(|u| u.has_effect(Ef::STORM_SURGE_SLOW))
            })
        },
    );
}

#[test]
fn razor_eye_of_the_storm_timing_armor_and_static_link_priority() {
    let (mut s, [razor, foe]) = passive_arena([
        razor()
            .level(20)
            .skills(&[(Ab::STATIC_LINK, 4), (Ab::EYE_OF_THE_STORM, 3)]),
        pudge(300).level(15),
    ]);
    let low = s.spawn_demo_neutral_at(razor, NeutralKind::Kobold, home_dx(200));
    s.hero(razor).stun(low, 10.s());
    let (arm0, hp0) = (s.unit_view(low).armor, s.unit_view(low).hp);

    // 0 damage at t=0, no strike before 0.5s, first strike at 0.5s reduces armor by 1 on lowest-HP unit.
    let _ = s.hero(razor).cast(Ab::EYE_OF_THE_STORM);
    assert_eq!((s.unit_view(low).armor, s.unit_view(low).hp), (arm0, hp0));
    s.advance(400.ms());
    assert_eq!(s.unit_view(low).armor, arm0);
    s.advance(160.ms());
    assert_eq!(s.unit_view(low).armor, arm0 - fx(1));
    assert!(s.unit_view(low).hp < hp0);

    // Static Link prioritizes linked hero over lower-HP creep.
    let hero_arm0 = s.view(foe).armor;
    s.hero(razor).cast_on(Ab::STATIC_LINK, foe).until_cast();
    s.advance(600.ms());
    assert!(s.view(foe).armor < hero_arm0);
}

#[test]
fn razor_eye_of_the_storm_l20_scepter_buildings_and_stacking() {
    let (mut s, [razor, foe]) = passive_arena([
        razor()
            .level(20)
            .learn(Ab::EYE_OF_THE_STORM, 3)
            .talent("special_bonus_unique_razor_2")
            .scepter(),
        pudge(0).level(20),
    ]);
    let tower = s.nearest_tower(razor, Team::Dire, HOME);
    let tpos = s.unit_view(tower).pos;
    s.hero(razor).at(tpos + pt(-250, 0)).invulnerable(true);
    s.hero(foe).at(tpos + pt(-250, 200));
    s.advance(100.ms());
    let (t_hp0, h_hp0) = (s.unit_view(tower).hp, s.view(foe).hp);
    let _ = s.hero(razor).cast(Ab::EYE_OF_THE_STORM);
    assert_eq!(s.unit_view(tower).hp, t_hp0);
    s.advance(450.ms());
    assert!(s.unit_view(tower).hp < t_hp0 && s.view(foe).hp < h_hp0);

    // Stacking a second Eye of the Storm doubles strike rate.
    let _ = s
        .hero(razor)
        .refresh_hero(true, true)
        .cast(Ab::EYE_OF_THE_STORM);
    let hits = s
        .measure(foe, |s| s.advance(500.ms()))
        .damaged(foe)
        .by(Ab::EYE_OF_THE_STORM)
        .count();
    assert!(hits >= 2, "stacked hits={hits}");
}

#[test]
fn razor_storm_surge_prioritizes_a_second_hero_over_nearer_creeps() {
    let (mut s, [razor, lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR).learn(Ab::STORM_SURGE, 1),
        Seat::dire(HeroId::LION).east(1200).learn(Ab::HEX, 1),
        Seat::dire(HeroId::SVEN).east(1400),
    ])
    .with_spectator()
    .passive()
    .build();
    let (_, camp_pos) = s.spawn_camp_neutral(razor, NeutralKind::Tadpole);
    let rpos = camp_pos + pt(-290, 0);
    s.hero(razor).at(rpos).root_self(10.s());
    s.hero(lion).at(rpos + pt(-525, 0)).root_self(10.s());
    s.hero(sven).at(rpos + pt(-435, -250)).root_self(10.s());
    let mark = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, razor).until_cast();
    s.advance(1.s());
    assert!(s.ability_damage_since(lion, mark, Ab::STORM_SURGE, lion) > 0);
    assert!(s.ability_damage_since(sven, mark, Ab::STORM_SURGE, sven) > 0);
}

#[test]
fn refresher_shard_cannot_let_razor_relink_a_hero_he_is_still_draining() {
    let (mut s, [razor, axe]) = arena([
        Seat::rad(HeroId::RAZOR)
            .learn(Ab::STATIC_LINK, 1)
            .item(ItemId::REFRESHER_SHARD),
        Seat::dire(HeroId::AXE).east(275),
    ]);
    s.hero(razor)
        .cast_on(Ab::STATIC_LINK, axe)
        .until_effect(axe, Ef::STATIC_LINK_DEBUFF);
    s.advance(1.s());
    s.hero(razor)
        .use_item(ItemId::REFRESHER_SHARD)
        .until_cast_within(1.s());
    assert_eq!(
        s.view(razor).ability_cooldown_remaining(Ab::STATIC_LINK),
        Duration::ZERO
    );
    s.measure(razor, |s| {
        s.hero(razor)
            .try_cast_on(Ab::STATIC_LINK, axe)
            .allow_rejected();
        s.advance(0.67.s());
    })
    .casts()
    .by_seat(razor)
    .ability(Ab::STATIC_LINK)
    .assert_none();
}

/// H3-035 (M1): `razor_eye_of_the_storm` has `SPELL_IMMUNITY_ENEMIES_YES` — armor drops on BKB enemy.
#[test]
fn razor_eye_of_the_storm_armor_reduction_pierces_debuff_immunity() {
    let (mut s, [razor, axe]) = solo_mid(
        2,
        [
            Seat::rad(HeroId::RAZOR).at(RIVER).level(18).max_abilities(),
            Seat::dire(HeroId::AXE)
                .at(RIVER + pt(200, 0))
                .level(18)
                .max_abilities()
                .item("item_black_king_bar"),
        ],
    );
    let armor0 = s.view(axe).armor;
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);
    s.hero(razor).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(2.s()); // 4 strikes at 0.5s interval while BKB stays active
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        armor0 - s.view(axe).armor,
        fx(4),
        "Eye of the Storm reduces armor during BKB"
    );
}
