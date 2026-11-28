//! What Kez's casts leave running, the cooldowns each discipline pair shares, and what his
//! attacks do: Kazurai Katana's bleed, Falcon Rush's echo, Shodo Sai's mark and parry.

use bota_core::heroes::kez::{KATANA, SAI, data as d};
use bota_core::{Dispel, Lv, ModFlags, ModifierKind, StatDelta};
use bota_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    Bleed, Landed, MAX_BLEEDS, MAX_RIPOSTES, MAX_RUSHES, Purpose, Radius, Riposte, Rush, World,
    wire_id,
};

/// A debuff of Kez's that a basic dispel removes.
fn kez_debuff(effect: Ef, delta: StatDelta, flags: ModFlags) -> ModifierKind {
    ModifierKind::StatMod {
        effect,
        dispel: Dispel::Basic,
        stackable: false,
        delta,
        flags,
    }
}

impl World {
    pub(crate) fn tick_kez(&mut self) {
        self.share_discipline_cooldowns();
        self.tick_echo_slashes();
        self.tick_grapples();
        self.tick_bleeds();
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
            crate::game::UnitOrder::Attack { target, .. } => Some(target),
            _ => None,
        }
    }

    /// A lunging Kez moves only by his lunge: his attack order does not walk him on top of it.
    pub(crate) fn falcon_rush_owns_movement(&self, kez: Entity) -> bool {
        self.kez.rushes.iter().any(|rush| rush.owner == kez) && !self.held(kez) && !self.rooted(kez)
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
        let level = usize::from(self.carried_level(kez, Ab::FALCON_RUSH).max(1) - 1);
        let units = |value: &Lv| bota_core::rules::units(self.lv_int(kez, value, level));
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
            if self.kez.rushes.len() >= MAX_RUSHES {
                self.kez.rushes.remove(0);
            }
            self.kez.rushes.push(Rush { owner: kez, target });
        }
        let step = Self::invoker_step(self.lv_int(kez, &data.rush_speed, level));
        let stop = bota_core::move_towards(to, from, reach);
        if let Some(transform) = self.transform.get_mut(kez) {
            transform.pos = bota_core::clamp_to_map(bota_core::move_towards(from, stop, step));
        }
        self.forget_walk(kez);
    }

    /// Each Katana ability and its Sai counterpart cool down together, whichever was cast.
    /// A parry that ran out hands its slot back to Shodo Sai.
    fn share_discipline_cooldowns(&mut self) {
        let carriers = self.snapshot_carrier(Carrier::Ability(Ab::SWITCH_DISCIPLINE), false);
        for &kez in carriers.iter() {
            let parrying = self.has_kez_effect(kez, Ef::SHODO_SAI_PARRY);
            if !parrying {
                self.kez.parries.retain(|parry| parry.owner != kez);
            }
            let Some(book) = self.abilities.get_mut(kez) else {
                continue;
            };
            for (katana, sai) in KATANA.into_iter().zip(SAI) {
                let find = |id| book.slots.iter().position(|held| held.id == id);
                if let (Some(a), Some(b)) = (find(katana), find(sai)) {
                    let shared = book.slots[a].cooldown.max(book.slots[b].cooldown);
                    book.slots[a].cooldown = shared;
                    book.slots[b].cooldown = shared;
                }
            }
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

    fn has_kez_effect(&self, unit: Entity, effect: Ef) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|on_it| on_it.active().any(|m| m.kind.effect_id() == effect))
    }

    fn tick_echo_slashes(&mut self) {
        let mut echoes = std::mem::take(&mut self.kez.echoes);
        echoes.retain_mut(|echo| {
            echo.next_in = echo.next_in.saturating_sub(1);
            if echo.next_in > 0 {
                return true;
            }
            self.strike_echo_line(echo);
            echo.strikes_left = echo.strikes_left.saturating_sub(1);
            echo.next_in = echo.interval;
            echo.strikes_left > 0
        });
        echoes.append(&mut self.kez.echoes);
        self.kez.echoes = echoes;
    }

    fn tick_grapples(&mut self) {
        let mut grapples = std::mem::take(&mut self.kez.grapples);
        grapples.retain(|grapple| {
            let (Some(from), Some(to)) = (self.pos(grapple.owner), self.pos(grapple.target)) else {
                return false;
            };
            if !self.alive(grapple.owner)
                || !self.alive(grapple.target)
                || !from.within(to, bota_core::rules::units(grapple.break_distance))
            {
                return false;
            }
            let land = bota_core::rules::units(grapple.land_distance);
            if from.within(to, land + grapple.speed_per_tick) {
                self.land_grapple(
                    grapple.owner,
                    grapple.target,
                    grapple.slow_pct,
                    grapple.slow_ticks,
                );
                return false;
            }
            if let Some(transform) = self.transform.get_mut(grapple.owner) {
                transform.pos = bota_core::move_towards(from, to, grapple.speed_per_tick);
            }
            true
        });
        grapples.append(&mut self.kez.grapples);
        self.kez.grapples = grapples;
    }

    fn land_grapple(&mut self, owner: Entity, target: Entity, slow_pct: i32, slow_ticks: u32) {
        let slow = StatDelta {
            move_speed_pct: -i16::try_from(slow_pct).unwrap_or(0),
            ..StatDelta::ZERO
        };
        let kind = kez_debuff(Ef::GRAPPLING_CLAW_SLOW, slow, ModFlags::NONE);
        self.apply_ability_mod(
            target,
            kind,
            Some(owner),
            Ab::GRAPPLING_CLAW,
            Some(slow_ticks),
        );
        self.ensure_stats(target);
        self.perform_instant_attack(super::strike::InstantAttackSpec::with_procs(owner, target));
    }

    /// A bleed pays its pool off over what is left of it, a whole second at a time, and stops
    /// once its marker is dispelled.
    fn tick_bleeds(&mut self) {
        let mut bleeds = std::mem::take(&mut self.kez.bleeds);
        bleeds.retain_mut(|bleed| {
            if !self.has_kez_effect(bleed.target, Ef::KAZURAI_BLEED) || !self.alive(bleed.target) {
                return false;
            }
            bleed.ticks_left = bleed.ticks_left.saturating_sub(1);
            bleed.next_in = bleed.next_in.saturating_sub(1);
            if bleed.next_in == 0 {
                bleed.next_in = bota_core::rules::TICKS_PER_SECOND;
                let seconds_left = bleed
                    .ticks_left
                    .div_ceil(bota_core::rules::TICKS_PER_SECOND)
                    + 1;
                let seconds = i32::try_from(seconds_left).unwrap_or(i32::MAX).max(1);
                let paid = (bleed.pool + seconds - 1) / seconds;
                bleed.pool -= paid;
                self.bleed_hit(bleed.owner, bleed.target, paid);
            }
            bleed.ticks_left > 0 && bleed.pool > 0
        });
        bleeds.append(&mut self.kez.bleeds);
        self.kez.bleeds = bleeds;
    }

    fn tick_raptor_dances(&mut self) {
        let mut dances = std::mem::take(&mut self.kez.dances);
        dances.retain_mut(|dance| {
            if !dance.slashing
                && self.tick >= dance.interruptible_at
                && self.windup_broken(dance.owner)
            {
                self.cancel_raptor_windup(dance.owner);
                return false;
            }
            dance.next_in = dance.next_in.saturating_sub(1);
            if dance.next_in > 0 {
                return true;
            }
            dance.slashing = true;
            let immune = kez_debuff(Ef::RAPTOR_DANCE, StatDelta::ZERO, ModFlags::DEBUFF_IMMUNE);
            let lasts = Some(dance.interval + 1);
            self.apply_ability_mod(
                dance.owner,
                immune,
                Some(dance.owner),
                Ab::RAPTOR_DANCE,
                lasts,
            );
            self.strike_raptor_dance(
                dance.owner,
                dance.radius,
                dance.damage,
                dance.max_health_milli_pct,
            );
            dance.strikes_left = dance.strikes_left.saturating_sub(1);
            dance.next_in = dance.interval;
            dance.strikes_left > 0 && self.alive(dance.owner)
        });
        dances.append(&mut self.kez.dances);
        self.kez.dances = dances;
    }

    /// Whether Kez's Raptor Dance windup is broken: he died, or someone else's stun, hex, fear,
    /// cyclone or banish holds him. His own windup hold does not count.
    fn windup_broken(&self, kez: Entity) -> bool {
        use bota_proto::StatusFlags as S;
        if !self.alive(kez) || self.stats.get(kez).is_some_and(|s| s.out_of_world) {
            return true;
        }
        let own = Some(bota_proto::Inflictor::Ability(Ab::RAPTOR_DANCE));
        self.modifiers.get(kez).is_some_and(|on_it| {
            on_it.active().any(|m| {
                let disables = m.kind.controls(bota_core::Control::Stun)
                    || m.kind.statuses() & (S::STUNNED | S::FEARED) != 0
                    || matches!(m.kind, ModifierKind::Hexed { .. });
                disables && !(m.source == Some(kez) && m.inflictor == own)
            })
        })
    }

    /// An interrupted windup: the dance never slashes, and its own hold and shield go.
    fn cancel_raptor_windup(&mut self, kez: Entity) {
        let own = Some(bota_proto::Inflictor::Ability(Ab::RAPTOR_DANCE));
        self.remove_modifiers_where(kez, crate::game::RemovalReason::Consumed, |m| {
            m.source == Some(kez) && m.inflictor == own
        });
        self.ensure_stats(kez);
    }

    fn strike_raptor_dance(&mut self, owner: Entity, radius: i32, damage: i32, milli_pct: i32) {
        let Some(at) = self.pos(owner) else {
            return;
        };
        let amp = self.outgoing_spell_amp_bp(Some(owner), DamageKind::Physical);
        let victims = self.enemy_area_targets(owner, at, Radius::Widened(radius), true);
        let mut stolen = 0;
        for &victim in victims.iter() {
            let max_hp = self.stats.get(victim).map_or(0, |s| s.max_hp.to_int());
            let hit = damage
                + i32::try_from(i64::from(max_hp) * i64::from(milli_pct) / 100_000).unwrap_or(0);
            self.push_spell_hit(
                Some(owner),
                Ab::RAPTOR_DANCE,
                victim,
                hit,
                DamageKind::Physical,
                amp,
            );
            stolen += hit * self.raptor_lifesteal_pct(owner, victim) / 100;
        }
        self.kez_heal(owner, stolen);
    }

    /// Raptor Dance heals for its slashes on heroes, less on illusions and nothing on creeps.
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
        let mut marks = std::mem::take(&mut self.kez.veil_marks);
        marks.retain_mut(|mark| {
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
        marks.append(&mut self.kez.veil_marks);
        self.kez.veil_marks = marks;
    }

    /// Raven's Veil briefly takes away part of a marked hero's vision.
    fn blind_with_ravens_veil(&mut self, owner: Entity, target: Entity) {
        let level = usize::from(self.carried_level(owner, Ab::RAVENS_VEIL).max(1) - 1);
        let ticks = self.lv_ticks(owner, &d::KEZ_RAVENS_VEIL_V.blind_duration, level);
        let blind = kez_debuff(Ef::RAVENS_VEIL_BLIND, StatDelta::ZERO, ModFlags::NONE);
        self.apply_ability_mod(target, blind, Some(owner), Ab::RAVENS_VEIL, Some(ticks));
        self.ensure_stats(target);
    }

    pub(crate) fn mark_for_shodo_sai(&mut self, owner: Entity, target: Entity, ticks: u32) {
        let mark = ModifierKind::StatMod {
            effect: Ef::SHODO_SAI_MARK,
            dispel: Dispel::Strong,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(target, mark, Some(owner), Ab::SHODO_SAI, Some(ticks));
    }
}

impl World {
    /// What Kez's attacks and the attacks on a parrying Kez set off.
    pub(crate) fn on_damage_kez(&mut self, felt: &[Landed]) {
        let carried = [
            Carrier::Ability(Ab::SWITCH_DISCIPLINE),
            Carrier::Ability(Ab::KAZURAI_KATANA),
            Carrier::Ability(Ab::SHODO_SAI),
            Carrier::Ability(Ab::FALCON_RUSH),
        ];
        if !self.has_carriers(&carried) {
            return;
        }
        for blow in felt.iter().filter(|blow| blow.attack && !blow.removal) {
            let Some(source) = blow.source else {
                continue;
            };
            if blow.amount > 0 && self.alive(blow.target) {
                self.kez_attack_landed(source, blow.target, blow.amount);
            }
        }
    }

    fn kez_attack_landed(&mut self, kez: Entity, target: Entity, amount: i32) {
        // Falcon Rush's echo, Kazurai Katana's bleed and Shodo Sai's mark and crit are the
        // hero's own, against enemy units: an illusion, a deny or a struck building sets off none.
        let building = self
            .kind
            .get(target)
            .is_some_and(|&kind| bota_core::kind_def(kind).structure);
        if self.wears_illusion(kez) || !self.foes(kez, target) || building {
            return;
        }
        if self.has_kez_effect(kez, Ef::FALCON_RUSH) && self.discipline_holds(kez, Ab::FALCON_RUSH)
        {
            let level = usize::from(self.carried_level(kez, Ab::FALCON_RUSH).max(1) - 1);
            let echo = self.lv_int(kez, &d::KEZ_FALCON_RUSH_V.base_echo_damage, level);
            let amp = self.outgoing_spell_amp_bp(Some(kez), DamageKind::Physical);
            self.push_spell_hit(
                Some(kez),
                Ab::FALCON_RUSH,
                target,
                echo,
                DamageKind::Physical,
                amp,
            );
        }
        if self.discipline_holds(kez, Ab::KAZURAI_KATANA) {
            self.add_bleed(kez, target, amount);
        }
        if self.discipline_holds(kez, Ab::SHODO_SAI) {
            self.shodo_sai_strike(kez, target, amount);
        }
    }

    /// Kazurai Katana: each attack adds a share of its damage to the target's bleed.
    fn add_bleed(&mut self, kez: Entity, target: Entity, amount: i32) {
        let data = &d::KEZ_KAZURAI_KATANA_V;
        let level = usize::from(self.carried_level(kez, Ab::KAZURAI_KATANA).max(1) - 1);
        let pct_milli = self.lv(kez, &data.katana_bleed_attack_damage_pct, level).0;
        let added = i32::try_from(i64::from(amount) * i64::from(pct_milli) / 100_000).unwrap_or(0);
        let cap = self.lv_int(kez, &data.max_stacks, level);
        let lasts = self.lv_ticks(kez, &data.katana_bleed_duration, level);
        let seconds = lasts / bota_core::rules::TICKS_PER_SECOND;
        match self
            .kez
            .bleeds
            .iter_mut()
            .find(|b| b.owner == kez && b.target == target)
        {
            Some(bleed) => {
                bleed.pool = (bleed.pool + added).min(cap);
                bleed.ticks_left = lasts;
            }
            None => {
                if self.kez.bleeds.len() >= MAX_BLEEDS {
                    self.kez.bleeds.remove(0);
                }
                let next_in = bota_core::rules::TICKS_PER_SECOND;
                let pool = added.min(cap);
                let bleed = Bleed {
                    owner: kez,
                    target,
                    pool,
                    seconds,
                    ticks_left: lasts,
                    next_in,
                };
                self.kez.bleeds.push(bleed);
            }
        }
        let marker = kez_debuff(Ef::KAZURAI_BLEED, StatDelta::ZERO, ModFlags::NONE);
        self.apply_ability_mod(target, marker, Some(kez), Ab::KAZURAI_KATANA, Some(lasts));
    }

    /// Shodo Sai: an attack on a marked target crits and stuns, spending the mark; others may
    /// be marked.
    fn shodo_sai_strike(&mut self, kez: Entity, target: Entity, amount: i32) {
        let data = &d::KEZ_SHODO_SAI_V;
        let level = usize::from(self.carried_level(kez, Ab::SHODO_SAI).max(1) - 1);
        if self.has_kez_effect(target, Ef::SHODO_SAI_MARK) {
            self.remove_modifiers_where(target, crate::game::RemovalReason::Consumed, |m| {
                m.kind.effect_id() == Ef::SHODO_SAI_MARK
            });
            let crit =
                self.lv_int(kez, &data.base_crit_pct, level) + self.take_riposte(kez, target);
            self.crit_on_landed_attack(kez, target, amount, crit);
            let stun = self.lv_ticks(kez, &data.stun_duration, level);
            self.apply_ability_mod(
                target,
                ModifierKind::Stunned,
                Some(kez),
                Ab::SHODO_SAI,
                Some(stun),
            );
            self.ensure_stats(target);
            return;
        }
        let chance =
            u32::try_from(self.lv_int(kez, &data.sai_proc_vuln_chance, level)).unwrap_or(0);
        let mut rng = self
            .rng
            .for_unit_at_tick(Purpose::ShodoSai, wire_id(kez), self.tick);
        if rng.below(100) < chance {
            let ticks = self.lv_ticks(kez, &data.vuln_duration, level);
            self.mark_for_shodo_sai(kez, target, ticks);
        }
    }

    /// The rest of a critical strike on an attack that already landed: what the crit adds to
    /// the paid damage, dealt as it is, neither mitigated again nor amplified as a spell.
    fn crit_on_landed_attack(&mut self, kez: Entity, target: Entity, paid: i32, crit_pct: i32) {
        let extra = i32::try_from(i64::from(paid) * i64::from((crit_pct - 100).max(0)) / 100)
            .unwrap_or(i32::MAX);
        if extra <= 0 {
            return;
        }
        let inflictor = Some(bota_proto::Inflictor::Ability(Ab::SHODO_SAI));
        let mut hit = crate::game::Hit::spell(
            Some(kez),
            inflictor,
            target,
            extra,
            DamageKind::Pure,
            bota_core::rules::NOMINAL_BP,
        );
        hit.spell = false;
        self.hits.push_back(hit);
    }

    /// Takes the attacks a parrying Kez faces from enemy heroes off the queue before they land:
    /// their damage and their effects never reach him, and each attacker is stunned and marked.
    pub(crate) fn parry_incoming_attacks(&mut self) {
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
        self.has_kez_effect(kez, Ef::SHODO_SAI_PARRY)
            && self.is_non_illusion_hero(attacker)
            && self.foes(kez, attacker)
            && dot >= 0
    }

    /// A parried attacker is stunned and marked; with Aghanim's Shard Kez's next strike on it
    /// crits harder.
    fn riposte(&mut self, kez: Entity, attacker: Entity) {
        let data = &d::KEZ_SHODO_SAI_V;
        let level = usize::from(self.carried_level(kez, Ab::SHODO_SAI).max(1) - 1);
        let stun = self.lv_ticks(kez, &data.parry_stun_duration, level)
            + self.lv_ticks(kez, &data.parry_bonus_stun_duration, level);
        self.apply_ability_mod(
            attacker,
            ModifierKind::Stunned,
            Some(kez),
            Ab::SHODO_SAI,
            Some(stun),
        );
        self.ensure_stats(attacker);
        let mark = self.lv_ticks(kez, &data.vuln_duration, level);
        self.mark_for_shodo_sai(kez, attacker, mark);
        let bonus = self.lv_int(kez, &data.parry_bonus_crit, level);
        if bonus > 0 {
            self.kez
                .ripostes
                .retain(|r| !(r.owner == kez && r.target == attacker));
            if self.kez.ripostes.len() >= MAX_RIPOSTES {
                self.kez.ripostes.remove(0);
            }
            self.kez.ripostes.push(Riposte {
                owner: kez,
                target: attacker,
                bonus_crit: bonus,
            });
        }
        self.end_parry(kez);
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
