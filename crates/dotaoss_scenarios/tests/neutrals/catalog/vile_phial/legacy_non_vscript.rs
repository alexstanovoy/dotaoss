//! Non-VScript Tier 3 Madstone metadata and Dormant Curio (+30% potency -> 52 DPS & 45.5% heal
//! reduction) tests for Vile Phial (`item_vile_phial`).

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, effect, item, neutral_tier_of};

#[test]
fn vile_phial_is_tier_3_and_dormant_curio_boosts_dps_and_45_5pct_heal_reduce() {
    assert_eq!(neutral_tier_of("item_vile_phial"), Some(3));
    let poison_ef = effect("modifier_item_vile_phial_poison");

    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_hyperstone")
            .neutral_curio(3, "item_vile_phial", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item("item_cheese"),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    for _ in 0..4 {
        s.hero(es).attack(foe).until_hit();
        s.hero(es).hold();
    }
    s.advance(100.ms());
    assert!(s.view(foe).has_effect(poison_ef));

    // Cheese (2500 base heal) cut by 45.5% (35% * 1.30) -> keeps 54.5% = ~1362.5 HP!
    // Give foe enough missing HP (Heart + 100 HP -> max_hp 1420, wait: 1420 - 100 = 1320 < 1362!
    // Use 2x Heart or Mekansm! Actually check Faerie Fire? Cheese heals 1362; add 2nd Heart so max_hp = 2220!).
    s.hero(foe).item(ItemId::HEART).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp0 = s.view(foe).hp;
    s.hero(foe).use_item("item_cheese").until_cast();
    s.advance(100.ms());
    let healed = s.view(foe).hp - hp0;
    assert!(
        (1345..=1385).contains(&healed),
        "Curio Vile Phial should reduce 2500 Cheese heal by 45.5% -> ~1362, got {healed}"
    );

    // Full 5 s poison with Curio (52 DPS * 0.715 = 37.18/s * 5 = ~185.9 magic dmg vs 143 unboosted!).
    s.advance(5.5.s());
    let dmg = s
        .events_for(foe)
        .since(m)
        .damaged(foe)
        .by_item("item_vile_phial")
        .total();
    assert!(
        (180..=192).contains(&dmg),
        "Curio Vile Phial 52 DPS * 0.715 * 5 = ~186, got {dmg}"
    );
}
