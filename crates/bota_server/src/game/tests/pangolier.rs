//! End-to-end tests for Pangolier (`npc_dota_hero_pangolier`).

use bota_core::ModifierKind as Mk;
use bota_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, Order, TalentSlot, Target, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard};
use crate::game::{Entity, World, wire_id};

fn set_pango_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::SWASHBUCKLE => q,
                    Ab::SHIELD_CRASH => w,
                    Ab::LUCKY_SHOT => e,
                    Ab::GYROSHELL => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, u: Entity, id: Ab) -> AbilitySlot {
    let idx = world
        .abilities
        .get(u)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot present");
    AbilitySlot(idx as u8)
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn pangolier_spawn_stats_slots_and_fortune_favors_the_bold_innate() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 500);
    let s = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s.attributes.strength, Fixed::from_int(20));
    assert_eq!(s.attributes.agility, Fixed::from_int(17));
    assert_eq!(s.attributes.intelligence, Fixed::from_int(16));
    assert_eq!(s.move_speed, Fixed::from_int(300));
    assert_eq!(
        f.world.carried_level(f.hero, Ab::FORTUNE_FAVORS_THE_BOLD),
        1
    );

    let view = f.world.view_full();
    let pango_view = view
        .units
        .iter()
        .find(|u| u.id == wire_id(f.hero))
        .expect("pangolier in view");
    assert_eq!(
        pango_view
            .abilities
            .iter()
            .map(|slot| slot.id)
            .collect::<Vec<_>>(),
        [
            Ab::SWASHBUCKLE,
            Ab::SHIELD_CRASH,
            Ab::LUCKY_SHOT,
            Ab::GYROSHELL
        ],
        "Roll Up is the Shard's ability and the bar shows it only once the Shard is acquired"
    );
    let odds = bota_core::Odds::percent(17);
    assert_eq!(
        f.world.fortune_proc_odds(f.foe, f.hero, odds).get(),
        odds.get() / 2
    );

    f.step(12);
    assert!(
        f.world.has_fortune_favors_the_bold_debuff(f.foe),
        "Fortune Favors the Bold aura must affect nearby enemy"
    );

    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::SWASHBUCKLE, Some(90));
    f.world.ensure_stats(f.hero);
    assert_eq!(f.world.fortune_proc_odds(f.foe, f.hero, odds), odds);
    f.step(24);
    assert!(
        !f.world.has_fortune_favors_the_bold_debuff(f.foe),
        "Broken Pangolier must not apply Fortune Favors the Bold aura"
    );
}

#[test]
fn pangolier_swashbuckle_lands_at_anchor_and_slashes_perpendicular_to_dash() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 500);
    set_pango_skills(&mut f, 12, 4, 0, 4, 0);
    let start = f.pos(f.hero);
    let foe_hp_before = f.hp(f.foe);

    let mid = start + Vec2::from_ints(220, 0);
    f.world.transform.get_mut(f.foe).unwrap().pos = mid + Vec2::from_ints(0, 380);
    let expected_landing = f.world.resolve_landing_for(f.hero, mid).at;
    let swash_slot = slot_of(&f.world, f.hero, Ab::SWASHBUCKLE);
    f.cast(
        0,
        swash_slot.0,
        Target::Vector {
            start: mid,
            end: f.pos(f.foe),
        },
    );
    for _ in 0..12 {
        if !f.world.pangolier.swashbuckles.is_empty() {
            break;
        }
        f.step(1);
    }
    assert!(f.world.pangolier.swashbuckles[0].dashing);
    for _ in 0..12 {
        f.world.tick_pangolier();
        if !f.world.pangolier.swashbuckles[0].dashing {
            break;
        }
    }
    assert_eq!(f.pos(f.hero), expected_landing);
    f.step(16);
    assert!(
        f.hp(f.foe) < foe_hp_before - Fixed::from_int(100),
        "Swashbuckle 4 slashes must deal substantial Physical damage"
    );
    assert!(
        f.has_effect(f.foe, Ef::SWASHBUCKLE_SLOW),
        "Swashbuckle must apply slow debuff"
    );
}

#[test]
fn pangolier_lucky_shot_procs_on_attacks_and_ability_damage() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 140);
    set_pango_skills(&mut f, 10, 0, 0, 4, 0);
    let base_armor = f.world.stats.get(f.foe).unwrap().armor;

    let mut procced = false;
    for _ in 0..40 {
        f.world
            .perform_instant_attack(crate::game::InstantAttackSpec {
                damage_override: Some(4),
                can_miss: false,
                ..crate::game::InstantAttackSpec::with_procs(f.hero, f.foe)
            });
        f.step(1);
        if f.has_effect(f.foe, Ef::LUCKY_SHOT) {
            procced = true;
            break;
        }
    }
    assert!(procced, "Lucky Shot must proc deterministically");
    let debuffed_armor = f.world.stats.get(f.foe).unwrap().armor;
    let debuffed_as = f.world.stats.get(f.foe).unwrap().attack_speed;
    assert_eq!(
        base_armor - debuffed_armor,
        Fixed::from_int(8),
        "L4 Lucky Shot must reduce armor by 8"
    );
    assert_eq!(
        debuffed_as,
        Fixed::from_int(20), // attack_slow 140 at rank 4 floors at Dota's minimum 20
        "Lucky Shot must reduce attack speed"
    );

    learn_slot(&mut f.world, f.hero, 1);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::LUCKY_SHOT
        });
    f.world.ensure_stats(f.foe);
    for _ in 0..40 {
        f.world.push_spell_hit(
            Some(f.hero),
            Ab::SHIELD_CRASH,
            f.foe,
            4,
            bota_proto::DamageKind::Physical,
            bota_core::rules::NOMINAL_BP,
        );
        f.step(1);
        if f.has_effect(f.foe, Ef::LUCKY_SHOT) {
            break;
        }
    }
    assert_eq!(
        base_armor - f.world.stats.get(f.foe).unwrap().armor,
        Fixed::from_int(10),
        "L10R talent must increase Lucky Shot armor reduction to 10"
    );
}

#[test]
fn pangolier_shield_crash_hop_damage_barrier_and_scepter_slashes() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 250);
    set_pango_skills(&mut f, 12, 4, 4, 0, 0);
    let foe_hp_before = f.hp(f.foe);
    let start = f.pos(f.hero);

    let crash_slot = slot_of(&f.world, f.hero, Ab::SHIELD_CRASH);
    f.order(
        0,
        Order::Cast {
            slot: crash_slot,
            target: Target::None,
        },
    );
    f.step(20);
    assert_ne!(f.pos(f.hero), start, "Shield Crash must hop forward");
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Shield Crash must damage enemy in radius"
    );
    assert!(
        f.has_effect(f.hero, Ef::SHIELD_CRASH_BUFF),
        "Shield Crash hitting enemy hero must grant all-damage barrier"
    );

    let baseline = foe_hp_before - f.hp(f.foe);
    let mut upgraded = HeroTestFixture::new(HeroId::PANGOLIER, 250);
    set_pango_skills(&mut upgraded, 12, 4, 4, 0, 0);
    grant_scepter(&mut upgraded.world, upgraded.hero);
    let before = upgraded.hp(upgraded.foe);
    upgraded.cast(0, crash_slot.0, Target::None);
    upgraded.step(20);
    assert!(
        before - upgraded.hp(upgraded.foe) > baseline,
        "Scepter Shield Crash must exceed baseline damage from the same position"
    );
}

/// The bar button a player presses for the ability at `book_slot`.
fn button(world: &World, book_slot: AbilitySlot) -> AbilitySlot {
    super::hero_harness::button_of_book_slot(world, 0, book_slot.0)
}

#[test]
fn pangolier_rolling_thunder_dispel_stun_rollup_pause_and_stop() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 250);
    set_pango_skills(&mut f, 18, 4, 4, 4, 3);
    grant_shard(&mut f.world, f.hero);
    f.world.refresh_stats();

    assert_eq!(f.world.carried_level(f.hero, Ab::ROLLUP), 1);

    f.world.apply_ability_mod(
        f.hero,
        Mk::StatMod {
            effect: Ef::SWASHBUCKLE_SLOW,
            stackable: false,
            delta: bota_core::StatDelta {
                move_speed_pct: -30,
                ..bota_core::StatDelta::ZERO
            },
            flags: bota_core::ModFlags::NONE,
        },
        Some(f.foe),
        Ab::SWASHBUCKLE,
        Some(120),
    );
    let foe_hp_before = f.hp(f.foe);

    let gyro_slot = slot_of(&f.world, f.hero, Ab::GYROSHELL);
    f.order(
        0,
        Order::Cast {
            slot: button(&f.world, gyro_slot),
            target: Target::None,
        },
    );
    f.step(45);
    assert!(f.world.is_pangolier_rolling(f.hero));
    assert!(
        f.world.is_debuff_immune(f.hero),
        "Rolling Thunder must grant Debuff Immunity"
    );
    assert!(
        !f.has_effect(f.hero, Ef::SWASHBUCKLE_SLOW),
        "Rolling Thunder must apply Basic Dispel on cast"
    );

    f.step(15);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Rolling Thunder must damage enemy on collision"
    );
    assert!(
        f.has_effect(f.foe, Ef::GYROSHELL_STUNNED),
        "Rolling Thunder must stun enemy on collision"
    );

    let rem_before_rollup = f.world.pangolier.rolls[0].ticks_left;
    let rollup_slot = slot_of(&f.world, f.hero, Ab::ROLLUP);
    f.order(
        0,
        Order::Cast {
            slot: button(&f.world, rollup_slot),
            target: Target::None,
        },
    );
    f.step(20);
    assert!(f.world.is_pangolier_rolled_up(f.hero));
    assert!(
        f.world.pangolier.rolls[0].ticks_left >= rem_before_rollup.saturating_sub(6),
        "Roll Up must pause Rolling Thunder remaining duration"
    );

    let rollup_stop_slot = slot_of(&f.world, f.hero, Ab::ROLLUP_STOP);
    f.order(
        0,
        Order::Cast {
            slot: button(&f.world, rollup_stop_slot),
            target: Target::None,
        },
    );
    f.step(2);
    assert!(!f.world.is_pangolier_rolled_up(f.hero));

    let gyro_stop_slot = slot_of(&f.world, f.hero, Ab::GYROSHELL_STOP);
    let saved = f.world.pangolier.rolls[0].cd_end_tick;
    assert_eq!(gyro_stop_slot, gyro_slot);
    f.order(
        0,
        Order::Cast {
            slot: button(&f.world, gyro_stop_slot),
            target: Target::None,
        },
    );
    f.step(2);
    assert!(!f.world.is_pangolier_rolling(f.hero));
    assert!(f.world.pangolier.is_empty());
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(
        book.slots[usize::from(gyro_slot.0)].cooldown,
        saved - f.world.tick
    );
    assert_eq!(book.points_spent(), 15);
}

#[test]
fn pangolier_break_and_bkb_skip_lucky_shot_rolls() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 200);
    set_pango_skills(&mut f, 7, 0, 1, 4, 0);
    for (affected, modifier) in [(f.hero, Mk::Broken), (f.foe, Mk::SpellImmunity)] {
        f.world
            .apply_ability_mod(affected, modifier, Some(f.foe), Ab::SHIELD_CRASH, Some(20));
        f.world.ensure_stats(affected);
        f.world.push_spell_hit(
            Some(f.hero),
            Ab::SHIELD_CRASH,
            f.foe,
            20,
            bota_proto::DamageKind::Physical,
            bota_core::rules::NOMINAL_BP,
        );
        f.step(1);
        assert!(!f.has_effect(f.foe, Ef::LUCKY_SHOT));
        assert!(
            f.world
                .prd
                .get(f.hero)
                .is_none_or(|bank| bank.lucky_shot.is_none())
        );
        f.world
            .remove_modifiers_where(affected, crate::game::RemovalReason::Replaced, |held| {
                held.kind == modifier
            });
    }
}

#[test]
fn pangolier_rollup_reacts_to_attacks_and_does_not_stack_rolling_resistance() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 200);
    set_pango_skills(&mut f, 6, 0, 0, 0, 1);
    grant_shard(&mut f.world, f.hero);
    let roll = slot_of(&f.world, f.hero, Ab::GYROSHELL);
    assert!(f.world.begin_ability(f.hero, roll, Target::None));
    let resistance = f.world.stats.get(f.hero).unwrap().magic_resist_bp;
    let rollup = slot_of(&f.world, f.hero, Ab::ROLLUP);
    assert!(f.world.begin_ability(f.hero, rollup, Target::None));
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().magic_resist_bp,
        resistance
    );
    let at = f.pos(f.hero);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            can_miss: false,
            ..crate::game::InstantAttackSpec::with_procs(f.foe, f.hero)
        });
    f.step(5);
    assert!(
        f.pos(f.hero).x < at.x,
        "Roll Up must roll away from the attacker"
    );
    assert!(f.world.is_pangolier_rolled_up(f.hero));
}

#[test]
fn pangolier_rolling_thunder_scales_collision_damage_with_attack_damage() {
    let collision = |extra_attack_damage| {
        let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 120);
        set_pango_skills(&mut f, 6, 0, 0, 0, 1);
        let roll = slot_of(&f.world, f.hero, Ab::GYROSHELL);
        assert!(f.world.begin_ability(f.hero, roll, Target::None));
        f.world.stats.get_mut(f.hero).unwrap().damage += extra_attack_damage;
        f.world.tick_pangolier();
        f.world
            .hits
            .iter()
            .find(|hit| hit.target == f.foe)
            .unwrap()
            .amount
    };
    assert_eq!(collision(100) - collision(0), 80);
}

#[test]
fn pangolier_swashbuckle_cancels_the_roll_and_applies_60_percent_item_potency() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 300);
    set_pango_skills(&mut f, 6, 1, 0, 0, 1);
    super::hero_harness::give_item_slot(&mut f.world, f.hero, bota_proto::ItemId::DESOLATOR);
    let roll = slot_of(&f.world, f.hero, Ab::GYROSHELL);
    assert!(f.world.begin_ability(f.hero, roll, Target::None));
    let swash = slot_of(&f.world, f.hero, Ab::SWASHBUCKLE);
    let at = f.pos(f.hero);
    let end = f.pos(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, swash, Target::Vector { start: at, end })
    );
    assert!(!f.world.is_pangolier_rolling(f.hero));
    for _ in 0..3 {
        f.world.tick_pangolier();
    }
    let slash = f
        .world
        .hits
        .iter()
        .find(|hit| hit.attack && hit.target == f.foe)
        .unwrap();
    assert_eq!(slash.laid.potency, bota_core::ItemPotency::from_percent(60));
}

#[test]
fn pangolier_rollup_stuns_without_damage_when_rolling_thunder_is_unlearned() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 110);
    grant_shard(&mut f.world, f.hero);
    assert_eq!(f.world.carried_level(f.hero, Ab::GYROSHELL), 0);
    let rollup = slot_of(&f.world, f.hero, Ab::ROLLUP);
    assert!(f.world.begin_ability(f.hero, rollup, Target::None));

    let hp_before = f.hp(f.foe);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            can_miss: false,
            ..crate::game::InstantAttackSpec::with_procs(f.foe, f.hero)
        });
    f.step(2);

    assert!(f.has_effect(f.foe, Ef::GYROSHELL_STUNNED));
    assert_eq!(f.hp(f.foe), hp_before);
}

#[test]
fn fortune_aura_application_refreshes_target_stats_in_the_same_phase() {
    use super::hero_harness::stats_of;
    use super::support::put_on;

    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 150);
    let base = stats_of(&f.world, f.foe).armor;
    // Another same-phase modifier still needs to be reflected in the cached stats.
    put_on(
        &mut f.world,
        f.foe,
        Mk::BonusArmor {
            armor: Fixed::from_int(7),
            effect: Ef::WARCRY,
        },
        30,
    );
    f.world.tick = 6;
    f.world.tick_pangolier();
    assert!(f.world.has_fortune_favors_the_bold_debuff(f.foe));
    assert_eq!(stats_of(&f.world, f.foe).armor, base + Fixed::from_int(7));
}

#[test]
fn reactive_roll_up_collision_damage_is_independent_of_attack_damage() {
    let collision = |extra_damage| {
        let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 110);
        set_pango_skills(&mut f, 6, 0, 0, 0, 1);
        grant_shard(&mut f.world, f.hero);
        let rollup = slot_of(&f.world, f.hero, Ab::ROLLUP);
        assert!(f.world.begin_ability(f.hero, rollup, Target::None));
        f.world
            .perform_instant_attack(crate::game::InstantAttackSpec {
                can_miss: false,
                ..crate::game::InstantAttackSpec::with_procs(f.foe, f.hero)
            });
        f.step(1);
        f.world.stats.get_mut(f.hero).unwrap().damage += extra_damage;
        f.world.tick_pangolier();
        f.world
            .hits
            .iter()
            .find(|hit| {
                hit.target == f.foe
                    && hit.inflictor == Some(bota_proto::Inflictor::Ability(Ab::ROLLUP))
            })
            .unwrap()
            .amount
    };
    assert_eq!(collision(100), collision(0));
}

fn cooldown_after_cast(f: &mut HeroTestFixture, id: Ab, target: Target) -> u32 {
    let slot = slot_of(&f.world, f.hero, id);
    assert!(f.world.begin_ability(f.hero, slot, target), "{id:?} cast");
    f.world.abilities.get(f.hero).unwrap().slots[usize::from(slot.0)].cooldown
}

#[test]
fn pangolier_spell_cooldowns_follow_cooldown_reduction() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 2000);
    set_pango_skills(&mut f, 18, 4, 4, 0, 3);
    let octarine = bota_proto::ItemId::OCTARINE_CORE;
    super::hero_harness::give_item(&mut f.world, f.hero, bota_proto::SlotId(0), octarine);
    f.world.refresh_stats();
    let away = Target::Pos(f.pos(f.hero) + Vec2::from_ints(300, 0));
    // Octarine Core's bonus_cooldown 20 takes a fifth off the authored 10 s, 6 s and 80 s.
    for (id, target, expected_ticks) in [
        (Ab::SWASHBUCKLE, away, 240),
        (Ab::SHIELD_CRASH, Target::None, 144),
        (Ab::GYROSHELL, Target::None, 1920),
    ] {
        let left = cooldown_after_cast(&mut f, id, target);
        assert_eq!(
            left, expected_ticks,
            "{id:?} uses its authored cooldown with the rate"
        );
        f.step(40);
    }
}

#[test]
fn pangolier_rollup_allows_rolling_thunder_and_shield_crash_but_holds_still() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 2000);
    set_pango_skills(&mut f, 18, 0, 4, 0, 3);
    grant_shard(&mut f.world, f.hero);
    f.step(1);
    let rollup = slot_of(&f.world, f.hero, Ab::ROLLUP);
    assert!(f.world.begin_ability(f.hero, rollup, Target::None));
    f.step(2);
    assert!(f.world.is_pangolier_rolled_up(f.hero));
    let at = f.pos(f.hero);
    f.order(
        0,
        Order::Move {
            target: Target::Pos(at + Vec2::from_ints(400, 0)),
        },
    );
    f.step(10);
    assert_eq!(f.pos(f.hero), at, "Roll Up is immobile");
    let crash = slot_of(&f.world, f.hero, Ab::SHIELD_CRASH);
    assert!(f.world.begin_ability(f.hero, crash, Target::None));
    f.step(20);
    let roll = slot_of(&f.world, f.hero, Ab::GYROSHELL);
    assert!(f.world.begin_ability(f.hero, roll, Target::None));
}

#[test]
fn pangolier_hostile_root_still_bars_rolling_thunder() {
    let mut f = HeroTestFixture::new(HeroId::PANGOLIER, 2000);
    set_pango_skills(&mut f, 18, 0, 0, 0, 3);
    f.world
        .apply_ability_mod(f.hero, Mk::Rooted, Some(f.foe), Ab::SHIELD_CRASH, Some(60));
    f.world.ensure_stats(f.hero);
    let roll = slot_of(&f.world, f.hero, Ab::GYROSHELL);
    assert!(!f.world.begin_ability(f.hero, roll, Target::None));
}
