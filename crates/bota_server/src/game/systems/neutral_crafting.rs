//! Neutral item crafting: Madstone awards on camp clear, deterministic per-player tier offers,
//! crafting into the dedicated neutral slot, and private/public restated wire facts.

use bota_core::{
    camp_madstone_award, craft_neutral_refusal, draw_neutral_offer, hero_def, madstone_cap,
    neutral_craft_cost, neutral_game_seconds, next_neutral_tier, rules,
};
use bota_proto::{EventKind, ItemId, NeutralCraftingView, RejectReason, SlotId, Team};

use crate::game::{
    Entity, Event, EventVisibility, ItemStack, NeutralCraftingEmitted, NeutralCraftingSeat,
    NeutralCraftingWorld, NeutralEquippedKey, NeutralSlot, NeutralSlotStateKey, World,
};

use super::fight::Killer;
use super::item_runtime::neutral::{DIVINE_REGALIA, DORMANT_CURIO};

/// A set of seats by index, bit `i` for seat `i`.
type SeatMask = u16;

/// The index of the `nth` seat (from 0) of `among`, lowest index first.
fn nth_seat(among: SeatMask, nth: u32) -> usize {
    let mut left = among;
    for _ in 0..nth {
        left &= left - 1;
    }
    debug_assert!(left != 0, "{nth} is past the {} seats", among.count_ones());
    left.trailing_zeros() as usize
}

/// The playing side that killed a camp member and the seat eligible for Madstone.
pub(super) struct CampKillCredit {
    team: Team,
    seat: Option<usize>,
    pos: Option<bota_proto::Vec2>,
}

impl World {
    /// An index selected from the view at or before a craft belongs to the consumed offer.
    pub(in crate::game) fn check_craft_view(
        &self,
        cmd: crate::game::Command,
        seen: u32,
    ) -> Result<(), RejectReason> {
        if !matches!(cmd.order, bota_proto::Order::CraftNeutral { .. }) {
            return Ok(());
        }
        let slot = self.acting_seat(cmd.slot, cmd.unit, &cmd.order);
        let consumed = self
            .seats
            .iter()
            .position(|seat| seat.slot == slot)
            .and_then(|index| self.neutral_crafting.seats.get(index))
            .and_then(|crafting| crafting.crafted_at);
        if consumed.is_some_and(|tick| seen <= tick) {
            return Err(RejectReason::NotReady);
        }
        Ok(())
    }

    /// Initializes neutral crafting state for a match according to its knob.
    pub(crate) fn init_neutral_crafting(&mut self, enabled: bool) {
        if !enabled {
            self.neutral_crafting = NeutralCraftingWorld::default();
            return;
        }
        self.neutral_crafting = NeutralCraftingWorld {
            enabled: true,
            seats: vec![NeutralCraftingSeat::default(); self.seats.len()],
        };
        self.ensure_neutral_offers();
    }

    /// Materializes deterministic neutral offers for every seat's next tier (pre-generated from
    /// match start including pregame, Dota 7.42a).
    pub(crate) fn ensure_neutral_offers(&mut self) {
        if !self.neutral_crafting.enabled {
            return;
        }
        if self.neutral_crafting.seats.len() < self.seats.len() {
            self.neutral_crafting
                .seats
                .resize(self.seats.len(), NeutralCraftingSeat::default());
        }
        for index in 0..self.seats.len() {
            let seat_nc = self.neutral_crafting.seats[index];
            let Some(tier) = next_neutral_tier(seat_nc.crafted_tier) else {
                continue;
            };
            if seat_nc.offer.is_some_and(|offer| offer.tier == tier) {
                continue;
            }
            let primary = hero_def(self.seats[index].hero).and_then(|def| def.unit.primary);
            let current_artifact = self.seats[index]
                .unit
                .and_then(|hero| self.inventory.get(hero))
                .and_then(|bag| bag.neutral)
                .filter(|slot| slot.tier > 0)
                .map(|slot| slot.artifact.id);
            let craft_step =
                u32::from(seat_nc.crafted_tier).saturating_add(u32::from(seat_nc.recrafts));
            let mut stream = self
                .rng
                .for_neutral_offer(self.seats[index].slot, craft_step);
            self.neutral_crafting.seats[index].offer =
                draw_neutral_offer(tier, primary, current_artifact, |n| stream.below(n));
        }
    }

    pub(super) fn camp_kill_credit(
        &self,
        killer: Killer,
        pos: Option<bota_proto::Vec2>,
    ) -> Option<CampKillCredit> {
        let team = killer.team.filter(|&team| team != Team::Neutral)?;
        let seat = self.seat_of(killer.entity).or_else(|| {
            let slot = killer.owner?;
            self.seats.iter().position(|seat| seat.slot == slot)
        });
        Some(CampKillCredit { team, seat, pos })
    }

    /// Awards Madstone at most once per cleared neutral camp after a tick's falls have all been
    /// retired, so AoE kills removing multiple creeps in one tick never double-credit a camp.
    pub(super) fn award_cleared_camps(&mut self, fallen_camps: &[(u8, Option<CampKillCredit>)]) {
        if !self.neutral_crafting.enabled {
            return;
        }
        let seconds = neutral_game_seconds(self.clock(), self.schedule());
        let mut awarded = [false; u8::MAX as usize + 1];
        for (camp, credit) in fallen_camps {
            let Some(CampKillCredit {
                seat: Some(seat),
                team,
                pos,
            }) = credit
            else {
                continue;
            };
            let Some(camp_def) = self.map.camps.get(usize::from(*camp)) else {
                continue;
            };
            if awarded[usize::from(*camp)] || self.camp_has_members(*camp) {
                continue;
            }
            awarded[usize::from(*camp)] = true;
            let at = pos.unwrap_or(camp_def.pos);
            if self.camp_auto_awards_madstone(at, *team) {
                self.distribute_madstone(*camp, camp_def.kind, *seat, *team, seconds);
            } else {
                let mut bundle =
                    ItemStack::granted(ItemId::MADSTONE_BUNDLE, SlotId(u8::MAX), self.tick, 1);
                bundle.level = *camp;
                bundle.life = 20 * rules::TICKS_PER_SECOND;
                self.lay_loot(bundle, at);
            }
        }
    }

    /// Auto-grants Madstone on camp clear only when an allied hero stands within 1200u and no
    /// enemy hero contests within 800u; otherwise a physical `item_madstone_bundle` drops.
    fn camp_auto_awards_madstone(&self, at: bota_proto::Vec2, team: Team) -> bool {
        let enemy = super::fight::other_side(team);
        let mut ally_near = false;
        for unit in self.entities.iter() {
            if !self.alive(unit) || !self.is_hero(unit) {
                continue;
            }
            let (Some(pos), Some(side)) = (self.pos(unit), self.team.get(unit).copied()) else {
                continue;
            };
            if side == team && pos.within(at, rules::units(1200)) {
                ally_near = true;
            } else if side == enemy && pos.within(at, rules::units(800)) {
                return false;
            }
        }
        ally_near
    }

    /// Consumes a picked-up physical `item_madstone_bundle` and distributes its Madstone.
    pub(super) fn pickup_madstone_bundle(&mut self, picker: Entity, camp: u8) {
        self.award_transmute_madstone(picker, Some(camp));
    }

    fn camp_has_members(&self, camp: u8) -> bool {
        self.entities.iter().any(|other| {
            self.alive(other)
                && self
                    .camp_home
                    .get(other)
                    .is_some_and(|home| home.camp == Some(camp))
        })
    }

    /// Settles a transmuted neutral's bundle after its death effects (in Dota 7.41+, Midas on
    /// the last creep of a camp grants BOTH the Transmute bundle and the camp-clear bundle).
    pub(super) fn award_transmute_madstone(&mut self, caster: Entity, camp: Option<u8>) {
        if !self.neutral_crafting.enabled {
            return;
        }
        let Some(CampKillCredit {
            team,
            seat: Some(seat),
            ..
        }) = self.camp_kill_credit(self.killer(caster), None)
        else {
            return;
        };
        let kind = camp
            .and_then(|camp| self.map.camps.get(usize::from(camp)))
            .map_or(bota_core::CampKind::Small, |def| def.kind);
        let seconds = neutral_game_seconds(self.clock(), self.schedule());
        self.distribute_madstone(camp.unwrap_or(u8::MAX), kind, seat, team, seconds);
    }

    fn distribute_madstone(
        &mut self,
        camp: u8,
        kind: bota_core::CampKind,
        killer_seat: usize,
        killer_team: Team,
        seconds: Option<u32>,
    ) {
        const _: () = assert!(bota_proto::limits::MAX_SEATS <= SeatMask::BITS as usize);
        debug_assert!(self.seats.len() <= SeatMask::BITS as usize);
        let award = camp_madstone_award(kind);
        let killer_gain =
            self.grant_madstone_capped(killer_seat, u16::from(award.primary), seconds);
        let mut stream = None;
        let can_receive = |world: &Self, idx: usize| {
            idx != killer_seat
                && world.seats[idx].team == killer_team
                && world.madstone_headroom(idx, seconds) > 0
        };
        let receivers = |world: &Self, among: SeatMask| -> SeatMask {
            (0..world.seats.len())
                .filter(|&idx| among & (1 << idx) != 0 && can_receive(world, idx))
                .fold(0, |mask, idx| mask | (1 << idx))
        };
        let mut pick = |world: &mut Self, among: SeatMask| {
            let count = among.count_ones();
            let nth = if count == 1 {
                0
            } else {
                stream
                    .get_or_insert_with(|| world.rng.for_neutral_secondary(camp, world.tick))
                    .below(count)
            };
            nth_seat(among, nth)
        };
        let teammates = receivers(self, SeatMask::MAX);
        let mut touched: SeatMask = 0;
        let secondary_gain = if teammates != 0 && award.secondary > 0 {
            let chosen = pick(self, teammates);
            touched |= 1 << chosen;
            self.grant_madstone_capped(chosen, u16::from(award.secondary), seconds)
        } else {
            0
        };
        let mut excess = u16::from(award.primary)
            .saturating_sub(killer_gain)
            .saturating_add(u16::from(award.secondary).saturating_sub(secondary_gain));
        while excess > 0 {
            let mut candidates = receivers(self, teammates & !touched);
            if candidates == 0 {
                candidates = receivers(self, teammates);
            }
            if candidates == 0 {
                break;
            }
            let chosen = pick(self, candidates);
            touched |= 1 << chosen;
            let gained = self.grant_madstone_capped(chosen, 1, seconds);
            if gained == 0 {
                break;
            }
            excess = excess.saturating_sub(gained);
        }
    }

    fn madstone_headroom(&self, seat_idx: usize, seconds: Option<u32>) -> u16 {
        let Some(nc) = self.neutral_crafting.seats.get(seat_idx) else {
            return 0;
        };
        match madstone_cap(nc.crafted_tier, seconds) {
            None => u16::MAX.saturating_sub(nc.madstone),
            Some(cap) => cap.saturating_sub(nc.madstone),
        }
    }

    fn grant_madstone_capped(&mut self, seat_idx: usize, amount: u16, seconds: Option<u32>) -> u16 {
        let headroom = self.madstone_headroom(seat_idx, seconds);
        let gained = amount.min(headroom);
        if gained > 0
            && let Some(nc) = self.neutral_crafting.seats.get_mut(seat_idx)
        {
            nc.madstone = nc.madstone.saturating_add(gained);
            gained
        } else {
            0
        }
    }

    /// Grants Madstone via cheat (bypassing tier cap so tests and demos can set up any state).
    pub(crate) fn cheat_grant_madstone(&mut self, seat_idx: usize, amount: u16) {
        if !self.neutral_crafting.enabled {
            return;
        }
        if self.neutral_crafting.seats.len() <= seat_idx {
            self.neutral_crafting
                .seats
                .resize(self.seats.len(), NeutralCraftingSeat::default());
        }
        let nc = &mut self.neutral_crafting.seats[seat_idx];
        nc.madstone = nc.madstone.saturating_add(amount);
        self.ensure_neutral_offers();
    }

    /// Admission check for [`bota_proto::Order::CraftNeutral`], and again at execution before
    /// any Madstone is spent: the seat must exist and have a hero with a bag (a dead hero's
    /// body keeps its own), and must not have crafted already on this tick.
    pub fn check_craft_neutral(
        &self,
        slot: SlotId,
        artifact: u8,
        enchantment: u8,
    ) -> Result<(), RejectReason> {
        if !self.neutral_crafting.enabled {
            return Err(RejectReason::NeutralItemsDisabled);
        }
        let index = self
            .seats
            .iter()
            .position(|seat| seat.slot == slot)
            .ok_or(RejectReason::NotYourUnit)?;
        if !self.seats[index]
            .unit
            .is_some_and(|hero| self.inventory.contains(hero))
        {
            return Err(RejectReason::HeroDead);
        }
        let nc = self
            .neutral_crafting
            .seats
            .get(index)
            .copied()
            .unwrap_or_default();
        // The offer this order was chosen from was consumed earlier on this very tick.
        if nc.crafted_at == Some(self.tick) {
            return Err(RejectReason::NotReady);
        }
        let seconds = neutral_game_seconds(self.clock(), self.schedule());
        let (art_count, ench_count) = nc
            .offer
            .map_or((0, 0), |o| (o.artifacts().len(), o.enchantments().len()));
        craft_neutral_refusal(
            self.neutral_crafting.enabled,
            seconds,
            nc.madstone,
            nc.crafted_tier,
            nc.recrafts,
            art_count,
            ench_count,
            artifact,
            enchantment,
        )
    }

    /// Executes a validated [`bota_proto::Order::CraftNeutral`], replacing the hero's neutral
    /// slot and refreshing stats immediately.
    pub(crate) fn craft_neutral(&mut self, slot: SlotId, artifact: u8, enchantment: u8) {
        self.ensure_neutral_offers();
        if self
            .check_craft_neutral(slot, artifact, enchantment)
            .is_err()
        {
            return;
        }
        let Some(index) = self.seats.iter().position(|seat| seat.slot == slot) else {
            return;
        };
        let nc = self.neutral_crafting.seats[index];
        let Some(offer) = nc.offer else {
            return;
        };
        let Some(cost) = neutral_craft_cost(nc.crafted_tier, nc.recrafts) else {
            return;
        };
        let Some(artifact_id) = offer.artifact(artifact) else {
            return;
        };
        let Some(ench) = offer.enchantment(enchantment) else {
            return;
        };
        let Some(hero) = self.seats[index].unit else {
            return;
        };
        let tick = self.tick;
        let nc_mut = &mut self.neutral_crafting.seats[index];
        nc_mut.madstone = nc_mut.madstone.saturating_sub(cost);
        if nc_mut.crafted_tier < offer.tier {
            nc_mut.crafted_tier = offer.tier;
        } else {
            nc_mut.recrafts = nc_mut.recrafts.saturating_add(1);
        }
        nc_mut.offer = None;
        nc_mut.crafted_at = Some(tick);
        if let Some(bag) = self.inventory.get_mut(hero) {
            let previous = bag.neutral.filter(|slot| slot.tier > 0);
            if let Some(innate) = bag.neutral.filter(|slot| slot.tier == 0)
                && let Some(free) = bag.slots.iter_mut().find(|slot| slot.is_none())
            {
                *free = Some(innate.artifact);
            }
            let previous_artifact = previous.map(|slot| slot.artifact.id);
            if artifact_id != DIVINE_REGALIA || previous_artifact != Some(artifact_id) {
                self.neutral_items_rt.broken_regalia.retain(|&e| e != hero);
            }
            let mut art_stack = ItemStack::granted(artifact_id, slot, self.tick, 0);
            art_stack.level = match previous {
                Some(prev) if prev.artifact.id == artifact_id => {
                    prev.artifact.level.saturating_add(1)
                }
                _ => 1,
            };
            let mut ench_stack = ItemStack::granted(ench.item, slot, self.tick, 0);
            ench_stack.level = ench.level;
            if self.neutral_items_rt.broken_regalia.contains(&hero) {
                art_stack.active = false;
                ench_stack.active = false;
            }
            bag.neutral = Some(NeutralSlot {
                artifact: art_stack,
                enchantment: ench_stack,
                tier: offer.tier,
            });
            if previous_artifact != Some(artifact_id) {
                self.neutral_items_rt
                    .curio_boost
                    .retain(|&(owner, _)| owner != slot);
                if previous_artifact == Some(DORMANT_CURIO) && artifact_id != DORMANT_CURIO {
                    let bonus = bota_core::item_def(DORMANT_CURIO)
                        .map_or(30, |d| d.value_int("item_potency"));
                    self.neutral_items_rt.curio_boost.push((slot, bonus));
                }
            }
            self.invalidate_curio_carriers(slot);
            self.ensure_stats(hero);
        }
        self.ensure_neutral_offers();
    }

    fn invalidate_curio_carriers(&mut self, slot: SlotId) {
        let mut carriers = self.take_entity_snapshot();
        carriers.retain(|&unit| {
            self.inventory
                .get(unit)
                .and_then(|bag| bag.neutral)
                .is_some_and(|equipped| equipped.artifact.owner == slot)
        });
        for &carrier in &carriers {
            self.inventory.mark_changed(carrier);
        }
        self.recycle_entity_snapshot(carriers);
    }

    /// Emits neutral crafting (own side + full spectator/replay) and equipped neutral slot
    /// (own side + full spectator/replay + opponent on first sight or change while visible)
    /// events only when state or visibility changes. Emits nothing when neutral items are off.
    pub(crate) fn neutral_crafting_facts(&mut self, events: &mut Vec<Event>) {
        if !self.neutral_crafting.enabled {
            return;
        }
        if self.neutral_crafting.seats.len() < self.seats.len() {
            self.neutral_crafting
                .seats
                .resize(self.seats.len(), NeutralCraftingSeat::default());
        }
        let seconds = neutral_game_seconds(self.clock(), self.schedule());
        for index in 0..self.seats.len() {
            self.emit_seat_neutral_crafting(index, seconds, events);
            self.emit_seat_neutral_equipped(index, events);
            self.emit_seat_neutral_slot_state(index, events);
        }
    }

    fn emit_seat_neutral_crafting(
        &mut self,
        index: usize,
        seconds: Option<u32>,
        events: &mut Vec<Event>,
    ) {
        let seat_slot = self.seats[index].slot;
        let seat_team = self.seats[index].team;
        let nc = self.neutral_crafting.seats[index];
        let offer_tier = nc.offer.map(|offer| offer.tier);
        let craft_cost = offer_tier.and_then(|_| neutral_craft_cost(nc.crafted_tier, nc.recrafts));
        let cap = madstone_cap(nc.crafted_tier, seconds);
        let key = NeutralCraftingEmitted {
            madstone: nc.madstone,
            madstone_cap: cap,
            crafted_tier: nc.crafted_tier,
            recrafts: nc.recrafts,
            craft_cost,
            offer: nc.offer,
        };
        if nc.emitted.crafting == Some(key) {
            return;
        }
        self.neutral_crafting.seats[index].emitted.crafting = Some(key);
        let (artifacts, enchantments) = match nc.offer {
            Some(offer) => (offer.artifacts().to_vec(), offer.enchantments().to_vec()),
            None => (Vec::new(), Vec::new()),
        };
        let own_side = EventVisibility::OneTeam(seat_team);
        events.push(Event::Fact {
            kind: EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
                slot: seat_slot,
                madstone: nc.madstone,
                madstone_cap: cap,
                crafted_tier: nc.crafted_tier,
                recrafts: nc.recrafts,
                offer_tier,
                craft_cost,
                artifacts,
                enchantments,
            })),
            visible_to: own_side,
            gold_hidden_from: None,
            source_told_to: own_side,
        });
    }

    /// Which body supplies neutral-slot facts for `viewer` observing `hero` (`seat_team`):
    /// own side always reads `hero`; enemy side reads `hero` when visible, otherwise the
    /// lowest-index visible same-team illusion's frozen bag so fogged crafts never leak and
    /// re-emergence while an illusion stays visible emits no side-channel events.
    fn neutral_sight_body(&self, hero: Entity, seat_team: Team, viewer: Team) -> Option<Entity> {
        if viewer == seat_team || self.shows(viewer, hero) {
            Some(hero)
        } else {
            self.visible_illusion_of(viewer, hero)
        }
    }

    fn equipped_key(&self, body: Entity) -> Option<NeutralEquippedKey> {
        let equipped = self
            .inventory
            .get(body)
            .and_then(|bag| bag.neutral)
            .filter(|slot| slot.tier > 0)?;
        Some(NeutralEquippedKey {
            artifact: equipped.artifact.id,
            enchantment: equipped.enchantment.id,
            enchantment_level: equipped.enchantment.level,
            tier: equipped.tier,
        })
    }

    fn nominal_mana_cost(id: ItemId) -> i32 {
        bota_core::item_def(id).map_or(0, |def| def.mana_cost)
    }

    fn slot_state_unchanged(
        prev: Option<NeutralSlotStateKey>,
        now: NeutralSlotStateKey,
        tick: u32,
    ) -> bool {
        prev.is_some_and(|p| {
            p.active == now.active
                && p.mana_cost == now.mana_cost
                && if now.ready_at > 0 {
                    p.ready_at == now.ready_at
                } else {
                    p.ready_at <= tick
                }
        })
    }

    fn emit_seat_neutral_equipped(&mut self, index: usize, events: &mut Vec<Event>) {
        let seat_slot = self.seats[index].slot;
        let seat_team = self.seats[index].team;
        let Some(hero) = self.seats[index].unit else {
            return;
        };
        let enemy = super::fight::other_side(seat_team);
        let own_key = self.equipped_key(hero);
        let enemy_body = self.neutral_sight_body(hero, seat_team, enemy);
        let enemy_key = enemy_body.and_then(|body| self.equipped_key(body));
        let cache = &mut self.neutral_crafting.seats[index].emitted;
        let mut tell = [false; 2];
        for (side, team) in [(0, Team::Radiant), (1, Team::Dire)] {
            let (visible, key) = if team == seat_team {
                (true, own_key)
            } else {
                (enemy_body.is_some(), enemy_key)
            };
            if !visible {
                cache.equipped[side] = None;
                cache.slot_state[side] = None;
                continue;
            }
            if cache.equipped[side] != key {
                cache.equipped[side] = key;
                cache.slot_state[side] = None;
                tell[side] = true;
            }
        }
        if !(tell[0] || tell[1]) {
            return;
        }
        events.push(Event::NeutralEquipped {
            slot: seat_slot,
            team: seat_team,
            own: own_key,
            enemy: enemy_key,
            visible_to: EventVisibility::of(tell[0], tell[1]),
        });
    }

    fn slot_state_key(&self, body: Entity, own: bool) -> Option<NeutralSlotStateKey> {
        let stack = self
            .inventory
            .get(body)?
            .neutral
            .filter(|slot| slot.tier > 0)?
            .artifact;
        let (ready_at, mana_cost) = if own {
            let ready = if stack.cooldown > 0 {
                self.tick.saturating_add(stack.cooldown)
            } else {
                0
            };
            (ready, self.item_mana_cost(body, stack.id))
        } else {
            (0, Self::nominal_mana_cost(stack.id))
        };
        Some(NeutralSlotStateKey {
            ready_at,
            active: stack.active,
            mana_cost,
        })
    }

    fn emit_seat_neutral_slot_state(&mut self, index: usize, events: &mut Vec<Event>) {
        let seat_slot = self.seats[index].slot;
        let seat_team = self.seats[index].team;
        let Some(hero) = self.seats[index].unit else {
            return;
        };
        let enemy = super::fight::other_side(seat_team);
        let own_key = self.slot_state_key(hero, true);
        let enemy_key = self
            .neutral_sight_body(hero, seat_team, enemy)
            .and_then(|body| self.slot_state_key(body, false));
        let tick = self.tick;
        let cache = &mut self.neutral_crafting.seats[index].emitted.slot_state;
        let mut tell = [false; 2];
        for (side, team) in [(0, Team::Radiant), (1, Team::Dire)] {
            let key = if team == seat_team {
                own_key
            } else {
                enemy_key
            };
            let Some(key) = key else {
                cache[side] = None;
                continue;
            };
            if !Self::slot_state_unchanged(cache[side], key, tick) {
                cache[side] = Some(key);
                tell[side] = true;
            }
        }
        if !(tell[0] || tell[1]) {
            return;
        }
        let empty = NeutralSlotStateKey {
            ready_at: 0,
            active: false,
            mana_cost: 0,
        };
        let own_out = own_key.unwrap_or(empty);
        let enemy_out = enemy_key.unwrap_or(empty);
        events.push(Event::NeutralSlotState {
            slot: seat_slot,
            team: seat_team,
            ready_at: own_out.ready_at,
            active: own_out.active,
            mana_cost: own_out.mana_cost,
            enemy_active: enemy_out.active,
            enemy_nominal_mana_cost: enemy_out.mana_cost,
            visible_to: EventVisibility::of(tell[0], tell[1]),
        });
    }

    /// Read-only catch-up neutral facts for a live spectator who just joined mid-match or
    /// switched `ViewAs` (`viewing == None` for full map, `Some(team)` for one side).
    #[cfg_attr(any(not(feature = "server"), target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn neutral_crafting_catchup_events(&self, viewing: Option<Team>) -> Vec<EventKind> {
        if !self.neutral_crafting.enabled {
            return Vec::new();
        }
        let seconds = neutral_game_seconds(self.clock(), self.schedule());
        let mut out = Vec::new();
        for (index, seat) in self.seats.iter().enumerate() {
            let Some(nc) = self.neutral_crafting.seats.get(index).copied() else {
                continue;
            };
            let own = viewing.is_none_or(|team| team == seat.team);
            if own {
                let offer_tier = nc.offer.map(|offer| offer.tier);
                let craft_cost =
                    offer_tier.and_then(|_| neutral_craft_cost(nc.crafted_tier, nc.recrafts));
                let cap = madstone_cap(nc.crafted_tier, seconds);
                let (artifacts, enchantments) = match nc.offer {
                    Some(offer) => (offer.artifacts().to_vec(), offer.enchantments().to_vec()),
                    None => (Vec::new(), Vec::new()),
                };
                out.push(EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
                    slot: seat.slot,
                    madstone: nc.madstone,
                    madstone_cap: cap,
                    crafted_tier: nc.crafted_tier,
                    recrafts: nc.recrafts,
                    offer_tier,
                    craft_cost,
                    artifacts,
                    enchantments,
                })));
            }
            let Some(hero) = seat.unit else {
                continue;
            };
            let source = match viewing {
                None => Some(hero),
                Some(team) => self.neutral_sight_body(hero, seat.team, team),
            };
            let Some((eq, state)) = source
                .and_then(|body| Some((self.equipped_key(body)?, self.slot_state_key(body, own)?)))
            else {
                continue;
            };
            out.push(EventKind::NeutralEquipped {
                slot: seat.slot,
                artifact: eq.artifact,
                enchantment: eq.enchantment,
                enchantment_level: eq.enchantment_level,
                tier: eq.tier,
            });
            out.push(EventKind::NeutralSlotState {
                slot: seat.slot,
                ready_at: state.ready_at,
                active: state.active,
                mana_cost: state.mana_cost,
            });
        }
        out
    }
}
