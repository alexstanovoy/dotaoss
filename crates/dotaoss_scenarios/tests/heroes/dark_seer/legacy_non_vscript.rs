//! Preserved DotaOSS-only legacy Dark Seer tests exercising non-VScript features (Fog privacy
//! redaction + Illusion Rune + `ResetHero` teardown, and pre-Shard `ToggleAuto` order legality).
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_core::admission::Verdict;
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, HeroId, Order, RejectReason, RuneKind, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset};

use dotaoss_scenarios::helpers::{duel, pickup_rune, pvs_pudge};

#[test]
fn vacuum_destroys_planted_trees_in_center() {
    let (mut s, [d, _]) = pvs_pudge(HeroId::DARK_SEER, 450, 15, &[(Ab::VACUUM, 4)]);
    let center = arena_east(200);
    s.plant_tree(d, center);
    let trees0 = s.view_of(d).planted_trees.len();
    s.hero(d).cast_on(Ab::VACUUM, center).until_cast();
    s.advance(1.0.s());
    assert!(s.view_of(d).planted_trees.len() < trees0);
}

#[test]
fn wall_of_replica_fog_privacy_illusion_rune_and_reset_hero() {
    let (mut s, [d, sven]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(20)
            .learn(Ab::WALL_OF_REPLICA, 3)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(7)
            .learn(Ab::STORM_BOLT, 4)
            .held(),
    ])
    .build();

    let spos = s.view(sven).pos;
    s.hero(d).cast_on(Ab::WALL_OF_REPLICA, spos).until_cast();
    s.wait_until(1.s(), "Sven replica spawns", |s| {
        s.illusions_of(d)
            .iter()
            .any(|&h| s.unit_view(h).hero == Some(HeroId::SVEN))
    });
    let rep = s
        .illusions_of(d)
        .into_iter()
        .find(|&h| s.unit_view(h).hero == Some(HeroId::SVEN))
        .unwrap();
    let (orig, cp) = (s.view(sven), s.unit_view(rep));
    assert_eq!((cp.hero, cp.attributes), (orig.hero, orig.attributes));
    let dire_seen = s.view_of(sven).unit(rep.id()).unwrap();
    assert!(
        cp.is_illusion
            && dire_seen.is_illusion
            && dire_seen.abilities.iter().all(|a| a.level.is_none())
    );

    // Fog privacy: fogged Sven leveling + talent + Illusion Rune neither despawns replica nor leaks info.
    s.all_vision(false);
    s.hero(sven).at(arena_offset(4500, 4500)).hold();
    s.advance(200.ms());
    s.hero(sven).level(15).talent(TalentSlot::of::<0>());
    let sven_pos = s.view(sven).pos;
    pickup_rune(&mut s, sven, RuneKind::Illusion, sven_pos);
    s.hero(sven).at(arena_offset(4500, 4500)).hold();
    s.advance(0.5.s());
    assert!(s.try_unit_view(rep).is_some());
    assert_eq!(s.view_of(d).seat_player(sven).unwrap().level, 7);
    assert!(s.view_of(d).talents_of(sven).is_none());

    for ill in s.illusions_of(sven) {
        s.kill_unit(ill);
    }
    s.wait_until(1.s(), "Sven illusions dead", |s| {
        s.illusions_of(sven).is_empty()
    });
    s.hero(sven).at(arena_east(200)).hold();
    s.advance(200.ms());
    let real_id = s.view_of(d).seat_player(sven).unwrap().unit.unwrap();
    assert!(real_id != rep.id() && !s.view_of(d).unit(real_id).unwrap().is_illusion);

    s.hero(d).reset_hero();
    assert!(s.illusions_of(d).is_empty());
}

#[test]
fn dark_seer_surge_alt_cast_order_parity_and_trail_disable() {
    // Kept in legacy_non_vscript because `dotaoss_testkit` lowers `toggle_auto` to
    // `DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO` rather than `DOTA_UNIT_ORDER_CAST_TOGGLE_ALT`.
    let (mut s, [d, axe]) = duel(HeroId::DARK_SEER, HeroId::AXE, 200, 1, &[(Ab::SURGE, 1)]);
    let slot = s
        .view(d)
        .abilities
        .iter()
        .position(|a| a.id == Ab::SURGE)
        .unwrap() as u8;
    let toggle = Order::ToggleAuto {
        slot: AbilitySlot::new(slot).expect("slot"),
    };
    assert_eq!(
        s.hero(d).assert_exact_parity(toggle),
        Verdict::Illegal(RejectReason::NotCastable)
    );
    s.hero(d).shard();
    assert!(s.player(d).has_shard());
    assert_eq!(s.hero(d).assert_exact_parity(toggle), Verdict::Legal);
    s.hero(d)
        .toggle_auto(Ab::SURGE)
        .cast_on(Ab::SURGE, d)
        .until_effect(d, dotaoss_proto::EffectId::DARK_SEER_SURGE);
    let m = s.checkpoint();
    s.hero(d).move_to(arena_east(450));
    s.advance(2.s());
    assert_eq!(
        dotaoss_scenarios::helpers::ab_dmg(&s, axe, m, axe, Ab::SURGE),
        0
    );
}
