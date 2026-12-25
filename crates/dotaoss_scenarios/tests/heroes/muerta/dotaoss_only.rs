//! What the client is told about Muerta (Dota 7.42a, build 7029): ability bar, told cast range,
//! and Pierce the Veil modifier rows. `observe()` cannot read `.view()`, so every expected value
//! was read off live Dota 7029 (`GetAbilityByIndex` + `IsHidden`, `GetEffectiveCastRange`,
//! `FindAllModifiers`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId as Hero, ItemId as Item, TalentSlot};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    s.view(hero)
        .as_view()
        .abilities
        .iter()
        .filter(|b| b.visible)
        .filter_map(|b| b.id.key())
        .collect()
}

#[test]
fn spectral_slug_is_hidden_on_the_bar_without_shard() {
    // Live Dota 7029 (`GetAbilityByIndex` + `IsHidden`):
    // without Shard `muerta_spectral_slug` has `IsHidden() == true`; with Shard it appears between
    // `muerta_gunslinger` and `muerta_pierce_the_veil`.
    let (mut s, [muerta, _]) = TestServer::arena([
        Seat::rad(Hero::MUERTA).level(12),
        Seat::dire(Hero::LINA).east(800),
    ])
    .passive()
    .build();
    assert_eq!(
        bar(&s, muerta),
        [
            "muerta_dead_shot",
            "muerta_the_calling",
            "muerta_gunslinger",
            "muerta_pierce_the_veil",
        ]
    );
    s.hero(muerta).shard();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, muerta),
        [
            "muerta_dead_shot",
            "muerta_the_calling",
            "muerta_gunslinger",
            "muerta_spectral_slug",
            "muerta_pierce_the_veil",
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Pierce the Veil while carrying Morbid Mask emits two modifier_muerta_pierce_the_veil_buff rows (live: 1; dotaoss: 2)"]
fn pierce_the_veil_with_morbid_mask_shows_one_modifier_row() {
    // Live Dota 7029 (`FindAllModifiers`): Pierce the Veil with Morbid Mask shows a single
    // `modifier_muerta_pierce_the_veil_buff` row.
    // Control: without Morbid Mask, dotaoss shows 1 row.
    let count_ptv = |with_mask: bool| {
        let mut seat = Seat::rad(Hero::MUERTA)
            .level(18)
            .learn(Ab::PIERCE_THE_VEIL, 3);
        if with_mask {
            seat = seat.item(Item::MORBID_MASK);
        }
        let (mut s, [muerta, _]) = TestServer::arena([seat, Seat::dire(Hero::LINA).east(800)])
            .passive()
            .build();
        s.hero(muerta)
            .cast(Ab::PIERCE_THE_VEIL)
            .until_effect(muerta, Ef::PIERCE_THE_VEIL);
        s.advance(500.ms());
        s.view(muerta)
            .effects
            .iter()
            .filter(|row| row.id == Ef::PIERCE_THE_VEIL)
            .count()
    };
    assert_eq!(count_ptv(false), 1);
    assert_eq!(count_ptv(true), 1);
}

#[test]
fn dead_shot_told_reach_includes_l10r_talent() {
    // Live Dota 7029 (`GetEffectiveCastRange`): `muerta_dead_shot` is 1000 bare and 1300 with
    // `special_bonus_unique_muerta_dead_shot_range` (+300).
    let (mut s, [muerta, _]) = TestServer::arena([
        Seat::rad(Hero::MUERTA).level(12).learn(Ab::DEAD_SHOT, 4),
        Seat::dire(Hero::LINA).east(800),
    ])
    .passive()
    .build();
    assert_eq!(s.view(muerta).ability(Ab::DEAD_SHOT).range, Some(1000));
    s.hero(muerta).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    assert_eq!(s.view(muerta).ability(Ab::DEAD_SHOT).range, Some(1300));
}

#[test]
#[ignore = "pv3 RED: Muerta's told AbilityView.range for The Calling and Spectral Slug omits Aether Lens +200 (live: 800/775; dotaoss: 600/575)"]
fn muerta_abilities_told_reach_includes_aether_lens() {
    // Live Dota 7029 (`GetEffectiveCastRange`): Aether Lens (+200) raises Dead Shot 1000 -> 1200,
    // The Calling 600 -> 800, Spectral Slug 575 -> 775.
    let (mut s, [muerta, _]) = TestServer::arena([
        Seat::rad(Hero::MUERTA)
            .level(12)
            .skills(&[(Ab::DEAD_SHOT, 4), (Ab::THE_CALLING, 4)])
            .shard(),
        Seat::dire(Hero::LINA).east(800),
    ])
    .passive()
    .build();
    assert_eq!(s.view(muerta).ability(Ab::THE_CALLING).range, Some(600));
    assert_eq!(s.view(muerta).ability(Ab::SPECTRAL_SLUG).range, Some(575));
    s.hero(muerta).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(muerta).ability(Ab::THE_CALLING).range, Some(800));
    assert_eq!(s.view(muerta).ability(Ab::SPECTRAL_SLUG).range, Some(775));
}
