//! Legacy non-VScript-replayable tests preserved intact for Centaur Warrunner.
//!
//! Only tests using non-oracle APIs belong here:
//! - Map tower (`s.tower(...)`) interactions (`retaliate_deals_half_its_damage_to_a_tower`)
//! - `Cheat::ResetHero` (`DemoOnlyCheat`) teardown & `centaur_stampede` global ally/courier check
//!   (headless `vscript_oracle` `CreateUnitByName` removes `PlayerResource` player heroes, so
//!   `centaur_stampede`'s global ally iteration applies to 0 units in headless VScript oracle;
//!   all Stampede trample/damage/slow/BKB/Gleipnir mechanics are verified live via `WORK_HORSE`).

use dotaoss_core::Damage;
use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, east};

use dotaoss_scenarios::helpers::{ab_dmg, pvs_pudge, wait_ab_hits};

#[test]
fn retaliate_deals_half_its_damage_to_a_tower() {
    let (mut s, [c, _]) = pvs_pudge(HeroId::CENTAUR, 2000, 20, &[(Ab::RETALIATE, 4)]);
    let tower = s.tower(c, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(c).at(east(tpos, -400)).hold();
    let m = s.checkpoint();
    let dealt = wait_ab_hits(&mut s, c, m, tower, Ab::RETALIATE, 3.5.s())[0];
    let full = 45 + s.view(c).attributes.strength.scale_pct(35).to_int();
    let exp = Damage::fixed(Fixed::from_ratio(full, 2))
        .mitigate(DamageKind::Physical, s.unit_view(tower).armor, 0)
        .ceil();
    assert_eq!(dealt, exp);
}

#[test]
fn centaur_stampede_global_ally_trample_courier_exclusion_and_reset_hero_cart() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(18)
            .learn(Ab::STAMPEDE, 3)
            .scepter()
            .held(),
        Seat::rad(HeroId::LION).east(100).held(),
        Seat::dire(HeroId::PUDGE).east(300).held(),
    ])
    .build();
    let courier = s.courier(c).unwrap();
    let m1 = s.checkpoint();
    s.hero(c).cast(Ab::STAMPEDE).until_cast();
    s.expect_effect(c, Ef::CENTAUR_STAMPEDE);
    s.expect_effect(ally, Ef::CENTAUR_STAMPEDE);
    assert!(
        !s.unit_view(courier).has_effect(Ef::CENTAUR_STAMPEDE)
            && s.view(c).move_speed == Fixed::from_int(550)
            && s.view(ally).move_speed == Fixed::from_int(550)
            && s.view(c).is_phased()
    );

    // Allied hero tramples enemy using Centaur's STR; second pass deals 0.
    s.hero(ally).move_to(arena_east(420));
    wait_ab_hits(&mut s, c, m1, foe, Ab::STAMPEDE, 2.s());
    s.expect_effect(foe, Ef::CENTAUR_STAMPEDE_SLOW);
    let m2 = s.checkpoint();
    s.hero(ally).move_to(ARENA_WEST);
    s.advance(1.s());
    assert_eq!(ab_dmg(&s, c, m2, foe, Ab::STAMPEDE), 0);

    // ResetHero clears active Work Horse cart cleanly.
    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, ally).until_cast();
    s.expect_effect(ally, Ef::CENTAUR_CART);
    s.hero(c).reset_hero();
    s.expect_no_effect(ally, Ef::CENTAUR_CART);
}
