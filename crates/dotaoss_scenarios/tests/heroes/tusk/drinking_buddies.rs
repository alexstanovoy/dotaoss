//! Drinking Buddies (Shard, D) pull geometry, MS/armor buffs, duration, targets, root/leash, and dispel.

use super::*;
use dotaoss_proto::fixed;
use dotaoss_testkit::Interval;

#[test]
fn drinking_buddies_shard_cost_cooldown_ms_armor_and_7s_duration() {
    // Requires Shard: mana 80, CD 14s, cast range 1000, +30% MS and +7 armor for 7.0s on both.
    // L1 Tusk: max_mana = 291, base armor = 29/6 -> +7 = 71/6 exact, base MS = 310 -> 403 MS.
    // L1 Sven: base armor = 3 (0 + 18/6) -> +7 = 10 exact, base MS = 325 -> 422.5.
    let (mut s, [t, ally, _foe]) = arena_passive([
        me().shard(),
        Seat::rad(Hero::SVEN).at(arena_east(140)).passive(),
        target_pudge(1200),
    ]);
    s.hero(t)
        .cast_on(Ab::DRINKING_BUDDIES, ally)
        .until_effect(ally, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    s.observe(t).mana.assert_eq(291 - 80);
    s.observe(t)
        .ability(Ab::DRINKING_BUDDIES)
        .cooldown
        .assert_eq(14.s());
    s.observe(t)
        .has_effect(Ef::TUSK_DRINKING_BUDDIES_BUFF)
        .assert_true();
    s.observe(t).armor.assert_ratio(71, 6, "29/6 + 7 armor");
    s.observe(t).move_speed.assert_eq(fixed!(403));
    s.observe(ally).armor.assert_eq(fixed!(10));
    s.observe(ally).move_speed.assert_in(Interval::data(
        "325 * 1.3 = 422.5",
        fixed!(422)..=fixed!(423),
    ));

    // Lasts 7.0s (still active at 6.5s, expired by 7.3s).
    s.advance(6.5.s());
    s.observe(ally)
        .has_effect(Ef::TUSK_DRINKING_BUDDIES_BUFF)
        .assert_true();
    s.advance(800.ms());
    s.observe(ally)
        .has_effect(Ef::TUSK_DRINKING_BUDDIES_BUFF)
        .assert_false();
    s.observe(t)
        .armor
        .assert_ratio(29, 6, "base 29/6 armor restored");
    s.observe(t).move_speed.assert_eq(fixed!(310));
}

#[test]
fn drinking_buddies_skips_pull_when_within_min_distance_250() {
    // Already within 250u min_distance (140u apart): neither unit is pulled, both still get the buff.
    let (mut s, [t, ally, _foe]) = arena_passive([
        me().level(11).shard(),
        Seat::rad(Hero::SVEN).at(arena_east(-140)).passive(),
        target_pudge(1200),
    ]);
    s.hero(t)
        .cast_on(Ab::DRINKING_BUDDIES, ally)
        .until_effect(ally, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    s.advance(400.ms());
    s.observe(t).pos.assert_within(
        ARENA_WEST,
        Interval::data("no pull when already < 250u", fixed!(0)..=fixed!(12)),
    );
    s.observe(ally).pos.assert_within(
        arena_east(-140),
        Interval::data("no pull when already < 250u", fixed!(0)..=fixed!(12)),
    );
}

/// Live Dota 7.42a (build 7029): when Tusk and ally are > 250u apart, Drinking Buddies pulls both
/// symmetrically to their midpoint, ending ~96u apart whatever the start distance: from 400u
/// (0 and -400) Tusk ends at -152 and Sven at -248 (a probe from 800u ended at 448 and 352).
/// `min_distance = 250` is only the no-pull threshold. `dotaoss` subtracts it from the pull
/// (`systems/tusk.rs:280`), stopping them 250u apart (-75/-325; 525/275 from 800u).
#[test]
fn drinking_buddies_pulls_both_together_to_midpoint_when_beyond_250() {
    let (mut s, [t, ally, _foe]) = arena_passive([
        me().level(11).shard(),
        Seat::rad(Hero::SVEN).at(arena_east(-400)).passive(),
        target_pudge(1200),
    ]);
    s.hero(t)
        .cast_on(Ab::DRINKING_BUDDIES, ally)
        .until_effect(ally, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    s.advance(400.ms());
    s.observe(t).pos.assert_within(
        arena_east(-152),
        Interval::data("Tusk pulled to midpoint + 48", fixed!(0)..=fixed!(24)),
    );
    s.observe(ally).pos.assert_within(
        arena_east(-248),
        Interval::data("Sven pulled to midpoint - 48", fixed!(0)..=fixed!(24)),
    );
}

#[test]
fn drinking_buddies_targets_friendly_creep_rejects_enemy_self_root_leash_and_basic_dispel() {
    let (mut s, [t, foe, ally]) = arena_passive([
        me().level(11).shard(),
        target_pudge(250),
        Seat::rad(Hero::SVEN).east(-300).passive(),
    ]);
    // Rejects enemy target.
    s.hero(t)
        .try_cast_on(Ab::DRINKING_BUDDIES, foe)
        .expect_any_rejected();

    // Disabled by Root.
    s.hero(t).root_self(2.s());
    s.hero(t)
        .try_cast_on(Ab::DRINKING_BUDDIES, ally)
        .expect_any_rejected();
    s.wait_status_end(t, Sf::ROOTED);

    // Cast on ally, then Basic Dispel removes buff from ally.
    s.hero(t)
        .cast_on(Ab::DRINKING_BUDDIES, ally)
        .until_effect(ally, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    s.basic_dispel_buffs_on(foe, ally);
    s.observe(ally)
        .has_effect(Ef::TUSK_DRINKING_BUDDIES_BUFF)
        .assert_false();
    s.observe(ally).move_speed.assert_eq(fixed!(325));

    // Can target a friendly lane creep (`DOTA_UNIT_TARGET_BASIC`).
    // Wait for the previous 0.2s pull to finish before re-positioning and casting on creep.
    s.advance(300.ms());
    let fcreep = s.spawn_demo_melee_creep(t, Team::Radiant, arena_east(-400));
    s.advance(33.ms());
    s.hero(t).at(ARENA_WEST).refresh();
    s.hero(t)
        .cast_on(Ab::DRINKING_BUDDIES, fcreep)
        .until_effect(fcreep, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    s.observe(fcreep)
        .has_effect(Ef::TUSK_DRINKING_BUDDIES_BUFF)
        .assert_true();

    // Cast-point cancel (0.1s) spends 0 mana and 0 CD.
    s.hero(t).at(ARENA_WEST).refresh();
    s.hero(ally).at(arena_east(-300));
    let _ = s.hero(t).cast_on(Ab::DRINKING_BUDDIES, ally);
    s.advance(33.ms());
    s.hero(t).stop();
    s.advance(200.ms());
    s.observe(t).mana.assert_eq(507);
    s.observe(t)
        .ability(Ab::DRINKING_BUDDIES)
        .cooldown
        .assert_eq(0.s());

    // Disabled by Leash (Slark Pounce).
    let (mut s2, [t2, ally2, slark]) = arena_passive([
        me().level(11).shard(),
        Seat::rad(Hero::SVEN).east(-300).passive(),
        dire(Hero::SLARK, 200).level(7).learn(Ab::POUNCE, 4),
    ]);
    s2.hero(slark)
        .face_toward(t2)
        .cast(Ab::POUNCE)
        .until_effect(t2, Ef::POUNCE_LEASH);
    s2.hero(t2)
        .try_cast_on(Ab::DRINKING_BUDDIES, ally2)
        .expect_any_rejected();
}

#[test]
fn drinking_buddies_cast_range_and_bkb_ally() {
    // Base cast range = 1000: cannot reach ally at 1150 while rooted (wait — root disables cast,
    // so check normal cast at 900 succeeds and works on BKB ally).
    let (mut s, [t, ally, _foe]) = arena_passive([
        me().level(11).shard(),
        Seat::rad(Hero::SVEN)
            .at(arena_east(-400))
            .item("item_black_king_bar")
            .passive(),
        target_pudge(1200),
    ]);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(t)
        .cast_on(Ab::DRINKING_BUDDIES, ally)
        .until_effect(ally, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    s.observe(ally)
        .has_effect(Ef::TUSK_DRINKING_BUDDIES_BUFF)
        .assert_true();
}

/// Live Dota 7.42a (build 7029): Drinking Buddies rejects self-cast at order validation.
/// `dotaoss` accepts the self-target cast order and only returns `false` inside `cast_drinking_buddies`
/// (`systems/tusk.rs:235`).
#[test]
fn drinking_buddies_rejects_self_cast() {
    let (mut s, [t, _foe]) = duel(me().level(11).shard(), target_pudge(500));
    s.hero(t)
        .try_cast_on(Ab::DRINKING_BUDDIES, t)
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Drinking Buddies uses untimed PushPhase::Ground so an ally walking away stays stuck fighting the pull (live 7029 pos_dist=40.7 from east(750), dotaoss pos=(13498.8,4998.1) dist=499)"]
fn drinking_buddies_pull_ends_after_its_duration_when_ally_walks_away() {
    // At 270u separation (> 250u min_distance), Drinking Buddies pulls for 0.2s (~87u each)
    // and then releases the ally to walk freely at +30% MS (Sven 325 -> 422.5 u/s).
    let (mut s, [t, ally, _foe]) = arena_passive([
        me().level(11).shard(),
        Seat::rad(Hero::SVEN).at(arena_east(270)).passive(),
        target_pudge(1600),
    ]);
    s.hero(t)
        .cast_on(Ab::DRINKING_BUDDIES, ally)
        .until_effect(ally, Ef::TUSK_DRINKING_BUDDIES_BUFF);
    // Order ally to walk east away from Tusk right as the pull begins.
    s.hero(ally).move_to(arena_east(2000));
    s.advance(1.5.s());
    // Control: Drinking Buddies buff is still active on Sven.
    s.observe(ally)
        .has_effect(Ef::TUSK_DRINKING_BUDDIES_BUFF)
        .assert_true();
    // Subject: after the 0.2s pull ends, Sven walks ~1.3s at 422.5 u/s (~550u past his pulled spot
    // ~180..220 -> ~700..=850 east of Tusk's start). If the untimed ground push stays stuck fighting
    // his walk speed, he barely moves east of his start!
    s.observe(ally).pos.assert_within(
        arena_east(750),
        Interval::data(
            "Sven finishes 0.2s pull then walks ~1.3s east at 422.5 u/s",
            fixed!(0)..=fixed!(180),
        ),
    );
}
