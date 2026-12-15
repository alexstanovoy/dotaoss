//! Phantom Lancer (`npc_dota_hero_phantom_lancer`) black-box causal E2E tests.

use std::cell::Cell;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::{arena, fx};

fn pl() -> Seat {
    Seat::rad(HeroId::PHANTOM_LANCER)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

fn lance_duel(foe: Seat) -> (TestServer, SeatHandle, SeatHandle) {
    let (s, [pl, foe]) = arena([pl().level(7).learn(Ab::SPIRIT_LANCE, 4), foe]);
    (s, pl, foe)
}

#[test]
fn phantom_lancer_l1_stats_and_small_hull() {
    let (s, [pl, _]) = TestServer::arena_duel(HeroId::PHANTOM_LANCER, HeroId::PUDGE);
    let st = s.view(pl);
    assert_eq!(
        (
            st.attack_damage_min,
            st.attack_damage_max,
            st.move_speed,
            st.attack_range,
            st.collision,
            st.bound,
        ),
        (52, 62, fx(285), fx(225), fx(18), fx(8))
    );
}

#[test]
fn illusory_armaments_snapshots_attack_damage_for_three_or_five_seconds() {
    for (talent, dur) in [(false, 3.0), (true, 5.0)] {
        let mut spec = pl()
            .level(if talent { 25 } else { 3 })
            .learn(Ab::SPIRIT_LANCE, 4)
            .item(ItemId::RAPIER);
        if talent {
            spec = spec.talent("special_bonus_unique_phantom_lancer_illusory_armaments_duration");
        }
        let (mut s, [pl, foe]) = arena([spec, pudge(450).level(15).no_auto_attack()]);
        s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit();
        let ill = s.require_unit(pl, |u| {
            u.is_illusion && u.hero == Some(HeroId::PHANTOM_LANCER)
        });
        let boosted_dmg = s.unit_view(ill).attack_damage;
        // On the 30 Hz tick grid the duration is exact.
        assert_eq!(
            s.unit_view(ill)
                .effect_duration(Ef::ILLUSORY_ARMAMENTS_BUFF)
                .expect("Illusory Armaments buff"),
            dur.s(),
            "Illusory Armaments duration"
        );

        // Dropping Rapier and leveling PL preserves snapshotted damage until buff expires.
        s.hero(pl).drop_item(ItemId::RAPIER, ARENA_WEST).level(30);
        s.unit(ill).stop();
        s.advance((dur - 0.5).s());
        assert_eq!(s.unit_view(ill).attack_damage, boosted_dmg);
        s.wait_effect_end(ill, Ef::ILLUSORY_ARMAMENTS_BUFF);
        assert!(s.unit_view(ill).attack_damage < boosted_dmg);
    }
}

#[test]
fn spirit_lance_damages_slows_and_spawns_illusion() {
    let (mut s, pl, foe) = lance_duel(pudge(450));
    let (hp0, ms0) = (s.view(foe).hp, s.view(foe).move_speed);
    s.hero(pl)
        .cast_on(Ab::SPIRIT_LANCE, foe)
        .until_effect(foe, Ef::SPIRIT_LANCE_SLOW);
    assert!(s.view(foe).hp < hp0);
    assert_eq!(
        s.view(foe).move_speed,
        ms0.mul_ratio(65, 100),
        "Spirit Lance L4 -35% slow"
    );
    assert_eq!(s.illusions_of(pl).len(), 1);
}

#[test]
fn spirit_lance_bkb_mitigates_damage_dormant_slow_no_illusion() {
    let (mut s, pl, foe) = lance_duel(pudge(450).item("item_black_king_bar"));
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let bkb_ms = s.view(foe).move_speed;
    s.hero(pl)
        .cast_on(Ab::SPIRIT_LANCE, foe)
        .until_hit_on(foe)
        .damaged(foe)
        .by(Ab::SPIRIT_LANCE)
        .kind(DamageKind::Magical)
        .assert_any();
    assert_eq!(s.illusions_of(pl).len(), 0);
    s.expect_effect(foe, Ef::SPIRIT_LANCE_SLOW);
    assert_eq!(s.view(foe).move_speed, bkb_ms, "slow dormant under BKB");
}

#[test]
fn spirit_lance_blocked_by_linkens_sphere() {
    let (mut s, pl, foe) = lance_duel(pudge(650).item(ItemId::LINKENS_SPHERE));
    s.measure(pl, |s| {
        s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_launched();
        s.wait_for_no_projectiles(pl, 2.s());
    })
    .damaged(foe)
    .assert_none();
    s.expect_no_effect(foe, Ef::SPIRIT_LANCE_SLOW);
    assert!(s.illusions_of(pl).is_empty() && !s.view(foe).item_ready(ItemId::LINKENS_SPHERE));
}

#[test]
fn spirit_lance_reflected_by_lotus_orb() {
    let (mut s, pl, foe) = lance_duel(pudge(450).item(ItemId::LOTUS_ORB));
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit();
    s.wait_effect(pl, Ef::SPIRIT_LANCE_SLOW);
    s.expect_effect(foe, Ef::SPIRIT_LANCE_SLOW);
    let reflected = s
        .view(foe)
        .allied_illusions_of(HeroId::PUDGE)
        .next()
        .expect("Lotus reflected illusion of Pudge");
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        reflected.effect_duration(Ef::ILLUSION).unwrap(),
        8.s(),
        "reflected L4 Spirit Lance illusion duration"
    );
}

#[test]
fn spirit_lance_blocked_and_reflected_by_counterspell() {
    let (mut s, pl, am) = lance_duel(
        Seat::dire(HeroId::ANTIMAGE)
            .east(450)
            .level(7)
            .learn(Ab::COUNTERSPELL, 4),
    );
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.measure(pl, |s| {
        s.hero(pl)
            .cast_on(Ab::SPIRIT_LANCE, am)
            .until_effect(pl, Ef::SPIRIT_LANCE_SLOW);
    })
    .damaged(am)
    .assert_none();
    s.expect_no_effect(am, Ef::SPIRIT_LANCE_SLOW);
    assert_eq!((s.illusions_of(pl).len(), s.illusions_of(am).len()), (0, 1));
}

#[test]
fn doppelganger_dispels_banishes_spawns_two_illusions_extends_ungathered_and_clears_trees() {
    let (mut s, [pl, foe]) = arena([
        pl().level(25)
            .skills(&[(Ab::SPIRIT_LANCE, 4), (Ab::DOPPELGANGER, 4)])
            .talent("special_bonus_unique_phantom_lancer_4"),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(350)
            .level(10)
            .learn(Ab::VOID, 4)
            .no_auto_attack(),
    ]);

    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit();
    let far_ill = s.illusions_of(pl)[0];
    s.unit(far_ill).at(arena_east(1800));
    let settled_far = s.unit_view(far_ill).pos;

    // Plant tree at landing destination and apply Void Basic-dispellable debuff to real PL.
    let dest = arena_offset(0, 200);
    s.plant_tree(pl, dest);
    let pl_pos = s.view(pl).pos;
    let pl_seen = s
        .view_of(foe)
        .units()
        .find(|u| u.hero == Some(HeroId::PHANTOM_LANCER) && u.pos == pl_pos)
        .expect("real PL visible to foe")
        .id;
    s.hero(foe).cast_on(Ab::VOID, pl_seen).until_cast();
    s.wait_status_end(pl, StatusFlags::STUNNED);
    s.expect_effect(pl, Ef::NIGHT_STALKER_VOID);

    // Doppelganger: L25R 7s CD, Basic Dispels, banishes PL, extends ungathered illusion +2s.
    let ill_life0 = s.unit_view(far_ill).effect_remaining(Ef::ILLUSION).unwrap();
    s.hero(pl).cast_on(Ab::DOPPELGANGER, dest).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(pl).ability_cooldown_remaining(Ab::DOPPELGANGER),
        7.s(),
        "L25R Doppelganger CD (7s)"
    );
    s.expect_no_effect(pl, Ef::NIGHT_STALKER_VOID);
    s.expect_status(pl, StatusFlags::OUT_OF_GAME | StatusFlags::INVULNERABLE);
    s.expect_no_effect(far_ill, Ef::DOPPELGANGER_PHASE);
    assert!(s.unit_view(far_ill).effect_remaining(Ef::ILLUSION).unwrap() > ill_life0 + 1.5.s());

    // Reappear near dest, tree cleared, 1 ungathered + 2 new illusions (100% bright + 600% fragile).
    s.wait_status_end(pl, StatusFlags::OUT_OF_GAME);
    s.observe(pl).pos.assert_within(
        dest,
        dotaoss_testkit::Interval::data(
            "Doppelganger target_aoe",
            Fixed::ZERO..=Fixed::from_int(325),
        ),
    );
    assert!(s.view_of(pl).planted_trees.iter().all(|&t| t != dest));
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
            s.hero(foe).damage_on(ill, 100, DamageKind::Pure);
            hp0 - s.try_unit_view(ill).map_or(0, |u| u.hp)
        })
        .collect();
    taken.sort();
    assert_eq!(taken, vec![100, 600]);

    // L10L (+125 cast range 575 -> 700): walks east at 680u without talent, casts immediately with it.
    // Suppress idle pursuit while placing PL for the two cast-range checks.
    s.set_seat_no_auto_attack(pl, true);
    let aim_680 = arena_east(680);
    s.hero(pl)
        .at(ARENA_WEST)
        .refresh()
        .cast_on(Ab::DOPPELGANGER, aim_680)
        .until_cast();
    assert!(s.view(pl).pos.x > ARENA_WEST.x + fx(80));
    s.wait_status_end(pl, StatusFlags::OUT_OF_GAME);
    s.hero(pl)
        .at(ARENA_WEST)
        .refresh()
        .talent("special_bonus_unique_phantom_lancer_doppelwalk_cast_range")
        .cast_on(Ab::DOPPELGANGER, aim_680)
        .until_cast();
    s.observe(pl).pos.assert_eq(ARENA_WEST);
    s.wait_status_end(pl, StatusFlags::OUT_OF_GAME);

    s.hero(pl).reset_hero();
    assert!(s.illusions_of(pl).is_empty());
}

#[test]
fn phantom_rush_triggers_respects_break_toggle_and_scepter_pass_through() {
    let (mut s, [pl, foe]) = arena([pl().level(7).learn(Ab::PHANTOM_RUSH, 4), pudge(500)]);
    let base_ms = s.view(pl).move_speed;

    let _ = s.hero(pl).attack(foe);
    s.wait_effect(pl, Ef::PHANTOM_RUSH_BOOST);
    assert_eq!(s.view(pl).move_speed, fx(800));
    s.expect_status(pl, StatusFlags::PHASED);
    s.wait_effect_end(pl, Ef::PHANTOM_RUSH_BOOST);
    assert_eq!(s.view(pl).move_speed, base_ms);

    // Break suppresses Phantom Rush without spending cooldown.
    s.hero(pl).at(ARENA_WEST).refresh();
    s.apply_pure_break(pl);
    let _ = s.hero(pl).attack(foe);
    s.advance(150.ms());
    s.expect_no_effect(pl, Ef::PHANTOM_RUSH_BOOST);
    assert!(s.view(pl).ability_ready(Ab::PHANTOM_RUSH));
    s.hero(pl).stop();
    s.wait_status_end(pl, StatusFlags::BROKEN);

    // Toggle off suppresses Phantom Rush.
    s.hero(pl)
        .at(ARENA_WEST)
        .cast(Ab::PHANTOM_RUSH)
        .until_cast();
    let _ = s.hero(pl).attack(foe);
    s.advance(150.ms());
    s.expect_no_effect(pl, Ef::PHANTOM_RUSH_BOOST);

    // Scepter extends max range to 1350 and spawns 1 Juxtapose illusion per enemy passed through.
    let (mut s2, [pl2, _, far_foe]) = arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(7)
            .skills(&[(Ab::PHANTOM_RUSH, 4), (Ab::JUXTAPOSE, 1)])
            .scepter(),
        Seat::dire(HeroId::SVEN).offset(225, 75),
        pudge(1100),
    ]);
    let _ = s2.hero(pl2).attack(far_foe);
    s2.wait_effect(pl2, Ef::PHANTOM_RUSH_BOOST);
    s2.wait_until(
        1.5.s(),
        "Scepter pass-through spawns Juxtapose illusion",
        |s| !s.illusions_of(pl2).is_empty(),
    );
    assert_eq!(s2.illusions_of(pl2).len(), 1);
}

#[test]
fn juxtapose_procs_respect_illusion_cap() {
    let (mut s, [pl, foe]) = TestServer::arena([
        pl().level(18)
            .learn(Ab::JUXTAPOSE, 1)
            .items(["item_moon_shard"; 2]),
        pudge(150).level(25).no_auto_attack(),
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
fn juxtapose_shard_invis_decoy_and_breaks_on_spell_or_attack() {
    let (mut s, [pl, foe]) = arena([
        pl().level(6)
            .skills(&[(Ab::SPIRIT_LANCE, 1), (Ab::JUXTAPOSE, 1)]),
        pudge(150).no_auto_attack(),
    ]);
    s.hero(pl).try_cast(Ab::JUXTAPOSE).expect_any_rejected();

    s.hero(pl).shard();
    let cast_pos = s.view(pl).pos;
    s.hero(pl).cast(Ab::JUXTAPOSE).until_cast();
    s.expect_effect(pl, Ef::JUXTAPOSE_INVIS);
    s.expect_status(pl, StatusFlags::INVISIBLE);
    assert_eq!(
        s.view(pl).move_speed,
        fx(285).mul_ratio(115, 100),
        "Shard Juxtapose +15% MS"
    );
    assert_eq!(s.unit_view(s.illusions_of(pl)[0]).pos, cast_pos);

    // Spell cast breaks Juxtapose invisibility.
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.expect_no_effect(pl, Ef::JUXTAPOSE_INVIS);

    // Attack release breaks Juxtapose invisibility.
    s.hero(pl).refresh().cast(Ab::JUXTAPOSE).until_cast();
    s.expect_effect(pl, Ef::JUXTAPOSE_INVIS);
    s.hero(pl).attack(foe).until_launched();
    s.wait_effect_end(pl, Ef::JUXTAPOSE_INVIS);
    s.expect_no_status(pl, StatusFlags::INVISIBLE);
}

#[test]
fn spirit_lance_l20_illusion_copies_scale_by_each_illusions_outgoing_share() {
    let (mut s, [pl, foe]) = arena([
        pl().level(20)
            .skills(&[(Ab::SPIRIT_LANCE, 4), (Ab::DOPPELGANGER, 4)])
            .talent("special_bonus_unique_phantom_lancer_illusion_lances"),
        pudge(500).level(15).no_auto_attack(),
    ]);
    s.hero(pl)
        .cast_on(Ab::DOPPELGANGER, ARENA_WEST)
        .until_cast();
    s.wait_status_end(pl, StatusFlags::OUT_OF_GAME);
    assert_eq!(s.illusions_of(pl).len(), 2);

    let mut hits = s
        .measure(pl, |s| {
            s.hero(pl)
                .refresh()
                .cast_on(Ab::SPIRIT_LANCE, foe)
                .until_hit();
            s.wait_for_no_projectiles(pl, 1.5.s());
        })
        .damaged(foe)
        .by(Ab::SPIRIT_LANCE)
        .positive()
        .amounts();
    hits.sort_unstable();
    // 0%-dealt decoy deals 0; 20%-dealt bright illusion (~16 post-MR) + real hero (~210 post-MR).
    assert_eq!(hits.len(), 2, "hits={hits:?}");
    assert!(hits[0] < 30 && hits[1] > 150, "hits={hits:?}");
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
fn phantom_lancer_illusory_armaments_not_disabled_by_break() {
    let (mut s, [pl, axe]) = arena([
        pl().learn(Ab::SPIRIT_LANCE, 1),
        Seat::dire(HeroId::AXE).east(120),
    ]);
    s.apply_silver_edge_break(pl);
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, axe).until_hit();
    assert!(
        s.illusions_of(pl)
            .iter()
            .any(|&u| s.unit_view(u).has_effect(Ef::ILLUSORY_ARMAMENTS_BUFF))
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
                u.action_phase.is_some_and(|phase| {
                    phase.phase == dotaoss_proto::UnitActionPhase::AttackWindup
                })
            })
        },
    );
    assert!(rushed && max_ills.get() == init_ills);
    // An image with 225 attack range can start a swing without ever getting
    // within 200 of Axe's centre. Require a living image in actual melee reach.
    let image = s.unit_view(ill);
    let target = s.view(axe);
    assert!(
        image
            .pos
            .within(target.pos, image.attack_range + image.bound + target.bound)
    );
}

/// Phantom Lancer Doppelganger vanish must set `stunned` and `ethereal`.
///
/// Phantom Lancer Doppelganger sets `stunned, ethereal, invulnerable` during banish
/// in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_phantom_lancer_doppelganger_missing_stunned_and_ethereal() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [pl, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_phantom_lancer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("phantom_lancer_doppelwalk"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(pl)
        .cast_on(ab("phantom_lancer_doppelwalk"), ARENA_WEST);
    s.advance(0.5.s());

    let obs = s.observe(pl);
    obs.invulnerable.assert_true();
    obs.stunned.assert_true();
    obs.ethereal.assert_true();
}

/// Dota leaves Phantom Rush ready when its automatic activation is toggled.
/// `crates/dotaoss_server/src/game/systems/cast.rs:417` applies the default cooldown after
/// `crates/dotaoss_server/src/game/systems/phantom_lancer.rs:585` toggles the setting.
/// Rule class is toggle cooldown.
#[test]
fn dotaoss_bug_toggling_phantom_rush_does_not_start_its_cooldown() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [lancer]) = TestServer::arena([Seat::rad(HeroId::PHANTOM_LANCER)
        .learn(Ab::PHANTOM_RUSH, 1)
        .passive()])
    .build();
    s.hero(lancer).try_cast(Ab::PHANTOM_RUSH).allow_rejected();
    s.advance(300.ms());
    s.observe(lancer)
        .ability(Ab::PHANTOM_RUSH)
        .cooldown
        .assert_eq(0.s());
}
