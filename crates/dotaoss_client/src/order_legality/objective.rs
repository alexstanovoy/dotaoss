//! Admission of a move or attack at a map objective. The server casts the hidden
//! interaction the target's kind names (`ability_capture`, `ability_lamp_use`,
//! `twin_gate_portal_warp`) in place of following or attacking it, and admits the order
//! by that cast's rules: control, caster, mana. What the objective is doing (an unlit,
//! lit or put-out Watcher, a guarded or contested Outpost, a lone gate) is asked only
//! when the channel would begin, so it never bars admission: the hero walks into range
//! and the cast does nothing.
//!
//! An Underlord's Fiend's Gate stands as a pair of Twin Gates of a side, where the map's
//! own gates are the neutral team's. The server never warps through one as a map gate:
//! an allied hero (any Hero-kind body) channels it with no mana while both endpoints
//! stand, and everything else follows or attacks it.

use dotaoss_core::control::{Act, observed_control};
use dotaoss_core::{AbilityDef, ModFlags, ability_def, ability_target_kind, cost_after, kind_def};
use dotaoss_proto::{AbilityId, EffectId, ItemView, RejectReason, Team, UnitKind, UnitView};

use super::readiness::{
    has_effect, illusion, mana_affordability, mana_for_costs, possible_control,
};
use super::{OrderContext, UnknownReason, Verdict};

/// Whether a body holds the hidden interaction of an objective.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holder {
    /// The seat's own hero, whose book the match stands up with every interaction, or a
    /// courier for one every unit holds.
    Proven,
    /// A body whose book is copied or edited in ways the view does not show: an
    /// illusion, a clone body, a summon.
    Possible,
    /// A courier, for an interaction heroes alone hold.
    Absent,
}

impl OrderContext<'_> {
    /// A move or attack at a seen unit: the objective interaction its kind names when
    /// the body holds it and may aim it there, otherwise a plain follow or attack, which
    /// navigation admits.
    pub(super) fn objective_navigation(&self, body: &UnitView, mark: &UnitView) -> Verdict {
        if is_fiends_gate(mark) {
            return self.fiends_gate_navigation(body, mark);
        }
        let Some(def) = kind_def(mark.kind).interact.and_then(ability_def) else {
            return Verdict::Legal;
        };
        let holder = self.interaction_holder(body, def);
        if holder == Holder::Absent || !interaction_aims_at(body, mark, def) {
            return Verdict::Legal;
        }
        let rates_shown = body.team == self.player.team;
        let verdict = interaction_verdict(body, def, self.cheats, rates_shown);
        match (holder, verdict) {
            // A body without the interaction follows the objective instead, which is admitted.
            (Holder::Possible, Verdict::Illegal(_)) => Verdict::Unknown(UnknownReason::HiddenState),
            _ => verdict,
        }
    }

    /// The server's `can_use_fiends_gate` then its `FIENDS_GATE_SLOT` admission: a
    /// Hero-kind body of the gate's side is handed the warp whatever its book holds, and is
    /// refused only by control or by what bars any cast; the warp costs it nothing. Any
    /// other body, or a pair with an endpoint down, follows the gate instead.
    fn fiends_gate_navigation(&self, body: &UnitView, mark: &UnitView) -> Verdict {
        if body.kind != UnitKind::Hero || body.team != mark.team {
            return Verdict::Legal;
        }
        let Some(warp) = ability_def(AbilityId::TWIN_GATE_WARP) else {
            return Verdict::Unknown(UnknownReason::MalformedView);
        };
        match cast_verdict(body, warp) {
            Verdict::Illegal(_) if !self.fiends_pair_stands(mark) => {
                Verdict::Unknown(UnknownReason::HiddenState)
            }
            verdict => verdict,
        }
    }

    /// Whether the view proves the gate's pair whole: its side's endpoints in view are
    /// exactly two, the gate one of them, all standing. A side sees its own units, and a
    /// pair closes on the tick either endpoint falls, so a whole pair is what a side sees;
    /// two pairs of one side cannot be told apart, and leave the refusal unproven.
    fn fiends_pair_stands(&self, mark: &UnitView) -> bool {
        let mut endpoints = self
            .view
            .units
            .iter()
            .filter(|unit| is_fiends_gate(unit) && unit.team == mark.team);
        let (Some(one), Some(other), None) = (endpoints.next(), endpoints.next(), endpoints.next())
        else {
            return false;
        };
        (one.id == mark.id || other.id == mark.id) && one.hp > 0 && other.hp > 0
    }

    fn interaction_holder(&self, body: &UnitView, def: &AbilityDef) -> Holder {
        match body.kind {
            UnitKind::Hero if self.player.unit == Some(body.id) => Holder::Proven,
            UnitKind::Courier if def.every_unit => Holder::Proven,
            UnitKind::Courier => Holder::Absent,
            _ => Holder::Possible,
        }
    }
}

/// Whether a unit is an endpoint of a Fiend's Gate: a Twin Gate of a side.
fn is_fiends_gate(unit: &UnitView) -> bool {
    unit.kind == UnitKind::TwinGate && unit.team != Team::Neutral
}

/// Whether the interaction may be aimed at the objective, by the server's `aimable`: its
/// kind and side filter, and no Escape Act box around it.
fn interaction_aims_at(body: &UnitView, mark: &UnitView, def: &AbilityDef) -> bool {
    !has_effect(mark, EffectId::RINGMASTER_ESCAPE_ACT)
        && ability_target_kind(def, Some(mark.kind), mark.team == body.team)
}

/// The server's `check_interaction`, in its order: the caster's control for an
/// interaction (and for a gate's teleport), what bars the cast at all, then its mana.
/// `rates_shown` says whether the body's own side's view is read, which alone is shown its
/// mana cost rate.
fn interaction_verdict(
    body: &UnitView,
    def: &AbilityDef,
    cheats: bool,
    rates_shown: bool,
) -> Verdict {
    first_refusal(cast_verdict(body, def), || {
        interaction_mana(body, def, cheats, rates_shown)
    })
}

/// Checks in the server's order: the first that refuses names the refusal. An earlier check
/// the view cannot decide leaves every later one's reason unproven, as the server may refuse
/// for the earlier one first.
fn first_refusal(earlier: Verdict, later: impl FnOnce() -> Verdict) -> Verdict {
    match earlier {
        Verdict::Legal => later(),
        undecided_or_refused => undecided_or_refused,
    }
}

/// `check_interaction` short of mana: the caster's control for an interaction (and for a
/// warp's teleport), then what bars the cast at all ([`dotaoss_core::cast_refusal`]'s
/// illusion; a cooldown or level never bars a hidden interaction).
fn cast_verdict(body: &UnitView, def: &AbilityDef) -> Verdict {
    let control = observed_control(body);
    let warp = def.id == AbilityId::TWIN_GATE_WARP;
    if !control.allows(Act::Interact) || (warp && !control.allows_teleport()) {
        return Verdict::Illegal(RejectReason::Disabled);
    }
    first_refusal(hidden_control(body, def), || {
        let cast = dotaoss_core::admission::CastConditions {
            illusion: illusion(body) && !has_effect(body, EffectId::VENGEANCE_HYBRID),
            level: 1,
            ..Default::default()
        };
        dotaoss_core::admission::cast_refusal(def, cast).map_or(Verdict::Legal, Verdict::Illegal)
    })
}

/// What the view cannot prove about the caster's control: a hex has no status flag, and
/// an effect that stuns, fears or leashes may not hold under debuff immunity. A Supernova
/// passenger casts nothing but its own Sun Ray.
fn hidden_control(body: &UnitView, def: &AbilityDef) -> Verdict {
    let stunning = ModFlags::STUNNED.and(ModFlags::FEARED).and(ModFlags::HEXED);
    if possible_control(body, stunning) || has_effect(body, EffectId::SUPERNOVA_HIDING) {
        Verdict::Unknown(UnknownReason::HiddenState)
    } else if def.root_disables() && possible_control(body, ModFlags::LEASHED) {
        Verdict::Unknown(UnknownReason::RootState)
    } else {
        Verdict::Legal
    }
}

/// The server's `short_of_mana_for_cast` for an interaction at level one: Blood Magic
/// pays anything, a body with no pool warps for free, and the cost follows the body's
/// mana cost rate, which its own side is shown when it is not the table's. Under `-wtf`
/// every cost is nothing, which a cost shown above nothing disproves. A unit of another
/// side (one a cheat lets a seat drive) is shown no rate, and its cost stays unknown.
fn interaction_mana(body: &UnitView, def: &AbilityDef, cheats: bool, rates_shown: bool) -> Verdict {
    let base = dotaoss_core::ability_mana_cost(def.id, 1);
    let mana = mana_for_costs(body);
    if base == 0 || mana == i32::MAX {
        return Verdict::Legal;
    }
    if !rates_shown {
        return Verdict::Unknown(UnknownReason::HiddenState);
    }
    if body.max_mana <= 0 && def.free_without_mana {
        // A floored zero cannot tell no pool (free) from a fractional one (not free).
        return Verdict::Unknown(UnknownReason::RoundedMana);
    }
    let rate = body
        .cast_rates
        .map_or(dotaoss_core::rules::NOMINAL_BP, |(_, mana_rate)| mana_rate)
        .max(1);
    match mana_affordability(mana, cost_after(base, rate)) {
        // A hidden cost reduction or a free cast can only lower the amount owed.
        Verdict::Illegal(_)
            if has_effect(body, EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
                || (cheats && !costs_shown(body)) =>
        {
            Verdict::Unknown(UnknownReason::HiddenState)
        }
        verdict => verdict,
    }
}

/// Whether some ability or item of the body is shown costing mana, which `-wtf` never
/// lets one do.
fn costs_shown(body: &UnitView) -> bool {
    body.abilities
        .iter()
        .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
        .any(|ability| ability.mana_cost.is_some_and(|cost| cost > 0))
        || body
            .items
            .iter()
            .flatten()
            .any(|item: &ItemView| item.mana_cost > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::StatusFlags;

    fn warp() -> &'static AbilityDef {
        ability_def(AbilityId::TWIN_GATE_WARP).expect("Twin Gate warp")
    }

    fn lamp() -> &'static AbilityDef {
        ability_def(AbilityId::LAMP_USE).expect("lamp")
    }

    fn body(mana: i32) -> UnitView {
        let mut unit = super::super::pseudo_queue::tests::dummy_body(500, false);
        unit.mana = mana;
        unit.max_mana = mana.max(100);
        unit
    }

    #[test]
    fn warp_costs_the_twin_gate_mana_and_a_lamp_costs_nothing() {
        assert_eq!(
            dotaoss_core::ability_mana_cost(AbilityId::TWIN_GATE_WARP, 1),
            dotaoss_core::WARP_MANA
        );
        assert_eq!(
            interaction_verdict(&body(dotaoss_core::WARP_MANA), warp(), false, true),
            Verdict::Legal
        );
        assert_eq!(
            interaction_verdict(&body(dotaoss_core::WARP_MANA - 1), warp(), false, true),
            Verdict::Illegal(RejectReason::NotEnoughMana)
        );
        assert_eq!(
            interaction_verdict(&body(0), lamp(), false, true),
            Verdict::Legal
        );
    }

    #[test]
    fn warp_mana_follows_the_shown_cost_rate() {
        let mut unit = body(20);
        unit.cast_rates = Some((
            dotaoss_core::rules::NOMINAL_BP,
            dotaoss_core::rules::NOMINAL_BP / 2,
        ));
        assert_eq!(
            interaction_verdict(&unit, warp(), false, true),
            Verdict::Legal
        );
        unit.cast_rates = Some((
            dotaoss_core::rules::NOMINAL_BP,
            dotaoss_core::rules::NOMINAL_BP * 2,
        ));
        unit.mana = 59;
        assert_eq!(
            interaction_verdict(&unit, warp(), false, true),
            Verdict::Illegal(RejectReason::NotEnoughMana)
        );
    }

    #[test]
    fn short_warp_mana_is_unknown_with_cheats_unless_a_cost_is_shown() {
        let unit = body(10);
        assert_eq!(
            interaction_verdict(&unit, warp(), true, true),
            Verdict::Unknown(UnknownReason::HiddenState)
        );
        let mut costed = unit.clone();
        costed.abilities.push(dotaoss_proto::AbilityView {
            alternate_action: None,
            enabled: None,
            visible: true,
            id: AbilityId::RAZE_NEAR,
            level: Some(1),
            max_level: 4,
            cooldown_left: 0,
            mana_cost: Some(75),
            range: Some(0),
            aim: dotaoss_proto::Aim::Own,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        });
        assert_eq!(
            interaction_verdict(&costed, warp(), true, true),
            Verdict::Illegal(RejectReason::NotEnoughMana)
        );
    }

    #[test]
    fn a_poolless_body_cannot_prove_a_free_warp() {
        let mut unit = body(0);
        unit.max_mana = 0;
        assert_eq!(
            interaction_verdict(&unit, warp(), false, true),
            Verdict::Unknown(UnknownReason::RoundedMana)
        );
    }

    #[test]
    fn stun_fear_disables_every_interaction_and_root_only_the_warp() {
        for (bits, lamp_verdict, warp_verdict) in [
            (
                StatusFlags::STUNNED,
                RejectReason::Disabled,
                RejectReason::Disabled,
            ),
            (
                StatusFlags::FEARED,
                RejectReason::Disabled,
                RejectReason::Disabled,
            ),
        ] {
            let mut unit = body(100);
            unit.statuses.bits = bits;
            assert_eq!(
                interaction_verdict(&unit, lamp(), false, true),
                Verdict::Illegal(lamp_verdict)
            );
            assert_eq!(
                interaction_verdict(&unit, warp(), false, true),
                Verdict::Illegal(warp_verdict)
            );
        }
        let mut rooted = body(100);
        rooted.statuses.bits = StatusFlags::ROOTED;
        assert_eq!(
            interaction_verdict(&rooted, lamp(), false, true),
            Verdict::Legal
        );
        assert_eq!(
            interaction_verdict(&rooted, warp(), false, true),
            Verdict::Illegal(RejectReason::Disabled)
        );
    }

    #[test]
    fn silence_bars_no_interaction() {
        let mut unit = body(100);
        unit.statuses.bits = StatusFlags::SILENCED;
        assert_eq!(
            interaction_verdict(&unit, lamp(), false, true),
            Verdict::Legal
        );
        assert_eq!(
            interaction_verdict(&unit, warp(), false, true),
            Verdict::Legal
        );
    }

    #[test]
    fn an_illusion_casts_no_interaction() {
        let mut unit = body(100);
        unit.effects.push(dotaoss_proto::EffectView {
            effective_controls: 0,
            id: EffectId::ILLUSION,
            ticks_left: None,
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: None,
        });
        assert_eq!(
            interaction_verdict(&unit, lamp(), false, true),
            Verdict::Illegal(RejectReason::NotCastable)
        );
    }

    fn effect(id: EffectId) -> dotaoss_proto::EffectView {
        dotaoss_proto::EffectView {
            effective_controls: 0,
            id,
            ticks_left: None,
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: None,
        }
    }

    #[test]
    fn a_possibly_hexed_or_supernova_illusion_leaves_its_refusal_unnamed() {
        for hidden in [EffectId::LION_VOODOO, EffectId::SUPERNOVA_HIDING] {
            let mut unit = body(100);
            unit.effects.push(effect(EffectId::ILLUSION));
            unit.effects.push(effect(hidden));
            assert_eq!(
                cast_verdict(&unit, warp()),
                Verdict::Unknown(UnknownReason::HiddenState),
                "{hidden:?}: the server may say Disabled before NotCastable"
            );
        }
        let mut possibly_hexed_short = body(0);
        possibly_hexed_short
            .effects
            .push(effect(EffectId::LION_VOODOO));
        assert_eq!(
            interaction_verdict(&possibly_hexed_short, warp(), false, true),
            Verdict::Unknown(UnknownReason::HiddenState),
            "nor does a later mana check name it"
        );
    }

    #[test]
    fn a_unit_of_another_side_has_no_shown_rate_so_its_warp_cost_is_unknown() {
        for mana in [0, dotaoss_core::WARP_MANA, 10_000] {
            assert_eq!(
                interaction_verdict(&body(mana), warp(), true, false),
                Verdict::Unknown(UnknownReason::HiddenState),
                "mana {mana}"
            );
        }
        assert_eq!(
            interaction_verdict(&body(0), lamp(), true, false),
            Verdict::Legal
        );
    }
}
