//! Shared state and lifecycle operations for heroes with dynamic bodies.

use dotaoss_core::{Odds, item_def, kind_def, rules, ticks_of_ms};
use dotaoss_proto::{AbilityId, Fixed, Inflictor, ItemId, SlotId, Team, UnitKind, Vec2};

use crate::engine::{Specimen, StateHash};

const MAX_SUBSTITUTION_TICKS: u32 = 60 * rules::TICKS_PER_SECOND;
use crate::game::{
    BAG_SLOTS, DeathCause, Entity, Event, FallenBody, Inventory, ItemStack, PseudoRandom, Purpose,
    Seat, TeardownReason, Transform, World, wire_id,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = MainHero, high = TempestDouble)]
pub enum HeroBodyRole {
    #[state_hash(tag = 0)]
    MainHero,
    #[state_hash(tag = 1)]
    TempestDouble { main: Entity, spawned_at: u32 },
    #[state_hash(tag = 2)]
    SpiritBear { main: Entity, attack_leash: i32 },
    #[state_hash(tag = 3)]
    MeepoClone { main: Entity, clone_index: u8 },
    #[state_hash(tag = 4)]
    PrimalSplitSpirit {
        main: Entity,
        priority: u8,
        carries_auras: bool,
    },
    #[state_hash(tag = 5)]
    Illusion {
        source_ability: AbilityId,
        strong: bool,
    },
}

impl HeroBodyRole {
    fn main(self) -> Option<Entity> {
        match self {
            Self::TempestDouble { main, .. }
            | Self::SpiritBear { main, .. }
            | Self::MeepoClone { main, .. }
            | Self::PrimalSplitSpirit { main, .. } => Some(main),
            Self::MainHero | Self::Illusion { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(as_u8)]
pub enum InventoryRole {
    FullWealth,
    BearWealth,
    DoubleClonedCDs,
    CloneMirroredCDs,
    Courier,
    None,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MeepoItem {
    Shared,
    Excluded,
    BodyLocal,
}

impl MeepoItem {
    fn of(item: ItemId) -> Self {
        match item {
            ItemId::BOTTLE => Self::Excluded,
            ItemId::TOWN_PORTAL_SCROLL | ItemId::POWER_TREADS => Self::BodyLocal,
            _ => Self::Shared,
        }
    }
}

impl InventoryRole {
    pub fn counts_in_net_worth(self) -> bool {
        matches!(self, Self::FullWealth | Self::BearWealth | Self::Courier)
    }

    pub fn accepts_ground_pickup(self) -> bool {
        matches!(self, Self::FullWealth | Self::BearWealth | Self::Courier)
    }

    pub fn drops_on_death(self) -> bool {
        matches!(self, Self::FullWealth | Self::BearWealth)
    }

    pub fn owns_items(self) -> bool {
        self.accepts_ground_pickup()
    }

    pub fn mirrors_slot(self, slot: usize) -> bool {
        match self {
            Self::DoubleClonedCDs => slot < BAG_SLOTS,
            // Oracle B18, build 6997: Phase Boots, Dagon, Midas and Energy Booster
            // mirrored. Dagon retained a separate handle in backpack slot 6.
            Self::CloneMirroredCDs => slot <= rules::INVENTORY_SLOTS,
            _ => false,
        }
    }

    fn copy_stack(self, mut stack: ItemStack) -> Option<ItemStack> {
        if self == Self::DoubleClonedCDs && !copyable_by_double(stack.id) {
            return None;
        }
        if self == Self::CloneMirroredCDs && MeepoItem::of(stack.id) == MeepoItem::Excluded {
            return None;
        }
        stack.cooldown = if self == Self::DoubleClonedCDs
            && item_def(stack.id).is_some_and(|def| def.key == "item_refresher")
        {
            ticks_of_ms(180_000)
        } else {
            0
        };
        stack.for_sale = false;
        stack.disassemble_until = 0;
        stack.recharge_left = 0;
        stack.passive_wait = 0;
        stack.damage_mute = 0;
        Some(stack)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeathGroup {
    pub main: Entity,
    pub members: Vec<Entity>,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SubstitutionGroup {
    pub original: Entity,
    pub alternatives: Vec<Entity>,
    pub priority_order: Vec<Entity>,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
struct ActiveSubstitution {
    group: SubstitutionGroup,
    original_transform: Transform,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PersuasionRecord {
    pub seat: SlotId,
    pub unit: Entity,
    pub original_team: Team,
    pub hp_floor: Option<i32>,
    pub family: AbilityId,
    #[state_hash(ext = 0xe9)]
    pub bonus_hp: i32,
    #[state_hash(ext = 0xea)]
    pub last_damage_tick: Option<u32>,
    #[state_hash(ext = 0xeb)]
    pub shard_upgraded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersuasionSpec {
    pub family: AbilityId,
    pub quota: usize,
    pub hp_floor: Option<i32>,
    pub max_hp: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, StateHash, Specimen)]
#[specimen(low = Entity, high = ItemInstance)]
pub enum PrdScope {
    #[state_hash(tag = 0)]
    Entity(Entity),
    /// A registered logical group ID, stable across entity allocation.
    #[state_hash(tag = 1)]
    LinkedGroup(u32),
    /// A registered physical item ID that follows the item when it moves.
    #[state_hash(tag = 2)]
    ItemInstance(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, StateHash, Specimen)]
pub struct PrdKey {
    pub scope: PrdScope,
    pub origin: Inflictor,
    pub purpose: u16,
}

pub(crate) enum PrdSource {
    Scoped(PrdKey),
    Attack(Entity, AttackPrd),
}

impl From<PrdKey> for PrdSource {
    fn from(key: PrdKey) -> Self {
        Self::Scoped(key)
    }
}

pub(crate) enum AttackPrd {
    Accuracy,
    LuckyShot,
    Pierce(usize),
    Crit(usize, u8),
    Item(usize),
}

#[derive(Clone, Debug, StateHash, Specimen)]
struct PrdRoll {
    key: PrdKey,
    stream: u64,
    roll: PseudoRandom,
}

impl PartialEq for PrdRoll {
    fn eq(&self, other: &Self) -> bool {
        (self.key, self.stream, self.roll.state()) == (other.key, other.stream, other.roll.state())
    }
}

impl Eq for PrdRoll {}

#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0x9c)]
pub struct SpecialistState {
    death_groups: Vec<(u32, DeathGroup)>,
    substitutions: Vec<ActiveSubstitution>,
    persuaded: Vec<PersuasionRecord>,
    prd: Vec<PrdRoll>,
    prd_items: Vec<(u32, Entity)>,
    illusion_serials: Vec<((SlotId, AbilityId), u32)>,
    overlord: OverlordRanks,
    recent_meepo_earners: MeepoEarners,
    pub(super) summon_rules: SummonRules,
}

/// The neutral ability ranks Helm of the Overlord raised on the creeps it dominates, slot by slot
/// as each raise landed: a rank already at its cap rose less, and loses no more when the
/// domination ends. Its own extension group, so an empty record adds nothing to the hash.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0x01)]
struct OverlordRanks {
    raised: Vec<(Entity, Vec<(AbilityId, u8)>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0x02)]
struct MeepoEarners(Vec<MeepoEarner>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
struct MeepoEarner {
    main: Entity,
    body: Entity,
    tick: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub(crate) enum SummonMirror {
    #[default]
    #[state_hash(tag = 0)]
    None,
    #[state_hash(tag = 1)]
    Concealment { fade_ticks: u32 },
    #[state_hash(tag = 2)]
    Pace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct SummonOverlay {
    pub hides: bool,
    pub concealment_ready_at: Option<u32>,
    pub true_sight_immune: bool,
    pub pace: Option<Fixed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct SummonRule {
    pub unit: Entity,
    pub owner: Entity,
    pub on_death: Option<AbilityId>,
    pub bound_target: Option<Entity>,
    pub mirror: SummonMirror,
    pub overlay: SummonOverlay,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0x03)]
pub(crate) struct SummonRules(pub Vec<SummonRule>);

impl SpecialistState {
    pub fn is_idle(&self) -> bool {
        let Self {
            death_groups,
            substitutions,
            persuaded,
            prd,
            prd_items,
            illusion_serials,
            overlord,
            recent_meepo_earners,
            summon_rules,
        } = self;
        death_groups.is_empty()
            && substitutions.is_empty()
            && persuaded.is_empty()
            && prd.is_empty()
            && prd_items.is_empty()
            && illusion_serials.is_empty()
            && overlord.raised.is_empty()
            && recent_meepo_earners.0.is_empty()
            && summon_rules.0.is_empty()
    }

    pub(super) fn settle_substitution_stats(
        &self,
        only: Option<&[Entity]>,
        stats: &mut crate::engine::Table<crate::game::Stats>,
    ) {
        for active in &self.substitutions {
            let original = active.group.original;
            if only.is_none_or(|entities| entities.binary_search(&original).is_ok())
                && let Some(stats) = stats.get_mut_untracked(original)
            {
                stats.hides = true;
                stats.hidden_body = true;
                stats.true_sight_immune = true;
                stats.invulnerable = true;
                stats.out_of_world = true;
                stats.phased = true;
            }
        }
        for summon in &self.summon_rules.0 {
            if only.is_none_or(|entities| entities.binary_search(&summon.unit).is_ok())
                && let Some(stats) = stats.get_mut_untracked(summon.unit)
            {
                stats.hides |= summon.overlay.hides;
                stats.true_sight_immune |= summon.overlay.true_sight_immune;
                if let Some(pace) = summon.overlay.pace {
                    stats.move_speed = pace;
                }
            }
        }
    }
}

pub(crate) struct PreparedDeaths {
    /// One fall a root, each as its body stood before the linked group or the substitution was
    /// settled.
    pub reports: Vec<FallenBody>,
    pub retired: Vec<Entity>,
}

impl World {
    pub fn set_hero_body_role(&mut self, unit: Entity, role: HeroBodyRole) -> bool {
        if !self.entities.contains(unit)
            || (role == HeroBodyRole::MainHero
                && !self.seats.iter().any(|seat| seat.unit == Some(unit)))
        {
            return false;
        }
        if self.hero_body_role.get(unit) == Some(&role) {
            return true;
        }
        if matches!(
            role,
            HeroBodyRole::PrimalSplitSpirit {
                carries_auras: true,
                ..
            }
        ) && self.has_other_substitution_aura_donor(unit)
        {
            return false;
        }
        if let HeroBodyRole::Illusion { source_ability, .. } = role {
            let Some(seat) = self.owner_seat_of(unit) else {
                return false;
            };
            if self.main_hero_of(unit) == Some(unit) || self.has_linked_death(unit) {
                return false;
            }
            let Some(serial) = self.next_illusion_serial(seat, source_ability) else {
                return false;
            };
            self.illusion_prd_serial.insert(unit, serial);
        }
        if let Some(main) = role.main() {
            let Some(seat) = self.seats.iter().find(|seat| seat.unit == Some(main)) else {
                return false;
            };
            if main == unit
                || !self.entities.contains(main)
                || self.team.get(unit) != Some(&seat.team)
                || self
                    .owner
                    .get(unit)
                    .is_some_and(|owner| *owner != seat.slot)
            {
                return false;
            }
            self.owner.insert(unit, seat.slot);
        }
        if !matches!(role, HeroBodyRole::Illusion { .. }) {
            self.illusion_prd_serial.remove(unit);
        }
        self.clear_specialist_prd(PrdScope::Entity(unit));
        self.hero_body_role.insert(unit, role);
        true
    }

    fn has_other_substitution_aura_donor(&self, unit: Entity) -> bool {
        self.specialist.substitutions.iter().any(|active| {
            active.group.alternatives.contains(&unit)
                && active
                    .group
                    .alternatives
                    .iter()
                    .any(|&body| body != unit && self.carries_substitution_auras(body))
        })
    }

    fn next_illusion_serial(&mut self, seat: SlotId, source: AbilityId) -> Option<u32> {
        let counters = &mut self.specialist.illusion_serials;
        let key = (seat, source);
        match counters.binary_search_by_key(&key, |&(key, _)| key) {
            Ok(at) => {
                counters[at].1 = counters[at].1.checked_add(1)?;
                Some(counters[at].1)
            }
            Err(at) => {
                counters.insert(at, (key, 1));
                Some(1)
            }
        }
    }

    pub fn owner_seat_of(&self, entity: Entity) -> Option<SlotId> {
        self.entities.contains(entity).then_some(())?;
        if let Some(main) = self.hero_body_role.get(entity).and_then(|role| role.main()) {
            return self
                .seats
                .iter()
                .find(|seat| seat.unit == Some(main))
                .map(|seat| seat.slot);
        }
        self.owner.get(entity).copied().or_else(|| {
            self.seats
                .iter()
                .find(|seat| seat.unit == Some(entity))
                .map(|seat| seat.slot)
        })
    }

    pub fn main_hero_of(&self, entity: Entity) -> Option<Entity> {
        self.seat(self.owner_seat_of(entity)?)?
            .unit
            .filter(|&main| self.entities.contains(main))
    }

    /// Whether `entity` is a hero's second body that holds no seat yet waits on its items and
    /// reads its scrolls on its own: a Tempest Double, a Meepo clone or a Spirit Bear.
    pub(crate) fn is_seatless_body(&self, entity: Entity) -> bool {
        matches!(
            self.hero_body_role.get(entity),
            Some(
                HeroBodyRole::TempestDouble { .. }
                    | HeroBodyRole::MeepoClone { .. }
                    | HeroBodyRole::SpiritBear { .. }
            )
        )
    }

    pub(crate) fn specialist_credit_body(&self, entity: Entity) -> Option<Entity> {
        match self.hero_body_role.get(entity)? {
            HeroBodyRole::TempestDouble { .. }
            | HeroBodyRole::SpiritBear { .. }
            | HeroBodyRole::MeepoClone { .. }
            | HeroBodyRole::PrimalSplitSpirit { .. } => self.main_hero_of(entity),
            _ => None,
        }
    }

    pub(crate) fn combat_seat_of(&self, unit: Entity) -> Option<usize> {
        let origin = self
            .illusion
            .get(unit)
            .map_or(unit, |illusion| illusion.owner());
        let main = self.specialist_credit_body(origin).unwrap_or(origin);
        self.seats
            .iter()
            .position(|seat| seat.unit == Some(main))
            .or_else(|| {
                let slot = self
                    .specialist
                    .persuaded
                    .iter()
                    .find(|record| record.unit == unit)
                    .map(|record| record.seat)
                    .or_else(|| self.owner.get(unit).copied())?;
                self.seats.iter().position(|seat| seat.slot == slot)
            })
    }

    pub(crate) fn specialist_linked_seat(&self, unit: Entity) -> Option<usize> {
        let root = self
            .specialist
            .death_groups
            .iter()
            .find_map(|(_, group)| group.members.contains(&unit).then_some(group.main))?;
        self.seats.iter().position(|seat| seat.unit == Some(root))
    }

    pub(crate) fn substitution_aura_source(&self, carrier: Entity) -> Option<Entity> {
        let HeroBodyRole::PrimalSplitSpirit {
            main,
            carries_auras: true,
            ..
        } = *self.hero_body_role.get(carrier)?
        else {
            return None;
        };
        self.specialist
            .substitutions
            .iter()
            .any(|active| {
                active.group.original == main && active.group.alternatives.contains(&carrier)
            })
            .then_some(main)
    }

    /// Registers a bag policy. Put physical stacks elsewhere before replacing a bag.
    pub fn set_inventory_role(&mut self, unit: Entity, role: InventoryRole) -> bool {
        if !self.entities.contains(unit) {
            return false;
        }
        if self.inventory_role.get(unit) == Some(&role) {
            return true;
        }
        let mirror = matches!(
            role,
            InventoryRole::DoubleClonedCDs | InventoryRole::CloneMirroredCDs
        );
        let replaces = mirror || role == InventoryRole::None;
        let physical = self.owns_physical_items(unit);
        if replaces
            && physical
            && self.inventory.get(unit).is_some_and(|bag| {
                bag.held().next().is_some()
                    || bag.town_portal.flatten().is_some()
                    || bag.neutral.is_some()
            })
        {
            return false;
        }
        if mirror {
            let Some(bag) = self.copy_inventory(unit, role) else {
                return false;
            };
            self.inventory.insert(unit, bag);
        } else if role == InventoryRole::None || !physical {
            self.inventory.remove(unit);
        }
        self.inventory_role.insert(unit, role);
        self.sync_mirrored_inventory(unit);
        true
    }

    fn copy_inventory(&self, unit: Entity, role: InventoryRole) -> Option<Inventory> {
        let main = self.main_hero_of(unit).filter(|&main| main != unit)?;
        let source = self.inventory.get(main)?;
        let mut bag = Inventory::empty(BAG_SLOTS);
        for (at, stack) in source.slots.iter().take(BAG_SLOTS).enumerate() {
            if role.mirrors_slot(at) {
                bag.slots[at] = stack.and_then(|stack| role.copy_stack(stack));
            }
        }
        bag.town_portal = source
            .town_portal
            .map(|stack| stack.and_then(|stack| role.copy_stack(stack)));
        if role == InventoryRole::DoubleClonedCDs {
            bag.neutral = source
                .neutral
                .filter(|neutral| {
                    copyable_by_double(neutral.artifact.id)
                        && copyable_by_double(neutral.enchantment.id)
                })
                .map(|mut neutral| {
                    neutral.artifact.cooldown = 0;
                    neutral.enchantment.cooldown = 0;
                    neutral
                });
        }
        Some(bag)
    }

    pub(crate) fn item_charge_holder(&self, unit: Entity, slot: usize) -> Entity {
        let role = InventoryRole::CloneMirroredCDs;
        if self.inventory_role.get(unit) == Some(&role)
            && (role.mirrors_slot(slot) || crate::game::in_town_portal(slot))
        {
            return self.main_hero_of(unit).unwrap_or(unit);
        }
        unit
    }

    pub(crate) fn owns_physical_items(&self, unit: Entity) -> bool {
        self.inventory_role
            .get(unit)
            .is_none_or(|role| role.owns_items())
    }

    pub(crate) fn drops_owned_items(&self, unit: Entity) -> bool {
        self.inventory_role.get(unit).map_or_else(
            || self.is_non_illusion_hero(unit) || self.kind.get(unit) == Some(&UnitKind::Courier),
            |role| role.drops_on_death(),
        )
    }

    /// The body holding the cooldown for an item or its wait key.
    pub(crate) fn item_cooldown_holder(&self, unit: Entity, waits_as: ItemId) -> Entity {
        if MeepoItem::of(waits_as) == MeepoItem::Shared
            && let Some(main) = self.mirrored_inventory_owner(unit)
        {
            return main;
        }
        unit
    }

    fn mirrored_inventory_owner(&self, unit: Entity) -> Option<Entity> {
        if self.inventory_role.get(unit) == Some(&InventoryRole::CloneMirroredCDs) {
            self.main_hero_of(unit)
        } else {
            None
        }
    }

    pub(crate) fn sync_mirrored_inventories(&mut self) {
        self.sync_mirrors_of(None);
    }

    pub(crate) fn sync_item_cooldown_copies(&mut self, holder: Entity, waits_as: ItemId) {
        if MeepoItem::of(waits_as) == MeepoItem::Shared {
            self.sync_mirrors_of(Some(holder));
        }
    }

    fn sync_mirrors_of(&mut self, holder: Option<Entity>) {
        for (unit, &role) in self.inventory_role.iter() {
            if role == InventoryRole::CloneMirroredCDs
                && let Some(main) = self.main_hero_of(unit)
                && holder.is_none_or(|holder| holder == main)
            {
                let clocks = mirrored_cooldowns(&self.seats, main);
                sync_mirrored_inventory(&mut self.inventory, unit, main, clocks);
            }
        }
    }

    pub(crate) fn sync_mirrored_inventory(&mut self, unit: Entity) {
        if let Some(main) = self.mirrored_inventory_owner(unit) {
            let clocks = mirrored_cooldowns(&self.seats, main);
            sync_mirrored_inventory(&mut self.inventory, unit, main, clocks);
        }
    }

    pub fn register_linked_death(&mut self, id: u32, group: DeathGroup) -> bool {
        let valid = self.seats.iter().any(|seat| seat.unit == Some(group.main))
            && self.alive(group.main)
            && !group.members.is_empty()
            && group.members.iter().enumerate().all(|(at, &member)| {
                self.alive(member)
                    && member != group.main
                    && !group.members[..at].contains(&member)
                    && !matches!(
                        self.hero_body_role.get(member),
                        Some(HeroBodyRole::Illusion { .. })
                    )
                    && !self.wears_illusion(member)
                    && !self.is_substitution_alternative(member)
                    && self.main_hero_of(member) == Some(group.main)
            });
        if !valid
            || self.specialist.death_groups.iter().any(|(held, old)| {
                *held == id
                    || old.main == group.main
                    || group.members.iter().any(|e| old.members.contains(e))
            })
        {
            return false;
        }
        self.specialist.death_groups.push((id, group));
        true
    }

    /// Settles one linked death through the ordinary bounty and respawn path.
    pub fn resolve_linked_death(
        &mut self,
        victim: Entity,
        killer: Option<Entity>,
        events: &mut Vec<Event>,
    ) -> bool {
        if !self.entities.contains(victim)
            || !self
                .specialist
                .death_groups
                .iter()
                .any(|(_, group)| group.main == victim || group.members.contains(&victim))
        {
            return false;
        }
        self.mark_specialist_fallen(victim);
        self.bury(vec![(victim, killer)], events);
        true
    }

    pub(crate) fn prepare_specialist_deaths(
        &mut self,
        fallen: Vec<(Entity, Option<Entity>)>,
    ) -> PreparedDeaths {
        if self.specialist.death_groups.is_empty() && self.specialist.substitutions.is_empty() {
            let reports = fallen
                .into_iter()
                .map(|(unit, killer)| self.fallen_body(unit, unit, killer, DeathCause::Killed))
                .collect();
            return PreparedDeaths {
                reports,
                retired: Vec::new(),
            };
        }
        let mut prepared = PreparedDeaths {
            reports: Vec::with_capacity(fallen.len()),
            retired: Vec::new(),
        };
        let mut settled_roots = Vec::new();
        for (unit, killer) in fallen {
            if prepared.retired.contains(&unit) || settled_roots.contains(&unit) {
                continue;
            }
            let snapshot = self.fallen_body(unit, unit, killer, DeathCause::Killed);
            let Some(victim) = self.substitution_casualty(unit, &mut prepared.retired) else {
                continue;
            };
            let main = self.prepare_linked_death(victim, &mut prepared.retired);
            if let Some(main) = main.filter(|&main| main != victim) {
                self.substitution_casualty(main, &mut prepared.retired);
            }
            if let Some(root) = main.or((victim != unit).then_some(victim)) {
                settled_roots.push(root);
            }
            prepared.reports.push(FallenBody {
                root: main.unwrap_or(victim),
                ..snapshot
            });
        }
        prepared
    }

    /// Holds a lethal blow on a linked body (a Meepo) in Wraith Delay before its group is
    /// settled, so the group lives on with it and dies with it when the delay runs out. A root
    /// that would reincarnate does so instead, as Aegis and Reincarnation come first.
    pub(crate) fn hold_linked_wraiths(
        &mut self,
        fallen: Vec<(Entity, Option<Entity>)>,
    ) -> Vec<(Entity, Option<Entity>)> {
        if self.specialist.death_groups.is_empty() {
            return fallen;
        }
        let mut unheld = Vec::with_capacity(fallen.len());
        for (unit, killer) in fallen {
            let held = self.linked_root(unit).is_some_and(|root| {
                !self.reincarnation_ready(root) && self.try_wraith_delay(unit, root, killer)
            });
            if !held {
                unheld.push((unit, killer));
            }
        }
        unheld
    }

    /// The main of the linked group `unit` lives and dies with.
    pub(crate) fn linked_root(&self, unit: Entity) -> Option<Entity> {
        self.specialist
            .death_groups
            .iter()
            .find(|(_, group)| group.main == unit || group.members.contains(&unit))
            .map(|(_, group)| group.main)
    }

    /// A lethal clone hit dissolves the group and despawns the clones even when Aegis revives the main. The hero kit can recreate them.
    fn prepare_linked_death(
        &mut self,
        victim: Entity,
        retired: &mut Vec<Entity>,
    ) -> Option<Entity> {
        let at = self
            .specialist
            .death_groups
            .iter()
            .position(|(_, group)| group.main == victim || group.members.contains(&victim))?;
        let (id, group) = self.specialist.death_groups.remove(at);
        self.clear_specialist_prd(PrdScope::LinkedGroup(id));
        self.mark_specialist_fallen(group.main);
        for member in group.members {
            self.mark_specialist_fallen(member);
            retired.push(member);
        }
        Some(group.main)
    }

    fn mark_specialist_fallen(&mut self, unit: Entity) {
        if let Some(health) = self.health.get_mut(unit) {
            health.hp = Fixed::ZERO;
        }
    }

    fn is_substitution_alternative(&self, unit: Entity) -> bool {
        self.specialist
            .substitutions
            .iter()
            .any(|active| active.group.alternatives.contains(&unit))
    }

    fn has_linked_death(&self, unit: Entity) -> bool {
        self.specialist
            .death_groups
            .iter()
            .any(|(_, group)| group.main == unit || group.members.contains(&unit))
    }

    fn carries_substitution_auras(&self, unit: Entity) -> bool {
        matches!(
            self.hero_body_role.get(unit),
            Some(HeroBodyRole::PrimalSplitSpirit {
                carries_auras: true,
                ..
            })
        )
    }

    pub fn substitute_entity(
        &mut self,
        group: SubstitutionGroup,
        duration: u32,
        ability: Option<AbilityId>,
    ) -> bool {
        let Some(slot) = self.owner_seat_of(group.original) else {
            return false;
        };
        let Some(team) = self.team.get(group.original).copied() else {
            return false;
        };
        // A body that lives and dies with others (an Ability Draft Meepo's Primal Split) keeps
        // its place: substituting it would break the group's shared death.
        if !self.alive(group.original)
            || self.has_linked_death(group.original)
            || self.specialist_substituted(group.original)
            || self.is_out_of_world(group.original)
            || !(1..=MAX_SUBSTITUTION_TICKS).contains(&duration)
            || group.alternatives.is_empty()
            || group.alternatives.len() != group.priority_order.len()
        {
            return false;
        }
        if !self.valid_substitutes(&group, team, slot) {
            return false;
        }
        let original = group.original;
        let Some(original_transform) = self.transform.get(original).copied() else {
            return false;
        };
        self.clear_displaced_orders(original);
        self.call_off_aims_at(original);
        self.transform.remove(original);
        for &unit in &group.alternatives {
            self.owner.insert(unit, slot);
            self.give_timed_life(
                unit,
                duration,
                (
                    Some(original),
                    ability.map(dotaoss_proto::Inflictor::Ability),
                ),
            );
        }
        self.specialist.substitutions.push(ActiveSubstitution {
            group,
            original_transform,
        });
        self.settle_entity_stats(original);
        self.refresh_sight();
        true
    }

    fn valid_substitutes(&self, group: &SubstitutionGroup, team: Team, slot: SlotId) -> bool {
        if group
            .alternatives
            .iter()
            .copied()
            .filter(|&unit| self.carries_substitution_auras(unit))
            .take(2)
            .count()
            > 1
        {
            return false;
        }
        for (at, &unit) in group.alternatives.iter().enumerate() {
            if unit == group.original
                || !self.alive(unit)
                || self.pos(unit).is_none()
                || self.team.get(unit) != Some(&team)
                || self.owner_seat_of(unit).is_some_and(|owner| owner != slot)
                || self.has_linked_death(unit)
                || group.alternatives[..at].contains(&unit)
                || !group.priority_order.contains(&unit)
                || self.specialist.substitutions.iter().any(|active| {
                    active.group.original == unit
                        || active.group.alternatives.contains(&unit)
                        || active.group.alternatives.contains(&group.original)
                })
            {
                return false;
            }
        }
        true
    }

    pub(crate) fn living_substitutes(&self, original: Entity) -> impl Iterator<Item = Entity> + '_ {
        self.specialist
            .substitutions
            .iter()
            .find(|active| active.group.original == original)
            .into_iter()
            .flat_map(|active| active.group.priority_order.iter().copied())
            .filter(|&unit| self.alive(unit))
    }

    pub(crate) fn specialist_substituted(&self, unit: Entity) -> bool {
        self.specialist
            .substitutions
            .iter()
            .any(|active| active.group.original == unit)
    }

    /// Camera anchor for the original's sheet while its world body is replaced.
    pub(super) fn substitute_sheet_transform(&self, original: Entity) -> Option<Transform> {
        let active = self
            .specialist
            .substitutions
            .iter()
            .find(|active| active.group.original == original)?;
        Some(
            self.living_substitutes(original)
                .find_map(|unit| self.transform.get(unit).copied())
                .unwrap_or(active.original_transform),
        )
    }

    pub(crate) fn tick_substitutions(&mut self) {
        self.reap_orphaned_dominated_creeps();
        self.reap_orphaned_tornados();
        for at in (0..self.specialist.substitutions.len()).rev() {
            let active = &self.specialist.substitutions[at];
            if !active
                .group
                .alternatives
                .iter()
                .any(|body| self.lapsed_lives.contains(body))
            {
                continue;
            }
            let aim = self
                .living_substitutes(active.group.original)
                .find_map(|unit| self.pos(unit));
            let active = self.specialist.substitutions.remove(at);
            self.land_substitution(active, aim);
            self.refresh_sight();
        }
    }

    fn land_substitution(
        &mut self,
        mut active: ActiveSubstitution,
        aim: Option<dotaoss_proto::Vec2>,
    ) {
        let original = active.group.original;
        let from = active.original_transform.pos;
        // Search near the surviving body and the saved origin once, then use the
        // hull-inset map clamp when both searches exhaust their bounds.
        active.original_transform.pos = aim
            .and_then(|aim| self.open_landing_for(original, aim))
            .unwrap_or_else(|| {
                self.resolve_landing_for(original, active.original_transform.pos)
                    .at
            });
        self.restore_substitution(&active);
        self.tell_jump(
            original,
            from,
            crate::game::EventVisibility::Nobody,
            dotaoss_proto::RelocationCause::Teleport,
        );
        for unit in active.group.alternatives {
            self.despawn(unit);
        }
    }

    fn restore_substitution(&mut self, active: &ActiveSubstitution) {
        let original = active.group.original;
        self.transform.insert(original, active.original_transform);
        self.settle_entity_stats(original);
    }

    fn substitution_casualty(&mut self, unit: Entity, retired: &mut Vec<Entity>) -> Option<Entity> {
        let Some(at) = self.specialist.substitutions.iter().position(|active| {
            active.group.original == unit || active.group.alternatives.contains(&unit)
        }) else {
            return Some(unit);
        };
        let group = &mut self.specialist.substitutions[at].group;
        if group.original != unit {
            retired.push(unit);
            group.alternatives.retain(|&body| body != unit);
            group.priority_order.retain(|&body| body != unit);
            if !group.alternatives.is_empty() {
                return None;
            }
        }
        let mut active = self.specialist.substitutions.remove(at);
        let original = active.group.original;
        if let Some(at) = self.pos(unit) {
            active.original_transform.pos = at;
        }
        self.mark_specialist_fallen(original);
        self.restore_substitution(&active);
        for &alternative in &active.group.alternatives {
            self.mark_specialist_fallen(alternative);
        }
        retired.extend(active.group.alternatives);
        Some(original)
    }

    /// The living creeps `seat` holds by persuasion, oldest first.
    pub(crate) fn persuaded_by(&self, seat: SlotId) -> impl Iterator<Item = Entity> + '_ {
        self.specialist
            .persuaded
            .iter()
            .filter(move |record| record.seat == seat && self.entities.contains(record.unit))
            .map(|record| record.unit)
    }

    pub(crate) fn is_persuaded(&self, unit: Entity) -> bool {
        self.specialist
            .persuaded
            .iter()
            .any(|record| record.unit == unit)
    }

    pub(crate) fn persuasion_record(&self, unit: Entity) -> Option<&PersuasionRecord> {
        self.specialist
            .persuaded
            .iter()
            .find(|record| record.unit == unit)
    }

    pub(crate) fn note_persuaded_damage(&mut self, unit: Entity) {
        if let Some(record) = self
            .specialist
            .persuaded
            .iter_mut()
            .find(|record| record.unit == unit)
        {
            record.last_damage_tick = Some(self.tick);
        }
    }

    /// Whether `entity` is a Dota creep-hero (`ConsideredHero = 1`: Spirit Bear, Primal Split
    /// Brewling, Visage Familiar, Warlock Golem, Astral Spirit, an Anointed Zealot, or a
    /// Helm-dominated creep).
    pub fn is_creep_hero(&self, entity: Entity) -> bool {
        matches!(
            self.hero_body_role.get(entity),
            Some(HeroBodyRole::SpiritBear { .. } | HeroBodyRole::PrimalSplitSpirit { .. })
        ) || self.is_anointed_zealot(entity)
            || self.def.get(entity).is_some_and(|d| d.0.is_creep_hero())
            || self.modifiers.get(entity).is_some_and(|mods| {
                mods.active()
                    .any(|held| matches!(held.kind, dotaoss_core::ModifierKind::Dominated { .. }))
            })
    }

    /// Whether `target` is an ordinary creep eligible for creep conversion (`Holy Persuasion`,
    /// `Helm of the Dominator`, `Helm of the Overlord`), excluding heroes, creep-heroes,
    /// siege creeps, Roshan, Tormentor, and Crystal Clone.
    pub fn is_capturable_creep(&self, caster: Entity, target: Entity) -> bool {
        if target == caster
            || !self.alive(caster)
            || !self.alive(target)
            || self.seats.iter().any(|s| s.unit == Some(target))
            || self.is_out_of_world(target)
            || self.is_creep_hero(target)
            || self.is_crystal_clone_entity(target)
        {
            return false;
        }
        let Some(&kind) = self.kind.get(target) else {
            return false;
        };
        kind_def(kind).creep
            && !matches!(
                kind,
                UnitKind::CreepSiege | UnitKind::Roshan | UnitKind::Tormentor
            )
    }

    /// Whether `target` can be dominated by `user` with Helm of the Dominator (`overlord = false`)
    /// or Helm of the Overlord (`overlord = true`).
    pub fn is_dominatable_creep(&self, user: Entity, target: Entity, overlord: bool) -> bool {
        self.team.get(user).is_some()
            && self.team.get(user) != self.team.get(target)
            && self.is_capturable_creep(user, target)
            && !self
                .stats
                .get(target)
                .is_some_and(|stats| stats.invulnerable)
            && (overlord || !self.def.get(target).is_some_and(|d| d.0.ancient))
    }

    pub fn persuade_unit(&mut self, caster: Entity, target: Entity, spec: PersuasionSpec) -> bool {
        let Some(seat) = self.owner_seat_of(caster) else {
            return false;
        };
        let Some(&team) = self.team.get(caster) else {
            return false;
        };
        let Some(&former) = self.team.get(target).filter(|&&side| side != team) else {
            return false;
        };
        if !self.stats.contains(target) {
            return false;
        }
        if team == Team::Neutral
            || !self.is_capturable_creep(caster, target)
            || spec.quota == 0
            || spec
                .hp_floor
                .is_some_and(|hp| !(1..=Fixed::MAX.to_int()).contains(&hp))
            || spec.max_hp.is_some_and(|hp| {
                !(1..=Fixed::MAX.to_int()).contains(&hp)
                    || spec.hp_floor.is_some_and(|floor| floor > hp)
            })
        {
            return false;
        }
        let original_team = self
            .specialist
            .persuaded
            .iter()
            .find(|record| record.unit == target)
            .map_or(former, |record| record.original_team);
        self.evict_persuasion(seat, spec.family, spec.quota);
        self.transfer_persuaded_unit(caster, target, team, seat);
        self.ensure_stats(target);
        let baseline_max = self
            .stats
            .get(target)
            .map_or(Fixed::ONE, |stats| stats.max_hp);
        let bonus_hp = self.apply_persuasion_health(target, baseline_max, spec);
        self.specialist.persuaded.push(PersuasionRecord {
            seat,
            unit: target,
            original_team,
            hp_floor: spec.hp_floor,
            family: spec.family,
            bonus_hp,
            last_damage_tick: None,
            shard_upgraded: false,
        });
        self.refresh_sight();
        true
    }

    fn transfer_persuaded_unit(
        &mut self,
        caster: Entity,
        target: Entity,
        team: Team,
        seat: SlotId,
    ) {
        self.clear_prior_creep_control(target, team);
        self.depart_camp_on_capture(caster, target);
        self.visibility.remove(target);
        self.set_team(target, team);
        self.owner.insert(target, seat);
        self.march.remove(target);
        self.lane.remove(target);
        self.lane_ai.remove(target);
        self.neutral_ai.remove(target);
        self.neutral_cast_wait.remove(target);
        self.clear_displaced_orders(target);
        self.route.remove(target);
        self.call_off_aims(target, |side| side == team);
    }

    pub(crate) fn remove_persuaded_record(&mut self, unit: Entity) {
        let mut removed_bonus = 0i32;
        self.specialist.persuaded.retain(|r| {
            if r.unit == unit {
                removed_bonus = removed_bonus.saturating_add(r.bonus_hp);
                false
            } else {
                true
            }
        });
        if removed_bonus != 0
            && let Some(bonus) = self.stat_bonus.get_mut(unit)
        {
            bonus.max_hp = bonus.max_hp.saturating_sub(removed_bonus);
        }
    }

    /// Reverts Overlord's neutral ability rank bonus when an Overlord-dominated creep loses its
    /// domination modifier.
    pub(crate) fn clear_overlord_rank_if_present(&mut self, target: Entity) {
        let has_overlord = self.modifiers.get(target).is_some_and(|m| {
            m.active().any(|h| {
                matches!(
                    h.kind,
                    dotaoss_core::ModifierKind::Dominated { overlord: true }
                )
            })
        });
        let ranks = &mut self.specialist.overlord.raised;
        let Some(at) = ranks.iter().position(|(creep, _)| *creep == target) else {
            return;
        };
        let (_, raised) = ranks.swap_remove(at);
        if !has_overlord {
            return;
        }
        if let Some(book) = self.abilities.get_mut(target) {
            for (id, by) in raised {
                if let Some(held) = book.slots.iter_mut().find(|held| held.id == id) {
                    held.level = held.level.saturating_sub(by);
                }
            }
        }
    }

    /// Strips any previous conversion/domination bindings, active Wildkin tornados (on side
    /// change), Overlord rank bonuses, and Anoint slot before a new controller takes over `target`.
    pub(crate) fn clear_prior_creep_control(&mut self, target: Entity, new_team: Team) {
        if self.team.get(target) != Some(&new_team) {
            self.clear_caster_tornados(target);
        }
        self.clear_overlord_rank_if_present(target);
        self.remove_persuaded_record(target);
        if let Some(prev) = self
            .enchantress
            .enchanted
            .iter()
            .find(|e| e.creep == target)
            .map(|e| e.bonus_hp)
            && let Some(bonus) = self.stat_bonus.get_mut(target)
        {
            bonus.max_hp -= prev;
        }
        self.enchantress.enchanted.retain(|e| e.creep != target);
        self.timed_summons.0.retain(|s| s.entity != target);
        self.remove_modifiers_where(target, crate::game::RemovalReason::Replaced, |m| {
            matches!(
                m.kind,
                dotaoss_core::ModifierKind::Dominated { .. }
                    | dotaoss_core::ModifierKind::TimedLife
            ) || m.kind.effect_id() == dotaoss_proto::EffectId::ENCHANT_DOMINATE
                || m.inflictor == Some(dotaoss_proto::Inflictor::Ability(AbilityId::ZEALOT))
        });
        if let Some(book) = self.abilities.get_mut(target) {
            book.slots
                .retain(|s| s.id != AbilityId::ANOINT && s.id != AbilityId::MARTYRDOM);
        }
    }

    /// Despawns any active Wildkin Tornado summoned by `caster`.
    pub(crate) fn clear_caster_tornados(&mut self, caster: Entity) {
        let tornados: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.neutral.get(e) == Some(&dotaoss_core::NeutralKind::WildkinTornado)
                    && self.modifiers.get(e).is_some_and(|m| {
                        m.active().any(|h| {
                            h.kind == dotaoss_core::ModifierKind::TimedLife
                                && h.source == Some(caster)
                        })
                    })
            })
            .collect();
        for tornado in tornados {
            self.despawn(tornado);
        }
    }

    /// Common domination transfer for Helm of the Dominator and Helm of the Overlord: enforces
    /// creep-hero and Ancient exclusions, replaces any previous dominated creep (`count_limit = 1`),
    /// reports camp departure once, detaches lane marching, awards `bounty_pct` (`50%`/`100%`)
    /// unreliable gold and XP, fixes the creep's death bounty (`100`/`250`), raises creep ability
    /// ranks (`+1` for Overlord), and applies `ModifierKind::Dominated`.
    pub fn dominate_unit(
        &mut self,
        user: Entity,
        item: dotaoss_proto::ItemId,
        overlord: bool,
        target: Entity,
    ) -> bool {
        let (Some(&side), Some(slot)) = (self.team.get(user), self.owner_seat_of(user)) else {
            return false;
        };
        if side == Team::Neutral || !self.is_dominatable_creep(user, target, overlord) {
            return false;
        }
        self.remove_helm_creeps(slot, Some(target), None);
        self.pay_dominate_capture_bounty(user, item, overlord, target);
        self.clear_prior_creep_control(target, side);
        self.depart_camp_on_capture(user, target);
        self.visibility.remove(target);
        self.set_team(target, side);
        self.owner.insert(target, slot);
        self.dispel(
            target,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        self.march.remove(target);
        self.lane.remove(target);
        self.lane_ai.remove(target);
        self.neutral_ai.remove(target);
        self.neutral_cast_wait.remove(target);
        self.clear_displaced_orders(target);
        self.route.remove(target);
        self.call_off_aims(target, |t| t == side);
        self.put_modifier(
            target,
            crate::game::Modifier::new(
                dotaoss_core::ModifierKind::Dominated { overlord },
                Some(user),
                Some(dotaoss_proto::Inflictor::Item(item)),
                None,
            ),
        );
        let inc = dotaoss_core::item_def(item).map_or(i32::from(overlord), |d| {
            d.value_int("creep_ability_level_increase")
        });
        if inc > 0 {
            self.raise_creep_ability_levels(target, inc as u8);
        }
        self.on_creep_dominated_chen(user, target);
        self.ensure_stats(target);
        if let (Some(pool), Some(stats)) = (self.health.get_mut(target), self.stats.get(target)) {
            pool.hp = stats.max_hp;
        }
        self.refresh_sight();
        true
    }

    fn pay_dominate_capture_bounty(
        &mut self,
        user: Entity,
        item: dotaoss_proto::ItemId,
        overlord: bool,
        target: Entity,
    ) {
        let def = dotaoss_core::item_def(item);
        let bounty_pct = def.map_or(if overlord { 100 } else { 50 }, |d| {
            d.value_int("bounty_pct")
        });
        let fixed_bounty = def.map_or(if overlord { 250 } else { 100 }, |d| {
            d.value_int("bounty_gold")
        });
        if let Some(bounty) = self.bounty.get(target).copied()
            && let Some(seat) = self.combat_seat_of(user)
        {
            let gold = bounty.gold.max.saturating_mul(bounty_pct) / 100;
            if gold > 0 {
                self.award_gold(seat, gold, crate::game::GoldPool::Unreliable);
            }
            let xp = bounty.xp.saturating_mul(bounty_pct) / 100;
            if xp > 0 {
                let mut events = Vec::new();
                self.grant_xp(seat, xp, &mut events);
                self.events.extend(events);
            }
        }
        if let Some(bounty) = self.bounty.get_mut(target) {
            bounty.gold = dotaoss_core::GoldRange::exactly(fixed_bounty);
        }
    }

    /// Raises all ability slots on `unit` by `delta` levels, capped at each ability's `max_level`,
    /// and remembers what each rose so the end of the domination takes back exactly that.
    pub(crate) fn raise_creep_ability_levels(&mut self, unit: Entity, delta: u8) {
        let Some(book) = self.abilities.get_mut(unit) else {
            return;
        };
        let mut raised = Vec::new();
        for held in &mut book.slots {
            if held.id == AbilityId::ANOINT {
                continue;
            }
            let cap = dotaoss_core::ability_def(held.id).map_or(4, |def| def.max_level);
            let level = held.level.saturating_add(delta).min(cap).max(held.level);
            if level > held.level {
                raised.push((held.id, level - held.level));
                held.level = level;
            }
        }
        let entities = &self.entities;
        let ranks = &mut self.specialist.overlord.raised;
        // A record outlives no creep: one per living dominated creep.
        ranks.retain(|(creep, _)| *creep != unit && entities.contains(*creep));
        if !raised.is_empty() {
            ranks.push((unit, raised));
        }
    }

    /// Applies the 3-second (`creep_damage_taken_cooldown`) cooldown lock to the controller's
    /// bound Helm of the Dominator / Helm of the Overlord when its dominated creep takes damage
    /// from an enemy hero (or creep-hero) or Roshan.
    pub(crate) fn apply_dominate_damage_cooldown(&mut self, felt: &[crate::game::Landed]) {
        for blow in felt {
            if !self.is_positive_hostile_harm(blow) {
                continue;
            }
            let target = blow.target;
            let Some((controller, helm_item)) = self.modifiers.get(target).and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    dotaoss_core::ModifierKind::Dominated { overlord } => {
                        Some((h.source?, Self::dominated_helm_item(overlord, h.inflictor)))
                    }
                    _ => None,
                })
            }) else {
                continue;
            };
            self.lock_controller_helm_cooldown(controller, helm_item);
        }
    }

    fn dominated_helm_item(
        overlord: bool,
        inflictor: Option<dotaoss_proto::Inflictor>,
    ) -> dotaoss_proto::ItemId {
        match inflictor {
            Some(dotaoss_proto::Inflictor::Item(id)) => id,
            _ if overlord => dotaoss_proto::ItemId::HELM_OF_THE_OVERLORD,
            _ => dotaoss_proto::ItemId::HELM_OF_THE_DOMINATOR,
        }
    }

    fn lock_controller_helm_cooldown(
        &mut self,
        controller: Entity,
        helm_item: dotaoss_proto::ItemId,
    ) {
        let secs = dotaoss_core::item_def(helm_item)
            .map_or(3, |d| d.value_int("creep_damage_taken_cooldown"))
            .max(0) as u32;
        let lock = secs * dotaoss_core::rules::TICKS_PER_SECOND;
        let mut locked = false;
        if let Some(bag) = self.inventory.get_mut(controller) {
            for stack in bag.slots.iter_mut().flatten() {
                if stack.id == helm_item {
                    stack.cooldown = stack.cooldown.max(lock);
                    locked = true;
                }
            }
        }
        if locked {
            let old = self
                .item_clocks_of(controller)
                .iter()
                .find_map(|&(item, wait)| (item == helm_item).then_some(wait))
                .unwrap_or_default();
            if lock > old {
                self.owe_wait(controller, helm_item, lock);
            }
        }
    }

    /// Kills any dominated creep whose controller no longer carries the specific Helm variant that
    /// dominated it in their carried or backpack slots (e.g. sold, dropped, or moved to stash).
    pub fn reap_orphaned_dominated_creeps(&mut self) {
        let mut orphaned = Vec::new();
        for (entity, mods) in self.modifiers.iter() {
            for held in mods.active() {
                let dotaoss_core::ModifierKind::Dominated { overlord } = held.kind else {
                    continue;
                };
                let Some(controller) = held.source else {
                    continue;
                };
                let helm_item = Self::dominated_helm_item(overlord, held.inflictor);
                let holds_bound_helm = self.inventory.get(controller).is_some_and(|bag| {
                    bag.slots
                        .iter()
                        .flatten()
                        .any(|stack| stack.id == helm_item)
                });
                if !holds_bound_helm {
                    orphaned.push((controller, entity));
                    break;
                }
            }
        }
        for (controller, entity) in orphaned {
            if self.alive(entity) {
                self.kill_by_hp_removal(controller, entity);
            }
        }
    }

    /// Despawns any Wildkin Tornado whose caster is no longer alive (e.g. after timed expiry).
    pub(crate) fn reap_orphaned_tornados(&mut self) {
        let orphaned: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.neutral.get(e) == Some(&dotaoss_core::NeutralKind::WildkinTornado)
                    && self.modifiers.get(e).is_some_and(|m| {
                        m.active().any(|h| {
                            h.kind == dotaoss_core::ModifierKind::TimedLife
                                && h.source.is_some_and(|caster| !self.alive(caster))
                        })
                    })
            })
            .collect();
        for tornado in orphaned {
            self.despawn(tornado);
        }
    }

    /// Moves an existing persuaded creep directly to `family` without running eviction.
    pub(crate) fn set_persuasion_family(&mut self, unit: Entity, family: AbilityId) {
        if let Some(record) = self
            .specialist
            .persuaded
            .iter_mut()
            .find(|r| r.unit == unit)
        {
            record.family = family;
        }
    }

    /// Moves an existing persuaded creep into `family`, enforcing `quota` in the destination family.
    pub(crate) fn reclassify_persuasion(&mut self, unit: Entity, family: AbilityId, quota: usize) {
        let Some((seat, current)) = self
            .specialist
            .persuaded
            .iter()
            .find(|r| r.unit == unit)
            .map(|r| (r.seat, r.family))
        else {
            return;
        };
        if current == family {
            return;
        }
        if quota == 0 {
            self.despawn(unit);
            return;
        }
        self.evict_persuasion(seat, family, quota);
        if let Some(record) = self
            .specialist
            .persuaded
            .iter_mut()
            .find(|r| r.unit == unit)
        {
            record.family = family;
        }
    }

    pub(crate) fn mark_persuaded_shard_upgraded(&mut self, unit: Entity) -> bool {
        let Some(record) = self
            .specialist
            .persuaded
            .iter_mut()
            .find(|r| r.unit == unit)
        else {
            return false;
        };
        if record.shard_upgraded {
            return false;
        }
        record.shard_upgraded = true;
        true
    }

    pub(crate) fn persuaded_needs_shard_upgrade(&self, unit: Entity) -> bool {
        self.specialist
            .persuaded
            .iter()
            .any(|r| r.unit == unit && !r.shard_upgraded)
    }

    fn evict_persuasion(&mut self, seat: SlotId, family: AbilityId, quota: usize) {
        let matching = |record: &PersuasionRecord| record.seat == seat && record.family == family;
        let count = self
            .specialist
            .persuaded
            .iter()
            .filter(|record| matching(record))
            .count();
        for _ in quota.saturating_sub(1)..count {
            let oldest = self
                .specialist
                .persuaded
                .iter()
                .find(|record| matching(record))
                .expect("persuasion quota has an older unit")
                .unit;
            self.despawn(oldest);
        }
    }

    pub(crate) fn persuaded_hp_changed(&self, unit: Entity, maximum: i32) -> bool {
        self.specialist.persuaded.iter().any(|record| {
            record.unit == unit && record.hp_floor.is_some_and(|previous| previous != maximum)
        })
    }

    pub(crate) fn update_persuaded_hp(&mut self, unit: Entity, maximum: i32) {
        let Some(record) = self
            .specialist
            .persuaded
            .iter_mut()
            .find(|record| record.unit == unit)
        else {
            return;
        };
        let Some(previous) = record.hp_floor.replace(maximum) else {
            return;
        };
        let change = maximum - previous;
        if change != 0 {
            record.bonus_hp = record.bonus_hp.saturating_add(change);
            let stats_bonus = self.stat_bonus.get_or_insert_with(unit, Default::default);
            stats_bonus.max_hp = stats_bonus.max_hp.saturating_add(change);
        }
    }

    fn apply_persuasion_health(
        &mut self,
        unit: Entity,
        old_max: Fixed,
        spec: PersuasionSpec,
    ) -> i32 {
        let before = self.health.get(unit).expect("a living creep has health").hp;
        let cap = spec
            .max_hp
            .or_else(|| spec.hp_floor.filter(|&hp| Fixed::from_int(hp) > old_max));
        let mut delta = 0i32;
        if let Some(max) = cap {
            delta = max.saturating_sub(old_max.to_int());
            let bonus = self.stat_bonus.get_or_insert_with(unit, Default::default);
            bonus.max_hp = bonus.max_hp.saturating_add(delta);
        }
        self.ensure_stats(unit);
        if let (Some(h), Some(stats)) = (self.health.get_mut(unit), self.stats.get(unit)) {
            let max_hp = stats.max_hp.max(Fixed::ONE);
            h.hp = before
                .max(Fixed::from_int(spec.hp_floor.unwrap_or(1)))
                .min(max_hp)
                .max(Fixed::ONE);
        }
        delta
    }
}

fn mirrored_cooldowns(seats: &[Seat], main: Entity) -> &[(ItemId, u32)] {
    seats
        .iter()
        .find(|seat| seat.unit == Some(main))
        .map_or(&[], |seat| seat.item_clocks.as_slice())
}

fn sync_mirrored_inventory(
    inventory: &mut crate::engine::Table<Inventory>,
    unit: Entity,
    main: Entity,
    clocks: &[(ItemId, u32)],
) {
    let Some(source) = inventory.get(main) else {
        return;
    };
    let desired = std::array::from_fn(|at| {
        source
            .slots
            .get(at)
            .copied()
            .flatten()
            .filter(|stack| MeepoItem::of(stack.id) != MeepoItem::Excluded)
    });
    let scroll = source.town_portal;
    if let Some(bag) = inventory.get_mut(unit) {
        sync_mirrored_slots(&mut bag.slots, desired, clocks);
        bag.town_portal =
            scroll.map(|source| sync_mirrored_stack(bag.town_portal.flatten(), source, &[]));
    }
}

/// Whether a Tempest Double's bag gets a copy of an item: never one this build does not know.
fn copyable_by_double(item: ItemId) -> bool {
    item_def(item).is_some_and(dotaoss_core::ItemDef::copyable_by_double)
}

fn same_stack(old: ItemStack, new: ItemStack) -> bool {
    (old.id, old.owner, old.bought_tick) == (new.id, new.owner, new.bought_tick)
}

/// A mirror shows the holder's cooldown. Scroll and Treads clocks belong to each body.
fn sync_mirrored_stack(
    old: Option<ItemStack>,
    source: Option<ItemStack>,
    clocks: &[(ItemId, u32)],
) -> Option<ItemStack> {
    let source = source?;
    let mut stack = old
        .filter(|&stack| same_stack(stack, source))
        .or_else(|| InventoryRole::CloneMirroredCDs.copy_stack(source))?;
    let waits_as = dotaoss_core::item_wait_key(source.id);
    if MeepoItem::of(waits_as) == MeepoItem::Shared {
        let wait = clocks
            .iter()
            .find_map(|&(item, ticks)| (item == waits_as).then_some(ticks))
            .unwrap_or(0);
        stack.cooldown = source.cooldown.max(wait);
    }
    stack.level = source.level;
    stack.charges = source.charges;
    stack.free_charges = source.free_charges;
    stack.sentries = source.sentries;
    stack.sentry_active = source.sentry_active;
    stack.rune = source.rune;
    stack.recharge_left = source.recharge_left;
    stack.life = source.life;
    Some(stack)
}

fn sync_mirrored_slots(
    slots: &mut [Option<ItemStack>],
    desired: [Option<ItemStack>; rules::INVENTORY_SLOTS + 1],
    clocks: &[(ItemId, u32)],
) {
    let mut old: [Option<ItemStack>; rules::INVENTORY_SLOTS + 1] =
        std::array::from_fn(|at| slots[at]);
    // Match unchanged positions first, so identical purchases in two slots keep their own waits.
    for (at, source) in desired.into_iter().enumerate() {
        slots[at] = source.and_then(|source| {
            old[at]
                .filter(|&stack| same_stack(stack, source))
                .and_then(|_| old[at].take())
        });
    }
    for (at, source) in desired.into_iter().enumerate() {
        let Some(source) = source else { continue };
        let previous = slots[at].or_else(|| {
            old.iter_mut()
                .find(|slot| slot.is_some_and(|stack| same_stack(stack, source)))
                .and_then(Option::take)
        });
        slots[at] = sync_mirrored_stack(previous, Some(source), clocks);
    }
}

impl World {
    /// Registers the current bearer of an item instance. Moving it keeps its streak.
    pub fn bind_prd_item(&mut self, instance: u32, unit: Entity) -> bool {
        if !self.entities.contains(unit) {
            return false;
        }
        let bindings = &mut self.specialist.prd_items;
        match bindings.binary_search_by_key(&instance, |binding| binding.0) {
            Ok(at) => bindings[at].1 = unit,
            Err(at) => bindings.insert(at, (instance, unit)),
        }
        true
    }

    pub fn clear_specialist_prd(&mut self, scope: PrdScope) {
        self.specialist.prd.retain(|roll| roll.key.scope != scope);
        if let PrdScope::ItemInstance(instance) = scope {
            self.specialist.prd_items.retain(|&(id, _)| id != instance);
        }
    }

    pub(crate) fn roll_attack_prd(
        &mut self,
        attacker: Entity,
        target: Entity,
        roll: AttackPrd,
        odds: Odds,
    ) -> bool {
        self.roll_specialist_prd(PrdSource::Attack(attacker, roll), Some(target), odds)
            .expect("an attack PRD has its own stream")
    }

    pub(crate) fn roll_specialist_prd(
        &mut self,
        source: impl Into<PrdSource>,
        target: Option<Entity>,
        odds: Odds,
    ) -> Option<bool> {
        let source = source.into();
        let attacker = match source {
            PrdSource::Attack(attacker, _)
            | PrdSource::Scoped(PrdKey {
                scope: PrdScope::Entity(attacker),
                ..
            }) => Some(attacker),
            PrdSource::Scoped(_) => None,
        };
        let odds = attacker
            .zip(target)
            .map_or(odds, |(by, on)| self.fortune_proc_odds(by, on, odds));
        match source {
            PrdSource::Scoped(key) => self.roll_scoped_prd(key, odds),
            PrdSource::Attack(attacker, roll) => {
                let rng = &self.rng;
                let bank = self.prd.get_or_insert_with(attacker, Default::default);
                let seed = |purpose, stream| {
                    PseudoRandom::new(rng.for_unit(purpose, wire_id(attacker), stream))
                };
                let prd = match roll {
                    AttackPrd::Accuracy => bank
                        .get_or_insert_prd(crate::game::PrdSlotKey::Accuracy, || {
                            seed(Purpose::Accuracy, 0)
                        }),
                    AttackPrd::LuckyShot => bank
                        .get_or_insert_prd(crate::game::PrdSlotKey::LuckyShot, || {
                            seed(Purpose::LuckyShot, 0)
                        }),
                    AttackPrd::Pierce(slot) => bank
                        .get_or_insert_prd(crate::game::PrdSlotKey::Pierce(slot as u16), || {
                            seed(Purpose::Pierce, slot as u8)
                        }),
                    AttackPrd::Crit(slot, stream) => bank
                        .get_or_insert_prd(crate::game::PrdSlotKey::Crit(slot as u16), || {
                            seed(Purpose::Crit, stream)
                        }),
                    AttackPrd::Item(slot) => bank
                        .get_or_insert_prd(crate::game::PrdSlotKey::Crit(slot as u16), || {
                            seed(Purpose::ItemProc, slot as u8)
                        }),
                };
                Some(prd.roll(odds))
            }
        }
    }

    fn roll_scoped_prd(&mut self, key: PrdKey, odds: Odds) -> Option<bool> {
        let stream = self.specialist_prd_stream(key.scope)?;
        if odds == Odds::NEVER {
            return Some(false);
        }
        let origin = match key.origin {
            Inflictor::Ability(id) => u32::from(id.0),
            Inflictor::Item(id) => (1 << 16) | u32::from(id.0),
            Inflictor::MapRule(rule) => (2 << 16) | u32::from(rule as u8),
        };
        let offset = (u64::from(origin) << 16) | u64::from(key.purpose);
        let bank = &mut self.specialist.prd;
        let at = match bank.binary_search_by_key(&key, |entry| entry.key) {
            Ok(at) => at,
            Err(at) => {
                let roll = PseudoRandom::new(self.rng.for_specialist_prd(stream, offset));
                bank.insert(at, PrdRoll { key, stream, roll });
                at
            }
        };
        Some(bank[at].roll.roll(odds))
    }

    fn specialist_prd_stream(&self, scope: PrdScope) -> Option<u64> {
        match scope {
            PrdScope::Entity(body) => self.prd_body_identity(body),
            PrdScope::LinkedGroup(id) => self
                .specialist
                .death_groups
                .iter()
                .any(|&(held, _)| held == id)
                .then_some((1 << 48) | u64::from(id)),
            PrdScope::ItemInstance(id) => self
                .specialist
                .prd_items
                .binary_search_by_key(&id, |binding| binding.0)
                .ok()
                .map(|_| (2 << 48) | u64::from(id)),
        }
    }

    fn prd_body_identity(&self, body: Entity) -> Option<u64> {
        let seat = self.owner_seat_of(body)?;
        let (role, instance) = match self.hero_body_role.get(body) {
            Some(HeroBodyRole::MainHero) => (0, 0),
            Some(HeroBodyRole::TempestDouble { spawned_at, .. }) => (1, *spawned_at),
            Some(HeroBodyRole::SpiritBear { .. }) => (2, 0),
            Some(HeroBodyRole::MeepoClone { clone_index, .. }) => (3, u32::from(*clone_index)),
            Some(HeroBodyRole::PrimalSplitSpirit { priority, .. }) => (4, u32::from(*priority)),
            Some(HeroBodyRole::Illusion { source_ability, .. }) => {
                let serial = u64::from(*self.illusion_prd_serial.get(body)?);
                return Some(
                    (1 << 59)
                        | (u64::from(seat.0) << 48)
                        | (u64::from(source_ability.0) << 32)
                        | serial,
                );
            }
            None if self.main_hero_of(body) == Some(body) => (0, 0),
            None => return None,
        };
        Some((role << 40) | (u64::from(seat.0) << 32) | u64::from(instance))
    }

    #[inline(never)]
    pub(crate) fn teardown_specialist(&mut self, unit: Entity, reason: TeardownReason) -> bool {
        if !matches!(reason, TeardownReason::Despawn | TeardownReason::Reset) {
            return false;
        }
        self.specialist
            .summon_rules
            .0
            .retain(|summon| summon.unit != unit);
        self.teardown_specialist_kits(unit);
        self.hero_body_role.remove(unit);
        self.illusion_prd_serial.remove(unit);
        self.inventory_role.remove(unit);
        self.teardown_arc_warden(unit);
        let seat = self
            .seats
            .iter()
            .find(|seat| seat.unit == Some(unit))
            .map(|seat| seat.slot);
        let mut retire: Vec<_> = self
            .hero_body_role
            .iter()
            .filter_map(|(body, role)| {
                let owned_illusion = matches!(role, HeroBodyRole::Illusion { .. })
                    && seat.is_some_and(|seat| self.owner.get(body) == Some(&seat));
                (owned_illusion || role.main() == Some(unit)).then_some(body)
            })
            .collect();
        if let Some(seat) = seat {
            self.specialist
                .illusion_serials
                .retain(|&((owner, _), _)| owner != seat);
        }
        let restored = self.detach_specialist_groups(unit, &mut retire);
        self.specialist.persuaded.retain(|record| {
            if Some(record.seat) == seat && record.unit != unit {
                retire.push(record.unit);
                false
            } else {
                record.unit != unit
            }
        });
        self.specialist
            .prd_items
            .retain(|&(_, holder)| holder != unit);
        self.specialist.prd.retain(|roll| match roll.key.scope {
            PrdScope::Entity(body) => body != unit,
            PrdScope::LinkedGroup(id) => self
                .specialist
                .death_groups
                .iter()
                .any(|&(held, _)| held == id),
            PrdScope::ItemInstance(id) => self
                .specialist
                .prd_items
                .binary_search_by_key(&id, |binding| binding.0)
                .is_ok(),
        });
        retire.sort_unstable();
        retire.dedup();
        for body in retire {
            self.despawn(body);
        }
        restored
    }

    /// Drops each specialist kit's runtime state of a unit leaving the world.
    fn teardown_specialist_kits(&mut self, unit: Entity) {
        self.teardown_invoker(unit);
        self.teardown_kez(unit);
        self.teardown_morphling(unit);
        self.teardown_chen(unit);
        self.teardown_brewmaster(unit);
        self.teardown_meepo(unit);
        self.teardown_rubick(unit);
        self.teardown_lone_druid(unit);
    }

    /// The bodies that live and die with `main`, in the order they joined.
    pub(crate) fn linked_members(&self, main: Entity) -> impl Iterator<Item = Entity> + '_ {
        self.specialist
            .death_groups
            .iter()
            .filter(move |(_, group)| group.main == main)
            .flat_map(|(_, group)| group.members.iter().copied())
    }

    pub(crate) fn prune_meepo_earners(&mut self, retiring: Option<Entity>) {
        let window = dotaoss_core::heroes::meepo::data::MEEPO_DIVIDED_WE_STAND
            .value("xp_penalty_time")
            .first()
            .secs()
            .ticks();
        let cutoff = self.tick.saturating_sub(window);
        self.specialist.recent_meepo_earners.0.retain(|record| {
            record.tick >= cutoff && retiring != Some(record.main) && retiring != Some(record.body)
        });
    }

    pub(crate) fn meepo_experience_divisor(
        &mut self,
        main: Entity,
        at: Vec2,
        guaranteed: Option<Entity>,
    ) -> i32 {
        if self.carried_level(main, AbilityId::DIVIDED_WE_STAND) == 0 {
            return 1;
        }
        let bodies = self.meepo_bodies(main);
        let near = rules::units(rules::XP_RADIUS);
        for body in bodies {
            if guaranteed != Some(body) && self.pos(body).is_none_or(|pos| !pos.within(at, near)) {
                continue;
            }
            let earners = &mut self.specialist.recent_meepo_earners.0;
            if let Some(record) = earners
                .iter_mut()
                .find(|entry| entry.main == main && entry.body == body)
            {
                record.tick = self.tick;
            } else {
                earners.push(MeepoEarner {
                    main,
                    body,
                    tick: self.tick,
                });
            }
        }
        self.specialist
            .recent_meepo_earners
            .0
            .iter()
            .filter(|entry| entry.main == main)
            .count()
            .max(1) as i32
    }

    /// Joins one more body to `main`'s linked death, by the rules a group is registered by.
    pub(crate) fn add_linked_member(&mut self, main: Entity, member: Entity) -> bool {
        let Some(at) = self
            .specialist
            .death_groups
            .iter()
            .position(|(_, group)| group.main == main)
        else {
            return false;
        };
        let (id, mut group) = self.specialist.death_groups.remove(at);
        group.members.push(member);
        if self.register_linked_death(id, group.clone()) {
            return true;
        }
        group.members.pop();
        self.specialist.death_groups.insert(at, (id, group));
        false
    }

    /// Schedules the same return as the spirits' natural expiry on the next tick.
    pub(crate) fn expire_substitution(&mut self, original: Entity) -> bool {
        let Some(active) = self
            .specialist
            .substitutions
            .iter()
            .find(|active| active.group.original == original)
        else {
            return false;
        };
        for &body in &active.group.alternatives {
            if let Some(held) = self.modifiers.get_mut(body).and_then(|mods| {
                mods.0
                    .iter_mut()
                    .find(|held| held.kind == dotaoss_core::ModifierKind::TimedLife)
            }) {
                held.ticks_left = crate::game::OptTicks::some(1);
            }
        }
        true
    }

    /// The specialist kits' reactions to the blows of one damage step.
    #[inline(never)]
    pub(crate) fn on_damage_specialists(&mut self, felt: &[crate::game::Landed]) {
        self.on_damage_brewmaster(felt);
    }

    /// The specialist kits' reactions to an attack that landed.
    pub(crate) fn on_attack_landed_specialists(&mut self, by: Entity, on: Entity) {
        self.on_attack_landed_brewling(by, on);
        self.on_attack_landed_meepo(by, on);
    }

    fn detach_specialist_groups(&mut self, unit: Entity, retire: &mut Vec<Entity>) -> bool {
        self.specialist.death_groups.retain_mut(|(_, group)| {
            if group.main == unit {
                retire.extend(&group.members);
                return false;
            }
            group.members.retain(|&member| member != unit);
            !group.members.is_empty()
        });
        let mut restored = false;
        for at in (0..self.specialist.substitutions.len()).rev() {
            let group = &mut self.specialist.substitutions[at].group;
            if group.original == unit {
                retire.extend(&group.alternatives);
                self.specialist.substitutions.remove(at);
            } else if group.alternatives.contains(&unit) {
                group.alternatives.retain(|&member| member != unit);
                group.priority_order.retain(|&member| member != unit);
                if group.alternatives.is_empty() {
                    let active = self.specialist.substitutions.remove(at);
                    let aim = Some(active.original_transform.pos);
                    self.land_substitution(active, aim);
                    restored = true;
                }
            }
        }
        restored
    }
}
