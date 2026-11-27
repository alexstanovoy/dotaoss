use std::collections::BTreeSet;

use bota_client_core::candidate_table::{
    BodyVerb, CandidateOrder, CandidateTarget, OrderLegality, SeatCandidateTable,
};
use bota_client_core::{ClientSession, MatchStatic, SessionOptions};
use bota_core::{Control, Dispel, HEROES, ModFlags, ModifierKind, StatDelta};
use bota_proto::{
    AbilityId, Angle, Cheat, EffectId, EntityId, Fixed, HeroId, ItemId, ItemSlot, Order,
    OutgoingOrder, ServerMsg, SlotId, Team, UnitKind, Vec2,
};

use super::local::mid_config;
use crate::game::{Entity, IllusionLifetime, IllusionSpec, ItemStack, Modifier, World, wire_id};
use crate::local::LocalMatch;

const SEAT: SlotId = SlotId(0);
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
    examples: BTreeSet<String>,
}

impl Counts {
    fn compare(
        &mut self,
        local: &LocalMatch,
        resolved: bota_client_core::candidate_table::ResolvedCandidate,
    ) -> Option<Result<(), bota_proto::RejectReason>> {
        let issued = resolved.issued;
        let mut order = issued.order;
        let behind = |id: EntityId| wire_id(local.entity_named(0, id).expect("projected handle"));
        let named = issued.unit.map(behind);
        order.visit_ids(&mut |id| *id = behind(*id));
        let admission = if issued.queue {
            self.queued += 1;
            local.world().check_order(SEAT, named, &order, true)
        } else {
            local.world().validate_order(SEAT, named, &order)
        };
        self.orders += 1;
        let matches = match resolved.legality {
            OrderLegality::Legal => {
                self.legal += 1;
                self.false_legal += usize::from(admission.is_err());
                admission.is_ok()
            }
            OrderLegality::Illegal(_) => {
                self.illegal += 1;
                self.false_illegal += usize::from(admission.is_ok());
                admission.is_err()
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
    let mut counts = Counts::default();
    for (seed_index, seed) in SEEDS.into_iter().enumerate() {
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
            let mut local = scenario(hero, state, bits);
            let session = session_of(&mut local);
            let table = SeatCandidateTable::from_session(&session).expect("authorized table");
            assert_projection(&session, &table, state);
            let mut compare = |candidate, expected| {
                for queue in [false, true] {
                    let resolved = table.resolve(candidate, queue).expect("candidate decodes");
                    if !queue && let Some(expected) = expected {
                        assert_eq!(resolved.legality, expected, "{candidate:?}");
                    }
                    if let Some(admission) = counts.compare(&local, resolved) {
                        let shape = order_shape(&table, candidate, resolved.issued.order);
                        counts.examples.insert(format!(
                            "hero={hero:?} state={state:?} queue={queue} {shape}: {:?} vs {admission:?}",
                            resolved.legality,
                        ));
                    }
                }
            };
            check_candidates(&table, points(bits), &mut compare);
            counts.states += 1;
        }
    }
    println!(
        "states_tested={} orders_checked={} legal_count={} illegal_count={} unknown_count={} false_legal={} false_illegal={} queued={}",
        counts.states,
        counts.orders,
        counts.legal,
        counts.illegal,
        counts.unknown,
        counts.false_legal,
        counts.false_illegal,
        counts.queued,
    );
    assert_eq!(
        (counts.false_legal, counts.false_illegal),
        (0, 0),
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
        ItemStack::bought(ItemId::BLINK_DAGGER, SlotId(1), world.tick);
    let before = session_of(&mut before);
    let after = session_of(&mut after);
    let before_view = before.current().unwrap();
    assert!(
        !before_view
            .units
            .iter()
            .any(|unit| unit.owner == Some(SlotId(1)))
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
        let player = view.player(SlotId(1)).unwrap();
        assert!(player.gold.is_none() && player.stash.is_none() && player.backpack.is_none());
        assert!(session.neutral_crafting(SlotId(1)).is_none());
        let body = view.unit(player.unit.unwrap()).expect("enemy is visible");
        body.items[bota_core::rules::INVENTORY_SLOTS].map(|item| item.id)
    };
    assert_ne!(show_enemy(&before), show_enemy(&after));
    assert_same_candidates(&before, &after);
}

fn change_enemy_inventory_and_offer(local: &mut LocalMatch) {
    let enemy = local.hero_of(1).unwrap();
    let world = local.world_mut();
    let tick = world.tick;
    let slot = SlotId(1);
    world.seats[1].gold += 1_000;
    world.seats[1].stash.slots[0] = ItemStack::bought(ItemId::MANGO, slot, tick);
    let bag = world.inventory.get_mut(enemy).unwrap();
    bag.slots[bota_core::rules::INVENTORY_SLOTS] =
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
    world.transform.get_mut(hero).unwrap().pos = bota_core::fountain_pos(world.map, Team::Radiant);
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
    let mut config = mid_config();
    config.master_key[..8].copy_from_slice(&bits.to_le_bytes());
    config.picks[0].hero = hero;
    config.cheats = true;
    config.neutral_items = true;
    let (mut local, _) = LocalMatch::new(&config, &[]).expect("local match");
    let cheats = [
        Cheat::StartGame,
        Cheat::AllVision {
            on: !matches!(state, State::Baseline | State::Poor | State::QueueFull),
        },
        Cheat::Levels { count: 25 },
        Cheat::Gold {
            amount: if state == State::Poor { 0 } else { 20_000 },
        },
        Cheat::MaxAbilities,
        Cheat::Madstone {
            amount: if state == State::LowMadstone { 1 } else { 12 },
        },
    ];
    let orders: Vec<_> = cheats
        .into_iter()
        .enumerate()
        .map(|(index, cheat)| OutgoingOrder {
            seq: index as u32 + 1,
            unit: None,
            order: Order::Cheat { cheat },
            queue: false,
            seen: local.tick(),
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
        let craft = OutgoingOrder {
            seq: 7,
            unit: None,
            order: Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            },
            queue: false,
            seen: local.tick(),
        };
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
            world.put_modifier(hero, Modifier::new(modifier, Some(foe), None, Some(300)));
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
        State::SecretShop => {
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

fn combat_modifier(state: State, pos: Vec2) -> ModifierKind {
    let control = |control, effect| ModifierKind::Control { control, effect };
    let stat = |effect, flags| ModifierKind::StatMod {
        effect,
        dispel: Dispel::No,
        stackable: false,
        delta: StatDelta::ZERO,
        flags,
    };
    match state {
        State::Stunned => ModifierKind::Stunned,
        State::Silenced => control(Control::Silence, EffectId::SILENCED),
        State::Hexed => ModifierKind::Hexed {
            movespeed: 100,
            effect: EffectId::POISON_TOUCH_HEX,
            breaks: false,
        },
        State::Rooted => control(Control::Root, EffectId::ROOTED),
        State::Leashed => ModifierKind::PounceLeash {
            anchor_x: pos.x.raw,
            anchor_y: pos.y.raw,
            radius: 400,
        },
        State::Disarmed => ModifierKind::Disarmed,
        State::Broken => ModifierKind::Broken,
        State::Banished => stat(
            EffectId::ASTRAL_IMPRISONMENT_PRISON,
            ModFlags::OUT_OF_WORLD.and(ModFlags::STUNNED),
        ),
        State::Muted => stat(EffectId::DOOM, ModFlags::SILENCED.and(ModFlags::MUTED)),
        State::Taunted => ModifierKind::Taunted {
            effect: EffectId::BERSERKERS_CALL,
        },
        State::Feared => ModifierKind::Feared,
        State::HookFollowthrough => ModifierKind::HookFollowthrough,
        _ => unreachable!(),
    }
}

fn self_cyclone(world: &mut World, hero: Entity, bits: u64) {
    let item = if bits & 1 == 0 {
        ItemId::CYCLONE
    } else {
        ItemId::WIND_WAKER
    };
    let def = bota_core::item_def(item).unwrap();
    let bota_core::UseSpec::Cyclone {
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
        bota_proto::Target::None,
        ticks,
        drop_damage,
        ally_castable,
        movable_speed,
        def.cast_range
    ));
    assert!(world.muted(hero));
}

fn fill_queue(world: &mut World, hero: Entity, point: Vec2) {
    let mut queue = crate::game::OrderQueue::default();
    for seq in 0..bota_core::rules::MAX_QUEUED_ORDERS {
        assert!(queue.push(crate::game::Queued {
            order: Order::Move {
                target: bota_proto::Target::Pos(point)
            },
            seq: seq as u32,
            giver: None,
            layout_epoch: 0,
        }));
    }
    world.queue.insert(hero, queue);
}

fn equip(world: &mut World, body: Entity, bits: u64) {
    let tick = world.tick;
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
    ];
    for (index, slot) in inventory.slots.iter_mut().enumerate() {
        let item = items[(index + bits as usize % items.len()) % items.len()];
        *slot = ItemStack::bought(item, SEAT, tick);
        if let Some(stack) = slot.as_mut() {
            stack.cooldown = ((bits >> index) & 1) as u32;
        }
    }
}

fn add_controlled_bodies(world: &mut World, hero: Entity) {
    let pos = world.pos(hero).unwrap();
    world.spawn_timed_summon(
        hero,
        AbilityId::DEATH_WARD,
        &bota_core::MELEE_CREEP,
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
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: Some(bota_proto::Inflictor::Item(ItemId::MANTA)),
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .expect("illusion");
}

fn session_of(local: &mut LocalMatch) -> ClientSession {
    use std::sync::OnceLock;
    // Statics are identical across scenario layouts except for the two roster picks.
    static INITIAL: OnceLock<bota_proto::MatchInfo> = OnceLock::new();
    let mut info = INITIAL
        .get_or_init(|| {
            let mut config = mid_config();
            config.cheats = true;
            config.neutral_items = true;
            config.info()
        })
        .clone();
    info.picks[0].hero = local.world().seats[0].hero;
    let mut session = ClientSession::seat(
        MatchStatic::new(&info).expect("statics"),
        SEAT,
        None,
        SessionOptions::default(),
    )
    .expect("seat");
    let mut stream = local.restate().remove(0);
    let facts = local
        .world()
        .neutral_crafting_catchup_events(Some(Team::Radiant));
    for message in &mut stream {
        if let ServerMsg::Events { events, .. } = message {
            events.extend(facts.iter().cloned());
        }
    }
    for message in stream {
        let snapshot = matches!(message, ServerMsg::Snapshot { .. });
        session
            .ingest(message, &mut ())
            .expect("projected seat stream");
        if snapshot {
            assert!(SeatCandidateTable::from_session(&session).is_none());
        }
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
            assert!(session.own_player().unwrap().respawn_left > 0);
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
        State::Summons => assert!(table.controlled_bodies().len() >= 4),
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
    let coordinate = |offset: u32| ((bits >> offset) & 0xffff) as i32 % bota_core::rules::MAP_SIZE;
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
    use bota_core::descriptors::{SHOP_BANK, shop_bank_items};
    for index in 0..SHOP_BANK {
        let bit = 1 << (index % 8);
        let legal = table.shop_legal_mask()[index / 8] & bit != 0;
        let unknown = table.shop_unknown_mask()[index / 8] & bit != 0;
        assert!(!(legal && unknown));
        if index >= shop_bank_items().len() {
            assert!(!legal && !unknown);
            assert!(
                table
                    .decode(CandidateOrder::Buy(index as u16), false)
                    .is_none()
            );
            continue;
        }
        let candidate = CandidateOrder::Buy(index as u16);
        let verdict = table.resolve(candidate, false).unwrap().legality;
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
    for target in keys.into_iter().chain(unit_targets.clone()) {
        compare(BodyVerb::Move(target), None);
        compare(BodyVerb::Attack(target), None);
    }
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
        for to in 0..=ItemSlot::NEUTRAL.0 {
            compare(
                BodyVerb::Swap {
                    from: item.slot,
                    to: ItemSlot(to),
                },
                None,
            );
        }
    }
}
