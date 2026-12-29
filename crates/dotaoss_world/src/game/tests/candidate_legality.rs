use std::collections::BTreeSet;

use super::candidate_table::{
    BodyVerb, CandidateOrder, CandidateTarget, OrderLegality, SeatCandidateTable,
};
use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
use dotaoss_core::{Control, HEROES, ModFlags, ModifierKind};
use dotaoss_proto::{
    AbilityId, Angle, Cheat, EffectId, EntityId, Fixed, HeroId, ItemId, ItemSlot, Order,
    OutgoingOrder, ServerMsg, SlotId, Team, UnitKind, Vec2,
};

use super::local::mid_config;
use crate::game::{Entity, IllusionLifetime, IllusionSpec, ItemStack, Modifier, World, wire_id};
use crate::local::LocalMatch;

const SEAT: SlotId = SlotId::of::<0>();
const SEEDS: [u64; 4] = [
    0x03af_c271_142f_4d33,
    0x7cdb_993b_0daa_105f,
    0xc931_054d_0211_fd2f,
    0x10f3_f461_3420_ecca,
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Baseline,
    Stunned,
    Silenced,
    Hexed,
    Rooted,
    Leashed,
    Disarmed,
    Broken,
    Banished,
    LowMana,
    Cooldown,
    Dead,
    SecretShop,
    Poor,
    LowMadstone,
    Crafted,
    Summons,
    Courier,
    Muted,
    Cyclone,
    Taunted,
    Feared,
    HookFollowthrough,
    QueueFull,
}

const STATES: &[State] = &[
    State::Baseline,
    State::Stunned,
    State::Silenced,
    State::Hexed,
    State::Rooted,
    State::Leashed,
    State::Disarmed,
    State::Broken,
    State::Banished,
    State::LowMana,
    State::Cooldown,
    State::Dead,
    State::SecretShop,
    State::Poor,
    State::LowMadstone,
    State::Crafted,
    State::Summons,
    State::Courier,
    State::Muted,
    State::Cyclone,
    State::Taunted,
    State::Feared,
    State::HookFollowthrough,
    State::QueueFull,
];

#[derive(Default)]
struct Counts {
    states: usize,
    orders: usize,
    queued: usize,
    legal: usize,
    illegal: usize,
    unknown: usize,
    false_legal: usize,
    false_illegal: usize,
    reason_mismatch: usize,
    prepared_mismatch: usize,
    examples: BTreeSet<String>,
}

impl Counts {
    fn compare(
        &mut self,
        local: &LocalMatch,
        facts: &dotaoss_core::admission::Facts<'_>,
        resolved: super::candidate_table::ResolvedCandidate,
    ) -> Option<Result<(), dotaoss_proto::RejectReason>> {
        let issued = resolved.issued;
        let admission = match issued {
            dotaoss_client_sdk::IssuedOrder::Unit {
                unit,
                mut order,
                queue,
            } => {
                if queue == dotaoss_proto::QueueMode::Now {
                    let query = match order {
                        Order::Move { target } => Some((
                            dotaoss_core::admission::TargetQuery::Move,
                            dotaoss_proto::Target::from(target),
                        )),
                        Order::Attack { target } => Some((
                            dotaoss_core::admission::TargetQuery::Attack,
                            dotaoss_proto::Target::from(target),
                        )),
                        Order::Cast { slot, target } => {
                            Some((dotaoss_core::admission::TargetQuery::Cast(slot), target))
                        }
                        Order::Use { slot, target } => {
                            Some((dotaoss_core::admission::TargetQuery::Use(slot), target))
                        }
                        Order::Put { slot, target } => Some((
                            dotaoss_core::admission::TargetQuery::Put(slot),
                            dotaoss_proto::Target::from(target),
                        )),
                        Order::Take { target } => Some((
                            dotaoss_core::admission::TargetQuery::Take,
                            dotaoss_proto::Target::from(target),
                        )),
                        _ => None,
                    };
                    if let Some((query, target)) = query {
                        let prepared =
                            dotaoss_core::admission::prepare(facts, unit, query).check(target);
                        if prepared != resolved.legality {
                            self.prepared_mismatch += 1;
                            self.examples.insert(format!(
                                "prepared mismatch {query:?} {target:?}: prepared={prepared:?} admit={:?}",
                                resolved.legality
                            ));
                        }
                    }
                }
                let behind =
                    |id: EntityId| wire_id(local.entity_named(0, id).expect("projected handle"));
                let named = unit.map(behind);
                order.visit_ids(&mut |id| *id = behind(*id));
                if queue != dotaoss_proto::QueueMode::Now {
                    self.queued += 1;
                    local.world().check_order(SEAT, named, &order, queue)
                } else {
                    local.world().validate_order(SEAT, named, &order)
                }
            }
            dotaoss_client_sdk::IssuedOrder::Seat(order) => {
                local.world().validate_seat_order(SEAT, order)
            }
            dotaoss_client_sdk::IssuedOrder::Cheat { unit, mut cheat } => {
                let behind =
                    |id: EntityId| wire_id(local.entity_named(0, id).expect("projected handle"));
                let named = unit.map(behind);
                cheat.visit_ids(&mut |id| *id = behind(*id));
                local.world().validate_cheat(SEAT, named, &cheat)
            }
        };
        self.orders += 1;
        let matches = match resolved.legality {
            OrderLegality::Legal => {
                self.legal += 1;
                self.false_legal += usize::from(admission.is_err());
                admission.is_ok()
            }
            OrderLegality::Illegal(reason) => {
                self.illegal += 1;
                match admission {
                    Ok(()) => {
                        self.false_illegal += 1;
                        false
                    }
                    Err(server_reason) if server_reason != reason => {
                        self.reason_mismatch += 1;
                        false
                    }
                    Err(_) => true,
                }
            }
            OrderLegality::Unknown(_) => {
                self.unknown += 1;
                true
            }
        };
        (!matches).then_some(admission)
    }
}

#[test]
fn differential_admission_from_projected_seat_candidates() {
    use dotaoss_core::admission::{PendingOrder, PendingOrders, TargetQuery, admit, prepare};
    use dotaoss_proto::{AbilitySlot, Target};

    let mut counts = Counts::default();
    let mut pending_prepared_checks = 0usize;
    let mut cheats_off_states = 0usize;
    let mut cheats_on_states = 0usize;
    for (seed_index, seed) in SEEDS.into_iter().enumerate() {
        let cheats = seed_index % 2 == 1;
        let mut entropy = seed;
        for (index, def) in HEROES.iter().enumerate() {
            let bits = random(&mut entropy);
            let state = STATES[(index + seed_index * 7) % STATES.len()];
            // Only a body that carries Meat Hook can acquire the hidden followthrough.
            let hero = if state == State::HookFollowthrough {
                HeroId::PUDGE
            } else {
                def.id
            };
            let mut local = scenario_with_cheats(hero, state, bits, cheats);
            let session = session_of(&mut local);
            let facts = session.admission_facts().expect("admission facts");
            assert_eq!(facts.cheats(), cheats);
            let table = SeatCandidateTable::from_session(&session).expect("authorized table");
            assert_projection(&session, &table, state);
            let mut compare = |candidate, expected| {
                for queue in [
                    dotaoss_proto::QueueMode::Now,
                    dotaoss_proto::QueueMode::Append,
                    dotaoss_proto::QueueMode::ReplaceQueued,
                ] {
                    let resolved = table.resolve(candidate, queue).expect("candidate decodes");
                    if queue == dotaoss_proto::QueueMode::Now
                        && let Some(expected) = expected
                    {
                        assert_eq!(resolved.legality, expected, "{candidate:?}");
                    }
                    if let Some(admission) = counts.compare(&local, &facts, resolved.clone()) {
                        let shape = match resolved.issued {
                            dotaoss_client_sdk::IssuedOrder::Unit { order, .. } => {
                                order_shape(&table, candidate, order)
                            }
                            other => format!("{candidate:?} {other:?}"),
                        };
                        counts.examples.insert(format!(
                            "hero={hero:?} state={state:?} cheats={cheats} queue={queue:?} {shape}: {:?} vs {admission:?}",
                            resolved.legality,
                        ));
                    }
                }
            };
            check_candidates(&table, points(bits), &mut compare);

            // Differential pass: attach representative PendingOrders (Cast, Buy, Glyph) and
            // assert exact Verdict + UnknownReason equality between Prepared and admit.
            let mut pending = PendingOrders::default();
            pending.bind_hero(facts.player().unit);
            pending.push(PendingOrder::unit(
                1,
                None,
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::Pos(points(bits)[0]),
                },
                dotaoss_proto::QueueMode::Now,
            ));
            pending.push(PendingOrder::unit(
                2,
                None,
                Order::Buy {
                    item: ItemId::CIRCLET,
                },
                dotaoss_proto::QueueMode::Now,
            ));
            pending.push(PendingOrder::seat(3, dotaoss_proto::SeatOrder::Glyph));
            let pending_facts = session
                .admission_facts()
                .expect("admission facts")
                .with_pending(&pending);
            for query in [
                TargetQuery::Move,
                TargetQuery::Attack,
                TargetQuery::Cast(AbilitySlot::of::<0>()),
                TargetQuery::Cast(AbilitySlot::of::<1>()),
                TargetQuery::Use(ItemSlot::of::<0>()),
                TargetQuery::Use(ItemSlot::TOWN_PORTAL),
                TargetQuery::Put(ItemSlot::of::<0>()),
                TargetQuery::Take,
            ] {
                let prep = prepare(&pending_facts, None, query);
                for target in [Target::None, Target::Pos(points(bits)[0])] {
                    let actual = prep.check(target);
                    let expected = query.order(target).map_or(
                        OrderLegality::Illegal(dotaoss_proto::RejectReason::WrongTargetKind),
                        |order| admit(&pending_facts, None, order, dotaoss_proto::QueueMode::Now),
                    );
                    pending_prepared_checks += 1;
                    if actual != expected {
                        counts.prepared_mismatch += 1;
                        counts.examples.insert(format!(
                            "pending prepared mismatch hero={hero:?} state={state:?} {query:?} {target:?}: {actual:?} vs {expected:?}"
                        ));
                    }
                }
                for unit in &pending_facts.view().units {
                    let u_actual = prep.check_unit(unit);
                    let u_expected = query.order(Target::Unit(unit.id)).map_or(
                        OrderLegality::Illegal(dotaoss_proto::RejectReason::WrongTargetKind),
                        |order| admit(&pending_facts, None, order, dotaoss_proto::QueueMode::Now),
                    );
                    let v_actual = prep.check_vector_unit(unit, points(bits)[1]);
                    let v_expected = query
                        .order(Target::VectorUnit {
                            unit: unit.id,
                            end: points(bits)[1],
                        })
                        .map_or(
                            OrderLegality::Illegal(dotaoss_proto::RejectReason::WrongTargetKind),
                            |order| {
                                admit(&pending_facts, None, order, dotaoss_proto::QueueMode::Now)
                            },
                        );
                    pending_prepared_checks += 2;
                    if u_actual != u_expected {
                        counts.prepared_mismatch += 1;
                        counts.examples.insert(format!(
                            "pending check_unit mismatch hero={hero:?} state={state:?} {query:?} {:?}: {u_actual:?} vs {u_expected:?}",
                            unit.id
                        ));
                    }
                    if v_actual != v_expected {
                        counts.prepared_mismatch += 1;
                        counts.examples.insert(format!(
                            "pending check_vector_unit mismatch hero={hero:?} state={state:?} {query:?} {:?}: {v_actual:?} vs {v_expected:?}",
                            unit.id
                        ));
                    }
                }
            }
            counts.states += 1;
            if cheats {
                cheats_on_states += 1;
            } else {
                cheats_off_states += 1;
            }
        }
    }
    println!(
        "states_tested={} (cheats_off={} cheats_on={}) orders_checked={} pending_prepared_checks={} legal_count={} illegal_count={} unknown_count={} false_legal={} false_illegal={} reason_mismatch={} prepared_mismatch={} queued={}",
        counts.states,
        cheats_off_states,
        cheats_on_states,
        counts.orders,
        pending_prepared_checks,
        counts.legal,
        counts.illegal,
        counts.unknown,
        counts.false_legal,
        counts.false_illegal,
        counts.reason_mismatch,
        counts.prepared_mismatch,
        counts.queued,
    );
    assert!(cheats_off_states > 0 && cheats_on_states > 0 && pending_prepared_checks > 10_000);
    assert_eq!(
        (
            counts.false_legal,
            counts.false_illegal,
            counts.reason_mismatch,
            counts.prepared_mismatch,
        ),
        (0, 0, 0, 0),
        "{}",
        counts
            .examples
            .iter()
            .take(200)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(
        counts.orders,
        counts.legal + counts.illegal + counts.unknown
    );
    assert!(counts.legal > 0 && counts.illegal > 0 && counts.unknown > 0);
}

#[test]
fn a_hidden_enemy_inventory_and_gold_do_not_change_seat_candidates() {
    let mut before = scenario(HeroId::LION, State::Baseline, SEEDS[0]);
    let mut after = before.clone();
    let enemy = after.hero_of(1).unwrap();
    let world = after.world_mut();
    world.seats[1].gold = 1000;
    world.inventory.get_mut(enemy).unwrap().slots[0] =
        ItemStack::bought(ItemId::BLINK_DAGGER, SlotId::of::<1>(), world.tick);
    let before = session_of(&mut before);
    let after = session_of(&mut after);
    let before_view = before.current().unwrap();
    assert!(
        !before_view
            .units
            .iter()
            .any(|unit| unit.owner == Some(SlotId::of::<1>()))
    );
    assert_eq!(before_view, after.current().unwrap());
    assert_same_candidates(&before, &after);
}

#[test]
fn a_visible_enemys_private_or_non_candidate_state_does_not_change_the_table() {
    let mut before = scenario(HeroId::LION, State::Stunned, SEEDS[0]);
    let mut after = before.clone();
    change_enemy_inventory_and_offer(&mut after);
    let before = session_of(&mut before);
    let after = session_of(&mut after);
    let show_enemy = |session: &ClientSession| {
        let view = session.current().unwrap();
        let player = view.player(SlotId::of::<1>()).unwrap();
        assert!(player.gold().is_none() && player.stash().is_none() && player.backpack().is_none());
        assert!(session.neutral_crafting(SlotId::of::<1>()).is_none());
        let body = view.unit(player.unit.unwrap()).expect("enemy is visible");
        body.items[dotaoss_core::rules::INVENTORY_SLOTS].map(|item| item.id)
    };
    assert_ne!(show_enemy(&before), show_enemy(&after));
    assert_same_candidates(&before, &after);
}

fn change_enemy_inventory_and_offer(local: &mut LocalMatch) {
    let enemy = local.hero_of(1).unwrap();
    let world = local.world_mut();
    let tick = world.tick;
    let slot = SlotId::of::<1>();
    world.seats[1].gold += 1_000;
    world.seats[1].stash.slots[0] = ItemStack::bought(ItemId::MANGO, slot, tick);
    let bag = world.inventory.get_mut(enemy).unwrap();
    bag.slots[dotaoss_core::rules::INVENTORY_SLOTS] =
        ItemStack::bought(ItemId::BLINK_DAGGER, slot, tick);

    let crafting = &mut world.neutral_crafting.seats[1];
    let offer = crafting.offer.take().expect("enemy has an offer");
    crafting.madstone = 0;
    crafting.crafted_tier = offer.tier;
    let enchantment = offer.enchantment(0).unwrap();
    let mut enchantment_stack = ItemStack::granted(enchantment.item, slot, tick, 0);
    enchantment_stack.level = enchantment.level;
    let mut artifact = ItemStack::granted(offer.artifact(0).unwrap(), slot, tick, 0);
    artifact.level = offer.tier;
    // Keep derived public combat stats constant to isolate equipment and crafting inputs.
    bag.neutral = Some(crate::game::NeutralSlot {
        artifact,
        enchantment: enchantment_stack,
        tier: offer.tier,
    });
}

fn assert_same_candidates(before: &ClientSession, after: &ClientSession) {
    let before = SeatCandidateTable::from_session(before).unwrap();
    let after = SeatCandidateTable::from_session(after).unwrap();
    assert_eq!(before.schema_version(), after.schema_version());
    assert_eq!(before.descriptor_digest(), after.descriptor_digest());
    assert_eq!(before.seat(), after.seat());
    assert_eq!(before.tick(), after.tick());
    assert_eq!(before.active_body(), after.active_body());
    assert_eq!(before.visible_entities(), after.visible_entities());
    assert_eq!(before.controlled_bodies(), after.controlled_bodies());
    assert_eq!(before.shop_legal_mask(), after.shop_legal_mask());
    assert_eq!(before.shop_unknown_mask(), after.shop_unknown_mask());
    assert_eq!(before.learn_candidates(), after.learn_candidates());
    assert_eq!(before.seat_actions(), after.seat_actions());
    assert_eq!(before.loot_targets(), after.loot_targets());
    assert_eq!(before.rune_targets(), after.rune_targets());
}

#[test]
fn ability_and_scroll_readiness_are_independent_of_the_default_target() {
    let mut local = scenario(HeroId::LION, State::Baseline, SEEDS[0]);
    let hero = local.hero_of(0).unwrap();
    let world = local.world_mut();
    world.seats[0].item_clocks = Default::default();
    world.transform.get_mut(hero).unwrap().pos =
        dotaoss_core::fountain_pos(world.map, Team::Radiant);
    let session = session_of(&mut local);
    let table = SeatCandidateTable::from_session(&session).unwrap();
    let hero = &table.controlled_bodies()[0];
    let mana_drain = hero
        .abilities
        .iter()
        .find(|row| row.descriptor_id == AbilityId::MANA_DRAIN)
        .unwrap();
    let scroll = hero
        .items
        .iter()
        .find(|row| row.slot == ItemSlot::TOWN_PORTAL)
        .unwrap();
    assert_eq!(mana_drain.readiness, OrderLegality::Legal);
    assert_eq!(scroll.readiness, OrderLegality::Legal);
    assert!(mana_drain.legality.is_illegal());
    assert!(scroll.legality.is_illegal());
}

fn order_shape(table: &SeatCandidateTable<'_>, candidate: CandidateOrder, order: Order) -> String {
    let CandidateOrder::Body { body, verb } = candidate else {
        return format!("{order:?}");
    };
    let actor = &table.controlled_bodies()[body];
    let target = |target| match target {
        CandidateTarget::Entity(index) | CandidateTarget::VectorUnit { entity: index, .. } => {
            let row = &table.visible_entities()[index];
            if actor.id == row.id {
                "self".to_owned()
            } else {
                format!("{:?}/{:?}", row.kind, row.team)
            }
        }
        CandidateTarget::None => "none".to_owned(),
        CandidateTarget::Point(_) => "point".to_owned(),
        CandidateTarget::Vector { .. } => "vector".to_owned(),
        CandidateTarget::Loot(_) => "loot".to_owned(),
        CandidateTarget::Rune(_) => "rune".to_owned(),
    };
    match verb {
        BodyVerb::Cast(slot, key) => format!(
            "{:?} cast {:?} at {}",
            actor.kind,
            actor.abilities[slot].descriptor_id,
            target(key)
        ),
        BodyVerb::ToggleAuto(slot) => format!(
            "{:?} toggle {:?}",
            actor.kind, actor.abilities[slot].descriptor_id
        ),
        BodyVerb::Use(slot, key) => format!(
            "{:?} use {:?} at {}",
            actor.kind,
            actor.items[slot].descriptor_id,
            target(key)
        ),
        BodyVerb::Put(slot, key) => format!("{:?} put {slot:?} at {}", actor.kind, target(key)),
        BodyVerb::Take(key) => format!("{:?} take {}", actor.kind, target(key)),
        _ => format!("{:?} {order:?}", actor.kind),
    }
}

fn random(entropy: &mut u64) -> u64 {
    *entropy ^= *entropy << 13;
    *entropy ^= *entropy >> 7;
    *entropy ^= *entropy << 17;
    *entropy
}

fn scenario(hero: HeroId, state: State, bits: u64) -> LocalMatch {
    scenario_with_cheats(hero, state, bits, true)
}

fn scenario_with_cheats(hero: HeroId, state: State, bits: u64, cheats: bool) -> LocalMatch {
    let mut config = mid_config();
    config.master_key[..8].copy_from_slice(&bits.to_le_bytes());
    config.picks[0].hero = hero;
    config.cheats = cheats;
    config.neutral_items = true;
    let (mut local, _) = LocalMatch::new_with(&crate::KITS, &config, &[]).expect("local match");
    // Enable cheats strictly for fixture setup when testing production `cheats = false` matches.
    local.world_mut().cheats = true;
    let setup_cheats = [
        Cheat::StartGame,
        Cheat::AllVision {
            on: !matches!(state, State::Baseline | State::Poor | State::QueueFull),
        },
        Cheat::Levels { count: 25 },
        Cheat::Gold {
            amount: if state == State::Poor {
                dotaoss_proto::CheatGold::of::<0>()
            } else {
                dotaoss_proto::CheatGold::of::<20_000>()
            },
        },
        Cheat::MaxAbilities,
        Cheat::Madstone {
            amount: if state == State::LowMadstone {
                dotaoss_proto::CheatMadstone::of::<1>()
            } else {
                dotaoss_proto::CheatMadstone::of::<12>()
            },
        },
    ];
    let orders: Vec<_> = setup_cheats
        .into_iter()
        .enumerate()
        .map(|(index, cheat)| {
            OutgoingOrder::cheat(
                index as u32 + 1,
                None,
                cheat,
                dotaoss_proto::Tick::new(local.tick()),
            )
        })
        .collect();
    let stream = local.step(&[&orders, &[]]).expect("setup");
    assert!(
        !stream[0]
            .iter()
            .any(|msg| matches!(msg, ServerMsg::OrderRejected { .. })),
        "{hero:?} {state:?}: {stream:?}"
    );
    if state == State::Crafted {
        let craft = OutgoingOrder::unit(
            7,
            None,
            Order::CraftNeutral {
                artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
                enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
            },
            dotaoss_proto::Tick::new(local.tick()),
            dotaoss_proto::QueueMode::Now,
        );
        let stream = local.step(&[&[craft], &[]]).expect("craft");
        assert!(
            !stream[0]
                .iter()
                .any(|msg| matches!(msg, ServerMsg::OrderRejected { .. }))
        );
    }
    let hero = local.hero_of(0).unwrap();
    let foe = local.hero_of(1).unwrap();
    arrange(local.world_mut(), hero, foe, state, bits);
    local.world_mut().cheats = cheats;
    local
}

fn arrange(world: &mut World, hero: Entity, foe: Entity, state: State, bits: u64) {
    equip(world, hero, bits);
    let pos = points(bits)[0];
    match state {
        State::Stunned
        | State::Silenced
        | State::Hexed
        | State::Rooted
        | State::Leashed
        | State::Disarmed
        | State::Broken
        | State::Banished
        | State::Muted
        | State::Taunted
        | State::Feared
        | State::HookFollowthrough => {
            let modifier = combat_modifier(state, pos);
            world.put_modifier(
                hero,
                Modifier::from_delta(modifier, Some(foe), None, Some(300)),
            );
        }
        State::Cyclone => self_cyclone(world, hero, bits),
        State::LowMana => world.mana.get_mut(hero).unwrap().mana = Fixed::ZERO,
        State::Cooldown => {
            for ability in &mut world.abilities.get_mut(hero).unwrap().slots {
                ability.cooldown = 90;
            }
        }
        State::Dead => {
            world.kill_by_hp_removal(foe, hero);
        }
        State::SecretShop => stand_in_secret_shop(world, hero),
        State::Poor => {
            world.seats[0].gold = 0;
            world.transform.get_mut(hero).unwrap().pos = pos;
        }
        State::Summons => add_controlled_bodies(world, hero),
        State::Courier => {
            let courier = world.seats[0].courier.expect("courier");
            equip(world, courier, bits);
        }
        State::QueueFull => fill_queue(world, hero, pos),
        _ => (),
    }
    world.refresh_stats();
}

fn stand_in_secret_shop(world: &mut World, hero: Entity) {
    let center = world.map.secret_shops.first().unwrap().corners;
    let x = center
        .iter()
        .map(|point| i64::from(point.x.raw))
        .sum::<i64>()
        / center.len() as i64;
    let y = center
        .iter()
        .map(|point| i64::from(point.y.raw))
        .sum::<i64>()
        / center.len() as i64;
    world.transform.get_mut(hero).unwrap().pos = Vec2 {
        x: Fixed { raw: x as i32 },
        y: Fixed { raw: y as i32 },
    };
}

fn combat_modifier(state: State, pos: Vec2) -> dotaoss_core::DeltaModifier {
    let control = |control, effect| ModifierKind::Control { control, effect }.into();
    let stat = |effect, flags| ModifierKind::state(effect, flags);
    match state {
        State::Stunned => ModifierKind::Stunned.into(),
        State::Silenced => control(Control::Silence, EffectId::SILENCED),
        State::Hexed => ModifierKind::Hexed {
            movespeed: 100,
            effect: EffectId::POISON_TOUCH_HEX,
            breaks: false,
        }
        .into(),
        State::Rooted => control(Control::Root, EffectId::ROOTED),
        State::Leashed => ModifierKind::PounceLeash {
            anchor_x: pos.x.raw,
            anchor_y: pos.y.raw,
            radius: 400,
        }
        .into(),
        State::Disarmed => ModifierKind::Disarmed.into(),
        State::Broken => ModifierKind::Broken.into(),
        State::Banished => stat(
            EffectId::ASTRAL_IMPRISONMENT_PRISON,
            ModFlags::OUT_OF_WORLD.and(ModFlags::STUNNED),
        ),
        State::Muted => stat(EffectId::DOOM, ModFlags::SILENCED.and(ModFlags::MUTED)),
        State::Taunted => ModifierKind::Taunted {
            effect: EffectId::BERSERKERS_CALL,
        }
        .into(),
        State::Feared => ModifierKind::Feared.into(),
        State::HookFollowthrough => ModifierKind::HookFollowthrough.into(),
        _ => unreachable!(),
    }
}

fn self_cyclone(world: &mut World, hero: Entity, bits: u64) {
    let item = if bits & 1 == 0 {
        ItemId::CYCLONE
    } else {
        ItemId::WIND_WAKER
    };
    let def = dotaoss_core::item_def(item).unwrap();
    let dotaoss_core::UseSpec::Cyclone {
        ticks,
        drop_damage,
        ally_castable,
        movable_speed,
    } = def.effect
    else {
        panic!("expected cyclone item");
    };
    assert!(world.use_cyclone(
        hero,
        item,
        dotaoss_proto::Target::None,
        ticks,
        drop_damage,
        ally_castable,
        movable_speed,
        def.cast_range
    ));
    assert!(world.held(hero));
}

fn fill_queue(world: &mut World, hero: Entity, point: Vec2) {
    let mut queue = crate::game::OrderQueue::default();
    for seq in 0..dotaoss_core::rules::MAX_QUEUED_ORDERS {
        assert!(queue.push(crate::game::Queued {
            order: crate::game::ResolvedOrder::Move {
                target: dotaoss_proto::NavTarget::Pos(point)
            },
            seq: seq as u32,
            giver: None,
            layout_epoch: 0,
            resumed: false,
        }));
    }
    world.queue.insert(hero, queue);
}

fn equip(world: &mut World, body: Entity, bits: u64) {
    let tick = world.tick;
    let hero = world.hero.get(body).copied();
    let inventory = world.inventory.get_mut(body).expect("inventory");
    if let Some(portal) = &mut inventory.town_portal {
        *portal = ItemStack::bought(ItemId::TOWN_PORTAL_SCROLL, SEAT, tick);
    }
    let items = [
        ItemId::MANGO,
        ItemId::TANGO,
        ItemId::MAGIC_STICK,
        ItemId::BOTTLE,
        ItemId::BLINK_DAGGER,
        ItemId::MANTA,
        ItemId::OBSERVER_WARD,
        ItemId::WRAITH_BAND,
        ItemId::CYCLONE,
        ItemId::FORCE_STAFF,
        ItemId::GLIMMER_CAPE,
        ItemId::HURRICANE_PIKE,
        ItemId::WIND_WAKER,
        dotaoss_core::SCEPTER_ITEM,
        ItemId::CHAINMAIL,
    ];
    for (index, slot) in inventory.slots.iter_mut().enumerate() {
        let item = match (hero, index) {
            (Some(HeroId::ALCHEMIST), 0) => dotaoss_core::SCEPTER_ITEM,
            (Some(HeroId::RATTLETRAP), 0) => ItemId::CHAINMAIL,
            _ => items[(index + bits as usize % items.len()) % items.len()],
        };
        *slot = ItemStack::bought(item, SEAT, tick);
        if let Some(stack) = slot.as_mut() {
            stack.cooldown = ((bits >> index) & 1) as u32;
            stack.mute = if index < dotaoss_core::rules::INVENTORY_SLOTS
                && ((bits >> (index + 9)) & 3) == 1
            {
                dotaoss_core::rules::BACKPACK_MUTE_TICKS
            } else {
                0
            };
        }
    }
}

fn add_controlled_bodies(world: &mut World, hero: Entity) {
    let pos = world.pos(hero).unwrap();
    world.spawn_timed_summon(
        hero,
        AbilityId::DEATH_WARD,
        &dotaoss_core::MELEE_CREEP,
        pos + Vec2::from_ints(160, 0),
        300,
        None,
        2,
    );
    world
        .spawn_illusion(IllusionSpec {
            owner: hero,
            template_unit: hero,
            pos: pos + Vec2::from_ints(0, 160),
            facing: Angle { brads: 0 },
            dealt_bp: 3000,
            taken_bp: 20000,
            item_potency: dotaoss_core::ItemPotency::ILLUSION,
            inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::MANTA)),
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .expect("illusion");
}

fn session_of(local: &mut LocalMatch) -> ClientSession {
    use std::sync::OnceLock;
    // Statics are identical across scenario layouts except for the two roster picks.
    static INITIAL: OnceLock<dotaoss_proto::MatchInfo> = OnceLock::new();
    let mut info = INITIAL
        .get_or_init(|| {
            let mut config = mid_config();
            config.cheats = true;
            config.neutral_items = true;
            config.info()
        })
        .clone();
    info.cheats = local.world().cheats;
    info.picks[0].hero = local.world().seats[0].hero;
    session_from(local, &info)
}

fn session_from(local: &mut LocalMatch, info: &dotaoss_proto::MatchInfo) -> ClientSession {
    let mut session = ClientSession::seat(
        MatchStatic::new(info).expect("statics"),
        SEAT,
        None,
        SessionOptions::default(),
    )
    .expect("seat");
    let stream = local.restate().remove(0);
    for message in stream {
        session
            .ingest(message, &mut ())
            .expect("projected seat stream");
    }
    session
}

fn assert_projection(session: &ClientSession, table: &SeatCandidateTable<'_>, state: State) {
    let view = session.current().unwrap();
    assert!(
        table
            .visible_entities()
            .iter()
            .map(|entity| entity.id)
            .eq(view.units.iter().map(|unit| unit.id))
    );
    assert!(table.controlled_bodies().iter().all(|body| {
        view.unit(body.id)
            .map_or(!body.alive, |unit| unit.owner == Some(SEAT))
    }));
    match state {
        State::Dead => {
            assert!(!table.controlled_bodies()[0].alive);
            assert!(!session.own_player().unwrap().respawn_left.is_zero());
        }
        State::LowMadstone => assert!(
            table
                .seat_actions()
                .neutral_craft
                .iter()
                .all(|craft| craft.legality.is_illegal())
        ),
        State::Crafted => assert!(
            table.controlled_bodies()[0]
                .items
                .iter()
                .any(|item| item.slot == ItemSlot::NEUTRAL)
        ),
        // The hero, its courier, the summon and the illusion.
        State::Summons => assert_eq!(table.controlled_bodies().len(), 4),
        State::Courier => assert!(
            table
                .controlled_bodies()
                .iter()
                .any(|body| body.kind == UnitKind::Courier && !body.items.is_empty())
        ),
        _ => (),
    }
}

fn points(bits: u64) -> [Vec2; 2] {
    let coordinate =
        |offset: u32| ((bits >> offset) & 0xffff) as i32 % dotaoss_core::rules::MAP_SIZE;
    [
        Vec2::from_ints(coordinate(0), coordinate(16)),
        Vec2::from_ints(coordinate(32), coordinate(48)),
    ]
}

fn check_candidates(
    table: &SeatCandidateTable<'_>,
    [start, end]: [Vec2; 2],
    check: &mut impl FnMut(CandidateOrder, Option<OrderLegality>),
) {
    use dotaoss_core::descriptors::{SHOP_BANK, shop_bank_items};
    for index in 0..SHOP_BANK {
        let bit = 1 << (index % 8);
        let legal = table.shop_legal_mask()[index / 8] & bit != 0;
        let unknown = table.shop_unknown_mask()[index / 8] & bit != 0;
        assert!(!(legal && unknown));
        if index >= shop_bank_items().len() {
            assert!(!legal && !unknown);
            assert!(
                table
                    .decode(
                        CandidateOrder::Buy(index as u16),
                        dotaoss_proto::QueueMode::Now
                    )
                    .is_none()
            );
            continue;
        }
        let candidate = CandidateOrder::Buy(index as u16);
        let verdict = table
            .resolve(candidate, dotaoss_proto::QueueMode::Now)
            .unwrap()
            .legality;
        assert_eq!(legal, verdict.is_legal());
        assert_eq!(unknown, matches!(verdict, OrderLegality::Unknown(_)));
        check(candidate, Some(verdict));
    }
    for (index, learn) in table.learn_candidates().iter().enumerate() {
        check(CandidateOrder::Learn(index), Some(learn.legality));
    }
    let seat = table.seat_actions();
    check(CandidateOrder::Buyback, Some(seat.buyback));
    check(CandidateOrder::Glyph, Some(seat.glyph));
    check(CandidateOrder::Scan(end), Some(seat.scan));
    for (index, offer) in seat.neutral_craft.iter().enumerate() {
        check(CandidateOrder::CraftNeutral(index), Some(offer.legality));
    }
    for body in 0..table.controlled_bodies().len() {
        check_body(table, body, start, end, check);
    }
}

fn check_body(
    table: &SeatCandidateTable<'_>,
    body: usize,
    start: Vec2,
    end: Vec2,
    check: &mut impl FnMut(CandidateOrder, Option<OrderLegality>),
) {
    let mut compare = |verb, expected| check(CandidateOrder::Body { body, verb }, expected);
    let keys = [
        CandidateTarget::None,
        CandidateTarget::Point(start),
        CandidateTarget::Vector { start, end },
    ];
    let entities = (0..table.visible_entities().len()).map(CandidateTarget::Entity);
    let loot = (0..table.loot_targets().len()).map(CandidateTarget::Loot);
    let runes = (0..table.rune_targets().len()).map(CandidateTarget::Rune);
    let unit_targets = entities.clone().chain(loot).chain(runes);
    let targets = keys.into_iter().chain(unit_targets.clone()).chain(
        (0..table.visible_entities().len())
            .map(|entity| CandidateTarget::VectorUnit { entity, end }),
    );
    for target in keys.into_iter().take(2).chain(unit_targets.clone()) {
        compare(BodyVerb::Move(target), None);
        compare(BodyVerb::Attack(target), None);
    }
    assert!(
        table
            .decode(
                CandidateOrder::Body {
                    body,
                    verb: BodyVerb::Move(CandidateTarget::Vector { start, end }),
                },
                dotaoss_proto::QueueMode::Now,
            )
            .is_none()
    );
    assert!(
        table
            .decode(
                CandidateOrder::Body {
                    body,
                    verb: BodyVerb::Attack(CandidateTarget::Vector { start, end }),
                },
                dotaoss_proto::QueueMode::Now,
            )
            .is_none()
    );
    compare(BodyVerb::MoveDirection(start), None);
    unit_targets.for_each(|target| compare(BodyVerb::Take(target), None));
    let row = &table.controlled_bodies()[body];
    for (index, ability) in row.abilities.iter().enumerate() {
        compare(
            BodyVerb::Cast(index, ability.target),
            Some(ability.legality),
        );
        compare(BodyVerb::ToggleAuto(index), Some(ability.alternate));
        compare(BodyVerb::ConsumeEdda(index), None);
        for target in targets.clone().filter(|target| *target != ability.target) {
            compare(BodyVerb::Cast(index, target), None);
        }
    }
    for (index, item) in row.items.iter().enumerate() {
        compare(BodyVerb::Use(index, item.target), Some(item.legality));
        for target in targets.clone().filter(|target| *target != item.target) {
            compare(BodyVerb::Use(index, target), None);
        }
        for target in keys.into_iter().take(2).chain(entities.clone()) {
            compare(BodyVerb::Put(item.slot, target), None);
        }
        compare(BodyVerb::Sell(item.slot), None);
        compare(BodyVerb::Disassemble(item.slot), None);
        compare(BodyVerb::SwitchWard(item.slot), None);
        for locked in [false, true] {
            compare(
                BodyVerb::SetCombineLock {
                    slot: item.slot,
                    locked,
                },
                None,
            );
        }
        for to in (0..=ItemSlot::NEUTRAL.index()).filter_map(ItemSlot::new) {
            compare(
                BodyVerb::Swap {
                    from: item.slot,
                    to,
                },
                None,
            );
        }
    }
}

/// A started mid match for the seat's hero beside an allied Axe, seen by everyone, with gold to
/// spend, and the match's statics for the seat's client.
struct Parity {
    local: LocalMatch,
    info: dotaoss_proto::MatchInfo,
}

impl std::ops::Deref for Parity {
    type Target = LocalMatch;
    fn deref(&self) -> &LocalMatch {
        &self.local
    }
}

impl std::ops::DerefMut for Parity {
    fn deref_mut(&mut self) -> &mut LocalMatch {
        &mut self.local
    }
}

fn parity_match(hero: HeroId) -> Parity {
    parity_match_on(hero, dotaoss_core::Catalogue::FULL)
}

fn parity_match_on(hero: HeroId, catalogue: dotaoss_core::Catalogue) -> Parity {
    let mut config = mid_config();
    config.picks[0].hero = hero;
    let mut ally = config.picks[0];
    ally.slot = SlotId::of::<2>();
    ally.hero = HeroId::AXE;
    config.picks.push(ally);
    config.catalogue = catalogue;
    config.cheats = true;
    config.neutral_items = true;
    let info = config.info();
    let (mut local, _) = LocalMatch::new_with(&crate::KITS, &config, &[]).expect("local match");
    let cheats = [
        Cheat::StartGame,
        Cheat::AllVision { on: true },
        Cheat::Gold {
            amount: dotaoss_proto::CheatGold::of::<20_000>(),
        },
    ];
    let orders: Vec<_> = cheats
        .into_iter()
        .enumerate()
        .map(|(index, cheat)| {
            OutgoingOrder::cheat(
                index as u32 + 1,
                None,
                cheat,
                dotaoss_proto::Tick::new(local.tick()),
            )
        })
        .collect();
    local.step(&[&orders, &[], &[]]).expect("setup");
    Parity { local, info }
}

/// The seat client's verdict on an order, and the server's admission of the same order.
fn client_and_server(
    parity: &mut Parity,
    order: Order,
) -> (
    dotaoss_core::admission::Verdict,
    Result<(), dotaoss_proto::RejectReason>,
) {
    let local = &mut parity.local;
    let session = session_from(local, &parity.info);
    let client = session
        .admission_facts()
        .expect("seat admission facts")
        .admit(None, order, dotaoss_proto::QueueMode::Now);
    let mut server_order = order;
    server_order.visit_ids(&mut |id| *id = wire_id(local.entity_named(0, *id).expect("handle")));
    (
        client,
        local.world().validate_order(SEAT, None, &server_order),
    )
}

#[test]
fn a_second_moon_shard_is_buyable_after_consuming_one_on_client_and_server() {
    let mut local = parity_match(HeroId::LION);
    let hero = local.hero_of(0).expect("hero");
    stand_in_secret_shop(local.world_mut(), hero);
    local.world_mut().seats[0].upgrades.moon_shard = true;
    let moon = dotaoss_core::item_by_key("item_moon_shard").expect("moon shard");
    let (client, server) = client_and_server(&mut local, Order::Buy { item: moon });
    assert_eq!(server, Ok(()));
    assert_eq!(client, dotaoss_core::admission::Verdict::Legal);
}

#[test]
fn a_gem_bought_into_the_stash_moves_out_and_back_in_at_the_shop() {
    let mut local = parity_match(HeroId::LION);
    let hero = local.hero_of(0).expect("hero");
    let gem = dotaoss_core::item_by_key("item_gem").expect("gem");
    let world = local.world_mut();
    for slot in 0..dotaoss_core::rules::INVENTORY_SLOTS {
        world.inventory.get_mut(hero).unwrap().slots[slot] =
            Some(ItemStack::bought(ItemId::IRON_BRANCH, SEAT, 0).unwrap());
    }
    world.seats[0].stash.slots.fill(None);
    assert!(world.buy(SEAT, gem, &mut Vec::new()));
    assert_eq!(world.seats[0].stash.slots[0].map(|s| s.id), Some(gem));
    let stash = ItemSlot::new(dotaoss_core::BAG_SLOTS as u8).expect("stash slot fits");
    let out = Order::Swap {
        from: stash,
        to: ItemSlot::of::<0>(),
    };
    let (client, server) = client_and_server(&mut local, out);
    assert_eq!(server, Ok(()));
    assert_eq!(client, dotaoss_core::admission::Verdict::Legal);
    let world = local.world_mut();
    assert!(world.move_item(SEAT, hero, dotaoss_core::BAG_SLOTS, 0));
    assert_eq!(world.held_in_bag(hero, 0).map(|s| s.id), Some(gem));
    let back = Order::Swap {
        from: ItemSlot::of::<0>(),
        to: stash,
    };
    let (client, server) = client_and_server(&mut local, back);
    assert_eq!(
        server,
        Ok(()),
        "the stash that took the bought Gem takes it back"
    );
    assert_eq!(client, dotaoss_core::admission::Verdict::Legal);
    let world = local.world_mut();
    assert!(world.move_item(SEAT, hero, 0, dotaoss_core::BAG_SLOTS));
    assert_eq!(world.seats[0].stash.slots[0].map(|s| s.id), Some(gem));
}

#[test]
fn the_backpack_still_refuses_a_gem_on_client_and_server() {
    let mut local = parity_match(HeroId::LION);
    let hero = local.hero_of(0).expect("hero");
    let gem = dotaoss_core::item_by_key("item_gem").expect("gem");
    local.world_mut().inventory.get_mut(hero).unwrap().slots[0] =
        Some(ItemStack::bought(gem, SEAT, 0).unwrap());
    let order = Order::Swap {
        from: ItemSlot::of::<0>(),
        to: ItemSlot::new(dotaoss_core::rules::INVENTORY_SLOTS as u8).expect("backpack slot fits"),
    };
    let (client, server) = client_and_server(&mut local, order);
    assert_eq!(server, Err(dotaoss_proto::RejectReason::ItemRestricted));
    assert_eq!(
        client,
        dotaoss_core::admission::Verdict::Illegal(dotaoss_proto::RejectReason::ItemRestricted)
    );
}

#[test]
fn a_stashed_tp_scroll_stows_into_town_portal_with_client_server_parity() {
    let mut local = parity_match(HeroId::LION);
    let hero = local.hero_of(0).expect("hero");
    let stash0 = ItemSlot::new(dotaoss_core::BAG_SLOTS as u8).expect("stash slot");
    let backpack0 =
        ItemSlot::new(dotaoss_core::rules::INVENTORY_SLOTS as u8).expect("backpack slot");
    let aegis = dotaoss_core::item_by_key("item_aegis").expect("aegis");

    // 1. Stash(TP) -> empty Bag(0), Backpack(6), and occupied Bag(0)[Aegis] are all Legal on both
    //    client and server, and stow into town_portal without touching Bag(0..9).
    for (target_slot, put_aegis, expected_charges) in [
        (ItemSlot::of::<0>(), false, 2),
        (backpack0, false, 3),
        (ItemSlot::of::<0>(), true, 4),
    ] {
        let world = local.world_mut();
        world.seats[0].stash.slots[0] =
            ItemStack::bought(ItemId::TOWN_PORTAL_SCROLL, SEAT, world.tick);
        if put_aegis {
            world.inventory.get_mut(hero).unwrap().slots[0] =
                Some(ItemStack::granted(aegis, SEAT, world.tick, 1));
        }
        let order = Order::Swap {
            from: stash0,
            to: target_slot,
        };
        let (client, server) = client_and_server(&mut local, order);
        assert_eq!(server, Ok(()));
        assert_eq!(client, dotaoss_core::admission::Verdict::Legal);
        let world = local.world_mut();
        assert!(world.move_item(
            SEAT,
            hero,
            dotaoss_core::BAG_SLOTS,
            usize::from(target_slot.index())
        ));
        assert_eq!(world.seats[0].stash.slots[0], None);
        assert_eq!(
            world
                .inventory
                .get(hero)
                .and_then(|bag| bag.town_portal.flatten())
                .map(|s| s.charges),
            Some(expected_charges)
        );
        assert!(
            world
                .inventory
                .get(hero)
                .unwrap()
                .slots
                .iter()
                .flatten()
                .all(|s| s.id != ItemId::TOWN_PORTAL_SCROLL)
        );
        if put_aegis {
            assert_eq!(world.held_in_bag(hero, 0).map(|s| s.id), Some(aegis));
            world.inventory.get_mut(hero).unwrap().slots[0] = None;
        }
    }

    // 2. Bag(0)[Iron Branch] -> Stash(0)[TP] moves Iron Branch to stash and stows TP.
    {
        let world = local.world_mut();
        world.inventory.get_mut(hero).unwrap().slots[0] =
            ItemStack::bought(ItemId::IRON_BRANCH, SEAT, world.tick);
        world.seats[0].stash.slots[0] =
            ItemStack::bought(ItemId::TOWN_PORTAL_SCROLL, SEAT, world.tick);
    }
    let reverse = Order::Swap {
        from: ItemSlot::of::<0>(),
        to: stash0,
    };
    let (client, server) = client_and_server(&mut local, reverse);
    assert_eq!(server, Ok(()));
    assert_eq!(client, dotaoss_core::admission::Verdict::Legal);
    let world = local.world_mut();
    assert!(world.move_item(SEAT, hero, 0, dotaoss_core::BAG_SLOTS));
    assert_eq!(world.held_in_bag(hero, 0), None);
    assert_eq!(
        world.seats[0].stash.slots[0].map(|s| s.id),
        Some(ItemId::IRON_BRANCH)
    );
    assert_eq!(
        world
            .inventory
            .get(hero)
            .and_then(|bag| bag.town_portal.flatten())
            .map(|s| s.charges),
        Some(5)
    );
    world.seats[0].stash.slots[0] = None;

    // 3. Courier (no town_portal slot) still moves TP scroll from stash into its own bag slot 0.
    let courier = local.world().seats[0].courier.expect("courier");
    let world = local.world_mut();
    world.seats[0].stash.slots[0] = ItemStack::bought(ItemId::TOWN_PORTAL_SCROLL, SEAT, world.tick);
    let courier_swap = Order::Swap {
        from: stash0,
        to: ItemSlot::of::<0>(),
    };
    assert_eq!(
        world.swap_refusal(courier, &world.seats[0], dotaoss_core::BAG_SLOTS, 0),
        None
    );
    assert!(world.move_item(SEAT, courier, dotaoss_core::BAG_SLOTS, 0));
    assert_eq!(
        world.held_in_bag(courier, 0).map(|s| s.id),
        Some(ItemId::TOWN_PORTAL_SCROLL)
    );
    assert_eq!(
        local
            .world()
            .validate_order(SEAT, Some(crate::game::wire_id(courier)), &courier_swap),
        Err(dotaoss_proto::RejectReason::EmptySlot)
    );
}

#[test]
fn an_item_whose_recipe_lies_past_the_catalogue_is_refused_before_anything_is_spent() {
    let catalogue = dotaoss_core::Catalogue::first(ItemId::FALCON_BLADE.0 + 1).expect("prefix");
    let recipe = dotaoss_core::item_by_key("item_recipe_falcon_blade").expect("recipe");
    assert!(catalogue.sold(ItemId::FALCON_BLADE).is_some());
    assert!(!catalogue.holds(recipe), "the recipe is past the prefix");
    let mut local = parity_match_on(HeroId::LION, catalogue);
    // A client refuses such a shop at the door ("names a part it does not sell"); the server
    // still plays the prefix it was given, and must not sell past it.
    assert!(MatchStatic::new(&local.info).is_err());
    let order = Order::Buy {
        item: ItemId::FALCON_BLADE,
    };
    assert_eq!(
        local.world().validate_order(SEAT, None, &order),
        Err(dotaoss_proto::RejectReason::UnknownItem)
    );
    let world = local.world_mut();
    let hero = world.seats[0].unit.expect("hero");
    let gold = world.seats[0].gold;
    let mut events = Vec::new();
    assert!(!world.buy(SEAT, ItemId::FALCON_BLADE, &mut events));
    assert!(events.is_empty());
    assert_eq!(world.seats[0].gold, gold);
    assert_eq!(world.seats[0].stash.held().count(), 0);
    assert!(
        world
            .inventory
            .get(hero)
            .expect("bag")
            .held()
            .all(|held| catalogue.holds(held.id)),
        "no part past the catalogue is ever held"
    );
}

/// A seat hero holding `item` in slot 0 beside an allied hero, lane creep and its own courier.
fn beside_allies(item: ItemId) -> (Parity, [Entity; 4]) {
    let mut local = parity_match(HeroId::LION);
    let hero = local.hero_of(0).expect("hero");
    let ally = local.hero_of(2).expect("allied hero");
    let world = local.world_mut();
    let at = world.pos(hero).expect("standing");
    world.transform.get_mut(ally).unwrap().pos = at + Vec2::from_ints(120, 0);
    let creep = world.spawn_unit(
        &dotaoss_core::MELEE_CREEP,
        Team::Radiant,
        at + Vec2::from_ints(0, 120),
    );
    let courier = world.seats[0].courier.expect("courier");
    world.transform.get_mut(courier).unwrap().pos = at + Vec2::from_ints(-120, 0);
    world.inventory.get_mut(hero).unwrap().slots[0] =
        Some(ItemStack::bought(item, SEAT, 0).unwrap());
    world.health.get_mut(ally).unwrap().hp -= Fixed::from_int(100);
    world.settle();
    (local, [hero, ally, creep, courier])
}

fn use_on(
    local: &mut Parity,
    on: Entity,
) -> (
    dotaoss_core::admission::Verdict,
    Result<(), dotaoss_proto::RejectReason>,
) {
    // The seat is told of everything first, so each body has its handle.
    local.restate();
    let target = local.handle_of(0, on).expect("seen");
    client_and_server(
        local,
        Order::Use {
            slot: ItemSlot::of::<0>(),
            target: dotaoss_proto::Target::Unit(target),
        },
    )
}

#[test]
fn salve_and_clarity_reach_allied_heroes_alone_on_client_and_server() {
    use dotaoss_core::admission::Verdict;
    use dotaoss_proto::RejectReason::WrongTargetKind;
    for item in [ItemId::HEALING_SALVE, ItemId::CLARITY] {
        let (mut local, [hero, ally, creep, courier]) = beside_allies(item);
        for on in [creep, courier] {
            let (client, server) = use_on(&mut local, on);
            assert_eq!(server, Err(WrongTargetKind), "{item:?} on a non-hero ally");
            assert_eq!(client, Verdict::Illegal(WrongTargetKind), "{item:?}");
            let charges = local.world().charges_in(hero, 0);
            assert!(!local.world_mut().begin_item(
                hero,
                0,
                dotaoss_proto::Target::Unit(wire_id(on))
            ));
            assert_eq!(
                local.world().charges_in(hero, 0),
                charges,
                "nothing is spent"
            );
        }
        for on in [ally, hero] {
            let (client, server) = use_on(&mut local, on);
            assert_eq!(server, Ok(()), "{item:?} on a hero of the side");
            assert_ne!(client, Verdict::Illegal(WrongTargetKind), "{item:?}");
        }
    }
}

#[test]
fn shadow_amulet_fades_allied_heroes_alone_on_client_and_server() {
    use dotaoss_core::admission::Verdict;
    use dotaoss_proto::RejectReason::WrongTargetKind;
    let (mut local, [hero, ally, creep, courier]) = beside_allies(ItemId::SHADOW_AMULET);
    for on in [creep, courier] {
        let (client, server) = use_on(&mut local, on);
        assert_eq!(server, Err(WrongTargetKind));
        assert_eq!(client, Verdict::Illegal(WrongTargetKind));
        assert!(
            !local
                .world_mut()
                .begin_item(hero, 0, dotaoss_proto::Target::Unit(wire_id(on)))
        );
        assert!(!local.world().has_effect(on, EffectId::SHADOW_AMULET_FADE));
    }
    let (client, server) = use_on(&mut local, ally);
    assert_eq!(server, Ok(()));
    assert_eq!(client, Verdict::Legal);
    assert!(
        local
            .world_mut()
            .begin_item(hero, 0, dotaoss_proto::Target::Unit(wire_id(ally)))
    );
}

fn seat_order(local: &LocalMatch, seq: u32, order: Order) -> OutgoingOrder {
    OutgoingOrder::unit(
        seq,
        None,
        order,
        dotaoss_proto::Tick::new(local.tick()),
        dotaoss_proto::QueueMode::Now,
    )
}

fn seat_cheat(local: &LocalMatch, seq: u32, cheat: Cheat) -> OutgoingOrder {
    OutgoingOrder::cheat(seq, None, cheat, dotaoss_proto::Tick::new(local.tick()))
}

#[test]
fn a_second_craft_in_the_tick_that_consumed_the_offer_is_refused_before_spending() {
    use dotaoss_proto::RejectReason;
    const CRAFT: Order = Order::CraftNeutral {
        artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
        enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
    };
    for dead in [false, true] {
        let mut local = parity_match(HeroId::LION);
        let setup = [
            seat_cheat(
                &local,
                10,
                Cheat::SetGameTime {
                    seconds: dotaoss_proto::CheatGameTime::of::<900>(),
                },
            ),
            seat_cheat(
                &local,
                11,
                Cheat::Madstone {
                    amount: dotaoss_proto::CheatMadstone::of::<16>(),
                },
            ),
        ];
        local.step(&[&setup, &[], &[]]).expect("setup");
        if dead {
            let (hero, foe) = (local.hero_of(0).unwrap(), local.hero_of(1).unwrap());
            local.world_mut().kill_by_hp_removal(foe, hero);
            local.step(&[&[], &[], &[]]).expect("fall");
            assert!(local.world().seats[0].dead());
        }
        let before = local.world().neutral_crafting.seats[0];
        let offer = before.offer.expect("an offer");
        let cost = dotaoss_core::neutral_craft_cost(before.crafted_tier, before.recrafts).unwrap();
        assert!(
            before.madstone >= 2 * cost,
            "both could pay: only the offer stops the second"
        );
        let twice = [seat_order(&local, 12, CRAFT), seat_order(&local, 13, CRAFT)];
        let streams = local.step(&[&twice, &[], &[]]).expect("crafts");
        let refused: Vec<_> = streams[0]
            .iter()
            .filter_map(|msg| match msg {
                ServerMsg::OrderRejected { seq, reason, .. } => Some((*seq, *reason)),
                _ => None,
            })
            .collect();
        assert_eq!(refused, [(13, RejectReason::NotReady)], "dead: {dead}");
        let after = local.world().neutral_crafting.seats[0];
        assert_eq!(
            after.madstone,
            before.madstone - cost,
            "one offer, one payment"
        );
        assert_eq!(after.crafted_tier, offer.tier.max(before.crafted_tier));
        let hero = local.hero_of(0).unwrap();
        let slot = local
            .world()
            .inventory
            .get(hero)
            .unwrap()
            .neutral
            .expect("crafted");
        assert_eq!(
            Some(slot.artifact.id),
            offer.artifact(0),
            "the first offer's choice"
        );
        local.step(&[&[], &[], &[]]).expect("next tick");
        assert_ne!(
            local.world().validate_order(SEAT, None, &CRAFT),
            Err(RejectReason::NotReady),
            "the next tick's offer is open again"
        );
    }
}

#[test]
fn a_craft_from_a_view_before_the_last_craft_cannot_spend_the_next_offer() {
    let mut local = parity_match(HeroId::LION);
    let setup = [
        seat_cheat(
            &local,
            10,
            Cheat::SetGameTime {
                seconds: dotaoss_proto::CheatGameTime::of::<900>(),
            },
        ),
        seat_cheat(
            &local,
            11,
            Cheat::Madstone {
                amount: dotaoss_proto::CheatMadstone::of::<16>(),
            },
        ),
    ];
    local.step(&[&setup, &[], &[]]).expect("setup");
    let craft = Order::CraftNeutral {
        artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
        enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
    };
    let first = seat_order(&local, 12, craft);
    let stale = seat_order(&local, 13, craft);
    local.step(&[&[first], &[], &[]]).expect("first craft");
    let after_first = local.world().neutral_crafting.seats[0];
    assert_eq!(local.world().validate_order(SEAT, None, &craft), Ok(()));
    let streams = local.step(&[&[stale], &[], &[]]).expect("stale craft");
    assert!(streams[0].iter().any(|msg| matches!(
        msg,
        ServerMsg::OrderRejected {
            seq: 13,
            reason: dotaoss_proto::RejectReason::NotReady,
            ..
        }
    )));
    assert_eq!(
        local.world().neutral_crafting.seats[0].madstone,
        after_first.madstone
    );
}

#[test]
fn admission_spectator_record_completeness_and_exactness_contract() {
    use crate::chat::SeatChat;
    use crate::game::OrderDelay;
    use crate::session::Match;
    use dotaoss_core::admission::{
        Facts, PendingOrder, PendingOrders, TargetQuery, UnknownReason, Verdict, admit, prepare,
    };
    use dotaoss_core::match_info::MatchGeometry;
    use dotaoss_proto::{AbilitySlot, Pick, TalentSlot, Target, UpgradeKind};

    let mut cfg = mid_config();
    cfg.cheats = false;
    cfg.neutral_items = true;
    cfg.picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::LINA,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Radiant,
            hero: HeroId::ABADDON,
        },
        Pick {
            slot: SlotId::of::<2>(),
            team: Team::Dire,
            hero: HeroId::LION,
        },
        Pick {
            slot: SlotId::of::<3>(),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let mut m =
        Match::from_config_with(&crate::KITS, &cfg, &[OrderDelay::NONE; 4], SeatChat::Pings)
            .expect("match");
    let geometry = MatchGeometry::new(m.info()).expect("geometry");

    // Step 1 tick so initial units and sight settle.
    let _ = m.step();

    let assert_spectator_phase = |m: &mut Match, label: &str| {
        let mut checked = 0usize;
        let mut legal = 0usize;
        let mut illegal = 0usize;
        let mut unknown_purchase_history = 0usize;
        let mut unknown_dynamic_ground = 0usize;
        let record = m.record().clone();
        let world = m.test_world();
        let rad_courier = world.seats[0].courier.map(wire_id);
        let rad_ally_id = world.seats[1].unit.map(wire_id);
        let dire_hero_id = world.seats[2].unit.map(wire_id);

        for seat in [
            SlotId::of::<0>(),
            SlotId::of::<1>(),
            SlotId::of::<2>(),
            SlotId::of::<3>(),
        ] {
            let player = record.view.player(seat).expect("player");
            // Abandoned seats cannot submit orders in `dotaoss_server` and have their bit
            // removed from `controllable_by` (`project_control_mask`); their hero is still
            // exercised as a shared-control named target from `SlotId::of::<0>()`.
            if player.abandoned {
                continue;
            }
            let facts = Facts::from_spectator(&record, seat, &geometry).expect("spectator facts");
            assert!(!facts.cheats());
            assert_eq!(facts.neutral_items(), Some(true));
            let hero_id = player.unit;
            let fountain = dotaoss_core::fountain_pos(facts.map(), player.team);

            let mut orders: Vec<(Option<EntityId>, Order, bool)> = vec![
                (
                    None,
                    Order::Move {
                        target: dotaoss_proto::NavTarget::None,
                    },
                    false,
                ),
                (
                    None,
                    Order::Move {
                        target: dotaoss_proto::NavTarget::Pos(fountain),
                    },
                    false,
                ),
                (
                    None,
                    Order::Move {
                        target: dotaoss_proto::NavTarget::Pos(fountain),
                    },
                    true,
                ),
                (None, Order::MoveDirection { toward: fountain }, false),
                (None, Order::Patrol { to: fountain }, false),
                (
                    None,
                    Order::Attack {
                        target: dotaoss_proto::AttackTarget::None,
                    },
                    false,
                ),
                (
                    None,
                    Order::Attack {
                        target: dotaoss_proto::AttackTarget::Pos(fountain),
                    },
                    false,
                ),
                (
                    None,
                    Order::CraftNeutral {
                        artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
                        enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
                    },
                    false,
                ),
                (None, Order::LearnAttributeBonus, false),
                (
                    None,
                    Order::ChooseUpgrade {
                        upgrade: UpgradeKind::Shard,
                        option: core::num::NonZeroU8::new(1).expect("nonzero"),
                    },
                    false,
                ),
                (
                    None,
                    Order::ChooseUpgrade {
                        upgrade: UpgradeKind::Scepter,
                        option: core::num::NonZeroU8::new(1).expect("nonzero"),
                    },
                    false,
                ),
            ];
            for seat_order in [
                dotaoss_proto::SeatOrder::Glyph,
                dotaoss_proto::SeatOrder::Buyback,
                dotaoss_proto::SeatOrder::Scan {
                    at: dotaoss_proto::MapPos::clamped(fountain),
                },
                dotaoss_proto::SeatOrder::EjectFromStash {
                    slot: dotaoss_proto::StashSlot::of::<9>(),
                },
                dotaoss_proto::SeatOrder::EjectFromStash {
                    slot: dotaoss_proto::StashSlot::of::<10>(),
                },
            ] {
                let verdict = dotaoss_core::admission::admit_seat(&facts, seat_order);
                let expected: dotaoss_core::admission::Verdict =
                    m.test_world().validate_seat_order(seat, seat_order).into();
                assert_eq!(
                    verdict, expected,
                    "phase={label} seat={seat:?} seat_order={seat_order:?}: exactness mismatch"
                );
                checked += 1;
                if verdict.is_legal() {
                    legal += 1;
                } else {
                    illegal += 1;
                }
            }
            let sample_cheat = Cheat::Gold {
                amount: dotaoss_proto::CheatGold::of::<100>(),
            };
            assert_eq!(
                dotaoss_core::admission::admit_cheat(&facts, None, &sample_cheat),
                m.test_world()
                    .validate_cheat(seat, None, &sample_cheat)
                    .into(),
                "phase={label} seat={seat:?} cheat exactness mismatch"
            );
            checked += 1;
            // Named-unit selectors: own courier, enemy hero, and shared ally hero.
            for named in [rad_courier, rad_ally_id, dire_hero_id]
                .into_iter()
                .flatten()
            {
                orders.push((
                    Some(named),
                    Order::CraftNeutral {
                        artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
                        enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
                    },
                    false,
                ));
                orders.push((
                    Some(named),
                    Order::Move {
                        target: dotaoss_proto::NavTarget::Pos(fountain),
                    },
                    false,
                ));
                orders.push((
                    Some(named),
                    Order::Buy {
                        item: ItemId::CIRCLET,
                    },
                    false,
                ));
                orders.push((
                    Some(named),
                    Order::Sell {
                        slot: ItemSlot::of::<0>(),
                    },
                    false,
                ));
            }
            let hud_slots = hero_id
                .and_then(|id| record.view.unit(id))
                .map_or(0, |unit| unit.abilities.len());
            for slot in (0..6u8).filter_map(AbilitySlot::new) {
                orders.push((None, Order::Learn { slot }, false));
                orders.push((
                    None,
                    Order::Cast {
                        slot,
                        target: Target::None,
                    },
                    false,
                ));
                orders.push((
                    None,
                    Order::Cast {
                        slot,
                        target: Target::Pos(fountain),
                    },
                    false,
                ));
                orders.push((
                    None,
                    Order::Cast {
                        slot,
                        target: Target::Vector {
                            start: fountain,
                            end: Vec2::from_ints(7_000, 7_000),
                        },
                    },
                    false,
                ));
            }
            assert_eq!(AbilitySlot::new(100), None);
            for slot in (0..hud_slots as u8).filter_map(AbilitySlot::new) {
                orders.push((None, Order::ToggleAuto { slot }, false));
                orders.push((None, Order::ConsumeEdda { slot }, false));
            }
            for talent in (0..TalentSlot::COUNT).filter_map(TalentSlot::new) {
                orders.push((None, Order::LearnTalent { talent }, false));
            }
            for item in dotaoss_core::Catalogue::FULL.sold_items() {
                orders.push((None, Order::Buy { item }, false));
            }
            for slot in [
                ItemSlot::of::<0>(),
                ItemSlot::of::<1>(),
                ItemSlot::of::<2>(),
                ItemSlot::of::<6>(),
                ItemSlot::TOWN_PORTAL,
                ItemSlot::NEUTRAL,
            ] {
                orders.push((
                    None,
                    Order::Use {
                        slot,
                        target: Target::None,
                    },
                    false,
                ));
                orders.push((None, Order::Sell { slot }, false));
                orders.push((None, Order::SwitchWard { slot }, false));
                orders.push((None, Order::Disassemble { slot }, false));
                orders.push((None, Order::SetCombineLock { slot, locked: true }, false));
                orders.push((
                    None,
                    Order::Swap {
                        from: slot,
                        to: ItemSlot::of::<1>(),
                    },
                    false,
                ));
                orders.push((
                    None,
                    Order::Put {
                        slot,
                        target: dotaoss_proto::PutTarget::None,
                    },
                    false,
                ));
                orders.push((
                    None,
                    Order::Put {
                        slot,
                        target: dotaoss_proto::PutTarget::Pos(fountain),
                    },
                    false,
                ));
            }
            orders.push((
                None,
                Order::Use {
                    slot: ItemSlot::TOWN_PORTAL,
                    target: Target::Pos(fountain),
                },
                false,
            ));
            for target_unit in &record.view.units {
                let visible = target_unit.seen_by.is_none_or(|seen| seen.by(player.team));
                orders.push((
                    None,
                    Order::Move {
                        target: dotaoss_proto::NavTarget::Unit(target_unit.id),
                    },
                    false,
                ));
                orders.push((
                    None,
                    Order::Attack {
                        target: dotaoss_proto::AttackTarget::Unit(target_unit.id),
                    },
                    false,
                ));
                orders.push((
                    None,
                    Order::Take {
                        target: dotaoss_proto::TakeTarget(target_unit.id),
                    },
                    false,
                ));
                orders.push((
                    None,
                    Order::Cast {
                        slot: AbilitySlot::of::<0>(),
                        target: Target::VectorUnit {
                            unit: target_unit.id,
                            end: fountain,
                        },
                    },
                    false,
                ));
                // Self/ally unit-targeted casts and fogged enemy targets must never yield Unknown.
                if !visible || target_unit.team == player.team {
                    for slot in (0..4u8).filter_map(AbilitySlot::new) {
                        orders.push((
                            None,
                            Order::Cast {
                                slot,
                                target: Target::Unit(target_unit.id),
                            },
                            false,
                        ));
                    }
                    orders.push((
                        None,
                        Order::Use {
                            slot: ItemSlot::of::<0>(),
                            target: Target::Unit(target_unit.id),
                        },
                        false,
                    ));
                    orders.push((
                        None,
                        Order::Put {
                            slot: ItemSlot::of::<0>(),
                            target: dotaoss_proto::PutTarget::Unit(target_unit.id),
                        },
                        false,
                    ));
                }
            }

            // Verify every view-observable order class matches server exactly and explicitly
            // account for every expected non-view Unknown (PurchaseHistory, DynamicGround, and
            // delegated shared-ally CraftNeutral whose private offer belongs to the ally seat).
            for (unit, order, queue) in orders {
                let queue = if queue {
                    dotaoss_proto::QueueMode::Append
                } else {
                    dotaoss_proto::QueueMode::Now
                };
                let verdict = admit(&facts, unit, order, queue);
                let expected: Verdict =
                    m.test_world().check_order(seat, unit, &order, queue).into();
                match verdict {
                    Verdict::Unknown(UnknownReason::PurchaseHistory) => {
                        assert!(
                            matches!(order, Order::Sell { .. } | Order::Disassemble { .. }),
                            "unexpected PurchaseHistory for {order:?}"
                        );
                        unknown_purchase_history += 1;
                        continue;
                    }
                    Verdict::Unknown(UnknownReason::DynamicGround) => {
                        assert!(
                            matches!(
                                order,
                                Order::Use {
                                    slot: ItemSlot::TOWN_PORTAL,
                                    ..
                                } | Order::Put { .. }
                            ),
                            "unexpected DynamicGround for {order:?}"
                        );
                        unknown_dynamic_ground += 1;
                        continue;
                    }
                    Verdict::Unknown(_) => {
                        panic!(
                            "phase={label} seat={seat:?} unit={unit:?} order={order:?} queue={queue:?}: SpectatorRecord returned {verdict:?} (server={expected:?})"
                        );
                    }
                    _ => {}
                }
                assert_eq!(
                    verdict, expected,
                    "phase={label} seat={seat:?} unit={unit:?} order={order:?} queue={queue:?}: exactness mismatch"
                );
                checked += 1;
                if verdict.is_legal() {
                    legal += 1;
                } else {
                    illegal += 1;
                }
            }

            // Verify Prepared::{check, check_unit, check_vector_unit} match admit both with an
            // empty ledger and with non-empty PendingOrders (P1-1).
            if hero_id.is_some() {
                let mut pending = PendingOrders::default();
                pending.bind_hero(hero_id);
                pending.push(PendingOrder::unit(
                    1,
                    None,
                    Order::Cast {
                        slot: AbilitySlot::of::<0>(),
                        target: Target::Pos(fountain),
                    },
                    dotaoss_proto::QueueMode::Now,
                ));
                pending.push(PendingOrder::unit(
                    2,
                    None,
                    Order::Buy {
                        item: ItemId::CIRCLET,
                    },
                    dotaoss_proto::QueueMode::Now,
                ));
                pending.push(PendingOrder::seat(3, dotaoss_proto::SeatOrder::Glyph));
                let pending_facts = Facts::from_spectator(&record, seat, &geometry)
                    .expect("spectator facts")
                    .with_pending(&pending);
                for (mode, f) in [("empty", &facts), ("pending", &pending_facts)] {
                    for query in [
                        TargetQuery::Move,
                        TargetQuery::Attack,
                        TargetQuery::Cast(AbilitySlot::of::<0>()),
                        TargetQuery::Cast(AbilitySlot::of::<1>()),
                        TargetQuery::Use(ItemSlot::of::<0>()),
                        TargetQuery::Use(ItemSlot::TOWN_PORTAL),
                        TargetQuery::Put(ItemSlot::of::<0>()),
                        TargetQuery::Take,
                    ] {
                        let prep = prepare(f, None, query);
                        for target in [Target::None, Target::Pos(fountain)] {
                            let expected = query.order(target).map_or(
                                Verdict::Illegal(dotaoss_proto::RejectReason::WrongTargetKind),
                                |order| admit(f, None, order, dotaoss_proto::QueueMode::Now),
                            );
                            assert_eq!(
                                prep.check(target),
                                expected,
                                "phase={label} mode={mode} seat={seat:?} query={query:?} target={target:?}"
                            );
                        }
                        for mark in &record.view.units {
                            let u_expected = query.order(Target::Unit(mark.id)).map_or(
                                Verdict::Illegal(dotaoss_proto::RejectReason::WrongTargetKind),
                                |order| admit(f, None, order, dotaoss_proto::QueueMode::Now),
                            );
                            assert_eq!(
                                prep.check_unit(mark),
                                u_expected,
                                "phase={label} mode={mode} seat={seat:?} query={query:?} mark={:?}",
                                mark.id
                            );
                            let v_expected = query
                                .order(Target::VectorUnit {
                                    unit: mark.id,
                                    end: fountain,
                                })
                                .map_or(
                                    Verdict::Illegal(dotaoss_proto::RejectReason::WrongTargetKind),
                                    |order| admit(f, None, order, dotaoss_proto::QueueMode::Now),
                                );
                            assert_eq!(
                                prep.check_vector_unit(mark, fountain),
                                v_expected,
                                "phase={label} mode={mode} seat={seat:?} query={query:?} vec_mark={:?}",
                                mark.id
                            );
                        }
                    }
                }
            }
        }
        assert!(
            checked > 500 && legal > 0 && illegal > 0,
            "phase={label}: expected non-trivial coverage (checked={checked}, legal={legal}, illegal={illegal})"
        );
        (unknown_purchase_history, unknown_dynamic_ground)
    };

    // Phase 1: pregame (Scan 0 charges untouched, neutral items before tier 1 -> NotReady,
    // cheats = false, starting gold 600, shop at fountain). Each of the 4 heroes starts with a
    // free TP scroll whose `Sell` checks `free_charges` (PurchaseHistory).
    let (ph1, dg1) = assert_spectator_phase(&mut m, "pregame");
    assert_eq!(
        ph1, 4,
        "expected 4 pregame starting-TP PurchaseHistory checks"
    );
    assert!(
        dg1 <= 16,
        "unexpected DynamicGround count in pregame: {dg1}"
    );

    // Phase 2: post-horn (>= 7:00) with neutral crafting offer, active Scan radar (active_radars > 0),
    // shared control of abandoned ally Abaddon, stash item, ward dispenser, and visible + fogged foes.
    let world = m.test_world_mut();
    let rad_hero = world.seats[0].unit.expect("lina");
    let rad_ally = world.seats[1].unit.expect("abaddon");
    let dire_hero = world.seats[2].unit.expect("lion");
    let dire_pudge = world.seats[3].unit.expect("pudge");
    world.cheats = true;
    world.cheat(
        SlotId::of::<0>(),
        None,
        Cheat::SetGameTime {
            seconds: dotaoss_proto::CheatGameTime::of::<500>(),
        },
        &mut Vec::new(),
    );
    world.cheat(
        SlotId::of::<0>(),
        None,
        Cheat::Madstone {
            amount: dotaoss_proto::CheatMadstone::of::<10>(),
        },
        &mut Vec::new(),
    );
    world.transform.get_mut(rad_hero).unwrap().pos = Vec2::from_ints(7_000, 7_000);
    world.transform.get_mut(rad_ally).unwrap().pos = Vec2::from_ints(7_120, 7_000);
    world.transform.get_mut(dire_hero).unwrap().pos = Vec2::from_ints(7_250, 7_000);
    // Abandon Radiant Abaddon so Radiant Lina has genuine cheats-off shared control over him.
    world.abandon_seat(SlotId::of::<1>());
    // Keep Dire Pudge deep in Dire fountain (fogged to Radiant).
    for (idx, e) in [rad_hero, rad_ally, dire_hero, dire_pudge]
        .into_iter()
        .enumerate()
    {
        let seat_slot = SlotId::new(idx as u8).expect("seat fits");
        let now_tick = world.tick;
        world.seats[idx].gold = 5_000;
        let bag = world.inventory.get_mut(e).unwrap();
        bag.slots[0] = ItemStack::bought(ItemId::BLINK_DAGGER, seat_slot, now_tick);
        bag.slots[1] = ItemStack::bought(ItemId::MANGO, seat_slot, now_tick);
        bag.slots[2] = ItemStack::bought(ItemId::WARD_DISPENSER, seat_slot, now_tick);
        world.seats[idx].stash.slots[0] = ItemStack::bought(ItemId::CIRCLET, seat_slot, now_tick);
        world.cheat(
            seat_slot,
            Some(e),
            Cheat::Levels { count: 10 },
            &mut Vec::new(),
        );
        if let Some(book) = world.abilities.get_mut(e) {
            for ab in &mut book.slots {
                ab.level = 1;
            }
        }
    }
    world.cheats = false;
    world.settle();
    m.test_invalidate_projections();
    let _ = m.step();

    // Neutral offer state lives directly on `PlayerView::neutral_offer` on every tick.
    let rec_offer = m.record().clone();
    let lina_offer =
        Facts::from_spectator(&rec_offer, SlotId::of::<0>(), &geometry).expect("lina offer facts");
    assert!(
        lina_offer
            .view()
            .player(SlotId::of::<0>())
            .and_then(|player| player.neutral_offer())
            .is_some(),
        "from_spectator must carry PlayerView::neutral_offer directly"
    );
    assert_eq!(
        admit(
            &lina_offer,
            None,
            Order::CraftNeutral {
                artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
                enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
            },
            dotaoss_proto::QueueMode::Now,
        ),
        Verdict::Legal
    );

    // Spend Radiant's Scan charges so `WorldView::scans` carries 2 active radars and 0 charges.
    for seq in 1..=2u32 {
        m.submit(
            SlotId::of::<0>(),
            seq,
            Some(m.tick()),
            crate::session::MatchCommand::Seat(dotaoss_proto::SeatOrder::Scan {
                at: dotaoss_proto::MapPos::from_ints(7_250, 7_000).expect("in map"),
            }),
        )
        .expect("submit scan");
        let _ = m.step();
    }

    let rec_mid = m.record().clone();
    let lina_mid =
        Facts::from_spectator(&rec_mid, SlotId::of::<0>(), &geometry).expect("lina mid facts");
    let lina_scan = lina_mid
        .view()
        .scans
        .iter()
        .find(|scan| scan.team == Team::Radiant)
        .expect("view-embedded scan state");
    assert_eq!(
        lina_scan.radars.len(),
        2,
        "from_spectator must expose active radars directly in WorldView::scans"
    );
    assert_eq!(
        dotaoss_core::admission::admit_seat(
            &lina_mid,
            dotaoss_proto::SeatOrder::Scan {
                at: dotaoss_proto::MapPos::from_ints(7_000, 7_000).expect("in map"),
            },
        ),
        Verdict::Illegal(dotaoss_proto::RejectReason::NoScanCharge)
    );

    let (ph2, dg2) = assert_spectator_phase(&mut m, "midgame_scan_spent_and_neutral_offer");
    assert!(
        dg2 > 0,
        "midgame phase must exercise DynamicGround ({dg2}); PurchaseHistory={ph2}"
    );

    // Verify hostile spell on visible Dire hero yields HostilitySight (shows vs can_see),
    // while the same spell on fogged Dire Pudge yields exact Illegal(UnknownTarget).
    let rec = m.record().clone();
    let lina_facts = Facts::from_spectator(&rec, SlotId::of::<0>(), &geometry).expect("lina facts");
    let visible_lion = wire_id(dire_hero);
    let fogged_pudge = wire_id(dire_pudge);
    let laguna_slot = AbilitySlot::new(
        rec.view
            .unit(wire_id(rad_hero))
            .unwrap()
            .abilities
            .iter()
            .position(|a| a.id == AbilityId::LAGUNA_BLADE)
            .expect("Laguna Blade") as u8,
    )
    .expect("laguna slot fits");
    assert_eq!(
        admit(
            &lina_facts,
            None,
            Order::Cast {
                slot: laguna_slot,
                target: Target::Unit(visible_lion),
            },
            dotaoss_proto::QueueMode::Now,
        ),
        Verdict::Unknown(UnknownReason::HostilitySight)
    );
    assert_eq!(
        admit(
            &lina_facts,
            None,
            Order::Cast {
                slot: laguna_slot,
                target: Target::Unit(fogged_pudge),
            },
            dotaoss_proto::QueueMode::Now,
        ),
        Verdict::Illegal(dotaoss_proto::RejectReason::UnknownTarget)
    );

    // Phase 3: kill Radiant Lina -> verify dead-hero buyback / buy / swap / craft_neutral / glyph / scan parity.
    let world = m.test_world_mut();
    world.kill_by_hp_removal(dire_hero, rad_hero);
    world.settle();
    m.test_invalidate_projections();
    let _ = m.step();
    let _ = assert_spectator_phase(&mut m, "dead_hero");
}

#[test]
fn candidate_table_observes_pending_orders_from_session() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_core::admission::UnknownReason;
    use dotaoss_proto::PlayerId;

    let mut local = scenario_with_cheats(HeroId::SHADOW_FIEND, State::Baseline, SEEDS[0], false);
    local.world_mut().glyphs[0].charges = 1;
    local.world_mut().glyphs[0].usable_at = 0;
    let mut session = session_of(&mut local);
    assert!(session.bind_connection(PlayerId(7)));
    let seen = session.current().expect("current view").tick;
    session
        .seated()
        .expect("seated")
        .issue(
            IssuedOrder::seat(dotaoss_proto::SeatOrder::Glyph),
            seen,
            |_| Ok::<_, ()>(()),
        )
        .expect("issue glyph");
    let table =
        SeatCandidateTable::from_session(&session).expect("candidate table with pending glyph");
    assert_eq!(
        table.seat_actions().glyph,
        OrderLegality::Unknown(UnknownReason::QueueState),
        "SeatCandidateTable must observe PendingOrders via session.admission_facts()"
    );
}
