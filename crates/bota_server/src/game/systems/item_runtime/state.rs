//! Match state for item cooldowns, visibility, reflection, and displacement.

use bota_proto::{EffectId, Fixed, ItemId, SlotId, Team, Vec2};

use super::vision::{DustZone, SmokeSpread};
use crate::engine::{Fnv, StateHash};
use crate::game::{Entity, FowViewer};

/// Recorded visibility mark ownership surviving source entity despawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MarkSightRecord {
    pub target: Entity,
    pub effect: EffectId,
    pub source: Entity,
    pub side: Team,
    pub full_track_vision: bool,
}

/// Per-entity pathing capability and deferred landing state (covered by world fingerprint).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PathingCapState {
    pub entity: Entity,
    pub caps: u8,
    pub tree_radius: i32,
    pub last_valid: Option<Vec2>,
}

/// Active unit-targeted Grappling Claw pull metadata owned by `Push` arbitration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GrapplePull {
    pub owner: Entity,
    pub target: Entity,
    pub land_distance: i32,
    pub break_distance: i32,
    pub slow_pct: i32,
    pub slow_ticks: u32,
}

/// Match state for item cooldowns and persistent item effects.
/// Empty by default, contributing zero bytes to the world fingerprint when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemWaveCState {
    pub dust_zones: Vec<DustZone>,
    pub(in crate::game::systems) gem_scans: Vec<(FowViewer, SlotId)>,
    pub(in crate::game::systems) attack_proc_waits: Vec<(Entity, ItemId, u32)>,
    pub smoke_spreads: Vec<SmokeSpread>,
    /// Per-entity passive Echo Strike (Echo Sabre / Harpoon) remaining cooldown ticks.
    pub echo_cooldowns: Vec<(Entity, u32)>,
    /// Per-entity passive Phylactery / Caduceus cooldowns: `(entity, enemy_cd, ally_cd)`.
    pub spell_proc_cooldowns: Vec<(Entity, u32, u32)>,
    /// Sorted list of living entities hidden/invis at the previous disjoint check.
    pub(crate) hidden_entities: Vec<Entity>,
    /// Sorted per-entity flight/tree-walk capability and pending landing state.
    pub(crate) pathing_caps: Vec<PathingCapState>,
    /// Recorded mark-sight source attribution surviving source despawn.
    pub(crate) mark_sights: Vec<MarkSightRecord>,
    /// Unit-targeted Grappling Claw pulls owned by forced-motion `Push`.
    pub(crate) grapple_pulls: Vec<GrapplePull>,
    /// Last legally observed target positions for pending unit-targeted casts.
    pub(crate) cast_last_seen: Vec<(Entity, Vec2)>,
    /// Sorted per-unit share of a whole unit of temporary mana spent but not yet taken off its
    /// grant, kept only while a grant lasts.
    pub(crate) temp_mana_fractions: Vec<(Entity, Fixed)>,
    /// Debuff duration bonus (%) a reflected tracking missile carries from the shield that sent
    /// it back: an active Counterspell's, never a Lotus Orb's.
    pub(crate) reflected_debuff_amps: Vec<(Entity, i16)>,
    /// In-flight tracking missiles spawned by a spell reflection (never reflected a second time).
    pub(crate) reflected_missiles: Vec<Entity>,
    /// Re-entrancy guard preventing Lotus Orb infinite reflection loops.
    pub reflecting: bool,
    /// True only while an Echo Shell or Counterspell ability copy runs.
    pub echo_cast: bool,
    /// Scoped reflected debuff duration amplification (%) active during `reflecting`.
    pub reflect_debuff_amp_pct: i16,
    /// While `echo_cast` runs, `(reflector, original_caster)` so `has_scepter`/`has_shard`
    /// inherit the original caster's upgrades (Dota 7.38+).
    pub reflect_source: Option<(Entity, Entity)>,
}

impl StateHash for ItemWaveCState {
    fn state_hash(&self, fnv: &mut Fnv) {
        // `reflecting` is a synchronous call-stack re-entrancy guard, always false at
        // tick/hash boundaries, so it is never serialized into persistent state hash.
        debug_assert!(
            !self.reflecting
                && !self.echo_cast
                && self.reflect_debuff_amp_pct == 0
                && self.reflect_source.is_none(),
            "reflecting re-entrancy guard must be false at state_hash boundary"
        );
        if !self.attack_proc_waits.is_empty() {
            fnv.u8(0x6E);
            fnv.u32(self.attack_proc_waits.len() as u32);
            for &(unit, group, until) in &self.attack_proc_waits {
                unit.state_hash(fnv);
                group.0.state_hash(fnv);
                fnv.u32(until);
            }
        }
        if !self.gem_scans.is_empty() {
            fnv.u8(0x6D);
            self.gem_scans.state_hash(fnv);
        }
        self.hash_transition_state(fnv);
        if self.dust_zones.is_empty()
            && self.smoke_spreads.is_empty()
            && self.echo_cooldowns.is_empty()
            && self.spell_proc_cooldowns.is_empty()
        {
            return;
        }
        fnv.u8(0xa5);
        fnv.u32(self.dust_zones.len() as u32);
        for z in &self.dust_zones {
            fnv.team(z.team);
            z.source.state_hash(fnv);
            z.item.0.state_hash(fnv);
            z.at.state_hash(fnv);
            fnv.i32(z.radius);
            fnv.i32(z.slow_pct);
            fnv.i32(z.damage);
            fnv.u32(z.linger);
            fnv.u32(z.ticks_left);
        }
        fnv.u32(self.smoke_spreads.len() as u32);
        for s in &self.smoke_spreads {
            fnv.team(s.team);
            s.source.state_hash(fnv);
            s.item.0.state_hash(fnv);
            fnv.i32(s.radius);
            fnv.i32(s.break_radius);
            fnv.i32(s.move_pct);
            fnv.u32(s.affected.len() as u32);
            for entity in &s.affected {
                entity.state_hash(fnv);
            }
        }
        fnv.u32(self.echo_cooldowns.len() as u32);
        for &(entity, cd) in &self.echo_cooldowns {
            entity.state_hash(fnv);
            fnv.u32(cd);
        }
        fnv.u32(self.spell_proc_cooldowns.len() as u32);
        for &(entity, enemy_cd, ally_cd) in &self.spell_proc_cooldowns {
            entity.state_hash(fnv);
            fnv.u32(enemy_cd);
            fnv.u32(ally_cd);
        }
    }
}

impl ItemWaveCState {
    fn hash_transition_state(&self, fnv: &mut Fnv) {
        if !self.hidden_entities.is_empty() {
            fnv.u8(0x6F);
            fnv.u32(self.hidden_entities.len() as u32);
            for &entity in &self.hidden_entities {
                entity.state_hash(fnv);
            }
        }
        if !self.pathing_caps.is_empty() {
            fnv.u8(0x70);
            fnv.u32(self.pathing_caps.len() as u32);
            for state in &self.pathing_caps {
                state.entity.state_hash(fnv);
                fnv.u8(state.caps);
                fnv.i32(state.tree_radius);
                state.last_valid.state_hash(fnv);
            }
        }
        if !self.mark_sights.is_empty() {
            fnv.u8(0x71);
            fnv.u32(self.mark_sights.len() as u32);
            for rec in &self.mark_sights {
                rec.target.state_hash(fnv);
                rec.effect.0.state_hash(fnv);
                rec.source.state_hash(fnv);
                fnv.team(rec.side);
                fnv.u8(u8::from(rec.full_track_vision));
            }
        }
        if !self.grapple_pulls.is_empty() {
            fnv.u8(0x72);
            fnv.u32(self.grapple_pulls.len() as u32);
            for pull in &self.grapple_pulls {
                pull.owner.state_hash(fnv);
                pull.target.state_hash(fnv);
                fnv.i32(pull.land_distance);
                fnv.i32(pull.break_distance);
                fnv.i32(pull.slow_pct);
                fnv.u32(pull.slow_ticks);
            }
        }
        if !self.cast_last_seen.is_empty() {
            fnv.u8(0x73);
            fnv.u32(self.cast_last_seen.len() as u32);
            for &(caster, at) in &self.cast_last_seen {
                caster.state_hash(fnv);
                at.state_hash(fnv);
            }
        }
        if !self.reflected_debuff_amps.is_empty() {
            fnv.u8(0x75);
            fnv.u32(self.reflected_debuff_amps.len() as u32);
            for &(missile, pct) in &self.reflected_debuff_amps {
                missile.state_hash(fnv);
                fnv.i32(i32::from(pct));
            }
        }
        if !self.reflected_missiles.is_empty() {
            fnv.u8(0x76);
            fnv.u32(self.reflected_missiles.len() as u32);
            for &missile in &self.reflected_missiles {
                missile.state_hash(fnv);
            }
        }
        if !self.temp_mana_fractions.is_empty() {
            fnv.u8(0x74);
            fnv.u32(self.temp_mana_fractions.len() as u32);
            for &(unit, fraction) in &self.temp_mana_fractions {
                unit.state_hash(fnv);
                fraction.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for ItemWaveCState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            dust_zones: vec![DustZone {
                team: Team::Radiant,
                source: crate::engine::Specimen::high(),
                item: ItemId::DUST_OF_APPEARANCE,
                at: Vec2::from_ints(100, 200),
                radius: 1050,
                slow_pct: 20,
                damage: 25,
                linger: 240,
                ticks_left: 360,
            }],
            smoke_spreads: vec![SmokeSpread {
                team: Team::Radiant,
                source: crate::engine::Specimen::high(),
                item: ItemId::SMOKE_OF_DECEIT,
                radius: 300,
                break_radius: 1025,
                move_pct: 25,
                affected: vec![crate::engine::Specimen::high()],
            }],
            attack_proc_waits: vec![(crate::engine::Specimen::high(), ItemId::MAELSTROM, 6)],
            gem_scans: vec![(crate::engine::Specimen::high(), SlotId(1))],
            echo_cooldowns: vec![(crate::engine::Specimen::high(), 150)],
            spell_proc_cooldowns: vec![(crate::engine::Specimen::high(), 240, 120)],
            hidden_entities: vec![crate::engine::Specimen::high()],
            pathing_caps: vec![PathingCapState {
                entity: crate::engine::Specimen::high(),
                caps: 1,
                tree_radius: 200,
                last_valid: Some(Vec2::from_ints(100, 200)),
            }],
            mark_sights: vec![MarkSightRecord {
                target: crate::engine::Specimen::high(),
                effect: EffectId::BOUNTY_HUNTER_TRACK,
                source: crate::engine::Specimen::high(),
                side: Team::Radiant,
                full_track_vision: true,
            }],
            grapple_pulls: vec![GrapplePull {
                owner: crate::engine::Specimen::high(),
                target: crate::engine::Specimen::high(),
                land_distance: 75,
                break_distance: 2000,
                slow_pct: 70,
                slow_ticks: 21,
            }],
            cast_last_seen: vec![(crate::engine::Specimen::high(), Vec2::from_ints(100, 200))],
            temp_mana_fractions: vec![(crate::engine::Specimen::high(), Fixed::from_ratio(1, 3))],
            reflected_debuff_amps: vec![(crate::engine::Specimen::high(), 25)],
            reflected_missiles: vec![crate::engine::Specimen::high()],
            reflecting: false,
            echo_cast: false,
            reflect_debuff_amp_pct: 0,
            reflect_source: None,
        }
    }
}
