use dotaoss_core::heroes::bounty_hunter::WIND_WALK_ALLY_DATA;
use dotaoss_core::heroes::bounty_hunter::data::{
    BOUNTY_HUNTER_BIG_GAME_HUNTER_V as BIG_GAME_HUNTER_V, BOUNTY_HUNTER_JINADA_V as JINADA_V,
    BOUNTY_HUNTER_SHURIKEN_TOSS_V as SHURIKEN_TOSS_V, BOUNTY_HUNTER_TRACK_V as TRACK_V,
    BOUNTY_HUNTER_WIND_WALK_ALLY_V as WIND_WALK_ALLY_V, BOUNTY_HUNTER_WIND_WALK_V as WIND_WALK_V,
};
use dotaoss_core::{
    Control, ModFlags, ModifierKind as Mk, StatDelta, kind_def, percent_to_bp, rank::Rank, rules,
};
use dotaoss_proto::{AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Target, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::bounty_hunter::FADED_FLAGS;
use dotaoss_sim::game::{
    CastCx, CastResult, GoldPool, HitEffect, MAX_SHURIKEN_BOUNCES, MAX_WIND_WALKS, Projectile,
    RemovalReason, ShurikenFlight, TrackingPayload, TrackingProjectile, WENT_OFF, WindWalkState,
    World, plain, push_bounded, retain_state,
};

#[dotaoss_derive::kit(BountyHunterKit)]
impl World {
    /// Q — Shuriken Toss: launches a homing shuriken that deals Magical damage, applies a brief
    /// 100% slow, and bounces to nearby Tracked enemies. Scepter increases cast range to 600,
    /// sets cooldown to 6s, and applies Jinada on hit.
    pub fn cast_shuriken_toss(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let speed = self.lv_int(caster, &SHURIKEN_TOSS_V.speed, level).max(1);
        let damage = self.lv_int(caster, &SHURIKEN_TOSS_V.bonus_damage, level);
        let slow_pct = -self
            .laid_stat(Ef::BOUNTY_HUNTER_WIND_WALK_SLOW, caster, level)
            .delta
            .move_speed_pct();
        let slow_ticks = self.lv_ticks(caster, &SHURIKEN_TOSS_V.slow_duration, level);
        let bounce_aoe = self.lv_int(caster, &SHURIKEN_TOSS_V.bounce_aoe, level);
        let reflected = self.is_reflecting_cast();

        self.spawn_tracking_projectile(
            uc.from,
            uc.side,
            TrackingProjectile {
                owner: caster,
                target: uc.target,
                last_pos: uc.to,
                speed,
                disjointable: true,
                payload: TrackingPayload::Shuriken(ShurikenFlight {
                    team: uc.side,
                    launched_at: self.tick,
                    damage,
                    slow_pct,
                    slow_ticks,
                    bounce_aoe,
                    blockable: true,
                    reflected,
                    bounces_left: MAX_SHURIKEN_BOUNCES,
                    hit: [uc.target; MAX_SHURIKEN_BOUNCES as usize + 1],
                }),
            },
        );
        WENT_OFF
    }

    /// W — Jinada manual cast: orb-empowered melee attack dealing bonus physical damage and
    /// stealing unreliable gold from enemy heroes.
    pub fn cast_jinada(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        let valid_target = self.kind.get(on).is_some_and(|&k| {
            let d = kind_def(k);
            d.struck_by_area_spells || d.structure
        });
        let reach = self
            .stats
            .get(caster)
            .map_or(Fixed::ZERO, |s| s.attack_range)
            + rules::units(rules::CAST_RANGE_MOTION_BUFFER);
        let enemy = self
            .team
            .get(caster)
            .is_some_and(|t| self.team.get(on) != Some(t));
        let ok = self.attack_ready(caster)
            && self.alive(caster)
            && !self.disarmed(caster)
            && self.passive_active(caster, Ab::JINADA)
            && enemy
            && self.can_see_of(caster, on)
            && valid_target
            && self.within_reach(caster, on, reach);
        if ok {
            self.set_orb_attack_cooldown(caster);
            self.launch_orb_attack(caster, on, HitEffect::Jinada { level: level as u8 });
        }
        plain(ok)
    }

    /// Whether a normal swing carries Jinada: autocast is on and it is off cooldown, not broken, and
    /// aimed at a valid enemy. Its cooldown starts as the swing lands, so a miss keeps it ready.
    pub fn maybe_consume_jinada(&mut self, by: Entity, on: Entity) -> HitEffect {
        let lvl = self.carried_level(by, Ab::JINADA);
        if lvl == 0
            || self.wears_illusion(by)
            || !self.passive_active(by, Ab::JINADA)
            || !self
                .team
                .get(by)
                .is_some_and(|t| self.team.get(on) != Some(t))
            || !self.ability_auto_cast(by, Ab::JINADA)
        {
            return HitEffect::None;
        }
        let valid_target = self.kind.get(on).is_some_and(|&k| {
            let d = kind_def(k);
            d.struck_by_area_spells || d.structure
        });
        if !valid_target {
            return HitEffect::None;
        }
        let ready = self.abilities.get(by).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == Ab::JINADA && s.cooldown == 0)
        });
        let in_flight = |missile: &Projectile| {
            missile.source == Some(by) && matches!(missile.effect, HitEffect::Jinada { .. })
        };
        if !ready
            || self
                .projectile
                .iter()
                .any(|(_, missile)| in_flight(missile))
        {
            return HitEffect::None;
        }
        HitEffect::Jinada { level: lvl - 1 }
    }

    /// Starts Jinada's cooldown with the swing that landed it. One cast by hand waits already.
    fn start_jinada_cooldown(&mut self, by: Entity) {
        if self.wtf {
            return;
        }
        let wait = self.ability_cooldown(by, Ab::JINADA, self.carried_level(by, Ab::JINADA));
        if let Some(book) = self.abilities.get_mut(by)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|slot| slot.id == Ab::JINADA && slot.cooldown == 0)
        {
            slot.cooldown = wait;
        }
    }

    /// Applies Jinada bonus physical damage and unreliable gold steal (used on Scepter Shuriken
    /// Toss impact; attack hits fold the bonus physical damage into the attack strike itself).
    pub fn apply_jinada_hit(&mut self, by: Entity, on: Entity, level: usize) {
        if !self.alive(on) || !self.passive_active(by, Ab::JINADA) {
            return;
        }
        let bonus_dmg = self.lv_int(by, &JINADA_V.bonus_damage, level);
        if bonus_dmg > 0 {
            let mut hit = self.attack_bonus(by, Ab::JINADA, on, bonus_dmg, Dk::Physical);
            hit.pierces_immunity = true;
            self.hits.push_back(hit);
        }
        self.steal_jinada_gold(by, on, level);
    }

    fn steal_jinada_gold(&mut self, by: Entity, on: Entity, level: usize) {
        if !self.alive(on) || !self.passive_active(by, Ab::JINADA) || !self.is_non_illusion_hero(on)
        {
            return;
        }
        let base_steal = self.lv_int(by, &JINADA_V.gold_steal, level).max(0);
        let extra_milli = self.track_gold_steal_milli(on);
        let total_steal =
            base_steal + (i64::from(base_steal) * i64::from(extra_milli) / 1000) as i32;
        if total_steal <= 0 {
            return;
        }
        let (Some(victim_seat), Some(thief_seat)) = (self.seat_of(on), self.seat_of(by)) else {
            return;
        };
        let stolen = total_steal.min(self.seats[victim_seat].unreliable_gold());
        if stolen > 0 {
            let lost = self.seats[victim_seat].spend_gold(stolen);
            if self.heed(lost).is_none() {
                return;
            }
            self.seats[victim_seat].net_worth -= stolen;
            let before_gross = self.seats[thief_seat].gold_gross();
            let amount = self.seats[thief_seat].earn_gold(stolen, GoldPool::Unreliable);
            let gross = i32::try_from(
                self.seats[thief_seat]
                    .gold_gross()
                    .saturating_sub(before_gross),
            )
            .unwrap_or(i32::MAX);
            self.emit_gold_paid(
                thief_seat,
                amount,
                gross,
                dotaoss_proto::GoldWhy::Ability(Ab::JINADA),
                Some(on),
            );
        }
    }

    fn track_gold_steal_milli(&self, victim: Entity) -> i32 {
        let Some(mods) = self.modifiers.get(victim) else {
            return 0;
        };
        let Some(tracker) = mods
            .active()
            .find(|h| h.kind.effect_id() == Ef::BOUNTY_HUNTER_TRACK)
            .and_then(|h| h.source)
        else {
            return 0;
        };
        let track_lvl = dotaoss_core::Rank::learned(self.carried_level(tracker, Ab::TRACK))
            .map_or(0, dotaoss_core::Rank::index);
        self.lv(tracker, &TRACK_V.gold_steal, track_lvl).0
    }

    /// Hooks into `land_strikes`: starts Jinada cooldown and steals gold on a landed hit
    /// (bonus physical damage was already folded into the attack strike in `prepare_strike`).
    pub fn on_attack_landed_bounty_hunter(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        if let HitEffect::Jinada { level } = fx {
            self.start_jinada_cooldown(by);
            self.steal_jinada_gold(by, on, usize::from(level));
        }
    }

    /// E — Shadow Walk: bonus MS and L15 damage reduction from the cast on, invisibility and phased
    /// movement after `fade_time`, and a stun when an attack breaks the invisibility.
    pub fn cast_shadow_walk(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let fade_ticks = self
            .lv_ticks(caster, &WIND_WALK_V.fade_time, level)
            .min(u32::from(u16::MAX)) as u16;
        self.grant_wind_walk(caster, caster, level, fade_ticks, Ab::SHADOW_WALK);
        WENT_OFF
    }

    /// Shard — Friendly Shadow (`bounty_hunter_wind_walk_ally`): grants Shadow Walk to an allied
    /// hero. Dota 7.42a build 6997 refuses self-casts at admission and grants no invisibility
    /// when Shadow Walk has not been learned.
    pub fn cast_friendly_shadow(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let uc = self.validate_unit_cast(
            caster,
            Ab::FRIENDLY_SHADOW,
            target,
            Some(WIND_WALK_ALLY_DATA.cast_range[0]),
            false,
        )?;
        let on = uc.target;
        let Some(ww_level) = self.carried_level(caster, Ab::SHADOW_WALK).checked_sub(1) else {
            return WENT_OFF;
        };
        let fade_ticks = self
            .lv_ticks(caster, &WIND_WALK_ALLY_V.fade_time, 0)
            .min(u32::from(u16::MAX)) as u16;
        self.grant_wind_walk(
            caster,
            on,
            usize::from(ww_level),
            fade_ticks,
            Ab::FRIENDLY_SHADOW,
        );
        WENT_OFF
    }

    fn grant_wind_walk(
        &mut self,
        caster: Entity,
        target: Entity,
        ww_level: usize,
        fade_ticks: u16,
        ability: Ab,
    ) {
        let dur = self
            .lv_ticks(caster, &WIND_WALK_V.duration, ww_level)
            .max(1);
        let walk = self
            .laid_stat(Ef::BOUNTY_HUNTER_WIND_WALK, caster, ww_level)
            .delta;
        let stun_ticks = self.lv_ticks(caster, &WIND_WALK_V.stun_duration, ww_level);
        let faded = fade_ticks == 0;
        self.lay_mod(
            target,
            Mk::stat_mod(Ef::BOUNTY_HUNTER_WIND_WALK, walk, FADED_FLAGS.when(faded)),
            caster,
            ability,
            dur,
        );
        self.bounty_hunter.wind_walks.retain(|w| w.unit != target);
        push_bounded(
            &mut self.bounty_hunter.wind_walks,
            MAX_WIND_WALKS,
            WindWalkState {
                unit: target,
                caster,
                fade_left: fade_ticks,
                faded,
                stun_ticks,
            },
        );
        self.ensure_stats(target);
    }

    /// Ends the Shadow Walk of `by` as its attack hits `on`, and stuns an enemy with it. Dota 7.42a
    /// (build 7029): the walker stays unseen while its missile flies and after one that is dodged
    /// or evaded, and a hit in the fade neither ends the walk nor stuns.
    pub fn end_wind_walk_on_hit(&mut self, by: Entity, on: Entity) {
        let Some(stun_ticks) = self.reveal_wind_walk(by) else {
            return;
        };
        if stun_ticks > 0
            && self.foes(by, on)
            && self.alive(on)
            && !self.is_spell_blocked(on, false)
        {
            self.lay_stat_mod(
                on,
                Mk::Control {
                    control: Control::Stun,
                    effect: Ef::STUNNED,
                },
                by,
                Ab::SHADOW_WALK,
                stun_ticks,
            );
        }
    }

    /// Ends the Shadow Walk of a unit that has faded: as it casts an ability or uses an item, or as
    /// its attack hits. Answers how long the attack that ends it stuns.
    pub fn reveal_wind_walk(&mut self, unit: Entity) -> Option<u32> {
        let pos = self
            .bounty_hunter
            .wind_walks
            .iter()
            .position(|w| w.unit == unit && w.faded)?;
        let walk = self.bounty_hunter.wind_walks.remove(pos);
        if self.remove_effect(unit, RemovalReason::Consumed, Ef::BOUNTY_HUNTER_WIND_WALK) > 0 {
            self.ensure_stats(unit);
        }
        Some(walk.stun_ticks)
    }

    /// R — Track: pierces debuff immunity, grants vision + True Sight, amplifies incoming damage
    /// on the target, increases Jinada gold steal, and pays bonus Track gold on kill.
    pub fn cast_track(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let uc = self.validate_unit_cast(caster, Ab::TRACK, target, None, true)?;
        let on = uc.target;
        let reflecting = self.is_reflecting_cast();
        if !self.resolve_unit_spell_target(caster, on, Ab::TRACK, reflecting) {
            return WENT_OFF;
        }
        let dur = self.lv_ticks(caster, &TRACK_V.duration, level).max(1);
        let dmg_amp = self
            .lv_int(caster, &TRACK_V.target_damage_amp, level)
            .clamp(0, 200) as i16;
        self.lay_stat_mod(
            on,
            Mk::Track {
                damage_amp_pct: dmg_amp,
                full_vision: self.has_bonus_key(caster, "special_bonus_unique_bounty_hunter_8"),
            },
            caster,
            Ab::TRACK,
            dur,
        );
        WENT_OFF
    }

    /// Pays Track bonus gold when a Tracked enemy hero dies (not denied), and Big Game Hunter
    /// +20% kill/assist gold bonus to carriers of `BIG_GAME_HUNTER`.
    pub fn award_bounty_hunter_kill_bonuses(
        &mut self,
        fallen: Entity,
        at: Vec2,
        before_gold: &[i32],
    ) {
        self.pay_big_game_hunter(fallen, before_gold);
        self.pay_track_gold(fallen, at);
    }

    fn pay_track_on_reincarnation(
        &mut self,
        died: dotaoss_sim::game::systems::reincarnation::UnitDied<'_>,
    ) {
        if !died.is_reincarnating() {
            return;
        }
        let victim = died.victim.root;
        if died.killer.is_some_and(|killer| {
            killer == victim || self.team.get(killer) == self.team.get(victim)
        }) {
            return;
        }
        let at = died
            .victim
            .pos
            .or_else(|| self.pos(victim))
            .unwrap_or_default();
        self.pay_track_gold(victim, at);
    }

    fn pay_big_game_hunter(&mut self, fallen: Entity, before_gold: &[i32]) {
        let fallen_team = self.team.get(fallen).copied();
        let is_big_game = self.seat_of(fallen).is_some_and(|fallen_idx| {
            let fallen_nw = self.owned_net_worth(&self.seats[fallen_idx]);
            let strictly_richer = self
                .seats
                .iter()
                .filter(|s| Some(s.team) == fallen_team && self.owned_net_worth(s) > fallen_nw)
                .count();
            strictly_richer < 3
        });
        if is_big_game {
            for idx in 0..self.seats.len() {
                if Some(self.seats[idx].team) == fallen_team {
                    continue;
                }
                let Some(hero) = self.seats[idx].unit else {
                    continue;
                };
                if self.carried_level(hero, Ab::BIG_GAME_HUNTER) == 0 || self.broken(hero) {
                    continue;
                }
                let earned = self.seats[idx].gold - before_gold.get(idx).copied().unwrap_or(0);
                if earned <= 0 {
                    continue;
                }
                let pct = self
                    .lv_int(hero, &BIG_GAME_HUNTER_V.kill_assist_gold_bonus_percent, 0)
                    .max(0);
                let bonus = (i64::from(earned) * i64::from(pct) / 100) as i32;
                if bonus > 0 {
                    let before_gross = self.seats[idx].gold_gross();
                    let amount = self.seats[idx].earn_gold(bonus, GoldPool::Unreliable);
                    let gross =
                        i32::try_from(self.seats[idx].gold_gross().saturating_sub(before_gross))
                            .unwrap_or(i32::MAX);
                    self.emit_gold_paid(
                        idx,
                        amount,
                        gross,
                        dotaoss_proto::GoldWhy::Ability(Ab::BIG_GAME_HUNTER),
                        Some(fallen),
                    );
                }
            }
        }
    }

    fn pay_track_gold(&mut self, fallen: Entity, at: Vec2) {
        let fallen_team = self.team.get(fallen).copied();
        let tracker = self.modifiers.get(fallen).and_then(|mods| {
            mods.active()
                .find(|h| h.kind.effect_id() == Ef::BOUNTY_HUNTER_TRACK)
                .and_then(|h| h.source)
        });
        let Some(tracker) = tracker else {
            return;
        };
        let Some(tracker_team) = self.team.get(tracker).copied() else {
            return;
        };
        if Some(tracker_team) == fallen_team {
            return;
        }
        let track_lvl = dotaoss_core::Rank::learned(self.carried_level(tracker, Ab::TRACK))
            .map_or(0, dotaoss_core::Rank::index);
        let gold_self = self
            .lv_int(tracker, &TRACK_V.bonus_gold_self, track_lvl)
            .max(0);
        let gold_ally = self.lv_int(tracker, &TRACK_V.bonus_gold, track_lvl).max(0);
        let radius = self.ability_reach(
            tracker,
            Ab::TRACK,
            self.lv_int(tracker, &TRACK_V.bonus_gold_radius, track_lvl),
        );
        let tracker_seat = self.seat_of(tracker);
        if let Some(ts) = tracker_seat
            && gold_self > 0
        {
            let before_gross = self.seats[ts].gold_gross();
            let amount = self.seats[ts].earn_gold(gold_self, GoldPool::Unreliable);
            let gross = i32::try_from(self.seats[ts].gold_gross().saturating_sub(before_gross))
                .unwrap_or(i32::MAX);
            self.emit_gold_paid(
                ts,
                amount,
                gross,
                dotaoss_proto::GoldWhy::Ability(Ab::TRACK),
                Some(fallen),
            );
        }
        if gold_ally > 0 {
            for idx in 0..self.seats.len() {
                if Some(idx) == tracker_seat || self.seats[idx].team != tracker_team {
                    continue;
                }
                let near = self.seats[idx].unit.is_some_and(|u| {
                    self.alive(u) && self.pos(u).is_some_and(|p| p.within(at, radius))
                });
                if near {
                    let before_gross = self.seats[idx].gold_gross();
                    let amount = self.seats[idx].earn_gold(gold_ally, GoldPool::Unreliable);
                    let gross =
                        i32::try_from(self.seats[idx].gold_gross().saturating_sub(before_gross))
                            .unwrap_or(i32::MAX);
                    self.emit_gold_paid(
                        idx,
                        amount,
                        gross,
                        dotaoss_proto::GoldWhy::Ability(Ab::TRACK),
                        Some(fallen),
                    );
                }
            }
        }
    }

    /// Per-tick Bounty Hunter update for Shadow Walk fade.
    #[inline(never)]
    pub fn tick_bounty_hunter(&mut self) {
        self.tick_wind_walks();
    }

    fn tick_wind_walks(&mut self) {
        retain_state!(self.bounty_hunter.wind_walks, |w| {
            if !self.alive(w.unit) || !self.has_effect(w.unit, Ef::BOUNTY_HUNTER_WIND_WALK) {
                return false;
            }
            if !w.faded {
                if w.fade_left <= 1 {
                    w.fade_left = 0;
                    w.faded = true;
                    self.modifiers.edit_matching(
                        w.unit,
                        |held| held.effect_id() == Ef::BOUNTY_HUNTER_WIND_WALK,
                        |held, _| {
                            if let Mk::StatMod { flags, .. } = &mut held.kind {
                                *flags = FADED_FLAGS;
                            }
                        },
                    );
                    self.ensure_stats(w.unit);
                } else {
                    w.fade_left -= 1;
                }
            }
            true
        });
    }

    pub fn land_shuriken(
        &mut self,
        missile: Entity,
        projectile: TrackingProjectile,
        mut f: ShurikenFlight,
    ) {
        // A reflection or bounce can launch more missiles during impact. Free
        // this slot before either tries to take a slot of its own.
        self.tracking.remove(missile);
        let target = projectile.target;
        if self.alive(target)
            && !self
                .stats
                .get(target)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            if f.blockable
                && !self.resolve_unit_spell_target(
                    projectile.owner,
                    target,
                    Ab::SHURIKEN_TOSS,
                    f.reflected,
                )
            {
                return;
            }
            if f.damage > 0 {
                self.magic_hit(projectile.owner, Ab::SHURIKEN_TOSS, target, f.damage);
            }
            if f.slow_ticks > 0 && f.slow_pct > 0 && self.alive(target) {
                self.lay_stat_mod(
                    target,
                    Mk::stat_mod(
                        Ef::BOUNTY_HUNTER_WIND_WALK_SLOW,
                        StatDelta {
                            move_speed_bp: percent_to_bp(-f.slow_pct),
                            ..StatDelta::ZERO
                        },
                        ModFlags::NONE,
                    ),
                    projectile.owner,
                    Ab::SHURIKEN_TOSS,
                    f.slow_ticks,
                );
            }
            // The Scepter counts as the shuriken lands: one put away in its flight adds no Jinada.
            if self.alive(target)
                && self.has_scepter(projectile.owner)
                && let Some(jinada) =
                    Rank::learned(self.carried_level(projectile.owner, Ab::JINADA))
            {
                self.apply_jinada_hit(projectile.owner, target, jinada.index());
            }
        }
        self.emit_projectile_landed(missile, &projectile, projectile.last_pos);
        if f.bounces_left == 0 || f.bounce_aoe <= 0 {
            return;
        }
        let visited = usize::from(MAX_SHURIKEN_BOUNCES - f.bounces_left);
        f.hit[visited] = target;
        let from = projectile.last_pos;
        let reach = rules::units(f.bounce_aoe);
        let next = self
            .entities
            .iter()
            .filter_map(|entity| {
                let pos = self.pos(entity)?;
                (!f.hit[..=visited].contains(&entity)
                    && self.valid_area_enemy(f.team, entity, true)
                    && self.has_effect(entity, Ef::BOUNTY_HUNTER_TRACK)
                    && pos.within(from, reach))
                .then_some((entity, pos))
            })
            .min_by_key(|&(entity, pos)| {
                (from.distance_squared(pos), self.tie_key(target, entity))
            });
        if let Some((target, last_pos)) = next {
            f.blockable = false;
            f.bounces_left -= 1;
            self.spawn_tracking_projectile(
                from,
                f.team,
                TrackingProjectile {
                    target,
                    last_pos,
                    payload: TrackingPayload::Shuriken(f),
                    ..projectile
                },
            );
        }
    }

    #[inline(never)]
    pub fn teardown_bounty_hunter(&mut self, entity: Entity, full: bool, reset: bool) {
        self.bounty_hunter.wind_walks.retain(|w| w.unit != entity);
        if full {
            self.bounty_hunter.wind_walks.retain(|w| w.caster != entity);
            let all = self.take_entity_snapshot();
            for unit in all.iter().copied() {
                let removed = self.remove_modifiers_where(unit, RemovalReason::Teardown, |h| {
                    let effect = h.kind.effect_id();
                    h.source == Some(entity)
                        && (effect == Ef::BOUNTY_HUNTER_WIND_WALK
                            || (reset && effect == Ef::BOUNTY_HUNTER_TRACK))
                });
                if removed > 0 {
                    self.ensure_stats(unit);
                }
            }
            self.recycle_entity_snapshot(all);
        }
    }
}

pub fn on_fall_bounty_hunter_track(
    world: &mut World,
    died: dotaoss_sim::game::systems::reincarnation::UnitDied<'_>,
) {
    world.pay_track_on_reincarnation(died);
}
