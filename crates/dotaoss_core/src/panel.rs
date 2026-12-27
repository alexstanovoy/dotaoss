//! Stat-panel and ability-bar slot ownership metadata.
//!
//! Each visible slot on a unit's HUD panel has at most one declared owner. Duplicate slot
//! claims are rejected at compile time by [`StatPanel::validated`].

use dotaoss_proto::AbilityId;

use crate::HeroUpgrade;

/// Maximum primary buttons on the standard hero ability bar (`Q/W/E/D/F/R`).
pub const MAX_ABILITY_BAR_SLOTS: usize = dotaoss_data::measured::ABILITY_BAR_PRIMARY_SLOTS;

/// Canonical stat rows exposed by the unit stat panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatPanelField {
    BaseDamage,
    BonusDamage,
    BaseArmor,
    BonusArmor,
    MoveSpeed,
    AttackSpeed,
    AttackRange,
    SpellAmp,
    MagicResist,
    StatusResist,
    SlowResist,
    Evasion,
    SpellLifesteal,
    HealthRegen,
    ManaRegen,
}

/// A unique slot on a unit's HUD or stat panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelSlot {
    /// Ability-bar button slot (`0..MAX_ABILITY_BAR_SLOTS`).
    Ability(u8),
    /// Dedicated innate slot beside the ability bar.
    Innate,
    /// Named stat readout row in the unit stat panel.
    StatField(StatPanelField),
}

impl PanelSlot {
    #[must_use]
    pub const fn eq_const(self, other: Self) -> bool {
        match (self, other) {
            (Self::Ability(a), Self::Ability(b)) => a == b,
            (Self::Innate, Self::Innate) => true,
            (Self::StatField(a), Self::StatField(b)) => (a as u8) == (b as u8),
            _ => false,
        }
    }
}

/// The single rule or ability that owns a [`PanelSlot`].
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
    /// A core stat-fold rule key owning a [`StatPanelField`] readout.
    StatRule(&'static str),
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
            Self::StatRule(_) => None,
        }
    }

    #[must_use]
    pub const fn owns_ability(self, ability: AbilityId) -> bool {
        match self {
            Self::Primary(id) | Self::UpgradeGrant { ability: id, .. } => same_ability(id, ability),
            Self::ContextualSwap { primary, sub } => {
                same_ability(primary, ability) || same_ability(sub, ability)
            }
            Self::StatRule(_) => false,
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

/// A validated table of panel slot owners where no two rows may claim the same slot or the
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

/// Canonical stat-panel slot ownership table for unit stats, verified at compile time.
pub const HERO_STAT_PANEL: StatPanel = StatPanel::validated(&[
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::BaseDamage),
        PanelOwner::StatRule("base_damage"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::BonusDamage),
        PanelOwner::StatRule("bonus_damage"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::BaseArmor),
        PanelOwner::StatRule("base_armor"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::BonusArmor),
        PanelOwner::StatRule("bonus_armor"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::MoveSpeed),
        PanelOwner::StatRule("move_speed"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::AttackSpeed),
        PanelOwner::StatRule("attack_speed"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::AttackRange),
        PanelOwner::StatRule("attack_range"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::SpellAmp),
        PanelOwner::StatRule("spell_amp"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::MagicResist),
        PanelOwner::StatRule("magic_resist"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::StatusResist),
        PanelOwner::StatRule("status_resist"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::SlowResist),
        PanelOwner::StatRule("slow_resist"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::Evasion),
        PanelOwner::StatRule("evasion"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::SpellLifesteal),
        PanelOwner::StatRule("spell_lifesteal"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::HealthRegen),
        PanelOwner::StatRule("health_regen"),
    ),
    StatPanelSlot::new(
        PanelSlot::StatField(StatPanelField::ManaRegen),
        PanelOwner::StatRule("mana_regen"),
    ),
]);

#[cfg(test)]
mod tests {
    use super::*;

    const PUCK_BAR: StatPanel = StatPanel::validated(&[
        StatPanelSlot::new(
            PanelSlot::Ability(0),
            PanelOwner::ContextualSwap {
                primary: AbilityId::ILLUSORY_ORB,
                sub: AbilityId::ETHEREAL_JAUNT,
            },
        ),
        StatPanelSlot::new(
            PanelSlot::Ability(1),
            PanelOwner::Primary(AbilityId::WANING_RIFT),
        ),
        StatPanelSlot::new(
            PanelSlot::Ability(2),
            PanelOwner::Primary(AbilityId::PHASE_SHIFT),
        ),
        StatPanelSlot::new(
            PanelSlot::Ability(3),
            PanelOwner::Primary(AbilityId::DREAM_COIL),
        ),
    ]);

    #[test]
    fn stat_panel_resolves_unique_owners_and_contextual_sub_slots() {
        assert_eq!(
            HERO_STAT_PANEL.owner_of(PanelSlot::StatField(StatPanelField::SpellAmp)),
            Some(PanelOwner::StatRule("spell_amp"))
        );
        assert_eq!(
            PUCK_BAR.slot_of_ability(AbilityId::ILLUSORY_ORB),
            Some(PanelSlot::Ability(0))
        );
        assert_eq!(
            PUCK_BAR.slot_of_ability(AbilityId::ETHEREAL_JAUNT),
            Some(PanelSlot::Ability(0))
        );
        assert_eq!(PUCK_BAR.slot_of_ability(AbilityId::STORM_BOLT), None);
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
