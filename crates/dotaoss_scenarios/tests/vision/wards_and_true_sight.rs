//! Observer & Sentry wards, Ward Dispenser stacking/switching, True Sight bounds,
//! ward pip health, and Roshan's Banner E2E tests (verified against Dota 2 7.42a).

use dotaoss_core::admission::Verdict;
use dotaoss_core::{
    DOTA_ID, OBSERVER_WARD, ROSHAN_DAY_PIT, ROSHAN_NIGHT_PIT, SENTRY_WARD, cell_is_walkable,
    fountain_landing_aim, map_of, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Cheat, ControlKind, CreepSide, DamageKind, DispenserView, EffectId as Ef,
    EntityId, Fixed, HeroId, ItemId, ItemSlot, Order, RejectReason as Rj, RulePreset, RuneKind,
    StatusFlags as Sf, Target, Team, UnitKind as Uk, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, TestServer, arena_offset,
    dist_units,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
const OBS: ItemId = ItemId::OBSERVER_WARD;
const SEN: ItemId = ItemId::SENTRY_WARD;
const DISP: ItemId = ItemId::WARD_DISPENSER;
const BANNER: ItemId = ItemId::ROSHANS_BANNER;

fn offset(p: Vec2, dx: i32, dy: i32) -> Vec2 {
    p + Vec2::from_ints(dx, dy)
}

fn fountain(team: Team) -> Vec2 {
    fountain_landing_aim(map_of(DOTA_ID), team)
}

fn plant(s: &mut TestServer, seat: SeatHandle, it: ItemId, at: Vec2) {
    s.hero(seat).use_item_on(it, at).until_cast();
}

const BP: ItemSlot = ItemSlot::new(rules::INVENTORY_SLOTS as u8).expect("slot");

fn disp_view(observers: u8, sentries: u8, sentry_active: bool) -> DispenserView {
    DispenserView {
        observers,
        sentries,
        sentry_active,
    }
}

fn use_bp(at: Vec2) -> Order {
    Order::Use {
        slot: BP,
        target: Target::Pos(at),
    }
}

fn disp_of(s: &TestServer, seat: SeatHandle) -> DispenserView {
    s.view(seat).item(DISP).dispenser.unwrap()
}

fn dmg_hits(s: &TestServer, seat: SeatHandle, mark: Checkpoint, id: EntityId) -> usize {
    s.events_for(seat).since(mark).damaged_unit(id).count()
}

fn fog_duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([rad, dire]).with_fog().build()
}

#[test]
fn ward_placement_walk_in_timed_life_and_pass_through() {
    let (mut s, [rad, _]) = fog_duel(
        Seat::rad(HeroId::SHADOW_FIEND).items([OBS, SEN]),
        Seat::dire(HeroId::SHADOW_FIEND).at(offset(ARENA_EAST, 2000, 0)),
    );

    let spot = s.view(rad).pos;
    let far_obs = offset(spot, 700, 0);
    s.hero(rad).use_item_on(DISP, far_obs);
    assert!(s.observer_wards(rad, Team::Radiant).is_empty());
    s.wait_until(4.s(), "walks in and plants obs", |s| {
        !s.observer_wards(rad, Team::Radiant).is_empty()
    });
    let obs = s.observer_wards(rad, Team::Radiant)[0];
    assert_eq!(s.unit_view(obs).pos, far_obs);
    assert!(
        s.view(rad).pos.within(far_obs, rules::units(500))
            && !spot.within(far_obs, rules::units(500))
    );
    assert_eq!(
        s.unit_view(obs).true_sight_radius.unwrap().to_int(),
        OBSERVER_WARD.true_sight
    );
    assert!(
        s.unit_view(obs)
            .effect(Ef::TIMED_LIFE)
            .and_then(|e| e.ticks_left)
            .is_some_and(|t| !t.is_zero())
    );

    s.hero(rad)
        .at(offset(far_obs, -200, 0))
        .move_to(offset(far_obs, 200, 0))
        .until_arrived();
    assert!(s.try_unit_view(obs).is_some());

    let far_sen = offset(s.view(rad).pos, 700, 0);
    s.advance(1.1.s());
    s.hero(rad).use_item_on(SEN, far_sen);
    s.wait_until(4.s(), "walks in and plants sentry", |s| {
        !s.sentry_wards(rad, Team::Radiant).is_empty()
    });
    let sen = s.sentry_wards(rad, Team::Radiant)[0];
    assert_eq!(
        (
            s.unit_view(sen).pos,
            s.unit_view(sen).true_sight_radius.unwrap().to_int()
        ),
        (far_sen, SENTRY_WARD.true_sight)
    );
}

#[test]
fn observer_ward_expires_after_six_minutes() {
    let (mut s, [rad, _]) = fog_duel(
        Seat::rad(HeroId::SHADOW_FIEND).item(OBS),
        Seat::dire(HeroId::SHADOW_FIEND).at(offset(ARENA_EAST, 2000, 0)),
    );
    plant(&mut s, rad, OBS, offset(ARENA_WEST, 150, 0));
    let obs = s.observer_wards(rad, Team::Radiant)[0];
    s.advance(361.s());
    assert!(s.try_unit_view(obs).is_none());
}

#[test]
fn ward_placement_rejected_in_exclusions_and_unwalkable_terrain() {
    let (mut s, [rad, _]) = fog_duel(
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(offset(ARENA_EAST, 2000, 0)),
    );

    for it in [OBS, SEN, BANNER] {
        s.hero(rad).item(it);
        for excl in [
            ROSHAN_DAY_PIT,
            ROSHAN_NIGHT_PIT,
            Vec2::from_ints(2000, 2500),
            Vec2::from_ints(16500, 15600),
        ] {
            s.hero(rad).at(offset(excl, 50, 0));
            let before = s.view_of(rad).units.len();
            s.hero(rad).try_use_item_on(it, excl).allow_rejected();
            s.advance(100.ms());
            assert!(
                s.view_of(rad).units.len() == before && s.view(rad).has_item(it),
                "{it:?} in {excl:?}"
            );
        }
        s.hero(rad).drop_item(it, Target::None);
    }

    s.hero(rad).item(SEN);
    let can_tp = |s: &TestServer, at: Vec2| {
        s.server_cheat_admission(rad, None, Cheat::Teleport { at })
            .is_ok()
    };
    let (stand, wall) = (0..180)
        .flat_map(|x| (0..180).map(move |y| Vec2::from_ints(x * 100, y * 100)))
        .find_map(|w| {
            let beside = offset(w, 0, 300);
            (!can_tp(&s, w) && can_tp(&s, beside)).then_some((beside, w))
        })
        .expect("closed ground beside open ground");
    s.hero(rad).at(stand);
    let before = s.sentry_wards(rad, Team::Radiant).len();
    s.hero(rad).try_use_item_on(SEN, wall).allow_rejected();
    s.advance(150.ms());
    assert_eq!(s.sentry_wards(rad, Team::Radiant).len(), before);
}

#[test]
fn sentry_12s_placement_vision_aura_linger_and_true_sight_bounds() {
    let at = Vec2::from_ints(7000, 7000);
    let (mut s, [rad, dire]) = fog_duel(
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(offset(at, -150, 0))
            .item(SEN),
        Seat::dire(HeroId::SHADOW_FIEND)
            .at(ARENA_EAST)
            .items([OBS, SEN]),
    );

    plant(&mut s, rad, SEN, at);
    let sen = s.sentry_wards(rad, Team::Radiant)[0];
    s.hero(rad).at(fountain(Team::Radiant));
    s.hero(dire).at(offset(at, 140, 0));
    assert!(s.can_see(rad, dire));
    s.hero(dire).at(offset(at, 170, 0));
    assert!(!s.can_see(rad, dire));

    s.hero(dire).at(offset(at, 120, 0));
    plant(&mut s, dire, DISP, at);
    let dire_obs = s.observer_wards(dire, Team::Dire)[0];
    s.hero(dire).at(Vec2::from_ints(14_000, 14_000));
    s.advance(12.2.s());
    assert!(!s.can_see(rad, dire_obs));

    s.hero(rad).at(at);
    assert!(s.can_see(rad, dire_obs));
    s.hero(dire).at(at);
    assert!(!s.can_see(dire, sen));
    s.hero(rad).destroy(sen);
    assert!(s.can_see(rad, dire_obs), "True Sight aura lingers briefly");
    s.wait_until(0.8.s(), "aura linger expires", |s| {
        !s.can_see(rad, dire_obs)
    });

    let sen_reach = SENTRY_WARD.true_sight;
    s.hero(rad).item(SEN).at(offset(at, 0, sen_reach - 20));
    let in_pos = s.view(rad).pos;
    plant(&mut s, rad, SEN, in_pos);
    let sen_in = s.sentry_wards(rad, Team::Radiant)[0];
    s.hero(rad).at(at);
    assert!(s.can_see(rad, dire_obs));
    s.hero(rad).destroy(sen_in);
    s.advance(1.1.s());

    s.hero(rad).item(SEN).at(offset(at, 0, sen_reach + 60));
    let far_pos = s.view(rad).pos;
    plant(&mut s, rad, SEN, far_pos);
    s.hero(rad).at(at);
    s.advance(100.ms());
    assert!(!s.can_see(rad, dire_obs));

    s.hero(dire).at(far_pos);
    plant(&mut s, dire, SEN, far_pos);
    let (rad_sen, dire_sen) = (
        s.sentry_wards(rad, Team::Radiant)[0],
        s.sentry_wards(dire, Team::Dire)[0],
    );
    assert!(s.can_see(dire, rad_sen) && s.can_see(rad, dire_sen));
}

#[test]
fn tower_true_sight_bounds_on_wards_and_invisible_heroes() {
    let (mut s, [rad, dire]) = fog_duel(
        Seat::rad(HeroId::SHADOW_FIEND).items([OBS, OBS]),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    );
    let t2_pos = s
        .unit_view(s.tower(dire, Team::Dire, rules::LANE_MID, 2))
        .pos;
    let w_reach = rules::TOWER_TRUE_SIGHT + dotaoss_core::OBSERVER_WARD.bound;

    s.hero(rad).at(offset(t2_pos, w_reach - 10, 0));
    let w_in = s.view(rad).pos;
    assert!(w_in.within(t2_pos, Fixed::from_int(w_reach)));
    plant(&mut s, rad, OBS, w_in);
    s.advance(1.1.s());
    s.hero(rad).at(offset(t2_pos, w_reach + 60, 0));
    let w_out = s.view(rad).pos;
    assert!(!w_out.within(t2_pos, Fixed::from_int(w_reach + 10)));
    plant(&mut s, rad, OBS, w_out);
    let seen = s.observer_wards(dire, Team::Radiant);
    assert!(
        seen.iter()
            .any(|&w| s.unit_view(w).pos.within(w_in, Fixed::from_int(30)))
    );
    assert!(
        !seen
            .iter()
            .any(|&w| s.unit_view(w).pos.within(w_out, Fixed::from_int(30)))
    );

    let (in_spot, out_spot) = (offset(t2_pos, -610, -610), offset(t2_pos, -650, -650));
    s.hero(rad).at(in_spot);
    s.grant_rune(rad, RuneKind::Invisibility);
    s.wait_status(rad, Sf::INVISIBLE);
    s.hero(dire).at(out_spot);
    s.hero(rad).at(in_spot);
    assert!(s.view(rad).pos.within(t2_pos, rules::units(884)) && s.can_see(dire, rad));
    s.hero(rad).at(out_spot);
    assert!(!s.view(rad).pos.within(t2_pos, rules::units(884)));
    s.wait_until(0.8.s(), "hero hides outside tower True Sight", |s| {
        !s.can_see(dire, rad)
    });
}

#[test]
fn ward_pip_health_two_hero_hits_eight_creep_hits_full_hp_ally_deny_and_no_lifesteal() {
    let spot = offset(ARENA_WEST, 100, 0);
    let (mut s, [rad, dire]) = fog_duel(
        Seat::rad(HeroId::SHADOW_FIEND).items([ItemId::MORBID_MASK, SEN, OBS]),
        Seat::dire(HeroId::SHADOW_FIEND).east(200).items([OBS, OBS]),
    );
    s.hero(rad).switch_ward(DISP);
    plant(&mut s, rad, DISP, spot);

    // 1. Enemy Observer: max_hp=8, falls to 2 hero hits, zero lifesteal.
    plant(&mut s, dire, OBS, spot);
    let w1 = s.observer_wards(rad, Team::Dire)[0];
    assert_eq!(
        (
            s.unit_view(w1).hp,
            s.unit_view(w1).max_hp,
            s.unit_view(w1).hit_health,
            s.view(rad).hit_health
        ),
        (8, 8, Some(Fixed::from_int(8)), None)
    );

    s.hero(rad).set_pools(40, 100);
    let (hp_before, mark) = (s.view(rad).hp, s.checkpoint());
    s.hero(rad).attack(w1).until_hit().stop();
    assert!(s.unit_view(w1).hp == 4 && s.view(rad).hp <= hp_before + 3);
    s.hero(rad).attack(w1).until_hit();
    assert!(s.try_unit_view(w1).is_none() && dmg_hits(&s, rad, mark, w1.id()) == 2);

    // 2. Falls to 8 creep hits, and mixed 1 hero + 3 creep + final hero (amount=1).
    s.advance(1.1.s());
    plant(&mut s, dire, OBS, spot);
    let w2 = s.observer_wards(rad, Team::Dire)[0];
    let creep = s.spawn_demo_melee_creep(rad, Team::Radiant, offset(spot, -120, 0));
    let mark = s.checkpoint();
    s.unit(creep).attack(w2);
    s.wait_gone_within(w2, 12.s());
    assert_eq!(dmg_hits(&s, rad, mark, w2.id()), 8);

    s.hero(dire).item(OBS);
    plant(&mut s, dire, OBS, spot);
    let w3 = s.observer_wards(rad, Team::Dire)[0];
    s.hero(rad).attack(w3).until_hit().stop();
    assert_eq!(s.unit_view(w3).hp, 4);
    s.unit(creep).attack(w3);
    s.wait_until(6.s(), "3 creep hits drop ward to 1", |s| {
        s.try_unit_view(w3).is_some_and(|u| u.hp == 1)
    });
    s.unit(creep).hold();
    let mark = s.checkpoint();
    s.hero(rad).attack(w3).until_hit();
    assert!(s.try_unit_view(w3).is_none());
    assert_eq!(
        s.events_for(rad)
            .since(mark)
            .damaged_unit(w3.id())
            .amounts(),
        vec![1]
    );

    // 3. 7.42a: Ally can deny own full-HP Observer AND Sentry ward in 2 hero attacks.
    s.hero(rad).destroy(creep).item(OBS);
    plant(&mut s, rad, OBS, spot);
    for own_ward in [
        s.observer_wards(rad, Team::Radiant)[0],
        s.sentry_wards(rad, Team::Radiant)[0],
    ] {
        let mark = s.checkpoint();
        s.hero(rad).attack(own_ward);
        s.wait_gone_within(own_ward, 5.s());
        assert_eq!(dmg_hits(&s, rad, mark, own_ward.id()), 2);
    }
}

#[test]
fn ward_dispenser_shop_stacking_selling_switching_and_transfer() {
    let (mut s, [rad, ally]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND).gold(2000),
            Seat::rad(HeroId::AXE),
        ])
        .build();

    s.hero(rad).buy(OBS).buy(OBS);
    assert_eq!(s.view(rad).item(OBS).charges, Some(2));
    s.hero(rad)
        .try_order(Order::Buy { item: OBS })
        .expect_any_rejected();
    s.hero(rad)
        .try_order(Order::SwitchWard {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(Rj::NotCastable);
    s.hero(rad)
        .try_order(Order::SwitchWard {
            slot: ItemSlot::of::<3>(),
        })
        .expect_rejected(Rj::EmptySlot);
    s.hero(rad)
        .try_order(Order::Buy { item: DISP })
        .expect_rejected(Rj::UnknownItem);

    let gold0 = s.player(rad).gold();
    s.hero(rad).buy(SEN).buy(SEN);
    assert_eq!(gold0 - s.player(rad).gold(), 100);
    assert_eq!(disp_of(&s, rad), disp_view(2, 2, false));
    assert_eq!(s.view(rad).item(DISP).charges, Some(2));

    for _ in 0..8 {
        s.hero(rad).item(ItemId::IRON_BRANCH);
    }
    s.hero(rad).buy(SEN);
    assert_eq!(disp_of(&s, rad).sentries, 3);
    assert!(
        s.player(rad)
            .stash
            .as_ref()
            .unwrap()
            .iter()
            .all(Option::is_none)
    );

    let g_pre = s.player(rad).gold();
    s.hero(rad).sell(DISP);
    assert_eq!(s.player(rad).gold() - g_pre, 150);

    for slot in 0..9u8 {
        if s.view(rad).items[usize::from(slot)].is_some() {
            s.hero(rad).sell_slot(ItemSlot::new(slot).expect("slot"));
        }
    }
    s.hero(rad).item(OBS).buy(SEN);
    s.advance(11.s());
    s.start_game();
    let g_post = s.player(rad).gold();
    s.hero(rad).sell(DISP);
    assert_eq!(s.player(rad).gold() - g_post, 25);

    s.hero(rad)
        .at(ARENA_WEST)
        .items(&[OBS, OBS, SEN])
        .switch_ward(DISP);
    assert!(disp_of(&s, rad).sentry_active);
    plant(&mut s, rad, DISP, offset(ARENA_WEST, 150, 0));
    assert_eq!(
        (
            s.sentry_wards(rad, Team::Radiant).len(),
            s.view(rad).item(OBS).charges
        ),
        (1, Some(2))
    );

    s.hero(rad).items(&[SEN, SEN]).switch_ward(DISP);
    s.hero(ally).at(offset(ARENA_WEST, 100, 0));
    s.hero(rad).put_item(DISP, ally);
    s.wait_until(1.s(), "ally receives dispenser", |s| {
        s.view(ally).has_item(DISP)
    });
    assert_eq!(disp_of(&s, ally), disp_view(2, 2, true));
    s.hero(ally).drop_item(DISP, Target::None);
    s.wait_until(1.s(), "dispenser dropped", |s| {
        !s.view(ally).has_item(DISP) && !s.view_of(ally).loot.is_empty()
    });
    let loot_id = s.view_of(ally).loot[0].id;
    s.hero(ally).take(Target::Unit(loot_id));
    s.wait_until(1.s(), "ally picks dispenser", |s| {
        s.view(ally).has_item(DISP)
    });
    assert_eq!(disp_of(&s, ally).observers, 2);
}

#[test]
fn ward_dispenser_stash_merges_on_courier_pickup() {
    let (mut s, [hero]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND).gold(1000)]).build();
    s.hero(hero).buy(OBS).buy(SEN).buy(SEN);
    let stash: Vec<_> = s
        .player(hero)
        .stash
        .as_ref()
        .unwrap()
        .iter()
        .flatten()
        .map(|i| (i.id, i.charges))
        .collect();
    assert_eq!(stash, vec![(OBS, Some(1)), (SEN, Some(2))]);
    let courier = s.courier(hero).expect("courier");
    s.unit(courier).cast(Ab::TAKE_STASH);
    s.wait_until(2.s(), "courier retrieves dispenser", |s| {
        s.unit_view(courier).has_item(DISP)
    });
    assert_eq!(
        s.unit_view(courier).item(DISP).dispenser,
        Some(disp_view(1, 2, false))
    );
}

#[test]
fn plain_ward_consecutive_placement_cooldowns() {
    let (mut s, [h]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND)]).build();
    let (from, to) = (offset(ARENA_WEST, 50, 0), offset(ARENA_WEST, 400, 0));
    for it in [OBS, SEN] {
        s.hero(h).items(&[it, it]);
        plant(&mut s, h, it, from);
        s.advance(0.95.s());
        s.hero(h)
            .try_use_item_on(it, to)
            .expect_rejected(Rj::OnCooldown);
        s.advance(80.ms());
        plant(&mut s, h, it, to);
    }
}

#[test]
fn ward_dispenser_half_second_cd_and_observer_double_click_guard() {
    let (mut s, [h]) =
        TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND).items([OBS, OBS, SEN])]).build();
    let (from, to) = (offset(ARENA_WEST, 50, 0), offset(ARENA_WEST, 400, 0));
    plant(&mut s, h, DISP, from);
    s.advance(450.ms());
    s.hero(h)
        .try_use_item_on(DISP, to)
        .expect_rejected(Rj::OnCooldown);
    s.advance(80.ms());
    plant(&mut s, h, DISP, to);

    let (mut s2, [h2]) =
        TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND).items([OBS, OBS, SEN])]).build();
    let (first, near) = (offset(ARENA_WEST, 70, 0), offset(ARENA_WEST, 140, 0));
    plant(&mut s2, h2, DISP, first);
    s2.advance(800.ms());
    let before = s2.observer_wards(h2, Team::Radiant).len();
    s2.hero(h2).try_use_item_on(DISP, near).allow_rejected();
    s2.advance(50.ms());
    assert_eq!(s2.observer_wards(h2, Team::Radiant).len(), before);
    s2.advance(250.ms());
    plant(&mut s2, h2, DISP, near);
    assert_eq!(s2.observer_wards(h2, Team::Radiant).len(), before + 1);
}

#[test]
fn roshans_banner_backpack_rules_fortification_and_glyph_independence() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(BANNER),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .at_game_time(180)
    .build();

    assert_eq!(
        s.assert_exact_parity(rad, None, use_bp(ARENA_WEST), dotaoss_proto::QueueMode::Now),
        Verdict::Illegal(Rj::EmptySlot)
    );

    for (from, to) in [
        (ItemSlot::of::<0>(), BP),
        (BP, ItemSlot::of::<0>()),
        (ItemSlot::of::<0>(), BP),
    ] {
        s.hero(rad).move_item(from, to);
    }
    assert_eq!(
        s.view(rad).items[usize::from(BP.index())]
            .unwrap()
            .mute_left,
        dotaoss_proto::Ticks::ZERO
    );

    let plant_at = offset(ARENA_WEST, 200, 0);
    let bp_ord = use_bp(plant_at);
    let illu = s.spawn_rune_illusions(rad)[0];
    s.unit(illu)
        .try_order(bp_ord)
        .expect_rejected(Rj::NotCastable);
    s.hero(rad)
        .destroy(illu)
        .control(rad, ControlKind::Hex, 0.3.s());
    s.hero(rad).try_order(bp_ord).expect_rejected(Rj::Disabled);
    s.wait_status_end(rad, Sf::HEXED);

    assert_eq!(
        s.assert_exact_parity(rad, None, bp_ord, dotaoss_proto::QueueMode::Now),
        Verdict::Legal
    );
    s.hero(rad).order(bp_ord);
    let banner = s.wait_spawn(rad, "Banner planted", |u| u.kind == Uk::Banner);
    assert_eq!(s.unit_view(banner).pos, plant_at);

    s.create_creeps(rad, false, offset(plant_at, 500, 0));
    s.create_creeps(rad, false, offset(plant_at, 750, 0));
    s.create_creeps(rad, true, offset(plant_at, 100, 0));
    let rad_creeps = s.lane_creeps(rad, Team::Radiant);
    let near_c = *rad_creeps
        .iter()
        .find(|&&c| s.unit_view(c).pos.within(plant_at, Fixed::from_int(580)))
        .expect("near");
    let far_c = *rad_creeps
        .iter()
        .find(|&&c| !s.unit_view(c).pos.within(plant_at, Fixed::from_int(620)))
        .expect("far");
    let enemy_c = s.lane_creeps(rad, Team::Dire)[0];
    s.wait_effect(near_c, Ef::FORTIFIED);
    s.expect_no_effect(far_c, Ef::FORTIFIED);
    s.expect_no_effect(enemy_c, Ef::FORTIFIED);
    s.expect_no_effect(rad, Ef::FORTIFIED);

    let c_hp = s.unit_view(near_c).hp;
    s.hero(dire).damage_on(near_c, 100, DamageKind::Pure);
    assert_eq!(s.unit_view(near_c).hp, c_hp);

    s.hero(rad).refresh().glyph();
    s.hero(dire).destroy(banner);
    s.advance(200.ms());
    s.expect_effect(near_c, Ef::FORTIFIED);
}

#[test]
fn roshans_banner_obstacle_fragile_pip_health_and_dead_hero_rejection() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(BANNER),
        Seat::dire(HeroId::AXE)
            .at(offset(ARENA_EAST, 1500, 0))
            .held(),
    ])
    .at_game_time(180)
    .build();

    plant(&mut s, rad, BANNER, offset(ARENA_WEST, 150, 0));
    let b1 = s.require_unit(rad, |u| u.kind == Uk::Banner);
    s.hero(rad)
        .move_to(offset(ARENA_WEST, 400, 0))
        .until_arrived();

    s.hero(dire).at(offset(ARENA_WEST, 220, 0)).hold();
    let b1_id = s.try_unit_view_for(dire, b1).expect("b1").id;
    let mark = s.checkpoint();
    s.hero(dire).attack(b1);
    s.wait_gone_within(b1, 8.s());
    assert_eq!(dmg_hits(&s, dire, mark, b1_id), 3);

    s.kill_creeps(CreepSide::All);
    s.hero(dire).at(offset(ARENA_EAST, 1500, 0)).hold();
    s.hero(rad).at(ARENA_WEST).item(BANNER);
    plant(&mut s, rad, BANNER, offset(ARENA_WEST, 150, 0));
    let b2 = s.require_unit(rad, |u| u.kind == Uk::Banner);
    let b2_id = s.try_unit_view_for(dire, b2).expect("b2").id;
    let ranged = s.spawn_created_hero(dire, HeroId::LINA, false, offset(ARENA_WEST, 350, 0));
    let mark = s.checkpoint();
    s.unit(ranged).attack(b2);
    s.wait_gone_within(b2, 14.s());
    assert_eq!(dmg_hits(&s, dire, mark, b2_id), 6);

    s.hero(rad)
        .item(BANNER)
        .move_item(ItemSlot::of::<0>(), BP)
        .suicide();
    s.hero(rad)
        .try_order(use_bp(ARENA_WEST))
        .expect_rejected(Rj::HeroDead);
}

#[test]
fn deward_gold_credit_includes_ward_bound_at_1055u() {
    let (mut s, [cm, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN).item(SEN),
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).item(OBS),
    ])
    .with_fog()
    .build();

    let (sentry_pos, obs_pos) = {
        let st = s.session(cm).statics();
        let (ter, n) = (st.terrain(), rules::GRID_CELLS);
        let ok = |p: Vec2| {
            st.cell_of(p)
                .is_some_and(|(cx, cy)| cell_is_walkable(ter[cy * n + cx]))
                && st
                    .trees()
                    .iter()
                    .all(|&t| !t.within(p, Fixed::from_int(140)))
        };
        (4000..12000)
            .step_by(200)
            .flat_map(|y| {
                (4000..11000)
                    .step_by(200)
                    .map(move |x| Vec2::from_ints(x, y))
            })
            .find_map(|a| {
                let b = offset(a, 1055, 0);
                (ok(a)
                    && ok(b)
                    && ok(offset(b, 80, 0))
                    && ok(offset(b, -80, 0))
                    && st.ground_tier(a) == st.ground_tier(b))
                .then_some((a, b))
            })
            .expect("flat walkable pair 1055u apart")
    };
    s.hero(cm).at(sentry_pos);
    plant(&mut s, cm, SEN, sentry_pos);
    s.hero(axe).at(offset(obs_pos, 80, 0));
    s.hero(sven).at(offset(obs_pos, -80, 0));
    plant(&mut s, sven, OBS, obs_pos);
    s.hero(cm).at(Vec2::from_ints(3000, 3000));
    s.hero(sven).at(Vec2::from_ints(15_000, 15_000));
    s.advance(150.ms());

    let obs = s.observer_wards(axe, Team::Dire)[0];
    let g0 = s.player(cm).gold();
    s.hero(axe).attack(obs);
    s.wait_gone_within(obs, 4.s());
    assert!(s.player(cm).gold() - g0 >= 100);
}

#[test]
fn sentry_ward_blocks_a_second_allied_sentry_within_300_units_for_one_second() {
    let (mut s, [sven, luna, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(SEN),
        Seat::rad(HeroId::LUNA)
            .at(offset(ARENA_WEST, -180, 0))
            .item(SEN),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .passive()
    .build();
    let (p1, p2) = (arena_offset(150, 0), arena_offset(20, 0));
    plant(&mut s, sven, SEN, p1);
    assert_eq!(s.sentry_wards(sven, Team::Radiant).len(), 1);
    s.hero(luna).try_use_item_on(SEN, p2).allow_rejected();
    s.advance(100.ms());
    assert_eq!(
        (
            s.sentry_wards(sven, Team::Radiant).len(),
            s.view(luna).item(SEN).charges
        ),
        (1, Some(1))
    );
    s.advance(1.s());
    plant(&mut s, luna, SEN, p2);
    assert_eq!(s.sentry_wards(sven, Team::Radiant).len(), 2);
}

#[test]
fn observer_ward_plant_range_ignores_aether_lens() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .items([ItemId::AETHER_LENS, OBS]),
        Seat::dire(HeroId::AXE)
            .at(offset(RIVER, 1200, 0))
            .level(11)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .build();
    let pos0 = s.view(lion).pos;
    plant(&mut s, lion, OBS, offset(pos0, 620, 0));
    assert!(dist_units(s.view(lion).pos, pos0) >= 80);
}

#[test]
fn observer_ward_blocks_second_allied_ward_within_300_units_and_1_second() {
    let (mut s, [lion, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).at(RIVER).level(11).item(OBS),
        Seat::rad(HeroId::AXE)
            .at(offset(RIVER, 0, 100))
            .level(11)
            .item(OBS),
        Seat::dire(HeroId::SVEN)
            .at(offset(RIVER, 1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(44)
    .build();
    plant(&mut s, lion, OBS, offset(RIVER, 200, 0));
    s.hero(axe)
        .try_use_item_on(OBS, offset(RIVER, 250, 0))
        .allow_rejected();
    s.advance(100.ms());
    assert_eq!(s.observer_wards(lion, Team::Radiant).len(), 1);
}
