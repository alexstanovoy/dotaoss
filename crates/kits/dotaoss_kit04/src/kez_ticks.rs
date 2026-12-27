use crate::kits::{KezKit, KezKit2};
use dotaoss_core::heroes::kez::data as d;
use dotaoss_core::{Lv, ModFlags, ModifierKind, StatDelta};
use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::hitting::DamageBasis;
use dotaoss_sim::game::systems::kez_ticks::kez_debuff;
use dotaoss_sim::game::{
    Bleed, Impale, Landed, MAX_BLEEDS, MAX_RIPOSTES, MAX_RUSHES, Purpose, Radius, Riposte, Rush,
    World, push_bounded, retain_growing_state, wire_id,
};

#[dotaoss_derive::kit(KezTicksKit)]
impl World {
    #[inline(never)]
    pub fn tick_kez(&mut self) {
        self.tick_shodo_sai_parries();
        self.tick_echo_slashes();
        self.tick_bleeds();
        self.tick_impales();
        self.tick_raptor_dances();
        self.tick_veil_marks();
        self.tick_falcon_rushes();
    }

    /// Falcon Rush's lunge: a rushing Kez ordered to attack an enemy beyond his reach but
    /// within `rush_range` closes on it at `rush_speed`; past `break_range` he only walks.
    fn tick_falcon_rushes(&mut self) {
        let rushers = self.snapshot_carrier(Carrier::Effect(Ef::FALCON_RUSH), false);
        self.kez.rushes.retain(|rush| rushers.contains(&rush.owner));
        for &kez in rushers.iter() {
            let target = self.ordered_attack_target(kez);
            self.kez
                .rushes
                .retain(|rush| rush.owner != kez || Some(rush.target) == target);
            if let Some(target) = target {
                self.lunge_at(kez, target);
            }
        }
        self.recycle_entity_snapshot(rushers);
    }

    fn ordered_attack_target(&self, unit: Entity) -> Option<Entity> {
        match self.orders.get(unit)?.current {
            dotaoss_sim::game::UnitOrder::Attack { target, .. } => Some(target),
            _ => None,
        }
    }

    fn lunge_at(&mut self, kez: Entity, target: Entity) {
        let (Some(from), Some(to)) = (self.pos(kez), self.pos(target)) else {
            return;
        };
        if !self.alive(target) || !self.foes(kez, target) {
            self.kez.rushes.retain(|r| r.owner != kez);
            return;
        }
        if self.held(kez) || self.rooted(kez) {
            return;
        }
        let data = &d::KEZ_FALCON_RUSH_V;
        let level = dotaoss_core::Rank::learned(self.carried_level(kez, Ab::FALCON_RUSH))
            .map_or(0, dotaoss_core::Rank::index);
        let units = |value: &Lv| dotaoss_core::rules::units(self.lv_int(kez, value, level));
        let hulls = [kez, target].map(|unit| self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound));
        let reach =
            self.stats.get(kez).map_or(Fixed::ZERO, |s| s.attack_range) + hulls[0] + hulls[1];
        let rushing = self
            .kez
            .rushes
            .iter()
            .any(|r| r.owner == kez && r.target == target);
        let lunge = if rushing {
            units(&data.break_range)
        } else {
            units(&data.rush_range)
        };
        if from.within(to, reach) || !from.within(to, lunge + reach) {
            self.kez.rushes.retain(|r| r.owner != kez);
            return;
        }
        if !rushing {
            push_bounded(
                &mut self.kez.rushes,
                MAX_RUSHES,
                Rush { owner: kez, target },
            );
        }
        let step = Self::invoker_step(self.lv_int(kez, &data.rush_speed, level));
        let stop = dotaoss_core::move_towards(to, from, reach);
        if let Some(transform) = self.transform.get_mut(kez) {
            transform.step_to(dotaoss_core::clamp_to_map(dotaoss_core::move_towards(
                from, stop, step,
            )));
        }
        self.forget_walk(kez);
    }

    /// A parry that ran out hands its slot back to Shodo Sai.
    fn tick_shodo_sai_parries(&mut self) {
        let carriers = self.snapshot_carrier(Carrier::Ability(Ab::SWITCH_DISCIPLINE), false);
        for &kez in carriers.iter() {
            let parrying = self.has_effect(kez, Ef::SHODO_SAI_PARRY);
            if !parrying {
                self.kez.parries.retain(|parry| parry.owner != kez);
            }
            let Some(book) = self.abilities.get(kez) else {
                continue;
            };
            let cancel_shown = book.explicit_hud().is_some_and(|hud| {
                let at = book
                    .slots
                    .iter()
                    .position(|held| held.id == Ab::SHODO_SAI_PARRY_CANCEL);
                at.is_some_and(|at| hud.contains(&u8::try_from(at).ok()))
            });
            if cancel_shown && !parrying {
                self.show_parry_cancel(kez, false);
            }
        }
        self.recycle_entity_snapshot(carriers);
    }

    fn tick_echo_slashes(&mut self) {
        retain_growing_state!(self.kez.echoes, |echo| {
            echo.next_in = echo.next_in.saturating_sub(1);
            if echo.next_in > 0 {
                return true;
            }
            let level = dotaoss_core::Rank::learned(self.carried_level(echo.owner, Ab::ECHO_SLASH))
                .map_or(0, dotaoss_core::Rank::index);
            let base_damage = self.lv_int(echo.owner, &d::KEZ_ECHO_SLASH_V.echo_base_damage, level);
            self.strike_echo_line(echo, base_damage);
            echo.strikes_left = echo.strikes_left.saturating_sub(1);
            echo.next_in = echo.interval;
            echo.strikes_left > 0
        });
    }

    /// A bleed pays its pool off over what is left of it, a whole second at a time, and stops
    /// once its marker is dispelled.
    fn tick_bleeds(&mut self) {
        retain_growing_state!(self.kez.bleeds, |bleed| {
            if !self.has_effect(bleed.target, Ef::KAZURAI_BLEED) || !self.alive(bleed.target) {
                return false;
            }
            bleed.ticks_left = bleed.ticks_left.saturating_sub(1);
            bleed.next_in = bleed.next_in.saturating_sub(1);
            if bleed.next_in == 0 {
                bleed.next_in = dotaoss_core::rules::TICKS_PER_SECOND;
                let payments =
                    (bleed.ticks_left + 1).div_ceil(dotaoss_core::rules::TICKS_PER_SECOND);
                let paid = bleed
                    .pool
                    .mul_ratio(1, i32::try_from(payments).unwrap_or(i32::MAX));
                bleed.pool -= paid;
                self.bleed_hit(bleed.owner, bleed.target, paid);
            }
            bleed.ticks_left > 0 && bleed.pool > Fixed::ZERO
        });
    }

    fn tick_impales(&mut self) {
        retain_growing_state!(self.kez.impales, |impale| {
            if impale.out || !self.alive(impale.owner) || !self.alive(impale.target) {
                return false;
            }
            impale.ticks_left = impale.ticks_left.saturating_sub(1);
            if impale.ticks_left == 0 {
                impale.out = true;
                self.pull_katana_out(*impale);
            }
            true
        });
    }

    /// The katana comes out of its victim: a share of its bleed ruptures, no more than
    /// `max_stacks` of it, and the attack lands.
    fn pull_katana_out(&mut self, impale: Impale) {
        let Impale { owner, target, .. } = impale;
        let data = &d::KEZ_KAZURAI_KATANA_V;
        let level = usize::from(impale.level);
        let share = self.lv_int(owner, &data.bleed_as_rupture_pct, level);
        let most = Fixed::from_int(self.lv_int(owner, &data.max_stacks, level));
        if let Some(bleed) = self
            .kez
            .bleeds
            .iter_mut()
            .find(|bleed| bleed.owner == owner && bleed.target == target)
        {
            let ruptured = bleed.pool.scale_pct(share).min(most);
            bleed.pool -= ruptured;
            self.bleed_hit(owner, target, ruptured);
        }
        self.perform_instant_attack(dotaoss_sim::game::InstantAttackSpec {
            inflictor: Some(dotaoss_proto::Inflictor::Ability(Ab::KAZURAI_KATANA)),
            ..dotaoss_sim::game::InstantAttackSpec::with_procs(
                owner,
                target,
                dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::KAZURAI_KATANA),
            )
        });
    }

    /// The share of what a katana deals as it comes out that heals Kez.
    fn impale_lifesteal_pct(&self, blow: &Landed) -> i32 {
        let Some(impale) = self.kez.impales.iter().find(|impale| {
            impale.out && blow.source == Some(impale.owner) && blow.target == impale.target
        }) else {
            return 0;
        };
        let data = &d::KEZ_KAZURAI_KATANA_V;
        let level = usize::from(impale.level);
        let pct = self.lv_int(impale.owner, &data.lifesteal_pct, level);
        if self.is_hero(impale.target) {
            return pct;
        }
        pct * (100 - self.lv_int(impale.owner, &data.creep_lifesteal_reduction_pct, level)) / 100
    }

    pub fn run_raptor_dance_slash(
        &mut self,
        owner: Entity,
        interval: u32,
        radius: i32,
        damage: i32,
        milli_pct: i32,
    ) {
        self.lay_stat_mod(
            owner,
            ModifierKind::Marker {
                effect: Ef::RAPTOR_DANCE,
            },
            owner,
            Ab::RAPTOR_DANCE,
            interval + 1,
        );
        self.strike_raptor_dance(owner, radius, damage, milli_pct);
    }

    fn tick_raptor_dances(&mut self) {
        retain_growing_state!(self.kez.dances, |dance| {
            if !self.alive(dance.owner) {
                return false;
            }
            dance.next_in = dance.next_in.saturating_sub(1);
            if dance.next_in > 0 {
                return true;
            }
            self.run_raptor_dance_slash(
                dance.owner,
                dance.interval,
                dance.radius,
                dance.damage,
                dance.max_health_milli_pct,
            );
            dance.strikes_left = dance.strikes_left.saturating_sub(1);
            dance.next_in = dance.interval;
            dance.strikes_left > 0 && self.alive(dance.owner)
        });
    }

    /// One slash: a fixed damage attack on every enemy around Kez, its base damage plus a
    /// share of the target's max health.
    fn strike_raptor_dance(&mut self, owner: Entity, radius: i32, damage: i32, milli_pct: i32) {
        let Some(at) = self.pos(owner) else {
            return;
        };
        let victims = self.enemy_area_targets(owner, at, Radius::Widened(radius), true);
        for &victim in victims.iter() {
            let max_hp = self.stats.get(victim).map_or(0, |s| s.max_hp.to_int());
            let share = i64::from(max_hp) * i64::from(milli_pct) / 100_000;
            let mut slash = dotaoss_sim::game::systems::strike::InstantAttackSpec::with_procs(
                owner,
                victim,
                dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::RAPTOR_DANCE),
            );
            slash.damage_override = Some(damage.saturating_add(i32::try_from(share).unwrap_or(0)));
            slash.inflictor = Some(dotaoss_proto::Inflictor::Ability(Ab::RAPTOR_DANCE));
            slash.no_cleave = true;
            self.perform_instant_attack(slash);
        }
    }

    /// Raptor Dance heals for what its slashes took from heroes, less on illusions and nothing
    /// on creeps.
    fn raptor_lifesteal_pct(&self, owner: Entity, victim: Entity) -> i32 {
        let data = &d::KEZ_RAPTOR_DANCE_V;
        if self.is_non_illusion_hero(victim) {
            self.lv_int(owner, &data.lifesteal_pct, 0)
        } else if self.wears_illusion(victim) && self.is_hero(victim) {
            self.lv_int(owner, &data.illusion_lifesteal_pct, 0)
        } else {
            self.lv_int(owner, &data.lifesteal_from_creeps, 0)
        }
    }

    fn tick_veil_marks(&mut self) {
        retain_growing_state!(self.kez.veil_marks, |mark| {
            mark.land_in = mark.land_in.saturating_sub(1);
            if mark.land_in > 0 {
                return true;
            }
            if self.alive(mark.target) {
                self.mark_for_shodo_sai(mark.owner, mark.target, mark.mark_ticks);
                self.blind_with_ravens_veil(mark.owner, mark.target);
            }
            false
        });
    }

    /// Raven's Veil briefly takes away part of a marked hero's vision.
    fn blind_with_ravens_veil(&mut self, owner: Entity, target: Entity) {
        let level = dotaoss_core::Rank::learned(self.carried_level(owner, Ab::RAVENS_VEIL))
            .map_or(0, dotaoss_core::Rank::index);
        let ticks = self.lv_ticks(owner, &d::KEZ_RAVENS_VEIL_V.blind_duration, level);
        let blind = kez_debuff(Ef::RAVENS_VEIL_BLIND, StatDelta::ZERO, ModFlags::NONE);
        self.lay_mod(target, blind, owner, Ab::RAVENS_VEIL, ticks);
        self.ensure_stats(target);
    }

    pub fn mark_for_shodo_sai(&mut self, owner: Entity, target: Entity, ticks: u32) {
        let mark = ModifierKind::state(Ef::SHODO_SAI_MARK, ModFlags::NONE);
        self.lay_mod(target, mark, owner, Ab::SHODO_SAI, ticks);
    }
}

#[dotaoss_derive::kit(KezTicksKit2)]
impl World {
    /// What Kez's attacks and the attacks on a parrying Kez set off.
    #[inline(never)]
    pub fn on_damage_kez(&mut self, felt: &[Landed]) {
        let carried = [
            Carrier::Ability(Ab::SWITCH_DISCIPLINE),
            Carrier::Ability(Ab::KAZURAI_KATANA),
            Carrier::Ability(Ab::SHODO_SAI),
            Carrier::Ability(Ab::FALCON_RUSH),
            Carrier::Ability(Ab::RAPTOR_DANCE),
        ];
        if !self.has_carriers(&carried) {
            return;
        }
        let slash = Some(dotaoss_proto::Inflictor::Ability(Ab::RAPTOR_DANCE));
        let katana = Some(dotaoss_proto::Inflictor::Ability(Ab::KAZURAI_KATANA));
        let switch_inflictor = Some(dotaoss_proto::Inflictor::Ability(Ab::SWITCH_DISCIPLINE));
        for blow in felt.iter().filter(|blow| !blow.removal) {
            let Some(source) = blow.source else {
                continue;
            };
            if blow.amount > 0
                && (blow.attack || blow.spell)
                && self.foes(source, blow.target)
                && self.modifiers.get(source).is_some_and(|m| {
                    m.active().any(|h| {
                        h.kind.effect_id() == Ef::KEZ_KATANA_SWAP && h.inflictor == switch_inflictor
                    })
                })
            {
                self.remove_stat_modifiers_where(
                    source,
                    dotaoss_sim::game::RemovalReason::Consumed,
                    |h| {
                        h.kind.effect_id() == Ef::KEZ_KATANA_SWAP && h.inflictor == switch_inflictor
                    },
                );
            }
            if blow.inflictor == katana && blow.amount > 0 {
                let pct = self.impale_lifesteal_pct(blow);
                self.kez_heal(source, blow.health_lost.scale_pct(pct));
            }
            if !blow.attack {
                continue;
            }
            if blow.inflictor == slash && blow.amount > 0 {
                let pct = self.raptor_lifesteal_pct(source, blow.target);
                self.kez_heal(source, blow.health_lost.scale_pct(pct));
            }
            if blow.amount > 0 && self.alive(blow.target) {
                self.kez_attack_landed(source, blow);
            }
        }
    }

    fn kez_attack_landed(&mut self, kez: Entity, blow: &Landed) {
        let target = blow.target;
        let amount = blow.health_lost;
        if !self.foes(kez, target) {
            return;
        }
        let illusion = self.wears_illusion(kez);
        let falcon = Some(dotaoss_proto::Inflictor::Ability(Ab::FALCON_RUSH));
        if !illusion
            && blow.inflictor != falcon
            && self.has_effect(kez, Ef::FALCON_RUSH)
            && self.discipline_holds(kez, Ab::FALCON_RUSH)
        {
            let level = dotaoss_core::Rank::learned(self.carried_level(kez, Ab::FALCON_RUSH))
                .map_or(0, dotaoss_core::Rank::index);
            let echo_pct = self.lv_int(kez, &d::KEZ_FALCON_RUSH_V.base_echo_damage, level);
            let potency = blow
                .item_potency
                .scale(echo_pct * 100)
                .clamp(0, i32::from(u16::MAX));
            self.perform_instant_attack(dotaoss_sim::game::InstantAttackSpec {
                fixed_damage_override: Some(blow.dealt_damage.percent(echo_pct)),
                item_potency: Some(dotaoss_core::ItemPotency::from_bp(potency as u16)),
                inflictor: falcon,
                can_miss: false,
                ..dotaoss_sim::game::InstantAttackSpec::with_procs(
                    kez,
                    target,
                    dotaoss_core::Credit::from_option(falcon, dotaoss_core::Credit::Attack),
                )
            });
        }
        // In build 6997 the illusion's own attack also applies Katana's bleed.
        if self.discipline_holds(kez, Ab::KAZURAI_KATANA)
            && self.passive_active(kez, Ab::KAZURAI_KATANA)
        {
            self.add_bleed(kez, target, blow.amount(DamageBasis::AfterAmp).health());
        }
        if !illusion && self.discipline_holds(kez, Ab::SHODO_SAI) {
            self.shodo_sai_strike(kez, target, amount);
        }
    }

    /// Kazurai Katana: each attack has the target bleed a share of its damage, before armor, every
    /// second anew.
    fn add_bleed(&mut self, kez: Entity, target: Entity, amount: Fixed) {
        let data = &d::KEZ_KAZURAI_KATANA_V;
        let level = dotaoss_core::Rank::learned(self.carried_level(kez, Ab::KAZURAI_KATANA))
            .map_or(0, dotaoss_core::Rank::index);
        let pct_milli = self.lv(kez, &data.katana_bleed_attack_damage_pct, level).0;
        let lasts = self.lv_ticks(kez, &data.katana_bleed_duration, level);
        let seconds = i32::try_from(lasts / dotaoss_core::rules::TICKS_PER_SECOND).unwrap_or(0);
        let added = amount.mul_ratio(pct_milli * seconds, 100_000);
        match self
            .kez
            .bleeds
            .iter_mut()
            .find(|b| b.owner == kez && b.target == target)
        {
            Some(bleed) => {
                bleed.pool += added;
                bleed.ticks_left = lasts;
            }
            None => {
                push_bounded(
                    &mut self.kez.bleeds,
                    MAX_BLEEDS,
                    Bleed {
                        owner: kez,
                        target,
                        pool: added,
                        ticks_left: lasts,
                        next_in: dotaoss_core::rules::TICKS_PER_SECOND,
                    },
                );
            }
        }
        let marker = kez_debuff(Ef::KAZURAI_BLEED, StatDelta::ZERO, ModFlags::NONE);
        self.lay_mod(target, marker, kez, Ab::KAZURAI_KATANA, lasts);
    }

    /// Shodo Sai: an attack on a marked target crits and stuns, spending the mark; others may
    /// be marked.
    fn shodo_sai_strike(&mut self, kez: Entity, target: Entity, amount: Fixed) {
        let data = &d::KEZ_SHODO_SAI_V;
        let level = dotaoss_core::Rank::learned(self.carried_level(kez, Ab::SHODO_SAI))
            .map_or(0, dotaoss_core::Rank::index);
        if self.has_effect(target, Ef::SHODO_SAI_MARK) {
            self.remove_effect(
                target,
                dotaoss_sim::game::RemovalReason::Consumed,
                Ef::SHODO_SAI_MARK,
            );
            let riposte_crit = self.take_riposte(kez, target);
            let crit = self.lv_int(kez, &data.base_crit_pct, level) + riposte_crit;
            self.crit_on_landed_attack(kez, target, amount, crit);
            let bonus_stun = if riposte_crit > 0 {
                self.lv_ticks(kez, &data.parry_bonus_stun_duration, level)
            } else {
                0
            };
            let stun = self.lv_ticks(kez, &data.stun_duration, level) + bonus_stun;
            self.lay_mod(target, ModifierKind::Stunned, kez, Ab::SHODO_SAI, stun);
            self.ensure_stats(target);
            return;
        }
        let chance =
            u32::try_from(self.lv_int(kez, &data.sai_proc_vuln_chance, level)).unwrap_or(0);
        let mut rng = self
            .rng
            .for_unit_at_tick(Purpose::ShodoSai, wire_id(kez), self.tick);
        if rng.below(100) < chance {
            let crit = self.lv_int(kez, &data.base_crit_pct, level);
            self.crit_on_landed_attack(kez, target, amount, crit);
        }
    }

    /// The rest of a critical strike on an attack that already landed: what the crit adds to
    /// the paid damage, dealt as it is, neither mitigated again nor amplified as a spell.
    fn crit_on_landed_attack(&mut self, kez: Entity, target: Entity, paid: Fixed, crit_pct: i32) {
        let extra = paid.scale_pct((crit_pct - 100).max(0));
        if extra <= Fixed::ZERO {
            return;
        }
        let inflictor = Some(dotaoss_proto::Inflictor::Ability(Ab::SHODO_SAI));
        let mut hit = dotaoss_sim::game::Hit::spell_damage(
            Some(kez),
            dotaoss_core::Credit::from_option(inflictor, dotaoss_core::Credit::World),
            target,
            extra,
            DamageKind::Pure,
        )
        .unamplified();
        hit.spell = false;
        self.hits.push_back(hit);
    }

    /// Takes the attacks a parrying Kez faces from enemy heroes off the queue before they land:
    /// their damage and their effects never reach him, and each attacker is stunned and marked.
    pub fn parry_incoming_attacks(&mut self) {
        if self.hits.is_empty() || !self.has_carriers(&[Carrier::Effect(Ef::SHODO_SAI_PARRY)]) {
            return;
        }
        let mut at = 0;
        while at < self.hits.len() {
            let hit = self.hits[at];
            let parried = hit.attack
                && !hit.removal
                && hit
                    .source
                    .is_some_and(|attacker| self.parries(hit.target, attacker));
            match (parried, hit.source) {
                (true, Some(attacker)) => {
                    self.hits.remove(at);
                    self.riposte(hit.target, attacker);
                }
                _ => at += 1,
            }
        }
    }

    /// Whether parrying `kez` turns aside an attack from `attacker`: an enemy hero in front.
    fn parries(&self, kez: Entity, attacker: Entity) -> bool {
        let (Some(at), Some(from)) = (self.pos(kez), self.pos(attacker)) else {
            return false;
        };
        let Some(ahead) = self
            .kez
            .parries
            .iter()
            .find(|p| p.owner == kez)
            .map(|p| p.dir)
        else {
            return false;
        };
        let toward = from - at;
        let dot = i64::from(ahead.x.raw) * i64::from(toward.x.raw)
            + i64::from(ahead.y.raw) * i64::from(toward.y.raw);
        self.has_effect(kez, Ef::SHODO_SAI_PARRY)
            && self.is_non_illusion_hero(attacker)
            && self.foes(kez, attacker)
            && dot >= 0
    }

    /// A parried attacker is stunned and marked; with Aghanim's Shard Kez's next strike on it
    /// crits harder.
    fn riposte(&mut self, kez: Entity, attacker: Entity) {
        let data = &d::KEZ_SHODO_SAI_V;
        let level = dotaoss_core::Rank::learned(self.carried_level(kez, Ab::SHODO_SAI))
            .map_or(0, dotaoss_core::Rank::index);
        let stun = self.lv_ticks(kez, &data.parry_stun_duration, level);
        self.lay_mod(attacker, ModifierKind::Stunned, kez, Ab::SHODO_SAI, stun);
        self.ensure_stats(attacker);
        let mark = self.lv_ticks(kez, &data.vuln_duration, level);
        self.mark_for_shodo_sai(kez, attacker, mark);
        let bonus = self.lv_int(kez, &data.parry_bonus_crit, level);
        if bonus > 0 {
            self.kez
                .ripostes
                .retain(|r| !(r.owner == kez && r.target == attacker));
            push_bounded(
                &mut self.kez.ripostes,
                MAX_RIPOSTES,
                Riposte {
                    owner: kez,
                    target: attacker,
                    bonus_crit: bonus,
                },
            );
        }
    }

    /// The bonus crit a parry left on `target` for `kez`, spent.
    fn take_riposte(&mut self, kez: Entity, target: Entity) -> i32 {
        let found = self
            .kez
            .ripostes
            .iter()
            .position(|r| r.owner == kez && r.target == target);
        found.map_or(0, |at| self.kez.ripostes.remove(at).bonus_crit)
    }
}
