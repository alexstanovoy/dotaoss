//! E2E tests for Consumables, Bottle, Town Portal Scroll, Ally-Use, Blood Grenade,
//! Mango/Stick regen, Trees/Quelling/Tango, Treads, Phase, Blink, and cross-item regressions.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use std::time::Duration;

use dotaoss_core::{NeutralKind, rules};
use dotaoss_proto::{
    AbilityId, Attribute, ControlKind, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ItemSlot, Order, RejectReason, RulePreset, RuneKind, StatusFlags, Target, Team,
    UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Interval, Rounding, Seat, SeatHandle, TestServer,
    UnitHandle, arena_east, arena_offset, item, offset,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

fn ally_arena() -> (TestServer, [SeatHandle; 3]) {
    TestServer::arena([
        Seat::rad(HeroId::SVEN),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
        Seat::rad(HeroId::LINA).offset(0, 120),
    ])
    .build()
}

fn empty_bottle(s: &mut TestServer, hero: SeatHandle) {
    for i in 0..3 {
        if i > 0 {
            s.advance(600.ms());
        }
        s.hero(hero).use_item(ItemId::BOTTLE).until_cast();
    }
    assert_eq!(s.view(hero).item_charges(ItemId::BOTTLE), 0);
}

// =============================================================================
// 1. Mango, Stick & Consumable Regen
// =============================================================================

#[test]
fn mango_regen_scaling_inactive_slots_and_consumption() {
    let (mut s, [hero, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            Seat::rad(HeroId::SVEN).gold(5000),
            Seat::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.hero(hero).at(ARENA_WEST);
    s.advance(3.2.s());
    let base_regen = s.view(hero).hp_regen;
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero)
        .at(home)
        .buy(ItemId::MANGO)
        .buy(ItemId::MANGO)
        .at(ARENA_WEST);
    s.advance(3.2.s());

    // Each Mango supplies 0.4 HP/s, truncated once per frame.
    let per_charge = Fixed::from_ratio(4, 10 * 30).mul_ratio(30, 1);
    assert_eq!(s.view(hero).hp_regen - base_regen, per_charge + per_charge);

    s.hero(hero).set_pools(100, 10);
    let mp0 = s.view(hero).mana;
    s.hero(hero).use_item(ItemId::MANGO).until_cast();
    assert!(s.view(hero).mana >= mp0 + 99);
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 1);
    assert_eq!(s.view(hero).hp_regen - base_regen, per_charge);
    s.hero(hero).use_item(ItemId::MANGO).until_cast();
    assert!(!s.view(hero).has_item(ItemId::MANGO));
    assert_eq!(s.view(hero).hp_regen, base_regen);

    // Backpack, muted, stash, and out-of-bounds slots give 0 regen and reject use.
    s.hero(hero).item(ItemId::MANGO).backpack(ItemId::MANGO, 0);
    assert_eq!(s.view(hero).hp_regen, base_regen);
    let bp_slot = s.view(hero).slot_of(ItemId::MANGO).unwrap();
    s.hero(hero)
        .try_order(Order::Use {
            slot: bp_slot,
            target: Target::None,
        })
        .expect_any_rejected();
    assert_eq!(ItemSlot::new(99), None);
    s.advance(5.2.s());
    s.hero(hero).unbackpack(ItemId::MANGO, 0);
    assert!(s.view(hero).item_mute(ItemId::MANGO) > 4.s());
    assert_eq!(s.view(hero).hp_regen, base_regen);

    s.hero(hero).buy(ItemId::MANGO);
    let st_slot = s.player(hero).stash_slot_of(ItemId::MANGO).unwrap();
    s.hero(hero)
        .try_order(Order::Use {
            slot: st_slot,
            target: Target::None,
        })
        .expect_any_rejected();
}

#[test]
fn magic_stick_spends_all_charges_and_stays_in_bag() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::MAGIC_STICK)
            .pools(50, 50),
        Seat::dire(HeroId::LINA)
            .east(750)
            .learn(AbilityId::DRAGON_SLAVE, 1),
    ])
    .wtf(true)
    .build();
    s.hero(foe).hold();
    for _ in 0..2 {
        s.hero(foe)
            .cast_on(AbilityId::DRAGON_SLAVE, arena_east(950))
            .until_cast();
    }
    s.hero(foe).hold();
    assert_eq!(s.view(hero).item_charges(ItemId::MAGIC_STICK), 2);
    s.hero(hero).set_pools(50, 50);
    let (hp0, mp0) = (s.view(hero).hp, s.view(hero).mana);
    s.hero(hero).use_item(ItemId::MAGIC_STICK).until_cast();
    assert!(s.view(hero).has_item(ItemId::MAGIC_STICK));
    assert_eq!(s.view(hero).item_charges(ItemId::MAGIC_STICK), 0);
    assert!(s.view(hero).hp >= hp0 + 25 && s.view(hero).mana >= mp0 + 25);
}

// =============================================================================
// 2. Ally-Use (Wards, Shared Tango, Salve half, Clarity full, Mango, Aether Lens)
// =============================================================================

#[test]
fn ward_dispenser_ally_transfer_enemy_reject_and_full_bag_drop() {
    let (mut s, [hero, foe, ally]) = ally_arena();
    let ally_pos = s.view(ally).pos;
    s.hero(hero)
        .items(&[ItemId::OBSERVER_WARD, ItemId::SENTRY_WARD]);
    assert!(s.view(hero).has_item("item_ward_dispenser"));

    s.hero(hero).use_item_on("item_ward_dispenser", ally);
    s.wait_for_item(ally, ItemId::OBSERVER_WARD, 2.s());
    s.hero(hero)
        .item(ItemId::OBSERVER_WARD)
        .switch_ward("item_ward_dispenser")
        .use_item_on("item_ward_dispenser", ally);
    s.wait_for_item(ally, "item_ward_dispenser", 2.s());
    s.hero(hero)
        .try_use_item_on(ItemId::OBSERVER_WARD, foe)
        .expect_any_rejected();

    // Full ally bag leaves transferred ward at ally's feet.
    s.hero(ally)
        .drop_item("item_ward_dispenser", offset(ally_pos, 0, 60));
    s.wait_for_loot(ally, "item_ward_dispenser", 1.s());
    for _ in 0..9 {
        s.hero(ally).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(s.view(ally).items.iter().flatten().count(), 9);
    s.hero(hero).use_item_on(ItemId::OBSERVER_WARD, ally);
    s.wait_for_loot(hero, ItemId::OBSERVER_WARD, 2.s());
    assert!(
        s.view_of(hero)
            .loot_of(ItemId::OBSERVER_WARD)
            .unwrap()
            .pos
            .within(ally_pos, Fixed::from_int(120))
    );
}

#[test]
fn shared_tango_expiry_non_stacking_and_ally_salve_vs_clarity_rates() {
    let (mut s, [hero, _, ally]) = ally_arena();
    s.hero(hero)
        .item(ItemId::TANGO)
        .use_item_on(ItemId::TANGO, ally);
    s.wait_for_item(ally, ItemId::TANGO_SHARED, 2.s());
    assert!(
        !s.view(ally)
            .try_item(ItemId::TANGO_SHARED)
            .unwrap()
            .expires_in
            .unwrap()
            .is_zero()
    );
    s.hero(hero).use_item_on(ItemId::TANGO, ally);
    s.wait_until(2.s(), "ally receives second shared Tango", |s| {
        s.view(ally).count_item(ItemId::TANGO_SHARED) == 2
    });
    let drop_pos = offset(s.view(ally).pos, 40, 0);
    s.hero(ally).drop_item(ItemId::TANGO_SHARED, drop_pos);
    s.wait_for_loot(ally, ItemId::TANGO_SHARED, 1.s());
    s.advance(41.s());
    assert!(!s.view(ally).has_item(ItemId::TANGO_SHARED));
    assert!(s.view_of(ally).loot_of(ItemId::TANGO_SHARED).is_none());

    // Salve heals ally at half rate (15/s vs 30/s), while Clarity gives full 6/s to both.
    s.hero(hero)
        .items(&[ItemId::HEALING_SALVE, ItemId::HEALING_SALVE])
        .item("item_clarity")
        .item("item_clarity")
        .set_pools(40, 40);
    s.hero(ally).set_pools(40, 40);
    let (h_h0, a_h0, h_m0, a_m0) = (
        s.view(hero).hp_regen,
        s.view(ally).hp_regen,
        s.view(hero).mana_regen,
        s.view(ally).mana_regen,
    );
    s.hero(hero)
        .use_item_on(ItemId::HEALING_SALVE, hero)
        .until_cast();
    s.hero(hero)
        .use_item_on(ItemId::HEALING_SALVE, ally)
        .until_cast();
    s.hero(hero).use_item_on("item_clarity", hero).until_cast();
    s.hero(hero).use_item_on("item_clarity", ally).until_cast();
    // Drinks round up each frame so a full drink pays at least its advertised total.
    Interval::regen(&s, Fixed::from_int(30), Rounding::Ceil)
        .assert_contains(s.view(hero).hp_regen - h_h0, "Salve");
    Interval::regen(&s, Fixed::from_int(15), Rounding::Ceil)
        .assert_contains(s.view(ally).hp_regen - a_h0, "shared Salve");
    let clarity = Interval::regen(&s, Fixed::from_int(6), Rounding::Ceil);
    clarity.assert_contains(s.view(hero).mana_regen - h_m0, "Clarity");
    clarity.assert_contains(s.view(ally).mana_regen - a_m0, "shared Clarity");
}

#[test]
fn ally_mango_walk_in_and_aether_lens_salve_cast_range() {
    let (mut s, [hero, _, ally]) = ally_arena();
    s.hero(hero).item(ItemId::MANGO);
    s.hero(ally).at(arena_east(600)).set_pools(100, 10);
    let mp0 = s.view(ally).mana;
    s.hero(hero).use_item_on(ItemId::MANGO, ally).until_cast();
    assert!(s.view(hero).pos.x > ARENA_WEST.x + Fixed::from_int(80));
    assert!(s.view(ally).mana >= mp0 + 95);

    let (mut s2, [h2, _, a2]) = ally_arena();
    s2.hero(h2)
        .item(ItemId::HEALING_SALVE)
        .item("item_aether_lens");
    s2.hero(a2).at(arena_east(400)).set_pools(40, 100);
    let start = s2.view(h2).pos;
    s2.hero(h2)
        .use_item_on(ItemId::HEALING_SALVE, a2)
        .until_cast();
    assert_eq!(s2.view(h2).pos, start);
}

// =============================================================================
// 3. Bottle (Drinks, Break, Ally 350u, Fountain/Linger Refill, Stored Runes)
// =============================================================================

#[test]
fn bottle_buy_drink_cooldown_refresh_break_ally_350_fountain_and_courier() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            Seat::rad(HeroId::SVEN).gold(5000),
            Seat::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .learn(AbilityId::DRAGON_SLAVE, 1),
            Seat::rad(HeroId::LINA).east(200),
        ])
        .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy(ItemId::BOTTLE);
    // Bottle costs 675; passive income pays at most one gold in the tick the purchase takes.
    assert!((674..=675).contains(&(g0 - s.player(hero).gold())));
    assert_eq!(s.view(hero).item_charges(ItemId::BOTTLE), 3);

    s.hero(hero).at(ARENA_WEST);
    s.advance(3.2.s());
    s.hero(hero).set_pools(30, 10);
    let (hp0, mp0, bh, bm) = (
        s.view(hero).hp,
        s.view(hero).mana,
        s.view(hero).hp_regen,
        s.view(hero).mana_regen,
    );
    s.hero(hero).use_item(ItemId::BOTTLE).until_cast();
    assert_eq!(s.view(hero).item_charges(ItemId::BOTTLE), 2);
    assert!((400.ms()..=600.ms()).contains(&s.view(hero).item_cooldown(ItemId::BOTTLE)));
    s.expect_effect(hero, EffectId::BOTTLE_REGENERATION);
    s.advance(3.s());
    // Independent whole-pool snapshots bracket the gain including base regeneration.
    Interval::whole_units(
        "Bottle 110 HP + 3 s regen",
        Fixed::from_int(110) + bh.mul_ratio(3, 1),
    )
    .assert_contains(s.view(hero).hp - hp0, "Bottle health");
    Interval::whole_units(
        "Bottle 60 MP + 3 s regen",
        Fixed::from_int(60) + bm.mul_ratio(3, 1),
    )
    .assert_contains(s.view(hero).mana - mp0, "Bottle mana");

    // Enemy hero spell breaks drink; neutral creep does not.
    s.hero(hero)
        .set_pools(40, 20)
        .use_item(ItemId::BOTTLE)
        .until_cast();
    let kobold = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, arena_east(70));
    s.unit(kobold).attack(hero).until_hit();
    s.expect_effect(hero, EffectId::BOTTLE_REGENERATION);
    s.hero(foe)
        .at(arena_east(300))
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_hit();
    s.hero(foe).hold();
    s.expect_no_effect(hero, EffectId::BOTTLE_REGENERATION);

    // Ally within 350u fed Bottle; empty Bottle stays in bag.
    s.hero(ally).set_pools(40, 20);
    s.hero(hero).use_item_on(ItemId::BOTTLE, ally).until_cast();
    s.expect_effect(ally, EffectId::BOTTLE_REGENERATION);
    assert!(s.view(hero).has_item(ItemId::BOTTLE));
    assert_eq!(s.view(hero).item_charges(ItemId::BOTTLE), 0);

    // Courier does not refill Bottle; fountain refills while inside it, not during aura linger outside.
    let hpos = s.view(hero).pos;
    s.unit(cour).at(offset(hpos, -60, 0));
    s.hero(hero).put_item(ItemId::BOTTLE, cour);
    s.wait_until(3.s(), "courier holds empty Bottle", |s| {
        s.unit_view(cour).has_item(ItemId::BOTTLE)
    });
    s.unit(cour).at(home);
    s.advance(2.s());
    assert_eq!(s.unit_view(cour).item_charges(ItemId::BOTTLE), 0);
    s.hero(hero).at(home);
    s.unit(cour).put_item(ItemId::BOTTLE, hero);
    s.wait_for_item(hero, ItemId::BOTTLE, 2.s());
    s.wait_until(3.s(), "hero refills Bottle in fountain", |s| {
        s.view(hero).item_charges(ItemId::BOTTLE) == 3
    });
    s.hero(hero)
        .at(ARENA_WEST)
        .use_item(ItemId::BOTTLE)
        .until_cast();
    assert_eq!(s.view(hero).item_charges(ItemId::BOTTLE), 2);
    s.advance(2.5.s());
    assert_eq!(s.view(hero).item_charges(ItemId::BOTTLE), 2);
}

#[test]
fn bottle_stored_rune_redaction_lock_second_rune_and_release() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::BOTTLE),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    empty_bottle(&mut s, hero);

    let rune = s.spawn_rune_visible(hero, RuneKind::AmplifyDamage, ARENA_WEST);
    let rpos = rune.pos;
    s.hero(hero).at(offset(rpos, -50, 0)).take(rune.id);
    s.wait_until(3.s(), "Bottle stores DD rune", |s| {
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .is_some_and(|v| v.rune.is_some())
    });
    let own = s.view(hero).try_item(ItemId::BOTTLE).unwrap();
    let seen = s
        .view_of(foe)
        .seat_hero(hero)
        .unwrap()
        .try_item(ItemId::BOTTLE)
        .unwrap();
    assert_eq!(own.rune, Some(RuneKind::AmplifyDamage));
    assert!(own.own.and_then(|o| o.rune_left).is_some());
    assert_eq!(
        (seen.rune, seen.own.and_then(|o| o.rune_left)),
        (Some(RuneKind::AmplifyDamage), None)
    );

    // Bottle holding a rune cannot be dropped or backpacked.
    let bslot = s.view(hero).slot_of(ItemId::BOTTLE).unwrap();
    s.hero(hero)
        .try_order(Order::Put {
            slot: bslot,
            target: dotaoss_proto::PutTarget::Pos(rpos),
        })
        .expect_any_rejected();
    s.hero(hero)
        .try_order(Order::Swap {
            from: bslot,
            to: ItemSlot::of::<6>(),
        })
        .expect_any_rejected();

    // Second rune activates immediately without overwriting stored rune.
    let hrune = s.spawn_rune_visible(hero, RuneKind::Haste, rpos);
    s.hero(hero).at(offset(hrune.pos, -50, 0)).take(hrune.id);
    s.wait_for_effect(hero, EffectId::RUNE_HASTE, 3.s());
    assert_eq!(
        s.view(hero).try_item(ItemId::BOTTLE).unwrap().rune,
        Some(RuneKind::AmplifyDamage)
    );

    // Using empty Bottle releases stored DD rune and refills to 3 charges.
    s.wait_for_item_ready(hero, ItemId::BOTTLE, 2.s());
    s.hero(hero).use_item(ItemId::BOTTLE).until_cast();
    s.expect_effect(hero, EffectId::RUNE_AMPLIFY_DAMAGE);
    assert!(
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .unwrap()
            .rune
            .is_none()
    );
    assert_eq!(s.view(hero).item_charges(ItemId::BOTTLE), 3);
}

#[test]
fn bottle_water_rune_refill_90s_auto_activate_and_inactive_bottle_rules() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::BOTTLE),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    empty_bottle(&mut s, hero);

    let wrune = s.spawn_rune_visible(hero, RuneKind::Water, ARENA_WEST);
    let rpos = wrune.pos;
    s.hero(hero).at(offset(rpos, -50, 0)).take(wrune.id);
    s.wait_until(3.s(), "Water rune stored or fills 2 charges", |s| {
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .is_some_and(|v| v.rune.is_some() || v.charges == Some(2))
    });
    if s.view(hero)
        .try_item(ItemId::BOTTLE)
        .unwrap()
        .rune
        .is_some()
    {
        s.wait_for_item_ready(hero, ItemId::BOTTLE, 2.s());
        s.hero(hero).use_item(ItemId::BOTTLE).until_cast();
    }
    assert_eq!(s.view(hero).item_charges(ItemId::BOTTLE), 2);

    // Stored Arcane rune auto-activates after 90s.
    let arune = s.spawn_rune_visible(hero, RuneKind::Arcane, rpos);
    s.hero(hero).at(offset(arune.pos, -50, 0)).take(arune.id);
    s.wait_until(3.s(), "Arcane rune stored", |s| {
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .is_some_and(|v| v.rune.is_some())
    });
    s.advance(91.s());
    assert!(
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .unwrap()
            .rune
            .is_none()
    );
    assert!(s.view(hero).cast_rates().is_some());

    // Backpacked or muted Bottle activates runes immediately instead of storing.
    s.hero(hero).backpack(ItemId::BOTTLE, 0);
    let srune = s.spawn_rune_visible(hero, RuneKind::Shield, rpos);
    s.hero(hero).at(offset(srune.pos, -50, 0)).take(srune.id);
    s.wait_for_effect(hero, EffectId::RUNE_SHIELD, 3.s());
    assert!(
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .unwrap()
            .rune
            .is_none()
    );

    s.advance(5.2.s());
    s.hero(hero).unbackpack(ItemId::BOTTLE, 0);
    assert!(s.view(hero).item_mute(ItemId::BOTTLE) > 4.s());
    let hrune = s.spawn_rune_visible(hero, RuneKind::Haste, rpos);
    s.hero(hero).at(offset(hrune.pos, -50, 0)).take(hrune.id);
    s.wait_for_effect(hero, EffectId::RUNE_HASTE, 3.s());
    assert!(
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .unwrap()
            .rune
            .is_none()
    );
}

#[test]
fn bottle_bounty_rune_gold_and_dead_hero_loses_expired_rune() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::BOTTLE),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .fixed_respawn(100.s())
    .build();
    let brune = s.spawn_rune_visible(hero, RuneKind::Bounty, ARENA_WEST);
    s.hero(hero).at(offset(brune.pos, -50, 0)).take(brune.id);
    s.wait_until(3.s(), "Bounty rune stored", |s| {
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .is_some_and(|v| v.rune.is_some())
    });
    let rel0 = s.player(hero).reliable_gold();
    s.wait_for_item_ready(hero, ItemId::BOTTLE, 2.s());
    s.hero(hero).use_item(ItemId::BOTTLE).until_cast();
    assert!(s.player(hero).reliable_gold() > rel0);

    let dd = s.spawn_rune_visible(hero, RuneKind::AmplifyDamage, ARENA_WEST);
    s.hero(hero).at(offset(dd.pos, -50, 0)).take(dd.id);
    s.wait_until(3.s(), "DD rune stored", |s| {
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .is_some_and(|v| v.rune.is_some())
    });
    s.hero(foe).destroy(hero);
    s.wait_for_death(hero, 1.s());
    s.advance(92.s());
    s.hero(hero).respawn();
    s.wait_for_respawn(hero, 1.s());
    assert!(
        s.view(hero)
            .try_item(ItemId::BOTTLE)
            .unwrap()
            .rune
            .is_none()
    );
}

// =============================================================================
// 4. Town Portal Scroll
// =============================================================================

#[test]
fn town_portal_start_charge_channel_queue_and_interrupts() {
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 1);
    assert!(s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL) > 9.s());
    s.start_game();
    assert!(s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL) > 8.s());
    s.advance(10.5.s());
    assert_eq!(
        s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL),
        Duration::ZERO
    );

    // Free scroll spent before paid scroll; unsellable while free scroll sits in stack.
    s.hero(hero).set_gold(5000).buy(ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 2);
    assert_eq!(
        s.view(hero).town_portal.as_ref().unwrap().sell_price(),
        None
    );

    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero)
        .try_use_item(ItemId::TOWN_PORTAL_SCROLL)
        .expect_any_rejected();
    s.hero(hero)
        .at(ARENA_WEST)
        .item("item_phase_boots")
        .item(ItemId::BLINK_DAGGER);
    let dire_tower = s
        .view_of(hero)
        .building_of(Team::Dire, UnitKind::Tower)
        .unwrap()
        .id;
    s.hero(hero)
        .try_use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_tower)
        .expect_any_rejected();
    s.hero(hero)
        .set_pools(100, 0)
        .try_use_item_on(ItemId::TOWN_PORTAL_SCROLL, home)
        .expect_rejected(RejectReason::NotEnoughMana);

    // Channel spends 75 mana, visible to both sides, survives damage + Phase Boots, runs queued Blink.
    s.hero(hero).refresh();
    let mp0 = s.view(hero).mana;
    let mark = s.checkpoint();
    s.hero(hero).use_item_on(ItemId::TOWN_PORTAL_SCROLL, home);
    s.advance(150.ms());
    assert!(s.view(hero).mana <= mp0 - 70);
    assert!(!s.view_of(hero).teleports.is_empty() && !s.view_of(foe).teleports.is_empty());
    s.hero(foe)
        .at(arena_east(150))
        .damage_on(hero, 50, DamageKind::Magical);
    s.hero(hero).use_item("item_phase_boots");
    assert!(!s.view_of(hero).teleports.is_empty());

    let blink_slot = s.view(hero).slot_of(ItemId::BLINK_DAGGER).unwrap();
    let post_blink = offset(home, 400, 400);
    s.hero(hero).order_queued(Order::Use {
        slot: blink_slot,
        target: Target::Pos(post_blink),
    });
    s.wait_until(4.s(), "TP completes", |s| {
        s.events_for(hero)
            .since(mark)
            .find(|e| matches!(e, EventKind::Teleported { landed: true, .. }))
            .is_some()
    });
    assert!(
        s.events_for(foe)
            .since(mark)
            .find(|e| matches!(e, EventKind::Teleported { landed: true, .. }))
            .is_some()
    );
    s.advance(200.ms());
    s.observe(hero).pos.assert_eq(post_blink);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 1);
    assert!(
        s.view(hero)
            .town_portal
            .as_ref()
            .unwrap()
            .sell_price()
            .is_some()
    );

    // Stop, Stun, and Root interrupt TP (Teleported(landed=false) + CD > 50s).
    for _ in 0..4 {
        s.hero(hero).item(ItemId::TOWN_PORTAL_SCROLL);
    }
    for reason in ["stop", "stun", "root"] {
        s.hero(hero).at(ARENA_WEST).refresh();
        if s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL) == 0 {
            s.hero(hero).item(ItemId::TOWN_PORTAL_SCROLL);
        }
        let m_brk = s.checkpoint();
        s.hero(hero).use_item_on(ItemId::TOWN_PORTAL_SCROLL, home);
        s.advance(150.ms());
        match reason {
            "stop" => {
                s.hero(hero).stop();
            }
            "stun" => {
                s.hero(foe).stun(hero, 1.s());
            }
            _ => {
                s.hero(foe).control(hero, ControlKind::Root, 1.s());
            }
        }
        s.wait_until(1.s(), &format!("{reason} breaks TP"), |s| {
            s.events_for(hero)
                .since(m_brk)
                .find(|e| matches!(e, EventKind::Teleported { landed: false, .. }))
                .is_some()
        });
        assert!(s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL) > 50.s());
        s.advance(1.1.s());
    }
}

#[test]
fn town_portal_is_broken_by_slark_pounce_leash() {
    let (mut s, [hero, slark]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .refresh(),
        Seat::dire(HeroId::SLARK)
            .east(200)
            .level(6)
            .learn(AbilityId::POUNCE, 1),
    ])
    .facing_each_other()
    .build();
    let home = s.fountain_pos(Team::Radiant);
    let m = s.checkpoint();
    s.hero(hero).use_item_on(ItemId::TOWN_PORTAL_SCROLL, home);
    s.advance(150.ms());
    s.hero(slark).cast(AbilityId::POUNCE).until_cast();
    s.wait_until(2.s(), "Pounce Leash breaks TP", |s| {
        s.events_for(hero)
            .since(m)
            .find(|e| matches!(e, EventKind::Teleported { landed: false, .. }))
            .is_some()
    });
}

#[test]
fn town_portal_free_death_scroll_on_enemy_kill_not_neutral() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .fixed_respawn(2.s())
    .build();
    let before = s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    s.hero(foe).destroy(hero);
    s.wait_for_respawn(hero, 4.s());
    assert_eq!(
        s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        before + 1
    );

    let (mut sn, [hn, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .with_spectator()
    .fixed_respawn(2.s())
    .build();
    let (_cent, cpos) = sn.spawn_camp_neutral(hn, NeutralKind::Kobold);
    let tp0 = sn.view(hn).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    sn.hero(hn).at(offset(cpos, -60, 0)).set_pools(1, 0).hold();
    sn.wait_for_death(hn, 15.s());
    sn.wait_for_respawn(hn, 4.s());
    assert_eq!(sn.view(hn).item_charges(ItemId::TOWN_PORTAL_SCROLL), tp0);
}

#[test]
fn town_portal_outpost_landing_reach_and_wisdom_shrine_reject() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    s.advance(10.5.s());
    if let Some(opos) = s
        .view_of(hero)
        .building_of(Team::Radiant, UnitKind::Outpost)
        .map(|u| u.pos)
    {
        s.hero(hero)
            .at(ARENA_WEST)
            .refresh()
            .use_item_on(ItemId::TOWN_PORTAL_SCROLL, offset(opos, 500, 0));
        s.wait_within_timeout(hero, opos, 260, 6.s());
    }
    let shrine_id = s
        .view_of(hero)
        .units()
        .find(|u| u.kind == UnitKind::Shrine)
        .map(|u| u.id);
    if let Some(shrine_id) = shrine_id {
        s.hero(hero)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .refresh()
            .try_use_item_on(ItemId::TOWN_PORTAL_SCROLL, shrine_id)
            .expect_any_rejected();
    }
}

// =============================================================================
// 5. Blood Grenade & Boots/Lace Stacking
// =============================================================================

#[test]
fn blood_grenade_projectile_burst_slow_dot_non_lethal_stock_and_boots_lace_stacking() {
    let (mut s, [hero, _]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    s.hero(hero).item(ItemId::BOOTS);
    let ms_b1 = s.view(hero).move_speed;
    s.hero(hero).item(ItemId::BOOTS);
    assert_eq!(s.view(hero).move_speed, ms_b1);
    s.hero(hero).item(ItemId::WIND_LACE);
    let ms_bl = s.view(hero).move_speed;
    assert!(ms_bl > ms_b1);
    s.hero(hero).item(ItemId::WIND_LACE);
    assert_eq!(s.view(hero).move_speed, ms_bl);

    let (mut s2, [h2, f2]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(5000),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .build();
    let st0 = s2
        .view_of(h2)
        .stock_of(Team::Radiant, ItemId::BLOOD_GRENADE)
        .unwrap();
    assert_eq!((st0.left, dotaoss_core::stock_max(st0.item)), (2, Some(3)));
    let home = s2.fountain_pos(Team::Radiant);
    s2.hero(h2)
        .at(home)
        .buy(ItemId::BLOOD_GRENADE)
        .buy(ItemId::BLOOD_GRENADE);
    assert_eq!(
        s2.view_of(h2)
            .stock_of(Team::Radiant, ItemId::BLOOD_GRENADE)
            .unwrap()
            .left,
        0
    );
    s2.advance(151.s());
    assert_eq!(
        s2.view_of(h2)
            .stock_of(Team::Radiant, ItemId::BLOOD_GRENADE)
            .unwrap()
            .left,
        1
    );

    s2.hero(h2).at(ARENA_WEST).set_pools(1, 100);
    let (f_ms0, target_pos) = (s2.view(f2).move_speed, s2.view(f2).pos);
    let mark = s2.checkpoint();
    s2.hero(h2)
        .use_item_on(ItemId::BLOOD_GRENADE, target_pos)
        .until_effect(f2, EffectId::BLOOD_GRENADE);
    assert!(s2.is_alive(h2) && s2.view(f2).move_speed < f_ms0);
    s2.advance(5.5.s());
    assert_eq!(
        s2.events_for(h2)
            .since(mark)
            .damaged(f2)
            .by_item(ItemId::BLOOD_GRENADE)
            .count(),
        6
    );
    s2.expect_no_effect(f2, EffectId::BLOOD_GRENADE);
}

// =============================================================================
// 6. Trees, Quelling, Tango, Treads, Moon Shard & Cross-Item Regressions
// =============================================================================

#[test]
fn tango_planted_tree_reach_drink_breaks_and_quelling_blade() {
    let (mut s, [hero, foe, _]) = ally_arena();
    // Keep idle acquisition from walking Sven toward Pudge while equipping Tango.
    s.set_seat_no_auto_attack(hero, true);
    let tree_spot = offset(ARENA_WEST, 0, 420);
    s.plant_tree(hero, tree_spot);
    s.hero(hero)
        .at(ARENA_WEST)
        .item(ItemId::TANGO)
        .set_pools(30, 100)
        .use_item_on(ItemId::TANGO, tree_spot)
        .until_cast();
    s.observe(hero).pos.assert_eq(ARENA_WEST);
    s.expect_effect(hero, EffectId::TANGO_HEAL);
    s.set_seat_no_auto_attack(hero, false);

    // Enemy hero attack breaks Salve & disables Blink for 3s, leaving Tango active.
    s.hero(hero)
        .items(&[ItemId::HEALING_SALVE, ItemId::BLINK_DAGGER])
        .use_item_on(ItemId::HEALING_SALVE, hero)
        .until_cast();
    s.expect_effect(hero, EffectId::MENDING);
    s.hero(foe).at(arena_east(90)).attack(hero).until_hit();
    s.expect_effect(hero, EffectId::TANGO_HEAL);
    s.expect_no_effect(hero, EffectId::MENDING);
    assert!(s.view(hero).item_cooldown(ItemId::BLINK_DAGGER) >= 2.5.s());

    // Quelling Blade fells tree within 350u and adds melee damage vs creep.
    let tree2 = offset(ARENA_WEST, 0, 200);
    s.plant_tree(hero, tree2);
    s.hero(hero)
        .item(ItemId::QUELLING_BLADE)
        .use_item_on(ItemId::QUELLING_BLADE, tree2)
        .until_cast();
    assert!(
        s.view_of(hero)
            .planted_trees
            .iter()
            .all(|p| !p.pos.within(tree2, Fixed::from_int(30)))
    );
    let kobold = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, arena_east(-80));
    let dmg_qb = s
        .measure(hero, |s| {
            s.hero(hero).attack(kobold).until_hit();
        })
        .damaged_unit(kobold.id())
        .by_attack()
        .total();
    let hpos = s.view(hero).pos;
    s.hero(hero)
        .drop_item(ItemId::QUELLING_BLADE, offset(hpos, 0, 40));
    s.wait_for_loot(hero, ItemId::QUELLING_BLADE, 1.s());
    let dmg_plain = s
        .measure(hero, |s| {
            s.hero(hero).attack(kobold).until_hit();
        })
        .damaged_unit(kobold.id())
        .by_attack()
        .total();
    assert!(dmg_qb > dmg_plain);
}

#[test]
fn power_treads_attribute_switch_hp_ratio_and_meepo_clone_mode() {
    let (mut s, [meepo, _]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(6)
            .learn(AbilityId::DIVIDED_WE_STAND, 1)
            .item("item_power_treads"),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    let hp_str = s.view(meepo).max_hp;
    assert_eq!(
        s.view(meepo).try_item("item_power_treads").unwrap().mode,
        Some(Attribute::Strength)
    );
    s.hero(meepo).use_item("item_power_treads");
    assert_eq!(
        s.view(meepo).try_item("item_power_treads").unwrap().mode,
        Some(Attribute::Intelligence)
    );
    assert!(s.view(meepo).max_hp < hp_str);

    // Full cycle preserves HP ratio without healing.
    s.hero(meepo).set_pools(50, 50);
    let hp0 = s.view(meepo).hp;
    for _ in 0..3 {
        s.hero(meepo).use_item("item_power_treads");
    }
    assert!(s.view(meepo).hp <= hp0 + 3);

    // Meepo clone keeps its own Treads mode.
    let clone = s.require_unit(meepo, |u| {
        u.hero == Some(HeroId::MEEPO) && u.id != s.view(meepo).id
    });
    s.unit(clone).use_item("item_power_treads");
    let clone_mode = s
        .unit_view(clone)
        .try_item("item_power_treads")
        .unwrap()
        .mode;
    s.advance(200.ms());
    assert_eq!(
        s.unit_view(clone)
            .try_item("item_power_treads")
            .unwrap()
            .mode,
        clone_mode
    );
}

#[test]
fn moon_shard_immediate_consumption_on_self_and_distant_ally() {
    let (mut s, [hero, _, ally]) = ally_arena();
    s.hero(hero).item("item_moon_shard");
    s.hero(ally).at(offset(ARENA_WEST, 0, 2000));
    s.hero(hero)
        .use_item_on("item_moon_shard", ally)
        .until_cast();
    assert!(s.player(ally).upgrades().unwrap().moon_shard);
    assert!(!s.view(hero).has_item("item_moon_shard"));

    s.hero(hero)
        .item("item_moon_shard")
        .use_item_on("item_moon_shard", hero)
        .until_cast();
    assert!(s.player(hero).upgrades().unwrap().moon_shard);
}

#[test]
fn aeon_disk_starts_six_second_initial_cooldown_on_assembly() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let (home, sec) = (
        s.fountain_stand_pos(Team::Radiant),
        s.secret_shop_pos(Team::Radiant),
    );
    s.hero(hero)
        .set_gold(10_000)
        .at(sec)
        .buy("item_vitality_booster")
        .buy("item_energy_booster")
        .at(home)
        .buy(ItemId::AEON_DISK);
    let cd = s.view(hero).item_cooldown(ItemId::AEON_DISK);
    assert!((5.5.s()..=6.1.s()).contains(&cd), "got {cd:?}");
}

#[test]
fn tranquil_boots_break_on_an_attack_of_under_20_damage_and_mage_slayer_cuts_eblade() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items([
            "item_tranquil_boots",
            "item_shivas_guard",
            "item_shivas_guard",
            "item_platemail",
        ]),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).at(ARENA_EAST),
    ])
    .build();
    let before = s.view(hero).hp;
    s.hero(foe).attack(hero).until_hit();
    // The script's `break_threshold` of 20 gates nothing in Dota: whatever lands breaks them.
    assert!(before - s.view(hero).hp < 20);
    assert!(s.view(hero).item_cooldown("item_tranquil_boots") > Duration::ZERO);

    // Mage Slayer (-40% spell amp) weakens Ethereal Blade blast.
    let (mut s2, [caster, victim]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(15)
            .items(["item_ethereal_blade", "item_orchid"]),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(15)
            .item("item_mage_slayer"),
    ])
    .build();
    let eb_clean = s2
        .measure(caster, |s| {
            s.hero(caster)
                .use_item_on("item_ethereal_blade", victim)
                .until_hit();
        })
        .damaged(victim)
        .by_item("item_ethereal_blade")
        .total();
    s2.hero(caster).refresh();
    s2.hero(victim).refresh();
    s2.advance(4.5.s());
    s2.hero(victim).attack(caster).until_hit();
    let eb_cut = s2
        .measure(caster, |s| {
            s.hero(caster)
                .use_item_on("item_ethereal_blade", victim)
                .until_hit();
        })
        .damaged(victim)
        .by_item("item_ethereal_blade")
        .total();
    assert!(eb_cut < eb_clean);
}

#[test]
fn linkens_sphere_absorbs_tidehunter_gush_on_impact() {
    let (mut s, [tide, target]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(6)
            .learn(AbilityId::GUSH, 1),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .build();
    let hp0 = s.view(target).hp;
    s.hero(tide).cast_on(AbilityId::GUSH, target).until_cast();
    s.wait_until(2.s(), "Linken's triggers on Gush impact", |s| {
        s.view(target).item_cooldown(ItemId::LINKENS_SPHERE) > Duration::ZERO
    });
    assert_eq!(s.view(target).hp, hp0);
}

#[test]
fn storm_brewling_cyclone_deals_landing_damage() {
    let (mut s, [brew, foe]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER)
            .level(6)
            .learn(AbilityId::PRIMAL_SPLIT, 1),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    let storm = s.wait_spawn(brew, "Storm Brewling", |u| {
        u.abilities.iter().any(|a| a.id == AbilityId::STORM_CYCLONE)
    });
    let m = s.checkpoint();
    s.unit(storm)
        .cast_on(AbilityId::STORM_CYCLONE, foe)
        .until_cast();
    s.wait_until(7.s(), "Storm Cyclone deals landing damage", |s| {
        s.events_for(brew)
            .since(m)
            .damaged(foe)
            .by_ability(AbilityId::STORM_CYCLONE)
            .positive()
            .any()
    });
}

// =============================================================================
// 7. Targeted Regressions (BoT, TP, Bottle, Mango, Blood Grenade, QB, Stick, Tango)
// =============================================================================

#[test]
fn dying_with_boots_of_travel_does_not_grant_free_tp_scroll() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::TRAVEL_BOOTS),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let tp_before = s.view(axe).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    s.hero(sven).destroy(axe);
    s.wait_for_death(axe, 1.s());
    s.hero(axe).respawn();
    s.wait_for_respawn(axe, 1.s());
    assert_eq!(
        s.view(axe).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        tp_before
    );
}

#[test]
fn boots_of_travel_outpost_tp_channels_4s_without_penalizing_ally_tp() {
    assert_eq!(rules::TELEPORT_MULTI_RADIUS, 1600);
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::TRAVEL_BOOTS).refresh(),
        Seat::rad(HeroId::SVEN)
            .east(-180)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .refresh(),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .build();
    let op_pos = s
        .view_of(axe)
        .building_of(Team::Radiant, UnitKind::Outpost)
        .unwrap()
        .pos;
    s.hero(axe).use_slot_on(ItemSlot::TOWN_PORTAL, op_pos);
    s.advance(3.17.s());
    assert_eq!(s.view(axe).active_item(), Some(ItemSlot::TOWN_PORTAL));
    s.wait_within_timeout(axe, op_pos, 800, 1.5.s());

    // Ally TP Scroll right after BoT avoids +2s multi-TP penalty (6.0s vs 8.0s).
    s.hero(sven).use_slot_on(ItemSlot::TOWN_PORTAL, op_pos);
    s.wait_within_timeout(sven, op_pos, 800, 6.5.s());
}

#[test]
fn center_targeted_tp_lands_closer_to_ancient() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(Vec2::from_ints(12_000, 12_000))
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .refresh(),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let rad_anc = s
        .view_of(axe)
        .building_of(Team::Radiant, UnitKind::Ancient)
        .unwrap()
        .pos;
    let t1_pos = s
        .unit_view(s.nearest_tower(axe, Team::Radiant, Vec2::from_ints(7500, 7500)))
        .pos;
    s.hero(axe).use_slot_on(ItemSlot::TOWN_PORTAL, t1_pos);
    s.wait_within_timeout(axe, t1_pos, 900, 4.5.s());
    assert!(s.view(axe).pos.distance_squared(rad_anc) < t1_pos.distance_squared(rad_anc));
}

#[test]
fn interrupted_tp_scroll_clears_prior_standing_move_order() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).at(arena_offset(0, 0)),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .build();
    s.hero(axe)
        .refresh_hero(true, false)
        .move_to(arena_east(1500));
    s.advance(100.ms());
    s.hero(axe).use_slot_on(ItemSlot::TOWN_PORTAL, Target::None);
    s.advance(350.ms());
    let pos_during = s.view(axe).pos;
    s.hero(axe).stun(axe, 500.ms());
    s.advance(2.s());
    // Stunned while channelling, Axe does not move.
    assert_eq!(s.view(axe).pos, pos_during);
}

#[test]
fn bottle_regeneration_survives_basic_dispel() {
    let (mut s, [axe, oracle]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(11)
            .max_abilities()
            .item(ItemId::BOTTLE)
            .pools(50, 50),
        Seat::dire(HeroId::ORACLE)
            .east(550)
            .level(11)
            .max_abilities()
            .item("item_nullifier"),
    ])
    .passive()
    .build();
    s.hero(axe)
        .use_item(ItemId::BOTTLE)
        .until_effect(axe, EffectId::BOTTLE_REGENERATION);
    s.hero(oracle)
        .use_item_on("item_nullifier", axe)
        .until_cast();
    s.wait_for_effect_from(axe, Inflictor::Item(item("item_nullifier")), 3.s());
    s.expect_effect(axe, EffectId::BOTTLE_REGENERATION);
}

#[test]
fn enchanted_mango_is_usable_at_full_mana_and_ends_a_channel() {
    let (mut s, [cm, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(11)
            .max_abilities()
            .item(ItemId::MANGO),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();
    assert_eq!(s.view(cm).mana, s.view(cm).max_mana);
    s.hero(cm).cast(AbilityId::FREEZING_FIELD).until_cast();
    s.wait_status(cm, StatusFlags::CHANNELLING);
    s.hero(cm).set_pools(100, 100);
    s.expect_status(cm, StatusFlags::CHANNELLING);
    assert_eq!(s.view(cm).mana, s.view(cm).max_mana);

    assert!(s.hero(cm).try_use_item(ItemId::MANGO).is_accepted());
    assert!(!s.view(cm).has_item(ItemId::MANGO));
    s.expect_no_status(cm, StatusFlags::CHANNELLING);
}

#[test]
fn blood_grenade_two_stack_grants_100_bonus_health() {
    let (mut s, [axe, _]) = TestServer::arena_duel(HeroId::AXE, HeroId::LINA);
    let base = s.view(axe).max_hp;
    s.hero(axe)
        .items(&[ItemId::BLOOD_GRENADE, ItemId::BLOOD_GRENADE]);
    assert_eq!(s.view(axe).max_hp - base, 100);
}

#[test]
fn quelling_blade_does_not_add_bonus_damage_on_allied_creep_deny() {
    let measure_deny = |with_qb: bool| -> i32 {
        let mut axe_spec = Seat::rad(HeroId::AXE);
        if with_qb {
            axe_spec = axe_spec.item(ItemId::QUELLING_BLADE);
        }
        let (mut s, [axe, _]) = TestServer::arena([axe_spec, Seat::dire(HeroId::SVEN).east(250)])
            .immortal_heroes(true)
            .build();
        let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(120));
        s.deal_damage(axe, creep, 320, DamageKind::Pure);
        s.hero(axe)
            .attack(creep)
            .until_hit_on(creep)
            .events()
            .damaged(creep)
            .by_attack()
            .amounts()[0]
    };
    assert_eq!(measure_deny(true), measure_deny(false));
}

#[test]
fn magic_stick_is_immediate_and_does_not_cancel_cast_point() {
    let (mut s, [sf, bb]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(AbilityId::REQUIEM, 1)
            .item(ItemId::MAGIC_STICK),
        Seat::dire(HeroId::BRISTLEBACK)
            .east(200)
            .learn(AbilityId::QUILL_SPRAY, 4),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(bb).cast(AbilityId::QUILL_SPRAY).until_cast();
    assert!(s.view(sf).item_charges(ItemId::MAGIC_STICK) >= 1);
    s.hero(sf).set_pools(60, 100).cast(AbilityId::REQUIEM);
    s.wait_until(2.s(), "SF casting Requiem", |s| s.view(sf).is_casting());
    s.hero(sf).use_item(ItemId::MAGIC_STICK);
    assert_eq!(s.view(sf).item_charges(ItemId::MAGIC_STICK), 0);
    assert!(s.view(sf).is_casting());
}

#[test]
fn tango_and_healing_salve_coexist_without_overwriting() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .items([ItemId::TANGO, ItemId::HEALING_SALVE]),
        Seat::dire(HeroId::AXE).at(offset(RIVER, 1200, 0)).level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(11)
    .build();
    let tree = offset(s.view(sven).pos, 100, 0);
    s.plant_tree(sven, tree);
    s.hero(sven).use_item_on(ItemId::TANGO, tree).until_cast();
    let regen_tango = s.view(sven).hp_regen;
    s.hero(sven)
        .use_item_on(ItemId::HEALING_SALVE, sven)
        .until_cast();
    let regen_both = s.view(sven).hp_regen;
    assert!(s.view(sven).has_effect_from(Inflictor::Item(ItemId::TANGO)));
    assert!(
        s.view(sven)
            .has_effect_from(Inflictor::Item(ItemId::HEALING_SALVE))
    );
    assert!(regen_both - regen_tango >= Fixed::from_int(28));
}

#[test]
fn tp_scroll_is_spent_when_a_cancelled_channel_ends() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(11)
            .items([ItemId::TOWN_PORTAL_SCROLL; 2])
            .refresh(),
        Seat::dire(HeroId::SVEN)
            .at(offset(RIVER, 1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(33)
    .build();
    let before = s.view(axe).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    assert!(before >= 2);
    let tower = s.require_unit(axe, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Tower
    });
    let tpos = s.unit_view(tower).pos;
    s.hero(axe)
        .face_toward(tpos)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, tower);
    s.wait_status(axe, StatusFlags::CHANNELLING);
    s.hero(axe).stop();
    s.wait_status_end(axe, StatusFlags::CHANNELLING);
    assert_eq!(
        s.view(axe).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        before - 1
    );
}

/// Dota subtracts Raindrop's block before magic resistance. The inventory block at
/// `crates/dotaoss_server/src/game/systems/hitting.rs:3823` subtracts it from mitigated damage.
#[test]
fn dotaoss_bug_infused_raindrop_blocks_magical_damage_before_resistance() {
    use dotaoss_proto::DamageKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(18)
            .item("item_infused_raindrop")
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(foe).hit(axe, 400, DamageKind::Magical);
    s.advance(33.ms());
    // The damage event rounds (400 - 120) × (1 - 0.3065) up to 195.
    s.observe_damage_since(before, axe).assert_eq(195);
}

/// Live Dota 7.42a (build 7029): Bottle refills while standing inside the fountain, but does NOT
/// refill during the 3 s `modifier_fountain_aura_buff` linger after leaving the fountain.
#[test]
fn bottle_does_not_refill_during_fountain_aura_linger_outside_fountain() {
    use dotaoss_testkit::effect;

    let (mut s, [sven, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10).item("item_bottle"),
        Seat::rad(HeroId::AXE).east(120).level(10),
        Seat::dire(HeroId::LINA).at(ARENA_EAST).level(10),
    ])
    .keep_fountain_linger()
    .passive()
    .build();

    let home = s.fountain_pos(Team::Radiant);
    let fountain_spot = offset(home, 200, 200);
    let ftn_buff = effect("modifier_fountain_aura_buff");

    // Control: inside the fountain, drinking Bottle (3 -> 2) refills back to 3 within 1 s.
    s.hero(sven).at(fountain_spot);
    s.advance(500.ms());
    s.observe(sven).has_effect(ftn_buff).assert_true();
    s.hero(sven).use_item("item_bottle");
    s.advance(1.s());
    s.observe(sven).item("item_bottle").charges.assert_eq(3);

    // Move out of the fountain while `modifier_fountain_aura_buff` still lingers and feed ally Axe
    // so Sven spends 1 charge (3 -> 2) without wearing `modifier_bottle_regeneration`.
    s.hero(sven).at(ARENA_WEST);
    s.advance(100.ms());
    s.observe(sven).has_effect(ftn_buff).assert_true();
    s.hero(sven).use_item_on("item_bottle", ally);
    s.advance(2.s());
    // Still wearing lingering fountain aura 2.1 s after leaving, yet Bottle stays at 2 charges.
    s.observe(sven).has_effect(ftn_buff).assert_true();
    s.observe(sven).item("item_bottle").charges.assert_eq(2);
}

#[test]
fn tp_scroll_always_stacks_into_town_portal_across_all_entry_paths() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::SVEN).gold(10_000),
            Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    let assert_no_tp_in_bag = |s: &TestServer, ctx: &str| {
        let view = s.view(hero);
        assert!(
            view.items
                .iter()
                .flatten()
                .all(|it| it.id != ItemId::TOWN_PORTAL_SCROLL),
            "{ctx}: TP scroll must never land in bag.slots[0..9], found {:?}",
            view.items
        );
    };

    // 1. Repeated shop purchases at fountain merge into town_portal.
    s.hero(hero).at(home);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 1);
    s.hero(hero)
        .buy(ItemId::TOWN_PORTAL_SCROLL)
        .buy(ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 3);
    assert_no_tp_in_bag(&s, "fountain repeated purchases");

    // 2. Stash -> empty Bag(0) swap merges into town_portal instead of placing in bag.slots[0].
    s.hero(hero).at(ARENA_WEST).buy(ItemId::TOWN_PORTAL_SCROLL);
    let stash0 = s
        .player(hero)
        .stash_slot_of(ItemId::TOWN_PORTAL_SCROLL)
        .expect("TP scroll in stash");
    s.hero(hero).at(home).move_item(stash0, ItemSlot::of::<0>());
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 4);
    assert!(s.player(hero).stash_item_ids().is_empty());
    assert_no_tp_in_bag(&s, "stash -> empty bag swap");

    // 3. Stash -> Backpack(6) swap merges into town_portal instead of placing in backpack.
    s.hero(hero).at(ARENA_WEST).buy(ItemId::TOWN_PORTAL_SCROLL);
    let stash0 = s
        .player(hero)
        .stash_slot_of(ItemId::TOWN_PORTAL_SCROLL)
        .expect("TP scroll in stash");
    s.hero(hero).at(home).move_item(stash0, ItemSlot::of::<6>());
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 5);
    assert!(s.player(hero).stash_item_ids().is_empty());
    assert_no_tp_in_bag(&s, "stash -> backpack swap");

    // 4. Stash -> occupied Bag(0) swap merges into town_portal and leaves Bag(0) untouched.
    s.hero(hero).buy(ItemId::IRON_BRANCH);
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<0>()).map(|it| it.id),
        Some(ItemId::IRON_BRANCH)
    );
    s.hero(hero).at(ARENA_WEST).buy(ItemId::TOWN_PORTAL_SCROLL);
    let stash0 = s
        .player(hero)
        .stash_slot_of(ItemId::TOWN_PORTAL_SCROLL)
        .expect("TP scroll in stash");
    s.hero(hero).at(home).move_item(stash0, ItemSlot::of::<0>());
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 6);
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<0>()).map(|it| it.id),
        Some(ItemId::IRON_BRANCH)
    );
    assert!(s.player(hero).stash_item_ids().is_empty());
    assert_no_tp_in_bag(&s, "stash -> occupied bag swap");

    // 5. Bag(0)[Iron Branch] -> Stash(0)[TP] moves Iron Branch to stash and stows TP into town_portal.
    s.hero(hero).at(ARENA_WEST).buy(ItemId::TOWN_PORTAL_SCROLL);
    let stash0 = s
        .player(hero)
        .stash_slot_of(ItemId::TOWN_PORTAL_SCROLL)
        .expect("TP scroll in stash");
    s.hero(hero).at(home).move_item(ItemSlot::of::<0>(), stash0);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 7);
    assert_eq!(s.view(hero).item_in(ItemSlot::of::<0>()), None);
    assert_eq!(s.player(hero).stash_item_ids(), vec![ItemId::IRON_BRANCH]);
    assert_no_tp_in_bag(&s, "bag -> stash(TP) swap");
    s.hero(hero).sell_slot(stash0);

    // 6. Stash -> ItemSlot::TOWN_PORTAL continues to stack cleanly.
    s.hero(hero).at(ARENA_WEST).buy(ItemId::TOWN_PORTAL_SCROLL);
    let stash0 = s
        .player(hero)
        .stash_slot_of(ItemId::TOWN_PORTAL_SCROLL)
        .expect("TP scroll in stash");
    s.hero(hero)
        .at(home)
        .move_item(stash0, ItemSlot::TOWN_PORTAL);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 8);
    assert!(s.player(hero).stash_item_ids().is_empty());
    assert_no_tp_in_bag(&s, "stash -> town_portal swap");

    // 7. Courier delivery from stash stacks into town_portal, never into bag.slots[0..9].
    s.hero(hero)
        .at(ARENA_WEST)
        .buy(ItemId::TOWN_PORTAL_SCROLL)
        .buy(ItemId::TOWN_PORTAL_SCROLL);
    s.unit(cour).at(home);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier picks up stashed TP scrolls", |s| {
        s.unit_view(cour).item_charges(ItemId::TOWN_PORTAL_SCROLL) == 2
    });
    s.unit(cour).at(offset(ARENA_WEST, -80, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_until(4.s(), "courier delivers TP scrolls into town_portal", |s| {
        s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL) == 10
    });
    assert_no_tp_in_bag(&s, "courier delivery");

    // 8. Ground pickup (ejected from stash) stacks into town_portal.
    s.hero(hero).at(ARENA_WEST).buy(ItemId::TOWN_PORTAL_SCROLL);
    let stash0 = s
        .player(hero)
        .stash_slot_of(ItemId::TOWN_PORTAL_SCROLL)
        .expect("TP scroll in stash");
    s.hero(hero).eject_from_stash(stash0);
    let loot_id = s.wait_for_loot(hero, ItemId::TOWN_PORTAL_SCROLL, 1.s());
    s.hero(hero).at(home).take(loot_id);
    s.wait_until(
        2.s(),
        "hero picks up ground TP scroll into town_portal",
        |s| s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL) == 11,
    );
    assert_no_tp_in_bag(&s, "ground pickup");

    // 9. Cheat grant (`-item item_tpscroll`) stacks into town_portal.
    s.hero(hero).item(ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 12);
    assert_no_tp_in_bag(&s, "cheat give_item");
}

/// Kunkka with `item` in his bag beside an allied Spirit Bear at 500 health.
fn beside_a_wounded_bear(item: &str) -> (TestServer, dotaoss_testkit::SeatHandle, UnitHandle) {
    let (mut s, [kunkka, druid, _]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(10).item(item),
        Seat::rad(HeroId::LONE_DRUID).offset(0, 400).level(4),
        Seat::dire(HeroId::LION).east(1400),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(150));
    s.set_hp(bear, 500);
    // Control: unfed, the bear stays where it is.
    s.advance(500.ms());
    s.observe(bear)
        .hp
        .assert_in(Interval::data("half a second of regeneration", 500..=505));
    (s, kunkka, bear)
}

/// The Bottle is used on an allied hero. Live a creep-hero is one: it costs a charge and restores
/// the whole 110.
#[test]
#[ignore = "pv3 RED: a Bottle is refused on an allied creep-hero"]
fn bottle_restores_an_allied_spirit_bear() {
    let (mut s, kunkka, bear) = beside_a_wounded_bear("item_bottle");
    s.hero(kunkka)
        .try_use_item_on("item_bottle", bear)
        .allow_rejected();
    s.advance(3.s());
    s.observe(kunkka).item("item_bottle").charges.assert_eq(2);
    s.observe(bear)
        .hp
        .assert_in(Interval::data("110 and 3.5 s of regeneration", 610..=622));
}

/// A Healing Salve is used at once, without the body: live it is handed to an ally in the middle
/// of a wind-up, and the blow lands when it would have.
#[test]
#[ignore = "pv3 RED: giving a Healing Salve to an ally breaks off the giver's attack"]
fn salve_handed_to_an_ally_does_not_break_off_an_attack() {
    let (mut s, [giver, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(20).item("item_flask"),
        Seat::rad(HeroId::AXE).offset(0, 150),
        Seat::dire(HeroId::AXE).offset(140, 0).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.set_hp(ally, 300);
    let swing = s.checkpoint();
    s.hero(giver).attack(foe);
    s.advance(100.ms());
    s.hero(giver).use_item_on("item_flask", ally);
    s.advance(300.ms());
    // Control: the ally has the salve.
    s.observe(ally).has_effect(EffectId::MENDING).assert_true();
    s.observe_damage_since(swing, foe)
        .by_attack()
        .assert_in(Interval::data("one blow of Sven", 90..=150));
}

/// Live a Healing Salve and a Clarity ordered a tick apart on an ally behind their giver are both
/// used: neither waits for a turn.
#[test]
#[ignore = "pv3 RED: a Healing Salve for an ally is lost to an order of the next tick"]
fn salve_and_clarity_ordered_a_tick_apart_both_reach_an_ally() {
    let (mut s, [giver, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).items(["item_flask", "item_clarity"]),
        Seat::rad(HeroId::SVEN).offset(-150, 0),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.set_hp(ally, 300);
    s.set_mana(ally, 10);
    s.hero(giver).use_item_on("item_flask", ally);
    s.advance(33.ms());
    s.hero(giver).use_item_on("item_clarity", ally);
    s.advance(300.ms());
    // Control: the later of the two was used.
    s.observe(ally).has_effect(EffectId::CLARITY).assert_true();
    s.observe(ally).has_effect(EffectId::MENDING).assert_true();
    s.observe(giver).item("item_flask").has.assert_false();
}
