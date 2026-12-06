//! Every health gain uses the same restoration factors and post-cap redirection.

use bota_core::ModifierKind;
use bota_proto::{AbilityId, EffectId, Fixed, Inflictor, ItemId};

use crate::game::{Entity, Health, Modifier, Modifiers, Stats, Table, World};

/// A requested restoration after the two restoration channels, before the recipient's HP cap.
pub(crate) struct Gain {
    pub amount: Fixed,
    pub redirected: Fixed,
}

pub(crate) enum Effect {
    Cut(i32),
    Redirect {
        source: Entity,
        item: ItemId,
        collector: u8,
        pct: i32,
    },
}

/// Derived receiver stats depend on both their own template and their source's active modifier.
#[derive(Clone, Copy, Default)]
pub(crate) struct Changes {
    pub receiver: bool,
    pub source: bool,
}

impl Changes {
    pub(crate) fn of(on_it: Option<&Modifiers>) -> Self {
        Self {
            receiver: on_it.is_some_and(|on_it| {
                on_it.active().any(|held| {
                    crate::game::checked_item_modifier(held.kind)
                        .is_some_and(|template| template.restoration.is_some())
                })
            }),
            source: false,
        }
    }

    pub(crate) fn note(&mut self, kind: ModifierKind) {
        let ModifierKind::ItemBuff { item, index, .. } = kind else {
            return;
        };
        let Some(def) = bota_core::item_def(item) else {
            return;
        };
        self.receiver |= def
            .modifiers
            .get(usize::from(index))
            .is_some_and(|modifier| modifier.restoration.is_some());
        self.source |= def.modifiers.iter().any(|template| {
            template
                .restoration
                .is_some_and(|aura| aura.active == index)
        });
    }
}

/// The receiver callback reads its source's current active state, including during aura linger.
pub(crate) fn effect(held: &Modifier, modifiers: &crate::game::ModifierTable) -> Option<Effect> {
    let ModifierKind::ItemBuff { item, .. } = held.kind else {
        return None;
    };
    let restoration = crate::game::checked_item_modifier(held.kind)?.restoration?;
    let source = held.source?;
    let active = modifiers.get(source).is_some_and(|on_it| {
        on_it.active().any(|active| {
            matches!(active.kind, ModifierKind::ItemBuff { item: active_item, index, .. }
            if active_item == item && index == restoration.active)
        })
    });
    Some(if active {
        Effect::Redirect {
            source,
            item,
            collector: restoration.active,
            pct: restoration.active_redirect_pct,
        }
    } else {
        Effect::Cut(restoration.passive_cut_pct)
    })
}

/// The same factor pair drives immediate healing and displayed/applied regeneration.
pub(crate) fn gain(requested: Fixed, stats: &Stats) -> Gain {
    Gain {
        amount: if requested > Fixed::ZERO {
            super::bubble::restored(requested, stats.restoration_bp)
        } else {
            requested
        },
        redirected: if requested > Fixed::ZERO {
            super::bubble::restored(requested, stats.restoration_redirect_bp)
        } else {
            Fixed::ZERO
        },
    }
}

pub(crate) fn outgoing_heal(
    source: Option<Entity>,
    target: Entity,
    amount: Fixed,
    stats: &Table<Stats>,
) -> Fixed {
    if let Some(stat) = source.and_then(|source| stats.get(source))
        && amount > Fixed::ZERO
    {
        // Dota 7.39/7.41: Outgoing Heal Amp sources stack additively.
        let mut factor = stat.outgoing_heal_bp;
        if source != Some(target) {
            factor = factor.saturating_add(stat.outgoing_ally_heal_amp_bp);
        }
        super::bubble::restored(amount, factor)
    } else {
        amount
    }
}

pub(crate) fn heal_from(
    source: Option<Entity>,
    target: Entity,
    amount: Fixed,
    origin: Option<ItemId>,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    heal_via(
        target,
        outgoing_heal(source, target, amount, stats),
        origin,
        RestoreRoute::Ordinary,
        stats,
        health,
        modifiers,
    )
}

/// Lifesteal (physical, spell, and flat on-attack lifesteal): governed solely by Health
/// Restoration (`restoration_bp`), NOT by Outgoing or Incoming Heal Amplification (Holy Locket).
pub(crate) fn lifesteal(
    target: Entity,
    requested: Fixed,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    let Some(stat) = stats.get(target) else {
        return Fixed::ZERO;
    };
    heal_scaled(
        target,
        gain(requested, stat),
        None,
        stats,
        health,
        modifiers,
    )
}

impl World {
    pub(crate) fn restore_mana(
        &mut self,
        target: Entity,
        amount: Fixed,
        source: Option<(Entity, Inflictor)>,
    ) -> Fixed {
        let amount = if let Some((caster, Inflictor::Ability(ability))) = source {
            Fixed {
                raw: self
                    .cast_origin_for(Some(caster), Some(ability))
                    .scale(i64::from(amount.raw)) as i32,
            }
        } else {
            amount
        };
        let restored = self.restore_mana_via(target, amount, ManaRestore::Ordinary);
        if let Some(source) = source {
            self.tell_healed(source, target, 0, restored.to_int());
        }
        restored
    }

    pub(super) fn restore_mana_from_ability(
        &mut self,
        source: Entity,
        target: Entity,
        ability: AbilityId,
        amount: Fixed,
    ) {
        self.restore_mana(target, amount, Some((source, Inflictor::Ability(ability))));
    }

    pub(super) fn restore_mana_via(
        &mut self,
        target: Entity,
        amount: Fixed,
        route: ManaRestore,
    ) -> Fixed {
        if amount <= Fixed::ZERO
            || !self.alive(target)
            || (!self.is_debuff_immune(target)
                && self.has_effect(target, EffectId::EMPOWERED_MANA_BREAK_DEBUFF))
        {
            return Fixed::ZERO;
        }
        let (Some(stats), Some(pool)) = (self.stats.get(target), self.mana.get_mut(target)) else {
            return Fixed::ZERO;
        };
        match route {
            ManaRestore::Ordinary => pool.restore(amount, stats.max_mana),
            ManaRestore::Tether => pool.restore_without_tether(amount, stats.max_mana),
            ManaRestore::Temporary => pool.restore_without_tether(amount, Fixed::MAX),
        }
    }
}

pub(super) enum ManaRestore {
    Ordinary,
    Tether,
    Temporary,
}

pub(crate) fn heal_no_tether(
    target: Entity,
    requested: Fixed,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    heal_via(
        target,
        requested,
        None,
        RestoreRoute::WithoutTether,
        stats,
        health,
        modifiers,
    )
}

fn heal_via(
    target: Entity,
    requested: Fixed,
    origin: Option<ItemId>,
    route: RestoreRoute,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    let Some(stat) = stats.get(target) else {
        return Fixed::ZERO;
    };
    let scaled = if let Some(heal_bp) = stat.heal_restoration_bp {
        if requested > Fixed::ZERO {
            let redirected = if stat.restoration_redirect_bp > 0 && stat.restoration_bp > 0 {
                let total_bp = stat.restoration_bp + stat.restoration_redirect_bp;
                let heal_redirect_bp = (i64::from(heal_bp)
                    * i64::from(stat.restoration_redirect_bp)
                    / i64::from(stat.restoration_bp))
                .clamp(0, i64::from(total_bp)) as i32;
                super::bubble::restored(requested, heal_redirect_bp)
            } else {
                Fixed::ZERO
            };
            Gain {
                amount: super::bubble::restored(requested, heal_bp),
                redirected,
            }
        } else {
            Gain {
                amount: requested,
                redirected: Fixed::ZERO,
            }
        }
    } else {
        let requested = if requested > Fixed::ZERO {
            super::bubble::restored(requested, stat.incoming_heal_bp)
        } else {
            requested
        };
        gain(requested, stat)
    };
    heal_scaled_inner(target, scaled, origin, route, stats, health, modifiers)
}

/// Dota emits the diverted amount after applying the HP cap, proportioned by actual gain.
pub(crate) fn heal_scaled(
    target: Entity,
    gain: Gain,
    origin: Option<ItemId>,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    heal_scaled_inner(
        target,
        gain,
        origin,
        RestoreRoute::Ordinary,
        stats,
        health,
        modifiers,
    )
}

pub(super) fn settle_promise_healing(
    target: Entity,
    healing: Fixed,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    if stats
        .get(target)
        .is_none_or(|stat| stat.restoration_bp == 0)
    {
        return Fixed::ZERO;
    }
    heal_scaled_inner(
        target,
        Gain {
            amount: healing,
            redirected: Fixed::ZERO,
        },
        None,
        RestoreRoute::PromiseSettlement,
        stats,
        health,
        modifiers,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RestoreRoute {
    Ordinary,
    WithoutTether,
    PromiseSettlement,
}

fn heal_scaled_inner(
    target: Entity,
    gain: Gain,
    origin: Option<ItemId>,
    route: RestoreRoute,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    let (Some(stat), Some(pool)) = (stats.get(target), health.get_mut_untracked(target)) else {
        return Fixed::ZERO;
    };
    if pool.hp <= Fixed::ZERO {
        return Fixed::ZERO;
    }
    // Pending Tether and False Promise healing changes neither derived stats nor carrier membership.
    if gain.amount > Fixed::ZERO {
        if route == RestoreRoute::Ordinary
            && let Some(pending) = modifiers.tether_restoration(target, true)
        {
            pending.raw = pending.raw.saturating_add(gain.amount.raw);
        }
        if route != RestoreRoute::PromiseSettlement
            && let Some(ledger) = modifiers.promise_ledger(target)
        {
            ledger.healing = ledger.healing.saturating_add(i64::from(gain.amount.raw));
            return Fixed::ZERO;
        }
    }
    let before = pool.hp;
    // Regeneration/restoration never kills and never leaves a living unit at or below zero HP
    // (negative item regen such as Nimble floors at 1 HP, matching health-cost clamping).
    let floor = i64::from(Fixed::ONE.raw.min(before.raw));
    pool.hp = Fixed {
        raw: (i64::from(before.raw) + i64::from(gain.amount.raw))
            .min(i64::from(stat.max_hp.raw))
            .max(floor)
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    };
    let gained = pool.hp - before;
    if gained != Fixed::ZERO {
        health.mark_changed(target);
    }
    if gained > Fixed::ZERO && gain.amount > Fixed::ZERO && gain.redirected > Fixed::ZERO {
        let diverted =
            i64::from(gain.redirected.raw) * i64::from(gained.raw) / i64::from(gain.amount.raw);
        credit(
            target,
            diverted,
            origin,
            stat.spell_immune,
            health,
            modifiers,
        );
    }
    gained
}

fn credit(
    target: Entity,
    amount: i64,
    origin: Option<ItemId>,
    spell_immune: bool,
    health: &Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) {
    let destination = modifiers.get(target).and_then(|on_it| {
        on_it.active().find_map(|held| {
            if !super::support::item_works(held.kind, spell_immune) {
                return None;
            }
            match effect(held, modifiers)? {
                Effect::Redirect {
                    source,
                    item,
                    collector,
                    ..
                } => Some((source, item, collector)),
                Effect::Cut(_) => None,
            }
        })
    });
    let Some((source, item, index)) = destination else {
        return;
    };
    // The native receiver excludes healing originating from this same item, preventing feedback.
    if origin == Some(item) || health.get(source).is_none_or(|pool| pool.hp <= Fixed::ZERO) {
        return;
    }
    if let Some(on_it) = modifiers.get_mut(source)
        && let Some(collector) = on_it.0.iter_mut().find(|held| held.ticks_left != Some(0)
            && matches!(held.kind, ModifierKind::ItemBuff { item: held_item, index: held_index, .. }
                if held_item == item && held_index == index))
        && let ModifierKind::ItemBuff { amount: pending, .. } = &mut collector.kind {
        *pending = (i64::from(*pending) + amount).clamp(0, i64::from(i32::MAX)) as i32;
    }
}

impl World {
    pub(crate) fn heal_from_ability(
        &mut self,
        source: Entity,
        target: Entity,
        ability: AbilityId,
        amount: Fixed,
    ) -> Fixed {
        let amount = Fixed {
            raw: self
                .cast_origin_for(Some(source), Some(ability))
                .scale(i64::from(amount.raw)) as i32,
        };
        if amount <= Fixed::ZERO {
            return Fixed::ZERO;
        }
        let healed = heal_from(
            Some(source),
            target,
            amount,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        self.tell_healed(
            (source, Inflictor::Ability(ability)),
            target,
            healed.to_int().max(0),
            0,
        );
        healed
    }

    pub(crate) fn refresh_restoration(&mut self, changed: Entity, changes: Changes) {
        if changes.receiver && self.alive(changed) {
            self.ensure_stats(changed);
        }
        if !changes.source {
            return;
        }
        let receivers: Vec<_> = self
            .entities
            .iter()
            .filter(|&target| {
                self.alive(target)
                    && self.modifiers.get(target).is_some_and(|on_it| {
                        on_it.active().any(|held| {
                            held.source == Some(changed)
                                && crate::game::checked_item_modifier(held.kind)
                                    .is_some_and(|template| template.restoration.is_some())
                        })
                    })
            })
            .collect();
        for target in receivers {
            self.ensure_stats(target);
        }
    }

    pub(crate) fn collect_restoration(&mut self, entity: Entity, item: ItemId, amount: i32) {
        let healed = heal_from(
            None,
            entity,
            Fixed { raw: amount },
            Some(item),
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        self.tell_healed((entity, Inflictor::Item(item)), entity, healed.to_int(), 0);
    }
}
