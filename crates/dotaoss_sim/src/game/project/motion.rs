//! Forced-movement and airborne-arc projection.

use dotaoss_core::ModifierKind;
use dotaoss_proto::{AbilityId, Fixed, ForcedPhase, ForcedView, Inflictor};

use crate::game::{Entity, World};

impl World {
    pub fn forced_view(&self, entity: Entity) -> Option<ForcedView> {
        if let Some(view) = self
            .push
            .get(entity)
            .and_then(|push| push.forced_view(self.tick))
        {
            return Some(view);
        }
        if let Some(view) = self.cyclone_forced_view(entity) {
            return Some(view);
        }
        if let Some(view) = self.pounce_forced_view(entity) {
            return Some(view);
        }
        if let Some(view) = self.hero_forced_view(entity) {
            return Some(view);
        }
        if let Some(view) = self.timber_chain_forced_view(entity) {
            return Some(view);
        }
        if let Some(view) = self.black_hole_forced_view(entity) {
            return Some(view);
        }
        self.cart_forced_view(entity)
    }

    fn cyclone_forced_view(&self, entity: Entity) -> Option<ForcedView> {
        let held = self
            .working_modifiers(entity)
            .find(|m| matches!(m.kind, ModifierKind::Cyclone { .. }))?;
        const CYCLONE_HEIGHT: i32 = dotaoss_core::CYCLONE_PEAK_HEIGHT;
        debug_assert!(
            dotaoss_core::lifts_as_cyclone(held.effect_id()),
            "{:?} lifts as Cyclone but clients do not accept it as a Cyclone lift",
            held.effect_id()
        );
        let total = held.ticks_total.unwrap_or(1).max(1);
        let left = held.ticks_left.unwrap_or(0).min(total);
        if left == 0 {
            return None;
        }
        let elapsed = total.saturating_sub(left).max(1);
        let ramp = (total / 4).clamp(1, 9);
        let progress = elapsed.min(left).min(ramp);
        let raw = (i64::from(CYCLONE_HEIGHT) * i64::from(Fixed::ONE.raw) * i64::from(progress)
            / i64::from(ramp))
        .clamp(0, i32::MAX.into()) as i32;
        Some(ForcedView {
            phase: ForcedPhase::Airborne,
            height: Fixed { raw },
            inflictor: held.inflictor,
        })
    }

    fn pounce_forced_view(&self, entity: Entity) -> Option<ForcedView> {
        let (dest, _) = self
            .modifiers
            .get(entity)
            .and_then(crate::game::SlarkState::active_pounce)?;
        let pos = self.pos(entity)?;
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
        let max_raw = i128::from(POUNCE_HEIGHT) * i128::from(Fixed::ONE.raw);
        let raw = (4 * max_raw * i128::from(done) * i128::from(rem.max(1))
            / (i128::from(total) * i128::from(total)))
        .clamp(1, max_raw) as i32;
        Some(ForcedView {
            phase: ForcedPhase::Airborne,
            height: Fixed { raw },
            inflictor: Some(Inflictor::Ability(AbilityId::POUNCE)),
        })
    }
}
