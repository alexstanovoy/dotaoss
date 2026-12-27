//! What the client is told about Solar Crest. `observe()` does not see it, so every value below was
//! read off live Dota 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: the buff of Solar Crest has no stat row for its tooltip: live 5 armor, 60 \
            attack speed and 15% move speed, Rust None"]
fn solar_crest_buff_tells_its_armor_attack_speed_and_move_speed() {
    let laying = Laying::unbonused(0).with_item(item("item_solar_crest"), 1, 0);
    let told = effect_stat(Ef::SOLAR_CREST_ARMOR_ADDITION, &laying).map(|stat| {
        (
            Fixed::from_ratio(i32::from(stat.delta.armor_tenths), 10) + stat.armor,
            Fixed::from_int(i32::from(stat.delta.attack_speed)) + stat.attack_speed,
            stat.delta.move_speed_bp,
        )
    });
    assert_eq!(told, Some((Fixed::from_int(5), Fixed::from_int(60), 1500)));
}

#[test]
#[ignore = "pv3 RED: Solar Crest told cast range omits Aether Lens (+200): live 1200, Rust 1000"]
fn solar_crest_told_reach_includes_aether_lens() {
    // Live Dota 7029 (`GetEffectiveCastRange`): Solar Crest bare cast range is 1000 and grows to
    // 1200 with Aether Lens (+200).
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(Hero::LION).item("item_solar_crest"),
        Seat::dire(Hero::AXE).east(800),
    ])
    .passive()
    .build();
    // Control: bare told cast range is 1000.
    assert_eq!(
        s.view(hero).item(item("item_solar_crest")).range().unwrap(),
        1000
    );

    s.hero(hero).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(
        s.view(hero).item(item("item_solar_crest")).range().unwrap(),
        1200
    );
}
