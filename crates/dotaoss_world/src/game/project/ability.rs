//! Ability bar, contextual swap, hidden ability, and slot-order projection.

use dotaoss_core::heroes::bristleback::data::BRISTLEBACK_BRISTLEBACK_V as BRISTLEBACK_V;
use dotaoss_core::{
    ability_mana_cost,
    contextual_swap::{comes_and_goes, contextual_sub, is_contextual_sub},
    effect_def, rules,
};
#[cfg(test)]
use dotaoss_proto::Order;
use dotaoss_proto::{AbilityId, AbilityView, Inflictor, Ticks};

use crate::game::{Entity, World};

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
pub(in crate::game) fn slot_shown(held: &crate::game::AbilityState) -> bool {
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
pub(super) enum AbilityProjectionMode {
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
pub(super) struct AbilityHolder {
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
    /// The abilities the other side is told `entity` has, unless they are the `shown` ones.
    pub(super) fn enemy_bar_unless_recycled(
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

    pub(in crate::game) fn ad_slot_shown(
        &self,
        entity: Entity,
        held: &crate::game::AbilityState,
    ) -> bool {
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
    pub(in crate::game) fn native_upgrade_slot_shown(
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

    pub(super) fn ability_views(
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
    pub(super) fn hidden_ability_views(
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
        view.set_visible(dotaoss_core::ability_visible(ability.id, false, |e| {
            self.has_effect(entity, e)
        }));
        view
    }

    pub(super) fn ability_holder(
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
        view.set_learnable(Some(
            holder.learns
                && ability.id != AbilityId::SONG_OF_THE_SIREN_CANCEL
                && dotaoss_core::ability_def(ability.id).is_some_and(|def| !def.hidden)
                && book.can_raise_with_points(index, holder.level, || {
                    *points_spent.get_or_init(|| book.points_spent())
                }),
        ));
        view.set_visible(dotaoss_core::ability_visible(
            ability.id,
            holder.scepter,
            |e| self.has_effect(entity, e),
        ));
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
            view.set_range(Some(self.ability_cast_range(
                entity,
                ability.id,
                ability.level,
                false,
            )));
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
            view.set_range(Some(range));
        } else if ability.id == AbilityId::DEAD_SHOT
            || edda_extended
            || (dotaoss_core::NeutralAbility::of(ability.id).is_some()
                && dotaoss_core::ability_def(ability.id).is_some_and(|def| {
                    matches!(def.cast_range, dotaoss_core::CastRange::Levels(_))
                }))
        {
            view.set_range(Some(self.ability_cast_range(
                entity,
                ability.id,
                ability.level,
                false,
            )));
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
                view.set_cooldown_left(Ticks::new(self.familiar_recall_cooldown(unit)));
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

    pub(in crate::game) fn linked_command_active(&self, entity: Entity, id: AbilityId) -> bool {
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
            && self.has_jetpack_left(entity)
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
}

#[cfg(test)]
mod ability_roster_tests {
    use super::*;
    use crate::game::tests::support::{
        HeroTestFixture, config_on, grant_scepter, grant_shard, order_for, shown,
    };
    use dotaoss_core::ModifierKind;
    use dotaoss_core::contextual_swap::{CONTEXTUAL_SWAPS, ContextualSwap};
    use dotaoss_proto::{
        AbilitySlot, Aim, HeroId, MapId, StatusFlags, Target, Team, UnitView, Vec2,
    };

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
            .chain(view.hidden_abilities())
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
        // Bulwark is raised at a point, and keeps up when called at another: no point lowers it.
        let lowers = |def: &dotaoss_core::AbilityDef| def.toggle() && reads_on(fixture, id);
        let target = match dotaoss_core::ability_def(id) {
            Some(def) if def.aim == Aim::Point && !lowers(def) => {
                Target::Pos(fixture.mid + Vec2::from_ints(0, 600))
            }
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
            let mut told = view.abilities.iter().chain(view.hidden_abilities());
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
            assert_eq!(view.hidden_abilities(), [], "{key}");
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
            let hidden = view.hidden_abilities().iter().find(|held| held.id == id);
            assert_eq!(
                hidden.map(|held| (held.level, held.visible(), held.learnable())),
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
            .hidden_abilities()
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
        assert_eq!(mischief.cooldown_left(), Ticks::new(held.cooldown));
        assert_eq!(mischief.learnable(), Some(false));
        assert!(!mischief.visible());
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
                    on(view.hidden_abilities(), ability),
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
                let told = button.or(hidden).expect("told").cooldown_left().count();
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
            let mut told = view.abilities.iter().chain(view.hidden_abilities());
            let held = told.find(|held| held.id == id).expect("in the book");
            assert_eq!(held.level, Some(level), "{id:?}");
            assert_ne!(held.enabled(), Some(true), "{id:?} cannot be used yet");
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
        )
        .into()]);
        assert_eq!(own_view(&fixture).queue(), [axes], "in melee stance");

        fixture.world.remove_effect(
            fixture.hero,
            crate::game::RemovalReason::Consumed,
            dotaoss_proto::EffectId::TROLL_MELEE_STANCE,
        );
        assert_eq!(button_of(&fixture, AbilityId::WHIRLING_AXES_RANGED), slot);
        assert_eq!(own_view(&fixture).queue(), [axes], "back in ranged stance");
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
