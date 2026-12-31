//! Declarative [`BarSwap`](dotaoss_core::contextual_swap::BarSwap) evaluation for ability-bar
//! projection.

use dotaoss_core::HeroUpgrade;
use dotaoss_core::contextual_swap::{BarPlace, BarSwap, BarWhen, bar_swap_for_sub};
use dotaoss_proto::{AbilityId, EffectId};

use crate::game::{AbilityBook, AbilityState, Entity, World};

impl World {
    /// Whether `swap` (`BarPlace::InsteadOf`) currently replaces its primary button on `entity`.
    pub(super) fn bar_swap_active(&self, entity: Entity, swap: &BarSwap) -> bool {
        debug_assert_eq!(swap.place, BarPlace::InsteadOf);
        match swap.sub {
            // Chakram's return and Unburrow are laid out in `native_visible_ability_slots`, while
            // Largo's songs and Song of the Siren cancel are handled earlier in `contextual_ability`.
            AbilityId::UNBURROW
            | AbilityId::RETURN_CHAKRAM
            | AbilityId::SONG_OF_THE_SIREN_CANCEL
            | AbilityId::LARGO_SONG_FIGHT_SONG
            | AbilityId::LARGO_SONG_DOUBLE_TIME
            | AbilityId::LARGO_SONG_GOOD_VIBRATIONS => false,
            _ => self.bar_when_holds(entity, swap.sub, swap.when),
        }
    }

    /// Visibility override for `BarPlace::Beside` and `BarPlace::AlwaysButOff` sub-abilities on
    /// native hero bars.
    ///
    /// Returns `None` when `held` is neither `Beside` nor `AlwaysButOff` so ordinary slot rules
    /// decide.
    pub(super) fn bar_sub_slot_shown(
        &self,
        entity: Entity,
        held: &AbilityState,
        own_side: bool,
    ) -> Option<bool> {
        let swap = bar_swap_for_sub(held.id)?;
        // A summon carrying a sub-ability directly on its own bar (without the primary spell)
        // always exposes it rather than hiding it behind the hero's contextual swap.
        if !self.is_hero(entity)
            && !self
                .abilities
                .get(entity)
                .is_some_and(|book| book.slots.iter().any(|slot| slot.id == swap.primary))
        {
            return Some(true);
        }
        match swap.place {
            BarPlace::InsteadOf => None,
            BarPlace::AlwaysButOff => (!self.drafted_kits.enabled).then_some(true),
            BarPlace::Beside => {
                // In Ability Draft, Solar Bind shares Spirit Form's button to avoid overflowing 6 slots.
                if self.drafted_kits.enabled && held.id == AbilityId::SOLAR_BIND {
                    return Some(false);
                }
                let shown = match swap.when {
                    BarWhen::Wears(effect) => self.has_effect(entity, effect),
                    BarWhen::WearsWithUpgrade(effect, upgrade) => {
                        own_side
                            && self.bar_has_upgrade(entity, upgrade)
                            && self.has_effect(entity, effect)
                    }
                    BarWhen::CompanionReady => own_side && self.companion_ready(entity, swap.sub),
                };
                Some(shown)
            }
        }
    }

    /// Whether `entity` is hidden inside an Infest host and should expose only `CONSUME` on its
    /// own native bar (replacing `INFEST` and hiding its other abilities while inside).
    pub(super) fn bar_isolates_infest_consume(&self, entity: Entity, book: &AbilityBook) -> bool {
        self.has_effect(entity, EffectId::INFEST)
            && book.slots.iter().any(|held| held.id == AbilityId::INFEST)
            && book
                .slots
                .iter()
                .any(|held| held.id == AbilityId::CONSUME && held.level > 0)
    }

    fn bar_when_holds(&self, entity: Entity, sub: AbilityId, when: BarWhen) -> bool {
        match when {
            BarWhen::Wears(effect) => self.has_effect(entity, effect),
            BarWhen::WearsWithUpgrade(effect, upgrade) => {
                self.bar_has_upgrade(entity, upgrade) && self.has_effect(entity, effect)
            }
            BarWhen::CompanionReady => self.companion_ready(entity, sub),
        }
    }

    fn bar_has_upgrade(&self, entity: Entity, upgrade: HeroUpgrade) -> bool {
        match upgrade {
            HeroUpgrade::Scepter => self.has_scepter(entity),
            HeroUpgrade::Shard => self.has_shard(entity),
            HeroUpgrade::MoonShard => false,
        }
    }
}
