//! Shadow Shaman (`npc_dota_hero_shadow_shaman`) abilities: Ether Shock, Hex (Voodoo),
//! Shackles, Fowl Play (innate), Urnaconda (Shard), and Mass Serpent Ward.

use dotaoss_core::heroes::shadow_shaman::SERPENT_WARD_UNIT;
use dotaoss_core::{
    ModFlags, ModifierKind as Mk, isqrt64, move_towards, per_tick, point_ahead, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Vec2,
};

use super::hitting::DamageBasis;
use crate::engine::Entity;
use crate::game::{
    Dispel, DispelPower, Landed, MAX_SERPENT_WARDS_PER_OWNER, MAX_SHACKLES, MAX_URNACONDAS,
    RemovalReason, ShacklesLink, StatBonus, UrnacondaFlight, World,
};
use dotaoss_core::heroes::shadow_shaman::data::{
    SHADOW_SHAMAN_ETHER_SHOCK_V as ETHER_SHOCK_V, SHADOW_SHAMAN_FOWL_PLAY_V as FOWL_PLAY_V,
    SHADOW_SHAMAN_MASS_SERPENT_WARD_V as MASS_SERPENT_WARD_V,
    SHADOW_SHAMAN_SHACKLES_V as SHACKLES_V, SHADOW_SHAMAN_URNACONDA_V as URNACONDA_V,
    SHADOW_SHAMAN_VOODOO_V as VOODOO_V,
};

/// Execute abilities bypass Fowl Play's lethal damage save.
pub(super) fn fowl_play_can_save(inflictor: Option<Inflictor>) -> bool {
    !matches!(
        inflictor,
        Some(Inflictor::Ability(Ab::REAPERS_SCYTHE | Ab::CULLING_BLADE))
    )
}

/// The one-based beat of the entire Shackles damage budget.
fn beat_share(total: i32, beats: i32, beat: i32) -> dotaoss_core::Damage {
    let beats = i64::from(beats.max(1));
    let beat = i64::from(beat);
    dotaoss_core::Damage::whole(total).slice(
        (beat - 1).clamp(0, beats),
        beat.clamp(0, beats),
        beats,
    )
}

impl World {
    /// Q — Ether Shock: strikes the primary target and up to `targets - 1` additional enemies
    /// inside an expanding cone (`start_radius`..`end_radius` over `end_distance`) with Magical damage.
    pub(crate) fn cast_ether_shock(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::ETHER_SHOCK, target, None, false) else {
            return false;
        };
        self.fire_ether_shock_at(caster, uc.target, level, 100);
        true
    }

    pub(crate) fn fire_ether_shock_at(
        &mut self,
        caster: Entity,
        primary: Entity,
        level: usize,
        pct: i32,
    ) {
        let (Some(from), Some(to), Some(side)) = (
            self.pos(caster),
            self.pos(primary),
            self.team.get(caster).copied(),
        ) else {
            return;
        };
        let raw_dmg = self.lv_int(caster, &ETHER_SHOCK_V.damage, level);
        let dmg = (i64::from(raw_dmg) * i64::from(pct) / 100).max(0) as i32;
        if dmg <= 0 {
            return;
        }
        let max_targets = self.lv_int(caster, &ETHER_SHOCK_V.targets, level).max(1) as usize;
        let start_r = self.ability_reach(
            caster,
            Ab::ETHER_SHOCK,
            self.lv_int(caster, &ETHER_SHOCK_V.start_radius, level),
        );
        let end_r = self.ability_reach(
            caster,
            Ab::ETHER_SHOCK,
            self.lv_int(caster, &ETHER_SHOCK_V.end_radius, level),
        );
        let end_dist = rules::units(self.lv_int(caster, &ETHER_SHOCK_V.end_distance, level));

        self.push_spell_hit(Some(caster), Ab::ETHER_SHOCK, primary, dmg, Dk::Magical);

        if max_targets <= 1 || end_dist <= Fixed::ZERO {
            return;
        }
        let raw_axis = to - from;
        let (axis, axis_len) = {
            let len = isqrt64(raw_axis.length_squared());
            if len > 0 {
                (raw_axis, len)
            } else {
                let facing = self
                    .transform
                    .get(caster)
                    .map_or(Angle::default(), |t| t.facing);
                let fallback = point_ahead(Vec2::ZERO, facing, Fixed::ONE);
                (fallback, isqrt64(fallback.length_squared()).max(1))
            }
        };
        let (ax, ay) = (i128::from(axis.x.raw), i128::from(axis.y.raw));
        let dist_raw = i128::from(end_dist.raw);
        let start_raw = i128::from(start_r.raw);
        let end_raw = i128::from(end_r.raw);

        let mut extras: Vec<(i64, u32, Entity)> = self
            .entities
            .iter()
            .filter(|&e| e != primary && self.valid_area_enemy(side, e, true))
            .filter_map(|e| {
                let p = self.pos(e)?;
                let off = p - from;
                let (ox, oy) = (i128::from(off.x.raw), i128::from(off.y.raw));
                let along = (ox * ax + oy * ay) / i128::from(axis_len);
                if along < 0 || along > dist_raw {
                    return None;
                }
                let aside = (ox * ay - oy * ax).abs() / i128::from(axis_len);
                let hull = i128::from(self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound).raw);
                let limit = start_raw + (end_raw - start_raw) * along / dist_raw + hull;
                if aside <= limit {
                    Some((p.distance_squared(from), e.index().0, e))
                } else {
                    None
                }
            })
            .collect();
        extras.sort_by_key(|&(d2, idx, _)| (d2, idx));
        for (_, _, e) in extras.into_iter().take(max_targets - 1) {
            self.push_spell_hit(Some(caster), Ab::ETHER_SHOCK, e, dmg, Dk::Magical);
        }
    }

    /// W — Hex (`shadow_shaman_voodoo`): transforms target into a harmless critter (100 MS,
    /// silenced, disarmed, muted, strong-dispellable; instantly destroys illusions).
    pub(crate) fn cast_shadow_shaman_voodoo(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, Ab::SHADOW_SHAMAN_VOODOO, target, None, false)
        else {
            return false;
        };
        let ms = self.lv_int(caster, &VOODOO_V.movespeed, level);
        let dur = self.lv_ticks(caster, &VOODOO_V.duration, level);
        let breaks = self
            .abilities
            .get(caster)
            .is_some_and(|book| book.has_talent_key("special_bonus_unique_shadow_shaman_7"));
        self.apply_hex_kind(
            caster,
            uc.target,
            Inflictor::Ability(Ab::SHADOW_SHAMAN_VOODOO),
            Mk::Hexed {
                movespeed: ms,
                effect: Ef::SHADOW_SHAMAN_VOODOO,
                breaks,
            },
            dur,
        );
        true
    }

    /// E — Shackles: channels a strong-dispellable disable that deals periodic Magical damage,
    /// heals Shadow Shaman for as much, and with Scepter zaps nearby enemies with Ether Shock
    /// every 0.9s. Both begin with the channel.
    pub(crate) fn shackles_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        let level_1 = self.carried_level(caster, Ab::SHACKLES);
        if level_1 == 0 {
            return None;
        }
        let level = usize::from(level_1 - 1);
        let uc = self.validate_unit_cast(caster, Ab::SHACKLES, target, None, false)?;
        let instance = self.current_cast_instance();
        self.shackles_ends(caster, target);

        let channel_ticks = self
            .lv_ticks(caster, &SHACKLES_V.channel_time, level)
            .max(1);
        let interval = self
            .lv_ticks(caster, &SHACKLES_V.tick_interval, level)
            .max(1) as u16;
        let total_dmg = self.lv_int(caster, &SHACKLES_V.total_damage, level);
        let total_beats = (channel_ticks / u32::from(interval)).max(1) as i32;
        let tick_damage = beat_share(total_dmg, total_beats, 1).floor();
        let heal_pct = self
            .lv_int(caster, &SHACKLES_V.heal_percentage, level)
            .clamp(0, 1000) as u16;
        let scepter_shock_pct = self
            .lv_int(caster, &SHACKLES_V.scepter_shock_pct, level)
            .clamp(0, 1000) as u16;
        let scepter_shock_radius = self.lv_int(caster, &SHACKLES_V.scepter_shock_radius, level);
        let scepter_shock_interval = self
            .lv_ticks(caster, &SHACKLES_V.scepter_shock_interval, level)
            .min(u32::from(u16::MAX)) as u16;

        let hostile = self.foes(caster, uc.target);
        let flags = if hostile {
            ModFlags::STUNNED
        } else {
            ModFlags::NONE
        };
        self.apply_ability_stat_mod(
            uc.target,
            Mk::state(Ef::SHADOW_SHAMAN_SHACKLES, flags),
            Some(caster),
            Ab::SHACKLES,
            // One tick past the channel, so its last beat lands before the bind lifts: the
            // channel's end takes it off.
            Some(channel_ticks + 1),
        );

        if self.shadow_shaman.shackles.len() >= MAX_SHACKLES {
            self.shadow_shaman.shackles.remove(0);
        }
        let origin = self.running_cast_origin(Some(caster));
        self.shadow_shaman.shackles.push(ShacklesLink {
            caster,
            instance,
            victim: uc.target,
            level: level as u8,
            tick_interval: interval,
            next_tick_in: 1,
            beats_dealt: 0,
            tick_damage,
            heal_pct,
            scepter_shock_interval,
            next_shock_in: 1,
            scepter_shock_radius,
            scepter_shock_pct,
            origin,
        });
        Some(crate::game::CooldownAdjust::None)
    }

    pub(crate) fn shackles_during(&mut self, caster: Entity, _target: Target) -> bool {
        let instance = self.current_cast_instance();
        let Some(idx) = self
            .shadow_shaman
            .shackles
            .iter()
            .position(|l| l.caster == caster && l.instance == instance)
        else {
            return false;
        };
        let mut link = self.shadow_shaman.shackles[idx];
        let still_held = self.alive(link.victim)
            && self.modifiers.get(link.victim).is_some_and(|m| {
                m.active().any(|h| {
                    h.kind.effect_id() == Ef::SHADOW_SHAMAN_SHACKLES && h.source == Some(caster)
                })
            });
        if !still_held {
            self.shadow_shaman.shackles.remove(idx);
            return false;
        }
        if self.shackled_ally_slipped(caster, &link) {
            return false;
        }
        if link.next_tick_in <= 1 {
            link.beats_dealt = link.beats_dealt.saturating_add(1);
            if self.foes(caster, link.victim) {
                let damage = self.shackles_beat_damage(caster, &link);
                self.push_late_spell_hit(
                    link.origin,
                    Some(caster),
                    Ab::SHACKLES,
                    link.victim,
                    damage,
                    Dk::Magical,
                );
            }
            link.next_tick_in = link.tick_interval;
        } else {
            link.next_tick_in -= 1;
        }
        if link.scepter_shock_pct > 0 && link.scepter_shock_interval > 0 {
            if link.next_shock_in <= 1 {
                let es_level = self.carried_level(caster, Ab::ETHER_SHOCK);
                if es_level > 0
                    && let Some(vpos) = self.pos(link.victim)
                {
                    let es_lvl = usize::from(es_level - 1);
                    let damage = dotaoss_core::Damage::whole(self.lv_int(
                        caster,
                        &ETHER_SHOCK_V.damage,
                        es_lvl,
                    ))
                    .percent(i32::from(link.scepter_shock_pct));
                    for enemy in self.enemy_area_targets(
                        caster,
                        vpos,
                        crate::game::Radius::aoe(link.scepter_shock_radius),
                        true,
                    ) {
                        if enemy == link.victim {
                            continue;
                        }
                        self.push_spell_damage(
                            Some(caster),
                            Ab::ETHER_SHOCK,
                            enemy,
                            damage,
                            Dk::Magical,
                        );
                    }
                }
                link.next_shock_in = link.scepter_shock_interval;
            } else {
                link.next_shock_in -= 1;
            }
        }
        self.shadow_shaman.shackles[idx] = link;
        true
    }

    /// Whether an ally or a ward in Shackles has gone further than they reach.
    fn shackled_ally_slipped(&self, caster: Entity, link: &ShacklesLink) -> bool {
        let reach = self.lv_int(
            caster,
            &SHACKLES_V.ally_break_range,
            usize::from(link.level),
        );
        !self.foes(caster, link.victim)
            && !self
                .pos(caster)
                .zip(self.pos(link.victim))
                .is_some_and(|(from, to)| from.within(to, rules::units(reach)))
    }

    /// Whether `ability` is a Shackles that binds `on`, a Serpent Ward of its caster's side: the
    /// Scepter's does.
    pub(crate) fn can_shackle_ward(&self, caster: Entity, ability: Ab, on: Entity) -> bool {
        ability == Ab::SHACKLES
            && self.has_effect(on, Ef::SERPENT_WARD)
            && !self.foes(caster, on)
            && self.lv_int(caster, &SHACKLES_V.alt_cast_on_allies, 0) > 0
    }

    /// The damage of the Shackles beat now due: its even share of the total, by how many
    /// beats this channel instance has dealt.
    fn shackles_beat_damage(&self, caster: Entity, link: &ShacklesLink) -> dotaoss_core::Damage {
        let level = usize::from(link.level);
        let interval = u32::from(link.tick_interval.max(1));
        let channel_ticks = self
            .lv_ticks(caster, &SHACKLES_V.channel_time, level)
            .max(1);
        let beats = i32::try_from(channel_ticks / interval)
            .unwrap_or(i32::MAX)
            .max(1);
        let total = self.lv_int(caster, &SHACKLES_V.total_damage, level);
        beat_share(total, beats, i32::from(link.beats_dealt.max(1)))
    }

    pub(crate) fn shackles_ends(&mut self, caster: Entity, _target: Target) {
        let instance = self.current_cast_instance();
        let mut victims = Vec::new();
        self.shadow_shaman.shackles.retain(|l| {
            if l.caster == caster && l.instance == instance {
                victims.push(l.victim);
                false
            } else {
                true
            }
        });
        for v in victims {
            let still_linked = self
                .shadow_shaman
                .shackles
                .iter()
                .any(|l| l.caster == caster && l.victim == v);
            if still_linked {
                continue;
            }
            self.remove_stat_modifiers_where(v, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::SHADOW_SHAMAN_SHACKLES && h.source == Some(caster)
            });
        }
    }

    /// Shackles heals Shadow Shaman by its damage as he deals it, whatever its victim resists.
    #[inline(never)]
    pub(crate) fn on_damage_shadow_shaman(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 || blow.inflictor != Some(Inflictor::Ability(Ab::SHACKLES)) {
                continue;
            }
            let Some(caster) = blow.source.filter(|&c| self.alive(c)) else {
                continue;
            };
            let heal_pct = self
                .shadow_shaman
                .shackles
                .iter()
                .find(|l| l.caster == caster)
                .map_or(100, |l| l.heal_pct);
            let heal_amt = blow
                .amount(DamageBasis::Raw)
                .percent(i32::from(heal_pct))
                .health();
            if heal_amt > Fixed::ZERO {
                let healed = super::restoration::heal_from(
                    Some(caster),
                    caster,
                    heal_amt,
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
                if healed > Fixed::ZERO {
                    self.tell_healed(
                        (caster, Inflictor::Ability(Ab::SHACKLES)),
                        caster,
                        healed.to_int(),
                        0,
                    );
                }
            }
        }
    }

    /// Innate — Fowl Play: called once the blows have settled, one of which it kept from killing
    /// `hero` (already at 1 HP, on 120s cooldown, and 0.1s invulnerable). Applies a Strong
    /// Dispel, 1.0s 100% damage reduction, and a 3.0s chicken hex with bonus movement speed, and
    /// raises chicken images beside it to make up `total_chickens`.
    pub(crate) fn trigger_fowl_play(&mut self, hero: Entity) {
        if !self.alive(hero) {
            return;
        }
        self.disjoint(hero);
        self.cancel_action(hero);
        self.dispel(hero, Dispel::Debuffs, DispelPower::Strong);
        let hex_ticks = self.lv_ticks(hero, &FOWL_PLAY_V.hex_duration, 0).max(1);
        let dr_ticks = self
            .lv_ticks(hero, &FOWL_PLAY_V.damage_reduction_duration, 0)
            .max(1);
        self.apply_ability_mod(
            hero,
            Mk::stat_mod(
                Ef::FOWL_PLAY_DAMAGE_REDUCTION,
                self.laid_stat(Ef::FOWL_PLAY_DAMAGE_REDUCTION, hero, 0)
                    .delta,
                ModFlags::NONE,
            ),
            Some(hero),
            Ab::FOWL_PLAY,
            Some(dr_ticks),
        );
        let chicken = Mk::stat_mod(
            Ef::FOWL_PLAY_CHICKEN,
            self.laid_stat(Ef::FOWL_PLAY_CHICKEN, hero, 0).delta,
            ModFlags::NONE,
        );
        self.apply_ability_stat_mod(hero, chicken, Some(hero), Ab::FOWL_PLAY, Some(hex_ticks));
        self.raise_fowl_play_images(hero, chicken, hex_ticks);
    }

    /// The chickens besides Shadow Shaman's own: images of him, as hexed and as fast, that last
    /// as long and take `ally_chicken_images_take_damage_percent` of what is dealt to them.
    fn raise_fowl_play_images(
        &mut self,
        hero: Entity,
        chicken: dotaoss_core::DeltaModifier,
        ticks: u32,
    ) {
        let Some(from) = self.transform.get(hero).copied() else {
            return;
        };
        let images = (self.lv_int(hero, &FOWL_PLAY_V.total_chickens, 0) - 1).clamp(0, 4);
        let taken_pct = self.lv_int(
            hero,
            &FOWL_PLAY_V.ally_chicken_images_take_damage_percent,
            0,
        );
        for at in 0..images {
            let side = if at % 2 == 0 { 1 } else { -1 };
            let offset = Vec2::from_ints(side * 100 * (at / 2 + 1), 0);
            let Some(image) = self.spawn_illusion(super::illusion::IllusionSpec {
                owner: hero,
                template_unit: hero,
                pos: dotaoss_core::clamp_to_map(from.pos + offset),
                facing: from.facing,
                dealt_bp: 0,
                taken_bp: taken_pct.max(0) * 100,
                item_potency: dotaoss_core::ItemPotency::ILLUSION,
                inflictor: Some(Inflictor::Ability(Ab::FOWL_PLAY)),
                lifetime: super::illusion::IllusionLifetime::OnIllusion(ticks),
                bounty_override: None,
                copy_hp_mana: true,
            }) else {
                continue;
            };
            self.apply_ability_stat_mod(image, chicken, Some(hero), Ab::FOWL_PLAY, Some(ticks));
        }
    }

    /// Shard — Urnaconda: launches an urn projectile toward `target` that deals 275 Magical AoE
    /// damage on impact and spawns a 4x Mega Serpent Ward for 15s.
    pub(crate) fn cast_urnaconda(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, to, side)) = self.validate_point_cast(caster, Ab::URNACONDA, target, None)
        else {
            return false;
        };
        let speed = self.lv_int(caster, &URNACONDA_V.speed, 0).max(1);
        let impact_radius = self.lv_int(caster, &URNACONDA_V.impact_radius, 0);
        let impact_damage = self.lv_int(caster, &URNACONDA_V.impact_damage, 0);
        let ward_duration = self.lv_ticks(caster, &URNACONDA_V.ward_duration, 0).max(1);
        let ward_level = self.carried_level(caster, Ab::MASS_SERPENT_WARD).max(1) - 1;
        if self.shadow_shaman.urnacondas.len() >= MAX_URNACONDAS {
            self.shadow_shaman.urnacondas.remove(0);
        }
        self.shadow_shaman.urnacondas.push(UrnacondaFlight {
            owner: caster,
            team: side,
            pos: from,
            target_pos: to,
            speed_per_tick: per_tick(rules::units(speed)),
            impact_radius,
            impact_damage,
            ward_duration,
            ward_level,
        });
        true
    }

    /// R — Mass Serpent Ward: summons a ring of 10 immobile attackable Serpent Wards with
    /// hit-count HP (`ward_health`), level-scaled damage, L15 attack range, and L25 split-shot.
    pub(crate) fn cast_mass_serpent_ward(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, to, _)) =
            self.validate_point_cast(caster, Ab::MASS_SERPENT_WARD, target, None)
        else {
            return false;
        };
        let count = self
            .lv_int(caster, &MASS_SERPENT_WARD_V.ward_count, level)
            .max(1) as usize;
        let spawn_r = self.lv_int(caster, &MASS_SERPENT_WARD_V.spawn_radius, level);
        let dur = self
            .lv_ticks(caster, &MASS_SERPENT_WARD_V.duration, level)
            .max(1);
        // Dota's ring starts in the direction of the cast, every `360 / count` degrees from there
        // and `spawn_radius` from the spot, and its wards all face the way the caster does
        // (`wsb_ring1` on the server, casts at 0, 90, 180 and -90 degrees).
        let (Some(at), Some(facing)) = (
            self.pos(caster),
            self.transform.get(caster).map(|t| t.facing),
        ) else {
            return false;
        };
        let cast_direction = if at == to {
            facing
        } else {
            dotaoss_core::facing_towards(at, to)
        };
        for i in 0..count {
            let brads = cast_direction
                .brads
                .wrapping_add(((i as i32) * 65_536 / (count as i32)) as u16);
            let spot =
                dotaoss_core::clamp_to_map(point_ahead(to, Angle { brads }, rules::units(spawn_r)));
            let ward = self.spawn_serpent_ward(caster, Ab::MASS_SERPENT_WARD, spot, level, dur, 1);
            if let Some(transform) = self.transform.get_mut(ward) {
                transform.facing = facing;
            }
        }
        true
    }

    fn spawn_serpent_ward(
        &mut self,
        owner: Entity,
        ability: Ab,
        spot: Vec2,
        level: usize,
        duration_ticks: u32,
        mega_mult: i32,
    ) -> Entity {
        let base_hp = self
            .lv_int(owner, &MASS_SERPENT_WARD_V.ward_health, level)
            .max(1);
        let hits = (base_hp.saturating_mul(mega_mult)).clamp(1, i32::from(u16::MAX)) as u16;
        let base_dmg = self.lv_int(owner, &MASS_SERPENT_WARD_V.ward_damage_tooltip, level);
        let total_dmg = base_dmg.saturating_mul(mega_mult);

        let ward = self.spawn_timed_summon(
            owner,
            ability,
            &SERPENT_WARD_UNIT,
            spot,
            duration_ticks,
            Some(hits),
            MAX_SERPENT_WARDS_PER_OWNER,
        );
        let dmg_delta = total_dmg - SERPENT_WARD_UNIT.damage;
        if dmg_delta != 0 {
            let max_hp = self.stat_bonus.get(ward).map_or(0, |b| b.max_hp);
            self.stat_bonus.insert(
                ward,
                StatBonus {
                    max_hp,
                    damage: dmg_delta,
                    ..Default::default()
                },
            );
        }
        self.apply_ability_stat_mod(
            ward,
            Mk::stat_mod(
                Ef::SERPENT_WARD,
                self.laid_stat(Ef::SERPENT_WARD, owner, level).delta,
                ModFlags::NONE,
            ),
            Some(owner),
            ability,
            None,
        );
        self.fill_pools(ward);
        ward
    }

    /// Fires L25 split-shot bonus attack projectiles when a Serpent Ward attacks.
    pub(super) fn fire_serpent_ward_split_shots(
        &mut self,
        ward: Entity,
        primary: Entity,
        swing: super::actions::Swing,
        speed: Fixed,
    ) {
        let Some(owner) = self
            .timed_summons
            .iter()
            .find(|s| {
                s.entity == ward && matches!(s.ability, Ab::MASS_SERPENT_WARD | Ab::URNACONDA)
            })
            .map(|s| s.owner)
        else {
            return;
        };
        let extra = self
            .lv_int(owner, &MASS_SERPENT_WARD_V.bonus_attack_targets, 0)
            .max(0) as usize;
        if extra == 0 {
            return;
        }
        let (Some(wpos), Some(stats)) = (self.pos(ward), self.stats.get(ward).copied()) else {
            return;
        };
        let ward_team = self.team.get(ward);
        let mut candidates: Vec<(i64, u32, Entity)> = self
            .entities
            .iter()
            .filter(|&e| {
                e != primary
                    && self.alive(e)
                    && self.team.get(e).is_some()
                    && self.team.get(e) != ward_team
                    && self.kind.get(e).is_some_and(|&k| {
                        let def = dotaoss_core::kind_def(k);
                        def.selectable && def.target_class != dotaoss_core::TargetClass::Ward
                    })
                    && self.can_see_of(ward, e)
                    && !self.is_out_of_world(e)
                    && !self.stats.get(e).is_some_and(|s| s.invulnerable)
                    && !self.attack_immune(e)
                    && self.open_to_attack_from(ward, e)
                    && self.within_reach(ward, e, stats.attack_range)
            })
            .filter_map(|e| Some((self.pos(e)?.distance_squared(wpos), e.index().0, e)))
            .collect();
        candidates.sort_by_key(|&(d2, idx, _)| (d2, idx));
        for (_, _, target) in candidates.into_iter().take(extra) {
            let redirected = self.try_bulwark_redirect(ward, target);
            let mut split_swing = swing.clone();
            let class_pct = self.class_pct_of(ward, redirected);
            split_swing.damage = (stats.damage * class_pct / 100).into();
            self.throw_raw_projectile(ward, redirected, split_swing, speed);
        }
    }

    /// Per-tick Shadow Shaman update: advances in-flight Urnaconda projectiles and cleans stale
    /// Shackles links.
    #[inline(never)]
    pub(crate) fn tick_shadow_shaman(&mut self) {
        if !self.shadow_shaman.urnacondas.is_empty() {
            let flights = std::mem::take(&mut self.shadow_shaman.urnacondas);
            let mut kept = Vec::with_capacity(flights.len());
            for mut f in flights {
                f.pos = move_towards(f.pos, f.target_pos, f.speed_per_tick);
                if f.pos == f.target_pos {
                    let reach = self.ability_reach(f.owner, Ab::URNACONDA, f.impact_radius);
                    let victims: Vec<Entity> = self
                        .entities
                        .iter()
                        .filter(|&e| {
                            self.valid_area_enemy(f.team, e, true)
                                && self.pos(e).is_some_and(|p| {
                                    let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                                    p.within(f.target_pos, reach + hull)
                                })
                        })
                        .collect();
                    for enemy in victims {
                        self.push_spell_hit(
                            Some(f.owner),
                            Ab::URNACONDA,
                            enemy,
                            f.impact_damage,
                            Dk::Magical,
                        );
                    }
                    if self.entities.contains(f.owner) {
                        let mult = self
                            .lv_int(f.owner, &MASS_SERPENT_WARD_V.mega_ward_multiplier_damage, 0)
                            .max(1);
                        self.spawn_serpent_ward(
                            f.owner,
                            Ab::URNACONDA,
                            f.target_pos,
                            usize::from(f.ward_level),
                            f.ward_duration,
                            mult,
                        );
                    }
                } else {
                    kept.push(f);
                }
            }
            self.shadow_shaman.urnacondas = kept;
        }
    }

    #[inline(never)]
    pub(crate) fn teardown_shadow_shaman(&mut self, entity: Entity, full: bool) {
        self.shackles_ends(entity, Target::None);
        self.shadow_shaman
            .shackles
            .retain(|l| l.caster != entity && l.victim != entity);
        if full {
            self.shadow_shaman.urnacondas.retain(|f| f.owner != entity);
        }
    }
}
