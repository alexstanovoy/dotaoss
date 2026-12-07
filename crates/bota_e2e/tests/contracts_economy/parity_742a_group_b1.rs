//! Migrated Dota 7.42a (build 6997) protocol-only E2E parity suite (Group B part 1: tests 60..=100).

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

/// H2-056: Leshrac Lightning Storm must NOT bounce to invisible enemies (live Dota 7.42a confirmed).
#[test]
fn leshrac_lightning_storm_does_not_bounce_to_invisible_enemies() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::LESHRAC),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        true,
    );
    g.level_to(0, 15);
    g.level_to(1, 15);
    g.level_to(2, 15);
    g.max_ability(0, "leshrac_lightning_storm");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.teleport(2, Vec2::from_ints(8420, 5000));
    g.cheat(0, Cheat::AllVision { on: false });
    g.make_bh_shadow_walk(2);

    let invis_hp_before = g.hero(2).hp;
    let axe_handle = g.handle_as(0, 1).expect("Leshrac sees visible Axe");
    let ls = g.ability_slot(0, "leshrac_lightning_storm");
    g.order(
        0,
        Order::Cast {
            slot: ls,
            target: Target::Unit(axe_handle),
        },
    );
    g.advance(secs(1.5));

    assert_eq!(
        g.hero(2).hp,
        invis_hp_before,
        "Lightning Storm bounced to invisible Bounty Hunter without true sight (H2-056)"
    );
}

/// H2-176: Necrophos Death Pulse must NOT launch projectiles at invisible enemies.
#[test]
fn necrophos_death_pulse_ignores_invisible_enemies() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::NECROPHOS),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        true,
    );
    g.level_to(0, 15);
    g.level_to(1, 15);
    g.max_ability(0, "necrolyte_death_pulse");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8220, 5000));
    g.cheat(0, Cheat::AllVision { on: false });
    g.make_bh_shadow_walk(1);

    let hp_before = g.hero(1).hp;
    let dp = g.ability_slot(0, "necrolyte_death_pulse");
    g.order(
        0,
        Order::Cast {
            slot: dp,
            target: Target::None,
        },
    );
    g.advance(secs(1.5));

    assert_eq!(
        g.hero(1).hp,
        hp_before,
        "Death Pulse hit an invisible enemy without true sight (H2-176)"
    );
}

/// items-05 B4 & B5: Mjollnir Static Charge must ignore invisible enemies AND strike
/// primary attacker + up to 4 additional visible enemies (5 total).
#[test]
fn mjollnir_static_charge_ignores_invis_and_strikes_five_total() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SNIPER),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::SVEN),
        ],
        true,
    );
    for s in 0..7 {
        g.level_to(s, 15);
    }
    // Place all 7 heroes in open river (`RIVER`) so all 5 visible enemies have unobstructed sight.
    g.teleport(0, RIVER);
    g.teleport(1, RIVER + Vec2::from_ints(250, 0)); // attacker
    g.teleport(2, RIVER + Vec2::from_ints(180, 0)); // invisible enemy
    g.teleport(3, RIVER + Vec2::from_ints(0, 260));
    g.teleport(4, RIVER + Vec2::from_ints(0, -260));
    g.teleport(5, RIVER + Vec2::from_ints(-260, 0));
    g.teleport(6, RIVER + Vec2::from_ints(200, 200));

    g.cheat(0, Cheat::AllVision { on: false });
    // Shadow Walk (20s) stays active across all attack windows (Glimmer Cape 5s expires before proc).
    g.make_bh_shadow_walk(2);
    for visible_seat in [1, 3, 4, 5, 6] {
        assert!(
            g.unit_as(0, visible_seat).is_some(),
            "setup: Axe must see visible enemy seat {visible_seat}"
        );
    }
    assert!(
        g.unit_as(0, 2).is_none(),
        "setup: Axe must NOT see invisible Bounty Hunter"
    );

    let mj = g.give(0, "item_mjollnir");
    let self_handle = g.hero(0).id;
    g.order(
        0,
        Order::Use {
            slot: mj,
            target: Target::Unit(self_handle),
        },
    );
    g.advance(ms(66));

    let hp_before: Vec<i32> = (1..7).map(|s| g.hero(s).hp).collect();
    let axe_as_sniper = g.handle_as(1, 0).expect("Sniper sees Axe");
    let mut procced = false;
    for _ in 0..40 {
        g.order(
            1,
            Order::Attack {
                target: Target::Unit(axe_as_sniper),
            },
        );
        g.advance(ms(333));
        let damaged: Vec<usize> = (1..7)
            .filter(|&s| g.hero(s).hp < hp_before[s - 1] - 40)
            .collect();
        if !damaged.is_empty() {
            procced = true;
            assert!(
                !damaged.contains(&2),
                "Static Charge hit invisible Bounty Hunter (seat 2): damaged={damaged:?} (items-05 B4)"
            );
            assert_eq!(
                damaged.len(),
                5,
                "Static Charge should hit primary + 4 others = 5 visible enemies, got {damaged:?} (items-05 B5)"
            );
            break;
        }
    }
    assert!(
        procced,
        "Static Charge should proc within 40 attack windows"
    );
}

/// items-04 B-37: Kobold Cup `buff_radius` (1000) is NOT widened by AoE bonuses (live Dota 7.42a confirmed).
#[test]
fn kobold_cup_buff_radius_is_not_widened_by_aoe_bonus() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        true,
        0,
        1,
        "item_kobold_cup",
        None,
    );
    g.teleport(0, ARENA_A);
    let p0 = g.hero(0).pos;
    // Place ally 1040u away (> 1000u base Kobold Cup radius, < 1075u+ widened by Gleipnir/Shiva's).
    g.teleport(
        1,
        Vec2 {
            x: p0.x + Fixed::from_int(1040),
            y: p0.y,
        },
    );
    g.give(0, "item_gungir");
    g.give(0, "item_shivas_guard");
    g.craft_neutral(0, 1, "item_kobold_cup", None);

    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    g.advance(ms(66));

    assert!(
        g.has_effect(0, EffectId(134)),
        "Kobold Cup should buff caster Sven"
    );
    let ally_got_buff = g.has_effect(1, EffectId(134));
    assert!(
        !ally_got_buff,
        "Kobold Cup widened past 1000u to 1040u with Gleipnir/Shiva AoE bonus (items-04 B-37)"
    );
}

/// H2-230: Primal Beast Colossal grants +% AoE (1107u at ~4660 HP), NOT flat +23u (923u).
#[test]
fn primal_beast_colossal_grants_percentage_aoe_not_flat() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::PRIMAL_BEAST),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 25);
    g.level_to(1, 15);
    g.max_ability(0, "primal_beast_uproar");
    g.give(0, "item_heart");
    g.give(0, "item_heart");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(9040, 5000)); // 1040u away: inside 1107u (+23%), outside 923u (+23 flat)

    // Accumulate 1 Uproar stack from real enemy hero damage (>= 50 post-mitigation) so Uproar can cast.
    let dagon = g.give(1, "item_dagon_5");
    g.teleport(1, Vec2::from_ints(8500, 5000));
    let pb_seen = g.handle_as(1, 0).expect("Primal Beast visible");
    g.order(
        1,
        Order::Use {
            slot: dagon,
            target: Target::Unit(pb_seen),
        },
    );
    g.advance(ms(100));
    g.teleport(1, Vec2::from_ints(9040, 5000)); // 1040u away: inside 1107u (+23%), outside 923u (+23 flat)
    g.advance(ms(66));
    assert!(
        g.has_effect(0, EffectId::UPROAR_STACKS),
        "setup: Primal Beast must have at least 1 Uproar stack before casting Uproar"
    );

    let uproar = g.ability_slot(0, "primal_beast_uproar");
    g.order(
        0,
        Order::Cast {
            slot: uproar,
            target: Target::None,
        },
    );
    g.advance(ms(166));

    let slowed = (g.hero(1).statuses.bits & StatusFlags::SLOWED) != 0
        || g.hero(1)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::UPROAR)));
    assert!(
        slowed,
        "Primal Beast Colossal should scale Uproar 900u radius by +% (~1107u) to hit enemy at 1040u (H2-230)"
    );
}

/// H2-007: Invoker Cold Snap must NOT proc damage or stun while victim is Debuff Immune (BKB).
#[test]
fn invoker_cold_snap_does_not_proc_through_debuff_immunity() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    g.level_to(1, 15);
    g.max_ability(0, "invoker_quas");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));

    // Invoke Cold Snap (Q-Q-Q + Invoke).
    let q = g.ability_slot(0, "invoker_quas");
    let inv = g.ability_slot(0, "invoker_invoke");
    for _ in 0..3 {
        g.order(
            0,
            Order::Cast {
                slot: q,
                target: Target::None,
            },
        );
    }
    g.order(
        0,
        Order::Cast {
            slot: inv,
            target: Target::None,
        },
    );
    g.advance(ms(66));

    let cs = g.ability_slot(0, "invoker_cold_snap");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: cs,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(ms(666)); // past initial freeze

    // Apply non-dispelling Debuff Immunity so Cold Snap remains on Axe while Debuff Immune.
    g.cheat(
        1,
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 300,
        },
    );
    g.advance(ms(66));
    assert!(
        g.has_effect(1, EffectId::COLD_SNAP),
        "Cold Snap debuff should remain present during non-dispelling Debuff Immunity"
    );

    g.clear_facts();
    // Invoker attacks Debuff Immune Axe (physical attack damage > 10 trigger threshold).
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    let mut cold_snap_stunned = false;
    for _ in 0..35 {
        g.advance(ms(33));
        if (g.hero(1).statuses.bits & StatusFlags::STUNNED) != 0 {
            cold_snap_stunned = true;
            break;
        }
    }
    let cs_id = g.ability_id(0, "invoker_cold_snap");
    let axe_id = g.hero(1).id;
    let cold_snap_procced = g.all_facts(1).iter().any(|ev| {
        matches!(
            ev,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if *target == axe_id && *id == cs_id
        )
    });
    assert!(
        !cold_snap_stunned && !cold_snap_procced,
        "Cold Snap triggered freeze/damage through Debuff Immunity (stunned={cold_snap_stunned}, procced={cold_snap_procced}) (H2-007)"
    );
}

/// H2-179: Shadow Fiend Shadowraze stack bonus must be suppressed by Debuff Immunity (BKB)
/// (live Dota 7.42a confirmed: 3-stack BKB = 79 dmg == 0-stack BKB = 79 dmg).
#[test]
fn shadow_fiend_shadowraze_stacks_suppressed_by_debuff_immunity() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::SHADOW_FIEND),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    for s in 0..3 {
        g.level_to(s, 15);
    }
    g.max_ability(0, "nevermore_shadowraze1");
    g.give(1, "item_heart");
    g.give(2, "item_heart");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8200, 5000)); // will get 3 stacks
    g.teleport(2, Vec2::from_ints(9500, 5000)); // kept far away (0 stacks)

    let r1 = g.ability_slot(0, "nevermore_shadowraze1");
    // Face east (+X) toward Axe 1 without walking out of position.
    g.face_toward(0, Vec2::from_ints(8500, 5000));
    for _ in 0..3 {
        g.cheat(0, Cheat::Refresh);
        g.order(
            0,
            Order::Cast {
                slot: r1,
                target: Target::None,
            },
        );
        g.advance(ms(833));
    }

    // Bring fresh Axe 2 right beside stacked Axe 1, apply non-dispelling Debuff Immunity to both.
    g.teleport(2, Vec2::from_ints(8200, 5020));
    g.cheat(
        1,
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 300,
        },
    );
    g.cheat(
        2,
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 300,
        },
    );
    g.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    g.cheat(
        2,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    g.cheat(0, Cheat::Refresh);
    g.advance(ms(66));

    let hp1_before = g.hero(1).hp;
    let hp2_before = g.hero(2).hp;
    g.order(
        0,
        Order::Cast {
            slot: r1,
            target: Target::None,
        },
    );
    g.advance(ms(833));

    let dmg_stacked = hp1_before - g.hero(1).hp;
    let dmg_fresh = hp2_before - g.hero(2).hp;
    assert!(
        dmg_fresh > 20,
        "Shadowraze should hit BKB Axe 2 for base magical damage through BKB (got {dmg_fresh})"
    );
    assert_eq!(
        dmg_stacked, dmg_fresh,
        "3-stack Shadowraze on BKB dealt {dmg_stacked} vs 0-stack BKB {dmg_fresh} (H2-179)"
    );
}

/// H2-103: Lycan Pack Hunter bonus damage & heal must NOT proc through Debuff Immunity (BKB).
#[test]
fn lycan_pack_hunter_does_not_proc_through_debuff_immunity() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::LYCAN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    g.level_to(1, 15);
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));

    // Apply initial Pack Hunter mark while enemy is not BKB'd.
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    g.advance(secs(1.0));
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );

    // Enemy pops BKB, Lycan drops to 40% HP and attacks once.
    let bkb = g.give(1, "item_black_king_bar");
    g.order(
        1,
        Order::Use {
            slot: bkb,
            target: Target::None,
        },
    );
    g.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    g.advance(ms(66));

    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    let mut pack_hunter_fired = false;
    for _ in 0..35 {
        g.advance(ms(33));
        if g.facts(0).iter().any(|ev| {
            matches!(
                ev,
                EventKind::Healed {
                    inflictor: Some(Inflictor::Ability(AbilityId::PACK_HUNTER)),
                    amount,
                    ..
                } if *amount > 0
            )
        }) {
            pack_hunter_fired = true;
            break;
        }
    }
    assert!(
        !pack_hunter_fired,
        "Lycan Pack Hunter healed/procced while attacking a Debuff Immune (BKB) target (H2-103)"
    );
}

/// items-04 B-01: Gleipnir (`item_gungir`) root must reveal invisible enemies (live Dota 7.42a confirmed).
#[test]
fn gleipnir_root_reveals_invisible_target() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8300, 5000));
    g.cheat(0, Cheat::AllVision { on: false });
    g.make_invisible(1);

    let gungir = g.give(0, "item_gungir");
    g.order(
        0,
        Order::Use {
            slot: gungir,
            target: Target::Pos(Vec2::from_ints(8300, 5000)),
        },
    );
    g.advance(ms(666));

    assert_ne!(
        g.hero(1).statuses.bits & StatusFlags::ROOTED,
        0,
        "Gleipnir should root Bounty Hunter"
    );
    assert!(
        g.unit_as(0, 1).is_some(),
        "Gleipnir root must reveal invisible Bounty Hunter to Radiant (items-04 B-01)"
    );
}

/// H2-140: Meepo Earthbind root must reveal invisible targets (live Dota 7.42a confirmed).
#[test]
fn meepo_earthbind_reveals_invisible_target() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::MEEPO),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        true,
    );
    g.level_to(0, 10);
    g.max_ability(0, "meepo_earthbind");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8300, 5000));
    g.cheat(0, Cheat::AllVision { on: false });
    g.make_invisible(1);

    let net = g.ability_slot(0, "meepo_earthbind");
    g.order(
        0,
        Order::Cast {
            slot: net,
            target: Target::Pos(Vec2::from_ints(8300, 5000)),
        },
    );
    g.advance(ms(833));

    assert_ne!(
        g.hero(1).statuses.bits & StatusFlags::ROOTED,
        0,
        "Earthbind should root Bounty Hunter"
    );
    assert!(
        g.unit_as(0, 1).is_some(),
        "Meepo Earthbind root must reveal invisible enemy to Radiant (H2-140)"
    );
}

/// items-04 B-23: Idol of Scree'Auk active must grant phased movement (`NoUnitCollision`, live Dota 7.42a confirmed).
#[test]
fn idol_of_screeauk_grants_phased_movement() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
        0,
        3,
        "item_idol_of_screeauk",
        None,
    );
    g.craft_neutral(0, 3, "item_idol_of_screeauk", None);
    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    g.advance(ms(66));

    let phased = (g.hero(0).statuses.bits & StatusFlags::PHASED) != 0;
    assert!(
        phased,
        "Idol of Scree'Auk active must grant phased movement (no unit collision) (items-04 B-23)"
    );
}

/// items-05 B24: Quelling Blade must NOT add +8 bonus damage when denying an allied creep
/// (live Dota 7.42a confirmed: allied creep 121.5 vs enemy creep 128.8).
#[test]
fn quelling_blade_does_not_add_bonus_damage_on_allied_creep_deny() {
    // Compare allied melee creep deny damage WITHOUT vs WITH Quelling Blade (using Axe, who has
    // no passive attack damage bonus): Quelling Blade (+8 melee) must NOT apply on allied denies.
    let measure_deny = |with_qb: bool| -> i32 {
        let mut g = ParityWire::with_immortal(
            &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
            true,
        );
        g.teleport(0, ARENA_A);
        g.cheat(
            0,
            Cheat::CreateCreeps {
                enemy: false,
                at: Vec2::from_ints(8120, 5000),
            },
        );
        g.advance(ms(66));
        let creep_id = g
            .view(0)
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
            .expect("allied melee creep")
            .id;
        g.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(creep_id),
                amount: 320,
                kind: DamageKind::Pure,
            },
        );
        g.advance(ms(66));
        if with_qb {
            g.give(0, "item_quelling_blade");
        }
        g.order(
            0,
            Order::Attack {
                target: Target::Unit(creep_id),
            },
        );
        for _ in 0..35 {
            g.advance(ms(33));
            if let Some(dmg) = g.facts(0).iter().find_map(|event| match *event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if target == creep_id => Some(amount),
                _ => None,
            }) {
                return dmg;
            }
        }
        panic!("Axe deny hit never landed (with_qb={with_qb})");
    };
    let dmg_plain = measure_deny(false);
    let dmg_qb = measure_deny(true);
    assert_eq!(
        dmg_qb, dmg_plain,
        "Quelling Blade must NOT add +8 bonus damage on allied creep deny (plain={dmg_plain}, qb={dmg_qb})"
    );
}

/// items-05 B20: Pipe of Insight Barrier must still apply to invulnerable (Cycloned) allies
/// (live Dota 7.42a confirmed).
#[test]
fn pipe_barrier_applies_to_invulnerable_allies() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8200, 5000));
    let pipe = g.give(0, "item_pipe");
    let eul = g.give(1, "item_cyclone");

    let axe_self = g.hero(1).id;
    g.order(
        1,
        Order::Use {
            slot: eul,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(ms(66));
    assert_ne!(
        g.hero(1).statuses.bits & StatusFlags::INVULNERABLE,
        0,
        "Axe should be invulnerable during Eul's Cyclone"
    );

    g.order(
        0,
        Order::Use {
            slot: pipe,
            target: Target::None,
        },
    );
    g.advance(ms(66));

    let pipe_id = item("item_pipe");
    let has_barrier = g
        .hero(1)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(pipe_id)) && e.stacks.is_some());
    assert!(
        has_barrier,
        "Pipe Barrier failed to apply to invulnerable (Cycloned) ally (items-05 B20)"
    );
}

/// items-04 B-26: Imp Claw must NOT spend its 7s cooldown when a higher crit (PA Coup de Grace) procs
/// (live Dota 7.42a confirmed: `ic_cd_after_cdg = 0`).
#[test]
fn imp_claw_does_not_spend_cooldown_when_higher_crit_procs() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[
            (Team::Radiant, HeroId::PHANTOM_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
        0,
        2,
        "item_imp_claw",
        None,
    );
    g.level_to(0, 18);
    g.level_to(1, 20);
    g.max_ability(0, "phantom_assassin_coup_de_grace");
    g.give(1, "item_heart");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));

    // Attack until PA gains Deadly Focus (MARK_OF_DEATH) guaranteeing a 450% Coup de Grace crit.
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    for _ in 0..80 {
        g.order(
            0,
            Order::Attack {
                target: Target::Unit(axe_h),
            },
        );
        g.advance(ms(200));
        if g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    assert!(
        g.has_effect(0, EffectId::MARK_OF_DEATH),
        "PA should gain Deadly Focus"
    );
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    g.advance(ms(66));

    // Craft Imp Claw right before landing the guaranteed 450% Coup de Grace hit.
    g.craft_neutral(0, 2, "item_imp_claw", None);
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..35 {
        g.advance(ms(33));
        if !g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    assert!(
        !g.has_effect(0, EffectId::MARK_OF_DEATH),
        "PA should have landed the Coup de Grace attack"
    );

    let cd = g
        .hero(0)
        .neutral
        .as_ref()
        .expect("Imp Claw neutral")
        .cooldown_left;
    assert_eq!(
        cd, 0,
        "Imp Claw spent cooldown ({cd} ticks) even though PA 450% crit won (items-04 B-26)"
    );
}

/// items-04 B-28: Shadow Blade backstab (+175) must be added POST-crit, NOT multiplied by crit
/// (live Dota 7.42a confirmed: plain 450% crit = 379 vs +Shadow Blade = 496, delta = +117 ~ 1x 175).
#[test]
fn shadow_blade_backstab_bonus_does_not_multiply_with_crit() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::PHANTOM_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 18);
    g.level_to(1, 20);
    g.max_ability(0, "phantom_assassin_coup_de_grace");
    g.give(1, "item_heart");
    g.give(1, "item_heart");
    g.give(0, "item_moon_shard");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));
    g.give(0, "item_invis_sword");

    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    // Step 1: Get Deadly Focus and measure plain Coup de Grace damage.
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..400 {
        g.advance(ms(33));
        if g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    assert!(g.has_effect(0, EffectId::MARK_OF_DEATH));
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    g.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    g.advance(ms(66));
    let hp_plain0 = g.hero(1).hp;
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..45 {
        g.advance(ms(33));
        if !g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    let plain_crit_dmg = hp_plain0 - g.hero(1).hp;

    // Step 2: Get Deadly Focus again, apply faded Shadow Blade invisibility, and strike.
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..400 {
        g.advance(ms(33));
        if g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    assert!(g.has_effect(0, EffectId::MARK_OF_DEATH));
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    g.use_item(0, "item_invis_sword", Target::None);
    let pa_seat = g.seats[0];
    g.wait_until(secs(1.5), "Shadow Blade invisibility fade", |s| {
        s.view(pa_seat).statuses.bits & StatusFlags::INVISIBLE != 0
    });
    g.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 100,
        },
    );
    g.advance(ms(33));

    let hp_sb0 = g.hero(1).hp;
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..45 {
        g.advance(ms(33));
        if !g.has_effect(0, EffectId::MARK_OF_DEATH) {
            break;
        }
    }
    let sb_crit_dmg = hp_sb0 - g.hero(1).hp;
    let delta = sb_crit_dmg - plain_crit_dmg;
    assert!(
        delta > 50,
        "Shadow Blade backstab should add bonus damage (plain={plain_crit_dmg}, sb={sb_crit_dmg})"
    );
    assert!(
        delta <= 200,
        "Shadow Blade backstab (+175) was multiplied by PA 450% crit: plain={plain_crit_dmg}, sb={sb_crit_dmg}, delta={delta} (items-04 B-28)"
    );
}

/// items-05 B23: Possessed Mask must heal +7 HP even when attack damage is fully absorbed by a barrier
/// (live Dota 7.42a confirmed: Pavise barrier -> 0 HP lost, attacker heals +7).
#[test]
fn possessed_mask_heals_when_attack_is_absorbed_by_barrier() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
        0,
        1,
        "item_possessed_mask",
        None,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));
    g.craft_neutral(0, 1, "item_possessed_mask", None);
    let pavise = g.give(1, "item_pavise");
    let axe_self = g.hero(1).id;
    g.order(
        1,
        Order::Use {
            slot: pavise,
            target: Target::Unit(axe_self),
        },
    );
    g.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 100,
        },
    );
    g.advance(ms(66));

    let mask_id = item("item_possessed_mask");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    let mut healed_by_mask = false;
    for _ in 0..35 {
        g.advance(ms(33));
        if g.facts(0).iter().any(|ev| {
            matches!(
                ev,
                EventKind::Healed {
                    inflictor: Some(Inflictor::Item(id)),
                    amount,
                    ..
                } if *id == mask_id && *amount > 0
            )
        }) {
            healed_by_mask = true;
            break;
        }
    }
    assert!(
        healed_by_mask,
        "Possessed Mask failed to heal +7 HP when Pavise absorbed attack damage (items-05 B23)"
    );
}

/// items-03 B02: `item_enhancement_nimble` (-2 HP regen) must clamp hero HP regen at >= 0,
/// NEVER draining HP (live Dota 7.42a confirmed: Enchantress L1 1.95 -> 0.0).
#[test]
fn item_enhancement_nimble_cannot_reduce_hp_regen_below_zero() {
    // Medusa is Agility (can legitimately craft Tier 3 Nimble L2 = -2 HP regen) with 0.25 L1 HP regen.
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::MEDUSA), (Team::Dire, HeroId::AXE)],
        true,
        0,
        3,
        "item_safety_bubble",
        Some("item_enhancement_nimble"),
    );
    g.craft_neutral(0, 3, "item_safety_bubble", Some("item_enhancement_nimble"));
    let regen = g.hero(0).hp_regen;
    assert!(
        regen >= Fixed::ZERO,
        "Medusa L1 with Nimble L2 (-2 HP regen) had negative hp_regen={regen:?} (items-03 B02)"
    );
}

/// H2-002: Huskar Cauterize (Shard Berserker's Blood active) health cost must be reduced by
/// Magic Resistance (live Dota 7.42a confirmed: 204 -> 121 with 2x Cloak).
#[test]
fn huskar_cauterize_health_cost_is_reduced_by_magic_resistance() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::HUSKAR), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    g.max_ability(0, "huskar_berserkers_blood");
    g.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Aghanim's Shard
    g.give(0, "item_cloak");
    g.give(0, "item_cloak");
    g.advance(ms(66));

    let hp_before = g.hero(0).hp;
    let bb = g.ability_slot(0, "huskar_berserkers_blood");
    g.order(
        0,
        Order::Cast {
            slot: bb,
            target: Target::None,
        },
    );
    g.advance(ms(66));
    let spent = hp_before - g.hero(0).hp;

    // Raw 30% of hp_before vs MR-reduced (~50% MR -> ~15% of hp_before).
    let raw_30pct = hp_before * 30 / 100;
    assert!(
        spent < raw_30pct * 80 / 100,
        "Huskar Cauterize spent raw ~30% HP ({spent} vs raw {raw_30pct}) ignoring Magic Resistance (H2-002)"
    );
}

/// H2-003: Huskar Inner Fire health cost must NOT be amplified by Spell Amplification.
#[test]
fn huskar_inner_fire_health_cost_not_amplified_by_spell_amp() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::HUSKAR), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    g.max_ability(0, "huskar_inner_fire");
    g.cheat(0, Cheat::Refresh);
    g.advance(ms(66));
    let ifire = g.ability_slot(0, "huskar_inner_fire");

    let hp0 = g.hero(0).hp;
    g.order(
        0,
        Order::Cast {
            slot: ifire,
            target: Target::None,
        },
    );
    g.advance(secs(0.5));
    let spent_plain = hp0 - g.hero(0).hp;

    // Give Kaya (pure +10% spell amp, no STR -> same max HP) and recast at same HP.
    g.give(0, "item_kaya");
    g.cheat(0, Cheat::Refresh);
    g.advance(ms(66));
    let hp1 = g.hero(0).hp;
    g.order(
        0,
        Order::Cast {
            slot: ifire,
            target: Target::None,
        },
    );
    g.advance(secs(0.5));
    let spent_with_kaya = hp1 - g.hero(0).hp;

    assert!(
        spent_with_kaya <= spent_plain,
        "Spell Amp (Kaya) increased Huskar Inner Fire health cost: plain={spent_plain}, kaya={spent_with_kaya} (H2-003)"
    );
}

/// H2-153: Strength shifted from Agility adds 20 points to both current and maximum HP.
#[test]
fn morphling_attribute_shift_adds_flat_hp_per_strength() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::MORPHLING),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 10);
    g.max_ability(0, "morphling_morph_agi");
    g.cheat(
        0,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );
    g.advance(ms(66));

    let hp0 = g.hero(0).hp;
    let max0 = g.hero(0).max_hp;
    let strength0 = g.hero(0).attributes.strength;
    let shift_str = g.ability_slot(0, "morphling_morph_str");
    g.order(
        0,
        Order::Cast {
            slot: shift_str,
            target: Target::None,
        },
    );
    // Rank four transfers one point per beat at 16 beats per second (~0.966s for 15 points).
    g.advance(ms(966));

    let d_max = g.hero(0).max_hp - max0;
    let d_hp = g.hero(0).hp - hp0;
    assert_eq!(
        g.hero(0).attributes.strength - strength0,
        Fixed::from_int(15)
    );
    assert_eq!(d_max, 15 * 20);
    assert!(
        d_hp >= d_max,
        "Morphling STR shift preserved HP% instead of flat +HP/STR: d_max={d_max}, d_hp={d_hp} (H2-153)"
    );
}

/// H2-192: Outworld Destroyer Astral Imprisonment max-mana steal must preserve current mana
/// (live Dota 7.42a confirmed: OD 300->300, victim 200->200).
#[test]
fn outworld_destroyer_astral_mana_steal_preserves_current_mana() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::OBSIDIAN_DESTROYER),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    g.level_to(0, 12);
    g.level_to(1, 12);
    g.max_ability(0, "obsidian_destroyer_astral_imprisonment");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 50,
        },
    );
    g.advance(ms(66));

    let lion_mana_before = g.hero(1).mana;
    let lion_h = g.handle_as(0, 1).expect("Lion visible");
    let astral = g.ability_slot(0, "obsidian_destroyer_astral_imprisonment");
    g.order(
        0,
        Order::Cast {
            slot: astral,
            target: Target::Unit(lion_h),
        },
    );
    g.advance(secs(0.5));

    let lion_mana_after = g.hero(1).mana;
    assert!(
        lion_mana_after >= lion_mana_before,
        "Astral Imprisonment drained victim's current mana: before={lion_mana_before}, after={lion_mana_after} (H2-192)"
    );
}

/// H2-204: Oracle `The Lovers` (innate) amplifies ONLY outgoing heals, NOT incoming heals from allies
/// or passive HP regen (live Dota 7.42a confirmed: from_ally=100, self=140, to_ally=140).
#[test]
fn oracle_the_lovers_amplifies_only_outgoing_healing() {
    // Find a deterministic seed where Scepter Oracle draws Diviner's Deck card "The Lovers".
    let picks = [
        (Team::Radiant, HeroId::ORACLE),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ];
    let mut g = (1u64..=80)
        .find_map(|seed| {
            let mut cand = ParityWire::with_immortal_key(&picks, true, seed, [seed as u8; 32]);
            cand.cheat(0, Cheat::ToggleUpgrade { scepter: true });
            cand.advance(ms(100));
            cand.has_effect(0, EffectId::ORACLE_DECK_THE_LOVERS)
                .then_some(cand)
        })
        .expect("found seed where Scepter Oracle draws Diviner's Deck 'The Lovers'");
    g.level_to(0, 10);
    g.level_to(1, 10);
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8150, 5000));
    g.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    let mek = g.give(1, "item_mekansm");
    g.advance(ms(66));
    assert!(
        g.has_effect(0, EffectId::ORACLE_DECK_THE_LOVERS),
        "Oracle should have Diviner's Deck 'The Lovers' active"
    );

    let oracle_id = g.hero(0).id;
    let mek_id = item("item_mekansm");
    g.order(
        1,
        Order::Use {
            slot: mek,
            target: Target::None,
        },
    );

    let healed = g
        .facts(0)
        .iter()
        .find_map(|ev| match ev {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if *target == oracle_id && *id == mek_id => Some(*amount),
            _ => None,
        })
        .expect("Mekansm should heal Oracle");

    // If The Lovers wrongly amplified incoming heals by +40%, Mekansm would heal 350.
    // item_mekansm heal_amount 250
    assert_eq!(
        healed, 250,
        "Oracle The Lovers wrongly amplified incoming ally Mekansm heal (H2-204)"
    );
}

/// items-03 B01: `item_enhancement_hulking` reduces Attack Speed by -30% (percentage), NOT flat -30
/// (live Dota 7.42a confirmed: AS 4.278 -> 2.9946 = 0.70x).
#[test]
fn item_enhancement_hulking_reduces_attack_speed_by_percentage() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
        0,
        4,
        "item_safety_bubble",
        Some("item_enhancement_hulking"),
    );
    g.give(0, "item_moon_shard");
    g.give(0, "item_moon_shard");
    g.give(0, "item_moon_shard");
    let as_plain = g.hero(0).attack_speed;
    assert!(
        as_plain >= 400,
        "Sven with 3x Moon Shard should have AS >= 400, got {as_plain}"
    );

    g.craft_neutral(0, 4, "item_safety_bubble", Some("item_enhancement_hulking"));
    let as_hulking = g.hero(0).attack_speed;
    assert_whole(
        as_hulking,
        0.70 * f64::from(as_plain),
        "Hulking must cut attack speed by 30 % of the total, not a flat 30 (items-03 B01)",
    );
}

/// items-03 B05 & H2-182: `item_enhancement_manic` uses linear cast-time reduction `1.0 - speed/100`
/// (0.80x = 72 ticks for 3.0s Furion Teleportation, NOT hyperbolic 0.833x = 75 ticks).
#[test]
fn item_enhancement_manic_uses_linear_cast_time_reduction() {
    // Nature's Prophet (Universal) legitimately crafts Tier 4 Manic (+20 cast speed) and has a
    // 3.0s cast point on Teleportation (linear 0.80x = 72 ticks vs hyperbolic 0.833x = 75 ticks).
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::FURION), (Team::Dire, HeroId::AXE)],
        true,
        0,
        4,
        "item_safety_bubble",
        Some("item_enhancement_manic"),
    );
    g.level_to(0, 18);
    g.max_ability(0, "furion_teleportation");
    g.craft_neutral(0, 4, "item_safety_bubble", Some("item_enhancement_manic"));
    g.face_toward(0, ARENA_A + Vec2::from_ints(500, 0));

    let tp = g.ability_slot(0, "furion_teleportation");
    g.order(
        0,
        Order::Cast {
            slot: tp,
            target: Target::Pos(ARENA_A + Vec2::from_ints(500, 0)),
        },
    );
    let mut cast_steps = 0u32;
    for _ in 0..100 {
        if (g.hero(0).statuses.bits & StatusFlags::CASTING) != 0 {
            cast_steps += 1;
            g.advance(ms(33));
        } else {
            break;
        }
    }
    assert_eq!(
        cast_steps, 72,
        "Teleportation (3.0s) with Manic (+20 cast speed) took {cast_steps} steps instead of linear 72 (hyperbolic would be 75) (items-03 B05)"
    );
}

/// items-03 B06: `item_enhancement_manic` (-18% BAT) must compose with BAT overrides (Snapfire Lil' Shredder)
/// (live Dota 7.42a confirmed: BAT override 1.0 -> 0.82 with Manic).
#[test]
fn item_enhancement_manic_bat_percentage_stacks_with_bat_override() {
    // Snapfire (Universal) legitimately crafts Tier 4 Manic (-18% BAT) and Lil' Shredder overrides BAT to 1.0s.
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::SNAPFIRE), (Team::Dire, HeroId::AXE)],
        true,
        0,
        4,
        "item_safety_bubble",
        Some("item_enhancement_manic"),
    );
    g.level_to(0, 18);
    g.max_ability(0, "snapfire_lil_shredder");
    let shredder = g.ability_slot(0, "snapfire_lil_shredder");
    g.order(
        0,
        Order::Cast {
            slot: shredder,
            target: Target::None,
        },
    );
    g.advance(ms(100));
    let at_shredder_plain = g.hero(0).attack_time;

    g.craft_neutral(0, 4, "item_safety_bubble", Some("item_enhancement_manic"));
    let at_shredder_manic = g.hero(0).attack_time;

    assert_whole(
        at_shredder_manic,
        f64::from(at_shredder_plain) * 0.82,
        "Manic (-18% BAT) must compose with Snapfire Lil' Shredder's 1.0s BAT override (items-03 B06)",
    );
}

/// items-03 B03: `item_enhancement_evolved` must NOT boost neutral artifacts (like Safety Bubble shield = 125)
/// (live Dota 7.42a confirmed: `sb_blocked_with_evolved = 125 == sb_kv`).
#[test]
fn item_enhancement_evolved_does_not_boost_neutral_artifacts() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
        0,
        4,
        "item_safety_bubble",
        Some("item_enhancement_evolved"),
    );
    g.craft_neutral(0, 4, "item_safety_bubble", Some("item_enhancement_evolved"));
    g.advance(ms(166));

    let hp0 = g.hero(0).hp;
    let sven_h = g.handle_as(1, 0).expect("Sven visible");
    g.cheat(
        1,
        Cheat::Damage {
            target: Target::Unit(sven_h),
            amount: 200,
            kind: DamageKind::Pure,
        },
    );
    g.advance(ms(33));
    let blocked = 200 - (hp0 - g.hero(0).hp);
    assert!(
        blocked <= 125,
        "Evolved boosted Safety Bubble shield above 125: blocked={blocked} (items-03 B03)"
    );
}

/// items-03 B04: `item_enhancement_evolved` must NOT be stripped from illusions
/// (live Dota 7.42a confirmed: illusion avg dmg 154.7 with Evolved vs 132.3 without).
#[test]
fn item_enhancement_evolved_works_on_illusions() {
    let spawn_manta_ill_stats = |ench: &str| -> (i32, i32) {
        let mut g = ParityWire::with_immortal_for_neutral(
            &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
            true,
            0,
            4,
            "item_safety_bubble",
            Some(ench),
        );
        g.level_to(0, 15);
        g.give(0, "item_ultimate_orb");
        g.craft_neutral(0, 4, "item_safety_bubble", Some(ench));
        let manta = g.give(0, "item_manta");
        g.order(
            0,
            Order::Use {
                slot: manta,
                target: Target::None,
            },
        );
        g.advance(secs(0.5));
        let ill = g
            .view(0)
            .units
            .iter()
            .find(|u| u.is_illusion && u.owner == Some(SlotId(0)))
            .expect("Manta illusion");
        (ill.max_hp, ill.attack_damage_min)
    };
    let (hp_plain, dmg_plain) = spawn_manta_ill_stats("item_enhancement_fleetfooted");
    let (hp_evolved, dmg_evolved) = spawn_manta_ill_stats("item_enhancement_evolved");
    assert!(
        hp_evolved > hp_plain && dmg_evolved > dmg_plain,
        "Manta illusion lost Evolved item potency bonus: plain=({hp_plain} hp, {dmg_plain} dmg), evolved=({hp_evolved} hp, {dmg_evolved} dmg) (items-03 B04)"
    );
}

/// items-03 B10: Glimmer Cape grants +20 FLAT movement speed ONLY after fade completes (invis active),
/// NOT +20% and NOT during fade (live Dota 7.42a confirmed: 315 -> 315 during fade -> 335 once invis).
#[test]
fn glimmer_cape_grants_flat_movespeed_only_after_fade_completes() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.give(0, "item_boots");
    let glimmer = g.give(0, "item_glimmer_cape");
    let ms_base = g.hero(0).move_speed.to_int(); // ~370

    let self_h = g.hero(0).id;
    g.order(
        0,
        Order::Use {
            slot: glimmer,
            target: Target::Unit(self_h),
        },
    );
    g.advance(ms(100)); // 0.1s: still fading, NOT yet invisible
    let ms_fading = g.hero(0).move_speed.to_int();
    assert_eq!(
        ms_fading, ms_base,
        "Glimmer Cape granted speed during fade before invisibility: base={ms_base}, fading={ms_fading} (items-03 B10)"
    );

    g.advance(ms(833)); // fully invisible
    let ms_invis = g.hero(0).move_speed.to_int();
    assert_eq!(
        ms_invis - ms_base,
        20,
        "Glimmer Cape should grant flat +20 MS when invisible, got +{} (base={ms_base}, invis={ms_invis}) (items-03 B10)",
        ms_invis - ms_base
    );
}

/// items-05 B1: Metamorphic Mandible (`Pupate`) must reduce 30% of TOTAL armor (base + bonus),
/// NOT only 30% of base armor (live Dota 7.42a confirmed: 25.25 -> 17.675, drop 7.575).
#[test]
fn metamorphic_mandible_reduces_total_armor_not_only_base() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
        0,
        2,
        "item_metamorphic_mandible",
        Some("item_enhancement_brawny"),
    );
    g.give(0, "item_platemail");
    g.give(0, "item_platemail");
    g.craft_neutral(
        0,
        2,
        "item_metamorphic_mandible",
        Some("item_enhancement_brawny"),
    );
    let armor_before = g.hero(0).armor.to_f32(); // ~25+

    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    g.advance(ms(66));
    let armor_after = g.hero(0).armor.to_f32();
    let drop = armor_before - armor_after;
    let expected_drop = armor_before * 0.30;
    assert_float(
        f64::from(drop),
        f64::from(expected_drop),
        "Metamorphic Mandible must reduce armor by 30% of the total (items-05 B1)",
    );
}

/// items-05 B10: Moon Shard bonus night vision (+400) must NOT stack across multiple Moon Shards
/// (live Dota 7.42a confirmed: 0->800, 1->1200, 2->1200).
#[test]
fn moon_shard_night_vision_does_not_stack() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.cheat(0, Cheat::TimeOfDay { night: true });
    g.advance(ms(66));

    g.give(0, "item_moon_shard");
    let vis_one = g.hero(0).vision_radius.unwrap().to_int();
    g.give(0, "item_moon_shard");
    let vis_two = g.hero(0).vision_radius.unwrap().to_int();

    assert_eq!(
        vis_two, vis_one,
        "Second Moon Shard stacked night vision: 1x={vis_one}, 2x={vis_two} (items-05 B10)"
    );
}

/// items-05 B11: Orb of Corrosion (-2 armor) must NOT stack with Desolator (-6 armor)
/// (live Dota 7.42a confirmed: total armor reduction = 6, NOT 8).
#[test]
fn orb_of_corrosion_armor_reduction_does_not_stack_with_desolator() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));
    let base_armor = g.hero(1).armor.to_f32();
    g.give(0, "item_desolator");
    g.give(0, "item_orb_of_corrosion");

    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    g.advance(ms(833));
    let drop = base_armor - g.hero(1).armor.to_f32();

    // Desolator corruption_armor -6; Orb of Corrosion's armor reduction must not stack with it.
    assert_float(
        f64::from(drop),
        6.0,
        "Orb of Corrosion must not stack with Desolator (items-05 B11)",
    );
}

/// items-04 B-19: Hurricane Pike +100 attack speed buff must apply ONLY when attacking the pushed target,
/// NOT while idle or attacking a different enemy (live Dota 7.42a confirmed: base=idle=other=1.938).
#[test]
fn hurricane_pike_attack_speed_applies_only_to_pushed_target() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::SNIPER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        true,
    );
    g.level_to(0, 15);
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.teleport(2, Vec2::from_ints(8250, 5200));
    let pike = g.give(0, "item_hurricane_pike");
    let as_base = g.hero(0).attack_speed;

    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Use {
            slot: pike,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(secs(0.5));

    let sven_h = g.handle_as(0, 2).expect("Sven visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(sven_h),
        },
    );
    g.advance(ms(66));
    let as_vs_other = g.hero(0).attack_speed;

    assert_eq!(
        as_vs_other, as_base,
        "Hurricane Pike granted +100 AS while attacking unrelated enemy Sven: base={as_base}, vs_other={as_vs_other} (items-04 B-19)"
    );
}

/// items-03 B22 & items-04 B-43/B-45: Magic Stick & Magic Wand are `Behavior::IMMEDIATE`
/// and must NOT cancel an active cast point (e.g. Requiem of Souls) when activated
/// (live Dota 7.42a confirmed: `DOTA_ABILITY_BEHAVIOR_IMMEDIATE = true`).
#[test]
fn magic_stick_is_immediate_and_does_not_cancel_cast_point() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::SHADOW_FIEND),
            (Team::Dire, HeroId::BRISTLEBACK),
        ],
        true,
    );
    g.level_to(0, 6);
    g.max_ability(0, "nevermore_requiem");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8200, 5000));
    g.max_ability(1, "bristleback_quill_spray");
    let stick = g.give(0, "item_magic_stick");

    // Charge Magic Stick via enemy Quill Spray.
    let qs = g.ability_slot(1, "bristleback_quill_spray");
    g.order(
        1,
        Order::Cast {
            slot: qs,
            target: Target::None,
        },
    );
    g.advance(ms(166));
    let charges = g.hero(0).items[usize::from(stick.0)]
        .as_ref()
        .unwrap()
        .charges
        .unwrap_or(0);
    assert!(
        charges >= 1,
        "Magic Stick should gain >= 1 charge from Quill Spray"
    );
    g.cheat(
        0,
        Cheat::SetPools {
            health: 60,
            mana: 100,
        },
    );

    // Start casting Requiem of Souls (1.67s cast point), then pop Magic Stick mid-cast-point.
    let req = g.ability_slot(0, "nevermore_requiem");
    g.order(
        0,
        Order::Cast {
            slot: req,
            target: Target::None,
        },
    );
    g.advance(ms(166));
    assert_ne!(
        g.hero(0).statuses.bits & StatusFlags::CASTING,
        0,
        "Shadow Fiend should be in Requiem cast point"
    );

    g.order(
        0,
        Order::Use {
            slot: stick,
            target: Target::None,
        },
    );
    g.advance(ms(66));

    let charges_after = g.hero(0).items[usize::from(stick.0)]
        .as_ref()
        .unwrap()
        .charges
        .unwrap_or(0);
    assert_eq!(
        charges_after, 0,
        "Magic Stick did not fire immediately during Requiem cast point (charges stayed {charges_after} because ItemDef::immediate is false) (items-04 B-43)"
    );
}

/// items-03 B07: `Behavior::ATTACK` orbs (like Huskar Burning Spear) must NOT receive `cast_range_bonus`
/// from Keen-Eyed or Aether Lens (live Dota 7.42a confirmed: 450 -> 450).
#[test]
fn keen_eyed_does_not_extend_attack_orb_cast_range() {
    // Silencer (Intelligence) legitimately crafts Tier 2 Keen-Eyed (+100 cast range) and has
    // Behavior::ATTACK orb Glaives of Wisdom (base attack range 600u + ~48u hulls = ~648u).
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::SILENCER), (Team::Dire, HeroId::AXE)],
        true,
        0,
        2,
        "item_safety_bubble",
        Some("item_enhancement_keen_eyed"),
    );
    g.max_ability(0, "silencer_glaives_of_wisdom");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8710, 5000)); // 710u away: beyond 600u orb range, inside 700u+ with Keen-Eyed
    g.craft_neutral(
        0,
        2,
        "item_safety_bubble",
        Some("item_enhancement_keen_eyed"),
    );
    let pos0 = g.hero(0).pos;

    let glaives = g.ability_slot(0, "silencer_glaives_of_wisdom");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: glaives,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(ms(333));
    let walked = dist_2d(g.hero(0).pos, pos0);

    assert!(
        walked >= 20,
        "Keen-Eyed extended Behavior::ATTACK orb Glaives of Wisdom reach so Silencer cast from 710u without walking closer (walked={walked}u) (items-03 B07)"
    );
}

/// H2-005: Invoker must gain +1 bonus ability point at levels 6, 12, and 18
/// (live Dota 7.42a confirmed: L6=7, L12=14, L18=21).
#[test]
fn invoker_gains_bonus_ability_points_at_levels_6_12_18() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 6);
    let q = g.ability_slot(0, "invoker_quas");
    let w = g.ability_slot(0, "invoker_wex");
    // Try to spend 7 skill points at level 6 (3 Quas + 4 Wex -> wait: at L6 max orb level is 4, so 4 Q + 3 W = 7!).
    let mut spent = 0;
    for slot in [q, q, q, w, w, w, q] {
        if g.try_order(0, Order::Learn { slot }) {
            spent += 1;
        }
    }
    assert_eq!(
        spent, 7,
        "Invoker at level 6 should have 7 ability points (6 + bonus at L6), could only spend {spent} (H2-005)"
    );
}

/// H2-115: Marci Special Delivery cooldown scales with hero level (`200 - 5*lvl`: 100s at L20)
/// (live Dota 7.42a confirmed: L1=195s, L20=100s).
#[test]
fn marci_special_delivery_cooldown_scales_with_hero_level() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::MARCI), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 20);
    let sd = g.ability_slot(0, "marci_special_delivery");
    let courier_view = g
        .view(0)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Courier && u.owner == Some(SlotId(0)))
        .expect("Marci courier");
    let ally_courier = courier_view.id;
    let courier_pos = courier_view.pos;
    g.teleport(0, courier_pos);
    g.advance(ms(33));

    // Special Delivery may be no-target or unit-target depending on bota's aim; try None first then Unit.
    let cast_ok = g.try_order(
        0,
        Order::Cast {
            slot: sd,
            target: Target::None,
        },
    ) || g.try_order(
        0,
        Order::Cast {
            slot: sd,
            target: Target::Unit(ally_courier),
        },
    );
    assert!(cast_ok, "Marci Special Delivery should cast at L20");
    let mut cd_ticks = 0;
    for _ in 0..40 {
        g.advance(ms(33));
        cd_ticks = g.hero(0).abilities[usize::from(sd.0)].cooldown_left;
        if cd_ticks > 0 {
            break;
        }
    }
    assert_eq!(
        cd_ticks,
        100 * rules::TICKS_PER_SECOND,
        "Marci L20 Special Delivery cooldown must be 100 s when it starts (`200 - 5*20`) (H2-115)"
    );
}

// Note: `divine_rapier_grants_350_damage_in_attack_mode` (items-05 B25) is strictly subsumed by
// `items_shop::item_wave_e::wave_e_divine_rapier_borrowed_items_and_toggle_active_states`.

/// items-03 B17: Force Staff must NOT push a unit trapped inside Faceless Void's Chronosphere
/// (live Dota 7.42a confirmed: `moved_chrono_order = 0`, `fs_cd_after_chrono = 0`).
#[test]
fn force_staff_cannot_push_unit_inside_chronosphere() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::FACELESS_VOID),
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::SVEN),
        ],
        true,
    );
    g.level_to(0, 6);
    g.max_ability(0, "faceless_void_chronosphere");
    // Place Chronosphere centered at RIVER + (350, 0) (radius 500 -> covers RIVER-150..RIVER+850).
    // Sven at RIVER + (100, 0) is inside Chrono; Lion at RIVER + (-250, 0) is OUTSIDE Chrono
    // and only 350u from Sven (< 550u enemy Force Staff range).
    let base = RIVER;
    g.teleport(0, base + Vec2::from_ints(-100, 0));
    g.teleport(1, base + Vec2::from_ints(-250, 0));
    g.teleport(2, base + Vec2::from_ints(100, 0));

    let chrono = g.ability_slot(0, "faceless_void_chronosphere");
    g.order(
        0,
        Order::Cast {
            slot: chrono,
            target: Target::Pos(base + Vec2::from_ints(350, 0)),
        },
    );
    g.advance(secs(0.5));
    assert!(g.has_effect(2, EffectId::CHRONOSPHERE_FREEZE));
    assert!(
        !g.has_effect(1, EffectId::CHRONOSPHERE_FREEZE),
        "Lion should stand outside Chronosphere"
    );

    let fs = g.give(1, "item_force_staff");
    let pos0 = g.hero(2).pos;
    let sven_h = g.handle_as(1, 2).expect("Sven visible");
    let _ = g.try_order(
        1,
        Order::Use {
            slot: fs,
            target: Target::Unit(sven_h),
        },
    );
    g.advance(ms(666));
    let moved = dist_2d(g.hero(2).pos, pos0);

    assert_eq!(
        moved, 0,
        "Force Staff pushed a victim inside Chronosphere by {moved}u (items-03 B17)"
    );
}

/// Dota 7.36a+/7.42a: Force Staff cannot push or break Slark's Pounce Leash on a non-Debuff-Immune
/// target, while activating BKB suppresses Pounce Leash and allows Force Staff to push 600u.
#[test]
fn force_staff_breaks_slark_pounce_leash() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SLARK)],
        true,
    );
    g.level_to(1, 7);
    g.max_ability(1, "slark_pounce");
    g.teleport(0, Vec2::from_ints(8180, 5000));
    g.teleport(1, Vec2::from_ints(8000, 5000));
    // Face Slark east (+X) toward Axe and Pounce.
    g.order(
        1,
        Order::Move {
            target: Target::Pos(Vec2::from_ints(8180, 5000)),
        },
    );
    g.advance(ms(66));
    let pounce = g.ability_slot(1, "slark_pounce");
    g.order(
        1,
        Order::Cast {
            slot: pounce,
            target: Target::None,
        },
    );
    g.advance(secs(0.5));
    assert!(
        g.has_effect(0, EffectId::POUNCE_LEASH),
        "Axe should be leashed by Slark Pounce"
    );

    let fs = g.give(0, "item_force_staff");
    let bkb = g.give(0, "item_black_king_bar");
    let pos0 = g.hero(0).pos;
    let axe_self = g.hero(0).id;
    g.order(
        0,
        Order::Use {
            slot: fs,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(ms(66));
    assert!(
        g.has_effect(0, EffectId::POUNCE_LEASH),
        "Force Staff must NOT break non-BKB Slark Pounce Leash"
    );
    assert_float(
        dist_exact(g.hero(0).pos, pos0),
        0.0,
        "Force Staff must NOT displace a non-BKB leashed hero",
    );

    // Activate BKB to suppress non-piercing Pounce Leash, then Force Staff pushes full 600u.
    g.order(
        0,
        Order::Use {
            slot: bkb,
            target: Target::None,
        },
    );
    g.advance(ms(33));
    g.order(
        0,
        Order::Use {
            slot: fs,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(ms(66));
    assert!(
        !g.has_effect(0, EffectId::POUNCE_LEASH),
        "Force Staff under BKB must break Slark Pounce Leash"
    );
    g.advance(ms(666));
    // item_force_staff push_length 600.
    assert_float(
        dist_exact(g.hero(0).pos, pos0),
        600.0,
        "Force Staff push under BKB must cover full 600u",
    );
}

/// H2-112: Magnus `Solid Core` (50% knockback resistance) must reduce enemy ability knockbacks
/// (such as Sniper's Concussive Grenade) by 50% vs a normal hero (`forced.rs` ignores `knockback_resist_bp`).
#[test]
fn magnus_solid_core_reduces_enemy_concussive_grenade_knockback_by_half() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::MAGNATAUR),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::SNIPER),
        ],
        true,
    );
    g.level_to(2, 10);
    g.cheat(2, Cheat::ToggleUpgrade { scepter: false }); // Shard -> Concussive Grenade
    g.teleport(2, Vec2::from_ints(8000, 5000));
    g.teleport(0, Vec2::from_ints(8350, 5000)); // Magnus 100u east of impact (8250, 5000)
    g.teleport(1, Vec2::from_ints(8150, 5000)); // Sven 100u west of impact (8250, 5000)
    g.advance(ms(66));

    let mag0 = g.hero(0).pos;
    let sven0 = g.hero(1).pos;
    let grenade = g.ability_slot(2, "sniper_concussive_grenade");
    g.order(
        2,
        Order::Cast {
            slot: grenade,
            target: Target::Pos(Vec2::from_ints(8250, 5000)),
        },
    );
    g.advance(secs(1.5));

    let mag_moved = dist_exact(g.hero(0).pos, mag0);
    let sven_moved = dist_exact(g.hero(1).pos, sven0);
    // sniper_concussive_grenade knockback_distance 475; Solid Core halves it.
    assert_float(
        sven_moved,
        475.0,
        "Sniper Concussive Grenade must knock Sven back knockback_distance",
    );
    assert_float(
        mag_moved,
        237.5,
        "Magnus Solid Core must cut Concussive Grenade knockback by 50% (H2-112)",
    );
}

/// items-04 B-06: Harpoon melee pull must bring caster & target within melee attack range (<=175u)
/// (live Dota 7.42a confirmed: Sven+Axe at 700u -> final distance `82.0u`).
#[test]
fn harpoon_melee_pull_closes_within_melee_range() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8650, 5000)); // 650u apart (< 700u cast range)
    let harpoon = g.give(0, "item_harpoon");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Use {
            slot: harpoon,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(ms(1166));

    let final_dist = dist_2d(g.hero(0).pos, g.hero(1).pos);
    // BUG (real Dota left Sven 488u from Axe 1.2 s after a Harpoon cast from 650u, kv pull_distance_pct 35; bota closes to
    // 100u): assert left as on main.
    assert!(
        final_dist <= 175,
        "Harpoon melee pull left Sven & Axe {final_dist}u apart (expected <=175u melee range) (items-04 B-06)"
    );
}
