//! Bounded source storage. Scripts see logical module names; loading performs no I/O.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::engine::{Args, Limits, Loader, Lua, LuaError, ModuleName, Value, Vm};

mod prepared;

use crate::BindingError;

const BANK_OVERHEAD: usize = 1024;
const ENTRY_OVERHEAD: usize = 2048;

/// Builds a module bank before installing it in a team. Installation makes the bank immutable.
/// `bots/` addresses pack modules, `game/` runtime modules, and bare names address the pack.
#[derive(Clone, Debug)]
pub struct ModuleBank {
    sources: BTreeMap<String, Vec<u8>>,
    activity_profiles: BTreeMap<String, dotaoss_bot_sdk::ActivityProfile>,
    limits: Limits,
    source_bytes: usize,
    max_source: usize,
    retained_bytes: usize,
    prepare: bool,
}

impl ModuleBank {
    pub fn new(limits: Limits) -> Self {
        Self {
            sources: BTreeMap::new(),
            activity_profiles: BTreeMap::new(),
            limits,
            source_bytes: 0,
            max_source: 0,
            retained_bytes: BANK_OVERHEAD,
            prepare: false,
        }
    }

    /// Enables Workshop module normalization and extended Workshop API bindings.
    pub fn prepare_workshop(&mut self) {
        self.prepare = true;
    }

    /// Supplies trusted local model timing before scripts start. No script can change it.
    pub fn set_activity_profile(
        &mut self,
        unit: &str,
        profile: dotaoss_bot_sdk::ActivityProfile,
    ) -> Result<(), BindingError> {
        if unit.is_empty()
            || unit.len() > 256
            || !unit.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(BindingError::Configuration("invalid activity profile key"));
        }
        if self.activity_profiles.contains_key(unit) || self.activity_profiles.len() >= 1024 {
            return Err(BindingError::Configuration(
                "activity profile count limit exceeded",
            ));
        }
        let periods = [
            profile.idle_ms,
            profile.rare_idle_ms,
            profile.run_ms,
            profile.flail_ms,
            profile.stunned_ms,
            profile.die_ms,
            profile.spawn_ms,
        ];
        if periods
            .into_iter()
            .chain(profile.channel_ms)
            .flatten()
            .any(|ms| ms > 600_000)
        {
            return Err(BindingError::Configuration(
                "activity profile duration is out of range",
            ));
        }
        let bytes = self
            .retained_bytes
            .checked_add(ENTRY_OVERHEAD + unit.len())
            .ok_or(BindingError::Configuration(
                "activity profile storage limit exceeded",
            ))?;
        if bytes > self.limits.memory {
            return Err(BindingError::Configuration(
                "activity profile storage limit exceeded",
            ));
        }
        self.activity_profiles.insert(unit.to_owned(), profile);
        self.retained_bytes = bytes;
        Ok(())
    }

    /// Copies source only after checking its canonical name and every storage bound.
    pub fn insert(&mut self, name: &str, source: &[u8]) -> Result<(), BindingError> {
        let name: ModuleName = name
            .parse()
            .map_err(|_| BindingError::Configuration("invalid module name"))?;
        self.insert_key(key_str(&name.to_string()), source)
    }

    #[cfg(feature = "native")]
    pub(crate) fn insert_file(
        &mut self,
        root: &str,
        name: &ModuleName,
        source: &[u8],
    ) -> Result<(), BindingError> {
        self.insert_key(format!("{root}/{name}"), source)
    }

    #[cfg(all(test, feature = "native", unix))]
    pub(crate) fn sources(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.sources
    }

    fn insert_key(&mut self, key: String, source: &[u8]) -> Result<(), BindingError> {
        if self.sources.contains_key(&key) {
            return Err(BindingError::Configuration("duplicate module name"));
        }
        if self.sources.len() >= self.limits.module_count as usize {
            return Err(BindingError::Configuration("module count limit exceeded"));
        }
        if source.len() > self.limits.module_size {
            return Err(BindingError::Configuration("module source limit exceeded"));
        }
        let source_bytes =
            self.source_bytes
                .checked_add(source.len())
                .ok_or(BindingError::Configuration(
                    "total module source limit exceeded",
                ))?;
        if source_bytes > self.limits.scripts_size {
            return Err(BindingError::Configuration(
                "total module source limit exceeded",
            ));
        }
        let retained_bytes = self
            .retained_bytes
            .checked_add(ENTRY_OVERHEAD)
            .and_then(|bytes| bytes.checked_add(source.len()))
            .ok_or(BindingError::Configuration("module storage limit exceeded"))?;
        if retained_bytes > self.limits.memory {
            return Err(BindingError::Configuration("module storage limit exceeded"));
        }
        self.sources.insert(key, source.to_vec());
        self.source_bytes = source_bytes;
        self.retained_bytes = retained_bytes;
        self.max_source = self.max_source.max(source.len());
        Ok(())
    }

    pub(crate) fn freeze(self, limits: Limits) -> Result<Arc<Sources>, BindingError> {
        if self.sources.len() > limits.module_count as usize
            || self.source_bytes > limits.scripts_size
            || self.max_source > limits.module_size
        {
            return Err(BindingError::Configuration(
                "module bank exceeds team limits",
            ));
        }
        // A loader's returned Vec may stay live across nested module execution. Fund all possible simultaneous
        // copies, including the last load refused by a source/count limit, before scripts can invoke the loader.
        let by_bytes = limits.scripts_size.checked_add(self.max_source);
        let by_count = (limits.module_count as usize)
            .checked_add(1)
            .and_then(|count| count.checked_mul(self.max_source));
        let copies = by_bytes
            .zip(by_count)
            .map(|(bytes, count)| bytes.min(count))
            .ok_or(BindingError::Configuration("module copy budget overflow"))?;
        let retained_bytes = self
            .retained_bytes
            .checked_add(copies)
            .ok_or(BindingError::Configuration("module copy budget overflow"))?;
        if retained_bytes > limits.memory {
            return Err(BindingError::Configuration("module storage limit exceeded"));
        }
        #[cfg(feature = "aot")]
        let fingerprint = crate::aot_host_spec::fingerprint_sources(
            self.sources.iter().map(|(k, v)| (k.as_str(), v.as_slice())),
        );
        Ok(Arc::new(Sources {
            sources: self.sources,
            activity_profiles: Arc::new(self.activity_profiles),
            retained_bytes,
            prepare: self.prepare,
            #[cfg(feature = "aot")]
            fingerprint,
        }))
    }
}

#[derive(Debug)]
pub(crate) struct Sources {
    sources: BTreeMap<String, Vec<u8>>,
    pub activity_profiles: Arc<BTreeMap<String, dotaoss_bot_sdk::ActivityProfile>>,
    pub retained_bytes: usize,
    pub prepare: bool,
    #[cfg(feature = "aot")]
    pub fingerprint: [u8; 32],
}

impl Sources {
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.sources
            .get(name)
            .map(Vec::as_slice)
            .or_else(|| match name {
                "game/botsinit" => Some(include_bytes!("runtime/botsinit.lua").as_slice()),
                "game/dkjson" => Some(include_bytes!("runtime/dkjson.lua").as_slice()),
                _ => None,
            })
    }
}

pub(crate) struct MemoryLoader(pub Arc<Sources>);

impl Loader for MemoryLoader {
    fn load(&mut self, module: &ModuleName) -> Option<Vec<u8>> {
        let path = module.to_string();
        self.0.get(unscoped(&path)).map(<[u8]>::to_vec)
    }
}

fn unscoped(path: &str) -> &str {
    match path.split_once('/') {
        Some((scope, name)) if scope.starts_with("_seat") => name,
        _ => path,
    }
}

fn key_str(name: &str) -> String {
    if name.starts_with("bots/") || name.starts_with("game/") {
        name.to_owned()
    } else {
        format!("bots/{name}")
    }
}

// Scope sent to Luagee as part of its memoization key. The interpreter continues
// to meter actual loads, compile work, executed instructions and cache memory.
#[derive(Clone)]
pub(crate) struct ModuleScope(Arc<AtomicU8>);

const NO_SLOT: u8 = u8::MAX;

impl Default for ModuleScope {
    fn default() -> Self {
        Self(Arc::new(AtomicU8::new(NO_SLOT)))
    }
}

impl ModuleScope {
    pub(crate) fn set(&self, slot: Option<dotaoss_proto::SlotId>) {
        self.0
            .store(slot.map_or(NO_SLOT, |slot| slot.index()), Ordering::Relaxed);
    }

    fn get(&self) -> Option<u8> {
        let raw = self.0.load(Ordering::Relaxed);
        (raw != NO_SLOT).then_some(raw)
    }

    fn store_raw(&self, slot: Option<u8>) {
        self.0.store(slot.unwrap_or(NO_SLOT), Ordering::Relaxed);
    }

    pub(crate) fn install(&self, lua: &mut Lua, sources: Arc<Sources>) -> Result<(), BindingError> {
        let prepared = if sources.prepare {
            Some(prepared::Prepared::new(lua, &sources)?)
        } else {
            lua.set_loader(MemoryLoader(sources));
            None
        };
        for name in ["require", "dofile"] {
            let raw = lua.global(name)?;
            lua.pin(raw)?;
            let scope = self.clone();
            let prepared = prepared.clone();
            let scoped = lua.function(
                name,
                Arc::new(move |vm, args| {
                    scope.load(vm, args, raw, name == "require", prepared.as_ref())
                }),
            )?;
            lua.set_global(name, scoped)?;
        }
        Ok(())
    }

    fn load(
        &self,
        vm: &mut Vm,
        args: Args,
        raw: Value,
        cached: bool,
        prepared: Option<&prepared::Prepared>,
    ) -> Result<usize, LuaError> {
        let original = vm.arg(args, 0);
        let Some(length) = vm.bytes(original).map(<[u8]>::len) else {
            return Err(vm.arg_error(args, 0, "module name expected"));
        };
        if length > ModuleName::MAX_LENGTH {
            return Err(vm.arg_error(args, 0, "module name is too long"));
        }
        vm.charge_fuel(1 + length as u64 / 8)?;
        let bytes = vm.bytes(original).expect("same script string");
        let Ok(text) = std::str::from_utf8(bytes) else {
            return Err(vm.arg_error(args, 0, "invalid module name"));
        };
        let text = text.strip_suffix(".lua").unwrap_or(text);
        let builtin = cached && matches!(text, "_G" | "package");
        let name: ModuleName = text
            .parse()
            .map_err(|error| vm.error(format!("bad module name: {error}")))?;
        if builtin {
            let result = vm.call(raw, &[original])?;
            return vm.results(&result);
        }
        let mut normalized = name.to_string();
        if cached && normalized.contains('.') {
            normalized = normalized
                .replace('.', "/")
                .parse::<ModuleName>()
                .map_err(|error| vm.error(format!("bad module name: {error}")))?
                .to_string();
        }
        let shared = normalized.starts_with("team/") || normalized.starts_with("game/");
        let canonical = normalized
            .strip_prefix("team/")
            .map_or_else(|| key_str(&normalized), |name| format!("bots/{name}"));
        let old = self.get();
        let scoped_path = old
            .filter(|_| prepared.is_none() && !shared && cached)
            .map(|slot| format!("_seat{slot}/{canonical}"));
        let path = vm.new_string(scoped_path.as_deref().unwrap_or(&canonical).as_bytes())?;
        if shared {
            self.store_raw(None);
        }
        let result = match prepared {
            Some(prepared) => prepared.load(vm, raw, cached, path),
            None => vm.call(raw, &[path]),
        };
        self.store_raw(old);
        vm.results(&result?)
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::{GcStress, Limits};
    use dotaoss_proto::{HeroId, SlotId, Team};

    use crate::{BotSeat, LuaTeam, ModuleBank, ScriptKind, test_support as support};

    #[test]
    fn prepared_require_shares_the_module_environment_and_dofile_reevaluates() {
        for stress in [GcStress::Incremental, GcStress::Full] {
            let (_, sessions) = support::local(&[Team::Radiant, Team::Dire, Team::Radiant]);
            let seats = [0, 2].map(|slot| BotSeat {
                slot: SlotId::new(slot).expect("slot"),
                hero: HeroId::SHADOW_FIEND,
            });
            let mut bank = ModuleBank::new(Limits::DEFAULT);
            bank.prepare_workshop();
            bank.insert(
                "env_isolated",
                br#"
                local bot = GetBot()
                local env = setmetatable({ tag = bot:GetPlayerID() }, { __index = _G })
                setfenv(1, env)
                local function read() return tag end
                return { read = read, name = ... }
                "#,
            )
            .expect("env module");
            bank.insert("broken_syntax", b"function (")
                .expect("syntax error module");
            let mut lua = LuaTeam::new(
                Team::Radiant,
                &seats,
                Limits::DEFAULT,
                support::DEFAULT_KEYS,
            )
            .expect("team");
            lua.set_modules(bank).expect("modules");
            for seat in seats {
                lua.add_script(
                    seat.slot,
                    ScriptKind::Takeover,
                    "seat_check",
                    br#"
                    local m = require('env_isolated')
                    local d = dofile('env_isolated')
                    function Think()
                        local id = GetBot():GetPlayerID()
                        assert(m.read() == 0, 'require must preserve the first seat environment')
                        assert(d.read() == id, 'dofile env leaked across seats')
                        assert(type(m.name) == 'string', 'chunk vararg missing')
                        local ok = pcall(require, 'broken_syntax')
                        assert(not ok, 'syntax error must fail require')
                        local ok2 = pcall(dofile, 'broken_syntax')
                        assert(not ok2, 'syntax error must fail dofile')
                    end
                    "#,
                )
                .expect("script");
            }
            lua.set_gc_stress(stress);
            let turn = lua.think(&sessions[0]).expect("turn");
            assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        }
    }
}
