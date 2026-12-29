//! Ground spells told only by what Dota draws for them.
//!
//! A spell that lies on the ground rests on a thinker, a unit nobody sees. Dota sends some of
//! those units and keeps others back, and then only the effect drawn on the ground says where the
//! spell lies.

use std::sync::LazyLock;

use dotadem::Handle;
use dotadem::kinds::particle_messages;
use dotadem::message::particles::ParticleManager;
use dotaoss_proto::{AbilityId, Fixed, GroundZoneView, Inflictor, Team, Ticks, Vec2, ZoneShape};
use rustc_hash::FxHashMap;

use crate::catalogue::catalogue;
use crate::fields::{deadline_to_ticks_left, source2_to_vec2};
use crate::modifiers::LiveModifier;

/// Effects remembered at once. A match draws a few dozen together: the trails of a Surge cast on a
/// whole team are the most.
const MAX_DRAWN: usize = 1024;
/// How long, in seconds, a spell's effect and the word of its thinker may lie apart. Both come of
/// one cast, and the replay is written every other tick.
const SAME_CAST_SECS: f32 = 0.2;
/// The points an effect has that this module reads.
const POINTS: usize = 6;
/// How far apart the circles that stand for a line of fire lie, and how many there are at most,
/// as the server tells its own.
const LINE_STEP: i32 = 200;
const MAX_LINE_CIRCLES: i64 = 8;
/// Upper bound on any particle-reported ground-zone radius so crafted control points cannot
/// expand a fogged zone across the map to bypass FoW visibility checks.
const MAX_DRAWN_RADIUS: f32 = 2_000.0;

/// Where an effect holds a number: a control point, and which of its three coordinates.
#[derive(Clone, Copy)]
struct Held {
    point: usize,
    axis: usize,
}

const fn held(point: usize, axis: usize) -> Held {
    Held { point, axis }
}

#[derive(Clone, Copy)]
enum Rests {
    /// On a thinker told of but never sent, which says whose the spell is and how long it lasts.
    OnThinker,
    /// On nothing the replay tells: the effect itself holds the seconds the spell lasts and, for a
    /// line, the point where that ends.
    OnItself {
        seconds: Held,
        line_end: Option<usize>,
    },
}

/// A spell and the effect drawn where it lies.
struct Drawing {
    /// The plain effect, and those cosmetics put in its place.
    effects: &'static [&'static str],
    ability: &'static str,
    place: usize,
    radius: Option<Held>,
    rests: Rests,
}

static DRAWINGS: [Drawing; 10] = [
    Drawing {
        effects: &[
            "particles/units/heroes/hero_ancient_apparition/ancient_ice_vortex.vpcf",
            "particles/econ/items/ancient_apparition/aa_monster/aa_monster_ice_vortex.vpcf",
            "particles/econ/items/ancient_apparition/ancient_apparation_ti8/ancient_ice_vortex_ti8.vpcf",
        ],
        ability: "ancient_apparition_ice_vortex",
        place: 0,
        radius: Some(held(5, 0)),
        rests: Rests::OnThinker,
    },
    Drawing {
        effects: &["particles/neutral_fx/black_dragon_fireball.vpcf"],
        ability: "black_dragon_fireball",
        place: 0,
        radius: Some(held(2, 1)),
        rests: Rests::OnThinker,
    },
    Drawing {
        effects: &["particles/units/heroes/hero_dragon_knight/dragon_knight_shard_fireball.vpcf"],
        ability: "dragon_knight_fireball",
        place: 0,
        radius: None,
        rests: Rests::OnThinker,
    },
    Drawing {
        effects: &["particles/units/heroes/hero_enigma/enigma_midnight_pulse.vpcf"],
        ability: "enigma_midnight_pulse",
        place: 0,
        radius: Some(held(1, 0)),
        rests: Rests::OnThinker,
    },
    Drawing {
        effects: &[
            "particles/units/heroes/hero_snapfire/hero_snapfire_ultimate_linger.vpcf",
            "particles/econ/items/snapfire/snapfire_frostivus_2023/snapfire_frostivus_ultimate_linger.vpcf",
            "particles/econ/items/rubick/rubick_arcana/rbck_arcana_ultimate_linger.vpcf",
        ],
        ability: "snapfire_mortimer_kisses",
        place: 0,
        radius: None,
        rests: Rests::OnThinker,
    },
    // The shells fly from the first point to the second.
    Drawing {
        effects: &[
            "particles/units/heroes/hero_sniper/sniper_shrapnel_launch.vpcf",
            "particles/econ/items/sniper/sniper_fall20_immortal/sniper_fall20_immortal_shrapnel_launch.vpcf",
        ],
        ability: "sniper_shrapnel",
        place: 1,
        radius: None,
        rests: Rests::OnThinker,
    },
    Drawing {
        effects: &[
            "particles/units/heroes/hero_warlock/warlock_rain_of_chaos_start.vpcf",
            "particles/units/heroes/hero_rubick/rubick_rain_of_chaos_start.vpcf",
        ],
        ability: "warlock_rain_of_chaos",
        place: 0,
        radius: None,
        rests: Rests::OnThinker,
    },
    Drawing {
        effects: &["particles/units/heroes/hero_dark_seer/dark_seer_surge_trail.vpcf"],
        ability: "dark_seer_surge",
        place: 0,
        radius: Some(held(3, 0)),
        rests: Rests::OnItself {
            seconds: held(2, 0),
            line_end: None,
        },
    },
    Drawing {
        effects: &[
            "particles/units/heroes/hero_dawnbreaker/dawnbreaker_converge_burning_trail.vpcf",
        ],
        ability: "dawnbreaker_converge",
        place: 0,
        radius: Some(held(3, 0)),
        rests: Rests::OnItself {
            seconds: held(2, 0),
            line_end: None,
        },
    },
    Drawing {
        effects: &[
            "particles/units/heroes/hero_jakiro/jakiro_macropyre.vpcf",
            "particles/units/heroes/hero_rubick/rubick_macropyre.vpcf",
            "particles/econ/items/jakiro/jakiro_ti10_immortal/jakiro_ti10_macropyre.vpcf",
        ],
        ability: "jakiro_macropyre",
        place: 0,
        radius: Some(held(4, 0)),
        rests: Rests::OnItself {
            seconds: held(2, 0),
            line_end: Some(1),
        },
    },
];

/// A drawing with its spell's id, by the hash Dota sends for the effect's name.
static BY_EFFECT: LazyLock<FxHashMap<u64, (&'static Drawing, AbilityId)>> = LazyLock::new(|| {
    let mut by_effect = FxHashMap::default();
    for drawing in &DRAWINGS {
        let Some(ability) = catalogue().ability_by_key(drawing.ability) else {
            continue;
        };
        for effect in drawing.effects {
            by_effect.insert(dotadem::name_hash::resource_id(effect), (drawing, ability));
        }
    }
    by_effect
});

/// Where a spell on the ground lies, and how wide it is if what is drawn there says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Spot {
    pub center: Vec2,
    pub radius: Option<i32>,
}

struct Drawn {
    /// Dota's number for the effect, until it is done with it and may give it to another.
    index: Option<u32>,
    drawing: &'static Drawing,
    ability: AbilityId,
    owner: Option<u32>,
    points: [Option<[f32; 3]>; POINTS],
    /// The game time of the first snapshot after it was drawn.
    since: Option<f32>,
    /// The modifier it was found to belong to, by its unit and serial number.
    thinker: Option<(u32, i32)>,
    side: Option<Team>,
}

impl Drawn {
    fn number(&self, held: Held) -> Option<f32> {
        self.points[held.point]
            .map(|point| point[held.axis])
            .filter(|number| number.is_finite() && *number > 0.0)
    }

    fn radius(&self) -> Option<i32> {
        self.drawing
            .radius
            .and_then(|held| self.number(held))
            .map(|radius| radius.clamp(0.0, MAX_DRAWN_RADIUS).round() as i32)
    }

    fn at(&self, point: usize) -> Option<Vec2> {
        let [x, y, _] = self.points[point]?;
        Some(source2_to_vec2(f64::from(x), f64::from(y)))
    }

    fn spot(&self) -> Option<Spot> {
        Some(Spot {
            center: self.at(self.drawing.place)?,
            radius: self.radius(),
        })
    }

    /// How long a spell that rests on itself has left. One on a thinker is for the thinker to say.
    #[allow(
        clippy::float_arithmetic,
        reason = "computing a drawn spell's end from Source 2 GameTime_t"
    )]
    fn ticks_left(&self, now_secs: f32) -> Option<u32> {
        let Rests::OnItself { seconds, .. } = self.drawing.rests else {
            return None;
        };
        let ends = self.since? + self.number(seconds)?;
        Some(deadline_to_ticks_left(ends, now_secs)).filter(|&ticks| ticks > 0)
    }

    /// Whether anything may still ask for it.
    fn lasts(&self, now_secs: f32) -> bool {
        match self.drawing.rests {
            Rests::OnThinker => self.thinker.is_some() || self.lag(now_secs) <= SAME_CAST_SECS,
            Rests::OnItself { .. } => self.since.is_none() || self.ticks_left(now_secs).is_some(),
        }
    }

    #[allow(
        clippy::float_arithmetic,
        reason = "comparing Source 2 GameTime_t moments of one cast"
    )]
    fn lag(&self, secs: f32) -> f32 {
        self.since.map_or(0.0, |since| (secs - since).abs())
    }
}

/// The effects now drawn on the ground.
#[derive(Default)]
pub(crate) struct GroundEffects {
    drawn: Vec<Drawn>,
}

impl GroundEffects {
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.drawn.is_empty()
    }

    pub(crate) fn observe(&mut self, message: &ParticleManager<'_>) {
        let (Some(index), Some(kind)) = (message.index, message.event_type) else {
            return;
        };
        match kind.0 {
            particle_messages::CREATE => {
                self.forget(index);
                if let Ok(Some(create)) = message.create_particle()
                    && self.drawn.len() < MAX_DRAWN
                    && let Some(&(drawing, ability)) = create
                        .particle_name_index
                        .and_then(|name| BY_EFFECT.get(&name))
                {
                    self.drawn.push(Drawn {
                        index: Some(index),
                        drawing,
                        ability,
                        owner: create
                            .entity_handle_for_modifiers
                            .filter(|&raw| Handle::from_raw(raw).is_valid()),
                        points: [None; POINTS],
                        since: None,
                        thinker: None,
                        side: None,
                    });
                }
            }
            particle_messages::UPDATE_TRANSFORM => {
                if let Some(drawn) = self
                    .drawn
                    .iter_mut()
                    .find(|drawn| drawn.index == Some(index))
                    && let Ok(Some(update)) = message.update_particle_transform()
                    && let Some(point) = update
                        .control_point
                        .and_then(|point| usize::try_from(point).ok())
                        .and_then(|point| drawn.points.get_mut(point))
                    && let Ok(Some(at)) = update.position()
                    && let (Some(x), Some(y)) = (at.x, at.y)
                    && x.is_finite()
                    && y.is_finite()
                {
                    *point = Some([x, y, at.z.filter(|z| z.is_finite()).unwrap_or(0.0)]);
                }
            }
            particle_messages::DESTROY => self.forget(index),
            _ => {}
        }
    }

    fn forget(&mut self, index: u32) {
        // What rests on a thinker lasts as long as that does, whatever becomes of the drawing: a
        // launch is over long before its shells are.
        self.drawn.retain_mut(|drawn| {
            let done = drawn.index == Some(index);
            if done {
                drawn.index = None;
            }
            !done || matches!(drawn.drawing.rests, Rests::OnThinker)
        });
    }

    /// Dates what was drawn since the last snapshot and drops what is over. `stands` tells of a
    /// thinker, by its unit and serial number, whether its modifier is still there.
    pub(crate) fn advance(&mut self, now_secs: f32, stands: impl Fn(u32, i32) -> bool) {
        self.drawn.retain_mut(|drawn| {
            drawn.since.get_or_insert(now_secs);
            drawn.lasts(now_secs)
                && drawn
                    .thinker
                    .is_none_or(|(unit, serial)| stands(unit, serial))
        });
    }

    /// Where the spell of a thinker that was never sent lies: at the effect of the same spell drawn
    /// when the thinker was made.
    pub(crate) fn spot(&mut self, thinker: &LiveModifier, ability: AbilityId) -> Option<Spot> {
        let key = (thinker.parent_handle, thinker.serial_num);
        if let Some(drawn) = self.drawn.iter().find(|drawn| drawn.thinker == Some(key)) {
            return drawn.spot();
        }
        let drawn = self
            .drawn
            .iter_mut()
            .filter(|drawn| drawn.ability == ability)
            .filter(|drawn| drawn.thinker.is_none())
            .filter(|drawn| matches!(drawn.drawing.rests, Rests::OnThinker))
            .filter(|drawn| drawn.owner.is_none() || drawn.owner == thinker.caster_handle)
            .filter(|drawn| drawn.lag(thinker.creation_time) <= SAME_CAST_SECS)
            .min_by(|one, other| {
                let lag = |drawn: &Drawn| drawn.lag(thinker.creation_time);
                lag(one).total_cmp(&lag(other))
            })?;
        drawn.thinker = Some(key);
        drawn.spot()
    }

    /// The spells that rest on nothing else told. `side_at` tells whose a spell is from the unit it
    /// was drawn for, if that says so, or else from what stands where it lies.
    pub(crate) fn zones(
        &mut self,
        now_secs: f32,
        mut side_at: impl FnMut(Option<u32>, AbilityId, Vec2) -> Option<Team>,
    ) -> Vec<GroundZoneView> {
        let mut zones = Vec::new();
        for drawn in &mut self.drawn {
            let Rests::OnItself { line_end, .. } = drawn.drawing.rests else {
                continue;
            };
            let (Some(ticks_left), Some(spot)) = (drawn.ticks_left(now_secs), drawn.spot()) else {
                continue;
            };
            if drawn.side.is_none() {
                drawn.side = side_at(drawn.owner, drawn.ability, spot.center);
            }
            let (Some(team), Some(radius)) = (drawn.side, spot.radius) else {
                continue;
            };
            let end = line_end.and_then(|point| drawn.at(point));
            let base_id = 0x8000_0000 | ((drawn.index.unwrap_or(0) & 0x07FF_FFFF) << 4);
            zones.extend(
                circles_along(spot.center, end.unwrap_or(spot.center))
                    .enumerate()
                    .map(|(seg, center)| GroundZoneView {
                        id: base_id | ((seg as u32) & 0xF),
                        inflictor: Inflictor::Ability(drawn.ability),
                        team,
                        at: center,
                        shape: ZoneShape::Circle { radius },
                        host: None,
                        remaining: Ticks::new(ticks_left),
                        formation: Ticks::ZERO,
                    }),
            );
        }
        zones
    }
}

/// The circles that stand for a line on the ground, evenly spread from one end to the other.
fn circles_along(start: Vec2, end: Vec2) -> impl Iterator<Item = Vec2> {
    let across = i64::from(end.x.raw) - i64::from(start.x.raw);
    let along = i64::from(end.y.raw) - i64::from(start.y.raw);
    let length = (i128::from(across).pow(2) + i128::from(along).pow(2))
        .unsigned_abs()
        .isqrt();
    let step = Fixed::from_int(LINE_STEP).raw.unsigned_abs();
    let circles = i64::try_from(length / u128::from(step))
        .unwrap_or(MAX_LINE_CIRCLES)
        .saturating_add(1)
        .clamp(1, MAX_LINE_CIRCLES);
    (0..circles).map(move |circle| {
        let between = |from: Fixed, length: i64| Fixed {
            raw: (i64::from(from.raw) + length * circle / (circles - 1).max(1)) as i32,
        };
        Vec2 {
            x: between(start.x, across),
            y: between(start.y, along),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_from_one_end_of_all_places_to_the_other_goes_through_both() {
        let [least, most] = [i32::MIN, i32::MAX].map(|raw| Fixed { raw });
        let (start, end) = (Vec2 { x: least, y: most }, Vec2 { x: most, y: least });
        let circles: Vec<_> = circles_along(start, end).collect();
        assert_eq!(circles.len() as i64, MAX_LINE_CIRCLES);
        assert_eq!(circles.first(), Some(&start));
        assert_eq!(circles.last(), Some(&end));
    }
}
