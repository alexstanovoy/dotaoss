//! Non-VScript Tier 4 Madstone crafting metadata and Dormant Curio (+30% potency -> +26% AoE)
//! tests for Dezun Bloodrite (`item_dezun_bloodrite`).

use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item, neutral_tier_of};

#[test]
fn dezun_bloodrite_is_tier_4_and_dormant_curio_boosts_aoe_to_26pct() {
    assert_eq!(neutral_tier_of("item_dezun_bloodrite"), Some(4));

    // Veil of Discord base 900 * 1.26 (Curio-boosted Dezun Bloodrite) = 1134 u (+24 hull = 1158):
    // Hits enemy at 1120 u (> 1080 + 24 = 1104 non-Curio limit, < 1134 Curio limit)!
    let (mut s, [lina_curio, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_veil_of_discord")
            .neutral_curio(
                4,
                "item_dezun_bloodrite",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::EARTHSHAKER).east(1120),
    ])
    .passive()
    .build();

    s.hero(lina_curio)
        .use_item("item_veil_of_discord")
        .until_cast();
    s.advance(200.ms());
    assert!(s.view(foe).has_effect(Ef::VEIL_OF_DISCORD_DEBUFF));
}
