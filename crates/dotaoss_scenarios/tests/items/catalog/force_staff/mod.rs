//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Force Staff
//! (`item_force_staff`) and its paid recipe (`item_recipe_force_staff`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Force Staff (`item_force_staff`, 2200g = Staff of Wizardry 1000 + Fluffy Hat 250 + Recipe 950):
/// +10 INT (+120 mana, +0.5 mana/s, +1.25% MR, +10 dmg on INT hero), +175 max HP.
/// Active Force (19s CD, 150 mana, `shared_cd = force`, 550u ally / 850u enemy):
/// pushes target 600u in target's facing direction over 0.5s (3-beat displacement timeline!).
#[test]
fn force_staff_auto_combine_stats_push_timeline_enemy_range_and_shared_cd() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).at(arena_east(760)),
    ])
    .passive()
    .build();

    // L1 Lion: HP 560, Mana 303, avg dmg 51.
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);

    // Auto-combine from Staff of Wizardry + Fluffy Hat + Recipe Force Staff -> Force Staff.
    s.hero(lion)
        .item("item_staff_of_wizardry")
        .item("item_fluffy_hat")
        .item("item_recipe_force_staff");
    s.advance(100.ms());
    s.observe(lion).item("item_force_staff").has.assert_true();
    s.observe(lion)
        .item("item_recipe_force_staff")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(735); // 560 + 175
    s.observe(lion).max_mana.assert_eq(423); // 303 + 120
    s.observe(lion).attack_damage.assert_eq(61); // 51 + 10 INT

    // 1. Self-push 3-beat timeline (facing east -> +600u over 0.5s):
    // Start at east(0); at +233ms ~280u; at +550ms exact east(600)!
    s.hero(lion).face_toward(arena_east(600));
    s.advance(100.ms());
    let mana_pre = s.observe(lion).mana;
    s.hero(lion)
        .use_item_on("item_force_staff", lion)
        .until_cast();
    // Costs 150 mana and enters 19.0s CD.
    s.observe(lion).mana.assert_in(Interval::data(
        "Force Staff 150 mana cost (423 - 150 = 273)",
        271..=275,
    ));
    let _ = mana_pre;
    s.observe(lion)
        .item("item_force_staff")
        .cooldown
        .assert_in(Interval::data(
            "Force Staff 19.0s CD on cast",
            18.7.s()..=19.0.s(),
        ));
    // Mid-beat read at +233ms: ~280u east (between 180u and 420u of ARENA_WEST).
    s.advance(233.ms());
    s.observe(lion).pos.assert_within(
        arena_east(280),
        Interval::data(
            "Mid-push ~280u east at +233ms",
            Fixed::ZERO..=Fixed::from_int(110),
        ),
    );
    // Completion read 19 ticks after the cast, 4 after the 15-tick push ends: exactly 600u east in
    // both engines.
    s.advance(367.ms());
    s.observe(lion).pos.assert_eq(arena_east(600));

    // 2. Enemy extended cast range (850u vs 550u ally): lion at ARENA_WEST, foe at east(760)!
    // The foe walks east into place so it faces east in both engines, then stops: the stop retires
    // the reached move order (pinned by RED
    // `force_staff_pushed_hero_does_not_walk_back_to_a_reached_move_spot`).
    s.hero(lion).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(700))
        .stop()
        .move_to(arena_east(760));
    s.advance(500.ms());
    s.hero(foe).stop();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(600.ms());
    // Lion did NOT walk from 760u to 550u (enemy range is 850u!), and foe was pushed 600u along its facing!
    s.observe(lion).pos.assert_eq(ARENA_WEST);
    s.observe(foe).pos.assert_eq(arena_east(1360));

    // 3. Shared `force` CD with Hurricane Pike + backpack 0.5x CD tick rate!
    s.hero(lion).item("item_hurricane_pike");
    s.advance(100.ms());
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion)
        .use_item_on("item_force_staff", lion)
        .until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_hurricane_pike")
        .cooldown
        .assert_in(Interval::data(
            "Hurricane Pike shares 19.0s `force` CD",
            18.6.s()..=19.0.s(),
        ));
    s.hero(lion)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(4.s());
    s.observe(lion)
        .item("item_force_staff")
        .cooldown
        .assert_in(Interval::data(
            "Force Staff backpack 0.5x CD (~16.8s)",
            16.3.s()..=17.3.s(),
        ));
}

/// Force Staff interactions:
/// - Works on Rooted targets (pushes 600u while rooted).
/// - Blocked on Leashed targets (Slark Pounce leash prevents Force Staff push!).
/// - Refused on BKB (Debuff Immune) enemies, allowed on BKB self/allies.
/// - Blocked by Linken's Sphere; reflected by Lotus Orb (pushes caster too!).
/// - Blocked by Mute, NOT blocked by Silence.
#[test]
fn force_staff_root_leash_bkb_linkens_lotus_and_mute_vs_silence() {
    let (mut s, [lion, foe, slark]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_force_staff")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(300))
            .item("item_black_king_bar")
            .item("item_lotus_orb")
            .item("item_heart"),
        Seat::dire(HeroId::SLARK)
            .level(1)
            .at(arena_offset(0, 120))
            .skills(&[(Ab::POUNCE, 1)]),
    ])
    .passive()
    .build();

    // 1. Rooted target CAN be pushed by Force Staff!
    s.hero(lion).face_toward(arena_east(600));
    s.hero(foe).control(lion, ControlKind::Root, 2.s());
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", lion)
        .until_cast();
    s.advance(600.ms());
    s.observe(lion).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Rooted hero still pushed 600u by Force Staff",
            Fixed::ZERO..=Fixed::from_int(30),
        ),
    );
    s.advance(1.5.s());

    // 2. BKB self CAN be pushed; BKB enemy CANNOT be pushed!
    s.hero(lion)
        .at(ARENA_WEST)
        .face_toward(arena_east(600))
        .stop()
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(300))
        .face_toward(ARENA_WEST)
        .stop();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_force_staff", foe)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(foe).pos.assert_eq(arena_east(300));
    s.observe(lion)
        .item("item_force_staff")
        .cooldown
        .assert_eq(0.s());

    s.hero(lion).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", lion)
        .until_cast();
    s.advance(600.ms());
    s.observe(lion).pos.assert_within(
        arena_east(600),
        Interval::data(
            "BKB self CAN be Force Staffed 600u",
            Fixed::ZERO..=Fixed::from_int(30),
        ),
    );
    s.advance(9.5.s()); // wait for first-use 9.0s BKB expiry

    // 3. Lotus Orb reflects enemy Force Staff back onto caster (both pushed 600u)!
    // The foe walks east into place and stops, as in the enemy-range leg of the first test.
    s.hero(lion).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(240))
        .stop()
        .refresh_hero(true, true)
        .move_to(arena_east(300));
    s.advance(500.ms());
    s.hero(foe).stop();
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(600.ms());
    // Both pushed 600u east along their own facings: the reflected copy pushes Lion too.
    s.observe(foe).pos.assert_eq(arena_east(900));
    s.observe(lion).pos.assert_eq(arena_east(600));
    s.advance(5.6.s()); // wait for 6.0s Echo Shell to expire before Linken's test

    // 4. Linken's Sphere blocks enemy Force Staff!
    s.hero(lion).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).stop().item("item_sphere");
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(300.ms());
    s.observe(foe).pos.assert_eq(arena_east(300));

    // 5. Slark Pounce Leash blocks Force Staff self-push!
    s.hero(lion)
        .at(ARENA_WEST)
        .face_toward(arena_east(600))
        .stop()
        .refresh_hero(true, true);
    s.hero(slark)
        .at(arena_offset(0, 120))
        .face_toward(ARENA_WEST)
        .stop();
    s.advance(100.ms());
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(400.ms());
    s.observe(lion).has_effect(Ef::POUNCE_LEASH).assert_true();
    s.hero(lion)
        .try_use_item_on("item_force_staff", lion)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(lion).pos.assert_eq(ARENA_WEST);
    s.advance(3.5.s());

    // 6. Mute blocks Force Staff; Silence allows Force Staff!
    s.hero(lion)
        .at(ARENA_WEST)
        .face_toward(arena_east(600))
        .stop()
        .refresh_hero(true, true);
    s.hero(foe).control(lion, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_force_staff", lion)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lion).pos.assert_eq(ARENA_WEST);
    s.advance(1.2.s());

    s.hero(foe).control(lion, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", lion)
        .until_cast();
    s.advance(600.ms());
    s.observe(lion).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Silence does NOT block Force Staff",
            Fixed::ZERO..=Fixed::from_int(30),
        ),
    );
}

/// Live Dota 7.42a (`7029`): a move order ends when the hero reaches its spot. Force Staffed `600u`
/// east afterwards, the hero stays where the push left it (`pos_dist = 600` from its spot on every
/// read from the 15th push tick to 1.6 s after the cast; `pos_dist = 0` from `arena_east(1360)`
/// 1.1 s after the cast; batch-1).
/// Control (equal in both engines): the same walk closed by an explicit stop lands and stays
/// exactly `600u` east of the spot.
#[test]
fn force_staff_pushed_hero_does_not_walk_back_to_a_reached_move_spot() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_force_staff"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(700)),
    ])
    .passive()
    .build();

    // Control: walk east into place, stop, push: the foe lands 600u east and stays there.
    s.hero(foe).move_to(arena_east(760));
    s.advance(500.ms());
    s.hero(foe).stop();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(1.1.s());
    s.observe(foe).pos.assert_eq(arena_east(1360));

    // Probe: the same walk without the stop; the reached move order must not pull the foe back.
    s.hero(lion).stop().refresh_hero(true, true);
    s.hero(foe).at(arena_east(700)).stop();
    s.advance(100.ms());
    s.hero(foe).move_to(arena_east(760));
    s.advance(500.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(1.1.s());
    s.observe(foe).pos.assert_eq(arena_east(1360));
}

/// Live Dota 7.42a (`7029`): Force Staff's push takes over its target's movement. A hero walking
/// east when pushed moves exactly `40u` per tick for the 15 push ticks and walks on at `9.67u` per
/// tick only after the push (per-tick reads from `arena_east(760)`: `17.4u` on the cast tick,
/// `617.4u` 15 ticks later, `675.4u` 21 ticks later; triangulated 700 ms after the cast at
/// `1435.1u` east, `18.9u` north; two identical batch-1 runs). A walk
/// going on through the push would end `145u` (15 walking steps) further.
/// Control (equal in both engines): a hero standing after the same walk is pushed exactly `600u`.
#[test]
fn force_staff_push_suspends_the_targets_walk() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_force_staff"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(700)),
    ])
    .passive()
    .build();

    // Control: walk east into place, stop, push: exactly 600u east when the push ends.
    s.hero(foe).move_to(arena_east(760));
    s.advance(500.ms());
    s.hero(foe).stop();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).pos.assert_eq(arena_east(1360));

    // Probe: push the foe 200 ms into a long walk east; the push alone carries it for 15 ticks.
    s.hero(lion).stop().refresh_hero(true, true);
    s.hero(foe).at(arena_east(700)).stop();
    s.advance(100.ms());
    s.hero(foe).move_to(arena_east(1700));
    s.advance(200.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(700.ms());
    s.observe(foe).pos.assert_within(
        arena_east(1435),
        Interval::data(
            "77.4u walked to the cast tick, 15 push ticks of exactly 40u, then 6 walking ticks: live 1435.1u east, 18.9u north; 30u also covers two 9.67u walking ticks of read phase",
            Fixed::ZERO..=Fixed::from_int(30),
        ),
    );
}

#[test]
fn force_staff_does_not_shove_the_hero_it_lands_its_target_on() {
    let (mut s, [sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(18).item("item_force_staff"),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(300.ms());
    s.hero(sven)
        .use_item_on("item_force_staff", sven)
        .until_cast();
    s.advance(1.s());
    // Control: Sven has gone the 600 units and landed clear beside Pudge (~58u off).
    s.observe(sven).pos.assert_within(
        arena_east(600),
        Interval::data(
            "58 beside him on live, landed in clear space beside Pudge",
            Fixed::ZERO..=Fixed::from_int(59),
        ),
    );
    s.observe(sven)
        .pos
        .assert_outside(arena_east(600), Fixed::from_int(48));
    s.observe(pudge).pos.assert_eq(arena_east(600));
    s.advance(5.s());
    s.observe(pudge).pos.assert_eq(arena_east(600));
    s.observe(sven)
        .pos
        .assert_outside(arena_east(600), Fixed::from_int(48));
}

/// Live Dota 7029: Force Staff pushes an enemy Siege Creep 600u along its facing AND pushes an
/// ally channeling a Town Portal Scroll without interrupting the TP channel.
#[test]
fn force_staff_pushes_enemy_siege_creep_and_preserves_ally_tp_scroll() {
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_force_staff")
            .item("item_energy_booster"),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .at(arena_east(200))
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(1200)),
    ])
    .passive()
    .build();

    // 1. Force Staff pushes an enemy Siege Creep!
    let siege = s.spawn_demo_lane_creep(
        foe,
        dotaoss_proto::Team::Dire,
        dotaoss_proto::UnitKind::CreepSiege,
        dotaoss_proto::CreepTier::Normal,
        arena_east(400),
    );
    s.unit(siege).hold();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", siege)
        .until_cast();
    s.advance(600.ms());
    s.observe(siege)
        .pos
        .assert_outside(arena_east(400), Fixed::from_int(500));

    // 2. Force Staff on ally channeling TP Scroll pushes the ally WITHOUT interrupting TP!
    s.hero(lion).refresh_hero(true, true);
    s.hero(ally).refresh_hero(true, true);
    let fountain = s.fountain_pos(dotaoss_proto::Team::Radiant);
    s.hero(ally)
        .face_toward(arena_east(800))
        .use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    s.hero(lion)
        .use_item_on("item_force_staff", ally)
        .until_cast();
    s.advance(600.ms());
    // Ally was pushed away from east(200) while still channeling...
    s.observe(ally)
        .pos
        .assert_outside(arena_east(200), Fixed::from_int(400));
    // ...and TP Scroll completes to Radiant fountain by +3.0s!
    s.advance(2.8.s());
    s.observe(ally).pos.assert_within(
        fountain,
        Interval::data(
            "Ally TP Scroll completes after Force Staff push",
            Fixed::ZERO..=Fixed::from_int(1200),
        ),
    );
}
