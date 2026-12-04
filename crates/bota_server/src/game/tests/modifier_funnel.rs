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
    let mana_after_use = fx.world.mana.get(fx.hero).expect("mana").mana;
    let mp_after_use = mana_after_use.to_int();
    assert!(
        mp_after_use >= 269,
        "Soul Ring grants +170 temp mana (100 -> {mp_after_use})"
    );

    // Dota 7.42a: Soul Ring Sacrifice buff is undispellable by enemy basic dispel.
    fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Basic);
    assert!(
        has_effect(&fx, fx.hero, EffectId(192)),
        "Enemy basic dispel must NOT remove Soul Ring buff"
    );
    // Natural removal / teardown still deducts full 170 unspent temp_mana through the funnel.
    fx.world
        .remove_modifiers_where(fx.hero, crate::game::RemovalReason::Expired, |h| {
            h.kind.effect_id() == EffectId(192)
        });
    assert!(
        !has_effect(&fx, fx.hero, EffectId(192)),
        "Expiring Soul Ring must remove its buff"
    );
    let mana_after_expire = fx.world.mana.get(fx.hero).expect("mana").mana;
    assert_eq!(
        mana_after_expire,
        mana_after_use - Fixed::from_int(170),
        "Expiring Soul Ring must deduct full 170 unspent temp_mana"
    );

    // Case 2: Partial mana spent before removal — only remaining temp_mana is deducted.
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
    fx.world.ensure_stats(fx.hero);

    // Spend 50 mana (leaving 120 temp_mana remaining, pool at 220).
    fx.world.consume_temp_mana(fx.hero, 50);
    fx.world.mana.get_mut(fx.hero).expect("mana").mana -= Fixed::from_int(50);
    assert_eq!(fx.world.mana.get(fx.hero).expect("mana").mana.to_int(), 220);

    fx.world
        .remove_modifiers_where(fx.hero, crate::game::RemovalReason::Expired, |h| {
            h.kind.effect_id() == EffectId(192)
        });
    assert!(!has_effect(&fx, fx.hero, EffectId(192)));
    assert_eq!(
        fx.world.mana.get(fx.hero).expect("mana").mana.to_int(),
        100,
        "Expiring Soul Ring after spending 50 mana must deduct only remaining 120 temp_mana"
    );
}

#[test]
fn take_modifier_and_remove_modifiers_where_run_health_floor_and_restoration_sync() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    let base_max_hp = fx.max_hp(fx.hero);

    // 1. Apply a +50% Max HP buff and verify stats rise.
    let hp_buff = crate::game::StatBuff {
        effect: EffectId::BATTLE_HUNGER_SELF_MOVESPEED,
        buff: Buff::flat(&[(Stat::MaxHpPct, 50)]),
        undispellable: false,
    };
    fx.world
        .put_modifier(fx.hero, hp_buff.modifier(Some(fx.hero), None, Some(300)));
    fx.world.ensure_stats(fx.hero);
    let boosted_max_hp = fx.max_hp(fx.hero);
    assert!(
        boosted_max_hp > base_max_hp,
        "MaxHpPct buff must raise max_hp ({base_max_hp:?} -> {boosted_max_hp:?})"
    );

    // Set living hero to exactly 1 HP, then remove the buff via `take_modifier`.
    // `faded_health_floor` must immediately restore `max_hp` to `base_max_hp` AND keep HP >= 1.
    fx.world.health.get_mut(fx.hero).expect("hp").hp = Fixed::ONE;
    fx.world
        .take_modifier(fx.hero, hp_buff.kind(), Some(fx.hero));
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
    // `health_steal` 30: the passive cuts a foe's restoration by 30%.
    assert_eq!(baseline_restoration_bp, 10_000);
    assert_eq!(
        cut_restoration_bp, 7_000,
        "Crella's Crozier restoration debuff must cut restoration_bp by 30%"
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

pub(super) fn half_status_resistance(world: &mut crate::game::World, unit: crate::game::Entity) {
    world.put_modifier(
        unit,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SHIELDED,
                stackable: false,
                delta: bota_core::StatDelta {
                    status_resist_pct: 50,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            },
            None,
            None,
            None,
        ),
    );
    world.ensure_stats(unit);
    assert_eq!(world.stats.get(unit).unwrap().status_resist_bp, 5000);
}

pub(super) fn assert_half_duration(f: &mut HeroTestFixture, effect: EffectId, base: u32) {
    for _ in 0..30 {
        f.step(1);
        if let Some(left) = f
            .world
            .modifiers
            .get(f.foe)
            .unwrap()
            .active()
            .find(|m| m.kind.effect_id() == effect)
            .and_then(|m| m.ticks_left)
        {
            let expected = base.div_ceil(2);
            assert!(
                (expected - 1..=expected).contains(&left),
                "{left} vs {expected}"
            );
            return;
        }
    }
    panic!("modifier {effect:?} never landed");
}

#[test]
fn refreshed_modifier_has_resisted_total_duration() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 400);
    half_status_resistance(&mut f.world, f.foe);
    for base in [40, 80] {
        f.world.put_modifier(
            f.foe,
            Modifier::new(ModifierKind::Stunned, Some(f.hero), None, Some(base)),
        );
        let stun = f
            .world
            .modifiers
            .get(f.foe)
            .unwrap()
            .active()
            .find(|m| m.kind == ModifierKind::Stunned)
            .unwrap();
        assert_eq!(
            (stun.ticks_left, stun.ticks_total),
            (Some(base / 2), Some(base / 2))
        );
    }
}

#[test]
fn dispelled_spike_and_ravage_damage_debuff_immune_heroes() {
    for (ability, kind) in [
        (
            AbilityId::EARTH_SPIKE,
            ModifierKind::EarthSpikeStun {
                damage: 100,
                damage_amp_bp: 10_000,
                land_at: 15,
            },
        ),
        (
            AbilityId::RAVAGE,
            ModifierKind::RavageStun {
                damage: 100,
                damage_amp_bp: 10_000,
                land_at: 15,
            },
        ),
    ] {
        let mut f = HeroTestFixture::new(HeroId::LION, 500);
        f.world.put_modifier(
            f.foe,
            Modifier::new(
                kind,
                Some(f.hero),
                Some(Inflictor::Ability(ability)),
                Some(45),
            ),
        );
        f.world.put_modifier(
            f.foe,
            Modifier::new(ModifierKind::SpellImmunity, None, None, Some(90)),
        );
        f.world.ensure_stats(f.foe);
        let hp = f.hp(f.foe);
        let resist = f.world.stats.get(f.foe).unwrap().magic_resist_bp;
        f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Strong);
        f.step(1);
        let lost = (hp - f.hp(f.foe)).to_int();
        // Held for W0: 100 * 0.73 * 0.4 under the immunity's 60% is 29.2, fractional.
        assert_eq!(
            lost,
            bota_core::amplify(100, rules::NOMINAL_BP - resist),
            "{ability:?}"
        );
    }
}

#[test]
fn starforge_burn_starts_when_hex_expires_during_a_stun() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 400);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::STARFORGE);
    for ticks in [10, 20] {
        f.world.put_modifier(
            f.foe,
            Modifier::new(ModifierKind::Stunned, Some(f.hero), None, Some(ticks)),
        );
    }
    let burn = |f: &HeroTestFixture| {
        f.has_modifier(f.foe, |m| {
            matches!(m.kind, ModifierKind::StarforgeFrostfireBurn { .. })
        })
    };
    assert!(!burn(&f), "refreshing a stun left the target stunned");

    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Replaced, |m| {
            m.kind == ModifierKind::Stunned
        });
    assert!(
        !burn(&f),
        "explicit replacement must not trigger Frostfire Burn"
    );
    let hex = ModifierKind::Hexed {
        movespeed: rules::HEX_MOVESPEED,
        effect: EffectId::LION_VOODOO,
        breaks: false,
    };
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            hex,
            Some(f.hero),
            Some(Inflictor::Ability(AbilityId::HEX)),
            Some(10),
        ),
    );
    let other_stun = ModifierKind::EarthSpikeStun {
        damage: 0,
        damage_amp_bp: 10_000,
        land_at: 15,
    };
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            other_stun,
            Some(f.hero),
            Some(Inflictor::Ability(AbilityId::EARTH_SPIKE)),
            Some(30),
        ),
    );
    f.step(9);
    assert!(f.world.hexed(f.foe));
    assert!(!burn(&f), "there is no burn before Hex expires");
    f.step(1);
    assert!(!f.world.hexed(f.foe));
    assert!(f.world.held(f.foe), "Earth Spike still holds the target");
    assert!(burn(&f), "the burn starts when this Hex expires");
}

fn sample_landed(
    source: Option<crate::game::Entity>,
    target: crate::game::Entity,
    at: bota_proto::Vec2,
) -> crate::game::Landed {
    use crate::game::{HitEffect, Landed, Riders};
    use bota_proto::{DamageKind, Fixed, Team};
    Landed {
        source,
        inflictor: None,
        target,
        target_hp_before: Fixed::from_int(500),
        health_lost: Fixed::from_int(40),
        barrier_absorbed: bota_core::Damage::ZERO,
        amount: 40,
        kind: DamageKind::Magical,
        at,
        side: Team::Radiant,
        fatal: false,
        attack: false,
        spell: true,
        removal: false,
        reflected: false,
        critical: false,
        damage_bonus: false,
        chaos_strike: false,
        item_potency: bota_core::ItemPotency::FULL,
        riders: Riders::NONE,
        stolen: 40,
        dealt: 40,
        dealt_damage: bota_core::Damage::whole(40),
        stolen_damage: bota_core::Damage::whole(40),
        raw_amount: bota_core::Damage::whole(40),
        dispersed: bota_core::Damage::ZERO,
        effect: HitEffect::None,
        vendetta: None,
        tidebringer: false,
    }
}

#[test]
fn damage_source_classification_and_positive_hostile_harm_seam() {
    use crate::game::{DamageSourceClass, Hit, Landed};
    use bota_proto::{DamageKind, Team, Vec2};

    let mut f = HeroTestFixture::new(HeroId::SVEN, 300);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (100, 0));
    let lane_creep = f.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        f.mid + Vec2::from_ints(200, 0),
    );
    let summon = f.world.spawn_timed_summon(
        f.foe,
        AbilityId::EARTH_SPIKE,
        &bota_core::MELEE_CREEP,
        f.mid + Vec2::from_ints(240, 0),
        300,
        None,
        1,
    );
    let neutral = f.world.spawn_neutral(
        bota_core::NeutralKind::Kobold,
        f.mid + Vec2::from_ints(280, 0),
        1,
        0,
    );
    f.world.settle();

    let expected = [
        (Some(f.hero), DamageSourceClass::SelfInflicted),
        (Some(ally), DamageSourceClass::Ally),
        (Some(f.foe), DamageSourceClass::HostileHero),
        (Some(summon), DamageSourceClass::HostilePlayerControlled),
        (Some(lane_creep), DamageSourceClass::HostileLaneCreep),
        (Some(neutral), DamageSourceClass::HostileNeutral),
        (None, DamageSourceClass::Unknown),
    ];
    for (source, class) in expected {
        assert_eq!(f.world.classify_damage_source(source, f.hero), class);
    }

    let hit = Hit::spell(Some(f.foe), None, f.hero, 50, DamageKind::Magical, 10_000)
        .with_reflected(true)
        .with_spares(true)
        .with_no_lifesteal(true);
    assert!(hit.reflected && hit.spares && hit.no_lifesteal);

    let landed = sample_landed(Some(f.foe), f.hero, f.pos(f.hero));
    assert_eq!(landed.reported_damage(), 40);
    assert!(f.world.is_positive_hostile_harm(&landed));
    let reject = |mutate: fn(&mut Landed)| {
        let mut copy = landed;
        mutate(&mut copy);
        assert!(!f.world.is_positive_hostile_harm(&copy));
    };
    reject(|l| l.removal = true);
    reject(|l| l.reflected = true);
    reject(|l| {
        l.health_lost = bota_proto::Fixed::ZERO;
        l.amount = 0;
    });
    assert!(!f.world.is_positive_hostile_harm(&Landed {
        source: Some(lane_creep),
        ..landed
    }));
}

#[test]
fn immunity_allegiance_visibility_control_and_phase_seam_adapters() {
    use crate::game::ModifierAllegiance;
    use bota_core::control::Act;
    use bota_proto::Team;

    let mut f = HeroTestFixture::new(HeroId::SVEN, 300);
    f.world.settle();

    assert!(!f.world.blocks_instant_effect(f.foe, false));
    f.world.put_modifier_allegiant(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(60)),
        ModifierAllegiance::Friendly,
    );
    assert!(f.world.blocks_instant_effect(f.foe, false));
    assert!(!f.world.blocks_instant_effect(f.foe, true));

    let stun = Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(30));
    assert_eq!(
        f.world.modifier_allegiance(f.hero, &stun),
        ModifierAllegiance::Hostile
    );
    assert!(f.world.modifier_is_hostile(f.hero, &stun));
    f.world
        .put_modifier_allegiant(f.hero, stun, ModifierAllegiance::Hostile);
    assert!(!f.world.can_act(f.hero, Act::Cast));
    assert!(f.world.action_allows_teleport(f.hero));
    assert!(f.world.action_control(f.hero).interrupts_channel());
    assert!(f.world.target_visible_to_side(f.foe, Team::Radiant));

    f.world.resolve_free_pathing_transitions();
    f.world.on_free_pathing_ended(f.hero);
    f.world.disjoint(f.hero);
    f.world.disjoint_undetected(f.hero);
    f.world.step_tracking_phase();
}

#[test]
fn dual_target_control_uses_cast_allegiance_for_resistance() {
    use bota_proto::{AbilityId as Ab, EffectId as Ef, Team};

    for (hero, ability, effect) in [
        (
            HeroId::OBSIDIAN_DESTROYER,
            Ab::ASTRAL_IMPRISONMENT,
            Ef::ASTRAL_IMPRISONMENT_PRISON,
        ),
        (HeroId::BANE, Ab::NIGHTMARE, Ef::BANE_NIGHTMARE),
        (
            HeroId::SHADOW_DEMON,
            Ab::DISRUPTION,
            Ef::SHADOW_DEMON_DISRUPTION,
        ),
    ] {
        let duration = |team, resistant| {
            let mut fx = HeroTestFixture::new(hero, 1500);
            let caster = fx.hero;
            let target = fx.spawn_seated(2, team, HeroId::PUDGE, (150, 0));
            if resistant {
                super::support::put_on(
                    &mut fx.world,
                    target,
                    ModifierKind::StatMod {
                        effect: EffectId::HASTENED,
                        stackable: false,
                        delta: bota_core::StatDelta {
                            status_resist_pct: 50,
                            ..bota_core::StatDelta::ZERO
                        },
                        flags: bota_core::ModFlags::UNDISPELLABLE,
                    },
                    100,
                );
            }
            fx.world.settle();
            let aim = Target::Unit(crate::game::wire_id(target));
            assert!(match ability {
                Ab::ASTRAL_IMPRISONMENT => fx.world.cast_astral_imprisonment(caster, 0, aim),
                Ab::NIGHTMARE => fx.world.cast_nightmare(caster, 0, aim),
                Ab::DISRUPTION => fx.world.cast_disruption(caster, 0, aim).is_some(),
                _ => unreachable!(),
            });
            control_duration(&fx, target, effect, team)
        };
        assert_eq!(
            duration(Team::Radiant, true),
            duration(Team::Radiant, false)
        );
        if matches!(ability, Ab::ASTRAL_IMPRISONMENT | Ab::DISRUPTION) {
            // Banish ignores Status Resistance (COMB-14) while still marking enemy casts Hostile.
            assert_eq!(duration(Team::Dire, true), duration(Team::Dire, false));
        } else {
            // 50% status resistance halves the duration.
            assert_eq!(duration(Team::Dire, true), duration(Team::Dire, false) / 2);
        }
    }
}

fn control_duration(
    fx: &HeroTestFixture,
    target: crate::game::Entity,
    effect: EffectId,
    team: bota_proto::Team,
) -> u32 {
    use crate::game::ModifierAllegiance;
    let held = fx
        .world
        .modifiers
        .get(target)
        .unwrap()
        .active()
        .find(|modifier| modifier.kind.effect_id() == effect)
        .unwrap();
    let expected = if team == bota_proto::Team::Radiant {
        ModifierAllegiance::Friendly
    } else {
        ModifierAllegiance::Hostile
    };
    assert_eq!(
        fx.world.modifier_allegiance(target, held),
        expected,
        "{effect:?}"
    );
    held.ticks_total.unwrap()
}

#[test]
fn hostile_cyclone_is_fixed_and_disseminate_tracks_its_target_side() {
    use crate::game::ModifierAllegiance;
    use bota_proto::{EffectId as Ef, Team};
    let mut fx = HeroTestFixture::new(HeroId::SHADOW_DEMON, 150);
    let (caster, enemy) = (fx.hero, fx.foe);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (150, 50));
    fx.world.refresh_stats();
    let cyclone = bota_core::item_def(ItemId::CYCLONE).unwrap();
    assert!(fx.world.use_effect(
        caster,
        0,
        (ItemId::CYCLONE, cyclone),
        Target::Unit(crate::game::wire_id(enemy))
    ));
    let held = fx
        .world
        .modifiers
        .get(enemy)
        .unwrap()
        .active()
        .find(|m| m.kind.effect_id() == Ef::CYCLONE)
        .unwrap();
    assert_eq!(held.ticks_total, Some(75));
    assert_eq!(
        fx.world.modifier_allegiance(enemy, held),
        ModifierAllegiance::Hostile
    );
    fx.step(76);
    for (unit, want) in [
        (ally, ModifierAllegiance::Friendly),
        (enemy, ModifierAllegiance::Hostile),
    ] {
        assert!(
            fx.world
                .cast_disseminate(caster, 0, Target::Unit(crate::game::wire_id(unit)))
        );
        let modifier = fx
            .world
            .modifiers
            .get(unit)
            .unwrap()
            .active()
            .find(|held| held.kind.effect_id() == Ef::SHADOW_DEMON_DISSEMINATE)
            .unwrap();
        assert_eq!(fx.world.modifier_allegiance(unit, modifier), want);
    }
}

#[test]
fn spiked_carapace_stun_attaches_dormantly_to_an_immune_attacker() {
    let mut fx = HeroTestFixture::new(HeroId::NYX_ASSASSIN, 150);
    super::support::put_on(&mut fx.world, fx.foe, ModifierKind::SpellImmunity, 60);
    fx.world.refresh_stats();
    fx.world
        .trigger_spiked_carapace(crate::game::CarapaceTrigger {
            wearer: fx.hero,
            attacker: fx.foe,
            amount: bota_proto::Fixed::from_int(100),
            kind: bota_proto::DamageKind::Magical,
        });
    assert!(fx.has_effect(fx.foe, EffectId::STUNNED));
    assert!(!fx.world.controlled(fx.foe, bota_core::Control::Stun));
}
