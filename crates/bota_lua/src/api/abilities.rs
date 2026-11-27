use bota_proto::{AbilityId, AbilitySlot, EntityId, ItemId, ItemSlot, TalentSlot};

use bota_client_core::order_legality::{UnknownReason, Verdict};

use super::globals::{integer, seconds, string};
use super::*;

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
    Item {
        unit: EntityId,
        slot: ItemSlot,
        id: ItemId,
    },
    GroundItem {
        id: EntityId,
        item: ItemId,
    },
}

impl Identity {
    pub(super) fn order_in(self, state: &State, target: Target) -> Option<Order> {
        match self {
            Self::Ability { unit, slot, id } => {
                let book = state.ability_book(unit)?;
                let active_slot = if book
                    .get(usize::from(slot.0))
                    .is_some_and(|entry| entry.id == id)
                {
                    slot
                } else {
                    AbilitySlot(u8::try_from(book.iter().position(|entry| entry.id == id)?).ok()?)
                };
                Some(Order::Cast {
                    slot: active_slot,
                    target,
                })
            }
            Self::SubAbility { unit, id } => {
                let pos = state
                    .ability_book(unit)?
                    .iter()
                    .position(|entry| entry.id == id)?;
                Some(Order::Cast {
                    slot: AbilitySlot(u8::try_from(pos).ok()?),
                    target,
                })
            }
            Self::Item { slot, .. } => Some(Order::Use { slot, target }),
            Self::Innate { .. } | Self::Talent { .. } | Self::GroundItem { .. } => None,
        }
    }

    pub(crate) fn owner(self) -> EntityId {
        match self {
            Self::Ability { unit, .. }
            | Self::SubAbility { unit, .. }
            | Self::Innate { unit, .. }
            | Self::Talent { unit, .. }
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

pub(super) fn hero_owns_ability(state: &State, unit: EntityId, target: AbilityId) -> bool {
    let hero = state.hero(unit).and_then(bota_core::hero_def);
    let in_hero = hero.is_some_and(|hero| {
        let prefix_sub = bota_core::is_linked_sub_ability(target)
            && hero
                .key
                .strip_prefix("npc_dota_hero_")
                .zip(bota_core::ability_def(target))
                .is_some_and(|(short, def)| {
                    def.key
                        .strip_prefix(short)
                        .is_some_and(|rest| rest.starts_with('_'))
                });
        prefix_sub
            || hero.abilities.contains(&target)
            || hero.abilities.iter().any(|&ab| {
                bota_core::linked_sub_abilities(ab).contains(&target)
                    || bota_core::replacement_action(ab) == Some(target)
            })
    });
    in_hero
        || state.ability_book(unit).is_some_and(|book| {
            book.iter().any(|entry| {
                bota_core::linked_sub_abilities(entry.id).contains(&target)
                    || bota_core::replacement_action(entry.id) == Some(target)
            })
        })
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
            key: bota_core::item_def(item)?.key,
            level: loot.level,
            range: 0,
            castable: Some(false),
            learnable: false,
            mana_cost: 0,
            cooldown_left: Some(0),
            charges: loot.charges.unwrap_or(0),
            charge_restore_left: 0,
            hidden: false,
        });
    }
    let unit = state.unit(identity.owner());
    let alive = state
        .player(identity.owner())
        .is_none_or(|player| player.respawn_left == 0)
        && unit.is_some_and(|unit| unit.hp > 0);
    match identity {
        Identity::Talent { unit, slot } => talent_view(state, unit, slot, alive),
        Identity::Innate { id, .. } => innate_view(state, identity.owner(), id),
        Identity::Ability { slot, id, .. } => {
            ability_view(state, identity.owner(), Some(slot), id, unit, alive)
        }
        Identity::SubAbility { id, .. } => {
            ability_view(state, identity.owner(), None, id, unit, alive)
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
    let key = if let Some(tree) = bota_core::hero_def(player.hero)?.talents {
        tree.get(usize::from(slot.0))?.key()
    } else {
        bota_core::hero_talent_keys(player.hero)?
            .get(usize::from(slot.0))
            .copied()?
    };
    Some(View {
        key,
        level: u8::from(talent.learned.has(slot)),
        range: 0,
        castable: Some(false),
        learnable: alive && talent.may_learn.is_some_and(|slots| slots.has(slot)),
        mana_cost: 0,
        cooldown_left: Some(0),
        charges: 0,
        charge_restore_left: 0,
        hidden: false,
    })
}

fn innate_view(state: &State, owner: EntityId, id: AbilityId) -> Option<View> {
    let innate = state.hero(owner).and_then(bota_core::hero_def)?.innate?;
    if innate != id {
        return None;
    }
    let definition = bota_core::ability_def(id)?;
    Some(View {
        key: definition.key,
        level: 1,
        range: definition.range,
        castable: Some(false),
        learnable: false,
        mana_cost: bota_core::ability_mana_cost(id, 1),
        // Passive innates have no running cooldown. Active ones need a received slot.
        cooldown_left: definition.passive.then_some(0),
        charges: 0,
        charge_restore_left: 0,
        hidden: definition.hidden,
    })
}

fn ability_view(
    state: &State,
    owner: EntityId,
    slot: Option<AbilitySlot>,
    id: AbilityId,
    unit: Option<&bota_proto::UnitView>,
    alive: bool,
) -> Option<View> {
    let definition = bota_core::ability_def(id)?;
    let book = state.ability_book(owner)?;
    let live = slot
        .and_then(|slot| book.get(usize::from(slot.0)).filter(|entry| entry.id == id))
        .or_else(|| book.iter().find(|entry| entry.id == id));
    if let Some(ability) = live {
        return Some(View {
            key: definition.key,
            level: ability.level,
            range: ability.range,
            castable: Some(
                alive
                    && unit.is_some_and(|unit| {
                        fully_castable(bota_client_core::order_legality::ability_readiness(
                            unit, ability,
                        ))
                    }),
            ),
            learnable: alive && ability.learnable == Some(true),
            mana_cost: ability.mana_cost,
            cooldown_left: Some(ability.cooldown_left),
            charges: ability.charges,
            charge_restore_left: ability.charge_restore_left,
            hidden: definition.hidden,
        });
    }
    if !hero_owns_ability(state, owner, id) {
        return None;
    }
    let level = bota_core::linked_rank_parent(id)
        .and_then(|parent| book.iter().find(|entry| entry.id == parent))
        .map_or(0, |entry| entry.level);
    Some(View {
        key: definition.key,
        level,
        range: definition.range,
        castable: Some(false),
        learnable: false,
        mana_cost: bota_core::ability_mana_cost(id, level.max(1)),
        cooldown_left: Some(0),
        charges: 0,
        charge_restore_left: 0,
        hidden: true,
    })
}

fn item_view(
    state: &State,
    owner: EntityId,
    slot: ItemSlot,
    id: ItemId,
    unit: Option<&bota_proto::UnitView>,
    alive: bool,
) -> Option<View> {
    let item = state.item(owner, slot).filter(|item| item.id == id)?;
    // Cooldowns are withheld by carrier side, not by the item's original buyer.
    let observed = unit
        .map(|unit| unit.team)
        .or_else(|| state.player(owner).map(|player| player.team))
        == Some(state.team);
    Some(View {
        key: bota_core::item_def(id)?.key,
        level: item.level,
        range: item.range,
        castable: observed.then(|| {
            alive
                && unit.is_some_and(|unit| {
                    fully_castable(bota_client_core::order_legality::item_readiness(
                        unit, slot, item,
                    ))
                })
        }),
        learnable: false,
        mana_cost: item.mana_cost,
        cooldown_left: observed.then_some(item.cooldown_left),
        charges: item.charges.unwrap_or(0),
        charge_restore_left: 0,
        hidden: false,
    })
}

// This targetless boolean is a readiness hint. Unexposed body controls do not
// permanently disable every handle capable of such a control; unproven resource
// budgets, unlike body controls, cannot establish that an ability is fully ready.
pub(super) fn fully_castable(verdict: Verdict) -> bool {
    matches!(
        verdict,
        Verdict::Legal | Verdict::Unknown(UnknownReason::HiddenState | UnknownReason::RootState)
    )
}

pub(crate) fn valid(state: &State, identity: Identity) -> bool {
    view(state, identity).is_some()
}

pub(super) fn identity(state: &State, value: Value) -> Option<Identity> {
    state
        .abilities
        .iter()
        .find(|(_, table)| value == Value::Table(*table))
        .map(|(identity, _)| *identity)
        .or_else(|| state.ability_identities.value(value))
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
    vm.charge_fuel(1 + state.abilities.len() as u64 / 8)?;
    if let Some((_, table)) = state.abilities.iter().find(|(known, _)| *known == identity) {
        return Ok(Value::Table(*table));
    }
    if state.abilities.len() >= 8192 {
        return Err(vm.error("ability handle limit exceeded"));
    }
    if let Some(table) = state.ability_identities.table(vm, identity)? {
        vm.pin(Value::Table(table))?;
        state.abilities.push((identity, table));
        return Ok(Value::Table(table));
    }
    let table = vm.new_table()?;
    let meta = vm.new_table()?;
    let key = vm.new_string(b"__index")?;
    vm.raw_set(
        meta,
        key,
        state
            .ability_index
            .unwrap_or_else(|| state.ability_methods.map_or(Value::Nil, Value::Table)),
    )?;
    let key = vm.new_string(b"__metatable")?;
    vm.raw_set(meta, key, Value::Boolean(false))?;
    vm.set_metatable(table, Some(meta))?;
    state
        .ability_identities
        .remember(vm, table, meta, identity)?;
    vm.pin(Value::Table(table))?;
    state.abilities.push((identity, table));
    Ok(Value::Table(table))
}

pub(crate) fn install_workshop_index(lua: &mut Lua, state: &Shared) -> Result<(), BindingError> {
    let methods = state
        .borrow()
        .ability_methods
        .expect("requirements registered");
    let compiler = lua.load(
        "ability_index",
        include_bytes!("../runtime/ability_index.lua"),
    )?;
    let index = lua.call(compiler, &[Value::Table(methods)])?[0];
    lua.pin(index)?;
    state.borrow_mut().ability_index = Some(index);
    Ok(())
}

pub(super) fn install(lua: &mut Lua, units: TableId, state: Shared) -> Result<(), BindingError> {
    let methods = lua.vm().new_table()?;
    lua.pin(Value::Table(methods))?;
    state.borrow_mut().ability_methods = Some(methods);
    lua.set_global("CDOTABaseAbility_BotScript", Value::Table(methods))?;
    for name in [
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
    ] {
        let capture = state.clone();
        method(
            lua,
            methods,
            name,
            Rc::new(move |vm, args| read_ability(vm, args, &capture.borrow(), name)),
        )?;
    }
    install_lookup(lua, units, state.clone())?;
    install_immediate(lua, units, state)
}

fn read_ability(vm: &mut Vm, args: Args, state: &State, name: &str) -> Result<usize, LuaError> {
    if matches!(name, "IsTrained" | "IsTalent" | "IsUltimate") {
        vm.charge_fuel(super::CALL_FUEL)?;
    }
    vm.charge_fuel(
        1 + state.abilities.len() as u64 / 8
            + state
                .snapshot
                .as_ref()
                .map_or(0, |snapshot| snapshot.units.len()) as u64
                / 8,
    )?;
    let identity =
        identity(state, vm.arg(args, 0)).ok_or_else(|| vm.error("ability handle expected"))?;
    let view = view(state, identity);
    let value = match name {
        "IsTrained" | "IsTalent" | "IsUltimate" => training(vm, identity, view, name)?,
        "GetManaCost"
        | "GetCooldownTimeRemaining"
        | "IsCooldownReady"
        | "GetCurrentCharges"
        | "GetChargeRestoreTimeRemaining" => read_timing(vm, view, name)?,
        "GetSpecialValueInt" | "GetAbilityDamage" => {
            let key = if name == "GetSpecialValueInt" {
                string(vm, args, 1)?
            } else {
                b"damage"
            };
            let level = view.as_ref().map_or(0, |view| view.level);
            let value = if name == "GetAbilityDamage" {
                ability_damage(identity, level)
            } else {
                special(identity, level, key) / 1000
            };
            Value::Number(f64::from(value))
        }
        "IsNull" => Value::Boolean(view.is_none()),
        "GetName" => vm.new_string(view.as_ref().map_or("", |view| view.key).as_bytes())?,
        "GetLevel" => Value::Number(view.as_ref().map_or(0.0, |view| f64::from(view.level))),
        "GetCastRange" => Value::Number(view.as_ref().map_or(0.0, |view| f64::from(view.range))),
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

fn training(
    vm: &mut Vm,
    identity: Identity,
    view: Option<View>,
    name: &str,
) -> Result<Value, LuaError> {
    let view = view.ok_or_else(|| vm.error("ability is no longer known"))?;
    Ok(Value::Boolean(match name {
        "IsTrained" => view.level > 0,
        "IsTalent" => matches!(identity, Identity::Talent { .. }),
        _ => match identity {
            Identity::Ability { id, .. }
            | Identity::SubAbility { id, .. }
            | Identity::Innate { id, .. } => {
                bota_core::ability_def(id).is_some_and(|definition| definition.ultimate)
            }
            Identity::Talent { .. } | Identity::Item { .. } | Identity::GroundItem { .. } => false,
        },
    }))
}

fn read_timing(vm: &mut Vm, view: Option<View>, name: &str) -> Result<Value, LuaError> {
    let view = view.ok_or_else(|| vm.error("ability is no longer known"))?;
    Ok(match name {
        "GetManaCost" => Value::Number(f64::from(view.mana_cost)),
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
    let identity = |index: usize, id| Identity::Ability {
        unit,
        slot: AbilitySlot(index as u8),
        id,
    };
    let Some(book) = state.ability_book(unit) else {
        return Ok(None);
    };
    if state.workshop_layout && state.player(unit).is_some() {
        vm.charge_fuel(4 * book.len() as u64)?;
        if let Some(slot) = (10..18)
            .contains(&index)
            .then(|| TalentSlot((index - 10) as u8))
        {
            let talent = Identity::Talent { unit, slot };
            return Ok(valid(state, talent).then_some(talent));
        }
        let is_ult = |id: AbilityId| bota_core::ability_def(id).is_some_and(|def| def.ultimate);
        if index == 5 {
            return Ok(book
                .iter()
                .enumerate()
                .find(|(_, ability)| is_ult(ability.id))
                .map(|(slot, ability)| identity(slot, ability.id)));
        }
        if (0..5).contains(&index) {
            return Ok(book
                .iter()
                .enumerate()
                .filter(|(_, ability)| !is_ult(ability.id))
                .nth(index as usize)
                .map(|(slot, ability)| identity(slot, ability.id)));
        }
        if (6..10).contains(&index) {
            return Ok(book
                .iter()
                .enumerate()
                .filter(|(_, ability)| !is_ult(ability.id))
                .nth((index - 1) as usize)
                .map(|(slot, ability)| identity(slot, ability.id)));
        }
        return Ok(None);
    }
    Ok(book
        .get(index as usize)
        .map(|ability| identity(index as usize, ability.id)))
}

fn install_lookup(lua: &mut Lua, units: TableId, state: Shared) -> Result<(), BindingError> {
    for name in [
        "GetAbilityByName",
        "GetAbilityInSlot",
        "GetItemInSlot",
        "GetCurrentActiveAbility",
    ] {
        let capture = state.clone();
        method(
            lua,
            units,
            name,
            Rc::new(move |vm, args| {
                let mut state = capture.borrow_mut();
                let id = super::identity(vm, &state, args)?;
                if name == "GetCurrentActiveAbility" {
                    let value = current_active(vm, &mut state, id)?;
                    return vm.results(&[value]);
                }
                let identity = match name {
                    "GetAbilityByName" => {
                        let key = string(vm, args, 1)?;
                        lookup_ability(&state, id, key)
                    }
                    "GetAbilityInSlot" => {
                        let index =
                            super::globals::bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?;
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
                            state.item(id, ItemSlot(index)).map(|item| Identity::Item {
                                unit: id,
                                slot: ItemSlot(index),
                                id: item.id,
                            })
                        })
                    }
                };
                let value = handle(vm, &mut state, identity)?;
                vm.results(&[value])
            }),
        )?;
    }
    Ok(())
}

fn current_active(vm: &mut Vm, state: &mut State, id: EntityId) -> Result<Value, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let player = state.player(id);
    if player.is_some_and(|player| player.respawn_left > 0) {
        return Ok(Value::Nil);
    }
    if !state.askable(id) {
        if state.tracked(id) {
            return Ok(Value::Nil);
        }
        return Err(vm.error("unit is no longer known"));
    }
    let Some(unit) = state.visible_unit(id).map(|known| &known.unit) else {
        return Ok(Value::Nil);
    };
    if let Some(slot) = unit.active_item {
        let item = state
            .item(id, slot)
            .ok_or_else(|| vm.error("active ability is not observed"))?;
        return handle(
            vm,
            state,
            Some(Identity::Item {
                unit: id,
                slot,
                id: item.id,
            }),
        );
    }
    let ability = if let Some(cast) = unit.cast {
        cast.ability
            .ok_or_else(|| vm.error("active ability is not observed"))?
    } else if let Some(channel) = unit.channel {
        channel.ability
    } else {
        return Ok(Value::Nil);
    };
    let book = state.ability_book(id).unwrap_or_default();
    vm.charge_fuel(book.len() as u64 + 1)?;
    let identity = book
        .iter()
        .position(|entry| entry.id == ability)
        .and_then(|slot| u8::try_from(slot).ok())
        .map(|slot| Identity::Ability {
            unit: id,
            slot: AbilitySlot(slot),
            id: ability,
        })
        .or_else(|| {
            state
                .hero(id)
                .and_then(bota_core::hero_def)
                .and_then(|hero| hero.innate)
                .filter(|&innate| innate == ability)
                .map(|id| Identity::Innate { unit: unit.id, id })
        })
        .ok_or_else(|| vm.error("active ability is not observed"))?;
    handle(vm, state, Some(identity))
}

pub(super) fn lookup_ability(state: &State, id: EntityId, key: &[u8]) -> Option<Identity> {
    let book = state.ability_book(id).unwrap_or_default();
    let matches =
        |id| bota_core::ability_def(id).is_some_and(|definition| definition.key.as_bytes() == key);
    if let Some((slot, ability)) = book
        .iter()
        .enumerate()
        .find(|(_, ability)| matches(ability.id))
    {
        return Some(Identity::Ability {
            unit: id,
            slot: AbilitySlot(u8::try_from(slot).ok()?),
            id: ability.id,
        });
    }
    let hero = state.hero(id).and_then(bota_core::hero_def)?;
    if let Some(innate) = hero.innate.filter(|&innate| matches(innate)) {
        return Some(Identity::Innate {
            unit: id,
            id: innate,
        });
    }
    if let Some(sub) = bota_core::ABILITIES
        .iter()
        .find(|def| !def.key.is_empty() && def.key.as_bytes() == key)
        .map(|def| def.id)
        .filter(|&candidate| hero_owns_ability(state, id, candidate))
    {
        return Some(Identity::SubAbility { unit: id, id: sub });
    }
    let player = state.player(id)?;
    if !state
        .snapshot
        .as_ref()?
        .talents
        .iter()
        .any(|talent| talent.slot == player.slot)
    {
        return None;
    }
    let slot = if let Some(tree) = hero.talents {
        tree.iter()
            .position(|talent| talent.key().as_bytes() == key)?
    } else {
        bota_core::hero_talent_keys(player.hero)?
            .iter()
            .position(|talent_key| talent_key.as_bytes() == key)?
    };
    Some(Identity::Talent {
        unit: id,
        slot: TalentSlot(u8::try_from(slot).ok()?),
    })
}

fn install_immediate(lua: &mut Lua, units: TableId, state: Shared) -> Result<(), BindingError> {
    for name in ["ActionImmediate_LevelAbility", "Action_LevelAbility"] {
        let capture = state.clone();
        method(
            lua,
            units,
            name,
            Rc::new(move |vm, args| {
                let mut state = capture.borrow_mut();
                let id = super::identity(vm, &state, args)?;
                if Some(id) != state.own_id() {
                    return Err(vm.error("action requires the active bot"));
                }
                let key = string(vm, args, 1)?;
                let order = match lookup_ability(&state, id, key) {
                    Some(Identity::Ability { slot, .. }) => Some(Order::Learn { slot }),
                    Some(Identity::Talent { slot, .. }) => {
                        Some(Order::LearnTalent { talent: slot })
                    }
                    _ => None,
                };
                if let Some(order) = order {
                    state.order(vm, bota_client_core::IssuedOrder::hero(order))?;
                }
                Ok(0)
            }),
        )?;
    }
    Ok(())
}

fn ability_damage(identity: Identity, level: u8) -> i32 {
    match identity {
        Identity::Ability { id, .. }
        | Identity::SubAbility { id, .. }
        | Identity::Innate { id, .. } => bota_client_core::ability_base_damage(id, level),
        Identity::Item { .. } | Identity::GroundItem { .. } => special(identity, level, b"damage"),
        Identity::Talent { .. } => 0,
    }
}

pub(super) fn special(identity: Identity, level: u8, key: &[u8]) -> i32 {
    let Ok(key) = std::str::from_utf8(key) else {
        return 0;
    };
    let value = match identity {
        Identity::Talent { .. } => None,
        Identity::Item { id, .. } | Identity::GroundItem { item: id, .. } => {
            bota_core::item_def(id)
                .and_then(|item| item.value(key))
                .and_then(|values| {
                    values
                        .get(usize::from(level.saturating_sub(1)))
                        .or_else(|| values.last())
                })
                .copied()
        }
        Identity::Ability { id, .. }
        | Identity::SubAbility { id, .. }
        | Identity::Innate { id, .. } => bota_client_core::ability_value(id, level, key),
    };
    value.map_or(0, |value| value.0)
}
