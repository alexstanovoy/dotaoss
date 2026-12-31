//! The rules of DotaOSS a player may know: balance tables and pure integer
//! functions of them.
//!
//! The server applies these rules to its world; a client applies the same
//! rules to what it sees. Nothing here holds a world, an entity handle, a
//! random stream, a clock or any I/O, so nothing here can reveal hidden
//! state: a hidden quantity enters a function only as a parameter.

#![forbid(unsafe_code)]
#![allow(
    clippy::disallowed_methods,
    reason = "enforced via #![deny(clippy::disallowed_methods)] on the pure admission modules (order_rules, order_controls, movement, admission)"
)]

mod ability;
pub mod ability_charges;
mod ability_draft;
pub use dotaoss_data::ability_draft_data;
mod ability_neutral;
mod ability_queries;
pub use ability_draft::{
    AD_POOF_RANGE, AD_TALENT_GOLD, HeroDraftPool, ad_sai_action, companion_actions, draft_bundle,
    draftable_kit, is_hero_innate, is_linked_sub_ability, linked_rank_parent, reduced_draft_pool,
    replacement_action, scepter_granted_ability, shard_granted_ability,
    talent_applies_to_abilities, talent_slot_applies_to_abilities,
};
mod aggro;
mod aoe;
mod attack_class;
mod attack_wait;
mod aura;
mod buyback;
mod camp;
mod camp_roster_data;
pub use camp_roster_data::PATCH_CAMP_ROSTERS;
pub mod captains_mode;
pub use captains_mode::{
    CM_BAN_LATER_MS, CM_BAN_PHASE1_MS, CM_BANS_TOTAL, CM_CAPTAIN_PICK_MS, CM_DRAFT_ORDER,
    CM_DRAFT_STEPS, CM_HERO_ASSIGN_MS, CM_INTRO_MS, CM_PICK_MS, CM_RESERVE_MS, CM_TEAM_PICKS,
    CaptainsModeConfig, CaptainsModeDraft, CaptainsModeError, DraftAction, DraftSide, DraftStep,
    cm_heropick_state, first_pick_from_seed,
};
pub mod cast_plan;
mod cast_rule;
mod catalogue;
mod cells;
mod chance;
mod clear_space;
pub mod contextual_swap;
pub mod control;
pub use dotaoss_data::creep_data;
mod creep_stats;
mod damage;
mod data;
mod data_watch;
pub mod descriptors;
pub use dotaoss_data::engine_constants;
mod growth_clock;
pub use dotaoss_data::map_data;
pub use dotaoss_data::roshan_data;
pub mod unit_data;
pub use dotaoss_data::{
    BuildingPose, DATA_FINGERPRINT, DATA_ID, DamageTypeTooltip, DisplayType, HeroRole,
    ItemShareability, PerSecond, PerTick,
};
pub use growth_clock::*;
pub use map_data::{DEMO_HOME_SHOPS, DOTA_HOME_SHOPS, DOTA_MAP_PACKAGE, DOTA_NO_WARDS};
mod ward;
pub use ward::*;
mod base_blocker;
pub use base_blocker::*;
mod banner;
pub use banner::*;
mod disassembly;
mod economy;
mod effect;
mod effect_stat;
mod fingerprint;
mod forced_movement;
mod hero;
mod hero_data;
pub mod heroes;
mod hit_count;
mod item;
mod item_data;
pub mod item_stats;
mod item_support;
mod item_table;
mod lair;
mod lotus;
pub mod map;
pub mod match_info;
mod modifier;
mod motion;
pub mod move_speed;
mod movement;
mod neutral_crafting;
pub use dotaoss_data::neutral_data;
pub use dotaoss_data::neutral_item_data;
mod neutral_stats;
pub use dotaoss_data::measured::{
    NECRONOMICON_ARCHER_PURGE_DECAY_STEPS, NECRONOMICON_ARCHER_PURGE_MS,
    NECRONOMICON_ARCHER_PURGE_START_PCT,
};
pub use neutral_crafting::*;
pub use neutral_item_data::NEUTRAL_CRAFTING;
mod objective;
mod order_controls;
pub use order_controls::*;
pub mod admission;
pub use admission::{CastConditions, cast_refusal, effective_targeting};
pub mod order_rules;
pub use order_rules::*;
mod charges;
mod place;
mod progress;
pub mod projection;
mod protect;
mod purchase;
mod raised_units;
mod rates;
mod regen;
mod roshan;
mod roster;
pub mod rules;
pub mod visibility;
pub mod vision;
pub use rules::{RuleBoundError, check_rule_bounds};
mod rune;
mod scan;
mod shield;
mod shop;
mod sight;
mod standing;
mod state;
mod storage;
mod table;
pub mod tactics;
mod talent;
mod terrain;
mod text;
pub use storage::*;
mod facing_policy;
mod time_of_day;
mod tree_index;
mod typed_value;
mod unit;
mod unit_definition;
mod unit_kind;
mod unit_neutral;
mod unit_template;
mod upgrades;
mod wave;
pub use upgrades::*;
pub mod bounded_pool;
pub mod panel;
pub mod passive_policy;
pub mod rank;

#[cfg(test)]
mod tests;

pub use ability::*;
pub use ability_neutral::*;
pub use ability_queries::*;
pub use aggro::*;
pub use aoe::*;
pub use attack_class::*;
pub use attack_wait::*;
pub use aura::*;
pub use buyback::*;
pub use camp::*;
pub use cast_plan::{
    CastReach, Reach as CastReachRule, away, cast_reach, cast_reach_with_lead, runner_lead,
};
pub use cast_rule::*;
pub use catalogue::*;
pub use cells::*;
pub use chance::*;
pub use charges::*;
pub use clear_space::*;
pub use damage::*;
pub use disassembly::*;
pub use economy::*;
pub use effect::*;
pub use effect_stat::*;
pub use facing_policy::*;
pub use fingerprint::*;
pub use forced_movement::*;
pub use hero::*;
pub use hero_data::*;
pub use heroes::*;
pub use hit_count::*;
pub use item::*;
pub use item_data::*;
pub use item_support::*;
pub use item_table::*;
pub use lair::*;
pub use lotus::*;
pub use map::*;
pub use modifier::*;
pub use motion::*;
pub use move_speed::{MoveFold, MoveRule};
pub use movement::*;
pub use objective::*;
pub use panel::*;
pub use place::*;
pub use progress::*;
pub use protect::*;
pub use purchase::*;
pub use raised_units::{RAISED_UNITS, is_uncontrollable_summon, raised_unit_definition};
pub use rank::Rank;
pub use rates::*;
pub use regen::*;
pub use roshan::*;
pub use roster::*;
pub use rune::*;
pub use scan::*;
pub use shield::*;
pub use shop::*;
pub use sight::*;
pub use standing::*;
pub use state::*;
pub use talent::*;
pub use terrain::*;
pub use text::*;
pub use time_of_day::*;
pub use tree_index::TreeIndex;
pub use typed_value::*;
pub use unit::*;
pub use unit_definition::*;
pub use unit_kind::*;
pub use unit_neutral::*;
pub use unit_template::*;
pub use wave::*;

pub use dotaoss_data::{assert_distinct_bits, assert_distinct_bits_u64};

const _: () = assert!(dotaoss_proto::Beat::PER_TICK == crate::BEATS_PER_TICK as u64);

const _: () = assert_distinct_bits(&[
    dotaoss_proto::StatusFlags::STUNNED,
    dotaoss_proto::StatusFlags::SLOWED,
    dotaoss_proto::StatusFlags::DOT,
    dotaoss_proto::StatusFlags::INVISIBLE,
    dotaoss_proto::StatusFlags::MAGIC_IMMUNE,
    dotaoss_proto::StatusFlags::SONG_SLEEP_ONLY,
    dotaoss_proto::StatusFlags::INVULNERABLE,
    dotaoss_proto::StatusFlags::CHANNELLING,
    dotaoss_proto::StatusFlags::FEARED,
    dotaoss_proto::StatusFlags::SILENCED,
    dotaoss_proto::StatusFlags::ROOTED,
    dotaoss_proto::StatusFlags::DISARMED,
    dotaoss_proto::StatusFlags::MUTED,
    dotaoss_proto::StatusFlags::HEXED,
    dotaoss_proto::StatusFlags::BROKEN,
    dotaoss_proto::StatusFlags::TAUNTED,
    dotaoss_proto::StatusFlags::LEASHED,
    dotaoss_proto::StatusFlags::ETHEREAL,
    dotaoss_proto::StatusFlags::DEBUFF_IMMUNE,
    dotaoss_proto::StatusFlags::PHASED,
    dotaoss_proto::StatusFlags::FLYING_MOVEMENT,
    dotaoss_proto::StatusFlags::FLYING_VISION,
    dotaoss_proto::StatusFlags::UNTARGETABLE,
    dotaoss_proto::StatusFlags::OUT_OF_GAME,
    dotaoss_proto::StatusFlags::TRUESIGHT_IMMUNE,
    dotaoss_proto::StatusFlags::HIDDEN_BODY,
    dotaoss_proto::StatusFlags::NO_HEALTH_BAR,
]);

/// Whether a button's toggle state is public to the opposing team.
pub fn is_public_ability_toggle(id: dotaoss_proto::AbilityId) -> bool {
    use dotaoss_proto::AbilityId;
    matches!(id, AbilityId::JETPACK_TOGGLE | AbilityId::ARCTIC_BURN)
        || ability_def(id).is_some_and(|def| def.toggle() && !def.alt_cast())
}

/// Keep the visible equipment identity while withholding the artifact's runtime.
pub fn redact_neutral_runtime(neutral: &mut dotaoss_proto::NeutralEquipmentView) {
    neutral.own = None;
}

/// Whether an opposing unit's `UnitActionView` carries a private `inflictor`.
#[must_use]
pub fn enemy_action_leaks(
    unit_team: dotaoss_proto::Team,
    action: Option<dotaoss_proto::UnitActionView>,
) -> bool {
    action.is_some_and(|action| {
        action.inflictor.is_some()
            && match action.phase {
                dotaoss_proto::ActionPhase::CastPoint | dotaoss_proto::ActionPhase::Channel => {
                    matches!(action.inflictor, Some(dotaoss_proto::Inflictor::Item(_)))
                }
                dotaoss_proto::ActionPhase::CastBackswing => {
                    unit_team != dotaoss_proto::Team::Neutral
                }
                dotaoss_proto::ActionPhase::AttackWindup
                | dotaoss_proto::ActionPhase::AttackBackswing => true,
            }
    })
}

/// Withhold private spell/item identity on an opposing body's active action while keeping the
/// public animation stage (`phase`, `began`, `phase_zero`) and public enemy ability channels.
pub fn redact_enemy_action(
    unit_team: dotaoss_proto::Team,
    action: &mut Option<dotaoss_proto::UnitActionView>,
) {
    if enemy_action_leaks(unit_team, *action)
        && let Some(action) = action
    {
        action.inflictor = None;
    }
}

/// Withhold both private `inflictor` values and spell-dependent `activity.rate_bp` on an opposing
/// unit's active cast so enemies cannot infer hidden cast-speed modifiers (Scepter, Yasha and Kaya,
/// or Spell Steal overrides) from `rate_bp`.
pub fn redact_enemy_cast(unit: &mut dotaoss_proto::UnitView) {
    let casts = unit.action.is_some_and(|a| {
        matches!(
            a.phase,
            dotaoss_proto::ActionPhase::CastPoint | dotaoss_proto::ActionPhase::CastBackswing
        )
    });
    if casts && unit.team != dotaoss_proto::Team::Neutral {
        unit.activity.rate_bp = dotaoss_proto::ActivityView::NOMINAL_RATE_BP;
    }
    redact_enemy_action(unit.team, &mut unit.action);
}

#[cfg(test)]
mod proofs;
