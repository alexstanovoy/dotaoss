//! Protocol-only causal E2E tests for Spectre (`npc_dota_hero_spectre`, Dota 7.42a).

use crate::common::*;
use bota_proto::{BarrierKind, Cheat, ModifierSpec, Order, RejectReason, RuneKind, Target};

fn me() -> Seat {
    Seat::rad(Hero::SPECTRE)
}

#[test]
fn spectre_spawn_stats_and_desolate_innate() {
    let (mut s, [hero, foe]) = arena_facing([me(), pudge_at(120).passive()]);

    let s1 = s.view(hero);
    assert_eq!(s1.attributes.strength, Fixed::from_int(22));
    assert_eq!(s1.attributes.agility, Fixed::from_int(29));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(16));
    assert_eq!(s1.move_speed, Fixed::from_int(295));

    let desolate = |s: &mut TestServer| {
        let dmg = s
            .hero(hero)
            .attack(foe)
            .until_hit_on(foe)
            .damaged(foe)
            .by(Ab::DESOLATE)
            .total();
        s.hero(hero).stop();
        dmg
    };

    // Isolated foe takes 25 Pure Desolate damage.
    assert_eq!(desolate(&mut s), 25);

    // L10L (+10 Desolate damage over L10 innate base).
    s.hero(hero).level(10);
    let l10_base = desolate(&mut s);
    s.hero(hero).talent(TalentSlot(0));
    assert_eq!(desolate(&mut s), l10_base + 10);

    // With an enemy ally nearby (within 400u), Desolate does not proc.
    let _foe_ally = s.spawn_created_hero(
        hero,
        Hero::SVEN,
        true,
        s.view(foe).pos + Vec2::from_ints(150, 0),
    );
    assert_eq!(desolate(&mut s), 0);
}

#[test]
fn spectral_dagger_path_haste_free_pathing_slow_and_bkb_ground_cast() {
    let (mut s, [hero, foe]) = duel(me().level(20).learn(Ab::SPECTRAL_DAGGER, 4), pudge_at(400));
    let (ms0, foe_ms0, hp0) = (
        s.view(hero).move_speed,
        s.view(foe).move_speed,
        s.view(foe).hp,
    );

    s.hero(hero)
        .cast_on(Ab::SPECTRAL_DAGGER, foe)
        .until_effect(foe, Ef::SPECTRAL_DAGGER_TRACK);
    assert!(s.view(foe).hp < hp0);
    s.expect_effect(hero, Ef::SPECTRAL_DAGGER_HASTE);
    s.expect_status(hero, Sf::PHASED);
    assert_eq!(s.view(hero).move_speed, ms0.mul_ratio(120, 100));
    assert_eq!(s.view(foe).move_speed, foe_ms0.mul_ratio(80, 100));

    // Ground-targeted dagger bypasses Linken's Sphere while Spectre has BKB.
    let (mut s2, [hero2, foe2]) = duel(
        me().level(7).learn(Ab::SPECTRAL_DAGGER, 4),
        pudge_at(900).item(Item::LINKENS_SPHERE),
    );
    s2.activate_bkb(hero2);
    let foe2_pos = s2.view(foe2).pos;
    s2.hero(hero2)
        .cast_on(Ab::SPECTRAL_DAGGER, foe2_pos)
        .until_effect(foe2, Ef::SPECTRAL_DAGGER_TRACK);
    s2.expect_effect(hero2, Ef::SPECTRAL_DAGGER_HASTE);
    assert_eq!(s2.view(foe2).item_cooldown(Item::LINKENS_SPHERE), secs(0.0));
}

#[test]
fn shadow_step_haunt_reality_swap_and_scepter_fear() {
    let (mut s, [hero, foe, second]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::SHADOW_STEP, 4), (Ab::HAUNT, 3)])
            .scepter(),
        pudge_at(800),
        sven_at(1600),
    ]);
    assert_eq!(s.view(hero).ability_level(Ab::REALITY), Some(1));

    // Shadow Step creates 1 illusion; Reality onto it swaps without applying Haunt Fear.
    s.hero(hero).cast_on(Ab::SHADOW_STEP, foe).until_cast();
    s.wait_until(secs(1.0), "Shadow Step illusion spawns", |s| {
        s.view(hero).allied_illusions_of(Hero::SPECTRE).count() == 1
    });
    let shadow_pos = s
        .view(hero)
        .allied_illusions_of(Hero::SPECTRE)
        .next()
        .unwrap()
        .pos;
    s.hero(hero).cast_on(Ab::REALITY, shadow_pos).until_cast();
    s.wait_until(secs(1.0), "Shadow Step illusion consumed", |s| {
        s.view(hero).allied_illusions_of(Hero::SPECTRE).count() == 0
    });
    s.expect_no_effect(foe, Ef::HAUNT_FEAR);

    // Haunt spawns 2 illusions; Scepter Reality fears ONLY the first Haunt swap.
    s.hero(hero)
        .refresh_hero(true, true)
        .cast(Ab::HAUNT)
        .until_cast();
    s.wait_until(secs(2.5), "Haunt spawns 2 illusions", |s| {
        s.view(hero).allied_illusions_of(Hero::SPECTRE).count() == 2
    });
    s.expect_no_effect(foe, Ef::HAUNT_FEAR);
    s.expect_no_effect(second, Ef::HAUNT_FEAR);

    let foe_pos = s.view(foe).pos;
    let near_foe_pos = s
        .view(hero)
        .allied_illusions_of(Hero::SPECTRE)
        .min_by_key(|u| u.pos.distance_squared(foe_pos))
        .unwrap()
        .pos;
    s.hero(hero)
        .cast_on(Ab::REALITY, near_foe_pos)
        .until_effect(foe, Ef::HAUNT_FEAR);
    s.expect_no_effect(second, Ef::HAUNT_FEAR);

    // Second Reality during same Haunt does NOT trigger a second Scepter Fear.
    s.wait_ready(hero, Ab::REALITY);
    let other_pos = s
        .view(hero)
        .allied_illusions_of(Hero::SPECTRE)
        .next()
        .map(|u| u.pos);
    if let Some(other_pos) = other_pos {
        s.hero(hero).cast_on(Ab::REALITY, other_pos).until_cast();
        s.advance(ms(250));
        s.expect_no_effect(second, Ef::HAUNT_FEAR);
    }
}

#[test]
fn dispersion_pre_mitigation_reduction_aoe_reflection_shard_and_no_bounce() {
    let (mut s, [hero, foe]) = duel(
        me().level(25).learn(Ab::DISPERSION, 4),
        dire(Hero::SPECTRE, 300).level(25).learn(Ab::DISPERSION, 4),
    );

    let hit = |s: &mut TestServer, dmg: u16| {
        let log = s.measure(hero, |s| {
            s.hero(foe).damage_on(hero, dmg, Dk::Pure);
        });
        (log.damaged(hero).total(), log.damaged(foe).total())
    };

    // 500 Pure -> L4 Dispersion (18%): 410 taken, 90 reflected (no infinite bounce).
    assert_eq!(hit(&mut s, 500), (410, 90));

    // Aghanim's Shard active boosts Dispersion +50% (18% -> 27%): 365 taken, 135 reflected.
    s.hero(hero)
        .shard()
        .cast(Ab::DISPERSION)
        .until_effect(hero, Ef::DISPERSION_BOOST);
    assert_eq!(hit(&mut s, 500), (365, 135));

    // Break disables Dispersion completely.
    s.break_passives(hero, secs(5.0));
    assert_eq!(hit(&mut s, 200), (200, 0));
}

#[test]
fn spectre_linked_sub_ability_and_reset_teardown() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(12).skills(&[
            (Ab::SPECTRAL_DAGGER, 4),
            (Ab::SHADOW_STEP, 4),
            (Ab::HAUNT, 1),
        ]),
        pudge_at(400),
    ]);
    assert_eq!(s.view(hero).ability(Ab::REALITY).learnable, Some(false));

    s.hero(hero)
        .cast_on(Ab::SPECTRAL_DAGGER, foe)
        .until_cast()
        .cast(Ab::HAUNT)
        .until_cast();
    s.wait_until(secs(2.0), "Haunt illusion spawns", |s| {
        s.view(hero).allied_illusions_of(Hero::SPECTRE).count() >= 1
    });

    s.hero(hero).reset_hero();
    assert_eq!(s.view(hero).allied_illusions_of(Hero::SPECTRE).count(), 0);
}

#[test]
fn haunt_orders_are_scripted_and_fog_uses_illusion_sight() {
    let (mut s, [hero, foe]) =
        TestServer::arena([me().level(18).learn(Ab::HAUNT, 3), pudge_at(3000)])
            .with_fog()
            .facing_each_other()
            .build();
    // 600u north of foe: outside Haunt illusion's 400u sight radius and outside all Radiant sight.
    let distant_pos = s.view(foe).pos + Vec2::from_ints(0, 600);
    s.hero(foe).cheat(Cheat::CreateCreeps {
        enemy: false,
        at: distant_pos,
    });
    assert!(s.view_of(foe).units().any(|u| {
        u.team == Team::Dire
            && u.pos.within(distant_pos, Fixed::from_int(400))
            && u.kind == UnitKind::CreepMelee
    }));
    assert!(!s.can_see(hero, foe));
    assert!(
        s.view_of(hero)
            .units()
            .all(|u| u.kind != UnitKind::CreepMelee)
    );

    s.hero(hero).cast(Ab::HAUNT).until_cast();
    s.wait_until(secs(2.5), "Haunt illusion reveals foe", |s| {
        s.can_see(hero, foe)
    });
    assert!(
        s.view_of(hero)
            .units()
            .all(|u| u.kind != UnitKind::CreepMelee),
        "distant creeps 600u away stay hidden outside Haunt illusion's 400u vision"
    );

    // Haunt illusion cannot be manually commanded.
    let ill_id = s
        .view(hero)
        .allied_illusions_of(Hero::SPECTRE)
        .next()
        .unwrap()
        .id;
    let ill = s.unit_handle(hero, ill_id);
    s.unit(ill)
        .try_order(Order::Move {
            target: Target::None,
        })
        .expect_rejected(RejectReason::NotYourUnit);
    assert!(
        !s.can_see(foe, hero),
        "Dire still cannot see real Spectre in fog"
    );
}

#[test]
fn illusion_damage_talent_changes_existing_manta_illusions() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(25)
            .items(["item_manta", "item_butterfly", "item_skadi"]),
        pudge_at(150).items(["item_heart", "item_heart"]),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .passive()
    .build();

    let ill = s.spawn_manta_illusions(hero)[0];
    let hit5 = |s: &mut TestServer| -> i32 {
        (0..5)
            .map(|_| {
                let dmg = s
                    .unit(ill)
                    .attack(foe)
                    .until_hit_on(foe)
                    .damaged(foe)
                    .kind(Dk::Physical)
                    .amounts()[0];
                s.unit(ill).stop();
                dmg
            })
            .sum()
    };
    let dmg_before = hit5(&mut s);

    s.hero(hero).talent(TalentSlot(7));
    s.advance(ms(50));
    let dmg_after = hit5(&mut s);
    assert!(
        dmg_after > dmg_before,
        "L25R immediately amplifies existing Manta illusions ({dmg_before} -> {dmg_after})"
    );
}

#[test]
fn dispersion_splits_amplified_damage_before_a_barrier() {
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::DISPERSION, 4),
        dire(Hero::BANE, 300).level(7).learn(Ab::BRAIN_SAP, 4),
    );

    s.grant_rune(hero, RuneKind::Shield);
    let barrier_before = s.view(hero).barrier_of_kind(BarrierKind::All);
    assert!(barrier_before > 0);

    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            pure_damage: 14_000,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    // L4 Brain Sap = 300 Pure * 1.4 = 420 Pure -> 18% Dispersion reflects ~76 Pure.
    let reflected = s
        .measure(hero, |s| {
            s.hero(foe).cast_on(Ab::BRAIN_SAP, hero).until_cast();
        })
        .damaged(foe)
        .by(Ab::DISPERSION)
        .total();
    assert!(
        (74..=77).contains(&reflected),
        "reflected {reflected} (expected ~76)"
    );
    assert!(s.view(hero).barrier_of_kind(BarrierKind::All) < barrier_before);
}

#[test]
fn reality_with_shard_leaves_no_spectral_dagger_trail() {
    let (mut s, [hero, foe]) = duel(
        me().level(18)
            .skills(&[
                (Ab::SPECTRAL_DAGGER, 4),
                (Ab::SHADOW_STEP, 4),
                (Ab::DISPERSION, 4),
                (Ab::HAUNT, 3),
            ])
            .shard(),
        pudge_at(450),
    );

    s.hero(hero).cast_on(Ab::SHADOW_STEP, foe).until_cast();
    s.wait_until(secs(1.0), "Shadow Step illusion spawns", |s| {
        s.view(hero).allied_illusions_of(Hero::SPECTRE).count() == 1
    });
    let ill_pos = s
        .view(hero)
        .allied_illusions_of(Hero::SPECTRE)
        .next()
        .unwrap()
        .pos;
    s.hero(hero).cast_on(Ab::REALITY, ill_pos).until_cast();
    s.wait_until(secs(1.0), "Reality completes", |s| {
        s.view(hero).allied_illusions_of(Hero::SPECTRE).count() == 0
    });
    s.expect_no_effect(foe, Ef::SPECTRAL_DAGGER_TRACK);
}

#[test]
fn dispersion_is_disabled_by_viper_strike_break() {
    let (mut s, [hero, foe, viper]) = arena_passive([
        me().level(7).learn(Ab::DISPERSION, 4),
        pudge_at(300),
        Seat::dire(Hero::VIPER)
            .offset(0, 300)
            .level(6)
            .learn(Ab::VIPER_STRIKE, 1),
    ]);

    s.hero(viper)
        .cast_on(Ab::VIPER_STRIKE, hero)
        .until_effect(hero, Ef::VIPER_STRIKE_SLOW);
    s.expect_status(hero, Sf::BROKEN);
    let dmg = s
        .measure(hero, |s| {
            s.hero(foe).damage_on(hero, 200, Dk::Pure);
        })
        .damaged(hero)
        .kind(Dk::Pure)
        .total();
    assert_eq!(dmg, 200);
}

#[test]
fn spectral_dagger_unit_impact_consumes_linkens_without_lotus_reflection() {
    for (unit_target, linkens, lotus) in [
        (true, true, false),
        (true, false, true),
        (true, true, true),
        (false, true, true),
    ] {
        let foe_seat = if linkens {
            pudge_at(600).item(Item::LINKENS_SPHERE)
        } else {
            pudge_at(600)
        };
        let (mut s, [hero, foe]) = duel(me().level(7).learn(Ab::SPECTRAL_DAGGER, 4), foe_seat);

        let mark = s.checkpoint();
        if unit_target {
            s.hero(hero).cast_on(Ab::SPECTRAL_DAGGER, foe).until_cast();
        } else {
            let pos = s.view(foe).pos;
            s.hero(hero).cast_on(Ab::SPECTRAL_DAGGER, pos).until_cast();
        }
        // Linken's triggers on impact, not on cast.
        if linkens {
            assert_eq!(s.view(foe).item_cooldown(Item::LINKENS_SPHERE), secs(0.0));
        }
        if lotus {
            s.activate_lotus(foe);
        }
        s.wait_until(secs(2.0), "Spectral Dagger resolves", |s| {
            s.view(foe).has_effect(Ef::SPECTRAL_DAGGER_TRACK)
                || s.view(foe).item_cooldown(Item::LINKENS_SPHERE) > secs(0.0)
        });

        let blocked = unit_target && linkens;
        if linkens {
            assert_eq!(
                s.view(foe).item_cooldown(Item::LINKENS_SPHERE) > secs(0.0),
                blocked
            );
        }
        assert_eq!(s.view(foe).has_effect(Ef::SPECTRAL_DAGGER_TRACK), !blocked);
        assert_eq!(
            s.events_for(hero)
                .since(mark)
                .damaged(foe)
                .by(Ab::SPECTRAL_DAGGER)
                .count(),
            usize::from(!blocked)
        );
        // Even with Lotus active, Spectral Dagger does NOT reflect onto Spectre.
        s.expect_no_effect(hero, Ef::SPECTRAL_DAGGER_TRACK);
    }
}

#[test]
fn spectre_spectral_dagger_path_benefits_spectre_illusions() {
    let (mut s, [spec, _axe]) = arena_of([
        me().learn(Ab::SPECTRAL_DAGGER, 4).item(Item::MANTA),
        axe_at(1000),
    ]);
    let ill = s.spawn_manta_illusions(spec)[0];
    let (ill_pos, ms0) = (s.unit_view(ill).pos, s.unit_view(ill).move_speed);
    s.hero(spec)
        .cast_on(Ab::SPECTRAL_DAGGER, ill_pos)
        .until_effect(ill, Ef::SPECTRAL_DAGGER_HASTE);
    assert!(s.unit_view(ill).move_speed > ms0);
}

#[test]
fn spectre_reality_has_invulnerable_travel_time() {
    let (mut s, [spec, axe]) = arena_of([me().level(6).learn(Ab::SHADOW_STEP, 1), axe_at(600)]);
    let far = arena_east(600);
    s.hero(spec).cast_on(Ab::SHADOW_STEP, axe).until_cast();
    s.wait_until(secs(1.0), "Shadow Step illusion spawns", |s| {
        !s.illusions_of(spec).is_empty()
    });
    s.hero(spec).cast_on(Ab::REALITY, far);
    s.wait_status(spec, Sf::INVULNERABLE);
    assert!(dist_units(s.view(spec).pos, far) > 200);
    s.wait_status_end(spec, Sf::INVULNERABLE);
    assert!(dist_units(s.view(spec).pos, far) <= 200);
}
