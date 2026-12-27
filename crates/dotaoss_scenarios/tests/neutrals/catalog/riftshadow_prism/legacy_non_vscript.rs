//! Tier 4 metadata and Dormant Curio potency boost (+30% on 60% outgoing damage -> 78%) tests
//! for Riftshadow Prism (`item_riftshadow_prism`).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item, neutral_tier_of};

#[test]
fn riftshadow_prism_tier4_and_dormant_curio_amplifies_outgoing_damage_to_78pct() {
    assert_eq!(neutral_tier_of("item_riftshadow_prism"), Some(4));

    // Dormant Curio (+30% on `outgoing_damage = 60` -> 78%):
    // Lion L1 + Skadi (80..86 dmg) * 0.78 * 0.8475 (3 armor) = 52.9..56.8 (52..58)!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_skadi")
            .neutral_curio(
                4,
                "item_riftshadow_prism",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100)
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(lion).use_neutral().until_cast();
    s.advance(100.ms());
    let ill = s.illusion(lion, 0);
    let m = s.checkpoint();
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Riftshadow Prism + Dormant Curio (78% outgoing): (80..86)*0.78*0.8475 = 52.9..56.8",
            52..=58,
        ));
}
