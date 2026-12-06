//! Chen (`npc_dota_hero_chen`) Dota 7.42a end-to-end tests, cross-checked against the build
//! 6997 Holy Persuasion and Midas controls.

use bota_core::NeutralKind;
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId, AbilitySlot, EffectId, Fixed, HeroId, Order, SlotId, Target, Team, Vec2,
};

use crate::game::{Command, Dispel, DispelPower, Entity, World, wire_id};

use super::hero_harness::{HeroTestFixture, give_item_key, grant_scepter, grant_shard, stats_of};

const PENITENCE: u8 = 0;
const HOLY_PERSUASION: u8 = 1;
const DIVINE_FAVOR: u8 = 2;
const ZEALOT: u8 = 3;
const HAND_OF_GOD: u8 = 4;

/// Chen at the arena's centre, the Dire Pudge `enemy_offset` units east.
fn chen(enemy_offset: i32, level: u8, skills: [u8; 5]) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::CHEN, enemy_offset);
    f.set_level_and_skills(f.hero, level, skills);
    f
}

fn neutral(f: &mut HeroTestFixture, kind: NeutralKind, x: i32) -> Entity {
    let unit = f
        .world
        .spawn_neutral(kind, f.mid + Vec2::from_ints(x, 0), 0, 0);
    f.world.settle();
    unit
}

fn cast(f: &mut HeroTestFixture, slot: u8, target: Target) -> bool {
    let went = f.world.begin_ability(f.hero, AbilitySlot(slot), target);
    f.step(20);
    went
}

fn persuade(f: &mut HeroTestFixture, creep: Entity) -> bool {
    f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(1000);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    book.slots[usize::from(HOLY_PERSUASION)].cooldown = 0;
    cast(f, HOLY_PERSUASION, Target::Unit(wire_id(creep)))
        && f.world.team.get(creep) == Some(&Team::Radiant)
}

/// Orders a convert of seat 0 to cast what its HUD shows at `slot`, as its player would.
fn command_unit(world: &mut World, unit: Entity, slot: AbilitySlot) {
    let order = Order::Cast {
        slot,
        target: Target::None,
    };
    world
        .validate_order(SlotId(0), Some(wire_id(unit)), &order)
        .expect("an admitted order");
    world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(unit)),
        order,
        queue: false,
        seq: 0,
    }]);
    assert!(world.refused.is_empty(), "{:?}", world.refused);
}

fn unreliable(world: &World, seat: usize) -> i32 {
    world.seats[seat].unreliable_gold()
}

#[test]
fn chen_kit_follows_the_6997_slots_and_draft_pool() {
    let f = HeroTestFixture::new(HeroId::CHEN, 400);
    let ids: Vec<AbilityId> = f.world.abilities.get(f.hero).unwrap().slots[..5]
        .iter()
        .map(|held| held.id)
        .collect();
    assert_eq!(
        ids,
        [
            AbilityId::PENITENCE,
            AbilityId::HOLY_PERSUASION,
            AbilityId::DIVINE_FAVOR,
            AbilityId::ZEALOT,
            AbilityId::HAND_OF_GOD
        ]
    );
    assert_eq!(f.world.carried_level(f.hero, AbilityId::ZEALOT), 1);
    let pool = bota_core::draftable_kit(HeroId::CHEN).expect("a draft pool");
    assert_eq!(
        pool.basics,
        [
            AbilityId::PENITENCE,
            AbilityId::HOLY_PERSUASION,
            AbilityId::DIVINE_FAVOR
        ]
    );
    assert_eq!(pool.ultimate, AbilityId::HAND_OF_GOD);
    assert!(bota_core::is_hero_innate(AbilityId::ZEALOT));
}

#[test]
fn penitence_deals_pure_damage_slows_and_quickens_allied_attackers() {
    let mut f = chen(780, 7, [4, 0, 0, 1, 0]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (300, 200));
    f.world.set_target(ally, f.foe);
    let speed = stats_of(&f.world, f.foe).move_speed;
    let swing = stats_of(&f.world, ally).attack_speed;
    let foe = Target::Unit(wire_id(f.foe));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(PENITENCE), foe));
    assert_eq!(f.step_hits(20, f.foe), [240], "L4 Penitence: 240 Pure");
    assert!(f.has_effect(f.foe, EffectId::PENITENCE));
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        speed * Fixed::from_int(70) / Fixed::from_int(100)
    );
    f.world.set_target(ally, f.foe);
    f.step(1);
    assert!(f.has_effect(ally, EffectId::PENITENCE_ATTACK_SPEED));
    assert_eq!(
        stats_of(&f.world, ally).attack_speed,
        swing + Fixed::from_int(80)
    );
    f.step(8 * 30);
    assert!(!f.has_effect(f.foe, EffectId::PENITENCE));
    assert!(!f.has_effect(ally, EffectId::PENITENCE_ATTACK_SPEED));
}

#[test]
fn rank_four_persuasion_takes_the_same_centaur_like_the_b17_control() {
    let mut f = chen(520, 1, [0, 4, 0, 1, 0]);
    let centaur = neutral(&mut f, NeutralKind::CentaurKhan, 220);
    let id = wire_id(centaur);
    let bounty = *f.world.bounty.get(centaur).unwrap();
    let mana = f.world.mana.get(centaur).unwrap().mana;
    assert_eq!(f.max_hp(centaur), Fixed::from_int(1100));
    assert!(persuade(&mut f, centaur));
    assert_eq!(f.world.of_wire(id), Some(centaur));
    assert_eq!(f.world.owner_seat_of(centaur), Some(SlotId(0)));
    assert_eq!(f.max_hp(centaur), Fixed::from_int(450));
    assert_eq!(f.hp(centaur), Fixed::from_int(450));
    assert_eq!(f.world.mana.get(centaur).unwrap().mana, mana);
    assert_eq!(f.world.seats[0].xp, 0);
    assert_eq!(*f.world.bounty.get(centaur).unwrap(), bounty);
    assert_eq!(unreliable(&f.world, 0), bounty.gold.max);
    assert!(!f.world.neutral_ai.contains(centaur));
    assert!(!f.world.camp_home.contains(centaur));
    let book = f.world.abilities.get(centaur).unwrap();
    let hud: Vec<Option<AbilityId>> = book
        .hud_entries()
        .expect("an explicit layout")
        .map(|entry| entry.map(|(_, held)| held.id))
        .collect();
    assert_eq!(hud.len(), 3);
    assert_eq!(hud[0], Some(book.slots[0].id));
    assert_eq!(hud[1], None);
    assert_eq!(hud[2], Some(AbilityId::ANOINT));
    assert!(hud.len() <= MAX_ABILITY_SLOTS);
}

#[test]
fn a_persuaded_centaur_pays_its_creep_gold_and_withholds_chen_s_xp_share() {
    for persuaded in [true, false] {
        let mut f = chen(520, 1, [0, 4, 0, 1, 0]);
        let centaur = neutral(&mut f, NeutralKind::CentaurKhan, 220);
        if persuaded {
            assert!(persuade(&mut f, centaur));
        }
        let gold = unreliable(&f.world, 1);
        let chen_xp = f.world.seats[0].xp;
        f.world.kill_by_hp_removal(f.foe, centaur);
        let paid = unreliable(&f.world, 1) - gold;
        assert!((49..=54).contains(&paid), "{paid}");
        if persuaded {
            assert_eq!(f.world.seats[0].xp, chen_xp);
            // Oracle B17: Tiny 0 -> 45 XP of the Centaur's 90 with Chen beside it, Chen 0 -> 0.
            assert_eq!(f.world.seats[1].xp, 45);
        } else {
            // 7.42a: wild neutral creep death splits XP across both teams within 1500u (90 / 2 = 45 each).
            assert_eq!(f.world.seats[0].xp, chen_xp + 45);
            assert_eq!(f.world.seats[1].xp, 45);
        }
    }
}

#[test]
fn a_persuaded_creep_pays_half_its_xp_with_chen_far_away_or_dead() {
    for chen_dead in [false, true] {
        let mut f = chen(520, 1, [0, 4, 0, 1, 0]);
        let centaur = neutral(&mut f, NeutralKind::CentaurKhan, 220);
        assert!(persuade(&mut f, centaur));
        f.world.transform.get_mut(f.hero).unwrap().pos = f.mid + Vec2::from_ints(-4000, 0);
        if chen_dead {
            let foe = f.foe;
            f.world.kill_by_hp_removal(foe, f.hero);
        }
        let xp = f.world.seats[1].xp;
        let foe = f.foe;
        f.world.kill_by_hp_removal(foe, centaur);
        assert_eq!(f.world.seats[1].xp - xp, 45, "a flat half of 90");
    }
}

#[test]
fn persuasion_refuses_a_creep_another_player_controls() {
    let mut f = HeroTestFixture::with_foe(HeroId::CHEN, HeroId::BEASTMASTER, 2000);
    f.set_level_and_skills(f.hero, 7, [0, 4, 0, 1, 0]);
    let foe = f.foe;
    // The Thunderhide needs a Scepter-bearing owner to survive Beastmaster's tick.
    grant_scepter(&mut f.world, foe);
    let at = f.mid + Vec2::from_ints(200, 0);
    let summon = f.world.spawn_timed_summon(
        foe,
        AbilityId::PENITENCE,
        &bota_core::MELEE_CREEP,
        at,
        0,
        None,
        1,
    );
    let golem = f.world.spawn_timed_summon(
        foe,
        AbilityId::CHAOTIC_OFFERING,
        &bota_core::heroes::warlock::WARLOCK_GOLEM_UNITS[0],
        at + Vec2::from_ints(40, 0),
        0,
        None,
        1,
    );
    let thunderhide = f.world.spawn_timed_summon(
        foe,
        AbilityId::SUMMON_THUNDERHIDE,
        &bota_core::heroes::beastmaster::THUNDERHIDE_UNIT,
        at + Vec2::from_ints(80, 0),
        0,
        None,
        1,
    );
    f.world.settle();
    assert_eq!(f.world.team.get(summon), Some(&Team::Dire));
    assert!(persuade(&mut f, summon));
    assert_eq!(f.world.team.get(summon), Some(&Team::Radiant));
    assert_eq!(f.world.owner_seat_of(summon), Some(SlotId(0)));

    for protected in [golem, thunderhide] {
        f.world.refresh_cooldowns(f.hero, false);
        assert!(f.world.is_creep_hero(protected));
        assert!(!persuade(&mut f, protected));
        assert_eq!(f.world.team.get(protected), Some(&Team::Dire));
        assert_eq!(f.world.owner_seat_of(protected), Some(SlotId(1)));
    }
}

#[test]
fn divine_favor_s_active_buff_is_not_dispellable() {
    let mut f = chen(3000, 7, [0, 0, 4, 1, 0]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (600, 0));
    assert!(cast(&mut f, DIVINE_FAVOR, Target::Unit(wire_id(ally))));
    for power in [DispelPower::Basic, DispelPower::Strong] {
        f.world.dispel(ally, Dispel::Buffs, power);
        assert!(f.has_effect(ally, EffectId::DIVINE_FAVOR), "{power:?}");
    }
}

#[test]
fn the_army_cap_evicts_the_oldest_convert_through_despawn() {
    let mut f = chen(2000, 3, [0, 1, 0, 1, 0]);
    let first = neutral(&mut f, NeutralKind::Kobold, 200);
    let second = neutral(&mut f, NeutralKind::Kobold, -200);
    assert!(persuade(&mut f, first));
    assert!(persuade(&mut f, second));
    assert!(!f.world.entities.contains(first));
    assert!(f.world.alive(second));
    assert_eq!(
        f.world.persuaded_by(SlotId(0)).collect::<Vec<_>>(),
        [second]
    );
    assert_eq!(f.world.seats[0].kills + f.world.seats[0].deaths, 0);
}

#[test]
fn persuasion_respects_rank_levels_ancients_and_heroes() {
    let mut f = chen(500, 12, [0, 1, 0, 1, 1]);
    let centaur = neutral(&mut f, NeutralKind::CentaurKhan, 350);
    assert!(!persuade(&mut f, centaur), "a level 5 creep needs rank 3");
    let dragon = neutral(&mut f, NeutralKind::BlackDragon, -350);
    assert!(!persuade(&mut f, dragon), "an ancient needs the Shard");
    let foe = f.foe;
    assert!(!persuade(&mut f, foe));
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(HOLY_PERSUASION)].level = 4;
    grant_shard(&mut f.world, f.hero);
    assert!(persuade(&mut f, dragon));
    assert!(persuade(&mut f, centaur));
    assert!(f.world.alive(dragon) && f.world.alive(centaur));
}

#[test]
fn a_persuaded_lane_creep_leaves_its_march_and_orders() {
    let mut f = chen(2000, 1, [0, 1, 0, 1, 0]);
    let creep = f.world.spawn_creep(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        f.mid + Vec2::from_ints(200, 0),
        0,
        0,
    );
    f.world.settle();
    assert!(f.world.march.contains(creep));
    assert!(persuade(&mut f, creep));
    assert!(!f.world.march.contains(creep));
    assert!(!f.world.lane_ai.contains(creep));
    assert!(!f.world.route.contains(creep));
    assert_eq!(
        f.world.driven_by(SlotId(0), Some(wire_id(creep))),
        Some(creep)
    );
}

#[test]
fn midas_refuses_a_persuaded_creep_and_takes_a_wild_one() {
    let mut f = chen(300, 1, [0, 1, 0, 1, 0]);
    let tame = neutral(&mut f, NeutralKind::Kobold, 150);
    let wild = neutral(&mut f, NeutralKind::Kobold, 250);
    assert!(persuade(&mut f, tame));
    give_item_key(&mut f.world, f.foe, 0, "item_hand_of_midas");
    assert!(
        !f.world
            .cast_transmute(f.foe, Target::Unit(wire_id(tame)), 600)
    );
    assert!(f.world.alive(tame));
    assert!(
        f.world
            .cast_transmute(f.foe, Target::Unit(wire_id(wild)), 600)
    );
    assert!(!f.world.alive(wild));
}

#[test]
fn divine_favor_aura_regenerates_and_the_active_armors_and_amplifies() {
    let mut f = chen(3000, 7, [0, 0, 4, 1, 0]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (600, 0));
    f.step(2);
    assert!(f.has_effect(ally, EffectId::DIVINE_FAVOR_AURA));
    assert!(!f.has_effect(f.foe, EffectId::DIVINE_FAVOR_AURA));
    let armor = stats_of(&f.world, ally).armor;
    assert!(cast(&mut f, DIVINE_FAVOR, Target::Unit(wire_id(ally))));
    assert!(f.has_effect(ally, EffectId::DIVINE_FAVOR));
    assert_eq!(stats_of(&f.world, ally).armor, armor + Fixed::from_int(20));
    f.world.transform.get_mut(ally).unwrap().pos = f.mid + Vec2::from_ints(2500, 0);
    f.step(3);
    assert!(!f.has_effect(ally, EffectId::DIVINE_FAVOR_AURA));
}

#[test]
fn hand_of_god_heals_every_allied_hero_and_the_converts_but_no_enemy() {
    let mut f = chen(500, 12, [0, 1, 0, 1, 3]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (-6000, -6000));
    let kobold = neutral(&mut f, NeutralKind::Kobold, 200);
    assert!(persuade(&mut f, kobold));
    for unit in [ally, f.foe, kobold] {
        f.world.health.get_mut(unit).unwrap().hp = Fixed::from_int(10);
    }
    assert!(cast(&mut f, HAND_OF_GOD, Target::None));
    assert!(f.hp(ally) >= Fixed::from_int(400));
    assert!(f.has_effect(ally, EffectId::HAND_OF_GOD));
    assert!(f.hp(kobold) > Fixed::from_int(10));
    assert!(f.hp(f.foe) < Fixed::from_int(100));
    assert!(!f.has_effect(f.foe, EffectId::HAND_OF_GOD));
}

#[test]
fn scepter_hand_of_god_channels_debuff_immunity_around_chen() {
    let mut f = chen(3000, 18, [0, 0, 0, 1, 3]);
    grant_scepter(&mut f.world, f.hero);
    let near = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (400, 0));
    let far = f.spawn_seated(3, Team::Radiant, HeroId::AXE, (-2000, 0));
    f.cast(0, HAND_OF_GOD, Target::None);
    f.step(30);
    assert!(f.has_effect(near, EffectId::HAND_OF_GOD_SCEPTER));
    assert!(f.world.is_debuff_immune(near));
    assert!(!f.has_effect(far, EffectId::HAND_OF_GOD_SCEPTER));
    assert!(f.has_effect(far, EffectId::HAND_OF_GOD));
    f.step(7 * 30);
    assert!(!f.has_effect(near, EffectId::HAND_OF_GOD_SCEPTER));
    assert!(f.world.chen.is_idle());
}

#[test]
fn chen_kit_gates_hold_and_the_state_returns_to_idle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut f = chen(700, 12, [4, 4, 4, 1, 3]);
        let kobold = neutral(&mut f, NeutralKind::Kobold, 200);
        assert!(persuade(&mut f, kobold));
        let foe = Target::Unit(wire_id(f.foe));
        assert!(cast(&mut f, PENITENCE, foe));
        assert!(cast(&mut f, HAND_OF_GOD, Target::None));
        f.world.kill_by_hp_removal(f.foe, kobold);
        f.step(12 * 30);
        assert!(f.world.chen.is_idle());
        f.world.assert_carrier_index();
    });
}

/// The Zealot bonuses `unit` carries from its persuader.
fn zealot_bonus(world: &World, unit: Entity) -> bota_core::StatDelta {
    world
        .modifiers
        .get(unit)
        .and_then(|held| {
            held.active().find_map(|held| match held.kind {
                bota_core::ModifierKind::StatMod { effect, delta, .. }
                    if effect == EffectId::HOLY_PERSUASION =>
                {
                    Some(delta)
                }
                _ => None,
            })
        })
        .expect("the Zealot bonuses")
}

fn talent(f: &mut HeroTestFixture, slot: u8) {
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    book.talents = book.talents.with(bota_proto::TalentSlot(slot));
}

#[test]
fn every_convert_gains_the_zealot_base_and_spell_damage_amplification() {
    for (talented, amp) in [(false, 25), (true, 37)] {
        let mut f = chen(3000, 10, [0, 2, 0, 1, 0]);
        if talented {
            talent(&mut f, 3);
        }
        let kobold = neutral(&mut f, NeutralKind::Kobold, 200);
        assert!(persuade(&mut f, kobold));
        let bonus = zealot_bonus(&f.world, kobold);
        assert_eq!(bonus.damage_pct, amp, "5% + 2% a level, +12% talented");
        assert_eq!(bonus.spell_amp_pct, amp);
        assert_eq!(
            bonus.damage, 0,
            "flat damage is the Anointed Zealot's alone"
        );
        let spell = f
            .world
            .outgoing_spell_amp_bp(Some(kobold), bota_proto::DamageKind::Magical);
        assert_eq!(spell, 10_000 + i32::from(amp) * 100);
    }
}

#[test]
fn only_the_anointed_zealot_gains_flat_base_damage() {
    for (talented, flat) in [(false, 20), (true, 25)] {
        let mut f = chen(3000, 10, [0, 2, 0, 1, 0]);
        if talented {
            talent(&mut f, 0);
        }
        let first = neutral(&mut f, NeutralKind::Kobold, 200);
        let second = neutral(&mut f, NeutralKind::Kobold, -200);
        assert!(persuade(&mut f, first));
        assert!(persuade(&mut f, second));
        command_unit(&mut f.world, first, AbilitySlot(2));
        f.step(1);
        assert!(f.world.is_anointed_zealot(first));
        assert!(f.has_effect(first, EffectId::ANOINT));
        assert_eq!(
            zealot_bonus(&f.world, first).damage,
            flat,
            "2 a level, +25% talented"
        );
        assert_eq!(zealot_bonus(&f.world, second).damage, 0);
        command_unit(&mut f.world, second, AbilitySlot(2));
        f.step(1);
        assert!(
            !f.world.is_anointed_zealot(first),
            "one Anointed Zealot at a time"
        );
        assert!(!f.has_effect(first, EffectId::ANOINT));
        assert_eq!(zealot_bonus(&f.world, first).damage, 0);
        assert_eq!(zealot_bonus(&f.world, second).damage, flat);
    }
}

#[test]
fn zealot_raises_only_a_fallen_anointed_zealot() {
    let mut f = chen(3000, 6, [0, 1, 0, 1, 0]);
    assert!(
        cast(&mut f, ZEALOT, Target::None),
        "Chen starts with a melee lane creep as Anointed Zealot"
    );
    let starter: Vec<Entity> = f.world.persuaded_by(SlotId(0)).collect();
    assert_eq!(starter.len(), 1);
    assert_eq!(
        f.world.kind.get(starter[0]),
        Some(&bota_proto::UnitKind::CreepMelee)
    );
    assert!(f.world.is_anointed_zealot(starter[0]));
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(ZEALOT)].cooldown = 0;
    assert!(
        !cast(&mut f, ZEALOT, Target::None),
        "refused while starter Zealot lives"
    );
    let kobold = neutral(&mut f, NeutralKind::Kobold, 200);
    assert!(persuade(&mut f, kobold));
    command_unit(&mut f.world, kobold, AbilitySlot(2));
    f.step(1);
    assert!(
        !cast(&mut f, ZEALOT, Target::None),
        "refused while the Zealot lives"
    );
    let foe = f.foe;
    f.world.kill_by_hp_removal(foe, kobold);
    f.step(1);
    assert!(cast(&mut f, ZEALOT, Target::None));
    let raised: Vec<Entity> = f.world.persuaded_by(SlotId(0)).collect();
    assert_eq!(raised.len(), 1);
    let zealot = raised[0];
    assert_ne!(zealot, kobold);
    assert_eq!(f.world.neutral.get(zealot), Some(&NeutralKind::Kobold));
    assert!(f.world.is_anointed_zealot(zealot));
    assert_eq!(f.max_hp(zealot), Fixed::from_int(400 + 50 * 6));
    assert_eq!(zealot_bonus(&f.world, zealot).damage, 12);
    let cooldown = f.world.abilities.get(f.hero).unwrap().slots[usize::from(ZEALOT)].cooldown;
    assert!(
        cooldown <= (60 - 6) * 30 && cooldown > 50 * 30,
        "{cooldown}"
    );
    assert!(!cast(&mut f, ZEALOT, Target::None), "on cooldown");
}

#[test]
fn persuasion_on_chen_himself_recalls_the_converts_on_a_three_second_cooldown() {
    let mut f = chen(3000, 5, [0, 4, 0, 1, 0]);
    let kobold = neutral(&mut f, NeutralKind::Kobold, 200);
    assert!(persuade(&mut f, kobold));
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (-500, 0));
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(HOLY_PERSUASION)].cooldown = 0;
    assert!(
        !cast(&mut f, HOLY_PERSUASION, Target::Unit(wire_id(ally))),
        "only Chen himself"
    );
    super::support::put_on(&mut f.world, f.foe, bota_core::ModifierKind::Disarmed, 200);
    f.world.transform.get_mut(kobold).unwrap().pos = f.mid + Vec2::from_ints(2500, 0);
    let me = Target::Unit(wire_id(f.hero));
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(HOLY_PERSUASION), me)
    );
    let wait = f.world.abilities.get(f.hero).unwrap().slots[usize::from(HOLY_PERSUASION)].cooldown;
    assert_eq!(wait, 3 * 30, "15 s less the 12 s recall reduction");
    assert!(f.has_effect(kobold, EffectId::HOLY_PERSUASION_TELEPORT));
    f.step(3 * 30 + 1);
    assert!(f.pos(kobold).within(f.pos(f.hero), Fixed::from_int(300)));
    assert!(f.world.chen.recalls.is_empty());
}

#[test]
fn a_wave_creep_anointed_and_fallen_rises_with_its_kind_tier_and_upgrades() {
    let mut f = chen(3000, 12, [0, 4, 0, 1, 0]);
    f.world.tick = 30 * 60 * 30;
    f.world
        .spawn_wave_at(Team::Dire, f.mid + Vec2::from_ints(400, 0));
    let creep = f
        .world
        .entities
        .iter()
        .find(|&unit| {
            f.world.kind.get(unit) == Some(&bota_proto::UnitKind::CreepMelee)
                && f.world.team.get(unit) == Some(&Team::Dire)
        })
        .expect("a melee creep of the wave");
    let def = f.world.def.get(creep).unwrap().0;
    let upgrades = f.world.upgrades.get(creep).unwrap().0;
    assert!(upgrades > 0, "a late wave carries upgrades");
    f.world.transform.get_mut(creep).unwrap().pos = f.mid + Vec2::from_ints(200, 0);
    assert!(persuade(&mut f, creep));
    let anoint = super::hero_harness::projected_slot(&f.world, creep, AbilityId::ANOINT);
    command_unit(&mut f.world, creep, anoint);
    f.step(1);
    assert!(
        f.world.is_anointed_zealot(creep),
        "a lane creep can be anointed"
    );
    let foe = f.foe;
    f.world.kill_by_hp_removal(foe, creep);
    f.step(1);
    assert!(cast(&mut f, ZEALOT, Target::None));
    let raised = f
        .world
        .persuaded_by(SlotId(0))
        .next()
        .expect("the raised Zealot");
    assert_ne!(raised, creep);
    let again = f.world.def.get(raised).unwrap().0;
    assert_eq!((again.kind, again.tier), (def.kind, def.tier));
    assert_eq!(f.world.upgrades.get(raised).unwrap().0, upgrades);
    assert!(f.world.is_anointed_zealot(raised));
}

#[test]
fn raising_the_zealot_keeps_the_army_within_max_units() {
    let mut f = chen(3000, 6, [0, 1, 0, 1, 0]);
    let first = neutral(&mut f, NeutralKind::Kobold, 200);
    let second = neutral(&mut f, NeutralKind::Kobold, -200);
    assert!(persuade(&mut f, first));
    command_unit(&mut f.world, first, AbilitySlot(2));
    f.step(1);
    assert!(persuade(&mut f, second), "rank one holds one convert");
    assert!(!f.world.entities.contains(first), "the Zealot was evicted");
    assert!(cast(&mut f, ZEALOT, Target::None));
    let army: Vec<Entity> = f.world.persuaded_by(SlotId(0)).collect();
    assert_eq!(army.len(), 1, "never max_units + 1");
    assert!(f.world.is_anointed_zealot(army[0]));
    assert!(!f.world.entities.contains(second));
}

#[test]
fn every_lane_zealot_is_named_by_its_own_kind_and_tier() {
    let lanes = crate::game::LANE_ZEALOTS;
    for (at, lane) in lanes.iter().enumerate() {
        assert!(bota_core::kind_def(lane.kind).lane_creep);
        for other in &lanes[..at] {
            assert_ne!((lane.kind, lane.tier), (other.kind, other.tier));
        }
    }
}

#[test]
fn chen_dominated_creep_gets_zealot_anoint_recall_and_hand_of_god() {
    let mut f = chen(3000, 12, [0, 4, 1, 1, 3]);
    give_item_key(&mut f.world, f.hero, 0, "item_helm_of_the_dominator");
    let creep = neutral(&mut f, NeutralKind::Kobold, 200);
    f.use_item_on(0, 0, creep);
    f.step(2);
    assert_eq!(f.world.team.get(creep), Some(&Team::Radiant), "dominated");
    assert!(!f.world.is_persuaded(creep));
    assert!(zealot_bonus(&f.world, creep).damage_pct > 0, "Zealot");

    let anoint = super::hero_harness::projected_slot(&f.world, creep, AbilityId::ANOINT);
    command_unit(&mut f.world, creep, anoint);
    f.step(1);
    assert!(f.world.is_anointed_zealot(creep), "Anoint");

    f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(1000);
    let on_chen = Target::Unit(wire_id(f.hero));
    assert!(cast(&mut f, DIVINE_FAVOR, on_chen));
    assert!(
        f.has_effect(creep, EffectId::DIVINE_FAVOR),
        "Divine Favor on Chen"
    );

    f.world.health.get_mut(creep).unwrap().hp = Fixed::from_int(10);
    f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(1000);
    assert!(cast(&mut f, HAND_OF_GOD, Target::None));
    assert!(f.hp(creep) > Fixed::from_int(10), "Hand of God");

    super::support::put_on(&mut f.world, f.foe, bota_core::ModifierKind::Disarmed, 200);
    f.world.transform.get_mut(creep).unwrap().pos = f.mid + Vec2::from_ints(2500, 0);
    f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(1000);
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(HOLY_PERSUASION)].cooldown = 0;
    let me = Target::Unit(wire_id(f.hero));
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(HOLY_PERSUASION), me)
    );
    f.step(3 * 30 + 1);
    assert!(
        f.pos(creep).within(f.pos(f.hero), Fixed::from_int(300)),
        "the recall"
    );
}

#[test]
fn persuasion_retaking_overlord_creep_keeps_positive_hp_and_strips_overlord_rank() {
    let mut f = chen(3000, 12, [0, 4, 1, 1, 3]);
    let wildkin = neutral(&mut f, NeutralKind::Wildkin, 200);
    let base_rank = f.world.abilities.get(wildkin).unwrap().slots[0].level;
    assert!(f.world.dominate_unit(
        f.foe,
        bota_proto::ItemId::HELM_OF_THE_OVERLORD,
        true,
        wildkin,
    ));
    assert!(f.max_hp(wildkin) >= Fixed::from_int(1800));
    assert_eq!(
        f.world.abilities.get(wildkin).unwrap().slots[0].level,
        base_rank + 1,
        "Overlord grants +1 neutral ability level"
    );

    let spec = crate::game::PersuasionSpec {
        family: AbilityId::HOLY_PERSUASION,
        quota: 4,
        hp_floor: None,
        max_hp: Some(1000),
    };
    assert!(
        !f.world.persuade_unit(f.hero, wildkin, spec),
        "Helm of the Overlord dominated creep-hero must resist opposing Holy Persuasion"
    );
    assert!(f.world.alive(wildkin));
    assert!(f.max_hp(wildkin) >= Fixed::from_int(1800));
    assert_eq!(
        f.world.abilities.get(wildkin).unwrap().slots[0].level,
        base_rank + 1,
        "Overlord rank bonus must remain intact when recapture is refused"
    );
}
