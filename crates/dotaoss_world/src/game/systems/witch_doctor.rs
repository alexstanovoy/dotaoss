//! Witch Doctor's abilities: Paralyzing Cask, Voodoo Restoration, Maledict,
//! Death Ward, Shard Voodoo Switcheroo, and innate Gris-Gris.

use dotaoss_core::{ModifierKind, UnitTargets, ability_def, is_linked_sub_ability, rules};
use dotaoss_proto::{
    AbilityId, DamageKind, Fixed, Inflictor, ItemId, Target, Team, UnitKind, Vec2,
};

use super::cadence::{beats, period_of, period_of_ms};
use crate::engine::Entity;
use crate::game::{
    AbilityBook, AbilityState, AreaQuery, CaskBounce, CooldownAdjust, DeathWardAttack, GoldPool,
    Hit, Missed, Modifier, Pierce, TrackingPayload, TrackingProjectile, World,
};

const THIRD_MS_PER_TICK: u16 = 100;

fn sync_drafted_extras(book: &mut AbilityBook, has_shard: bool, has_scepter: bool) {
    let mut existing = [AbilityId(0); crate::game::MAX_BOOK_ENTRIES];
    let mut count = 0;
    for (at, slot) in book.slots.iter().enumerate() {
        if matches!(
            book.provenance(at),
            crate::game::SlotProvenance::Stolen { .. }
                | crate::game::SlotProvenance::MorphedOverlay { .. }
        ) {
            continue;
        }
        if count < existing.len() {
            existing[count] = slot.id;
            count += 1;
        }
    }
    for &id in &existing[..count] {
        for &sub in dotaoss_core::draft_bundle(id) {
            insert_drafted_extra(book, sub);
        }
        if has_scepter && let Some(sub) = dotaoss_core::scepter_granted_ability(id) {
            insert_drafted_upgrade(book, sub);
        }
        if has_shard && let Some(sub) = dotaoss_core::shard_granted_ability(id) {
            insert_drafted_upgrade(book, sub);
        }
    }
}

fn linked_ability_levels(book: &AbilityBook) -> impl Iterator<Item = (AbilityId, u8)> + '_ {
    book.slots.iter().flat_map(|slot| {
        dotaoss_core::draft_bundle(slot.id)
            .iter()
            .copied()
            .filter(|sub| {
                !matches!(
                    *sub,
                    AbilityId::RAZE_MID | AbilityId::RAZE_FAR | AbilityId::STONE_CALLER
                ) && !(slot.id == AbilityId::WUKONGS_COMMAND
                    && matches!(*sub, AbilityId::MISCHIEF | AbilityId::UNTRANSFORM))
            })
            .map(move |sub| (sub, slot.level))
    })
}

fn sync_ability_levels(
    book: &mut AbilityBook,
    ad: bool,
    has_shard: bool,
    has_scepter: bool,
    can_unburrow: bool,
    linked_levels: &[(AbilityId, u8)],
) -> (bool, bool) {
    let time_lapse = book
        .slots
        .iter()
        .find(|s| s.id == AbilityId::TIME_LAPSE)
        .copied();
    let reality = u8::from(
        book.slots
            .iter()
            .any(|s| matches!(s.id, AbilityId::SHADOW_STEP | AbilityId::HAUNT) && s.level > 0),
    );
    let realm = through_the_realm_level(book, ad, has_shard);
    let linked_rank = |parent| {
        book.slots
            .iter()
            .find(|slot| slot.id == parent)
            .map_or(0, |slot| slot.level)
    };
    let fling = linked_rank(AbilityId::DIVIDED_WE_STAND);
    let cleanse = linked_rank(AbilityId::DEMONIC_PURGE);
    let native_companions = [
        (AbilityId::WOLF_BITE, linked_rank(AbilityId::SHAPESHIFT)),
        (
            AbilityId::PSIONIC_PROJECTION,
            linked_rank(AbilityId::PSIONIC_TRAP),
        ),
        (
            AbilityId::MINEFIELD_SIGN,
            linked_rank(AbilityId::PROXIMITY_MINES),
        ),
    ];
    let edda = book.edda_skill;
    let parent_level = |id| {
        linked_levels
            .iter()
            .find(|&&(sub, _)| sub == id)
            .map(|&(_, rank)| rank)
    };
    let mut enable_lh = false;
    let mut changed = false;
    for slot in &mut book.slots {
        let Some(def) = ability_def(slot.id) else {
            continue;
        };
        let before = *slot;
        if !ad
            && native_companions
                .iter()
                .any(|&(id, rank)| id == slot.id && rank > 0)
        {
            slot.level = slot.level.max(1);
        }
        if !ad && slot.id == AbilityId::FLING_RELEASE {
            slot.level = fling;
        } else if !ad && slot.id == AbilityId::DEMONIC_CLEANSE {
            if has_shard {
                slot.level = cleanse.max(1);
            }
        } else if def.granted_by_shard && def.granted_by_scepter && ad {
            slot.level = u8::from(has_shard || has_scepter);
        } else if def.granted_by_shard {
            enable_lh |= slot.id == AbilityId::LIGHTNING_HANDS && slot.level == 0 && has_shard;
            slot.level = if slot.id == AbilityId::THROUGH_THE_REALM {
                realm
            } else {
                u8::from(has_shard).max(if ad { 0 } else { slot.level })
            };
        } else if slot.id == AbilityId::UNBURROW {
            slot.level = u8::from(can_unburrow).max(if ad { 0 } else { slot.level });
        } else if slot.id == AbilityId::TIME_LAPSE_ALLY {
            let parent = time_lapse.filter(|_| has_scepter || !ad);
            slot.level = parent
                .map_or(0, |held| held.level.min(def.max_level))
                .max(u8::from(has_scepter && !ad))
                .max(if ad { 0 } else { slot.level });
            if has_scepter && let Some(parent) = parent {
                slot.cooldown = parent.cooldown;
            }
        } else if def.granted_by_scepter || (ad && slot.id == AbilityId::SIDE_GUNNER) {
            slot.level = u8::from(has_scepter).max(if ad { 0 } else { slot.level });
        } else if slot.id == AbilityId::REALITY {
            slot.level = reality;
        } else if slot.id == AbilityId::REEL_IN {
            slot.level = parent_level(AbilityId::REEL_IN_AD)
                .unwrap_or(0)
                .min(def.max_level);
        } else if let Some(parent) = parent_level(slot.id) {
            let next = parent.min(def.max_level + u8::from(edda_rank(edda, slot.id, def)));
            if slot.id == AbilityId::KEEN_TELEPORT && slot.level == 0 && next > 0 {
                slot.cooldown = dotaoss_core::heroes::tinker::KEEN_STARTING_COOLDOWN;
            }
            slot.level = next;
        }
        changed |= *slot != before;
    }
    (changed, enable_lh)
}

/// Whether a linked companion holds Eldwurm's Edda rank: it shares the enhanced learn group
/// and has as many ranks as the parent of that group, so its ranks follow the parent's.
fn edda_rank(
    edda: Option<AbilityId>,
    companion: AbilityId,
    def: &dotaoss_core::AbilityDef,
) -> bool {
    let group = dotaoss_core::learn_group(companion);
    edda == Some(group)
        && ability_def(group).is_some_and(|parent| parent.max_level == def.max_level)
}

fn through_the_realm_level(book: &AbilityBook, ad: bool, has_shard: bool) -> u8 {
    if ad && !has_shard {
        return 0;
    }
    let minimum = u8::from(ad);
    book.slots
        .iter()
        .find(|s| s.id == AbilityId::NOTHL_PROJECTION)
        .map_or(minimum, |s| s.level.max(minimum))
}

fn insert_drafted_upgrade(book: &mut AbilityBook, id: AbilityId) {
    insert_drafted_extra(book, id);
    for &sub in dotaoss_core::draft_bundle(id) {
        insert_drafted_extra(book, sub);
    }
}

fn is_linked_tail_slot(id: AbilityId) -> bool {
    // The razes share a skill point and sit with the drafted attacks.
    is_linked_sub_ability(id)
        && !matches!(
            id,
            AbilityId::RAZE_MID
                | AbilityId::RAZE_FAR
                | AbilityId::STONE_FORM_SELF_CAST
                | AbilityId::STONE_CALLER
        )
}

fn is_passive_tail_slot(id: AbilityId) -> bool {
    id == AbilityId::SIDE_GUNNER
        || World::is_souvenir_slot(id)
        || dotaoss_core::ABILITIES[usize::from(id.0)].every_unit
        || (dotaoss_core::is_hero_innate(id) && ability_def(id).is_none_or(|def| def.passive))
        || ability_def(id)
            .is_some_and(|def| def.passive && (def.granted_by_shard || def.granted_by_scepter))
}

fn insert_drafted_extra(book: &mut AbilityBook, id: AbilityId) {
    if book.slots.iter().any(|slot| {
        slot.id == id
            || (slot.id == AbilityId::ROLLUP_STOP && id == AbilityId::ROLLUP)
            || (id == AbilityId::EMPTY_SOUVENIR && World::is_souvenir_slot(slot.id))
    }) {
        return;
    }
    let follows_upgrades =
        id == AbilityId::SIDE_GUNNER || id == AbilityId::EMPTY_SOUVENIR || is_linked_tail_slot(id);
    let position = book
        .slots
        .iter()
        .position(|slot| {
            is_passive_tail_slot(slot.id) || (!follows_upgrades && is_linked_tail_slot(slot.id))
        })
        .unwrap_or(book.slots.len());
    book.insert_native_entry(
        position,
        AbilityState {
            id,
            level: u8::from(matches!(
                id,
                AbilityId::EMPTY_SOUVENIR | AbilityId::STONE_CALLER
            )),
            cooldown: 0,
            auto_cast: false,
        },
    );
}

/// What one pulse of Voodoo Restoration makes of `per_second`, in thousandths.
const fn voodoo_pulse(per_second: i32) -> i32 {
    per_second * rules::VOODOO_RESTORATION_INTERVAL.0 as i32
}

impl World {
    pub(crate) fn is_switcheroo_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, ModifierKind::VoodooSwitcheroo)
    }

    pub(crate) fn is_voodoo_restoration_on(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, ModifierKind::VoodooRestorationAura { .. }))
        })
    }

    /// Synchronizes upgrade-granted and linked ability slots with each hero's kit.
    pub(crate) fn sync_shard_abilities(&mut self) {
        let ad = self.drafted_kits.enabled;
        let mut linked_levels = std::mem::take(&mut self.linked_ability_scratch);
        let mut heroes = self.entity_scratch.take();
        self.kit_carrying_heroes_into(&mut heroes);
        for &hero in &heroes {
            let has_shard = self.has_shard(hero);
            let has_scepter = self.has_scepter(hero);
            let can_unburrow = has_scepter || self.is_burrowed(hero);
            if !has_scepter {
                self.drop_reverse_time_walk(hero);
            }
            let Some(book) = self.abilities.get_mut_untracked(hero) else {
                continue;
            };
            let slots = book.slots.len();
            if ad {
                sync_drafted_extras(book, has_shard, has_scepter);
            }
            linked_levels.extend(linked_ability_levels(book));
            let (changed, enable_lh) = sync_ability_levels(
                book,
                ad,
                has_shard,
                has_scepter,
                can_unburrow,
                &linked_levels,
            );
            if changed || book.slots.len() != slots {
                self.abilities.mark_changed(hero);
            }
            linked_levels.clear();
            if enable_lh {
                self.enable_lightning_hands(hero);
            }
        }
        self.entity_scratch.recycle(heroes);
        self.linked_ability_scratch = linked_levels;
    }

    fn cask_stun_ticks(&self, target: Entity) -> u16 {
        if self.kind.get(target) == Some(&UnitKind::Hero) {
            rules::PARALYZING_CASK_HERO_STUN_TICKS
        } else {
            rules::PARALYZING_CASK_CREEP_STUN_TICKS
        }
    }

    /// Casts Paralyzing Cask at an enemy hero or basic unit (non-disjointable bouncing projectile).
    pub(crate) fn cast_paralyzing_cask(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        assert!(level <= rules::PARALYZING_CASK_BASE_DAMAGE.len());
        let ab = AbilityId::PARALYZING_CASK;
        let Some((on, false)) = self.resolve_ability_unit_target(
            caster,
            ab,
            target,
            Some(rules::PARALYZING_CASK_RANGE),
            false,
        ) else {
            return false;
        };
        let (Some(from), Some(to), Some(side)) = (
            self.pos(caster),
            self.pos(on),
            self.team.get(caster).copied(),
        ) else {
            return false;
        };
        let bounces = self
            .talented(caster, rules::PARALYZING_CASK_BOUNCES_VALUE, level)
            .trunc()
            .clamp(0, 255) as u8;
        let bounce_range = self.ability_reach_units(
            caster,
            AbilityId::PARALYZING_CASK,
            rules::PARALYZING_CASK_BOUNCE_RANGE,
        );
        let proj = TrackingProjectile {
            owner: caster,
            target: on,
            last_pos: to,
            speed: rules::PARALYZING_CASK_SPEED,
            disjointable: false,
            payload: TrackingPayload::ParalyzingCask {
                bounces_left: bounces,
                bounce_index: 0,
                base_damage: dotaoss_core::ability_rank_value(
                    &rules::PARALYZING_CASK_BASE_DAMAGE,
                    level,
                ),
                bounce_bonus_damage: rules::PARALYZING_CASK_BOUNCE_BONUS_DAMAGE,
                stun_ticks: self.cask_stun_ticks(on),
                bounce_range,
                bounce_delay_ticks: rules::PARALYZING_CASK_BOUNCE_DELAY_TICKS,
                source_team: side,
                primary: true,
                level: (level + 1) as u8,
                reflected: self.item_wave_c.reflecting,
            },
        };
        self.spawn_tracking_projectile(from, side, proj);
        true
    }

    /// Resolves a Paralyzing Cask impact and schedules its delayed bounce if bounces remain.
    pub(crate) fn paralyzing_cask_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::ParalyzingCask {
            bounces_left,
            bounce_index,
            base_damage,
            bounce_bonus_damage,
            stun_ticks,
            bounce_range,
            bounce_delay_ticks,
            source_team,
            primary,
            level,
            reflected,
        } = proj.payload
        else {
            return;
        };
        let ab = AbilityId::PARALYZING_CASK;
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            proj.owner,
            proj.target,
            proj.last_pos,
        );
        if primary
            && self.check_ability_spell_shield(
                proj.owner,
                proj.target,
                ab,
                level,
                source_team,
                reflected,
            )
        {
            return;
        }
        if !self.is_spell_blocked(proj.target, false) {
            let dmg = dotaoss_core::paralyzing_cask_damage(
                base_damage,
                bounce_bonus_damage,
                bounce_index,
            );
            self.push_spell_hit(Some(proj.owner), ab, proj.target, dmg, DamageKind::Magical);
            self.apply_ability_mod(
                proj.target,
                ModifierKind::Stunned,
                Some(proj.owner),
                ab,
                Some(u32::from(stun_ticks)),
            );
        }
        if bounces_left > 0 {
            let next = TrackingPayload::ParalyzingCask {
                bounces_left: bounces_left - 1,
                bounce_index: bounce_index.saturating_add(1),
                base_damage,
                bounce_bonus_damage,
                stun_ticks,
                bounce_range,
                bounce_delay_ticks,
                source_team,
                primary: false,
                level,
                reflected,
            };
            if self.witch_doctor.cask_bounces.len() >= crate::game::MAX_CASK_BOUNCES {
                self.witch_doctor.cask_bounces.remove(0);
            }
            self.witch_doctor.cask_bounces.push(CaskBounce {
                owner: proj.owner,
                team: source_team,
                from_target: proj.target,
                pos: proj.last_pos,
                wait_ticks: bounce_delay_ticks,
                payload: next,
            });
        }
    }

    /// Toggles Voodoo Restoration ON/OFF (`IGNORE_CHANNEL` — never interrupts Death Ward).
    pub(crate) fn toggle_voodoo_restoration(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.is_voodoo_restoration_on(caster) {
            self.voodoo_restoration_off(caster);
            return true;
        }
        let kind = ModifierKind::VoodooRestorationAura {
            level: level as u8,
            since: self.tick,
        };
        self.apply_ability_mod(
            caster,
            kind,
            Some(caster),
            AbilityId::VOODOO_RESTORATION,
            None,
        );
        self.refresh_voodoo_restoration_aura(caster, level as u8);
        true
    }

    pub(crate) fn voodoo_restoration_off(&mut self, owner: Entity) {
        self.remove_modifiers_where(owner, crate::game::RemovalReason::Replaced, |h| {
            matches!(h.kind, ModifierKind::VoodooRestorationAura { .. })
        });
    }

    /// Ticks Voodoo Restoration aura: pays upkeep mana every `0.33s` and refreshes
    /// `0.5s` (`15`-tick) lingering `VoodooRestorationHeal` buffs on allies in radius.
    pub(crate) fn tick_voodoo_restoration(&mut self, caster: Entity, level: u8, since: u32) {
        if !self.alive(caster) {
            return;
        }
        let elapsed = self.tick.saturating_sub(since);
        let idx = usize::from(level);
        if elapsed > 0 && beats(elapsed, period_of_ms(rules::VOODOO_RESTORATION_INTERVAL)) {
            let mps = self
                .talented(caster, rules::VOODOO_RESTORATION_MANA_PER_SEC_VALUE, idx)
                .0;
            if !self.wtf {
                let upkeep = Fixed::from_ratio(voodoo_pulse(mps), 1_000_000);
                if self.mana.get(caster).map_or(Fixed::ZERO, |m| m.mana) < upkeep {
                    self.voodoo_restoration_off(caster);
                    return;
                }
                self.spend_mana(caster, upkeep);
            }
        }
        self.refresh_voodoo_restoration_aura(caster, level);
    }

    fn refresh_voodoo_restoration_aura(&mut self, caster: Entity, level: u8) {
        let (Some(at), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return;
        };
        let idx = usize::from(level);
        let radius = self.ability_reach(
            caster,
            AbilityId::VOODOO_RESTORATION,
            rules::VOODOO_RESTORATION_RADIUS,
        );
        let heal_per_sec =
            dotaoss_core::ability_rank_value(&rules::VOODOO_RESTORATION_HEAL_PER_SEC, idx);
        let bonus_pct = self
            .talented(caster, rules::VOODOO_RESTORATION_BONUS_HEAL_PCT_VALUE, idx)
            .trunc()
            .clamp(0, 255) as u8;
        let query = AreaQuery::allies(side, at, radius, Pierce::Bkb);
        let linger = Some(rules::VOODOO_RESTORATION_LINGER_TICKS);
        for ally in self.area_targets(query) {
            let since = self
                .modifiers
                .get(ally)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        ModifierKind::VoodooRestorationHeal { since, .. }
                            if h.source == Some(caster) =>
                        {
                            Some(since)
                        }
                        _ => None,
                    })
                })
                .unwrap_or(self.tick);
            self.apply_ability_mod(
                ally,
                ModifierKind::VoodooRestorationHeal {
                    heal_per_sec,
                    bonus_pct,
                    since,
                },
                Some(caster),
                AbilityId::VOODOO_RESTORATION,
                linger,
            );
        }
    }

    /// Pulses Voodoo Restoration healing every `0.33s` while active or lingering. The beats do not
    /// drift to ten ticks apart: the tenth comes 9 after the ninth (Dota 7.42a, build 7029).
    pub(crate) fn tick_voodoo_restoration_heal(
        &mut self,
        entity: Entity,
        source: Option<Entity>,
        heal_per_sec: i32,
        bonus_pct: u8,
        since: u32,
    ) {
        let elapsed = self.tick.saturating_sub(since);
        if elapsed == 0
            || !beats(elapsed, period_of_ms(rules::VOODOO_RESTORATION_INTERVAL))
            || !self.alive(entity)
            || self.stats.get(entity).is_some_and(|s| s.invulnerable)
        {
            return;
        }
        let base = Fixed::from_ratio(voodoo_pulse(heal_per_sec), 1000);
        let bonus = if bonus_pct > 0 {
            Fixed::from_ratio(
                voodoo_pulse(
                    self.stats.get(entity).map_or(0, |s| s.max_hp.to_int()) * i32::from(bonus_pct),
                ),
                100_000,
            )
        } else {
            Fixed::ZERO
        };
        let healed = super::restoration::heal_from(
            source,
            entity,
            base + bonus,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if let Some(source) = source {
            self.tell_healed(
                (source, Inflictor::Ability(AbilityId::VOODOO_RESTORATION)),
                entity,
                healed.to_int(),
                0,
            );
        }
    }

    /// Casts Maledict in a `200`-radius AoE (widened by AoE), affecting enemy real heroes only.
    pub(crate) fn cast_maledict(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        assert!(level <= rules::MALEDICT_DPS.len());
        let Target::Pos(center) = target else {
            return false;
        };
        let Some(side) = self
            .alive(caster)
            .then(|| self.team.get(caster).copied())
            .flatten()
        else {
            return false;
        };
        let radius = self.ability_reach(caster, AbilityId::MALEDICT, rules::MALEDICT_RADIUS);
        let dur = self
            .talented(caster, rules::MALEDICT_DURATION_VALUE, level)
            .secs()
            .ticks();
        let bursts = self
            .talented(caster, rules::MALEDICT_BURSTS_VALUE, level)
            .trunc()
            .clamp(1, 255) as u8;
        let interval = (dur / u32::from(bursts)).max(1) as u16;
        let spread_pct = self
            .talented(caster, rules::MALEDICT_SPREAD_PCT_VALUE, level)
            .trunc()
            .clamp(0, 100) as u8;
        let spread_radius = self
            .talented(caster, rules::MALEDICT_SPREAD_RADIUS_VALUE, level)
            .trunc();
        let dps = dotaoss_core::ability_rank_value(&rules::MALEDICT_DPS, level);
        for victim in self.area_targets(AreaQuery::enemies(side, center, radius, Pierce::NoBkb)) {
            if (self.is_hero_or_creep_hero(victim) || self.is_player_owned_unit(victim))
                && !self.wears_illusion(victim)
            {
                let kind = ModifierKind::Maledict {
                    dps: dps as i16,
                    burst_pct: dotaoss_core::ability_rank_value(&rules::MALEDICT_BURST_PCT, level)
                        as u8,
                    start_hp: self.health.get(victim).map_or(0, |h| h.hp.to_int()),
                    burst_interval: interval,
                    bursts_done: 0,
                    total_bursts: bursts,
                    since: self.tick,
                    spread_pct,
                    spread_radius: spread_radius as u16,
                };
                self.apply_ability_mod(
                    victim,
                    kind,
                    Some(caster),
                    AbilityId::MALEDICT,
                    Some(dur + 1),
                );
                if dps / 2 > 0 {
                    self.push_spell_hit(
                        Some(caster),
                        AbilityId::MALEDICT,
                        victim,
                        dps / 2,
                        DamageKind::Magical,
                    );
                }
            }
        }
        true
    }

    /// Ticks Maledict: `0.5s` base Magical DoT + periodic lost-HP bursts.
    pub(crate) fn tick_maledict(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::Maledict {
            dps,
            burst_pct,
            start_hp,
            burst_interval,
            bursts_done,
            total_bursts,
            since,
            spread_pct,
            spread_radius,
        } = modifier.kind
        else {
            return;
        };
        if !self.alive(entity) {
            return;
        }
        let (elapsed, ab) = (self.tick.saturating_sub(since), AbilityId::MALEDICT);
        if elapsed > 0
            && beats(elapsed, period_of(rules::MALEDICT_DOT_INTERVAL_TICKS))
            && !self.is_spell_blocked(entity, false)
            && i32::from(dps) / 2 > 0
        {
            self.push_spell_hit(
                modifier.source,
                ab,
                entity,
                i32::from(dps) / 2,
                DamageKind::Magical,
            );
        }
        let due = if modifier.ticks_left == Some(1) {
            total_bursts
        } else {
            (elapsed / u32::from(burst_interval.max(1))).min(u32::from(total_bursts)) as u8
        };
        if due > bursts_done {
            if !self.is_spell_blocked(entity, false) {
                let burst = |world: &Self| {
                    let left = world.health.get(entity).map_or(0, |h| h.hp.to_int());
                    dotaoss_core::maledict_burst_damage(start_hp, left, burst_pct)
                };
                let dmg = burst(self);
                if dmg > 0 {
                    self.resolve_single_hit_now(Hit::spell_damage(
                        modifier.source,
                        Some(Inflictor::Ability(ab)),
                        entity,
                        dmg,
                        DamageKind::Magical,
                    ));
                    if let Some(caster) = modifier.source
                        && let Some(from) = self.pos(entity)
                        && let Some(side) = self.team.get(caster).copied()
                        && spread_pct > 0
                        && spread_radius > 0
                    {
                        // What spreads is a burst of the health lost by now, this one's own share
                        // among it, and whole: the script's `spread_pct` only turns it on
                        // (Dota 7.42a, build 7029).
                        let damage = burst(self);
                        for target in self.area_targets(AreaQuery::enemies(
                            side,
                            from,
                            rules::units(i32::from(spread_radius)),
                            Pierce::NoBkb,
                        )) {
                            if target != entity
                                && damage > 0
                                && let Some(last_pos) = self.pos(target)
                            {
                                self.spawn_tracking_projectile(
                                    from,
                                    side,
                                    TrackingProjectile {
                                        owner: caster,
                                        target,
                                        last_pos,
                                        speed: rules::MALEDICT_SPREAD_SPEED,
                                        disjointable: true,
                                        payload: TrackingPayload::MaledictSpread { damage },
                                    },
                                );
                            }
                        }
                    }
                }
            }
            if let Some(on_it) = self.modifiers.get_mut(entity)
                && let Some(held) = on_it
                    .iter_mut()
                    .find(|h| h.kind == modifier.kind && h.source == modifier.source)
                && let ModifierKind::Maledict {
                    bursts_done: ref mut done,
                    ..
                } = held.kind
            {
                *done = due;
            }
        }
    }

    pub(crate) fn maledict_spread_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::MaledictSpread { damage } = proj.payload else {
            return;
        };
        let ab = AbilityId::MALEDICT;
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            proj.owner,
            proj.target,
            proj.last_pos,
        );
        if self.alive(proj.target) && !self.is_spell_blocked(proj.target, false) {
            self.push_spell_hit(
                Some(proj.owner),
                ab,
                proj.target,
                damage,
                DamageKind::Magical,
            );
        }
    }

    pub(crate) fn death_ward_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let Target::Pos(pos) = target else {
            return None;
        };
        if !self.alive(caster) {
            return None;
        }
        self.spawn_death_ward(
            caster,
            pos,
            rules::DEATH_WARD_CHANNEL_TICKS,
            dotaoss_core::death_ward_interval_third_ms(0),
            AbilityId::DEATH_WARD,
        );
        Some(CooldownAdjust::None)
    }

    pub(crate) fn death_ward_holds(&mut self, caster: Entity, _target: Target) -> bool {
        self.alive(caster)
            && self
                .timed_summons
                .iter()
                .any(|ward| ward.owner == caster && ward.ability == AbilityId::DEATH_WARD)
    }

    pub(crate) fn death_ward_ends(&mut self, caster: Entity, _target: Target) {
        self.clear_death_wards(caster, false);
    }

    #[inline(never)]
    pub(crate) fn clear_death_wards(&mut self, caster: Entity, include_switcheroo: bool) {
        let wards: Vec<_> = self
            .timed_summons
            .iter()
            .filter(|ward| {
                ward.owner == caster
                    && (ward.ability == AbilityId::DEATH_WARD
                        || (include_switcheroo && ward.ability == AbilityId::VOODOO_SWITCHEROO))
            })
            .map(|ward| ward.entity)
            .collect();
        for ward in wards {
            self.despawn(ward);
        }
    }

    /// Casts Shard-granted Voodoo Switcheroo: hides & makes WD invulnerable for `2.5s` while
    /// spawning a `-45` AS Death Ward at his position. Without Death Ward learned, Dota 7.42a
    /// build 6997 still settles mana and cooldown without hiding Witch Doctor or spawning a ward.
    pub(crate) fn cast_voodoo_switcheroo(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || !self.has_shard(caster) {
            return false;
        }
        if self.learned_index(caster, AbilityId::DEATH_WARD).is_none() {
            return true;
        }
        let Some(pos) = self.pos(caster) else {
            return false;
        };
        let dur = rules::VOODOO_SWITCHEROO_DURATION_TICKS;
        self.disjoint(caster);
        self.cancel_action(caster);
        self.apply_ability_mod(
            caster,
            ModifierKind::VoodooSwitcheroo,
            Some(caster),
            AbilityId::VOODOO_SWITCHEROO,
            Some(dur),
        );
        self.spawn_death_ward(
            caster,
            pos,
            dur,
            dotaoss_core::death_ward_interval_third_ms(rules::VOODOO_SWITCHEROO_AS_REDUCTION),
            AbilityId::VOODOO_SWITCHEROO,
        );
        self.ensure_stats(caster);
        true
    }

    fn spawn_death_ward(
        &mut self,
        caster: Entity,
        pos: Vec2,
        ticks: u32,
        interval_third_ms: u16,
        ability: AbilityId,
    ) {
        let lvl = usize::from(self.carried_level(caster, AbilityId::DEATH_WARD).max(1) - 1).min(2);
        let bounce = self
            .talented(caster, rules::DEATH_WARD_BOUNCE_RADIUS_VALUE, lvl)
            .trunc();
        let entity = self.spawn_timed_summon(
            caster,
            ability,
            &dotaoss_core::DEATH_WARD_UNIT,
            pos,
            ticks,
            None,
            1,
        );
        self.give_orders(entity);
        self.death_ward_attack.insert(
            entity,
            DeathWardAttack {
                caster,
                damage: self
                    .talented(caster, rules::DEATH_WARD_DAMAGE_VALUE, lvl)
                    .trunc(),
                range: rules::DEATH_WARD_ATTACK_RANGE[lvl],
                interval_third_ms,
                // It shoots the tick after it comes, and the wait for the next shot starts there.
                accumulated_third_ms: interval_third_ms - 2 * THIRD_MS_PER_TICK,
                bounce_radius: if bounce > 0 {
                    self.ability_reach_units(caster, AbilityId::DEATH_WARD, bounce)
                } else {
                    0
                },
            },
        );
    }

    /// Resolves a Death Ward Pure-damage attack (50% True Strike, Scepter bounce, no lifesteal).
    pub(crate) fn death_ward_shot_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::DeathWardShot {
            damage,
            scepter_lifesteal_pct,
            bounce_radius,
            hit_count,
            mut hit,
        } = proj.payload
        else {
            return;
        };
        let ab = AbilityId::DEATH_WARD;
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            proj.owner,
            proj.target,
            proj.last_pos,
        );
        if !self.alive(proj.target)
            || self
                .stats
                .get(proj.target)
                .is_some_and(|s| s.invulnerable || s.ethereal)
        {
            return;
        }
        let evasion = self.stats.get(proj.target).map_or(0, |s| s.evasion.get());
        if evasion > 0 {
            let miss = (u64::from(evasion)
                * u64::from((100 - rules::DEATH_WARD_BONUS_ACCURACY_PCT).max(0) as u32)
                / 100) as u32;
            if self
                .spell_choice_about(proj.owner, proj.target)
                .below(dotaoss_core::Odds::WHOLE)
                < miss
            {
                self.missed.push_back(Missed {
                    source: Some(proj.owner),
                    target: proj.target,
                });
                return;
            }
        }
        let blow = Hit {
            attack: true,
            spell: false,
            reflected: true,
            pierces: true,
            no_lifesteal: true,
            ..Hit::spell_damage(
                Some(proj.owner),
                Some(Inflictor::Ability(ab)),
                proj.target,
                damage,
                DamageKind::Pure,
            )
            .unamplified()
            .with_pierces_immunity(true)
        };
        self.hits.push_back(blow);
        if bounce_radius > 0
            && usize::from(hit_count) < hit.len()
            && let Some(side) = self.team.get(proj.owner).copied()
        {
            hit[usize::from(hit_count)] = proj.target;
            let next_count = hit_count + 1;
            if let Some((target, to)) = self.find_death_ward_target(
                proj.last_pos,
                side,
                bounce_radius,
                &hit[..usize::from(next_count)],
            ) {
                let next = TrackingProjectile {
                    owner: proj.owner,
                    target,
                    last_pos: to,
                    speed: rules::DEATH_WARD_PROJECTILE_SPEED,
                    disjointable: true,
                    payload: TrackingPayload::DeathWardShot {
                        damage,
                        scepter_lifesteal_pct,
                        bounce_radius,
                        hit_count: next_count,
                        hit,
                    },
                };
                self.spawn_tracking_projectile(proj.last_pos, side, next);
            }
        }
    }

    fn find_death_ward_target(
        &self,
        center: Vec2,
        side: Team,
        range: i32,
        exclude: &[Entity],
    ) -> Option<(Entity, Vec2)> {
        let kinds = if exclude.is_empty() {
            UnitTargets::HERO
        } else {
            UnitTargets::HERO.and(UnitTargets::CREEP)
        };
        let reach = rules::units(range);
        let query = AreaQuery::enemies(side, center, reach, Pierce::Bkb)
            .of_kinds(kinds)
            .seen_by(side)
            .nearest();
        self.area_targets(query)
            .into_iter()
            .filter_map(|unit| {
                let at = self.pos(unit)?;
                (at.within(center, reach) && !exclude.contains(&unit) && !self.attack_immune(unit))
                    .then_some((unit, at))
            })
            .min_by_key(|&(unit, at)| {
                (
                    !self.is_hero(unit),
                    at.distance_squared(center),
                    unit.index().0,
                )
            })
    }

    fn ordered_death_ward_target(
        &self,
        center: Vec2,
        side: Team,
        range: i32,
        unit: Entity,
    ) -> Option<Vec2> {
        let at = self.pos(unit)?;
        (self.alive(unit)
            && self.team.get(unit).is_some_and(|&team| team != side)
            && self.kind.get(unit) == Some(&UnitKind::Hero)
            && self.shows(side, unit)
            && !self
                .stats
                .get(unit)
                .is_some_and(|s| s.invulnerable || s.ethereal || s.hides)
            && at.within(center, rules::units(range)))
        .then_some(at)
    }

    /// Consumes Gris-Gris: grants all accumulated gold as reliable gold and clears the counter.
    pub(crate) fn consume_grisgris(&mut self, user: Entity) -> bool {
        let Some(seat_idx) = self.seat_of(user) else {
            return false;
        };
        let gold = self
            .modifiers
            .get(user)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    ModifierKind::GrisGrisCounter { gold, .. } => Some(gold),
                    _ => None,
                })
            })
            .unwrap_or(0);
        self.remove_modifiers_where(user, crate::game::RemovalReason::Consumed, |h| {
            matches!(h.kind, ModifierKind::GrisGrisCounter { .. })
        });
        if gold > 0 {
            self.award_gold(seat_idx, gold as i32, GoldPool::Reliable);
        }
        true
    }

    /// Captures `100%` of Witch Doctor's unreliable death gold loss into Gris-Gris while held.
    pub(crate) fn on_death_grisgris(&mut self, hero: Entity, loss: i32) {
        if loss <= 0 || !self.carries_grisgris(hero) {
            return;
        }
        let captured = (loss * rules::GRISGRIS_DEATH_GOLD_PCT / 100).max(0) as u32;
        if let Some(on_it) = self.modifiers.get_mut(hero)
            && let Some(ModifierKind::GrisGrisCounter { gold, .. }) =
                on_it.iter_mut().find_map(|h| match &mut h.kind {
                    k @ ModifierKind::GrisGrisCounter { .. } => Some(k),
                    _ => None,
                })
        {
            *gold = gold.saturating_add(captured);
        }
    }

    fn carries_grisgris(&self, hero: Entity) -> bool {
        self.inventory.get(hero).is_some_and(|bag| {
            bag.neutral
                .is_some_and(|n| n.artifact.id == ItemId::GRISGRIS)
                || bag.slots.iter().flatten().any(|s| s.id == ItemId::GRISGRIS)
        })
    }

    /// Per-tick Witch Doctor maintenance: delayed Cask bounces, Death Ward attacks, and Gris-Gris.
    #[inline(never)]
    pub(crate) fn tick_witch_doctor(&mut self) {
        self.tick_cask_bounces();
        self.tick_death_wards();
        self.tick_grisgris();
    }

    fn tick_cask_bounces(&mut self) {
        if self.witch_doctor.cask_bounces.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.witch_doctor.cask_bounces);
        let mut keep = Vec::new();
        for mut b in pending {
            if b.wait_ticks > 1 {
                b.wait_ticks -= 1;
                keep.push(b);
                continue;
            }
            let TrackingPayload::ParalyzingCask {
                bounce_range,
                bounce_index,
                ..
            } = b.payload
            else {
                continue;
            };
            let mut candidates: Vec<Entity> = self
                .area_targets(
                    AreaQuery::enemies(b.team, b.pos, rules::units(bounce_range), Pierce::NoBkb)
                        .seen_by(b.team),
                )
                .into_iter()
                .filter(|&e| e != b.from_target)
                .collect();
            candidates.sort_unstable_by_key(|&e| {
                (
                    self.pos(e).map_or(i64::MAX, |p| p.distance_squared(b.pos)),
                    e.index(),
                )
            });
            // Dota 7.42a build 6997: Paralyzing Cask picks its next bounce target uniformly at
            // random among eligible enemies within bounce range (excluding the unit just struck).
            let next = if candidates.is_empty() {
                None
            } else {
                let pick = self
                    .spell_choice(b.owner, u16::from(bounce_index))
                    .below(candidates.len() as u32) as usize;
                Some(candidates[pick])
            };
            if let Some((target, to)) = next.and_then(|t| Some((t, self.pos(t)?))) {
                let mut payload = b.payload;
                if let TrackingPayload::ParalyzingCask {
                    ref mut stun_ticks, ..
                } = payload
                {
                    *stun_ticks = self.cask_stun_ticks(target);
                }
                let proj = TrackingProjectile {
                    owner: b.owner,
                    target,
                    last_pos: to,
                    speed: rules::PARALYZING_CASK_SPEED,
                    disjointable: false,
                    payload,
                };
                self.spawn_tracking_projectile(b.pos, b.team, proj);
            }
        }
        self.witch_doctor.cask_bounces.extend(keep);
    }

    fn tick_death_wards(&mut self) {
        let wards = self.snapshot_component(|world| &world.death_ward_attack);
        for &unit in &wards {
            let (Some(mut ward), Some(from), Some(&side)) = (
                self.death_ward_attack.get(unit).copied(),
                self.pos(unit),
                self.team.get(unit),
            ) else {
                continue;
            };
            if self.timed_summons.iter().any(|summon| {
                summon.entity == unit && summon.ability == AbilityId::VOODOO_SWITCHEROO
            }) && !self.is_switcheroo_hidden(ward.caster)
            {
                self.despawn(unit);
                continue;
            }
            if !self.alive(unit) || !self.alive(ward.caster) {
                continue;
            }
            let chosen = self.orders.get(unit).and_then(|orders| {
                if let crate::game::UnitOrder::Attack { target, .. } = orders.current {
                    self.ordered_death_ward_target(from, side, ward.range, target)
                        .map(|at| (target, at))
                } else {
                    None
                }
            });
            ward.accumulated_third_ms += THIRD_MS_PER_TICK;
            if ward.accumulated_third_ms >= ward.interval_third_ms {
                ward.accumulated_third_ms -= ward.interval_third_ms;
                if let Some((target, last_pos)) =
                    chosen.or_else(|| self.find_death_ward_target(from, side, ward.range, &[]))
                {
                    self.spawn_tracking_projectile(
                        from,
                        side,
                        TrackingProjectile {
                            owner: ward.caster,
                            target,
                            last_pos,
                            speed: rules::DEATH_WARD_PROJECTILE_SPEED,
                            disjointable: true,
                            payload: TrackingPayload::DeathWardShot {
                                damage: ward.damage,
                                scepter_lifesteal_pct: 0,
                                bounce_radius: ward.bounce_radius,
                                hit_count: 0,
                                hit: [ward.caster; 8],
                            },
                        },
                    );
                }
            }
            self.death_ward_attack.insert(unit, ward);
        }
        self.recycle_entity_snapshot(wards);
    }

    fn tick_grisgris(&mut self) {
        let interval = rules::GRISGRIS_GOLD_INTERVAL_TICKS;
        for hero in self.kit_carrying_heroes() {
            if !self.carries_grisgris(hero) {
                continue;
            }
            if let Some(on_it) = self.modifiers.get_mut(hero) {
                for held in on_it.iter_mut() {
                    if let ModifierKind::GrisGrisCounter { gold, since } = &mut held.kind {
                        let elapsed = self.tick.saturating_sub(*since);
                        if elapsed > 0 && beats(elapsed, period_of(interval)) {
                            *gold = gold.saturating_add(1);
                        }
                    }
                }
            }
        }
    }
}
