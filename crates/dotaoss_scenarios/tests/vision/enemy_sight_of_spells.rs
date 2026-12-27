//! What an enemy's client is told of a spell: the one whose side sees the spot or the caster, and
//! the one whose side sees neither. In Dota 7.42a (build 7029) both sides hear and see a wind-up,
//! a meteor that rolls and a blast that hits nobody, wherever they have sight. What a cast was
//! aimed at stays with the caster's side.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EventKind, HeroId, Inflictor, Team, Vec2};
use dotaoss_scenarios::helpers::fountain;
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, TestServer, arena_east,
};

/// Where every spell here comes down or passes.
const SPOT: Vec2 = arena_east(600);
/// An enemy here sees [`SPOT`] and is out of every blast on it.
const NEARBY: Vec2 = arena_east(1350);

/// One enemy who sees [`SPOT`], and one whose side sees nothing of the lane.
fn near_and_far() -> [Vec2; 2] {
    [NEARBY, fountain(Team::Dire)]
}

/// A caster on the one side and an enemy on the other, with the fog on.
fn caster_and_enemy(caster: Seat, enemy_at: Vec2) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([caster, Seat::dire(HeroId::AXE).at(enemy_at)])
        .with_fog()
        .passive()
        .build()
}

fn invoker() -> Seat {
    Seat::rad(HeroId::INVOKER)
        .level(25)
        .at(ARENA_WEST)
        .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)])
}

fn invoke(s: &mut TestServer, seat: SeatHandle, orbs: [Ab; 3]) {
    for orb in orbs {
        s.hero(seat).cast(orb);
        s.advance(100.ms());
    }
    s.hero(seat).cast(Ab::INVOKE);
    s.advance(100.ms());
}

/// Every spot at which `viewer` was told that `ability` went off.
fn blasts(s: &TestServer, viewer: SeatHandle, since: Checkpoint, ability: Ab) -> Vec<Vec2> {
    s.events_for(viewer)
        .since(since)
        .all()
        .filter_map(|told| match told.kind {
            EventKind::Landed { inflictor, at, .. } if inflictor == Inflictor::Ability(ability) => {
                Some(at)
            }
            _ => None,
        })
        .collect()
}

/// Whether `viewer` was told where `ability` was aimed.
fn knows_the_aim(s: &TestServer, viewer: SeatHandle, since: Checkpoint, ability: Ab) -> bool {
    s.events_for(viewer).since(since).all().any(|told| {
        matches!(told.kind, EventKind::AbilityCast { ability: cast, point: Some(_), .. } if cast == ability)
    })
}

/// Casts `ability` at [`SPOT`], where nobody stands, and returns where the enemy is told it went off:
/// first an enemy past the spot, then one whose side has no sight of it.
#[track_caller]
fn told_of_an_empty_blast(
    caster: impl Fn() -> Seat,
    orbs: Option<[Ab; 3]>,
    ability: Ab,
    after: Duration,
) -> [Vec<Vec2>; 2] {
    near_and_far().map(|enemy_at| {
        let (mut s, [caster, enemy]) = caster_and_enemy(caster(), enemy_at);
        if let Some(orbs) = orbs {
            invoke(&mut s, caster, orbs);
        }
        let start = s.checkpoint();
        s.hero(caster).cast_on(ability, SPOT);
        s.advance(after);
        // Controls: the spell was cast at the spot, and only its own side knows of the aim.
        assert!(knows_the_aim(&s, caster, start, ability));
        assert!(!knows_the_aim(&s, enemy, start, ability));
        let told = blasts(&s, enemy, start, ability);
        // Control: the enemy by the spot sees who stands there, and the one far off does not.
        s.hero(caster).at(SPOT);
        s.advance(100.ms());
        assert_eq!(s.can_see(enemy, caster), enemy_at == NEARBY);
        told
    })
}

#[test]
#[ignore = "pv3 RED: a Sun Strike that hits nobody is told to no enemy who sees the spot (live: both sides hear and see the blast; dotaoss: told 0 times)"]
fn an_enemy_who_sees_the_spot_is_told_of_a_sun_strike_that_hits_nobody() {
    let told = told_of_an_empty_blast(invoker, Some([Ab::EXORT; 3]), Ab::SUN_STRIKE, 2.5.s());
    assert_eq!(told, [vec![SPOT], vec![]]);
}

#[test]
#[ignore = "pv3 RED: an E.M.P. that hits nobody is told to no enemy who sees the spot (live: both sides hear and see the blast; dotaoss: told 0 times)"]
fn an_enemy_who_sees_the_spot_is_told_of_an_emp_that_hits_nobody() {
    let told = told_of_an_empty_blast(invoker, Some([Ab::WEX; 3]), Ab::EMP, 4.s());
    assert_eq!(told, [vec![SPOT], vec![]]);
}

#[test]
#[ignore = "pv3 RED: a Light Strike Array that hits nobody is told to no enemy who sees the spot (live: both sides hear and see the blast; dotaoss: told 0 times)"]
fn an_enemy_who_sees_the_spot_is_told_of_a_light_strike_array_that_hits_nobody() {
    let lina = || {
        Seat::rad(HeroId::LINA)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 4)
    };
    let told = told_of_an_empty_blast(lina, None, Ab::LIGHT_STRIKE_ARRAY, 2.s());
    assert_eq!(told, [vec![SPOT], vec![]]);
}

#[test]
#[ignore = "pv3 RED: a Torrent that hits nobody is told to no enemy who sees the spot (live: both sides hear and see the water rise; dotaoss: told 0 times)"]
fn an_enemy_who_sees_the_spot_is_told_of_a_torrent_that_hits_nobody() {
    let kunkka = || {
        Seat::rad(HeroId::KUNKKA)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::TORRENT, 4)
    };
    let told = told_of_an_empty_blast(kunkka, None, Ab::TORRENT, 3.s());
    assert_eq!(told, [vec![SPOT], vec![]]);
}

#[test]
#[ignore = "pv3 RED: a Split Earth that hits nobody is told to no enemy who sees the spot (live: both sides hear and see the ground break; dotaoss: told 0 times)"]
fn an_enemy_who_sees_the_spot_is_told_of_a_split_earth_that_hits_nobody() {
    let leshrac = || {
        Seat::rad(HeroId::LESHRAC)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::SPLIT_EARTH, 4)
    };
    let told = told_of_an_empty_blast(leshrac, None, Ab::SPLIT_EARTH, 2.s());
    assert_eq!(told, [vec![SPOT], vec![]]);
}

#[test]
#[ignore = "pv3 RED: a Nether Blast that hits nobody is told to no enemy who sees the spot (live: both sides hear and see the blast; dotaoss: told 0 times)"]
fn an_enemy_who_sees_the_spot_is_told_of_a_nether_blast_that_hits_nobody() {
    let pugna = || {
        Seat::rad(HeroId::PUGNA)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::NETHER_BLAST, 4)
    };
    let told = told_of_an_empty_blast(pugna, None, Ab::NETHER_BLAST, 2.s());
    assert_eq!(told, [vec![SPOT], vec![]]);
}

#[test]
#[ignore = "pv3 RED: a Ghostship that wrecks over empty ground is told to no enemy who sees the spot (live: both sides hear and see the wreck; dotaoss: told 0 times)"]
fn an_enemy_who_sees_the_spot_is_told_of_a_ghostship_that_wrecks_over_nobody() {
    let kunkka = || {
        Seat::rad(HeroId::KUNKKA)
            .level(18)
            .at(ARENA_WEST)
            .learn(Ab::GHOSTSHIP, 3)
    };
    let told = told_of_an_empty_blast(kunkka, None, Ab::GHOSTSHIP, 5.s());
    assert_eq!(told, [vec![SPOT], vec![]]);
}

/// The missiles of `ability` that `viewer` has in its view.
fn fronts(s: &TestServer, viewer: SeatHandle, ability: Ab) -> usize {
    let front = Some(Inflictor::Ability(ability));
    let missiles = &s.view_of(viewer).projectiles;
    missiles.iter().filter(|m| m.inflictor == front).count()
}

/// Casts a spell that rolls on towards `SPOT` and returns how many of its fronts Invoker's side and
/// the enemy's have in their views a moment later: first with an enemy past the spot, who cannot
/// see Invoker, then with one far off.
#[track_caller]
fn fronts_in_view(orbs: [Ab; 3], ability: Ab, after: Duration) -> [[usize; 2]; 2] {
    near_and_far().map(|enemy_at| {
        let (mut s, [caster, enemy]) = caster_and_enemy(invoker(), enemy_at);
        invoke(&mut s, caster, orbs);
        s.hero(caster).cast_on(ability, SPOT).until_cast();
        s.hero(caster).at(fountain(Team::Radiant));
        s.advance(after);
        // Control: neither enemy sees Invoker, whom the front could be told with.
        assert!(!s.can_see(enemy, caster));
        let seen = [caster, enemy].map(|viewer| fronts(&s, viewer, ability));
        // Control: the enemy by the spot sees who stands there, and the one far off does not.
        s.hero(caster).at(SPOT);
        s.advance(100.ms());
        assert_eq!(s.can_see(enemy, caster), enemy_at == NEARBY);
        seen
    })
}

#[test]
#[ignore = "pv3 RED: a Chaos Meteor that rolls is in no view, neither of its own side nor of an enemy who sees it (live: both sides see and hear it roll; dotaoss: 0 missiles)"]
fn a_rolling_chaos_meteor_is_in_the_view_of_whoever_sees_it() {
    let seen = fronts_in_view([Ab::EXORT, Ab::EXORT, Ab::WEX], Ab::CHAOS_METEOR, 1.8.s());
    assert_eq!(seen, [[1, 1], [1, 0]]);
}

#[test]
#[ignore = "pv3 RED: the front of a Deafening Blast is in no view, neither of its own side nor of an enemy who sees it (live: both sides see it fly; dotaoss: 0 missiles)"]
fn the_front_of_a_deafening_blast_is_in_the_view_of_whoever_sees_it() {
    let seen = fronts_in_view(
        [Ab::QUAS, Ab::WEX, Ab::EXORT],
        Ab::DEAFENING_BLAST,
        300.ms(),
    );
    assert_eq!(seen, [[1, 1], [1, 0]]);
}

#[test]
#[ignore = "pv3 RED: a Tornado is in no view, neither of its own side nor of an enemy who sees it (live: both sides see it fly; dotaoss: 0 missiles)"]
fn a_tornado_is_in_the_view_of_whoever_sees_it() {
    let seen = fronts_in_view([Ab::WEX, Ab::WEX, Ab::QUAS], Ab::TORNADO, 500.ms());
    assert_eq!(seen, [[1, 1], [1, 0]]);
}

#[test]
#[ignore = "pv3 RED: an Ice Vortex is in no view, neither of its own side nor of an enemy who sees it (live: both sides see and hear it pull; dotaoss: 0 zones)"]
fn an_ice_vortex_is_a_zone_in_the_view_of_whoever_sees_it() {
    let seen = near_and_far().map(|enemy_at| {
        let apparition = Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::ICE_VORTEX, 4);
        let (mut s, [caster, enemy]) = caster_and_enemy(apparition, enemy_at);
        s.hero(caster).cast_on(Ab::ICE_VORTEX, SPOT).until_cast();
        s.hero(caster).at(fountain(Team::Radiant));
        s.advance(1.s());
        assert!(!s.can_see(enemy, caster));
        [caster, enemy].map(|viewer| s.ground_zone_count(viewer, Ab::ICE_VORTEX))
    });
    // Its own side has it both times, the enemy where it has sight.
    assert_eq!(seen, [[1, 1], [1, 0]]);
}

#[test]
#[ignore = "pv3 RED: a Freezing Field burst that hits nobody is told to no enemy who sees the spot (stock: 30 bursts in 3 s; dotaoss: 0)"]
fn an_enemy_who_sees_the_spot_is_told_of_a_freezing_field_that_hits_nobody() {
    // Stock data: 100 explosions over 10 s, 195 to 785 units from Crystal Maiden. An enemy at
    // NEARBY (950u east of Crystal Maiden) sees the channel area in daytime without being struck
    // and must receive the burst events; an enemy in the Dire fountain receives none.
    let seen = near_and_far().map(|enemy_at| {
        let (mut s, [caster, enemy]) = TestServer::arena([
            Seat::rad(HeroId::CRYSTAL_MAIDEN)
                .level(18)
                .at(arena_east(400))
                .learn(Ab::FREEZING_FIELD, 1),
            Seat::dire(HeroId::AXE).at(enemy_at),
        ])
        .at_game_time(60)
        .with_fog()
        .passive()
        .build();
        let start = s.checkpoint();
        s.hero(caster).cast(Ab::FREEZING_FIELD).until_cast();
        s.advance(3.05.s());
        // Control: the channel holds for the full three seconds, and only the nearby enemy sees it.
        assert!(
            s.view(caster)
                .has_effect(dotaoss_proto::EffectId::FREEZING_FIELD)
        );
        assert_eq!(s.can_see(enemy, caster), enemy_at == NEARBY);
        blasts(&s, enemy, start, Ab::FREEZING_FIELD).len()
    });
    assert_eq!(seen, [30, 0]);
}

#[test]
#[ignore = "pv3 RED: Muerta's The Calling is in no view, neither of its own side nor of an enemy who sees it (live 7029: thinker zone + 4 orbiting revenants; dotaoss: 0 ground zones)"]
fn muerta_the_calling_is_a_zone_in_the_view_of_whoever_sees_it() {
    let seen = near_and_far().map(|enemy_at| {
        let muerta = Seat::rad(HeroId::MUERTA)
            .level(7)
            .at(ARENA_WEST)
            .learn(Ab::THE_CALLING, 4);
        let (mut s, [caster, enemy]) = caster_and_enemy(muerta, enemy_at);
        s.hero(caster).cast_on(Ab::THE_CALLING, SPOT).until_cast();
        s.hero(caster).at(fountain(Team::Radiant));
        s.advance(500.ms());
        // Control: The Calling went on cooldown, and the enemy does not see Muerta herself.
        assert!(
            s.view(caster).ability(Ab::THE_CALLING).cooldown_left() > dotaoss_proto::Ticks::ZERO
        );
        assert!(!s.can_see(enemy, caster));
        [caster, enemy].map(|viewer| s.ground_zone_count(viewer, Ab::THE_CALLING))
    });
    assert_eq!(seen, [[1, 1], [1, 0]]);
}

/// What a client in sight and one in the fog know of the spell that `caster` winds up: the spell
/// that its [`dotaoss_proto::CastView`] names, once the wind-up is on.
#[track_caller]
fn spell_known_in_the_wind_up(
    caster: impl Fn() -> Seat,
    cast: impl Fn(&mut TestServer, SeatHandle),
) -> [Option<Option<Ab>>; 2] {
    near_and_far().map(|enemy_at| {
        let (mut s, [caster, enemy]) = caster_and_enemy(caster(), enemy_at);
        cast(&mut s, caster);
        s.advance(200.ms());
        // Controls: the caster is in his wind-up, and his own side is told of which spell.
        let own = s
            .view(caster)
            .action
            .filter(|a| a.phase == dotaoss_proto::ActionPhase::CastPoint)
            .expect("a wind-up is on");
        assert!(own.inflictor.is_some());
        let caster_seen = s.can_see(enemy, caster);
        assert_eq!(caster_seen, enemy_at == NEARBY);
        caster_seen.then(|| {
            s.seen_hero(enemy, caster)
                .action
                .filter(|a| a.phase == dotaoss_proto::ActionPhase::CastPoint)
                .and_then(|a| match a.inflictor {
                    Some(dotaoss_proto::Inflictor::Ability(ab)) => Some(ab),
                    _ => None,
                })
        })
    })
}

#[test]
#[ignore = "pv3 RED: an enemy who sees Dark Willow wind up Terrorize is not told which spell it is (live: the animation and the sound of that very spell play for both sides; dotaoss: no cast in the enemy's view)"]
fn an_enemy_who_sees_dark_willow_is_told_that_she_winds_up_terrorize() {
    let known = spell_known_in_the_wind_up(
        || {
            Seat::rad(HeroId::DARK_WILLOW)
                .level(18)
                .at(SPOT)
                .learn(Ab::TERRORIZE, 3)
        },
        |s, caster| {
            s.hero(caster).cast_on(Ab::TERRORIZE, NEARBY);
        },
    );
    assert_eq!(known, [Some(Some(Ab::TERRORIZE)), None]);
}

#[test]
#[ignore = "pv3 RED: an enemy who sees Pangolier wind up Rolling Thunder is not told which spell it is (live: the animation and the sound of that very spell play for both sides; dotaoss: no cast in the enemy's view)"]
fn an_enemy_who_sees_pangolier_is_told_that_he_winds_up_rolling_thunder() {
    let known = spell_known_in_the_wind_up(
        || {
            Seat::rad(HeroId::PANGOLIER)
                .level(18)
                .at(SPOT)
                .learn(Ab::GYROSHELL, 3)
        },
        |s, caster| {
            s.hero(caster).cast(Ab::GYROSHELL);
        },
    );
    assert_eq!(known, [Some(Some(Ab::GYROSHELL)), None]);
}

#[test]
#[ignore = "pv3 RED: an enemy who sees Ogre Magi wind up Bloodlust is not told which spell it is (live: the animation and the sound of that very spell play for both sides; dotaoss: no cast in the enemy's view)"]
fn an_enemy_who_sees_ogre_magi_is_told_that_he_winds_up_bloodlust() {
    let known = spell_known_in_the_wind_up(
        || {
            Seat::rad(HeroId::OGRE_MAGI)
                .level(7)
                .at(SPOT)
                .learn(Ab::BLOODLUST, 4)
        },
        |s, caster| {
            s.hero(caster).cast_on(Ab::BLOODLUST, caster);
        },
    );
    assert_eq!(known, [Some(Some(Ab::BLOODLUST)), None]);
}

/// The fair half of the rule, which holds today: an enemy beside the spot learns of a Sun Strike,
/// a Light Strike Array or a Torrent no sooner than it goes off. Dota keeps the warning on the
/// ground and its sound to the side of the caster.
#[test]
fn an_enemy_by_the_spot_is_not_warned_of_a_blast_on_its_way() {
    let warned = |caster: Seat, orbs: Option<[Ab; 3]>, ability: Ab, wait: Duration| {
        let (mut s, [caster, enemy]) = caster_and_enemy(caster, NEARBY);
        if let Some(orbs) = orbs {
            invoke(&mut s, caster, orbs);
        }
        let start = s.checkpoint();
        s.hero(caster).cast_on(ability, SPOT).until_cast();
        s.advance(wait);
        assert!(knows_the_aim(&s, caster, start, ability));
        knows_the_aim(&s, enemy, start, ability)
            || !blasts(&s, enemy, start, ability).is_empty()
            || s.ground_zone_count(enemy, ability) > 0
            || fronts(&s, enemy, ability) > 0
    };
    let hero = |hero, ability| Seat::rad(hero).level(7).at(ARENA_WEST).learn(ability, 4);
    let sun_strike = warned(invoker(), Some([Ab::EXORT; 3]), Ab::SUN_STRIKE, 1.5.s());
    let array = Ab::LIGHT_STRIKE_ARRAY;
    let light = warned(hero(HeroId::LINA, array), None, array, 400.ms());
    let torrent = warned(
        hero(HeroId::KUNKKA, Ab::TORRENT),
        None,
        Ab::TORRENT,
        1.4.s(),
    );
    assert_eq!([sun_strike, light, torrent], [false; 3]);
}
