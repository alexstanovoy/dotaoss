//! The immutable native source bank is compiled once at setup. Module execution remains metered.

use std::sync::Arc;

use luagee::{Args, Error, Lua, LuaError, TableId, Value, Vm};

use crate::{BindingError, api::Shared};

use super::{Sources, unscoped};

#[derive(Clone)]
pub(super) struct Prepared {
    chunks: TableId,
    preload: TableId,
    loaded: TableId,
    loader: Value,
    team_modules: TableId,
    state: Shared,
}

impl Prepared {
    pub(super) fn new(
        lua: &mut Lua,
        sources: &Sources,
        state: Shared,
    ) -> Result<Self, BindingError> {
        let chunks = lua.vm().new_table()?;
        lua.pin(Value::Table(chunks))?;
        let Value::Table(package) = lua.global("package")? else {
            return Err(BindingError::Configuration("package table is unavailable"));
        };
        let preload = package_subtable(lua, package, b"preload")?;
        let loaded = package_subtable(lua, package, b"loaded")?;
        for (key, source) in &sources.sources {
            prepare(lua, chunks, key, source)?;
        }
        if !sources.sources.contains_key("game/botsinit") {
            prepare(
                lua,
                chunks,
                "game/botsinit",
                sources.get("game/botsinit").expect("runtime"),
            )?;
        }
        if sources.prepare
            && !sources.sources.contains_key("game/dkjson")
            && let Err(error) = prepare(
                lua,
                chunks,
                "game/dkjson",
                sources.get("game/dkjson").expect("runtime"),
            )
            && !matches!(
                error,
                BindingError::Lua(Error::Limit(luagee::Limit::ModuleSize))
            )
        {
            return Err(error);
        }
        let loader = lua.function(
            "prepared_module",
            Arc::new(move |vm, args| dispatch(vm, args, chunks)),
        )?;
        lua.pin(loader)?;
        let team_modules = lua.vm().new_table()?;
        lua.pin(Value::Table(team_modules))?;
        Ok(Self {
            chunks,
            preload,
            loaded,
            loader,
            team_modules,
            state,
        })
    }

    pub(super) fn load(
        &self,
        vm: &mut Vm,
        raw: Value,
        cached: bool,
        canonical: Value,
        path: Value,
    ) -> Result<Vec<Value>, LuaError> {
        let chunk = vm.raw_get(self.chunks, canonical)?;
        if chunk == Value::Nil {
            return vm.call(raw, &[path]);
        }
        if !cached {
            return execute(vm, chunk, &[]);
        }
        let team_module = vm.raw_get(self.team_modules, canonical)?;
        if team_module == Value::Boolean(true) {
            vm.raw_set(self.preload, canonical, self.loader)?;
            return vm.call(raw, &[canonical]);
        }
        vm.raw_set(self.preload, path, self.loader)?;
        if team_module == Value::Boolean(false) {
            self.state.borrow().get_bot_called.set(true);
            return vm.call(raw, &[path]);
        }
        if vm.raw_get(self.loaded, path)? != Value::Nil {
            return vm.call(raw, &[path]);
        }
        // Team hooks commonly publish state through a utility module. A module loaded
        // by one of those hooks is reusable by seats unless it read a current bot.
        let parent_captured = self.state.borrow().get_bot_called.replace(false);
        let result = vm.call(raw, &[path]);
        let captured = self.state.borrow().get_bot_called.get();
        self.state
            .borrow()
            .get_bot_called
            .set(parent_captured || captured);
        if result.is_ok() {
            if !captured && path != canonical {
                let value = vm.raw_get(self.loaded, path)?;
                if value != Value::Nil {
                    vm.raw_set(self.loaded, canonical, value)?;
                }
            }
            vm.raw_set(self.team_modules, canonical, Value::Boolean(!captured))?;
        }
        result
    }
}

fn package_subtable(lua: &mut Lua, package: TableId, name: &[u8]) -> Result<TableId, BindingError> {
    let key = lua.string(name)?;
    let Value::Table(table) = lua.vm().raw_get(package, key)? else {
        return Err(BindingError::Configuration(
            "package subtable is unavailable",
        ));
    };
    lua.pin(Value::Table(table))?;
    Ok(table)
}

fn prepare(lua: &mut Lua, chunks: TableId, name: &str, bytes: &[u8]) -> Result<(), BindingError> {
    let chunk = match lua.load(name, bytes) {
        Ok(chunk) => chunk,
        Err(Error::Syntax { message, .. }) => lua.string(message.as_bytes())?,
        Err(error) => return Err(error.into()),
    };
    lua.pin(chunk)?;
    let key = lua.string(name.as_bytes())?;
    lua.vm().raw_set(chunks, key, chunk)?;
    lua.unpin(chunk)?;
    Ok(())
}

fn dispatch(vm: &mut Vm, args: Args, chunks: TableId) -> Result<usize, LuaError> {
    let argument = vm.arg(args, 0);
    let Some(path) = vm.bytes(argument) else {
        return Err(vm.error("prepared module name expected"));
    };
    if path.len() > luagee::ModuleName::MAX_LENGTH {
        return Err(vm.error("prepared module name is too long"));
    }
    let Ok(path) = std::str::from_utf8(path) else {
        return Err(vm.error("invalid prepared module name"));
    };
    let path = unscoped(path).as_bytes().to_vec();
    vm.charge_fuel(8 + path.len() as u64 / 8)?;
    let chunk = vm.raw_get_field(chunks, &path)?;
    let result = execute(vm, chunk, &[argument])?;
    vm.results(&result)
}

fn execute(vm: &mut Vm, chunk: Value, args: &[Value]) -> Result<Vec<Value>, LuaError> {
    if !matches!(chunk, Value::Function(_)) {
        let length = vm.bytes(chunk).map_or(0, <[u8]>::len);
        vm.charge_fuel(1 + length as u64 / 8)?;
        let message = vm
            .bytes(chunk)
            .unwrap_or(b"prepared module not found")
            .to_vec();
        return Err(vm.error(message));
    }
    let function = vm.instantiate_chunk(chunk)?;
    vm.call(function, args)
}
