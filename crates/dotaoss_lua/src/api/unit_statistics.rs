//! Numeric unit reads in engine units, directly from received observations.

use super::{
    context::{ApiContext, register_named_units},
    globals::{bounded_integer, fixed_f64, millis_f64},
    *,
};
use dotaoss_proto::Attribute;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_units(
        lua,
        context,
        &[
            "GetMana",
            "GetMaxMana",
            "GetHealthRegen",
            "GetManaRegen",
            "GetArmor",
            "GetAttackDamage",
            "GetAttackRange",
            "GetSecondsPerAttack",
            "GetAttackPoint",
            "GetAttackSpeed",
            "GetCurrentMovementSpeed",
            "GetBoundingRadius",
            "GetEvasion",
            "GetFacing",
            "GetPrimaryAttribute",
            "GetAttributeValue",
        ],
        read,
    )
}

#[expect(
    clippy::float_arithmetic,
    reason = "attack speed converts fixed percentage to Lua ratio"
)]
fn attack_speed_ratio(speed: dotaoss_proto::Fixed) -> f64 {
    fixed_f64(speed) / 100.0
}

fn attribute(value: Attribute) -> i32 {
    match value {
        Attribute::Strength => 0,
        Attribute::Agility => 1,
        Attribute::Intelligence => 2,
    }
}

/// Recovers the base attack point (in ms) for units outside the static catalogue (such as hero
/// summons and combat wards) by inverting [`dotaoss_core::attack_duration`].
fn inferred_base_attack_point(effective_ms: u32, attack_speed: dotaoss_proto::Fixed) -> u32 {
    if effective_ms == 0 {
        return 0;
    }
    let min_raw = dotaoss_proto::Fixed::from_int(dotaoss_core::rules::MIN_ATTACK_SPEED).raw;
    let max_raw = dotaoss_proto::Fixed::from_int(dotaoss_core::rules::MAX_ATTACK_SPEED).raw;
    let speed_raw = u128::from(attack_speed.raw.clamp(min_raw, max_raw).unsigned_abs());
    let base_raw = u128::from(dotaoss_core::rules::BASE_ATTACK_SPEED as u32)
        << dotaoss_proto::Fixed::FRAC_BITS;
    let rounded = (u128::from(effective_ms) * speed_raw + base_raw / 2) / base_raw;
    u32::try_from(rounded).unwrap_or(u32::MAX)
}

fn read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let chosen = if name == "GetAttributeValue" {
        Some(if state.workshop_layout {
            bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?
        } else {
            bounded_integer(vm, args, 1, 0, 2)?
        })
    } else {
        None
    };
    vm.charge_fuel(
        16 + state
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.units.len()) as u64
            / 8,
    )?;
    let stats = state
        .unit(id)
        .map(crate::state::UnitStatistics::from)
        .or_else(|| state.player(id).and_then(|player| player.statistics));
    let Some(unit) = state.or_stale_unit(vm, stats.map(Some), None)? else {
        let fallback = if name == "GetPrimaryAttribute" {
            -1.0
        } else {
            0.0
        };
        return vm.results(&[Value::Number(fallback)]);
    };
    let value = match name {
        "GetMana" => f64::from(unit.mana),
        "GetMaxMana" => f64::from(unit.max_mana),
        "GetHealthRegen" => fixed_f64(unit.hp_regen),
        "GetManaRegen" => fixed_f64(unit.mana_regen),
        "GetArmor" => fixed_f64(unit.armor),
        "GetAttackDamage" => f64::from(unit.attack_damage),
        "GetAttackRange" => f64::from(unit.attack_range.to_int()),
        "GetSecondsPerAttack" => millis_f64(unit.attack_time),
        "GetAttackPoint" => millis_f64(super::unit_reads::base_definition(&state, id).map_or_else(
            || inferred_base_attack_point(unit.attack_point, unit.attack_speed),
            |definition| definition.attack_point,
        )),
        "GetAttackSpeed" => attack_speed_ratio(unit.attack_speed),
        "GetCurrentMovementSpeed" => f64::from(unit.move_speed.to_int()),
        "GetBoundingRadius" => fixed_f64(unit.bound),
        "GetEvasion" => fixed_f64(unit.evasion),
        "GetFacing" => f64::from(i32::from(unit.facing.brads) * 360 / 65536),
        "GetPrimaryAttribute" => f64::from(
            unit.primary
                .map_or(if state.hero(id).is_some() { 3 } else { -1 }, attribute),
        ),
        "GetAttributeValue" => match chosen {
            Some(0) => f64::from(unit.attributes.of(Attribute::Strength).to_int()),
            Some(1) => f64::from(unit.attributes.of(Attribute::Agility).to_int()),
            Some(2) => f64::from(unit.attributes.of(Attribute::Intelligence).to_int()),
            _ if state.workshop_layout => -1.0,
            _ => return Err(vm.error("attribute index is outside its bounds")),
        },
        _ => return Err(vm.error("unknown unit statistic")),
    };
    vm.results(&[Value::Number(value)])
}
