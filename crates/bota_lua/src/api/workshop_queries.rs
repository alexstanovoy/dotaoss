//! Additional Workshop reads over the current receiving side's view.

use super::{
    context::{ApiContext, register_globals, register_tagged_units},
    *,
};
use bota_proto::{EffectId, ItemView, UnitKind};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[
            ("GetRoshanDesire", roshan),
            ("IsLocationPassable", passable),
            ("PointToLineDistance", point_to_line),
        ],
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            ("GetDifficulty", UnitQuery::Difficulty),
            ("GetLastAttackTime", UnitQuery::LastAttack),
            ("GetNetWorth", UnitQuery::NetWorth),
            ("IsHexed", UnitQuery::Hexed),
            ("IsAncientCreep", UnitQuery::Ancient),
            ("GetCourierValue", UnitQuery::CourierValue),
        ],
        read_unit_query,
    )
}

#[derive(Clone, Copy)]
enum UnitQuery {
    Difficulty,
    LastAttack,
    NetWorth,
    Hexed,
    Ancient,
    CourierValue,
}

fn read_unit_query(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    query: UnitQuery,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let known = state.visible_unit(id);
    let player = state.player(id).filter(|player| player.team == state.team);
    let value = match query {
        UnitQuery::Difficulty => Value::Number(4.0),
        UnitQuery::LastAttack => Value::Number(
            known
                .and_then(|known| known.last_attack_at)
                .map_or(-1.0, globals::seconds),
        ),
        UnitQuery::NetWorth => {
            let observed = player.and_then(|player| player.net_worth);
            let value = match (observed, known) {
                (Some(worth), _) => worth,
                (None, Some(known)) if known.unit.kind == UnitKind::Hero => {
                    item_value(vm, &known.unit.items)?
                }
                _ => 0,
            };
            Value::Number(f64::from(value))
        }
        UnitQuery::Hexed => {
            let effects = known.map_or(&[][..], |known| &known.unit.effects);
            vm.charge_fuel(effects.len() as u64)?;
            Value::Boolean(effects.iter().any(|effect| hex_effect(effect.id)))
        }
        UnitQuery::Ancient => Value::Boolean(known.is_some_and(|known| {
            known
                .unit
                .neutral
                .and_then(bota_core::NeutralKind::of)
                .is_some_and(|kind| kind.def().ancient)
        })),
        UnitQuery::CourierValue => {
            Value::Number(f64::from(courier_value(vm, snapshot, id, player)?))
        }
    };
    vm.results(&[value])
}

pub(super) fn hex_effect(effect: EffectId) -> bool {
    matches!(
        effect,
        EffectId::LION_VOODOO
            | EffectId::SHADOW_SHAMAN_VOODOO
            | EffectId::POISON_TOUCH_HEX
            | EffectId(186)
    )
}

fn courier_value(
    vm: &mut Vm,
    snapshot: &crate::state::Snapshot,
    id: bota_proto::EntityId,
    player: Option<&crate::state::Player>,
) -> Result<i32, LuaError> {
    vm.charge_fuel(snapshot.units.len() as u64)?;
    let items = snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.kind == UnitKind::Courier
                && (known.unit.id == id
                    || player.is_some_and(|player| {
                        known.unit.owner == Some(player.slot) && known.unit.team == player.team
                    }))
        })
        .map_or(&[][..], |known| &known.unit.items);
    item_value(vm, items)
}

fn item_value(vm: &mut Vm, items: &[Option<ItemView>]) -> Result<i32, LuaError> {
    vm.charge_fuel(4 * items.len() as u64)?;
    Ok(items
        .iter()
        .flatten()
        .filter_map(|item| bota_core::item_def(item.id))
        .map(|item| item.cost)
        .fold(0, i32::saturating_add))
}

fn roshan(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    vm.results(&[Value::Number(context.state.borrow().team_desires.roshan)])
}

fn passable(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let at = vector::position(vm, vm.arg(args, 0))?;
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let statics = &snapshot.statics;
    let result = statics
        .cell_of(at)
        .and_then(|(x, y)| {
            statics
                .terrain()
                .get(y * statics.metadata().terrain_cells as usize + x)
        })
        .is_some_and(|&cell| bota_core::cell_is_walkable(cell));
    vm.results(&[Value::Boolean(result)])
}

#[expect(
    clippy::float_arithmetic,
    reason = "the Lua projection accepts finite binary64 vectors"
)]
fn point_to_line(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(32)?;
    let a = vector::read(vm, vm.arg(args, 0))?;
    let b = vector::read(vm, vm.arg(args, 1))?;
    let p = vector::read(vm, vm.arg(args, 2))?;
    let delta = [b[0] - a[0], b[1] - a[1]];
    let toward = [p[0] - a[0], p[1] - a[1]];
    let squared = delta[0] * delta[0] + delta[1] * delta[1];
    let along = if squared > 0.0 {
        (delta[0] * toward[0] + delta[1] * toward[1]) / squared
    } else {
        0.0
    };
    let fraction = along.clamp(0.0, 1.0);
    let point = std::array::from_fn(|index| a[index] + (b[index] - a[index]) * fraction);
    let distance = crate::math::hypot(p[0] - point[0], p[1] - point[1]);
    if !along.is_finite() || !distance.is_finite() {
        return Err(vm.error("point projection is not finite"));
    }
    let point = context.vectors.value(vm, point)?;
    vm.pin(point)?;
    let result = (|| {
        let table = vm.new_table()?;
        for (name, value) in [
            (
                b"within".as_slice(),
                Value::Boolean((0.0..=1.0).contains(&along)),
            ),
            (b"distance", Value::Number(distance)),
            (b"point", point),
        ] {
            vm.raw_set_field(table, name, value)?;
        }
        vm.results(&[Value::Table(table)])
    })();
    vm.unpin(point)?;
    result
}
