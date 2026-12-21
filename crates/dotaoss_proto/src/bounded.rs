//! Collections that refuse to grow past a bound while they are read.
//!
//! A byte of postcard can stand for an element many times its size in memory
//! (a missing item is one byte and about thirty in a `Vec<Option<ItemView>>`),
//! so a frame within [`MAX_PAYLOAD_LEN`](crate::MAX_PAYLOAD_LEN) could make a
//! reader allocate far more than its size before any check of the decoded
//! message ran. The fields of the wire types name their bound from
//! [`limits`](crate::limits) with `deserialize_with`, keep the type `Vec`, and
//! are refused before the first element is read when the sequence declares
//! more, or on the element past the bound when the format cannot say.

use core::fmt;
use core::marker::PhantomData;

use serde::de::{Deserialize, DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};

/// Bytes a sequence reserves up front at most: what a hostile length may make
/// a reader allocate before a single element has been read.
const RESERVE_BYTES: usize = 4096;

/// Reads a byte vector of at most `MAX` bytes, rejecting an oversized slice or sequence
/// before allocating past the bound.
pub(crate) fn bytes<'de, D: Deserializer<'de>, const MAX: usize>(
    deserializer: D,
) -> Result<Vec<u8>, D::Error> {
    struct BoundedBytes<const MAX: usize>;
    impl<'de, const MAX: usize> Visitor<'de> for BoundedBytes<MAX> {
        type Value = Vec<u8>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most {MAX} bytes")
        }
        fn visit_bytes<E: Error>(self, value: &[u8]) -> Result<Vec<u8>, E> {
            if value.len() > MAX {
                return Err(E::invalid_length(value.len(), &self));
            }
            Ok(value.to_vec())
        }
        fn visit_byte_buf<E: Error>(self, value: Vec<u8>) -> Result<Vec<u8>, E> {
            if value.len() > MAX {
                return Err(E::invalid_length(value.len(), &self));
            }
            Ok(value)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
            let declared = seq.size_hint();
            if let Some(len) = declared.filter(|len| *len > MAX) {
                return Err(A::Error::invalid_length(len, &self));
            }
            let mut out = Vec::with_capacity(declared.unwrap_or(0).min(RESERVE_BYTES));
            while let Some(byte) = seq.next_element::<u8>()? {
                if out.len() == MAX {
                    return Err(A::Error::invalid_length(MAX.saturating_add(1), &self));
                }
                if out.len() == out.capacity() {
                    let room = out.capacity().max(1).saturating_mul(2).min(MAX);
                    out.reserve_exact(room.saturating_sub(out.len()));
                }
                out.push(byte);
            }
            Ok(out)
        }
    }
    deserializer.deserialize_bytes(BoundedBytes::<MAX>)
}

/// Reads a UTF-8 string of at most `MAX` bytes, rejecting an oversized borrowed string before copying it.
pub(crate) fn string<'de, D: Deserializer<'de>, const MAX: usize>(
    deserializer: D,
) -> Result<String, D::Error> {
    struct Bounded<const MAX: usize>;
    impl<const MAX: usize> Visitor<'_> for Bounded<MAX> {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "a UTF-8 string of at most {MAX} bytes")
        }
        fn visit_str<E: Error>(self, value: &str) -> Result<String, E> {
            if value.len() > MAX {
                return Err(E::invalid_length(value.len(), &self));
            }
            Ok(value.to_owned())
        }
    }
    deserializer.deserialize_str(Bounded::<MAX>)
}

/// Reads a public seat name, rejecting an oversized borrowed string before copying it.
pub fn seat_name<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    string::<D, { crate::MAX_SHOWN_NAME_BYTES }>(deserializer)
}

/// A sequence of at most `MAX` elements: the type the bounded fields read
/// through.
struct Capped<T, const MAX: usize>(Vec<T>);

impl<'de, T: Deserialize<'de>, const MAX: usize> Deserialize<'de> for Capped<T, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Bound<T, const MAX: usize>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for Bound<T, MAX> {
            type Value = Vec<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a sequence of at most {MAX} elements")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
                let declared = seq.size_hint();
                if let Some(len) = declared.filter(|len| *len > MAX) {
                    return Err(A::Error::invalid_length(len, &self));
                }
                let room = RESERVE_BYTES
                    .checked_div(size_of::<T>().max(1))
                    .unwrap_or(0);
                let mut items = Vec::with_capacity(declared.unwrap_or(0).min(room));
                while let Some(item) = seq.next_element()? {
                    if items.len() == MAX {
                        return Err(A::Error::invalid_length(MAX.saturating_add(1), &self));
                    }
                    if items.len() == items.capacity() {
                        let room = items.capacity().max(1).saturating_mul(2).min(MAX);
                        items.reserve_exact(room.saturating_sub(items.len()));
                    }
                    items.push(item);
                }
                Ok(items)
            }
        }

        deserializer
            .deserialize_seq(Bound::<T, MAX>(PhantomData))
            .map(Capped)
    }
}

/// A `Vec` of at most `MAX` elements.
pub fn seq<'de, D, T, const MAX: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Capped::<T, MAX>::deserialize(deserializer).map(|capped| capped.0)
}

/// An optional `Vec` of at most `MAX` elements.
pub(crate) fn option_seq<'de, D, T, const MAX: usize>(
    deserializer: D,
) -> Result<Option<Vec<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<Capped<T, MAX>>::deserialize(deserializer).map(|capped| capped.map(|capped| capped.0))
}

/// An optional bounded sequence kept out of a large enum's common inline footprint.
#[expect(
    clippy::box_collection,
    reason = "the Vec header must stay outside EventKind to preserve the decoded batch budget"
)]
pub(crate) fn option_boxed_seq<'de, D, T, const MAX: usize>(
    deserializer: D,
) -> Result<Option<Box<Vec<T>>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    option_seq::<'de, D, T, MAX>(deserializer).map(|items| items.map(Box::new))
}

/// A `Vec` of at most `OUTER` keys, each with a vector of at most `INNER` elements.
pub(crate) fn pairs_of_seq<'de, D, K, T, const OUTER: usize, const INNER: usize>(
    deserializer: D,
) -> Result<Vec<(K, Vec<T>)>, D::Error>
where
    D: Deserializer<'de>,
    K: Deserialize<'de>,
    T: Deserialize<'de>,
{
    Capped::<(K, Capped<T, INNER>), OUTER>::deserialize(deserializer).map(|outer| {
        outer
            .0
            .into_iter()
            .map(|(key, inner)| (key, inner.0))
            .collect()
    })
}

/// A `Vec` of at most `OUTER` vectors of at most `INNER` elements each.
pub(crate) fn seq_of_seq<'de, D, T, const OUTER: usize, const INNER: usize>(
    deserializer: D,
) -> Result<Vec<Vec<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Capped::<Capped<T, INNER>, OUTER>::deserialize(deserializer)
        .map(|outer| outer.0.into_iter().map(|inner| inner.0).collect())
}

/// Additional heap bytes owned by a decoded [`EventKind`](crate::EventKind) beyond its inline size.
fn event_heap_bytes(event: &crate::EventKind) -> usize {
    use crate::{EntityId, EventKind, GoldAward};
    match event {
        EventKind::Died {
            awards,
            credited_hero,
            ..
        } => {
            let awards_bytes = awards.as_ref().map_or(0, |vec| {
                size_of::<Vec<GoldAward>>()
                    .saturating_add(vec.capacity().saturating_mul(size_of::<GoldAward>()))
            });
            let hero_bytes =
                usize::from(credited_hero.is_some()).saturating_mul(size_of::<EntityId>());
            awards_bytes.saturating_add(hero_bytes)
        }
        EventKind::AbilityCast { target, .. } => {
            usize::from(target.is_some()).saturating_mul(size_of::<EntityId>())
        }
        EventKind::ProjectileLaunched { source, target, .. } => usize::from(source.is_some())
            .saturating_add(usize::from(target.is_some()))
            .saturating_mul(size_of::<EntityId>()),
        EventKind::UnitSpawned { source, .. } => {
            usize::from(source.is_some()).saturating_mul(size_of::<EntityId>())
        }
        EventKind::Damaged { .. }
        | EventKind::Missed { .. }
        | EventKind::Healed { .. }
        | EventKind::LevelUp { .. }
        | EventKind::ItemBought { .. }
        | EventKind::StructureDestroyed { .. }
        | EventKind::Teleported { .. }
        | EventKind::Landed { .. }
        | EventKind::Captured { .. }
        | EventKind::ShrineActivated { .. }
        | EventKind::TreeFelled { .. }
        | EventKind::TreeGrew { .. }
        | EventKind::ItemUsed { .. }
        | EventKind::RuneSpawned { .. }
        | EventKind::RuneActivated { .. }
        | EventKind::RuneBottled { .. }
        | EventKind::RuneDenied { .. }
        | EventKind::LotusGrown { .. }
        | EventKind::LotusPlucked { .. }
        | EventKind::BossFell { .. }
        | EventKind::ItemDestroyed { .. }
        | EventKind::ItemTaken { .. }
        | EventKind::ItemPlaced { .. }
        | EventKind::BossRoared { .. }
        | EventKind::AttackLaunched { .. }
        | EventKind::GateWarped { .. }
        | EventKind::MegaCreeps { .. }
        | EventKind::BoughtBack { .. }
        | EventKind::RetiredItemState { .. }
        | EventKind::PositionDiscontinuity { .. }
        | EventKind::ProjectileEnded { .. }
        | EventKind::UnitRespawned { .. }
        | EventKind::UnitDeathPose { .. }
        | EventKind::ItemProc { .. } => 0,
    }
}

struct SkippedTicksBudget {
    remaining_events: usize,
    remaining_bytes: usize,
}

impl SkippedTicksBudget {
    fn new() -> Self {
        Self {
            remaining_events: crate::limits::MAX_EVENTS_PER_BATCH,
            remaining_bytes: crate::limits::MAX_DECODED_BYTES,
        }
    }

    fn charge_bytes<E: Error>(&mut self, bytes: usize) -> Result<(), E> {
        let Some(left) = self.remaining_bytes.checked_sub(bytes) else {
            return Err(E::custom("skipped_ticks exceeds decoded byte budget"));
        };
        self.remaining_bytes = left;
        Ok(())
    }

    fn grow_vec<T, E: Error>(
        &mut self,
        items: &mut Vec<T>,
        hard_limit: usize,
        declared: Option<usize>,
    ) -> Result<(), E> {
        let elem_bytes = size_of::<T>().max(1);
        let max_by_bytes = items
            .capacity()
            .saturating_add(self.remaining_bytes.checked_div(elem_bytes).unwrap_or(0));
        let hard_cap = hard_limit.min(max_by_bytes);
        if hard_cap <= items.len() {
            return Err(E::custom("skipped_ticks exceeds decoded byte budget"));
        }
        let mut target = items.capacity().max(1).saturating_mul(2).min(hard_cap);
        if let Some(len) = declared
            && len > items.len()
        {
            target = target.min(len);
        }
        target = target.max(items.len().saturating_add(1));
        let prev_cap = items.capacity();
        self.charge_bytes::<E>(target.saturating_sub(prev_cap).saturating_mul(elem_bytes))?;
        items.reserve_exact(target.saturating_sub(items.len()));
        let extra_cap = items.capacity().saturating_sub(target);
        if extra_cap > 0 {
            self.charge_bytes::<E>(extra_cap.saturating_mul(elem_bytes))?;
        }
        Ok(())
    }
}

#[cfg(all(test, kani))]
pub(crate) mod kani_support {
    use super::{RESERVE_BYTES, SkippedEventsSeed, SkippedTicksBudget};
    use serde::de::{DeserializeSeed, Deserializer, Error};

    pub(crate) const KANI_RESERVE_BYTES: usize = RESERVE_BYTES;

    pub(crate) struct BudgetHarness(SkippedTicksBudget);

    impl BudgetHarness {
        pub(crate) fn with_limits(remaining_events: usize, remaining_bytes: usize) -> Self {
            Self(SkippedTicksBudget {
                remaining_events,
                remaining_bytes,
            })
        }

        pub(crate) fn remaining_events(&self) -> usize {
            self.0.remaining_events
        }

        pub(crate) fn remaining_bytes(&self) -> usize {
            self.0.remaining_bytes
        }

        pub(crate) fn charge_bytes<E: Error>(&mut self, bytes: usize) -> Result<(), E> {
            self.0.charge_bytes::<E>(bytes)
        }

        pub(crate) fn grow_vec<T, E: Error>(
            &mut self,
            items: &mut Vec<T>,
            hard_limit: usize,
            declared: Option<usize>,
        ) -> Result<(), E> {
            self.0.grow_vec::<T, E>(items, hard_limit, declared)
        }

        pub(crate) fn decode_events<'de, D: Deserializer<'de>>(
            &mut self,
            deserializer: D,
        ) -> Result<Vec<crate::EventKind>, D::Error> {
            SkippedEventsSeed {
                budget: &mut self.0,
            }
            .deserialize(deserializer)
        }
    }
}

struct SkippedEventsSeed<'a> {
    budget: &'a mut SkippedTicksBudget,
}

impl<'de> DeserializeSeed<'de> for SkippedEventsSeed<'_> {
    type Value = Vec<crate::EventKind>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct SkippedEventsVisitor<'a> {
            budget: &'a mut SkippedTicksBudget,
        }

        impl<'de> Visitor<'de> for SkippedEventsVisitor<'_> {
            type Value = Vec<crate::EventKind>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    f,
                    "a sequence within {} remaining skipped-tick events and {} bytes",
                    self.budget.remaining_events, self.budget.remaining_bytes,
                )
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let elem_bytes = size_of::<crate::EventKind>().max(1);
                let declared = seq.size_hint();
                if let Some(len) = declared {
                    if len > self.budget.remaining_events {
                        return Err(A::Error::invalid_length(len, &self));
                    }
                    if len.saturating_mul(elem_bytes) > self.budget.remaining_bytes {
                        return Err(A::Error::custom(
                            "skipped_ticks exceeds decoded byte budget",
                        ));
                    }
                }
                let room = RESERVE_BYTES
                    .checked_div(elem_bytes)
                    .unwrap_or(0)
                    .min(self.budget.remaining_events)
                    .min(
                        self.budget
                            .remaining_bytes
                            .checked_div(elem_bytes)
                            .unwrap_or(0),
                    );
                let init_cap = declared.unwrap_or(0).min(room);
                self.budget
                    .charge_bytes::<A::Error>(init_cap.saturating_mul(elem_bytes))?;
                let mut events = Vec::with_capacity(init_cap);
                let extra_init = events.capacity().saturating_sub(init_cap);
                if extra_init > 0 {
                    self.budget
                        .charge_bytes::<A::Error>(extra_init.saturating_mul(elem_bytes))?;
                }
                while let Some(event) = seq.next_element::<crate::EventKind>()? {
                    let Some(next_remaining) = self.budget.remaining_events.checked_sub(1) else {
                        return Err(A::Error::invalid_length(
                            crate::limits::MAX_EVENTS_PER_BATCH.saturating_add(1),
                            &self,
                        ));
                    };
                    self.budget.remaining_events = next_remaining;
                    self.budget
                        .charge_bytes::<A::Error>(event_heap_bytes(&event))?;
                    if events.len() == events.capacity() {
                        let max_by_events = events
                            .len()
                            .saturating_add(self.budget.remaining_events)
                            .saturating_add(1);
                        self.budget.grow_vec::<_, A::Error>(
                            &mut events,
                            max_by_events,
                            declared,
                        )?;
                    }
                    events.push(event);
                }
                Ok(events)
            }
        }

        deserializer.deserialize_seq(SkippedEventsVisitor {
            budget: self.budget,
        })
    }
}

struct SkippedTickSeed<'a> {
    budget: &'a mut SkippedTicksBudget,
}

impl<'de> DeserializeSeed<'de> for SkippedTickSeed<'_> {
    type Value = crate::SkippedTick;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        const FIELDS: &[&str] = &["tick", "events"];

        enum Field {
            Tick,
            Events,
        }

        impl<'de> Deserialize<'de> for Field {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct FieldVisitor;

                impl Visitor<'_> for FieldVisitor {
                    type Value = Field;

                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        f.write_str("`tick` or `events`")
                    }

                    fn visit_str<E: Error>(self, value: &str) -> Result<Field, E> {
                        match value {
                            "tick" => Ok(Field::Tick),
                            "events" => Ok(Field::Events),
                            _ => Err(E::unknown_field(value, FIELDS)),
                        }
                    }
                }

                deserializer.deserialize_identifier(FieldVisitor)
            }
        }

        struct SkippedTickVisitor<'a> {
            budget: &'a mut SkippedTicksBudget,
        }

        impl<'de> Visitor<'de> for SkippedTickVisitor<'_> {
            type Value = crate::SkippedTick;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("struct SkippedTick")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let tick = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(0, &self))?;
                let events = seq
                    .next_element_seed(SkippedEventsSeed {
                        budget: self.budget,
                    })?
                    .ok_or_else(|| A::Error::invalid_length(1, &self))?;
                Ok(crate::SkippedTick { tick, events })
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut tick = None;
                let mut events = None;
                while let Some(key) = map.next_key()? {
                    match key {
                        Field::Tick => {
                            if tick.is_some() {
                                return Err(A::Error::duplicate_field("tick"));
                            }
                            tick = Some(map.next_value()?);
                        }
                        Field::Events => {
                            if events.is_some() {
                                return Err(A::Error::duplicate_field("events"));
                            }
                            events = Some(map.next_value_seed(SkippedEventsSeed {
                                budget: self.budget,
                            })?);
                        }
                    }
                }
                let tick = tick.ok_or_else(|| A::Error::missing_field("tick"))?;
                let events = events.ok_or_else(|| A::Error::missing_field("events"))?;
                Ok(crate::SkippedTick { tick, events })
            }
        }

        deserializer.deserialize_struct(
            "SkippedTick",
            FIELDS,
            SkippedTickVisitor {
                budget: self.budget,
            },
        )
    }
}

/// Reads [`WorldView::skipped_ticks`](crate::WorldView::skipped_ticks), bounding the tick count to
/// [`MAX_SKIPPED_TICKS`](crate::limits::MAX_SKIPPED_TICKS), the cumulative event count across all
/// ticks to [`MAX_EVENTS_PER_BATCH`](crate::limits::MAX_EVENTS_PER_BATCH), and aggregate decoded
/// bytes to [`MAX_DECODED_BYTES`](crate::limits::MAX_DECODED_BYTES) before reserving.
pub fn skipped_ticks<'de, D>(deserializer: D) -> Result<Vec<crate::SkippedTick>, D::Error>
where
    D: Deserializer<'de>,
{
    struct SkippedTicksVisitor;

    impl<'de> Visitor<'de> for SkippedTicksVisitor {
        type Value = Vec<crate::SkippedTick>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(
                f,
                "at most {} skipped ticks within {} events and {} bytes",
                crate::limits::MAX_SKIPPED_TICKS,
                crate::limits::MAX_EVENTS_PER_BATCH,
                crate::limits::MAX_DECODED_BYTES,
            )
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let max_ticks = crate::limits::MAX_SKIPPED_TICKS;
            let elem_bytes = size_of::<crate::SkippedTick>().max(1);
            let declared = seq.size_hint();
            if let Some(len) = declared.filter(|len| *len > max_ticks) {
                return Err(A::Error::invalid_length(len, &self));
            }
            let mut budget = SkippedTicksBudget::new();
            if let Some(len) = declared
                && len.saturating_mul(elem_bytes) > budget.remaining_bytes
            {
                return Err(A::Error::custom(
                    "skipped_ticks exceeds decoded byte budget",
                ));
            }
            let room = RESERVE_BYTES
                .checked_div(elem_bytes)
                .unwrap_or(0)
                .min(budget.remaining_bytes.checked_div(elem_bytes).unwrap_or(0));
            let init_cap = declared.unwrap_or(0).min(room);
            budget.charge_bytes::<A::Error>(init_cap.saturating_mul(elem_bytes))?;
            let mut ticks = Vec::with_capacity(init_cap);
            let extra_init = ticks.capacity().saturating_sub(init_cap);
            if extra_init > 0 {
                budget.charge_bytes::<A::Error>(extra_init.saturating_mul(elem_bytes))?;
            }
            while let Some(tick) = seq.next_element_seed(SkippedTickSeed {
                budget: &mut budget,
            })? {
                if ticks.len() == max_ticks {
                    return Err(A::Error::invalid_length(max_ticks.saturating_add(1), &self));
                }
                if ticks.len() == ticks.capacity() {
                    budget.grow_vec::<_, A::Error>(&mut ticks, max_ticks, declared)?;
                }
                ticks.push(tick);
            }
            Ok(ticks)
        }
    }

    deserializer.deserialize_seq(SkippedTicksVisitor)
}

#[cfg(test)]
mod tests {
    use super::event_heap_bytes;
    use crate::{
        CodecError, EffectId, EntityId, EventKind, FullRecord, GoldAward, GoldAwardKind,
        MAX_DEATH_GOLD_AWARDS, MAX_DECODED_BYTES, MAX_EVENTS_PER_BATCH, MAX_PAYLOAD_LEN,
        MAX_SKIPPED_TICKS, ServerMsg, SkippedTick, SlotId, Team, Tick, WorldView, decode_payload,
        encode_frame_to_vec,
    };

    #[test]
    fn skipped_ticks_accepts_valid_multi_tick_batches() {
        let mut view = WorldView {
            tick: Tick::new(10),
            ..WorldView::default()
        };
        view.skipped_ticks = vec![
            SkippedTick {
                tick: Tick::new(8),
                events: vec![EventKind::BoughtBack {
                    slot: SlotId::of::<0>(),
                }],
            },
            SkippedTick {
                tick: Tick::new(9),
                events: vec![
                    EventKind::BoughtBack {
                        slot: SlotId::of::<1>(),
                    },
                    EventKind::MegaCreeps {
                        team: Team::Radiant,
                    },
                ],
            },
        ];
        let msg = ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::new(10),
            view: view.clone(),
            events: Vec::new(),
        }));
        let frame = encode_frame_to_vec(&msg).expect("encode valid skipped_ticks");
        let decoded = decode_payload::<ServerMsg>(&frame[4..]).expect("decode valid skipped_ticks");
        assert_eq!(decoded, msg);
    }

    #[test]
    fn skipped_ticks_rejects_oversized_cumulative_events_and_accepts_bound() {
        let event = EventKind::BoughtBack {
            slot: SlotId::of::<0>(),
        };
        let first = MAX_EVENTS_PER_BATCH / 2;
        let second = MAX_EVENTS_PER_BATCH - first;

        // Exactly at MAX_EVENTS_PER_BATCH across two ticks decodes cleanly.
        let mut at_bound = WorldView {
            tick: Tick::new(5),
            ..WorldView::default()
        };
        at_bound.skipped_ticks = vec![
            SkippedTick {
                tick: Tick::new(3),
                events: vec![event.clone(); first],
            },
            SkippedTick {
                tick: Tick::new(4),
                events: vec![event.clone(); second],
            },
        ];
        let frame = encode_frame_to_vec(&ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::new(5),
            view: at_bound,
            events: Vec::new(),
        })))
        .expect("encode");
        assert!(frame.len() - 4 <= MAX_PAYLOAD_LEN);
        let decoded = decode_payload::<ServerMsg>(&frame[4..]).expect("at-bound must decode");
        let ServerMsg::Spectate(record) = decoded else {
            panic!("expected Spectate");
        };
        assert_eq!(record.view.skipped_ticks[0].events.len(), first);
        assert_eq!(record.view.skipped_ticks[1].events.len(), second);

        // One event past MAX_EVENTS_PER_BATCH across two ticks is refused before reserving.
        let mut over_bound = WorldView {
            tick: Tick::new(5),
            ..WorldView::default()
        };
        over_bound.skipped_ticks = vec![
            SkippedTick {
                tick: Tick::new(3),
                events: vec![event.clone(); first],
            },
            SkippedTick {
                tick: Tick::new(4),
                events: vec![event; second + 1],
            },
        ];
        let frame = encode_frame_to_vec(&ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::new(5),
            view: over_bound,
            events: Vec::new(),
        })))
        .expect("encode");
        assert!(frame.len() - 4 <= MAX_PAYLOAD_LEN);
        assert_eq!(
            decode_payload::<ServerMsg>(&frame[4..]),
            Err(CodecError::Malformed)
        );
    }

    #[test]
    fn skipped_ticks_rejects_oversized_tick_count_and_aggregate_decoded_bytes() {
        // Exceeding MAX_SKIPPED_TICKS empty ticks is rejected before reserving.
        let mut too_many_ticks = WorldView {
            tick: Tick::new(MAX_SKIPPED_TICKS as u32 + 2),
            ..WorldView::default()
        };
        too_many_ticks.skipped_ticks = (0..=MAX_SKIPPED_TICKS)
            .map(|i| SkippedTick {
                tick: Tick::new(i as u32),
                events: Vec::new(),
            })
            .collect();
        let frame = encode_frame_to_vec(&ServerMsg::Spectate(Box::new(FullRecord {
            tick: too_many_ticks.tick,
            view: too_many_ticks,
            events: Vec::new(),
        })))
        .expect("encode");
        assert_eq!(
            decode_payload::<ServerMsg>(&frame[4..]),
            Err(CodecError::Malformed)
        );

        // Under MAX_EVENTS_PER_BATCH events, nested heap allocations past MAX_DECODED_BYTES are
        // still rejected by the aggregate byte budget.
        let award = GoldAward {
            recipient: SlotId::of::<0>(),
            team: Team::Radiant,
            kind: GoldAwardKind::FlagbearerBonus,
            amount: 49,
            gross: 49,
        };
        let heavy = EventKind::Died {
            unit: EntityId::new(1, 1),
            killer: None,
            denied: false,
            gold: 0,
            bounty: Some(86),
            assists: 0,
            awards: Some(Box::new(vec![award; MAX_DEATH_GOLD_AWARDS])),
            credited_hero: Some(Box::new(EntityId::new(2, 1))),
            bounty_gross: None,
        };
        let per_event = size_of::<EventKind>() + event_heap_bytes(&heavy);
        let over_bytes_count = MAX_DECODED_BYTES / per_event + 1;
        assert!(over_bytes_count <= MAX_EVENTS_PER_BATCH);
        let mut heavy_view = WorldView {
            tick: Tick::new(3),
            ..WorldView::default()
        };
        heavy_view.skipped_ticks = vec![
            SkippedTick {
                tick: Tick::new(1),
                events: vec![heavy.clone(); over_bytes_count / 2],
            },
            SkippedTick {
                tick: Tick::new(2),
                events: vec![heavy; over_bytes_count - over_bytes_count / 2],
            },
        ];
        let raw = postcard::to_allocvec(&heavy_view).expect("serialize heavy skipped_ticks");
        assert!(
            postcard::from_bytes::<WorldView>(&raw).is_err(),
            "aggregate skipped_ticks heap bytes past MAX_DECODED_BYTES must be rejected"
        );
    }

    #[test]
    fn appended_effect_ids_match_contract() {
        assert_eq!(EffectId::MANA_DRAUGHT, EffectId(1071));
        assert_eq!(EffectId::HARPY_TAKE_OFF, EffectId(1072));
    }

    #[test]
    fn effects_that_took_over_a_generic_slow_or_phase_are_appended_after_it() {
        assert_eq!(EffectId::STORMCRAFTER_SLOW, EffectId(1074));
        assert_eq!(EffectId::RATTLECAGE_SLOW, EffectId(1075));
        assert_eq!(EffectId::OGRE_MAGI_FROST_ARMOR_SLOW, EffectId(1076));
        assert_eq!(EffectId::GEOSTRIKE_DEBUFF, EffectId(1077));
        assert_eq!(EffectId::CREEP_SLOW, EffectId(1078));
        assert_eq!(EffectId::CREEP_HASTE, EffectId(1079));
        assert_eq!(EffectId::PHASED, EffectId(1080));
        assert_eq!(EffectId::PHASE_BOOTS_ACTIVE, EffectId(9));
        assert_eq!(EffectId::REQUIEM_SLOW, EffectId(18));
    }

    #[test]
    fn effects_that_took_over_an_effect_with_no_dota_modifier_are_appended_after_it() {
        assert_eq!(EffectId::ICE_SHAMAN_INCENDIARY_BOMB, EffectId(1081));
        assert_eq!(EffectId::MUTED, EffectId(1082));
        assert_eq!(EffectId::XP_FOUNTAIN_AURA, EffectId(1083));
        assert_eq!(EffectId::SPECTRAL_DAGGER_PATH_PHASED, EffectId(1084));
        assert_eq!(EffectId::SHADOW_STEP_ILLUSION, EffectId(1085));
        assert_eq!(EffectId::HAUNT, EffectId(1086));
        assert_eq!(EffectId::REALITY, EffectId(1087));
    }
}
