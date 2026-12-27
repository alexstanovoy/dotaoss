//! Executes a [`ScenarioIr`] natively inside `dotaoss_testkit` ([`TestServer`]) in milliseconds,
//! evaluating all compiled assertions and capturing full [`ActorProps`] vectors at every checkpoint.

use std::collections::BTreeMap;

use dotaoss_proto::{Cheat, ItemSlot, Order, Target, Vec2};

use crate::{ActorRef, Checkpoint, DurationExt, ScenarioBuilder, Seat, TestServer, UnitSnap};

use super::catalog::{
    deg_to_forward_xy, ir_to_control_kind, ir_to_damage_kind, ir_to_demo_unit, ir_to_team,
    resolve_ability_key, resolve_effect_key, resolve_hero_key, resolve_item_key, status_flag_bit,
};
use super::ir::{
    ActorProps, AssertionIr, AssertionKind, AssertionOutcome, CheatOpIr, CheckpointCapture,
    DamageByKind, DotaOSSRunResult, ModifierSetupIr, OrderIr, Pos2, ScenarioIr, StatusFlagKind,
    StepIr, UnitSetupIr, WaitEventIr,
};

/// Executes `scenario` natively through `dotaoss_testkit` and returns full checkpoint captures and
/// assertion outcomes.
pub fn run_in_dotaoss_with(
    kits: &'static dotaoss_sim::KitCalls,
    scenario: &ScenarioIr,
) -> Result<DotaOSSRunResult, String> {
    if let Some(reason) = &scenario.unsupported {
        return Err(format!("unsupported scenario: {reason:?}"));
    }
    if scenario.setup.heroes.is_empty() {
        return Err("scenario requires at least one hero seat".to_string());
    }

    let mut seats = Vec::with_capacity(scenario.setup.heroes.len());
    for h in &scenario.setup.heroes {
        let hero_id = resolve_hero_key(&h.hero_key)
            .ok_or_else(|| format!("unknown hero key '{}'", h.hero_key))?;
        let mut spec = Seat::new(ir_to_team(h.team), hero_id).at(h.pos.to_vec2());
        if h.level > 1 {
            spec = spec.level(h.level);
        }
        if h.max_abilities {
            spec = spec.max_abilities();
        }
        let hero_def = dotaoss_core::HEROES
            .iter()
            .find(|hd| hd.id == hero_id)
            .ok_or_else(|| format!("missing HeroDef for '{}'", h.hero_key))?;
        for ab in &h.abilities {
            let ab_id = resolve_ability_key(&ab.ability_key)
                .ok_or_else(|| format!("unknown ability key '{}'", ab.ability_key))?;
            if !hero_def.abilities.contains(&ab_id) {
                return Err(format!(
                    "ability '{}' not on starting bar of '{}'",
                    ab.ability_key, h.hero_key
                ));
            }
            let ab_def = dotaoss_core::ability_def(ab_id)
                .ok_or_else(|| format!("missing AbilityDef for '{}'", ab.ability_key))?;
            let starts_at_one = ab_def.innate
                || dotaoss_core::is_hero_innate(ab_id)
                || ab_def.granted_at.is_some_and(|from| h.level >= from);
            let cur_level = u8::from(starts_at_one);
            let ranks = ab.level.saturating_sub(cur_level);
            if ranks > 0 {
                if ab_def.hidden
                    || ab_def.granted_at.is_some()
                    || ab_def.behavior.has(dotaoss_core::Behavior::NOT_LEARNABLE)
                    || ab.level > ab_def.max_level
                {
                    return Err(format!(
                        "ability '{}' is not learnable to level {}",
                        ab.ability_key, ab.level
                    ));
                }
                spec = spec.learn(ab_id, ranks);
            }
        }
        for tal in &h.talents {
            spec = spec.talent(tal.as_str());
        }
        for it in &h.items {
            let it_id = resolve_item_key(it).ok_or_else(|| format!("unknown item key '{it}'"))?;
            spec = spec.item(it_id);
        }
        if let Some(n) = &h.neutral_item {
            let art = resolve_item_key(&n.artifact_key)
                .ok_or_else(|| format!("unknown neutral artifact '{}'", n.artifact_key))?;
            let ench = match &n.enchantment_key {
                Some(k) => Some(
                    resolve_item_key(k)
                        .ok_or_else(|| format!("unknown neutral enchantment '{k}'"))?,
                ),
                None => None,
            };
            if n.curio_boost {
                spec = spec.neutral_curio(n.tier, art, ench);
            } else {
                spec = spec.neutral(n.tier, art, ench);
            }
        }
        if !h.teleport_requires_halt {
            spec = spec.teleport_requires_halt(false);
        }
        if h.shard {
            spec = spec.shard();
        }
        if h.scepter {
            spec = spec.scepter();
        }
        if let Some(g) = h.gold {
            spec = spec.gold(g);
        }
        if let Some(deg) = h.facing_deg {
            spec = spec.facing(facing_point(h.pos, deg));
        }
        if let (Some(hp_pct), Some(mp_pct)) = (h.hp_pct, h.mana_pct) {
            spec = spec.pools(hp_pct, mp_pct);
        } else if let Some(hp_pct) = h.hp_pct {
            spec = spec.pools(hp_pct, 100);
        } else if let Some(mp_pct) = h.mana_pct {
            spec = spec.pools(100, mp_pct);
        }
        if let Some(hp) = h.hp {
            spec = spec.hp(hp);
        }
        if let Some(mana) = h.mana {
            spec = spec.mana(mana);
        }
        if h.no_auto_attack {
            spec = spec.no_auto_attack();
        }
        if h.disarmed {
            spec = spec.disarmed();
        }
        if h.held {
            spec = spec.held();
        }
        seats.push(spec);
    }

    let mut builder = ScenarioBuilder::new()
        .seed(scenario.setup.seed)
        .all_vision(scenario.setup.all_vision)
        .neutral_items(true)
        .immortal_structures(true);
    if scenario.setup.disable_creeps {
        builder = builder.no_creeps();
    }
    if scenario.setup.wtf {
        builder = builder.wtf(true);
    }
    if let Some(night) = scenario.setup.night {
        builder = if night {
            builder.night()
        } else {
            builder.day()
        };
    }

    let (mut server, handles) = builder.seats_vec(seats).build_with(kits);
    // Prevent recursive recording when run_in_dotaoss is called while DOTAOSS_EXPORT_VSCRIPT is set.
    server.disable_vscript_recording();

    let viewer = handles[0];
    let mut actors: BTreeMap<String, ActorRef> = BTreeMap::new();
    for (h, &seat) in scenario.setup.heroes.iter().zip(&handles) {
        actors.insert(h.id.clone(), ActorRef::Seat(seat));
        for _ in 0..h.attribute_bonus {
            server.hero(seat).level_attribute();
        }
        if let Some(rel_gold) = h.reliable_gold {
            server.hero(seat).reliable_gold(rel_gold);
        }
        for m in &h.modifiers {
            match m {
                ModifierSetupIr::Control {
                    control,
                    duration_secs,
                } => {
                    server.hero(seat).control(
                        seat,
                        ir_to_control_kind(*control),
                        duration_secs.max(0.05).s(),
                    );
                }
                ModifierSetupIr::SpellImmunity { duration_secs } => {
                    server.hero(seat).spell_immune(duration_secs.max(0.05).s());
                }
                ModifierSetupIr::Invulnerable => {
                    server.hero(seat).invulnerable(true);
                }
                ModifierSetupIr::RawModifier { modifier_key, .. } => {
                    return Err(format!(
                        "unsupported raw modifier setup '{modifier_key}' in DotaOSS runner"
                    ));
                }
            }
        }
    }

    for u in &scenario.setup.units {
        spawn_ir_unit(&mut server, viewer, u, &mut actors)?;
    }
    for tree in &scenario.setup.trees {
        server.plant_tree(viewer, tree.pos.to_vec2());
    }
    server.clear_events();

    let start_mark = server.checkpoint();
    let mut damage_windows: BTreeMap<String, Checkpoint> = BTreeMap::new();
    let mut checkpoint_hp: BTreeMap<String, BTreeMap<String, i32>> = BTreeMap::new();
    let mut checkpoint_xp: BTreeMap<String, BTreeMap<String, i32>> = BTreeMap::new();
    let mut runes: BTreeMap<String, dotaoss_proto::EntityId> = BTreeMap::new();
    let mut last_order_rejected: BTreeMap<String, bool> = BTreeMap::new();
    let mut last_ready_elapsed: BTreeMap<String, std::time::Duration> = BTreeMap::new();
    let mut pre_cast_snap: BTreeMap<(String, String), f64> = BTreeMap::new();
    let mut pre_item_snap: BTreeMap<(String, String), (bool, f64, u8)> = BTreeMap::new();
    let mut assertions = Vec::new();
    let mut captures = Vec::new();
    let mut virtual_tick = 0u32;

    for step in &scenario.steps {
        match step {
            StepIr::AdvanceTicks { ticks } => {
                server.step_ticks(*ticks);
                virtual_tick = virtual_tick.saturating_add(*ticks);
            }
            StepIr::WaitUntil { event, max_ticks } => {
                let waited = run_dotaoss_wait_until(
                    &mut server,
                    viewer,
                    event,
                    (*max_ticks).max(1),
                    &actors,
                    &runes,
                    &checkpoint_hp,
                    &mut pre_cast_snap,
                    &mut pre_item_snap,
                )?;
                virtual_tick = virtual_tick.saturating_add(waited);
                match event {
                    WaitEventIr::AbilityCooldownReady { actor, .. }
                    | WaitEventIr::ItemCooldownReady { actor, .. } => {
                        let elapsed = crate::ticks_to_duration(
                            dotaoss_proto::Ticks::new(waited),
                            server.tick_rate(),
                        );
                        last_ready_elapsed.insert(actor.clone(), elapsed);
                    }
                    _ => {}
                }
            }
            StepIr::Order {
                actor,
                order,
                expect_rejected,
            } => {
                let a = *actors
                    .get(actor)
                    .ok_or_else(|| format!("unknown actor '{actor}'"))?;
                match order {
                    OrderIr::CastNoTarget { ability_key }
                    | OrderIr::CastTarget { ability_key, .. }
                    | OrderIr::CastPoint { ability_key, .. }
                    | OrderIr::CastVector { ability_key, .. }
                    | OrderIr::CastVectorUnit { ability_key, .. } => {
                        if let Some(ab) = resolve_ability_key(ability_key) {
                            let cd = server
                                .try_actor_view(a)
                                .filter(|u| u.try_ability(ab).is_some())
                                .map_or(0.0, |u| u.ability_cooldown_remaining(ab).as_secs_f64());
                            pre_cast_snap.insert((actor.clone(), ability_key.clone()), cd);
                        }
                    }
                    OrderIr::UseItemNoTarget { item_key }
                    | OrderIr::UseItemTarget { item_key, .. }
                    | OrderIr::UseItemPoint { item_key, .. }
                    | OrderIr::ToggleItem { item_key } => {
                        if let Some(it) = resolve_item_key(item_key)
                            && let Some(u) = server.try_actor_view(a)
                        {
                            pre_item_snap.insert(
                                (actor.clone(), item_key.clone()),
                                (
                                    u.has_item(it),
                                    u.item_cooldown(it).as_secs_f64(),
                                    u.item_charges(it),
                                ),
                            );
                        }
                    }
                    _ => {}
                }
                let rejected = apply_ir_order(&mut server, a, order, &actors, &runes)?;
                last_order_rejected.insert(actor.clone(), rejected);
                if let Some(expected) = *expect_rejected {
                    assertions.push(AssertionOutcome {
                        id: format!("order_rejected_{virtual_tick}"),
                        checkpoint: "order".to_string(),
                        actor: actor.clone(),
                        property: "order_rejected".to_string(),
                        passed: rejected == expected,
                        expected: expected.to_string(),
                        actual: rejected.to_string(),
                        tick: virtual_tick,
                    });
                }
            }
            StepIr::Cheat { op } => {
                apply_ir_cheat(
                    &mut server,
                    viewer,
                    op,
                    &mut actors,
                    &mut runes,
                    &mut damage_windows,
                )?;
            }
            StepIr::BindCourier { actor, owner } => {
                let Some(ActorRef::Seat(seat)) = actors.get(owner).copied() else {
                    return Err(format!("courier owner '{owner}' must be a hero seat"));
                };
                let unit = server.bind_courier(seat);
                actors.insert(actor.clone(), ActorRef::Unit(unit));
            }
            StepIr::BindIllusion {
                actor,
                owner,
                ordinal,
            } => {
                let Some(ActorRef::Seat(seat)) = actors.get(owner).copied() else {
                    return Err(format!("illusion owner '{owner}' must be a hero seat"));
                };
                let Some(unit) = server
                    .illusions_of(seat)
                    .get(usize::from(*ordinal))
                    .copied()
                else {
                    return Err(format!("'{owner}' has no illusion #{ordinal}"));
                };
                actors.insert(actor.clone(), ActorRef::Unit(unit));
            }
            StepIr::BindSummon {
                actor,
                owner,
                ability_key,
                unit_key,
                ordinal,
            } => {
                let Some(ActorRef::Seat(seat)) = actors.get(owner).copied() else {
                    return Err(format!("summon owner '{owner}' must be a hero seat"));
                };
                let before = server.current_tick();
                let unit = if ability_key.is_empty() {
                    server.summoned_by_template(seat, unit_key, *ordinal)
                } else {
                    let ability = resolve_ability_key(ability_key)
                        .ok_or_else(|| format!("unknown summon ability '{ability_key}'"))?;
                    server.summoned(seat, ability, unit_key, *ordinal)
                };
                virtual_tick = virtual_tick.saturating_add(server.current_tick() - before);
                actors.insert(actor.clone(), ActorRef::Unit(unit));
            }
            StepIr::Checkpoint(cp) => {
                let mut hp_map = BTreeMap::new();
                let mut xp_map = BTreeMap::new();
                for (name, &aref) in &actors {
                    let hp = server.try_actor_view(aref).map_or(0, |u| u.hp);
                    hp_map.insert(name.clone(), hp);
                    let xp = match aref {
                        ActorRef::Seat(s) => server.player(s).xp(),
                        ActorRef::Unit(_) => 0,
                    };
                    xp_map.insert(name.clone(), xp);
                }
                checkpoint_hp.insert(cp.label.clone(), hp_map);
                checkpoint_xp.insert(cp.label.clone(), xp_map);

                if !cp.capture_actors.is_empty() {
                    let mut actor_caps = Vec::with_capacity(cp.capture_actors.len());
                    for name in &cp.capture_actors {
                        let aref = *actors
                            .get(name)
                            .ok_or_else(|| format!("unknown actor '{name}'"))?;
                        actor_caps.push(capture_dotaoss_actor(
                            &server, viewer, start_mark, name, aref,
                        ));
                    }
                    captures.push(CheckpointCapture {
                        label: cp.label.clone(),
                        tick: virtual_tick,
                        actors: actor_caps,
                    });
                }

                for a in &cp.assertions {
                    let outcome = eval_dotaoss_assertion(
                        &server,
                        viewer,
                        start_mark,
                        &cp.label,
                        virtual_tick,
                        a,
                        &actors,
                        &runes,
                        &checkpoint_hp,
                        &checkpoint_xp,
                        &damage_windows,
                        &last_order_rejected,
                        &last_ready_elapsed,
                    )?;
                    assertions.push(outcome);
                }
            }
        }
    }

    let passed = assertions.iter().all(|o| o.passed);
    Ok(DotaOSSRunResult {
        scenario: scenario.name.clone(),
        passed,
        total_ticks: virtual_tick,
        assertions,
        captures,
    })
}

#[allow(
    clippy::float_arithmetic,
    reason = "converting facing degrees into a target point"
)]
fn facing_point(origin: Pos2, deg: f64) -> Vec2 {
    let (fx, fy) = deg_to_forward_xy(deg);
    Pos2::new(origin.x + fx * 200.0, origin.y + fy * 200.0).to_vec2()
}

fn spawn_ir_unit(
    server: &mut TestServer,
    viewer: crate::SeatHandle,
    u: &UnitSetupIr,
    actors: &mut BTreeMap<String, ActorRef>,
) -> Result<(), String> {
    let pos = u.pos.to_vec2();
    let handle = match ir_to_demo_unit(&u.unit) {
        Some(demo) => server.spawn_unit(viewer, ir_to_team(u.team), demo, pos),
        None => server.spawn_demo_dummy_at(viewer, pos),
    };
    if let Some(hp) = u.hp {
        server.set_unit_hp(handle, hp);
    }
    if let Some(mana) = u.mana {
        server.set_mana(handle, mana);
    }
    actors.insert(u.id.clone(), ActorRef::Unit(handle));
    Ok(())
}

fn try_resolve_actor_target(server: &TestServer, viewer: usize, tgt: ActorRef) -> Option<Target> {
    let eid = match tgt {
        ActorRef::Seat(s) => server.try_resolve_seat_entity(viewer, s),
        ActorRef::Unit(u) => server.try_resolve_unit_entity(viewer, u),
    }?;
    Some(Target::Unit(eid))
}

fn apply_ir_order(
    server: &mut TestServer,
    actor: ActorRef,
    order: &OrderIr,
    actors: &BTreeMap<String, ActorRef>,
    runes: &BTreeMap<String, dotaoss_proto::EntityId>,
) -> Result<bool, String> {
    let resolve_actor = |name: &str| -> Result<ActorRef, String> {
        actors
            .get(name)
            .copied()
            .ok_or_else(|| format!("unknown target actor '{name}'"))
    };
    let res = match order {
        OrderIr::MoveTo { pos } => server.actor(actor).try_move_to(pos.to_vec2()),
        OrderIr::AttackUnit { target } => {
            if let Some(&rune_id) = runes.get(target) {
                server.actor(actor).try_order(Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(rune_id),
                })
            } else {
                let tgt = resolve_actor(target)?;
                let Some(Target::Unit(id)) =
                    try_resolve_actor_target(server, actor.controller().index(), tgt)
                else {
                    return Ok(true);
                };
                server.actor(actor).try_order(Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(id),
                })
            }
        }
        OrderIr::AttackMove { pos } => server.actor(actor).try_order(Order::Attack {
            target: dotaoss_proto::AttackTarget::Pos(pos.to_vec2()),
        }),
        OrderIr::Stop => server.actor(actor).try_order(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        }),
        OrderIr::Hold => server.actor(actor).try_order(Order::Attack {
            target: dotaoss_proto::AttackTarget::None,
        }),
        OrderIr::CastNoTarget { ability_key } | OrderIr::ToggleAbility { ability_key } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            let Some(slot) = server
                .try_actor_view(actor)
                .and_then(|u| u.try_ability_slot(ab))
            else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Cast {
                slot,
                target: Target::None,
            })
        }
        OrderIr::ToggleAuto { ability_key } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            let Some(slot) = server
                .try_actor_view(actor)
                .and_then(|u| u.try_ability_slot(ab))
            else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::ToggleAuto { slot })
        }
        OrderIr::CastTarget {
            ability_key,
            target,
        } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            let tgt = resolve_actor(target)?;
            let Some(slot) = server
                .try_actor_view(actor)
                .and_then(|u| u.try_ability_slot(ab))
            else {
                return Ok(true);
            };
            let Some(target) = try_resolve_actor_target(server, actor.controller().index(), tgt)
            else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Cast { slot, target })
        }
        OrderIr::CastPoint { ability_key, pos } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            let Some(slot) = server
                .try_actor_view(actor)
                .and_then(|u| u.try_ability_slot(ab))
            else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Cast {
                slot,
                target: Target::Pos(pos.to_vec2()),
            })
        }
        OrderIr::CastVector {
            ability_key,
            start,
            end,
        } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            let Some(slot) = server
                .try_actor_view(actor)
                .and_then(|u| u.try_ability_slot(ab))
            else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Cast {
                slot,
                target: Target::Vector {
                    start: start.to_vec2(),
                    end: end.to_vec2(),
                },
            })
        }
        OrderIr::CastVectorUnit {
            ability_key,
            target,
            end,
        } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            let tgt = resolve_actor(target)?;
            let Some(slot) = server
                .try_actor_view(actor)
                .and_then(|u| u.try_ability_slot(ab))
            else {
                return Ok(true);
            };
            let Some(Target::Unit(unit)) =
                try_resolve_actor_target(server, actor.controller().index(), tgt)
            else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Cast {
                slot,
                target: Target::VectorUnit {
                    unit,
                    end: end.to_vec2(),
                },
            })
        }
        OrderIr::UseItemNoTarget { item_key } | OrderIr::ToggleItem { item_key } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            let Some(slot) = server.try_actor_view(actor).and_then(|u| u.slot_of(it)) else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Use {
                slot,
                target: Target::None,
            })
        }
        OrderIr::UseItemTarget { item_key, target } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            let tgt = resolve_actor(target)?;
            let Some(slot) = server.try_actor_view(actor).and_then(|u| u.slot_of(it)) else {
                return Ok(true);
            };
            let Some(target) = try_resolve_actor_target(server, actor.controller().index(), tgt)
            else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Use { slot, target })
        }
        OrderIr::UseItemPoint { item_key, pos } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            let Some(slot) = server.try_actor_view(actor).and_then(|u| u.slot_of(it)) else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Use {
                slot,
                target: Target::Pos(pos.to_vec2()),
            })
        }
        OrderIr::LearnAbility { ability_key } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            let Some(slot) = server
                .try_actor_view(actor)
                .and_then(|u| u.try_ability_slot(ab))
            else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Learn { slot })
        }
        OrderIr::LearnTalent { talent_key } => {
            let hero = server
                .try_actor_view(actor)
                .and_then(|u| u.hero)
                .unwrap_or_else(|| actor.controller().hero());
            let slot = crate::IntoTalent::resolve_talent(talent_key.as_str(), hero);
            server
                .actor(actor)
                .try_order(Order::LearnTalent { talent: slot })
        }
        OrderIr::BuyItem { item_key } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            server.actor(actor).try_order(Order::Buy { item: it })
        }
        OrderIr::SellItem { item_key } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            let Some(slot) = server.try_actor_view(actor).and_then(|u| u.slot_of(it)) else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Sell { slot })
        }
        OrderIr::DropItem { item_key, pos } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            let Some(slot) = server.try_actor_view(actor).and_then(|u| u.slot_of(it)) else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Put {
                slot,
                target: dotaoss_proto::PutTarget::Pos(pos.to_vec2()),
            })
        }
        OrderIr::GiveItem { item_key, target } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            let Some(slot) = server.try_actor_view(actor).and_then(|u| u.slot_of(it)) else {
                return Ok(true);
            };
            let to = resolve_actor(target)?;
            let Some(id) = server.try_actor_view(to).map(|u| u.id) else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Put {
                slot,
                target: dotaoss_proto::PutTarget::Unit(id),
            })
        }
        OrderIr::SwapItems { from_slot, to_slot } => {
            let (Some(from), Some(to)) = (ItemSlot::new(*from_slot), ItemSlot::new(*to_slot))
            else {
                return Ok(true);
            };
            server.actor(actor).try_order(Order::Swap { from, to })
        }
        OrderIr::PickupRune { rune } => {
            let rune_id = *runes
                .get(rune)
                .ok_or_else(|| format!("unknown rune target '{rune}'"))?;
            server.actor(actor).try_order(Order::Take {
                target: dotaoss_proto::TakeTarget(rune_id),
            })
        }
    };
    Ok(!res.is_accepted())
}

fn apply_ir_cheat(
    server: &mut TestServer,
    viewer: crate::SeatHandle,
    op: &CheatOpIr,
    actors: &mut BTreeMap<String, ActorRef>,
    runes: &mut BTreeMap<String, dotaoss_proto::EntityId>,
    damage_windows: &mut BTreeMap<String, Checkpoint>,
) -> Result<(), String> {
    let get = |actors: &BTreeMap<String, ActorRef>, name: &str| -> Result<ActorRef, String> {
        actors
            .get(name)
            .copied()
            .ok_or_else(|| format!("unknown actor '{name}'"))
    };
    match op {
        CheatOpIr::SetVitals { actor, hp, mana } => {
            let a = get(actors, actor)?;
            server.actor(a).set_vitals(*hp, *mana);
        }
        CheatOpIr::SetPools {
            actor,
            hp_pct,
            mana_pct,
        } => {
            let a = get(actors, actor)?;
            server.actor(a).set_pools(*hp_pct, *mana_pct);
        }
        CheatOpIr::SetFacing { actor, toward } => {
            let a = get(actors, actor)?;
            server.actor(a).face_toward(toward.to_vec2());
        }
        CheatOpIr::Teleport { actor, pos } => {
            let a = get(actors, actor)?;
            server.actor(a).at(pos.to_vec2());
        }
        CheatOpIr::Dispel {
            actor,
            strong,
            buffs,
        } => {
            let a = get(actors, actor)?;
            server.actor(a).dispel(*strong, *buffs);
        }
        CheatOpIr::Hit {
            attacker,
            target,
            amount,
            kind,
            attributed,
        } => {
            let Some(atk_name) = attacker.as_deref() else {
                return Err("Hit cheat requires an explicit attacker actor".to_string());
            };
            let tgt = get(actors, target)?;
            let atk = get(actors, atk_name)?;
            let Some(target_resolved) =
                try_resolve_actor_target(server, atk.controller().index(), tgt)
            else {
                return Ok(());
            };
            server.actor(atk).cheat(Cheat::Hit {
                target: target_resolved,
                amount: dotaoss_proto::CheatHitDamage::new(*amount)
                    .expect("vscript hit damage within bounds"),
                kind: ir_to_damage_kind(*kind),
                attributed: *attributed,
            });
        }
        CheatOpIr::ResetCooldowns {
            actor,
            spells,
            restore_vitals,
        } => {
            let a = get(actors, actor)?;
            server.actor(a).refresh_hero(*spells, *restore_vitals);
        }
        CheatOpIr::RefreshAll => {
            server.hero(viewer).refresh();
        }
        CheatOpIr::Gold {
            actor,
            amount,
            reliable,
        } => {
            let a = get(actors, actor)?;
            if *reliable {
                server.actor(a).reliable_gold(*amount);
            } else {
                server.actor(a).add_gold(*amount);
            }
        }
        CheatOpIr::AddExperience { actor, amount } => {
            let a = get(actors, actor)?;
            let exp = dotaoss_proto::CheatExperience::new(*amount)
                .ok_or_else(|| format!("Cheat::Experience out of bounds: {amount}"))?;
            server.actor(a).cheat(Cheat::Experience { amount: exp });
        }
        CheatOpIr::CreepSpawning { on } => {
            server.world_cheat(Cheat::CreepSpawning { on: *on });
        }
        CheatOpIr::AllVision { on } => {
            server.all_vision(*on);
        }
        CheatOpIr::Wtf { on } => {
            server.wtf(*on);
        }
        CheatOpIr::ApplyControl {
            caster,
            target,
            control,
            duration_secs,
        } => {
            let Some(caster_name) = caster.as_deref() else {
                return Err("ApplyControl cheat requires an explicit caster actor".to_string());
            };
            let tgt = get(actors, target)?;
            let c = get(actors, caster_name)?;
            server.actor(c).control(
                tgt,
                ir_to_control_kind(*control),
                duration_secs.max(0.05).s(),
            );
        }
        CheatOpIr::ApplySpellImmunity {
            caster,
            target,
            duration_secs,
        } => {
            let tgt = get(actors, target)?;
            let c = match caster {
                Some(name) => get(actors, name)?,
                None => tgt,
            };
            server
                .actor(c)
                .spell_immune_on(tgt, duration_secs.max(0.05).s());
        }
        CheatOpIr::GrantItem { actor, item_key } => {
            let a = get(actors, actor)?;
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            server.actor(a).item(it);
        }
        CheatOpIr::GrantUpgrade { actor, scepter } => {
            let a = get(actors, actor)?;
            if *scepter {
                server.actor(a).scepter();
            } else {
                server.actor(a).shard();
            }
        }
        CheatOpIr::LevelUp { actor, levels } => {
            let a = get(actors, actor)?;
            server.actor(a).cheat(Cheat::Levels { count: *levels });
        }
        CheatOpIr::LearnAbilityCheat { actor, ability_key } => {
            let a = get(actors, actor)?;
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            if let Some(slot) = server
                .try_actor_view(a)
                .and_then(|u| u.try_ability_slot(ab))
            {
                server.actor(a).cheat(Cheat::LearnAbility {
                    slot: dotaoss_proto::AbilityListIndex::new(slot.index())
                        .expect("ability slot within ability list bounds"),
                });
            }
        }
        CheatOpIr::MaxAbilities { actor } => {
            let a = get(actors, actor)?;
            server.actor(a).max_abilities();
        }
        CheatOpIr::Suicide { actor } => {
            let a = get(actors, actor)?;
            server.actor(a).suicide();
        }
        CheatOpIr::Respawn { actor } => {
            let a = get(actors, actor)?;
            server.actor(a).respawn();
        }
        CheatOpIr::Invulnerable { actor, on } => {
            let a = get(actors, actor)?;
            server.actor(a).invulnerable(*on);
        }
        CheatOpIr::SpawnUnit { unit } => spawn_ir_unit(server, viewer, unit, actors)?,
        CheatOpIr::PlantTree { pos, .. } => {
            server.plant_tree(viewer, pos.to_vec2());
        }
        CheatOpIr::SpawnRune { id, kind, pos } => {
            let rk = super::recorder::rune_kind_from_key(kind)
                .ok_or_else(|| format!("unknown rune kind '{kind}'"))?;
            let rune_id = server.spawn_rune_at(viewer, rk, pos.to_vec2());
            runes.insert(id.clone(), rune_id);
        }
        CheatOpIr::DestroyUnit { actor } => {
            let a = get(actors, actor)?;
            server.hero(viewer).destroy(a);
        }
        CheatOpIr::TimeOfDay { night } => {
            server.time_of_day(*night);
        }
        CheatOpIr::MarkDamageWindow { label } => {
            damage_windows.insert(label.clone(), server.checkpoint());
        }
    }
    Ok(())
}

fn capture_dotaoss_actor(
    server: &TestServer,
    viewer: crate::SeatHandle,
    start_mark: Checkpoint,
    name: &str,
    aref: ActorRef,
) -> ActorProps {
    let base_q = || server.events_for(viewer).since(start_mark).damaged(aref);
    let dmg = base_q().removal(false).total();
    let hp_loss = base_q().removal(true).total();
    let dmg_by_kind = DamageByKind {
        physical: base_q()
            .removal(false)
            .kind(dotaoss_proto::DamageKind::Physical)
            .total(),
        magical: base_q()
            .removal(false)
            .kind(dotaoss_proto::DamageKind::Magical)
            .total(),
        pure: base_q()
            .removal(false)
            .kind(dotaoss_proto::DamageKind::Pure)
            .total(),
    };
    match server.try_actor_view(aref) {
        Some(u) => ActorProps {
            actor: name.to_string(),
            alive: true,
            hp: u.hp,
            max_hp: u.max_hp,
            mana: f64::from(u.mana),
            max_mana: f64::from(u.max_mana),
            pos: Pos2::from_vec2(u.pos),
            armor: crate::observe::fixed_to_f64(u.armor),
            magic_resist: crate::observe::fixed_to_f64(u.magic_resist),
            move_speed: crate::observe::fixed_to_f64(u.move_speed),
            attack_damage_min: u.attack_damage_min,
            attack_damage_max: u.attack_damage_max,
            statuses: active_statuses(u),
            damage_taken_total: dmg,
            hp_loss_taken: hp_loss,
            damage_taken_by_kind: Some(dmg_by_kind),
        },
        None => ActorProps {
            actor: name.to_string(),
            alive: false,
            hp: 0,
            max_hp: 0,
            mana: 0.0,
            max_mana: 0.0,
            pos: Pos2::new(0.0, 0.0),
            armor: 0.0,
            magic_resist: 0.0,
            move_speed: 0.0,
            attack_damage_min: 0,
            attack_damage_max: 0,
            statuses: Vec::new(),
            damage_taken_total: dmg,
            hp_loss_taken: hp_loss,
            damage_taken_by_kind: Some(dmg_by_kind),
        },
    }
}

fn active_statuses(u: UnitSnap<'_>) -> Vec<StatusFlagKind> {
    StatusFlagKind::ALL
        .into_iter()
        .filter(|&flag| u.has_status(status_flag_bit(flag)))
        .collect()
}

fn compare<T: Copy + core::fmt::Debug + Ord>(
    actual: Option<T>,
    min: T,
    max: T,
) -> (bool, String, String) {
    let expected = if min == max {
        format!("{min:?}")
    } else {
        format!("{min:?}..={max:?}")
    };
    let Some(value) = actual else {
        return (false, expected, "missing".into());
    };
    ((min..=max).contains(&value), expected, format!("{value:?}"))
}

#[allow(clippy::too_many_arguments)]
fn eval_dotaoss_assertion(
    server: &TestServer,
    viewer: crate::SeatHandle,
    start_mark: Checkpoint,
    cp_label: &str,
    tick: u32,
    a: &AssertionIr,
    actors: &BTreeMap<String, ActorRef>,
    runes: &BTreeMap<String, dotaoss_proto::EntityId>,
    checkpoint_hp: &BTreeMap<String, BTreeMap<String, i32>>,
    checkpoint_xp: &BTreeMap<String, BTreeMap<String, i32>>,
    damage_windows: &BTreeMap<String, Checkpoint>,
    last_order_rejected: &BTreeMap<String, bool>,
    last_ready_elapsed: &BTreeMap<String, std::time::Duration>,
) -> Result<AssertionOutcome, String> {
    if let AssertionKind::RuneExists { expected } = &a.kind {
        let rune_id = *runes
            .get(&a.actor)
            .ok_or_else(|| format!("unknown rune '{}'", a.actor))?;
        let cur = server
            .raw_view(viewer.index())
            .runes
            .iter()
            .any(|r| r.id == rune_id);
        return Ok(AssertionOutcome {
            id: a.id.clone(),
            checkpoint: cp_label.to_string(),
            actor: a.actor.clone(),
            property: "rune_exists".to_string(),
            passed: cur == *expected,
            expected: expected.to_string(),
            actual: cur.to_string(),
            tick,
        });
    }
    let aref = *actors
        .get(&a.actor)
        .ok_or_else(|| format!("unknown actor '{}'", a.actor))?;
    let snap = server.try_actor_view(aref);
    let (passed, expected, actual) = match &a.kind {
        AssertionKind::HealthFractionEq { expected } => {
            let current = snap.as_ref().map(|u| {
                if u.max_hp > 0 {
                    dotaoss_proto::Fixed::from_ratio(u.hp, u.max_hp)
                } else {
                    dotaoss_proto::Fixed::ZERO
                }
            });
            compare(current, *expected, *expected)
        }
        AssertionKind::HealthFractionRange { min, max } => {
            let current = snap.as_ref().map(|u| {
                if u.max_hp > 0 {
                    dotaoss_proto::Fixed::from_ratio(u.hp, u.max_hp)
                } else {
                    dotaoss_proto::Fixed::ZERO
                }
            });
            compare(current, *min, *max)
        }
        AssertionKind::HpEq { expected } => {
            let cur = snap.map_or(0, |u| u.hp);
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::HpRange { min, max } => {
            let cur = snap.map_or(0, |u| u.hp);
            (
                cur >= *min && cur <= *max,
                format!("[{min}, {max}]"),
                cur.to_string(),
            )
        }
        AssertionKind::HpBeatRange { exact, .. } => {
            let cur = snap.map_or(0, |u| u.hp);
            (cur == *exact, exact.to_string(), cur.to_string())
        }
        AssertionKind::MaxHpRange { min, max } => {
            let cur = snap.map_or(0, |u| u.max_hp);
            (
                cur >= *min && cur <= *max,
                format!("[{min}, {max}]"),
                cur.to_string(),
            )
        }
        AssertionKind::MaxManaRange { min, max } => {
            let cur = snap.map_or(0, |u| u.max_mana);
            (
                cur >= *min && cur <= *max,
                format!("[{min}, {max}]"),
                cur.to_string(),
            )
        }
        AssertionKind::HpDeltaEq {
            from_checkpoint,
            expected,
        } => {
            let base = checkpoint_hp
                .get(from_checkpoint)
                .and_then(|m| m.get(&a.actor))
                .copied()
                .unwrap_or(0);
            let delta = snap.map_or(0, |u| u.hp) - base;
            (delta == *expected, expected.to_string(), delta.to_string())
        }
        AssertionKind::HpDeltaRange {
            from_checkpoint,
            min,
            max,
        } => {
            let base = checkpoint_hp
                .get(from_checkpoint)
                .and_then(|m| m.get(&a.actor))
                .copied()
                .unwrap_or(0);
            let delta = snap.map_or(0, |u| u.hp) - base;
            (
                delta >= *min && delta <= *max,
                format!("[{min}, {max}]"),
                delta.to_string(),
            )
        }
        AssertionKind::HpDeltaBeatRange {
            from_checkpoint,
            exact,
            ..
        } => {
            let base = checkpoint_hp
                .get(from_checkpoint)
                .and_then(|m| m.get(&a.actor))
                .copied()
                .unwrap_or(0);
            let delta = snap.map_or(0, |u| u.hp) - base;
            (delta == *exact, exact.to_string(), delta.to_string())
        }
        AssertionKind::ManaEq { expected } => {
            let cur = snap.map_or(0, |u| u.mana);
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::ManaRange { min, max } => {
            let cur = snap.map_or(0, |u| u.mana);
            (
                cur >= *min && cur <= *max,
                format!("[{min}, {max}]"),
                cur.to_string(),
            )
        }
        AssertionKind::Alive { expected } => {
            let cur = snap.is_some();
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::PositionOutside { center, radius } => {
            let cur = snap.map(|u| u.pos);
            (
                cur.is_some_and(|p| !p.within(*center, *radius)),
                format!("outside {radius:?} of {center:?}"),
                format!("{cur:?}"),
            )
        }
        AssertionKind::PosEq { expected } => {
            let cur = snap.map(|u| u.pos);
            (
                cur == Some(*expected),
                format!("{expected:?}"),
                format!("{cur:?}"),
            )
        }
        AssertionKind::PosWithin { center, radius } => {
            let cur = snap.map(|u| u.pos);
            (
                cur.is_some_and(|p| p.within(*center, *radius)),
                format!("within {radius:?} of {center:?}"),
                format!("{cur:?}"),
            )
        }
        AssertionKind::StatusFlag { flag, expected } => {
            let cur = snap.is_some_and(|u| u.has_status(status_flag_bit(*flag)));
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::HasEffect {
            effect_key,
            expected,
        } => {
            let eff = resolve_effect_key(effect_key)
                .ok_or_else(|| format!("unknown effect '{effect_key}'"))?;
            let cur = snap.is_some_and(|u| u.has_effect(eff));
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::AbilityCooldownEq {
            ability_key,
            expected,
        }
        | AssertionKind::AbilityCooldownEq10Hz {
            ability_key,
            expected,
        } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            compare(
                snap.filter(|u| u.try_ability(ab).is_some())
                    .map(|u| u.ability_cooldown_remaining(ab)),
                *expected,
                *expected,
            )
        }
        AssertionKind::AbilityCooldownRange {
            ability_key,
            min,
            max,
        }
        | AssertionKind::AbilityCooldownRange10Hz {
            ability_key,
            min,
            max,
        } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            compare(
                snap.filter(|u| u.try_ability(ab).is_some())
                    .map(|u| u.ability_cooldown_remaining(ab)),
                *min,
                *max,
            )
        }
        AssertionKind::AbilityChargesEq {
            ability_key,
            expected,
        } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            let cur = snap
                .filter(|u| u.try_ability(ab).is_some())
                .map(|u| u.ability_charges(ab));
            match cur {
                Some(v) => (v == *expected, expected.to_string(), v.to_string()),
                None => (
                    false,
                    expected.to_string(),
                    format!("missing ability: {ability_key}"),
                ),
            }
        }
        AssertionKind::AbilityLevelEq {
            ability_key,
            expected,
        } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            let cur = snap.and_then(|u| u.ability_level(ab)).unwrap_or(0);
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::ItemCooldownEq { item_key, expected }
        | AssertionKind::ItemCooldownEq10Hz { item_key, expected } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            compare(snap.map(|u| u.item_cooldown(it)), *expected, *expected)
        }
        AssertionKind::ItemCooldownRange { item_key, min, max }
        | AssertionKind::ItemCooldownRange10Hz { item_key, min, max } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            compare(snap.map(|u| u.item_cooldown(it)), *min, *max)
        }
        AssertionKind::CooldownReadyElapsedEq { expected, .. } => compare(
            last_ready_elapsed.get(&a.actor).copied(),
            *expected,
            *expected,
        ),
        AssertionKind::CooldownReadyElapsedRange { min, max, .. } => {
            compare(last_ready_elapsed.get(&a.actor).copied(), *min, *max)
        }
        AssertionKind::ItemChargesEq { item_key, expected } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            let cur = snap.map_or(0, |u| u.item_charges(it));
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::HasItem { item_key, expected } => {
            let it =
                resolve_item_key(item_key).ok_or_else(|| format!("unknown item '{item_key}'"))?;
            let cur = snap.is_some_and(|u| u.has_item(it));
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::ArmorEq { expected } => compare(snap.map(|u| u.armor), *expected, *expected),
        AssertionKind::ArmorRange { min, max } => compare(snap.map(|u| u.armor), *min, *max),
        AssertionKind::MoveSpeedEq { expected } => {
            compare(snap.map(|u| u.move_speed), *expected, *expected)
        }
        AssertionKind::MoveSpeedRange { min, max } => {
            compare(snap.map(|u| u.move_speed), *min, *max)
        }
        AssertionKind::AttackDamageEq { expected } => {
            let cur = snap.map_or(-1, |u| u.attack_damage);
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::AttackDamageRange { min, max } => {
            let cur = snap.map_or(-1, |u| u.attack_damage);
            (
                cur >= *min && cur <= *max,
                format!("[{min}, {max}]"),
                cur.to_string(),
            )
        }
        AssertionKind::DamageTakenEq {
            window,
            damage_kind,
            inflictor,
            expected,
        } => {
            let mark = window
                .as_deref()
                .and_then(|w| damage_windows.get(w).copied())
                .unwrap_or(start_mark);
            let mut q = server.events_for(viewer).since(mark).damaged(aref);
            if let Some(dk) = *damage_kind {
                q = q.kind(ir_to_damage_kind(dk));
            }
            if let Some(ik) = inflictor.as_deref() {
                if ik == "__attack__" {
                    q = q.by_attack();
                } else if let Some(ab) = resolve_ability_key(ik) {
                    q = q.by_ability(ab);
                } else if let Some(it) = resolve_item_key(ik) {
                    q = q.by_item(it);
                }
            }
            let total = q.total();
            (total == *expected, expected.to_string(), total.to_string())
        }
        AssertionKind::DamageTakenRange {
            window,
            damage_kind,
            inflictor,
            min,
            max,
        } => {
            let mark = window
                .as_deref()
                .and_then(|w| damage_windows.get(w).copied())
                .unwrap_or(start_mark);
            let mut q = server.events_for(viewer).since(mark).damaged(aref);
            if let Some(dk) = *damage_kind {
                q = q.kind(ir_to_damage_kind(dk));
            }
            if let Some(ik) = inflictor.as_deref() {
                if ik == "__attack__" {
                    q = q.by_attack();
                } else if let Some(ab) = resolve_ability_key(ik) {
                    q = q.by_ability(ab);
                } else if let Some(it) = resolve_item_key(ik) {
                    q = q.by_item(it);
                }
            }
            let total = q.total();
            (
                total >= *min && total <= *max,
                format!("[{min}, {max}]"),
                total.to_string(),
            )
        }
        AssertionKind::DamageTakenBeatRange {
            window,
            damage_kind,
            inflictor,
            exact,
            ..
        } => {
            let mark = window
                .as_deref()
                .and_then(|w| damage_windows.get(w).copied())
                .unwrap_or(start_mark);
            let mut q = server.events_for(viewer).since(mark).damaged(aref);
            if let Some(dk) = *damage_kind {
                q = q.kind(ir_to_damage_kind(dk));
            }
            if let Some(ik) = inflictor.as_deref() {
                if ik == "__attack__" {
                    q = q.by_attack();
                } else if let Some(ab) = resolve_ability_key(ik) {
                    q = q.by_ability(ab);
                } else if let Some(it) = resolve_item_key(ik) {
                    q = q.by_item(it);
                }
            }
            let total = q.total();
            (total == *exact, exact.to_string(), total.to_string())
        }
        AssertionKind::OrderRejected { expected } => {
            let cur = last_order_rejected.get(&a.actor).copied().unwrap_or(false);
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::XpEq { expected } => {
            let cur = match aref {
                ActorRef::Seat(s) => server.player(s).xp(),
                ActorRef::Unit(_) => 0,
            };
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::XpRange { min, max } => {
            let cur = match aref {
                ActorRef::Seat(s) => server.player(s).xp(),
                ActorRef::Unit(_) => 0,
            };
            (
                cur >= *min && cur <= *max,
                format!("[{min}, {max}]"),
                cur.to_string(),
            )
        }
        AssertionKind::XpDeltaEq {
            from_checkpoint,
            expected,
        } => {
            let base = checkpoint_xp
                .get(from_checkpoint)
                .and_then(|m| m.get(&a.actor))
                .copied()
                .unwrap_or(0);
            let cur = match aref {
                ActorRef::Seat(s) => server.player(s).xp(),
                ActorRef::Unit(_) => 0,
            };
            let delta = cur - base;
            (delta == *expected, expected.to_string(), delta.to_string())
        }
        AssertionKind::XpDeltaRange {
            from_checkpoint,
            min,
            max,
        } => {
            let base = checkpoint_xp
                .get(from_checkpoint)
                .and_then(|m| m.get(&a.actor))
                .copied()
                .unwrap_or(0);
            let cur = match aref {
                ActorRef::Seat(s) => server.player(s).xp(),
                ActorRef::Unit(_) => 0,
            };
            let delta = cur - base;
            (
                delta >= *min && delta <= *max,
                format!("[{min}, {max}]"),
                delta.to_string(),
            )
        }
        AssertionKind::AbilityOn {
            ability_key,
            expected,
        } => {
            let ab = resolve_ability_key(ability_key)
                .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
            match snap.and_then(|u| u.try_ability(ab)) {
                Some(a) => (a.on == *expected, expected.to_string(), a.on.to_string()),
                None => (
                    false,
                    expected.to_string(),
                    format!("missing ability: {ability_key}"),
                ),
            }
        }
        AssertionKind::VisibleTo {
            viewer: viewer_name,
            expected,
        } => {
            let Some(ActorRef::Seat(vseat)) = actors.get(viewer_name).copied() else {
                return Err(format!("unknown visibility viewer '{viewer_name}'"));
            };
            let cur = match aref {
                ActorRef::Seat(s) => server.try_resolve_seat_entity(vseat.index(), s).is_some(),
                ActorRef::Unit(u) => server.try_resolve_unit_entity(vseat.index(), u).is_some(),
            };
            (cur == *expected, expected.to_string(), cur.to_string())
        }
        AssertionKind::RuneExists { .. } => unreachable!("handled before actor lookup"),
    };

    Ok(AssertionOutcome {
        id: a.id.clone(),
        checkpoint: cp_label.to_string(),
        actor: a.actor.clone(),
        property: assertion_property_name(&a.kind),
        passed,
        expected: match &a.derivation {
            Some(source) => format!("{expected} from {source}"),
            None => expected,
        },
        actual,
        tick,
    })
}

fn assertion_property_name(kind: &AssertionKind) -> String {
    match kind {
        AssertionKind::HpEq { .. }
        | AssertionKind::HpRange { .. }
        | AssertionKind::HpBeatRange { .. } => "hp".to_string(),
        AssertionKind::MaxHpRange { .. } => "max_hp".to_string(),
        AssertionKind::MaxManaRange { .. } => "max_mana".to_string(),
        AssertionKind::HealthFractionEq { .. } | AssertionKind::HealthFractionRange { .. } => {
            "health_fraction".to_string()
        }
        AssertionKind::HpDeltaEq { .. }
        | AssertionKind::HpDeltaRange { .. }
        | AssertionKind::HpDeltaBeatRange { .. } => "hp_delta".to_string(),
        AssertionKind::ManaEq { .. } | AssertionKind::ManaRange { .. } => "mana".to_string(),
        AssertionKind::Alive { .. } => "alive".to_string(),
        AssertionKind::PositionOutside { .. } => "outside".to_string(),
        AssertionKind::PosEq { .. } | AssertionKind::PosWithin { .. } => "pos_dist".to_string(),
        AssertionKind::StatusFlag { flag, .. } => {
            format!("status.{}", format!("{flag:?}").to_ascii_lowercase())
        }
        AssertionKind::HasEffect { effect_key, .. } => format!("effect.{effect_key}"),
        AssertionKind::AbilityCooldownEq { ability_key, .. }
        | AssertionKind::AbilityCooldownEq10Hz { ability_key, .. }
        | AssertionKind::AbilityCooldownRange { ability_key, .. }
        | AssertionKind::AbilityCooldownRange10Hz { ability_key, .. } => {
            format!("ability_cd.{ability_key}")
        }
        AssertionKind::AbilityChargesEq { ability_key, .. } => {
            format!("ability_charges.{ability_key}")
        }
        AssertionKind::AbilityLevelEq { ability_key, .. } => {
            format!("ability_level.{ability_key}")
        }
        AssertionKind::ItemCooldownEq { item_key, .. }
        | AssertionKind::ItemCooldownEq10Hz { item_key, .. }
        | AssertionKind::ItemCooldownRange { item_key, .. }
        | AssertionKind::ItemCooldownRange10Hz { item_key, .. } => {
            format!("item_cd.{item_key}")
        }
        AssertionKind::CooldownReadyElapsedEq { .. }
        | AssertionKind::CooldownReadyElapsedRange { .. } => "cooldown_ready_at".to_string(),
        AssertionKind::ItemChargesEq { item_key, .. } => format!("item_charges.{item_key}"),
        AssertionKind::HasItem { item_key, .. } => format!("has_item.{item_key}"),
        AssertionKind::ArmorEq { .. } | AssertionKind::ArmorRange { .. } => "armor".to_string(),
        AssertionKind::MoveSpeedEq { .. } | AssertionKind::MoveSpeedRange { .. } => {
            "move_speed".to_string()
        }
        AssertionKind::AttackDamageEq { .. } | AssertionKind::AttackDamageRange { .. } => {
            "attack_damage".to_string()
        }
        AssertionKind::DamageTakenEq {
            damage_kind,
            inflictor,
            ..
        }
        | AssertionKind::DamageTakenRange {
            damage_kind,
            inflictor,
            ..
        }
        | AssertionKind::DamageTakenBeatRange {
            damage_kind,
            inflictor,
            ..
        } => {
            let dk = match damage_kind {
                Some(super::ir::DamageKindIr::Physical) => ".physical",
                Some(super::ir::DamageKindIr::Magical) => ".magical",
                Some(super::ir::DamageKindIr::Pure) => ".pure",
                None => "",
            };
            let infl = inflictor
                .as_deref()
                .map_or_else(String::new, |k| format!(".{k}"));
            format!("damage_taken{dk}{infl}")
        }
        AssertionKind::OrderRejected { .. } => "order_rejected".to_string(),
        AssertionKind::XpEq { .. } | AssertionKind::XpRange { .. } => "xp".to_string(),
        AssertionKind::XpDeltaEq { .. } | AssertionKind::XpDeltaRange { .. } => {
            "xp_delta".to_string()
        }
        AssertionKind::AbilityOn { ability_key, .. } => format!("ability_on.{ability_key}"),
        AssertionKind::RuneExists { .. } => "rune_exists".to_string(),
        AssertionKind::VisibleTo { viewer, .. } => format!("visible_to.{viewer}"),
    }
}

#[allow(
    clippy::float_arithmetic,
    clippy::too_many_arguments,
    reason = "causal arrival distance check compares Pos2 coordinates and reads pre-order snapshots"
)]
fn run_dotaoss_wait_until(
    server: &mut TestServer,
    viewer: crate::SeatHandle,
    event: &WaitEventIr,
    max_ticks: u32,
    actors: &BTreeMap<String, ActorRef>,
    runes: &BTreeMap<String, dotaoss_proto::EntityId>,
    checkpoint_hp: &BTreeMap<String, BTreeMap<String, i32>>,
    pre_cast_snap: &mut BTreeMap<(String, String), f64>,
    pre_item_snap: &mut BTreeMap<(String, String), (bool, f64, u8)>,
) -> Result<u32, String> {
    let get = |name: &str| -> Result<ActorRef, String> {
        actors
            .get(name)
            .copied()
            .ok_or_else(|| format!("unknown wait actor '{name}'"))
    };
    let mark = server.checkpoint();
    let mut base_cd = 0.0f64;
    let mut base_charges = 0u8;
    let mut item_existed = false;
    match event {
        WaitEventIr::CastComplete {
            actor, ability_key, ..
        } => {
            if let Some(cd) = pre_cast_snap.remove(&(actor.clone(), ability_key.clone())) {
                base_cd = cd;
            } else {
                let a = get(actor)?;
                if let Some(ab) = resolve_ability_key(ability_key) {
                    base_cd = server
                        .try_actor_view(a)
                        .filter(|u| u.try_ability(ab).is_some())
                        .map_or(0.0, |u| u.ability_cooldown_remaining(ab).as_secs_f64());
                }
            }
        }
        WaitEventIr::ItemUsed { actor, item_key } => {
            if let Some((existed, cd, ch)) =
                pre_item_snap.remove(&(actor.clone(), item_key.clone()))
            {
                item_existed = existed;
                base_cd = cd;
                base_charges = ch;
            } else {
                let a = get(actor)?;
                if let Some(it) = resolve_item_key(item_key)
                    && let Some(u) = server.try_actor_view(a)
                {
                    item_existed = u.has_item(it);
                    base_cd = u.item_cooldown(it).as_secs_f64();
                    base_charges = u.item_charges(it);
                }
            }
        }
        _ => {}
    }

    let mut waited = 0u32;
    loop {
        let done = match event {
            WaitEventIr::Damage { victim, inflictor } => {
                let v = get(victim)?;
                let mut q = server.events_for(viewer).since(mark).damaged(v);
                if let Some(ik) = inflictor.as_deref() {
                    if ik == "__attack__" {
                        q = q.by_attack();
                    } else if let Some(ab) = resolve_ability_key(ik) {
                        q = q.by_ability(ab);
                    } else if let Some(it) = resolve_item_key(ik) {
                        q = q.by_item(it);
                    }
                }
                q.any()
            }
            WaitEventIr::Status {
                actor,
                flag,
                expected,
            } => {
                let a = get(actor)?;
                let cur = server
                    .try_actor_view(a)
                    .is_some_and(|u| u.has_status(status_flag_bit(*flag)));
                cur == *expected
            }
            WaitEventIr::Effect {
                actor,
                effect_key,
                expected,
            } => {
                let a = get(actor)?;
                let cur = resolve_effect_key(effect_key)
                    .is_some_and(|ef| server.try_actor_view(a).is_some_and(|u| u.has_effect(ef)));
                cur == *expected
            }
            WaitEventIr::Death { actor } => {
                let a = get(actor)?;
                server.try_actor_view(a).is_none()
            }
            WaitEventIr::CastComplete {
                actor,
                ability_key,
                wait_channel,
            } => {
                let a = get(actor)?;
                let Some(u) = server.try_actor_view(a) else {
                    break;
                };
                let actor_ent = u.id;
                match resolve_ability_key(ability_key) {
                    Some(ab) if u.try_ability(ab).is_some() => {
                        let cast_ev = server.events_for(viewer).since(mark).all().any(|ev| {
                            matches!(
                                ev.kind,
                                dotaoss_proto::EventKind::AbilityCast { caster, ability, .. }
                                if caster == actor_ent && ability == ab
                            )
                        });
                        let committed = cast_ev
                            || u.ability_cooldown_remaining(ab).as_secs_f64() > base_cd + 0.05;
                        committed && (!*wait_channel || u.channel().is_none())
                    }
                    _ => true,
                }
            }
            WaitEventIr::ItemUsed { actor, item_key } => {
                let a = get(actor)?;
                let Some(u) = server.try_actor_view(a) else {
                    break;
                };
                match resolve_item_key(item_key) {
                    Some(it) => {
                        (item_existed && !u.has_item(it))
                            || u.item_cooldown(it).as_secs_f64() > base_cd + 0.05
                            || u.item_charges(it) < base_charges
                    }
                    None => true,
                }
            }
            WaitEventIr::HealthDecreased {
                actor,
                from_checkpoint,
            } => {
                let baseline = checkpoint_hp
                    .get(from_checkpoint)
                    .and_then(|hp| hp.get(actor))
                    .ok_or_else(|| format!("missing HP snapshot {from_checkpoint}/{actor}"))?;
                server.try_actor_view(get(actor)?).map_or(0, |u| u.hp) < *baseline
            }
            WaitEventIr::RuneGone { rune } => {
                let rune_id = *runes
                    .get(rune)
                    .ok_or_else(|| format!("unknown wait rune '{rune}'"))?;
                server
                    .raw_view(viewer.index())
                    .runes
                    .iter()
                    .all(|r| r.id != rune_id)
            }
            WaitEventIr::Arrived { actor, pos, radius } => {
                let a = get(actor)?;
                server.try_actor_view(a).is_none_or(|u| {
                    let p = Pos2::from_vec2(u.pos);
                    (p.x - pos.x).hypot(p.y - pos.y) <= *radius
                })
            }
            WaitEventIr::LeftPosition { actor, pos, radius } => {
                let a = get(actor)?;
                server.try_actor_view(a).is_some_and(|u| {
                    let p = Pos2::from_vec2(u.pos);
                    (p.x - pos.x).hypot(p.y - pos.y) > *radius
                        || u.forced
                            .is_some_and(|f| crate::observe::fixed_to_f64(f.height) > *radius)
                })
            }
            WaitEventIr::AbilityCooldownReady { actor, ability_key } => {
                let a = get(actor)?;
                let ab = resolve_ability_key(ability_key)
                    .ok_or_else(|| format!("unknown ability '{ability_key}'"))?;
                server.try_actor_view(a).is_some_and(|u| {
                    u.try_ability(ab).is_some() && u.ability_cooldown_remaining(ab).is_zero()
                })
            }
            WaitEventIr::ItemCooldownReady { actor, item_key } => {
                let a = get(actor)?;
                let it = resolve_item_key(item_key)
                    .ok_or_else(|| format!("unknown item '{item_key}'"))?;
                server
                    .try_actor_view(a)
                    .is_some_and(|u| u.has_item(it) && u.item_cooldown(it).is_zero())
            }
        };
        if done {
            break;
        }
        if waited >= max_ticks {
            return Err(format!("wait timed out after {max_ticks} ticks: {event:?}"));
        }
        server.step_ticks(1);
        waited += 1;
    }
    Ok(waited)
}
