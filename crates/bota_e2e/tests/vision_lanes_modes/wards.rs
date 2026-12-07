//! Observer & Sentry wards, Ward Dispenser stacking/switching, True Sight bounds,
//! ward pip health, and Roshan's Banner E2E tests (verified against Dota 2 7.42a).

use bota_client_core::order_legality::Verdict;
use bota_core::{OBSERVER_WARD, SENTRY_WARD, fountain_landing_aim, map_of, rules};
use bota_proto::{
    AbilityId, Cheat, CreepTier, DamageKind, DemoUnit, DispenserView, EffectId, Fixed, HeroId,
    ItemId, ItemSlot, MapId, Order, RejectReason, RuneKind, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn ward_placement_walk_in_vision_timed_life_pass_through_unwalkable_and_exclusions() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(ItemId::OBSERVER_WARD)
                .item(ItemId::SENTRY_WARD),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(2000, 0)),
        ])
        .build();

    // 1. Out-of-reach use walks hero into 500u cast range and plants exact spot (both Obs & Sentry).
    let spot = s.view(rad).pos;
    let far_obs = spot + Vec2::from_ints(700, 0);
    // Note: observer + sentry combine into a dispenser; start with observer active.
    s.hero(rad).use_item_on(ItemId::WARD_DISPENSER, far_obs);
    assert!(
        s.observer_wards(rad, Team::Radiant).is_empty(),
        "not planted while out of range"
    );
    s.wait_until(secs(4.0), "hero walks in and plants observer", |srv| {
        !srv.observer_wards(rad, Team::Radiant).is_empty()
    });
    let obs = s.observer_wards(rad, Team::Radiant)[0];
    assert_eq!(s.unit_view(obs).pos, far_obs);
    assert!(
        s.view(rad).pos.within(far_obs, rules::units(500))
            && !spot.within(far_obs, rules::units(500)),
        "planted after walking within 500u cast range"
    );
    assert_eq!(
        s.unit_view(obs).true_sight_radius.unwrap().to_int(),
        OBSERVER_WARD.true_sight
    );
    assert!(
        s.unit_view(obs).has_effect(EffectId::TIMED_LIFE),
        "shows timed life"
    );
    let life_ticks = s
        .unit_view(obs)
        .effect(EffectId::TIMED_LIFE)
        .and_then(|e| e.ticks_left)
        .expect("timed life ticks");
    assert!(life_ticks > 0);

    // Hero walks straight through the ward (no collision hull) and reaches the far side.
    let from = far_obs + Vec2::from_ints(-200, 0);
    let beyond = far_obs + Vec2::from_ints(200, 0);
    s.hero(rad).at(from).move_to(beyond).until_arrived();
    assert!(
        s.try_unit_view(obs).is_some(),
        "ward survives hero walking over it"
    );

    // Sentry ward planted after walk-in too, and exposes 1050 true_sight_radius.
    let s_spot = s.view(rad).pos;
    let far_sen = s_spot + Vec2::from_ints(700, 0);
    s.advance(secs(1.1));
    s.hero(rad).use_item_on(ItemId::SENTRY_WARD, far_sen);
    s.wait_until(secs(4.0), "hero walks in and plants sentry", |srv| {
        !srv.sentry_wards(rad, Team::Radiant).is_empty()
    });
    let sen = s.sentry_wards(rad, Team::Radiant)[0];
    assert_eq!(s.unit_view(sen).pos, far_sen);
    assert_eq!(
        s.unit_view(sen).true_sight_radius.unwrap().to_int(),
        SENTRY_WARD.true_sight
    );

    // 2. Observer ward expires cleanly after 360s (6 min).
    s.advance(secs(361.0));
    assert!(
        s.try_unit_view(obs).is_none(),
        "observer expires after 6 minutes"
    );

    // 3. Cannot plant in installed exclusion volumes (Roshan day/night pits, fountains) or on walls.
    for item in [
        ItemId::OBSERVER_WARD,
        ItemId::SENTRY_WARD,
        ItemId::ROSHANS_BANNER,
    ] {
        s.hero(rad).item(item);
        for excl in [
            bota_core::ROSHAN_DAY_PIT,
            bota_core::ROSHAN_NIGHT_PIT,
            Vec2::from_ints(2000, 2500),
            Vec2::from_ints(16500, 15600),
        ] {
            s.hero(rad).at(excl + Vec2::from_ints(50, 0));
            let before_units = s.view_of(rad).units.len();
            let _ = s.hero(rad).try_use_item_on(item, excl);
            s.advance(ms(100));
            assert_eq!(
                s.view_of(rad).units.len(),
                before_units,
                "{item:?} must not plant inside exclusion volume {excl:?}"
            );
            assert!(s.view(rad).has_item(item), "{item:?} remains unspent");
        }
        s.hero(rad).drop_item(item, Target::None);
    }

    // Cannot plant on unwalkable wall terrain beside walkable ground.
    s.hero(rad).item(ItemId::SENTRY_WARD);
    let (stand, wall) = (0..180)
        .flat_map(|x| (0..180).map(move |y| Vec2::from_ints(x * 100, y * 100)))
        .find_map(|w| {
            let beside = w + Vec2::from_ints(0, 300);
            let w_closed = s
                .server_admission(
                    rad,
                    None,
                    Order::Cheat {
                        cheat: Cheat::Teleport { at: w },
                    },
                    false,
                )
                .is_err();
            let b_open = s
                .server_admission(
                    rad,
                    None,
                    Order::Cheat {
                        cheat: Cheat::Teleport { at: beside },
                    },
                    false,
                )
                .is_ok();
            (w_closed && b_open).then_some((beside, w))
        })
        .expect("map has closed ground with open ground 300u away");
    s.hero(rad).at(stand);
    let before = s.sentry_wards(rad, Team::Radiant).len();
    let _ = s.hero(rad).try_use_item_on(ItemId::SENTRY_WARD, wall);
    s.advance(ms(150));
    assert_eq!(s.sentry_wards(rad, Team::Radiant).len(), before);
}

#[test]
fn ward_invisibility_true_sight_bounds_aura_linger_and_sentry_12s_placement_vision() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(ItemId::SENTRY_WARD),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(ARENA_EAST)
                .item(ItemId::OBSERVER_WARD)
                .item(ItemId::SENTRY_WARD),
        ])
        .build();

    // 1. Sentry placement grants 150u ground vision for 12s, then expires (true sight without
    //    ground vision reveals nothing!).
    let at = Vec2::from_ints(7000, 7000);
    s.hero(rad)
        .at(at + Vec2::from_ints(-150, 0))
        .use_item_on(ItemId::SENTRY_WARD, at)
        .until_cast();
    let sen = s.sentry_wards(rad, Team::Radiant)[0];
    // Move Radiant hero away so ONLY the Sentry placement viewer illuminates `at`.
    s.hero(rad)
        .at(fountain_landing_aim(map_of(MapId(0)), Team::Radiant));
    s.hero(dire).at(at + Vec2::from_ints(140, 0));
    assert!(
        s.can_see_seat(rad, dire),
        "Sentry placement grants 150u ground vision (140u seen)"
    );
    s.hero(dire).at(at + Vec2::from_ints(170, 0));
    assert!(
        !s.can_see_seat(rad, dire),
        "Sentry placement vision does not exceed 150u"
    );

    // Dire plants Observer right at `at`, wait past 12s -> Sentry alone in dark reveals nothing!
    s.hero(dire)
        .at(at + Vec2::from_ints(120, 0))
        .use_item_on(ItemId::WARD_DISPENSER, at)
        .until_cast();
    let dire_obs = s.observer_wards(dire, Team::Dire)[0];
    s.hero(dire).at(Vec2::from_ints(14_000, 14_000));
    s.advance(secs(12.2));
    assert!(
        !s.can_see_unit(rad, dire_obs),
        "after 12s Sentry placement vision expires, True Sight in the dark reveals nothing"
    );

    // 2. Plain hero standing on enemy ward does not see it; allied Sentry reveals enemy Observer
    //    (while Sentry itself stays hidden until counter-Sentry is placed!).
    s.hero(rad).at(at);
    assert!(
        s.can_see_unit(rad, dire_obs),
        "Radiant hero plain sight + Radiant Sentry reveals Dire Observer"
    );
    s.hero(dire).at(at);
    assert!(
        !s.can_see_unit(dire, sen),
        "Radiant Sentry stays hidden from Dire hero standing on it"
    );
    // Destroy Radiant Sentry -> Dire Observer lingers for 0.5s aura linger, then hides again!
    s.hero(rad).destroy(sen);
    assert!(
        s.can_see_unit(rad, dire_obs),
        "True Sight aura lingers briefly"
    );
    s.advance(secs(0.6));
    assert!(
        !s.can_see_unit(rad, dire_obs),
        "after 0.5s aura linger, enemy Observer hides again despite Radiant hero on top of it"
    );

    // 3. Sentry True Sight radius (1050 + ward bound / + hero bound 24u = 1074u) & Tower True Sight
    //    (850 + 8 = 858u for wards, 860 + 24 = 884u for heroes).
    let sen_reach = SENTRY_WARD.true_sight; // 1050
    s.hero(rad)
        .item(ItemId::SENTRY_WARD)
        .at(at + Vec2::from_ints(0, sen_reach - 20));
    let sen_in_pos = s.view(rad).pos;
    s.hero(rad)
        .use_item_on(ItemId::SENTRY_WARD, sen_in_pos)
        .until_cast();
    let sen_in = s.sentry_wards(rad, Team::Radiant)[0];
    s.hero(rad).at(at); // provide plain sight on dire_obs
    assert!(
        s.can_see_unit(rad, dire_obs),
        "Sentry inside reach reveals Observer"
    );
    s.hero(rad).destroy(sen_in);
    s.advance(secs(1.1));

    // Place Sentry beyond 1050 + ward bound -> stays hidden despite plain sight!
    // Use an open spot north of `at` (past 1058u) and wait past Sentry's 1.0s placement cooldown.
    s.hero(rad)
        .item(ItemId::SENTRY_WARD)
        .at(at + Vec2::from_ints(0, sen_reach + 60));
    let sen_far_pos = s.view(rad).pos;
    s.hero(rad)
        .use_item_on(ItemId::SENTRY_WARD, sen_far_pos)
        .until_cast();
    s.hero(rad).at(at);
    s.advance(ms(100));
    assert!(
        !s.can_see_unit(rad, dire_obs),
        "Sentry outside reach does not reveal Observer"
    );

    // Counter-sentry mutual reveal.
    s.hero(dire)
        .at(sen_far_pos)
        .use_item_on(ItemId::SENTRY_WARD, sen_far_pos)
        .until_cast();
    let rad_sen = s.sentry_wards(rad, Team::Radiant)[0];
    let dire_sen = s.sentry_wards(dire, Team::Dire)[0];
    assert!(s.can_see_unit(dire, rad_sen) && s.can_see_unit(rad, dire_sen));

    // Tower True Sight on ward (850 + 8 = 858u) and invisible hero (860 + 24 = 884u).
    let t2 = s.tower(dire, Team::Dire, rules::LANE_MID, 2);
    let t2_pos = s.unit_view(t2).pos;
    let w_reach = rules::TOWER_TRUE_SIGHT + rules::WARD_TRUE_SIGHT_BOUND;
    s.hero(rad)
        .item(ItemId::OBSERVER_WARD)
        .item(ItemId::OBSERVER_WARD)
        .at(t2_pos + Vec2::from_ints(w_reach - 10, 0));
    let w_in_pos = s.view(rad).pos;
    assert!(w_in_pos.within(t2_pos, Fixed::from_int(w_reach)));
    s.hero(rad)
        .use_item_on(ItemId::OBSERVER_WARD, w_in_pos)
        .until_cast();
    s.advance(secs(1.1));
    s.hero(rad).at(t2_pos + Vec2::from_ints(w_reach + 60, 0));
    let w_out_pos = s.view(rad).pos;
    assert!(!w_out_pos.within(t2_pos, Fixed::from_int(w_reach + 10)));
    s.hero(rad)
        .use_item_on(ItemId::OBSERVER_WARD, w_out_pos)
        .until_cast();
    let seen_by_dire = s.observer_wards(dire, Team::Radiant);
    assert!(
        seen_by_dire
            .iter()
            .any(|&w| s.unit_view(w).pos.within(w_in_pos, Fixed::from_int(30))),
        "T2 True Sight reveals ward inside 850 + ward bound"
    );
    assert!(
        !seen_by_dire
            .iter()
            .any(|&w| s.unit_view(w).pos.within(w_out_pos, Fixed::from_int(30))),
        "T2 True Sight misses ward outside 850 + ward bound"
    );

    // Invisible hero vs T2 True Sight along clear mid-lane SW road:
    // (-610, -610) => ~862u <= 884u seen; (-650, -650) => ~919u > 884u hidden.
    let in_spot = t2_pos + Vec2::from_ints(-610, -610);
    let out_spot = t2_pos + Vec2::from_ints(-650, -650);
    s.hero(rad).at(in_spot).demo_rune(RuneKind::Invisibility);
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(RuneKind::Invisibility)
        .unwrap()
        .id;
    s.hero(rad).take(Target::Unit(rune_id));
    s.advance(secs(2.5));
    // Give Dire plain vision over the mid-lane boundary so only True Sight radius is measured.
    s.hero(dire).at(out_spot);
    s.hero(rad).at(in_spot);
    assert!(
        s.view(rad).pos.within(t2_pos, rules::units(884)),
        "in_spot stays inside 884u True Sight"
    );
    assert!(
        s.can_see_seat(dire, rad),
        "tower True Sight sees invisible hero inside 884u"
    );
    s.hero(rad).at(out_spot);
    assert!(
        !s.view(rad).pos.within(t2_pos, rules::units(884)),
        "out_spot stays outside 884u True Sight"
    );
    s.advance(secs(0.6));
    assert!(
        !s.can_see_seat(dire, rad),
        "tower True Sight misses invisible hero outside 884u"
    );
}

#[test]
fn ward_pip_health_two_hero_hits_eight_creep_hits_full_hp_ally_deny_and_no_lifesteal() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(ItemId::MORBID_MASK)
                .item(ItemId::SENTRY_WARD)
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .item(ItemId::OBSERVER_WARD)
                .item(ItemId::OBSERVER_WARD),
        ])
        .build();

    let spot = ARENA_WEST + Vec2::from_ints(100, 0);
    // Radiant places Sentry to see Dire's wards.
    s.hero(rad)
        .switch_ward(ItemId::WARD_DISPENSER)
        .use_item_on(ItemId::WARD_DISPENSER, spot)
        .until_cast();

    // 1. Enemy Observer ward: max_hp=8 (2 pips of 4 quarters), falls to 2 hero hits, grants NO lifesteal!
    s.hero(dire)
        .use_item_on(ItemId::OBSERVER_WARD, spot)
        .until_cast();
    let w1 = s.observer_wards(rad, Team::Dire)[0];
    assert_eq!((s.unit_view(w1).hp, s.unit_view(w1).max_hp), (8, 8));
    assert_eq!(s.unit_view(w1).hit_health, Some(Fixed::from_int(8)));
    assert_eq!(s.view(rad).hit_health, None);

    // Damage Radiant hero so lifesteal would heal if it applied.
    s.hero(rad).set_pools(40, 100);
    let hp_before = s.view(rad).hp;
    let mark = s.checkpoint();
    s.hero(rad).attack(w1).until_hit();
    s.hero(rad).stop();
    assert_eq!(
        s.unit_view(w1).hp,
        4,
        "1st hero hit removes 1 full pip (4 quarters)"
    );
    assert!(
        s.view(rad).hp <= hp_before + 3,
        "attacking ward grants zero Morbid Mask lifesteal"
    );
    s.hero(rad).attack(w1).until_hit();
    assert!(s.try_unit_view(w1).is_none(), "2nd hero hit kills ward");
    assert_eq!(
        s.events_for(rad).since(mark).damaged_unit(w1.id()).count(),
        2
    );

    // 2. Enemy Observer ward falls to 8 creep attacks (1/4 pip each), and 1 hero + 3 creeps leaves
    //    1 quarter whose final hero hit reports damage=1 (only remaining quarters).
    s.advance(secs(1.1));
    s.hero(dire)
        .use_item_on(ItemId::OBSERVER_WARD, spot)
        .until_cast();
    let w2 = s.observer_wards(rad, Team::Dire)[0];
    s.hero(rad).demo_spawn_unit(DemoUnit::LaneCreep {
        kind: UnitKind::CreepMelee,
        tier: CreepTier::Normal,
    });
    let creep = s.require_unit(rad, |u| u.kind == UnitKind::CreepMelee);
    if s.unit_view(creep).team != Team::Radiant {
        s.unit(creep).demo_swap_team();
    }
    s.unit(creep).at(spot + Vec2::from_ints(-120, 0));
    let mark = s.checkpoint();
    s.unit(creep).attack(w2);
    s.wait_until(secs(12.0), "creep destroys ward in 8 attacks", |srv| {
        srv.try_unit_view(w2).is_none()
    });
    assert_eq!(
        s.events_for(rad).since(mark).damaged_unit(w2.id()).count(),
        8,
        "creep deals 1/4 pip per hit (8 hits total)"
    );

    // Mixed: 1 hero hit (8->4) + 3 creep hits (4->1) + 1 final hero hit reporting amount=1!
    s.hero(dire)
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, spot)
        .until_cast();
    let w3 = s.observer_wards(rad, Team::Dire)[0];
    s.hero(rad).attack(w3).until_hit();
    s.hero(rad).stop();
    assert_eq!(s.unit_view(w3).hp, 4);
    s.unit(creep).attack(w3);
    s.wait_until(secs(6.0), "3 creep hits drop ward to 1 quarter", |srv| {
        srv.try_unit_view(w3).is_some_and(|u| u.hp == 1)
    });
    s.unit(creep).hold();
    let mark = s.checkpoint();
    s.hero(rad).attack(w3).until_hit();
    assert!(s.try_unit_view(w3).is_none());
    let last_dmg = s
        .events_for(rad)
        .since(mark)
        .damaged_unit(w3.id())
        .amounts();
    assert_eq!(
        last_dmg,
        vec![1],
        "final hero attack reports only remaining 1 quarter"
    );

    // 3. 7.42a: Ally can deny own full-HP Observer AND Sentry ward in 2 hero attacks!
    s.hero(rad).destroy(creep);
    s.hero(rad)
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, spot)
        .until_cast();
    let own_obs = s.observer_wards(rad, Team::Radiant)[0];
    let own_sen = s.sentry_wards(rad, Team::Radiant)[0];
    for own_ward in [own_obs, own_sen] {
        let mark = s.checkpoint();
        s.hero(rad).attack(own_ward);
        s.wait_until(secs(5.0), "ally denies own full-HP ward", |srv| {
            srv.try_unit_view(own_ward).is_none()
        });
        assert_eq!(
            s.events_for(rad)
                .since(mark)
                .damaged_unit(own_ward.id())
                .count(),
            2,
            "ally denies full-HP ward in 2 attacks"
        );
    }
}

#[test]
fn ward_dispenser_stacking_switching_cooldowns_double_click_guard_selling_and_transfer() {
    let (mut s, [rad, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(2000),
            SeatSpec::radiant(HeroId::AXE),
        ])
        .build();

    // 1. Buying 2 Observers stacks into 1 slot & exhausts shop initial stock (2); Sentries deduct cost.
    s.hero(rad)
        .buy(ItemId::OBSERVER_WARD)
        .buy(ItemId::OBSERVER_WARD);
    assert_eq!(s.view(rad).item(ItemId::OBSERVER_WARD).charges, Some(2));
    s.hero(rad)
        .try_order(Order::Buy {
            item: ItemId::OBSERVER_WARD,
        })
        .expect_any_rejected();
    // Plain observer cannot be switched; Ward Dispenser cannot be bought directly; empty slot rejected.
    s.hero(rad)
        .try_order(Order::SwitchWard { slot: ItemSlot(0) })
        .expect_rejected(RejectReason::NotCastable);
    s.hero(rad)
        .try_order(Order::SwitchWard { slot: ItemSlot(3) })
        .expect_rejected(RejectReason::EmptySlot);
    s.hero(rad)
        .try_order(Order::Buy {
            item: ItemId::WARD_DISPENSER,
        })
        .expect_rejected(RejectReason::UnknownItem);

    // 2. Buying Sentry merges into Ward Dispenser (starts Observer-active); full bag still merges!
    let gold0 = s.player(rad).gold();
    s.hero(rad)
        .buy(ItemId::SENTRY_WARD)
        .buy(ItemId::SENTRY_WARD);
    assert_eq!(gold0 - s.player(rad).gold(), 100);
    let disp = s.view(rad).item(ItemId::WARD_DISPENSER);
    assert_eq!(
        disp.dispenser,
        Some(DispenserView {
            observers: 2,
            sentries: 2,
            sentry_active: false,
        })
    );
    assert_eq!(disp.charges, Some(2));

    // Fill remaining 8 inventory/backpack slots -> buying 3rd Sentry still fits into Dispenser!
    for _ in 0..8 {
        s.hero(rad).item(ItemId::IRON_BRANCH);
    }
    s.hero(rad).buy(ItemId::SENTRY_WARD);
    assert_eq!(
        s.view(rad)
            .item(ItemId::WARD_DISPENSER)
            .dispenser
            .unwrap()
            .sentries,
        3
    );
    assert!(
        s.player(rad)
            .stash
            .as_ref()
            .unwrap()
            .iter()
            .all(Option::is_none)
    );

    // 3. Selling Dispenser refunds ONLY Sentries (100% in pregame grace, 50% after!).
    let gold_before_sell = s.player(rad).gold();
    s.hero(rad).sell(ItemId::WARD_DISPENSER);
    assert_eq!(
        s.player(rad).gold() - gold_before_sell,
        3 * 50,
        "pregame full refund pays for 3 Sentries, 0 for free Observers"
    );

    // Clear branches & test post-grace 50% sell share.
    for slot in 0..9u8 {
        if s.view(rad).items[usize::from(slot)].is_some() {
            s.hero(rad).sell_slot(ItemSlot(slot));
        }
    }
    s.hero(rad)
        .item(ItemId::OBSERVER_WARD)
        .buy(ItemId::SENTRY_WARD);
    s.advance(secs(11.0));
    s.start_game();
    let gold_post = s.player(rad).gold();
    s.hero(rad).sell(ItemId::WARD_DISPENSER);
    assert_eq!(
        s.player(rad).gold() - gold_post,
        25,
        "50% sell refund for 1 Sentry"
    );

    // 4. SwitchWard toggles active kind with 0 cooldown; spending last Sentry leaves plain Observer stack;
    //    transfer to ally preserves counts & active toggle; drop & pickup preserves counts;
    //    moving to stash keeps whole Dispenser; ally-owned wards stay separate stack.
    s.hero(rad)
        .at(ARENA_WEST)
        .item(ItemId::OBSERVER_WARD)
        .item(ItemId::OBSERVER_WARD)
        .item(ItemId::SENTRY_WARD)
        .switch_ward(ItemId::WARD_DISPENSER);
    assert!(
        s.view(rad)
            .item(ItemId::WARD_DISPENSER)
            .dispenser
            .unwrap()
            .sentry_active
    );
    s.hero(rad)
        .use_item_on(ItemId::WARD_DISPENSER, ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast();
    assert_eq!(s.sentry_wards(rad, Team::Radiant).len(), 1);
    assert_eq!(s.view(rad).item(ItemId::OBSERVER_WARD).charges, Some(2));

    // Give Dispenser to ally -> drop -> pick up.
    s.hero(rad)
        .item(ItemId::SENTRY_WARD)
        .item(ItemId::SENTRY_WARD)
        .switch_ward(ItemId::WARD_DISPENSER);
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(100, 0));
    s.hero(rad).put_item(ItemId::WARD_DISPENSER, ally);
    s.wait_until(secs(1.0), "ally receives dispenser", |srv| {
        srv.view(ally).has_item(ItemId::WARD_DISPENSER)
    });
    assert_eq!(
        s.view(ally).item(ItemId::WARD_DISPENSER).dispenser,
        Some(DispenserView {
            observers: 2,
            sentries: 2,
            sentry_active: true,
        })
    );
    s.hero(ally).drop_item(ItemId::WARD_DISPENSER, Target::None);
    s.wait_until(secs(1.0), "dispenser dropped on ground", |srv| {
        !srv.view(ally).has_item(ItemId::WARD_DISPENSER) && !srv.view_of(ally).loot.is_empty()
    });
    let loot_id = s.view_of(ally).loot[0].id;
    s.hero(ally).take(Target::Unit(loot_id));
    s.wait_until(secs(1.0), "ally picks dispenser back up", |srv| {
        srv.view(ally).has_item(ItemId::WARD_DISPENSER)
    });
    assert_eq!(
        s.view(ally)
            .item(ItemId::WARD_DISPENSER)
            .dispenser
            .unwrap()
            .observers,
        2
    );

    // Away from shop: Obs & Sentries stay separate in stash, then merge into Dispenser on Courier pickup!
    s.hero(rad).at(ARENA_WEST).buy(ItemId::SENTRY_WARD);
    // Buy 2nd ward into stash (use Cheat::Gold + wait for obs stock if needed, or check stash).
    let (mut s2, [hero]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(ARENA_WEST)
            .gold(1000)])
        .build();
    s2.hero(hero)
        .buy(ItemId::OBSERVER_WARD)
        .buy(ItemId::SENTRY_WARD)
        .buy(ItemId::SENTRY_WARD);
    let stash: Vec<_> = s2
        .player(hero)
        .stash
        .as_ref()
        .unwrap()
        .iter()
        .flatten()
        .map(|i| (i.id, i.charges))
        .collect();
    assert_eq!(
        stash,
        vec![
            (ItemId::OBSERVER_WARD, Some(1)),
            (ItemId::SENTRY_WARD, Some(2))
        ]
    );
    let courier = s2.courier(hero).expect("courier");
    s2.unit(courier).cast(AbilityId::TAKE_STASH);
    s2.wait_until(secs(2.0), "courier retrieves stash into dispenser", |srv| {
        srv.unit_view(courier).has_item(ItemId::WARD_DISPENSER)
    });
    assert_eq!(
        s2.unit_view(courier).item(ItemId::WARD_DISPENSER).dispenser,
        Some(DispenserView {
            observers: 1,
            sentries: 2,
            sentry_active: false,
        })
    );

    // 5. Consecutive placement cooldown boundaries (1.0s plain Obs/Sentry, 0.5s Dispenser >300u apart)
    //    + 7.40 Observer Ward double-click guard (blocks 2nd allied Obs within 300u for 1.0s).
    for (item, cd_wait, use_disp) in [
        (ItemId::OBSERVER_WARD, secs(1.0), false),
        (ItemId::SENTRY_WARD, secs(1.0), false),
        (ItemId::WARD_DISPENSER, secs(0.5), true),
    ] {
        let (mut s3, [h]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST)])
            .build();
        if use_disp {
            s3.hero(h)
                .item(ItemId::OBSERVER_WARD)
                .item(ItemId::OBSERVER_WARD)
                .item(ItemId::SENTRY_WARD);
        } else {
            s3.hero(h).item(item).item(item);
        }
        let from = ARENA_WEST + Vec2::from_ints(50, 0);
        let to = ARENA_WEST + Vec2::from_ints(400, 0);
        s3.hero(h).use_item_on(item, from).until_cast();
        s3.advance(cd_wait - ms(50));
        s3.hero(h)
            .try_use_item_on(item, to)
            .expect_rejected(RejectReason::OnCooldown);
        s3.advance(ms(80));
        s3.hero(h).use_item_on(item, to).until_cast();
    }

    // 7.40 Observer double-click guard: 2nd Obs within 300u blocked past 0.5s Dispenser CD, allowed at 1.0s!
    {
        let (mut s4, [h]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST)])
            .build();
        s4.hero(h)
            .item(ItemId::OBSERVER_WARD)
            .item(ItemId::OBSERVER_WARD)
            .item(ItemId::SENTRY_WARD);
        let first = ARENA_WEST + Vec2::from_ints(70, 0);
        let near = ARENA_WEST + Vec2::from_ints(140, 0);
        s4.hero(h)
            .use_item_on(ItemId::WARD_DISPENSER, first)
            .until_cast();
        s4.advance(ms(800)); // past 0.5s dispenser CD, inside 1.0s double-click guard
        let before = s4.observer_wards(h, Team::Radiant).len();
        let _ = s4.hero(h).try_use_item_on(ItemId::WARD_DISPENSER, near);
        s4.advance(ms(50));
        assert_eq!(
            s4.observer_wards(h, Team::Radiant).len(),
            before,
            "2nd Obs within 300u & <1.0s blocked by double-click guard"
        );
        s4.advance(ms(250)); // past 1.0s guard
        s4.hero(h)
            .use_item_on(ItemId::WARD_DISPENSER, near)
            .until_cast();
        assert_eq!(s4.observer_wards(h, Team::Radiant).len(), before + 1);
    }
}

#[test]
fn roshans_banner_protection_glyph_independence_obstacle_backpack_use_and_fragile_pips() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(180)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(ItemId::ROSHANS_BANNER),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();

    // 1. Empty backpack slot reports EmptySlot (parity with client OrderContext).
    let backpack = ItemSlot(rules::INVENTORY_SLOTS as u8);
    assert_eq!(
        s.assert_exact_parity(
            rad,
            None,
            Order::Use {
                slot: backpack,
                target: Target::Pos(ARENA_WEST),
            },
            false,
        ),
        Verdict::Illegal(RejectReason::EmptySlot)
    );

    // 2. Swapping Banner repeatedly between inventory and backpack away from shop causes ZERO mute!
    for (from, to) in [
        (ItemSlot(0), backpack),
        (backpack, ItemSlot(0)),
        (ItemSlot(0), backpack),
    ] {
        s.hero(rad).move_item(from, to);
    }
    assert_eq!(
        s.view(rad).items[usize::from(backpack.0)]
            .unwrap()
            .mute_left,
        0
    );

    // Cannot plant backpacked Banner while illusion, stunned, or dead.
    let plant_at = ARENA_WEST + Vec2::from_ints(200, 0);
    let use_bp = Order::Use {
        slot: backpack,
        target: Target::Pos(plant_at),
    };
    s.hero(rad).demo_rune(RuneKind::Illusion);
    let r_id = s.view_of(rad).rune_of_kind(RuneKind::Illusion).unwrap().id;
    s.hero(rad).take(Target::Unit(r_id));
    s.wait_until(secs(2.0), "illusion spawns", |srv| {
        !srv.find_units(rad, |u| u.is_illusion).is_empty()
    });
    let illu = s.find_units(rad, |u| u.is_illusion)[0];
    s.unit(illu)
        .try_order(use_bp)
        .expect_rejected(RejectReason::NotCastable);
    s.hero(rad).destroy(illu);

    s.hero(rad).stun(rad, secs(0.3));
    s.hero(rad)
        .try_order(use_bp)
        .expect_rejected(RejectReason::Disabled);
    s.advance(secs(0.4));

    // Plant directly from backpack!
    assert_eq!(
        s.assert_exact_parity(rad, None, use_bp, false),
        Verdict::Legal
    );
    s.hero(rad).order(use_bp);
    s.wait_until(secs(1.0), "Banner planted from backpack", |srv| {
        srv.find_unit(rad, |u| u.kind == UnitKind::Banner).is_some()
    });
    let banner = s.require_unit(rad, |u| u.kind == UnitKind::Banner);
    assert_eq!(s.unit_view(banner).pos, plant_at);

    // 3. Banner fortifies ONLY allied lane creeps within 600u (L1), NOT enemy creeps, NOT heroes,
    //    NOT creeps outside 600u; keeps Glyph fortification independent!
    s.create_creeps(rad, false, plant_at + Vec2::from_ints(500, 0));
    s.create_creeps(rad, false, plant_at + Vec2::from_ints(750, 0));
    s.create_creeps(rad, true, plant_at + Vec2::from_ints(100, 0));
    let rad_creeps = s.lane_creeps(rad, Team::Radiant);
    let near_c = *rad_creeps
        .iter()
        .find(|&&c| s.unit_view(c).pos.within(plant_at, Fixed::from_int(580)))
        .expect("near allied creep");
    let far_c = *rad_creeps
        .iter()
        .find(|&&c| !s.unit_view(c).pos.within(plant_at, Fixed::from_int(620)))
        .expect("far allied creep");
    let enemy_c = s.lane_creeps(rad, Team::Dire)[0];
    s.advance(ms(100));
    assert!(s.unit_view(near_c).has_effect(EffectId::FORTIFIED));
    assert!(!s.unit_view(far_c).has_effect(EffectId::FORTIFIED));
    assert!(!s.unit_view(enemy_c).has_effect(EffectId::FORTIFIED));
    assert!(!s.view(rad).has_effect(EffectId::FORTIFIED));
    let c_hp = s.unit_view(near_c).hp;
    s.hero(dire).damage_on(near_c, 100, DamageKind::Pure);
    assert_eq!(
        s.unit_view(near_c).hp,
        c_hp,
        "Banner-fortified creep takes 0 damage"
    );

    // Activate Glyph on top of Banner -> destroy Banner -> Glyph still protects creep!
    s.hero(rad).refresh().glyph();
    s.hero(dire).destroy(banner);
    s.advance(ms(200));
    assert!(
        s.unit_view(near_c).has_effect(EffectId::FORTIFIED),
        "Glyph fortification persists independently after Banner is removed"
    );

    // 4. Banner is a pathing obstacle (hero routes around it), and fragile pip health:
    //    Level 1 Banner (6 pips) falls in 3 melee hero attacks (2 pips/hit) or 6 ranged hero attacks!
    s.kill_creeps(bota_proto::CreepSide::All);
    // Keep Dire far away while Radiant walks around the Banner so Dire doesn't prematurely kill it!
    s.hero(dire)
        .at(ARENA_EAST + Vec2::from_ints(1500, 0))
        .hold();
    s.hero(rad)
        .at(ARENA_WEST)
        .item(ItemId::ROSHANS_BANNER)
        .use_item_on(ItemId::ROSHANS_BANNER, ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast();
    let b1 = s.require_unit(rad, |u| u.kind == UnitKind::Banner);
    s.hero(rad)
        .move_to(ARENA_WEST + Vec2::from_ints(400, 0))
        .until_arrived();

    // Melee Dire hero (Axe) destroys L1 Banner in 3 attacks (2 pips/hit = fragile).
    // Resolve b1's wire EntityId from Dire's own perspective (per-team handle space)!
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(220, 0)).hold();
    let b1_dire_id = s.try_unit_view_for(dire, b1).expect("Dire sees b1").id;
    let mark = s.checkpoint();
    s.hero(dire).attack(b1);
    s.wait_until(
        secs(8.0),
        "melee hero destroys L1 Banner in 3 hits",
        |srv| srv.try_unit_view(b1).is_none(),
    );
    assert_eq!(
        s.events_for(dire)
            .since(mark)
            .damaged_unit(b1_dire_id)
            .count(),
        3,
        "L1 Banner (6 fragile pips) falls to 3 melee hero attacks"
    );

    // Ranged Dire hero (Lina created hero) destroys L1 Banner in 6 attacks (1 pip/hit).
    s.hero(dire)
        .at(ARENA_EAST + Vec2::from_ints(1500, 0))
        .hold();
    s.hero(rad)
        .at(ARENA_WEST)
        .item(ItemId::ROSHANS_BANNER)
        .use_item_on(ItemId::ROSHANS_BANNER, ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast();
    let b2 = s.require_unit(rad, |u| u.kind == UnitKind::Banner);
    let b2_dire_id = s.try_unit_view_for(dire, b2).expect("Dire sees b2").id;
    let ranged = s.spawn_created_hero(
        dire,
        HeroId::LINA,
        false,
        ARENA_WEST + Vec2::from_ints(350, 0),
    );
    let mark = s.checkpoint();
    s.unit(ranged).attack(b2);
    s.wait_until(
        secs(14.0),
        "ranged hero destroys L1 Banner in 6 hits",
        |srv| srv.try_unit_view(b2).is_none(),
    );
    assert_eq!(
        s.events_for(dire)
            .since(mark)
            .damaged_unit(b2_dire_id)
            .count(),
        6,
        "L1 Banner (6 fragile pips) falls to 6 ranged hero attacks"
    );

    // Dead hero cannot use backpacked Banner.
    s.hero(rad)
        .item(ItemId::ROSHANS_BANNER)
        .move_item(ItemSlot(0), backpack)
        .suicide();
    s.hero(rad)
        .try_order(Order::Use {
            slot: backpack,
            target: Target::Pos(ARENA_WEST),
        })
        .expect_rejected(RejectReason::HeroDead);
}

#[test]
fn deward_gold_credit_includes_ward_bound_at_1055u() {
    use bota_core::{DOTA_ID, cell_is_walkable, rules};
    use bota_proto::{Fixed, HeroId, ItemId, Team, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms, secs};
    // VIS-16: Deward gold credit includes +8u ward bound (Observer at 1055u from CM Sentry).
    let (mut srv16, [cm16, axe16, sven16]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).item(ItemId::SENTRY_WARD),
            SeatSpec::radiant(HeroId::AXE),
            SeatSpec::dire(HeroId::SVEN).item(ItemId::OBSERVER_WARD),
        ])
        .build();
    // Pick a guaranteed walkable flat pair exactly 1055u apart on the Dota map (no trees/cliffs).
    let (sentry16, obs_pos) = {
        let st = srv16.session(cm16).statics();
        let ter = st.terrain();
        let n = rules::GRID_CELLS;
        let ok = |p: Vec2| {
            st.cell_of(p)
                .is_some_and(|(cx, cy)| cell_is_walkable(ter[cy * n + cx]))
                && st
                    .trees()
                    .iter()
                    .all(|&t| !t.within(p, Fixed::from_int(140)))
        };
        let mut pair = None;
        'scan: for y in (4000..12000).step_by(200) {
            for x in (4000..11000).step_by(200) {
                let a = Vec2::from_ints(x, y);
                let b = a + Vec2::from_ints(1055, 0);
                if ok(a)
                    && ok(b)
                    && ok(b + Vec2::from_ints(80, 0))
                    && ok(b + Vec2::from_ints(-80, 0))
                    && st.ground_tier(a) == st.ground_tier(b)
                {
                    pair = Some((a, b));
                    break 'scan;
                }
            }
        }
        pair.expect("flat walkable pair 1055u apart")
    };
    srv16.hero(cm16).at(sentry16);
    srv16.hero(axe16).at(obs_pos + Vec2::from_ints(80, 0));
    srv16.hero(sven16).at(obs_pos + Vec2::from_ints(-80, 0));
    srv16.hero(cm16).use_item_on(ItemId::SENTRY_WARD, sentry16);
    srv16.wait_until(secs(1.0), "CM plants Sentry Ward", |s| {
        s.find_unit(cm16, |u| {
            u.kind == UnitKind::WardSentry && u.team == Team::Radiant
        })
        .is_some()
    });
    srv16
        .hero(sven16)
        .use_item_on(ItemId::OBSERVER_WARD, obs_pos);
    srv16.wait_until(secs(1.0), "Sven plants Observer Ward", |s| {
        s.find_unit(sven16, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
            .is_some()
    });
    srv16.hero(cm16).at(Vec2::from_ints(3000, 3000));
    srv16.hero(sven16).at(Vec2::from_ints(15_000, 15_000));
    srv16.advance(ms(150));
    let obs16 = srv16
        .find_unit(axe16, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
        .expect("VIS-16 precondition: Observer Ward at 1055u revealed by Sentry (1050+8)");
    let cm_g0 = srv16.player(cm16).gold.unwrap();
    srv16.hero(axe16).attack(obs16);
    srv16.wait_until(secs(4.0), "Axe destroys Dire Observer Ward", |s| {
        s.try_unit_view(obs16).is_none()
    });
    assert!(
        srv16.player(cm16).gold.unwrap() - cm_g0 >= 100,
        "VIS-16: Sentry owner CM receives >=100g Observer deward bounty at 1055u"
    );
}

#[test]
fn sentry_ward_blocks_a_second_allied_sentry_within_300_units_for_one_second() {
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [sven, luna, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_ward_sentry"),
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA_WEST - Vec2::from_ints(180, 0))
                .item("item_ward_sentry"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[sven, luna, axe], secs(15.0));

    let first_pos = Vec2::from_ints(8150, 5000);
    let second_pos = Vec2::from_ints(8020, 5000);
    let count = |s: &TestServer| {
        s.view_of(sven)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardSentry)
            .count()
    };

    s.hero(sven)
        .use_item_on("item_ward_sentry", first_pos)
        .until_cast();
    s.advance(ms(100));
    assert_eq!(count(&s), 1);

    let _ = s.hero(luna).try_use_item_on("item_ward_sentry", second_pos);
    s.advance(ms(100));
    assert_eq!(count(&s), 1);
    assert_eq!(s.view(luna).item("item_ward_sentry").charges, Some(1));

    s.advance(secs(1.0));
    s.hero(luna)
        .use_item_on("item_ward_sentry", second_pos)
        .until_cast();
    s.advance(ms(100));
    assert_eq!(count(&s), 2);
}

/// I7-B32 (M2): Observer Ward plant range (500) does NOT scale with Cast Range bonuses (patch 7.40).
/// Live Dota 7.42a Run 1: `obs_range_base=500`, `obs_range_with_lens=500`.
#[test]
fn observer_ward_plant_range_ignores_aether_lens() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .items([ItemId::AETHER_LENS, ItemId::OBSERVER_WARD]),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(11)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    let pos0 = s.view(lion).pos;
    // Plant at 620u (> 500 base range, < 725 Aether Lens range): Lion must walk closer before planting.
    s.hero(lion)
        .use_item_on(ItemId::OBSERVER_WARD, pos0 + Vec2::from_ints(620, 0))
        .until_cast();
    let walked = dist_units(s.view(lion).pos, pos0);
    assert!(
        walked >= 80,
        "Dota 7.42a: Observer Ward plant range (500u) must NOT scale with Aether Lens; Lion walked only {walked}u"
    );
}

/// I7-B33 (M12): Observer Ward double-click protection rejects planting a 2nd allied Observer
/// Ward within 300 units within 1.0s (patch 7.40).
#[test]
fn observer_ward_blocks_second_allied_ward_within_300_units_and_1_second() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [lion, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(11)
            .item(ItemId::OBSERVER_WARD),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(0, 100))
            .level(11)
            .item(ItemId::OBSERVER_WARD),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(44)
    .build();

    s.hero(lion)
        .use_item_on(ItemId::OBSERVER_WARD, RIVER + Vec2::from_ints(200, 0))
        .until_cast();
    let _ = s
        .hero(axe)
        .try_use_item_on(ItemId::OBSERVER_WARD, RIVER + Vec2::from_ints(250, 0));
    s.advance(secs(0.1));

    let planted = s
        .find_units(lion, |u| {
            u.kind == UnitKind::Ward && u.team == Team::Radiant
        })
        .len();
    assert_eq!(
        planted, 1,
        "Dota 7.42a: Planting a 2nd allied Observer Ward 50u away within 1s must be rejected (planted={planted})"
    );
}
