//! What the client is told of Troll Warlord beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

/// The buttons shown, in order.
fn bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat)
        .abilities
        .iter()
        .filter(|button| button.visible())
        .map(|button| button.id)
        .collect()
}

#[test]
#[ignore = "pv3 RED: the Whirling Axes of the other stance have no button, and in live Dota 7029 can be thrown in either: in the ranged stance live shows [Switch Stance, Ranged Axes, Melee Axes, Fervor, Rage, Trance], dotaoss leaves the Melee Axes out"]
fn both_kinds_of_whirling_axes_have_a_button_in_either_stance() {
    let (mut s, [troll, axe]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.observe(axe).alive.assert_true();
    let both = [
        Ab::SWITCH_STANCE,
        Ab::WHIRLING_AXES_RANGED,
        Ab::WHIRLING_AXES_MELEE,
        Ab::FERVOR,
        Ab::BERSERKERS_RAGE,
        Ab::BATTLE_TRANCE,
    ];
    assert_eq!(bar(&s, troll), both, "ranged");
    s.hero(troll).cast(Ab::SWITCH_STANCE).until_cast();
    s.advance(500.ms());
    s.observe(axe).alive.assert_true();
    assert_eq!(bar(&s, troll), both, "melee");
}

#[test]
#[ignore = "pv3 RED: Fervor stack effect uses an invented modifier key (live Dota 7029 modifier_troll_warlord_fervor; dotaoss modifier_troll_warlord_fervor_stacks)"]
fn fervor_effect_uses_live_dota_modifier_key() {
    // Live Dota 7029 (`FindAllModifiers` & `abilities_english.txt`): Fervor's stack modifier is
    // `modifier_troll_warlord_fervor`, not `modifier_troll_warlord_fervor_stacks`.
    let def = dotaoss_core::effect_def(dotaoss_proto::EffectId::FERVOR_STACKS);
    assert_eq!(def.map(|d| d.key), Some("modifier_troll_warlord_fervor"));
}
