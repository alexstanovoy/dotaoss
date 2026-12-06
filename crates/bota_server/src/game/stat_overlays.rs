//! What some kits make of a unit's stats once they are derived from its modifiers: a share of
//! the derived attributes, a discipline's base numbers, a vision the derivation already
//! narrowed. Every stat settlement, incremental or full, gathers them for the units it settles
//! and lays them on in kit order, so both derive the same stats.

use bota_core::rules;

use super::{Entity, Stats, Table, World};

/// One kit's change to a unit's freshly derived stats.
#[derive(Clone, Copy, Debug)]
pub(crate) enum StatOverlay {
    DemoHidden,
    DemoPassive,
    /// Kez's discipline: the Sai's range and Base Attack Time, or the Katana's base damage.
    Stance {
        sai: bool,
    },
    /// Kez's Falcon Rush: its slow resistance, in basis points, and its phase.
    FalconRush {
        resist_bp: i32,
    },
    /// Kez's Raven's Veil: its loss of vision.
    Blind,
    /// Morphling's Ebb and Flow, its shares in hundredths: Agility as attack range and
    /// movement speed, Strength as cast range, and slow resistance in basis points a point of
    /// Strength.
    EbbAndFlow {
        range: i32,
        speed: i32,
        cast: i32,
        resist: i32,
    },
    /// Harmonizer dynamic spell lifesteal (+9% per eligible visible ability on cooldown).
    HarmonizerSpellLifesteal {
        pct: i32,
    },
}

/// Whether `unit` is among the units a settlement covers: those of `only` (sorted), or every
/// unit when `None`.
pub(crate) fn in_batch(only: Option<&[Entity]>, unit: Entity) -> bool {
    only.is_none_or(|units| units.binary_search(&unit).is_ok())
}

/// Lays `overlays` on derived `stats` in the order they were gathered. The writes are
/// untracked: they finish a derivation, so they mark nothing to settle again.
pub(super) fn settle_stat_overlays(overlays: &[(Entity, StatOverlay)], stats: &mut Table<Stats>) {
    for &(unit, overlay) in overlays {
        let Some(now) = stats.get_mut_untracked(unit) else {
            continue;
        };
        match overlay {
            StatOverlay::DemoPassive => now.acquisition = bota_proto::Fixed::ZERO,
            StatOverlay::DemoHidden => {
                now.hidden_body = true;
                now.hides = true;
                now.invulnerable = true;
                now.vision = bota_proto::Fixed::ZERO;
            }
            StatOverlay::Stance { sai } => super::discipline_stats(now, sai),
            StatOverlay::FalconRush { resist_bp } => {
                now.slow_resist_bp = bota_core::resist_both(
                    now.slow_resist_bp.clamp(0, rules::NOMINAL_BP),
                    resist_bp,
                );
                now.phased = true;
            }
            StatOverlay::Blind => super::ravens_veil_blind_stats(now),
            StatOverlay::EbbAndFlow {
                range,
                speed,
                cast,
                resist,
            } => {
                let (agility, strength) = (now.attributes.agility, now.attributes.strength);
                if now.projectile_speed.is_some() {
                    now.attack_range += agility.scale_pct(range);
                }
                now.move_speed += agility.scale_pct(speed);
                now.cast_range_bonus += strength.to_int() * cast / 100;
                let resist_bp = (strength.to_int() * resist).clamp(0, rules::NOMINAL_BP);
                let held = now.slow_resist_bp.clamp(0, rules::NOMINAL_BP);
                now.slow_resist_bp = bota_core::resist_both(held, resist_bp);
            }
            StatOverlay::HarmonizerSpellLifesteal { pct } => {
                now.spell_lifesteal_pct = now.spell_lifesteal_pct.saturating_add(pct);
            }
        }
    }
}

impl World {
    /// The overlays of the units `only` names (sorted; every unit when `None`), kit by kit.
    pub(super) fn stat_overlays(&mut self, only: Option<&[Entity]>) -> Vec<(Entity, StatOverlay)> {
        let mut overlays = Vec::new();
        self.gather_discipline_overlays(only, &mut overlays);
        self.gather_ebb_and_flow(only, &mut overlays);
        for (unit, _) in self.inventory.iter() {
            if in_batch(only, unit) {
                let pct = self.harmonizer_spell_lifesteal_pct(unit);
                if pct > 0 {
                    overlays.push((unit, StatOverlay::HarmonizerSpellLifesteal { pct }));
                }
            }
        }
        overlays.extend(
            self.demo_shared
                .iter()
                .map(|(unit, _)| unit)
                .chain(
                    self.seats
                        .iter()
                        .filter(|seat| seat.created)
                        .filter_map(|seat| seat.unit),
                )
                .filter(|unit| in_batch(only, *unit))
                .map(|unit| (unit, StatOverlay::DemoPassive)),
        );
        overlays.extend(
            self.demo_hidden
                .iter()
                .filter(|(unit, _)| in_batch(only, *unit))
                .map(|(unit, _)| (unit, StatOverlay::DemoHidden)),
        );
        overlays
    }
}
