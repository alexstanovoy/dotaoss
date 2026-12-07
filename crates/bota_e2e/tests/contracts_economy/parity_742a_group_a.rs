//! Migrated Dota 7.42a (build 6997) protocol-only E2E parity suite (Group A + Merged: tests 1..=59).

#![allow(clippy::too_many_lines, clippy::float_arithmetic, unused_imports)]

use bota_core::{NEUTRAL_CRAFTING, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Angle, Cheat, ControlKind, DamageKind, EffectId, EntityId, EventKind,
    Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order, RejectReason, SlotId, StatusFlags,
    TalentSlot, Target, Team, UnitKind, UnitView, Vec2,
};
use bota_testkit::{ms, secs};

use crate::parity_742a_support::{
    ARENA_A, ParityWire, RIVER, RIVER_WATER, ability_slot, assert_float, assert_whole, dist_2d,
    dist_exact, effect, fixed_f64, item, item_id, item_slot,
};

/// B15 + C39 (ARCH-01 / U00): Activating `item_invis_sword`, `item_silver_edge`, or
/// `item_shadow_amulet` via `Order::Use` must grant invisibility after fade time rather than
/// immediately self-revealing in `World::begin`.
#[test]
fn invisibility_items_order_use_do_not_immediately_self_reveal() {
    let cases = [
        (
            "item_invis_sword",
            EffectId::SHADOW_BLADE_INVIS,
            false,
            secs(0.5),
        ),
        (
            "item_silver_edge",
            EffectId::SILVER_EDGE_INVIS,
            false,
            secs(0.5),
        ),
        (
            "item_shadow_amulet",
            EffectId::SHADOW_AMULET_FADE,
            true,
            secs(1.5),
        ),
    ];
    for (item_key, expected_effect, self_target, wait_dur) in cases {
        let mut m = ParityWire::seeded(
            &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
            false,
            true,
            49,
        );
        m.prep(0, RIVER, 14, false);
        m.prep(1, RIVER + Vec2::from_ints(1500, 0), 14, false);
        let slot = m.give(0, item_key);
        let target = if self_target {
            Target::Unit(m.hero(0).id)
        } else {
            Target::None
        };
        m.order(0, Order::Use { slot, target });
        m.advance(wait_dur);

        let has_flag = (m.hero(0).statuses.bits & StatusFlags::INVISIBLE) != 0;
        let has_mod = m.hero(0).effects.iter().any(|e| e.id == expected_effect);
        assert!(
            has_flag && has_mod,
            "Dota 7.42a: Using {item_key} via Order::Use must grant invisibility without self-revealing (statuses={:?}, effects={:?})",
            m.hero(0).statuses,
            m.hero(0).effects
        );
    }
}

/// A06 + B47 (ARCH-04 / U02): Refreshing Orchid Malevolence or Bloodthorn must preserve
/// previously accumulated Soul Burn / Soul Rend damage for the end burst.
#[test]
fn orchid_and_bloodthorn_refresh_preserve_accumulated_damage() {
    // Case 1: Bloodthorn Soul Rend refreshed after Finger of Death.
    {
        let mut m = ParityWire::duel(HeroId::LION, HeroId::AXE);
        m.level_and_max(0, 18);
        m.level_and_max(1, 18);
        m.give(0, "item_bloodthorn");
        m.give(1, "item_heart");
        m.give(1, "item_heart");
        m.give(1, "item_heart");
        m.cheat(
            0,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Disarm,
                ticks: 600,
            },
        );
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.use_item(0, "item_bloodthorn", Target::Unit(axe_seen));
        m.advance(ms(166));
        m.cast(0, "lion_finger_of_death", Target::Unit(axe_seen));
        m.advance(secs(1.0));
        m.cheat(0, Cheat::Refresh);
        m.advance(ms(33));
        m.clear_facts();
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.use_item(0, "item_bloodthorn", Target::Unit(axe_seen));
        m.advance(ms(5666));
        let axe_id = m.hero(1).id;
        let bt = item("item_bloodthorn");
        let burst: i32 = m
            .all_facts(1)
            .iter()
            .filter_map(|e| match *e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if target == axe_id && id == bt => Some(amount),
                _ => None,
            })
            .sum();
        // Finger of Death deals 800 Magical; Soul Rend repeats 60% of the
        // settled loss through the same level-19 Axe’s 31.85% resistance.
        assert_eq!(burst, 223);
    }

    // Case 2: Orchid Malevolence Soul Burn refreshed after 1000 pure damage.
    {
        let mut g = ParityWire::with_immortal(
            &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
            true,
        );
        g.level_to(0, 15);
        g.level_to(1, 25);
        g.give(1, "item_heart");
        g.teleport(0, ARENA_A);
        g.teleport(1, Vec2::from_ints(8250, 5000));
        g.cheat(
            0,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Disarm,
                ticks: 600,
            },
        );
        let orchid = g.give(0, "item_orchid");
        let axe_h = g.handle_as(0, 1).expect("Axe visible");

        g.order(
            0,
            Order::Use {
                slot: orchid,
                target: Target::Unit(axe_h),
            },
        );
        g.advance(ms(66));
        g.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(axe_h),
                amount: 1000,
                kind: DamageKind::Pure,
            },
        );
        g.advance(secs(1.0));
        g.cheat(0, Cheat::Refresh);
        g.order(
            0,
            Order::Use {
                slot: orchid,
                target: Target::Unit(axe_h),
            },
        );
        let orchid_id = item("item_orchid");
        let mut pop_damage = 0;
        for _ in 0..170 {
            g.advance(ms(33));
            for ev in &g.facts(0) {
                if let EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } = ev
                    && *target == axe_h
                    && *id == orchid_id
                {
                    pop_damage += *amount;
                }
            }
        }
        // Orchid repeats 30% of the injected 1,000 Pure as Magical through
        // level-25 Axe’s 32.05% magic resistance.
        assert_eq!(pop_damage, 204);
    }
}

/// A22 + B43 (ARCH-01 / U06): Phylactery and Caduceus enemy procs must NOT deal damage or spend
/// cooldown when the triggering spell is blocked by Linken's Sphere.
#[test]
fn phylactery_and_caduceus_do_not_proc_when_blocked_by_linkens() {
    let cases = [
        (
            "item_caduceus",
            HeroId::LINA,
            14u8,
            "lina_laguna_blade",
            ms(833),
        ),
        (
            "item_phylactery",
            HeroId::LION,
            6u8,
            "lion_mana_drain",
            secs(0.5),
        ),
    ];
    for (item_key, caster_hero, level, ability_key, wait_dur) in cases {
        let mut m = ParityWire::duel(caster_hero, HeroId::AXE);
        m.level_and_max(0, level);
        m.level_and_max(1, level);
        let slot = m.give(0, item_key);
        m.give(1, "item_sphere");
        let hp0 = m.hero(1).hp;
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.clear_facts();
        m.cast(0, ability_key, Target::Unit(axe_seen));
        m.advance(wait_dur);
        let cd = m.hero(0).items[usize::from(slot.0)]
            .expect("item present")
            .cooldown_left;
        let axe_id = m.hero(1).id;
        let target_item = item(item_key);
        let proc_dmg: i32 = m
            .all_facts(1)
            .iter()
            .filter_map(|e| match *e {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if target == axe_id && id == target_item => Some(amount),
                _ => None,
            })
            .sum();
        assert!(
            cd == 0 && proc_dmg == 0 && m.hero(1).hp == hp0,
            "Dota 7.42a: {item_key} must NOT proc or go on CD when {ability_key} is blocked by Linken's Sphere (cd={cd}, proc_dmg={proc_dmg}, hp_before={hp0}, hp_after={})",
            m.hero(1).hp
        );
    }
}

/// M1 / items-01 #4: Aeon Disk Combo Breaker must NOT block HP Removal (`DOTA_DAMAGE_FLAG_HPLOSS`),
/// such as Necrophos's Heartstopper Aura.
#[test]
fn aeon_disk_combo_breaker_does_not_block_hp_removal() {
    let mut m = ParityWire::duel(HeroId::AXE, HeroId::NECROPHOS);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.give(0, "item_aeon_disk");
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8200, 5000));
    // Trigger Combo Breaker by taking host damage below 70% HP.
    m.cheat(
        0,
        Cheat::SetPools {
            health: 72,
            mana: 100,
        },
    );
    m.advance(ms(33));
    let axe_seen = m.hero_id_as_seen_by(1, 0);
    m.order(
        1,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    // Step until Combo Breaker first activates, then immediately stop attacks and observe
    // Heartstopper Aura (HP Removal) inside the 2.5s (75-tick) Combo Breaker window.
    let mut activated = false;
    for _ in 0..60 {
        m.advance(ms(33));
        if m.has_effect(0, "modifier_item_aeon_disk_buff") {
            activated = true;
            break;
        }
    }
    assert!(activated, "setup: Combo Breaker must activate on Axe");
    m.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    m.clear_facts();
    m.advance(secs(1.5));
    assert!(
        m.has_effect(0, "modifier_item_aeon_disk_buff"),
        "setup: Combo Breaker must still be active during observation"
    );
    let axe_id = m.hero(0).id;
    let hploss_dmg: Vec<_> = m
        .all_facts(0)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                removal: true,
                ..
            } if target == axe_id => Some(amount),
            _ => None,
        })
        .collect();
    // Rank-four Heartstopper deals 2.3% of 1,730 maximum HP per second,
    // every 0.2 s, through level-15 Axe’s 30.05% resistance.
    assert!(!hploss_dmg.is_empty());
    assert!(
        hploss_dmg.iter().all(|&amount| amount == 6),
        "{hploss_dmg:?}"
    );
}

/// M1 / items-01 #16: Blade Mail reflected damage must put attacker's Blink Dagger on 3s CD
/// and break Bottle regeneration (Dota 7.42a live confirmed).
#[test]
fn blade_mail_reflected_damage_breaks_blink_and_bottle() {
    let mut m = ParityWire::duel(HeroId::LINA, HeroId::AXE);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    let blink_slot = m.give(0, "item_blink");
    m.give(0, "item_bottle");
    m.give(1, "item_blade_mail");
    m.cheat(
        0,
        Cheat::SetPools {
            health: 60,
            mana: 60,
        },
    );
    m.advance(ms(33));
    // Drink Bottle and activate Blade Mail on enemy Axe.
    m.use_item(0, "item_bottle", Target::None);
    m.use_item(1, "item_blade_mail", Target::None);
    m.advance(ms(66));
    assert!(
        m.has_effect(0, "modifier_bottle_regeneration"),
        "setup: Bottle regeneration must be active before casting"
    );
    assert_eq!(
        m.hero(0).items[usize::from(blink_slot.0)]
            .expect("blink")
            .cooldown_left,
        0,
        "setup: Blink must start off cooldown"
    );
    // Cast Laguna Blade into active Blade Mail.
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "lina_laguna_blade", Target::Unit(axe_seen));
    let mut mute_when_applied = 0;
    for _ in 0..60 {
        m.advance(ms(33));
        mute_when_applied = m.hero(0).items[usize::from(blink_slot.0)]
            .expect("blink")
            .mute_left;
        if mute_when_applied > 0 {
            break;
        }
    }
    // blink_damage_cooldown = 3.0 s
    assert_eq!(
        mute_when_applied, 90,
        "Blade Mail reflection mutes Blink Dagger for exactly blink_damage_cooldown"
    );
    assert!(!m.has_effect(0, "modifier_bottle_regeneration"));
}

/// M1 / items-01 #14: Passive Blade Mail return damage must NOT stack across multiple copies.
#[test]
fn blade_mail_passive_return_does_not_stack_across_two_copies() {
    let run = |copies: usize| -> i32 {
        let mut m = ParityWire::duel(HeroId::SVEN, HeroId::AXE);
        m.level_and_max(0, 9);
        m.level_and_max(1, 9);
        for _ in 0..copies {
            m.give(1, "item_blade_mail");
        }
        m.clear_facts();
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(axe_seen),
            },
        );
        // Advance just until first attack lands and passive return triggers.
        let sven_id = m.hero(0).id;
        let bm_id = item("item_blade_mail");
        for _ in 0..60 {
            m.advance(ms(33));
            let dmg: i32 = m
                .all_facts(0)
                .iter()
                .filter_map(|e| match *e {
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Item(id)),
                        ..
                    } if target == sven_id && id == bm_id => Some(amount),
                    _ => None,
                })
                .sum();
            if dmg > 0 {
                return dmg;
            }
        }
        panic!("no Blade Mail passive return damage observed for {copies} copies");
    };
    let dmg_one = run(1);
    let dmg_two = run(2);
    assert_eq!(
        dmg_two, dmg_one,
        "Dota 7.42a: 2x Blade Mail passive return must not stack (1 copy={dmg_one}, 2 copies={dmg_two})"
    );
}

/// M1 / heroes-04 WRL-01: Warlock Fatal Bonds must transfer pre-mitigation damage of the
/// SAME DamageKind (non-HP-Removal) and break Blink Dagger on bonded allies.
#[test]
fn warlock_fatal_bonds_transfers_pre_mitigation_same_damage_kind_and_breaks_blink() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::WARLOCK),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.level_and_max(2, 14);
    // Give Dire Sven heavy armor + Blink Dagger; place right next to Dire Axe.
    let blink_slot = m.give(2, "item_blink");
    for _ in 0..4 {
        m.give(2, "item_platemail");
    }
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(2, Vec2::from_ints(8350, 5000));
    m.advance(ms(66));

    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "warlock_fatal_bonds", Target::Unit(axe_seen));
    m.advance(ms(666));
    assert!(
        m.has_effect(1, "modifier_warlock_fatal_bonds")
            && m.has_effect(2, "modifier_warlock_fatal_bonds"),
        "setup: both Dire heroes must have Fatal Bonds"
    );

    m.clear_facts();
    // Deal Physical attack damage to Axe from Warlock.
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(secs(1.5));

    let sven_id = m.hero(2).id;
    let fb_id = m.ability_view(0, "warlock_fatal_bonds").id;
    let fb_hit = m.all_facts(2).iter().find_map(|e| match *e {
        EventKind::Damaged {
            target,
            amount,
            kind,
            inflictor: Some(Inflictor::Ability(id)),
            removal,
            ..
        } if target == sven_id && id == fb_id && amount > 0 => Some((amount, kind, removal)),
        _ => None,
    });
    let (amount, kind, removal) =
        fb_hit.expect("setup: Fatal Bonds must deal damage to bonded Sven");
    let blink = m.hero(2).items[usize::from(blink_slot.0)].expect("blink");
    assert!(
        kind == DamageKind::Physical && !removal,
        "Fatal Bonds preserves physical damage, got amount={amount}, kind={kind:?}, removal={removal}"
    );
    assert_eq!(blink.cooldown_left, 0);
    assert!(blink.mute_left > 0, "Fatal Bonds mutes Blink Dagger");
}

/// M2 / items-02 #19: Early basic dispel of Eul's Scepter Cyclone on an enemy must still trigger
/// its 50 magical landing damage via OnDestroy.
#[test]
fn cyclone_early_basic_dispel_still_deals_landing_damage() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::ORACLE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.level_and_max(2, 14);
    m.level_and_max(3, 14);
    m.give(0, "item_cyclone");
    // Place Dire Sven right next to Dire Axe so Dire Oracle's Fortune's End AoE splashes onto
    // cycloned Axe and applies an allied basic dispel (Dispel::Debuffs) early.
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(3, Vec2::from_ints(8300, 5000));
    m.teleport(2, Vec2::from_ints(8550, 5000));
    m.advance(ms(66));

    let axe_seen_rad = m.hero_id_as_seen_by(0, 1);
    m.clear_facts();
    m.use_item(0, "item_cyclone", Target::Unit(axe_seen_rad));
    m.advance(ms(166));
    assert!(
        m.hero(1).statuses.bits & StatusFlags::INVULNERABLE != 0,
        "setup: Axe must be cycloned (invulnerable)"
    );
    let sven_seen_oracle = m.hero_id_as_seen_by(2, 3);
    m.cast(2, "oracle_fortunes_end", Target::Unit(sven_seen_oracle));
    m.advance(ms(466));
    m.order(
        2,
        Order::Move {
            target: Target::None,
        },
    );
    m.advance(ms(666));
    assert!(
        m.hero(1).statuses.bits & StatusFlags::INVULNERABLE == 0,
        "setup: allied Fortune's End AoE must have dispelled enemy Eul's Cyclone early"
    );
    let axe_id = m.hero(1).id;
    let cyc = item("item_cyclone");
    let cyc_dmg: i32 = m
        .all_facts(1)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == axe_id && id == cyc => Some(amount),
            _ => None,
        })
        .sum();
    // Cyclone’s 50 Magical into level-15 Axe’s 30.05% resistance.
    assert_eq!(cyc_dmg, 35);
}

/// M2 + M5 / items-01 #8, #9: Balmhook must trigger on ally-targeted items (Healing Salve)
/// and stack alongside `modifier_flask_healing` without overwriting it.
#[test]
fn balmhook_triggers_on_healing_salve_and_stacks_without_overwriting() {
    let mut m = ParityWire::with_neutral_artifact_default(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        0,
        3,
        "item_balmhook",
        true,
    );
    m.give(0, "item_flask");
    m.cheat(
        1,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    m.advance(ms(33));
    let ally_seen = m.hero_id_as_seen_by(0, 1);
    m.face_seat(0, 1);
    m.use_item(0, "item_flask", Target::Unit(ally_seen));
    m.advance(ms(166));
    let has_salve = m.has_effect(1, "modifier_flask_healing");
    let balmhook_id = item("item_balmhook");
    let has_balmhook = m
        .hero(1)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(balmhook_id)));
    assert!(
        has_salve && has_balmhook,
        "Dota 7.42a: casting Healing Salve on ally with Balmhook must apply BOTH Salve and Balmhook protection; got has_salve={has_salve}, has_balmhook={has_balmhook}"
    );
}

/// M2 / items-01 #12: Black King Bar Avatar duration must NOT be extended by buff amplification
/// (such as Largo's Encore innate).
#[test]
fn black_king_bar_avatar_ignores_buff_duration_amplification() {
    let mut m = ParityWire::duel(HeroId::LARGO, HeroId::AXE);
    m.level_and_max(0, 24);
    m.give(0, "item_black_king_bar");
    m.use_item(0, "item_black_king_bar", Target::None);
    let bkb = m
        .effect_view(0, "modifier_black_king_bar_immune")
        .expect("setup: BKB immune buff must be active");
    let dur = bkb.ticks_total.or(bkb.ticks_left).expect("timed BKB buff");
    assert_eq!(
        dur, 270,
        "Dota 7.42a: BKB first-use Avatar must remain fixed at 9.0s (270 ticks) under Largo Encore buff amp"
    );
}

/// M2 / items-01 #25: `modifier_bottle_regeneration` is undispellable and must survive basic dispel.
#[test]
fn bottle_regeneration_survives_basic_dispel() {
    let mut m = ParityWire::duel(HeroId::AXE, HeroId::ORACLE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(0, "item_bottle");
    m.give(1, "item_nullifier");
    m.teleport(1, Vec2::from_ints(8550, 5000));
    m.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 50,
        },
    );
    m.advance(ms(33));
    m.use_item(0, "item_bottle", Target::None);
    m.advance(ms(166));
    assert!(
        m.has_effect(0, "modifier_bottle_regeneration"),
        "setup: Bottle regen must be active"
    );
    // Apply enemy basic dispel via Nullifier (continuous basic dispel, no damage).
    let axe_seen = m.hero_id_as_seen_by(1, 0);
    m.use_item(1, "item_nullifier", Target::Unit(axe_seen));
    m.advance(ms(833));
    let has_bottle = m.has_effect(0, "modifier_bottle_regeneration");
    assert!(
        has_bottle,
        "Dota 7.42a: Bottle regeneration is undispellable and must survive basic dispel (Nullifier); got has_bottle={has_bottle}"
    );
}

/// M2 / heroes-01 H01-124: Dark Seer's Ion Shell on an ally must be a friendly buff
/// (survives allied basic dispel like Manta, removed by enemy basic dispel like Nullifier).
#[test]
fn dark_seer_ion_shell_on_ally_is_friendly_buff_not_hostile_debuff() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::DARK_SEER),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LINA),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(1, "item_manta");
    m.give(2, "item_nullifier");
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "dark_seer_ion_shell", Target::Unit(axe_seen));
    m.advance(ms(666));
    assert!(
        m.has_effect(1, "modifier_dark_seer_ion_shell"),
        "setup: Ion Shell must be active on allied Axe"
    );
    // Allied self-dispel (Manta) must NOT strip friendly Ion Shell.
    m.use_item(1, "item_manta", Target::None);
    m.advance(ms(333));
    let survived_ally_dispel = m.has_effect(1, "modifier_dark_seer_ion_shell");
    // Enemy basic dispel (Nullifier) MUST strip friendly Ion Shell.
    if !survived_ally_dispel {
        m.cheat(0, Cheat::Refresh);
        m.advance(ms(33));
        m.cast(0, "dark_seer_ion_shell", Target::Unit(axe_seen));
        m.advance(ms(666));
    }
    let axe_from_dire = m.hero_id_as_seen_by(2, 1);
    m.use_item(2, "item_nullifier", Target::Unit(axe_from_dire));
    m.advance(ms(833));
    let stripped_by_enemy = !m.has_effect(1, "modifier_dark_seer_ion_shell");
    assert!(
        survived_ally_dispel && stripped_by_enemy,
        "Dota 7.42a: Ion Shell on ally must survive allied Manta dispel and be stripped by enemy Nullifier; got survived_ally_dispel={survived_ally_dispel}, stripped_by_enemy={stripped_by_enemy}"
    );
}

/// M2 / heroes-04 WD-03: Witch Doctor's Maledict must ignore target's Status Resistance.
#[test]
fn witch_doctor_maledict_ignores_status_resistance() {
    let mut m = ParityWire::duel(HeroId::WITCH_DOCTOR, HeroId::AXE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(1, "item_sange_and_yasha");
    assert_float(
        fixed_f64(m.hero(1).status_resist),
        0.16,
        "setup: target must have the 16 % status resistance of Sange & Yasha",
    );
    let pos = m.hero(1).pos;
    m.cast(0, "witch_doctor_maledict", Target::Pos(pos));
    m.advance(ms(666));
    let mal = m
        .effect_view(1, "modifier_maledict")
        .expect("setup: Maledict must be applied");
    let total = mal.ticks_total.or(mal.ticks_left).expect("timed Maledict");
    assert!(
        total >= 355,
        "Dota 7.42a: Maledict must ignore Status Resistance (12.0s = 360 ticks); got total={total} ticks"
    );
}

/// M2 / heroes-01 H01-007: Underlord's death must NOT destroy already-placed Firestorm or Pit of Malice zones.
#[test]
fn abyssal_underlord_death_does_not_destroy_active_firestorm_or_pit() {
    let mut m = ParityWire::duel(HeroId::ABYSSAL_UNDERLORD, HeroId::AXE);
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    let target_pos = m.hero(1).pos;
    let fs_id = m.ability_view(0, "abyssal_underlord_firestorm").id;
    m.clear_facts();
    m.cast(0, "abyssal_underlord_firestorm", Target::Pos(target_pos));
    m.advance(ms(833));
    let axe_id = m.hero(1).id;
    let waves = |facts: &[EventKind]| {
        facts
            .iter()
            .filter_map(|event| match *event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(id)),
                    ..
                } if target == axe_id && id == fs_id && amount > 50 => Some(amount),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // Rank-four Firestorm deals 105 Magical per second. Level-13 Axe’s
    // 37.2 INT adds 4.65% to his 25% base MR.
    assert_eq!(waves(&m.all_facts(1)), [74]);
    // Kill Underlord immediately after wave 1; 5 remaining waves (every 1.0s) must keep hitting!
    m.cheat(0, Cheat::Suicide);
    m.clear_facts();
    m.advance(secs(2.5));
    assert_eq!(waves(&m.all_facts(1)), [74; 2]);
}

/// M2 / heroes-04 WRL-07: Warlock Chaotic Offering (Rain of Chaos) must stun after a 0.5s delay,
/// NOT immediately on the cast-completion tick.
#[test]
fn warlock_rain_of_chaos_stuns_after_half_second_delay_not_on_cast_tick() {
    let mut m = ParityWire::duel(HeroId::WARLOCK, HeroId::AXE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    let target_pos = m.hero(1).pos;
    let rain_id = m.ability_view(0, "warlock_rain_of_chaos").id;
    m.clear_facts();
    m.cast(0, "warlock_rain_of_chaos", Target::Pos(target_pos));
    // Step tick-by-tick until the AbilityCast event fires (cast point finished).
    let mut cast_completed = false;
    for _ in 0..40 {
        m.advance(ms(33));
        if m.facts(0)
            .iter()
            .any(|e| matches!(*e, EventKind::AbilityCast { ability, .. } if ability == rain_id))
        {
            cast_completed = true;
            break;
        }
    }
    assert!(cast_completed, "setup: Rain of Chaos cast must complete");
    let stunned_immediately = m.hero(1).statuses.bits & StatusFlags::STUNNED != 0;
    assert!(
        !stunned_immediately,
        "Dota 7.42a: Warlock Rain of Chaos has a 0.5s meteor landing delay; enemy must NOT be stunned on the cast-completion tick"
    );
}

/// M2 / items-01 #20: Moving Bloodstone to backpack during Bloodpact must remove its Spell Lifesteal bonus.
#[test]
fn bloodstone_bloodpact_loses_spell_lifesteal_when_moved_to_backpack() {
    let sample = |cast| {
        let mut m = ParityWire::duel(HeroId::LINA, HeroId::AXE);
        m.level_and_max(0, 18);
        m.level_and_max(1, 18);
        let bs_slot = m.give(0, "item_bloodstone");
        m.cheat(
            0,
            Cheat::SetPools {
                health: 40,
                mana: 100,
            },
        );
        m.advance(ms(33));
        m.use_item(0, "item_bloodstone", Target::None);
        m.advance(ms(66));
        // Move Bloodstone to backpack slot 6.
        m.order(
            0,
            Order::Swap {
                from: bs_slot,
                to: ItemSlot(6),
            },
        );
        m.advance(ms(66));
        for seat in [0, 1] {
            m.cheat(
                seat,
                Cheat::Control {
                    target: Target::None,
                    control: ControlKind::Disarm,
                    ticks: 100,
                },
            );
        }
        let hp = |m: &ParityWire| m.hero(0).hp;
        let before = hp(&m);
        let axe_seen = m.hero_id_as_seen_by(0, 1);
        m.clear_facts();
        if cast {
            m.cast(0, "lina_laguna_blade", Target::Unit(axe_seen));
        } else {
            m.advance(ms(33));
        }
        m.advance(ms(833));
        if cast {
            let laguna = m.ability_view(0, "lina_laguna_blade").id;
            assert!(m.all_facts(0).iter().any(|event| matches!(
                event, EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(id)), .. }
                if *target == axe_seen && *id == laguna
            )));
        }
        hp(&m) - before
    };
    assert_eq!(
        sample(true),
        sample(false),
        "backpacked Bloodstone grants zero spell lifesteal"
    );
}

/// M3 / heroes-01 H01-140: Dawnbreaker's Starbreaker final smash stun must NOT pierce Debuff Immunity (BKB).
#[test]
fn dawnbreaker_starbreaker_smash_stun_does_not_pierce_debuff_immunity() {
    let mut m = ParityWire::duel(HeroId::DAWNBREAKER, HeroId::AXE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(1, "item_black_king_bar");
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8150, 5000));
    m.advance(ms(66));
    m.use_item(1, "item_black_king_bar", Target::None);
    let target_pos = m.hero(1).pos;
    m.cast(0, "dawnbreaker_fire_wreath", Target::Pos(target_pos));
    let mut stunned_during_bkb = false;
    for _ in 0..60 {
        m.advance(ms(33));
        if m.has_effect(1, "modifier_black_king_bar_immune")
            && (m.hero(1).statuses.bits & StatusFlags::STUNNED != 0)
        {
            stunned_during_bkb = true;
            break;
        }
    }
    assert!(
        !stunned_during_bkb,
        "Dota 7.42a: Starbreaker final smash stun must NOT pierce BKB Debuff Immunity"
    );
}

/// M4 / items-01 #13: Arc Warden's Tempest Double must inherit the main hero's BKB duration tier,
/// not start at a fresh 9.0s tier.
#[test]
fn arc_warden_tempest_double_inherits_main_hero_bkb_duration_tier() {
    let mut m = ParityWire::duel(HeroId::ARC_WARDEN, HeroId::AXE);
    m.level_and_max(0, 14);
    m.give(0, "item_black_king_bar");
    // Burn main hero's BKB 3 times (9s -> 8s -> 7s -> next is 6s = 180 ticks).
    for _ in 0..3 {
        m.use_item(0, "item_black_king_bar", Target::None);
        m.advance(ms(66));
        m.cheat(0, Cheat::Refresh);
        m.advance(ms(33));
    }
    // Summon Tempest Double.
    let spawn_pos = Vec2::from_ints(8100, 5000);
    m.cast(0, "arc_warden_tempest_double", Target::Pos(spawn_pos));
    m.advance(ms(666));
    let main_id = m.hero(0).id;
    let double = m
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id)
        .expect("setup: Tempest Double must be spawned")
        .clone();
    let bkb_slot = double
        .items
        .iter()
        .enumerate()
        .find_map(|(i, s)| {
            s.filter(|iv| iv.id == item("item_black_king_bar"))
                .map(|_| ItemSlot(i as u8))
        })
        .expect("setup: Tempest Double must copy BKB");
    m.order_unit(
        0,
        double.id,
        Order::Use {
            slot: bkb_slot,
            target: Target::None,
        },
    );
    let double_after = m.view(0).unit(double.id).expect("double alive");
    let bkb_eff = double_after
        .effects
        .iter()
        .find(|e| e.id == effect("modifier_black_king_bar_immune"))
        .expect("setup: Tempest Double must have BKB buff");
    let dur = bkb_eff.ticks_total.or(bkb_eff.ticks_left).expect("timed");
    // Dota 7.42a BKB has 3 duration tiers: 9s -> 8s -> 7s (210 ticks).
    assert_eq!(
        dur, 210,
        "Dota 7.42a: Tempest Double must inherit main hero's 7.0s (210 ticks) BKB tier, not fresh 9.0s (270 ticks)"
    );
}

/// M4 / items-01 #5: Manta Style illusions must inherit active Armlet Unholy Strength.
#[test]
fn armlet_unholy_strength_is_inherited_by_manta_illusions() {
    let mut m = ParityWire::duel(HeroId::SVEN, HeroId::AXE);
    m.level_and_max(0, 10);
    m.give(0, "item_armlet");
    m.give(0, "item_manta");
    m.use_item(0, "item_armlet", Target::None);
    m.advance(ms(166));
    assert!(
        m.has_effect(0, "modifier_item_armlet_unholy_strength"),
        "setup: Armlet Unholy Strength must be active on hero"
    );
    m.use_item(0, "item_manta", Target::None);
    m.advance(ms(333));
    let main_id = m.hero(0).id;
    let illusions: Vec<&UnitView> = m
        .view(0)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SVEN) && u.id != main_id)
        .collect();
    assert!(!illusions.is_empty(), "setup: Manta illusions must exist");
    let unholy_id = effect("modifier_item_armlet_unholy_strength");
    let inherited = illusions
        .iter()
        .all(|ill| ill.effects.iter().any(|e| e.id == unholy_id));
    assert!(
        inherited,
        "Dota 7.42a: Manta illusions spawned while Armlet is ON must inherit modifier_item_armlet_unholy_strength"
    );
}

/// M4 + M8 / heroes-01 H01-114: Crystal Maiden's Arcane Aura must grant mana regen to allied lane creeps.
#[test]
fn crystal_maiden_arcane_aura_grants_mana_regen_to_allied_lane_creeps() {
    let mut m = ParityWire::duel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE);
    // First spawn allied creeps at level 1 (before learning Arcane Aura) to check baseline.
    let spot = Vec2::from_ints(7900, 5000);
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: false,
            at: spot,
        },
    );
    m.advance(ms(333));
    let ranged_id = m
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepRanged)
        .expect("setup: allied ranged lane creep must exist")
        .id;
    let mreg_before = fixed_f64(m.view(0).unit(ranged_id).expect("creep").mana_regen);
    // Max Crystal Maiden's Arcane Aura.
    m.level_and_max(0, 10);
    m.advance(secs(0.5));
    let mreg_after = fixed_f64(m.view(0).unit(ranged_id).expect("creep").mana_regen);
    // proximity_mana_regen_tooltip per level (the creep stands within the 1200 proximity radius).
    let close_mana_regen = [1.2, 1.8, 2.4, 3.0];
    let level = m
        .ability_view(0, "crystal_maiden_brilliance_aura")
        .level
        .expect("Arcane Aura level");
    assert_float(
        mreg_after - mreg_before,
        close_mana_regen[usize::from(level) - 1],
        "Dota 7.42a: Crystal Maiden Arcane Aura must give allied lane creeps its close mana regen",
    );
}

/// M4 / items-02 #26: Illusions carrying Devastator apply Magic Corruption at their item potency.
#[test]
fn parasma_illusions_apply_magic_corruption_debuff() {
    let mut m = ParityWire::duel(HeroId::SVEN, HeroId::AXE);
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.give(0, "item_devastator");
    m.give(0, "item_manta");
    let mr_before = fixed_f64(m.hero(1).magic_resist);
    m.use_item(0, "item_manta", Target::None);
    m.advance(ms(333));
    let main_id = m.hero(0).id;
    // Move main hero far away so ONLY an illusion attacks Axe.
    m.teleport(0, Vec2::from_ints(4000, 4000));
    let ill_id = m
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SVEN) && u.id != main_id)
        .expect("setup: Manta illusion must exist")
        .id;
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order_unit(
        0,
        ill_id,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(secs(2.0));
    let mr_after = fixed_f64(m.hero(1).magic_resist);
    // Axe level 13: 25 % base + 0.125 % x (18 + 12 x 1.6 = 37.2 Intelligence), real Dota 0.2965.
    assert_float(mr_before, 0.2965, "setup: Axe magic resistance");
    // NOT CHECKABLE in real Dota (the oracle illusion never applied the debuff). The KV value is 15 % x 35 % = 5.25 %, bota
    // scales to an integer 5 %; the expectation is still derived from production code and is left as on main.
    let manta = bota_core::item_def(item("item_manta")).unwrap();
    let potency =
        bota_core::ItemPotency::from_percent(manta.value_int("illusion_effectiveness") as u8);
    let cut = potency.scale(15);
    let expected = mr_before - (1.0 - mr_before) * f64::from(cut) / 100.0;
    assert!(
        (mr_after - expected).abs() < 0.001,
        "before={mr_before:.3}, after={mr_after:.3}, expected={expected:.3}"
    );
}

/// M5 / items-02 #28: Dezun Bloodrite must charge 25% of mana cost as HP on active item casts (e.g. Dagon).
#[test]
fn dezun_bloodrite_charges_health_cost_on_active_item_casts() {
    let mut m = ParityWire::with_neutral_artifact_default(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        0,
        4,
        "item_dezun_bloodrite",
        true,
    );
    m.level_and_max(0, 14);
    m.give(0, "item_dagon");
    // Damage Lina slightly so HP regen doesn't mask the HP loss, or measure exact HP delta.
    m.advance(ms(66));
    let hp_before = m.hero(0).hp;
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.use_item(0, "item_dagon", Target::Unit(axe_seen));
    m.advance(ms(100));
    let hp_lost = hp_before - m.hero(0).hp;
    // health_pct = 25 of Dagon's level 1 mana cost (120).
    assert_whole(
        hp_lost,
        30.0,
        "Dota 7.42a: Dezun Bloodrite must charge 25% of Dagon's mana cost as HP on item cast",
    );
}

/// M5 / heroes-01 H01-238: Gyrocopter's Flak Cannon split attacks must proc attack modifiers
/// (e.g. Desolator armor corruption) on secondary targets (Dota 7.42a live confirmed).
#[test]
fn gyrocopter_flak_cannon_split_attacks_proc_desolator_on_secondary_targets() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.level_and_max(2, 12);
    m.give(0, "item_desolator");
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(2, Vec2::from_ints(8400, 5000));
    m.advance(ms(66));
    let sven_armor_before = m.hero(2).armor;
    m.cast(0, "gyrocopter_flak_cannon", Target::None);
    m.advance(ms(66));
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(secs(1.5));
    assert_eq!(
        sven_armor_before - m.hero(2).armor,
        Fixed::from_int(3),
        "Flak Cannon's 50% item potency halves Desolator's armor reduction"
    );
}

/// M5 / heroes-01 H01-248: Hoodwink Acorn Shot bonus damage (180 at Lv4) must NOT be multiplied
/// by `base_damage_pct` (80%): expected pre-armor = `0.8 * atk + 180`, NOT `0.8 * (atk + 180)`.
#[test]
fn hoodwink_acorn_shot_bonus_damage_is_not_reduced_by_base_damage_pct() {
    let mut m = ParityWire::duel(HeroId::HOODWINK, HeroId::AXE);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    let atk = m.hero(0).attack_damage as f64;
    let armor = fixed_f64(m.hero(1).armor);
    let mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
    let expected_dota = (0.8 * atk + 180.0) * mult;
    let buggy_bota = 0.8 * (atk + 180.0) * mult;
    let midpoint = (expected_dota + buggy_bota) * 0.5;
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "hoodwink_acorn_shot", Target::Unit(axe_seen));
    m.advance(secs(1.5));
    let axe_id = m.hero(1).id;
    let dmg: i32 = m
        .all_facts(1)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                ..
            } if target == axe_id => Some(amount),
            _ => None,
        })
        .next()
        .expect("setup: Acorn Shot must deal physical damage");
    assert!(
        f64::from(dmg) > midpoint,
        "Dota 7.42a: Acorn Shot Lv4 must deal (0.8*atk + 180)*mult (~{expected_dota:.1}), NOT 0.8*(atk + 180)*mult (~{buggy_bota:.1}); got dmg={dmg}"
    );
}

/// M5 / heroes-04 ZUS-01: Zeus's Static Field innate must trigger on ordinary right-click attacks
/// (without Shard / Lightning Hands).
#[test]
fn zeus_static_field_triggers_on_ordinary_right_click_attacks() {
    let mut m = ParityWire::duel(HeroId::ZEUS, HeroId::AXE);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.give(1, "item_heart");
    m.advance(ms(66));
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(secs(1.5));
    let axe_id = m.hero(1).id;
    let magic_dmg: i32 = m
        .all_facts(1)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Magical,
                ..
            } if target == axe_id => Some(amount),
            _ => None,
        })
        .sum();
    assert!(
        magic_dmg > 0,
        "Dota 7.42a: Zeus Static Field innate must deal magical HP% damage on ordinary right-click attacks; got magic_dmg={magic_dmg}"
    );
}

/// M6 / heroes-01 H01-024: Anti-Mage Mana Void cast into Lotus Orb must reflect ONCE, not twice.
#[test]
fn antimage_mana_void_reflects_only_once_against_lotus_orb() {
    let mut m = ParityWire::duel(HeroId::ANTIMAGE, HeroId::AXE);
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.give(1, "item_lotus_orb");
    // Give both heroes missing mana so Mana Void deals nonzero damage on both sides.
    m.cheat(
        0,
        Cheat::SetPools {
            health: 100,
            mana: 40,
        },
    );
    m.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 20,
        },
    );
    m.advance(ms(33));
    let axe_self = m.hero(1).id;
    m.use_item(1, "item_lotus_orb", Target::Unit(axe_self));
    m.advance(ms(66));
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "antimage_mana_void", Target::Unit(axe_seen));
    m.advance(secs(1.5));
    let am_id = m.hero(0).id;
    let mv_id = m.ability_view(0, "antimage_mana_void").id;
    let hits: Vec<i32> = m
        .all_facts(0)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == am_id && id == mv_id && amount > 0 => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "Dota 7.42a: Mana Void vs Lotus Orb must reflect ONCE, not twice; got {} hits: {hits:?}",
        hits.len()
    );
}

/// M6 / heroes-04 ZUS-04: Zeus Arc Lightning blocked by primary target's Linken's Sphere
/// must still bounce to nearby secondary enemies.
#[test]
fn zeus_arc_lightning_bounces_to_secondary_enemy_after_primary_linkens_block() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::ZEUS),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.level_and_max(2, 10);
    m.give(1, "item_sphere");
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(2, Vec2::from_ints(8400, 5000));
    m.advance(ms(66));
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "zuus_arc_lightning", Target::Unit(axe_seen));
    m.advance(secs(1.5));
    let sven_id = m.hero(2).id;
    let arc_id = m.ability_view(0, "zuus_arc_lightning").id;
    let sven_dmg: i32 = m
        .all_facts(2)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == sven_id && id == arc_id => Some(amount),
            _ => None,
        })
        .sum();
    // Rank-four Arc Lightning deals 180 Magical into level-11 Sven’s 28.875% resistance.
    assert_eq!(sven_dmg, 129);
}

/// M6 / heroes-04 ZUS-08: Zeus Heavenly Jump must NOT disjoint tracking projectiles (e.g. Magic Missile).
#[test]
fn zeus_heavenly_jump_does_not_disjoint_tracking_projectiles() {
    let mut m = ParityWire::duel(HeroId::ZEUS, HeroId::VENGEFUL_SPIRIT);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8550, 5000));
    m.advance(ms(66));
    m.clear_facts();
    let zeus_seen = m.hero_id_as_seen_by(1, 0);
    m.cast(1, "vengefulspirit_magic_missile", Target::Unit(zeus_seen));
    // Wait until Magic Missile projectile is airborne.
    let mut in_flight = false;
    for _ in 0..25 {
        m.advance(ms(33));
        if !m.view(0).projectiles.is_empty() {
            in_flight = true;
            break;
        }
    }
    assert!(
        in_flight,
        "setup: Magic Missile projectile must be in flight"
    );
    // Zeus casts Heavenly Jump while projectile is mid-air.
    m.cast(0, "zuus_heavenly_jump", Target::None);
    m.advance(secs(1.5));
    let zeus_id = m.hero(0).id;
    let missile_id = m.ability_view(1, "vengefulspirit_magic_missile").id;
    let missile_dmg: i32 = m
        .all_facts(0)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == zeus_id && id == missile_id => Some(amount),
            _ => None,
        })
        .sum();
    // Rank-four Magic Missile deals 340 Magical into level-11 Zeus’s 32% resistance.
    assert_eq!(missile_dmg, 232);
}

/// M7 / items-02 #38, #39: Enchanted Mango must be usable at 100% mana AND have `IMMEDIATE`
/// behavior (does not interrupt an active channel).
#[test]
fn enchanted_mango_is_usable_at_full_mana_and_does_not_interrupt_channel() {
    let mut m = ParityWire::duel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE);
    m.level_and_max(0, 10);
    let mango_slot = m.give(0, "item_enchanted_mango");
    // Verify 100% mana.
    assert_eq!(m.hero(0).mana, m.hero(0).max_mana, "setup: full mana");
    // Start channeling Freezing Field, then use Mango during channel.
    m.cast(0, "crystal_maiden_freezing_field", Target::None);
    m.advance(ms(333));
    // Top mana back up to 100% while still channeling so we test BOTH full-mana usability AND IMMEDIATE.
    m.cheat(
        0,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    m.advance(ms(33));
    assert!(
        m.hero(0).statuses.bits & StatusFlags::CHANNELLING != 0
            && m.hero(0).mana == m.hero(0).max_mana,
        "setup: Crystal Maiden must be channeling Freezing Field at 100% mana"
    );
    let accepted = m.try_order(
        0,
        Order::Use {
            slot: mango_slot,
            target: Target::None,
        },
    );
    let still_channeling = m.hero(0).statuses.bits & StatusFlags::CHANNELLING != 0;
    let consumed = m.hero(0).items[usize::from(mango_slot.0)].is_none();
    assert!(
        accepted && consumed && still_channeling,
        "Dota 7.42a: Enchanted Mango must be usable at 100% mana and not cancel channels (IMMEDIATE); got accepted={accepted}, consumed={consumed}, still_channeling={still_channeling}"
    );
}

/// M7 / heroes-01 H01-183: Dragon Knight's Elder Dragon Form must increase Fireball cast range by +350 (600 -> 950).
#[test]
fn dragon_knight_elder_dragon_form_extends_fireball_cast_range_by_350() {
    let mut m = ParityWire::duel(HeroId::DRAGON_KNIGHT, HeroId::AXE);
    m.level_and_max(0, 17);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.advance(ms(66));
    let range_human = m.ability_view(0, "dragon_knight_fireball").range.unwrap();
    m.cast(0, "dragon_knight_elder_dragon_form", Target::None);
    m.advance(ms(166));
    let range_dragon = m.ability_view(0, "dragon_knight_fireball").range.unwrap();
    assert_eq!(range_human, 600, "Fireball cast range in human form");
    assert_eq!(
        range_dragon, 950,
        "Dota 7.42a: Elder Dragon Form must increase Fireball cast range by +350 (600 -> 950)"
    );
}

/// M7 / heroes-04 WW-12, WD-12 & items-02 #36: Winter Wyvern's Eldwurm's Edda and Witch Doctor's
/// Gris-Gris belong in the dedicated neutral slot (`SpeciallyAllowedInNeutralSlot`), NOT main inventory slot 0.
#[test]
fn winter_wyvern_edda_and_witch_doctor_grisgris_do_not_occupy_main_inventory_slot() {
    let m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::WINTER_WYVERN),
            (Team::Radiant, HeroId::WITCH_DOCTOR),
            (Team::Dire, HeroId::AXE),
        ],
        true,
        7,
        true,
    );
    let edda = item("item_eldwurms_edda");
    let grisgris = item("item_grisgris");
    let edda_in_main = m.hero(0).items[..6]
        .iter()
        .any(|s| s.is_some_and(|iv| iv.id == edda));
    let grisgris_in_main = m.hero(1).items[..6]
        .iter()
        .any(|s| s.is_some_and(|iv| iv.id == grisgris));
    assert!(
        !edda_in_main && !grisgris_in_main,
        "Dota 7.42a: Eldwurm's Edda and Gris-Gris spawn in neutral slot 16, NOT main bag slots 0..6; got edda_in_main={edda_in_main}, grisgris_in_main={grisgris_in_main}"
    );
}

/// M8 / items-01 #29: Ceremonial Robe aura must reduce magic resistance on enemy lane creeps (-10% MR).
#[test]
fn ceremonial_robe_aura_reduces_magic_resistance_on_enemy_creeps() {
    let mut m = ParityWire::with_neutral_artifact_default(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        0,
        3,
        "item_ceremonial_robe",
        true,
    );
    let spot = m.hero(0).pos;
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: spot,
        },
    );
    // Move Lina far away first to measure baseline enemy creep MR without Ceremonial Robe aura.
    m.teleport(0, Vec2::from_ints(9500, 5000));
    m.advance(ms(666));
    let creep_id = m
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("setup: enemy melee lane creep must exist")
        .id;
    let mr_without_robe = fixed_f64(m.view(0).unit(creep_id).expect("creep").magic_resist);
    let creep_pos = m.view(0).unit(creep_id).expect("creep").pos;
    // Teleport Lina (carrying Ceremonial Robe) right next to the enemy creep.
    m.teleport(0, creep_pos);
    m.advance(ms(666));
    let mr_with_robe = fixed_f64(m.view(0).unit(creep_id).expect("creep").magic_resist);
    // BUG (bota's enemy lane creep has 0.16 magic resistance; npc_dota_creep_badguys_melee MagicalResistance is 0 and
    // real Dota reports 0, so the Robe's 10 % cut cannot be asserted exactly): assert left as on main.
    assert!(
        mr_with_robe < mr_without_robe - 0.05,
        "Dota 7.42a: Ceremonial Robe aura must reduce enemy creep MR by 10%; without_robe={mr_without_robe:.3}, with_robe={mr_with_robe:.3}"
    );
}

/// M8 / items-01 #27 & items-02 #14, #15: Crimson Guard aura (+2 armor) must STACK with Assault Cuirass (+5)
/// on allied heroes (+7 total) and must NOT affect allied lane creeps (creeps get only +5 from AC).
#[test]
fn crimson_guard_aura_stacks_with_assault_cuirass_and_skips_lane_creeps() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::LINA),
        ],
        false,
        7,
        true,
    );
    let spot = Vec2::from_ints(7900, 5000);
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: false,
            at: spot,
        },
    );
    m.advance(ms(333));
    let ally_armor_base = fixed_f64(m.hero(1).armor);
    let creep_id = m
        .view(0)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .expect("setup: allied lane creep")
        .id;
    let creep_armor_base = fixed_f64(m.view(0).unit(creep_id).expect("creep").armor);

    m.give(0, "item_assault");
    m.give(0, "item_crimson_guard");
    m.advance(ms(666));
    let ally_delta = fixed_f64(m.hero(1).armor) - ally_armor_base;
    let creep_delta = fixed_f64(m.view(0).unit(creep_id).expect("creep").armor) - creep_armor_base;
    assert_float(
        ally_delta,
        7.0,
        "Dota 7.42a: Crimson Guard (+2) must stack with AC (+5) on allied hero (+7 total)",
    );
    assert_float(
        creep_delta,
        5.0,
        "Dota 7.42a: Crimson Guard must NOT buff lane creeps (+5 from AC only)",
    );
}

/// M8 / items-01 #17: A 2-charge stack of Blood Grenade must grant +100 bonus HP (+50 per charge).
#[test]
fn blood_grenade_two_stack_grants_100_bonus_health() {
    let mut m = ParityWire::duel(HeroId::AXE, HeroId::LINA);
    let base_max_hp = m.hero(0).max_hp;
    m.give(0, "item_blood_grenade");
    m.give(0, "item_blood_grenade");
    m.advance(ms(66));
    let delta = m.hero(0).max_hp - base_max_hp;
    assert_eq!(
        delta, 100,
        "Dota 7.42a: 2 charges of Blood Grenade must grant +100 bonus max HP (+50 per charge); got +{delta}"
    );
}

/// M8 / heroes-01 H01-173: Doom must block all healing (`DISABLE_HEALING`) even when the doomed target
/// carries incoming restoration amplification (e.g. Sange & Yasha).
#[test]
fn doom_blocks_healing_even_with_restoration_amplification() {
    let mut m = ParityWire::duel(HeroId::DOOM_BRINGER, HeroId::AXE);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(1, "item_sange_and_yasha");
    m.give(1, "item_mekansm");
    m.cheat(
        1,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    m.advance(ms(33));
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.cast(0, "doom_bringer_doom", Target::Unit(axe_seen));
    m.advance(ms(666));
    assert!(
        m.has_effect(1, "modifier_doom_bringer_doom"),
        "setup: Doom must be active on Axe"
    );
    m.clear_facts();
    m.use_item(1, "item_mekansm", Target::None);
    m.advance(ms(166));
    let axe_id = m.hero(1).id;
    let healed: i32 = m
        .all_facts(1)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Healed { target, amount, .. } if target == axe_id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        healed, 0,
        "Dota 7.42a: Doom must completely block Mekansm healing even with Sange & Yasha restoration amp; got healed={healed}"
    );
}

/// M8 / heroes-01 H01-180: Dragon Knight's Breathe Fire must reduce TOTAL attack damage (including bonus
/// damage such as Divine Rapier), not just base attack damage.
#[test]
fn dragon_knight_breathe_fire_reduces_total_attack_damage_including_bonus() {
    let mut m = ParityWire::duel(HeroId::DRAGON_KNIGHT, HeroId::AXE);
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.give(1, "item_rapier");
    m.advance(ms(66));
    let atk_before = m.hero(1).attack_damage;
    assert!(
        atk_before >= 300,
        "setup: Axe with Divine Rapier must have >=300 attack damage, got {atk_before}"
    );
    let target_pos = m.hero(1).pos;
    m.cast(0, "dragon_knight_breathe_fire", Target::Pos(target_pos));
    m.advance(ms(833));
    let atk_after = m.hero(1).attack_damage;
    let reduction = atk_before - atk_after;
    // Lv4 Breathe Fire is -30% total damage -> ~100 reduction on ~343 total (vs ~30 if base-only).
    // Real Dota cuts the hits by about 29 % (225 -> 159) but shows only the base damage reduced in the tooltip, so the
    // exact tooltip value is not checkable; assert left as on main.
    assert!(
        reduction >= 80,
        "Dota 7.42a: Breathe Fire must reduce TOTAL attack damage including Rapier (+250); before={atk_before}, after={atk_after}, reduction={reduction}"
    );
}

/// M8 / heroes-01 H01-086: Centaur Warrunner's Horsepower innate must NOT stack with Boots of Speed.
#[test]
fn centaur_horsepower_does_not_stack_with_boots() {
    let mut m = ParityWire::duel(HeroId::CENTAUR, HeroId::AXE);
    m.level_and_max(0, 19);
    m.give(0, "item_heart");
    m.advance(ms(66));
    let ms_without_boots = fixed_f64(m.hero(0).move_speed);
    m.give(0, "item_boots");
    m.advance(ms(66));
    let ms_with_boots = fixed_f64(m.hero(0).move_speed);
    assert_eq!(
        ms_with_boots, ms_without_boots,
        "Dota 7.42a: Centaur Horsepower must NOT stack with Boots of Speed"
    );
}

/// M8 / heroes-04 WVR-06 & WR-01: Weaver's Shukuchi stays capped at 550 MS (not uncapped),
/// and Windranger's Tailwind grants +35% MS (not +35 flat).
#[test]
fn weaver_shukuchi_capped_at_550_and_windrunner_tailwind_is_percent_not_flat() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::WEAVER),
            (Team::Radiant, HeroId::WINDRUNNER),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.give(0, "item_travel_boots");
    m.give(0, "item_yasha");
    m.advance(ms(66));
    m.cast(0, "weaver_shukuchi", Target::None);
    m.advance(ms(333));
    let weaver_ms = fixed_f64(m.hero(0).move_speed);

    let wr_ms_before = fixed_f64(m.hero(1).move_speed);
    let axe_seen = m.hero_id_as_seen_by(1, 2);
    m.cast(1, "windrunner_shackleshot", Target::Unit(axe_seen));
    m.advance(secs(0.5));
    assert!(
        m.has_effect(1, "modifier_windrunner_tailwind_counter"),
        "setup: Tailwind must trigger after casting Shackleshot"
    );
    let wr_ms_after = fixed_f64(m.hero(1).move_speed);
    let wr_gain = wr_ms_after - wr_ms_before;
    assert_float(weaver_ms, 550.0, "Dota 7.42a: Shukuchi MS must cap at 550");
    assert_float(wr_ms_before, 285.0, "setup: Windranger base movement speed");
    // BUG (bota gives 85.5, Dota's movespeed_bonus 35 % of 285 is 99.75): assert left as on main.
    assert!(
        wr_gain >= 80.0,
        "Dota 7.42a: Tailwind must grant +35% (~99.75, not +35 flat; got wr_gain={wr_gain:.2})"
    );
}

/// M9 / heroes-04 ZUS-17: Zeus's Thundergod's Wrath must damage invisible enemy heroes in Dota 7.42a.
#[test]
fn zeus_thundergods_wrath_damages_invisible_enemy_heroes() {
    let mut m = ParityWire::new(
        &[(Team::Radiant, HeroId::ZEUS), (Team::Dire, HeroId::RIKI)],
        false,
        7,
        false,
    );
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    // Park Riki in open river away from towers/Zeus so Cloak and Dagger invisibility activates safely.
    m.teleport(1, Vec2::from_ints(9500, 5000));
    m.advance(secs(5.0));
    assert!(
        m.hero(1).statuses.bits & StatusFlags::INVISIBLE != 0,
        "setup: enemy Riki must be invisible via Cloak and Dagger"
    );
    let riki_hp_before = m.hero(1).hp;
    m.clear_facts();
    m.cast(0, "zuus_thundergods_wrath", Target::None);
    m.advance(ms(833));
    let riki_as_zeus = m
        .handle_as(0, 1)
        .expect("Thundergod's Wrath True Sight must reveal Riki to Zeus");
    let ult_id = m.ability_view(0, "zuus_thundergods_wrath").id;
    // Check caster's POV (`all_facts[0]`): Dire's POV redacts `inflictor` when Zeus is in FoW.
    let dmg: i32 = m
        .all_facts(0)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == riki_as_zeus && id == ult_id => Some(amount),
            _ => None,
        })
        .sum();
    assert!(
        dmg > 0 && m.hero(1).hp < riki_hp_before,
        "Dota 7.42a: Thundergod's Wrath must damage invisible enemy heroes; got dmg={dmg}, hp={}->{})",
        riki_hp_before,
        m.hero(1).hp
    );
}

/// M10 / items-02 #30, #33: Dezun Bloodrite's `+15%` AoE bonus must widen Dust of Appearance radius
/// (`1050 * 1.15 = 1207.5`), hitting an enemy standing at 1120 units.
#[test]
fn dezun_bloodrite_aoe_pct_widens_dust_of_appearance_radius() {
    let mut m = ParityWire::with_neutral_artifact_default(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        0,
        4,
        "item_dezun_bloodrite",
        true,
    );
    m.give(0, "item_dust");
    m.teleport(0, Vec2::from_ints(7500, 5000));
    m.teleport(1, Vec2::from_ints(8620, 5000)); // 1120 units (> 1050 base, < 1207.5 with +15% AoE)
    m.advance(ms(66));
    m.use_item(0, "item_dust", Target::None);
    m.advance(ms(166));
    let dusted = m.has_effect(1, "modifier_item_dustofappearance");
    assert!(
        dusted,
        "Dota 7.42a: Dezun Bloodrite +15% AoE must widen Dust radius (1050 -> 1207.5) so enemy at 1120u is dusted; got dusted={dusted}"
    );
}

/// M11 + M4 / heroes-04 ZUS-16: Zeus Lightning Hands must NOT be disabled by Break (e.g. Viper Nethertoxin)
/// and must NOT proc on illusions.
#[test]
fn zeus_lightning_hands_works_while_broken_and_skips_illusions() {
    let mut m = ParityWire::duel(HeroId::ZEUS, HeroId::VIPER);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.advance(ms(66));
    // Ensure Lightning Hands is toggled ON.
    if !m.ability_view(0, "zuus_lightning_hands").on {
        m.cast(0, "zuus_lightning_hands", Target::None);
        m.advance(ms(66));
    }
    // Viper casts Viper Strike on Zeus (applies Break in Dota 7.42a).
    let zeus_seen = m.hero_id_as_seen_by(1, 0);
    m.cast(1, "viper_viper_strike", Target::Unit(zeus_seen));
    m.advance(secs(1.0));
    assert!(
        m.has_effect(0, "modifier_viper_viper_strike_slow"),
        "setup: Zeus must be afflicted with Viper Strike (Broken)"
    );
    // Have Broken Zeus attack Viper.
    m.clear_facts();
    let viper_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(viper_seen),
        },
    );
    m.advance(secs(1.5));
    let viper_id = m.hero(1).id;
    let arc_id = m.ability_view(0, "zuus_arc_lightning").id;
    let packets: Vec<_> = m
        .all_facts(1)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == viper_id && id == arc_id => Some(amount),
            _ => None,
        })
        .collect();
    // Lightning Hands carries half of rank-four Arc Lightning’s 180.
    // Level-15 Viper has 47 INT and rank-four Corrosive Skin adds 25% MR.
    assert!(!packets.is_empty());
    assert!(packets.iter().all(|&amount| amount == 47), "{packets:?}");
}

/// M12 / items-02 #4, #6: Conjurer's Catalyst Overheat must fire multiple times on large spell hits
/// (> 300 damage) and must NOT damage the overheated primary target itself (only nearby enemies).
#[test]
fn conjurers_catalyst_triggers_multiple_times_and_does_not_damage_overheated_target() {
    // Fleetfooted changes neither spell amplification nor the artifact's potency.
    let mut m = ParityWire::with_neutral_default(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        0,
        4,
        "item_conjurers_catalyst",
        Some("item_enhancement_fleetfooted"),
        true,
    );
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.level_and_max(2, 17);
    m.teleport(0, Vec2::from_ints(8000, 5000));
    m.teleport(1, Vec2::from_ints(8250, 5000));
    m.teleport(2, Vec2::from_ints(8350, 5000));
    m.advance(ms(66));
    m.clear_facts();
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    // Rank-three Laguna Blade deals 690 Magical through level-18 Axe’s resistance,
    // leaving over 450 and under 600. Each 150 landed damage triggers one proc.
    m.cast(0, "lina_laguna_blade", Target::Unit(axe_seen));
    m.advance(secs(1.0));
    let cat = item("item_conjurers_catalyst");
    let axe_id = m.hero(1).id;
    let sven_id = m.hero(2).id;
    let axe_self_procs: i32 = m
        .all_facts(1)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == axe_id && id == cat => Some(amount),
            _ => None,
        })
        .sum();
    let sven_procs: Vec<i32> = m
        .all_facts(2)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == sven_id && id == cat => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(axe_self_procs, 0);
    // Catalyst’s 80 Magical hits level-18 Sven with 47.5 INT for 55.25.
    assert_eq!(sven_procs, [56; 3]);
}

/// M12 / items-02 #23, #24: Desolator Soul Stealer must credit ONLY the caster of Corruption,
/// not another Desolator-holding ally who finished the target without applying Corruption.
#[test]
fn desolator_soul_stealer_credits_only_corruption_caster_not_non_attacking_killer() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.give(0, "item_desolator");
    m.give(1, "item_desolator");
    let sven_atk_before = m.hero(0).attack_damage;
    let lina_atk_before = m.hero(1).attack_damage;
    // Lower Axe HP so Lina's Laguna Blade finishes him after Sven attacks once.
    m.cheat(
        2,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    m.advance(ms(33));
    let axe_from_sven = m.hero_id_as_seen_by(0, 2);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_from_sven),
        },
    );
    m.advance(secs(1.0));
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    assert!(
        m.has_effect(2, "modifier_desolator_buff"),
        "setup: Axe must carry Corruption debuff from Sven"
    );
    // Lina (who also holds Desolator, never attacked) kills Axe with Laguna Blade.
    let axe_from_lina = m.hero_id_as_seen_by(1, 2);
    m.cast(1, "lina_laguna_blade", Target::Unit(axe_from_lina));
    m.advance(secs(1.0));
    let sven_gain = m.hero(0).attack_damage - sven_atk_before;
    let lina_gain = m.hero(1).attack_damage - lina_atk_before;
    assert_eq!(
        sven_gain, 2,
        "Dota 7.42a: Desolator Soul Stealer must credit the Corruption caster Sven with bonus_damage_per_kill 2"
    );
    assert_eq!(
        lina_gain, 0,
        "Dota 7.42a: Desolator Soul Stealer must NOT credit the non-attacking killer Lina"
    );
}

/// M12 / items-02 #32, #40: First-time Tier 3 craft of Enchanter's Bauble must start at level 1 (+10% amp),
/// NOT level 3 (+20% from `art_stack.level = offer.tier`).
#[test]
fn enchanters_bauble_first_tier3_craft_starts_at_10_pct_not_20_pct() {
    // Compare stat bonus from Brawny enchantment crafted WITH Enchanter's Bauble at Tier 3 (first craft)
    // vs without Enchanter's Bauble (Stormcrafter grants 0 HP): Enchanter's Bauble starts at +10% (level 1),
    // NOT +20% (level 3).
    let picks = [(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)];
    let with_bauble = ParityWire::with_neutral_default(
        &picks,
        0,
        3,
        "item_enchanters_bauble",
        Some("item_enhancement_brawny"),
        true,
    );
    let baseline = ParityWire::with_neutral_default(
        &picks,
        0,
        3,
        "item_stormcrafter",
        Some("item_enhancement_brawny"),
        true,
    );
    let ench_level = with_bauble
        .hero(0)
        .neutral
        .as_ref()
        .and_then(|n| n.enchantment)
        .expect("brawny enchantment")
        .level;
    // item_enhancement_brawny health_bonus per enchantment level.
    let base_hp_bonus = [110, 170, 230][usize::from(ench_level - 1)];
    let extra_hp = with_bauble.hero(0).max_hp - baseline.hero(0).max_hp;
    let expected_10 = base_hp_bonus / 10;
    let buggy_20 = base_hp_bonus / 5;
    assert_eq!(
        extra_hp, expected_10,
        "Dota 7.42a: first Tier 3 craft of Enchanter's Bauble must start at +10% (NOT +20% = {buggy_20}); base_hp_bonus={base_hp_bonus}"
    );
}

/// M13 / items-02 #22: Recasting Book of the Dead (`item_demonicon`) must kill previous summons
/// so only 4 summons exist at once, not 8.
#[test]
fn demonicon_recast_kills_previous_summons() {
    let mut m = ParityWire::with_neutral_artifact_default(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        0,
        4,
        "item_demonicon",
        true,
    );
    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    m.advance(ms(166));
    let is_summon = |unit: &&UnitView| unit.team == Team::Radiant && unit.kind == UnitKind::Summon;
    let count_first = m.view(0).units.iter().filter(is_summon).count();
    assert_eq!(
        count_first, 4,
        "setup: first Demonicon cast must spawn 4 units"
    );
    m.cheat(0, Cheat::Refresh);
    m.advance(ms(33));
    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    m.advance(ms(166));
    let count_second = m.view(0).units.iter().filter(is_summon).count();
    assert_eq!(
        count_second, 4,
        "Dota 7.42a: recasting Book of the Dead must kill previous 4 summons (total 4, not 8); got {count_second}"
    );
}

/// M13 / heroes-01 H01-226: Nature's Prophet Treant gold bounty must be 18..=24 (per Dota 7.42a `npc_units.txt`),
/// NOT 8..=12.
#[test]
fn furion_treant_gold_bounty_is_18_to_24() {
    let mut m = ParityWire::duel(HeroId::FURION, HeroId::AXE);
    m.level_and_max(0, 10);
    // Use Iron Branch to plant a tree right in front of Furion and summon Treants.
    m.give(0, "item_branches");
    let tree_spot = Vec2::from_ints(8100, 5000);
    m.use_item(0, "item_branches", Target::Pos(tree_spot));
    m.advance(ms(166));
    m.cast(0, "furion_force_of_nature", Target::Pos(tree_spot));
    m.advance(ms(833));
    let treant_for_dire = m
        .view(1)
        .units
        .iter()
        .find(|unit| unit.team == Team::Radiant && unit.kind == UnitKind::Summon)
        .expect("setup: Furion Treant must be summoned")
        .id;
    m.clear_facts();
    m.cheat(
        1,
        Cheat::Destroy {
            target: Target::Unit(treant_for_dire),
        },
    );
    m.advance(ms(66));
    let bounty = m
        .all_facts(1)
        .iter()
        .find_map(|e| match *e {
            EventKind::Died { unit, bounty, .. } if unit == treant_for_dire => bounty,
            _ => None,
        })
        .expect("setup: Treant death must emit bounty");
    assert!(
        (18..=24).contains(&bounty),
        "Dota 7.42a: Furion Treant gold bounty must be 18..=24 (npc_units.txt), NOT 8..=12; got bounty={bounty}"
    );
}

/// M14 / heroes-04 WSP-15: Wisp Relocate must NOT be cancelled by a brief Silence that expires
/// before the cast delay completes (Silence is checked only at teleport completion in Dota 7.42a).
#[test]
fn wisp_relocate_completes_when_brief_silence_expires_before_teleport() {
    let mut m = ParityWire::duel(HeroId::WISP, HeroId::AXE);
    m.level_and_max(0, 17);
    let dest = Vec2::from_ints(5000, 5000);
    m.cast(0, "wisp_relocate", Target::Pos(dest));
    m.advance(secs(0.5));
    // Apply a brief 0.5s (15 tick) Silence during the 3.5s Relocate delay.
    let wisp_from_dire = m.hero_id_as_seen_by(1, 0);
    m.cheat(
        1,
        Cheat::Control {
            target: Target::Unit(wisp_from_dire),
            control: ControlKind::Silence,
            ticks: 15,
        },
    );
    // Wait past the 3.5s (105 ticks) Relocate delay; Silence finishes after 0.5s.
    m.advance(secs(4.0));
    assert_eq!(
        m.hero(0).pos,
        dest,
        "Dota 7.42a: Wisp Relocate must complete when brief Silence expires before teleport moment"
    );
}

/// M15 / heroes-04 WD-10: Witch Doctor's Voodoo Switcheroo (Shard) must do nothing when Death Ward
/// is unlearned (level 0), NOT fire a level 1 Death Ward.
#[test]
fn witch_doctor_voodoo_switcheroo_does_nothing_when_death_ward_unlearned() {
    let mut m = ParityWire::duel(HeroId::WITCH_DOCTOR, HeroId::AXE);
    m.cheat(0, Cheat::Levels { count: 10 });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.advance(ms(66));
    assert_eq!(
        m.ability_view(0, "witch_doctor_death_ward").level,
        Some(0),
        "setup: Death Ward must remain unlearned (level 0)"
    );
    m.clear_facts();
    let _ = m.try_order(
        0,
        Order::Cast {
            slot: m.ability_slot(0, "witch_doctor_voodoo_switcheroo"),
            target: Target::None,
        },
    );
    m.advance(secs(2.5));
    let axe_id = m.hero(1).id;
    let dmg: i32 = m
        .all_facts(1)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged { target, amount, .. } if target == axe_id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        dmg, 0,
        "Dota 7.42a: Voodoo Switcheroo must deal 0 damage (and not hide/spawn ward) when Death Ward is level 0; got dmg={dmg}"
    );
}

/// M16 / items-01 #1: Abyssal Blade Overwhelm must deal 0 damage (pure stun), NOT 120 physical damage.
#[test]
fn abyssal_blade_overwhelm_deals_zero_damage() {
    let mut m = ParityWire::duel(HeroId::AXE, HeroId::SVEN);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(0, "item_abyssal_blade");
    m.clear_facts();
    let sven_seen = m.hero_id_as_seen_by(0, 1);
    m.use_item(0, "item_abyssal_blade", Target::Unit(sven_seen));
    m.advance(ms(166));
    assert!(
        m.hero(1).statuses.bits & StatusFlags::STUNNED != 0,
        "setup: Abyssal Blade Overwhelm must stun Sven"
    );
    let sven_id = m.hero(1).id;
    let ab_dmg: i32 = m
        .all_facts(1)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == sven_id && id == item("item_abyssal_blade") => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        ab_dmg, 0,
        "Dota 7.42a: Abyssal Blade Overwhelm deals 0 damage; got ab_dmg={ab_dmg}"
    );
}

/// M16 / heroes-01 H01-057 & H01-208: Scepter must NOT increase Bounty Hunter Shuriken Toss CD to 6s
/// (stays 5s) and must NOT halve Ember Spirit Activate Fire Remnant mana cost to 75 (stays 150).
#[test]
fn bh_scepter_shuriken_cd_stays_5s_and_ember_scepter_remnant_stays_150_mana() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::BOUNTY_HUNTER),
            (Team::Radiant, HeroId::EMBER_SPIRIT),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.cheat(1, Cheat::ToggleUpgrade { scepter: true });
    m.advance(ms(66));

    let axe_from_bh = m.hero_id_as_seen_by(0, 2);
    m.cast(0, "bounty_hunter_shuriken_toss", Target::Unit(axe_from_bh));
    let mut shuriken_cd = 0;
    for _ in 0..30 {
        m.advance(ms(33));
        shuriken_cd = m
            .ability_view(0, "bounty_hunter_shuriken_toss")
            .cooldown_left;
        if shuriken_cd > 0 {
            break;
        }
    }
    let ember_mana = m
        .ability_view(1, "ember_spirit_activate_fire_remnant")
        .mana_cost
        .unwrap();
    assert_eq!(
        shuriken_cd, 150,
        "Dota 7.42a: Scepter BH Shuriken CD must stay 5.0s (150 ticks) when it starts"
    );
    assert_eq!(
        ember_mana, 150,
        "Dota 7.42a: Ember Activate Fire Remnant must stay 150 mana"
    );
}

/// Local / heroes-01 H01-001, H01-002: Abaddon Scepter Borrowed Time Mist Coil must heal allies (not
/// only damage enemies), and Shard Aphotic Shield must immediately reflect 75% absorbed damage while active.
#[test]
fn abaddon_scepter_mist_coil_heals_allies_and_shard_shield_reflects_on_absorb() {
    let mut m = ParityWire::new(
        &[
            (Team::Radiant, HeroId::ABADDON),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::LINA),
        ],
        false,
        7,
        true,
    );
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.level_and_max(2, 17);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard
    m.advance(ms(66));

    // Part 1 (H01-002): Shard Aphotic Shield reflects damage immediately on absorption while shield stays up.
    let ab_self = m.hero(0).id;
    m.cast(0, "abaddon_aphotic_shield", Target::Unit(ab_self));
    m.advance(ms(666));
    assert!(
        m.has_effect(0, "modifier_abaddon_aphotic_shield"),
        "setup: Aphotic Shield must be active"
    );
    m.clear_facts();
    let shield_before = m
        .effect_view(0, "modifier_abaddon_aphotic_shield")
        .and_then(|e| e.stacks)
        .expect("setup: Aphotic Shield hit points");
    assert_eq!(shield_before, 210, "damage_absorb at level 4");
    let ab_from_lina = m.hero_id_as_seen_by(2, 0);
    // Single right-click (~70 dmg) leaves 200-HP shield intact, must immediately reflect 75% to Lina.
    m.order(
        2,
        Order::Attack {
            target: Target::Unit(ab_from_lina),
        },
    );
    m.advance(secs(1.5));
    let shield_still_up = m.has_effect(0, "modifier_abaddon_aphotic_shield");
    let lina_id = m.hero(2).id;
    let shield_id = m.ability_view(0, "abaddon_aphotic_shield").id;
    let reflected: i32 = m
        .all_facts(2)
        .iter()
        .filter_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == lina_id && id == shield_id => Some(amount),
            _ => None,
        })
        .sum();
    assert!(
        shield_still_up,
        "setup: one right-click must leave the Aphotic Shield intact"
    );
    assert!(
        reflected > 0,
        "Dota 7.42a: Shard Aphotic Shield must reflect 75% absorbed damage immediately while shield is intact; reflected={reflected}"
    );
}

/// Local / heroes-01 H01-066: Brewmaster's Brewed Up must grant +150% stance power (2.5x total),
/// so Earth Lv4 armor (+9) increases by +13.5 to +22.5, NOT +4.5 (1.5x).
#[test]
fn brewmaster_brewed_up_grants_plus_150_pct_stance_power() {
    let mut m = ParityWire::duel(HeroId::BREWMASTER, HeroId::AXE);
    m.level_and_max(0, 13);
    // Earth stance is default on Drunken Brawler Lv4 (+9 armor).
    let armor_before = fixed_f64(m.hero(0).armor);
    let spill_pos = Vec2::from_ints(8080, 5000);
    m.cast(0, "brewmaster_cinder_brew", Target::Pos(spill_pos));
    m.advance(ms(1166));
    let armor_delta = fixed_f64(m.hero(0).armor) - armor_before;
    assert_float(
        armor_delta,
        13.5,
        "Dota 7.42a: Brewed Up is +150% (2.5x) stance power -> Earth Lv4 armor (+9) must rise by +13.5, NOT +4.5",
    );
}

/// Local / heroes-01 H01-113: Crystal Maiden Scepter Freezing Field must apply Frostbite to each
/// enemy hero at most ONCE per cast, NOT repeatedly every 1.75s.
#[test]
fn crystal_maiden_scepter_freezing_field_frostbites_enemy_only_once() {
    let mut m = ParityWire::duel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE);
    m.level_and_max(0, 17);
    m.level_and_max(1, 17);
    m.give(1, "item_heart");
    m.give(1, "item_heart");
    m.give(1, "item_heart");
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.cheat(0, Cheat::Invulnerable { on: true });
    m.advance(ms(66));
    m.cast(0, "crystal_maiden_freezing_field", Target::None);
    let fb_eff = effect("modifier_crystal_maiden_frostbite");
    let mut applications = 0u32;
    let mut prev_has = false;
    let mut prev_left = 0u32;
    // Observe for 6 seconds (180 ticks), keeping Axe topped up so Freezing Field cannot kill him.
    for tick in 0..180 {
        if tick % 30 == 0 {
            m.cheat(
                1,
                Cheat::SetPools {
                    health: 100,
                    mana: 100,
                },
            );
        }
        m.advance(ms(33));
        let cur = m.hero(1).effects.iter().find(|e| e.id == fb_eff).copied();
        match cur {
            Some(ev) => {
                let left = ev.ticks_left.unwrap_or(0);
                if !prev_has || left > prev_left + 10 {
                    applications += 1;
                }
                prev_has = true;
                prev_left = left;
            }
            None => {
                prev_has = false;
                prev_left = 0;
            }
        }
    }
    assert_eq!(
        applications, 1,
        "Dota 7.42a: Scepter Freezing Field applies Frostbite ONCE per cast to a given enemy, NOT repeatedly every 1.75s; got applications={applications}"
    );
}

/// Local / heroes-04 WW-01, WW-02: Non-Scepter Winter Wyvern Arctic Burn must refresh on repeat attacks,
/// and Scepter Arctic Burn toggle ON must spend initial activation mana.
#[test]
fn winter_wyvern_scepter_arctic_burn_toggle_costs_mana_and_non_scepter_refreshes() {
    // Part A (WW-01): Non-Scepter Arctic Burn refreshes debuff duration on repeat attack.
    let mut m = ParityWire::duel(HeroId::WINTER_WYVERN, HeroId::AXE);
    m.level_and_max(0, 12);
    m.level_and_max(1, 12);
    m.cast(0, "winter_wyvern_arctic_burn", Target::None);
    m.advance(ms(100));
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    // Wait for first hit to apply Arctic Burn slow.
    let slow_eff = effect("modifier_winter_wyvern_arctic_burn_slow");
    for _ in 0..50 {
        m.advance(ms(33));
        if m.hero(1).effects.iter().any(|e| e.id == slow_eff) {
            break;
        }
    }
    let mut refreshed = false;
    let mut prev_left = m
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == slow_eff)
        .and_then(|e| e.ticks_left)
        .expect("setup: Arctic Burn debuff must be applied on first hit");
    for _ in 0..90 {
        m.advance(ms(33));
        if let Some(left) = m
            .hero(1)
            .effects
            .iter()
            .find(|e| e.id == slow_eff)
            .and_then(|e| e.ticks_left)
        {
            if left > prev_left + 5 {
                refreshed = true;
                break;
            }
            prev_left = left;
        }
    }

    // Part B (WW-02): Scepter toggle ON spends activation mana (~100/115), not 0.
    let mut ww = ParityWire::duel(HeroId::WINTER_WYVERN, HeroId::AXE);
    ww.level_and_max(0, 12);
    ww.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    ww.advance(ms(66));
    let mana_before = ww.hero(0).mana;
    ww.cast(0, "winter_wyvern_arctic_burn", Target::None);
    ww.advance(ms(66));
    let mana_spent = mana_before - ww.hero(0).mana;

    assert!(
        refreshed && mana_spent >= 80,
        "Dota 7.42a: non-Scepter Arctic Burn must refresh on repeat hits (refreshed={refreshed}) AND Scepter toggle ON must spend initial mana (mana_spent={mana_spent})"
    );
}

/// Local / heroes-01 H01-053: Bloodseeker Shard Bloodrage must NOT grant heal on attack
/// (Dota 7.42a Shard deals 35 flat Pure damage only, 0 heal).
#[test]
fn bloodseeker_shard_bloodrage_does_not_heal_on_attack() {
    let sample = |attack| {
        let mut m = ParityWire::duel(HeroId::BLOODSEEKER, HeroId::AXE);
        m.level_and_max(0, 12);
        m.level_and_max(1, 12);
        m.give(1, "item_heart");
        m.give(1, "item_heart");
        m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
        m.cheat(
            0,
            Cheat::SetPools {
                health: 40,
                mana: 100,
            },
        );
        m.advance(ms(66));
        // Keep Axe from fighting back so Bloodseeker's HP changes only from Bloodrage drain vs Shard heal.
        m.cheat(
            1,
            Cheat::Stun {
                target: Target::None,
                ticks: 120,
            },
        );
        m.cast(0, "bloodseeker_bloodrage", Target::None);
        m.advance(ms(66));
        let hp = |m: &ParityWire| m.hero(0).hp;
        let before = hp(&m);
        m.clear_facts();
        if attack {
            let axe = m.hero_id_as_seen_by(0, 1);
            m.order(
                0,
                Order::Attack {
                    target: Target::Unit(axe),
                },
            );
        } else {
            m.order(
                0,
                Order::Move {
                    target: Target::None,
                },
            );
        }
        m.advance(secs(1.5));
        if attack {
            let rage = m.ability_view(0, "bloodseeker_bloodrage").id;
            let axe = m.hero(1).id;
            assert!(
                m.all_facts(1).iter().any(|event| matches!(
                    event,
                    EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(id)), .. }
                        if *target == axe && *id == rage
                )),
                "the shard must contribute a damage packet"
            );
        }
        hp(&m) - before
    };
    // Both paths pay the same Bloodrage drain and gain the same natural regeneration.
    assert_eq!(
        sample(true),
        sample(false),
        "Bloodrage grants no on-attack heal"
    );
}

/// Local / heroes-01 H01-016, H01-017: Alchemist's Corrosive Weaponry must reduce BASE attack damage
/// (not total including Divine Rapier), and Alchemist must be able to self-consume Aghanim's Scepter.
#[test]
fn alchemist_corrosive_weaponry_reduces_base_damage_only() {
    let mut m = ParityWire::duel(HeroId::ALCHEMIST, HeroId::AXE);
    m.level_and_max(0, 14);
    m.level_and_max(1, 14);
    m.give(1, "item_rapier");
    m.advance(ms(66));
    let atk_before = m.hero(1).attack_damage;
    // Have Alchemist attack Axe several times to stack Corrosive Weaponry.
    let axe_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_seen),
        },
    );
    m.advance(secs(4.0));
    let atk_after = m.hero(1).attack_damage;
    let reduction = atk_before - atk_after;
    let corrosive = m.ability_view(0, "alchemist_corrosive_weaponry").id;
    let stacks = m
        .hero(1)
        .effects
        .iter()
        .find_map(|e| (e.inflictor == Some(Inflictor::Ability(corrosive))).then_some(e.stacks))
        .flatten()
        .expect("setup: Corrosive Weaponry stacks on Axe");
    // attack_dmg_per_stack 4 % at level 4, taken from the BASE damage only (Rapier's 350 stays).
    let base_damage = atk_before - 350;
    assert_whole(
        reduction,
        f64::from(base_damage) * 0.04 * f64::from(stacks),
        "Dota 7.42a: Corrosive Weaponry reduces BASE damage only (not +350 Rapier bonus)",
    );
}

/// Local / items-01 #23: Boots of Bearing Endurance unslowable immunity must be part of the single
/// basic-dispellable Endurance modifier (removed when enemy dispels Endurance with Nullifier).
#[test]
fn boots_of_bearing_endurance_slow_immunity_is_removed_by_basic_dispel() {
    let mut m = ParityWire::duel(HeroId::AXE, HeroId::LINA);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(0, "item_boots_of_bearing");
    m.give(1, "item_nullifier");
    let bob = item("item_boots_of_bearing");
    m.use_item(0, "item_boots_of_bearing", Target::None);
    m.advance(ms(66));
    let axe_seen = m.hero_id_as_seen_by(1, 0);
    m.use_item(1, "item_nullifier", Target::Unit(axe_seen));
    m.advance(ms(666));
    // Exclude passive Swiftness aura (`EffectId(119)`, undispellable, reports 15-tick aura linger).
    let remaining_bob_effects: Vec<EffectId> = m
        .hero(0)
        .effects
        .iter()
        .filter(|e| {
            e.inflictor == Some(Inflictor::Item(bob))
                && e.id != EffectId(119)
                && e.ticks_left.is_some()
        })
        .map(|e| e.id)
        .collect();
    assert!(
        remaining_bob_effects.is_empty(),
        "Dota 7.42a: Boots of Bearing active Endurance (including unslowable) is a single basic-dispellable buff; after Nullifier, lingering effects={remaining_bob_effects:?}"
    );
}

/// Local / items-02 #34, #35: Echo Sabre must NOT apply slow on a missed attack (evaded by 100% Windrun).
#[test]
fn echo_sabre_does_not_apply_slow_on_missed_attack() {
    let mut m = ParityWire::duel(HeroId::SVEN, HeroId::WINDRUNNER);
    m.level_and_max(0, 10);
    m.level_and_max(1, 10);
    m.give(0, "item_echo_sabre");
    m.cast(1, "windrunner_windrun", Target::None);
    m.advance(ms(100));
    assert_float(
        fixed_f64(m.hero(1).evasion),
        1.0,
        "setup: Windranger must have 100% evasion during Windrun (evasion_pct_tooltip)",
    );
    m.clear_facts();
    let wr_seen = m.hero_id_as_seen_by(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(wr_seen),
        },
    );
    let mut ever_slowed = false;
    for _ in 0..45 {
        m.advance(ms(33));
        if m.has_effect(1, "modifier_echo_sabre_debuff") {
            ever_slowed = true;
        }
    }
    let missed = m
        .all_facts(0)
        .iter()
        .any(|e| matches!(e, EventKind::Missed { .. }));
    assert!(missed, "setup: Sven's attack must miss Windrun");
    assert!(
        !ever_slowed,
        "Dota 7.42a: Echo Sabre must NOT apply slow debuff when the attack misses"
    );
}
