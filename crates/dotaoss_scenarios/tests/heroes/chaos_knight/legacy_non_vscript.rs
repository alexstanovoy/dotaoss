//! Chaos Knight tests the live oracle cannot replay: they count illusions brought along by chance,
//! which each engine draws from its own random stream.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn phantasm_scepter_adds_no_illusion_while_chaos_knight_is_broken() {
    // Live Dota 7029: with Aghanim's Scepter an illusion of Chaos Knight's not from Phantasm brings
    // another along half the time (4 of 14 Mantas); while he is broken none does (0 of 14).
    const MANTA_IMAGES: usize = 2;
    let (mut s, [ck, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(18)
            .learn(Ab::PHANTASM, 3)
            .scepter()
            .item(ItemId::MANTA),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    let mut brought_along = |broken: bool| -> usize {
        (0..8)
            .map(|_| {
                let before = s.illusions_of(ck);
                s.hero(ck)
                    .refresh_hero(true, true)
                    .use_item(ItemId::MANTA)
                    .until_cast();
                // The cast dispels its caster, so the Break comes before the split that follows it.
                if broken {
                    s.hero(ck).break_passives(2.s());
                }
                s.advance(700.ms());
                assert_eq!(s.view(ck).has_status(StatusFlags::BROKEN), broken);
                let images = s.illusions_of(ck);
                images
                    .iter()
                    .filter(|image| !before.contains(image))
                    .count()
                    - MANTA_IMAGES
            })
            .sum()
    };
    assert_eq!(brought_along(true), 0);
    assert!(brought_along(false) > 0, "the Scepter brings one along");
}
