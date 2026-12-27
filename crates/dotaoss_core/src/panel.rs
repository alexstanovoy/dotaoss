//! Ability-bar slot ownership metadata.
//!
//! Each visible button on a hero's ability bar has at most one declared owner. Duplicate slot
//! claims or duplicate primary abilities are rejected at compile time by [`StatPanel::validated`].

use dotaoss_proto::{AbilityId, HeroId};

use crate::HeroUpgrade;

/// Maximum primary buttons on the standard hero ability bar (`Q/W/E/D/F/R`).
pub const MAX_ABILITY_BAR_SLOTS: usize = dotaoss_data::measured::ABILITY_BAR_PRIMARY_SLOTS;

/// A unique slot on a hero's ability bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelSlot {
    /// Ability-bar button slot (`0..MAX_ABILITY_BAR_SLOTS`).
    Ability(u8),
    /// Dedicated innate slot beside the ability bar.
    Innate,
}

impl PanelSlot {
    #[must_use]
    pub const fn eq_const(self, other: Self) -> bool {
        match (self, other) {
            (Self::Ability(a), Self::Ability(b)) => a == b,
            (Self::Innate, Self::Innate) => true,
            _ => false,
        }
    }
}

/// The single ability rule that owns a [`PanelSlot`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelOwner {
    /// A single ability permanently occupying the slot.
    Primary(AbilityId),
    /// A primary ability and the contextual sub-ability that replaces its button while active.
    ContextualSwap { primary: AbilityId, sub: AbilityId },
    /// An ability shown in the slot only once its upgrade is held.
    UpgradeGrant {
        ability: AbilityId,
        upgrade: HeroUpgrade,
    },
}

const fn same_ability(a: AbilityId, b: AbilityId) -> bool {
    let (AbilityId(lhs), AbilityId(rhs)) = (a, b);
    lhs == rhs
}

impl PanelOwner {
    #[must_use]
    pub const fn primary_ability(self) -> Option<AbilityId> {
        match self {
            Self::Primary(id)
            | Self::ContextualSwap { primary: id, .. }
            | Self::UpgradeGrant { ability: id, .. } => Some(id),
        }
    }

    #[must_use]
    pub const fn owns_ability(self, ability: AbilityId) -> bool {
        match self {
            Self::Primary(id) | Self::UpgradeGrant { ability: id, .. } => same_ability(id, ability),
            Self::ContextualSwap { primary, sub } => {
                same_ability(primary, ability) || same_ability(sub, ability)
            }
        }
    }
}

/// One slot-ownership row on a [`StatPanel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatPanelSlot {
    pub slot: PanelSlot,
    pub owner: PanelOwner,
}

impl StatPanelSlot {
    #[must_use]
    pub const fn new(slot: PanelSlot, owner: PanelOwner) -> Self {
        Self { slot, owner }
    }
}

/// A validated table of ability-bar slot owners where no two rows may claim the same slot or the
/// same primary ability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatPanel {
    pub rows: &'static [StatPanelSlot],
}

impl StatPanel {
    /// Constructs a [`StatPanel`] after verifying at compile time that every slot and primary
    /// ability has a single unique owner.
    #[must_use]
    pub const fn validated(rows: &'static [StatPanelSlot]) -> Self {
        let mut outer = rows;
        while let [left, rest @ ..] = outer {
            if let PanelSlot::Ability(slot) = left.slot {
                assert!(
                    (slot as usize) < MAX_ABILITY_BAR_SLOTS,
                    "ability bar slot out of bounds"
                );
            }
            let mut inner = rest;
            while let [right, tail @ ..] = inner {
                assert!(
                    !left.slot.eq_const(right.slot),
                    "duplicate panel slot owner"
                );
                if let (Some(a), Some(b)) =
                    (left.owner.primary_ability(), right.owner.primary_ability())
                {
                    assert!(!same_ability(a, b), "duplicate primary ability on panel");
                }
                inner = tail;
            }
            outer = rest;
        }
        Self { rows }
    }

    /// Returns the declared owner of `slot`, if registered on this panel.
    #[must_use]
    pub fn owner_of(self, slot: PanelSlot) -> Option<PanelOwner> {
        self.rows
            .iter()
            .find_map(|row| (row.slot == slot).then_some(row.owner))
    }

    /// Returns the panel slot owned by `ability` (including contextual sub-abilities), if any.
    #[must_use]
    pub fn slot_of_ability(self, ability: AbilityId) -> Option<PanelSlot> {
        self.rows
            .iter()
            .find_map(|row| row.owner.owns_ability(ability).then_some(row.slot))
    }

    /// Returns the contextual sub-ability registered for `primary` on this panel, if any.
    #[must_use]
    pub const fn contextual_sub_of(self, primary: AbilityId) -> Option<AbilityId> {
        let mut rest = self.rows;
        while let [row, tail @ ..] = rest {
            if let PanelOwner::ContextualSwap { primary: p, sub } = row.owner
                && same_ability(p, primary)
            {
                return Some(sub);
            }
            rest = tail;
        }
        None
    }
}

/// Runtime validation helper returning the colliding [`PanelSlot`] when two rows claim the same
/// slot or primary ability.
pub fn validate_panel_slots(rows: &[StatPanelSlot]) -> Result<(), PanelSlot> {
    for (i, left) in rows.iter().enumerate() {
        if let PanelSlot::Ability(slot) = left.slot
            && usize::from(slot) >= MAX_ABILITY_BAR_SLOTS
        {
            return Err(left.slot);
        }
        for right in &rows[i + 1..] {
            if left.slot == right.slot {
                return Err(right.slot);
            }
            if let (Some(a), Some(b)) =
                (left.owner.primary_ability(), right.owner.primary_ability())
                && a == b
            {
                return Err(right.slot);
            }
        }
    }
    Ok(())
}

/// Validated ability-bar panel for Dragon Knight (primary Q/W/E/R, Shard grant Fireball, innate
/// Dragon Blood).
pub const DRAGON_KNIGHT_PANEL: StatPanel = StatPanel::validated(&[
    StatPanelSlot::new(
        PanelSlot::Ability(0),
        PanelOwner::Primary(AbilityId::BREATHE_FIRE),
    ),
    StatPanelSlot::new(
        PanelSlot::Ability(1),
        PanelOwner::Primary(AbilityId::DRAGON_TAIL),
    ),
    StatPanelSlot::new(
        PanelSlot::Ability(2),
        PanelOwner::Primary(AbilityId::WYRMS_WRATH),
    ),
    StatPanelSlot::new(
        PanelSlot::Ability(3),
        PanelOwner::UpgradeGrant {
            ability: AbilityId::FIREBALL,
            upgrade: HeroUpgrade::Shard,
        },
    ),
    StatPanelSlot::new(
        PanelSlot::Ability(4),
        PanelOwner::Primary(AbilityId::ELDER_DRAGON_FORM),
    ),
    StatPanelSlot::new(
        PanelSlot::Innate,
        PanelOwner::Primary(AbilityId::DRAGON_BLOOD),
    ),
]);

/// Validated ability-bar panel for Keeper of the Light (`ILLUMINATE` <-> `ILLUMINATE_END`
/// contextual swap, Scepter grant Will-O-Wisp, innate Bright Speed).
pub const KEEPER_OF_THE_LIGHT_PANEL: StatPanel = StatPanel::validated(&[
    StatPanelSlot::new(
        PanelSlot::Ability(0),
        PanelOwner::ContextualSwap {
            primary: AbilityId::ILLUMINATE,
            sub: AbilityId::ILLUMINATE_END,
        },
    ),
    StatPanelSlot::new(
        PanelSlot::Ability(1),
        PanelOwner::Primary(AbilityId::BLINDING_LIGHT),
    ),
    StatPanelSlot::new(
        PanelSlot::Ability(2),
        PanelOwner::Primary(AbilityId::CHAKRA_MAGIC),
    ),
    StatPanelSlot::new(
        PanelSlot::Ability(3),
        PanelOwner::Primary(AbilityId::SOLAR_BIND),
    ),
    StatPanelSlot::new(
        PanelSlot::Ability(4),
        PanelOwner::UpgradeGrant {
            ability: AbilityId::WILL_O_WISP,
            upgrade: HeroUpgrade::Scepter,
        },
    ),
    StatPanelSlot::new(
        PanelSlot::Ability(5),
        PanelOwner::Primary(AbilityId::SPIRIT_FORM),
    ),
    StatPanelSlot::new(
        PanelSlot::Innate,
        PanelOwner::Primary(AbilityId::BRIGHT_SPEED),
    ),
]);

/// Returns the validated [`StatPanel`] declared for `hero`, if one is registered.
#[must_use]
pub const fn hero_panel(hero: HeroId) -> Option<StatPanel> {
    match hero {
        HeroId::DRAGON_KNIGHT => Some(DRAGON_KNIGHT_PANEL),
        HeroId::KEEPER_OF_THE_LIGHT => Some(KEEPER_OF_THE_LIGHT_PANEL),
        _ => None,
    }
}

/// Resolves a contextual swap declared on registered hero [`StatPanel`] tables.
#[must_use]
pub const fn contextual_sub_from_panels(primary: AbilityId) -> Option<AbilityId> {
    KEEPER_OF_THE_LIGHT_PANEL.contextual_sub_of(primary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_panel_resolves_unique_owners_upgrade_grants_and_contextual_sub_slots() {
        assert_eq!(hero_panel(HeroId::DRAGON_KNIGHT), Some(DRAGON_KNIGHT_PANEL));
        assert_eq!(
            DRAGON_KNIGHT_PANEL.owner_of(PanelSlot::Ability(3)),
            Some(PanelOwner::UpgradeGrant {
                ability: AbilityId::FIREBALL,
                upgrade: HeroUpgrade::Shard,
            })
        );
        assert_eq!(
            DRAGON_KNIGHT_PANEL.slot_of_ability(AbilityId::DRAGON_BLOOD),
            Some(PanelSlot::Innate)
        );
        assert_eq!(
            KEEPER_OF_THE_LIGHT_PANEL.slot_of_ability(AbilityId::ILLUMINATE),
            Some(PanelSlot::Ability(0))
        );
        assert_eq!(
            KEEPER_OF_THE_LIGHT_PANEL.slot_of_ability(AbilityId::ILLUMINATE_END),
            Some(PanelSlot::Ability(0))
        );
        assert_eq!(
            contextual_sub_from_panels(AbilityId::ILLUMINATE),
            Some(AbilityId::ILLUMINATE_END)
        );
        assert_eq!(
            KEEPER_OF_THE_LIGHT_PANEL.slot_of_ability(AbilityId::STORM_BOLT),
            None
        );
    }

    #[test]
    fn validate_panel_slots_rejects_duplicate_slot_and_duplicate_ability_owners() {
        let dup_slot = [
            StatPanelSlot::new(
                PanelSlot::Ability(0),
                PanelOwner::Primary(AbilityId::STORM_BOLT),
            ),
            StatPanelSlot::new(
                PanelSlot::Ability(0),
                PanelOwner::Primary(AbilityId::GODS_STRENGTH),
            ),
        ];
        assert_eq!(validate_panel_slots(&dup_slot), Err(PanelSlot::Ability(0)));

        let dup_ability = [
            StatPanelSlot::new(
                PanelSlot::Ability(0),
                PanelOwner::Primary(AbilityId::STORM_BOLT),
            ),
            StatPanelSlot::new(
                PanelSlot::Ability(1),
                PanelOwner::Primary(AbilityId::STORM_BOLT),
            ),
        ];
        assert_eq!(
            validate_panel_slots(&dup_ability),
            Err(PanelSlot::Ability(1))
        );

        let out_of_bounds = [StatPanelSlot::new(
            PanelSlot::Ability(6),
            PanelOwner::Primary(AbilityId::STORM_BOLT),
        )];
        assert_eq!(
            validate_panel_slots(&out_of_bounds),
            Err(PanelSlot::Ability(6))
        );
    }
}
