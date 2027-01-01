//! Bounded, opt-in embedding measurements. None of these values are script inputs.
use serde::Serialize;
use std::sync::{Arc, Mutex, MutexGuard};

pub const MAX_API_NAMES: usize = 512;
const MAX_API_NAME_BYTES: usize = 64;
pub const MAX_RECORDED_TICKS: usize = 256;
#[derive(Clone, Debug)]
pub struct Histogram {
    buckets: [u64; 64],
    count: u64,
    min: Option<u64>,
    max: u64,
}
impl Default for Histogram {
    fn default() -> Self {
        Self {
            buckets: [0; 64],
            count: 0,
            min: None,
            max: 0,
        }
    }
}
impl Serialize for Histogram {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("Histogram", 6)?;
        state.serialize_field("buckets", self.buckets.as_slice())?;
        state.serialize_field("count", &self.count)?;
        state.serialize_field("max", &self.max)?;
        state.serialize_field("median", &self.percentile(50))?;
        state.serialize_field("min", &self.min)?;
        state.serialize_field("p99", &self.percentile(99))?;
        state.end()
    }
}
impl Histogram {
    pub fn record(&mut self, value: u64) {
        let index = if value == 0 {
            0
        } else {
            (64 - value.leading_zeros()) as usize
        };
        let index = index.min(63);
        self.buckets[index] = self.buckets[index].saturating_add(1);
        self.count = self.count.saturating_add(1);
        self.min = Some(self.min.map_or(value, |old| old.min(value)));
        self.max = self.max.max(value);
    }
    /// Percentiles are upper bounds of base-two buckets, not exact samples.
    pub fn percentile(&self, percent: u64) -> u64 {
        let rank = self
            .count
            .saturating_mul(percent.min(100))
            .div_ceil(100)
            .max(1);
        let mut seen: u64 = 0;
        for (index, count) in self.buckets.iter().enumerate() {
            seen = seen.saturating_add(*count);
            if seen >= rank {
                return if index == 63 {
                    u64::MAX
                } else {
                    (1u64 << index).saturating_sub(1)
                }
                .min(self.max);
            }
        }
        0
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct ApiCounter {
    pub name: &'static str,
    pub calls: u64,
    pub cpu_ns: u64,
}
/// Distinct undefined API-looking names; full tables and malformed names share one overflow count.
#[derive(Clone, Debug, Default, Serialize)]
pub struct UndefinedApiReads {
    /// Sorted by name, so a read finds its entry by binary search: the scan is not charged as fuel.
    pub names: Vec<UndefinedApiName>,
    pub other_reads: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UndefinedApiName {
    pub name: String,
    pub reads: u64,
}
impl UndefinedApiReads {
    pub(crate) const CAPACITY: usize = 128;
    pub(crate) const NAME_BYTES: usize = 64;
    pub(crate) fn record(&mut self, name: &[u8]) {
        if name.len() <= Self::NAME_BYTES
            && name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            match self
                .names
                .binary_search_by(|entry| entry.name.as_bytes().cmp(name))
            {
                Ok(found) => {
                    let entry = &mut self.names[found];
                    entry.reads = entry.reads.saturating_add(1);
                    return;
                }
                Err(at) if self.names.len() < Self::CAPACITY => {
                    let name = String::from_utf8(name.to_vec()).expect("ASCII");
                    self.names.insert(at, UndefinedApiName { name, reads: 1 });
                    return;
                }
                Err(_) => {}
            }
        }
        self.other_reads = self.other_reads.saturating_add(1);
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct TurnStatistics {
    pub tick: u32,
    pub fuel: u64,
    pub cpu_ns: u64,
    pub capture_ns: u64,
    pub handles_ns: u64,
    pub api_handles_ns: u64,
    pub api_cpu_ns: u64,
    #[serde(skip)]
    pub(crate) api_depth: u32,
    pub api: Vec<ApiCounter>,
    pub undefined_api_reads: UndefinedApiReads,
    /// Calls answered with the reference's rejection value (it logs an error and returns a
    /// sentinel) or left unanswered because the seat never observed the fact. Keyed
    /// `<API name>_<reason>`; the bounded name counter of `undefined_api_reads` is reused.
    pub declined_api_calls: UndefinedApiReads,
}
#[derive(Clone)]
pub(crate) struct SharedStatistics(Arc<Mutex<TurnStatistics>>);

impl SharedStatistics {
    #[cfg(test)]
    #[inline(always)]
    pub(crate) fn borrow(&self) -> MutexGuard<'_, TurnStatistics> {
        self.0
            .try_lock()
            .expect("non-reentrant TurnStatistics borrow")
    }

    #[inline(always)]
    pub(crate) fn borrow_mut(&self) -> MutexGuard<'_, TurnStatistics> {
        self.0
            .try_lock()
            .expect("non-reentrant TurnStatistics borrow")
    }
}

pub(crate) fn api_slot_for(statistics: &SharedStatistics, name: &'static str) -> usize {
    api_slot(&mut statistics.borrow_mut().api, name)
}

pub(crate) fn measure(
    stats: &SharedStatistics,
    index: usize,
    call: impl FnOnce() -> Result<usize, crate::engine::LuaError>,
) -> Result<usize, crate::engine::LuaError> {
    let (handles_before, outer) = {
        let mut data = stats.borrow_mut();
        let outer = data.api_depth == 0;
        data.api_depth += 1;
        (data.handles_ns, outer)
    };
    let start = wall_now();
    let result = call();
    let elapsed = wall_now().saturating_sub(start);
    let mut data = stats.borrow_mut();
    data.api_depth -= 1;
    if outer {
        data.api_cpu_ns = data.api_cpu_ns.saturating_add(elapsed);
        data.api_handles_ns = data
            .api_handles_ns
            .saturating_add(data.handles_ns.saturating_sub(handles_before));
    }
    data.api[index].calls = data.api[index].calls.saturating_add(1);
    data.api[index].cpu_ns = data.api[index].cpu_ns.saturating_add(elapsed);
    result
}

pub(crate) fn instrument<F>(
    statistics: Option<&SharedStatistics>,
    name: &'static str,
    function: F,
) -> crate::engine::HostFunction
where
    F: Fn(&mut crate::engine::Vm, crate::engine::Args) -> Result<usize, crate::engine::LuaError>
        + Send
        + Sync
        + 'static,
{
    let Some(stats) = statistics.cloned() else {
        return Arc::new(function);
    };
    let index = api_slot_for(&stats, name);
    Arc::new(move |vm, args| measure(&stats, index, || function(vm, args)))
}
fn api_slot(api: &mut Vec<ApiCounter>, name: &'static str) -> usize {
    if api.is_empty() {
        api.push(ApiCounter {
            name: "other",
            calls: 0,
            cpu_ns: 0,
        });
    }
    if name.len() > MAX_API_NAME_BYTES {
        0
    } else if let Some(index) = api.iter().position(|entry| entry.name == name) {
        index
    } else if api.len() < MAX_API_NAMES {
        api.push(ApiCounter {
            name,
            calls: 0,
            cpu_ns: 0,
        });
        api.len() - 1
    } else {
        0
    }
}
pub(crate) fn collector() -> SharedStatistics {
    let mut stats = TurnStatistics::default();
    api_slot(&mut stats.api, "other");
    SharedStatistics(Arc::new(Mutex::new(stats)))
}
#[cfg(test)]
thread_local! { static INJECTED_CPU: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) }; }
fn clock_now(monotonic: bool) -> u64 {
    #[cfg(test)]
    if let Some(now) = INJECTED_CPU.with(std::cell::Cell::get) {
        return now;
    }
    // The systems whose clock of a thread's CPU time `rustix` reads; NetBSD and illumos are not among them.
    #[cfg(all(
        feature = "native",
        any(target_os = "linux", target_os = "freebsd", target_vendor = "apple")
    ))]
    {
        let id = if monotonic {
            rustix::time::ClockId::Monotonic
        } else {
            rustix::time::ClockId::ThreadCPUTime
        };
        let time = rustix::time::clock_gettime(id);
        (time.tv_sec as u64)
            .saturating_mul(1_000_000_000)
            .saturating_add(time.tv_nsec as u64)
    }
    #[cfg(not(all(
        feature = "native",
        any(target_os = "linux", target_os = "freebsd", target_vendor = "apple")
    )))]
    {
        let _ = monotonic;
        0
    }
}
pub fn cpu_now() -> u64 {
    clock_now(false)
}
/// The monotonic clock of the per-call timers. The thread's CPU clock is a system call on Linux,
/// as dear as a cheap API call itself; this one is read in user space. A turn's call and handle
/// times are brought back to CPU time by [`TurnStatistics::scale_to_cpu_time`].
pub(crate) fn wall_now() -> u64 {
    clock_now(true)
}

pub(crate) struct HandleTimer(Option<(SharedStatistics, u64)>);
impl HandleTimer {
    pub fn new(stats: &Option<SharedStatistics>) -> Self {
        Self(stats.as_ref().map(|stats| (stats.clone(), wall_now())))
    }
}
impl Drop for HandleTimer {
    fn drop(&mut self) {
        if let Some((stats, start)) = &self.0 {
            let elapsed = wall_now().saturating_sub(*start);
            let mut data = stats.borrow_mut();
            data.handles_ns = data.handles_ns.saturating_add(elapsed);
        }
    }
}
#[derive(Debug, Default, Serialize)]
pub struct TickList {
    pub total: u64,
    pub ticks: Vec<u32>,
    #[serde(skip)]
    recent: [Option<u32>; 4],
    #[serde(skip)]
    next: usize,
}
impl TurnStatistics {
    /// Scales the call and handle times, read on the monotonic clock, by the share of the turn's
    /// wall time its thread spent on the CPU: time it was descheduled is spread evenly over the
    /// script and the calls, so the parts still add up to the turn's CPU time.
    pub(crate) fn scale_to_cpu_time(&mut self, wall_ns: u64) {
        if wall_ns <= self.cpu_ns {
            return;
        }
        let scale =
            |ns: u64| (u128::from(ns) * u128::from(self.cpu_ns) / u128::from(wall_ns)) as u64;
        self.api_cpu_ns = scale(self.api_cpu_ns);
        self.api_handles_ns = scale(self.api_handles_ns);
        self.handles_ns = scale(self.handles_ns);
        for entry in &mut self.api {
            entry.cpu_ns = scale(entry.cpu_ns);
        }
        debug_assert!(self.api_cpu_ns <= self.cpu_ns);
    }
}

impl TickList {
    /// Coalesce late and script-failure discards for the bounded outstanding worker replies.
    pub fn record_once_recent(&mut self, tick: u32) {
        if self.recent.contains(&Some(tick)) {
            return;
        }
        self.recent[self.next] = Some(tick);
        self.next = (self.next + 1) % self.recent.len();
        self.record(tick);
    }
    pub fn record(&mut self, tick: u32) {
        self.total = self.total.saturating_add(1);
        if self.ticks.len() < MAX_RECORDED_TICKS {
            self.ticks.push(tick);
        }
    }
}
#[derive(Debug, Default, Serialize)]
pub struct RunStatistics {
    pub turns: u64,
    pub fuel: Histogram,
    pub cpu_ns: Histogram,
    pub capture_ns: Histogram,
    pub handles_ns: Histogram,
    pub api_ns: Histogram,
    pub script_ns: Histogram,
    pub api: Vec<ApiCounter>,
    pub undefined_api_reads: UndefinedApiReads,
    pub declined_api_calls: UndefinedApiReads,
    pub late: TickList,
    pub discarded: TickList,
    pub fuel_exhaustions: TickList,
    /// Failures of the turns whose orders were returned, as the match result counts them.
    pub script_failures: u64,
    /// Failures of the turns discarded because they finished past their deadline.
    pub discarded_script_failures: u64,
    pub first_error: Option<String>,
}
impl RunStatistics {
    pub fn failure(&mut self, error: &str) {
        self.script_failures = self.script_failures.saturating_add(1);
        if self.first_error.is_none() {
            self.first_error = Some(error.chars().take(1024).collect());
        }
    }
    pub fn record(&mut self, data: &TurnStatistics) {
        self.turns = self.turns.saturating_add(1);
        self.undefined_api_reads = data.undefined_api_reads.clone();
        self.declined_api_calls = data.declined_api_calls.clone();
        let api = data.api_cpu_ns.saturating_sub(data.api_handles_ns);
        self.fuel.record(data.fuel);
        self.cpu_ns
            .record(data.cpu_ns.saturating_add(data.capture_ns));
        self.capture_ns.record(data.capture_ns);
        self.handles_ns.record(data.handles_ns);
        self.api_ns.record(api);
        self.script_ns.record(
            data.cpu_ns
                .saturating_sub(api)
                .saturating_sub(data.handles_ns),
        );
        api_slot(&mut self.api, "other");
        for entry in &data.api {
            let at = api_slot(&mut self.api, entry.name);
            let old = &mut self.api[at];
            old.calls = old.calls.saturating_add(entry.calls);
            old.cpu_ns = old.cpu_ns.saturating_add(entry.cpu_ns);
        }
    }
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub fn write_atomic(
        &self,
        path: &std::path::Path,
        keys: crate::Keys,
        result: serde_json::Value,
    ) -> std::io::Result<()> {
        use std::io::Write;
        let data = serde_json::json!({
            "hash_keys": keys.hash,
            "rng_seed": keys.random,
            "result": result,
            "statistics": self,
            "percentiles": {"fuel": &self.fuel, "cpu_ns": &self.cpu_ns},
        });
        crate::native::AtomicOutput::write_atomic(path, |file| {
            serde_json::to_writer(&mut *file, &data)?;
            file.write_all(b"\n")
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_turns_call_times_are_scaled_to_its_share_of_cpu_time() {
        let mut data = collector().borrow().clone();
        data.cpu_ns = 600;
        data.api_cpu_ns = 400;
        data.api_handles_ns = 100;
        data.handles_ns = 200;
        data.api[0].cpu_ns = 400;
        data.scale_to_cpu_time(800);
        assert_eq!(
            [
                data.api_cpu_ns,
                data.api_handles_ns,
                data.handles_ns,
                data.api[0].cpu_ns
            ],
            [300, 75, 150, 300]
        );
        data.scale_to_cpu_time(600);
        assert_eq!(
            data.api_cpu_ns, 300,
            "a turn never off the CPU keeps its times"
        );
    }

    #[cfg(all(
        feature = "native",
        any(target_os = "linux", target_os = "freebsd", target_vendor = "apple")
    ))]
    #[test]
    fn both_clocks_are_read_where_a_summary_reports_times() {
        assert!(cpu_now() > 0, "the thread ran to get here");
        assert!(wall_now() > 0, "the system started before the test");
    }

    #[test]
    fn api_timers_use_the_injected_thread_cpu_clock() {
        let stats = collector();
        let callback = instrument(Some(&stats), "GetTeam", |vm, _| {
            INJECTED_CPU.with(|clock| clock.set(Some(170)));
            vm.results(&[])
        });
        let mut lua = crate::engine::open_fallback(
            crate::SCRIPT_LIMITS,
            crate::Keys {
                hash: [1, 2],
                random: 3,
            },
        )
        .unwrap();
        let function = lua.function("clock_probe", callback).unwrap();
        INJECTED_CPU.with(|clock| clock.set(Some(100)));
        lua.call(function, &[]).unwrap();
        INJECTED_CPU.with(|clock| clock.set(None));
        assert_eq!(stats.borrow().api[1].calls, 1);
        assert_eq!(stats.borrow().api[1].cpu_ns, 70);
    }
    #[test]
    fn nested_and_external_handle_timers_partition_injected_cpu_exactly() {
        let stats = collector();
        INJECTED_CPU.with(|clock| clock.set(Some(0)));
        let outer = HandleTimer::new(&Some(stats.clone()));
        INJECTED_CPU.with(|clock| clock.set(Some(20)));
        drop(outer);
        let capture = stats.clone();
        let callback = instrument(Some(&stats), "GetBot", move |vm, _| {
            let inner = HandleTimer::new(&Some(capture.clone()));
            INJECTED_CPU.with(|clock| clock.set(Some(50)));
            drop(inner);
            INJECTED_CPU.with(|clock| clock.set(Some(60)));
            vm.results(&[])
        });
        let mut lua = crate::engine::open_fallback(
            crate::SCRIPT_LIMITS,
            crate::Keys {
                hash: [1, 2],
                random: 3,
            },
        )
        .unwrap();
        let function = lua.function("nested", callback).unwrap();
        lua.call(function, &[]).unwrap();
        INJECTED_CPU.with(|clock| clock.set(None));
        let mut data = stats.borrow().clone();
        data.cpu_ns = 100;
        data.capture_ns = 5;
        assert_eq!(data.api_handles_ns, 30);
        assert_eq!(data.api_cpu_ns, 40);
        assert_eq!(data.handles_ns, 50);
        let mut summary = RunStatistics::default();
        summary.record(&data);
        assert_eq!(
            summary.capture_ns.min.unwrap()
                + summary.handles_ns.min.unwrap()
                + summary.api_ns.min.unwrap()
                + summary.script_ns.min.unwrap(),
            105
        );
        assert_eq!(summary.script_ns.min, Some(40));
        assert_eq!(summary.api_ns.min, Some(10));
    }
    #[test]
    fn oversized_api_names_use_the_fixed_other_bucket() {
        let stats = collector();
        let name = Box::leak("x".repeat(513).into_boxed_str());
        let _callback = instrument(Some(&stats), name, |vm, _| vm.results(&[]));
        assert_eq!(stats.borrow().api.len(), 1);
        assert_eq!(stats.borrow().api[0].name, "other");
    }
    #[test]
    fn injected_samples_pin_histograms_and_bounded_diagnostics() {
        let mut stats = RunStatistics::default();
        for value in [0, 1, 2, 3, 4, 8, 1024, u64::MAX] {
            stats.record(&TurnStatistics {
                fuel: value,
                cpu_ns: value,
                ..Default::default()
            });
        }
        assert_eq!(stats.fuel.min, Some(0));
        assert_eq!(stats.fuel.percentile(50), 3);
        assert_eq!(stats.fuel.percentile(99), u64::MAX);
        for tick in 0..1000 {
            stats.late.record(tick);
            stats.failure("\"\\\n\0");
        }
        assert_eq!(stats.late.total, 1000);
        assert_eq!(stats.late.ticks.len(), 256);
        let text = serde_json::to_string(&stats).unwrap();
        assert!(text.contains("\\u0000"));
        assert_eq!(stats.first_error.as_deref(), Some("\"\\\n\0"));
        let expected_hist = serde_json::to_string(&serde_json::json!({
            "buckets": stats.fuel.buckets.as_slice(),
            "count": stats.fuel.count,
            "min": stats.fuel.min,
            "median": stats.fuel.percentile(50),
            "p99": stats.fuel.percentile(99),
            "max": stats.fuel.max,
        }))
        .unwrap();
        assert_eq!(serde_json::to_string(&stats.fuel).unwrap(), expected_hist);
    }
}

#[cfg(test)]
mod partition_tests {
    use super::*;
    #[test]
    fn handle_time_outside_an_api_still_partitions_the_turn() {
        let mut stats = RunStatistics::default();
        stats.record(&TurnStatistics {
            cpu_ns: 100,
            capture_ns: 40,
            handles_ns: 50,
            ..Default::default()
        });
        assert_eq!(
            stats.capture_ns.min.unwrap()
                + stats.handles_ns.min.unwrap()
                + stats.api_ns.min.unwrap()
                + stats.script_ns.min.unwrap(),
            stats.cpu_ns.min.unwrap()
        );
    }
    #[test]
    fn more_than_the_catalogue_capacity_uses_one_other_bucket() {
        let data = TurnStatistics {
            api: (0..MAX_API_NAMES + 10)
                .map(|i| ApiCounter {
                    name: Box::leak(format!("function_{i}").into_boxed_str()),
                    calls: 1,
                    cpu_ns: 0,
                })
                .collect(),
            ..Default::default()
        };
        let mut stats = RunStatistics::default();
        stats.record(&data);
        assert_eq!(stats.api.len(), MAX_API_NAMES);
        assert_eq!(
            stats.api.iter().map(|entry| entry.calls).sum::<u64>(),
            (MAX_API_NAMES + 10) as u64
        );
    }
}

#[cfg(test)]
#[test]
fn script_and_late_discards_of_one_turn_are_counted_once() {
    let mut ticks = TickList::default();
    ticks.record_once_recent(1);
    ticks.record_once_recent(2);
    ticks.record_once_recent(1);
    ticks.record_once_recent(2);
    assert_eq!(ticks.total, 2);
    assert_eq!(ticks.ticks, [1, 2]);
}
