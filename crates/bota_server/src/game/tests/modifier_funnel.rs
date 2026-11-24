//! Regression tests for Unit AR-5:
//! - Single `World::remove_modifiers_where` funnel (Soul Ring dispel `temp_mana` deduction,
//!   `faded_health_floor` for Strength/Max-HP buffs, and restoration stat sync).
//! - Exact total DoT beat counts on `ShadowStrike` and `BloodslingerDebuff` (no dropped final beat).

use bota_core::{Buff, ModifierKind, Stat, item_by_key, rules};
use bota_proto::{
    AbilityId, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order, SlotId,
    Target,
};

use super::hero_harness::{HeroTestFixture, give_item};
use crate::game::{Dispel, DispelPower, Level, Modifier, RemovalReason};

fn has_effect(fx: &HeroTestFixture, unit: crate::game::Entity, effect: EffectId) -> bool {
    fx.has_modifier(unit, |m| m.kind.effect_id() == effect)
}

#[test]
fn soul_ring_enemy_basic_dispel_deducts_temp_mana() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    let soul_ring = item_by_key("item_soul_ring").expect("item_soul_ring");
    give_item(&mut fx.world, fx.hero, SlotId(0), soul_ring);

    // Give Sven enough max mana so +170 temp mana fits below max_mana (otherwise a clamp to
    // max_mana alone could mask a missing deduction).
    fx.world.level.insert(fx.hero, Level(25));
    fx.world.refresh_stats();
    let max_mana = fx
        .world
        .stats
        .get(fx.hero)
        .expect("stats")
        .max_mana
        .to_int();
    assert!(
        max_mana >= 400,
        "L25 Sven max_mana ({max_mana}) must exceed 100 + 170"
    );

    // Case 1: Full unspent temp mana dispelled by enemy basic dispel.
    fx.world.mana.get_mut(fx.hero).expect("mana").mana = Fixed::from_int(100);
    fx.order(
        0,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
    );
    fx.step(1);
    assert!(
        has_effect(&fx, fx.hero, EffectId(192)),
        "Soul Ring buff active after activation"
    );
    let mp_after_use = fx.world.mana.get(fx.hero).expect("mana").mana.to_int();
    assert!(
        mp_after_use >= 269,
        "Soul Ring grants +170 temp mana (100 -> {mp_after_use})"
    );

    fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Basic);
    assert!(
        !has_effect(&fx, fx.hero, EffectId(192)),
        "Enemy basic dispel must remove Soul Ring buff"
    );
    let mp_after_dispel = fx.world.mana.get(fx.hero).expect("mana").mana.to_int();
    assert!(
        (mp_after_dispel - (mp_after_use - 170)).abs() <= 1,
        "Dispelling Soul Ring must deduct full 170 unspent temp_mana ({mp_after_use} -> {mp_after_dispel})"
    );

    // Case 2: Partial mana spent before dispel — only remaining temp_mana is deducted.
    fx.world.mana.get_mut(fx.hero).expect("mana").mana = Fixed::from_int(100);
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(
            ModifierKind::ItemBuff {
                item: soul_ring,
                index: 0,
                amount: 170,
                since: fx.world.tick,
            },
            Some(fx.hero),
            Some(Inflictor::Item(soul_ring)),
            Some(300),
        ),
    );
    fx.world.mana.get_mut(fx.hero).expect("mana").mana += Fixed::from_int(170);
    fx.world.refresh_stats_of(fx.hero);

    // Spend 50 mana (leaving 120 temp_mana remaining, pool at 220).
    fx.world.consume_temp_mana(fx.hero, 50);
    fx.world.mana.get_mut(fx.hero).expect("mana").mana -= Fixed::from_int(50);
    assert_eq!(fx.world.mana.get(fx.hero).expect("mana").mana.to_int(), 220);

    fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Basic);
    assert!(!has_effect(&fx, fx.hero, EffectId(192)));
    assert_eq!(
        fx.world.mana.get(fx.hero).expect("mana").mana.to_int(),
        100,
        "Dispelling Soul Ring after spending 50 mana must deduct only remaining 120 temp_mana"
    );
}

#[test]
fn take_modifier_and_remove_modifiers_where_run_health_floor_and_restoration_sync() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    let base_max_hp = fx.max_hp(fx.hero);

    // 1. Apply a +50% Max HP buff and verify stats rise.
    let hp_buff = ModifierKind::StatBuff {
        effect: EffectId::BATTLE_HUNGER_SELF_MOVESPEED,
        buff: Buff::flat(&[(Stat::MaxHpPct, 50)]),
        undispellable: false,
    };
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(hp_buff, Some(fx.hero), None, Some(300)),
    );
    fx.world.refresh_stats_of(fx.hero);
    let boosted_max_hp = fx.max_hp(fx.hero);
    assert!(
        boosted_max_hp > base_max_hp,
        "MaxHpPct buff must raise max_hp ({base_max_hp:?} -> {boosted_max_hp:?})"
    );

    // Set living hero to exactly 1 HP, then remove the buff via `take_modifier`.
    // `faded_health_floor` must immediately restore `max_hp` to `base_max_hp` AND keep HP >= 1.
    fx.world.health.get_mut(fx.hero).expect("hp").hp = Fixed::ONE;
    fx.world.take_modifier(fx.hero, hp_buff, Some(fx.hero));
    assert_eq!(
        fx.max_hp(fx.hero),
        base_max_hp,
        "take_modifier must immediately refresh max_hp when a health-pool buff fades"
    );
    assert!(
        fx.hp(fx.hero) >= Fixed::ONE && fx.hp(fx.hero) <= base_max_hp,
        "faded_health_floor must keep a living unit at >= 1 HP and <= max_hp (got {:?})",
        fx.hp(fx.hero)
    );

    // 2. Restoration modifier sync via `remove_modifiers_where`.
    let crozier = item_by_key("item_crellas_crozier").expect("item_crellas_crozier");
    let baseline_restoration_bp = fx.world.stats.get(fx.foe).expect("stats").restoration_bp;
    let rest_mod = ModifierKind::ItemBuff {
        item: crozier,
        index: 0,
        amount: 0,
        since: fx.world.tick,
    };
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(
            rest_mod,
            Some(fx.hero),
            Some(Inflictor::Item(crozier)),
            Some(300),
        ),
    );
    let cut_restoration_bp = fx.world.stats.get(fx.foe).expect("stats").restoration_bp;
    assert!(
        cut_restoration_bp < baseline_restoration_bp,
        "Crella's Crozier restoration debuff must cut restoration_bp ({baseline_restoration_bp} -> {cut_restoration_bp})"
    );

    let removed = fx.world.remove_modifiers_where(
        fx.foe,
        RemovalReason::Replaced,
        |m| matches!(m.kind, ModifierKind::ItemBuff { item, index: 0, .. } if item == crozier),
    );
    assert_eq!(removed, 1);
    assert_eq!(
        fx.world.stats.get(fx.foe).expect("stats").restoration_bp,
        baseline_restoration_bp,
        "remove_modifiers_where must sync restoration stats immediately on removal"
    );
}

#[test]
fn shadow_strike_and_bloodslinger_exact_total_beat_count() {
    // 1. Queen of Pain Shadow Strike: 15s (450 ticks) / 3s (90 ticks) = EXACTLY 5 DoT beats.
    let mut fx = HeroTestFixture::new(HeroId::QUEEN_OF_PAIN, 400);
    fx.world.level.insert(fx.foe, Level(25));
    fx.world.refresh_stats();
    let max_hp = fx.max_hp(fx.foe);
    fx.world.health.get_mut(fx.foe).expect("hp").hp = max_hp;
    // Disarm both heroes so auto-attacks cannot interfere.
    for unit in [fx.hero, fx.foe] {
        fx.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
    }
    fx.world.refresh_stats();

    // 1. Queen of Pain Shadow Strike with exact-multiple duration (450 ticks = 5 * 90-tick interval):
    // must fire all 5 beats including the final beat on exact expiry (no dropped final beat).
    let ss_dur = 5 * 90u32;
    let ss_since = fx.world.tick;
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(
            ModifierKind::ShadowStrike {
                slow_pct: 55,
                tick_damage: 100,
                interval_ticks: 90,
                since: ss_since,
                scepter_scream: false,
                damage_amp_bp: rules::NOMINAL_BP,
            },
            Some(fx.hero),
            Some(Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
            Some(ss_dur),
        ),
    );

    let mut ss_beats = 0usize;
    for _ in 0..ss_dur + 5 {
        for ev in fx.world.step() {
            if matches!(
                ev.kind(),
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
                    amount,
                    ..
                } if amount > 0
            ) {
                ss_beats += 1;
            }
        }
    }
    assert_eq!(
        ss_beats, 5,
        "Shadow Strike (450 ticks / 90-tick interval) must fire exactly 5 DoT beats (no dropped final beat)"
    );
    assert!(
        !fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::ShadowStrike { .. }
        )),
        "Shadow Strike must expire cleanly after its 450-tick duration"
    );

    // 2. BloodslingerDebuff: 5s (150 ticks) / 1s (30 ticks) = EXACTLY 5 DoT beats.
    let bs_ticks = bota_core::item_def(ItemId::BLOODSLINGER)
        .and_then(|d| match d.effect {
            bota_core::UseSpec::Bloodslinger(spec) => Some(spec.debuff_ticks),
            _ => None,
        })
        .expect("Bloodslinger spec");
    assert_eq!(
        bs_ticks,
        5 * rules::TICKS_PER_SECOND,
        "Bloodslinger debuff_ticks must be exact 150 ticks (no +1 hack)"
    );

    let bs_since = fx.world.tick;
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(
            ModifierKind::BloodslingerDebuff {
                slow_min_pct: 15,
                slow_max_pct: 30,
                total_ticks: bs_ticks as u16,
                dps: 15,
                since: bs_since,
                damage_amp_bp: rules::NOMINAL_BP,
            },
            Some(fx.hero),
            Some(Inflictor::Item(ItemId::BLOODSLINGER)),
            Some(bs_ticks),
        ),
    );

    let mut bs_beats = 0usize;
    for _ in 0..bs_ticks + 5 {
        for ev in fx.world.step() {
            if matches!(
                ev.kind(),
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Item(ItemId::BLOODSLINGER)),
                    amount,
                    ..
                } if amount > 0
            ) {
                bs_beats += 1;
            }
        }
    }
    assert_eq!(
        bs_beats, 5,
        "BloodslingerDebuff (150 ticks / 30-tick interval) must fire exactly 5 DoT beats (no dropped final beat)"
    );
    assert!(
        !fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::BloodslingerDebuff { .. }
        )),
        "BloodslingerDebuff must expire cleanly after its 150-tick duration"
    );
}
