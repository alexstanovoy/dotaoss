//! Preserved DotaOSS-only legacy Anti-Mage assertions for non-VScript features:
//! `-wtf` Counterspell Shard 8-illusion cap, `ResetHero` cleanup, exact wire `attack_time` BAT
//! (1400ms), exact `magic_resist_bp` stacking formula, and single-hit Lotus reflection event count.
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

/// `pct` more resistance over `bp` of it, to the nearest basis point.
fn stacked_resistance(bp: i32, pct: i32) -> i32 {
    10_000 - ((10_000 - bp) * (100 - pct) + 50) / 100
}

#[test]
fn antimage_legacy_bat_mr_formula_shard_cap_reset_and_lotus_hit_count() {
    // 1. Exact wire BAT 1400ms & magic_resist_bp multiplicative stacking (35% R4, 45% L15L).
    let (mut s, [a, _]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    let v = s.view(a);
    let bat = ((i64::from(v.attack_time.millis()) * i64::from(v.attack_speed.to_int()) + 50) / 100)
        as i32;
    assert_eq!(bat, 1400);
    assert_eq!(v.magic_resist_bp(), 2650);

    s.hero(a).level(25).max_abilities();
    let l4_mr = s.view(a).magic_resist_bp();
    s.hero(a).talent(TalentSlot::of::<2>());
    let tal_mr = s.view(a).magic_resist_bp();
    s.break_passives(a, 5.s());
    let brk_mr = s.view(a).magic_resist_bp();
    assert_eq!(l4_mr, stacked_resistance(brk_mr, 35));
    assert_eq!(tal_mr, stacked_resistance(brk_mr, 45));

    // 2. Counterspell Shard illusion cap (8) in -wtf mode & ResetHero despawns all illusions and resets CD.
    let (mut s, [a, lion]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(25)
            .max_abilities()
            .shard(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(12)
            .learn(Ab::HEX, 4)
            .items([ItemId::HEART; 3]),
    ])
    .passive()
    .build();
    let real_am = |s: &TestServer, v: SeatHandle| {
        let pos = s.view(a).pos;
        s.view_of(v)
            .units()
            .find(|u| u.hero == Some(HeroId::ANTIMAGE) && u.pos == pos)
            .unwrap()
            .id
    };
    s.hero(lion).spell_immune(20.s());
    s.wtf(true);
    for _ in 0..12 {
        s.hero(lion).set_pools(100, 100);
        s.hero(a).cast(Ab::COUNTERSPELL);
        let am_l = real_am(&s, lion);
        s.hero(lion).cast_on(Ab::HEX, am_l).until_cast().refresh();
    }
    assert_eq!(s.illusions_of(a).len(), 8);
    s.hero(a).reset_hero();
    assert!(s.illusions_of(a).is_empty());

    // 3. Mana Void reflects only once against Lotus Orb (single event check).
    let (mut s, [a, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(18)
            .max_abilities()
            .pools(100, 40),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(18)
            .max_abilities()
            .item(ItemId::LOTUS_ORB)
            .pools(100, 20),
    ])
    .passive()
    .build();
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    let m = s.checkpoint();
    s.hero(a).cast_on(Ab::MANA_VOID, axe).until_damage_on(a);
    s.advance(1.s());
    let hits = s
        .events_for(a)
        .since(m)
        .damaged(a)
        .by(Ab::MANA_VOID)
        .positive()
        .amounts();
    assert_eq!(hits.len(), 1, "{hits:?}");
}
