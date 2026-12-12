//! The derivations of a modifier's states as they were before [`ModifierKind::held_states`], kept to prove
//! the new one agrees with them on every effect row, apart from the divergences it fixes.

use bota_proto::{EffectId, StatusFlags};

use crate::StateRow;

use super::{Control, ModFlags, ModifierKind, spell_statuses};

impl ModifierKind {
    fn legacy_fears(self) -> bool {
        matches!(self, Self::Feared) || self.declarative_flags().has(ModFlags::FEARED)
    }

    fn legacy_hexes(self) -> bool {
        matches!(
            self,
            Self::Hexed { .. }
                | Self::Control {
                    control: Control::Hex,
                    ..
                }
        ) || self.declarative_flags().has(ModFlags::HEXED)
    }

    /// Whether this modifier applies Break.
    fn legacy_breaks(self) -> bool {
        match self {
            ModifierKind::Broken
            | ModifierKind::SilverEdgeBreak
            | ModifierKind::ViperStrike { .. }
            | ModifierKind::Hexed { breaks: true, .. }
            | ModifierKind::Control {
                control: Control::Break,
                ..
            } => true,
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. } => {
                flags.has(ModFlags::BROKEN)
            }
            _ => false,
        }
    }

    /// Whether wearing it keeps a unit from using items: Dota's `MODIFIER_STATE_MUTED`.
    fn legacy_mutes(self) -> bool {
        match self {
            ModifierKind::HookFollowthrough
            | ModifierKind::Hexed { .. }
            | ModifierKind::Feared
            | ModifierKind::Control {
                control: Control::Mute | Control::Hex,
                ..
            } => true,
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. } => {
                flags.has(ModFlags::MUTED)
                    || flags.has(ModFlags::HEXED)
                    || flags.has(ModFlags::FEARED)
            }
            _ => false,
        }
    }

    /// The control semantics, including the older dedicated modifier kinds.
    fn legacy_controls(self, kind: Control) -> bool {
        match self {
            ModifierKind::Control { control, .. } => {
                control == kind
                    || (control == Control::Hex
                        && matches!(kind, Control::Silence | Control::Disarm | Control::Mute))
            }
            ModifierKind::DelayedSpell { .. }
            | ModifierKind::Stunned
            | ModifierKind::Cyclone { .. }
            | ModifierKind::EarthSpikeStun { .. }
            | ModifierKind::RavageStun { .. }
            | ModifierKind::HookFollowthrough
            | ModifierKind::StormboltHide
            | ModifierKind::VoodooSwitcheroo
            | ModifierKind::MantaPhase
            | ModifierKind::ReapersScythe { .. }
            | ModifierKind::DeathSeekerHide
            | ModifierKind::ViperNoseDive => kind == Control::Stun,
            ModifierKind::Feared => {
                matches!(kind, Control::Silence | Control::Disarm | Control::Mute)
            }
            ModifierKind::Hexed { .. } => matches!(kind, Control::Silence | Control::Disarm),
            ModifierKind::SmokeScreen { .. } => kind == Control::Silence,
            ModifierKind::Frostbite { .. } => matches!(kind, Control::Root | Control::Disarm),
            ModifierKind::Swallowed { lock_ticks } => lock_ticks > 0 && kind == Control::Stun,
            ModifierKind::BoneGuardSummon { respawn_ticks, .. } => {
                respawn_ticks > 0 && kind == Control::Stun
            }
            ModifierKind::BladeFury { .. } => kind == Control::Disarm,
            ModifierKind::Omnislash { .. } => matches!(kind, Control::Root | Control::Disarm),
            ModifierKind::Rooted => kind == Control::Root,
            ModifierKind::Disarmed => kind == Control::Disarm,
            ModifierKind::InfestHost { disarmed: true, .. } => kind == Control::Disarm,
            ModifierKind::ItemBuff { .. } => {
                crate::item_modifier(self).is_some_and(|template| template.control == Some(kind))
            }
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. } => {
                match kind {
                    Control::Stun => flags.has(ModFlags::STUNNED),
                    Control::Root => flags.has(ModFlags::ROOTED),
                    Control::Silence => {
                        flags.has(ModFlags::SILENCED)
                            || flags.has(ModFlags::HEXED)
                            || flags.has(ModFlags::FEARED)
                    }
                    Control::Disarm => {
                        flags.has(ModFlags::DISARMED)
                            || flags.has(ModFlags::HEXED)
                            || flags.has(ModFlags::FEARED)
                    }
                    Control::Break => flags.has(ModFlags::BROKEN),
                    Control::Mute => {
                        flags.has(ModFlags::MUTED)
                            || flags.has(ModFlags::HEXED)
                            || flags.has(ModFlags::FEARED)
                    }
                    Control::Hex => flags.has(ModFlags::HEXED),
                    Control::Ethereal => flags.has(ModFlags::ETHEREAL),
                }
            }
            _ => false,
        }
    }

    /// The [`StatusFlags`] bits it sets on whatever wears it.
    fn legacy_statuses(self) -> u32 {
        match self {
            ModifierKind::AstralStepMark { .. } => StatusFlags::SLOWED,
            ModifierKind::StatMod { delta, flags, .. } => {
                modifier_statuses(flags, delta.move_speed < 0 || delta.move_speed_pct < 0)
            }
            ModifierKind::Periodic {
                amount,
                is_heal,
                delta,
                flags,
                ..
            } => {
                modifier_statuses(flags, delta.move_speed_pct < 0)
                    | status_if(!is_heal && amount > 0, StatusFlags::DOT)
            }
            ModifierKind::Stacks {
                stacks, per_stack, ..
            } => {
                if stacks > 0 && (per_stack.move_speed < 0 || per_stack.move_speed_pct < 0) {
                    StatusFlags::SLOWED
                } else {
                    0
                }
            }
            ModifierKind::DelayedSpell { .. }
            | ModifierKind::Stunned
            | ModifierKind::Cyclone { .. }
            | ModifierKind::EarthSpikeStun { .. }
            | ModifierKind::ReapersScythe { .. }
            | ModifierKind::RavageStun { .. }
            | ModifierKind::Control {
                control: Control::Stun,
                ..
            } => StatusFlags::STUNNED,
            ModifierKind::Swallowed { lock_ticks } if lock_ticks > 0 => StatusFlags::STUNNED,
            ModifierKind::Shielded
            | ModifierKind::SpellImmunity
            | ModifierKind::ManaDrainImmunity { .. }
            | ModifierKind::BladeFury { .. }
            | ModifierKind::Omnislash { .. } => StatusFlags::MAGIC_IMMUNE,
            ModifierKind::ManaDrain { ally: false, .. }
            | ModifierKind::DustRevealed { .. }
            | ModifierKind::CaduceusSlow { .. }
            | ModifierKind::EchoSabreSlow { .. } => StatusFlags::SLOWED,
            ModifierKind::OverwhelmingBlink { .. } => StatusFlags::SLOWED | StatusFlags::DOT,
            ModifierKind::Shadowraze { slow_pct, .. } if slow_pct > 0 => StatusFlags::SLOWED,
            ModifierKind::Burning { .. }
            | ModifierKind::Dismembered { .. }
            | ModifierKind::Rot { .. }
            | ModifierKind::SoulDamage { .. } => StatusFlags::DOT,
            ModifierKind::Rotting { .. }
            | ModifierKind::ShadowStrike { .. }
            | ModifierKind::ViperPoisonAttack { .. }
            | ModifierKind::ViperStrike { .. } => StatusFlags::SLOWED | StatusFlags::DOT,
            ModifierKind::SonicWaveDamage { .. }
            | ModifierKind::Maledict { .. }
            | ModifierKind::ViperNethertoxin { .. }
            | ModifierKind::CorrosiveSkinSlow { .. }
            | ModifierKind::Frostbite { .. } => StatusFlags::DOT,
            ModifierKind::BattleHunger { facing_away, .. } => {
                StatusFlags::DOT | if facing_away { StatusFlags::SLOWED } else { 0 }
            }
            ModifierKind::BoneChill {
                stacks, slow_pct, ..
            } if stacks > 0 && slow_pct > 0 => StatusFlags::SLOWED,
            ModifierKind::ColdFeet { slow_pct, .. } => {
                StatusFlags::DOT | if slow_pct > 0 { StatusFlags::SLOWED } else { 0 }
            }
            ModifierKind::IceBlast { .. } | ModifierKind::ThunderStrike { .. } => StatusFlags::DOT,
            ModifierKind::Feared => StatusFlags::FEARED,
            ModifierKind::BloodGrenade { .. } | ModifierKind::BloodslingerDebuff { .. } => {
                StatusFlags::SLOWED | StatusFlags::DOT
            }
            ModifierKind::MeteorBurn { slow_pct, .. }
            | ModifierKind::StarforgeFrostfireBurn { slow_pct, .. } => {
                StatusFlags::DOT | if slow_pct > 0 { StatusFlags::SLOWED } else { 0 }
            }
            ModifierKind::Laid { item, .. } => match crate::ITEMS[item.0 as usize].on_attack {
                Some(laid) => {
                    let slows = laid.slow_pct > 0 || laid.ranged_slow_pct > 0;
                    (if laid.has_periodic_damage() {
                        StatusFlags::DOT
                    } else {
                        0
                    }) | (if slows { StatusFlags::SLOWED } else { 0 })
                }
                None => 0,
            },
            ModifierKind::StatBuff { slows: true, .. } => StatusFlags::SLOWED,
            ModifierKind::ItemBuff { .. } => {
                let template = crate::item_modifier(self);
                let slow = self
                    .stat_buff()
                    .is_some_and(|(buff, level)| buff.get(crate::Stat::MovePct, level) < 0)
                    || template.and_then(|t| t.delta).is_some_and(|d| {
                        d.move_speed < 0 || d.move_speed_pct < 0 || d.move_speed_bp < 0
                    });
                let burns = template.is_some_and(|t| t.pulse.is_some());
                let immune = template.is_some_and(|t| t.debuff_immune);
                let stunned = template.is_some_and(|t| t.control == Some(Control::Stun));
                (if slow { StatusFlags::SLOWED } else { 0 })
                    | (if burns { StatusFlags::DOT } else { 0 })
                    | (if immune { StatusFlags::MAGIC_IMMUNE } else { 0 })
                    | (if stunned { StatusFlags::STUNNED } else { 0 })
            }
            ModifierKind::Spell {
                ability,
                level,
                amount,
            } => spell_statuses(ability, level, amount),
            _ => 0,
        }
    }


}

fn modifier_statuses(flags: ModFlags, slowed: bool) -> u32 {
    status_if(flags.has(ModFlags::STUNNED), StatusFlags::STUNNED)
        | status_if(
            flags.has(ModFlags::DEBUFF_IMMUNE) || flags.has(ModFlags::INVULNERABLE),
            StatusFlags::MAGIC_IMMUNE,
        )
        | status_if(flags.has(ModFlags::FEARED), StatusFlags::FEARED)
        | status_if(slowed, StatusFlags::SLOWED)
}

fn status_if(present: bool, status: u32) -> u32 {
    if present { status } else { 0 }
}


/// One of every shape of modifier the old derivations tell apart: each effect row as a marker, as each
/// control, as each single flag of a declarative modifier, as a taunt and a hex; every item's modifiers; and
/// the dedicated kinds the old derivations named.
fn every_shape() -> Vec<ModifierKind> {
    use crate::{PeriodicStats, StatDelta};
    use bota_proto::{DamageKind, Fixed, ItemId};
    let controls = [
        Control::Stun,
        Control::Root,
        Control::Disarm,
        Control::Silence,
        Control::Break,
        Control::Mute,
        Control::Hex,
        Control::Ethereal,
    ];
    let mut shapes = Vec::new();
    for def in crate::EFFECTS.iter().filter(|def| !def.retired) {
        let effect = def.id;
        shapes.push(ModifierKind::Marker { effect });
        // A row belongs to the kinds that carry its effect, which the markers and the items below are: a
        // declarative kind under another's effect is no shape any rule makes.
        if def.states != StateRow::NONE {
            continue;
        }
        shapes.push(ModifierKind::Taunted { effect });
        for breaks in [false, true] {
            shapes.push(ModifierKind::Hexed {
                movespeed: 100,
                effect,
                breaks,
            });
        }
        shapes.push(ModifierKind::Cyclone {
            effect,
            drop_damage: 0,
            movable_speed: 0,
            damage_amp_bp: 0,
        });
        for control in controls {
            shapes.push(ModifierKind::Control { control, effect });
        }
        for bit in 0..32 {
            let flags = ModFlags(1 << bit);
            shapes.push(ModifierKind::StatMod {
                effect,
                stackable: false,
                delta: StatDelta::ZERO,
                flags,
            });
            shapes.push(ModifierKind::Periodic {
                effect,
                interval_ticks: 30,
                amount: 0,
                kind: DamageKind::Magical,
                is_heal: false,
                lethal: false,
                since: 0,
                delta: PeriodicStats::ZERO,
                flags,
            });
        }
    }
    for (at, item) in crate::ITEMS.iter().enumerate() {
        for index in 0..item.modifiers.len() {
            shapes.push(ModifierKind::ItemBuff {
                item: ItemId(at as u16),
                index: index as u8,
                amount: 0,
                since: 0,
            });
        }
    }
    shapes.extend([
        ModifierKind::Broken,
        ModifierKind::SilverEdgeBreak,
        ModifierKind::EarthSpikeStun {
            damage: 0,
            damage_amp_bp: 0,
            land_at: 0,
        },
        ModifierKind::RavageStun {
            damage: 0,
            damage_amp_bp: 0,
            land_at: 0,
        },
        ModifierKind::ReapersScythe {
            level: 1,
            damage_per_hp_milli: 0,
            damage_amp_bp: 0,
        },
        ModifierKind::SmokeScreen {
            miss_pct: 0,
            armor_reduction: 0,
            block_targeting: false,
        },
        ModifierKind::Frostbite {
            tick_damage: 0,
            beats_done: 0,
            since: 0,
            damage_amp_bp: 0,
        },
        ModifierKind::Swallowed { lock_ticks: 0 },
        ModifierKind::Swallowed { lock_ticks: 5 },
        ModifierKind::BoneGuardSummon {
            can_respawn: true,
            respawn_ticks: 0,
            bonus_hero_dmg_pct: 0,
        },
        ModifierKind::BoneGuardSummon {
            can_respawn: true,
            respawn_ticks: 3,
            bonus_hero_dmg_pct: 0,
        },
        ModifierKind::BladeFury {
            tick_damage: 0,
            radius: 0,
            move_speed: 0,
            scepter_attack_pct: 0,
            since: 0,
        },
        ModifierKind::Omnislash {
            bonus_damage: 0,
            bonus_as: 0,
            radius: 0,
            next_slash_tick: 0,
        },
        ModifierKind::InfestHost {
            bonus_hp: 0,
            bonus_ms_pct: 0,
            disarmed: false,
            controller_speed: None,
        },
        ModifierKind::InfestHost {
            bonus_hp: 0,
            bonus_ms_pct: 0,
            disarmed: true,
            controller_speed: Some(Fixed::ONE),
        },
        ModifierKind::ManaDrainImmunity {
            magic_resist_pct: 0,
        },
        ModifierKind::ViperStrike {
            dps: 0,
            move_slow_pct: 0,
            attack_slow: 0,
            since: 0,
            damage_amp_bp: 0,
        },
    ]);
    shapes
}

/// The kinds whose stun the old wire left out while the old controls held it: the divergence the one
/// derivation removes (Manta's split, Death Seeker, Nose Dive, ...).
fn stun_untold_before(kind: ModifierKind) -> bool {
    kind.legacy_controls(Control::Stun) && kind.legacy_statuses() & StatusFlags::STUNNED == 0
}

/// What the old derivations said of `control` taken together: the old controls, or the old predicate of
/// the same state where it disagreed with them (a hex was no Hex control, Viper Strike broke but held no
/// Break control), or a grip that the wire's per-effect controls told as a stun.
fn held_before(kind: ModifierKind, control: Control) -> bool {
    kind.legacy_controls(control)
        || match control {
            Control::Hex => kind.legacy_hexes(),
            Control::Break => kind.legacy_breaks(),
            Control::Mute => kind.legacy_mutes(),
            Control::Stun => crate::control::is_grip_effect(kind.effect_id()),
            _ => false,
        }
}

/// What a row now holds that no old derivation gave the kind: the generic control modifiers as markers, and
/// the fountain's protection, which disarms and makes attack immune as Dota's does.
fn new_by_row(kind: ModifierKind, control: Control) -> bool {
    matches!(
        (kind, control),
        (ModifierKind::Marker { effect: EffectId::SILENCED }, Control::Silence)
            | (ModifierKind::Marker { effect: EffectId::MUTED }, Control::Mute)
            | (ModifierKind::Marker { effect: EffectId::BROKEN }, Control::Break)
            | (ModifierKind::FountainInvulnerable, Control::Disarm | Control::Ethereal)
    )
}

#[test]
fn held_states_agree_with_the_old_controls_on_every_shape() {
    let controls = [
        Control::Stun,
        Control::Root,
        Control::Disarm,
        Control::Silence,
        Control::Break,
        Control::Mute,
        Control::Hex,
        Control::Ethereal,
    ];
    let mut differ = Vec::new();
    for kind in every_shape() {
        for control in controls {
            let before = held_before(kind, control) || new_by_row(kind, control);
            if kind.controls(control) != before {
                differ.push(format!("{} {control:?}: now {}", shape(kind), kind.controls(control)));
            }
        }
        for (now, control) in [
            (kind.hexes(), Control::Hex),
            (kind.breaks(), Control::Break),
            (kind.mutes(), Control::Mute),
        ] {
            if now != kind.controls(control) {
                differ.push(format!("{} {control:?} predicate: now {now}", shape(kind)));
            }
        }
        if kind.fears() != kind.legacy_fears() {
            differ.push(format!("{} fears: now {}", shape(kind), kind.fears()));
        }
    }
    differ.sort();
    differ.dedup();
    assert!(differ.is_empty(), "{} differences:\n{}", differ.len(), differ.join("\n"));
}

#[test]
fn held_states_agree_with_the_old_statuses_on_every_shape() {
    let told = StatusFlags::STUNNED
        | StatusFlags::FEARED
        | StatusFlags::MAGIC_IMMUNE
        | StatusFlags::SLOWED
        | StatusFlags::DOT;
    let mut differ = Vec::new();
    for kind in every_shape() {
        let mut before = kind.legacy_statuses();
        if stun_untold_before(kind) || held_before(kind, Control::Stun) {
            before |= StatusFlags::STUNNED;
        }
        let now = kind.statuses() & told;
        if now != before {
            differ.push(format!("{}: now {now:#x}, before {before:#x}", shape(kind)));
        }
    }
    differ.sort();
    differ.dedup();
    assert!(differ.is_empty(), "{} differences:\n{}", differ.len(), differ.join("\n"));
}

/// A short name of a shape: its variant, its effect and its flags.
fn shape(kind: ModifierKind) -> String {
    let name = format!("{kind:?}");
    let variant = name.split([' ', '{', '(']).next().unwrap_or_default().to_owned();
    format!(
        "{variant}[{:?} {:?}]",
        kind.effect_id(),
        kind.declarative_flags()
    )
}
