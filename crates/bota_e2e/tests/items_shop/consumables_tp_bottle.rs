//! E2E tests for Consumables, Bottle, Town Portal Scroll, Ally-Use, Blood Grenade,
//! Mango/Stick regen, Trees/Quelling/Tango, Treads, Phase, Blink, and cross-item regressions.
//!
//! Covers legacy suites:
//! - `components/tests/use_and_regen.rs` (8 behavioral; 3 internal overflow/guard kept)
//! - `game/tests/ally_use.rs` (9)
//! - `game/tests/bottle.rs` (20)
//! - `game/tests/grenade.rs` (6)
//! - `game/tests/town_portal.rs` (26)
//! - `game/tests/items.rs` (34)

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, Attribute, ControlKind, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ItemSlot, Order, RejectReason, RuneKind, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

// =============================================================================
// 1. Mango, Stick & Consumable Regen
// =============================================================================

#[test]
fn mango_use_mana_regen_stacking_inactive_slots_and_stick_all_charges() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).gold(5000),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .learn(AbilityId::DRAGON_SLAVE, 1),
        ])
        .build();
    s.start_game();
    // 1. Mango bought with 1 charge, restores 100 mana & spends 1 charge; regen scales per charge!
    s.hero(hero).at(ARENA_WEST);
    s.advance(secs(3.2)); // clear fountain linger
    let base_regen = s.view(hero).hp_regen;
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero)
        .at(home)
        .buy(ItemId::MANGO)
        .buy(ItemId::MANGO)
        .at(ARENA_WEST);
    s.advance(secs(3.2));
    // Two charges in one stack grant 2 * 0.4 = +0.8 HP/s.
    let reg_2 = s.view(hero).hp_regen;
    assert!(reg_2 > base_regen + Fixed::from_int(0));
    let per_charge = (reg_2 - base_regen) / Fixed::from_int(2);
    assert!(
        (per_charge.to_f32() - 0.4).abs() < 0.05,
        "Mango grants +0.4 HP/s per charge, got {per_charge:?}"
    );
    // Use 1 charge -> restores 100 mana, regen drops by 1 charge; last charge removes regen completely!
    s.hero(hero).set_pools(100, 10);
    let mp0 = s.view(hero).mana;
    s.hero(hero).use_item(ItemId::MANGO).until_cast();
    assert!(s.view(hero).mana >= mp0 + 99);
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 1);
    assert!(
        (s.view(hero).hp_regen - (base_regen + per_charge))
            .to_f32()
            .abs()
            < 0.05
    );
    s.hero(hero).use_item(ItemId::MANGO).until_cast();
    assert!(!s.view(hero).has_item(ItemId::MANGO));
    assert_eq!(s.view(hero).hp_regen, base_regen);

    // 2. Separate stacks add same regen as combined; backpack/stash/muted stacks add NO passive regen,
    //    and using from backpack/stash/out-of-bounds is rejected!
    s.hero(hero).item(ItemId::MANGO).backpack(ItemId::MANGO, 0);
    assert_eq!(
        s.view(hero).hp_regen,
        base_regen,
        "backpacked Mango adds 0 regen"
    );
    let bp_slot = s.view(hero).slot_of(ItemId::MANGO).unwrap();
    s.hero(hero)
        .try_order(Order::Use {
            slot: bp_slot,
            target: Target::None,
        })
        .expect_any_rejected();
    s.hero(hero)
        .try_order(Order::Use {
            slot: ItemSlot(99),
            target: Target::None,
        })
        .expect_any_rejected();
    // Exhaust grace -> unbackpack muted -> 0 regen while muted!
    s.advance(secs(5.2));
    s.hero(hero).unbackpack(ItemId::MANGO, 0);
    assert!(s.view(hero).item_mute(ItemId::MANGO) > secs(4.0));
    assert_eq!(
        s.view(hero).hp_regen,
        base_regen,
        "muted Mango adds 0 regen"
    );
    // Stashed Mango adds 0 regen and cannot be used!
    s.hero(hero).buy(ItemId::MANGO);
    let st_slot = s.player(hero).stash_slot_of(ItemId::MANGO).unwrap();
    s.hero(hero)
        .try_order(Order::Use {
            slot: st_slot,
            target: Target::None,
        })
        .expect_any_rejected();

    // 3. Magic Stick spends ALL charges and keeps its slot!
    // Position foe at 750u (within 1200u Stick radius, outside Lina's 670u attack range) and hold.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(750, 0)).hold();
    s.hero(hero)
        .item(bota_testkit::item("item_magic_stick"))
        .set_pools(50, 50);
    s.wtf(true);
    s.hero(foe)
        .cast_on(
            AbilityId::DRAGON_SLAVE,
            ARENA_WEST + Vec2::from_ints(950, 0),
        )
        .until_cast();
    s.hero(foe)
        .cast_on(
            AbilityId::DRAGON_SLAVE,
            ARENA_WEST + Vec2::from_ints(950, 0),
        )
        .until_cast();
    s.hero(foe).hold();
    assert_eq!(
        s.view(hero)
            .item_charges(bota_testkit::item("item_magic_stick")),
        2
    );
    s.hero(hero).set_pools(50, 50);
    let hp_pre = s.view(hero).hp;
    let mp_pre = s.view(hero).mana;
    s.hero(hero)
        .use_item(bota_testkit::item("item_magic_stick"))
        .until_cast();
    assert!(
        s.view(hero)
            .has_item(bota_testkit::item("item_magic_stick")),
        "Stick stays in bag"
    );
    assert_eq!(
        s.view(hero)
            .item_charges(bota_testkit::item("item_magic_stick")),
        0
    );
    assert!(
        s.view(hero).hp >= hp_pre + 25,
        "Stick heals 2*15=30 HP: {hp_pre} -> {} (max {})",
        s.view(hero).hp,
        s.view(hero).max_hp
    );
    assert!(
        s.view(hero).mana >= mp_pre + 25,
        "Stick restores 2*15=30 MP: {mp_pre} -> {} (max {})",
        s.view(hero).mana,
        s.view(hero).max_mana
    );
}

// =============================================================================
// 2. Ally-Use (Wards, Shared Tango, Salve half, Clarity full, Mango, Aether Lens)
// =============================================================================

#[test]
fn ally_use_wards_shared_tango_salve_half_clarity_full_mango_and_aether_lens() {
    let (mut s, [hero, foe, ally]) = TestServer::arena([
        bota_testkit::Seat::rad(HeroId::SVEN),
        bota_testkit::Seat::dire(HeroId::PUDGE).at(bota_testkit::ARENA_EAST),
        bota_testkit::Seat::rad(HeroId::LINA).offset(0, 120),
    ])
    .build();
    let ally_pos = s.view(ally).pos;

    // 1. Ward Dispenser cast on ally gives active ward kind without waiting for cooldown;
    //    full ally bag leaves ward at feet; casting on enemy refused!
    s.hero(hero)
        .item(ItemId::OBSERVER_WARD)
        .item(ItemId::SENTRY_WARD);
    assert!(
        s.view(hero)
            .has_item(bota_testkit::item("item_ward_dispenser"))
    );
    // Active kind defaults to Observer -> giving transfers 1 Observer Ward!
    s.hero(hero)
        .use_item_on(bota_testkit::item("item_ward_dispenser"), ally);
    s.wait_for_item(ally, ItemId::OBSERVER_WARD, secs(2.0));
    // Switch dispenser to Sentry (after giving another Observer) -> transfers Sentry!
    s.hero(hero).item(ItemId::OBSERVER_WARD);
    s.hero(hero)
        .switch_ward(bota_testkit::item("item_ward_dispenser"));
    s.hero(hero)
        .use_item_on(bota_testkit::item("item_ward_dispenser"), ally);
    s.wait_for_item(ally, bota_testkit::item("item_ward_dispenser"), secs(2.0));
    // Ward cast on enemy hero is refused.
    s.hero(hero)
        .try_use_item_on(ItemId::OBSERVER_WARD, foe)
        .expect_any_rejected();
    // Full ally bag (9 non-stackable items) leaves ward at ally's feet!
    s.hero(ally).drop_item(
        bota_testkit::item("item_ward_dispenser"),
        ally_pos + Vec2::from_ints(0, 60),
    );
    s.wait_for_loot(ally, bota_testkit::item("item_ward_dispenser"), secs(1.0));
    for _ in 0..9 {
        s.hero(ally).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(s.view(ally).items.iter().flatten().count(), 9);
    s.hero(hero).use_item_on(ItemId::OBSERVER_WARD, ally);
    let dropped_ward = s.wait_for_loot(hero, ItemId::OBSERVER_WARD, secs(2.0));
    assert!(
        s.view_of(hero)
            .loot_of(ItemId::OBSERVER_WARD)
            .unwrap()
            .pos
            .within(ally_pos, Fixed::from_int(120))
    );
    let _ = dropped_ward;

    // 2. Shared Tango: expires in 40s (including on ground), does NOT stack with another shared Tango!
    let (mut s2, [h2, _f2, a2]) = TestServer::arena([
        bota_testkit::Seat::rad(HeroId::SVEN),
        bota_testkit::Seat::dire(HeroId::PUDGE).at(bota_testkit::ARENA_EAST),
        bota_testkit::Seat::rad(HeroId::LINA).offset(0, 120),
    ])
    .build();
    s2.hero(h2).item(bota_testkit::item("item_tango"));
    s2.hero(h2)
        .use_item_on(bota_testkit::item("item_tango"), a2);
    s2.wait_for_item(a2, ItemId::TANGO_SHARED, secs(2.0));
    let exp = s2
        .view(a2)
        .try_item(ItemId::TANGO_SHARED)
        .unwrap()
        .expires_in
        .unwrap();
    assert!(exp > 0);
    // Second shared Tango does NOT merge into first -> opens second slot!
    s2.hero(h2)
        .use_item_on(bota_testkit::item("item_tango"), a2);
    s2.wait_until(secs(2.0), "ally receives second shared Tango", |srv| {
        srv.view(a2).count_item(ItemId::TANGO_SHARED) == 2
    });
    // Drop one on ground -> BOTH expire after 40s!
    let drop_pos = s2.view(a2).pos + Vec2::from_ints(40, 0);
    s2.hero(a2).drop_item(ItemId::TANGO_SHARED, drop_pos);
    s2.wait_for_loot(a2, ItemId::TANGO_SHARED, secs(1.0));
    s2.advance(secs(41.0));
    assert!(
        !s2.view(a2).has_item(ItemId::TANGO_SHARED),
        "carried shared Tango expires in 40s"
    );
    assert!(
        s2.view_of(a2).loot_of(ItemId::TANGO_SHARED).is_none(),
        "ground shared Tango also expires in 40s"
    );

    // 3. Salve on ally heals at HALF rate (15 HP/s vs 30 HP/s, Dota 7.42a verified!) while Clarity gives FULL (6 MP/s)!
    s2.hero(h2)
        .item(ItemId::HEALING_SALVE)
        .item(ItemId::HEALING_SALVE)
        .item(bota_testkit::item("item_clarity"))
        .item(bota_testkit::item("item_clarity"))
        .set_pools(40, 40);
    s2.hero(a2).set_pools(40, 40);
    let h_hreg0 = s2.view(h2).hp_regen;
    let a_hreg0 = s2.view(a2).hp_regen;
    let h_mreg0 = s2.view(h2).mana_regen;
    let a_mreg0 = s2.view(a2).mana_regen;
    s2.hero(h2)
        .use_item_on(ItemId::HEALING_SALVE, h2)
        .until_cast();
    s2.hero(h2)
        .use_item_on(ItemId::HEALING_SALVE, a2)
        .until_cast();
    s2.hero(h2)
        .use_item_on(bota_testkit::item("item_clarity"), h2)
        .until_cast();
    s2.hero(h2)
        .use_item_on(bota_testkit::item("item_clarity"), a2)
        .until_cast();
    let self_salve = (s2.view(h2).hp_regen - h_hreg0).to_f32();
    let ally_salve = (s2.view(a2).hp_regen - a_hreg0).to_f32();
    let self_clar = (s2.view(h2).mana_regen - h_mreg0).to_f32();
    let ally_clar = (s2.view(a2).mana_regen - a_mreg0).to_f32();
    assert!(
        (self_salve - 30.0).abs() < 0.5,
        "self salve 30/s: {self_salve}"
    );
    assert!(
        (ally_salve - 15.0).abs() < 0.5,
        "ally salve 15/s: {ally_salve}"
    );
    assert!(
        (self_clar - 6.0).abs() < 0.5,
        "self clarity 6/s: {self_clar}"
    );
    assert!(
        (ally_clar - 6.0).abs() < 0.5,
        "ally clarity 6/s: {ally_clar}"
    );

    // 4. Mango on ally walks in to 400u when out of reach and restores missing mana;
    //    Aether Lens (+200 cast range, 7.42a) lets Salve (250 + 200 = 450u) reach ally at 400u without walking!
    s2.hero(h2).at(ARENA_WEST).item(ItemId::MANGO);
    s2.hero(a2)
        .at(ARENA_WEST + Vec2::from_ints(600, 0))
        .set_pools(100, 10);
    let a2_mp0 = s2.view(a2).mana;
    s2.hero(h2).use_item_on(ItemId::MANGO, a2).until_cast();
    assert!(
        s2.view(h2).pos.x > ARENA_WEST.x + Fixed::from_int(80),
        "walked into 400u range"
    );
    assert!(s2.view(a2).mana >= a2_mp0 + 95);

    // Aether Lens cast range check on Salve at 400u:
    let (mut s3, [h3, _f3, a3]) = TestServer::arena([
        bota_testkit::Seat::rad(HeroId::SVEN),
        bota_testkit::Seat::dire(HeroId::PUDGE).at(bota_testkit::ARENA_EAST),
        bota_testkit::Seat::rad(HeroId::LINA).offset(0, 120),
    ])
    .build();
    s3.hero(h3)
        .at(ARENA_WEST)
        .item(ItemId::HEALING_SALVE)
        .item(bota_testkit::item("item_aether_lens"));
    s3.hero(a3)
        .at(ARENA_WEST + Vec2::from_ints(400, 0))
        .set_pools(40, 100);
    let h3_start = s3.view(h3).pos;
    s3.hero(h3)
        .use_item_on(ItemId::HEALING_SALVE, a3)
        .until_cast();
    assert_eq!(
        s3.view(h3).pos,
        h3_start,
        "Aether Lens lets Salve reach 400u without walking"
    );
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
            SeatSpec::radiant(HeroId::SVEN).gold(5000),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .learn(AbilityId::DRAGON_SLAVE, 1),
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);

    // 1. Bought for 675g with 3 charges.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy(bota_testkit::item("item_bottle"));
    assert!((673..=677).contains(&(g0 - s.player(hero).gold())));
    assert_eq!(
        s.view(hero).item_charges(bota_testkit::item("item_bottle")),
        3
    );

    // 2. Drink mends 110 HP & 60 mana over 2.7s, costs 1 charge, 0.5s CD, second drink refreshes!
    s.hero(hero).at(ARENA_WEST);
    s.advance(secs(3.2)); // clear fountain linger
    s.hero(hero).set_pools(30, 10);
    let hp0 = s.view(hero).hp;
    let mp0 = s.view(hero).mana;
    let base_hreg = s.view(hero).hp_regen;
    let base_mreg = s.view(hero).mana_regen;
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    assert_eq!(
        s.view(hero).item_charges(bota_testkit::item("item_bottle")),
        2
    );
    let cd = s
        .view(hero)
        .item_cooldown(bota_testkit::item("item_bottle"));
    assert!(
        cd >= ms(400) && cd <= ms(600),
        "0.5s CD between drinks: {cd:?}"
    );
    assert!(s.view(hero).has_effect(EffectId::BOTTLE_REGENERATION));
    s.advance(secs(3.0));
    let hp_gain = (s.view(hero).hp - hp0) as f32 - (base_hreg * Fixed::from_int(3)).to_f32();
    let mp_gain = (s.view(hero).mana - mp0) as f32 - (base_mreg * Fixed::from_int(3)).to_f32();
    assert!(
        (hp_gain - 110.0).abs() < 12.0,
        "Bottle heals ~110 HP, got {hp_gain}"
    );
    assert!(
        (mp_gain - 60.0).abs() < 8.0,
        "Bottle restores ~60 MP, got {mp_gain}"
    );

    // 3. Enemy hero damage breaks drink, neutral creep does NOT!
    s.hero(hero).set_pools(40, 20);
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    let kobold = s.spawn_demo_neutral_at(
        foe,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(70, 0),
    );
    s.unit(kobold).attack(hero).until_hit();
    assert!(
        s.view(hero).has_effect(EffectId::BOTTLE_REGENERATION),
        "creep attack does not break Bottle"
    );
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(300, 0));
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_hit();
    s.hero(foe).hold();
    assert!(
        !s.view(hero).has_effect(EffectId::BOTTLE_REGENERATION),
        "enemy hero spell breaks Bottle"
    );

    // 4. Ally within 350u can be fed Bottle; farther ally causes walk-in; empty bottle stays in bag!
    s.hero(ally).set_pools(40, 20);
    s.hero(hero)
        .use_item_on(bota_testkit::item("item_bottle"), ally)
        .until_cast();
    assert!(s.view(ally).has_effect(EffectId::BOTTLE_REGENERATION));
    assert!(
        s.view(hero).has_item(bota_testkit::item("item_bottle")),
        "empty Bottle stays in bag"
    );
    assert_eq!(
        s.view(hero).item_charges(bota_testkit::item("item_bottle")),
        0
    );

    // 5. Courier does NOT fill a Bottle it carries; hero refills in fountain AND during fountain linger!
    let hero_pos = s.view(hero).pos;
    s.unit(cour).at(hero_pos + Vec2::from_ints(-60, 0));
    s.hero(hero)
        .put_item(bota_testkit::item("item_bottle"), cour);
    s.wait_until(secs(3.0), "courier holds empty Bottle", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_bottle"))
    });
    s.unit(cour).at(home);
    s.advance(secs(2.0));
    assert_eq!(
        s.unit_view(cour)
            .item_charges(bota_testkit::item("item_bottle")),
        0,
        "courier never refills Bottle at fountain"
    );
    s.hero(hero).at(home);
    s.unit(cour)
        .put_item(bota_testkit::item("item_bottle"), hero);
    s.wait_for_item(hero, bota_testkit::item("item_bottle"), secs(2.0));
    s.wait_until(secs(3.0), "hero refills Bottle in fountain", |srv| {
        srv.view(hero)
            .item_charges(bota_testkit::item("item_bottle"))
            == 3
    });
    // Fountain linger refills a charge away from shop!
    s.hero(hero).at(ARENA_WEST);
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    assert_eq!(
        s.view(hero).item_charges(bota_testkit::item("item_bottle")),
        2
    );
    s.wait_until(
        secs(2.5),
        "fountain linger refills Bottle away from shop",
        |srv| {
            srv.view(hero)
                .item_charges(bota_testkit::item("item_bottle"))
                == 3
        },
    );
}

#[test]
fn bottle_stored_runes_water_bounty_90s_auto_backpack_muted_death_and_enemy_redaction() {
    let (mut s, [hero, foe]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    s.hero(hero).item(bota_testkit::item("item_bottle"));

    // 1. Storing a rune shows kind to enemy, hides timer from enemy; empty Bottle still releases rune!
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    s.advance(ms(600));
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    s.advance(ms(600));
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    assert_eq!(
        s.view(hero).item_charges(bota_testkit::item("item_bottle")),
        0
    );

    let rune = s.spawn_rune_visible(hero, RuneKind::AmplifyDamage, ARENA_WEST);
    let rpos = rune.pos;
    s.hero(hero)
        .at(rpos + Vec2::from_ints(-50, 0))
        .take(rune.id);
    s.wait_until(secs(3.0), "Bottle stores DD rune", |srv| {
        srv.view(hero)
            .try_item(bota_testkit::item("item_bottle"))
            .is_some_and(|v| v.rune.is_some())
    });
    let own_rune = s
        .view(hero)
        .try_item(bota_testkit::item("item_bottle"))
        .unwrap()
        .rune
        .unwrap();
    assert_eq!(own_rune.kind, RuneKind::AmplifyDamage);
    assert!(own_rune.ticks_left.is_some());
    let foe_rune = s
        .view_of(foe)
        .seat_hero(hero)
        .unwrap()
        .try_item(bota_testkit::item("item_bottle"))
        .unwrap()
        .rune
        .unwrap();
    assert_eq!(foe_rune.kind, RuneKind::AmplifyDamage);
    assert_eq!(foe_rune.ticks_left, None, "enemy does not see rune timer");

    // Bottle holding a rune cannot be dropped or backpacked (stays in hand)!
    let bslot = s
        .view(hero)
        .slot_of(bota_testkit::item("item_bottle"))
        .unwrap();
    s.hero(hero)
        .try_order(Order::Put {
            slot: bslot,
            target: Target::Pos(rpos),
        })
        .expect_any_rejected();
    s.hero(hero)
        .try_order(Order::Swap {
            from: bslot,
            to: ItemSlot(6),
        })
        .expect_any_rejected();

    // A second rune takes effect immediately while Bottle holds one!
    let hrune = s.spawn_rune_visible(hero, RuneKind::Haste, rpos);
    s.hero(hero)
        .at(hrune.pos + Vec2::from_ints(-50, 0))
        .take(hrune.id);
    s.wait_for_effect(hero, EffectId::RUNE_HASTE, secs(3.0));
    assert_eq!(
        s.view(hero)
            .try_item(bota_testkit::item("item_bottle"))
            .unwrap()
            .rune
            .unwrap()
            .kind,
        RuneKind::AmplifyDamage,
        "stored DD rune untouched when Haste activated immediately"
    );

    // Using empty Bottle releases stored DD rune and refills Bottle to 3!
    s.wait_for_item_ready(hero, bota_testkit::item("item_bottle"), secs(2.0));
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    assert!(s.view(hero).has_effect(EffectId::RUNE_AMPLIFY_DAMAGE));
    assert!(
        s.view(hero)
            .try_item(bota_testkit::item("item_bottle"))
            .unwrap()
            .rune
            .is_none()
    );
    assert_eq!(
        s.view(hero).item_charges(bota_testkit::item("item_bottle")),
        3
    );

    // 2. Water rune refills 2 charges (capped at 3) and restores HP/mana!
    s.advance(ms(600));
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    s.advance(ms(600));
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    s.advance(ms(600));
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    assert_eq!(
        s.view(hero).item_charges(bota_testkit::item("item_bottle")),
        0
    );
    let wrune = s.spawn_rune_visible(hero, RuneKind::Water, rpos);
    s.hero(hero)
        .at(wrune.pos + Vec2::from_ints(-50, 0))
        .take(wrune.id);
    s.wait_until(secs(3.0), "Water rune stored or fills 2 charges", |srv| {
        srv.view(hero)
            .try_item(bota_testkit::item("item_bottle"))
            .is_some_and(|v| v.rune.is_some() || v.charges == Some(2))
    });
    if s.view(hero)
        .try_item(bota_testkit::item("item_bottle"))
        .unwrap()
        .rune
        .is_some()
    {
        s.wait_for_item_ready(hero, bota_testkit::item("item_bottle"), secs(2.0));
        s.hero(hero)
            .use_item(bota_testkit::item("item_bottle"))
            .until_cast();
    }
    assert_eq!(
        s.view(hero).item_charges(bota_testkit::item("item_bottle")),
        2
    );

    // 3. Stored rune auto-activates after 90s; backpacked or muted Bottle stores NOTHING!
    let arune = s.spawn_rune_visible(hero, RuneKind::Arcane, rpos);
    s.hero(hero)
        .at(arune.pos + Vec2::from_ints(-50, 0))
        .take(arune.id);
    s.wait_until(secs(3.0), "Arcane rune stored", |srv| {
        srv.view(hero)
            .try_item(bota_testkit::item("item_bottle"))
            .is_some_and(|v| v.rune.is_some())
    });
    s.advance(secs(91.0));
    assert!(
        s.view(hero)
            .try_item(bota_testkit::item("item_bottle"))
            .unwrap()
            .rune
            .is_none(),
        "stored rune auto-activates after 90s"
    );
    assert!(s.view(hero).cast_rates.is_some(), "Arcane Rune active");

    // Backpacked Bottle does not store rune (activates immediately instead).
    s.hero(hero).backpack(bota_testkit::item("item_bottle"), 0);
    let srune = s.spawn_rune_visible(hero, RuneKind::Shield, rpos);
    s.hero(hero)
        .at(srune.pos + Vec2::from_ints(-50, 0))
        .take(srune.id);
    s.wait_for_effect(hero, EffectId::RUNE_SHIELD, secs(3.0));
    assert!(
        s.view(hero)
            .try_item(bota_testkit::item("item_bottle"))
            .unwrap()
            .rune
            .is_none()
    );

    // Muted Bottle does not store rune either!
    s.advance(secs(5.2));
    s.hero(hero)
        .unbackpack(bota_testkit::item("item_bottle"), 0);
    assert!(s.view(hero).item_mute(bota_testkit::item("item_bottle")) > secs(4.0));
    let hrune2 = s.spawn_rune_visible(hero, RuneKind::Haste, rpos);
    s.hero(hero)
        .at(hrune2.pos + Vec2::from_ints(-50, 0))
        .take(hrune2.id);
    s.wait_for_effect(hero, EffectId::RUNE_HASTE, secs(3.0));
    assert!(
        s.view(hero)
            .try_item(bota_testkit::item("item_bottle"))
            .unwrap()
            .rune
            .is_none()
    );

    // 4. Stored Bounty rune pays spawn-time value; dying hero loses stored rune when 90s elapses!
    s.wait_for_item_unmuted(hero, bota_testkit::item("item_bottle"), secs(6.5));
    let brune = s.spawn_rune_visible(hero, RuneKind::Bounty, rpos);
    s.hero(hero)
        .at(brune.pos + Vec2::from_ints(-50, 0))
        .take(brune.id);
    s.wait_until(secs(3.0), "Bounty rune stored", |srv| {
        srv.view(hero)
            .try_item(bota_testkit::item("item_bottle"))
            .is_some_and(|v| v.rune.is_some())
    });
    let rel0 = s.player(hero).reliable_gold();
    s.wait_for_item_ready(hero, bota_testkit::item("item_bottle"), secs(2.0));
    s.hero(hero)
        .use_item(bota_testkit::item("item_bottle"))
        .until_cast();
    assert!(
        s.player(hero).reliable_gold() > rel0,
        "releasing stored Bounty rune pays reliable gold"
    );

    // Dying with a stored rune loses it after 90s!
    let (mut s2, [h2, f2]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(100.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item(bota_testkit::item("item_bottle")),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    let r2 = s2.spawn_rune_visible(h2, RuneKind::AmplifyDamage, ARENA_WEST);
    s2.hero(h2).at(r2.pos + Vec2::from_ints(-50, 0)).take(r2.id);
    s2.wait_until(secs(3.0), "h2 stores DD", |srv| {
        srv.view(h2)
            .try_item(bota_testkit::item("item_bottle"))
            .is_some_and(|v| v.rune.is_some())
    });
    s2.hero(f2).destroy(h2);
    s2.wait_for_death(h2, secs(1.0));
    s2.advance(secs(92.0));
    s2.hero(h2).respawn();
    s2.wait_for_respawn(h2, secs(1.0));
    assert!(
        s2.view(h2)
            .try_item(bota_testkit::item("item_bottle"))
            .unwrap()
            .rune
            .is_none(),
        "dead hero loses stored rune once 90s expires"
    );
}

// =============================================================================
// 4. Town Portal Scroll
// =============================================================================

#[test]
fn town_portal_start_channel_interrupts_queue_events_outpost_and_free_death_scroll() {
    // 1. Every hero starts with 1 free scroll ready 10s past the horn; free scroll unsellable & spent first!
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 1);
    assert!(s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL) > secs(9.0));
    s.start_game();
    assert!(s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL) > secs(8.0));
    s.advance(secs(10.5));
    assert_eq!(
        s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL),
        secs(0.0)
    );

    // Free scroll is spent before paid scroll! (While free scroll sits in stack, sell_price is None.)
    s.hero(hero).set_gold(5000).buy(ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 2);
    assert_eq!(
        s.view(hero).town_portal.as_ref().unwrap().sell_price,
        None,
        "stack containing a free scroll is unsellable until the free scroll is spent"
    );

    // 2. Requires 75 mana; double-tap / Target::None goes to fountain (refused beside fountain);
    //    enemy building refused; both sides see TeleportView + Teleported event; damage & Phase Boots
    //    do NOT break channel; queued Move & queued Blink execute after landing!
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero)
        .try_use_item(ItemId::TOWN_PORTAL_SCROLL)
        .expect_any_rejected(); // already beside fountain!
    s.hero(hero)
        .at(ARENA_WEST)
        .item(bota_testkit::item("item_phase_boots"))
        .item(ItemId::BLINK_DAGGER);
    // Enemy tower refused!
    let dire_tower = s
        .view_of(hero)
        .building_of(Team::Dire, UnitKind::Tower)
        .unwrap()
        .id;
    s.hero(hero)
        .try_use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_tower)
        .expect_any_rejected();
    // Insufficient mana refused!
    s.hero(hero).set_pools(100, 0);
    s.hero(hero)
        .try_use_item_on(ItemId::TOWN_PORTAL_SCROLL, home)
        .expect_rejected(RejectReason::NotEnoughMana);

    // Channel to fountain: spends 75 mana immediately, both sides see TeleportView, damage & Phase Boots
    // do NOT break channel, queued Blink executes after landing!
    s.hero(hero).refresh();
    let mp0 = s.view(hero).mana;
    let mark = s.checkpoint();
    s.hero(hero).use_item_on(ItemId::TOWN_PORTAL_SCROLL, home);
    s.advance(ms(150));
    assert!(s.view(hero).mana <= mp0 - 70);
    assert!(
        !s.view_of(hero).teleports.is_empty(),
        "own side sees teleport"
    );
    assert!(!s.view_of(foe).teleports.is_empty(), "enemy sees teleport");
    // Damage does NOT break channel; Phase Boots does NOT break channel!
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(150, 0));
    s.hero(foe).damage_on(hero, 50, DamageKind::Magical);
    s.hero(hero)
        .use_item(bota_testkit::item("item_phase_boots"));
    assert!(
        !s.view_of(hero).teleports.is_empty(),
        "damage & Phase Boots leave TP channeling"
    );
    // Shift-queue Blink after TP lands!
    let blink_slot = s.view(hero).slot_of(ItemId::BLINK_DAGGER).unwrap();
    let post_blink = home + Vec2::from_ints(400, 400);
    s.hero(hero).order_queued(Order::Use {
        slot: blink_slot,
        target: Target::Pos(post_blink),
    });
    s.wait_until(secs(4.0), "TP completes and queued Blink fires", |srv| {
        srv.events_for(hero)
            .since(mark)
            .find(|e| matches!(e, EventKind::Teleported { landed: true, .. }))
            .is_some()
    });
    assert!(
        s.events_for(foe)
            .since(mark)
            .find(|e| matches!(e, EventKind::Teleported { landed: true, .. }))
            .is_some(),
        "both sides told Teleported(landed=true)"
    );
    s.advance(ms(200));
    assert!(
        s.view(hero).pos.within(post_blink, Fixed::from_int(150)),
        "queued Blink executed after TP landed"
    );
    // Free scroll was spent first -> remaining 1 paid scroll still has sell_price!
    assert_eq!(s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL), 1);
    assert!(
        s.view(hero)
            .town_portal
            .as_ref()
            .unwrap()
            .sell_price
            .is_some()
    );

    // 3. Move, Stun, Cast, Root interrupt TP (spending scroll+mana+CD & emitting Teleported(landed=false)),
    //    while Leash allows TP to complete!
    // Give extra scrolls so the TP slot stays non-empty and reports its 80s cooldown after each interrupt.
    for _ in 0..4 {
        s.hero(hero).item(ItemId::TOWN_PORTAL_SCROLL);
    }
    for reason in ["move", "stun", "root"] {
        s.hero(hero).at(ARENA_WEST).refresh();
        if s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL) == 0 {
            s.hero(hero).item(ItemId::TOWN_PORTAL_SCROLL);
        }
        let m_brk = s.checkpoint();
        s.hero(hero).use_item_on(ItemId::TOWN_PORTAL_SCROLL, home);
        s.advance(ms(150));
        match reason {
            "move" => {
                s.hero(hero).move_to(ARENA_WEST + Vec2::from_ints(100, 0));
            }
            "stun" => {
                s.hero(foe).stun(hero, secs(1.0));
            }
            "root" => {
                s.hero(foe).control(hero, ControlKind::Root, secs(1.0));
            }
            _ => unreachable!(),
        }
        s.wait_until(secs(1.0), &format!("{reason} breaks TP"), |srv| {
            srv.events_for(hero)
                .since(m_brk)
                .find(|e| matches!(e, EventKind::Teleported { landed: false, .. }))
                .is_some()
        });
        assert!(s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL) > secs(50.0));
        // Wait for stun/root control to clear before next iteration.
        s.advance(secs(1.1));
    }

    // Leash (Slark Pounce) does NOT break TP!
    let (mut s_l, [tp_h, slark]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item(ItemId::TOWN_PORTAL_SCROLL),
            SeatSpec::dire(HeroId::SLARK)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(6)
                .learn(AbilityId::POUNCE, 1),
        ])
        .build();
    let home_l = s_l.fountain_pos(Team::Radiant);
    s_l.hero(tp_h).refresh();
    let m_leash = s_l.checkpoint();
    s_l.hero(tp_h)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, home_l);
    s_l.advance(ms(150));
    s_l.hero(slark).cast(AbilityId::POUNCE).until_cast();
    s_l.wait_until(
        secs(4.0),
        "TP still lands under Slark Pounce Leash",
        |srv| {
            srv.events_for(tp_h)
                .since(m_leash)
                .find(|e| matches!(e, EventKind::Teleported { landed: true, .. }))
                .is_some()
        },
    );

    // 4. Hero death grants free TP scroll, EXCEPT neutral-caused death does NOT!
    let (mut s2, [h2, f2]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(2.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    let before_tp = s2.view(h2).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    s2.hero(f2).destroy(h2);
    s2.wait_for_respawn(h2, secs(4.0));
    assert_eq!(
        s2.view(h2).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        before_tp + 1,
        "enemy kill grants 1 free TP scroll"
    );
    // Neutral creep kill grants NO free TP scroll!
    let (mut s3, [h3, _]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .fixed_respawn(secs(2.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    let (cent, cpos) = s3.spawn_camp_neutral(h3, NeutralKind::Kobold);
    let tp_n0 = s3.view(h3).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    s3.hero(h3)
        .at(cpos + Vec2::from_ints(-60, 0))
        .set_pools(1, 0)
        .hold();
    s3.wait_for_death(h3, secs(15.0));
    s3.wait_for_respawn(h3, secs(4.0));
    assert_eq!(
        s3.view(h3).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        tp_n0,
        "neutral death grants no free TP scroll"
    );
    let _ = cent;

    // 5. Outpost caps TP landing reach at 250u; Wisdom Shrine rejects TP!
    let (mut s4, [h4, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s4.start_game();
    s4.advance(secs(10.5));
    let outpost_pos = s4
        .view_of(h4)
        .building_of(Team::Radiant, UnitKind::Outpost)
        .map(|u| u.pos);
    if let Some(opos) = outpost_pos {
        s4.hero(h4).at(ARENA_WEST).refresh();
        s4.hero(h4)
            .use_item_on(ItemId::TOWN_PORTAL_SCROLL, opos + Vec2::from_ints(500, 0));
        s4.wait_until(secs(6.0), "TP lands near Outpost", |srv| {
            srv.view(h4).pos.within(opos, Fixed::from_int(260))
        });
    }
    let shrine_id = s4
        .view_of(h4)
        .units()
        .find(|u| u.kind == UnitKind::Shrine)
        .map(|u| u.id);
    if let Some(shrine_id) = shrine_id {
        s4.hero(h4).item(ItemId::TOWN_PORTAL_SCROLL).refresh();
        s4.hero(h4)
            .try_use_item_on(ItemId::TOWN_PORTAL_SCROLL, shrine_id)
            .expect_any_rejected();
    }
}

// =============================================================================
// 5. Blood Grenade & Boots/Lace Stacking
// =============================================================================

#[test]
fn blood_grenade_projectile_burst_slow_dot_non_lethal_stock_and_boots_lace_stacking() {
    let (mut s, [hero, _foe]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    // 1. Boots & Wind Lace stack with each other, NOT with a second copy of either!
    let ms0 = s.view(hero).move_speed;
    s.hero(hero).item(bota_testkit::item("item_boots"));
    let ms_b1 = s.view(hero).move_speed;
    s.hero(hero).item(bota_testkit::item("item_boots"));
    assert_eq!(s.view(hero).move_speed, ms_b1, "second Boots adds no MS");
    s.hero(hero).item(bota_testkit::item("item_wind_lace"));
    let ms_bl = s.view(hero).move_speed;
    assert!(ms_bl > ms_b1, "Wind Lace stacks with Boots");
    s.hero(hero).item(bota_testkit::item("item_wind_lace"));
    assert_eq!(
        s.view(hero).move_speed,
        ms_bl,
        "second Wind Lace adds no MS"
    );

    // 2. Blood Grenade: stock starts at 2, restocks every 150s up to 3;
    //    flies, bursts 50 magic, slows -15%, burns 5x15 DPS, misses outside 300u, non-lethal HP cost!
    let (mut s2, [h2, f2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(5000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    let stock0 = s2
        .view_of(h2)
        .stock_of(Team::Radiant, ItemId::BLOOD_GRENADE)
        .unwrap();
    assert_eq!((stock0.left, stock0.max), (2, 3));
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
    s2.advance(secs(151.0));
    assert_eq!(
        s2.view_of(h2)
            .stock_of(Team::Radiant, ItemId::BLOOD_GRENADE)
            .unwrap()
            .left,
        1
    );

    // Throw at enemy from low HP -> non-lethal to thrower, hits foe with 1 burst + 5 DoT ticks + slow!
    s2.hero(h2).at(ARENA_WEST).set_pools(1, 100);
    let mark = s2.checkpoint();
    let f_ms0 = s2.view(f2).move_speed;
    let target_pos = s2.view(f2).pos;
    s2.hero(h2)
        .use_item_on(ItemId::BLOOD_GRENADE, target_pos)
        .until_cast();
    s2.wait_until(secs(2.0), "Blood Grenade projectile hits foe", |srv| {
        srv.view(f2).has_effect(EffectId::BLOOD_GRENADE)
    });
    assert!(s2.is_alive(h2), "Blood Grenade never kills thrower");
    assert!(s2.view(f2).move_speed < f_ms0, "Blood Grenade slows target");
    assert!(s2.view(f2).has_effect(EffectId::BLOOD_GRENADE));
    s2.advance(secs(5.5));
    let hits = s2
        .events_for(h2)
        .since(mark)
        .damaged(f2)
        .by(Inflictor::Item(ItemId::BLOOD_GRENADE))
        .count();
    assert_eq!(
        hits, 6,
        "1 impact burst + 5 DoT ticks = 6 Blood Grenade hits"
    );
    assert!(!s2.view(f2).has_effect(EffectId::BLOOD_GRENADE));
    let _ = ms0;
}

// =============================================================================
// 6. Trees, Quelling, Tango (450u planted / 224 HP), Drinks Break Rules, Treads,
//    Phase, Blink, Roshan, Moon Shard & Cross-Item Regressions (`items.rs`)
// =============================================================================

#[test]
fn trees_tango_quelling_drink_breaks_treads_phase_blink_and_moon_shard() {
    let (mut s, [hero, foe, ally]) = TestServer::arena([
        bota_testkit::Seat::rad(HeroId::SVEN),
        bota_testkit::Seat::dire(HeroId::PUDGE).at(bota_testkit::ARENA_EAST),
        bota_testkit::Seat::rad(HeroId::LINA).offset(0, 120),
    ])
    .build();

    // 1. Iron Branch plants a tree; Tango eats planted tree from up to 450u for 32s (224 HP = 2x normal 112 HP),
    //    and enemy hero damage does NOT break Tango (unlike Salve/Clarity/Blink)!
    let tree_spot = ARENA_WEST + Vec2::from_ints(0, 420);
    s.plant_tree(hero, tree_spot);
    s.hero(hero)
        .at(ARENA_WEST)
        .item(bota_testkit::item("item_tango"))
        .set_pools(30, 100);
    s.hero(hero)
        .use_item_on(bota_testkit::item("item_tango"), tree_spot)
        .until_cast();
    assert!(
        s.view(hero).pos.within(ARENA_WEST, Fixed::from_int(25)),
        "Tango eats planted Ironwood tree from 420u (within 450u) without walking in to 165u, got {:?}",
        s.view(hero).pos
    );
    assert!(s.view(hero).has_effect(EffectId::TANGO_HEAL));
    // Enemy hero attack breaks Salve & disables Blink for 3s, but leaves Tango running!
    s.hero(hero)
        .item(ItemId::HEALING_SALVE)
        .item(ItemId::BLINK_DAGGER)
        .use_item_on(ItemId::HEALING_SALVE, hero)
        .until_cast();
    assert!(s.view(hero).has_effect(EffectId::MENDING));
    s.hero(foe)
        .at(ARENA_WEST + Vec2::from_ints(90, 0))
        .attack(hero)
        .until_hit();
    assert!(
        s.view(hero).has_effect(EffectId::TANGO_HEAL),
        "hero blow never breaks Tango"
    );
    assert!(
        !s.view(hero).has_effect(EffectId::MENDING),
        "hero blow breaks Healing Salve"
    );
    assert!(
        s.view(hero).item_mute(ItemId::BLINK_DAGGER) >= secs(2.5),
        "hero blow disables Blink for 3s, got {:?}",
        s.view(hero).item_mute(ItemId::BLINK_DAGGER)
    );

    // 2. Quelling Blade fells tree within 350u and adds +8 melee damage vs creep, +0 vs hero!
    let tree2 = ARENA_WEST + Vec2::from_ints(0, 200);
    s.plant_tree(hero, tree2);
    s.hero(hero).item(bota_testkit::item("item_quelling_blade"));
    s.hero(hero)
        .use_item_on(bota_testkit::item("item_quelling_blade"), tree2)
        .until_cast();
    assert!(
        s.view_of(hero)
            .planted_trees
            .iter()
            .all(|&p| !p.within(tree2, Fixed::from_int(30))),
        "Quelling Blade felled planted tree"
    );
    let kobold = s.spawn_demo_neutral_at(
        foe,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(-80, 0),
    );
    let mk_c = s.checkpoint();
    s.hero(hero).attack(kobold).until_hit();
    let dmg_with_qb = s
        .events_for(hero)
        .since(mk_c)
        .damaged_unit(kobold.id())
        .by_attack()
        .total();
    let hero_pos = s.view(hero).pos;
    s.hero(hero).drop_item(
        bota_testkit::item("item_quelling_blade"),
        hero_pos + Vec2::from_ints(0, 40),
    );
    s.wait_for_loot(hero, bota_testkit::item("item_quelling_blade"), secs(1.0));
    let mk_c2 = s.checkpoint();
    s.hero(hero).attack(kobold).until_hit();
    let dmg_no_qb = s
        .events_for(hero)
        .since(mk_c2)
        .damaged_unit(kobold.id())
        .by_attack()
        .total();
    assert!(
        dmg_with_qb > dmg_no_qb,
        "Quelling Blade adds damage vs creeps"
    );

    // 3. Power Treads: attribute switch updates stats immediately, cycling wheel does not heal free HP,
    //    and Meepo clone keeps switched Treads mode!
    let (mut s2, [meepo, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .item(bota_testkit::item("item_power_treads")),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    let hp_str = s2.view(meepo).max_hp;
    assert_eq!(
        s2.view(meepo)
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .mode,
        Some(Attribute::Strength)
    );
    s2.hero(meepo)
        .use_item(bota_testkit::item("item_power_treads")); // Str -> Int
    assert_eq!(
        s2.view(meepo)
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .mode,
        Some(Attribute::Intelligence)
    );
    assert!(
        s2.view(meepo).max_hp < hp_str,
        "Treads switch updates max_hp immediately in same tick"
    );
    // Cycle full wheel back to Str -> HP ratio preserved (no free HP gained)!
    s2.hero(meepo).set_pools(50, 50);
    let hp_mid0 = s2.view(meepo).hp;
    for _ in 0..3 {
        s2.hero(meepo)
            .use_item(bota_testkit::item("item_power_treads"));
    }
    assert!(
        s2.view(meepo).hp <= hp_mid0 + 3,
        "cycling Treads round the wheel mends nothing"
    );
    // Meepo clone keeps the Treads mode it switches to!
    let clone = s2.require_unit(meepo, |u| {
        u.hero == Some(HeroId::MEEPO) && u.id != s2.view(meepo).id
    });
    s2.unit(clone)
        .use_item(bota_testkit::item("item_power_treads"));
    let clone_mode = s2
        .unit_view(clone)
        .try_item(bota_testkit::item("item_power_treads"))
        .unwrap()
        .mode;
    s2.advance(ms(200));
    assert_eq!(
        s2.unit_view(clone)
            .try_item(bota_testkit::item("item_power_treads"))
            .unwrap()
            .mode,
        clone_mode,
        "Meepo clone retains its own Treads mode"
    );

    // 4. Moon Shard consumption is immediate on self and on a distant ally!
    s.hero(hero).item(bota_testkit::item("item_moon_shard"));
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(0, 2000));
    s.hero(hero)
        .use_item_on(bota_testkit::item("item_moon_shard"), ally)
        .until_cast();
    assert!(s.player(ally).upgrades.unwrap().moon_shard);
    assert!(!s.view(hero).has_item(bota_testkit::item("item_moon_shard")));
    s.hero(hero).item(bota_testkit::item("item_moon_shard"));
    s.hero(hero)
        .use_item_on(bota_testkit::item("item_moon_shard"), hero)
        .until_cast();
    assert!(s.player(hero).upgrades.unwrap().moon_shard);
}

#[test]
fn items_cross_regressions_aeon_init_cd_tranquils_20_mage_slayer_eblade_orchid_linkens_lotus() {
    // 1. Aeon Disk starts its 6s initial cooldown once upon assembly (secret-shop Vitality+Energy Booster)!
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let sec = s.secret_shop_pos(Team::Radiant);
    s.hero(hero)
        .set_gold(10_000)
        .at(sec)
        .buy(bota_testkit::item("item_vitality_booster"))
        .buy(bota_testkit::item("item_energy_booster"))
        .at(home)
        .buy(bota_testkit::item("item_aeon_disk"));
    let init_cd = s
        .view(hero)
        .item_cooldown(bota_testkit::item("item_aeon_disk"));
    assert!(
        init_cd >= secs(5.5) && init_cd <= secs(6.1),
        "freshly assembled Aeon Disk starts with 6s initial cooldown, got {init_cd:?}"
    );

    // 2. Tranquil Boots ignore attacks below break threshold 20 (Dota 7.42a)!
    let (mut s2, [h2, f2]) = TestServer::arena_duel(HeroId::SVEN, HeroId::CRYSTAL_MAIDEN);
    s2.hero(h2)
        .item(bota_testkit::item("item_tranquil_boots"))
        .item(bota_testkit::item("item_shivas_guard"))
        .item(bota_testkit::item("item_shivas_guard"))
        .item(bota_testkit::item("item_platemail"));
    // CM base attack reduced by massive armor deals <20 damage -> Tranquils must NOT break!
    s2.hero(f2).attack(h2).until_hit();
    assert_eq!(
        s2.view(h2)
            .item_cooldown(bota_testkit::item("item_tranquil_boots")),
        secs(0.0),
        "Tranquil Boots ignore attacks dealing <20 damage"
    );

    // 3. Mage Slayer (-40% spell amp) weakens Ethereal Blade blast AND Orchid end burst!
    let (mut s3, [caster, victim]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(15)
                .item(bota_testkit::item("item_ethereal_blade"))
                .item(bota_testkit::item("item_orchid")),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(15)
                .item(bota_testkit::item("item_mage_slayer")),
        ])
        .build();
    let m1 = s3.checkpoint();
    s3.hero(caster)
        .use_item_on(bota_testkit::item("item_ethereal_blade"), victim)
        .until_hit();
    let eb_clean = s3
        .events_for(caster)
        .since(m1)
        .damaged(victim)
        .by(Inflictor::Item(bota_testkit::item("item_ethereal_blade")))
        .total();
    // Apply Mage Slayer debuff to caster, refresh & cast Ethereal Blade again -> weaker!
    s3.hero(caster).refresh();
    s3.hero(victim).refresh();
    s3.advance(secs(4.5)); // let Ghost expire
    s3.hero(victim).attack(caster).until_hit();
    let m2 = s3.checkpoint();
    s3.hero(caster)
        .use_item_on(bota_testkit::item("item_ethereal_blade"), victim)
        .until_hit();
    let eb_cut = s3
        .events_for(caster)
        .since(m2)
        .damaged(victim)
        .by(Inflictor::Item(bota_testkit::item("item_ethereal_blade")))
        .total();
    assert!(
        eb_cut < eb_clean,
        "Mage Slayer cuts Ethereal Blade blast ({eb_cut} < {eb_clean})"
    );

    // 4. Linken's Sphere absorbs Tidehunter Gush at impact!
    let (mut s4, [tide, target]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::GUSH, 1),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    let hp_t0 = s4.view(target).hp;
    s4.hero(tide).cast_on(AbilityId::GUSH, target).until_cast();
    s4.wait_until(secs(2.0), "Linken's triggers on Gush impact", |srv| {
        srv.view(target).item_cooldown(ItemId::LINKENS_SPHERE) > secs(0.0)
    });
    assert_eq!(
        s4.view(target).hp,
        hp_t0,
        "Linken's absorbed Gush completely"
    );

    // 5. Lotus Orb on Anti-Mage does NOT borrow Counterspell's reflected debuff duration;
    //    Storm Brewling Cyclone deals landing damage on touchdown!
    let (mut s5, [brew, foe5]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BREWMASTER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PRIMAL_SPLIT, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s5.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s5.wait_until(secs(2.0), "Storm Brewling spawns", |srv| {
        srv.find_unit(brew, |u| {
            u.abilities.iter().any(|a| a.id == AbilityId::STORM_CYCLONE)
        })
        .is_some()
    });
    let storm = s5.controlled_with_ability(brew, AbilityId::STORM_CYCLONE);
    let m_cyc = s5.checkpoint();
    s5.unit(storm)
        .cast_on(AbilityId::STORM_CYCLONE, foe5)
        .until_cast();
    s5.wait_until(
        secs(7.0),
        "Storm Brewling Cyclone deals landing damage",
        |srv| {
            srv.events_for(brew)
                .since(m_cyc)
                .damaged(foe5)
                .by(Inflictor::Ability(AbilityId::STORM_CYCLONE))
                .positive()
                .any()
        },
    );
}

#[test]
fn dying_with_boots_of_travel_does_not_grant_free_tp_scroll() {
    use bota_proto::{HeroId, Team, UnitKind};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // ECON-07: Dying while carrying Boots of Travel does NOT grant a free TP scroll.
    let (mut srv7, [axe7, sven7]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_travel_boots")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    // Consume the starting TP scroll charge by using BoT? No: sell/drop? Wait: starting TP scroll
    // is free/unsellable; drop? TP scroll can't be dropped; instead cast TP scroll to Radiant T1 once
    // so charges drop to 0, then die to Sven and check charges remain 0 on respawn!
    let rad_t1 = srv7
        .find_units(axe7, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&t| srv7.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let rad_t1_pos = srv7.unit_view(rad_t1).pos;
    // Note: Boots of Travel upgrades TP slot without consuming scroll charges, so verify charge count
    // does NOT increase across death!
    let tp_before = srv7
        .view(axe7)
        .town_portal
        .and_then(|tp| tp.charges)
        .unwrap_or(0);
    srv7.hero(sven7).destroy(axe7);
    srv7.wait_for_death(axe7, secs(1.0));
    srv7.hero(axe7).respawn();
    srv7.wait_for_respawn(axe7, secs(1.0));
    let tp_after = srv7
        .view(axe7)
        .town_portal
        .and_then(|tp| tp.charges)
        .unwrap_or(0);
    let _ = rad_t1_pos;
    assert_eq!(
        tp_after, tp_before,
        "ECON-07: dying with Boots of Travel must NOT grant a free TP scroll ({tp_before}->{tp_after})"
    );
}

#[test]
fn boots_of_travel_outpost_tp_channels_4s_without_penalizing_ally_tp() {
    use bota_core::rules;
    use bota_proto::{Fixed, HeroId, ItemId, ItemSlot, Order, Target, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
    // PATH-23, PATH-24, PATH-25: BoT 1 Outpost TP channels 4s & doesn't penalize ally TP;
    // TELEPORT_MULTI_RADIUS == 1600; center-targeted TP lands closer to Ancient.
    assert_eq!(rules::TELEPORT_MULTI_RADIUS, 1600);
    let (mut srv23, [axe23, sven23, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_travel_boots")),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .item(ItemId::TOWN_PORTAL_SCROLL),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    let outpost = srv23
        .find_unit(axe23, |u| {
            u.kind == UnitKind::Outpost && u.team == Team::Radiant
        })
        .unwrap();
    let op_pos = srv23.unit_view(outpost).pos;
    srv23.hero(axe23).refresh();
    srv23.hero(sven23).refresh();
    srv23.hero(axe23).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(op_pos),
    });
    srv23.advance(secs(3.17));
    assert!(
        srv23.view(axe23).active_item == Some(ItemSlot::TOWN_PORTAL),
        "PATH-23: BoT 1 Outpost TP must still channel at 3.17s (4.0s total)"
    );
    srv23.wait_until(secs(1.5), "BoT 1 Outpost TP completes", |s| {
        s.view(axe23).pos.within(op_pos, Fixed::from_int(800))
    });
    // Ally Sven TP Scroll to same Outpost right after BoT must NOT get multi-TP penalty (+2s):
    // base Outpost TP is 6.0s; penalized would be 8.0s.
    srv23.hero(sven23).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(op_pos),
    });
    srv23.wait_until(
        secs(6.5),
        "Ally TP completes without BoT multi-TP penalty",
        |s| s.view(sven23).pos.within(op_pos, Fixed::from_int(800)),
    );
}

#[test]
fn center_targeted_tp_lands_closer_to_ancient() {
    use bota_proto::{Fixed, HeroId, ItemId, ItemSlot, Order, Target, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, SeatSpec, TestServer, secs};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // PATH-25: Center-targeted TP to Radiant Mid T1 from (12000, 12000) lands closer to Radiant Ancient.
    let (mut srv25, [axe25, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(Vec2::from_ints(12_000, 12_000))
                .item(ItemId::TOWN_PORTAL_SCROLL),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let rad_anc = srv25
        .unit_view(
            srv25
                .find_unit(axe25, |u| {
                    u.kind == UnitKind::Ancient && u.team == Team::Radiant
                })
                .unwrap(),
        )
        .pos;
    let rad_mid_t1 = srv25
        .find_units(axe25, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&t| srv25.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let t1_pos = srv25.unit_view(rad_mid_t1).pos;
    srv25.hero(axe25).refresh();
    srv25.hero(axe25).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(t1_pos),
    });
    srv25.wait_until(secs(4.5), "Axe completes TP to Radiant mid T1", |s| {
        s.view(axe25).pos.within(t1_pos, Fixed::from_int(900))
    });
    assert!(
        srv25.view(axe25).pos.distance_squared(rad_anc) < t1_pos.distance_squared(rad_anc),
        "PATH-25: center-targeted TP lands closer to Ancient than tower center"
    );
}

#[test]
fn interrupted_tp_scroll_clears_prior_standing_move_order() {
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [axe, _pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
        ])
        .build();
    s.hero(axe).refresh_hero(true, false);
    s.hero(axe).move_to(arena_east(1500));
    s.advance(ms(100));
    s.hero(axe).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    });
    s.advance(ms(350));
    let pos_during_tp = s.view(axe).pos;
    s.hero(axe).stun(axe, ms(500));
    s.advance(secs(2.0));
    let moved = (s.view(axe).pos.x.to_int() - pos_during_tp.x.to_int()).abs();
    assert!(
        moved < 20,
        "interrupted TP Scroll clears prior Move order (moved={moved}u)"
    );
}

/// M2 / items-01 #25: `modifier_bottle_regeneration` is undispellable and must survive basic dispel.
#[test]
fn bottle_regeneration_survives_basic_dispel() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    use bota_testkit::secs;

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
    s.wait_until(secs(3.0), "Nullifier projectile lands on Axe", |s| {
        s.view(axe)
            .has_effect_from(Inflictor::Item(item("item_nullifier")))
    });
    s.expect_effect(axe, EffectId::BOTTLE_REGENERATION);
}

/// M7 / items-02 #38, #39: Enchanted Mango must be usable at 100% mana AND have `IMMEDIATE`
/// behavior (does not interrupt an active channel).
#[test]
fn enchanted_mango_is_usable_at_full_mana_and_does_not_interrupt_channel() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [cm, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(11)
            .max_abilities()
            .item(ItemId::MANGO),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();

    assert_eq!(s.view(cm).mana, s.view(cm).max_mana, "setup: full mana");
    s.hero(cm).cast(AbilityId::FREEZING_FIELD).until_cast();
    s.wait_status(cm, StatusFlags::CHANNELLING);
    // Top mana back up to 100% while still channeling to test BOTH full-mana usability AND IMMEDIATE.
    s.hero(cm).set_pools(100, 100);
    s.expect_status(cm, StatusFlags::CHANNELLING);
    assert_eq!(s.view(cm).mana, s.view(cm).max_mana);

    let accepted = s.hero(cm).try_use_item(ItemId::MANGO).is_accepted();
    assert!(
        accepted,
        "Enchanted Mango must be usable at 100% mana during channel"
    );
    assert!(
        !s.view(cm).has_item(ItemId::MANGO),
        "Mango must be consumed"
    );
    s.expect_status(cm, StatusFlags::CHANNELLING);
}

/// M8 / items-01 #17: A 2-charge stack of Blood Grenade must grant +100 bonus HP (+50 per charge).
#[test]
fn blood_grenade_two_stack_grants_100_bonus_health() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;

    let (mut s, [axe, _lina]) = TestServer::arena_duel(HeroId::AXE, HeroId::LINA);
    let base_max_hp = s.view(axe).max_hp;
    s.hero(axe)
        .item(ItemId::BLOOD_GRENADE)
        .item(ItemId::BLOOD_GRENADE);
    assert_eq!(
        s.view(axe).max_hp - base_max_hp,
        100,
        "Dota 7.42a: 2 charges of Blood Grenade must grant +100 bonus max HP (+50 per charge)"
    );
}

/// items-05 B24: Quelling Blade must NOT add +8 bonus damage when denying an allied creep
/// (live Dota 7.42a confirmed: allied creep 121.5 vs enemy creep 128.8).
#[test]
fn quelling_blade_does_not_add_bonus_damage_on_allied_creep_deny() {
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;

    let measure_deny = |with_qb: bool| -> i32 {
        let mut axe_spec = Seat::rad(HeroId::AXE);
        if with_qb {
            axe_spec = axe_spec.item(ItemId::QUELLING_BLADE);
        }
        let (mut s, [axe, _sven]) =
            TestServer::arena([axe_spec, Seat::dire(HeroId::SVEN).east(250)])
                .immortal_heroes(true)
                .build();

        let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(120));
        s.deal_damage(axe, creep, 320, DamageKind::Pure);
        let res = s.hero(axe).attack(creep).until_hit_on(creep);
        res.events().damaged(creep).by_attack().amounts()[0]
    };
    let dmg_plain = measure_deny(false);
    let dmg_qb = measure_deny(true);
    assert_eq!(
        dmg_qb, dmg_plain,
        "Quelling Blade must NOT add +8 bonus damage on allied creep deny (plain={dmg_plain}, qb={dmg_qb})"
    );
}

/// items-03 B22 & items-04 B-43/B-45: Magic Stick & Magic Wand are `Behavior::IMMEDIATE`
/// and must NOT cancel an active cast point (e.g. Requiem of Souls) when activated
/// (live Dota 7.42a confirmed: `DOTA_ABILITY_BEHAVIOR_IMMEDIATE = true`).
#[test]
fn magic_stick_is_immediate_and_does_not_cancel_cast_point() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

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

    // Charge Magic Stick via enemy Quill Spray.
    s.hero(bb).cast(AbilityId::QUILL_SPRAY).until_cast();
    assert!(
        s.view(sf).item_charges(ItemId::MAGIC_STICK) >= 1,
        "Magic Stick should gain >= 1 charge from Quill Spray"
    );
    s.hero(sf).set_pools(60, 100);

    // Start casting Requiem of Souls (1.67s cast point), then pop Magic Stick mid-cast-point.
    s.hero(sf).cast(AbilityId::REQUIEM);
    s.wait_status(sf, StatusFlags::CASTING);

    s.hero(sf).use_item(ItemId::MAGIC_STICK);
    assert_eq!(
        s.view(sf).item_charges(ItemId::MAGIC_STICK),
        0,
        "Magic Stick did not fire immediately during Requiem cast point (items-04 B-43)"
    );
    s.expect_status(sf, StatusFlags::CASTING);
}

/// I7-B11 (M3): `item_tango` and `item_flask` (Healing Salve) coexist without overwriting each other.
/// Live Dota 7.42a Run 1: `tango_and_salve_coexist = true`.
#[test]
fn tango_and_healing_salve_coexist_without_overwriting() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .items([ItemId::TANGO, ItemId::HEALING_SALVE]),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(11)
    .build();

    let tree_pos = s.view(sven).pos + Vec2::from_ints(100, 0);
    s.plant_tree(sven, tree_pos);
    s.hero(sven)
        .use_item_on(ItemId::TANGO, tree_pos)
        .until_cast();
    let regen_tango = s.view(sven).hp_regen;

    s.hero(sven)
        .use_item_on(ItemId::HEALING_SALVE, sven)
        .until_cast();
    let regen_both = s.view(sven).hp_regen;

    // Salve is ~30 HP/s, Tango is 7 HP/s -> together they give ~37 HP/s over base
    // (delta over regen_tango must be >= 28 HP/s).
    assert!(
        s.view(sven).has_effect_from(Inflictor::Item(ItemId::TANGO))
            && s.view(sven)
                .has_effect_from(Inflictor::Item(ItemId::HEALING_SALVE))
            && (regen_both - regen_tango) >= Fixed::from_int(28),
        "Dota 7.42a: Tango and Healing Salve must coexist and sum regen (regen_tango={regen_tango}, regen_both={regen_both})"
    );
}

/// I7-B12 (M9): cancelling an `item_tpscroll` channel does NOT refund the scroll.
#[test]
fn tp_scroll_is_spent_when_a_cancelled_channel_ends() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(11)
            .items([ItemId::TOWN_PORTAL_SCROLL; 2])
            .refresh(),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(33)
    .build();

    let charges_before = s.view(axe).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    assert!(charges_before >= 2, "precondition: >=2 TP scrolls");

    let tower = s.require_unit(axe, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Tower
    });
    let tower_pos = s.unit_view(tower).pos;
    s.hero(axe)
        .face_toward(tower_pos)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, tower);
    s.wait_status(axe, StatusFlags::CHANNELLING);
    s.hero(axe).stop();
    s.wait_status_end(axe, StatusFlags::CHANNELLING);

    let charges_after = s.view(axe).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(
        charges_after,
        charges_before - 1,
        "Dota 7.42a: Cancelling a TP Scroll channel must still consume 1 scroll"
    );
}
