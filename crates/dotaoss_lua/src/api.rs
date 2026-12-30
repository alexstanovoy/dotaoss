use std::sync::{Arc, Mutex, MutexGuard};

use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_proto::Team;

use crate::{
    BindingError,
    state::State,
    vector::{self, Vectors},
};

#[cfg(test)]
mod added_fuel_tests;
#[cfg(test)]
mod compat_tests;
#[cfg(test)]
mod dota_reads_tests;
#[cfg(test)]
mod fuel_tests;
#[cfg(test)]
mod guard_tests;

pub(crate) mod abilities;
mod actions;
mod activities;
mod buyback;
mod captains_mode;
pub(crate) mod chat;
mod compat_stubs;
mod constants;
pub(crate) mod context;
mod couriers;
mod damage_history;
mod desires;
mod distances;
mod dota_surface;
pub(crate) use dota_surface::{avoidance, callbacks};
mod damage;
mod geometry;
mod globals;
mod lane_queries;
mod math;
mod modifiers;
mod null_handles;
pub(crate) mod players;
mod projectiles;
pub(crate) mod runes;
pub(crate) mod shop;
#[cfg(test)]
mod stage3_tests;
mod structures;
pub(crate) mod trees;
pub(crate) mod undefined_reads;
mod unit_lists;
mod unit_names;
mod unit_reads;
mod unit_statistics;
#[cfg(test)]
mod workshop_tests;
pub(crate) mod world;

#[derive(Clone)]
pub(crate) struct Shared(Arc<Mutex<State>>);

impl Shared {
    pub(crate) fn new(state: State) -> Self {
        Self(Arc::new(Mutex::new(state)))
    }

    #[inline(always)]
    pub(crate) fn borrow(&self) -> MutexGuard<'_, State> {
        self.0
            .try_lock()
            .expect("non-reentrant dotaoss_lua State borrow")
    }

    #[inline(always)]
    pub(crate) fn borrow_mut(&self) -> MutexGuard<'_, State> {
        self.0
            .try_lock()
            .expect("non-reentrant dotaoss_lua State borrow")
    }
}

// Fixed-work queries charge explicitly; families with scan/read charges keep their own cost model.
const CALL_FUEL: u64 = 8;

pub(crate) fn install(lua: &mut Lua, state: Shared, vectors: Vectors) -> Result<(), BindingError> {
    let methods = lua.vm().new_table()?;
    lua.pin(Value::Table(methods))?;
    {
        let mut borrowed = state.borrow_mut();
        borrowed.unit_methods = Some(methods);
        borrowed.vectors = Some(vectors);
    }
    lua.set_global("CDOTA_Bot_Script", Value::Table(methods))?;
    let context = context::ApiContext::new(state, vectors);
    context::register_globals(
        lua,
        &context,
        &[
            ("GetTeam", get_team),
            ("GetScriptDirectory", get_script_directory),
        ],
    )?;
    globals::install(lua, &context)?;
    math::install(lua, &context)?;
    geometry::install(lua, &context)?;
    distances::install(lua, &context)?;
    lane_queries::install(lua, &context)?;
    structures::install(lua, &context)?;
    desires::install(lua, &context)?;
    couriers::install(lua, &context)?;
    world::install(lua, &context)?;
    runes::install(lua, &context)?;
    trees::install(lua, &context)?;
    shop::install(lua, &context)?;
    buyback::install(lua, &context)?;
    chat::install(lua, &context)?;
    players::install(lua, &context)?;
    abilities::install(lua, &context)?;
    actions::install(lua, &context)?;
    unit_reads::install(lua, &context)?;
    unit_lists::install(lua, &context)?;
    unit_statistics::install(lua, &context)?;
    activities::install(lua, &context)?;
    modifiers::install(lua, &context)?;
    damage_history::install(lua, &context)?;
    damage::install(lua, &context)?;
    projectiles::install(lua, &context)?;
    captains_mode::install(lua, &context)?;
    compat_stubs::install(lua, &context)?;
    constants::install(lua)?;
    Ok(())
}

pub(crate) fn install_workshop_extensions(
    lua: &mut Lua,
    state: Shared,
) -> Result<(), BindingError> {
    let vectors = state.borrow().vectors.expect("vectors");
    let context = context::ApiContext::new(state, vectors);
    constants::install_workshop_extensions(lua)?;
    abilities::install_workshop_extensions(lua, &context)?;
    actions::install_workshop_extensions(lua, &context)?;
    couriers::install_workshop_extensions(lua, &context)?;
    desires::install_workshop_extensions(lua, &context)?;
    projectiles::install_workshop_extensions(lua, &context)?;
    world::install_workshop_extensions(lua, &context)?;
    unit_reads::install_workshop_extensions(lua, &context)?;
    players::install_workshop_extensions(lua, &context)?;
    damage_history::install_workshop_extensions(lua, &context)?;
    compat_stubs::install_workshop_extensions(lua, &context)?;
    dota_surface::install_workshop_extensions(lua, &context)
}

fn get_team(context: &context::ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(CALL_FUEL)?;
    vm.results(&[Value::Number(team_number(context.state.borrow().team))])
}

fn get_script_directory(
    _context: &context::ApiContext,
    vm: &mut Vm,
    _: Args,
) -> Result<usize, LuaError> {
    vm.charge_fuel(CALL_FUEL)?;
    let value = vm.new_string(b"bots")?;
    vm.results(&[value])
}

fn team_number(team: Team) -> f64 {
    match team {
        Team::Radiant => 2.0,
        Team::Dire => 3.0,
        Team::Neutral => 4.0,
        Team::Demo => 6.0,
    }
}
