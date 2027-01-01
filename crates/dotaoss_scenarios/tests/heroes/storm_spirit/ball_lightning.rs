//! Ball Lightning (R) tests for Storm Spirit:
//! - Invulnerability during zip (dodges in-flight Storm Bolt when impacting during zip; short zip
//!   does NOT disjoint Storm Bolt on cast), casting items mid-zip (Dagon), L25L auto-remnant every 450u,
//!   BKB reduces Magical zip damage, Root disables Ball Lightning,
//! - Distance-scaled zip damage (`6/10/14` per 100u at 600u & 800u; pre-step distance).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::fx;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn ball_lightning_invuln_mid_zip_cast_l25l_remnant_bkb_and_root() {
    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(25)
            .skills(&[(Ab::STATIC_REMNANT, 4), (Ab::BALL_LIGHTNING, 3)])
            .item(ItemId::DAGON)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(600)
            .level(18)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // 1. Zip through Sven at 600u -> invulnerable during zip, can cast Dagon 1 mid-zip!
    let m_zip = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(800))
        .until_effect(storm, Ef::BALL_LIGHTNING);
    s.observe(storm).invulnerable.assert_true();
    s.hero(storm).use_item_on(ItemId::DAGON, foe).until_cast();
    s.wait_effect_end(storm, Ef::BALL_LIGHTNING);
    s.observe(storm).invulnerable.assert_false();
    // Zip damage gap (live 30 vs dotaoss 38) is pinned by `ball_lightning_zip_distance_damage_uses_pre_step_distance`.
    s.observe_damage_since(m_zip, foe)
        .total()
        .assert_in(Interval::data(
            "Zip + mid-zip Dagon 1 (~280 Dagon + 30..38 zip)",
            305..=325,
        ));

    // 2. L25L (auto Static Remnant every 450u): zip 1000u past Sven at 450u -> spawns Remnant (~196)!
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(storm)
        .talent(TalentSlot::of::<6>())
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    let m_rem = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(1000))
        .until_effect(storm, Ef::BALL_LIGHTNING);
    s.wait_effect_end(storm, Ef::BALL_LIGHTNING);
    s.advance(1.0.s());
    s.observe_damage_since(m_rem, foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_in(Interval::data(
            "L25L Ball Lightning auto-remnant (~196)",
            188..=205,
        ));

    // 3. BKB reduces Ball Lightning Magical zip damage by 60% (~12..16 on 600u zip).
    s.hero(foe)
        .at(arena_east(600))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(storm).at(ARENA_WEST).hold().refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(800))
        .until_effect(storm, Ef::BALL_LIGHTNING);
    s.wait_effect_end(storm, Ef::BALL_LIGHTNING);
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::BALL_LIGHTNING)
        .assert_in(Interval::data(
            "R3 Ball Lightning 600u vs BKB (live 12; dotaoss 15 from the post-step distance pinned by ball_lightning_zip_distance_damage_uses_pre_step_distance)",
            12..=15,
        ));

    // 4. Root disables Ball Lightning (`ROOT_DISABLES`; put hard check last).
    s.hero(storm)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .root_self(3.s());
    s.hero(storm)
        .try_cast_on(Ab::BALL_LIGHTNING, arena_east(400))
        .expect_any_rejected();
}

#[test]
fn ball_lightning_zip_distance_damage_uses_pre_step_distance() {
    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(18)
            .learn(Ab::BALL_LIGHTNING, 3)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(600)
            .level(18)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // Control: R3 Ball Lightning enters invulnerable zip state in both engines.
    let m600 = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(800))
        .until_effect(storm, Ef::BALL_LIGHTNING);
    s.observe(storm).invulnerable.assert_true();
    s.wait_effect_end(storm, Ef::BALL_LIGHTNING);
    s.observe(storm).invulnerable.assert_false();
    // Zip from 0 to 800 passing Sven at 600u: live deals 30 (pre-step 306.7u) vs dotaoss 38 (post-step 380u).
    s.observe_damage_since(m600, foe)
        .by_ability(Ab::BALL_LIGHTNING)
        .assert_in(Interval::data(
            "R3 Ball Lightning 600u zip damage (~30)",
            28..=32,
        ));

    // Zip from 0 to 1050 passing Sven at 800u: live deals 53 (pre-step 536.7u) vs dotaoss 60 (post-step 608u).
    s.hero(storm).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).at(arena_east(800)).hold();
    let m800 = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(1050))
        .until_effect(storm, Ef::BALL_LIGHTNING);
    s.wait_effect_end(storm, Ef::BALL_LIGHTNING);
    s.observe_damage_since(m800, foe)
        .by_ability(Ab::BALL_LIGHTNING)
        .assert_in(Interval::data(
            "R3 Ball Lightning 800u zip damage (~53)",
            51..=55,
        ));
}

#[test]
fn ball_lightning_dodges_storm_bolt_by_a_long_zip_and_not_by_a_short_one() {
    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(18)
            .learn(Ab::BALL_LIGHTNING, 3)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(600)
            .level(18)
            .learn(Ab::STORM_BOLT, 4)
            .passive(),
    ])
    .build();

    // 1. A short zip west ends before the Storm Bolt arrives (17 ticks over 600u; the zip takes 9 of
    //    cast point and 3 of flight, turned already) and does not get Storm Spirit away from it.
    s.hero(storm).face_toward(arena_east(-200));
    let m_short = s.checkpoint();
    s.hero(foe).cast_on(Ab::STORM_BOLT, storm).until_cast();
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(-200))
        .until_effect(storm, Ef::BALL_LIGHTNING);
    s.wait_effect_end(storm, Ef::BALL_LIGHTNING);
    s.advance(1.0.s());
    s.observe_damage_since(m_short, storm)
        .by_ability(Ab::STORM_BOLT)
        .assert_in(Interval::data(
            "Storm Bolt after a short zip (~206)",
            190..=215,
        ));
    s.dispel(storm, true, false);

    // 2. Zipping east (1200u, ~520ms zip) starting after 100ms delay: invulnerable from ~400ms..920ms,
    //    so oncoming Storm Bolt (600u / 1000 = 600ms) collides mid-zip during invulnerability -> 0 dmg, not stunned!
    s.hero(storm)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .face_toward(foe);
    s.hero(foe).refresh_hero(true, true);
    let m_dodge = s.checkpoint();
    s.hero(foe).cast_on(Ab::STORM_BOLT, storm).until_cast();
    s.advance(100.ms());
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(1200))
        .until_effect(storm, Ef::BALL_LIGHTNING);
    s.wait_effect_end(storm, Ef::BALL_LIGHTNING);
    s.advance(1.0.s());
    s.observe_damage_since(m_dodge, storm)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(0);
    s.observe(storm).stunned.assert_false();
}

/// Ball Lightning lands at the exact aimed point (`arena_east(900)`); live Dota 7029 drops
/// Storm Spirit one partial motion step short on the 19th whole frame (886.7u).
#[test]
fn ball_lightning_lands_at_aimed_point() {
    let (mut s, [storm, _]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(20)
            .learn(Ab::BALL_LIGHTNING, 1),
        Seat::dire(HeroId::PUDGE).east(-900),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(280))
        .until_cast();
    s.advance(1.s());
    // Control: 280 is six whole steps.
    s.observe(storm).pos.assert_within(
        arena_east(280),
        Interval::data("1400 / 30 * 6", Fixed::ZERO..=Fixed::ONE),
    );
    s.hero(storm).at(ARENA_WEST).refresh_hero(true, true);
    s.advance(300.ms());
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(900))
        .until_cast();
    s.advance(1.5.s());
    s.observe(storm)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-ball-lightning-drops-one-step-short",
            "Ball Lightning lands at the exact aimed point 900u (live 7029 stops one partial frame short at 886.7u)",
        )
        .assert_within(
            arena_east(900),
            Interval::data("exact aimed landing point", Fixed::ZERO..=Fixed::ONE),
        );
}

/// Client projection contract: Ball Lightning hides Storm Spirit's hero model during zip
/// (`StatusFlags::HIDDEN_BODY`) alongside `StatusFlags::INVULNERABLE`.
#[test]
fn ball_lightning_projects_hidden_body_during_zip() {
    use dotaoss_proto::StatusFlags;

    let (mut s, [storm, _foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(18)
            .learn(Ab::BALL_LIGHTNING, 3)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1200).passive(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    let view = s.view(storm);
    assert!(
        view.has_effect(Ef::BALL_LIGHTNING) && view.has_status(StatusFlags::INVULNERABLE),
        "control: Storm Spirit is mid-zip and invulnerable"
    );
    assert!(
        view.has_status(StatusFlags::HIDDEN_BODY),
        "Ball Lightning must project StatusFlags::HIDDEN_BODY while zipping"
    );
}

#[test]
#[ignore = "pv3 RED: Ball Lightning takes the whole of its percentage of mana (live 294 over 1500 units; dotaoss 285)"]
fn ball_lightning_takes_the_whole_of_its_percentage_of_mana() {
    // 10 + 0.65% of 1479 = 19.61 for every 100 units: 294 over 1500 units, not 285. The zip gives
    // back at most ten by regeneration.
    let (mut s, [storm, _lion]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(18)
            .learn(Ab::BALL_LIGHTNING, 3)
            .items(["item_kaya", "item_ultimate_orb"]),
        Seat::dire(HeroId::LION).offset(1500, 600).level(10),
    ])
    .passive()
    .build();
    s.observe(storm).max_mana.assert_eq(1479);
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(1550))
        .until_cast();
    s.advance(1.s());
    s.observe(storm).mana.assert_in(Interval::data(
        "what is left of 1345 after 294, with the regeneration of a second",
        1056..=1063,
    ));
}

#[test]
#[ignore = "pv3 RED: Ball Lightning flies at its full speed (live 5600 in 4 s; dotaoss 5520)"]
fn ball_lightning_flies_at_its_full_speed() {
    // Live: 1400 a second is 46.67 a tick, 5600 units in 4 s. A step of 46 leaves 80 of them out.
    let (mut s, [storm, _lion]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(20)
            .learn(Ab::BALL_LIGHTNING, 1)
            .items(["item_kaya", "item_kaya"]),
        Seat::dire(HeroId::LION).offset(900, 500).level(10),
    ])
    .passive()
    .build();
    s.hero(storm).face_toward(arena_east(-900));
    s.advance(500.ms());
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(-6000))
        .until_cast();
    s.advance(4.s());
    s.observe(storm).pos.assert_within(
        arena_east(-5600),
        Interval::data("a tick of flight", fx(0)..=fx(50)),
    );
}
