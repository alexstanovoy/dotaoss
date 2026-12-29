//! Ability bar, contextual swap, hidden ability, and slot-order projection.

use dotaoss_core::heroes::bristleback::data::BRISTLEBACK_BRISTLEBACK_V as BRISTLEBACK_V;
use dotaoss_core::{
    ability_mana_cost,
    contextual_swap::{bar_swap_for_primary, comes_and_goes, contextual_sub, is_contextual_sub},
    effect_def, rules,
};
#[cfg(any(test, feature = "testing"))]
use dotaoss_proto::Order;
use dotaoss_proto::{AbilityId, AbilityView, CooldownView, Inflictor, OwnAbilityView, Ticks};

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
        aim: dotaoss_core::ability_aim(held.id, upgrades),
        passive: dotaoss_core::ability_passive(held.id, upgrades),
        on,
        own: Some(OwnAbilityView {
            cooldown: (held.cooldown > 0).then(|| CooldownView {
                left: Ticks::new(held.cooldown),
                total: Ticks::new(held.cooldown),
            }),
            mana_cost: crate::game::cost_after(raw_mana, mana_rate_bp),
            range: Some(dotaoss_core::ability_range(held.id, upgrades)),
            learnable: can_level,
            enabled: true,
            charges: 0,
            charge_restore: None,
        }),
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
        aim: dotaoss_proto::Aim::Own,
        passive: true,
        on: false,
        own: Some(OwnAbilityView {
            cooldown: None,
            mana_cost: 0,
            range: Some(0),
            learnable: false,
            enabled: false,
            charges: 0,
            charge_restore: None,
        }),
    }
}

/// Whether a view shows a slot: every one but a hidden ability's, which
/// sits after the shown ones, so a shown slot's index is its slot's.
pub fn slot_shown(held: &crate::game::AbilityState) -> bool {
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
        || (crate::game::is_conditional_linked_slot(id) && id != AbilityId::REALITY)
        || (dotaoss_core::is_hero_innate(id)
            && dotaoss_core::ability_def(id).is_none_or(|d| d.passive))
        || dotaoss_core::ability_def(id)
            .is_some_and(|d| d.passive && (d.granted_by_shard || d.granted_by_scepter))
}

#[derive(Clone, Copy)]
pub enum AbilityProjectionMode {
    Own(AbilityHolder),
    Enemy,
}

#[cfg(any(test, feature = "testing"))]
pub fn test_every_upgrade() -> dotaoss_proto::HeroUpgrades {
    EVERY_UPGRADE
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
pub struct AbilityHolder {
    level: u8,
    upgrades: dotaoss_proto::HeroUpgrades,
    /// Whether ability points are its to spend.
    learns: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NativeHudSlot {
    Book(usize),
    Innate(AbilityId),
    Empty,
}

impl World {
    /// A hero's non-hidden passive innate when it lives outside `book.slots` and therefore rides
    /// directly onto the native HUD bar without altering `book.slots` indices.
    pub fn native_bar_innate(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
    ) -> Option<AbilityId> {
        if self.drafted_kits.enabled || book.explicit_hud().is_some() {
            return None;
        }
        let id = self.hero_innate(entity)?;
        (book.slots.iter().all(|held| held.id != id)
            && dotaoss_core::ability_def(id).is_some_and(|def| {
                def.passive
                    && !dotaoss_core::ability_data(def.key).map_or(def.hidden, |data| {
                        data.behavior.has(dotaoss_core::Behavior::HIDDEN)
                    })
            }))
        .then_some(id)
    }

    fn kv_slot_position(
        &self,
        entity: Entity,
        data: &dotaoss_core::HeroData,
        held: &crate::game::AbilityState,
    ) -> Option<usize> {
        let id = self
            .ability_turned_into(entity, held)
            .map_or(held.id, |orig| orig.id);
        let id = Self::souvenir_script_ability(id);
        let key = dotaoss_core::ability_def(id)?.key;
        data.abilities.iter().position(|slot| *slot == key)
    }

    fn native_empty_hud_slots(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        slots: &[usize],
        data: &dotaoss_core::HeroData,
    ) -> Option<(
        [NativeHudSlot; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS],
        usize,
    )> {
        if !data
            .abilities
            .iter()
            .any(|key| dotaoss_core::is_visible_empty_slot_key(key))
        {
            return None;
        }
        let mut stolen = slots
            .iter()
            .copied()
            .filter(|&i| dotaoss_core::NeutralAbility::of(book.slots[i].id).is_some());
        let mut out = [NativeHudSlot::Empty; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
        let mut len = 0;
        for &key in data
            .abilities
            .iter()
            .take(dotaoss_proto::game_limits::MAX_ABILITY_SLOTS)
        {
            if dotaoss_core::is_visible_empty_slot_key(key) {
                out[len] = stolen
                    .next()
                    .map_or(NativeHudSlot::Empty, NativeHudSlot::Book);
                len += 1;
            } else if let Some(found) = slots.iter().copied().find(|&i| {
                let id = self
                    .ability_turned_into(entity, &book.slots[i])
                    .map_or(book.slots[i].id, |orig| orig.id);
                dotaoss_core::ability_def(id).is_some_and(|def| def.key == key)
            }) {
                out[len] = NativeHudSlot::Book(found);
                len += 1;
            }
        }
        Some((out, len))
    }

    fn native_innate_hud_slots(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        slots: &[usize],
        data: Option<&dotaoss_core::HeroData>,
    ) -> Option<(
        [NativeHudSlot; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS],
        usize,
    )> {
        let innate_id = self.native_bar_innate(entity, book)?;
        let cap = dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
        let mut out = [NativeHudSlot::Empty; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
        let mut len = slots.len().min(cap);
        for (dst, &index) in out.iter_mut().zip(slots.iter().take(len)) {
            *dst = NativeHudSlot::Book(index);
        }
        if len < cap {
            out[len] = NativeHudSlot::Innate(innate_id);
            len += 1;
            if let Some(data) = data {
                let innate_key = dotaoss_core::ability_def(innate_id).map(|def| def.key);
                let innate_pos = data
                    .abilities
                    .iter()
                    .position(|slot| Some(*slot) == innate_key)
                    .unwrap_or(usize::MAX);
                out[..len].sort_by_key(|&entry| match entry {
                    NativeHudSlot::Book(index) => self
                        .kv_slot_position(entity, data, &book.slots[index])
                        .unwrap_or(index),
                    NativeHudSlot::Innate(_) => innate_pos,
                    NativeHudSlot::Empty => usize::MAX,
                });
            }
        }
        Some((out, len))
    }

    /// Native HUD layout when a hero's bar carries explicit empty placeholders (`*_empty1`/`*_empty2`)
    /// or projects a non-hidden passive innate beside `book.slots`.
    fn native_hud_slots(
        &self,
        entity: Entity,
        book: &crate::game::AbilityBook,
        slots: &[usize],
    ) -> Option<(
        [NativeHudSlot; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS],
        usize,
    )> {
        if self.drafted_kits.enabled || book.explicit_hud().is_some() {
            return None;
        }
        let data = self
            .hero
            .get(entity)
            .and_then(|hero| dotaoss_core::hero_data(*hero));
        data.and_then(|data| self.native_empty_hud_slots(entity, book, slots, data))
            .or_else(|| self.native_innate_hud_slots(entity, book, slots, data))
    }

    fn native_bar_reordered(&self, entity: Entity, book: &crate::game::AbilityBook) -> bool {
        let mut slots = Vec::new();
        self.native_visible_ability_slots(entity, book, true, &mut slots);
        self.native_hud_slots(entity, book, &slots).is_some()
            || slots.iter().enumerate().any(|(pos, &index)| pos != index)
    }

    /// The abilities the other side is told `entity` has, unless they are the `shown` ones.
    pub fn enemy_bar_unless_recycled(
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
        if let Some((entries, len)) = self.native_hud_slots(entity, book, slots) {
            let empty = empty_ability_view().id;
            let bar = entries[..len].iter().map(|&entry| match entry {
                NativeHudSlot::Book(index) => book.slots[index].id,
                NativeHudSlot::Innate(id) => id,
                NativeHudSlot::Empty => empty,
            });
            if bar.clone().eq(shown.iter().map(|ability| ability.id)) {
                return None;
            }
            let mut out = spare_bars.pop().unwrap_or_default();
            out.clear();
            out.extend(bar);
            return Some(out);
        }
        let bar = slots.iter().map(|&index| book.slots[index].id);
        if bar.clone().eq(shown.iter().map(|ability| ability.id)) {
            return None;
        }
        let mut out = spare_bars.pop().unwrap_or_default();
        out.clear();
        out.extend(bar);
        Some(out)
    }

    pub fn ad_slot_shown(&self, entity: Entity, held: &crate::game::AbilityState) -> bool {
        self.slot_shown_for_mode(entity, held, true)
    }

    fn slot_shown_for_mode(
        &self,
        entity: Entity,
        held: &crate::game::AbilityState,
        own_side: bool,
    ) -> bool {
        if let Some(shown) = self.bar_sub_slot_shown(entity, held, own_side) {
            return shown;
        }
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
    pub fn native_upgrade_slot_shown(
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
            AbilityId::TIME_WALK_REVERSE | AbilityId::CURSE_OF_THE_FOREST | AbilityId::BUNNY_HOP
        ) {
            return false;
        }
        if held.id == AbilityId::WHIRLING_AXES_MELEE
            && !self.has_ability_slot(entity, AbilityId::SWITCH_STANCE)
        {
            return false;
        }
        if held.id == AbilityId::REALITY && held.level == 0 {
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

    pub fn ability_views(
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
            if let Some((entries, len)) = self.native_hud_slots(entity, book, slots) {
                views.extend(
                    entries[..len]
                        .iter()
                        .enumerate()
                        .map(|(at, &entry)| match entry {
                            NativeHudSlot::Book(index) => {
                                let ability = if own_side {
                                    self.contextual_ability(entity, book, index).1
                                } else {
                                    &book.slots[index]
                                };
                                project(at, (index, ability))
                            }
                            NativeHudSlot::Innate(id) => {
                                let held = crate::game::AbilityState {
                                    id,
                                    level: 1,
                                    cooldown: 0,
                                    auto_cast: false,
                                };
                                match mode {
                                    AbilityProjectionMode::Own(holder) => {
                                        let mut view =
                                            self.project_held_ability(entity, book, &held, holder);
                                        view.set_learnable(Some(false));
                                        view
                                    }
                                    AbilityProjectionMode::Enemy => {
                                        self.project_enemy_ability(entity, &held)
                                    }
                                }
                            }
                            NativeHudSlot::Empty => empty_ability_view(),
                        }),
                );
            } else {
                views.extend(slots.iter().enumerate().map(|(at, &index)| {
                    let ability = if own_side {
                        self.contextual_ability(entity, book, index).1
                    } else {
                        &book.slots[index]
                    };
                    project(at, (index, ability))
                }));
            }
        }
        ready
    }

    /// What a unit holds off its bar, for its own side alone: every ability of its book that the bar
    /// `shown` leaves out, in the book's order, then what it holds beside the book. Each is in exactly
    /// one of the two lists, and no order addresses this one.
    pub fn hidden_ability_views(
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
            .filter(|beside| {
                book.slots.iter().all(|held| held.id != beside.id)
                    && shown.iter().all(|button| button.id != beside.id)
            });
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
    /// un-upgraded static base metadata (`own = None`), never querying hidden upgrades,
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
        view.own = None;
        view
    }

    pub fn ability_holder(
        &self,
        entity: Entity,
        level: u8,
        upgrades: dotaoss_proto::HeroUpgrades,
    ) -> AbilityHolder {
        AbilityHolder {
            level,
            upgrades,
            learns: self.may_learn_directly(entity),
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
        let cd_left = def.map_or(ability.cooldown, |def| {
            self.cast_wait(entity, *ability, def)
        });
        let cooldown = (cd_left > 0).then(|| CooldownView {
            left: Ticks::new(cd_left),
            total: Ticks::new(
                self.ability_cooldown(entity, ability.id, ability.level)
                    .max(cd_left),
            ),
        });
        let charge_restore = (charge_restore_left > 0).then(|| CooldownView {
            left: Ticks::new(charge_restore_left),
            total: Ticks::new(
                self.ability_recharge_period(entity, ability.id)
                    .max(charge_restore_left),
            ),
        });
        let mut view = AbilityView {
            id: ability.id,
            level: Some(ability.level),
            max_level: book.max_level(ability.id),
            aim: def.map_or(dotaoss_proto::Aim::Own, |def| {
                dotaoss_core::effective_targeting(def, upgrades, ability.auto_cast, |key| {
                    book.has_talent_key(key)
                })
                .aim
            }),
            passive: dotaoss_core::ability_passive(ability.id, upgrades),
            on: self.ability_on(entity, ability.id) || ability.auto_cast,
            own: Some(OwnAbilityView {
                cooldown,
                mana_cost: if never_cast {
                    0
                } else {
                    self.ability_mana_cost(entity, ability.id, ability.level)
                },
                range: Some(self.told_ability_reach(entity, ability.id, ability.level)),
                learnable: false,
                enabled: def.is_some_and(|_| !never_cast && self.ability_enabled(entity, *ability)),
                charges,
                charge_restore,
            }),
        };
        self.project_familiar_command(entity, &mut view);
        let levels = self.scepter_ability_levels(entity, ability.id);
        if levels > 0 {
            view.level = Some(ability.level + levels);
            view.max_level += levels;
        }
        view
    }

    /// Notes the bar this tick's views show of every book laid out on the fly
    /// (a drafted kit's, or one whose buttons swap in place or come and go).
    /// Each button records the tick its displayed ability last changed and the
    /// tick its owning ability last moved so admission refuses stale casts on a
    /// swapped button (and any stale order on a truly moved slot) without
    /// dropping non-cast orders on an in-place swap or presses on unmoved
    /// neighbours.
    pub fn note_ability_bars(&mut self) {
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
            let mut owners: crate::game::HudSlots =
                [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
            let mut bar: crate::game::HudSlots =
                [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
            if let Some((entries, len)) = self.native_hud_slots(unit, book, &shown) {
                let innate_sentinel = u8::try_from(book.slots.len()).ok();
                for ((owner_button, button), &entry) in owners
                    .iter_mut()
                    .zip(bar.iter_mut())
                    .zip(entries[..len].iter())
                {
                    match entry {
                        NativeHudSlot::Book(index) => {
                            *owner_button = u8::try_from(index).ok();
                            let displayed = self.contextual_ability(unit, book, index).0;
                            *button = u8::try_from(displayed).ok();
                        }
                        NativeHudSlot::Innate(_) => {
                            *owner_button = innate_sentinel;
                            *button = innate_sentinel;
                        }
                        NativeHudSlot::Empty => {}
                    }
                }
            } else {
                for ((owner_button, button), &index) in
                    owners.iter_mut().zip(bar.iter_mut()).zip(shown.iter())
                {
                    *owner_button = u8::try_from(index).ok();
                    let displayed = self.contextual_ability(unit, book, index).0;
                    *button = u8::try_from(displayed).ok();
                }
            }
            if book.shown_bar() != Some(&bar) || book.shown_owner_bar() != Some(&owners) {
                moved.push((unit, owners, bar));
            }
        }
        self.ability_bar_scratch = shown;
        for (unit, owners, bar) in moved {
            if let Some(book) = self.abilities.get_mut_untracked(unit) {
                book.note_shown_bar(owners, bar, self.tick);
            }
        }
    }

    pub fn visible_ability_slots_into(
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

    pub fn visible_ability_slots(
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
            && let Some(data) = self
                .hero
                .get(entity)
                .and_then(|hero| dotaoss_core::hero_data(*hero))
        {
            shown.sort_by_key(|&index| {
                self.kv_slot_position(entity, data, &book.slots[index])
                    .unwrap_or(index)
            });
        }
        let ability = |index: usize| &book.slots[index];
        if own_side && self.bar_isolates_infest_consume(entity, book) {
            shown.retain(|&index| ability(index).id == AbilityId::INFEST);
            return;
        }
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
    pub fn map_world_ability_order(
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

    pub fn map_resolved_ability_order(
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
            || self.native_bar_reordered(entity, book)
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
        if let Some((entries, len)) = self.native_hud_slots(entity, book, &shown) {
            let entries = &entries[..len];
            return if to_book {
                match *entries.get(index)? {
                    NativeHudSlot::Book(book_idx) => {
                        if casting {
                            Some(self.contextual_ability(entity, book, book_idx).0)
                        } else {
                            Some(book_idx)
                        }
                    }
                    NativeHudSlot::Innate(_) => Some(book.slots.len()),
                    NativeHudSlot::Empty => None,
                }
            } else {
                if index == book.slots.len() && self.native_bar_innate(entity, book).is_some() {
                    return entries
                        .iter()
                        .position(|entry| matches!(entry, NativeHudSlot::Innate(_)));
                }
                if let Some(own) = entries
                    .iter()
                    .position(|entry| *entry == NativeHudSlot::Book(index))
                {
                    return Some(own);
                }
                if casting
                    && let Some(active) = entries.iter().position(|entry| {
                        matches!(
                            *entry,
                            NativeHudSlot::Book(at)
                                if self.contextual_ability(entity, book, at).0 == index
                        )
                    })
                {
                    return Some(active);
                }
                None
            };
        }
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
                                    | (
                                        AbilityId::WHIRLING_AXES_RANGED,
                                        AbilityId::WHIRLING_AXES_MELEE
                                    )
                                    | (AbilityId::WISP_SPIRITS_IN, AbilityId::WISP_SPIRITS_OUT)
                                    | (AbilityId::WISP_SPIRITS_OUT, AbilityId::WISP_SPIRITS_IN)
                            )
                    })
            })
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn book_order(&self, unit: Entity, order: Order) -> Option<crate::game::ResolvedOrder> {
        self.map_resolved_ability_order(unit, crate::game::ResolvedOrder::from_hud(order), true)
    }

    pub fn linked_command_active(&self, entity: Entity, id: AbilityId) -> bool {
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

    pub fn ability_slot_available(&self, entity: Entity, held: crate::game::AbilityState) -> bool {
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
    pub fn contextual_ability<'a>(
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
            AbilityId::WHIRLING_AXES_RANGED
                if self.drafted_kits.enabled
                    && original.auto_cast
                    && !self.has_ability_slot(entity, AbilityId::SWITCH_STANCE) =>
            {
                AbilityId::WHIRLING_AXES_MELEE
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
        bar_swap_for_primary(original.id)
            .filter(|swap| swap.sub == sub)
            .is_some_and(|swap| self.bar_swap_active(entity, swap))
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
