//! Razor (`npc_dota_hero_razor`) Dota 7.42 behavioral E2E tests.

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, Inflictor, StatusFlags, Team,
    UnitKind, Vec2,
};
use bota_testkit::{ScenarioBuilder, SeatSpec, ms, secs};

const HOME: Vec2 = Vec2::from_ints(8000, 5200);

#[test]
fn razor_base_stats_innate_unstable_current_break_and_generic_talents() {
    let (mut s, [razor, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RAZOR).at(HOME),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(1200, 0)),
        ])
        .build();
    // Base 280 MS * (1 + 1% at L1) = 282.8.
    assert_eq!(s.view(razor).move_speed, Fixed::from_ratio(280 * 101, 100));

    // Level 20: +20% MS from Unstable Current -> 280 * 1.20 = 336.
    s.hero(razor)
        .level(20)
        .learn(Ab::PLASMA_FIELD, 4)
        .learn(Ab::STATIC_LINK, 4)
        .learn(Ab::STORM_SURGE, 4)
        .learn(Ab::EYE_OF_THE_STORM, 3);
    s.advance(ms(50));
    assert_eq!(s.view(razor).move_speed, Fixed::from_int(336));

    // Break suspends Unstable Current -> back to 280 MS, then restores.
    let _ = foe;
    s.apply_pure_break(razor);
    assert_eq!(s.view(razor).move_speed, Fixed::from_int(280));
    s.wait_for_status_end(razor, StatusFlags::BROKEN, secs(5.0));
    assert_eq!(s.view(razor).move_speed, Fixed::from_int(336));

    // Generic stat talents: L10 +4 Armor and L15 +12 Strength.
    let armor0 = s.view(razor).armor;
    let str0 = s.view(razor).attributes.strength;
    s.hero(razor)
        .talent("special_bonus_armor_4")
        .talent("special_bonus_strength_12");
    s.advance(ms(50));
    assert_eq!(s.view(razor).armor, armor0 + Fixed::from_int(4));
    assert_eq!(
        s.view(razor).attributes.strength,
        str0 + Fixed::from_int(12)
    );
}

#[test]
fn razor_plasma_field_double_hit_distance_scaling_dispel_immunity_and_talents() {
    let (mut s, [razor, far, near, ally_dispeller]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(HOME)
                .level(12)
                .learn(Ab::PLASMA_FIELD, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(650, 0))
                .level(15)
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(120, 0))
                .level(15),
            SeatSpec::dire(HeroId::ABADDON)
                .at(HOME + Vec2::from_ints(750, 0))
                .level(3)
                .learn(Ab::APHOTIC_SHIELD, 1),
        ])
        .build();
    for seat in [razor, far, near, ally_dispeller] {
        s.hero(seat)
            .control(seat, ControlKind::Disarm, secs(15.0))
            .control(seat, ControlKind::Root, secs(15.0));
    }
    let near_hp0 = s.view(near).hp;
    let far_hp0 = s.view(far).hp;

    // Outward pass (~1.27s): far takes more damage than near; slow is basic dispellable.
    s.hero(razor).cast(Ab::PLASMA_FIELD);
    s.wait_until(secs(1.6), "far hit on outward pass", |s| {
        s.view(far).hp < far_hp0 && s.view(far).has_effect(Ef::PLASMA_FIELD_SLOW)
    });
    let near_mid = s.view(near).hp;
    let far_mid = s.view(far).hp;
    let near_dmg1 = near_hp0 - near_mid;
    let far_dmg1 = far_hp0 - far_mid;
    assert!(near_dmg1 > 0, "near enemy hit on outward pass");
    assert!(
        far_dmg1 > near_dmg1,
        "far enemy ({far_dmg1}) takes more damage than near ({near_dmg1})"
    );
    s.hero(ally_dispeller)
        .cast_on(Ab::APHOTIC_SHIELD, far)
        .until_cast();
    s.advance(ms(50));
    assert!(
        !s.view(far).has_effect(Ef::PLASMA_FIELD_SLOW),
        "Plasma Field slow is dispellable"
    );

    // Inward pass hits both enemies a second time.
    let m_inward = s.checkpoint();
    s.advance(secs(1.6));
    assert!(s.view(near).hp < near_mid, "near enemy hit on inward pass");
    assert!(
        s.events_for(far)
            .since(m_inward)
            .damaged(far)
            .by(Inflictor::Ability(Ab::PLASMA_FIELD))
            .any(),
        "far enemy re-struck on inward pass"
    );

    // Under 7.42 Debuff Immunity (BKB): magical damage reduced (+60% MR), slow suppressed.
    s.hero(razor).refresh_hero(true, true);
    s.hero(far).use_item("item_black_king_bar").until_cast();
    s.advance(ms(50));
    let immune_hp = s.view(far).hp;
    let immune_ms = s.view(far).move_speed;
    let m_bkb = s.checkpoint();
    s.hero(razor).cast(Ab::PLASMA_FIELD);
    s.advance(secs(2.8));
    let bkb_hits = s
        .events_for(far)
        .since(m_bkb)
        .damaged(far)
        .by(Inflictor::Ability(Ab::PLASMA_FIELD))
        .total();
    assert!(bkb_hits > 0 && s.view(far).hp < immune_hp);
    assert!(
        bkb_hits < far_dmg1 * 2,
        "BKB +60% MR mitigates Plasma Field damage (bkb_2pass={bkb_hits}, normal_1pass={far_dmg1})"
    );
    assert_eq!(
        s.view(far).move_speed,
        immune_ms,
        "Plasma Field slow suppressed while Debuff Immune"
    );

    // L10 slow duration (+0.75s -> 2.25s) + L25 second ring after 0.8s (-30% dmg).
    let (mut s2, [r2, f2]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(HOME)
                .level(25)
                .learn(Ab::PLASMA_FIELD, 4)
                .talent("special_bonus_unique_razor_4")
                .talent("special_bonus_unique_razor_plasmafield_second_ring"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(650, 0))
                .level(25),
        ])
        .build();
    s2.hero(r2)
        .control(r2, ControlKind::Disarm, secs(10.0))
        .control(r2, ControlKind::Root, secs(10.0));
    s2.hero(f2)
        .control(f2, ControlKind::Disarm, secs(10.0))
        .control(f2, ControlKind::Root, secs(10.0));
    let m_two = s2.checkpoint();
    s2.hero(r2).cast(Ab::PLASMA_FIELD);
    s2.advance(secs(3.5));
    let total_two_rings = s2
        .events_for(f2)
        .since(m_two)
        .damaged(f2)
        .by(Inflictor::Ability(Ab::PLASMA_FIELD))
        .total();
    assert!(
        total_two_rings > far_dmg1 * 3,
        "L25 2nd ring deals additional 70% damage (got {total_two_rings} vs 1-pass {far_dmg1})"
    );
    assert!(
        s2.view(f2).has_effect(Ef::PLASMA_FIELD_SLOW),
        "L10 +0.75s slow talent keeps slow active past base duration"
    );
}

#[test]
fn razor_plasma_field_ring_width_round_trip_and_storm_hull_reach() {
    // Plasma Field reaches 700 + 200 ring width + 24 hero hull = 924u over ~1.27s out + ~1.27s back.
    let (mut s, [razor, edge, close, oor]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(HOME)
                .level(12)
                .learn(Ab::PLASMA_FIELD, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(910, 0))
                .level(15),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(0, 60))
                .level(15),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(960, 0))
                .level(15),
        ])
        .build();
    for seat in [razor, edge, close, oor] {
        s.hero(seat)
            .control(seat, ControlKind::Disarm, secs(10.0))
            .control(seat, ControlKind::Root, secs(10.0));
    }
    let edge_hp0 = s.view(edge).hp;
    let oor_hp0 = s.view(oor).hp;
    let m0 = s.checkpoint();
    s.hero(razor).cast(Ab::PLASMA_FIELD);

    // Before outward peak (~1.15s), 910u hero not yet hit.
    s.advance(secs(1.15));
    assert!(
        s.view(edge).hp >= edge_hp0,
        "hero at 910u not hit before outward peak"
    );

    // By ~1.45s, 910u hero hit on outward + inward peak while 960u (beyond 924u) untouched.
    s.advance(ms(300));
    let edge_hits = s
        .events_for(edge)
        .since(m0)
        .damaged(edge)
        .by(Inflictor::Ability(Ab::PLASMA_FIELD))
        .count();
    assert_eq!(
        edge_hits, 2,
        "hero at 910u struck on outward and inward peak"
    );
    assert!(
        s.view(oor).hp >= oor_hp0,
        "hero at 960u (beyond 924u) untouched"
    );

    // Close hero at 60u is struck on inward return near end of ~2.53s round trip.
    s.advance(ms(700)); // ~2.15s: still returning
    let close_mid = s.view(close).hp;
    s.advance(ms(600)); // ~2.75s: round trip finished
    assert!(
        s.view(close).hp < close_mid,
        "close hero at 60u struck on late inward return"
    );

    // Eye of the Storm includes victim hull radius (500 + 24 = 524u).
    let (mut s2, [r2, edge2, far2]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(HOME)
                .level(18)
                .learn(Ab::EYE_OF_THE_STORM, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(515, 0))
                .level(15),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(535, 0))
                .level(15),
        ])
        .build();
    s2.hero(r2).control(r2, ControlKind::Disarm, secs(5.0));
    let hp_edge = s2.view(edge2).hp;
    let hp_far = s2.view(far2).hp;
    s2.hero(r2).cast(Ab::EYE_OF_THE_STORM);
    s2.advance(ms(600));
    assert!(
        s2.view(edge2).hp < hp_edge,
        "Eye of the Storm hits hero at 515u (within 500 + 24 hull)"
    );
    assert!(
        s2.view(far2).hp >= hp_far,
        "Eye of the Storm skips hero at 535u (beyond 500 + 24 hull)"
    );
}

#[test]
fn razor_static_link_drain_linger_break_immunity_talents_and_move_attack() {
    let (mut s, [razor, foe, abaddon]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(HOME)
                .level(25)
                .learn(Ab::STATIC_LINK, 4)
                .talent("special_bonus_unique_razor")
                .talent("special_bonus_unique_razor_static_link_aspd"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(20)
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::ABADDON)
                .at(HOME + Vec2::from_ints(450, 0))
                .level(3)
                .learn(Ab::APHOTIC_SHIELD, 1),
        ])
        .build();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(25.0))
        .control(foe, ControlKind::Root, secs(25.0));
    s.hero(abaddon)
        .control(abaddon, ControlKind::Disarm, secs(25.0));

    let razor_dmg0 = s.view(razor).attack_damage;
    let razor_as0 = s.view(razor).attack_speed;
    let foe_dmg0 = s.view(foe).attack_damage;

    s.hero(razor).cast_on(Ab::STATIC_LINK, foe).until_cast();
    s.advance(secs(2.2));
    assert!(s.view(razor).has_effect(Ef::STATIC_LINK_BUFF));
    assert!(s.view(foe).has_effect(Ef::STATIC_LINK_DEBUFF));
    assert_eq!(s.view(razor).attack_damage, razor_dmg0 + 60);
    assert_eq!(s.view(razor).attack_speed, razor_as0 + 60);
    assert_eq!(s.view(foe).attack_damage, foe_dmg0 - 60);

    // Undispellable by Strong Dispel (Aphotic Shield).
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(ms(50));
    assert!(
        s.view(foe).has_effect(Ef::STATIC_LINK_DEBUFF),
        "Static Link is undispellable"
    );

    // Static Link also pierces Debuff Immunity (BKB).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(ms(50));
    assert!(
        s.view(foe).has_effect(Ef::STATIC_LINK_DEBUFF),
        "Static Link persists through BKB"
    );

    // Move while attacking linked target.
    let start_pos = s.view(razor).pos;
    let m_atk = s.checkpoint();
    s.hero(razor).move_to(HOME + Vec2::from_ints(0, 400));
    s.advance(secs(1.0));
    assert!(
        s.view(razor).pos.y > start_pos.y + Fixed::from_int(150),
        "Razor moves while linked"
    );
    assert!(
        s.events_for(foe).since(m_atk).damaged(foe).count() >= 1,
        "Razor attacks linked enemy while moving"
    );

    // Break link by exceeding 800 break range -> buff lingers for 18s.
    let stolen = s.view(razor).attack_damage - razor_dmg0;
    assert!(stolen >= 60);
    s.hero(foe).at(HOME + Vec2::from_ints(1600, 0));
    s.advance(ms(100));
    assert_eq!(
        s.view(razor).attack_damage,
        razor_dmg0 + stolen,
        "stolen damage lingers after link breaks"
    );
    s.advance(secs(16.5));
    assert!(
        s.view(razor).has_effect(Ef::STATIC_LINK_BUFF),
        "Static Link buff still lingering before 18s"
    );
    s.advance(secs(2.0));
    assert!(
        !s.view(razor).has_effect(Ef::STATIC_LINK_BUFF),
        "Static Link buff expires after 18s"
    );
    assert_eq!(s.view(razor).attack_damage, razor_dmg0);
}

#[test]
fn razor_storm_surge_spell_target_attack_proc_break_l20_and_shard_in_storm() {
    let (mut s, [razor, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(HOME)
                .level(20)
                .learn(Ab::STORM_SURGE, 4)
                .learn(Ab::EYE_OF_THE_STORM, 3),
            SeatSpec::dire(HeroId::SVEN)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(10)
                .learn(Ab::STORM_BOLT, 1),
        ])
        .build();
    s.hero(razor)
        .control(razor, ControlKind::Disarm, secs(30.0));
    s.hero(sven).control(sven, ControlKind::Disarm, secs(3.0));
    let mut creeps = Vec::new();
    for i in 0..4 {
        let c = s.spawn_demo_neutral_at(
            razor,
            NeutralKind::Kobold,
            HOME + Vec2::from_ints(200 + i * 40, 80),
        );
        s.hero(razor).stun(c, secs(30.0));
        creeps.push(c);
    }

    // Enemy Sven casts unit-targeted Storm Bolt on Razor -> 100% Storm Surge proc hitting at most 3 targets (Sven + 2 closest creeps).
    let sven_hp0 = s.view(sven).hp;
    s.hero(sven).cast_on(Ab::STORM_BOLT, razor).until_cast();
    s.wait_until(secs(1.0), "Storm Surge strikes Sven", |s| {
        s.view(sven).has_effect(Ef::STORM_SURGE_SLOW)
    });
    assert!(
        s.view(sven).hp < sven_hp0,
        "Storm Surge damaged spell caster"
    );
    let slowed_creeps = creeps
        .iter()
        .filter(|&&c| s.unit_view(c).has_effect(Ef::STORM_SURGE_SLOW))
        .count();
    assert_eq!(
        slowed_creeps, 2,
        "base Storm Surge hits at most 3 targets total (Sven + 2 creeps)"
    );

    // Break disables Storm Surge on enemy attacks.
    s.advance(secs(3.2));
    s.hero(sven).at(HOME + Vec2::from_ints(120, 0));
    s.apply_pure_break(razor);
    let m_brk = s.checkpoint();
    s.hero(sven).attack(razor);
    s.advance(secs(2.0));
    assert_eq!(
        s.events_for(sven)
            .since(m_brk)
            .damaged(sven)
            .by(Inflictor::Ability(Ab::STORM_SURGE))
            .count(),
        0,
        "Break disables Storm Surge"
    );

    // L20 talent + Shard while Eye of the Storm is active hits ALL enemies inside storm radius!
    s.wait_for_status_end(razor, StatusFlags::BROKEN, secs(3.0));
    s.hero(razor)
        .talent("special_bonus_unique_razor_storm_surge_damage_and_slow")
        .shard()
        .cast(Ab::EYE_OF_THE_STORM);
    s.hero(sven).attack(razor);
    s.wait_until(
        secs(10.0),
        "Shard Storm Surge during Eye of the Storm strikes all enemies in storm radius",
        |s| {
            creeps.iter().all(|&c| {
                s.view_of(razor).unit(c.id()).is_none()
                    || s.unit_view(c).has_effect(Ef::STORM_SURGE_SLOW)
            })
        },
    );
}

#[test]
fn razor_eye_of_the_storm_priority_armor_l20_scepter_buildings_and_stacking() {
    let (mut s, [razor, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(HOME)
                .level(20)
                .learn(Ab::STATIC_LINK, 4)
                .learn(Ab::EYE_OF_THE_STORM, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(300, 0))
                .level(15),
        ])
        .build();
    s.hero(razor)
        .control(razor, ControlKind::Disarm, secs(10.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    let low_creep =
        s.spawn_demo_neutral_at(razor, NeutralKind::Kobold, HOME + Vec2::from_ints(200, 0));
    s.hero(razor).stun(low_creep, secs(10.0));
    let armor0 = s.unit_view(low_creep).armor;
    let creep_hp0 = s.unit_view(low_creep).hp;

    // Without Static Link: 0 damage immediately, first strike at 0.5s reduces armor by 1 on lowest-HP unit.
    s.hero(razor).cast(Ab::EYE_OF_THE_STORM);
    assert_eq!(s.unit_view(low_creep).armor, armor0, "no strike at t=0");
    assert_eq!(s.unit_view(low_creep).hp, creep_hp0, "0 damage at t=0");
    s.advance(ms(400));
    assert_eq!(
        s.unit_view(low_creep).armor,
        armor0,
        "still no strike before 0.5s interval"
    );
    s.advance(ms(160));
    assert_eq!(
        s.unit_view(low_creep).armor,
        armor0 - Fixed::from_int(1),
        "first strike at 0.5s reduces armor by 1"
    );
    assert!(s.unit_view(low_creep).hp < creep_hp0);

    // Cast Static Link on enemy hero -> Eye of the Storm prioritizes linked hero over lower-HP creep.
    let hero_armor0 = s.view(foe).armor;
    s.hero(razor).cast_on(Ab::STATIC_LINK, foe).until_cast();
    s.advance(ms(600));
    assert!(
        s.view(foe).armor < hero_armor0,
        "Eye of the Storm prioritizes Static Linked hero"
    );

    // L20 talent (-0.1s -> 0.4s interval) + Scepter (2 targets per interval + strikes buildings) + stacking 2 storms.
    let (mut s2, [r2, f2]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(HOME)
                .level(20)
                .learn(Ab::EYE_OF_THE_STORM, 3)
                .talent("special_bonus_unique_razor_2")
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(HOME).level(20),
        ])
        .build();
    let (tower_id, tower_pos) = s2
        .view_of(r2)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| u.pos.distance_squared(HOME))
        .map(|u| (u.id, u.pos))
        .expect("Dire tower");
    s2.hero(r2)
        .at(tower_pos + Vec2::from_ints(-250, 0))
        .control(r2, ControlKind::Disarm, secs(10.0))
        .invulnerable(true);
    s2.hero(f2)
        .at(tower_pos + Vec2::from_ints(-250, 200))
        .control(f2, ControlKind::Disarm, secs(10.0));
    s2.advance(ms(100));
    let tower_hp0 = s2.view_of(r2).unit(tower_id).expect("tower").hp;
    let hero_hp0 = s2.view(f2).hp;
    s2.hero(r2).cast(Ab::EYE_OF_THE_STORM);
    assert_eq!(
        s2.view_of(r2).unit(tower_id).expect("tower").hp,
        tower_hp0,
        "0 tower damage at t=0"
    );
    s2.advance(ms(450));
    assert!(
        s2.view_of(r2).unit(tower_id).expect("tower").hp < tower_hp0,
        "Scepter Eye of the Storm damages buildings"
    );
    assert!(
        s2.view(f2).hp < hero_hp0,
        "Scepter strikes 2 distinct targets per interval"
    );

    // Stacking a second Eye of the Storm doubles strike rate on hero + tower.
    s2.hero(r2)
        .refresh_hero(true, true)
        .cast(Ab::EYE_OF_THE_STORM);
    let m_stack = s2.checkpoint();
    s2.advance(ms(500));
    let storm_hits = s2
        .events_for(f2)
        .since(m_stack)
        .damaged(f2)
        .by(Inflictor::Ability(Ab::EYE_OF_THE_STORM))
        .count();
    assert!(
        storm_hits >= 2,
        "two stacked Eye of the Storm casts strike independently (hits={storm_hits})"
    );
}

#[test]
fn razor_storm_surge_prioritizes_a_second_hero_over_nearer_creeps() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [razor, lion, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::RAZOR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(arena_east(1200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(1400)),
        ])
        .build();
    s.hero(razor).skills(&[(AbilityId::STORM_SURGE, 1)]);
    s.hero(lion).skills(&[(AbilityId::HEX, 1)]);
    let (_tad_h, camp_pos) = s.spawn_camp_neutral(razor, NeutralKind::Tadpole);
    // Razor 290u west of Tadpole camp; Lion 525u away; Sven 500u away (farther than Tadpoles).
    let razor_pos = camp_pos + Vec2::from_ints(-290, 0);
    s.hero(razor)
        .at(razor_pos)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(lion)
        .at(razor_pos + Vec2::from_ints(-525, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(sven)
        .at(razor_pos + Vec2::from_ints(-435, -250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let mark = s.checkpoint();
    s.hero(lion).cast_on(AbilityId::HEX, razor).until_cast();
    s.advance(secs(1.0));
    assert!(s.ability_damage_since(lion, mark, AbilityId::STORM_SURGE, lion) > 0);
    assert!(s.ability_damage_since(sven, mark, AbilityId::STORM_SURGE, sven) > 0);
}

#[test]
fn refresher_shard_cannot_let_razor_relink_a_hero_he_is_still_draining() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    use std::time::Duration;

    let (mut s, [razor, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(ARENA_WEST)
                .learn(AbilityId::STATIC_LINK, 1)
                .item("item_refresher_shard"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(275, 0)),
        ])
        .build();
    s.hero(razor)
        .cast_on(AbilityId::STATIC_LINK, axe)
        .until_effect(axe, EffectId::STATIC_LINK_DEBUFF);
    s.advance(secs(1.0));
    s.hero(razor)
        .use_item("item_refresher_shard")
        .until_cast_within(secs(1.0));
    assert_eq!(
        s.view(razor)
            .ability_cooldown_remaining(AbilityId::STATIC_LINK),
        Duration::ZERO
    );
    let mark = s.checkpoint();
    let _ = s.hero(razor).try_cast_on(AbilityId::STATIC_LINK, axe);
    s.advance(secs(0.67));
    s.events_for(razor)
        .since(mark)
        .casts()
        .by_seat(razor)
        .ability(AbilityId::STATIC_LINK)
        .assert_none();
}

/// H3-035 (M1): `razor_eye_of_the_storm` has `SPELL_IMMUNITY_ENEMIES_YES`.
/// Live Dota 7.42a Run 1: armor dropped `3 -> 0` on BKB enemy while Eye of the Storm struck.
#[test]
fn razor_eye_of_the_storm_armor_reduction_pierces_debuff_immunity() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::assert_fixed_near;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [razor, axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR).at(RIVER).level(18).max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(200, 0))
            .level(18)
            .max_abilities()
            .item("item_black_king_bar"),
    ])
    .preset(RulePreset::SoloMid)
    .seed(2)
    .build();

    let armor_before = s.view(axe).armor;
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);

    s.hero(razor).cast(AbilityId::EYE_OF_THE_STORM).until_cast();
    s.advance(secs(2.0)); // 4 strikes at 0.5s interval while BKB stays active
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);
    assert_fixed_near(
        armor_before - s.view(axe).armor,
        Fixed::from_int(4),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Eye of the Storm armor reduction must actively reduce armor during BKB",
    );
}
