//! What the client is told about Tiny: his ability bar visibility/order and Toss reach.
//! Read through `.view()`, matching live Dota 7.42a (`build 7029`: `GetAbilityByIndex`,
//! `IsHidden`, `GetEffectiveCastRange`).

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn tiny_insurmountable_is_hidden_from_the_bar() {
    // Live Dota 7029 (`GetAbilityByIndex` + `IsHidden`):
    // 0: tiny_avalanche (visible), 1: tiny_toss (visible), 2: tiny_tree_grab (visible),
    // 3: tiny_tree_channel (hidden), 4: tiny_insurmountable (hidden, FORCE_NO_INNATE_UI),
    // 5: tiny_grow (visible), 6: tiny_toss_tree (hidden).
    let (s, [tiny, _]) =
        TestServer::arena([Seat::rad(HeroId::TINY), Seat::dire(HeroId::AXE).east(600)])
            .passive()
            .build();
    let shown: Vec<&'static str> = s
        .view(tiny)
        .as_view()
        .abilities
        .iter()
        .filter(|b| b.visible())
        .filter_map(|b| b.id.key())
        .collect();
    // Control: Tiny's three basic abilities stand first.
    assert_eq!(
        &shown[..3],
        ["tiny_avalanche", "tiny_toss", "tiny_tree_grab"]
    );
    assert_eq!(
        shown,
        ["tiny_avalanche", "tiny_toss", "tiny_tree_grab", "tiny_grow"]
    );
}

#[test]
#[ignore = "pv3 RED: Toss ability view reports rank-1 cast range across all ranks: live 800/900/1000/1100, dotaoss 800/800/800/800"]
fn tiny_toss_told_reach_grows_with_its_rank() {
    // Live Dota 7029 (`tiny_toss`): `AbilityCastRange = 800 900 1000 1100`.
    let (mut s, [tiny, _]) = TestServer::arena([
        Seat::rad(HeroId::TINY).level(7),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let told = [(); 4].map(|()| {
        s.hero(tiny).learn(Ab::TINY_TOSS, 1);
        s.advance(100.ms());
        s.view(tiny).ability(Ab::TINY_TOSS).range()
    });
    // Control: rank 1 tells 800 in both engines.
    assert_eq!(told[0], Some(800));
    assert_eq!(told, [800, 900, 1000, 1100].map(Some));
}
