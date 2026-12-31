//! Oracle (`npc_dota_hero_oracle`) abilities: Fortune's End, Fate's Edict,
//! Purifying Flames, Rain of Destiny (Shard), Diviner's Deck (Scepter),
//! False Promise, and Prognosticate (Innate).

use dotaoss_proto::{AbilityId, EffectId, Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, PromiseLedger, Stream, World};
use dotaoss_core::heroes::oracle::data::ORACLE_DIVINERS_DECK_V;

/// Bounded DoS caps for Oracle runtime state.
pub const MAX_ORACLE_CHANNELS: usize = 16;
pub const MAX_RAIN_ZONES: usize = 16;
pub const MAX_DIVINERS_DECKS: usize = 16;
pub const MAX_CONSTANT_PURGE_TARGETS: usize = 64;

/// Diviner's Deck Tarot Card identifiers.
pub const CARD_DEATH: u8 = 0;
pub const CARD_THE_FOOL: u8 = 1;
pub const CARD_THE_WORLD: u8 = 2;
pub const CARD_THE_LOVERS: u8 = 3;
pub const CARD_THE_TOWER: u8 = 4;
pub const CARD_COUNT: u32 = 5;

pub fn roll_next_tarot_card(cards: &mut Stream, exclude: u8) -> u8 {
    let index = cards.below(CARD_COUNT - 1) as u8;
    if index >= exclude { index + 1 } else { index }
}

/// Active Fortune's End channel tracking the cast instance, target, and start tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FortunesEndChannel {
    pub caster: Entity,
    pub instance: u32,
    pub target: Entity,
    pub level: u8,
    pub started_tick: u32,
}

/// Active Rain of Destiny ground zone (Shard).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RainOfDestinyZone {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub remaining_ticks: u32,
    pub tick_rate: u32,
    pub elapsed_ticks: u32,
    pub dmg_per_sec: i32,
    pub heal_amp: i16,
}

/// A finished Promise waiting for a target to become vulnerable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PromiseSettlement {
    pub target: Entity,
    pub caster: Option<Entity>,
    /// The health it was promised at, where its target stays until the Promise is settled.
    pub health: Fixed,
    pub ledger: PromiseLedger,
}

/// Active Diviner's Deck Tarot Card rotation on a Scepter-holding unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DivinersDeckState {
    pub unit: Entity,
    pub current_card: u8,
    pub next_card: u8,
    pub ticks_left: u32,
    pub tower_cd_ticks: u32,
}

/// Active L25R Fortune's End continuous purge target (ally or enemy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ConstantPurge {
    pub target: Entity,
    pub ally: bool,
    pub until_tick: u32,
}

/// Match-scoped Oracle runtime state. Contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x7f)]
pub struct OracleState {
    pub channels: Vec<FortunesEndChannel>,
    pub false_promises: Vec<PromiseSettlement>,
    pub decks: Vec<DivinersDeckState>,
    pub constant_purge_targets: Vec<ConstantPurge>,
}

pub fn is_diviners_deck_effect(effect: EffectId) -> bool {
    matches!(
        effect,
        EffectId::ORACLE_DECK_DEATH
            | EffectId::ORACLE_DECK_THE_FOOL
            | EffectId::ORACLE_DECK_THE_WORLD
            | EffectId::ORACLE_DECK_THE_LOVERS
            | EffectId::ORACLE_DECK_THE_TOWER
    )
}

pub fn diviners_next_effect(card: u8) -> EffectId {
    match card {
        CARD_DEATH => EffectId::ORACLE_DECK_DEATH_NEXT,
        CARD_THE_FOOL => EffectId::ORACLE_DECK_THE_FOOL_NEXT,
        CARD_THE_WORLD => EffectId::ORACLE_DECK_THE_WORLD_NEXT,
        CARD_THE_LOVERS => EffectId::ORACLE_DECK_THE_LOVERS_NEXT,
        _ => EffectId::ORACLE_DECK_THE_TOWER_NEXT,
    }
}

pub fn is_diviners_next_effect(effect: EffectId) -> bool {
    matches!(
        effect,
        EffectId::ORACLE_DECK_DEATH_NEXT
            | EffectId::ORACLE_DECK_THE_FOOL_NEXT
            | EffectId::ORACLE_DECK_THE_WORLD_NEXT
            | EffectId::ORACLE_DECK_THE_LOVERS_NEXT
            | EffectId::ORACLE_DECK_THE_TOWER_NEXT
    )
}

impl World {
    /// Returns whether `unit` currently has Diviner's Deck: The Fool (+100% gold gain) active.
    #[must_use]
    pub fn oracle_fool_gold_bonus_pct(&self, unit: Entity) -> i32 {
        if self.has_effect(unit, EffectId::ORACLE_DECK_THE_FOOL) {
            self.lv_int(unit, &ORACLE_DIVINERS_DECK_V.gold_bonus_pct, 0)
        } else {
            0
        }
    }
    pub fn knows_prognostications(&self, viewer: Option<Team>) -> bool {
        let Some(viewer) = viewer else {
            return true;
        };
        self.any_kit_carrying_hero(|hero| {
            self.team.get(hero) == Some(&viewer)
                && self.has_ability_or_innate(hero, AbilityId::PROGNOSTICATE)
        })
    }
}
