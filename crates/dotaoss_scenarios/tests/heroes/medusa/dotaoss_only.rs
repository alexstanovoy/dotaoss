//! What the client is told of Medusa beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each expected value here was read off live build 7029 and is quoted where compared.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat)
        .abilities
        .iter()
        .filter(|button| button.visible())
        .map(|button| button.id)
        .collect()
}

#[test]
fn medusa_ability_bar_hides_cold_blooded_before_shard_and_hides_mana_shield() {
    // Live Dota 7029 (`GetAbilityByIndex` non-hidden):
    // - Bare L1: 0:medusa_split_shot, 1:medusa_mystic_snake, 2:medusa_gorgon_grasp,
    //   (3:medusa_cold_blooded hidden), (4:medusa_mana_shield hidden), 5:medusa_stone_gaze.
    // - With Shard: 0:medusa_split_shot, 1:medusa_mystic_snake, 2:medusa_gorgon_grasp,
    //   3:medusa_cold_blooded (visible!), (4:medusa_mana_shield hidden), 5:medusa_stone_gaze.
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).level(18),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, medusa),
        vec![
            Ab::SPLIT_SHOT,
            Ab::MYSTIC_SNAKE,
            Ab::GORGON_GRASP,
            Ab::STONE_GAZE,
        ],
        "without Shard"
    );

    s.hero(medusa).shard();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, medusa),
        vec![
            Ab::SPLIT_SHOT,
            Ab::MYSTIC_SNAKE,
            Ab::GORGON_GRASP,
            Ab::COLD_BLOODED,
            Ab::STONE_GAZE,
        ],
        "with Shard"
    );
}

#[test]
#[ignore = "pv3 RED: effect_stat has no row for Stone Gaze petrify bonus incoming physical damage (live Dota 7029 tooltip prints +35/45/55% -> +55% at R3; dotaoss None)"]
fn stone_gaze_petrify_has_a_stat_row_for_incoming_physical_damage() {
    // Live Dota 7029 `DOTA_Tooltip_modifier_medusa_stone_gaze_stone_Description` prints
    // `%dMODIFIER_PROPERTY_INCOMING_PHYSICAL_DAMAGE_PERCENTAGE%%%` (+35/45/55% at R1/R2/R3).
    let r3 = effect_stat(Ef::STONE_GAZE_STONE, &Laying::unbonused(2));
    assert_eq!(r3.map(|s| s.delta.incoming_damage_pct()), Some(55));
}
