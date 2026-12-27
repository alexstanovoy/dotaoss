//! Tier 2 metadata and Dormant Curio potency boost (+30% -> 520u push) tests for Psychic Headband
//! (`item_psychic_headband`).

use dotaoss_proto::{Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item, neutral_tier_of,
};

#[test]
fn psychic_headband_tier2_and_dormant_curio_amplifies_push_to_520() {
    assert_eq!(neutral_tier_of("item_psychic_headband"), Some(2));

    // Dormant Curio (+30% potency on `push_length` `apply_curio_bonus = 1`): 400 * 1.30 = 520u!
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .neutral_curio(
                2,
                "item_psychic_headband",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    s.hero(caster).use_neutral_on(foe).until_cast();
    s.advance(500.ms());
    s.observe(foe).pos.assert_within(
        arena_east(820),
        Interval::data(
            "Dormant Curio +30% scales Psychic Headband push 400 -> 520u (300 -> 820)",
            Fixed::ZERO..=Fixed::from_int(15),
        ),
    );
}
