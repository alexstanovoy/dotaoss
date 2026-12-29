//! What anybody who sees a unit, or an objective that Dota shows to everybody, is told of it. Read
//! off Dota 7.42a (build 7029).

use dotaoss_core::{DOTA_ID, HEROES, is_hero_innate, map_of};
use dotaoss_proto::{
    AbilityId as Ab, HeroId, ObjectiveReadiness, RuneSet, StatusFlags, UnitKind, UnitView, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, IntoActor, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

/// The unit that `viewer` sees at the very spot where `actor` stands.
fn seen_at(s: &TestServer, viewer: SeatHandle, actor: impl IntoActor) -> UnitView {
    let at = s.actor_view(actor).pos;
    let units = &s.view_of(viewer).units;
    let seen = units.iter().find(|unit| unit.pos == at);
    seen.expect("the viewer sees who stands there").clone()
}

/// The level that an enemy is told of `ability` of the hero he sees.
fn level_told(s: &TestServer, viewer: SeatHandle, of: SeatHandle, ability: Ab) -> Option<u8> {
    let unit = seen_at(s, viewer, of);
    let held = unit.abilities.iter().find(|held| held.id == ability);
    held.expect("the ability is on the bar").level
}

#[test]
fn an_enemy_who_sees_tiny_is_told_how_far_he_has_grown() {
    let told = [1u8, 2, 3].map(|rank| {
        let (s, [tiny, foe]) = TestServer::arena([
            Seat::rad(HeroId::TINY)
                .level(18)
                .skills(&[(Ab::TINY_GROW, rank), (Ab::TINY_AVALANCHE, 2)]),
            Seat::dire(HeroId::AXE).east(500),
        ])
        .passive()
        .build();
        // Control: what does not change his body stays his side's alone.
        assert_eq!(level_told(&s, foe, tiny, Ab::TINY_AVALANCHE), None);
        assert_eq!(level_told(&s, tiny, tiny, Ab::TINY_GROW), Some(rank));
        level_told(&s, foe, tiny, Ab::TINY_GROW)
    });
    assert_eq!(told, [Some(1), Some(2), Some(3)]);
}

#[test]
fn an_enemy_who_sees_the_dragon_is_told_its_rank_and_no_rank_before() {
    let told = [1u8, 2, 3].map(|rank| {
        let (mut s, [knight, foe]) = TestServer::arena([
            Seat::rad(HeroId::DRAGON_KNIGHT)
                .level(18)
                .learn(Ab::ELDER_DRAGON_FORM, rank),
            Seat::dire(HeroId::AXE).east(500),
        ])
        .passive()
        .build();
        let as_knight = level_told(&s, foe, knight, Ab::ELDER_DRAGON_FORM);
        s.hero(knight).cast(Ab::ELDER_DRAGON_FORM).until_cast();
        s.advance(500.ms());
        [
            as_knight,
            level_told(&s, foe, knight, Ab::ELDER_DRAGON_FORM),
        ]
    });
    assert_eq!(told, [[None, Some(1)], [None, Some(2)], [None, Some(3)]]);
}

#[test]
fn an_enemy_who_sees_a_scepter_dragon_is_told_rank_four_of_four() {
    let (mut s, [knight, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(25)
            .learn(Ab::ELDER_DRAGON_FORM, 3),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .with_replay_parity()
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(knight).scepter();
    s.hero(knight).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.advance(500.ms());
    let own = s
        .view(knight)
        .abilities
        .iter()
        .find(|ab| ab.id == Ab::ELDER_DRAGON_FORM)
        .copied()
        .expect("own Elder Dragon Form");
    let enemy = seen_at(&s, foe, knight);
    let told = enemy
        .abilities
        .iter()
        .find(|ab| ab.id == Ab::ELDER_DRAGON_FORM)
        .expect("enemy Elder Dragon Form");
    assert_eq!((own.level, own.max_level), (Some(4), 4));
    assert_eq!(
        (told.level, told.max_level),
        (Some(4), 4),
        "Scepter dragon form rank must not be told as 4/3 to enemies"
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn mischief_looks_like_a_lane_creep_only_beside_one() {
    let looks = |creep: bool| {
        let (mut s, [monkey, foe]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING).level(10),
            Seat::dire(HeroId::AXE).east(900),
        ])
        .passive()
        .build();
        if creep {
            s.create_creeps(monkey, false, arena_offset(60, 60));
            s.advance(100.ms());
        }
        s.hero(monkey).cast(Ab::MISCHIEF).until_cast();
        s.advance(1.s());
        let at = s.view(monkey).pos;
        let view = s.view_of(foe);
        if let Some(seen) = view.units.iter().find(|unit| unit.pos == at) {
            // Control: the disguise is on, and names no hero.
            assert_eq!(seen.hero, None);
            seen.kind == UnitKind::CreepMelee
        } else {
            // In the open, Monkey King is omitted from enemy units and shown as a tree.
            assert!(
                view.units
                    .iter()
                    .all(|u| u.hero != Some(HeroId::MONKEY_KING)),
                "disguised Monkey King must not appear as a hero in enemy units"
            );
            assert!(
                view.planted_trees
                    .iter()
                    .any(|t| t.pos == at && t.kind == dotaoss_proto::TreeKind::Ordinary),
                "open-ground Mischief must emit an ordinary planted tree at Monkey King's spot"
            );
            false
        }
    };
    assert_eq!([looks(true), looks(false)], [true, false]);
}

#[test]
fn mischief_open_ground_disguise_emits_a_planted_tree_and_clears_on_untransform() {
    let (mut s, [monkey, foe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING).level(10),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .with_replay_parity()
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(monkey).cast(Ab::MISCHIEF).until_cast();
    s.advance(1.s());
    let at = s.view(monkey).pos;
    let disguised_view = s.view_of(foe);
    assert!(
        disguised_view
            .units
            .iter()
            .all(|u| u.pos != at && u.hero != Some(HeroId::MONKEY_KING)),
        "open-ground Mischief must omit Monkey King from enemy units"
    );
    assert_eq!(
        disguised_view.planted_trees,
        vec![dotaoss_proto::PlantedTreeView {
            id: 0,
            pos: at,
            kind: dotaoss_proto::TreeKind::Ordinary,
        }],
        "open-ground Mischief must appear as an ordinary planted tree"
    );

    // Leaving Mischief restores the hero unit and removes the disguise tree.
    let slot = s.view(monkey).ability_slot(Ab::UNTRANSFORM);
    s.hero(monkey).order(dotaoss_proto::Order::Cast {
        slot,
        target: dotaoss_proto::Target::None,
    });
    s.advance(500.ms());
    let revealed = s.view_of(foe);
    assert!(
        revealed
            .units
            .iter()
            .any(|u| u.hero == Some(HeroId::MONKEY_KING) && u.pos == at),
        "leaving Mischief must restore Monkey King to enemy units"
    );
    assert!(
        revealed.planted_trees.is_empty(),
        "leaving Mischief must remove the disguise tree"
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
#[ignore = "pv3 RED: a Proximity Mine is told with a lifetime of two years (live: its one modifier has no duration; dotaoss: 2147483647 ticks left)"]
fn a_proximity_mine_is_told_without_an_end() {
    let (mut s, [techies, _]) = TestServer::arena([
        Seat::rad(HeroId::TECHIES)
            .level(18)
            .at(ARENA_WEST)
            .learn(Ab::PROXIMITY_MINES, 1),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .passive()
    .build();
    s.hero(techies)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(300))
        .until_cast();
    let mine = s.wait_summons(techies, Ab::PROXIMITY_MINES, 1)[0];
    s.advance(1.5.s());
    let clocks: Vec<_> = s
        .unit_view(mine)
        .effects
        .iter()
        .filter_map(|effect| effect.time.map(|t| t.left))
        .collect();
    assert_eq!(clocks, []);
}

#[test]
#[ignore = "pv3 RED: Invoker is the one hero none of whose abilities is told as his innate (the script of build 7029 marks invoker_invoke Innate; dotaoss: innate false)"]
fn every_hero_has_an_innate() {
    let without: Vec<_> = HEROES
        .iter()
        .filter(|hero| {
            let on_the_bar = hero
                .abilities
                .iter()
                .any(|&ability| is_hero_innate(ability));
            !on_the_bar && hero.innate.is_none()
        })
        .map(|hero| hero.id)
        .collect();
    assert_eq!(without, []);
}

#[test]
fn every_side_is_told_that_the_watchers_wake_at_the_horn() {
    let (mut s, [axe, _]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .rule(|r| r.runes = RuneSet::NONE)
        .seats([Seat::rad(HeroId::AXE), Seat::dire(HeroId::LINA)])
        .build();
    let state = |s: &TestServer, at: Vec2| {
        let units = &s.view_of(axe).units;
        let watcher = units
            .iter()
            .find(|unit| unit.kind == UnitKind::Watcher && unit.pos == at);
        watcher
            .expect("a Watcher is always in the view")
            .objective_ready
    };
    let watchers = map_of(DOTA_ID).watchers;
    s.start_game();
    s.advance(1.s());
    let woken = Some(ObjectiveReadiness {
        radiant: true,
        dire: true,
    });
    let told: Vec<_> = watchers.iter().map(|&at| state(&s, at)).collect();
    // Control: standing by one, a hero is told that it is ready.
    s.hero(axe).at(watchers[0] + Vec2::from_ints(150, 0));
    s.advance(200.ms());
    assert_eq!(state(&s, watchers[0]), woken);
    assert_eq!(told, vec![woken; watchers.len()]);
}

/// Where the towers, the barracks and the Ancients stand on the map of Dota 7.42a, from the middle
/// of the map, and the yaw of each in degrees. Read off a live server of build 7029.
const BUILDINGS: [(i32, i32, f64); 36] = [
    (4860, -6379, 30.0),
    (-1234, -1232, 45.0),
    (-6336, 1856, 90.0),
    (-360, -6256, 0.0),
    (-3008, -2744, 45.0),
    (-6501, -872, 90.0),
    (-3952, -6112, 0.0),
    (-4640, -4144, 45.0),
    (-6592, -3408, 90.0),
    (-5392, -5192, 45.0),
    (-5712, -4864, 45.0),
    // `dota_badguys_tower1_bot` (`[2699:27962:4]`) has authored `angles = [0, 90, 0]` in
    // `dota.vpk`, matching `tower2_bot` and `tower3_bot`; live replays and `unit_facing.tsv`
    // confirm towers never turn and this tower stays at `90.0` all match.
    (6269, -2240, 90.0),
    (832, 848, 45.0),
    (-5275, 6036, 30.0),
    (6400, 384, 90.0),
    (2704, 2272, 45.0),
    (-128, 6016, 0.0),
    (6336, 3032, 90.0),
    (4272, 3759, 45.0),
    (3552, 5776, 0.0),
    (5280, 4432, 42.0),
    (4944, 4776, 43.0),
    (-4280, -6360, 90.0),
    (-4672, -4552, 135.0),
    (-6336, -3758, 180.0),
    (-4279, -5853, 270.0),
    (-5060, -4199, 315.0),
    (-6844, -3759, 0.0),
    (6592, 3392, 0.0),
    (4702, 3824, 315.0),
    (3898, 5496, 270.0),
    (6064, 3376, 180.0),
    (4336, 4183, 135.0),
    (3894, 6025, 90.0),
    (-5920, -5352, 345.0),
    (5528, 5000, 45.0),
];

/// From the lower left corner of the map to its middle, along both axes.
const MIDDLE: i32 = 9216;

#[test]
fn every_building_faces_the_way_it_stands_on_the_map() {
    let (s, [viewer, _]) = TestServer::builder()
        .no_creeps()
        .seats([Seat::rad(HeroId::AXE), Seat::dire(HeroId::LINA)])
        .build();
    let astray: Vec<_> = BUILDINGS
        .into_iter()
        .filter_map(|(x, y, yaw)| {
            let place = Vec2::from_ints(x + MIDDLE, y + MIDDLE);
            let units = &s.view_of(viewer).units;
            let building = units
                .iter()
                .filter(|unit| {
                    matches!(
                        unit.kind,
                        UnitKind::Tower | UnitKind::Barracks | UnitKind::Ancient
                    )
                })
                .min_by_key(|unit| (unit.pos - place).length_squared())
                .expect("the map has buildings");
            // Control: it is this very building.
            assert!(
                (building.pos - place).length_squared() < Vec2::from_ints(64, 0).length_squared()
            );
            let faces = f64::from(building.facing.brads()) * 360.0 / 65_536.0;
            let off = (faces - yaw).rem_euclid(360.0);
            (off.min(360.0 - off) > 0.5).then_some((x, y, faces, yaw))
        })
        .collect();
    assert!(
        astray.is_empty(),
        "{} face another way: {astray:?}",
        astray.len()
    );
}

/// What a foe 250 away goes through in the seven seconds after `hero` turns `ability` on it.
struct Ordeal {
    /// Moves slower than before, or has lost health at five moments a tenth of a second apart.
    slower: bool,
    hurting: bool,
    /// The bits of [`StatusFlags`] told of it meanwhile.
    told: u32,
}

fn ordeal(hero: HeroId, ability: Ab) -> Ordeal {
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(hero).level(25).max_abilities(),
        Seat::dire(HeroId::AXE).level(25).east(250),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let speed = s.view(foe).move_speed;
    let mut hp = s.view(foe).hp;
    let cast = s.hero(caster).try_cast_on(ability, foe).is_accepted()
        || s.hero(caster)
            .try_cast_on(ability, arena_east(250))
            .is_accepted()
        || s.hero(caster).try_cast(ability).is_accepted();
    assert!(cast, "{ability:?} is cast");
    let (mut slower, mut losses, mut told) = (false, 0, 0);
    for _ in 0..70 {
        s.advance(100.ms());
        let view = s.view(foe);
        slower |= view.move_speed < speed;
        losses += usize::from(view.hp < hp);
        told |= view.statuses.bits;
        hp = view.hp;
    }
    Ordeal {
        slower,
        hurting: losses >= 5,
        told,
    }
}

#[test]
#[ignore = "pv3 RED: a unit that Burning Spears, Flux, Magnetize or Shackles hurt is not told to lose health over time (each deals its damage in ticks in the scripts of build 7029; dotaoss sets the flag for some kinds of modifier alone)"]
fn whoever_a_debuff_hurts_over_time_is_told_to_lose_health() {
    let untold: Vec<_> = [
        (HeroId::HUSKAR, Ab::BURNING_SPEAR),
        (HeroId::ARC_WARDEN, Ab::FLUX),
        (HeroId::EARTH_SPIRIT, Ab::MAGNETIZE),
        (HeroId::SHADOW_SHAMAN, Ab::SHACKLES),
        // Control: this one is told.
        (HeroId::VIPER, Ab::VIPER_STRIKE),
    ]
    .into_iter()
    .filter(|&(hero, ability)| {
        let ordeal = ordeal(hero, ability);
        assert!(ordeal.hurting, "{ability:?} hurts");
        ordeal.told & StatusFlags::DOT == 0
    })
    .map(|(_, ability)| ability)
    .collect();
    assert_eq!(untold, []);
}

#[test]
#[ignore = "pv3 RED: a unit that Saltwater Shiv or Corrosive Weaponry slows is not told to be slowed (both take movement speed in the scripts of build 7029; dotaoss lowers its speed and leaves the flag out)"]
fn whoever_a_debuff_slows_is_told_to_be_slowed() {
    let untold: Vec<_> = [
        (HeroId::SLARK, Ab::SALTWATER_SHIV),
        (HeroId::ALCHEMIST, Ab::ACID_SPRAY),
        // Control: this one is told.
        (HeroId::VENOMANCER, Ab::VENOMOUS_GALE),
    ]
    .into_iter()
    .filter(|&(hero, ability)| {
        let ordeal = ordeal(hero, ability);
        assert!(ordeal.slower, "{ability:?} slows");
        ordeal.told & StatusFlags::SLOWED == 0
    })
    .map(|(_, ability)| ability)
    .collect();
    assert_eq!(untold, []);
}

#[test]
fn morphling_morph_projects_target_hero_template_for_model_swap() {
    use dotaoss_proto::UnitTemplateId;

    let (mut s, [morph, axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(18).learn(Ab::MORPH, 3),
        Seat::dire(HeroId::AXE).east(400).level(18),
    ])
    .passive()
    .build();

    let morph_tpl = UnitTemplateId::of_key("npc_dota_hero_morphling");
    let axe_tpl = UnitTemplateId::of_key("npc_dota_hero_axe");
    assert_eq!(s.view(morph).template, morph_tpl);

    s.hero(morph).cast_on(Ab::MORPH, axe).until_cast();
    s.advance(300.ms());
    assert_eq!(
        s.view(morph).template,
        axe_tpl,
        "Morphed Morphling must project target hero template npc_dota_hero_axe for client model swap"
    );
    assert_eq!(
        seen_at(&s, axe, morph).template,
        axe_tpl,
        "Enemy viewer must also see morphed Morphling's copied hero template"
    );

    // Toggling back restores Morphling's own template.
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.advance(200.ms());
    assert_eq!(s.view(morph).template, morph_tpl);
}

/// Live Dota 7.42a (`build 7029`): hero summons project valid `UnitView.template` IDs matching
/// their Dota unit keys so clients can resolve models, portraits, and animations.
#[test]
fn summoned_units_project_valid_dota_unit_templates() {
    use dotaoss_proto::{ItemId, UnitTemplateId};

    let check = |s: &TestServer, unit: dotaoss_testkit::UnitHandle, key: &str| {
        assert_eq!(
            s.unit_view(unit).template,
            UnitTemplateId::of_key(key),
            "expected template {key}, got {:?}",
            s.unit_view(unit).template.and_then(|t| t.key())
        );
    };

    // 1. Nature's Prophet Treant.
    {
        let (mut s, [np, _]) = TestServer::arena([
            Seat::rad(HeroId::FURION)
                .level(7)
                .learn(Ab::FORCE_OF_NATURE, 4),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        s.plant_tree(np, arena_east(200));
        s.hero(np)
            .cast_on(Ab::FORCE_OF_NATURE, arena_east(200))
            .until_cast();
        let treant = s.wait_summons(np, Ab::FORCE_OF_NATURE, 1)[0];
        check(&s, treant, "npc_dota_furion_treant");
    }

    // 2. Undying Tombstone + Zombie, Wraith King Skeleton, Clinkz Skeleton Archer.
    {
        let (mut s, [undying, _]) = TestServer::arena([
            Seat::rad(HeroId::UNDYING).level(7).learn(Ab::TOMBSTONE, 4),
            Seat::dire(HeroId::AXE).east(300),
        ])
        .passive()
        .build();
        s.hero(undying)
            .cast_on(Ab::TOMBSTONE, arena_east(150))
            .until_cast();
        s.advance(1.5.s());
        let tomb = s.summoned_by_template(undying, "npc_dota_unit_tombstone4", 0);
        let zombie = s.summoned_by_template(undying, "npc_dota_unit_undying_zombie", 0);
        check(&s, tomb, "npc_dota_unit_tombstone4");
        check(&s, zombie, "npc_dota_unit_undying_zombie");
    }
    {
        let (mut s, [wk, _foe, victim]) = TestServer::arena([
            Seat::rad(HeroId::WRAITH_KING)
                .level(25)
                .learn(Ab::BONE_GUARD, 4)
                .item(ItemId::DAGON_5),
            Seat::dire(HeroId::AXE).east(600),
            Seat::dire(HeroId::CRYSTAL_MAIDEN).offset(0, 140).level(1),
        ])
        .passive()
        .build();
        s.hero(wk).use_item_on(ItemId::DAGON_5, victim).until_cast();
        s.advance(200.ms());
        s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
        let skel = s.wait_summons(wk, Ab::BONE_GUARD, 1)[0];
        check(&s, skel, "npc_dota_wraith_king_skeleton_warrior");
    }
    {
        let (mut s, [clinkz, foe]) = TestServer::arena([
            Seat::rad(HeroId::CLINKZ)
                .level(18)
                .learn(Ab::SKELETON_WALK, 3),
            Seat::dire(HeroId::AXE).east(400),
        ])
        .passive()
        .build();
        s.hero(clinkz).cast(Ab::SKELETON_WALK).until_cast();
        s.advance(800.ms());
        s.hero(clinkz).attack(foe).until_hit_on(foe);
        s.hero(clinkz).stop();
        let archer = s.wait_summons(clinkz, Ab::SKELETON_WALK, 1)[0];
        check(&s, archer, "npc_dota_clinkz_skeleton_archer");
    }

    // 3. Venomancer Plague Ward, Grimstroke Phantom, Lich Ice Spire, Warlock Golem & Imp.
    {
        let (mut s, [veno, _]) = TestServer::arena([
            Seat::rad(HeroId::VENOMANCER)
                .level(7)
                .learn(Ab::PLAGUE_WARD, 4),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        s.hero(veno)
            .cast_on(Ab::PLAGUE_WARD, arena_east(150))
            .until_cast();
        let ward = s.summoned(veno, Ab::PLAGUE_WARD, "npc_dota_venomancer_plague_ward", 0);
        check(&s, ward, "npc_dota_venomancer_plague_ward");
    }
    {
        let (mut s, [lich, _]) = TestServer::arena([
            Seat::rad(HeroId::LICH).level(7).shard(),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        s.hero(lich)
            .cast_on(Ab::ICE_SPIRE, arena_east(250))
            .until_cast();
        let spire = s.summoned(lich, Ab::ICE_SPIRE, "npc_dota_lich_ice_spire", 0);
        check(&s, spire, "npc_dota_lich_ice_spire");
    }
    {
        let (mut s, [wl, _]) = TestServer::arena([
            Seat::rad(HeroId::WARLOCK)
                .level(18)
                .skills(&[(Ab::CHAOTIC_OFFERING, 3), (Ab::UPHEAVAL, 4)])
                .shard(),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        s.hero(wl)
            .cast_on(Ab::CHAOTIC_OFFERING, arena_east(200))
            .until_cast();
        let golem = s.summoned(wl, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
        check(&s, golem, "npc_dota_warlock_golem");
    }
}
