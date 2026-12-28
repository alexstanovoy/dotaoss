//! Which abilities of a hero have a button on its bar, and in what order.
//!
//! An order names an ability by its button, so a replay has to number the buttons as the live server
//! does. There an ability of the hero's own always has one, unless its nature hides it. The grant of
//! a Scepter or a Shard and the action that a running ability offers come and go instead, and Dota
//! tells when: it hides what is not offered.

use dotaoss_core::{
    BarRule, ability_def, contextual_swap, contextual_swap::comes_and_goes, is_hero_innate,
    is_linked_sub_ability,
};
use dotaoss_proto::{AbilityId, AbilityView, HeroId};

/// An ability as its unit holds it.
#[derive(Clone, Copy)]
pub(crate) struct Held {
    pub(crate) id: AbilityId,
    pub(crate) level: u8,
    /// Whether Dota hides it.
    pub(crate) hidden: bool,
}

/// The level an ability is told at. Dota gives an action the level of the ability that opens it, the
/// live server no more than its own table has.
pub(crate) fn told_level(id: AbilityId, level: u8) -> u8 {
    match ability_def(id) {
        Some(def) if is_linked_sub_ability(id) && def.mana.len() <= 1 => level.min(def.max_level),
        _ => level,
    }
}

/// Whether an action never has a button of its own: it takes the one of the ability that opens it.
pub(crate) fn takes_anothers_button(id: AbilityId) -> bool {
    contextual_swap::is_contextual_sub(id)
        || relabels(id)
        || matches!(
            id,
            AbilityId::SHODO_SAI_PARRY_CANCEL | AbilityId::MORPH_REPLICATE
        )
        || ability_def(id).is_some_and(|def| def.bar == BarRule::InParentButton)
}

/// Whether the live server holds an action and the ability that opens it in one entry of a book, so
/// that the two are never told together.
pub(crate) fn relabels(id: AbilityId) -> bool {
    matches!(
        id,
        AbilityId::ICARUS_DIVE_STOP
            | AbilityId::LAUNCH_FIRE_SPIRIT
            | AbilityId::SUN_RAY_STOP
            | AbilityId::ROLLUP_STOP
            | AbilityId::GYROSHELL_STOP
            | AbilityId::BEX_SHRIEK_STOP
            | AbilityId::BEX_ENGORGE
            | AbilityId::FUNHOUSE_MIRROR
            | AbilityId::STRONGMAN_TONIC
            | AbilityId::WHOOPEE_CUSHION
            | AbilityId::SUMMON_UNICYCLE
    )
}

/// Whether a hero can use an ability that it holds: an action or a grant that Dota hides is not
/// offered.
pub(crate) fn is_offered(held: Held) -> bool {
    !held.hidden || !(comes_and_goes(held.id) || takes_anothers_button(held.id))
}

/// Whether an ability that a hero holds has a button. One that is not among its own goes by Dota,
/// but the innate that the live server keeps beside them has none.
pub(crate) fn has_button_on(hero: HeroId, held: Held) -> bool {
    let is_own = dotaoss_core::hero_def(hero).is_some_and(|def| def.abilities.contains(&held.id));
    if is_own {
        return has_button(held);
    }
    !held.hidden && !takes_anothers_button(held.id) && own_innate(hero) != Some(held.id)
}

/// Whether an ability of a hero's own has a button.
fn has_button(held: Held) -> bool {
    // These two have a fixed place on the bars of Morphling and Rubick.
    if matches!(
        held.id,
        AbilityId::ATTRIBUTE_SHIFT_STR | AbilityId::CURIOSITY
    ) {
        return true;
    }
    if takes_anothers_button(held.id) || (held.id == AbilityId::SPOTLIGHT && held.level == 0) {
        return false;
    }
    if contextual_swap::bar_swap_for_sub(held.id)
        .is_some_and(|row| row.place == contextual_swap::BarPlace::AlwaysButOff)
    {
        return true;
    }
    if comes_and_goes(held.id) {
        return !held.hidden;
    }
    ability_def(held.id).map_or(!held.hidden, |def| !def.hidden)
}

/// Whether an ability of a hero of Ability Draft may have a button. Dota leaves some that nobody
/// drafted on it, hidden and unlearned.
pub(crate) fn may_have_button_when_drafted(held: Held, body: HeroId) -> bool {
    if own_innate(body) == Some(held.id) {
        return has_button_on(body, held);
    }
    !takes_anothers_button(held.id) && (!held.hidden || held.level > 0)
}

/// Whether one that may has it. Dota hides an ability while an action of it is offered, and then
/// the live server has the two side by side or the action in its place.
pub(crate) fn has_button_when_drafted(held: Held, body: HeroId, offers_an_action: bool) -> bool {
    !held.hidden || own_innate(body) == Some(held.id) || offers_an_action
}

fn own_innate(hero: HeroId) -> Option<AbilityId> {
    dotaoss_core::hero_def(hero).and_then(|def| def.innate)
}

/// The abilities of a hero's own in the order of its buttons: a bar whose buttons come and go
/// follows the script of the hero, any other the order the hero holds its abilities in.
pub(crate) fn order_of(hero: HeroId, mut all: impl Iterator<Item = AbilityId>) -> Vec<AbilityId> {
    let own = dotaoss_core::hero_def(hero).map_or(&[][..], |def| def.abilities);
    if !all.any(comes_and_goes) {
        return own.to_vec();
    }
    let script = dotaoss_core::hero_data(hero).map_or(&[][..], |data| data.abilities);
    let place = |id: &AbilityId| {
        let key = ability_def(*id).map(|def| def.key);
        let at = script.iter().position(|held| Some(*held) == key);
        at.unwrap_or(usize::MAX)
    };
    let mut order = own.to_vec();
    order.sort_by_key(place);
    order
}

/// The same for a hero of Ability Draft: what was drafted, the actions that belong to it, the innate
/// of the body, then what the upgrades grant.
pub(crate) fn order_when_drafted(
    body: HeroId,
    all: impl Iterator<Item = AbilityId>,
) -> Vec<AbilityId> {
    let innate = own_innate(body);
    let rank = |id: &AbilityId| {
        let granted =
            ability_def(*id).is_some_and(|def| def.granted_by_scepter || def.granted_by_shard);
        if Some(*id) == innate {
            2
        } else if granted {
            3
        } else {
            u8::from(is_linked_sub_ability(*id))
        }
    };
    let mut order: Vec<AbilityId> = all.collect();
    order.sort_by_key(rank);
    order
}

/// Whether a bar too long for its buttons loses this one first: nobody presses it.
pub(crate) fn gives_way(ability: &AbilityView) -> bool {
    ability.passive
        && (is_hero_innate(ability.id)
            || ability_def(ability.id)
                .is_some_and(|def| def.granted_by_scepter || def.granted_by_shard))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(id: AbilityId, level: u8, hidden: bool) -> Held {
        Held { id, level, hidden }
    }

    /// The bar of a hero that holds these, as Dota tells them, in the order of its buttons.
    fn bar(hero: HeroId, all: &[Held]) -> Vec<AbilityId> {
        let mut buttons = order_of(hero, all.iter().map(|held| held.id));
        buttons.retain(|id| {
            all.iter()
                .any(|held| held.id == *id && has_button_on(hero, *held))
        });
        buttons
    }

    #[test]
    fn what_a_scepter_grants_stands_in_the_bar_only_once_it_is_granted() {
        let kunkka = |hidden| {
            [
                held(AbilityId::TORRENT, 1, false),
                held(AbilityId::TIDEBRINGER, 0, false),
                held(AbilityId::X_MARKS_THE_SPOT, 0, false),
                held(AbilityId::ADMIRALS_RUM, 1, false),
                held(AbilityId::TIDAL_WAVE, u8::from(!hidden), hidden),
                held(AbilityId::GHOSTSHIP, 0, false),
                held(AbilityId::KUNKKA_RETURN, 1, true),
            ]
        };
        let without = [
            AbilityId::TORRENT,
            AbilityId::TIDEBRINGER,
            AbilityId::X_MARKS_THE_SPOT,
            AbilityId::ADMIRALS_RUM,
            AbilityId::GHOSTSHIP,
        ];
        let mut with = without.to_vec();
        with.insert(4, AbilityId::TIDAL_WAVE);
        assert_eq!(bar(HeroId::KUNKKA, &kunkka(true)), without);
        assert_eq!(bar(HeroId::KUNKKA, &kunkka(false)), with);
    }

    #[test]
    fn an_innate_beside_a_heros_own_abilities_has_no_button_though_dota_shows_it() {
        let shown = |id| held(id, 1, false);
        assert!(!has_button_on(
            HeroId::EARTHSHAKER,
            shown(AbilityId::SLUGGER)
        ));
        assert!(has_button_on(
            HeroId::KUNKKA,
            shown(AbilityId::ADMIRALS_RUM)
        ));
    }

    #[test]
    fn a_running_action_joins_the_bar_and_its_ability_stays() {
        let spirit = |out: bool| {
            [
                held(AbilityId::ILLUMINATE, 1, false),
                held(AbilityId::BLINDING_LIGHT, 1, false),
                held(AbilityId::CHAKRA_MAGIC, 1, false),
                held(AbilityId::SOLAR_BIND, 1, !out),
                held(AbilityId::SPIRIT_FORM, 1, false),
            ]
        };
        let at_rest = bar(HeroId::KEEPER_OF_THE_LIGHT, &spirit(false));
        assert!(!at_rest.contains(&AbilityId::SOLAR_BIND));
        assert!(at_rest.contains(&AbilityId::SPIRIT_FORM));
        let in_form = bar(HeroId::KEEPER_OF_THE_LIGHT, &spirit(true));
        assert_eq!(in_form.len(), at_rest.len() + 1);
        assert!(in_form.contains(&AbilityId::SOLAR_BIND));
        assert!(in_form.contains(&AbilityId::SPIRIT_FORM));

        // An InsteadOf sub-ability replaces its parent button rather than adding an extra button.
        let blast = |out: bool| {
            [
                held(AbilityId::COLD_FEET, 1, false),
                held(AbilityId::ICE_VORTEX, 1, false),
                held(AbilityId::CHILLING_TOUCH, 1, false),
                held(AbilityId::ICE_BLAST, 1, out),
                held(AbilityId::ICE_BLAST_RELEASE, 1, !out),
            ]
        };
        let expected_base = [
            AbilityId::COLD_FEET,
            AbilityId::ICE_VORTEX,
            AbilityId::CHILLING_TOUCH,
            AbilityId::ICE_BLAST,
        ];
        assert_eq!(
            bar(HeroId::ANCIENT_APPARITION, &blast(false)),
            expected_base
        );
        assert_eq!(bar(HeroId::ANCIENT_APPARITION, &blast(true)), expected_base);
        assert!(takes_anothers_button(AbilityId::ICE_BLAST_RELEASE));
    }

    #[test]
    fn an_action_that_dota_hides_is_not_offered_whatever_its_level() {
        assert!(!is_offered(held(AbilityId::KUNKKA_RETURN, 1, true)));
        assert!(is_offered(held(AbilityId::KUNKKA_RETURN, 1, false)));
        assert!(!is_offered(held(AbilityId::TELEKINESIS_LAND, 1, true)));
        assert!(is_offered(held(AbilityId::ICE_BLAST, 1, true)));
    }

    #[test]
    fn an_action_is_told_at_no_higher_level_than_its_table_has() {
        assert_eq!(told_level(AbilityId::MOVE_SPIRIT, 4), 1);
        assert_eq!(told_level(AbilityId::MOVE_SPIRIT, 0), 0);
        assert_eq!(told_level(AbilityId::KUNKKA_RETURN, 4), 4);
        assert_eq!(told_level(AbilityId::ACTIVATE_FIRE_REMNANT, 3), 3);
        assert_eq!(told_level(AbilityId::TORRENT, 5), 5);
    }

    #[test]
    fn a_drafted_bar_goes_by_the_draft_and_leaves_out_what_nobody_drafted() {
        let bane = [
            held(AbilityId::DECAY, 1, false),
            held(AbilityId::THUNDER_STRIKE, 1, false),
            held(AbilityId::SUMMON_RAPTOR, 1, false),
            held(AbilityId::ICHOR_OF_NYCTASHA, 1, true),
            held(AbilityId::FIENDS_GRIP, 1, false),
            held(AbilityId::TOMBSTONE, 0, true),
            held(AbilityId::NIGHTMARE, 0, true),
            held(AbilityId::NIGHTMARE_END, 0, true),
        ];
        let mut buttons = order_when_drafted(HeroId::BANE, bane.iter().map(|held| held.id));
        buttons.retain(|id| {
            let this = *bane.iter().find(|held| held.id == *id).expect("held");
            may_have_button_when_drafted(this, HeroId::BANE)
                && has_button_when_drafted(this, HeroId::BANE, false)
        });
        assert_eq!(
            buttons[..4],
            [
                AbilityId::DECAY,
                AbilityId::THUNDER_STRIKE,
                AbilityId::SUMMON_RAPTOR,
                AbilityId::FIENDS_GRIP,
            ]
        );
        assert!(
            buttons[4..]
                .iter()
                .all(|&id| id == AbilityId::ICHOR_OF_NYCTASHA)
        );
    }

    #[test]
    fn a_drafted_ability_keeps_its_button_while_an_action_of_it_is_offered() {
        let asleep = held(AbilityId::NIGHTMARE, 2, true);
        assert!(may_have_button_when_drafted(asleep, HeroId::DISRUPTOR));
        assert!(has_button_when_drafted(asleep, HeroId::DISRUPTOR, true));
        assert!(!has_button_when_drafted(asleep, HeroId::DISRUPTOR, false));
    }
}
