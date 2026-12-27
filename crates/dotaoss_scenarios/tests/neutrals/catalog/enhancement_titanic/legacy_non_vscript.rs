//! Non-VScript Tier 2/3 enchantment metadata, exact `-9%` multiplicative attack speed reduction
//! (`× 0.91`), and unpurchasable coverage for Titanic (`item_enhancement_titanic`, Dota 7.42a build
//! 7029).

use dotaoss_core::neutral_enchantment_level;
use dotaoss_proto::{Fixed, HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn enhancement_titanic_tier_levels_minus_9pct_attack_speed_and_unpurchasable() {
    // Titanic is Tier 2 level 1 and Tier 3 level 2 (not Tier 1 or Tier 4).
    assert_eq!(
        neutral_enchantment_level(1, item("item_enhancement_titanic")),
        None
    );
    assert_eq!(
        neutral_enchantment_level(2, item("item_enhancement_titanic")),
        Some(1)
    );
    assert_eq!(
        neutral_enchantment_level(3, item("item_enhancement_titanic")),
        Some(2)
    );
    assert_eq!(
        neutral_enchantment_level(4, item("item_enhancement_titanic")),
        None
    );

    // Unpurchasable from shop.
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 5000);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_enhancement_titanic"),
        })
        .expect_any_rejected();

    // -9% multiplicative attack speed on Hyperstone + Moon Shard hero.
    let read_as = |ench: &str| {
        let (s, [h, _]) = TestServer::arena([
            Seat::rad(HeroId::MARS)
                .items(["item_hyperstone", "item_moon_shard"])
                .neutral(3, "item_chipped_vest", Some(item(ench))),
            Seat::dire(HeroId::PUDGE).east(800),
        ])
        .passive()
        .build();
        let v = s.view(h);
        Fixed {
            raw: v.attack_speed * Fixed::ONE.raw + i32::from(v.attack_speed_fraction),
        }
    };
    let normal = read_as("item_enhancement_mystical");
    let titanic = read_as("item_enhancement_titanic");
    assert_eq!(titanic, normal.scale_pct(91));
}
