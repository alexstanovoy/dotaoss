//! Public configuration and common compatibility queries over observed units.

use super::{
    context::{ApiContext, register_global, register_unit},
    globals::{bounded_integer, string},
    *,
};
use bota_proto::{EffectId, UnitKind};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "IsCMBannedHero", banned)?;
    register_global(lua, context, "GetWorldBounds", bounds)?;
    register_global(lua, context, "GetShrine", shrine)?;
    register_global(lua, context, "IsItemPurchasedFromSecretShop", secret_item)?;
    register_global(lua, context, "GetCourierState", courier_state)?;
    register_unit(lua, context, "IsMuted", muted)?;
    register_unit(lua, context, "GetRawOffensivePower", power)?;
    register_unit(lua, context, "IsNightmared", nightmared)?;
    register_unit(lua, context, "IsCourier", is_courier)?;
    register_unit(lua, context, "IsMinion", is_minion)?;
    register_unit(lua, context, "HasInvisibility", has_invisibility)?;
    register_global(lua, context, "IsRadiusVisible", radius_visible)?;
    register_unit(lua, context, "IsBuilding", is_building)
}

/// Abilities that make their caster invisible, by hand: the catalogue has no such property for
/// abilities, as it has for items ([`bota_core::UseSpec::Invisibility`]).
const INVISIBILITY_ABILITIES: [bota_proto::AbilityId; 15] = {
    use bota_proto::AbilityId as A;
    [
        A::BLUR,
        A::GHOST_WALK,
        A::RAVENS_VEIL,
        A::BURROW,
        A::SILENT_AS_THE_GRAVE,
        A::SHADOW_WALK,
        A::SKELETON_WALK,
        A::SHUKUCHI,
        A::VENDETTA,
        A::MOONLIGHT_SHADOW,
        A::MELD,
        A::SAND_STORM,
        A::CLOAK_AND_DAGGER,
        A::NATURES_GUISE,
        A::LYCAN_WOLF_INVISIBILITY,
    ]
};

/// The main inventory: what a unit can use now, unlike its backpack.
const INVENTORY_SLOTS: usize = 6;

fn banned(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let _ = string(vm, args, 0)?;
    vm.results(&[Value::Boolean(false)])
}

#[expect(
    clippy::float_arithmetic,
    reason = "the world bounds use the Lua map coordinate origin"
)]
fn bounds(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(32)?;
    let state = context.state.borrow();
    let statics = &state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?
        .statics;
    let extent = bota_client_core::map_maximum_raw(statics.metadata().terrain_cells);
    let maximum = extent as f64 / 65536.0 - 9216.0;
    let table = vm.new_table()?;
    for (index, value) in [-9216.0, -9216.0, maximum, maximum].into_iter().enumerate() {
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Number(value),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

fn shrine(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let _ = bounded_integer(vm, args, 0, 2, 3)?;
    let _ = bounded_integer(vm, args, 1, 0, 4)?;
    vm.results(&[Value::Nil])
}

fn secret_item(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let length = vm.bytes(vm.arg(args, 0)).map_or(0, <[u8]>::len);
    vm.charge_fuel(super::CALL_FUEL + length as u64 + crate::catalogue_keys::ITEM_LOOKUP_FUEL)?;
    let item = crate::catalogue_keys::item_by_key(string(vm, args, 0)?);
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let value = !snapshot.rules().universal_shop
        && item
            .and_then(bota_core::item_def)
            .is_some_and(|item| item.secret_shop);
    vm.results(&[Value::Boolean(value)])
}

fn courier_state(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    if vm.arg(args, 0) == Value::Nil {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Number(5.0)]);
    }
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let value = snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.team == state.team
                && known.unit.id == id
                && known.unit.kind == UnitKind::Courier
        })
        .map_or(5.0, |known| classify_courier_state(&state, snapshot, known));
    vm.results(&[Value::Number(value)])
}

fn classify_courier_state(
    state: &State,
    snapshot: &crate::state::Snapshot,
    known: &crate::state::KnownUnit,
) -> f64 {
    if known.unit.hp <= 0 {
        return 5.0;
    }
    let moving = known
        .velocity
        .is_some_and(|velocity| velocity.delta != bota_proto::Vec2::from_ints(0, 0));
    let cmd = known
        .unit
        .owner
        .and_then(|slot| state.seats.iter().position(|seat| seat.slot == slot))
        .and_then(|seat| state.bots[seat].courier_command);
    let just_ordered = cmd.is_some_and(|(_, tick)| snapshot.tick.saturating_sub(tick) <= 2);
    let at_secret =
        snapshot.map.secret_shops.iter().any(|shop| {
            bota_core::shop_zone_touches(shop.corners, known.unit.pos, known.unit.bound)
        });
    if at_secret && !moving && !just_ordered {
        return 7.0;
    }
    if bota_core::reaches_stash(snapshot.statics.as_ref(), known.unit.pos, known.unit.bound)
        && !moving
        && !just_ordered
    {
        return 1.0;
    }
    if moving || just_ordered {
        return match cmd.map(|(action, _)| action) {
            Some(1 | 7) => 6.0,
            Some(3 | 4 | 6) => 3.0,
            Some(0 | 2) => 4.0,
            _ if known.unit.items.iter().any(Option::is_some) => 3.0,
            _ => 2.0,
        };
    }
    0.0
}

/// Whether a unit shows an effect that keeps it from its items, by the table of known controls
/// a client's order checks read ([`bota_core::projected_order_controls`]): a Hex, Doom, Duel, a
/// Cyclone. Nullifier's continuous dispel is no mute. A control an unseen upgrade decides (Static
/// Storm's, with its caster's Scepter) counts, as the client's checks count it possible.
fn muted(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| {
        unit.effects.iter().any(|effect| {
            bota_core::projected_order_controls(effect.id).has(bota_core::ModFlags::MUTED)
        })
    })
}

fn nightmared(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| {
        unit.effects
            .iter()
            .any(|effect| effect.id == EffectId::BANE_NIGHTMARE)
    })
}

fn is_courier(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| unit.kind == UnitKind::Courier)
}

/// A unit a player controls besides its hero: an illusion, a summon, a dominated creep, or an
/// owned ward (live Dota 7.42a reports `IsMinion() == true` for observer wards too). Couriers
/// and structures are not minions, and no unit without an owner seat is.
fn is_minion(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| {
        let illusion = unit
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::ILLUSION);
        unit.owner.is_some()
            && unit.kind != UnitKind::Courier
            && !bota_core::kind_def(unit.kind).structure
            && (unit.kind != UnitKind::Hero || illusion)
    })
}

/// Whether a unit has an invisibility it could turn to: a learned invisibility ability or an
/// invisibility item in its inventory, as far as its view shows them. The argument (whether the
/// reference also counts uncastable ones) is accepted and not told apart.
fn has_invisibility(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| {
        let ability = unit
            .abilities
            .iter()
            .any(|ability| ability.level > 0 && INVISIBILITY_ABILITIES.contains(&ability.id));
        let item = unit
            .items
            .iter()
            .take(INVENTORY_SLOTS)
            .flatten()
            .any(|item| {
                bota_core::item_def(item.id)
                    .is_some_and(|def| matches!(def.effect, bota_core::UseSpec::Invisibility(_)))
            });
        ability || item
    })
}

/// Points of a circle's rim tested besides its centre.
const RIM_POINTS: usize = 8;

/// Whether the seat sees a whole circle: its centre and [`RIM_POINTS`] evenly spaced points of
/// its rim, each as `IsLocationVisible` sees it. A sampling of the disc, not an exact cover.
#[expect(
    clippy::float_arithmetic,
    reason = "the rim points are placed in Lua map coordinates"
)]
fn radius_visible(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let [x, y, _] = crate::vector::read(vm, vm.arg(args, 0))?;
    let radius = crate::vector::number(vm, args, 1)?.max(0.0);
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let mut seen = true;
    for point in 0..=RIM_POINTS {
        let (dx, dy) = if point == 0 {
            (0.0, 0.0)
        } else {
            let angle = std::f64::consts::TAU * point as f64 / RIM_POINTS as f64;
            let (sine, cosine) = crate::math::sin_cos(angle);
            (radius * cosine, radius * sine)
        };
        let at = crate::vector::world_position(vm, x + dx, y + dy)?;
        if !super::catalogue_queries::location_visible(vm, &state, snapshot, at)? {
            seen = false;
            break;
        }
    }
    vm.results(&[Value::Boolean(seen)])
}

fn is_building(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| {
        bota_core::kind_def(unit.kind).structure
    })
}

fn unit_check(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    condition: impl FnOnce(&bota_proto::UnitView) -> bool,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    if state.snapshot.is_none() {
        return Err(vm.error("a current view is required"));
    }
    vm.charge_fuel(super::CALL_FUEL + crate::state::HANDLE_FUEL)?;
    let known = state.visible_unit(id);
    vm.charge_fuel(known.map_or(0, |known| known.unit.effects.len()) as u64)?;
    vm.results(&[Value::Boolean(
        known.is_some_and(|known| condition(&known.unit)),
    )])
}

#[expect(
    clippy::float_arithmetic,
    reason = "estimated attack power is returned in damage per second"
)]
fn power(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    if state.snapshot.is_none() {
        return Err(vm.error("a current view is required"));
    }
    vm.charge_fuel(super::CALL_FUEL + crate::state::HANDLE_FUEL)?;
    let rate = state.visible_unit(id).map_or(0.0, |known| {
        1000.0 * f64::from(known.unit.attack_damage) / f64::from(known.unit.attack_time.max(1))
    });
    vm.results(&[Value::Number(rate)])
}
