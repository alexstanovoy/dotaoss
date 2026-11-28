//! Item Wave B runtime helpers: Dagon (`UseSpec::TargetNuke`), Diffusal/Disperser (`UseSpec::Purge`),
//! periodic `OnAttack` damage (Mage Slayer, Witch Blade, Parasma, Hydra's Breath), Mana Break,
//! decaying purge slow/haste steps, and Desolator Soul Stealer kill/assist stacks.

use bota_core::{ItemDef, ItemPotency, ModifierKind, OnAttack, UseSpec, item_def, kind_def, rules};
use bota_proto::{DamageKind, Fixed, Inflictor, ItemId, Target, UnitKind};

use crate::game::{Dispel, DispelPower, Entity, Hit, Landed, Mana, Modifier, Table, World};

/// Parameters for [`World::use_purge`].
#[derive(Clone, Copy)]
pub(crate) struct PurgeParams {
    pub enemy_ticks: u32,
    pub enemy_rate: u8,
    pub ally_ticks: u32,
    pub ally_speed_pct: i32,
    pub ally_rate: u8,
    pub allow_ally: bool,
    pub radius: i32,
}

/// Decaying step percentage across `rate` equal buckets (e.g. `rate = 5` gives 100/80/60/40/20%).
pub(super) fn decaying_step_pct(
    base_pct: i32,
    rate: u8,
    ticks_left: Option<u32>,
    ticks_total: Option<u32>,
) -> i32 {
    let steps = u32::from(rate.max(1));
    let total = ticks_total.unwrap_or(1).max(1);
    let left = ticks_left.unwrap_or(0).min(total);
    let elapsed = total.saturating_sub(left);
    let bucket = (elapsed.saturating_mul(steps) / total).min(steps.saturating_sub(1));
    let remaining_steps = steps - bucket;
    (i64::from(base_pct) * i64::from(remaining_steps) / i64::from(steps)) as i32
}

/// Applies Mana Break from any carried `OnAttack` item on `blow` (non-stacking: strongest burn
/// wins), subtracting burned mana from `target` and returning physical bonus damage.
pub(super) fn apply_mana_burn(
    blow: &Hit,
    struck_foe: bool,
    struck_kind: Option<UnitKind>,
    spell_immune: bool,
    mana: &mut Table<Mana>,
    loss_rate: i32,
) -> i32 {
    let mut best_burn = 0i32;
    let mut best_ratio_milli = 0i32;
    for item in blow.laid.items() {
        let Some(laid) = item_def(item).and_then(|def| def.on_attack) else {
            continue;
        };
        if laid.mana_burn <= 0 {
            continue;
        }
        if spell_immune && !laid.pierces_immunity {
            continue;
        }
        if !laid.affects.takes(struck_foe, struck_kind) {
            continue;
        }
        let burn = laid.mana_burn_at(blow.laid.potency);
        if burn > best_burn {
            best_burn = burn;
            best_ratio_milli = laid.damage_per_burn_milli;
        }
    }
    if best_burn <= 0 {
        return 0;
    }
    let Some(pool) = mana.get_mut(blow.target) else {
        return 0;
    };
    let burn = super::applied::mana_loss_after(Fixed::from_int(best_burn), loss_rate);
    let burned = burn.min(Fixed::from_int(pool.mana.to_int().max(0)));
    pool.mana -= burned;
    (i64::from(burned.raw) * i64::from(best_ratio_milli) / (1000 * i64::from(Fixed::ONE.raw)))
        as i32
}

/// Whether `laid` on `def` is gated by the item's passive cooldown (passive items only; active
/// items like Diffusal Blade / Disperser keep their cooldown for their active use).
pub(super) const fn passive_attack_cooldown(def: &ItemDef) -> bool {
    def.aim.is_none() && def.cooldown > 0
}

/// Whether `potency` on `item` should trigger True Strike on this swing.
pub(super) fn laid_has_true_strike(laid: &crate::game::Laid) -> bool {
    laid.items().any(|item| {
        item_def(item)
            .and_then(|def| def.on_attack)
            .is_some_and(|attack| attack.true_strike_on_proc)
    })
}

impl World {
    /// Instant unit-targeted nuke (`UseSpec::TargetNuke`, e.g. Dagon 1–5).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn use_target_nuke(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        reach: i32,
        damage: i32,
        kind: DamageKind,
        kills_illusions: bool,
        heal_pct: i32,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let (Some(side), Some(target_side), Some(unit_kind)) = (
            self.team.get(user).copied(),
            self.team.get(on).copied(),
            self.kind.get(on).copied(),
        ) else {
            return false;
        };
        if target_side == side
            || (!self.unrestricted_cast_target() && !self.can_see_of(user, on))
            || unit_kind == UnitKind::Courier
            || !kind_def(unit_kind).struck_by_area_spells
            || self.is_spell_blocked(on, false)
            || (!self.unrestricted_cast_target()
                && !self.within_reach(user, on, rules::units(reach)))
        {
            return false;
        }
        if self.check_item_spell_shield(user, on, item) {
            return true;
        }
        let inflictor = Inflictor::Item(item);
        if kills_illusions && self.kill_illusion(user, on, inflictor) {
            return true;
        }
        let _ = heal_pct;
        let amp_bp = self.outgoing_spell_amp_bp(Some(user), kind);
        self.hits.push_back(Hit::spell(
            Some(user),
            Some(inflictor),
            on,
            damage,
            kind,
            amp_bp,
        ));
        true
    }

    /// Heals the caster of a landed `UseSpec::TargetNuke` hit by `heal_pct`% of post-mitigation,
    /// non-overkill damage actually dealt (`blow.amount`), emitting `tell_healed`.
    pub(super) fn heal_target_nuke(&mut self, blow: &Landed) {
        let Some(Inflictor::Item(item)) = blow.inflictor else {
            return;
        };
        let Some(UseSpec::TargetNuke { heal_pct, .. }) = item_def(item).map(|def| def.effect)
        else {
            return;
        };
        let Some(by) = blow.source.filter(|&by| self.entities.contains(by)) else {
            return;
        };
        if heal_pct <= 0
            || blow.removal
            || blow.amount <= 0
            || self.team.get(by) == self.team.get(blow.target)
            || self.wears(blow.target, ModifierKind::Illusion)
            || !self.living_unit(by)
        {
            return;
        }
        let requested = (i64::from(blow.amount) * i64::from(heal_pct) / 100) as i32;
        if requested <= 0 {
            return;
        }
        let healed = super::restoration::heal_from(
            Some(by),
            by,
            Fixed::from_int(requested),
            Some(item),
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        let gained = healed.to_int();
        if gained > 0 {
            self.tell_healed((by, Inflictor::Item(item)), by, gained, 0);
        }
    }

    /// Diffusal Blade (`Inhibit`) / Disperser (`Suppress`) unit-targeted active.
    pub(crate) fn use_purge(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        reach: i32,
        params: PurgeParams,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let (Some(side), Some(target_side), Some(unit_kind)) = (
            self.team.get(user).copied(),
            self.team.get(on).copied(),
            self.kind.get(on).copied(),
        ) else {
            return false;
        };
        if !self.item_wave_c.reflecting
            && (!self.can_see_of(user, on) || !self.within_reach(user, on, rules::units(reach)))
        {
            return false;
        }
        if target_side == side {
            if !params.allow_ally
                || unit_kind == UnitKind::Courier
                || !kind_def(unit_kind).struck_by_area_spells
            {
                return false;
            }
            self.suppress_ally(user, on, item, params);
            if on != user {
                self.suppress_ally(user, user, item, params);
            }
            return true;
        }
        if unit_kind == UnitKind::Courier
            || !kind_def(unit_kind).struck_by_area_spells
            || self.is_spell_blocked(on, false)
        {
            return false;
        }
        if self.check_item_spell_shield(user, on, item) {
            return true;
        }
        self.purge_enemies(user, on, item, params, side);
        true
    }

    /// The units a purge cast on `on` reaches: `on`, and within the item's radius around it
    /// every other living unit of a team `sided` takes that area spells strike.
    fn purge_area(
        &self,
        user: Entity,
        on: Entity,
        params: PurgeParams,
        sided: impl Fn(bota_proto::Team) -> bool,
        enemies: bool,
    ) -> Vec<Entity> {
        let mut reached = vec![on];
        let center = self.pos(on);
        let aoe = (params.radius > 0).then(|| self.widened_of(user, params.radius));
        let (Some(center), Some(radius)) = (center, aoe) else {
            return reached;
        };
        reached.extend(self.entities.iter().filter(|&other| {
            other != on
                && self.alive(other)
                && self.team.get(other).is_some_and(|&t| sided(t))
                && self
                    .kind
                    .get(other)
                    .is_some_and(|&k| k != UnitKind::Courier && kind_def(k).struck_by_area_spells)
                && (!enemies || !self.is_spell_blocked(other, false))
                && self.pos(other).is_some_and(|p| p.within(center, radius))
        }));
        reached
    }

    /// An allied Suppress: a basic dispel of the ally's debuffs and the decaying speed burst.
    fn suppress_ally(&mut self, user: Entity, ally: Entity, item: ItemId, params: PurgeParams) {
        self.dispel(ally, Dispel::Debuffs, DispelPower::Basic);
        self.put_stat_modifier(
            ally,
            Modifier::new(
                ModifierKind::SuppressBuff {
                    speed_pct: params.ally_speed_pct,
                    rate: params.ally_rate,
                },
                Some(user),
                Some(Inflictor::Item(item)),
                Some(params.ally_ticks),
            ),
        );
    }

    /// An unblocked enemy cast: the decaying slow on every foe reached. Disperser also takes
    /// their buffs off and gives its wearer the allied package (build 6997: the target's Ghost
    /// Scepter and the wearer's Diffusal slow clear on the same tick, the wearer at 550).
    fn purge_enemies(
        &mut self,
        user: Entity,
        on: Entity,
        item: ItemId,
        params: PurgeParams,
        side: bota_proto::Team,
    ) {
        let suppress = params.allow_ally;
        for foe in self.purge_area(user, on, params, |t| t != side, true) {
            if suppress && !self.blocks_instant_effect(foe, false) {
                self.dispel(foe, Dispel::Buffs, DispelPower::Basic);
            }
            self.put_stat_modifier(
                foe,
                Modifier::new(
                    ModifierKind::PurgeSlow {
                        rate: params.enemy_rate,
                    },
                    Some(user),
                    Some(Inflictor::Item(item)),
                    Some(params.enemy_ticks),
                ),
            );
        }
        if suppress {
            self.suppress_ally(user, user, item, params);
        }
    }

    /// Periodic damage beat for an `OnAttack` debuff (`dps`, `max_hp_dps_milli`, or
    /// `int_dps_milli`), supporting both lethal magical damage and non-lethal HP removal.
    pub(crate) fn tick_laid_wave_b(
        &mut self,
        on: Entity,
        modifier: Modifier,
        laid: OnAttack,
        since: u32,
    ) {
        if laid.beat_ticks == 0 || !laid.has_periodic_damage() {
            return;
        }
        let since_then = self.tick.saturating_sub(since);
        if since_then == 0 || !since_then.is_multiple_of(laid.beat_ticks) {
            return;
        }
        let tps = i64::from(rules::TICKS_PER_SECOND);
        let beat = i64::from(laid.beat_ticks);
        let amount = if laid.int_dps_milli > 0 {
            let intel = modifier
                .source
                .and_then(|src| self.stats.get(src))
                .map_or(0, |st| st.attributes.intelligence.to_int().max(0));
            (i64::from(intel) * i64::from(laid.int_dps_milli) * beat / (1000 * tps)) as i32
        } else if laid.max_hp_dps_milli > 0 {
            let max_hp = self.stats.get(on).map_or(0, |st| st.max_hp.to_int().max(0));
            (i64::from(max_hp) * i64::from(laid.max_hp_dps_milli) * beat / (100_000 * tps)) as i32
        } else if laid.physical_dps {
            // Mage Slayer's 35 a second at half-second beats lands 18 a beat at 0 armor in
            // build 6997: the half point rounds up rather than off.
            ((2 * i64::from(laid.dps) * beat + tps) / (2 * tps)) as i32
        } else {
            (i64::from(laid.dps) * beat / tps) as i32
        };
        if amount <= 0 {
            return;
        }
        if laid.lethal_dps {
            let kind = if laid.physical_dps {
                DamageKind::Physical
            } else {
                DamageKind::Magical
            };
            if self.alive(on) {
                self.push_hit(modifier.source, on, amount, kind, modifier.inflictor);
            }
        } else if self.above_last_point(on) {
            self.push_sparing(
                modifier.source,
                on,
                amount,
                DamageKind::Magical,
                modifier.inflictor,
                true,
            );
        }
    }

    /// Grants Desolator Soul Stealer stacks when an enemy hero dies while wearing Corruption.
    pub(super) fn on_hero_death_item_wave_b(
        &mut self,
        fall: &crate::game::FallenBody,
        credited_hero: Option<Entity>,
        killer: Option<Entity>,
        assists_mask: u16,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let fallen = fall.body;
        let Some(fallen_side) = self.team.get(fallen).copied() else {
            return;
        };
        let Some((debuff_item, debuff_source, laid)) =
            self.modifiers.get(fallen).and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    ModifierKind::Laid { item, .. } => {
                        let attack = item_def(item)?.on_attack?;
                        (attack.kill_stack_damage > 0 || attack.assist_stack_damage > 0)
                            .then_some((item, held.source, attack))
                    }
                    _ => None,
                })
            })
        else {
            return;
        };
        let carriers: Vec<(Entity, i32)> = self
            .seats
            .iter()
            .filter_map(|seat| {
                let hero = seat.unit?;
                if self.team.get(hero).copied() == Some(fallen_side) || self.wears_illusion(hero) {
                    return None;
                }
                let carries = self
                    .active_item_stacks(hero)
                    .any(|(_, stack)| stack.id == debuff_item);
                if !carries {
                    return None;
                }
                let debuff_owner =
                    debuff_source.map(|src| self.illusion.get(src).map_or(src, |i| i.owner()));
                let is_killer = credited_hero == Some(hero) || killer == Some(hero);
                let assisted = (seat.slot.0 < 16
                    && (assists_mask & (1u16 << u32::from(seat.slot.0))) != 0)
                    || debuff_owner == Some(hero);
                let gain = if is_killer {
                    laid.kill_stack_damage
                } else if assisted {
                    laid.assist_stack_damage
                } else {
                    0
                };
                (gain > 0).then_some((hero, gain))
            })
            .collect();
        for (hero, gain) in carriers {
            self.add_desolator_souls(hero, gain, laid.max_stack_damage, debuff_item);
        }
    }

    /// Adds `gain` Soul Stealer damage to `hero`, up to `cap`.
    fn add_desolator_souls(&mut self, hero: Entity, gain: i32, cap: i32, debuff_item: ItemId) {
        let current = self.modifiers.get(hero).map_or(0, |mods| {
            mods.active()
                .find_map(|held| match held.kind {
                    ModifierKind::DesolatorSouls { damage } => Some(damage),
                    _ => None,
                })
                .unwrap_or(0)
        });
        let next = (current + gain).min(cap);
        if next > current {
            self.put_stat_modifier(
                hero,
                Modifier::new(
                    ModifierKind::DesolatorSouls { damage: next },
                    Some(hero),
                    Some(Inflictor::Item(debuff_item)),
                    None,
                ),
            );
        }
    }
}

/// Checks whether `potency` is sufficient to apply or refresh a `LaidMagicResist` debuff.
pub(super) fn accepts_mr_potency(worn: Option<ItemPotency>, incoming: ItemPotency) -> bool {
    worn.is_none_or(|p| incoming >= p)
}
