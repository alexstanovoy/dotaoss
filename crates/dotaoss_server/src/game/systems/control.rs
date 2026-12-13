//! Heroes a player orders that are not its own. In a match with cheats on, every hero a cheat
//! created is controllable by every player, as Dota's Hero Demo makes each hero it spawns
//! (`SetControllableByAllPlayers( true )`, `hero_demo/scripts/vscripts/events.lua`): a player
//! selects it and orders it as its own. An order to it is the order its own seat would give: the
//! hero's gold buys for it, its points learn for it. What belongs to a seat or a side (the
//! Glyph, the Scan, a buyback) stays the player's own, whatever it names; a cheat is the
//! player's to give (its authority is the giver's seat) and lands on the hero it is aimed at.
//!
//! A player is told of what it controls as of its own, on either side: a hero the demo's ENEMY
//! button stood up on the other side shows its player its levels, cooldowns, mana, items, gold
//! and talents, as the Hero Demo's HUD reads them off a unit the local player controls.

use dotaoss_core::ability_def;
use dotaoss_core::control::ActionControl;
use dotaoss_proto::{AbilityId, EntityId, Order, SlotId, Team};

use crate::game::{Entity, Seat, World, wire_id};

impl World {
    /// Whether `unit` is locked out of manual orders by a taunt, an active Duel (including its
    /// caster), or Ringmaster's Wheel mesmerize.
    pub(crate) fn command_locked(&self, unit: Entity) -> bool {
        self.taunted(unit)
            || self.duel_opponent(unit).is_some()
            || self.mesmerized_destination(unit).is_some()
            || self.gazed_by_sinister_gaze(unit)
            || self.has_effect(unit, dotaoss_proto::EffectId::BEX_MADNESS_DEBUFF)
            || self.has_effect(unit, dotaoss_proto::EffectId::BEX_COSMIC_HORROR_BEHAVIOR)
            || self.has_effect(unit, dotaoss_proto::EffectId::BEX_TENDRIL_BEHAVIOR)
    }

    #[must_use]
    pub fn action_control(&self, unit: crate::game::Entity) -> ActionControl {
        ActionControl {
            dead: !self.alive(unit),
            held: self.held(unit),
            feared: self.feared(unit),
            taunted: self.command_locked(unit),
            hexed: self.hexed(unit),
            rooted: self.rooted(unit),
            leashed: self.leashed(unit),
            disarmed: self.disarmed(unit),
            silenced: self.silenced(unit),
            muted: self.muted(unit),
        }
    }

    /// Whether `unit`'s resolved control state permits `act`.
    #[must_use]
    pub fn can_act(&self, unit: Entity, act: dotaoss_core::control::Act) -> bool {
        self.action_control(unit).allows(act)
    }

    /// Whether `unit`'s resolved control state permits starting a teleport.
    #[must_use]
    pub fn action_allows_teleport(&self, unit: Entity) -> bool {
        !self.is_out_of_world(unit) && self.action_control(unit).allows_teleport()
    }

    /// Whether `unit`'s resolved control state permits an active teleport channel to continue
    /// (root interrupts a running TP; leash does not).
    #[must_use]
    pub(crate) fn action_allows_running_teleport(&self, unit: Entity) -> bool {
        !self.is_out_of_world(unit) && self.action_control(unit).allows_running_teleport()
    }

    /// Whether `unit`'s resolved control state interrupts an active channel.
    #[must_use]
    pub(crate) fn channel_interrupted(&self, unit: Entity) -> bool {
        let mut control = self.action_control(unit);
        control.held = self.channel_held(unit);
        control.interrupts_channel()
    }

    /// Whether `unit`'s resolved control state permits a delayed Relocate countdown to continue.
    #[must_use]
    pub(crate) fn action_allows_relocate_delay(&self, unit: Entity) -> bool {
        if self.is_out_of_world(unit) || self.is_cycloned(unit) {
            return false;
        }
        let mut control = self.action_control(unit);
        control.held = self.channel_held(unit);
        control.allows_relocate_delay()
    }

    /// Whether `unit` is silenced by any active modifier other than Fear (so disable-ignoring
    /// casts such as Ursa Scepter Enrage or Borrowed Time still cast while Feared, matching 7.42a).
    fn silenced_excluding_fear(&self, unit: Entity) -> bool {
        self.working_modifiers(unit)
            .any(|held| !held.kind.fears() && held.kind.controls(dotaoss_core::Control::Silence))
    }

    pub(super) fn cast_silence_blocks(&self, unit: Entity, id: AbilityId) -> bool {
        let silenced = if self.cast_ignores_disable(unit, id) {
            self.silenced_excluding_fear(unit)
        } else {
            self.silenced(unit)
        };
        silenced
            && !Self::is_map_interaction(id)
            && ability_def(id).is_none_or(|def| !def.cast_while_silenced())
    }

    pub(super) fn channel_silence_blocks(&self, unit: Entity, id: AbilityId) -> bool {
        self.working_modifiers(unit).any(|held| {
            held.kind.controls(dotaoss_core::Control::Silence)
                && held.kind.effect_id() != dotaoss_proto::EffectId::WILL_O_WISP
        }) && !Self::is_map_interaction(id)
            && ability_def(id).is_none_or(|def| !def.cast_while_silenced())
    }

    fn is_map_interaction(id: AbilityId) -> bool {
        matches!(
            id,
            AbilityId::CAPTURE | AbilityId::LAMP_USE | AbilityId::TWIN_GATE_WARP
        )
    }

    /// Whether `unit` may cast `id` while disabled (stunned, feared, or taunted), e.g.
    /// Ursa Scepter Enrage, Templar Assassin Shard Refraction, Troll Warlord L25 Battle Trance,
    /// or `cast_while_stunned` abilities (Abaddon Borrowed Time, sub-abilities, Roshan Roar).
    pub(crate) fn cast_ignores_disable(&self, unit: Entity, id: AbilityId) -> bool {
        ability_def(id).is_some_and(|d| d.cast_while_stunned)
            || (id == AbilityId::URSA_ENRAGE && self.has_scepter(unit))
            || self.can_cast_refraction_while_disabled(unit, id)
            || (id == AbilityId::BATTLE_TRANCE && self.can_cast_battle_trance_while_stunned(unit))
    }

    pub(super) fn cast_control_allows(
        &self,
        unit: Entity,
        id: AbilityId,
        def: &dotaoss_core::AbilityDef,
    ) -> bool {
        use dotaoss_core::control::Act;
        let mut control = self.action_control(unit);
        if Self::is_map_interaction(id) {
            return control.allows(Act::Interact);
        }
        if self.cast_ignores_disable(unit, id) {
            control.held = false;
            control.feared = false;
            control.taunted = false;
            if !self.silenced_excluding_fear(unit) {
                control.silenced = false;
            }
        }
        if self.can_cast_overwhelming_odds_in_duel(unit, id) {
            control.taunted = false;
            control.muted = false;
            control.silenced = false;
        }
        if def.cast_while_silenced() {
            control.silenced = false;
        }
        if self.can_smash_while_petrified(unit, id) {
            control.held = false;
        }
        control.allows(Act::Cast)
    }

    pub(super) fn controlling_hero(
        &self,
        unit: crate::game::Entity,
    ) -> Option<crate::game::Entity> {
        self.main_hero_of(unit)
    }

    pub(super) fn controls_unit(
        &self,
        hero: crate::game::Entity,
        unit: crate::game::Entity,
    ) -> bool {
        hero == unit || self.controlling_hero(unit) == Some(hero)
    }

    /// Whether every player may order the seat's units: the hero of a cheat-created seat.
    pub(crate) fn shared_by_cheat(&self, seat: &Seat) -> bool {
        self.cheats && seat.created
    }

    /// Whether a seat of `team` there is to order what cheats shared: one a player drives.
    fn has_player_on(&self, team: Team) -> bool {
        self.seats
            .iter()
            .any(|seat| seat.team == team && !seat.created && !seat.abandoned)
    }

    /// Whether a player of `team` is told of `seat` as of its own, though it plays the other
    /// side: a seat every player may order (`SetControllableByAllPlayers`), as its players
    /// order it.
    pub(crate) fn seat_driven_from(&self, team: Team, seat: &Seat) -> bool {
        self.shared_by_cheat(seat) && seat.team != team && self.has_player_on(team)
    }

    /// Whether a player of `team` is told of `entity` as of its own, though it stands on the
    /// other side: a unit of a seat that `team`'s players may order.
    pub(crate) fn driven_from(&self, team: Team, entity: Entity) -> bool {
        self.cheats
            && ((self.demo_shared.contains(entity) && self.has_player_on(team))
                || self
                    .owner_seat_of(entity)
                    .and_then(|slot| self.seat(slot))
                    .is_some_and(|seat| self.seat_driven_from(team, seat)))
    }

    /// The seat whose named unit the player may drive via shared ally control or Hero Demo.
    pub fn controlled_seat(&self, slot: SlotId, named: EntityId) -> Option<SlotId> {
        let player = self.seat(slot)?;
        if player.created
            || player.abandoned
            || (!self.cheats && self.seats.iter().all(|s| !s.abandoned))
        {
            return None;
        }
        let owner = self
            .seats
            .iter()
            .find(|seat| seat.unit.map(wire_id) == Some(named))
            .map(|seat| seat.slot)
            .or_else(|| {
                self.of_wire(named)
                    .and_then(|unit| self.owner_seat_of(unit))
            })?;
        self.seat(owner)
            .filter(|seat| {
                seat.slot != slot
                    && ((seat.abandoned && seat.team == player.team) || self.shared_by_cheat(seat))
            })
            .map(|seat| seat.slot)
    }

    /// The seat an order is carried out as: the hero's own for what a hero the player controls
    /// does ([`Reach::Unit`]), the giver's for everything else.
    pub fn acting_seat(&self, slot: SlotId, named: Option<EntityId>, order: &Order) -> SlotId {
        if order_reach(order) == Reach::Seat {
            return slot;
        }
        named
            .and_then(|named| self.controlled_seat(slot, named))
            .unwrap_or(slot)
    }
}

/// Whose an order is, for a player who controls heroes not its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// What a hero does with its body, its book, its bag and its shop: carried out as the seat
    /// of the hero it names. A controlled hero keeps its own economy, as its own player would:
    /// its buying, selling and handing items about spend and credit its seat's gold and stash,
    /// and the giver's gold never moves.
    Unit,
    /// What belongs to a seat or a side (its Glyph, its Scan, its buyback): always the giver's
    /// own, whatever unit it names. A cheat is allowed or refused by the giver's seat, and what
    /// it does lands on the hero it is aimed at (`World::cheat`).
    Seat,
}

/// Every order's reach. No arm is a catch-all, so an order added to the protocol must say
/// whose it is before it compiles.
pub const fn order_reach(order: &Order) -> Reach {
    match order {
        Order::Move { .. }
        | Order::Attack { .. }
        | Order::Cast { .. }
        | Order::Use { .. }
        | Order::Put { .. }
        | Order::Take { .. }
        | Order::Buy { .. }
        | Order::Sell { .. }
        | Order::Swap { .. }
        | Order::Learn { .. }
        | Order::LearnTalent { .. }
        | Order::LearnAttributeBonus
        | Order::ChooseUpgrade { .. }
        | Order::SwitchWard { .. }
        | Order::ToggleAuto { .. }
        | Order::ConsumeEdda { .. }
        | Order::MoveDirection { .. }
        | Order::Patrol { .. }
        | Order::Disassemble { .. }
        | Order::SetCombineLock { .. }
        | Order::CraftNeutral { .. } => Reach::Unit,
        Order::Cheat { .. }
        | Order::Glyph
        | Order::DebugPause
        | Order::Scan { .. }
        | Order::Buyback
        | Order::EjectFromStash { .. } => Reach::Seat,
    }
}
