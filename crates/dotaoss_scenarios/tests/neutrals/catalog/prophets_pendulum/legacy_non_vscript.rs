//! Non-VScript Tier 3 crafting, Dormant Curio delay scaling (`30%` -> `39%`), Manta illusion
//! exclusion, and artifact-replacement debt cancellation tests for Prophet's Pendulum
//! (`item_prophets_pendulum`).
//!
//! `dotaoss_testkit` VScript gaps: Dormant Curio `curio_boost` setup, `Order::CraftNeutral`,
//! and unit-targeted damage on `bind_illusion`.

use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn prophets_pendulum_tier3_curio_39pct_manta_illusion_no_delay_and_replace_stops_debt() {
    assert_eq!(
        dotaoss_core::neutral_artifact_tier(item("item_prophets_pendulum")),
        Some(3)
    );

    // 1) Dormant Curio (+30%): delay_pct scales 30% -> 39% (1000 Pure -> 610 immediate + 390 debt)!
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .items(["item_vitality_booster", "item_manta"])
            .neutral_curio(
                3,
                "item_prophets_pendulum",
                Some(item("item_enhancement_alert")),
            ),
        Seat::dire(HeroId::LINA).east(1400),
    ])
    .seed(1)
    .all_vision(true)
    .passive()
    .build();

    let ev_curio = s.measure(rad, |s| {
        s.hero(foe).damage_on(rad, 1000, DamageKind::Pure);
        s.advance(8.5.s());
    });
    let delayed = ev_curio
        .damaged(rad)
        .by_item("item_prophets_pendulum")
        .total();
    assert!(
        (385..=395).contains(&delayed),
        "Curio Pendulum delays 39% of 1000 = 390 (got {delayed})"
    );

    // 2) Manta illusion does NOT delay damage via Prophet's Pendulum.
    s.hero(rad).use_item("item_manta").until_cast();
    s.advance(250.ms());
    let illu = s.illusions_of(rad)[0];
    s.unit(illu).stop();
    let ev_illu = s.measure(rad, |s| {
        s.hero(foe).damage_on(illu, 100, DamageKind::Pure);
        s.advance(2.5.s());
    });
    ev_illu
        .damaged(illu)
        .by_item("item_prophets_pendulum")
        .assert_none();

    // Wait out Manta illusions (20 s) so seat 1 sees real hero unambiguous of disguise.
    s.advance(21.s());
    // 3) Replacing Pendulum at Tier 4 stops remaining delayed repayment ticks.
    s.hero(rad).refresh_hero(true, true);
    s.hero(foe).damage_on(rad, 500, DamageKind::Pure);
    s.set_game_time(3000);
    s.hero(rad).madstone(14);
    let (_, arts, _) = s.session(rad).my_neutral_offer().expect("T4 offer");
    let pend_id = item("item_prophets_pendulum");
    let pick = arts.iter().position(|&id| id != pend_id).unwrap();
    s.hero(rad).craft_neutral(pick as u8, 0);
    let ev_after = s.measure(rad, |s| s.advance(4.5.s()));
    ev_after
        .damaged(rad)
        .by_item("item_prophets_pendulum")
        .assert_none();
}
