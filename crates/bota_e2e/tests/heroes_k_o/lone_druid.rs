//! Lone Druid (`npc_dota_hero_lone_druid`) and Spirit Bear Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, Attributes, DamageKind, Disassembly, DraftedKit, EffectId, Fixed, HeroId, Inflictor,
    ItemId, ItemSlot, Order, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, IntoItem, SeatHandle, SeatSpec, TestServer, UnitHandle, assert_duration_approx, ms,
    secs,
};

fn druid_duel(dx: i32) -> (TestServer, SeatHandle, SeatHandle) {
    let (mut s, [druid, foe]) =
        TestServer::arena_duel_held(HeroId::LONE_DRUID, bota_proto::HeroId::PUDGE, dx);
    s.hold_and_disarm_all(&[foe], secs(600.0));
    s.hold_all(&[druid]);
    (s, druid, foe)
}

fn summon_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = s.require_unit(druid, |u| u.kind == UnitKind::CreepHero);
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

fn bear_at_foe() -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, druid, foe) = druid_duel(900);
    let bear = summon_bear(&mut s, druid);
    let at = s.view(foe).pos - Vec2::from_ints(120, 0);
    s.unit(bear).at(at).hold();
    (s, druid, foe, bear)
}

fn kill_unit(s: &mut TestServer, killer: SeatHandle, target: UnitHandle) {
    for _ in 0..10 {
        if s.try_unit_view(target).is_none() {
            return;
        }
        s.hero(killer).damage_on(target, 1000, DamageKind::Physical);
    }
    s.wait_for_unit_gone(target, secs(1.0));
}

fn kill_unit_credited(s: &mut TestServer, killer: SeatHandle, target: UnitHandle) {
    while s.try_unit_view(target).is_some_and(|v| v.hp > 350) {
        s.hero(killer).damage_on(target, 300, DamageKind::Pure);
    }
    if let Some(pos) = s.try_unit_view(target).map(|v| v.pos) {
        let saved = s.view(killer).pos;
        s.hero(killer)
            .at(pos + Vec2::from_ints(200, 0))
            .hold()
            .item("item_dagon_5")
            .refresh_hero(true, true);
        s.hero(killer)
            .use_item_on("item_dagon_5", target)
            .until_completed();
        s.hero(killer).at(saved).hold();
    }
    s.wait_for_unit_gone(target, secs(1.0));
}

fn hundredths(v: Fixed) -> i32 {
    ((v * Fixed::from_int(100)) + Fixed::from_ratio(1, 2)).to_int()
}

fn place_bear_at_foe(s: &mut TestServer, bear: UnitHandle, foe: SeatHandle) {
    let at = s.view(foe).pos - Vec2::from_ints(120, 0);
    s.unit(bear).at(at).hold();
}

fn bear_hits(s: &mut TestServer, bear: UnitHandle, target: SeatHandle, count: usize) {
    for _ in 0..count {
        s.unit(bear).attack(target).until_hit();
        s.unit(bear).hold();
    }
}

#[test]
fn summon_makes_a_bear_with_the_script_stats() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let v = s.unit_view(bear);
    assert_eq!(v.max_hp, 1500);
    assert_eq!(v.max_mana, 300);
    assert_eq!(v.armor, Fixed::from_int(-1));
    assert_eq!(v.move_speed, Fixed::from_int(310));
    assert_eq!(v.attributes, Attributes::ZERO);
    assert_eq!(v.attack_damage, 28);
    assert_eq!(v.magic_resist_bp(), 2500);
    assert_eq!(v.owner, Some(SlotId(0)));
    assert_eq!(v.team, Team::Radiant);
    assert_eq!(v.kind, UnitKind::CreepHero);
}

#[test]
fn recasting_while_the_bear_lives_brings_it_back_to_the_druid_at_full_health() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.hero(foe).damage_on(bear, 1000, DamageKind::Pure);
    s.unit(bear).at(ARENA_WEST + Vec2::from_ints(900, 0)).hold();
    s.hero(druid).refresh_hero(true, true);
    s.hero(druid).cast(AbilityId::SPIRIT_BEAR).until_cast();
    assert!(s.try_unit_view(bear).is_some(), "same bear body recalled");
    assert_eq!(s.unit_view(bear).hp, 1500);
    assert!(
        s.unit_view(bear)
            .pos
            .within(s.view(druid).pos, Fixed::from_int(300))
    );
}

#[test]
fn a_dead_bear_comes_back_with_the_bag_it_carried() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::BOOTS);
    kill_unit(&mut s, foe, bear);
    assert!(s.try_unit_view(bear).is_none());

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
    let mark = s.checkpoint();
    kill_unit_credited(&mut s, foe, bear);
    let backlash = s
        .events_for(druid)
        .since(mark)
        .damaged(druid)
        .by(Inflictor::Ability(AbilityId::SPIRIT_BEAR))
        .total();
    assert_eq!(backlash, max_hp / 5);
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
    let mark = s.checkpoint();
    kill_unit_credited(&mut s, foe, bear);
    let paid = s
        .events_for(druid)
        .since(mark)
        .damaged(druid)
        .by(Inflictor::Ability(AbilityId::SPIRIT_BEAR))
        .total();
    assert_eq!(paid, max_hp * 20 / 100);
    assert_eq!(paid, 440);
}

#[test]
fn the_killer_of_the_bear_is_paid_its_bounty_and_the_druid_seat_does_not_die() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let gold_before = s.player(foe).gold();
    kill_unit_credited(&mut s, foe, bear);
    let gold_gain = s.player(foe).gold() - gold_before;
    assert!(
        (300..=305).contains(&gold_gain),
        "bear bounty must pay ~300 gold (got {gold_gain})"
    );
    assert!(s.is_alive(druid));
    assert_eq!(s.player(druid).deaths, 0);
}

#[test]
fn bear_items_count_toward_the_owning_seats_net_worth_alive_and_dead() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let base_nw = s.player(druid).current_net_worth.expect("net worth");
    give_bear_item(&mut s, druid, bear, ItemId::BOOTS);
    let worth = s.player(druid).current_net_worth.unwrap() - base_nw;
    let boots_cost = bota_core::item_def(ItemId::BOOTS).unwrap().cost;
    assert_eq!(worth, boots_cost);
    kill_unit(&mut s, foe, bear);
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
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::DIFFUSAL_BLADE);
    let v = s.unit_view(bear);
    assert_eq!(v.max_mana, 420);
    assert_eq!(hundredths(v.armor), 150);
}

#[test]
fn abyssal_blade_takes_the_bear_to_2100_health() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, "item_abyssal_blade");
    assert_eq!(s.unit_view(bear).max_hp, 2100);
}

#[test]
fn ultimate_orb_gives_the_bear_1800_health_480_mana_and_48_damage() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, "item_ultimate_orb");
    let v = s.unit_view(bear);
    assert_eq!(v.max_hp, 1800);
    assert_eq!(v.max_mana, 480);
    assert_eq!(hundredths(v.armor), 150);
    assert_eq!(v.attack_damage, 48);
}

#[test]
fn energy_booster_takes_the_bear_to_550_mana_with_no_attributes() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::ENERGY_BOOSTER);
    let v = s.unit_view(bear);
    assert_eq!(v.max_mana, 550);
    assert_eq!(v.attributes, Attributes::ZERO);
}

#[test]
fn the_bear_gains_attributes_with_the_druid_level_after_the_first() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.hero(druid).level(11);
    s.advance(secs(0.1));
    let v = s.unit_view(bear);
    assert_eq!(v.attributes.strength, Fixed::from_int(45));
    assert_eq!(v.attributes.agility, Fixed::from_int(45));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(5));
}

#[test]
fn spirit_bear_shared_wait_lotus_cooldown() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let lotus = bota_core::item_by_key("item_famango").expect("Healing Lotus");
    give_bear_item(&mut s, druid, bear, lotus);
    give_bear_item(&mut s, druid, bear, lotus);
    s.hero(druid).item(lotus);
    let beside = s.view(druid).pos + Vec2::from_ints(150, 0);
    s.unit(bear).at(beside).hold();
    s.hero(foe).damage_on(druid, 400, DamageKind::Pure);
    let hp_before = s.view(druid).hp;

    s.unit(bear).use_item_on(lotus, druid).until_completed();
    assert!(
        (s.view(druid).hp - hp_before - 125).abs() <= 3,
        "bear fed Healing Lotus (+125 HP) to druid"
    );
    assert!(
        !s.unit_view(bear).item_ready(lotus),
        "bear's lotus must be on shared_wait cooldown"
    );
    s.unit(bear)
        .try_use_item_on(lotus, druid)
        .expect_any_rejected();
    assert!(
        s.view(druid).item_ready(lotus),
        "druid owes no shared_wait cooldown from bear's lotus"
    );
}

#[test]
fn travel_boots_one_refuse_the_bear_and_travel_boots_two_accept_it() {
    for (boots, accepted) in [
        (ItemId::TRAVEL_BOOTS, false),
        (ItemId::TRAVEL_BOOTS_2, true),
    ] {
        let (mut s, druid, _foe) = druid_duel(2000);
        let bear = summon_bear(&mut s, druid);
        s.unit(bear)
            .at(ARENA_WEST + Vec2::from_ints(3000, 0))
            .hold();
        s.hero(druid).item(boots).refresh_hero(true, true);
        let bear_id = bear.id();
        let outcome = s.hero(druid).try_order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(bear_id),
        });
        assert_eq!(outcome.is_accepted(), accepted, "{boots:?}");
    }
}

#[test]
fn return_teleports_the_bear_to_the_druid_after_three_seconds() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.unit(bear)
        .at(ARENA_WEST + Vec2::from_ints(2500, 0))
        .hold();

    s.unit(bear).cast(AbilityId::SPIRIT_BEAR_RETURN);
    s.advance(secs(2.0));
    assert!(
        !s.unit_view(bear)
            .pos
            .within(s.view(druid).pos, Fixed::from_int(500))
    );
    s.wait_until(secs(1.6), "Return finishes at 3s", |s| {
        s.unit_view(bear)
            .pos
            .within(s.view(druid).pos, Fixed::from_int(300))
    });
}

#[test]
fn return_teleports_the_bear_without_restoring_its_health_or_mana() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.unit(bear)
        .at(ARENA_WEST + Vec2::from_ints(2500, 0))
        .hold();
    // Wound via tower/self-neutrality or wait past 3s hero damage lockout.
    s.hero(foe).damage_on(bear, 1000, DamageKind::Pure);
    s.unit(bear).set_pools(33, 17);
    s.advance(secs(3.2));

    s.unit(bear)
        .cast(AbilityId::SPIRIT_BEAR_RETURN)
        .until_completed();
    assert!(
        s.unit_view(bear)
            .pos
            .within(s.view(druid).pos, Fixed::from_int(300))
    );
    assert!(s.unit_view(bear).hp < 600);
    assert!(s.unit_view(bear).mana < 100);
}

#[test]
fn return_is_refused_for_three_seconds_after_an_enemy_hero_hurt_the_bear() {
    let (mut s, [druid, foe]) =
        TestServer::arena_duel_held(HeroId::LONE_DRUID, bota_proto::HeroId::PUDGE, 2000);
    s.hold_all(&[druid, foe]);
    let bear = summon_bear(&mut s, druid);
    let foe_pos = s.view(foe).pos;
    s.unit(bear).at(foe_pos - Vec2::from_ints(120, 0)).hold();

    s.hero(foe).attack(bear).until_hit();
    s.hero(foe).hold();
    // Move bear away from melee range so foe doesn't re-hit it during the 3s wait.
    s.unit(bear)
        .at(ARENA_WEST + Vec2::from_ints(2500, 0))
        .hold();
    // Return fails to start channeling during the 3s hero-damage lockout.
    let _ = s.unit(bear).try_cast(AbilityId::SPIRIT_BEAR_RETURN);
    s.advance(secs(0.3));
    assert!(
        !s.unit_view(bear).is_channeling(),
        "Return must be refused within 3s of enemy hero damage"
    );
    s.advance(secs(3.0));
    s.unit(bear).cast(AbilityId::SPIRIT_BEAR_RETURN);
    s.wait_until(secs(0.4), "Return channels after 3s lockout", |s| {
        s.unit_view(bear).is_channeling()
    });
}

#[test]
fn each_bear_attack_on_an_enemy_hero_adds_one_entangle_stack() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(AbilityId::LONE_DRUID_ENTANGLE, 1);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);

    // First 4 hits accumulate 1..4 stacks without rooting; 5th roots.
    for hit in 1..=4 {
        bear_hits(&mut s, bear, foe, 1);
        assert!(
            !s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED),
            "hit {hit}/5 must not root yet"
        );
    }
    bear_hits(&mut s, bear, foe, 1);
    assert!(s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn the_fifth_stack_roots_the_hero_and_clears_the_counter() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(AbilityId::LONE_DRUID_ENTANGLE, 1);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);

    bear_hits(&mut s, bear, foe, 5);
    assert!(s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
    assert!(s.view(foe).is_rooted());

    // After root expires, counter was cleared so it takes another full 5 hits (not 1).
    s.wait_for_effect_end(foe, EffectId::LONE_DRUID_ENTANGLED, secs(2.0));
    bear_hits(&mut s, bear, foe, 4);
    assert!(!s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
    bear_hits(&mut s, bear, foe, 1);
    assert!(s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn a_rooted_hero_gains_no_stacks_and_the_root_burns_ninety_per_second_for_the_rank() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(AbilityId::LONE_DRUID_ENTANGLE, 1);
    s.hero(foe).level(15);
    let bear = summon_bear(&mut s, druid);
    // Give Hyperstone so the bear attacks rapidly enough to strike again during the 1.2s root.
    give_bear_item(&mut s, druid, bear, "item_hyperstone");
    give_bear_item(&mut s, druid, bear, "item_hyperstone");
    place_bear_at_foe(&mut s, bear, foe);

    let mark = s.checkpoint();
    bear_hits(&mut s, bear, foe, 5);
    assert!(s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
    // Extra hit while STILL rooted must add 0 stacks; step bear back while waiting for root end
    // so Hold Position does not auto-attack the moment root finishes.
    bear_hits(&mut s, bear, foe, 1);
    assert!(
        s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED),
        "precondition: 6th hit landed while foe was still rooted"
    );
    s.unit(bear).at(ARENA_WEST).hold();
    s.wait_for_effect_end(foe, EffectId::LONE_DRUID_ENTANGLED, secs(2.0));

    // Rank 1 Entangle burns 90 DPS over 1.2s = 6 beats of 18 Magical.
    let burn_beats = s
        .events_for(druid)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::SPIRIT_BEAR_ENTANGLE))
        .amounts();
    assert_eq!(
        burn_beats.len(),
        6,
        "1.2s root at 0.2s beat = 6 beats: {burn_beats:?}"
    );

    // Confirm extra hit while rooted did not carry a stack: 4 hits don't root, 5th does.
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 4);
    assert!(!s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
    bear_hits(&mut s, bear, foe, 1);
    assert!(s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn the_druid_stacks_only_while_entangle_empowers_him() {
    let (mut s, druid, foe) = druid_duel(500);
    s.hero(druid).learn(AbilityId::LONE_DRUID_ENTANGLE, 1);
    s.hero(foe).level(15);

    // Without Entangle buff, 5 Druid attacks add 0 stacks.
    for _ in 0..5 {
        s.hero(druid).attack(foe).until_hit();
        s.hero(druid).hold();
    }
    assert!(!s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));

    // Casting Entangle adds 2 stacks and grants LONE_DRUID_ENTANGLE_BUFF; 3 more attacks root.
    let foe_pos = s.view(foe).pos;
    s.hero(druid)
        .cast_on(AbilityId::LONE_DRUID_ENTANGLE, foe_pos)
        .until_cast();
    s.wait_for_effect(druid, EffectId::LONE_DRUID_ENTANGLE_BUFF, secs(0.5));
    for _ in 0..2 {
        s.hero(druid).attack(foe).until_hit();
        s.hero(druid).hold();
    }
    assert!(!s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
    s.hero(druid).attack(foe).until_hit();
    s.hero(druid).hold();
    assert!(s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn entangle_roots_a_creep_on_cast_and_heroes_get_two_stacks() {
    let (mut s, druid, foe) = druid_duel(500);
    s.hero(druid).learn(AbilityId::LONE_DRUID_ENTANGLE, 1);
    let bear = summon_bear(&mut s, druid);
    // Keep bear at Druid during cast so it doesn't auto-attack foe before Entangle lands.
    let creep =
        s.spawn_demo_melee_creep(druid, Team::Dire, s.view(foe).pos + Vec2::from_ints(50, 0));

    let foe_pos = s.view(foe).pos;
    s.hero(druid)
        .cast_on(AbilityId::LONE_DRUID_ENTANGLE, foe_pos)
        .until_cast();
    s.hero(druid)
        .at(ARENA_WEST - Vec2::from_ints(400, 0))
        .hold();
    s.wait_for_unit_effect(creep, EffectId::LONE_DRUID_ENTANGLED, secs(0.8));
    assert!(!s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));

    // Hero received 2 stacks -> 2 bear hits don't root, 3rd does.
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 2);
    assert!(!s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
    bear_hits(&mut s, bear, foe, 1);
    assert!(s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn entangle_stacks_expire_after_the_rank_duration() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(AbilityId::LONE_DRUID_ENTANGLE, 1);
    s.hero(foe).level(15);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, "item_hyperstone");
    place_bear_at_foe(&mut s, bear, foe);

    // 4 hits, move bear away for 6.0s (< 7.0s duration), return -> 1 more hit roots.
    bear_hits(&mut s, bear, foe, 4);
    s.unit(bear).at(ARENA_WEST).hold();
    s.advance(secs(6.0));
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 1);
    assert!(s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));

    // After root ends: 4 hits, move bear away for 7.2s (> 7.0s duration) -> stacks expired.
    s.unit(bear).at(ARENA_WEST).hold();
    s.wait_for_effect_end(foe, EffectId::LONE_DRUID_ENTANGLED, secs(2.0));
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 4);
    s.unit(bear).at(ARENA_WEST).hold();
    s.advance(secs(7.2));
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 1);
    assert!(!s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn spirit_link_adds_flat_speed_to_both_bodies_while_the_bear_lives() {
    let (mut s, druid, foe) = druid_duel(2000);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SPIRIT_LINK, 1);
    assert_eq!(s.view(druid).move_speed, Fixed::from_int(300));
    let bear = summon_bear(&mut s, druid);
    s.advance(secs(0.1));
    assert_eq!(s.view(druid).move_speed, Fixed::from_int(315));
    assert_eq!(s.unit_view(bear).move_speed, Fixed::from_int(330));
    kill_unit(&mut s, foe, bear);
    s.advance(secs(0.1));
    assert_eq!(s.view(druid).move_speed, Fixed::from_int(300));
}

#[test]
fn a_bear_attack_heals_the_druid_by_fifteen_percent_of_the_damage_at_rank_one() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SPIRIT_LINK, 1);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    place_bear_at_foe(&mut s, bear, foe);
    s.hero(foe)
        .level(20)
        .damage_on(druid, 350, DamageKind::Pure);

    let hp_before = s.view(druid).hp;
    let mark = s.checkpoint();
    bear_hits(&mut s, bear, foe, 1);
    let dealt = s.events_for(druid).since(mark).damaged(foe).total();
    let healed = s.view(druid).hp - hp_before;
    assert!(
        (healed - dealt * 15 / 100).abs() <= 4,
        "L1 Spirit Link heals druid 15% of bear attack damage (healed={healed}, dealt={dealt})"
    );
}

#[test]
fn a_druid_attack_heals_the_bear_by_fifteen_percent_of_the_damage_at_rank_one() {
    let (mut s, druid, foe) = druid_duel(400);
    s.hero(druid)
        .learn(AbilityId::LONE_DRUID_SPIRIT_LINK, 1)
        .item(ItemId::RAPIER);
    s.hero(foe).level(20);
    let bear = summon_bear(&mut s, druid);
    s.hero(foe).damage_on(bear, 500, DamageKind::Pure);

    let hp_before = s.unit_view(bear).hp;
    let mark = s.checkpoint();
    s.hero(druid).attack(foe).until_hit();
    s.hero(druid).hold();
    let dealt = s.events_for(druid).since(mark).damaged(foe).total();
    let healed = s.unit_view(bear).hp - hp_before;
    assert!(
        (healed - dealt * 15 / 100).abs() <= 4,
        "L1 Spirit Link heals bear 15% of druid attack damage (healed={healed}, dealt={dealt})"
    );
}

#[test]
fn shared_lifesteal_from_a_creep_is_cut_by_the_script_penalty() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SPIRIT_LINK, 1);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    let creep = s.spawn_demo_melee_creep(druid, Team::Dire, ARENA_WEST + Vec2::from_ints(300, 0));
    let at = s.unit_view(creep).pos - Vec2::from_ints(100, 0);
    s.unit(bear).at(at).hold();
    s.hero(foe).damage_on(druid, 350, DamageKind::Pure);

    let hp_before = s.view(druid).hp;
    let mark = s.checkpoint();
    s.unit(bear).attack(creep).until_hit();
    s.unit(bear).hold();
    let dealt = s
        .events_for(druid)
        .since(mark)
        .damaged_unit(creep.id())
        .total();
    let healed = s.view(druid).hp - hp_before;
    // 15% less 40% creep penalty = 9% of attack damage.
    assert!(
        (healed - dealt * 9 / 100).abs() <= 4,
        "L1 Spirit Link creep lifesteal is 9% (healed={healed}, dealt={dealt})"
    );
}

#[test]
fn savage_roar_fears_enemy_heroes_for_the_rank_duration_and_spares_creeps() {
    let (mut s, druid, foe) = druid_duel(200);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1);
    let creep =
        s.spawn_demo_melee_creep(druid, Team::Dire, s.view(foe).pos + Vec2::from_ints(50, 0));

    s.hero(druid)
        .cast(AbilityId::LONE_DRUID_SAVAGE_ROAR)
        .until_cast();
    assert!(s.view(foe).is_feared());
    assert!(!s.unit_view(creep).is_feared());
    s.wait_for_status_end(foe, StatusFlags::FEARED, secs(1.6));
}

#[test]
fn savage_roar_makes_the_feared_enemy_twenty_percent_faster_and_leaves_the_druid_and_bear_alone() {
    let (mut s, druid, foe) = druid_duel(200);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);

    let foe_speed = s.view(foe).move_speed;
    let druid_speed = s.view(druid).move_speed;
    let bear_speed = s.unit_view(bear).move_speed;
    assert_eq!(foe_speed, Fixed::from_int(280));

    s.hero(druid)
        .cast(AbilityId::LONE_DRUID_SAVAGE_ROAR)
        .until_cast();
    assert!(s.view(foe).is_feared());
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(336));
    assert_eq!(s.view(druid).move_speed, druid_speed);
    assert_eq!(s.unit_view(bear).move_speed, bear_speed);
}

#[test]
fn the_bears_savage_roar_fears_around_the_bear() {
    let (mut s, druid, foe) = druid_duel(3000);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);

    s.unit(bear).cast(AbilityId::SAVAGE_ROAR_BEAR).until_cast();
    assert!(s.view(foe).is_feared());
}

#[test]
fn true_form_makes_the_druid_melee_with_the_rank_bonuses_and_keeps_his_health_share() {
    let (mut s, druid, foe) = druid_duel(2000);
    s.hero(druid)
        .level(6)
        .learn(AbilityId::LONE_DRUID_TRUE_FORM, 1);
    let base_max_hp = s.view(druid).max_hp;
    let base_armor = s.view(druid).armor;
    let base_dmg = s.view(druid).attack_damage;
    s.hero(foe)
        .damage_on(druid, (base_max_hp / 2) as u16, DamageKind::Pure);
    let hp_before = s.view(druid).hp;

    s.hero(druid)
        .cast(AbilityId::LONE_DRUID_TRUE_FORM)
        .until_cast();
    s.advance(secs(2.2));
    let v = s.view(druid);
    assert_eq!(v.attack_range, Fixed::from_int(150));
    assert_eq!(v.max_hp, base_max_hp + 500);
    assert_eq!(hundredths(v.armor - base_armor), 1000);
    assert_eq!(v.attack_damage - base_dmg, 50);
    let share_after = v.hp as f64 / v.max_hp as f64;
    let share_before = hp_before as f64 / base_max_hp as f64;
    assert!(
        (share_after - share_before).abs() <= 0.02,
        "True Form preserves health share ({share_after:.3} vs {share_before:.3})"
    );
}

#[test]
fn true_form_ends_after_twenty_five_seconds() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid)
        .level(6)
        .learn(AbilityId::LONE_DRUID_TRUE_FORM, 1);
    let base_range = s.view(druid).attack_range;
    let base_max_hp = s.view(druid).max_hp;

    s.hero(druid)
        .cast(AbilityId::LONE_DRUID_TRUE_FORM)
        .until_cast();
    s.advance(secs(2.2));
    s.wait_for_effect_end(druid, EffectId::LONE_DRUID_TRUE_FORM, secs(27.0));
    assert_eq!(s.view(druid).attack_range, base_range);
    assert_eq!(s.view(druid).max_hp, base_max_hp);
}

#[test]
fn a_bear_beyond_the_leash_cannot_attack() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    s.unit(bear)
        .at(ARENA_WEST + Vec2::from_ints(1000, 0))
        .hold();
    assert!(!s.unit_view(bear).is_disarmed());
    s.unit(bear)
        .at(ARENA_WEST + Vec2::from_ints(1200, 0))
        .hold();
    assert!(s.unit_view(bear).is_disarmed());
}

#[test]
fn demolish_adds_twenty_percent_of_the_blow_against_buildings() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let tower = s.nearest_tower(druid, Team::Dire, ARENA_WEST);
    let tpos = s.unit_view(tower).pos;
    // Move both Druid (within leash) and Bear beside the enemy Tier 1 tower.
    s.hero(druid).at(tpos - Vec2::from_ints(400, 0)).hold();
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    s.unit(bear).at(tpos - Vec2::from_ints(180, 0)).hold();

    let mark = s.checkpoint();
    s.unit(bear).attack(tower).until_hit();
    s.unit(bear).hold();
    let base_hits = s
        .events_for(druid)
        .since(mark)
        .damaged_unit(tower.id())
        .by_attack()
        .amounts();
    let demolish_hits = s
        .events_for(druid)
        .since(mark)
        .damaged_unit(tower.id())
        .by(Inflictor::Ability(AbilityId::SPIRIT_BEAR_DEMOLISH))
        .amounts();
    assert_eq!(base_hits.len(), 1);
    assert_eq!(
        demolish_hits.len(),
        1,
        "Demolish deals a separate bonus packet"
    );
    assert!(
        (demolish_hits[0] - base_hits[0] * 20 / 100).abs() <= 2,
        "Demolish adds 20% bonus vs buildings (base={}, demolish={})",
        base_hits[0],
        demolish_hits[0]
    );
}

#[test]
fn a_druid_reset_takes_the_bear_and_its_state_with_it() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid)
        .level(6)
        .learn(AbilityId::LONE_DRUID_ENTANGLE, 1)
        .learn(AbilityId::LONE_DRUID_SPIRIT_LINK, 1)
        .learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1)
        .learn(AbilityId::LONE_DRUID_TRUE_FORM, 1);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);
    bear_hits(&mut s, bear, foe, 1);
    s.hero(druid)
        .cast(AbilityId::LONE_DRUID_TRUE_FORM)
        .until_cast();

    s.hero(druid).reset_hero();
    assert!(s.try_unit_view(bear).is_none());
    assert!(!s.view(druid).has_effect(EffectId::LONE_DRUID_TRUE_FORM));
}

#[test]
fn an_axe_drafted_with_spirit_bear_summons_a_working_bear() {
    let kits = [
        DraftedKit::new(
            SlotId(0),
            vec![
                AbilityId::SPIRIT_BEAR,
                AbilityId::LONE_DRUID_SPIRIT_LINK,
                AbilityId::LONE_DRUID_SAVAGE_ROAR,
                AbilityId::LONE_DRUID_TRUE_FORM,
            ],
        ),
        DraftedKit::new(
            SlotId(1),
            vec![
                AbilityId::MEAT_HOOK,
                AbilityId::ROT,
                AbilityId::FLESH_HEAP,
                AbilityId::DISMEMBER,
            ],
        ),
    ];
    let (mut s, [axe, _foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits.to_vec())
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    let bear = summon_bear(&mut s, axe);
    assert_eq!(s.unit_view(bear).max_hp, 1500);
    assert_eq!(s.unit_view(bear).owner, Some(SlotId(0)));
}

#[test]
fn orb_of_venom_on_the_bear_poisons_the_target_it_attacks() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    give_bear_item(&mut s, druid, bear, ItemId::ORB_OF_VENOM);
    bear_hits(&mut s, bear, foe, 1);
    assert!(s.view(foe).has_effect(EffectId::POISON_ATTACK));
}

#[test]
fn diffusal_blade_on_the_bear_burns_about_forty_mana_per_attack() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    give_bear_item(&mut s, druid, bear, ItemId::DIFFUSAL_BLADE);
    let mp_before = s.view(foe).mana;
    bear_hits(&mut s, bear, foe, 1);
    let burned = mp_before - s.view(foe).mana;
    assert!((38..=42).contains(&burned), "burned={burned}");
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
    assert_duration_approx(
        s.unit_view(bear).item_cooldown(ItemId::DIFFUSAL_BLADE),
        secs(15.0),
        ms(300),
        "Diffusal Blade active cooldown 15s",
    );
}

#[test]
fn radiance_on_the_bear_burns_nearby_enemies_and_toggles_off() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    give_bear_item(&mut s, druid, bear, "item_radiance");
    let mark = s.checkpoint();
    s.advance(secs(2.1));
    let burn = s
        .events_for(druid)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Item(
            bota_core::item_by_key("item_radiance").unwrap(),
        ))
        .amounts();
    assert!(
        !burn.is_empty() && burn.iter().all(|&d| d == 44),
        "{burn:?}"
    );

    // Toggle Radiance off -> burn stops.
    s.unit(bear).use_item("item_radiance").until_completed();
    let off_mark = s.checkpoint();
    s.advance(secs(1.5));
    assert!(
        s.events_for(druid)
            .since(off_mark)
            .damaged(foe)
            .by(Inflictor::Item(
                bota_core::item_by_key("item_radiance").unwrap()
            ))
            .amounts()
            .is_empty(),
        "toggled-off Radiance must stop burning"
    );
}

#[test]
fn abyssal_blade_active_on_the_bear_stuns_and_starts_a_thirty_five_second_cooldown() {
    let (mut s, druid, foe, bear) = bear_at_foe();
    give_bear_item(&mut s, druid, bear, "item_abyssal_blade");
    s.unit(bear)
        .use_item_on("item_abyssal_blade", foe)
        .until_completed();
    assert!(s.view(foe).is_stunned());
    assert_duration_approx(
        s.unit_view(bear).item_cooldown("item_abyssal_blade"),
        secs(35.0),
        ms(300),
        "Abyssal Blade active cooldown 35s",
    );
}

#[test]
fn hand_of_midas_on_the_bear_pays_the_owning_seat_what_the_druids_own_midas_pays() {
    let (mut s_bear, druid1, _foe1, bear) = bear_at_foe();
    let c1 = s_bear.spawn_demo_melee_creep(
        druid1,
        Team::Dire,
        s_bear.unit_view(bear).pos + Vec2::from_ints(100, 0),
    );
    give_bear_item(&mut s_bear, druid1, bear, ItemId::HAND_OF_MIDAS);
    let g1 = s_bear.player(druid1).gold();
    let x1 = s_bear.player(druid1).xp;
    s_bear
        .unit(bear)
        .use_item_on(ItemId::HAND_OF_MIDAS, c1)
        .until_completed();
    let bear_gold = s_bear.player(druid1).gold() - g1;
    let bear_xp = s_bear.player(druid1).xp - x1;
    assert!(bear_gold >= 160 && bear_xp > 0);

    let (mut s_hero, druid2, _foe2) = druid_duel(900);
    let c2 = s_hero.spawn_demo_melee_creep(
        druid2,
        Team::Dire,
        s_hero.view(druid2).pos + Vec2::from_ints(100, 0),
    );
    s_hero.hero(druid2).item(ItemId::HAND_OF_MIDAS);
    let g2 = s_hero.player(druid2).gold();
    let x2 = s_hero.player(druid2).xp;
    s_hero
        .hero(druid2)
        .use_item_on(ItemId::HAND_OF_MIDAS, c2)
        .until_completed();
    let hero_gold = s_hero.player(druid2).gold() - g2;
    let hero_xp = s_hero.player(druid2).xp - x2;
    assert_eq!(bear_gold, hero_gold);
    assert_eq!(bear_xp, hero_xp);
}

#[test]
fn an_axe_drafted_with_savage_roar_fears_an_enemy_hero_through_the_drafted_slot() {
    let kits = [
        DraftedKit::new(
            SlotId(0),
            vec![
                AbilityId::LONE_DRUID_ENTANGLE,
                AbilityId::LONE_DRUID_SPIRIT_LINK,
                AbilityId::LONE_DRUID_SAVAGE_ROAR,
                AbilityId::LONE_DRUID_TRUE_FORM,
            ],
        ),
        DraftedKit::new(
            SlotId(1),
            vec![
                AbilityId::MEAT_HOOK,
                AbilityId::ROT,
                AbilityId::FLESH_HEAP,
                AbilityId::DISMEMBER,
            ],
        ),
    ];
    let (mut s, [axe, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits.to_vec())
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, foe], secs(20.0));
    s.hero(axe)
        .cast(AbilityId::LONE_DRUID_SAVAGE_ROAR)
        .until_cast();
    assert!(s.view(foe).is_feared());
}

#[test]
fn true_form_on_a_drafted_axe_keeps_axes_own_unit_and_returns_his_stats_afterwards() {
    let kits = [
        DraftedKit::new(
            SlotId(0),
            vec![
                AbilityId::LONE_DRUID_ENTANGLE,
                AbilityId::LONE_DRUID_SPIRIT_LINK,
                AbilityId::LONE_DRUID_SAVAGE_ROAR,
                AbilityId::LONE_DRUID_TRUE_FORM,
            ],
        ),
        DraftedKit::new(
            SlotId(1),
            vec![
                AbilityId::MEAT_HOOK,
                AbilityId::ROT,
                AbilityId::FLESH_HEAP,
                AbilityId::DISMEMBER,
            ],
        ),
    ];
    let (mut s, [axe, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits.to_vec())
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::LONE_DRUID_TRUE_FORM, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, foe], secs(40.0));
    // Let Axe's solo innate settle first.
    s.advance(secs(0.3));
    let before = s.view(axe);
    let (b_dmg, b_armor, b_ms, b_rng, b_hp, b_attrs) = (
        before.attack_damage,
        before.armor,
        before.move_speed,
        before.attack_range,
        before.max_hp,
        before.attributes,
    );

    s.hero(axe)
        .cast(AbilityId::LONE_DRUID_TRUE_FORM)
        .until_cast();
    s.advance(secs(2.2));
    let form = s.view(axe);
    let str_delta = (form.attributes.strength - b_attrs.strength).to_int();
    assert_eq!(form.attack_damage - b_dmg, 50 + str_delta);
    assert_eq!(hundredths(form.armor - b_armor), 1000);
    assert_eq!(form.move_speed, b_ms);
    assert_eq!(form.attack_range, b_rng);
    assert_eq!(form.hero, Some(HeroId::AXE));

    s.wait_for_effect_end(axe, EffectId::LONE_DRUID_TRUE_FORM, secs(27.0));
    let after = s.view(axe);
    assert_eq!(after.attack_damage, b_dmg);
    assert_eq!(after.move_speed, b_ms);
    assert_eq!(after.attack_range, b_rng);
    assert_eq!(after.max_hp, b_hp);
    assert_eq!(after.attributes, b_attrs);
}

#[test]
fn true_form_makes_a_ranged_drafted_caster_melee_and_returns_the_range_afterwards() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid)
        .level(6)
        .learn(AbilityId::LONE_DRUID_TRUE_FORM, 1);
    let base_range = s.view(druid).attack_range;
    assert!(base_range > Fixed::from_int(300));

    s.hero(druid)
        .cast(AbilityId::LONE_DRUID_TRUE_FORM)
        .until_cast();
    s.advance(secs(2.2));
    assert_eq!(s.view(druid).attack_range, Fixed::from_int(150));

    s.wait_for_effect_end(druid, EffectId::LONE_DRUID_TRUE_FORM, secs(27.0));
    assert_eq!(s.view(druid).attack_range, base_range);
}

#[test]
fn bear_claws_never_root_while_the_druid_has_not_learned_entangle() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SPIRIT_LINK, 1);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);

    bear_hits(&mut s, bear, foe, 6);
    assert!(!s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn bear_claws_add_no_stacks_while_the_bear_is_broken() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid).learn(AbilityId::LONE_DRUID_ENTANGLE, 1);
    let bear = summon_bear(&mut s, druid);
    place_bear_at_foe(&mut s, bear, foe);

    s.apply_silver_edge_break_unit(druid, bear);
    assert!(s.unit_view(bear).is_broken());
    bear_hits(&mut s, bear, foe, 5);
    assert!(!s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn the_druids_savage_roar_puts_the_bears_savage_roar_on_the_same_cooldown() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1);
    let bear = summon_bear(&mut s, druid);

    s.hero(druid)
        .cast(AbilityId::LONE_DRUID_SAVAGE_ROAR)
        .until_cast();
    let druid_cd = s
        .view(druid)
        .ability_cooldown_remaining(AbilityId::LONE_DRUID_SAVAGE_ROAR);
    let bear_cd = s
        .unit_view(bear)
        .ability_cooldown_remaining(AbilityId::SAVAGE_ROAR_BEAR);
    assert_duration_approx(druid_cd, secs(29.0), ms(300), "L1 Druid Savage Roar CD 29s");
    assert_eq!(bear_cd, druid_cd);
}

#[test]
fn the_bears_savage_roar_puts_the_druids_savage_roar_on_the_same_cooldown() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1);
    let bear = summon_bear(&mut s, druid);

    s.unit(bear).cast(AbilityId::SAVAGE_ROAR_BEAR).until_cast();
    let bear_cd = s
        .unit_view(bear)
        .ability_cooldown_remaining(AbilityId::SAVAGE_ROAR_BEAR);
    let druid_cd = s
        .view(druid)
        .ability_cooldown_remaining(AbilityId::LONE_DRUID_SAVAGE_ROAR);
    assert_duration_approx(bear_cd, secs(38.0), ms(300), "L1 Bear Savage Roar CD 38s");
    assert_eq!(druid_cd, bear_cd);
}

#[test]
fn spirit_link_heals_nothing_when_the_bear_hits_an_enemy_tower() {
    let (mut s, druid, foe) = druid_duel(2000);
    s.hero(druid).learn(AbilityId::LONE_DRUID_SPIRIT_LINK, 1);
    let bear = summon_bear(&mut s, druid);
    let tower = s.nearest_tower(druid, Team::Dire, ARENA_WEST);
    let tpos = s.unit_view(tower).pos;
    s.hero(druid).at(tpos - Vec2::from_ints(400, 0)).hold();
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    s.unit(bear).at(tpos - Vec2::from_ints(180, 0)).hold();
    s.hero(foe).damage_on(druid, 300, DamageKind::Pure);

    let hp_before = s.view(druid).hp;
    let mark = s.checkpoint();
    s.unit(bear).attack(tower).until_hit();
    s.unit(bear).hold();
    assert!(
        s.events_for(druid)
            .since(mark)
            .damaged_unit(tower.id())
            .any(),
        "blow must land on tower"
    );
    assert!(
        s.view(druid).hp - hp_before <= 2,
        "Spirit Link must not lifesteal off buildings (hp {} -> {})",
        hp_before,
        s.view(druid).hp
    );
}

#[test]
fn savage_roar_reaches_forty_further_with_a_chasm_stone() {
    for with_stone in [false, true] {
        let (mut s, druid, foe) = druid_duel(410);
        s.hero(druid).learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1);
        if with_stone {
            s.hero(druid).item(ItemId::CHASM_STONE);
        }
        s.hero(druid)
            .cast(AbilityId::LONE_DRUID_SAVAGE_ROAR)
            .until_cast();
        assert_eq!(s.view(foe).is_feared(), with_stone);
    }
}

#[test]
fn a_return_that_finishes_after_the_druid_died_does_not_move_the_bear() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let far = ARENA_WEST + Vec2::from_ints(2500, 0);
    s.unit(bear).at(far).hold();

    s.unit(bear).cast(AbilityId::SPIRIT_BEAR_RETURN);
    s.advance(secs(1.0));
    s.hero(druid).suicide();
    s.wait_for_death(druid, secs(1.0));
    s.advance(secs(2.5));
    assert!(
        s.unit_view(bear).pos.within(far, Fixed::from_int(100)),
        "bear must stay at far spot when druid died before Return completed"
    );
}

#[test]
fn a_reset_druid_summons_a_bear_with_an_empty_bag() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, "item_radiance");
    kill_unit(&mut s, foe, bear);

    s.hero(druid).reset_hero();
    let again = summon_bear(&mut s, druid);
    assert!(
        s.unit_view(again).items.iter().all(Option::is_none),
        "no Radiance comes back after ResetHero"
    );
}

#[test]
fn true_form_takes_back_exactly_the_health_it_added() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid)
        .level(6)
        .learn(AbilityId::LONE_DRUID_TRUE_FORM, 1);
    let before = s.view(druid).max_hp;
    s.hero(druid)
        .cast(AbilityId::LONE_DRUID_TRUE_FORM)
        .until_cast();
    s.advance(secs(2.2));
    assert_eq!(s.view(druid).max_hp - before, 500);
    s.wait_for_effect_end(druid, EffectId::LONE_DRUID_TRUE_FORM, secs(27.0));
    assert_eq!(s.view(druid).max_hp, before);
}

#[test]
fn a_reset_mid_true_form_gives_its_health_back() {
    let (mut s, druid, _foe) = druid_duel(2000);
    let l1_max_hp = s.view(druid).max_hp;
    s.hero(druid)
        .level(6)
        .learn(AbilityId::LONE_DRUID_TRUE_FORM, 1);
    let l6_max_hp = s.view(druid).max_hp;
    s.hero(druid)
        .cast(AbilityId::LONE_DRUID_TRUE_FORM)
        .until_cast();
    s.advance(secs(2.2));
    assert_eq!(s.view(druid).max_hp - l6_max_hp, 500);

    s.hero(druid).reset_hero();
    assert!(!s.view(druid).has_effect(EffectId::LONE_DRUID_TRUE_FORM));
    assert_eq!(s.view(druid).max_hp, l1_max_hp);
}

#[test]
fn spirit_bear_drops_rapier_and_gem_on_death() {
    let (mut s, druid, foe) = druid_duel(2000);
    let bear = summon_bear(&mut s, druid);
    let at = ARENA_WEST + Vec2::from_ints(700, 0);
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    give_bear_item(&mut s, druid, bear, ItemId::GEM_OF_TRUE_SIGHT);
    give_bear_item(&mut s, druid, bear, ItemId::BOOTS);
    s.unit(bear).at(at).hold();
    kill_unit(&mut s, foe, bear);

    let view = s.view_of(druid);
    for item in [ItemId::RAPIER, ItemId::GEM_OF_TRUE_SIGHT] {
        let loot = view
            .loot
            .iter()
            .find(|l| l.item == item)
            .unwrap_or_else(|| panic!("{item:?} must drop on bear death"));
        assert!(loot.pos.within(at, Fixed::from_int(200)));
    }
    // Boots remain stashed for next summon; Rapier & Gem do not.
    s.hero(druid).refresh_hero(true, true);
    let reborn = summon_bear(&mut s, druid);
    let v = s.unit_view(reborn);
    assert!(v.has_item(ItemId::BOOTS));
    assert!(!v.has_item(ItemId::RAPIER));
    assert!(!v.has_item(ItemId::GEM_OF_TRUE_SIGHT));
}

#[test]
fn the_bears_book_names_its_eight_talents_two_a_tier() {
    let expected = [
        "special_bonus_magic_resistance_10",
        "special_bonus_movement_speed_15",
        "special_bonus_armor_4",
        "special_bonus_unique_lone_druid_spirit_bear_return_cd",
        "special_bonus_hp_500",
        "special_bonus_attack_damage_30",
        "special_bonus_unique_lone_druid_spirit_bear_damage_against_entangled",
        "special_bonus_unique_lone_druid_spirit_bear_demolish",
    ];
    assert_eq!(bota_core::heroes::lone_druid::SPIRIT_BEAR_TALENTS, expected);
}

#[test]
fn the_bear_learns_each_tier_at_the_druids_talent_level() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(9);
    let bear = summon_bear(&mut s, druid);

    s.unit(bear)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(0),
        })
        .expect_any_rejected();

    for (level, tier) in [(10_u8, 0_u8), (15, 1), (20, 2), (25, 3)] {
        s.hero(druid).level(level);
        if tier < 3 {
            s.unit(bear)
                .try_order(Order::LearnTalent {
                    talent: TalentSlot(2 * tier + 2),
                })
                .expect_any_rejected();
        }
        s.unit(bear)
            .try_order(Order::LearnTalent {
                talent: TalentSlot(2 * tier),
            })
            .expect_accepted();
        s.unit(bear)
            .try_order(Order::LearnTalent {
                talent: TalentSlot(2 * tier + 1),
            })
            .expect_any_rejected();
    }
}

#[test]
fn the_bears_talents_outlive_its_death_and_come_back_with_the_next_summon() {
    let (mut s, druid, foe) = druid_duel(2000);
    s.hero(druid).level(20);
    let bear = summon_bear(&mut s, druid);
    let hp_before = s.unit_view(bear).max_hp;
    s.unit(bear).talent(TalentSlot(4)); // +500 HP
    assert_eq!(s.unit_view(bear).max_hp, hp_before + 500);

    kill_unit(&mut s, foe, bear);
    s.hero(druid).refresh_hero(true, true);
    let again = summon_bear(&mut s, druid);
    assert_ne!(again.id(), bear.id());
    assert_eq!(s.unit_view(again).max_hp, hp_before + 500);
    s.unit(again)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(4),
        })
        .expect_any_rejected();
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
    s.unit(bear)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(1),
        })
        .expect_accepted();
    assert_eq!(s.unit_view(bear).move_speed, bear_ms + Fixed::from_int(15));
    // Druid's own tier 0 is already spent on slot 0, so slot 1 is rejected on druid.
    s.hero(druid)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(1),
        })
        .expect_any_rejected();
    // Bear's tier 0 is already spent on slot 1, so slot 0 is rejected on bear.
    s.unit(bear)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(0),
        })
        .expect_any_rejected();
    let druid_talents = s.view_of(druid).talents_of(druid).unwrap();
    assert!(druid_talents.has(TalentSlot(0)) && !druid_talents.has(TalentSlot(1)));
}

#[test]
fn the_return_talent_channels_two_and_a_half_seconds_and_recharges_in_a_fifth() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(15);
    let bear = summon_bear(&mut s, druid);
    s.unit(bear).talent(TalentSlot(3)); // Return 2.5s channel, 0.2s CD
    s.unit(bear)
        .at(ARENA_WEST + Vec2::from_ints(2500, 0))
        .hold();

    s.unit(bear).cast(AbilityId::SPIRIT_BEAR_RETURN);
    assert_duration_approx(
        s.unit_view(bear)
            .ability_cooldown_remaining(AbilityId::SPIRIT_BEAR_RETURN),
        secs(0.2),
        ms(100),
        "Return talent reduces CD to 0.2s",
    );
    s.advance(secs(2.2));
    assert!(
        !s.unit_view(bear)
            .pos
            .within(s.view(druid).pos, Fixed::from_int(500))
    );
    s.wait_until(secs(0.6), "Return completes at 2.5s", |s| {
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
    let b0 = s.unit_view(bear);
    let (b_hp, b_armor, b_mr) = (b0.max_hp, b0.armor, b0.magic_resist_bp());
    let d0 = s.view(druid);
    let (d_hp, d_armor) = (d0.max_hp, d0.armor);

    for slot in [0, 2, 4] {
        s.unit(bear).talent(TalentSlot(slot));
    }
    let b1 = s.unit_view(bear);
    assert_eq!(b1.max_hp, b_hp + 500);
    assert_eq!(b1.armor, b_armor + Fixed::from_int(4));
    let expected_mr = 10_000 - (10_000 - b_mr) * 9 / 10;
    assert!((b1.magic_resist_bp() - expected_mr).abs() <= 2);
    assert_eq!(s.view(druid).max_hp, d_hp);
    assert_eq!(s.view(druid).armor, d_armor);
}

#[test]
fn the_bears_speed_and_damage_talents_add_fifteen_speed_and_thirty_damage() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(20);
    let bear = summon_bear(&mut s, druid);
    let ms0 = s.unit_view(bear).move_speed;
    let dmg0 = s.unit_view(bear).attack_damage;
    s.unit(bear).talent(TalentSlot(1)).talent(TalentSlot(5));
    assert_eq!(s.unit_view(bear).move_speed, ms0 + Fixed::from_int(15));
    assert_eq!(s.unit_view(bear).attack_damage, dmg0 + 30);
}

#[test]
fn the_demolish_talent_takes_the_building_bonus_to_thirty_five_percent() {
    let (mut s, druid, _foe) = druid_duel(2000);
    s.hero(druid).level(25);
    let bear = summon_bear(&mut s, druid);
    let tower = s.nearest_tower(druid, Team::Dire, ARENA_WEST);
    let tpos = s.unit_view(tower).pos;
    s.hero(druid).at(tpos - Vec2::from_ints(400, 0)).hold();
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    s.unit(bear).at(tpos - Vec2::from_ints(180, 0)).hold();

    let measure = |s: &mut TestServer| -> f64 {
        let mark = s.checkpoint();
        s.unit(bear).attack(tower).until_hit();
        s.unit(bear).hold();
        let base = s
            .events_for(druid)
            .since(mark)
            .damaged_unit(tower.id())
            .by_attack()
            .total();
        let bonus = s
            .events_for(druid)
            .since(mark)
            .damaged_unit(tower.id())
            .by(Inflictor::Ability(AbilityId::SPIRIT_BEAR_DEMOLISH))
            .total();
        bonus as f64 / base as f64
    };
    let ratio_before = measure(&mut s);
    assert!(
        (ratio_before - 0.20).abs() < 0.03,
        "base ratio={ratio_before:.3}"
    );

    s.unit(bear).talent(TalentSlot(7)); // +15% Demolish -> 35%
    let ratio_after = measure(&mut s);
    assert!(
        (ratio_after - 0.35).abs() < 0.03,
        "talent ratio={ratio_after:.3}"
    );
}

#[test]
fn the_entangled_talent_adds_fifteen_percent_against_entangled_units() {
    let (mut s, druid, foe) = druid_duel(900);
    s.hero(druid)
        .level(25)
        .learn(AbilityId::LONE_DRUID_ENTANGLE, 1);
    s.hero(foe).level(25);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::RAPIER);
    let at = s.view(foe).pos - Vec2::from_ints(120, 0);
    s.unit(bear).at(at).hold().talent(TalentSlot(6)); // +15% bonus damage against entangled units

    // Not entangled -> zero SPIRT_BEAR_DEMOLISH bonus packet.
    let mark0 = s.checkpoint();
    bear_hits(&mut s, bear, foe, 1);
    assert!(
        s.events_for(druid)
            .since(mark0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SPIRIT_BEAR_DEMOLISH))
            .amounts()
            .is_empty(),
        "no bonus when not entangled"
    );

    // Trigger entangle on 5th hit, then attack while entangled -> +15% separate packet.
    bear_hits(&mut s, bear, foe, 4);
    assert!(s.view(foe).has_effect(EffectId::LONE_DRUID_ENTANGLED));
    let mark1 = s.checkpoint();
    bear_hits(&mut s, bear, foe, 1);
    let base = s
        .events_for(druid)
        .since(mark1)
        .damaged(foe)
        .by_attack()
        .total();
    let bonus = s
        .events_for(druid)
        .since(mark1)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::SPIRIT_BEAR_DEMOLISH))
        .total();
    assert!(
        (bonus as f64 / base as f64 - 0.15).abs() < 0.03,
        "L25L adds 15% bonus vs entangled target (base={base}, bonus={bonus})"
    );
}

#[test]
fn stashed_bear_bag_respects_backpack_pause_half_rate_and_bottle_rune_expiry() {
    let (mut s, druid, foe) = druid_duel(2000);
    s.hero(druid).level(12);
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::DIFFUSAL_BLADE);
    give_bear_item(&mut s, druid, bear, "item_refresher");
    give_bear_item(&mut s, druid, bear, "item_black_king_bar");
    give_bear_item(&mut s, druid, bear, ItemId::ENERGY_BOOSTER);

    // Activate Refresher, BKB, and Diffusal, then move Refresher (slot 6) & BKB (slot 7) to backpack.
    let foe_pos = s.view(foe).pos;
    s.unit(bear).at(foe_pos - Vec2::from_ints(200, 0)).hold();
    s.unit(bear).use_item("item_refresher").until_completed();
    s.unit(bear)
        .use_item("item_black_king_bar")
        .until_completed();
    s.unit(bear)
        .use_item_on(ItemId::DIFFUSAL_BLADE, foe)
        .until_completed();
    s.unit(bear)
        .move_item_to("item_refresher", ItemSlot(6))
        .move_item_to("item_black_king_bar", ItemSlot(7));
    // Wait out the 1s first-entry backpack grace so Refresher is paused and BKB ticks at half rate.
    s.advance(secs(1.5));
    let ref_cd_before = s.unit_view(bear).item_cooldown("item_refresher");
    let bkb_cd_before = s.unit_view(bear).item_cooldown("item_black_king_bar");

    kill_unit(&mut s, foe, bear);
    s.advance(secs(95.0));
    s.hero(druid).refresh_hero(true, true);
    let reborn = summon_bear(&mut s, druid);
    let v = s.unit_view(reborn);
    assert_eq!(
        v.item_cooldown(ItemId::DIFFUSAL_BLADE),
        secs(0.0),
        "active slot ticked at full rate"
    );
    assert_duration_approx(
        v.item_cooldown("item_refresher"),
        ref_cd_before,
        ms(300),
        "Refresher stayed paused in backpack while bear dead",
    );
    assert_duration_approx(
        bkb_cd_before.saturating_sub(v.item_cooldown("item_black_king_bar")),
        secs(47.5),
        secs(1.0),
        "BKB ticked at half rate in backpack while bear dead",
    );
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
    assert!(
        !s.unit_view(bear).item_ready(ItemId::HELM_OF_THE_DOMINATOR),
        "bear Helm on cooldown"
    );
    assert!(
        s.view(druid).item_ready(ItemId::HELM_OF_THE_DOMINATOR),
        "druid Helm stays ready (independent item clock)"
    );
}

#[test]
fn bear_carries_passive_gem_sight_and_loses_sale_windows_when_druid_dies() {
    // Spawn Druid at Radiant fountain (home shop) so buying Power Treads creates real sale/disassemble windows.
    let (mut s, [druid, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID).gold(5000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST),
        ])
        .build();
    s.hold_and_disarm_all(&[druid, foe], secs(30.0));
    let bear = summon_bear(&mut s, druid);
    give_bear_item(&mut s, druid, bear, ItemId::GEM_OF_TRUE_SIGHT);
    let gem_radius = bota_core::item_def(ItemId::GEM_OF_TRUE_SIGHT)
        .unwrap()
        .passive_true_sight;
    assert!(gem_radius > 0);
    assert_eq!(
        s.unit_view(bear).true_sight_radius,
        Some(Fixed::from_int(gem_radius))
    );

    // Buy Power Treads components at fountain -> auto-combines with 10s disassemble window.
    s.hero(druid)
        .buy(ItemId::BOOTS)
        .buy(ItemId::GLOVES)
        .buy("item_belt_of_strength");
    assert!(s.view(druid).has_item(ItemId::POWER_TREADS));
    s.hero(druid).put_item(ItemId::POWER_TREADS, bear);
    // Move bear away from shop and queue sell -> sets selling=Some(true) while disassembly window is open.
    s.unit(bear).at(ARENA_WEST + Vec2::from_ints(500, 0)).hold();
    s.unit(bear).sell(ItemId::POWER_TREADS);
    assert_eq!(
        s.unit_view(bear).item(ItemId::POWER_TREADS).selling,
        Some(true)
    );
    assert!(matches!(
        s.unit_view(bear).item(ItemId::POWER_TREADS).disassembly,
        Some(Disassembly::Window { .. })
    ));

    // Killing the Druid clears sale & disassemble windows on the living bear's items.
    s.hero(druid).suicide();
    s.wait_for_death(druid, secs(1.0));
    let treads = s.unit_view(bear).item(ItemId::POWER_TREADS);
    assert_eq!(treads.selling, Some(false));
    assert!(treads.disassembly.is_none());
}

#[test]
fn spirit_bear_neutral_copy_syncs_on_summon_keeps_independent_cd_and_ticks_while_stashed() {
    let cup = bota_core::item_by_key("item_kobold_cup").expect("kobold cup");
    // Global enchantments available to Agility hero Lone Druid at Tier 1 and Tier 2.
    let ench_a = ItemId(176);
    let ench_b = ItemId(177);
    let seed = 1u64;
    let (mut s, [druid, foe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[druid, foe], secs(120.0));

    // 1. Craft Tier 1 Kobold Cup + ench_a on Druid, then summon Bear: Bear immediately gets copy at full HP.
    s.hero(druid).equip_neutral(1, cup, Some(ench_a), false);
    let druid_ench1 = s.view(druid).neutral.expect("druid neutral").enchantment;
    let bear = summon_bear(&mut s, druid);
    let bn = s.unit_view(bear).neutral.expect("bear copied neutral");
    assert_eq!(bn.artifact, cup);
    assert_eq!(bn.enchantment, druid_ench1);
    assert_eq!(s.unit_view(bear).hp, s.unit_view(bear).max_hp);

    // 2. Bear uses Kobold Cup -> independent 40s cooldown, Druid stays ready.
    s.unit(bear).use_neutral().until_completed();
    let bear_cd = s.unit_view(bear).neutral_cooldown_remaining();
    assert_duration_approx(bear_cd, secs(40.0), ms(300), "Kobold Cup 40s CD on bear");
    assert_eq!(s.view(druid).neutral_cooldown_remaining(), secs(0.0));

    // 3. Upgrade Druid at Tier 2 keeping Kobold Cup with ench_b -> preserves bear's artifact CD.
    s.set_game_time(15 * 60 + 5);
    s.hero(druid).equip_neutral(2, cup, Some(ench_b), false);
    let bn2 = s.unit_view(bear).neutral.expect("bear neutral after swap");
    assert_eq!(bn2.artifact, cup);
    assert_eq!(bn2.enchantment.map(|e| e.item), Some(ench_b));
    let cd_after_swap = s.unit_view(bear).neutral_cooldown_remaining();
    assert!(
        cd_after_swap > secs(35.0),
        "enchantment-only swap must preserve bear's Kobold Cup cooldown (got {cd_after_swap:?})"
    );

    // 4. Killing bear and resummoning after 10s advances stashed neutral artifact cooldown.
    let cd_at_death = cd_after_swap;
    kill_unit(&mut s, foe, bear);
    s.advance(secs(10.0));
    s.hero(druid).refresh_hero(true, true);
    let reborn = summon_bear(&mut s, druid);
    let cd_reborn = s.unit_view(reborn).neutral_cooldown_remaining();
    assert!(
        cd_reborn <= cd_at_death.saturating_sub(secs(9.0)),
        "stashed bear neutral cooldown must tick while bear is dead: death={cd_at_death:?}, reborn={cd_reborn:?}"
    );
}

#[test]
fn lone_druid_scepter_bear_storage_and_entangle_truesight_and_creeps() {
    use bota_core::rules;
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::assert_duration_approx;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let setup_ld_bear_scepter = || {
        let (mut s, [ld, bane]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LONE_DRUID)
                    .at(ARENA)
                    .item("item_ultimate_scepter"),
                SeatSpec::dire(HeroId::BANE)
                    .at(arena_east(240))
                    .learn(Ab::BRAIN_SAP, 1),
            ])
            .build();
        s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
        s.wait_until(secs(1.0), "Spirit Bear summoned", |s| {
            s.view_of(ld).units().any(|u| u.kind == UnitKind::CreepHero)
        });
        let bear = s.require_unit(ld, |u| u.kind == UnitKind::CreepHero);
        s.hero(ld).put_item("item_ultimate_scepter", bear);
        (s, ld, bane, bear)
    };

    // 1, 2 & 3. Scepter given to Bear starts 6s cooldown; once ready, saves LD from lethal Brain Sap,
    //           stores LD hidden from enemy, Summon Lone Druid releases with full pools (100 mana, 120s CD).
    {
        let (mut s, ld, bane, bear) = setup_ld_bear_scepter();
        assert_duration_approx(
            s.unit_view(bear).item_cooldown("item_ultimate_scepter"),
            secs(6.0),
            ms(50),
            "Scepter given to Spirit Bear starts 6s cooldown",
        );
        s.advance(secs(6.1));
        s.hero(ld).set_pools(1, 1);
        let ld_id = s.view(ld).id;
        s.hero(bane).cast_on(Ab::BRAIN_SAP, ld).until_cast();
        s.advance(secs(1.0));
        assert_eq!(
            s.player(ld).deaths,
            0,
            "Bear Scepter stores LD on lethal damage"
        );
        assert!(
            s.try_seen_hero(bane, ld).is_none(),
            "stored LD hidden from enemy"
        );
        let bear_mana0 = s.unit_view(bear).mana;
        s.unit(bear).cast(Ab::SPIRIT_BEAR_SUMMON_DRUID).until_cast();
        s.wait_until(secs(1.0), "Spirit Bear releases LD", |s| {
            s.try_view(ld)
                .is_some_and(|u| u.hp == u.max_hp && u.mana == u.max_mana)
        });
        let restored = s.view(ld);
        assert_eq!(
            (restored.id, restored.hp, restored.mana),
            (ld_id, restored.max_hp, restored.max_mana)
        );
        assert_eq!(s.unit_view(bear).mana, bear_mana0 - 100);
        assert_duration_approx(
            s.unit_view(bear)
                .ability_cooldown_remaining(Ab::SPIRIT_BEAR_SUMMON_DRUID),
            secs(120.0),
            ms(200),
            "Summon Lone Druid cooldown is 120s",
        );
    }

    // 4. Killing Spirit Bear holding LD's spirit credits both LD death and Bane kill.
    {
        let (mut s, ld, bane, bear) = setup_ld_bear_scepter();
        s.advance(secs(6.1));
        s.hero(ld).set_pools(1, 1);
        s.hero(bane).cast_on(Ab::BRAIN_SAP, ld).until_cast();
        s.advance(secs(1.0));
        assert_eq!(s.player(ld).deaths, 0);
        s.hero(bane).destroy(bear);
        assert_eq!(s.player(ld).deaths, 1);
        assert_eq!(s.player(bane).kills, 1);
        assert!(s.try_unit_view(bear).is_none());
    }

    // 5. Lone Druid Entangle reveals Glimmered enemy.
    {
        let (mut se, [ld, bane]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(false)
            .seats([
                SeatSpec::radiant(HeroId::LONE_DRUID)
                    .at(ARENA)
                    .learn(Ab::LONE_DRUID_ENTANGLE, 1)
                    .scepter(),
                SeatSpec::dire(HeroId::BANE)
                    .at(arena_east(240))
                    .item(ItemId::GLIMMER_CAPE),
            ])
            .build();
        se.hero(ld)
            .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(240))
            .until_effect(bane, Ef::LONE_DRUID_ENTANGLED);
        se.hero(bane)
            .use_item_on(ItemId::GLIMMER_CAPE, bane)
            .until_effect(bane, Ef::GLIMMER_CAPE_FADE);
        assert!(se.view(bane).has_status(StatusFlags::ROOTED));
        assert!(
            se.try_seen_hero(ld, bane).is_some(),
            "Entangle reveals Glimmered enemy"
        );
    }

    // 6. Lone Druid Entangle roots every enemy lane creep (>16) in its 350u radius.
    {
        let (mut sc, [ld, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::LONE_DRUID)
                    .at(ARENA)
                    .learn(Ab::LONE_DRUID_ENTANGLE, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(2400)),
            ])
            .build();
        let center = arena_east(200);
        for _ in 0..8 {
            sc.create_creeps(ld, true, center);
        }
        sc.hero(ld)
            .cast_on(Ab::LONE_DRUID_ENTANGLE, center)
            .until_cast();
        sc.advance(ms(350));
        let inside: Vec<_> = sc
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
        assert!(inside.len() > 16);
        assert!(
            inside
                .iter()
                .all(|c| c.has_effect(Ef::LONE_DRUID_ENTANGLED))
        );
    }
}

#[test]
fn lone_druid_true_form_stuns_during_transformation() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[ld, axe], secs(15.0));

    s.hero(ld)
        .cast(AbilityId::LONE_DRUID_TRUE_FORM)
        .until_cast();
    assert!(s.view(ld).is_stunned());
}

#[test]
fn lone_druid_savage_roar_fears_enemies_near_the_distant_bear() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[ld, axe], secs(15.0));

    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.0), "Spirit Bear spawned", |s| {
        s.view_of(ld)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
    });
    let bear_pos = s
        .view_of(ld)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
        .unwrap()
        .pos;
    s.hero(ld).at(bear_pos + Vec2::from_ints(800, 0)).hold();
    s.hero(axe).at(bear_pos + Vec2::from_ints(0, 100)).hold();

    s.hero(ld)
        .cast(AbilityId::LONE_DRUID_SAVAGE_ROAR)
        .until_cast();
    assert!(s.view(axe).has_status(StatusFlags::FEARED));
}

#[test]
fn spirit_bear_receives_a_copy_of_lone_druids_neutral_artifact() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let gauntlets = item_by_key("item_gunpowder_gauntlets").expect("gunpowder_gauntlets");
    let seed = 1u64;
    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[ld, axe], secs(20.0));
    s.hero(ld).equip_neutral(2, gauntlets, None, false);
    assert_eq!(s.view(ld).neutral.map(|n| n.artifact), Some(gauntlets));

    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.0), "Spirit Bear receives neutral copy", |s| {
        s.view_of(ld)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
            .and_then(|u| u.neutral.map(|n| n.artifact))
            == Some(gauntlets)
    });
}

#[test]
fn spirit_bear_return_stops_when_rod_of_atos_roots_the_bear() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(950, 0))
                .item("item_rod_of_atos"),
        ])
        .build();
    s.hero(ld)
        .cast(AbilityId::SPIRIT_BEAR)
        .until_cast_within(secs(1.0));
    let bear = s.require_unit(ld, |u| {
        u.abilities
            .iter()
            .any(|a| a.id == AbilityId::SPIRIT_BEAR_RETURN)
    });
    let start = s.unit_view(bear).pos;
    s.hero(ld).at(ARENA_WEST + Vec2::from_ints(1100, 0));
    s.unit(bear).cast(AbilityId::SPIRIT_BEAR_RETURN);
    s.advance(secs(0.1));
    assert!(
        s.unit_view(bear)
            .channel
            .is_some_and(|c| c.ability == AbilityId::SPIRIT_BEAR_RETURN)
    );
    s.hero(axe).use_item_on("item_rod_of_atos", bear);
    s.wait_until(secs(1.0), "Atos rooted bear", |srv| {
        srv.unit_view(bear).has_status(StatusFlags::ROOTED)
    });
    assert!(s.unit_view(bear).channel.is_none());
    s.advance(secs(3.2));
    assert_eq!(s.unit_view(bear).pos, start);
}

#[test]
fn lone_druid_savage_roar_shard_dispels_and_buffs_allies() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [ld, sven, slardar]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .learn(AbilityId::LONE_DRUID_SAVAGE_ROAR, 1)
                .item("item_aghanims_shard"),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 180)),
            SeatSpec::dire(HeroId::SLARDAR)
                .at(east(ARENA_WEST, 400))
                .level(6)
                .learn(AbilityId::CORROSIVE_HAZE, 1),
        ])
        .build();
    let as_before = s.view(sven).attack_speed;
    let ms_before = s.view(sven).move_speed;
    s.hero(slardar)
        .cast_on(AbilityId::CORROSIVE_HAZE, ld)
        .until_effect(ld, EffectId::SLARDAR_AMPLIFY_DAMAGE);
    s.hero(ld)
        .cast(AbilityId::LONE_DRUID_SAVAGE_ROAR)
        .until_cast();
    s.advance(secs(0.15));
    let expected_ms = Fixed {
        raw: (i64::from(ms_before.raw) * 110 / 100) as i32,
    };
    assert!(!s.view(ld).has_effect(EffectId::SLARDAR_AMPLIFY_DAMAGE));
    assert_eq!(s.view(sven).attack_speed, as_before + 40);
    assert!((s.view(sven).move_speed.raw - expected_ms.raw).abs() <= Fixed::from_int(1).raw);
}

#[test]
fn lone_druid_l25_true_form_grants_70_percent_slow_resistance() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ld, spec]) = TestServer::arena_duel_at(HeroId::LONE_DRUID, HeroId::SPECTRE, 300);
    s.hero(ld)
        .level(25)
        .learn(AbilityId::LONE_DRUID_TRUE_FORM, 3)
        .talent("special_bonus_unique_lone_druid_8");
    s.hero(spec).learn(AbilityId::SPECTRAL_DAGGER, 4);
    s.hero(ld).cast(AbilityId::LONE_DRUID_TRUE_FORM);
    s.wait_until(secs(3.0), "True Form finishes", |s| {
        let v = s.view(ld);
        v.has_effect(EffectId::LONE_DRUID_TRUE_FORM) && !v.has_status(StatusFlags::STUNNED)
    });
    let tf_ms = s.view(ld).move_speed;
    s.hero(spec)
        .cast_on(AbilityId::SPECTRAL_DAGGER, ld)
        .until_effect(ld, EffectId::SPECTRAL_DAGGER_TRACK);
    let slowed = s.view(ld).move_speed;
    let min_ms = Fixed {
        raw: (i64::from(tf_ms.raw) * 93 / 100) as i32,
    };
    let max_ms = Fixed {
        raw: (i64::from(tf_ms.raw) * 95 / 100) as i32,
    };
    assert!(
        (min_ms..=max_ms).contains(&slowed),
        "tf={tf_ms}, slowed={slowed}"
    );
}

#[test]
fn lone_druid_spirit_bear_demolish_disabled_by_break() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID).level(8),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let tower = s.tower(ld, Team::Dire, 1, 1);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(ld).at(east(tower_pos, -200));
    s.hero(axe).at(east(tower_pos, -320));
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.0), "Spirit Bear spawns", |s| {
        s.find_unit(ld, |u| {
            u.owner == Some(SlotId(ld.index() as u8)) && u.kind == UnitKind::CreepHero
        })
        .is_some()
    });
    let bear = s.require_unit(ld, |u| {
        u.owner == Some(SlotId(ld.index() as u8)) && u.kind == UnitKind::CreepHero
    });

    let hp0 = s.unit_view(tower).hp;
    s.unit(bear).attack(tower).until_hit();
    s.unit(bear).stop();
    let unbroken = hp0 - s.unit_view(tower).hp;

    s.apply_silver_edge_break_unit(axe, bear);

    let hp1 = s.unit_view(tower).hp;
    s.unit(bear).attack(tower).until_hit();
    s.unit(bear).stop();
    let broken = hp1 - s.unit_view(tower).hp;
    let expected_unbroken = broken * 120 / 100;
    assert!(
        broken < unbroken && (unbroken - expected_unbroken).abs() <= 3,
        "unbroken={unbroken}, broken={broken}"
    );
}

#[test]
fn lone_druid_spirit_bear_can_learn_own_talents() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::SlotId;
    use bota_proto::TalentSlot;
    use bota_proto::UnitKind;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [ld, _axe]) = TestServer::arena_duel_at(HeroId::LONE_DRUID, HeroId::AXE, 400);
    s.hero(ld)
        .level(10)
        .cast(AbilityId::SPIRIT_BEAR)
        .until_cast();
    let bear = s.require_unit(ld, |u| {
        u.owner == Some(SlotId(ld.index() as u8)) && u.kind == UnitKind::CreepHero
    });
    let mr0 = s.unit_view(bear).magic_resist;
    let ld_talents0 = s.view_of(ld).talents_of(ld);
    s.unit(bear)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(0),
        })
        .expect_accepted();
    s.advance(ms(50));
    assert!(s.unit_view(bear).magic_resist > mr0);
    assert_eq!(s.view_of(ld).talents_of(ld), ld_talents0);
    s.unit(bear)
        .try_order(Order::LearnTalent {
            talent: TalentSlot(1),
        })
        .expect_any_rejected();
}

#[test]
fn echo_sabre_procs_on_lone_druid_spirit_bear_attacks() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_echo_sabre"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST).level(18),
        ])
        .build();
    s.hold_and_disarm_all(&[ld, axe], secs(15.0));

    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.0), "Spirit Bear spawned", |s| {
        s.view_of(ld)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
    });
    let bear = s.unit_handle(
        ld,
        s.view_of(ld)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
            .unwrap()
            .id,
    );
    s.hero(ld).put_item("item_echo_sabre", bear);
    s.wait_until(secs(1.0), "Spirit Bear carries Echo Sabre", |s| {
        s.unit_view(bear).has_item("item_echo_sabre")
    });
    s.hero(ld).at(ARENA_WEST - Vec2::from_ints(500, 0)).hold();

    s.unit(bear).attack(axe);
    s.wait_until(secs(2.5), "Spirit Bear procs Echo Sabre", |s| {
        s.unit_view(bear).item_cooldown("item_echo_sabre") > secs(0.0)
            || s.view(axe).has_effect(EffectId::ECHO_SABRE_SLOW)
    });
}
