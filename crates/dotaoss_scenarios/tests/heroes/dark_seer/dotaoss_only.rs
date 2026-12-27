//! What a client is told of Dark Seer beside live Dota 7.42a (build 7029).
//!
//! `.view()` exposes ability bar visibility and told cast reach, which `observe()` cannot read.
//! Every expected value below was read directly from a dedicated build 7029 server via
//! `GetAbilityByIndex`, `IsHidden`, and `GetEffectiveCastRange`.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Live build 7029: without Aghanim's Scepter, `dark_seer_normal_punch` is hidden on the ability
/// bar (`IsHidden() == true`); equipping Scepter reveals it (`IsHidden() == false`).
#[test]
fn normal_punch_is_hidden_on_the_ability_bar_until_scepter() {
    let (mut s, [ds, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).level(18),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    // Control: Vacuum is visible on the ability bar before Scepter.
    assert!(s.view(ds).abilities.iter().any(|a| a.id == Ab::VACUUM));
    assert!(
        !s.view(ds)
            .abilities
            .iter()
            .any(|a| a.id == Ab::NORMAL_PUNCH),
        "live 7029 hides dark_seer_normal_punch before Scepter (not on visible ability bar)"
    );

    s.hero(ds).scepter();
    s.advance(100.ms());
    assert!(
        s.view(ds)
            .abilities
            .iter()
            .any(|a| a.id == Ab::NORMAL_PUNCH)
    );
}

/// Live build 7029: `dark_seer_vacuum` reports `GetEffectiveCastRange` of 450 / 500 / 550 / 600
/// across ranks 1..4, and 800 at rank 4 with Aether Lens (+200).
#[test]
#[ignore = "pv3 RED: Vacuum told cast range stays at rank-1 bare 450 instead of scaling with rank and Aether Lens (live Dota 7029 R4 bare: 600, with Aether Lens: 800; dotaoss: 450)"]
fn vacuum_told_reach_scales_with_rank_and_aether_lens() {
    let (mut s, [ds, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).level(7).learn(Ab::VACUUM, 1),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    // Control: rank 1 bare reach is 450 in both engines.
    assert_eq!(s.view(ds).ability(Ab::VACUUM).range(), Some(450));

    s.hero(ds).learn(Ab::VACUUM, 3);
    s.advance(100.ms());
    assert_eq!(s.view(ds).ability(Ab::VACUUM).range(), Some(600));

    s.hero(ds).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(ds).ability(Ab::VACUUM).range(), Some(800));
}

/// Live build 7029: Aether Lens (+200 cast range) increases told `GetEffectiveCastRange` on
/// Ion Shell (800 -> 1000), Surge (600 -> 800), and Wall of Replica (1000 -> 1200).
#[test]
#[ignore = "pv3 RED: Ion Shell, Surge, and Wall of Replica told cast ranges ignore Aether Lens +200 (live Dota 7029 Ion Shell: 1000; dotaoss: 800)"]
fn ion_shell_surge_and_wall_told_reach_include_aether_lens() {
    let (mut s, [ds, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).level(18).skills(&[
            (Ab::ION_SHELL, 4),
            (Ab::SURGE, 4),
            (Ab::WALL_OF_REPLICA, 3),
        ]),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    // Control: bare cast ranges match live 7029 before Aether Lens.
    assert_eq!(s.view(ds).ability(Ab::ION_SHELL).range(), Some(800));
    assert_eq!(s.view(ds).ability(Ab::SURGE).range(), Some(600));
    assert_eq!(s.view(ds).ability(Ab::WALL_OF_REPLICA).range(), Some(1000));

    s.hero(ds).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(ds).ability(Ab::ION_SHELL).range(), Some(1000));
    assert_eq!(s.view(ds).ability(Ab::SURGE).range(), Some(800));
    assert_eq!(s.view(ds).ability(Ab::WALL_OF_REPLICA).range(), Some(1200));
}
