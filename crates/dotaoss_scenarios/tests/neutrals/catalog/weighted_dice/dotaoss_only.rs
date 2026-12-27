//! What the client is told about Weighted Dice (`item_weighted_dice`) on illusions, read off
//! live Dota 7.42a (`build 7029`) with `GetBaseDamageMin` and `GetBaseDamageMax`.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

/// Live Dota 7.42a (`build 7029`): L10 Lion with Manta Style and Weighted Dice has base damage
/// `89..=103` (spread `14` = base `6` + Weighted Dice `+8`), and its Manta illusion inherits the
/// exact same `89..=103` spread (`14`). `dotaoss` strips `bonus_spread` from illusions (`6`).
#[test]
#[ignore = "pv3 RED: Manta illusions drop Weighted Dice's +8 max attack damage: live illusion damage spread is 14 (89..103), dotaoss illusion spread is 6 (89..95)"]
fn weighted_dice_manta_illusion_inherits_bonus_max_damage() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(10)
            .item("item_manta")
            .neutral(
                1,
                "item_weighted_dice",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let hero_view = s.view(lion).as_view();
    // Control: the hero itself gets the +8 max damage spread (base 6 + 8 = 14).
    assert_eq!(
        hero_view.attack_damage_max - hero_view.attack_damage_min,
        14
    );
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(400.ms());
    let ill = s.illusion(lion, 0);
    let ill_view = s.unit_view(ill);
    assert_eq!(ill_view.attack_damage_max - ill_view.attack_damage_min, 14);
}
