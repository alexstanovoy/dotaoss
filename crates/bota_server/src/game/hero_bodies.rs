//! Whose hero each body is: the one place that tells a seat's primary hero from the other bodies
//! it fields (Tempest Double, Meepo clones, the Spirit Bear, Brewlings, illusions).
//!
//! Three questions stay apart here because Dota answers them apart:
//! - [`World::is_primary_hero`]: the seat's own hero, the one body that dies for the scoreboard,
//!   feeds permanent kill stacks and steals, and is announced;
//! - [`World::is_non_illusion_hero`]: any hero body that is no illusion, which combat hero rules
//!   (Decay, Duel, Track, Magic Stick, ...) treat as a hero;
//! - [`World::upgrade_holder`]: the seat whose consumed Aghanim's and Moon Shard a body carries.

use bota_proto::SlotId;

use crate::game::{Entity, HeroBodyRole, Seat, World};

impl World {
    /// Whether `entity` is a seat's own hero: never a Tempest Double, a Meepo clone or an
    /// illusion. Permanent kill stacks, steals, the scoreboard and Wraith Delay ask this.
    pub fn is_primary_hero(&self, entity: Entity) -> bool {
        self.seats.iter().any(|seat| seat.unit == Some(entity))
    }

    /// Whether `entity` is a hero body and no illusion: the main hero, a Tempest Double or a
    /// Meepo clone. What wears Dota's `modifier_illusion` is a hero to look at alone.
    pub fn is_non_illusion_hero(&self, entity: Entity) -> bool {
        self.is_hero(entity) && !self.wears_illusion(entity)
    }

    /// The seat whose consumed upgrades `body` carries: its own for the main hero, its main's for
    /// a Tempest Double or a Meepo clone, and its caster's for a Scepter Vengeance illusion.
    pub(crate) fn upgrade_holder(&self, body: Entity) -> Option<SlotId> {
        if let Some(seat) = body_upgrade_seat(&self.seats, self.hero_body_role.get(body), body) {
            return Some(seat.slot);
        }
        let owner = self.illusion.get(body)?.owner();
        if !self.is_vengeance_illusion(body) {
            return None;
        }
        body_upgrade_seat(&self.seats, None, owner).map(|seat| seat.slot)
    }

    /// Checks that the bodies which inherit a seat's upgrades see exactly its main hero's.
    pub(crate) fn debug_assert_inherited_upgrades(&self) {
        if !cfg!(debug_assertions) {
            return;
        }
        for (body, role) in self.hero_body_role.iter() {
            if !matches!(
                role,
                HeroBodyRole::TempestDouble { .. } | HeroBodyRole::MeepoClone { .. }
            ) {
                continue;
            }
            let Some(main) = self.main_hero_of(body) else {
                continue;
            };
            debug_assert_eq!(
                self.upgrades_of(body),
                self.upgrades_of(main),
                "a Tempest Double or Meepo clone carries its main hero's consumed upgrades"
            );
        }
    }
}

/// The seat whose consumed upgrades a hero body carries by its role alone: its own seat for a
/// seat's hero, its main's for a Tempest Double or a Meepo clone, none for a bear or a Brewling.
/// The stat pipeline, which has no world to ask, reads this as [`World::upgrade_holder`] does.
pub(crate) fn body_upgrade_seat<'a>(
    seats: &'a [Seat],
    role: Option<&HeroBodyRole>,
    body: Entity,
) -> Option<&'a Seat> {
    let hero = match role {
        Some(HeroBodyRole::TempestDouble { main, .. } | HeroBodyRole::MeepoClone { main, .. }) => {
            *main
        }
        Some(HeroBodyRole::SpiritBear { .. } | HeroBodyRole::PrimalSplitSpirit { .. }) => {
            return None;
        }
        None | Some(HeroBodyRole::MainHero | HeroBodyRole::Illusion { .. }) => body,
    };
    seats.iter().find(|seat| seat.unit == Some(hero))
}
