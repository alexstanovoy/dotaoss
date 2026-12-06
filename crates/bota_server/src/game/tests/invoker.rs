//! Invoker (`npc_dota_hero_invoker`) Dota 7.42a end-to-end tests: orbs, Invoke's HUD rules
//! (Oracle B17), the ten invoked spells, Scepter, Shard, talents and Ability Draft.

use bota_core::heroes::invoker::INVOKED_SPELLS;
use bota_core::rules;
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, Order, RejectReason, SlotId,
    TalentSlot, Target, Team, UpgradeKind, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, grant_scepter, grant_shard, hits_on, purchase_shard, purchase_upgrade,
    stats_of,
};
use crate::game::{Command, Entity, SlotProvenance, World, wire_id};

const QUAS: u8 = 0;
const WEX: u8 = 1;
const EXORT: u8 = 2;
const FRONT: u8 = 3;
const INVOKE: u8 = 5;
/// Invoke's internal book entry: after the three orbs.
const INVOKE_ENTRY: usize = 3;
const ORB_IDS: [Ab; 3] = [Ab::QUAS, Ab::WEX, Ab::EXORT];

/// Fixed-point percent arithmetic lands within a few raw units of the exact value.
#[track_caller]
fn assert_near(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual.raw - expected.raw).abs() <= 64,
        "{what}: {} vs expected {} (raw)",
        actual.raw,
        expected.raw
    );
}

/// Invoker at level 25 with every orb at 7, disarmed so only its spells touch the foe.
fn invoker(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::INVOKER, enemy_offset);
    fx.set_level_and_skills(fx.hero, 25, [7, 7, 7]);
    let disarm = bota_core::ModifierKind::Disarmed;
    fx.world
        .apply_ability_mod(fx.hero, disarm, None, Ab::INVOKE, None);
    fx.world.refresh_stats();
    fx
}

fn press(fx: &mut HeroTestFixture, hud: u8, target: Target) {
    fx.order(
        0,
        Order::Cast {
            slot: AbilitySlot(hud),
            target,
        },
    );
    fx.step(1);
}

fn refill(fx: &mut HeroTestFixture) {
    let max = stats_of(&fx.world, fx.hero).max_mana;
    fx.world.mana.get_mut(fx.hero).unwrap().mana = max;
}

/// Conjures the orbs in order, then Invokes with its cooldown cleared.
fn invoke(fx: &mut HeroTestFixture, orbs: [u8; 3]) {
    for orb in orbs {
        press(fx, orb, Target::None);
    }
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[INVOKE_ENTRY].cooldown = 0;
    press(fx, INVOKE, Target::None);
}

fn hud(world: &World, hero: Entity) -> Vec<Ab> {
    let view = world.view(Team::Radiant);
    let unit = view.unit(wire_id(hero)).unwrap();
    unit.abilities.iter().map(|slot| slot.id).collect()
}

/// The longest cooldown `id` shows now and over the next `ticks`: the whole cooldown it starts with.
fn peak_cooldown(fx: &mut HeroTestFixture, id: Ab, ticks: u32) -> u32 {
    let mut peak = spell_cooldown(&fx.world, fx.hero, id);
    for _ in 0..ticks {
        fx.step(1);
        peak = peak.max(spell_cooldown(&fx.world, fx.hero, id));
    }
    peak
}

fn spell_cooldown(world: &World, hero: Entity, id: Ab) -> u32 {
    let book = world.abilities.get(hero).unwrap();
    book.slots
        .iter()
        .find(|held| held.id == id)
        .unwrap()
        .cooldown
}

fn invoke_cooldown(world: &World, hero: Entity) -> u32 {
    world.abilities.get(hero).unwrap().slots[INVOKE_ENTRY].cooldown
}

fn at_foe(fx: &HeroTestFixture) -> Target {
    Target::Pos(fx.pos(fx.foe))
}

#[test]
fn hud_shows_orbs_two_empty_invoked_slots_and_invoke_at_five_within_the_wire_bound() {
    let fx = invoker(500);
    let shown = hud(&fx.world, fx.hero);
    assert_eq!(
        shown,
        [
            Ab::QUAS,
            Ab::WEX,
            Ab::EXORT,
            Ab::EMPTY,
            Ab::EMPTY,
            Ab::INVOKE
        ]
    );
    assert!(shown.len() <= MAX_ABILITY_SLOTS);
    let book = fx.world.abilities.get(fx.hero).unwrap();
    for (order, id) in INVOKED_SPELLS.iter().enumerate() {
        let at = book.slots.iter().position(|held| held.id == *id).unwrap();
        assert_eq!(
            book.provenance(at),
            SlotProvenance::DynamicInvoked { order: order as u8 }
        );
    }
    assert!(book.slots.len() <= crate::game::MAX_BOOK_ENTRIES);
    assert_eq!(fx.world.carried_level(fx.hero, Ab::INVOKE), 1);
}

#[test]
fn an_unshown_invoked_spell_cannot_be_ordered() {
    let fx = invoker(500);
    let order = Order::Cast {
        slot: AbilitySlot(FRONT),
        target: Target::Unit(wire_id(fx.foe)),
    };
    assert_eq!(
        fx.world.validate_order(SlotId(0), None, &order),
        Err(RejectReason::EmptySlot)
    );
}

#[test]
fn the_orb_ring_keeps_the_three_newest_and_grants_their_instance_stats() {
    let mut fx = invoker(500);
    // The fixture fills the skill slots directly. Let the learned attributes
    // settle on the empty ring before measuring what pressing orbs adds.
    fx.step(1);
    let base = stats_of(&fx.world, fx.hero);
    for orb in [QUAS, QUAS, QUAS, WEX] {
        press(&mut fx, orb, Target::None);
    }
    let ring = *fx.world.invoker.ring(fx.hero).unwrap();
    assert_eq!(ring.counts(), [2, 1, 0]);
    let now = stats_of(&fx.world, fx.hero);
    // Wex 7: move_speed_per_instance 4.2% of the 280 base, attack_speed_per_instance 7; one
    // instance is left in the ring.
    assert_near(
        now.move_speed,
        base.move_speed.mul_ratio(1042, 1000),
        "Wex instance hastes",
    );
    assert_eq!(
        now.attack_speed - base.attack_speed,
        Fixed::from_int(7),
        "Wex instance speeds attacks"
    );
    assert_eq!(
        now.attributes, base.attributes,
        "pressing orbs changes no learned attributes"
    );
    assert!(fx.has_effect(fx.hero, Ef::INVOKER_QUAS_INSTANCE));
    assert!(fx.has_effect(fx.hero, Ef::INVOKER_EXORT_INSTANCE));
    for orb in [EXORT, EXORT, EXORT] {
        press(&mut fx, orb, Target::None);
    }
    assert_eq!(fx.world.invoker.ring(fx.hero).unwrap().counts(), [0, 0, 3]);
    // Exort 7: bonus_damage_per_instance 14, three instances.
    assert_eq!(stats_of(&fx.world, fx.hero).damage - base.damage, 42);
}

#[test]
fn every_orb_level_adds_its_attribute() {
    let mut fx = HeroTestFixture::new(HeroId::INVOKER, 500);
    fx.set_level_and_skills(fx.hero, 25, [1, 0, 0]);
    press(&mut fx, QUAS, Target::None);
    let one = stats_of(&fx.world, fx.hero).attributes.strength;
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[0].level = 4;
    press(&mut fx, QUAS, Target::None);
    let four = stats_of(&fx.world, fx.hero).attributes.strength;
    assert_eq!(four - one, Fixed::from_int(3));
}

#[test]
fn invoke_follows_the_oracle_b17_slot_sequence_and_cooldowns() {
    let mut fx = invoker(500);
    let slots = |fx: &HeroTestFixture| hud(&fx.world, fx.hero)[3..5].to_vec();
    invoke(&mut fx, [QUAS, QUAS, QUAS]);
    assert_eq!(slots(&fx), [Ab::COLD_SNAP, Ab::EMPTY]);
    // 7 s less 0.3 s for each of 21 orb levels is 0.7 s (21 ticks), one of them spent.
    assert_eq!(
        invoke_cooldown(&fx.world, fx.hero),
        20,
        "a fresh spell cools Invoke"
    );
    invoke(&mut fx, [WEX, WEX, WEX]);
    assert_eq!(slots(&fx), [Ab::EMP, Ab::COLD_SNAP]);
    invoke(&mut fx, [EXORT, EXORT, EXORT]);
    assert_eq!(slots(&fx), [Ab::SUN_STRIKE, Ab::EMP]);
    invoke(&mut fx, [WEX, WEX, WEX]);
    assert_eq!(slots(&fx), [Ab::EMP, Ab::SUN_STRIKE]);
    assert_eq!(invoke_cooldown(&fx.world, fx.hero), 0, "promotion is free");
    invoke(&mut fx, [WEX, WEX, WEX]);
    assert_eq!(slots(&fx), [Ab::EMP, Ab::SUN_STRIKE]);
    assert_eq!(
        invoke_cooldown(&fx.world, fx.hero),
        0,
        "re-invoking the front is free"
    );
    invoke(&mut fx, [QUAS, QUAS, WEX]);
    assert_eq!(slots(&fx), [Ab::GHOST_WALK, Ab::EMP]);
}

#[test]
fn invoke_cooldown_falls_with_every_orb_level() {
    let mut low = HeroTestFixture::new(HeroId::INVOKER, 500);
    low.set_level_and_skills(low.hero, 25, [1, 1, 1]);
    invoke(&mut low, [QUAS, WEX, EXORT]);
    let mut high = invoker(500);
    invoke(&mut high, [QUAS, WEX, EXORT]);
    let (slow, fast) = (
        invoke_cooldown(&low.world, low.hero),
        invoke_cooldown(&high.world, high.hero),
    );
    // 7 s less 0.3 s an orb level: 3 levels leave 6.1 s, 21 leave 0.7 s (one tick spent).
    assert_eq!(slow + 1, bota_core::Ms(6100).ticks());
    assert_eq!(fast + 1, bota_core::Ms(700).ticks());
}

/// Aghanim's Scepter "grants +1 current and max level": the Invoke cooldown counts it. The real
/// client, orbs at 7: Invoke cools 0.7 s after a fresh spell without the Scepter and 0.4 s after
/// picking option 2, which adds one orb level.
#[test]
fn invoke_cooldown_counts_the_scepters_orb_level() {
    let mut fx = invoker(500);
    grant_scepter(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Scepter, 1);
    invoke(&mut fx, [QUAS, WEX, EXORT]);
    // 7 s less 0.3 s for each of 22 orb levels leaves 0.4 s (one tick spent).
    assert_eq!(
        invoke_cooldown(&fx.world, fx.hero) + 1,
        bota_core::Ms(400).ticks()
    );
}

/// The Scepter's orb level is a level of the orb: its attribute grows with it, at once and
/// without an orb pressed.
#[test]
fn orb_attributes_follow_a_scepter_bought_after_the_orbs_were_pressed() {
    let mut fx = invoker(500);
    press(&mut fx, QUAS, Target::None);
    let before = stats_of(&fx.world, fx.hero).attributes.strength;
    grant_scepter(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Scepter, 1);
    let after = stats_of(&fx.world, fx.hero).attributes.strength;
    assert_eq!(
        after - before,
        Fixed::from_int(1),
        "Quas 8 grants 8 strength"
    );
}

/// Talent 13 doubles every orb instance: Quas pressed before it was learned regenerates as Quas
/// pressed after it does.
#[test]
fn orb_instances_follow_a_talent_learned_after_the_orbs_were_pressed() {
    let regen = |talent_first: bool| {
        let mut fx = invoker(500);
        fx.step(1);
        let base = stats_of(&fx.world, fx.hero).hp_regen;
        if talent_first {
            talent(&mut fx, 5);
        }
        for orb in [QUAS, QUAS, QUAS] {
            press(&mut fx, orb, Target::None);
        }
        let once = stats_of(&fx.world, fx.hero).hp_regen - base;
        if !talent_first {
            talent(&mut fx, 5);
            fx.step(1);
        }
        (once, stats_of(&fx.world, fx.hero).hp_regen - base)
    };
    let ((untalented, late), (_, early)) = (regen(false), regen(true));
    // Quas 7: hp_regen_per_instance 7 a second, three instances; the talent doubles it.
    assert_near(
        untalented,
        Fixed::from_ratio(21, 30),
        "untalented orb regeneration",
    );
    assert_near(
        late - untalented,
        Fixed::from_ratio(21, 30),
        "the talent doubles the instances",
    );
    assert_eq!(late, early, "as if the orbs were pressed after the talent");
}

/// Wex hastes 0.6% an instance at its first level: neither 0% nor 1%.
#[test]
fn a_wex_instance_hastes_by_six_tenths_of_a_percent() {
    let mut fx = HeroTestFixture::new(HeroId::INVOKER, 500);
    fx.set_level_and_skills(fx.hero, 25, [0, 1, 0]);
    let base = stats_of(&fx.world, fx.hero).move_speed;
    press(&mut fx, WEX, Target::None);
    let hasted = stats_of(&fx.world, fx.hero).move_speed;
    // To the rounding of a Fixed raw unit.
    let wanted = i64::from(base.raw) * 10_060 / 10_000;
    assert!(
        (i64::from(hasted.raw) - wanted).abs() <= 1,
        "{hasted:?} is {base:?} hasted by 0.6%"
    );
}

#[test]
fn invoke_without_three_orbs_does_nothing() {
    let mut fx = invoker(500);
    press(&mut fx, QUAS, Target::None);
    let epoch = fx.world.abilities.get(fx.hero).unwrap().layout_epoch();
    fx.order(
        0,
        Order::Cast {
            slot: AbilitySlot(INVOKE),
            target: Target::None,
        },
    );
    fx.step(1);
    assert_eq!(
        fx.world.abilities.get(fx.hero).unwrap().layout_epoch(),
        epoch
    );
    assert_eq!(invoke_cooldown(&fx.world, fx.hero), 0);
}

#[test]
fn a_rotated_out_spell_keeps_its_cooldown_when_invoked_again() {
    let mut fx = invoker(500);
    invoke(&mut fx, [QUAS, QUAS, QUAS]);
    let target = Target::Unit(wire_id(fx.foe));
    press(&mut fx, FRONT, target);
    fx.step(3);
    // 19 s, set when the 0.05 s cast point ends two ticks after the order tick; the press's
    // own step and the three after it leave two ticks of countdown before the read.
    let cooling = spell_cooldown(&fx.world, fx.hero, Ab::COLD_SNAP);
    assert_eq!(cooling, 19 * rules::TICKS_PER_SECOND - 2);
    invoke(&mut fx, [WEX, WEX, WEX]);
    invoke(&mut fx, [EXORT, EXORT, EXORT]);
    assert!(!hud(&fx.world, fx.hero).contains(&Ab::COLD_SNAP));
    fx.step(10);
    invoke(&mut fx, [QUAS, QUAS, QUAS]);
    // 34 ticks (two invokes of 8, a wait of 10 and a third invoke of 8) ran while it was hidden.
    let left = spell_cooldown(&fx.world, fx.hero, Ab::COLD_SNAP);
    assert_eq!(left, cooling - 34, "cooldown ran on while hidden");
}

#[test]
fn a_queued_click_on_a_rotated_slot_is_refused_after_invoke_moves_it() {
    let mut fx = invoker(500);
    invoke(&mut fx, [QUAS, QUAS, QUAS]);
    let epoch = fx.world.abilities.get(fx.hero).unwrap().layout_epoch();
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Hold);
    let queued = Command {
        slot: SlotId(0),
        unit: None,
        seq: 1,
        queue: true,
        order: Order::Cast {
            slot: AbilitySlot(FRONT),
            target: Target::Unit(wire_id(fx.foe)),
        },
    };
    fx.world.advance_checked(&[queued]);
    invoke(&mut fx, [WEX, WEX, WEX]);
    assert!(fx.world.abilities.get(fx.hero).unwrap().layout_epoch() > epoch);
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Stand);
    fx.world.advance_checked(&[]);
    assert!(
        fx.world
            .refused
            .iter()
            .any(|r| r.reason == RejectReason::EmptySlot)
    );
    assert!(
        !fx.has_effect(fx.foe, Ef::COLD_SNAP),
        "the stale click cast nothing"
    );
}

#[test]
fn cold_snap_freezes_again_on_damage_once_its_freeze_cooldown_passes() {
    let mut fx = invoker(500);
    invoke(&mut fx, [QUAS, QUAS, QUAS]);
    let target = Target::Unit(wire_id(fx.foe));
    press(&mut fx, FRONT, target);
    let damage = fx.step_hits_of(3, fx.foe, bota_proto::Inflictor::Ability(Ab::COLD_SNAP));
    assert!(fx.has_effect(fx.foe, Ef::COLD_SNAP));
    assert!(fx.wears(fx.foe, bota_core::ModifierKind::Stunned));
    // Cold Snap’s freeze damage of 76 Magical through 27% resistance.
    assert_eq!(damage, [56]);
    fx.step(30);
    let before = fx.hp(fx.foe);
    super::hero_harness::push_attack_hit(&mut fx.world, fx.hero, fx.foe, 50);
    fx.step(2);
    assert!(
        fx.wears(fx.foe, bota_core::ModifierKind::Stunned),
        "damage re-freezes"
    );
    assert!(
        before - fx.hp(fx.foe) > Fixed::from_int(50),
        "the freeze adds damage"
    );
}

#[test]
fn ghost_walk_hides_slows_nearby_enemies_and_breaks_on_attack() {
    let mut fx = invoker(300);
    invoke(&mut fx, [QUAS, QUAS, WEX]);
    press(&mut fx, FRONT, Target::None);
    fx.step(4);
    assert!(fx.has_effect(fx.hero, Ef::GHOST_WALK));
    assert!(stats_of(&fx.world, fx.hero).hides);
    assert!(fx.has_effect(fx.foe, Ef::GHOST_WALK_SLOW));
    press(&mut fx, QUAS, Target::None);
    assert!(
        fx.has_effect(fx.hero, Ef::GHOST_WALK),
        "an orb keeps the walk"
    );
    fx.world.reveal_from_attack(fx.hero, fx.foe);
    assert!(!fx.has_effect(fx.hero, Ef::GHOST_WALK));
}

#[test]
fn tornado_lifts_dispels_and_damages_on_landing() {
    let mut fx = invoker(600);
    invoke(&mut fx, [WEX, WEX, QUAS]);
    let hp0 = fx.hp(fx.foe);
    let target = at_foe(&fx);
    press(&mut fx, FRONT, target);
    fx.step(20);
    assert!(fx.has_effect(fx.foe, Ef::INVOKER_TORNADO), "lifted");
    assert_eq!(fx.hp(fx.foe), hp0, "no damage while airborne");
    let damage = fx.step_hits_of(90, fx.foe, bota_proto::Inflictor::Ability(Ab::TORNADO));
    assert!(!fx.has_effect(fx.foe, Ef::INVOKER_TORNADO));
    // Tornado lands for 50 + 315 Magical through 27% resistance.
    assert_eq!(damage, [267]);
    assert!(fx.world.invoker.is_idle());
}

#[test]
fn emp_burns_mana_after_its_delay_and_restores_the_caster() {
    let mut fx = invoker(400);
    invoke(&mut fx, [WEX, WEX, WEX]);
    let foe_mp = fx.world.mana.get(fx.foe).unwrap().mana;
    // Wex 7 burns up to 550: all of Pudge L1's smaller pool.
    assert!(foe_mp < Fixed::from_int(550), "{foe_mp}");
    let hp0 = fx.hp(fx.foe);
    let target = at_foe(&fx);
    press(&mut fx, FRONT, target);
    fx.step(3);
    let mine = fx.world.mana.get(fx.hero).unwrap().mana;
    fx.step(57);
    assert_eq!(
        fx.world.mana.get(fx.foe).unwrap().mana,
        foe_mp,
        "waits 2.9 s"
    );
    fx.step(40);
    let burned = foe_mp - fx.world.mana.get(fx.foe).unwrap().mana;
    assert!(
        burned > foe_mp - Fixed::ONE && burned <= foe_mp,
        "burned {burned} of {foe_mp}"
    );
    // Kept weak: 60% of the burned mana through 27%, and 25% of it back, are fractional
    // (held for W0).
    assert!(fx.hp(fx.foe) < hp0, "damage for the mana burned");
    assert!(
        fx.world.mana.get(fx.hero).unwrap().mana > mine,
        "a share comes back"
    );
}

/// Wex 7's E.M.P. burns 550 mana, for 60% of it as damage: `550 * 60` once overflowed before its
/// `/ 100`, stopping a debug build and capping a release one at 327.
#[test]
fn emp_on_a_thousand_mana_foe_burns_550_and_deals_sixty_percent_of_it() {
    let mut fx = invoker(400);
    for slot in 0..3 {
        super::hero_harness::give_item_key(&mut fx.world, fx.foe, slot, "item_soul_booster");
    }
    let foe_max = stats_of(&fx.world, fx.foe).max_mana;
    assert!(foe_max >= Fixed::from_int(1000), "{foe_max}");
    fx.world.mana.get_mut(fx.foe).unwrap().mana = foe_max;
    invoke(&mut fx, [WEX, WEX, WEX]);
    let target = at_foe(&fx);
    press(&mut fx, FRONT, target);
    fx.step(3);
    let foe = wire_id(fx.foe);
    let mut dealt = None;
    for _ in 0..97 {
        // Empty until the blast lands, so what it restores is all that is there after.
        fx.world.mana.get_mut(fx.hero).unwrap().mana = Fixed::ZERO;
        let events = fx.world.advance_trusted(&[]);
        dealt = events.iter().find_map(|event| match event {
            crate::game::Event::Fact {
                kind:
                    bota_proto::EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(bota_proto::Inflictor::Ability(Ab::EMP)),
                        ..
                    },
                ..
            } if *target == foe => Some(*amount),
            _ => None,
        });
        if dealt.is_some() {
            break;
        }
    }
    // Burned from a full pool, which then regenerates its tick.
    let burned = foe_max - fx.world.mana.get(fx.foe).unwrap().mana;
    assert!(
        burned > Fixed::from_int(549) && burned <= Fixed::from_int(550),
        "{burned}"
    );
    // With Pudge's 27% resistance, 330 magical damage takes 240.9 HP and reports 241.
    assert_eq!(dealt, Some(241));
    // A quarter of what was burned comes back, beside at most a tick of regeneration.
    let restored = fx.world.mana.get(fx.hero).unwrap().mana;
    let quarter = Fixed::from_int(550).scale_pct(25);
    assert!(
        restored >= quarter && restored < quarter + Fixed::ONE,
        "{restored}"
    );
}

#[test]
fn alacrity_adds_attack_speed_and_damage_by_wex_and_exort() {
    let mut fx = invoker(500);
    invoke(&mut fx, [WEX, WEX, EXORT]);
    let base = stats_of(&fx.world, fx.hero);
    let target = Target::Unit(wire_id(fx.hero));
    press(&mut fx, FRONT, target);
    fx.step(2);
    let now = stats_of(&fx.world, fx.hero);
    assert!(fx.has_effect(fx.hero, Ef::ALACRITY));
    // Wex and Exort at level 7: +82 attack speed and +82 damage.
    assert_eq!(now.damage - base.damage, 82);
    assert_eq!(now.attack_speed - base.attack_speed, Fixed::from_int(82));
}

#[test]
fn chaos_meteor_lands_rolls_and_burns() {
    let mut fx = invoker(500);
    invoke(&mut fx, [EXORT, EXORT, WEX]);
    let hp0 = fx.hp(fx.foe);
    let target = at_foe(&fx);
    press(&mut fx, FRONT, target);
    fx.step(30);
    assert_eq!(fx.hp(fx.foe), hp0, "still falling");
    fx.step(20);
    assert!(fx.hp(fx.foe) < hp0);
    assert!(fx.has_effect(fx.foe, Ef::CHAOS_METEOR_BURN));
}

#[test]
fn sun_strike_is_global_pure_and_split_between_heroes() {
    let mut fx = invoker(5000);
    invoke(&mut fx, [EXORT, EXORT, EXORT]);
    let second = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (5000, 50));
    let target = at_foe(&fx);
    press(&mut fx, FRONT, target);
    let events: Vec<_> = (0..55)
        .flat_map(|_| fx.world.advance_trusted(&[]))
        .collect();
    // Exort 7: 415 pure, split in two: 207.5 each.
    assert_eq!(hits_on(&events, fx.foe).collect::<Vec<_>>(), [207]);
    assert_eq!(hits_on(&events, second).collect::<Vec<_>>(), [207]);
}

/// Puts a Chasm Stone (+40 Area of Effect) on the Invoker and parks the foe `apart` units
/// east of `from`, holding.
fn chasm_stone_and_a_foe(fx: &mut HeroTestFixture, from: Vec2, apart: i32) {
    let stone = bota_proto::ItemId::CHASM_STONE;
    super::hero_harness::give_item(&mut fx.world, fx.hero, SlotId(0), stone);
    fx.world.refresh_stats();
    assert_eq!(fx.world.aoe_bonus_of(fx.hero), 40);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = from + Vec2::from_ints(apart, 0);
    fx.world.set_order(fx.foe, crate::game::UnitOrder::Hold);
}

fn hull_bound(fx: &HeroTestFixture, unit: Entity) -> i32 {
    fx.world
        .hull
        .get(unit)
        .map_or(0, |hull| hull.bound.to_int())
}

/// Sun Strike's `area_of_effect` (175) is marked `affected_by_aoe_increase`: a Chasm Stone
/// widens it once, to 215, and the area query never widens it again.
#[test]
fn sun_strike_widens_its_radius_once_for_a_chasm_stone() {
    for (past_widened, struck) in [(-20, true), (20, false)] {
        let mut fx = invoker(3000);
        let strike = fx.mid + Vec2::from_ints(0, 600);
        let apart = 175 + 40 + hull_bound(&fx, fx.foe) + past_widened;
        chasm_stone_and_a_foe(&mut fx, strike, apart);
        invoke(&mut fx, [EXORT, EXORT, EXORT]);
        let hp0 = fx.hp(fx.foe);
        press(&mut fx, FRONT, Target::Pos(strike));
        fx.step(70);
        assert_eq!(
            fx.hp(fx.foe) < hp0,
            struck,
            "{past_widened} past the widened edge"
        );
    }
}

/// Ghost Walk's `area_of_effect` (450) is not marked `affected_by_aoe_increase`: no AoE
/// bonus widens it.
#[test]
fn ghost_walk_radius_is_never_widened() {
    for (past_edge, slowed) in [(-20, true), (20, false)] {
        let mut fx = invoker(3000);
        let walker = fx.pos(fx.hero);
        let apart = 450 + hull_bound(&fx, fx.foe) + past_edge;
        chasm_stone_and_a_foe(&mut fx, walker, apart);
        invoke(&mut fx, [QUAS, QUAS, WEX]);
        press(&mut fx, FRONT, Target::None);
        fx.step(15);
        let wears = fx.has_effect(fx.foe, Ef::GHOST_WALK_SLOW);
        assert_eq!(wears, slowed, "{past_edge} past the unwidened edge");
    }
}

#[test]
fn forge_spirit_replaces_the_old_spirits_and_melts_armor() {
    let mut fx = invoker(400);
    invoke(&mut fx, [EXORT, EXORT, QUAS]);
    press(&mut fx, FRONT, Target::None);
    fx.step(3);
    let spirits = |w: &World, owner| {
        w.timed_summons
            .iter()
            .filter(|s| s.owner == owner && s.ability == Ab::FORGE_SPIRIT)
            .map(|s| s.entity)
            .collect::<Vec<_>>()
    };
    let first = spirits(&fx.world, fx.hero);
    assert_eq!(first.len(), 2, "Quas and Exort 7 make two spirits");
    fx.world
        .abilities
        .get_mut(fx.hero)
        .unwrap()
        .slots
        .iter_mut()
        .for_each(|held| {
            if held.id == Ab::FORGE_SPIRIT {
                held.cooldown = 0;
            }
        });
    refill(&mut fx);
    press(&mut fx, FRONT, Target::None);
    fx.step(3);
    let second = spirits(&fx.world, fx.hero);
    assert_eq!(second.len(), 2);
    assert!(first.iter().all(|old| !fx.world.entities.contains(*old)));
    let armor = stats_of(&fx.world, fx.foe).armor;
    super::hero_harness::push_attack_hit(&mut fx.world, second[0], fx.foe, 30);
    fx.step(1);
    assert!(fx.has_effect(fx.foe, Ef::MELTING_STRIKE));
    // Exort 7: armor_per_attack 1.4, one attack.
    assert_near(
        armor - stats_of(&fx.world, fx.foe).armor,
        Fixed::from_ratio(14, 10),
        "Melting Strike takes armor per attack",
    );
}

#[test]
fn ice_wall_slows_and_burns_enemies_on_it() {
    let mut fx = invoker(200);
    invoke(&mut fx, [QUAS, QUAS, EXORT]);
    let facing = bota_core::facing_towards(fx.pos(fx.hero), fx.pos(fx.foe));
    fx.world.transform.get_mut(fx.hero).unwrap().facing = facing;
    press(&mut fx, FRONT, Target::None);
    let damage = fx.step_hits_of(20, fx.foe, bota_proto::Inflictor::Ability(Ab::ICE_WALL));
    assert!(fx.has_effect(fx.foe, Ef::ICE_WALL_SLOW));
    // Ice Wall deals 33 Magical per beat through 27% resistance.
    assert_eq!(damage, [25; 2]);
}

#[test]
fn deafening_blast_damages_knocks_back_and_disarms() {
    let mut fx = invoker(400);
    invoke(&mut fx, [QUAS, WEX, EXORT]);
    let at0 = fx.pos(fx.foe);
    let target = at_foe(&fx);
    press(&mut fx, FRONT, target);
    // Deafening Blast deals 310 Magical through 27% resistance.
    assert_eq!(
        fx.step_hits_of(
            20,
            fx.foe,
            bota_proto::Inflictor::Ability(Ab::DEAFENING_BLAST)
        ),
        [227]
    );
    assert!(fx.has_effect(fx.foe, Ef::DEAFENING_BLAST_DISARM));
    assert!(fx.pos(fx.foe).x > at0.x, "pushed away from Invoker");
}

fn talent(fx: &mut HeroTestFixture, slot: u8) {
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(slot)));
    fx.world.refresh_stats();
}

/// The order that chooses `option` of Invoker's numbered Scepter or Shard upgrade.
fn choice(upgrade: UpgradeKind, option: u8) -> Order {
    Order::ChooseUpgrade { upgrade, option }
}

/// Chooses `option` of Invoker's numbered Scepter or Shard upgrade as its player does, through
/// an order the server admits.
#[track_caller]
fn choose(fx: &mut HeroTestFixture, upgrade: UpgradeKind, option: u8) {
    let order = choice(upgrade, option);
    fx.world
        .validate_order(SlotId(0), None, &order)
        .unwrap_or_else(|reason| panic!("{upgrade:?} option {option} refused: {reason:?}"));
    fx.order(0, order);
    fx.step(1);
}

/// What the server tells of the choice `order` makes now.
fn refusal(fx: &HeroTestFixture, upgrade: UpgradeKind, option: u8) -> Option<RejectReason> {
    fx.world
        .validate_order(SlotId(0), None, &choice(upgrade, option))
        .err()
}

/// Build 6997 numbers Invoker's Scepter upgrades (`ScepterUpgradeID`): Quas and Ice Wall are
/// option 1, Wex and Tornado option 2, Exort and Cataclysm option 3. One Scepter plays one.
#[test]
fn a_scepter_raises_only_the_orb_of_the_option_played() {
    let mut fx = invoker(500);
    let data = &bota_core::heroes::invoker::data::INVOKER_SUN_STRIKE_V;
    assert_eq!(fx.world.orb_level(fx.hero, Ab::EXORT), 7);
    assert_eq!(fx.world.invoked_value(fx.hero, &data.damage).int(), 415);
    grant_scepter(&mut fx.world, fx.hero);
    let levels = ORB_IDS.map(|orb| fx.world.orb_level(fx.hero, orb));
    assert_eq!(levels, [7, 7, 7], "no option plays before one is chosen");
    assert_eq!(fx.world.invoked_value(fx.hero, &data.damage).int(), 415);
    choose(&mut fx, UpgradeKind::Scepter, 1);
    let levels = ORB_IDS.map(|orb| fx.world.orb_level(fx.hero, orb));
    assert_eq!(levels, [8, 7, 7]);
    let mut exort = invoker(500);
    grant_scepter(&mut exort.world, exort.hero);
    choose(&mut exort, UpgradeKind::Scepter, 3);
    let levels = ORB_IDS.map(|orb| exort.world.orb_level(exort.hero, orb));
    assert_eq!(levels, [7, 7, 8]);
    assert_eq!(
        exort.world.invoked_value(exort.hero, &data.damage).int(),
        455
    );
}

#[test]
fn one_scepter_and_one_shard_grant_one_numbered_upgrade_each_not_all_three() {
    let mut fx = invoker(500);
    grant_scepter(&mut fx.world, fx.hero);
    grant_shard(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Scepter, 1);
    choose(&mut fx, UpgradeKind::Shard, 1);
    let d = &bota_core::heroes::invoker::data::INVOKER_ICE_WALL_V;
    assert!(
        fx.world.invoked_value(fx.hero, &d.root_duration).0 > 0,
        "option 1"
    );
    let sun = &bota_core::heroes::invoker::data::INVOKER_SUN_STRIKE_V;
    assert_eq!(
        fx.world.invoked_value(fx.hero, &sun.cataclysm_count).int(),
        0
    );
    let tornado = &bota_core::heroes::invoker::data::INVOKER_TORNADO_V;
    assert_eq!(
        fx.world
            .invoked_value(fx.hero, &tornado.twister_damage)
            .int(),
        0
    );
    let walk = &bota_core::heroes::invoker::data::INVOKER_GHOST_WALK_V;
    assert_eq!(
        fx.world
            .invoked_value(fx.hero, &walk.apply_ice_wall_debuff)
            .int(),
        1
    );
    let emp = &bota_core::heroes::invoker::data::INVOKER_EMP_V;
    assert_eq!(fx.world.invoked_value(fx.hero, &emp.drag_speed).int(), 0);
    assert_eq!(
        fx.world
            .invoked_value(fx.hero, &sun.create_forged_spirit_on_hero_damage)
            .int(),
        0
    );
}

#[test]
fn an_upgrade_option_is_chosen_once_for_good() {
    let mut fx = invoker(500);
    grant_scepter(&mut fx.world, fx.hero);
    grant_shard(&mut fx.world, fx.hero);
    assert_eq!(
        refusal(&fx, UpgradeKind::Scepter, 4),
        Some(RejectReason::InvalidUpgradeOption),
        "three options"
    );
    assert_eq!(
        refusal(&fx, UpgradeKind::Scepter, 0),
        Some(RejectReason::InvalidUpgradeOption),
        "options count from 1"
    );
    choose(&mut fx, UpgradeKind::Scepter, 2);
    assert_eq!(
        refusal(&fx, UpgradeKind::Scepter, 3),
        Some(RejectReason::NoUpgradeToChoose),
        "never changed"
    );
    choose(&mut fx, UpgradeKind::Shard, 3);
    let held = (core::num::NonZeroU8::new(2), core::num::NonZeroU8::new(3));
    assert_eq!(fx.world.upgrade_options(fx.hero), held);
    fx.world.teardown_invoker(fx.hero);
    assert!(fx.world.invoker.choices.is_empty());
}

#[test]
fn an_upgrade_the_hero_does_not_hold_has_no_option_to_choose() {
    let mut fx = invoker(500);
    assert_eq!(
        refusal(&fx, UpgradeKind::Scepter, 1),
        Some(RejectReason::NoUpgradeToChoose)
    );
    grant_shard(&mut fx.world, fx.hero);
    assert_eq!(
        refusal(&fx, UpgradeKind::Scepter, 1),
        Some(RejectReason::NoUpgradeToChoose),
        "the Shard is held, the Scepter is not"
    );
    assert_eq!(refusal(&fx, UpgradeKind::Shard, 1), None);
}

#[test]
fn a_hero_whose_upgrades_offer_no_numbered_options_has_nothing_to_choose() {
    let mut fx = HeroTestFixture::new(HeroId::MEEPO, 500);
    grant_scepter(&mut fx.world, fx.hero);
    grant_shard(&mut fx.world, fx.hero);
    assert!(fx.world.has_scepter(fx.hero), "in effect at once");
    assert!(fx.world.has_shard(fx.hero), "in effect at once");
    assert_eq!(
        refusal(&fx, UpgradeKind::Scepter, 1),
        Some(RejectReason::NoUpgradeToChoose)
    );
    assert_eq!(
        refusal(&fx, UpgradeKind::Shard, 1),
        Some(RejectReason::NoUpgradeToChoose)
    );
}

/// Dota 7.42a (build 6997, probed on a server): an Invoker holding the Scepter item or the Shard
/// item has `HasScepter()` false, and each item carries a modifier that waits for the choice,
/// until the hero picks an option. The purchase alone does nothing. The choice, an order of the
/// player, brings the upgrade into effect and the view tells which option it is; what each option
/// sets is pinned by `each_scepter_and_shard_option_sets_exactly_the_values_the_client_shows`.
#[test]
fn purchased_upgrades_do_nothing_for_invoker_until_the_option_is_chosen() {
    let mut fx = invoker(500);
    purchase_upgrade(&mut fx.world, fx.hero, bota_core::SCEPTER_ITEM);
    purchase_shard(&mut fx.world, fx.hero);
    assert!(fx.world.holds_scepter(fx.hero), "the item is in the bag");
    assert!(fx.world.holds_shard(fx.hero), "the Shard waits in the bag");
    assert!(!fx.world.has_scepter(fx.hero));
    assert!(!fx.world.has_shard(fx.hero));
    let levels = ORB_IDS.map(|orb| fx.world.orb_level(fx.hero, orb));
    assert_eq!(levels, [7, 7, 7], "a held Scepter raises no orb");
    let view = fx.world.view(Team::Radiant);
    let own = view.player(SlotId(0)).unwrap();
    assert_eq!(own.scepter_active, Some(false), "HasScepter is false");
    let upgrades = own.upgrades.expect("the own seat's upgrades");
    assert!(
        !upgrades.shard,
        "the Shard is not consumed before the choice"
    );
    assert_eq!((upgrades.scepter_option, upgrades.shard_option), (0, 0));
    choose(&mut fx, UpgradeKind::Scepter, 2);
    choose(&mut fx, UpgradeKind::Shard, 3);
    assert!(fx.world.has_scepter(fx.hero));
    assert!(fx.world.has_shard(fx.hero));
    let levels = ORB_IDS.map(|orb| fx.world.orb_level(fx.hero, orb));
    assert_eq!(levels, [7, 8, 7], "option 2 raises Wex");
    let view = fx.world.view(Team::Radiant);
    let own = view.player(SlotId(0)).unwrap();
    assert_eq!(own.scepter_active, Some(true));
    let upgrades = own.upgrades.expect("the own seat's upgrades");
    assert_eq!((upgrades.scepter_option, upgrades.shard_option), (2, 3));
}

/// The bag slots the hero's waiting Shard occupies.
fn shard_slots(fx: &HeroTestFixture) -> Vec<usize> {
    let bag = fx.world.inventory.get(fx.hero).expect("a bag");
    (0..bag.slots.len())
        .filter(|&at| bag.slots[at].is_some_and(|stack| stack.id == bota_core::SHARD_ITEM))
        .collect()
}

/// Dota 7.42a (build 6997), real client: an Invoker bought the Shard through the shop at the home
/// shop with an empty bag. It sat in slot 0 under `modifier_item_aghanims_shard_wait_for_upgrade_
/// selected` with its values untouched, until the option was chosen; then it was gone and
/// `modifier_item_aghanims_shard` stood.
#[test]
fn a_bought_shard_waits_in_its_bag_slot_until_the_option_is_chosen() {
    let mut fx = invoker(500);
    purchase_shard(&mut fx.world, fx.hero);
    assert_eq!(shard_slots(&fx), [0], "the first free slot");
    fx.step(300);
    assert_eq!(shard_slots(&fx), [0], "the wait has no end of its own");
    assert!(fx.world.holds_shard(fx.hero));
    assert!(!fx.world.has_shard(fx.hero), "it does nothing yet");
    let own = fx
        .world
        .view(Team::Radiant)
        .player(SlotId(0))
        .unwrap()
        .clone();
    let upgrades = own.upgrades.expect("the own seat's upgrades");
    assert!(!upgrades.shard, "not consumed");
    choose(&mut fx, UpgradeKind::Shard, 2);
    assert!(shard_slots(&fx).is_empty(), "the choice consumes the item");
    assert!(fx.world.has_shard(fx.hero));
    let own = fx
        .world
        .view(Team::Radiant)
        .player(SlotId(0))
        .unwrap()
        .clone();
    let upgrades = own.upgrades.expect("the own seat's upgrades");
    assert!(upgrades.shard, "consumed");
    assert_eq!(upgrades.shard_option, 2);
}

/// Dota 7.42a (build 6997), real client: bought by an Invoker 2800 units from the fountain, outside
/// every shop, the Shard still took bag slot 0 under its wait, not the stash.
#[test]
fn a_shard_bought_far_from_every_shop_takes_the_bag_slot_not_the_stash() {
    let mut fx = invoker(500);
    let item = bota_core::SHARD_ITEM;
    let stock = bota_core::item_def(item).and_then(|def| def.stock).unwrap();
    fx.world.advance_shop_stock(stock.opens_ticks);
    fx.world.seats[0].gold = 100_000;
    assert!(
        !fx.world.at_shop(fx.hero),
        "the arena is away from the shops"
    );
    assert!(fx.world.buy(SlotId(0), item, &mut Vec::new()));
    assert_eq!(shard_slots(&fx), [0]);
    assert!(
        fx.world.seats[0].stash.held().next().is_none(),
        "not the stash"
    );
    assert!(fx.world.holds_shard(fx.hero) && !fx.world.has_shard(fx.hero));
}

#[test]
fn a_second_shard_is_refused_while_the_first_waits_for_its_option() {
    let mut fx = invoker(500);
    purchase_shard(&mut fx.world, fx.hero);
    let shard = bota_core::SHARD_ITEM;
    assert_eq!(
        fx.world
            .validate_order(SlotId(0), None, &Order::Buy { item: shard }),
        Err(RejectReason::ItemRestricted)
    );
    choose(&mut fx, UpgradeKind::Shard, 1);
    assert_eq!(
        fx.world
            .validate_order(SlotId(0), None, &Order::Buy { item: shard }),
        Err(RejectReason::ItemRestricted),
        "nor once it is consumed"
    );
}

/// The client's own check of an order, as its view shows the hero.
fn client_verdict(fx: &HeroTestFixture, order: Order) -> bota_client_core::order_legality::Verdict {
    let view = fx.world.view(Team::Radiant);
    let player = &view.players[0];
    bota_client_core::order_legality::OrderContext::new(
        &view,
        player,
        fx.world.map,
        fx.world.rules,
        bota_core::Catalogue::FULL,
        true,
    )
    .check(None, order, false)
}

#[test]
fn the_client_reads_a_waiting_shard_as_held_and_a_second_as_refused() {
    use bota_client_core::order_legality::Verdict;
    let mut fx = invoker(500);
    assert_eq!(
        client_verdict(&fx, choice(UpgradeKind::Shard, 1)),
        Verdict::Illegal(RejectReason::NoUpgradeToChoose),
        "none held"
    );
    purchase_shard(&mut fx.world, fx.hero);
    assert_eq!(
        client_verdict(&fx, choice(UpgradeKind::Shard, 1)),
        Verdict::Legal,
        "the waiting item is held"
    );
    assert_eq!(
        client_verdict(
            &fx,
            Order::Buy {
                item: bota_core::SHARD_ITEM
            }
        ),
        Verdict::Illegal(RejectReason::ItemRestricted)
    );
    choose(&mut fx, UpgradeKind::Shard, 1);
    assert_eq!(
        client_verdict(&fx, choice(UpgradeKind::Shard, 2)),
        Verdict::Illegal(RejectReason::NoUpgradeToChoose),
        "chosen for good"
    );
}

#[test]
fn scepter_cataclysm_strikes_beside_every_enemy_hero_on_a_long_cooldown() {
    let mut fx = invoker(3000);
    grant_scepter(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Scepter, 3);
    invoke(&mut fx, [EXORT, EXORT, EXORT]);
    fx.spawn_seated(2, Team::Dire, HeroId::AXE, (-4000, 0));
    let target = Target::Unit(wire_id(fx.hero));
    press(&mut fx, FRONT, target);
    let left = peak_cooldown(&mut fx, Ab::SUN_STRIKE, 2);
    assert_eq!(
        fx.world.invoker.blasts.len(),
        4,
        "two strikes for each of two heroes"
    );
    assert_eq!(left, 90 * rules::TICKS_PER_SECOND, "Cataclysm's 90s");
}

#[test]
fn scepter_ice_wall_roots_a_unit_that_stays_in_it() {
    let mut fx = invoker(200);
    grant_scepter(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Scepter, 1);
    invoke(&mut fx, [QUAS, QUAS, EXORT]);
    let facing = bota_core::facing_towards(fx.pos(fx.hero), fx.pos(fx.foe));
    fx.world.transform.get_mut(fx.hero).unwrap().facing = facing;
    press(&mut fx, FRONT, Target::None);
    fx.step(60);
    assert!(!fx.wears(fx.foe, bota_core::ModifierKind::Rooted));
    fx.step(30);
    assert!(
        fx.wears(fx.foe, bota_core::ModifierKind::Rooted),
        "2.5 s in the wall roots"
    );
}

#[test]
fn scepter_tornado_leaves_twisters_along_its_path() {
    let mut fx = invoker(1500);
    grant_scepter(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Scepter, 2);
    invoke(&mut fx, [WEX, WEX, QUAS]);
    let target = at_foe(&fx);
    press(&mut fx, FRONT, target);
    fx.step(30);
    let twisters = fx
        .world
        .owned_effects
        .records
        .ground_zones
        .iter()
        .filter(|z| z.ability == Ab::TORNADO)
        .count();
    assert!(twisters >= 2, "one every 300 units: {twisters}");
}

#[test]
fn shard_emp_drags_enemies_toward_its_centre_and_burns_harder() {
    let mut fx = invoker(400);
    grant_shard(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Shard, 2);
    let data = &bota_core::heroes::invoker::data::INVOKER_EMP_V;
    assert_eq!(
        fx.world
            .invoked_value(fx.hero, &data.damage_per_mana_pct)
            .int(),
        90
    );
    invoke(&mut fx, [WEX, WEX, WEX]);
    fx.world.set_order(fx.foe, crate::game::UnitOrder::Hold);
    let centre = fx.pos(fx.foe) + Vec2::from_ints(300, 0);
    let before = fx.pos(fx.foe);
    press(&mut fx, FRONT, Target::Pos(centre));
    fx.step(30);
    assert!(fx.pos(fx.foe).x > before.x, "pulled toward the centre");
}

#[test]
fn shard_sun_strike_forges_a_spirit_where_it_hurts_a_hero() {
    let mut fx = invoker(2000);
    grant_shard(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Shard, 3);
    invoke(&mut fx, [EXORT, EXORT, EXORT]);
    let target = at_foe(&fx);
    press(&mut fx, FRONT, target);
    fx.step(60);
    let spirits = fx
        .world
        .timed_summons
        .iter()
        .filter(|s| s.ability == Ab::FORGE_SPIRIT)
        .count();
    assert_eq!(spirits, 1);
}

#[test]
fn shard_ghost_walk_chills_nearby_enemies_with_ice_wall() {
    let mut fx = invoker(300);
    grant_shard(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Shard, 1);
    invoke(&mut fx, [QUAS, QUAS, WEX]);
    let hp0 = fx.hp(fx.foe);
    press(&mut fx, FRONT, Target::None);
    fx.step(40);
    assert!(fx.has_effect(fx.foe, Ef::ICE_WALL_SLOW));
    assert!(fx.hp(fx.foe) < hp0);
}

#[test]
fn talents_shorten_cold_snap_and_double_orb_instances() {
    let mut fx = invoker(500);
    let base_regen = {
        press(&mut fx, QUAS, Target::None);
        stats_of(&fx.world, fx.hero).hp_regen
    };
    talent(&mut fx, 2);
    talent(&mut fx, 5);
    invoke(&mut fx, [QUAS, QUAS, QUAS]);
    // One Quas 7 instance gave 7 HP a second; three doubled by the talent give 42.
    assert_near(
        stats_of(&fx.world, fx.hero).hp_regen - base_regen,
        Fixed::from_ratio(42 - 7, 30),
        "three doubled Quas instances",
    );
    let target = Target::Unit(wire_id(fx.foe));
    press(&mut fx, FRONT, target);
    let left = peak_cooldown(&mut fx, Ab::COLD_SNAP, 2);
    assert_eq!(left, 13 * rules::TICKS_PER_SECOND, "19 s less 6");
}

#[test]
fn level_25_talents_send_more_meteors_and_a_radial_blast() {
    let mut fx = invoker(500);
    fx.set_level_and_skills(fx.hero, 30, [7, 7, 7]);
    talent(&mut fx, 6);
    talent(&mut fx, 7);
    invoke(&mut fx, [EXORT, EXORT, WEX]);
    let target = at_foe(&fx);
    press(&mut fx, FRONT, target);
    fx.step(2);
    assert_eq!(fx.world.invoker.fronts.len(), 3, "three Chaos Meteors");
    fx.world.invoker.fronts.clear();
    refill(&mut fx);
    invoke(&mut fx, [QUAS, WEX, EXORT]);
    let foe = fx.foe;
    fx.world.transform.get_mut(foe).unwrap().pos = fx.mid + Vec2::from_ints(100, 0);
    let target = at_foe(&fx);
    let command = crate::game::Command {
        slot: SlotId(0),
        unit: None,
        seq: 0,
        queue: false,
        order: Order::Cast {
            slot: AbilitySlot(FRONT),
            target,
        },
    };
    let mut early = fx.world.advance_trusted(&[command]);
    early.extend((0..3).flat_map(|_| fx.world.step()));
    assert_eq!(
        fx.world.invoker.fronts.len(),
        12,
        "Deafening Blast all around"
    );
    let hits = early.into_iter().chain((0..40).flat_map(|_| fx.world.step()))
        .filter(|event| matches!(event.kind(),
        bota_proto::EventKind::Damaged { target, inflictor: Some(bota_proto::Inflictor::Ability(Ab::DEAFENING_BLAST)), .. }
            if target == wire_id(foe)
    )).count();
    assert_eq!(hits, 1, "overlapping radial fronts share a single hit");
}

#[test]
fn a_drafted_invoke_works_with_the_orbs_its_drafter_holds() {
    let mut fx = HeroTestFixture::drafted(
        [Ab::QUAS, Ab::BERSERKERS_CALL, Ab::BATTLE_HUNGER],
        Ab::INVOKE,
    );
    let shown = hud(&fx.world, fx.hero);
    assert_eq!(shown[3..6], [Ab::EMPTY, Ab::EMPTY, Ab::INVOKE]);
    assert!(shown.len() <= MAX_ABILITY_SLOTS);
    let quas = fx.draft_slot(Ab::QUAS);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots
        .iter_mut()
        .filter(|held| held.id == Ab::QUAS)
        .for_each(|held| held.level = 4);
    fx.world.level.insert(fx.hero, crate::game::Level(10));
    for _ in 0..3 {
        fx.draft_order(Order::Cast {
            slot: AbilitySlot(quas),
            target: Target::None,
        });
        fx.step(1);
    }
    fx.draft_order(Order::Cast {
        slot: AbilitySlot(INVOKE),
        target: Target::None,
    });
    fx.step(1);
    assert_eq!(hud(&fx.world, fx.hero)[3], Ab::COLD_SNAP);
    let foe = wire_id(fx.foe);
    fx.draft_order(Order::Cast {
        slot: AbilitySlot(FRONT),
        target: Target::Unit(foe),
    });
    fx.step(5);
    assert!(fx.has_effect(fx.foe, Ef::COLD_SNAP));
}

#[test]
fn every_running_spell_ticks_under_the_kit_gate_oracle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut fx = invoker(500);
        for orbs in [[QUAS, QUAS, QUAS], [WEX, WEX, WEX], [QUAS, WEX, EXORT]] {
            invoke(&mut fx, orbs);
            refill(&mut fx);
            let target = if orbs[0] == QUAS && orbs[1] == QUAS {
                Target::Unit(wire_id(fx.foe))
            } else {
                at_foe(&fx)
            };
            press(&mut fx, FRONT, target);
            fx.step(5);
        }
        fx.step(200);
        assert!(fx.world.invoker.is_idle());
        fx.world.assert_carrier_index();
    });
}

/// Kills the seat-0 hero with a blow from `killer` and stands it up again at the arena.
pub(super) fn die_and_respawn(fx: &mut HeroTestFixture, killer: Entity) {
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::ONE;
    super::hero_harness::push_attack_hit(&mut fx.world, killer, fx.hero, 500);
    fx.step(2);
    assert!(!fx.world.alive(fx.hero), "the blow kills");
    fx.world.seats[0].respawn_left = 1;
    fx.world.raise_fallen_hero(0, fx.mid);
    fx.world.refresh_stats();
}

#[test]
fn orb_attributes_and_instances_outlive_death_and_respawn() {
    let mut fx = invoker(500);
    for orb in [QUAS, QUAS, WEX] {
        press(&mut fx, orb, Target::None);
    }
    let before = stats_of(&fx.world, fx.hero);
    let foe = fx.foe;
    die_and_respawn(&mut fx, foe);
    let after = stats_of(&fx.world, fx.hero);
    assert_eq!(
        after.attributes, before.attributes,
        "orb levels keep their attributes"
    );
    assert_eq!(
        after.hp_regen, before.hp_regen,
        "Quas instances keep their regeneration"
    );
    assert_eq!(
        after.attack_speed, before.attack_speed,
        "the Wex instance keeps its speed"
    );
    assert!(fx.has_effect(fx.hero, Ef::INVOKER_QUAS_INSTANCE));
    assert_eq!(fx.world.invoker.ring(fx.hero).unwrap().counts(), [2, 1, 0]);
}

#[test]
fn cooldown_rate_shortens_invoke_and_cataclysm_and_wtf_zeroes_them() {
    let mut fx = invoker(3000);
    let octarine = bota_proto::ItemId::OCTARINE_CORE;
    super::hero_harness::give_item(&mut fx.world, fx.hero, SlotId(0), octarine);
    grant_scepter(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Scepter, 3);
    invoke(&mut fx, [QUAS, WEX, EXORT]);
    // 7 s less 0.3 s for each of the 22 orb levels (the Scepter's Exort level counts), then
    // Octarine's rate; one tick has run.
    let base = bota_core::Ms(400).ticks();
    assert_eq!(
        invoke_cooldown(&fx.world, fx.hero) + 1,
        fx.world.cooldown_after_rate(fx.hero, base)
    );
    assert!(fx.world.cooldown_after_rate(fx.hero, base) < base);
    invoke(&mut fx, [EXORT, EXORT, EXORT]);
    let target = Target::Unit(wire_id(fx.hero));
    press(&mut fx, FRONT, target);
    let left = peak_cooldown(&mut fx, Ab::SUN_STRIKE, 2);
    // Octarine Core's `bonus_cooldown` 20%: 90 s to 72.
    assert_eq!(
        left,
        72 * rules::TICKS_PER_SECOND,
        "Cataclysm under Octarine"
    );
    fx.world.wtf = true;
    invoke(&mut fx, [QUAS, QUAS, QUAS]);
    assert_eq!(invoke_cooldown(&fx.world, fx.hero), 0);
}

/// A Rubick 600 units west of the Invoker, ready to steal from it.
fn thief(fx: &mut HeroTestFixture) -> Entity {
    let rubick = fx.spawn_seated(2, Team::Dire, HeroId::RUBICK, (-600, 0));
    fx.set_level_and_skills(rubick, 18, [4, 4, 4, 3, 1, 1, 1]);
    fx.step(1);
    rubick
}

fn exort_rank(world: &mut World, unit: Entity, rank: u8) {
    let book = world.abilities.get_mut(unit).unwrap();
    let exort = book.slots.iter_mut().find(|held| held.id == Ab::EXORT);
    exort.unwrap().level = rank;
}

/// A stolen Sun Strike keeps the donor's orb levels as they were at Spell Steal's cast: the
/// donor's Exort changing while the essence flies, or after it lands, changes none of it.
#[test]
fn a_stolen_invoked_spell_keeps_the_donors_orbs_from_the_cast() {
    let mut fx = invoker(3000);
    let rubick = thief(&mut fx);
    fx.world.rubick.sources.push(crate::game::StealSource {
        caster: fx.hero,
        ability: Ab::SUN_STRIKE,
        level: 1,
    });
    let max = stats_of(&fx.world, rubick).max_mana;
    fx.world.mana.get_mut(rubick).unwrap().mana = max;
    let steal = Target::Unit(wire_id(fx.hero));
    assert!(fx.world.begin_ability(rubick, AbilitySlot(3), steal));
    fx.step(2);
    assert_eq!(fx.world.rubick.flights.len(), 1, "the essence flies");
    exort_rank(&mut fx.world, fx.hero, 1);
    fx.step(45);
    assert!(fx.world.rubick.flights.is_empty());
    let damage = &bota_core::heroes::invoker::data::INVOKER_SUN_STRIKE_V.damage;
    assert_eq!(fx.world.invoked_value(rubick, damage).int(), 415);
    exort_rank(&mut fx.world, fx.hero, 7);
    exort_rank(&mut fx.world, fx.hero, 2);
    fx.step(1);
    assert_eq!(fx.world.invoked_value(rubick, damage).int(), 415);
    assert_eq!(
        fx.world.carried_level(rubick, Ab::EXORT),
        0,
        "no orb is stolen"
    );
}

#[test]
fn alacrity_on_a_forged_spirit_is_accepted_by_client_and_applied_by_server() {
    use bota_client_core::order_legality::{OrderContext, Verdict};

    let mut fx = invoker(700);
    invoke(&mut fx, [EXORT, EXORT, QUAS]);
    press(&mut fx, FRONT, Target::None);
    fx.step(3);
    let spirit = fx
        .world
        .timed_summons
        .iter()
        .find(|summon| summon.owner == fx.hero && summon.ability == Ab::FORGE_SPIRIT)
        .expect("Forge Spirit was cast")
        .entity;
    refill(&mut fx);
    invoke(&mut fx, [WEX, WEX, EXORT]);
    let order = Order::Cast {
        slot: fx.projected_slot(Ab::ALACRITY),
        target: Target::Unit(wire_id(spirit)),
    };
    let view = fx.world.view(Team::Radiant);
    let player = &view.players[0];
    assert_eq!(
        view.unit(wire_id(spirit)).unwrap().kind,
        bota_proto::UnitKind::Summon
    );
    let verdict = OrderContext::new(
        &view,
        player,
        fx.world.map,
        fx.world.rules,
        bota_core::Catalogue::FULL,
        true,
    )
    .check(None, order, false);
    let before = stats_of(&fx.world, spirit);
    fx.draft_order(order);
    fx.step(2);
    let after = stats_of(&fx.world, spirit);
    // KV allows a friendly basic unit. Wex and Exort 7 each grant +82.
    assert_eq!(
        (
            verdict,
            after.damage - before.damage,
            after.attack_speed - before.attack_speed
        ),
        (Verdict::Legal, 82, Fixed::from_int(82))
    );
}

/// The orbs' levels as the view of the hero shows them: the level it casts at and the highest it
/// can reach.
fn orb_rows(fx: &HeroTestFixture) -> [(Option<u8>, u8); 3] {
    let view = fx.world.view(Team::Radiant);
    let hero = view.unit(wire_id(fx.hero)).expect("own hero");
    ORB_IDS.map(|orb| {
        let row = hero
            .abilities
            .iter()
            .find(|ability| ability.id == orb)
            .expect("an orb on the bar");
        (row.level, row.max_level)
    })
}

fn drop_scepter(fx: &mut HeroTestFixture) {
    let scepter = bota_core::SCEPTER_ITEM;
    let bag = fx.world.inventory.get(fx.hero).expect("a bag");
    let at = bag
        .slots
        .iter()
        .position(|held| held.is_some_and(|stack| stack.id == scepter))
        .expect("the Scepter is in the bag");
    let slot = bota_proto::ItemSlot(at as u8);
    fx.order(
        0,
        Order::Put {
            slot,
            target: Target::None,
        },
    );
    fx.step(2);
}

fn take_up_the_dropped_scepter(fx: &mut HeroTestFixture) {
    let loot = fx.world.view(Team::Radiant).loot[0].id;
    fx.order(
        0,
        Order::Take {
            target: Target::Unit(loot),
        },
    );
    fx.step(60);
}

/// Dota 7.42a (build 6997), real client, Scepter option 3 (Exort), orbs at 7: the chosen orb reads
/// 8 of 9 and Cataclysm strikes twice; nothing reads that before the choice.
#[test]
fn the_view_shows_the_chosen_scepter_orb_one_level_and_one_maximum_higher() {
    let mut fx = invoker(500);
    grant_scepter(&mut fx.world, fx.hero);
    assert_eq!(
        orb_rows(&fx),
        [(Some(7), 8); 3],
        "nothing before the choice"
    );
    choose(&mut fx, UpgradeKind::Scepter, 3);
    assert_eq!(
        orb_rows(&fx),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)],
        "only Exort rises"
    );
    let sun = &bota_core::heroes::invoker::data::INVOKER_SUN_STRIKE_V;
    assert_eq!(
        fx.world.invoked_value(fx.hero, &sun.cataclysm_count).int(),
        2
    );
}

/// Real client, Scepter option 3 then the Shard's: the Scepter dropped from the bag takes its
/// effects with it (orbs back to 7, Cataclysm 0, `HasScepter` false) and the hero's Shard stays;
/// taken up again, the item brings the choice back with no panel (no wait modifier, no new pick).
#[test]
fn a_dropped_scepter_takes_its_effects_away_and_returns_them_with_the_choice_made() {
    let mut fx = invoker(500);
    purchase_upgrade(&mut fx.world, fx.hero, bota_core::SCEPTER_ITEM);
    purchase_shard(&mut fx.world, fx.hero);
    choose(&mut fx, UpgradeKind::Scepter, 3);
    choose(&mut fx, UpgradeKind::Shard, 3);
    drop_scepter(&mut fx);
    assert!(!fx.world.has_scepter(fx.hero));
    assert!(fx.world.has_shard(fx.hero), "the consumed Shard stays");
    assert_eq!(orb_rows(&fx), [(Some(7), 8); 3]);
    let sun = &bota_core::heroes::invoker::data::INVOKER_SUN_STRIKE_V;
    assert_eq!(
        fx.world.invoked_value(fx.hero, &sun.cataclysm_count).int(),
        0
    );
    assert_eq!(
        fx.world
            .invoked_value(fx.hero, &sun.create_forged_spirit_on_hero_damage)
            .int(),
        1,
        "the Shard's option 3"
    );
    take_up_the_dropped_scepter(&mut fx);
    assert!(fx.world.has_scepter(fx.hero));
    assert!(
        !fx.world
            .awaits_upgrade_choice(fx.hero, UpgradeKind::Scepter)
    );
    assert_eq!(
        orb_rows(&fx),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)],
        "the choice is the hero's, not the item's"
    );
    assert_eq!(
        refusal(&fx, UpgradeKind::Scepter, 1),
        Some(RejectReason::NoUpgradeToChoose),
        "a second Scepter choice is never offered"
    );
}

/// Real client: the Scepter removed from the bag and another one bought brings the first choice
/// back at once; the panel is not shown again, and the new item waits for nothing.
#[test]
fn a_scepter_bought_again_brings_the_first_choice_back_without_asking() {
    let mut fx = invoker(500);
    purchase_upgrade(&mut fx.world, fx.hero, bota_core::SCEPTER_ITEM);
    choose(&mut fx, UpgradeKind::Scepter, 2);
    drop_scepter(&mut fx);
    assert!(!fx.world.has_scepter(fx.hero));
    assert_eq!(orb_rows(&fx), [(Some(7), 8); 3], "dropped, nothing is left");
    purchase_upgrade(&mut fx.world, fx.hero, bota_core::SCEPTER_ITEM);
    fx.step(2);
    assert!(fx.world.has_scepter(fx.hero), "no panel, no wait");
    assert!(
        !fx.world
            .awaits_upgrade_choice(fx.hero, UpgradeKind::Scepter)
    );
    assert_eq!(orb_rows(&fx), [(Some(7), 8), (Some(8), 9), (Some(7), 8)]);
}

/// Real client: a death and the respawn change nothing of the choice.
#[test]
fn the_scepter_choice_survives_the_death_and_respawn_of_the_hero() {
    let mut fx = invoker(500);
    fx.world.cheats = true;
    purchase_upgrade(&mut fx.world, fx.hero, bota_core::SCEPTER_ITEM);
    choose(&mut fx, UpgradeKind::Scepter, 1);
    fx.world.bury(vec![(fx.hero, None)], &mut Vec::new());
    fx.step(1);
    fx.order(
        0,
        Order::Cheat {
            cheat: bota_proto::Cheat::Respawn,
        },
    );
    fx.step(2);
    assert!(fx.world.has_scepter(fx.hero));
    assert_eq!(orb_rows(&fx), [(Some(8), 9), (Some(7), 8), (Some(7), 8)]);
}

/// What the numbered upgrades put into the spells' values at their first rank, the one the client
/// shows of a spell that is not invoked, in thousandths.
fn upgrade_values(fx: &HeroTestFixture) -> [i32; 12] {
    use bota_core::heroes::invoker::data as d;
    let (world, hero) = (&fx.world, fx.hero);
    let at = |value: &bota_core::Lv| world.lv_talented(hero, value, 0).0;
    [
        at(&d::INVOKER_ICE_WALL_V.root_delay),
        at(&d::INVOKER_ICE_WALL_V.root_duration),
        at(&d::INVOKER_ICE_WALL_V.root_damage),
        at(&d::INVOKER_TORNADO_V.twister_damage),
        at(&d::INVOKER_TORNADO_V.twister_duration),
        at(&d::INVOKER_TORNADO_V.twister_distance_interval),
        at(&d::INVOKER_SUN_STRIKE_V.cataclysm_count),
        at(&d::INVOKER_GHOST_WALK_V.ice_wall_damage_multiplier),
        at(&d::INVOKER_GHOST_WALK_V.apply_ice_wall_debuff),
        at(&d::INVOKER_EMP_V.drag_speed),
        at(&d::INVOKER_EMP_V.damage_per_mana_pct),
        at(&d::INVOKER_SUN_STRIKE_V.create_forged_spirit_on_hero_damage),
    ]
}

/// Dota 7.42a (build 6997), the real client's panel with each option picked in turn: the Scepter's
/// three options set Ice Wall's root (2.5 s delay and duration, 325 damage), Tornado's twisters
/// (50 damage, 2.7 s, one every 300) and Cataclysm (2 strikes); the Shard's three set Ghost Walk's
/// Ice Wall chill (1.25 times, applied), EMP's drag (125) and burn (90%) and Sun Strike's Forged
/// Spirit (1). A pick changes its own values only.
#[test]
fn each_scepter_and_shard_option_sets_exactly_the_values_the_client_shows() {
    let none = [0, 0, 0, 0, 0, 0, 0, 1000, 0, 0, 60_000, 0];
    let scepter: [[i32; 12]; 3] = [
        [2500, 2500, 325_000, 0, 0, 0, 0, 1000, 0, 0, 60_000, 0],
        [0, 0, 0, 50_000, 2700, 300_000, 0, 1000, 0, 0, 60_000, 0],
        [0, 0, 0, 0, 0, 0, 2000, 1000, 0, 0, 60_000, 0],
    ];
    let shard: [[i32; 12]; 3] = [
        [0, 0, 0, 0, 0, 0, 0, 1250, 1000, 0, 60_000, 0],
        [0, 0, 0, 0, 0, 0, 0, 1000, 0, 125_000, 90_000, 0],
        [0, 0, 0, 0, 0, 0, 0, 1000, 0, 0, 60_000, 1000],
    ];
    let mut fx = invoker(500);
    grant_scepter(&mut fx.world, fx.hero);
    grant_shard(&mut fx.world, fx.hero);
    assert_eq!(upgrade_values(&fx), none, "nothing before a choice");
    for option in 1..=3_u8 {
        for (upgrade, expected) in [(UpgradeKind::Scepter, scepter), (UpgradeKind::Shard, shard)] {
            let mut fx = invoker(500);
            grant_scepter(&mut fx.world, fx.hero);
            grant_shard(&mut fx.world, fx.hero);
            choose(&mut fx, upgrade, option);
            assert_eq!(
                upgrade_values(&fx),
                expected[usize::from(option) - 1],
                "{upgrade:?} option {option}"
            );
        }
    }
}
