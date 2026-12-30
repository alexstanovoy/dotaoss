//! Metered bindings for the built-in stock modes and fallback callbacks.
use crate::engine::{Lua, LuaError, Value, Vm};
use crate::{BindingError, api::Shared};
use dotaoss_bot::{self as stock, BOT_MODES};

#[cfg(test)]
pub(crate) use stock::laning::goal_on_line;
pub(crate) use stock::{AuxiliaryHook, baseline_lane_desires};

#[cfg(not(feature = "aot"))]
struct Meter<'a>(&'a mut Vm);
#[cfg(not(feature = "aot"))]
impl stock::Budget for Meter<'_> {
    type Error = LuaError;
    fn charge(&mut self, work: u64) -> Result<(), LuaError> {
        self.0.charge_fuel(work)
    }
    fn error(&mut self, message: &'static str) -> LuaError {
        self.0.error(message)
    }
}

#[cfg(feature = "aot")]
struct Meter<'a, 'b>(&'a mut Vm<'b>);
#[cfg(feature = "aot")]
impl stock::Budget for Meter<'_, '_> {
    type Error = LuaError;
    fn charge(&mut self, work: u64) -> Result<(), LuaError> {
        self.0.charge_fuel(work)
    }
    fn error(&mut self, message: &'static str) -> LuaError {
        self.0.error(message)
    }
}

pub(crate) fn install(lua: &mut Lua, state: Shared) -> Result<Value, BindingError> {
    stock::laning::prepare();
    let statistics = state.borrow().statistics.clone();
    Ok(lua.function(
        "default_mode",
        crate::statistics::instrument(statistics.as_ref(), "other", move |vm, args| {
            let mode = vm.check_number(args, 0)?;
            if mode.fract() != 0.0 || !(1.0..=BOT_MODES.len() as f64).contains(&mode) {
                return Err(vm.arg_error(args, 0, "known mode expected"));
            }
            let name = BOT_MODES[mode as usize - 1];
            let thinking = matches!(vm.arg(args, 1), Value::Boolean(true));
            let mut state = state.borrow_mut();
            let index = state.bot_index();
            match stock::mode(&mut Meter(vm), &mut state.policy(index), name, thinking)? {
                Some(value) => vm.results(&[Value::Number(value)]),
                None => Ok(0),
            }
        }),
    )?)
}

pub(crate) fn install_auxiliary(lua: &mut Lua, shared: Shared) -> Result<Value, BindingError> {
    let statistics = shared.borrow().statistics.clone();
    Ok(lua.function(
        "default_auxiliary",
        crate::statistics::instrument(statistics.as_ref(), "other", move |vm, args| {
            let phase = vm.check_number(args, 0)?;
            let hook = (phase.fract() == 0.0 && (0.0..=4.0).contains(&phase))
                .then(|| AuxiliaryHook::ALL[phase as usize])
                .ok_or_else(|| vm.arg_error(args, 0, "known auxiliary hook expected"))?;
            if hook == AuxiliaryHook::Purchase {
                return purchase(vm, &shared);
            }
            let mut state = shared.borrow_mut();
            let index = state.bot_index();
            stock::auxiliary(&mut Meter(vm), &mut state.policy(index), hook)?;
            Ok(0)
        }),
    )?)
}

fn purchase(vm: &mut Vm, shared: &Shared) -> Result<usize, LuaError> {
    let call = {
        let mut state = shared.borrow_mut();
        let index = state.bot_index();
        let Some((unit, item)) = stock::economy::purchase(&mut Meter(vm), &state.policy(index))?
        else {
            return Ok(0);
        };
        let name = dotaoss_core::item_def(item)
            .ok_or_else(|| vm.error("equipment goal is not registered"))?
            .key;
        // Fixed dispatch work keeps the existing price; scripts cannot replace this binding.
        vm.charge_fuel(5)?;
        let function = state
            .host_purchase
            .ok_or_else(|| vm.error("purchase binding is unavailable"))?;
        let receiver = state.handle(vm, Some(unit))?;
        let argument = vm.new_string(name.as_bytes())?;
        (function, receiver, argument)
    };
    // Release the observation borrow before the shared purchase callback reserves this turn's resources.
    vm.call(call.0, &[call.1, call.2])?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Error, Limit, Limits};
    use crate::test_support as support;
    use dotaoss_bot::economy::components;
    use dotaoss_proto::{ItemId, Order};
    use std::sync::Arc;
    #[test]
    fn each_equipment_component_visit_costs_one_fuel_beyond_the_call() {
        let (mut local, mut sessions) =
            support::local(&[dotaoss_proto::Team::Radiant, dotaoss_proto::Team::Dire]);
        let buy = crate::test_support::issue(
            &mut sessions[0],
            dotaoss_client_sdk::IssuedOrder::hero(Order::Buy {
                item: ItemId::IRON_BRANCH,
            }),
        );
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&[buy], &[]]).expect("purchase"))
        {
            support::fold(session, stream);
        }
        let held = *sessions[0]
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .flatten()
            .find(|item| item.id == ItemId::IRON_BRANCH)
            .expect("owned branch");
        let call = support::bare_native_call_fuel();
        for budget in [call, call + 1] {
            let mut lua = crate::engine::open_fallback(
                Limits::DEFAULT.with_fuel_per_tick(budget),
                support::DEFAULT_KEYS,
            )
            .expect("vm");
            let function = lua
                .function(
                    "component_projection",
                    Arc::new(move |vm, _| {
                        assert_eq!(
                            components(&mut Meter(vm), held, ItemId::IRON_BRANCH, &mut 10)?,
                            Some(1)
                        );
                        Ok(0)
                    }),
                )
                .expect("callback");
            lua.begin_tick();
            let result = lua.call(function, &[]);
            if budget == call + 1 {
                assert!(result.is_ok());
                assert_eq!(lua.tick_fuel_left(), 0);
            } else {
                assert!(matches!(result, Err(Error::Limit(Limit::FuelPerTick))));
            }
        }
    }
    #[test]
    fn component_budget_exhaustion_skips_the_optional_equipment_projection() {
        let (mut local, mut sessions) =
            support::local(&[dotaoss_proto::Team::Radiant, dotaoss_proto::Team::Dire]);
        let buy = crate::test_support::issue(
            &mut sessions[0],
            dotaoss_client_sdk::IssuedOrder::hero(Order::Buy {
                item: ItemId::IRON_BRANCH,
            }),
        );
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&[buy], &[]]).expect("purchase"))
        {
            support::fold(session, stream);
        }
        let held = *sessions[0]
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .flatten()
            .find(|item| item.id == ItemId::IRON_BRANCH)
            .expect("owned branch");
        let mut lua =
            crate::engine::open_fallback(Limits::DEFAULT, support::DEFAULT_KEYS).expect("vm");
        let function = lua
            .function(
                "bounded_projection",
                Arc::new(move |vm, _| {
                    assert_eq!(
                        components(&mut Meter(vm), held, ItemId::IRON_BRANCH, &mut 0)?,
                        None
                    );
                    Ok(0)
                }),
            )
            .expect("callback");
        assert!(
            lua.call(function, &[]).is_ok(),
            "exhausting optional projection work must not error the Lua turn"
        );
    }
}
