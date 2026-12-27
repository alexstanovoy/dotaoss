//! Spectre engine/wire/fog/illusion checks outside the VScript oracle surface:
//! Haunt 400u fog vision & scripted orders, Reality invuln travel & Shard no-dagger,
//! Manta illusion L25R talent & Spectral Dagger path haste, Dispersion barrier order,
//! Dispersion no-bounce, ResetHero teardown, and Ability Draft pool.

use dotaoss_proto::{BarrierKind, Cheat, ModifierSpec, Order, RejectReason, RuneKind};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::SPECTRE)
}

#[test]
fn spectre_haunt_fog_400u_vision_scripted_orders_reality_travel_and_reset_teardown() {
    // Fog + 400u Haunt illusion sight + uncommandable scripted Haunt illusion.
    let (mut s, [hero, foe]) =
        TestServer::arena([me().level(18).learn(Ab::HAUNT, 3), pudge_at(3000)])
            .with_fog()
            .facing_each_other()
            .build();
    let distant_pos = s.view(foe).pos + Vec2::from_ints(0, 600);
    s.hero(foe).cheat(Cheat::CreateCreeps {
        enemy: false,
        at: distant_pos,
    });
    assert!(!s.can_see(hero, foe));
    s.hero(hero).cast(Ab::HAUNT).until_cast();
    s.wait_until(2.5.s(), "Haunt illusion reveals foe", |s| {
        s.can_see(hero, foe)
    });
    assert!(
        s.view_of(hero)
            .units()
            .all(|u| u.kind != UnitKind::CreepMelee),
        "distant creeps 600u away stay hidden outside Haunt illusion's 400u vision"
    );
    let ill_id = s
        .view(hero)
        .allied_illusions_of(Hero::SPECTRE)
        .next()
        .unwrap()
        .id;
    let ill = s.unit_handle(hero, ill_id);
    s.unit(ill)
        .try_order(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        })
        .expect_rejected(RejectReason::NotYourUnit);
    assert!(!s.can_see(foe, hero));

    // Reality invulnerable travel time, Shard leaves no Spectral Dagger trail, ResetHero clears illusions.
    let (mut s2, [spec, axe]) = arena_of([
        me().level(18)
            .skills(&[
                (Ab::SPECTRAL_DAGGER, 4),
                (Ab::SHADOW_STEP, 4),
                (Ab::DISPERSION, 4),
                (Ab::HAUNT, 3),
            ])
            .shard(),
        axe_at(600),
    ]);
    assert_eq!(s2.view(spec).ability(Ab::REALITY).learnable(), Some(false));
    let far = arena_east(600);
    s2.hero(spec).cast_on(Ab::SHADOW_STEP, axe).until_cast();
    s2.wait_until(1.s(), "Shadow Step illusion spawns", |s| {
        !s.illusions_of(spec).is_empty()
    });
    // It starts beside Spectre and runs to Axe (measured on build 7029).
    s2.advance(600.ms());
    s2.hero(spec).cast_on(Ab::REALITY, far);
    s2.wait_status(spec, Sf::INVULNERABLE);
    assert!(dist_units(s2.view(spec).pos, far) > 200);
    s2.wait_status_end(spec, Sf::INVULNERABLE);
    assert!(dist_units(s2.view(spec).pos, far) <= 200);
    s2.expect_no_effect(axe, Ef::SPECTRAL_DAGGER_TRACK);

    s2.hero(spec).cast(Ab::HAUNT).until_cast();
    s2.wait_until(2.s(), "Haunt illusion spawns", |s| {
        s.view(spec).allied_illusions_of(Hero::SPECTRE).count() >= 1
    });
    s2.hero(spec).reset_hero();
    assert_eq!(s2.view(spec).allied_illusions_of(Hero::SPECTRE).count(), 0);
}

#[test]
fn spectre_manta_l25r_dagger_haste_dispersion_barrier_no_bounce_and_ad_pool() {
    // L25R immediately amplifies existing Manta illusions + Spectral Dagger path benefits illusions.
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(25).learn(Ab::SPECTRAL_DAGGER, 4).items([
            "item_manta",
            "item_butterfly",
            "item_skadi",
        ]),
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
    s.hero(hero).talent(TalentSlot::of::<7>());
    s.advance(50.ms());
    let dmg_after = hit5(&mut s);
    assert!(dmg_after > dmg_before);

    let (ill_pos, ms0) = (s.unit_view(ill).pos, s.unit_view(ill).move_speed);
    s.hero(hero)
        .cast_on(Ab::SPECTRAL_DAGGER, ill_pos)
        .until_effect(ill, Ef::SPECTRAL_DAGGER_HASTE);
    assert!(s.unit_view(ill).move_speed > ms0);

    // Dispersion splits amplified damage before barrier and does not bounce infinitely vs Dispersion.
    let (mut s2, [hero2, bane]) = duel(
        me().level(7).learn(Ab::DISPERSION, 4),
        dire(Hero::BANE, 300).level(7).learn(Ab::BRAIN_SAP, 4),
    );
    s2.grant_rune(hero2, RuneKind::Shield);
    let barrier_before = s2.view(hero2).barrier_of_kind(BarrierKind::All);
    assert!(barrier_before > 0);
    s2.hero(bane).apply_modifier(
        bane,
        ModifierSpec {
            pure_damage: 14_000,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    let reflected = s2
        .measure(hero2, |s| {
            s.hero(bane).cast_on(Ab::BRAIN_SAP, hero2).until_cast();
        })
        .damaged(bane)
        .by(Ab::DISPERSION)
        .total();
    assert_eq!(reflected, (420 * 18 + 99) / 100);
    assert!(s2.view(hero2).barrier_of_kind(BarrierKind::All) < barrier_before);

    let (mut s3, [sp_a, sp_b]) = arena_facing([
        me().level(25).learn(Ab::DISPERSION, 4),
        dire(Hero::SPECTRE, 300).level(25).learn(Ab::DISPERSION, 4),
    ]);
    let log = s3.measure(sp_a, |s| {
        s.hero(sp_b).damage_on(sp_a, 500, Dk::Pure);
    });
    assert_eq!(
        (log.damaged(sp_a).total(), log.damaged(sp_b).total()),
        (410, 90)
    );

    let pool = dotaoss_core::draftable_kit(Hero::SPECTRE).expect("spectre ad pool");
    assert_eq!(
        pool.basics,
        [Ab::SPECTRAL_DAGGER, Ab::SHADOW_STEP, Ab::DISPERSION]
    );
    assert_eq!(pool.ultimate, Ab::HAUNT);
}
