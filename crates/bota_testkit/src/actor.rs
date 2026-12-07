//! Copy actor handles (`SeatHandle`, `UnitHandle`) and fluent causal commands (`ActorCmd`).

use std::time::Duration;

use bota_client_core::order_legality::Verdict;
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, DamageKind, DemoUnit, EffectId, EntityId,
    EventKind, Fixed, FlightEnd, HeroId, Inflictor, ItemId, ItemSlot, ModifierSpec, Order,
    RejectReason, RuneKind, StatusFlags, Target, Team, UnitActionPhase, UnitView, UpgradeKind,
    Vec2,
};

use crate::diag::format_duration;
use crate::server::TestServer;
use crate::view::DeliveredEvent;
use crate::{DEFAULT_WAIT, EventSeq, IntoItem, IntoTalent, IntoTarget, ms, secs};

/// Copy handle referencing one seated player in a [`TestServer`].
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

/// Copy handle referencing a protocol-visible controlled unit (summon, brewling, creep, courier).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnitHandle {
    pub(crate) controller: SeatHandle,
    pub(crate) id: EntityId,
    pub(crate) spectator_view: bool,
}

impl UnitHandle {
    #[must_use]
    pub const fn controller(self) -> SeatHandle {
        self.controller
    }

    #[must_use]
    pub const fn id(self) -> EntityId {
        self.id
    }
}

/// Non-panicking order outcome supporting explicit refusal assertions.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct TryOrder {
    order: Order,
    rejected: Vec<RejectReason>,
}

impl TryOrder {
    #[must_use]
    pub fn rejected(&self) -> &[RejectReason] {
        &self.rejected
    }

    #[must_use]
    pub fn is_accepted(&self) -> bool {
        self.rejected.is_empty()
    }

    #[track_caller]
    pub fn expect_accepted(self) {
        assert!(
            self.rejected.is_empty(),
            "bota_testkit: expected {:?} to be accepted, got {:?}",
            self.order,
            self.rejected
        );
    }

    #[track_caller]
    pub fn expect_any_rejected(self) {
        assert!(
            !self.rejected.is_empty(),
            "bota_testkit: expected {:?} to be rejected, but it was accepted",
            self.order
        );
    }

    #[track_caller]
    pub fn expect_rejected(self, expected: RejectReason) {
        assert!(
            self.rejected.contains(&expected),
            "bota_testkit: expected {:?} to be rejected with {expected:?}, got {:?}",
            self.order,
            self.rejected
        );
    }
}

#[derive(Clone, Copy, Debug)]
enum PendingKind {
    Move(Vec2),
    Cast(AbilityId),
    UseItem(ItemId),
    Attack,
}

/// Short-lived fluent command guard bound to a seated hero or controlled [`UnitHandle`].
pub struct ActorCmd<'a> {
    pub(crate) server: &'a mut TestServer,
    pub(crate) seat: SeatHandle,
    pub(crate) unit: Option<UnitHandle>,
}

/// Fluent causal receipt returned after issuing an order, supporting bounded causal waits and chaining.
pub struct OrderReceipt<'a> {
    cmd: ActorCmd<'a>,
    kind: PendingKind,
    actor_id: EntityId,
    issued_seq: EventSeq,
    issued_time: Duration,
    existing_projectiles: Vec<EntityId>,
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
            Some(u) => {
                let id = self.server.try_resolve_unit_entity(idx, u)?;
                self.server.raw_view(idx).unit(id)
            }
            None => self.server.own_hero_view(idx),
        }
    }

    #[track_caller]
    fn current_unit(&self) -> &UnitView {
        self.try_current_unit().unwrap_or_else(|| {
            panic!(
                "bota_testkit: actor for seat {} missing from view",
                self.seat.seat
            )
        })
    }

    #[track_caller]
    fn ability_slot(&self, ability: AbilityId) -> AbilitySlot {
        let unit = self.current_unit();
        let pos = unit
            .abilities
            .iter()
            .position(|row| row.id == ability)
            .unwrap_or_else(|| {
                panic!(
                    "bota_testkit: seat {} unit {:?} lacks {ability:?}",
                    self.seat.seat, unit.id
                )
            });
        AbilitySlot(u8::try_from(pos).expect("ability slot fits u8"))
    }

    #[track_caller]
    fn item_slot(&self, item: ItemId) -> ItemSlot {
        let unit = self.current_unit();
        if let Some(pos) = unit
            .items
            .iter()
            .position(|slot| slot.is_some_and(|held| held.id == item))
        {
            return ItemSlot(u8::try_from(pos).expect("item slot fits u8"));
        }
        if unit.town_portal.is_some_and(|tp| tp.id == item) {
            return ItemSlot::TOWN_PORTAL;
        }
        if unit.neutral.is_some_and(|slot| slot.artifact == item) {
            return ItemSlot::NEUTRAL;
        }
        panic!(
            "bota_testkit: seat {} unit {:?} lacks {item:?}",
            self.seat.seat, unit.id
        )
    }

    #[track_caller]
    fn item_slot_or_stash(&self, item: ItemId) -> ItemSlot {
        if let Some(unit) = self.try_current_unit() {
            if let Some(pos) = unit
                .items
                .iter()
                .position(|slot| slot.is_some_and(|held| held.id == item))
            {
                return ItemSlot(u8::try_from(pos).expect("item slot fits u8"));
            }
            if unit.town_portal.is_some_and(|tp| tp.id == item) {
                return ItemSlot::TOWN_PORTAL;
            }
            if unit.neutral.is_some_and(|slot| slot.artifact == item) {
                return ItemSlot::NEUTRAL;
            }
        }
        if self.unit.is_none()
            && let Some(stash) = self
                .server
                .own_player_view(self.seat.index())
                .and_then(|p| p.stash.as_ref())
            && let Some(pos) = stash
                .iter()
                .position(|slot| slot.is_some_and(|held| held.id == item))
        {
            let base = bota_proto::HERO_ITEM_SLOTS;
            return ItemSlot(u8::try_from(base + pos).expect("stash slot fits u8"));
        }
        panic!(
            "bota_testkit: seat {} lacks {item:?} in bag, tp, neutral, or stash",
            self.seat.seat
        )
    }

    #[track_caller]
    fn cast_order(&self, ability: AbilityId, target: impl IntoTarget) -> Order {
        let slot = self.ability_slot(ability);
        let resolved = target.resolve_target(self.server, self.seat.index());
        Order::Cast {
            slot,
            target: resolved,
        }
    }

    #[track_caller]
    fn use_item_order(&self, item: impl IntoItem, target: impl IntoTarget) -> (ItemId, Order) {
        let id = item.resolve_item();
        let slot = self.item_slot(id);
        let resolved = target.resolve_target(self.server, self.seat.index());
        (
            id,
            Order::Use {
                slot,
                target: resolved,
            },
        )
    }

    #[track_caller]
    fn send_order(self, order: Order, kind: PendingKind) -> OrderReceipt<'a> {
        let seat_idx = self.seat.index();
        let actor_id = self.current_unit().id;
        let issued_seq = self.server.current_seq();
        let issued_time = self.server.game_time();
        let existing_projectiles: Vec<EntityId> = self
            .server
            .raw_view(seat_idx)
            .projectiles
            .iter()
            .filter(|p| p.source == Some(actor_id))
            .map(|p| p.id)
            .collect();
        let uid = self.unit_entity_id();
        self.server.order_raw(seat_idx, uid, order, false);
        OrderReceipt {
            cmd: self,
            kind,
            actor_id,
            issued_seq,
            issued_time,
            existing_projectiles,
        }
    }

    // --- Actor-Scoped Staging & Cheats ---

    /// Sends any raw [`Cheat`] targeting this actor.
    #[track_caller]
    pub fn cheat(self, cheat: Cheat) -> Self {
        let uid = self.unit_entity_id();
        self.server.cheat_raw(self.seat.index(), uid, cheat);
        self
    }

    /// Teleports this actor to `pos` and stops it.
    #[track_caller]
    pub fn at(self, pos: Vec2) -> Self {
        self.cheat(Cheat::Teleport { at: pos }).stop()
    }

    /// Raises hero level to `level` (no-op if already `>= level`).
    #[track_caller]
    pub fn level(self, level: u8) -> Self {
        let cur = self.current_unit().level;
        if level > cur {
            self.cheat(Cheat::Levels { count: level - cur })
        } else {
            self
        }
    }

    /// Grants `amount` experience to this hero via [`Cheat::Experience`].
    #[track_caller]
    pub fn experience(self, amount: u32) -> Self {
        self.cheat(Cheat::Experience { amount })
    }

    /// Learns `ranks` ranks of `ability` via [`Cheat::LearnAbility`].
    #[track_caller]
    pub fn learn(self, ability: AbilityId, ranks: u8) -> Self {
        let uid = self.unit_entity_id();
        for _ in 0..ranks {
            let slot = self.ability_slot(ability);
            self.server
                .cheat_raw(self.seat.index(), uid, Cheat::LearnAbility { slot: slot.0 });
        }
        self
    }

    /// Learns every ability to max rank via [`Cheat::MaxAbilities`].
    #[track_caller]
    pub fn max_abilities(self) -> Self {
        self.cheat(Cheat::MaxAbilities)
    }

    /// Refunds all spent ability points and talents via [`Cheat::UnlearnAbilities`].
    #[track_caller]
    pub fn unlearn_abilities(self) -> Self {
        self.cheat(Cheat::UnlearnAbilities)
    }

    /// Learns a talent (by [`bota_proto::TalentSlot`], [`bota_core::Talent`], or Dota key) via
    /// real [`Order::LearnTalent`].
    #[track_caller]
    pub fn talent(self, talent: impl IntoTalent) -> Self {
        let hero = self
            .try_current_unit()
            .and_then(|u| u.hero)
            .unwrap_or(self.seat.hero);
        let slot = talent.resolve_talent(hero);
        self.order(Order::LearnTalent { talent: slot })
    }

    /// Grants `item` via [`Cheat::Item`].
    #[track_caller]
    pub fn item(self, item: impl IntoItem) -> Self {
        self.cheat(Cheat::Item {
            item: item.resolve_item(),
        })
    }

    /// Toggles Aghanim's Shard via [`Cheat::ToggleUpgrade`].
    #[track_caller]
    pub fn shard(self) -> Self {
        self.cheat(Cheat::ToggleUpgrade { scepter: false })
    }

    /// Toggles Aghanim's Scepter Blessing via [`Cheat::ToggleUpgrade`].
    #[track_caller]
    pub fn scepter(self) -> Self {
        self.cheat(Cheat::ToggleUpgrade { scepter: true })
    }

    /// Refreshes cooldowns, HP, and mana via [`Cheat::Refresh`].
    #[track_caller]
    pub fn refresh(self) -> Self {
        self.cheat(Cheat::Refresh)
    }

    /// Selectively refreshes spells/items and/or health/mana via [`Cheat::RefreshHero`].
    #[track_caller]
    pub fn refresh_hero(self, spells: bool, health: bool) -> Self {
        self.cheat(Cheat::RefreshHero { spells, health })
    }

    /// Resets this hero to level 1 at fountain via [`Cheat::ResetHero`].
    #[track_caller]
    pub fn reset_hero(self) -> Self {
        self.cheat(Cheat::ResetHero)
    }

    /// Removes a cheat-created hero or shared demo unit via [`Cheat::RemoveHero`].
    #[track_caller]
    pub fn remove_hero(self) -> Self {
        self.cheat(Cheat::RemoveHero)
    }

    /// Adds (or removes, if negative) gold via [`Cheat::Gold`].
    #[track_caller]
    pub fn add_gold(self, amount: i32) -> Self {
        self.cheat(Cheat::Gold { amount })
    }

    /// Adjusts this seat's unspent gold to `gold`.
    #[track_caller]
    pub fn set_gold(self, gold: i32) -> Self {
        let current = self
            .server
            .own_player_view(self.seat.index())
            .and_then(|p| p.gold)
            .expect("own seat gold missing");
        if gold != current {
            self.cheat(Cheat::Gold {
                amount: gold - current,
            })
        } else {
            self
        }
    }

    /// Applies cheat damage to this actor.
    #[track_caller]
    pub fn damage(self, amount: u16, kind: DamageKind) -> Self {
        self.cheat(Cheat::Damage {
            target: Target::None,
            amount,
            kind,
        })
    }

    /// Applies cheat damage from this actor onto `target`.
    #[track_caller]
    pub fn damage_on(self, target: impl IntoTarget, amount: u16, kind: DamageKind) -> Self {
        let resolved = target.resolve_target(self.server, self.seat.index());
        self.cheat(Cheat::Damage {
            target: resolved,
            amount,
            kind,
        })
    }

    /// Sets HP/mana percentages (`1..=100` HP, `0..=100` mana).
    #[track_caller]
    pub fn set_pools(self, health: u8, mana: u8) -> Self {
        self.cheat(Cheat::SetPools { health, mana })
    }

    /// Destroys `target` via [`Cheat::Destroy`].
    #[track_caller]
    pub fn destroy(self, target: impl IntoTarget) -> Self {
        let resolved = target.resolve_target(self.server, self.seat.index());
        self.cheat(Cheat::Destroy { target: resolved })
    }

    /// Applies a [`ControlKind`] to `target` for `duration`.
    #[track_caller]
    pub fn control(
        self,
        target: impl IntoTarget,
        control: ControlKind,
        duration: Duration,
    ) -> Self {
        let resolved = target.resolve_target(self.server, self.seat.index());
        let ticks = self.server.duration_to_ticks_min1(duration);
        self.cheat(Cheat::Control {
            target: resolved,
            control,
            ticks,
        })
    }

    /// Applies an unresistable stun to `target` for `duration` via [`Cheat::Stun`].
    #[track_caller]
    pub fn stun(self, target: impl IntoTarget, duration: Duration) -> Self {
        let resolved = target.resolve_target(self.server, self.seat.index());
        let ticks = self.server.duration_to_ticks_min1(duration);
        self.cheat(Cheat::Stun {
            target: resolved,
            ticks,
        })
    }

    /// Applies a [`ModifierSpec`] to `target` for `duration`.
    #[track_caller]
    pub fn apply_modifier(
        self,
        target: impl IntoTarget,
        spec: ModifierSpec,
        duration: Duration,
    ) -> Self {
        let resolved = target.resolve_target(self.server, self.seat.index());
        let ticks = self.server.duration_to_ticks_min1(duration);
        self.cheat(Cheat::ApplyModifier {
            target: resolved,
            spec,
            ticks,
        })
    }

    /// Clears any cheat-applied [`ModifierSpec`] from `target`.
    #[track_caller]
    pub fn clear_modifiers(self, target: impl IntoTarget) -> Self {
        let resolved = target.resolve_target(self.server, self.seat.index());
        self.cheat(Cheat::ClearModifiers { target: resolved })
    }

    /// Grants spell immunity to this actor for `duration`.
    #[track_caller]
    pub fn spell_immune(self, duration: Duration) -> Self {
        let ticks = self.server.duration_to_ticks_min1(duration);
        self.cheat(Cheat::SpellImmunity {
            target: Target::None,
            ticks,
        })
    }

    /// Grants spell immunity to `target` for `duration`.
    #[track_caller]
    pub fn spell_immune_on(self, target: impl IntoTarget, duration: Duration) -> Self {
        let resolved = target.resolve_target(self.server, self.seat.index());
        let ticks = self.server.duration_to_ticks_min1(duration);
        self.cheat(Cheat::SpellImmunity {
            target: resolved,
            ticks,
        })
    }

    /// Restores basis-point shares of max health (`health_bp`) and max mana (`mana_bp`) evenly
    /// over `duration` via [`Cheat::Restore`].
    #[track_caller]
    pub fn restore(self, health_bp: u16, mana_bp: u16, duration: Duration) -> Self {
        let ticks = self.server.duration_to_ticks_min1(duration);
        self.cheat(Cheat::Restore {
            health_bp,
            mana_bp,
            ticks,
        })
    }

    /// Grants `amount` Madstone to this seat.
    #[track_caller]
    pub fn madstone(self, amount: u16) -> Self {
        self.cheat(Cheat::Madstone { amount })
    }

    /// Immediately respawns this seat's dead hero.
    #[track_caller]
    pub fn respawn(self) -> Self {
        self.cheat(Cheat::Respawn)
    }

    /// Toggles invulnerability on this actor.
    #[track_caller]
    pub fn invulnerable(self, on: bool) -> Self {
        self.cheat(Cheat::Invulnerable { on })
    }

    /// Kills this seat's hero via [`Cheat::Suicide`].
    #[track_caller]
    pub fn suicide(self) -> Self {
        self.cheat(Cheat::Suicide)
    }

    /// Resets this seat's buyback cooldown.
    #[track_caller]
    pub fn reset_buyback(self) -> Self {
        self.server
            .cheat_raw(self.seat.index(), None, Cheat::ResetBuyback);
        self
    }

    /// Creates a cheat-controlled hero at `at` via [`Cheat::CreateHero`].
    #[track_caller]
    pub fn create_hero(self, hero: HeroId, enemy: bool, at: Vec2) -> Self {
        self.cheat(Cheat::CreateHero { hero, enemy, at })
    }

    /// Spawns a lane wave on all lanes via [`Cheat::SpawnCreeps`].
    #[track_caller]
    pub fn spawn_creeps(self) -> Self {
        self.cheat(Cheat::SpawnCreeps)
    }

    /// Levels all cheat-created bot heroes by `count` via [`Cheat::LevelBots`].
    #[track_caller]
    pub fn level_bots(self, count: u8) -> Self {
        self.cheat(Cheat::LevelBots { count })
    }

    /// Spawns a Hero Demo target dummy at this hero via [`Cheat::DemoDummy`].
    #[track_caller]
    pub fn demo_dummy(self) -> Self {
        self.cheat(Cheat::DemoDummy)
    }

    /// Swaps this unit's team in Hero Demo via [`Cheat::DemoSwapTeam`].
    #[track_caller]
    pub fn demo_swap_team(self) -> Self {
        self.cheat(Cheat::DemoSwapTeam)
    }

    /// Replaces this player's hero in Hero Demo via [`Cheat::DemoChangeHero`].
    #[track_caller]
    pub fn demo_change_hero(self, hero: HeroId) -> Self {
        self.cheat(Cheat::DemoChangeHero { hero })
    }

    /// Spawns a Hero Demo rune ahead of this hero via [`Cheat::DemoRune`].
    #[track_caller]
    pub fn demo_rune(self, kind: RuneKind) -> Self {
        self.cheat(Cheat::DemoRune { kind })
    }

    /// Toggles Hero Demo mid tier-one towers via [`Cheat::DemoTowers`].
    #[track_caller]
    pub fn demo_towers(self, on: bool) -> Self {
        self.cheat(Cheat::DemoTowers { on })
    }

    /// Toggles Hero Demo creep waves via [`Cheat::DemoCreeps`].
    #[track_caller]
    pub fn demo_creeps(self, on: bool) -> Self {
        self.cheat(Cheat::DemoCreeps { on })
    }

    /// Spawns a Hero Demo unit at this hero via [`Cheat::DemoSpawnUnit`].
    #[track_caller]
    pub fn demo_spawn_unit(self, unit: DemoUnit) -> Self {
        self.cheat(Cheat::DemoSpawnUnit { unit })
    }

    // --- Real Wire Orders (Non-Receipt Immediate/State Orders) ---

    /// Sends any raw wire [`Order`] from this actor (asserting acceptance).
    #[track_caller]
    pub fn order(self, order: Order) -> Self {
        let uid = self.unit_entity_id();
        self.server.order_raw(self.seat.index(), uid, order, false);
        self
    }

    /// Sends a shift-queued wire [`Order`] (`queue = true`, asserting acceptance).
    #[track_caller]
    pub fn order_queued(self, order: Order) -> Self {
        let uid = self.unit_entity_id();
        self.server.order_raw(self.seat.index(), uid, order, true);
        self
    }

    /// Issues real [`Order::Buyback`].
    #[track_caller]
    pub fn buyback(self) -> Self {
        self.server
            .order_raw(self.seat.index(), None, Order::Buyback, false);
        self
    }

    /// Activates team Glyph of Fortification via real [`Order::Glyph`].
    #[track_caller]
    pub fn glyph(self) -> Self {
        self.server
            .order_raw(self.seat.index(), None, Order::Glyph, false);
        self
    }

    /// Activates team Scan at `at` via real [`Order::Scan`].
    #[track_caller]
    pub fn scan(self, at: Vec2) -> Self {
        self.server
            .order_raw(self.seat.index(), None, Order::Scan { at }, false);
        self
    }

    /// Spends a real skill point on `ability` via [`Order::Learn`].
    #[track_caller]
    pub fn learn_ability_order(self, ability: AbilityId) -> Self {
        let slot = self.ability_slot(ability);
        self.order(Order::Learn { slot })
    }

    /// Spends a real skill point on Attribute Bonus via [`Order::LearnAttributeBonus`].
    #[track_caller]
    pub fn level_attribute(self) -> Self {
        self.order(Order::LearnAttributeBonus)
    }

    /// Buys `item` via real [`Order::Buy`].
    #[track_caller]
    pub fn buy(self, item: impl IntoItem) -> Self {
        self.order(Order::Buy {
            item: item.resolve_item(),
        })
    }

    /// Sells `item` (from bag, TP slot, or stash) via real [`Order::Sell`].
    #[track_caller]
    pub fn sell(self, item: impl IntoItem) -> Self {
        let slot = self.item_slot_or_stash(item.resolve_item());
        self.order(Order::Sell { slot })
    }

    /// Sells the item in `slot` via real [`Order::Sell`].
    #[track_caller]
    pub fn sell_slot(self, slot: ItemSlot) -> Self {
        self.order(Order::Sell { slot })
    }

    /// Drops `item` at `at` (ground `Vec2`, `Target::None` underfoot, or allied unit) via [`Order::Put`].
    #[track_caller]
    pub fn drop_item(self, item: impl IntoItem, at: impl IntoTarget) -> Self {
        self.put_item(item, at)
    }

    /// Puts `item` onto `target` via [`Order::Put`].
    #[track_caller]
    pub fn put_item(self, item: impl IntoItem, target: impl IntoTarget) -> Self {
        let slot = self.item_slot(item.resolve_item());
        let resolved = target.resolve_target(self.server, self.seat.index());
        self.order(Order::Put {
            slot,
            target: resolved,
        })
    }

    /// Moves/swaps items between `from` and `to` via [`Order::Swap`].
    #[track_caller]
    pub fn move_item(self, from: ItemSlot, to: ItemSlot) -> Self {
        self.order(Order::Swap { from, to })
    }

    /// Moves/swaps `item` from its current slot into `to` via [`Order::Swap`].
    #[track_caller]
    pub fn move_item_to(self, item: impl IntoItem, to: ItemSlot) -> Self {
        let from = self.item_slot_or_stash(item.resolve_item());
        self.order(Order::Swap { from, to })
    }

    /// Disassembles `item` via [`Order::Disassemble`].
    #[track_caller]
    pub fn disassemble(self, item: impl IntoItem) -> Self {
        let slot = self.item_slot_or_stash(item.resolve_item());
        self.order(Order::Disassemble { slot })
    }

    /// Disassembles the item in `slot` via [`Order::Disassemble`].
    #[track_caller]
    pub fn disassemble_slot(self, slot: ItemSlot) -> Self {
        self.order(Order::Disassemble { slot })
    }

    /// Sets combine lock state on `item` via [`Order::SetCombineLock`].
    #[track_caller]
    pub fn set_combine_lock(self, item: impl IntoItem, locked: bool) -> Self {
        let slot = self.item_slot_or_stash(item.resolve_item());
        self.order(Order::SetCombineLock { slot, locked })
    }

    /// Toggles combine lock state on `item` via [`Order::SetCombineLock`].
    #[track_caller]
    pub fn toggle_combine_lock(self, item: impl IntoItem) -> Self {
        let id = item.resolve_item();
        let slot = self.item_slot_or_stash(id);
        let currently_locked = self
            .try_current_unit()
            .and_then(|u| u.items.get(usize::from(slot.0)).and_then(|s| s.as_ref()))
            .and_then(|v| v.locked)
            .or_else(|| {
                let base = bota_proto::HERO_ITEM_SLOTS;
                let stash_idx = usize::from(slot.0).checked_sub(base)?;
                self.server
                    .own_player_view(self.seat.index())?
                    .stash
                    .as_ref()?
                    .get(stash_idx)?
                    .as_ref()?
                    .locked
            })
            .unwrap_or(false);
        self.order(Order::SetCombineLock {
            slot,
            locked: !currently_locked,
        })
    }

    /// Switches Ward Dispenser active ward kind via [`Order::SwitchWard`].
    #[track_caller]
    pub fn switch_ward(self, item: impl IntoItem) -> Self {
        let slot = self.item_slot(item.resolve_item());
        self.order(Order::SwitchWard { slot })
    }

    /// Ejects an item from stash `slot` onto the fountain floor via [`Order::EjectFromStash`].
    #[track_caller]
    pub fn eject_from_stash(self, slot: ItemSlot) -> Self {
        self.order(Order::EjectFromStash { slot })
    }

    /// Consumes Eldwurm's Edda on `ability` via [`Order::ConsumeEdda`].
    #[track_caller]
    pub fn consume_edda(self, ability: AbilityId) -> Self {
        let slot = self.ability_slot(ability);
        self.order(Order::ConsumeEdda { slot })
    }

    /// Selects a numbered Aghanim's upgrade option via [`Order::ChooseUpgrade`].
    #[track_caller]
    pub fn choose_upgrade(self, upgrade: UpgradeKind, option: u8) -> Self {
        self.order(Order::ChooseUpgrade { upgrade, option })
    }

    /// Crafts neutral offer `(artifact, enchantment)` via real [`Order::CraftNeutral`].
    #[track_caller]
    pub fn craft_neutral(self, artifact: u8, enchantment: u8) -> Self {
        self.order(Order::CraftNeutral {
            artifact,
            enchantment,
        })
    }

    /// Picks up ground item or rune `target` via [`Order::Take`].
    #[track_caller]
    pub fn take(self, target: impl IntoTarget) -> Self {
        let resolved = target.resolve_target(self.server, self.seat.index());
        self.order(Order::Take { target: resolved })
    }

    /// Stops this actor (`Order::Move { target: Target::None }`).
    #[track_caller]
    pub fn stop(self) -> Self {
        self.order(Order::Move {
            target: Target::None,
        })
    }

    /// Holds position (`Order::Attack { target: Target::None }`).
    #[track_caller]
    pub fn hold(self) -> Self {
        self.order(Order::Attack {
            target: Target::None,
        })
    }

    /// Patrols between current position and `to` (`Order::Patrol`).
    #[track_caller]
    pub fn patrol(self, to: Vec2) -> Self {
        self.order(Order::Patrol { to })
    }

    /// Moves directionally toward `toward` without pathfinding (`Order::MoveDirection`).
    #[track_caller]
    pub fn move_direction(self, toward: Vec2) -> Self {
        self.order(Order::MoveDirection { toward })
    }

    /// Toggles auto-cast / alt-cast on `ability`.
    #[track_caller]
    pub fn toggle_auto(self, ability: AbilityId) -> Self {
        let slot = self.ability_slot(ability);
        self.order(Order::ToggleAuto { slot })
    }

    /// Turns this actor to face `target` strictly via wire orders (`Order::MoveDirection`),
    /// asserts alignment within 512 brads, then restores its exact position (`at`).
    #[track_caller]
    pub fn face_toward(self, target: impl IntoTarget) -> Self {
        let idx = self.seat.index();
        let toward = match target.resolve_target(self.server, idx) {
            Target::Pos(p) => p,
            Target::Unit(id) | Target::VectorUnit { unit: id, .. } => {
                self.server
                    .raw_view(idx)
                    .unit(id)
                    .expect("face_toward target not visible")
                    .pos
            }
            Target::Vector { start, .. } => start,
            Target::None => return self,
        };
        let saved_pos = self.current_unit().pos;
        if saved_pos == toward {
            return self;
        }
        let desired = bota_core::facing_towards(saved_pos, toward);
        let uid = self.unit_entity_id();
        let start_seq = self.server.current_seq();
        let start_time = self.server.game_time();
        self.server
            .order_raw(idx, uid, Order::MoveDirection { toward }, false);
        let timeout = secs(1.5);
        let max_steps = self.server.duration_to_ticks_ceil(timeout);
        let mut aligned = false;
        for step in 0..=max_steps {
            let diff = self.current_unit().facing.brads.wrapping_sub(desired.brads);
            if diff.min(diff.wrapping_neg()) <= 512 {
                aligned = true;
                break;
            }
            if step < max_steps {
                self.server.step_ticks(1);
            }
        }
        assert!(
            aligned,
            "{}",
            self.server.format_diagnostic(
                &format!(
                    "face_toward({toward:?}) failed to align within {} \
                     (facing={}, desired={})",
                    format_duration(timeout),
                    self.current_unit().facing.brads,
                    desired.brads
                ),
                Some(idx),
                uid,
                start_seq,
                start_time,
            )
        );
        self.at(saved_pos)
    }

    // --- Chained Gameplay Orders (each returns an OrderReceipt for causal waits) ---

    /// Issues [`Order::Move`] to `dest`.
    #[track_caller]
    pub fn move_to(self, dest: Vec2) -> OrderReceipt<'a> {
        self.send_order(
            Order::Move {
                target: Target::Pos(dest),
            },
            PendingKind::Move(dest),
        )
    }

    /// Issues [`Order::Attack`] on `target`.
    #[track_caller]
    pub fn attack(self, target: impl IntoTarget) -> OrderReceipt<'a> {
        let resolved = target.resolve_target(self.server, self.seat.index());
        self.send_order(Order::Attack { target: resolved }, PendingKind::Attack)
    }

    /// Casts no-target `ability`.
    #[track_caller]
    pub fn cast(self, ability: AbilityId) -> OrderReceipt<'a> {
        self.cast_on(ability, Target::None)
    }

    /// Casts `ability` at `target`.
    #[track_caller]
    pub fn cast_on(self, ability: AbilityId, target: impl IntoTarget) -> OrderReceipt<'a> {
        let order = self.cast_order(ability, target);
        self.send_order(order, PendingKind::Cast(ability))
    }

    /// Casts vector-targeted `ability` from `origin` toward `end`.
    #[track_caller]
    pub fn cast_vector(
        self,
        ability: AbilityId,
        origin: impl IntoTarget,
        end: Vec2,
    ) -> OrderReceipt<'a> {
        let target = match origin.resolve_target(self.server, self.seat.index()) {
            Target::Unit(unit) => Target::VectorUnit { unit, end },
            Target::Pos(start) => Target::Vector { start, end },
            other => panic!("cast_vector requires unit or Vec2 origin, got {other:?}"),
        };
        self.cast_on(ability, target)
    }

    /// Uses no-target `item`.
    #[track_caller]
    pub fn use_item(self, item: impl IntoItem) -> OrderReceipt<'a> {
        self.use_item_on(item, Target::None)
    }

    /// Uses `item` on `target`.
    #[track_caller]
    pub fn use_item_on(self, item: impl IntoItem, target: impl IntoTarget) -> OrderReceipt<'a> {
        let (id, order) = self.use_item_order(item, target);
        self.send_order(order, PendingKind::UseItem(id))
    }

    /// Uses the item in explicit `slot` on `target` (for tests distinguishing two copies of the
    /// same item or explicit TP/backpack slots).
    #[track_caller]
    pub fn use_slot_on(self, slot: ItemSlot, target: impl IntoTarget) -> Self {
        let resolved = target.resolve_target(self.server, self.seat.index());
        self.order(Order::Use {
            slot,
            target: resolved,
        })
    }

    /// Moves/swaps `item` into backpack index `bp_idx` (`0..3`).
    #[track_caller]
    pub fn backpack(self, item: impl IntoItem, bp_idx: u8) -> Self {
        assert!(bp_idx < 3, "backpack index must be 0..3, got {bp_idx}");
        let dst = ItemSlot(u8::try_from(bota_proto::INVENTORY_SLOTS).unwrap() + bp_idx);
        self.move_item_to(item, dst)
    }

    /// Moves/swaps `item` into main inventory index `bag_idx` (`0..6`).
    #[track_caller]
    pub fn unbackpack(self, item: impl IntoItem, bag_idx: u8) -> Self {
        assert!(bag_idx < 6, "inventory index must be 0..6, got {bag_idx}");
        self.move_item_to(item, ItemSlot(bag_idx))
    }

    /// Learns each `(ability, ranks)` pair in order.
    #[track_caller]
    pub fn skills(mut self, list: &[(AbilityId, u8)]) -> Self {
        for &(ability, ranks) in list {
            self = self.learn(ability, ranks);
        }
        self
    }

    /// Grants each item in `list` via `Cheat::Item`.
    #[track_caller]
    pub fn items(mut self, list: &[ItemId]) -> Self {
        for &item in list {
            self = self.item(item);
        }
        self
    }

    /// Disarms this actor for `duration`.
    #[track_caller]
    pub fn disarm_self(self, duration: Duration) -> Self {
        self.control(Target::None, ControlKind::Disarm, duration)
    }

    /// Roots this actor for `duration`.
    #[track_caller]
    pub fn root_self(self, duration: Duration) -> Self {
        self.control(Target::None, ControlKind::Root, duration)
    }

    /// Stuns this actor for `duration`.
    #[track_caller]
    pub fn stun_self(self, duration: Duration) -> Self {
        self.stun(Target::None, duration)
    }

    /// Activates the equipped neutral artifact with no target.
    #[track_caller]
    pub fn use_neutral(self) -> OrderReceipt<'a> {
        self.use_neutral_on(Target::None)
    }

    /// Activates the equipped neutral artifact on `target`.
    #[track_caller]
    pub fn use_neutral_on(self, target: impl IntoTarget) -> OrderReceipt<'a> {
        let id = self
            .current_unit()
            .neutral
            .unwrap_or_else(|| {
                panic!(
                    "bota_testkit: seat {} unit {:?} has no equipped neutral artifact",
                    self.seat.seat,
                    self.current_unit().id
                )
            })
            .artifact;
        let resolved = target.resolve_target(self.server, self.seat.index());
        self.send_order(
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: resolved,
            },
            PendingKind::UseItem(id),
        )
    }

    // --- Rejection & Order-Legality Parity ---

    /// Issues `order` (`queue = false`) without panicking on refusal.
    pub fn try_order(self, order: Order) -> TryOrder {
        let uid = self.unit_entity_id();
        let rejected = self.server.issue_raw(self.seat.index(), uid, order, false);
        TryOrder { order, rejected }
    }

    /// Issues shift-queued `order` (`queue = true`) without panicking on refusal.
    pub fn try_order_queued(self, order: Order) -> TryOrder {
        let uid = self.unit_entity_id();
        let rejected = self.server.issue_raw(self.seat.index(), uid, order, true);
        TryOrder { order, rejected }
    }

    /// Checks client [`bota_client_core::order_legality::OrderContext`] on the live snapshot and
    /// then executes `order` over the wire, asserting client legality agrees with wire execution.
    #[track_caller]
    pub fn try_order_with_parity(self, order: Order) -> (Verdict, TryOrder) {
        let uid = self.unit_entity_id();
        let idx = self.seat.index();
        let verdict = self.server.sessions[idx]
            .order_context()
            .expect("bota_testkit: seat ClientSession has no OrderContext")
            .check(uid, order, false);
        let outcome = self.try_order(order);
        match verdict {
            Verdict::Legal => assert!(
                outcome.is_accepted(),
                "bota_testkit: order legality contradiction for {order:?}: client Verdict::Legal, \
                 wire rejected {:?}",
                outcome.rejected()
            ),
            Verdict::Illegal(reason) => assert!(
                !outcome.is_accepted(),
                "bota_testkit: order legality contradiction for {order:?}: client \
                 Verdict::Illegal({reason:?}), wire accepted"
            ),
            Verdict::Unknown(_) => {}
        }
        (verdict, outcome)
    }

    /// Attempts [`Order::Move`] without panicking on refusal.
    pub fn try_move_to(self, dest: Vec2) -> TryOrder {
        self.try_order(Order::Move {
            target: Target::Pos(dest),
        })
    }

    /// Attempts no-target cast without panicking on refusal.
    #[track_caller]
    pub fn try_cast(self, ability: AbilityId) -> TryOrder {
        self.try_cast_on(ability, Target::None)
    }

    /// Attempts targeted cast without panicking on refusal.
    #[track_caller]
    pub fn try_cast_on(self, ability: AbilityId, target: impl IntoTarget) -> TryOrder {
        let order = self.cast_order(ability, target);
        self.try_order(order)
    }

    /// Attempts no-target item use without panicking on refusal.
    #[track_caller]
    pub fn try_use_item(self, item: impl IntoItem) -> TryOrder {
        self.try_use_item_on(item, Target::None)
    }

    /// Attempts targeted item use without panicking on refusal.
    #[track_caller]
    pub fn try_use_item_on(self, item: impl IntoItem, target: impl IntoTarget) -> TryOrder {
        let (_, order) = self.use_item_order(item, target);
        self.try_order(order)
    }

    /// Asserts order-legality parity for `order` (`queue = false`) and checks `expected`.
    #[track_caller]
    pub fn assert_order_parity(&self, order: Order, expected: Verdict) {
        let got = self
            .server
            .assert_order_parity(self.seat, self.unit_entity_id(), order);
        assert_eq!(got, expected, "order legality verdict for {order:?}");
    }

    /// Asserts exact client-vs-wire parity for `order` (`queue = false`).
    #[track_caller]
    pub fn assert_exact_parity(&self, order: Order) -> Verdict {
        self.server
            .assert_exact_parity(self.seat, self.unit_entity_id(), order, false)
    }

    /// Asserts order-legality parity for casting `ability` at `target`.
    #[track_caller]
    pub fn assert_cast_parity(
        &self,
        ability: AbilityId,
        target: impl IntoTarget,
        expected: Verdict,
    ) {
        self.assert_order_parity(self.cast_order(ability, target), expected);
    }

    /// Checks order-legality parity for casting `ability` at `target` and returns [`Verdict`].
    #[track_caller]
    pub fn check_cast_parity(&self, ability: AbilityId, target: impl IntoTarget) -> Verdict {
        let order = self.cast_order(ability, target);
        self.server
            .assert_order_parity(self.seat, self.unit_entity_id(), order)
    }
}

impl<'a> OrderReceipt<'a> {
    fn events_since_issue(&self) -> &[DeliveredEvent] {
        let log = &self.cmd.server.events[self.cmd.seat.index()];
        let start = log.partition_point(|ev| ev.seq < self.issued_seq);
        &log[start..]
    }

    fn attack_landed_event(&self) -> bool {
        let actor = self.actor_id;
        self.events_since_issue().iter().any(|ev| {
            matches!(
                ev.kind,
                EventKind::Damaged {
                    source: Some(src),
                    inflictor: None,
                    ..
                } if src == actor
            ) || matches!(ev.kind, EventKind::Missed { source: Some(src), .. } if src == actor)
        })
    }

    fn attack_launched_event(&self) -> bool {
        let actor = self.actor_id;
        self.events_since_issue().iter().any(
            |ev| matches!(ev.kind, EventKind::AttackLaunched { attacker, .. } if attacker == actor),
        )
    }

    fn projectile_launched_event(&self, want: Inflictor) -> bool {
        let actor = self.actor_id;
        let via_event = self.events_since_issue().iter().any(|ev| {
            matches!(
                &ev.kind,
                EventKind::ProjectileLaunched {
                    source,
                    inflictor: Some(inf),
                    ..
                } if *inf == want && source.as_deref() == Some(&actor)
            )
        });
        if via_event {
            return true;
        }
        let via_view = self
            .cmd
            .server
            .raw_view(self.cmd.seat.index())
            .projectiles
            .iter()
            .any(|p| {
                p.source == Some(actor)
                    && p.inflictor == Some(want)
                    && !self.existing_projectiles.contains(&p.id)
            });
        via_view || self.inflictor_hit_event(want, &[])
    }

    fn collect_new_projectiles(&self, want: Inflictor, seen: &mut Vec<EntityId>) {
        let actor = self.actor_id;
        for p in &self.cmd.server.raw_view(self.cmd.seat.index()).projectiles {
            if p.source == Some(actor)
                && p.inflictor == Some(want)
                && !self.existing_projectiles.contains(&p.id)
                && !seen.contains(&p.id)
            {
                seen.push(p.id);
            }
        }
    }

    fn inflictor_hit_event(&self, want: Inflictor, observed_missiles: &[EntityId]) -> bool {
        let actor = self.actor_id;
        let events = self.events_since_issue();
        let direct_hit = events.iter().any(|ev| match ev.kind {
            EventKind::Damaged {
                source: Some(src),
                inflictor: Some(inf),
                ..
            } if src == actor && inf == want => true,
            EventKind::Landed {
                caster: Some(src),
                inflictor,
                ..
            } if src == actor && inflictor == want => true,
            _ => false,
        });
        if direct_hit {
            return true;
        }
        let mut missiles: Vec<EntityId> = observed_missiles.to_vec();
        for ev in events {
            if let EventKind::ProjectileLaunched {
                missile,
                source,
                inflictor: Some(inf),
                ..
            } = &ev.kind
                && *inf == want
                && source.as_deref() == Some(&actor)
                && !missiles.contains(missile)
            {
                missiles.push(*missile);
            }
        }
        if missiles.is_empty() {
            return false;
        }
        events.iter().any(|ev| {
            matches!(
                ev.kind,
                EventKind::ProjectileEnded {
                    missile,
                    reason: FlightEnd::Impact,
                    ..
                } if missiles.contains(&missile)
            )
        })
    }

    fn cast_committed_event(&self, ability: AbilityId) -> bool {
        let actor = self.actor_id;
        self.events_since_issue().iter().any(|ev| {
            matches!(
                ev.kind,
                EventKind::AbilityCast { caster, ability: id, .. }
                    if caster == actor && id == ability
            )
        })
    }

    fn item_used_event(&self, item: ItemId) -> bool {
        let actor = self.actor_id;
        self.events_since_issue().iter().any(|ev| {
            matches!(
                ev.kind,
                EventKind::ItemUsed { caster, item: id, .. }
                    if caster == Some(actor) && id == item
            )
        })
    }

    #[track_caller]
    fn wait_move_arrival(self, dest: Vec2, timeout: Duration) -> ActorCmd<'a> {
        let seat_idx = self.cmd.seat.index();
        let uid = self.cmd.unit_entity_id();
        let issued_seq = self.issued_seq;
        let issued_time = self.issued_time;
        let max_steps = self.cmd.server.duration_to_ticks_ceil(timeout);
        let stall_steps = self.cmd.server.duration_to_ticks_ceil(ms(130)).max(4);
        let initial = self.cmd.current_unit();
        let mut prev_pos = initial.pos;
        let mut prev_facing = initial.facing;
        let mut stationary = 0u32;

        for elapsed in 0..=max_steps {
            let Some(u) = self.cmd.try_current_unit() else {
                panic!(
                    "{}",
                    self.cmd.server.format_diagnostic(
                        &format!("actor disappeared while moving to {dest:?}"),
                        Some(seat_idx),
                        uid,
                        issued_seq,
                        issued_time,
                    )
                );
            };
            let idle_phase = u
                .action_phase
                .is_none_or(|p| p.phase == UnitActionPhase::IdleMove);
            let arrived = u.pos.within(dest, Fixed::from_int(24));
            if arrived && u.queue.is_empty() && idle_phase {
                return self.cmd;
            }
            let blocked = u.statuses.bits & (StatusFlags::STUNNED | StatusFlags::ROOTED) != 0;
            stationary = if u.pos == prev_pos && u.facing == prev_facing && !blocked && idle_phase {
                stationary + 1
            } else {
                0
            };
            prev_pos = u.pos;
            prev_facing = u.facing;
            if elapsed >= 2 && stationary >= stall_steps && u.queue.is_empty() && !arrived {
                panic!(
                    "{}",
                    self.cmd.server.format_diagnostic(
                        &format!(
                            "Move({dest:?}) stalled at {:?} without reaching destination",
                            u.pos
                        ),
                        Some(seat_idx),
                        uid,
                        issued_seq,
                        issued_time,
                    )
                );
            }
            if elapsed < max_steps {
                self.cmd.server.step_ticks(1);
            }
        }
        panic!(
            "{}",
            self.cmd.server.format_diagnostic(
                &format!(
                    "Move({dest:?}) did not arrive within {}",
                    format_duration(timeout)
                ),
                Some(seat_idx),
                uid,
                issued_seq,
                issued_time,
            )
        );
    }

    /// Waits up to [`DEFAULT_WAIT`] for the issued order to complete.
    #[track_caller]
    pub fn until_completed(self) -> ActorCmd<'a> {
        self.until_completed_within(DEFAULT_WAIT)
    }

    /// Waits up to `timeout` for the issued order to complete, panicking with diagnostics if it
    /// stalls (for `Move`) or times out.
    ///
    /// - `Move(dest)`: completes when within 24 units of `dest`, idle, and queue empty; panics
    ///   loudly if the actor stalls away from `dest`.
    /// - `Cast(ability)`: requires `EventKind::AbilityCast { caster == actor, ability }` emitted
    ///   after issuing, followed by empty cast/channel/queue.
    /// - `UseItem(item)`: requires `EventKind::ItemUsed { caster == Some(actor), item }` emitted
    ///   after issuing, followed by empty active_item/channel/queue.
    /// - `Attack`: waits until this actor lands or misses an auto-attack after issuing.
    #[track_caller]
    pub fn until_completed_within(self, timeout: Duration) -> ActorCmd<'a> {
        if let PendingKind::Move(dest) = self.kind {
            return self.wait_move_arrival(dest, timeout);
        }
        let seat_idx = self.cmd.seat.index();
        let uid = self.cmd.unit_entity_id();
        let issued_seq = self.issued_seq;
        let issued_time = self.issued_time;
        let max_steps = self.cmd.server.duration_to_ticks_ceil(timeout);

        for elapsed in 0..=max_steps {
            let done = match self.kind {
                PendingKind::Move(_) => unreachable!(),
                PendingKind::Cast(ability) => {
                    let Some(u) = self.cmd.try_current_unit() else {
                        panic!(
                            "{}",
                            self.cmd.server.format_diagnostic(
                                &format!("actor disappeared while casting {ability:?}"),
                                Some(seat_idx),
                                uid,
                                issued_seq,
                                issued_time,
                            )
                        );
                    };
                    self.cast_committed_event(ability)
                        && u.cast.is_none()
                        && u.channel.is_none()
                        && u.queue.is_empty()
                }
                PendingKind::UseItem(item) => {
                    let Some(u) = self.cmd.try_current_unit() else {
                        panic!(
                            "{}",
                            self.cmd.server.format_diagnostic(
                                &format!("actor disappeared while using {item:?}"),
                                Some(seat_idx),
                                uid,
                                issued_seq,
                                issued_time,
                            )
                        );
                    };
                    self.item_used_event(item)
                        && u.active_item.is_none()
                        && u.channel.is_none()
                        && u.queue.is_empty()
                }
                PendingKind::Attack => self.attack_landed_event(),
            };
            if done {
                return self.cmd;
            }
            if elapsed < max_steps {
                self.cmd.server.step_ticks(1);
            }
        }
        panic!(
            "{}",
            self.cmd.server.format_diagnostic(
                &format!(
                    "{:?} did not complete within {}",
                    self.kind,
                    format_duration(timeout)
                ),
                Some(seat_idx),
                uid,
                issued_seq,
                issued_time,
            )
        );
    }

    /// Waits up to [`DEFAULT_WAIT`] for this actor's `Move` order to arrive at its destination.
    #[track_caller]
    pub fn until_arrived(self) -> ActorCmd<'a> {
        self.until_arrived_within(DEFAULT_WAIT)
    }

    /// Waits up to `timeout` for this actor's `Move` order to arrive at its destination.
    #[track_caller]
    pub fn until_arrived_within(self, timeout: Duration) -> ActorCmd<'a> {
        let PendingKind::Move(dest) = self.kind else {
            panic!("bota_testkit: until_arrived requires a Move order");
        };
        self.wait_move_arrival(dest, timeout)
    }

    /// Waits up to [`DEFAULT_WAIT`] for this actor's `AbilityCast` (or `ItemUsed`) to commit.
    #[track_caller]
    pub fn until_cast(self) -> ActorCmd<'a> {
        self.until_cast_within(DEFAULT_WAIT)
    }

    /// Waits up to `timeout` for this actor's `AbilityCast` (or `ItemUsed`) to commit.
    #[track_caller]
    pub fn until_cast_within(self, timeout: Duration) -> ActorCmd<'a> {
        let seat_idx = self.cmd.seat.index();
        let uid = self.cmd.unit_entity_id();
        let issued_seq = self.issued_seq;
        let issued_time = self.issued_time;
        let actor = self.actor_id;
        let max_steps = self.cmd.server.duration_to_ticks_ceil(timeout);
        let desc = match self.kind {
            PendingKind::Cast(ability) => format!("AbilityCast({ability:?}) by {actor:?}"),
            PendingKind::UseItem(item) => format!("ItemUsed({item:?}) by {actor:?}"),
            _ => panic!("bota_testkit: until_cast requires a Cast or UseItem order"),
        };

        for elapsed in 0..=max_steps {
            let committed = match self.kind {
                PendingKind::Cast(ability) => self.cast_committed_event(ability),
                PendingKind::UseItem(item) => self.item_used_event(item),
                _ => unreachable!(),
            };
            if committed {
                return self.cmd;
            }
            if elapsed < max_steps {
                self.cmd.server.step_ticks(1);
            }
        }
        panic!(
            "{}",
            self.cmd.server.format_diagnostic(
                &format!("{desc} did not commit within {}", format_duration(timeout)),
                Some(seat_idx),
                uid,
                issued_seq,
                issued_time,
            )
        );
    }

    /// Waits up to [`DEFAULT_WAIT`] for this actor's attack or spell/item projectile to launch.
    #[track_caller]
    pub fn until_launched(self) -> ActorCmd<'a> {
        self.until_launched_within(DEFAULT_WAIT)
    }

    /// Waits up to `timeout` for this actor's attack (`AttackLaunched`) or spell/item projectile
    /// (`ProjectileLaunched`) to launch.
    #[track_caller]
    pub fn until_launched_within(self, timeout: Duration) -> ActorCmd<'a> {
        let seat_idx = self.cmd.seat.index();
        let uid = self.cmd.unit_entity_id();
        let issued_seq = self.issued_seq;
        let issued_time = self.issued_time;
        let actor = self.actor_id;
        let max_steps = self.cmd.server.duration_to_ticks_ceil(timeout);
        let desc = match self.kind {
            PendingKind::Attack => format!("Attack by {actor:?}"),
            PendingKind::Cast(ability) => format!("Projectile for {ability:?} by {actor:?}"),
            PendingKind::UseItem(item) => format!("Projectile for {item:?} by {actor:?}"),
            PendingKind::Move(_) => {
                panic!("bota_testkit: until_launched requires an Attack, Cast, or UseItem order")
            }
        };

        for elapsed in 0..=max_steps {
            let launched = match self.kind {
                PendingKind::Attack => self.attack_launched_event(),
                PendingKind::Cast(ability) => {
                    self.projectile_launched_event(Inflictor::Ability(ability))
                }
                PendingKind::UseItem(item) => self.projectile_launched_event(Inflictor::Item(item)),
                PendingKind::Move(_) => unreachable!(),
            };
            if launched {
                return self.cmd;
            }
            if elapsed < max_steps {
                self.cmd.server.step_ticks(1);
            }
        }
        panic!(
            "{}",
            self.cmd.server.format_diagnostic(
                &format!("{desc} did not launch within {}", format_duration(timeout)),
                Some(seat_idx),
                uid,
                issued_seq,
                issued_time,
            )
        );
    }

    /// Waits up to [`DEFAULT_WAIT`] for this actor's attack, spell, or item to hit.
    #[track_caller]
    pub fn until_hit(self) -> ActorCmd<'a> {
        self.until_hit_within(DEFAULT_WAIT)
    }

    /// Waits up to `timeout` for this actor's attack (`Damaged` / `Missed`), spell, or item
    /// (`Damaged` / `Landed` / `ProjectileEnded(Impact)`) to hit.
    #[track_caller]
    pub fn until_hit_within(self, timeout: Duration) -> ActorCmd<'a> {
        let seat_idx = self.cmd.seat.index();
        let uid = self.cmd.unit_entity_id();
        let issued_seq = self.issued_seq;
        let issued_time = self.issued_time;
        let actor = self.actor_id;
        let max_steps = self.cmd.server.duration_to_ticks_ceil(timeout);
        let desc = match self.kind {
            PendingKind::Attack => format!("Attack by {actor:?}"),
            PendingKind::Cast(ability) => format!("Cast({ability:?}) by {actor:?}"),
            PendingKind::UseItem(item) => format!("UseItem({item:?}) by {actor:?}"),
            PendingKind::Move(_) => {
                panic!("bota_testkit: until_hit requires an Attack, Cast, or UseItem order")
            }
        };

        let mut observed_missiles = Vec::new();
        for elapsed in 0..=max_steps {
            let hit = match self.kind {
                PendingKind::Attack => self.attack_landed_event(),
                PendingKind::Cast(ability) => {
                    let want = Inflictor::Ability(ability);
                    self.collect_new_projectiles(want, &mut observed_missiles);
                    self.inflictor_hit_event(want, &observed_missiles)
                }
                PendingKind::UseItem(item) => {
                    let want = Inflictor::Item(item);
                    self.collect_new_projectiles(want, &mut observed_missiles);
                    self.inflictor_hit_event(want, &observed_missiles)
                }
                PendingKind::Move(_) => unreachable!(),
            };
            if hit {
                return self.cmd;
            }
            if elapsed < max_steps {
                self.cmd.server.step_ticks(1);
            }
        }
        panic!(
            "{}",
            self.cmd.server.format_diagnostic(
                &format!("{desc} did not hit within {}", format_duration(timeout)),
                Some(seat_idx),
                uid,
                issued_seq,
                issued_time,
            )
        );
    }

    /// Waits up to [`DEFAULT_WAIT`] for `target` to hold `effect`.
    #[track_caller]
    pub fn until_effect(self, target: SeatHandle, effect: EffectId) -> ActorCmd<'a> {
        self.until_effect_within(target, effect, DEFAULT_WAIT)
    }

    /// Waits up to `timeout` for `target` to hold `effect`.
    #[track_caller]
    pub fn until_effect_within(
        self,
        target: SeatHandle,
        effect: EffectId,
        timeout: Duration,
    ) -> ActorCmd<'a> {
        let seat_idx = target.index();
        let issued_seq = self.issued_seq;
        let issued_time = self.issued_time;
        let max_steps = self.cmd.server.duration_to_ticks_ceil(timeout);

        for elapsed in 0..=max_steps {
            if self
                .cmd
                .server
                .try_view(target)
                .is_some_and(|u| u.has_effect(effect))
            {
                return self.cmd;
            }
            if elapsed < max_steps {
                self.cmd.server.step_ticks(1);
            }
        }
        panic!(
            "{}",
            self.cmd.server.format_diagnostic(
                &format!(
                    "seat {} ({:?}) did not gain effect {effect:?} within {}",
                    target.seat,
                    target.hero,
                    format_duration(timeout)
                ),
                Some(seat_idx),
                None,
                issued_seq,
                issued_time,
            )
        );
    }

    /// Waits up to [`DEFAULT_WAIT`] for any damage event on `victim` after issuing this order.
    #[track_caller]
    pub fn until_damage_on(self, victim: SeatHandle) -> ActorCmd<'a> {
        self.until_damage_on_within(victim, DEFAULT_WAIT)
    }

    /// Waits up to `timeout` for any damage event on `victim` after issuing this order.
    #[track_caller]
    pub fn until_damage_on_within(self, victim: SeatHandle, timeout: Duration) -> ActorCmd<'a> {
        let victim_idx = victim.index();
        let issued_seq = self.issued_seq;
        let issued_time = self.issued_time;
        let max_steps = self.cmd.server.duration_to_ticks_ceil(timeout);

        for elapsed in 0..=max_steps {
            let ids = self.cmd.server.known_entities_of_seat(victim_idx, victim);
            let log = &self.cmd.server.events[victim_idx];
            let start = log.partition_point(|ev| ev.seq < issued_seq);
            let damaged = log[start..].iter().any(
                |ev| matches!(ev.kind, EventKind::Damaged { target, .. } if ids.contains(&target)),
            );
            if damaged {
                return self.cmd;
            }
            if elapsed < max_steps {
                self.cmd.server.step_ticks(1);
            }
        }
        panic!(
            "{}",
            self.cmd.server.format_diagnostic(
                &format!(
                    "seat {} ({:?}) took no damage within {}",
                    victim.seat,
                    victim.hero,
                    format_duration(timeout)
                ),
                Some(victim_idx),
                None,
                issued_seq,
                issued_time,
            )
        );
    }

    /// Waits up to [`DEFAULT_WAIT`] for `victim` to die after issuing this order.
    #[track_caller]
    pub fn until_death_of(self, victim: SeatHandle) -> ActorCmd<'a> {
        self.until_death_of_within(victim, DEFAULT_WAIT)
    }

    /// Waits up to `timeout` for `victim` to die after issuing this order.
    #[track_caller]
    pub fn until_death_of_within(self, victim: SeatHandle, timeout: Duration) -> ActorCmd<'a> {
        let victim_idx = victim.index();
        let issued_seq = self.issued_seq;
        let issued_time = self.issued_time;
        let max_steps = self.cmd.server.duration_to_ticks_ceil(timeout);

        for elapsed in 0..=max_steps {
            let ids = self.cmd.server.known_entities_of_seat(victim_idx, victim);
            let log = &self.cmd.server.events[victim_idx];
            let start = log.partition_point(|ev| ev.seq < issued_seq);
            let died_event = log[start..]
                .iter()
                .any(|ev| matches!(ev.kind, EventKind::Died { unit, .. } if ids.contains(&unit)));
            if died_event || !self.cmd.server.is_alive(victim) {
                return self.cmd;
            }
            if elapsed < max_steps {
                self.cmd.server.step_ticks(1);
            }
        }
        panic!(
            "{}",
            self.cmd.server.format_diagnostic(
                &format!(
                    "seat {} ({:?}) did not die within {}",
                    victim.seat,
                    victim.hero,
                    format_duration(timeout)
                ),
                Some(victim_idx),
                None,
                issued_seq,
                issued_time,
            )
        );
    }
}
