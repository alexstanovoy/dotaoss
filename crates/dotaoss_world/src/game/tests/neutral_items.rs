//! End-to-end tests for Dota 7.42 neutral items (Step 1: server mechanic, off by default).

use dotaoss_core::{item_by_key, item_def};
use dotaoss_proto::{
    Cheat, Fixed, HeroId, ItemId, Order, RejectReason, SlotId, Target, Team, Vec2,
};

use super::local::mid_config;
use super::support::{picks, run};
use crate::game::{Command, Entity, Event, World};

pub const RADIANT: SlotId = SlotId::of::<0>();
pub const DIRE: SlotId = SlotId::of::<1>();

pub fn duel_world(enabled: bool, stream: u64) -> World {
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.neutral_items = enabled;
    cfg.stream = stream;
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.settle();
    world
}

fn cmd(slot: SlotId, order: Order) -> Command {
    Command::unit(slot, None, order, dotaoss_proto::QueueMode::Now, 0)
}

pub fn give(world: &mut World, slot: SlotId, order: Order) -> Vec<Event> {
    assert_eq!(world.validate_order(slot, None, &order), Ok(()));
    world.advance_trusted(&[cmd(slot, order).into()])
}

pub fn hero_of(world: &World, slot: SlotId) -> Entity {
    world.seat(slot).and_then(|s| s.unit).expect("hero unit")
}

pub fn cheat(world: &mut World, slot: SlotId, cheat: Cheat) -> Vec<Event> {
    assert_eq!(world.validate_cheat(slot, None, &cheat), Ok(()));
    world.advance_trusted(&[Command::cheat(slot, None, cheat, 0).into()])
}

pub fn start_game(world: &mut World) {
    cheat(world, RADIANT, Cheat::StartGame);
}

pub fn grant_madstone(world: &mut World, slot: SlotId, amount: u16) {
    cheat(
        world,
        slot,
        Cheat::Madstone {
            amount: dotaoss_proto::CheatMadstone::new(amount).expect("madstone within bounds"),
        },
    );
}

#[test]
fn every_new_neutral_item_and_level_propagates_its_carried_stats_to_the_hero() {
    let dummy_art = item_by_key("item_chipped_vest").expect("chipped vest");
    // Check all 66 newly imported neutral items (ItemId 164..=229) across every carried level on
    // both a ranged hero (Shadow Fiend) and a melee hero (Pudge), at both day and night.
    for raw_id in 164u16..=229 {
        let id = ItemId(raw_id);
        let def = item_def(id).unwrap_or_else(|| panic!("ItemId({raw_id}) must exist"));
        assert!(
            dotaoss_core::is_neutral_item(id),
            "{} ({raw_id}) must belong to NEUTRAL_CRAFTING",
            def.key
        );
        let levels = def.carried_levels.len().max(1) as u8;
        for (hero_id, ranged) in [(HeroId::SHADOW_FIEND, true), (HeroId::PUDGE, false)] {
            for level in 1..=levels {
                let carried = def.carried_at(ranged, level);
                let mut world = World::new(&crate::KITS);
                // Shift clock to night when verifying night_vision so Stats.vision reads night.
                if carried.night_vision != 0 {
                    let now = world.time_of_day();
                    if !now.night {
                        world.clock_shift.day = dotaoss_proto::Ticks::new(
                            world.clock_shift.day.count().saturating_add(now.ticks_left),
                        );
                    }
                    assert!(world.time_of_day().night);
                }
                let hero =
                    world.spawn_hero(Team::Radiant, Vec2::from_ints(5000, 5000), RADIANT, hero_id);
                world.settle();
                let base = *world.stats.get(hero).expect("base stats");

                let mut stack = crate::game::ItemStack::granted(id, RADIANT, world.tick, 0);
                stack.level = level;
                // Equip in neutral slot as enchantment (with stat-free Chipped Vest artifact) so
                // every artifact or enchantment's carried stats propagate through Inventory.neutral.
                let art_stack = crate::game::ItemStack::granted(dummy_art, RADIANT, world.tick, 0);
                world.inventory.get_mut(hero).expect("bag").neutral =
                    Some(crate::game::NeutralSlot {
                        artifact: art_stack,
                        enchantment: stack,
                        tier: 1,
                    });
                world.settle();
                let after = *world.stats.get(hero).expect("after stats");
                let tag = format!("{} (id={raw_id}) L{level} ranged={ranged}", def.key);

                let mut expected_attr = base.attributes + carried.attributes;
                if carried.primary_stat != 0 {
                    match base.primary {
                        Some(dotaoss_proto::Attribute::Strength) => {
                            expected_attr.strength += Fixed::from_int(carried.primary_stat);
                        }
                        Some(dotaoss_proto::Attribute::Agility) => {
                            expected_attr.agility += Fixed::from_int(carried.primary_stat);
                        }
                        Some(dotaoss_proto::Attribute::Intelligence) => {
                            expected_attr.intelligence += Fixed::from_int(carried.primary_stat);
                        }
                        None => {}
                    }
                }
                if carried.intelligence_pct != 0 {
                    expected_attr.intelligence = expected_attr.intelligence
                        * Fixed::from_ratio(100 + carried.intelligence_pct, 100);
                }
                let worth = AttributeWorth::between(base.attributes, expected_attr, base.primary);
                let (attr_hp_delta, attr_mana_delta) = (worth.health, worth.mana);
                let (attr_armor_delta, attr_as_delta) = (worth.armor, worth.attack_speed);
                let attr_dmg_delta = worth.damage;

                let mut expected_hp = base.max_hp + Fixed::from_int(carried.hp + attr_hp_delta);
                if carried.hp_pct != 0 {
                    // Whole points count.
                    let whole = expected_hp.mul_ratio(100 + carried.hp_pct, 100).to_int();
                    expected_hp = Fixed::from_int(whole);
                }
                assert_eq!(after.max_hp, expected_hp, "{tag}: max_hp");

                let mut expected_mana =
                    base.max_mana + Fixed::from_int(carried.mana + attr_mana_delta);
                if carried.mana_pct != 0 {
                    expected_mana += expected_mana * Fixed::from_ratio(carried.mana_pct, 100);
                }
                assert_eq!(after.max_mana, expected_mana, "{tag}: max_mana");

                if carried.hp_regen != Fixed::ZERO || carried.max_hp_regen_bp != 0 {
                    // `max_hp_regen_bp` basis points of the maximum health a second, a thirtieth
                    // of it a tick.
                    let share = Fixed {
                        raw: (i64::from(after.max_hp.raw) * i64::from(carried.max_hp_regen_bp)
                            / (10_000 * 30)) as i32,
                    };
                    let expected_regen =
                        (base.hp_regen + carried.hp_regen + share).max(Fixed::ZERO);
                    assert!(
                        (after.hp_regen.raw - expected_regen.raw).abs() <= 2,
                        "{tag}: hp_regen actual={:?} expected={expected_regen:?}",
                        after.hp_regen
                    );
                }
                if carried.mana_regen != Fixed::ZERO {
                    assert_eq!(
                        after.mana_regen - base.mana_regen,
                        carried.mana_regen,
                        "{tag}: mana_regen"
                    );
                }
                let main_dmg = base.damage + attr_dmg_delta;
                let expected_damage =
                    main_dmg + main_dmg * carried.base_damage_pct / 100 + carried.damage;
                assert_eq!(after.damage, expected_damage, "{tag}: damage");
                assert_eq!(
                    after.armor - base.armor,
                    carried.armor + attr_armor_delta,
                    "{tag}: armor"
                );
                let pre_pct_as =
                    base.attack_speed + Fixed::from_int(carried.attack_speed) + attr_as_delta;
                let expected_as = if carried.attack_speed_pct != 0 {
                    Fixed {
                        raw: (i64::from(pre_pct_as.raw) * i64::from(100 + carried.attack_speed_pct)
                            / 100) as i32,
                    }
                    .max(Fixed::from_int(dotaoss_core::rules::MIN_ATTACK_SPEED))
                } else {
                    pre_pct_as
                };
                assert_eq!(after.attack_speed, expected_as, "{tag}: attack_speed");
                if carried.move_speed != 0
                    || carried.flat_move_speed != 0
                    || carried.move_speed_pct != 0
                {
                    let base_ms = base.move_speed
                        + Fixed::from_int(carried.move_speed + carried.flat_move_speed);
                    let expected_ms = Fixed {
                        raw: (i64::from(base_ms.raw) * i64::from(100 + carried.move_speed_pct)
                            / 100) as i32,
                    };
                    assert_eq!(
                        after.move_speed.to_int(),
                        expected_ms.to_int(),
                        "{tag}: move_speed"
                    );
                }
                if carried.night_vision != 0 {
                    assert_eq!(
                        after.vision - base.vision,
                        Fixed::from_int(carried.night_vision),
                        "{tag}: night_vision"
                    );
                }
                assert_eq!(
                    after.cast_range_bonus - base.cast_range_bonus,
                    carried.cast_range_bonus,
                    "{tag}: cast_range_bonus"
                );
                let expected_range = if ranged {
                    carried.ranged_range
                } else {
                    carried.melee_range
                };
                assert_eq!(
                    after.attack_range - base.attack_range,
                    Fixed::from_int(expected_range),
                    "{tag}: attack_range"
                );
                assert_eq!(after.evasion, carried.evasion, "{tag}: evasion");
                if carried.magic_resist_bp != 0 {
                    assert!(
                        after.magic_resist > base.magic_resist,
                        "{tag}: magic_resist"
                    );
                }
                assert_eq!(
                    after.status_resist_bp, carried.status_resist_bp,
                    "{tag}: status_resist_bp"
                );
                if carried.cooldown_cut_bp != 0 {
                    assert_eq!(
                        after.cooldown_rate_bp,
                        dotaoss_core::rules::NOMINAL_BP - carried.cooldown_cut_bp,
                        "{tag}: cooldown_rate_bp"
                    );
                }
                if carried.mana_cost_cut_bp != 0 {
                    assert_eq!(
                        after.mana_cost_rate_bp,
                        dotaoss_core::rules::NOMINAL_BP - carried.mana_cost_cut_bp,
                        "{tag}: mana_cost_rate_bp"
                    );
                }
                assert_eq!(
                    after.spell_amp_pct, carried.spell_amp_pct,
                    "{tag}: spell_amp_pct"
                );
                assert_eq!(
                    after.cast_speed_pct, carried.cast_speed_pct,
                    "{tag}: cast_speed_pct"
                );
                assert_eq!(
                    after.cast_time_reduction_pct, carried.cast_time_reduction_pct,
                    "{tag}: cast_time_reduction_pct"
                );
                assert_eq!(
                    after.lifesteal_bp,
                    carried.lifesteal_pct * 100,
                    "{tag}: lifesteal_bp"
                );
                assert_eq!(
                    after.spell_lifesteal_pct, carried.spell_lifesteal_pct,
                    "{tag}: spell_lifesteal_pct"
                );
                assert_eq!(
                    after.restoration.kept_bp - base.restoration.kept_bp,
                    carried.restoration_amp_bp,
                    "{tag}: restoration"
                );
            }
        }
    }

    // Fleetfooted (+115 boots-slot speed) does NOT stack with Boots of Speed (+45), while
    // Quickened (+14/+22/+30 flat_move_speed) DOES stack with Boots of Speed.
    let fleet = item_by_key("item_enhancement_fleetfooted").expect("fleetfooted");
    let quick = item_by_key("item_enhancement_quickened").expect("quickened");
    let mut world = World::new(&crate::KITS);
    let hero = world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(5000, 5000),
        RADIANT,
        HeroId::SHADOW_FIEND,
    );
    world.settle();
    let bare_ms = world.stats.get(hero).expect("stats").move_speed.to_int();
    let boots = crate::game::ItemStack::granted(ItemId::BOOTS, RADIANT, world.tick, 0);
    world.inventory.get_mut(hero).expect("bag").slots[0] = Some(boots);
    world.inventory.get_mut(hero).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: crate::game::ItemStack::granted(dummy_art, RADIANT, world.tick, 0),
        enchantment: crate::game::ItemStack::granted(fleet, RADIANT, world.tick, 0),
        tier: 4,
    });
    world.settle();
    assert_eq!(
        world.stats.get(hero).expect("stats").move_speed.to_int() - bare_ms,
        115,
        "Fleetfooted must use the boots speed slot and not stack with Boots of Speed (+45)"
    );
    let mut q3 = crate::game::ItemStack::granted(quick, RADIANT, world.tick, 0);
    q3.level = 3;
    world
        .inventory
        .get_mut(hero)
        .expect("bag")
        .neutral
        .as_mut()
        .expect("neutral")
        .enchantment = q3;
    world.settle();
    assert_eq!(
        world.stats.get(hero).expect("stats").move_speed.to_int() - bare_ms,
        45 + 30,
        "Quickened L3 flat_move_speed (+30) must stack with Boots of Speed (+45)"
    );
}

// ── Wave F4b: Neutral Enchantments (7/7) & Tier 1-4 Neutral Artifacts ───────

fn equip(world: &mut World, hero: Entity, art_key: &str, ench_key: &str) {
    let slot = world.owner.get(hero).copied().unwrap_or(RADIANT);
    equip_neutral_pair(world, hero, slot, art_key, ench_key, 1);
}

fn equip_neutral_pair(
    world: &mut World,
    hero: Entity,
    slot: SlotId,
    art_key: &str,
    ench_key: &str,
    ench_level: u8,
) {
    let art_id = item_by_key(art_key).unwrap_or_else(|| panic!("missing {art_key}"));
    let ench_id = item_by_key(ench_key).unwrap_or_else(|| panic!("missing {ench_key}"));
    let mut art = crate::game::ItemStack::granted(art_id, slot, world.tick, 0);
    art.level = 1;
    let mut ench = crate::game::ItemStack::granted(ench_id, slot, world.tick, 0);
    ench.level = ench_level;
    world.inventory.get_mut(hero).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: art,
        enchantment: ench,
        tier: 1,
    });
    world.settle();
}

fn assert_ceremonial_robe_and_effect_coexistence(world: &mut World, rad: Entity, dire: Entity) {
    // 1. Ceremonial Robe negative status resistance actually extends debuff durations by +10%!
    equip(world, rad, "item_ceremonial_robe", "item_enhancement_vital");
    run(world, 2);
    assert_eq!(world.stats.get(dire).unwrap().status_resist_bp, -1000);
    world.put_modifier(
        dire,
        crate::game::Modifier::new(
            dotaoss_core::ModifierKind::Stunned,
            Some(rad),
            None,
            Some(100),
        ),
    );
    let extended = world
        .modifiers
        .get(dire)
        .unwrap()
        .active()
        .find(|m| m.kind == dotaoss_core::ModifierKind::Stunned)
        .and_then(|m| m.ticks_left.get());
    assert_eq!(
        extended,
        Some(110),
        "Ceremonial Robe -10% status resist must extend 100-tick stun to 110 ticks"
    );

    // 2. EffectId coexistence: Veil of Discord + Vile Phial AND Pavise + Idol of Scree'auk coexist!
    let veil_id = item_by_key("item_veil_of_discord").unwrap();
    let veil_def = item_def(veil_id).unwrap();
    let vile_id = item_by_key("item_vile_phial").unwrap();
    let vile_def = item_def(vile_id).unwrap();
    world.grant_modifier(rad, dire, (veil_id, veil_def), 0);
    world.grant_modifier(rad, dire, (vile_id, vile_def), 0);
    let dire_mods = world.modifiers.get(dire).unwrap();
    assert!(
        dire_mods.active().any(
            |m| matches!(m.kind, dotaoss_core::ModifierKind::ItemBuff { item, .. } if item == veil_id)
        ) && dire_mods.active().any(
            |m| matches!(m.kind, dotaoss_core::ModifierKind::ItemBuff { item, .. } if item == vile_id)
        ),
        "Veil of Discord and Vile Phial must coexist without overwriting each other"
    );

    let pavise_id = item_by_key("item_pavise").unwrap();
    let pavise_def = item_def(pavise_id).unwrap();
    let idol_id = item_by_key("item_idol_of_screeauk").unwrap();
    let idol_def = item_def(idol_id).unwrap();
    world.grant_modifier(rad, rad, (pavise_id, pavise_def), 0);
    world.grant_modifier(rad, rad, (idol_id, idol_def), 0);
    let rad_mods = world.modifiers.get(rad).unwrap();
    assert!(
        rad_mods
            .active()
            .any(|m| matches!(m.kind, dotaoss_core::ModifierKind::ItemBuff { item, .. } if item == pavise_id))
            && rad_mods
                .active()
                .any(|m| matches!(m.kind, dotaoss_core::ModifierKind::ItemBuff { item, .. } if item == idol_id)),
        "Pavise and Idol of Scree'auk must coexist without overwriting each other"
    );
}

fn assert_red_ledger_marks_and_bonus_gold(world: &mut World, rad: Entity) {
    // 4a. Lone-enemy match falls below `min_hit_list_size` (2), so Red Ledger marks 0 targets.
    equip(world, rad, "item_red_ledger", "item_enhancement_vital");
    assert!(world.begin_item(rad, dotaoss_proto::NEUTRAL_SLOT, Target::None));
    assert!(
        world.neutral_items_rt.red_ledger_marks.is_empty(),
        "Red Ledger must mark 0 targets when fewer than min_hit_list_size enemies exist"
    );

    // 4b. With >= 2 enemies, Red Ledger pays bonus gold only once the target is marked.
    let mut cfg = mid_config();
    cfg.cheats = true;
    cfg.neutral_items = true;
    cfg.stream = 105;
    cfg.picks = picks(&[Team::Radiant, Team::Dire, Team::Dire]);
    let mut trio = World::for_match(&crate::KITS, &cfg, cfg.rng());
    trio.settle();
    start_game(&mut trio);
    let trio_rad = hero_of(&trio, RADIANT);
    let trio_dire = hero_of(&trio, DIRE);
    equip(
        &mut trio,
        trio_rad,
        "item_red_ledger",
        "item_enhancement_vital",
    );
    let gold_unmarked_before = trio.seats[0].gold;
    let fall = trio.fallen_body(
        trio_dire,
        trio_dire,
        Some(trio_rad),
        crate::game::DeathCause::Killed,
    );
    trio.on_hero_death_neutral(&fall, Some(trio_rad), 0);
    assert_eq!(
        trio.seats[0].gold, gold_unmarked_before,
        "Red Ledger must NOT pay bonus gold for an unmarked hero death"
    );
    assert!(trio.begin_item(trio_rad, dotaoss_proto::NEUTRAL_SLOT, Target::None));
    assert!(
        trio.neutral_items_rt
            .red_ledger_marks
            .iter()
            .any(|&(s, t)| s == RADIANT && t == trio_dire)
    );
    trio.on_hero_death_neutral(&fall, Some(trio_rad), 0);
    assert_eq!(
        trio.seats[0].gold,
        gold_unmarked_before + 50,
        "Red Ledger must pay +50 base gold for a marked hero death"
    );
}

fn assert_dispel_reset_and_crozier_coexistence(world: &mut World, rad: Entity, dire: Entity) {
    // Basic dispel drops the periodic debuff and its remaining damage.
    equip(world, rad, "item_jidi_pollen_bag", "item_enhancement_vital");
    assert!(world.begin_item(rad, dotaoss_proto::NEUTRAL_SLOT, Target::None));
    assert!(world.has_effect(dire, dotaoss_proto::EffectId::JIDI_POLLEN_BAG));
    world.dispel(
        dire,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert!(!world.has_effect(dire, dotaoss_proto::EffectId::JIDI_POLLEN_BAG));

    // 6. ResetHero clears all NeutralItemsState for the reset hero (incl. broken_regalia & curio_boost)!
    world.neutral_items_rt.broken_regalia.push(rad);
    world.neutral_items_rt.curio_boost.push((RADIANT, 30));
    cheat(world, RADIANT, Cheat::ResetHero);
    assert!(!world.neutral_items_rt.broken_regalia.contains(&rad));
    assert!(
        !world
            .neutral_items_rt
            .curio_boost
            .iter()
            .any(|&(s, _)| s == RADIANT)
    );

    // 7. Crella's Crozier works cleanly alongside Helm of the Hivemind (EffectId 124)
    //    and Crippling Crossbow (EffectId 125) without colliding in put/grant/stack_item_buff!
    let rad_pos = world.pos(rad).unwrap();
    world.transform.get_mut(dire).unwrap().pos =
        Vec2::from_ints(rad_pos.x.to_int() + 150, rad_pos.y.to_int());
    equip(
        world,
        rad,
        "item_helm_of_the_hivemind",
        "item_enhancement_vital",
    );
    run(world, 2);
    let crossbow_id = item_by_key("item_crippling_crossbow").unwrap();
    let crossbow_def = item_def(crossbow_id).unwrap();
    world.grant_modifier(rad, dire, (crossbow_id, crossbow_def), 0);
    let crozier_id = item_by_key("item_crellas_crozier").unwrap();
    let crozier_def = item_def(crozier_id).unwrap();
    world.grant_modifier(rad, rad, (crozier_id, crozier_def), 1);
    let rad_mods = world.modifiers.get(rad).unwrap();
    assert!(
        rad_mods
            .active()
            .any(|m| matches!(m.kind, dotaoss_core::ModifierKind::ItemBuff { item, .. } if item == crozier_id)),
        "Crella's Crozier active must coexist with Helm of the Hivemind aura"
    );
    let dire_mods = world.modifiers.get(dire).unwrap();
    assert!(
        dire_mods
            .active()
            .any(|m| matches!(m.kind, dotaoss_core::ModifierKind::ItemBuff { item, .. } if item == crossbow_id))
            && dire_mods
                .active()
                .any(|m| matches!(m.kind, dotaoss_core::ModifierKind::ItemBuff { item, .. } if item == crozier_id)),
        "Crella's Crozier movement-steal debuff must stack independently of Crippling Crossbow"
    );
}

#[test]
fn f4b_ro_review_regressions_coexistence_sr_bauble_ledger_cleanup_and_dispel() {
    let mut world = duel_world(true, 104);
    start_game(&mut world);
    let rad = hero_of(&world, RADIANT);
    let dire = hero_of(&world, DIRE);
    let rad_pos = world.pos(rad).unwrap();
    world.transform.get_mut(dire).unwrap().pos =
        Vec2::from_ints(rad_pos.x.to_int() + 200, rad_pos.y.to_int());
    world.settle();

    assert_ceremonial_robe_and_effect_coexistence(&mut world, rad, dire);

    // 3. Enchanter's Bauble preserves & scales Quickened L3 evasion!
    equip_neutral_pair(
        &mut world,
        rad,
        RADIANT,
        "item_enchanters_bauble",
        "item_enhancement_quickened",
        3,
    );
    assert!(
        world.stats.get(rad).unwrap().evasion != dotaoss_core::Odds::NEVER,
        "Enchanter's Bauble must not drop Quickened L3 evasion"
    );

    assert_red_ledger_marks_and_bonus_gold(&mut world, rad);
    assert_dispel_reset_and_crozier_coexistence(&mut world, rad, dire);
}

// Item review wave I3: crafting regressions.

#[test]
fn a_craft_for_a_seat_without_a_hero_spends_nothing() {
    let mut world = duel_world(true, 7);
    start_game(&mut world);
    grant_madstone(&mut world, RADIANT, 6);
    world.seats[0].unit = None;
    assert_eq!(
        world.check_craft_neutral(RADIANT, 0, 0),
        Err(RejectReason::HeroDead)
    );
    assert!(world.craft_permit(RADIANT, 0, 0).is_err());
    let order = Order::CraftNeutral {
        artifact: dotaoss_proto::ArtifactIndex::new(0).expect("a first artifact"),
        enchantment: dotaoss_proto::EnchantmentIndex::new(0).expect("a first enchantment"),
    };
    world.advance_trusted(&[cmd(RADIANT, order).into()]);
    let seat = &world.neutral_crafting.seats[0];
    assert_eq!((seat.crafted_tier, seat.madstone), (0, 6));
    assert!(seat.offer.is_some(), "the offer stays");
}

#[test]
fn a_craft_whose_offer_is_gone_draws_no_other_and_spends_nothing() {
    let mut world = duel_world(true, 7);
    start_game(&mut world);
    grant_madstone(&mut world, RADIANT, 6);
    let permit = world.craft_permit(RADIANT, 0, 0).expect("it may craft");
    for seat in &mut world.neutral_crafting.seats {
        seat.offer = None;
    }
    let before = world.hash();
    assert!(world.craft_neutral(permit).is_err());
    assert_eq!(world.hash(), before);
}

#[test]
fn a_craft_for_an_unknown_seat_is_not_reported_as_a_dead_hero() {
    let mut world = duel_world(true, 7);
    start_game(&mut world);
    assert_eq!(
        world.check_craft_neutral(SlotId::of::<9>(), 0, 0),
        Err(RejectReason::NotYourUnit)
    );
}

/// What the attributes gained between `was` and `now` are worth by Dota 7.42's attribute
/// constants: per whole point of strength 20 health (7.42: "Health gained per point of Strength
/// decreased from 22 to 20"), per whole point of intelligence 12 mana, per point of agility 1/6
/// armor and 1 attack speed, per whole point of the primary attribute 1 damage (0.45 of every
/// point for a Universal hero).
struct AttributeWorth {
    health: i32,
    mana: i32,
    armor: Fixed,
    attack_speed: Fixed,
    damage: i32,
}

impl AttributeWorth {
    fn between(
        was: dotaoss_proto::Attributes,
        now: dotaoss_proto::Attributes,
        primary: Option<dotaoss_proto::Attribute>,
    ) -> Self {
        let whole = |points: Fixed| points.to_int();
        let primary_points = |of: dotaoss_proto::Attributes| match primary {
            Some(dotaoss_proto::Attribute::Strength) => whole(of.strength),
            Some(dotaoss_proto::Attribute::Agility) => whole(of.agility),
            Some(dotaoss_proto::Attribute::Intelligence) => whole(of.intelligence),
            None => (of.strength + of.agility + of.intelligence).to_int() * 45 / 100,
        };
        Self {
            health: 20 * (whole(now.strength) - whole(was.strength)),
            mana: 12 * (whole(now.intelligence) - whole(was.intelligence)),
            armor: now.agility.mul_ratio(1, 6) - was.agility.mul_ratio(1, 6),
            attack_speed: now.agility - was.agility,
            damage: primary_points(now) - primary_points(was),
        }
    }
}
