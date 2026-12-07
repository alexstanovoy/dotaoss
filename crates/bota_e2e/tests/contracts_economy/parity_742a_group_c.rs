//! Migrated Dota 7.42a (build 6997) protocol-only E2E parity suite (Group C: tests 136..=177).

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

/// H3-094 (M4): `silencer_glaives_of_wisdom` must NOT steal Intelligence from enemy illusions.
/// Live Dota 7.42a Run 1: `silencer_int_gained_from_illu = 0`.
/// Bug in `bota`: `systems/silencer.rs:304` uses `self.is_hero(on)` which matches illusions.
#[test]
fn silencer_glaives_of_wisdom_does_not_steal_int_from_illusion() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::SILENCER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        13,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.give(1, "item_manta");

    let manta = item_slot(m.hero(1), "item_manta");
    m.order(
        1,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    m.advance(ms(333));

    let real_axe = m.handle_of_seat(0, 1);
    let illu = m
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero && u.id != real_axe)
        .expect("precondition: Dire Manta illusion exists")
        .id;

    let int_before = m.hero(0).attributes.intelligence;
    let glaives = ability_slot(m.hero(0), "silencer_glaives_of_wisdom");
    m.order(0, Order::ToggleAuto { slot: glaives });
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(illu),
        },
    );
    m.advance(ms(1333));

    assert_eq!(
        m.hero(0).attributes.intelligence,
        int_before,
        "Dota 7.42a: Glaives of Wisdom must NOT steal INT from enemy illusions (before={int_before}, after={})",
        m.hero(0).attributes.intelligence
    );
}

/// H3-089 (M4): `shredder_reactive_armor` grants creep stacks (1), not hero stacks (4), from
/// enemy illusion attacks.
/// Bug in `bota`: `systems/shredder.rs:344` uses `self.is_hero(attacker)` granting 4 hero stacks.
#[test]
fn shredder_reactive_armor_does_not_grant_hero_stacks_from_illusion() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::SHREDDER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        14,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 14, false);
    m.give(1, "item_manta");

    let manta = item_slot(m.hero(1), "item_manta");
    m.order(
        1,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    m.advance(ms(266));
    // Move real Axe away so only his illusion attacks Timbersaw
    m.place(1, RIVER + Vec2::from_ints(1200, 0));

    let illu = m
        .view(1)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Hero
                && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
        })
        .expect("precondition: Dire illusion exists")
        .id;
    let timber = m.handle_of_seat(1, 0);
    m.try_order_unit_reasons(
        1,
        Some(illu),
        Order::Attack {
            target: Target::Unit(timber),
        },
    );
    // Stop as soon as Reactive Armor receives its first stack increase
    let ra_id =
        m.hero(0).abilities[usize::from(ability_slot(m.hero(0), "shredder_reactive_armor").0)].id;
    let mut first_stacks = 0;
    for _ in 0..50 {
        m.advance(ms(33));
        if let Some(s) = m.hero(0).effects.iter().find_map(|e| {
            (e.inflictor == Some(Inflictor::Ability(ra_id)) && e.stacks.unwrap_or(0) > 0)
                .then(|| e.stacks.unwrap())
        }) {
            first_stacks = s;
            break;
        }
    }
    assert!(
        first_stacks > 0,
        "precondition: illusion attack must trigger Reactive Armor"
    );
    assert_eq!(
        first_stacks, 1,
        "Dota 7.42a: Enemy illusion attack must grant 1 creep stack of Reactive Armor, not 4 hero stacks (got {first_stacks})"
    );
}

/// I7-B26 (M4): `item_vile_phial` Toxic Tincture stacks must be applied by illusions (patch 7.42).
/// Live Dota 7.42a Run 1: `vile_phial_illu_mods_on_target` contains `modifier_item_vile_phial_counter`.
/// Bug in `bota`: `neutral_items_rt.rs:635-640` returns `None` for all illusions.
#[test]
fn vile_phial_illusions_apply_toxic_tincture() {
    let mut m = ParityWire::with_neutral_artifact_seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        0,
        3,
        "item_vile_phial",
        true,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 25, false);
    m.give(0, "item_manta");
    m.give(1, "item_heart");

    let manta = item_slot(m.hero(0), "item_manta");
    m.order(
        0,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    m.advance(ms(266));
    // Move real Sven far away so ONLY his Manta illusions attack Axe
    m.place(0, RIVER + Vec2::from_ints(-1500, 0));

    let illus: Vec<EntityId> = m
        .view(0)
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::Hero
                && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
        })
        .map(|u| u.id)
        .collect();
    assert!(!illus.is_empty(), "precondition: Manta illusions spawned");

    let axe = m.handle_of_seat(0, 1);
    for illu in illus {
        m.try_order_unit_reasons(
            0,
            Some(illu),
            Order::Attack {
                target: Target::Unit(axe),
            },
        );
    }
    let vp_id = item_id("item_vile_phial");
    let mut saw_vile_effect = false;
    for _ in 0..120 {
        m.advance(ms(33));
        if m.hero(1)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Item(vp_id)))
        {
            saw_vile_effect = true;
            break;
        }
    }
    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: illusions must have landed attacks on Axe"
    );
    assert!(
        saw_vile_effect,
        "Dota 7.42a: Illusions carrying Vile Phial must apply Toxic Tincture stacks/poison (effects={:?})",
        m.hero(1).effects
    );
}

/// H3-252 (M5): `viper_viper_strike` must be reflected by Lotus Orb (`Echo Shell`).
/// Live Dota 7.42a Run 1: `viper_reflected_by_lotus = true`.
/// Bug in `bota`: `systems/viper.rs:251` calls `try_spell_block` only, skipping reflection.
#[test]
fn viper_strike_is_reflected_by_lotus_orb() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::VIPER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        15,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.give(1, "item_lotus_orb");

    let lotus = item_slot(m.hero(1), "item_lotus_orb");
    let axe_self = m.handle_of_seat(1, 1);
    m.order(
        1,
        Order::Use {
            slot: lotus,
            target: Target::Unit(axe_self),
        },
    );
    m.advance(ms(66));

    let vs = ability_slot(m.hero(0), "viper_viper_strike");
    let vs_id = m.hero(0).abilities[usize::from(vs.0)].id;
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: vs,
            target: Target::Unit(axe),
        },
    );
    m.advance(secs(2.0));

    let viper_reflected = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Ability(vs_id)));
    assert!(
        viper_reflected,
        "Dota 7.42a: Viper Strike must be reflected onto Viper by Lotus Orb (viper effects={:?})",
        m.hero(0).effects
    );
}

/// H3-138 (M5): `sniper_assassinate` must be reflected by Lotus Orb (`Echo Shell`).
/// Live Dota 7.42a Run 2: `sniper_lotus_reflected_dmg = 253`.
/// Bug in `bota`: `systems/sniper.rs:403` calls `try_spell_block` only, skipping reflection.
#[test]
fn sniper_assassinate_is_reflected_by_lotus_orb() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        16,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(400, 0), 18, false);
    m.give(1, "item_lotus_orb");

    let lotus = item_slot(m.hero(1), "item_lotus_orb");
    let axe_self = m.handle_of_seat(1, 1);
    m.order(
        1,
        Order::Use {
            slot: lotus,
            target: Target::Unit(axe_self),
        },
    );
    m.advance(ms(66));

    let sniper_hp_before = m.hero(0).hp;
    let ass = ability_slot(m.hero(0), "sniper_assassinate");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: ass,
            target: Target::Unit(axe),
        },
    );
    m.advance(ms(3166)); // 2.0s cast + projectile + reflected cast/flight

    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: Assassinate must have hit Axe"
    );
    assert!(
        m.hero(0).hp < sniper_hp_before,
        "Dota 7.42a: Assassinate must be reflected onto Sniper by Lotus Orb (sniper hp stayed {})",
        m.hero(0).hp
    );
}

/// I6-B18 & I6-B19 (M6): `item_silver_edge` windwalk attack grants True Strike (hits 100%
/// evasion Windrun) and caps target's movement speed at `200` (`max_movement_speed = 200`).
/// Live Dota 7.42a Run 1: `se_windrun_ms: 600 -> 200`, `se_hit_windrun_dmg = 311`.
/// Bug in `bota`: Silver Edge grants no True Strike (`actions.rs:2328`) and no 200 MS cap.
#[test]
fn silver_edge_windwalk_grants_true_strike_and_200_ms_cap() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::WINDRUNNER),
        ],
        false,
        true,
        17,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 14, true);
    m.give(0, "item_silver_edge");
    m.give(1, "item_travel_boots");

    let windrun = ability_slot(m.hero(1), "windrunner_windrun");
    m.order(
        1,
        Order::Cast {
            slot: windrun,
            target: Target::None,
        },
    );
    let se = item_slot(m.hero(0), "item_silver_edge");
    m.order(
        0,
        Order::Use {
            slot: se,
            target: Target::None,
        },
    );
    m.advance(secs(0.5)); // fade time elapsed; Windrun 100% evasion active
    assert_eq!(
        m.hero(1).evasion,
        Fixed::ONE,
        "precondition: Windrunner must have 100% evasion (evasion={})",
        m.hero(1).evasion
    );
    assert!(
        m.hero(1).move_speed > Fixed::from_int(350),
        "precondition: Windrunner must have high MS (ms={})",
        m.hero(1).move_speed
    );

    let wr = m.handle_of_seat(0, 1);
    let hp_before = m.hero(1).hp;
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(wr),
        },
    );
    m.advance(ms(833));

    assert!(
        m.hero(1).hp < hp_before,
        "Dota 7.42a: Silver Edge windwalk attack must have True Strike and hit through 100% Windrun evasion"
    );
    assert_eq!(
        m.hero(1).move_speed,
        Fixed::from_int(200),
        "Dota 7.42a: Silver Edge debuff must cap target move speed to 200 (got {})",
        m.hero(1).move_speed
    );
}

/// I6-B3 (M6): `item_revenants_brooch` Phantom Critical counts as a critical strike and MUST NOT
/// stack with hero crits (e.g. Wraith King's guaranteed `skeleton_king_mortal_strike`) on the
/// same attack (`abilities_english.txt`: `item_revenants_brooch_Note0`).
/// Bug in `bota`: `strike.rs:923-1060` + `actions.rs:2260-2308` apply BOTH hero crit AND phantom crit.
#[test]
fn revenants_brooch_phantom_crit_does_not_stack_with_hero_crit() {
    let mut m = ParityWire::with_neutral_artifact_seeded(
        &[
            (Team::Radiant, HeroId::WRAITH_KING),
            (Team::Dire, HeroId::AXE),
        ],
        0,
        3,
        "item_revenants_brooch",
        true,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 25, false);
    m.give(1, "item_heart");
    m.give(1, "item_heart");

    let brooch_id = item_id("item_revenants_brooch");
    let axe = m.handle_of_seat(0, 1);

    // Repeatedly refresh Mortal Strike (guaranteed 100% crit on next attack) and strike until
    // Revenant's Brooch procs on the SAME tick as Mortal Strike.
    let mut stacked_tick = None;
    for _ in 0..25 {
        m.cheat(
            0,
            Cheat::RefreshHero {
                spells: true,
                health: true,
            },
        );
        m.cheat(
            1,
            Cheat::RefreshHero {
                spells: false,
                health: true,
            },
        );
        m.clear_facts();
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(axe),
            },
        );
        for _ in 0..30 {
            m.advance(ms(33));
            let phys_crit = m.facts(0).iter().any(|e| {
                matches!(
                    e,
                    EventKind::Damaged {
                        target,
                        kind: DamageKind::Physical,
                        critical: true,
                        ..
                    } if *target == axe
                )
            });
            let phantom_proc = m.facts(0).iter().any(|e| {
                matches!(
                    e,
                    EventKind::Damaged {
                        target,
                        kind: DamageKind::Magical,
                        inflictor: Some(Inflictor::Item(it)),
                        ..
                    } if *target == axe && *it == brooch_id
                )
            });
            if phys_crit && phantom_proc {
                stacked_tick = Some(m.srv.game_time());
                break;
            }
            if phys_crit {
                break;
            }
        }
        if stacked_tick.is_some() {
            break;
        }
    }

    assert!(
        stacked_tick.is_none(),
        "Dota 7.42a: Revenant's Brooch Phantom Crit must NOT stack with Mortal Strike hero crit on the same swing (both fired on tick {:?})",
        stacked_tick
    );
}

/// H3-233 (M6): `ursa_fury_swipes` bonus damage is proc physical damage and MUST NOT be
/// multiplied by critical strikes. Live Dota 7.42a Run 2: `ursa_20_swipes_delta = 426 = 1.0x`
/// on a Daedalus crit (NOT `2.25x`).
/// Bug in `bota`: `actions.rs:2165, 2308` adds `fury_swipes_bonus_damage` before `* boost.crit_pct / 100`.
#[test]
fn ursa_fury_swipes_bonus_damage_is_not_multiplied_by_crit() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::URSA), (Team::Dire, HeroId::AXE)],
        false,
        true,
        19,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 25, false);
    for _ in 0..6 {
        m.give(1, "item_heart");
    }
    m.cheat(
        1,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    );
    // Stack 4 Daedalus + Moon Shard on Ursa so crits trigger quickly and reliably
    for _ in 0..4 {
        m.give(0, "item_greater_crit");
    }
    m.give(0, "item_moon_shard");

    let axe = m.handle_of_seat(0, 1);
    let armor = m.hero(1).armor.raw as f64 / Fixed::ONE.raw as f64;
    let mut crit_hits: Vec<i32> = Vec::new();
    let mut non_crit_hits: Vec<i32> = Vec::new();
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    for _ in 0..750 {
        m.advance(ms(33));
        for ev in &m.facts(0) {
            if let EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                ..
            } = *ev
                && target == axe
                && amount > 0
            {
                if critical {
                    crit_hits.push(amount);
                } else {
                    non_crit_hits.push(amount);
                }
            }
        }
        if crit_hits.len() >= 10 {
            break;
        }
        // Keep Axe topped up without dispelling Fury Swipes so Ursa gets 10 full crits.
        if m.hero_as(1, 1).is_some_and(|u| u.hp < u.max_hp / 2) {
            m.cheat(
                1,
                Cheat::SetPools {
                    health: 100,
                    mana: 100,
                },
            );
        }
    }
    assert!(
        crit_hits.len() >= 6,
        "precondition: Ursa must land >= 6 crits while stacking Fury Swipes (got {})",
        crit_hits.len()
    );
    // Between crit #1 and crit #10, with 225% Daedalus crit:
    // - If Fury Swipes does NOT crit: delta per stack is 1.0x * armor_factor (~0.45 * 42 = ~19 dmg/stack)
    // - If Fury Swipes DOES crit: delta per stack is 2.25x * armor_factor (~1.01 * 42 = ~42 dmg/stack)
    let armor_mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
    let total_attacks = (crit_hits.len() + non_crit_hits.len()) as f64;
    let max_expected_delta = (total_attacks * 42.0 * armor_mult * 1.15) as i32;
    let actual_delta = *crit_hits.last().unwrap() - crit_hits[0];

    assert!(
        actual_delta <= max_expected_delta,
        "Dota 7.42a: Fury Swipes bonus must NOT be multiplied by Daedalus crit (actual crit growth={actual_delta}, max un-critted growth={max_expected_delta}, crits={crit_hits:?})"
    );
}

/// H3-266 (M6): `void_spirit_astral_step` instant attacks MUST NOT cleave (`void_spirit_astral_step_note0`).
/// Live Dota 7.42a Run 2: `vs_primary_dmg = 517, vs_secondary_cleave = 0`.
/// Bug in `bota`: `strike.rs:1484-1487` (`allow_cleave`) does not exclude `AbilityId::ASTRAL_STEP`.
#[test]
fn void_spirit_astral_step_instant_attacks_do_not_cleave() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::VOID_SPIRIT),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        20,
    );
    m.prep(0, RIVER, 18, true);
    // Primary Axe on the Astral Step path; secondary Axe directly behind landing (inside Battle Fury cone, outside step path)
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 25, false);
    m.prep(2, RIVER + Vec2::from_ints(500, 0), 25, false);
    m.give(0, "item_bfury");

    let sec_hp_before = m.hero(2).hp;
    let step = ability_slot(m.hero(0), "void_spirit_astral_step");
    // Step from RIVER (0) to +220 (just short of primary Axe at +250, so Astral Step path
    // hits primary at +250 with radius 170, while secondary at +500 is 280u past landing —
    // outside Astral Step path, right inside Battle Fury's 650u cleave cone!).
    m.order(
        0,
        Order::Cast {
            slot: step,
            target: Target::Pos(RIVER + Vec2::from_ints(220, 0)),
        },
    );
    m.advance(secs(0.5));

    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: Astral Step must hit primary Axe"
    );
    assert_eq!(
        m.hero(2).hp,
        sec_hp_before,
        "Dota 7.42a: Astral Step instant attacks must NOT cleave onto secondary enemy (before={sec_hp_before}, after={})",
        m.hero(2).hp
    );
}

/// H3-014 (M6): `pugna_nether_ward` deals zap damage BEFORE the enemy spell takes effect; if the
/// zap kills the caster, the spell does not fire.
/// Live Dota 7.42a Run 1: `pugna_nether_ward_lina_alive = false, pugna_ally_took_laguna_dmg = 0`.
/// Bug in `bota`: `cast.rs:488` calls `on_mana_spent_nether_ward` after cast & queues delayed hit.
#[test]
fn pugna_nether_ward_kills_caster_before_spell_effect_fires() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::PUGNA),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::LINA),
        ],
        false,
        true,
        21,
    );
    m.prep(0, RIVER, 18, true);
    // Keep Pugna and Sven far enough from Lina (500u) that nobody auto-attacks Lina before Laguna casts,
    // while still inside Nether Ward's 1600u radius and Laguna Blade's 600u cast range.
    m.prep(1, RIVER + Vec2::from_ints(500, 0), 18, false);
    m.prep(2, RIVER + Vec2::from_ints(950, 0), 18, true);

    let ward = ability_slot(m.hero(0), "pugna_nether_ward");
    m.order(
        0,
        Order::Cast {
            slot: ward,
            target: Target::Pos(RIVER + Vec2::from_ints(200, 0)),
        },
    );
    m.advance(secs(0.5));

    // Drop Lina to 5% HP (~70 HP): safe from stray damage, guaranteed fatal to lvl 4 Nether Ward zap
    // on Laguna Blade's 650 mana cost (~1170 raw magic -> ~877 post-MR).
    m.cheat(
        2,
        Cheat::SetPools {
            health: 5,
            mana: 100,
        },
    );
    m.clear_facts();
    let ward_id = m.hero(0).abilities[usize::from(ward.0)].id;
    let lina_id = m.handle_of_seat(0, 2);
    let ally_hp_before = m.hero(1).hp;
    let laguna = ability_slot(m.hero(2), "lina_laguna_blade");
    let ally = m.handle_of_seat(2, 1);
    m.order(
        2,
        Order::Cast {
            slot: laguna,
            target: Target::Unit(ally),
        },
    );
    m.advance(ms(1333));

    let zapped_by_ward = m.all_facts(0).iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(ab)),
                amount,
                ..
            } if *target == lina_id && *ab == ward_id && *amount > 0
        )
    });
    assert!(
        zapped_by_ward && !m.is_alive(2),
        "precondition: Nether Ward zap must have killed low-HP Lina (zapped={zapped_by_ward}, alive={})",
        m.is_alive(2)
    );
    assert_eq!(
        m.hero(1).hp,
        ally_hp_before,
        "Dota 7.42a: Lethal Nether Ward zap must prevent Laguna Blade from damaging ally (ally before={ally_hp_before}, after={})",
        m.hero(1).hp
    );
}

/// I7-B23 (M6): Damage Block (Vanguard / Crimson Guard) MUST NOT block attacks from `UnitKind::Ward`
/// (e.g. Venomancer Plague Ward). Live Dota 7.42a Run 2: `plague_ward_dmg_through_crimson = 42`.
/// Bug in `bota`: `hitting.rs:2937-2953` (`damage_blocked`) never excludes `UnitKind::Ward`.
#[test]
fn crimson_guard_damage_block_does_not_block_plague_ward_attacks() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::VENOMANCER),
        ],
        false,
        true,
        22,
    );
    m.prep(0, RIVER, 18, false);
    m.prep(1, RIVER + Vec2::from_ints(0, 220), 18, false);
    m.prep(2, RIVER + Vec2::from_ints(400, 0), 18, true);
    m.give(0, "item_crimson_guard");

    let pw_slot = ability_slot(m.hero(2), "venomancer_plague_ward");
    m.face_toward(2, RIVER + Vec2::from_ints(200, 110));
    m.order(
        2,
        Order::Cast {
            slot: pw_slot,
            target: Target::Pos(RIVER + Vec2::from_ints(200, 110)),
        },
    );
    m.advance(secs(0.5));
    // Move Venomancer away so only the Plague Ward attacks the two Axes
    m.place(2, RIVER + Vec2::from_ints(1500, 0));

    let ward_id = m
        .view(2)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::WardCombat)
        .expect("precondition: Plague Ward spawned")
        .id;

    // 1) Measure single Plague Ward hit on plain Axe (seat 1, no Damage Block)
    m.clear_facts();
    let plain_axe = m.handle_of_seat(2, 1);
    m.try_order_unit_reasons(
        2,
        Some(ward_id),
        Order::Attack {
            target: Target::Unit(plain_axe),
        },
    );
    m.advance(secs(1.5));
    let plain_axe_self = m.handle_of_seat(1, 1);
    let plain_hit = m
        .all_facts(1)
        .iter()
        .find_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                ..
            } if target == plain_axe_self && amount > 0 => Some(amount),
            _ => None,
        })
        .unwrap_or(0);
    assert!(
        plain_hit >= 10,
        "precondition: Plague Ward must deal unblocked physical damage to plain Axe (got {plain_hit})"
    );

    // 2) Activate Crimson Guard on Axe (seat 0) and have the same Plague Ward hit him
    let cg = item_slot(m.hero(0), "item_crimson_guard");
    m.order(
        0,
        Order::Use {
            slot: cg,
            target: Target::None,
        },
    );
    m.clear_facts();
    let cg_axe = m.handle_of_seat(2, 0);
    m.try_order_unit_reasons(
        2,
        Some(ward_id),
        Order::Attack {
            target: Target::Unit(cg_axe),
        },
    );
    m.advance(secs(1.5));
    let cg_axe_self = m.handle_of_seat(0, 0);
    let cg_hit = m
        .all_facts(0)
        .iter()
        .find_map(|e| match *e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                ..
            } if target == cg_axe_self && amount > 0 => Some(amount),
            _ => None,
        })
        .unwrap_or(0);

    // Note: Crimson Guard also gives +8 armor (~7-8% more armor mitigation on lvl 18 Axe),
    // while Damage Block absorbs 75+ damage (blocking a ~38 dmg ward hit completely to 0).
    assert!(
        cg_hit * 2 >= plain_hit,
        "Dota 7.42a: Crimson Guard Damage Block must NOT block Plague Ward attacks (plain_hit={plain_hit}, crimson_guard_hit={cg_hit})"
    );
}

/// I6-B30 (M6): `item_specialists_array` Crackshot MUST NOT trigger while Gyrocopter's
/// `gyrocopter_flak_cannon` is active. Live Dota 7.42a Run 1: `spec_array_cd_during_flak = 0`.
/// Bug in `bota`: `strike.rs:1191-1224` (`roll_split`) never checks Flak Cannon / Split Shot.
#[test]
fn specialists_array_does_not_proc_during_flak_cannon() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::GYROCOPTER),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        220,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 25, false);
    m.prep(2, RIVER + Vec2::from_ints(250, 120), 25, false);
    m.give(0, "item_specialists_array");
    m.give(0, "item_moon_shard");
    m.give(0, "item_refresher");
    m.give(1, "item_heart");
    m.give(2, "item_heart");

    let flak = ability_slot(m.hero(0), "gyrocopter_flak_cannon");
    let ref_slot = item_slot(m.hero(0), "item_refresher");
    let axe = m.handle_of_seat(0, 1);
    let sven = m.handle_of_seat(0, 2);

    // Fire 2 full Flak Cannon volleys (12 attacks total) strictly while Flak Cannon is active.
    m.clear_facts();
    for volley in 0..2 {
        if volley == 1 {
            m.order(
                0,
                Order::Use {
                    slot: ref_slot,
                    target: Target::None,
                },
            );
            m.advance(ms(33));
        }
        m.order(
            0,
            Order::Cast {
                slot: flak,
                target: Target::None,
            },
        );
        m.order(
            0,
            Order::Attack {
                target: Target::Unit(axe),
            },
        );
        // Let up to 5 attacks fire while Flak Cannon (6 charges) is guaranteed active
        let mut volley_hits = 0usize;
        for _ in 0..120 {
            m.advance(ms(33));
            volley_hits += m
                .facts(0)
                .iter()
                .filter(|e| {
                    matches!(
                        e,
                        EventKind::Damaged {
                            target,
                            kind: DamageKind::Physical,
                            amount,
                            ..
                        } if *target == axe && *amount > 0
                    )
                })
                .count();
            if volley_hits >= 5 {
                break;
            }
        }
        m.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        m.advance(ms(333));
    }

    let axe_hits = m
        .all_facts(0)
        .iter()
        .filter(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    kind: DamageKind::Physical,
                    amount,
                    ..
                } if *target == axe && *amount > 0
            )
        })
        .count();
    let sven_hits = m
        .all_facts(0)
        .iter()
        .filter(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    kind: DamageKind::Physical,
                    amount,
                    ..
                } if *target == sven && *amount > 0
            )
        })
        .count();
    assert!(
        axe_hits >= 10,
        "precondition: Gyrocopter must land >= 10 Flak Cannon attacks on Axe (got {axe_hits})"
    );
    // During Flak Cannon, Sven must receive at most 1 Flak projectile per Gyro attack (sven_hits <= axe_hits),
    // never bonus Specialist's Array split projectiles on top!
    assert!(
        sven_hits <= axe_hits,
        "Dota 7.42a: Specialist's Array Crackshot must NOT fire extra split projectiles during Flak Cannon (axe_hits={axe_hits}, sven_hits={sven_hits})"
    );
}

/// I7-B01 (M7): `item_starforge` Celestial Flare triggers after Hex and Cyclone end (not only Stun).
/// Live Dota 7.42a Run 1: BOTH `after_hex_mods` and `after_cyclone_mods` gained
/// `modifier_item_starforge_frostfire_slow` + `modifier_item_starforge_frostfire_burn`.
/// Bug in `bota`: `modifiers.rs:269-274` only fires on `Control::Stun`.
#[test]
fn starforge_celestial_flare_triggers_when_hex_ends() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        false,
        true,
        23,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 14, false);
    m.give(0, "item_starforge");
    m.give(0, "item_sheepstick");

    let sheep = item_slot(m.hero(0), "item_sheepstick");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Use {
            slot: sheep,
            target: Target::Unit(axe),
        },
    );
    // Wait for 2.8s Sheepstick Hex (~84 ticks) to expire (+6 ticks margin)
    m.advance(ms(3066));

    let has_flare = m
        .hero(1)
        .effects
        .iter()
        .any(|e| e.id == EffectId::STARFORGE_FROSTFIRE_BURN);
    assert!(
        has_flare,
        "Dota 7.42a: Starforge Celestial Flare must trigger when Hex ends (effects={:?})",
        m.hero(1).effects
    );
}

/// H3-235 (M7): `ursa_enrage` with Aghanim's Scepter must be castable while Taunted (e.g. Axe
/// Berserker's Call). VPK `ursa_enrage_scepter_description`: "allows Ursa to use Enrage while disabled."
/// Bug in `bota`: `control.rs:106-112`, `cast.rs:569`, `actions.rs:1674` clear `held` but not `taunted`.
#[test]
fn ursa_scepter_enrage_is_castable_while_taunted() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::URSA), (Team::Dire, HeroId::AXE)],
        false,
        true,
        24,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 18, true);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });

    let call = ability_slot(m.hero(1), "axe_berserkers_call");
    m.order(
        1,
        Order::Cast {
            slot: call,
            target: Target::None,
        },
    );
    m.advance(secs(0.5)); // cast point 0.4s elapsed -> Ursa is now taunted

    let enrage = ability_slot(m.hero(0), "ursa_enrage");
    let enrage_id = m.hero(0).abilities[usize::from(enrage.0)].id;
    let _ = m.try_order_reasons(
        0,
        Order::Cast {
            slot: enrage,
            target: Target::None,
        },
    );
    m.advance(ms(100));

    let enraged = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Ability(enrage_id)));
    assert!(
        enraged,
        "Dota 7.42a: Scepter Ursa must be able to cast Enrage while taunted by Berserker's Call (effects={:?})",
        m.hero(0).effects
    );
}

/// H3-185 (M7): `tidehunter_dead_in_the_water` (Shard) leashes the target, blocking Blink.
/// VPK `tidehunter_dead_in_the_water_Description`: "The hero is leashed while attached to the anchor."
/// Bug in `bota`: `systems/modifiers.rs:776-792` (`World::leashed`) omits `ModifierKind::DeadInTheWater`.
#[test]
fn tidehunter_dead_in_the_water_leashes_target_and_blocks_blink() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::TIDEHUNTER),
            (Team::Dire, HeroId::ANTIMAGE),
        ],
        false,
        true,
        25,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 14, true);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Aghanim's Shard

    let ditw = ability_slot(m.hero(0), "tidehunter_dead_in_the_water");
    let am = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: ditw,
            target: Target::Unit(am),
        },
    );
    m.advance(ms(833)); // cast + anchor projectile impact

    let am_pos_before = m.hero(1).pos;
    let blink = ability_slot(m.hero(1), "antimage_blink");
    let _ = m.try_order_reasons(
        1,
        Order::Cast {
            slot: blink,
            target: Target::Pos(am_pos_before + Vec2::from_ints(800, 0)),
        },
    );
    m.advance(ms(666));

    let moved = (m.hero(1).pos.x - am_pos_before.x).to_int().abs();
    assert_eq!(
        moved, 0,
        "Dota 7.42a: Dead in the Water must leash Anti-Mage and prevent Blink"
    );
}

/// H3-258 (M7): Break on Visage disables gaining new Gravekeeper's Cloak layers, NOT damage
/// reduction from existing layers (`visage_gravekeepers_cloak_Note3`: "Break does not disable
/// the bonuses from existing stacks.").
/// Bug in `bota`: `systems/visage.rs:909` sets `breakable: true`, removing DR from existing layers.
#[test]
fn visage_break_preserves_damage_reduction_of_existing_cloak_layers() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::VISAGE),
            (Team::Dire, HeroId::SHADOW_DEMON),
        ],
        false,
        true,
        26,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(500, 0), 18, true);
    m.cheat(1, Cheat::ToggleUpgrade { scepter: true }); // Demonic Purge applies Break without dealing upfront damage
    m.advance(secs(4.0)); // ensure 4 Cloak layers are stacked

    let purge = ability_slot(m.hero(1), "shadow_demon_demonic_purge");
    let purge_id = m.hero(1).abilities[usize::from(purge.0)].id;
    let visage = m.handle_of_seat(1, 0);
    m.order(
        1,
        Order::Cast {
            slot: purge,
            target: Target::Unit(visage),
        },
    );
    m.advance(ms(666));
    assert!(
        m.hero(0)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Ability(purge_id))),
        "precondition: Visage must be Broken by Scepter Demonic Purge (effects={:?})",
        m.hero(0).effects
    );

    let hp_before = m.hero(0).hp;
    m.cheat(
        0,
        Cheat::Damage {
            target: Target::None,
            amount: 200,
            kind: DamageKind::Pure,
        },
    );
    let dmg_taken = hp_before - m.hero(0).hp;
    // With 4 existing Cloak layers (80% DR), 200 Pure damage must deal ~40 damage (<= 80), NOT 200!
    // visage_gravekeepers_cloak level 4: 4 layers x 20 % = max_damage_reduction 80 %, so 200 Pure leaves 40 (= minimum_damage).
    assert_eq!(
        dmg_taken, 40,
        "Dota 7.42a: Break must NOT disable existing Gravekeeper's Cloak layers (took {dmg_taken} of 200 Pure)"
    );
}

/// I6-B22 (M8): `item_skadi` reduces attack speed by a percentage (`-25%`), not a flat `-25`.
/// Live Dota 7.42a Run 1: `as_before=3.98 -> as_skadi=2.985` (exact `0.75x`).
/// Bug in `bota`: `stats.rs:1703, 3867-3868` subtracts flat `25` from `now.attack_speed`.
#[test]
fn eye_of_skadi_reduces_attack_speed_by_percentage_not_flat_25() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        27,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 18, false);
    m.give(0, "item_skadi");
    m.give(1, "item_moon_shard");
    m.give(1, "item_moon_shard");

    let as_before = m.hero(1).attack_speed;
    assert!(
        as_before >= 350,
        "precondition: Axe with 2x Moon Shard must have high AS (got {as_before})"
    );
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    m.advance(secs(1.0));
    let as_after = m.hero(1).attack_speed;

    assert_whole(
        as_after,
        0.75 * f64::from(as_before),
        "Dota 7.42a: Eye of Skadi must reduce attack speed by 25% of the total, not a flat 25",
    );
}

/// H3-197 (M8): `tiny_grow` applies a 0.65 multiplier to attack speed.
#[test]
fn tiny_grow_reduces_attack_speed_by_percentage_not_flat_35() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::TINY), (Team::Dire, HeroId::AXE)],
        false,
        true,
        28,
    );
    m.prep(0, RIVER, 18, false);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 6, false);
    m.give(0, "item_moon_shard");
    m.give(0, "item_moon_shard");

    // Tiny has 85 base attack speed and zero natural Agility. Two Moon Shards add 280.
    let attack_speed = 85 + 2 * 140;
    assert_eq!(m.hero(0).attack_speed, attack_speed);
    let grow = ability_slot(m.hero(0), "tiny_grow");
    // Learn just Grow to keep Attribute Bonus from changing the Agility input.
    m.max_ability(0, "tiny_grow");
    assert_eq!(m.hero(0).abilities[usize::from(grow.0)].level, Some(3));
    assert_eq!(
        m.hero(0).attack_speed,
        attack_speed * 65 / 100,
        "the view truncates the exact 237.25 attack speed"
    );
}

/// H3-017 (M8): Allied `pugna_decrepify` amplifies BOTH incoming and OUTGOING heals (+25% at lvl 4).
/// Live Dota 7.42a Run 1: Decrepified ally casting Mekansm healed a non-Decrepified ally for 327
/// vs base 275. Bug in `bota`: `stats.rs:4881-4883` only applies `heal_amp_pct` to incoming heals.
#[test]
fn pugna_decrepify_amplifies_ally_outgoing_heal() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::PUGNA),
            (Team::Radiant, HeroId::LION),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        29,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 14, true);
    m.prep(2, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.prep(3, RIVER + Vec2::from_ints(1500, 0), 14, false);
    m.give(1, "item_mekansm");
    m.cheat(
        2,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );

    let decrep = ability_slot(m.hero(0), "pugna_decrepify");
    let lion = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: decrep,
            target: Target::Unit(lion),
        },
    );
    m.advance(ms(333));

    m.clear_facts();
    let mek = item_slot(m.hero(1), "item_mekansm");
    m.order(
        1,
        Order::Use {
            slot: mek,
            target: Target::None,
        },
    );
    m.advance(ms(66));

    let target_id = m.hero(2).id;
    let mekansm = item("item_mekansm");
    let healed: Vec<_> = m
        .all_facts(2)
        .iter()
        .filter_map(|event| match *event {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == target_id && id == mekansm => Some(amount),
            _ => None,
        })
        .collect();
    // Decrepify adds 25% outgoing healing to Mekansm’s 250. Heals report by truncation.
    assert_eq!(healed, [312]);
}

/// I6-B1 (M9): `item_refresher` cooldown pauses while in backpack (`CooldownPausedOutOfInventory=1`)
/// and `item_refresher_shard` shares that paused remaining cooldown.
/// Live Dota 7.42a Run 2: `ref_cd_start=179.71`, `ref_cd_after_1s_backpack=179.71`.
/// Bug in `bota`: `gear_clock.rs:64-68` ticks `seat.item_clocks` unconditionally while backpacked.
#[test]
fn refresher_orb_cooldown_pauses_in_backpack_for_shared_refresher_shard() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        false,
        true,
        30,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 18, false);
    m.give(0, "item_refresher");

    let ref_slot = item_slot(m.hero(0), "item_refresher");
    m.order(
        0,
        Order::Use {
            slot: ref_slot,
            target: Target::None,
        },
    );
    let cd_after_cast = m.hero(0).items[usize::from(ref_slot.0)]
        .expect("refresher")
        .cooldown_left;
    assert!(cd_after_cast > 3000, "precondition: Refresher on 180s CD");

    // Move Refresher Orb into backpack slot 6 and wait 10 seconds (300 ticks)
    m.order(
        0,
        Order::Swap {
            from: ref_slot,
            to: ItemSlot(6),
        },
    );
    m.advance(secs(10.0));

    // Give Refresher Shard -> its shared CD must match the PAUSED Orb CD, not 300 ticks lower!
    m.give(0, "item_refresher_shard");
    let shard_slot = item_slot(m.hero(0), "item_refresher_shard");
    let shard_cd = m.hero(0).items[usize::from(shard_slot.0)]
        .expect("shard")
        .cooldown_left;
    let orb_cd = m.hero(0).items[6].expect("orb in bp").cooldown_left;

    // The orb's cooldown stays paused in the backpack; the shard takes that value and then ticks down in the main inventory
    // for the single step since it was given (Dota run: orb 179.8 s paused, shard 179.6 s 0.2 s after).
    assert!(
        orb_cd >= cd_after_cast.saturating_sub(3) && orb_cd >= shard_cd && (orb_cd - shard_cd) <= 3,
        "Dota 7.42a: Refresher Shard must share the paused Refresher Orb CD (after_cast={cd_after_cast}, orb_in_bp={orb_cd}, shard={shard_cd})"
    );
}

/// I6-B8 (M9): `AbilitySharedCooldown` (`atos`) must synchronize cooldown between `item_rod_of_atos`
/// and `item_gungir` (Gleipnir) even when Gleipnir is obtained/pulled after Atos is cast.
/// Live Dota 7.42a Run 3: `atos_cd=17.4`, `gleip_in_bp_cd=17.71`.
/// Bug in `bota`: `gear.rs:1107` skips `owe_wait` when `def.shared_wait == false`.
#[test]
fn rod_of_atos_shares_cooldown_with_newly_acquired_gleipnir() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        false,
        true,
        31,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.give(0, "item_rod_of_atos");

    let atos = item_slot(m.hero(0), "item_rod_of_atos");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Use {
            slot: atos,
            target: Target::Unit(axe),
        },
    );
    m.advance(ms(66));
    assert!(
        m.hero(0).items[usize::from(atos.0)]
            .expect("atos")
            .cooldown_left
            > 300,
        "precondition: Atos on cooldown"
    );

    m.give(0, "item_gungir");
    let gleip = item_slot(m.hero(0), "item_gungir");
    let gleip_cd = m.hero(0).items[usize::from(gleip.0)]
        .expect("gleipnir")
        .cooldown_left;
    let atos_cd = m.hero(0).items[usize::from(atos.0)]
        .expect("atos")
        .cooldown_left;
    assert_eq!(
        gleip_cd, atos_cd,
        "Dota 7.42a: Gleipnir shares AbilitySharedCooldown 'atos' with Rod of Atos"
    );
}

/// I6-B31 (M9): (1) Linken's Sphere Transfer duration equals effective CD with CDR (`11.2s` with
/// Octarine Core); (2) passive block puts ALL Linken's Spheres carried by the hero on cooldown.
/// Live Dota 7.42a Run 3: `linkens_transfer_dur_octarine=11.2`, `two_linkens_s0_cd=13.61, s1_cd=13.7`.
/// Bug in `bota`: `item_wave_c.rs:1076-1086` puts only the first Linken's Sphere on CD.
#[test]
fn linkens_sphere_passive_block_puts_second_sphere_on_cooldown() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LION)],
        false,
        true,
        32,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 14, true);
    m.give(0, "item_sphere");
    m.give(0, "item_sphere");

    let voodoo = ability_slot(m.hero(1), "lion_voodoo");
    let axe = m.handle_of_seat(1, 0);
    m.order(
        1,
        Order::Cast {
            slot: voodoo,
            target: Target::Unit(axe),
        },
    );
    m.advance(ms(166));

    let s0_cd = m.hero(0).items[0].expect("sphere 0").cooldown_left;
    let s1_cd = m.hero(0).items[1].expect("sphere 1").cooldown_left;
    assert!(s0_cd > 0, "precondition: first Linken's Sphere blocked Hex");
    assert!(
        s1_cd > 0,
        "Dota 7.42a: Passive Linken's block must put BOTH Linken's Spheres on cooldown (s0_cd={s0_cd}, s1_cd={s1_cd})"
    );
}

/// I7-B12 (M9): cancelling an `item_tpscroll` channel does NOT refund the scroll. Live Dota 7.42a
/// Run 1: `tp_charges: 2 -> 1` after cancel. The scroll stays in its slot, charged, while it is
/// read and is spent when the channel ends.
#[test]
fn tp_scroll_is_spent_when_a_cancelled_channel_ends() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        false,
        true,
        33,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(1500, 0), 10, false);
    m.give(0, "item_tpscroll");
    m.give(0, "item_tpscroll");

    let charges_before = m
        .hero(0)
        .town_portal
        .expect("precondition: TP scroll in dedicated slot")
        .charges
        .expect("TP charges");
    assert!(charges_before >= 2, "precondition: >=2 TP scrolls");

    // Start channeling TP to a Radiant tower, then cancel after 5 ticks
    let tower_id = m
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower)
        .expect("precondition: Radiant tower exists")
        .id;
    let tower_at = m
        .view(0)
        .unit(tower_id)
        .expect("precondition: Radiant tower in view")
        .pos;
    m.face_toward(0, tower_at);
    m.order(
        0,
        Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(tower_id),
        },
    );
    m.advance(ms(166));
    assert_ne!(
        m.hero(0).statuses.bits & StatusFlags::CHANNELLING,
        0,
        "precondition: Axe must be channeling TP"
    );
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    m.advance(ms(66));

    let charges_after = m.hero(0).town_portal.and_then(|tp| tp.charges).unwrap_or(0);
    assert_eq!(
        charges_after,
        charges_before - 1,
        "Dota 7.42a: Cancelling a TP Scroll channel must still consume 1 scroll (before={charges_before}, after={charges_after})"
    );
}

/// H3-253 (M9): `viper_viper_strike` (lvl 1: 70 dps over 6s) must deal all 6 damage ticks (420
/// raw / ~315 after 25% base MR), not 5 ticks. Live Dota 7.42a Run 2 confirmed 6 ticks.
/// Bug in `bota`: `world.rs:1844, 1864` expires the modifier in `tick_gear` before `tick_modifiers`
/// emits the 6th tick on `T + 180`.
#[test]
fn viper_strike_deals_all_six_damage_ticks_over_six_seconds() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::VIPER), (Team::Dire, HeroId::AXE)],
        false,
        true,
        34,
    );
    m.prep(0, RIVER, 6, false);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 20, false);
    let vs = ability_slot(m.hero(0), "viper_viper_strike");
    m.cheat(0, Cheat::LearnAbility { slot: vs.0 });
    m.advance(ms(33));

    let vs_id = m.hero(0).abilities[usize::from(vs.0)].id;
    let axe = m.handle_of_seat(0, 1);
    m.clear_facts();
    m.order(
        0,
        Order::Cast {
            slot: vs,
            target: Target::Unit(axe),
        },
    );
    m.advance(ms(7333)); // 7.3s > projectile flight + full 6s duration

    let ticks = m
        .all_facts(0)
        .iter()
        .filter(|e| {
            matches!(
                e,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    amount,
                    ..
                } if *target == axe && *ab == vs_id && *amount > 0
            )
        })
        .count();
    assert_eq!(
        ticks, 6,
        "Dota 7.42a: Viper Strike (6s duration, 1s interval) must emit 6 damage ticks, not 5 (got {ticks})"
    );
}

/// I6-B14 & I6-B29 (M10): `item_shadow_amulet` fade IS basic-dispellable, while `item_soul_ring`
/// buff is NOT dispellable. Live Dota 7.42a Run 1: `amulet: true -> false`, `soulring: true -> true`.
/// Bug in `bota`: `bota_core/src/effect.rs:334, 353` inverted both (`buff(211)` vs `fleeting(192)`).
#[test]
fn shadow_amulet_is_dispellable_and_soul_ring_is_undispellable() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        false,
        true,
        35,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(0, 150), 14, false);
    // Keep Lion 550u away (outside melee auto-acquisition, inside Nullifier's 900u cast range).
    m.prep(2, RIVER + Vec2::from_ints(550, 0), 14, false);
    m.give(0, "item_soul_ring");
    m.give(1, "item_shadow_amulet");
    m.give(2, "item_nullifier");
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    m.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    m.order(
        2,
        Order::Move {
            target: Target::None,
        },
    );

    // Ally Axe casts Shadow Amulet on Sven (avoids the separate self-reveal bug in actions.rs:1745
    // so this test strictly isolates the inverted dispellability flags in effect.rs:334,353).
    let sr = item_slot(m.hero(0), "item_soul_ring");
    m.order(
        0,
        Order::Use {
            slot: sr,
            target: Target::None,
        },
    );
    let am = item_slot(m.hero(1), "item_shadow_amulet");
    let sven_from_ally = m.handle_of_seat(1, 0);
    m.order(
        1,
        Order::Use {
            slot: am,
            target: Target::Unit(sven_from_ally),
        },
    );
    m.advance(ms(66));

    let sr_id = item_id("item_soul_ring");
    assert!(
        m.hero(0)
            .effects
            .iter()
            .any(|e| e.id == EffectId::SHADOW_AMULET_FADE),
        "precondition: Shadow Amulet fade active (effects={:?})",
        m.hero(0).effects
    );
    assert!(
        m.hero(0)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Item(sr_id))),
        "precondition: Soul Ring buff active"
    );

    // Enemy casts Nullifier (continuous basic enemy dispel) on Sven
    let nullifier = item_slot(m.hero(2), "item_nullifier");
    let sven = m.handle_of_seat(2, 0);
    m.order(
        2,
        Order::Use {
            slot: nullifier,
            target: Target::Unit(sven),
        },
    );
    m.advance(ms(666));

    let amulet_left = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.id == EffectId::SHADOW_AMULET_FADE);
    let soulring_left = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(sr_id)));

    assert!(
        !amulet_left && soulring_left,
        "Dota 7.42a: Basic dispel must remove Shadow Amulet fade and keep Soul Ring buff (amulet_left={amulet_left}, soulring_left={soulring_left})"
    );
}

/// H3-049 (M10): `ringmaster_the_box` (Escape Act) has `SpellDispellableType = SPELL_DISPELLABLE_YES`.
/// Live Dota 7.42a Run 3: `modifier_ringmaster_the_box_buff` was removed by basic enemy dispel.
/// Bug in `bota`: `systems/ringmaster.rs:409` hardcodes `dispel: Dispel::No`.
#[test]
fn ringmaster_the_box_is_removable_by_basic_enemy_dispel() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::RINGMASTER),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::ORACLE),
        ],
        false,
        true,
        36,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 14, false);
    m.prep(2, RIVER + Vec2::from_ints(300, 0), 14, true);

    let box_slot = ability_slot(m.hero(0), "ringmaster_the_box");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: box_slot,
            target: Target::Unit(axe),
        },
    );
    m.advance(ms(833));
    assert!(
        m.hero(1)
            .effects
            .iter()
            .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT),
        "precondition: Axe must have Escape Act active (effects={:?})",
        m.hero(1).effects
    );

    // Escape Act makes the boxed hero untargetable by direct unit-target casts, so deliver
    // a basic enemy AoE dispel via Oracle's Fortune's End on adjacent Ringmaster (120u away).
    let fortunes_end = ability_slot(m.hero(2), "oracle_fortunes_end");
    let rm_from_dire = m.handle_of_seat(2, 0);
    m.order(
        2,
        Order::Cast {
            slot: fortunes_end,
            target: Target::Unit(rm_from_dire),
        },
    );
    m.advance(ms(400));
    // Release channel immediately so the AoE dispel projectile flies and hits Ringmaster + boxed Axe.
    m.order(
        2,
        Order::Move {
            target: Target::None,
        },
    );
    m.advance(ms(833));

    let box_still_on = m
        .hero(1)
        .effects
        .iter()
        .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT);
    assert!(
        !box_still_on,
        "Dota 7.42a: Ringmaster Escape Act must be removable by basic enemy dispel (Fortune's End AoE)"
    );
}

/// I7-B05 (M10): `item_stormcrafter` Bottled Lightning MUST NOT zap invisible enemies.
/// Live Dota 7.42a Run 1: `visible_enemy_took_dmg=65`, `invis_enemy_took_dmg=0`.
/// Bug in `bota`: `neutral_items_rt.rs:1533` calls `area_enemies` without `NO_INVIS` / `FOW_VISIBLE`.
#[test]
fn stormcrafter_does_not_zap_invisible_enemy() {
    let mut m = ParityWire::with_neutral_artifact_seeded(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        0,
        3,
        "item_stormcrafter",
        false, // real visibility (no AllVision)
    );
    m.prep(0, RIVER, 14, false);
    // Use Bounty Hunter Shadow Walk (exempt from actions.rs:1745 item self-reveal bug) to enter
    // real invisibility outside combat range, then stand inside Stormcrafter's 700u zap radius.
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 14, true);

    let ww = ability_slot(m.hero(1), "bounty_hunter_wind_walk");
    m.order(
        1,
        Order::Cast {
            slot: ww,
            target: Target::None,
        },
    );
    m.advance(ms(1166)); // Shadow Walk fade elapsed -> Bounty Hunter is invisible
    m.place(1, RIVER + Vec2::from_ints(300, 0));
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    m.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    assert_ne!(
        m.hero(1).statuses.bits & StatusFlags::INVISIBLE,
        0,
        "precondition: Dire Bounty Hunter must be invisible"
    );

    let sc_id = item_id("item_stormcrafter");
    m.clear_facts();
    m.advance(secs(7.0)); // 7 seconds (> 6s Stormcrafter interval)

    let zapped = m.all_facts(1).iter().any(|e| {
        matches!(
            e,
            EventKind::Damaged {
                inflictor: Some(Inflictor::Item(it)),
                ..
            } if *it == sc_id
        )
    });
    assert!(
        !zapped,
        "Dota 7.42a: Stormcrafter Bottled Lightning must NOT zap invisible enemies"
    );
}

/// I6-B4 & I6-B5 (M11): `item_riftshadow_prism` spawns a FULL-HP **strong illusion** that
/// survives instant-kill Hex. Live Dota 7.42a Run 1: `caster_hp=650/1300`, `illu_hp=1300/1300`,
/// `is_strong_illusion=true`, `survived_hex=true`.
/// Bug in `bota`: `neutral_items_rt.rs:1261` uses `copy_hp_mana: true` and `illusion.rs:157`
/// hardcodes `strong: false`.
#[test]
fn riftshadow_prism_spawns_full_hp_strong_illusion_surviving_hex() {
    let mut m = ParityWire::with_neutral_artifact_seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::LION)],
        0,
        4,
        "item_riftshadow_prism",
        true,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, true);
    m.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 100,
        },
    );

    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    m.advance(ms(100));

    let illu = m
        .view(0)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::Hero
                && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
        })
        .expect("precondition: Riftshadow Prism illusion spawned")
        .clone();

    assert_eq!(
        illu.hp, illu.max_hp,
        "Dota 7.42a: Riftshadow Prism must spawn a FULL-HP illusion (got {}/{})",
        illu.hp, illu.max_hp
    );

    let voodoo = ability_slot(m.hero(1), "lion_voodoo");
    let real_sven_from_dire = m.handle_of_seat(1, 0);
    let illu_from_dire = m
        .view(1)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant && u.kind == UnitKind::Hero && u.id != real_sven_from_dire
        })
        .expect("illusion visible to Dire")
        .id;
    m.order(
        1,
        Order::Cast {
            slot: voodoo,
            target: Target::Unit(illu_from_dire),
        },
    );
    m.advance(ms(166));

    let still_alive = m.view(0).unit(illu.id).is_some_and(|u| u.hp > 0);
    assert!(
        still_alive,
        "Dota 7.42a: Riftshadow Prism creates a Strong Illusion that must survive Hex"
    );
}

/// I6-B9 (M11): `item_royale_with_cheese` (Block of Cheese) grants a `500` all-damage barrier
/// (`modifier_item_royale_with_cheese`) for 5 minutes.
/// Live Dota 7.42a Run 1: `cheese_has_mod=true`, `cheese_hp_lost_from_300_pure=0`.
/// Bug in `bota`: `lotus.rs:203-229` only restores HP/MP and grants no shield.
#[test]
fn royale_with_cheese_grants_500_damage_barrier() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        false,
        true,
        37,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 14, false);
    m.give(0, "item_royale_with_cheese");

    let cheese = item_slot(m.hero(0), "item_royale_with_cheese");
    m.order(
        0,
        Order::Use {
            slot: cheese,
            target: Target::None,
        },
    );
    m.advance(ms(66));

    let hp_before = m.hero(0).hp;
    m.cheat(
        0,
        Cheat::Damage {
            target: Target::None,
            amount: 300,
            kind: DamageKind::Pure,
        },
    );
    assert_eq!(
        m.hero(0).hp,
        hp_before,
        "Dota 7.42a: Block of Cheese 500 Savory Shield must absorb 300 Pure damage completely (before={hp_before}, after={})",
        m.hero(0).hp
    );
}

/// I6-B10 & I6-B11 (M11): `item_seeds_of_serenity` Verdurous Dale grants an HP-regen aura of
/// `3 + 25%` of caster HP/s (reflected in `hp_regen`).
/// Live Dota 7.42a Run 1: caster 70.53 HP/s -> ally gained `+20.63 HP/s` (`3 + 0.25 * 70.53`).
/// Bug in `bota`: `neutral_items_rt.rs:817-826, 1323-1350` divides `hp_regen` (already HP/tick)
/// by 30 a second time (30x too small) and uses direct `heal_from` instead of a regen aura.
#[test]
fn seeds_of_serenity_grants_25pct_caster_hp_regen_aura() {
    let mut m = ParityWire::with_neutral_artifact_seeded(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::SVEN),
        ],
        0,
        1,
        "item_seeds_of_serenity",
        true,
    );
    m.prep(0, RIVER, 18, false);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 1, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 10, false);
    m.give(0, "item_heart");
    m.give(0, "item_heart");
    m.advance(ms(66));

    let caster_regen = m.hero(0).hp_regen;
    assert!(
        caster_regen >= Fixed::from_int(50),
        "precondition: caster with 2x Heart must have >=50 HP/s regen (got {caster_regen})"
    );
    let ally_regen_before = m.hero(1).hp_regen;
    let ally_pos = m.hero(1).pos;

    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Pos(ally_pos),
        },
    );
    m.advance(ms(166));

    let ally_regen_delta = m.hero(1).hp_regen - ally_regen_before;
    // Expected: 3 + 25% of >=50 HP/s >= 15.5 HP/s reflected in ally hp_regen aura!
    assert!(
        ally_regen_delta >= Fixed::from_int(14),
        "Dota 7.42a: Seeds of Serenity must grant 3 + 25% of caster HP/s ({caster_regen}) as HP regen aura (got ally hp_regen delta={ally_regen_delta})"
    );
}

/// I7-B04 (M11): `item_stonefeather_satchel` (Pound of Feathers / Rocks) scales self-cast
/// Force Staff forced-movement distance by ±30% (`780u` vs `420u` vs base `600u`).
/// Live Dota 7.42a Run 2 confirmed toggle changes self Force Staff distance dramatically.
/// Bug in `bota`: `item_wave_c.rs:651-659` gates `knockback_resist_bp` behind `if enemy_push`.
#[test]
fn stonefeather_satchel_scales_self_force_staff_distance() {
    let mut m = ParityWire::with_neutral_artifact_seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        0,
        1,
        "item_stonefeather_satchel",
        true,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(1500, 0), 14, false);
    m.give(0, "item_force_staff");

    let fs = item_slot(m.hero(0), "item_force_staff");
    let lion = m.handle_of_seat(0, 0);
    let p0 = m.hero(0).pos;
    m.order(
        0,
        Order::Use {
            slot: fs,
            target: Target::Unit(lion),
        },
    );
    m.advance(ms(833));
    let dist_mode_1 = dist_exact(m.hero(0).pos, p0);

    // Reset position, toggle Stonefeather Satchel to the other mode, and Force Staff self again
    m.place(0, RIVER);
    m.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    );
    m.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    m.advance(ms(66));
    let p1 = m.hero(0).pos;
    m.order(
        0,
        Order::Use {
            slot: fs,
            target: Target::Unit(lion),
        },
    );
    m.advance(ms(833));
    let dist_mode_2 = dist_exact(m.hero(0).pos, p1);

    // Force Staff pushes 600; Feathers +30 %, Rocks -30 %.
    assert_float(
        dist_mode_1,
        780.0,
        "Stonefeather Feathers Force Staff distance",
    );
    assert_float(
        dist_mode_2,
        420.0,
        "Stonefeather Rocks Force Staff distance",
    );
}

/// H3-007 (M12): `pudge_dismember` Aghanim's Shard ally-swallow was removed in patch 7.38.
/// Live Dota 7.42a Run 1: `pudge_shard_swallowed_ally = false`.
/// Bug in `bota`: `systems/pudge.rs:101-129` and `upgrades.rs:106-109` still swallow allied heroes.
#[test]
fn pudge_shard_dismember_cannot_swallow_allied_hero() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::PUDGE),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        38,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 14, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 14, false);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard

    let dismember = ability_slot(m.hero(0), "pudge_dismember");
    let ally = m.handle_of_seat(0, 1);
    let _ = m.try_order_reasons(
        0,
        Order::Cast {
            slot: dismember,
            target: Target::Unit(ally),
        },
    );
    m.advance(secs(0.5));

    let swallowed = m
        .hero(1)
        .effects
        .iter()
        .any(|e| e.id == EffectId::PUDGE_SWALLOW_HIDE);
    assert!(
        !swallowed,
        "Dota 7.42a: Pudge Shard Dismember ally-swallow was removed in 7.38 and must NOT swallow allies"
    );
}

/// H3-016 (M12): `pugna_life_drain` has `health_to_mana_rate = 0` in 7.42a: draining a full-HP
/// low-mana ally neither restores ally mana nor deals self-damage to Pugna.
/// Live Dota 7.42a Run 1: `pugna_self_dmg_on_full_hp_ally = 0`, `ally_mana` unchanged.
/// Bug in `bota`: `systems/pugna.rs:630-670` still overflows into mana and damages Pugna.
#[test]
fn pugna_life_drain_on_full_hp_ally_does_not_restore_mana_or_self_damage() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::PUGNA),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        39,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(200, 0), 18, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 14, false);
    // Let spawn Fountain rejuvenation linger expire before zeroing Axe's mana.
    m.advance(secs(3.1));
    m.cheat(
        1,
        Cheat::SetPools {
            health: 100,
            mana: 0,
        },
    );
    let pugna_hp_before = m.hero(0).hp;
    let ally_mana_before = m.hero(1).mana;

    let drain = ability_slot(m.hero(0), "pugna_life_drain");
    let ally = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: drain,
            target: Target::Unit(ally),
        },
    );
    m.advance(secs(1.5)); // 1.5s of channeling

    let self_dmg = pugna_hp_before - m.hero(0).hp;
    let mana_gained = m.hero(1).mana - ally_mana_before;
    assert!(
        self_dmg <= 0 && mana_gained <= 15,
        "Dota 7.42a: Life Drain (health_to_mana_rate=0) on a full-HP ally must NOT damage Pugna or restore mana (self_dmg={self_dmg}, mana_gained={mana_gained})"
    );
}

/// H3-105 (M12): `skywrath_mage_arcane_bolt` Aghanim's Scepter no longer fires an extra bolt
/// (extra bolts moved to Aghanim's Shard in 7.36). Live Dota 7.42a Run 2: `se1_dmg=351, se2_dmg=0`.
/// Bug in `bota`: `systems/skywrath_mage.rs:146` still adds `+ usize::from(self.has_scepter(caster))`.
#[test]
fn skywrath_mage_scepter_without_shard_fires_only_one_arcane_bolt() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::SKYWRATH_MAGE),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        40,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(300, 0), 14, false);
    m.prep(2, RIVER + Vec2::from_ints(300, 150), 14, false);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true }); // Scepter ONLY (no Shard)

    let sec_hp_before = m.hero(2).hp;
    let bolt = ability_slot(m.hero(0), "skywrath_mage_arcane_bolt");
    let axe = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: bolt,
            target: Target::Unit(axe),
        },
    );
    m.advance(ms(1333));

    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: primary Arcane Bolt must hit Axe"
    );
    assert_eq!(
        m.hero(2).hp,
        sec_hp_before,
        "Dota 7.42a: Scepter without Shard must NOT fire a second Arcane Bolt (secondary hp before={sec_hp_before}, after={})",
        m.hero(2).hp
    );
}

/// H3-137 (M12): Killing an enemy hero with Level 1 `sniper_assassinate` resets its cooldown to 0.
/// Live Dota 7.42a Run 2: `sniper_lvl1_kill_alive=false, sniper_lvl1_cd_after_kill=0`.
/// Bug in `bota`: `systems/sniper.rs:451-455` subtracts stale KV `[0, 5, 10]` leaving full 20s CD at lvl 1.
#[test]
fn sniper_level_1_assassinate_kill_resets_cooldown_to_zero() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::LION)],
        false,
        true,
        41,
    );
    m.prep(0, RIVER, 6, false);
    m.prep(1, RIVER + Vec2::from_ints(400, 0), 1, false);
    let ass = ability_slot(m.hero(0), "sniper_assassinate");
    m.cheat(0, Cheat::LearnAbility { slot: ass.0 });
    m.cheat(
        1,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );

    let lion = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Cast {
            slot: ass,
            target: Target::Unit(lion),
        },
    );
    m.advance(ms(2666));

    assert!(!m.is_alive(1), "precondition: Assassinate must kill Lion");
    let cd_left = m.hero(0).abilities[usize::from(ass.0)].cooldown_left;
    assert_eq!(
        cd_left, 0,
        "Dota 7.42a: Killing a hero with Level 1 Assassinate must reset cooldown to 0 (got {cd_left} ticks)"
    );
}

/// I7-B30 (M12): Multiple copies of `item_voodoo_mask` stack Spell Lifesteal additively in 7.42
/// (`DOTA_Patch_7_42_General_Global_Mechanics_36`, live Dota 7.42a Run 2: `1mask=83`, `2masks=147`).
/// Bug in `bota`: `bota_core/src/item.rs:2100-2106` uses `by: By::Item`, ignoring the 2nd mask.
#[test]
fn two_voodoo_masks_stack_spell_lifesteal_additively() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        42,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(0, 500), 18, true);
    m.prep(2, RIVER + Vec2::from_ints(250, 0), 25, false);
    m.prep(3, RIVER + Vec2::from_ints(250, 500), 25, false);
    m.give(0, "item_voodoo_mask");
    m.give(1, "item_voodoo_mask");
    m.give(1, "item_voodoo_mask");
    m.give(2, "item_heart");
    m.give(3, "item_heart");
    m.cheat(
        0,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );
    m.cheat(
        1,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );

    let l0_b = m.hero(0).hp;
    let l1_b = m.hero(1).hp;
    let lag0 = ability_slot(m.hero(0), "lina_laguna_blade");
    let lag1 = ability_slot(m.hero(1), "lina_laguna_blade");
    let a2 = m.handle_of_seat(0, 2);
    let a3 = m.handle_of_seat(1, 3);
    m.order(
        0,
        Order::Cast {
            slot: lag0,
            target: Target::Unit(a2),
        },
    );
    m.order(
        1,
        Order::Cast {
            slot: lag1,
            target: Target::Unit(a3),
        },
    );
    m.advance(ms(833));

    let heal_1 = m.hero(0).hp - l0_b;
    let heal_2 = m.hero(1).hp - l1_b;
    assert!(
        heal_1 > 50,
        "precondition: 1x Voodoo Mask must spell lifesteal from Laguna Blade (got {heal_1})"
    );
    assert!(
        heal_2 >= heal_1 + 50,
        "Dota 7.42a: Two Voodoo Masks must stack additively (30% vs 15%; heal_1={heal_1}, heal_2={heal_2})"
    );
}

/// I7-B18 (M12): `item_urn_of_shadows` grants charges to ALL allied Urn holders simultaneously
/// alongside 1 Spirit Vessel holder (patch 7.40, live Dota 7.42a Run 2: `u2_ch=2, v3_ch=2`).
/// Bug in `bota`: `item_wave_d.rs:289-325` picks only one winner and lets Vessel starve Urn.
#[test]
fn urn_of_shadows_and_spirit_vessel_both_gain_charges_on_same_kill() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::PUCK),
        ],
        false,
        true,
        43,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(100, 0), 10, false);
    m.prep(2, RIVER + Vec2::from_ints(200, 0), 10, false);
    m.prep(3, RIVER + Vec2::from_ints(300, 0), 10, false);
    m.give(0, "item_urn_of_shadows");
    m.give(1, "item_urn_of_shadows");
    m.give(2, "item_spirit_vessel");

    let puck = m.handle_of_seat(0, 3);
    m.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(puck),
        },
    );
    m.advance(ms(66));

    let u0 = m.hero(0).items[usize::from(item_slot(m.hero(0), "item_urn_of_shadows").0)]
        .expect("u0")
        .charges
        .unwrap_or(0);
    let u1 = m.hero(1).items[usize::from(item_slot(m.hero(1), "item_urn_of_shadows").0)]
        .expect("u1")
        .charges
        .unwrap_or(0);
    let v2 = m.hero(2).items[usize::from(item_slot(m.hero(2), "item_spirit_vessel").0)]
        .expect("v2")
        .charges
        .unwrap_or(0);

    assert!(
        u0 > 0 && u1 > 0 && v2 > 0,
        "Dota 7.42a: All allied Urns AND the nearest Spirit Vessel must gain charges (u0={u0}, u1={u1}, v2={v2})"
    );
}

/// I7-B33 (M12): Observer Ward double-click protection rejects planting a 2nd allied Observer
/// Ward within 300 units within 1.0s (patch 7.40, live Dota 7.42a Run 1: `obs2_charges=1`).
/// Bug in `bota`: `ward.rs:51-56` has no 300u / 1.0s same-team ward proximity guard.
#[test]
fn observer_ward_blocks_second_allied_ward_within_300_units_and_1_second() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::LION),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        false,
        true,
        44,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(0, 100), 10, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 10, false);
    m.give(0, "item_ward_observer");
    m.give(1, "item_ward_observer");

    let w0 = item_slot(m.hero(0), "item_ward_observer");
    let w1 = item_slot(m.hero(1), "item_ward_observer");
    m.order(
        0,
        Order::Use {
            slot: w0,
            target: Target::Pos(RIVER + Vec2::from_ints(200, 0)),
        },
    );
    m.advance(ms(66));
    let _ = m.try_order_reasons(
        1,
        Order::Use {
            slot: w1,
            target: Target::Pos(RIVER + Vec2::from_ints(250, 0)),
        },
    );
    m.advance(ms(66));

    let planted = m
        .view(0)
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
        .count();
    assert_eq!(
        planted, 1,
        "Dota 7.42a: Planting a 2nd allied Observer Ward 50u away within 1s must be rejected (planted={planted})"
    );
}

/// I6-B28 (Local): `item_solar_crest` passive `+25` MS uses `MOVESPEED_BONUS_CONSTANT` and
/// stacks with `item_wind_lace` (`+15` MS). Live Dota 7.42a Run 1: `ms_crest=350 -> +lace=365`.
/// Bug in `bota`: `item_mechanics.rs:2896` puts Solar Crest's MS in non-stacking `lace_speed`.
#[test]
fn solar_crest_passive_move_speed_stacks_with_wind_lace() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        false,
        true,
        45,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(1500, 0), 10, false);
    m.give(0, "item_solar_crest");
    let ms_crest = m.hero(0).move_speed;
    m.give(0, "item_wind_lace");
    let ms_both = m.hero(0).move_speed;

    assert_eq!(
        ms_both,
        ms_crest + Fixed::from_int(15),
        "Dota 7.42a: Solar Crest passive +25 MS must stack with Wind Lace +15 MS (crest={ms_crest}, both={ms_both})"
    );
}

/// I6-B31 part 1 (M9): `item_sphere` Transfer Spellblock buff duration equals effective cooldown
/// after CDR (Octarine Core 20% CDR: `14s * 0.80 = 11.2s` = 336 ticks).
/// Live Dota 7.42a Run 3: `linkens_transfer_dur_octarine = 11.2`.
/// Bug in `bota`: `item_mechanics.rs:3805` hardcodes static `block_cooldown` (`420` ticks = 14s).
#[test]
fn linkens_sphere_transfer_duration_scales_with_octarine_cdr() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::LION),
        ],
        false,
        true,
        46,
    );
    m.prep(0, RIVER, 14, false);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 14, false);
    m.prep(2, RIVER + Vec2::from_ints(1500, 0), 14, false);
    m.give(0, "item_sphere");
    m.give(0, "item_octarine_core");

    let sp = item_slot(m.hero(0), "item_sphere");
    let ally = m.handle_of_seat(0, 1);
    m.order(
        0,
        Order::Use {
            slot: sp,
            target: Target::Unit(ally),
        },
    );
    m.advance(ms(33));

    let buff = m
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == EffectId::SPHERE_TARGET)
        .expect("precondition: ally received Transfer Spellblock");
    let total = buff.ticks_total.or(buff.ticks_left).unwrap_or(0);
    // 11.2s = 336 ticks (vs un-scaled 14.0s = 420 ticks)
    assert!(
        total <= 360,
        "Dota 7.42a: Transfer Spellblock duration with Octarine Core must scale to ~11.2s (336 ticks), not 14s (got {total} ticks)"
    );
}

/// I6-B17 (M11): `item_shivas_guard` Arctic Blast grants `800`-radius flying vision around the
/// caster for 2.0s in Dota 7.42a, revealing enemies across terrain/high-ground.
#[test]
fn shivas_guard_arctic_blast_grants_flying_vision_up_river_bank() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LION)],
        false,
        false, // real fog of war!
        48,
    );
    // Low mid river (tier 0) -> high Dire bank (tier 1), 480u apart (< 800 flying vision radius,
    // blocked by uphill terrain for ground vision — same coordinates as tests/world_mechanics/misses.rs)
    let low_river = Vec2::from_ints(8814, 9200);
    let high_bank = Vec2::from_ints(9214, 9470);
    m.prep(0, low_river, 14, false);
    m.prep(1, high_bank, 14, false);
    m.give(0, "item_shivas_guard");
    m.advance(ms(100));

    assert!(
        m.hero_as(0, 1).is_none(),
        "precondition: Dire Lion up the river bank must be hidden in fog before Arctic Blast"
    );

    let shiva = item_slot(m.hero(0), "item_shivas_guard");
    m.order(
        0,
        Order::Use {
            slot: shiva,
            target: Target::None,
        },
    );
    m.advance(ms(166));

    assert!(
        m.hero_as(0, 1).is_some(),
        "Dota 7.42a: Shiva's Guard Arctic Blast must grant 800-radius flying vision revealing uphill enemies in fog"
    );
}
