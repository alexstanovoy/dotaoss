use crate::kits::{RubickCuriosityKit, RubickKit};
use dotaoss_core::heroes::rubick::data::RUBICK_SPELL_STEAL_V;
use dotaoss_core::{
    ModifierKind, ability_def, companion_actions, draft_bundle, is_linked_sub_ability, rules,
};
use dotaoss_proto::{AbilityId as Ab, EffectId, Fixed, Inflictor};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::rubick_steal::{
    StolenSpell, can_grant, held_grant, restock_stolen, spell_steal_layout, stealable,
};
use dotaoss_sim::game::{
    CastCx, CastResult, MAX_STEAL_FLIGHTS, MAX_STEAL_SOURCES, MAX_STOLEN_HISTORY_PER_THIEF,
    Modifier, RemovalReason, SlotProvenance, SpellStealFlight, StealSource, StolenCooldown,
    WENT_OFF, World, retain_growing_state,
};

#[dotaoss_derive::kit(RubickStealKit)]
impl World {
    /// R — Spell Steal: the target's last stealable spell flies back to the caster.
    pub fn cast_spell_steal(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        if self.is_reflecting_cast()
            && !self.resolve_unit_spell_target(caster, uc.target, Ab::SPELL_STEAL, true)
        {
            return WENT_OFF;
        }
        let source = self.rubick.source_of(uc.target)?;
        let room = self
            .abilities
            .get(caster)
            .is_some_and(|book| can_grant(book, source.ability));
        if !room || self.rubick.flights.len() >= MAX_STEAL_FLIGHTS {
            return None;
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
        WENT_OFF
    }

    /// What every cast of an ability tells Rubick's spells: a stolen spell's shorter cooldown, the
    /// caster's last stealable spell, and Curiosity's watchers.
    pub fn on_ability_cast_rubick(&mut self, caster: Entity, at: usize, ability: Ab) {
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
        let rank = dotaoss_core::Rank::learned(self.carried_level(caster, Ab::SPELL_STEAL))
            .map_or(0, dotaoss_core::Rank::index);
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

    pub fn tick_spell_steal(&mut self) {
        let world = &self.entities;
        self.rubick
            .sources
            .retain(|source| world.contains(source.caster));
        let now = self.tick;
        self.rubick
            .history
            .retain(|held| held.active_until() > now && world.contains(held.thief));
        retain_growing_state!(self.rubick.flights, |flight| self
            .advance_steal_flight(flight));
        self.lay_out_spell_steal_holders();
    }

    fn advance_steal_flight(&mut self, flight: &mut SpellStealFlight) -> bool {
        let Some(home) = self.pos(flight.thief).filter(|_| self.alive(flight.thief)) else {
            return false;
        };
        flight.pos = dotaoss_core::move_towards(flight.pos, home, flight.speed_per_tick);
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
    pub fn grant_stolen_spell(
        &mut self,
        thief: Entity,
        ability: Ab,
        level: u8,
        donor_orbs: [u8; 3],
    ) -> bool {
        let rank = dotaoss_core::Rank::learned(self.carried_level(thief, Ab::SPELL_STEAL))
            .map_or(0, dotaoss_core::Rank::index);
        let duration = self
            .lv_ticks(thief, &RUBICK_SPELL_STEAL_V.duration, rank)
            .max(1);
        let spell = StolenSpell {
            ability,
            level,
            grant_id: self.rubick.next_grant_id(),
            expires_at: self.tick + duration,
            cast_point_ms: SlotProvenance::stolen_cast_point_ms(ability),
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
        if granted {
            if let Some(saved) = charges {
                self.restore_charge_history(thief, ability, saved);
            }
            self.put_modifier(
                thief,
                Modifier::new(
                    ModifierKind::Marker {
                        effect: EffectId::RUBICK_SPELL_STEAL,
                    },
                    Some(thief),
                    Some(Inflictor::Ability(Ab::SPELL_STEAL)),
                    Some(duration),
                ),
            );
        }
        self.lay_out_spell_steal(thief);
        granted
    }

    /// Notes the cooldown and spent charges of every spell `thief` holds stolen, so letting one go
    /// and stealing it back cannot renew it (6997 keeps a thief's five last stolen handles).
    pub fn remember_stolen_cooldowns(&mut self, thief: Entity) {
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
    pub fn lay_out_spell_steal(&mut self, unit: Entity) {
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
            self.remove_effect(unit, RemovalReason::Death, EffectId::RUBICK_SPELL_STEAL);
        } else if !stolen {
            self.remove_effect(unit, RemovalReason::Expired, EffectId::RUBICK_SPELL_STEAL);
        }
        let Some(book) = self.abilities.get(unit) else {
            return;
        };
        let in_rhapsody = self.is_in_amphibian_rhapsody(unit);
        let Some(hud) = spell_steal_layout(book, in_rhapsody, |id| self.companion_ready(unit, id))
        else {
            return;
        };
        if book.explicit_hud() != Some(&hud) {
            self.edit_ability_book(unit, |book| book.set_hud_slots(hud));
        }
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
            Ab::JETPACK_TOGGLE => self.has_jetpack_left(unit),
            Ab::CONSUME => self.is_infesting(unit),
            Ab::UNBURROW => self.is_burrowed(unit),
            Ab::RETURN_CHAKRAM => self.can_recall_chakram(unit),
            Ab::SUN_RAY_TOGGLE_MOVE => self.is_phoenix_sun_raying(unit),
            Ab::PRIMAL_SPRING_EARLY => self.is_channeling_primal_spring(unit),
            Ab::UNTRANSFORM => self.is_mischief_active(unit),
            Ab::TRANSFIGURATION => self.has_wukong_arena(unit),
            Ab::SONG_OF_THE_SIREN_CANCEL => self.song_cancel_slot(unit).is_some(),
            Ab::REACTIVE_TAZER_STOP => self.has_active_reactive_tazer(unit),
            Ab::FOCUSED_DETONATE => self.has_planted_mad_barrel(unit),
            Ab::ILLUMINATE_END => self.has_active_illuminate_charge(unit),
            Ab::SOLAR_BIND => self.has_spirit_form(unit),
            Ab::MOVE_SPIRIT => {
                self.can_move_astral_spirit(unit) || self.has_active_astral_spirit(unit)
            }
            Ab::RETURN_SPIRIT => {
                self.astral_spirit_can_command(unit) || self.has_active_astral_spirit(unit)
            }
            Ab::CONVERGE => self.dawnbreaker.hammers.iter().any(|hammer| {
                hammer.owner == unit
                    && matches!(
                        hammer.phase,
                        dotaoss_sim::game::HammerPhase::Outbound
                            | dotaoss_sim::game::HammerPhase::Paused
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
            Ab::LAUNCH_SNOWBALL => self
                .tusk
                .snowballs
                .iter()
                .any(|ball| ball.owner == unit && !ball.launched),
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
    pub fn stolen_mana_reduction(&self, caster: Entity, ability: Ab, level: u8) -> i32 {
        if !self.holds_stolen(caster, ability) {
            return 0;
        }
        let pct = self.lv_int(caster, &RUBICK_SPELL_STEAL_V.stolen_mana_reduction, 0);
        let costs = ability_def(ability)
            .and_then(|def| dotaoss_core::ability_data(def.key))
            .map_or(&[][..], |data| data.mana);
        let rank = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
        let base = costs.get(rank).or(costs.last()).copied().unwrap_or(0);
        base * pct.clamp(0, 100) / 100
    }
}
