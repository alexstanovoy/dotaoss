//! What summons are by themselves (how they mend, fly and pass the Twin Gates) and what a hero that
//! steals or copies another gets of it. Every number and list was read off Dota 7.42a (build 7029).

use dotaoss_core::DOTA_TWIN_GATES;
use dotaoss_proto::{
    AbilityId as Ab, AttackTarget, HeroId, Order, RuneSet, StatusFlags, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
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
    let action = s.unit_view(unit).action;
    taken
        && action.is_some_and(|action| {
            action.phase == dotaoss_proto::ActionPhase::Channel
                && action.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::TWIN_GATE_WARP))
        })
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

#[test]
#[ignore = "pv3 RED: AI-only summons project owner control and accept player orders (live 7029: IsControllableByAnyPlayer=false or IsCommandRestricted=true/IsUnselectable=true; dotaoss: controllable_by=None and server accepts Move/Attack)"]
fn ai_only_summons_project_no_player_control_and_refuse_orders() {
    use dotaoss_proto::{ItemId, NavTarget, RejectReason};

    let move_west = Order::Move {
        target: NavTarget::Pos(arena_east(-500)),
    };

    // Controls: Furion Treant accepts player Move; Venomancer Plague Ward accepts player Attack.
    {
        let (mut s, [np, _foe]) = TestServer::arena([
            Seat::rad(HeroId::FURION)
                .level(7)
                .at(ARENA_WEST)
                .learn(Ab::FORCE_OF_NATURE, 4),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        s.plant_tree(np, arena_east(200));
        s.hero(np)
            .cast_on(Ab::FORCE_OF_NATURE, arena_east(200))
            .until_cast();
        let treant = s.wait_summons(np, Ab::FORCE_OF_NATURE, 1)[0];
        assert_ne!(s.unit_view(treant).controllable_by(), Some(0));
        s.unit(treant).try_order(move_west).expect_accepted();
    }
    {
        let (mut s, [veno, _axe, sven]) = TestServer::arena([
            Seat::rad(HeroId::VENOMANCER)
                .level(7)
                .at(ARENA_WEST)
                .learn(Ab::PLAGUE_WARD, 4),
            Seat::dire(HeroId::AXE).east(350),
            Seat::dire(HeroId::SVEN).offset(350, 220),
        ])
        .passive()
        .build();
        s.hero(veno)
            .cast_on(Ab::PLAGUE_WARD, arena_east(150))
            .until_cast();
        let ward = s.summoned(veno, Ab::PLAGUE_WARD, "npc_dota_venomancer_plague_ward", 0);
        let sven_id = s.entity_of(veno, sven).expect("sven visible");
        assert_ne!(s.unit_view(ward).controllable_by(), Some(0));
        s.unit(ward)
            .try_order(Order::Attack {
                target: AttackTarget::Unit(sven_id),
            })
            .expect_accepted();
    }

    let mut bad: Vec<&'static str> = Vec::new();
    let mut check_ai_only = |label: &'static str,
                             s: &mut TestServer,
                             owner: SeatHandle,
                             unit: UnitHandle,
                             order: Order| {
        let view = s.unit_view(unit);
        let ctrl_mask = view.controllable_by();
        let res = s.server_admission(owner, Some(view.id), order, dotaoss_proto::QueueMode::Now);
        if ctrl_mask != Some(0) || res != Err(RejectReason::NotYourUnit) {
            bad.push(label);
        }
    };

    // 1. Undying Tombstone zombie (live 7029: IsControllableByAnyPlayer=false).
    {
        let (mut s, [undying, _foe]) = TestServer::arena([
            Seat::rad(HeroId::UNDYING)
                .level(7)
                .at(ARENA_WEST)
                .learn(Ab::TOMBSTONE, 4),
            Seat::dire(HeroId::AXE).east(300),
        ])
        .passive()
        .build();
        s.hero(undying)
            .cast_on(Ab::TOMBSTONE, arena_east(150))
            .until_cast();
        s.advance(1.5.s());
        let zombie = s.summoned_by_template(undying, "npc_dota_unit_undying_zombie", 0);
        check_ai_only("undying_zombie", &mut s, undying, zombie, move_west);
    }

    // 2. Wraith King Bone Guard skeleton (live 7029: IsCommandRestricted=true).
    {
        let (mut s, [wk, foe, victim]) = TestServer::arena([
            Seat::rad(HeroId::WRAITH_KING)
                .level(25)
                .at(ARENA_WEST)
                .learn(Ab::BONE_GUARD, 4)
                .item(ItemId::DAGON_5),
            Seat::dire(HeroId::AXE).east(450),
            Seat::dire(HeroId::CRYSTAL_MAIDEN).offset(0, 140).level(1),
        ])
        .passive()
        .build();
        s.hero(wk).use_item_on(ItemId::DAGON_5, victim).until_cast();
        s.advance(200.ms());
        s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
        let skel = s.summoned_by_template(wk, "npc_dota_wraith_king_skeleton_warrior", 0);
        let foe_id = s.entity_of(wk, foe).expect("foe visible");
        check_ai_only(
            "wk_skeleton",
            &mut s,
            wk,
            skel,
            Order::Attack {
                target: AttackTarget::Unit(foe_id),
            },
        );
    }

    // 3. Clinkz Skeleton Archer (live 7029: IsCommandRestricted=true).
    {
        let (mut s, [clinkz, foe]) = TestServer::arena([
            Seat::rad(HeroId::CLINKZ)
                .level(18)
                .at(ARENA_WEST)
                .learn(Ab::SKELETON_WALK, 3),
            Seat::dire(HeroId::AXE).east(400),
        ])
        .passive()
        .build();
        s.hero(clinkz).cast(Ab::SKELETON_WALK).until_cast();
        s.advance(800.ms());
        s.hero(clinkz).attack(foe).until_hit_on(foe);
        s.hero(clinkz).stop();
        let archer = s.summoned_by_template(clinkz, "npc_dota_clinkz_skeleton_archer", 0);
        let foe_id = s.entity_of(clinkz, foe).expect("foe visible");
        check_ai_only(
            "clinkz_skeleton_archer",
            &mut s,
            clinkz,
            archer,
            Order::Attack {
                target: AttackTarget::Unit(foe_id),
            },
        );
    }

    // 4. Weaver The Swarm beetle (live 7029: IsControllableByAnyPlayer=false).
    {
        let (mut s, [weaver, _foe]) = TestServer::arena([
            Seat::rad(HeroId::WEAVER)
                .level(7)
                .at(ARENA_WEST)
                .learn(Ab::THE_SWARM, 4),
            Seat::dire(HeroId::AXE).east(300),
        ])
        .passive()
        .build();
        s.hero(weaver)
            .cast_on(Ab::THE_SWARM, arena_east(300))
            .until_cast();
        s.advance(600.ms());
        let beetle = s.wait_summons(weaver, Ab::THE_SWARM, 1)[0];
        check_ai_only("weaver_swarm", &mut s, weaver, beetle, move_west);
    }

    // 5. Grimstroke Phantom's Embrace (live 7029: IsControllableByAnyPlayer=false).
    {
        let (mut s, [gs, foe]) = TestServer::arena([
            Seat::rad(HeroId::GRIMSTROKE)
                .level(7)
                .at(ARENA_WEST)
                .learn(Ab::PHANTOMS_EMBRACE, 4),
            Seat::dire(HeroId::AXE).east(500),
        ])
        .passive()
        .build();
        s.hero(gs).cast_on(Ab::PHANTOMS_EMBRACE, foe).until_cast();
        let phantom = s.summoned_by_template(gs, "npc_dota_grimstroke_ink_creature", 0);
        check_ai_only("grimstroke_phantom", &mut s, gs, phantom, move_west);
    }

    // 6. Lich Ice Spire (live 7029: IsControllableByAnyPlayer=false).
    {
        let (mut s, [lich, _foe]) = TestServer::arena([
            Seat::rad(HeroId::LICH).level(7).at(ARENA_WEST).shard(),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        s.hero(lich)
            .cast_on(Ab::ICE_SPIRE, arena_east(250))
            .until_cast();
        let spire = s.summoned_by_template(lich, "npc_dota_lich_ice_spire", 0);
        check_ai_only("lich_ice_spire", &mut s, lich, spire, move_west);
    }

    // Control (uncontrollable via owner=None): Terrorblade Reflection already refuses orders.
    {
        let (mut s, [tb, _foe]) = TestServer::arena([
            Seat::rad(HeroId::TERRORBLADE)
                .level(7)
                .at(ARENA_WEST)
                .learn(Ab::REFLECTION, 4),
            Seat::dire(HeroId::AXE).east(300),
        ])
        .passive()
        .build();
        s.hero(tb)
            .cast_on(Ab::REFLECTION, arena_east(300))
            .until_cast();
        let refl = s.wait_spawn(tb, "Reflection illusion", |u| {
            u.is_illusion && u.hero == Some(HeroId::AXE)
        });
        let view = s.unit_view(refl);
        assert!(view.owner.is_none() || view.controllable_by() == Some(0));
        assert_eq!(
            s.server_admission(tb, Some(view.id), move_west, dotaoss_proto::QueueMode::Now),
            Err(RejectReason::NotYourUnit)
        );
    }

    // 8. Beastmaster Hawk / Raptor (live 7029: IsControllableByAnyPlayer=false).
    {
        let (mut s, [bm, _foe]) = TestServer::arena([
            Seat::rad(HeroId::BEASTMASTER)
                .level(7)
                .at(ARENA_WEST)
                .learn(Ab::SUMMON_RAPTOR, 4),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        s.hero(bm).cast(Ab::SUMMON_RAPTOR).until_cast();
        let hawk = s.summoned_by_template(bm, "npc_dota_beastmaster_hawk", 0);
        check_ai_only("beastmaster_hawk", &mut s, bm, hawk, move_west);
    }

    // 9. Warlock Shard Upheaval minor imp (live 7029: IsControllableByAnyPlayer=false).
    {
        let (mut s, [wl, _foe]) = TestServer::arena([
            Seat::rad(HeroId::WARLOCK)
                .level(10)
                .at(ARENA_WEST)
                .learn(Ab::UPHEAVAL, 4)
                .shard(),
            Seat::dire(HeroId::AXE).east(500),
        ])
        .passive()
        .build();
        s.hero(wl)
            .cast_on(Ab::UPHEAVAL, arena_east(250))
            .until_cast();
        s.advance(2.5.s());
        let imp = s.summoned_by_template(wl, "npc_dota_warlock_minor_imp", 0);
        check_ai_only("warlock_minor_imp", &mut s, wl, imp, move_west);
    }

    assert_eq!(
        bad,
        Vec::<&str>::new(),
        "AI-only summons must project controllable_by=Some(0) and refuse player orders with NotYourUnit"
    );
}

// =============================================================================
// Creep-Hero (`Spirit Bear` = RealHero, `Warlock Golem` = ConsideredHero) REDs
// =============================================================================

fn summon_spirit_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold();
    bear
}

fn summon_warlock_golem(s: &mut TestServer, warlock: SeatHandle, at: Vec2) -> UnitHandle {
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, at)
        .until_cast();
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).hold();
    golem
}

fn give_bear_item(
    s: &mut TestServer,
    druid: SeatHandle,
    bear: UnitHandle,
    it: impl dotaoss_testkit::IntoItem,
) {
    let saved = s.unit_view(bear).pos;
    let beside = s.view(druid).pos + Vec2::from_ints(80, 0);
    s.unit(bear).at(beside).hold();
    s.hero(druid).item(it).put_item(it, bear);
    s.unit(bear).at(saved).hold();
}

/// Parity contract (code audit): Battle Fury cleave off Spirit Bear deals 60% hero-tier cleave (same as off a hero),
/// not 40% creep-tier cleave (`strike.rs:2408` checks `UnitKind::Hero` instead of `is_real_hero`).
#[test]
#[ignore = "pv3 RED: R4-006 Battle Fury cleave off Spirit Bear uses 40% creep tier instead of 60% hero tier (strike.rs:2408)"]
fn battle_fury_cleave_off_spirit_bear_uses_hero_tier_60_percent() {
    let (mut s, [sven, ld, bys]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .item("item_bfury")
            .item("item_relic")
            .item("item_relic"),
        Seat::dire(HeroId::LONE_DRUID).level(7).east(1200),
        Seat::dire(HeroId::AXE)
            .level(15)
            .east(260)
            .item("item_heart"),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    s.unit(bear).at(arena_east(120)).hold();
    let creep = s.spawn_demo_melee_creep(sven, dotaoss_proto::Team::Dire, arena_east(120));
    s.unit(creep).at(arena_east(800)).hold();
    s.advance(100.ms());

    // Measure cleave off Spirit Bear onto bystander at east(260) via damage events (no regen confound).
    let m_bear = s.checkpoint();
    s.hero(sven).attack(bear).until_hit_on(bear);
    s.hero(sven).stop();
    s.advance(100.ms());
    let cleave_bear = s
        .events_for(bys)
        .since(m_bear)
        .damaged(bys)
        .by_item("item_bfury")
        .total();
    assert!(cleave_bear > 0, "control: cleave off Spirit Bear must land");

    // Move Bear out, bring melee creep to east(120), measure 40% creep-tier cleave.
    s.unit(bear).at(arena_east(1200)).hold();
    s.unit(creep).at(arena_east(120)).hold();
    s.advance(100.ms());
    let m_creep = s.checkpoint();
    s.hero(sven).attack(creep).until_hit_on(creep);
    s.hero(sven).stop();
    s.advance(100.ms());
    let cleave_creep = s
        .events_for(bys)
        .since(m_creep)
        .damaged(bys)
        .by_item("item_bfury")
        .total();
    assert!(cleave_creep > 0, "control: cleave off creep must land");

    // Expected parity: 60% hero cleave / 40% creep cleave = ~1.45x (dotaoss uses 40% for both -> ~0.96x).
    assert!(
        cleave_bear * 100 >= cleave_creep * 135,
        "Battle Fury cleave off Spirit Bear must use 60% hero tier (~1.45x creep), got bear={cleave_bear} vs creep={cleave_creep}"
    );
}

/// Parity contract (code audit): attack lifesteal off Spirit Bear and Warlock Golem heals at 100% hero rate (25% with
/// Satanic), not 60% creep penalty (15%) (`strike.rs:2479` checks `UnitKind::Hero`).
#[test]
#[ignore = "pv3 RED: R4-007 attack lifesteal off Spirit Bear and Warlock Golem uses 60% creep rate instead of 100% hero rate (strike.rs:2479)"]
fn attack_lifesteal_off_spirit_bear_and_warlock_golem_uses_hero_rate() {
    use dotaoss_proto::ControlKind;
    use dotaoss_testkit::arena_offset;

    let (mut s, [sven, ld, wl]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .item("item_satanic")
            .item("item_relic")
            .item("item_relic"),
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .at(arena_offset(1100, -150)),
        Seat::dire(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1)
            .at(arena_offset(1100, 150)),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    let golem = summon_warlock_golem(&mut s, wl, arena_offset(900, 150));
    // Disarm both summons (and Break Golem's Permanent Immolation) so neither damages Sven while
    // lifesteal heal is measured.
    s.hero(sven).control(bear, ControlKind::Disarm, 20.s());
    s.hero(sven).control(golem, ControlKind::Disarm, 20.s());
    s.hero(sven).control(golem, ControlKind::Break, 20.s());
    s.unit(bear).at(arena_east(120)).hold();
    s.advance(100.ms());

    // 1. Spirit Bear: 25% lifesteal (hero rate).
    s.set_hp(sven, 500);
    s.advance(66.ms());
    let hp0 = s.view(sven).hp;
    let bear_hp0 = s.unit_view(bear).hp;
    s.hero(sven).attack(bear).until_hit_on(bear);
    s.hero(sven).stop();
    let dmg_bear = bear_hp0 - s.unit_view(bear).hp;
    let heal_bear = s.view(sven).hp - hp0;
    assert!(
        dmg_bear >= 150,
        "control: hit on Spirit Bear dealt {dmg_bear}"
    );
    assert!(
        heal_bear * 100 >= dmg_bear * 22,
        "Satanic lifesteal off Spirit Bear must use 100% hero rate (~25%), got heal={heal_bear} / dmg={dmg_bear}"
    );

    // 2. Warlock Golem: 25% lifesteal (considered-hero rate).
    s.unit(bear).at(arena_offset(1100, -150)).hold();
    s.unit(golem).at(arena_east(120)).hold();
    s.set_hp(sven, 500);
    s.advance(66.ms());
    let hp1 = s.view(sven).hp;
    let golem_hp0 = s.unit_view(golem).hp;
    s.hero(sven).attack(golem).until_hit_on(golem);
    s.hero(sven).stop();
    let dmg_golem = golem_hp0 - s.unit_view(golem).hp;
    let heal_golem = s.view(sven).hp - hp1;
    assert!(
        dmg_golem >= 150,
        "control: hit on Warlock Golem dealt {dmg_golem}"
    );
    assert!(
        heal_golem * 100 >= dmg_golem * 22,
        "Satanic lifesteal off Warlock Golem must use 100% hero rate (~25%), got heal={heal_golem} / dmg={dmg_golem}"
    );
}

/// Parity contract (code audit): Gnoll Assassin Envenomed Weapon lasts 2.0s (hero duration) on Spirit Bear, not 20.0s
/// creep duration (`strike.rs:2755` checks `UnitKind::Hero`).
#[test]
#[ignore = "pv3 RED: R4-008 Gnoll Assassin Envenomed Weapon lasts 20s creep duration instead of 2s hero duration on Spirit Bear (strike.rs:2755)"]
fn gnoll_envenomed_weapon_lasts_hero_duration_2s_on_spirit_bear() {
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::EffectId as Ef;

    let (mut s, [ld, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    s.unit(bear).at(arena_east(250)).hold();
    let gnoll = s.spawn_demo_neutral_at(ld, NeutralKind::GnollAssassin, arena_east(420));
    s.unit(gnoll).hold();
    s.advance(100.ms());

    // Control: Gnoll poisons Spirit Bear on hit, then is disarmed so it cannot refresh the debuff.
    s.unit(gnoll).attack(bear).until_hit_on(bear);
    s.unit(gnoll)
        .control(gnoll, dotaoss_proto::ControlKind::Disarm, 5.s())
        .hold();
    let poison = Ef(27); // modifier_gnoll_assassin_envenomed_weapon_poison
    assert!(
        s.unit_view(bear).has_effect(poison),
        "control: Gnoll attack must apply Envenomed Weapon poison to Spirit Bear"
    );

    // After 2.8s (> 2.0s hero duration, << 20.0s creep duration), poison must have expired on Bear.
    s.advance(2.8.s());
    assert!(
        !s.unit_view(bear).has_effect(poison),
        "Envenomed Weapon must expire after 2.0s hero duration on Spirit Bear (dotaoss uses 20s)"
    );
}

/// Parity contract (code audit): Lotus Orb Echo Shell and Linken's Sphere transfer target both allied Spirit Bear and
/// allied Warlock Golem (`item_runtime/spell_shields.rs:31` checks `!self.is_hero(on)`).
#[test]
#[ignore = "pv3 RED: R4-009 Lotus Orb and Linken's Sphere transfer reject allied Spirit Bear and Warlock Golem (spell_shields.rs:31)"]
fn lotus_orb_and_linkens_sphere_transfer_to_allied_bear_and_golem() {
    use dotaoss_proto::EffectId as Ef;

    let (mut s, [axe, ld, wl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .item("item_lotus_orb")
            .item("item_sphere"),
        Seat::rad(HeroId::LONE_DRUID).level(7).east(150),
        Seat::rad(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1)
            .east(250),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    let golem = summon_warlock_golem(&mut s, wl, arena_east(220));
    s.unit(bear).at(arena_east(120)).hold();
    s.advance(100.ms());

    s.hero(axe)
        .try_use_item_on("item_lotus_orb", bear)
        .allow_rejected();
    s.advance(150.ms());
    s.hero(axe)
        .try_use_item_on("item_sphere", bear)
        .allow_rejected();
    s.advance(150.ms());
    assert!(
        s.unit_view(bear).has_effect(Ef::LOTUS_ORB_ACTIVE),
        "Lotus Orb Echo Shell must apply to allied Spirit Bear"
    );
    assert!(
        s.unit_view(bear).has_effect(Ef::SPHERE_TARGET),
        "Linken's Sphere transfer must apply to allied Spirit Bear"
    );

    s.hero(axe).refresh_hero(true, true);
    s.hero(axe)
        .try_use_item_on("item_lotus_orb", golem)
        .allow_rejected();
    s.advance(150.ms());
    s.hero(axe)
        .try_use_item_on("item_sphere", golem)
        .allow_rejected();
    s.advance(150.ms());
    assert!(
        s.unit_view(golem).has_effect(Ef::LOTUS_ORB_ACTIVE),
        "Lotus Orb Echo Shell must apply to allied Warlock Golem"
    );
    assert!(
        s.unit_view(golem).has_effect(Ef::SPHERE_TARGET),
        "Linken's Sphere transfer must apply to allied Warlock Golem"
    );
}

/// Parity contract (code audit): Spirit Vessel / Urn carried by Spirit Bear gains 2 death charges when a nearby enemy
/// hero dies (`item_runtime/charges.rs:198` checks `!self.is_non_illusion_hero(holder)`).
#[test]
#[ignore = "pv3 RED: R4-010 Spirit Vessel carried by Spirit Bear gains 0 death charges on enemy hero death (charges.rs:198)"]
fn spirit_vessel_carried_by_spirit_bear_gains_death_charges() {
    use dotaoss_testkit::item;

    let (mut s, [ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7),
        Seat::dire(HeroId::LINA).level(1).east(300),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    give_bear_item(&mut s, ld, bear, "item_spirit_vessel");
    s.unit(bear).at(arena_east(220)).hold();
    s.advance(100.ms());

    let sv = item("item_spirit_vessel");
    assert_eq!(
        s.unit_view(bear).item(sv).charges,
        Some(0),
        "control: Spirit Vessel starts with 0 charges on Bear"
    );
    s.hero(foe).suicide();
    s.advance(200.ms());
    assert_eq!(
        s.unit_view(bear).item(sv).charges,
        Some(2),
        "Spirit Vessel carried by Spirit Bear must gain 2 charges on nearby enemy hero death"
    );
}

/// Parity contract (code audit): Consecrated Wraps carried by Spirit Bear triggers its auto-barrier on enemy hero
/// damage (`item_runtime/charges.rs:277` checks `!self.is_non_illusion_hero(blow.target)`).
#[test]
#[ignore = "pv3 RED: R4-011 Consecrated Wraps carried by Spirit Bear never triggers auto-barrier on enemy hero damage (charges.rs:277)"]
fn consecrated_wraps_carried_by_spirit_bear_triggers_barrier_on_hero_damage() {
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_testkit::item;

    let (mut s, [ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7),
        Seat::dire(HeroId::LINA).level(1).east(400),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    give_bear_item(&mut s, ld, bear, "item_consecrated_wraps");
    s.unit(bear).at(arena_east(200)).hold();
    s.advance(100.ms());

    let cw = item("item_consecrated_wraps");
    assert_eq!(
        s.unit_view(bear).item(cw).charges,
        Some(3),
        "control: Consecrated Wraps starts with 3 charges on Bear"
    );
    s.hero(foe).attack(bear).until_hit_on(bear);
    s.hero(foe).stop();
    s.advance(100.ms());
    assert!(
        s.unit_view(bear).has_effect(Ef::CONSECRATED_WRAPS_BARRIER),
        "Consecrated Wraps on Spirit Bear must trigger auto-barrier on enemy hero damage"
    );
}

/// Parity contract (code audit): a ground Essence Distiller bottle latches onto an enemy Spirit Bear within 450u
/// (`item_runtime/charges.rs:372` checks `!self.is_non_illusion_hero(other)`).
#[test]
#[ignore = "pv3 RED: R4-012 ground Essence Distiller bottle never latches onto enemy Spirit Bear (charges.rs:372)"]
fn ground_essence_distiller_latches_onto_enemy_spirit_bear() {
    use dotaoss_proto::EffectId as Ef;

    let (mut s, [mars, ld, sac]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_essence_distiller"),
        Seat::dire(HeroId::LONE_DRUID).level(7).east(1400),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    s.unit(bear).at(arena_east(420)).hold();
    // Charge Mars's Essence Distiller via enemy hero death.
    s.hero(sac).suicide();
    s.advance(200.ms());
    assert_eq!(
        s.view(mars)
            .item(dotaoss_testkit::item("item_essence_distiller"))
            .charges,
        Some(2),
        "control: Essence Distiller gained 2 charges"
    );

    s.hero(mars)
        .use_item_on("item_essence_distiller", arena_east(350))
        .until_cast();
    s.advance(500.ms());
    assert!(
        s.unit_view(bear).has_effect(Ef::ESSENCE_DISTILLER_DAMAGE),
        "ground Essence Distiller bottle must latch onto enemy Spirit Bear within 450u"
    );
}

/// Parity contract (code audit): Moon Shard can be consumed onto an allied Spirit Bear independently of Lone Druid
/// (`item_runtime/active.rs:115` checks `!self.is_non_illusion_hero(on)`).
#[test]
#[ignore = "pv3 RED: R4-013 Moon Shard cannot be consumed onto allied Spirit Bear (active.rs:115)"]
fn moon_shard_can_be_consumed_onto_allied_spirit_bear() {
    let (mut s, [axe, ld, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10).item("item_moon_shard"),
        Seat::rad(HeroId::LONE_DRUID).level(7).east(150),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    s.unit(bear).at(arena_east(120)).hold();
    s.advance(100.ms());

    let as_before = s.unit_view(bear).attack_speed;
    let ld_as_before = s.view(ld).attack_speed;
    s.hero(axe)
        .try_use_item_on("item_moon_shard", bear)
        .allow_rejected();
    s.advance(200.ms());
    assert!(
        s.unit_view(bear).attack_speed >= as_before + dotaoss_proto::Fixed::from_int(50),
        "consuming Moon Shard onto allied Spirit Bear must grant Bear +60 AS (before={as_before}, after={})",
        s.unit_view(bear).attack_speed
    );
    assert_eq!(
        s.view(ld).attack_speed,
        ld_as_before,
        "consuming Moon Shard onto Spirit Bear must not transfer AS to Lone Druid"
    );
}

/// Live 7029: Conjurer's Catalyst deals 80 hero-tier magical damage when overloaded on Spirit Bear
/// (same as a hero, not 20 creep-tier) (`item_runtime/neutral.rs:2133` checks `self.is_hero`).
#[test]
#[ignore = "pv3 RED: R4-014 Conjurer's Catalyst deals 20 creep-tier damage instead of 80 hero-tier when overloaded on Spirit Bear (neutral.rs:2133)"]
fn conjurers_catalyst_deals_hero_tier_80_damage_to_spirit_bear() {
    use dotaoss_testkit::Interval;

    let (mut s, [zeus, ld, bys]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS)
            .level(10)
            .item("item_dagon")
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(HeroId::LONE_DRUID).level(7).east(1400),
        Seat::dire(HeroId::PUDGE).east(420).item("item_heart"),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    s.unit(bear).at(arena_east(250)).hold();
    s.advance(100.ms());

    // Dagon 1 (400 raw -> ~300 post-MR > 150 threshold) on Bear triggers 1 Catalyst blast on Pudge at 170u.
    let m = s.checkpoint();
    s.hero(zeus).use_item_on("item_dagon", bear).until_cast();
    s.advance(300.ms());
    // Live 7029: hero-tier 80 * 0.73 = ~58 (creep-tier 20 * 0.73 = ~15 in dotaoss).
    s.observe_damage_since(m, bys)
        .by_item("item_conjurers_catalyst")
        .assert_in(Interval::data(
            "Conjurer's Catalyst hero-tier 80 raw (~58 post-MR on Pudge)",
            50..=65,
        ));
}

/// Parity contract (code audit): Phylactery carried by Spirit Bear procs when Spirit Bear casts Shard Fetch onto an
/// enemy hero (`item_runtime/attacks.rs:565` checks `!self.is_non_illusion_hero(caster)`).
#[test]
#[ignore = "pv3 RED: R4-015 Phylactery carried by Spirit Bear fails to proc on Shard Fetch (item_runtime/attacks.rs:565)"]
fn phylactery_carried_by_spirit_bear_procs_on_shard_fetch() {
    let (mut s, [ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(10).shard(),
        Seat::dire(HeroId::LINA).level(1).east(300),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    s.unit(bear).shard();
    give_bear_item(&mut s, ld, bear, "item_phylactery");
    s.unit(bear).at(arena_east(180)).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m, foe)
        .by_item("item_phylactery")
        .assert_in(dotaoss_testkit::Interval::data(
            "Phylactery bonus magic damage on Bear Shard Fetch",
            80..=160,
        ));
    s.observe(bear)
        .item("item_phylactery")
        .cooldown
        .assert_in(dotaoss_testkit::Interval::data(
            "Phylactery cooldown after Bear Shard Fetch",
            3.s()..=12.s(),
        ));
}

/// Parity contract (code audit): Spirit Vessel and Urn of Shadows can target both enemy/allied Spirit Bear and
/// Warlock Golem (`item_runtime.rs:102` checks `UnitTargets::HERO && !self.is_hero(on)`).
#[test]
#[ignore = "pv3 RED: R4-016 Spirit Vessel and Urn reject Spirit Bear and Warlock Golem targets (item_runtime.rs:102)"]
fn spirit_vessel_and_urn_can_target_spirit_bear_and_warlock_golem() {
    use dotaoss_proto::EffectId as Ef;

    let (mut s, [axe, ld, wl, sac]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10).item("item_spirit_vessel"),
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .at(dotaoss_testkit::arena_offset(1100, -150)),
        Seat::dire(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1)
            .at(dotaoss_testkit::arena_offset(1100, 150)),
        Seat::dire(HeroId::LINA).level(1).east(300),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    let golem = summon_warlock_golem(&mut s, wl, arena_east(360));
    s.unit(bear).at(arena_east(260)).hold();
    s.hero(sac).suicide();
    s.advance(200.ms());

    s.hero(axe)
        .try_use_item_on("item_spirit_vessel", bear)
        .allow_rejected();
    s.advance(500.ms());
    assert!(
        s.unit_view(bear).has_effect(Ef::SPIRIT_VESSEL_DAMAGE),
        "Spirit Vessel must target and debuff enemy Spirit Bear"
    );

    s.hero(axe).refresh_hero(true, true);
    s.hero(axe)
        .try_use_item_on("item_spirit_vessel", golem)
        .allow_rejected();
    s.advance(500.ms());
    assert!(
        s.unit_view(golem).has_effect(Ef::SPIRIT_VESSEL_DAMAGE),
        "Spirit Vessel must target and debuff enemy Warlock Golem"
    );
}

/// Live 7029: Skypiercer Riposte accelerates its cooldown at 2.25x within 500u of an enemy Spirit
/// Bear or Warlock Golem (`gear_clock.rs:496` checks `UnitKind::Hero`).
#[test]
#[ignore = "pv3 RED: R4-017 Skypiercer Riposte ignores nearby enemy Spirit Bear and Warlock Golem for 2.25x CD acceleration (gear_clock.rs:496)"]
fn skypiercer_riposte_accelerates_cd_near_enemy_spirit_bear_and_golem() {
    use dotaoss_testkit::{Interval, arena_offset};

    let (mut s, [axe, ld, wl, dummy]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10).item("item_skypiercer"),
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .at(arena_offset(1000, -200)),
        Seat::dire(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1)
            .at(arena_offset(1000, 200)),
        Seat::dire(HeroId::LINA).level(1).east(300),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    let golem = summon_warlock_golem(&mut s, wl, arena_offset(950, 200));
    s.unit(bear).at(arena_east(250)).hold();
    s.advance(100.ms());

    // 1. Spirit Bear: trigger 15s Skypiercer CD on dummy, then move dummy >1000u away leaving only Bear within 500u.
    s.hero(axe)
        .use_item_on("item_skypiercer", dummy)
        .until_cast();
    s.hero(dummy).at(arena_offset(1050, 0)).hold();
    s.advance(4.0.s());
    // At 2.25x over 4.0s -> 9.0s elapsed -> ~6.0s left (at 1.0x -> ~11.0s left in dotaoss).
    s.observe(axe)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "Skypiercer 2.25x Riposte near enemy Spirit Bear (~6s left after 4s)",
            5.0.s()..=7.5.s(),
        ));

    // 2. Warlock Golem: move Bear out, place Golem at 250u, refresh Skypiercer, repeat check.
    s.unit(bear).at(arena_offset(1000, -200)).hold();
    s.unit(golem).at(arena_east(250)).hold();
    s.hero(dummy).at(arena_east(300)).hold();
    s.hero(axe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(axe)
        .use_item_on("item_skypiercer", dummy)
        .until_cast();
    s.hero(dummy).at(arena_offset(1050, 0)).hold();
    s.advance(4.0.s());
    s.observe(axe)
        .item("item_skypiercer")
        .cooldown
        .assert_in(Interval::data(
            "Skypiercer 2.25x Riposte near enemy Warlock Golem (~6s left after 4s)",
            5.0.s()..=7.5.s(),
        ));
}

/// Parity contract (code audit): Courier `transfer_items_to_other_player` delivers shareable items to an allied
/// Spirit Bear (`courier.rs:286` checks `UnitKind::Hero`).
#[test]
#[ignore = "pv3 RED: R4-018 courier transfer-to-ally rejects allied Spirit Bear (courier.rs:286)"]
fn courier_transfer_items_to_other_player_accepts_allied_spirit_bear() {
    use dotaoss_core::DOTA_ID;
    use dotaoss_proto::{ItemId, PutTarget};

    let (mut s, [sven, ld, _foe]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::SVEN)
                .level(10)
                .at(Vec2::from_ints(5000, 5000)),
            Seat::rad(HeroId::LONE_DRUID)
                .level(7)
                .at(Vec2::from_ints(6200, 5000)),
            Seat::dire(HeroId::AXE)
                .level(10)
                .at(Vec2::from_ints(8000, 5000)),
        ])
        .build();
    let bear = summon_spirit_bear(&mut s, ld);
    s.unit(bear).at(Vec2::from_ints(6000, 5000)).hold();
    let cour = s.courier_unit(sven);
    s.hero(sven).item(ItemId::OBSERVER_WARD);
    s.unit(cour).at(Vec2::from_ints(5060, 5000));
    s.advance(100.ms());
    let slot = s
        .view(sven)
        .slot_of(ItemId::OBSERVER_WARD)
        .expect("ward slot");
    s.hero(sven).order(Order::Put {
        slot,
        target: PutTarget::Unit(cour.id()),
    });
    s.wait_until(2.s(), "courier receives ward", |srv| {
        srv.unit_view(cour).has_item(ItemId::OBSERVER_WARD)
    });

    s.unit(cour).cast_on(Ab::DELIVER, bear);
    s.advance(5.s());
    assert!(
        s.unit_view(bear).has_item(ItemId::OBSERVER_WARD),
        "courier transfer-to-ally must deliver shareable ward to allied Spirit Bear"
    );
}

/// Unit contract: Shadow Amulet, Psychic Headband, and Mana Draught reach Creep-Heroes (Spirit Bear &
/// Warlock Golem) on both server and client admission (`order_rules.rs:584` `item_reaches_kind`).
#[test]
#[ignore = "pv3 RED: R4-019 order_rules::item_reaches_kind rejects UnitKind::CreepHero for Shadow Amulet, Psychic Headband, and Mana Draught (order_rules.rs:584)"]
fn order_rules_item_reaches_kind_accepts_creep_hero_for_amulet_draught_and_headband() {
    use dotaoss_proto::ItemId;
    use dotaoss_testkit::item;

    assert!(
        dotaoss_core::item_reaches_kind(ItemId::SHADOW_AMULET, UnitKind::CreepHero),
        "Shadow Amulet must reach CreepHero"
    );
    assert!(
        dotaoss_core::item_reaches_kind(item("item_mana_draught"), UnitKind::CreepHero),
        "Mana Draught must reach CreepHero"
    );
    assert!(
        dotaoss_core::item_reaches_kind(item("item_psychic_headband"), UnitKind::CreepHero),
        "Psychic Headband must reach CreepHero"
    );
}

/// Parity contract (code audit): ally-cast Healing Salve, Clarity, and Enchanted Mango target allied Spirit Bear
/// (and Salve targets allied Warlock Golem; `order_rules.rs:605` `takes_ally_use` matches only `UnitKind::Hero`).
#[test]
#[ignore = "pv3 RED: R4-020 ally consumables (Salve/Clarity/Mango) reject allied Spirit Bear and Warlock Golem (order_rules.rs:605)"]
fn ally_consumables_salve_clarity_mango_can_target_spirit_bear_and_golem() {
    use dotaoss_proto::EffectId as Ef;

    let (mut s, [axe, ld, wl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .item("item_flask")
            .item("item_clarity")
            .item("item_enchanted_mango"),
        Seat::rad(HeroId::LONE_DRUID).level(7).east(150),
        Seat::rad(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1)
            .east(260),
        Seat::dire(HeroId::PUDGE).east(1100),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    let golem = summon_warlock_golem(&mut s, wl, arena_east(220));
    s.unit(bear).at(arena_east(120)).hold();
    s.set_unit_hp(bear, 500);
    s.set_unit_hp(golem, 500);
    s.unit(bear).set_vitals(Some(500), Some(50));
    s.advance(100.ms());

    // 1. Healing Salve onto allied Spirit Bear.
    s.hero(axe)
        .try_use_item_on("item_flask", bear)
        .allow_rejected();
    s.advance(150.ms());
    assert!(
        s.unit_view(bear).has_effect(Ef::MENDING),
        "ally Healing Salve must apply to allied Spirit Bear"
    );

    // 2. Clarity onto allied Spirit Bear (raises mana regen from 0.5/s to 6.5/s -> +13 over 2s).
    let bear_mana_before_clarity = s.unit_view(bear).mana;
    s.hero(axe)
        .try_use_item_on("item_clarity", bear)
        .allow_rejected();
    s.advance(2.s());
    assert!(
        s.unit_view(bear).mana >= bear_mana_before_clarity + 8,
        "ally Clarity must regenerate Spirit Bear's mana (before={bear_mana_before_clarity}, after={})",
        s.unit_view(bear).mana
    );

    // 3. Enchanted Mango onto allied Spirit Bear (+100 instant mana).
    let bear_mana_before_mango = s.unit_view(bear).mana;
    s.hero(axe)
        .try_use_item_on("item_enchanted_mango", bear)
        .allow_rejected();
    s.advance(150.ms());
    assert!(
        s.unit_view(bear).mana >= bear_mana_before_mango + 90,
        "ally Enchanted Mango must restore +100 mana to Spirit Bear (before={bear_mana_before_mango}, after={})",
        s.unit_view(bear).mana
    );

    // 4. Healing Salve onto allied Warlock Golem.
    s.hero(axe).item("item_flask");
    s.hero(axe)
        .try_use_item_on("item_flask", golem)
        .allow_rejected();
    s.advance(150.ms());
    assert!(
        s.unit_view(golem).has_effect(Ef::MENDING),
        "ally Healing Salve must apply to allied Warlock Golem"
    );
}

/// Unit contract: Boots of Travel 2 targets wire-projected `UnitKind::CreepHero` (Spirit Bear &
/// Warlock Golem) while Travel 1 refuses them (`order_rules.rs:626` `travel_boots_target_kind`).
#[test]
#[ignore = "pv3 RED: R4-021 order_rules::travel_boots_target_kind(2, CreepHero) returns false, causing client admission drift on Bear and Golem (order_rules.rs:626)"]
fn travel_boots_target_kind_matches_creep_hero_tier_2_requirement() {
    assert!(
        !dotaoss_core::travel_boots_target_kind(1, UnitKind::CreepHero),
        "Boots of Travel 1 must refuse CreepHero"
    );
    assert!(
        dotaoss_core::travel_boots_target_kind(2, UnitKind::CreepHero),
        "Boots of Travel 2 must accept CreepHero (matches server rule)"
    );
}

/// Unit contract: Polliwog Charm mends allied Spirit Bear and Warlock Golem (`order_rules.rs:636`
/// `is_mendable_unit` returns `false` for wire-projected `UnitKind::CreepHero`).
#[test]
#[ignore = "pv3 RED: R4-022 order_rules::is_mendable_unit(CreepHero) returns false, causing client admission to reject Polliwog Charm on Bear and Golem (order_rules.rs:636)"]
fn is_mendable_unit_accepts_wire_creep_hero_for_polliwog_charm() {
    assert!(
        dotaoss_core::is_mendable_unit(UnitKind::CreepHero),
        "is_mendable_unit must accept UnitKind::CreepHero for Polliwog Charm"
    );
}

/// Parity contract (code audit): `Reach::Heroes` auras (Crimson Guard active, Crella's Crozier aura) reach Spirit
/// Bear (`aura.rs:521` checks `UnitKind::Hero`).
#[test]
#[ignore = "pv3 RED: R4-023 Reach::Heroes auras (Crimson Guard active and Crella's Crozier aura) skip Spirit Bear (aura.rs:521)"]
fn crimson_guard_active_and_crozier_aura_reach_spirit_bear() {
    use dotaoss_proto::EffectId as Ef;

    let (mut s, [axe, ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10).item("item_crimson_guard"),
        Seat::rad(HeroId::LONE_DRUID).level(7).east(150),
        Seat::dire(HeroId::PUDGE)
            .level(10)
            .east(320)
            .item("item_crellas_crozier"),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    s.unit(bear).at(arena_east(120)).hold();
    s.advance(200.ms());

    // 1. Allied Crimson Guard active reaches allied hero (control) and allied Spirit Bear.
    s.hero(axe).use_item("item_crimson_guard").until_cast();
    s.advance(200.ms());
    assert!(
        s.view(ld).has_effect(Ef::CRIMSON_GUARD_EXTRA),
        "control: Crimson Guard active hits allied hero"
    );
    assert!(
        s.unit_view(bear).has_effect(Ef::CRIMSON_GUARD_EXTRA),
        "Crimson Guard active must reach allied Spirit Bear"
    );

    // 2. Enemy Crella's Crozier aura reaches enemy hero (control) and enemy Spirit Bear.
    let _ = foe;
    assert!(
        s.view(ld).has_effect(Ef::CRELLAS_CROZIER_DEBUFF),
        "control: enemy Crella's Crozier aura reaches enemy hero"
    );
    assert!(
        s.unit_view(bear).has_effect(Ef::CRELLAS_CROZIER_DEBUFF),
        "enemy Crella's Crozier aura must reach enemy Spirit Bear"
    );
}

/// Live 7029: attacking an enemy Spirit Bear breaks the attacker's Tranquil Boots (~13s CD),
/// whereas attacking an enemy Warlock Golem does NOT break Tranquil Boots (0s CD)
/// (`modifiers/mod.rs:2365` checks `UnitKind::Hero` instead of `is_real_hero`).
#[test]
#[ignore = "pv3 RED: R4-024 attacking enemy Spirit Bear fails to break attacker's Tranquil Boots (modifiers/mod.rs:2365)"]
fn attacking_enemy_spirit_bear_breaks_tranquil_boots() {
    use dotaoss_testkit::arena_offset;

    let (mut s, [lina, ld, wl]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(10)
            .item("item_tranquil_boots"),
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .at(arena_offset(1100, -150)),
        Seat::dire(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1)
            .at(arena_offset(1100, 150)),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    let golem = summon_warlock_golem(&mut s, wl, arena_offset(900, 150));
    // Place Bear/Golem at 450u (inside Lina's 670u attack range, outside melee & Immolation range).
    s.unit(bear).at(arena_east(450)).hold();
    s.advance(100.ms());

    // Subject: attacking enemy Spirit Bear breaks Tranquil Boots (~13s CD).
    s.hero(lina).attack(bear).until_hit_on(bear);
    s.hero(lina).stop();
    s.advance(100.ms());
    s.observe(lina)
        .item("item_tranquil_boots")
        .cooldown
        .assert_in(dotaoss_testkit::Interval::data(
            "attacking enemy Spirit Bear breaks Tranquil Boots (~13s CD)",
            10.s()..=13.5.s(),
        ));

    // Negative control (verified on live 7029): attacking enemy Warlock Golem does NOT break Tranquil Boots.
    s.hero(lina).refresh_hero(true, true);
    s.unit(bear).at(arena_offset(1100, -150)).hold();
    s.unit(golem).at(arena_east(450)).hold();
    s.advance(100.ms());
    s.hero(lina).attack(golem).until_hit_on(golem);
    s.hero(lina).stop();
    s.advance(100.ms());
    s.observe(lina)
        .item("item_tranquil_boots")
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
}

/// Parity contract (code audit): Crella's Crozier active movement speed steal affects enemy Spirit Bear and Warlock
/// Golem (`support.rs:513` checks `UnitKind::Hero`).
#[test]
#[ignore = "pv3 RED: R4-025 Crella's Crozier active MS steal skips enemy Spirit Bear and Warlock Golem (support.rs:513)"]
fn crellas_crozier_active_ms_steal_affects_enemy_spirit_bear_and_golem() {
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_testkit::arena_offset;

    let (mut s, [axe, ld, wl]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .item("item_crellas_crozier"),
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .at(arena_offset(1100, -150)),
        Seat::dire(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1)
            .at(arena_offset(1100, 150)),
    ])
    .passive()
    .build();
    let bear = summon_spirit_bear(&mut s, ld);
    let golem = summon_warlock_golem(&mut s, wl, arena_offset(900, 150));
    s.unit(bear).at(arena_east(200)).hold();
    s.advance(100.ms());

    s.hero(axe).use_item("item_crellas_crozier").until_cast();
    s.advance(1.2.s());
    assert!(
        s.view(axe).has_effect(Ef::CRELLAS_CROZIER_MOVESPEED_BUFF),
        "Crella's Crozier active must steal MS from nearby enemy Spirit Bear"
    );
    assert!(
        s.unit_view(bear)
            .has_effect(Ef::CRELLAS_CROZIER_MOVESPEED_DEBUFF),
        "enemy Spirit Bear must receive Crella's Crozier MS debuff"
    );

    s.unit(bear).at(arena_offset(1100, -150)).hold();
    s.unit(golem).at(arena_east(200)).hold();
    s.hero(axe).refresh_hero(true, true);
    s.dispel(axe, true, false);
    s.advance(100.ms());
    s.hero(axe).use_item("item_crellas_crozier").until_cast();
    s.advance(1.2.s());
    assert!(
        s.unit_view(golem)
            .has_effect(Ef::CRELLAS_CROZIER_MOVESPEED_DEBUFF),
        "enemy Warlock Golem must receive Crella's Crozier MS debuff"
    );
}

/// Parity contract (code audit): Boots of Travel 1 cannot teleport to an allied Warlock Golem (all Creep-Heroes
/// require Boots of Travel 2; `teleport.rs:110` only guards Spirit Bear).
#[test]
#[ignore = "pv3 RED: R4-026 Boots of Travel 1 illegally teleports to allied Warlock Golem (teleport.rs:110)"]
fn travel_boots_tier_1_cannot_teleport_to_allied_warlock_golem() {
    let (mut s, [axe, wl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .item("item_travel_boots")
            .item("item_tpscroll"),
        Seat::rad(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1)
            .east(1200),
        Seat::dire(HeroId::PUDGE).east(2200),
    ])
    .passive()
    .build();
    let golem = summon_warlock_golem(&mut s, wl, arena_east(1200));
    s.hero(axe).refresh_hero(true, true);
    s.advance(100.ms());

    // Boots of Travel 1 + Town Portal slot targeting allied Warlock Golem (unit or ground) must be
    // rejected / must NOT teleport Axe to the CreepHero Golem (requires Boots of Travel 2).
    let outcome = s.hero(axe).try_order(Order::Use {
        slot: dotaoss_proto::ItemSlot::TOWN_PORTAL,
        target: dotaoss_proto::Target::Unit(golem.id()),
    });
    assert!(
        !outcome.is_accepted(),
        "Boots of Travel 1 must reject teleporting to allied Warlock Golem (requires Travel 2)"
    );
}

/// Parity contract (code audit): Spirit Bear clearing a neutral camp within 1200u (with Lone Druid far away) counts
/// as an allied RealHero and auto-awards Madstone instead of dropping a ground bundle
/// (`neutral_crafting.rs:180` checks `self.is_hero(unit)`).
#[test]
#[ignore = "pv3 RED: R4-027 Spirit Bear clearing a neutral camp fails to auto-award Madstone because neutral_crafting.rs:180 checks is_hero"]
fn spirit_bear_auto_awards_and_contests_madstone_on_camp_clear() {
    use dotaoss_core::{DOTA_ID, map_of};
    use dotaoss_proto::{Fixed, Target};

    let (mut s, [ld, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7),
        Seat::dire(HeroId::LINA).east(2500),
    ])
    .build();
    s.start_game();
    s.set_game_time(65);
    s.spawn_neutrals();
    let camp0 = map_of(DOTA_ID).camps[0].pos;
    let bear = summon_spirit_bear(&mut s, ld);
    // Keep Lone Druid >2000u away from camp0 while Spirit Bear stands right at camp0.
    s.hero(ld).at(camp0 + Vec2::from_ints(2500, 0)).hold();
    s.unit(bear).at(camp0 + Vec2::from_ints(-120, 0)).hold();
    s.advance(100.ms());

    let creeps: Vec<_> = s
        .view_of(ld)
        .units()
        .filter(|u| u.neutral_creep.is_some() && u.pos.within(camp0, Fixed::from_int(700)))
        .map(|u| u.id)
        .collect();
    assert!(
        !creeps.is_empty(),
        "control: camp0 must have neutral creeps"
    );

    let m0 = s
        .session(ld)
        .my_neutral_crafting()
        .map_or(0, |v| v.madstone);
    for id in creeps {
        s.unit(bear).destroy(Target::Unit(id));
    }
    s.advance(500.ms());
    let m1 = s
        .session(ld)
        .my_neutral_crafting()
        .map_or(0, |v| v.madstone);
    assert!(
        m1 > m0 && s.loot_id(ld, "item_madstone_bundle").is_none(),
        "Spirit Bear within 1200u of camp clear must auto-award Madstone without dropping bundle (m0={m0}, m1={m1})"
    );
}
