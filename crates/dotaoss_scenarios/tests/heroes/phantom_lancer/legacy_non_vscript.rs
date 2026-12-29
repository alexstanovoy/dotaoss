//! Genuinely non-VScript-replayable legacy scenarios for Phantom Lancer
//! (`collision`/`bound`, `planted_trees`/`effect_remaining`/`reset_hero`, `.immortal_heroes()`,
//! `ability_on()`, and `observe_until`/`action_phase` illusion checks).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use std::cell::Cell;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset};

use dotaoss_scenarios::helpers::{arena, fx};

fn pl() -> Seat {
    Seat::rad(HeroId::PHANTOM_LANCER)
}

#[test]
fn phantom_lancer_l1_small_hull() {
    let (s, [pl, _]) = TestServer::arena_duel(HeroId::PHANTOM_LANCER, HeroId::PUDGE);
    let st = s.view(pl);
    assert_eq!(
        (st.attack_range, st.collision, st.bound),
        (fx(225), fx(18), fx(8))
    );
}

#[test]
fn doppelganger_extends_ungathered_illusion_clears_trees_and_reset_hero() {
    let (mut s, [pl, foe]) = arena([
        pl().level(25)
            .skills(&[(Ab::SPIRIT_LANCE, 4), (Ab::DOPPELGANGER, 4)]),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(350)
            .level(10)
            .no_auto_attack(),
    ]);

    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit();
    let far_ill = s.illusions_of(pl)[0];
    s.unit(far_ill).at(arena_east(1800));
    let settled_far = s.unit_view(far_ill).pos;

    let dest = arena_offset(0, 200);
    s.plant_tree(pl, dest);

    let ill_life0 = s.unit_view(far_ill).effect_remaining(Ef::ILLUSION).unwrap();
    s.hero(pl).cast_on(Ab::DOPPELGANGER, dest).until_cast();
    s.expect_no_effect(far_ill, Ef::DOPPELGANGER_PHASE);
    assert!(s.unit_view(far_ill).effect_remaining(Ef::ILLUSION).unwrap() > ill_life0 + 1.5.s());

    s.wait_status_end(pl, StatusFlags::OUT_OF_GAME);
    assert!(s.view_of(pl).planted_trees.iter().all(|t| t.pos != dest));
    assert!(
        s.unit_view(far_ill).dist_to(settled_far) < 100.0
            && s.unit_view(far_ill).dist_to(dest) > 1000.0
    );
    assert_eq!(s.illusions_of(pl).len(), 3);

    let doppel_ills = s.find_units(pl, |u| {
        u.is_illusion && u.hero == Some(HeroId::PHANTOM_LANCER) && u.id != far_ill.id()
    });
    assert_eq!(doppel_ills.len(), 2);
    let mut taken: Vec<i32> = doppel_ills
        .iter()
        .map(|&ill| {
            let hp0 = s.unit_view(ill).hp;
            s.hero(foe)
                .damage_on(ill, 100, dotaoss_proto::DamageKind::Pure);
            hp0 - s.try_unit_view(ill).map_or(0, |u| u.hp)
        })
        .collect();
    taken.sort();
    assert_eq!(taken, vec![100, 600]);

    s.hero(pl).reset_hero();
    assert!(s.illusions_of(pl).is_empty());
}

#[test]
fn juxtapose_procs_respect_illusion_cap() {
    let (mut s, [pl, foe]) = TestServer::arena([
        pl().level(18)
            .learn(Ab::JUXTAPOSE, 1)
            .items(["item_moon_shard"; 2]),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .level(25)
            .no_auto_attack(),
    ])
    .immortal_heroes(true)
    .build();
    let mut saw_illusion = false;
    for _ in 0..20 {
        s.hero(pl).attack(foe).until_hit();
        let count = s.illusions_of(pl).len();
        assert!(count <= 6, "Juxtapose L1 cap (6) exceeded: {count}");
        saw_illusion |= count > 0;
    }
    assert!(saw_illusion, "Juxtapose must proc illusions on attacks");
}

#[test]
fn phantom_lancer_phantom_rush_view_on_flag_matches_enabled_state() {
    let (mut s, [pl, _]) = arena([
        pl().learn(Ab::PHANTOM_RUSH, 1),
        Seat::dire(HeroId::AXE).east(300),
    ]);
    let initial = s.view(pl).ability_on(Ab::PHANTOM_RUSH);
    s.hero(pl).cast(Ab::PHANTOM_RUSH).until_cast();
    assert_eq!(
        (initial, s.view(pl).ability_on(Ab::PHANTOM_RUSH)),
        (true, false)
    );
}

#[test]
fn phantom_lancer_scepter_phantom_rush_illusions_do_not_spawn_juxtapose() {
    let (mut s, [pl, axe]) = arena([
        pl().scepter()
            .skills(&[(Ab::PHANTOM_RUSH, 4), (Ab::JUXTAPOSE, 1)])
            .item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(1050),
    ]);
    let ills = s.spawn_manta_illusions(pl);
    s.hero(axe).stun_self(4.s());
    s.hero(pl).at(arena_east(-400));
    let (ill, init_ills) = (ills[0], ills.len());
    let max_ills = Cell::new(init_ills);
    let _ = s.unit(ill).attack(axe);
    let rushed = s.observe_until(
        "illusion rushes to Axe without spawning Juxtapose",
        |s| {
            max_ills.set(max_ills.get().max(s.illusions_of(pl).len()));
            s.try_unit_view(ill)
                .is_some_and(|u| u.has_effect(Ef::PHANTOM_RUSH_BOOST))
        },
        |s| {
            s.try_unit_view(ill).is_none_or(|u| {
                u.action
                    .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::AttackWindup)
            })
        },
    );
    assert!(rushed && max_ills.get() == init_ills);
    let image = s.unit_view(ill);
    let target = s.view(axe);
    assert!(
        image
            .pos
            .within(target.pos, image.attack_range + image.bound + target.bound)
    );
    let _ = ARENA_WEST;
}

#[test]
fn juxtapose_l20l_reduces_decoy_damage_taken_from_600_to_530_pct() {
    // Non-VScript-replayable due to live Dota 7029's off-map `modifier_phantom_lancer_juxtapose_cache` pool.
    let (mut s, [pl, foe]) = arena([
        pl().level(20)
            .learn(Ab::JUXTAPOSE, 1)
            .shard()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(15)
            .no_auto_attack(),
    ]);
    s.hero(pl).cast(Ab::JUXTAPOSE).until_cast();
    let d0 = s.illusions_of(pl)[0];
    let hp0 = s.unit_view(d0).hp;
    s.hero(foe)
        .damage_on(d0, 100, dotaoss_proto::DamageKind::Pure);
    assert_eq!(hp0 - s.unit_view(d0).hp, 600);

    s.advance(8.5.s());
    s.hero(pl)
        .talent(dotaoss_proto::TalentSlot::of::<4>())
        .refresh_hero(true, true)
        .cast(Ab::JUXTAPOSE)
        .until_cast();
    let d1 = s.illusions_of(pl)[0];
    let hp1 = s.unit_view(d1).hp;
    s.hero(foe)
        .damage_on(d1, 100, dotaoss_proto::DamageKind::Pure);
    assert_eq!(hp1 - s.unit_view(d1).hp, 530);
}

#[test]
fn juxtapose_does_not_proc_when_attacking_enemy_tower() {
    let (mut s, [pl, foe]) = TestServer::arena([
        pl().level(18).learn(Ab::JUXTAPOSE, 3).items([
            "item_moon_shard",
            "item_moon_shard",
            "item_moon_shard",
        ]),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(18)
            .items([ItemId::HEART, ItemId::HEART])
            .passive(),
    ])
    .build();
    // Control: attacking an enemy hero procs Juxtapose illusions.
    s.hero(pl).attack(foe);
    s.wait_until(4.s(), "Juxtapose procs on hero", |s| {
        !s.illusions_of(pl).is_empty()
    });
    s.hero(pl).hold();
    for ill in s.illusions_of(pl) {
        s.hero(pl).destroy(ill);
    }
    s.advance(100.ms());
    assert!(s.illusions_of(pl).is_empty());

    // Attack a Dire tower for 12+ landed hits -> live Dota 7029 spawns 0 Juxtapose illusions.
    let tower = s.nearest_tower(pl, dotaoss_proto::Team::Dire, ARENA_WEST);
    let t_pos = s.unit_view(tower).pos;
    s.hero(pl)
        .control(tower, dotaoss_proto::ControlKind::Disarm, 20.s());
    s.hero(pl)
        .at(t_pos - dotaoss_proto::Vec2::from_ints(180, 0))
        .hold();
    let mark = s.checkpoint();
    s.hero(pl).attack(tower);
    s.wait_until(10.s(), "PL lands 12 attacks on Dire tower", |s| {
        s.events_for(pl)
            .since(mark)
            .damaged_unit(tower.id())
            .by_attack()
            .count()
            >= 12
    });
    assert_eq!(
        s.illusions_of(pl).len(),
        0,
        "Juxtapose must not proc on tower attacks"
    );
}
