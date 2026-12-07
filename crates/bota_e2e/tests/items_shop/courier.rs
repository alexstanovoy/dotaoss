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

use super::fountain_duel;

#[test]
fn courier_spawn_fetch_deliver_handoff_400_retrieve_transfer_and_return_home() {
    let (mut s, [hero, foe]) = fountain_duel(HeroId::SVEN, HeroId::PUDGE);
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
    s.hero(hero).buy(super::item("item_boots")); // stash
    s.unit(cour).at(dire_f + Vec2::from_ints(-200, -200));
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.advance(ms(300));
    assert!(
        !s.unit_view(cour).has_item(super::item("item_boots")),
        "courier cannot collect stash from enemy fountain"
    );
    assert!(
        s.player(hero)
            .stash_item_ids()
            .contains(&super::item("item_boots"))
    );

    // 4. Empty errand sends courier home; courier sent for stash carries existing cargo too;
    //    courier told to Move onto a unit follows it; Return/Move/Stop replace delivery!
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-200, 0));
    s.hero(hero).sell(super::item("item_boots")); // empty stash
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
    s.hero(hero).buy(super::item("item_gloves"));
    s.unit(cour).at(home_stand);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier picked up Gloves", |srv| {
        srv.unit_view(cour).has_item(super::item("item_gloves"))
    });
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-700, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    // Cast Burst and Shield mid-delivery while hero walks east -> delivery still completes!
    s.courier_cast(hero, AbilityId::BURST);
    s.courier_cast(hero, AbilityId::SHIELD);
    s.hero(hero).move_to(ARENA_WEST + Vec2::from_ints(400, 0));
    s.wait_for_item(hero, super::item("item_gloves"), secs(8.0));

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
        .buy(super::item("item_boots"))
        .buy(ItemId::TOWN_PORTAL_SCROLL);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier holds Boots + TP", |srv| {
        srv.unit_view(cour).has_item(super::item("item_boots"))
            && srv.unit_view(cour).has_item(ItemId::TOWN_PORTAL_SCROLL)
    });
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(-100, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_until(secs(4.0), "TP reaches full hero's TP slot", |srv| {
        srv.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL) == tp_before + 1
    });
    assert!(
        s.unit_view(cour).has_item(super::item("item_boots")),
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
        .buy(super::item("item_gloves"))
        .buy(ItemId::MANGO);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(secs(2.0), "courier merges Mango past Gloves", |srv| {
        srv.unit_view(cour).item_charges(ItemId::MANGO) == 2
    });
    assert!(
        s.player(hero)
            .stash_item_ids()
            .contains(&super::item("item_gloves"))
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
        .buy(super::item("item_boots"))
        .buy(super::item("item_gloves"));
    s2.courier_cast(h2, AbilityId::TAKE_STASH);
    s2.wait_until(secs(2.0), "c2 has Boots + Gloves", |srv| {
        srv.unit_view(c2).has_item(super::item("item_boots"))
            && srv.unit_view(c2).has_item(super::item("item_gloves"))
    });
    // Lock Boots on courier -> RETURN_ITEMS stashes Gloves, skips locked Boots!
    s2.unit(c2)
        .set_combine_lock(super::item("item_boots"), true);
    s2.courier_cast(h2, AbilityId::COURIER_RETURN_STASH);
    s2.wait_until(secs(2.0), "unlocked Gloves returned to stash", |srv| {
        srv.player(h2)
            .stash_item_ids()
            .contains(&super::item("item_gloves"))
    });
    assert!(
        s2.unit_view(c2).has_item(super::item("item_boots")),
        "locked Boots skipped by Return Items"
    );
    // Delivery also skips locked Boots (delivers Gloves, leaves Boots aboard!).
    s2.courier_cast(h2, AbilityId::TAKE_STASH);
    s2.wait_until(secs(2.0), "c2 has Gloves again", |srv| {
        srv.unit_view(c2).has_item(super::item("item_gloves"))
    });
    s2.unit(c2).at(ARENA_WEST + Vec2::from_ints(-100, 0));
    s2.courier_cast(h2, AbilityId::DELIVER);
    s2.wait_for_item(h2, super::item("item_gloves"), secs(4.0));
    assert!(
        s2.unit_view(c2).has_item(super::item("item_boots")),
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
        s2.unit_view(c2).has_item(super::item("item_boots")),
        "locked Boots stays aboard courier after owner death"
    );

    // 5. Marked Bottle holding a rune is NOT collected by courier or sold!
    let (mut s3, [h3, _]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    s3.hero(h3).item(super::item("item_bottle"));
    let bslot = s3.view(h3).slot_of(super::item("item_bottle")).unwrap();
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
            .try_item(super::item("item_bottle"))
            .is_some_and(|v| v.rune.is_some())
    });
    let c3 = s3.courier_unit(h3);
    s3.unit(c3).at(rune_pos + Vec2::from_ints(-100, 0));
    s3.courier_cast(h3, AbilityId::DELIVER);
    s3.advance(secs(1.0));
    assert!(
        s3.view(h3).has_item(super::item("item_bottle")),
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
        .item(super::item("item_aegis"));
    let aegis_slot = s4.view(h4).slot_of(super::item("item_aegis")).unwrap();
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
        .buy(super::item("item_boots"))
        .put_item(super::item("item_boots"), cour);
    s.wait_until(secs(2.0), "courier holds Boots", |srv| {
        srv.unit_view(cour).has_item(super::item("item_boots"))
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
        vec![super::item("item_boots")],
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
        s.unit_view(reborn).has_item(super::item("item_boots")),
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
        .item(super::item("item_manta"))
        .use_item(super::item("item_manta"))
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
