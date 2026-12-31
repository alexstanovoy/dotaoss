//! Every health gain uses the same restoration factors and post-cap redirection.

use dotaoss_core::ModifierKind;
use dotaoss_proto::{AbilityId, EffectId, Fixed, Inflictor, ItemId};

use crate::game::{
    Entity, Health, Modifier, ModifierRuntime, Modifiers, Restoration, Stats, Table, World,
};

/// A requested restoration after the two restoration channels, before the recipient's HP cap.
pub struct Gain {
    pub amount: Fixed,
    pub redirected: Fixed,
}

pub enum Effect {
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
pub struct Changes {
    pub receiver: bool,
    pub source: bool,
}

impl Changes {
    pub fn of(on_it: Option<&Modifiers>) -> Self {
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

    pub fn note(&mut self, kind: ModifierKind) {
        let ModifierKind::ItemBuff { item, index, .. } = kind else {
            return;
        };
        let Some(def) = dotaoss_core::item_def(item) else {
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
pub fn effect(held: &Modifier, modifiers: &crate::game::ModifierTable) -> Option<Effect> {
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

/// What comes of `requested` health along `factors`: the same pair drives immediate healing and
/// displayed and applied regeneration. A loss of health is not a restoration, and takes no factor.
pub fn gain(requested: Fixed, factors: Restoration) -> Gain {
    if requested <= Fixed::ZERO {
        return Gain {
            amount: requested,
            redirected: Fixed::ZERO,
        };
    }
    Gain {
        amount: super::bubble::restored(requested, factors.kept_bp),
        redirected: super::bubble::restored(requested, factors.redirected_bp),
    }
}

/// A heal raised by its healer's outgoing heal amplification. Outgoing Heal Amp sources stack
/// additively (Dota 7.39/7.41), and Io's Equilibrium raises the heals Io gives himself as well as
/// those he gives allies (Dota 7.42a, build 6997: Mekansm takes Io from 400 to 692), so the
/// recipient does not matter.
pub fn outgoing_heal(
    source: Option<Entity>,
    _recipient: Entity,
    amount: Fixed,
    stats: &Table<Stats>,
) -> Fixed {
    match source.and_then(|source| stats.get(source)) {
        Some(stat) if amount > Fixed::ZERO => {
            let factor = stat
                .outgoing_heal_bp
                .saturating_add(stat.outgoing_ally_heal_amp_bp);
            super::bubble::restored(amount, factor)
        }
        _ => amount,
    }
}

/// How a heal reaches its recipient: whose outgoing amplification raises it, which of the
/// recipient's own factors scale it, and whether a pending Tether or False Promise holds it.
#[derive(Clone, Copy)]
pub struct HealRoute {
    /// The healer whose outgoing heal amplification raises the heal.
    pub outgoing: Option<Entity>,
    pub scaling: Scaling,
    pub pending: Pending,
    /// The item the heal comes from: its own restoration redirect does not collect it.
    pub origin: Option<ItemId>,
}

/// The recipient's factors that scale a heal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scaling {
    /// Incoming heal amplification, then Health Restoration.
    Heal,
    /// Health Restoration alone: lifesteal is not a heal to amplify.
    Restoration,
    /// None: a settled False Promise's ledger holds heals scaled when they came. A recipient
    /// that cannot be restored still takes nothing.
    Settled,
}

/// What a pending Tether or False Promise does with a heal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    /// Tether shares it and False Promise holds it.
    Ordinary,
    /// Natural regeneration: Tether shares it, and False Promise intercepts each whole HP crossed.
    Regen,
    /// Tether's own share: Tether does not share it again.
    WithoutTether,
    /// False Promise's settlement: the promise holds nothing more.
    PromiseSettlement,
}

impl HealRoute {
    /// A heal `source` gives, or one from nobody.
    pub const fn heal(source: Option<Entity>, origin: Option<ItemId>) -> Self {
        Self {
            outgoing: source,
            scaling: Scaling::Heal,
            pending: Pending::Ordinary,
            origin,
        }
    }
}

/// Restores `requested` health to `target` along `route`; the health gained.
pub fn heal(
    target: Entity,
    requested: Fixed,
    route: HealRoute,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    let requested = outgoing_heal(route.outgoing, target, requested, stats);
    let Some(stat) = stats.get(target) else {
        return Fixed::ZERO;
    };
    let scaled = match route.scaling {
        Scaling::Heal => gain(requested, stat.heal_restoration),
        Scaling::Restoration => gain(requested, stat.restoration),
        Scaling::Settled if stat.restoration.kept_bp == 0 => return Fixed::ZERO,
        Scaling::Settled => Gain {
            amount: requested,
            redirected: Fixed::ZERO,
        },
    };
    heal_scaled_inner(
        target,
        scaled,
        route.origin,
        route.pending,
        stats,
        health,
        modifiers,
    )
}

pub fn heal_from(
    source: Option<Entity>,
    target: Entity,
    amount: Fixed,
    origin: Option<ItemId>,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    let route = HealRoute::heal(source, origin);
    heal(target, amount, route, stats, health, modifiers)
}

/// Lifesteal (physical, spell, and flat on-attack lifesteal): governed solely by Health
/// Restoration ([`Stats::restoration`]), NOT by Outgoing or Incoming Heal Amplification (Holy Locket).
pub fn lifesteal(
    target: Entity,
    requested: Fixed,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    let route = HealRoute {
        scaling: Scaling::Restoration,
        ..HealRoute::heal(None, None)
    };
    heal(target, requested, route, stats, health, modifiers)
}

impl World {
    pub fn restore_mana(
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

    pub fn restore_mana_from_ability(
        &mut self,
        source: Entity,
        target: Entity,
        ability: AbilityId,
        amount: Fixed,
    ) {
        self.restore_mana(target, amount, Some((source, Inflictor::Ability(ability))));
    }

    pub fn restore_mana_via(&mut self, target: Entity, amount: Fixed, route: ManaRestore) -> Fixed {
        if amount <= Fixed::ZERO
            || !self.alive(target)
            || (!self.is_debuff_immune(target)
                && self.has_effect(target, EffectId::EMPOWERED_MANA_BREAK_DEBUFF))
        {
            return Fixed::ZERO;
        }
        let mana_amp_pct: i32 = if matches!(route, ManaRestore::Ordinary) {
            self.modifiers.get(target).map_or(0, |mods| {
                mods.active()
                    .map(|held| match held.kind {
                        ModifierKind::GhostShroud { heal_bonus_pct, .. } => {
                            i32::from(heal_bonus_pct)
                        }
                        _ => 0,
                    })
                    .sum()
            })
        } else {
            0
        };
        let amount = if mana_amp_pct != 0 {
            amount.scale_pct(100_i32.saturating_add(mana_amp_pct).max(0))
        } else {
            amount
        };
        let (Some(stats), Some(pool)) = (self.stats.get(target), self.mana.get_mut(target)) else {
            return Fixed::ZERO;
        };
        match route {
            ManaRestore::Ordinary => pool.restore(amount, stats.max_mana),
            ManaRestore::Tether => pool.restore_without_tether(amount, stats.max_mana),
            ManaRestore::Temporary => pool.restore_without_tether(amount, Fixed::MAX),
        }
    }

    /// The room in the maximum that the temporary mana `given` just now needs for itself, if any: so
    /// much of it as stands past the lasting maximum and past what is left there of earlier grants.
    /// The room of theirs that was spent goes with them, and this mana stays.
    pub fn room_for_temporary_mana(&self, target: Entity, given: Fixed) -> Option<Fixed> {
        let (stats, pool) = (self.stats.get(target)?, self.mana.get(target)?);
        let earlier = self.modifiers.get(target).map_or(Fixed::ZERO, |on_it| {
            on_it
                .active()
                .filter_map(
                    |held| match (held.kind, self.modifiers.extra(held).runtime) {
                        (
                            ModifierKind::ItemBuff { amount, .. },
                            Some(ModifierRuntime::ManaRoom(room)),
                        ) => Some(room.min(Fixed::from_int(amount))),
                        _ => None,
                    },
                )
                .fold(Fixed::ZERO, |sum, room| sum + room)
        });
        let past = pool.mana - stats.lasting_max_mana() - earlier;
        Some(past.min(given)).filter(|room| *room > Fixed::ZERO)
    }
}

pub enum ManaRestore {
    Ordinary,
    Tether,
    Temporary,
}

/// Tether's share of what its caster was healed, which Tether does not share again.
pub fn heal_no_tether(
    target: Entity,
    requested: Fixed,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    modifiers: &mut crate::game::ModifierTable,
) -> Fixed {
    let route = HealRoute {
        pending: Pending::WithoutTether,
        ..HealRoute::heal(None, None)
    };
    heal(target, requested, route, stats, health, modifiers)
}

/// Dota emits the diverted amount after applying the HP cap, proportioned by actual gain.
pub fn heal_scaled(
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
        Pending::Regen,
        stats,
        health,
        modifiers,
    )
}

fn heal_scaled_inner(
    target: Entity,
    gain: Gain,
    origin: Option<ItemId>,
    pending: Pending,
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
    let before = pool.hp;
    // Pending Tether changes neither derived stats nor carrier membership; False Promise regen
    // advances `pool.hp`'s fractional accumulator, so mark health changed whenever `pool.hp` moves.
    if gain.amount > Fixed::ZERO {
        if matches!(pending, Pending::Ordinary | Pending::Regen)
            && let Some(shared) = modifiers.tether_restoration(target, true)
        {
            shared.raw = shared.raw.saturating_add(gain.amount.raw);
        }
        if bank_promise_heal(target, gain.amount, pending, stat.max_hp, pool, modifiers) {
            if pool.hp != before {
                health.mark_changed(target);
            }
            return Fixed::ZERO;
        }
    }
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

/// Defers `amount` into an active False Promise ledger. Natural regeneration keeps advancing
/// `pool.hp`'s fractional accumulator while banking each whole HP point crossed (matching live
/// Dota's whole-HP regen ticks under False Promise); explicit heals bank their exact amount.
fn bank_promise_heal(
    target: Entity,
    amount: Fixed,
    pending: Pending,
    max_hp: Fixed,
    pool: &mut Health,
    modifiers: &mut crate::game::ModifierTable,
) -> bool {
    if pending == Pending::PromiseSettlement {
        return false;
    }
    let Some(ledger) = modifiers.promise_ledger(target) else {
        return false;
    };
    if pending == Pending::Regen && pool.hp.to_int() < max_hp.to_int() {
        let whole = pool.hp.to_int();
        let acc = (pool.hp - Fixed::from_int(whole)) + amount;
        let crossed = acc.to_int();
        // Keep a living sub-1 HP unit above zero if banking crosses onto an exact whole point.
        pool.hp = (Fixed::from_int(whole) + (acc - Fixed::from_int(crossed))).max(Fixed { raw: 1 });
        if crossed > 0 {
            ledger.healing = ledger
                .healing
                .saturating_add(i64::from(Fixed::from_int(crossed).raw));
        }
    } else {
        ledger.healing = ledger.healing.saturating_add(i64::from(amount.raw));
    }
    true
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
        && let Some(collector) = on_it.iter_mut().find(|held| held.ticks_left != Some(0)
            && matches!(held.kind, ModifierKind::ItemBuff { item: held_item, index: held_index, .. }
                if held_item == item && held_index == index))
        && let ModifierKind::ItemBuff { amount: pending, .. } = &mut collector.kind {
        *pending = (i64::from(*pending) + amount).clamp(0, i64::from(i32::MAX)) as i32;
    }
}

impl World {
    pub fn heal_from_ability(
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

    pub fn refresh_restoration(&mut self, changed: Entity, changes: Changes) {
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

    pub fn collect_restoration(&mut self, entity: Entity, item: ItemId, amount: i32) {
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
