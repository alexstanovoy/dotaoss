//! What the client is told of Overwhelming Blink beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;
use dotaoss_testkit::item;

/// The change of move and attack speed `effect` has a row for, as Overwhelming Blink lays it.
fn row(effect: Ef) -> Option<(i32, i32)> {
    let item = item("item_overwhelming_blink");
    let laying = Laying::unbonused(0).with_item(item, 1, 0);
    effect_stat(effect, &laying)
        .map(|stat| (stat.delta.move_speed_bp, stat.delta.attack_speed.into()))
}

/// Live: "Movement speed reduced by 35% and attack speed reduced by 70".
#[test]
fn the_slows_of_overwhelming_blink_have_a_row_for_their_tooltip() {
    assert_eq!(row(Ef::OVERWHELMING_BLINK), Some((-3500, -70)));
}

#[test]
fn overwhelming_blink_uses_centre_to_centre_radius_and_misses_at_815_units() {
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::Build as _;
    use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

    let (mut s, [pudge, inside, outside]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).item("item_overwhelming_blink"),
        Seat::dire(HeroId::AXE).east(300 + 795).item("item_heart"),
        Seat::dire(HeroId::SVEN).east(300 + 815).item("item_heart"),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(300))
        .until_cast();
    s.advance(100.ms());

    assert!(
        !s.events_for(inside)
            .since(mark)
            .damaged(inside)
            .amounts()
            .is_empty(),
        "Overwhelming Blink 800u AoE must hit hero at 795u centre-to-centre"
    );
    assert!(
        s.events_for(outside)
            .since(mark)
            .damaged(outside)
            .amounts()
            .is_empty(),
        "Overwhelming Blink 800u AoE must stay centre-to-centre and miss hero at 815u"
    );
}
