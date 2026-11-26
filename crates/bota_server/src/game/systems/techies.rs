//! Techies (`npc_dota_hero_techies`) abilities: Sticky Bomb, Reactive Tazer (+ Detonate),
//! Blast Off!, Proximity Mines, Minefield Sign (Scepter), and Mutually Assured Destruction
//! (Innate + Shard + Focused Detonate).

use bota_core::heroes::techies::data::{
    TECHIES_LAND_MINES, TECHIES_MINEFIELD_SIGN, TECHIES_MUTUALLY_ASSURED_DESTRUCTION,
    TECHIES_REACTIVE_TAZER, TECHIES_STICKY_BOMB, TECHIES_SUICIDE,
};
use bota_core::heroes::techies::{MAD_BARREL_UNIT, PROXIMITY_MINE_UNIT};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, move_towards,
    rules,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, Dispel, DispelPower, Hit, Modifier, RemovalReason, World};

/// Hard per-owner cap on active Sticky Bombs in flight/countdown.
pub(crate) const MAX_STICKY_BOMBS_PER_OWNER: usize = 8;
/// Hard per-owner cap on active Proximity Mines.
pub(crate) const MAX_PROXIMITY_MINES_PER_OWNER: usize = 20;
/// Hard per-owner cap on active M.A.D. death barrels.
const MAX_MAD_DEATH_BARRELS_PER_OWNER: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StickyBombFlight {
    pub owner: Entity,
    pub pos: Vec2,
    pub destination: Vec2,
    pub victim: Option<Entity>,
    pub flight_ticks: u16,
    pub pre_chase_ticks: u16,
    pub chase_ticks: u16,
    pub latched: bool,
    pub countdown_ticks: u16,
    pub level: u8,
}
state_hash!(StickyBombFlight {
    owner,
    pos,
    destination,
    victim,
    flight_ticks,
    pre_chase_ticks,
    chase_ticks,
    latched,
    countdown_ticks,
    level
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlastOffLeap {
    pub caster: Entity,
    pub start: Vec2,
    pub dest: Vec2,
    pub total_ticks: u16,
    pub done_ticks: u16,
    pub level: u8,
}
state_hash!(BlastOffLeap {
    caster,
    start,
    dest,
    total_ticks,
    done_ticks,
    level
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProximityMine {
    pub unit: Entity,
    pub owner: Entity,
    pub level: u8,
    pub arm_ticks: u16,
    pub priming_ticks: u16,
}
state_hash!(ProximityMine {
    unit,
    owner,
    level,
    arm_ticks,
    priming_ticks
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProximityMineCharges {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
}
state_hash!(ProximityMineCharges {
    unit,
    charges,
    restore_ticks
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignMoveTrack {
    pub unit: Entity,
    pub last_pos: Vec2,
    pub accum_dist: i32,
}
state_hash!(SignMoveTrack {
    unit,
    last_pos,
    accum_dist
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MinefieldSign {
    pub owner: Entity,
    pub pos: Vec2,
    pub lifetime_ticks: u32,
    pub active_ticks: Option<u32>,
    pub tracked: Vec<SignMoveTrack>,
}
state_hash!(MinefieldSign {
    owner,
    pos,
    lifetime_ticks,
    active_ticks,
    tracked
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MadBarrel {
    pub owner: Entity,
    pub unit: Option<Entity>,
    pub pos: Vec2,
    pub delay_ticks: Option<u16>,
    pub max_mana_snapshot: i32,
    pub shard: bool,
}
state_hash!(MadBarrel {
    owner,
    unit,
    pos,
    delay_ticks,
    max_mana_snapshot,
    shard
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TazerTracker {
    pub bearer: Entity,
    pub caster: Entity,
    pub level: u8,
}
state_hash!(TazerTracker {
    bearer,
    caster,
    level
});

/// Match-scoped deterministic runtime state for Techies; emits 0 bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TechiesState {
    pub sticky_bombs: Vec<StickyBombFlight>,
    pub blast_offs: Vec<BlastOffLeap>,
    pub proximity_mines: Vec<ProximityMine>,
    pub mine_charges: Vec<ProximityMineCharges>,
    pub minefield_signs: Vec<MinefieldSign>,
    pub mad_barrels: Vec<MadBarrel>,
    pub tazer_trackers: Vec<TazerTracker>,
}

impl StateHash for TechiesState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.sticky_bombs.is_empty() {
            fnv.u8(0x4a);
            self.sticky_bombs.state_hash(fnv);
        }
        if !self.blast_offs.is_empty() {
            fnv.u8(0x4b);
            self.blast_offs.state_hash(fnv);
        }
        if !self.proximity_mines.is_empty() {
            fnv.u8(0x4c);
            self.proximity_mines.state_hash(fnv);
        }
        if !self.mine_charges.is_empty() {
            fnv.u8(0x4d);
            self.mine_charges.state_hash(fnv);
        }
        if !self.minefield_signs.is_empty() {
            fnv.u8(0x4e);
            self.minefield_signs.state_hash(fnv);
        }
        if !self.mad_barrels.is_empty() {
            fnv.u8(0x4f);
            self.mad_barrels.state_hash(fnv);
        }
        if !self.tazer_trackers.is_empty() {
            fnv.u8(0x50);
            self.tazer_trackers.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for TechiesState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            sticky_bombs: vec![crate::engine::Specimen::high()],
            blast_offs: vec![crate::engine::Specimen::high()],
            proximity_mines: vec![crate::engine::Specimen::high()],
            mine_charges: vec![crate::engine::Specimen::high()],
            minefield_signs: vec![crate::engine::Specimen::high()],
            mad_barrels: vec![crate::engine::Specimen::high()],
            tazer_trackers: vec![crate::engine::Specimen::high()],
        }
    }
}

impl World {
    /// Whether `caster` currently has an active Reactive Tazer buff out on any bearer.
    pub(crate) fn has_active_reactive_tazer(&self, caster: Entity) -> bool {
        self.techies
            .tazer_trackers
            .iter()
            .any(|tracker| tracker.caster == caster)
    }

    /// Whether `caster` currently has a planted Shard M.A.D. barrel alive.
    pub(crate) fn has_planted_mad_barrel(&self, caster: Entity) -> bool {
        self.techies
            .mad_barrels
            .iter()
            .any(|b| b.owner == caster && b.unit.is_some_and(|u| self.alive(u)))
    }

    /// Q — Sticky Bomb: lobs a bomb to target point; latches onto nearest enemy hero in
    /// `radius`, slows during `countdown`, then explodes for AoE Magical damage + secondary slow
    /// (+ L25L stun).
    pub(crate) fn cast_sticky_bomb(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, aim, _)) = self.validate_point_cast(caster, Ab::STICKY_BOMB, target, None)
        else {
            return false;
        };
        let owned = self
            .techies
            .sticky_bombs
            .iter()
            .filter(|b| b.owner == caster)
            .count();
        if owned >= MAX_STICKY_BOMBS_PER_OWNER
            && let Some(pos) = self
                .techies
                .sticky_bombs
                .iter()
                .position(|b| b.owner == caster)
        {
            self.techies.sticky_bombs.remove(pos);
        }
        let flight = self
            .ab_ticks(caster, &TECHIES_STICKY_BOMB, "duration", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let countdown = self
            .ab_ticks(caster, &TECHIES_STICKY_BOMB, "countdown", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        self.techies.sticky_bombs.push(StickyBombFlight {
            owner: caster,
            pos: from,
            destination: aim,
            victim: None,
            flight_ticks: flight,
            pre_chase_ticks: self.ab_ticks(caster, &TECHIES_STICKY_BOMB, "pre_chase_time", level)
                as u16,
            chase_ticks: 0,
            latched: false,
            countdown_ticks: countdown,
            level: level as u8,
        });
        true
    }

    /// W — Reactive Tazer: buffs self or allied hero with bonus MS; enemies attacking bearer
    /// take Magical damage, are disarmed, and receive a Basic Dispel. Explodes on expiry or
    /// Detonate.
    pub(crate) fn cast_reactive_tazer(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::REACTIVE_TAZER, target, None, false)
        else {
            return false;
        };
        if self.team.get(uc.target) != Some(&uc.side)
            || self.kind.get(uc.target) != Some(&UnitKind::Hero)
        {
            return false;
        }
        let dur = self.ab_ticks(caster, &TECHIES_REACTIVE_TAZER, "duration", level);
        let bonus_ms = self.ab_int(caster, &TECHIES_REACTIVE_TAZER, "bonus_ms", level);
        if let Some(old) = self
            .techies
            .tazer_trackers
            .iter()
            .find(|tracker| tracker.caster == caster)
            .copied()
        {
            self.remove_tazer(old, RemovalReason::Replaced);
        }
        self.put_modifier(
            uc.target,
            Modifier::new(
                Mk::StatMod {
                    effect: Ef::REACTIVE_TAZER,
                    dispel: CoreDispel::Basic,
                    delta: StatDelta {
                        move_speed_pct: bonus_ms as i16,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(caster),
                Some(Inflictor::Ability(Ab::REACTIVE_TAZER)),
                Some(dur),
            ),
        );
        self.techies.tazer_trackers.push(TazerTracker {
            bearer: uc.target,
            caster,
            level: level as u8,
        });
        self.refresh_stats_of(uc.target);
        true
    }

    /// W sub-ability — Detonate Reactive Tazer immediately.
    pub(crate) fn cast_reactive_tazer_stop(&mut self, caster: Entity) -> bool {
        let Some(tracker) = self
            .techies
            .tazer_trackers
            .iter()
            .find(|t| t.caster == caster)
            .copied()
        else {
            return false;
        };
        self.remove_tazer(tracker, RemovalReason::Consumed)
    }

    fn remove_tazer(&mut self, tracker: TazerTracker, reason: RemovalReason) -> bool {
        let removed = self.remove_modifiers_where(tracker.bearer, reason, |h| {
            h.source == Some(tracker.caster) && h.kind.effect_id() == Ef::REACTIVE_TAZER
        });
        self.refresh_stats_of(tracker.bearer);
        removed != 0
    }

    pub(super) fn reactive_tazer_removed(
        &mut self,
        bearer: Entity,
        caster: Entity,
        reason: RemovalReason,
    ) {
        let Some(index) = self
            .techies
            .tazer_trackers
            .iter()
            .position(|tracker| tracker.bearer == bearer && tracker.caster == caster)
        else {
            return;
        };
        let tracker = self.techies.tazer_trackers.remove(index);
        if self.alive(bearer)
            && matches!(
                reason,
                RemovalReason::Expired | RemovalReason::Dispelled | RemovalReason::Consumed
            )
        {
            self.detonate_reactive_tazer(caster, bearer, usize::from(tracker.level));
        }
    }

    /// Reactive Tazer on-attacked retaliation: damages, disarms, and basic-dispels the attacker.
    pub(crate) fn on_attack_landed_techies(&mut self, attacker: Entity, defender: Entity) {
        if !self.alive(attacker)
            || !self.alive(defender)
            || !self.foes(defender, attacker)
            || self.structure(attacker)
            || self.kind.get(attacker) == Some(&UnitKind::Ward)
        {
            return;
        }
        let trackers: Vec<_> = self
            .techies
            .tazer_trackers
            .iter()
            .filter(|tracker| tracker.bearer == defender)
            .copied()
            .collect();
        for tracker in trackers {
            self.retaliate_with_tazer(attacker, tracker.caster, usize::from(tracker.level));
        }
    }

    fn retaliate_with_tazer(&mut self, attacker: Entity, caster: Entity, level: usize) {
        let dmg = self.ab_int(caster, &TECHIES_REACTIVE_TAZER, "damage", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        self.push_spell_hit(
            Some(caster),
            Ab::REACTIVE_TAZER,
            attacker,
            dmg,
            Dk::Magical,
            amp,
        );

        let disarm_ticks = self.ab_ticks(caster, &TECHIES_REACTIVE_TAZER, "disarm_duration", level);
        self.apply_ability_mod(
            attacker,
            Mk::StatMod {
                effect: Ef::REACTIVE_TAZER_DISARMED,
                dispel: CoreDispel::Basic,
                delta: StatDelta::ZERO,
                flags: ModFlags::DISARMED,
                stackable: false,
            },
            Some(caster),
            Ab::REACTIVE_TAZER,
            Some(disarm_ticks),
        );
        if !self.is_debuff_immune(attacker)
            && !self.stats.get(attacker).is_some_and(|s| s.spell_immune)
        {
            self.dispel(attacker, Dispel::Buffs, DispelPower::Basic);
        }
        self.refresh_stats_of(attacker);
    }

    fn detonate_reactive_tazer(&mut self, caster: Entity, bearer: Entity, level: usize) {
        let Some(pos) = self.pos(bearer) else {
            return;
        };
        let radius = self.ab_int(caster, &TECHIES_REACTIVE_TAZER, "explosion_radius", level);
        let dmg = self.ab_int(caster, &TECHIES_REACTIVE_TAZER, "damage", level);
        let disarm_ticks = self.ab_ticks(caster, &TECHIES_REACTIVE_TAZER, "disarm_duration", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        for enemy in self.enemies_in_radius(caster, pos, radius, true) {
            self.push_spell_hit(
                Some(caster),
                Ab::REACTIVE_TAZER,
                enemy,
                dmg,
                Dk::Magical,
                amp,
            );
            self.apply_ability_mod(
                enemy,
                Mk::StatMod {
                    effect: Ef::REACTIVE_TAZER_DISARMED,
                    dispel: CoreDispel::Basic,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::DISARMED,
                    stackable: false,
                },
                Some(caster),
                Ab::REACTIVE_TAZER,
                Some(disarm_ticks),
            );
            self.refresh_stats_of(enemy);
        }
    }

    /// E — Blast Off!: leaps to target point over `duration`, taking non-lethal % current HP
    /// self-damage and dealing heavy AoE Magical damage + Stun on landing.
    pub(crate) fn cast_blast_off(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if self.rooted(caster) || self.leashed(caster) {
            return false;
        }
        let Some((origin, aim, _)) = self.validate_point_cast(caster, Ab::BLAST_OFF, target, None)
        else {
            return false;
        };
        let total = self
            .ab_ticks(caster, &TECHIES_SUICIDE, "duration", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        self.techies.blast_offs.retain(|l| l.caster != caster);
        self.techies.blast_offs.push(BlastOffLeap {
            caster,
            start: origin,
            dest: aim,
            total_ticks: total,
            done_ticks: 0,
            level: level as u8,
        });
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::BLAST_OFF_LEAP,
                dispel: CoreDispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED
                    .and(ModFlags::FLYING)
                    .and(ModFlags::FREE_PATHING),
                stackable: false,
            },
            Some(caster),
            Ab::BLAST_OFF,
            Some(u32::from(total).saturating_add(2)),
        );
        self.forget_walk(caster);
        self.refresh_stats_of(caster);
        true
    }

    /// R — Proximity Mines: charge-based invisible destroyable mines with minimum spacing.
    pub(crate) fn cast_proximity_mines(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let (_, aim, _) = self.validate_point_cast(caster, Ab::PROXIMITY_MINES, target, None)?;
        let spacing = self.ab_int(caster, &TECHIES_LAND_MINES, "placement_radius", level);
        let spacing_sq = i64::from(rules::units(spacing).raw).pow(2);
        let too_close = self.techies.proximity_mines.iter().any(|m| {
            m.owner == caster
                && self.alive(m.unit)
                && self
                    .pos(m.unit)
                    .is_some_and(|p| p.distance_squared(aim) < spacing_sq)
        });
        if too_close {
            return None;
        }
        let max_c = self
            .ab_int(caster, &TECHIES_LAND_MINES, "AbilityCharges", level)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let raw_restore = self.ab_ticks(
            caster,
            &TECHIES_LAND_MINES,
            "AbilityChargeRestoreTime",
            level,
        );
        let restore = self
            .cooldown_after_rate(caster, raw_restore)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let raw_cast_cd = TECHIES_LAND_MINES.cooldown.first().map_or(8, |m| m.ticks());
        let cast_cd = self.cooldown_after_rate(caster, raw_cast_cd);
        let slot_cd = self.spend_proximity_mine_charge(caster, max_c, restore, cast_cd)?;
        self.spawn_proximity_mine(caster, level, aim);
        Some(CooldownAdjust::Set(slot_cd))
    }

    fn spawn_proximity_mine(&mut self, caster: Entity, level: usize, aim: Vec2) {
        let arm_ticks = self
            .ab_ticks(caster, &TECHIES_LAND_MINES, "activation_delay", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let mine = self.spawn_timed_summon(
            caster,
            Ab::PROXIMITY_MINES,
            &PROXIMITY_MINE_UNIT,
            clamp_to_map(aim),
            u32::MAX / 2,
            Some(1),
            MAX_PROXIMITY_MINES_PER_OWNER,
        );
        self.sync_mine_flags(mine, caster, true, false);
        self.techies.proximity_mines.push(ProximityMine {
            unit: mine,
            owner: caster,
            level: level as u8,
            arm_ticks,
            priming_ticks: 0,
        });
    }

    fn spend_proximity_mine_charge(
        &mut self,
        unit: Entity,
        max_c: u8,
        restore: u16,
        cast_cd: u32,
    ) -> Option<u32> {
        let pos = self
            .techies
            .mine_charges
            .iter()
            .position(|c| c.unit == unit)
            .unwrap_or_else(|| {
                self.techies.mine_charges.push(ProximityMineCharges {
                    unit,
                    charges: max_c,
                    restore_ticks: 0,
                });
                self.techies.mine_charges.len() - 1
            });
        let entry = &mut self.techies.mine_charges[pos];
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 && entry.charges < max_c {
            entry.restore_ticks = restore;
        }
        Some(if entry.charges == 0 {
            u32::from(entry.restore_ticks).max(cast_cd)
        } else {
            cast_cd
        })
    }

    /// D (Scepter) — Minefield Sign: protects mines in `aura_radius` (+15% dmg, invulnerable)
    /// and turns into a deadly moving-enemy minefield when an enemy hero walks within
    /// `trigger_radius`. Hard cap: 1 sign per owner.
    pub(crate) fn cast_minefield_sign(&mut self, caster: Entity, target: Target) -> bool {
        if !self.has_scepter(caster) {
            return false;
        }
        let Some((_, aim, _)) = self.validate_point_cast(caster, Ab::MINEFIELD_SIGN, target, None)
        else {
            return false;
        };
        self.techies.minefield_signs.retain(|s| s.owner != caster);
        let lifetime = self.ab_ticks(caster, &TECHIES_MINEFIELD_SIGN, "lifetime", 0);
        self.techies.minefield_signs.push(MinefieldSign {
            owner: caster,
            pos: clamp_to_map(aim),
            lifetime_ticks: lifetime,
            active_ticks: None,
            tracked: Vec::new(),
        });
        true
    }

    /// Innate (Shard active) — Mutually Assured Destruction: plants a destroyable M.A.D. barrel
    /// (3 hero-attack pips; hard cap 1 planted barrel per owner).
    pub(crate) fn cast_mutually_assured_destruction(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> bool {
        if !self.has_shard(caster) {
            return false;
        }
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, Ab::MUTUALLY_ASSURED_DESTRUCTION, target, None)
        else {
            return false;
        };
        // Replace any previously planted Shard barrel of this owner.
        let mut old_units = Vec::new();
        self.techies.mad_barrels.retain(|b| {
            if b.owner == caster && b.unit.is_some() {
                if let Some(u) = b.unit {
                    old_units.push(u);
                }
                false
            } else {
                true
            }
        });
        for u in old_units {
            if self.alive(u) {
                self.despawn(u);
            }
        }
        let barrel = self.spawn_timed_summon(
            caster,
            Ab::MUTUALLY_ASSURED_DESTRUCTION,
            &MAD_BARREL_UNIT,
            clamp_to_map(aim),
            u32::MAX / 2,
            Some(3),
            1,
        );
        let max_mana = self
            .stats
            .get(caster)
            .map_or(0, |s| s.max_mana.to_int().max(0));
        self.techies.mad_barrels.push(MadBarrel {
            owner: caster,
            unit: Some(barrel),
            pos: clamp_to_map(aim),
            delay_ticks: None,
            max_mana_snapshot: max_mana,
            shard: true,
        });
        true
    }

    /// Shard sub-ability — Focused Detonate: manually detonates caster's planted M.A.D. barrel.
    pub(crate) fn cast_focused_detonate(&mut self, caster: Entity) -> bool {
        let Some(idx) = self
            .techies
            .mad_barrels
            .iter()
            .position(|b| b.owner == caster && b.unit.is_some_and(|u| self.alive(u)))
        else {
            return false;
        };
        let barrel = self.techies.mad_barrels.remove(idx);
        if let Some(u) = barrel.unit
            && self.alive(u)
        {
            self.despawn(u);
        }
        self.explode_mad_barrel(barrel);
        true
    }

    /// M.A.D. drops an exploding barrel on death.
    pub(crate) fn on_death_techies(&mut self, fallen: Entity) {
        if self.carried_level(fallen, Ab::MUTUALLY_ASSURED_DESTRUCTION) == 0
            || self.wears_illusion(fallen)
        {
            return;
        }
        let Some(pos) = self.pos(fallen) else {
            return;
        };
        let death_count = self
            .techies
            .mad_barrels
            .iter()
            .filter(|b| b.owner == fallen && b.unit.is_none())
            .count();
        if death_count >= MAX_MAD_DEATH_BARRELS_PER_OWNER
            && let Some(idx) = self
                .techies
                .mad_barrels
                .iter()
                .position(|b| b.owner == fallen && b.unit.is_none())
        {
            self.techies.mad_barrels.remove(idx);
        }
        let delay = self
            .ab_ticks(
                fallen,
                &TECHIES_MUTUALLY_ASSURED_DESTRUCTION,
                "explosion_delay",
                0,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let max_mana = self
            .stats
            .get(fallen)
            .map_or(0, |s| s.max_mana.to_int().max(0));
        self.techies.mad_barrels.push(MadBarrel {
            owner: fallen,
            unit: None,
            pos,
            delay_ticks: Some(delay),
            max_mana_snapshot: max_mana,
            shard: self.has_shard(fallen),
        });
    }

    fn explode_mad_barrel(&mut self, barrel: MadBarrel) {
        let base = self.ab_int(
            barrel.owner,
            &TECHIES_MUTUALLY_ASSURED_DESTRUCTION,
            "base_damage",
            0,
        );
        let mut pct = TECHIES_MUTUALLY_ASSURED_DESTRUCTION
            .value("max_mana_pct_as_damage")
            .first()
            .int();
        if barrel.shard {
            pct += 15;
        }
        let dmg = base + (i64::from(barrel.max_mana_snapshot) * i64::from(pct) / 100) as i32;
        let radius = self.ab_int(
            barrel.owner,
            &TECHIES_MUTUALLY_ASSURED_DESTRUCTION,
            "radius",
            0,
        );
        let amp = self.outgoing_spell_amp_bp(Some(barrel.owner), Dk::Magical);
        for enemy in self.enemies_in_radius(barrel.owner, barrel.pos, radius, true) {
            self.push_spell_hit(
                Some(barrel.owner),
                Ab::MUTUALLY_ASSURED_DESTRUCTION,
                enemy,
                dmg,
                Dk::Magical,
                amp,
            );
        }
    }

    /// Cleans up Techies runtime state for `entity` on teardown boundaries.
    pub(crate) fn teardown_techies(&mut self, entity: Entity, full: bool) {
        self.techies.blast_offs.retain(|l| l.caster != entity);
        let trackers: Vec<_> = self
            .techies
            .tazer_trackers
            .iter()
            .filter(|tracker| tracker.bearer == entity || tracker.caster == entity)
            .copied()
            .collect();
        for tracker in trackers {
            self.remove_tazer(tracker, RemovalReason::Teardown);
        }
        if full {
            self.techies.sticky_bombs.retain(|b| b.owner != entity);
            self.techies.mine_charges.retain(|c| c.unit != entity);
            self.techies.minefield_signs.retain(|s| s.owner != entity);
            let mut to_despawn = Vec::new();
            self.techies.proximity_mines.retain(|m| {
                if m.owner == entity {
                    to_despawn.push(m.unit);
                    false
                } else {
                    true
                }
            });
            self.techies.mad_barrels.retain(|b| {
                if b.owner == entity {
                    if let Some(u) = b.unit {
                        to_despawn.push(u);
                    }
                    false
                } else {
                    true
                }
            });
            for u in to_despawn {
                if self.alive(u) {
                    self.despawn(u);
                }
            }
        }
    }

    /// Per-tick pass for Techies: Sticky Bombs, Reactive Tazer expiries, Blast Off! leaps,
    /// Proximity Mines + charges, Minefield Signs, and M.A.D. barrels.
    pub(crate) fn tick_techies(&mut self) {
        self.tick_sticky_bombs();
        self.tick_blast_offs();
        self.tick_proximity_mine_charges();
        self.tick_proximity_mines();
        self.tick_minefield_signs();
        self.tick_mad_barrels();
    }

    fn tick_sticky_bombs(&mut self) {
        let mut bombs = std::mem::take(&mut self.techies.sticky_bombs);
        bombs.retain_mut(|bomb| {
            if self.advance_sticky_bomb(bomb) {
                return true;
            }
            self.detonate_sticky_bomb(*bomb);
            false
        });
        self.techies.sticky_bombs = bombs;
    }

    fn advance_sticky_bomb(&mut self, bomb: &mut StickyBombFlight) -> bool {
        if bomb.flight_ticks > 0 {
            let distance = bomb.pos.distance_squared(bomb.destination).isqrt();
            let step = Fixed {
                raw: ((distance + i64::from(bomb.flight_ticks) - 1) / i64::from(bomb.flight_ticks))
                    as i32,
            };
            bomb.pos = move_towards(bomb.pos, bomb.destination, step);
            bomb.flight_ticks -= 1;
            return true;
        }
        if bomb.pre_chase_ticks > 0 {
            bomb.pre_chase_ticks -= 1;
            return true;
        }
        if !bomb.latched && self.chase_sticky_bomb(bomb) {
            return true;
        }
        if let Some(victim) = bomb.victim
            && bomb.latched
            && self.alive(victim)
            && let Some(pos) = self.pos(victim)
        {
            bomb.pos = pos;
        }
        bomb.countdown_ticks = bomb.countdown_ticks.saturating_sub(1);
        bomb.countdown_ticks > 0
    }

    fn chase_sticky_bomb(&mut self, bomb: &mut StickyBombFlight) -> bool {
        let level = usize::from(bomb.level);
        if bomb.chase_ticks == 0 {
            let radius = self.ab_int(bomb.owner, &TECHIES_STICKY_BOMB, "radius", level);
            bomb.victim = self
                .enemies_in_radius(bomb.owner, bomb.pos, radius, true)
                .into_iter()
                .filter(|&unit| self.is_hero(unit))
                .filter_map(|unit| Some((self.pos(unit)?.distance_squared(bomb.pos), unit)))
                .min_by_key(|&(distance, unit)| (distance, unit.index().0))
                .map(|(_, unit)| unit);
        }
        let chase_limit = self.ab_ticks(bomb.owner, &TECHIES_STICKY_BOMB, "max_chase_time", level);
        let Some((victim, pos)) = bomb
            .victim
            .filter(|&unit| self.alive(unit))
            .and_then(|unit| Some((unit, self.pos(unit)?)))
            .filter(|_| u32::from(bomb.chase_ticks) < chase_limit)
        else {
            return false;
        };
        let speed = self.ab_int(bomb.owner, &TECHIES_STICKY_BOMB, "speed", level);
        let acceleration = self.ab_int(bomb.owner, &TECHIES_STICKY_BOMB, "acceleration", level);
        let tps = rules::TICKS_PER_SECOND as i32;
        let step = Fixed::from_ratio(
            speed * tps + acceleration * i32::from(bomb.chase_ticks),
            tps * tps,
        );
        bomb.pos = move_towards(bomb.pos, pos, step);
        bomb.chase_ticks += 1;
        if bomb.pos == pos {
            bomb.latched = true;
            self.latch_sticky_bomb(bomb, victim);
        }
        true
    }

    fn latch_sticky_bomb(&mut self, b: &StickyBombFlight, victim: Entity) {
        let lvl = usize::from(b.level);
        let slow = self.ab_int(b.owner, &TECHIES_STICKY_BOMB, "slow", lvl);
        self.apply_ability_mod(
            victim,
            Mk::StatMod {
                effect: Ef::STICKY_BOMB_SLOW,
                dispel: CoreDispel::Basic,
                delta: StatDelta {
                    move_speed_pct: -(slow as i16),
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(b.owner),
            Ab::STICKY_BOMB,
            Some(u32::from(b.countdown_ticks)),
        );
        self.refresh_stats_of(victim);
    }

    fn detonate_sticky_bomb(&mut self, b: StickyBombFlight) {
        let lvl = usize::from(b.level);
        if let Some(victim) = b.victim
            && b.latched
            && self.alive(victim)
        {
            self.remove_modifiers_where(victim, RemovalReason::Expired, |h| {
                h.kind.effect_id() == Ef::STICKY_BOMB_SLOW && h.source == Some(b.owner)
            });
        }
        let exp_r = self.ab_int(b.owner, &TECHIES_STICKY_BOMB, "explosion_radius", lvl);
        let dmg = self.ab_int(b.owner, &TECHIES_STICKY_BOMB, "damage", lvl);
        let sec_slow = self.ab_int(b.owner, &TECHIES_STICKY_BOMB, "secondary_slow", lvl);
        let sec_dur = self.ab_ticks(
            b.owner,
            &TECHIES_STICKY_BOMB,
            "secondary_slow_duration",
            lvl,
        );
        let do_stun = self.ab_int(b.owner, &TECHIES_STICKY_BOMB, "stun_on_explosion", lvl) > 0;
        let stun_ticks = self.ab_ticks(
            b.owner,
            &TECHIES_STICKY_BOMB,
            "explosion_stun_duration",
            lvl,
        );
        let amp = self.outgoing_spell_amp_bp(Some(b.owner), Dk::Magical);
        for enemy in self.enemies_in_radius(b.owner, b.pos, exp_r, true) {
            self.push_spell_hit(Some(b.owner), Ab::STICKY_BOMB, enemy, dmg, Dk::Magical, amp);
            self.apply_ability_mod(
                enemy,
                Mk::StatMod {
                    effect: Ef::STICKY_BOMB_SLOW_SECONDARY,
                    dispel: CoreDispel::Basic,
                    delta: StatDelta {
                        move_speed_pct: -(sec_slow as i16),
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(b.owner),
                Ab::STICKY_BOMB,
                Some(sec_dur),
            );
            if do_stun && stun_ticks > 0 {
                self.apply_ability_mod(
                    enemy,
                    Mk::Stunned,
                    Some(b.owner),
                    Ab::STICKY_BOMB,
                    Some(stun_ticks),
                );
            }
            self.refresh_stats_of(enemy);
        }
    }

    fn tick_blast_offs(&mut self) {
        if self.techies.blast_offs.is_empty() {
            return;
        }
        let mut leaps = std::mem::take(&mut self.techies.blast_offs);
        let mut kept = Vec::with_capacity(leaps.len());
        for mut l in leaps.drain(..) {
            if !self.alive(l.caster) {
                continue;
            }
            l.done_ticks += 1;
            if l.done_ticks < l.total_ticks {
                let frac_num = i64::from(l.done_ticks);
                let frac_den = i64::from(l.total_ticks);
                let nx = l.start.x.raw as i64
                    + (l.dest.x.raw as i64 - l.start.x.raw as i64) * frac_num / frac_den;
                let ny = l.start.y.raw as i64
                    + (l.dest.y.raw as i64 - l.start.y.raw as i64) * frac_num / frac_den;
                if let Some(tr) = self.transform.get_mut(l.caster) {
                    tr.pos = clamp_to_map(Vec2 {
                        x: Fixed { raw: nx as i32 },
                        y: Fixed { raw: ny as i32 },
                    });
                }
                kept.push(l);
                continue;
            }
            self.land_blast_off(l);
        }
        self.techies.blast_offs = kept;
    }

    fn land_blast_off(&mut self, l: BlastOffLeap) {
        self.remove_modifiers_where(l.caster, RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::BLAST_OFF_LEAP
        });
        self.refresh_stats_of(l.caster);
        let radius = self.ab_aoe(l.caster, &TECHIES_SUICIDE, "radius", usize::from(l.level));
        self.fell_trees_along(l.dest, l.dest, radius, l.caster);
        let landed = self.resolve_landing_for(l.caster, l.dest).at;
        if let Some(tr) = self.transform.get_mut(l.caster) {
            tr.pos = landed;
        }
        let lvl = usize::from(l.level);
        // Non-lethal self-damage = hp_cost% of current HP (leaves >= 1 HP).
        let hp_cost_pct = self.ab_int(l.caster, &TECHIES_SUICIDE, "hp_cost", lvl);
        if let Some(hp) = self.health.get_mut(l.caster) {
            let cur = hp.hp.raw;
            let cut = (i64::from(cur) * i64::from(hp_cost_pct) / 100) as i32;
            let one = Fixed::from_int(1).raw;
            hp.hp.raw = (cur - cut).max(one.min(cur));
        }
        let dmg = self.ab_int(l.caster, &TECHIES_SUICIDE, "damage", lvl);
        let stun_ticks = self.ab_ticks(l.caster, &TECHIES_SUICIDE, "stun_duration", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(l.caster), Dk::Magical);
        for enemy in self.enemies_in_radius(
            l.caster,
            landed,
            self.ab_int(l.caster, &TECHIES_SUICIDE, "radius", lvl),
            true,
        ) {
            self.push_spell_hit(Some(l.caster), Ab::BLAST_OFF, enemy, dmg, Dk::Magical, amp);
            self.apply_ability_mod(
                enemy,
                Mk::Stunned,
                Some(l.caster),
                Ab::BLAST_OFF,
                Some(stun_ticks),
            );
            self.refresh_stats_of(enemy);
        }
    }

    fn tick_proximity_mine_charges(&mut self) {
        if self.techies.mine_charges.is_empty() {
            return;
        }
        let mut table = std::mem::take(&mut self.techies.mine_charges);
        for c in &mut table {
            let lvl = self.carried_level(c.unit, Ab::PROXIMITY_MINES);
            if lvl == 0 {
                continue;
            }
            let idx = usize::from(lvl - 1);
            let max_c = self
                .ab_int(c.unit, &TECHIES_LAND_MINES, "AbilityCharges", idx)
                .clamp(1, i32::from(u8::MAX)) as u8;
            if c.charges < max_c {
                if c.restore_ticks > 1 {
                    c.restore_ticks -= 1;
                } else {
                    c.charges += 1;
                    if c.charges < max_c {
                        let raw = self.ab_ticks(
                            c.unit,
                            &TECHIES_LAND_MINES,
                            "AbilityChargeRestoreTime",
                            idx,
                        );
                        c.restore_ticks =
                            self.cooldown_after_rate(c.unit, raw)
                                .clamp(1, u32::from(u16::MAX)) as u16;
                    } else {
                        c.restore_ticks = 0;
                    }
                }
            }
            if c.charges > 0
                && let Some(book) = self.abilities.get_mut(c.unit)
                && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::PROXIMITY_MINES)
            {
                let max_cd = u32::from(c.restore_ticks);
                if slot.cooldown > max_cd && max_cd > 0 {
                    slot.cooldown = max_cd;
                }
            }
        }
        self.techies.mine_charges = table;
    }

    pub(super) fn refresh_proximity_mine_charges(&mut self, unit: Entity) {
        self.techies
            .mine_charges
            .retain(|charges| charges.unit != unit);
    }

    fn mine_under_friendly_sign(&self, owner: Entity, pos: Vec2) -> bool {
        let aura_r = TECHIES_MINEFIELD_SIGN.value("aura_radius").first().int();
        let aura_sq = i64::from(rules::units(aura_r).raw).pow(2);
        self.techies
            .minefield_signs
            .iter()
            .any(|s| s.owner == owner && s.pos.distance_squared(pos) <= aura_sq)
    }

    fn tick_proximity_mines(&mut self) {
        if self.techies.proximity_mines.is_empty() {
            return;
        }
        let mut mines = std::mem::take(&mut self.techies.proximity_mines);
        let mut kept = Vec::with_capacity(mines.len());
        for mut m in mines.drain(..) {
            if !self.alive(m.unit) {
                continue;
            }
            let Some(mpos) = self.pos(m.unit) else {
                continue;
            };
            let under_sign = self.mine_under_friendly_sign(m.owner, mpos);
            let lvl = usize::from(m.level);
            if m.arm_ticks > 0 {
                m.arm_ticks -= 1;
                self.sync_mine_flags(m.unit, m.owner, true, under_sign);
                kept.push(m);
                continue;
            }
            let radius = self.ab_int(m.owner, &TECHIES_LAND_MINES, "radius", lvl);
            let enemies = self.proximity_mine_enemies(m.owner, mpos, radius);
            if enemies.is_empty() {
                m.priming_ticks = 0;
                self.sync_mine_flags(m.unit, m.owner, true, under_sign);
                kept.push(m);
                continue;
            }
            self.sync_mine_flags(m.unit, m.owner, false, under_sign);
            m.priming_ticks += 1;
            let threshold = self
                .ab_ticks(m.owner, &TECHIES_LAND_MINES, "proximity_threshold", lvl)
                .clamp(1, u32::from(u16::MAX)) as u16;
            if m.priming_ticks < threshold {
                kept.push(m);
                continue;
            }
            self.detonate_proximity_mine(m, mpos, radius, under_sign, enemies);
        }
        self.techies.proximity_mines = kept;
    }

    fn proximity_mine_enemies(&self, owner: Entity, mpos: Vec2, radius: i32) -> Vec<Entity> {
        let mut enemies = self.enemies_in_radius(owner, mpos, radius, true);
        let reach = self.widened_of(owner, radius);
        self.bodies.near(mpos, reach, |body| {
            let unit = body.entity;
            if self.alive(unit)
                && self.foes(owner, unit)
                && self.structure(unit)
                && !self.stats.get(unit).is_some_and(|s| s.invulnerable)
                && self.pos(unit).is_some_and(|pos| pos.within(mpos, reach))
                && !enemies.contains(&unit)
            {
                enemies.push(unit);
            }
        });
        enemies.sort_unstable_by_key(|unit| unit.index().0);
        enemies
    }

    fn detonate_proximity_mine(
        &mut self,
        m: ProximityMine,
        mpos: Vec2,
        radius: i32,
        under_sign: bool,
        enemies: Vec<Entity>,
    ) {
        let lvl = usize::from(m.level);
        let mut base_dmg = self.ab_int(m.owner, &TECHIES_LAND_MINES, "damage", lvl);
        if under_sign {
            let bonus_pct = TECHIES_MINEFIELD_SIGN
                .value("bonus_mine_damage_pct")
                .first()
                .int();
            base_dmg = base_dmg * (100 + bonus_pct) / 100;
        }
        let bldg_pct = self.ab_int(m.owner, &TECHIES_LAND_MINES, "building_damage_pct", lvl);
        let min_dist = self.ab_int(m.owner, &TECHIES_LAND_MINES, "min_distance", lvl);
        let outer_pct = self.ab_int(m.owner, &TECHIES_LAND_MINES, "outer_damage", lvl);
        let mres_red = self.ab_int(m.owner, &TECHIES_LAND_MINES, "mres_reduction", lvl);
        let burn_dur = self.ab_ticks(m.owner, &TECHIES_LAND_MINES, "burn_duration", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(m.owner), Dk::Magical);

        for enemy in enemies {
            let dist_units = self.pos(enemy).map_or(0, |p| {
                p.distance_squared(mpos).isqrt() / i64::from(Fixed::ONE.raw)
            }) as i32;
            let pct = if dist_units <= min_dist || radius <= min_dist {
                100
            } else {
                let span = (radius - min_dist).max(1);
                100 - (100 - outer_pct) * (dist_units - min_dist).clamp(0, span) / span
            };
            let dmg = base_dmg * pct / 100;
            self.hit_with_proximity_mine(m.owner, enemy, dmg, bldg_pct, mres_red, burn_dur, amp);
        }
        self.despawn(m.unit);
    }

    #[allow(clippy::too_many_arguments)]
    fn hit_with_proximity_mine(
        &mut self,
        owner: Entity,
        enemy: Entity,
        damage: i32,
        building_pct: i32,
        resist_cut: i32,
        burn_duration: u32,
        amp: i32,
    ) {
        if self.structure(enemy) {
            let mut hit = Hit::spell(
                Some(owner),
                Some(Inflictor::Ability(Ab::PROXIMITY_MINES)),
                enemy,
                damage * building_pct / 100,
                Dk::Magical,
                rules::NOMINAL_BP,
            );
            hit.pierces_immunity = true;
            self.hits.push_back(hit);
            return;
        }
        self.push_spell_hit(
            Some(owner),
            Ab::PROXIMITY_MINES,
            enemy,
            damage,
            Dk::Magical,
            amp,
        );
        self.apply_ability_mod(
            enemy,
            Mk::StatMod {
                effect: Ef::PROXIMITY_MINE_BURN,
                dispel: CoreDispel::Basic,
                delta: StatDelta {
                    magic_resist_pct: -(resist_cut as i16),
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(owner),
            Ab::PROXIMITY_MINES,
            Some(burn_duration),
        );
        self.refresh_stats_of(enemy);
    }

    fn sync_mine_flags(&mut self, mine: Entity, owner: Entity, invis: bool, invuln: bool) {
        let mut flags = ModFlags::NONE;
        if invis {
            flags = flags
                .and(ModFlags::INVISIBLE)
                .and(ModFlags::TRUE_SIGHT_IMMUNE);
        }
        if invuln {
            flags = flags.and(ModFlags::INVULNERABLE);
        }
        let matches_now = self.modifiers.get(mine).is_some_and(|m| {
            m.active().any(|h| {
                matches!(
                    h.kind,
                    Mk::StatMod { effect, flags: f, .. } if effect == Ef::PROXIMITY_MINE && f == flags
                )
            })
        });
        if !matches_now {
            self.apply_ability_mod(
                mine,
                Mk::StatMod {
                    effect: Ef::PROXIMITY_MINE,
                    dispel: CoreDispel::No,
                    delta: StatDelta::ZERO,
                    flags,
                    stackable: false,
                },
                Some(owner),
                Ab::PROXIMITY_MINES,
                None,
            );
            self.refresh_stats_of(mine);
        }
    }

    fn tick_minefield_signs(&mut self) {
        if self.techies.minefield_signs.is_empty() {
            return;
        }
        let mut signs = std::mem::take(&mut self.techies.minefield_signs);
        let mut kept = Vec::with_capacity(signs.len());
        for mut s in signs.drain(..) {
            if s.lifetime_ticks == 0 {
                continue;
            }
            s.lifetime_ticks -= 1;
            let trigger_r = self.ab_int(s.owner, &TECHIES_MINEFIELD_SIGN, "trigger_radius", 0);
            if s.active_ticks.is_none()
                && self
                    .enemies_in_radius(s.owner, s.pos, trigger_r, true)
                    .into_iter()
                    .any(|e| self.kind.get(e) == Some(&UnitKind::Hero))
            {
                let dur = self.ab_ticks(s.owner, &TECHIES_MINEFIELD_SIGN, "minefield_duration", 0);
                s.active_ticks = Some(dur);
            }
            if let Some(left) = s.active_ticks {
                self.tick_active_minefield_sign(&mut s);
                if left <= 1 {
                    continue;
                }
                s.active_ticks = Some(left - 1);
            }
            kept.push(s);
        }
        self.techies.minefield_signs = kept;
    }

    fn tick_active_minefield_sign(&mut self, s: &mut MinefieldSign) {
        let aura_r = self.ab_int(s.owner, &TECHIES_MINEFIELD_SIGN, "aura_radius", 0);
        let move_amt = self
            .ab_int(s.owner, &TECHIES_MINEFIELD_SIGN, "scepter_move_amt", 0)
            .max(1);
        let move_dmg = self.ab_int(s.owner, &TECHIES_MINEFIELD_SIGN, "scepter_move_damage", 0);
        let amp = self.outgoing_spell_amp_bp(Some(s.owner), Dk::Magical);
        let inside: Vec<Entity> = self
            .enemies_in_radius(s.owner, s.pos, aura_r, true)
            .into_iter()
            .filter(|&e| self.kind.get(e) == Some(&UnitKind::Hero))
            .collect();
        s.tracked.retain(|t| inside.contains(&t.unit));
        for hero in inside {
            let Some(cur) = self.pos(hero) else {
                continue;
            };
            if let Some(tr) = s.tracked.iter_mut().find(|t| t.unit == hero) {
                let d =
                    (cur.distance_squared(tr.last_pos).isqrt() / i64::from(Fixed::ONE.raw)) as i32;
                tr.last_pos = cur;
                tr.accum_dist = tr.accum_dist.saturating_add(d);
                let triggers = tr.accum_dist / move_amt;
                tr.accum_dist %= move_amt;
                for _ in 0..triggers {
                    self.push_spell_hit(
                        Some(s.owner),
                        Ab::MINEFIELD_SIGN,
                        hero,
                        move_dmg,
                        Dk::Magical,
                        amp,
                    );
                }
            } else {
                s.tracked.push(SignMoveTrack {
                    unit: hero,
                    last_pos: cur,
                    accum_dist: 0,
                });
            }
        }
    }

    fn tick_mad_barrels(&mut self) {
        if self.techies.mad_barrels.is_empty() {
            return;
        }
        let mut barrels = std::mem::take(&mut self.techies.mad_barrels);
        let mut kept = Vec::with_capacity(barrels.len());
        for mut b in barrels.drain(..) {
            if let Some(u) = b.unit {
                // Planted Shard barrel: stays until manually detonated or killed.
                if self.alive(u) {
                    kept.push(b);
                }
                continue;
            }
            if let Some(left) = b.delay_ticks {
                if left > 1 {
                    b.delay_ticks = Some(left - 1);
                    kept.push(b);
                } else {
                    self.explode_mad_barrel(b);
                }
            }
        }
        self.techies.mad_barrels = kept;
    }
}
