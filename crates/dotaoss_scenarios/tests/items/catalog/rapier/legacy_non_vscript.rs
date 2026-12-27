//! Non-VScript Secret Shop, unsellable, non-backpackable, non-disassemblable, ownership/drop, and
//! courier rejection coverage for Divine Rapier (`item_rapier`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, item};

#[test]
fn rapier_secret_shop_5600_unsellable_no_backpack_ownership_drop_and_courier() {
    let (mut s, [owner, enemy, ally]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::dire(HeroId::PUDGE).east(120),
        Seat::rad(HeroId::SVEN).offset(0, 80),
    ])
    .passive()
    .build();
    s.start_game();
    let secret = s.secret_shop_pos(Team::Radiant);

    // Sacred Relic (3400 Secret) + Demon Edge (2200 Secret) = 5600 auto-combines into Rapier.
    s.hero(owner).at(secret);
    s.set_unreliable_gold(owner, 6000);
    let g0 = s.player(owner).gold();
    s.hero(owner).buy("item_relic").buy("item_demon_edge");
    assert_eq!(g0 - s.player(owner).gold(), 5600);
    assert!(s.view(owner).has_item("item_rapier"));

    // Cannot sell, cannot disassemble (even immediately), cannot move into backpack.
    let slot = s.view(owner).item_slot(item("item_rapier"));
    s.hero(owner)
        .try_order(Order::Sell { slot })
        .expect_rejected(RejectReason::Unsellable);
    s.hero(owner)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    s.hero(owner)
        .try_order(Order::Swap {
            from: slot,
            to: ItemSlot::of::<6>(),
        })
        .expect_rejected(RejectReason::ItemRestricted);

    // Move to arena, die -> drops Rapier; courier cannot pick it up; ally picks up muted
    // (Original Rapier); enemy picks up Free Rapier (+350 dmg).
    s.hero(owner).at(ARENA_WEST);
    s.hero(enemy).destroy(owner);
    s.wait_for_death(owner, 1.s());
    let loot = s.wait_for_loot(ally, "item_rapier", 1.s());

    let cour = s.courier_unit(ally);
    s.unit(cour).at(ARENA_WEST);
    s.unit(cour)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(loot),
        })
        .expect_rejected(RejectReason::WrongTargetKind);

    let ally_dmg0 = s.view(ally).attack_damage;
    s.hero(ally).take(loot);
    s.wait_for_item(ally, "item_rapier", 2.s());
    assert_eq!(s.view(ally).attack_damage, ally_dmg0);

    // Kill ally -> enemy picks up Rapier -> Free Rapier grants +350 damage!
    s.hero(enemy).destroy(ally);
    s.wait_for_death(ally, 1.s());
    let loot2 = s.wait_for_loot(enemy, "item_rapier", 1.s());
    let enemy_dmg0 = s.view(enemy).attack_damage;
    s.hero(enemy).take(loot2);
    s.wait_for_item(enemy, "item_rapier", 2.s());
    assert_eq!(s.view(enemy).attack_damage, enemy_dmg0 + 350);
}

#[test]
fn stateful_items_project_rapier_level_treads_mode_dispenser_bottle_and_satchel_active() {
    use dotaoss_proto::{Attribute, RuneKind};

    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(ARENA_WEST)
            .item("item_rapier")
            .item("item_power_treads")
            .item("item_ward_observer")
            .item("item_ward_sentry")
            .item("item_bottle")
            .neutral(
                1,
                "item_stonefeather_satchel",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Divine Rapier projects physical (level 1) vs spell (level 2) mode via ItemView.level.
    assert_eq!(s.view(hero).item("item_rapier").level, 1);
    s.hero(hero).use_item("item_rapier").until_cast();
    assert_eq!(s.view(hero).item("item_rapier").level, 2);

    // 2. Power Treads cycles Strength -> Intelligence -> Agility via ItemView.mode.
    assert_eq!(
        s.view(hero).item("item_power_treads").mode,
        Some(Attribute::Strength)
    );
    s.hero(hero).use_item("item_power_treads").until_cast();
    assert_eq!(
        s.view(hero).item("item_power_treads").mode,
        Some(Attribute::Intelligence)
    );

    // 3. Ward Dispenser exposes counts and active ward kind via ItemView.dispenser.
    let disp0 = s
        .view(hero)
        .item("item_ward_dispenser")
        .dispenser
        .expect("Ward Dispenser view");
    assert_eq!(
        (disp0.observers, disp0.sentries, disp0.sentry_active),
        (1, 1, false)
    );
    s.hero(hero).switch_ward("item_ward_dispenser");
    s.advance(100.ms());
    let disp1 = s
        .view(hero)
        .item("item_ward_dispenser")
        .dispenser
        .expect("Ward Dispenser view");
    assert!(disp1.sentry_active);

    // 4. Bottle projects charges and stored rune via ItemView.charges / ItemView.rune.
    assert_eq!(s.view(hero).item("item_bottle").charges, Some(3));
    let rune_pos = dotaoss_core::map_of(dotaoss_core::DOTA_ID).rune_spots[0].at;
    s.hero(hero)
        .at(rune_pos + dotaoss_proto::Vec2::from_ints(-100, 0));
    let rune = s.spawn_rune_at(hero, RuneKind::Haste, rune_pos);
    s.hero(hero).take(rune);
    s.wait_until(2.s(), "Bottle stores Haste rune", |s| {
        s.view(hero)
            .item("item_bottle")
            .rune
            .is_some_and(|r| r.kind == RuneKind::Haste)
    });

    // 5. Stonefeather Satchel projects Feathers (true) -> Rocks (false) via NeutralEquipmentView.active.
    assert!(
        s.view(hero)
            .neutral
            .expect("equipped Stonefeather Satchel")
            .active()
    );
    s.hero(hero).use_neutral().until_cast();
    assert!(
        !s.view(hero)
            .neutral
            .expect("equipped Stonefeather Satchel")
            .active()
    );
}
