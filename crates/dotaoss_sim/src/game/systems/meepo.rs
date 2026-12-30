//! Meepo (`npc_dota_hero_meepo`): Earthbind, Poof, Ransack, Divided We Stand and its linked
//! clones, the Scepter's Dig, and the Shard's Fling.

use dotaoss_core::heroes::meepo::data::{MEEPO_FLING_RELEASE_V, MEEPO_POOF_V};
use dotaoss_core::rules;
use dotaoss_proto::{AbilityId, Inflictor, Target, Vec2};

use crate::engine::Entity;
use crate::game::{FlingHold, World, level_of};

/// Where Divided We Stand's clones step out, around the main Meepo (up to 4 clones at max level).
pub const CLONE_OFFSETS: [(i32, i32); 4] = [(150, 0), (-150, 0), (0, 150), (0, -150)];

/// The linked-death group a seat's Meepos share, keyed by its slot.
pub const MEEPO_GROUP: u32 = 0x4d45_0000;

/// [`dotaoss_core::heroes::meepo::stats::apportion_items`] at the rank `book` holds.
pub fn apportion_carried_items(
    carried: &mut dotaoss_core::Carried,
    book: Option<&crate::game::AbilityBook>,
) {
    if let Some(rank) = divided_we_stand_rank(book) {
        dotaoss_core::heroes::meepo::stats::apportion_items(carried, rank);
    }
}

fn divided_we_stand_rank(book: Option<&crate::game::AbilityBook>) -> Option<usize> {
    book.and_then(|book| {
        book.slots
            .iter()
            .find(|slot| slot.id == AbilityId::DIVIDED_WE_STAND && slot.level > 0)
            .map(|slot| usize::from(slot.level - 1))
    })
}

impl World {
    /// Scales an item proc's `ItemPotency` by Divided We Stand's clone share so proc chances
    /// split across Meepo clones without halving non-proc item debuff potency (such as Skadi).
    pub fn apportion_item_proc_potency(
        &self,
        attacker: Entity,
        potency: dotaoss_core::ItemPotency,
    ) -> dotaoss_core::ItemPotency {
        let Some(rank) = divided_we_stand_rank(self.abilities.get(attacker)) else {
            return potency;
        };
        let share = dotaoss_core::heroes::meepo::stats::share_pct(rank);
        let scaled = i32::from(potency.basis_points()) * share / 100;
        dotaoss_core::ItemPotency::from_bp(scaled.clamp(0, i32::from(u16::MAX)) as u16)
    }

    /// Every living Meepo body of `unit`'s seat: the main hero first, then its clones.
    pub fn meepo_bodies(&self, unit: Entity) -> Vec<Entity> {
        let main = self.meepo_main(unit);
        std::iter::once(main)
            .chain(self.linked_members(main))
            .filter(|&body| self.alive(body))
            .collect()
    }
    pub fn ad_poof_target(&self, caster: Entity, unit: Entity) -> bool {
        self.alive(unit)
            && !self.is_out_of_world(unit)
            && self.team.get(caster) == self.team.get(unit)
            && self
                .pos(caster)
                .zip(self.pos(unit))
                .is_some_and(|(from, to)| {
                    from.within(to, rules::units(dotaoss_core::AD_POOF_RANGE))
                })
    }
    pub fn poof_destination(&self, caster: Entity, target: Target) -> Option<Entity> {
        let drafted = self.drafted_kits.enabled;
        match target {
            Target::Unit(id) => self.of_wire(id).filter(|&unit| {
                if drafted {
                    self.ad_poof_target(caster, unit)
                } else {
                    self.poof_destinations(caster).contains(&unit)
                }
            }),
            Target::Pos(at) => {
                if drafted
                    && !self.pos(caster).is_some_and(|from| {
                        from.within(at, rules::units(dotaoss_core::AD_POOF_RANGE))
                    })
                {
                    return None;
                }
                self.poof_destinations(caster)
                    .into_iter()
                    .filter(|&body| !drafted || self.ad_poof_target(caster, body))
                    .filter_map(|body| Some((self.pos(body)?.distance_squared(at), body)))
                    .min()
                    .map(|(_, body)| body)
            }
            _ => None,
        }
    }
    /// What `carrier` holds, if it holds anything.
    pub fn fling_hold_of(&self, carrier: Entity) -> Option<FlingHold> {
        self.meepo
            .holds
            .iter()
            .find(|hold| hold.carrier == carrier)
            .copied()
    }
    /// What a flung unit shows its thrower's side on its way: nothing before it, and nothing after.
    pub fn fling_sights(&self) -> impl Iterator<Item = (dotaoss_proto::Team, Vec2, i32, bool)> {
        let pushes = (!self.push.is_empty()).then(|| self.push.iter());
        pushes
            .into_iter()
            .flatten()
            .filter(|(_, push)| push.inflictor == Inflictor::Ability(AbilityId::FLING_RELEASE))
            .filter_map(|(unit, push)| {
                let radius = self.lv_int(push.source, &MEEPO_FLING_RELEASE_V.vision_radius, 0);
                Some((push.team, self.pos(unit)?, radius, true))
            })
    }
    /// Poof's cast point is its `cast_duration`, which the cast point talent shortens.
    pub fn poof_cast_point(&self, caster: Entity) -> u32 {
        let level = level_of(self, caster, AbilityId::POOF);
        let ms = self.lv(caster, &MEEPO_POOF_V.cast_duration, level).0;
        u32::try_from(ms).unwrap_or(0)
    }
}
