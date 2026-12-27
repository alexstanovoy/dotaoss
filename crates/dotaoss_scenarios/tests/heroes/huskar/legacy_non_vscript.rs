//! Legacy non-VScript Huskar coverage preserved intact:
//! Life Break vs Roshan (Spell Block + 0 damage on Roshan).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, UnitKind, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn huskar_legacy_life_break_leaps_onto_roshan_for_zero_damage() {
    let (mut s, [huskar, _]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(6)
            .learn(Ab::LIFE_BREAK, 1)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .with_spectator()
    .build();
    s.start_game();
    let rpos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan")
        .pos;
    s.hero(huskar).at(rpos - Vec2::from_ints(350, 0)).stop();
    s.advance(100.ms());
    let roshan = s.require_unit(huskar, |u| u.kind == UnitKind::Roshan);
    // Pop Roshan's passive Spell Block with Dagon first, then Life Break leaps and deals 0 damage.
    s.hero(huskar)
        .use_item_on(ItemId::DAGON, roshan)
        .until_cast();
    s.advance(200.ms());
    s.hero(huskar).refresh();
    let hp0 = s.unit_view(roshan).hp;
    let dmg = s
        .measure(huskar, |s| {
            s.hero(huskar)
                .cast_on(Ab::LIFE_BREAK, roshan)
                .until_effect(huskar, Ef::HUSKAR_LIFE_BREAK_CHARGE);
            s.wait_effect(roshan, Ef::HUSKAR_LIFE_BREAK_SLOW);
        })
        .damaged_unit(roshan.id())
        .by_ability(Ab::LIFE_BREAK)
        .total();
    assert_eq!(dmg, 0, "Life Break deals 0 damage to Roshan");
    assert!(s.unit_view(roshan).hp >= hp0);
}
