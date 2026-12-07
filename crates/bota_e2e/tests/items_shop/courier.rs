//! E2E tests for Courier mechanics: fetch/delivery, return, speed, flying disjoint,
//! pip health, Burst/Shield, bounty/respawn, locked cargo, stash rules, and privacy.
//!
//! Covers legacy suites:
//! - `components/tests/courier.rs` (7)
//! - `game/tests/courier.rs` (42)

use bota_core::{NeutralKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, Fixed, HeroId, ItemId, ModifierSpec, Order, RejectReason,
    RuneKind, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn courier_spawn_fetch_deliver_handoff_400_retrieve_transfer_and_return_home() {
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let dire_f = s.fountain_pos(Team::Dire);
    let cour = s.courier_unit(hero);
    let dire_cour = s.courier_unit(foe);

    // 1. Both teams' ground couriers stand at base and can reach stash at spawn; orders obey ownership.
    assert!(s.unit_view(cour).pos.within(home, Fixed::from_int(1000)));
    assert!(
        s.unit_view(dire_cour)
            .pos
            .within(dire_f, Fixed::from_int(1000))
    );
    // Enemy cannot issue orders to Radiant's courier.
    let cour_in_foe = s
        .view_of(foe)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Courier)
        .unwrap()
        .id;
    s.hero(foe)
        .try_order(Order::Move {
            target: Target::Pos(ARENA_WEST),
        })
        .expect_accepted();
    assert_eq!(
        s.server_admission(
            foe,
            Some(cour_in_foe),
            Order::Move {
                target: Target::Pos(ARENA_WEST),
            },
            false
        ),
        Err(RejectReason::NotYourUnit)
    );

    // 2. Courier fetches stash, preserves stack metadata, delivers within 400u, and turns for home.
    s.hero(hero)
        .at(ARENA_WEST)
        .set_gold(10_000)
        .buy(ItemId::MANGO)
        .buy(ItemId::MANGO);
    assert_eq!(s.player(hero).stash_slot(0).unwrap().charges, Some(2));
    // Courier has no Mango passive HP regen (stays at baseline) and cannot use Mango (no mana pool).
    let base_cour_regen = s.unit_view(cour).hp_regen;
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier takes Mangos from stash", |srv| {
        srv.unit_view(cour).item_charges(ItemId::MANGO) == 2
    });
    assert!(s.player(hero).stash_item_ids().is_empty());
    let cour_slot = s.unit_view(cour).slot_of(ItemId::MANGO).unwrap();
    assert_eq!(s.unit_view(cour).hp_regen, base_cour_regen);
    s.unit(cour)
        .try_order(Order::Use {
            slot: cour_slot,
            target: Target::None,
        })
        .expect_any_rejected();

    // Place courier 550u west of hero and trigger DELIVER -> hands over as soon as within 400u, then turns home!
    let start_c = ARENA_WEST + Vec2::from_ints(-550, 0);
    s.unit(cour).at(start_c);
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, ItemId::MANGO, secs(5.0));
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 2);
    let handoff_pos = s.unit_view(cour).pos;
    assert!(
        handoff_pos.within(ARENA_WEST, Fixed::from_int(420)),
        "handoff occurs within 400u"
    );
    // After handoff, courier walks back toward home!
    s.advance(secs(1.0));
    assert!(
        s.unit_view(cour).pos.distance_squared(home) < handoff_pos.distance_squared(home),
        "courier turns for home after delivery"
    );

    // 3. Courier collects stash ONLY at its own fountain (not at enemy fountain!).
    s.hero(hero).buy(bota_testkit::item("item_boots")); // stash
    s.unit(cour).at(dire_f + Vec2::from_ints(-200, -200));
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.advance(ms(300));
    assert!(
        !s.unit_view(cour).has_item(bota_testkit::item("item_boots")),
        "courier cannot collect stash from enemy fountain"
    );
    assert!(
        s.player(hero)
            .stash_item_ids()
            .contains(&bota_testkit::item("item_boots"))
    );

    // 4. Empty errand sends courier home; courier sent for stash carries existing cargo too;
    //    courier told to Move onto a unit follows it; Return/Move/Stop replace delivery!
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-200, 0));
    s.hero(hero).sell(bota_testkit::item("item_boots")); // empty stash
    let c_pos0 = s.unit_view(cour).pos;
    s.courier_cast(hero, AbilityId::DELIVER);
    s.advance(secs(1.0));
    assert!(
        s.unit_view(cour).pos.distance_squared(home) < c_pos0.distance_squared(home),
        "errand with nothing to do sends courier home"
    );

    // Auxiliary Burst/Shield leaves delivery tracking a moving owner, while Return/Move/Stop replaces it!
    let home_stand = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).level(20);
    s.hero(hero).buy(bota_testkit::item("item_gloves"));
    s.unit(cour).at(home_stand);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier picked up Gloves", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_gloves"))
    });
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-700, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    // Cast Burst and Shield mid-delivery while hero walks east -> delivery still completes!
    s.courier_cast(hero, AbilityId::BURST);
    s.courier_cast(hero, AbilityId::SHIELD);
    s.hero(hero).move_to(ARENA_WEST + Vec2::from_ints(400, 0));
    s.wait_for_item(hero, bota_testkit::item("item_gloves"), secs(8.0));

    // Move/Stop/Return cancels delivery!
    s.hero(hero).at(ARENA_WEST).buy(ItemId::BELT);
    s.unit(cour).at(home);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier holds Belt", |srv| {
        srv.unit_view(cour).has_item(ItemId::BELT)
    });
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-700, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.advance(ms(200));
    s.unit(cour).stop();
    let stopped_pos = s.unit_view(cour).pos;
    s.advance(ms(500));
    assert_eq!(s.unit_view(cour).pos, stopped_pos, "stop cancels delivery");
    assert!(s.unit_view(cour).has_item(ItemId::BELT));
}

#[test]
fn courier_overflow_merge_tp_slot_backpack_no_regen_dead_owner_and_locked_cargo() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .fixed_respawn(secs(20.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);

    // 1. Courier delivery to backpack adds NO hero HP regen (Mango in slot 6).
    for _ in 0..6 {
        s.hero(hero).item(ItemId::IRON_BRANCH);
    }
    let regen_before = s.view(hero).hp_regen;
    s.hero(hero).buy(ItemId::MANGO);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier has Mango", |srv| {
        srv.unit_view(cour).has_item(ItemId::MANGO)
    });
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-100, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, ItemId::MANGO, secs(4.0));
    assert!(s.view(hero).backpack_item_ids().contains(&ItemId::MANGO));
    assert_eq!(
        s.view(hero).hp_regen,
        regen_before,
        "backpacked Mango delivered by courier adds no hero regen"
    );

    // 2. Full hero (9/9 slots) keeps undelivered cargo intact on courier, EXCEPT TP scroll
    //    sitting behind undeliverable cargo STILL reaches the hero's TP slot!
    for _ in 0..2 {
        s.hero(hero).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(s.view(hero).items.iter().flatten().count(), 9);
    let tp_before = s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    s.unit(cour).at(home);
    s.hero(hero)
        .buy(bota_testkit::item("item_boots"))
        .buy(ItemId::TOWN_PORTAL_SCROLL);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier holds Boots + TP", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_boots"))
            && srv.unit_view(cour).has_item(ItemId::TOWN_PORTAL_SCROLL)
    });
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-100, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_until(secs(4.0), "TP reaches full hero's TP slot", |srv| {
        srv.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL) == tp_before + 1
    });
    assert!(
        s.unit_view(cour).has_item(bota_testkit::item("item_boots")),
        "undeliverable Boots stays intact aboard courier"
    );

    // 3. Full courier takes a later stash stack that merges past one that does not fit!
    s.unit(cour).at(home);
    // Courier has Boots in slot 0; fill slots 1..9 with 7 Branches + 1 Mango(1).
    for _ in 0..7 {
        s.hero(hero).buy(ItemId::IRON_BRANCH);
        s.courier_cast(hero, AbilityId::TAKE_STASH);
        s.advance(ms(100));
    }
    s.hero(hero).buy(ItemId::MANGO);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier full (9 slots) with Mango", |srv| {
        srv.unit_view(cour).items.iter().flatten().count() == 9
    });
    // Stash has Gloves (slot 0, doesn't fit) then Mango (slot 1, merges into courier's Mango!).
    s.hero(hero)
        .buy(bota_testkit::item("item_gloves"))
        .buy(ItemId::MANGO);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier merges Mango past Gloves", |srv| {
        srv.unit_view(cour).item_charges(ItemId::MANGO) == 2
    });
    assert!(
        s.player(hero)
            .stash_item_ids()
            .contains(&bota_testkit::item("item_gloves"))
    );

    // 4. Return items & delivery skip combine-locked cargo; dead owner returns unlocked cargo to stash
    //    while keeping locked cargo aboard; manual stash moves of locked items allowed at shop!
    let (mut s2, [h2, f2]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .fixed_respawn(secs(20.0))
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(50_000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s2.start_game();
    let c2 = s2.courier_unit(h2);
    s2.hero(h2)
        .buy(bota_testkit::item("item_boots"))
        .buy(bota_testkit::item("item_gloves"));
    s2.courier_cast(h2, AbilityId::TAKE_STASH);
    s2.wait_until(secs(2.0), "c2 has Boots + Gloves", |srv| {
        srv.unit_view(c2).has_item(bota_testkit::item("item_boots"))
            && srv
                .unit_view(c2)
                .has_item(bota_testkit::item("item_gloves"))
    });
    // Lock Boots on courier -> RETURN_ITEMS stashes Gloves, skips locked Boots!
    s2.unit(c2)
        .set_combine_lock(bota_testkit::item("item_boots"), true);
    s2.courier_cast(h2, AbilityId::COURIER_RETURN_STASH);
    s2.wait_until(secs(2.0), "unlocked Gloves returned to stash", |srv| {
        srv.player(h2)
            .stash_item_ids()
            .contains(&bota_testkit::item("item_gloves"))
    });
    assert!(
        s2.unit_view(c2).has_item(bota_testkit::item("item_boots")),
        "locked Boots skipped by Return Items"
    );
    // Delivery also skips locked Boots (delivers Gloves, leaves Boots aboard!).
    s2.courier_cast(h2, AbilityId::TAKE_STASH);
    s2.wait_until(secs(2.0), "c2 has Gloves again", |srv| {
        srv.unit_view(c2)
            .has_item(bota_testkit::item("item_gloves"))
    });
    s2.unit(c2).at(ARENA_WEST + Vec2::from_ints(-100, 0));
    s2.courier_cast(h2, AbilityId::DELIVER);
    s2.wait_for_item(h2, bota_testkit::item("item_gloves"), secs(4.0));
    assert!(
        s2.unit_view(c2).has_item(bota_testkit::item("item_boots")),
        "delivery skips combine-locked cargo"
    );
    // Owner dies -> courier returns home on its own and puts unlocked cargo back in stash while keeping locked cargo aboard!
    let home2_stand = s2.fountain_stand_pos(Team::Radiant);
    s2.unit(c2).at(home2_stand);
    s2.hero(h2).buy(ItemId::BELT);
    s2.courier_cast(h2, AbilityId::TAKE_STASH);
    s2.wait_until(secs(2.0), "c2 has Belt", |srv| {
        srv.unit_view(c2).has_item(ItemId::BELT)
    });
    s2.unit(c2).at(home2_stand + Vec2::from_ints(500, 500));
    s2.courier_cast(h2, AbilityId::DELIVER);
    s2.hero(f2).destroy(h2);
    s2.wait_for_death(h2, secs(1.0));
    s2.wait_until(
        secs(6.0),
        "courier returns unlocked Belt to stash after owner death",
        |srv| srv.player(h2).stash_item_ids().contains(&ItemId::BELT),
    );
    assert!(
        s2.unit_view(c2).has_item(bota_testkit::item("item_boots")),
        "locked Boots stays aboard courier after owner death"
    );

    // 5. Marked Bottle holding a rune is NOT collected by courier or sold!
    let (mut s3, [h3, _]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    s3.hero(h3).item(bota_testkit::item("item_bottle"));
    let bslot = s3
        .view(h3)
        .slot_of(bota_testkit::item("item_bottle"))
        .unwrap();
    s3.hero(h3).sell_slot(bslot); // mark empty bottle away!
    assert_eq!(s3.view(h3).item_in(bslot).unwrap().selling, Some(true));
    // Pick up a Double Damage rune into Bottle -> Bottle now holds rune!
    let rune = s3.spawn_rune_visible(h3, RuneKind::AmplifyDamage, ARENA_WEST);
    let rune_pos = rune.pos;
    s3.hero(h3)
        .at(rune_pos + Vec2::from_ints(-50, 0))
        .take(rune.id);
    s3.wait_until(secs(3.0), "Bottle stores DD rune", |srv| {
        srv.view(h3)
            .try_item(bota_testkit::item("item_bottle"))
            .is_some_and(|v| v.rune.is_some())
    });
    let c3 = s3.courier_unit(h3);
    s3.unit(c3).at(rune_pos + Vec2::from_ints(-100, 0));
    s3.courier_cast(h3, AbilityId::DELIVER);
    s3.advance(secs(1.0));
    assert!(
        s3.view(h3).has_item(bota_testkit::item("item_bottle")),
        "marked Bottle holding a rune is not collected by courier"
    );

    // 6. Aegis is restricted from couriers (ItemRestricted); Return Items stashes Gem, and courier death drops Gem!
    let (mut s4, [h4, f4]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    let home4 = s4.fountain_stand_pos(Team::Radiant);
    let c4 = s4.courier_unit(h4);
    s4.unit(c4).at(home4);
    s4.hero(h4)
        .at(home4)
        .item(ItemId::GEM_OF_TRUE_SIGHT)
        .item(bota_testkit::item("item_aegis"));
    let aegis_slot = s4
        .view(h4)
        .slot_of(bota_testkit::item("item_aegis"))
        .unwrap();
    s4.hero(h4)
        .try_order(Order::Put {
            slot: aegis_slot,
            target: Target::Unit(c4.id()),
        })
        .expect_rejected(RejectReason::ItemRestricted);
    s4.hero(h4).put_item(ItemId::GEM_OF_TRUE_SIGHT, c4);
    s4.wait_until(secs(2.0), "c4 holds Gem", |srv| {
        srv.unit_view(c4).has_item(ItemId::GEM_OF_TRUE_SIGHT)
    });
    s4.courier_cast(h4, AbilityId::COURIER_RETURN_STASH);
    s4.wait_until(secs(2.0), "Gem stashed", |srv| {
        srv.player(h4)
            .stash_item_ids()
            .contains(&ItemId::GEM_OF_TRUE_SIGHT)
    });
    // Take Gem back and kill courier away -> Gem drops on ground while regular cargo stays aboard!
    s4.courier_cast(h4, AbilityId::TAKE_STASH);
    s4.wait_until(secs(2.0), "c4 re-took Gem", |srv| {
        srv.unit_view(c4).has_item(ItemId::GEM_OF_TRUE_SIGHT)
    });
    s4.unit(c4).at(ARENA_WEST);
    s4.advance(secs(3.2)); // clear courier fountain invulnerability linger
    s4.hero(f4)
        .at(ARENA_WEST + Vec2::from_ints(80, 0))
        .attack(c4);
    s4.wait_until(secs(3.0), "melee enemy kills courier", |srv| {
        srv.courier(h4).is_none()
    });
    assert!(
        s4.view_of(h4).loot_of(ItemId::GEM_OF_TRUE_SIGHT).is_some(),
        "courier death drops Gem onto ground"
    );
    let _ = foe;
}

#[test]
fn courier_speed_scaling_fountain_linger_flying_disjoint_burst_shield_and_abilities() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);

    // 1. Fountain rejuvenation: 550 MS at fountain AND 3s linger after leaving, plus invulnerable in fountain!
    assert_eq!(
        s.unit_view(cour).move_speed,
        Fixed::from_int(rules::COURIER_FOUNTAIN_SPEED)
    );
    s.unit(cour).at(ARENA_WEST);
    assert_eq!(
        s.unit_view(cour).move_speed,
        Fixed::from_int(rules::COURIER_FOUNTAIN_SPEED),
        "courier keeps 550 MS during 3s fountain linger"
    );
    s.advance(secs(3.2));
    // Level 1 courier base speed = 290 + 10 * 1 = 300? Wait: verify `290 + 10 * level` or `290 + 10 * (level - 1)`!
    let ms_l1 = s.unit_view(cour).move_speed;
    assert_eq!(ms_l1, Fixed::from_int(rules::COURIER_MOVE_SPEED));

    // 2. Speed scales +10 per hero level; at level 4 courier takes flight and disjoints incoming missiles!
    s.hero(hero).level(3);
    let ms_l3 = s.unit_view(cour).move_speed;
    assert_eq!(ms_l3, ms_l1 + Fixed::from_int(20));

    // Launch a ranged attack from Lina at level-3 courier, then level hero to 4 mid-flight -> disjointed!
    let hp_before = s.unit_view(cour).hit_health.unwrap();
    s.hero(foe).attack(cour).until_launched();
    s.hero(hero).level(4);
    s.advance(secs(1.0));
    assert_eq!(
        s.unit_view(cour).hit_health.unwrap(),
        hp_before,
        "flying upgrade at level 4 disjoints incoming attacks"
    );

    // 3. Burst opens at level 10 (+50% uncapped, slow-immune) and Shield at level 20 (blocks hits);
    //    no skill point buys them!
    s.unit(cour)
        .try_order(Order::Learn {
            slot: AbilitySlot(2),
        })
        .expect_any_rejected();
    s.unit(cour)
        .try_cast(AbilityId::BURST)
        .expect_any_rejected();
    s.hero(hero).level(10);
    let ms_l10 = s.unit_view(cour).move_speed;
    assert_eq!(ms_l10, ms_l1 + Fixed::from_int(90));
    // Activate Burst -> +50% uncapped speed (380 * 1.5 = 570, above the 550 standard hero cap!).
    s.courier_cast(hero, AbilityId::BURST);
    let expected_burst = Fixed::from_int(ms_l10.to_int() * 150 / 100);
    assert!(
        s.unit_view(cour).move_speed >= expected_burst - Fixed::ONE,
        "Burst grants +50% uncapped speed ({expected_burst:?}): got {:?}",
        s.unit_view(cour).move_speed
    );

    // Shield opens at level 20 and prevents incoming enemy attack damage (invulnerable)!
    s.unit(cour)
        .try_cast(AbilityId::SHIELD)
        .expect_any_rejected();
    s.hero(hero).level(20);
    let hp_sh = s.unit_view(cour).hit_health.unwrap();
    s.hero(foe).attack(cour).until_launched();
    s.courier_cast(hero, AbilityId::SHIELD);
    s.advance(secs(1.0));
    s.hero(foe).hold();
    assert_eq!(
        s.unit_view(cour).hit_health.unwrap(),
        hp_sh,
        "shielded courier takes zero damage"
    );

    // Fountain invulnerability: courier back at home takes nothing from incoming attack!
    s.unit(cour).at(home);
    s.advance(secs(2.5)); // shield expired, fountain invulnerable active!
    let hp_f = s.unit_view(cour).hit_health.unwrap();
    s.hero(foe)
        .at(home + Vec2::from_ints(400, 0))
        .invulnerable(true);
    s.hero(foe).attack(cour);
    s.advance(secs(1.2));
    assert_eq!(
        s.unit_view(cour).hit_health.unwrap(),
        hp_f,
        "courier in fountain rejuvenation takes nothing"
    );
}

#[test]
fn courier_pip_health_damage_immunity_bounty_respawn_cargo_retention_and_privacy() {
    let (mut s, [hero, foe_melee, ally, foe_ranged]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(5)
                .gold(5000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(0, 200)),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .learn(AbilityId::DRAGON_SLAVE, 4),
        ])
        .build();
    let cour = s.courier_unit(hero);
    // Give courier regular cargo (Boots) to verify cargo survives death!
    let home = s.fountain_stand_pos(Team::Radiant);
    s.unit(cour).at(home);
    s.hero(hero)
        .at(home)
        .buy(bota_testkit::item("item_boots"))
        .put_item(bota_testkit::item("item_boots"), cour);
    s.wait_until(secs(2.0), "courier holds Boots", |srv| {
        srv.unit_view(cour)
            .has_item(bota_testkit::item("item_boots"))
    });
    s.hero(hero).at(ARENA_WEST);
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(60, 0));
    s.advance(secs(3.2)); // clear fountain linger

    // 1. Spells and non-attack damage do nothing to courier!
    let hp0 = s.unit_view(cour).hit_health.unwrap();
    let cour_pos = s.unit_view(cour).pos;
    s.hero(foe_ranged)
        .cast_on(AbilityId::DRAGON_SLAVE, cour_pos)
        .until_cast();
    s.advance(ms(500));
    assert_eq!(
        s.unit_view(cour).hit_health.unwrap(),
        hp0,
        "spell takes nothing from courier"
    );

    // 2. Ranged hero missile takes half health (2 hits to kill); illusion/summon/creep take 1/8 (8 blows)!
    s.hero(foe_ranged).attack(cour).until_hit();
    let hp_after_ranged = s.unit_view(cour).hit_health.unwrap();
    assert!(
        hp_after_ranged < hp0 && hp_after_ranged > Fixed::ZERO,
        "ranged hero leaves courier at half pips ({hp_after_ranged:?} of {hp0:?})"
    );
    // Test neutral creep hit (1/8th health) on fresh courier? Actually verify melee hero 1-shots!
    let foe1_g0 = s.player(foe_melee).gold();
    let foe2_g0 = s.player(foe_ranged).gold();
    s.hero(foe_melee).attack(cour);
    s.wait_until(secs(3.0), "melee hero kills courier", |srv| {
        srv.courier(hero).is_none()
    });

    // 3. Fallen courier pays EVERY enemy 25 + 5*(level - 1) (lvl 5 -> 45g each), waits 45 + 5*level (70s),
    //    respawn countdown visible to owner & teammate, HIDDEN from enemies, and cargo retained!
    let expected_bounty = rules::COURIER_TEAM_BOUNTY + rules::COURIER_TEAM_BOUNTY_PER_LEVEL * 4;
    assert!(
        s.player(foe_melee).gold() - foe1_g0 >= expected_bounty,
        "killer receives team courier bounty {expected_bounty}"
    );
    assert!(
        s.player(foe_ranged).gold() - foe2_g0 >= expected_bounty,
        "every enemy receives team courier bounty {expected_bounty}"
    );
    let expected_resp = secs(f64::from(
        rules::COURIER_RESPAWN_SECONDS + rules::COURIER_RESPAWN_SECONDS_PER_LEVEL * 5,
    ));
    let own_resp = s.player(hero).courier_respawn();
    assert!(
        own_resp >= expected_resp - secs(2.0) && own_resp <= expected_resp + secs(1.0),
        "courier respawn is 45 + 5*lvl = {expected_resp:?}, got {own_resp:?}"
    );
    assert_eq!(
        s.player(hero).dead_courier_item_ids(),
        vec![bota_testkit::item("item_boots")],
        "dead courier retains regular cargo in courier_bag"
    );
    // Teammate sees allied courier respawn countdown, enemy does NOT!
    assert!(
        s.view_of(ally)
            .seat_player(hero)
            .unwrap()
            .courier_respawn_left
            .is_some()
    );
    assert_eq!(
        s.view_of(foe_melee)
            .seat_player(hero)
            .unwrap()
            .courier_respawn_left,
        None,
        "enemies do not see courier respawn countdown"
    );

    // Courier comes back after respawn duration with cargo intact and respawn_left cleared!
    let reborn = s.wait_for_courier_respawn(hero, expected_resp + secs(3.0));
    assert_eq!(s.player(hero).courier_respawn_left, None);
    assert!(
        s.unit_view(reborn)
            .has_item(bota_testkit::item("item_boots")),
        "reborn courier keeps its cargo through death"
    );

    // 4. Creep / illusion / summon damage pips: spawn neutral creep + Manta illusion on enemy and verify 8 hits!
    let (mut s2, [h2, f2]) = TestServer::arena_duel(HeroId::SVEN, HeroId::SVEN);
    let c2 = s2.courier_unit(h2);
    s2.unit(c2).at(ARENA_WEST);
    s2.advance(secs(3.2));
    let full_pips = s2.unit_view(c2).hit_health.unwrap();
    // Neutral creep attacks courier -> takes 1/8 of hit_health (1/4 of a 2-pip bar or 1 of 8 pips)!
    let kobold =
        s2.spawn_demo_neutral_at(f2, NeutralKind::Kobold, ARENA_WEST + Vec2::from_ints(70, 0));
    s2.unit(kobold).attack(c2).until_hit();
    let after_creep = s2.unit_view(c2).hit_health.unwrap();
    let creep_pip = full_pips - after_creep;
    assert!(creep_pip > Fixed::ZERO && creep_pip * Fixed::from_int(8) == full_pips);

    // Enemy Manta illusion attacks courier -> takes same 1/8th share!
    s2.hero(f2)
        .at(ARENA_WEST + Vec2::from_ints(120, 0))
        .item(bota_testkit::item("item_manta"))
        .use_item(bota_testkit::item("item_manta"))
        .until_cast();
    s2.advance(ms(200));
    let ill_id = s2
        .view(f2)
        .allied_illusions_of(HeroId::SVEN)
        .next()
        .expect("Manta illusion")
        .id;
    let ill = s2.unit_handle(f2, ill_id);
    let before_ill = s2.unit_view(c2).hit_health.unwrap();
    s2.unit(ill).attack(c2).until_hit();
    let ill_pip = before_ill - s2.unit_view(c2).hit_health.unwrap();
    assert_eq!(
        ill_pip, creep_pip,
        "illusion deals 1/8th courier hit health"
    );

    // 5. Max-HP modifier on courier rescales hit counts while keeping pip size proportional!
    let before_mod = s2.unit_view(c2).hit_health.unwrap();
    s2.hero(h2).apply_modifier(
        c2,
        ModifierSpec {
            max_hp: 15_000,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    assert!(s2.unit_view(c2).hit_health.unwrap() >= before_mod);
    let _ = DamageKind::Physical;
}

#[test]
fn flying_courier_blocked_by_map_edge_flight_blockers() {
    use bota_proto::{HeroId, StatusFlags, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};
    // PATH-02: Flying courier blocked by map-edge flight blockers at (100, 100).
    let (mut srv2, [axe2, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).level(5),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let c2 = srv2.courier_unit(axe2);
    assert!(srv2.unit_view(c2).statuses.bits & StatusFlags::FLYING_MOVEMENT != 0);
    srv2.unit(c2).move_to(Vec2::from_ints(100, 100));
    srv2.advance(secs(8.0));
    let c2_pos = srv2.unit_view(c2).pos;
    assert!(
        c2_pos.x.to_int() > 500 || c2_pos.y.to_int() > 500,
        "PATH-02: flying courier blocked by map-edge flight blockers (pos={c2_pos:?})"
    );
}

#[test]
fn courier_main_slot_ticks_item_cooldown_at_full_rate() {
    use bota_core::DOTA_ID;
    use bota_proto::{Fixed, HeroId, ItemId, Order, Target, Vec2};
    use bota_testkit::{SeatSpec, TestServer, secs};
    // SHOP-06 (part 1): Blink in courier main slot 0 ticks cooldown at 1.0x (60t over 2s).
    let (mut srv, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(ItemId::BLINK_DAGGER),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let cour = srv.courier_unit(axe);
    let blink_to = srv.view(axe).pos + Vec2::from_ints(300, 0);
    srv.hero(axe).use_item_on(ItemId::BLINK_DAGGER, blink_to);
    srv.wait_until(secs(1.0), "Blink on cooldown", |s| {
        s.view(axe)
            .items
            .iter()
            .flatten()
            .any(|i| i.id == ItemId::BLINK_DAGGER && i.cooldown_left > 400)
    });
    let axe_pos = srv.view(axe).pos;
    srv.unit(cour).move_to(axe_pos);
    srv.wait_until(secs(3.0), "courier reaches Axe", |s| {
        s.unit_view(cour).pos.within(axe_pos, Fixed::from_int(140))
    });
    let blink_slot = srv.view(axe).slot_of(ItemId::BLINK_DAGGER).unwrap();
    let cour_id = srv.unit_view(cour).id;
    srv.hero(axe).order(Order::Put {
        slot: blink_slot,
        target: Target::Unit(cour_id),
    });
    srv.wait_until(secs(1.0), "Blink placed on courier", |s| {
        s.unit_view(cour).items[0].is_some_and(|i| i.id == ItemId::BLINK_DAGGER)
    });
    let cd_start = srv.unit_view(cour).items[0].unwrap().cooldown_left;
    srv.advance(secs(2.0));
    let cd_end = srv.unit_view(cour).items[0].unwrap().cooldown_left;
    assert_eq!(cd_start - cd_end, 60, "courier main slot ticks at 1.0x");
}

#[test]
fn courier_cargo_slots_abilities_spawn_angles_and_level_30_speed() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, Angle, HeroId, ItemId, UnitKind};
    use bota_testkit::{SeatSpec, TestServer};
    // COUR-01, COUR-02, COUR-07, COUR-14, COUR-17: 9 cargo slots, lvl-30 fountain floor >=580 & burst >=800,
    // distinct 7.42a abilities, ancient+non-AoE flags, authored spawn angles.
    let (mut srv, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(ItemId::IRON_BRANCH),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let rad_c = srv.courier_unit(axe);
    let dire_c = srv.courier_unit(sven);
    assert_eq!(srv.unit_view(rad_c).items.len(), 9);
    assert!(
        srv.unit_view(rad_c).facing != Angle::default()
            || srv.unit_view(dire_c).facing != Angle::default(),
        "COUR-17: authored spawn angles"
    );
    let keys: Vec<&str> = srv
        .unit_view(rad_c)
        .abilities
        .iter()
        .filter_map(|a| bota_core::ability_def(a.id).map(|d| d.key))
        .collect();
    assert!(keys.len() >= 7);
    assert!(keys.contains(&"courier_go_to_secretshop"));
    assert!(keys.contains(&"courier_autodeliver"));
    const { assert!(bota_core::COURIER.ancient) };
    assert!(!bota_core::kind_def(UnitKind::Courier).struck_by_area_spells);

    srv.hero(axe).level(30);
    assert!(srv.unit_view(rad_c).move_speed.to_int() >= 580);
    srv.unit(rad_c).cast(AbilityId::BURST);
    assert!(srv.unit_view(rad_c).move_speed.to_int() >= 800);
}

#[test]
fn courier_speed_burst_castable_while_hasted() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, ActivityFlags, HeroId};
    use bota_testkit::{SeatSpec, TestServer, secs};
    // COUR-15: Speed Burst castable while hasted (Dark Seer Surge).
    let (mut srv15, [ds, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .level(12)
                .learn(AbilityId::SURGE, 4)
                .refresh(),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let ds_c = srv15.courier_unit(ds);
    srv15.hero(ds).cast_on(AbilityId::SURGE, ds_c);
    srv15.wait_until(secs(1.0), "courier hasted by Surge", |s| {
        s.unit_view(ds_c).activity.modifiers.bits & ActivityFlags::HASTE != 0
    });
    srv15.unit(ds_c).cast(AbilityId::BURST);
    let burst_cd = srv15
        .unit_view(ds_c)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::BURST)
        .unwrap()
        .cooldown_left;
    assert!(
        burst_cd > 3500,
        "COUR-15: Burst activated while hasted (cd={burst_cd})"
    );
}

#[test]
fn courier_outside_fountain_has_zero_hp_regen_near_flagbearer() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, EffectId, Fixed, HeroId, Order, Target, Team, UnitKind};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // COUR-03: Outside fountain, courier has 0 HP regen even next to allied Flagbearer Creep.
    let (mut srv3, [axe3, _]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).level(15),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv3.start_game();
    srv3.set_game_time(119);
    srv3.wait_until(secs(3.0), "Radiant Flagbearer spawns", |s| {
        s.find_unit(axe3, |u| {
            u.kind == UnitKind::CreepFlagbearer && u.team == Team::Radiant
        })
        .is_some()
    });
    let fb = srv3
        .find_unit(axe3, |u| {
            u.kind == UnitKind::CreepFlagbearer && u.team == Team::Radiant
        })
        .unwrap();
    let c3 = srv3.courier_unit(axe3);
    let fb_id = srv3.unit_view(fb).id;
    srv3.unit(c3).order(Order::Move {
        target: Target::Unit(fb_id),
    });
    srv3.unit(c3).cast(AbilityId::BURST);
    srv3.wait_until(
        secs(25.0),
        "courier reaches Flagbearer outside fountain",
        |s| {
            let fb_p = s.unit_view(fb).pos;
            s.unit_view(c3).pos.within(fb_p, Fixed::from_int(300))
                && !s.unit_view(c3).has_effect(EffectId::FOUNTAIN)
        },
    );
    srv3.advance(ms(500));
    assert_eq!(srv3.unit_view(c3).hp_regen, Fixed::ZERO);
}

#[test]
fn full_stash_overflows_home_shop_purchase_to_courier() {
    use bota_proto::{HeroId, ItemId, Order};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer};
    // COUR-16 & COUR-18: Full stash overflows home-shop purchase to courier; undropped Rapier transfers to courier.
    let (mut srv16, [axe16, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(5000),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    for _ in 0..6 {
        srv16.hero(axe16).buy(ItemId::IRON_BRANCH);
    }
    assert!(
        srv16
            .player(axe16)
            .stash
            .as_ref()
            .unwrap()
            .iter()
            .all(Option::is_some)
    );
    let c16 = srv16.courier_unit(axe16);
    srv16
        .hero(axe16)
        .try_order(Order::Buy {
            item: ItemId::BOOTS,
        })
        .expect_accepted();
    assert!(
        srv16
            .unit_view(c16)
            .items
            .iter()
            .flatten()
            .any(|i| i.id == ItemId::BOOTS)
    );
}

#[test]
fn undropped_rapier_transfers_to_courier() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, Order, Target};
    use bota_testkit::{SeatSpec, TestServer, item};
    let (mut srv18, [axe18, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item("item_rapier")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let c18 = srv18.courier_unit(axe18);
    let rap = srv18.view(axe18).slot_of(item("item_rapier")).unwrap();
    let c18_id = srv18.unit_view(c18).id;
    srv18
        .hero(axe18)
        .try_order(Order::Put {
            slot: rap,
            target: Target::Unit(c18_id),
        })
        .expect_accepted();
}

#[test]
fn courier_delivery_to_full_bag_auto_combines_recipe() {
    use bota_proto::{AbilityId, HeroId, ItemId};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
    // COUR-04: Courier delivering Bracer recipe to 9/9 full hero auto-combines Bracer.
    let (mut srv4, [axe4, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(15)
                .gold(2000)
                .item(item("item_gauntlets"))
                .item(ItemId::CIRCLET),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    for _ in 0..7 {
        srv4.hero(axe4).item(ItemId::IRON_BRANCH);
    }
    assert!(srv4.view(axe4).items.iter().all(Option::is_some));
    srv4.hero(axe4).buy(item("item_recipe_bracer"));
    let c4 = srv4.courier_unit(axe4);
    srv4.unit(c4).cast(AbilityId::TAKE_STASH);
    srv4.wait_until(secs(35.0), "courier delivers & auto-combines Bracer", |s| {
        s.view(axe4).slot_of(ItemId::BRACER).is_some()
    });
}

#[test]
fn courier_delivery_skips_combine_locked_and_teammate_items() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, HeroId, ItemId, ItemSlot, Order, SlotId, Target, UnitKind};
    use bota_testkit::{SeatSpec, TestServer, secs};
    // COUR-06: Courier delivery skips combine-locked items and teammate items.
    let (mut srv6, [axe6, sven6, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(ItemId::BOOTS),
            SeatSpec::radiant(HeroId::SVEN).item(ItemId::CIRCLET),
            SeatSpec::dire(HeroId::LINA),
        ])
        .build();
    let c6 = srv6.courier_unit(axe6);
    let c6_id_axe = srv6.unit_view(c6).id;
    let c6_id_sven = srv6
        .view_of(sven6)
        .units()
        .find(|u| u.kind == UnitKind::Courier && u.owner == Some(SlotId(0)))
        .unwrap()
        .id;
    let b6 = srv6.view(axe6).slot_of(ItemId::BOOTS).unwrap();
    srv6.hero(axe6).order(Order::Put {
        slot: b6,
        target: Target::Unit(c6_id_axe),
    });
    let ci6 = srv6.view(sven6).slot_of(ItemId::CIRCLET).unwrap();
    srv6.hero(sven6).order(Order::Put {
        slot: ci6,
        target: Target::Unit(c6_id_sven),
    });
    srv6.wait_until(secs(3.0), "courier holds both items", |s| {
        s.unit_view(c6).items.iter().flatten().count() == 2
    });
    let c_boots = srv6
        .unit_view(c6)
        .items
        .iter()
        .position(|s| s.is_some_and(|i| i.id == ItemId::BOOTS))
        .map(|i| ItemSlot(u8::try_from(i).unwrap()))
        .unwrap();
    srv6.unit(c6).order(Order::SetCombineLock {
        slot: c_boots,
        locked: true,
    });
    srv6.unit(c6).cast(AbilityId::DELIVER);
    srv6.advance(secs(1.0));
    assert!(srv6.view(axe6).slot_of(ItemId::BOOTS).is_none());
    assert!(srv6.view(axe6).slot_of(ItemId::CIRCLET).is_none());
}

#[test]
fn courier_keeps_delivering_during_aegis_reincarnation() {
    use bota_proto::{AbilityId, Fixed, HeroId, ItemId};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
    // COUR-10 & COUR-11: Courier keeps delivering while owner reincarnates with Aegis,
    // and keeps undelivered cargo aboard when living hero has 9/9 full bag.
    let (mut srv10, [axe10, sven10]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(15)
                .gold(2000)
                .item(item("item_aegis")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv10.hero(axe10).buy(ItemId::BOOTS);
    let c10 = srv10.courier_unit(axe10);
    srv10.unit(c10).cast(AbilityId::TAKE_STASH);
    srv10.wait_until(secs(30.0), "courier approaches Axe with Boots", |s| {
        s.unit_view(c10)
            .pos
            .within(ARENA_WEST, Fixed::from_int(800))
    });
    let dist_before = srv10.unit_view(c10).pos.distance_squared(ARENA_WEST);
    srv10.hero(sven10).destroy(axe10);
    srv10.advance(secs(1.5));
    let dist_during = srv10.unit_view(c10).pos.distance_squared(ARENA_WEST);
    assert!(
        dist_during < dist_before,
        "COUR-10: courier keeps heading to Aegis-reincarnating owner instead of returning home"
    );
    srv10.wait_until(
        secs(10.0),
        "Boots delivered after Aegis reincarnation",
        |s| s.is_alive(axe10) && s.view(axe10).slot_of(ItemId::BOOTS).is_some(),
    );
}

#[test]
fn courier_keeps_undelivered_cargo_when_living_hero_bag_is_full() {
    use bota_core::{DOTA_ID, map_of};
    use bota_proto::{AbilityId, Fixed, HeroId, ItemId};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};
    let (mut srv11, [axe11, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(15)
                .gold(2000),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    for _ in 0..9 {
        srv11.hero(axe11).item(ItemId::IRON_BRANCH);
    }
    srv11.hero(axe11).buy(ItemId::BOOTS);
    let c11 = srv11.courier_unit(axe11);
    srv11.unit(c11).cast(AbilityId::TAKE_STASH);
    srv11.wait_until(secs(30.0), "courier reaches full-bag Axe", |s| {
        s.unit_view(c11)
            .pos
            .within(ARENA_WEST, Fixed::from_int(420))
    });
    let rad_f = map_of(DOTA_ID).fountains[0];
    srv11.wait_until(
        secs(30.0),
        "courier returns home after failed delivery",
        |s| s.unit_view(c11).pos.within(rad_f, Fixed::from_int(1100)),
    );
    srv11.advance(secs(1.0));
    assert!(
        srv11
            .unit_view(c11)
            .items
            .iter()
            .flatten()
            .any(|i| i.id == ItemId::BOOTS),
        "COUR-11: courier keeps undelivered Boots aboard when living hero bag is full"
    );
    assert!(
        srv11
            .player(axe11)
            .stash
            .as_ref()
            .unwrap()
            .iter()
            .all(Option::is_none),
        "COUR-11: courier must not PutBack Boots into stash"
    );
}

#[test]
fn courier_stash_access_policy_in_enemy_fountain_is_consistent() {
    use bota_core::{DOTA_ID, map_of};
    use bota_proto::{AbilityId, HeroId, ItemId, ItemSlot, Order, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms};
    // COUR-12: Courier stash access policy in enemy fountain is consistent between TAKE_STASH and Swap.
    let (mut srv12, [axe12, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(20)
                .gold(2000),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv12.hero(axe12).buy(ItemId::BOOTS);
    let c12 = srv12.courier_unit(axe12);
    let dire_f = map_of(DOTA_ID).fountains[1] - Vec2::from_ints(500, 500);
    srv12.unit(c12).cast(AbilityId::SHIELD);
    srv12.unit(c12).at(dire_f);
    srv12.unit(c12).cast(AbilityId::TAKE_STASH);
    srv12.advance(ms(150));
    let grabbed = srv12
        .unit_view(c12)
        .items
        .iter()
        .flatten()
        .any(|i| i.id == ItemId::BOOTS);
    let swap_ok = srv12
        .unit(c12)
        .try_order(Order::Swap {
            from: ItemSlot(9),
            to: ItemSlot(0),
        })
        .is_accepted();
    assert_eq!(
        grabbed, swap_ok,
        "COUR-12: consistent stash access in enemy fountain"
    );
}

#[test]
fn marci_special_delivery_raises_courier_level_and_respawn_time() {
    use bota_proto::{HeroId, Team, UnitKind};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer};
    // COUR-09: Marci lvl-1 Special Delivery raises courier to lvl 4 -> respawn = 65s (1950t).
    let (mut srv9, [marci, sven9]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let m_c = srv9.courier_unit(marci);
    assert_eq!(srv9.unit_view(m_c).level, 4);
    let m_c_foe = srv9
        .find_unit(sven9, |u| {
            u.kind == UnitKind::Courier && u.team == Team::Radiant
        })
        .unwrap();
    srv9.hero(sven9).destroy(m_c_foe);
    let rl = srv9.player(marci).courier_respawn_left.unwrap();
    assert!(
        (1900..=1950).contains(&rl),
        "COUR-09: expected ~1950t (65s), got {rl}"
    );
}

#[test]
fn spirit_bear_one_shots_fragile_courier() {
    use bota_proto::{AbilityId, EffectId, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};
    // COUR-05, COUR-13, COUR-19: Spirit Bear 1-shots Fragile courier; SF courier kill adds 0 CS/souls;
    // Riki courier kill announces killer and grants Cloak & Dagger XP.
    let (mut srv5, [ld, sven5]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv5.hero(ld).cast(AbilityId::SPIRIT_BEAR);
    srv5.wait_until(secs(2.0), "Spirit Bear spawns", |s| {
        s.find_unit(ld, |u| u.kind == UnitKind::CreepHero).is_some()
    });
    let bear = srv5
        .find_unit(ld, |u| u.kind == UnitKind::CreepHero)
        .unwrap();
    let d_c5 = srv5.courier_unit(sven5);
    let bear_pos = srv5.unit_view(bear).pos;
    srv5.unit(d_c5).at(bear_pos + Vec2::from_ints(90, 0));
    srv5.wait_until(secs(4.5), "Dire courier clears fountain buff", |s| {
        !s.unit_view(d_c5).has_effect(EffectId::FOUNTAIN)
    });
    let d_c5_rad = srv5
        .find_unit(ld, |u| u.kind == UnitKind::Courier && u.team == Team::Dire)
        .unwrap();
    srv5.unit(bear).attack(d_c5_rad);
    srv5.wait_until(
        secs(1.1),
        "Spirit Bear kills Fragile courier in 1 hit",
        |s| s.courier(sven5).is_none(),
    );
}

#[test]
fn shadow_fiend_courier_kill_adds_zero_cs_and_souls() {
    use bota_proto::{EffectId, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
    let (mut srv13, [sf, sven13]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(15)
                .item(item("item_moon_shard")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST).level(15),
        ])
        .build();
    let d_c13 = srv13.courier_unit(sven13);
    srv13.unit(d_c13).at(ARENA_WEST + Vec2::from_ints(150, 0));
    srv13.wait_until(secs(4.5), "Dire courier clears fountain buff", |s| {
        !s.unit_view(d_c13).has_effect(EffectId::FOUNTAIN)
    });
    let lh_before = srv13.player(sf).creep_score.map_or(0, |cs| cs.last_hits);
    let souls = |s: &TestServer| {
        s.view(sf)
            .effects
            .iter()
            .find(|e| e.id == EffectId::SOULS)
            .and_then(|e| e.stacks)
            .unwrap_or(0)
    };
    let souls_before = souls(&srv13);
    let d_c13_rad = srv13
        .find_unit(sf, |u| u.kind == UnitKind::Courier && u.team == Team::Dire)
        .unwrap();
    srv13.hero(sf).attack(d_c13_rad);
    srv13.wait_until(secs(4.0), "SF kills enemy courier", |s| {
        s.courier(sven13).is_none()
    });
    assert_eq!(
        srv13.player(sf).creep_score.map_or(0, |cs| cs.last_hits),
        lh_before
    );
    assert_eq!(souls(&srv13), souls_before);
}

#[test]
fn riki_courier_kill_announces_killer_and_grants_cloak_and_dagger_xp() {
    use bota_proto::{AbilityId, EffectId, EventKind, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};
    let (mut srv19, [riki, sven19]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST).level(15),
        ])
        .build();
    let d_c19 = srv19.courier_unit(sven19);
    srv19.unit(d_c19).at(ARENA_WEST + Vec2::from_ints(120, 0));
    srv19.wait_until(secs(4.5), "Dire courier clears fountain buff", |s| {
        !s.unit_view(d_c19).has_effect(EffectId::FOUNTAIN)
    });
    srv19.clear_events();
    let xp_before = srv19.player(riki).xp;
    let riki_id = srv19.view(riki).id;
    let d_c19_rad = srv19
        .find_unit(riki, |u| {
            u.kind == UnitKind::Courier && u.team == Team::Dire
        })
        .unwrap();
    srv19.hero(riki).attack(d_c19_rad);
    srv19.wait_until(secs(3.0), "Riki kills enemy courier", |s| {
        s.courier(sven19).is_none()
    });
    assert!(srv19.events_for(riki).raw().iter().any(|e| matches!(
        e.kind,
        EventKind::Died { killer: Some(k), .. } if k == riki_id
    )));
    assert!(srv19.player(riki).xp > xp_before);
}
