//! What the client is told of Drow Ranger beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// The modifiers told on a hero that name one of Drow Ranger's, in order.
fn told(s: &TestServer, seat: SeatHandle) -> Vec<&'static str> {
    s.view(seat)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("drow"))
        .collect()
}

#[test]
#[ignore = "pv3 RED: the aura of Marksmanship is told under a name no tooltip has: live Dota 7029 shows modifier_drow_ranger_marksmanship_aura_bonus, dotaoss modifier_drow_ranger_trueshot_aura"]
fn precision_aura_goes_by_the_name_its_tooltip_has() {
    let (mut s, [drow, sven]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(1),
        Seat::rad(HeroId::SVEN).east(300),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(1.s());
    s.observe(sven).alive.assert_true();
    assert_eq!(
        told(&s, drow),
        ["modifier_drow_ranger_marksmanship_aura_bonus"]
    );
}

#[test]
#[ignore = "pv3 RED: Gust is not told on Drow Ranger: a second after the cast live Dota 7029 shows her modifier_drow_ranger_wave_of_silence_buff for 6 s, dotaoss nothing"]
fn gust_shows_on_drow_for_as_long_as_it_silences() {
    let (mut s, [drow, lina]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(7).learn(Ab::GUST, 4),
        Seat::dire(HeroId::LINA).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(drow).cast_on(Ab::GUST, arena_east(800)).until_cast();
    s.advance(1.s());
    s.observe(lina).silenced.assert_true();
    let gusts: Vec<_> = told(&s, drow)
        .into_iter()
        .filter(|key| key.contains("wave_of_silence"))
        .collect();
    assert_eq!(gusts, ["modifier_drow_ranger_wave_of_silence_buff"]);
}

#[test]
fn precision_aura_is_told_in_her_agility() {
    let (s, [drow]) = TestServer::builder()
        .arena_defaults()
        .day()
        .seats([Seat::rad(HeroId::DROW_RANGER)])
        .build();
    // One Q16.16 division can drop less than one low bit from the exact 26.64.
    let value = i64::from(s.view(drow).attributes.agility.raw) * 100;
    let exact = i64::from(Fixed::ONE.raw) * 2664;
    assert!(
        (exact - 100..=exact).contains(&value),
        "agility × 100 in fixed-point units was {value}"
    );
}

#[test]
#[ignore = "pv3 RED: Glacier's hilltop buff goes by an invented name (live: modifier_drow_ranger_glacier_hilltop; dotaoss: modifier_drow_ranger_glacier_hilltop_buff)"]
fn glacier_hilltop_wears_the_name_of_dota() {
    let (mut s, [drow, _]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(15).shard(),
        Seat::dire(HeroId::AXE).east(1000),
    ])
    .passive()
    .build();
    s.hero(drow).cast(Ab::GLACIER).until_cast();
    s.advance(200.ms());
    let hill: Vec<_> = told(&s, drow)
        .into_iter()
        .filter(|key| key.contains("glacier_hilltop"))
        .collect();
    assert_eq!(hill, ["modifier_drow_ranger_glacier_hilltop"]);
}

#[test]
#[ignore = "pv3 RED: Frost Arrows and Gust told reaches ignore attack-range and cast-range bonuses (live: Frost Arrows 625 -> 700 L15R -> 830 +Dragon Lance, Gust 900 -> 1100 +Aether Lens; dotaoss: 625 and 900)"]
fn frost_arrows_and_gust_told_reaches_include_range_bonuses() {
    let (mut s, [drow, _]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(15)
            .skills(&[(Ab::FROST_ARROWS, 4), (Ab::GUST, 4)]),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .with_spectator()
    .build();
    assert_eq!(s.view(drow).ability(Ab::FROST_ARROWS).range(), Some(625));
    assert_eq!(s.view(drow).ability(Ab::GUST).range(), Some(900));

    s.hero(drow).talent("special_bonus_attack_range_75");
    s.advance(100.ms());
    assert_eq!(s.view(drow).ability(Ab::FROST_ARROWS).range(), Some(700));

    s.hero(drow)
        .item("item_dragon_lance")
        .item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(drow).ability(Ab::FROST_ARROWS).range(), Some(830));
    assert_eq!(s.view(drow).ability(Ab::GUST).range(), Some(1100));
}
