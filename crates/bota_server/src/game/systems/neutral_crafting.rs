//! Neutral item crafting: Madstone awards on camp clear, deterministic per-player tier offers,
//! crafting into the dedicated neutral slot, and private/public restated wire facts.

use bota_core::{
    camp_madstone_award, craft_neutral_refusal, draw_neutral_offer, hero_def, madstone_cap,
    neutral_craft_cost, neutral_game_seconds, neutral_tier_unlocked, next_neutral_tier,
};
use bota_proto::{EventKind, ItemId, NeutralCraftingView, RejectReason, SlotId, Team};

use crate::game::{
    Entity, Event, EventVisibility, ItemStack, NeutralCraftingEmitted, NeutralCraftingSeat,
    NeutralCraftingWorld, NeutralEquippedKey, NeutralSlot, NeutralSlotStateKey, World,
};

impl World {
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

    /// Materializes deterministic neutral offers for every seat whose next tier is unlocked.
    pub(crate) fn ensure_neutral_offers(&mut self) {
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
            let seat_nc = self.neutral_crafting.seats[index];
            let Some(tier) = next_neutral_tier(seat_nc.crafted_tier) else {
                continue;
            };
            if !neutral_tier_unlocked(tier, seconds) {
                continue;
            }
            if seat_nc.offer.is_some_and(|offer| offer.tier == tier) {
                continue;
            }
            let primary = hero_def(self.seats[index].hero).and_then(|def| def.unit.primary);
            let current_artifact = self.seats[index]
                .unit
                .and_then(|hero| self.inventory.get(hero))
                .and_then(|bag| bag.neutral)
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

    /// Awards Madstone at most once per cleared neutral camp after a tick's falls have all been
    /// retired, so AoE kills removing multiple creeps in one tick never double-credit a camp.
    pub(crate) fn award_cleared_camps(&mut self, fallen_camps: &[(u8, Option<Entity>)]) {
        if !self.neutral_crafting.enabled {
            return;
        }
        let seconds = neutral_game_seconds(self.clock(), self.schedule());
        for &(camp, killer) in fallen_camps {
            let Some(camp_def) = self.map.camps.get(usize::from(camp)) else {
                continue;
            };
            let remaining = self.entities.iter().any(|other| {
                self.alive(other)
                    && self
                        .camp_home
                        .get(other)
                        .is_some_and(|home| home.camp == Some(camp))
            });
            if remaining {
                continue;
            }
            let Some(killer) = killer else {
                continue;
            };
            let Some(killer_team) = self.team.get(killer).copied() else {
                continue;
            };
            if killer_team == Team::Neutral {
                continue;
            }
            let killer_seat = self.seat_of(killer).or_else(|| {
                self.owner
                    .get(killer)
                    .and_then(|slot| self.seats.iter().position(|seat| seat.slot == *slot))
            });
            let award = camp_madstone_award(camp_def.kind);
            let killer_gain = killer_seat.map_or(0, |seat_idx| {
                self.grant_madstone_capped(seat_idx, u16::from(award.primary), seconds)
            });
            let mut stream = None;
            let mut touched = vec![false; self.seats.len()];
            if let Some(seat_idx) = killer_seat
                && seat_idx < touched.len()
            {
                touched[seat_idx] = true;
            }
            let teammates: Vec<usize> = (0..self.seats.len())
                .filter(|&idx| {
                    Some(idx) != killer_seat
                        && self.seats[idx].team == killer_team
                        && self.madstone_headroom(idx, seconds) > 0
                })
                .collect();
            let secondary_gain = if !teammates.is_empty() && award.secondary > 0 {
                let pick = if teammates.len() == 1 {
                    0
                } else {
                    stream
                        .get_or_insert_with(|| self.rng.for_neutral_secondary(camp, self.tick))
                        .below(teammates.len() as u32) as usize
                };
                let chosen = teammates[pick];
                touched[chosen] = true;
                self.grant_madstone_capped(chosen, u16::from(award.secondary), seconds)
            } else {
                0
            };
            let mut excess = u16::from(award.primary)
                .saturating_sub(killer_gain)
                .saturating_add(u16::from(award.secondary).saturating_sub(secondary_gain));
            while excess > 0 {
                let mut candidates: Vec<usize> = (0..self.seats.len())
                    .filter(|&idx| {
                        Some(idx) != killer_seat
                            && self.seats[idx].team == killer_team
                            && !touched[idx]
                            && self.madstone_headroom(idx, seconds) > 0
                    })
                    .collect();
                if candidates.is_empty() {
                    candidates = (0..self.seats.len())
                        .filter(|&idx| {
                            Some(idx) != killer_seat
                                && self.seats[idx].team == killer_team
                                && self.madstone_headroom(idx, seconds) > 0
                        })
                        .collect();
                }
                if candidates.is_empty() {
                    break;
                }
                let pick = if candidates.len() == 1 {
                    0
                } else {
                    stream
                        .get_or_insert_with(|| self.rng.for_neutral_secondary(camp, self.tick))
                        .below(candidates.len() as u32) as usize
                };
                let chosen = candidates[pick];
                touched[chosen] = true;
                let gained = self.grant_madstone_capped(chosen, 1, seconds);
                if gained == 0 {
                    break;
                }
                excess = excess.saturating_sub(gained);
            }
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

    /// Admission check for [`bota_proto::Order::CraftNeutral`].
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
            .ok_or(RejectReason::HeroDead)?;
        let nc = self
            .neutral_crafting
            .seats
            .get(index)
            .copied()
            .unwrap_or_default();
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
        let nc_mut = &mut self.neutral_crafting.seats[index];
        nc_mut.madstone = nc_mut.madstone.saturating_sub(cost);
        if nc_mut.crafted_tier < offer.tier {
            nc_mut.crafted_tier = offer.tier;
        } else {
            nc_mut.recrafts = nc_mut.recrafts.saturating_add(1);
        }
        nc_mut.offer = None;
        if let Some(hero) = self.seats[index].unit
            && let Some(bag) = self.inventory.get_mut(hero)
        {
            let had_curio = bag
                .neutral
                .as_ref()
                .is_some_and(|n| n.artifact.id == super::neutral_items_rt::DORMANT_CURIO);
            let mut art_stack = ItemStack::granted(artifact_id, slot, self.tick, 0);
            art_stack.level = offer.tier;
            let mut ench_stack = ItemStack::granted(ench.item, slot, self.tick, 0);
            ench_stack.level = ench.level;
            bag.neutral = Some(NeutralSlot {
                artifact: art_stack,
                enchantment: ench_stack,
                tier: offer.tier,
            });
            self.neutral_items_rt.broken_regalia.retain(|&e| e != hero);
            if had_curio {
                let bonus = bota_core::item_def(super::neutral_items_rt::DORMANT_CURIO)
                    .map_or(30, |d| d.value_int("item_potency"));
                self.neutral_items_rt
                    .curio_boost
                    .retain(|&(s, _)| s != slot);
                self.neutral_items_rt.curio_boost.push((slot, bonus));
            }
            self.refresh_stats_of(hero);
        }
        self.ensure_neutral_offers();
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

    /// Who may observe a seat's equipped neutral item: its own side always, and the enemy side
    /// whenever any visible unit showing as this hero (real hero or illusion) is in sight,
    /// matching `project_talents` so illusions never leak real hero identity.
    fn hero_sight_visibility(&self, hero: Entity, seat_team: Team) -> EventVisibility {
        let enemy = super::fight::other_side(seat_team);
        let enemy_sees = self
            .entities
            .iter()
            .any(|entity| self.shows_as(entity) == hero && self.shows(enemy, entity));
        if enemy_sees {
            EventVisibility::Everyone
        } else {
            EventVisibility::OneTeam(seat_team)
        }
    }

    fn emit_seat_neutral_equipped(&mut self, index: usize, events: &mut Vec<Event>) {
        let seat_slot = self.seats[index].slot;
        let seat_team = self.seats[index].team;
        let Some(hero) = self.seats[index].unit else {
            return;
        };
        let vis = self.hero_sight_visibility(hero, seat_team);
        let prev = self.neutral_crafting.seats[index].emitted.equipped;
        let Some(equipped) = self.inventory.get(hero).and_then(|bag| bag.neutral) else {
            // Hero lost its equipped neutral item (e.g. ResetHero): tell any team that had
            // previously observed an equipped item once the hero is visible to them.
            let clear_radiant = vis.tells(Team::Radiant) && prev[0].is_some();
            let clear_dire = vis.tells(Team::Dire) && prev[1].is_some();
            if !(clear_radiant || clear_dire) {
                return;
            }
            let cache = &mut self.neutral_crafting.seats[index].emitted;
            if clear_radiant {
                cache.equipped[0] = None;
                cache.slot_state[0] = None;
            }
            if clear_dire {
                cache.equipped[1] = None;
                cache.slot_state[1] = None;
            }
            let emit_vis = EventVisibility::of(clear_radiant, clear_dire);
            events.push(Event::Fact {
                kind: EventKind::NeutralEquipped {
                    slot: seat_slot,
                    artifact: ItemId(0),
                    enchantment: ItemId(0),
                    enchantment_level: 0,
                    tier: 0,
                },
                visible_to: emit_vis,
                gold_hidden_from: None,
                source_told_to: emit_vis,
            });
            return;
        };
        let key = NeutralEquippedKey {
            artifact: equipped.artifact.id,
            enchantment: equipped.enchantment.id,
            enchantment_level: equipped.enchantment.level,
            tier: equipped.tier,
        };
        let cache = &mut self.neutral_crafting.seats[index].emitted;
        if !vis.tells(Team::Radiant) {
            cache.equipped[0] = None;
            cache.slot_state[0] = None;
        }
        if !vis.tells(Team::Dire) {
            cache.equipped[1] = None;
            cache.slot_state[1] = None;
        }
        let tell_radiant = vis.tells(Team::Radiant) && prev[0] != Some(key);
        let tell_dire = vis.tells(Team::Dire) && prev[1] != Some(key);
        if !(tell_radiant || tell_dire) {
            return;
        }
        if tell_radiant {
            cache.equipped[0] = Some(key);
            cache.slot_state[0] = None;
        }
        if tell_dire {
            cache.equipped[1] = Some(key);
            cache.slot_state[1] = None;
        }
        let emit_vis = EventVisibility::of(tell_radiant, tell_dire);
        events.push(Event::Fact {
            kind: EventKind::NeutralEquipped {
                slot: seat_slot,
                artifact: key.artifact,
                enchantment: key.enchantment,
                enchantment_level: key.enchantment_level,
                tier: key.tier,
            },
            visible_to: emit_vis,
            gold_hidden_from: None,
            source_told_to: emit_vis,
        });
    }

    fn emit_seat_neutral_slot_state(&mut self, index: usize, events: &mut Vec<Event>) {
        let seat_slot = self.seats[index].slot;
        let seat_team = self.seats[index].team;
        let Some(hero) = self.seats[index].unit else {
            return;
        };
        let Some(equipped) = self.inventory.get(hero).and_then(|bag| bag.neutral) else {
            return;
        };
        let stack = equipped.artifact;
        let ready_at = if stack.cooldown > 0 {
            self.tick.saturating_add(stack.cooldown)
        } else {
            0
        };
        let mana_cost = self.item_mana_cost(hero, stack.id);
        let now_key = NeutralSlotStateKey {
            ready_at,
            active: stack.active,
            mana_cost,
        };
        let vis = self.hero_sight_visibility(hero, seat_team);
        let tick = self.tick;
        let unchanged = |prev: Option<NeutralSlotStateKey>| {
            prev.is_some_and(|p| {
                p.active == now_key.active
                    && p.mana_cost == now_key.mana_cost
                    && if now_key.ready_at > 0 {
                        p.ready_at == now_key.ready_at
                    } else {
                        p.ready_at <= tick
                    }
            })
        };
        let cache = &mut self.neutral_crafting.seats[index].emitted.slot_state;
        if !vis.tells(Team::Radiant) {
            cache[0] = None;
        }
        if !vis.tells(Team::Dire) {
            cache[1] = None;
        }
        let prev = *cache;
        let tell_radiant = vis.tells(Team::Radiant) && !unchanged(prev[0]);
        let tell_dire = vis.tells(Team::Dire) && !unchanged(prev[1]);
        if !(tell_radiant || tell_dire) {
            return;
        }
        if tell_radiant {
            cache[0] = Some(now_key);
        }
        if tell_dire {
            cache[1] = Some(now_key);
        }
        let emit_vis = EventVisibility::of(tell_radiant, tell_dire);
        events.push(Event::Fact {
            kind: EventKind::NeutralSlotState {
                slot: seat_slot,
                ready_at: now_key.ready_at,
                active: now_key.active,
                mana_cost: now_key.mana_cost,
            },
            visible_to: emit_vis,
            gold_hidden_from: None,
            source_told_to: emit_vis,
        });
    }

    /// Read-only catch-up neutral facts for a live spectator who just joined mid-match or
    /// switched `ViewAs` (`viewing == None` for full map, `Some(team)` for one side).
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
            if viewing.is_none_or(|team| team == seat.team) {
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
            let Some(equipped) = self.inventory.get(hero).and_then(|bag| bag.neutral) else {
                continue;
            };
            let vis = self.hero_sight_visibility(hero, seat.team);
            if viewing.is_none_or(|team| vis.tells(team)) {
                out.push(EventKind::NeutralEquipped {
                    slot: seat.slot,
                    artifact: equipped.artifact.id,
                    enchantment: equipped.enchantment.id,
                    enchantment_level: equipped.enchantment.level,
                    tier: equipped.tier,
                });
                let stack = equipped.artifact;
                let ready_at = if stack.cooldown > 0 {
                    self.tick.saturating_add(stack.cooldown)
                } else {
                    0
                };
                let mana_cost = self.item_mana_cost(hero, stack.id);
                out.push(EventKind::NeutralSlotState {
                    slot: seat.slot,
                    ready_at,
                    active: stack.active,
                    mana_cost,
                });
            }
        }
        out
    }
}
