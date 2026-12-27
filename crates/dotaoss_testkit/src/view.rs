//! Wire-truthful fluent view and causal event query wrappers (zero edits to `dotaoss_proto`).

use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::time::Duration;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId, AbilitySlot, AbilityView, BarrierKind, DamageKind, EffectId, EffectView, EntityId,
    EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, ItemView, LootView, PlayerView,
    RuneKind, RuneView, SlotId, StatusFlags, StockView, Talents, Team, Tick, TickRate, Ticks,
    UnitKind, UnitView, Vec2, WorldView,
};

use crate::actor::SeatHandle;
use crate::diag::format_duration;
use crate::server::TestServer;
use crate::vscript::catalog::damage_kind_to_ir;
use crate::vscript::recorder::{ActorRecId, ScenarioRecorder};
use crate::{
    ActorRef, Checkpoint, EventSeq, IntoActor, IntoInflictor, IntoItem, IntoTalent, dist,
    ticks_to_duration,
};

/// One wire event recorded with its monotonic causal sequence number and simulation timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveredEvent {
    pub seq: EventSeq,
    pub time: Duration,
    pub kind: EventKind,
}

#[derive(Clone, Copy)]
pub(crate) struct UnitRecCtx<'a> {
    pub(crate) recorder: &'a RefCell<ScenarioRecorder>,
    pub(crate) suppress: &'a Cell<u32>,
    pub(crate) actor: ActorRecId,
    pub(crate) tick: u32,
}

impl UnitRecCtx<'_> {
    pub(crate) fn active(&self) -> bool {
        self.suppress.get() == 0
    }
}

/// Borrowed fluent wrapper over any visible [`UnitView`], carrying the match's `tick_rate`.
#[derive(Clone, Copy)]
pub struct UnitSnap<'a> {
    raw: &'a UnitView,
    tick_rate: TickRate,
    rec: Option<UnitRecCtx<'a>>,
}

macro_rules! status_preds {
    ($( $fn_name:ident => $flag:ident ),* $(,)?) => {
        $(
            #[must_use]
            pub fn $fn_name(&self) -> bool { self.has_status(StatusFlags::$flag) }
        )*
    };
}

macro_rules! try_and_expect {
    ($( $try_vis:vis $try_fn:ident / $req_fn:ident ( $self:ident, $arg:ident : $ty:ty ) -> $ret:ty : $label:literal => $body:expr ),* $(,)?) => {
        $(
            #[must_use]
            $try_vis fn $try_fn(&$self, $arg: $ty) -> Option<$ret> { $body }

            #[track_caller]
            #[must_use]
            pub fn $req_fn(&self, $arg: $ty) -> $ret {
                self.$try_fn($arg).unwrap_or_else(|| panic!(concat!($label, " {:?} missing on {:?}"), $arg, self.raw.id))
            }
        )*
    };
}

fn collect_item_ids(slots: &[Option<ItemView>]) -> Vec<ItemId> {
    slots.iter().flatten().map(|v| v.id).collect()
}

impl<'a> UnitSnap<'a> {
    pub(crate) const fn new(raw: &'a UnitView, tick_rate: TickRate) -> Self {
        Self {
            raw,
            tick_rate,
            rec: None,
        }
    }

    pub(crate) const fn with_rec(
        raw: &'a UnitView,
        tick_rate: TickRate,
        rec: Option<UnitRecCtx<'a>>,
    ) -> Self {
        Self {
            raw,
            tick_rate,
            rec,
        }
    }

    #[must_use]
    pub const fn as_view(self) -> &'a UnitView {
        self.raw
    }

    #[must_use]
    pub fn has_status(&self, flag_bit: u32) -> bool {
        let actual = self.raw.statuses.bits & flag_bit != 0;
        if let Some(ctx) = self.rec
            && ctx.active()
            && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
        {
            rec.record_status_read(ctx.tick, ctx.actor, flag_bit, actual);
        }
        actual
    }

    status_preds!(
        is_stunned => STUNNED,
        is_taunted => TAUNTED,
        is_silenced => SILENCED,
        is_rooted => ROOTED,
        is_disarmed => DISARMED,
        is_muted => MUTED,
        is_hexed => HEXED,
        is_broken => BROKEN,
        is_invisible => INVISIBLE,
        is_invulnerable => INVULNERABLE,
        is_ethereal => ETHEREAL,
        is_debuff_immune => DEBUFF_IMMUNE,
        is_channeling => CHANNELLING,
        is_feared => FEARED,
        is_leashed => LEASHED,
        is_phased => PHASED,
        is_out_of_game => OUT_OF_GAME,
        is_untargetable => UNTARGETABLE,
    );

    #[must_use]
    pub fn is_casting(&self) -> bool {
        self.raw
            .action
            .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::CastPoint)
    }

    fn dur(&self, ticks: Ticks) -> Duration {
        ticks_to_duration(ticks, self.tick_rate)
    }

    fn effects_of(&self, effect: EffectId) -> impl Iterator<Item = &EffectView> {
        self.raw.effects.iter().filter(move |e| e.id == effect)
    }
    #[must_use]
    pub fn has_effect(&self, effect: EffectId) -> bool {
        self.effects_of(effect).next().is_some()
    }
    #[must_use]
    pub fn effect(&self, effect: EffectId) -> Option<EffectView> {
        self.effects_of(effect).next().copied()
    }
    #[must_use]
    pub fn effect_stacks(&self, effect: EffectId) -> Option<u32> {
        self.effect(effect).and_then(|e| e.stacks)
    }
    #[must_use]
    pub fn has_effect_from(&self, inflictor: Inflictor) -> bool {
        self.effect_from(inflictor).is_some()
    }
    #[must_use]
    pub fn effect_from(&self, inflictor: Inflictor) -> Option<EffectView> {
        self.raw
            .effects
            .iter()
            .find(|e| e.inflictor == Some(inflictor))
            .copied()
    }
    #[must_use]
    pub fn effect_duration(&self, effect: EffectId) -> Option<Duration> {
        self.effect(effect)?.time.map(|t| self.dur(t.total))
    }
    #[must_use]
    pub fn effect_remaining(&self, effect: EffectId) -> Option<Duration> {
        self.effect(effect)?.time.map(|t| self.dur(t.left))
    }
    #[must_use]
    pub fn effect_remaining_at_least(&self, min: Duration) -> Option<Duration> {
        self.raw
            .effects
            .iter()
            .filter_map(|e| e.time.map(|t| self.dur(t.left)))
            .find(|&d| d >= min)
    }
    #[must_use]
    pub fn effect_count(&self, effect: EffectId) -> usize {
        self.effects_of(effect).count()
    }
    #[must_use]
    pub fn effect_remainings(&self, effect: EffectId) -> Vec<Duration> {
        self.effects_of(effect)
            .filter_map(|e| e.time.map(|t| self.dur(t.left)))
            .collect()
    }
    #[must_use]
    pub fn effect_stack_count(&self, effect: EffectId) -> u32 {
        self.effects_of(effect).map(|e| e.stacks.unwrap_or(1)).sum()
    }

    try_and_expect!(
        pub try_ability / ability(self, ab: AbilityId) -> &'a AbilityView : "ability"
            => self.raw.abilities.iter().find(|r| r.id == ab),
        pub try_ability_slot / ability_slot(self, ab: AbilityId) -> AbilitySlot : "ability"
            => self.raw.abilities.iter().position(|r| r.id == ab).and_then(|i| AbilitySlot::new(i as u8)),
        pub try_ability_mana_cost / ability_mana_cost(self, ab: AbilityId) -> i32 : "mana cost of"
            => self.try_ability(ab).and_then(|a| a.mana_cost()),
        pub(crate) try_ability_range / ability_range(self, ab: AbilityId) -> i32 : "cast range of"
            => self.try_ability(ab).and_then(|a| a.range()),
    );

    #[must_use]
    pub fn ability_level(&self, ability: AbilityId) -> Option<u8> {
        let lvl = self.try_ability(ability).and_then(|ab| ab.level);
        if let Some(ctx) = self.rec
            && ctx.active()
            && let Some(l) = lvl
            && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
        {
            rec.record_ability_level_read(ctx.tick, ctx.actor, ability, l);
        }
        lvl
    }
    #[must_use]
    pub fn ability_ready(&self, ability: AbilityId) -> bool {
        let cd = self
            .try_ability(ability)
            .map_or(Ticks::ZERO, |ab| ab.cooldown_left());
        if let Some(ctx) = self.rec
            && ctx.active()
            && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
        {
            rec.record_ability_cd_read(ctx.tick, ctx.actor, ability, self.dur(cd));
        }
        self.try_ability(ability)
            .is_some_and(|ab| ab.cooldown_left() == Ticks::ZERO)
    }
    #[must_use]
    pub fn ability_bar(&self) -> Vec<AbilityId> {
        self.raw.abilities.iter().map(|row| row.id).collect()
    }
    #[must_use]
    pub fn ability_cooldown_remaining(&self, ability: AbilityId) -> Duration {
        let d = self.dur(
            self.try_ability(ability)
                .map_or(Ticks::ZERO, |ab| ab.cooldown_left()),
        );
        if let Some(ctx) = self.rec
            && ctx.active()
            && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
        {
            rec.record_ability_cd_read(ctx.tick, ctx.actor, ability, d);
        }
        d
    }
    #[must_use]
    pub fn ability_charge_restore_remaining(&self, ability: AbilityId) -> Duration {
        self.dur(
            self.try_ability(ability)
                .map_or(Ticks::ZERO, |a| a.charge_restore_left()),
        )
    }
    #[must_use]
    pub fn ability_charges(&self, ability: AbilityId) -> u8 {
        let charges = self.try_ability(ability).map_or(0, |a| a.charges());
        if let Some(ctx) = self.rec
            && ctx.active()
            && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
        {
            rec.record_ability_charges_read(ctx.tick, ctx.actor, ability, charges);
        }
        charges
    }
    #[must_use]
    pub fn ability_on(&self, ability: AbilityId) -> bool {
        self.try_ability(ability).is_some_and(|a| a.on)
    }
    #[must_use]
    pub fn ability_visible(&self, ability: &AbilityView) -> bool {
        dotaoss_core::ability_visible(ability.id, self.raw.upgrades.scepter, |ef| {
            self.has_effect(ef)
        })
    }
    pub fn visible_abilities(self) -> impl Iterator<Item = &'a AbilityView> {
        self.raw
            .abilities
            .iter()
            .filter(move |ab| self.ability_visible(ab))
    }

    fn neutral_cd(&self, id: ItemId) -> Option<Ticks> {
        self.raw
            .neutral
            .filter(|n| n.artifact == Some(id))
            .map(|n| n.cooldown_left())
    }
    #[must_use]
    pub fn try_item(&self, item: impl IntoItem) -> Option<&'a ItemView> {
        let id = item.resolve_item();
        self.raw
            .items
            .iter()
            .flatten()
            .find(|h| h.id == id)
            .or_else(|| self.raw.town_portal.as_ref().filter(|tp| tp.id == id))
    }
    #[must_use]
    pub fn has_item(&self, item: impl IntoItem) -> bool {
        let id = item.resolve_item();
        let has = self.try_item(id).is_some() || self.neutral_cd(id).is_some();
        if let Some(ctx) = self.rec
            && ctx.active()
            && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
        {
            rec.record_has_item_read(ctx.tick, ctx.actor, id, has);
        }
        has
    }
    #[must_use]
    pub fn item_ready(&self, item: impl IntoItem) -> bool {
        let id = item.resolve_item();
        let ready = self.try_item(id).map_or_else(
            || self.neutral_cd(id) == Some(Ticks::ZERO),
            |h| h.cooldown_left() == Ticks::ZERO && h.mute_left() == Ticks::ZERO,
        );
        if let Some(ctx) = self.rec
            && ctx.active()
            && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
        {
            let ticks = self
                .try_item(id)
                .map(|h| h.cooldown_left())
                .or_else(|| self.neutral_cd(id))
                .unwrap_or(Ticks::ZERO);
            rec.record_item_cd_read(ctx.tick, ctx.actor, id, self.dur(ticks));
        }
        ready
    }
    #[track_caller]
    #[must_use]
    pub fn item(&self, item: impl IntoItem) -> &'a ItemView {
        let id = item.resolve_item();
        self.try_item(id)
            .unwrap_or_else(|| panic!("unit {:?} lacks item {id:?}", self.raw.id))
    }
    #[track_caller]
    #[must_use]
    pub fn item_cooldown(&self, item: impl IntoItem) -> Duration {
        let id = item.resolve_item();
        let ticks = self
            .try_item(id)
            .map(|h| h.cooldown_left())
            .or_else(|| self.neutral_cd(id))
            .unwrap_or(Ticks::ZERO);
        let d = self.dur(ticks);
        if let Some(ctx) = self.rec
            && ctx.active()
            && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
        {
            rec.record_item_cd_read(ctx.tick, ctx.actor, id, d);
        }
        d
    }
    #[must_use]
    pub fn neutral_cooldown_remaining(&self) -> Duration {
        self.dur(self.raw.neutral.map_or(Ticks::ZERO, |n| n.cooldown_left()))
    }
    #[must_use]
    pub fn item_mute(&self, item: impl IntoItem) -> Duration {
        self.dur(self.try_item(item).map_or(Ticks::ZERO, |h| h.mute_left()))
    }
    #[must_use]
    pub fn item_charges(&self, item: impl IntoItem) -> u8 {
        let id = item.resolve_item();
        let charges = self.try_item(id).and_then(|v| v.charges).unwrap_or(0);
        if let Some(ctx) = self.rec
            && ctx.active()
            && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
        {
            rec.record_item_charges_read(ctx.tick, ctx.actor, id, charges);
        }
        charges
    }
    #[track_caller]
    #[must_use]
    pub fn slot_of(&self, item: impl IntoItem) -> Option<ItemSlot> {
        let want = item.resolve_item();
        self.raw
            .items
            .iter()
            .position(|s| s.is_some_and(|v| v.id == want))
            .and_then(|p| ItemSlot::new(p as u8))
            .or_else(|| {
                self.raw
                    .town_portal
                    .is_some_and(|tp| tp.id == want)
                    .then_some(ItemSlot::TOWN_PORTAL)
            })
            .or_else(|| self.neutral_cd(want).map(|_| ItemSlot::NEUTRAL))
    }
    #[track_caller]
    #[must_use]
    pub fn item_slot(&self, item: impl IntoItem) -> ItemSlot {
        let id = item.resolve_item();
        self.slot_of(id)
            .unwrap_or_else(|| panic!("unit {:?} lacks item {id:?}", self.raw.id))
    }
    #[must_use]
    pub fn item_in(&self, slot: ItemSlot) -> Option<&'a ItemView> {
        if slot == ItemSlot::TOWN_PORTAL {
            self.raw.town_portal.as_ref()
        } else {
            self.raw
                .items
                .get(usize::from(slot.index()))
                .and_then(Option::as_ref)
        }
    }
    #[must_use]
    pub fn bag_item_ids(&self) -> Vec<ItemId> {
        collect_item_ids(
            &self.raw.items[..dotaoss_proto::INVENTORY_SLOTS.min(self.raw.items.len())],
        )
    }
    #[must_use]
    pub fn backpack_item_ids(&self) -> Vec<ItemId> {
        let start = dotaoss_proto::INVENTORY_SLOTS.min(self.raw.items.len());
        let end = (start + dotaoss_proto::BACKPACK_SLOTS).min(self.raw.items.len());
        collect_item_ids(&self.raw.items[start..end])
    }
    #[must_use]
    pub fn count_item(&self, item: impl IntoItem) -> usize {
        let w = item.resolve_item();
        self.raw
            .items
            .iter()
            .flatten()
            .filter(|v| v.id == w)
            .count()
            + usize::from(self.raw.town_portal.is_some_and(|tp| tp.id == w))
    }
    fn sum_barriers(&self, pred: impl Fn(&dotaoss_proto::BarrierView) -> bool) -> u32 {
        self.raw
            .barriers
            .iter()
            .filter(|b| pred(b))
            .map(|b| b.remaining)
            .sum()
    }
    #[must_use]
    pub fn barrier_remaining(&self, effect: EffectId) -> u32 {
        self.sum_barriers(|b| b.effect == Some(effect))
    }
    #[must_use]
    pub fn barrier_of_kind(&self, kind: BarrierKind) -> u32 {
        self.sum_barriers(|b| b.kind == kind)
    }
    #[must_use]
    pub fn barrier_total(&self) -> u32 {
        self.sum_barriers(|_| true)
    }
    #[must_use]
    pub fn magic_resist_bp(&self) -> i32 {
        let one = i64::from(Fixed::ONE.raw);
        let scaled = i64::from(self.raw.magic_resist.raw) * 10_000;
        ((scaled + if scaled >= 0 { one / 2 } else { -(one / 2) }) / one) as i32
    }
    #[must_use]
    pub fn dist_to(&self, other: Vec2) -> f64 {
        dist(self.raw.pos, other)
    }
    #[must_use]
    pub fn move_speed_f64(&self) -> f64 {
        f64::from(self.raw.move_speed.to_f32())
    }
    #[must_use]
    pub fn is_forced_moving(&self) -> bool {
        self.raw.forced.is_some()
    }
}

impl Deref for UnitSnap<'_> {
    type Target = UnitView;
    fn deref(&self) -> &Self::Target {
        self.raw
    }
}

/// Borrowed fluent wrapper over a seated hero's own [`UnitView`] plus its team snapshot.
#[derive(Clone, Copy)]
pub struct HeroSnap<'a> {
    unit: UnitSnap<'a>,
    world: &'a WorldView,
    seat: SeatHandle,
}

impl<'a> HeroSnap<'a> {
    pub(crate) const fn new(
        raw: &'a UnitView,
        world: &'a WorldView,
        seat: SeatHandle,
        tick_rate: TickRate,
        rec: Option<UnitRecCtx<'a>>,
    ) -> Self {
        Self {
            unit: UnitSnap::with_rec(raw, tick_rate, rec),
            world,
            seat,
        }
    }

    pub fn allied_illusions_of(&self, hero: HeroId) -> impl Iterator<Item = UnitSnap<'a>> {
        let (id, team, rate) = (self.unit.id, self.seat.team, self.unit.tick_rate);
        self.world
            .units
            .iter()
            .filter(move |u| u.id != id && u.team == team && u.is_illusion && u.hero == Some(hero))
            .map(move |u| UnitSnap::new(u, rate))
    }

    pub fn allied_summons_by(&self, inflictor: Inflictor) -> impl Iterator<Item = UnitSnap<'a>> {
        let (id, team, rate) = (self.unit.id, self.seat.team, self.unit.tick_rate);
        self.world
            .units
            .iter()
            .filter(move |u| u.id != id && u.team == team && u.summoned_by == Some(inflictor))
            .map(move |u| UnitSnap::new(u, rate))
    }
}

impl<'a> Deref for HeroSnap<'a> {
    type Target = UnitSnap<'a>;
    fn deref(&self) -> &Self::Target {
        &self.unit
    }
}

/// Borrowed fluent wrapper over a seat's [`PlayerView`].
#[derive(Clone, Copy)]
pub struct PlayerSnap<'a> {
    raw: &'a PlayerView,
    current_tick: Tick,
    tick_rate: TickRate,
    fixed_respawn: Option<Ticks>,
}

impl<'a> PlayerSnap<'a> {
    pub(crate) const fn new(
        raw: &'a PlayerView,
        current_tick: Tick,
        tick_rate: TickRate,
        fixed_respawn: Option<Ticks>,
    ) -> Self {
        Self {
            raw,
            current_tick,
            tick_rate,
            fixed_respawn,
        }
    }
    #[must_use]
    pub const fn as_view(self) -> &'a PlayerView {
        self.raw
    }
    #[track_caller]
    #[must_use]
    pub fn gold(&self) -> i32 {
        self.raw.gold().expect("player gold hidden")
    }
    #[track_caller]
    #[must_use]
    pub fn reliable_gold(&self) -> i32 {
        self.raw
            .reliable_gold()
            .expect("player reliable_gold hidden")
    }
    #[must_use]
    pub fn has_scepter_blessing(&self) -> bool {
        self.raw.upgrades().is_some_and(|u| u.scepter_blessing)
    }
    #[must_use]
    pub fn has_shard(&self) -> bool {
        self.raw.upgrades().is_some_and(|u| u.shard)
    }
    #[must_use]
    pub fn is_reincarnating(&self) -> bool {
        self.raw.kit().is_some_and(|k| k.reincarnating)
    }
    #[must_use]
    pub fn buyback_cost(&self) -> Option<i32> {
        self.raw.buyback()?;
        self.raw.current_net_worth().map(dotaoss_core::buyback_cost)
    }
    #[must_use]
    pub fn is_buyback_ready(&self) -> bool {
        self.raw
            .buyback()
            .is_some_and(|b| b.ready_at <= self.current_tick)
    }
    #[must_use]
    pub fn buyback_cooldown_remaining(&self) -> Duration {
        let left = self
            .raw
            .buyback()
            .and_then(|b| b.ready_at.since(self.current_tick))
            .unwrap_or(Ticks::ZERO);
        ticks_to_duration(left, self.tick_rate)
    }
    #[must_use]
    pub fn respawn_remaining(&self) -> Duration {
        ticks_to_duration(self.raw.respawn_left, self.tick_rate)
    }
    #[must_use]
    pub fn death_time(&self) -> Option<Duration> {
        let penalty = self.raw.buyback()?.respawn_penalty;
        let ticks =
            dotaoss_core::death_time(self.raw.level, penalty, self.fixed_respawn, self.tick_rate);
        Some(ticks_to_duration(ticks, self.tick_rate))
    }
    #[must_use]
    pub fn stash_item_ids(&self) -> Vec<ItemId> {
        collect_item_ids(self.raw.stash().unwrap_or(&[]))
    }
    #[must_use]
    pub fn stash_slot(&self, idx: usize) -> Option<&'a ItemView> {
        self.raw.stash()?.get(idx)?.as_ref()
    }
    #[must_use]
    pub fn stash_slot_of(&self, item: impl IntoItem) -> Option<ItemSlot> {
        let want = item.resolve_item();
        let pos = self
            .raw
            .stash()?
            .iter()
            .position(|s| s.is_some_and(|v| v.id == want))?;
        ItemSlot::new((dotaoss_proto::HERO_ITEM_SLOTS + pos) as u8)
    }
    #[must_use]
    pub fn backpack_grace_left(&self, bp_idx: usize) -> Duration {
        let ticks = self
            .raw
            .backpack()
            .and_then(|bp| bp.grace_left.get(bp_idx).copied())
            .map_or(0, u32::from);
        ticks_to_duration(Ticks::new(ticks), self.tick_rate)
    }
    #[must_use]
    pub fn courier_respawn(&self) -> Duration {
        ticks_to_duration(
            self.raw.courier_respawn_left().unwrap_or(Ticks::ZERO),
            self.tick_rate,
        )
    }
    #[must_use]
    pub fn dead_courier_item_ids(&self) -> Vec<ItemId> {
        collect_item_ids(self.raw.courier_bag().unwrap_or(&[]))
    }
    #[must_use]
    pub fn dead_slot_sellable(&self, slot: ItemSlot) -> bool {
        let bit = 1u32.checked_shl(u32::from(slot.index())).unwrap_or(0);
        self.raw
            .kit()
            .is_some_and(|kit| kit.sellable_slots & bit != 0)
    }
}

impl Deref for PlayerSnap<'_> {
    type Target = PlayerView;
    fn deref(&self) -> &Self::Target {
        self.raw
    }
}

/// Fog-filtered team perspective wrapper for live and replayed snapshots.
#[derive(Clone, Copy)]
pub struct TeamView<'a> {
    raw: &'a WorldView,
    tick_rate: TickRate,
    fixed_respawn: Option<Ticks>,
}

impl<'a> TeamView<'a> {
    #[must_use]
    pub const fn new(raw: &'a WorldView, tick_rate: TickRate) -> Self {
        Self {
            raw,
            tick_rate,
            fixed_respawn: None,
        }
    }
    #[must_use]
    pub const fn with_fixed_respawn(
        raw: &'a WorldView,
        tick_rate: TickRate,
        fixed_respawn: Option<Ticks>,
    ) -> Self {
        Self {
            raw,
            tick_rate,
            fixed_respawn,
        }
    }
    #[must_use]
    pub const fn as_view(self) -> &'a WorldView {
        self.raw
    }
    pub fn units(&self) -> impl Iterator<Item = UnitSnap<'a>> {
        let rate = self.tick_rate;
        self.raw.units.iter().map(move |u| UnitSnap::new(u, rate))
    }
    #[must_use]
    pub fn unit(&self, id: EntityId) -> Option<UnitSnap<'a>> {
        self.raw.unit(id).map(|u| UnitSnap::new(u, self.tick_rate))
    }
    #[must_use]
    pub fn hero(&self, hero: HeroId) -> Option<UnitSnap<'a>> {
        self.units()
            .find(|u| u.hero == Some(hero) && !u.is_illusion)
    }
    #[must_use]
    pub fn seat_hero(&self, seat: SeatHandle) -> Option<UnitSnap<'a>> {
        self.unit(self.raw.player(SlotId::new(seat.seat)?)?.unit?)
    }
    #[must_use]
    pub fn player(&self, slot: SlotId) -> Option<PlayerSnap<'a>> {
        self.raw
            .player(slot)
            .map(|p| PlayerSnap::new(p, self.raw.tick, self.tick_rate, self.fixed_respawn))
    }
    #[must_use]
    pub fn seat_player(&self, seat: SeatHandle) -> Option<PlayerSnap<'a>> {
        self.player(SlotId::new(seat.seat)?)
    }
    pub fn units_of_hero(&self, hero: HeroId) -> impl Iterator<Item = UnitSnap<'a>> {
        self.units().filter(move |u| u.hero == Some(hero))
    }
    #[must_use]
    pub fn hero_ability_bar(&self, hero: HeroId) -> Option<Vec<AbilityId>> {
        self.hero(hero).map(|u| u.ability_bar())
    }
    #[must_use]
    pub fn talents_of(&self, seat: SeatHandle) -> Option<Talents> {
        let slot = SlotId::new(seat.seat)?;
        self.raw
            .talents
            .iter()
            .find(|t| t.slot == slot)
            .map(|t| t.learned)
    }
    #[track_caller]
    #[must_use]
    pub fn has_talent(&self, seat: SeatHandle, talent: impl IntoTalent) -> bool {
        let slot = talent.resolve_talent(seat.hero);
        self.talents_of(seat)
            .is_some_and(|learned| learned.has(slot))
    }
    pub fn neutral_creeps(&self, kind: NeutralKind) -> impl Iterator<Item = UnitSnap<'a>> {
        let id = kind.id();
        self.units().filter(move |u| u.neutral_creep == Some(id))
    }
    #[must_use]
    pub fn rune_of_kind(&self, kind: RuneKind) -> Option<&'a RuneView> {
        self.raw.runes.iter().find(|r| r.kind == kind)
    }
    #[must_use]
    pub fn stock_of(&self, team: Team, item: impl IntoItem) -> Option<&'a StockView> {
        let w = item.resolve_item();
        self.raw
            .stock
            .iter()
            .find(|s| s.team == team && s.item == w)
    }
    #[must_use]
    pub fn loot_of(&self, item: impl IntoItem) -> Option<&'a LootView> {
        let w = item.resolve_item();
        self.raw.loot.iter().find(|l| l.item == w)
    }
    #[must_use]
    pub fn building_of(&self, team: Team, kind: UnitKind) -> Option<UnitSnap<'a>> {
        self.units().find(|u| u.team == team && u.kind == kind)
    }
    #[must_use]
    pub fn ground_zone_remaining(&self, ability: AbilityId) -> Option<Duration> {
        self.raw
            .ground_zones
            .iter()
            .find(|z| z.inflictor == Inflictor::Ability(ability))
            .map(|z| ticks_to_duration(z.remaining, self.tick_rate))
    }
}

impl Deref for TeamView<'_> {
    type Target = WorldView;
    fn deref(&self) -> &Self::Target {
        self.raw
    }
}

// --- Entity Filters, Causal Ordering & Generic EventQuery Engine ---

#[derive(Clone, Copy, Default)]
enum EntityFilter<'a> {
    #[default]
    Any,
    One(EntityId),
    Set(&'a [EntityId]),
}

impl<'a> EntityFilter<'a> {
    fn matches(self, id: EntityId) -> bool {
        match self {
            Self::Any => true,
            Self::One(want) => id == want,
            Self::Set(ids) => ids.contains(&id),
        }
    }

    fn matches_opt(self, id: Option<EntityId>) -> bool {
        match self {
            Self::Any => true,
            f => id.is_some_and(|x| f.matches(x)),
        }
    }

    #[track_caller]
    fn seat(server: &'a TestServer, viewer: SeatHandle, seat: SeatHandle) -> Self {
        let ids = server.known_entities_of_seat(viewer.index(), seat);
        assert!(
            !ids.is_empty(),
            "dotaoss_testkit: seat {} has never observed seat {} ({:?}) in wire views \
             (query events_for(victim) or enable vision)",
            viewer.seat,
            seat.seat,
            seat.hero
        );
        Self::Set(ids)
    }

    #[track_caller]
    fn actor(server: &'a TestServer, viewer: SeatHandle, actor: impl IntoActor) -> Self {
        match actor.into_actor() {
            ActorRef::Seat(s) => Self::seat(server, viewer, s),
            ActorRef::Unit(u) => Self::One(
                server
                    .try_resolve_unit_entity(viewer.index(), u)
                    .unwrap_or(u.id()),
            ),
        }
    }
}

/// Composable causal event matcher for [`EventLog::assert_order`].
#[derive(Clone, Copy)]
pub enum CausalEvent {
    Cast(SeatHandle, AbilityId),
    ItemUsed(SeatHandle, ItemId),
    AttackLaunched(SeatHandle),
    Damaged {
        victim: ActorRef,
        inflictor: Option<Inflictor>,
    },
    DamagedAny(ActorRef),
    Healed {
        target: ActorRef,
        inflictor: Option<Inflictor>,
    },
    Missed(SeatHandle),
    Died(ActorRef),
    Matching(&'static str, fn(&EventKind) -> bool),
}

impl CausalEvent {
    #[must_use]
    pub const fn cast(seat: SeatHandle, ab: AbilityId) -> Self {
        Self::Cast(seat, ab)
    }
    #[track_caller]
    #[must_use]
    pub fn item_used(seat: SeatHandle, it: impl IntoItem) -> Self {
        Self::ItemUsed(seat, it.resolve_item())
    }
    #[must_use]
    pub const fn attack_launched(seat: SeatHandle) -> Self {
        Self::AttackLaunched(seat)
    }
    #[must_use]
    pub fn damaged(v: impl IntoActor, inf: impl IntoInflictor) -> Self {
        Self::Damaged {
            victim: v.into_actor(),
            inflictor: Some(inf.resolve_inflictor()),
        }
    }
    #[must_use]
    pub fn damaged_by_attack(v: impl IntoActor) -> Self {
        Self::Damaged {
            victim: v.into_actor(),
            inflictor: None,
        }
    }
    #[must_use]
    pub fn damaged_any(v: impl IntoActor) -> Self {
        Self::DamagedAny(v.into_actor())
    }
    #[must_use]
    pub fn healed(t: impl IntoActor, inf: Option<Inflictor>) -> Self {
        Self::Healed {
            target: t.into_actor(),
            inflictor: inf,
        }
    }
    #[must_use]
    pub const fn missed(seat: SeatHandle) -> Self {
        Self::Missed(seat)
    }
    #[must_use]
    pub fn died(actor: impl IntoActor) -> Self {
        Self::Died(actor.into_actor())
    }
    #[must_use]
    pub const fn matching(desc: &'static str, pred: fn(&EventKind) -> bool) -> Self {
        Self::Matching(desc, pred)
    }

    fn describe(&self) -> String {
        match *self {
            Self::Cast(s, ab) => format!("Cast(seat={}, {ab:?})", s.seat),
            Self::ItemUsed(s, it) => format!("ItemUsed(seat={}, {it:?})", s.seat),
            Self::AttackLaunched(s) => format!("AttackLaunched(seat={})", s.seat),
            Self::Damaged { victim, inflictor } => format!("Damaged({victim:?}, {inflictor:?})"),
            Self::DamagedAny(v) => format!("DamagedAny({v:?})"),
            Self::Healed { target, inflictor } => format!("Healed({target:?}, {inflictor:?})"),
            Self::Missed(s) => format!("Missed(seat={})", s.seat),
            Self::Died(a) => format!("Died({a:?})"),
            Self::Matching(desc, _) => desc.to_string(),
        }
    }

    fn matches(&self, srv: &TestServer, v: SeatHandle, ev: &EventKind) -> bool {
        let sf = |s| EntityFilter::seat(srv, v, s);
        let af = |a| EntityFilter::actor(srv, v, a);
        match *self {
            Self::Cast(s, ab) => {
                matches!(ev, EventKind::AbilityCast { caster, ability, .. } if sf(s).matches(*caster) && *ability == ab)
            }
            Self::ItemUsed(s, it) => {
                matches!(ev, EventKind::ItemUsed { caster, item, .. } if sf(s).matches_opt(*caster) && *item == it)
            }
            Self::AttackLaunched(s) => {
                matches!(ev, EventKind::AttackLaunched { attacker, .. } if sf(s).matches(*attacker))
            }
            Self::Damaged { victim, inflictor } => {
                matches!(ev, EventKind::Damaged { target, inflictor: g, .. } if af(victim).matches(*target) && *g == inflictor)
            }
            Self::DamagedAny(victim) => {
                matches!(ev, EventKind::Damaged { target, .. } if af(victim).matches(*target))
            }
            Self::Healed { target, inflictor } => {
                matches!(ev, EventKind::Healed { target: t, inflictor: g, .. } if af(target).matches(*t) && inflictor.is_none_or(|w| *g == Some(w)))
            }
            Self::Missed(s) => {
                matches!(ev, EventKind::Missed { source, .. } if sf(s).matches_opt(*source))
            }
            Self::Died(actor) => {
                matches!(ev, EventKind::Died { unit, .. } if af(actor).matches(*unit))
            }
            Self::Matching(_, pred) => pred(ev),
        }
    }
}

/// Typed causal event-log query wrapper for one seat's delivered wire events.
#[derive(Clone, Copy)]
pub struct EventLog<'a> {
    server: &'a TestServer,
    seat: SeatHandle,
    since_seq: EventSeq,
    since_tick: Option<Tick>,
}

macro_rules! log_queries {
    ($( $fn_name:ident -> $alias:ident ( $filter:ident ) ),* $(,)?) => {
        $(
            #[must_use]
            pub fn $fn_name(&self) -> $alias<'a> { self.query($filter::default()) }
        )*
    };
}

impl<'a> EventLog<'a> {
    pub(crate) const fn new(server: &'a TestServer, seat: SeatHandle) -> Self {
        Self {
            server,
            seat,
            since_seq: EventSeq(0),
            since_tick: None,
        }
    }
    #[must_use]
    pub fn since(mut self, mark: Checkpoint) -> Self {
        if mark.seq >= self.since_seq {
            self.since_seq = mark.seq;
            self.since_tick = Some(mark.tick);
        }
        self
    }
    #[must_use]
    pub fn raw(&self) -> &'a [DeliveredEvent] {
        let log = &self.server.events[self.seat.index()];
        &log[log.partition_point(|ev| ev.seq < self.since_seq)..]
    }
    pub fn all(&self) -> impl Iterator<Item = &'a DeliveredEvent> {
        self.raw().iter()
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.raw().len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.raw().is_empty()
    }
    #[must_use]
    pub fn find(&self, pred: impl Fn(&EventKind) -> bool) -> Option<&'a DeliveredEvent> {
        self.raw().iter().find(|ev| pred(&ev.kind))
    }

    #[track_caller]
    pub fn assert_order(&self, steps: &[CausalEvent]) {
        let raw = self.raw();
        let (mut cursor, mut matched) = (0usize, Vec::with_capacity(steps.len()));
        for (i, step) in steps.iter().enumerate() {
            let Some((off, ev)) = raw[cursor..]
                .iter()
                .enumerate()
                .find(|(_, ev)| step.matches(self.server, self.seat, &ev.kind))
            else {
                panic!(
                    "dotaoss_testkit: assert_order failed at step {i} ({}); matched: [{}]\n{}",
                    step.describe(),
                    matched.join(" -> "),
                    self.server.format_causal_trace(self.seat, self.since_seq)
                );
            };
            matched.push(format!(
                "{}@[{} t={}]",
                step.describe(),
                ev.seq,
                format_duration(ev.time)
            ));
            cursor += off + 1;
        }
    }

    fn check_event_pair(
        &self,
        strict: bool,
        (d1, p1): (&str, impl Fn(&EventKind) -> bool),
        (d2, p2): (&str, impl Fn(&EventKind) -> bool),
    ) -> (&'a DeliveredEvent, &'a DeliveredEvent) {
        let (op, rel) = if strict {
            ("assert_happens_before", "to happen strictly before")
        } else {
            ("assert_not_after", "not after")
        };
        let trace = || self.server.format_causal_trace(self.seat, self.since_seq);
        let e1 = self
            .find(p1)
            .unwrap_or_else(|| panic!("dotaoss_testkit: {op} missing '{d1}'\n{}", trace()));
        let e2 = self
            .find(p2)
            .unwrap_or_else(|| panic!("dotaoss_testkit: {op} missing '{d2}'\n{}", trace()));
        assert!(
            if strict {
                e1.seq < e2.seq
            } else {
                e1.seq <= e2.seq
            },
            "dotaoss_testkit: expected '{d1}' ({} t={}) {rel} '{d2}' ({} t={})\n{}",
            e1.seq,
            format_duration(e1.time),
            e2.seq,
            format_duration(e2.time),
            trace()
        );
        (e1, e2)
    }

    #[track_caller]
    pub fn assert_happens_before(
        &self,
        d1: &str,
        p1: impl Fn(&EventKind) -> bool,
        d2: &str,
        p2: impl Fn(&EventKind) -> bool,
    ) {
        self.check_event_pair(true, (d1, p1), (d2, p2));
    }

    #[track_caller]
    pub fn assert_not_after(
        &self,
        d1: &str,
        p1: impl Fn(&EventKind) -> bool,
        d2: &str,
        p2: impl Fn(&EventKind) -> bool,
    ) {
        self.check_event_pair(false, (d1, p1), (d2, p2));
    }

    #[track_caller]
    pub fn assert_never(&self, desc: &str, pred: impl Fn(&EventKind) -> bool) {
        if let Some(ev) = self.find(pred) {
            panic!(
                "dotaoss_testkit: expected '{desc}' never to occur, saw [{} t={}] {:?}\n{}",
                ev.seq,
                format_duration(ev.time),
                ev.kind,
                self.server.format_causal_trace(self.seat, self.since_seq)
            );
        }
    }

    #[track_caller]
    #[must_use]
    pub fn elapsed_between(
        &self,
        d1: &str,
        p1: impl Fn(&EventKind) -> bool,
        d2: &str,
        p2: impl Fn(&EventKind) -> bool,
    ) -> Duration {
        let (e1, e2) = self.check_event_pair(false, (d1, p1), (d2, p2));
        e2.time.saturating_sub(e1.time)
    }

    fn query<F>(&self, filter: F) -> EventQuery<'a, F> {
        EventQuery {
            events: self.raw(),
            server: self.server,
            viewer: self.seat,
            since_seq: self.since_seq,
            since_tick: self.since_tick,
            filter,
        }
    }

    #[track_caller]
    #[must_use]
    pub fn damaged(&self, victim: impl IntoActor) -> DamageQuery<'a> {
        let mut q = self.query(DamageFilter {
            target: EntityFilter::actor(self.server, self.seat, victim),
            ..DamageFilter::default()
        });
        q.filter.recorded_target = match victim.into_actor() {
            ActorRef::Seat(s) => Some(ActorRecId::Seat(s.seat)),
            ActorRef::Unit(u) => self.server.unit_rec_id(u.id()),
        };
        q
    }

    #[must_use]
    pub fn damaged_unit(&self, target: EntityId) -> DamageQuery<'a> {
        self.query(DamageFilter {
            target: EntityFilter::One(target),
            ..DamageFilter::default()
        })
    }

    log_queries!(
        damaged_any -> DamageQuery(DamageFilter),
        casts -> CastQuery(CastFilter),
        item_uses -> ItemUseQuery(ItemUseFilter),
        deaths -> DeathQuery(DeathFilter),
        heals -> HealQuery(HealFilter),
        misses -> MissedQuery(MissedFilter),
        attack_launched -> AttackLaunchQuery(AttackLaunchFilter),
        item_procs -> ItemProcQuery(ItemProcFilter),
    );
}

pub trait EventFilter: Copy {
    const LABEL: &'static str;
    fn matches(&self, ev: &DeliveredEvent) -> bool;
}

#[derive(Clone, Copy)]
pub struct EventQuery<'a, F> {
    events: &'a [DeliveredEvent],
    server: &'a TestServer,
    viewer: SeatHandle,
    since_seq: EventSeq,
    since_tick: Option<Tick>,
    filter: F,
}

impl<'a, F: EventFilter> EventQuery<'a, F> {
    #[must_use]
    pub fn since(mut self, mark: Checkpoint) -> Self {
        if mark.seq >= self.since_seq {
            self.since_seq = mark.seq;
            self.since_tick = Some(mark.tick);
        }
        self
    }
    pub fn iter(&self) -> impl Iterator<Item = &'a DeliveredEvent> + '_ {
        self.events
            .iter()
            .filter(|ev| ev.seq >= self.since_seq && self.filter.matches(ev))
    }
    #[must_use]
    pub fn any(&self) -> bool {
        self.iter().next().is_some()
    }
    #[must_use]
    pub fn count(&self) -> usize {
        self.iter().count()
    }
    #[must_use]
    pub fn times(&self) -> Vec<Duration> {
        self.iter().map(|ev| ev.time).collect()
    }
    #[must_use]
    pub fn first_seq(&self) -> Option<EventSeq> {
        self.iter().next().map(|ev| ev.seq)
    }
    #[must_use]
    pub fn first_time(&self) -> Option<Duration> {
        self.iter().next().map(|ev| ev.time)
    }

    #[track_caller]
    pub fn assert_any(&self) {
        assert!(
            self.any(),
            "dotaoss_testkit: expected at least one matching {} event\n{}",
            F::LABEL,
            self.server.format_causal_trace(self.viewer, self.since_seq)
        );
    }

    #[track_caller]
    pub fn assert_none(&self) {
        if let Some(ev) = self.iter().next() {
            panic!(
                "dotaoss_testkit: expected no matching {} events, but found [{} t={}] {:?}\n{}",
                F::LABEL,
                ev.seq,
                format_duration(ev.time),
                ev.kind,
                self.server.format_causal_trace(self.viewer, self.since_seq)
            );
        }
    }
}

macro_rules! define_event_query {
    (
        $query:ident / $filter:ident ( $label:literal ) {
            $( $field:ident : $fty:ty ),* $(,)?
        }
        matches($self:ident, $ev:ident) => $pat:pat if $cond:expr;
        seat: [ $( $sm:ident => $sf:ident ),* $(,)? ];
        actor: [ $( $am:ident => $af:ident ),* $(,)? ];
        one: [ $( $om:ident => $of:ident ),* $(,)? ];
        opt: [ $( $pm:ident ( $pt:ty ) => $pf:ident ),* $(,)? ];
    ) => {
        pub type $query<'a> = EventQuery<'a, $filter<'a>>;
        #[derive(Clone, Copy, Default)]
        pub struct $filter<'a> { $( $field: $fty ),* }
        impl EventFilter for $filter<'_> {
            const LABEL: &'static str = $label;
            fn matches(&$self, $ev: &DeliveredEvent) -> bool { matches!($ev.kind, $pat if $cond) }
        }
        impl<'a> $query<'a> {
            $( #[track_caller] #[must_use] pub fn $sm(mut self, seat: SeatHandle) -> Self { self.filter.$sf = EntityFilter::seat(self.server, self.viewer, seat); self } )*
            $( #[track_caller] #[must_use] pub fn $am(mut self, actor: impl IntoActor) -> Self { self.filter.$af = EntityFilter::actor(self.server, self.viewer, actor); self } )*
            $( #[must_use] pub const fn $om(mut self, id: EntityId) -> Self { self.filter.$of = EntityFilter::One(id); self } )*
            $( #[must_use] pub const fn $pm(mut self, val: $pt) -> Self { self.filter.$pf = Some(val); self } )*
        }
    };
}

define_event_query!(
    DamageQuery / DamageFilter("Damaged") {
        target: EntityFilter<'a>,
        source: EntityFilter<'a>,
        inflictor: Option<Inflictor>,
        auto_attack: bool,
        positive: bool,
        critical: bool,
        kind: Option<DamageKind>,
        removal: Option<bool>,
        recorded_target: Option<ActorRecId>,
    }
    matches(self, ev) => EventKind::Damaged { source, target, amount, kind, inflictor, removal, critical, .. }
        if self.target.matches(target) && self.source.matches_opt(source)
            && (!self.auto_attack || inflictor.is_none())
            && self.inflictor.is_none_or(|w| inflictor == Some(w))
            && (!self.positive || amount > 0) && (!self.critical || critical)
            && self.kind.is_none_or(|w| kind == w) && self.removal.is_none_or(|w| removal == w);
    seat: [by_source_seat => source]; actor: []; one: [by_source => source]; opt: [kind(DamageKind) => kind, removal(bool) => removal];
);
impl<'a> DamageQuery<'a> {
    #[must_use]
    pub fn by(mut self, inflictor: impl IntoInflictor) -> Self {
        self.filter.inflictor = Some(inflictor.resolve_inflictor());
        self.filter.auto_attack = false;
        self
    }
    #[must_use]
    pub const fn by_ability(mut self, ab: AbilityId) -> Self {
        self.filter.inflictor = Some(Inflictor::Ability(ab));
        self.filter.auto_attack = false;
        self
    }
    #[track_caller]
    #[must_use]
    pub fn by_item(self, item: impl IntoItem) -> Self {
        self.by(Inflictor::Item(item.resolve_item()))
    }
    #[must_use]
    pub const fn by_attack(mut self) -> Self {
        self.filter.inflictor = None;
        self.filter.auto_attack = true;
        self
    }
    #[must_use]
    pub const fn positive(mut self) -> Self {
        self.filter.positive = true;
        self
    }
    #[must_use]
    pub const fn critical(mut self) -> Self {
        self.filter.critical = true;
        self
    }
    #[must_use]
    pub fn amounts(&self) -> Vec<i32> {
        self.iter()
            .filter_map(|e| match e.kind {
                EventKind::Damaged { amount, .. } => Some(amount),
                _ => None,
            })
            .collect()
    }
    #[must_use]
    pub fn total(&self) -> i32 {
        let total: i32 = self.amounts().into_iter().sum();
        // Dota's damage events name the victim and the ability or item only: a total filtered by
        // source, criticals, removal or a map rule has no Dota counterpart and stays a raw read.
        let representable = matches!(self.filter.source, EntityFilter::Any)
            && !self.filter.critical
            && self.filter.removal.is_none()
            && !matches!(self.filter.inflictor, Some(Inflictor::MapRule(_)));
        if representable
            && !self.server.is_recording_suppressed()
            && let Some(rec_cell) = self.server.recorder.as_ref()
            && let Some(actor_id) = self.filter.recorded_target
            && let Ok(mut rec) = rec_cell.try_borrow_mut()
            && let Some(actor) = rec.actor_name(actor_id)
        {
            let dk = self.filter.kind.map(damage_kind_to_ir);
            let infl = if self.filter.auto_attack {
                Some("__attack__".to_string())
            } else {
                self.filter.inflictor.and_then(|inf| match inf {
                    Inflictor::Ability(ab) => {
                        crate::vscript::catalog::ability_key(ab).map(str::to_string)
                    }
                    Inflictor::Item(it) => {
                        crate::vscript::catalog::item_key(it).map(str::to_string)
                    }
                    _ => None,
                })
            };
            rec.record_damage_total_read(
                self.server.current_tick(),
                self.since_tick,
                actor,
                dk,
                infl,
                total,
            );
        }
        total
    }
}

define_event_query!(
    CastQuery / CastFilter("AbilityCast") { caster: EntityFilter<'a>, ability: Option<AbilityId> }
    matches(self, ev) => EventKind::AbilityCast { caster, ability, .. } if self.caster.matches(caster) && self.ability.is_none_or(|w| w == ability);
    seat: [by_seat => caster]; actor: []; one: []; opt: [ability(AbilityId) => ability];
);
define_event_query!(
    ItemUseQuery / ItemUseFilter("ItemUsed") { caster: EntityFilter<'a>, item: Option<ItemId> }
    matches(self, ev) => EventKind::ItemUsed { caster, item, .. } if self.caster.matches_opt(caster) && self.item.is_none_or(|w| w == item);
    seat: [by_seat => caster]; actor: []; one: []; opt: [];
);
impl<'a> ItemUseQuery<'a> {
    #[track_caller]
    #[must_use]
    pub fn item(mut self, item: impl IntoItem) -> Self {
        self.filter.item = Some(item.resolve_item());
        self
    }
}
define_event_query!(
    DeathQuery / DeathFilter("Died") { unit: EntityFilter<'a>, killer: EntityFilter<'a>, denied: Option<bool> }
    matches(self, ev) => EventKind::Died { unit, killer, denied, .. } if self.unit.matches(unit) && self.killer.matches_opt(killer) && self.denied.is_none_or(|w| denied == w);
    seat: [of_seat => unit, by_killer_seat => killer]; actor: []; one: [of_unit => unit]; opt: [denied(bool) => denied];
);
define_event_query!(
    HealQuery / HealFilter("Healed") { target: EntityFilter<'a>, source: EntityFilter<'a>, inflictor: Option<Inflictor> }
    matches(self, ev) => EventKind::Healed { source, target, inflictor, .. } if self.target.matches(target) && self.source.matches_opt(source) && self.inflictor.is_none_or(|w| inflictor == Some(w));
    seat: []; actor: [on => target, by_source => source]; one: []; opt: [];
);
impl<'a> HealQuery<'a> {
    #[must_use]
    pub fn by(mut self, inf: impl IntoInflictor) -> Self {
        self.filter.inflictor = Some(inf.resolve_inflictor());
        self
    }
    #[must_use]
    pub fn amounts(&self) -> Vec<i32> {
        self.iter()
            .filter_map(|e| match e.kind {
                EventKind::Healed { amount, .. } => Some(amount),
                _ => None,
            })
            .collect()
    }
    #[must_use]
    pub fn total(&self) -> i32 {
        self.amounts().into_iter().sum()
    }
    #[must_use]
    pub fn total_mana(&self) -> i32 {
        self.iter()
            .filter_map(|e| match e.kind {
                EventKind::Healed { mana, .. } => Some(mana),
                _ => None,
            })
            .sum()
    }
}
define_event_query!(
    MissedQuery / MissedFilter("Missed") { source: EntityFilter<'a>, target: EntityFilter<'a> }
    matches(self, ev) => EventKind::Missed { source, target } if self.source.matches_opt(source) && self.target.matches(target);
    seat: []; actor: [by => source, on => target]; one: []; opt: [];
);
define_event_query!(
    AttackLaunchQuery / AttackLaunchFilter("AttackLaunched") { attacker: EntityFilter<'a>, target: EntityFilter<'a> }
    matches(self, ev) => EventKind::AttackLaunched { attacker, target } if self.attacker.matches(attacker) && self.target.matches_opt(target);
    seat: []; actor: [by => attacker, on => target]; one: []; opt: [];
);
define_event_query!(
    ItemProcQuery / ItemProcFilter("Proc") { item: Option<ItemId>, carrier: EntityFilter<'a>, target: EntityFilter<'a> }
    matches(self, ev) => EventKind::Proc { inflictor: Inflictor::Item(item), carrier, target } if self.item.is_none_or(|w| w == item) && self.carrier.matches_opt(carrier) && self.target.matches_opt(target);
    seat: []; actor: [carrier => carrier, target => target]; one: []; opt: [];
);
impl<'a> ItemProcQuery<'a> {
    #[track_caller]
    #[must_use]
    pub fn item(mut self, item: impl IntoItem) -> Self {
        self.filter.item = Some(item.resolve_item());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::GroundZoneView;

    #[test]
    fn zone_remaining_follows_the_viewers_match_grid() {
        let ability = AbilityId::LIGHT_STRIKE_ARRAY;
        let raw = WorldView {
            ground_zones: vec![GroundZoneView {
                id: 0,
                inflictor: Inflictor::Ability(ability),
                team: Team::Radiant,
                at: Vec2::ZERO,
                shape: dotaoss_proto::ZoneShape::Circle { radius: 100 },
                host: None,
                remaining: Ticks::new(5),
                formation: Ticks::ZERO,
            }],
            ..WorldView::default()
        };
        for (hz, millis) in [(20, 250), (40, 125)] {
            let view = TeamView::new(&raw, TickRate::new(hz).unwrap());
            assert_eq!(
                view.ground_zone_remaining(ability),
                Some(Duration::from_millis(millis))
            );
        }
    }
}
