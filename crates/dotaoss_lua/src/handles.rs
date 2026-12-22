//! Lua owns historical identities; host indexes never keep their tables alive.
#![expect(
    clippy::disallowed_types,
    reason = "point-lookup bijective handle indexes only; iteration order never exposed"
)]
use luagee::{LuaError, TableId, Value, Vm};
use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hash, Hasher},
    sync::{Arc, Mutex, Weak},
};

// Covers both indexes at their growth/shrink high-water marks.
// The small empty-map capacity is covered by the fixed host storage reserve.
const IDENTITY_STORAGE_BYTES: usize = 1024;

/// A lookup by handle. Scripts pass a handle with almost every call.
type Index<K, V> = HashMap<K, V, BuildHasherDefault<HandleHasher>>;

/// Multiplies the fields of a handle together. The host and the heap count handles up themselves, so
/// there is no chosen input to defend against.
#[derive(Clone, Copy, Default)]
struct HandleHasher(u64);

impl Hasher for HandleHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(byte.into());
        }
    }

    fn write_u32(&mut self, field: u32) {
        self.write_u64(field.into());
    }

    fn write_u64(&mut self, field: u64) {
        self.0 = (self.0 ^ field).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    /// A map takes the bucket from the low bits, and a product mixes best in its high ones.
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

struct Registry<I: Copy + Eq + Hash> {
    by_value: Index<I, TableId>,
    by_table: Index<TableId, I>,
}
struct Identity<I: Copy + Eq + Hash> {
    table: TableId,
    value: I,
    registry: Weak<Mutex<Registry<I>>>,
}
impl<I: Copy + Eq + Hash> Drop for Identity<I> {
    fn drop(&mut self) {
        let Some(registry) = self.registry.upgrade() else {
            return;
        };
        // Host allocation never collects or runs Lua. A witness is destroyed only at a
        // collector safe point, where no binding callback can hold an index borrow.
        let mut registry = registry.lock().unwrap_or_else(|e| e.into_inner());
        if registry.by_value.get(&self.value) == Some(&self.table) {
            registry.by_value.remove(&self.value);
        }
        registry.by_table.remove(&self.table);
        compact(&mut registry.by_value);
        compact(&mut registry.by_table);
    }
}
fn compact<K: Eq + Hash, V>(index: &mut Index<K, V>) {
    if index.capacity() > 16 && index.len().saturating_mul(4) < index.capacity() {
        index.shrink_to(index.len().saturating_mul(2).max(4));
    }
}

pub(crate) struct Identities<I: Copy + Eq + Hash> {
    registry: Arc<Mutex<Registry<I>>>,
}
impl<I: Copy + Eq + Hash + Send + Sync + 'static> Identities<I> {
    pub fn new() -> Self {
        Self {
            registry: Arc::new(Mutex::new(Registry {
                by_value: Index::default(),
                by_table: Index::default(),
            })),
        }
    }

    pub fn value(&self, value: Value) -> Option<I> {
        let Value::Table(table) = value else {
            return None;
        };
        self.registry
            .try_lock()
            .expect("non-reentrant identity registry lock")
            .by_table
            .get(&table)
            .copied()
    }

    pub fn table(&self, vm: &mut Vm, value: I) -> Result<Option<TableId>, LuaError> {
        let table = self
            .registry
            .try_lock()
            .expect("non-reentrant identity registry lock")
            .by_value
            .get(&value)
            .copied();
        let Some(table) = table else {
            return Ok(None);
        };
        // A table ID in host data is not a traced Lua reference. Validate it before reuse.
        match vm.raw_get(table, Value::Nil) {
            Ok(_) => Ok(Some(table)),
            Err(error @ LuaError::Limit(_)) => Err(error),
            Err(_) => Ok(None),
        }
    }

    /// Rebinds a handle table to `invalid`, a value no entity has, and stops naming it as the handle of its value:
    /// the next handle made for that value is a new table, and this one never names the value again.
    pub fn invalidate(&mut self, table: TableId, invalid: I) {
        let mut registry = self
            .registry
            .try_lock()
            .expect("non-reentrant identity registry lock");
        let registry = &mut *registry;
        let Some(value) = registry.by_table.get_mut(&table) else {
            return;
        };
        let previous = std::mem::replace(value, invalid);
        if registry.by_value.get(&previous) == Some(&table) {
            registry.by_value.remove(&previous);
        }
    }

    pub fn remember(
        &mut self,
        vm: &mut Vm,
        table: TableId,
        meta: TableId,
        value: I,
    ) -> Result<(), LuaError> {
        let identity = Identity {
            table,
            value,
            registry: Arc::downgrade(&self.registry),
        };
        // Match the pointer-sized witness charge (`size_of::<usize>() + IDENTITY_STORAGE_BYTES`)
        // so GC thresholds and fuel histograms remain identical across handle types.
        let retained = IDENTITY_STORAGE_BYTES
            .saturating_add(std::mem::size_of::<usize>())
            .saturating_sub(std::mem::size_of::<Identity<I>>());
        debug_assert_eq!(
            std::mem::size_of::<Identity<I>>() + retained,
            IDENTITY_STORAGE_BYTES + std::mem::size_of::<usize>()
        );
        let witness = vm.userdata(identity, None, retained)?;
        vm.raw_set_field(meta, b"__identity", witness)?;
        let mut registry = self
            .registry
            .try_lock()
            .expect("non-reentrant identity registry lock");
        registry.by_value.insert(value, table);
        registry.by_table.insert(table, value);
        Ok(())
    }
}

/// The handles the host keeps pinned, in the order they were pinned, with indexes both ways so
/// that resolving a handle or its table costs the same however many are pinned. Only the ordered
/// entries are ever iterated, so retirement stays independent of hashing.
pub(crate) struct Pinned<I: Copy + Eq + Hash> {
    entries: Vec<(I, TableId)>,
    by_value: Index<I, TableId>,
    by_table: Index<TableId, I>,
}
impl<I: Copy + Eq + Hash> Pinned<I> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            by_value: Index::default(),
            by_table: Index::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn table(&self, value: I) -> Option<TableId> {
        self.by_value.get(&value).copied()
    }

    pub fn value(&self, table: Value) -> Option<I> {
        let Value::Table(table) = table else {
            return None;
        };
        self.by_table.get(&table).copied()
    }

    pub fn push(&mut self, value: I, table: TableId) {
        assert!(self.by_value.insert(value, table).is_none(), "pinned twice");
        assert!(
            self.by_table.insert(table, value).is_none(),
            "table pinned twice"
        );
        self.entries.push((value, table));
        debug_assert_eq!(self.by_value.len(), self.entries.len());
    }

    /// Drops the entries `keep` refuses, as `swap_remove` would, and returns their tables.
    pub fn retire(&mut self, mut keep: impl FnMut(I) -> bool) -> Vec<TableId> {
        let mut retired = Vec::new();
        let mut index = 0;
        while index < self.entries.len() {
            let (value, table) = self.entries[index];
            if keep(value) {
                index += 1;
                continue;
            }
            self.entries.swap_remove(index);
            self.by_value.remove(&value);
            self.by_table.remove(&table);
            retired.push(table);
        }
        debug_assert_eq!(self.by_table.len(), self.entries.len());
        retired
    }
}

/// Recovers a witnessed table or creates one for a live handle. Publish it to the pinned
/// index only after its metatable, witness, and VM pin have all been installed.
pub(crate) fn recover_handle<I: Copy + Eq + Hash + Send + Sync + 'static>(
    vm: &mut Vm,
    pinned: &mut Pinned<I>,
    identities: &mut Identities<I>,
    id: I,
    tracked: bool,
    limit_error: &'static str,
    index_target: Value,
) -> Result<Value, LuaError> {
    let previous = identities.table(vm, id)?;
    if !tracked {
        return Ok(previous.map_or(Value::Nil, Value::Table));
    }
    if pinned.len() >= crate::state::MAX_HANDLES {
        return Err(vm.error(limit_error));
    }
    let table = if let Some(table) = previous {
        table
    } else {
        let table = vm.new_table()?;
        let meta = vm.new_table()?;
        vm.raw_set_field(meta, b"__index", index_target)?;
        vm.raw_set_field(meta, b"__metatable", Value::Boolean(false))?;
        vm.set_metatable(table, Some(meta))?;
        identities.remember(vm, table, meta, id)?;
        table
    };
    vm.pin(Value::Table(table))?;
    pinned.push(id, table);
    Ok(Value::Table(table))
}

#[cfg(test)]
mod tests {
    use super::*;
    use luagee::{Error, Limit, Limits, Lua};
    use std::hash::BuildHasher;

    use crate::test_support as support;

    #[test]
    fn handles_counted_up_spread_over_the_buckets_of_a_map() {
        let mut lua = Lua::new(Limits::DEFAULT, support::DEFAULT_KEYS).expect("vm");
        let build = BuildHasherDefault::<HandleHasher>::default();
        let mut buckets = std::collections::BTreeSet::new();
        for number in 0..512_u32 {
            let table = lua.vm().new_table().expect("table");
            buckets.insert((false, build.hash_one(table) % 1024));
            buckets.insert((true, build.hash_one(number) % 1024));
        }
        // Drawn at random, 512 numbers would meet 403 of 1024 buckets.
        assert!(buckets.len() > 2 * 380, "{} buckets", buckets.len());
    }

    #[test]
    fn pinned_handles_resolve_both_ways_and_retire_in_pinning_order() {
        let mut lua = Lua::new(Limits::DEFAULT, support::DEFAULT_KEYS).expect("vm");
        let tables: Vec<TableId> = (0..4)
            .map(|_| lua.vm().new_table().expect("table"))
            .collect();
        let mut pinned = Pinned::new();
        for (value, &table) in tables.iter().enumerate() {
            pinned.push(value as u32, table);
        }
        assert_eq!(pinned.len(), 4);
        assert_eq!(pinned.table(2), Some(tables[2]));
        assert_eq!(pinned.value(Value::Table(tables[3])), Some(3));
        assert_eq!(pinned.value(Value::Nil), None);
        let retired = pinned.retire(|value| value % 2 == 1);
        assert_eq!(retired, vec![tables[0], tables[2]]);
        assert_eq!(pinned.len(), 2);
        assert_eq!(pinned.table(0), None);
        assert_eq!(pinned.value(Value::Table(tables[2])), None);
        assert_eq!(pinned.table(3), Some(tables[3]));
        pinned.push(0, tables[0]);
        assert_eq!(pinned.value(Value::Table(tables[0])), Some(0));
    }

    #[test]
    fn fuel_failure_cannot_publish_a_handle_without_its_metatable() {
        use crate::{
            api,
            state::{Snapshot, State},
            vector,
        };
        use dotaoss_proto::{HeroId, SlotId, Team};
        for ability in [false, true] {
            for budget in 8..160 {
                let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
                let state = crate::api::Shared::new(State::new(
                    Team::Radiant,
                    &[crate::BotSeat {
                        slot: SlotId::of::<0>(),
                        hero: HeroId::SHADOW_FIEND,
                    }],
                ));
                state.borrow_mut().snapshot =
                    Some(Snapshot::capture(&sessions[0]).expect("snapshot"));
                let mut lua = Lua::new(Limits::DEFAULT, support::DEFAULT_KEYS).expect("vm");
                let vectors = vector::install(&mut lua).expect("vectors");
                api::install(&mut lua, state, vectors).expect("API");
                let drain = lua
                    .function(
                        "drain",
                        Arc::new(|vm, args| {
                            let amount = vm.check_integer(args, 0)?;
                            vm.charge_fuel(amount as u64)?;
                            Ok(0)
                        }),
                    )
                    .expect("drain callback");
                lua.set_global("drain", drain).expect("global");
                if ability {
                    lua.exec("prime", b"GetBot()").expect("prime unit handle");
                }
                lua.set_gc_stress(luagee::GcStress::Off);
                let expression = if ability {
                    "GetBot():GetAbilityByName('nevermore_shadowraze1'):GetName()"
                } else {
                    "GetBot():GetHealth()"
                };
                let source = format!(
                    "drain({});return {}",
                    Limits::DEFAULT.fuel_per_call - budget,
                    expression
                );
                let first = lua.exec("limited", source.as_bytes());
                if let Err(error) = first {
                    assert!(
                        matches!(error, Error::Limit(Limit::FuelPerCall)),
                        "budget={budget}, ability={ability}: {error}"
                    );
                }
                let recovered = lua
                    .exec("recover", format!("return {expression}").as_bytes())
                    .unwrap_or_else(|error| panic!("budget={budget}, ability={ability}: {error}"));
                if ability {
                    assert_eq!(
                        lua.bytes(recovered[0]),
                        Some(b"nevermore_shadowraze1".as_slice())
                    );
                } else {
                    assert!(matches!(recovered[0], Value::Number(value) if value>0.0));
                }
            }
        }
    }

    #[test]
    fn witness_allocation_failure_drops_host_data_without_borrowing_an_index() {
        let mut lua =
            Lua::new(Limits::DEFAULT.with_memory(1 << 20), support::DEFAULT_KEYS).expect("vm");
        let table = lua.vm().new_table().expect("table");
        let meta = lua.vm().new_table().expect("metatable");
        lua.pin(Value::Table(table)).expect("root table");
        lua.pin(Value::Table(meta)).expect("root metatable");
        // Trusted setup allocations do not collect, so consume their bounded headroom.
        for _ in 0..2048 {
            if lua.vm().userdata((), None, 1024).is_err() {
                break;
            }
        }
        let mut exhausted = false;
        for _ in 0..2048 {
            match lua.vm().userdata((), None, 0) {
                Ok(_) => {}
                Err(LuaError::Limit(Limit::Memory)) => {
                    exhausted = true;
                    break;
                }
                Err(error) => panic!("unexpected setup error: {error:?}"),
            }
        }
        assert!(exhausted, "the setup allocation headroom was consumed");
        let mut identities = Identities::new();
        let error = identities
            .remember(lua.vm(), table, meta, 7u32)
            .expect_err("witness cannot fit");
        assert!(matches!(error, LuaError::Limit(Limit::Memory)));
        assert_eq!(identities.value(Value::Table(table)), None);
        assert_eq!(
            identities.table(lua.vm(), 7).expect("empty identity index"),
            None
        );
    }
}
