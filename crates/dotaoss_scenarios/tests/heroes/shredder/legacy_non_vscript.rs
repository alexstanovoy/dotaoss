//! Legacy non-VScript coverage preserved from the previous suite: fog-of-war Timber Chain targeting
//! and Chakram tree privacy, buildings, and the Ability Draft Chakram recall slot. These scenarios
//! use fog of war, Ability Draft, buildings or gold, which the live VScript oracle
//! (`dota_all_vision 1`, fixed hero kits) cannot replay, so they run in dotaoss only.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, EventKind, Fixed, HeroId, ItemId, StatusFlags, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{HOME, PUDGE_DRAFT, draft_arena, home_dx, passive_arena, pt};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

fn ts() -> Seat {
    Seat::rad(HeroId::SHREDDER).at(HOME)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

#[test]
fn timber_chain_refuses_unseen_unit_in_fog_and_allows_visible() {
    let (mut s, [ts, foe]) = TestServer::arena([
        ts().level(7).learn(Ab::TIMBER_CHAIN, 4),
        Seat::dire(HeroId::RIKI)
            .at(home_dx(300))
            .level(6)
            .learn(Ab::CLOAK_AND_DAGGER, 3),
    ])
    .with_fog()
    .build();
    let foe_id = s.seen_hero(ts, foe).id;
    s.wait_until(4.s(), "Riki fades invisible", |s| {
        s.view(foe).is_invisible()
    });
    s.hero(ts)
        .try_cast_on(Ab::TIMBER_CHAIN, foe_id)
        .expect_any_rejected();
    s.apply_pure_break(foe);
    s.advance(100.ms());
    let foe_pos = s.view(foe).pos;
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, foe_pos).until_cast();
}

#[test]
fn flamethrower_cone_buildings_and_chakram_disarm_slow_reset() {
    let (mut s, [ts, foe, behind]) = passive_arena([
        ts().level(18)
            .skills(&[
                (Ab::WHIRLING_DEATH, 4),
                (Ab::TIMBER_CHAIN, 4),
                (Ab::REACTIVE_ARMOR, 4),
                (Ab::CHAKRAM, 3),
            ])
            .shard(),
        pudge(0).level(15).item(ItemId::SANGE),
        Seat::dire(HeroId::LION).at(HOME).level(15),
    ]);
    let tower = s.nearest_tower(ts, Team::Dire, HOME);
    let tpos = s.unit_view(tower).pos;
    let ts_pos = tpos + pt(-320, 0);
    s.hero(ts).at(ts_pos).invulnerable(true).face_toward(tpos);
    s.hero(foe).at(ts_pos + pt(175, 0));
    s.hero(behind).at(ts_pos + pt(-60, 0));

    let tower_hp0 = s.unit_view(tower).hp;
    s.measure(ts, |s| {
        s.hero(ts)
            .cast(Ab::FLAMETHROWER)
            .until_effect(ts, Ef::FLAMETHROWER);
        s.advance(1.s());
    })
    .damaged_unit(tower.id())
    .by(Ab::FLAMETHROWER)
    .assert_any();
    s.expect_effect(foe, Ef::FLAMETHROWER_DAMAGE);
    s.expect_no_effect(behind, Ef::FLAMETHROWER_DAMAGE);
    assert!(s.unit_view(tower).hp < tower_hp0);

    // Chakram disarms Timbersaw, slows by one step at full HP, Return Chakram clears disarm, ResetHero tears down.
    s.wait_effect_end(foe, Ef::FLAMETHROWER_DAMAGE);
    let foe_pos = s.view(foe).pos;
    s.hero(ts).cast_on(Ab::CHAKRAM, foe_pos).until_cast();
    s.expect_effect(ts, Ef::CHAKRAM_DISARM);
    s.expect_status(ts, StatusFlags::DISARMED);
    s.advance(0.6.s());
    s.expect_effect(foe, Ef::CHAKRAM_DEBUFF);
    s.hero(foe).set_pools(100, 100);
    s.advance(150.ms());
    // 280 less 5%, of which Sange resists a quarter (live slows at full HP too, build 7029).
    assert_eq!(s.view(foe).move_speed, Fixed::from_ratio(539, 2));

    s.hero(ts).cast(Ab::RETURN_CHAKRAM).until_cast();
    s.wait_effect_end(ts, Ef::CHAKRAM_DISARM);

    s.hero(ts)
        .refresh_hero(true, true)
        .cast_on(Ab::CHAKRAM, foe_pos)
        .until_cast();
    s.expect_effect(ts, Ef::CHAKRAM_DISARM);
    s.hero(ts).reset_hero();
    s.advance(100.ms());
    s.expect_no_effect(ts, Ef::CHAKRAM_DISARM);
    s.expect_no_effect(ts, Ef::FLAMETHROWER);
}

#[test]
fn chakram_tree_felled_event_respects_fog_privacy() {
    let open = pt(9000, 9000);
    let (mut s, [ts, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHREDDER)
            .at(open)
            .level(7)
            .learn(Ab::CHAKRAM, 1),
        Seat::dire(HeroId::PUDGE).at(open + pt(1100, 0)).level(10),
    ])
    .with_fog()
    .build();
    s.start_game();
    s.time_of_day(true);
    let tree_spot = open + pt(1100, 140);
    s.plant_tree(foe, tree_spot);
    let m = s.checkpoint();
    s.hero(ts).cast_on(Ab::CHAKRAM, tree_spot).until_cast();
    let saw_fell = |s: &TestServer, seat| {
        s.events_for(seat)
            .since(m)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::TreeFelled { .. }))
    };
    s.wait_until(2.s(), "Dire observes TreeFelled", |s| saw_fell(s, foe));
    assert!(!saw_fell(&s, ts));
}

#[test]
fn chakram_recall_swaps_in_place_on_ability_draft_bar() {
    let (mut s, [sven, foe]) = draft_arena(
        [
            (
                [Ab::RAZE_NEAR, Ab::FLAK_CANNON, Ab::WHIRLING_DEATH],
                Ab::CHAKRAM,
            ),
            PUDGE_DRAFT,
        ],
        [
            Seat::rad(HeroId::SVEN)
                .at(HOME)
                .level(18)
                .skills(&[(Ab::WHIRLING_DEATH, 4), (Ab::CHAKRAM, 3)])
                .shard()
                .scepter(),
            pudge(200),
        ],
    );
    assert_eq!(
        s.view(sven).abilities.len(),
        dotaoss_proto::game_limits::MAX_ABILITY_SLOTS
    );
    let idx = s
        .view(sven)
        .abilities
        .iter()
        .position(|a| a.id == Ab::CHAKRAM)
        .expect("Chakram slot");
    s.hero(sven)
        .cast(Ab::FLAMETHROWER)
        .until_effect(sven, Ef::FLAMETHROWER);
    let aim = s.view(foe).pos;
    s.hero(sven).cast_on(Ab::CHAKRAM, aim).until_cast();
    assert_eq!(s.view(sven).abilities[idx].id, Ab::RETURN_CHAKRAM);
    s.hero(sven).cast(Ab::RETURN_CHAKRAM).until_cast();
    s.wait_until(1.5.s(), "Chakram returns and restores slot", |s| {
        !s.view(sven).has_effect(Ef::CHAKRAM_DISARM)
            && s.view(sven).abilities[idx].id == Ab::CHAKRAM
    });
}
