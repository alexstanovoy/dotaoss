//! The immutable native source bank is compiled once at setup. Module execution remains metered.

use std::sync::Arc;

use crate::engine::{Args, Error, Lua, LuaError, TableId, Value, Vm};

use crate::BindingError;

use super::Sources;

#[derive(Clone)]
pub(super) struct Prepared {
    chunks: TableId,
    preload: TableId,
    loader: Value,
}

impl Prepared {
    pub(super) fn new(lua: &mut Lua, sources: &Sources) -> Result<Self, BindingError> {
        let chunks = lua.vm().new_table()?;
        lua.pin(Value::Table(chunks))?;
        let Value::Table(package) = lua.global("package")? else {
            return Err(BindingError::Configuration("package table is unavailable"));
        };
        let preload = package_subtable(lua, package, b"preload")?;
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
                BindingError::Lua(Error::Limit(crate::engine::Limit::ModuleSize))
            )
        {
            return Err(error);
        }
        let loader = lua.function(
            "prepared_module",
            Arc::new(move |vm, args| dispatch(vm, args, chunks)),
        )?;
        lua.pin(loader)?;
        Ok(Self {
            chunks,
            preload,
            loader,
        })
    }

    pub(super) fn load(
        &self,
        vm: &mut Vm,
        raw: Value,
        cached: bool,
        path: Value,
    ) -> Result<Vec<Value>, LuaError> {
        let chunk = vm.raw_get(self.chunks, path)?;
        if chunk == Value::Nil {
            return vm.call(raw, &[path]);
        }
        if !cached {
            return execute(vm, chunk, &[]);
        }
        // A Workshop team has one package.loaded, including modules that call GetBot.
        vm.raw_set(self.preload, path, self.loader)?;
        vm.call(raw, &[path])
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
    if path.len() > crate::engine::ModuleName::MAX_LENGTH {
        return Err(vm.error("prepared module name is too long"));
    }
    if std::str::from_utf8(path).is_err() {
        return Err(vm.error("invalid prepared module name"));
    }
    let len = path.len();
    vm.charge_fuel(8 + len as u64 / 8)?;
    let chunk = vm.raw_get(chunks, argument)?;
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
