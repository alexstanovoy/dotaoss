//! What a client is told of Beastmaster (Dota 7.42a, build 7029): the numbers of his talents,
//! the reach of his spells and the rows of the auras of his beasts.
//!
//! Read through `.view()` and `dotaoss_core`, which the VScript export has no word for.

use dotaoss_core::ability_data;
use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn beastmaster(skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER).level(20).skills(skills),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build()
}

/// The first value of a talent's data row.
fn talent_value(talent: &str, value: &str) -> Option<String> {
    let row = ability_data(talent)?;
    Some(format!("{:?}", row.find(value)?.first()))
}

#[test]
#[ignore = "pv3 RED: two of Beastmaster's talents have no data row, so their labels print no number (stock: 15 and 300; dotaoss: no row)"]
fn beastmaster_talents_have_the_numbers_their_labels_print() {
    // Stock `npc_dota_hero_beastmaster.txt`: `special_bonus_unique_beastmaster_5` has
    // `bonus_ms` 15 and `special_bonus_unique_beastmaster_6` has `bonus_hp` 300, which
    // "+{s:bonus_ms} Movement Speed ..." and "+{s:bonus_hp} Health ..." print.
    // Control: the talent beside them has its row.
    assert!(ability_data("special_bonus_armor_4").is_some());
    assert_eq!(
        [
            talent_value("special_bonus_unique_beastmaster_5", "bonus_ms").is_some(),
            talent_value("special_bonus_unique_beastmaster_6", "bonus_hp").is_some(),
        ],
        [true, true]
    );
}

#[test]
#[ignore = "pv3 RED: the told reach of Primal Roar leaves out what its talent adds (live: 800; dotaoss: 600)"]
fn primal_roar_told_reach_includes_its_talent() {
    // Live, `GetEffectiveCastRange` of `beastmaster_primal_roar` at rank 3: 600, and 800 with
    // `special_bonus_unique_beastmaster_4`. dotaoss tells 600 for both.
    let (mut s, [beastmaster, _]) = beastmaster(&[(Ab::PRIMAL_ROAR, 3)]);
    assert_eq!(
        s.view(beastmaster).ability(Ab::PRIMAL_ROAR).range(),
        Some(600)
    );
    s.hero(beastmaster)
        .talent("special_bonus_unique_beastmaster_4");
    s.advance(100.ms());
    assert_eq!(
        s.view(beastmaster).ability(Ab::PRIMAL_ROAR).range(),
        Some(800)
    );
}

fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    s.view(hero)
        .as_view()
        .abilities
        .iter()
        .filter(|b| b.visible())
        .filter_map(|b| b.id.key())
        .collect()
}

#[test]
fn summon_thunderhide_is_hidden_on_the_bar_without_scepter() {
    // Live Dota 7029 (`GetAbilityByIndex` + `IsHidden`):
    // without Scepter `beastmaster_summon_thunderhide` has `IsHidden() == true`, so the visible bar is
    // `[wild_axes, summon_razorback, summon_raptor, primal_roar]`.
    // Control: with Scepter, `beastmaster_summon_thunderhide` is visible before `primal_roar`.
    let (mut s, [bm, _]) = beastmaster(&[]);
    assert_eq!(
        bar(&s, bm),
        [
            "beastmaster_wild_axes",
            "beastmaster_summon_razorback",
            "beastmaster_summon_raptor",
            "beastmaster_primal_roar",
        ]
    );
    s.hero(bm).scepter();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, bm),
        [
            "beastmaster_wild_axes",
            "beastmaster_summon_razorback",
            "beastmaster_summon_raptor",
            "beastmaster_summon_thunderhide",
            "beastmaster_primal_roar",
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Beastmaster's told AbilityView.range for Wild Axes and Primal Roar omits Aether Lens +200 (live: 1700/800; dotaoss: 1500/600)"]
fn wild_axes_and_primal_roar_told_reach_includes_aether_lens() {
    // Live Dota 7029 (`GetEffectiveCastRange`): Wild Axes 1500 -> 1700, Primal Roar 600 -> 800
    // with Aether Lens (+200 cast range).
    let (mut s, [bm, _]) = beastmaster(&[(Ab::WILD_AXES, 4), (Ab::PRIMAL_ROAR, 3)]);
    assert_eq!(s.view(bm).ability(Ab::WILD_AXES).range(), Some(1500));
    assert_eq!(s.view(bm).ability(Ab::PRIMAL_ROAR).range(), Some(600));
    s.hero(bm).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(bm).ability(Ab::WILD_AXES).range(), Some(1700));
    assert_eq!(s.view(bm).ability(Ab::PRIMAL_ROAR).range(), Some(800));
}

#[test]
#[ignore = "pv3 RED: Beastmaster's Thunderhide is projected as UnitKind::Summon instead of UnitKind::CreepHero (live: IsConsideredHero=true; dotaoss: Summon)"]
fn thunderhide_is_projected_as_creep_hero() {
    // Live Dota 7029 (`IsConsideredHero() == true`): Thunderhide is a Creep-Hero like Spirit Bear
    // and Warlock Golem, not a generic Summon.
    // Control: Beastmaster's Boar is a generic Summon.
    let (mut s, [bm, _]) = beastmaster(&[(Ab::SUMMON_RAZORBACK, 1)]);
    s.hero(bm).scepter();
    s.advance(100.ms());
    s.hero(bm)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    assert_eq!(s.unit_view(boar).kind, dotaoss_proto::UnitKind::Summon);
    assert_eq!(s.unit_view(hide).kind, dotaoss_proto::UnitKind::CreepHero);
}

#[test]
#[ignore = "pv3 RED: Beastmaster's Thunderhide ability bar omits beastmaster_thunderhide_drum (live: [big_thunder_lizard_slam, beastmaster_thunderhide_drum]; dotaoss: [big_thunder_lizard_slam])"]
fn thunderhide_ability_bar_includes_thunderhide_drum() {
    // Live Dota 7029 (`GetAbilityByIndex` on `npc_dota_beastmaster_thunderhide`):
    // `[big_thunder_lizard_slam, beastmaster_thunderhide_drum]`.
    let (mut s, [bm, _]) = beastmaster(&[]);
    s.hero(bm).scepter();
    s.advance(100.ms());
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    let shown: Vec<&'static str> = s
        .unit_view(hide)
        .abilities
        .iter()
        .filter(|b| b.visible())
        .filter_map(|b| b.id.key())
        .collect();
    assert_eq!(
        shown,
        ["big_thunder_lizard_slam", "beastmaster_thunderhide_drum"]
    );
}
