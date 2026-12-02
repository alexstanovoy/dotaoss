//! Item debuffs, attack passives, and cooldowns shared across item families.

use bota_core::{
    Dispel as CoreDispel, ItemDef, ItemPotency, ModFlags, ModifierKind, OnAttack, PurgeSpec,
    SpellCastProc, StatDelta, UseSpec, item_def, rules,
};
use bota_proto::{DamageKind, EffectId, Fixed, Inflictor, ItemId, Target, UnitKind};

use super::movement::overwhelming_blink_beat;
use crate::game::{Dispel, DispelPower, Entity, Hit, Landed, Mana, Modifier, Table, World};

/// Decaying step percentage across `rate` equal buckets (e.g. `rate = 5` gives 100/80/60/40/20%).
pub(in crate::game::systems) fn decaying_step_pct(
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
pub(in crate::game::systems) fn apply_mana_burn(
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
    let burn =
        crate::game::systems::applied::mana_loss_after(Fixed::from_int(best_burn), loss_rate);
    let burned = burn.min(Fixed::from_int(pool.mana.to_int().max(0)));
    pool.mana -= burned;
    (i64::from(burned.raw) * i64::from(best_ratio_milli) / (1000 * i64::from(Fixed::ONE.raw)))
        as i32
}

/// Whether `laid` on `def` is gated by the item's passive cooldown (passive items only; active
/// items like Diffusal Blade / Disperser keep their cooldown for their active use).
pub(in crate::game::systems) const fn passive_attack_cooldown(def: &ItemDef) -> bool {
    def.aim.is_none() && def.cooldown > 0
}

/// Whether `potency` on `item` should trigger True Strike on this swing.
pub(in crate::game::systems) fn laid_has_true_strike(laid: &crate::game::Laid) -> bool {
    laid.items().any(|item| {
        item_def(item)
            .and_then(|def| def.on_attack)
            .is_some_and(|attack| attack.true_strike_on_proc)
    })
}

impl World {
    /// Instant unit-targeted nuke (`UseSpec::TargetNuke`, e.g. Dagon 1–5).
    pub(crate) fn use_target_nuke(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        reach: i32,
        (damage, kind, kills_illusions): (i32, DamageKind, bool),
    ) -> bool {
        let Some(on) = self.item_live_target(target) else {
            return false;
        };
        let Some(enemy) = self.item_enemies(user, on) else {
            return false;
        };
        if !enemy
            || (!self.unrestricted_cast_target() && !self.can_see_of(user, on))
            || !self.struck_by_area_spells(on)
            || self.is_spell_blocked(on, false)
            || (!self.unrestricted_cast_target() && !self.item_in_reach(user, on, reach))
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
    pub(in crate::game::systems) fn heal_target_nuke(&mut self, blow: &Landed) {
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
        let healed = crate::game::systems::restoration::heal_from(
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
        params: PurgeSpec,
    ) -> bool {
        let Some(on) = self.item_live_target(target) else {
            return false;
        };
        let (Some(&side), Some(&target_side)) = (self.team.get(user), self.team.get(on)) else {
            return false;
        };
        if !self.item_wave_c.reflecting
            && (!self.can_see_of(user, on) || !self.item_in_reach(user, on, reach))
        {
            return false;
        }
        if target_side == side {
            if !params.allow_ally || !self.struck_by_area_spells(on) {
                return false;
            }
            self.suppress_ally(user, on, item, params);
            if on != user {
                self.suppress_ally(user, user, item, params);
            }
            return true;
        }
        if !self.struck_by_area_spells(on) || self.is_spell_blocked(on, false) {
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
        params: PurgeSpec,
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
                && self.struck_by_area_spells(other)
                && (!enemies || !self.is_spell_blocked(other, false))
                && self.pos(other).is_some_and(|p| p.within(center, radius))
        }));
        reached
    }

    /// An allied Suppress: a basic dispel of the ally's debuffs and the decaying speed burst.
    fn suppress_ally(&mut self, user: Entity, ally: Entity, item: ItemId, params: PurgeSpec) {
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
        params: PurgeSpec,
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

    /// Grants Desolator Soul Stealer stacks on the Corruption caster's `ItemStack::charges`
    /// when an enemy hero dies while wearing Corruption (never to a non-attacking killer).
    pub(in crate::game::systems) fn on_death_soul_stealer(
        &mut self,
        fall: &crate::game::FallenBody,
        _credited_hero: Option<Entity>,
        _killer: Option<Entity>,
        _assists_mask: u16,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let fallen = fall.body;
        let Some(fallen_side) = self.team.get(fallen).copied() else {
            return;
        };
        let Some((debuff_item, Some(debuff_source), laid)) =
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
        let hero = self
            .illusion
            .get(debuff_source)
            .map_or(debuff_source, |i| i.owner());
        if self.team.get(hero).copied() == Some(fallen_side) || self.wears_illusion(hero) {
            return;
        }
        let gain = u8::try_from(laid.kill_stack_damage.max(0)).unwrap_or(0);
        let cap = u8::try_from(laid.max_stack_damage.clamp(0, i32::from(u8::MAX))).unwrap_or(0);
        if gain == 0 || cap == 0 {
            return;
        }
        let holder = self.owner.get(hero).copied();
        let updated = self.inventory.get_mut(hero).is_some_and(|bag| {
            bag.slots
                .iter_mut()
                .take(rules::INVENTORY_SLOTS)
                .flatten()
                .find(|stack| {
                    stack.id == debuff_item
                        && stack.mute == 0
                        && !crate::game::systems::gear::item_muted_for_foreign_owner(holder, stack)
                })
                .is_some_and(|stack| {
                    let next = stack.charges.saturating_add(gain).min(cap);
                    let grew = next > stack.charges;
                    stack.charges = next;
                    grew
                })
        });
        if updated {
            self.inventory.mark_changed(hero);
            self.ensure_stats(hero);
        }
    }
}

/// Checks whether `potency` is sufficient to apply or refresh a `LaidMagicResist` debuff.
pub(in crate::game::systems) fn accepts_mr_potency(
    worn: Option<ItemPotency>,
    incoming: ItemPotency,
) -> bool {
    worn.is_none_or(|p| incoming >= p)
}

impl World {
    /// grants `ECHO_SABRE_HASTE` (+490 AS) for the follow-up strike and starts cooldown.
    /// Echo Strike grants attack speed for the follow-up swing to a melee real hero.
    /// The movement slow is applied only in [`Self::on_attack_landed_echo_sabre`] when an attack lands.
    pub(crate) fn trigger_echo_strike(&mut self, attacker: Entity, target: Entity) {
        if let Some(mods) = self.modifiers.get_mut(attacker)
            && let Some(haste) = mods
                .0
                .iter_mut()
                .find(|m| m.kind.effect_id() == EffectId::ECHO_SABRE_HASTE)
        {
            // Keep active through this tick's `land_strikes` so the follow-up hit can apply slow,
            // then expire at the start of the next tick before another attack cycle advances.
            haste.ticks_left = Some(1);
            return;
        }
        if !self.is_non_illusion_hero(attacker)
            || self
                .stats
                .get(attacker)
                .is_none_or(|s| s.projectile_speed.is_some())
            || !self.proc_target(attacker, target)
        {
            return;
        }
        if self
            .item_wave_c
            .echo_cooldowns
            .iter()
            .any(|&(e, cd)| e == attacker && cd > 0)
        {
            return;
        }
        let Some((item, spec)) = self
            .proc_items(attacker)
            .find_map(|def| def.echo_strike.map(|spec| (def.id, spec)))
        else {
            return;
        };
        let cd = self.cooldown_after_rate(attacker, spec.cooldown_ticks);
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
        self.mirror_passive_item_cooldown(attacker, cd, |def| def.echo_strike.is_some());
        let haste = ModifierKind::StatMod {
            effect: EffectId::ECHO_SABRE_HASTE,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                attack_speed: 490,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.put_item_modifier(attacker, item, attacker, haste, 45);
        self.ensure_stats(attacker);
    }

    /// Applies Echo Sabre / Harpoon movement slow strictly on landed attacks (never on missed swings).
    pub(crate) fn on_attack_landed_echo_sabre(&mut self, attacker: Entity, target: Entity) {
        let item = self.modifiers.get(attacker).and_then(|mods| {
            mods.active().find_map(|m| {
                (m.kind.effect_id() == EffectId::ECHO_SABRE_HASTE)
                    .then_some(m.inflictor)
                    .flatten()
                    .and_then(|inf| match inf {
                        Inflictor::Item(id) => Some(id),
                        Inflictor::Ability(_) => None,
                    })
            })
        });
        let Some(item) = item else {
            return;
        };
        let Some(spec) = item_def(item).and_then(|def| def.echo_strike) else {
            return;
        };
        if !self.is_spell_blocked(target, false) {
            let kind = ModifierKind::EchoSabreSlow {
                slow_pct: spec.slow_pct,
                attack_slow: spec.attack_slow,
            };
            self.put_item_modifier(attacker, item, target, kind, spec.slow_ticks);
            self.ensure_stats(target);
        }
    }

    /// Passive Phylactery / Caduceus proc when a unit-targeted ability is cast on `target`.
    pub(crate) fn trigger_spell_cast_proc(
        &mut self,
        caster: Entity,
        ability: bota_proto::AbilityId,
        target: Target,
    ) {
        if self.item_wave_c.reflecting || !self.is_non_illusion_hero(caster) {
            return;
        }
        if !bota_core::ability_def(ability).is_some_and(|def| def.procs_magic_stick && !def.toggle)
        {
            return;
        }
        let Some(on) = self
            .item_unit_target(target)
            .filter(|&unit| self.living_unit(unit))
        else {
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
        let Some(enemy) = self.item_enemies(caster, on) else {
            return;
        };
        let best = self
            .proc_items(caster)
            .filter_map(|def| def.spell_cast_proc.map(|spec| (def.id, spec)))
            .max_by_key(|(_, spec)| spec.enemy_damage + spec.ally_heal);
        let Some((item, spec)) = best else { return };
        let (enemy_cd, ally_cd) = self
            .item_wave_c
            .spell_proc_cooldowns
            .iter()
            .find(|&&(entity, _, _)| entity == caster)
            .map_or((0, 0), |&(_, enemy, ally)| (enemy, ally));
        if enemy {
            if enemy_cd > 0 || spec.enemy_damage <= 0 || self.is_spell_blocked(on, false) {
                return;
            }
            let cd = self.cooldown_after_rate(caster, spec.enemy_cooldown);
            self.set_spell_proc_cd(caster, cd, ally_cd);
            self.mirror_passive_item_cooldown(caster, cd, |def| def.spell_cast_proc.is_some());
        } else {
            if ally_cd > 0 || spec.ally_heal <= 0 {
                return;
            }
            self.set_spell_proc_cd(
                caster,
                enemy_cd,
                self.cooldown_after_rate(caster, spec.ally_cooldown),
            );
        }
        self.apply_spell_proc(caster, item, on, spec, enemy);
    }

    fn proc_items(&self, holder: Entity) -> impl Iterator<Item = &'static bota_core::ItemDef> + '_ {
        self.active_item_stacks(holder).filter_map(|(_, stack)| {
            item_def(stack.id).filter(|def| def.aim.is_some() || stack.cooldown == 0)
        })
    }

    fn mirror_passive_item_cooldown(
        &mut self,
        holder: Entity,
        cd: u32,
        matches_proc: impl Fn(&bota_core::ItemDef) -> bool,
    ) {
        if cd > 0
            && let Some(bag) = self.inventory.get_mut(holder)
        {
            for stack in bag.every_stack_mut() {
                if item_def(stack.id).is_some_and(|def| def.aim.is_none() && matches_proc(def)) {
                    stack.cooldown = stack.cooldown.max(cd);
                }
            }
        }
    }

    pub(super) fn apply_spell_proc(
        &mut self,
        user: Entity,
        item: ItemId,
        on: Entity,
        spec: SpellCastProc,
        enemy: bool,
    ) {
        let (kind, ticks) = if enemy {
            self.push_item_magic_hit(user, item, on, spec.enemy_damage, self.item_magic_amp(user));
            if spec.enemy_slow_pct <= 0 {
                return;
            }
            (
                ModifierKind::CaduceusSlow {
                    effect: spec.enemy_effect,
                    slow_pct: spec.enemy_slow_pct,
                },
                spec.enemy_slow_ticks,
            )
        } else {
            if spec.ally_heal > 0 {
                self.mend(user, on, spec.ally_heal);
            }
            if spec.ally_haste_pct <= 0 {
                return;
            }
            (
                ModifierKind::CaduceusHaste {
                    move_pct: spec.ally_haste_pct,
                },
                spec.ally_haste_ticks,
            )
        };
        if ticks > 0 {
            self.put_item_modifier(user, item, on, kind, ticks);
            self.ensure_stats(on);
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

    /// Whether the carrier's proc family is still waiting, even if it moved to another slot.
    pub fn item_attack_proc_waiting(&self, carrier: Entity, group: ItemId) -> bool {
        self.item_wave_c
            .attack_proc_waits
            .iter()
            .any(|&(unit, key, until)| unit == carrier && key == group && until > self.tick)
    }

    /// Records a per-body wait for a verified proc family.
    pub fn start_item_attack_proc_wait(&mut self, carrier: Entity, group: ItemId, ticks: u32) {
        if !matches!(group, ItemId::MAELSTROM | ItemId::SKULL_BASHER)
            || !self.entities.contains(carrier)
        {
            return;
        }
        let until = self.tick.saturating_add(ticks);
        let waits = &mut self.item_wave_c.attack_proc_waits;
        if let Some((_, _, old)) = waits
            .iter_mut()
            .find(|(unit, key, _)| *unit == carrier && *key == group)
        {
            *old = (*old).max(until);
        } else if until > self.tick {
            waits.push((carrier, group, until));
        }
    }

    pub(crate) fn tick_item_effects(&mut self) {
        debug_assert!(
            !self.item_wave_c.reflecting,
            "reflecting re-entrancy guard must be false at tick boundary"
        );
        self.item_wave_c
            .attack_proc_waits
            .retain(|&(carrier, _, until)| until > self.tick && self.entities.contains(carrier));
        // 1. Tick passive cooldowns.
        self.item_wave_c.echo_cooldowns.retain_mut(|(_, cd)| {
            *cd = cd.saturating_sub(1);
            *cd > 0
        });
        self.item_wave_c
            .spell_proc_cooldowns
            .retain_mut(|(_, enemy, ally)| {
                *enemy = enemy.saturating_sub(1);
                *ally = ally.saturating_sub(1);
                *enemy > 0 || *ally > 0
            });

        if !self.item_wave_c.gem_scans.is_empty() {
            self.prune_gem_scans();
        }
        self.tick_dust_zones();
        self.tick_item_effects_damage();
    }

    fn tick_item_effects_damage(&mut self) {
        let entities = self.take_entity_snapshot();
        let mut dot_hits = Vec::new();

        for &entity in &entities {
            if !self.alive(entity) {
                continue;
            }
            let Some(mods) = self.modifiers.get_mut_untracked(entity) else {
                continue;
            };
            let mut stats_changed = false;
            for m in &mut mods.0 {
                let hit = |dmg, amp| (m.source, m.inflictor, entity, dmg, amp);
                match &mut m.kind {
                    ModifierKind::ItemInvis { fade_left, .. } if *fade_left > 0 => {
                        *fade_left = fade_left.saturating_sub(1);
                        stats_changed |= *fade_left == 0;
                    }
                    ModifierKind::OverwhelmingBlink {
                        total_dot,
                        ticks_total,
                        ticks_done,
                        damage_amp_bp,
                        ..
                    } => {
                        *ticks_done = ticks_done.saturating_add(1);
                        let damage = overwhelming_blink_beat(*total_dot, *ticks_total, *ticks_done);
                        if damage > 0 {
                            dot_hits.push(hit(damage, *damage_amp_bp));
                        }
                    }
                    _ => {}
                }
            }
            if stats_changed {
                self.modifiers.mark_changed(entity);
            }
        }
        self.recycle_entity_snapshot(entities);

        for (source, inflictor, target, dmg, amp_bp) in dot_hits {
            if let (Some(Inflictor::Item(item)), Some(caster)) = (inflictor, source) {
                self.push_item_magic_hit(caster, item, target, dmg, amp_bp);
            }
        }
    }
}
