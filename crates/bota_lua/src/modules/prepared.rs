//! The immutable native source bank is compiled once at setup. Module execution remains metered.

use std::{cell::Cell, rc::Rc};

use luagee::{Args, Error, Lua, LuaError, TableId, Value, Vm};

use crate::BindingError;

use super::{Sources, unscoped};

#[derive(Clone)]
pub(super) struct Prepared {
    chunks: TableId,
    preload: TableId,
    loaded: TableId,
    loader: Value,
    team_modules: TableId,
    captured_bot: Rc<Cell<bool>>,
}

impl Prepared {
    pub(super) fn new(lua: &mut Lua, sources: &Sources) -> Result<Self, BindingError> {
        let chunks = lua.vm().new_table()?;
        lua.pin(Value::Table(chunks))?;
        let Value::Table(package) = lua.global("package")? else {
            return Err(BindingError::Configuration("package table is unavailable"));
        };
        let preload = lua.string(b"preload")?;
        let Value::Table(preload) = lua.vm().raw_get(package, preload)? else {
            return Err(BindingError::Configuration(
                "module preload table is unavailable",
            ));
        };
        lua.pin(Value::Table(preload))?;
        let loaded = lua.string(b"loaded")?;
        let Value::Table(loaded) = lua.vm().raw_get(package, loaded)? else {
            return Err(BindingError::Configuration(
                "module loaded table is unavailable",
            ));
        };
        lua.pin(Value::Table(loaded))?;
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
        let loader = lua.function(
            "prepared_module",
            Rc::new(move |vm, args| dispatch(vm, args, chunks)),
        )?;
        lua.pin(loader)?;
        let team_modules = lua.vm().new_table()?;
        lua.pin(Value::Table(team_modules))?;
        let captured_bot = track_get_bot(lua)?;
        Ok(Self {
            chunks,
            preload,
            loaded,
            loader,
            team_modules,
            captured_bot,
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
            self.captured_bot.set(true);
            return vm.call(raw, &[path]);
        }
        if vm.raw_get(self.loaded, path)? != Value::Nil {
            return vm.call(raw, &[path]);
        }
        let parent_captured = self.captured_bot.replace(false);
        let result = vm.call(raw, &[path]);
        let captured = self.captured_bot.get();
        self.captured_bot.set(parent_captured || captured);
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

// Team hooks commonly publish state through a utility module. A module loaded
// by one of those hooks is reusable by seats unless it read a current bot.
fn track_get_bot(lua: &mut Lua) -> Result<Rc<Cell<bool>>, BindingError> {
    let function = lua.global("GetBot")?;
    lua.pin(function)?;
    let captured = Rc::new(Cell::new(false));
    let tracked = captured.clone();
    let get_bot = lua.function(
        "GetBot",
        Rc::new(move |vm, _| {
            tracked.set(true);
            let values = vm.call(function, &[])?;
            vm.results(&values)
        }),
    )?;
    lua.set_global("GetBot", get_bot)?;
    Ok(captured)
}

fn prepare(lua: &mut Lua, chunks: TableId, name: &str, bytes: &[u8]) -> Result<(), BindingError> {
    const PREFIX: &[u8] = b"return function(...) ";
    const SUFFIX: &[u8] = b"\nend";
    let source = [PREFIX, bytes, SUFFIX].concat();
    let factory = match lua.load(name, &source) {
        Ok(factory) => factory,
        Err(Error::Syntax { message, .. }) => lua.string(message.as_bytes())?,
        Err(error) => return Err(error.into()),
    };
    lua.pin(factory)?;
    let key = lua.string(name.as_bytes())?;
    lua.vm().raw_set(chunks, key, factory)?;
    lua.unpin(factory)?;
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
    let key = vm.new_string(&path)?;
    let chunk = vm.raw_get(chunks, key)?;
    let result = execute(vm, chunk, &[argument])?;
    vm.results(&result)
}

fn execute(vm: &mut Vm, factory: Value, args: &[Value]) -> Result<Vec<Value>, LuaError> {
    if !matches!(factory, Value::Function(_)) {
        let length = vm.bytes(factory).map_or(0, <[u8]>::len);
        vm.charge_fuel(1 + length as u64 / 8)?;
        let message = vm
            .bytes(factory)
            .unwrap_or(b"prepared module not found")
            .to_vec();
        return Err(vm.error(message));
    }
    let function = vm
        .call(factory, &[])?
        .first()
        .copied()
        .ok_or_else(|| vm.error("module factory returned no chunk"))?;
    vm.call(function, args)
}
