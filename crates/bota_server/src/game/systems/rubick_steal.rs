//! Rubick's Spell Steal: the last stealable spell of every hero body, the essence flying back to
//! the thief, and the stolen slots of the thief's book.
//!
//! A holder of Spell Steal shows Dota 7.42a's layout (Oracle B17): its three basics at 0/1/2,
//! the first stolen spell at 3, the Scepter's second at 4, Spell Steal at 5, its innate at 6 and
//! the first stolen spell's companion at 7. A companion (Ethereal Jaunt for Illusory Orb) takes
//! its spell's place while it can act, and Telekinesis Land takes Telekinesis's.

use bota_core::heroes::rubick::data::RUBICK_SPELL_STEAL_V;
use bota_core::heroes::rubick::{
    COMPANION_HUD_SLOT, INNATE_HUD_SLOT, SPELL_STEAL_HUD_SLOT, STOLEN_HUD_SLOT,
};
use bota_core::{
    ability_def, companion_actions, draft_bundle, is_hero_innate, is_linked_sub_ability, rules,
};
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{AbilityId as Ab, Fixed, Target};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    AbilityBook, AbilityState, HudSlots, MAX_STEAL_FLIGHTS, MAX_STEAL_SOURCES,
    MAX_STOLEN_HISTORY_PER_THIEF, SlotProvenance, SpellStealFlight, StealSource, StolenCooldown,
    World,
};

/// A spell about to enter a thief's book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StolenSpell {
    pub ability: Ab,
    pub level: u8,
    pub grant_id: u32,
    pub expires_at: u32,
    pub cast_point_ms: u16,
    /// The donor's Quas, Wex and Exort levels, which a stolen invoked spell's values follow.
    pub donor_orbs: [u8; 3],
}

/// Whether Spell Steal may take `ability`: a cast spell of a hero's own kit
/// ([`bota_core::AbilityDef::stealable`]).
pub(crate) fn stealable(ability: Ab) -> bool {
    !is_hero_innate(ability)
        && bota_core::NeutralAbility::of(ability).is_none()
        && ability_def(ability).is_some_and(|def| def.stealable && !def.passive && !def.retired)
}

/// Whether `book` has room for `ability` stolen with its companion actions: none of them is
/// held already other than stolen (a thief that drafted it, say), so the steal cannot fail
/// after it was paid for.
pub(crate) fn can_grant(book: &AbilityBook, ability: Ab) -> bool {
    let mut granted = std::iter::once(ability).chain(companion_actions(ability).iter().copied());
    granted.all(|id| {
        (0..book.slots.len()).all(|at| {
            book.slots[at].id != id || matches!(book.provenance(at), SlotProvenance::Stolen { .. })
        })
    })
}

fn stolen_source(
    spell: StolenSpell,
    scepter_second: bool,
    companion_of: Option<Ab>,
) -> SlotProvenance {
    SlotProvenance::Stolen {
        grant_id: spell.grant_id,
        expires_at: spell.expires_at,
        cast_point_ms: spell.cast_point_ms,
        scepter_second,
        companion_of,
        donor_orbs: spell.donor_orbs,
    }
}

/// The book's stolen grant in one of the two stolen slots: its spell and that spell's state.
fn held_grant(book: &AbilityBook, second: bool) -> Option<(StolenSpell, AbilityState)> {
    (0..book.slots.len()).find_map(|at| match book.provenance(at) {
        SlotProvenance::Stolen {
            grant_id,
            expires_at,
            cast_point_ms,
            scepter_second,
            companion_of: None,
            donor_orbs,
        } if scepter_second == second => {
            let state = book.slots[at];
            let spell = StolenSpell {
                ability: state.id,
                level: state.level,
                grant_id,
                expires_at,
                cast_point_ms,
                donor_orbs,
            };
            Some((spell, state))
        }
        _ => None,
    })
}

/// The entries holding the companion actions of the stolen `spell`, in book order.
fn companion_entries(book: &AbilityBook, spell: Ab) -> impl Iterator<Item = usize> + '_ {
    (0..book.slots.len()).filter(move |&at| {
        matches!(
            book.provenance(at),
            SlotProvenance::Stolen { companion_of: Some(of), .. } if of == spell
        )
    })
}

/// Pushes the stolen spell alone: its companion actions follow once every stolen spell is in
/// ([`AbilityBook::attach_stolen_companions`]), and none of its draft bundle ever does.
fn push_grant(
    book: &mut AbilityBook,
    spell: StolenSpell,
    state: AbilityState,
    second: bool,
) -> bool {
    book.push_entry(state, stolen_source(spell, second, None))
        .is_some()
}

/// Puts `spell` into the first stolen slot with `cooldown` left on it. With Aghanim's Scepter the
/// other spell held moves to (or stays in) the second slot with its state, and anything else is
/// let go; without it every stolen spell is let go.
pub(crate) fn restock_stolen(
    book: &mut AbilityBook,
    spell: StolenSpell,
    cooldown: u32,
    scepter: bool,
) -> bool {
    let first = held_grant(book, false);
    let renewed = first.is_some_and(|(held, _)| held.ability == spell.ability);
    let kept = if renewed {
        held_grant(book, true)
    } else {
        first
    }
    .filter(|&(held, _)| scepter && held.ability != spell.ability);
    book.remove_grants(|source| matches!(source, SlotProvenance::Stolen { .. }));
    let fresh = AbilityState {
        id: spell.ability,
        level: spell.level,
        cooldown,
        auto_cast: false,
    };
    push_grant(book, spell, fresh, false)
        && kept.is_none_or(|(held, state)| push_grant(book, held, state, true))
        && book.attach_stolen_companions(std::iter::empty())
}

/// The HUD of a book holding Spell Steal; `ready` names the companions that can act now.
///
/// A stolen spell shows in its slot (3, or 4 for the Scepter's second), and a companion of it
/// that can act takes its place there. Slot 7 holds the other of the pair: the first stolen
/// spell's when it has companions, unless only the second's can act, so every companion and
/// every spell of a companion acting stays reachable.
pub(crate) fn spell_steal_layout(
    book: &AbilityBook,
    ready: impl Fn(Ab) -> bool,
) -> Option<HudSlots> {
    let steal = book
        .slots
        .iter()
        .position(|held| held.id == Ab::SPELL_STEAL)?;
    let mut hud: HudSlots = [None; MAX_ABILITY_SLOTS];
    lay_out_native_basics(book, steal, &ready, &mut hud);
    hud[usize::from(SPELL_STEAL_HUD_SLOT)] = Some(to_entry(steal));
    hud[usize::from(INNATE_HUD_SLOT)] = (0..book.slots.len())
        .find(|&at| is_hero_innate(book.slots[at].id))
        .map(to_entry);
    // The other of each stolen spell's pair, and whether a companion of the spell acts.
    let mut others = [None; 2];
    for (second, place) in [(false, STOLEN_HUD_SLOT), (true, STOLEN_HUD_SLOT + 1)] {
        let Some((spell, _)) = held_grant(book, second) else {
            continue;
        };
        let primary = book
            .slots
            .iter()
            .position(|held| held.id == spell.ability)
            .map(to_entry);
        let Some(first) = companion_entries(book, spell.ability).next() else {
            hud[usize::from(place)] = primary;
            continue;
        };
        let acting = companion_entries(book, spell.ability).find(|&at| ready(book.slots[at].id));
        hud[usize::from(place)] = acting.map(to_entry).or(primary);
        let other = if acting.is_some() {
            primary
        } else {
            Some(to_entry(first))
        };
        others[usize::from(second)] = Some((other, acting.is_some()));
    }
    let [first, second] = others;
    let shown = match (first, second) {
        (Some((_, false)), Some((other, true))) | (None, Some((other, _))) => other,
        (Some((other, _)), _) => other,
        (None, None) => None,
    };
    hud[usize::from(COMPANION_HUD_SLOT)] = shown;
    Some(hud)
}

/// The holder's own basics at 0, 1 and 2, each shown as the companion of it that can act.
fn lay_out_native_basics(
    book: &AbilityBook,
    steal: usize,
    ready: &impl Fn(Ab) -> bool,
    hud: &mut HudSlots,
) {
    let entry = |id: Ab| {
        book.slots
            .iter()
            .position(|held| held.id == id)
            .map(to_entry)
    };
    let mut basics = (0..book.slots.len()).filter(|&at| {
        let id = book.slots[at].id;
        book.provenance(at) == SlotProvenance::NativeFixed
            && at != steal
            && !is_linked_sub_ability(id)
            && !is_hero_innate(id)
    });
    for slot in hud.iter_mut().take(usize::from(STOLEN_HUD_SLOT)) {
        *slot = basics.next().map(|at| {
            let subs = companion_actions(book.slots[at].id);
            let shown = subs.iter().copied().find(|&id| ready(id));
            shown.and_then(entry).unwrap_or(to_entry(at))
        });
    }
}

fn to_entry(at: usize) -> u8 {
    u8::try_from(at).expect("a book entry index fits in a byte")
}

impl World {
    /// R — Spell Steal: the target's last stealable spell flies back to the caster.
    pub(crate) fn cast_spell_steal(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::SPELL_STEAL, target, None, false) else {
            return false;
        };
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, Ab::SPELL_STEAL, true)
        {
            return true;
        }
        let Some(source) = self.rubick.source_of(uc.target) else {
            return false;
        };
        let room = self
            .abilities
            .get(caster)
            .is_some_and(|book| can_grant(book, source.ability));
        if !room || self.rubick.flights.len() >= MAX_STEAL_FLIGHTS {
            return false;
        }
        let held = self.carried_level(uc.target, source.ability);
        let donor_orbs = self.donor_orbs(uc.target, source.ability);
        let speed = self
            .lv_int(caster, &RUBICK_SPELL_STEAL_V.projectile_speed, level)
            .max(1);
        self.rubick.flights.push(SpellStealFlight {
            thief: caster,
            donor: uc.target,
            pos: uc.to,
            speed_per_tick: Fixed::from_ratio(speed, rules::TICKS_PER_SECOND as i32),
            ability: source.ability,
            level: if held > 0 { held } else { source.level },
            donor_orbs,
        });
        true
    }

    /// The orb levels a stolen invoked spell keeps from its donor: zeros for any other spell.
    fn donor_orbs(&self, donor: Entity, ability: Ab) -> [u8; 3] {
        use bota_core::heroes::invoker::{INVOKED_SPELLS, ORBS};
        if !INVOKED_SPELLS.contains(&ability) {
            return [0; 3];
        }
        ORBS.map(|orb| self.orb_level(donor, orb))
    }

    /// What every cast of an ability tells Rubick's spells: a stolen spell's shorter cooldown, the
    /// caster's last stealable spell, and Curiosity's watchers.
    pub(super) fn on_ability_cast_rubick(&mut self, caster: Entity, at: usize, ability: Ab) {
        self.shorten_stolen_cooldown(caster, at);
        self.note_steal_source(caster, ability);
        self.note_curiosity_cast(caster);
    }

    fn shorten_stolen_cooldown(&mut self, caster: Entity, at: usize) {
        let Some(book) = self.abilities.get(caster) else {
            return;
        };
        if !matches!(book.provenance(at), SlotProvenance::Stolen { .. }) {
            return;
        }
        let rank = usize::from(self.carried_level(caster, Ab::SPELL_STEAL).max(1) - 1);
        let cut = self.lv_int(
            caster,
            &RUBICK_SPELL_STEAL_V.stolen_spell_cooldown_percent,
            rank,
        );
        let keep = u32::try_from((100 - cut).clamp(0, 100)).unwrap_or(100);
        if let Some(held) = self
            .abilities
            .get_mut(caster)
            .and_then(|book| book.slots.get_mut(at))
        {
            held.cooldown = held.cooldown * keep / 100;
        }
    }

    /// Remembers `ability` as the caster's last stealable spell, counting a sub-ability as the
    /// spell it belongs to, while anything in the match holds Spell Steal.
    fn note_steal_source(&mut self, caster: Entity, ability: Ab) {
        if !self.is_non_illusion_hero(caster)
            || !self.has_carriers(&[Carrier::Ability(Ab::SPELL_STEAL)])
        {
            return;
        }
        let Some(book) = self.abilities.get(caster) else {
            return;
        };
        // A companion action counts as its own spell (Shodo Sai's for its parry cancel, not the
        // Kazurai Katana that bundles both); another linked ability as the spell it is drafted with.
        let parent_by = |relation: fn(Ab) -> &'static [Ab]| {
            book.slots
                .iter()
                .map(|held| held.id)
                .find(|&held| relation(held).contains(&ability))
        };
        let parent = if is_linked_sub_ability(ability) {
            parent_by(companion_actions).or_else(|| parent_by(draft_bundle))
        } else {
            Some(ability)
        };
        let Some(spell) = parent.filter(|&spell| stealable(spell)) else {
            return;
        };
        let level = self.carried_level(caster, spell).max(1);
        let sources = &mut self.rubick.sources;
        sources.retain(|source| source.caster != caster);
        if sources.len() >= MAX_STEAL_SOURCES {
            sources.remove(0);
        }
        sources.push(StealSource {
            caster,
            ability: spell,
            level,
        });
    }

    pub(super) fn tick_spell_steal(&mut self) {
        let world = &self.entities;
        self.rubick
            .sources
            .retain(|source| world.contains(source.caster));
        let now = self.tick;
        self.rubick
            .history
            .retain(|held| held.active_until() > now && world.contains(held.thief));
        let mut flights = std::mem::take(&mut self.rubick.flights);
        flights.retain_mut(|flight| self.advance_steal_flight(flight));
        flights.append(&mut self.rubick.flights);
        self.rubick.flights = flights;
        self.lay_out_spell_steal_holders();
    }

    fn advance_steal_flight(&mut self, flight: &mut SpellStealFlight) -> bool {
        let Some(home) = self.pos(flight.thief).filter(|_| self.alive(flight.thief)) else {
            return false;
        };
        flight.pos = bota_core::move_towards(flight.pos, home, flight.speed_per_tick);
        if flight.pos != home {
            return true;
        }
        let granted = self.grant_stolen_spell(
            flight.thief,
            flight.ability,
            flight.level,
            flight.donor_orbs,
        );
        if granted {
            self.note_curiosity_steal(flight.thief, flight.donor);
        }
        false
    }

    /// Writes a stolen spell into `thief`'s book for Spell Steal's duration, its donor's orb
    /// levels with it; whatever the steal replaces is lost ([`World::on_ability_lost`]).
    pub(crate) fn grant_stolen_spell(
        &mut self,
        thief: Entity,
        ability: Ab,
        level: u8,
        donor_orbs: [u8; 3],
    ) -> bool {
        let rank = usize::from(self.carried_level(thief, Ab::SPELL_STEAL).max(1) - 1);
        let duration = self
            .lv_ticks(thief, &RUBICK_SPELL_STEAL_V.duration, rank)
            .max(1);
        let spell = StolenSpell {
            ability,
            level,
            grant_id: self.rubick.next_grant_id(),
            expires_at: self.tick + duration,
            cast_point_ms: ability_def(ability).map_or(0, |def| {
                if def.point == 0 || def.behavior.has(bota_core::Behavior::NORMAL_WHEN_STOLEN) {
                    u16::try_from(def.point).unwrap_or(u16::MAX)
                } else {
                    u16::try_from(def.point.min(150)).unwrap_or(150)
                }
            }),
            donor_orbs,
        };
        self.remember_stolen_cooldowns(thief);
        let cooldown = self
            .rubick
            .remembered_ready_at(thief, ability)
            .map_or(0, |ready_at| ready_at.saturating_sub(self.tick));
        let charges = self.rubick.remembered_charges(thief, ability);
        let scepter = self.has_scepter(thief);
        let granted = self
            .edit_ability_book_losing(thief, |book| restock_stolen(book, spell, cooldown, scepter));
        if granted && let Some(saved) = charges {
            self.restore_charge_history(thief, ability, saved);
        }
        self.lay_out_spell_steal(thief);
        granted
    }

    /// Notes the cooldown and spent charges of every spell `thief` holds stolen, so letting one go
    /// and stealing it back cannot renew it (6997 keeps a thief's five last stolen handles).
    pub(crate) fn remember_stolen_cooldowns(&mut self, thief: Entity) {
        let Some(book) = self.abilities.get(thief) else {
            return;
        };
        let mut held = [None; MAX_STOLEN_HISTORY_PER_THIEF];
        for (slot, second) in held.iter_mut().zip([false, true]) {
            *slot = held_grant(book, second).map(|(spell, state)| StolenCooldown {
                thief,
                ability: spell.ability,
                ready_at: self.tick.saturating_add(state.cooldown),
                charges: self.snapshot_charge_history(thief, spell.ability),
            });
        }
        for cooldown in held.into_iter().flatten() {
            self.rubick.remember_cooldown(cooldown);
        }
    }

    fn lay_out_spell_steal_holders(&mut self) {
        let holders = self.snapshot_carrier(Carrier::Ability(Ab::SPELL_STEAL), false);
        for &unit in &holders {
            self.lay_out_spell_steal(unit);
        }
        self.entity_scratch.recycle(holders);
    }

    /// A dead thief loses what it stole; a living one shows the layout its spells call for.
    pub(crate) fn lay_out_spell_steal(&mut self, unit: Entity) {
        let Some(book) = self.abilities.get(unit) else {
            return;
        };
        let stolen = (0..book.slots.len())
            .any(|at| matches!(book.provenance(at), SlotProvenance::Stolen { .. }));
        if stolen && !self.alive(unit) {
            self.remember_stolen_cooldowns(unit);
            self.edit_ability_book_losing(unit, |book| {
                book.remove_grants(|source| matches!(source, SlotProvenance::Stolen { .. }));
                true
            });
        }
        let Some(book) = self.abilities.get(unit) else {
            return;
        };
        let Some(hud) = spell_steal_layout(book, |id| self.companion_ready(unit, id)) else {
            return;
        };
        if book.explicit_hud() != Some(&hud) {
            self.edit_ability_book(unit, |book| book.set_hud_slots(hud));
        }
    }

    /// Whether a companion action can act now, by the state its spell left running: Ethereal
    /// Jaunt while its caster's Illusory Orb flies, Activate Fire Remnant while a remnant
    /// stands, Release while an Ice Blast tracer flies, and so on. One the kit keeps no running
    /// state for is never acting, and stays reachable from the companion slot.
    pub(crate) fn companion_ready(&self, unit: Entity, companion: Ab) -> bool {
        self.companion_ready_opt(unit, companion).unwrap_or(false)
    }

    /// Whether an ability slot is enabled by companion-state rules: `true` for ordinary abilities
    /// and the live companion readiness for sub-abilities tied to an active spell state.
    pub(crate) fn companion_slot_enabled(&self, unit: Entity, ability: Ab) -> bool {
        self.companion_ready_opt(unit, ability).unwrap_or(true)
    }

    fn companion_ready_opt(&self, unit: Entity, companion: Ab) -> Option<bool> {
        Some(match companion {
            Ab::ETHEREAL_JAUNT => self.latest_illusory_orb(unit).is_some(),
            Ab::TELEKINESIS_LAND => self.rubick_lifts(unit, false),
            Ab::TELEKINESIS_LAND_SELF => self.rubick_lifts(unit, true),
            Ab::ACTIVATE_FIRE_REMNANT => {
                let remnants = &self.ember_spirit.remnants;
                remnants.iter().any(|remnant| remnant.owner == unit)
            }
            Ab::ICE_BLAST_RELEASE => self.has_ice_blast_tracer(unit),
            Ab::KUNKKA_RETURN => self.has_active_x_mark(unit),
            Ab::UNSTABLE_CONCOCTION_THROW => self.is_brewing_concoction(unit),
            Ab::FREEZING_FIELD_STOP => self.has_freezing_field(unit),
            Ab::NOTHL_PROJECTION_END => self.is_in_nothl_projection(unit),
            Ab::NIGHTMARE_END => self.has_live_nightmare(unit),
            Ab::ONSLAUGHT_RELEASE => self.is_onslaught_active(unit),
            Ab::CONSUME => self.is_infesting(unit),
            Ab::UNBURROW => self.is_burrowed(unit),
            Ab::RETURN_CHAKRAM => self.can_recall_chakram(unit),
            Ab::SUN_RAY_TOGGLE_MOVE => self.is_phoenix_sun_raying(unit),
            Ab::PRIMAL_SPRING_EARLY => self.is_channeling_primal_spring(unit),
            Ab::UNTRANSFORM => self.is_mischief_active(unit),
            Ab::TRANSFIGURATION => self.has_wukong_arena(unit),
            Ab::SONG_OF_THE_SIREN_CANCEL => self.song_cancel_slot(unit).is_some(),
            Ab::REACTIVE_TAZER_STOP => self.has_active_reactive_tazer(unit),
            Ab::ILLUMINATE_END => self.has_active_illuminate_charge(unit),
            Ab::SOLAR_BIND => self.has_spirit_form(unit),
            Ab::MOVE_SPIRIT => {
                self.can_move_astral_spirit(unit) || self.has_active_astral_spirit(unit)
            }
            Ab::RETURN_SPIRIT => self.has_active_astral_spirit(unit),
            Ab::CONVERGE => self.dawnbreaker.hammers.iter().any(|hammer| {
                hammer.owner == unit
                    && matches!(
                        hammer.phase,
                        crate::game::HammerPhase::Outbound | crate::game::HammerPhase::Paused
                    )
            }),
            Ab::WISP_SPIRITS_IN | Ab::WISP_SPIRITS_OUT => self.wisp_spirits_radius(unit).is_some(),
            Ab::ZEALOT => self
                .chen
                .zealots
                .iter()
                .any(|zealot| zealot.chen == unit && zealot.unit.is_none_or(|u| !self.alive(u))),
            Ab::TAME_THE_BEASTS_CRACK => self.is_channeling_tame_the_beasts(unit),
            Ab::WISP_TETHER_BREAK => self.is_wisp_tethered(unit),
            _ => return None,
        })
    }

    fn holds_stolen(&self, unit: Entity, ability: Ab) -> bool {
        self.abilities.get(unit).is_some_and(|book| {
            (0..book.slots.len()).any(|at| {
                book.slots[at].id == ability
                    && matches!(book.provenance(at), SlotProvenance::Stolen { .. })
            })
        })
    }

    /// Mana Spell Steal's `stolen_mana_reduction` talent takes off a stolen spell's cost.
    pub(crate) fn stolen_mana_reduction(&self, caster: Entity, ability: Ab, level: u8) -> i32 {
        if !self.holds_stolen(caster, ability) {
            return 0;
        }
        let pct = self.lv_int(caster, &RUBICK_SPELL_STEAL_V.stolen_mana_reduction, 0);
        let costs = ability_def(ability)
            .and_then(|def| bota_core::ability_data(def.key))
            .map_or(&[][..], |data| data.mana);
        let rank = usize::from(level.max(1) - 1);
        let base = costs.get(rank).or(costs.last()).copied().unwrap_or(0);
        base * pct.clamp(0, 100) / 100
    }

    /// Spell amplification Spell Steal's `spell_amp_percent` talent adds to a stolen spell's hits.
    pub(crate) fn stolen_spell_amp_bp(&self, source: Option<Entity>, ability: Ab) -> i32 {
        let Some(caster) = source.filter(|&caster| self.holds_stolen(caster, ability)) else {
            return 0;
        };
        let pct = self.lv_int(caster, &RUBICK_SPELL_STEAL_V.spell_amp_percent, 0);
        pct.max(0) * 100
    }
}
