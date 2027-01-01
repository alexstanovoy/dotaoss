//! Lotus Pools on the Dota 7.42a map: growth schedule, tier upgrades, fog visibility,
//! pluck acceleration/reset, contention, consumption/cooldowns, 275u ground pickup,
//! charge-recipe assembly, combine-lock behavior, and fogged replay parity.

use dotaoss_core::{
    DOTA_ID, DOTA_LOTUS_POOLS, GREAT_AFTER_HORN, GREATER_AFTER_HORN, LOTUS_TAKE_RANGE,
    POOL_MAX_LOTUSES, map_of, rules,
};
use dotaoss_proto::{
    AbilityId, EventKind, HeroId, ItemId, LotusTier, ObjectiveKind, ObjectiveSet, RejectReason,
    RulePreset, RuneSet, Target, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TeamView, TestServer,
};

use dotaoss_scenarios::helpers::pt;

const HEALING: ItemId = ItemId::HEALING_LOTUS;
const GREAT: ItemId = ItemId::GREAT_HEALING_LOTUS;
const GREATER: ItemId = ItemId::GREATER_HEALING_LOTUS;

fn pool_world_seed<const N: usize>(
    seed: Option<u64>,
    fog: bool,
    seats: [SeatSpec; N],
) -> (TestServer, [SeatHandle; N]) {
    let mut b = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::NONE;
            r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools);
        });
    if fog {
        b = b.with_fog();
    }
    if let Some(sd) = seed {
        b = b.seed(sd);
    }
    b.seats(seats).build()
}

fn pool_world<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    pool_world_seed(None, false, seats)
}

fn pool_duel() -> (TestServer, [SeatHandle; 2]) {
    pool_world_seed(
        None,
        true,
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    )
}

fn pool_tier_of(v: &dotaoss_proto::WorldView) -> LotusTier {
    let rules = dotaoss_core::default_rules(map_of(DOTA_ID));
    let sched = rules::Schedule {
        horn: rules.pregame_ticks.count(),
    };
    let clock = v.game_tick(rules.pregame_ticks).index();
    dotaoss_core::pool_tier(clock, sched)
}

fn cross_minute(s: &mut TestServer, minute: u32) -> Vec<LotusTier> {
    let before: Vec<(dotaoss_proto::EntityId, u8)> = s
        .full_view()
        .as_view()
        .pools
        .iter()
        .map(|p| (p.id, p.lotuses))
        .collect();
    s.set_game_time(minute * 60 - 1);
    s.wait_for_game_clock((minute * 60) as i32, 3.s());
    let view = s.full_view();
    let raw = view.as_view();
    let tier = pool_tier_of(raw);
    raw.pools
        .iter()
        .filter(|p| {
            let prev = before
                .iter()
                .find(|&&(id, _)| id == p.id)
                .map_or(0, |&(_, c)| c);
            p.lotuses > prev
        })
        .map(|_| tier)
        .collect()
}

fn grow_lotuses(s: &mut TestServer, count: u8) {
    for round in 1..=u32::from(count) {
        cross_minute(s, round * 3);
    }
}

fn pool0_lotuses(s: &TestServer, seat: SeatHandle) -> u8 {
    s.pool_near(seat, DOTA_LOTUS_POOLS[0]).unwrap().lotuses
}

fn pool0_state(s: &TestServer, seat: SeatHandle) -> (LotusTier, u8) {
    let view = s.view_of(seat);
    let tier = pool_tier_of(view.as_view());
    let p = s.pool_near(seat, DOTA_LOTUS_POOLS[0]).unwrap();
    (tier, p.lotuses)
}

fn wait_pool0(s: &mut TestServer, seat: SeatHandle, want: u8, limit: f64, msg: &str) {
    s.wait_until(limit.s(), msg, |s| pool0_lotuses(s, seat) == want);
}

fn lotuses_of(s: &TestServer, seat: SeatHandle) -> Vec<(ItemId, u8)> {
    held_items(s, seat)
        .into_iter()
        .filter(|(id, _)| [HEALING, GREAT, GREATER].contains(id))
        .collect()
}

fn held_items(s: &TestServer, seat: SeatHandle) -> Vec<(ItemId, u8)> {
    s.view(seat)
        .items
        .iter()
        .flatten()
        .map(|it| (it.id, it.charges.unwrap_or(1)))
        .collect()
}

fn assembled(stacks: &[(ItemId, u8)]) -> Vec<(ItemId, u8)> {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    for &(item, charges) in stacks {
        for _ in 0..charges {
            s.hero(rad).item(item);
        }
    }
    s.advance(100.ms());
    held_items(&s, rad)
}

#[test]
fn two_pools_stand_at_the_dota_spots_empty_and_neutral() {
    let (s, [rad, _]) = pool_duel();
    for &spot in &DOTA_LOTUS_POOLS {
        let pool = s.pool_near(rad, spot).expect("pool view at spot");
        let tier = pool_tier_of(s.view_of(rad).as_view());
        assert_eq!((tier, pool.lotuses), (LotusTier::Healing, 0));
        let unit = s.view_of(rad).unit(pool.id).expect("pool unit");
        assert_eq!((unit.kind, unit.team), (UnitKind::LotusPool, Team::Neutral));
        assert!(unit.max_hp > 0);
    }
    assert_eq!(map_of(DOTA_ID).lotus_pools.len(), 2);

    let (default_s, [dr, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert_eq!(default_s.view_of(dr).as_view().pools.len(), 2);

    let (solo_s, [sr, _]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(solo_s.view_of(sr).as_view().pools.is_empty());
}

#[test]
fn a_pool_grows_a_lotus_every_three_minutes_from_3_00_up_to_six() {
    let (mut s, [rad, _]) = pool_duel();
    s.set_game_time(177);
    s.advance(1.s());
    assert_eq!(pool0_lotuses(&s, rad), 0);

    for (round, minute) in [3, 6, 9, 12, 15, 18].into_iter().enumerate() {
        assert_eq!(cross_minute(&mut s, minute), vec![LotusTier::Healing; 2]);
        assert_eq!(pool0_state(&s, rad), (LotusTier::Healing, round as u8 + 1));

        let prev_lotuses = pool0_lotuses(&s, rad);
        s.advance(1.s());
        assert_eq!(pool0_lotuses(&s, rad), prev_lotuses);
    }

    assert!(
        cross_minute(&mut s, 21).is_empty(),
        "full pool grows no more"
    );
    assert_eq!(pool0_lotuses(&s, rad), POOL_MAX_LOTUSES);
}

#[test]
fn both_sides_are_told_what_both_pools_hold_wherever_their_heroes_are() {
    let (mut s, [rad, dire]) = pool_duel();
    cross_minute(&mut s, 3);
    for viewer in [rad, dire] {
        let view = s.view_of(viewer);
        let raw = view.as_view();
        let rules = dotaoss_core::default_rules(map_of(DOTA_ID));
        let sched = rules::Schedule {
            horn: rules.pregame_ticks.count(),
        };
        let clock = raw.game_tick(rules.pregame_ticks).index();
        assert_eq!(raw.pools.len(), 2);
        assert!(raw.pools.iter().all(|p| p.lotuses == 1
            && dotaoss_core::pool_tier(clock, sched) == LotusTier::Healing
            && dotaoss_core::pool_next_in(p.lotuses, clock, sched).is_some_and(|t| !t.is_zero())
            && raw.units.iter().any(|u| u.id == p.id)));
    }
}

#[test]
fn greater_lotuses_grow_from_50_00_rounding_up_what_a_pool_holds() {
    let great_min = GREAT_AFTER_HORN / (60 * rules::TICKS_PER_SECOND);
    let greater_min = GREATER_AFTER_HORN / (60 * rules::TICKS_PER_SECOND);
    assert_eq!((great_min, greater_min), (50, 50));
    let (mut s, [rad, _]) = pool_duel();

    grow_lotuses(&mut s, 4);
    assert_eq!(pool0_state(&s, rad), (LotusTier::Healing, 4));
    assert_eq!(cross_minute(&mut s, 48), vec![LotusTier::Healing; 2]);
    assert_eq!(pool0_state(&s, rad), (LotusTier::Healing, 5));

    cross_minute(&mut s, greater_min);
    assert_eq!(pool0_state(&s, rad), (LotusTier::Greater, 1));
    assert_eq!(
        cross_minute(&mut s, ((greater_min / 3) + 1) * 3),
        vec![LotusTier::Greater; 2]
    );
    assert_eq!(pool0_state(&s, rad), (LotusTier::Greater, 2));
}

#[test]
fn a_hero_in_a_pool_plucks_a_lotus_in_one_and_a_half_seconds_and_the_next_in_less() {
    let (mut s, [rad, _]) = pool_duel();
    grow_lotuses(&mut s, 6);
    s.hero(rad).at(DOTA_LOTUS_POOLS[0]);
    let (mut intervals, mut last_t) = (Vec::new(), s.game_time());
    for remaining in (0..POOL_MAX_LOTUSES).rev() {
        wait_pool0(&mut s, rad, remaining, 3.0, "next lotus plucked");
        let now = s.game_time();
        intervals.push(now - last_t);
        last_t = now;
    }
    assert!((1400.ms()..=1600.ms()).contains(&intervals[0]));
    assert!(
        intervals.windows(2).all(|w| w[1] < w[0]),
        "strictly accelerating: {intervals:?}"
    );
    assert!((250.ms()..=380.ms()).contains(&intervals[5]));
    assert_eq!(lotuses_of(&s, rad), [(GREATER, 1)]);
}

#[test]
fn leaving_a_pool_ends_the_row_so_the_next_lotus_takes_as_long_as_the_first() {
    let (mut s, [rad, _]) = pool_duel();
    grow_lotuses(&mut s, 6);
    s.hero(rad).at(DOTA_LOTUS_POOLS[0]);
    wait_pool0(&mut s, rad, 4, 3.5, "two plucked in a row");

    s.hero(rad).at(pt(9000, 9000));
    s.advance(150.ms());
    let before = pool0_lotuses(&s, rad);
    s.hero(rad).at(DOTA_LOTUS_POOLS[0]);
    s.advance(1150.ms());
    assert_eq!(pool0_lotuses(&s, rad), before);
    s.advance(500.ms());
    assert_eq!(pool0_lotuses(&s, rad), before - 1);
}

#[test]
fn an_enemy_hero_in_the_pool_runs_the_countdown_back_until_it_leaves() {
    let (mut s, [rad, dire]) = pool_duel();
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    s.hero(rad).at(spot).stop();
    s.hero(dire).at(spot + pt(80, 0)).stop();
    s.advance(6.s());
    assert_eq!(pool0_lotuses(&s, rad), 3);

    s.hero(dire).at(pt(9000, 9000));
    wait_pool0(&mut s, rad, 2, 2.0, "plucks once enemy leaves");
}

#[test]
fn a_banished_enemy_in_the_pool_does_not_hold_it_against_a_plucker() {
    let (mut s, [rad, dire]) = pool_world([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(7)
            .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]);
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    s.hero(rad).at(spot).stop();
    s.hero(dire).at(spot + pt(85, 0)).stop();
    s.hero(rad)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, dire)
        .until_cast_within(2.s());
    wait_pool0(&mut s, rad, 2, 2.0, "plucked while enemy banished");
    assert_eq!(lotuses_of(&s, rad), [(HEALING, 1)]);
}

#[test]
fn a_banished_hero_alone_in_the_pool_plucks_nothing() {
    let (mut s, [rad, dire]) = pool_world([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::OBSIDIAN_DESTROYER)
            .level(7)
            .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
    ]);
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    s.hero(rad).at(spot).stop();
    s.hero(dire).at(spot + pt(450, 0)).stop();
    s.hero(dire)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, rad)
        .until_cast_within(2.s());
    s.hero(dire).at(pt(9000, 9000));
    s.advance(3.5.s());
    assert_eq!(pool0_lotuses(&s, rad), 3);
    assert!(lotuses_of(&s, rad).is_empty());
}

#[test]
fn a_cycloned_enemy_in_the_pool_still_holds_it_against_a_plucker() {
    let (mut s, [rad, dire]) = pool_duel();
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    s.hero(rad).at(spot).stop().item("item_cyclone");
    s.hero(dire).at(spot + pt(85, 0)).stop();
    s.hero(rad)
        .use_item_on("item_cyclone", dire)
        .until_cast_within(2.s());
    s.advance(2.3.s());
    assert_eq!(pool0_lotuses(&s, rad), 3);
}

#[test]
fn a_hero_with_no_room_for_a_lotus_does_not_pluck_and_does_not_hold_the_pool_against_an_ally() {
    let (mut s, [full, roomy, _]) = pool_world([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]);
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    for _ in 0..9 {
        s.hero(full).item("item_branches");
    }
    s.hero(full).at(spot).stop();
    s.advance(3.s());
    assert_eq!(pool0_lotuses(&s, full), 3);

    s.hero(roomy).at(spot + pt(70, 0)).stop();
    wait_pool0(
        &mut s,
        roomy,
        2,
        2.0,
        "roomy ally plucks despite full-bag ally",
    );
    assert_eq!(lotuses_of(&s, roomy), [(HEALING, 1)]);
    assert!(lotuses_of(&s, full).is_empty());
}

#[test]
fn a_lotus_goes_to_one_of_the_allies_standing_in_the_pool_at_random() {
    let (mut got, spot) = ([0u32; 2], DOTA_LOTUS_POOLS[0]);
    for seed in 0..12u64 {
        let (mut s, [a0, a1]) = pool_world_seed(
            Some(seed),
            false,
            [
                Seat::rad(HeroId::SHADOW_FIEND),
                Seat::rad(HeroId::SHADOW_FIEND),
            ],
        );
        grow_lotuses(&mut s, 1);
        s.hero(a0).at(spot + pt(-40, 0)).stop();
        s.hero(a1).at(spot + pt(40, 0)).stop();
        wait_pool0(&mut s, a0, 0, 2.0, "lotus plucked");
        got[0] += lotuses_of(&s, a0).len() as u32;
        got[1] += lotuses_of(&s, a1).len() as u32;
    }
    assert_eq!(got[0] + got[1], 12);
    assert!(got[0] > 0 && got[1] > 0, "both allies get some: {got:?}");
}

#[test]
fn a_hero_eats_a_lotus_at_once_for_125_health_and_mana_and_waits_five_seconds_for_the_next() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).item(HEALING).item(HEALING).set_pools(25, 0);
    let rad_id = s.view(rad).id;
    let ev = s.measure(rad, |s| {
        s.hero(rad).use_item(HEALING).until_cast_within(1.s());
    });
    let mended: Vec<(i32, i32)> = ev
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                mana,
                ..
            } if target == rad_id => Some((amount, mana)),
            _ => None,
        })
        .collect();
    assert_eq!(mended, [(125, 125)]);
    assert_eq!(s.view(rad).item(HEALING).charges, Some(1));
    s.hero(rad)
        .try_use_item(HEALING)
        .expect_rejected(RejectReason::OnCooldown);
    s.advance(5.1.s());
    s.hero(rad).try_use_item(HEALING).expect_accepted();
}

#[test]
fn the_wait_after_a_lotus_is_shared_by_all_three_kinds() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).item(HEALING).item(GREAT);
    s.hero(rad).use_item(HEALING).until_cast_within(1.s());
    s.hero(rad)
        .try_use_item(GREAT)
        .expect_rejected(RejectReason::OnCooldown);
}

#[test]
fn a_great_lotus_mends_400_and_may_be_eaten_by_an_ally_within_reach() {
    let (mut s, [one, ally, _]) = pool_world([
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(pt(7000, 9000))
            .item(GREAT),
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(pt(7350, 9000))
            .pools(5, 0),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]);
    let max_mana = s.view(ally).max_mana;
    let ev = s.measure(one, |s| {
        s.hero(one)
            .use_item_on(GREAT, ally)
            .until_cast_within(1.s());
    });
    assert_eq!(ev.heals().on(ally).total(), 400);
    assert_eq!(s.view(ally).mana, 400.min(max_mana));
}

#[test]
fn three_healing_lotuses_fold_into_a_great_one_wherever_they_come_from() {
    assert_eq!(assembled(&[(HEALING, 3)]), [(GREAT, 1)]);
}

#[test]
fn a_lotus_on_the_ground_is_taken_from_275_units() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let spot = s.view(rad).pos;
    s.hero(rad)
        .item(HEALING)
        .drop_item(HEALING, Target::Pos(spot));
    s.wait_until(1.s(), "lotus dropped", |s| {
        s.loot_id(rad, HEALING).is_some()
    });
    let loot_id = s.loot_id(rad, HEALING).unwrap();

    const { assert!(LOTUS_TAKE_RANGE > rules::TAKE_ITEM_RANGE) };
    let away = pt(spot.x.to_int() - 260, spot.y.to_int());
    s.hero(rad).at(away).stop().take(Target::Unit(loot_id));
    s.wait_until(1.s(), "lotus taken from 260u", |s| {
        !lotuses_of(s, rad).is_empty()
    });
    assert_eq!(lotuses_of(&s, rad), [(HEALING, 1)]);
    assert_eq!(s.view(rad).pos, away, "hero did not walk");
}

#[test]
fn a_pool_never_holds_more_than_six_lotuses_whatever_the_time() {
    let (mut s, [rad, _]) = pool_duel();
    let mut tier = LotusTier::Healing;
    for minute in (3..=120).step_by(3) {
        cross_minute(&mut s, minute);
        let (t, n) = pool0_state(&s, rad);
        assert!(n <= POOL_MAX_LOTUSES && t >= tier);
        tier = t;
    }
    assert_eq!(pool0_state(&s, rad), (LotusTier::Greater, POOL_MAX_LOTUSES));
}

#[test]
fn three_healing_lotuses_in_any_stacks_make_a_great_one_and_the_rest_stay() {
    assert_eq!(assembled(&[(HEALING, 3)]), [(GREAT, 1)]);
    assert_eq!(assembled(&[(HEALING, 2), (HEALING, 1)]), [(GREAT, 1)]);
    assert_eq!(assembled(&[(HEALING, 2)]), [(HEALING, 2)]);
    let four = assembled(&[(HEALING, 3), (HEALING, 1)]);
    assert_eq!(four.len(), 2);
    assert!(four.contains(&(GREAT, 1)) && four.contains(&(HEALING, 1)));
}

#[test]
fn two_great_lotuses_make_a_greater_one_in_one_stack_or_two() {
    assert_eq!(assembled(&[(GREAT, 2)]), [(GREATER, 1)]);
    assert_eq!(assembled(&[(GREAT, 1), (GREAT, 1)]), [(GREATER, 1)]);
    assert_eq!(assembled(&[(GREAT, 1)]), [(GREAT, 1)]);
    let three = assembled(&[(GREAT, 2), (GREAT, 1)]);
    assert!(three.contains(&(GREATER, 1)) && three.contains(&(GREAT, 1)));
}

#[test]
fn lotuses_build_up_through_every_tier_as_they_arrive() {
    let nine = assembled(&[(HEALING, 9)]);
    assert_eq!(nine.len(), 2);
    assert!(nine.contains(&(GREATER, 1)) && nine.contains(&(GREAT, 1)));
    assert_eq!(assembled(&[(HEALING, 18)]), [(GREATER, 3)]);
}

#[test]
fn three_greater_lotuses_and_a_cheese_make_royale_with_cheese() {
    let royale = [(ItemId::ROYALE_WITH_CHEESE, 1)];
    assert_eq!(assembled(&[(GREATER, 3), (ItemId::CHEESE, 1)]), royale);
    assert_eq!(
        assembled(&[(ItemId::CHEESE, 1), (GREATER, 1), (GREATER, 2)]),
        royale
    );
    assert_eq!(
        assembled(&[(GREATER, 2), (ItemId::CHEESE, 1)]),
        [(GREATER, 2), (ItemId::CHEESE, 1)]
    );
    assert_eq!(assembled(&[(GREATER, 3)]), [(GREATER, 3)]);
    assert_eq!(
        assembled(&[(GREAT, 1), (ItemId::CHEESE, 1)]),
        [(GREAT, 1), (ItemId::CHEESE, 1)]
    );
}

#[test]
fn royale_with_cheese_takes_the_charges_of_its_recipe_and_leaves_the_rest() {
    let left = assembled(&[(GREATER, 3), (ItemId::CHEESE, 2)]);
    assert_eq!(left.len(), 2);
    assert!(left.contains(&(ItemId::ROYALE_WITH_CHEESE, 1)) && left.contains(&(ItemId::CHEESE, 1)));
}

#[test]
fn eighteen_healing_lotuses_and_a_cheese_build_all_the_way_up_to_royale_with_cheese() {
    assert_eq!(
        assembled(&[(HEALING, 18), (ItemId::CHEESE, 1)]),
        [(ItemId::ROYALE_WITH_CHEESE, 1)]
    );
}

#[test]
fn a_cheese_a_cheat_hands_out_combines_with_the_lotuses_a_hero_holds() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad)
        .item(GREATER)
        .item(GREATER)
        .item(GREATER)
        .item(ItemId::CHEESE);
    s.advance(100.ms());
    assert_eq!(held_items(&s, rad), [(ItemId::ROYALE_WITH_CHEESE, 1)]);
}

#[test]
fn cheese_is_eaten_for_2500_health_and_1500_mana_on_a_wait_of_its_own() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad)
        .level(25)
        .item(ItemId::CHEESE)
        .item(ItemId::CHEESE)
        .item(HEALING)
        .set_pools(1, 0);
    let (max_hp, max_mana, hp0) = (s.view(rad).max_hp, s.view(rad).max_mana, s.view(rad).hp);
    s.hero(rad)
        .use_item(ItemId::CHEESE)
        .until_cast_within(1.s());
    // Restores 2500 health and 1500 mana at once, up to the maxima.
    assert_eq!(s.view(rad).hp, (hp0 + 2500).min(max_hp));
    assert_eq!(s.view(rad).mana, 1500.min(max_mana));
    assert_eq!(s.view(rad).item(ItemId::CHEESE).charges, Some(1));
    s.hero(rad)
        .try_use_item(ItemId::CHEESE)
        .expect_rejected(RejectReason::OnCooldown);
    s.hero(rad).try_use_item(HEALING).expect_accepted();
    s.advance(40.5.s());
    s.hero(rad).try_use_item(ItemId::CHEESE).expect_accepted();
}

#[test]
fn royale_with_cheese_is_eaten_for_3000_health_and_2000_mana() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad)
        .level(30)
        .item(ItemId::ROYALE_WITH_CHEESE)
        .set_pools(1, 0);
    let (max_hp, max_mana, hp0) = (s.view(rad).max_hp, s.view(rad).max_mana, s.view(rad).hp);
    s.hero(rad)
        .use_item(ItemId::ROYALE_WITH_CHEESE)
        .until_cast_within(1.s());
    // Restores 3000 health and 2000 mana at once, up to the maxima.
    assert_eq!(s.view(rad).hp, (hp0 + 3000).min(max_hp));
    assert_eq!(s.view(rad).mana, 2000.min(max_mana));
    assert!(!s.view(rad).has_item(ItemId::ROYALE_WITH_CHEESE));
}

#[test]
fn a_cheese_may_not_be_aimed_at_an_ally_as_a_lotus_may() {
    let (mut s, [user, ally]) = pool_world([
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(pt(7000, 9000))
            .item(ItemId::CHEESE)
            .item(HEALING),
        Seat::rad(HeroId::SHADOW_FIEND).at(pt(7200, 9000)),
    ]);
    s.hero(user)
        .try_use_item_on(ItemId::CHEESE, ally)
        .expect_any_rejected();
    s.hero(user)
        .try_use_item_on(HEALING, ally)
        .expect_accepted();
}

#[test]
fn a_lotus_locked_against_combining_takes_no_part_in_a_build_until_it_is_unlocked() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad)
        .item(HEALING)
        .item(HEALING)
        .set_combine_lock(HEALING, true)
        .item(HEALING);
    s.advance(150.ms());
    assert!(!s.view(rad).has_item(GREAT));
    s.hero(rad).set_combine_lock(HEALING, false);
    s.advance(150.ms());
    assert_eq!(held_items(&s, rad), [(GREAT, 1)]);
}

#[test]
fn a_cheese_or_greater_lotuses_locked_against_combining_keep_royale_from_being_built() {
    for lock_item in [GREATER, ItemId::CHEESE] {
        let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        s.hero(rad)
            .item(GREATER)
            .item(GREATER)
            .item(ItemId::CHEESE)
            .set_combine_lock(lock_item, true)
            .item(GREATER);
        s.advance(150.ms());
        assert!(!s.view(rad).has_item(ItemId::ROYALE_WITH_CHEESE));
        s.hero(rad).set_combine_lock(lock_item, false);
        s.advance(150.ms());
        assert_eq!(held_items(&s, rad), [(ItemId::ROYALE_WITH_CHEESE, 1)]);
    }
}

#[test]
fn team_replay_counts_a_scheduled_lotus_growth_while_the_pool_stays_in_fog() {
    let pool = DOTA_LOTUS_POOLS[0];
    let (mut s, [axe, _]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            Seat::rad(HeroId::AXE).at(pool),
            Seat::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let pool_facts = |v: TeamView<'_>| {
        let u = v
            .units()
            .find(|u| u.kind == UnitKind::LotusPool && u.pos == pool)
            .unwrap();
        let p = v.pools.iter().find(|p| p.id == u.id).unwrap();
        let rules = dotaoss_core::default_rules(map_of(DOTA_ID));
        let sched = rules::Schedule {
            horn: rules.pregame_ticks.count(),
        };
        let clock = v.as_view().game_tick(rules.pregame_ticks).index();
        (
            p.lotuses,
            dotaoss_core::pool_tier(clock, sched),
            dotaoss_core::pool_next_in(p.lotuses, clock, sched),
        )
    };
    assert_eq!(pool_facts(s.view_of(axe)).0, 0);
    s.hero(axe).at(ARENA_WEST);
    s.set_game_time(179);
    s.advance(1.1.s());
    assert_eq!(pool_facts(s.view_of(axe)).0, 1);
    s.assert_replay_view_matches_at_current(Team::Radiant, pool_facts);
}

#[test]
fn lotus_pool_enemy_contest_requires_ability_to_pluck_matching_dota_742a() {
    // Live Dota 7.42a build 7029 verified:
    // - an enemy hero with all 9 inventory+backpack slots full of non-lotus items (cannot pluck)
    //   does NOT contest or rewind an opposing team's Lotus Pool progress;
    // - an enemy hero with 8 non-lotus items + 1 stackable Healing Lotus (9 slots full, CAN pluck)
    //   DOES contest and rewind an opposing team's Lotus Pool progress.
    let spot = DOTA_LOTUS_POOLS[0];

    // Case 1: 9 non-lotus items -> enemy cannot pluck and does not block Radiant.
    {
        let (mut s, [rad, dire]) = pool_world([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ]);
        for _ in 0..9 {
            s.hero(dire).item(ItemId::IRON_BRANCH);
        }
        grow_lotuses(&mut s, 1);
        s.hero(rad).at(spot + pt(-80, 0)).stop();
        s.hero(dire).at(spot + pt(80, 0)).stop();
        wait_pool0(
            &mut s,
            rad,
            0,
            2.0,
            "Radiant plucks unblocked by full non-lotus enemy",
        );
        assert_eq!(lotuses_of(&s, rad), [(HEALING, 1)]);
    }

    // Case 2: 8 non-lotus items + 1 Healing Lotus (stackable) -> enemy CAN pluck and DOES contest.
    {
        let (mut s, [rad, dire]) = pool_world([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ]);
        s.hero(dire).item(HEALING);
        for _ in 0..8 {
            s.hero(dire).item(ItemId::IRON_BRANCH);
        }
        grow_lotuses(&mut s, 1);
        s.hero(rad).at(spot + pt(-80, 0)).stop();
        s.advance(600.ms());
        s.hero(dire).at(spot + pt(80, 0)).stop();
        s.advance(1.2.s());
        assert!(
            lotuses_of(&s, rad).is_empty(),
            "enemy with stackable lotus in a full 9-slot bag must contest and rewind the pool"
        );
        s.hero(dire).at(ARENA_EAST).stop();
        wait_pool0(
            &mut s,
            rad,
            0,
            2.0,
            "Radiant plucks once stackable enemy leaves",
        );
        assert_eq!(lotuses_of(&s, rad), [(HEALING, 1)]);
    }
}

/// Dota accepts an explicit self target for Famango. The ordinary aim check in
/// `crates/dotaoss_core/src/order_rules.rs:251` refuses the optional unit target.
#[test]
fn dotaoss_bug_famango_accepts_an_explicit_self_target() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_famango")
            .mana(50)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(axe)
        .try_use_item_on("item_famango", axe)
        .allow_rejected();
    s.advance(166.ms());
    s.observe(axe).item("item_famango").has.assert_false();
}

/// "Lotuses can no longer be picked up by Meepo clones, Arc Warden's Tempest Double or Dazzle's
/// Nothl Projection".
#[test]
#[ignore = "pv3 RED: a Tempest Double plucks Healing Lotuses"]
fn tempest_double_does_not_pluck_a_healing_lotus() {
    let pool = dotaoss_core::DOTA_LOTUS_POOLS[0];
    let (mut s, [arc, _]) = TestServer::builder()
        .map(dotaoss_core::DOTA_ID)
        .no_creeps()
        .rule(|rules| rules.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools))
        .seats([
            Seat::rad(HeroId::ARC_WARDEN)
                .level(18)
                .learn(AbilityId::TEMPEST_DOUBLE, 3),
            Seat::dire(HeroId::AXE),
        ])
        .build();
    s.hero(arc).at(dotaoss_testkit::offset(pool, 0, 600));
    s.set_game_time(179);
    s.wait_for_game_clock(180, 3.s());
    s.hero(arc)
        .cast_on(
            AbilityId::TEMPEST_DOUBLE,
            dotaoss_testkit::offset(pool, 0, 500),
        )
        .until_cast();
    let double = s.summoned(
        arc,
        AbilityId::TEMPEST_DOUBLE,
        "npc_dota_hero_arc_warden",
        0,
    );
    s.unit(double).at(dotaoss_testkit::offset(pool, 0, 150));
    s.advance(4.s());
    assert!(
        !s.unit_view(double)
            .has_item(dotaoss_proto::ItemId::HEALING_LOTUS),
        "the double holds a Healing Lotus"
    );
}
