//! What summons are by themselves (how they mend, fly and pass the Twin Gates) and what a hero that
//! steals or copies another gets of it. Every number and list was read off Dota 7.42a (build 7029).

use dotaoss_core::DOTA_TWIN_GATES;
use dotaoss_proto::{
    AbilityId as Ab, AttackTarget, HeroId, Order, RuneSet, StatusFlags, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

#[test]
#[ignore = "pv3 RED: a Plague Ward mends 30 times too fast (live act 390 -> 392 health in 10 s, 0.25 a second; dotaoss 7.5 a second, whole again after 8 s)"]
fn a_plague_ward_mends_a_quarter_of_a_point_a_second() {
    let (mut s, [veno, _]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::PLAGUE_WARD, 4),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .passive()
    .build();
    s.hero(veno)
        .cast_on(Ab::PLAGUE_WARD, arena_east(150))
        .until_cast();
    let ward = s.summoned(veno, Ab::PLAGUE_WARD, "npc_dota_venomancer_plague_ward", 0);
    let whole = s.unit_view(ward).max_hp;
    s.set_unit_hp(ward, whole - 60);
    s.advance(100.ms());
    let hurt = s.unit_view(ward).hp;
    // Control: the ward lost what it was struck for.
    assert!((whole - 61..=whole - 59).contains(&hurt));
    s.advance(10.s());
    let mended = s.unit_view(ward).hp - hurt;
    assert!((2..=3).contains(&mended), "mended {mended} in 10 s");
}

/// Whether a unit is told as one that flies.
fn flies(s: &TestServer, unit: UnitHandle) -> bool {
    s.unit_view(unit).has_status(StatusFlags::FLYING_MOVEMENT)
}

#[test]
#[ignore = "pv3 RED: Beastmaster's raptor walks (live: npc_dota_beastmaster_hawk has the flying movement capability; dotaoss: no FLYING_MOVEMENT)"]
fn beastmasters_raptor_flies() {
    let (mut s, [master, _]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .at(ARENA_WEST)
            .skills(&[(Ab::SUMMON_RAPTOR, 4), (Ab::SUMMON_RAZORBACK, 1)]),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.hero(master).cast(Ab::SUMMON_RAPTOR).until_cast();
    let raptor = s.summoned(master, Ab::SUMMON_RAPTOR, "npc_dota_beastmaster_hawk", 0);
    s.hero(master).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.wait_summons(master, Ab::SUMMON_RAZORBACK, 1)[0];
    // Control: the boar walks.
    assert_eq!([flies(&s, raptor), flies(&s, boar)], [true, false]);
}

#[test]
#[ignore = "pv3 RED: the phantom of Phantom's Embrace walks (live: npc_dota_grimstroke_ink_creature has the flying movement capability, on its way and latched; dotaoss: no FLYING_MOVEMENT)"]
fn the_phantom_of_phantoms_embrace_flies() {
    let (mut s, [grimstroke, foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::PHANTOMS_EMBRACE, 1),
        Seat::dire(HeroId::AXE).level(7).east(800),
    ])
    .passive()
    .build();
    s.hero(grimstroke)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_cast();
    let phantom = s.summoned(
        grimstroke,
        Ab::PHANTOMS_EMBRACE,
        "npc_dota_grimstroke_ink_creature",
        0,
    );
    assert!(flies(&s, phantom));
}

/// Where a unit begins its way through the southern gate.
fn at_the_gate() -> Vec2 {
    DOTA_TWIN_GATES[1].at + Vec2::from_ints(0, -170)
}

fn by_the_gate(seat: Seat) -> (TestServer, SeatHandle) {
    let (mut s, [seat]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .rule(|r| r.runes = RuneSet::NONE)
        .seats([seat.at(at_the_gate())])
        .build();
    s.start_game();
    (s, seat)
}

/// Whether `unit`, told to go through the gate it stands by, begins to.
fn passes_the_gate(s: &mut TestServer, owner: SeatHandle, unit: UnitHandle) -> bool {
    let at = DOTA_TWIN_GATES[1].at;
    let gates = &s.view_of(owner).units;
    let gate = gates
        .iter()
        .find(|unit| unit.kind == UnitKind::TwinGate && unit.pos == at)
        .expect("the gate is in sight")
        .id;
    let warp = Order::Attack {
        target: AttackTarget::Unit(gate),
    };
    let taken = s.unit(unit).at(at_the_gate()).try_order(warp).is_accepted();
    s.advance(500.ms());
    let channel = s.unit_view(unit).channel;
    taken && channel.is_some_and(|channel| channel.ability == Ab::TWIN_GATE_WARP)
}

#[test]
#[ignore = "pv3 RED: a Forged Spirit cannot use a Twin Gate (live: it channels the warp as any summon does; dotaoss: its own spell takes the place of the warp in its book)"]
fn a_forged_spirit_passes_a_twin_gate() {
    let (mut s, invoker) = by_the_gate(Seat::rad(HeroId::INVOKER).level(10).skills(&[
        (Ab::QUAS, 4),
        (Ab::EXORT, 4),
        (Ab::WEX, 1),
    ]));
    for orb in [Ab::EXORT, Ab::EXORT, Ab::QUAS, Ab::INVOKE] {
        s.hero(invoker).cast(orb);
        s.advance(100.ms());
    }
    s.hero(invoker).cast(Ab::FORGE_SPIRIT).until_cast();
    let spirit = s.wait_summons(invoker, Ab::FORGE_SPIRIT, 1)[0];
    assert!(passes_the_gate(&mut s, invoker, spirit));
}

#[test]
#[ignore = "pv3 RED: a Thunderhide cannot use a Twin Gate where a Razorback can (converted matches of build 7029 show the warp on both; dotaoss: the Thunderhide's own spell takes its place)"]
fn a_thunderhide_passes_a_twin_gate_as_a_razorback_does() {
    let (mut s, master) = by_the_gate(
        Seat::rad(HeroId::BEASTMASTER)
            .level(18)
            .scepter()
            .skills(&[(Ab::SUMMON_RAZORBACK, 1)]),
    );
    s.hero(master).cast(Ab::SUMMON_THUNDERHIDE);
    let hide = s.wait_summons(master, Ab::SUMMON_THUNDERHIDE, 1)[0];
    s.hero(master).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.wait_summons(master, Ab::SUMMON_RAZORBACK, 1)[0];
    let passes = [boar, hide].map(|unit| passes_the_gate(&mut s, master, unit));
    assert_eq!(passes, [true, true]);
}

#[test]
#[ignore = "pv3 RED: a Rubick who plays a stolen Amphibian Rhapsody has no button for its three songs (live act: Fight Song, Double Time and Good Vibrations take his first three slots, and each plays; dotaoss: his own three spells stay there)"]
fn a_rubick_who_plays_a_stolen_rhapsody_has_its_three_songs_on_the_bar() {
    let (mut s, [rubick, largo]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK).level(25).at(ARENA_WEST).skills(&[
            (Ab::SPELL_STEAL, 3),
            (Ab::TELEKINESIS, 1),
            (Ab::FADE_BOLT, 1),
        ]),
        Seat::dire(HeroId::LARGO).level(25).east(400).skills(&[
            (Ab::AMPHIBIAN_RHAPSODY, 1),
            (Ab::CATCHY_LICK, 1),
            (Ab::FROGSTOMP, 1),
            (Ab::CROAK_OF_GENIUS, 1),
        ]),
    ])
    .passive()
    .build();
    let playing = [
        Ab::LARGO_SONG_FIGHT_SONG,
        Ab::LARGO_SONG_DOUBLE_TIME,
        Ab::LARGO_SONG_GOOD_VIBRATIONS,
        Ab::AMPHIBIAN_RHAPSODY,
    ];
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY);
    s.advance(500.ms());
    // Control: Largo himself has the three songs in the places of his spells.
    assert_eq!(s.view(largo).ability_bar()[..4], playing);
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, largo).until_cast();
    s.advance(1.s());
    s.hero(rubick).cast(Ab::AMPHIBIAN_RHAPSODY);
    s.advance(500.ms());
    assert_eq!(s.view(rubick).ability_bar()[..4], playing);
}

#[test]
#[ignore = "pv3 RED: a Morphling in another's form has no button for that hero's castable innate (live: slot 4 of an Earth Spirit's form is Stone Caller; dotaoss leaves it out)"]
fn a_morphling_in_the_form_of_earth_spirit_has_stone_caller() {
    let (mut s, [morphling, spirit]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(25)
            .at(ARENA_WEST)
            .learn(Ab::MORPH, 3),
        Seat::dire(HeroId::EARTH_SPIRIT)
            .level(25)
            .east(400)
            .skills(&[
                (Ab::BOULDER_SMASH, 1),
                (Ab::ROLLING_BOULDER, 1),
                (Ab::GEOMAGNETIC_GRIP, 1),
            ]),
    ])
    .passive()
    .build();
    s.hero(morphling).cast_on(Ab::MORPH, spirit).until_cast();
    s.advance(1.s());
    let bar = s.view(morphling).ability_bar();
    // Live 7029: smash, boulder, grip, Stone Caller, then the way back.
    assert_eq!(
        bar[..4],
        [
            Ab::BOULDER_SMASH,
            Ab::ROLLING_BOULDER,
            Ab::GEOMAGNETIC_GRIP,
            Ab::STONE_CALLER,
        ]
    );
}
