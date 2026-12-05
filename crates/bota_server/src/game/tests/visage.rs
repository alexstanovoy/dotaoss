//! Visage (`npc_dota_hero_visage`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use crate::game::{Dispel, DispelPower, MAX_FAMILIARS_PER_OWNER, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};

const GRAVE_CHILL: u8 = 0;
const SOUL_ASSUMPTION: u8 = 1;
const CLOAK_STONE_FORM: u8 = 2;
const SILENT_AS_THE_GRAVE: u8 = 4;
const SUMMON_FAMILIARS: u8 = 5;
const STONE_FORM_SELF_CAST: u8 = 3;

/// The damage the events say `unit` took.
fn damage_taken(events: &[crate::game::Event], unit: crate::game::Entity) -> i32 {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged { target, amount, .. } if target == wire_id(unit) => {
                Some(amount)
            }
            _ => None,
        })
        .sum()
}

/// The whole-number hits `source` landed on `target` with `ability`, in order.
fn hits_by(
    events: &[crate::game::Event],
    source: crate::game::Entity,
    target: crate::game::Entity,
    ability: AbilityId,
) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                source: from,
                target: on,
                inflictor: Some(bota_proto::Inflictor::Ability(with)),
                amount,
                ..
            } if from == Some(wire_id(source)) && on == wire_id(target) && with == ability => {
                Some(amount)
            }
            _ => None,
        })
        .collect()
}

/// The events of the next `ticks` ticks.
fn steps(fx: &mut HeroTestFixture, ticks: u32) -> Vec<crate::game::Event> {
    (0..ticks).flat_map(|_| fx.world.step()).collect()
}

fn visage_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::VISAGE, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

#[test]
fn visage_l1_stats_and_grave_chill_steals_speed_for_visage_and_familiars() {
    let mut fx = visage_fixture(400);
    let s1 = stats_of(&fx.world, fx.hero);
    assert_eq!(s1.move_speed, Fixed::from_int(285));
    assert_eq!(s1.attack_range, Fixed::from_int(600));

    fx.set_level_and_skills(fx.hero, 15, [4, 0, 0, 0, 1, 1, 1]);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_FAMILIARS), Target::None,)
    );
    fx.step(1);
    let fams = fx.world.visage_familiars_of(fx.hero);
    assert_eq!(fams.len(), 2);

    let foe_ms0 = stats_of(&fx.world, fx.foe).move_speed;
    let hero_ms0 = stats_of(&fx.world, fx.hero).move_speed;
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GRAVE_CHILL),
        Target::Unit(wire_id(fx.foe)),
    ));
    fx.step(10);
    assert!(fx.has_effect(fx.foe, EffectId::GRAVE_CHILL_DEBUFF));
    assert!(fx.has_effect(fx.hero, EffectId::GRAVE_CHILL_BUFF));
    assert!(fx.has_effect(fams[0], EffectId::GRAVE_CHILL_BUFF));
    // visage_grave_chill movespeed_bonus 30 at rank 4: a slow of 30% of Pudge's 280 and a haste of
    // 30% of Visage's 285.
    assert_eq!(
        (
            stats_of(&fx.world, fx.foe).move_speed - foe_ms0,
            stats_of(&fx.world, fx.hero).move_speed - hero_ms0
        ),
        (
            Fixed::from_int(-(280 * 30 / 100)),
            Fixed::from_ratio(285 * 30, 100)
        ),
        "grave chill slows the target and hastens Visage by its 30%"
    );

    // Linken's Sphere blocks Grave Chill.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[GRAVE_CHILL as usize].cooldown = 0;
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx.world.refresh_stats();
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GRAVE_CHILL),
        Target::Unit(wire_id(fx.foe)),
    ));
    fx.step(10);
    assert!(
        !fx.has_effect(fx.foe, EffectId::GRAVE_CHILL_DEBUFF),
        "Linken's must block Grave Chill"
    );
}

#[test]
fn soul_assumption_accumulates_charges_bursts_and_talents() {
    let mut fx = visage_fixture(500);
    fx.set_level_and_skills(fx.hero, 20, [0, 4, 0, 0, 1, 0, 0]);
    fx.world.learn_talent(fx.hero, TalentSlot(1)); // L10R -1s CD (4 -> 3s)
    fx.world.learn_talent(fx.hero, TalentSlot(2)); // L15L target_count = 3
    fx.world.learn_talent(fx.hero, TalentSlot(5)); // L20R +30 dmg/charge (70 -> 100)
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, AbilityId::SOUL_ASSUMPTION, 4),
        3 * rules::TICKS_PER_SECOND
    );

    let foe_pos = fx.pos(fx.foe);
    let extra1 = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + rules::units(120),
            y: foe_pos.y,
        },
    );
    let extra2 = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: foe_pos.x - rules::units(120),
            y: foe_pos.y,
        },
    );
    fx.world.refresh_stats();

    // Deal 350 hero damage nearby -> 3 Soul Assumption charges.
    fx.world
        .push_hit(Some(fx.hero), fx.foe, 350, DamageKind::Pure, None);
    fx.step(1);
    assert_eq!(fx.world.soul_assumption_charges(fx.hero, 3), 3);

    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(SOUL_ASSUMPTION),
        Target::Unit(wire_id(fx.foe)),
    ));
    // After cast point (6 ticks), charges are consumed while the bolt is still in flight.
    let mut events = steps(&mut fx, 8);
    assert_eq!(
        fx.world.soul_assumption_charges(fx.hero, 3),
        0,
        "casting Soul Assumption must consume charges"
    );
    events.extend(steps(&mut fx, 25));
    // soul_base_damage 20 and, for each of the 3 charges, soul_charge_damage 70 and the talent's 30.
    let raw = 20 + 3 * (70 + 30);
    // 20 + 3 * 100 = 320 Magical through Pudge's 27 % magic resistance: 233.6, reported 234.
    assert_eq!(
        hits_by(&events, fx.hero, fx.foe, AbilityId::SOUL_ASSUMPTION),
        [234],
        "Soul Assumption with 3 charges and the L20R talent"
    );
    assert_eq!(
        (
            hits_by(&events, fx.hero, extra1, AbilityId::SOUL_ASSUMPTION),
            hits_by(&events, fx.hero, extra2, AbilityId::SOUL_ASSUMPTION)
        ),
        (vec![raw], vec![raw]),
        "the L15L talent sends it to 3 targets, and a creep has no magic resistance"
    );
}

#[test]
fn gravekeepers_cloak_layers_aura_break_and_recovery_talent() {
    let mut fx = visage_fixture(400);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 4, 0, 1, 1, 1]);
    fx.world.learn_talent(fx.hero, TalentSlot(7)); // L25R -2s recovery (4s -> 2s)
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_FAMILIARS), Target::None,)
    );
    fx.step(2);
    let fam = fx.world.visage_familiars_of(fx.hero)[0];
    assert!(fx.has_effect(fx.hero, EffectId::GRAVEKEEPERS_CLOAK));
    assert!(fx.has_effect(fam, EffectId::GRAVEKEEPERS_CLOAK_AURA));

    // At 4 layers (L4 = 80% DR), 500 Pure hero damage is reduced to 100 and sheds 1 layer.
    fx.world
        .push_hit(Some(fx.foe), fx.hero, 500, DamageKind::Pure, None);
    let taken = damage_taken(&steps(&mut fx, 2), fx.hero);
    assert_eq!(
        taken, 100,
        "4 layers of L4 Cloak must reduce 500 damage by 80% to 100"
    );
    assert_eq!(fx.world.visage.cloak_recoveries.len(), 1);

    // After 2s (60 ticks, with L25R talent), the lost layer recovers.
    fx.step(65);
    assert!(
        fx.world.visage.cloak_recoveries.is_empty(),
        "L25R talent must recover Cloak layer in 2s"
    );

    // Break preserves damage reduction of existing Cloak layers while disabling new layer recovery.
    fx.world.apply_ability_mod(
        fx.hero,
        ModifierKind::StatMod {
            effect: EffectId::SILENCED,
            delta: StatDelta::ZERO,
            flags: ModFlags::BROKEN.and(bota_core::ModFlags::UNDISPELLABLE),
            stackable: false,
        },
        Some(fx.foe),
        AbilityId::GRAVEKEEPERS_CLOAK,
        Some(60),
    );
    fx.step(2);
    fx.world
        .push_hit(Some(fx.foe), fx.hero, 200, DamageKind::Pure, None);
    let taken_brk = damage_taken(&steps(&mut fx, 1), fx.hero);
    assert_eq!(
        taken_brk, 40,
        "Dota 7.42a: Break must preserve the 80% damage reduction of the four existing Cloak layers"
    );
    assert!(fx.world.visage.cloak_recoveries.is_empty());
}

#[test]
fn summon_familiars_recast_stone_form_and_l10_l20_l25_talents() {
    let mut fx = visage_fixture(150);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 0, 1, 3, 3]);
    let dmg_before = stats_of(&fx.world, fx.hero).damage;
    fx.world.learn_talent(fx.hero, TalentSlot(4)); // L20L -1 armor/hit
    fx.world.learn_talent(fx.hero, TalentSlot(6)); // L25L +1 Familiar (3 total)
    fx.world.refresh_stats();

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_FAMILIARS), Target::None,)
    );
    fx.step(1);
    let fams1 = fx.world.visage_familiars_of(fx.hero);
    assert_eq!(fams1.len(), MAX_FAMILIARS_PER_OWNER);
    assert!(stats_of(&fx.world, fams1[0]).flies);
    let familiar_damage = stats_of(&fx.world, fams1[0]).damage;
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    assert_eq!(stats_of(&fx.world, fx.hero).damage, dmg_before + 6);
    assert_eq!(stats_of(&fx.world, fams1[0]).damage, familiar_damage + 6);

    // Recasting Summon Familiars replaces previous Familiars (never exceeds cap).
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[SUMMON_FAMILIARS as usize].cooldown = 0;
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_FAMILIARS), Target::None,)
    );
    fx.step(1);
    let fams2 = fx.world.visage_familiars_of(fx.hero);
    assert_eq!(fams2.len(), MAX_FAMILIARS_PER_OWNER);
    assert!(
        !fx.world.alive(fams1[0]),
        "recast must replace old Familiars"
    );

    // L20L talent: attack from Familiar applies stacking armor reduction.
    let armor0 = stats_of(&fx.world, fx.foe).armor;
    push_attack_hit(&mut fx.world, fams2[0], fx.foe, 40);
    fx.step(1);
    assert!(fx.has_effect(fx.foe, EffectId::VISAGE_ARMOR_REDUCTION));
    assert_eq!(
        armor0 - stats_of(&fx.world, fx.foe).armor,
        Fixed::ONE,
        "the talent's armor_reduction_per_hit 1 for the one hit"
    );

    // Linked sub-ability Familiar Stone Form drops nearest Familiar after 0.55s delay,
    // stunning and damaging nearby enemy and turning Familiar invulnerable.
    let foe_hp0 = fx.hp(fx.foe).to_int();
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_FORM_SELF_CAST), Target::None,)
    );
    fx.step(20);
    assert!(fx.has_effect(fx.foe, EffectId::STUNNED));
    assert!(fx.hp(fx.foe).to_int() < foe_hp0);
    assert!(
        fams2
            .iter()
            .any(|&f| fx.has_effect(f, EffectId::FAMILIAR_STONE_FORM)),
        "dropped Familiar must enter invulnerable Stone Form"
    );
}

#[test]
fn stone_form_self_cast_shard_and_silent_as_the_grave_innate_scepter() {
    let mut fx = visage_fixture(150);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 4, 0, 1, 3, 3]);

    // Innate Silent as the Grave works at L1+ with hero-level-scaled CD (45.5 - 0.5 * 18 = 36.5s).
    let cd = fx
        .world
        .ability_cooldown(fx.hero, AbilityId::SILENT_AS_THE_GRAVE, 1);
    assert_eq!(cd, 1095);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SILENT_AS_THE_GRAVE), Target::None,)
    );
    fx.step(1);
    assert!(fx.has_effect(fx.hero, EffectId::SILENT_AS_THE_GRAVE));
    assert!(stats_of(&fx.world, fx.hero).flies);
    assert!(!stats_of(&fx.world, fx.hero).hides);

    assert!(!fx.has_effect(fx.hero, EffectId::SILENT_AS_THE_GRAVE_BONUS));
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_FAMILIARS), Target::None)
    );
    assert!(!stats_of(&fx.world, fx.hero).flies);
    assert!(fx.has_effect(fx.hero, EffectId::SILENT_AS_THE_GRAVE_BONUS));

    // Scepter upgrades Silent as the Grave with Invisibility.
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[SILENT_AS_THE_GRAVE as usize].cooldown = 0;
    fx.step(1);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SILENT_AS_THE_GRAVE), Target::None,)
    );
    fx.step(1);
    assert!(stats_of(&fx.world, fx.hero).hides);

    // Shard activates Gravekeeper's Cloak (65s CD, 125 mana, invulnerability and AoE).
    super::hero_harness::purchase_shard(&mut fx.world, fx.hero);
    fx.step(1);
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, AbilityId::CLOAK_STONE_FORM, 1),
        65 * rules::TICKS_PER_SECOND
    );
    assert_eq!(
        fx.world
            .ability_mana_cost(fx.hero, AbilityId::CLOAK_STONE_FORM, 1),
        125
    );
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.settle();
    fx.use_item(1, 0, Target::None);
    assert!(fx.world.is_debuff_immune(fx.foe));
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(CLOAK_STONE_FORM), Target::None)
    );
    let damage = fx.step_hits_of(
        20,
        fx.foe,
        bota_proto::Inflictor::Ability(AbilityId::CLOAK_STONE_FORM),
    );
    assert!(fx.has_effect(fx.hero, EffectId::VISAGE_STONE_FORM));
    assert!(stats_of(&fx.world, fx.hero).invulnerable);
    assert!(!fx.world.held(fx.foe));
    // Stone Form strikes for 140 Magical through 27% resistance and Avatar’s 60%.
    assert_eq!(damage, [41]);
}

#[test]
fn visage_reset_hero_teardown_and_linked_sub_ability_rules() {
    let mut fx = visage_fixture(300);
    fx.set_level_and_skills(fx.hero, 18, [1, 1, 1, 0, 1, 2, 0]);
    grant_shard(&mut fx.world, fx.hero);
    fx.step(1);

    // sync_shard_abilities keeps linked sub-ability STONE_FORM_SELF_CAST at ult level.
    assert_eq!(
        fx.world
            .carried_level(fx.hero, AbilityId::STONE_FORM_SELF_CAST),
        2
    );
    // AbilityBook::can_raise rejects linked sub-ability.
    let book = fx.world.abilities.get(fx.hero).unwrap();
    assert!(!book.can_raise(STONE_FORM_SELF_CAST as usize, 18));

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_FAMILIARS), Target::None,)
    );
    fx.step(1);
    assert_eq!(fx.world.visage_familiars_of(fx.hero).len(), 2);
    fx.world
        .push_hit(Some(fx.foe), fx.hero, 200, DamageKind::Pure, None);
    fx.step(1);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_FORM_SELF_CAST), Target::None)
    );
    assert!(!fx.world.visage.pending_stone_forms.is_empty());
    assert!(!fx.world.visage.soul_damage.is_empty());
    assert!(!fx.world.visage.cloak_recoveries.is_empty());
    let mut original = fx.world.clone();
    let mut saved = original.clone();
    for _ in 0..30 {
        original.step();
        saved.step();
        assert_eq!(original.hash(), saved.hash());
    }

    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    assert!(fx.world.visage_familiars_of(fx.hero).is_empty());
    assert!(fx.world.visage.soul_damage.is_empty());
    assert!(fx.world.visage.cloak_recoveries.is_empty());
    assert!(fx.world.visage.pending_stone_forms.is_empty());
}

#[test]
fn familiar_stone_forms_cool_down_independently_and_recall_preserves_summon_cooldown() {
    let mut fx = visage_fixture(1200);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 1, 3, 3]);
    fx.cast(0, SUMMON_FAMILIARS, Target::None);
    let summon_cooldown = |fx: &HeroTestFixture| {
        fx.world.abilities.get(fx.hero).unwrap().slots[SUMMON_FAMILIARS as usize].cooldown
    };
    let (summoned_on, cooldown_then) = (fx.world.tick, summon_cooldown(&fx));
    assert_eq!(
        cooldown_then,
        100 * rules::TICKS_PER_SECOND,
        "visage_summon_familiars of rank 3 waits 100 s"
    );
    let familiars = fx.world.visage_familiars_of(fx.hero);
    let far = fx.mid + Vec2::from_ints(600, 0);
    fx.world.transform.get_mut(familiars[0]).unwrap().pos = far;
    fx.order(
        0,
        bota_proto::Order::ToggleAuto {
            slot: AbilitySlot(STONE_FORM_SELF_CAST),
        },
    );
    fx.cast(0, STONE_FORM_SELF_CAST, Target::Pos(far));
    assert_eq!(fx.world.visage.pending_stone_forms[0].unit, familiars[0]);
    assert_eq!(
        fx.world.abilities.get(familiars[0]).unwrap().slots[0].cooldown,
        330
    );
    fx.cast(0, STONE_FORM_SELF_CAST, Target::None);
    assert_eq!(fx.world.visage.pending_stone_forms[1].unit, familiars[1]);
    assert_eq!(
        fx.world.abilities.get(familiars[1]).unwrap().slots[0].cooldown,
        330
    );
    assert!(
        !fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_FORM_SELF_CAST), Target::None)
    );

    fx.step(200);
    fx.order(
        0,
        bota_proto::Order::ToggleAuto {
            slot: AbilitySlot(SUMMON_FAMILIARS),
        },
    );
    fx.cast(0, SUMMON_FAMILIARS, Target::None);
    assert_eq!(fx.world.visage.recalls.len(), 2);
    assert_eq!(
        summon_cooldown(&fx),
        cooldown_then - (fx.world.tick - summoned_on),
        "the recall leaves the wait of the summon running as it was"
    );
    fx.step(119);
    assert!(
        !fx.pos(familiars[0])
            .within(fx.pos(fx.hero), rules::units(100))
    );
    fx.step(1);
    assert!(
        fx.pos(familiars[0])
            .within(fx.pos(fx.hero), rules::units(100))
    );
}

#[test]
fn soul_charges_ignore_self_damage_and_lane_creeps_but_count_roshan() {
    let mut fx = visage_fixture(600);
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0, 1, 0, 0]);
    let lane_creep = fx
        .world
        .spawn_unit(&bota_core::MELEE_CREEP, Team::Dire, fx.mid);
    let roshan = fx
        .world
        .spawn_unit(&bota_core::ROSHAN, Team::Neutral, fx.mid);
    fx.world.settle();
    for (source, target) in [(fx.foe, fx.foe), (lane_creep, fx.hero)] {
        fx.world
            .push_hit(Some(source), target, 120, DamageKind::Pure, None);
    }
    fx.step(1);
    assert_eq!(fx.world.soul_assumption_charges(fx.hero, 3), 0);

    fx.world
        .push_hit(Some(roshan), fx.hero, 120, DamageKind::Pure, None);
    fx.step(1);
    assert_eq!(fx.world.soul_assumption_charges(fx.hero, 3), 1);
}

#[test]
fn soul_assumption_bolt_damages_a_bkb_target_without_recharging_itself() {
    let mut fx = visage_fixture(500);
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0, 1, 0, 0]);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.settle();
    fx.use_item(1, 0, Target::None);
    assert!(fx.world.is_debuff_immune(fx.foe));
    fx.world
        .push_hit(Some(fx.foe), fx.hero, 350, DamageKind::Pure, None);
    fx.step(1);
    fx.cast(0, SOUL_ASSUMPTION, Target::Unit(wire_id(fx.foe)));
    let events = steps(&mut fx, 35);
    // Base 20 plus three charges worth 70 each, through 27% resistance and Avatar.
    assert_eq!(
        hits_by(&events, fx.hero, fx.foe, AbilityId::SOUL_ASSUMPTION),
        [68]
    );
    assert_eq!(fx.world.soul_assumption_charges(fx.hero, 3), 0);
}

#[test]
fn silent_as_the_grave_ends_on_attack_launch_before_the_projectile_hits() {
    let mut fx = visage_fixture(550);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 1, 1, 1]);
    fx.cast(0, SUMMON_FAMILIARS, Target::None);
    for familiar in fx.world.visage_familiars_of(fx.hero) {
        fx.world.set_order(familiar, crate::game::UnitOrder::Stand);
    }
    fx.cast(0, SILENT_AS_THE_GRAVE, Target::None);
    let hp = fx.hp(fx.foe);
    fx.order(
        0,
        bota_proto::Order::Attack {
            target: Target::Unit(wire_id(fx.foe)),
        },
    );
    for _ in 0..30 {
        if !fx.has_effect(fx.hero, EffectId::SILENT_AS_THE_GRAVE) {
            break;
        }
        fx.step(1);
    }
    assert_eq!(fx.hp(fx.foe), hp);
    assert!(!stats_of(&fx.world, fx.hero).flies);
    assert!(fx.has_effect(fx.hero, EffectId::SILENT_AS_THE_GRAVE_BONUS));
    for familiar in fx.world.visage_familiars_of(fx.hero) {
        assert!(fx.has_effect(familiar, EffectId::SILENT_AS_THE_GRAVE));
        assert!(!fx.has_effect(familiar, EffectId::SILENT_AS_THE_GRAVE_BONUS));
    }
}

#[test]
fn familiar_last_hit_credits_visage_gold_and_cs() {
    let mut fx = HeroTestFixture::new(HeroId::VISAGE, 2000);
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 0, 0, 1]);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_FAMILIARS), Target::None)
    );
    fx.step(2);
    let familiar = *fx
        .world
        .visage_familiars_of(fx.hero)
        .first()
        .expect("Familiar spawned");
    let fam_pos = fx.pos(familiar);
    let creep = super::hero_harness::spawn_creep(
        &mut fx.world,
        Team::Dire,
        fam_pos + Vec2::from_ints(120, 0),
    );
    fx.world.refresh_sight();
    let gold_before = fx.world.seats[0].gold;
    let cs_before = fx.world.seats[0].last_hits;
    push_attack_hit(&mut fx.world, familiar, creep, 2500);
    fx.step(1);
    assert!(!fx.world.alive(creep));
    assert!(
        fx.world.seats[0].gold > gold_before,
        "Familiar last hit must award gold to Visage's seat"
    );
    assert_eq!(
        fx.world.seats[0].last_hits,
        cs_before + 1,
        "Familiar last hit must increment Visage's last-hit counter"
    );
}

#[test]
fn shard_makes_gravekeepers_cloak_directly_castable_as_stone_form() {
    let mut fx = visage_fixture(150);
    fx.set_level_and_skills(fx.hero, 15, [1, 1, 4, 0, 1, 2, 0]);
    let view_no_shard = fx.world.view(Team::Radiant);
    let cloak_no_shard = view_no_shard
        .unit(wire_id(fx.hero))
        .expect("visage")
        .abilities
        .iter()
        .find(|ab| ab.id == AbilityId::GRAVEKEEPERS_CLOAK)
        .expect("cloak slot");
    assert!(
        cloak_no_shard.passive,
        "Cloak is passive before Aghanim's Shard"
    );

    grant_shard(&mut fx.world, fx.hero);
    fx.step(1);

    let view_shard = fx.world.view(Team::Radiant);
    let cloak_shard = view_shard
        .unit(wire_id(fx.hero))
        .expect("visage")
        .abilities
        .iter()
        .find(|ab| ab.id == AbilityId::GRAVEKEEPERS_CLOAK)
        .expect("cloak slot");
    assert!(
        !cloak_shard.passive,
        "Shard makes Gravekeeper's Cloak active on the HUD"
    );
    assert_eq!(cloak_shard.mana_cost, Some(125));
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, AbilityId::GRAVEKEEPERS_CLOAK, 4),
        65 * rules::TICKS_PER_SECOND
    );

    let cloak_slot = view_shard
        .unit(wire_id(fx.hero))
        .expect("visage")
        .abilities
        .iter()
        .position(|ab| ab.id == AbilityId::GRAVEKEEPERS_CLOAK)
        .expect("cloak index") as u8;
    fx.cast(0, cloak_slot, Target::None);
    fx.step(20);
    assert!(
        fx.has_effect(fx.hero, EffectId::VISAGE_STONE_FORM),
        "casting Gravekeeper's Cloak directly with Shard must enter Stone Form"
    );
}
