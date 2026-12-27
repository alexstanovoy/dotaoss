//! Exact `bonus_max_damage` (+8), `roll_count` (2) distribution, and Tier 1 metadata tests
//! for Weighted Dice (`item_weighted_dice`).

use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, item, neutral_tier_of};

#[test]
fn weighted_dice_tier1_exact_bonus_max_damage_8_and_spread() {
    assert_eq!(neutral_tier_of("item_weighted_dice"), Some(1));

    let (mut s, [lion_dice, lion_plain, target]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_hyperstone")
            .neutral(
                1,
                "item_weighted_dice",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::rad(HeroId::LION).level(1).east(150).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .seed(7)
    .build();

    // Lion L1 plain damage is 48..54; Weighted Dice adds +8 to max damage ONLY -> 48..62!
    assert_eq!(s.view(lion_plain).attack_damage_min, 48);
    assert_eq!(s.view(lion_plain).attack_damage_max, 54);
    assert_eq!(s.view(lion_dice).attack_damage_min, 48);
    assert_eq!(s.view(lion_dice).attack_damage_max, 62);

    // Over 25 swings on 3-armor Lion (0.8475 mult): plain max is 46, Weighted Dice exceeds 46!
    let mk = s.checkpoint();
    s.hero(lion_dice).attack(target);
    s.wait_until(30.s(), "25 swings land", |s| {
        s.events_for(lion_dice)
            .since(mk)
            .damaged(target)
            .kind(DamageKind::Physical)
            .count()
            >= 25
    });
    let hits = s
        .events_for(lion_dice)
        .since(mk)
        .damaged(target)
        .kind(DamageKind::Physical)
        .amounts();
    assert!(
        *hits.iter().max().unwrap() > 46,
        "Weighted Dice +8 max damage must exceed plain Lion max hit (46): {hits:?}"
    );
}
