//! Puck engine/wire checks outside the VScript oracle surface:
//! tower attack disjoint (no Puckish heal), curved vector orb & alt-cast straight,
//! Scepter Dream Coil projectile spawn origin, Refresher double coil stack count,
//! `ResetHero` cleanup, and Ability Draft pool.

use std::cell::Cell;

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, Inflictor, StatusFlags, TalentSlot, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, arena_east};

use dotaoss_scenarios::helpers::{
    RIVER, arena, dmg_amounts_by, passive_arena, pt, solo_mid_passive,
};

#[test]
fn puck_tower_disjoint_no_puckish_and_ad_pool() {
    let (mut s, [puck, _foe]) = arena([
        Seat::rad(HeroId::PUCK).level(15).learn(Ab::PHASE_SHIFT, 4),
        Seat::dire(HeroId::PUDGE).east(2000),
    ]);
    let tower = s.tower(puck, Team::Dire, 1, 1);
    let t_pos = s.unit_view(tower).pos;
    s.hero(puck)
        .at(t_pos + pt(-450, 0))
        .refresh()
        .set_pools(40, 100);
    s.wait_until(2.s(), "Dire tower launches projectile at Puck", |s| {
        s.view_of(puck)
            .projectiles
            .iter()
            .any(|p| p.source == Some(tower.id()))
    });
    let tow_healed = s
        .measure(puck, |s| {
            s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
            s.advance(150.ms());
        })
        .heals()
        .on(puck)
        .by(Ab::PUCKISH)
        .total();
    assert_eq!(tow_healed, 0);

    let pool = dotaoss_core::draftable_kit(HeroId::PUCK).expect("puck ad pool");
    assert_eq!(
        pool.basics,
        [Ab::ILLUSORY_ORB, Ab::WANING_RIFT, Ab::PHASE_SHIFT]
    );
    assert_eq!(pool.ultimate, Ab::DREAM_COIL);
}

#[test]
fn puck_curved_vector_orb_persistence_alt_cast_straight_and_pulse_positions() {
    let (mut s, [puck, _]) = passive_arena([
        Seat::rad(HeroId::PUCK).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(2000),
    ]);
    let start = arena_east(900);
    s.hero(puck)
        .cast_vector(Ab::ILLUSORY_ORB, start, start + pt(0, 400))
        .until_launched();
    let launch_time = s.game_time();
    let max_dy = Cell::new(0i32);
    s.wait_until(6.s(), "curved Illusory Orb expires", |s| {
        match s
            .view_of(puck)
            .projectiles
            .iter()
            .find(|p| p.inflictor == Some(Inflictor::Ability(Ab::ILLUSORY_ORB)))
        {
            Some(orb) => {
                max_dy.set(max_dy.get().max((orb.pos.y - ARENA_WEST.y).to_int()));
                false
            }
            None => true,
        }
    });
    let flight = s.game_time() - launch_time;
    assert!(flight >= 3.s() && flight <= 5.6.s() && max_dy.get() > 50);

    // Alt-cast (toggle_auto) flies straight (y unchanged on Jaunt).
    s.hero(puck)
        .at(ARENA_WEST)
        .refresh()
        .toggle_auto(Ab::ILLUSORY_ORB)
        .cast_vector(Ab::ILLUSORY_ORB, start, start + pt(0, 400))
        .until_cast();
    s.advance(0.6.s());
    s.hero(puck).cast(Ab::ETHEREAL_JAUNT).until_cast();
    assert_eq!(s.view(puck).pos.y, ARENA_WEST.y);

    // Illusory Orb pulses immediately on cast and every 0.5s around its current position
    // (115u hits impact + cast-tick pulse [230, 7]; 350u hits impact + 0.5s pulse [230, 7]).
    let damage_at = |distance: i32| {
        let (mut sp, [pk, sven]) = arena([
            Seat::rad(HeroId::PUCK)
                .level(10)
                .learn(Ab::ILLUSORY_ORB, 4)
                .talent(TalentSlot::of::<1>()),
            Seat::dire(HeroId::SVEN).east(distance),
        ]);
        dmg_amounts_by(&mut sp, pk, sven, Ab::ILLUSORY_ORB, |s| {
            s.hero(pk)
                .cast_on(Ab::ILLUSORY_ORB, arena_east(700))
                .until_cast();
            s.advance(2.2.s());
        })
    };
    assert_eq!(damage_at(115), vec![230, 7]);
    assert_eq!(damage_at(350), vec![230, 7]);
}

#[test]
fn puck_scepter_coil_origin_refresher_double_coil_and_reset_hero() {
    let (mut s, [puck, axe]) = passive_arena([
        Seat::rad(HeroId::PUCK).level(18).max_abilities().scepter(),
        Seat::dire(HeroId::AXE).east(350),
    ]);
    let coil_center = arena_east(50);
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, coil_center)
        .until_effect(axe, Ef::DREAM_COIL);
    s.hero(puck).at(arena_east(-2000)).hold();
    s.advance(100.ms());
    let hp0 = s.view(axe).hp;
    let is_coil_atk = |p: &dotaoss_proto::ProjectileView| {
        p.team == Team::Radiant && p.inflictor.is_none() && p.homing
    };
    s.wait_until(3.s(), "Scepter Dream Coil launches projectile", |s| {
        let has_proj = s.view_of(puck).projectiles.iter().any(is_coil_atk);
        assert!(s.view(axe).hp >= hp0 || has_proj);
        has_proj
    });
    let origin = s
        .view_of(puck)
        .projectiles
        .iter()
        .find(|p| is_coil_atk(p))
        .unwrap()
        .pos;
    assert!(origin.within(coil_center, super::fx(100)));

    // Two Refresher Dream Coils attach 2 independent modifiers; ResetHero clears them.
    let (mut s2, [puck2, axe2]) = solo_mid_passive(
        9,
        [
            Seat::rad(HeroId::PUCK)
                .at(RIVER)
                .level(19)
                .max_abilities()
                .item("item_refresher"),
            Seat::dire(HeroId::AXE).at(RIVER + pt(250, 0)).level(19),
        ],
    );
    let axe_pos = s2.view(axe2).pos;
    s2.hero(puck2)
        .cast_on(Ab::DREAM_COIL, axe_pos)
        .until_effect(axe2, Ef::DREAM_COIL);
    s2.hero(puck2).use_item("item_refresher").until_cast();
    s2.hero(puck2).cast_on(Ab::DREAM_COIL, axe_pos).until_cast();
    s2.wait_status_end(axe2, StatusFlags::STUNNED);
    assert_eq!(s2.view(axe2).effect_count(Ef::DREAM_COIL), 2);
    s2.hero(puck2).reset_hero();
    s2.expect_no_status(axe2, StatusFlags::LEASHED);
}
