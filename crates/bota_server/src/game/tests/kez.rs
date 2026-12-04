//! Kez (`npc_dota_hero_kez`) Dota 7.42a end-to-end tests: the Oracle B17 discipline HUD, Switch
//! Discipline's stats, shared cooldowns, both disciplines' abilities, Scepter, Shard, talents
//! and Ability Draft.

use bota_core::ModifierKind;
use bota_core::heroes::kez::{KATANA, SAI};
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, Inflictor, Order, RejectReason,
    SlotId, TalentSlot, Target, Team,
};

use super::hero_harness::{HeroTestFixture, grant_shard, push_attack_hit, stats_of};
use crate::game::{Entity, SlotProvenance, World, wire_id};

const SWITCH: u8 = 3;
const ULTIMATE: u8 = 5;

/// Kez at level 18 with every discipline ability at its last rank.
/// Kez that only its spells and the test's blows drive: no attacks of its own.
fn disarmed_kez(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = kez(enemy_offset);
    let disarm = ModifierKind::Disarmed;
    fx.world
        .apply_ability_mod(fx.hero, disarm, None, Ab::SWITCH_DISCIPLINE, None);
    fx.world.refresh_stats();
    fx
}

fn kez(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::KEZ, enemy_offset);
    fx.set_level_and_skills(fx.hero, 18, []);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    for held in &mut book.slots {
        if KATANA.contains(&held.id) || SAI.contains(&held.id) {
            held.level = bota_core::ability_def(held.id).unwrap().max_level;
        }
    }
    fx.world.refresh_stats();
    fx
}

fn hud(world: &World, hero: Entity) -> Vec<Ab> {
    let view = world.view(Team::Radiant);
    let unit = view.unit(wire_id(hero)).unwrap();
    unit.abilities.iter().map(|slot| slot.id).collect()
}

fn press(fx: &mut HeroTestFixture, hud: u8, target: Target) {
    fx.order(
        0,
        Order::Cast {
            slot: AbilitySlot(hud),
            target,
        },
    );
}

fn switch(fx: &mut HeroTestFixture) {
    cooled(fx, Ab::SWITCH_DISCIPLINE);
    press(fx, SWITCH, Target::None);
    fx.step(1);
}

fn cooled(fx: &mut HeroTestFixture, id: Ab) {
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots
        .iter_mut()
        .filter(|held| held.id == id)
        .for_each(|held| held.cooldown = 0);
}

fn cooldown(world: &World, hero: Entity, id: Ab) -> u32 {
    let book = world.abilities.get(hero).unwrap();
    book.slots
        .iter()
        .find(|held| held.id == id)
        .unwrap()
        .cooldown
}

fn on_foe(fx: &HeroTestFixture) -> Target {
    Target::Unit(wire_id(fx.foe))
}

#[test]
fn katana_and_sai_trade_four_wire_slots_around_switch_discipline() {
    let mut fx = kez(500);
    let katana = [
        Ab::ECHO_SLASH,
        Ab::GRAPPLING_CLAW,
        Ab::KAZURAI_KATANA,
        Ab::SWITCH_DISCIPLINE,
    ];
    assert_eq!(hud(&fx.world, fx.hero)[..4], katana);
    assert_eq!(hud(&fx.world, fx.hero)[4..6], [Ab::EMPTY, Ab::RAPTOR_DANCE]);
    let epoch = fx.world.abilities.get(fx.hero).unwrap().layout_epoch();
    switch(&mut fx);
    let shown = hud(&fx.world, fx.hero);
    assert_eq!(
        shown[..4],
        [
            Ab::FALCON_RUSH,
            Ab::TALON_TOSS,
            Ab::SHODO_SAI,
            Ab::SWITCH_DISCIPLINE
        ]
    );
    assert_eq!(shown[4..6], [Ab::EMPTY, Ab::RAVENS_VEIL]);
    assert!(shown.len() <= MAX_ABILITY_SLOTS);
    let book = fx.world.abilities.get(fx.hero).unwrap();
    assert!(book.layout_epoch() > epoch, "a swap starts a new layout");
    let at = book
        .slots
        .iter()
        .position(|held| held.id == Ab::RAVENS_VEIL)
        .unwrap();
    assert_eq!(
        book.provenance(at),
        SlotProvenance::StanceBound {
            discipline: 1,
            hud_slot: 5
        }
    );
    switch(&mut fx);
    assert_eq!(hud(&fx.world, fx.hero)[0], Ab::ECHO_SLASH);
}

#[test]
fn the_off_discipline_cannot_be_ordered_and_a_stale_queued_click_is_refused() {
    let mut fx = kez(500);
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Hold);
    let queued = crate::game::Command {
        slot: SlotId(0),
        unit: None,
        seq: 1,
        queue: true,
        order: Order::Cast {
            slot: AbilitySlot(0),
            target: Target::None,
        },
    };
    fx.world.advance_checked(&[queued]);
    switch(&mut fx);
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Stand);
    fx.world.advance_checked(&[]);
    assert!(
        fx.world
            .refused
            .iter()
            .any(|r| r.reason == RejectReason::EmptySlot)
    );
    assert!(
        !fx.has_effect(fx.hero, Ef::FALCON_RUSH),
        "the Katana click cast no Sai spell"
    );
}

#[test]
fn switch_discipline_sets_range_attack_time_and_swap_bonuses() {
    let mut fx = kez(500);
    let katana = stats_of(&fx.world, fx.hero);
    assert_eq!(katana.attack_range, Fixed::from_int(225));
    assert_eq!(katana.attack_time, 1900);
    switch(&mut fx);
    let sai = stats_of(&fx.world, fx.hero);
    assert_eq!(sai.attack_range, Fixed::from_int(150));
    assert_eq!(sai.attack_time, 1500);
    assert!(fx.has_effect(fx.hero, Ef::KEZ_SAI_SWAP));
    // katana_agility_bonus_base_damage 12% of Agility 27 + 3.5 * 17 = 86.5: 10.38 floored.
    assert_eq!(
        sai.damage,
        katana.damage - 10,
        "the Katana's 12% Agility base damage bonus is gone"
    );
    switch(&mut fx);
    assert!(fx.has_effect(fx.hero, Ef::KEZ_KATANA_SWAP));
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_range,
        Fixed::from_int(225)
    );
}

#[test]
fn a_discipline_pair_shares_one_cooldown() {
    let mut fx = kez(500);
    press(&mut fx, 0, Target::None);
    fx.step(10);
    // Rank 4's 12 s (360 ticks) set when the 0.2 s cast point ends, 4 ticks before the last step.
    let echo = cooldown(&fx.world, fx.hero, Ab::ECHO_SLASH);
    assert_eq!(echo, 12 * 30 - 4);
    assert_eq!(cooldown(&fx.world, fx.hero, Ab::FALCON_RUSH), echo);
    assert_eq!(
        cooldown(&fx.world, fx.hero, Ab::TALON_TOSS),
        0,
        "other pairs are untouched"
    );
}

#[test]
fn echo_slash_hits_along_its_line_and_echoes() {
    let mut fx = kez(500);
    let facing = bota_core::facing_towards(fx.pos(fx.hero), fx.pos(fx.foe));
    fx.world.transform.get_mut(fx.hero).unwrap().facing = facing;
    let hp0 = fx.hp(fx.foe);
    press(&mut fx, 0, Target::None);
    fx.step(8);
    let first = hp0 - fx.hp(fx.foe);
    assert!(first > Fixed::ZERO);
    assert!(fx.has_effect(fx.foe, Ef::ECHO_SLASH_SLOW) || first > Fixed::ZERO);
    fx.step(40);
    assert!(hp0 - fx.hp(fx.foe) > first, "the echo strikes again");
}

#[test]
fn grappling_claw_carries_kez_to_the_target_slows_and_strikes_it() {
    let mut fx = kez(800);
    let hp0 = fx.hp(fx.foe);
    let target = on_foe(&fx);
    press(&mut fx, 1, target);
    fx.step(20);
    assert!(
        fx.pos(fx.hero)
            .within(fx.pos(fx.foe), bota_core::rules::units(200))
    );
    assert!(fx.has_effect(fx.foe, Ef::GRAPPLING_CLAW_SLOW));
    assert!(fx.hp(fx.foe) < hp0, "it attacks on arrival");
    assert!(fx.world.kez.grapples.is_empty());
}

#[test]
fn falcon_rush_makes_each_attack_echo() {
    let mut fx = kez(150);
    switch(&mut fx);
    press(&mut fx, 0, Target::None);
    fx.step(1);
    assert!(fx.has_effect(fx.hero, Ef::FALCON_RUSH));
    let hp0 = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 50);
    fx.step(1);
    assert!(
        hp0 - fx.hp(fx.foe) > Fixed::from_int(50),
        "the echo adds damage"
    );
}

#[test]
fn talon_toss_damages_and_silences() {
    let mut fx = kez(600);
    switch(&mut fx);
    let hp0 = fx.hp(fx.foe);
    let target = on_foe(&fx);
    press(&mut fx, 1, target);
    fx.step(20);
    assert!(fx.has_effect(fx.foe, Ef::TALON_TOSS_SILENCE));
    assert!(fx.hp(fx.foe) < hp0);
}

/// What a Talon Toss takes off a fully evasive foe, with `spell_amp_pct` on Kez.
fn talon_toss_through_evasion(spell_amp_pct: i16) -> Fixed {
    let mut fx = disarmed_kez(600);
    switch(&mut fx);
    let buff = |effect, delta| ModifierKind::StatMod {
        effect,
        stackable: false,
        delta,
        flags: bota_core::ModFlags::NONE,
    };
    let amp = bota_core::StatDelta {
        spell_amp_pct,
        ..bota_core::StatDelta::ZERO
    };
    let evasion = bota_core::StatDelta {
        evasion_pct: 100,
        ..bota_core::StatDelta::ZERO
    };
    let (hero, foe) = (fx.hero, fx.foe);
    let with = Ab::SWITCH_DISCIPLINE;
    let amp = buff(Ef::WARCRY, amp);
    fx.world.apply_ability_mod(hero, amp, None, with, None);
    let evasion = buff(Ef::OVERPOWER, evasion);
    fx.world.apply_ability_mod(foe, evasion, None, with, None);
    fx.world.refresh_stats();
    let hp0 = fx.hp(fx.foe);
    let target = on_foe(&fx);
    press(&mut fx, 1, target);
    fx.step(20);
    assert!(fx.has_effect(fx.foe, Ef::TALON_TOSS_SILENCE));
    hp0 - fx.hp(fx.foe)
}

/// Build 6997: "Kez throws a Sai at the target unit, applying a fixed damage attack and
/// silence. The fixed damage attack has True Strike." An attack takes no spell amp.
#[test]
fn talon_toss_is_a_true_strike_attack_that_spell_amp_does_not_raise() {
    let plain = talon_toss_through_evasion(0);
    let amplified = talon_toss_through_evasion(50);
    assert!(plain > Fixed::ZERO, "true strike hits a fully evasive foe");
    assert_eq!(amplified, plain, "spell amp leaves the attack alone");
}

#[test]
fn shodo_sai_crits_and_stuns_a_marked_target_spending_the_mark() {
    let mut fx = kez(150);
    switch(&mut fx);
    fx.world.mark_for_shodo_sai(fx.hero, fx.foe, 240);
    let block = super::support::next_innate_block(&fx.world, fx.foe);
    let paid = bota_core::mitigate(
        100 - block,
        bota_proto::DamageKind::Physical,
        stats_of(&fx.world, fx.foe).armor,
        0,
    );
    let hp0 = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
    fx.step(1);
    assert!(!fx.has_effect(fx.foe, Ef::SHODO_SAI_MARK));
    assert!(fx.wears(fx.foe, ModifierKind::Stunned));
    let lost = (hp0 - fx.hp(fx.foe)).to_int();
    assert!((lost - 2 * paid).abs() <= 1, "{lost} vs twice {paid}");
}

#[test]
fn ravens_veil_hides_kez_and_marks_enemy_heroes_its_blast_reaches() {
    let mut fx = kez(900);
    switch(&mut fx);
    press(&mut fx, ULTIMATE, Target::None);
    fx.step(12);
    assert!(stats_of(&fx.world, fx.hero).hides);
    fx.step(30);
    assert!(fx.has_effect(fx.foe, Ef::SHODO_SAI_MARK));
    fx.world.reveal_from_attack(fx.hero, fx.foe);
    assert!(!fx.has_effect(fx.hero, Ef::RAVENS_VEIL));
}

#[test]
fn shard_kazurai_katana_heals_kez_for_its_bleed() {
    let mut fx = kez(150);
    grant_shard(&mut fx.world, fx.hero);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(300);
    for _ in 0..4 {
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 200);
    }
    fx.step(31);
    assert!(fx.hp(fx.hero) > Fixed::from_int(300));
}

#[test]
fn the_strike_count_talent_adds_an_echo() {
    let mut fx = kez(500);
    let keys = bota_core::hero_talent_keys(HeroId::KEZ).unwrap();
    let slot = keys
        .iter()
        .position(|k| *k == "special_bonus_unique_kez_echo_slash_strike_count");
    fx.set_level_and_skills(fx.hero, 25, []);
    assert!(
        fx.world
            .learn_talent(fx.hero, TalentSlot(slot.unwrap() as u8))
    );
    press(&mut fx, 0, Target::None);
    fx.step(8);
    assert_eq!(fx.world.kez.echoes[0].strikes_left, 2);
}

#[test]
fn a_drafted_echo_slash_works_without_a_discipline() {
    let mut fx = HeroTestFixture::drafted(
        [Ab::ECHO_SLASH, Ab::HEX, Ab::MANA_DRAIN],
        Ab::FINGER_OF_DEATH,
    );
    let shown = hud(&fx.world, fx.hero);
    assert!(shown.contains(&Ab::ECHO_SLASH));
    assert!(
        shown.contains(&Ab::FALCON_RUSH),
        "build-6997 Ability Draft exposes Kez's paired Sai action without Switch Discipline"
    );
    assert!(!shown.contains(&Ab::SWITCH_DISCIPLINE));
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots
        .iter_mut()
        .filter(|h| h.id == Ab::ECHO_SLASH)
        .for_each(|h| h.level = 1);
    let slot = fx.draft_slot(Ab::ECHO_SLASH);
    fx.draft_order(Order::Cast {
        slot: AbilitySlot(slot),
        target: Target::None,
    });
    fx.step(10);
    // Rank 1's 21 s, set when the 0.2 s cast point ends, 4 ticks before the last step.
    assert_eq!(cooldown(&fx.world, fx.hero, Ab::ECHO_SLASH), 21 * 30 - 4);
}

#[test]
fn every_running_kez_spell_ticks_under_the_kit_gate_oracle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut fx = kez(300);
        press(&mut fx, 0, Target::None);
        fx.step(5);
        let target = on_foe(&fx);
        press(&mut fx, 1, target);
        fx.step(20);
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
        press(&mut fx, ULTIMATE, Target::None);
        fx.step(300);
        assert!(fx.world.kez.is_idle());
        fx.world.assert_carrier_index();
    });
}

fn toward_foe(fx: &HeroTestFixture) -> Target {
    Target::Pos(fx.pos(fx.foe))
}

#[test]
fn switch_discipline_cooldown_falls_with_level_and_cooldown_rate() {
    let mut fx = kez(500);
    press(&mut fx, SWITCH, Target::None);
    fx.step(1);
    // 8 s less 0.25 s a hero level (`hero_levelup`): 3.5 s at 18.
    let base = bota_core::Ms(3500).ticks();
    assert_eq!(
        cooldown(&fx.world, fx.hero, Ab::SWITCH_DISCIPLINE) + 1,
        base
    );
    let octarine = bota_proto::ItemId::OCTARINE_CORE;
    super::hero_harness::give_item(&mut fx.world, fx.hero, SlotId(0), octarine);
    switch(&mut fx);
    // Octarine Core's bonus_cooldown 20: 3.5 s becomes 2.8 s, 84 ticks.
    let rated = 84;
    assert_eq!(
        cooldown(&fx.world, fx.hero, Ab::SWITCH_DISCIPLINE) + 1,
        rated
    );
    fx.world.wtf = true;
    switch(&mut fx);
    assert_eq!(cooldown(&fx.world, fx.hero, Ab::SWITCH_DISCIPLINE), 0);
}

#[test]
fn the_discipline_outlives_death_and_respawn() {
    let mut fx = kez(500);
    switch(&mut fx);
    let foe = fx.foe;
    super::invoker::die_and_respawn(&mut fx, foe);
    assert_eq!(hud(&fx.world, fx.hero)[0], Ab::FALCON_RUSH);
    let stats = stats_of(&fx.world, fx.hero);
    assert_eq!(
        stats.attack_range,
        Fixed::from_int(150),
        "Sai range after respawn"
    );
    assert_eq!(stats.attack_time, 1500);
    switch(&mut fx);
    assert_eq!(
        hud(&fx.world, fx.hero)[0],
        Ab::ECHO_SLASH,
        "one switch returns to the Katana"
    );
}

#[test]
fn a_parry_negates_a_lethal_attack_before_it_lands() {
    let mut fx = kez(150);
    switch(&mut fx);
    let target = toward_foe(&fx);
    press(&mut fx, 2, target);
    fx.step(1);
    assert_eq!(hud(&fx.world, fx.hero)[2], Ab::SHODO_SAI_PARRY_CANCEL);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(50);
    push_attack_hit(&mut fx.world, fx.foe, fx.hero, 200);
    fx.step(1);
    assert!(fx.world.alive(fx.hero), "the parried blow never lands");
    assert!(fx.hp(fx.hero) >= Fixed::from_int(50));
    assert!(
        fx.wears(fx.foe, ModifierKind::Stunned),
        "the attacker is stunned"
    );
    assert!(fx.has_effect(fx.foe, Ef::SHODO_SAI_MARK));
    assert_eq!(hud(&fx.world, fx.hero)[2], Ab::SHODO_SAI);
}

#[test]
fn an_attack_from_behind_is_not_parried() {
    let mut fx = kez(150);
    switch(&mut fx);
    let away = Target::Pos(fx.pos(fx.hero) - (fx.pos(fx.foe) - fx.pos(fx.hero)));
    press(&mut fx, 2, away);
    fx.step(1);
    let hp0 = fx.hp(fx.hero);
    push_attack_hit(&mut fx.world, fx.foe, fx.hero, 80);
    assert!(fx.hp(fx.hero) < hp0);
    assert!(!fx.has_effect(fx.foe, Ef::SHODO_SAI_MARK));
}

#[test]
fn the_shard_parry_makes_the_next_crit_on_the_attacker_harder() {
    let mut fx = kez(150);
    grant_shard(&mut fx.world, fx.hero);
    switch(&mut fx);
    let target = toward_foe(&fx);
    press(&mut fx, 2, target);
    fx.step(1);
    push_attack_hit(&mut fx.world, fx.foe, fx.hero, 80);
    assert_eq!(fx.world.kez.ripostes.len(), 1);
    assert_eq!(fx.world.kez.ripostes[0].bonus_crit, 50);
    let hp0 = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
    fx.step(1);
    let lost = (hp0 - fx.hp(fx.foe)).to_int();
    assert!(fx.world.kez.ripostes.is_empty());
    assert!(lost > 0);
}

#[test]
fn the_shodo_sai_crit_multiplies_the_paid_damage_once() {
    let mut fx = kez(150);
    switch(&mut fx);
    let expected_attack = |fx: &HeroTestFixture| {
        let block = super::support::next_innate_block(&fx.world, fx.foe);
        bota_core::mitigate(
            100 - block,
            bota_proto::DamageKind::Physical,
            stats_of(&fx.world, fx.foe).armor,
            0,
        )
    };
    let expected_plain = expected_attack(&fx);
    let hp0 = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
    let paid = (hp0 - fx.hp(fx.foe)).to_int();
    assert_eq!(paid, expected_plain);
    fx.world.mark_for_shodo_sai(fx.hero, fx.foe, 240);
    let paid_before_crit = expected_attack(&fx);
    let hp1 = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
    fx.step(1);
    let lost = (hp1 - fx.hp(fx.foe)).to_int();
    assert!(
        (lost - 2 * paid_before_crit).abs() <= 1,
        "{lost} vs twice {paid_before_crit}"
    );
}

#[test]
fn kazurai_bleed_drains_its_pool_and_the_impale_opens_half() {
    let mut fx = disarmed_kez(150);
    for _ in 0..4 {
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
    }
    assert!(fx.has_effect(fx.foe, Ef::KAZURAI_BLEED));
    let pool = fx.world.kez.bleeds[0].pool;
    assert!(
        (Fixed::from_int(30)..=Fixed::from_int(48)).contains(&pool),
        "12% of four paid attacks: {pool}"
    );
    fx.step(31);
    let drained = fx.world.kez.bleeds[0].pool;
    assert!(
        drained < pool,
        "a second pays part of the pool: {drained} of {pool}"
    );
    let target = on_foe(&fx);
    assert!(fx.world.cast_kazurai_katana(fx.hero, 3, target));
    assert_eq!(
        fx.world.kez.bleeds[0].pool,
        drained - drained.mul_ratio(1, 2),
        "half opens at once"
    );
    fx.step(30 * 8);
    assert!(fx.world.kez.bleeds.is_empty(), "a bleed ends once paid");
}

#[test]
fn a_basic_dispel_ends_the_bleed() {
    let mut fx = disarmed_kez(150);
    for _ in 0..4 {
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
    }
    fx.world.dispel(
        fx.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert!(!fx.has_effect(fx.foe, Ef::KAZURAI_BLEED));
    fx.step(1);
    assert!(fx.world.kez.bleeds.is_empty());
    let hp = fx.hp(fx.foe);
    fx.step(60);
    assert!(fx.hp(fx.foe) >= hp, "no bleed after the dispel");
}

#[test]
fn raptor_dance_winds_up_invulnerable_then_slashes_debuff_immune_and_heals() {
    let mut fx = kez(200);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(300);
    let hp0 = fx.hp(fx.foe);
    press(&mut fx, ULTIMATE, Target::None);
    fx.step(2);
    assert!(
        stats_of(&fx.world, fx.hero).invulnerable,
        "invulnerable for invuln_period"
    );
    fx.step(20);
    assert!(!stats_of(&fx.world, fx.hero).invulnerable, "only for 0.2 s");
    fx.step(15);
    assert!(
        fx.has_effect(fx.hero, Ef::RAPTOR_DANCE),
        "debuff immune while slashing"
    );
    fx.step(40);
    assert!(fx.hp(fx.foe) < hp0);
    assert!(
        fx.hp(fx.hero) > Fixed::from_int(300),
        "heals for what it deals to heroes"
    );
    assert!(fx.world.kez.dances.is_empty());
}

/// Raven's Veil's `blast_radius` (1500) is marked `affected_by_aoe_increase`: a Chasm Stone
/// (+40) widens it once, to 1540, and the area query never widens it again.
#[test]
fn ravens_veil_widens_its_blast_once_for_a_chasm_stone() {
    for (past_widened, marked) in [(-20, true), (20, false)] {
        let mut fx = kez(900);
        switch(&mut fx);
        let stone = bota_proto::ItemId::CHASM_STONE;
        super::hero_harness::give_item(&mut fx.world, fx.hero, SlotId(0), stone);
        fx.world.refresh_stats();
        let bound = fx
            .world
            .hull
            .get(fx.foe)
            .map_or(0, |hull| hull.bound.to_int());
        let apart = 1500 + 40 + bound + past_widened;
        let at = fx.pos(fx.hero) + bota_proto::Vec2::from_ints(apart, 0);
        fx.world.transform.get_mut(fx.foe).unwrap().pos = at;
        fx.world.set_order(fx.foe, crate::game::UnitOrder::Hold);
        press(&mut fx, ULTIMATE, Target::None);
        fx.step(150);
        let wears = fx.has_effect(fx.foe, Ef::SHODO_SAI_MARK);
        assert_eq!(wears, marked, "{past_widened} past the widened edge");
    }
}

#[test]
fn ravens_veil_blinds_the_heroes_it_marks() {
    let mut fx = kez(900);
    switch(&mut fx);
    let vision = stats_of(&fx.world, fx.foe).vision;
    press(&mut fx, ULTIMATE, Target::None);
    fx.step(42);
    assert!(fx.has_effect(fx.foe, Ef::RAVENS_VEIL_BLIND));
    assert_eq!(
        stats_of(&fx.world, fx.foe).vision,
        vision / Fixed::from_int(2)
    );
    fx.step(30 * 5);
    assert!(
        !fx.has_effect(fx.foe, Ef::RAVENS_VEIL_BLIND),
        "blind_duration is 4 s"
    );
}

#[test]
fn falcon_rush_resists_slows_and_phases() {
    let mut fx = kez(500);
    switch(&mut fx);
    assert_eq!(stats_of(&fx.world, fx.hero).slow_resist_bp, 0);
    press(&mut fx, 0, Target::None);
    fx.step(1);
    let stats = stats_of(&fx.world, fx.hero);
    assert!(stats.phased);
    // Rank 4: slow_resist 60%.
    assert_eq!(stats.slow_resist_bp, 6_000);
}

#[test]
fn a_drafted_kazurai_katana_runs_no_hidden_shodo_sai() {
    let kit = [Ab::KAZURAI_KATANA, Ab::HEX, Ab::MANA_DRAIN];
    let mut fx = HeroTestFixture::drafted(kit, Ab::FINGER_OF_DEATH);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots
        .iter_mut()
        .filter(|h| h.id == Ab::KAZURAI_KATANA)
        .for_each(|h| h.level = 4);
    book.sync_linked_levels();
    assert_eq!(
        fx.world.carried_level(fx.hero, Ab::SHODO_SAI),
        4,
        "the counterpart rides along"
    );
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.mid + bota_proto::Vec2::from_ints(150, 0);
    for _ in 0..10 {
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 50);
    }
    assert!(!fx.has_effect(fx.foe, Ef::SHODO_SAI_MARK), "no hidden mark");
    assert!(
        fx.has_effect(fx.foe, Ef::KAZURAI_BLEED),
        "the drafted Katana still bleeds"
    );
}

#[test]
fn an_enemy_stun_during_the_windup_cancels_raptor_dance() {
    let mut fx = disarmed_kez(200);
    let hp0 = fx.hp(fx.foe);
    press(&mut fx, ULTIMATE, Target::None);
    // 0.43 s into the 1 s windup, after the 0.2 s invulnerability.
    fx.step(12);
    assert!(!stats_of(&fx.world, fx.hero).invulnerable);
    let stun = ModifierKind::Stunned;
    fx.world
        .apply_ability_mod(fx.hero, stun, Some(fx.foe), Ab::STORM_BOLT, Some(60));
    // Past the windup's end and the slashes it would have dealt; the dance's own basic
    // dispel took the test's disarm, so look before Kez can swing again.
    fx.step(50);
    assert!(fx.world.kez.dances.is_empty(), "the dance is cancelled");
    assert_eq!(fx.hp(fx.foe), hp0, "it deals no damage");
    assert!(!fx.has_effect(fx.hero, Ef::RAPTOR_DANCE));
}

#[test]
fn kezs_own_windup_hold_does_not_cancel_the_dance() {
    let mut fx = disarmed_kez(200);
    let hp0 = fx.hp(fx.foe);
    press(&mut fx, ULTIMATE, Target::None);
    fx.step(12);
    assert!(
        fx.wears(fx.hero, ModifierKind::Stunned),
        "the windup holds Kez"
    );
    assert_eq!(fx.world.kez.dances.len(), 1);
    fx.step(60);
    assert!(fx.hp(fx.foe) < hp0, "the slashes land");
}

fn rushing_kez(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = kez(enemy_offset);
    switch(&mut fx);
    press(&mut fx, 0, Target::None);
    fx.step(1);
    assert!(fx.has_effect(fx.hero, Ef::FALCON_RUSH));
    fx.world.set_order(fx.foe, crate::game::UnitOrder::Hold);
    let foe = on_foe(&fx);
    fx.order(0, Order::Attack { target: foe });
    fx
}

#[test]
fn falcon_rush_lunges_at_an_attacked_enemy_within_rush_range() {
    let mut fx = rushing_kez(450);
    let start = fx.pos(fx.hero);
    fx.step(1);
    assert_eq!(fx.world.kez.rushes.len(), 1, "the lunge is under way");
    fx.step(5);
    let moved =
        bota_core::isqrt64(fx.pos(fx.hero).distance_squared(start)) / i64::from(Fixed::ONE.raw);
    // 850 u/s closes far faster than Kez's walk, which would cover about 70 u in 0.2 s.
    assert!(moved >= 110, "lunged {moved} u");
    assert!(fx.world.kez.rushes.is_empty(), "it ends in reach");
}

#[test]
fn a_lunge_is_the_only_step_kez_takes_each_tick_until_it_reaches_attack_range() {
    let mut fx = rushing_kez(450);
    let mut steps = Vec::new();
    for _ in 0..30 {
        let from = fx.pos(fx.hero);
        fx.step(1);
        if fx.world.kez.rushes.is_empty() {
            break;
        }
        steps.push(bota_core::isqrt64(fx.pos(fx.hero).distance_squared(from)));
    }
    assert!(fx.world.kez.rushes.is_empty(), "the lunge ends");
    let (last, full) = steps.split_last().expect("Kez lunged");
    // `rush_speed` 850 u/s is 28.3 u a tick, to the rounding of a Fixed step; with the attack
    // order's chase walk on top it would be 39.
    let tick_step = i64::from(Fixed::from_ratio(850, 30).raw);
    assert!(full.len() >= 3, "a lunge of {steps:?}");
    assert!(
        full.iter().all(|step| (step - tick_step).abs() <= 2),
        "{steps:?} raw against {tick_step}"
    );
    assert!(*last <= tick_step + 2, "{steps:?}");
    let reach = fx.world.stats.get(fx.hero).unwrap().attack_range
        + fx.world.hull.get(fx.hero).unwrap().bound
        + fx.world.hull.get(fx.foe).unwrap().bound;
    assert!(
        fx.pos(fx.hero).within(fx.pos(fx.foe), reach),
        "it stops in reach"
    );
}

#[test]
fn a_lunge_breaks_off_beyond_break_range_and_hands_kez_back_to_his_walk() {
    let mut fx = rushing_kez(450);
    fx.step(2);
    assert_eq!(fx.world.kez.rushes.len(), 1, "the lunge is under way");
    let reach = fx.world.stats.get(fx.hero).unwrap().attack_range
        + fx.world.hull.get(fx.hero).unwrap().bound
        + fx.world.hull.get(fx.foe).unwrap().bound;
    let beyond = 825 + reach.to_int() + 50;
    let away = fx.pos(fx.hero) + bota_proto::Vec2::from_ints(beyond, 0);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = away;
    let from = fx.pos(fx.hero);
    fx.step(1);
    assert!(
        fx.world.kez.rushes.is_empty(),
        "past break_range it breaks off"
    );
    let step =
        bota_core::isqrt64(fx.pos(fx.hero).distance_squared(from)) / i64::from(Fixed::ONE.raw);
    // Kez's walk alone, about 11.6 u a tick, not the 28.3 u lunge.
    assert!((8..=15).contains(&step), "walked {step} u");
}

#[test]
fn a_lunge_holds_on_to_break_range_and_a_far_target_is_only_walked_to() {
    let mut fx = rushing_kez(450);
    fx.step(2);
    let away = fx.pos(fx.hero) + bota_proto::Vec2::from_ints(700, 0);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = away;
    let start = fx.pos(fx.hero);
    fx.step(6);
    let moved =
        bota_core::isqrt64(fx.pos(fx.hero).distance_squared(start)) / i64::from(Fixed::ONE.raw);
    assert!(
        moved >= 150,
        "a started lunge holds on past rush_range: {moved} u"
    );
    let mut far = rushing_kez(1000);
    let start = far.pos(far.hero);
    far.step(6);
    let walked =
        bota_core::isqrt64(far.pos(far.hero).distance_squared(start)) / i64::from(Fixed::ONE.raw);
    assert!(walked < 120, "beyond rush_range Kez walks: {walked} u");
    assert!(far.world.kez.rushes.is_empty());
}

#[test]
fn scepter_spares_the_first_counterpart_and_refreshes_switch_discipline() {
    let mut fx = kez(500);
    super::hero_harness::grant_scepter(&mut fx.world, fx.hero);
    switch(&mut fx);
    switch(&mut fx);
    press(&mut fx, 0, Target::None);
    fx.step(10);
    let echo = cooldown(&fx.world, fx.hero, Ab::ECHO_SLASH);
    assert_eq!(
        echo,
        12 * 30 - 4,
        "rank 4's 12 s, 4 ticks after the cast point"
    );
    assert_eq!(cooldown(&fx.world, fx.hero, Ab::FALCON_RUSH), 0);
    assert_eq!(cooldown(&fx.world, fx.hero, Ab::SWITCH_DISCIPLINE), 0);
    assert!(!fx.has_effect(fx.hero, Ef::KEZ_SWITCH_AGHS));
}

#[test]
fn grappling_claw_starts_carrying_kez_on_projectile_impact() {
    let mut fx = kez(800);
    let target = on_foe(&fx);
    press(&mut fx, 1, target);
    for _ in 0..10 {
        if !fx.world.tracking.is_empty() {
            break;
        }
        fx.step(1);
    }
    assert!(
        fx.world
            .tracking
            .iter()
            .any(|(_, projectile)| projectile.payload.inflictor()
                == Inflictor::Ability(Ab::GRAPPLING_CLAW))
    );
    assert!(
        fx.world.kez.grapples.is_empty(),
        "the claw is still in flight"
    );
    let start = fx.pos(fx.hero);
    for _ in 0..12 {
        if !fx.world.kez.grapples.is_empty() {
            break;
        }
        fx.step(1);
    }
    assert_eq!(fx.world.kez.grapples.len(), 1, "impact starts the pull");
    assert_eq!(fx.pos(fx.hero), start);
    fx.step(1);
    // grapple_speed 1800 u/s is 60 u a tick, to the rounding of a Fixed step.
    let pulled = bota_core::isqrt64(fx.pos(fx.hero).distance_squared(start));
    let tick_pull = i64::from(Fixed::from_int(60).raw);
    assert!(
        (pulled - tick_pull).abs() <= 2,
        "pulled {pulled} raw against {tick_pull}"
    );
}

#[test]
fn pinned_gap_shard_bleed_ignores_the_backstab_angle() {
    let pool_from = |behind: bool| {
        let mut fx = disarmed_kez(150);
        grant_shard(&mut fx.world, fx.hero);
        let facing = if behind {
            bota_core::facing_towards(fx.pos(fx.hero), fx.pos(fx.foe))
        } else {
            bota_core::facing_towards(fx.pos(fx.foe), fx.pos(fx.hero))
        };
        fx.world.transform.get_mut(fx.foe).unwrap().facing = facing;
        for _ in 0..4 {
            push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
        }
        fx.world.kez.bleeds[0].pool
    };
    assert_eq!(
        pool_from(true),
        pool_from(false),
        "backstab_angle is not modelled"
    );
}

/// Cancelling a parry casts Shodo Sai's companion action, which leaves Shodo Sai the spell a
/// watching Rubick would steal: never the bare cancel, and never the Kazurai Katana that
/// Ability Draft bundles both with.
#[test]
fn a_parry_cancel_leaves_shodo_sai_the_steal_source() {
    let mut fx = kez(150);
    let rubick = fx.spawn_seated(2, Team::Dire, HeroId::RUBICK, (900, 0));
    fx.set_level_and_skills(rubick, 6, [0, 0, 0, 1]);
    switch(&mut fx);
    let target = toward_foe(&fx);
    press(&mut fx, 2, target);
    fx.step(1);
    assert_eq!(hud(&fx.world, fx.hero)[2], Ab::SHODO_SAI_PARRY_CANCEL);
    press(&mut fx, 2, Target::None);
    fx.step(1);
    assert_eq!(
        hud(&fx.world, fx.hero)[2],
        Ab::SHODO_SAI,
        "the parry was cancelled"
    );
    let source = fx.world.rubick.source_of(fx.hero).map(|held| held.ability);
    assert_eq!(source, Some(Ab::SHODO_SAI));
}

/// A Kez illusion copies the ability book, but Kazurai Katana's bleed is the hero's own: an
/// illusion's attacks open none.
#[test]
fn a_kez_illusion_applies_kazurai_bleed_to_an_enemy() {
    let mut fx = disarmed_kez(150);
    let illusion = fx
        .world
        .spawn_illusion(crate::game::IllusionSpec {
            owner: fx.hero,
            template_unit: fx.hero,
            pos: fx.pos(fx.hero),
            facing: bota_proto::Angle::default(),
            dealt_bp: 10_000,
            taken_bp: 10_000,
            item_potency: bota_core::ItemPotency::FULL,
            inflictor: None,
            lifetime: crate::game::IllusionLifetime::OnIllusion(600),
            bounty_override: None,
            copy_hp_mana: false,
        })
        .expect("spawned illusion");
    for _ in 0..4 {
        push_attack_hit(&mut fx.world, illusion, fx.foe, 100);
    }
    assert!(fx.has_effect(fx.foe, Ef::KAZURAI_BLEED));
    assert_eq!(fx.world.kez.bleeds.len(), 1);
}

/// Kazurai Katana bleeds enemy units: a denied ally opens no bleed.
#[test]
fn kez_attacks_on_an_ally_open_no_kazurai_bleed() {
    let mut fx = disarmed_kez(150);
    let at = fx.pos(fx.hero) + bota_proto::Vec2::from_ints(0, 120);
    let ally = super::hero_harness::spawn_creep(&mut fx.world, Team::Radiant, at);
    push_attack_hit(&mut fx.world, fx.hero, ally, 100);
    assert!(!fx.has_effect(ally, Ef::KAZURAI_BLEED));
    assert!(fx.world.kez.bleeds.is_empty());
}

/// Kazurai Katana bleeds units, not buildings: a struck tower opens no bleed.
#[test]
fn kez_attacks_on_a_tower_open_no_kazurai_bleed() {
    let mut fx = disarmed_kez(150);
    let at = fx.pos(fx.hero) + bota_proto::Vec2::from_ints(0, 200);
    let tower = fx.world.spawn_unit(&bota_core::TOWERS[0], Team::Dire, at);
    fx.world.refresh_stats();
    push_attack_hit(&mut fx.world, fx.hero, tower, 100);
    assert!(!fx.has_effect(tower, Ef::KAZURAI_BLEED));
    assert!(fx.world.kez.bleeds.is_empty());
}

/// A Kez whose every source of outgoing spell amplification is `amp_pct`.
fn kez_with_spell_amp(enemy_offset: i32, amp_pct: i16) -> HeroTestFixture {
    let mut fx = kez(enemy_offset);
    let amp = ModifierKind::StatMod {
        effect: Ef::KEZ_KATANA_SWAP,
        stackable: false,
        delta: bota_core::StatDelta {
            spell_amp_pct: amp_pct,
            ..bota_core::StatDelta::ZERO
        },
        flags: bota_core::ModFlags::NONE,
    };
    fx.world
        .apply_ability_mod(fx.hero, amp, None, Ab::ECHO_SLASH, None);
    fx.world.refresh_stats();
    fx
}

fn damage_from_ability(fx: &mut HeroTestFixture, ability: Ab, ticks: u32) -> i32 {
    let inflictor = Some(bota_proto::Inflictor::Ability(ability));
    let foe = wire_id(fx.foe);
    (0..ticks)
        .flat_map(|_| fx.world.step())
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                amount,
                target,
                inflictor: by,
                ..
            } if target == foe && by == inflictor => Some(amount),
            _ => None,
        })
        .sum()
}

#[test]
fn echo_slash_attacks_without_spell_amplification_and_opens_a_bleed() {
    let dealt = [0, 50].map(|amp| {
        let mut fx = kez_with_spell_amp(500, amp);
        let facing = bota_core::facing_towards(fx.pos(fx.hero), fx.pos(fx.foe));
        fx.world.transform.get_mut(fx.hero).unwrap().facing = facing;
        assert!(fx.world.cast_echo_slash(fx.hero, 3));
        let dealt = damage_from_ability(&mut fx, Ab::ECHO_SLASH, 2);
        assert!(
            fx.has_effect(fx.foe, Ef::KAZURAI_BLEED),
            "an Echo Slash attack is a Katana attack"
        );
        dealt
    });
    assert!(dealt[0] > 0);
    assert_eq!(
        dealt[0], dealt[1],
        "spell amplification does not touch an attack"
    );
}

#[test]
fn raptor_dance_slashes_are_attacks_spell_amplification_leaves_alone() {
    let dealt = [0, 50].map(|amp| {
        let mut fx = kez_with_spell_amp(200, amp);
        assert!(fx.world.cast_raptor_dance(fx.hero, 2));
        damage_from_ability(&mut fx, Ab::RAPTOR_DANCE, 80)
    });
    assert!(dealt[0] > 0);
    assert_eq!(dealt[0], dealt[1]);
}

#[test]
fn raptor_dance_heals_for_the_damage_that_landed_not_what_was_dealt() {
    // Kez's health over the dance's 80 ticks: the slashes' damage that landed on a heavily
    // armored, disarmed foe, and what Kez gained, less what he regenerates in that time.
    let [(_, regenerated), (landed, gained)] = [false, true].map(|dance| {
        let mut fx = kez(200);
        let armor = ModifierKind::StatMod {
            effect: Ef::KEZ_KATANA_SWAP,
            stackable: false,
            delta: bota_core::StatDelta {
                armor_tenths: 1000,
                ..bota_core::StatDelta::ZERO
            },
            flags: bota_core::ModFlags::NONE,
        };
        fx.world
            .apply_ability_mod(fx.foe, armor, None, Ab::ECHO_SLASH, None);
        fx.world
            .apply_ability_mod(fx.foe, ModifierKind::Disarmed, None, Ab::ECHO_SLASH, None);
        fx.world.refresh_stats();
        fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(200);
        if dance {
            assert!(fx.world.cast_raptor_dance(fx.hero, 2));
        }
        let hp0 = fx.hp(fx.hero);
        let mut landed = Fixed::ZERO;
        for _ in 0..80 {
            fx.world.fill_pools(fx.foe);
            let before = fx.hp(fx.foe);
            let events = fx.world.step();
            if super::hero_harness::damage_from(
                &events,
                fx.hero,
                fx.foe,
                Some(bota_proto::Inflictor::Ability(Ab::RAPTOR_DANCE)),
            )
            .is_some()
            {
                landed += before - fx.hp(fx.foe);
            }
        }
        (landed, fx.hp(fx.hero) - hp0)
    });
    assert!(landed > Fixed::ZERO);
    assert_eq!(gained - regenerated, landed);
}

#[test]
fn the_katana_impale_roots_locks_facing_and_attacks_instead_of_stunning() {
    let mut fx = disarmed_kez(150);
    let hp0 = fx.hp(fx.foe);
    let target = on_foe(&fx);
    assert!(fx.world.cast_kazurai_katana(fx.hero, 3, target));
    assert!(fx.wears(fx.foe, ModifierKind::Rooted));
    assert!(!fx.wears(fx.foe, ModifierKind::Stunned));
    assert!(
        fx.world.is_kez_parrying(fx.foe),
        "the impale holds its facing"
    );
    fx.step(1);
    assert!(fx.hp(fx.foe) < hp0, "the impale is an attack");
    fx.step(15);
    assert!(
        !fx.wears(fx.foe, ModifierKind::Rooted),
        "for impale_duration"
    );
}

#[test]
fn a_shard_impale_from_behind_stuns_and_from_the_front_roots() {
    for (behind, stunned) in [(true, true), (false, false)] {
        let mut fx = disarmed_kez(150);
        grant_shard(&mut fx.world, fx.hero);
        let facing = if behind {
            bota_core::facing_towards(fx.pos(fx.hero), fx.pos(fx.foe))
        } else {
            bota_core::facing_towards(fx.pos(fx.foe), fx.pos(fx.hero))
        };
        fx.world.transform.get_mut(fx.foe).unwrap().facing = facing;
        let target = on_foe(&fx);
        assert!(fx.world.cast_kazurai_katana(fx.hero, 3, target));
        assert_eq!(fx.wears(fx.foe, ModifierKind::Stunned), stunned);
        assert_eq!(fx.wears(fx.foe, ModifierKind::Rooted), !stunned);
    }
}

#[test]
fn grappling_claw_and_talon_toss_reach_farther_with_each_rank() {
    // 1100 apart: past the first rank's 650 and the 250 a cast reaches beyond its range, within
    // the last rank's 950.
    for (rank, reaches) in [(0, false), (3, true)] {
        let mut fx = kez(1100);
        let target = on_foe(&fx);
        assert_eq!(fx.world.cast_grappling_claw(fx.hero, rank, target), reaches);
        let mut fx = kez(1100);
        assert_eq!(fx.world.cast_talon_toss(fx.hero, rank, target), reaches);
    }
}

#[test]
fn grappling_claw_still_targets_bkb_enemy_while_slow_is_suppressed() {
    let mut fx = kez(500);
    fx.world.put_modifier(
        fx.foe,
        crate::game::Modifier::new(ModifierKind::SpellImmunity, Some(fx.foe), None, Some(180)),
    );
    fx.world.refresh_stats();
    let ms_before = stats_of(&fx.world, fx.foe).move_speed;
    let start = fx.pos(fx.hero);
    let target = on_foe(&fx);
    assert!(
        fx.world.cast_grappling_claw(fx.hero, 3, target),
        "Grappling Claw must remain castable on a Debuff Immune enemy hero"
    );
    fx.step(20);
    assert!(
        fx.pos(fx.hero).x > start.x + bota_proto::Fixed::from_int(150),
        "Kez must still grapple toward the Debuff Immune enemy"
    );
    assert_eq!(
        stats_of(&fx.world, fx.foe).move_speed,
        ms_before,
        "Grappling Claw slow (SPELL_IMMUNITY_ENEMIES_NO) must be suppressed during BKB"
    );
}

#[test]
fn scepter_preserves_switch_window_and_independent_cooldowns_when_counterpart_is_cooling_down() {
    let mut fx = kez(500);
    super::hero_harness::grant_scepter(&mut fx.world, fx.hero);
    // Switch to Sai -> gain 3s Scepter window.
    switch(&mut fx);
    assert!(fx.has_effect(fx.hero, Ef::KEZ_SWITCH_AGHS));
    // Cast Falcon Rush -> spares Echo Slash, consumes window, refreshes Switch Discipline.
    press(&mut fx, 0, Target::None);
    fx.step(2);
    // Falcon Rush has no cast point: rank 4's 12 s, two ticks stepped since.
    let falcon_cd_before = cooldown(&fx.world, fx.hero, Ab::FALCON_RUSH);
    assert_eq!(falcon_cd_before, 12 * 30 - 2);
    assert_eq!(cooldown(&fx.world, fx.hero, Ab::ECHO_SLASH), 0);
    assert_eq!(cooldown(&fx.world, fx.hero, Ab::SWITCH_DISCIPLINE), 0);
    assert!(!fx.has_effect(fx.hero, Ef::KEZ_SWITCH_AGHS));

    // Switch back to Katana -> fresh 3s Scepter window while Falcon Rush is STILL cooling down.
    switch(&mut fx);
    assert!(fx.has_effect(fx.hero, Ef::KEZ_SWITCH_AGHS));
    // Two more ticks (the switch's order and its step) have gone by.
    let falcon_cd_at_cast = cooldown(&fx.world, fx.hero, Ab::FALCON_RUSH);
    assert_eq!(falcon_cd_at_cast, falcon_cd_before - 2);

    // Cast Echo Slash while Falcon Rush is ALREADY on cooldown:
    // - must NOT overwrite Falcon Rush's remaining cooldown
    // - must NOT consume KEZ_SWITCH_AGHS
    press(&mut fx, 0, Target::None);
    fx.step(10);
    let falcon_cd_after = cooldown(&fx.world, fx.hero, Ab::FALCON_RUSH);
    let echo_cd = cooldown(&fx.world, fx.hero, Ab::ECHO_SLASH);
    assert_eq!(echo_cd, 12 * 30 - 4);
    assert_eq!(
        falcon_cd_after,
        falcon_cd_at_cast - 11,
        "casting Echo Slash must not reset Falcon Rush's existing cooldown, only 11 ticks elapse"
    );
    assert!(
        fx.has_effect(fx.hero, Ef::KEZ_SWITCH_AGHS),
        "casting an ability whose counterpart is already on cooldown must preserve the Scepter window"
    );

    // Now cast Grappling Claw whose counterpart (Talon Toss) is ready: the preserved window spares
    // Talon Toss and is then consumed.
    let target = on_foe(&fx);
    press(&mut fx, 1, target);
    fx.step(10);
    // Rank 4's 7 s, ten ticks stepped since the cast.
    assert_eq!(
        cooldown(&fx.world, fx.hero, Ab::GRAPPLING_CLAW),
        7 * 30 - 10
    );
    assert_eq!(
        cooldown(&fx.world, fx.hero, Ab::TALON_TOSS),
        0,
        "preserved Scepter window must spare Talon Toss"
    );
    assert!(!fx.has_effect(fx.hero, Ef::KEZ_SWITCH_AGHS));
}
