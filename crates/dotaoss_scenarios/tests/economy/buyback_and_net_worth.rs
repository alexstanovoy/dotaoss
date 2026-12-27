//! Protocol-only E2E tests for buyback, net-worth accounting, buyback-abuse guards (dead
//! disassemble/combine/for-sale), Magic Stick vision/mute rules, courier return-items ownership,
//! and scheduled `EconomyEvent` delivery.

use dotaoss_replay::meta::MetaRecord;
use dotaoss_replay::meta::Recorder;
use dotaoss_replay::meta::decode as decode_meta;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::SeatedBuilder;
use std::time::Duration;

use dotaoss_client::IssuedOrder;
use dotaoss_core::{DEMO_ID, fountain_landing_aim, item_def, map_of};
use dotaoss_proto::{
    AbilityId as Ab, Cheat, CourierAbilityRole, EventKind, HeroId, ItemId, ItemSlot, Order,
    RejectReason as Rj, ReplayRecord, RulePreset, ServerMsg, SlotId, Target, Team,
};
use dotaoss_testkit::{
    DurationExt, EconomyEvent, Seat, SeatHandle, TestServer, item, offset, without_handles,
};

fn demo_solo(seat: Seat) -> (TestServer, SeatHandle) {
    let (s, [h]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([seat])
        .build();
    (s, h)
}

fn demo_duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([rad, dire])
        .build()
}

fn cost_of(s: &TestServer, seat: SeatHandle) -> i32 {
    s.player(seat).buyback_cost().expect("own buyback cost")
}

fn bb_formula(nw: i32) -> i32 {
    200 + nw / 13
}

fn reject_bb(s: &mut TestServer, seat: SeatHandle, want: Rj) {
    s.hero(seat)
        .try_seat_order(dotaoss_proto::SeatOrder::Buyback)
        .expect_rejected(want);
}

fn reject_sell0(s: &mut TestServer, seat: SeatHandle, want: Rj) {
    s.hero(seat)
        .try_order(Order::Sell {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(want);
}

fn bought_back_slots(s: &TestServer, viewer: SeatHandle) -> Vec<SlotId> {
    s.events_for(viewer)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::BoughtBack { slot } => Some(slot),
            _ => None,
        })
        .collect()
}

fn item_cost(id: ItemId) -> i32 {
    item_def(id).unwrap().cost
}

fn die(s: &mut TestServer, seat: SeatHandle) {
    s.hero(seat).suicide();
    s.wait_death(seat);
}

fn die_and_buyback(s: &mut TestServer, seat: SeatHandle) -> i32 {
    die(s, seat);
    let cost = cost_of(s, seat);
    s.hero(seat).buyback();
    s.wait_respawn(seat);
    cost
}

fn econ_ev(slot: u8, at_secs: f64, gold: i32, items: Vec<ItemId>) -> EconomyEvent {
    EconomyEvent {
        slot: SlotId::new(slot).expect("slot"),
        at: at_secs.s(),
        gold,
        items,
    }
}

#[test]
fn buyback_revives_at_fountain_with_full_pools_exact_gold_and_refuses_standing_or_short_gold() {
    let (mut s, [rad, _]) = demo_duel(
        Seat::rad(HeroId::SHADOW_FIEND).gold(50_000),
        Seat::dire(HeroId::SHADOW_FIEND),
    );
    let start_pos = s.view(rad).pos;
    reject_bb(&mut s, rad, Rj::HeroAlive);

    s.hero(rad)
        .at(offset(start_pos, 500, 0))
        .set_pools(20, 20)
        .suicide();
    s.wait_death(rad);
    assert!(cost_of(&s, rad) > 0);

    s.hero(rad).set_gold(100);
    assert!(cost_of(&s, rad) > 100);
    reject_bb(&mut s, rad, Rj::NotEnoughGold);
    assert!(!s.is_alive(rad));

    // Exact gold g == 200 + g / 13 => g = 216.
    s.hero(rad).set_gold(216);
    assert_eq!(cost_of(&s, rad), 216);
    s.hero(rad).buyback();
    s.wait_respawn(rad);

    let hero = s.view(rad);
    assert_eq!(
        (s.player(rad).gold(), hero.hp, hero.mana),
        (0, hero.max_hp, hero.max_mana)
    );
    s.observe(rad).pos.assert_eq(start_pos);
}

#[test]
fn buyback_cooldown_480s_next_death_25s_penalty_one_shot_and_no_ability_cd_refresh() {
    let (mut s, [rad, dire]) = demo_duel(
        Seat::rad(HeroId::SHADOW_FIEND)
            .learn(Ab::RAZE_NEAR, 1)
            .gold(50_000),
        Seat::dire(HeroId::SHADOW_FIEND),
    );

    s.hero(rad).cast(Ab::RAZE_NEAR).until_cast();
    let cd_before = s.view(rad).ability_cooldown_remaining(Ab::RAZE_NEAR);
    assert!(cd_before > 1.s());

    die(&mut s, rad);
    let plain_respawn = s.player(rad).respawn_remaining();
    s.hero(rad).buyback();
    s.wait_respawn(rad);

    let cd_after = s.view(rad).ability_cooldown_remaining(Ab::RAZE_NEAR);
    assert!(
        cd_after > Duration::ZERO && cd_after <= cd_before,
        "buyback must not refresh CD"
    );
    let cd_rem = s.player(rad).buyback_cooldown_remaining();
    assert!(cd_rem >= 479.s() && cd_rem <= 480.s());

    // Second death pays one-shot +25s penalty (public to enemy too).
    die(&mut s, rad);
    let pen_respawn = s.player(rad).respawn_remaining();
    assert_eq!(
        pen_respawn,
        s.view_of(dire)
            .seat_player(rad)
            .unwrap()
            .respawn_remaining()
    );
    let delta = pen_respawn.saturating_sub(plain_respawn);
    assert!(
        delta >= 24.5.s()
            && delta <= 25.5.s()
            && s.player(rad).buyback().unwrap().respawn_penalty.is_zero()
    );
    reject_bb(&mut s, rad, Rj::OnCooldown);

    // Third death returns to plain respawn.
    s.wait_for_respawn(rad, 45.s());
    die(&mut s, rad);
    // Same level, no penalty left: the same respawn time to the tick.
    assert_eq!(s.player(rad).respawn_remaining(), plain_respawn);
    s.wait_for_respawn(rad, 20.s());

    let left = s.player(rad).buyback_cooldown_remaining();
    assert!(left > 1.s());
    s.advance(left.saturating_sub(1.s()));
    die(&mut s, rad);
    assert!(!s.player(rad).is_buyback_ready());
    reject_bb(&mut s, rad, Rj::OnCooldown);
    s.wait_until(3.s(), "buyback CD finishes", |s| {
        s.player(rad).is_buyback_ready()
    });
    s.hero(rad).buyback();
    s.wait_respawn(rad);
}

#[test]
fn buyback_cost_formula_ignores_clock_level_death_and_enemy_held_boots() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND).gold(600),
            Seat::dire(HeroId::SHADOW_FIEND).gold(600),
        ])
        .build();

    assert_eq!(cost_of(&s, rad), bb_formula(600));
    s.hero(rad).level(20);
    s.set_game_time(40 * 60);
    s.hero(rad).set_gold(2600);
    assert_eq!(cost_of(&s, rad), bb_formula(2600));
    die(&mut s, rad);
    assert_eq!(cost_of(&s, rad), bb_formula(s.player(rad).gold()));
    s.hero(rad).respawn();
    s.wait_respawn(rad);

    let meet = fountain_landing_aim(map_of(DEMO_ID), Team::Radiant);
    s.hero(rad).at(meet).set_gold(600);
    s.hero(dire).at(meet).item(ItemId::BOOTS).set_gold(600);
    assert_eq!(cost_of(&s, dire), bb_formula(1100));
    s.hero(dire).drop_item(ItemId::BOOTS, Target::None);
    let boots_loot = s.wait_for_loot(rad, ItemId::BOOTS, 3.s());
    assert_eq!(
        (cost_of(&s, dire), cost_of(&s, rad)),
        (bb_formula(1100), bb_formula(600))
    );
    s.hero(rad).take(Target::Unit(boots_loot));
    s.wait_for_item(rad, ItemId::BOOTS, 3.s());
    s.hero(rad).set_gold(600);
    s.hero(dire).set_gold(600);
    assert_eq!(
        (cost_of(&s, rad), cost_of(&s, dire)),
        (bb_formula(600), bb_formula(600))
    );
}

#[test]
fn buyback_net_worth_bottle_retains_full_worth_when_empty() {
    let (mut s, [h]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND)
        .item(ItemId::BOTTLE)
        .gold(600)])
    .build();
    assert_eq!(
        (
            item_cost(ItemId::BOTTLE),
            s.view(h).item_charges(ItemId::BOTTLE),
            cost_of(&s, h)
        ),
        (675, 3, bb_formula(1275))
    );
    for _ in 0..3 {
        s.hero(h).use_item(ItemId::BOTTLE).until_cast();
        s.wait_for_item_ready(h, ItemId::BOTTLE, 2.s());
    }
    s.hero(h).set_gold(600);
    assert_eq!(
        (s.view(h).item_charges(ItemId::BOTTLE), cost_of(&s, h)),
        (0, bb_formula(1275))
    );
}

#[test]
fn buyback_net_worth_consumable_stacks_scale_with_charges() {
    let (mut s, [h]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND)
        .items([ItemId::CLARITY, ItemId::CLARITY])
        .gold(600)])
    .build();
    let cc = item_cost(ItemId::CLARITY);
    assert_eq!(
        (s.view(h).item_charges(ItemId::CLARITY), cost_of(&s, h)),
        (2, bb_formula(600 + 2 * cc))
    );
    s.hero(h)
        .use_item_on(ItemId::CLARITY, h)
        .until_cast()
        .set_gold(600);
    assert_eq!(
        (s.view(h).item_charges(ItemId::CLARITY), cost_of(&s, h)),
        (1, bb_formula(600 + cc))
    );
    s.hero(h)
        .use_item_on(ItemId::CLARITY, h)
        .until_cast()
        .set_gold(600);
    assert!(!s.view(h).has_item(ItemId::CLARITY) && cost_of(&s, h) == bb_formula(600));
}

#[test]
fn buyback_net_worth_empty_stick_free_vs_bought_tp_and_ward_dispenser() {
    let (mut s, h) = demo_solo(
        Seat::rad(HeroId::SHADOW_FIEND)
            .item(ItemId::MAGIC_STICK)
            .gold(600),
    );
    let (stick_c, tp_c) = (
        item_cost(ItemId::MAGIC_STICK),
        item_cost(ItemId::TOWN_PORTAL_SCROLL),
    );
    assert_eq!(
        (s.view(h).item_charges(ItemId::MAGIC_STICK), cost_of(&s, h)),
        (0, bb_formula(600 + stick_c))
    );
    s.hero(h)
        .set_gold(600 + tp_c)
        .buy(ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(
        (
            s.player(h).gold(),
            s.view(h).item_charges(ItemId::TOWN_PORTAL_SCROLL),
            cost_of(&s, h)
        ),
        (600, 2, bb_formula(600 + stick_c + tp_c))
    );

    let (s2, h2) = demo_solo(
        Seat::rad(HeroId::SHADOW_FIEND)
            .items([
                ItemId::OBSERVER_WARD,
                ItemId::SENTRY_WARD,
                ItemId::SENTRY_WARD,
            ])
            .gold(600),
    );
    assert!(
        s2.view(h2).has_item(ItemId::WARD_DISPENSER)
            && cost_of(&s2, h2) == bb_formula(600 + 2 * item_cost(ItemId::SENTRY_WARD))
    );
}

#[test]
fn reincarnating_hero_blocks_buyback_checks_gold_first_and_preserves_penalty() {
    let (mut s, [rad, _]) = demo_duel(
        Seat::rad(HeroId::SHADOW_FIEND).gold(50_000),
        Seat::dire(HeroId::SHADOW_FIEND),
    );
    die_and_buyback(&mut s, rad);
    s.hero(rad).reset_buyback().item(ItemId::AEGIS);
    let deaths = s.player(rad).deaths;
    s.hero(rad).suicide();
    s.wait_until(1.s(), "Aegis reincarnation", |s| {
        s.player(rad).is_reincarnating()
    });
    assert_eq!(s.player(rad).deaths, deaths);

    reject_bb(&mut s, rad, Rj::HeroAlive);
    let saved_gold = s.player(rad).gold();
    s.hero(rad).set_gold(0);
    reject_bb(&mut s, rad, Rj::NotEnoughGold);
    s.hero(rad).set_gold(saved_gold);

    s.wait_respawn(rad);
    assert!(
        s.player(rad).gold() == saved_gold
            && !s.player(rad).buyback().unwrap().respawn_penalty.is_zero()
    );
    s.hero(rad).suicide();
    s.wait_death(rad);
    assert!(s.player(rad).respawn_remaining() >= 36.s());
}

#[test]
fn buyback_visibility_replay_parity_and_determinism() {
    let run_match = || {
        let (mut s, [rad, dire]) = TestServer::builder()
            .map(DEMO_ID)
            .no_creeps()
            .with_replay_parity()
            .with_spectator()
            .seats([
                Seat::rad(HeroId::SHADOW_FIEND).gold(9_000),
                Seat::dire(HeroId::SHADOW_FIEND).gold(9_000),
            ])
            .build();
        let before = s.view_of(dire).seat_player(rad).unwrap();
        assert_eq!((before.bought_back_at, before.buyback()), (None, None));
        let mark = s.checkpoint();
        s.advance(1.s());
        die_and_buyback(&mut s, rad);
        assert_eq!(
            (bought_back_slots(&s, rad), bought_back_slots(&s, dire)),
            (vec![SlotId::of::<0>()], vec![SlotId::of::<0>()])
        );
        let enemy = s.view_of(dire).seat_player(rad).unwrap();
        assert!(
            enemy.bought_back_at.is_some()
                && enemy.buyback().is_none()
                && enemy.as_view().gold().is_none()
        );
        assert!(
            s.full_view().seat_player(rad).unwrap().buyback().is_some()
                && s.full_view().seat_player(dire).unwrap().buyback().is_some()
        );
        let records = s.replay_records();
        assert!(records.iter().any(|r| matches!(r, ReplayRecord::Orders { orders, .. } if orders.iter().any(|o| o.order == dotaoss_proto::RecordedOrder::Seat(dotaoss_proto::SeatOrder::Buyback)))));
        assert!(records.iter().any(|r| matches!(
            r,
            ReplayRecord::Msg(ServerMsg::Spectate(full)) if full.events.iter().any(|e| matches!(e, EventKind::BoughtBack { slot } if *slot == SlotId::of::<0>()))
        )));
        s.assert_all_replay_parity_since(mark);
        without_handles(s.full_view().as_view())
    };
    assert_eq!(
        run_match(),
        run_match(),
        "identical buyback sequence is deterministic"
    );
}

#[test]
fn buyback_targeting_rules_and_simultaneous_spam_guard() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND).gold(50_000),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.hero(dire)
        .at(fountain_landing_aim(map_of(DEMO_ID), Team::Radiant));
    s.hero(rad).suicide();
    s.wait_death(rad);
    let gold = s.player(rad).gold();

    // `SeatOrder::Buyback` has no unit selector, so targeting a courier or enemy unit is unrepresentable.
    reject_bb(&mut s, dire, Rj::HeroAlive);
    assert_eq!(s.player(rad).gold(), gold);

    let cost = cost_of(&s, rad);
    assert_eq!(
        s.step_seat_orders_raw(&vec![
            (
                rad,
                IssuedOrder::seat(dotaoss_proto::SeatOrder::Buyback)
            );
            5
        ])[rad.index()],
        [Rj::HeroAlive; 4]
    );
    assert!(s.is_alive(rad) && s.player(rad).gold() == gold - cost);
}

#[test]
fn buyback_last_moment_succeeds_and_post_respawn_is_refused() {
    let (mut s1, h1) = demo_solo(Seat::rad(HeroId::SHADOW_FIEND).gold(50_000));
    die(&mut s1, h1);
    s1.wait_until(15.s(), "1 step before respawn", |s| {
        s.player(h1).respawn_left == dotaoss_proto::Ticks::new(1)
    });
    let (g1, c1) = (s1.player(h1).gold(), cost_of(&s1, h1));
    s1.hero(h1).buyback();
    assert!(
        s1.is_alive(h1)
            && s1.player(h1).gold() == g1 - c1
            && !s1.player(h1).buyback().unwrap().respawn_penalty.is_zero()
    );

    let (mut s2, h2) = demo_solo(Seat::rad(HeroId::SHADOW_FIEND).gold(50_000));
    die(&mut s2, h2);
    s2.wait_for_respawn(h2, 15.s());
    reject_bb(&mut s2, h2, Rj::HeroAlive);
    assert_eq!(s2.player(h2).bought_back_at, None);
}

#[test]
fn buyback_cheats_refresh_wtf_reset_and_suicide_while_dead() {
    let (mut s, rad) = demo_solo(Seat::rad(HeroId::SHADOW_FIEND).gold(50_000));
    die_and_buyback(&mut s, rad);
    s.hero(rad).refresh();
    s.wtf(true);
    die(&mut s, rad);
    reject_bb(&mut s, rad, Rj::OnCooldown);

    let (deaths_now, resp_now) = (s.player(rad).deaths, s.player(rad).respawn_remaining());
    s.hero(rad).suicide();
    assert!(s.player(rad).deaths == deaths_now && s.player(rad).respawn_remaining() < resp_now);

    s.hero(rad).reset_buyback();
    assert!(s.player(rad).is_buyback_ready());
    s.hero(rad).buyback();
    s.wait_respawn(rad);
    s.hero(rad).reset_buyback();
    assert!(!s.player(rad).buyback().unwrap().respawn_penalty.is_zero());
    s.hero(rad).respawn();
    assert_eq!(
        s.player(rad).buyback().unwrap().respawn_penalty,
        dotaoss_proto::Ticks::ZERO
    );
}

#[test]
fn buyback_cheats_disabled_refuses_suicide_and_reset_buyback() {
    let (mut s, [rad]) = TestServer::builder()
        .map(DEMO_ID)
        .cheats(false)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    for cheat in [Cheat::Suicide, Cheat::ResetBuyback] {
        s.hero(rad).try_cheat(cheat).expect_rejected(Rj::NoCheats);
    }
    assert!(s.is_alive(rad));
}

#[test]
fn buyback_solo_mid_death_still_counts_toward_death_limit() {
    let (mut mid, [rad, _]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    die_and_buyback(&mut mid, rad);
    assert!(mid.player(rad).deaths == 1 && mid.session(rad).ended().is_none());
    mid.hero(rad).suicide();
    assert!(mid.session(rad).ended().is_some());
}

#[test]
fn buyback_same_frame_sell_before_buyback_order() {
    let stage = || {
        let (mut s, h) = demo_solo(Seat::rad(HeroId::SHADOW_FIEND));
        die(&mut s, h);
        s.hero(h).item(ItemId::BOOTS).set_gold(100);
        assert_eq!(cost_of(&s, h), bb_formula(600));
        (s, h)
    };
    let (sell, bb) = (
        IssuedOrder::hero(Order::Sell {
            slot: ItemSlot::of::<0>(),
        }),
        IssuedOrder::seat(dotaoss_proto::SeatOrder::Buyback),
    );

    let (mut s_ok, h_ok) = stage();
    s_ok.step_issued(h_ok, &[sell.clone(), bb.clone()]);
    assert!(s_ok.is_alive(h_ok) && s_ok.player(h_ok).gold() == 600 - bb_formula(600));

    let (mut s_bad, h_bad) = stage();
    assert_eq!(
        s_bad.step_seat_orders_raw(&[(h_bad, bb), (h_bad, sell)])[h_bad.index()],
        [Rj::NotEnoughGold]
    );
    assert!(!s_bad.is_alive(h_bad) && s_bad.player(h_bad).gold() == 600);
}

#[test]
fn buyback_spends_unreliable_gold_before_reliable() {
    for unreliable in [400_i32, 70] {
        let (mut s, [rad]) = TestServer::builder()
            .no_creeps()
            .seats([Seat::rad(HeroId::SHADOW_FIEND)])
            .build();
        s.grant_reliable_gold(rad, 500);
        let reliable = s.player(rad).reliable_gold();
        s.set_unreliable_gold(rad, unreliable);
        die(&mut s, rad);
        s.set_unreliable_gold(rad, unreliable);
        let rel_before = s.player(rad).reliable_gold();
        assert!(rel_before >= reliable);
        let cost = cost_of(&s, rad);
        s.hero(rad).buyback();
        s.wait_respawn(rad);
        let (total_after, rel_after) = (s.player(rad).gold(), s.player(rad).reliable_gold());
        // Before the horn there is no passive income: the buyback is the only change.
        assert_eq!(total_after, rel_before + unreliable - cost);
        assert_eq!(total_after - rel_after, (unreliable - cost).max(0));
    }
}

#[test]
fn buyback_dead_disassemble_and_combine_preserve_pre_death_unsellability() {
    let (radiance, relic, talisman) = (
        item("item_radiance"),
        item("item_relic"),
        item("item_talisman_of_evasion"),
    );

    let (mut s, rad) = demo_solo(Seat::rad(HeroId::SHADOW_FIEND).item(radiance));
    s.advance(100.ms());
    die(&mut s, rad);
    s.hero(rad).disassemble_slot(ItemSlot::of::<0>());
    let g0 = s.player(rad).gold();
    reject_sell0(&mut s, rad, Rj::HeroDead);
    assert_eq!(s.player(rad).gold(), g0);

    let (mut s_u, h) = demo_solo(Seat::rad(HeroId::SHADOW_FIEND).item(relic));
    s_u.hero(h)
        .set_combine_lock(relic, true)
        .item(talisman)
        .set_combine_lock(talisman, true);
    s_u.advance(100.ms());
    die(&mut s_u, h);
    let unlock = |i| Order::SetCombineLock {
        slot: ItemSlot::new(i).expect("slot"),
        locked: false,
    };
    s_u.hero(h).order(unlock(0)).order(unlock(1));
    assert!(
        s_u.player(h)
            .kit()
            .unwrap()
            .items
            .iter()
            .flatten()
            .any(|i| i.id == radiance)
    );
    reject_sell0(&mut s_u, h, Rj::HeroDead);

    let (mut s_st, h2) = demo_solo(Seat::rad(HeroId::SHADOW_FIEND).item(relic).gold(5000));
    s_st.advance(100.ms());
    die(&mut s_st, h2);
    s_st.hero(h2).buy(talisman);
    reject_sell0(&mut s_st, h2, Rj::HeroDead);
}

#[test]
fn buyback_for_sale_item_waits_until_respawn_at_fountain() {
    let (mut s, [h]) =
        TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::BOOTS).gold(0)])
            .fixed_respawn(2.s())
            .build();
    s.hero(h).sell(ItemId::BOOTS);
    assert_eq!(s.view(h).item(ItemId::BOOTS).selling(), Some(true));
    die(&mut s, h);
    let gold_dead = s.player(h).gold();
    s.advance(1.s());
    assert_eq!(s.player(h).gold(), gold_dead, "for_sale waits for respawn");
    s.wait_respawn(h);
    s.wait_for_item_gone(h, ItemId::BOOTS, 1.s());
    assert!(s.player(h).gold() > gold_dead);
}

#[test]
fn magic_stick_vision_priority_mute_and_backpack_rules() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).learn(Ab::RAZE_NEAR, 1),
        Seat::dire(HeroId::SHADOW_FIEND).east(950).items([
            ItemId::MAGIC_WAND,
            ItemId::MAGIC_STICK,
            ItemId::MAGIC_STICK,
            ItemId::MAGIC_STICK,
        ]),
    ])
    .with_fog()
    .night()
    .build();

    s.hero(dire)
        .move_item(ItemSlot::of::<3>(), ItemSlot::of::<6>())
        .move_item(ItemSlot::of::<2>(), ItemSlot::of::<7>());
    s.advance(7.s());
    s.hero(dire)
        .move_item(ItemSlot::of::<7>(), ItemSlot::of::<2>());
    assert!(!s.view(dire).items[2].unwrap().mute_left().is_zero() && !s.can_see(dire, rad));

    s.hero(rad).cast(Ab::RAZE_NEAR).until_cast();
    assert_eq!(
        [0, 1, 2, 6].map(|i| s.view(dire).items[i].unwrap().charges),
        [Some(0); 4]
    );

    s.all_vision(true);
    s.hero(rad).refresh();
    s.wait_until(1.s(), "Dire sees Radiant", |s| s.can_see(dire, rad));
    s.hero(rad).cast(Ab::RAZE_NEAR).until_cast();
    assert_eq!(
        [0, 1, 2, 6].map(|i| s.view(dire).items[i].unwrap().charges),
        [Some(1), Some(0), Some(0), Some(0)]
    );
}

#[test]
fn courier_return_items_stashes_only_owners_items() {
    let (mut s, [ally0, ally1]) = TestServer::builder()
        .no_creeps()
        .seats([
            Seat::rad(HeroId::AXE).item(ItemId::IRON_BRANCH),
            Seat::rad(HeroId::LINA).item(ItemId::CIRCLET),
        ])
        .build();
    let cour = s.courier_unit(ally0);
    s.hero(ally0).put_item(ItemId::IRON_BRANCH, cour);
    s.hero(ally1).put_item(ItemId::CIRCLET, cour);
    s.wait_until(3.s(), "courier holds both", |s| {
        s.unit_view(cour).has_item(ItemId::IRON_BRANCH)
            && s.unit_view(cour).has_item(ItemId::CIRCLET)
    });
    let return_ab = s
        .unit_view(cour)
        .abilities
        .iter()
        .find(|ab| {
            dotaoss_core::courier_ability_role(ab.id) == Some(CourierAbilityRole::ReturnStash)
        })
        .expect("ReturnStash")
        .id;
    s.unit(cour).cast(return_ab).until_cast();
    s.wait_until(3.s(), "Branch stashed", |s| {
        !s.unit_view(cour).has_item(ItemId::IRON_BRANCH)
    });
    assert!(
        s.player(ally0)
            .stash()
            .unwrap()
            .iter()
            .flatten()
            .all(|it| it.owner == SlotId::of::<0>())
    );
    assert!(s.unit_view(cour).has_item(ItemId::CIRCLET));
}

#[test]
fn scheduled_economy_events_deliver_gold_and_sellable_items_deterministically() {
    let sf = || {
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ]
    };
    let (mut s, [rad, dire]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .economy_events(vec![econ_ev(
            0,
            2.0,
            1_000,
            vec![ItemId::CIRCLET, ItemId::BOOTS],
        )])
        .seats(sf())
        .build();

    s.advance(1.s());
    assert!(s.player(rad).gold() == s.player(dire).gold() && !s.view(rad).has_item(ItemId::BOOTS));

    s.wait_until(3.s(), "EconomyEvent delivers", |s| {
        s.view(rad).has_item(ItemId::BOOTS) && s.view(rad).has_item(ItemId::CIRCLET)
    });
    assert!(
        s.player(rad).gold() == s.player(dire).gold() + 1_000
            && !s.view(dire).has_item(ItemId::BOOTS)
    );

    let before = s.player(rad).gold();
    s.hero(rad).sell(ItemId::BOOTS);
    assert!(!s.view(rad).has_item(ItemId::BOOTS) && s.player(rad).gold() == before + 500);

    let run = |with_events: bool| {
        let mut b = TestServer::builder()
            .preset(RulePreset::SoloMid)
            .no_creeps()
            .with_spectator();
        if with_events {
            b = b.economy_events(vec![
                econ_ev(1, 0.0, 300, vec![ItemId::SLIPPERS]),
                econ_ev(0, 2.0, -200, vec![ItemId::MANGO, ItemId::CIRCLET]),
            ]);
        }
        let (mut s, _) = b.seats(sf()).build();
        s.advance(4.s());
        without_handles(s.full_view().as_view())
    };
    let (a, b, plain) = (run(true), run(true), run(false));
    assert!(a == b && a != plain);
}

fn price_of(item: ItemId) -> i32 {
    item_def(item).expect("item in catalog").cost
}

fn match_info(s: &TestServer) -> dotaoss_proto::MatchInfo {
    match s.match_start_msg() {
        dotaoss_proto::ServerMsg::MatchStart { info } => *info,
        other => panic!("expected MatchStart, got {other:?}"),
    }
}

fn pregame<const N: usize>(ticks: u32, seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::builder()
        .no_creeps()
        .rule(move |r| r.pregame_ticks = dotaoss_proto::Ticks::new(ticks))
        .all_vision(true)
        .seats(seats)
}

fn record_meta(s: &TestServer, with_view: bool) -> Vec<MetaRecord> {
    let mut rec = Recorder::new();
    rec.start(&match_info(s));
    if with_view {
        rec.view(s.full_view().as_view());
    }
    decode_meta(&rec.finish())
        .expect("valid replay meta")
        .records
}

#[test]
fn net_worth_and_buyback_track_half_price_sales_ground_items_and_charges() {
    use dotaoss_core::buyback_cost;
    use dotaoss_core::rules;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_replay::meta::MetaRecord;
    use dotaoss_replay::meta::stat;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::offset;

    let (mut s, [r, d]) = pregame(
        3000,
        [
            Seat::rad(HeroId::SHADOW_FIEND).gold(1200),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    )
    .with_spectator()
    .with_replay_parity()
    .build();
    s.hero(r).buy(ItemId::BOOTS);
    assert_eq!(s.player(r).current_net_worth(), Some(1200));
    assert_eq!(
        s.full_view().seat_player(r).unwrap().current_net_worth(),
        Some(1200)
    );
    assert_eq!(
        s.view_of(d).seat_player(r).unwrap().current_net_worth(),
        None
    );

    s.start_game();
    s.advance(11.s());
    let (g0, nw0) = (s.player(r).gold(), s.player(r).current_net_worth().unwrap());
    s.hero(r).sell(ItemId::BOOTS);
    let refund = price_of(ItemId::BOOTS) * rules::SELL_PCT / 100;
    // Passive income pays at most one gold in the tick the sale takes.
    assert!((0..=1).contains(&(s.player(r).gold() - g0 - refund)));
    // The only non-item change, including any passive income, is the observed gold delta.
    assert_eq!(
        s.player(r).current_net_worth().unwrap(),
        nw0 - price_of(ItemId::BOOTS) + (s.player(r).gold() - g0)
    );

    // Owned ground item preserves owner's NW.
    s.hero(r).buy(ItemId::BOOTS);
    let nw_drop = s.player(r).current_net_worth().unwrap();
    let drop_pos = offset(s.view(r).pos, 50, 0);
    s.hero(r).drop_item(ItemId::BOOTS, drop_pos);
    s.wait_until(1.s(), "Boots dropped", |s| {
        !s.view(r).has_item(ItemId::BOOTS)
    });
    let nw_after = s.player(r).current_net_worth().unwrap();
    assert!((nw_drop..=nw_drop + 2).contains(&nw_after));

    // Consuming Iron Branch + 1 Tango charge reduces NW while keeping remaining charges.
    s.hero(r).buy(ItemId::TANGO).buy(ItemId::IRON_BRANCH);
    let nw_t = s.player(r).current_net_worth().unwrap();
    let tree_spot = offset(s.view(r).pos, 120, 0);
    s.hero(r)
        .use_item_on(ItemId::IRON_BRANCH, tree_spot)
        .until_cast();
    s.hero(r).use_item_on(ItemId::TANGO, tree_spot).until_cast();
    let nw_charge = s.player(r).current_net_worth().unwrap();
    assert!(
        nw_charge < nw_t
            && nw_charge >= nw_t - price_of(ItemId::IRON_BRANCH) - price_of(ItemId::TANGO)
    );

    let sampled_nw = record_meta(&s, true).iter().find_map(|rec| match rec {
        MetaRecord::Sample { stats, .. } => stats
            .iter()
            .find(|(k, _)| *k == stat::NET_WORTH)
            .map(|(_, v)| *v),
        _ => None,
    });
    assert_eq!(sampled_nw, Some(i64::from(nw_charge)));

    // Death + Buyback conserves gold.
    s.hero(r).add_gold(2000);
    let (nw_pre, g_pre) = (s.player(r).current_net_worth().unwrap(), s.player(r).gold());
    s.hero(r).suicide();
    let loss = nw_pre / rules::DEATH_GOLD_LOSS_SHARE;
    // Passive income pays at most one gold in the tick the death takes.
    assert!((0..=1).contains(&(s.player(r).gold() - (g_pre - loss))));
    let bb_cost = buyback_cost(nw_pre - loss);
    let g_bb = s.player(r).gold();
    s.hero(r).buyback();
    assert!(s.is_alive(r) && (0..=1).contains(&(s.player(r).gold() - (g_bb - bb_cost))));
}

#[test]
fn clockwerk_eaten_chainmail_preserves_net_worth() {
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_testkit::Seat;

    let (mut s, [cw, _]) = pregame(
        900,
        [
            Seat::rad(HeroId::RATTLETRAP).gold(2000),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    )
    .build();
    let nw0 = s.player(cw).current_net_worth().unwrap();
    s.hero(cw)
        .buy(ItemId::CHAINMAIL)
        .use_item_on(ItemId::CHAINMAIL, cw)
        .until_cast();
    assert!(!s.view(cw).has_item(ItemId::CHAINMAIL));
    assert_eq!(s.player(cw).current_net_worth(), Some(nw0));
}

#[test]
#[ignore = "pv3 RED: enemy carrying a dropped Divine Rapier gains no net worth or buyback cost; live 7029 adds +5600 NW (2893 -> 8496, BB 422 -> 853), dotaoss 1324 vs expected 6924"]
fn enemy_carrying_dropped_divine_rapier_gains_rapier_net_worth_and_buyback_cost() {
    use dotaoss_core::buyback_cost;
    use dotaoss_testkit::ARENA_WEST;

    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(ARENA_WEST)
            .gold(1000)
            .items([ItemId::RAPIER, ItemId::GEM_OF_TRUE_SIGHT]),
        Seat::dire(HeroId::SVEN)
            .at(offset(ARENA_WEST, 120, 0))
            .gold(1000),
    ])
    .build();
    s.start_game();

    // Control: picking up an enemy-dropped Gem of True Sight adds 0 to enemy net worth.
    s.hero(rad)
        .drop_item(ItemId::GEM_OF_TRUE_SIGHT, offset(ARENA_WEST, 60, 0));
    let gem_id = s.wait_for_loot(dire, ItemId::GEM_OF_TRUE_SIGHT, 2.s());
    let dire_nw_before_gem = s.player(dire).current_net_worth().unwrap();
    let dire_g_before_gem = s.player(dire).gold();
    s.hero(dire).take(gem_id);
    s.wait_for_item(dire, ItemId::GEM_OF_TRUE_SIGHT, 2.s());
    let gem_passive = s.player(dire).gold() - dire_g_before_gem;
    assert_eq!(
        s.player(dire).current_net_worth().unwrap(),
        dire_nw_before_gem + gem_passive
    );

    // Live Dota 7.42a (build 7029): killing a Rapier carrier and picking up their dropped Divine
    // Rapier adds +5600 (Rapier cost) to the enemy carrier's net worth and updates buyback cost.
    s.hero(dire)
        .hit(rad, 50_000, dotaoss_proto::DamageKind::Pure);
    let rapier_id = s.wait_for_loot(dire, ItemId::RAPIER, 2.s());
    let dire_nw0 = s.player(dire).current_net_worth().unwrap();
    let dire_g0 = s.player(dire).gold();
    s.hero(dire).take(rapier_id);
    s.wait_for_item(dire, ItemId::RAPIER, 2.s());
    let passive_delta = s.player(dire).gold() - dire_g0;
    let want_nw = dire_nw0 + passive_delta + price_of(ItemId::RAPIER);
    assert_eq!(s.player(dire).current_net_worth().unwrap(), want_nw);
    assert_eq!(
        s.player(dire).buyback().unwrap().cost,
        buyback_cost(want_nw)
    );
}
