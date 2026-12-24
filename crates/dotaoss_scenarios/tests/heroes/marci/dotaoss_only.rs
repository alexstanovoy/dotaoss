//! What Marci's client is told, read off live Dota 7.42a (build 7029) with `GetStackCount`.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Live's `modifier_marci_unleash_flurry` counts the blows left of the five.
#[test]
#[ignore = "pv3 RED: Unleash's fury tells no count of the blows left: live reads 5 as it starts, dotaoss none"]
fn unleash_fury_counts_the_blows_left() {
    let (mut s, [marci, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(18)
            .learn(Ab::MARCI_UNLEASH, 3),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    s.advance(400.ms());
    // Control: the fury itself is on her.
    assert!(s.view(marci).has_effect(Ef::MARCI_UNLEASH_FLURRY));
    assert_eq!(
        s.view(marci).effect_stacks(Ef::MARCI_UNLEASH_FLURRY),
        Some(5)
    );
}
