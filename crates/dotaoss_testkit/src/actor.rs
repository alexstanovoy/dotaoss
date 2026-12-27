//! Copy actor handles (`SeatHandle`, `UnitHandle`), fluent causal commands (`ActorCmd`),
//! bounded causal receipts (`OrderReceipt`), and scoped [`ActionResult`] captures.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;

#[cfg(feature = "parity")]
use dotaoss_core::admission::Verdict;
use dotaoss_proto::{
    AbilityId, AbilitySlot, AttackTarget, Cheat, ControlKind, DamageKind, DemoUnit, EffectId,
    EntityId, EventKind, Fixed, FlightEnd, HeroId, Inflictor, ItemId, ItemSlot, MapPos,
    ModifierSpec, NavTarget, Order, PutTarget, QueueMode, RecordedOrder, RejectReason, RuneKind,
    SeatOrder, StatusFlags, TakeTarget, Target, Team, UnitView, UpgradeKind, Vec2,
};

use crate::diag::format_duration;
use crate::server::TestServer;
use crate::view::{DamageQuery, DeliveredEvent, EventLog, UnitSnap};
use crate::vscript::catalog::{ability_key, item_key};
use crate::vscript::ir::{Pos2, WaitEventIr};
use crate::vscript::recorder::ScenarioRecorder;
use crate::{
    ActorRef, Checkpoint, DEFAULT_WAIT, DurationExt, IntoActor, IntoItem, IntoTalent, IntoTarget,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SeatHandle {
    pub(crate) seat: u8,
    pub(crate) team: Team,
    pub(crate) hero: HeroId,
}
impl SeatHandle {
    #[must_use]
    pub const fn index(self) -> usize {
        self.seat as usize
    }
    #[must_use]
    pub const fn team(self) -> Team {
        self.team
    }
    #[must_use]
    pub const fn hero(self) -> HeroId {
        self.hero
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnitHandle {
    pub(crate) controller: SeatHandle,
    pub(crate) id: EntityId,
    pub(crate) spectator_view: bool,
}
impl UnitHandle {
    pub(crate) const fn new(controller: SeatHandle, id: EntityId, spectator_view: bool) -> Self {
        Self {
            controller,
            id,
            spectator_view,
        }
    }
    #[must_use]
    pub const fn controller(self) -> SeatHandle {
        self.controller
    }
    #[must_use]
    pub const fn id(self) -> EntityId {
        self.id
    }
}

#[derive(Clone, Debug)]
#[must_use]
pub struct TryOrder {
    order: RecordedOrder,
    rejected: Vec<RejectReason>,
    recorder: Weak<RefCell<ScenarioRecorder>>,
    /// The recorded order step, so that an asserted outcome is exported to the Dota oracle.
    recorded_step: Option<usize>,
}

impl PartialEq for TryOrder {
    fn eq(&self, other: &Self) -> bool {
        self.order == other.order && self.rejected == other.rejected
    }
}
impl Eq for TryOrder {}

impl TryOrder {
    fn export_expectation(&self, rejected: bool) {
        if let Some(step) = self.recorded_step
            && let Some(rec) = self.recorder.upgrade()
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.expect_order_rejected(step, rejected);
        }
    }

    fn note_reason_read(&self) {
        // VScript can detect an outcome but provides no equivalent of the wire reason.
        if !self.rejected.is_empty()
            && let Some(rec) = self.recorder.upgrade()
        {
            rec.borrow_mut()
                .note_raw_read("specific order rejection reason".into());
        }
    }

    #[must_use]
    pub fn rejected(&self) -> &[RejectReason] {
        self.note_reason_read();
        &self.rejected
    }
    #[must_use]
    pub fn is_accepted(&self) -> bool {
        self.rejected.is_empty()
    }
    #[track_caller]
    pub fn expect_accepted(self) {
        self.export_expectation(false);
        assert!(
            self.rejected.is_empty(),
            "dotaoss_testkit: expected {:?} accepted, got {:?}",
            self.order,
            self.rejected
        );
    }
    #[track_caller]
    pub fn expect_any_rejected(self) {
        self.export_expectation(true);
        assert!(
            !self.rejected.is_empty(),
            "dotaoss_testkit: expected {:?} rejected, but accepted",
            self.order
        );
    }
    #[track_caller]
    pub fn expect_rejected(self, expected: RejectReason) {
        self.export_expectation(true);
        self.note_reason_read();
        assert!(
            self.rejected.contains(&expected),
            "dotaoss_testkit: expected {:?} rejected with {expected:?}, got {:?}",
            self.order,
            self.rejected
        );
    }
    /// Explicitly accepts either admission or rejection without asserting either,
    /// for scenarios that assert the observable post-condition instead of wire-time refusal.
    pub fn allow_rejected(self) {}
}

/// Scoped causal capture returned by [`OrderReceipt::until_hit_on`] and `capture_*` waiters.
pub struct ActionResult<'a> {
    server: &'a TestServer,
    viewer: SeatHandle,
    pub issued_seq: Checkpoint,
    pub elapsed: Duration,
}
impl<'a> ActionResult<'a> {
    #[track_caller]
    #[must_use]
    pub fn events(&self) -> EventLog<'a> {
        self.server.events_for(self.viewer).since(self.issued_seq)
    }
    #[track_caller]
    #[must_use]
    pub fn events_for(&self, viewer: SeatHandle) -> EventLog<'a> {
        self.server.events_for(viewer).since(self.issued_seq)
    }
    #[track_caller]
    #[must_use]
    pub fn damaged(&self, target: impl IntoActor) -> DamageQuery<'a> {
        self.events().damaged(target)
    }
    #[track_caller]
    #[must_use]
    pub fn damage_on(&self, target: impl IntoActor) -> i32 {
        self.damaged(target).total()
    }
    #[track_caller]
    #[must_use]
    pub fn amounts_on(&self, target: impl IntoActor) -> Vec<i32> {
        self.damaged(target).amounts()
    }
    #[track_caller]
    #[must_use]
    pub fn view(&self, actor: impl IntoActor) -> UnitSnap<'a> {
        self.server.actor_view(actor)
    }
    #[must_use]
    pub const fn server(&self) -> &'a TestServer {
        self.server
    }
}

#[derive(Clone, Copy, Debug)]
enum PendingKind {
    Move(Vec2),
    Cast(AbilityId),
    UseItem(ItemId),
    Attack,
}

pub struct ActorCmd<'a> {
    pub(crate) server: &'a mut TestServer,
    pub(crate) seat: SeatHandle,
    pub(crate) unit: Option<UnitHandle>,
}

pub struct OrderReceipt<'a> {
    cmd: ActorCmd<'a>,
    kind: PendingKind,
    actor_id: EntityId,
    origin_pos: Vec2,
    issued: Checkpoint,
    existing_projectiles: Vec<EntityId>,
}

macro_rules! cheat_cmds {
    ($( $vis:vis $name:ident ( $( $arg:ident : $ty:ty ),* ) => $expr:expr ),* $(,)?) => {
        $( #[track_caller] $vis fn $name(self, $( $arg : $ty ),*) -> Self { self.cheat($expr) } )*
    };
}
macro_rules! self_controls {
    ($( $name:ident => $ctrl:ident ),* $(,)?) => {
        $( #[track_caller] pub fn $name(self, d: Duration) -> Self { self.control(Target::None, ControlKind::$ctrl, d) } )*
    };
}
macro_rules! target_cheats {
    ($( $name:ident ( $target:ident $(, $arg:ident : $ty:ty )* ) => $expr:expr ),* $(,)?) => {
        $(
            #[track_caller]
            pub fn $name(self, $target: impl IntoTarget $(, $arg : $ty )*) -> Self {
                let $target = self.resolve($target);
                self.cheat($expr)
            }
        )*
    };
}
macro_rules! dur_target_cheats {
    ($( $name:ident ( $target:ident $(, $arg:ident : $ty:ty )* ; $ticks:ident ) => $expr:expr ),* $(,)?) => {
        $(
            #[track_caller]
            pub fn $name(self, $target: impl IntoTarget $(, $arg : $ty )*, duration: Duration) -> Self {
                let ($target, $ticks) = (
                    self.resolve($target),
                    dotaoss_proto::ModifierTicks::new(self.ticks_min1(duration))
                        .expect("modifier duration within protocol bounds"),
                );
                self.cheat($expr)
            }
        )*
    };
}
macro_rules! order_cmds {
    ($( $name:ident ( $( $arg:ident : $ty:ty ),* ) => $expr:expr ),* $(,)?) => {
        $( #[track_caller] pub fn $name(self, $( $arg : $ty ),*) -> Self { self.order($expr) } )*
    };
}
macro_rules! seat_order_cmds {
    ($( $name:ident ( $( $arg:ident : $ty:ty ),* ) => $expr:expr ),* $(,)?) => {
        $( #[track_caller] pub fn $name(self, $( $arg : $ty ),*) -> Self { self.server.seat_order_raw(self.seat.index(), $expr); self } )*
    };
}
macro_rules! slot_order_cmds {
    (ability: [ $( $afn:ident => $avar:ident ),* $(,)? ]; item_stash: [ $( $ifn:ident ( $( $ia:ident : $it:ty ),* ) => $iexpr:expr ),* $(,)? ];) => {
        $( #[track_caller] pub fn $afn(self, ability: AbilityId) -> Self { let slot = self.ability_slot(ability); self.order(Order::$avar { slot }) } )*
        $( #[track_caller] pub fn $ifn(self, item: impl IntoItem $(, $ia : $it )*) -> Self { let slot = self.item_slot_or_stash(item.resolve_item()); self.order($iexpr(slot)) } )*
    };
}

impl<'a> ActorCmd<'a> {
    pub(crate) fn for_seat(server: &'a mut TestServer, seat: SeatHandle) -> Self {
        Self {
            server,
            seat,
            unit: None,
        }
    }
    pub(crate) fn for_unit(server: &'a mut TestServer, unit: UnitHandle) -> Self {
        Self {
            server,
            seat: unit.controller,
            unit: Some(unit),
        }
    }

    fn unit_entity_id(&self) -> Option<EntityId> {
        self.unit
            .map(|u| self.server.resolve_unit_entity(self.seat.index(), u))
    }

    fn try_current_unit(&self) -> Option<&UnitView> {
        let idx = self.seat.index();
        match self.unit {
            Some(u) => self
                .server
                .try_resolve_unit_entity(idx, u)
                .and_then(|id| self.server.raw_view(idx).unit(id)),
            None => self.server.own_hero_view(idx),
        }
    }

    #[track_caller]
    fn current_snap(&self) -> UnitSnap<'_> {
        let raw = self.try_current_unit().unwrap_or_else(|| {
            panic!("dotaoss_testkit: actor for seat {} missing", self.seat.seat)
        });
        UnitSnap::new(raw, self.server.tick_rate())
    }
    #[track_caller]
    fn ability_slot(&self, ab: AbilityId) -> AbilitySlot {
        self.current_snap().ability_slot(ab)
    }
    #[track_caller]
    fn item_slot(&self, it: ItemId) -> ItemSlot {
        self.current_snap().item_slot(it)
    }
    #[track_caller]
    fn item_slot_or_stash(&self, item: ItemId) -> ItemSlot {
        if let Some(raw) = self.try_current_unit()
            && let Some(slot) = UnitSnap::new(raw, self.server.tick_rate()).slot_of(item)
        {
            return slot;
        }
        if self.unit.is_none()
            && let Some(slot) = self.server.player(self.seat).stash_slot_of(item)
        {
            return slot;
        }
        panic!(
            "dotaoss_testkit: seat {} lacks {item:?} in bag, tp, neutral, or stash",
            self.seat.seat
        )
    }
    #[track_caller]
    fn cast_order(&self, ab: AbilityId, target: impl IntoTarget) -> Order {
        Order::Cast {
            slot: self.ability_slot(ab),
            target: target.resolve_target(self.server, self.seat.index()),
        }
    }
    #[track_caller]
    fn use_item_order(&self, item: impl IntoItem, target: impl IntoTarget) -> (ItemId, Order) {
        let id = item.resolve_item();
        let (slot, target) = (
            self.item_slot(id),
            target.resolve_target(self.server, self.seat.index()),
        );
        (id, Order::Use { slot, target })
    }
    #[track_caller]
    fn send_order(self, order: Order, kind: PendingKind) -> OrderReceipt<'a> {
        let snap = self.current_snap();
        let (seat_idx, actor_id, origin_pos, issued) = (
            self.seat.index(),
            snap.id,
            snap.pos,
            self.server.checkpoint(),
        );
        let existing_projectiles = self
            .server
            .raw_view(seat_idx)
            .projectiles
            .iter()
            .filter(|p| p.source == Some(actor_id))
            .map(|p| p.id)
            .collect();
        let uid = self.unit_entity_id();
        self.server.order_raw(seat_idx, uid, order, QueueMode::Now);
        OrderReceipt {
            cmd: self,
            kind,
            actor_id,
            origin_pos,
            issued,
            existing_projectiles,
        }
    }

    /// Waits until this actor leaves `origin` by more than `radius` horizontally or lifts vertically
    /// (recording a causal `WaitEventIr::LeftPosition` wait with zero raw reads).
    #[track_caller]
    pub fn wait_left_position(self, origin: Vec2, radius: Fixed, timeout: Duration) -> Self {
        let tick_before = self.server.current_tick();
        let max_ticks = self.server.duration_to_ticks_min1(timeout);
        let (seat_idx, uid) = (self.seat.index(), self.unit_entity_id());
        let actor_id = self.current_snap().id;
        let issued = self.server.checkpoint();
        let max_steps = self.server.duration_to_ticks_ceil(timeout);
        self.server
            .suppress_depth
            .set(self.server.suppress_depth.get().saturating_add(1));
        let mut left = false;
        for elapsed in 0..=max_steps {
            let departed = self.try_current_unit().is_some_and(|u| {
                !u.pos.within(origin, radius) || u.forced.is_some_and(|f| f.height > radius)
            });
            if departed {
                left = true;
                break;
            }
            if elapsed < max_steps {
                self.server.step_ticks(1);
            }
        }
        self.server
            .suppress_depth
            .set(self.server.suppress_depth.get().saturating_sub(1));
        if !left {
            self.server.fail_diag(
                &format!(
                    "actor did not leave {origin:?} within {}",
                    format_duration(timeout)
                ),
                Some(seat_idx),
                uid,
                issued.seq,
                issued.time,
            );
        }
        if let Some(actor) = self.server.resolve_entity_rec_name(seat_idx, actor_id) {
            self.server.record_causal_wait(
                tick_before,
                self.server.current_tick(),
                WaitEventIr::LeftPosition {
                    actor,
                    pos: Pos2::from_vec2(origin),
                    radius: crate::observe::fixed_to_f64(radius),
                },
                max_ticks,
            );
        }
        self
    }
    #[track_caller]
    fn resolve(&self, target: impl IntoTarget) -> Target {
        target.resolve_target(self.server, self.seat.index())
    }
    #[track_caller]
    fn ticks_min1(&self, dur: Duration) -> u32 {
        self.server.duration_to_ticks_min1(dur)
    }

    // --- Actor-Scoped Staging & Cheats ---

    #[track_caller]
    pub fn cheat(self, cheat: Cheat) -> Self {
        let uid = self.unit_entity_id();
        self.server.cheat_raw(self.seat.index(), uid, cheat);
        self
    }
    #[track_caller]
    pub fn at(self, pos: Vec2) -> Self {
        self.cheat(Cheat::Teleport { at: pos }).stop()
    }
    #[track_caller]
    pub fn level(self, level: u8) -> Self {
        let cur = self.current_snap().level;
        if level > cur {
            self.cheat(Cheat::Levels { count: level - cur })
        } else {
            self
        }
    }
    #[track_caller]
    pub fn learn(self, ability: AbilityId, ranks: u8) -> Self {
        let uid = self.unit_entity_id();
        for _ in 0..ranks {
            let slot = self.ability_slot(ability);
            self.server.cheat_raw(
                self.seat.index(),
                uid,
                Cheat::LearnAbility {
                    slot: dotaoss_proto::AbilityListIndex::new(slot.index())
                        .expect("ability slot within ability list bounds"),
                },
            );
        }
        self
    }
    #[track_caller]
    pub fn talent(self, talent: impl IntoTalent) -> Self {
        let hero = self
            .try_current_unit()
            .and_then(|u| u.hero)
            .unwrap_or(self.seat.hero);
        self.order(Order::LearnTalent {
            talent: talent.resolve_talent(hero),
        })
    }
    #[track_caller]
    pub fn item(self, item: impl IntoItem) -> Self {
        self.cheat(Cheat::Item {
            item: item.resolve_item(),
        })
    }
    #[track_caller]
    pub fn set_gold(self, gold: i32) -> Self {
        let cur = self.server.player(self.seat).gold();
        let target = gold.clamp(0, dotaoss_proto::MAX_CHEAT_GOLD);
        if target != cur {
            self.cheat(Cheat::Gold {
                amount: dotaoss_proto::CheatGold::clamped(target.saturating_sub(cur)),
            })
        } else {
            self
        }
    }

    cheat_cmds!(
        pub experience(amount: u32) => Cheat::Experience { amount: dotaoss_proto::CheatExperience::new(amount).expect("experience within bounds") },
        pub max_abilities() => Cheat::MaxAbilities,
        pub unlearn_abilities() => Cheat::UnlearnAbilities,
        pub shard() => Cheat::ToggleUpgrade { scepter: false },
        pub scepter() => Cheat::ToggleUpgrade { scepter: true },
        pub refresh() => Cheat::Refresh,
        pub refresh_hero(spells: bool, health: bool) => Cheat::RefreshHero { what: dotaoss_proto::RefreshWhat::from_flags(spells, health).expect("refresh_hero requires spells or health") },
        pub reset_hero() => Cheat::ResetHero,
        pub remove_hero() => Cheat::RemoveHero,
        pub add_gold(amount: i32) => Cheat::Gold { amount: dotaoss_proto::CheatGold::new(amount).expect("gold delta within bounds") },
        pub reliable_gold(amount: i32) => Cheat::ReliableGold { amount: dotaoss_proto::CheatGold::new(amount).expect("reliable gold delta within bounds") },
        pub damage(amount: u16, kind: DamageKind) => Cheat::Damage { target: Target::None, amount: dotaoss_proto::CheatDamage::new(amount).expect("cheat damage within bounds"), kind },
        pub set_pools(health: u8, mana: u8) => Cheat::SetPools { health: dotaoss_proto::CheatHealthPct::new(health).expect("health pct within bounds"), mana: dotaoss_proto::CheatManaPct::new(mana).expect("mana pct within bounds") },
        pub set_vitals(hp: Option<i32>, mana: Option<i32>) => Cheat::SetVitals { target: Target::None, vitals: dotaoss_proto::CheatVitals::from_options(hp.map(|v| dotaoss_proto::CheatHp::new(v).expect("hp within bounds")), mana.map(|v| dotaoss_proto::CheatMana::new(v).expect("mana within bounds"))).expect("set_vitals requires hp or mana") },
        pub dispel(strong: bool, buffs: bool) => Cheat::Dispel { target: Target::None, strong, buffs },
        pub madstone(amount: u16) => Cheat::Madstone { amount: dotaoss_proto::CheatMadstone::new(amount).expect("madstone within bounds") },
        pub respawn() => Cheat::Respawn,
        pub invulnerable(on: bool) => Cheat::Invulnerable { on },
        pub suicide() => Cheat::Suicide,
        pub create_hero(hero: HeroId, enemy: bool, at: Vec2) => Cheat::CreateHero { hero, enemy, at },
        pub(crate) demo_dummy() => Cheat::DemoDummy,
        pub demo_swap_team() => Cheat::DemoSwapTeam,
        pub demo_change_hero(hero: HeroId) => Cheat::DemoChangeHero { hero },
        pub demo_rune(kind: RuneKind) => Cheat::DemoRune { kind },
        pub demo_spawn_unit(unit: DemoUnit) => Cheat::DemoSpawnUnit { unit },
    );

    target_cheats!(
        damage_on(target, amount: u16, kind: DamageKind) => Cheat::Damage { target, amount: dotaoss_proto::CheatDamage::new(amount).expect("cheat damage within bounds"), kind },
        hit(target, amount: u32, kind: DamageKind) => Cheat::Hit { target, amount: dotaoss_proto::CheatHitDamage::new(amount).expect("cheat hit damage within bounds"), kind, attributed: true },
        hit_unattributed(target, amount: u32, kind: DamageKind) => Cheat::Hit { target, amount: dotaoss_proto::CheatHitDamage::new(amount).expect("cheat hit damage within bounds"), kind, attributed: false },
        destroy(target) => Cheat::Destroy { target },
        clear_modifiers(target) => Cheat::ClearModifiers { target },
    );
    dur_target_cheats!(
        control(target, control: ControlKind; ticks) => Cheat::Control { target, control, ticks },
        stun(target; ticks) => Cheat::Stun { target, ticks },
        apply_modifier(target, spec: ModifierSpec; ticks) => Cheat::ApplyModifier { target, spec: dotaoss_proto::BoundedModifierSpec::new(spec).expect("bounded modifier spec"), ticks },
        spell_immune_on(target; ticks) => Cheat::SpellImmunity { target, ticks },
    );
    self_controls!(disarm_self => Disarm, root_self => Root, break_passives => Break, mute => Mute, hex => Hex, ethereal => Ethereal);
    #[track_caller]
    pub fn stun_self(self, d: Duration) -> Self {
        self.stun(Target::None, d)
    }
    #[track_caller]
    pub fn spell_immune(self, d: Duration) -> Self {
        self.spell_immune_on(Target::None, d)
    }
    #[track_caller]
    pub fn restore(self, health_bp: u16, mana_bp: u16, dur: Duration) -> Self {
        let ticks = dotaoss_proto::ModifierTicks::new(self.ticks_min1(dur))
            .expect("modifier duration within bounds");
        let amounts = dotaoss_proto::CheatRestore::from_bps(health_bp, mana_bp)
            .expect("restore requires non-zero health_bp or mana_bp within bounds");
        self.cheat(Cheat::Restore { amounts, ticks })
    }
    #[track_caller]
    pub fn reset_buyback(self) -> Self {
        self.server
            .cheat_raw(self.seat.index(), None, Cheat::ResetBuyback);
        self
    }

    // --- Real Wire Orders ---

    #[track_caller]
    pub fn order(self, order: Order) -> Self {
        let uid = self.unit_entity_id();
        self.server
            .order_raw(self.seat.index(), uid, order, QueueMode::Now);
        self
    }
    #[track_caller]
    pub fn order_queued(self, order: Order) -> Self {
        let uid = self.unit_entity_id();
        self.server
            .order_raw(self.seat.index(), uid, order, QueueMode::Append);
        self
    }
    #[track_caller]
    pub fn order_replace_queued(self, order: Order) -> Self {
        let uid = self.unit_entity_id();
        self.server
            .order_raw(self.seat.index(), uid, order, QueueMode::ReplaceQueued);
        self
    }

    #[track_caller]
    pub fn seat_order(self, order: SeatOrder) -> Self {
        self.server.seat_order_raw(self.seat.index(), order);
        self
    }

    seat_order_cmds!(
        buyback() => SeatOrder::Buyback,
        glyph() => SeatOrder::Glyph,
        scan(at: Vec2) => SeatOrder::Scan { at: MapPos::clamped(at) },
        eject_from_stash(slot: ItemSlot) => SeatOrder::EjectFromStash {
            slot: dotaoss_proto::StashSlot::from_item_slot(slot).expect("stash slot in 9..15"),
        },
    );
    order_cmds!(
        level_attribute() => Order::LearnAttributeBonus,
        sell_slot(slot: ItemSlot) => Order::Sell { slot },
        move_item(from: ItemSlot, to: ItemSlot) => Order::Swap { from, to },
        disassemble_slot(slot: ItemSlot) => Order::Disassemble { slot },
        choose_upgrade(upgrade: UpgradeKind, option: u8) => Order::ChooseUpgrade { upgrade, option: core::num::NonZeroU8::new(option).expect("upgrade option must be non-zero") },
        craft_neutral(artifact: u8, enchantment: u8) => Order::CraftNeutral { artifact: dotaoss_proto::ArtifactIndex::new(artifact).expect("artifact index < 8"), enchantment: dotaoss_proto::EnchantmentIndex::new(enchantment).expect("enchantment index < 8") },
        stop() => Order::Move { target: NavTarget::None },
        hold() => Order::Attack { target: AttackTarget::None },
        move_direction(toward: Vec2) => Order::MoveDirection { toward },
    );
    slot_order_cmds!(
        ability: [learn_ability_order => Learn, consume_edda => ConsumeEdda, toggle_auto => ToggleAuto];
        item_stash: [
            sell() => |slot| Order::Sell { slot },
            move_item_to(to: ItemSlot) => |from| Order::Swap { from, to },
            disassemble() => |slot| Order::Disassemble { slot },
            set_combine_lock(locked: bool) => |slot| Order::SetCombineLock { slot, locked },
        ];
    );

    #[track_caller]
    pub fn buy(self, item: impl IntoItem) -> Self {
        self.order(Order::Buy {
            item: item.resolve_item(),
        })
    }
    #[track_caller]
    pub fn drop_item(self, item: impl IntoItem, at: impl IntoTarget) -> Self {
        self.put_item(item, at)
    }
    #[track_caller]
    pub fn put_item(self, item: impl IntoItem, target: impl IntoTarget) -> Self {
        let slot = self.item_slot(item.resolve_item());
        let target = match self.resolve(target) {
            Target::None => PutTarget::None,
            Target::Pos(p) => PutTarget::Pos(p),
            Target::Unit(id) => PutTarget::Unit(id),
            other => panic!("put_item requires None, Pos, or Unit target, got {other:?}"),
        };
        self.order(Order::Put { slot, target })
    }
    #[track_caller]
    pub fn switch_ward(self, item: impl IntoItem) -> Self {
        let slot = self.item_slot(item.resolve_item());
        self.order(Order::SwitchWard { slot })
    }
    #[track_caller]
    pub fn take(self, target: impl IntoTarget) -> Self {
        let target = match self.resolve(target) {
            Target::Unit(id) => TakeTarget(id),
            other => panic!("take requires Unit target, got {other:?}"),
        };
        self.order(Order::Take { target })
    }
    #[track_caller]
    pub fn face_toward(self, target: impl IntoTarget) -> Self {
        let toward = match self.resolve(target) {
            Target::Pos(p) => p,
            Target::Unit(id) | Target::VectorUnit { unit: id, .. } => {
                self.server
                    .raw_view(self.seat.index())
                    .unit(id)
                    .expect("face_toward target not visible")
                    .pos
            }
            Target::Vector { start, .. } => start,
            Target::None => return self,
        };
        if self.current_snap().pos == toward {
            return self;
        }
        self.cheat(Cheat::SetFacing {
            target: Target::None,
            toward,
        })
    }

    // --- Chained Gameplay Orders ---

    #[track_caller]
    pub fn move_to(self, dest: Vec2) -> OrderReceipt<'a> {
        self.send_order(
            Order::Move {
                target: NavTarget::Pos(dest),
            },
            PendingKind::Move(dest),
        )
    }
    #[track_caller]
    pub fn attack(self, target: impl IntoTarget) -> OrderReceipt<'a> {
        let target = match self.resolve(target) {
            Target::None => AttackTarget::None,
            Target::Pos(p) => AttackTarget::Pos(p),
            Target::Unit(id) => AttackTarget::Unit(id),
            other => panic!("attack requires None, Pos, or Unit target, got {other:?}"),
        };
        self.send_order(Order::Attack { target }, PendingKind::Attack)
    }
    #[track_caller]
    pub fn cast(self, ab: AbilityId) -> OrderReceipt<'a> {
        self.cast_on(ab, Target::None)
    }
    #[track_caller]
    pub fn cast_on(self, ab: AbilityId, target: impl IntoTarget) -> OrderReceipt<'a> {
        let order = self.cast_order(ab, target);
        self.send_order(order, PendingKind::Cast(ab))
    }
    #[track_caller]
    pub fn cast_vector(
        self,
        ab: AbilityId,
        origin: impl IntoTarget,
        end: Vec2,
    ) -> OrderReceipt<'a> {
        let target = self.vector_target(origin, end);
        self.cast_on(ab, target)
    }
    #[track_caller]
    fn vector_target(&self, origin: impl IntoTarget, end: Vec2) -> Target {
        match self.resolve(origin) {
            Target::Unit(unit) => Target::VectorUnit { unit, end },
            Target::Pos(start) => Target::Vector { start, end },
            other => panic!("cast_vector requires unit or Vec2 origin, got {other:?}"),
        }
    }
    #[track_caller]
    pub fn use_item(self, item: impl IntoItem) -> OrderReceipt<'a> {
        self.use_item_on(item, Target::None)
    }
    #[track_caller]
    pub fn use_item_on(self, item: impl IntoItem, target: impl IntoTarget) -> OrderReceipt<'a> {
        let (id, order) = self.use_item_order(item, target);
        self.send_order(order, PendingKind::UseItem(id))
    }
    #[track_caller]
    pub fn use_slot_on(self, slot: ItemSlot, target: impl IntoTarget) -> Self {
        let target = self.resolve(target);
        self.order(Order::Use { slot, target })
    }
    #[track_caller]
    pub fn backpack(self, item: impl IntoItem, bp_idx: u8) -> Self {
        assert!(bp_idx < 3, "backpack index must be 0..3, got {bp_idx}");
        self.move_item_to(
            item,
            ItemSlot::new(dotaoss_proto::INVENTORY_SLOTS as u8 + bp_idx).expect("backpack slot"),
        )
    }
    #[track_caller]
    pub fn unbackpack(self, item: impl IntoItem, bag_idx: u8) -> Self {
        assert!(bag_idx < 6, "inventory index must be 0..6, got {bag_idx}");
        self.move_item_to(item, ItemSlot::new(bag_idx).expect("bag slot"))
    }
    #[track_caller]
    pub fn skills(mut self, list: &[(AbilityId, u8)]) -> Self {
        for &(ab, r) in list {
            self = self.learn(ab, r);
        }
        self
    }
    #[track_caller]
    pub fn items(mut self, list: &[ItemId]) -> Self {
        for &it in list {
            self = self.item(it);
        }
        self
    }
    #[track_caller]
    pub fn use_neutral(self) -> OrderReceipt<'a> {
        self.use_neutral_on(Target::None)
    }
    #[track_caller]
    pub fn use_neutral_on(self, target: impl IntoTarget) -> OrderReceipt<'a> {
        let snap = self.current_snap();
        let id = snap.neutral.and_then(|n| n.artifact).unwrap_or_else(|| {
            panic!(
                "seat {} unit {:?} has no neutral artifact",
                self.seat.seat, snap.id
            )
        });
        let target = self.resolve(target);
        self.send_order(
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target,
            },
            PendingKind::UseItem(id),
        )
    }

    // --- Rejection & Order-Legality Parity ---

    pub fn try_order(self, order: Order) -> TryOrder {
        let uid = self.unit_entity_id();
        let recorded = RecordedOrder::Unit {
            unit: uid,
            order,
            queue: QueueMode::Now,
        };
        let rejected = self
            .server
            .issue_raw(self.seat.index(), uid, order, QueueMode::Now);
        let recorded_step = self
            .server
            .recorder
            .as_ref()
            .and_then(|rec| rec.try_borrow_mut().ok()?.take_last_try_step());
        let recorder = self
            .server
            .recorder
            .as_ref()
            .map(Rc::downgrade)
            .unwrap_or_default();
        TryOrder {
            order: recorded,
            rejected,
            recorder,
            recorded_step,
        }
    }
    pub fn try_seat_order(self, order: SeatOrder) -> TryOrder {
        let recorded = RecordedOrder::Seat(order);
        let rejected = self.server.issue_seat_raw(self.seat.index(), order);
        let recorded_step = self
            .server
            .recorder
            .as_ref()
            .and_then(|rec| rec.try_borrow_mut().ok()?.take_last_try_step());
        let recorder = self
            .server
            .recorder
            .as_ref()
            .map(Rc::downgrade)
            .unwrap_or_default();
        TryOrder {
            order: recorded,
            rejected,
            recorder,
            recorded_step,
        }
    }
    pub fn try_cheat(self, cheat: Cheat) -> TryOrder {
        let uid = self.unit_entity_id();
        let recorded = RecordedOrder::Cheat {
            unit: uid,
            cheat: Box::new(cheat),
        };
        let rejected = self.server.issue_cheat_raw(self.seat.index(), uid, cheat);
        let recorded_step = self
            .server
            .recorder
            .as_ref()
            .and_then(|rec| rec.try_borrow_mut().ok()?.take_last_try_step());
        let recorder = self
            .server
            .recorder
            .as_ref()
            .map(Rc::downgrade)
            .unwrap_or_default();
        TryOrder {
            order: recorded,
            rejected,
            recorder,
            recorded_step,
        }
    }
    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn try_order_with_parity(self, order: Order) -> (Verdict, TryOrder) {
        let uid = self.unit_entity_id();
        self.server.note_raw_read(|| "client order legality".into());
        let verdict = self.server.sessions[self.seat.index()]
            .session()
            .admission_facts()
            .expect("Facts")
            .admit(uid, order, QueueMode::Now);
        let outcome = self.try_order(order);
        match verdict {
            Verdict::Legal => assert!(
                outcome.is_accepted(),
                "order legality contradiction for {order:?}: Legal vs {:?}",
                outcome.rejected()
            ),
            Verdict::Illegal(r) => assert!(
                !outcome.is_accepted(),
                "order legality contradiction for {order:?}: Illegal({r:?}) vs accepted"
            ),
            Verdict::Unknown(_) => {}
        }
        (verdict, outcome)
    }
    pub fn try_move_to(self, dest: Vec2) -> TryOrder {
        self.try_order(Order::Move {
            target: NavTarget::Pos(dest),
        })
    }
    #[track_caller]
    pub fn try_cast(self, ab: AbilityId) -> TryOrder {
        self.try_cast_on(ab, Target::None)
    }
    #[track_caller]
    pub fn try_cast_on(self, ab: AbilityId, target: impl IntoTarget) -> TryOrder {
        let order = self.cast_order(ab, target);
        self.try_order(order)
    }
    #[track_caller]
    pub fn try_cast_vector(self, ab: AbilityId, origin: impl IntoTarget, end: Vec2) -> TryOrder {
        let target = self.vector_target(origin, end);
        self.try_cast_on(ab, target)
    }
    #[track_caller]
    pub fn try_use_item(self, item: impl IntoItem) -> TryOrder {
        self.try_use_item_on(item, Target::None)
    }
    #[track_caller]
    pub fn try_use_item_on(self, item: impl IntoItem, target: impl IntoTarget) -> TryOrder {
        let (_, order) = self.use_item_order(item, target);
        self.try_order(order)
    }
    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_order_parity(&self, order: Order, expected: Verdict) {
        assert_eq!(
            self.server
                .assert_order_parity(self.seat, self.unit_entity_id(), order),
            expected,
            "order legality verdict for {order:?}"
        );
    }
    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_exact_parity(&self, order: Order) -> Verdict {
        self.server
            .assert_exact_parity(self.seat, self.unit_entity_id(), order, QueueMode::Now)
    }
    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_exact_seat_parity(&self, order: SeatOrder) -> Verdict {
        self.server.assert_exact_seat_parity(self.seat, order)
    }
    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_exact_cheat_parity(&self, cheat: Cheat) -> Verdict {
        self.server
            .assert_exact_cheat_parity(self.seat, self.unit_entity_id(), cheat)
    }
    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_cast_parity(&self, ab: AbilityId, target: impl IntoTarget, expected: Verdict) {
        self.assert_order_parity(self.cast_order(ab, target), expected);
    }
    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn check_cast_parity(&self, ab: AbilityId, target: impl IntoTarget) -> Verdict {
        self.server.assert_order_parity(
            self.seat,
            self.unit_entity_id(),
            self.cast_order(ab, target),
        )
    }
}

macro_rules! receipt_defaults {
    ($( $short:ident ( $( $arg:ident : $ty:ty ),* ) -> $ret:ty => $target:ident ),* $(,)?) => {
        $(
            #[track_caller]
            pub fn $short(self $(, $arg : $ty )*) -> $ret { self.$target($( $arg, )* DEFAULT_WAIT) }
        )*
    };
}

impl<'a> OrderReceipt<'a> {
    fn events_since_issue(&self) -> &[DeliveredEvent] {
        let log = &self.cmd.server.events[self.cmd.seat.index()];
        &log[log.partition_point(|ev| ev.seq < self.issued.seq)..]
    }

    fn into_action_result(self) -> ActionResult<'a> {
        ActionResult {
            elapsed: self.cmd.server.game_time().saturating_sub(self.issued.time),
            server: self.cmd.server,
            viewer: self.cmd.seat,
            issued_seq: self.issued,
        }
    }

    #[track_caller]
    fn fail(&self, focus_seat: usize, focus_unit: Option<EntityId>, reason: &str) -> ! {
        self.cmd.server.fail_diag(
            reason,
            Some(focus_seat),
            focus_unit,
            self.issued.seq,
            self.issued.time,
        )
    }

    #[track_caller]
    fn wait_for(
        mut self,
        timeout: Duration,
        focus_seat: usize,
        focus_unit: Option<EntityId>,
        desc: &str,
        mut pred: impl FnMut(&mut Self) -> bool,
    ) -> Self {
        let max_steps = self.cmd.server.duration_to_ticks_ceil(timeout);
        self.cmd
            .server
            .suppress_depth
            .set(self.cmd.server.suppress_depth.get().saturating_add(1));
        for elapsed in 0..=max_steps {
            if pred(&mut self) {
                self.cmd
                    .server
                    .suppress_depth
                    .set(self.cmd.server.suppress_depth.get().saturating_sub(1));
                return self;
            }
            if elapsed < max_steps {
                self.cmd.server.step_ticks(1);
            }
        }
        self.cmd
            .server
            .suppress_depth
            .set(self.cmd.server.suppress_depth.get().saturating_sub(1));
        self.fail(
            focus_seat,
            focus_unit,
            &format!("{desc} within {}", format_duration(timeout)),
        )
    }

    fn attack_landed(&self) -> bool {
        let actor = self.actor_id;
        self.events_since_issue().iter().any(|ev| {
            matches!(ev.kind, EventKind::Damaged { source: Some(s), inflictor: None, .. } | EventKind::Missed { source: Some(s), .. } if s == actor)
        })
    }

    fn record_missiles(&self, want: Inflictor, seen: &mut Vec<EntityId>) {
        for p in &self.cmd.server.raw_view(self.cmd.seat.index()).projectiles {
            if p.source == Some(self.actor_id)
                && p.inflictor == Some(want)
                && !self.existing_projectiles.contains(&p.id)
                && !seen.contains(&p.id)
            {
                seen.push(p.id);
            }
        }
        for ev in self.events_since_issue() {
            if let EventKind::ProjectileLaunched {
                missile,
                source,
                inflictor: Some(inf),
                ..
            } = &ev.kind
                && *inf == want
                && source.as_deref() == Some(&self.actor_id)
                && !seen.contains(missile)
            {
                seen.push(*missile);
            }
        }
    }

    fn projectile_launched(&self, want: Inflictor) -> bool {
        let mut seen = Vec::new();
        self.record_missiles(want, &mut seen);
        !seen.is_empty() || self.inflictor_hit(want, &seen)
    }

    fn inflictor_hit(&self, want: Inflictor, seen: &[EntityId]) -> bool {
        let (actor, events) = (self.actor_id, self.events_since_issue());
        events.iter().any(|ev| {
            matches!(ev.kind, EventKind::Damaged { source: Some(s), inflictor: Some(inf), .. } if s == actor && inf == want)
                || matches!(ev.kind, EventKind::Landed { caster: Some(s), inflictor, .. } if s == actor && inflictor == want)
                || (!seen.is_empty()
                    && matches!(ev.kind, EventKind::ProjectileEnded { missile, reason: FlightEnd::Impact, .. } if seen.contains(&missile)))
        })
    }

    fn committed(&self, kind: PendingKind) -> bool {
        let actor = self.actor_id;
        self.events_since_issue().iter().any(|ev| match kind {
            PendingKind::Cast(id) => matches!(ev.kind, EventKind::AbilityCast { caster, ability, .. } if caster == actor && ability == id),
            PendingKind::UseItem(id) => matches!(ev.kind, EventKind::ItemUsed { caster, item, .. } if caster == Some(actor) && item == id),
            _ => false,
        })
    }

    #[track_caller]
    fn wait_move_arrival(self, dest: Vec2, timeout: Duration) -> ActorCmd<'a> {
        let tick_before = self.cmd.server.current_tick();
        let max_ticks = self.cmd.server.duration_to_ticks_min1(timeout);
        let (seat_idx, uid) = (self.cmd.seat.index(), self.cmd.unit_entity_id());
        let stall_steps = self.cmd.server.duration_to_ticks_ceil(130.ms()).max(4);
        let init = self.cmd.current_snap();
        let (mut prev_pos, mut prev_facing, mut stationary, mut step) =
            (init.pos, init.facing, 0u32, 0u32);
        let desc = format!("Move({dest:?}) did not arrive");
        let r = self.wait_for(timeout, seat_idx, uid, &desc, |r| {
            let Some(u) = r.cmd.try_current_unit() else {
                r.fail(
                    seat_idx,
                    uid,
                    &format!("actor disappeared while moving to {dest:?}"),
                );
            };
            let idle = u.action.is_none();
            let arrived = u.pos.within(dest, Fixed::from_int(24));
            if arrived && u.queue().is_empty() && idle {
                return true;
            }
            let blocked = u.statuses.bits & (StatusFlags::STUNNED | StatusFlags::ROOTED) != 0;
            stationary = if u.pos == prev_pos && u.facing == prev_facing && !blocked && idle {
                stationary + 1
            } else {
                0
            };
            (prev_pos, prev_facing) = (u.pos, u.facing);
            if step >= 2 && stationary >= stall_steps && u.queue().is_empty() && !arrived {
                r.fail(
                    seat_idx,
                    uid,
                    &format!(
                        "Move({dest:?}) stalled at {:?} without reaching destination",
                        u.pos
                    ),
                );
            }
            step += 1;
            false
        });
        if let Some(actor) = r.cmd.server.resolve_entity_rec_name(seat_idx, r.actor_id) {
            r.cmd.server.record_causal_wait(
                tick_before,
                r.cmd.server.current_tick(),
                WaitEventIr::Arrived {
                    actor,
                    pos: Pos2::from_vec2(dest),
                    radius: 24.0,
                },
                max_ticks,
            );
        }
        r.cmd
    }

    #[track_caller]
    pub fn until_completed(self) -> ActorCmd<'a> {
        if let PendingKind::Move(dest) = self.kind {
            return self.wait_move_arrival(dest, DEFAULT_WAIT);
        }
        let tick_before = self.cmd.server.current_tick();
        let max_ticks = self.cmd.server.duration_to_ticks_min1(DEFAULT_WAIT);
        let (seat_idx, uid) = (self.cmd.seat.index(), self.cmd.unit_entity_id());
        let desc = format!("{:?} did not complete", self.kind);
        let r = self.wait_for(DEFAULT_WAIT, seat_idx, uid, &desc, |r| match r.kind {
            PendingKind::Move(_) => unreachable!(),
            PendingKind::Cast(_) | PendingKind::UseItem(_) => {
                let Some(u) = r.cmd.try_current_unit() else {
                    r.fail(
                        seat_idx,
                        uid,
                        &format!("actor disappeared during {:?}", r.kind),
                    );
                };
                let in_cast = u
                    .action
                    .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::CastPoint);
                let in_channel = u
                    .action
                    .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::Channel);
                let busy = matches!(r.kind, PendingKind::Cast(_)) && in_cast
                    || matches!(r.kind, PendingKind::UseItem(_)) && u.active_item().is_some();
                r.committed(r.kind) && !busy && !in_channel && u.queue().is_empty()
            }
            PendingKind::Attack => r.attack_landed(),
        });
        let event =
            match r.kind {
                PendingKind::Move(_) => unreachable!(),
                PendingKind::Cast(ab) => r
                    .cmd
                    .server
                    .resolve_entity_rec_name(seat_idx, r.actor_id)
                    .and_then(|actor| {
                        ability_key(ab).map(|k| WaitEventIr::CastComplete {
                            actor,
                            ability_key: k.to_string(),
                            wait_channel: true,
                        })
                    }),
                PendingKind::UseItem(it) => r
                    .cmd
                    .server
                    .resolve_entity_rec_name(seat_idx, r.actor_id)
                    .and_then(|actor| {
                        item_key(it).map(|k| WaitEventIr::ItemUsed {
                            actor,
                            item_key: k.to_string(),
                        })
                    }),
                PendingKind::Attack => r.events_since_issue().iter().rev().find_map(|ev| match &ev
                    .kind
                {
                    EventKind::Damaged {
                        target,
                        inflictor: None,
                        ..
                    } => r
                        .cmd
                        .server
                        .resolve_entity_rec_name(seat_idx, *target)
                        .map(|victim| WaitEventIr::Damage {
                            victim,
                            inflictor: Some("__attack__".to_string()),
                        }),
                    _ => None,
                }),
            };
        if let Some(event) = event {
            r.cmd.server.record_causal_wait(
                tick_before,
                r.cmd.server.current_tick(),
                event,
                max_ticks,
            );
        }
        r.cmd
    }

    receipt_defaults!(
        until_arrived() -> ActorCmd<'a> => until_arrived_within,
        until_departed() -> ActorCmd<'a> => until_departed_within,
        until_cast() -> ActorCmd<'a> => until_cast_within,
        until_launched() -> ActorCmd<'a> => until_launched_within,
        until_hit() -> ActorCmd<'a> => until_hit_within,
        until_hit_on(target: impl IntoTarget) -> ActionResult<'a> => until_hit_on_within,
        until_effect(target: impl IntoActor, eff: EffectId) -> ActorCmd<'a> => until_effect_within,
        until_damage_on(victim: impl IntoActor) -> ActorCmd<'a> => until_damage_on_within,
    );

    #[track_caller]
    pub fn until_arrived_within(self, timeout: Duration) -> ActorCmd<'a> {
        let PendingKind::Move(dest) = self.kind else {
            panic!("until_arrived requires a Move order");
        };
        self.wait_move_arrival(dest, timeout)
    }

    /// Waits until the ordered actor leaves its issue-time position (horizontally or vertically),
    /// recording a causal `WaitEventIr::LeftPosition` wait for leap takeoff / motion onset.
    #[track_caller]
    pub fn until_departed_within(self, timeout: Duration) -> ActorCmd<'a> {
        let origin = self.origin_pos;
        self.cmd.wait_left_position(origin, Fixed::ONE, timeout)
    }

    #[track_caller]
    fn wait_cast_inner(self, timeout: Duration) -> Self {
        assert!(
            matches!(self.kind, PendingKind::Cast(_) | PendingKind::UseItem(_)),
            "until_cast requires Cast or UseItem"
        );
        let tick_before = self.cmd.server.current_tick();
        let max_ticks = self.cmd.server.duration_to_ticks_min1(timeout);
        let (seat_idx, uid) = (self.cmd.seat.index(), self.cmd.unit_entity_id());
        let desc = format!("{:?} by {:?} did not commit", self.kind, self.actor_id);
        let r = self.wait_for(timeout, seat_idx, uid, &desc, |r| r.committed(r.kind));
        if let Some(actor) = r.cmd.server.resolve_entity_rec_name(seat_idx, r.actor_id) {
            let ev = match r.kind {
                PendingKind::Cast(ab) => ability_key(ab).map(|k| WaitEventIr::CastComplete {
                    actor,
                    ability_key: k.to_string(),
                    wait_channel: false,
                }),
                PendingKind::UseItem(it) => item_key(it).map(|k| WaitEventIr::ItemUsed {
                    actor,
                    item_key: k.to_string(),
                }),
                _ => None,
            };
            if let Some(event) = ev {
                r.cmd.server.record_causal_wait(
                    tick_before,
                    r.cmd.server.current_tick(),
                    event,
                    max_ticks,
                );
            }
        }
        r
    }
    #[track_caller]
    pub fn until_cast_within(self, timeout: Duration) -> ActorCmd<'a> {
        self.wait_cast_inner(timeout).cmd
    }
    #[track_caller]
    pub fn capture_cast(self) -> ActionResult<'a> {
        self.wait_cast_inner(DEFAULT_WAIT).into_action_result()
    }

    #[track_caller]
    pub fn until_launched_within(self, timeout: Duration) -> ActorCmd<'a> {
        assert!(
            !matches!(self.kind, PendingKind::Move(_)),
            "until_launched requires Attack, Cast, or UseItem"
        );
        let tick_before = self.cmd.server.current_tick();
        let max_ticks = self.cmd.server.duration_to_ticks_min1(timeout);
        let (seat_idx, uid) = (self.cmd.seat.index(), self.cmd.unit_entity_id());
        let desc = format!("{:?} by {:?} did not launch", self.kind, self.actor_id);
        let r = self.wait_for(timeout, seat_idx, uid, &desc, |r| match r.kind {
            PendingKind::Attack => r.events_since_issue().iter().any(|ev| matches!(ev.kind, EventKind::AttackLaunched { attacker, .. } if attacker == r.actor_id)),
            PendingKind::Cast(ab) => r.projectile_launched(Inflictor::Ability(ab)),
            PendingKind::UseItem(it) => r.projectile_launched(Inflictor::Item(it)),
            PendingKind::Move(_) => unreachable!(),
        });
        if let Some(actor) = r.cmd.server.resolve_entity_rec_name(seat_idx, r.actor_id) {
            let ev = match r.kind {
                PendingKind::Cast(ab) => ability_key(ab).map(|k| WaitEventIr::CastComplete {
                    actor,
                    ability_key: k.to_string(),
                    wait_channel: false,
                }),
                PendingKind::UseItem(it) => item_key(it).map(|k| WaitEventIr::ItemUsed {
                    actor,
                    item_key: k.to_string(),
                }),
                PendingKind::Attack | PendingKind::Move(_) => None,
            };
            if let Some(event) = ev {
                r.cmd.server.record_causal_wait(
                    tick_before,
                    r.cmd.server.current_tick(),
                    event,
                    max_ticks,
                );
            }
        }
        r.cmd
    }

    #[track_caller]
    fn wait_hit_inner(self, timeout: Duration) -> Self {
        assert!(
            !matches!(self.kind, PendingKind::Move(_)),
            "until_hit requires Attack, Cast, or UseItem"
        );
        let tick_before = self.cmd.server.current_tick();
        let max_ticks = self.cmd.server.duration_to_ticks_min1(timeout);
        let (seat_idx, uid) = (self.cmd.seat.index(), self.cmd.unit_entity_id());
        let desc = format!("{:?} by {:?} did not hit", self.kind, self.actor_id);
        let mut seen = Vec::new();
        let r = self.wait_for(timeout, seat_idx, uid, &desc, |r| match r.kind {
            PendingKind::Attack => r.attack_landed(),
            PendingKind::Cast(ab) => r.track_and_hit(Inflictor::Ability(ab), &mut seen),
            PendingKind::UseItem(it) => r.track_and_hit(Inflictor::Item(it), &mut seen),
            PendingKind::Move(_) => unreachable!(),
        });
        let hit_event =
            r.events_since_issue()
                .iter()
                .rev()
                .find_map(|ev| match (r.kind, &ev.kind) {
                    (
                        PendingKind::Attack,
                        EventKind::Damaged {
                            target,
                            inflictor: None,
                            ..
                        },
                    ) => {
                        let victim = r.cmd.server.resolve_entity_rec_name(seat_idx, *target)?;
                        Some(WaitEventIr::Damage {
                            victim,
                            inflictor: Some("__attack__".to_string()),
                        })
                    }
                    (
                        PendingKind::Cast(ab),
                        EventKind::Damaged {
                            target,
                            inflictor: Some(Inflictor::Ability(id)),
                            ..
                        },
                    ) if *id == ab => {
                        let victim = r.cmd.server.resolve_entity_rec_name(seat_idx, *target)?;
                        Some(WaitEventIr::Damage {
                            victim,
                            inflictor: ability_key(ab).map(str::to_string),
                        })
                    }
                    (
                        PendingKind::UseItem(it),
                        EventKind::Damaged {
                            target,
                            inflictor: Some(Inflictor::Item(id)),
                            ..
                        },
                    ) if *id == it => {
                        let victim = r.cmd.server.resolve_entity_rec_name(seat_idx, *target)?;
                        Some(WaitEventIr::Damage {
                            victim,
                            inflictor: item_key(it).map(str::to_string),
                        })
                    }
                    _ => None,
                });
        if let Some(event) = hit_event {
            r.cmd.server.record_causal_wait(
                tick_before,
                r.cmd.server.current_tick(),
                event,
                max_ticks,
            );
        }
        r
    }
    fn track_and_hit(&self, want: Inflictor, seen: &mut Vec<EntityId>) -> bool {
        self.record_missiles(want, seen);
        self.inflictor_hit(want, seen)
    }
    #[track_caller]
    pub fn until_hit_within(self, timeout: Duration) -> ActorCmd<'a> {
        self.wait_hit_inner(timeout).cmd
    }
    #[track_caller]
    pub fn capture_hit(self) -> ActionResult<'a> {
        self.wait_hit_inner(DEFAULT_WAIT).into_action_result()
    }

    #[track_caller]
    pub fn until_hit_on_within(
        self,
        target: impl IntoTarget,
        timeout: Duration,
    ) -> ActionResult<'a> {
        let tick_before = self.cmd.server.current_tick();
        let max_ticks = self.cmd.server.duration_to_ticks_min1(timeout);
        let seat_idx = self.cmd.seat.index();
        let Target::Unit(tgt_id) = target.resolve_target(self.cmd.server, seat_idx) else {
            panic!("dotaoss_testkit: until_hit_on requires a unit target");
        };
        let desc = format!(
            "{:?} by {:?} did not hit target {tgt_id:?}",
            self.kind, self.actor_id
        );
        let r = self.wait_for(timeout, seat_idx, Some(tgt_id), &desc, |r| {
            r.events_since_issue().iter().any(|ev| match r.kind {
                PendingKind::Attack => matches!(ev.kind, EventKind::Damaged { source: Some(s), target: t, inflictor: None, .. } | EventKind::Missed { source: Some(s), target: t } if s == r.actor_id && t == tgt_id),
                PendingKind::Cast(ab) => matches!(ev.kind, EventKind::Damaged { target: t, inflictor: Some(Inflictor::Ability(id)), .. } if t == tgt_id && id == ab),
                PendingKind::UseItem(it) => matches!(ev.kind, EventKind::Damaged { target: t, inflictor: Some(Inflictor::Item(id)), .. } if t == tgt_id && id == it),
                PendingKind::Move(_) => panic!("until_hit_on requires Attack, Cast, or UseItem"),
            })
        });
        let damaged_target = r.events_since_issue().iter().any(|ev| match r.kind {
            PendingKind::Attack => matches!(
                ev.kind,
                EventKind::Damaged {
                    source: Some(s),
                    target: t,
                    inflictor: None,
                    ..
                } if s == r.actor_id && t == tgt_id
            ),
            PendingKind::Cast(ab) => matches!(
                ev.kind,
                EventKind::Damaged {
                    target: t,
                    inflictor: Some(Inflictor::Ability(id)),
                    ..
                } if t == tgt_id && id == ab
            ),
            PendingKind::UseItem(it) => matches!(
                ev.kind,
                EventKind::Damaged {
                    target: t,
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if t == tgt_id && id == it
            ),
            PendingKind::Move(_) => false,
        });
        let victim = match target.target_actor() {
            Some(actor) => r.cmd.server.resolve_actor_rec_name(actor),
            None => r.cmd.server.resolve_entity_rec_name(seat_idx, tgt_id),
        };
        if damaged_target && let Some(victim) = victim {
            let inflictor = match r.kind {
                PendingKind::Attack => Some("__attack__".to_string()),
                PendingKind::Cast(ab) => ability_key(ab).map(str::to_string),
                PendingKind::UseItem(it) => item_key(it).map(str::to_string),
                PendingKind::Move(_) => None,
            };
            r.cmd.server.record_causal_wait(
                tick_before,
                r.cmd.server.current_tick(),
                WaitEventIr::Damage { victim, inflictor },
                max_ticks,
            );
        }
        r.into_action_result()
    }

    #[track_caller]
    pub fn until_effect_within(
        self,
        target: impl IntoActor,
        eff: EffectId,
        timeout: Duration,
    ) -> ActorCmd<'a> {
        let tick_before = self.cmd.server.current_tick();
        let max_ticks = self.cmd.server.duration_to_ticks_min1(timeout);
        let a = target.into_actor();
        let unit = match a {
            ActorRef::Seat(_) => None,
            ActorRef::Unit(u) => Some(u.id()),
        };
        let cmd = self
            .wait_for(
                timeout,
                a.controller().index(),
                unit,
                &format!("{a:?} did not gain {eff:?}"),
                |r| {
                    r.cmd
                        .server
                        .try_actor_view(a)
                        .is_some_and(|u| u.has_effect(eff))
                },
            )
            .cmd;
        if let (Some(name), Some(effect_key)) = (
            cmd.server.resolve_actor_rec_name(a),
            crate::vscript::catalog::effect_key(eff),
        ) {
            cmd.server.record_causal_wait(
                tick_before,
                cmd.server.current_tick(),
                WaitEventIr::Effect {
                    actor: name,
                    effect_key: effect_key.to_string(),
                    expected: true,
                },
                max_ticks,
            );
        }
        cmd
    }

    #[track_caller]
    pub fn until_damage_on_within(self, victim: impl IntoActor, timeout: Duration) -> ActorCmd<'a> {
        let tick_before = self.cmd.server.current_tick();
        let max_ticks = self.cmd.server.duration_to_ticks_min1(timeout);
        let (a, focus) = (victim.into_actor(), victim.into_actor().controller());
        let r = self.wait_for(
            timeout,
            focus.index(),
            None,
            &format!("{a:?} took no damage"),
            |r| {
                r.cmd
                    .server
                    .events_for(focus)
                    .since(r.issued)
                    .damaged(a)
                    .any()
            },
        );
        if let Some(name) = r.cmd.server.resolve_actor_rec_name(a) {
            r.cmd.server.record_causal_wait(
                tick_before,
                r.cmd.server.current_tick(),
                WaitEventIr::Damage {
                    victim: name,
                    inflictor: None,
                },
                max_ticks,
            );
        }
        r.cmd
    }

    #[track_caller]
    pub fn until_death_of(self, victim: impl IntoActor) -> ActorCmd<'a> {
        let tick_before = self.cmd.server.current_tick();
        let max_ticks = self.cmd.server.duration_to_ticks_min1(DEFAULT_WAIT);
        let (a, focus) = (victim.into_actor(), victim.into_actor().controller());
        let r = self.wait_for(
            DEFAULT_WAIT,
            focus.index(),
            None,
            &format!("{a:?} did not die"),
            |r| match a {
                ActorRef::Seat(s) => {
                    r.cmd
                        .server
                        .events_for(s)
                        .since(r.issued)
                        .deaths()
                        .of_seat(s)
                        .any()
                        || !r.cmd.server.is_alive(s)
                }
                ActorRef::Unit(u) => {
                    r.cmd
                        .server
                        .events_for(focus)
                        .since(r.issued)
                        .deaths()
                        .of_unit(u.id())
                        .any()
                        || r.cmd.server.try_unit_view(u).is_none_or(|v| v.hp <= 0)
                }
            },
        );
        if let Some(name) = r.cmd.server.resolve_actor_rec_name(a) {
            r.cmd.server.record_causal_wait(
                tick_before,
                r.cmd.server.current_tick(),
                WaitEventIr::Death { actor: name },
                max_ticks,
            );
        }
        r.cmd
    }
}
