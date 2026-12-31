use std::cmp::Ordering;

use dotaoss_bot_sdk::AbilityEvalContext;
pub(super) use dotaoss_bot_sdk::estimate::fully_castable;
use dotaoss_proto::{
    AbilityId, AbilitySlot, AbilityView, EntityId, ItemId, ItemSlot, Order, TalentSlot, Target,
};

use super::context::{ApiContext, register_named_abilities, register_named_units, register_units};
use super::globals::{integer, seconds, string_bytes, string_id};
use super::*;
use crate::catalogue_keys::{ABILITY_LOOKUP_FUEL, ability_by_key};

mod metadata;

/// Dota's name of the Attribute Bonus, which it keeps beside the talents.
const ATTRIBUTE_BONUS_KEY: &str = "special_bonus_attributes";

/// What Dota 7.42a's script puts in a slot it keeps empty: the slot holds its place and `GetAbilityInSlot` answers nil.
const EMPTY_SLOT_KEY: &str = "generic_hidden";

/// How many keys a hero's script lists at most (`Ability1` to `Ability24`). Dota 7.42a (round-5 run probe14) seats the Attribute Bonus
/// only where one of them is left: Invoker lists all 24 and has none.
const SCRIPT_SLOT_LIMIT: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Identity {
    Ability {
        unit: EntityId,
        slot: AbilitySlot,
        id: AbilityId,
    },
    SubAbility {
        unit: EntityId,
        id: AbilityId,
    },
    Innate {
        unit: EntityId,
        id: AbilityId,
    },
    Talent {
        unit: EntityId,
        slot: TalentSlot,
    },
    /// The Attribute Bonus (`special_bonus_attributes`): Dota lists it after the talents and answers as one.
    AttributeBonus {
        unit: EntityId,
    },
    /// A key the hero's script lists that DotaOSS plays no ability for (`rubick_empty1`, `doom_bringer_empty2`, `rubick_hidden3`): Dota
    /// 7.42a (round-5 run probe14) answers each as an ability that cannot be learned, `at` being its place in `script_slots`.
    Placeholder {
        unit: EntityId,
        at: u8,
    },
    Item {
        unit: EntityId,
        slot: u8,
        id: ItemId,
    },
    GroundItem {
        id: EntityId,
        item: ItemId,
    },
}

impl Identity {
    pub(super) fn ability_id(self) -> Option<AbilityId> {
        match self {
            Self::Ability { id, .. } | Self::SubAbility { id, .. } | Self::Innate { id, .. } => {
                Some(id)
            }
            Self::Talent { .. }
            | Self::AttributeBonus { .. }
            | Self::Placeholder { .. }
            | Self::Item { .. }
            | Self::GroundItem { .. } => None,
        }
    }

    pub(super) fn is_talent(self) -> bool {
        matches!(self, Self::Talent { .. } | Self::AttributeBonus { .. })
    }

    pub(super) fn item_id(self) -> Option<ItemId> {
        match self {
            Self::Item { id, .. } | Self::GroundItem { item: id, .. } => Some(id),
            _ => None,
        }
    }

    fn active_position(self, book: &[AbilityView]) -> Option<usize> {
        match self {
            Self::Ability { slot, id, .. }
                if book
                    .get(usize::from(slot.index()))
                    .is_some_and(|entry| entry.id == id) =>
            {
                Some(usize::from(slot.index()))
            }
            Self::Ability { id, .. } | Self::SubAbility { id, .. } => {
                book.iter().position(|entry| entry.id == id)
            }
            _ => None,
        }
    }

    pub(super) fn active_entry(self, state: &State) -> Option<&AbilityView> {
        let book = state.ability_book(self.owner())?;
        book.get(self.active_position(book)?)
    }

    pub(super) fn active_slot(self, state: &State) -> Option<AbilitySlot> {
        let position = self.active_position(state.ability_book(self.owner())?)?;
        u8::try_from(position).ok().and_then(AbilitySlot::new)
    }

    pub(super) fn order_in(self, state: &State, target: Target) -> Option<Order> {
        match self {
            Self::Ability { .. } | Self::SubAbility { .. } => Some(Order::Cast {
                slot: self.active_slot(state)?,
                target,
            }),
            Self::Item { slot, .. } if slot != crate::state::NEUTRAL_ENCHANTMENT_SLOT => {
                Some(Order::Use {
                    slot: ItemSlot::new(slot)?,
                    target,
                })
            }
            Self::Innate { .. }
            | Self::Talent { .. }
            | Self::AttributeBonus { .. }
            | Self::Placeholder { .. }
            | Self::GroundItem { .. }
            | Self::Item { .. } => None,
        }
    }

    pub(crate) fn owner(self) -> EntityId {
        match self {
            Self::Ability { unit, .. }
            | Self::SubAbility { unit, .. }
            | Self::Innate { unit, .. }
            | Self::Talent { unit, .. }
            | Self::AttributeBonus { unit }
            | Self::Placeholder { unit, .. }
            | Self::Item { unit, .. } => unit,
            Self::GroundItem { id, .. } => id,
        }
    }
}

pub(super) struct View {
    pub key: &'static str,
    pub level: u8,
    pub range: i32,
    pub castable: Option<bool>,
    pub learnable: bool,
    pub mana_cost: i32,
    pub cooldown_left: Option<u32>,
    pub charges: u8,
    pub charge_restore_left: u32,
    pub hidden: bool,
}

impl View {
    fn inactive(key: &'static str, level: u8) -> Self {
        Self {
            key,
            level,
            range: 0,
            castable: Some(false),
            learnable: false,
            mana_cost: 0,
            cooldown_left: Some(0),
            charges: 0,
            charge_restore_left: 0,
            hidden: false,
        }
    }
}

fn hero_owns_ability(state: &State, unit: EntityId, target: AbilityId) -> bool {
    let hero = state.hero(unit).and_then(dotaoss_core::hero_def);
    hero.is_some_and(|hero| hero_has_ability(hero, target))
        || state
            .ability_book(unit)
            .is_some_and(|book| book.iter().any(|entry| is_companion(entry.id, target)))
}

fn hero_has_ability(hero: &dotaoss_core::HeroDef, target: AbilityId) -> bool {
    // A talent that shares its key with an ability is the hero's talent, not an ability of it.
    let scripted = dotaoss_core::hero_data(hero.id)
        .zip(dotaoss_core::ability_def(target))
        .is_some_and(|(data, def)| {
            data.script_slots.contains(&def.key) && !data.talents.contains(&def.key)
        });
    let prefix_sub = dotaoss_core::is_linked_sub_ability(target)
        && hero
            .key
            .strip_prefix("npc_dota_hero_")
            .zip(dotaoss_core::ability_def(target))
            .is_some_and(|(short, def)| {
                def.key
                    .strip_prefix(short)
                    .is_some_and(|rest| rest.starts_with('_'))
            });
    scripted
        || prefix_sub
        || hero.abilities.contains(&target)
        || hero.abilities.iter().any(|&id| is_companion(id, target))
}

/// Kez's Katana (`0,1,2,5`) <-> Sai (`6,7,8,9`) slot-swap pairs in Dota 7.42a.
const KEZ_STANCE_SWAPS: [(usize, usize); 4] = [(0, 6), (1, 7), (2, 8), (5, 9)];

fn is_companion(id: AbilityId, target: AbilityId) -> bool {
    dotaoss_core::draft_bundle(id).contains(&target)
        || dotaoss_core::replacement_action(id) == Some(target)
}

/// Whether `identity` is an ability stolen via Rubick's Spell Steal (or a companion of one):
/// present on a unit holding Spell Steal and not part of that hero's own kit or script slots.
pub(crate) fn is_stolen(state: &State, identity: Identity) -> bool {
    let Some(id) = identity.ability_id() else {
        return false;
    };
    let owner = identity.owner();
    let Some(hero) = state.hero(owner).and_then(dotaoss_core::hero_def) else {
        return false;
    };
    if hero.innate == Some(id) || hero_has_ability(hero, id) {
        return false;
    }
    state.ability_book(owner).is_some_and(|book| {
        book.iter().any(|entry| entry.id == AbilityId::SPELL_STEAL)
            && book
                .iter()
                .any(|entry| entry.id == id || is_companion(entry.id, id))
    })
}

/// Workshop `GetHeroLevelRequiredToUpgrade()` floor for an ability at `level` with `max_level`.
/// Uses the script's ultimate flag (so non-ultimate companions like `dazzle_nothl_projection_end`
/// keep floor 1) while preserving `LEARN_SCHEDULES` (Invoker, Meepo), and returns `i32::MAX` once
/// maxed or unlearnable (`max_level == 0`).
pub(super) fn ability_required_hero_level(
    id: AbilityId,
    definition: &dotaoss_core::AbilityDef,
    row: Option<&dotaoss_core::AbilityData>,
    level: u8,
    max_level: u8,
) -> i32 {
    if level >= max_level {
        return i32::MAX;
    }
    let effective = dotaoss_core::AbilityDef {
        id,
        ultimate: row.map_or(definition.ultimate, |row| row.ultimate),
        ..*definition
    };
    let floor = dotaoss_core::level_floor(&effective, level);
    if floor == u8::MAX {
        i32::MAX
    } else {
        i32::from(floor)
    }
}

/// Workshop `CanAbilityBeUpgraded()`: in Dota 7.42a this answers hero-level/rank/learnability
/// eligibility without requiring unspent ability points or the hero being alive.
fn workshop_ability_can_upgrade(
    state: &State,
    owner: EntityId,
    id: AbilityId,
    definition: &dotaoss_core::AbilityDef,
    level: u8,
    wire_max_level: Option<u8>,
) -> bool {
    if is_stolen(state, Identity::SubAbility { unit: owner, id }) {
        return false;
    }
    let hero_level = state
        .player(owner)
        .map(|player| player.level)
        .or_else(|| state.unit(owner).map(|unit| unit.level))
        .unwrap_or(1);
    let row = dotaoss_core::ability_data(definition.key);
    let not_learnable = row.map_or_else(
        || {
            definition
                .behavior
                .has(dotaoss_core::Behavior::NOT_LEARNABLE)
        },
        |row| row.behavior.has(dotaoss_core::Behavior::NOT_LEARNABLE),
    );
    let max_level = if id == AbilityId::HUNTER_IN_THE_NIGHT {
        0
    } else {
        row.map_or_else(
            || wire_max_level.unwrap_or(definition.max_level),
            |row| row.max_level,
        )
    };
    if not_learnable || level >= max_level {
        return false;
    }
    i32::from(hero_level) >= ability_required_hero_level(id, definition, row, level, max_level)
}

pub(super) fn view(state: &State, identity: Identity) -> Option<View> {
    if let Identity::GroundItem { id, item } = identity {
        let loot = state
            .snapshot
            .as_ref()?
            .loot
            .iter()
            .find(|loot| loot.id == id && loot.item == item)?;
        return Some(View {
            charges: loot.charges.unwrap_or(0),
            ..View::inactive(dotaoss_core::item_def(item)?.key, loot.level)
        });
    }
    if !state.holds_handle(identity.owner()) {
        return None;
    }
    let unit = state.unit(identity.owner());
    let alive = !state.is_dead_hero(identity.owner()) && unit.is_some_and(|unit| unit.hp > 0);
    match identity {
        Identity::Talent { unit, slot } => talent_view(state, unit, slot, alive),
        Identity::AttributeBonus { unit } => attribute_bonus_view(state, unit, alive),
        Identity::Placeholder { unit, at } => placeholder_view(state, unit, at),
        Identity::Innate { id, .. } => innate_view(state, identity.owner(), id),
        Identity::Ability { id, .. } | Identity::SubAbility { id, .. } => {
            ability_view(state, identity, id, unit, alive)
        }
        Identity::Item { slot, id, .. } => {
            item_view(state, identity.owner(), slot, id, unit, alive)
        }
        Identity::GroundItem { .. } => unreachable!(),
    }
}

fn talent_view(state: &State, unit: EntityId, slot: TalentSlot, alive: bool) -> Option<View> {
    let player = state.player(unit)?;
    let talent = state
        .snapshot
        .as_ref()?
        .talents
        .iter()
        .find(|talent| talent.slot == player.slot)?;
    let key = if let Some(tree) = dotaoss_core::hero_def(player.hero)?.talents {
        tree.get(usize::from(slot.index()))?.key()
    } else {
        dotaoss_core::hero_talent_keys(player.hero)?
            .get(usize::from(slot.index()))
            .copied()?
    };
    Some(View {
        learnable: if state.workshop_layout {
            talent.may_learn.is_some_and(|slots| slots.has(slot))
                || (!talent.learned.has(slot)
                    && player.level >= dotaoss_core::talent_floor(slot, talent.learned))
        } else {
            alive && talent.may_learn.is_some_and(|slots| slots.has(slot))
        },
        ..View::inactive(key, u8::from(talent.learned.has(slot)))
    })
}

fn attribute_bonus_view(state: &State, unit: EntityId, alive: bool) -> Option<View> {
    let player = state.player(unit)?;
    let talent = state
        .snapshot
        .as_ref()?
        .talents
        .iter()
        .find(|talent| talent.slot == player.slot)?;
    Some(View {
        learnable: if state.workshop_layout {
            talent.may_learn_attribute_bonus == Some(true)
                || (talent.attribute_bonus < dotaoss_core::rules::ATTRIBUTE_BONUS_MAX_LEVEL
                    && player.level >= dotaoss_core::attribute_bonus_floor(talent.attribute_bonus))
        } else {
            alive && talent.may_learn_attribute_bonus == Some(true)
        },
        // Dota 7.42a (run probe5): `special_bonus_attributes` answers IsHidden() true.
        hidden: true,
        ..View::inactive(ATTRIBUTE_BONUS_KEY, talent.attribute_bonus)
    })
}

/// The script's row of the placeholder at place `at` of the hero's script.
fn placeholder_row(
    state: &State,
    unit: EntityId,
    at: u8,
) -> Option<&'static dotaoss_core::AbilityData> {
    let data = state.hero(unit).and_then(dotaoss_core::hero_data)?;
    dotaoss_core::ability_data(data.script_slots.get(usize::from(at))?)
}

fn placeholder_view(state: &State, unit: EntityId, at: u8) -> Option<View> {
    let row = placeholder_row(state, unit, at)?;
    Some(View {
        hidden: row.behavior.has(dotaoss_core::Behavior::HIDDEN),
        ..View::inactive(row.key, 0)
    })
}

/// Where the hero's script lists `key` when DotaOSS plays no ability by that name and the script gives it a row: its [`Identity::Placeholder`].
fn placeholder_at(state: &State, unit: EntityId, key: &[u8]) -> Option<u8> {
    let data = state.hero(unit).and_then(dotaoss_core::hero_data)?;
    let at = data
        .script_slots
        .iter()
        .position(|listed| listed.as_bytes() == key)?;
    let listed = data.script_slots[at];
    let played = ability_by_key(key).is_some() || data.talents.contains(&listed);
    (listed != EMPTY_SLOT_KEY && !played && dotaoss_core::ability_data(listed).is_some())
        .then(|| u8::try_from(at).ok())
        .flatten()
}

/// Whether Dota 7.42a seats the Attribute Bonus for this hero's script (see [`SCRIPT_SLOT_LIMIT`]).
fn has_attribute_bonus(state: &State, unit: EntityId) -> bool {
    !state.workshop_layout
        || state
            .hero(unit)
            .and_then(dotaoss_core::hero_data)
            .is_none_or(|data| data.script_slots.len() < SCRIPT_SLOT_LIMIT)
}

/// What the view tells of an ability `owner` holds off its bar, which it tells the unit's own side.
fn hidden_entry(state: &State, owner: EntityId, id: AbilityId) -> Option<&AbilityView> {
    state
        .unit(owner)?
        .hidden_abilities()
        .iter()
        .find(|held| held.id == id)
}

/// The level of an ability off `owner`'s bar. Where the view does not tell it, of an enemy or of a fallen hero whose body is
/// forgotten, what everyone knows stands in: a hero has its innate from the start, and a linked action follows the rank of the
/// ability it belongs to.
fn hidden_level(state: &State, owner: EntityId, definition: &dotaoss_core::AbilityDef) -> u8 {
    let id = definition.id;
    if let Some(level) = hidden_entry(state, owner, id).and_then(|held| held.level) {
        return level;
    }
    let rank = dotaoss_core::linked_rank_parent(id)
        .and_then(|parent| {
            let book = state.ability_book(owner)?;
            book.iter().find(|entry| entry.id == parent)?.level
        })
        .map_or(0, |rank| rank.min(definition.max_level));
    let from_the_start =
        definition.granted_at.is_some() || definition.innate || dotaoss_core::is_hero_innate(id);
    rank.max(u8::from(from_the_start))
}

fn innate_view(state: &State, owner: EntityId, id: AbilityId) -> Option<View> {
    let innate = state.hero(owner).and_then(dotaoss_core::hero_def)?.innate?;
    if innate != id {
        return None;
    }
    let definition = dotaoss_core::ability_def(id)?;
    let level = hidden_level(state, owner, definition);
    Some(View {
        range: dotaoss_core::ability_cast_range(id, level),
        mana_cost: dotaoss_core::ability_mana_cost(id, level),
        // Passive innates have no running cooldown. Active ones need a received entry.
        cooldown_left: hidden_entry(state, owner, id)
            .map(|held| held.cooldown_left().count())
            .or(definition.passive.then_some(0)),
        hidden: flagged_hidden(definition),
        ..View::inactive(definition.dota_key(), level)
    })
}

/// Whether the hero's script flags an ability `DOTA_ABILITY_BEHAVIOR_HIDDEN`, which Dota 7.42a answers `IsHidden()` true for (round-5
/// run probes 8 and 14: Keen Scope, Wrath of God and Tailwind, but not Death Charge, Retribution or Blur).
/// A kit row may drop the flag from its behavior, so the script's own row is read; the host's own `hidden` is no answer of Dota's.
fn flagged_hidden(definition: &dotaoss_core::AbilityDef) -> bool {
    dotaoss_core::ability_data(definition.key).map_or(definition.hidden, |data| {
        data.behavior.has(dotaoss_core::Behavior::HIDDEN)
    })
}

/// Whether `definition` is a grant of the Shard or the Scepter that the hero does not have in effect, which Dota 7.42a answers
/// `IsHidden()` true for (round-5 run probe8: Concussive Grenade, Gale Force, Ice Spire, Flame Cloak, Fan of Knives).
fn grant_missing(state: &State, owner: EntityId, definition: &dotaoss_core::AbilityDef) -> bool {
    if !(definition.granted_by_shard || definition.granted_by_scepter) {
        return false;
    }
    let upgrades = owner_context(state, owner);
    !((definition.granted_by_shard && upgrades.shard)
        || (definition.granted_by_scepter && upgrades.scepter))
}

fn cooldown_observed(
    state: &State,
    owner: EntityId,
    unit: Option<&dotaoss_proto::UnitView>,
) -> bool {
    unit.map(|unit| unit.team)
        .or_else(|| state.player(owner).map(|player| player.team))
        == Some(state.team)
}

fn ability_view(
    state: &State,
    identity: Identity,
    id: AbilityId,
    unit: Option<&dotaoss_proto::UnitView>,
    alive: bool,
) -> Option<View> {
    let owner = identity.owner();
    let definition = dotaoss_core::ability_def(id)?;
    let book = state.ability_book(owner)?;
    let observed = cooldown_observed(state, owner, unit);
    let ability_is_visible = |ab_id: AbilityId| {
        let has_scepter = unit.is_some_and(|u| u.upgrades.scepter)
            || state
                .player(owner)
                .is_some_and(|player| player.scepter_active == Some(true));
        dotaoss_core::ability_visible(ab_id, has_scepter, |effect| {
            unit.is_some_and(|u| u.effects.iter().any(|ef| ef.id == effect))
        })
    };
    if let Some((at, ability)) = identity
        .active_position(book)
        .and_then(|at| book.get(at).map(|ab| (at, ab)))
    {
        let level = ability.level.unwrap_or(0);
        let learnable = if state.workshop_layout {
            workshop_ability_can_upgrade(
                state,
                owner,
                id,
                definition,
                level,
                Some(ability.max_level),
            )
        } else {
            alive && ability.learnable() == Some(true)
        };
        let shown = unit.map_or_else(
            || ability_is_visible(ability.id),
            |u| dotaoss_core::unit_ability_visible(u, at),
        );
        return Some(View {
            key: definition.dota_key(),
            level,
            range: ability.range().unwrap_or(0),
            castable: observed.then(|| {
                alive
                    && unit.is_some_and(|unit| {
                        fully_castable(dotaoss_core::admission::ability_readiness(unit, ability))
                    })
            }),
            learnable,
            mana_cost: ability.mana_cost().unwrap_or(0),
            cooldown_left: observed.then_some(ability.cooldown_left().count()),
            charges: ability.charges(),
            charge_restore_left: ability.charge_restore_left().count(),
            hidden: !shown,
        });
    }
    if !hero_owns_ability(state, owner, id) {
        return None;
    }
    let held = hidden_entry(state, owner, id);
    let level = hidden_level(state, owner, definition);
    let learnable = state.workshop_layout
        && workshop_ability_can_upgrade(state, owner, id, definition, level, None);
    // Dota 7.42a (round-5 run probe14) hides what the script flags, a grant the hero lacks and the ability its action has swapped
    // out (Icarus Dive while Stop sits in its place, Katana while Sai sits in its place), and keeps visible the abilities the host
    // merely leaves out of its book (Troll Warlord's melee Whirling Axes, Morphling's Attribute Shift Strength); of the commands no
    // point learns, Visage's stone form is hidden while the familiars are not there.
    let script_hidden = dotaoss_core::ability_data(definition.key).is_some_and(|row| {
        row.behavior.has(dotaoss_core::Behavior::HIDDEN)
            || row.behavior.has(dotaoss_core::Behavior::NOT_LEARNABLE)
    });
    let swapped_out = book.iter().any(|entry| {
        entry.id != id
            && ability_is_visible(entry.id)
            && (dotaoss_core::learn_group(entry.id) == id
                || dotaoss_core::replacement_action(id) == Some(entry.id))
    });
    let base_mana = dotaoss_core::ability_mana_cost(id, level.max(1));
    let mana_cost = if base_mana > 0 {
        base_mana
    } else {
        let context = owner_context(state, owner);
        dotaoss_bot_sdk::ability_exact_value_with(id, level.max(1), "AbilityManaCost", &context)
            .map_or(0, |dec| dec.0 / 1000)
    };
    Some(View {
        range: dotaoss_core::ability_cast_range(id, level),
        mana_cost,
        castable: observed.then_some(false),
        learnable,
        cooldown_left: observed.then(|| held.map_or(0, |held| held.cooldown_left().count())),
        charges: held.map_or(0, |held| held.charges()),
        charge_restore_left: held.map_or(0, |held| held.charge_restore_left().count()),
        hidden: script_hidden || swapped_out || grant_missing(state, owner, definition),
        ..View::inactive(definition.dota_key(), level)
    })
}

fn item_view(
    state: &State,
    owner: EntityId,
    slot: u8,
    id: ItemId,
    unit: Option<&dotaoss_proto::UnitView>,
    alive: bool,
) -> Option<View> {
    let item = state.item(owner, slot).filter(|item| item.id == id)?;
    // Cooldowns are withheld by carrier side, not by the item's original buyer.
    let observed = cooldown_observed(state, owner, unit);
    let def = dotaoss_core::item_def(id)?;
    Some(View {
        key: def.key,
        level: item.level,
        range: item.range().unwrap_or(def.cast_range),
        castable: observed.then(|| {
            alive
                && ItemSlot::new(slot).is_some_and(|slot| {
                    unit.is_some_and(|unit| {
                        fully_castable(dotaoss_core::admission::item_readiness(unit, slot, &item))
                    })
                })
        }),
        learnable: false,
        mana_cost: item.mana_cost(),
        cooldown_left: observed.then_some(item.cooldown_left().count()),
        charges: item.charges.unwrap_or(0),
        charge_restore_left: 0,
        hidden: false,
    })
}

pub(crate) fn valid(state: &State, identity: Identity) -> bool {
    view(state, identity).is_some()
}

pub(super) fn identity(state: &State, value: Value) -> Option<Identity> {
    state
        .abilities
        .value(value)
        .or_else(|| state.ability_identities.value(value))
}

/// Resolves an ability/item handle that must be live and satisfy `owned`.
/// In Workshop mode, a stale handle that still satisfies `owned` returns `Ok(None)`;
/// wrong-owner handles raise `wrong_owner` when valid or `"stale ability handle"` when stale.
pub(super) fn resolve_owned_handle(
    state: &State,
    vm: &mut Vm,
    value: Value,
    missing: impl FnOnce(&mut Vm) -> LuaError,
    owned: impl FnOnce(Identity) -> bool,
    wrong_owner: &str,
) -> Result<Option<Identity>, LuaError> {
    let identity = identity(state, value).ok_or_else(|| missing(vm))?;
    let is_owned = owned(identity);
    if !valid(state, identity) {
        if state.workshop_layout && is_owned {
            return Ok(None);
        }
        return Err(vm.error("stale ability handle"));
    }
    if !is_owned {
        return Err(vm.error(wrong_owner));
    }
    Ok(Some(identity))
}

pub(super) fn handle(
    vm: &mut Vm,
    state: &mut State,
    identity: Option<Identity>,
) -> Result<Value, LuaError> {
    let _timer = crate::statistics::HandleTimer::new(&state.statistics);
    let Some(identity) = identity else {
        return Ok(Value::Nil);
    };
    vm.charge_fuel(crate::state::HANDLE_FUEL)?;
    if let Some(table) = state.abilities.table(identity) {
        return Ok(Value::Table(table));
    }
    const LIMIT_ERROR: &str = "ability handle limit exceeded";
    if state.abilities.len() >= crate::state::MAX_HANDLES {
        return Err(vm.error(LIMIT_ERROR));
    }
    crate::handles::recover_handle(
        vm,
        &mut state.abilities,
        &mut state.ability_identities,
        identity,
        true,
        LIMIT_ERROR,
        state
            .ability_index
            .unwrap_or_else(|| state.ability_methods.map_or(Value::Nil, Value::Table)),
    )
}

pub(crate) fn install_workshop_index(lua: &mut Lua, state: &Shared) -> Result<(), BindingError> {
    let methods = state
        .borrow()
        .ability_methods
        .expect("requirements registered");
    let compiler = lua.load(
        "ability_index",
        include_bytes!("../../runtime/ability_index.lua"),
    )?;
    let index = lua.call(compiler, &[Value::Table(methods)])?[0];
    lua.pin(index)?;
    state.borrow_mut().ability_index = Some(index);
    Ok(())
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    let methods = lua.vm().new_table()?;
    lua.pin(Value::Table(methods))?;
    context.state.borrow_mut().ability_methods = Some(methods);
    lua.set_global("CDOTABaseAbility_BotScript", Value::Table(methods))?;
    register_named_abilities(
        lua,
        context,
        &[
            "IsNull",
            "GetName",
            "GetLevel",
            "GetCastRange",
            "IsFullyCastable",
            "CanAbilityBeUpgraded",
            "GetSpecialValueInt",
            "GetAbilityDamage",
            "GetManaCost",
            "GetCooldownTimeRemaining",
            "IsCooldownReady",
            "GetCurrentCharges",
            "GetChargeRestoreTimeRemaining",
            "IsTrained",
            "IsTalent",
            "IsUltimate",
        ],
        read_ability,
    )?;
    register_named_units(
        lua,
        context,
        &[
            "GetAbilityByName",
            "GetAbilityInSlot",
            "GetItemInSlot",
            "GetCurrentActiveAbility",
        ],
        lookup_unit_ability,
    )?;
    register_units(
        lua,
        context,
        &[
            ("ActionImmediate_LevelAbility", level_ability),
            ("Action_LevelAbility", level_ability),
        ],
    )?;
    metadata::install(lua, context)
}

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    metadata::install_workshop_extensions(lua, context)
}

fn read_ability(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    if matches!(name, "IsTrained" | "IsTalent" | "IsUltimate") {
        vm.charge_fuel(super::CALL_FUEL)?;
    }
    vm.charge_fuel(crate::state::HANDLE_FUEL)?;
    let identity =
        identity(&state, vm.arg(args, 0)).ok_or_else(|| vm.error("ability handle expected"))?;
    if matches!(
        name,
        "GetLevel"
            | "GetCastRange"
            | "GetManaCost"
            | "IsTrained"
            | "GetSpecialValueInt"
            | "GetAbilityDamage"
    ) && state.holds_handle(identity.owner())
        && identity
            .active_entry(&state)
            .is_some_and(|ability| ability.level.is_none())
    {
        return vm.results(&[Value::Nil]);
    }
    if matches!(name, "GetSpecialValueInt" | "GetAbilityDamage") {
        return read_statistic(vm, args, &state, identity, name == "GetAbilityDamage");
    }
    let view = view(&state, identity);
    if state.workshop_layout
        && view.is_some()
        && matches!(
            name,
            "GetCooldownTimeRemaining" | "IsCooldownReady" | "IsFullyCastable"
        )
        && !cooldown_observed(&state, identity.owner(), state.unit(identity.owner()))
        && !matches!(identity, Identity::GroundItem { .. })
    {
        // Dota gives enemy cooldown queries sentinels and answers castability separately.
        let value = match name {
            "GetCooldownTimeRemaining" => Value::Number(-1.0),
            "IsFullyCastable" => Value::Boolean(enemy_castable(&state, identity)),
            _ => Value::Boolean(false),
        };
        return vm.results(&[value]);
    }
    let value = match name {
        "IsTrained"
        | "IsTalent"
        | "IsUltimate"
        | "GetManaCost"
        | "GetCooldownTimeRemaining"
        | "IsCooldownReady"
        | "GetCurrentCharges"
        | "GetChargeRestoreTimeRemaining" => read_observed(vm, &state, identity, view, name)?,
        "IsNull" => Value::Boolean(view.is_none()),
        "GetName" => vm.new_string(view.as_ref().map_or("", |view| view.key).as_bytes())?,
        "GetLevel" => Value::Number(view.as_ref().map_or(0.0, |view| f64::from(view.level))),
        "GetCastRange" => Value::Number(view.as_ref().map_or(0.0, |view| {
            f64::from(if state.workshop_layout && identity.item_id().is_none() {
                workshop_cast_range(&state, identity, view)
            } else {
                view.range
            })
        })),
        "IsFullyCastable" => Value::Boolean(match view {
            Some(view) => view
                .castable
                .ok_or_else(|| vm.error("cooldown is not observed"))?,
            None => false,
        }),
        "CanAbilityBeUpgraded" => Value::Boolean(view.is_some_and(|view| view.learnable)),
        _ => unreachable!("registered ability read"),
    };
    vm.results(&[value])
}

fn enemy_castable(state: &State, identity: Identity) -> bool {
    let Some(unit) = state
        .visible_unit(identity.owner())
        .map(|known| &known.unit)
    else {
        return false;
    };
    let Some(snapshot) = &state.snapshot else {
        return false;
    };
    let Ok(index) = snapshot
        .workshop_castability
        .binary_search_by_key(&unit.id, |&(id, _)| id)
    else {
        return false;
    };
    let (_, ready) = snapshot.workshop_castability[index];
    match identity {
        Identity::Item { slot, .. } => ItemSlot::new(slot).is_some_and(|slot| ready.item(slot)),
        _ => identity
            .active_position(&unit.abilities)
            .is_some_and(|position| {
                u8::try_from(position)
                    .ok()
                    .and_then(AbilitySlot::new)
                    .is_some_and(|slot| ready.ability(slot))
            }),
    }
}

fn read_statistic(
    vm: &mut Vm,
    args: Args,
    state: &State,
    identity: Identity,
    damage: bool,
) -> Result<usize, LuaError> {
    let key = if damage {
        None
    } else {
        Some(string_id(vm, args, 1)?)
    };
    vm.charge_fuel(super::CALL_FUEL)?;
    if let Some(snapshot) = &state.snapshot {
        let players = snapshot.players.len() as u64;
        let unit_search = u64::from(snapshot.units.len().max(1).ilog2()) + 1;
        vm.charge_fuel(match identity {
            Identity::GroundItem { .. } => snapshot.loot.len() as u64,
            Identity::Talent { .. }
            | Identity::AttributeBonus { .. }
            | Identity::Placeholder { .. } => {
                2 * players + unit_search + snapshot.talents.len() as u64
            }
            _ => 6 * players + 6 * unit_search,
        })?;
    }
    let metadata = if let Some(id) = identity.ability_id() {
        if matches!(
            identity,
            Identity::Ability { .. } | Identity::SubAbility { .. }
        ) {
            let owner = identity.owner();
            let book = state.ability_book(owner).unwrap_or_default();
            let hero = state.hero(owner).and_then(dotaoss_core::hero_def);
            vm.charge_fuel(
                3 * book.len() as u64 + hero.map_or(0, |hero| 2 * hero.abilities.len()) as u64,
            )?;
        }
        dotaoss_core::ability_def(id).and_then(|def| dotaoss_core::ability_data(def.key))
    } else if let Some(id) = identity.item_id() {
        vm.charge_fuel(dotaoss_core::item_def(id).map_or(0, |item| item.values.len()) as u64)?;
        None
    } else {
        None
    };
    if let Some(data) = metadata {
        let scans = statistic_scan_passes(key.map(|key| string_bytes(vm, key)));
        vm.charge_fuel(scans * data.values.len() as u64)?;
        if !damage {
            let bonuses = data
                .values
                .iter()
                .map(|value| value.bonuses.len())
                .max()
                .unwrap_or(0);
            vm.charge_fuel(bonuses as u64)?;
        }
    }
    let level = view(state, identity).map_or(0, |view| view.level);
    let value = if state.workshop_layout && level == 0 && identity.item_id().is_none() {
        0
    } else {
        key.map_or_else(
            || ability_damage(state, identity, level),
            |key| {
                let context = owner_context(state, identity.owner());
                if state.workshop_layout {
                    special_exact(identity, level, string_bytes(vm, key), &context) / 1000
                } else {
                    special(identity, level, string_bytes(vm, key), &context) / 1000
                }
            },
        )
    };
    vm.results(&[Value::Number(f64::from(value))])
}

fn statistic_scan_passes(key: Option<&[u8]>) -> u64 {
    // The shared reader can try a series of fallback names after a miss.
    match key {
        None => 7,
        Some(b"damage" | b"hook_damage" | b"requiem_damage") => 9,
        Some(b"duration") => 7,
        Some(b"radius") => 6,
        Some(b"range" | b"damage_per_second") => 4,
        Some(_) => 3,
    }
}

fn read_observed(
    vm: &mut Vm,
    state: &State,
    identity: Identity,
    view: Option<View>,
    name: &str,
) -> Result<Value, LuaError> {
    let Some(view) = view else {
        if !state.workshop_layout {
            return Err(vm.error("ability is no longer known"));
        }
        return Ok(match name {
            "IsTalent" => Value::Boolean(identity.is_talent()),
            "IsTrained" | "IsUltimate" | "IsCooldownReady" => Value::Boolean(false),
            _ => Value::Number(0.0),
        });
    };
    Ok(match name {
        "IsTrained" => Value::Boolean(view.level > 0),
        "IsTalent" => Value::Boolean(identity.is_talent()),
        "IsUltimate" => Value::Boolean(
            identity
                .ability_id()
                .and_then(dotaoss_core::ability_def)
                .is_some_and(|definition| {
                    if state.workshop_layout {
                        dotaoss_core::ability_data(definition.key)
                            .map_or(definition.ultimate, |row| row.ultimate)
                    } else {
                        definition.ultimate
                    }
                }),
        ),
        "GetManaCost" => Value::Number(f64::from(if state.workshop_layout {
            workshop_mana_cost(state, identity, &view)
        } else {
            view.mana_cost
        })),
        "GetCurrentCharges" => Value::Number(f64::from(view.charges)),
        "GetChargeRestoreTimeRemaining" => Value::Number(seconds(view.charge_restore_left)),
        _ => {
            let cooldown = view
                .cooldown_left
                .ok_or_else(|| vm.error("cooldown is not observed"))?;
            if name == "IsCooldownReady" {
                Value::Boolean(cooldown == 0)
            } else {
                Value::Number(seconds(cooldown))
            }
        }
    })
}

fn in_slot(
    vm: &mut Vm,
    state: &State,
    unit: EntityId,
    index: i32,
) -> Result<Option<Identity>, LuaError> {
    let Some(book) = state.ability_book(unit) else {
        return Ok(None);
    };
    // Every body of a hero follows its script: an illusion or a double as the hero itself.
    if state.workshop_layout && state.hero(unit).is_some() {
        vm.charge_fuel(4 * book.len() as u64)?;
        return workshop_slot(vm, state, unit, book, index);
    }
    let held = book.get(index as usize);
    Ok(held
        .filter(|ability| ability.id != AbilityId::EMPTY)
        .and_then(|ability| {
            Some(Identity::Ability {
                unit,
                slot: u8::try_from(index).ok().and_then(AbilitySlot::new)?,
                id: ability.id,
            })
        }))
}

/// A Workshop hero's `GetAbilityInSlot` as Dota 7.42a answers it (round-5 run probe8, ten heroes): the slots follow the hero's
/// own script (`HeroData::script_slots`), an empty `generic_hidden` slot keeping its place and answering nil, the talents standing
/// where the script lists them. The Attribute Bonus, which no script lists, takes the slot after the last one, and the abilities
/// the host's book holds beyond the script's follow it.
/// Dynamic slot swaps on live HUD books (Kez Katana<->Sai, Invoker invoked slots 3..4,
/// Rubick stolen spell slots 3..4). Returns `Some(identity)` when `index` is dynamically
/// remapped from the static `script` table.
fn dynamic_workshop_slot(
    vm: &mut Vm,
    state: &State,
    unit: EntityId,
    book: &[AbilityView],
    script: &[&'static str],
    index: usize,
) -> Result<Option<Identity>, LuaError> {
    if book.iter().any(|e| e.id == AbilityId::SWITCH_DISCIPLINE)
        && book.first().is_some_and(|e| e.id == AbilityId::FALCON_RUSH)
        && let Some(swapped) = KEZ_STANCE_SWAPS
            .iter()
            .find_map(|&(a, b)| (index == a).then_some(b).or((index == b).then_some(a)))
        && let Some(&key) = script.get(swapped)
    {
        return lookup_ability(vm, state, unit, AbilityKey::Bytes(key.as_bytes()));
    }
    if book.iter().any(|e| e.id == AbilityId::INVOKE) && book.len() >= 6 {
        let inv0 = (book[3].id != AbilityId::EMPTY).then_some(book[3].id);
        let inv1 = (book[4].id != AbilityId::EMPTY).then_some(book[4].id);
        if index == 3
            && let Some(id) = inv0
        {
            return Ok(Some(Identity::Ability {
                unit,
                slot: AbilitySlot::of::<3>(),
                id,
            }));
        }
        if index == 4 {
            if let Some(id) = inv1 {
                return Ok(Some(Identity::Ability {
                    unit,
                    slot: AbilitySlot::of::<4>(),
                    id,
                }));
            }
            if inv0.is_some()
                && let Some(&key) = script.get(3)
            {
                return lookup_ability(vm, state, unit, AbilityKey::Bytes(key.as_bytes()));
            }
        }
        if index >= 6
            && let Some(&slot_key) = script.get(index)
        {
            let matches_id = |id: Option<AbilityId>| {
                id.and_then(dotaoss_core::ability_def)
                    .is_some_and(|def| def.key == slot_key)
            };
            if matches_id(inv0) {
                let displaced = if inv1.is_some() { 3 } else { 4 };
                if let Some(&key) = script.get(displaced) {
                    return lookup_ability(vm, state, unit, AbilityKey::Bytes(key.as_bytes()));
                }
            } else if matches_id(inv1)
                && let Some(&key) = script.get(4)
            {
                return lookup_ability(vm, state, unit, AbilityKey::Bytes(key.as_bytes()));
            }
        }
    }
    if matches!(index, 3 | 4)
        && book.iter().any(|e| e.id == AbilityId::SPELL_STEAL)
        && let Some(entry) = book.get(index)
        && entry.id != AbilityId::EMPTY
        && let Some(slot) = AbilitySlot::new(index as u8)
    {
        let candidate = Identity::Ability {
            unit,
            slot,
            id: entry.id,
        };
        if is_stolen(state, candidate) {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

fn workshop_slot(
    vm: &mut Vm,
    state: &State,
    unit: EntityId,
    book: &[AbilityView],
    index: i32,
) -> Result<Option<Identity>, LuaError> {
    let (Ok(index), Some(data)) = (
        usize::try_from(index),
        state.hero(unit).and_then(dotaoss_core::hero_data),
    ) else {
        return Ok(None);
    };
    let script = data.script_slots;
    if let Some(dynamic) = dynamic_workshop_slot(vm, state, unit, book, script, index)? {
        return Ok(Some(dynamic)
            .filter(|&found| matches!(found, Identity::Ability { .. }) || valid(state, found)));
    }
    let has_spell_steal = book.iter().any(|entry| entry.id == AbilityId::SPELL_STEAL);
    let found = match index.cmp(&script.len()) {
        Ordering::Less if script[index] == EMPTY_SLOT_KEY => None,
        Ordering::Less => {
            let key = script[index];
            lookup_ability(vm, state, unit, AbilityKey::Bytes(key.as_bytes()))?
        }
        Ordering::Equal if has_attribute_bonus(state, unit) => {
            Some(Identity::AttributeBonus { unit })
        }
        Ordering::Equal | Ordering::Greater => {
            vm.charge_fuel((book.len() * script.len()) as u64)?;
            // A kit ability its script never names is the host's own variant (Visage's stone form of the cloak), which Dota
            // has no slot for; only what a script adds while the match runs (a stolen spell not already seated in slots 3..4)
            // sits after the Attribute Bonus.
            let kit = state.hero(unit).and_then(dotaoss_core::hero_def);
            let unlisted = |(slot, entry): &(usize, &AbilityView)| {
                let seated_stolen = has_spell_steal
                    && matches!(*slot, 3 | 4)
                    && entry.id != AbilityId::EMPTY
                    && AbilitySlot::new(*slot as u8).is_some_and(|slot| {
                        is_stolen(
                            state,
                            Identity::Ability {
                                unit,
                                slot,
                                id: entry.id,
                            },
                        )
                    });
                !seated_stolen
                    && dotaoss_core::ability_def(entry.id)
                        .is_some_and(|def| !script.contains(&def.key))
                    && !kit.is_some_and(|kit| kit.abilities.contains(&entry.id))
            };
            book.iter()
                .enumerate()
                .filter(unlisted)
                .nth(index - script.len() - usize::from(has_attribute_bonus(state, unit)))
                .and_then(|(slot, entry)| {
                    Some(Identity::Ability {
                        unit,
                        slot: u8::try_from(slot).ok().and_then(AbilitySlot::new)?,
                        id: entry.id,
                    })
                })
        }
    };
    // A talent, innate or hidden grant the hero lacks is no ability; the abilities of its book are as the book has them.
    Ok(found.filter(|&found| matches!(found, Identity::Ability { .. }) || valid(state, found)))
}

fn lookup_unit_ability(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    if name == "GetCurrentActiveAbility" {
        let value = current_active(vm, &mut state, id)?;
        return vm.results(&[value]);
    }
    let identity = match name {
        // Dota answers nil for no name at all, as for a name it does not know.
        "GetAbilityByName" if state.workshop_layout && vm.arg(args, 1) == Value::Nil => None,
        "GetAbilityByName" => lookup_ability_arg(vm, args, &state, id)?,
        "GetAbilityInSlot" => {
            let index = super::globals::bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?;
            vm.charge_fuel(
                8 + state
                    .snapshot
                    .as_ref()
                    .map_or(0, |view| view.players.len() + view.units.len())
                    as u64,
            )?;
            in_slot(vm, &state, id, index)?
        }
        _ => {
            let index = integer(vm, args, 1)?;
            u8::try_from(index).ok().and_then(|index| {
                state.item(id, index).map(|item| Identity::Item {
                    unit: id,
                    slot: index,
                    id: item.id,
                })
            })
        }
    };
    let value = handle(vm, &mut state, identity)?;
    vm.results(&[value])
}

fn current_active(vm: &mut Vm, state: &mut State, id: EntityId) -> Result<Value, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    if state.is_dead_hero(id) {
        return Ok(Value::Nil);
    }
    if !state.askable(id) {
        return state.or_stale_unit(vm, state.tracked(id).then_some(Value::Nil), Value::Nil);
    }
    let Some(unit) = state.visible_unit(id).map(|known| &known.unit) else {
        return Ok(Value::Nil);
    };
    // Dota answers nil for an active ability it cannot name; a strict embedding raises.
    let workshop = state.workshop_layout;
    let unresolved = |vm: &mut Vm| {
        if workshop {
            Ok(Value::Nil)
        } else {
            Err(vm.error("active ability is not observed"))
        }
    };
    if let Some(slot) = unit.active_item() {
        let Some(item) = state.item(id, slot.index()) else {
            return unresolved(vm);
        };
        return handle(
            vm,
            state,
            Some(Identity::Item {
                unit: id,
                slot: slot.index(),
                id: item.id,
            }),
        );
    }
    let ability = match unit.action {
        Some(action)
            if matches!(
                action.phase,
                dotaoss_proto::ActionPhase::CastPoint | dotaoss_proto::ActionPhase::Channel
            ) =>
        {
            match action.inflictor {
                Some(dotaoss_proto::Inflictor::Ability(id)) => id,
                None if unit.own.is_none() => return Ok(Value::Nil),
                _ => return unresolved(vm),
            }
        }
        _ => return Ok(Value::Nil),
    };
    let book = state.ability_book(id).unwrap_or_default();
    vm.charge_fuel(book.len() as u64 + 1)?;
    let identity = book
        .iter()
        .position(|entry| entry.id == ability)
        .and_then(|slot| u8::try_from(slot).ok().and_then(AbilitySlot::new))
        .map(|slot| Identity::Ability {
            unit: id,
            slot,
            id: ability,
        })
        .or_else(|| {
            state
                .hero(id)
                .and_then(dotaoss_core::hero_def)
                .and_then(|hero| hero.innate)
                .filter(|&innate| innate == ability)
                .map(|id| Identity::Innate { unit: unit.id, id })
        });
    let Some(identity) = identity else {
        return unresolved(vm);
    };
    handle(vm, state, Some(identity))
}

#[derive(Clone, Copy)]
pub(super) enum AbilityKey<'a> {
    Bytes(&'a [u8]),
    Str(crate::engine::StrId),
}

impl<'a> AbilityKey<'a> {
    fn as_bytes<'b>(self, vm: &'b Vm) -> &'b [u8]
    where
        'a: 'b,
    {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Str(id) => string_bytes(vm, id),
        }
    }
}

fn lookup_ability_arg(
    vm: &mut Vm,
    args: Args,
    state: &State,
    id: EntityId,
) -> Result<Option<Identity>, LuaError> {
    let key = string_id(vm, args, 1)?;
    lookup_ability(vm, state, id, AbilityKey::Str(key))
}

pub(super) fn lookup_ability(
    vm: &mut Vm,
    state: &State,
    id: EntityId,
    key: AbilityKey<'_>,
) -> Result<Option<Identity>, LuaError> {
    let Some(snapshot) = &state.snapshot else {
        return Ok(None);
    };
    let unit_search = u64::from(snapshot.units.len().max(1).ilog2()) + 1;
    let owner_search = snapshot.players.len() as u64 + unit_search;
    vm.charge_fuel(owner_search)?;
    let book = state.ability_book(id).unwrap_or_default();
    vm.charge_fuel(book.len() as u64)?;
    let matches = |id, name: &[u8]| {
        dotaoss_core::ability_def(id)
            .is_some_and(|definition| definition.dota_key().as_bytes() == name)
    };
    let name = key.as_bytes(vm);
    if let Some((slot, ability)) = book
        .iter()
        .enumerate()
        .find(|(_, ability)| matches(ability.id, name))
    {
        return Ok(u8::try_from(slot)
            .ok()
            .and_then(AbilitySlot::new)
            .map(|slot| Identity::Ability {
                unit: id,
                slot,
                id: ability.id,
            }));
    }
    vm.charge_fuel(owner_search)?;
    let Some(hero) = state.hero(id).and_then(dotaoss_core::hero_def) else {
        return Ok(None);
    };
    if let Some(innate) = hero
        .innate
        .filter(|&innate| matches(innate, key.as_bytes(vm)))
    {
        return Ok(Some(Identity::Innate {
            unit: id,
            id: innate,
        }));
    }
    vm.charge_fuel(ABILITY_LOOKUP_FUEL)?;
    if let Some(sub) = ability_by_key(key.as_bytes(vm)) {
        vm.charge_fuel((2 * hero.abilities.len() + book.len()) as u64)?;
        if hero_has_ability(hero, sub) || book.iter().any(|entry| is_companion(entry.id, sub)) {
            return Ok(Some(Identity::SubAbility { unit: id, id: sub }));
        }
    }
    if state.workshop_layout {
        let listed = state.hero(id).and_then(dotaoss_core::hero_data);
        vm.charge_fuel(listed.map_or(0, |data| data.script_slots.len()) as u64)?;
        if let Some(at) = placeholder_at(state, id, key.as_bytes(vm)) {
            return Ok(Some(Identity::Placeholder { unit: id, at }));
        }
    }
    vm.charge_fuel(snapshot.players.len() as u64)?;
    let Some(player) = state.player(id) else {
        return Ok(None);
    };
    vm.charge_fuel(snapshot.talents.len() as u64)?;
    if !snapshot
        .talents
        .iter()
        .any(|talent| talent.slot == player.slot)
    {
        return Ok(None);
    }
    let keys = hero.talents.map_or(8, |tree| tree.len());
    vm.charge_fuel(keys as u64)?;
    if key.as_bytes(vm) == ATTRIBUTE_BONUS_KEY.as_bytes() {
        return Ok(has_attribute_bonus(state, id).then_some(Identity::AttributeBonus { unit: id }));
    }
    Ok(lookup_talent(hero, player.hero, id, key.as_bytes(vm)))
}

fn lookup_talent(
    hero: &dotaoss_core::HeroDef,
    hero_id: dotaoss_proto::HeroId,
    id: EntityId,
    key: &[u8],
) -> Option<Identity> {
    let slot = if let Some(tree) = hero.talents {
        tree.iter()
            .position(|talent| talent.key().as_bytes() == key)?
    } else {
        dotaoss_core::hero_talent_keys(hero_id)?
            .iter()
            .position(|talent_key| talent_key.as_bytes() == key)?
    };
    Some(Identity::Talent {
        unit: id,
        slot: u8::try_from(slot).ok().and_then(TalentSlot::new)?,
    })
}

fn level_ability(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    vm.charge_fuel(state.snapshot.as_ref().map_or(0, |view| view.players.len()) as u64)?;
    state.require_own(vm, id)?;
    // Dota levels nothing for the null ability.
    if state.workshop_layout && vm.arg(args, 1) == Value::Nil {
        return Ok(0);
    }
    let order = match lookup_ability_arg(vm, args, &state, id)? {
        Some(Identity::Ability {
            slot, id: ab_id, ..
        }) => {
            let group = dotaoss_core::learn_group(ab_id);
            let mapped = (group != ab_id)
                .then(|| state.ability_book(id))
                .flatten()
                .filter(|book| {
                    book.get(usize::from(slot.index()))
                        .is_some_and(|entry| entry.learnable() != Some(true))
                })
                .and_then(|book| {
                    book.iter()
                        .position(|entry| entry.id == group && entry.learnable() == Some(true))
                        .and_then(|at| u8::try_from(at).ok().and_then(AbilitySlot::new))
                })
                .unwrap_or(slot);
            Some(Order::Learn { slot: mapped })
        }
        Some(Identity::SubAbility { id: sub_id, .. }) => {
            let group = dotaoss_core::learn_group(sub_id);
            let script_visible = dotaoss_core::ability_def(sub_id)
                .and_then(|def| dotaoss_core::ability_data(def.key))
                .is_some_and(|row| !row.behavior.has(dotaoss_core::Behavior::HIDDEN));
            state.ability_book(id).and_then(|book| {
                book.iter()
                    .position(|entry| {
                        entry.learnable() == Some(true)
                            && (entry.id == group
                                || dotaoss_core::draft_bundle(entry.id).contains(&sub_id))
                            && (script_visible
                                || !dotaoss_core::companion_actions(entry.id).contains(&sub_id))
                    })
                    .and_then(|slot| u8::try_from(slot).ok().and_then(AbilitySlot::new))
                    .map(|slot| Order::Learn { slot })
            })
        }
        Some(Identity::Talent { slot, .. }) => {
            let blocked = state.workshop_layout
                && state
                    .snapshot
                    .as_ref()
                    .zip(state.player(id))
                    .and_then(|(snapshot, player)| {
                        let row = snapshot
                            .talents
                            .iter()
                            .find(|talent| talent.slot == player.slot)?;
                        Some(
                            row.learned.has(slot)
                                || player.level < dotaoss_core::talent_floor(slot, row.learned)
                                || row.may_learn.is_some_and(|open| !open.has(slot)),
                        )
                    })
                    .unwrap_or(false);
            (!blocked).then_some(Order::LearnTalent { talent: slot })
        }
        Some(Identity::AttributeBonus { .. }) => Some(Order::LearnAttributeBonus),
        _ => None,
    };
    if let Some(order) = order {
        state.order(vm, dotaoss_client_sdk::IssuedOrder::hero(order))?;
    }
    Ok(0)
}

/// Dota 7.42a Workshop `GetCastRange()`: reads the ability's script `AbilityCastRange` (plus
/// dynamic cast-range bonuses from items/talents) and handles Dota C++ attack-range and
/// special-value overrides, returning `0` for unlearned abilities without attack-range floors.
fn workshop_cast_range(state: &State, identity: Identity, view: &View) -> i32 {
    let Some(id) = identity.ability_id() else {
        return 0;
    };
    let Some(def) = dotaoss_core::ability_def(id) else {
        return 0;
    };
    let context = owner_context(state, identity.owner());
    let attack_range = state
        .unit(identity.owner())
        .map(|u| u.attack_range.to_int())
        .or_else(|| {
            state
                .hero(identity.owner())
                .and_then(dotaoss_core::hero_def)
                .map(|hero| hero.unit.attack_range)
        })
        .unwrap_or(0);
    let sp = |key: &[u8]| special(identity, view.level, key, &context) / 1000;
    match def.key {
        "ancient_apparition_chilling_touch" | "omniknight_hammer_of_purity" => {
            return attack_range
                + if view.level > 0 {
                    sp(b"attack_range_bonus")
                } else {
                    0
                };
        }
        "slark_saltwater_shiv" => {
            return attack_range
                + if view.level > 0 {
                    sp(b"melee_range_buffer")
                } else {
                    0
                };
        }
        "earth_spirit_boulder_smash" => {
            let base = special(identity, view.level.max(1), b"rock_distance", &context) / 1000;
            return base
                + if view.level > 0 {
                    sp(b"remnant_smash_radius_tooltip")
                } else {
                    0
                };
        }
        "tusk_walrus_punch" | "undying_bite" | "windrunner_focusfire" if view.level == 0 => {
            return attack_range;
        }
        _ => {}
    }
    if view.level == 0 {
        return 0;
    }
    match def.key {
        "antimage_blink"
        | "queenofpain_blink"
        | "morphling_waveform"
        | "invoker_tornado"
        | "monkey_king_primal_spring"
        | "storm_spirit_static_remnant" => return 0,
        "abyssal_underlord_atrophy_aura"
        | "beastmaster_inner_beast"
        | "mars_gods_rebuke"
        | "visage_gravekeepers_cloak" => return sp(b"radius"),
        "necrolyte_heartstopper_aura" => return sp(b"aura_radius"),
        "monkey_king_wukongs_command" => {
            return dotaoss_core::ability_data(def.key)
                .and_then(|d| d.values.iter().find(|v| v.name == "cast_range"))
                .and_then(|v| {
                    let idx = usize::from(view.level.saturating_sub(1));
                    v.levels.get(idx).or(v.levels.last())
                })
                .map_or(0, |dec| dec.0 / 1000);
        }
        "phantom_lancer_phantom_edge" => return sp(b"max_distance"),
        "terrorblade_metamorphosis" => return sp(b"metamorph_aura_tooltip"),
        "nevermore_necromastery" => return attack_range + sp(b"attack_range_bonus"),
        _ => {}
    }
    let Some(data) = dotaoss_core::ability_data(def.key) else {
        return view.range;
    };
    let idx = usize::from(view.level.saturating_sub(1));
    let script_base = data
        .cast_range
        .get(idx)
        .or(data.cast_range.last())
        .copied()
        .filter(|&range| range > 0)
        .unwrap_or_else(|| {
            data.values
                .iter()
                .find(|v| v.name == "AbilityCastRange")
                .and_then(|v| v.levels.get(idx).or(v.levels.last()))
                .map_or(0, |dec| dec.0 / 1000)
        });
    if script_base <= 0 {
        return 0;
    }
    let server_base = dotaoss_core::ability_cast_range(id, view.level);
    let bonus = if server_base > 0 {
        view.range.saturating_sub(server_base)
    } else {
        0
    };
    script_base.saturating_add(bonus)
}

fn ability_damage(state: &State, identity: Identity, level: u8) -> i32 {
    if state.workshop_layout
        && let Some(id) = identity.ability_id()
    {
        if level == 0 {
            return 0;
        }
        let context = owner_context(state, identity.owner());
        let key =
            if dotaoss_core::ability_def(id).is_some_and(|def| def.key == "lion_finger_of_death") {
                "damage"
            } else {
                "AbilityDamage"
            };
        return dotaoss_bot_sdk::ability_exact_value_with(id, level, key, &context)
            .map_or(0, |v| v.0 / 1000);
    }
    if let Some(id) = identity.ability_id() {
        dotaoss_bot_sdk::ability_base_damage(id, level)
    } else if identity.item_id().is_some() {
        special(identity, level, b"damage", &AbilityEvalContext::default())
    } else {
        0
    }
}

/// What a seat may know of the bonuses an ability held by `owner` reads: the owner unit's level
/// and carried Scepter, its own side's Scepter in effect and consumed Shard, and the learned
/// talents the view tells of every side.
fn workshop_mana_cost(state: &State, identity: Identity, view: &View) -> i32 {
    if view.level == 0 && identity.item_id().is_none() {
        return 0;
    }
    if let Some(id) = identity.ability_id()
        && let Some(def) = dotaoss_core::ability_def(id)
    {
        match def.key {
            // Dota 7.42a (r10_probe): Hoof Stomp's C++ GetManaCost() answers 0 at all ranks
            // while GetSpecialValueInt("AbilityManaCost") remains 100..130.
            "centaur_hoof_stomp" => return 0,
            // Dota 7.42a (r10_probe): Arcane Orb costs floor(current_mana * mana_cost_percentage / 100).
            "obsidian_destroyer_arcane_orb" => {
                let context = owner_context(state, identity.owner());
                let pct_milli =
                    special_exact(identity, view.level, b"mana_cost_percentage", &context);
                let cur_mana = state.unit(identity.owner()).map_or(0, |u| u.mana.max(0));
                return i32::try_from(i64::from(cur_mana) * i64::from(pct_milli) / 100_000)
                    .unwrap_or(0);
            }
            _ => {}
        }
    }
    view.mana_cost
}

pub(super) fn owner_context(state: &State, owner: EntityId) -> AbilityEvalContext<'static> {
    let mut context = state
        .unit(owner)
        .map_or_else(AbilityEvalContext::default, AbilityEvalContext::from_unit);
    let (Some(snapshot), Some(player)) = (state.snapshot.as_ref(), state.player(owner)) else {
        return context;
    };
    context.hero_level = player.level;
    if context.talent_tree.is_none() && context.talent_keys.is_none() {
        context.talent_tree = dotaoss_core::hero_def(player.hero).and_then(|hero| hero.talents);
        context.talent_keys = dotaoss_core::hero_talent_keys(player.hero);
    }
    context.with_owner(player.owner_upgrades(&snapshot.talents))
}

/// Exact `AbilityValues` / `Ability*` lookup for Workshop mode (`GetSpecialValueInt`/`Float`),
/// matching Dota 7.42a without inventing cross-key aliases.
pub(super) fn special_exact(
    identity: Identity,
    level: u8,
    key: &[u8],
    context: &AbilityEvalContext<'_>,
) -> i32 {
    let Ok(key) = std::str::from_utf8(key) else {
        return 0;
    };
    let value = if let Some(id) = identity.ability_id() {
        dotaoss_bot_sdk::ability_exact_value_with(id, level, key, context)
    } else if let Some(id) = identity.item_id() {
        dotaoss_core::item_def(id)
            .and_then(|item| item.value(key))
            .and_then(|values| {
                values
                    .get(usize::from(level.saturating_sub(1)))
                    .or_else(|| values.last())
            })
            .copied()
    } else {
        None
    };
    value.map_or(0, |value| value.0)
}

/// A named special value at `level`, with what `context` knows of its owner's bonuses.
pub(super) fn special(
    identity: Identity,
    level: u8,
    key: &[u8],
    context: &AbilityEvalContext<'_>,
) -> i32 {
    let Ok(key) = std::str::from_utf8(key) else {
        return 0;
    };
    let value = if let Some(id) = identity.ability_id() {
        dotaoss_bot_sdk::ability_value_with(id, level, key, context)
    } else if let Some(id) = identity.item_id() {
        dotaoss_core::item_def(id)
            .and_then(|item| item.value(key))
            .and_then(|values| {
                values
                    .get(usize::from(level.saturating_sub(1)))
                    .or_else(|| values.last())
            })
            .copied()
    } else {
        None
    };
    value.map_or(0, |value| value.0)
}
