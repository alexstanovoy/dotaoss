//! Item Wave C mechanics (Primitives P4..P9: Blink upgrades, Force Push/Pull,
//! Cyclone, Spell Shield/Reflect, Invisibility, Dust/Gem/Smoke, plus Echo Sabre
//! and Phylactery/Caduceus passives).

use bota_core::{BlinkLand, ForceKind, InvisSpec, ModifierKind, SpellShieldSpec, item_def, rules};
use bota_proto::{DamageKind, EffectId, Fixed, Inflictor, ItemId, Target, Team, Vec2};

use crate::engine::{Fnv, StateHash};
use crate::game::systems::applied::cooldown_after;
use crate::game::{Dispel, DispelPower, Entity, Modifier, Push, PushPhase, World, wire_id};

/// Tree-felling radius along a forced-movement path (Force Staff, Hurricane Pike, Harpoon).
const FORCE_TREE_RADIUS: i32 = 100;
/// Secondary fade delay ticks for Glimmer Cape after breaking invisibility (0.5s).
const GLIMMER_SECONDARY_FADE_TICKS: u16 = 15;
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

/// An active Smoke of Deceit secondary-application window (2.0s after cast).
/// Smoked allies spread Smoke within `radius` (300u) to unsmoked allies once per cast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmokeSpread {
    pub team: Team,
    pub source: Entity,
    pub item: ItemId,
    pub radius: i32,
    pub break_radius: i32,
    pub move_pct: i32,
    pub smoke_ticks_left: u32,
    pub spread_ticks_left: u32,
    pub affected: Vec<Entity>,
}

/// World-level state for Item Wave C mechanics.
/// Empty by default, contributing zero bytes to the world fingerprint when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemWaveCState {
    pub dust_zones: Vec<DustZone>,
    pub smoke_spreads: Vec<SmokeSpread>,
    /// Per-entity passive Echo Strike (Echo Sabre / Harpoon) remaining cooldown ticks.
    pub echo_cooldowns: Vec<(Entity, u32)>,
    /// Per-entity passive Phylactery / Caduceus cooldowns: `(entity, enemy_cd, ally_cd)`.
    pub spell_proc_cooldowns: Vec<(Entity, u32, u32)>,
    /// Re-entrancy guard preventing Lotus Orb infinite reflection loops.
    pub reflecting: bool,
    /// True only while an Echo Shell or Counterspell ability copy runs.
    pub echo_cast: bool,
    /// Scoped reflected debuff duration amplification (%) active during `reflecting`.
    pub reflect_debuff_amp_pct: i16,
}

impl StateHash for ItemWaveCState {
    fn state_hash(&self, fnv: &mut Fnv) {
        // `reflecting` is a synchronous call-stack re-entrancy guard, always false at
        // tick/hash boundaries, so it is never serialized into persistent state hash.
        debug_assert!(
            !self.reflecting && !self.echo_cast && self.reflect_debuff_amp_pct == 0,
            "reflecting re-entrancy guard must be false at state_hash boundary"
        );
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
            fnv.u32(s.smoke_ticks_left);
            fnv.u32(s.spread_ticks_left);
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
                smoke_ticks_left: 1500,
                spread_ticks_left: 60,
                affected: vec![crate::engine::Specimen::high()],
            }],
            echo_cooldowns: vec![(crate::engine::Specimen::high(), 150)],
            spell_proc_cooldowns: vec![(crate::engine::Specimen::high(), 240, 120)],
            reflecting: false,
            echo_cast: false,
            reflect_debuff_amp_pct: 0,
        }
    }
}

impl World {
    // -----------------------------------------------------------------------
    // P4: Upgraded Blink post-land hooks
    // -----------------------------------------------------------------------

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
                self.put_modifier(
                    user,
                    Modifier::new(
                        ModifierKind::SwiftBlink {
                            move_pct,
                            bonus_agi,
                        },
                        Some(user),
                        Some(Inflictor::Item(item)),
                        Some(ticks),
                    ),
                );
                self.refresh_stats_of(user);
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
                let Some(at) = self.pos(user) else {
                    return true;
                };
                let str_val = self
                    .stats
                    .get(user)
                    .map_or(0, |s| s.attributes.strength.to_int().max(0));
                let instant = damage_base + str_val * pct_instant / 100;
                let total_dot = str_val * pct_dot / 100;
                let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
                let reach = rules::units(bota_core::widened(radius, self.aoe_bonus_of(user)));
                let foes = self.foes_within(user, at, reach);
                for foe in foes {
                    if self
                        .stats
                        .get(foe)
                        .is_none_or(|s| s.invulnerable || s.spell_immune)
                    {
                        continue;
                    }
                    self.push_item_spell_hit(user, item, foe, instant, DamageKind::Magical, amp_bp);
                    let kind = ModifierKind::OverwhelmingBlink {
                        move_slow,
                        attack_slow,
                        total_dot,
                        ticks_total: ticks as u16,
                        ticks_done: 0,
                        damage_amp_bp: amp_bp,
                    };
                    self.put_modifier(
                        foe,
                        Modifier::new(kind, Some(user), Some(Inflictor::Item(item)), Some(ticks)),
                    );
                    self.refresh_stats_of(foe);
                }
            }
        }
        true
    }

    // -----------------------------------------------------------------------
    // P5: Force Staff, Hurricane Pike, Harpoon, Caduceus (+ Echo / Phylactery)
    // -----------------------------------------------------------------------

    pub(crate) fn use_force_push(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        kind: ForceKind,
        reach: i32,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.living_unit(u)) else {
            return false;
        };
        let (Some(user_side), Some(on_side)) =
            (self.team.get(user).copied(), self.team.get(on).copied())
        else {
            return false;
        };
        let enemy = on_side != user_side;
        if self.stats.get(on).is_none_or(|s| s.invulnerable) {
            return false;
        }
        if enemy
            && ((!self.item_wave_c.reflecting && !self.can_see_of(user, on))
                || self.stats.get(on).is_some_and(|s| s.spell_immune))
        {
            return false;
        }
        let effective_reach = match kind {
            ForceKind::Force { enemy_range, .. } | ForceKind::Pike { enemy_range, .. } if enemy => {
                self.reach_of(user, enemy_range)
            }
            ForceKind::Harpoon { .. } => {
                if !enemy {
                    return false;
                }
                reach
            }
            _ => reach,
        };
        if !self.item_wave_c.reflecting
            && !self.within_reach(user, on, rules::units(effective_reach))
        {
            return false;
        }
        if enemy && self.check_item_spell_shield(user, on, item) {
            return true;
        }

        match kind {
            ForceKind::Force {
                push_length,
                push_ticks,
                ..
            } => {
                let accepted = self.apply_force_staff_push(user, item, on, push_length, push_ticks);
                // Dota 7.42: Caduceus active Force Push immediately applies enemy 175 magic damage
                // + 2.0s slow OR self/ally 200 heal + 2.0s haste without touching the 8.0s passive
                // spell_proc_cooldowns.
                if accepted
                    && item == ItemId::CADUCEUS
                    && let Some(spec) = item_def(item).and_then(|d| d.spell_cast_proc)
                {
                    if enemy {
                        if !self
                            .stats
                            .get(on)
                            .is_some_and(|s| s.invulnerable || s.spell_immune)
                        {
                            let amp_bp =
                                self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
                            self.push_item_spell_hit(
                                user,
                                item,
                                on,
                                spec.enemy_damage,
                                DamageKind::Magical,
                                amp_bp,
                            );
                            if spec.enemy_slow_pct > 0 && spec.enemy_slow_ticks > 0 {
                                let kind = ModifierKind::CaduceusSlow {
                                    effect: spec.enemy_effect,
                                    slow_pct: spec.enemy_slow_pct,
                                };
                                self.put_modifier(
                                    on,
                                    Modifier::new(
                                        kind,
                                        Some(user),
                                        Some(Inflictor::Item(item)),
                                        Some(spec.enemy_slow_ticks),
                                    ),
                                );
                                self.refresh_stats_of(on);
                            }
                        }
                    } else {
                        if spec.ally_heal > 0 {
                            self.mend(user, on, spec.ally_heal);
                        }
                        if spec.ally_haste_pct > 0 && spec.ally_haste_ticks > 0 {
                            self.put_modifier(
                                on,
                                Modifier::new(
                                    ModifierKind::CaduceusHaste {
                                        move_pct: spec.ally_haste_pct,
                                    },
                                    Some(user),
                                    Some(Inflictor::Item(item)),
                                    Some(spec.ally_haste_ticks),
                                ),
                            );
                            self.refresh_stats_of(on);
                        }
                    }
                }
                accepted
            }
            ForceKind::Pike {
                push_length,
                enemy_length,
                push_ticks,
                enemy_push_ticks,
                max_attacks,
                bonus_attack_speed,
                buff_ticks,
                ..
            } => {
                if !enemy {
                    return self.start_linear_push(user, item, on, None, push_length, push_ticks);
                }
                let (Some(u_pos), Some(t_pos)) = (self.pos(user), self.pos(on)) else {
                    return false;
                };
                let dir_to_enemy =
                    super::cast_helpers::unit_dir_or_facing(u_pos, t_pos, self.facing_of(user));
                let dir_to_user = Vec2 {
                    x: -dir_to_enemy.x,
                    y: -dir_to_enemy.y,
                };
                let _ = self.start_linear_push(
                    user,
                    item,
                    on,
                    Some(dir_to_enemy),
                    enemy_length,
                    enemy_push_ticks,
                );
                let _ = self.start_linear_push(
                    user,
                    item,
                    user,
                    Some(dir_to_user),
                    enemy_length,
                    enemy_push_ticks,
                );
                self.put_modifier(
                    user,
                    Modifier::new(
                        ModifierKind::HurricanePikeRange {
                            target: wire_id(on),
                            attacks_left: max_attacks,
                            bonus_as: bonus_attack_speed,
                        },
                        Some(user),
                        Some(Inflictor::Item(item)),
                        Some(buff_ticks),
                    ),
                );
                self.refresh_stats_of(user);
                true
            }
            ForceKind::Harpoon {
                pull_ticks,
                pull_distance_pct,
                min_distance,
                max_distance,
            } => {
                let (Some(u_pos), Some(t_pos)) = (self.pos(user), self.pos(on)) else {
                    return false;
                };
                let dist_units =
                    bota_core::isqrt64(u_pos.distance_squared(t_pos)) / i64::from(Fixed::ONE.raw);
                let gap = (dist_units as i32 - min_distance).clamp(0, max_distance);
                let each = (gap * pull_distance_pct / 100).max(0);
                if each == 0 {
                    return true;
                }
                let dir_to_enemy =
                    super::cast_helpers::unit_dir_or_facing(u_pos, t_pos, self.facing_of(user));
                let dir_to_user = Vec2 {
                    x: -dir_to_enemy.x,
                    y: -dir_to_enemy.y,
                };
                let _ =
                    self.start_linear_push(user, item, user, Some(dir_to_enemy), each, pull_ticks);
                let _ = self.start_linear_push(user, item, on, Some(dir_to_user), each, pull_ticks);
                true
            }
        }
    }

    /// Applies Force Staff / Caduceus push; a forced-move-immune Tormentor still accepts the cast
    /// (spending mana and starting cooldown) with zero displacement.
    fn apply_force_staff_push(
        &mut self,
        user: Entity,
        item: ItemId,
        on: Entity,
        push_length: i32,
        push_ticks: u32,
    ) -> bool {
        if self.start_linear_push(user, item, on, None, push_length, push_ticks) {
            return true;
        }
        self.kind.get(on) == Some(&bota_proto::UnitKind::Tormentor)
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

    pub(super) fn start_linear_displacement(
        &mut self,
        source: Entity,
        inflictor: Inflictor,
        on: Entity,
        dir: Option<Vec2>,
        distance: i32,
        duration: u32,
    ) -> bool {
        if self.push.contains(on)
            || self.held_by_hook(on)
            || self.stats.get(on).is_some_and(|s| s.forced_move_immune)
        {
            return false;
        }
        let enemy_push = self.team.get(source) != self.team.get(on);
        let distance = if enemy_push {
            let kb_resist = self.stats.get(on).map_or(0, |s| s.knockback_resist_bp);
            (i64::from(distance) * i64::from((rules::NOMINAL_BP - kb_resist).max(0))
                / i64::from(rules::NOMINAL_BP)) as i32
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
        self.push.insert(
            on,
            Push {
                source,
                inflictor,
                team,
                aim,
                speed: Fixed::ZERO,
                clear: tf.pos,
                effect: None,
                stuns: true,
                phase: PushPhase::Arc {
                    from: tf.pos,
                    started: self.tick,
                    duration: duration.max(1),
                    height: 0,
                    tree_radius: if matches!(inflictor, Inflictor::Item(_)) {
                        FORCE_TREE_RADIUS
                    } else {
                        0
                    },
                    landing: None,
                },
            },
        );
        self.forget_walk(on);
        true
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
            self.refresh_stats_of(attacker);
        }
    }

    /// Passive Echo Strike (Echo Sabre / Harpoon): on a melee real hero's attack,
    /// applies the slow and returns `true` if a bonus immediate strike should land.
    pub(crate) fn trigger_echo_strike(&mut self, attacker: Entity, target: Entity) -> bool {
        if !self.is_real_hero(attacker)
            || self
                .stats
                .get(attacker)
                .is_none_or(|s| s.projectile_speed.is_some())
            || !self.living_unit(target)
        {
            return false;
        }
        if self
            .item_wave_c
            .echo_cooldowns
            .iter()
            .any(|&(e, cd)| e == attacker && cd > 0)
        {
            return false;
        }
        let found = self.inventory.get(attacker).and_then(|bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .flatten()
                .filter(|s| s.mute == 0)
                .find_map(|s| {
                    let def = item_def(s.id)?;
                    if def.aim.is_none() && s.cooldown > 0 {
                        return None;
                    }
                    def.echo_strike.map(|e| (s.id, e))
                })
        });
        let Some((item, spec)) = found else {
            return false;
        };
        let rate = self
            .stats
            .get(attacker)
            .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);
        let cd = if self.wtf {
            0
        } else {
            cooldown_after(spec.cooldown_ticks, rate)
        };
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
        // Mirror passive double-strike cooldown onto passive-only items (Echo Sabre) for UI/state parity.
        if cd > 0
            && let Some(bag) = self.inventory.get_mut(attacker)
        {
            for stack in bag.every_stack_mut() {
                if let Some(def) = item_def(stack.id)
                    && def.echo_strike.is_some()
                    && def.aim.is_none()
                {
                    stack.cooldown = stack.cooldown.max(cd);
                }
            }
        }
        if self.stats.get(target).is_some_and(|s| !s.spell_immune) {
            let kind = ModifierKind::EchoSabreSlow {
                slow_pct: spec.slow_pct,
                attack_slow: spec.attack_slow,
            };
            self.put_modifier(
                target,
                Modifier::new(
                    kind,
                    Some(attacker),
                    Some(Inflictor::Item(item)),
                    Some(spec.slow_ticks),
                ),
            );
            self.refresh_stats_of(target);
        }
        true
    }

    /// Passive Phylactery / Caduceus proc when a unit-targeted ability is cast on `target`.
    pub(crate) fn trigger_spell_cast_proc(
        &mut self,
        caster: Entity,
        ability: bota_proto::AbilityId,
        target: Target,
    ) {
        if self.item_wave_c.reflecting || !self.is_real_hero(caster) {
            return;
        }
        if !bota_core::ability_def(ability).is_some_and(|def| def.procs_magic_stick && !def.toggle)
        {
            return;
        }
        let Target::Unit(id) = target else {
            return;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.living_unit(u)) else {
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
        let (Some(caster_side), Some(on_side)) =
            (self.team.get(caster).copied(), self.team.get(on).copied())
        else {
            return;
        };
        let enemy = on_side != caster_side;
        // Prefer Caduceus (higher enemy_damage / ally_heal) over Phylactery if both carried.
        let best = self.inventory.get(caster).and_then(|bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .flatten()
                .filter(|s| s.mute == 0)
                .filter_map(|s| {
                    let def = item_def(s.id)?;
                    if def.aim.is_none() && s.cooldown > 0 {
                        return None;
                    }
                    def.spell_cast_proc.map(|p| (s.id, p))
                })
                .max_by_key(|(_, p)| p.enemy_damage + p.ally_heal)
        });
        let Some((item, spec)) = best else {
            return;
        };
        let (enemy_cd, ally_cd) = self
            .item_wave_c
            .spell_proc_cooldowns
            .iter()
            .find(|&&(e, _, _)| e == caster)
            .map_or((0, 0), |&(_, e, a)| (e, a));
        let rate = self
            .stats
            .get(caster)
            .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);

        if enemy {
            if enemy_cd > 0
                || spec.enemy_damage <= 0
                || self
                    .stats
                    .get(on)
                    .is_none_or(|s| s.invulnerable || s.spell_immune)
            {
                return;
            }
            let new_cd = if self.wtf {
                0
            } else {
                cooldown_after(spec.enemy_cooldown, rate)
            };
            self.set_spell_proc_cd(caster, new_cd, ally_cd);
            // Mirror shared enemy proc cooldown onto passive-only items (Phylactery).
            if new_cd > 0
                && let Some(bag) = self.inventory.get_mut(caster)
            {
                for stack in bag.every_stack_mut() {
                    if let Some(def) = item_def(stack.id)
                        && def.spell_cast_proc.is_some()
                        && def.aim.is_none()
                    {
                        stack.cooldown = stack.cooldown.max(new_cd);
                    }
                }
            }
            let amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
            self.push_item_spell_hit(
                caster,
                item,
                on,
                spec.enemy_damage,
                DamageKind::Magical,
                amp_bp,
            );
            if spec.enemy_slow_pct > 0 && spec.enemy_slow_ticks > 0 {
                let kind = ModifierKind::CaduceusSlow {
                    effect: spec.enemy_effect,
                    slow_pct: spec.enemy_slow_pct,
                };
                self.put_modifier(
                    on,
                    Modifier::new(
                        kind,
                        Some(caster),
                        Some(Inflictor::Item(item)),
                        Some(spec.enemy_slow_ticks),
                    ),
                );
                self.refresh_stats_of(on);
            }
        } else {
            if ally_cd > 0 || spec.ally_heal <= 0 {
                return;
            }
            let new_cd = if self.wtf {
                0
            } else {
                cooldown_after(spec.ally_cooldown, rate)
            };
            self.set_spell_proc_cd(caster, enemy_cd, new_cd);
            self.mend(caster, on, spec.ally_heal);
            if spec.ally_haste_pct > 0 && spec.ally_haste_ticks > 0 {
                self.put_modifier(
                    on,
                    Modifier::new(
                        ModifierKind::CaduceusHaste {
                            move_pct: spec.ally_haste_pct,
                        },
                        Some(caster),
                        Some(Inflictor::Item(item)),
                        Some(spec.ally_haste_ticks),
                    ),
                );
                self.refresh_stats_of(on);
            }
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

    // -----------------------------------------------------------------------
    // P6: Cyclone (Eul's Scepter & Wind Waker)
    // -----------------------------------------------------------------------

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
        let on = match target {
            Target::Unit(id) => match self.of_wire(id) {
                Some(u) => u,
                None => return false,
            },
            Target::None => user,
            Target::Pos(_) | Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };
        if !self.living_unit(on)
            || self
                .stats
                .get(on)
                .is_none_or(|s| s.out_of_world || s.invulnerable)
        {
            return false;
        }
        let (Some(user_side), Some(on_side)) =
            (self.team.get(user).copied(), self.team.get(on).copied())
        else {
            return false;
        };
        let enemy = on_side != user_side;
        if !enemy && on != user && !ally_castable {
            return false;
        }
        if enemy
            && ((!self.item_wave_c.reflecting && !self.can_see_of(user, on))
                || self.stats.get(on).is_some_and(|s| s.spell_immune))
        {
            return false;
        }
        if on != user
            && !self.item_wave_c.reflecting
            && !self.within_reach(user, on, rules::units(reach))
        {
            return false;
        }
        if enemy && self.check_item_spell_shield(user, on, item) {
            return true;
        }

        // Basic dispel: debuffs on self/ally, buffs on enemy.
        self.dispel(
            on,
            if enemy {
                Dispel::Buffs
            } else {
                Dispel::Debuffs
            },
            DispelPower::Basic,
        );
        self.cancel_action(on);
        self.disjoint(on);
        let effect = if ally_castable {
            EffectId::WIND_WAKER
        } else {
            EffectId::CYCLONE
        };
        let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::Cyclone {
                    effect,
                    drop_damage: if enemy { drop_damage } else { 0 },
                    movable_speed: if on == user { movable_speed } else { 0 },
                    damage_amp_bp: amp_bp,
                },
                Some(user),
                Some(Inflictor::Item(item)),
                Some(ticks),
            ),
        );
        self.refresh_stats_of(on);
        true
    }

    // -----------------------------------------------------------------------
    // P7: Spell Shield (Linken's Sphere & Lotus Orb)
    // -----------------------------------------------------------------------

    pub(crate) fn use_spell_shield(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: SpellShieldSpec,
        reach: i32,
    ) -> bool {
        let on = match target {
            Target::Unit(id) => match self.of_wire(id) {
                Some(u) => u,
                None => return false,
            },
            Target::None => user,
            Target::Pos(_) | Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };
        if !self.is_hero(on) || !self.alive(on) {
            return false;
        }
        if self.team.get(user) != self.team.get(on) {
            return false;
        }
        if on != user && !self.within_reach(user, on, rules::units(reach)) {
            return false;
        }
        match spec {
            SpellShieldSpec::Block { duration } => {
                // Linken's Sphere active only transfers to an allied hero, not self.
                if on == user {
                    return false;
                }
                self.put_modifier(
                    on,
                    Modifier::new(
                        ModifierKind::SpellBlock,
                        Some(user),
                        Some(Inflictor::Item(item)),
                        Some(duration),
                    ),
                );
                true
            }
            SpellShieldSpec::Reflect { duration } => {
                self.dispel(on, Dispel::Debuffs, DispelPower::Basic);
                self.put_modifier(
                    on,
                    Modifier::new(
                        ModifierKind::EchoShell,
                        Some(user),
                        Some(Inflictor::Item(item)),
                        Some(duration),
                    ),
                );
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
        if !self.is_real_hero(target) {
            return false;
        }
        let cooldown = self.item_cooldown(target, ItemId::LINKENS_SPHERE);
        let Some(bag) = self.inventory.get_mut(target) else {
            return false;
        };
        for stack in bag.slots.iter_mut().take(rules::INVENTORY_SLOTS).flatten() {
            if stack.id == ItemId::LINKENS_SPHERE && stack.mute == 0 && stack.cooldown == 0 {
                stack.cooldown = cooldown;
                return true;
            }
        }
        false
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
        let Some(from) = self.team.get(caster).copied() else {
            return false;
        };
        if !self.item_wave_c.reflecting
            && self.has_echo_shell(target)
            && let Some(def) = item_def(item)
        {
            self.item_wave_c.reflecting = true;
            let _ = self.use_effect(target, 0, (item, def), Target::Unit(wire_id(caster)));
            self.item_wave_c.reflecting = false;
        }
        self.absorb_linkens(target, from)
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
        if self.item_wave_c.reflecting {
            return;
        }
        let Target::Unit(id) = target else {
            return;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return;
        };
        if self.team.get(caster) == self.team.get(on) || !self.has_echo_shell(on) {
            return;
        }
        let back = Target::Unit(wire_id(caster));
        let counterspell = self.has_effect(on, EffectId::COUNTERSPELL);
        let bonus_debuff_amp = if counterspell {
            let cs_lvl = usize::from(
                self.carried_level(on, bota_proto::AbilityId::COUNTERSPELL)
                    .max(1)
                    - 1,
            );
            self.ab_int(
                on,
                bota_core::heroes::antimage::D_CS,
                "reflected_debuff_duration_pct",
                cs_lvl,
            ) as i16
        } else {
            0
        };
        let oracle_spell = matches!(
            ability_id,
            bota_proto::AbilityId::FORTUNES_END
                | bota_proto::AbilityId::FATES_EDICT
                | bota_proto::AbilityId::PURIFYING_FLAMES
        );
        let absorbed = oracle_spell
            && self
                .team
                .get(on)
                .copied()
                .is_some_and(|side| self.try_spell_block(caster, side));
        if !absorbed {
            self.item_wave_c.reflecting = true;
            self.item_wave_c.echo_cast = true;
            self.item_wave_c.reflect_debuff_amp_pct = bonus_debuff_amp;
            if ability_id == bota_proto::AbilityId::DARK_PORTRAIT {
                self.grimstroke.reflected_dark_portrait = self.has_scepter(caster);
                self.cast_reflected_hero_ability(on, ability_id, level, back);
                self.grimstroke.reflected_dark_portrait = false;
            } else if ability_id == bota_proto::AbilityId::SUNDER {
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
                self.cast_reflected_hero_ability(on, ability_id, level, back);
            }
        }
        self.item_wave_c.reflecting = false;
        self.item_wave_c.echo_cast = false;
        self.item_wave_c.reflect_debuff_amp_pct = 0;
        if counterspell {
            self.on_counterspell_reflect(on, caster);
        }
    }

    fn cast_reflected_hero_ability(
        &mut self,
        on: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        back: Target,
    ) {
        if let Some(hooks) = crate::game::ability_hooks(ability_id) {
            // Temporarily grant the reflected ability at `level` if `on` does not have it,
            // run the hook, and restore/remove the exact slot by `ability_id` so mutations
            // to `book.slots` during the reflected cast can never corrupt the ability book.
            let prev_level = self.abilities.get(on).and_then(|book| {
                book.slots
                    .iter()
                    .find(|s| s.id == ability_id)
                    .map(|s| s.level)
            });
            let mut added_temp = false;
            if let Some(book) = self.abilities.get_mut(on) {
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
    }

    // -----------------------------------------------------------------------
    // P8: Invisibility (Shadow Amulet, Glimmer Cape, Shadow Blade, Silver Edge)
    // -----------------------------------------------------------------------

    pub(crate) fn use_invisibility(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: InvisSpec,
        reach: i32,
    ) -> bool {
        let on = if spec.ally_castable {
            match target {
                Target::Unit(id) => match self.of_wire(id) {
                    Some(u) => u,
                    None => return false,
                },
                Target::None => user,
                Target::Pos(_) | Target::Vector { .. } | Target::VectorUnit { .. } => return false,
            }
        } else {
            user
        };
        if !self.living_unit(on) || self.team.get(user) != self.team.get(on) {
            return false;
        }
        if on != user && !self.within_reach(user, on, rules::units(reach)) {
            return false;
        }
        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::ItemInvis {
                    effect: spec.effect,
                    fade_left: spec.fade_ticks as u16,
                    move_pct: spec.move_pct,
                    backstab_damage: spec.backstab_damage,
                    break_ticks: spec.break_ticks as u16,
                    magic_barrier_left: spec.magic_barrier,
                    phased: spec.phased,
                },
                Some(user),
                Some(Inflictor::Item(item)),
                Some(spec.duration),
            ),
        );
        self.refresh_stats_of(on);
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
                    *fade_left = GLIMMER_SECONDARY_FADE_TICKS;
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
            self.refresh_stats_of(unit);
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
            self.refresh_stats_of(target);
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
                            *fade_left = GLIMMER_SECONDARY_FADE_TICKS;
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
            self.refresh_stats_of(attacker);
        }
        result
    }

    // -----------------------------------------------------------------------
    // P9: Dust of Appearance, Gem of True Sight, Smoke of Deceit
    // -----------------------------------------------------------------------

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
        let (Some(at), Some(team)) = (self.pos(user), self.team.get(user).copied()) else {
            return false;
        };
        let zone = DustZone {
            team,
            source: user,
            item,
            at,
            radius: bota_core::widened(radius, self.aoe_bonus_of(user)),
            slow_pct,
            damage,
            linger,
            ticks_left: duration,
        };
        for foe in self.foes_within(user, at, rules::units(zone.radius)) {
            self.dust_reveal(zone, foe);
        }
        if self.item_wave_c.dust_zones.len() >= MAX_DUST_ZONES {
            self.item_wave_c.dust_zones.remove(0);
        }
        self.item_wave_c.dust_zones.push(zone);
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
            let amp = self.outgoing_spell_amp_bp(Some(zone.source), DamageKind::Magical);
            self.push_item_spell_hit(
                zone.source,
                zone.item,
                foe,
                zone.damage,
                DamageKind::Magical,
                amp,
            );
        }
        self.put_modifier(
            foe,
            Modifier::new(
                ModifierKind::DustRevealed {
                    slow_pct: zone.slow_pct,
                },
                Some(zone.source),
                Some(Inflictor::Item(zone.item)),
                Some(zone.linger),
            ),
        );
        self.refresh_stats_of(foe);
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
        let (Some(from), Some(team)) = (self.pos(user), self.team.get(user).copied()) else {
            return false;
        };
        if !from.within(at, rules::units(reach)) {
            return false;
        }
        let radius = bota_core::widened(active_radius, self.aoe_bonus_of(user));
        self.add_fow_viewer_with_truesight(team, at, radius, rules::units(radius), duration);
        true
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
        let (Some(at), Some(team)) = (self.pos(user), self.team.get(user).copied()) else {
            return false;
        };
        let reach = rules::units(bota_core::widened(radius, self.aoe_bonus_of(user)));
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
                self.put_modifier(
                    ally,
                    Modifier::new(
                        ModifierKind::SmokeOfDeceit {
                            move_pct,
                            break_radius,
                        },
                        Some(user),
                        Some(Inflictor::Item(item)),
                        Some(ticks),
                    ),
                );
                self.refresh_stats_of(ally);
                affected.push(ally);
            }
        }
        if !affected.is_empty() {
            let spread_radius = item_def(item)
                .map(|d| d.value_int("secondary_application_radius"))
                .filter(|&r| r > 0)
                .unwrap_or(300);
            let spread_secs = item_def(item)
                .map(|d| d.value_int("second_cast_cooldown"))
                .filter(|&s| s > 0)
                .unwrap_or(2) as u32;
            let spread_ticks = spread_secs * rules::TICKS_PER_SECOND;
            if self.item_wave_c.smoke_spreads.len() >= MAX_SMOKE_SPREADS {
                self.item_wave_c.smoke_spreads.remove(0);
            }
            self.item_wave_c.smoke_spreads.push(SmokeSpread {
                team,
                source: user,
                item,
                radius: spread_radius,
                break_radius,
                move_pct,
                smoke_ticks_left: ticks,
                spread_ticks_left: spread_ticks,
                affected,
            });
        }
        true
    }

    /// Drops any `drops_on_death` item (Gem of True Sight) carried by a real hero upon death.
    pub(crate) fn on_death_drop_gem(&mut self, entity: Entity) {
        if !self.is_real_hero(entity) {
            return;
        }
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
            self.lay_loot(stack, spot);
        }
    }

    /// Extra vision/True Sight entries from dropped Gems on the ground.
    /// Returns `(team, at, vision_radius, true_sight_radius, flying)`.
    pub(crate) fn item_wave_c_sights(&self) -> Vec<(Team, Vec2, i32, i32, bool)> {
        let mut out = Vec::new();
        for entity in self.entities.iter() {
            let Some(loot) = self.loot.get(entity) else {
                continue;
            };
            let Some(def) = item_def(loot.0.id).filter(|d| d.passive_true_sight > 0) else {
                continue;
            };
            let Some(at) = self.pos(entity) else {
                continue;
            };
            let owner_team = self
                .seats
                .iter()
                .find(|s| s.slot == loot.0.owner)
                .map(|s| s.team);
            if let Some(team) = owner_team {
                out.push((
                    team,
                    at,
                    DROPPED_GEM_VISION_RADIUS,
                    def.passive_true_sight,
                    false,
                ));
            }
        }
        out
    }

    // -----------------------------------------------------------------------
    // Per-tick upkeep for Wave C modifiers, zones, and cooldowns
    // -----------------------------------------------------------------------

    pub(crate) fn tick_item_wave_c(&mut self) {
        debug_assert!(
            !self.item_wave_c.reflecting,
            "reflecting re-entrancy guard must be false at tick boundary"
        );
        // 1. Tick passive cooldowns.
        for (_, cd) in &mut self.item_wave_c.echo_cooldowns {
            *cd = cd.saturating_sub(1);
        }
        self.item_wave_c.echo_cooldowns.retain(|&(_, cd)| cd > 0);
        for (_, enemy_cd, ally_cd) in &mut self.item_wave_c.spell_proc_cooldowns {
            *enemy_cd = enemy_cd.saturating_sub(1);
            *ally_cd = ally_cd.saturating_sub(1);
        }
        self.item_wave_c
            .spell_proc_cooldowns
            .retain(|&(_, e, a)| e > 0 || a > 0);

        self.tick_dust_zones();
        self.tick_item_wave_c_damage();
    }

    fn tick_item_wave_c_damage(&mut self) {
        let entities = self.take_entity_snapshot();
        let mut dot_hits = Vec::new();
        let mut drop_hits = Vec::new();

        for &entity in &entities {
            if !self.alive(entity) {
                continue;
            }
            if let Some(mods) = self.modifiers.get_mut(entity) {
                for m in &mut mods.0 {
                    match &mut m.kind {
                        ModifierKind::ItemInvis { fade_left, .. } if *fade_left > 0 => {
                            *fade_left = fade_left.saturating_sub(1);
                        }
                        ModifierKind::OverwhelmingBlink {
                            total_dot,
                            ticks_total,
                            ticks_done,
                            damage_amp_bp,
                            ..
                        } => {
                            *ticks_done = ticks_done.saturating_add(1);
                            let beat = OVERWHELMING_DOT_BEAT_TICKS.max(1);
                            let total_beats = (*ticks_total).max(1) / beat;
                            if total_beats > 0 && *ticks_done % beat == 0 {
                                let beat_idx = *ticks_done / beat;
                                let prev =
                                    *total_dot * i32::from(beat_idx - 1) / i32::from(total_beats);
                                let curr = *total_dot * i32::from(beat_idx.min(total_beats))
                                    / i32::from(total_beats);
                                let dmg = curr - prev;
                                if dmg > 0 {
                                    dot_hits.push((
                                        m.source,
                                        m.inflictor,
                                        entity,
                                        dmg,
                                        *damage_amp_bp,
                                    ));
                                }
                            }
                        }
                        ModifierKind::Cyclone {
                            drop_damage,
                            damage_amp_bp,
                            ..
                        } if *drop_damage > 0 && m.ticks_left == Some(1) => {
                            // End the cyclone before refresh_stats so the drop damage
                            // lands immediately as the target touches down.
                            m.ticks_left = Some(0);
                            drop_hits.push((
                                m.source,
                                m.inflictor,
                                entity,
                                *drop_damage,
                                *damage_amp_bp,
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
        self.recycle_entity_snapshot(entities);

        for (source, inflictor, target, dmg, amp_bp) in dot_hits.into_iter().chain(drop_hits) {
            if let Some(Inflictor::Item(item)) = inflictor
                && let Some(caster) = source
            {
                self.push_item_spell_hit(caster, item, target, dmg, DamageKind::Magical, amp_bp);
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
                    self.team
                        .get(e)
                        .is_some_and(|&t| t != z.team && t != Team::Neutral)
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

    /// Checks Smoke of Deceit proximity break (1025r from enemy hero, tower, or fountain)
    /// and spreads Smoke within 300u for 2.0s to unsmoked allies (once per cast).
    pub(crate) fn tick_smoke_disguise(&mut self) {
        let entities = self.take_entity_snapshot();
        for &entity in &entities {
            if !self.alive(entity) {
                continue;
            }
            let break_radius = self.modifiers.get(entity).and_then(|mods| {
                mods.active().find_map(|m| match m.kind {
                    ModifierKind::SmokeOfDeceit { break_radius, .. } => Some(break_radius),
                    _ => None,
                })
            });
            let Some(radius) = break_radius else {
                continue;
            };
            let (Some(team), Some(at)) = (self.team.get(entity).copied(), self.pos(entity)) else {
                continue;
            };
            if self.enemy_breaks_disguise(team, at, rules::units(radius)) {
                self.remove_modifiers_where(entity, crate::game::RemovalReason::Consumed, |m| {
                    matches!(m.kind, ModifierKind::SmokeOfDeceit { .. })
                });
                self.refresh_stats_of(entity);
            }
        }
        self.tick_smoke_spreads(&entities);
        self.recycle_entity_snapshot(entities);
    }

    fn tick_smoke_spreads(&mut self, entities: &[Entity]) {
        if self.item_wave_c.smoke_spreads.is_empty() {
            return;
        }
        let spreads = std::mem::take(&mut self.item_wave_c.smoke_spreads);
        let mut kept = Vec::with_capacity(spreads.len());
        for mut spread in spreads {
            spread.spread_ticks_left = spread.spread_ticks_left.saturating_sub(1);
            spread.smoke_ticks_left = spread.smoke_ticks_left.saturating_sub(1);
            if spread.smoke_ticks_left == 0 {
                continue;
            }
            let reach = rules::units(spread.radius);
            let break_range = rules::units(spread.break_radius);
            let carrier_positions: Vec<Vec2> = spread
                .affected
                .iter()
                .copied()
                .filter(|&e| {
                    self.alive(e)
                        && self.modifiers.get(e).is_some_and(|mods| {
                            mods.active()
                                .any(|m| matches!(m.kind, ModifierKind::SmokeOfDeceit { .. }))
                        })
                })
                .filter_map(|e| self.pos(e))
                .collect();
            if !carrier_positions.is_empty() {
                let newcomers: Vec<Entity> = entities
                    .iter()
                    .copied()
                    .filter(|&e| {
                        self.can_receive_smoke(e, spread.team)
                            && !spread.affected.contains(&e)
                            && !self.modifiers.get(e).is_some_and(|mods| {
                                mods.active()
                                    .any(|m| matches!(m.kind, ModifierKind::SmokeOfDeceit { .. }))
                            })
                            && self.pos(e).is_some_and(|pos| {
                                carrier_positions.iter().any(|&c| pos.within(c, reach))
                                    && !self.enemy_breaks_disguise(spread.team, pos, break_range)
                            })
                    })
                    .collect();
                for ally in newcomers {
                    self.put_modifier(
                        ally,
                        Modifier::new(
                            ModifierKind::SmokeOfDeceit {
                                move_pct: spread.move_pct,
                                break_radius: spread.break_radius,
                            },
                            Some(spread.source),
                            Some(Inflictor::Item(spread.item)),
                            Some(spread.smoke_ticks_left),
                        ),
                    );
                    self.refresh_stats_of(ally);
                    spread.affected.push(ally);
                }
            }
            if spread.spread_ticks_left > 0 {
                kept.push(spread);
            }
        }
        self.item_wave_c.smoke_spreads = kept;
    }

    pub(crate) fn facing_of(&self, entity: Entity) -> bota_proto::Angle {
        self.transform
            .get(entity)
            .map_or(bota_proto::Angle { brads: 0 }, |t| t.facing)
    }
}
