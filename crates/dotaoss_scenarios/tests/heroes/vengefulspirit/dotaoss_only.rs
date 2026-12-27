//! What Vengeful Spirit's client is told, read off live Dota 7.42a (build 7029) with
//! `GetStackCount`.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// What is left of a barrier is told by `barriers`; Dota's icon has no number.
#[test]
#[ignore = "pv3 RED: Nether Swap's icon is told what is left of its barrier as a count of stacks: live reads 0, dotaoss 450"]
fn nether_swap_barrier_is_not_told_as_stacked() {
    let (mut s, [venge, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(18)
            .learn(Ab::NETHER_SWAP, 3),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(venge).cast_on(Ab::NETHER_SWAP, foe).until_cast();
    s.advance(300.ms());
    // Control: the barrier is told where it belongs.
    assert!(s.view(venge).barrier_remaining(Ef::NETHER_SWAP_SHIELD) > 0);
    let told = s.view(venge).effect_stacks(Ef::NETHER_SWAP_SHIELD);
    assert_eq!(told.unwrap_or(0), 0);
}
