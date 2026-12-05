//! Shared end-to-end test harness for hero ability tests (`sven`, `lion`, `queen_of_pain`, ...).

use bota_core::{ModifierKind, NeutralAbility, Talent, rules};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::{
    AbilityState, Command, Entity, Event, Hit, ItemStack, Level, Modifier, Seat, World, wire_id,
};

/// Standard arena fixture with a Radiant hero at `(9000, 9000)` and a Dire foe at `+enemy_offset`.
pub(crate) struct HeroTestFixture {
    pub world: World,
    pub hero: Entity,
    pub foe: Entity,
    pub mid: Vec2,
}

impl HeroTestFixture {
    pub fn draft(
        hero_id: HeroId,
        basics: [bota_proto::AbilityId; 3],
        ultimate: bota_proto::AbilityId,
    ) -> Self {
        use bota_proto::{AbilityId as Ab, DraftedKit, Pick};
        let config = super::ability_draft::ad_match_config(
            vec![
                Pick {
                    slot: SlotId(0),
                    team: Team::Radiant,
                    hero: hero_id,
                },
                Pick {
                    slot: SlotId(1),
                    team: Team::Dire,
                    hero: HeroId::LION,
                },
            ],
            true,
        );
        let kits = [
            DraftedKit::from_picks(SlotId(0), basics, ultimate),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ];
        let mut world = World::new_ability_draft(&config, &kits).expect("draft match");
        let hero = world.seats[0].unit.expect("drafting hero");
        let foe = world.seats[1].unit.expect("opponent");
        let mid = Vec2::from_ints(9000, 9000);
        world.transform.get_mut(hero).expect("hero transform").pos = mid;
        world.transform.get_mut(foe).expect("foe transform").pos = mid + Vec2::from_ints(900, 0);
        world.set_order(hero, crate::game::UnitOrder::Stand);
        world.set_order(foe, crate::game::UnitOrder::Stand);
        world.all_vision = true;
        face_each_other(&mut world, hero, foe);
        world.refresh_stats();
        world.refresh_sight();
        Self {
            world,
            hero,
            foe,
            mid,
        }
    }

    pub fn draft_slot(&self, id: bota_proto::AbilityId) -> u8 {
        self.world
            .view(Team::Radiant)
            .unit(wire_id(self.hero))
            .expect("own unit")
            .abilities
            .iter()
            .position(|ability| ability.id == id)
            .expect("visible ability") as u8
    }

    pub fn draft_order(&mut self, order: Order) {
        self.world.advance_checked(&[Command {
            slot: SlotId(0),
            unit: None,
            order,
            queue: false,
            seq: 0,
        }]);
        assert!(
            self.world.refused.is_empty(),
            "{order:?}: {:?}",
            self.world.refused
        );
    }

    pub fn drafted(basics: [bota_proto::AbilityId; 3], ultimate: bota_proto::AbilityId) -> Self {
        Self::draft(HeroId::AXE, basics, ultimate)
    }

    pub fn projected_slot(&self, id: bota_proto::AbilityId) -> AbilitySlot {
        projected_slot(&self.world, self.hero, id)
    }

    #[track_caller]
    pub fn cast_hero_projected(&mut self, id: bota_proto::AbilityId, target: Target) {
        let slot = self.projected_slot(id);
        self.draft_order(Order::Cast { slot, target });
    }

    pub fn new(hero_id: HeroId, enemy_offset: i32) -> Self {
        Self::with_foe(hero_id, HeroId::PUDGE, enemy_offset)
    }

    /// A fixture whose foe is `foe_id`: a ranged one, say, blocks nothing of its own.
    pub fn with_foe(hero_id: HeroId, foe_id: HeroId, enemy_offset: i32) -> Self {
        let mut world = World::new();
        world.all_vision = true;
        let mid = Vec2::from_ints(9000, 9000);
        let hero = spawn_seated(&mut world, 0, Team::Radiant, hero_id, mid);
        let foe = spawn_seated(
            &mut world,
            1,
            Team::Dire,
            foe_id,
            mid + Vec2::from_ints(enemy_offset, 0),
        );
        face_each_other(&mut world, hero, foe);
        world.refresh_stats();
        world.refresh_sight();
        Self {
            world,
            hero,
            foe,
            mid,
        }
    }

    pub fn spawn_seated(
        &mut self,
        slot: u8,
        team: Team,
        hero: HeroId,
        offset: (i32, i32),
    ) -> Entity {
        let unit = spawn_seated(
            &mut self.world,
            slot,
            team,
            hero,
            self.mid + Vec2::from_ints(offset.0, offset.1),
        );
        self.world.refresh_stats();
        unit
    }

    pub fn set_level_and_skills(
        &mut self,
        entity: Entity,
        hero_level: u8,
        skills: impl AsRef<[u8]>,
    ) {
        set_level_and_skills(&mut self.world, entity, hero_level, skills.as_ref());
    }

    pub fn order(&mut self, slot: u8, order: Order) {
        order_for(&mut self.world, slot, order);
    }

    pub fn cast(&mut self, slot: u8, ability: u8, target: Target) {
        cast_for(&mut self.world, slot, ability, target);
    }

    #[track_caller]
    pub fn cast_projected(&mut self, unit: Entity, id: bota_proto::AbilityId, target: Target) {
        let seat = self.world.owner.get(unit).unwrap().0;
        let order = Order::Cast {
            slot: projected_slot(&self.world, unit, id),
            target,
        };
        self.world
            .validate_order(SlotId(seat), None, &order)
            .unwrap();
        self.order(seat, order);
    }

    pub fn use_item(&mut self, player_slot: u8, item_slot: u8, target: Target) {
        // As a cast does, an item's user already faces what it is aimed at.
        let user = self
            .world
            .seats
            .get(usize::from(player_slot))
            .and_then(|seat| seat.unit);
        let spot = match target {
            Target::Pos(spot) => Some(spot),
            Target::Unit(id) => self.world.of_wire(id).and_then(|unit| self.world.pos(unit)),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        };
        if let (Some(user), Some(spot)) = (user, spot)
            && self.world.pos(user).is_some_and(|at| at != spot)
        {
            face_toward(&mut self.world, user, spot);
        }
        self.order(
            player_slot,
            Order::Use {
                slot: ItemSlot(item_slot),
                target,
            },
        );
    }

    pub fn use_item_on(&mut self, player_slot: u8, item_slot: u8, target: Entity) {
        self.use_item(player_slot, item_slot, Target::Unit(wire_id(target)));
    }

    pub fn step(&mut self, ticks: u32) {
        step_ticks(&mut self.world, ticks);
    }

    /// Steps `ticks` and sums the health `target` lost to damage, as the events tell it: the exact
    /// amount after armor and resistance, with nothing of regeneration in it.
    pub fn step_damage(&mut self, ticks: u32, target: Entity) -> i32 {
        (0..ticks)
            .map(|_| damage_on(&self.world.advance_trusted(&[]), target))
            .sum()
    }

    /// Casts as [`Self::cast`] does, then steps `ticks` more: every event, the cast's own tick
    /// included (an instant cast lands in it).
    pub fn cast_events(
        &mut self,
        (slot, ability, target): (u8, u8, Target),
        ticks: u32,
    ) -> Vec<Event> {
        let button = button_of_book_slot(&self.world, slot, ability);
        let mut events = self.world.advance_trusted(&[Command {
            slot: SlotId(slot),
            unit: None,
            order: Order::Cast {
                slot: button,
                target,
            },
            queue: false,
            seq: 0,
        }]);
        assert!(
            self.world.refused.is_empty(),
            "cast refused: {:?}",
            self.world.refused
        );
        for _ in 0..ticks {
            events.extend(self.world.advance_trusted(&[]));
        }
        events
    }

    /// Each hit `victim` took over [`Self::cast_events`], in order.
    pub fn cast_hits(&mut self, cast: (u8, u8, Target), ticks: u32, victim: Entity) -> Vec<i32> {
        hits_on(&self.cast_events(cast, ticks), victim).collect()
    }

    /// Steps `ticks` and lists each hit `target` took of `inflictor`, in order.
    pub fn step_hits_of(&mut self, ticks: u32, target: Entity, inflictor: Inflictor) -> Vec<i32> {
        (0..ticks)
            .flat_map(|_| {
                let events = self.world.advance_trusted(&[]);
                events
                    .iter()
                    .filter_map(|event| match event {
                        Event::Fact {
                            kind:
                                EventKind::Damaged {
                                    target: on,
                                    amount,
                                    inflictor: Some(with),
                                    ..
                                },
                            ..
                        } if *on == wire_id(target) && *with == inflictor => Some(*amount),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Steps `ticks` and lists each hit `target` took, in order, as the damage events tell it.
    pub fn step_hits(&mut self, ticks: u32, target: Entity) -> Vec<i32> {
        (0..ticks)
            .flat_map(|_| {
                let events = self.world.advance_trusted(&[]);
                hits_on(&events, target).collect::<Vec<_>>()
            })
            .collect()
    }

    pub fn hp(&self, entity: Entity) -> Fixed {
        hp_of(&self.world, entity)
    }

    pub fn max_hp(&self, entity: Entity) -> Fixed {
        self.world.stats.get(entity).expect("stats").max_hp
    }

    pub fn pos(&self, entity: Entity) -> Vec2 {
        self.world.pos(entity).expect("pos")
    }

    pub fn has_modifier(&self, entity: Entity, pred: impl Fn(&Modifier) -> bool) -> bool {
        self.world
            .modifiers
            .get(entity)
            .is_some_and(|m| m.active().any(pred))
    }

    pub fn has_effect(&self, entity: Entity, effect: EffectId) -> bool {
        has_effect(&self.world, entity, effect)
    }

    pub fn wears(&self, entity: Entity, kind: ModifierKind) -> bool {
        self.world.wears(entity, kind)
    }
}

#[track_caller]
/// The abilities a hero's bar shows, in the order it shows them.
pub(crate) fn bar_of(world: &World, unit: Entity) -> Vec<bota_proto::AbilityId> {
    let view = world.view_full();
    let unit = view
        .units
        .iter()
        .find(|view| view.id == wire_id(unit))
        .unwrap();
    unit.abilities.iter().map(|ability| ability.id).collect()
}

pub(crate) fn projected_slot(
    world: &World,
    unit: Entity,
    id: bota_proto::AbilityId,
) -> AbilitySlot {
    let index = bar_of(world, unit)
        .iter()
        .position(|&shown| shown == id)
        .unwrap_or_else(|| panic!("ability {id:?} missing from projection"));
    AbilitySlot(index as u8)
}

/// Turns `unit` to face a spot at once: a test of how long an ability takes means that of the
/// ability, not also of the turn from the spawn's heading (`turning.rs` pins the turns).
pub(crate) fn face_toward(world: &mut World, unit: Entity, toward: Vec2) {
    let at = world.pos(unit).expect("the unit stands");
    world
        .transform
        .get_mut(unit)
        .expect("the unit stands")
        .facing = bota_core::facing_towards(at, toward);
}

/// [`face_toward`] for two units, each towards the other.
pub(crate) fn face_each_other(world: &mut World, one: Entity, other: Entity) {
    let (one_at, other_at) = (
        world.pos(one).expect("one stands"),
        world.pos(other).expect("the other stands"),
    );
    face_toward(world, one, other_at);
    face_toward(world, other, one_at);
}

pub(crate) fn spawn_seated(
    world: &mut World,
    slot: u8,
    team: Team,
    hero: HeroId,
    at: Vec2,
) -> Entity {
    let unit = world.spawn_hero(team, at, SlotId(slot), hero);
    let mut seat = Seat::new(SlotId(slot), team, hero, 0, rules::STASH_SLOTS);
    seat.unit = Some(unit);
    world.seats.push(seat);
    unit
}

pub(crate) fn hero_arena(hero: HeroId, enemy_offset: i32) -> (World, Entity, Entity) {
    let f = HeroTestFixture::new(hero, enemy_offset);
    (f.world, f.hero, f.foe)
}

pub(super) fn assert_manual_orb_matches_attack_cycle(hero: HeroId, first_launch_tick: u32) {
    use crate::game::UnitOrder;

    let mut fixture = HeroTestFixture::new(hero, 400);
    fixture.world.set_order(fixture.foe, UnitOrder::Stand);
    fixture.world.abilities.get_mut(fixture.hero).unwrap().slots[0].level = 1;
    let target = Target::Unit(wire_id(fixture.foe));
    let cast = Command {
        slot: SlotId(0),
        unit: None,
        queue: false,
        seq: 0,
        order: Order::Cast {
            slot: AbilitySlot(0),
            target,
        },
    };
    let attack = Command {
        order: Order::Attack { target },
        ..cast
    };
    let stats = fixture.world.stats.get(fixture.hero).unwrap();
    let interval = bota_core::attack_duration(stats.attack_time, stats.attack_speed);
    let interval_ticks = (interval * rules::TICKS_PER_SECOND).div_ceil(1000);
    let mut control = fixture.world.clone();
    let mut volley = fixture.world.clone();
    let launched = |event: &Event| {
        matches!(event, Event::AttackLaunched { attacker, target, .. }
            if *attacker == wire_id(fixture.hero) && *target == wire_id(fixture.foe))
    };
    let orb_launched = |world: &mut World, orders: &[Command]| {
        world.advance_trusted(orders).iter().any(launched)
            && world.projectile.iter().any(|(_, shot)| {
                shot.source == Some(fixture.hero)
                    && shot.target == fixture.foe
                    && matches!(
                        shot.effect,
                        crate::game::HitEffect::FrostArrows { .. }
                            | crate::game::HitEffect::PoisonAttack { .. }
                    )
            })
    };
    let mut manual_ticks = Vec::new();
    let mut attack_ticks = Vec::new();
    let mut volley_ticks = Vec::new();
    for tick in 1..=interval_ticks * 3 {
        if orb_launched(&mut fixture.world, &[cast]) {
            manual_ticks.push(tick);
        }
        let orders = if tick <= 10 {
            std::slice::from_ref(&cast)
        } else {
            &[]
        };
        if orb_launched(&mut volley, orders) {
            volley_ticks.push(tick);
        }
        let orders = if tick == 1 {
            std::slice::from_ref(&attack)
        } else {
            &[]
        };
        if control.advance_trusted(orders).iter().any(launched) {
            attack_ticks.push(tick);
        }
    }
    assert!(manual_ticks.len() >= 2, "{manual_ticks:?}");
    assert_eq!(manual_ticks.first(), Some(&first_launch_tick));
    assert_eq!(manual_ticks, attack_ticks);
    assert_eq!(volley_ticks, attack_ticks[..2]);
}

pub(crate) fn order_for(world: &mut World, slot: u8, order: Order) {
    world.advance_trusted(&[Command {
        slot: SlotId(slot),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
    assert!(
        world.refused.is_empty(),
        "order {order:?} refused: {:?}",
        world.refused
    );
}

/// The bar button of the ability at `book_slot` of seat `seat`'s hero. Tests name an ability by
/// its place in the book; a bar that hides a grant until its upgrade is acquired no longer
/// keeps that place as the button. An ability the bar does not show keeps its number.
pub(crate) fn button_of_book_slot(world: &World, seat: u8, book_slot: u8) -> AbilitySlot {
    let order = Order::Cast {
        slot: AbilitySlot(book_slot),
        target: Target::None,
    };
    let unit = world
        .seats
        .iter()
        .find(|held| held.slot == SlotId(seat))
        .and_then(|held| held.unit);
    match unit.and_then(|unit| world.map_ability_order(unit, order, false)) {
        Some(Order::Cast { slot, .. }) => slot,
        _ => AbilitySlot(book_slot),
    }
}

/// Orders the seat's hero to cast, having it face what it casts at: the cast takes the ability's
/// own time, not also the turn from wherever the hero happened to stand (`turning.rs` pins that).
pub(crate) fn cast_for(world: &mut World, slot: u8, ability: u8, target: Target) {
    let caster = world
        .seats
        .get(usize::from(slot))
        .and_then(|seat| seat.unit);
    let spot = match target {
        Target::Pos(spot) => Some(spot),
        Target::Unit(id) => world.of_wire(id).and_then(|unit| world.pos(unit)),
        Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
    };
    if let (Some(caster), Some(spot)) = (caster, spot)
        && world.pos(caster).is_some_and(|at| at != spot)
    {
        face_toward(world, caster, spot);
    }
    order_for(
        world,
        slot,
        Order::Cast {
            slot: button_of_book_slot(world, slot, ability),
            target,
        },
    );
}

pub(crate) fn hp_of(world: &World, entity: Entity) -> Fixed {
    world.health.get(entity).expect("hp").hp
}

pub(crate) fn stats_of(world: &World, entity: Entity) -> crate::game::Stats {
    *world.stats.get(entity).expect("stats")
}

pub(crate) fn give_item(world: &mut World, unit: Entity, owner: SlotId, item: ItemId) {
    let stack = ItemStack::bought(item, owner, world.tick).expect("valid item");
    let bag = world.inventory.get_mut(unit).expect("inventory");
    let slot = bag
        .slots
        .iter_mut()
        .take(rules::INVENTORY_SLOTS)
        .find(|s| s.is_none())
        .expect("bag space");
    *slot = Some(stack);
    world.refresh_stats();
}

pub(crate) fn set_level_and_skills(
    world: &mut World,
    hero: Entity,
    hero_level: u8,
    skills: impl AsRef<[u8]>,
) {
    world.level.insert(hero, Level(hero_level));
    if let Some(seat) = world.seats.iter_mut().find(|s| s.unit == Some(hero)) {
        seat.level = hero_level;
    }
    if let Some(book) = world.abilities.get_mut(hero) {
        for (i, &lvl) in skills.as_ref().iter().enumerate() {
            if let Some(slot) = book.slots.get_mut(i)
                && bota_core::ability_def(slot.id)
                    .is_none_or(|def| !def.granted_by_scepter && !def.granted_by_shard)
            {
                slot.level = lvl;
            }
        }
    }
    world.refresh_stats();
    if let Some(stats) = world.stats.get(hero).copied() {
        if let Some(hp) = world.health.get_mut(hero) {
            hp.hp = stats.max_hp;
        }
        if let Some(mp) = world.mana.get_mut(hero) {
            mp.mana = stats.max_mana;
        }
    }
}

pub(crate) fn grant_talent(world: &mut World, hero: Entity, talent: Talent) {
    let book = world.abilities.get_mut(hero).expect("book");
    let tree = book.tree.expect("talent tree");
    let idx = tree
        .iter()
        .position(|&t| t == talent)
        .expect("talent in hero tree");
    book.talents = book.talents.with(TalentSlot(idx as u8));
    world.refresh_stats();
}

/// Acquire an upgrade through the shop, then restore the arena position.
pub(crate) fn purchase_upgrade(world: &mut World, hero: Entity, item: ItemId) {
    let owner = *world.owner.get(hero).unwrap();
    let position = world.pos(hero).unwrap();
    world
        .seats
        .iter_mut()
        .find(|seat| seat.slot == owner)
        .unwrap()
        .gold = 100_000;
    if item == bota_core::SCEPTER_ITEM && !world.map.secret_shops.is_empty() {
        world.transform.get_mut(hero).unwrap().pos = world.map.secret_shops[0].pos;
        let booster = bota_core::item_by_key("item_point_booster").unwrap();
        assert!(
            world.buy(owner, booster, &mut Vec::new()),
            "buy Point Booster"
        );
    }
    world.transform.get_mut(hero).unwrap().pos =
        bota_core::fountain_landing_aim(world.map, Team::Radiant);
    if let Some(stock) = bota_core::item_def(item).and_then(|def| def.stock) {
        world.advance_shop_stock(stock.opens_ticks);
    }
    assert!(world.buy(owner, item, &mut Vec::new()), "buy {item:?}");
    world.step();
    world.transform.get_mut(hero).unwrap().pos = position;
    world.settle();
    assert!(
        world
            .inventory
            .get(hero)
            .unwrap()
            .held()
            .any(|stack| stack.id == item)
            || world.holds_shard(hero),
        "purchased {item:?}"
    );
}

/// Buys Aghanim's Shard through the shop, the way a player acquires it.
pub(crate) fn purchase_shard(world: &mut World, hero: Entity) {
    let shard = bota_core::item_by_key("item_aghanims_shard").expect("the Shard is in the shop");
    purchase_upgrade(world, hero, shard);
}

pub(crate) fn grant_scepter(world: &mut World, hero: Entity) {
    world.grant_upgrade_on(hero, bota_core::HeroUpgrade::Scepter);
    world.refresh_stats();
}

pub(crate) fn grant_shard(world: &mut World, hero: Entity) {
    world.grant_upgrade_on(hero, bota_core::HeroUpgrade::Shard);
    world.refresh_stats();
}

/// The hero reads Eldwurm's Edda on `ability` the way a player does, with the item in its bag and
/// the consume order, which lifts that basic ability to its fifth rank. The book is not sold, so
/// it is granted, as Winter Wyvern's innate grants it.
pub(crate) fn consume_edda(world: &mut World, hero: Entity, ability: AbilityId) {
    let seat = world.owner.get(hero).expect("a seated hero").0;
    let edda = ItemStack::granted(ItemId::ELDWURMS_EDDA, SlotId(seat), world.tick, 0);
    let bag = world.inventory.get_mut(hero).expect("inventory");
    let free = bag
        .slots
        .iter_mut()
        .take(rules::INVENTORY_SLOTS)
        .find(|held| held.is_none())
        .expect("bag space");
    *free = Some(edda);
    let slot = projected_slot(world, hero, ability);
    order_for(world, seat, Order::ConsumeEdda { slot });
    assert_eq!(world.carried_level(hero, ability), 5, "Edda's fifth rank");
}

pub(crate) fn give_spell_block(world: &mut World, unit: Entity) {
    if let Some(book) = world.abilities.get_mut(unit) {
        book.slots.push(AbilityState {
            id: NeutralAbility::SpellBlock.id(),
            level: 1,
            cooldown: 0,
            auto_cast: false,
        });
    }
}

pub(crate) fn step_ticks(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.advance_trusted(&[]);
    }
}

pub(crate) fn spawn_creep(world: &mut World, team: Team, pos: Vec2) -> Entity {
    let creep = world.spawn_unit(&bota_core::MELEE_CREEP, team, pos);
    world.refresh_stats();
    creep
}

pub(crate) fn push_attack_hit(world: &mut World, attacker: Entity, target: Entity, amount: i32) {
    attack_hit_events(world, attacker, target, amount);
}

/// [`push_attack_hit`], telling what its tick brought.
pub(crate) fn attack_hit_events(
    world: &mut World,
    attacker: Entity,
    target: Entity,
    amount: i32,
) -> Vec<Event> {
    let mut hit = Hit::spell(
        Some(attacker),
        None,
        target,
        amount,
        DamageKind::Physical,
        rules::NOMINAL_BP,
    );
    hit.attack = true;
    hit.spell = false;
    world.hits.push_back(hit);
    world.step()
}

/// The report for one damage packet after mitigation.
pub(crate) fn reported_damage(raw: i32, kind: DamageKind, armor: Fixed, resistance: i32) -> i32 {
    bota_core::Damage::whole(raw)
        .mitigate(kind, armor, resistance)
        .ceil()
}

/// Sum of the per-hit damage reports for `target` in `events`.
pub(crate) fn damage_on(events: &[Event], target: Entity) -> i32 {
    hits_on(events, target).sum()
}

/// The damage report for each hit `target` took in `events`, in order.
pub(crate) fn hits_on(events: &[Event], target: Entity) -> impl Iterator<Item = i32> + '_ {
    events.iter().filter_map(move |event| match event {
        Event::Fact {
            kind: EventKind::Damaged {
                target: on, amount, ..
            },
            ..
        } if *on == wire_id(target) => Some(*amount),
        _ => None,
    })
}

pub(crate) fn damage_from(
    events: &[Event],
    source: Entity,
    target: Entity,
    inflictor: Option<Inflictor>,
) -> Option<i32> {
    events.iter().find_map(|event| match event {
        Event::Fact {
            kind:
                EventKind::Damaged {
                    source: from,
                    target: on,
                    inflictor: with,
                    amount,
                    ..
                },
            ..
        } if *from == Some(wire_id(source)) && *on == wire_id(target) && *with == inflictor => {
            Some(*amount)
        }
        _ => None,
    })
}

pub(crate) fn has_effect(world: &World, entity: Entity, effect: EffectId) -> bool {
    world
        .modifiers
        .get(entity)
        .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == effect))
}

pub(crate) fn full_mana(world: &mut World, entity: Entity) {
    let max = world.stats.get(entity).expect("stats").max_mana;
    if let Some(mp) = world.mana.get_mut(entity) {
        mp.mana = max;
    }
}

/// Hands the fixture's hero a Soul Ring in its first slot and uses it: the temporary mana it
/// grants is what [`soul_ring_grant_left`] reads.
pub(crate) fn use_soul_ring(f: &mut HeroTestFixture) {
    give_item_key(&mut f.world, f.hero, 0, "item_soul_ring");
    f.use_item(0, 0, Target::None);
    assert_eq!(soul_ring_grant_left(&f.world, f.hero), Some(170));
}

/// What is left of a unit's Soul Ring grant, if it wears one.
pub(crate) fn soul_ring_grant_left(world: &World, unit: Entity) -> Option<i32> {
    world.modifiers.get(unit)?.active().find_map(|held| {
        match (held.kind, crate::game::checked_item_modifier(held.kind)) {
            (ModifierKind::ItemBuff { amount, .. }, Some(template)) if template.temp_mana > 0 => {
                Some(amount)
            }
            _ => None,
        }
    })
}

pub(crate) fn give_item_key(world: &mut World, hero: Entity, slot: usize, key: &str) -> ItemId {
    let item = bota_core::item_by_key(key).unwrap_or_else(|| panic!("missing item {key}"));
    let owner = world
        .seats
        .iter()
        .find(|s| s.unit == Some(hero))
        .map_or(SlotId(0), |s| s.slot);
    let stack = ItemStack::bought(item, owner, world.tick)
        .unwrap_or_else(|| ItemStack::granted(item, owner, world.tick, 0));
    world.inventory.get_mut(hero).expect("bag").slots[slot] = Some(stack);
    world.refresh_stats();
    item
}

pub(crate) fn give_item_charges(
    world: &mut World,
    hero: Entity,
    slot: usize,
    item: ItemId,
    charges: u8,
) {
    let owner = world
        .seats
        .iter()
        .find(|s| s.unit == Some(hero))
        .map_or(SlotId(0), |s| s.slot);
    let mut stack = super::support::fresh_stack(item, charges);
    stack.owner = owner;
    world.inventory.get_mut(hero).expect("bag").slots[slot] = Some(stack);
    world.refresh_stats();
}

pub(crate) fn give_item_slot(world: &mut World, hero: Entity, item: ItemId) -> usize {
    let slot_id = world.owner.get(hero).copied().unwrap_or(SlotId(0));
    let def = bota_core::item_def(item).expect("item registered");
    let stack = ItemStack::granted(item, slot_id, world.tick, def.charges);
    let bag = world.inventory.get_mut(hero).expect("hero has inventory");
    let at = bag
        .slots
        .iter()
        .take(rules::INVENTORY_SLOTS)
        .position(|s| s.is_none())
        .expect("free inventory slot");
    bag.slots[at] = Some(stack);
    world.settle();
    at
}

/// Asserts the spawn move speed against the hero's base, allowing for the
/// heroes whose kit raises it from level one.
fn assert_spawn_move_speed(s: &crate::game::Stats, def: &bota_core::HeroDef) {
    let base_move_speed = def.unit.move_speed;
    match def.id {
        // Ghoul Frenzy grants 0.3% move speed per hero level, including level one.
        HeroId::LIFE_STEALER => assert_eq!(
            s.move_speed,
            Fixed::from_ratio(base_move_speed * 1003, 1000),
            "{}",
            def.key
        ),
        HeroId::RAZOR
        | HeroId::DEATH_PROPHET
        | HeroId::NIGHT_STALKER
        | HeroId::CENTAUR
        | HeroId::KEEPER_OF_THE_LIGHT
        | HeroId::MORPHLING => {
            assert!(
                s.move_speed > Fixed::from_int(base_move_speed),
                "{}",
                def.key
            );
        }
        _ => assert_eq!(
            s.move_speed,
            Fixed::from_int(base_move_speed),
            "{}",
            def.key
        ),
    }
}

/// The attack range an innate adds from level one: Ebb and Flow's share of Agility.
fn innate_attack_range(def: &bota_core::HeroDef) -> Fixed {
    if def.innate != Some(AbilityId::EBB_AND_FLOW) {
        return Fixed::ZERO;
    }
    let data = &bota_core::heroes::morphling::data::MORPHLING_EBB_AND_FLOW;
    let share = data.value("attack_range_per_agi").at(0).int();
    def.unit.attributes.agility * Fixed::from_int(share) / Fixed::from_int(100)
}

/// Spawn stats, attributes and vision (night and day) match the `HeroDef`.
fn assert_spawn_stats(fx: &mut HeroTestFixture, def: &bota_core::HeroDef) {
    let s = stats_of(&fx.world, fx.hero);
    assert_eq!(
        s.attributes.agility, def.unit.attributes.agility,
        "{}",
        def.key
    );
    assert_eq!(
        s.attributes.intelligence, def.unit.attributes.intelligence,
        "{}",
        def.key
    );
    if def.id == HeroId::AXE {
        assert!(s.attributes.strength >= def.unit.attributes.strength);
    } else {
        assert_eq!(
            s.attributes.strength, def.unit.attributes.strength,
            "{}",
            def.key
        );
    }
    assert_eq!(s.damage_spread, def.unit.damage_spread, "{}", def.key);
    assert_eq!(
        s.attack_range,
        Fixed::from_int(def.unit.attack_range) + innate_attack_range(def),
        "{}",
        def.key
    );
    assert_eq!(s.attack_time, def.unit.attack_time, "{}", def.key);
    assert_eq!(
        s.projectile_speed,
        def.unit.projectile_speed.map(Fixed::from_int),
        "{}",
        def.key
    );
    assert_spawn_move_speed(&s, def);
    assert_eq!(
        s.vision,
        Fixed::from_int(def.unit.night_vision),
        "{}",
        def.key
    );
    fx.world.clock_shift.day = 2 * 60 * rules::TICKS_PER_SECOND;
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).vision,
        Fixed::from_int(def.unit.day_vision),
        "{}",
        def.key
    );
}

/// The ability slots at spawn match the `HeroDef`'s kit.
fn assert_spawn_ability_slots(fx: &HeroTestFixture, def: &bota_core::HeroDef) {
    let book = fx.world.abilities.get(fx.hero).expect("ability book");
    let slot_ids: Vec<_> = book.slots.iter().map(|slot| slot.id).collect();
    let mut expected_slots = def.abilities.to_vec();
    if def.id == HeroId::MONKEY_KING {
        // Transfiguration replaces Wukong's Command while its arena stands.
        expected_slots.push(AbilityId::TRANSFIGURATION);
        let view = fx.world.view(Team::Radiant);
        let shown = view
            .unit(wire_id(fx.hero))
            .expect("Monkey King in own view");
        assert!(
            shown
                .abilities
                .iter()
                .all(|slot| slot.id != AbilityId::TRANSFIGURATION),
            "Transfiguration is hidden before Wukong's Command"
        );
    }
    if def.abilities.contains(&AbilityId::INVOKE) {
        // Invoke's spells follow the kit as invoked entries.
        expected_slots.extend(bota_core::INVOKED_SPELLS);
    }
    assert_eq!(slot_ids, expected_slots, "{}", def.key);
}

/// Fog-of-war privacy: unseen hero 3000 units away casting self/ground
/// abilities never leaks into enemy view.
fn assert_fog_of_war_privacy(def: &bota_core::HeroDef, max_levels: &[u8]) {
    let mut fog = HeroTestFixture::new(def.id, 3000);
    fog.world.all_vision = false;
    fog.set_level_and_skills(fog.hero, 18, max_levels);
    grant_shard(&mut fog.world, fog.hero);
    grant_scepter(&mut fog.world, fog.hero);
    fog.world.refresh_sight();
    assert!(!fog.world.shows(Team::Dire, fog.hero), "{}", def.key);
    for (i, &aid) in def.abilities.iter().enumerate() {
        let Some(adef) = bota_core::ability_def(aid) else {
            continue;
        };
        let target = match adef.aim {
            bota_proto::Aim::Own => Target::None,
            bota_proto::Aim::Point | bota_proto::Aim::Tree | bota_proto::Aim::Building => {
                Target::Pos(fog.mid)
            }
            bota_proto::Aim::Unit => continue,
            bota_proto::Aim::Vector => Target::Vector {
                start: fog.mid,
                end: fog.mid,
            },
        };
        let order = Order::Cast {
            slot: AbilitySlot(i as u8),
            target,
        };
        if fog.world.validate_order(SlotId(0), None, &order).is_ok() {
            fog.order(0, order);
            fog.step(5);
        }
    }
    fog.step(10);
    let dire_view = fog.world.view(Team::Dire);
    assert!(
        dire_view.units.iter().all(|u| u.id != wire_id(fog.hero)),
        "hidden {} leaked into enemy fog-of-war view",
        def.key
    );
}

/// Casts the full kit with all upgrades at the foe and returns the world hash.
fn full_kit_run_hash(def: &bota_core::HeroDef, max_levels: &[u8]) -> u64 {
    let mut sim = HeroTestFixture::new(def.id, 350);
    sim.set_level_and_skills(sim.hero, 18, max_levels);
    grant_shard(&mut sim.world, sim.hero);
    grant_scepter(&mut sim.world, sim.hero);
    let foe = sim.foe;
    let foe_pos = sim.pos(foe);
    for (i, &aid) in def.abilities.iter().enumerate() {
        let Some(adef) = bota_core::ability_def(aid) else {
            continue;
        };
        let target = match adef.aim {
            bota_proto::Aim::Own => Target::None,
            bota_proto::Aim::Point | bota_proto::Aim::Tree | bota_proto::Aim::Building => {
                Target::Pos(foe_pos)
            }
            bota_proto::Aim::Unit => Target::Unit(wire_id(foe)),
            bota_proto::Aim::Vector => Target::Vector {
                start: foe_pos,
                end: foe_pos + Vec2::from_ints(100, 0),
            },
        };
        let order = Order::Cast {
            slot: AbilitySlot(i as u8),
            target,
        };
        if sim.world.validate_order(SlotId(0), None, &order).is_ok() {
            sim.order(0, order);
            sim.step(10);
        }
    }
    sim.step(30);
    sim.world.hash()
}

#[test]
fn all_heroes_invariants() {
    for def in &bota_core::HEROES {
        assert!(
            def.key.starts_with("npc_dota_hero_"),
            "unexpected hero key {}",
            def.key
        );

        // 1. Spawn stats, attributes, vision (night & day), and ability slots match HeroDef.
        let mut fx = HeroTestFixture::new(def.id, 400);
        assert_spawn_stats(&mut fx, def);
        assert_spawn_ability_slots(&fx, def);

        // 2. Fog-of-war privacy.
        let max_levels: Vec<u8> = def
            .abilities
            .iter()
            .map(|&aid| bota_core::ability_def(aid).map_or(1, |a| a.max_level.max(1)))
            .collect();
        assert_fog_of_war_privacy(def, &max_levels);

        // 3. Bit-for-bit determinism across two independent runs with full kit + upgrades.
        assert_eq!(
            full_kit_run_hash(def, &max_levels),
            full_kit_run_hash(def, &max_levels),
            "{} simulation must be deterministic",
            def.key
        );
    }
}

/// Gives the fixture's hero a Skull Basher in its first slot.
pub(crate) fn give_item_bash(fx: &mut HeroTestFixture) {
    give_item(
        &mut fx.world,
        fx.hero,
        SlotId(0),
        bota_proto::ItemId::SKULL_BASHER,
    );
}

/// How many of 100 instant attacks by the fixture's hero on its foe carry a proc.
pub(crate) fn item_bash_procs(fx: &mut HeroTestFixture) -> usize {
    let attack = crate::game::InstantAttackSpec::with_procs(fx.hero, fx.foe);
    (0..100)
        .filter(|_| {
            fx.world.perform_instant_attack(attack);
            fx.world.hits.pop_back().expect("attack hit").proc.is_some()
        })
        .count()
}
