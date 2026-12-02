//! Item Wave C mechanics (Primitives P4..P9: Blink upgrades, Force Push/Pull,
//! Cyclone, Spell Shield/Reflect, Invisibility, Dust/Gem/Smoke, plus Echo Sabre
//! and Phylactery/Caduceus passives).

use bota_core::heroes::antimage::data::ANTIMAGE_COUNTERSPELL_V as CS_V;
use bota_core::{
    BlinkLand, Dispel as CoreDispel, ForceKind, InvisSpec, ModFlags, ModifierKind, SpellCastProc,
    SpellShieldSpec, StatDelta, item_def, rules,
};
use bota_proto::{EffectId, Fixed, Inflictor, ItemId, SlotId, Target, Team, UnitKind, Vec2};

use super::item_cast::push_bounded;
use crate::engine::{Fnv, StateHash};
use crate::game::{
    Dispel, DispelPower, Entity, FowViewer, Modifier, Push, PushPhase, World, wire_id,
};

/// Tree-felling radius along a forced-movement path (Force Staff, Hurricane Pike, Harpoon).
/// Glimmer Cape's fade back after its holder attacks or casts: `secondary_fade_delay`.
fn glimmer_secondary_fade_ticks() -> u16 {
    let def = item_def(ItemId::GLIMMER_CAPE).expect("Glimmer Cape is catalogued");
    u16::try_from(def.value_ticks("secondary_fade_delay")).unwrap_or(u16::MAX)
}
/// Vision radius granted by a dropped Gem of True Sight on the ground.
pub(crate) const DROPPED_GEM_VISION_RADIUS: i32 = 300;
/// Beat interval in ticks for Overwhelming Blink's Strength-scaled DoT (0.5s).
const OVERWHELMING_DOT_BEAT_TICKS: u16 = 15;
/// Maximum concurrent Dust of Appearance ground zones across a match (bounded DoS cap).
pub const MAX_DUST_ZONES: usize = 64;
/// Maximum concurrent Smoke of Deceit secondary-spread windows across a match (bounded DoS cap).
pub const MAX_SMOKE_SPREADS: usize = 64;

/// A lingering Dust of Appearance zone on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DustZone {
    pub team: Team,
    pub source: Entity,
    pub item: ItemId,
    pub at: Vec2,
    pub radius: i32,
    pub slow_pct: i32,
    pub damage: i32,
    pub linger: u32,
    pub ticks_left: u32,
}

/// A Smoke of Deceit cast that still spreads: while its caster is disguised, an ally coming
/// within `radius` (300u) of the caster is smoked too, once per cast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmokeSpread {
    pub team: Team,
    pub source: Entity,
    pub item: ItemId,
    pub radius: i32,
    pub break_radius: i32,
    pub move_pct: i32,
    pub affected: Vec<Entity>,
}

#[derive(Clone, Default)]
pub(crate) struct SmokeScratch {
    disguised: Vec<(Entity, i32)>,
    breakers: Vec<Entity>,
    recipients: Vec<Entity>,
    newcomers: Vec<Entity>,
}

/// Whether an active Anti-Mage Counterspell shields its wearer.
pub(crate) fn wears_counterspell(on_it: &crate::game::Modifiers) -> bool {
    on_it
        .active()
        .any(|held| held.kind.effect_id() == EffectId::COUNTERSPELL)
}

fn is_smoke(held: &Modifier) -> bool {
    matches!(held.kind, ModifierKind::SmokeOfDeceit { .. })
}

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

/// World-level state for Item Wave C mechanics.
/// Empty by default, contributing zero bytes to the world fingerprint when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemWaveCState {
    pub dust_zones: Vec<DustZone>,
    pub(super) gem_scans: Vec<(FowViewer, SlotId)>,
    attack_proc_waits: Vec<(Entity, ItemId, u32)>,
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

fn overwhelming_blink_beat(total_damage: i32, duration: u16, elapsed: u16) -> i32 {
    let beat = OVERWHELMING_DOT_BEAT_TICKS;
    let beats = duration.max(1) / beat;
    if beats == 0 || !elapsed.is_multiple_of(beat) {
        return 0;
    }
    let index = elapsed / beat;
    let previous = total_damage * i32::from(index - 1) / i32::from(beats);
    let current = total_damage * i32::from(index.min(beats)) / i32::from(beats);
    current - previous
}

impl World {
    pub(crate) fn use_blink_with_land(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        range: i32,
        on_land: Option<BlinkLand>,
    ) -> bool {
        if !self.blink_to(user, target, range) {
            return false;
        }
        let Some(land) = on_land else {
            return true;
        };
        match land {
            BlinkLand::Restore { heal, mana } => {
                if heal > 0 {
                    self.mend(user, user, heal);
                }
                if mana > 0 {
                    let cap = self.stats.get(user).map_or(Fixed::ZERO, |s| s.max_mana);
                    if let Some(pool) = self.mana.get_mut(user) {
                        pool.restore(Fixed::from_int(mana), cap);
                    }
                }
            }
            BlinkLand::Swift {
                move_pct,
                bonus_agi,
                ticks,
            } => {
                self.put_item_modifier(
                    user,
                    item,
                    user,
                    ModifierKind::SwiftBlink {
                        move_pct,
                        bonus_agi,
                    },
                    ticks,
                );
                self.ensure_stats(user);
            }
            BlinkLand::Overwhelming {
                radius,
                damage_base,
                pct_instant,
                pct_dot,
                move_slow,
                attack_slow,
                ticks,
            } => {
                self.overwhelming_blink_land(
                    user,
                    item,
                    radius,
                    (damage_base, pct_instant, pct_dot),
                    (move_slow, attack_slow),
                    ticks,
                );
            }
        }
        true
    }

    fn overwhelming_blink_land(
        &mut self,
        user: Entity,
        item: ItemId,
        radius: i32,
        (damage_base, pct_instant, pct_dot): (i32, i32, i32),
        (move_slow, attack_slow): (i32, i32),
        ticks: u32,
    ) {
        let Some(at) = self.pos(user) else {
            return;
        };
        let str_val = self
            .stats
            .get(user)
            .map_or(0, |s| s.attributes.strength.to_int().max(0));
        let instant = damage_base + str_val * pct_instant / 100;
        let total_dot = str_val * pct_dot / 100;
        let amp_bp = self.item_magic_amp(user);
        let reach = self.widened_of(user, radius);
        let foes = self.foes_within(user, at, reach);
        for foe in foes {
            if self.is_spell_blocked(foe, false) {
                continue;
            }
            self.push_item_magic_hit(user, item, foe, instant, amp_bp);
            let kind = ModifierKind::OverwhelmingBlink {
                move_slow,
                attack_slow,
                total_dot,
                ticks_total: ticks as u16,
                ticks_done: 0,
                damage_amp_bp: amp_bp,
            };
            self.put_item_modifier(user, item, foe, kind, ticks);
            self.ensure_stats(foe);
        }
    }

    pub(crate) fn use_force_push(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        kind: ForceKind,
        reach: i32,
    ) -> bool {
        if let (
            ForceKind::Harpoon {
                pull_ticks,
                min_distance,
                ..
            },
            Target::Pos(at),
        ) = (kind, target)
        {
            let (Some(from), Some(side)) = (self.pos(user), self.team.get(user).copied()) else {
                return false;
            };
            let Some((tree_at, _)) = self.trees.nearest_known(side, at, rules::units(150)) else {
                return false;
            };
            let max_reach = self.reach_of(user, reach) + rules::CAST_RANGE_MOTION_BUFFER;
            if !self.item_wave_c.reflecting && !from.within(tree_at, rules::units(max_reach)) {
                return false;
            }
            let dist =
                bota_core::isqrt64(from.distance_squared(tree_at)) / i64::from(Fixed::ONE.raw);
            let pull_dist = (dist as i32 - min_distance).max(0);
            if pull_dist > 0 {
                let dir =
                    super::cast_helpers::unit_dir_or_facing(from, tree_at, self.facing_of(user));
                self.start_linear_push(user, item, user, Some(dir), pull_dist, pull_ticks);
            }
            return true;
        }
        let Some(on) = self
            .item_unit_target(target)
            .filter(|&u| self.living_unit(u))
        else {
            return false;
        };
        let Some(enemy) = self.item_enemies(user, on) else {
            return false;
        };
        if self.stats.get(on).is_none_or(|s| s.invulnerable)
            || (enemy && !self.can_target_enemy_with_item(user, on))
        {
            return false;
        }
        let effective_reach = match kind {
            ForceKind::Harpoon { .. } if !enemy => return false,
            ForceKind::Force { .. } | ForceKind::Pike { .. }
                if self.locked_in_place(on) || self.rooted(on) =>
            {
                return false;
            }
            ForceKind::Force { .. } | ForceKind::Pike { .. } if enemy => item_def(item)
                .map_or(reach, |def| {
                    self.reach_of(user, self.item_range_at(user, def, on))
                }),
            _ => reach,
        };
        if !self.item_wave_c.reflecting && !self.item_in_reach(user, on, effective_reach) {
            return false;
        }
        if enemy && self.check_item_spell_shield(user, on, item) {
            return true;
        }

        self.apply_force_push(user, item, on, kind, enemy)
    }

    fn apply_force_push(
        &mut self,
        user: Entity,
        item: ItemId,
        on: Entity,
        kind: ForceKind,
        enemy: bool,
    ) -> bool {
        match kind {
            ForceKind::Pike {
                push_length,
                push_ticks,
                ..
            } if !enemy => self.start_linear_push(user, item, on, None, push_length, push_ticks),
            ForceKind::Force {
                push_length,
                push_ticks,
                ..
            } => self.push_force_staff(user, item, on, (push_length, push_ticks), enemy),
            ForceKind::Pike {
                enemy_length,
                enemy_push_ticks,
                max_attacks,
                bonus_attack_speed,
                buff_ticks,
                ..
            } => {
                let Some((from, to)) = self.pos(user).zip(self.pos(on)) else {
                    return false;
                };
                self.push_item_pair(
                    user,
                    item,
                    [on, user],
                    (from, to),
                    enemy_length,
                    enemy_push_ticks,
                );
                let kind = ModifierKind::HurricanePikeRange {
                    target: wire_id(on),
                    attacks_left: max_attacks,
                    bonus_as: bonus_attack_speed,
                };
                self.put_item_modifier(user, item, user, kind, buff_ticks);
                self.ensure_stats(user);
                true
            }
            ForceKind::Harpoon {
                pull_ticks,
                pull_distance_pct,
                min_distance,
                max_distance,
            } => {
                let Some((from, to)) = self.pos(user).zip(self.pos(on)) else {
                    return false;
                };
                let dist =
                    bota_core::isqrt64(from.distance_squared(to)) / i64::from(Fixed::ONE.raw);
                let gap = (dist as i32 - min_distance).clamp(0, max_distance);
                let ranged = self
                    .stats
                    .get(user)
                    .is_some_and(|s| s.projectile_speed.is_some());
                let each = if ranged {
                    gap * pull_distance_pct / 100
                } else {
                    gap / 2
                }
                .max(0);
                if each > 0 {
                    self.push_item_pair(user, item, [user, on], (from, to), each, pull_ticks);
                }
                true
            }
        }
    }

    fn push_force_staff(
        &mut self,
        user: Entity,
        item: ItemId,
        on: Entity,
        (push_length, push_ticks): (i32, u32),
        enemy: bool,
    ) -> bool {
        // Force Staff and Caduceus can be cast on a Tormentor without displacing it.
        let accepted = self.start_linear_push(user, item, on, None, push_length, push_ticks)
            || self.kind.get(on) == Some(&UnitKind::Tormentor);
        // Caduceus' active shares the proc effect without starting the passive timers.
        if accepted
            && item == ItemId::CADUCEUS
            && let Some(spec) = item_def(item).and_then(|def| def.spell_cast_proc)
            && (!enemy || !self.is_spell_blocked(on, false))
        {
            self.apply_spell_proc(user, item, on, spec, enemy);
        }
        accepted
    }

    fn push_item_pair(
        &mut self,
        user: Entity,
        item: ItemId,
        [first, second]: [Entity; 2],
        (from, to): (Vec2, Vec2),
        distance: i32,
        ticks: u32,
    ) {
        let direction = super::cast_helpers::unit_dir_or_facing(from, to, self.facing_of(user));
        let opposite = Vec2 {
            x: -direction.x,
            y: -direction.y,
        };
        self.start_linear_push(user, item, first, Some(direction), distance, ticks);
        self.start_linear_push(user, item, second, Some(opposite), distance, ticks);
    }

    pub(crate) fn start_linear_push(
        &mut self,
        source: Entity,
        item: ItemId,
        on: Entity,
        dir: Option<Vec2>,
        distance: i32,
        duration: u32,
    ) -> bool {
        self.start_linear_displacement(source, Inflictor::Item(item), on, dir, distance, duration)
    }

    fn nullifier_force_reduction_pct(&self, on: Entity) -> i32 {
        let Some(mods) = self.modifiers.get(on) else {
            return 0;
        };
        let mut best = 0;
        for held in mods.active() {
            if let ModifierKind::ItemBuff { item, index, .. } = held.kind
                && let Some(def) = item_def(item)
                && let Some(template) = def.modifiers.get(usize::from(index))
                && template.continuous_dispel
                && !self.blocks_instant_effect(on, template.pierces_immunity)
            {
                best = best.max(def.value_int("knockback_reduction").clamp(0, 100));
            }
        }
        best
    }

    pub(super) fn start_linear_displacement(
        &mut self,
        source: Entity,
        inflictor: Inflictor,
        on: Entity,
        dir: Option<Vec2>,
        distance: i32,
        duration: u32,
    ) -> bool {
        let enemy_push = self.team.get(source) != self.team.get(on);
        let distance = if !enemy_push {
            let nullifier_cut = self.nullifier_force_reduction_pct(on);
            (i64::from(distance) * i64::from((100 - nullifier_cut).clamp(0, 100)) / 100) as i32
        } else {
            distance
        };
        let Some(tf) = self.transform.get(on).copied() else {
            return false;
        };
        let distance = rules::units(distance);
        let aim = bota_core::clamp_to_map(match dir {
            Some(dir) => {
                tf.pos
                    + Vec2 {
                        x: dir.x * distance,
                        y: dir.y * distance,
                    }
            }
            None => bota_core::point_ahead(tf.pos, tf.facing, distance),
        });
        let team = self.team.get(source).copied().unwrap_or(Team::Neutral);
        let tree_radius = if matches!(inflictor, Inflictor::Item(_)) {
            self.hull
                .get(on)
                .map_or(rules::HERO_COLLISION, |h| h.collision.to_int())
        } else {
            0
        };
        let push = Push {
            source,
            inflictor,
            team,
            aim,
            speed: Fixed::ZERO,
            clear: tf.pos,
            effect: None,
            kind: crate::game::PushKind::Displace,
            phase: PushPhase::Arc {
                from: tf.pos,
                started: self.tick,
                duration: duration.max(1),
                height: 0,
                tree_radius,
                landing: None,
            },
        };
        let started = self.start_forced_motion(on, push);
        if started
            && matches!(
                inflictor,
                Inflictor::Item(ItemId::FORCE_STAFF | ItemId::HURRICANE_PIKE | ItemId::CADUCEUS)
            )
            && self.modifiers.get(on).is_some_and(|mods| {
                mods.active()
                    .any(|h| matches!(h.kind, ModifierKind::PounceLeash { .. }))
            })
        {
            self.remove_stat_modifiers_where(on, crate::game::RemovalReason::Removed, |h| {
                matches!(h.kind, ModifierKind::PounceLeash { .. })
            });
            self.ensure_stats(on);
        }
        started
    }

    /// Whether `attacker` currently has Hurricane Pike's unlimited-range buff against enemy `target`.
    pub(crate) fn has_pike_unlimited_range(&self, attacker: Entity, target: Entity) -> bool {
        if self.team.get(attacker) == self.team.get(target) {
            return false;
        }
        let target_id = wire_id(target);
        self.modifiers.get(attacker).is_some_and(|mods| {
            mods.active().any(|m| {
                matches!(
                    m.kind,
                    ModifierKind::HurricanePikeRange {
                        target: id,
                        attacks_left,
                        ..
                    } if id == target_id && attacks_left > 0
                )
            })
        })
    }

    /// Consumes one Hurricane Pike unlimited-range attack charge when `attacker` strikes `target`.
    pub(crate) fn consume_pike_attack(&mut self, attacker: Entity, target: Entity) {
        let target_id = wire_id(target);
        let mut changed = false;
        if let Some(mods) = self.modifiers.get_mut(attacker) {
            for m in &mut mods.0 {
                if let ModifierKind::HurricanePikeRange {
                    target: id,
                    attacks_left,
                    ..
                } = &mut m.kind
                    && *id == target_id
                    && *attacks_left > 0
                {
                    *attacks_left -= 1;
                    if *attacks_left == 0 {
                        m.ticks_left = Some(0);
                    }
                    changed = true;
                    break;
                }
            }
        }
        if changed {
            self.remove_modifiers_where(attacker, crate::game::RemovalReason::Consumed, |m| {
                m.ticks_left == Some(0)
            });
            self.ensure_stats(attacker);
        }
    }

    /// Passive Echo Strike (Echo Sabre / Harpoon): on a melee real hero's attack,
    /// grants `ECHO_SABRE_HASTE` (+490 AS) for the follow-up strike and starts cooldown.
    /// The movement slow is applied only in [`Self::on_attack_landed_echo_sabre`] when an attack lands.
    pub(crate) fn trigger_echo_strike(&mut self, attacker: Entity, target: Entity) {
        if let Some(mods) = self.modifiers.get_mut(attacker)
            && let Some(haste) = mods
                .0
                .iter_mut()
                .find(|m| m.kind.effect_id() == EffectId::ECHO_SABRE_HASTE)
        {
            // Keep active through this tick's `land_strikes` so the follow-up hit can apply slow,
            // then expire at the start of the next tick before another attack cycle advances.
            haste.ticks_left = Some(1);
            return;
        }
        if !self.is_non_illusion_hero(attacker)
            || self
                .stats
                .get(attacker)
                .is_none_or(|s| s.projectile_speed.is_some())
            || !self.proc_target(attacker, target)
        {
            return;
        }
        if self
            .item_wave_c
            .echo_cooldowns
            .iter()
            .any(|&(e, cd)| e == attacker && cd > 0)
        {
            return;
        }
        let Some((item, spec)) = self
            .proc_items(attacker)
            .find_map(|def| def.echo_strike.map(|spec| (def.id, spec)))
        else {
            return;
        };
        let cd = self.cooldown_after_rate(attacker, spec.cooldown_ticks);
        if let Some(entry) = self
            .item_wave_c
            .echo_cooldowns
            .iter_mut()
            .find(|(e, _)| *e == attacker)
        {
            entry.1 = cd;
        } else if cd > 0 {
            self.item_wave_c.echo_cooldowns.push((attacker, cd));
        }
        self.mirror_passive_item_cooldown(attacker, cd, |def| def.echo_strike.is_some());
        let haste = ModifierKind::StatMod {
            effect: EffectId::ECHO_SABRE_HASTE,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                attack_speed: 490,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.put_item_modifier(attacker, item, attacker, haste, 45);
        self.ensure_stats(attacker);
    }

    /// Applies Echo Sabre / Harpoon movement slow strictly on landed attacks (never on missed swings).
    pub(crate) fn on_attack_landed_echo_sabre(&mut self, attacker: Entity, target: Entity) {
        let item = self.modifiers.get(attacker).and_then(|mods| {
            mods.active().find_map(|m| {
                (m.kind.effect_id() == EffectId::ECHO_SABRE_HASTE)
                    .then_some(m.inflictor)
                    .flatten()
                    .and_then(|inf| match inf {
                        Inflictor::Item(id) => Some(id),
                        Inflictor::Ability(_) => None,
                    })
            })
        });
        let Some(item) = item else {
            return;
        };
        let Some(spec) = item_def(item).and_then(|def| def.echo_strike) else {
            return;
        };
        if !self.is_spell_blocked(target, false) {
            let kind = ModifierKind::EchoSabreSlow {
                slow_pct: spec.slow_pct,
                attack_slow: spec.attack_slow,
            };
            self.put_item_modifier(attacker, item, target, kind, spec.slow_ticks);
            self.ensure_stats(target);
        }
    }

    /// Passive Phylactery / Caduceus proc when a unit-targeted ability is cast on `target`.
    pub(crate) fn trigger_spell_cast_proc(
        &mut self,
        caster: Entity,
        ability: bota_proto::AbilityId,
        target: Target,
    ) {
        if self.item_wave_c.reflecting || !self.is_non_illusion_hero(caster) {
            return;
        }
        if !bota_core::ability_def(ability).is_some_and(|def| def.procs_magic_stick && !def.toggle)
        {
            return;
        }
        let Some(on) = self
            .item_unit_target(target)
            .filter(|&unit| self.living_unit(unit))
        else {
            return;
        };
        if self.kind.get(on).is_none_or(|kind| {
            let def = bota_core::kind_def(*kind);
            def.structure
                || *kind == bota_proto::UnitKind::Ward
                || *kind == bota_proto::UnitKind::Courier
        }) {
            return;
        }
        let Some(enemy) = self.item_enemies(caster, on) else {
            return;
        };
        let best = self
            .proc_items(caster)
            .filter_map(|def| def.spell_cast_proc.map(|spec| (def.id, spec)))
            .max_by_key(|(_, spec)| spec.enemy_damage + spec.ally_heal);
        let Some((item, spec)) = best else { return };
        let (enemy_cd, ally_cd) = self
            .item_wave_c
            .spell_proc_cooldowns
            .iter()
            .find(|&&(entity, _, _)| entity == caster)
            .map_or((0, 0), |&(_, enemy, ally)| (enemy, ally));
        if enemy {
            if enemy_cd > 0 || spec.enemy_damage <= 0 || self.is_spell_blocked(on, false) {
                return;
            }
            let cd = self.cooldown_after_rate(caster, spec.enemy_cooldown);
            self.set_spell_proc_cd(caster, cd, ally_cd);
            self.mirror_passive_item_cooldown(caster, cd, |def| def.spell_cast_proc.is_some());
        } else {
            if ally_cd > 0 || spec.ally_heal <= 0 {
                return;
            }
            self.set_spell_proc_cd(
                caster,
                enemy_cd,
                self.cooldown_after_rate(caster, spec.ally_cooldown),
            );
        }
        self.apply_spell_proc(caster, item, on, spec, enemy);
    }

    fn proc_items(&self, holder: Entity) -> impl Iterator<Item = &'static bota_core::ItemDef> + '_ {
        self.active_item_stacks(holder).filter_map(|(_, stack)| {
            item_def(stack.id).filter(|def| def.aim.is_some() || stack.cooldown == 0)
        })
    }

    fn mirror_passive_item_cooldown(
        &mut self,
        holder: Entity,
        cd: u32,
        matches_proc: impl Fn(&bota_core::ItemDef) -> bool,
    ) {
        if cd > 0
            && let Some(bag) = self.inventory.get_mut(holder)
        {
            for stack in bag.every_stack_mut() {
                if item_def(stack.id).is_some_and(|def| def.aim.is_none() && matches_proc(def)) {
                    stack.cooldown = stack.cooldown.max(cd);
                }
            }
        }
    }

    fn apply_spell_proc(
        &mut self,
        user: Entity,
        item: ItemId,
        on: Entity,
        spec: SpellCastProc,
        enemy: bool,
    ) {
        let (kind, ticks) = if enemy {
            self.push_item_magic_hit(user, item, on, spec.enemy_damage, self.item_magic_amp(user));
            if spec.enemy_slow_pct <= 0 {
                return;
            }
            (
                ModifierKind::CaduceusSlow {
                    effect: spec.enemy_effect,
                    slow_pct: spec.enemy_slow_pct,
                },
                spec.enemy_slow_ticks,
            )
        } else {
            if spec.ally_heal > 0 {
                self.mend(user, on, spec.ally_heal);
            }
            if spec.ally_haste_pct <= 0 {
                return;
            }
            (
                ModifierKind::CaduceusHaste {
                    move_pct: spec.ally_haste_pct,
                },
                spec.ally_haste_ticks,
            )
        };
        if ticks > 0 {
            self.put_item_modifier(user, item, on, kind, ticks);
            self.ensure_stats(on);
        }
    }

    fn set_spell_proc_cd(&mut self, caster: Entity, enemy_cd: u32, ally_cd: u32) {
        if let Some(entry) = self
            .item_wave_c
            .spell_proc_cooldowns
            .iter_mut()
            .find(|(e, _, _)| *e == caster)
        {
            entry.1 = enemy_cd;
            entry.2 = ally_cd;
        } else if enemy_cd > 0 || ally_cd > 0 {
            self.item_wave_c
                .spell_proc_cooldowns
                .push((caster, enemy_cd, ally_cd));
        }
    }

    /// Tango / Shared Tango can eat a planted Ironwood Tree from 450 units away (Dota 7.42a).
    pub(crate) fn tango_tree_reach(&self, user: Entity, target: Target, base_reach: i32) -> i32 {
        let Target::Pos(at) = target else {
            return base_reach;
        };
        if matches!(
            self.trees.nearest(at, rules::units(rules::TREE_RADIUS)),
            Some(crate::game::Tree::Planted(_))
        ) {
            base_reach.max(self.reach_of(user, 450))
        } else {
            base_reach
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn use_cyclone(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        ticks: u32,
        drop_damage: i32,
        ally_castable: bool,
        movable_speed: i32,
        reach: i32,
    ) -> bool {
        let Some(on) = self.item_unit_or_self(user, target) else {
            return false;
        };
        if !self.living_unit(on)
            || self
                .stats
                .get(on)
                .is_none_or(|s| s.out_of_world || s.invulnerable)
        {
            return false;
        }
        let Some(enemy) = self.item_enemies(user, on) else {
            return false;
        };
        if (enemy && !self.can_target_enemy_with_item(user, on))
            || (!enemy && on != user && !ally_castable)
            || (on != user && !self.item_wave_c.reflecting && !self.item_in_reach(user, on, reach))
        {
            return false;
        }
        if enemy && self.check_item_spell_shield(user, on, item) {
            return true;
        }

        // Basic dispel: debuffs on self/ally, buffs on enemy.
        let dispel_kind = if enemy {
            Dispel::Buffs
        } else {
            Dispel::Debuffs
        };
        self.dispel(on, dispel_kind, DispelPower::Basic);
        self.cancel_action(on);
        self.disjoint(on);
        let effect = if ally_castable {
            EffectId::WIND_WAKER
        } else {
            EffectId::CYCLONE
        };
        let allegiance = if enemy {
            crate::game::ModifierAllegiance::Hostile
        } else {
            crate::game::ModifierAllegiance::Friendly
        };
        let modifier = Modifier::new(
            ModifierKind::Cyclone {
                effect,
                drop_damage: if enemy { drop_damage } else { 0 },
                movable_speed: if on == user { movable_speed } else { 0 },
                damage_amp_bp: self.item_magic_amp(user),
            },
            Some(user),
            Some(Inflictor::Item(item)),
            Some(ticks),
        );
        self.put_modifier_allegiant(on, modifier, allegiance);
        self.ensure_stats(on);
        true
    }

    pub(crate) fn use_spell_shield(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: SpellShieldSpec,
        reach: i32,
    ) -> bool {
        let Some(on) = self.item_unit_or_self(user, target) else {
            return false;
        };
        if !self.is_hero(on) || !self.alive(on) || !self.item_ally_in_reach(user, on, reach) {
            return false;
        }
        match spec {
            SpellShieldSpec::Block { duration } => {
                // Linken's Sphere active only transfers to an allied hero, not self.
                if on == user {
                    return false;
                }
                let effective = self.item_cooldown(user, item);
                let ticks = if effective > 0 { effective } else { duration };
                self.put_item_modifier(user, item, on, ModifierKind::SpellBlock, ticks);
                true
            }
            SpellShieldSpec::Reflect { duration } => {
                self.dispel(on, Dispel::Debuffs, DispelPower::Basic);
                self.put_item_modifier(user, item, on, ModifierKind::EchoShell, duration);
                true
            }
        }
    }

    /// Consumes a transferred `ModifierKind::SpellBlock` or passive carried Linken's Sphere
    /// on `target` against a hostile cast from `from`.
    pub(crate) fn absorb_linkens(&mut self, target: Entity, from: Team) -> bool {
        if self.team.get(target).is_none_or(|&side| side == from) {
            return false;
        }
        // 0. Active Anti-Mage Counterspell blocks all enemy unit-targeted spells during its window
        // without expiring or consuming Linken's Sphere.
        if self.has_effect(target, EffectId::COUNTERSPELL) {
            return true;
        }
        // 1. Transferred Linken's buff takes priority.
        let mut took_block = false;
        self.remove_modifiers_where(target, crate::game::RemovalReason::Consumed, |m| {
            if !took_block && m.kind == ModifierKind::SpellBlock && m.ticks_left != Some(0) {
                took_block = true;
                true
            } else {
                false
            }
        });
        if took_block {
            return true;
        }
        // 2. Passive carried Linken's Sphere (real heroes only, unmuted, off cooldown).
        if !self.is_non_illusion_hero(target) || self.owes_wait(target, ItemId::LINKENS_SPHERE) {
            return false;
        }
        let ready_slot = self.inventory.get(target).and_then(|bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .position(|held| {
                    held.is_some_and(|stack| {
                        stack.id == ItemId::LINKENS_SPHERE
                            && stack.mute == 0
                            && stack.cooldown == 0
                            && !self.item_muted_for(target, &stack)
                    })
                })
        });
        let Some(slot) = ready_slot else {
            return false;
        };
        let cooldown = self.item_cooldown(target, ItemId::LINKENS_SPHERE);
        if let Some(stack) = self
            .inventory
            .get_mut(target)
            .and_then(|bag| bag.slots[slot].as_mut())
        {
            stack.touched = true;
        }
        self.start_item_cooldown(target, ItemId::LINKENS_SPHERE, cooldown);
        true
    }

    /// Whether `target` currently has an active Lotus Orb Echo Shell or Anti-Mage Counterspell.
    pub(crate) fn has_echo_shell(&self, target: Entity) -> bool {
        self.modifiers.get(target).is_some_and(|mods| {
            mods.active().any(|m| {
                m.kind == ModifierKind::EchoShell || m.kind.effect_id() == EffectId::COUNTERSPELL
            })
        })
    }

    /// Checks Lotus Orb reflection and Linken's Sphere block for a hostile unit-targeted item.
    ///
    /// Per Dota 7.42 rules, Lotus Orb's Echo Shell reflects the hostile cast back at `caster`
    /// WITHOUT blocking the original cast (so both effects occur unless Linken's Sphere is also
    /// active, in which case Echo Shell still reflects and Linken's Sphere blocks the incoming
    /// cast). Returns `true` only when Linken's Sphere blocked the incoming item.
    pub(crate) fn check_item_spell_shield(
        &mut self,
        caster: Entity,
        target: Entity,
        item: ItemId,
    ) -> bool {
        if bota_core::is_neutral_item(item) {
            return false;
        }
        let Some(from) = self.team.get(caster).copied() else {
            return false;
        };
        if self.echo_shell_reflects(target)
            && let Some(def) = item_def(item)
        {
            self.item_wave_c.reflecting = true;
            let _ = self.use_effect(target, 0, (item, def), Target::Unit(wire_id(caster)));
            self.item_wave_c.reflecting = false;
        }
        self.absorb_linkens(target, from)
    }

    /// Unified Lotus Orb reflection + Linken's Sphere / Spell Block check for impact-timed
    /// ability projectiles. Tracks reflected missiles in [`ItemWaveCState::reflected_missiles`]
    /// so custom payload variants without a `reflected` field still reflect at most once.
    pub(crate) fn resolve_projectile_spell_shield(
        &mut self,
        missile: Entity,
        caster: Entity,
        target: Entity,
        ability_id: bota_proto::AbilityId,
        source_team: Team,
        payload_reflected: bool,
    ) -> bool {
        let reflected = payload_reflected | self.take_reflected_missile(missile);
        let level = self.carried_level(caster, ability_id).max(1);
        self.check_ability_spell_shield(caster, target, ability_id, level, source_team, reflected)
    }

    /// Checks Lotus Orb reflection and Linken's Sphere / Spell Block for a `BlockTiming::Impact`
    /// hostile unit-targeted ability projectile. Reflects back at `caster` on impact unless
    /// already `reflected`; returns `true` only if Spell Block / Linken's absorbed the impact.
    pub(crate) fn check_ability_spell_shield(
        &mut self,
        caster: Entity,
        target: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        source_team: Team,
        reflected: bool,
    ) -> bool {
        if !reflected && self.alive(caster) {
            self.reflect_ability_if_echo_shell(
                caster,
                ability_id,
                level,
                Target::Unit(wire_id(target)),
            );
        }
        self.try_spell_block(target, source_team)
    }

    /// Reflects a unit-targeted hostile ability back at `caster` if `target` wears Echo Shell.
    /// Protected by `self.item_wave_c.reflecting` to prevent infinite loops.
    pub(crate) fn reflect_ability_if_echo_shell(
        &mut self,
        caster: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        target: Target,
    ) {
        if !self.triggers_spell_reflect(caster, ability_id) {
            return;
        }
        let Some(on) = self.unit_aimed_at(target).filter(|&unit| self.alive(unit)) else {
            return;
        };
        if !self.echo_shell_reflects(on) || self.team.get(caster) == self.team.get(on) {
            return;
        }
        let counterspell = self.has_effect(on, EffectId::COUNTERSPELL);
        let bonus_debuff_amp = self.reflected_debuff_amp_of(on);
        let block_on_cast = bota_core::ability_def(ability_id)
            .is_some_and(|def| def.block == bota_core::BlockTiming::Cast);
        let absorbed = block_on_cast
            && self
                .team
                .get(on)
                .copied()
                .is_some_and(|side| self.try_spell_block(caster, side));
        if !absorbed {
            let back = self.reflected_target(caster, on, ability_id, target);
            self.item_wave_c.reflecting = true;
            self.item_wave_c.echo_cast = true;
            self.item_wave_c.reflect_debuff_amp_pct = bonus_debuff_amp;
            self.item_wave_c.reflect_source = Some((on, caster));
            self.apply_reflected_ability(caster, on, ability_id, level, back);
            self.item_wave_c.reflect_source = None;
        } else if ability_id == bota_proto::AbilityId::ARC_LIGHTNING {
            self.bounce_blocked_arc_lightning(
                on,
                usize::from(level.saturating_sub(1)),
                Target::Unit(wire_id(caster)),
            );
        }
        self.item_wave_c.reflecting = false;
        self.item_wave_c.echo_cast = false;
        self.item_wave_c.reflect_debuff_amp_pct = 0;
        if counterspell {
            self.on_counterspell_reflect(on, caster);
        }
    }

    fn reflected_target(
        &self,
        caster: Entity,
        on: Entity,
        ability_id: bota_proto::AbilityId,
        target: Target,
    ) -> Target {
        if let Target::VectorUnit { end, .. } = target
            && bota_core::ability_def(ability_id)
                .is_some_and(|def| def.aim == bota_proto::Aim::Vector)
            && let (Some(caster_pos), Some(on_pos)) = (self.pos(caster), self.pos(on))
        {
            let reflected_end = bota_core::clamp_to_map(Vec2 {
                x: caster_pos.x + (on_pos.x - end.x),
                y: caster_pos.y + (on_pos.y - end.y),
            });
            return Target::VectorUnit {
                unit: wire_id(caster),
                end: reflected_end,
            };
        }
        Target::Unit(wire_id(caster))
    }

    /// Marks `missile` as spawned by a spell reflection, pruning expired missiles.
    pub(crate) fn record_reflected_missile(&mut self, missile: Entity) {
        let tracking = &self.tracking;
        let missiles = &mut self.item_wave_c.reflected_missiles;
        missiles.retain(|&held| tracking.get(held).is_some());
        if !missiles.contains(&missile) {
            missiles.push(missile);
        }
    }

    /// Returns `true` and consumes the marker if `missile` was spawned by a reflection.
    pub(crate) fn take_reflected_missile(&mut self, missile: Entity) -> bool {
        let missiles = &mut self.item_wave_c.reflected_missiles;
        missiles
            .iter()
            .position(|&held| held == missile)
            .is_some_and(|at| {
                missiles.swap_remove(at);
                true
            })
    }

    /// The debuff duration bonus (%) a spell `reflector` sends back carries: its Counterspell's
    /// reflected debuff duration while Counterspell is active, nothing for a Lotus Orb.
    pub(crate) fn reflected_debuff_amp_of(&self, reflector: Entity) -> i16 {
        if !self.has_effect(reflector, EffectId::COUNTERSPELL) {
            return 0;
        }
        let rank = self
            .carried_level(reflector, bota_proto::AbilityId::COUNTERSPELL)
            .max(1)
            - 1;
        self.lv_int(
            reflector,
            &CS_V.reflected_debuff_duration_pct,
            usize::from(rank),
        ) as i16
    }

    /// Notes the debuff duration bonus a reflected tracking missile carries to its impact,
    /// forgetting those of missiles gone without one.
    pub(crate) fn record_reflected_debuff_amp(&mut self, missile: Entity, pct: i16) {
        let tracking = &self.tracking;
        let amps = &mut self.item_wave_c.reflected_debuff_amps;
        amps.retain(|&(held, _)| tracking.get(held).is_some());
        if pct != 0 {
            amps.push((missile, pct));
        }
    }

    /// Takes the debuff duration bonus a reflected tracking missile carried to its impact.
    pub(crate) fn take_reflected_debuff_amp(&mut self, missile: Entity) -> i16 {
        let amps = &mut self.item_wave_c.reflected_debuff_amps;
        amps.iter()
            .position(|&(held, _)| held == missile)
            .map_or(0, |at| amps.swap_remove(at).1)
    }

    fn echo_shell_reflects(&self, on: Entity) -> bool {
        !self.item_wave_c.reflecting && self.has_echo_shell(on)
    }

    fn apply_reflected_ability(
        &mut self,
        caster: Entity,
        on: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        back: Target,
    ) {
        if ability_id == bota_proto::AbilityId::SUNDER {
            let minimum = self.sunder_minimum(caster, usize::from(level.saturating_sub(1)));
            self.cast_sunder_with_minimum(on, back, minimum);
        } else if let Some(neutral) = bota_core::NeutralAbility::of(ability_id) {
            let _ = self.cast_spell(on, neutral, level, back);
        } else if ability_id == bota_proto::AbilityId::NIGHTMARE {
            self.reflect_nightmare(caster, on, level);
        } else if ability_id == bota_proto::AbilityId::FIENDS_GRIP {
            self.reflect_fiends_grip(caster, on, level);
        } else if ability_id == bota_proto::AbilityId::SOLAR_BIND {
            self.reflect_solar_bind(on, caster, level);
        } else {
            self.cast_reflected_hero_ability(caster, on, ability_id, level, back);
        }
    }

    fn cast_reflected_hero_ability(
        &mut self,
        caster: Entity,
        on: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        back: Target,
    ) {
        let Some(hooks) = crate::game::ability_hooks(ability_id) else {
            return;
        };
        // Inherit the original caster's talents (Dota 7.38+) alongside Scepter/Shard via
        // `reflect_source`, and temporarily grant `ability_id` at `level` on `on`'s book.
        let caster_talents = self.abilities.get(caster).map(|book| {
            let keys = if book.has_tree() {
                book.talent_keys
            } else {
                self.seats
                    .iter()
                    .find(|seat| seat.unit == Some(caster))
                    .and_then(|seat| bota_core::hero_talent_keys(seat.hero))
            };
            (book.tree, keys, book.talents)
        });
        let prev_talents = self
            .abilities
            .get(on)
            .map(|book| (book.tree, book.talent_keys, book.talents));
        let prev_level = self.abilities.get(on).and_then(|book| {
            book.slots
                .iter()
                .find(|s| s.id == ability_id)
                .map(|s| s.level)
        });
        let mut added_temp = false;
        if let Some(book) = self.abilities.get_mut(on) {
            if let Some((tree, keys, talents)) = caster_talents {
                book.tree = tree;
                book.talent_keys = keys;
                book.talents = talents;
            }
            if let Some(slot) = book.slots.iter_mut().find(|s| s.id == ability_id) {
                slot.level = level;
            } else {
                book.slots.push(crate::game::AbilityState {
                    id: ability_id,
                    level,
                    cooldown: 0,
                    auto_cast: false,
                });
                added_temp = true;
            }
        }
        let _ = (hooks.on_cast)(self, on, back);
        if let Some(book) = self.abilities.get_mut(on) {
            if let Some((tree, keys, talents)) = prev_talents {
                book.tree = tree;
                book.talent_keys = keys;
                book.talents = talents;
            }
            if added_temp {
                if let Some(pos) = book.slots.iter().rposition(|s| s.id == ability_id) {
                    book.slots.remove(pos);
                }
            } else if let Some(old) = prev_level
                && let Some(slot) = book.slots.iter_mut().find(|s| s.id == ability_id)
            {
                slot.level = old;
            }
        }
    }

    pub(crate) fn use_invisibility(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: InvisSpec,
        reach: i32,
    ) -> bool {
        let on = if spec.ally_castable {
            let Some(on) = self.item_unit_or_self(user, target) else {
                return false;
            };
            on
        } else {
            user
        };
        if !self.living_unit(on) || !self.item_ally_in_reach(user, on, reach) {
            return false;
        }
        // Reveal prior invisibility before putting the new one so self-cast items do not strip themselves.
        let encore_repeat = on != user
            && self.modifiers.get(user).is_some_and(|mods| {
                mods.0
                    .iter()
                    .any(|h| h.ticks_left == h.ticks_total && h.kind.effect_id() == spec.effect)
            });
        if !encore_repeat {
            self.break_silent_as_the_grave(user);
            self.reveal(user, false);
            self.note_invis_broken(user);
        }
        self.put_item_modifier(
            user,
            item,
            on,
            ModifierKind::ItemInvis {
                effect: spec.effect,
                fade_left: spec.fade_ticks as u16,
                move_pct: spec.move_pct,
                backstab_damage: spec.backstab_damage,
                break_ticks: spec.break_ticks as u16,
                magic_barrier_left: spec.magic_barrier,
                phased: spec.phased,
            },
            spec.duration,
        );
        self.ensure_stats(on);
        true
    }

    /// Breaks item invisibility when `unit` casts an ability or item.
    /// Glimmer Cape restarts its secondary fade delay so the magic barrier stays intact.
    pub(crate) fn reveal_item_invis(&mut self, unit: Entity) {
        let mut changed = false;
        if let Some(mods) = self.modifiers.get_mut(unit) {
            for m in &mut mods.0 {
                if let ModifierKind::ItemInvis {
                    effect, fade_left, ..
                } = &mut m.kind
                    && *effect == EffectId::GLIMMER_CAPE_FADE
                    && *fade_left == 0
                {
                    *fade_left = glimmer_secondary_fade_ticks();
                    changed = true;
                }
            }
        }
        if self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |m| {
            matches!(
                m.kind,
                ModifierKind::ItemInvis { effect, .. } if effect != EffectId::GLIMMER_CAPE_FADE
            )
        }) > 0
        {
            changed = true;
        }
        if changed {
            self.ensure_stats(unit);
        }
        self.reveal_wind_walk(unit);
    }

    /// Consumes item invisibility (and Smoke of Deceit) on attack, returning optional
    pub(super) fn apply_item_backstab(
        &mut self,
        attacker: Entity,
        target: Entity,
        backstab: Option<(i32, u32, Option<ItemId>)>,
        potency: bota_core::ItemPotency,
    ) -> i32 {
        let Some((damage, break_ticks, item)) = backstab else {
            return 0;
        };
        if break_ticks > 0 && self.living_unit(target) {
            let duration = potency.scale(break_ticks as i32).max(1) as u32;
            self.put_modifier(
                target,
                Modifier::new(
                    ModifierKind::SilverEdgeBreak,
                    Some(attacker),
                    item.map(Inflictor::Item),
                    Some(duration),
                ),
            );
            self.ensure_stats(target);
        }
        damage
    }

    /// `(backstab_damage, break_ticks, inflictor_item)` for Shadow Blade / Silver Edge.
    pub(crate) fn consume_invis_on_attack(
        &mut self,
        attacker: Entity,
    ) -> Option<(i32, u32, Option<ItemId>)> {
        let mut result: Option<(i32, u32, Option<ItemId>)> = None;
        let mut changed = false;
        if let Some(mods) = self.modifiers.get_mut(attacker) {
            for m in &mut mods.0 {
                if let ModifierKind::ItemInvis {
                    effect,
                    fade_left,
                    backstab_damage,
                    break_ticks,
                    ..
                } = &mut m.kind
                {
                    if *effect == EffectId::GLIMMER_CAPE_FADE {
                        if *fade_left == 0 {
                            *fade_left = glimmer_secondary_fade_ticks();
                            changed = true;
                        }
                    } else if *fade_left == 0 && (*backstab_damage > 0 || *break_ticks > 0) {
                        let item = match m.inflictor {
                            Some(Inflictor::Item(id)) => Some(id),
                            _ => None,
                        };
                        result = Some((*backstab_damage, u32::from(*break_ticks), item));
                    }
                }
            }
        }
        if self.remove_modifiers_where(attacker, crate::game::RemovalReason::Consumed, |m| {
            matches!(m.kind, ModifierKind::SmokeOfDeceit { .. })
                || matches!(
                    m.kind,
                    ModifierKind::ItemInvis { effect, .. } if effect != EffectId::GLIMMER_CAPE_FADE
                )
        }) > 0
        {
            changed = true;
        }
        if changed {
            self.ensure_stats(attacker);
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn use_dust(
        &mut self,
        user: Entity,
        item: ItemId,
        radius: i32,
        duration: u32,
        linger: u32,
        slow_pct: i32,
        damage: i32,
    ) -> bool {
        let Some((at, team)) = self.item_origin(user) else {
            return false;
        };
        let zone = DustZone {
            team,
            source: user,
            item,
            at,
            radius: self.widened_units_of(user, radius),
            slow_pct,
            damage,
            linger,
            ticks_left: duration,
        };
        for foe in self.foes_within(user, at, rules::units(zone.radius)) {
            self.dust_reveal(zone, foe);
        }
        push_bounded(&mut self.item_wave_c.dust_zones, MAX_DUST_ZONES, zone);
        true
    }

    fn dust_reveal(&mut self, zone: DustZone, foe: Entity) {
        let Some(stats) = self.stats.get(foe).filter(|stats| !stats.invulnerable) else {
            return;
        };
        if zone.damage > 0
            && stats.hides
            && !stats.true_sight_immune
            && !self.has_effect(foe, EffectId::DUST_OF_APPEARANCE)
        {
            let amp = self.item_magic_amp(zone.source);
            self.push_item_magic_hit(zone.source, zone.item, foe, zone.damage, amp);
        }
        self.put_item_modifier(
            zone.source,
            zone.item,
            foe,
            ModifierKind::DustRevealed {
                slow_pct: zone.slow_pct,
            },
            zone.linger,
        );
        self.ensure_stats(foe);
    }

    pub(crate) fn use_gem_scan(
        &mut self,
        user: Entity,
        target: Target,
        active_radius: i32,
        duration: u32,
        reach: i32,
    ) -> bool {
        let Target::Pos(at) = target else {
            return false;
        };
        let Some((from, team)) = self.item_origin(user) else {
            return false;
        };
        if !from.within(at, rules::units(reach)) {
            return false;
        }
        let radius = self.widened_units_of(user, active_radius);
        // Live Dota 7.42a: Gem active (`modifier_truesight_fow`) reveals units without lighting terrain FoW.
        self.add_fow_viewer_with_truesight(team, at, 0, rules::units(radius), duration);
        if let Some((&owner, &viewer)) = self.owner.get(user).zip(self.fow_viewers.last()) {
            self.prune_gem_scans();
            push_bounded(
                &mut self.item_wave_c.gem_scans,
                crate::game::MAX_FOW_VIEWERS,
                (viewer, owner),
            );
        }
        true
    }

    pub(super) fn evict_gem_scan_for_viewer(&mut self, evicted: crate::game::FowViewer) {
        if let Some(pos) = self
            .item_wave_c
            .gem_scans
            .iter()
            .position(|(viewer, _)| *viewer == evicted)
        {
            let (_, owner) = self.item_wave_c.gem_scans.remove(pos);
            self.true_sight_lingers
                .0
                .retain(|e| !(e.side == evicted.side && e.provider == Some(owner)));
        }
    }

    pub(super) fn prune_gem_scans(&mut self) {
        self.item_wave_c
            .gem_scans
            .retain(|(viewer, _)| viewer.until > self.tick && self.fow_viewers.contains(viewer));
    }

    /// Seats whose active Gem scan reveals a ward at this position to their side
    /// (matching [`super::visibility::SightViewer::detects`] with `WARD_TRUE_SIGHT_BOUND`).
    pub(super) fn gem_scan_providers(
        &self,
        side: Team,
        at: Vec2,
    ) -> impl Iterator<Item = SlotId> + '_ {
        let bound = rules::units(rules::WARD_TRUE_SIGHT_BOUND);
        self.item_wave_c
            .gem_scans
            .iter()
            .filter_map(move |(viewer, owner)| {
                (viewer.side == side
                    && viewer.until > self.tick
                    && at.within(viewer.at, viewer.true_sight_radius + bound)
                    && self.fow_viewers.contains(viewer))
                .then_some(*owner)
            })
    }

    fn apply_smoke(
        &mut self,
        user: Entity,
        item: ItemId,
        ally: Entity,
        (move_pct, break_radius): (i32, i32),
        ticks: u32,
    ) {
        let kind = ModifierKind::SmokeOfDeceit {
            move_pct,
            break_radius,
        };
        self.put_item_modifier(user, item, ally, kind, ticks);
        self.ensure_stats(ally);
    }

    fn can_receive_smoke(&self, unit: Entity, team: Team) -> bool {
        self.team.get(unit) == Some(&team)
            && self.alive(unit)
            && (self.is_hero(unit)
                || (self.owner.contains(unit)
                    && self
                        .kind
                        .get(unit)
                        .is_some_and(|&kind| bota_core::kind_def(kind).creep)))
    }

    pub(crate) fn use_smoke(
        &mut self,
        user: Entity,
        item: ItemId,
        radius: i32,
        break_radius: i32,
        move_pct: i32,
        ticks: u32,
    ) -> bool {
        let Some((at, team)) = self.item_origin(user) else {
            return false;
        };
        let reach = self.widened_of(user, radius);
        let break_range = rules::units(break_radius);
        let allies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.can_receive_smoke(e, team) && self.pos(e).is_some_and(|p| p.within(at, reach))
            })
            .collect();
        let mut affected = Vec::new();
        for ally in allies {
            if let Some(pos) = self.pos(ally)
                && !self.enemy_breaks_disguise(team, pos, break_range)
            {
                self.apply_smoke(user, item, ally, (move_pct, break_radius), ticks);
                affected.push(ally);
            }
        }
        if !affected.is_empty() {
            let spread_radius = item_def(item)
                .map(|d| d.value_int("secondary_application_radius"))
                .filter(|&r| r > 0)
                .unwrap_or(300);
            push_bounded(
                &mut self.item_wave_c.smoke_spreads,
                MAX_SMOKE_SPREADS,
                SmokeSpread {
                    team,
                    source: user,
                    item,
                    radius: spread_radius,
                    break_radius,
                    move_pct,
                    affected,
                },
            );
        }
        true
    }

    /// Drops any `drops_on_death` item (Gem of True Sight) carried by a real hero upon death.
    pub(crate) fn on_death_drop_gem(&mut self, entity: Entity) {
        if !self.drops_owned_items(entity) {
            return;
        }
        debug_assert!(
            self.inventory_role.get(entity).is_none() || self.inventory.contains(entity),
            "a body whose bag drops on death still holds it when it falls"
        );
        let Some(spot) = self.pos(entity) else {
            return;
        };
        let mut dropped = Vec::new();
        if let Some(bag) = self.inventory.get_mut(entity) {
            for slot in bag.slots.iter_mut().take(rules::INVENTORY_SLOTS) {
                if let Some(stack) = *slot
                    && item_def(stack.id).is_some_and(|d| d.drops_on_death)
                {
                    *slot = None;
                    dropped.push(stack);
                }
            }
        }
        for stack in dropped {
            self.lay_loot_from(entity, stack, spot);
        }
    }

    /// Ordinary sight a Gem on the ground gives the side that dropped it, without True Sight
    /// (build 6997: a Gem Radiant bought and Dire dropped lights Dire's ground and detects none
    /// of four invisible probes). A Gem laid by no unit lights its buyer's side.
    pub(crate) fn dropped_gem_sight(
        &self,
        entity: Entity,
        at: Vec2,
    ) -> Option<(Team, Vec2, i32, bool)> {
        let crate::game::Loot(stack, dropper) = self.loot.get(entity)?;
        item_def(stack.id).filter(|d| d.passive_true_sight > 0)?;
        let side = dropper.or_else(|| {
            let buyer = self.seats.iter().find(|s| s.slot == stack.owner)?;
            Some(buyer.team)
        })?;
        Some((side, at, DROPPED_GEM_VISION_RADIUS, false))
    }

    /// Whether the carrier's proc family is still waiting, even if it moved to another slot.
    pub fn item_attack_proc_waiting(&self, carrier: Entity, group: ItemId) -> bool {
        self.item_wave_c
            .attack_proc_waits
            .iter()
            .any(|&(unit, key, until)| unit == carrier && key == group && until > self.tick)
    }

    /// Records a per-body wait for a verified proc family.
    pub fn start_item_attack_proc_wait(&mut self, carrier: Entity, group: ItemId, ticks: u32) {
        if !matches!(group, ItemId::MAELSTROM | ItemId::SKULL_BASHER)
            || !self.entities.contains(carrier)
        {
            return;
        }
        let until = self.tick.saturating_add(ticks);
        let waits = &mut self.item_wave_c.attack_proc_waits;
        if let Some((_, _, old)) = waits
            .iter_mut()
            .find(|(unit, key, _)| *unit == carrier && *key == group)
        {
            *old = (*old).max(until);
        } else if until > self.tick {
            waits.push((carrier, group, until));
        }
    }

    pub(crate) fn tick_item_wave_c(&mut self) {
        debug_assert!(
            !self.item_wave_c.reflecting,
            "reflecting re-entrancy guard must be false at tick boundary"
        );
        self.item_wave_c
            .attack_proc_waits
            .retain(|&(carrier, _, until)| until > self.tick && self.entities.contains(carrier));
        // 1. Tick passive cooldowns.
        self.item_wave_c.echo_cooldowns.retain_mut(|(_, cd)| {
            *cd = cd.saturating_sub(1);
            *cd > 0
        });
        self.item_wave_c
            .spell_proc_cooldowns
            .retain_mut(|(_, enemy, ally)| {
                *enemy = enemy.saturating_sub(1);
                *ally = ally.saturating_sub(1);
                *enemy > 0 || *ally > 0
            });

        if !self.item_wave_c.gem_scans.is_empty() {
            self.prune_gem_scans();
        }
        self.tick_dust_zones();
        self.tick_item_wave_c_damage();
    }

    fn tick_item_wave_c_damage(&mut self) {
        let entities = self.take_entity_snapshot();
        let mut dot_hits = Vec::new();

        for &entity in &entities {
            if !self.alive(entity) {
                continue;
            }
            let Some(mods) = self.modifiers.get_mut_untracked(entity) else {
                continue;
            };
            let mut stats_changed = false;
            for m in &mut mods.0 {
                let hit = |dmg, amp| (m.source, m.inflictor, entity, dmg, amp);
                match &mut m.kind {
                    ModifierKind::ItemInvis { fade_left, .. } if *fade_left > 0 => {
                        *fade_left = fade_left.saturating_sub(1);
                        stats_changed |= *fade_left == 0;
                    }
                    ModifierKind::OverwhelmingBlink {
                        total_dot,
                        ticks_total,
                        ticks_done,
                        damage_amp_bp,
                        ..
                    } => {
                        *ticks_done = ticks_done.saturating_add(1);
                        let damage = overwhelming_blink_beat(*total_dot, *ticks_total, *ticks_done);
                        if damage > 0 {
                            dot_hits.push(hit(damage, *damage_amp_bp));
                        }
                    }
                    _ => {}
                }
            }
            if stats_changed {
                self.modifiers.mark_changed(entity);
            }
        }
        self.recycle_entity_snapshot(entities);

        for (source, inflictor, target, dmg, amp_bp) in dot_hits {
            if let (Some(Inflictor::Item(item)), Some(caster)) = (inflictor, source) {
                self.push_item_magic_hit(caster, item, target, dmg, amp_bp);
            }
        }
    }

    fn tick_dust_zones(&mut self) {
        let zones = std::mem::take(&mut self.item_wave_c.dust_zones);
        let mut kept = Vec::with_capacity(zones.len());
        for mut z in zones {
            z.ticks_left = z.ticks_left.saturating_sub(1);
            if z.ticks_left == 0 {
                continue;
            }
            let reach = rules::units(z.radius);
            let victims: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&e| {
                    self.team.get(e).is_some_and(|&t| t != z.team)
                        && self.living_unit(e)
                        && self.pos(e).is_some_and(|p| p.within(z.at, reach))
                })
                .collect();
            for foe in victims {
                self.dust_reveal(z, foe);
            }
            kept.push(z);
        }
        self.item_wave_c.dust_zones = kept;
    }

    /// Breaks and spreads Smoke of Deceit after movement.
    pub(crate) fn tick_smoke_disguise(&mut self) {
        let mut scratch = std::mem::take(&mut self.smoke_scratch);
        scratch.disguised.clear();
        scratch
            .disguised
            .extend(self.modifiers.iter().filter_map(|(entity, mods)| {
                let radius = mods.active().find_map(|held| match held.kind {
                    ModifierKind::SmokeOfDeceit { break_radius, .. } => Some(break_radius),
                    _ => None,
                })?;
                self.alive(entity).then_some((entity, radius))
            }));
        if self.backwards {
            scratch.disguised.reverse();
        }
        if !scratch.disguised.is_empty() || !self.item_wave_c.smoke_spreads.is_empty() {
            scratch.breakers.clear();
            scratch
                .breakers
                .extend(self.entities.iter().filter(|&entity| {
                    self.is_real_hero(entity)
                        || matches!(
                            self.kind.get(entity),
                            Some(UnitKind::Tower | UnitKind::Fountain)
                        )
                }));
            self.break_smoke(&scratch);
            if !self.item_wave_c.smoke_spreads.is_empty() {
                self.tick_smoke_spreads(&mut scratch);
            }
        }
        self.smoke_scratch = scratch;
    }

    fn break_smoke(&mut self, scratch: &SmokeScratch) {
        for &(entity, radius) in &scratch.disguised {
            let (Some(&team), Some(at)) = (self.team.get(entity), self.pos(entity)) else {
                continue;
            };
            let range = rules::units(radius);
            if scratch
                .breakers
                .iter()
                .any(|&enemy| self.breaks_disguise(enemy, team, at, range))
            {
                self.remove_modifiers_where(entity, crate::game::RemovalReason::Consumed, is_smoke);
                self.ensure_stats(entity);
            }
        }
    }

    fn tick_smoke_spreads(&mut self, scratch: &mut SmokeScratch) {
        scratch.recipients.clear();
        scratch
            .recipients
            .extend(self.entities.iter().filter(|&unit| {
                self.team
                    .get(unit)
                    .is_some_and(|&team| self.can_receive_smoke(unit, team))
            }));
        // Newcomers are appended to the spread's hashed roster in tick order.
        if self.backwards {
            scratch.recipients.reverse();
        }
        let mut spreads = std::mem::take(&mut self.item_wave_c.smoke_spreads);
        spreads.retain_mut(|spread| self.advance_smoke_spread(spread, scratch));
        self.item_wave_c.smoke_spreads = spreads;
    }

    fn advance_smoke_spread(
        &mut self,
        spread: &mut SmokeSpread,
        scratch: &mut SmokeScratch,
    ) -> bool {
        // A smoke spreads from its caster alone, for as long as the caster is still disguised.
        let caster = spread.source;
        let (Some(at), Some(ticks)) = (
            self.pos(caster).filter(|_| self.alive(caster)),
            self.smoke_ticks_left(caster),
        ) else {
            return false;
        };
        self.spread_smoke(spread, scratch, at, ticks);
        true
    }

    /// Ticks left of the Smoke of Deceit a unit wears, if it wears one.
    fn smoke_ticks_left(&self, unit: Entity) -> Option<u32> {
        self.modifiers
            .get(unit)?
            .active()
            .find(|held| is_smoke(held))?
            .ticks_left
            .filter(|&left| left > 0)
    }

    fn spread_smoke(
        &mut self,
        spread: &mut SmokeSpread,
        scratch: &mut SmokeScratch,
        caster_at: Vec2,
        ticks: u32,
    ) {
        let reach = rules::units(spread.radius);
        let break_range = rules::units(spread.break_radius);
        scratch.newcomers.clear();
        scratch
            .newcomers
            .extend(scratch.recipients.iter().copied().filter(|&unit| {
                self.team.get(unit) == Some(&spread.team)
                    && !spread.affected.contains(&unit)
                    && !self.is_smoked(unit)
                    && self.pos(unit).is_some_and(|pos| {
                        pos.within(caster_at, reach)
                            && !scratch.breakers.iter().any(|&enemy| {
                                self.breaks_disguise(enemy, spread.team, pos, break_range)
                            })
                    })
            }));
        for &ally in &scratch.newcomers {
            self.apply_smoke(
                spread.source,
                spread.item,
                ally,
                (spread.move_pct, spread.break_radius),
                ticks,
            );
            spread.affected.push(ally);
        }
    }

    fn is_smoked(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|mods| mods.active().any(is_smoke))
    }

    pub(crate) fn facing_of(&self, entity: Entity) -> bota_proto::Angle {
        self.transform
            .get(entity)
            .map_or(bota_proto::Angle { brads: 0 }, |t| t.facing)
    }
}
