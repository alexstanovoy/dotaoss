//! Shop cost (Soul Booster 3000 + Tiara of Selemene 1700 + Recipe 400 = 5100g), Secret Shop
//! requirements, lock-combine, and 10s disassemble grace tests for `item_octarine_core` +
//! `item_recipe_octarine_core`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn octarine_core_shop_recipe_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(secret).set_gold(15_000);

    // Soul Booster (3000) + Tiara of Selemene (1700) at Secret Shop!
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_soul_booster");
    assert_eq!(g0 - s.player(hero).gold(), 3000);
    s.hero(hero).set_combine_lock("item_soul_booster", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_tiara_of_selemene");
    assert_eq!(g1 - s.player(hero).gold(), 1700);

    s.hero(hero).at(home);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_octarine_core");
    assert_eq!(g2 - s.player(hero).gold(), 400);
    assert!(!s.view(hero).has_item("item_octarine_core"));

    s.hero(hero).set_combine_lock("item_soul_booster", false);
    s.wait_for_item(hero, "item_octarine_core", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_octarine_core")
            .unwrap()
            .sell_price(),
        Some(5100)
    );

    s.advance(2.s());
    s.hero(hero).disassemble("item_octarine_core");
    s.wait_for_item_gone(hero, "item_octarine_core", 1.s());
    assert!(s.view(hero).has_item("item_soul_booster"));
    assert!(s.view(hero).has_item("item_tiara_of_selemene"));
    assert!(s.view(hero).has_item("item_recipe_octarine_core"));

    s.hero(hero)
        .set_combine_lock("item_soul_booster", false)
        .set_combine_lock("item_tiara_of_selemene", false)
        .set_combine_lock("item_recipe_octarine_core", false);
    s.wait_for_item(hero, "item_octarine_core", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_octarine_core");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_octarine_core")
            .unwrap()
            .sell_price(),
        Some(2550)
    );
    s.hero(hero).sell("item_octarine_core");

    // Standalone recipe: 400 within 10s, 200 after 10s.
    s.hero(hero).buy("item_recipe_octarine_core");
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_octarine_core")
            .unwrap()
            .sell_price(),
        Some(400)
    );
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_octarine_core")
            .unwrap()
            .sell_price(),
        Some(200)
    );
}

#[test]
fn cooldown_reduction_sources_stack_multiplicatively_and_project_cast_rates() {
    // Live Dota 7.42a (build 7029):
    // - Bare: cast_rates = None (10000 bp)
    // - 1x or 2x Octarine Core (20%): 8000 bp (duplicate non-stacking)
    // - Octarine (20%) + Feverish (15%): 8000 * 0.85 = 6800 bp
    // - Octarine (20%) + Feverish (15%) + Arcane Rune (25% CDR, 30% mana cut): (5100, 7000)
    // - Opposing team viewer redacts cast_rates to None.
    use dotaoss_proto::{AbilityId as Ab, RuneKind};
    use dotaoss_testkit::{ARENA_WEST, Seat, item};

    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .at(ARENA_WEST)
            .learn(Ab::FINGER_OF_DEATH, 1)
            .item("item_phase_boots"),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .build();

    assert_eq!(s.view(lion).cast_rates(), None);

    // 1x Octarine Core: 8000 bp CDR, 10000 bp mana; enemy sees None.
    s.hero(lion).item("item_octarine_core");
    s.advance(100.ms());
    assert_eq!(s.view(lion).cast_rates(), Some((8_000, 10_000)));
    assert_eq!(s.seen_hero(foe, lion).cast_rates(), None);

    // 2x Octarine Core: non-stacking, stays 8000 bp.
    s.hero(lion).item("item_octarine_core");
    s.advance(100.ms());
    assert_eq!(s.view(lion).cast_rates(), Some((8_000, 10_000)));

    // + Feverish (15% CDR): 0.80 * 0.85 = 0.68 (6800 bp).
    s.hero(lion).equip_neutral(
        4,
        "item_flicker",
        Some(item("item_enhancement_feverish")),
        false,
    );
    s.advance(100.ms());
    assert_eq!(s.view(lion).cast_rates(), Some((6_800, 10_000)));

    // + Arcane Rune (25% CDR, 30% mana cost cut): 0.80 * 0.85 * 0.75 = 0.51 (5100 bp)!
    let rune_pos = dotaoss_core::map_of(dotaoss_core::DOTA_ID).rune_spots[0].at;
    s.hero(lion)
        .at(rune_pos + dotaoss_proto::Vec2::from_ints(-100, 0));
    let rune = s.spawn_rune_at(lion, RuneKind::Arcane, rune_pos);
    s.hero(lion).take(rune);
    s.wait_until(2.s(), "Arcane Rune picked up", |s| {
        s.view(lion)
            .cast_rates()
            .is_some_and(|(cdr, _)| cdr == 5_100)
    });
    assert_eq!(s.view(lion).cast_rates(), Some((5_100, 7_000)));

    // Verify actual cast cooldown reflects 0.51x: Phase Boots 8.0s * 0.51 = 4.08s!
    s.hero(lion).use_item("item_phase_boots").until_cast();
    let cd = s.view(lion).item_cooldown("item_phase_boots");
    assert!(
        (3950.ms()..=4150.ms()).contains(&cd),
        "Phase Boots CD with Octarine+Feverish+Arcane expected ~4.08s, got {cd:?}"
    );
}
