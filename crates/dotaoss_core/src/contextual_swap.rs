//! Unified ability-bar swap table: where every contextual sub-ability stands and when it appears.
//!
//! Some abilities open a sub-ability while they run: Alchemist's Unstable Concoction opens Throw,
//! Ancient Apparition's Ice Blast opens Release, Keeper of the Light's Spirit Form opens Solar
//! Bind, Puck's Illusory Orb opens Ethereal Jaunt. Each sub-ability is an ability in the holder's
//! book with its own level and cooldown; only the bar changes.
//!
//! [`BAR_SWAPS`] declares all three bar placements in one place:
//! - [`BarPlace::InsteadOf`]: replaces `primary`'s button while [`BarSwap::when`] holds.
//! - [`BarPlace::Beside`]: appears on its own button beside `primary` while [`BarSwap::when`]
//!   holds.
//! - [`BarPlace::AlwaysButOff`]: stays on its own button permanently, disabled while inactive.
//!
//! Kits that relabel their book's entry in place (such as Phoenix's Icarus Dive stop, Pangolier's
//! Roll Up / Rolling Thunder stop, or Bex's Shriek stop / Engorge) hold one entry at a time and
//! have no row here.

use dotaoss_proto::{AbilityId, EffectId};

use crate::{ABILITIES, ABILITY_COUNT, BarRule, HeroUpgrade};

/// Where a contextual sub-ability stands on its holder's ability bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarPlace {
    /// Replaces its primary ability's button while active.
    InsteadOf,
    /// Appears on its own button beside its primary ability while active.
    Beside,
    /// Always occupies its own button on the bar, disabled while inactive.
    AlwaysButOff,
}

/// Condition under which a contextual sub-ability is active on its holder's ability bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarWhen {
    /// Active while the holder wears this effect.
    Wears(EffectId),
    /// Active while the holder wears this effect and owns this upgrade.
    WearsWithUpgrade(EffectId, HeroUpgrade),
    /// Active while the runtime companion-ready check holds for `sub`.
    CompanionReady,
}

/// One row of the unified ability-bar swap table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarSwap {
    /// The primary ability that opens this sub-ability.
    pub primary: AbilityId,
    /// The contextual sub-ability.
    pub sub: AbilityId,
    /// Condition under which `sub` is active.
    pub when: BarWhen,
    /// Placement of `sub` on the ability bar.
    pub place: BarPlace,
}

const fn swap(primary: AbilityId, sub: AbilityId, when: BarWhen, place: BarPlace) -> BarSwap {
    BarSwap {
        primary,
        sub,
        when,
        place,
    }
}

/// Unified table of contextual ability-bar swaps, beside buttons, and always-present sub-abilities.
pub const BAR_SWAPS: &[BarSwap] = {
    use AbilityId as A;
    use BarPlace as P;
    use BarWhen as W;
    use EffectId as E;
    &[
        // --- InsteadOf: replaces the primary ability's button while active ---
        swap(
            A::UNSTABLE_CONCOCTION,
            A::UNSTABLE_CONCOCTION_THROW,
            W::Wears(E::UNSTABLE_CONCOCTION_BREW),
            P::InsteadOf,
        ),
        swap(
            A::ICE_BLAST,
            A::ICE_BLAST_RELEASE,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::NIGHTMARE,
            A::NIGHTMARE_END,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::WORK_HORSE,
            A::CENTAUR_MOUNT,
            W::Wears(E::CENTAUR_WORK_HORSE),
            P::InsteadOf,
        ),
        swap(
            A::JETPACK,
            A::JETPACK_TOGGLE,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::FREEZING_FIELD,
            A::FREEZING_FIELD_STOP,
            W::WearsWithUpgrade(E::FREEZING_FIELD, HeroUpgrade::Scepter),
            P::InsteadOf,
        ),
        swap(
            A::CELESTIAL_HAMMER,
            A::CONVERGE,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::SOLAR_GUARDIAN,
            A::DAWNBREAKER_LAND,
            W::WearsWithUpgrade(E::SOLAR_GUARDIAN_AIR, HeroUpgrade::Scepter),
            P::InsteadOf,
        ),
        swap(
            A::NOTHL_PROJECTION,
            A::NOTHL_PROJECTION_END,
            W::Wears(E::NOTHL_PROJECTION_SOUL),
            P::InsteadOf,
        ),
        swap(
            A::ANCESTRAL_SPIRIT,
            A::RETURN_SPIRIT,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::HOODWINK_SHARPSHOOTER,
            A::HOODWINK_SHARPSHOOTER_RELEASE,
            W::Wears(E::HOODWINK_SHARPSHOOTER_WINDUP),
            P::InsteadOf,
        ),
        swap(
            A::ILLUMINATE,
            A::ILLUMINATE_END,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::X_MARKS_THE_SPOT,
            A::KUNKKA_RETURN,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::DIVIDED_WE_STAND,
            A::FLING_RELEASE,
            W::Wears(E::FLING_CARRIER),
            P::InsteadOf,
        ),
        swap(
            A::CATCHY_LICK,
            A::LARGO_SONG_FIGHT_SONG,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::FROGSTOMP,
            A::LARGO_SONG_DOUBLE_TIME,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::CROAK_OF_GENIUS,
            A::LARGO_SONG_GOOD_VIBRATIONS,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(A::INFEST, A::CONSUME, W::Wears(E::INFEST), P::InsteadOf),
        swap(A::MISCHIEF, A::UNTRANSFORM, W::CompanionReady, P::InsteadOf),
        swap(
            A::PRIMAL_SPRING,
            A::PRIMAL_SPRING_EARLY,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::WUKONGS_COMMAND,
            A::TRANSFIGURATION,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::SONG_OF_THE_SIREN,
            A::SONG_OF_THE_SIREN_CANCEL,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(A::BURROW, A::UNBURROW, W::CompanionReady, P::InsteadOf),
        swap(
            A::ONSLAUGHT,
            A::ONSLAUGHT_RELEASE,
            W::Wears(E::ONSLAUGHT_WINDUP),
            P::InsteadOf,
        ),
        swap(
            A::TAME_THE_BEASTS,
            A::TAME_THE_BEASTS_CRACK,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::CHAKRAM,
            A::RETURN_CHAKRAM,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::MUTUALLY_ASSURED_DESTRUCTION,
            A::FOCUSED_DETONATE,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::REACTIVE_TAZER,
            A::REACTIVE_TAZER_STOP,
            W::CompanionReady,
            P::InsteadOf,
        ),
        swap(
            A::TINY_TREE_GRAB,
            A::TINY_TOSS_TREE,
            W::Wears(E::TINY_TREE_GRAB),
            P::InsteadOf,
        ),
        swap(
            A::ARMAGEDDON,
            A::ARMAGEDDON_END,
            W::Wears(E::ARMAGEDDON_CHARGE),
            P::InsteadOf,
        ),
        swap(
            A::SNOWBALL,
            A::LAUNCH_SNOWBALL,
            W::Wears(E::TUSK_SNOWBALL_MOVEMENT),
            P::InsteadOf,
        ),
        swap(
            A::WISP_TETHER,
            A::WISP_TETHER_BREAK,
            W::CompanionReady,
            P::InsteadOf,
        ),
        // --- Beside: appears on its own button beside its primary ability while active ---
        swap(
            A::SPIRIT_FORM,
            A::SOLAR_BIND,
            W::Wears(E::SPIRIT_FORM),
            P::Beside,
        ),
        swap(
            A::ANCESTRAL_SPIRIT,
            A::MOVE_SPIRIT,
            W::CompanionReady,
            P::Beside,
        ),
        swap(
            A::WISP_SPIRITS,
            A::WISP_SPIRITS_IN,
            W::CompanionReady,
            P::Beside,
        ),
        swap(
            A::WISP_SPIRITS,
            A::WISP_SPIRITS_OUT,
            W::CompanionReady,
            P::Beside,
        ),
        // --- AlwaysButOff: stays on its own button permanently, disabled while inactive ---
        swap(
            A::TREE_DANCE,
            A::PRIMAL_SPRING,
            W::Wears(E::TREE_DANCE_PERCH),
            P::AlwaysButOff,
        ),
        swap(
            A::ILLUSORY_ORB,
            A::ETHEREAL_JAUNT,
            W::CompanionReady,
            P::AlwaysButOff,
        ),
        swap(
            A::SUN_RAY,
            A::SUN_RAY_TOGGLE_MOVE,
            W::CompanionReady,
            P::AlwaysButOff,
        ),
        swap(
            A::PHANTASM,
            A::ARMAGEDDON,
            W::CompanionReady,
            P::AlwaysButOff,
        ),
        swap(
            A::SUMMON_FAMILIARS,
            A::STONE_FORM_SELF_CAST,
            W::CompanionReady,
            P::AlwaysButOff,
        ),
    ]
};

/// Row index in [`BAR_SWAPS`] for each ability that has a [`BarPlace::InsteadOf`] replacement.
const INSTEAD_OF_BY_PRIMARY: [Option<u16>; ABILITY_COUNT] = {
    let mut rows = [None; ABILITY_COUNT];
    let mut at = 0;
    while at < BAR_SWAPS.len() {
        let row = BAR_SWAPS[at];
        let primary = row.primary.0 as usize;
        assert!(!ABILITIES[primary].retired, "a retired ability has a swap");
        if matches!(row.place, BarPlace::InsteadOf) {
            assert!(rows[primary].is_none(), "two actions take one button");
            rows[primary] = Some(at as u16);
        }
        at += 1;
    }
    rows
};

/// Row index in [`BAR_SWAPS`] for each sub-ability, by ability id.
const ROW_BY_SUB: [Option<u16>; ABILITY_COUNT] = {
    let mut rows = [None; ABILITY_COUNT];
    let mut at = 0;
    while at < BAR_SWAPS.len() {
        let row = BAR_SWAPS[at];
        let sub = row.sub.0 as usize;
        assert!(rows[sub].is_none(), "one sub-ability appears twice");
        assert!(!ABILITIES[sub].retired, "a sub-ability is retired");
        if matches!(row.place, BarPlace::InsteadOf) {
            assert!(
                INSTEAD_OF_BY_PRIMARY[sub].is_none(),
                "an InsteadOf sub-ability cannot itself have an InsteadOf sub-ability"
            );
        }
        rows[sub] = Some(at as u16);
        at += 1;
    }
    rows
};

/// Whether each ability replaces another's button (`BarPlace::InsteadOf`), by ability id.
const IS_SUB: [bool; ABILITY_COUNT] = {
    let mut subs = [false; ABILITY_COUNT];
    let mut at = 0;
    while at < BAR_SWAPS.len() {
        if matches!(BAR_SWAPS[at].place, BarPlace::InsteadOf) {
            subs[BAR_SWAPS[at].sub.0 as usize] = true;
        }
        at += 1;
    }
    subs
};

/// Whether each ability comes onto its holder's bar and leaves it as the match goes, by ability id.
const COMES_AND_GOES: [bool; ABILITY_COUNT] = {
    let mut moving = IS_SUB;
    let mut at = 0;
    while at < BAR_SWAPS.len() {
        if matches!(BAR_SWAPS[at].place, BarPlace::Beside) {
            moving[BAR_SWAPS[at].sub.0 as usize] = true;
        }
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

/// Compile-time lookup of the [`BarPlace::InsteadOf`] sub-ability for `primary`, if any.
#[must_use]
#[inline]
pub const fn const_instead_of_sub(primary: AbilityId) -> Option<AbilityId> {
    let AbilityId(raw) = primary;
    let idx = raw as usize;
    if idx >= ABILITY_COUNT {
        return None;
    }
    match INSTEAD_OF_BY_PRIMARY[idx] {
        Some(row) => Some(BAR_SWAPS[row as usize].sub),
        None => None,
    }
}

/// Compile-time lookup of the `(primary, sub)` pair for either side of a [`BarPlace::InsteadOf`]
/// row in [`BAR_SWAPS`].
#[must_use]
#[inline]
pub const fn const_instead_of_pair(id: AbilityId) -> Option<(AbilityId, AbilityId)> {
    let AbilityId(raw) = id;
    let idx = raw as usize;
    if idx >= ABILITY_COUNT {
        return None;
    }
    if let Some(row) = INSTEAD_OF_BY_PRIMARY[idx] {
        let swap = BAR_SWAPS[row as usize];
        return Some((swap.primary, swap.sub));
    }
    if let Some(row) = ROW_BY_SUB[idx] {
        let swap = BAR_SWAPS[row as usize];
        if matches!(swap.place, BarPlace::InsteadOf) {
            return Some((swap.primary, swap.sub));
        }
    }
    None
}

/// The [`BarPlace::InsteadOf`] rule for `primary`, if it has one.
#[must_use]
#[inline]
pub fn bar_swap_for_primary(primary: AbilityId) -> Option<&'static BarSwap> {
    let idx = INSTEAD_OF_BY_PRIMARY
        .get(usize::from(primary.0))
        .copied()
        .flatten()?;
    Some(&BAR_SWAPS[usize::from(idx)])
}

/// The [`BarSwap`] row whose sub-ability is `sub`, if it has one.
#[must_use]
#[inline]
pub fn bar_swap_for_sub(sub: AbilityId) -> Option<&'static BarSwap> {
    let idx = ROW_BY_SUB.get(usize::from(sub.0)).copied().flatten()?;
    Some(&BAR_SWAPS[usize::from(idx)])
}

/// The action that takes the button of `primary` while it can be used, if there is one.
#[must_use]
#[inline]
pub fn contextual_sub(primary: AbilityId) -> Option<AbilityId> {
    if let Some(sub) = crate::panel::contextual_sub_from_panels(primary) {
        return Some(sub);
    }
    bar_swap_for_primary(primary).map(|row| row.sub)
}

/// Whether `id` is offered only on the button of the ability that opens it (`BarPlace::InsteadOf`),
/// never on a button of its own.
#[must_use]
#[inline]
pub fn is_contextual_sub(id: AbilityId) -> bool {
    IS_SUB.get(usize::from(id.0)).copied().unwrap_or(false)
}

/// Whether the bar of a holder of `id` changes as the match goes: `id` is an `InsteadOf` or
/// `Beside` action, the grant of an upgrade, or shown by a [`BarRule`] of its own. The buttons of
/// such a bar are numbered as they stand, those of any other by its book.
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
            let row = BAR_SWAPS
                .iter()
                .find(|swap| swap.primary == id && swap.place == BarPlace::InsteadOf);
            assert_eq!(contextual_sub(id), row.map(|swap| swap.sub), "{id:?}");
            assert_eq!(
                is_contextual_sub(id),
                BAR_SWAPS
                    .iter()
                    .any(|swap| swap.sub == id && swap.place == BarPlace::InsteadOf),
                "{id:?}"
            );
        }
        assert_eq!(
            contextual_sub(AbilityId::ILLUMINATE),
            Some(AbilityId::ILLUMINATE_END)
        );
        assert_eq!(contextual_sub(AbilityId::ILLUMINATE_END), None);
        assert_eq!(
            contextual_sub(AbilityId::UNSTABLE_CONCOCTION),
            Some(AbilityId::UNSTABLE_CONCOCTION_THROW)
        );
        assert_eq!(
            contextual_sub(AbilityId::ICE_BLAST),
            Some(AbilityId::ICE_BLAST_RELEASE)
        );
        assert_eq!(
            contextual_sub(AbilityId::TINY_TREE_GRAB),
            Some(AbilityId::TINY_TOSS_TREE)
        );
        assert_eq!(
            contextual_sub(AbilityId::HOODWINK_SHARPSHOOTER),
            Some(AbilityId::HOODWINK_SHARPSHOOTER_RELEASE)
        );
    }

    #[test]
    fn beside_and_always_but_off_rows_never_claim_parent_button() {
        for id in [
            AbilityId::SOLAR_BIND,
            AbilityId::MOVE_SPIRIT,
            AbilityId::WISP_SPIRITS_IN,
            AbilityId::WISP_SPIRITS_OUT,
        ] {
            let row = bar_swap_for_sub(id).expect("Beside row");
            assert_eq!(row.place, BarPlace::Beside, "{id:?}");
            assert!(!is_contextual_sub(id), "{id:?}");
            assert!(comes_and_goes(id), "{id:?}");
        }
        for id in [
            AbilityId::PRIMAL_SPRING,
            AbilityId::ETHEREAL_JAUNT,
            AbilityId::SUN_RAY_TOGGLE_MOVE,
            AbilityId::ARMAGEDDON,
            AbilityId::STONE_FORM_SELF_CAST,
        ] {
            let row = bar_swap_for_sub(id).expect("AlwaysButOff row");
            assert_eq!(row.place, BarPlace::AlwaysButOff, "{id:?}");
            assert!(!is_contextual_sub(id), "{id:?}");
            assert!(!comes_and_goes(id), "{id:?}");
        }
        // Primal Spring and Armageddon are AlwaysButOff for their opener and primary for their cancel.
        assert_eq!(
            contextual_sub(AbilityId::PRIMAL_SPRING),
            Some(AbilityId::PRIMAL_SPRING_EARLY)
        );
        assert_eq!(
            contextual_sub(AbilityId::ARMAGEDDON),
            Some(AbilityId::ARMAGEDDON_END)
        );
        // Troll Warlord keeps both Whirling Axes buttons on the bar in either stance.
        assert_eq!(contextual_sub(AbilityId::WHIRLING_AXES_RANGED), None);
        assert!(!is_contextual_sub(AbilityId::WHIRLING_AXES_MELEE));
        // Freezing Field Stop and Dawnbreaker Land both require Scepter.
        assert_eq!(
            bar_swap_for_primary(AbilityId::FREEZING_FIELD).map(|r| r.when),
            Some(BarWhen::WearsWithUpgrade(
                EffectId::FREEZING_FIELD,
                HeroUpgrade::Scepter
            ))
        );
        assert_eq!(
            bar_swap_for_primary(AbilityId::SOLAR_GUARDIAN).map(|r| r.when),
            Some(BarWhen::WearsWithUpgrade(
                EffectId::SOLAR_GUARDIAN_AIR,
                HeroUpgrade::Scepter
            ))
        );
    }

    #[test]
    fn an_id_past_the_table_swaps_with_nothing() {
        let past = AbilityId(u16::MAX);
        assert_eq!(contextual_sub(past), None);
        assert_eq!(bar_swap_for_primary(past), None);
        assert_eq!(bar_swap_for_sub(past), None);
        assert!(!is_contextual_sub(past));
        assert!(!comes_and_goes(past));
    }

    #[test]
    fn actions_grants_and_bar_rules_come_and_go_while_plain_abilities_stay() {
        assert!(comes_and_goes(AbilityId::UNTRANSFORM), "takes a button");
        assert!(comes_and_goes(AbilityId::TINY_TOSS_TREE), "takes a button");
        assert!(
            is_contextual_sub(AbilityId::TINY_TOSS_TREE),
            "replaces Tree Grab"
        );
        assert!(
            is_contextual_sub(AbilityId::HOODWINK_SHARPSHOOTER_RELEASE),
            "replaces Sharpshooter"
        );
        assert!(comes_and_goes(AbilityId::FLAMETHROWER), "a Shard grant");
        assert!(comes_and_goes(AbilityId::GOBBLE_UP), "a Scepter grant");
        assert!(comes_and_goes(AbilityId::KUNKKA_RETURN), "takes a button");
        assert!(!comes_and_goes(AbilityId::MISCHIEF), "its button stays");
        assert!(!comes_and_goes(AbilityId::STORM_BOLT));
    }

    #[test]
    fn disclosure_and_replacement_action_derive_every_instead_of_swap() {
        for &BarSwap {
            primary,
            sub,
            place,
            ..
        } in BAR_SWAPS
        {
            if place != BarPlace::InsteadOf {
                continue;
            }
            assert_eq!(
                crate::replacement_action(primary),
                Some(sub),
                "replacement_action({primary:?})"
            );
            for id in [primary, sub] {
                assert_eq!(
                    crate::disclosure::own_side_ability_swap(id),
                    Some((primary, sub)),
                    "own_side_ability_swap({id:?})"
                );
            }
        }
    }
}
