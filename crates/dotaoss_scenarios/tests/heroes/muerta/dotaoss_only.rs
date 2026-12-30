//! What the client is told about Muerta (Dota 7.42a, build 7029): ability bar, told cast range,
//! and Pierce the Veil modifier rows. `observe()` cannot read `.view()`, so every expected value
//! was read off live Dota 7029 (`GetAbilityByIndex` + `IsHidden`, `GetEffectiveCastRange`,
//! `FindAllModifiers`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId as Hero, ItemId as Item, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    s.view(hero)
        .visible_abilities()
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

#[test]
fn muerta_dead_shot_tree_projectile_visible_to_caster_and_seeing_enemy() {
    use dotaoss_proto::Inflictor;
    use dotaoss_testkit::arena_offset;

    // Regression (`R3-484` / P2-7): in-flight tree-targeted Dead Shot projectiles must appear in
    // `WorldView.projectiles` for Muerta and any seeing enemy (matching unit-targeted Dead Shot
    // visibility), stay hidden from a fogged enemy, and preserve replay parity.
    let tree_spot = arena_offset(-340, 355);
    let (mut s, [muerta, foe]) = TestServer::arena([
        Seat::rad(Hero::MUERTA).level(12).learn(Ab::DEAD_SHOT, 4),
        Seat::dire(Hero::LINA).at(arena_offset(-200, 200)).level(1),
    ])
    .passive()
    .with_replay_parity()
    .build();

    s.plant_tree(muerta, tree_spot);
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(muerta)
        .cast_on(Ab::DEAD_SHOT, tree_spot)
        .until_cast();

    let mut caster_saw = 0u32;
    let mut enemy_saw = 0u32;
    for _ in 0..10 {
        s.advance(33.ms());
        if s.view_of(muerta)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::DEAD_SHOT)))
        {
            caster_saw += 1;
        }
        if s.view_of(foe)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::DEAD_SHOT)))
        {
            enemy_saw += 1;
        }
    }
    assert!(
        caster_saw >= 3,
        "Muerta must see her in-flight tree-targeted Dead Shot projectile, saw {caster_saw} frames"
    );
    assert!(
        enemy_saw >= 3,
        "seeing enemy must see in-flight tree-targeted Dead Shot projectile, saw {enemy_saw} frames"
    );
    s.assert_all_replay_parity_since(mark);

    // Fog check: Dire hero far away in fog must NOT see the tree-targeted Dead Shot projectile.
    let (mut sf, [muerta_f, fog_foe]) = TestServer::arena([
        Seat::rad(Hero::MUERTA).level(12).learn(Ab::DEAD_SHOT, 4),
        Seat::dire(Hero::LINA).east(4500).level(1),
    ])
    .with_fog()
    .passive()
    .with_replay_parity()
    .build();
    sf.plant_tree(muerta_f, tree_spot);
    sf.advance(100.ms());
    let mark_f = sf.checkpoint();
    sf.hero(muerta_f)
        .cast_on(Ab::DEAD_SHOT, tree_spot)
        .until_cast();
    let mut fog_caster_saw = 0u32;
    for _ in 0..10 {
        sf.advance(33.ms());
        if sf
            .view_of(muerta_f)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::DEAD_SHOT)))
        {
            fog_caster_saw += 1;
        }
        assert!(
            !sf.view_of(fog_foe)
                .projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::DEAD_SHOT))),
            "fogged enemy must not see tree-targeted Dead Shot projectile"
        );
    }
    assert!(fog_caster_saw >= 3);
    sf.assert_all_replay_parity_since(mark_f);
}

#[test]
fn muerta_dead_shot_fear_navigates_around_blocking_trees() {
    use dotaoss_testkit::{arena_east, arena_offset};

    // Regression (`SX-003` / P2-6): Dead Shot fear must pathfind around a blocking row of trees
    // behind the victim rather than stalling permanently against the first tree (`Goal::Straight`).
    let (mut s, [muerta, pri, victim]) = TestServer::arena([
        Seat::rad(Hero::MUERTA).level(12).learn(Ab::DEAD_SHOT, 4),
        Seat::dire(Hero::LINA)
            .at(arena_east(250))
            .level(1)
            .items([Item::HEART; 2]),
        Seat::dire(Hero::LINA)
            .at(arena_east(420))
            .level(1)
            .items([Item::HEART; 2]),
    ])
    .passive()
    .build();

    // Plant a row of trees right behind `victim` (blocking the straight-east ray).
    for dy in [-120, 0, 120] {
        s.plant_tree(muerta, arena_offset(510, dy));
    }
    s.advance(100.ms());
    let start = s.view(victim).pos;

    s.hero(muerta).cast_on(Ab::DEAD_SHOT, pri).until_cast();
    s.advance(1.6.s());

    let end = s.view(victim).pos;
    let moved = dotaoss_core::isqrt64(start.distance_squared(end))
        / i64::from(dotaoss_proto::Fixed::ONE.raw);
    assert!(
        moved >= 180,
        "feared victim must pathfind around blocking trees instead of stalling on them (moved={moved}u, start={start:?}, end={end:?})"
    );
}
