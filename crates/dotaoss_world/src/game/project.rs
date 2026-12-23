//! The world as a side is allowed to see it.

use dotaoss_core::{
    ModifierKind, ability_mana_cost,
    contextual_swap::{comes_and_goes, contextual_sub, is_contextual_sub},
    effect_def, kind_def, phase_ticks_left, rules,
};
use dotaoss_proto::{
    AbilityId, AbilityView, AggroView, BarrierView, CastView, CreepTier, EffectView, Fixed,
    GameSpan, Inflictor, ItemView, NeutralOfferView, Order, PlayerView, ProjectileView, SideFacts,
    StatusFlags, SwingView, TalentSlot, TalentView, Talents, Team, TetherHead, TetherSpan,
    TetherView, Tick, Ticks, UnitKind, UnitView, WorkshopCastability, WorkshopCastabilityView,
    WorldView,
};

use crate::game::{
    ActionPhase, ActionState, Entity, Inventory, ItemStack, Seat, Stats, World, item_view,
    item_views, refill_items,
};
use crate::profile::Phase;
use dotaoss_core::heroes::bristleback::data::BRISTLEBACK_BRISTLEBACK_V as BRISTLEBACK_V;

const _: () = assert!(rules::TOWN_PORTAL_SLOT < u32::BITS as usize);
const _: () = assert!(dotaoss_proto::MAX_ABILITY_SLOTS <= u8::BITS as usize);
// Whatever part of a book is off the bar, its own side is told all of it. The few abilities a hero
// may hold beside its book fit as well: its bar shows more of the book than that.
const _: () = assert!(crate::game::MAX_BOOK_ENTRIES <= dotaoss_proto::MAX_HIDDEN_ABILITIES);

/// The handle as it travels on the wire.
pub fn wire_id(entity: Entity) -> dotaoss_proto::EntityId {
    dotaoss_proto::EntityId::new(entity.index().0, entity.generation().0.get())
}

impl World {
    /// The world through one side's fog of war.
    /// How far cheats moved the clocks, absent while they never did.
    fn clock_shift(&self) -> Option<dotaoss_proto::ClockShift> {
        (self.clock_shift != dotaoss_proto::ClockShift::default()).then_some(self.clock_shift)
    }

    pub fn view(&self, team: Team) -> WorldView {
        self.project(Some(team))
    }

    /// The whole world, for spectators and the replay.
    pub fn view_full(&self) -> WorldView {
        self.project(None)
    }

    /// What the snapshot of everything `full` cannot tell a side's replay: the hero each illusion
    /// images, which a unit of another seat may control, and the ability bar the other side is
    /// told of a unit when it is not the one the snapshot shows (that is its own side's).
    pub fn side_facts(&self, full: &WorldView, scratch: &mut ProjectScratch) -> SideFacts {
        let mut facts = SideFacts::default();
        self.side_facts_into(full, scratch, &mut facts);
        facts
    }

    /// Writes [`Self::side_facts`] into `facts`, recycling `facts`'s buffers and inner ability-bar `Vec`s.
    pub(crate) fn side_facts_into(
        &self,
        full: &WorldView,
        scratch: &mut ProjectScratch,
        facts: &mut SideFacts,
    ) {
        facts.tick = full.tick;
        facts.images.clear();
        for (_, mut bar) in facts.enemy_bars.drain(..) {
            bar.clear();
            scratch.spare_bars.push(bar);
        }
        for unit in &full.units {
            let Some(entity) = self.of_wire(unit.id) else {
                continue;
            };
            if let Some(illusion) = self.illusion.get(entity) {
                facts.images.push((unit.id, wire_id(illusion.of)));
            }
            if let Some(bar) = self.enemy_bar_unless_recycled(
                entity,
                &unit.abilities,
                &mut scratch.ability_slots,
                &mut scratch.spare_bars,
            ) {
                facts.enemy_bars.push((unit.id, bar));
            }
        }
        debug_assert!(facts.images.len() <= dotaoss_proto::limits::MAX_SIDE_IMAGES);
        debug_assert!(facts.enemy_bars.len() <= dotaoss_proto::limits::MAX_SIDE_BARS);
    }

    /// The abilities the other side is told `entity` has, unless they are the `shown` ones.
    fn enemy_bar_unless_recycled(
        &self,
        entity: Entity,
        shown: &[AbilityView],
        slots: &mut Vec<usize>,
        spare_bars: &mut Vec<Vec<AbilityId>>,
    ) -> Option<Vec<AbilityId>> {
        let book = self.abilities.get(entity)?;
        // A kit with its own bar shows both sides the same one.
        if book.hud_entries().is_some() {
            return None;
        }
        self.native_visible_ability_slots(entity, book, false, slots);
        let bar = slots.iter().map(|&index| book.slots[index].id);
        if bar.clone().eq(shown.iter().map(|ability| ability.id)) {
            return None;
        }
        let mut out = spare_bars.pop().unwrap_or_default();
        out.clear();
        out.extend(bar);
        Some(out)
    }

    /// Everything a viewer is allowed to be told. `None` holds nothing back.
    fn project(&self, viewer: Option<Team>) -> WorldView {
        let mut view = WorldView::default();
        self.project_into(viewer, &mut view, &mut ProjectScratch::default(), None);
        view
    }

    pub fn project_into(
        &self,
        viewer: Option<Team>,
        view: &mut WorldView,
        scratch: &mut ProjectScratch,
        workshop: Option<&mut WorkshopCastabilityView>,
    ) {
        let _profile = self.scope(Phase::Projection);
        // The entity pass writes the fields ignored by the pattern below.
        self.project_entities(viewer, view, scratch, workshop);
        let WorldView {
            tick,
            viewer: viewed_as,
            units: _,
            projectiles: _,
            players,
            felled_trees,
            planted_trees,
            loot: _,
            aggro: _,
            order_delays,
            skipped_ticks,
            stock,
            talents,
            teleports,
            glyphs,
            clock,
            runes: _,
            pools,
            lairs,
            tethers: _,
            cheats,
            predicted_power_rune,
            relocate_warnings,
            ground_zones,
            pause,
            planted_tree_states,
            time_of_day_override,
            scans,
        } = view;
        *time_of_day_override = self.time_of_day_override();
        *tick = Tick::new(self.tick);
        *viewed_as = viewer;
        talents.clear();
        talents.extend(self.project_talents(viewer));
        self.project_players(viewer, players, &mut scratch.ability_slots);
        self.project_scans(viewer, scans);
        self.project_forest(viewer, felled_trees, planted_trees);
        planted_tree_states.clear();
        if let Some(team) = viewer {
            if let Some(known) = self.trees.known(team) {
                planted_tree_states.extend(known.planted_states.iter().map(|tree| tree.view));
            }
        } else {
            planted_tree_states.extend(self.trees.planted().iter().map(|tree| {
                dotaoss_proto::PlantedTreeView {
                    id: tree.id,
                    pos: tree.at,
                    kind: tree.kind,
                }
            }));
        }
        order_delays.clear();
        skipped_ticks.clear();
        stock.clear();
        stock.extend(self.project_stock(viewer));
        teleports.clear();
        teleports.extend(self.teleport_view_rows(viewer));
        glyphs.clear();
        glyphs.extend(self.glyph_views(viewer));
        *clock = self.clock_shift();
        self.project_pools(viewer, pools);
        lairs.clear();
        lairs.extend(self.project_lairs(viewer));
        *predicted_power_rune = self
            .knows_prognostications(viewer)
            .then(|| self.predicted_power_rune())
            .flatten();
        relocate_warnings.clear();
        relocate_warnings.extend(self.relocate_warnings());
        self.project_ground_zones(viewer, ground_zones);
        *pause = self.pause;
        *cheats = self.cheats.then_some(dotaoss_proto::CheatSwitches {
            all_vision: self.all_vision,
            creeps: !self.creeps_halted,
            free_spells: self.wtf,
            towers: !self.demo_settings.towers_disabled,
        });
        debug_assert!(within_limits(view), "a view past the protocol's bounds");
    }

    fn project_entities(
        &self,
        viewer: Option<Team>,
        view: &mut WorldView,
        scratch: &mut ProjectScratch,
        mut workshop: Option<&mut WorkshopCastabilityView>,
    ) {
        if view.units.capacity() == 0 {
            view.units.reserve_exact(self.entities.len());
        }
        view.projectiles.clear();
        view.loot.clear();
        view.runes.clear();
        view.aggro.clear();
        view.tethers.clear();
        debug_assert!(scratch.sheets.is_empty(), "sheets of an earlier projection");
        self.prepare_deny_scan(viewer, &mut scratch.deny_scan);
        let mut written = 0;
        for entity in self.entities.iter() {
            if !self.snapshot_revealed(entity) {
                continue;
            }
            if let (Some(hook), Some(at)) = (self.hook.get(entity), self.pos(entity)) {
                for side in [Team::Radiant, Team::Dire] {
                    if viewer.is_none_or(|viewer| viewer == side) {
                        view.tethers
                            .extend(self.project_tether(entity, hook, at, side));
                    }
                }
            }
            let seen = self.viewer_sees(viewer, entity);
            if !(seen || self.own_to(viewer, entity)) {
                continue;
            }
            let observe = workshop.is_some() && seen && viewer.as_ref() != self.team.get(entity);
            if let Some((unit, castability)) = self.told_unit(
                viewer,
                entity,
                view.units.get_mut(written),
                scratch,
                observe,
            ) {
                if let Some(workshop) = &mut workshop
                    && castability != WorkshopCastability::default()
                {
                    workshop.units.push((unit.id, castability));
                }
                view.aggro
                    .extend(self.project_aggro(viewer, entity, unit.kind));
                if let Some(previous) = view.units.get_mut(written) {
                    *previous = unit;
                } else {
                    view.units.push(unit);
                }
                written += 1;
            }
            view.projectiles
                .extend(self.project_projectile(viewer, entity));
            if seen {
                view.loot.extend(self.project_loot(viewer, entity));
                view.runes.extend(self.project_rune(viewer, entity));
            }
        }
        for mut unused in view.units.drain(written..) {
            scratch.save(&mut unused);
        }
        scratch.forget_sheets();
        bound_entities(viewer, view, &mut scratch.bound_ids);
        if let Some(workshop) = workshop {
            workshop.units.retain(|(id, _)| view.unit(*id).is_some());
        }
    }

    fn project_players(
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
                let prev_stash = previous.stash.take();
                let prev_offer = previous.neutral_offer.take();
                *previous = self.project_player(
                    viewer,
                    index,
                    seat,
                    neutral_seconds,
                    prev_stash,
                    prev_offer,
                    ability_slots,
                );
            } else {
                players.push(self.project_player(
                    viewer,
                    index,
                    seat,
                    neutral_seconds,
                    None,
                    None,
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
        neutral_offer: Option<NeutralOfferView>,
        ability_slots: &mut Vec<usize>,
    ) -> PlayerView {
        let mana_rate = self.mana_cost_rate_of(seat.unit);
        let own = viewer.is_none_or(|team| team == seat.team || self.seat_driven_from(team, seat));
        let net_worth = own.then(|| self.owned_net_worth(seat));
        let shown = self.project_sighting(viewer, seat, own);
        let stash = own.then(|| {
            let mut items = stash.unwrap_or_default();
            refill_items(
                &mut items,
                &seat.stash,
                mana_rate,
                &seat.item_clocks,
                self.tick,
            );
            self.price_sales(&seat.stash, &mut items);
            items
        });
        let neutral_offer = own
            .then(|| self.project_neutral_offer(index, neutral_seconds, neutral_offer))
            .flatten();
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
            level: shown.level,
            xp: if own { shown.xp } else { 0 },
            // A side is told its own gold, stash and what a fallen body
            // left, nobody else's.
            gold: own.then_some(seat.gold),
            reliable_gold: own.then_some(seat.reliable_gold()),
            abandoned: seat.abandoned,
            stash,
            kit: seat
                .unit
                .filter(|_| own && seat.dead())
                .map(|hero| self.kit_of(hero, seat, mana_rate, &seat.item_clocks, ability_slots)),
            kills: seat.kills,
            deaths: seat.deaths,
            assists: seat.assists,
            respawn_left: Ticks::new(seat.respawn_left),
            creep_score: own.then_some(dotaoss_proto::CreepScore {
                last_hits: seat.last_hits,
                denies: seat.denies,
            }),
            seen_at: shown.at.map(Tick::new),
            backpack: own.then(|| self.backpack_view(seat)).flatten(),
            bought_back_at: seat.buyback.last.map(Tick::new),
            buyback: own.then(|| self.buyback_view(seat)),
            upgrades: own.then(|| self.upgrades_chosen_by(seat)),
            scepter_active: own.then(|| seat.unit.is_some_and(|hero| self.has_scepter(hero))),
            current_net_worth: net_worth,
            courier_bag: seat
                .courier
                .filter(|courier| own && !self.alive(*courier))
                .and_then(|courier| self.inventory.get(courier))
                .map(|bag| {
                    let mut items = item_views(bag, mana_rate, &seat.item_clocks, self.tick);
                    self.price_sales(bag, &mut items);
                    items
                }),
            courier_respawn_left: (own && seat.courier_left > 0)
                .then_some(Ticks::new(seat.courier_left)),
            death_time: own.then(|| {
                Ticks::new(self.respawn_wait_of(seat.level, seat.buyback.respawn_penalty, false))
            }),
            neutral_offer,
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

    /// History follows item instances; the wire names their current slots
    /// compactly instead of adding bytes to every public item record.
    fn backpack_view(&self, seat: &Seat) -> Option<dotaoss_proto::BackpackView> {
        let bag = self.inventory.get(seat.unit?)?;
        let mut view = dotaoss_proto::BackpackView::default();
        for (slot, stack) in bag
            .slots
            .iter()
            .chain(&seat.stash.slots)
            .take(rules::TOWN_PORTAL_SLOT)
            .enumerate()
        {
            let Some(stack) = stack else { continue };
            if stack.backpack.used(seat.slot) {
                view.used |= 1 << slot;
            }
            if crate::game::in_backpack(slot) {
                view.grace_left[slot - rules::INVENTORY_SLOTS] =
                    stack.backpack.left(self.tick) as u8;
            }
        }
        Some(view)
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
                items
            }),
            town_portal: bag
                .and_then(|bag| bag.town_portal.flatten())
                .map(|stack| self.priced_item_view(&stack, mana_rate, clocks)),
            sellable_slots: (0..crate::game::BAG_SLOTS + seat.stash.slots.len())
                .chain(core::iter::once(rules::TOWN_PORTAL_SLOT))
                .filter(|at| self.sale_while_down(seat, *at).is_ok())
                .fold(0u32, |mask, at| mask | (1u32 << at)),
            reincarnating: seat.reincarnating_at.is_some(),
            neutral: self.project_neutral(hero),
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

    /// The forest as the viewer last saw it, or as it stands: which of the
    /// map's trees are down, and where the planted ones stand.
    fn project_forest(
        &self,
        viewer: Option<Team>,
        down: &mut Vec<u32>,
        planted: &mut Vec<dotaoss_proto::Vec2>,
    ) {
        down.clear();
        planted.clear();
        if let Some(team) = viewer {
            if let Some(known) = self.trees.known(team) {
                down.extend_from_slice(&known.down);
                planted.extend_from_slice(&known.planted);
            }
        } else {
            down.extend(self.trees.felled());
            planted.extend(self.trees.planted().iter().map(|tree| tree.at));
        }
    }

    /// Authorize the same public prefix in the recording and every live view.
    /// Ordinary zones prioritize allies, then disclosed timing, then public keys.
    fn project_ground_zones(
        &self,
        viewer: Option<Team>,
        views: &mut Vec<dotaoss_proto::GroundZoneView>,
    ) {
        views.clear();
        self.owned_effects
            .records
            .publish_ground(self, viewer, views);
        self.project_arena_zones(viewer, views);
        dotaoss_core::visibility::finalize_ground_zones(viewer, views);
    }

    /// What the shops of the viewer's side, or of every side, have left.
    fn project_stock(
        &self,
        viewer: Option<Team>,
    ) -> impl Iterator<Item = dotaoss_proto::StockView> {
        self.shop_stock
            .iter()
            .filter(move |held| viewer.is_none_or(|team| team == held.team))
            .map(|held| dotaoss_proto::StockView {
                team: held.team,
                item: held.item,
                left: held.left,
                max: dotaoss_core::item_def(held.item)
                    .and_then(|def| def.stock)
                    .map_or(0, |rule| rule.max),
                restock_left: Ticks::new(held.restock_left),
            })
    }

    /// Talents of allied seats and those the viewer's players order, including fallen heroes, or
    /// all seats in a full view.
    fn project_talents(&self, viewer: Option<Team>) -> impl Iterator<Item = TalentView> + '_ {
        self.seats.iter().filter_map(move |seat| {
            if viewer.is_some_and(|team| team != seat.team && !self.seat_driven_from(team, seat)) {
                return None;
            }
            let source = seat.unit?;
            let book = self.abilities.get(source)?;
            if !book.has_tree() {
                return None;
            }
            let learnable = (0..TalentSlot::COUNT)
                .filter_map(TalentSlot::new)
                .filter(|slot| self.can_learn_talent(source, *slot))
                .fold(Talents::default(), |acc, slot| {
                    acc.with(slot).unwrap_or(acc)
                });
            Some(TalentView {
                slot: seat.slot,
                learned: book.talents,
                attribute_bonus: book.attribute_bonus,
                may_learn: Some(learnable),
                may_learn_attribute_bonus: Some(self.can_learn_attribute_bonus(source)),
            })
        })
    }

    /// Whether a viewer is shown an entity. `None` sees everything.
    fn viewer_sees(&self, viewer: Option<Team>, entity: Entity) -> bool {
        viewer.is_none_or(|team| {
            (self.own_to(Some(team), entity)
                || !self
                    .def
                    .get(entity)
                    .is_some_and(|def| dotaoss_core::is_remnant(def.0)))
                && self.shows(team, entity)
        })
    }

    /// Whether an entity is of a viewer's own side, or of a seat the viewer's players order as
    /// their own (a cheat-created hero of the other side), which is told in full wherever it
    /// stands: a unit one drives is never lost to the fog.
    fn own_to(&self, viewer: Option<Team>, entity: Entity) -> bool {
        viewer.is_some_and(|team| {
            self.team.get(entity) == Some(&team) || self.driven_from(team, entity)
        })
    }

    pub(crate) fn snapshot_revealed(&self, entity: Entity) -> bool {
        self.reveal_at_tick
            .get(entity)
            .is_none_or(|&tick| self.tick >= tick)
    }

    /// Whether a viewer's units carry this entity.
    pub(super) fn carried(&self, viewer: Option<Team>, entity: Entity) -> bool {
        self.entities.contains(entity)
            && self.snapshot_revealed(entity)
            && (self.viewer_sees(viewer, entity) || self.own_to(viewer, entity))
            && self.kind.contains(entity)
            && (self.transform.contains(entity) || self.specialist_substituted(entity))
            && self.stats.contains(entity)
    }

    /// Whom one carried unit of a kind fights, as far as the viewer is told,
    /// or nothing when there is nothing to tell.
    fn project_aggro(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        kind: UnitKind,
    ) -> Option<AggroView> {
        if self.mischief_disguises(viewer, entity) {
            return None;
        }
        let held = self.target_of(entity);
        let swing = self.swing_of(entity);
        let lane = kind_def(kind)
            .lane_creep
            .then(|| self.lane_ai.get(entity))
            .flatten();
        let cooldown = self.orders.get(entity).map_or(0, |orders| orders.cooldown);
        let own = viewer.is_none() || self.own_to(viewer, entity);
        // A hero's wait is its own side's; a tower's is anyone's to see.
        let draw_wait = match kind {
            UnitKind::Hero if own => Some(Ticks::new(cooldown)),
            UnitKind::Hero => None,
            UnitKind::Tower => Some(Ticks::new(cooldown)),
            _ => Some(Ticks::ZERO),
        };
        let returning =
            kind_def(kind).neutral && self.neutral_ai.get(entity).is_some_and(|ai| ai.going_home);
        // A hold is on the target: of one the view does not carry, nothing
        // is told. The opposing side is told an enemy hero's target once the
        // hero has begun to swing at it, as Dota's `GetAttackTarget` names it
        // (a hero walking up to its target keeps that to itself), and no
        // enemy/neutral windup swing.
        let carried_target = held.filter(|on| self.carried(viewer, *on));
        let engaged = carried_target.is_some_and(|on| self.engaged_on(entity, on));
        let told = carried_target.filter(|_| own || kind != UnitKind::Hero || engaged);
        let target = told.map(wire_id);
        let held_for = target
            .map(|_| Ticks::new(lane.map_or(0, |ai| ai.keep_until.saturating_sub(self.tick))));
        let swing = own
            .then_some(swing)
            .flatten()
            .filter(|(on, _)| self.carried(viewer, *on))
            .map(|(on, strike_in)| SwingView {
                target: wire_id(on),
                strike_in: Ticks::new(strike_in),
            });
        let is_hero = kind == UnitKind::Hero;
        let aggressive = is_hero && self.provoked(entity);
        let chasing = is_hero && self.hunting_weak_hero(entity, carried_target);
        let quiet = target.is_none()
            && swing.is_none()
            && !aggressive
            && !chasing
            && draw_wait.is_none_or(|wait| wait == Ticks::ZERO)
            && !returning;
        (!quiet).then(|| AggroView {
            unit: wire_id(entity),
            target,
            swing,
            returning,
            held_for,
            draw_wait,
            engaged,
            aggressive,
            chasing,
        })
    }

    /// Whether the hero walks up to a visible enemy hero at a quarter of its health or less, to attack it (probed on the real
    /// client, Dota 7.42a: from an attack order or an acquired target alike, not from a move order, not for a creep or
    /// ward, and only while the prey is carried in the viewer's view and stays at or below a quarter health).
    fn hunting_weak_hero(&self, entity: Entity, carried_target: Option<Entity>) -> bool {
        carried_target.is_some_and(|prey| {
            self.is_hero(prey)
                && self.team.get(prey) != self.team.get(entity)
                && self
                    .health
                    .get(prey)
                    .zip(self.stats.get(prey))
                    .is_some_and(|(health, stats)| {
                        health.hp > Fixed::ZERO
                            && i64::from(health.hp.raw) * 4 <= i64::from(stats.max_hp.raw)
                    })
        }) && self.walking(entity)
    }

    /// Whether an enemy its side sees stands within the hero's attack range and
    /// [`rules::AGGRESSIVE_STANCE_MARGIN`] more, edge to edge (probed on the real client, Dota 7.42a: a hero, creep,
    /// ward or courier; never a neutral, a building, an invisible, an invulnerable or a dead one).
    fn provoked(&self, entity: Entity) -> bool {
        let (Some(at), Some(stats)) = (self.pos(entity), self.stats.get(entity)) else {
            return false;
        };
        let reach = stats.attack_range + rules::units(rules::AGGRESSIVE_STANCE_MARGIN);
        // Read off the bodies themselves, and sight as the view tells it: a view must not depend
        // on the spatial index or on what hostility cached, which a write between two settles leaves
        // behind.
        self.entities.iter().any(|other| {
            self.team.get(other) != Some(&Team::Neutral)
                && self
                    .kind
                    .get(other)
                    .is_some_and(|kind| !kind_def(*kind).structure)
                && self.pos(other).is_some_and(|there| {
                    there.within(
                        at,
                        Fixed {
                            raw: reach.raw.saturating_add(self.area_bound(other).raw),
                        },
                    )
                })
                && self.hostile_unseen(entity, other)
                && self
                    .team
                    .get(entity)
                    .is_some_and(|&side| self.shows(side, other))
        })
    }

    /// Whether a unit set on `held` has begun to swing at it and keeps to it: during a swing at it, and between two
    /// swings while it stands in reach. A unit that walks up to its target, or whose last swing was at another, has not
    /// (Dota 7.42a names an attack target from the frame the swing starts, never during the walk).
    fn engaged_on(&self, entity: Entity, held: Entity) -> bool {
        let Some(action) = self.action.get(entity) else {
            return false;
        };
        match action.state {
            ActionState::Attack { target, .. } => target == held,
            ActionState::Ready => action.attack_cooldown > 0 && self.in_reach(entity, held),
            ActionState::CastAbility { .. } | ActionState::UseItem { .. } => false,
        }
    }

    /// The swing an entity has in its windup: whom at, and in how many ticks
    /// it strikes at the current attack speed.
    fn swing_of(&self, entity: Entity) -> Option<(Entity, u32)> {
        let ActionState::Attack {
            target,
            phase: ActionPhase::Before { progress },
        } = self.action.get(entity)?.state
        else {
            return None;
        };
        let stats = self.stats.get(entity)?;
        Some((
            target,
            phase_ticks_left(
                self.vendetta_attack_point(entity, stats.attack_point),
                progress,
                stats.attack_speed,
            ),
        ))
    }

    /// One missile, hook, mark, line of a requiem or Blood Grenade, or
    /// nothing when the entity is none of them. Who let it go and whom it
    /// homes on are told while the viewer's units carry them; how an attack's
    /// missile looks is told with the missile.
    fn project_projectile(&self, viewer: Option<Team>, entity: Entity) -> Option<ProjectileView> {
        let (inflictor, source, target, model, disjointable) =
            self.projectile_facts(viewer, entity)?;
        let at = self.transform.get(entity)?;
        let told =
            |unit: Option<Entity>| unit.filter(|unit| self.carried(viewer, *unit)).map(wire_id);
        // Told with the target hidden too: a script reads a missile aimed at an unseen unit as a homing one.
        let homing = target.is_some();
        Some(ProjectileView {
            id: wire_id(entity),
            pos: at.pos,
            facing: at.facing,
            team: self.team.get(entity).copied().unwrap_or(Team::Neutral),
            source: told(source),
            target: told(target),
            inflictor,
            seen_by: viewer.is_none().then(|| dotaoss_proto::SeenBy {
                radiant: self.projectile_facts(Some(Team::Radiant), entity).is_some(),
                dire: self.projectile_facts(Some(Team::Dire), entity).is_some(),
            }),
            model,
            disjointable,
            homing,
        })
    }

    fn projectile_facts(&self, viewer: Option<Team>, entity: Entity) -> Option<ProjectileFacts> {
        if !self.viewer_sees(viewer, entity) && !self.own_to(viewer, entity) {
            return None;
        }
        let ability = |id| Some(Inflictor::Ability(id));
        let facts = if let Some(missile) = self.projectile.get(entity) {
            (
                if missile.striker.is_some() {
                    None
                } else {
                    missile.inflictor
                },
                missile.source,
                Some(missile.target),
                missile.model,
                missile.striker.is_some(),
            )
        } else if let Some(flight) = self.linear_flight.get(entity) {
            (
                ability(flight.ability),
                Some(flight.owner),
                None,
                None,
                false,
            )
        } else if let Some(mark) = self.mark.get(entity) {
            // Chain links have a fixed fractional spacing that would disclose the chain's
            // hidden endpoints. Opponents receive only the visible spans.
            if mark.ability == AbilityId::MEAT_HOOK
                && viewer.is_some_and(|viewer| self.team.get(mark.owner) != Some(&viewer))
            {
                return None;
            }
            (ability(mark.ability), Some(mark.owner), None, None, false)
        } else if let Some(line) = self.requiem_line.get(entity) {
            (
                ability(AbilityId::REQUIEM),
                Some(line.owner),
                None,
                None,
                false,
            )
        } else if let Some(hook) = self.hook.get(entity) {
            (
                ability(AbilityId::MEAT_HOOK),
                Some(hook.owner),
                None,
                None,
                false,
            )
        } else if let Some(wave) = self.ground_wave.get(entity) {
            if self.tick < wave.launch_at {
                return None;
            }
            (
                ability(wave.payload.ability()),
                Some(wave.owner),
                None,
                None,
                false,
            )
        } else if let Some(proj) = self.tracking.get(entity) {
            if proj.payload.hides_fogged_target()
                && viewer.is_some_and(|side| !self.carried(Some(side), proj.target))
            {
                return None;
            }
            let target = proj.payload.targets_unit().then_some(proj.target);
            (
                Some(proj.payload.inflictor()),
                Some(proj.owner),
                target,
                None,
                proj.disjointable,
            )
        } else {
            let grenade = self.grenade.get(entity)?;
            let item = Some(Inflictor::Item(grenade.item));
            (item, Some(grenade.owner), None, None, false)
        };
        Some(facts)
    }

    fn project_tether(
        &self,
        entity: Entity,
        hook: &crate::game::Hook,
        at: dotaoss_proto::Vec2,
        viewer: Team,
    ) -> Option<TetherView> {
        let home = self.pos(hook.owner)?;
        let own = self.own_to(Some(viewer), entity);
        let source = self.carried(Some(viewer), hook.owner);
        let sees_head = own || self.shows(viewer, entity);
        let head = sees_head.then(|| TetherHead {
            cast_direction: dotaoss_core::facing_towards(hook.from, hook.aim),
            speed: hook.speed,
            returning: hook.returning,
            caught: hook
                .caught
                .filter(|unit| self.alive(*unit) && self.carried(Some(viewer), *unit))
                .map(wire_id),
            // An opponent may use the origin for the visible hand pose while the
            // thrower is still standing there. This repeats a currently visible position.
            origin: (own || (source && home == hook.from)).then_some(hook.from),
        });
        let spans = if own {
            vec![TetherSpan {
                start: home,
                end: at,
                reaches_source: source,
                reaches_head: true,
            }]
        } else {
            visible_tether_spans(home, at, source, sees_head, |point| {
                self.sight_reaches_point(viewer, point)
            })
        };
        if head.is_none() && spans.is_empty() && !source {
            return None;
        }
        Some(TetherView {
            id: wire_id(entity),
            inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
            viewer,
            source: source.then(|| wire_id(hook.owner)),
            head,
            spans,
        })
    }

    /// Which sides' views hold an entity: told in the view of everything
    /// alone, from the very rule a side's view is made by. `own_shown` for
    /// what a side's view holds of its own whether it sees it or not.
    fn seen_by_sides(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        own_shown: bool,
    ) -> Option<dotaoss_proto::SeenBy> {
        if viewer.is_some() {
            return None;
        }
        let held = |team| {
            self.viewer_sees(Some(team), entity) || (own_shown && self.own_to(Some(team), entity))
        };
        Some(dotaoss_proto::SeenBy {
            radiant: held(Team::Radiant),
            dire: held(Team::Dire),
        })
    }

    /// One item on the ground, or nothing when the entity is not one.
    fn project_loot(
        &self,
        viewer: Option<Team>,
        entity: Entity,
    ) -> Option<dotaoss_proto::LootView> {
        let crate::game::Loot(stack, _) = self.loot.get(entity)?;
        let at = self.transform.get(entity)?;
        let def = dotaoss_core::item_def(stack.id);
        Some(dotaoss_proto::LootView {
            level: stack.level,
            id: wire_id(entity),
            pos: at.pos,
            item: stack.id,
            charges: def
                .filter(|def| def.charges > 0 || def.cast_charges > 0 || def.death_charge.is_some())
                .map(|_| stack.active_charges()),
            seen_by: self.seen_by_sides(viewer, entity, false),
        })
    }

    /// One rune on the ground, or nothing when the entity is not one.
    fn project_rune(
        &self,
        viewer: Option<Team>,
        entity: Entity,
    ) -> Option<dotaoss_proto::RuneView> {
        let crate::game::Rune {
            kind, gold, spot, ..
        } = *self.rune.get(entity)?;
        let at = self.transform.get(entity)?;
        Some(dotaoss_proto::RuneView {
            id: wire_id(entity),
            pos: at.pos,
            kind,
            gold: (kind == dotaoss_proto::RuneKind::Bounty).then_some(gold),
            seen_by: self.seen_by_sides(viewer, entity, false),
            expires_at: self
                .map
                .rune_spots
                .get(usize::from(spot))
                .and_then(|spot| {
                    dotaoss_core::rune_expires_at(
                        spot.kind,
                        self.clock(),
                        self.schedule(),
                        self.rules.opening_runes,
                    )
                })
                .map(Tick::new),
        })
    }

    /// The hero an entity shows as: the one it is an illusion of, or
    /// itself.
    pub fn shows_as(&self, entity: Entity) -> Entity {
        if self.modifiers.get(entity).is_some_and(|modifiers| {
            modifiers.active().any(|held| {
                dotaoss_core::disclosure::public_illusion_effect(held.effect_id(), held.inflictor)
            })
        }) {
            return entity;
        }
        self.illusion
            .get(entity)
            .map_or(entity, |illusion| illusion.of)
    }

    /// One unit as a viewer is told of it: its queue to its own side alone,
    /// and an illusion to the other side as its hero (see the contract).
    fn told_unit(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        previous: Option<&mut UnitView>,
        scratch: &mut ProjectScratch,
        observe_castability: bool,
    ) -> Option<(UnitView, WorkshopCastability)> {
        let (mut unit, mut castability) =
            self.project_unit(viewer, entity, previous, scratch, observe_castability)?;
        if let Some(team) = viewer {
            unit.vision_grant = unit.vision_grant.filter(|(side, _)| *side == team);
        }
        if viewer.is_none() || self.own_to(viewer, entity) {
            return Some((unit, castability));
        }
        if self.infest_controls_host(entity) {
            unit.owner = None;
        }
        // The sheet first, so that nothing it copies from the hero escapes
        // what is kept from the other side below. Only a hero the viewer
        // sees lends its sheet: one in the fog would tell, through its
        // illusion, what it learns, spends and buys there; the illusion
        // shows its own sheet, copied from the hero when it was made.
        let shown = self.shows_as(entity);
        if shown != entity
            && let Some(team) = viewer
        {
            if let Some(sheet) = self.sheet_of(team, shown, scratch, observe_castability) {
                // An illusion of a hero of another side (Disruption of a foe) hides nothing from
                // the hero's own side: it keeps the seat that commands it, not the hero's.
                let commander = unit.owner;
                let cross_side = self.team.get(shown) != self.team.get(entity);
                unit.action_phase = self.worn_attack_phase(entity, shown, unit.action_phase);
                let mut hero = sheet.body.clone();
                hero.abilities = core::mem::take(&mut unit.abilities);
                hero.abilities.clone_from(&sheet.abilities);
                hero.items = core::mem::take(&mut unit.items);
                hero.items.clone_from(&sheet.items);
                let hero_activity = sheet.body.activity;
                dotaoss_core::disclosure::wear_sheet(&mut unit, hero);
                castability = sheet.castability;
                unit.activity = dotaoss_core::disclosure::wear_disguise_activity(
                    hero_activity,
                    unit.move_speed,
                    self.def.get(shown).map_or(0, |d| d.0.move_speed),
                    self.stats
                        .get(shown)
                        .map_or(Fixed::ZERO, |stats| stats.attack_speed),
                    unit.action_phase.map(|phase| phase.phase),
                );
                if cross_side {
                    unit.owner = commander;
                }
            } else if self.team.get(shown) == self.team.get(entity) {
                // Keep the illusion's spawn sheet while the mimicked hero is fogged, but mask
                // `owner` to the mimicked teammate's slot so cross-seat illusions (e.g. Shadow
                // Demon Disruption of an ally) do not unmask their caster's slot.
                unit.owner = self.owner.get(shown).copied();
            }
        }
        if let Some(team) = viewer
            && dotaoss_core::disclosure::has_sighted_state(&unit)
            && !self.can_see_point(team, unit.pos)
        {
            dotaoss_core::disclosure::redact_fogged_objective(&mut unit, team);
        }
        unit.vision_grant = unit.vision_grant.filter(|(side, _)| Some(*side) == viewer);
        keep_to_its_side(&mut unit);
        Some((unit, castability))
    }

    /// The sheet a hero lends its illusions in one side's view, projected once for every
    /// illusion of it in the view: none while the side does not see the hero, or sees it
    /// disguised by Mischief.
    fn sheet_of<'a>(
        &self,
        viewer: Team,
        hero: Entity,
        scratch: &'a mut ProjectScratch,
        observe_castability: bool,
    ) -> Option<&'a Sheet> {
        let at = match scratch.sheets.iter().position(|(of, _)| *of == hero) {
            Some(at) => at,
            None => {
                let sheet = (self.shows(viewer, hero)
                    && !self.mischief_disguises(Some(viewer), hero))
                .then(|| self.project_unit(Some(viewer), hero, None, scratch, observe_castability))
                .flatten()
                .map(|(mut body, castability)| {
                    let abilities = core::mem::take(&mut body.abilities);
                    let items = core::mem::take(&mut body.items);
                    scratch.save(&mut body);
                    Sheet {
                        body,
                        abilities,
                        items,
                        castability,
                    }
                });
                scratch.sheets.push((hero, sheet));
                scratch.sheets.len() - 1
            }
        };
        scratch.sheets[at].1.as_ref()
    }

    /// Keep an illusion's displayed attack progress consistent with its worn stats,
    /// without copying anything about the real hero's current action.
    fn worn_attack_phase(
        &self,
        body: Entity,
        hero: Entity,
        phase: Option<dotaoss_proto::ActionPhaseView>,
    ) -> Option<dotaoss_proto::ActionPhaseView> {
        let actual = self.stats.get(body)?;
        let shown = self.stats.get(hero)?;
        dotaoss_core::disclosure::worn_attack_phase(
            phase,
            actual.attack_speed,
            actual.attack_point,
            shown.attack_speed,
            shown.attack_point,
            shown.attack_backswing,
        )
    }

    pub(crate) fn creep_tier_shown(&self, entity: Entity) -> Option<CreepTier> {
        if !kind_def(*self.kind.get(entity)?).lane_creep {
            return None;
        }
        let tier = self
            .creep_tier
            .get(entity)
            .copied()
            .unwrap_or(CreepTier::Normal);
        if let Some(def) = self.def.get(entity) {
            assert_eq!(
                tier,
                def.0.tier.unwrap_or(CreepTier::Normal),
                "creep spawn identity agrees with its definition"
            );
        }
        Some(tier)
    }

    /// What a unit's cooldowns and mana costs come to, when they are not the table's own, told to
    /// its own side and to a view of the whole map. Another side is not told: what shortens them
    /// can be a setup (a cheat's modifier) that is no business of the enemy's.
    fn cast_rates_shown(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        stats: &Stats,
    ) -> Option<(i32, i32)> {
        let own = viewer.is_none() || self.own_to(viewer, entity);
        (own && (stats.cooldown_rate_bp != rules::NOMINAL_BP
            || stats.mana_cost_rate_bp != rules::NOMINAL_BP))
            .then_some((stats.cooldown_rate_bp, stats.mana_cost_rate_bp))
    }

    /// One unit, or nothing when the entity is not one.
    fn project_unit(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        previous: Option<&mut UnitView>,
        scratch: &mut ProjectScratch,
        observe_castability: bool,
    ) -> Option<(UnitView, WorkshopCastability)> {
        if self.loot.get(entity).is_some() {
            return None;
        }
        let stats = self.stats.get(entity)?;
        let world_transform = self.transform.get(entity);
        let transform = world_transform
            .copied()
            .or_else(|| self.substitute_sheet_transform(entity))?;
        let kind = *self.kind.get(entity)?;
        if self.mischief_disguises(viewer, entity) {
            let team = self.team.get(entity).copied().unwrap_or(Team::Neutral);
            return Some((
                dotaoss_core::visibility::mischief_disguise(
                    wire_id(entity),
                    transform.pos,
                    transform.facing,
                    team,
                ),
                WorkshopCastability::default(),
            ));
        }
        let mut buffers = previous.map_or_else(
            || scratch.units.pop().unwrap_or_default(),
            UnitBuffers::take,
        );
        let deny_buf = core::mem::take(&mut buffers.deny_issuers);
        let mut view = self.project_body(entity, stats, &transform, kind);
        buffers.put_into(&mut view);
        if viewer.is_none_or(|side| side == view.team) {
            view.control_host = self
                .control_host_of(entity)
                .filter(|&host| self.carried(viewer, host))
                .map(wire_id);
        }
        view.summoned_by = self.summoned_by.get(entity).copied();
        let def = self.def.get(entity);
        // A body of the Demo team still wears the model of the side it was made on.
        let model_side = self.model_team.get(entity).copied().unwrap_or(view.team);
        view.template = def.and_then(|def| def.template(self.map, model_side, transform.pos));
        view.vision_radius = Some(world_transform.map_or(Fixed::ZERO, |_| {
            dotaoss_core::pit_vision(
                stats.vision,
                stats.pit_blind,
                transform.pos,
                self.map.boss_zones,
            )
        }));
        if world_transform.is_none() {
            view.true_sight_radius = Some(Fixed::ZERO);
        }
        view.owner = self
            .owner
            .get(entity)
            .copied()
            .filter(|_| !self.is_reflection(entity));
        if def.is_some_and(|def| def.0.hit_count.is_some()) {
            view.hit_health = Some(
                self.health
                    .get(entity)
                    .map_or(Fixed::ZERO, |health| health.hp.max(Fixed::ZERO)),
            );
        }
        let own_side = viewer.is_none() || self.own_to(viewer, entity);
        view.controllable_by = own_side
            .then(|| {
                if world_transform.is_none() {
                    Some(0)
                } else {
                    self.project_control_mask(entity, &view, viewer)
                }
            })
            .flatten();
        let castability = self.project_equipment(
            entity,
            own_side,
            &mut view,
            &mut scratch.ability_slots,
            observe_castability,
        );
        view.seen_by = self.seen_by_sides(viewer, entity, true);
        view.model_team_override = self.model_team.get(entity).copied();
        let private_stun = self.modifiers.get(entity).and_then(|modifiers| {
            modifiers
                .active()
                .find(|held| dotaoss_core::disclosure::wearer_only_stun(held.effect_id()))
        });
        let states = self.unit_states(entity);
        let wearer_only = private_stun.is_some()
            && states.contains(dotaoss_core::State::STUNNED)
            && !self
                .public_unit_states(entity)
                .contains(dotaoss_core::State::STUNNED);
        let shown = if wearer_only {
            states.without(dotaoss_core::State::STUNNED)
        } else {
            states
        };
        let mut statuses = self.statuses_of(entity, stats, shown);
        if kind_def(kind).lane_creep
            && self.infest_host_original_team(entity) == Some(view.team.enemy())
        {
            statuses |= StatusFlags::OPPOSITE_CREEP_MODEL;
        }
        view.statuses.bits =
            dotaoss_core::disclosure::wearer_statuses(statuses, own_side, wearer_only);
        view.cast_rates = self.cast_rates_shown(viewer, entity, stats);
        self.effects_on(viewer, entity, &mut view.effects, &mut view.barriers);
        view.is_illusion = dotaoss_core::disclosure::shown_illusion(&view.effects);
        if !own_side && self.wears_illusion(entity) {
            dotaoss_core::disclosure::redact_illusion_timer(&mut view.effects);
        }
        // The fogless recording carries the cause only when redacting the stun
        // would not remove a separate, visible disable.
        if viewer.is_none()
            && wearer_only
            && let Some(held) = private_stun
        {
            view.effects.push(self.project_effect(
                viewer,
                held,
                held.effect_id(),
                self.is_debuff_immune(entity),
            ));
        }
        self.project_activity(entity, own_side, &mut view);
        view.objective_ready = self.project_objective_ready(entity);
        view.deny = self.project_deny_eligibility(entity, own_side, deny_buf, scratch);
        Some((view, castability))
    }

    fn project_objective_ready(&self, entity: Entity) -> Option<dotaoss_proto::ObjectiveReadiness> {
        let kind = *self.kind.get(entity)?;
        match kind {
            UnitKind::Shrine => {
                let ready = self.wears(entity, ModifierKind::ShrineReady);
                Some(dotaoss_proto::ObjectiveReadiness {
                    radiant: ready,
                    dire: ready,
                })
            }
            UnitKind::Outpost => {
                let open = self.clock()
                    >= self.schedule().horn + dotaoss_core::OBJECTIVES_OPEN_AFTER_HORN
                    && self.outpost.get(entity).is_some()
                    && !self.wears(entity, ModifierKind::CaptureGuard);
                let owner = self.team.get(entity).copied();
                let capturing = self.capture.get(entity).map(|held| held.team);
                let ready_for = |side: Team| {
                    open && owner != Some(side) && capturing.is_none_or(|held| held == side)
                };
                Some(dotaoss_proto::ObjectiveReadiness {
                    radiant: ready_for(Team::Radiant),
                    dire: ready_for(Team::Dire),
                })
            }
            UnitKind::Watcher => {
                let open = self.clock()
                    >= self.schedule().horn + dotaoss_core::OBJECTIVES_OPEN_AFTER_HORN
                    && !self.wears(entity, ModifierKind::LampOff);
                let lit = self.lit_for(entity);
                Some(dotaoss_proto::ObjectiveReadiness {
                    radiant: open && lit != Some(Team::Radiant),
                    dire: open && lit != Some(Team::Dire),
                })
            }
            UnitKind::TwinGate => {
                if let Some(pair) = self.fiends_gate_at(entity) {
                    let ready = self.alive(pair.endpoints[0]) && self.alive(pair.endpoints[1]);
                    Some(dotaoss_proto::ObjectiveReadiness {
                        radiant: ready && pair.team == Team::Radiant,
                        dire: ready && pair.team == Team::Dire,
                    })
                } else {
                    let ready = self
                        .gate
                        .get(entity)
                        .is_some_and(|gate| self.alive(gate.partner));
                    Some(dotaoss_proto::ObjectiveReadiness {
                        radiant: ready,
                        dire: ready,
                    })
                }
            }
            _ => None,
        }
    }

    /// Precomputes per-team deny-issuer candidate lists and fast-path flags once per
    /// `project_entities` pass so [`Self::project_deny_eligibility`] avoids scanning all
    /// entities on every lane creep and structure.
    fn prepare_deny_scan(&self, viewer: Option<Team>, scan: &mut DenyScan) {
        scan.clear();
        let track_radiant = viewer.is_none_or(|v| v == Team::Radiant);
        let track_dire = viewer.is_none_or(|v| v == Team::Dire);
        if !track_radiant && !track_dire {
            return;
        }
        let check_little_friends = !self.enchantress.little_friends.is_empty();
        for entity in self.entities.iter() {
            if !self.alive(entity) {
                continue;
            }
            let Some(&team) = self.team.get(entity) else {
                continue;
            };
            let side = match team {
                Team::Radiant if track_radiant => 0,
                Team::Dire if track_dire => 1,
                _ => continue,
            };
            if self.blocked_from_attacking_structures(entity) {
                scan.structure_restricted[side].push(entity);
            }
            if self.snapshot_revealed(entity)
                && self.kind.get(entity) != Some(&UnitKind::Courier)
                && (self.owner.get(entity).is_some()
                    || (self.cheats && self.demo_shared.contains(entity)))
            {
                scan.issuers[side].push(entity);
                if !scan.has_special_creep_denier[side]
                    && (self.feast_creep_deny_percent(entity).is_some()
                        || (check_little_friends && self.little_friend(entity).is_some()))
                {
                    scan.has_special_creep_denier[side] = true;
                }
            }
        }
    }

    fn project_deny_eligibility(
        &self,
        entity: Entity,
        own_side: bool,
        mut issuers: Vec<dotaoss_proto::EntityId>,
        scratch: &mut ProjectScratch,
    ) -> Option<dotaoss_proto::DenyEligibility> {
        let verdict = self.compute_deny_eligibility(entity, own_side, &mut issuers, scratch);
        if !matches!(verdict, Some(dotaoss_proto::DenyEligibility::Only(_)))
            && issuers.capacity() > 0
            && scratch.spare_deny_issuers.len() < dotaoss_proto::limits::MAX_VIEW_UNITS
            && recyclable_buffer(&issuers, dotaoss_proto::limits::MAX_DENY_ISSUERS)
        {
            scratch.spare_deny_issuers.push(issuers);
        }
        verdict
    }

    fn compute_deny_eligibility(
        &self,
        entity: Entity,
        own_side: bool,
        issuers: &mut Vec<dotaoss_proto::EntityId>,
        scratch: &mut ProjectScratch,
    ) -> Option<dotaoss_proto::DenyEligibility> {
        if !own_side || !self.alive(entity) {
            return None;
        }
        let side = match *self.team.get(entity)? {
            Team::Radiant => 0,
            Team::Dire => 1,
            _ => return None,
        };
        if self.is_escape_boxed(entity)
            || self.is_untargetable(entity)
            || self
                .stats
                .get(entity)
                .is_some_and(|s| s.out_of_world || s.invulnerable)
        {
            return None;
        }
        let kind = *self.kind.get(entity)?;
        let base_deniable = self.deniable(entity);
        let attack_immune = self.attack_immune(entity);
        let structure = self.structure(entity);
        if base_deniable
            && !attack_immune
            && !(structure
                && scratch.deny_scan.structure_restricted[side]
                    .iter()
                    .any(|&ally| ally != entity))
        {
            return Some(dotaoss_proto::DenyEligibility::AnyAlly);
        }
        let special_base = base_deniable && (attack_immune || structure);
        let lane_creep_special =
            kind_def(kind).lane_creep && scratch.deny_scan.has_special_creep_denier[side];
        if !(special_base || lane_creep_special || self.is_power_cog(entity)) {
            return None;
        }
        if issuers.capacity() == 0
            && let Some(spare) = scratch.spare_deny_issuers.pop()
        {
            *issuers = spare;
        }
        issuers.clear();
        for &issuer in &scratch.deny_scan.issuers[side] {
            if issuer != entity && self.may_attack_on_order(issuer, entity) {
                issuers.push(wire_id(issuer));
            }
        }
        if issuers.is_empty() {
            return None;
        }
        issuers.sort_unstable();
        issuers.truncate(dotaoss_proto::limits::MAX_DENY_ISSUERS);
        Some(dotaoss_proto::DenyEligibility::Only(core::mem::take(
            issuers,
        )))
    }

    fn project_activity(&self, entity: Entity, own_side: bool, view: &mut UnitView) {
        view.cast = self.cast_of(entity);
        view.forced = self.forced_view(entity);
        view.channel = self.channel_view(entity);
        view.action_phase = self.action_phase_view(entity);
        if let Some(stats) = self.stats.get(entity) {
            let base_move_speed = self.def.get(entity).map_or(0, |d| d.0.move_speed);
            let min_as = Fixed::from_int(rules::MIN_ATTACK_SPEED);
            let max_as = Fixed::from_int(rules::MAX_ATTACK_SPEED);
            view.activity = dotaoss_core::derive_activity(dotaoss_core::ActivityFacts {
                move_speed: view.move_speed,
                base_move_speed,
                hasted: stats.hasted,
                flies: stats.flies,
                move_speed_modifiers: dotaoss_core::move_speed_activity_modifiers(
                    view.hero, view.kind,
                ),
                action_phase: view.action_phase.map(|p| p.phase),
                attack_speed: stats.attack_speed.clamp(min_as, max_as),
                cast_speed_pct: stats.cast_speed_pct,
                cast_time_reduction_pct: stats.cast_time_reduction_pct,
            });
        }
        view.active_item = self
            .action
            .get(entity)
            .and_then(|action| match action.state {
                ActionState::UseItem {
                    slot,
                    phase: ActionPhase::Before { .. } | ActionPhase::During { .. },
                    ..
                } => Some(slot),
                _ => None,
            });
        view.gathering = self.zone.get(entity).and_then(|zone| {
            Some(dotaoss_proto::GatheringView {
                side: zone.side?,
                progress: Ticks::new(zone.progress),
                ticks: Ticks::new(zone.ticks),
            })
        });
        view.queue.clear();
        if own_side && let Some(queue) = self.queue.get(entity) {
            view.queue.extend(queue.iter().filter_map(|queued| {
                self.map_resolved_ability_order(entity, queued.order, false)
                    .and_then(crate::game::ResolvedOrder::try_into_hud)
            }));
        }
    }

    fn project_body(
        &self,
        entity: Entity,
        stats: &Stats,
        transform: &crate::game::Transform,
        kind: UnitKind,
    ) -> UnitView {
        let hp = self
            .health
            .get(entity)
            .map_or(Fixed::ZERO, |health| health.hp);
        let mana = self.mana.get(entity).map_or(Fixed::ZERO, |mana| mana.mana);
        let hull = self.hull.get(entity);
        let attack_point = self.vendetta_attack_point(entity, stats.attack_point);
        UnitView {
            id: wire_id(entity),
            kind: self.project_unit_kind(entity, kind),
            team: self.team.get(entity).copied().unwrap_or(Team::Neutral),
            pos: transform.pos,
            facing: transform.facing,
            hp: shown(hp),
            max_hp: stats.max_hp.to_int(),
            mana: shown(mana),
            max_mana: stats.max_mana.to_int(),
            move_speed: self.channel_move_speed(entity, stats.move_speed),
            attack_damage: stats.damage + stats.damage_spread / 2,
            attack_damage_min: stats.damage,
            attack_damage_max: stats.damage + stats.damage_spread,
            hp_regen: per_second_view(stats.hp_regen) - self.unholy_strength_drain(entity),
            mana_regen: per_second_view(stats.mana_regen),
            attack_range: stats.attack_range,
            attack_time: GameSpan::from_millis(dotaoss_core::attack_duration(
                stats.attack_time,
                stats.attack_speed,
            )),
            attack_point: GameSpan::from_millis(dotaoss_core::attack_duration(
                attack_point,
                stats.attack_speed,
            )),
            attack_speed: stats.attack_speed.to_int(),
            attack_speed_fraction: (stats.attack_speed.raw & 0xffff) as u16,
            ability_layout_epoch: 0,
            active_item: None,
            armor: stats.armor,
            magic_resist: Fixed::from_ratio(stats.magic_resist_bp, rules::NOMINAL_BP),
            status_resist: Fixed::from_ratio(stats.status_resist_bp, rules::NOMINAL_BP),
            evasion: stats.evasion.fraction(),
            hit_health: None,
            collision: hull.map_or(Fixed::ZERO, |h| h.collision),
            bound: hull.map_or(Fixed::ZERO, |h| h.bound),
            vision_radius: Some(Fixed::ZERO),
            vision_grant: stats.vision_grant,
            true_sight_radius: Some(stats.true_sight),
            statuses: StatusFlags::default(),
            attributes: stats.attributes,
            primary: stats.primary,
            hero: self.hero.get(entity).copied(),
            owner: None,
            level: 0,
            lit_for: self.lit_for(entity),
            creep_tier: self.creep_tier_shown(entity),
            neutral_creep: self.neutral.get(entity).map(|kind| kind.id()),
            seen_by: None,
            cast_rates: None,
            gathering: None,
            forced: None,
            channel: None,
            action_phase: None,
            cast: None,
            town_portal: None,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            queue: Vec::new(),
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            barriers: Vec::new(),
            activity: dotaoss_proto::ActivityView::default(),
            objective_ready: None,
            deny: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
            hidden_abilities: Vec::new(),
        }
    }

    fn unholy_strength_drain(&self, entity: Entity) -> Fixed {
        self.modifiers
            .get(entity)
            .into_iter()
            .flat_map(|modifiers| modifiers.active())
            .find_map(|held| match held.kind {
                dotaoss_core::ModifierKind::UnholyStrength { item, .. } => {
                    dotaoss_core::item_def(item).map(|def| {
                        Fixed::from_int(def.value_int("unholy_health_drain_per_second").max(0))
                    })
                }
                _ => None,
            })
            .unwrap_or(Fixed::ZERO)
    }

    pub(crate) fn project_unit_kind(&self, entity: Entity, kind: UnitKind) -> UnitKind {
        let Some(definition) = self.def.get(entity).map(|held| held.0) else {
            return kind;
        };
        match kind {
            UnitKind::Ward if *definition == dotaoss_core::SENTRY_WARD => UnitKind::WardSentry,
            UnitKind::Ward if *definition != dotaoss_core::OBSERVER_WARD => UnitKind::WardCombat,
            UnitKind::CreepNeutral if self.neutral.get(entity).is_none() => {
                use dotaoss_core::heroes::{brewmaster, lone_druid, visage, warlock};
                if *definition == lone_druid::SPIRIT_BEAR_UNIT
                    || visage::VISAGE_FAMILIAR_UNITS.contains(definition)
                    || brewmaster::BREWLING_UNITS
                        .iter()
                        .any(|units| units.contains(definition))
                    || warlock::WARLOCK_GOLEM_UNITS.contains(definition)
                    || warlock::WARLOCK_GOLEM_SCEPTER_UNITS.contains(definition)
                {
                    UnitKind::CreepHero
                } else {
                    UnitKind::Summon
                }
            }
            _ => kind,
        }
    }

    /// Which seats drive a unit, as far as the viewer is told: those of the unit's side, and those
    /// of the viewer's own when the unit is one they drive from the other side.
    fn project_control_mask(
        &self,
        entity: Entity,
        view: &UnitView,
        viewer: Option<Team>,
    ) -> Option<u16> {
        if self.cheats && self.demo_shared.contains(entity) {
            return Some(
                self.seats
                    .iter()
                    .filter(|seat| !seat.created && !seat.abandoned)
                    .fold(0, |mask, seat| mask | (1u16 << seat.slot.index())),
            );
        }
        let owner = view.owner?;
        let owner_seat = self.seat(owner)?;
        if !owner_seat.abandoned && !self.shared_by_cheat(owner_seat) {
            return None;
        }
        let mask = self
            .seats
            .iter()
            .filter(|seat| {
                (seat.team == view.team || viewer == Some(seat.team))
                    && self.controlled_seat(seat.slot, wire_id(entity)).is_some()
            })
            .fold(0u16, |mask, seat| mask | (1u16 << seat.slot.index()));
        let mask = if owner_seat.abandoned {
            mask
        } else {
            mask | (1u16 << owner.index())
        };
        (mask != 1u16 << owner.index()).then_some(mask)
    }

    fn project_neutral(&self, entity: Entity) -> Option<dotaoss_proto::NeutralEquipmentView> {
        let slot = self.inventory.get(entity)?.neutral?;
        Some(dotaoss_proto::NeutralEquipmentView {
            artifact: slot.artifact.id,
            enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
                item: slot.enchantment.id,
                level: slot.enchantment.level,
            }),
            cooldown_left: if self.foraged_item_ready(entity) {
                Ticks::ZERO
            } else {
                Ticks::new(slot.artifact.cooldown)
            },
            mana_cost: Some(self.item_mana_cost(entity, slot.artifact.id)),
            active: slot.artifact.active,
        })
    }

    fn project_equipment(
        &self,
        entity: Entity,
        own_side: bool,
        view: &mut UnitView,
        slots: &mut Vec<usize>,
        observe_castability: bool,
    ) -> WorkshopCastability {
        view.level = self.level.get(entity).map_or(0, |held| held.0);
        let clocks = self.item_clocks_of(entity);
        let mana_rate = if own_side {
            self.mana_cost_rate_of(Some(entity))
        } else {
            rules::NOMINAL_BP
        };
        let upgrades = if own_side && self.upgrade_holder(entity).is_some() {
            self.effective_upgrades_of(entity)
        } else {
            dotaoss_proto::HeroUpgrades::default()
        };
        let observe_castability = observe_castability && view.hp > 0;
        // Most units hold no ability, and nothing is to be worked out for them.
        let mode = if own_side && self.abilities.get(entity).is_some() {
            AbilityProjectionMode::Own(self.ability_holder(entity, view.level, upgrades))
        } else {
            AbilityProjectionMode::Enemy
        };
        let abilities = self.ability_views(
            entity,
            mode,
            &mut view.abilities,
            slots,
            observe_castability,
        );
        self.hidden_ability_views(entity, mode, &view.abilities, &mut view.hidden_abilities);
        view.ability_layout_epoch = self
            .abilities
            .get(entity)
            .map_or(0, crate::game::AbilityBook::layout_epoch);
        view.neutral = self.project_neutral(entity);
        view.items.clear();
        if let Some(bag) = self.inventory.get(entity) {
            refill_items(&mut view.items, bag, mana_rate, clocks, self.tick);
            if own_side {
                self.price_sales(bag, &mut view.items);
            }
            if own_side && self.can_consume_chainmail(entity) {
                for item in view.items.iter_mut().flatten() {
                    if item.id == dotaoss_proto::ItemId::CHAINMAIL {
                        item.aim = Some(dotaoss_proto::Aim::Unit);
                    }
                }
            }
            view.town_portal = bag.town_portal.flatten().map(|stack| {
                if own_side {
                    self.priced_item_view(&stack, mana_rate, clocks)
                } else {
                    item_view(&stack, mana_rate, clocks, self.tick)
                }
            });
        }
        WorkshopCastability {
            abilities,
            items: if observe_castability {
                self.workshop_castable_items(entity, view)
            } else {
                0
            },
        }
    }

    fn workshop_castable_items(&self, entity: Entity, view: &UnitView) -> u32 {
        let Some(bag) = self.inventory.get(entity) else {
            return 0;
        };
        let mana = self.mana.get(entity).map_or(0, |mana| mana.mana.to_int());
        let castable = |(item, stack): (&ItemView, &ItemStack)| {
            // Dota exposes the damage lock as a cooldown, including for Blink Dagger.
            item.cooldown_left == Ticks::ZERO
                && stack.damage_mute == 0
                && mana >= self.item_mana_cost(entity, item.id)
        };
        let mut ready = 0;
        for (at, (item, stack)) in view.items.iter().zip(&bag.slots).enumerate() {
            if item.as_ref().zip(stack.as_ref()).is_some_and(castable) {
                ready |= 1u32 << at;
            }
        }
        let town_portal = bag.town_portal.as_ref().and_then(Option::as_ref);
        if view
            .town_portal
            .as_ref()
            .zip(town_portal)
            .is_some_and(castable)
        {
            ready |= 1 << dotaoss_proto::ItemSlot::TOWN_PORTAL.index();
        }
        if view
            .neutral
            .zip(bag.neutral.as_ref())
            .is_some_and(|(neutral, slot)| {
                neutral.cooldown_left == Ticks::ZERO
                    && slot.artifact.damage_mute == 0
                    && mana >= neutral.mana_cost.unwrap_or(0)
            })
        {
            ready |= 1 << dotaoss_proto::ItemSlot::NEUTRAL.index();
        }
        ready
    }

    /// Tells each view `refill_items` made of `bag` what a sale of its stack would pay.
    fn price_sales(&self, bag: &Inventory, views: &mut [Option<dotaoss_proto::ItemView>]) {
        for (view, stack) in views.iter_mut().zip(&bag.slots) {
            if let (Some(view), Some(stack)) = (view, stack) {
                view.sell_price = self.sell_price(stack);
            }
        }
    }

    fn priced_item_view(
        &self,
        stack: &ItemStack,
        mana_rate: i32,
        clocks: &[(dotaoss_proto::ItemId, u32)],
    ) -> dotaoss_proto::ItemView {
        dotaoss_proto::ItemView {
            sell_price: self.sell_price(stack),
            ..item_view(stack, mana_rate, clocks, self.tick)
        }
    }
}

use dotaoss_core::vision::visible_tether_spans;

type ProjectileFacts = (
    Option<Inflictor>,
    Option<Entity>,
    Option<Entity>,
    Option<dotaoss_proto::ProjectileModel>,
    bool,
);

/// Per-projection precomputed deny-issuer candidates and fast-path flags.
#[derive(Clone, Default)]
struct DenyScan {
    issuers: [Vec<Entity>; 2],
    structure_restricted: [Vec<Entity>; 2],
    has_special_creep_denier: [bool; 2],
}

impl DenyScan {
    fn clear(&mut self) {
        self.issuers[0].clear();
        self.issuers[1].clear();
        self.structure_restricted[0].clear();
        self.structure_restricted[1].clear();
        self.has_special_creep_denier = [false; 2];
    }
}

#[derive(Clone, Default)]
pub struct ProjectScratch {
    units: Vec<UnitBuffers>,
    ability_slots: Vec<usize>,
    spare_bars: Vec<Vec<AbilityId>>,
    spare_deny_issuers: Vec<Vec<dotaoss_proto::EntityId>>,
    bound_ids: Vec<dotaoss_proto::EntityId>,
    deny_scan: DenyScan,
    /// The sheet each hero lends its illusions in the view being projected, by hero, in
    /// the order first asked for; empty between projections.
    sheets: Vec<(Entity, Option<Sheet>)>,
}

/// A hero's visible sheet, with its abilities and items held apart to reuse recipient buffers.
#[derive(Clone)]
struct Sheet {
    body: UnitView,
    abilities: Vec<AbilityView>,
    items: Vec<Option<dotaoss_proto::ItemView>>,
    castability: WorkshopCastability,
}

impl ProjectScratch {
    #[cfg(test)]
    pub(crate) fn pooled_units(&self) -> usize {
        self.units.len()
    }

    /// Lets go of the sheets of a finished projection, keeping their storage.
    fn forget_sheets(&mut self) {
        let mut sheets = core::mem::take(&mut self.sheets);
        for (_, sheet) in sheets.drain(..) {
            if let Some(Sheet {
                mut body,
                abilities,
                items,
                castability: _,
            }) = sheet
            {
                body.abilities = abilities;
                body.items = items;
                self.save(&mut body);
            }
        }
        self.sheets = sheets;
    }

    fn save(&mut self, unit: &mut UnitView) {
        if self.units.len() >= dotaoss_proto::limits::MAX_VIEW_UNITS || !unit_buffers_fit(unit) {
            return;
        }
        let buffers = UnitBuffers::take(unit);
        if buffers.abilities.capacity() > 0
            || buffers.items.capacity() > 0
            || buffers.effects.capacity() > 0
            || buffers.barriers.capacity() > 0
            || buffers.queue.capacity() > 0
            || buffers.hidden_abilities.capacity() > 0
            || buffers.deny_issuers.capacity() > 0
        {
            self.units.push(buffers);
        }
    }
}

/// Only the owned allocations; every value is written anew before publication.
#[derive(Clone, Default)]
struct UnitBuffers {
    abilities: Vec<AbilityView>,
    hidden_abilities: Vec<AbilityView>,
    items: Vec<Option<dotaoss_proto::ItemView>>,
    effects: Vec<EffectView>,
    barriers: Vec<dotaoss_proto::BarrierView>,
    queue: Vec<Order>,
    deny_issuers: Vec<dotaoss_proto::EntityId>,
}

impl UnitBuffers {
    fn take(unit: &mut UnitView) -> Self {
        let mut deny_issuers = match unit.deny.take() {
            Some(dotaoss_proto::DenyEligibility::Only(issuers)) => issuers,
            _ => Vec::new(),
        };
        deny_issuers.clear();
        let mut hidden_abilities = core::mem::take(&mut unit.hidden_abilities);
        hidden_abilities.clear();
        Self {
            abilities: core::mem::take(&mut unit.abilities),
            hidden_abilities,
            items: core::mem::take(&mut unit.items),
            effects: core::mem::take(&mut unit.effects),
            barriers: core::mem::take(&mut unit.barriers),
            queue: core::mem::take(&mut unit.queue),
            deny_issuers,
        }
    }

    fn put_into(self, unit: &mut UnitView) {
        unit.abilities = self.abilities;
        unit.hidden_abilities = self.hidden_abilities;
        unit.items = self.items;
        unit.effects = self.effects;
        unit.barriers = self.barriers;
        unit.queue = self.queue;
    }
}

fn bound_entities(
    viewer: Option<Team>,
    view: &mut WorldView,
    ids: &mut Vec<dotaoss_proto::EntityId>,
) {
    let WorldView {
        units,
        projectiles,
        loot,
        runes,
        aggro,
        tethers,
        ..
    } = view;
    let units_trimmed = keep_within_bounds(viewer, units);
    let loot_trimmed = loot.len() > dotaoss_proto::limits::MAX_SNAPSHOT_LOOT;
    loot.truncate(dotaoss_proto::limits::MAX_SNAPSHOT_LOOT);
    runes.truncate(dotaoss_proto::limits::MAX_SNAPSHOT_RUNES);
    if units_trimmed || loot_trimmed {
        ids.clear();
        ids.extend(units.iter().map(|unit| unit.id));
        let carried = |id| ids.binary_search(&id).is_ok();
        let target_kept =
            |id| carried(id) || loot.binary_search_by_key(&id, |item| item.id).is_ok();
        // A unit kept tells whom it fights only if that one is kept too: what it does stays
        // told, at whom does not, and no hold is told on nobody.
        aggro.retain(|entry| carried(entry.unit));
        for entry in aggro.iter_mut() {
            if entry.target.is_some_and(|target| !target_kept(target)) {
                entry.target = None;
                entry.held_for = None;
                entry.engaged = false;
            }
            entry.swing = entry.swing.filter(|swing| target_kept(swing.target));
        }
        projectiles
            .retain(|shot| shot.source.is_none_or(carried) && shot.target.is_none_or(target_kept));
        for unit in units.iter_mut() {
            unit.control_host = unit.control_host.filter(|&host| carried(host));
            if let Some(dotaoss_proto::DenyEligibility::Only(issuers)) = &mut unit.deny {
                issuers.retain(|&id| carried(id));
                if issuers.is_empty() {
                    unit.deny = None;
                }
            }
            for effect in &mut unit.effects {
                effect.caster = effect.caster.filter(|caster| carried(*caster));
            }
        }
    }
    projectiles.truncate(dotaoss_proto::game_limits::MAX_PROJECTILES);
    tethers.truncate(dotaoss_proto::game_limits::MAX_TETHERS);
    for tether in tethers.iter_mut() {
        let carried = |id| units.binary_search_by_key(&id, |unit| unit.id).is_ok();
        tether.source = tether.source.filter(|id| carried(*id));
        if projectiles
            .binary_search_by_key(&tether.id, |p| p.id)
            .is_err()
        {
            tether.head = None;
        }
        if let Some(head) = &mut tether.head {
            head.caught = head.caught.filter(|id| carried(*id));
        }
    }
    debug_assert!(references_are_carried(view));
}

fn references_are_carried(view: &WorldView) -> bool {
    let WorldView {
        units,
        projectiles,
        loot,
        aggro,
        ..
    } = view;
    let carried = |id| units.binary_search_by_key(&id, |unit| unit.id).is_ok();
    let target_kept = |id| carried(id) || loot.binary_search_by_key(&id, |item| item.id).is_ok();
    aggro.iter().all(|entry| {
        carried(entry.unit)
            && entry.target.is_none_or(target_kept)
            && (!entry.engaged || entry.target.is_some())
            && entry.swing.is_none_or(|swing| target_kept(swing.target))
    }) && projectiles
        .iter()
        .all(|shot| shot.source.is_none_or(carried) && shot.target.is_none_or(target_kept))
        && units.iter().all(|unit| {
            unit.effects
                .iter()
                .all(|effect| effect.caster.is_none_or(carried))
                && match &unit.deny {
                    Some(dotaoss_proto::DenyEligibility::Only(issuers)) => {
                        !issuers.is_empty() && issuers.iter().all(|&id| carried(id))
                    }
                    _ => true,
                }
        })
}

/// Only retain bounded allocations, with room for ordinary geometric Vec growth: a list that fits
/// the limit doubles to less than twice of it, from whatever capacity it began with
/// (`alloc::raw_vec::MIN_NON_ZERO_CAP` = 4 for small limits like `scans`).
pub(crate) fn recyclable_buffer<T>(buffer: &Vec<T>, limit: usize) -> bool {
    buffer.len() <= limit && buffer.capacity() <= 2 * limit.max(2)
}

fn unit_buffers_fit(unit: &UnitView) -> bool {
    use dotaoss_proto::game_limits::*;
    recyclable_buffer(&unit.abilities, MAX_ABILITY_SLOTS)
        && recyclable_buffer(&unit.hidden_abilities, MAX_HIDDEN_ABILITIES)
        && recyclable_buffer(&unit.items, HERO_ITEM_SLOTS)
        && recyclable_buffer(&unit.effects, MAX_EFFECTS_PER_UNIT)
        && recyclable_buffer(&unit.barriers, MAX_BARRIERS_PER_UNIT)
        && recyclable_buffer(&unit.queue, MAX_QUEUED_ORDERS)
        && match &unit.deny {
            Some(dotaoss_proto::DenyEligibility::Only(issuers)) => {
                recyclable_buffer(issuers, dotaoss_proto::limits::MAX_DENY_ISSUERS)
            }
            _ => true,
        }
}

fn player_buffers_fit(player: &PlayerView) -> bool {
    use dotaoss_proto::game_limits::*;
    player
        .stash
        .as_ref()
        .is_none_or(|stash| recyclable_buffer(stash, STASH_SLOTS))
        && player
            .courier_bag
            .as_ref()
            .is_none_or(|bag| recyclable_buffer(bag, COURIER_ITEM_SLOTS))
        && player.kit.as_ref().is_none_or(|kit| {
            recyclable_buffer(&kit.abilities, MAX_ABILITY_SLOTS)
                && recyclable_buffer(&kit.items, HERO_ITEM_SLOTS)
        })
        && player.neutral_offer.as_ref().is_none_or(|offer| {
            recyclable_buffer(&offer.artifacts, MAX_NEUTRAL_ARTIFACTS)
                && recyclable_buffer(&offer.enchantments, MAX_NEUTRAL_ENCHANTMENTS)
        })
}

pub(crate) fn prepare_recycled_view(view: &mut WorldView) -> bool {
    use dotaoss_proto::game_limits::*;
    if !(recyclable_buffer(&view.units, MAX_VIEW_UNITS)
        && recyclable_buffer(&view.projectiles, MAX_PROJECTILES)
        && recyclable_buffer(&view.players, MAX_SEATS)
        && recyclable_buffer(&view.felled_trees, MAX_STATIC_TREES)
        && recyclable_buffer(&view.planted_trees, MAX_PLANTED_TREES)
        && recyclable_buffer(&view.planted_tree_states, MAX_PLANTED_TREES)
        && recyclable_buffer(&view.loot, MAX_SNAPSHOT_LOOT)
        && recyclable_buffer(&view.aggro, MAX_VIEW_UNITS)
        && recyclable_buffer(&view.order_delays, MAX_SEATS)
        && recyclable_buffer(&view.skipped_ticks, MAX_SKIPPED_TICKS)
        && recyclable_buffer(&view.stock, MAX_VIEW_STOCK)
        && recyclable_buffer(&view.talents, MAX_SEATS)
        && recyclable_buffer(&view.teleports, MAX_SEATS)
        && recyclable_buffer(&view.glyphs, MAX_SEATS)
        && recyclable_buffer(&view.scans, 2)
        && view
            .scans
            .iter()
            .all(|scan| recyclable_buffer(&scan.radars, MAX_SCAN_RADARS))
        && recyclable_buffer(&view.runes, MAX_SNAPSHOT_RUNES)
        && recyclable_buffer(&view.pools, MAX_LOTUS_POOLS)
        && recyclable_buffer(&view.lairs, MAX_LAIRS)
        && recyclable_buffer(&view.tethers, MAX_TETHERS)
        && recyclable_buffer(&view.relocate_warnings, MAX_RELOCATE_WARNINGS)
        && recyclable_buffer(&view.ground_zones, MAX_GROUND_ZONES_VIEW)
        && view.units.iter().all(unit_buffers_fit)
        && view.players.iter().all(player_buffers_fit)
        && view
            .tethers
            .iter()
            .all(|tether| recyclable_buffer(&tether.spans, MAX_TETHER_SPANS)))
    {
        return false;
    }
    // Old event batches can own more allocations and are never refilled.
    for skipped in &mut view.skipped_ticks {
        skipped.events = Vec::new();
    }
    true
}

/// Whether every collection of the view is within the protocol's bounds
/// ([`dotaoss_proto::game_limits`]): what a client refuses a view for.
fn within_limits(view: &WorldView) -> bool {
    use dotaoss_proto::game_limits::*;
    view.units.len() <= MAX_VIEW_UNITS
        && view.projectiles.len() <= MAX_PROJECTILES
        && view.ground_zones.len() <= MAX_GROUND_ZONES_VIEW
        && view.tethers.len() <= MAX_TETHERS
        && view.relocate_warnings.len() <= MAX_RELOCATE_WARNINGS
        && view.players.len() <= MAX_SEATS
        && view.loot.len() <= MAX_SNAPSHOT_LOOT
        && view.runes.len() <= MAX_SNAPSHOT_RUNES
        && view.lairs.len() <= MAX_LAIRS
        && view.felled_trees.len() <= MAX_STATIC_TREES
        && view.planted_trees.len() <= MAX_PLANTED_TREES
        && view.planted_tree_states.len() <= MAX_PLANTED_TREES
        && view.stock.len() <= 2 * MAX_SHOP_ENTRIES
        && view.skipped_ticks.len() <= MAX_SKIPPED_TICKS
        && view.scans.len() <= 2
        && view
            .scans
            .iter()
            .all(|scan| scan.radars.len() <= MAX_SCAN_RADARS)
        && view.players.iter().all(|player| {
            player.neutral_offer.as_ref().is_none_or(|offer| {
                offer.artifacts.len() <= MAX_NEUTRAL_ARTIFACTS
                    && offer.enchantments.len() <= MAX_NEUTRAL_ENCHANTMENTS
            })
        })
        && [
            view.order_delays.len(),
            view.talents.len(),
            view.teleports.len(),
            view.glyphs.len(),
        ]
        .into_iter()
        .all(|len| len <= MAX_SEATS)
        && view.units.iter().all(|unit| {
            unit.abilities.len() <= MAX_ABILITY_SLOTS
                && unit.hidden_abilities.len() <= MAX_HIDDEN_ABILITIES
                && unit.items.len() <= HERO_ITEM_SLOTS
                && unit.effects.len() <= MAX_EFFECTS_PER_UNIT
                && unit.queue.len() <= MAX_QUEUED_ORDERS
        })
}

/// Leaves out of `units` (sorted by handle) those past [`MAX_VIEW_UNITS`](dotaoss_proto::game_limits),
/// the same ones every time: heroes and couriers are kept first, then buildings, then the
/// viewer's side's units, then the others, each by handle. Whether any were left out: what named
/// them must then be left out too. A world grows that crowded only past what a match holds, but
/// a view past the bounds would be refused by every client, or not encode at all.
fn keep_within_bounds(viewer: Option<Team>, units: &mut Vec<UnitView>) -> bool {
    use dotaoss_proto::game_limits::{
        MAX_EFFECTS_PER_UNIT, MAX_HIDDEN_ABILITIES, MAX_QUEUED_ORDERS, MAX_VIEW_UNITS,
    };
    for unit in units.iter_mut() {
        unit.hidden_abilities.truncate(MAX_HIDDEN_ABILITIES);
        unit.effects.truncate(MAX_EFFECTS_PER_UNIT);
        unit.queue.truncate(MAX_QUEUED_ORDERS);
    }
    if units.len() <= MAX_VIEW_UNITS {
        return false;
    }
    let rank = |unit: &UnitView| match unit.kind {
        UnitKind::Hero | UnitKind::Courier => 0,
        UnitKind::Tower | UnitKind::Ancient | UnitKind::Barracks | UnitKind::Fountain => 1,
        _ if Some(unit.team) == viewer => 2,
        _ => 3,
    };
    units.sort_by_key(|unit| (rank(unit), unit.id));
    units.truncate(MAX_VIEW_UNITS);
    units.sort_by_key(|unit| unit.id);
    true
}

/// Takes off a unit what only its own side is told: whether a skill point
/// could go into an ability, its ability cooldowns, which items are marked
/// for sale, how long its items wait, and (for opposing-side units) its
/// exact cast-point ability and countdown.
fn keep_to_its_side(unit: &mut UnitView) {
    let UnitView {
        id: _,
        kind: _,
        team,
        pos: _,
        facing: _,
        hp: _,
        max_hp: _,
        mana: _,
        max_mana: _,
        move_speed: _,
        attack_damage: _,
        attack_range: _,
        attack_time: _,
        attack_point: _,
        attack_speed: _,
        armor: _,
        magic_resist: _,
        collision: _,
        bound: _,
        vision_radius,
        true_sight_radius,
        statuses: _,
        attributes: _,
        primary: _,
        hero: _,
        owner: _,
        level: _,
        abilities,
        items,
        effects: _,
        attack_damage_min: _,
        attack_damage_max: _,
        hp_regen: _,
        mana_regen: _,
        town_portal,
        neutral_creep: _,
        cast,
        queue,
        status_resist: _,
        evasion: _,
        seen_by: _,
        hit_health: _,
        vision_grant: _,
        cast_rates: _,
        gathering: _,
        lit_for: _,
        forced: _,
        channel: _,
        creep_tier: _,
        action_phase: _,
        attack_speed_fraction: _,
        ability_layout_epoch,
        active_item,
        controllable_by,
        neutral,
        is_illusion: _,
        model_team_override: _,
        barriers,
        activity: _,
        control_host,
        summoned_by: _,
        template: _,
        objective_ready: _,
        deny,
        hidden_abilities,
    } = unit;
    *deny = None;
    hidden_abilities.clear();
    barriers.retain(|barrier| barrier.effect.is_some());
    *vision_radius = None;
    *true_sight_radius = None;
    *controllable_by = None;
    *control_host = None;
    if let Some(neutral) = neutral {
        dotaoss_core::redact_neutral_runtime(neutral);
    }
    *ability_layout_epoch = 0;
    *active_item = None;
    queue.clear();
    if *team != Team::Neutral {
        *cast = None;
    }
    redact_equipment(abilities, items.iter_mut().flatten().chain(town_portal));
}

fn redact_equipment<'a>(
    abilities: &mut [AbilityView],
    items: impl Iterator<Item = &'a mut ItemView>,
) {
    for ability in abilities {
        dotaoss_core::redact_enemy_ability(ability);
    }
    for item in items {
        item.cooldown_left = Ticks::ZERO;
        item.mute_left = Ticks::ZERO;
        item.selling = None;
        item.locked = None;
        item.disassembly = None;
        item.sell_price = None;
        if let Some(rune) = &mut item.rune {
            rune.ticks_left = None;
        }
    }
}

/// A pool as a number to show: anything above zero shows as at least one
/// point.
fn shown(held: Fixed) -> i32 {
    if held > Fixed::ZERO {
        held.to_int().max(1)
    } else {
        held.to_int()
    }
}

/// Fallback inflictor for map-rule modifiers and item-backed modifier kinds that carry no stored
/// `held.inflictor`.
fn fallback_effect_inflictor(kind: ModifierKind) -> Option<dotaoss_proto::Inflictor> {
    use dotaoss_proto::{Inflictor, MapRuleSource};
    match kind {
        ModifierKind::Fountain { .. } => Some(Inflictor::MapRule(MapRuleSource::FountainAura)),
        ModifierKind::Guarded { .. } => Some(Inflictor::MapRule(MapRuleSource::TowerGuard)),
        ModifierKind::BackdoorProtection => {
            Some(Inflictor::MapRule(MapRuleSource::BackdoorProtection))
        }
        ModifierKind::Fortified => Some(Inflictor::MapRule(MapRuleSource::Fortified)),
        ModifierKind::CaptureGuard => Some(Inflictor::MapRule(MapRuleSource::OutpostGuard)),
        ModifierKind::Laid { item, .. }
        | ModifierKind::ItemBuff { item, .. }
        | ModifierKind::LaidMagicResist { item, .. }
        | ModifierKind::UnholyStrength { item, .. } => Some(Inflictor::Item(item)),
        _ => None,
    }
}

/// One ability slot on the wire. Whether a toggle is running and whether a
/// point could go into it come from the caller.
fn ability_view(
    held: &crate::game::AbilityState,
    on: bool,
    can_level: bool,
    mana_rate_bp: i32,
    upgrades: dotaoss_proto::HeroUpgrades,
) -> AbilityView {
    let def = dotaoss_core::ability_def(held.id);
    let is_bristleback = held.id == dotaoss_proto::AbilityId::BRISTLEBACK;
    let raw_mana = if is_bristleback && upgrades.scepter_blessing {
        BRISTLEBACK_V
            .activation_manacost
            .at(usize::from(held.level.max(1) - 1))
            .int()
    } else if let Some(mana) = World::visage_cloak_shard_mana(held.id, upgrades.shard) {
        mana
    } else {
        ability_mana_cost(held.id, held.level)
    };
    AbilityView {
        id: held.id,
        level: Some(held.level),
        max_level: def.map_or(0, |def| def.max_level),
        cooldown_left: Ticks::new(held.cooldown),
        mana_cost: Some(crate::game::cost_after(raw_mana, mana_rate_bp)),
        range: Some(dotaoss_core::ability_range(held.id, upgrades)),
        aim: dotaoss_core::ability_aim(held.id, upgrades),
        passive: dotaoss_core::ability_passive(held.id, upgrades),
        on,
        learnable: Some(can_level),
        charges: 0,
        charge_restore_left: Ticks::ZERO,
        visible: true,
        enabled: None,
    }
}

fn has_hidden_before_shown(book: &crate::game::AbilityBook) -> bool {
    book.slots
        .iter()
        .skip_while(|held| slot_shown(held))
        .any(slot_shown)
}

/// Whether the buttons of a book's bar come and go as its holder plays, so that they are numbered as
/// they stand.
fn has_contextual_hud(book: &crate::game::AbilityBook) -> bool {
    book.slots.iter().any(|held| comes_and_goes(held.id))
}

fn empty_ability_view() -> AbilityView {
    AbilityView {
        id: AbilityId::EMPTY,
        level: Some(0),
        max_level: 0,
        cooldown_left: Ticks::ZERO,
        mana_cost: Some(0),
        range: Some(0),
        aim: dotaoss_proto::Aim::Own,
        passive: true,
        on: false,
        learnable: Some(false),
        charges: 0,
        charge_restore_left: Ticks::ZERO,
        visible: false,
        enabled: Some(false),
    }
}

/// Whether a view shows a slot: every one but a hidden ability's, which
/// sits after the shown ones, so a shown slot's index is its slot's.
pub(super) fn slot_shown(held: &crate::game::AbilityState) -> bool {
    dotaoss_core::ability_def(held.id).is_none_or(|def| !def.hidden)
}

fn is_unlocked_ad_extra(held: &crate::game::AbilityState) -> bool {
    if held.level == 0 {
        return false;
    }
    if dotaoss_core::is_linked_sub_ability(held.id) {
        return true;
    }
    dotaoss_core::ability_def(held.id).is_some_and(|def| {
        !def.passive
            && (def.granted_by_shard
                || def.granted_by_scepter
                || dotaoss_core::is_hero_innate(held.id))
    })
}

fn can_drop_hud_slot(id: AbilityId) -> bool {
    id == AbilityId::SIDE_GUNNER
        || World::is_souvenir_slot(id)
        || (crate::game::is_conditional_linked_slot(id)
            && id != AbilityId::REALITY
            && crate::game::ability_draft::ad_cancelled_parent(id).is_none())
        || (dotaoss_core::is_hero_innate(id)
            && dotaoss_core::ability_def(id).is_none_or(|d| d.passive))
        || dotaoss_core::ability_def(id)
            .is_some_and(|d| d.passive && (d.granted_by_shard || d.granted_by_scepter))
}

#[derive(Clone, Copy)]
enum AbilityProjectionMode {
    Own(AbilityHolder),
    Enemy,
}

/// All that can make a passive castable. One that is passive even so is never cast by anyone.
const EVERY_UPGRADE: dotaoss_proto::HeroUpgrades = dotaoss_proto::HeroUpgrades {
    shard: true,
    scepter_blessing: true,
    moon_shard: true,
    scepter_option: 0,
    shard_option: 0,
};

/// What a unit brings to every ability it holds, worked out once for all of them.
#[derive(Clone, Copy)]
struct AbilityHolder {
    level: u8,
    upgrades: dotaoss_proto::HeroUpgrades,
    /// Whether it has a Scepter in effect. The upgrades do not tell it for every body: a Spirit Bear
    /// carries a Scepter of its own.
    scepter: bool,
    /// Whether ability points are its to spend.
    learns: bool,
    /// Whether it is in Elder Dragon Form, which lengthens its casts.
    elder_dragon: bool,
}

impl World {
    pub(super) fn ad_slot_shown(&self, entity: Entity, held: &crate::game::AbilityState) -> bool {
        self.slot_shown_for_mode(entity, held, true)
    }

    fn slot_shown_for_mode(
        &self,
        entity: Entity,
        held: &crate::game::AbilityState,
        own_side: bool,
    ) -> bool {
        // An action that takes the button of another ability has none of its own, not even one an
        // upgrade grants: Dota 7.42a (build 7029) puts Focused Detonate in M.A.D.'s place.
        if !self.drafted_kits.enabled
            && !is_contextual_sub(held.id)
            && let Some(shown) = self.native_upgrade_slot_shown(entity, held, own_side)
        {
            return shown;
        }
        if !self.bear_cast_slot_visible(entity, held.id) {
            return false;
        }
        if let Some(shown) = self.ad_slot_visibility(held.id) {
            return shown;
        }
        if is_contextual_sub(held.id) || !slot_shown(held) {
            return false;
        }
        let active_effect = match held.id {
            AbilityId::TINY_TOSS_TREE => Some(dotaoss_proto::EffectId::TINY_TREE_GRAB),
            AbilityId::HOODWINK_SHARPSHOOTER_RELEASE => {
                Some(dotaoss_proto::EffectId::HOODWINK_SHARPSHOOTER_WINDUP)
            }
            _ => None,
        };
        if let Some(effect) = active_effect {
            return own_side && held.level > 0 && self.has_effect(entity, effect);
        }
        if held.id == AbilityId::SPOTLIGHT && held.level == 0 {
            return false;
        }
        if !self.drafted_kits.enabled {
            return true;
        }
        self.ad_drafted_slot_shown(entity, held, own_side)
    }

    /// Dota's own bar hides what an upgrade grants until the upgrade is acquired, and what the
    /// script reveals later than the spawn until then. None leaves the ordinary rules to decide.
    pub(super) fn native_upgrade_slot_shown(
        &self,
        entity: Entity,
        held: &crate::game::AbilityState,
        own_side: bool,
    ) -> Option<bool> {
        if Self::is_souvenir_slot(held.id) {
            return Some(true);
        }
        let def = dotaoss_core::ability_def(held.id)?;
        match def.bar {
            dotaoss_core::BarRule::Ordinary => {}
            dotaoss_core::BarRule::WithUpgrade(dotaoss_core::HeroUpgrade::Scepter) => {
                return Some(own_side && self.has_scepter(entity));
            }
            dotaoss_core::BarRule::WithUpgrade(dotaoss_core::HeroUpgrade::Shard) => {
                return Some(own_side && self.has_shard(entity));
            }
            dotaoss_core::BarRule::WithUpgrade(dotaoss_core::HeroUpgrade::MoonShard) => {
                return Some(false);
            }
            dotaoss_core::BarRule::WhileEffect(effect) => {
                return Some(self.has_effect(entity, effect));
            }
            dotaoss_core::BarRule::WhileEffectWithUpgrade(effect, upgrade) => {
                let has_upgrade = own_side
                    && match upgrade {
                        dotaoss_core::HeroUpgrade::Scepter => self.has_scepter(entity),
                        dotaoss_core::HeroUpgrade::Shard => self.has_shard(entity),
                        dotaoss_core::HeroUpgrade::MoonShard => false,
                    };
                return Some(has_upgrade && self.has_effect(entity, effect));
            }
            dotaoss_core::BarRule::WhileAnyEffect(effects) => {
                return Some(
                    effects
                        .iter()
                        .any(|&effect| self.has_effect(entity, effect)),
                );
            }
            dotaoss_core::BarRule::WhileCompanionReady => {
                return Some(own_side && self.companion_ready(entity, held.id));
            }
            dotaoss_core::BarRule::InParentButton => return Some(false),
        }
        // A granted ability that only its own state brings forward (a release, a detonation)
        // stays off the bar until then, and enemy views never leak hidden Shard/Scepter grants.
        (def.granted_by_shard || def.granted_by_scepter).then(|| {
            own_side
                && self.ability_upgrade_satisfied(entity, held.id)
                && self.ability_slot_available(entity, *held)
        })
    }

    fn ad_drafted_slot_shown(
        &self,
        entity: Entity,
        held: &crate::game::AbilityState,
        own_side: bool,
    ) -> bool {
        if matches!(
            held.id,
            AbilityId::TIME_WALK_REVERSE
                | AbilityId::CURSE_OF_THE_FOREST
                | AbilityId::JETPACK_TOGGLE
        ) {
            return false;
        }
        if matches!(
            held.id,
            AbilityId::NOTHL_PROJECTION_END | AbilityId::BUNNY_HOP | AbilityId::SOLAR_BIND
        ) {
            return false;
        }
        if (held.id == AbilityId::NIGHTMARE_END && (!own_side || !self.has_live_nightmare(entity)))
            || (held.id == AbilityId::REALITY && held.level == 0)
        {
            return false;
        }
        if held.id == AbilityId::UNBURROW
            || (held.id == AbilityId::FREEZING_FIELD_STOP
                && (!own_side || !self.has_freezing_field(entity)))
            || (held.id == AbilityId::KUNKKA_RETURN
                && (!own_side || !self.has_active_x_mark(entity)))
        {
            return false;
        }
        if held.id == AbilityId::ICE_BLAST_RELEASE
            && (!own_side || !self.has_ice_blast_tracer(entity))
        {
            return false;
        }
        if held.level == 0
            && !(own_side && held.id == AbilityId::BURROW && self.is_burrowed(entity))
            && (held.id == AbilityId::SIDE_GUNNER
                || dotaoss_core::ability_def(held.id)
                    .is_some_and(|def| def.granted_by_shard || def.granted_by_scepter))
        {
            return false;
        }
        true
    }

    fn ability_views(
        &self,
        entity: Entity,
        mode: AbilityProjectionMode,
        views: &mut Vec<AbilityView>,
        slots: &mut Vec<usize>,
        observe_castability: bool,
    ) -> u8 {
        views.clear();
        let Some(book) = self.abilities.get(entity) else {
            return 0;
        };
        let own_side = matches!(mode, AbilityProjectionMode::Own { .. });
        let hide_host_grant = !own_side && self.infest_controls_host(entity);
        let points_spent = std::cell::OnceCell::new();
        let mut ready = 0;
        let mut project = |at, (index, ability)| {
            if observe_castability && self.workshop_castable_ability(entity, ability) {
                ready |= 1u8 << at;
            }
            self.project_ability_entry(entity, book, (index, ability), mode, &points_spent)
        };
        if let Some(entries) = book.hud_entries().filter(|_| !hide_host_grant) {
            views.extend(entries.enumerate().map(|(at, entry)| match entry {
                Some(entry) => project(at, entry),
                None => empty_ability_view(),
            }));
        } else {
            self.native_visible_ability_slots(entity, book, own_side, slots);
            if hide_host_grant {
                slots.retain(|&at| book.provenance(at) != crate::game::SlotProvenance::InfestHost);
            }
            views.extend(slots.iter().enumerate().map(|(at, &index)| {
                let ability = if own_side {
                    self.contextual_ability(entity, book, index).1
                } else {
                    &book.slots[index]
                };
                project(at, (index, ability))
            }));
        }
        ready
    }

    /// What a unit holds off its bar, for its own side alone: every ability of its book that the bar
    /// `shown` leaves out, in the book's order, then what it holds beside the book. Each is in exactly
    /// one of the two lists, and no order addresses this one.
    fn hidden_ability_views(
        &self,
        entity: Entity,
        mode: AbilityProjectionMode,
        shown: &[AbilityView],
        hidden: &mut Vec<AbilityView>,
    ) {
        hidden.clear();
        let AbilityProjectionMode::Own(holder) = mode else {
            return;
        };
        let Some(book) = self.abilities.get(entity) else {
            return;
        };
        let innate = self
            .hero_innate(entity)
            .map(|id| crate::game::AbilityState {
                id,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            });
        let beside_the_book = book
            .slots
            .iter()
            .filter_map(|held| self.ability_turned_into(entity, held))
            .chain(innate)
            .filter(|beside| book.slots.iter().all(|held| held.id != beside.id));
        let off_the_bar = book
            .slots
            .iter()
            .filter(|held| shown.iter().all(|button| button.id != held.id))
            .copied()
            .chain(beside_the_book);
        hidden.extend(off_the_bar.map(|held| {
            let mut view = self.project_held_ability(entity, book, &held, holder);
            // Dota grants some actions with a hero level, before the ability they belong to is
            // learned. The book holds them at the rank of that ability, so that none is used early.
            let granted = dotaoss_core::ability_def(held.id)
                .and_then(|def| def.granted_at)
                .is_some_and(|from| holder.level >= from);
            view.level = view.level.max(Some(u8::from(granted)));
            view
        }));
        debug_assert!(
            hidden.len() <= dotaoss_proto::MAX_HIDDEN_ABILITIES,
            "{entity:?} holds {} abilities off its bar",
            hidden.len()
        );
        debug_assert!(
            book.slots.iter().all(|held| {
                let told = shown.iter().chain(&*hidden);
                told.filter(|view| view.id == held.id).count() == 1
            }),
            "{entity:?} is not told each ability it holds once"
        );
    }

    /// The ability whose entry in the book is its own `action` for now, its cooldown running on.
    /// Phoenix, Pangolier and Bex keep the two in one entry, where Dota has a unit hold both.
    fn ability_turned_into(
        &self,
        entity: Entity,
        action: &crate::game::AbilityState,
    ) -> Option<crate::game::AbilityState> {
        let (phoenix, pangolier, bex) = (&self.phoenix, &self.pangolier, &self.bex);
        let (id, cooldown_end) = match action.id {
            AbilityId::ICARUS_DIVE_STOP => {
                let dive = phoenix.dives.iter().find(|dive| dive.caster == entity)?;
                (AbilityId::ICARUS_DIVE, dive.cd_end_tick)
            }
            AbilityId::LAUNCH_FIRE_SPIRIT => {
                let spirits = phoenix.spirits.iter().find(|held| held.caster == entity)?;
                (AbilityId::FIRE_SPIRITS, spirits.cd_end_tick)
            }
            AbilityId::SUN_RAY_STOP => {
                let ray = phoenix.rays.iter().find(|ray| ray.caster == entity)?;
                (AbilityId::SUN_RAY, ray.cd_end_tick)
            }
            AbilityId::ROLLUP_STOP => {
                let rollup = pangolier
                    .rollups
                    .iter()
                    .find(|roll| roll.caster == entity)?;
                (AbilityId::ROLLUP, rollup.cd_end_tick)
            }
            AbilityId::GYROSHELL_STOP => {
                let roll = pangolier.rolls.iter().find(|roll| roll.caster == entity)?;
                (AbilityId::GYROSHELL, roll.cd_end_tick)
            }
            AbilityId::BEX_SHRIEK_STOP => {
                let shriek = bex.shrieks.iter().find(|held| held.caster == entity)?;
                (AbilityId::BEX_SHRIEK, shriek.swap.cd_end)
            }
            AbilityId::BEX_ENGORGE => {
                let mass = bex
                    .howling_masses
                    .iter()
                    .find(|held| held.caster == entity)?;
                (AbilityId::BEX_HOWLING_MASS, mass.swap.cd_end)
            }
            _ => return None,
        };
        Some(crate::game::AbilityState {
            id,
            cooldown: cooldown_end.saturating_sub(self.tick),
            ..*action
        })
    }

    /// Dota 7.42a's targetless bot query checks rank, cooldown and mana. It still answers true
    /// for a ready Torrent under silence, stun or hex, since controls are checked at order time.
    fn workshop_castable_ability(
        &self,
        entity: Entity,
        ability: &crate::game::AbilityState,
    ) -> bool {
        ability.level != 0
            && dotaoss_core::ability_def(ability.id).is_some_and(|def| {
                self.cast_wait(entity, *ability, def) == 0
                    && !self.short_of_mana_for_cast(entity, *ability)
            })
    }

    fn project_ability_entry(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        (index, ability): (usize, &crate::game::AbilityState),
        mode: AbilityProjectionMode,
        points_spent: &std::cell::OnceCell<u8>,
    ) -> AbilityView {
        match mode {
            AbilityProjectionMode::Own(holder) => {
                self.project_own_ability(entity, book, (index, ability), holder, points_spent)
            }
            AbilityProjectionMode::Enemy => self.project_enemy_ability(entity, ability),
        }
    }

    /// Enemy ability projection emits only static base ability slot IDs and
    /// un-upgraded static base ranges, never querying hidden upgrades,
    /// `linked_command_active`, or fogged sub-entities.
    fn project_enemy_ability(
        &self,
        entity: Entity,
        ability: &crate::game::AbilityState,
    ) -> AbilityView {
        let on = self.ability_on(entity, ability.id)
            || (ability.auto_cast && dotaoss_core::is_public_ability_toggle(ability.id));
        let mut view = ability_view(
            ability,
            on,
            false,
            rules::NOMINAL_BP,
            dotaoss_proto::HeroUpgrades::default(),
        );
        view.visible =
            dotaoss_core::ability_visible(ability.id, false, |e| self.has_effect(entity, e));
        view
    }

    fn ability_holder(
        &self,
        entity: Entity,
        level: u8,
        upgrades: dotaoss_proto::HeroUpgrades,
    ) -> AbilityHolder {
        AbilityHolder {
            level,
            upgrades,
            scepter: self.has_scepter(entity),
            learns: self.may_learn_directly(entity),
            elder_dragon: self.has_elder_dragon_form(entity),
        }
    }

    /// A button of a unit's own bar: the ability it holds, and what its place on the bar adds.
    fn project_own_ability(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        (index, ability): (usize, &crate::game::AbilityState),
        holder: AbilityHolder,
        points_spent: &std::cell::OnceCell<u8>,
    ) -> AbilityView {
        let mut view = self.project_held_ability(entity, book, ability, holder);
        // Ensnare's alt-cast is a drafted ability of its own.
        view.on |= self
            .ensnare_reel_in_slot(entity, index)
            .and_then(|extra| book.slot(extra))
            .is_some_and(|held| held.auto_cast);
        view.learnable = Some(
            holder.learns
                && ability.id != AbilityId::SONG_OF_THE_SIREN_CANCEL
                && dotaoss_core::ability_def(ability.id).is_some_and(|def| !def.hidden)
                && book.can_raise_with_points(index, holder.level, || {
                    *points_spent.get_or_init(|| book.points_spent())
                }),
        );
        view.visible = dotaoss_core::ability_visible(ability.id, holder.scepter, |e| {
            self.has_effect(entity, e)
        });
        if !self.linked_command_active(entity, ability.id) {
            view.level = Some(0);
        }
        view
    }

    /// An ability of a unit's book as its own side knows it, on the bar or off it: its rank, its
    /// clocks and its price. A point goes into a button, so none goes into it here.
    fn project_held_ability(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        ability: &crate::game::AbilityState,
        holder: AbilityHolder,
    ) -> AbilityView {
        let upgrades = holder.upgrades;
        let def = dotaoss_core::ability_def(ability.id);
        let never_cast = dotaoss_core::ability_passive(ability.id, EVERY_UPGRADE);
        let (charges, charge_restore_left) = self.project_ability_charges(entity, ability);
        let mut view = AbilityView {
            id: ability.id,
            level: Some(ability.level),
            max_level: book.max_level(ability.id),
            cooldown_left: Ticks::new(def.map_or(ability.cooldown, |def| {
                self.cast_wait(entity, *ability, def)
            })),
            mana_cost: Some(if never_cast {
                0
            } else {
                self.ability_mana_cost(entity, ability.id, ability.level)
            }),
            range: Some(dotaoss_core::ability_range(ability.id, upgrades)),
            aim: def.map_or(dotaoss_proto::Aim::Own, |def| {
                dotaoss_core::effective_targeting(def, upgrades, ability.auto_cast, |key| {
                    book.has_talent_key(key)
                })
                .aim
            }),
            passive: dotaoss_core::ability_passive(ability.id, upgrades),
            on: self.ability_on(entity, ability.id) || ability.auto_cast,
            learnable: Some(false),
            charges,
            charge_restore_left: Ticks::new(charge_restore_left),
            visible: false,
            enabled: def.map(|_| !never_cast && self.ability_enabled(entity, *ability)),
        };
        if holder.elder_dragon
            || matches!(
                ability.id,
                AbilityId::ARCANE_ORB
                    | AbilityId::DRAGON_TAIL
                    | AbilityId::FIREBALL
                    | AbilityId::ENFEEBLE
                    | AbilityId::BRAIN_SAP
                    | AbilityId::NIGHTMARE
                    | AbilityId::FIENDS_GRIP
                    | AbilityId::SPECTRAL_DAGGER
                    | AbilityId::SHADOW_STEP
                    | AbilityId::REALITY
            )
        {
            view.range = Some(self.ability_cast_range(entity, ability.id, ability.level, false));
        }
        self.project_familiar_command(entity, &mut view);
        let edda_extended = ability.level == 5 && book.edda_level(ability.id) != 0;
        self.project_cast_range(entity, ability, &mut view, edda_extended);
        let levels = self.scepter_ability_levels(entity, ability.id);
        if levels > 0 {
            view.level = Some(ability.level + levels);
            view.max_level += levels;
        }
        view
    }

    fn project_cast_range(
        &self,
        entity: Entity,
        ability: &crate::game::AbilityState,
        view: &mut AbilityView,
        edda_extended: bool,
    ) {
        if let Some(range) = self.ad_cast_range_override(ability.id) {
            view.range = Some(range);
        } else if ability.id == AbilityId::DEAD_SHOT
            || edda_extended
            || (dotaoss_core::NeutralAbility::of(ability.id).is_some()
                && dotaoss_core::ability_def(ability.id).is_some_and(|def| {
                    matches!(def.cast_range, dotaoss_core::CastRange::Levels(_))
                }))
        {
            view.range = Some(self.ability_cast_range(entity, ability.id, ability.level, false));
        }
    }

    /// Notes the bar this tick's views show of every book laid out on the fly
    /// (a drafted kit's, or one whose buttons come and go: Return beside X
    /// Marks the Spot, Release beside Ice Blast, Toss Tree beside Tree Grab).
    /// Its buttons are numbered as they stand, so a bar that moved since a
    /// view answers a press given on that view with another spell; the tick
    /// it moved lets the admission refuse such a press instead.
    pub(crate) fn note_ability_bars(&mut self) {
        let mut shown = std::mem::take(&mut self.ability_bar_scratch);
        let mut moved = Vec::new();
        for (unit, book) in self.abilities.iter() {
            if !self.entities.contains(unit)
                || book.explicit_hud().is_some()
                || !(self.drafted_kits.enabled || has_contextual_hud(book))
            {
                continue;
            }
            self.visible_ability_slots_into(unit, book, &mut shown);
            let mut bar: crate::game::HudSlots =
                [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
            for (button, &index) in bar.iter_mut().zip(shown.iter()) {
                *button = u8::try_from(index).ok();
            }
            if book.shown_bar() != Some(&bar) {
                moved.push((unit, bar));
            }
        }
        self.ability_bar_scratch = shown;
        for (unit, bar) in moved {
            if let Some(book) = self.abilities.get_mut_untracked(unit) {
                book.note_shown_bar(bar, self.tick);
            }
        }
    }

    pub(crate) fn visible_ability_slots_into(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        shown: &mut Vec<usize>,
    ) {
        shown.clear();
        if let Some(entries) = book.hud_entries() {
            shown.extend(entries.flatten().map(|(index, _)| index));
            return;
        }
        self.native_visible_ability_slots(entity, book, true, shown);
    }

    pub(crate) fn visible_ability_slots(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
    ) -> Vec<usize> {
        let mut shown = Vec::new();
        self.visible_ability_slots_into(entity, book, &mut shown);
        shown
    }

    fn native_visible_ability_slots(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        own_side: bool,
        shown: &mut Vec<usize>,
    ) {
        shown.clear();
        shown.extend(
            book.slots
                .iter()
                .enumerate()
                .filter_map(|(index, ability)| {
                    self.slot_shown_for_mode(entity, ability, own_side)
                        .then_some(index)
                }),
        );
        if !self.drafted_kits.enabled
            && has_contextual_hud(book)
            && let Some(data) = self
                .hero
                .get(entity)
                .and_then(|hero| dotaoss_core::hero_data(*hero))
        {
            shown.sort_by_key(|&index| {
                let id = book.slots[index].id;
                let id = Self::souvenir_script_ability(id);
                let key = dotaoss_core::ability_def(id).map(|def| def.key);
                data.abilities
                    .iter()
                    .position(|held| Some(*held) == key)
                    .unwrap_or(usize::MAX)
            });
        }
        let ability = |index: usize| &book.slots[index];
        if own_side
            && self.is_burrowed(entity)
            && let Some(button) = shown
                .iter_mut()
                .find(|index| ability(**index).id == AbilityId::BURROW)
            && let Some(exit) = book.slots.iter().position(|held| {
                Some(held.id) == contextual_sub(AbilityId::BURROW) && held.level > 0
            })
        {
            *button = exit;
        }
        self.trim_visible_ability_slots(entity, book, shown);
        if own_side
            && self.can_recall_chakram(entity)
            && let Some(chakram) = shown
                .iter_mut()
                .find(|index| ability(**index).id == AbilityId::CHAKRAM)
            && let Some(recall) = book
                .slots
                .iter()
                .position(|held| Some(held.id) == contextual_sub(AbilityId::CHAKRAM))
        {
            *chakram = recall;
        }
    }

    fn trim_visible_ability_slots(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        shown: &mut Vec<usize>,
    ) {
        let ability = |index: usize| &book.slots[index];
        let cap = dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
        for _ in 0..shown.len().saturating_sub(cap) {
            if let Some(pos) = shown
                .iter()
                .rposition(|&index| can_drop_hud_slot(ability(index).id))
            {
                shown.remove(pos);
            } else if let Some((cancel, parent)) =
                shown.iter().enumerate().find_map(|(at, &index)| {
                    crate::game::ability_draft::ad_cancelled_parent(ability(index).id)
                        .map(|parent| (at, parent))
                })
            {
                let replacement = shown.remove(cancel);
                if let Some(parent) = shown.iter_mut().find(|index| ability(**index).id == parent) {
                    *parent = replacement;
                }
            } else if let Some(pos) = self.compact_spirits_slots(entity, book, shown) {
                shown.remove(pos);
            } else if self.drafted_kits.enabled
                && let Some(pos) = shown
                    .iter()
                    .rposition(|&index| !is_unlocked_ad_extra(ability(index)))
            {
                shown.remove(pos);
            } else {
                shown.pop();
            }
        }
    }

    fn project_familiar_command(&self, unit: Entity, view: &mut AbilityView) {
        if !view.on {
            return;
        }
        match view.id {
            AbilityId::STONE_FORM_SELF_CAST => view.aim = dotaoss_proto::Aim::Point,
            AbilityId::SUMMON_FAMILIARS => {
                view.cooldown_left = Ticks::new(self.familiar_recall_cooldown(unit));
            }
            _ => {}
        }
    }

    // A crowded draft has one radius control. It offers the opposite direction
    // while moving and points inwards once the maximum radius is reached.
    fn compact_spirits_slots(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        shown: &mut [usize],
    ) -> Option<usize> {
        let inward = shown
            .iter()
            .position(|&index| book.slots[index].id == AbilityId::WISP_SPIRITS_IN)?;
        let outward = shown
            .iter()
            .position(|&index| book.slots[index].id == AbilityId::WISP_SPIRITS_OUT)?;
        if self.wisp_spirits_offer_outward(entity) {
            shown[inward] = shown[outward];
        }
        Some(outward)
    }

    /// Orders for Tree Throw and Sharpshooter Release use the same numbering as the view.
    /// The queue keeps book indices so a linked slot appearing or disappearing cannot retarget it.
    pub(crate) fn map_world_ability_order(
        &self,
        entity: Entity,
        mut order: crate::game::WorldOrder,
        to_book: bool,
    ) -> Option<crate::game::WorldOrder> {
        match &mut order {
            crate::game::WorldOrder::Unit(unit_order) => {
                *unit_order = self.map_resolved_ability_order(entity, *unit_order, to_book)?;
                Some(order)
            }
            crate::game::WorldOrder::Cheat(cheat) => {
                if let dotaoss_proto::Cheat::LearnAbility { slot } = cheat.as_mut() {
                    let mapped_u8 =
                        self.map_ability_slot_index(entity, slot.index(), false, false, to_book)?;
                    *slot = dotaoss_proto::AbilityListIndex::new(mapped_u8)?;
                }
                Some(order)
            }
            crate::game::WorldOrder::Seat(_) => Some(order),
        }
    }

    pub(crate) fn map_resolved_ability_order(
        &self,
        entity: Entity,
        mut order: crate::game::ResolvedOrder,
        to_book: bool,
    ) -> Option<crate::game::ResolvedOrder> {
        let casting = matches!(order, crate::game::ResolvedOrder::Cast { .. });
        let unit_target_cast = matches!(
            order,
            crate::game::ResolvedOrder::Cast {
                target: dotaoss_proto::Target::Unit(_),
                ..
            }
        );
        let Some(slot) = order.ability_slot_mut() else {
            return Some(order);
        };
        let mapped_u8 =
            self.map_ability_slot_index(entity, slot.index(), casting, unit_target_cast, to_book)?;
        *slot = crate::game::BookSlot::new(mapped_u8);
        Some(order)
    }

    fn map_ability_slot_index(
        &self,
        entity: Entity,
        slot_index: u8,
        casting: bool,
        unit_target_cast: bool,
        to_book: bool,
    ) -> Option<u8> {
        let Some(book) = self.abilities.get(entity) else {
            return Some(slot_index);
        };
        let index = usize::from(slot_index);
        let mapped = if let Some(hud) = book.explicit_hud() {
            if to_book {
                usize::from((*hud.get(index)?)?)
            } else {
                hud.iter().position(|&entry| entry == Some(slot_index))?
            }
        } else if self.drafted_kits.enabled
            || has_contextual_hud(book)
            || has_hidden_before_shown(book)
        {
            self.map_contextual_hud(entity, book, index, casting, to_book)?
        } else {
            index
        };
        let mapped =
            Self::remap_courier_transfer_slot(book, index, mapped, to_book, unit_target_cast);
        u8::try_from(mapped).ok()
    }

    fn map_contextual_hud(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        index: usize,
        casting: bool,
        to_book: bool,
    ) -> Option<usize> {
        let shown = self.visible_ability_slots(entity, book);
        if to_book {
            let index = *shown.get(index)?;
            if casting {
                Some(self.contextual_ability(entity, book, index).0)
            } else {
                Some(index)
            }
        } else {
            // An ability the bar shows on its own is that button, ahead of a stand-in for it.
            if let Some(own) = shown.iter().position(|&at| at == index) {
                return Some(own);
            }
            if casting
                && let Some(active) = shown
                    .iter()
                    .position(|&at| self.contextual_ability(entity, book, at).0 == index)
            {
                return Some(active);
            }
            shown.iter().enumerate().position(|(shown_pos, &at)| {
                let held = &book.slots[at];
                casting
                    && book.slot(index).is_some_and(|action| {
                        crate::game::LARGO_SONGS
                            .iter()
                            .position(|&song| song == action.id)
                            == Some(shown_pos)
                            || contextual_sub(held.id) == Some(action.id)
                            || Self::ad_contextual_hud_pair(held.id, action.id)
                            || matches!(
                                (held.id, action.id),
                                (AbilityId::TIME_WALK, AbilityId::TIME_WALK_REVERSE)
                                    | (AbilityId::JETPACK, AbilityId::JETPACK_TOGGLE)
                                    | (AbilityId::SPIRIT_FORM, AbilityId::SOLAR_BIND)
                                    | (AbilityId::WISP_SPIRITS_IN, AbilityId::WISP_SPIRITS_OUT)
                                    | (AbilityId::WISP_SPIRITS_OUT, AbilityId::WISP_SPIRITS_IN)
                            )
                    })
            })
        }
    }

    #[cfg(test)]
    pub(crate) fn book_order(
        &self,
        unit: Entity,
        order: Order,
    ) -> Option<crate::game::ResolvedOrder> {
        self.map_resolved_ability_order(unit, crate::game::ResolvedOrder::from_hud(order), true)
    }

    pub(super) fn linked_command_active(&self, entity: Entity, id: AbilityId) -> bool {
        match id {
            AbilityId::FREEZING_FIELD_STOP => self.has_freezing_field(entity),
            AbilityId::NOTHL_PROJECTION_END => self.is_in_nothl_projection(entity),
            AbilityId::ILLUMINATE_END => self.has_active_illuminate_charge(entity),
            AbilityId::SOLAR_BIND => self.has_spirit_form(entity),
            AbilityId::MOVE_SPIRIT => self.can_move_astral_spirit(entity),
            AbilityId::RETURN_SPIRIT => self.astral_spirit_can_command(entity),
            AbilityId::TAME_THE_BEASTS_CRACK => self.is_channeling_tame_the_beasts(entity),
            AbilityId::LARGO_SONG_FIGHT_SONG
            | AbilityId::LARGO_SONG_DOUBLE_TIME
            | AbilityId::LARGO_SONG_GOOD_VIBRATIONS => self.is_in_amphibian_rhapsody(entity),
            AbilityId::WISP_TETHER_BREAK => self.is_wisp_tethered(entity),
            AbilityId::TEMPEST_DOUBLE => !self.is_tempest_double(entity),
            _ => true,
        }
    }

    pub(crate) fn ability_slot_available(
        &self,
        entity: Entity,
        held: crate::game::AbilityState,
    ) -> bool {
        match held.id {
            AbilityId::REACTIVE_TAZER_STOP => self.has_active_reactive_tazer(entity),
            AbilityId::FOCUSED_DETONATE => self.has_planted_mad_barrel(entity),
            AbilityId::ILLUMINATE_END => self.has_active_illuminate_charge(entity),
            AbilityId::SOLAR_BIND => self.has_spirit_form(entity),
            AbilityId::MOVE_SPIRIT => self.can_move_astral_spirit(entity),
            AbilityId::RETURN_SPIRIT => self.astral_spirit_can_command(entity),
            AbilityId::TAME_THE_BEASTS_CRACK => self.is_channeling_tame_the_beasts(entity),
            AbilityId::LARGO_SONG_FIGHT_SONG
            | AbilityId::LARGO_SONG_DOUBLE_TIME
            | AbilityId::LARGO_SONG_GOOD_VIBRATIONS => self.is_in_amphibian_rhapsody(entity),
            AbilityId::WISP_TETHER_BREAK => self.is_wisp_tethered(entity),
            AbilityId::DIVIDED_WE_STAND => self.has_shard(entity),
            AbilityId::FLING_RELEASE => self.fling_hold_of(entity).is_some(),
            _ => true,
        }
    }

    /// The casting ability in a shared slot. Its original ability still owns the learn index.
    pub(crate) fn contextual_ability<'a>(
        &self,
        entity: Entity,
        book: &'a crate::game::AbilityBook,
        index: usize,
    ) -> (usize, &'a crate::game::AbilityState) {
        let original = &book.slots[index];
        if self.is_in_amphibian_rhapsody(entity) {
            let song = if self.drafted_kits.enabled {
                (index < 3 && original.id != AbilityId::AMPHIBIAN_RHAPSODY)
                    .then(|| crate::game::LARGO_SONGS[index])
            } else {
                contextual_sub(original.id).filter(|&action| Self::is_largo_song(action))
            };
            if let Some(song) = song
                && let Some(found) = book
                    .slots
                    .iter()
                    .enumerate()
                    .find(|(_, held)| held.id == song && held.level > 0)
            {
                return found;
            }
        }
        if original.id == AbilityId::JETPACK
            && self.drafted_kits.enabled
            && self.wears_effect(entity, dotaoss_proto::EffectId::JETPACK)
            && let Some(toggle) = book
                .slots
                .iter()
                .enumerate()
                .find(|(_, slot)| slot.id == AbilityId::JETPACK_TOGGLE && slot.level > 0)
        {
            return toggle;
        }
        if self.drafted_kits.enabled
            && original.id == AbilityId::TIME_WALK
            && self.has_scepter(entity)
            && self.has_effect(entity, dotaoss_proto::EffectId::TIME_WALK_REVERSE_READY)
            && let Some(reverse) = book
                .slots
                .iter()
                .enumerate()
                .find(|(_, slot)| slot.id == AbilityId::TIME_WALK_REVERSE && slot.level > 0)
        {
            return reverse;
        }
        if original.id == AbilityId::SONG_OF_THE_SIREN
            && let Some(cancel) = self.song_cancel_slot(entity)
        {
            return (cancel.0, &book.slots[cancel.0]);
        }
        let Some(replacement) = self.contextual_replacement(entity, original) else {
            return (index, original);
        };
        book.slots
            .iter()
            .enumerate()
            .find(|(_, held)| held.id == replacement && held.level > 0)
            .unwrap_or((index, original))
    }

    /// The action that stands on the button of `original` now, if one does.
    fn contextual_replacement(
        &self,
        entity: Entity,
        original: &crate::game::AbilityState,
    ) -> Option<AbilityId> {
        if let Some(replacement) = self.ad_contextual_replacement(entity, original.id) {
            return Some(replacement);
        }
        let replacement = match original.id {
            AbilityId::NOTHL_PROJECTION
                if self.drafted_kits.enabled && self.is_in_nothl_projection(entity) =>
            {
                AbilityId::NOTHL_PROJECTION_END
            }
            AbilityId::UNTOUCHABLE if self.drafted_kits.enabled && self.has_shard(entity) => {
                AbilityId::BUNNY_HOP
            }
            AbilityId::SPIRIT_FORM if self.drafted_kits.enabled && self.has_spirit_form(entity) => {
                AbilityId::SOLAR_BIND
            }
            _ => {
                return contextual_sub(original.id)
                    .filter(|&sub| self.offers_contextual_sub(entity, original, sub));
            }
        };
        Some(replacement)
    }

    /// Whether the state that puts `sub` on the button of `original` holds now.
    fn offers_contextual_sub(
        &self,
        entity: Entity,
        original: &crate::game::AbilityState,
        sub: AbilityId,
    ) -> bool {
        match sub {
            AbilityId::FOCUSED_DETONATE => self.has_planted_mad_barrel(entity),
            AbilityId::ILLUMINATE_END => self.has_active_illuminate_charge(entity),
            AbilityId::PRIMAL_SPRING_EARLY => self.is_channeling_primal_spring(entity),
            AbilityId::REACTIVE_TAZER_STOP => self.has_active_reactive_tazer(entity),
            AbilityId::RETURN_SPIRIT => self.has_active_astral_spirit(entity),
            AbilityId::TAME_THE_BEASTS_CRACK => self.is_channeling_tame_the_beasts(entity),
            AbilityId::TRANSFIGURATION => self.has_wukong_arena(entity),
            AbilityId::UNTRANSFORM => self.is_mischief_active(entity),
            AbilityId::WHIRLING_AXES_MELEE => {
                self.is_troll_melee(entity)
                    || (original.auto_cast
                        && !self.has_ability_slot(entity, AbilityId::SWITCH_STANCE))
            }
            AbilityId::WISP_TETHER_BREAK => self.is_wisp_tethered(entity),
            // Chakram's return and Unburrow are laid out with the bar itself, and the songs and
            // the Song's cancel are found before this.
            _ => false,
        }
    }

    /// Everything showing on one entity: its active modifiers but those Dota
    /// hides, each with who put it on, while the viewer's units carry that
    /// one, and with what. One a Break disables shows a count of zero, as
    /// Dota's HUD shows a broken aura's icon.
    fn effects_on(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        effects: &mut Vec<EffectView>,
        barriers: &mut Vec<dotaoss_proto::BarrierView>,
    ) {
        effects.clear();
        barriers.clear();
        let spell_immune = self
            .stats
            .get(entity)
            .is_some_and(|stats| stats.spell_immune);
        let debuff_immune = self.is_debuff_immune(entity);
        let journey = self
            .lairs
            .iter()
            .find(|l| l.unit == Some(entity))
            .and_then(|l| l.journey)
            .map(|j| j.modifier(entity));
        let visible = self
            .modifiers
            .get(entity)
            .into_iter()
            .flat_map(|on_it| on_it.active())
            .chain(journey.iter())
            .filter(|held| !held.kind.seal_slow_suppressed(spell_immune));
        for held in visible {
            let id = held.effect_id();
            if effect_def(id).is_some_and(|def| {
                def.hidden
                    || viewer.is_some_and(|team| {
                        !def.audience
                            .includes(team, self.team.get(entity).copied(), || {
                                crate::game::effect_caster_team(held, &self.team, &self.entities)
                            })
                            && !dotaoss_core::disclosure::public_illusion_effect(id, held.inflictor)
                    })
            }) || (dotaoss_core::control::is_taunt_effect(id)
                && Self::kind_taunts(held.kind)
                && self.taunt_source(held, debuff_immune).is_none())
            {
                continue;
            }
            let mut effect = self.project_effect(viewer, held, id, debuff_immune);
            barriers.extend(self.barrier_of(entity, held));
            let count = match held.kind {
                dotaoss_core::ModifierKind::BoneChill { stacks, .. } => Some(u32::from(stacks)),
                kind => Self::decay_counter_strength(kind, self.modifiers.delta(held)),
            };
            if let Some(strength) = count {
                effect.stacks = Some(strength);
                if let Some(counter) = effects.iter_mut().find(|counter| counter.id == id) {
                    let stacks = counter.stacks.unwrap_or(0) + strength;
                    let controls = counter.effective_controls | effect.effective_controls;
                    if effect.ticks_left >= counter.ticks_left {
                        *counter = effect;
                    }
                    counter.stacks = Some(stacks);
                    counter.effective_controls = controls;
                    continue;
                }
            }
            effects.push(effect);
        }
        let absorb = dotaoss_proto::EffectId::REFRACTION_ABSORB;
        if let Some(first) = effects.iter().position(|effect| effect.id == absorb) {
            let mut count = 0;
            effects.retain(|effect| {
                if effect.id == absorb {
                    count += 1;
                    return count == 1;
                }
                true
            });
            effects[first].stacks = Some(count);
        }
        if let Some(push) = self.push.get(entity)
            && let Some(effect) = push.effect
        {
            effects.push(EffectView {
                id: effect,
                ticks_left: None,
                ticks_total: None,
                stacks: None,
                caster: Some(push.source)
                    .filter(|by| self.carried(viewer, *by))
                    .map(wire_id),
                inflictor: Some(push.inflictor),
                effective_controls: push.states().status_flags().bits & StatusFlags::CONTROLS,
            });
        }
        assert!(effects.len() <= dotaoss_core::rules::MAX_EFFECTS_PER_UNIT);
        if viewer.is_none() || self.own_to(viewer, entity) {
            barriers.extend(self.safety_bubble_barrier(entity));
        }
        assert!(barriers.len() <= dotaoss_proto::limits::MAX_BARRIERS_PER_UNIT);
    }

    /// The damage barrier `held` is on `entity`, told with the effect that shows it: a barrier
    /// is told to exactly the sides the effect behind it is, with the figures of its `stacks`.
    /// Nothing while it is spent.
    fn barrier_of(&self, entity: Entity, held: &crate::game::Modifier) -> Option<BarrierView> {
        let (kind, remaining, maximum) = match self.shared_barrier_of(entity, held) {
            Some((remaining, maximum)) => (dotaoss_core::BarrierKind::All, remaining, maximum),
            None => {
                let (kind, remaining) = held.barrier()?;
                (kind, remaining, self.modifiers.extra(held).barrier_maximum)
            }
        };
        (remaining > 0).then(|| BarrierView {
            kind: match kind {
                dotaoss_core::BarrierKind::Physical | dotaoss_core::BarrierKind::PhysicalAttack => {
                    dotaoss_proto::BarrierKind::Physical
                }
                dotaoss_core::BarrierKind::Magical => dotaoss_proto::BarrierKind::Magical,
                dotaoss_core::BarrierKind::All => dotaoss_proto::BarrierKind::All,
            },
            remaining: remaining as u32,
            maximum: maximum.max(remaining) as u32,
            effect: Some(held.effect_id()),
            inflictor: held.inflictor,
        })
    }

    fn project_effect(
        &self,
        viewer: Option<Team>,
        held: &crate::game::Modifier,
        id: dotaoss_proto::EffectId,
        bearer_immune: bool,
    ) -> EffectView {
        let (ticks_left, ticks_total) = effect_clock(held);
        EffectView {
            effective_controls: self.held_controls(held, bearer_immune),
            id,
            ticks_left,
            stacks: if self.disabled(held) {
                Some(0)
            } else {
                held.kind.stacks()
            },
            caster: held
                .source
                .filter(|&by| {
                    self.carried(viewer, by)
                        && (id != dotaoss_proto::EffectId::NAGA_EELSKIN || self.own_to(viewer, by))
                })
                .map(wire_id),
            inflictor: held
                .inflictor
                .or_else(|| fallback_effect_inflictor(held.kind)),
            ticks_total,
        }
    }

    /// Only the visible body's present animation stage and raw progress.
    fn action_phase_view(&self, entity: Entity) -> Option<dotaoss_proto::ActionPhaseView> {
        use dotaoss_proto::{ActionPhaseView, UnitActionPhase as Kind};
        let (phase, progress) = match self.action.get(entity)?.state {
            ActionState::Ready => return None,
            ActionState::Attack {
                phase: ActionPhase::Before { progress },
                ..
            } => (Kind::AttackWindup, progress),
            ActionState::Attack {
                phase: ActionPhase::During { progress } | ActionPhase::After { progress },
                ..
            } => (Kind::AttackBackswing, progress),
            ActionState::CastAbility { phase, .. } | ActionState::UseItem { phase, .. } => {
                match phase {
                    ActionPhase::Before { progress } => (Kind::CastPoint, progress),
                    ActionPhase::During { progress } => (Kind::Channel, progress),
                    ActionPhase::After { progress } => (Kind::CastBackswing, progress),
                }
            }
        };
        Some(ActionPhaseView {
            phase,
            elapsed: Ticks::new(progress),
        })
    }

    fn channel_view(&self, entity: Entity) -> Option<dotaoss_proto::ChannelView> {
        let ActionState::CastAbility {
            slot,
            phase: ActionPhase::During { progress },
            ..
        } = self.action.get(entity)?.state
        else {
            return None;
        };
        let ability = self.ability_in(entity, slot);
        let elapsed = progress / dotaoss_core::BEATS_PER_TICK;
        debug_assert!(
            elapsed <= dotaoss_core::max_channel_ticks(ability),
            "channel {ability:?} elapsed {elapsed} exceeds max_channel_ticks {}",
            dotaoss_core::max_channel_ticks(ability)
        );
        Some(dotaoss_proto::ChannelView {
            ability,
            elapsed: Ticks::new(elapsed),
        })
    }

    fn forced_view(&self, entity: Entity) -> Option<dotaoss_proto::ForcedView> {
        if let Some(view) = self
            .push
            .get(entity)
            .and_then(|push| push.forced_view(self.tick))
        {
            return Some(view);
        }
        // Cyclone (Eul's Scepter / Wind Waker) vertical lift arc (0..=250u).
        if let Some(held) = self
            .working_modifiers(entity)
            .find(|m| matches!(m.kind, ModifierKind::Cyclone { .. }))
        {
            const CYCLONE_HEIGHT: i32 = dotaoss_core::CYCLONE_FORCED_HEIGHT;
            debug_assert!(
                dotaoss_core::lifts_as_cyclone(held.effect_id()),
                "{:?} lifts as Cyclone but clients do not accept it as a Cyclone lift",
                held.effect_id()
            );
            let total = held.ticks_total.unwrap_or(1).max(1);
            let left = held.ticks_left.unwrap_or(0).min(total);
            if left > 0 {
                let elapsed = total.saturating_sub(left).max(1);
                let ramp = (total / 4).clamp(1, 9);
                let progress = elapsed.min(left).min(ramp);
                let raw =
                    (i64::from(CYCLONE_HEIGHT) * i64::from(Fixed::ONE.raw) * i64::from(progress)
                        / i64::from(ramp))
                    .clamp(0, i32::MAX.into()) as i32;
                return Some(dotaoss_proto::ForcedView {
                    ability: AbilityId(0),
                    phase: dotaoss_proto::ForcedPhase::Airborne,
                    height: Fixed { raw },
                    inflictor: held.inflictor,
                });
            }
        }
        // Slark Pounce airborne leap arc (0..=125u).
        if let Some((dest, _)) = self
            .modifiers
            .get(entity)
            .and_then(crate::game::SlarkState::active_pounce)
            && let Some(pos) = self.pos(entity)
        {
            const POUNCE_HEIGHT: i32 = dotaoss_core::POUNCE_FORCED_HEIGHT;
            let total = i64::from(
                dotaoss_core::rules::units(if self.has_scepter(entity) {
                    self.talented(
                        entity,
                        dotaoss_core::rules::POUNCE_SCEPTER_DISTANCE_VALUE,
                        0,
                    )
                    .int()
                } else {
                    dotaoss_core::rules::POUNCE_DISTANCE
                })
                .raw,
            )
            .max(1);
            let dx = i64::from(dest.x.raw) - i64::from(pos.x.raw);
            let dy = i64::from(dest.y.raw) - i64::from(pos.y.raw);
            let rem =
                dotaoss_core::isqrt64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)))
                    .min(total);
            let done = (total - rem).max(1);
            let raw = (4
                * i128::from(POUNCE_HEIGHT)
                * i128::from(Fixed::ONE.raw)
                * i128::from(done)
                * i128::from(rem.max(1))
                / (i128::from(total) * i128::from(total)))
            .clamp(1, i128::from(POUNCE_HEIGHT) * i128::from(Fixed::ONE.raw))
                as i32;
            let ability = AbilityId::POUNCE;
            return Some(dotaoss_proto::ForcedView {
                ability,
                phase: dotaoss_proto::ForcedPhase::Airborne,
                height: Fixed { raw },
                inflictor: Some(dotaoss_proto::Inflictor::Ability(ability)),
            });
        }
        // Crystal Maiden Crystal Clone hop arc (0..=50u).
        if let Some(hop) = self
            .crystal_maiden
            .clone_hops
            .iter()
            .find(|h| h.unit == entity && h.step_done < h.total_ticks)
        {
            const CLONE_HOP_HEIGHT: i32 = dotaoss_core::CRYSTAL_CLONE_FORCED_HEIGHT;
            let span = i128::from(hop.total_ticks.max(1));
            let age = i128::from(hop.step_done.max(1)).min(span);
            let rem = (span - age).max(1);
            let raw = (4 * i128::from(CLONE_HOP_HEIGHT) * i128::from(Fixed::ONE.raw) * age * rem
                / (span * span))
                .clamp(1, i128::from(CLONE_HOP_HEIGHT) * i128::from(Fixed::ONE.raw))
                as i32;
            let ability = AbilityId::CRYSTAL_CLONE;
            return Some(dotaoss_proto::ForcedView {
                ability,
                phase: dotaoss_proto::ForcedPhase::Airborne,
                height: Fixed { raw },
                inflictor: Some(dotaoss_proto::Inflictor::Ability(ability)),
            });
        }
        None
    }

    /// The cast point an entity stands in: the ability it casts, none for
    /// an item, and the ticks before it goes off.
    fn cast_of(&self, entity: Entity) -> Option<CastView> {
        if let Some(held) = self.modifiers.get(entity).and_then(|mods| {
            mods.active()
                .find(|m| matches!(m.kind, ModifierKind::DelayedSpell { .. }))
        }) && let ModifierKind::DelayedSpell { ability, .. } = held.kind
        {
            return Some(CastView {
                ability: Some(ability.id()),
                goes_off_in: Ticks::new(held.ticks_left.unwrap_or(0)),
            });
        }
        let (ability, point, progress) = match self.action.get(entity)?.state {
            ActionState::CastAbility {
                slot,
                phase: ActionPhase::Before { progress },
                ..
            } => {
                let ability = self.ability_in(entity, slot);
                if ability == AbilityId::GLAIVES_OF_WISDOM {
                    let stats = self.stats.get(entity)?;
                    return Some(CastView {
                        ability: Some(ability),
                        goes_off_in: Ticks::new(phase_ticks_left(
                            stats.attack_point,
                            progress,
                            stats.attack_speed,
                        )),
                    });
                }
                if ability == dotaoss_proto::AbilityId::ARCANE_ORB {
                    let stats = self.stats.get(entity)?;
                    return Some(CastView {
                        ability: Some(ability),
                        goes_off_in: Ticks::new(phase_ticks_left(
                            stats.attack_point,
                            progress,
                            stats.attack_speed,
                        )),
                    });
                }
                let point = dotaoss_core::ability_def(ability).map_or(0, |def| {
                    self.base_ability_cast_point(entity, ability, def.point)
                });
                (Some(ability), point, progress)
            }
            ActionState::UseItem {
                slot,
                phase: ActionPhase::Before { progress },
                ..
            } => {
                let def = self.item_def_in(entity, usize::from(slot.index()));
                (None, def.map_or(0, |def| def.point), progress)
            }
            _ => return None,
        };
        let point = self.cast_point_of(entity, point);
        Some(CastView {
            ability,
            goes_off_in: Ticks::new(phase_ticks_left(
                point,
                progress,
                Fixed::from_int(rules::BASE_ATTACK_SPEED),
            )),
        })
    }

    /// Whether an entity has a toggle switched on right now: it wears a modifier it put on itself
    /// with that ability, one that lasts until it is switched off or its wearer dies. One that runs
    /// out by itself or stays through death is what the toggle has done: the heal Voodoo Restoration
    /// leaves its caster for a moment, the points Attribute Shift has moved.
    fn ability_on(&self, entity: Entity, id: dotaoss_proto::AbilityId) -> bool {
        if id == AbilityId::JETPACK_TOGGLE {
            return self.jetpack_flying(entity);
        }
        if id == dotaoss_proto::AbilityId::ARCTIC_BURN {
            return self.ability_is_toggle(entity, id) && self.is_arctic_burn_active(entity);
        }
        self.ability_is_toggle(entity, id)
            && self.modifiers.get(entity).is_some_and(|on_it| {
                on_it.active().any(|held| {
                    held.source == Some(entity)
                        && held.inflictor == Some(Inflictor::Ability(id))
                        && held.ticks_left.is_none()
                        && !effect_def(held.effect_id()).is_some_and(|def| def.kept_through_death)
                })
            })
    }

    /// The [`StatusFlags`] bits of a unit in `states` ([`World::unit_states`]): the controls and
    /// immunities its effects hold it in; what its stat block keeps of the states that change how it is
    /// seen, hit and moved, which shims of hero kinds still set there too; whether its modifiers slow it or
    /// hurt it over time; and whether it channels or casts.
    fn statuses_of(
        &self,
        entity: Entity,
        stats: &crate::game::Stats,
        states: dotaoss_core::State,
    ) -> u32 {
        use dotaoss_core::State;
        let held = states
            .without(
                State::ETHEREAL
                    .union(State::PHASED)
                    .union(State::INVULNERABLE)
                    .union(State::INVISIBLE)
                    .union(State::OUT_OF_GAME)
                    .union(State::HIDDEN_BODY)
                    .union(State::TRUESIGHT_IMMUNE)
                    .union(State::FLYING_MOVEMENT)
                    .union(State::FLYING_VISION),
            )
            .status_flags()
            .bits;
        let immune = self.is_debuff_immune(entity);
        let worn = self
            .modifiers
            .get(entity)
            .into_iter()
            .flat_map(|on_it| on_it.working(immune))
            .fold(0, |bits, held| bits | held.kind.wears_down());
        let mut bits = held | worn;
        // A forced motion's own states (phased, and a stun only where the motion is pinned to stun),
        // plus any cast-point windup states declared on the ability.
        bits |= self
            .motion_states(entity)
            .union(self.cast_windup_states(entity))
            .status_flags()
            .bits;
        // The hero others stand in for, as the Brewlings do in Primal Split: its own body is concealed
        // and held in a stun.
        let replaced = self.specialist_substituted(entity);
        // Concealment and invisibility both hide a unit from sight. Only invisibility sets the bit.
        let concealed = replaced || states.contains(State::CONCEALED);
        let invisible = stats.hides && (!concealed || states.contains(State::INVISIBLE));
        for (set, flag) in [
            (invisible, StatusFlags::INVISIBLE),
            (replaced, StatusFlags::STUNNED),
            (stats.invulnerable, StatusFlags::INVULNERABLE),
            (stats.song_sleep_only, StatusFlags::SONG_SLEEP_ONLY),
            (stats.spell_immune, StatusFlags::MAGIC_IMMUNE),
            (self.is_channelling(entity), StatusFlags::CHANNELLING),
            (self.cast_of(entity).is_some(), StatusFlags::CASTING),
            (self.disarmed(entity), StatusFlags::DISARMED),
            (stats.ethereal, StatusFlags::ETHEREAL),
            (stats.phased, StatusFlags::PHASED),
            (
                stats.flies || stats.unobstructed_movement,
                StatusFlags::FLYING_MOVEMENT,
            ),
            (stats.flying_vision, StatusFlags::FLYING_VISION),
            (self.is_untargetable(entity), StatusFlags::UNTARGETABLE),
            (stats.out_of_world, StatusFlags::OUT_OF_GAME),
            (stats.true_sight_immune, StatusFlags::TRUESIGHT_IMMUNE),
            (stats.hidden_body, StatusFlags::HIDDEN_BODY),
        ] {
            if set {
                bits |= flag;
            }
        }
        bits
    }
}

/// An effect's time left and full length as clients accept them: both or
/// neither, and never more left than the full length. Whatever lengthens a held
/// modifier raises its full length with it: an extension or a pause through
/// [`Modifier::prolong`](crate::game::Modifier::prolong), a refresh by setting
/// both. The widening below only keeps a view publishable should a new path
/// forget that; tests assert it never has to.
fn effect_clock(held: &crate::game::Modifier) -> (Option<Ticks>, Option<Ticks>) {
    debug_assert!(
        held.ticks_left.is_none()
            || matches!(
                (held.ticks_left.get(), held.ticks_total.get()),
                (Some(left), Some(total)) if left <= total
            ),
        "{:?} has more time left than its full length: {held:?}",
        held.effect_id(),
    );
    let Some(left) = held.ticks_left.get() else {
        return (None, None);
    };
    (
        Some(Ticks::new(left)),
        Some(Ticks::new(held.ticks_total.unwrap_or(left).max(left))),
    )
}

/// A per-tick regeneration as points per second.
fn per_second_view(per_tick: Fixed) -> Fixed {
    Fixed {
        raw: per_tick.raw.saturating_mul(rules::TICKS_PER_SECOND as i32),
    }
}

#[cfg(test)]
mod tether_tests {
    use super::*;
    use dotaoss_proto::Vec2;

    fn visible_entry(head_x: i32) -> TetherSpan {
        let head = Vec2::from_ints(head_x, 0);
        let spans = visible_tether_spans(Vec2::from_ints(-96, 0), head, false, true, |spot| {
            spot.x >= Fixed::from_int(4)
        });
        let [span] = spans.as_slice() else {
            panic!("expected one continuous visible span at {head_x}: {spans:?}");
        };
        assert!(span.reaches_head);
        assert!(!span.reaches_source);
        assert_eq!(span.end, head);
        *span
    }

    #[test]
    fn the_fog_endpoint_stays_put_as_the_outbound_head_crosses_a_cell() {
        let before = visible_entry(60);
        let after = visible_entry(68);
        let length_change = (after.end.x - after.start.x) - (before.end.x - before.start.x);
        assert_eq!(
            (before.start.x, after.start.x, length_change),
            (Fixed::from_int(4), Fixed::from_int(4), Fixed::from_int(8)),
            "the chain should extend only by the head's travel"
        );
    }

    #[test]
    fn the_fog_endpoint_stays_put_as_the_returning_head_crosses_a_cell() {
        let before = visible_entry(68);
        let after = visible_entry(60);
        let length_change = (after.end.x - after.start.x) - (before.end.x - before.start.x);
        assert_eq!(
            (before.start.x, after.start.x, length_change),
            (Fixed::from_int(4), Fixed::from_int(4), Fixed::from_int(-8)),
            "the chain should retract only by the head's travel"
        );
    }

    #[test]
    fn a_throw_into_fog_keeps_its_chain_up_to_the_visible_edge() {
        let source = Vec2::from_ints(-96, 0);
        let edge = Vec2::from_ints(4, 0);
        let sees_point = |spot: Vec2| spot.x <= edge.x;
        let mut ends = Vec::new();
        for head_x in [0, 8, 60, 68, 60, 8, 0] {
            let head = Vec2::from_ints(head_x, 0);
            let spans = visible_tether_spans(source, head, true, sees_point(head), sees_point);
            let [span] = spans.as_slice() else {
                panic!("expected one continuous visible span at {head_x}: {spans:?}");
            };
            assert_eq!(span.start, source);
            assert!(span.reaches_source);
            assert_eq!(span.reaches_head, sees_point(head));
            assert!(sees_point(span.end));
            ends.push(span.end.x);
        }
        assert_eq!(
            ends,
            [0, 4, 4, 4, 4, 4, 0].map(Fixed::from_int),
            "the chain ends where sight runs out"
        );
    }

    #[test]
    fn the_visible_suffix_of_the_heads_first_cell_keeps_its_chain() {
        let head = Vec2::from_ints(8, 0);
        for source_x in [-96, 1] {
            let spans =
                visible_tether_spans(Vec2::from_ints(source_x, 0), head, false, true, |spot| {
                    spot.x >= Fixed::from_int(4)
                });
            let [span] = spans.as_slice() else {
                panic!("the visible head lost the four visible units behind it: {spans:?}")
            };
            assert!(span.reaches_head);
            assert_eq!(span.end, head);
            assert!(span.start.x >= Fixed::from_int(4));
            assert!(span.start.x < Fixed::from_int(4) + Fixed::from_ratio(1, 100));
        }
        let invisible = visible_tether_spans(Vec2::from_ints(1, 0), head, false, true, |_| true);
        assert!(
            invisible.is_empty(),
            "do not disclose an invisible source on lit ground"
        );
    }
}

/// A view tells of the ground the side sees as the view is projected, worked out live:
/// the witnesses of the tick's sight pass (`World::sight_reaches_point`) are older and
/// fewer. These pin where the two part, for a zone of the other side.
#[cfg(test)]
mod ground_sight_tests {
    use super::*;
    use crate::game::GroundZone;
    use crate::game::tests::support::{match_hero, run, thinking_creep_of};

    use dotaoss_proto::Vec2;

    /// A world just past its tick's sight pass, with a Dire zone in Radiant's fog by a Dire
    /// creep, the Radiant hero, and where the zone lies.
    fn a_zone_in_the_fog() -> (World, Entity, Vec2) {
        let (mut world, hero) = match_hero();
        let at = world.map.fountains[1];
        let creep = thinking_creep_of(&mut world, Team::Dire, at);
        world.spawn_ground_zone(GroundZone {
            period: Some(dotaoss_proto::Period::SECOND),
            next_tick_in: 30,
            heroes_only: true,
            ..GroundZone::new(creep, Team::Dire, AbilityId::MACROPYRE, at, 300, 600)
        });
        run(&mut world, 1);
        let home = world.pos(hero).expect("a hero stands");
        assert!(
            world.sight_reaches_point(Team::Radiant, home),
            "the pass saw what stood in sight"
        );
        assert!(
            !radiant_shown_the_zone(&world),
            "the zone starts in Radiant's fog"
        );
        (world, hero, at)
    }

    fn radiant_shown_the_zone(world: &World) -> bool {
        world
            .view(Team::Radiant)
            .ground_zones
            .iter()
            .any(|zone| zone.team == Team::Dire)
    }

    #[test]
    fn a_zone_lit_by_sight_given_after_the_sight_pass_is_shown() {
        let (mut world, _, at) = a_zone_in_the_fog();
        world.add_fow_viewer(Team::Radiant, at, 500, 30);
        assert!(
            !world.sight_reaches_point(Team::Radiant, at),
            "the pass never saw it"
        );
        assert!(radiant_shown_the_zone(&world));
    }

    #[test]
    fn a_zone_beside_a_hero_moved_after_the_sight_pass_is_shown() {
        let (mut world, hero, at) = a_zone_in_the_fog();
        world.transform.get_mut(hero).expect("a hero stands").pos = at;
        assert!(
            !world.sight_reaches_point(Team::Radiant, at),
            "the pass never saw it"
        );
        assert!(radiant_shown_the_zone(&world));
    }

    #[test]
    fn a_zone_in_the_fog_is_shown_once_a_win_lifts_it() {
        let (mut world, _, at) = a_zone_in_the_fog();
        world.winner = Some(Team::Radiant);
        assert!(
            !world.sight_reaches_point(Team::Radiant, at),
            "the pass never saw it"
        );
        assert!(radiant_shown_the_zone(&world));
    }

    #[test]
    fn a_zone_the_other_side_sees_is_shown_under_all_vision() {
        let (mut world, _, at) = a_zone_in_the_fog();
        world.all_vision = true;
        assert!(
            !world.sight_reaches_point(Team::Radiant, at),
            "Radiant's eyes miss it"
        );
        assert!(radiant_shown_the_zone(&world));
    }

    #[test]
    fn bound_entities_clears_aggro_engaged_and_prunes_deny_issuers_on_truncation() {
        let (world, hero) = match_hero();
        let mut view = world.view(Team::Radiant);
        let template = view.units[0].clone();
        let hero_id = wire_id(hero);
        let kept_ally = dotaoss_proto::EntityId::new(90_000, 1);
        let dropped_target = dotaoss_proto::EntityId::new(90_001, 1);
        let dropped_issuer = dotaoss_proto::EntityId::new(90_002, 1);

        // Build > MAX_VIEW_UNITS so `bound_entities` trims lower-priority neutral creeps.
        view.units.clear();
        let mut hero_unit = UnitView {
            id: hero_id,
            kind: UnitKind::Hero,
            team: Team::Radiant,
            deny: Some(dotaoss_proto::DenyEligibility::Only(vec![
                kept_ally,
                dropped_issuer,
            ])),
            ..template.clone()
        };
        let kept_ally_unit = UnitView {
            id: kept_ally,
            kind: UnitKind::Hero,
            team: Team::Radiant,
            deny: Some(dotaoss_proto::DenyEligibility::Only(vec![dropped_issuer])),
            ..template.clone()
        };
        hero_unit.deny = Some(dotaoss_proto::DenyEligibility::Only(vec![
            kept_ally,
            dropped_issuer,
        ]));
        view.units.push(hero_unit);
        view.units.push(kept_ally_unit);
        view.units.push(UnitView {
            id: dropped_target,
            kind: UnitKind::CreepNeutral,
            team: Team::Neutral,
            ..template.clone()
        });
        view.units.push(UnitView {
            id: dropped_issuer,
            kind: UnitKind::CreepNeutral,
            team: Team::Neutral,
            ..template.clone()
        });
        for extra in 0..(dotaoss_proto::limits::MAX_VIEW_UNITS + 4) {
            view.units.push(UnitView {
                id: dotaoss_proto::EntityId::new(100_000 + extra as u32, 1),
                kind: UnitKind::CreepMelee,
                team: Team::Radiant,
                ..template.clone()
            });
        }
        view.units.sort_by_key(|u| u.id);

        view.aggro = vec![AggroView {
            unit: hero_id,
            target: Some(dropped_target),
            swing: None,
            returning: false,
            held_for: Some(Ticks::new(15)),
            draw_wait: None,
            engaged: true,
            aggressive: false,
            chasing: false,
        }];

        bound_entities(Some(Team::Radiant), &mut view, &mut Vec::new());

        assert!(view.unit(dropped_target).is_none());
        assert!(view.unit(dropped_issuer).is_none());
        assert!(references_are_carried(&view));

        // S06-36: truncated aggro target clears `engaged` alongside `target` and `held_for`.
        let aggro = view
            .aggro
            .iter()
            .find(|a| a.unit == hero_id)
            .expect("hero aggro kept");
        assert_eq!(aggro.target, None);
        assert_eq!(aggro.held_for, None);
        assert!(!aggro.engaged);

        // S10-45: truncated deny issuers are pruned; empty `Only` collapses to `None`.
        assert_eq!(
            view.unit(hero_id).unwrap().deny,
            Some(dotaoss_proto::DenyEligibility::Only(vec![kept_ally]))
        );
        assert_eq!(view.unit(kept_ally).unwrap().deny, None);
    }

    #[test]
    fn deny_eligibility_scan_covers_creeps_feast_and_pierce_the_veil() {
        let mut world = World::new();
        let spot = dotaoss_proto::Vec2::from_ints(5000, 5000);
        let ls = world.spawn_hero(
            Team::Radiant,
            spot,
            dotaoss_proto::SlotId::of::<0>(),
            dotaoss_proto::HeroId::LIFE_STEALER,
        );
        let muerta = world.spawn_hero(
            Team::Radiant,
            spot + dotaoss_proto::Vec2::from_ints(120, 0),
            dotaoss_proto::SlotId::of::<1>(),
            dotaoss_proto::HeroId::MUERTA,
        );
        let creep = world.spawn_unit(
            &dotaoss_core::MELEE_CREEP,
            Team::Radiant,
            spot + dotaoss_proto::Vec2::from_ints(200, 0),
        );
        let tower = world.spawn_building(
            dotaoss_core::tower_def(1),
            Team::Radiant,
            spot + dotaoss_proto::Vec2::from_ints(300, 0),
            crate::game::Place::Tower { lane: 1, tier: 1 },
        );
        world.settle();

        // Full-HP creep: not deniable.
        let mut view = WorldView::default();
        let mut scratch = ProjectScratch::default();
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(view.unit(wire_id(creep)).unwrap().deny, None);
        assert_eq!(view.unit(wire_id(tower)).unwrap().deny, None);

        // Full-HP creep targeted by Enchantress Little Friends: only the ordered ally may attack.
        world
            .enchantress
            .little_friends
            .push(crate::game::LittleFriendOrder {
                owner: muerta,
                creep: ls,
                target: creep,
                until_tick: 30,
                last_seen: None,
            });
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(
            view.unit(wire_id(creep)).unwrap().deny,
            Some(dotaoss_proto::DenyEligibility::Only(vec![wire_id(ls)]))
        );
        world.enchantress.little_friends.clear();

        // Creep below 50% HP: any ally may deny.
        let max_hp = world.stats.get(creep).unwrap().max_hp;
        world.health.get_mut(creep).unwrap().hp = max_hp * Fixed::from_ratio(40, 100);
        world.settle();
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(
            view.unit(wire_id(creep)).unwrap().deny,
            Some(dotaoss_proto::DenyEligibility::AnyAlly)
        );

        // Tower below 10% HP while Muerta wears Pierce the Veil: only non-restricted allies may deny.
        let tower_max = world.stats.get(tower).unwrap().max_hp;
        world.health.get_mut(tower).unwrap().hp = tower_max * Fixed::from_ratio(5, 100);
        world.put_modifier(
            muerta,
            crate::game::Modifier::from_delta(
                ModifierKind::state(
                    dotaoss_proto::EffectId::PIERCE_THE_VEIL,
                    dotaoss_core::ModFlags::NONE,
                ),
                Some(muerta),
                None,
                Some(60),
            ),
        );
        world.settle();
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(
            view.unit(wire_id(tower)).unwrap().deny,
            Some(dotaoss_proto::DenyEligibility::Only(vec![wire_id(ls)]))
        );

        // Ethereal deniable creep: only Muerta (Pierce the Veil) can attack it.
        world.put_modifier(
            creep,
            crate::game::Modifier::new(
                ModifierKind::Ethereal { pct: 40 },
                Some(muerta),
                None,
                Some(60),
            ),
        );
        world.settle();
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(
            view.unit(wire_id(creep)).unwrap().deny,
            Some(dotaoss_proto::DenyEligibility::Only(vec![wire_id(muerta)]))
        );
    }
}

#[cfg(test)]
mod ability_roster_tests {
    use super::*;
    use crate::game::tests::support::{
        HeroTestFixture, config_on, grant_scepter, grant_shard, order_for, shown,
    };
    use dotaoss_core::contextual_swap::{CONTEXTUAL_SWAPS, ContextualSwap};
    use dotaoss_proto::{AbilitySlot, Aim, HeroId, MapId, Target, Vec2};

    /// Seat 0's hero of each kind as it spawns, then with every rank and both upgrades.
    fn every_hero_fresh_and_grown(mut check: impl FnMut(&str, &HeroTestFixture)) {
        for def in &dotaoss_core::HEROES {
            let mut fixture = HeroTestFixture::new(def.id, 900);
            check(def.key, &fixture);
            grow(&mut fixture);
            check(def.key, &fixture);
        }
    }

    fn grow(fixture: &mut HeroTestFixture) {
        let ranks: Vec<u8> = book_of(fixture)
            .slots
            .iter()
            .map(|held| dotaoss_core::ability_def(held.id).map_or(0, |def| def.max_level))
            .collect();
        fixture.set_level_and_skills(fixture.hero, 30, ranks);
        grant_scepter(&mut fixture.world, fixture.hero);
        grant_shard(&mut fixture.world, fixture.hero);
    }

    fn book_of(fixture: &HeroTestFixture) -> &crate::game::AbilityBook {
        fixture.world.abilities.get(fixture.hero).expect("a kit")
    }

    fn own_view(fixture: &HeroTestFixture) -> UnitView {
        shown(&fixture.world, Some(Team::Radiant), fixture.hero)
    }

    /// Asserts that `view` tells of every ability of `unit` once, and of no other: those of its book
    /// and the innate it may hold beside it.
    #[track_caller]
    fn assert_tells_every_ability(world: &World, unit: Entity, view: &UnitView, whose: &str) {
        let mut told: Vec<AbilityId> = view
            .abilities
            .iter()
            .chain(&view.hidden_abilities)
            .map(|ability| ability.id)
            .filter(|&id| id != AbilityId::EMPTY)
            .collect();
        let book = world.abilities.get(unit).expect("a kit");
        let mut held: Vec<AbilityId> = book.slots.iter().map(|slot| slot.id).collect();
        held.extend(world.hero_innate(unit).filter(|id| !held.contains(id)));
        told.sort_unstable();
        held.sort_unstable();
        assert_eq!(told, held, "{whose}");
    }

    /// Where the bar of seat 0's hero shows `id`.
    #[track_caller]
    fn button_of(fixture: &HeroTestFixture, id: AbilityId) -> AbilitySlot {
        let bar = own_view(fixture).abilities;
        let at = bar.iter().position(|button| button.id == id);
        at.and_then(|at| AbilitySlot::new(at as u8))
            .unwrap_or_else(|| panic!("{id:?} has no button: {bar:?}"))
    }

    /// Presses the button of `id`, at a spot nearby if it takes one.
    #[track_caller]
    fn press(fixture: &mut HeroTestFixture, id: AbilityId) {
        let slot = button_of(fixture, id);
        let target = match dotaoss_core::ability_def(id).map(|def| def.aim) {
            Some(Aim::Point) => Target::Pos(fixture.mid + Vec2::from_ints(0, 600)),
            _ => Target::None,
        };
        order_for(&mut fixture.world, 0, Order::Cast { slot, target });
    }

    #[track_caller]
    fn reads_on(fixture: &HeroTestFixture, id: AbilityId) -> bool {
        let slot = button_of(fixture, id);
        own_view(fixture).abilities[usize::from(slot.index())].on
    }

    #[test]
    fn a_side_is_told_every_ability_of_its_hero_once_on_the_bar_or_hidden() {
        every_hero_fresh_and_grown(|key, fixture| {
            for viewer in [Some(Team::Radiant), None] {
                let view = shown(&fixture.world, viewer, fixture.hero);
                assert_tells_every_ability(&fixture.world, fixture.hero, &view, key);
            }
        });
    }

    #[test]
    fn a_side_is_told_the_innate_of_its_hero_at_level_1_from_the_start() {
        let mut slotless = 0;
        for def in &dotaoss_core::HEROES {
            let Some(innate) = def.innate else { continue };
            let fixture = HeroTestFixture::new(def.id, 900);
            let view = own_view(&fixture);
            let mut told = view.abilities.iter().chain(&view.hidden_abilities);
            let held = told.find(|held| held.id == innate);
            assert_eq!(held.and_then(|held| held.level), Some(1), "{}", def.key);
            slotless += usize::from(!def.abilities.contains(&innate));
        }
        assert!(slotless > 0, "some innates sit in no slot");
    }

    /// The projection does not ask what an ability costs that nobody can cast.
    #[test]
    fn an_ability_passive_with_every_upgrade_costs_no_mana() {
        let mut passives = 0;
        for def in dotaoss_core::ABILITIES.iter().filter(|def| !def.retired) {
            if dotaoss_core::ability_passive(def.id, EVERY_UPGRADE) {
                let costs = (0..=def.max_level).map(|level| ability_mana_cost(def.id, level));
                assert_eq!(costs.max(), Some(0), "{}", def.key);
                passives += 1;
            }
        }
        assert!(passives > 100, "only {passives} passives");
    }

    #[test]
    fn the_enemy_is_told_of_no_hidden_ability() {
        every_hero_fresh_and_grown(|key, fixture| {
            let view = shown(&fixture.world, Some(Team::Dire), fixture.hero);
            assert!(!view.abilities.is_empty(), "{key} is seen");
            assert_eq!(view.hidden_abilities, [], "{key}");
        });
    }

    #[test]
    fn a_match_tells_its_side_of_the_objectives_abilities_it_holds_hidden() {
        let config = config_on(MapId(0));
        let mut world = World::for_match(&config, config.rng());
        world.step();
        let interactions: Vec<AbilityId> = world.interactions().collect();
        assert!(!interactions.is_empty(), "the map has objectives");
        let hero = world.seats[0].unit.expect("stood up");
        let view = shown(&world, Some(Team::Radiant), hero);
        for id in interactions {
            let hidden = view.hidden_abilities.iter().find(|held| held.id == id);
            assert_eq!(
                hidden.map(|held| (held.level, held.visible, held.learnable)),
                Some((Some(1), false, Some(false))),
                "{id:?}"
            );
        }
        for (unit, _) in world.abilities.iter() {
            if world.team.get(unit) == Some(&Team::Radiant) && world.pos(unit).is_some() {
                let view = shown(&world, Some(Team::Radiant), unit);
                assert_tells_every_ability(&world, unit, &view, "a Radiant unit");
            }
        }
    }

    #[test]
    fn a_book_holds_both_abilities_of_a_swap_or_neither() {
        every_hero_fresh_and_grown(|key, fixture| {
            let holds = |id| book_of(fixture).slots.iter().any(|held| held.id == id);
            for &ContextualSwap { primary, sub } in CONTEXTUAL_SWAPS {
                assert_eq!(holds(primary), holds(sub), "{key}: {primary:?}, {sub:?}");
            }
        });
    }

    #[test]
    fn an_ability_swapped_off_the_bar_keeps_its_rank_and_cooldown_in_the_hidden_list() {
        let mut fixture = HeroTestFixture::new(HeroId::MONKEY_KING, 900);
        grow(&mut fixture);
        press(&mut fixture, AbilityId::MISCHIEF);
        let view = own_view(&fixture);
        let on_bar = |id| view.abilities.iter().any(|button| button.id == id);
        assert!(on_bar(AbilityId::UNTRANSFORM));
        assert!(!on_bar(AbilityId::MISCHIEF));
        let mischief = view
            .hidden_abilities
            .iter()
            .find(|held| held.id == AbilityId::MISCHIEF)
            .expect("hidden behind Untransform");
        let held = book_of(&fixture)
            .slots
            .iter()
            .find(|held| held.id == AbilityId::MISCHIEF)
            .expect("in the book");
        assert!(held.cooldown > 0, "the cast put it on cooldown");
        assert_eq!(mischief.level, Some(held.level));
        assert_eq!(mischief.cooldown_left, Ticks::new(held.cooldown));
        assert_eq!(mischief.learnable, Some(false));
        assert!(!mischief.visible);
    }

    /// Phoenix, Pangolier and Bex hold an ability and its action in one entry of their book.
    #[test]
    fn an_ability_whose_entry_is_its_action_for_now_is_hidden_with_its_cooldown_running() {
        for (hero, ability, action) in [
            (
                HeroId::PHOENIX,
                AbilityId::ICARUS_DIVE,
                AbilityId::ICARUS_DIVE_STOP,
            ),
            (
                HeroId::PHOENIX,
                AbilityId::FIRE_SPIRITS,
                AbilityId::LAUNCH_FIRE_SPIRIT,
            ),
            (HeroId::PHOENIX, AbilityId::SUN_RAY, AbilityId::SUN_RAY_STOP),
            (HeroId::PANGOLIER, AbilityId::ROLLUP, AbilityId::ROLLUP_STOP),
            (
                HeroId::PANGOLIER,
                AbilityId::GYROSHELL,
                AbilityId::GYROSHELL_STOP,
            ),
            (
                HeroId::BEX,
                AbilityId::BEX_SHRIEK,
                AbilityId::BEX_SHRIEK_STOP,
            ),
            (
                HeroId::BEX,
                AbilityId::BEX_HOWLING_MASS,
                AbilityId::BEX_ENGORGE,
            ),
        ] {
            let mut fixture = HeroTestFixture::new(hero, 900);
            grow(&mut fixture);
            let bar = own_view(&fixture).abilities;
            let rank = bar
                .iter()
                .find(|held| held.id == ability)
                .expect("on the bar")
                .level;
            press(&mut fixture, ability);
            let mut hidden_at = Vec::new();
            for _ in 0..1_500 {
                fixture.step(1);
                let view = own_view(&fixture);
                let on = |list: &[AbilityView], id| list.iter().find(|held| held.id == id).copied();
                let (button, hidden) = (
                    on(&view.abilities, ability),
                    on(&view.hidden_abilities, ability),
                );
                assert_ne!(
                    button.is_some(),
                    hidden.is_some(),
                    "{ability:?} is told once"
                );
                if let Some(hidden) = hidden {
                    assert!(on(&view.abilities, action).is_some(), "behind {action:?}");
                    assert_eq!(hidden.level, rank, "{ability:?}");
                }
                let told = button.or(hidden).expect("told").cooldown_left.count();
                if let Some(&before) = hidden_at.last() {
                    assert_eq!(told, before - 1, "{ability:?} cools down as time passes");
                }
                match hidden {
                    Some(_) => hidden_at.push(told),
                    None if hidden_at.is_empty() => {}
                    None => break,
                }
            }
            assert!(
                hidden_at.len() > 1,
                "{action:?} took the entry of {ability:?}"
            );
            button_of(&fixture, ability);
        }
    }

    #[test]
    fn an_action_granted_with_a_hero_level_is_told_at_level_1_before_its_parent_is_learned() {
        let fixture = HeroTestFixture::new(HeroId::ELDER_TITAN, 900);
        let view = own_view(&fixture);
        for (id, level) in [
            (AbilityId::ANCESTRAL_SPIRIT, 0),
            (AbilityId::MOVE_SPIRIT, 1),
            (AbilityId::RETURN_SPIRIT, 1),
        ] {
            let mut told = view.abilities.iter().chain(&view.hidden_abilities);
            let held = told.find(|held| held.id == id).expect("in the book");
            assert_eq!(held.level, Some(level), "{id:?}");
            assert_ne!(held.enabled, Some(true), "{id:?} cannot be used yet");
        }
    }

    #[test]
    fn a_planted_barrel_has_its_detonation_on_the_button_that_planted_it_alone() {
        let buttons = |fixture: &HeroTestFixture| -> Vec<AbilityId> {
            let bar = own_view(fixture).abilities;
            bar.iter().map(|button| button.id).collect()
        };
        let mut fixture = HeroTestFixture::new(HeroId::TECHIES, 900);
        grow(&mut fixture);
        let mut expected = buttons(&fixture);
        let barrel = button_of(&fixture, AbilityId::MUTUALLY_ASSURED_DESTRUCTION);
        press(&mut fixture, AbilityId::MUTUALLY_ASSURED_DESTRUCTION);
        fixture.step(90);
        assert!(fixture.world.has_planted_mad_barrel(fixture.hero));
        expected[usize::from(barrel.index())] = AbilityId::FOCUSED_DETONATE;
        assert_eq!(buttons(&fixture), expected);
    }

    #[test]
    fn a_queued_action_stays_on_the_button_it_was_pressed_on_once_its_state_ends() {
        let mut fixture = HeroTestFixture::new(HeroId::TROLL_WARLORD, 900);
        grow(&mut fixture);
        press(&mut fixture, AbilityId::SWITCH_STANCE);
        let away = dotaoss_proto::NavTarget::Pos(fixture.mid + Vec2::from_ints(0, 2000));
        order_for(&mut fixture.world, 0, Order::Move { target: away });
        let slot = button_of(&fixture, AbilityId::WHIRLING_AXES_MELEE);
        let axes = Order::Cast {
            slot,
            target: Target::None,
        };
        fixture.world.advance_trusted(&[crate::game::Command::unit(
            dotaoss_proto::SlotId::of::<0>(),
            None,
            axes,
            dotaoss_proto::QueueMode::Append,
            0,
        )]);
        assert_eq!(own_view(&fixture).queue, [axes], "in melee stance");

        fixture.world.remove_modifiers_where(
            fixture.hero,
            crate::game::RemovalReason::Consumed,
            |held| held.effect_id() == dotaoss_proto::EffectId::TROLL_MELEE_STANCE,
        );
        assert_eq!(button_of(&fixture, AbilityId::WHIRLING_AXES_RANGED), slot);
        assert_eq!(own_view(&fixture).queue, [axes], "back in ranged stance");
    }

    /// Voodoo Restoration heals its own caster for a moment after it is switched off, and Attribute
    /// Shift leaves the points it moved.
    #[test]
    fn a_toggle_reads_on_from_the_press_that_starts_it_to_the_press_that_ends_it() {
        // Longer than the cooldown of any toggle, so that every press counts.
        const APART: u32 = 45;
        // Io's Spirits In and Out steer the orbs and wear no modifier, so neither ever reads on.
        const STEERING: [AbilityId; 2] = [AbilityId::WISP_SPIRITS_IN, AbilityId::WISP_SPIRITS_OUT];
        let (mut toggles, mut wrong) = (0, Vec::new());
        for def in &dotaoss_core::HEROES {
            let mut fixture = HeroTestFixture::new(def.id, 900);
            grow(&mut fixture);
            // Phantom Rush is switched on by the tick after it is learned.
            fixture.step(1);
            let buttons: Vec<AbilityId> = own_view(&fixture)
                .abilities
                .iter()
                .map(|button| button.id)
                .filter(|id| !STEERING.contains(id))
                .filter(|&id| dotaoss_core::ability_def(id).is_some_and(|def| def.toggle()))
                .collect();
            for id in buttons {
                let before = reads_on(&fixture, id);
                for on in [!before, before] {
                    press(&mut fixture, id);
                    let at_once = reads_on(&fixture, id);
                    fixture.step(APART);
                    let later = reads_on(&fixture, id);
                    if (at_once, later) != (on, on) {
                        wrong.push((def.key, id, on, at_once, later));
                    }
                }
                toggles += 1;
            }
        }
        assert!(toggles >= 10, "only {toggles} toggles pressed");
        assert_eq!(
            wrong,
            [],
            "hero, toggle, pressed to, read at once, read later"
        );
    }

    #[test]
    fn a_modifier_a_toggle_hands_its_own_caster_does_not_read_as_the_toggle() {
        let mut fixture = HeroTestFixture::new(HeroId::LARGO, 900);
        grow(&mut fixture);
        fixture.world.put_modifier(
            fixture.hero,
            crate::game::Modifier::from_delta(
                ModifierKind::state(
                    dotaoss_proto::EffectId::LARGO_GROOVIN_ALLY_ARMOR,
                    dotaoss_core::ModFlags::NONE,
                ),
                Some(fixture.hero),
                Some(Inflictor::Ability(AbilityId::AMPHIBIAN_RHAPSODY)),
                Some(15),
            ),
        );
        assert!(!reads_on(&fixture, AbilityId::AMPHIBIAN_RHAPSODY));
    }

    #[test]
    fn a_hero_split_into_others_is_stunned_and_hidden_but_not_invisible() {
        let mut fixture = HeroTestFixture::new(HeroId::BREWMASTER, 900);
        grow(&mut fixture);
        press(&mut fixture, AbilityId::PRIMAL_SPLIT);
        fixture.step(60);
        assert!(fixture.world.specialist_substituted(fixture.hero));
        let split = own_view(&fixture).statuses.bits;
        for (flag, name) in [
            (StatusFlags::HIDDEN_BODY, "hidden"),
            (StatusFlags::INVULNERABLE, "invulnerable"),
            (StatusFlags::OUT_OF_GAME, "out of the game"),
            (StatusFlags::STUNNED, "stunned"),
        ] {
            assert_ne!(split & flag, 0, "the split hero is {name}");
        }
        assert_eq!(split & StatusFlags::INVISIBLE, 0, "it is not invisible");
    }
}
