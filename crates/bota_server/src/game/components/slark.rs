//! World-level deterministic state for Slark's Depth Shroud clouds, Barracuda
//! unseen/neutral-damage timers, and Aghanim's Scepter Pounce charges.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Depth Shroud clouds across a match (bounded DoS cap).
pub const MAX_DEPTH_SHROUDS: usize = 64;

/// An active Depth Shroud ground cloud granting Shadow Dance to allies inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepthShroudCloud {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub radius: i32,
    pub ticks_left: u16,
    pub bonus_as: u16,
}

state_hash!(DepthShroudCloud {
    owner,
    team,
    pos,
    radius,
    ticks_left,
    bonus_as
});

/// Per-Slark Barracuda passive visibility and neutral-damage disable timers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarracudaTracker {
    pub unit: Entity,
    pub unseen_ticks: u8,
    pub neutral_disable_ticks: u8,
}

state_hash!(BarracudaTracker {
    unit,
    unseen_ticks,
    neutral_disable_ticks
});

/// Per-Slark Aghanim's Scepter Pounce charge state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PounceCharges {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
}

state_hash!(PounceCharges {
    unit,
    charges,
    restore_ticks
});

/// Match-scoped Slark runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Slark preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlarkState {
    pub shrouds: Vec<DepthShroudCloud>,
    pub barracudas: Vec<BarracudaTracker>,
    pub pounce_charges: Vec<PounceCharges>,
}

impl SlarkState {
    pub fn barracuda_mut(&mut self, unit: Entity) -> &mut BarracudaTracker {
        let pos = self
            .barracudas
            .iter()
            .position(|b| b.unit == unit)
            .unwrap_or_else(|| {
                self.barracudas.push(BarracudaTracker {
                    unit,
                    unseen_ticks: 0,
                    neutral_disable_ticks: 0,
                });
                self.barracudas.len() - 1
            });
        &mut self.barracudas[pos]
    }

    /// Consumes one Aghanim's Scepter Pounce charge; returns `None` if 0 charges remain,
    /// else `Some(slot_cooldown)` (`0` when another charge remains, `restore_ticks` when empty).
    pub fn spend_pounce_charge(&mut self, unit: Entity, max_c: u8, restore: u16) -> Option<u32> {
        let pos = self
            .pounce_charges
            .iter()
            .position(|c| c.unit == unit)
            .unwrap_or_else(|| {
                self.pounce_charges.push(PounceCharges {
                    unit,
                    charges: max_c,
                    restore_ticks: 0,
                });
                self.pounce_charges.len() - 1
            });
        let entry = &mut self.pounce_charges[pos];
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 && entry.charges < max_c {
            entry.restore_ticks = restore;
        }
        Some(if entry.charges > 0 {
            0
        } else {
            u32::from(entry.restore_ticks)
        })
    }

    /// Advances one Barracuda tracker tick and returns whether passive MS/regen is active.
    pub fn step_barracuda(
        &mut self,
        unit: Entity,
        alive_unbroken: bool,
        active_dance: bool,
        unseen: bool,
        delay: u8,
    ) -> bool {
        let t = self.barracuda_mut(unit);
        t.neutral_disable_ticks = t.neutral_disable_ticks.saturating_sub(1);
        if !alive_unbroken || t.neutral_disable_ticks > 0 {
            t.unseen_ticks = 0;
            false
        } else if active_dance {
            t.unseen_ticks = delay;
            true
        } else if unseen {
            t.unseen_ticks = t.unseen_ticks.saturating_add(1).min(delay);
            t.unseen_ticks >= delay
        } else {
            t.unseen_ticks = 0;
            false
        }
    }

    /// Ticks one Pounce charge entry; returns `true` when a charge was restored.
    pub fn tick_charge_entry(entry: &mut PounceCharges, max_c: u8, restore: u16) -> bool {
        if entry.charges >= max_c {
            return false;
        }
        if entry.restore_ticks > 1 {
            entry.restore_ticks -= 1;
            return false;
        }
        entry.charges += 1;
        entry.restore_ticks = if entry.charges < max_c { restore } else { 0 };
        true
    }

    /// Advances any active Dark Pact modifier on `on_it`, returning `(enemy_dmg, self_dmg, radius, amp_bp)` when a pulse fires.
    pub fn step_dark_pact(on_it: &mut crate::game::Modifiers) -> Option<(u16, u16, u16, i32)> {
        let (mut fire, mut remove) = (None, false);
        for held in &mut on_it.0 {
            let bota_core::ModifierKind::DarkPact {
                delay_left,
                pulses_left,
                next_pulse,
                pulse_damage,
                self_damage,
                radius,
                damage_amp_bp,
            } = &mut held.kind
            else {
                continue;
            };
            if *delay_left > 0 {
                *delay_left -= 1;
            }
            if *delay_left == 0 {
                if *next_pulse > 0 {
                    *next_pulse -= 1;
                } else if *pulses_left > 0 {
                    fire = Some((*pulse_damage, *self_damage, *radius, *damage_amp_bp));
                    *pulses_left -= 1;
                    remove = *pulses_left == 0;
                    *next_pulse =
                        bota_core::rules::DARK_PACT_PULSE_INTERVAL_TICKS.saturating_sub(1);
                }
            }
        }
        if remove {
            on_it
                .0
                .retain(|h| !matches!(h.kind, bota_core::ModifierKind::DarkPact { .. }));
        }
        fire
    }

    /// Clamped destination of a Pounce leap along `facing` for `dist` world units.
    pub fn pounce_dest(at: Vec2, facing: bota_proto::Angle, dist: i32) -> Vec2 {
        let raw = bota_core::point_ahead(at, facing, bota_core::rules::units(dist));
        let bound = bota_core::rules::units(bota_core::rules::MAP_SIZE);
        Vec2 {
            x: raw.x.clamp(bota_proto::Fixed::ZERO, bound),
            y: raw.y.clamp(bota_proto::Fixed::ZERO, bound),
        }
    }

    /// Builds the Saltwater Shiv `(debuff, buff)` `StatBuff` modifier pair for 0-based `level`.
    pub fn saltwater_shiv_mods(level: usize) -> (bota_core::ModifierKind, bota_core::ModifierKind) {
        use bota_core::{Buff, ModifierKind, Stat, rules};
        use bota_proto::EffectId;
        let i = level.min(rules::SALTWATER_SHIV_MS_STEAL.len() - 1);
        let (ms, rg, rs) = (
            rules::SALTWATER_SHIV_MS_STEAL[i],
            rules::SALTWATER_SHIV_REGEN_STEAL[i] * 10,
            rules::SALTWATER_SHIV_RESTORATION_STEAL[i],
        );
        (
            ModifierKind::StatBuff {
                effect: EffectId::SALTWATER_SHIV_DEBUFF,
                buff: Buff::flat(&[
                    (Stat::MoveFlat, -ms),
                    (Stat::HpRegen, -rg),
                    (Stat::RestorationCutPct, rs),
                ]),
                undispellable: false,
            },
            ModifierKind::StatBuff {
                effect: EffectId::SALTWATER_SHIV_BUFF,
                buff: Buff::flat(&[
                    (Stat::MoveFlat, ms),
                    (Stat::HpRegen, rg),
                    (Stat::RestorationAmpPct, rs),
                ]),
                undispellable: true,
            },
        )
    }

    /// Builds the Barracuda passive `StatBuff` modifier for 0-based Shadow Dance `level` and `regen`.
    pub fn barracuda_mod(level: usize, regen: i32) -> bota_core::ModifierKind {
        use bota_core::{Buff, ModifierKind, Stat, rules};
        use bota_proto::EffectId;
        let i = level.min(rules::SHADOW_DANCE_MOVE_PCT.len() - 1);
        ModifierKind::StatBuff {
            effect: EffectId::SHADOW_DANCE_PASSIVE_REGEN,
            buff: Buff::flat(&[
                (Stat::MovePct, rules::SHADOW_DANCE_MOVE_PCT[i]),
                (Stat::HpRegen, regen * 10),
            ]),
            undispellable: true,
        }
    }

    /// Returns `(anchor, radius)` if `on_it` carries an active `PounceLeash`.
    pub fn pounce_leash(on_it: &crate::game::Modifiers) -> Option<(Vec2, bota_proto::Fixed)> {
        on_it.active().find_map(|h| match h.kind {
            bota_core::ModifierKind::PounceLeash {
                anchor_x,
                anchor_y,
                radius,
            } => Some((
                Vec2 {
                    x: bota_proto::Fixed { raw: anchor_x },
                    y: bota_proto::Fixed { raw: anchor_y },
                },
                bota_core::rules::units(i32::from(radius)),
            )),
            _ => None,
        })
    }

    /// Returns unique Slark sources of active `EssenceShiftDebuff` stacks on `on_it`.
    pub fn essence_sources(on_it: &crate::game::Modifiers) -> Vec<Entity> {
        let mut out = Vec::new();
        for h in on_it.active() {
            if matches!(h.kind, bota_core::ModifierKind::EssenceShiftDebuff)
                && let Some(src) = h.source
                && !out.contains(&src)
            {
                out.push(src);
            }
        }
        out
    }

    /// Returns current permanent Essence Shift Agility count on `on_it`.
    pub fn permanent_essence(on_it: &crate::game::Modifiers) -> u32 {
        on_it
            .active()
            .find_map(|h| match h.kind {
                bota_core::ModifierKind::Counter {
                    effect: bota_proto::EffectId::ESSENCE_SHIFT_PERMANENT,
                    count,
                } => Some(count),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// Builds a `DarkPact` modifier from resolved total damage, radius, and spell amp.
    pub fn dark_pact_mod(total: i32, radius: u16, damage_amp_bp: i32) -> bota_core::ModifierKind {
        let (pulse_damage, self_damage) = bota_core::dark_pact_pulse_damage(total);
        bota_core::ModifierKind::DarkPact {
            delay_left: bota_core::rules::DARK_PACT_DELAY_TICKS,
            pulses_left: bota_core::rules::DARK_PACT_PULSES,
            next_pulse: 0,
            pulse_damage,
            self_damage,
            radius,
            damage_amp_bp,
        }
    }

    /// Builds a `PounceLeash` modifier anchored at `anchor`.
    pub fn pounce_leash_mod(anchor: Vec2) -> bota_core::ModifierKind {
        bota_core::ModifierKind::PounceLeash {
            anchor_x: anchor.x.raw,
            anchor_y: anchor.y.raw,
            radius: bota_core::rules::POUNCE_LEASH_RADIUS as u16,
        }
    }

    /// Extracts `(dest, level)` if `on_it` carries an active `Pounce` leap.
    pub fn active_pounce(on_it: &crate::game::Modifiers) -> Option<(Vec2, u8)> {
        on_it.active().find_map(|h| match h.kind {
            bota_core::ModifierKind::Pounce {
                target_x,
                target_y,
                level,
            } => Some((
                Vec2 {
                    x: bota_proto::Fixed { raw: target_x },
                    y: bota_proto::Fixed { raw: target_y },
                },
                level,
            )),
            _ => None,
        })
    }

    /// Latch priority key for Pounce: real heroes before illusions, then nearest squared distance.
    pub fn pounce_key(pos: Vec2, at: Vec2, illusion: bool) -> (bool, i64) {
        let dx = i64::from(pos.x.raw) - i64::from(at.x.raw);
        let dy = i64::from(pos.y.raw) - i64::from(at.y.raw);
        (illusion, dx * dx + dy * dy)
    }

    /// Whether `on_it` already carries a `ShadowDance` modifier with more than 2 ticks left.
    pub fn has_longer_shadow_dance(on_it: &crate::game::Modifiers) -> bool {
        on_it.active().any(|h| {
            matches!(h.kind, bota_core::ModifierKind::ShadowDance { .. })
                && h.ticks_left.unwrap_or(0) > 2
        })
    }
}

impl StateHash for SlarkState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.shrouds.is_empty() {
            fnv.u8(0xdb);
            self.shrouds.state_hash(fnv);
        }
        if !self.barracudas.is_empty() {
            fnv.u8(0xdc);
            self.barracudas.state_hash(fnv);
        }
        if !self.pounce_charges.is_empty() {
            fnv.u8(0xdd);
            self.pounce_charges.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for SlarkState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            shrouds: vec![DepthShroudCloud {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                pos: Vec2::ZERO,
                radius: 225,
                ticks_left: 60,
                bonus_as: 100,
            }],
            barracudas: vec![BarracudaTracker {
                unit: crate::engine::Specimen::high(),
                unseen_ticks: 15,
                neutral_disable_ticks: 60,
            }],
            pounce_charges: vec![PounceCharges {
                unit: crate::engine::Specimen::high(),
                charges: 1,
                restore_ticks: 360,
            }],
        }
    }
}
