//! Player, seat sighting, dead-hero kit, and talent projection.

use dotaoss_core::rules;
use dotaoss_proto::{
    CreepScore, NeutralOfferView, OwnPlayerView, PlayerView, TalentSlot, TalentView, Talents, Team,
    Tick, Ticks,
};

use super::ability::AbilityProjectionMode;
use super::{shown, wire_id};
use crate::game::{Entity, Seat, World, item_views, refill_items};

impl World {
    pub fn project_players(
        &self,
        viewer: Option<Team>,
        players: &mut Vec<PlayerView>,
        ability_slots: &mut Vec<usize>,
    ) {
        let neutral_seconds = self
            .neutral_crafting
            .enabled
            .then(|| dotaoss_core::neutral_game_seconds(self.clock(), self.schedule()))
            .flatten();
        for (index, seat) in self.seats.iter().enumerate() {
            if let Some(previous) = players.get_mut(index) {
                let prev_stash = previous.take_stash();
                let prev_offers = previous.take_neutral_offers();
                *previous = self.project_player(
                    viewer,
                    index,
                    seat,
                    neutral_seconds,
                    prev_stash,
                    prev_offers,
                    ability_slots,
                );
            } else {
                players.push(self.project_player(
                    viewer,
                    index,
                    seat,
                    neutral_seconds,
                    None,
                    Vec::new(),
                    ability_slots,
                ));
            }
        }
        players.truncate(self.seats.len());
    }

    /// One seat as a viewer is told of it. For the seat's own side and full
    /// views, `unit` names the hero dead or alive; for the other side, `unit`
    /// is sent only while the viewer sees the hero alive with no same-side
    /// illusions and no Mischief disguise. As Dota's scoreboard has it, the
    /// other side is told the hero's level as it last saw it, and neither its
    /// experience, its gold nor its last hits and denies; its kills, deaths,
    /// assists and respawn wait are public.
    #[allow(clippy::too_many_arguments)]
    fn project_player(
        &self,
        viewer: Option<Team>,
        index: usize,
        seat: &Seat,
        neutral_seconds: Option<u32>,
        stash: Option<Vec<Option<dotaoss_proto::ItemView>>>,
        mut neutral_offers: Vec<NeutralOfferView>,
        ability_slots: &mut Vec<usize>,
    ) -> PlayerView {
        let mana_rate = self.mana_cost_rate_of(seat.unit);
        let own = viewer.is_none_or(|team| team == seat.team || self.seat_driven_from(team, seat));
        let sighting = self.project_sighting(viewer, seat, own);
        let own_view = own.then(|| {
            let mut items = stash.unwrap_or_default();
            refill_items(
                &mut items,
                &seat.stash,
                mana_rate,
                &seat.item_clocks,
                self.tick,
            );
            self.price_sales(&seat.stash, &mut items);
            self.project_neutral_offers(index, neutral_seconds, &mut neutral_offers);
            let dead = seat.dead();
            let kit = seat
                .unit
                .filter(|_| dead)
                .map(|hero| self.kit_of(hero, seat, mana_rate, &seat.item_clocks, ability_slots));
            let kit_mana = seat
                .unit
                .filter(|_| dead)
                .and_then(|hero| self.mana.get(hero))
                .map(|mana| shown(mana.mana));
            let courier_bag = seat
                .courier
                .filter(|courier| !self.alive(*courier))
                .and_then(|courier| self.inventory.get(courier))
                .map(|bag| {
                    let mut items = item_views(bag, mana_rate, &seat.item_clocks, self.tick);
                    self.price_sales(bag, &mut items);
                    items
                });
            OwnPlayerView {
                xp: sighting.xp,
                gold: seat.gold,
                reliable_gold: seat.reliable_gold(),
                net_worth: self.owned_net_worth(seat),
                creep_score: CreepScore {
                    last_hits: seat.last_hits,
                    denies: seat.denies,
                },
                buyback: self.buyback_view(seat),
                backpack: self.backpack_view(seat).unwrap_or_default(),
                upgrades: self.upgrades_chosen_by(seat),
                stash: Some(items),
                kit,
                kit_mana,
                courier_bag,
                courier_respawn_left: (seat.courier_left > 0)
                    .then_some(Ticks::new(seat.courier_left)),
                neutral_offers,
            }
        });
        PlayerView {
            slot: seat.slot,
            team: seat.team,
            hero: seat.hero,
            unit: seat
                .unit
                .filter(|&unit| {
                    own || dotaoss_core::disclosure::enemy_seat_hero_visible(
                        viewer.is_some_and(|team| self.shows(team, unit))
                            && !self.mischief_disguises(viewer, unit),
                        viewer.is_some_and(|team| self.shows_same_side_illusion(team, unit)),
                    )
                })
                .map(wire_id),
            level: sighting.level,
            kills: seat.kills,
            deaths: seat.deaths,
            assists: seat.assists,
            respawn_left: Ticks::new(seat.respawn_left),
            seen_at: sighting.at.map(Tick::new),
            bought_back_at: seat
                .buyback
                .last
                .map(|tick| Tick::new(tick.saturating_add(1))),
            abandoned: seat.abandoned,
            connected: !seat.abandoned,
            own: own_view,
        }
    }

    /// Whether `team` sees an illusion of `hero` that stands on the hero's side.
    fn shows_same_side_illusion(&self, team: Team, hero: Entity) -> bool {
        self.illusion.iter().any(|(entity, illusion)| {
            illusion.of == hero
                && self.entities.contains(entity)
                && self.team.get(entity) == self.team.get(hero)
                && self.shows(team, entity)
        })
    }

    fn project_sighting(
        &self,
        viewer: Option<Team>,
        seat: &Seat,
        own: bool,
    ) -> crate::game::Sighting {
        if own
            || seat.unit.zip(viewer).is_some_and(|(unit, team)| {
                self.shows(team, unit) && !self.mischief_disguises(viewer, unit)
            })
        {
            crate::game::Sighting {
                level: seat.level,
                xp: seat.xp,
                at: Some(self.tick),
            }
        } else {
            let mut sighted = viewer
                .and_then(dotaoss_core::side_index)
                .map_or(crate::game::Sighting::START, |side| seat.sighted[side]);
            if let Some((unit, team)) = seat.unit.zip(viewer)
                && let Some(illusion) = self.visible_illusion_of(team, unit)
            {
                if let Some(level) = self.level.get(illusion) {
                    sighted.level = sighted.level.max(level.0);
                }
                sighted.at = Some(self.tick);
            }
            sighted
        }
    }

    /// What a dead hero carries and has learned, for its own side's HUD.
    fn kit_of(
        &self,
        hero: Entity,
        seat: &Seat,
        mana_rate: i32,
        clocks: &[(dotaoss_proto::ItemId, u32)],
        ability_slots: &mut Vec<usize>,
    ) -> dotaoss_proto::Kit {
        let bag = self.inventory.get(hero);
        dotaoss_proto::Kit {
            abilities: {
                let mut abilities = Vec::new();
                self.ability_views(
                    hero,
                    AbilityProjectionMode::Own(self.ability_holder(
                        hero,
                        seat.level,
                        self.effective_upgrades_of(hero),
                    )),
                    &mut abilities,
                    ability_slots,
                    false,
                );
                abilities
            },
            items: bag.map_or_else(Vec::new, |bag| {
                let mut items = item_views(bag, mana_rate, clocks, self.tick);
                self.price_sales(bag, &mut items);
                for item in items.iter_mut().flatten() {
                    item.set_range(Some(self.told_item_reach(hero, item.id)));
                }
                items
            }),
            town_portal: bag.and_then(|bag| bag.town_portal.flatten()).map(|stack| {
                let mut view = self.priced_item_view(&stack, mana_rate, clocks);
                view.set_range(Some(self.told_item_reach(hero, view.id)));
                view
            }),
            sellable_slots: (0..crate::game::BAG_SLOTS + seat.stash.slots.len())
                .chain(core::iter::once(rules::TOWN_PORTAL_SLOT))
                .filter(|at| self.sale_while_down(seat, *at).is_ok())
                .fold(0u32, |mask, at| mask | (1u32 << at)),
            reincarnating: seat.reincarnating_at.is_some(),
            neutral: self.project_neutral(hero, true),
            max_hp: self
                .stats
                .get(hero)
                .map_or(0, |stats| stats.max_hp.to_int()),
            max_mana: self
                .stats
                .get(hero)
                .map_or(0, |stats| stats.max_mana.to_int()),
            recap: seat.death_recap.clone(),
        }
    }

    /// Talents of allied seats and those the viewer's players order (including fallen heroes),
    /// learned talents of visibly identified opposing heroes (without private learnability flags),
    /// or all seats in a full view.
    pub fn project_talents(&self, viewer: Option<Team>) -> impl Iterator<Item = TalentView> + '_ {
        self.seats.iter().filter_map(move |seat| {
            let source = seat.unit?;
            let own =
                viewer.is_none_or(|team| team == seat.team || self.seat_driven_from(team, seat));
            if !own {
                let visible = viewer.is_some_and(|team| {
                    dotaoss_core::disclosure::enemy_seat_hero_visible(
                        self.shows(team, source) && !self.mischief_disguises(viewer, source),
                        self.shows_same_side_illusion(team, source),
                    )
                });
                if !visible {
                    return None;
                }
            }
            let book = self.abilities.get(source)?;
            if !book.has_tree() {
                return None;
            }
            let (may_learn, may_learn_attribute_bonus) = if own {
                let learnable = (0..TalentSlot::COUNT)
                    .filter_map(TalentSlot::new)
                    .filter(|slot| self.can_learn_talent(source, *slot))
                    .fold(Talents::default(), |acc, slot| {
                        acc.with(slot).unwrap_or(acc)
                    });
                (
                    Some(learnable),
                    Some(self.can_learn_attribute_bonus(source)),
                )
            } else {
                (None, None)
            };
            Some(TalentView {
                slot: seat.slot,
                learned: book.talents,
                attribute_bonus: book.attribute_bonus,
                may_learn,
                may_learn_attribute_bonus,
            })
        })
    }
}
