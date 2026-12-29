//! Reads the numbered Aghanim's Scepter option an Invoker chose off its orbs.
//!
//! The replay carries no order and no panel state for the choice, but the option raises one orb a
//! level that no skill point paid for (build 6997: the orb reads one level, and one maximum,
//! higher; the same orb whether the Scepter is held, dropped or bought again). So the choice is
//! the first sample in which an orb rose without a skill point spent on it.

use dotaoss_proto::{AbilityId, AbilityView};

/// The orbs in the order of an option: the option n raises ORBS[n - 1].
const ORBS: [AbilityId; 3] = [AbilityId::QUAS, AbilityId::WEX, AbilityId::EXORT];

/// One look at an Invoker's orbs and skill points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OrbSample {
    /// The levels the orbs show: Quas, Wex, Exort.
    pub orbs: [u8; 3],
    /// Skill points spent so far on anything: the hero's total points less the unspent ones.
    pub spent: i32,
    /// Of those, the talents and Attribute Bonus levels learned: points no orb received.
    pub elsewhere: i32,
}

/// Follows one Invoker through its samples until it chooses its Scepter option.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ScepterChoiceWatch {
    before: Option<OrbSample>,
    option: u8,
}

impl ScepterChoiceWatch {
    /// The option chosen, counted from 1 like the order's; 0 until one is seen.
    pub(crate) fn option(&self) -> u8 {
        self.option
    }

    /// Raises the chosen orb's maximum and recomputes its `learnable` flag so an orb at 8 of 9
    /// (7 paid ranks + 1 Scepter rank) remains learnable when the hero has unspent points.
    /// Only applies while the latest sample shows the bonus level: with the Scepter away every orb
    /// shows what points paid for and nothing more.
    pub(crate) fn show_raised_maximum_with_learnable(
        &self,
        abilities: &mut [AbilityView],
        hero_level: u8,
        ability_points: i32,
        can_learn_directly: bool,
    ) {
        let Some(latest) = self.before else {
            return;
        };
        let paid = latest.spent - latest.elsewhere;
        let shown: i32 = latest.orbs.iter().map(|&level| i32::from(level)).sum();
        if self.option == 0 || shown <= paid {
            return;
        }
        let raised = ORBS[usize::from(self.option - 1)];
        let has_invoke = abilities.iter().any(|view| view.id == AbilityId::INVOKE);
        let Some(view) = abilities.iter_mut().find(|view| view.id == raised) else {
            return;
        };
        let kind_maximum =
            dotaoss_core::ability_def(raised).map_or(view.max_level, |def| def.max_level);
        let level = view.level.unwrap_or_default();
        view.max_level = kind_maximum.saturating_add(1).max(level);
        view.set_learnable(Some(crate::kit::compute_ability_learnable_with_invoke(
            raised,
            level,
            view.max_level,
            hero_level,
            ability_points,
            can_learn_directly,
            has_invoke,
        )));
    }

    /// Takes the hero's next sample, in time order. Answers the option when this sample shows the
    /// choice made, once: later samples of the same orb (the Scepter dropped and taken up again)
    /// show nothing new, and a sample that cannot tell which orb rose answers nothing.
    pub(crate) fn observe(&mut self, now: OrbSample) -> Option<u8> {
        let before = self.before.replace(now)?;
        if self.option != 0 {
            return None;
        }
        let rises = [0, 1, 2].map(|orb| i32::from(now.orbs[orb]) - i32::from(before.orbs[orb]));
        let learned_into_orbs =
            ((now.spent - now.elsewhere) - (before.spent - before.elsewhere)).max(0);
        let risen: i32 = rises.iter().map(|rise| (*rise).max(0)).sum();
        if risen != learned_into_orbs + 1 {
            return None;
        }
        // One orb gained a level no point paid for. When one orb alone rose, it is that one; when a
        // learned point rose another beside it, the sample cannot tell them apart.
        let mut risers = (0..3).filter(|&orb| rises[orb] > 0);
        let orb = match (risers.next(), risers.next()) {
            (Some(only), None) => only,
            _ => return None,
        };
        self.option = u8::try_from(orb + 1).expect("an orb index is below 3");
        Some(self.option)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(orbs: [u8; 3], spent: i32, elsewhere: i32) -> OrbSample {
        OrbSample {
            orbs,
            spent,
            elsewhere,
        }
    }

    fn watch(samples: &[OrbSample]) -> (ScepterChoiceWatch, Vec<Option<u8>>) {
        let mut watch = ScepterChoiceWatch::default();
        let answers = samples.iter().map(|&one| watch.observe(one)).collect();
        (watch, answers)
    }

    /// A real Invoker of build 6997: its orbs stood at 8, 8 and 8 with 24 points
    /// spent and none on talents; Quas then read 9 with no point spent.
    #[test]
    fn a_quas_level_no_point_paid_for_is_option_1() {
        let (watch, answers) = watch(&[
            sample([8, 8, 8], 24, 0),
            sample([8, 8, 8], 24, 0),
            sample([9, 8, 8], 24, 0),
        ]);
        assert_eq!(answers, [None, None, Some(1)]);
        assert_eq!(watch.option(), 1);
    }

    /// A second real Invoker: Exort rose from 8 to 9 with six points unspent and nothing spent.
    #[test]
    fn an_exort_level_no_point_paid_for_is_option_3() {
        let (_, answers) = watch(&[sample([8, 8, 8], 21, 0), sample([8, 8, 9], 21, 0)]);
        assert_eq!(answers, [None, Some(3)]);
    }

    #[test]
    fn an_orb_learned_with_a_point_is_no_choice() {
        let (watch, answers) = watch(&[sample([5, 8, 8], 21, 0), sample([6, 8, 8], 22, 0)]);
        assert_eq!(answers, [None, None]);
        assert_eq!(watch.option(), 0);
    }

    #[test]
    fn a_point_spent_on_a_talent_pays_for_no_orb() {
        let (_, answers) = watch(&[sample([8, 8, 7], 22, 1), sample([8, 8, 8], 23, 2)]);
        assert_eq!(
            answers,
            [None, Some(3)],
            "the point went to the talent, Exort rose"
        );
        let (_, answers) = watch(&[sample([8, 8, 7], 22, 1), sample([8, 8, 7], 23, 2)]);
        assert_eq!(answers, [None, None], "a talent alone raises no orb");
    }

    #[test]
    fn a_learn_and_a_choice_in_one_sample_stay_unresolved() {
        let (_, answers) = watch(&[sample([5, 8, 8], 21, 0), sample([6, 9, 8], 22, 0)]);
        assert_eq!(
            answers,
            [None, None],
            "two orbs rose and one point paid: unresolved"
        );
    }

    fn orb_views(levels: [u8; 3]) -> [AbilityView; 3] {
        let view = |id, level| AbilityView {
            id,
            level: Some(level),
            max_level: 8,
            aim: dotaoss_proto::Aim::Own,
            passive: true,
            on: false,
            own: Some(dotaoss_proto::OwnAbilityView {
                cooldown: None,
                mana_cost: 0,
                range: Some(0),
                learnable: false,
                enabled: false,
                charges: 0,
                charge_restore: None,
            }),
        };
        [
            view(ORBS[0], levels[0]),
            view(ORBS[1], levels[1]),
            view(ORBS[2], levels[2]),
        ]
    }

    fn maximums(views: &[AbilityView]) -> Vec<u8> {
        views.iter().map(|view| view.max_level).collect()
    }

    /// The watch after the samples, and the orb views the last of them shows.
    fn shown_after(samples: &[OrbSample]) -> [AbilityView; 3] {
        let (watch, _) = watch(samples);
        let latest = samples.last().expect("a sample").orbs;
        let mut views = orb_views(latest);
        watch.show_raised_maximum_with_learnable(&mut views, 25, 0, true);
        views
    }

    #[test]
    fn the_chosen_orb_below_its_top_shows_one_maximum_above_the_kind() {
        let views = shown_after(&[sample([7, 8, 8], 23, 0), sample([7, 9, 8], 23, 0)]);
        assert_eq!(maximums(&views), [8, 9, 8], "Wex at 8 of 9");
    }

    #[test]
    fn the_chosen_orb_learned_to_its_top_shows_nine_of_nine() {
        let views = shown_after(&[sample([8, 8, 8], 24, 0), sample([8, 8, 9], 24, 0)]);
        assert_eq!(maximums(&views), [8, 8, 9], "Exort at 9 of 9");
    }

    #[test]
    fn the_chosen_orb_learned_a_point_after_the_choice_keeps_its_raised_maximum() {
        let views = shown_after(&[
            sample([7, 8, 8], 23, 0),
            sample([8, 8, 8], 23, 0),
            sample([9, 8, 8], 24, 0),
        ]);
        assert_eq!(maximums(&views), [9, 8, 8], "Quas at 9 of 9 after a point");
    }

    #[test]
    fn no_orb_maximum_is_raised_before_a_choice_is_seen() {
        let views = shown_after(&[sample([7, 8, 8], 23, 0), sample([7, 8, 8], 23, 0)]);
        assert_eq!(maximums(&views), [8, 8, 8]);
    }

    #[test]
    fn no_orb_maximum_is_raised_while_the_scepter_is_away() {
        let views = shown_after(&[
            sample([7, 8, 8], 23, 0),
            sample([7, 9, 8], 23, 0),
            sample([7, 8, 8], 23, 0),
        ]);
        assert_eq!(maximums(&views), [8, 8, 8], "dropped: nothing unpaid");
    }

    #[test]
    fn the_raised_maximum_returns_with_the_scepter_taken_up_again() {
        let views = shown_after(&[
            sample([7, 8, 8], 23, 0),
            sample([7, 9, 8], 23, 0),
            sample([7, 8, 8], 23, 0),
            sample([7, 9, 8], 23, 0),
        ]);
        assert_eq!(maximums(&views), [8, 9, 8]);
    }

    #[test]
    fn the_scepter_dropped_and_taken_up_again_shows_no_second_choice() {
        let (watch, answers) = watch(&[
            sample([8, 8, 8], 24, 0),
            sample([8, 9, 8], 24, 0),
            sample([8, 8, 8], 24, 0),
            sample([8, 9, 8], 24, 0),
        ]);
        assert_eq!(answers, [None, Some(2), None, None]);
        assert_eq!(watch.option(), 2);
    }

    #[test]
    fn raising_orb_maximum_recomputes_learnable_at_eight_of_nine() {
        let (watch, _) = watch(&[sample([7, 8, 7], 22, 0), sample([8, 8, 7], 22, 0)]);
        let mut views = orb_views([8, 8, 7]);
        assert_eq!(views[0].learnable(), Some(false));
        watch.show_raised_maximum_with_learnable(&mut views, 22, 1, true);
        assert_eq!(views[0].max_level, 9);
        assert_eq!(views[0].learnable(), Some(true));
    }
}
