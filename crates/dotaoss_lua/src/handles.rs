//! Lua owns historical identities; host indexes never keep their tables alive.
#![expect(
    clippy::disallowed_types,
    reason = "point-lookup bijective handle indexes only; iteration order never exposed"
)]
use crate::engine::{Keys, LuaError, TableId, Value, Vm};
use std::{
    collections::HashMap,
    hash::{BuildHasher, Hash, Hasher},
    sync::{Arc, Mutex, Weak},
};

// Covers both indexes at their growth/shrink high-water marks.
// The small empty-map capacity is covered by the fixed host storage reserve.
const IDENTITY_STORAGE_BYTES: usize = 1024;

/// A lookup by handle. Scripts pass a handle with almost every call.
type Index<K, V> = HashMap<K, V, HandleBuildHasher>;

/// A secret odd multiplier. Scripts choose which of their tables become handles by making others in between, so
/// they must not know which numbers share a bucket. As the multiplier the secret decides which do; mixed into
/// the numbers instead, it would move a pattern of theirs about and leave it a pattern.
#[derive(Clone, Copy)]
pub(crate) struct HandleBuildHasher(u64);

impl HandleBuildHasher {
    /// The same keys give the same buckets, in this run and in a replay of it.
    pub fn keyed(keys: Keys) -> Self {
        // Splitmix64's finalizer: a host may count its keys up, and a small multiplier spreads nothing.
        let mut mixed = (keys.hash[0] ^ keys.hash[1]).wrapping_add(0x9e37_79b9_7f4a_7c15);
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        Self((mixed ^ (mixed >> 31)) | 1)
    }
}

impl BuildHasher for HandleBuildHasher {
    type Hasher = HandleHasher;

    fn build_hasher(&self) -> HandleHasher {
        HandleHasher {
            multiplier: self.0,
            mixed: 0,
        }
    }
}

/// Multiplies the fields of a handle together, and folds the high half of each product onto the low one.
pub(crate) struct HandleHasher {
    multiplier: u64,
    mixed: u64,
}

impl Hasher for HandleHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(byte.into());
        }
    }

    fn write_u8(&mut self, field: u8) {
        self.write_u64(field.into());
    }

    fn write_u16(&mut self, field: u16) {
        self.write_u64(field.into());
    }

    fn write_u32(&mut self, field: u32) {
        self.write_u64(field.into());
    }

    fn write_u64(&mut self, field: u64) {
        let product = u128::from(self.mixed ^ field) * u128::from(self.multiplier);
        self.mixed = product as u64 ^ (product >> 64) as u64;
    }

    fn write_usize(&mut self, field: usize) {
        self.write_u64(field as u64);
    }

    /// A map takes the bucket from the low bits, and a product mixes best in its high ones.
    fn finish(&self) -> u64 {
        self.mixed.rotate_left(26)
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
    pub fn new(hasher: HandleBuildHasher) -> Self {
        Self {
            registry: Arc::new(Mutex::new(Registry {
                by_value: Index::with_hasher(hasher),
                by_table: Index::with_hasher(hasher),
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
    pub fn new(hasher: HandleBuildHasher) -> Self {
        Self {
            entries: Vec::new(),
            by_value: Index::with_hasher(hasher),
            by_table: Index::with_hasher(hasher),
        }
    }

    /// All of them, leaving none behind.
    pub fn take(&mut self) -> Self {
        let hasher = *self.by_table.hasher();
        std::mem::replace(self, Self::new(hasher))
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
    use crate::engine::{Error, Limit, Limits};
    use crate::test_support as support;

    #[test]
    fn handles_counted_up_spread_over_the_buckets_of_a_map() {
        let mut lua =
            crate::engine::open_fallback(Limits::DEFAULT, support::DEFAULT_KEYS).expect("vm");
        let build = HandleBuildHasher::keyed(support::DEFAULT_KEYS);
        let mut buckets = std::collections::BTreeSet::new();
        for number in 0..512_u32 {
            let table = lua.vm().new_table().expect("table");
            buckets.insert((false, build.hash_one(table) % 1024));
            buckets.insert((true, build.hash_one(number) % 1024));
        }
        // Drawn at random, 512 numbers would meet 403 of 1024 buckets.
        assert!(buckets.len() > 2 * 380, "{} buckets", buckets.len());
    }

    /// Keys as a host may count them up.
    fn counted_keys(number: u64) -> Keys {
        Keys {
            hash: [number, 0],
            random: 0,
        }
    }

    /// The bucket among 1024 of a script's table by its place in the heap, in the first interpreter of a process.
    fn bucket(keys: Keys, place: u64) -> u64 {
        HandleBuildHasher::keyed(keys).hash_one((1_u64 << 32 | place, 1_u64)) % 1024
    }

    #[test]
    fn equal_keys_give_every_table_the_same_bucket_and_other_keys_another() {
        let buckets = |number| -> Vec<u64> {
            let places = 0..1024;
            places.map(|at| bucket(counted_keys(number), at)).collect()
        };
        let first = buckets(1);
        assert_eq!(first, buckets(1));
        let moved = first.iter().zip(buckets(2)).filter(|(a, b)| *a != b);
        assert!(moved.count() > 1000, "one table in 1024 stays by chance");
    }

    /// A script that knows the function and not the keys picks 256 of its tables. At random they would meet 227
    /// buckets, whatever the keys.
    #[test]
    fn tables_picked_to_share_buckets_spread_out_under_keys_the_script_does_not_know() {
        let known = counted_keys(0);
        let crowd = |wanted: u64| (0..).filter(move |&place| bucket(known, place) == wanted);
        let one_bucket: Vec<u64> = crowd(0).take(256).collect();
        // All sums of eight powers of two: a secret XORed into the place gives the same places in another order.
        let bits = [0, 6, 7, 14, 15, 16, 17, 18];
        let sums = (0..256_u64).map(|picks| {
            let chosen = bits.iter().enumerate();
            chosen.map(|(at, bit)| (picks >> at & 1) << bit).sum()
        });
        let evenly = (0..256).map(|step| step * 4096);
        for (name, picked) in [
            ("one bucket", one_bucket),
            ("sums", sums.collect()),
            ("even steps", evenly.collect()),
        ] {
            for number in 1..=16 {
                let met: std::collections::BTreeSet<u64> = picked
                    .iter()
                    .map(|&place| bucket(counted_keys(number), place))
                    .collect();
                assert!(met.len() > 200, "{name}, keys {number}: {}", met.len());
            }
        }
    }

    #[test]
    fn every_width_of_a_field_is_one_multiplication() {
        let hash = |write: &dyn Fn(&mut HandleHasher)| {
            let mut hasher = HandleBuildHasher::keyed(support::DEFAULT_KEYS).build_hasher();
            write(&mut hasher);
            hasher.finish()
        };
        let expected = hash(&|hasher| hasher.write_u64(7));
        assert_eq!(hash(&|hasher| hasher.write_u8(7)), expected);
        assert_eq!(hash(&|hasher| hasher.write_u16(7)), expected);
        assert_eq!(hash(&|hasher| hasher.write_u32(7)), expected);
        assert_eq!(hash(&|hasher| hasher.write_usize(7)), expected);
    }

    #[test]
    fn pinned_handles_resolve_both_ways_and_retire_in_pinning_order() {
        let mut lua =
            crate::engine::open_fallback(Limits::DEFAULT, support::DEFAULT_KEYS).expect("vm");
        let tables: Vec<TableId> = (0..4)
            .map(|_| lua.vm().new_table().expect("table"))
            .collect();
        let mut pinned = Pinned::new(HandleBuildHasher::keyed(support::DEFAULT_KEYS));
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
                    support::DEFAULT_KEYS,
                ));
                state.borrow_mut().snapshot =
                    Some(Snapshot::capture(&sessions[0]).expect("snapshot"));
                let mut lua = crate::engine::open_fallback(Limits::DEFAULT, support::DEFAULT_KEYS)
                    .expect("vm");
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
                lua.set_gc_stress(crate::engine::GcStress::Off);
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
        let mut lua = crate::engine::open_fallback(
            Limits::DEFAULT.with_memory(1 << 20),
            support::DEFAULT_KEYS,
        )
        .expect("vm");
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
        let mut identities = Identities::new(HandleBuildHasher::keyed(support::DEFAULT_KEYS));
        let error =
            crate::engine::with_vm(&mut lua, |vm| identities.remember(vm, table, meta, 7u32))
                .expect_err("witness cannot fit");
        assert!(matches!(error, LuaError::Limit(Limit::Memory)));
        assert_eq!(identities.value(Value::Table(table)), None);
        assert_eq!(
            crate::engine::with_vm(&mut lua, |vm| identities.table(vm, 7))
                .expect("empty identity index"),
            None
        );
    }
}
