//! Dormant Curio +30% potency crafting & `neutral_curio` amplification tests
//! (kept in `legacy_non_vscript.rs` because `vscript::recorder` does not yet serialize
//! `curio_boost` or `Order::CraftNeutral` / mid-timeline `EquipNeutral`).

use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn dormant_curio_boosts_next_neutral_artifact_potency_by_30_percent_and_not_when_skipped() {
    // 1. Safety Bubble (base 125 shield) with Dormant Curio (+30% -> 162.5 shield):
    //    - Without Curio: 160 Pure breaks 125 shield -> leaks 35 HP!
    //    - With Curio: 160 Pure is 100% absorbed (0 HP lost!), leaving 2.5 barrier;
    //      next 20 Pure leaks 18 (or 17)!
    let (mut s_plain, [rad_p, dire_p]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral(
            2,
            "item_safety_bubble",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();
    let hp_p0 = s_plain.view(rad_p).hp;
    s_plain.hero(dire_p).damage_on(rad_p, 160, DamageKind::Pure);
    assert_eq!(hp_p0 - s_plain.view(rad_p).hp, 35);

    let (mut s_curio, [rad_c, dire_c]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral_curio(
            2,
            "item_safety_bubble",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();
    let hp_c0 = s_curio.view(rad_c).hp;
    s_curio.hero(dire_c).damage_on(rad_c, 160, DamageKind::Pure);
    assert_eq!(s_curio.view(rad_c).hp, hp_c0);
    s_curio.hero(dire_c).damage_on(rad_c, 20, DamageKind::Pure);
    assert!((17..=18).contains(&(hp_c0 - s_curio.view(rad_c).hp)));

    // 2. Equipping Dormant Curio then crafting/upgrading to T2 Safety Bubble arms curio_boost = true,
    //    whereas equipping non-Curio T1 (Chipped Vest) then upgrading to T2 leaves curio_boost = false!
    let (mut sc, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();
    sc.hero(hero).equip_neutral(
        1,
        "item_dormant_curio",
        Some(item("item_enhancement_mystical")),
        false,
    );
    sc.hero(hero).equip_neutral(
        2,
        "item_safety_bubble",
        Some(item("item_enhancement_mystical")),
        true,
    );
    let hp0 = sc.view(hero).hp;
    sc.hero(foe).damage_on(hero, 160, DamageKind::Pure);
    assert_eq!(sc.view(hero).hp, hp0);

    // 3. Heavy Blade (T4, base 4% max mana magical damage) boosted +30% -> 5.2% max mana!
    let (mut sh, [rad_h, dire_h]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral_curio(
            4,
            "item_heavy_blade",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .items(["item_soul_booster"; 2]), // 303 + 850 = 1153 max mana -> 5.2% = 59.96 -> * 0.72625 = 43.54!
    ])
    .passive()
    .build();
    let m = sh.checkpoint();
    sh.hero(rad_h).attack(dire_h).until_hit().hold();
    let proc_dmg = sh
        .events_for(rad_h)
        .since(m)
        .damaged(dire_h)
        .by_item("item_heavy_blade")
        .total();
    // Base 4% would be 46.12 * 0.72625 = 33..34; +30% Curio (5.2%) = 59.96 * 0.72625 = 43..=45!
    assert!((43..=45).contains(&proc_dmg), "got {proc_dmg}");
}
