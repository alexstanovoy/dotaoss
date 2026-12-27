//! Legacy non-VScript coverage preserved from the previous suite: fog-of-war mine/MAD visibility,
//! Ability Draft bodies, Reincarnation vs M.A.D., and mine bounty. These scenarios use fog of war,
//! Ability Draft, buildings or gold, which the live VScript oracle (`dota_all_vision 1`, fixed hero
//! kits) cannot replay, so they run in dotaoss only.

use dotaoss_proto::{DraftedKit, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::TECHIES)
}

fn ad_duel(
    dx: i32,
    basics: [Ab; 3],
    ult: Ab,
    tech: impl FnOnce(Seat) -> Seat,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::from_picks(SlotId::of::<0>(), basics, ult),
            DraftedKit::from_picks(
                SlotId::of::<1>(),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .facing_each_other()
        .seats([tech(me().at(ARENA_WEST)).passive(), pudge_at(dx).passive()])
        .build()
}

#[test]
fn techies_mines_ignore_remote_true_sight_and_become_visible_at_proximity() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(12).learn(Ab::PROXIMITY_MINES, 1),
        pudge_at(650).item(Item::GEM_OF_TRUE_SIGHT),
    ])
    .with_fog()
    .build();
    let at = s.view(hero).pos;
    s.hero(hero).cast_on(Ab::PROXIMITY_MINES, at).until_cast();
    s.advance(1.2.s());
    let mine = s.wait_summons(hero, Ab::PROXIMITY_MINES, 1)[0];
    assert_eq!(s.unit_view(mine).vision_radius(), Some(Fixed::from_int(64)));

    // Remote Gem True Sight (650u away, outside mine reveal radius) does NOT show the mine.
    let foe_sees_mine = |s: &TestServer| {
        s.view_of(foe)
            .units()
            .any(|u| u.summoned_by == Some(Inflictor::Ability(Ab::PROXIMITY_MINES)))
    };
    assert!(!foe_sees_mine(&s));

    // Moving within 400u proximity reveals the mine.
    s.hero(foe).at(east(at, 400));
    s.wait_until(0.5.s(), "mine revealed within 400u", foe_sees_mine);
}

#[test]
fn techies_drafted_body_can_plant_and_detonate_through_projected_slots() {
    let (mut s, [hero, foe]) = ad_duel(
        230,
        [Ab::LASER, Ab::REACTIVE_TAZER, Ab::MARCH_OF_THE_MACHINES],
        Ab::REARM,
        |h| h.shard(),
    );

    let aim = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, aim)
        .until_cast();
    s.wait_until(1.5.s(), "drafted M.A.D. barrel planted", |s| {
        s.view(hero).try_ability(Ab::FOCUSED_DETONATE).is_some()
    });
    let barrel = s.wait_summons(hero, Ab::MUTUALLY_ASSURED_DESTRUCTION, 1)[0];

    let mark = s.checkpoint();
    s.hero(hero).cast(Ab::FOCUSED_DETONATE).until_cast();
    assert!(s.try_unit_view(barrel).is_some());
    s.advance(1.4.s());
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
        .assert_none();
    s.wait_gone(barrel);
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
        .positive()
        .assert_any();
}

#[test]
fn oracle_w23b_mad_skips_aegis_and_reincarnation_and_fires_on_true_death() {
    let verify_intercept_then_true_death =
        |s: &mut TestServer, hero: SeatHandle, foe: SeatHandle| {
            assert_no_ab_dmg(s, hero, foe, Ab::MUTUALLY_ASSURED_DESTRUCTION, |s| {
                s.kill_credited(foe, hero);
                s.advance(2.2.s());
            });
            s.wait_for_respawn(hero, 5.s());

            s.measure(hero, |s| {
                s.kill_credited(foe, hero);
                s.wait_for_damage_on(hero, foe, 2.5.s());
            })
            .damaged(foe)
            .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
            .positive()
            .assert_any();
        };

    // 1. Aegis of the Immortal intercepts lethal blow without M.A.D.; true death drops barrel.
    let (mut s, [hero, foe]) = duel(me().item("item_aegis"), pudge_at(150));
    verify_intercept_then_true_death(&mut s, hero, foe);

    // 2. Wraith King Reincarnation (drafted onto Techies) intercepts lethal blow without M.A.D.
    let (mut ad, [ad_hero, ad_foe]) = ad_duel(
        150,
        [Ab::STICKY_BOMB, Ab::REACTIVE_TAZER, Ab::BLAST_OFF],
        Ab::REINCARNATION,
        |h| h.level(6).learn(Ab::REINCARNATION, 1),
    );
    verify_intercept_then_true_death(&mut ad, ad_hero, ad_foe);
}

#[test]
fn techies_shard_mad_stays_hidden_from_enemies_before_detonation() {
    let (mut s, [tech, axe]) =
        TestServer::arena([me().shard(), Seat::dire(Hero::AXE).at(ARENA_EAST)])
            .with_fog()
            .build();
    assert!(s.entity_of(axe, tech).is_some());
    let site = arena_offset(130, 0);
    s.hero(tech)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, site)
        .until_cast_within(1.5.s());
    s.advance(2.s());
    let sees_barrel = |seat: SeatHandle| {
        s.view_of(seat).units().any(|u| {
            u.kind == UnitKind::WardCombat
                && u.team == Team::Radiant
                && u.pos.within(site, Fixed::from_int(48))
        })
    };
    assert!(sees_barrel(tech));
    assert!(!sees_barrel(axe));
}

#[test]
fn techies_proximity_mine_bounty_is_15_gold() {
    let (mut s, [techies, drow]) = TestServer::arena([
        me().level(6).learn(Ab::PROXIMITY_MINES, 1),
        dire(Hero::DROW_RANGER, 900)
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_moon_shard"),
    ])
    .with_fog()
    .build();
    s.hero(techies)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(200))
        .until_cast();
    s.hero(techies).at(arena_east(-1200)).stop();
    s.advance(1.4.s());
    s.hero(drow).at(arena_east(320)).move_to(arena_east(310));
    let mine = s.wait_spawn(drow, "Dire sees priming mine", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::WardCombat
    });
    let (gold0, hp0) = (s.player(drow).gold(), s.view(drow).hp);
    s.hero(drow).attack(mine);
    s.wait_gone(mine);
    assert!(
        s.view(drow).hp >= hp0,
        "mine destroyed rather than detonated"
    );
    assert_eq!(s.player(drow).gold() - gold0, 15);
}
