//! Forced-movement and airborne-arc projection.

use dotaoss_core::ModifierKind;
use dotaoss_proto::{AbilityId, Fixed};

use crate::game::{Entity, World};

impl World {
    pub fn forced_view(&self, entity: Entity) -> Option<dotaoss_proto::ForcedView> {
        if let Some(view) = self
            .push
            .get(entity)
            .and_then(|push| push.forced_view(self.tick))
        {
            return Some(view);
        }
        // Cyclone (Eul's Scepter / Wind Waker) vertical lift arc (0..=250u).
        if let Some(held) = self
            .working_modifiers(entity)
            .find(|m| matches!(m.kind, ModifierKind::Cyclone { .. }))
        {
            const CYCLONE_HEIGHT: i32 = dotaoss_core::CYCLONE_FORCED_HEIGHT;
            debug_assert!(
                dotaoss_core::lifts_as_cyclone(held.effect_id()),
                "{:?} lifts as Cyclone but clients do not accept it as a Cyclone lift",
                held.effect_id()
            );
            let total = held.ticks_total.unwrap_or(1).max(1);
            let left = held.ticks_left.unwrap_or(0).min(total);
            if left > 0 {
                let elapsed = total.saturating_sub(left).max(1);
                let ramp = (total / 4).clamp(1, 9);
                let progress = elapsed.min(left).min(ramp);
                let raw =
                    (i64::from(CYCLONE_HEIGHT) * i64::from(Fixed::ONE.raw) * i64::from(progress)
                        / i64::from(ramp))
                    .clamp(0, i32::MAX.into()) as i32;
                return Some(dotaoss_proto::ForcedView {
                    phase: dotaoss_proto::ForcedPhase::Airborne,
                    height: Fixed { raw },
                    inflictor: held.inflictor,
                });
            }
        }
        // Slark Pounce airborne leap arc (0..=125u).
        if let Some((dest, _)) = self
            .modifiers
            .get(entity)
            .and_then(crate::game::SlarkState::active_pounce)
            && let Some(pos) = self.pos(entity)
        {
            const POUNCE_HEIGHT: i32 = dotaoss_core::POUNCE_FORCED_HEIGHT;
            let total = i64::from(
                dotaoss_core::rules::units(if self.has_scepter(entity) {
                    self.talented(
                        entity,
                        dotaoss_core::rules::POUNCE_SCEPTER_DISTANCE_VALUE,
                        0,
                    )
                    .trunc()
                } else {
                    dotaoss_core::rules::POUNCE_DISTANCE
                })
                .raw,
            )
            .max(1);
            let dx = i64::from(dest.x.raw) - i64::from(pos.x.raw);
            let dy = i64::from(dest.y.raw) - i64::from(pos.y.raw);
            let rem =
                dotaoss_core::isqrt64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)))
                    .min(total);
            let done = (total - rem).max(1);
            let raw = (4
                * i128::from(POUNCE_HEIGHT)
                * i128::from(Fixed::ONE.raw)
                * i128::from(done)
                * i128::from(rem.max(1))
                / (i128::from(total) * i128::from(total)))
            .clamp(1, i128::from(POUNCE_HEIGHT) * i128::from(Fixed::ONE.raw))
                as i32;
            let ability = AbilityId::POUNCE;
            return Some(dotaoss_proto::ForcedView {
                phase: dotaoss_proto::ForcedPhase::Airborne,
                height: Fixed { raw },
                inflictor: Some(dotaoss_proto::Inflictor::Ability(ability)),
            });
        }
        // Crystal Maiden Crystal Clone hop arc (0..=50u).
        if let Some(hop) = self
            .crystal_maiden
            .clone_hops
            .iter()
            .find(|h| h.unit == entity && h.step_done < h.total_ticks)
        {
            const CLONE_HOP_HEIGHT: i32 = dotaoss_core::CRYSTAL_CLONE_FORCED_HEIGHT;
            let span = i128::from(hop.total_ticks.max(1));
            let age = i128::from(hop.step_done.max(1)).min(span);
            let rem = (span - age).max(1);
            let raw = (4 * i128::from(CLONE_HOP_HEIGHT) * i128::from(Fixed::ONE.raw) * age * rem
                / (span * span))
                .clamp(1, i128::from(CLONE_HOP_HEIGHT) * i128::from(Fixed::ONE.raw))
                as i32;
            let ability = AbilityId::CRYSTAL_CLONE;
            return Some(dotaoss_proto::ForcedView {
                phase: dotaoss_proto::ForcedPhase::Airborne,
                height: Fixed { raw },
                inflictor: Some(dotaoss_proto::Inflictor::Ability(ability)),
            });
        }
        if let Some(view) = self.timber_chain_forced_view(entity) {
            return Some(view);
        }
        if let Some(view) = self.cart_forced_view(entity) {
            return Some(view);
        }
        None
    }
}
