//! Genuinely non-VScript-replayable legacy scenarios for Outworld Destroyer
//! (`spawn_created_hero`/`remove_hero`, `reset_hero`, projectile timing, and RNG-loop Essence Flux).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags as Sf};
use dotaoss_testkit::{DurationExt, Seat, arena_east};

use dotaoss_scenarios::helpers::{arena_facing, arena_passive, passive_vs_pudge, rad, wait_ab_hit};

#[test]
fn astral_exit_clears_an_obstacle_even_if_the_caster_despawned() {
    let (mut s, [helper, foe]) =
        arena_passive([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::PUDGE).east(500)]);

    let od = s.spawn_created_hero(helper, HeroId::OBSIDIAN_DESTROYER, false, arena_east(150));
    s.unit(od)
        .level(7)
        .learn(Ab::ASTRAL_IMPRISONMENT, 1)
        .disarm_self(10.s());
    let blocked = s.view(foe).pos;
    s.unit(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.expect_status(foe, Sf::OUT_OF_GAME);

    s.plant_tree(helper, blocked);
    s.unit(od).remove_hero();

    s.wait_effect_end(foe, Ef::ASTRAL_IMPRISONMENT_PRISON);
    assert_ne!(s.view(foe).pos, blocked);
    s.expect_no_status(foe, Sf::OUT_OF_GAME);
    s.expect_no_status(foe, Sf::INVULNERABLE);
}

#[test]
fn arcane_orb_casts_256_ticks_apart_roll_essence_flux_independently() {
    let (mut s, [od, foe]) = arena_facing([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER).learn(Ab::ARCANE_ORB, 1),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .items([ItemId::HEART, ItemId::HEART]),
    ]);
    s.hero(foe).disarm_self(180.s());

    let (mut procs, casts) = (0u32, 16u32);
    for _ in 0..casts {
        if s.view(od).mana > s.view(od).max_mana / 2 + 30 {
            s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_cast();
            s.hero(od).refresh_hero(true, false);
        }
        let mp_before = s.view(od).mana;
        s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_cast();
        if s.view(od).mana > mp_before {
            procs += 1;
        }
        s.hero(od).refresh_hero(true, false);
        s.advance(8533.ms());
    }
    assert!(procs > 0 && procs < casts);
}

#[test]
fn manual_arcane_orb_rolls_essence_flux_once_and_does_not_charge_stick() {
    let (mut s, [od, foe]) = arena_facing([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER).learn(Ab::ARCANE_ORB, 1),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .items([ItemId::MAGIC_STICK, ItemId::HEART]),
    ]);
    s.hero(foe).disarm_self(40.s());

    let max_mana = s.view(od).max_mana;
    let mut saw_proc = false;
    for _ in 0..24 {
        s.hero(od).refresh_hero(true, false);
        let mp0 = s.view(od).mana;
        let start = s.game_time();
        s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_cast();
        let mp1 = s.view(od).mana;
        if mp1 > mp0 {
            let regen = s
                .view(od)
                .mana_regen
                .mul_ratio(dotaoss_scenarios::frames(s.game_time() - start), 30);
            let restored = Fixed::from_ratio(max_mana, 4);
            let lo = (Fixed::from_int(mp0) + regen).scale_pct(80) + restored;
            let hi = Fixed::from_int(mp0 + 1).scale_pct(80) + restored + regen;
            assert!(
                (lo.to_int()..=hi.to_int()).contains(&mp1),
                "{mp1} vs {lo:?}..{hi:?}"
            );
            saw_proc = true;
            break;
        }
        s.advance(2.s());
    }
    assert!(saw_proc && s.view(foe).item_charges(ItemId::MAGIC_STICK) == 0);
}

#[test]
fn manual_arcane_orb_order_waits_for_attack_cooldown_before_winding_up() {
    let (mut s, [od, foe]) = arena_facing([
        rad(HeroId::OBSIDIAN_DESTROYER, 7, &[(Ab::ARCANE_ORB, 4)]),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::HEART),
    ]);
    s.hero(foe).disarm_self(15.s());

    let m0 = s.checkpoint();
    s.hero(od).attack(foe);
    s.wait_until(1.s(), "first normal attack launches", |s| {
        !s.view_of(od).projectiles.is_empty()
    });
    s.hero(od).hold();
    s.wait_until(1.s(), "first normal attack lands", |s| {
        s.events_for(od).since(m0).damaged(foe).by_attack().any()
    });

    let (t_order, m1) = (s.game_time(), s.checkpoint());
    s.hero(od).cast_on(Ab::ARCANE_ORB, foe);
    s.advance(0.5.s());
    assert!(s.view_of(od).projectiles.is_empty());
    wait_ab_hit(&mut s, od, m1, foe, Ab::ARCANE_ORB, 2.5.s());
    assert!(s.game_time() - t_order >= 900.ms());
}

#[test]
fn od_reset_hero_clears_astral_mana_steal() {
    let (mut s, [od, foe]) = passive_vs_pudge(
        HeroId::OBSIDIAN_DESTROYER,
        25,
        &[(Ab::ASTRAL_IMPRISONMENT, 4)],
        450,
    );
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.expect_effect(od, Ef::ASTRAL_MANA_STEAL_BUFF);
    s.hero(od).reset_hero();
    s.expect_no_effect(od, Ef::ASTRAL_MANA_STEAL_BUFF);
}
