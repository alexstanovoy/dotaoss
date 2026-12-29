//! What becomes of a standing order when a control or a forced motion cuts across it: the cast
//! that was under way, the walk, and the attack on a target that cannot be attacked for a while.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{ControlKind, Fixed, HeroId, ItemId, Vec2};
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, arena_east, arena_offset,
};

const EAST: Vec2 = arena_east(900);
const WEST: Vec2 = arena_east(-900);

fn within(radius: i32, why: &str) -> Interval<Fixed> {
    Interval::data(why, Fixed::ZERO..=Fixed::from_int(radius))
}

/// Lina with a rank of `spell`, and an Axe 500 to the east of her.
fn lina_and_axe(spell: &str) -> (TestServer, SeatHandle, SeatHandle) {
    let (s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .east(0)
            .facing(EAST)
            .level(15)
            .learn(ab(spell), 1),
        Seat::dire(HeroId::AXE).east(500).facing(WEST).level(15),
    ])
    .passive()
    .build();
    (s, lina, axe)
}

/// Lina is caught by `control` 0.2 s into the 0.45 s cast point of a spell; answers with her
/// cooldown 3 s after she was.
fn cooldown_after_a_cut_cast(
    spell: &str,
    on_unit: bool,
    control: ControlKind,
    held: Duration,
) -> (TestServer, SeatHandle) {
    let (mut s, lina, axe) = lina_and_axe(spell);
    if on_unit {
        s.hero(lina).cast_on(ab(spell), axe);
    } else {
        s.hero(lina).cast_on(ab(spell), arena_east(400));
    }
    s.advance(200.ms());
    s.hero(axe).control(lina, control, held);
    // The control is on her before the cast point is over: nothing is paid for.
    s.advance(300.ms());
    s.observe(lina).mana.assert_eq(1083);
    s.observe(lina).ability(ab(spell)).cooldown.assert_eq(0.s());
    s.advance(2700.ms());
    (s, lina)
}

#[test]
fn a_point_cast_cut_short_by_a_stun_goes_off_once_the_stun_ends() {
    let spell = "lina_light_strike_array";
    let (s, lina) = cooldown_after_a_cut_cast(spell, false, ControlKind::Stun, 700.ms());
    // 13 s from the end of a second 0.45 s cast point, begun 0.7 s into the 3 s: 1.85 s ago.
    s.observe(lina)
        .ability(ab(spell))
        .cooldown
        .assert_in(Interval::data(
            "13 s begun 0.7 s of stun and 0.45 s of cast point after the control",
            11.0.s()..=11.4.s(),
        ));
}

#[test]
fn a_unit_cast_cut_short_by_a_stun_goes_off_once_the_stun_ends() {
    let spell = "lina_laguna_blade";
    let (s, lina) = cooldown_after_a_cut_cast(spell, true, ControlKind::Stun, 700.ms());
    s.observe(lina)
        .ability(ab(spell))
        .cooldown
        .assert_in(Interval::data(
            "70 s begun 0.7 s of stun and 0.45 s of cast point after the control",
            68.0.s()..=68.4.s(),
        ));
}

/// Cast-point spells ordered while taunted displace each other just as under a stun:
/// repeating one spell goes off once with no late OnCooldown refusal, and ordering a second
/// cast-point spell replaces the first so only the later spell goes off.
#[test]
fn casts_ordered_under_a_taunt_displace_earlier_cast_point_orders() {
    let lsa = ab("lina_light_strike_array");
    let slave = ab("lina_dragon_slave");
    let call = ab("axe_berserkers_call");

    // 1. Same cast-point spell ordered three times under taunt fires once without OnCooldown.
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .east(0)
            .level(25)
            .learn(lsa, 4)
            .learn(slave, 4),
        Seat::dire(HeroId::AXE).east(150).level(25).learn(call, 4),
    ])
    .passive()
    .build();
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(axe).cast(call);
    s.advance(600.ms());
    let mark = s.checkpoint();
    for _ in 0..3 {
        s.hero(lina).cast_on(lsa, arena_east(400));
    }
    s.advance(6.s());
    assert_eq!(
        s.events_for(lina).since(mark).casts().ability(lsa).count(),
        1
    );

    // 2. Two distinct cast-point spells ordered under taunt: only the later one goes off.
    let (mut s2, [lina2, axe2]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .east(0)
            .level(25)
            .learn(lsa, 4)
            .learn(slave, 4),
        Seat::dire(HeroId::AXE).east(150).level(25).learn(call, 4),
    ])
    .passive()
    .build();
    s2.hero(lina2).refresh_hero(true, true);
    s2.advance(100.ms());
    s2.hero(axe2).cast(call);
    s2.advance(600.ms());
    let mark2 = s2.checkpoint();
    s2.hero(lina2).cast_on(lsa, arena_east(400));
    s2.hero(lina2).cast_on(slave, arena_east(400));
    s2.advance(6.s());
    let log2 = s2.events_for(lina2);
    assert_eq!(log2.since(mark2).casts().ability(lsa).count(), 0);
    assert_eq!(log2.since(mark2).casts().ability(slave).count(), 1);
}

/// Neither a silence nor a hex leaves the order standing, as a stun does.
#[test]
fn a_cast_cut_short_by_a_silence_or_a_hex_is_not_taken_up_again() {
    for control in [ControlKind::Silence, ControlKind::Hex] {
        for (spell, on_unit) in [
            ("lina_light_strike_array", false),
            ("lina_laguna_blade", true),
        ] {
            let (s, lina) = cooldown_after_a_cut_cast(spell, on_unit, control, 700.ms());
            s.observe(lina).ability(ab(spell)).cooldown.assert_eq(0.s());
        }
    }
}

/// A root, a disarm, a mute and an ethereal form let a cast point run out.
#[test]
fn a_cast_point_runs_out_through_a_root_a_disarm_a_mute_and_an_ethereal_form() {
    for control in [
        ControlKind::Root,
        ControlKind::Disarm,
        ControlKind::Mute,
        ControlKind::Ethereal,
    ] {
        let spell = "lina_light_strike_array";
        let (mut s, lina, axe) = lina_and_axe(spell);
        s.hero(lina).cast_on(ab(spell), arena_east(400));
        s.advance(200.ms());
        s.hero(axe).control(lina, control, 700.ms());
        s.advance(1.s());
        s.observe(lina)
            .ability(ab(spell))
            .cooldown
            .assert_in(Interval::data(
                "13 s begun 0.45 s after the order, read at 1.2 s",
                12.1.s()..=12.4.s(),
            ));
    }
}

/// An Axe on its way 3000 to the east is caught by the hero at the west end of the arena.
fn walker(
    caster: SeatSpec,
    act: impl FnOnce(&mut TestServer, SeatHandle, SeatHandle),
) -> (TestServer, SeatHandle) {
    let (mut s, [foe, axe]) = TestServer::arena([
        caster.east(0).facing(EAST).level(20),
        Seat::dire(HeroId::AXE)
            .east(250)
            .facing(arena_east(1500))
            .level(20),
    ])
    .passive()
    .build();
    s.hero(axe).move_to(arena_east(1500));
    s.advance(300.ms());
    act(&mut s, foe, axe);
    (s, axe)
}

fn spell_on_a_walker(hero: HeroId, spell: &str, after: Duration) -> (TestServer, SeatHandle) {
    let (mut s, axe) = walker(Seat::rad(hero).learn(ab(spell), 1), |s, foe, axe| {
        s.hero(foe).cast_on(ab(spell), axe).until_cast();
    });
    s.advance(after);
    (s, axe)
}

#[test]
#[ignore = "pv3 RED: the walk outlives a hook; live stays 0 from (13327, 5000), ours walks on to SOFT (14035, 5000)"]
fn a_hooked_hero_forgets_where_it_was_going() {
    let hook = "pudge_meat_hook";
    let (mut s, axe) = walker(
        Seat::rad(HeroId::PUDGE).learn(ab(hook), 4),
        |s, pudge, _| {
            s.hero(pudge)
                .cast_on(ab(hook), arena_east(700))
                .until_cast();
        },
    );
    s.advance(1.s());
    // It was caught and drawn in: 360 pure damage at rank 4.
    s.observe_damage(axe).by_ability(ab(hook)).assert_eq(360);
    s.advance(2.s());
    s.observe(axe)
        .pos
        .assert_within(arena_east(79), within(3, "where the hook let it go"));
}

#[test]
fn a_swapped_hero_forgets_where_it_was_going() {
    let (s, axe) = spell_on_a_walker(HeroId::VENGEFUL_SPIRIT, "vengefulspirit_nether_swap", 2.s());
    s.observe(axe).pos.assert_within(
        arena_east(0),
        within(1, "the place of the one it changed with"),
    );
}

#[test]
#[ignore = "pv3 RED: the walk outlives Sinister Gaze; live stays 0.496 from (13508, 5000), ours walks on to SOFT (14224.93, 5000)"]
fn a_gazed_hero_forgets_where_it_was_going() {
    let gaze = "lich_sinister_gaze";
    let (mut s, axe) = spell_on_a_walker(HeroId::LICH, gaze, 500.ms());
    s.observe(axe).stunned.assert_false();
    s.advance(3.s());
    // The gaze draws it west and lets go after 1.1 s; it never goes east of where it was gazed at.
    s.observe(axe)
        .pos
        .assert_within(arena_east(260), within(1, "where the gaze let it go"));
}

#[test]
fn a_dismembered_hero_goes_on_where_it_was_going() {
    let dismember = "pudge_dismember";
    let (mut s, [pudge, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab(dismember), 1),
        Seat::dire(HeroId::AXE).east(250).facing(WEST).level(20),
    ])
    .passive()
    .build();
    // It comes within reach of its own accord, on its way past Pudge.
    s.hero(axe).move_to(arena_offset(-400, 0));
    s.hero(pudge).cast_on(ab(dismember), axe).until_cast();
    s.advance(1.s());
    s.observe(axe).stunned.assert_true();
    s.advance(6.s());
    s.observe(axe).stunned.assert_false();
    s.observe(axe)
        .pos
        .assert_within(arena_offset(-400, 0), within(1, "the end of its walk"));
}

#[test]
fn a_disrupted_hero_goes_on_where_it_was_going() {
    let spell = "shadow_demon_disruption";
    let (mut s, axe) = spell_on_a_walker(HeroId::SHADOW_DEMON, spell, 1.s());
    s.observe(axe).invulnerable.assert_true();
    s.advance(2.s());
    s.observe(axe).invulnerable.assert_false();
    s.advance(3.s());
    // Its copies crowd round the end of the walk, so it stops short of the very spot.
    s.observe(axe)
        .pos
        .assert_outside(arena_east(460), Fixed::from_int(900));
}

/// Held, banished, lifted and pushed heroes go on with the walk they were on.
#[test]
fn a_walk_goes_on_after_a_stun_a_root_a_banish_a_lift_and_a_push() {
    for (hero, spell) in [
        (HeroId::WRAITH_KING, "skeleton_king_hellfire_blast"),
        (HeroId::CRYSTAL_MAIDEN, "crystal_maiden_frostbite"),
        (
            HeroId::OBSIDIAN_DESTROYER,
            "obsidian_destroyer_astral_imprisonment",
        ),
        (HeroId::RUBICK, "rubick_telekinesis"),
        (HeroId::BEASTMASTER, "beastmaster_primal_roar"),
        (HeroId::BANE, "bane_nightmare"),
    ] {
        let (s, axe) = spell_on_a_walker(hero, spell, 9.s());
        s.observe(axe)
            .pos
            .assert_within(arena_east(1500), within(1, "the end of its walk"));
    }
    for item in [ItemId::CYCLONE, ItemId::FORCE_STAFF] {
        let (mut s, axe) = walker(Seat::rad(HeroId::LION).item(item), |s, foe, axe| {
            s.hero(foe).use_item_on(item, axe).until_cast();
        });
        s.advance(9.s());
        s.observe(axe)
            .pos
            .assert_within(arena_east(1500), within(1, "the end of its walk"));
    }
}

/// An Axe that has struck a Lion once and is still set on it, when the Lion uses `item`.
fn striker(item: &str) -> (TestServer, SeatHandle, SeatHandle) {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE).east(0).facing(EAST).level(20),
        Seat::dire(HeroId::LION)
            .east(150)
            .facing(EAST)
            .level(20)
            .item(item),
    ])
    .passive()
    .build();
    s.hero(axe).attack(lion).until_hit();
    // It struck from where it stood.
    s.observe(axe).pos.assert_eq(arena_east(0));
    (s, axe, lion)
}

#[test]
fn an_attacker_stands_while_its_target_is_in_a_cyclone() {
    let (mut s, axe, lion) = striker("item_cyclone");
    s.hero(lion).use_item_on(ItemId::CYCLONE, lion).until_cast();
    s.advance(1500.ms());
    s.observe(lion).invulnerable.assert_true();
    s.observe(axe).pos.assert_eq(arena_east(0));
}

#[test]
fn an_attacker_stands_while_its_target_is_ethereal() {
    let (mut s, axe, lion) = striker("item_ghost");
    s.hero(lion).use_item("item_ghost").until_cast();
    s.advance(1500.ms());
    s.observe(lion).ethereal.assert_true();
    s.observe(axe).pos.assert_eq(arena_east(0));
}

#[test]
fn an_attacker_out_of_range_closes_in_while_its_target_is_ethereal() {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE).east(0).facing(EAST).level(20),
        Seat::dire(HeroId::LION)
            .east(700)
            .facing(WEST)
            .level(20)
            .item("item_ghost"),
    ])
    .passive()
    .build();
    s.hero(axe).attack(lion);
    s.advance(200.ms());
    let before = s.view(axe).pos;
    s.hero(lion).use_item("item_ghost").until_cast();
    s.advance(1500.ms());
    s.observe(lion).ethereal.assert_true();
    let after = s.view(axe).pos;
    assert!(
        after.x.to_int() > before.x.to_int() + 300,
        "out-of-range attacker must keep closing in toward ethereal target instead of freezing (before={before:?}, after={after:?})"
    );
    assert!(
        after.x.to_int() <= arena_east(560).x.to_int(),
        "attacker must stop at attack reach rather than walking into touching distance (after={after:?})"
    );
}

/// Under real-game fog of war, when an attacked target turns invisible and vanishes from sight,
/// the attacker walks to the last seen position where the target vanished (live Dota 7029 and
/// DotaOSS both move Axe 150u east to Lion's vanish spot).
#[test]
fn an_attacker_walks_to_where_its_target_vanished() {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE).east(0).facing(EAST).level(20),
        Seat::dire(HeroId::LION)
            .east(150)
            .facing(EAST)
            .level(20)
            .item("item_invis_sword"),
    ])
    .passive()
    .with_fog()
    .build();
    s.hero(axe).attack(lion).until_hit();
    s.observe(axe).pos.assert_eq(arena_east(0));
    s.hero(lion).use_item("item_invis_sword").until_cast();
    s.advance(1500.ms());
    s.observe(lion).invisible.assert_true();
    s.observe(axe).pos.assert_within(
        arena_east(150),
        Interval::data(
            "attacker walks to where invisible target vanished",
            Fixed::ZERO..=Fixed::from_int(5),
        ),
    );
}

/// What a Lina 500 west of an Axe is told to do 0.3 s into a control of 1 s.
#[derive(Clone, Copy)]
enum Told {
    Cast,
    Blink,
    Walk,
}

/// Every order given to a held hero waits for the end of what holds it, and a silence or a hex
/// refuses the casts it bars.
#[test]
fn an_order_given_to_a_held_hero_is_carried_out_when_it_is_free() {
    let spell = "lina_laguna_blade";
    for (control, told, done) in [
        (ControlKind::Stun, Told::Cast, true),
        (ControlKind::Stun, Told::Blink, true),
        (ControlKind::Stun, Told::Walk, true),
        (ControlKind::Root, Told::Walk, true),
        (ControlKind::Silence, Told::Cast, false),
        (ControlKind::Hex, Told::Cast, false),
        (ControlKind::Hex, Told::Blink, false),
        (ControlKind::Mute, Told::Blink, false),
    ] {
        let (mut s, [lina, axe]) = TestServer::arena([
            Seat::rad(HeroId::LINA)
                .east(0)
                .facing(EAST)
                .level(15)
                .learn(ab(spell), 1)
                .item("item_blink"),
            Seat::dire(HeroId::AXE).east(500).facing(WEST).level(15),
        ])
        .passive()
        .build();
        s.hero(axe).control(lina, control, 1.s());
        s.advance(300.ms());
        let west = arena_offset(-400, 0);
        match told {
            Told::Cast => s.hero(lina).try_cast_on(ab(spell), axe).allow_rejected(),
            Told::Blink => s
                .hero(lina)
                .try_use_item_on("item_blink", west)
                .allow_rejected(),
            Told::Walk => s.hero(lina).try_move_to(west).allow_rejected(),
        }
        s.advance(500.ms());
        s.observe(lina).pos.assert_eq(arena_east(0));
        s.observe(lina).ability(ab(spell)).cooldown.assert_eq(0.s());
        s.observe(lina).item("item_blink").cooldown.assert_eq(0.s());
        s.advance(4.s());
        match told {
            Told::Cast if done => s
                .observe(lina)
                .ability(ab(spell))
                .cooldown
                .assert_in(Interval::data(
                    "70 s begun 0.2 s of control, five ticks at most till the first step, and 0.45 s \
                     of cast point into the 4 s",
                    66.4.s()..=66.7.s(),
                )),
            Told::Cast => s.observe(lina).ability(ab(spell)).cooldown.assert_eq(0.s()),
            Told::Blink | Told::Walk => s.observe(lina).pos.assert_within(
                if done { west } else { arena_east(0) },
                within(1, "where the order takes it, or where it stood"),
            ),
        }
    }
}
