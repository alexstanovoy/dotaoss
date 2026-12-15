//! Lone Druid (`npc_dota_hero_lone_druid`) and Spirit Bear Dota 7.42a black-box causal E2E tests.

use dotaoss_core::rules;
use dotaoss_proto::{
    AbilityId as Ab, Attributes, DamageKind, Disassembly, EffectId as Ef, Fixed, HeroId, ItemId,
    ItemSlot, Order, RuneKind, SlotId, StatusFlags as Sf, TalentSlot, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Interval, IntoItem, Seat, SeatHandle, TestServer,
    TryOrder, UnitHandle, arena_east, east,
};

use dotaoss_scenarios::helpers::{ab_amounts, ad_duel};

fn druid_duel(dx: i32) -> (TestServer, SeatHandle, SeatHandle) {
    let (s, [druid, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).held(),
        Seat::dire(HeroId::PUDGE).east(dx).passive(),
    ])
    .build();
    (s, druid, foe)
}

fn summon_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.wait_spawn(druid, "Spirit Bear spawns", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::CreepHero
    });
    s.unit(bear).hold();
    bear
}

fn give_bear_item(s: &mut TestServer, druid: SeatHandle, bear: UnitHandle, item: impl IntoItem) {
    let saved_pos = s.unit_view(bear).pos;
    let beside = s.view(druid).pos + Vec2::from_ints(80, 0);
    s.unit(bear).at(beside).hold();
    s.hero(druid).item(item).put_item(item, bear);
    s.unit(bear).at(saved_pos).hold();
}

fn place_bear_at_foe(s: &mut TestServer, bear: UnitHandle, foe: SeatHandle) {
    let at = s.view(foe).pos - Vec2::from_ints(120, 0);
    s.unit(bear).at(at).hold();
}

fn bear_at_foe() -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, druid, foe) = druid_duel(900);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);
    (s, druid, foe, bear)
}

fn bear_with_item(item: impl IntoItem) -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, item);
    (s, druid, foe, bear)
}

fn bear_entangle(foe_lvl: u8) -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(Ab::LONE_DRUID_ENTANGLE, 1);
    if foe_lvl > 1 {
        s.hero(foe).level(foe_lvl);
    }
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);
    (s, druid, foe, bear)
}

fn bear_at_tower(druid_lvl: u8) -> (TestServer, SeatHandle, SeatHandle, UnitHandle, UnitHandle) {
    let (mut s, druid, foe) = druid_duel(2000);
    if druid_lvl > 1 {
        s.hero(druid).level(druid_lvl);
    }
    let bear = summon_bear(&mut s, druid);
    let tower = s.nearest_tower(druid, Team::Dire, ARENA_WEST);
    let tpos = s.unit_view(tower).pos;
    s.hero(druid).at(tpos - Vec2::from_ints(400, 0)).hold();
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    s.unit(bear).at(tpos - Vec2::from_ints(180, 0)).hold();
    (s, druid, foe, bear, tower)
}

fn bear_backlash(s: &mut TestServer, druid: SeatHandle, foe: SeatHandle, bear: UnitHandle) -> i32 {
    s.measure(druid, |s| {
        s.kill_credited(foe, bear);
        s.wait_gone(bear);
        s.wait_for_damage_on(druid, druid, 1.s());
    })
    .damaged(druid)
    .by_ability(Ab::SPIRIT_BEAR)
    .total()
}

fn drafted_axe(first_slot: Ab, axe: Seat, dx: i32, passive: bool) -> (TestServer, [SeatHandle; 2]) {
    ad_duel(
        vec![
            first_slot,
            Ab::LONE_DRUID_SPIRIT_LINK,
            Ab::LONE_DRUID_SAVAGE_ROAR,
            Ab::LONE_DRUID_TRUE_FORM,
        ],
        axe,
        dx,
        passive,
    )
}

fn setup_ld_bear_scepter() -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, [ld, bane]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).item("item_ultimate_scepter"),
        Seat::dire(HeroId::BANE).east(240).learn(Ab::BRAIN_SAP, 1),
    ])
    .build();
    let bear = summon_bear(&mut s, ld);
    s.hero(ld).put_item("item_ultimate_scepter", bear);
    (s, ld, bane, bear)
}

fn cast_true_form(s: &mut TestServer, seat: SeatHandle) {
    s.hero(seat).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
    s.advance(2.2.s());
}

fn try_learn_talent(s: &mut TestServer, unit: UnitHandle, slot: u8) -> TryOrder {
    s.unit(unit).try_order(Order::LearnTalent {
        talent: TalentSlot(slot),
    })
}

fn hundredths(v: Fixed) -> i32 {
    ((v * Fixed::from_int(100)) + Fixed::from_ratio(1, 2)).to_int()
}

fn bear_hits(s: &mut TestServer, bear: UnitHandle, target: SeatHandle, count: usize) {
    for _ in 0..count {
        s.unit(bear).attack(target).until_hit().hold();
    }
}

#[test]
fn summon_makes_a_bear_with_the_script_stats() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let v = s.unit_view(bear);
    assert_eq!((v.max_hp, v.max_mana, v.attack_damage), (1500, 300, 28));
    assert_eq!(
        (v.armor, v.move_speed),
        (Fixed::from_int(-1), Fixed::from_int(310))
    );
    assert_eq!(
        (v.attributes, v.magic_resist_bp()),
        (Attributes::ZERO, 2500)
    );
    assert_eq!(
        (v.owner, v.team, v.kind),
        (Some(SlotId(0)), Team::Radiant, UnitKind::CreepHero)
    );
}

// Dota 7.42a varies both direction and distance on recall. Check the gameplay
// result at the two edges of the bodies, using the bear's ordinary melee reach.
fn assert_bear_in_reach(s: &TestServer, druid: SeatHandle, bear: UnitHandle) {
    let unit = s.unit_view(bear);
    let owner = s.view(druid);
    let reach = unit.attack_range + unit.bound + owner.bound;
    s.observe(bear).pos.assert_within(
        owner.pos,
        dotaoss_testkit::Interval::data(
            "Spirit Bear attack range + both bounds",
            Fixed::ZERO..=reach,
        ),
    );
}

#[test]
fn recasting_while_the_bear_lives_brings_it_back_to_the_druid_at_full_health() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.hero(foe).damage_on(bear, 1000, DamageKind::Pure);
    s.unit(bear).at(arena_east(900)).hold();
    s.hero(druid)
        .refresh_hero(true, true)
        .cast(Ab::SPIRIT_BEAR)
        .until_cast();
    assert!(s.try_unit_view(bear).is_some(), "same bear body recalled");
    assert_eq!(s.unit_view(bear).hp, 1500);
    assert_bear_in_reach(&s, druid, bear);
}

#[test]
fn a_dead_bear_comes_back_with_the_bag_it_carried() {
    let (mut s, druid, _foe, bear) = bear_with_item(ItemId::BOOTS);
    s.kill_unit(bear);
    s.wait_gone(bear);

    s.hero(druid).refresh_hero(true, true);
    let again = summon_bear(&mut s, druid);
    assert_ne!(again.id(), bear.id());
    assert_eq!(s.unit_view(again).move_speed, Fixed::from_int(355));
    assert_eq!(s.unit_view(again).hp, 1500);
}

#[test]
fn the_druid_pays_twenty_percent_of_his_max_health_when_the_bear_dies() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let max_hp = s.view(druid).max_hp;
    assert_eq!(bear_backlash(&mut s, druid, foe, bear), max_hp / 5);
}

#[test]
fn a_druid_with_over_two_thousand_health_pays_a_fifth_of_it_when_the_bear_dies() {
    let (mut s, druid, foe) = druid_duel(2000);
    s.hero(druid)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .refresh_hero(false, true);
    let max_hp = s.view(druid).max_hp;
    assert!(max_hp >= 2000, "max_hp={max_hp}");
    let bear = summon_bear(&mut s, druid);
    let paid = bear_backlash(&mut s, druid, foe, bear);
    assert_eq!((paid, paid), (max_hp * 20 / 100, 440));
}

#[test]
fn the_killer_of_the_bear_is_paid_its_bounty_and_the_druid_seat_does_not_die() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let gold_before = s.player(foe).gold();
    s.kill_credited(foe, bear);
    s.wait_gone(bear);
    let gold_gain = s.player(foe).gold() - gold_before;
    // The bear dies before the horn, so there is no passive gold.
    assert_eq!(gold_gain, 300);
    assert!(s.is_alive(druid) && s.player(druid).deaths == 0);
}

#[test]
fn bear_items_count_toward_the_owning_seats_net_worth_alive_and_dead() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let base_nw = s.player(druid).current_net_worth.unwrap();
    give_bear_item(&mut s, druid, bear, ItemId::BOOTS);
    let worth = s.player(druid).current_net_worth.unwrap() - base_nw;
    assert_eq!(worth, dotaoss_core::item_def(ItemId::BOOTS).unwrap().cost);
    s.kill_unit(bear);
    s.wait_gone(bear);
    assert_eq!(s.player(druid).current_net_worth.unwrap() - base_nw, worth);
}

#[test]
fn boots_of_speed_take_the_bear_from_310_to_355_movement_speed() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    assert_eq!(s.unit_view(bear).move_speed, Fixed::from_int(310));
    give_bear_item(&mut s, druid, bear, ItemId::BOOTS);
    assert_eq!(s.unit_view(bear).move_speed, Fixed::from_int(355));
}

#[test]
fn diffusal_blade_gives_the_bear_420_mana_and_one_and_a_half_armor() {
    let (s, _, _, bear) = bear_with_item(ItemId::DIFFUSAL_BLADE);
    let v = s.unit_view(bear);
    assert_eq!((v.max_mana, hundredths(v.armor)), (420, 150));
}

#[test]
fn abyssal_blade_takes_the_bear_to_2100_health() {
    let (s, _, _, bear) = bear_with_item("item_abyssal_blade");
    assert_eq!(s.unit_view(bear).max_hp, 2100);
}

#[test]
fn ultimate_orb_gives_the_bear_1800_health_480_mana_and_48_damage() {
    let (s, _, _, bear) = bear_with_item("item_ultimate_orb");
    let v = s.unit_view(bear);
    assert_eq!(
        (v.max_hp, v.max_mana, hundredths(v.armor), v.attack_damage),
        (1800, 480, 150, 48)
    );
}

#[test]
fn energy_booster_takes_the_bear_to_550_mana_with_no_attributes() {
    let (s, _, _, bear) = bear_with_item(ItemId::ENERGY_BOOSTER);
    let v = s.unit_view(bear);
    assert_eq!((v.max_mana, v.attributes), (550, Attributes::ZERO));
}

#[test]
fn the_bear_gains_attributes_with_the_druid_level_after_the_first() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.hero(druid).level(11);
    s.advance(0.1.s());
    let a = s.unit_view(bear).attributes;
    assert_eq!(
        (a.strength, a.agility, a.intelligence),
        (Fixed::from_int(45), Fixed::from_int(45), Fixed::from_int(5))
    );
}

#[test]
fn spirit_bear_shared_wait_lotus_cooldown() {
    let lotus = ItemId::HEALING_LOTUS;
    let (mut s, druid, foe, bear) = bear_with_item(lotus);
    give_bear_item(&mut s, druid, bear, lotus);
    s.hero(druid).item(lotus);
    let beside = s.view(druid).pos + Vec2::from_ints(150, 0);
    s.unit(bear).at(beside).hold();
    s.hero(foe).damage_on(druid, 400, DamageKind::Pure);
    let hp_before = s.view(druid).hp;

    s.unit(bear).use_item_on(lotus, druid).until_completed();
    assert_eq!(s.view(druid).hp - hp_before, 125);
    assert!(!s.unit_view(bear).item_ready(lotus));
    s.unit(bear)
        .try_use_item_on(lotus, druid)
        .expect_any_rejected();
    assert!(s.view(druid).item_ready(lotus));
}

#[test]
fn travel_boots_one_refuse_the_bear_and_travel_boots_two_accept_it() {
    for (boots, accepted) in [
        (ItemId::TRAVEL_BOOTS, false),
        (ItemId::TRAVEL_BOOTS_2, true),
    ] {
        let (mut s, druid, _foe) = druid_duel(2000);
        let bear = summon_bear(&mut s, druid);
        s.unit(bear).at(arena_east(3000)).hold();
        s.hero(druid).item(boots).refresh_hero(true, true);
        let outcome = s.hero(druid).try_order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(bear.id()),
        });
        assert_eq!(outcome.is_accepted(), accepted, "{boots:?}");
    }
}

#[test]
fn return_teleports_the_bear_to_the_druid_after_three_seconds() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.unit(bear)
        .at(arena_east(2500))
        .hold()
        .cast(Ab::SPIRIT_BEAR_RETURN);
    s.advance(2.s());
    assert!(
        !s.unit_view(bear)
            .pos
            .within(s.view(druid).pos, Fixed::from_int(500))
    );
    s.wait_until(1.6.s(), "Return finishes at 3s", |s| {
        s.unit_view(bear)
            .pos
            .within(s.view(druid).pos, Fixed::from_int(300))
    });
}

#[test]
fn return_teleports_the_bear_without_restoring_its_health_or_mana() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.unit(bear).at(arena_east(2500)).hold();
    s.hero(foe).damage_on(bear, 1000, DamageKind::Pure);
    s.unit(bear).set_pools(33, 17);
    s.advance(3.2.s());

    s.unit(bear).cast(Ab::SPIRIT_BEAR_RETURN).until_completed();
    assert_bear_in_reach(&s, druid, bear);
    assert!(s.unit_view(bear).hp < 600 && s.unit_view(bear).mana < 100);
}

#[test]
fn return_is_refused_for_three_seconds_after_an_enemy_hero_hurt_the_bear() {
    let (mut s, [druid, foe]) =
        TestServer::arena_duel_held(HeroId::LONE_DRUID, HeroId::PUDGE, 2000);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);

    s.hero(foe).attack(bear).until_hit().hold();
    s.unit(bear).at(arena_east(2500)).hold();
    s.unit(bear)
        .try_cast(Ab::SPIRIT_BEAR_RETURN)
        .allow_rejected();
    s.advance(0.3.s());
    assert!(!s.unit_view(bear).is_channeling());
    s.advance(3.s());
    s.unit(bear).cast(Ab::SPIRIT_BEAR_RETURN);
    s.wait_until(0.4.s(), "Return channels after 3s lockout", |s| {
        s.unit_view(bear).is_channeling()
    });
}

#[test]
fn the_fifth_stack_roots_the_hero_and_clears_the_counter() {
    let (mut s, _druid, foe, bear) = bear_entangle(1);

    for _ in 1..=4 {
        bear_hits(&mut s, bear, foe, 1);
        s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);
    }
    bear_hits(&mut s, bear, foe, 1);
    s.expect_effect(foe, Ef::LONE_DRUID_ENTANGLED);
    s.expect_status(foe, Sf::ROOTED);

    // After root expires, counter was cleared so it takes another full 5 hits (not 1).
    s.wait_effect_end(foe, Ef::LONE_DRUID_ENTANGLED);
    bear_hits(&mut s, bear, foe, 4);
    s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);
    bear_hits(&mut s, bear, foe, 1);
    s.expect_effect(foe, Ef::LONE_DRUID_ENTANGLED);
}

#[test]
fn a_rooted_hero_gains_no_stacks_and_the_root_burns_ninety_per_second_for_the_rank() {
    let (mut s, druid, foe, bear) = bear_entangle(15);
    give_bear_item(&mut s, druid, bear, "item_hyperstone");
    give_bear_item(&mut s, druid, bear, "item_hyperstone");

    let mark = s.checkpoint();
    bear_hits(&mut s, bear, foe, 5);
    s.expect_effect(foe, Ef::LONE_DRUID_ENTANGLED);
    bear_hits(&mut s, bear, foe, 1);
    s.expect_effect(foe, Ef::LONE_DRUID_ENTANGLED);
    s.unit(bear).at(ARENA_WEST).hold();
    s.wait_effect_end(foe, Ef::LONE_DRUID_ENTANGLED);

    // Rank 1 Entangle burns 90 DPS over 1.2s = 6 beats of 18 Magical.
    assert_eq!(
        ab_amounts(&s, druid, mark, foe, Ab::SPIRIT_BEAR_ENTANGLE).len(),
        6
    );

    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 4);
    s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);
    bear_hits(&mut s, bear, foe, 1);
    s.expect_effect(foe, Ef::LONE_DRUID_ENTANGLED);
}

#[test]
fn the_druid_stacks_only_while_entangle_empowers_him() {
    let (mut s, druid, foe) = druid_duel(500);
    s.hero(druid).learn(Ab::LONE_DRUID_ENTANGLE, 1);
    s.hero(foe).level(15);

    for _ in 0..5 {
        s.hero(druid).attack(foe).until_hit().hold();
    }
    s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);

    let foe_pos = s.view(foe).pos;
    s.hero(druid)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, foe_pos)
        .until_effect(druid, Ef::LONE_DRUID_ENTANGLE_BUFF);
    for _ in 0..2 {
        s.hero(druid).attack(foe).until_hit().hold();
    }
    s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);
    s.hero(druid).attack(foe).until_hit().hold();
    s.expect_effect(foe, Ef::LONE_DRUID_ENTANGLED);
}

#[test]
fn entangle_roots_a_creep_on_cast_and_heroes_get_two_stacks() {
    let (mut s, druid, foe) = druid_duel(500);
    s.hero(druid).learn(Ab::LONE_DRUID_ENTANGLE, 1);
    let bear = summon_bear(&mut s, druid);
    let creep =
        s.spawn_demo_melee_creep(druid, Team::Dire, s.view(foe).pos + Vec2::from_ints(50, 0));

    let foe_pos = s.view(foe).pos;
    s.hero(druid)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, foe_pos)
        .until_cast()
        .at(arena_east(-400))
        .hold();
    s.wait_effect(creep, Ef::LONE_DRUID_ENTANGLED);
    s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);

    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 2);
    s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);
    bear_hits(&mut s, bear, foe, 1);
    s.expect_effect(foe, Ef::LONE_DRUID_ENTANGLED);
}

#[test]
fn entangle_stacks_expire_after_the_rank_duration() {
    let (mut s, druid, foe, bear) = bear_entangle(15);
    give_bear_item(&mut s, druid, bear, "item_hyperstone");

    bear_hits(&mut s, bear, foe, 4);
    s.unit(bear).at(ARENA_WEST).hold();
    s.advance(6.s());
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 1);
    s.expect_effect(foe, Ef::LONE_DRUID_ENTANGLED);

    s.unit(bear).at(ARENA_WEST).hold();
    s.wait_effect_end(foe, Ef::LONE_DRUID_ENTANGLED);
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 4);
    s.unit(bear).at(ARENA_WEST).hold();
    s.advance(7.2.s());
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 1);
    s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);
}

#[test]
fn spirit_link_adds_flat_speed_to_both_bodies_while_the_bear_lives() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).learn(Ab::LONE_DRUID_SPIRIT_LINK, 1);
    assert_eq!(s.view(druid).move_speed, Fixed::from_int(300));
    let bear = summon_bear(&mut s, druid);
    s.advance(0.1.s());
    assert_eq!(s.view(druid).move_speed, Fixed::from_int(315));
    assert_eq!(s.unit_view(bear).move_speed, Fixed::from_int(330));
    s.kill_unit(bear);
    s.wait_gone(bear);
    s.advance(0.1.s());
    assert_eq!(s.view(druid).move_speed, Fixed::from_int(300));
}

#[test]
fn a_bear_attack_heals_the_druid_by_fifteen_percent_of_the_damage_at_rank_one() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    s.hero(druid).learn(Ab::LONE_DRUID_SPIRIT_LINK, 1);
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    s.hero(foe)
        .level(20)
        .damage_on(druid, 350, DamageKind::Pure);

    let hp_before = s.view(druid).hp;
    let dealt = s
        .measure(druid, |s| bear_hits(s, bear, foe, 1))
        .damaged(foe)
        .total();
    // Spirit Link pays whole points, flooring the shared portion.
    assert_eq!(s.view(druid).hp - hp_before, dealt * 15 / 100);
}

#[test]
fn a_druid_attack_heals_the_bear_by_fifteen_percent_of_the_damage_at_rank_one() {
    let (mut s, druid, foe) = druid_duel(400);
    s.hero(druid)
        .learn(Ab::LONE_DRUID_SPIRIT_LINK, 1)
        .item(ItemId::RAPIER);
    s.hero(foe).level(20);
    let bear = summon_bear(&mut s, druid);
    s.hero(foe).damage_on(bear, 500, DamageKind::Pure);

    let hp_before = s.unit_view(bear).hp;
    let dealt = s
        .measure(druid, |s| {
            s.hero(druid).attack(foe).until_hit().hold();
        })
        .damaged(foe)
        .total();
    // Spirit Link pays whole points, flooring the shared portion.
    assert_eq!(s.unit_view(bear).hp - hp_before, dealt * 15 / 100);
}

#[test]
fn shared_lifesteal_from_a_creep_is_cut_by_the_script_penalty() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(Ab::LONE_DRUID_SPIRIT_LINK, 1);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    let creep = s.spawn_demo_melee_creep(druid, Team::Dire, arena_east(300));
    let at = s.unit_view(creep).pos - Vec2::from_ints(100, 0);
    s.unit(bear).at(at).hold();
    s.hero(foe).damage_on(druid, 350, DamageKind::Pure);

    let hp_before = s.view(druid).hp;
    let dealt = s
        .measure(druid, |s| {
            s.unit(bear).attack(creep).until_hit().hold();
        })
        .damaged(creep)
        .total();
    // 15% less 40% creep penalty = 9% of attack damage.
    // Spirit Link pays whole points, flooring the shared portion.
    assert_eq!(s.view(druid).hp - hp_before, dealt * 9 / 100);
}

#[test]
fn savage_roar_fears_enemy_heroes_for_the_rank_duration_and_spares_creeps() {
    let (mut s, druid, foe) = druid_duel(200);
    s.hero(druid).learn(Ab::LONE_DRUID_SAVAGE_ROAR, 1);
    let creep =
        s.spawn_demo_melee_creep(druid, Team::Dire, s.view(foe).pos + Vec2::from_ints(50, 0));

    s.hero(druid).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s.expect_status(foe, Sf::FEARED);
    s.expect_no_status(creep, Sf::FEARED);
    s.wait_status_end(foe, Sf::FEARED);
}

#[test]
fn savage_roar_makes_the_feared_enemy_twenty_percent_faster_and_leaves_the_druid_and_bear_alone() {
    let (mut s, druid, foe) = druid_duel(200);
    s.hero(druid).learn(Ab::LONE_DRUID_SAVAGE_ROAR, 1);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);

    let (druid_ms, bear_ms) = (s.view(druid).move_speed, s.unit_view(bear).move_speed);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(280));
    s.hero(druid).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s.expect_status(foe, Sf::FEARED);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(336));
    assert_eq!(
        (s.view(druid).move_speed, s.unit_view(bear).move_speed),
        (druid_ms, bear_ms)
    );
}

#[test]
fn the_bears_savage_roar_fears_around_the_bear() {
    let (mut s, druid, foe) = druid_duel(3000);
    s.hero(druid).learn(Ab::LONE_DRUID_SAVAGE_ROAR, 1);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);

    s.unit(bear).cast(Ab::SAVAGE_ROAR_BEAR).until_cast();
    s.expect_status(foe, Sf::FEARED);
}

#[test]
fn true_form_makes_the_druid_melee_and_adds_the_full_rank_bonuses() {
    let (mut s, druid, foe) = druid_duel(2000);
    s.hero(druid).level(6).learn(Ab::LONE_DRUID_TRUE_FORM, 1);
    let (base_max_hp, base_armor, base_dmg) = {
        let v = s.view(druid);
        (v.max_hp, v.armor, v.attack_damage)
    };
    s.hero(foe)
        .damage_on(druid, (base_max_hp / 2) as u16, DamageKind::Pure);
    let hp_before = s.view(druid).hp;

    s.hero(druid).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
    s.advance(2.s());
    let v = s.view(druid);
    assert_eq!(
        (v.attack_range, v.max_hp),
        (Fixed::from_int(150), base_max_hp + 500)
    );
    assert_eq!(
        (hundredths(v.armor - base_armor), v.attack_damage - base_dmg),
        (1000, 50)
    );
    // Dota 7.42a build 6997: True Form adds the full +500 at half health.
    // Level six regenerates 0.25 + 33.5 × 0.1 HP/s, or 7 whole HP in two seconds.
    assert_eq!(v.hp, hp_before + 500 + 7);
}

#[test]
fn true_form_ends_after_twenty_five_seconds() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(6).learn(Ab::LONE_DRUID_TRUE_FORM, 1);
    let (base_range, base_max_hp) = (s.view(druid).attack_range, s.view(druid).max_hp);
    assert!(base_range > Fixed::from_int(300));

    cast_true_form(&mut s, druid);
    assert_eq!(
        (
            s.view(druid).attack_range,
            s.view(druid).max_hp - base_max_hp
        ),
        (Fixed::from_int(150), 500)
    );

    s.wait_for_effect_end(druid, Ef::LONE_DRUID_TRUE_FORM, 27.s());
    assert_eq!(
        (s.view(druid).attack_range, s.view(druid).max_hp),
        (base_range, base_max_hp)
    );
}

#[test]
fn a_bear_beyond_the_leash_cannot_attack() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.unit(bear).at(arena_east(1000)).hold();
    s.expect_no_status(bear, Sf::DISARMED);
    s.unit(bear).at(arena_east(1200)).hold();
    s.expect_status(bear, Sf::DISARMED);
}

#[test]
fn demolish_adds_twenty_percent_of_the_blow_against_buildings() {
    let (mut s, druid, _foe, bear, tower) = bear_at_tower(1);
    let log = s.measure(druid, |s| {
        s.unit(bear).attack(tower).until_hit().hold();
    });
    let base_hits = log.damaged(tower).by_attack().amounts();
    let demolish_hits = log
        .damaged(tower)
        .by_ability(Ab::SPIRIT_BEAR_DEMOLISH)
        .amounts();
    assert_eq!((base_hits.len(), demolish_hits.len()), (1, 1));
    assert_eq!(demolish_hits[0], base_hits[0] * 20 / 100);
}

#[test]
fn a_druid_reset_takes_the_bear_and_its_state_with_it() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).level(6).skills(&[
        (Ab::LONE_DRUID_ENTANGLE, 1),
        (Ab::LONE_DRUID_SPIRIT_LINK, 1),
        (Ab::LONE_DRUID_SAVAGE_ROAR, 1),
        (Ab::LONE_DRUID_TRUE_FORM, 1),
    ]);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 1);
    s.hero(druid)
        .cast(Ab::LONE_DRUID_TRUE_FORM)
        .until_cast()
        .reset_hero();
    assert!(s.try_unit_view(bear).is_none());
    s.expect_no_effect(druid, Ef::LONE_DRUID_TRUE_FORM);
}

#[test]
fn an_axe_drafted_with_spirit_bear_summons_a_working_bear() {
    let (mut s, [axe, _foe]) = drafted_axe(Ab::SPIRIT_BEAR, Seat::rad(HeroId::AXE), 2000, false);
    let bear = summon_bear(&mut s, axe);
    assert_eq!(
        (s.unit_view(bear).max_hp, s.unit_view(bear).owner),
        (1500, Some(SlotId(0)))
    );
}

#[test]
fn orb_of_venom_on_the_bear_poisons_the_target_it_attacks() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    give_bear_item(&mut s, druid, bear, ItemId::ORB_OF_VENOM);
    bear_hits(&mut s, bear, foe, 1);
    s.expect_effect(foe, Ef::POISON_ATTACK);
}

#[test]
fn diffusal_blade_on_the_bear_burns_about_forty_mana_per_attack() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    give_bear_item(&mut s, druid, bear, ItemId::DIFFUSAL_BLADE);
    let mp_before = s.view(foe).mana;
    bear_hits(&mut s, bear, foe, 1);
    assert_eq!(mp_before - s.view(foe).mana, 40);
}

#[test]
fn diffusal_blade_active_on_the_bear_slows_and_starts_a_fifteen_second_cooldown() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    give_bear_item(&mut s, druid, bear, ItemId::DIFFUSAL_BLADE);
    let speed = s.view(foe).move_speed;
    s.unit(bear)
        .use_item_on(ItemId::DIFFUSAL_BLADE, foe)
        .until_completed();
    assert!(s.view(foe).move_speed < speed);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.unit_view(bear).item_cooldown(ItemId::DIFFUSAL_BLADE),
        15.s(),
        "Diffusal CD"
    );
}

#[test]
fn radiance_on_the_bear_burns_nearby_enemies_and_toggles_off() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    let rad = dotaoss_testkit::item("item_radiance");
    give_bear_item(&mut s, druid, bear, rad);
    let burn = s
        .measure(druid, |s| s.advance(2.1.s()))
        .damaged(foe)
        .by_item(rad)
        .amounts();
    assert!(
        !burn.is_empty() && burn.iter().all(|&d| d == 44),
        "{burn:?}"
    );

    s.unit(bear).use_item(rad).until_completed();
    s.measure(druid, |s| s.advance(1.5.s()))
        .damaged(foe)
        .by_item(rad)
        .assert_none();
}

#[test]
fn abyssal_blade_active_on_the_bear_stuns_and_starts_a_thirty_five_second_cooldown() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    give_bear_item(&mut s, druid, bear, "item_abyssal_blade");
    s.unit(bear)
        .use_item_on("item_abyssal_blade", foe)
        .until_completed();
    s.expect_status(foe, Sf::STUNNED);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.unit_view(bear).item_cooldown("item_abyssal_blade"),
        35.s(),
        "Abyssal CD"
    );
}

#[test]
fn hand_of_midas_on_the_bear_pays_the_owning_seat_what_the_druids_own_midas_pays() {
    let (mut s_bear, druid1, _, bear) = bear_at_foe();
    let c1 = s_bear.spawn_demo_melee_creep(
        druid1,
        Team::Dire,
        s_bear.unit_view(bear).pos + Vec2::from_ints(100, 0),
    );
    give_bear_item(&mut s_bear, druid1, bear, ItemId::HAND_OF_MIDAS);
    let (g1, x1) = (s_bear.player(druid1).gold(), s_bear.player(druid1).xp);
    s_bear
        .unit(bear)
        .use_item_on(ItemId::HAND_OF_MIDAS, c1)
        .until_completed();
    let (bear_gold, bear_xp) = (
        s_bear.player(druid1).gold() - g1,
        s_bear.player(druid1).xp - x1,
    );
    assert!(bear_gold >= 160 && bear_xp > 0);

    let (mut s_hero, druid2, _) = druid_duel(900);
    let c2 = s_hero.spawn_demo_melee_creep(
        druid2,
        Team::Dire,
        s_hero.view(druid2).pos + Vec2::from_ints(100, 0),
    );
    s_hero.hero(druid2).item(ItemId::HAND_OF_MIDAS);
    let (g2, x2) = (s_hero.player(druid2).gold(), s_hero.player(druid2).xp);
    s_hero
        .hero(druid2)
        .use_item_on(ItemId::HAND_OF_MIDAS, c2)
        .until_completed();
    assert_eq!(
        (bear_gold, bear_xp),
        (
            s_hero.player(druid2).gold() - g2,
            s_hero.player(druid2).xp - x2
        )
    );
}

#[test]
fn an_axe_drafted_with_savage_roar_fears_an_enemy_hero_through_the_drafted_slot() {
    let (mut s, [axe, foe]) = drafted_axe(
        Ab::LONE_DRUID_ENTANGLE,
        Seat::rad(HeroId::AXE).learn(Ab::LONE_DRUID_SAVAGE_ROAR, 1),
        200,
        true,
    );
    s.hero(axe).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s.expect_status(foe, Sf::FEARED);
}

#[test]
fn true_form_on_a_drafted_axe_keeps_axes_own_unit_and_returns_his_stats_afterwards() {
    let (mut s, [axe, _foe]) = drafted_axe(
        Ab::LONE_DRUID_ENTANGLE,
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::LONE_DRUID_TRUE_FORM, 1),
        2000,
        true,
    );
    s.advance(0.3.s());
    let (b_dmg, b_armor, b_ms, b_rng, b_hp, b_attrs) = {
        let b = s.view(axe);
        (
            b.attack_damage,
            b.armor,
            b.move_speed,
            b.attack_range,
            b.max_hp,
            b.attributes,
        )
    };

    cast_true_form(&mut s, axe);
    let form = s.view(axe);
    let str_delta = (form.attributes.strength - b_attrs.strength).to_int();
    assert_eq!(form.attack_damage - b_dmg, 50 + str_delta);
    assert_eq!(hundredths(form.armor - b_armor), 1000);
    assert_eq!(
        (form.move_speed, form.attack_range, form.hero),
        (b_ms, b_rng, Some(HeroId::AXE))
    );

    s.wait_for_effect_end(axe, Ef::LONE_DRUID_TRUE_FORM, 27.s());
    let a = s.view(axe);
    assert_eq!(
        (
            a.attack_damage,
            a.move_speed,
            a.attack_range,
            a.max_hp,
            a.attributes
        ),
        (b_dmg, b_ms, b_rng, b_hp, b_attrs)
    );
}

#[test]
fn bear_claws_never_root_while_the_druid_has_not_learned_entangle() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    s.hero(druid).learn(Ab::LONE_DRUID_SPIRIT_LINK, 1);
    bear_hits(&mut s, bear, foe, 6);
    s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);
}

#[test]
fn bear_claws_add_no_stacks_while_the_bear_is_broken() {
    let (mut s, _druid, foe, bear) = bear_entangle(1);
    s.break_passives(bear, 4.s());
    s.expect_status(bear, Sf::BROKEN);
    bear_hits(&mut s, bear, foe, 5);
    s.expect_no_effect(foe, Ef::LONE_DRUID_ENTANGLED);
}

#[test]
fn the_druids_savage_roar_puts_the_bears_savage_roar_on_the_same_cooldown() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).learn(Ab::LONE_DRUID_SAVAGE_ROAR, 1);
    let bear = summon_bear(&mut s, druid);
    s.hero(druid).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    let druid_cd = s
        .view(druid)
        .ability_cooldown_remaining(Ab::LONE_DRUID_SAVAGE_ROAR);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(druid_cd, 29.s(), "L1 Druid Savage Roar CD 29s");
    assert_eq!(
        s.unit_view(bear)
            .ability_cooldown_remaining(Ab::SAVAGE_ROAR_BEAR),
        druid_cd
    );
}

#[test]
fn the_bears_savage_roar_puts_the_druids_savage_roar_on_the_same_cooldown() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).learn(Ab::LONE_DRUID_SAVAGE_ROAR, 1);
    let bear = summon_bear(&mut s, druid);
    s.unit(bear).cast(Ab::SAVAGE_ROAR_BEAR).until_cast();
    let bear_cd = s
        .unit_view(bear)
        .ability_cooldown_remaining(Ab::SAVAGE_ROAR_BEAR);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(bear_cd, 38.s(), "L1 Bear Savage Roar CD 38s");
    assert_eq!(
        s.view(druid)
            .ability_cooldown_remaining(Ab::LONE_DRUID_SAVAGE_ROAR),
        bear_cd
    );
}

#[test]
fn spirit_link_heals_nothing_when_the_bear_hits_an_enemy_tower() {
    let (mut s, druid, foe, bear, tower) = bear_at_tower(1);
    s.hero(druid).learn(Ab::LONE_DRUID_SPIRIT_LINK, 1);
    s.hero(foe).damage_on(druid, 300, DamageKind::Pure);

    let hp_before = s.view(druid).hp;
    s.measure(druid, |s| {
        s.unit(bear).attack(tower).until_hit().hold();
    })
    .damaged(tower)
    .assert_any();
    assert!(s.view(druid).hp - hp_before <= 2);
}

#[test]
fn savage_roar_reaches_forty_further_with_a_chasm_stone() {
    for with_stone in [false, true] {
        let (mut s, druid, foe) = druid_duel(410);
        s.hero(druid).learn(Ab::LONE_DRUID_SAVAGE_ROAR, 1);
        if with_stone {
            s.hero(druid).item(ItemId::CHASM_STONE);
        }
        s.hero(druid).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
        assert_eq!(s.view(foe).is_feared(), with_stone);
    }
}

#[test]
fn a_return_that_finishes_after_the_druid_died_does_not_move_the_bear() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let far = arena_east(2500);
    s.unit(bear).at(far).hold();
    let before = s.unit_view(bear).pos;
    s.unit(bear).cast(Ab::SPIRIT_BEAR_RETURN);
    s.advance(1.s());
    s.hero(druid).suicide();
    s.wait_death(druid);
    s.advance(2.5.s());
    s.observe(bear).pos.assert_eq(before);
}

#[test]
fn a_reset_druid_summons_a_bear_with_an_empty_bag() {
    let (mut s, druid, _foe, bear) = bear_with_item("item_radiance");
    s.kill_unit(bear);
    s.wait_gone(bear);

    s.hero(druid).reset_hero();
    let again = summon_bear(&mut s, druid);
    assert!(s.unit_view(again).items.iter().all(Option::is_none));
}

#[test]
fn a_reset_mid_true_form_gives_its_health_back() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let l1_max_hp = s.view(druid).max_hp;
    s.hero(druid).level(6).learn(Ab::LONE_DRUID_TRUE_FORM, 1);
    let l6_max_hp = s.view(druid).max_hp;
    cast_true_form(&mut s, druid);
    assert_eq!(s.view(druid).max_hp - l6_max_hp, 500);

    s.hero(druid).reset_hero();
    s.expect_no_effect(druid, Ef::LONE_DRUID_TRUE_FORM);
    assert_eq!(s.view(druid).max_hp, l1_max_hp);
}

#[test]
fn spirit_bear_drops_rapier_and_gem_on_death() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let at = arena_east(700);
    for it in [ItemId::RAPIER, ItemId::GEM_OF_TRUE_SIGHT, ItemId::BOOTS] {
        give_bear_item(&mut s, druid, bear, it);
    }
    s.unit(bear).at(at).hold();
    s.kill_unit(bear);
    s.wait_gone(bear);

    let view = s.view_of(druid);
    for item in [ItemId::RAPIER, ItemId::GEM_OF_TRUE_SIGHT] {
        let loot = view.loot.iter().find(|l| l.item == item).unwrap();
        assert!(loot.pos.within(at, Fixed::from_int(200)));
    }
    s.hero(druid).refresh_hero(true, true);
    let reborn = summon_bear(&mut s, druid);
    let v = s.unit_view(reborn);
    assert!(
        v.has_item(ItemId::BOOTS)
            && !v.has_item(ItemId::RAPIER)
            && !v.has_item(ItemId::GEM_OF_TRUE_SIGHT)
    );
}

#[test]
fn the_bears_book_names_its_eight_talents_two_a_tier() {
    assert_eq!(
        dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_TALENTS,
        [
            "special_bonus_magic_resistance_10",
            "special_bonus_movement_speed_15",
            "special_bonus_armor_4",
            "special_bonus_unique_lone_druid_spirit_bear_return_cd",
            "special_bonus_hp_500",
            "special_bonus_attack_damage_30",
            "special_bonus_unique_lone_druid_spirit_bear_damage_against_entangled",
            "special_bonus_unique_lone_druid_spirit_bear_demolish",
        ]
    );
}

#[test]
fn the_bear_learns_each_tier_at_the_druids_talent_level() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(9);
    let bear = summon_bear(&mut s, druid);
    try_learn_talent(&mut s, bear, 0).expect_any_rejected();

    for (level, tier) in [(10_u8, 0_u8), (15, 1), (20, 2), (25, 3)] {
        s.hero(druid).level(level);
        if tier < 3 {
            try_learn_talent(&mut s, bear, 2 * tier + 2).expect_any_rejected();
        }
        try_learn_talent(&mut s, bear, 2 * tier).expect_accepted();
        try_learn_talent(&mut s, bear, 2 * tier + 1).expect_any_rejected();
    }
}

#[test]
fn the_bears_talents_outlive_its_death_and_come_back_with_the_next_summon() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(20);
    let bear = summon_bear(&mut s, druid);
    let hp_before = s.unit_view(bear).max_hp;
    s.unit(bear).talent(TalentSlot(4));
    assert_eq!(s.unit_view(bear).max_hp, hp_before + 500);

    s.kill_unit(bear);
    s.wait_gone(bear);
    s.hero(druid).refresh_hero(true, true);
    let again = summon_bear(&mut s, druid);
    assert_ne!(again.id(), bear.id());
    assert_eq!(s.unit_view(again).max_hp, hp_before + 500);
    try_learn_talent(&mut s, again, 4).expect_any_rejected();
}

#[test]
fn the_bears_tree_and_the_druids_are_learned_apart() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(10);
    let bear = summon_bear(&mut s, druid);
    let bear_ms = s.unit_view(bear).move_speed;

    s.hero(druid)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(0),
        })
        .expect_accepted();
    try_learn_talent(&mut s, bear, 1).expect_accepted();
    assert_eq!(s.unit_view(bear).move_speed, bear_ms + Fixed::from_int(15));
    s.hero(druid)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(1),
        })
        .expect_any_rejected();
    try_learn_talent(&mut s, bear, 0).expect_any_rejected();
    let druid_talents = s.view_of(druid).talents_of(druid).unwrap();
    assert!(druid_talents.has(TalentSlot(0)) && !druid_talents.has(TalentSlot(1)));
}

#[test]
fn the_return_talent_channels_two_and_a_half_seconds_and_recharges_in_a_fifth() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(15);
    let bear = summon_bear(&mut s, druid);
    s.unit(bear)
        .talent(TalentSlot(3))
        .at(arena_east(2500))
        .hold()
        .cast(Ab::SPIRIT_BEAR_RETURN);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.unit_view(bear)
            .ability_cooldown_remaining(Ab::SPIRIT_BEAR_RETURN),
        0.2.s(),
        "Return talent 0.2s CD"
    );
    s.advance(2.2.s());
    assert!(
        !s.unit_view(bear)
            .pos
            .within(s.view(druid).pos, Fixed::from_int(500))
    );
    s.wait_until(0.6.s(), "Return completes at 2.5s", |s| {
        s.unit_view(bear)
            .pos
            .within(s.view(druid).pos, Fixed::from_int(300))
    });
}

#[test]
fn the_bears_hp_armor_and_resistance_talents_add_to_the_bear_alone() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(20);
    let bear = summon_bear(&mut s, druid);
    let (b_hp, b_armor, b_mr) = {
        let b = s.unit_view(bear);
        (b.max_hp, b.armor, b.magic_resist_bp())
    };
    let (d_hp, d_armor, d_talents) = (
        s.view(druid).max_hp,
        s.view(druid).armor,
        s.view_of(druid).talents_of(druid),
    );

    for slot in [0, 2, 4] {
        s.unit(bear).talent(TalentSlot(slot));
    }
    let b1 = s.unit_view(bear);
    assert_eq!(
        (b1.max_hp, b1.armor),
        (b_hp + 500, b_armor + Fixed::from_int(4))
    );
    assert_eq!(b1.magic_resist_bp(), 10_000 - (10_000 - b_mr) * 9 / 10);
    assert_eq!((s.view(druid).max_hp, s.view(druid).armor), (d_hp, d_armor));
    assert_eq!(s.view_of(druid).talents_of(druid), d_talents);
}

#[test]
fn the_bears_speed_and_damage_talents_add_fifteen_speed_and_thirty_damage() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(20);
    let bear = summon_bear(&mut s, druid);
    let (ms0, dmg0) = (
        s.unit_view(bear).move_speed,
        s.unit_view(bear).attack_damage,
    );
    s.unit(bear).talent(TalentSlot(1)).talent(TalentSlot(5));
    assert_eq!(
        (
            s.unit_view(bear).move_speed,
            s.unit_view(bear).attack_damage
        ),
        (ms0 + Fixed::from_int(15), dmg0 + 30)
    );
}

#[test]
fn the_demolish_talent_takes_the_building_bonus_to_thirty_five_percent() {
    let (mut s, druid, _foe, bear, tower) = bear_at_tower(25);
    let measure = |s: &mut TestServer, percent| {
        let log = s.measure(druid, |s| {
            s.unit(bear).attack(tower).until_hit().hold();
        });
        let base = log.damaged(tower).by_attack().total();
        let bonus = log
            .damaged(tower)
            .by_ability(Ab::SPIRIT_BEAR_DEMOLISH)
            .total();
        assert_eq!(bonus, base * percent / 100);
    };
    measure(&mut s, 20);
    s.unit(bear).talent(TalentSlot(7));
    measure(&mut s, 35);
}

#[test]
fn the_entangled_talent_adds_fifteen_percent_against_entangled_units() {
    let (mut s, druid, foe, bear) = bear_entangle(25);
    s.hero(druid).level(25);
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    s.unit(bear).talent(TalentSlot(6));

    s.measure(druid, |s| bear_hits(s, bear, foe, 1))
        .damaged(foe)
        .by_ability(Ab::SPIRIT_BEAR_DEMOLISH)
        .assert_none();

    bear_hits(&mut s, bear, foe, 4);
    s.expect_effect(foe, Ef::LONE_DRUID_ENTANGLED);
    let log = s.measure(druid, |s| bear_hits(s, bear, foe, 1));
    let base = log.damaged(foe).by_attack().total();
    let bonus = log
        .damaged(foe)
        .by_ability(Ab::SPIRIT_BEAR_DEMOLISH)
        .total();
    // Compare both packets on the same attack, accounting for the 16-point melee block
    // on the primary attack before the separate Demolish packet.
    assert!((base * 15 / 100..=((base + 16) * 15 + 99) / 100).contains(&bonus));
}

#[test]
fn stashed_bear_bag_respects_backpack_pause_half_rate_and_bottle_rune_expiry() {
    let (mut s, druid, foe) = druid_duel(2000);
    s.hero(druid).level(12);
    let bear = summon_bear(&mut s, druid);
    for it in [
        "item_diffusal_blade",
        "item_refresher",
        "item_black_king_bar",
        "item_energy_booster",
    ] {
        give_bear_item(&mut s, druid, bear, it);
    }

    let foe_pos = s.view(foe).pos;
    s.unit(bear)
        .at(foe_pos - Vec2::from_ints(200, 0))
        .hold()
        .use_item("item_refresher")
        .until_completed()
        .use_item("item_black_king_bar")
        .until_completed()
        .use_item_on(ItemId::DIFFUSAL_BLADE, foe)
        .until_completed()
        .move_item_to("item_refresher", ItemSlot(6))
        .move_item_to("item_black_king_bar", ItemSlot(7));
    s.advance(1.5.s());
    let ref_cd_before = s.unit_view(bear).item_cooldown("item_refresher");
    let bkb_cd_before = s.unit_view(bear).item_cooldown("item_black_king_bar");
    let start = s.game_time();

    s.hero(foe).hit(bear, 100_000, DamageKind::Physical);
    s.wait_gone(bear);
    s.advance(95.s());
    s.hero(druid).refresh_hero(true, true);
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let reborn = s.wait_spawn(druid, "Spirit Bear returns", |u| {
        u.kind == UnitKind::CreepHero
    });
    let v = s.unit_view(reborn);
    assert_eq!(v.item_cooldown(ItemId::DIFFUSAL_BLADE), 0.s());
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        v.item_cooldown("item_refresher"),
        ref_cd_before,
        "Refresher paused"
    );
    // The bag is stashed by the death order. Every complete pair of stashed frames
    // advances BKB once, including time spent casting the summon.
    let elapsed = dotaoss_scenarios::frames(s.game_time() - start) - 1;
    let spent = dotaoss_scenarios::frames(bkb_cd_before - v.item_cooldown("item_black_king_bar"));
    assert_eq!(spent, elapsed / 2);
}

#[test]
fn bear_helm_use_transfers_custody_and_locks_the_bears_item_clock() {
    let (mut s, druid, _foe) = druid_duel(600);
    let bear = summon_bear(&mut s, druid);
    let creep = s.spawn_demo_melee_creep(
        druid,
        Team::Dire,
        s.unit_view(bear).pos + Vec2::from_ints(120, 0),
    );
    give_bear_item(&mut s, druid, bear, ItemId::HELM_OF_THE_DOMINATOR);
    give_bear_item(&mut s, druid, bear, ItemId::ENERGY_BOOSTER);
    s.hero(druid).item(ItemId::HELM_OF_THE_DOMINATOR);

    s.unit(bear)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_completed();
    assert_eq!(s.unit_view(creep).team, Team::Radiant);
    assert!(!s.unit_view(bear).item_ready(ItemId::HELM_OF_THE_DOMINATOR));
    assert!(s.view(druid).item_ready(ItemId::HELM_OF_THE_DOMINATOR));
}

#[test]
fn bear_carries_passive_gem_sight_and_loses_sale_windows_when_druid_dies() {
    let (mut s, [druid, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            Seat::rad(HeroId::LONE_DRUID).gold(5000),
            Seat::dire(HeroId::PUDGE).at(ARENA_WEST),
        ])
        .passive()
        .build();
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::GEM_OF_TRUE_SIGHT);
    let gem_radius = dotaoss_core::item_def(ItemId::GEM_OF_TRUE_SIGHT)
        .unwrap()
        .passive_true_sight;
    assert!(gem_radius > 0);
    assert_eq!(
        s.unit_view(bear).true_sight_radius,
        Some(Fixed::from_int(gem_radius))
    );

    s.hero(druid)
        .buy(ItemId::BOOTS)
        .buy(ItemId::GLOVES)
        .buy("item_belt_of_strength");
    assert!(s.view(druid).has_item(ItemId::POWER_TREADS));
    s.hero(druid).put_item(ItemId::POWER_TREADS, bear);
    s.unit(bear)
        .at(arena_east(500))
        .hold()
        .sell(ItemId::POWER_TREADS);
    let t0 = s.unit_view(bear).item(ItemId::POWER_TREADS);
    assert_eq!(t0.selling, Some(true));
    assert!(matches!(t0.disassembly, Some(Disassembly::Window { .. })));

    s.hero(druid).suicide();
    s.wait_death(druid);
    let treads = s.unit_view(bear).item(ItemId::POWER_TREADS);
    assert_eq!(treads.selling, Some(false));
    assert!(treads.disassembly.is_none());
}

#[test]
fn spirit_bear_neutral_copy_syncs_on_summon_keeps_independent_cd_and_ticks_while_stashed() {
    let cup = dotaoss_testkit::item("item_kobold_cup");
    let (ench_a, ench_b) = (ItemId(176), ItemId(177));
    let (mut s, [druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .seed(1)
    .passive()
    .build();

    s.hero(druid).equip_neutral(1, cup, Some(ench_a), false);
    let druid_ench1 = s.view(druid).neutral.unwrap().enchantment;
    let bear = summon_bear(&mut s, druid);
    let bn = s.unit_view(bear).neutral.unwrap();
    assert_eq!((bn.artifact, bn.enchantment), (cup, druid_ench1));
    assert_eq!(s.unit_view(bear).hp, s.unit_view(bear).max_hp);

    s.unit(bear).use_neutral().until_completed();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.unit_view(bear).neutral_cooldown_remaining(),
        40.s(),
        "Kobold Cup CD"
    );
    assert_eq!(s.view(druid).neutral_cooldown_remaining(), 0.s());

    s.set_game_time(15 * 60 + 5);
    s.hero(druid).equip_neutral(2, cup, Some(ench_b), false);
    let bn2 = s.unit_view(bear).neutral.unwrap();
    assert_eq!(
        (bn2.artifact, bn2.enchantment.map(|e| e.item)),
        (cup, Some(ench_b))
    );
    let cd_at_death = s.unit_view(bear).neutral_cooldown_remaining();
    assert!(cd_at_death > 35.s());

    s.kill_unit(bear);
    s.wait_gone(bear);
    s.advance(10.s());
    s.hero(druid).refresh_hero(true, true);
    let reborn = summon_bear(&mut s, druid);
    assert!(s.unit_view(reborn).neutral_cooldown_remaining() <= cd_at_death.saturating_sub(9.s()));
}

#[test]
fn spirit_bear_scepter_saves_and_releases_lone_druid() {
    let (mut s, ld, bane, bear) = setup_ld_bear_scepter();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.unit_view(bear).item_cooldown("item_ultimate_scepter"),
        6.s(),
        "Scepter 6s CD"
    );
    s.advance(6.1.s());
    s.hero(ld).set_pools(1, 1);
    let ld_id = s.view(ld).id;
    s.hero(bane).cast_on(Ab::BRAIN_SAP, ld).until_cast();
    s.advance(1.s());
    assert_eq!(s.player(ld).deaths, 0);
    assert!(s.try_seen_hero(bane, ld).is_none());

    let bear_mana0 = s.unit_view(bear).mana;
    s.unit(bear).cast(Ab::SPIRIT_BEAR_SUMMON_DRUID).until_cast();
    s.wait_until(1.s(), "Spirit Bear releases LD", |s| {
        s.try_view(ld)
            .is_some_and(|u| u.hp == u.max_hp && u.mana == u.max_mana)
    });
    let r = s.view(ld);
    assert_eq!((r.id, r.hp, r.mana), (ld_id, r.max_hp, r.max_mana));
    assert_eq!(s.unit_view(bear).mana, bear_mana0 - 100);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.unit_view(bear)
            .ability_cooldown_remaining(Ab::SPIRIT_BEAR_SUMMON_DRUID),
        120.s(),
        "Summon Lone Druid 120s CD"
    );
}

#[test]
fn killing_spirit_bear_storing_lone_druid_credits_death_and_kill() {
    let (mut s, ld, bane, bear) = setup_ld_bear_scepter();
    s.advance(6.1.s());
    s.hero(ld).set_pools(1, 1);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, ld).until_cast();
    s.advance(1.s());
    assert_eq!(s.player(ld).deaths, 0);
    s.hero(bane).destroy(bear);
    assert_eq!((s.player(ld).deaths, s.player(bane).kills), (1, 1));
    assert!(s.try_unit_view(bear).is_none());
}

#[test]
fn lone_druid_entangle_reveals_glimmered_enemy() {
    let (mut s, [ld, bane]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .learn(Ab::LONE_DRUID_ENTANGLE, 1)
            .scepter(),
        Seat::dire(HeroId::BANE)
            .east(240)
            .item(ItemId::GLIMMER_CAPE),
    ])
    .with_fog()
    .build();
    s.hero(ld)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(240))
        .until_effect(bane, Ef::LONE_DRUID_ENTANGLED);
    s.hero(bane)
        .use_item_on(ItemId::GLIMMER_CAPE, bane)
        .until_effect(bane, Ef::GLIMMER_CAPE_FADE);
    s.expect_status(bane, Sf::ROOTED);
    assert!(s.try_seen_hero(ld, bane).is_some());
}

#[test]
fn lone_druid_entangle_roots_all_enemy_lane_creeps_in_radius() {
    let (mut s, [ld, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).learn(Ab::LONE_DRUID_ENTANGLE, 1),
        Seat::dire(HeroId::AXE).east(2400),
    ])
    .build();
    let center = arena_east(200);
    for _ in 0..8 {
        s.create_creeps(ld, true, center);
    }
    s.hero(ld)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, center)
        .until_cast();
    s.advance(350.ms());
    let inside: Vec<_> = s
        .view_of(ld)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && matches!(
                    u.kind,
                    UnitKind::CreepMelee | UnitKind::CreepFlagbearer | UnitKind::CreepRanged
                )
                && u.pos.within(center, rules::units(300))
        })
        .collect();
    assert!(
        inside.len() > 16
            && inside
                .iter()
                .all(|c| c.has_effect(Ef::LONE_DRUID_ENTANGLED))
    );
}

#[test]
fn lone_druid_true_form_stuns_during_transformation() {
    let (mut s, [ld, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .passive()
    .build();
    s.hero(ld).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
    s.expect_status(ld, Sf::STUNNED);
}

#[test]
fn lone_druid_savage_roar_fears_enemies_near_the_distant_bear() {
    let (mut s, [ld, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .passive()
    .build();
    let bear = summon_bear(&mut s, ld);
    let bear_pos = s.unit_view(bear).pos;
    s.hero(ld).at(bear_pos + Vec2::from_ints(800, 0)).hold();
    s.hero(axe).at(bear_pos + Vec2::from_ints(0, 100)).hold();
    s.hero(ld).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s.expect_status(axe, Sf::FEARED);
}

#[test]
fn spirit_bear_return_stops_when_rod_of_atos_roots_the_bear() {
    let (mut s, [ld, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID),
        Seat::dire(HeroId::AXE).east(950).item("item_rod_of_atos"),
    ])
    .build();
    let bear = summon_bear(&mut s, ld);
    let start = s.unit_view(bear).pos;
    s.hero(ld).at(arena_east(1100));
    s.unit(bear).cast(Ab::SPIRIT_BEAR_RETURN);
    s.advance(0.1.s());
    assert!(
        s.unit_view(bear)
            .channel
            .is_some_and(|c| c.ability == Ab::SPIRIT_BEAR_RETURN)
    );
    s.hero(axe).use_item_on("item_rod_of_atos", bear);
    s.wait_status(bear, Sf::ROOTED);
    assert!(s.unit_view(bear).channel.is_none());
    s.advance(3.2.s());
    assert_eq!(s.unit_view(bear).pos, start);
}

#[test]
fn lone_druid_savage_roar_shard_dispels_and_buffs_allies() {
    let (mut s, [ld, sven, slardar]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .learn(Ab::LONE_DRUID_SAVAGE_ROAR, 1)
            .shard(),
        Seat::rad(HeroId::SVEN).east(180),
        Seat::dire(HeroId::SLARDAR)
            .east(400)
            .level(6)
            .learn(Ab::CORROSIVE_HAZE, 1),
    ])
    .build();
    let (as_before, ms_before) = (s.view(sven).attack_speed, s.view(sven).move_speed);
    s.hero(slardar)
        .cast_on(Ab::CORROSIVE_HAZE, ld)
        .until_effect(ld, Ef::SLARDAR_AMPLIFY_DAMAGE);
    s.hero(ld).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s.advance(0.15.s());
    let expected_ms = ms_before.mul_ratio(110, 100);
    s.expect_no_effect(ld, Ef::SLARDAR_AMPLIFY_DAMAGE);
    assert_eq!(s.view(sven).attack_speed, as_before + 40);
    assert_eq!(s.view(sven).move_speed.raw, expected_ms.raw);
}

#[test]
fn lone_druid_l25_true_form_grants_70_percent_slow_resistance() {
    let (mut s, [ld, spec]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(25)
            .learn(Ab::LONE_DRUID_TRUE_FORM, 3)
            .talent("special_bonus_unique_lone_druid_8"),
        Seat::dire(HeroId::SPECTRE)
            .east(300)
            .learn(Ab::SPECTRAL_DAGGER, 4),
    ])
    .build();
    s.hero(ld).cast(Ab::LONE_DRUID_TRUE_FORM);
    s.wait_until(3.s(), "True Form finishes", |s| {
        let v = s.view(ld);
        v.has_effect(Ef::LONE_DRUID_TRUE_FORM) && !v.has_status(Sf::STUNNED)
    });
    let tf_ms = s.view(ld).move_speed;
    s.hero(spec)
        .cast_on(Ab::SPECTRAL_DAGGER, ld)
        .until_effect(ld, Ef::SPECTRAL_DAGGER_TRACK);
    let slowed = s.view(ld).move_speed;
    assert!((tf_ms.mul_ratio(93, 100)..=tf_ms.mul_ratio(95, 100)).contains(&slowed));
}

#[test]
fn lone_druid_spirit_bear_demolish_disabled_by_break() {
    let (mut s, [ld, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(8),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_structures(false)
    .build();
    let tower = s.tower(ld, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(ld).at(east(tpos, -200));
    s.hero(axe).at(east(tpos, -320));
    let bear = summon_bear(&mut s, ld);

    let hit_tower = |s: &mut TestServer| {
        let hp = s.unit_view(tower).hp;
        s.unit(bear).attack(tower).until_hit().stop();
        hp - s.unit_view(tower).hp
    };
    let unbroken = hit_tower(&mut s);
    s.break_passives(bear, 4.s());
    let broken = hit_tower(&mut s);
    // Compare the base and bonus on the same swing, avoiding a second attack roll.
    assert!(unbroken > broken);
    let mark = s.checkpoint();
    s.unit(bear).attack(tower).until_hit();
    s.events_for(ld)
        .since(mark)
        .damaged(tower)
        .by_ability(Ab::SPIRIT_BEAR_DEMOLISH)
        .assert_none();
}

#[test]
fn echo_sabre_procs_on_lone_druid_spirit_bear_attacks() {
    let (mut s, [ld, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(18)
            .max_abilities()
            .item("item_echo_sabre"),
        Seat::dire(HeroId::AXE).at(ARENA_EAST).level(18),
    ])
    .passive()
    .build();
    let bear = summon_bear(&mut s, ld);
    s.hero(ld).put_item("item_echo_sabre", bear);
    s.wait_until(1.s(), "Spirit Bear carries Echo Sabre", |s| {
        s.unit_view(bear).has_item("item_echo_sabre")
    });
    s.hero(ld).at(arena_east(-500)).hold();

    s.unit(bear).attack(axe);
    s.wait_until(2.5.s(), "Spirit Bear procs Echo Sabre", |s| {
        s.unit_view(bear).item_cooldown("item_echo_sabre") > 0.s()
            || s.view(axe).has_effect(Ef::ECHO_SABRE_SLOW)
    });
}

fn summon_bear_bound(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold();
    bear
}

#[test]
fn spirit_bear_fetch_requires_bears_own_shard_and_persists_across_resummon() {
    let (mut s, [druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::dire(HeroId::AXE).east(800).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(0);

    // Lone Druid's own Shard does NOT unlock Fetch on Spirit Bear (even after resummon).
    s.hero(druid).shard();
    s.advance(0.2.s());
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(0);
    s.hero(druid).destroy(bear);
    s.wait_death(bear);
    s.hero(druid).refresh_hero(true, true);
    let bear2 = summon_bear_bound(&mut s, druid);
    s.observe(bear2)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(0);

    // Spirit Bear's own Shard unlocks Fetch and persists across bear death & resummon.
    s.unit(bear2).shard();
    s.advance(0.2.s());
    s.observe(bear2)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(1);
    s.hero(druid).destroy(bear2);
    s.wait_death(bear2);
    s.hero(druid).refresh_hero(true, true);
    let bear3 = summon_bear_bound(&mut s, druid);
    s.observe(bear3)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(1);
}

#[test]
fn spirit_bear_fetch_roots_damages_drags_enemy_toward_druid_and_orders_attack() {
    let (mut s, [druid, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::dire(HeroId::AXE).east(550).level(7).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard().at(arena_east(430)).hold();
    s.advance(0.15.s());

    let m_fetch = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_effect(foe, Ef::SPIRIT_BEAR_FETCH);

    // On landing: foe is rooted, bear is silenced & disarmed with 0 self-slow, 30s cooldown.
    s.observe(foe).rooted.assert_true();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();
    s.observe(bear).silenced.assert_true();
    s.observe(bear).disarmed.assert_true();
    s.observe(bear).move_speed.assert_eq(Fixed::from_int(310));
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .cooldown
        .assert_gt(28.s());

    // Manual move order away from Lone Druid is ignored while Fetch drags toward Lone Druid.
    s.unit(bear).try_move_to(arena_east(1200)).allow_rejected();
    s.wait_effect_end(foe, Ef::SPIRIT_BEAR_FETCH);

    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    s.observe(foe).rooted.assert_false();
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Enemy dragged toward Lone Druid from 550u east",
            Fixed::ZERO..=Fixed::from_int(400),
        ),
    );
    // 5 ticks of 60 Magical damage (300 total) vs Axe lv7 MR (~27.07%) -> ~215-225 dmg.
    s.observe_damage_since(m_fetch, foe)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_in(Interval::data(
            "5x60 Fetch Magical vs Axe lv7 MR",
            214..=225,
        ));

    // When Fetch ends on an enemy, Spirit Bear automatically attacks that enemy.
    let after_fetch = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(after_fetch, foe)
        .by_attack()
        .assert_gt(0);
}

#[test]
fn spirit_bear_fetch_drags_and_roots_ally_without_damage_and_refuses_druid() {
    let (mut s, [druid, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::rad(HeroId::AXE).east(550).passive(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard().at(arena_east(100)).hold();
    s.advance(0.15.s());

    // Fetch refuses Lone Druid himself.
    s.unit(bear)
        .try_cast_on(Ab::SPIRIT_BEAR_FETCH, druid)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .cooldown
        .assert_eq(0.s());

    // Fetch on allied hero roots and drags them toward Lone Druid with 0 damage.
    s.unit(bear).at(arena_east(430)).hold();
    let m = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, ally)
        .until_effect(ally, Ef::SPIRIT_BEAR_FETCH);
    s.observe(ally).rooted.assert_true();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();

    s.wait_effect_end(ally, Ef::SPIRIT_BEAR_FETCH);
    s.observe(ally).rooted.assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Ally dragged toward Lone Druid from 550u east",
            Fixed::ZERO..=Fixed::from_int(400),
        ),
    );
    s.observe_damage_since(m, ally).assert_eq(0);
}

#[test]
fn spirit_bear_fetch_respects_basic_dispel_break_distance_linkens_bkb_and_bear_stun() {
    let (mut s, [druid, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::dire(HeroId::AXE).east(550).level(7).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard().at(arena_east(430)).hold();
    s.advance(0.15.s());

    // 1. Linken's Sphere blocks Fetch on cast.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let m_linkens = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_cast();
    s.advance(0.25.s());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_gt(0.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    s.observe_damage_since(m_linkens, foe)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_eq(0);

    // 2. Debuff Immunity (BKB): Fetch does not pierce immunity (no root/drag/damage on target,
    //    while Bear still receives Fetch's self-modifier per live Dota 7.42a).
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe, Sf::DEBUFF_IMMUNE);
    s.unit(bear).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.unit(bear)
        .try_cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_eq(0);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // 3. Basic Dispel on target ends Fetch early (clearing Bear self-modifier & stopping ticks).
    s.unit(bear)
        .refresh_hero(true, true)
        .at(arena_east(430))
        .hold();
    s.hero(foe).at(arena_east(550)).hold();
    let m_dispel = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_effect(foe, Ef::SPIRIT_BEAR_FETCH);
    s.advance(0.2.s());
    s.hero(foe).dispel(false, false);
    s.advance(0.15.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    s.advance(2.5.s());
    s.observe_damage_since(m_dispel, foe)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_in(Interval::data(
            "Only 1 initial Fetch tick before dispel",
            40..=50,
        ));

    // 4. Moving target beyond break_distance (425u) breaks Fetch immediately.
    s.unit(bear)
        .refresh_hero(true, true)
        .at(arena_east(430))
        .hold();
    s.hero(foe).at(arena_east(550)).hold();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_effect(foe, Ef::SPIRIT_BEAR_FETCH);
    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(0.2.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();

    // 5. Stunning Spirit Bear does NOT cancel Fetch.
    s.unit(bear)
        .refresh_hero(true, true)
        .at(arena_east(430))
        .hold();
    s.hero(foe).at(arena_east(550)).hold();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_effect(foe, Ef::SPIRIT_BEAR_FETCH);
    s.hero(foe).stun(bear, 1.s());
    s.advance(0.4.s());
    s.observe(bear).stunned.assert_true();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_true();
}

#[test]
fn spirit_bear_fetch_drags_enemy_creep_and_continues_holding_after_reaching_druid() {
    let (mut s, [druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard().at(arena_east(120)).hold();
    s.advance(0.15.s());
    let creep = s.spawn_demo_melee_creep(druid, Team::Dire, arena_east(220));
    s.advance(0.1.s());
    s.unit(creep).hold();

    let m = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, creep)
        .until_effect(creep, Ef::SPIRIT_BEAR_FETCH);

    // Bear reaches Lone Druid well before 1.5s, yet continues holding Fetch for the full 2.5s.
    s.advance(1.5.s());
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();
    s.observe(creep)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_true();
    s.observe(creep).rooted.assert_true();

    s.wait_effect_end(creep, Ef::SPIRIT_BEAR_FETCH);
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    // Melee lane creep has 0% MR -> 5 * 60 = 300 Magical damage.
    s.observe_damage_since(m, creep)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_eq(300);
}

#[test]
fn spirit_bear_fetch_drags_rune_toward_lone_druid_and_drops_it_on_ground() {
    let (mut s, [druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard();
    s.advance(0.15.s());

    s.hero(druid)
        .at(arena_east(550))
        .demo_rune(RuneKind::AmplifyDamage)
        .at(ARENA_WEST)
        .hold();
    let rune = s
        .view_of(druid)
        .rune_of_kind(RuneKind::AmplifyDamage)
        .expect("spawned Amplify Damage rune");
    let rune_id = rune.id;
    let start_pos = rune.pos;

    s.unit(bear).at(arena_east(450)).hold();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, Target::Unit(rune_id))
        .until_effect(bear, Ef::SPIRIT_BEAR_FETCH_SELF);
    s.observe(bear).silenced.assert_true();
    s.observe(bear).disarmed.assert_true();

    s.wait_effect_end(bear, Ef::SPIRIT_BEAR_FETCH_SELF);
    // Rune was dragged toward Lone Druid and dropped on the ground (not auto-activated).
    s.observe(druid)
        .has_effect(Ef::RUNE_AMPLIFY_DAMAGE)
        .assert_false();
    let (dragged_id, dragged_pos) = {
        let dragged = s
            .view_of(druid)
            .rune_of_kind(RuneKind::AmplifyDamage)
            .expect("rune remains on ground after Fetch ends");
        (dragged.id, dragged.pos)
    };
    assert!(dragged_pos.x < start_pos.x - Fixed::from_int(150));

    // Lone Druid can now pick up the dragged rune normally.
    s.hero(druid).take(dragged_id);
    s.wait_effect(druid, Ef::RUNE_AMPLIFY_DAMAGE);
}

/// `StatusMana 300` in Dota's unit data.
#[test]
fn spirit_bear_has_a_300_mana_pool() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).held(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.observe(bear).max_mana.assert_eq(300);
}

/// When the bear's Scepter saves Lone Druid, the stored spirit is out of the game without
/// the stunned flag. The stored-body modifier must not project a conventional stun.
#[test]
fn skills_dotaoss_bug_spirit_bear_does_not_stun_the_stored_druid() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [druid, bane]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive(),
        Seat::dire(HeroId::BANE)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(80)).hold();
    s.hero(druid)
        .item("item_ultimate_scepter")
        .put_item("item_ultimate_scepter", bear);
    s.advance(7.s());
    s.set_hp(druid, 100);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, druid).until_cast();
    s.advance(166.ms());
    let stored = s.observe(druid);
    stored.alive.assert_true();
    stored.stunned.assert_false();
    stored.silenced.assert_false();
    stored.rooted.assert_true();
    stored.disarmed.assert_true();
    stored.muted.assert_true();
    stored.ethereal.assert_true();
    stored.invulnerable.assert_true();
    stored.invisible.assert_true();
    stored.phased.assert_true();
}

#[test]
fn skills_spirit_bear_starts_with_1500_health_and_310_speed() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.observe(bear).max_hp.assert_eq(1500);
    s.observe(bear).max_mana.assert_eq(300);
    s.observe(bear).move_speed.assert_eq(fixed!(310));
}

#[test]
fn skills_bear_receives_a_scepter_and_starts_its_six_second_cooldown() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(80)).hold();
    s.hero(druid)
        .item("item_ultimate_scepter")
        .put_item("item_ultimate_scepter", bear);
    s.advance(166.ms());
    s.observe(bear)
        .item("item_ultimate_scepter")
        .has
        .assert_true();
    s.observe(bear)
        .item("item_ultimate_scepter")
        .cooldown
        .assert_gt(0.ms());
    s.advance(7.s());
    s.observe(bear)
        .item("item_ultimate_scepter")
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn skills_bear_stored_spirit_is_invulnerable() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [druid, bane]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive(),
        Seat::dire(HeroId::BANE)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(80)).hold();
    s.hero(druid)
        .item("item_ultimate_scepter")
        .put_item("item_ultimate_scepter", bear);
    s.advance(7.s());
    s.set_hp(druid, 100);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, druid).until_cast();
    s.advance(166.ms());
    s.observe(druid).alive.assert_true();
    s.observe(druid).invulnerable.assert_true();
}

/// True Form adds the full health bonus to both current and maximum health.
#[test]
fn dotaoss_bug_true_form_adds_its_full_health_bonus_to_current_health() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [druid]) = TestServer::arena([Seat::rad(HeroId::LONE_DRUID)
        .level(6)
        .learn(Ab::LONE_DRUID_TRUE_FORM, 1)
        .hp(200)
        .passive()])
    .build();
    s.hero(druid).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
    s.advance(2.s());
    // Rank one adds 500. Level-six Strength is 20 + 5 × 2.7, giving 0.25 + 3.35
    // HP/s. Two seconds of regeneration add 7 whole HP after truncation.
    s.observe(druid).hp.assert_eq(707);
    // The 25 s form expires without taking back the current HP it granted.
    // 200 + 500 + floor(27 × 3.6) = 797, below the restored maximum of 860.
    s.advance(25.s());
    s.observe(druid).max_hp.assert_eq(860);
    s.observe(druid).hp.assert_eq(797);
}
