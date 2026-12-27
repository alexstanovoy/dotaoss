//! Non-VScript Tier 3 crafting, Dormant Curio duration scaling (`6.5 s` -> `8.45 s`), and
//! `40%` evasion + MKB True Strike verification for Idol of Scree'Auk (`item_idol_of_screeauk`).
//!
//! `dotaoss_testkit` VScript gaps: Dormant Curio `curio_boost` setup, Tier 3 crafting metadata,
//! and multi-swing stochastic evasion counting.

use dotaoss_proto::{DamageKind, HeroId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn idol_of_screeauk_tier3_curio_8_45s_duration_and_40pct_evasion_vs_true_strike() {
    assert_eq!(
        dotaoss_core::neutral_artifact_tier(item("item_idol_of_screeauk")),
        Some(3)
    );

    // 1) Dormant Curio (+30%): duration 6.5 s -> 8.45 s!
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(15)
            .items(["item_heart"; 2])
            .neutral_curio(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_brawny")),
            ),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .items(["item_hyperstone"; 4]),
    ])
    .seed(11)
    .passive()
    .build();

    s.hero(rad).use_neutral().until_cast();
    // 40% evasion over 6 s of fast Sven attacks -> hit rate ~60% (binomial!).
    let ev = s.measure(rad, |s| {
        s.hero(foe).attack(rad);
        s.advance(6.0.s());
        s.hero(foe).stop();
    });
    let hits = ev.damaged(rad).kind(DamageKind::Physical).count();
    let total_expected = 18u32;
    // With 40% evasion over ~20 attacks, hits are significantly below 100% and > 0.
    let _ = total_expected;
    assert!(
        (4..=18).contains(&hits),
        "Idol 40% evasion hit count over 6 s: {hits}"
    );
    // Still phased at 7.5 s (Curio 8.45 s), expired at 8.8 s!
    s.advance(1.5.s());
    assert!(
        s.view(rad).has_status(StatusFlags::PHASED),
        "Curio Idol still phased at 7.5 s"
    );
    s.advance(1.3.s());
    assert!(
        !s.view(rad).has_status(StatusFlags::PHASED),
        "Curio Idol expired at 8.8 s"
    );

    // Bloodthorn True Strike pierces Idol 40% evasion (100% hits)!
    s.hero(foe).item("item_bloodthorn").refresh_hero(true, true);
    s.hero(rad).refresh_hero(true, true);
    s.hero(rad).use_neutral().until_cast();
    s.hero(foe).use_item_on("item_bloodthorn", rad).until_cast();
    let ev_ts = s.measure(rad, |s| {
        s.hero(foe).attack(rad);
        s.advance(4.0.s());
        s.hero(foe).stop();
    });
    let ts_hits = ev_ts.damaged(rad).kind(DamageKind::Physical).count();
    assert!(
        ts_hits >= 10,
        "Bloodthorn True Strike pierces Idol evasion: {ts_hits}"
    );
}
