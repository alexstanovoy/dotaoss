//! The contextual swaps of the ability bar: which ability's button turns into which action.
//!
//! Some abilities open an action of their own while they run: Chakram its return, Mischief the way
//! back into Monkey King, Illuminate its early release. The action is an ability like any other,
//! with a level and a cooldown, and its holder's book has the two throughout. Only the bar changes:
//! while the action can be used it stands on the button of the ability that opened it, as Dota
//! swaps the two.
//!
//! This table says what swaps with what. When a swap holds is the state of a match, which the
//! server reads off its world. A kit that relabels its book's entry instead, as Phoenix does for
//! the stop of Icarus Dive, holds one of the two at a time and has no row here.

use dotaoss_proto::AbilityId;

use crate::{ABILITIES, ABILITY_COUNT, BarRule};

/// An ability and the action that takes its button while it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextualSwap {
    /// The ability whose button it is.
    pub primary: AbilityId,
    /// The action offered in its place.
    pub sub: AbilityId,
}

/// Every contextual swap, one row for each action.
pub const CONTEXTUAL_SWAPS: &[ContextualSwap] = {
    use AbilityId as A;
    &[
        swap(A::ANCESTRAL_SPIRIT, A::RETURN_SPIRIT),
        swap(A::BURROW, A::UNBURROW),
        swap(A::CATCHY_LICK, A::LARGO_SONG_FIGHT_SONG),
        swap(A::CHAKRAM, A::RETURN_CHAKRAM),
        swap(A::CROAK_OF_GENIUS, A::LARGO_SONG_GOOD_VIBRATIONS),
        swap(A::FROGSTOMP, A::LARGO_SONG_DOUBLE_TIME),
        swap(A::ILLUMINATE, A::ILLUMINATE_END),
        swap(A::MISCHIEF, A::UNTRANSFORM),
        swap(A::MUTUALLY_ASSURED_DESTRUCTION, A::FOCUSED_DETONATE),
        swap(A::PRIMAL_SPRING, A::PRIMAL_SPRING_EARLY),
        swap(A::REACTIVE_TAZER, A::REACTIVE_TAZER_STOP),
        swap(A::SONG_OF_THE_SIREN, A::SONG_OF_THE_SIREN_CANCEL),
        swap(A::TAME_THE_BEASTS, A::TAME_THE_BEASTS_CRACK),
        swap(A::WHIRLING_AXES_RANGED, A::WHIRLING_AXES_MELEE),
        swap(A::WISP_TETHER, A::WISP_TETHER_BREAK),
        swap(A::WUKONGS_COMMAND, A::TRANSFIGURATION),
    ]
};

const fn swap(primary: AbilityId, sub: AbilityId) -> ContextualSwap {
    ContextualSwap { primary, sub }
}

/// The actions that get a button of their own while they can be used, beside the one of the
/// ability that opens them.
const BESIDE: &[AbilityId] = &[
    AbilityId::HOODWINK_SHARPSHOOTER_RELEASE,
    AbilityId::TINY_TOSS_TREE,
];

/// The action that takes each ability's button, by ability id.
const SUB_OF: [Option<AbilityId>; ABILITY_COUNT] = {
    let mut subs = [None; ABILITY_COUNT];
    let mut at = 0;
    while at < CONTEXTUAL_SWAPS.len() {
        let ContextualSwap { primary, sub } = CONTEXTUAL_SWAPS[at];
        let slot = primary.0 as usize;
        assert!(subs[slot].is_none(), "two actions take one button");
        assert!(!ABILITIES[slot].retired, "a retired ability has an action");
        subs[slot] = Some(sub);
        at += 1;
    }
    subs
};

/// Whether each ability takes another's button, by ability id.
const IS_SUB: [bool; ABILITY_COUNT] = {
    let mut subs = [false; ABILITY_COUNT];
    let mut at = 0;
    while at < CONTEXTUAL_SWAPS.len() {
        let slot = CONTEXTUAL_SWAPS[at].sub.0 as usize;
        assert!(!subs[slot], "one action takes two buttons");
        assert!(!ABILITIES[slot].retired, "an action is retired");
        assert!(SUB_OF[slot].is_none(), "an action has an action of its own");
        subs[slot] = true;
        at += 1;
    }
    subs
};

/// Whether each ability comes onto its holder's bar and leaves it as the match goes, by ability id.
const COMES_AND_GOES: [bool; ABILITY_COUNT] = {
    let mut moving = IS_SUB;
    let mut at = 0;
    while at < BESIDE.len() {
        moving[BESIDE[at].0 as usize] = true;
        at += 1;
    }
    let mut at = 0;
    while at < ABILITY_COUNT {
        let def = &ABILITIES[at];
        moving[at] |= !def.retired
            && (def.granted_by_scepter
                || def.granted_by_shard
                || !matches!(def.bar, BarRule::Ordinary));
        at += 1;
    }
    moving
};

/// The action that takes the button of `primary` while it can be used, if there is one.
#[must_use]
#[inline]
pub fn contextual_sub(primary: AbilityId) -> Option<AbilityId> {
    if let Some(sub) = crate::panel::contextual_sub_from_panels(primary) {
        return Some(sub);
    }
    SUB_OF.get(usize::from(primary.0)).copied().flatten()
}

/// Whether `id` is offered only on the button of the ability that opens it, never on one of its
/// own.
#[must_use]
#[inline]
pub fn is_contextual_sub(id: AbilityId) -> bool {
    IS_SUB.get(usize::from(id.0)).copied().unwrap_or(false)
}

/// Whether the bar of a holder of `id` changes as the match goes: `id` is an action offered while it
/// can be used, the grant of an upgrade, or shown by a [`BarRule`] of its own. The buttons of such a
/// bar are numbered as they stand, those of any other by its book.
#[must_use]
#[inline]
pub fn comes_and_goes(id: AbilityId) -> bool {
    COMES_AND_GOES
        .get(usize::from(id.0))
        .copied()
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_ability() -> impl Iterator<Item = AbilityId> {
        (0..ABILITY_COUNT).map(|id| AbilityId(u16::try_from(id).expect("an ability id")))
    }

    #[test]
    fn an_action_is_found_from_the_ability_whose_button_it_takes_and_only_from_there() {
        for id in every_ability() {
            let row = CONTEXTUAL_SWAPS.iter().find(|swap| swap.primary == id);
            assert_eq!(contextual_sub(id), row.map(|swap| swap.sub), "{id:?}");
            assert_eq!(
                is_contextual_sub(id),
                CONTEXTUAL_SWAPS.iter().any(|swap| swap.sub == id),
                "{id:?}"
            );
        }
        assert_eq!(
            contextual_sub(AbilityId::ILLUMINATE),
            Some(AbilityId::ILLUMINATE_END)
        );
        assert_eq!(contextual_sub(AbilityId::ILLUMINATE_END), None);
    }

    #[test]
    fn an_id_past_the_table_swaps_with_nothing() {
        let past = AbilityId(u16::MAX);
        assert_eq!(contextual_sub(past), None);
        assert!(!is_contextual_sub(past));
        assert!(!comes_and_goes(past));
    }

    #[test]
    fn actions_grants_and_bar_rules_come_and_go_while_plain_abilities_stay() {
        assert!(comes_and_goes(AbilityId::UNTRANSFORM), "takes a button");
        assert!(comes_and_goes(AbilityId::TINY_TOSS_TREE), "gets a button");
        assert!(!is_contextual_sub(AbilityId::TINY_TOSS_TREE), "takes none");
        assert!(comes_and_goes(AbilityId::FLAMETHROWER), "a Shard grant");
        assert!(comes_and_goes(AbilityId::GOBBLE_UP), "a Scepter grant");
        assert!(comes_and_goes(AbilityId::KUNKKA_RETURN), "a bar rule");
        assert!(!comes_and_goes(AbilityId::MISCHIEF), "its button stays");
        assert!(!comes_and_goes(AbilityId::STORM_BOLT));
    }

    #[test]
    fn a_swap_the_disclosure_rules_know_names_the_same_pair() {
        for &ContextualSwap { primary, sub } in CONTEXTUAL_SWAPS {
            for id in [primary, sub] {
                if let Some(pair) = crate::disclosure::own_side_ability_swap(id) {
                    assert_eq!(pair, (primary, sub), "{id:?}");
                }
            }
        }
    }
}
