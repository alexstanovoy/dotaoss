//! What the client is told of Smoke of Deceit beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{effect, item};

/// The change of move and attack speed `effect` has a row for, as Smoke of Deceit lays it.
fn row(effect: Ef) -> Option<(i32, i32)> {
    let item = item("item_smoke_of_deceit");
    let laying = Laying::unbonused(0).with_item(item, 1, 0);
    effect_stat(effect, &laying)
        .map(|stat| (stat.delta.move_speed_bp, stat.delta.attack_speed.into()))
}

/// Live: "Invisible, moving 25% faster, and hidden from the minimap."
#[test]
#[ignore = "pv3 RED: the table of what an effect does has no row for the speed of Smoke of Deceit, so its tooltip has no number to show: live Dota 7029 tells a speed of 25%, dotaoss None"]
fn the_speed_of_smoke_has_a_row_for_its_tooltip() {
    assert_eq!(row(effect("modifier_smoke_of_deceit")), Some((2500, 0)));
}

#[test]
fn smoke_of_deceit_emits_item_used_and_projects_truesight_immune_invisibility() {
    use dotaoss_proto::{EventKind, HeroId, ItemId, StatusFlags};
    use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset};

    let smoke = effect("modifier_smoke_of_deceit");
    let (mut s, [caster, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_smoke_of_deceit"),
        Seat::rad(HeroId::SVEN).level(1).at(arena_offset(-200, 0)), // 200u west of caster, 1400u > 1025u from foe
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(1200) // outside 1025u break radius, inside 1800u day vision
            .item("item_ward_sentry"),
    ])
    .at_game_time(60)
    .with_fog()
    .passive()
    .build();

    // Plant a Sentry Ward beside Lion to prove Smoke grants true-sight-immune invisibility.
    s.hero(foe)
        .use_item_on("item_ward_sentry", arena_east(650))
        .until_cast();
    s.advance(100.ms());
    assert!(s.can_see(foe, caster), "control: enemy sees unsmoked Lion");

    let start = s.checkpoint();
    s.hero(caster).use_item("item_smoke_of_deceit").until_cast();
    s.advance(100.ms());

    // EventKind::ItemUsed is emitted to caster and ally.
    let used_by = |viewer| {
        s.events_for(viewer).since(start).raw().iter().any(|e| {
            matches!(
                e.kind,
                EventKind::ItemUsed {
                    item: ItemId::SMOKE_OF_DECEIT,
                    ..
                }
            )
        })
    };
    assert!(used_by(caster), "caster receives Smoke ItemUsed event");
    assert!(used_by(ally), "ally receives Smoke ItemUsed event");

    // Both caster and nearby ally carry modifier_smoke_of_deceit + INVISIBLE | TRUESIGHT_IMMUNE.
    for h in [caster, ally] {
        let v = s.view(h);
        assert!(v.has_effect(smoke));
        assert!(v.has_status(StatusFlags::INVISIBLE));
        assert!(v.has_status(StatusFlags::TRUESIGHT_IMMUNE));
    }
    // Enemy outside 1025u cannot see smoked Lion even with a Sentry Ward nearby.
    assert!(!s.can_see(foe, caster));
}
