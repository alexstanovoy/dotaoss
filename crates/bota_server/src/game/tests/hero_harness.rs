//! Shared end-to-end test harness for hero ability tests (`sven`, `lion`, `queen_of_pain`, ...).

use bota_core::{ModifierKind, NeutralAbility, Talent, rules};
use bota_proto::{
    AbilitySlot, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::{AbilityState, Command, Entity, ItemStack, Level, Modifier, Seat, World};

/// Standard arena fixture with a Radiant hero at `(9000, 9000)` and a Dire foe at `+enemy_offset`.
pub(crate) struct HeroTestFixture {
    pub world: World,
    pub hero: Entity,
    pub foe: Entity,
    pub mid: Vec2,
}

impl HeroTestFixture {
    pub fn new(hero_id: HeroId, enemy_offset: i32) -> Self {
        let mut world = World::new();
        world.all_vision = true;
        let mid = Vec2::from_ints(9000, 9000);
        let hero = spawn_seated(&mut world, 0, Team::Radiant, hero_id, mid);
        let foe = spawn_seated(
            &mut world,
            1,
            Team::Dire,
            HeroId::PUDGE,
            mid + Vec2::from_ints(enemy_offset, 0),
        );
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

    pub fn set_level_and_skills(&mut self, entity: Entity, hero_level: u8, skills: [u8; 4]) {
        set_level_and_skills(&mut self.world, entity, hero_level, skills);
    }

    pub fn order(&mut self, slot: u8, order: Order) {
        order_for(&mut self.world, slot, order);
    }

    pub fn cast(&mut self, slot: u8, ability: u8, target: Target) {
        cast_for(&mut self.world, slot, ability, target);
    }

    pub fn step(&mut self, ticks: u32) {
        step_ticks(&mut self.world, ticks);
    }

    pub fn hp(&self, entity: Entity) -> Fixed {
        hp_of(&self.world, entity)
    }

    pub fn max_hp(&self, entity: Entity) -> Fixed {
        self.world.stats.get(entity).expect("stats").max_hp
    }

    pub fn has_modifier(&self, entity: Entity, pred: impl Fn(&Modifier) -> bool) -> bool {
        self.world
            .modifiers
            .get(entity)
            .is_some_and(|m| m.active().any(pred))
    }

    pub fn wears(&self, entity: Entity, kind: ModifierKind) -> bool {
        self.world.wears(entity, kind)
    }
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

pub(crate) fn cast_for(world: &mut World, slot: u8, ability: u8, target: Target) {
    order_for(
        world,
        slot,
        Order::Cast {
            slot: AbilitySlot(ability),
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
    skills: [u8; 4],
) {
    world.level.insert(hero, Level(hero_level));
    if let Some(seat) = world.seats.iter_mut().find(|s| s.unit == Some(hero)) {
        seat.level = hero_level;
    }
    if let Some(book) = world.abilities.get_mut(hero) {
        for (i, &lvl) in skills.iter().enumerate() {
            if let Some(slot) = book.slots.get_mut(i) {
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

pub(crate) fn grant_scepter(world: &mut World, hero: Entity) {
    world.grant_upgrade_on(hero, bota_core::HeroUpgrade::Scepter);
    world.refresh_stats();
}

pub(crate) fn grant_shard(world: &mut World, hero: Entity) {
    world.grant_upgrade_on(hero, bota_core::HeroUpgrade::Shard);
    world.refresh_stats();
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
