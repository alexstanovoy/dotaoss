//! Protocol-only E2E tests for buyback, net-worth accounting, buyback-abuse guards (dead
//! disassemble/combine/for-sale), Magic Stick vision/mute rules, courier return-items ownership,
//! and scheduled `EconomyEvent` delivery.

use bota_client_core::IssuedOrder;
use bota_core::{DEMO_ID, DOTA_ID, fountain_landing_aim, item_by_key, item_def, map_of};
use bota_proto::{
    AbilityId, Cheat, CourierAbilityRole, EventKind, HeroId, ItemId, ItemSlot, Order, RejectReason,
    ReplayRecord, RulePreset, ServerMsg, SlotId, Target, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, EconomyEvent, SeatSpec, TestServer, ms, secs, without_handles};

fn bought_back_slots(srv: &TestServer, viewer: bota_testkit::SeatHandle) -> Vec<SlotId> {
    srv.events_for(viewer)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::BoughtBack { slot } => Some(slot),
            _ => None,
        })
        .collect()
}

fn die_and_buyback(srv: &mut TestServer, seat: bota_testkit::SeatHandle) -> i32 {
    srv.hero(seat).suicide();
    srv.wait_for_death(seat, secs(2.0));
    let cost = srv.player(seat).buyback_cost().expect("own buyback cost");
    srv.hero(seat).buyback();
    srv.wait_for_respawn(seat, secs(2.0));
    cost
}

#[test]
fn buyback_revives_at_fountain_with_full_pools_exact_gold_and_refuses_standing_or_short_gold() {
    let (mut srv, [rad, _dire]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(50_000),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    let start_pos = srv.view(rad).pos;

    // Standing hero cannot buy back.
    srv.hero(rad)
        .try_order(Order::Buyback)
        .expect_rejected(RejectReason::HeroAlive);

    // Move away, take damage/spend mana, then die and buy back with exact cost gold.
    srv.hero(rad)
        .at(start_pos + Vec2::from_ints(500, 0))
        .set_pools(20, 20)
        .suicide();
    srv.wait_for_death(rad, secs(2.0));

    // With cost - 1 gold: refused with NotEnoughGold.
    let cost = srv.player(rad).buyback_cost().expect("cost");
    // Adjust gold so total < cost, then exact == cost (recomputing cost as gold changes).
    srv.hero(rad).set_gold(100);
    let low_cost = srv.player(rad).buyback_cost().expect("low cost");
    assert!(low_cost > 100);
    srv.hero(rad)
        .try_order(Order::Buyback)
        .expect_rejected(RejectReason::NotEnoughGold);
    assert!(!srv.is_alive(rad));

    // Find exact gold g where g == 200 + g / 13 => g = 216 (200 + 216/13 = 216).
    let exact_gold = 216;
    srv.hero(rad).set_gold(exact_gold);
    assert_eq!(srv.player(rad).buyback_cost(), Some(exact_gold));
    srv.hero(rad).buyback();
    srv.wait_for_respawn(rad, secs(2.0));

    let hero = srv.view(rad);
    assert_eq!(srv.player(rad).gold(), 0, "exact gold covers buyback");
    assert_eq!(hero.hp, hero.max_hp, "revives with full health");
    assert_eq!(hero.mana, hero.max_mana, "revives with full mana");
    assert!(
        hero.pos.within(start_pos, bota_proto::Fixed::from_int(300)),
        "revives at team fountain (got {:?}, start {start_pos:?})",
        hero.pos
    );
    assert!(cost > 0);
}

#[test]
fn buyback_cooldown_480s_next_death_25s_penalty_one_shot_and_no_ability_cd_refresh() {
    let (mut srv, [rad, dire]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .learn(AbilityId::RAZE_NEAR, 1)
                .gold(50_000),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    // Cast Raze Near so it is on cooldown before buyback.
    srv.hero(rad).cast(AbilityId::RAZE_NEAR).until_cast();
    let cd_before = srv.view(rad).ability(AbilityId::RAZE_NEAR).cooldown_left;
    assert!(cd_before > 30, "fixture: Raze Near on cooldown");

    // First death -> measure plain respawn time, then buy back.
    srv.hero(rad).suicide();
    srv.wait_for_death(rad, secs(2.0));
    let plain_respawn = srv.player(rad).respawn_remaining();
    srv.hero(rad).buyback();
    srv.wait_for_respawn(rad, secs(2.0));

    // Buyback does NOT refresh ability cooldowns.
    let cd_after = srv.view(rad).ability(AbilityId::RAZE_NEAR).cooldown_left;
    assert!(
        cd_after > 0 && cd_after <= cd_before,
        "buyback must not refresh ability cooldown: before={cd_before} after={cd_after}"
    );
    let cd_rem = srv.player(rad).buyback_cooldown_remaining();
    assert!(
        cd_rem >= secs(479.0) && cd_rem <= secs(480.0),
        "buyback starts a 480s cooldown, got {cd_rem:?}"
    );

    // Second death pays the one-shot +25s respawn penalty (visible to enemy too!).
    srv.hero(rad).suicide();
    srv.wait_for_death(rad, secs(2.0));
    let pen_respawn = srv.player(rad).respawn_remaining();
    let dire_sees = srv
        .view_of(dire)
        .seat_player(rad)
        .expect("Radiant row")
        .respawn_remaining();
    assert_eq!(pen_respawn, dire_sees, "respawn wait is public");
    let delta = pen_respawn.saturating_sub(plain_respawn);
    assert!(
        delta >= secs(24.5) && delta <= secs(25.5),
        "next death adds 25s penalty: plain={plain_respawn:?} pen={pen_respawn:?}"
    );
    assert_eq!(
        srv.player(rad)
            .buyback
            .expect("own buyback")
            .respawn_penalty,
        0,
        "penalty cleared once paid by next death"
    );

    // While on cooldown, buyback is refused with OnCooldown.
    srv.hero(rad)
        .try_order(Order::Buyback)
        .expect_rejected(RejectReason::OnCooldown);

    // Wait out respawn and die a third time: penalty is one-shot (back to plain respawn).
    srv.wait_for_respawn(rad, secs(45.0));
    srv.hero(rad).suicide();
    srv.wait_for_death(rad, secs(2.0));
    let third_respawn = srv.player(rad).respawn_remaining();
    assert!(
        third_respawn.abs_diff(plain_respawn) <= ms(100),
        "third death returns to plain respawn: plain={plain_respawn:?} third={third_respawn:?}"
    );
    srv.wait_for_respawn(rad, secs(20.0));

    // Advance until just before 480s cooldown expires, confirm OnCooldown, then wait until ready.
    let left = srv.player(rad).buyback_cooldown_remaining();
    assert!(left > secs(1.0));
    srv.advance(left.saturating_sub(secs(1.0)));
    srv.hero(rad).suicide();
    srv.wait_for_death(rad, secs(2.0));
    assert!(!srv.player(rad).is_buyback_ready());
    srv.hero(rad)
        .try_order(Order::Buyback)
        .expect_rejected(RejectReason::OnCooldown);
    srv.wait_until(secs(3.0), "buyback cooldown finishes", |s| {
        s.player(rad).is_buyback_ready()
    });
    srv.hero(rad).buyback();
    srv.wait_for_respawn(rad, secs(2.0));
}

#[test]
fn buyback_cost_formula_ignores_clock_level_and_death_and_tracks_item_worth_rules() {
    let (mut srv, [rad, dire]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(600),
            SeatSpec::dire(HeroId::SHADOW_FIEND).gold(600),
        ])
        .build();

    let cost_of = |s: &TestServer, seat| s.player(seat).buyback_cost().expect("buyback cost");

    // 1) Cost = 200 + floor(NW / 13), invariant across clock, level, and death.
    assert_eq!(cost_of(&srv, rad), 200 + 600 / 13);
    srv.hero(rad).level(20);
    srv.set_game_time(40 * 60);
    srv.hero(rad).set_gold(2600);
    assert_eq!(cost_of(&srv, rad), 200 + 2600 / 13);
    srv.hero(rad).suicide();
    srv.wait_for_death(rad, secs(2.0));
    let gold_dead = srv.player(rad).gold();
    assert_eq!(cost_of(&srv, rad), 200 + gold_dead / 13);
    srv.hero(rad).respawn();
    srv.wait_for_respawn(rad, secs(2.0));

    // 2) Dropped boots count for owner; picked up by enemy adds nothing to either side's worth.
    let meet = fountain_landing_aim(map_of(DEMO_ID), Team::Radiant);
    srv.hero(rad).at(meet).set_gold(600);
    srv.hero(dire).at(meet).item(ItemId::BOOTS).set_gold(600);
    assert_eq!(cost_of(&srv, dire), 200 + (600 + 500) / 13);
    srv.hero(dire).drop_item(ItemId::BOOTS, Target::None);
    srv.wait_until(secs(3.0), "dropped boots appear as loot", |s| {
        !s.view_of(rad).loot.is_empty()
    });
    assert_eq!(
        cost_of(&srv, dire),
        200 + (600 + 500) / 13,
        "owner still owns dropped boots"
    );
    assert_eq!(cost_of(&srv, rad), 200 + 600 / 13, "not Radiant's boots");
    let boots_loot = srv.view_of(rad).loot[0].id;
    srv.hero(rad).take(Target::Unit(boots_loot));
    srv.wait_until(secs(3.0), "Radiant picks up Dire's boots", |s| {
        s.view(rad).has_item(ItemId::BOOTS)
    });
    srv.hero(rad).set_gold(600);
    srv.hero(dire).set_gold(600);
    assert_eq!(
        cost_of(&srv, rad),
        200 + 600 / 13,
        "enemy boots add no NW to Radiant"
    );
    assert_eq!(
        cost_of(&srv, dire),
        200 + 600 / 13,
        "enemy-held boots add no NW to Dire"
    );

    // 3) Bottle worth full 675 full and empty (away from fountain).
    let (mut srv2, [h]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(ARENA_WEST)
            .item(ItemId::BOTTLE)
            .gold(600)])
        .build();
    let bottle_cost = item_def(ItemId::BOTTLE).expect("bottle").cost;
    assert_eq!(bottle_cost, 675);
    assert_eq!(srv2.view(h).item(ItemId::BOTTLE).charges, Some(3));
    assert_eq!(cost_of(&srv2, h), 200 + (600 + 675) / 13);
    while srv2.view(h).item(ItemId::BOTTLE).charges != Some(0) {
        let _ = srv2.hero(h).try_use_item(ItemId::BOTTLE);
        srv2.advance(ms(600));
    }
    srv2.hero(h).set_gold(600);
    assert_eq!(
        cost_of(&srv2, h),
        200 + (600 + 675) / 13,
        "empty Bottle retains full worth"
    );

    // 4) Consumable stack (2 Clarities) worth its remaining charges, 0 once spent.
    let (mut srv3, [h]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(ARENA_WEST)
            .item(ItemId::CLARITY)
            .item(ItemId::CLARITY)
            .gold(600)])
        .build();
    let clarity_cost = item_def(ItemId::CLARITY).expect("clarity").cost;
    assert_eq!(srv3.view(h).item(ItemId::CLARITY).charges, Some(2));
    assert_eq!(cost_of(&srv3, h), 200 + (600 + 2 * clarity_cost) / 13);
    srv3.hero(h).use_item_on(ItemId::CLARITY, h).until_cast();
    srv3.hero(h).set_gold(600);
    assert_eq!(srv3.view(h).item(ItemId::CLARITY).charges, Some(1));
    assert_eq!(cost_of(&srv3, h), 200 + (600 + clarity_cost) / 13);
    srv3.hero(h).use_item_on(ItemId::CLARITY, h).until_cast();
    srv3.hero(h).set_gold(600);
    assert!(!srv3.view(h).has_item(ItemId::CLARITY));
    assert_eq!(cost_of(&srv3, h), 200 + 600 / 13);

    // 5) Empty charge-holder (Magic Stick) worth full cost; free TP scroll worth 0, bought TP worth cost.
    let (mut srv4, [h]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .item(ItemId::MAGIC_STICK)
            .gold(600)])
        .build();
    let stick_cost = item_def(ItemId::MAGIC_STICK).expect("stick").cost;
    let tp_cost = item_def(ItemId::TOWN_PORTAL_SCROLL).expect("tp").cost;
    assert_eq!(srv4.view(h).item(ItemId::MAGIC_STICK).charges, Some(0));
    assert_eq!(cost_of(&srv4, h), 200 + (600 + stick_cost) / 13);
    srv4.hero(h)
        .set_gold(600 + tp_cost)
        .buy(ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(srv4.player(h).gold(), 600);
    assert_eq!(srv4.view(h).town_portal.and_then(|tp| tp.charges), Some(2));
    assert_eq!(cost_of(&srv4, h), 200 + (600 + stick_cost + tp_cost) / 13);

    // 6) Ward Dispenser worth only the Sentry Wards it holds (Observer=0, Sentry=50).
    let (srv5, [h]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .item(ItemId::OBSERVER_WARD)
            .item(ItemId::SENTRY_WARD)
            .item(ItemId::SENTRY_WARD)
            .gold(600)])
        .build();
    let sentry_cost = item_def(ItemId::SENTRY_WARD).expect("sentry").cost;
    assert!(srv5.view(h).has_item(ItemId::WARD_DISPENSER));
    assert_eq!(cost_of(&srv5, h), 200 + (600 + 2 * sentry_cost) / 13);
}

#[test]
fn reincarnating_hero_blocks_buyback_checks_gold_first_and_preserves_penalty() {
    let (mut srv, [rad, _dire]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(50_000),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    die_and_buyback(&mut srv, rad);
    srv.hero(rad).reset_buyback().item(ItemId::AEGIS);
    let deaths = srv.player(rad).deaths;
    srv.hero(rad).suicide();
    srv.wait_until(secs(1.0), "Aegis reincarnation begins", |s| {
        s.player(rad).is_reincarnating()
    });
    assert_eq!(
        srv.player(rad).deaths,
        deaths,
        "reincarnation is not a death"
    );

    // Reincarnating hero with gold -> refused with HeroAlive; with 0 gold -> NotEnoughGold first.
    srv.hero(rad)
        .try_order(Order::Buyback)
        .expect_rejected(RejectReason::HeroAlive);
    let saved_gold = srv.player(rad).gold();
    srv.hero(rad).set_gold(0);
    srv.hero(rad)
        .try_order(Order::Buyback)
        .expect_rejected(RejectReason::NotEnoughGold);
    srv.hero(rad).set_gold(saved_gold);

    // Rising from Aegis leaves buyback penalty still owed until the next real death.
    srv.wait_for_respawn(rad, secs(10.0));
    assert_eq!(srv.player(rad).gold(), saved_gold, "no buyback paid");
    assert!(
        srv.player(rad).buyback.expect("bb").respawn_penalty > 0,
        "penalty still owed after reincarnation"
    );
    srv.hero(rad).suicide();
    srv.wait_for_death(rad, secs(2.0));
    assert!(
        srv.player(rad).respawn_remaining() >= secs(36.0),
        "next real death pays the 12s + 25s penalty"
    );
}

#[test]
fn buyback_visibility_replay_determinism_targeting_spam_and_last_moment_boundary() {
    // 1) Visibility, spectator, replay tape, and determinism.
    let run_match = || {
        let (mut srv, [rad, dire]) = TestServer::builder()
            .map(DEMO_ID)
            .no_creeps()
            .with_replay_parity()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(9_000),
                SeatSpec::dire(HeroId::SHADOW_FIEND).gold(9_000),
            ])
            .build();
        assert_eq!(
            srv.view_of(dire).seat_player(rad).unwrap().bought_back_at,
            None
        );
        assert_eq!(srv.view_of(dire).seat_player(rad).unwrap().buyback, None);
        let mark = srv.checkpoint();
        srv.advance(secs(1.0));
        die_and_buyback(&mut srv, rad);
        assert_eq!(bought_back_slots(&srv, rad), [SlotId(0)]);
        assert_eq!(bought_back_slots(&srv, dire), [SlotId(0)]);
        let enemy_row = srv.view_of(dire).seat_player(rad).unwrap();
        assert!(enemy_row.bought_back_at.is_some());
        assert_eq!(enemy_row.buyback, None, "enemy hidden cost/cooldown");
        assert_eq!(enemy_row.gold, None, "enemy hidden gold");
        assert!(srv.full_view().seat_player(rad).unwrap().buyback.is_some());
        assert!(srv.full_view().seat_player(dire).unwrap().buyback.is_some());
        let records = srv.replay_records();
        assert!(records.iter().any(|r| matches!(
            r,
            ReplayRecord::Orders { orders, .. } if orders.iter().any(|o| o.order == Order::Buyback)
        )));
        assert!(records.iter().any(|r| matches!(
            r,
            ReplayRecord::Msg(ServerMsg::Events { events, .. })
                if events.iter().any(|e| matches!(e, EventKind::BoughtBack { slot } if *slot == SlotId(0)))
        )));
        srv.assert_all_replay_parity_since(mark);
        without_handles(srv.full_view().as_view())
    };
    assert_eq!(
        run_match(),
        run_match(),
        "identical buyback sequence is deterministic"
    );

    // 2) Targeting rules (courier -> NotAHero, enemy -> NotYourUnit, own hero -> accepted)
    //    and simultaneous buyback spam buys back only once.
    let (mut srv, [rad, dire]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(50_000),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let meet = fountain_landing_aim(map_of(DEMO_ID), Team::Radiant);
    srv.hero(dire).at(meet);
    let own_id = srv.view(rad).id;
    let courier_id = srv.unit_view(srv.courier_unit(rad)).id;
    let enemy_id = srv.view_of(rad).seat_hero(dire).expect("see dire").id;
    srv.hero(rad).suicide();
    srv.wait_for_death(rad, secs(2.0));
    let gold = srv.player(rad).gold();
    let rej_cour = srv.step_seat_orders_raw(&[(
        rad,
        IssuedOrder {
            unit: Some(courier_id),
            order: Order::Buyback,
            queue: false,
        },
    )]);
    assert_eq!(rej_cour[rad.index()], [RejectReason::NotAHero]);
    let rej_enemy = srv.step_seat_orders_raw(&[(
        rad,
        IssuedOrder {
            unit: Some(enemy_id),
            order: Order::Buyback,
            queue: false,
        },
    )]);
    assert_eq!(rej_enemy[rad.index()], [RejectReason::NotYourUnit]);
    srv.hero(dire)
        .try_order(Order::Buyback)
        .expect_rejected(RejectReason::HeroAlive);
    assert_eq!(srv.player(rad).gold(), gold);
    // Five simultaneous Buyback orders naming own hero: first succeeds, next 4 rejected HeroAlive.
    let cost = srv.player(rad).buyback_cost().unwrap();
    let spam = [(
        rad,
        IssuedOrder {
            unit: Some(own_id),
            order: Order::Buyback,
            queue: false,
        },
    ); 5];
    let rej_spam = srv.step_seat_orders_raw(&spam);
    assert_eq!(rej_spam[rad.index()], [RejectReason::HeroAlive; 4]);
    assert!(srv.is_alive(rad));
    assert_eq!(srv.player(rad).gold(), gold - cost);

    // 3) Last-moment buyback succeeds; immediately after natural respawn is refused.
    let (mut srv_edge, [h1]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(50_000)])
        .build();
    srv_edge.hero(h1).suicide();
    srv_edge.wait_for_death(h1, secs(2.0));
    srv_edge.wait_until(secs(15.0), "1 step before natural respawn", |s| {
        s.player(h1).respawn_left == 1
    });
    let g1 = srv_edge.player(h1).gold();
    let c1 = srv_edge.player(h1).buyback_cost().unwrap();
    srv_edge.hero(h1).buyback();
    assert!(srv_edge.is_alive(h1));
    assert_eq!(srv_edge.player(h1).gold(), g1 - c1);
    assert!(srv_edge.player(h1).buyback.unwrap().respawn_penalty > 0);

    let (mut srv_late, [h2]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(50_000)])
        .build();
    srv_late.hero(h2).suicide();
    srv_late.wait_for_death(h2, secs(2.0));
    srv_late.wait_for_respawn(h2, secs(15.0));
    srv_late
        .hero(h2)
        .try_order(Order::Buyback)
        .expect_rejected(RejectReason::HeroAlive);
    assert_eq!(srv_late.player(h2).bought_back_at, None);
}

#[test]
fn buyback_cheats_solo_mid_suicide_while_dead_and_same_frame_sale_order() {
    // 1) Refresh & WTF leave buyback CD intact; ResetBuyback clears CD only; Respawn clears penalty.
    let (mut srv, [rad]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(50_000)])
        .build();
    die_and_buyback(&mut srv, rad);
    srv.hero(rad).refresh();
    srv.wtf(true);
    srv.hero(rad).suicide();
    srv.wait_for_death(rad, secs(2.0));
    srv.hero(rad)
        .try_order(Order::Buyback)
        .expect_rejected(RejectReason::OnCooldown);
    // Suicide while already dead is a no-op (deaths stay 2, respawn keeps ticking down).
    let deaths_now = srv.player(rad).deaths;
    let resp_now = srv.player(rad).respawn_left;
    srv.hero(rad).suicide();
    assert_eq!(srv.player(rad).deaths, deaths_now);
    assert!(srv.player(rad).respawn_left < resp_now);

    srv.hero(rad).reset_buyback();
    assert!(srv.player(rad).is_buyback_ready());
    srv.hero(rad).buyback();
    srv.wait_for_respawn(rad, secs(2.0));
    srv.hero(rad).reset_buyback();
    assert!(
        srv.player(rad).buyback.unwrap().respawn_penalty > 0,
        "ResetBuyback leaves respawn penalty"
    );
    srv.hero(rad).respawn();
    assert_eq!(
        srv.player(rad).buyback.unwrap().respawn_penalty,
        0,
        "Respawn cheat clears respawn penalty"
    );

    // 2) Cheats disabled refuses Suicide and ResetBuyback with NoCheats.
    let (mut no_cheats, [r_nc]) = TestServer::builder()
        .map(DEMO_ID)
        .cheats(false)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();
    for cheat in [Cheat::Suicide, Cheat::ResetBuyback] {
        no_cheats
            .hero(r_nc)
            .try_order(Order::Cheat { cheat })
            .expect_rejected(RejectReason::NoCheats);
    }
    assert!(no_cheats.is_alive(r_nc));

    // 3) Solo Mid has buyback and bought-out death still counts toward 2-death victory limit.
    let (mut mid, [r_mid, _d_mid]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    die_and_buyback(&mut mid, r_mid);
    assert_eq!(mid.player(r_mid).deaths, 1);
    assert!(mid.session(r_mid).ended().is_none());
    mid.hero(r_mid).suicide();
    assert!(
        mid.session(r_mid).ended().is_some(),
        "second death in Solo Mid ends match even after first buyback"
    );

    // 4) Same-frame Sell before Buyback pays for Buyback; Buyback before Sell is refused.
    let stage_dead_boots = || {
        let (mut s, [h]) = TestServer::builder()
            .map(DEMO_ID)
            .no_creeps()
            .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
            .build();
        s.hero(h).suicide();
        s.wait_for_death(h, secs(2.0));
        s.hero(h).item(ItemId::BOOTS).set_gold(100);
        assert_eq!(s.player(h).buyback_cost(), Some(200 + (100 + 500) / 13));
        (s, h)
    };
    let (mut s_ok, h_ok) = stage_dead_boots();
    let sell = IssuedOrder {
        unit: None,
        order: Order::Sell { slot: ItemSlot(0) },
        queue: false,
    };
    let bb = IssuedOrder {
        unit: None,
        order: Order::Buyback,
        queue: false,
    };
    s_ok.step_issued(h_ok, &[sell, bb]);
    assert!(
        s_ok.is_alive(h_ok),
        "sale before buyback on same frame pays for buyback"
    );
    assert_eq!(s_ok.player(h_ok).gold(), 600 - (200 + 600 / 13));

    let (mut s_bad, h_bad) = stage_dead_boots();
    let rej = s_bad.step_seat_orders_raw(&[(h_bad, bb), (h_bad, sell)]);
    assert_eq!(rej[h_bad.index()], [RejectReason::NotEnoughGold]);
    assert!(!s_bad.is_alive(h_bad));
    assert_eq!(
        s_bad.player(h_bad).gold(),
        600,
        "sale still executed after refused buyback"
    );
}

#[test]
fn buyback_spends_unreliable_before_reliable_and_dead_disassemble_combine_for_sale_block_abuse() {
    // 1) Buyback exhausts unreliable gold first, then covers any shortfall from reliable gold.
    for unreliable in [400_i32, 70] {
        let (mut srv, [rad]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
            .build();
        srv.grant_reliable_gold(rad, 500);
        let reliable = srv.player(rad).reliable_gold.expect("reliable");
        srv.set_unreliable_gold(rad, unreliable);
        srv.hero(rad).suicide();
        srv.wait_for_death(rad, secs(2.0));
        // Re-set unreliable to exact desired value after death cost deduction (note passive gold
        // ticks while dead, so snapshot reliable immediately before buyback).
        srv.set_unreliable_gold(rad, unreliable);
        let rel_before = srv.player(rad).reliable_gold.unwrap();
        assert!(rel_before >= reliable);
        let cost = srv.player(rad).buyback_cost().unwrap();
        srv.hero(rad).buyback();
        srv.wait_for_respawn(rad, secs(2.0));
        let total_after = srv.player(rad).gold();
        let rel_after = srv.player(rad).reliable_gold.unwrap();
        let unrel_after = total_after - rel_after;
        // Allow at most +1 passive reliable gold tick during the buyback step.
        assert!(
            (total_after - (rel_before + unreliable - cost)).abs() <= 1,
            "total_after={total_after} rel_before={rel_before} unreliable={unreliable} cost={cost}"
        );
        assert_eq!(
            unrel_after,
            (unreliable - cost).max(0),
            "unreliable={unreliable} must be exhausted before reliable gold"
        );
    }

    // 2) Disassemble while dead preserves pre-death bought_tick and refuses sale of parts.
    let radiance = item_by_key("item_radiance").expect("item_radiance");
    let (mut srv, [rad]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).item(radiance)])
        .build();
    srv.advance(ms(100));
    srv.hero(rad).suicide();
    srv.wait_for_death(rad, secs(2.0));
    srv.hero(rad).disassemble_slot(ItemSlot(0));
    let gold_before = srv.player(rad).gold();
    srv.hero(rad)
        .try_order(Order::Sell { slot: ItemSlot(0) })
        .expect_rejected(RejectReason::HeroDead);
    assert_eq!(srv.player(rad).gold(), gold_before);

    // 3) Dead combine via unlock AND bag+stash auto-combine both inherit pre-death bought_tick.
    let relic = item_by_key("item_relic").expect("item_relic");
    let talisman = item_by_key("item_talisman_of_evasion").expect("item_talisman_of_evasion");
    let (mut srv_unlock, [h]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).item(relic)])
        .build();
    srv_unlock
        .hero(h)
        .set_combine_lock(relic, true)
        .item(talisman)
        .set_combine_lock(talisman, true);
    srv_unlock.advance(ms(100));
    srv_unlock.hero(h).suicide();
    srv_unlock.wait_for_death(h, secs(2.0));
    srv_unlock
        .hero(h)
        .order(Order::SetCombineLock {
            slot: ItemSlot(0),
            locked: false,
        })
        .order(Order::SetCombineLock {
            slot: ItemSlot(1),
            locked: false,
        });
    assert!(
        srv_unlock
            .player(h)
            .kit
            .as_ref()
            .unwrap()
            .items
            .iter()
            .flatten()
            .any(|i| i.id == radiance),
        "unlocked parts combine into Radiance while dead"
    );
    srv_unlock
        .hero(h)
        .try_order(Order::Sell { slot: ItemSlot(0) })
        .expect_rejected(RejectReason::HeroDead);

    // Bag (pre-death relic) + stash (post-death talisman) auto-combine while dead refuses sale.
    let (mut srv_stash, [h]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .item(relic)
            .gold(5000)])
        .build();
    srv_stash.advance(ms(100));
    srv_stash.hero(h).suicide();
    srv_stash.wait_for_death(h, secs(2.0));
    srv_stash.hero(h).buy(talisman);
    srv_stash
        .hero(h)
        .try_order(Order::Sell { slot: ItemSlot(0) })
        .expect_rejected(RejectReason::HeroDead);

    // 4) Item marked for_sale away from shop before death does NOT auto-sell while dead,
    //    and survives until respawn at fountain where it auto-sells!
    let (mut srv_fs, [h]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .fixed_respawn(secs(2.0))
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(ARENA_WEST)
            .item(ItemId::BOOTS)
            .gold(0)])
        .build();
    srv_fs.hero(h).sell(ItemId::BOOTS);
    assert_eq!(srv_fs.view(h).item(ItemId::BOOTS).selling, Some(true));
    srv_fs.hero(h).suicide();
    srv_fs.wait_for_death(h, secs(2.0));
    let gold_while_dead = srv_fs.player(h).gold();
    srv_fs.advance(secs(1.0));
    assert_eq!(
        srv_fs.player(h).gold(),
        gold_while_dead,
        "for_sale item must not auto-sell while dead"
    );
    srv_fs.wait_for_respawn(h, secs(5.0));
    srv_fs.wait_until(
        secs(1.0),
        "for_sale item auto-sells on respawn at fountain",
        |s| !s.view(h).has_item(ItemId::BOOTS),
    );
    assert!(srv_fs.player(h).gold() > gold_while_dead);
}

#[test]
fn magic_stick_vision_priority_mute_and_courier_return_items_ownership() {
    // 1) Magic Stick/Wand requires enemy visibility, main inventory, unmuted, and charges at most 1.
    // Night vision is 800u < 950u separation < 1200u Magic Stick range!
    let (mut srv, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .learn(AbilityId::RAZE_NEAR, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST + Vec2::from_ints(950, 0))
                .item(ItemId::MAGIC_WAND)
                .item(ItemId::MAGIC_STICK)
                .item(ItemId::MAGIC_STICK)
                .item(ItemId::MAGIC_STICK),
        ])
        .build();

    // Move slot 3 Stick to backpack slot 6; move slot 2 Stick to backpack slot 7, let backpack
    // grace expire, then swap back to slot 2 so slot 2 is backpack-muted (`mute_left > 0`).
    srv.hero(dire)
        .move_item(ItemSlot(3), ItemSlot(6))
        .move_item(ItemSlot(2), ItemSlot(7));
    srv.advance(secs(7.0));
    srv.hero(dire).move_item(ItemSlot(7), ItemSlot(2));
    assert!(
        srv.view(dire).items[2].expect("muted stick").mute_left > 0,
        "fixture: slot 2 stick must be backpack-muted"
    );
    assert!(
        srv.view_of(dire).seat_hero(rad).is_none(),
        "fixture: Radiant must be fogged to Dire at 950u night separation"
    );

    // Fogged cast charges NOTHING.
    srv.hero(rad).cast(AbilityId::RAZE_NEAR).until_cast();
    for slot in [0, 1, 2, 6] {
        assert_eq!(
            srv.view(dire).items[slot].expect("item").charges,
            Some(0),
            "fogged cast must not charge slot {slot}"
        );
    }

    // Reveal Radiant and cast again -> ONLY highest-priority unmuted main-inventory Wand (slot 0) charges.
    srv.all_vision(true);
    srv.hero(rad).refresh();
    srv.wait_until(secs(1.0), "Dire sees Radiant", |s| {
        s.view_of(dire).seat_hero(rad).is_some()
    });
    srv.hero(rad).cast(AbilityId::RAZE_NEAR).until_cast();
    assert_eq!(
        srv.view(dire).items[0].unwrap().charges,
        Some(1),
        "Wand charges"
    );
    assert_eq!(
        srv.view(dire).items[1].unwrap().charges,
        Some(0),
        "at most 1 charges"
    );
    assert_eq!(
        srv.view(dire).items[2].unwrap().charges,
        Some(0),
        "muted stick does not charge"
    );
    assert_eq!(
        srv.view(dire).items[6].unwrap().charges,
        Some(0),
        "backpack stick does not charge"
    );

    // 2) Courier Return Items stashes only owner's items and leaves teammate's items aboard.
    let (mut srv2, [ally0, ally1]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(ItemId::IRON_BRANCH),
            SeatSpec::radiant(HeroId::LINA).item(ItemId::CIRCLET),
        ])
        .build();
    let cour = srv2.courier_unit(ally0);
    srv2.hero(ally0).put_item(ItemId::IRON_BRANCH, cour);
    srv2.hero(ally1).put_item(ItemId::CIRCLET, cour);
    srv2.wait_until(secs(3.0), "courier holds both ally items", |s| {
        let c = s.unit_view(cour);
        c.has_item(ItemId::IRON_BRANCH) && c.has_item(ItemId::CIRCLET)
    });
    let return_ab = srv2
        .unit_view(cour)
        .abilities
        .iter()
        .find(|ab| ab.courier_role == Some(CourierAbilityRole::ReturnStash))
        .expect("ReturnItems courier ability")
        .id;
    srv2.unit(cour).cast(return_ab).until_cast();
    srv2.wait_until(secs(3.0), "owner's Iron Branch returned to stash", |s| {
        !s.unit_view(cour).has_item(ItemId::IRON_BRANCH)
    });
    let ally0_player = srv2.player(ally0);
    let stash = ally0_player.stash.as_ref().expect("own stash");
    assert!(
        stash.iter().flatten().all(|s| s.owner == SlotId(0)),
        "stash must contain only owner's items"
    );
    assert!(
        srv2.unit_view(cour).has_item(ItemId::CIRCLET),
        "teammate's Circlet must remain aboard courier"
    );
}

#[test]
fn scheduled_economy_events_deliver_gold_and_sellable_items_deterministically() {
    let (mut srv, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .economy_events(vec![EconomyEvent {
            slot: SlotId(0),
            at: secs(2.0),
            gold: 1_000,
            items: vec![ItemId::CIRCLET, ItemId::BOOTS],
        }])
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    srv.advance(secs(1.0));
    assert_eq!(srv.player(rad).gold(), srv.player(dire).gold());
    assert!(!srv.view(rad).has_item(ItemId::BOOTS));

    srv.wait_until(secs(3.0), "EconomyEvent delivers Boots and Circlet", |s| {
        s.view(rad).has_item(ItemId::BOOTS) && s.view(rad).has_item(ItemId::CIRCLET)
    });
    assert_eq!(srv.player(rad).gold(), srv.player(dire).gold() + 1_000);
    assert!(!srv.view(dire).has_item(ItemId::BOOTS));

    // Gifted Boots sell back at full 500g refund within 10s grace like bought items.
    let before = srv.player(rad).gold();
    srv.hero(rad).sell(ItemId::BOOTS);
    assert!(!srv.view(rad).has_item(ItemId::BOOTS));
    assert_eq!(srv.player(rad).gold(), before + 500);

    // Determinism across two identical matches with economy events vs plain match.
    let run = |with_events: bool| {
        let mut b = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::SoloMid)
            .no_creeps()
            .with_spectator();
        if with_events {
            b = b.economy_events(vec![
                EconomyEvent {
                    slot: SlotId(1),
                    at: secs(0.0),
                    gold: 300,
                    items: vec![ItemId::SLIPPERS],
                },
                EconomyEvent {
                    slot: SlotId(0),
                    at: secs(2.0),
                    gold: -200,
                    items: vec![ItemId::MANGO, ItemId::CIRCLET],
                },
            ]);
        }
        let (mut s, [_r, _d]) = b
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        s.advance(secs(4.0));
        without_handles(s.full_view().as_view())
    };
    let a = run(true);
    let b = run(true);
    let plain = run(false);
    assert_eq!(a, b, "EconomyEvents replay identically");
    assert_ne!(a, plain, "EconomyEvents alter match state");
}
