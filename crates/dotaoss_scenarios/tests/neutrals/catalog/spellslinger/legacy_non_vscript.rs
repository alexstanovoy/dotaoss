//! Non-VScript Tier 2 Madstone metadata and Dormant Curio (+30% potency -> 26% mana restore)
//! tests for Spellslinger (`item_spellslinger`). The VScript exporter drops `neutral_curio`, so the
//! Curio boost cannot be oracle-verified.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item, neutral_tier_of};

#[test]
fn spellslinger_is_tier_2_and_dormant_curio_boosts_restore_to_26pct() {
    assert_eq!(neutral_tier_of("item_spellslinger"), Some(2));

    let (mut s, [plain, curio, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .neutral(2, "item_spellslinger", Some(item("item_enhancement_alert"))),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .neutral_curio(2, "item_spellslinger", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::EARTHSHAKER).east(1500),
    ])
    .passive()
    .build();

    // Dragon Slave (90 mana; live 7029 Spellslinger ignores item casts): plain restores 20% = 18
    // mana; Curio restores 26% = 23.4 mana (+5.4 extra).
    s.hero(plain).cast_on(Ab::DRAGON_SLAVE, arena_east(600));
    s.hero(curio)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(600))
        .until_cast();
    s.advance(8.5.s());
    let delta = s.view(curio).mana - s.view(plain).mana;
    assert!(
        (5..=6).contains(&delta),
        "Curio Spellslinger should restore ~5.4 more mana than plain (26% vs 20% of 90), got {delta}"
    );
}
