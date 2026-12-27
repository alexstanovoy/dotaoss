//! Batrider (`npc_dota_hero_batrider`):
//! - Q — Sticky Napalm (`batrider_sticky_napalm`)
//! - W — Flamebreak (`batrider_flamebreak`)
//! - E — Firefly (`batrider_firefly`)
//! - Innate — Smoldering Resin (`batrider_smoldering_resin`)
//! - R — Flaming Lasso (`batrider_flaming_lasso`)

use dotaoss_core::rules as r;
use dotaoss_proto::{AbilityId as Ab, Fixed, Inflictor, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{CastOrigin, IdleState, World};

pub const MAX_FIREFLY_CASTS: usize = 512;
/// Dota's Firefly burns for the first time the third tick after it is cast, a whole beat before
/// its half second interval first falls (`wsb_per1`: ticks 3, 18, 33, ... from the cast's own).
pub const FIREFLY_FIRST_PULSE_TICKS: u32 = 3;
pub const MAX_FIREFLY_PATH: usize = 15 * r::TICKS_PER_SECOND as usize + 1;
pub const MAX_LASSOS: usize = 16;

/// The burning path and values of one Firefly cast.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FireflyTrail {
    pub owner: Entity,
    pub team: Team,
    pub path: Vec<Vec2>,
    pub radius: Fixed,
    pub tree_radius: i32,
    pub damage: i32,
    pub interval: u32,
    pub started: u32,
    pub duration: u32,
    pub drawing: bool,
}

impl FireflyTrail {
    /// Lengthens the path to `at`, giving up its oldest point once it is as long as any one flight.
    pub fn draw_to(&mut self, at: Vec2) {
        if self.path.len() + 1 >= MAX_FIREFLY_PATH {
            self.path.remove(0);
        }
        self.path.push(at);
    }
}

/// One active Flaming Lasso drag (plus optional Scepter secondary tether).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FlamingLasso {
    pub caster: Entity,
    pub primary: Entity,
    pub secondary: Option<Entity>,
    pub caster_prev: Vec2,
    pub drag_distance: i32,
    pub break_distance: i32,
    pub damage_left: i32,
    pub pulses_left: u32,
    pub tick_interval: u16,
    pub next_tick_in: u16,
    pub remaining_ticks: u32,
    pub origin: CastOrigin,
}

impl FlamingLasso {
    pub fn holds(&self, victim: Entity) -> bool {
        self.primary == victim || self.secondary == Some(victim)
    }

    /// Lets go of `victim`: the lasso goes on with whoever else it holds. Whether there is anybody.
    pub fn let_go(&mut self, victim: Entity) -> bool {
        if self.secondary == Some(victim) {
            self.secondary = None;
        } else if self.primary == victim {
            let Some(other) = self.secondary.take() else {
                return false;
            };
            self.primary = other;
        }
        true
    }
}

/// Match-scoped runtime state for Batrider's abilities; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState, StateHash)]
pub struct BatriderState {
    #[state_hash(ext = 0x21)]
    pub firefly_trails: Vec<FireflyTrail>,
    #[state_hash(ext = 0x22)]
    pub lassos: Vec<FlamingLasso>,
}

pub fn excludes_napalm(inflictor: Option<Inflictor>) -> bool {
    match inflictor {
        Some(Inflictor::Ability(Ab::STICKY_NAPALM)) => true,
        Some(Inflictor::Item(item)) => dotaoss_core::item_def(item).is_some_and(|data| {
            matches!(
                data.key,
                "item_radiance"
                    | "item_orb_of_venom"
                    | "item_orb_of_corrosion"
                    | "item_urn_of_shadows"
                    | "item_spirit_vessel"
                    | "item_blood_grenade"
                    | "item_cloak_of_flames"
            )
        }),
        _ => false,
    }
}

impl World {
    pub fn end_lassos_where(&mut self, pred: impl Fn(&FlamingLasso) -> bool) {
        let mut ended = Vec::new();
        self.batrider.lassos.retain(|l| {
            if pred(l) {
                ended.push(*l);
                false
            } else {
                true
            }
        });
        for l in ended {
            self.release_lasso(l);
        }
    }
}
