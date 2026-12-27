//! What the client is told about Muerta (Dota 7.42a, build 7029): ability bar, told cast range,
//! and Pierce the Veil modifier rows. `observe()` cannot read `.view()`, so every expected value
//! was read off live Dota 7029 (`GetAbilityByIndex` + `IsHidden`, `GetEffectiveCastRange`,
//! `FindAllModifiers`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId as Hero, ItemId as Item, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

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
    assert_eq!(s.view(muerta).ability(Ab::DEAD_SHOT).range(), Some(1000));
    s.hero(muerta).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    assert_eq!(s.view(muerta).ability(Ab::DEAD_SHOT).range(), Some(1300));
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
    assert_eq!(s.view(muerta).ability(Ab::THE_CALLING).range(), Some(600));
    assert_eq!(s.view(muerta).ability(Ab::SPECTRAL_SLUG).range(), Some(575));
    s.hero(muerta).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(muerta).ability(Ab::THE_CALLING).range(), Some(800));
    assert_eq!(s.view(muerta).ability(Ab::SPECTRAL_SLUG).range(), Some(775));
}

#[test]
#[ignore = "pv3 RED: Dead Shot rejects Target::Vector aimed off a standing tree (live 7029 vector-targets any ricochet direction from a tree; dotaoss only handles Target::Pos straight away from Muerta)"]
fn muerta_dead_shot_vector_target_on_tree_ricochets_along_chosen_direction() {
    use dotaoss_testkit::{arena_east, arena_offset};

    // Tree sits 300u east of Muerta; target sits 250u north of the tree (90 degrees off the
    // Muerta -> tree line, so a straight-ahead ricochet misses completely).
    let tree_spot = arena_east(300);
    let side_spot = arena_offset(300, 250);
    let (mut s, [muerta, primary, side_foe]) = TestServer::arena([
        Seat::rad(Hero::MUERTA).level(12).learn(Ab::DEAD_SHOT, 4),
        Seat::dire(Hero::LINA)
            .at(tree_spot)
            .level(1)
            .items([Item::HEART; 2]),
        Seat::dire(Hero::LINA)
            .at(side_spot)
            .level(1)
            .items([Item::HEART; 2]),
    ])
    .passive()
    .build();

    // Positive control: unit-targeted vector cast (`Target::VectorUnit`) ricochets north onto
    // `side_foe` and fears her.
    let m_unit = s.checkpoint();
    s.hero(muerta)
        .cast_vector(Ab::DEAD_SHOT, primary, side_spot)
        .until_cast();
    s.advance(1.s());
    assert!(
        s.events_for(muerta).since(m_unit).damaged(side_foe).total() > 200,
        "control: unit vector ricochet hits perpendicular foe"
    );
    assert!(s.view(side_foe).has_effect(Ef::DEAD_SHOT_FEAR));

    // Move `primary` far away, plant a standing tree at `tree_spot`, refresh, and vector-cast
    // `Target::Vector { start: tree_spot, end: side_spot }` off the tree!
    s.hero(primary).at(arena_east(2500));
    s.hero(side_foe).refresh_hero(true, true).dispel(true, true);
    s.hero(muerta).refresh_hero(true, true);
    s.plant_tree(muerta, tree_spot);
    s.advance(100.ms());

    let m_tree = s.checkpoint();
    s.hero(muerta)
        .try_cast_on(
            Ab::DEAD_SHOT,
            dotaoss_proto::Target::Vector {
                start: tree_spot,
                end: side_spot,
            },
        )
        .allow_rejected();
    s.advance(1.2.s());
    assert!(
        s.events_for(muerta).since(m_tree).damaged(side_foe).total() > 200,
        "vector-targeted Dead Shot off a standing tree must ricochet north onto side_foe"
    );
    assert!(s.view(side_foe).has_effect(Ef::DEAD_SHOT_FEAR));
}
