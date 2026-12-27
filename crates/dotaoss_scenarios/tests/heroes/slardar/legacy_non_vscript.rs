//! Legacy non-VScript coverage preserved from the previous suite: Corrosive Haze fog vision and
//! teardown, and the Ability Draft kit without bash. These scenarios use fog of war, Ability Draft,
//! buildings or gold, which the live VScript oracle (`dota_all_vision 1`, fixed hero kits) cannot
//! replay, so they run in dotaoss only.

use dotaoss_proto::{DraftedKit, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::SLARDAR)
}

fn count_bashes(
    s: &mut TestServer,
    hero: SeatHandle,
    foe: SeatHandle,
    swings: usize,
    stop_on_first: bool,
) -> usize {
    let mut bashes = 0;
    for _ in 0..swings {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(Ef::BASHED) {
            bashes += 1;
            if stop_on_first {
                break;
            }
        }
    }
    bashes
}

#[test]
fn slardar_corrosive_haze_armor_vision_puddle_trail_bkb_talents_and_teardown() {
    let (mut s, [hero, foe, bystander]) = TestServer::arena([
        me().level(25).learn(Ab::CORROSIVE_HAZE, 3),
        pudge_at(500).item("item_invis_sword"),
        dire(Hero::LION, 550).item("item_invis_sword"),
    ])
    .with_fog()
    .with_spectator()
    .facing_each_other()
    .passive()
    .build();
    let base_armor = s.view(foe).armor;

    // Pierces BKB, reduces armor by 20, grants target-local True Sight, creates 1 Water Puddle.
    s.hero(foe).spell_immune(2.s());
    s.hero(hero)
        .cast_on(Ab::CORROSIVE_HAZE, foe)
        .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    assert_eq!(s.view(foe).armor, base_armor - Fixed::from_int(20));

    // Target-local True Sight reveals marked invisible target through fog without revealing bystander.
    let saved_pos = s.view(hero).pos;
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.hero(bystander).use_item("item_invis_sword").until_cast();
    s.wait_status(foe, Sf::INVISIBLE);
    s.wait_status(bystander, Sf::INVISIBLE);
    s.hero(hero).at(arena_east(4500));
    assert!(
        s.can_see(hero, foe),
        "Corrosive Haze reveals marked invisible target"
    );
    assert!(
        !s.can_see(hero, bystander),
        "Corrosive Haze must not reveal adjacent enemy"
    );
    s.hero(hero).at(saved_pos);

    let puddles_initial = s.ground_zone_count(hero, Ab::CORROSIVE_HAZE);
    assert_eq!(puddles_initial, 1);

    // Moving the marked target leaves additional Water Puddles in its trail.
    let next = s.view(foe).pos + dotaoss_proto::Vec2::from_ints(250, 0);
    s.hero(foe).at(next);
    s.wait_until(1.s(), "Corrosive Haze leaves Water Puddle trail", |s| {
        s.ground_zone_count(hero, Ab::CORROSIVE_HAZE) > puddles_initial
    });

    // Basic dispellable by default.
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);

    // L15L (-3 armor -> -23 total) + L25L (undispellable).
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.hero(hero)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<6>())
        .item("item_gem")
        .refresh();
    s.hero(foe).at(arena_east(300));
    s.hero(hero)
        .cast_on(Ab::CORROSIVE_HAZE, foe)
        .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    assert_eq!(s.view(foe).armor, base_armor - Fixed::from_int(23));
    s.dispel(foe, true, false);
    s.expect_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);

    // ResetHero tears down Slardar puddles cleanly.
    s.hero(hero).reset_hero();
    assert_eq!(s.ground_zone_count(hero, Ab::CORROSIVE_HAZE), 0);
}

#[test]
fn slardar_standard_kit_never_bashes_with_skull_basher() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().items(["item_basher", "item_moon_shard"]),
        pudge_at(120).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    assert_eq!(
        count_bashes(&mut s, hero, foe, 25, false),
        0,
        "Standard-kit Slardar must never proc Skull Basher"
    );

    // Ability Draft kit without Bash of the Deep keeps item Bash.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [Ab::GUARDIAN_SPRINT, Ab::SLITHEREEN_CRUSH, Ab::WARCRY],
            Ab::CORROSIVE_HAZE,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut ad, [ad_hero, ad_foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            me().at(ARENA_WEST)
                .items(["item_basher", "item_moon_shard"]),
            pudge_at(120).passive(),
        ])
        .build();
    assert!(
        count_bashes(&mut ad, ad_hero, ad_foe, 30, true) > 0,
        "drafted kits without Bash of the Deep keep item Bash"
    );
}
