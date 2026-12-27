//! What the client is told about Eldwurm's Edda after consumption beside live Dota 7.42a
//! (`build 7029`).

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn told(s: &TestServer, seat: SeatHandle) -> Vec<&'static str> {
    s.view(seat)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .collect()
}

#[test]
#[ignore = "pv3 RED: consuming Eldwurm's Edda lays invented key modifier_winter_wyvern_eldwurms_edda instead of Dota's modifier_item_eldwurms_edda"]
fn eldwurms_edda_goes_by_the_name_of_dota() {
    // Live Dota 7029 (`libserver.so`: `CDOTA_Modifier_EldwurmsEdda`): consuming Eldwurm's Edda
    // lays `modifier_item_eldwurms_edda`, not the invented `modifier_winter_wyvern_eldwurms_edda`.
    let (mut s, [ww, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN)
            .level(7)
            .learn(Ab::ARCTIC_BURN, 4),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    s.set_game_time(600);
    s.hero(ww).consume_edda(Ab::ARCTIC_BURN);
    s.advance(100.ms());
    // Control: Arctic Burn was raised to rank 5.
    assert_eq!(s.view(ww).ability_level(Ab::ARCTIC_BURN), Some(5));
    assert_eq!(told(&s, ww), ["modifier_item_eldwurms_edda"]);
}
