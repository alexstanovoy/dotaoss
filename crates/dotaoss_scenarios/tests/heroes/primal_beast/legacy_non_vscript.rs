//! Primal Beast engine/wire checks outside the VScript oracle surface:
//! Scepter Uproar splinter projectile count (18), `ResetHero` Pulverize teardown,
//! exact `magic_resist_bp` on L10L Trample, and Ability Draft pool.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, arena_offset};

use dotaoss_scenarios::helpers::arena;

#[test]
fn primal_beast_scepter_uproar_projectiles_splinter_into_18() {
    let (mut s, [pb, sven]) = arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(6)
            .learn(Ab::UPROAR, 1)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(150),
    ]);
    s.hero(sven).root_self(10.s());
    let _ = s.hero(sven).attack(pb);
    s.wait_stacks(pb, Ef::UPROAR_STACKS, 1);
    s.hero(sven).stop().at(arena_offset(0, 2500));
    s.hero(pb).cast(Ab::UPROAR).until_cast();

    let seen_ids = RefCell::new(BTreeSet::new());
    let (max_pos_y, min_neg_y) = (Cell::new(0i32), Cell::new(0i32));
    s.wait_until(6.s(), "all 18 Scepter Uproar projectiles finish", |s| {
        let mut active = false;
        for p in &s.view_of(pb).projectiles {
            if p.inflictor == Some(Inflictor::Ability(Ab::UPROAR)) {
                active = true;
                seen_ids.borrow_mut().insert(p.id);
                let dy = (p.pos.y - ARENA_WEST.y).to_int();
                max_pos_y.set(max_pos_y.get().max(dy));
                min_neg_y.set(min_neg_y.get().min(dy));
            }
        }
        !active && seen_ids.borrow().len() >= 18
    });
    assert_eq!(seen_ids.borrow().len(), 18);
    assert!(max_pos_y.get() > 100 && min_neg_y.get() < -100);
}

#[test]
fn primal_beast_pulverize_reset_hero_trample_mr_bp_and_ad_pool() {
    let (mut s, [pb, foe]) = arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(18)
            .learn(Ab::TRAMPLE, 4)
            .learn(Ab::PULVERIZE, 3)
            .talent("special_bonus_unique_primal_beast_trample_magic_resist")
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ]);

    // L10L +25% MR during Trample combines multiplicatively with base MR.
    let mr0 = s.view(pb).magic_resist_bp();
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    assert_eq!(
        s.view(pb).magic_resist_bp(),
        10000 - (10000 - mr0) * 75 / 100
    );

    // ResetHero cleans up active Pulverize grab cleanly.
    s.hero(pb).cast_on(Ab::PULVERIZE, foe).until_cast();
    s.advance(400.ms());
    s.expect_effect(foe, Ef::PULVERIZE_TARGET);
    s.hero(pb).reset_hero();
    s.expect_no_effect(foe, Ef::PULVERIZE_TARGET);

    let pool = dotaoss_core::draftable_kit(HeroId::PRIMAL_BEAST).expect("pb ad pool");
    assert_eq!(pool.basics, [Ab::ONSLAUGHT, Ab::TRAMPLE, Ab::UPROAR]);
    assert_eq!(pool.ultimate, Ab::PULVERIZE);
}
