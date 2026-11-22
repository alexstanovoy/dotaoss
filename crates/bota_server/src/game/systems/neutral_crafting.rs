//! Neutral item crafting: Madstone awards on camp clear, deterministic per-player tier offers,
//! crafting into the dedicated neutral slot, and private/public restated wire facts.

use bota_core::{
    camp_madstone_award, craft_neutral_refusal, draw_neutral_offer, hero_def, madstone_cap,
    neutral_craft_cost, neutral_game_seconds, neutral_tier_unlocked, next_neutral_tier,
};
use bota_proto::{Attribute, EventKind, NeutralCraftingView, RejectReason, SlotId, Team};

use crate::game::{
    Entity, Event, EventVisibility, ItemStack, NeutralCraftingSeat, NeutralCraftingWorld,
    NeutralSlot, World,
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
            let primary = hero_def(self.seats[index].hero)
                .and_then(|def| def.unit.primary)
                .unwrap_or(Attribute::Strength);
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
            if let Some(seat_idx) = killer_seat {
                self.grant_madstone_capped(seat_idx, u16::from(award.primary), seconds);
            }
            let teammates: Vec<usize> = (0..self.seats.len())
                .filter(|&idx| {
                    Some(idx) != killer_seat
                        && self.seats[idx].team == killer_team
                        && self.madstone_headroom(idx, seconds) > 0
                })
                .collect();
            if !teammates.is_empty() {
                let pick = if teammates.len() == 1 {
                    0
                } else {
                    let mut stream = self.rng.for_neutral_secondary(camp, self.tick);
                    stream.below(teammates.len() as u32) as usize
                };
                self.grant_madstone_capped(teammates[pick], u16::from(award.secondary), seconds);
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

    fn grant_madstone_capped(&mut self, seat_idx: usize, amount: u16, seconds: Option<u32>) {
        let headroom = self.madstone_headroom(seat_idx, seconds);
        let gained = amount.min(headroom);
        if gained > 0
            && let Some(nc) = self.neutral_crafting.seats.get_mut(seat_idx)
        {
            nc.madstone = nc.madstone.saturating_add(gained);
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
            let mut art_stack = ItemStack::granted(artifact_id, slot, self.tick, 0);
            art_stack.level = offer.tier;
            let mut ench_stack = ItemStack::granted(ench.item, slot, self.tick, 0);
            ench_stack.level = ench.level;
            bag.neutral = Some(NeutralSlot {
                artifact: art_stack,
                enchantment: ench_stack,
                tier: offer.tier,
            });
            self.refresh_stats_of(hero);
        }
        self.ensure_neutral_offers();
    }

    /// Restated per-tick events for neutral crafting (own side + full spectator/replay) and
    /// equipped neutral items (own side + full spectator/replay + opponent only when hero is
    /// visible). Emits nothing when neutral items are disabled.
    pub(crate) fn neutral_crafting_facts(&self, events: &mut Vec<Event>) {
        if !self.neutral_crafting.enabled {
            return;
        }
        let seconds = neutral_game_seconds(self.clock(), self.schedule());
        for (index, seat) in self.seats.iter().enumerate() {
            let nc = self
                .neutral_crafting
                .seats
                .get(index)
                .copied()
                .unwrap_or_default();
            let offer_tier = nc.offer.map(|offer| offer.tier);
            let craft_cost =
                offer_tier.and_then(|_| neutral_craft_cost(nc.crafted_tier, nc.recrafts));
            let (artifacts, enchantments) = match nc.offer {
                Some(offer) => (offer.artifacts().to_vec(), offer.enchantments().to_vec()),
                None => (Vec::new(), Vec::new()),
            };
            let own_side = EventVisibility::OneTeam(seat.team);
            events.push(Event::Fact {
                kind: EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
                    slot: seat.slot,
                    madstone: nc.madstone,
                    madstone_cap: madstone_cap(nc.crafted_tier, seconds),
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
            if let Some(hero) = seat.unit
                && let Some(equipped) = self.inventory.get(hero).and_then(|bag| bag.neutral)
            {
                let vis = if self.alive(hero) {
                    self.who_may_know(hero, None)
                } else {
                    own_side
                };
                events.push(Event::Fact {
                    kind: EventKind::NeutralEquipped {
                        slot: seat.slot,
                        artifact: equipped.artifact.id,
                        enchantment: equipped.enchantment.id,
                        enchantment_level: equipped.enchantment.level,
                        tier: equipped.tier,
                    },
                    visible_to: vis,
                    gold_hidden_from: None,
                    source_told_to: vis,
                });
            }
        }
    }
}
