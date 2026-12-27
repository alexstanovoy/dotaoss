//! Courier mechanics: fetch/delivery, return, speed, flying disjoint, pip health,
//! Burst/Shield, bounty/respawn, locked cargo, stash rules, and privacy.

use dotaoss_core::{COURIER, DOTA_ID, NeutralKind, ability_def, kind_def, rules};
use dotaoss_proto::{
    AbilityId, AbilitySlot, ActivityFlags, Angle, EffectId, Fixed, HeroId, ItemId, ItemSlot,
    ModifierSpec, Order, RejectReason, RuneKind, SlotId, StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    item, offset,
};

fn wait_courier_has(s: &mut TestServer, cour: UnitHandle, it: ItemId) {
    s.wait_until(2.s(), "courier holds item", |srv| {
        srv.unit_view(cour).has_item(it)
    });
}

fn wait_courier_dead(s: &mut TestServer, owner: SeatHandle, timeout: std::time::Duration) {
    s.wait_until(timeout, "courier dies", |srv| srv.courier(owner).is_none());
}

#[test]
fn courier_spawn_fetch_deliver_handoff_400_retrieve_transfer_and_return_home() {
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let (home, dire_f) = (s.fountain_pos(Team::Radiant), s.fountain_pos(Team::Dire));
    let (cour, dire_cour) = (s.courier_unit(hero), s.courier_unit(foe));

    // 1. Ground couriers spawn at base; enemy cannot order Radiant's courier.
    s.observe(cour)
        .pos
        .assert_eq(rules::RADIANT_COURIER_SPOTS.slots[0]);
    s.observe(dire_cour)
        .pos
        .assert_eq(rules::DIRE_COURIER_SPOTS.slots[0]);
    let cour_in_foe = s.require_unit(foe, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Courier
    });
    s.hero(foe).try_move_to(ARENA_WEST).expect_accepted();
    assert_eq!(
        s.server_admission(
            foe,
            Some(cour_in_foe.id()),
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(ARENA_WEST),
            },
            dotaoss_proto::QueueMode::Now
        ),
        Err(RejectReason::NotYourUnit)
    );

    // 2. Fetch stash, preserve stack metadata, deliver within 400u, then turn home.
    s.hero(hero)
        .at(ARENA_WEST)
        .set_gold(10_000)
        .buy(ItemId::MANGO)
        .buy(ItemId::MANGO);
    assert_eq!(s.player(hero).stash_slot(0).unwrap().charges, Some(2));
    let base_cour_regen = s.unit_view(cour).hp_regen;
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier takes Mangos from stash", |srv| {
        srv.unit_view(cour).item_charges(ItemId::MANGO) == 2
    });
    assert!(s.player(hero).stash_item_ids().is_empty());
    assert_eq!(s.unit_view(cour).hp_regen, base_cour_regen);
    let cour_slot = s.unit_view(cour).item_slot(ItemId::MANGO);
    s.unit(cour)
        .try_order(Order::Use {
            slot: cour_slot,
            target: Target::None,
        })
        .expect_any_rejected();

    s.unit(cour).at(arena_east(550));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, ItemId::MANGO, 5.s());
    assert_eq!(s.view(hero).item_charges(ItemId::MANGO), 2);
    let handoff_pos = s.unit_view(cour).pos;
    s.observe(cour).pos.assert_within(
        ARENA_WEST,
        dotaoss_testkit::Interval::data(
            "courier delivery range",
            Fixed::ZERO..=Fixed::from_int(rules::COURIER_HANDOFF_RANGE),
        ),
    );
    s.advance(1.s());
    assert!(s.unit_view(cour).pos.distance_squared(home) < handoff_pos.distance_squared(home));

    // 3. Cannot collect stash from enemy fountain.
    s.hero(hero).buy(ItemId::BOOTS);
    s.unit(cour).at(offset(dire_f, -200, -200));
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.advance(300.ms());
    assert!(!s.unit_view(cour).has_item(ItemId::BOOTS));
    assert!(s.player(hero).stash_item_ids().contains(&ItemId::BOOTS));

    // 4. Empty errand sends courier home; Burst/Shield keep delivery tracking; Stop cancels.
    s.unit(cour).at(arena_east(-200));
    s.hero(hero).sell(ItemId::BOOTS);
    let c_pos0 = s.unit_view(cour).pos;
    s.courier_cast(hero, AbilityId::DELIVER);
    s.advance(1.s());
    assert!(s.unit_view(cour).pos.distance_squared(home) < c_pos0.distance_squared(home));

    let home_stand = s.fountain_stand_pos(Team::Radiant);
    let gloves = item("item_gloves");
    s.hero(hero).level(20).buy(gloves);
    s.unit(cour).at(home_stand);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    wait_courier_has(&mut s, cour, gloves);
    s.unit(cour).at(arena_east(-700));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.courier_cast(hero, AbilityId::BURST);
    s.courier_cast(hero, AbilityId::SHIELD);
    s.hero(hero).move_to(arena_east(400));
    s.wait_for_item(hero, gloves, 8.s());

    s.hero(hero).at(ARENA_WEST).buy(ItemId::BELT);
    s.unit(cour).at(home);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    wait_courier_has(&mut s, cour, ItemId::BELT);
    s.unit(cour).at(arena_east(-700));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.advance(200.ms());
    s.unit(cour).stop();
    let stopped_pos = s.unit_view(cour).pos;
    s.advance(500.ms());
    assert_eq!(s.unit_view(cour).pos, stopped_pos);
    assert!(s.unit_view(cour).has_item(ItemId::BELT));
}

#[test]
fn courier_delivery_backpack_no_regen_tp_bypass_and_full_courier_merge() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .gold(50_000)
            .items([ItemId::IRON_BRANCH; 6]),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .fixed_respawn(20.s())
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);

    // 1. Delivery to backpack adds no hero HP regen.
    let regen_before = s.view(hero).hp_regen;
    s.hero(hero).buy(ItemId::MANGO);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    wait_courier_has(&mut s, cour, ItemId::MANGO);
    s.unit(cour).at(arena_east(-100));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, ItemId::MANGO, 4.s());
    assert!(s.view(hero).backpack_item_ids().contains(&ItemId::MANGO));
    assert_eq!(s.view(hero).hp_regen, regen_before);

    // 2. Full hero (9/9) keeps undeliverable Boots on courier while TP scroll still reaches TP slot.
    s.hero(hero).items(&[ItemId::IRON_BRANCH; 2]);
    assert_eq!(s.view(hero).items.iter().flatten().count(), 9);
    let tp_before = s.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    s.unit(cour).at(home);
    s.hero(hero)
        .buy(ItemId::BOOTS)
        .buy(ItemId::TOWN_PORTAL_SCROLL);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    wait_courier_has(&mut s, cour, ItemId::TOWN_PORTAL_SCROLL);
    s.unit(cour).at(arena_east(-100));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_until(4.s(), "TP reaches full hero's TP slot", |srv| {
        srv.view(hero).item_charges(ItemId::TOWN_PORTAL_SCROLL) == tp_before + 1
    });
    assert!(s.unit_view(cour).has_item(ItemId::BOOTS));

    // 3. Full courier (9/9) takes a later stash stack that merges past one that does not fit.
    s.unit(cour).at(home);
    for _ in 0..7 {
        s.hero(hero).buy(ItemId::IRON_BRANCH);
        s.courier_cast(hero, AbilityId::TAKE_STASH);
        s.advance(100.ms());
    }
    s.hero(hero).buy(ItemId::MANGO);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier full (9 slots) with Mango", |srv| {
        srv.unit_view(cour).items.iter().flatten().count() == 9
    });
    let gloves = item("item_gloves");
    s.hero(hero).buy(gloves).buy(ItemId::MANGO);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    s.wait_until(2.s(), "courier merges Mango past Gloves", |srv| {
        srv.unit_view(cour).item_charges(ItemId::MANGO) == 2
    });
    assert!(s.player(hero).stash_item_ids().contains(&gloves));
}

#[test]
fn courier_combine_locked_cargo_skipped_by_return_delivery_and_owner_death() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).gold(50_000),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .fixed_respawn(20.s())
    .build();
    s.start_game();
    let cour = s.courier_unit(hero);
    let gloves = item("item_gloves");

    s.hero(hero).buy(ItemId::BOOTS).buy(gloves);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    wait_courier_has(&mut s, cour, gloves);

    // Lock Boots -> RETURN_STASH stashes Gloves, skips locked Boots.
    s.unit(cour).set_combine_lock(ItemId::BOOTS, true);
    s.courier_cast(hero, AbilityId::COURIER_RETURN_STASH);
    s.wait_until(2.s(), "unlocked Gloves returned to stash", |srv| {
        srv.player(hero).stash_item_ids().contains(&gloves)
    });
    assert!(s.unit_view(cour).has_item(ItemId::BOOTS));

    // Delivery delivers Gloves and skips locked Boots.
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    wait_courier_has(&mut s, cour, gloves);
    s.unit(cour).at(arena_east(-100));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.wait_for_item(hero, gloves, 4.s());
    assert!(s.unit_view(cour).has_item(ItemId::BOOTS));

    // Owner death: courier returns unlocked Belt to stash, keeps locked Boots aboard.
    let home = s.fountain_stand_pos(Team::Radiant);
    s.unit(cour).at(home);
    s.hero(hero).buy(ItemId::BELT);
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    wait_courier_has(&mut s, cour, ItemId::BELT);
    s.unit(cour).at(offset(home, 500, 500));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.hero(foe).destroy(hero);
    s.wait_death(hero);
    s.wait_until(6.s(), "unlocked Belt stashed after owner death", |srv| {
        srv.player(hero).stash_item_ids().contains(&ItemId::BELT)
    });
    assert!(s.unit_view(cour).has_item(ItemId::BOOTS));
}

#[test]
fn courier_skips_marked_bottle_holding_rune() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_bottle"),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    let bslot = s.view(hero).item_slot("item_bottle");
    s.hero(hero).sell_slot(bslot);
    assert_eq!(s.view(hero).item_in(bslot).unwrap().selling(), Some(true));

    let rune = s.spawn_rune_visible(hero, RuneKind::AmplifyDamage, ARENA_WEST);
    s.hero(hero).at(offset(rune.pos, -50, 0)).take(rune.id);
    s.wait_until(3.s(), "Bottle stores DD rune", |srv| {
        srv.view(hero)
            .try_item("item_bottle")
            .is_some_and(|v| v.rune.is_some())
    });
    let cour = s.courier_unit(hero);
    s.unit(cour).at(offset(rune.pos, -100, 0));
    s.courier_cast(hero, AbilityId::DELIVER);
    s.advance(1.s());
    assert!(s.view(hero).has_item("item_bottle"));
}

#[test]
fn courier_aegis_restricted_gem_stashed_and_dropped_on_death() {
    let (mut s, [hero, foe]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);
    s.unit(cour).at(home);
    s.hero(hero)
        .at(home)
        .item(ItemId::GEM_OF_TRUE_SIGHT)
        .item("item_aegis");
    let aegis_slot = s.view(hero).item_slot("item_aegis");
    s.hero(hero)
        .try_order(Order::Put {
            slot: aegis_slot,
            target: dotaoss_proto::PutTarget::Unit(cour.id()),
        })
        .expect_rejected(RejectReason::ItemRestricted);

    s.hero(hero).put_item(ItemId::GEM_OF_TRUE_SIGHT, cour);
    wait_courier_has(&mut s, cour, ItemId::GEM_OF_TRUE_SIGHT);
    s.courier_cast(hero, AbilityId::COURIER_RETURN_STASH);
    s.wait_until(2.s(), "Gem stashed", |srv| {
        srv.player(hero)
            .stash_item_ids()
            .contains(&ItemId::GEM_OF_TRUE_SIGHT)
    });
    s.courier_cast(hero, AbilityId::TAKE_STASH);
    wait_courier_has(&mut s, cour, ItemId::GEM_OF_TRUE_SIGHT);

    s.unit(cour).at(ARENA_WEST);
    s.wait_effect_end(cour, EffectId::FOUNTAIN);
    s.hero(foe).at(arena_east(80)).attack(cour);
    wait_courier_dead(&mut s, hero, 3.s());
    assert!(s.view_of(hero).loot_of(ItemId::GEM_OF_TRUE_SIGHT).is_some());
}

#[test]
fn courier_speed_scaling_fountain_linger_flying_disjoint_burst_shield_and_abilities() {
    let (mut s, [hero, foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::LINA).east(450)]).build();
    let home = s.fountain_stand_pos(Team::Radiant);
    let cour = s.courier_unit(hero);

    // 1. 550 MS at fountain and during 3s linger.
    assert_eq!(
        s.unit_view(cour).move_speed,
        Fixed::from_int(rules::COURIER_FOUNTAIN_SPEED)
    );
    s.unit(cour).at(ARENA_WEST);
    assert_eq!(
        s.unit_view(cour).move_speed,
        Fixed::from_int(rules::COURIER_FOUNTAIN_SPEED)
    );
    s.wait_effect_end(cour, EffectId::FOUNTAIN);
    let ms_l1 = s.unit_view(cour).move_speed;
    assert_eq!(ms_l1, Fixed::from_int(rules::COURIER_MOVE_SPEED));

    // 2. +10 MS per hero level; level 4 flight upgrade disjoints incoming attacks.
    s.hero(hero).level(3);
    assert_eq!(s.unit_view(cour).move_speed, ms_l1 + Fixed::from_int(20));
    let hp_before = s.unit_view(cour).hit_health.unwrap();
    s.hero(foe).attack(cour).until_launched();
    s.hero(hero).level(4);
    s.advance(1.s());
    assert_eq!(s.unit_view(cour).hit_health.unwrap(), hp_before);

    // 3. Burst at L10 (+50% uncapped) and Shield at L20 (invulnerable); unlearnable with points.
    s.unit(cour)
        .try_order(Order::Learn {
            slot: AbilitySlot::of::<2>(),
        })
        .expect_any_rejected();
    s.unit(cour)
        .try_cast(AbilityId::BURST)
        .expect_any_rejected();
    s.hero(hero).level(10);
    let ms_l10 = s.unit_view(cour).move_speed;
    assert_eq!(ms_l10, ms_l1 + Fixed::from_int(90));
    s.courier_cast(hero, AbilityId::BURST);
    let expected_burst = Fixed::from_int(ms_l10.to_int() * 150 / 100);
    assert!(s.unit_view(cour).move_speed >= expected_burst - Fixed::ONE);

    s.unit(cour)
        .try_cast(AbilityId::SHIELD)
        .expect_any_rejected();
    s.hero(hero).level(20);
    let hp_sh = s.unit_view(cour).hit_health.unwrap();
    s.hero(foe).attack(cour).until_launched();
    s.courier_cast(hero, AbilityId::SHIELD);
    s.advance(1.s());
    s.hero(foe).hold();
    assert_eq!(s.unit_view(cour).hit_health.unwrap(), hp_sh);

    // Fountain invulnerability protects courier once shield expires.
    s.unit(cour).at(home);
    s.advance(2.5.s());
    let hp_f = s.unit_view(cour).hit_health.unwrap();
    s.hero(foe)
        .at(offset(home, 400, 0))
        .invulnerable(true)
        .attack(cour);
    s.advance(1.2.s());
    assert_eq!(s.unit_view(cour).hit_health.unwrap(), hp_f);
}

#[test]
fn courier_spell_immunity_ranged_melee_pips_bounty_respawn_and_privacy() {
    let (mut s, [hero, foe_melee, ally, foe_ranged]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(5).gold(5000),
        Seat::dire(HeroId::PUDGE).east(120),
        Seat::rad(HeroId::LINA).offset(0, 200),
        Seat::dire(HeroId::LINA)
            .east(350)
            .learn(AbilityId::DRAGON_SLAVE, 4),
    ])
    .build();
    let cour = s.courier_unit(hero);
    let home = s.fountain_stand_pos(Team::Radiant);
    s.unit(cour).at(home);
    s.hero(hero)
        .at(home)
        .buy(ItemId::BOOTS)
        .put_item(ItemId::BOOTS, cour);
    wait_courier_has(&mut s, cour, ItemId::BOOTS);
    s.hero(hero).at(ARENA_WEST);
    s.unit(cour).at(arena_east(60));
    s.wait_effect_end(cour, EffectId::FOUNTAIN);

    // 1. Spells deal 0 damage to courier.
    let hp0 = s.unit_view(cour).hit_health.unwrap();
    let cour_pos = s.unit_view(cour).pos;
    s.hero(foe_ranged)
        .cast_on(AbilityId::DRAGON_SLAVE, cour_pos)
        .until_cast();
    s.advance(500.ms());
    assert_eq!(s.unit_view(cour).hit_health.unwrap(), hp0);

    // 2. Ranged hero takes half pips; melee hero finishes it -> team bounty, respawn timer & privacy.
    s.hero(foe_ranged).attack(cour).until_hit();
    let hp_r = s.unit_view(cour).hit_health.unwrap();
    assert!(hp_r < hp0 && hp_r > Fixed::ZERO);

    let (f1_g0, f2_g0) = (s.player(foe_melee).gold(), s.player(foe_ranged).gold());
    s.hero(foe_melee).attack(cour);
    wait_courier_dead(&mut s, hero, 3.s());

    let expected_bounty = rules::COURIER_TEAM_BOUNTY + rules::COURIER_TEAM_BOUNTY_PER_LEVEL * 4;
    assert!(s.player(foe_melee).gold() - f1_g0 >= expected_bounty);
    assert!(s.player(foe_ranged).gold() - f2_g0 >= expected_bounty);
    let expected_resp =
        f64::from(rules::COURIER_RESPAWN_SECONDS + rules::COURIER_RESPAWN_SECONDS_PER_LEVEL * 5)
            .s();
    let own_resp = s.player(hero).courier_respawn();
    assert!(own_resp >= expected_resp - 2.s() && own_resp <= expected_resp + 1.s());
    assert_eq!(s.player(hero).dead_courier_item_ids(), vec![ItemId::BOOTS]);
    assert!(
        s.view_of(ally)
            .seat_player(hero)
            .unwrap()
            .courier_respawn_left()
            .is_some()
    );
    assert_eq!(
        s.view_of(foe_melee)
            .seat_player(hero)
            .unwrap()
            .courier_respawn_left(),
        None
    );

    let reborn = s.wait_for_courier_respawn(hero, expected_resp + 3.s());
    assert_eq!(s.player(hero).courier_respawn_left(), None);
    assert!(s.unit_view(reborn).has_item(ItemId::BOOTS));
}

#[test]
fn courier_creep_illusion_eighth_pips_and_max_hp_modifier_scaling() {
    let (mut s, [hero, foe]) = TestServer::arena_duel(HeroId::SVEN, HeroId::SVEN);
    let cour = s.courier_unit(hero);
    s.unit(cour).at(ARENA_WEST);
    s.wait_effect_end(cour, EffectId::FOUNTAIN);
    let full_pips = s.unit_view(cour).hit_health.unwrap();

    let kobold = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, arena_east(70));
    s.unit(kobold).attack(cour).until_hit();
    let creep_pip = full_pips - s.unit_view(cour).hit_health.unwrap();
    assert!(creep_pip > Fixed::ZERO && creep_pip * Fixed::from_int(8) == full_pips);

    s.hero(foe).at(arena_east(120)).item(ItemId::MANTA);
    let ill = s.spawn_manta_illusions(foe)[0];
    let before_ill = s.unit_view(cour).hit_health.unwrap();
    s.unit(ill).attack(cour).until_hit();
    assert_eq!(
        before_ill - s.unit_view(cour).hit_health.unwrap(),
        creep_pip
    );

    let before_mod = s.unit_view(cour).hit_health.unwrap();
    s.hero(hero).apply_modifier(
        cour,
        ModifierSpec {
            max_hp: 15_000,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    assert!(s.unit_view(cour).hit_health.unwrap() >= before_mod);
}

#[test]
fn flying_courier_blocked_by_map_edge_flight_blockers() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(5),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let cour = s.courier_unit(axe);
    s.expect_status(cour, StatusFlags::FLYING_MOVEMENT);
    s.unit(cour).move_to(Vec2::from_ints(100, 100));
    s.advance(8.s());
    let pos = s.unit_view(cour).pos;
    assert!(pos.x.to_int() > 500 || pos.y.to_int() > 500);
}

#[test]
fn courier_main_slot_ticks_item_cooldown_at_full_rate() {
    let (mut s, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).item(ItemId::BLINK_DAGGER),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    let cour = s.courier_unit(axe);
    let blink_to = offset(s.view(axe).pos, 300, 0);
    s.hero(axe)
        .use_item_on(ItemId::BLINK_DAGGER, blink_to)
        .until_cast();
    let axe_pos = s.view(axe).pos;
    s.unit(cour).move_to(axe_pos);
    s.wait_within_timeout(cour, axe_pos, 140, 3.s());
    s.hero(axe).put_item(ItemId::BLINK_DAGGER, cour);
    wait_courier_has(&mut s, cour, ItemId::BLINK_DAGGER);

    let cd_start = s.unit_view(cour).item_cooldown(ItemId::BLINK_DAGGER);
    s.advance(2.s());
    let cd_end = s.unit_view(cour).item_cooldown(ItemId::BLINK_DAGGER);
    assert_eq!(cd_start - cd_end, 2.s(), "courier main slot ticks at 1.0x");
}

#[test]
fn courier_cargo_slots_abilities_spawn_angles_and_level_30_speed() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).item(ItemId::IRON_BRANCH),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    let (rad_c, dire_c) = (s.courier_unit(axe), s.courier_unit(sven));
    assert_eq!(s.unit_view(rad_c).items.len(), 9);
    assert!(
        s.unit_view(rad_c).facing != Angle::default()
            || s.unit_view(dire_c).facing != Angle::default()
    );
    let shown = shown_bar(&s, rad_c);
    for key in LIVE_COURIER_BAR {
        assert!(shown.contains(&key), "{key} is not on the bar: {shown:?}");
    }
    const { assert!(COURIER.ancient) };
    assert!(!kind_def(UnitKind::Courier).struck_by_area_spells);

    // Live: 290 and 10 a level, half as much again under Speed Burst.
    s.hero(axe).level(30);
    assert_eq!(s.unit_view(rad_c).move_speed, Fixed::from_int(580));
    s.unit(rad_c).cast(AbilityId::BURST);
    assert_eq!(s.unit_view(rad_c).move_speed, Fixed::from_int(870));
}

/// The buttons `npc_dota_courier` shows on live Dota 7.42a (build 7029), slot by slot
/// (`GetAbilityByIndex` + `IsHidden`): the same at every level from 1 to 30, at home and away,
/// with and without cargo.
const LIVE_COURIER_BAR: [&str; 7] = [
    "courier_take_stash_items",
    "courier_go_to_secretshop",
    "courier_return_stash_items",
    "courier_burst",
    "courier_transfer_items",
    "courier_shield",
    "courier_autodeliver",
];

fn shown_bar(s: &TestServer, courier: UnitHandle) -> Vec<&'static str> {
    s.unit_view(courier)
        .as_view()
        .abilities
        .iter()
        .filter(|a| a.visible())
        .filter_map(|a| ability_def(a.id).map(|d| d.key))
        .collect()
}

#[test]
#[ignore = "pv3 RED: the courier's bar has courier_return_to_base, which live's courier does not hold, and another order: live shows take stash, secret shop, return stash, burst, transfer, shield, autodeliver; dotaoss take stash, return to base, burst, transfer, shield, secret shop, autodeliver, return stash"]
fn courier_shows_the_seven_buttons_of_its_script_in_order() {
    let (mut s, [axe, _]) = TestServer::fountain_duel(HeroId::AXE, HeroId::SVEN);
    s.start_game();
    let courier = s.courier_unit(axe);
    // Control: the first button is the same.
    assert_eq!(shown_bar(&s, courier)[0], LIVE_COURIER_BAR[0]);
    assert_eq!(shown_bar(&s, courier), LIVE_COURIER_BAR);
}

#[test]
fn courier_speed_burst_castable_while_hasted() {
    let (mut s, [ds, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::DARK_SEER)
                .level(12)
                .learn(AbilityId::SURGE, 4)
                .refresh(),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    let cour = s.courier_unit(ds);
    // The fountain's aura keeps a courier invulnerable, which Surge cannot target: both stand
    // outside it.
    s.hero(ds).at(Vec2::from_ints(7500, 7500));
    s.unit(cour).at(Vec2::from_ints(7600, 7500));
    s.wait_until(3.s(), "courier left the fountain's shelter", |s| {
        s.unit_view(cour).statuses.bits & StatusFlags::INVULNERABLE == 0
    });
    s.hero(ds).cast_on(AbilityId::SURGE, cour);
    s.wait_until(1.s(), "courier hasted by Surge", |s| {
        s.unit_view(cour).activity.modifiers.bits & ActivityFlags::HASTE != 0
    });
    s.unit(cour).cast(AbilityId::BURST);
    assert!(
        s.unit_view(cour)
            .ability_cooldown_remaining(AbilityId::BURST)
            > 115.s()
    );
}

#[test]
fn courier_outside_fountain_has_zero_hp_regen_near_flagbearer() {
    let (mut s, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).at(ARENA_WEST).level(15),
            Seat::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.set_game_time(119);
    let fb = s.wait_spawn_within(axe, 3.s(), "Radiant Flagbearer spawns", |u| {
        u.kind == UnitKind::CreepFlagbearer && u.team == Team::Radiant
    });
    let cour = s.courier_unit(axe);
    s.unit(cour)
        .order(Order::Move {
            target: dotaoss_proto::NavTarget::Unit(fb.id()),
        })
        .cast(AbilityId::BURST);
    s.wait_until(25.s(), "courier reaches Flagbearer outside fountain", |s| {
        s.unit_view(cour)
            .pos
            .within(s.unit_view(fb).pos, Fixed::from_int(300))
            && !s.unit_view(cour).has_effect(EffectId::FOUNTAIN)
    });
    s.advance(500.ms());
    assert_eq!(s.unit_view(cour).hp_regen, Fixed::ZERO);
}

#[test]
fn full_stash_overflows_home_shop_purchase_to_courier() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).gold(5000),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    for _ in 0..6 {
        s.hero(axe).buy(ItemId::IRON_BRANCH);
    }
    assert_eq!(s.player(axe).stash_item_ids().len(), 6);
    let cour = s.courier_unit(axe);
    s.hero(axe)
        .try_order(Order::Buy {
            item: ItemId::BOOTS,
        })
        .expect_accepted();
    assert!(s.unit_view(cour).has_item(ItemId::BOOTS));
}

#[test]
fn undropped_rapier_transfers_to_courier() {
    let (mut s, [axe, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).item("item_rapier"),
            Seat::dire(HeroId::SVEN),
        ])
        .build();
    let cour = s.courier_unit(axe);
    let rap = s.view(axe).item_slot("item_rapier");
    s.hero(axe)
        .try_order(Order::Put {
            slot: rap,
            target: dotaoss_proto::PutTarget::Unit(cour.id()),
        })
        .expect_accepted();
}

#[test]
fn courier_delivery_to_full_bag_auto_combines_recipe() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .gold(2000)
            .items([item("item_gauntlets"), ItemId::CIRCLET])
            .items([ItemId::IRON_BRANCH; 7]),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    assert!(s.view(axe).items.iter().all(Option::is_some));
    s.hero(axe).buy("item_recipe_bracer");
    s.courier_cast(axe, AbilityId::TAKE_STASH);
    s.wait_for_item(axe, ItemId::BRACER, 35.s());
}

#[test]
fn courier_delivery_skips_combine_locked_and_teammate_items() {
    let (mut s, [axe, sven, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE).item(ItemId::BOOTS),
            Seat::rad(HeroId::SVEN).item(ItemId::CIRCLET),
            Seat::dire(HeroId::LINA),
        ])
        .build();
    let cour = s.courier_unit(axe);
    let cour_for_sven = s.require_unit(sven, |u| {
        u.kind == UnitKind::Courier && u.owner == Some(SlotId::of::<0>())
    });
    s.hero(axe).put_item(ItemId::BOOTS, cour);
    s.hero(sven).put_item(ItemId::CIRCLET, cour_for_sven);
    s.wait_until(3.s(), "courier holds both items", |s| {
        s.unit_view(cour).items.iter().flatten().count() == 2
    });
    s.unit(cour).set_combine_lock(ItemId::BOOTS, true);
    s.courier_cast(axe, AbilityId::DELIVER);
    s.advance(1.s());
    assert!(!s.view(axe).has_item(ItemId::BOOTS) && !s.view(axe).has_item(ItemId::CIRCLET));
}

#[test]
fn courier_keeps_delivering_during_aegis_reincarnation() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .gold(2000)
            .item("item_aegis"),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.hero(axe).buy(ItemId::BOOTS);
    let cour = s.courier_unit(axe);
    s.courier_cast(axe, AbilityId::TAKE_STASH);
    s.wait_within_timeout(cour, ARENA_WEST, 800, 30.s());
    let dist_before = s.unit_view(cour).pos.distance_squared(ARENA_WEST);
    s.hero(sven).destroy(axe);
    s.advance(1.5.s());
    assert!(s.unit_view(cour).pos.distance_squared(ARENA_WEST) < dist_before);
    s.wait_until(10.s(), "Boots delivered after Aegis reincarnation", |s| {
        s.is_alive(axe) && s.view(axe).has_item(ItemId::BOOTS)
    });
}

#[test]
fn courier_keeps_undelivered_cargo_when_living_hero_bag_is_full() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .gold(2000)
            .items([ItemId::IRON_BRANCH; 9]),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.hero(axe).buy(ItemId::BOOTS);
    let cour = s.courier_unit(axe);
    s.courier_cast(axe, AbilityId::TAKE_STASH);
    s.wait_within_timeout(cour, ARENA_WEST, 420, 30.s());
    let rad_f = s.fountain_pos(Team::Radiant);
    s.wait_within_timeout(cour, rad_f, 1100, 30.s());
    s.advance(1.s());
    assert!(s.unit_view(cour).has_item(ItemId::BOOTS));
    assert!(s.player(axe).stash_item_ids().is_empty());
}

#[test]
fn courier_stash_access_policy_in_enemy_fountain_is_consistent() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(20).gold(2000),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.hero(axe).buy(ItemId::BOOTS);
    let cour = s.courier_unit(axe);
    let dire_f = offset(s.fountain_pos(Team::Dire), -500, -500);
    s.unit(cour).cast(AbilityId::SHIELD);
    s.unit(cour).at(dire_f).cast(AbilityId::TAKE_STASH);
    s.advance(150.ms());
    let grabbed = s.unit_view(cour).has_item(ItemId::BOOTS);
    let swap_ok = s
        .unit(cour)
        .try_order(Order::Swap {
            from: ItemSlot::of::<9>(),
            to: ItemSlot::of::<0>(),
        })
        .is_accepted();
    assert_eq!(grabbed, swap_ok);
}

#[test]
fn marci_special_delivery_raises_courier_level_and_respawn_time() {
    let (mut s, [marci, sven]) = TestServer::arena_duel(HeroId::MARCI, HeroId::SVEN);
    let cour = s.courier_unit(marci);
    assert_eq!(s.unit_view(cour).level, 4);
    let cour_foe = s.require_unit(sven, |u| {
        u.kind == UnitKind::Courier && u.team == Team::Radiant
    });
    s.hero(sven).destroy(cour_foe);
    let resp = s.player(marci).courier_respawn();
    assert!(
        (63.3.s()..=65.1.s()).contains(&resp),
        "expected ~65s courier respawn, got {resp:?}"
    );
}

#[test]
fn spirit_bear_one_shots_fragile_courier() {
    let (mut s, [ld, sven]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).max_abilities(),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR);
    let bear = s.wait_spawn_within(ld, 2.s(), "Spirit Bear spawns", |u| {
        u.kind == UnitKind::CreepHero
    });
    let cour = s.courier_unit(sven);
    let bear_pos = s.unit_view(bear).pos;
    s.unit(cour).at(offset(bear_pos, 90, 0));
    s.wait_for_effect_end(cour, EffectId::FOUNTAIN, 4.5.s());
    let cour_rad = s.require_unit(ld, |u| u.kind == UnitKind::Courier && u.team == Team::Dire);
    s.unit(bear).attack(cour_rad);
    wait_courier_dead(&mut s, sven, 1.1.s());
}

#[test]
fn shadow_fiend_courier_kill_adds_zero_cs_and_souls() {
    let (mut s, [sf, sven]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .item("item_moon_shard"),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST).level(15),
    ])
    .build();
    let cour = s.courier_unit(sven);
    s.unit(cour).at(arena_east(150));
    s.wait_for_effect_end(cour, EffectId::FOUNTAIN, 4.5.s());
    let lh0 = s.player(sf).creep_score().map_or(0, |cs| cs.last_hits);
    let souls0 = s.view(sf).effect_stack_count(EffectId::SOULS);
    let cour_rad = s.require_unit(sf, |u| u.kind == UnitKind::Courier && u.team == Team::Dire);
    s.hero(sf).attack(cour_rad);
    wait_courier_dead(&mut s, sven, 4.s());
    assert_eq!(s.player(sf).creep_score().map_or(0, |cs| cs.last_hits), lh0);
    assert_eq!(s.view(sf).effect_stack_count(EffectId::SOULS), souls0);
}

#[test]
fn riki_courier_kill_announces_killer_and_grants_cloak_and_dagger_xp() {
    let (mut s, [riki, sven]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(6)
            .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST).level(15),
    ])
    .build();
    let cour = s.courier_unit(sven);
    s.unit(cour).at(arena_east(120));
    s.wait_for_effect_end(cour, EffectId::FOUNTAIN, 4.5.s());
    let xp0 = s.player(riki).xp();
    let cour_rad = s.require_unit(riki, |u| {
        u.kind == UnitKind::Courier && u.team == Team::Dire
    });
    let log = s.measure(riki, |s| {
        s.hero(riki).attack(cour_rad);
        wait_courier_dead(s, sven, 3.s());
    });
    log.deaths().by_killer_seat(riki).assert_any();
    assert!(s.player(riki).xp() > xp0);
}

#[test]
fn courier_autodeliver_toggle_persists_across_manual_move_orders() {
    // Live Dota 7.42a build 7029: courier_autodeliver is a toggle/autocast mode that stays on
    // across manual MoveTo orders until explicitly toggled off.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).at(ARENA_WEST),
        Seat::dire(HeroId::AXE).east(1400),
    ])
    .passive()
    .build();

    let cour = s.bind_courier(hero);
    s.unit(cour).at(ARENA_WEST + Vec2::from_ints(120, 0));
    s.advance(100.ms());
    s.observe(cour)
        .ability(AbilityId::COURIER_AUTODELIVER)
        .on
        .assert_false();

    s.unit(cour).cast(AbilityId::COURIER_AUTODELIVER);
    s.advance(100.ms());
    s.observe(cour)
        .ability(AbilityId::COURIER_AUTODELIVER)
        .on
        .assert_true();

    // A manual move order does not turn auto-deliver off.
    s.unit(cour).move_to(ARENA_WEST + Vec2::from_ints(300, 0));
    s.advance(500.ms());
    s.observe(cour)
        .ability(AbilityId::COURIER_AUTODELIVER)
        .on
        .assert_true();

    // Toggling off clears the persistent auto-deliver mode.
    s.unit(cour).cast(AbilityId::COURIER_AUTODELIVER);
    s.advance(100.ms());
    s.observe(cour)
        .ability(AbilityId::COURIER_AUTODELIVER)
        .on
        .assert_false();
}

/// On a stack of its own: unoptimised, the copy that `courier_autodeliver_needs_no_stack_for_the_item_table`
/// pins takes more than the 2 MiB a test has, and an overflow ends every other test of the binary.
#[test]
fn courier_autodeliver_fetches_stash_delivers_and_handles_subsequent_purchases() {
    let name = std::thread::current().name().map(str::to_owned);
    std::thread::Builder::new()
        .name(name.expect("a test runs on a thread of its name"))
        .stack_size(8 << 20)
        .spawn(autodeliver_fetches_delivers_and_goes_on_with_later_purchases)
        .expect("a thread for the scenario")
        .join()
        .expect("the scenario holds");
}

/// Runs `test` of this binary by itself on a stack of `bytes` and tells whether it passed.
fn passes_on_a_stack_of(bytes: usize, test: &str) -> bool {
    std::process::Command::new(std::env::current_exe().expect("this binary"))
        .args(["--exact", "--include-ignored", test])
        .env("RUST_MIN_STACK", bytes.to_string())
        .env(AUTODELIVER_ITSELF, "1")
        .output()
        .expect("this binary runs again")
        .status
        .success()
}

/// Set for the run that is to go through the scenario instead of asking whether it fits.
const AUTODELIVER_ITSELF: &str = "DOTAOSS_COURIER_AUTODELIVER_ITSELF";

/// To find whether something from the stash completes a recipe, the courier's auto-deliver walks a copy of
/// all 367 items, laid on the stack each time. Optimised it takes 500 to 700 kB, where no other order
/// of the courier takes 200; unoptimised 3 to 4 MB, and a match server on a usual stack of 2 MiB dies.
#[test]
#[ignore = "pv3 RED: switching the courier's auto-deliver on copies the whole item table to the stack: a stack of 500 kB carries every other courier order and overflows on this one, in every build"]
fn courier_autodeliver_needs_no_stack_for_the_item_table() {
    const STACK: usize = 500_000;
    if std::env::var_os(AUTODELIVER_ITSELF).is_some() {
        return autodeliver_fetches_delivers_and_goes_on_with_later_purchases();
    }
    // Control: auto-deliver switched on with nothing in the stash fits.
    assert!(passes_on_a_stack_of(
        STACK,
        "courier::courier_autodeliver_toggle_persists_across_manual_move_orders"
    ));
    assert!(passes_on_a_stack_of(
        STACK,
        "courier::courier_autodeliver_needs_no_stack_for_the_item_table"
    ));
}

fn autodeliver_fetches_delivers_and_goes_on_with_later_purchases() {
    // Live Dota 7.42a build 7029: enabling courier_autodeliver automatically picks up stash items,
    // delivers them to the owner, and on returning to base automatically fetches newly stashed
    // purchases; toggling off stops further auto-deliveries; full bags do not thrash.
    let (mut s, [hero, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::SVEN)
                .level(10)
                .gold(5000)
                .at(Vec2::from_ints(5000, 5000)),
            Seat::dire(HeroId::AXE),
        ])
        .build();
    let cour = s.courier_unit(hero);
    let home = s.unit_view(cour).pos;

    // 1. Purchase goes to stash while hero is away; with autodeliver OFF courier stays home.
    s.hero(hero).buy(ItemId::IRON_BRANCH);
    s.advance(1.s());
    assert!(s.unit_view(cour).pos == home);
    assert!(!s.view(hero).has_item(ItemId::IRON_BRANCH));

    // 2. Toggle autodeliver ON via Order::ToggleAuto -> automatically fetches & delivers branch.
    s.unit(cour).toggle_auto(AbilityId::COURIER_AUTODELIVER);
    s.observe(cour)
        .ability(AbilityId::COURIER_AUTODELIVER)
        .on
        .assert_true();
    wait_courier_has(&mut s, cour, ItemId::IRON_BRANCH);

    // 3. Purchase gauntlets while courier is mid-flight -> courier finishes branch delivery,
    //    returns to base, and automatically fetches + delivers gauntlets too.
    let gauntlets = item("item_gauntlets");
    s.hero(hero).buy(gauntlets);
    s.wait_until(12.s(), "hero receives first auto-delivered item", |srv| {
        srv.view(hero).has_item(ItemId::IRON_BRANCH)
    });
    s.wait_until(20.s(), "hero receives second auto-delivered item", |srv| {
        srv.view(hero).has_item(gauntlets)
    });
    s.observe(cour)
        .ability(AbilityId::COURIER_AUTODELIVER)
        .on
        .assert_true();

    // 4. Wait until courier returns home, toggle autodeliver OFF, buy circlet -> stays in stash.
    s.wait_until(12.s(), "courier returns home", |srv| {
        srv.unit_view(cour).pos.within(home, Fixed::from_int(32))
    });
    s.unit(cour).toggle_auto(AbilityId::COURIER_AUTODELIVER);
    s.observe(cour)
        .ability(AbilityId::COURIER_AUTODELIVER)
        .on
        .assert_false();
    s.hero(hero).buy(ItemId::CIRCLET);
    s.advance(2.s());
    assert!(!s.view(hero).has_item(ItemId::CIRCLET));
    assert!(!s.unit_view(cour).has_item(ItemId::CIRCLET));

    // 5. Full-bag safety: fill all 9 slots on hero with branches, leave circlet in stash,
    //    toggle autodeliver ON -> courier must not endlessly loop back and forth to a full hero.
    for _ in 0..7 {
        s.hero(hero).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(
        s.view(hero).items.iter().filter(|it| it.is_some()).count(),
        9
    );
    s.unit(cour).cast(AbilityId::COURIER_AUTODELIVER);
    s.advance(4.s());
    assert!(
        s.unit_view(cour).pos.within(home, Fixed::from_int(250)),
        "auto-deliver must not repeatedly fly out to a full-bag hero"
    );
}

#[test]
fn courier_transfer_items_to_other_player_delivers_eligible_items_to_ally_and_rejects_enemy() {
    let (mut s, [sven, lina, axe]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::SVEN)
                .level(10)
                .at(Vec2::from_ints(5000, 5000)),
            Seat::rad(HeroId::LINA)
                .level(10)
                .at(Vec2::from_ints(7200, 7200)),
            Seat::dire(HeroId::AXE)
                .level(10)
                .at(Vec2::from_ints(8000, 8000)),
        ])
        .build();
    let cour = s.courier_unit(sven);
    let home = s.unit_view(cour).pos;

    // 1. Enemy target is rejected.
    s.unit(cour)
        .try_cast_on(AbilityId::DELIVER, axe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // 2. Load Sven's courier with:
    //    - Sven's Observer Ward (FullyShareable)
    //    - Sven's Bottle (PartiallyShareable)
    //    - Sven's Boots of Speed (NotShareable)
    //    - Lina's Circlet (owned by Lina, dropped and picked up by Sven's courier)
    let boots = item("item_boots");
    s.hero(sven)
        .item(ItemId::OBSERVER_WARD)
        .item(ItemId::BOTTLE)
        .item(boots);
    s.unit(cour).at(Vec2::from_ints(5060, 5000));
    s.advance(100.ms());
    for it in [ItemId::OBSERVER_WARD, ItemId::BOTTLE, boots] {
        let slot = s.view(sven).slot_of(it).expect("sven item slot");
        s.hero(sven).order(Order::Put {
            slot,
            target: dotaoss_proto::PutTarget::Unit(cour.id()),
        });
        wait_courier_has(&mut s, cour, it);
    }

    s.hero(lina).item(ItemId::CIRCLET);
    let drop_spot = Vec2::from_ints(7140, 7200);
    s.hero(lina).drop_item(ItemId::CIRCLET, drop_spot);
    let loot_id = s.view_of(sven).loot[0].id;
    s.unit(cour).at(drop_spot);
    s.advance(100.ms());
    s.unit(cour).take(Target::Unit(loot_id));
    wait_courier_has(&mut s, cour, ItemId::CIRCLET);

    // Park courier far from Lina (>1000u) and cast courier_transfer_items_to_other_player on Lina.
    s.unit(cour).at(Vec2::from_ints(5800, 7200));
    s.advance(100.ms());
    s.unit(cour).cast_on(AbilityId::DELIVER, lina);

    // Courier flies to Lina, hands over ward + bottle + Lina's circlet, keeps Sven's boots,
    // and heads back toward home.
    s.wait_until(
        8.s(),
        "Lina receives eligible items from Sven courier",
        |srv| {
            let lv = srv.view(lina);
            lv.has_item(ItemId::OBSERVER_WARD)
                && lv.has_item(ItemId::BOTTLE)
                && lv.has_item(ItemId::CIRCLET)
        },
    );
    assert!(
        !s.view(lina).has_item(boots),
        "non-shareable owner item must not transfer to another player"
    );
    assert!(
        s.unit_view(cour).has_item(boots),
        "non-shareable item must stay on the courier"
    );
    s.wait_until(4.s(), "courier heads home after ally transfer", |srv| {
        srv.unit_view(cour).pos.distance_squared(home)
            < Vec2::from_ints(6800, 7200).distance_squared(home)
    });

    // 3. Full-bag ally safety: fill Lina's 9 slots and transfer a non-stackable shareable Bottle ->
    //    stays safely on courier without dropping or disappearing.
    s.hero(sven).item(ItemId::BOTTLE);
    let bottle_slot = s.view(sven).slot_of(ItemId::BOTTLE).unwrap();
    s.unit(cour).at(Vec2::from_ints(5060, 5000));
    s.advance(100.ms());
    s.hero(sven).order(Order::Put {
        slot: bottle_slot,
        target: dotaoss_proto::PutTarget::Unit(cour.id()),
    });
    wait_courier_has(&mut s, cour, ItemId::BOTTLE);
    for _ in 0..6 {
        s.hero(lina).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(
        s.view(lina).items.iter().filter(|it| it.is_some()).count(),
        9
    );
    s.unit(cour).at(Vec2::from_ints(7100, 7200));
    s.advance(100.ms());
    s.unit(cour).cast_on(AbilityId::DELIVER, lina);
    s.advance(1.s());
    assert!(
        s.unit_view(cour).has_item(ItemId::BOTTLE),
        "item refused by a full ally bag must remain on the courier"
    );
}

#[test]
fn killing_a_courier_pays_25_plus_5_per_level_minus_one_unreliable_gold_to_enemy_team() {
    // Live Dota 7.42a build 7029 verified: courier kill pays 25 + 5 * (level - 1) unreliable
    // gold to every enemy hero (25g at L1, 45g at L5, 170g at L30).
    for (level, expected_bounty) in [(1u8, 25i32), (5, 45), (30, 170)] {
        let (mut s, [killer, mate, victim]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .all_vision(true)
            .seats([
                Seat::rad(HeroId::SVEN).level(10).at(ARENA_WEST),
                Seat::rad(HeroId::LINA)
                    .level(10)
                    .at(ARENA_WEST + Vec2::from_ints(-1200, 0)),
                Seat::dire(HeroId::AXE).level(level).at(ARENA_EAST),
            ])
            .build();
        let cour = s.courier_unit(victim);
        s.unit(cour).at(ARENA_WEST + Vec2::from_ints(120, 0));
        s.wait_for_effect_end(cour, EffectId::FOUNTAIN, 4.5.s());

        let (k_gold0, k_rel0) = (s.player(killer).gold(), s.player(killer).reliable_gold());
        let (m_gold0, m_rel0) = (s.player(mate).gold(), s.player(mate).reliable_gold());
        let cour_rad = s.require_unit(killer, |u| {
            u.kind == UnitKind::Courier && u.team == Team::Dire
        });
        s.hero(killer).attack(cour_rad);
        wait_courier_dead(&mut s, victim, 3.s());

        assert_eq!(
            s.player(killer).gold() - k_gold0,
            expected_bounty,
            "killer bounty at courier level {level}"
        );
        assert_eq!(
            s.player(killer).reliable_gold(),
            k_rel0,
            "courier bounty must be unreliable gold for killer at level {level}"
        );
        assert_eq!(
            s.player(mate).gold() - m_gold0,
            expected_bounty,
            "teammate bounty at courier level {level}"
        );
        assert_eq!(
            s.player(mate).reliable_gold(),
            m_rel0,
            "courier bounty must be unreliable gold for teammate at level {level}"
        );
    }
}
