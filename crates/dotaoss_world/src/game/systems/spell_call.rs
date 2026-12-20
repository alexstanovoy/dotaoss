//! The neutral spells that call something in: units raised, a tornado stood
//! up, a target carried off.

use dotaoss_core::{
    Act, ModifierKind, NeutralAbility, NeutralKind, at_level, clamp_to_map, jungle_upgrades,
    point_ahead, point_along, rules, ticks_of_ms,
};
use dotaoss_proto::{Angle, Inflictor, Target};

use crate::game::{CampHome, Entity, LandingBody, Modifier, StatBonus, World};

use super::spell::Cast;

/// 7.42a Tornado remains for ten seconds from the channel's actual end.
const TORNADO_LINGER_TICKS: u32 = 10 * rules::TICKS_PER_SECOND;

impl World {
    /// Raises units of a kind round the caster, each with the health and the
    /// damage of the spell's level, who live a while. They belong to the
    /// caster's camp (when wild) or the caster's side and owner (when
    /// player-controlled) and come awake onto whoever the caster is set on.
    pub(super) fn summon(&mut self, cast: Cast, act: Act) -> bool {
        let Act::Summon {
            kind,
            count,
            hp,
            damage,
            life_ms,
        } = act
        else {
            return false;
        };
        let (Some(from), Some(&side)) = (self.pos(cast.caster), self.team.get(cast.caster)) else {
            return false;
        };
        let home = self.camp_home.get(cast.caster).copied();
        let owner = self.owner.get(cast.caster).copied();
        let foe = self.target_of(cast.caster);
        let first = self
            .transform
            .get(cast.caster)
            .map_or(0, |transform| i32::from(transform.facing.brads));
        for raised in 0..i32::from(count) {
            let facing = Angle {
                brads: (first + raised * 65536 / i32::from(count)) as u16,
            };
            let desired = point_ahead(from, facing, rules::units(SUMMON_RING));
            let Some(at) = self.place_body(LandingBody::of_def(kind.def(), side), desired) else {
                continue;
            };
            let unit = self.spawn_neutral_home(
                kind,
                at,
                home.and_then(|h| h.camp),
                jungle_upgrades(self.clock(), self.schedule()),
            );
            self.bind_summon_owner(unit, side, home, owner, foe);
            self.stat_bonus.insert(
                unit,
                StatBonus {
                    max_hp: at_level(&hp, cast.level) - kind.def().max_hp,
                    damage: at_level(&damage, cast.level) - kind.def().damage,
                    ..Default::default()
                },
            );
            self.give_timed_life(
                unit,
                ticks_of_ms(life_ms),
                (Some(cast.caster), cast.inflictor()),
            );
        }
        self.settle();
        true
    }

    fn bind_summon_owner(
        &mut self,
        unit: crate::game::Entity,
        side: dotaoss_proto::Team,
        home: Option<CampHome>,
        owner: Option<dotaoss_proto::SlotId>,
        foe: Option<crate::game::Entity>,
    ) {
        if side == dotaoss_proto::Team::Neutral {
            if let Some(home) = home {
                self.camp_home.insert(unit, home);
            }
            if let Some(ai) = self.neutral_ai.get_mut(unit) {
                ai.awake = true;
                ai.roused_by = foe;
            }
        } else {
            self.set_team(unit, side);
            if let Some(slot) = owner {
                self.owner.insert(unit, slot);
            }
            self.camp_home.remove(unit);
            self.neutral_ai.remove(unit);
            if let Some(foe) = foe {
                self.set_target(unit, foe);
            }
        }
    }

    /// Stands a tornado at a spot for a while. It cannot be hurt, and stays
    /// where it was put.
    pub(super) fn tornado(&mut self, cast: Cast, act: Act, target: Target) -> bool {
        let Act::Tornado { kind, speed, .. } = act else {
            return false;
        };
        let Some((_, at, side)) =
            self.validate_point_cast(cast.caster, cast.ability.id(), target, None)
        else {
            return false;
        };
        let home = self.camp_home.get(cast.caster).copied();
        let owner = self.owner.get(cast.caster).copied();
        let ticks = TORNADO_LINGER_TICKS;
        let Some(at) = self.place_body(LandingBody::of_def(kind.def(), side), clamp_to_map(at))
        else {
            return false;
        };
        self.clear_caster_tornados(cast.caster);
        let unit = self.spawn_neutral_home(kind, at, home.and_then(|h| h.camp), 0);
        self.stat_bonus.insert(
            unit,
            StatBonus {
                move_speed: Some(at_level(&speed, cast.level)),
                ..StatBonus::default()
            },
        );
        if side != dotaoss_proto::Team::Neutral {
            self.set_team(unit, side);
            if let Some(slot) = owner {
                self.owner.insert(unit, slot);
            }
            self.camp_home.remove(unit);
            self.neutral_ai.remove(unit);
        }
        let by = (Some(cast.caster), cast.inflictor());
        self.give_timed_life(unit, ticks, by);
        self.put_modifier(
            unit,
            Modifier::new(ModifierKind::Shielded, by.0, by.1, Some(ticks)),
        );
        self.settle();
        true
    }

    pub(super) fn tornado_of(&self, caster: Entity, ability: NeutralAbility) -> Option<Entity> {
        let spell = Some(Inflictor::Ability(ability.id()));
        self.neutral.iter().find_map(|(unit, &kind)| {
            (kind == NeutralKind::WildkinTornado
                && self.modifiers.get(unit).is_some_and(|mods| {
                    mods.active().any(|held| {
                        held.kind == ModifierKind::TimedLife
                            && held.source == Some(caster)
                            && held.inflictor == spell
                    })
                }))
            .then_some(unit)
        })
    }

    pub(super) fn set_tornado_lifetime(
        &mut self,
        caster: Entity,
        ability: NeutralAbility,
        channel_left: u32,
    ) {
        let Some(tornado) = self.tornado_of(caster, ability) else {
            return;
        };
        let clock = channel_left + TORNADO_LINGER_TICKS;
        if let Some(mods) = self.modifiers.get_mut(tornado) {
            let spell = Some(Inflictor::Ability(ability.id()));
            for held in mods
                .0
                .iter_mut()
                .filter(|held| held.source == Some(caster) && held.inflictor == spell)
            {
                held.ticks_left = crate::game::OptTicks::some(clock);
                held.ticks_total = crate::game::OptTicks::some(clock);
            }
        }
    }

    /// Starts carrying the target along the direction chosen by the cast.
    ///
    /// Dota's push is forced movement that crosses cliffs and trees; the
    /// target here is held still while it is carried, as a hook's catch is,
    /// and ends on the last open ground on the way.
    pub(super) fn push_away(&mut self, cast: Cast, act: Act, target: Target) -> bool {
        let Act::Push { distance, speed } = act else {
            return false;
        };
        let resolved = self.cast_commit(cast.caster, cast.ability.id(), target);
        let Some((on, at)) = resolved.unit.zip(resolved.point) else {
            return false;
        };
        if self.stats.get(on).is_some_and(|s| s.forced_move_immune)
            || self.push.get(on).is_some_and(|p| p.carries())
        {
            return true;
        }
        let away = match target {
            Target::VectorUnit { .. } => resolved.vector_end.unwrap_or(at),
            // Old neutral AI rules provide only the victim. Their direction is radial.
            Target::Unit(_) => {
                let Some(from) = self.pos(cast.caster) else {
                    return false;
                };
                at + (at - from)
            }
            _ => return false,
        };
        if away == at {
            return true;
        }
        let aim = clamp_to_map(point_along(at, away, rules::units(distance)));
        let push = self.push_from(
            cast.caster,
            Inflictor::Ability(cast.ability.id()),
            [at, aim],
            dotaoss_proto::Fixed::from_int(speed),
        );
        self.start_forced_motion(on, push);
        true
    }
}

/// How far from its summoner a summoned unit stands.
const SUMMON_RING: i32 = 100;
