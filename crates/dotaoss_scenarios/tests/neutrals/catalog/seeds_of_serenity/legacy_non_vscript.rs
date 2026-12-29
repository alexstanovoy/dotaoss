//! Tier 1 Madstone craft availability (`5:00`, `6` Madstone) and non-purchasable shop rule for
//! `item_seeds_of_serenity`.

use dotaoss_proto::{HeroId, ItemId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn seeds_of_serenity_is_tier_one_neutral_artifact_and_not_shop_purchasable() {
    let (mut s, [rad, _dire]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::EARTHSHAKER)])
            .seed(1)
            .build();
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(rad).at(home).set_gold(5000);

    // Neutral artifacts cannot be purchased from the shop.
    s.hero(rad)
        .try_order(Order::Buy {
            item: item("item_seeds_of_serenity"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    // At 5:00 with 6 Madstone, Tier 1 neutral crafting opens (Seeds of Serenity is in the T1 pool).
    s.set_game_time(305);
    s.hero(rad).madstone(6);
    let (tier, artifacts, _enchs) = s.session(rad).my_neutral_offer().expect("T1 offer");
    assert_eq!(tier, 1);
    assert!(!artifacts.is_empty());

    // Equipping Seeds of Serenity directly via neutral slot works and exposes the T1 artifact.
    s.hero(rad).equip_neutral(
        1,
        "item_seeds_of_serenity",
        Some(item("item_enhancement_mystical")),
        false,
    );
    assert!(s.view(rad).has_item("item_seeds_of_serenity"));
}

#[test]
fn seeds_of_serenity_recast_with_sange_regen_amp_does_not_compound() {
    let (mut s, [caster, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .at(ARENA_WEST)
            .item(ItemId::SANGE)
            .item(ItemId::SANGE)
            .item(ItemId::SANGE)
            .neutral(1, "item_seeds_of_serenity", None),
        Seat::rad(HeroId::LION).level(1).at(arena_east(120)),
        Seat::dire(HeroId::LION).level(1).at(arena_east(1200)),
    ])
    .passive()
    .build();

    s.hero(caster).use_neutral_on(ARENA_WEST).until_cast();
    s.advance(200.ms());
    let first_regen = s.view(ally).hp_regen;

    // Recast while standing inside the first zone with 3x Sange restoration amp:
    // the second zone must match the first without compounding amplified Seeds regen.
    s.hero(caster).refresh_hero(true, true);
    s.hero(caster).use_neutral_on(ARENA_WEST).until_cast();
    s.advance(200.ms());
    let second_regen = s.view(ally).hp_regen;
    assert_eq!(
        second_regen, first_regen,
        "recasting Seeds of Serenity with Sange regen amp must not compound (first={first_regen}, second={second_regen})"
    );
}
