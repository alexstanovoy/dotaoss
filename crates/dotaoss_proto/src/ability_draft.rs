use serde::{Deserialize, Serialize};

use crate::{AbilityId, HeroId, SlotId, Team, Ticks};

/// Maximum heroes in an Ability Draft pool (10 player seats + 2 extra heroes).
pub const MAX_AD_POOL_HEROES: usize = 12;

/// Maximum abilities in an Ability Draft pool (`MAX_AD_POOL_HEROES * 4`).
pub const MAX_AD_POOL_ABILITIES: usize = MAX_AD_POOL_HEROES * 4;

/// Maximum abilities permitted in a single [`DraftedKit`].
pub const MAX_AD_KIT_ABILITIES: usize = 12;

/// Number of snake-draft rounds in a full Ability Draft session (1 hero + 3 basic + 1 ultimate).
pub const AD_DRAFT_ROUNDS: u8 = 5;

/// Number of non-ultimate basic abilities each player drafts.
pub const AD_BASIC_QUOTA: u8 = 3;

/// Number of ultimate abilities each player drafts.
pub const AD_ULTIMATE_QUOTA: u8 = 1;

/// Left or right branch of a hero talent tier (`0..4`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TalentSide {
    Left = 0,
    Right = 1,
}

impl TalentSide {
    #[must_use]
    pub const fn is_right(self) -> bool {
        matches!(self, Self::Right)
    }
}

/// One hero body entry in the shared Ability Draft pool.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraftHeroSlot {
    pub hero: HeroId,
    pub taken_by: Option<SlotId>,
}

/// One ability entry in the shared Ability Draft pool.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraftAbilitySlot {
    pub ability: AbilityId,
    pub source_hero: HeroId,
    pub is_ultimate: bool,
    pub taken_by: Option<SlotId>,
}

/// Shared pool of 12 hero bodies and 48 abilities (36 basics + 12 ultimates) for Ability Draft.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct AbilityDraftPool {
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { MAX_AD_POOL_HEROES }>")]
    pub heroes: Vec<DraftHeroSlot>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { MAX_AD_POOL_ABILITIES }>")]
    pub abilities: Vec<DraftAbilitySlot>,
}

/// A player's selection on a single Ability Draft turn: either a hero body or an ability.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DraftChoice {
    Hero(HeroId),
    Ability(AbilityId),
}

/// Record emitted whenever a draft turn completes (explicitly or via turn timeout auto-pick).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraftPickEvent {
    pub round: u8,
    pub turn: u8,
    pub slot: SlotId,
    pub choice: DraftChoice,
    pub auto_picked: bool,
}

/// Final drafted ability kit assigned to a player seat when constructing an Ability Draft match.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DraftedKit {
    pub slot: SlotId,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { MAX_AD_KIT_ABILITIES }>")]
    pub abilities: Vec<AbilityId>,
}

impl DraftedKit {
    #[must_use]
    pub fn new(slot: SlotId, abilities: Vec<AbilityId>) -> Self {
        Self { slot, abilities }
    }

    #[must_use]
    pub fn from_picks(slot: SlotId, basics: [AbilityId; 3], ultimate: AbilityId) -> Self {
        Self {
            slot,
            abilities: vec![basics[0], basics[1], basics[2], ultimate],
        }
    }
}

/// Per-seat progress during an active Ability Draft session.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SeatDraftState {
    pub slot: SlotId,
    pub team: Team,
    pub hero: Option<HeroId>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { AD_BASIC_QUOTA as usize }>")]
    pub basics: Vec<AbilityId>,
    pub ultimate: Option<AbilityId>,
}

impl SeatDraftState {
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.hero.is_some()
            && self.basics.len() == usize::from(AD_BASIC_QUOTA)
            && self.ultimate.is_some()
    }
}

/// Serializable snapshot of an in-progress or completed Ability Draft session.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AbilityDraftSnapshot {
    pub pool: AbilityDraftPool,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub seats: Vec<SeatDraftState>,
    pub round: u8,
    pub turn: u8,
    pub active_slot: Option<SlotId>,
    pub ticks_remaining: Ticks,
    pub completed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ability_draft_types_round_trip_postcard() {
        let pool = AbilityDraftPool {
            heroes: vec![DraftHeroSlot {
                hero: HeroId::AXE,
                taken_by: Some(SlotId(0)),
            }],
            abilities: vec![
                DraftAbilitySlot {
                    ability: AbilityId::BERSERKERS_CALL,
                    source_hero: HeroId::AXE,
                    is_ultimate: false,
                    taken_by: Some(SlotId(0)),
                },
                DraftAbilitySlot {
                    ability: AbilityId::CULLING_BLADE,
                    source_hero: HeroId::AXE,
                    is_ultimate: true,
                    taken_by: None,
                },
            ],
        };
        let snap = AbilityDraftSnapshot {
            pool,
            seats: vec![SeatDraftState {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: Some(HeroId::AXE),
                basics: vec![
                    AbilityId::BERSERKERS_CALL,
                    AbilityId::EARTH_SPIKE,
                    AbilityId::MEAT_HOOK,
                ],
                ultimate: Some(AbilityId::FINGER_OF_DEATH),
            }],
            round: 4,
            turn: 9,
            active_slot: None,
            ticks_remaining: Ticks::ZERO,
            completed: true,
        };
        let bytes = postcard::to_allocvec(&snap).expect("encode snapshot");
        let decoded: AbilityDraftSnapshot = postcard::from_bytes(&bytes).expect("decode snapshot");
        assert_eq!(decoded, snap);

        let kit = DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::BERSERKERS_CALL,
                AbilityId::EARTH_SPIKE,
                AbilityId::MEAT_HOOK,
            ],
            AbilityId::FINGER_OF_DEATH,
        );
        let kit_bytes = postcard::to_allocvec(&kit).expect("encode kit");
        let kit_decoded: DraftedKit = postcard::from_bytes(&kit_bytes).expect("decode kit");
        assert_eq!(kit_decoded, kit);

        let event = DraftPickEvent {
            round: 0,
            turn: 0,
            slot: SlotId(0),
            choice: DraftChoice::Hero(HeroId::AXE),
            auto_picked: false,
        };
        let ev_bytes = postcard::to_allocvec(&event).expect("encode event");
        let ev_decoded: DraftPickEvent = postcard::from_bytes(&ev_bytes).expect("decode event");
        assert_eq!(ev_decoded, event);
    }
}
