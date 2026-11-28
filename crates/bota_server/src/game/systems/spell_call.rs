//! The neutral spells that call something in: units raised, a tornado stood
//! up, a target carried off.

use bota_core::{
    Act, ModifierKind, at_level, clamp_to_map, jungle_upgrades, point_ahead, point_along, rules,
    ticks_of_ms,
};
use bota_proto::{Angle, Inflictor, Target, Vec2};

use crate::game::{CampHome, LandingBody, Modifier, Push, StatBonus, World};

use super::spell::Cast;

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
        side: bota_proto::Team,
        home: Option<CampHome>,
        owner: Option<bota_proto::SlotId>,
        foe: Option<crate::game::Entity>,
    ) {
        if side == bota_proto::Team::Neutral {
            if let Some(home) = home {
                self.camp_home.insert(
                    unit,
                    CampHome {
                        camp: home.camp,
                        home: home.home,
                    },
                );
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
        let Act::Tornado { kind, life_ms } = act else {
            return false;
        };
        let (Target::Pos(at), Some(&side)) = (target, self.team.get(cast.caster)) else {
            return false;
        };
        let home = self.camp_home.get(cast.caster).copied();
        let owner = self.owner.get(cast.caster).copied();
        let ticks = ticks_of_ms(life_ms);
        let Some(at) = self.place_body(LandingBody::of_def(kind.def(), side), clamp_to_map(at))
        else {
            return false;
        };
        self.clear_caster_tornados(cast.caster);
        let unit = self.spawn_neutral_home(kind, at, home.and_then(|h| h.camp), 0);
        if side != bota_proto::Team::Neutral {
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

    /// Starts carrying the target away from the caster, along the line from
    /// the caster through it.
    ///
    /// Dota's push is forced movement that crosses cliffs and trees; the
    /// target here is held still while it is carried, as a hook's catch is,
    /// and ends on the last open ground on the way.
    pub(super) fn push_away(&mut self, cast: Cast, act: Act, target: Target) -> bool {
        let Act::Push { distance, speed } = act else {
            return false;
        };
        let Some(on) = self.unit_aimed_at(target) else {
            return false;
        };
        if self.stats.get(on).is_some_and(|s| s.forced_move_immune)
            || self.push.get(on).is_some_and(|p| p.carries())
        {
            return true;
        }
        let (Some(from), Some(at)) = (self.pos(cast.caster), self.pos(on)) else {
            return false;
        };
        let away: Vec2 = if from == at {
            at + Vec2::from_ints(1, 0)
        } else {
            at + (at - from)
        };
        let aim = clamp_to_map(point_along(at, away, rules::units(distance)));
        let _ = self.start_forced_motion(
            on,
            Push {
                effect: None,
                kind: crate::game::PushKind::Carry,
                phase: crate::game::PushPhase::Ground,
                team: self
                    .team
                    .get(cast.caster)
                    .copied()
                    .unwrap_or(bota_proto::Team::Neutral),
                source: cast.caster,
                inflictor: Inflictor::Ability(cast.ability.id()),
                aim,
                speed: bota_proto::Fixed::from_int(speed),
                clear: at,
            },
        );
        true
    }
}

/// How far from its summoner a summoned unit stands.
const SUMMON_RING: i32 = 100;
