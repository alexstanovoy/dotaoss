//! Legacy non-VScript coverage preserved from the previous suite: fog-of-war invisibility for Acorn
//! Shot, Bushwhack and Decoy, and Sharpshooter Release's slot, L20 vision and rooted no-recoil.
//! These scenarios use fog of war, Ability Draft, buildings or gold, which the live VScript oracle
//! (`dota_all_vision 1`, fixed hero kits) cannot replay, so they run in dotaoss only.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, StatusFlags, TalentSlot, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset};

#[test]
fn hoodwink_acorn_shot_bounces_skip_invisible_enemies() {
    for invisible in [false, true] {
        let (mut s, [hw, foe]) = TestServer::arena([
            Seat::rad(HeroId::HOODWINK)
                .level(7)
                .learn(Ab::HOODWINK_ACORN_SHOT, 4),
            Seat::dire(HeroId::PUDGE)
                .east(350)
                .item(ItemId::SHADOW_BLADE),
        ])
        .with_fog()
        .passive()
        .build();
        if invisible {
            s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
            s.advance(0.5.s());
        }
        let hp0 = s.view(foe).hp;
        s.hero(hw)
            .cast_on(Ab::HOODWINK_ACORN_SHOT, arena_east(250))
            .until_cast();
        s.advance(1.2.s());
        assert_eq!(s.view(foe).hp < hp0, !invisible, "invisible={invisible}");
    }
}

#[test]
fn hoodwink_sharpshooter_release_slot_l20_vision_and_rooted_no_recoil() {
    let (mut s, [hw, foe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(20)
            .learn(Ab::HOODWINK_SHARPSHOOTER, 3)
            .talent(TalentSlot::of::<5>()),
        Seat::dire(HeroId::PUDGE).east(1900),
    ])
    .with_fog()
    .passive()
    .build();
    assert!(
        !s.view(hw)
            .ability_bar()
            .contains(&Ab::HOODWINK_SHARPSHOOTER_RELEASE)
    );
    let from = s.view(hw).pos;
    s.hero(hw)
        .root_self(5.s())
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(1900))
        .until_cast();
    s.advance(100.ms());
    assert!(
        s.view(hw)
            .ability_bar()
            .contains(&Ab::HOODWINK_SHARPSHOOTER_RELEASE)
    );
    assert!(
        s.can_see(hw, foe),
        "L20R charge sights reveal along aim line"
    );
    s.hero(hw)
        .cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE)
        .until_cast();
    s.advance(200.ms());
    assert!(
        !s.view(hw)
            .ability_bar()
            .contains(&Ab::HOODWINK_SHARPSHOOTER_RELEASE)
    );
    assert_eq!(s.view(hw).pos, from, "rooted Sharpshooter must not recoil");
}

#[test]
fn hoodwink_bushwhack_ignores_enemies_invisible_from_shadow_blade() {
    let center = arena_offset(250, 0);
    let (mut s, [hw, axe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .at(center + Vec2::from_ints(0, -230))
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(center + Vec2::from_ints(0, -100))
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();
    s.plant_tree(hw, center);
    s.hero(axe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_status(axe, StatusFlags::INVISIBLE);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, center)
        .until_cast();
    s.advance(1.s());
    s.expect_status(axe, StatusFlags::INVISIBLE);
    s.expect_no_status(axe, StatusFlags::STUNNED);
}

/// Legacy (part 1 of `hoodwink_decoy_skips_invisible_or_unlearned_sharpshooter`; part 2, "no bolt
/// with Sharpshooter unlearned", is contradicted by live Dota 7029 and pinned by
/// `hoodwink_decoy_fires_level_1_bolt_when_sharpshooter_unlearned`).
#[test]
fn hoodwink_decoy_skips_invisible_enemy_in_fog() {
    // Invisible enemy in fog -> Decoy fires no Sharpshooter bolt.
    let (mut s1, [hw1, foe1]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(18)
            .learn(Ab::HOODWINK_SHARPSHOOTER, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();
    s1.hero(foe1).use_item(ItemId::SHADOW_BLADE).until_cast();
    s1.advance(0.5.s());
    let hp1_0 = s1.view(foe1).hp;
    s1.hero(hw1).cast(Ab::HOODWINK_DECOY).until_cast();
    s1.advance(4.5.s());
    assert_eq!(s1.view(foe1).hp, hp1_0);
}

#[test]
fn hunters_boomerang_lotus_reflection_at_max_in_flight_does_not_corrupt_flight() {
    let (mut s, [hood, lina]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(25)
            .shard()
            .items([ItemId::HEART; 2]),
        Seat::dire(HeroId::LINA).east(400).level(25).items([
            ItemId::HEART,
            ItemId::HEART,
            ItemId::LOTUS_ORB,
        ]),
    ])
    .passive()
    .build();

    // Fill 15 boomerang slots in flight toward the north, then cast the 16th unit-targeted
    // boomerang onto Lotus-shielded Lina so reflection triggers MAX_BOOMERANGS (16) eviction.
    for _ in 0..15 {
        s.hero(hood).refresh_hero(true, true);
        s.hero(hood)
            .cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, arena_offset(0, 900))
            .until_cast();
    }
    s.hero(hood).refresh_hero(true, true);
    s.hero(lina)
        .use_item_on(ItemId::LOTUS_ORB, lina)
        .until_cast();
    let log = s.measure(hood, |s| {
        s.hero(hood)
            .cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, lina)
            .until_cast();
        s.advance(2.s());
    });
    log.damaged(lina)
        .by_ability(Ab::HOODWINK_HUNTERS_BOOMERANG)
        .assert_any();
    log.damaged(hood)
        .by_ability(Ab::HOODWINK_HUNTERS_BOOMERANG)
        .assert_any();
}
