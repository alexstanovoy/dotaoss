//! The Black Dragon's Searing Swoop (Dota 7.42): the dragon flies a loop towards its aim and back
//! where it rose, dropping fires along the way that burn whoever stands in them.
//!
//! The loop is an ellipse through the dragon's spot, `dive_length` long along the aim and
//! `dive_width` across, flown at an even turn in `dive_duration`. Once it rises the dragon does
//! nothing else, and nobody can call it back; a stun, a hex, a Cyclone, a banish or a push ends
//! the flight where it is. Each `fireball_spacing` units flown, from the moment it rises, it drops
//! a fire `fireball_forward_offset` ahead of itself. The trail burns on one clock, every
//! `burn_interval` from the cast: an enemy standing in any of its lit fires then takes `damage` a
//! second for that interval, magical, once however many fires it stands in.

use dotaoss_core::{
    Act, Damage, NeutralAbility, Spell, at_level, facing_towards, isqrt64, point_ahead,
};
use dotaoss_core::{clamp_to_map, ticks_of_ms};
use dotaoss_proto::{AbilityId, Angle, DamageKind, Fixed, Inflictor, Target, Vec2};

use super::spell::Cast;
use crate::game::{Entity, MAX_SWOOP_FIRES, SearingSwoop, SwoopFire, World};

/// A quarter turn, in brads: the loop's width lies across its aim.
const QUARTER_TURN: u16 = 16_384;

/// What a swooping spell's data says, if `ability` is one.
fn swoop_of(ability: AbilityId) -> Option<Act> {
    match NeutralAbility::of(ability).map(NeutralAbility::spell) {
        Some(&Spell::Cast {
            act: act @ Act::Swoop { .. },
            ..
        }) => Some(act),
        _ => None,
    }
}

impl World {
    /// Whether `unit` is flying a Searing Swoop's loop. On it the dragon does nothing else: the
    /// cast's backswing ends as it rises.
    pub fn is_searing_swooping(&self, unit: Entity) -> bool {
        self.owned_effects
            .records
            .searing_swoops
            .iter()
            .any(|swoop| swoop.flying && swoop.caster == unit)
    }

    /// Sends the caster up on its loop towards the spot aimed at.
    pub fn start_searing_swoop(&mut self, cast: Cast, act: Act, target: Target) -> bool {
        let Act::Swoop {
            length,
            width,
            dive_ms,
            radius,
            interval_ms,
            ..
        } = act
        else {
            return false;
        };
        if self.is_searing_swooping(cast.caster) {
            return false;
        }
        let ability = cast.ability.id();
        let Some((from, to, team)) = self.validate_point_cast(cast.caster, ability, target, None)
        else {
            return false;
        };
        let facing = if to == from {
            self.facing_of(cast.caster)
        } else {
            facing_towards(from, to)
        };
        let across = Angle {
            brads: facing.brads.wrapping_add(QUARTER_TURN),
        };
        let half_width = Fixed {
            raw: self.ability_reach(cast.caster, ability, width).raw / 2,
        };
        let flight = ticks_of_ms(dive_ms).max(1);
        self.register_owned_record(SearingSwoop {
            caster: cast.caster,
            team,
            ability,
            level: cast.level,
            origin: from,
            axis: point_ahead(Vec2::ZERO, facing, dotaoss_core::rules::units(length)),
            across: point_ahead(Vec2::ZERO, across, half_width),
            flight,
            flown_ticks: 0,
            flying: true,
            last: from,
            flown: Fixed::ZERO,
            fire_radius: self.ability_reach(cast.caster, ability, radius),
            next_burn: self.tick + ticks_of_ms(interval_ms).max(1),
            fires: Vec::with_capacity(MAX_SWOOP_FIRES),
        });
        self.put_modifier(
            cast.caster,
            crate::game::Modifier::new(
                dotaoss_core::ModifierKind::Marker {
                    effect: dotaoss_proto::EffectId::BLACK_DRAGON_FIREBALL_DIVE,
                },
                Some(cast.caster),
                Some(Inflictor::Ability(ability)),
                Some(flight),
            ),
        );
        self.forget_walk(cast.caster);
        true
    }

    /// Flies every Searing Swoop a tick on and burns its trail when due; a trail whose dragon has
    /// landed and whose fires are all out is gone.
    pub fn tick_searing_swoops(&mut self) {
        self.advance_owned_records(|world, swoop: &mut SearingSwoop| {
            let Some(act) = swoop_of(swoop.ability) else {
                return false;
            };
            if swoop.flying {
                world.fly_searing_swoop(swoop, act);
            }
            world.burn_searing_swoop(swoop, act);
            swoop.flying || swoop.fires.iter().any(|fire| fire.until > world.tick)
        })
    }

    /// Whether something stops a dragon on its loop: its death, or a disable.
    fn swoop_broken_off(&self, caster: Entity) -> bool {
        !self.alive(caster)
            || self.held(caster)
            || self.hexed(caster)
            || self.is_cycloned(caster)
            || self.is_out_of_world(caster)
    }

    /// Carries the dragon one tick along its loop, dropping the fires it has flown far enough for;
    /// it lands where the loop ends, or where it was broken off.
    fn fly_searing_swoop(&mut self, swoop: &mut SearingSwoop, act: Act) {
        let Act::Swoop {
            spacing,
            ahead,
            burn_ms,
            ..
        } = act
        else {
            return;
        };
        if self.swoop_broken_off(swoop.caster) {
            self.land_searing_swoop(swoop);
            return;
        }
        swoop.flown_ticks += 1;
        let next = loop_point(swoop, swoop.flown_ticks);
        let heading = if next == swoop.last {
            self.facing_of(swoop.caster)
        } else {
            facing_towards(swoop.last, next)
        };
        let step = isqrt64(swoop.last.distance_squared(next)).min(i64::from(i32::MAX)) as i32;
        swoop.flown.raw = swoop.flown.raw.saturating_add(step);
        swoop.last = next;
        if let Some(transform) = self.transform.get_mut(swoop.caster) {
            transform.step_to(next);
            transform.facing = heading;
        }
        let gap = dotaoss_core::rules::units(spacing).raw.max(1);
        let burns = ticks_of_ms(at_level(&burn_ms, swoop.level));
        while swoop.fires.len() < MAX_SWOOP_FIRES
            && swoop.flown.raw >= gap * swoop.fires.len() as i32
        {
            let zone_id = self.alloc_zone_id();
            swoop.fires.push(SwoopFire {
                at: clamp_to_map(point_ahead(
                    next,
                    heading,
                    dotaoss_core::rules::units(ahead),
                )),
                until: self.tick + burns,
                zone_id,
            });
        }
        if swoop.flown_ticks >= swoop.flight {
            self.land_searing_swoop(swoop);
        }
    }

    /// Ends a dragon's flight where it is, on ground it may stand on.
    fn land_searing_swoop(&mut self, swoop: &mut SearingSwoop) {
        swoop.flying = false;
        self.remove_effect(
            swoop.caster,
            crate::game::RemovalReason::Expired,
            dotaoss_proto::EffectId::BLACK_DRAGON_FIREBALL_DIVE,
        );
        if self.alive(swoop.caster)
            && let Some(at) = self.pos(swoop.caster)
        {
            self.land_forced_move(swoop.caster, at);
        }
    }

    /// Burns, when it is due, every enemy standing in a lit fire of the trail, once each.
    fn burn_searing_swoop(&mut self, swoop: &mut SearingSwoop, act: Act) {
        let Act::Swoop {
            dps, interval_ms, ..
        } = act
        else {
            return;
        };
        if self.tick < swoop.next_burn {
            return;
        }
        swoop.next_burn = self.tick + ticks_of_ms(interval_ms).max(1);
        let now = self.tick;
        let burnt: Vec<Entity> =
            self.entities
                .iter()
                .filter(|&foe| {
                    self.is_foe(swoop.caster, foe)
                        && self.spell_reaches(swoop.ability, foe)
                        && self.pos(foe).is_some_and(|at| {
                            swoop.fires.iter().any(|fire| {
                                fire.until > now && at.within(fire.at, swoop.fire_radius)
                            })
                        })
                })
                .collect();
        let amount = Damage::whole(at_level(&dps, swoop.level)).ratio(i64::from(interval_ms), 1000);
        for foe in burnt {
            self.put_modifier(
                foe,
                crate::game::Modifier::new(
                    dotaoss_core::ModifierKind::Marker {
                        effect: dotaoss_proto::EffectId::BLACK_DRAGON_FIREBALL_BURN,
                    },
                    Some(swoop.caster),
                    Some(Inflictor::Ability(swoop.ability)),
                    Some(ticks_of_ms(interval_ms).max(1) + 1),
                ),
            );
            self.push_hit(
                Some(swoop.caster),
                foe,
                amount,
                DamageKind::Magical,
                Some(Inflictor::Ability(swoop.ability)),
            );
        }
    }
}

/// Where the loop has the dragon `ticks` into its flight: out along the axis and back, swung to
/// one side across it, at an even turn.
fn loop_point(swoop: &SearingSwoop, ticks: u32) -> Vec2 {
    let turn = u64::from(ticks.min(swoop.flight)) * 65_536 / u64::from(swoop.flight.max(1));
    let trig = point_ahead(Vec2::ZERO, Angle { brads: turn as u16 }, Fixed::ONE);
    let out = Fixed {
        raw: (Fixed::ONE.raw - trig.x.raw) / 2,
    };
    clamp_to_map(swoop.origin + swoop.axis * out + swoop.across * trig.y)
}
