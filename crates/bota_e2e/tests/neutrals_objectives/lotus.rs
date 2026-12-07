//! Lotus Pools on the Dota 7.42a map: pool growth schedule, tier upgrades, fog visibility,
//! pluck acceleration/reset, enemy/banish/cyclone contention, full-bag skip, random ally award,
//! lotus/Cheese/Royale consumption & shared/independent cooldowns, 275u ground pickup reach,
//! automatic charge-recipe assembly, and combine-lock behavior.

use bota_core::{
    DOTA_ID, DOTA_LOTUS_POOLS, GREAT_AFTER_HORN, GREATER_AFTER_HORN, LOTUS_TAKE_RANGE,
    POOL_MAX_LOTUSES, map_of, rules,
};
use bota_proto::{
    AbilityId, EventKind, HeroId, ItemId, LotusTier, ObjectiveKind, ObjectiveSet, RejectReason,
    RulePreset, RuneSet, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{SeatHandle, SeatSpec, TestServer, ms, secs};

const HEALING: ItemId = ItemId::HEALING_LOTUS;
const GREAT: ItemId = ItemId::GREAT_HEALING_LOTUS;
const GREATER: ItemId = ItemId::GREATER_HEALING_LOTUS;

fn pool_duel() -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::NONE;
            r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools);
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build()
}

fn cross_minute(s: &mut TestServer, minute: u32) -> Vec<LotusTier> {
    let target = (minute * 60) as i32;
    let prev = s.spectator().recent_events().len();
    s.set_game_time(minute * 60 - 1);
    s.wait_for_game_clock(target, secs(3.0));
    s.spectator()
        .recent_events()
        .iter()
        .skip(prev)
        .filter_map(|e| match e.kind {
            EventKind::LotusGrown { tier, .. } => Some(tier),
            _ => None,
        })
        .collect()
}

/// Grows `count` (1..=6) Healing Lotuses in both pools via natural 3-minute schedule boundaries.
fn grow_lotuses(s: &mut TestServer, count: u8) {
    for round in 1..=u32::from(count) {
        cross_minute(s, round * 3);
    }
}

fn lotuses_of(s: &TestServer, seat: SeatHandle) -> Vec<(ItemId, u8)> {
    s.view(seat)
        .items
        .iter()
        .flatten()
        .filter(|it| [HEALING, GREAT, GREATER].contains(&it.id))
        .map(|it| (it.id, it.charges.unwrap_or(1)))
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
    s.advance(ms(100));
    held_items(&s, rad)
}

#[test]
fn two_pools_stand_at_the_dota_spots_empty_and_neutral() {
    let (s, [rad, _]) = pool_duel();
    for &spot in &DOTA_LOTUS_POOLS {
        let pool = s.pool_near(rad, spot).expect("pool view at spot");
        assert_eq!((pool.tier, pool.lotuses), (LotusTier::Healing, 0));
        let unit = s.view_of(rad).unit(pool.id).expect("pool unit");
        assert_eq!(unit.kind, UnitKind::LotusPool);
        assert_eq!(unit.team, Team::Neutral);
        assert!(unit.max_hp > 0, "a building with health");
    }
    assert_eq!(map_of(DOTA_ID).lotus_pools.len(), 2);

    // Default Dota rules include Lotus Pools; Solo Mid omits them.
    let (default_s, [dr, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert_eq!(default_s.view_of(dr).as_view().pools.len(), 2);

    let (solo_s, [sr, _]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(solo_s.view_of(sr).as_view().pools.is_empty());
}

#[test]
fn a_pool_grows_a_lotus_every_three_minutes_from_3_00_up_to_six() {
    let (mut s, [rad, _]) = pool_duel();
    let spot = DOTA_LOTUS_POOLS[0];
    s.set_game_time(177);
    s.advance(secs(1.0));
    assert_eq!(s.pool_near(rad, spot).unwrap().lotuses, 0);

    for (round, minute) in [3, 6, 9, 12, 15, 18].into_iter().enumerate() {
        let grown = cross_minute(&mut s, minute);
        assert_eq!(
            grown,
            vec![LotusTier::Healing; 2],
            "one in each pool at {minute}:00"
        );
        let p = s.pool_near(rad, spot).unwrap();
        assert_eq!((p.tier, p.lotuses), (LotusTier::Healing, round as u8 + 1));

        let prev = s.spectator().recent_events().len();
        s.advance(secs(1.0));
        let between = s
            .spectator()
            .recent_events()
            .iter()
            .skip(prev)
            .filter(|e| matches!(e.kind, EventKind::LotusGrown { .. }))
            .count();
        assert_eq!(between, 0, "none between marks");
    }

    let at_21 = cross_minute(&mut s, 21);
    assert!(at_21.is_empty(), "a full pool grows no more");
    assert_eq!(s.pool_near(rad, spot).unwrap().lotuses, POOL_MAX_LOTUSES);
}

#[test]
fn both_sides_are_told_what_both_pools_hold_wherever_their_heroes_are() {
    let (mut s, [rad, dire]) = pool_duel();
    cross_minute(&mut s, 3);
    for viewer in [rad, dire] {
        let view = s.view_of(viewer);
        let raw = view.as_view();
        assert_eq!(raw.pools.len(), 2);
        assert!(raw.pools.iter().all(|pool| pool.lotuses == 1
            && pool.tier == LotusTier::Healing
            && pool.next_in.is_some_and(|t| t > 0)));
        for pool in &raw.pools {
            assert!(
                raw.units.iter().any(|u| u.id == pool.id),
                "the pool itself is in the view of a side with no hero near"
            );
        }
    }
}

#[test]
fn greater_lotuses_grow_from_50_00_rounding_up_what_a_pool_holds() {
    let great_min = GREAT_AFTER_HORN / (60 * rules::TICKS_PER_SECOND);
    let greater_min = GREATER_AFTER_HORN / (60 * rules::TICKS_PER_SECOND);
    assert_eq!((great_min, greater_min), (50, 50));
    let (mut s, [rad, _]) = pool_duel();
    let spot = DOTA_LOTUS_POOLS[0];

    // Grow 4 Healing Lotuses (at 3, 6, 9, 12 min); stays Healing through 49:59.
    grow_lotuses(&mut s, 4);
    assert_eq!(
        (
            s.pool_near(rad, spot).unwrap().tier,
            s.pool_near(rad, spot).unwrap().lotuses
        ),
        (LotusTier::Healing, 4)
    );
    let grown_at_48 = cross_minute(&mut s, 48);
    assert_eq!(grown_at_48, vec![LotusTier::Healing; 2]);
    assert_eq!(
        (
            s.pool_near(rad, spot).unwrap().tier,
            s.pool_near(rad, spot).unwrap().lotuses
        ),
        (LotusTier::Healing, 5)
    );

    // Dota 7.42a (build 6997): crossing 50:00 jumps directly from Healing to Greater Healing
    // Lotuses, rounding up existing lotuses (5 Healing -> ceil(5/3)=2 Great -> ceil(2/2)=1 Greater).
    cross_minute(&mut s, greater_min);
    let p = s.pool_near(rad, spot).unwrap();
    assert_eq!(
        (p.tier, p.lotuses),
        (LotusTier::Greater, 1),
        "five healing lotuses round up to one greater lotus at {greater_min}:00"
    );

    // Next 3-minute growth mark (51:00) grows a Greater Healing Lotus directly.
    let next_greater_growth = ((greater_min / 3) + 1) * 3;
    let grown = cross_minute(&mut s, next_greater_growth);
    assert_eq!(grown, vec![LotusTier::Greater; 2]);
    let p = s.pool_near(rad, spot).unwrap();
    assert_eq!((p.tier, p.lotuses), (LotusTier::Greater, 2));
}

#[test]
fn a_hero_in_a_pool_plucks_a_lotus_in_one_and_a_half_seconds_and_the_next_in_less() {
    let (mut s, [rad, _]) = pool_duel();
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 6);
    s.hero(rad).at(spot);
    let mut intervals = Vec::new();
    let mut last_t = s.game_time();
    for remaining in (0..POOL_MAX_LOTUSES).rev() {
        s.wait_until(secs(3.0), "next lotus plucked", |s| {
            s.pool_near(rad, spot).unwrap().lotuses == remaining
        });
        let now = s.game_time();
        intervals.push(now - last_t);
        last_t = now;
    }
    assert_eq!(intervals.len(), 6);
    // Expected ~1.5s, 1.05s, 0.74s, 0.51s, 0.36s, 0.30s — strictly accelerating down to 0.3s.
    assert!(
        intervals[0] >= ms(1400) && intervals[0] <= ms(1600),
        "first pluck ~1.5s: {:?}",
        intervals[0]
    );
    for pair in intervals.windows(2) {
        assert!(
            pair[1] < pair[0],
            "each consecutive pluck is faster than the previous: {intervals:?}"
        );
    }
    assert!(
        intervals[5] >= ms(250) && intervals[5] <= ms(380),
        "sixth pluck hits ~0.3s floor: {:?}",
        intervals[5]
    );
    // Six healing lotuses fold (3+3 -> 2 Great -> 1 Greater).
    assert_eq!(lotuses_of(&s, rad), vec![(GREATER, 1)]);
}

#[test]
fn leaving_a_pool_ends_the_row_so_the_next_lotus_takes_as_long_as_the_first() {
    let (mut s, [rad, _]) = pool_duel();
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 6);
    s.hero(rad).at(spot);
    s.wait_until(secs(3.5), "two plucked in a row", |s| {
        s.pool_near(rad, spot).unwrap().lotuses == 4
    });

    // Leave the pool, wait briefly, then return: countdown resets to the full 1.5s first pluck.
    s.hero(rad).at(Vec2::from_ints(9000, 9000));
    s.advance(ms(150));
    let before = s.pool_near(rad, spot).unwrap().lotuses;
    s.hero(rad).at(spot);
    s.advance(ms(1150));
    assert_eq!(
        s.pool_near(rad, spot).unwrap().lotuses,
        before,
        "after leaving, it does not pluck at the accelerated 1.05s rate"
    );
    s.advance(ms(500));
    assert_eq!(
        s.pool_near(rad, spot).unwrap().lotuses,
        before - 1,
        "plucked after the full ~1.5s first-row time"
    );
}

#[test]
fn an_enemy_hero_in_the_pool_runs_the_countdown_back_until_it_leaves() {
    let (mut s, [rad, dire]) = pool_duel();
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    s.hero(rad).at(spot).stop();
    s.hero(dire).at(spot + Vec2::from_ints(80, 0)).stop();
    s.advance(secs(6.0));
    assert_eq!(
        s.pool_near(rad, spot).unwrap().lotuses,
        3,
        "nobody plucks while both sides stand there"
    );

    s.hero(dire).at(Vec2::from_ints(9000, 9000));
    s.wait_until(secs(2.0), "plucks once enemy leaves", |s| {
        s.pool_near(rad, spot).unwrap().lotuses == 2
    });
}

#[test]
fn a_banished_enemy_in_the_pool_does_not_hold_it_against_a_plucker() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::NONE;
            r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools);
        })
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    s.hero(rad).at(spot).stop();
    s.hero(dire).at(spot + Vec2::from_ints(85, 0)).stop();
    s.hero(rad)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, dire)
        .until_cast_within(secs(2.0));
    s.wait_until(secs(2.0), "plucked while enemy is banished", |s| {
        s.pool_near(rad, spot).unwrap().lotuses == 2
    });
    assert_eq!(lotuses_of(&s, rad), vec![(HEALING, 1)]);
}

#[test]
fn a_banished_hero_alone_in_the_pool_plucks_nothing() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::NONE;
            r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools);
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::OBSIDIAN_DESTROYER)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
        ])
        .build();
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    s.hero(rad).at(spot).stop();
    s.hero(dire).at(spot + Vec2::from_ints(450, 0)).stop();
    s.hero(dire)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, rad)
        .until_cast_within(secs(2.0));
    s.hero(dire).at(Vec2::from_ints(9000, 9000));
    s.advance(secs(3.5));
    assert_eq!(s.pool_near(rad, spot).unwrap().lotuses, 3);
    assert!(lotuses_of(&s, rad).is_empty());
}

#[test]
fn a_cycloned_enemy_in_the_pool_still_holds_it_against_a_plucker() {
    let (mut s, [rad, dire]) = pool_duel();
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    s.hero(rad).at(spot).stop().item("item_cyclone");
    s.hero(dire).at(spot + Vec2::from_ints(85, 0)).stop();
    s.hero(rad)
        .use_item_on("item_cyclone", dire)
        .until_cast_within(secs(2.0));
    s.advance(secs(2.3));
    assert_eq!(
        s.pool_near(rad, spot).unwrap().lotuses,
        3,
        "nobody plucks under Cyclone"
    );
}

#[test]
fn a_hero_with_no_room_for_a_lotus_does_not_pluck_and_does_not_hold_the_pool_against_an_ally() {
    let (mut s, [full, roomy, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::NONE;
            r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools);
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let spot = DOTA_LOTUS_POOLS[0];
    grow_lotuses(&mut s, 3);
    for _ in 0..9 {
        s.hero(full).item("item_branches");
    }
    s.hero(full).at(spot).stop();
    s.advance(secs(3.0));
    assert_eq!(
        s.pool_near(full, spot).unwrap().lotuses,
        3,
        "a full bag takes none"
    );

    s.hero(roomy).at(spot + Vec2::from_ints(70, 0)).stop();
    s.wait_until(secs(2.0), "roomy ally plucks despite full-bag ally", |s| {
        s.pool_near(roomy, spot).unwrap().lotuses == 2
    });
    assert_eq!(lotuses_of(&s, roomy), vec![(HEALING, 1)]);
    assert!(lotuses_of(&s, full).is_empty());
}

#[test]
fn a_lotus_goes_to_one_of_the_allies_standing_in_the_pool_at_random() {
    let mut got = [0u32; 2];
    let spot = DOTA_LOTUS_POOLS[0];
    for seed in 0..12u64 {
        let (mut s, [a0, a1]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_spectator()
            .seed(seed)
            .rule(|r| {
                r.runes = RuneSet::NONE;
                r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools);
            })
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
            ])
            .build();
        grow_lotuses(&mut s, 1);
        s.hero(a0).at(spot + Vec2::from_ints(-40, 0)).stop();
        s.hero(a1).at(spot + Vec2::from_ints(40, 0)).stop();
        s.wait_until(secs(2.0), "lotus plucked by one ally", |s| {
            s.pool_near(a0, spot).unwrap().lotuses == 0
        });
        got[0] += lotuses_of(&s, a0).len() as u32;
        got[1] += lotuses_of(&s, a1).len() as u32;
    }
    assert_eq!(got[0] + got[1], 12, "one lotus each time");
    assert!(got[0] > 0 && got[1] > 0, "both allies get some: {got:?}");
}

#[test]
fn a_hero_eats_a_lotus_at_once_for_125_health_and_mana_and_waits_five_seconds_for_the_next() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).item(HEALING).item(HEALING).set_pools(25, 0);
    let rad_id = s.view(rad).id;
    let mark = s.checkpoint();
    s.hero(rad).use_item(HEALING).until_cast_within(secs(1.0));
    let mended: Vec<(i32, i32)> = s
        .events_for(rad)
        .since(mark)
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
    assert_eq!(mended, [(125, 125)], "125 health and mana at once");
    assert_eq!(s.view(rad).item(HEALING).charges, Some(1));
    s.hero(rad)
        .try_use_item(HEALING)
        .expect_rejected(RejectReason::OnCooldown);
    s.advance(secs(5.1));
    s.hero(rad).try_use_item(HEALING).expect_accepted();
}

#[test]
fn the_wait_after_a_lotus_is_shared_by_all_three_kinds() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad).item(HEALING).item(GREAT);
    s.hero(rad).use_item(HEALING).until_cast_within(secs(1.0));
    s.hero(rad)
        .try_use_item(GREAT)
        .expect_rejected(RejectReason::OnCooldown);
}

#[test]
fn a_great_lotus_mends_400_and_may_be_eaten_by_an_ally_within_reach() {
    let (mut s, [one, ally, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .rule(|r| {
            r.runes = RuneSet::NONE;
            r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools);
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(Vec2::from_ints(7000, 9000)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(Vec2::from_ints(7350, 9000)),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.hero(one).item(GREAT);
    s.hero(ally).set_pools(5, 0);
    let ally_id = s.entity_of(one, ally).expect("ally visible");
    let max_mana = s.view(ally).max_mana;
    let mark = s.checkpoint();
    s.hero(one)
        .use_item_on(GREAT, ally)
        .until_cast_within(secs(1.0));
    let health_healed: Vec<i32> = s
        .events_for(one)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == ally_id => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(health_healed, [400], "400 health to ally");
    assert_eq!(s.view(ally).mana, 400.min(max_mana), "400 mana to top");
}

#[test]
fn three_healing_lotuses_fold_into_a_great_one_wherever_they_come_from() {
    assert_eq!(assembled(&[(HEALING, 3)]), vec![(GREAT, 1)]);
}

#[test]
fn a_lotus_on_the_ground_is_taken_from_275_units() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    let spot = s.view(rad).pos;
    s.hero(rad).item(HEALING);
    s.hero(rad).drop_item(HEALING, Target::Pos(spot));
    s.wait_until(secs(1.0), "lotus dropped", |s| {
        s.view_of(rad)
            .as_view()
            .loot
            .iter()
            .any(|l| l.item == HEALING)
    });
    let loot_id = s
        .view_of(rad)
        .as_view()
        .loot
        .iter()
        .find(|l| l.item == HEALING)
        .unwrap()
        .id;

    // 260u away: within lotus's 275u take range and beyond ordinary items' 150u range.
    const { assert!(LOTUS_TAKE_RANGE > rules::TAKE_ITEM_RANGE) };
    let away = Vec2::from_ints(spot.x.to_int() - 260, spot.y.to_int());
    s.hero(rad).at(away).stop();
    s.hero(rad).take(Target::Unit(loot_id));
    s.wait_until(secs(1.0), "lotus taken from 260u", |s| {
        !lotuses_of(s, rad).is_empty()
    });
    assert_eq!(lotuses_of(&s, rad), vec![(HEALING, 1)]);
    assert_eq!(s.view(rad).pos, away, "hero did not walk");
}

#[test]
fn a_pool_never_holds_more_than_six_lotuses_whatever_the_time() {
    let (mut s, [rad, _]) = pool_duel();
    let spot = DOTA_LOTUS_POOLS[0];
    let mut tier = LotusTier::Healing;
    // Step across every 3-minute growth mark through the 2-hour SetGameTime cap (including
    // both tier upgrade boundaries and saturated Greater-tier growth).
    for minute in (3..=120).step_by(3) {
        cross_minute(&mut s, minute);
        let p = s.pool_near(rad, spot).unwrap();
        assert!(
            p.lotuses <= POOL_MAX_LOTUSES,
            "{} lotuses at {minute}:00",
            p.lotuses
        );
        assert!(p.tier >= tier, "pool tier never goes back at {minute}:00");
        tier = p.tier;
    }
    let p = s.pool_near(rad, spot).unwrap();
    assert_eq!((p.tier, p.lotuses), (LotusTier::Greater, POOL_MAX_LOTUSES));
}

#[test]
fn three_healing_lotuses_in_any_stacks_make_a_great_one_and_the_rest_stay() {
    assert_eq!(assembled(&[(HEALING, 3)]), vec![(GREAT, 1)]);
    assert_eq!(assembled(&[(HEALING, 2), (HEALING, 1)]), vec![(GREAT, 1)]);
    assert_eq!(assembled(&[(HEALING, 2)]), vec![(HEALING, 2)]);
    let four = assembled(&[(HEALING, 3), (HEALING, 1)]);
    assert!(
        four.contains(&(GREAT, 1)) && four.contains(&(HEALING, 1)),
        "{four:?}"
    );
    assert_eq!(four.len(), 2);
}

#[test]
fn two_great_lotuses_make_a_greater_one_in_one_stack_or_two() {
    assert_eq!(assembled(&[(GREAT, 2)]), vec![(GREATER, 1)]);
    assert_eq!(assembled(&[(GREAT, 1), (GREAT, 1)]), vec![(GREATER, 1)]);
    assert_eq!(assembled(&[(GREAT, 1)]), vec![(GREAT, 1)]);
    let three = assembled(&[(GREAT, 2), (GREAT, 1)]);
    assert!(
        three.contains(&(GREATER, 1)) && three.contains(&(GREAT, 1)),
        "{three:?}"
    );
}

#[test]
fn lotuses_build_up_through_every_tier_as_they_arrive() {
    let nine = assembled(&[(HEALING, 9)]);
    assert!(
        nine.contains(&(GREATER, 1)) && nine.contains(&(GREAT, 1)),
        "{nine:?}"
    );
    assert_eq!(nine.len(), 2);
    assert_eq!(assembled(&[(HEALING, 18)]), vec![(GREATER, 3)]);
}

#[test]
fn three_greater_lotuses_and_a_cheese_make_royale_with_cheese() {
    assert_eq!(
        assembled(&[(GREATER, 3), (ItemId::CHEESE, 1)]),
        vec![(ItemId::ROYALE_WITH_CHEESE, 1)]
    );
    assert_eq!(
        assembled(&[(ItemId::CHEESE, 1), (GREATER, 1), (GREATER, 2)]),
        vec![(ItemId::ROYALE_WITH_CHEESE, 1)]
    );
    assert_eq!(
        assembled(&[(GREATER, 2), (ItemId::CHEESE, 1)]),
        vec![(GREATER, 2), (ItemId::CHEESE, 1)]
    );
    assert_eq!(assembled(&[(GREATER, 3)]), vec![(GREATER, 3)]);
    assert_eq!(
        assembled(&[(GREAT, 1), (ItemId::CHEESE, 1)]),
        vec![(GREAT, 1), (ItemId::CHEESE, 1)]
    );
}

#[test]
fn royale_with_cheese_takes_the_charges_of_its_recipe_and_leaves_the_rest() {
    let left = assembled(&[(GREATER, 3), (ItemId::CHEESE, 2)]);
    assert!(left.contains(&(ItemId::ROYALE_WITH_CHEESE, 1)), "{left:?}");
    assert!(left.contains(&(ItemId::CHEESE, 1)), "{left:?}");
    assert_eq!(left.len(), 2);
}

#[test]
fn eighteen_healing_lotuses_and_a_cheese_build_all_the_way_up_to_royale_with_cheese() {
    assert_eq!(
        assembled(&[(HEALING, 18), (ItemId::CHEESE, 1)]),
        vec![(ItemId::ROYALE_WITH_CHEESE, 1)]
    );
}

#[test]
fn a_cheese_a_cheat_hands_out_combines_with_the_lotuses_a_hero_holds() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    for _ in 0..3 {
        s.hero(rad).item(GREATER);
    }
    s.hero(rad).item(ItemId::CHEESE);
    s.advance(ms(100));
    assert_eq!(held_items(&s, rad), vec![(ItemId::ROYALE_WITH_CHEESE, 1)]);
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
    let max_hp = s.view(rad).max_hp;
    let max_mana = s.view(rad).max_mana;
    let hp_before = s.view(rad).hp;
    s.hero(rad)
        .use_item(ItemId::CHEESE)
        .until_cast_within(secs(1.0));
    assert!(
        (s.view(rad).hp - (hp_before + 2500).min(max_hp)).abs() <= 5,
        "2500 health: got {}, before={hp_before}, max={max_hp}",
        s.view(rad).hp
    );
    assert!(
        (s.view(rad).mana - 1500.min(max_mana)).abs() <= 5,
        "1500 mana: got {}, max={max_mana}",
        s.view(rad).mana
    );
    assert_eq!(s.view(rad).item(ItemId::CHEESE).charges, Some(1));
    s.hero(rad)
        .try_use_item(ItemId::CHEESE)
        .expect_rejected(RejectReason::OnCooldown);

    // Cheese's cooldown is independent of Lotus's: a lotus can be eaten immediately.
    s.hero(rad).try_use_item(HEALING).expect_accepted();
    s.advance(secs(40.5));
    s.hero(rad).try_use_item(ItemId::CHEESE).expect_accepted();
}

#[test]
fn royale_with_cheese_is_eaten_for_3000_health_and_2000_mana() {
    let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(rad)
        .level(30)
        .item(ItemId::ROYALE_WITH_CHEESE)
        .set_pools(1, 0);
    let max_hp = s.view(rad).max_hp;
    let max_mana = s.view(rad).max_mana;
    let hp_before = s.view(rad).hp;
    s.hero(rad)
        .use_item(ItemId::ROYALE_WITH_CHEESE)
        .until_cast_within(secs(1.0));
    assert!(
        (s.view(rad).hp - (hp_before + 3000).min(max_hp)).abs() <= 5,
        "3000 health: got {}, before={hp_before}, max={max_hp}",
        s.view(rad).hp
    );
    assert!(
        (s.view(rad).mana - 2000.min(max_mana)).abs() <= 5,
        "2000 mana: got {}, max={max_mana}",
        s.view(rad).mana
    );
    assert!(
        !s.view(rad).has_item(ItemId::ROYALE_WITH_CHEESE),
        "single charge spent"
    );
}

#[test]
fn a_cheese_may_not_be_aimed_at_an_ally_as_a_lotus_may() {
    let (mut s, [user, ally]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(Vec2::from_ints(7000, 9000)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(Vec2::from_ints(7200, 9000)),
        ])
        .build();
    s.hero(user).item(ItemId::CHEESE).item(HEALING);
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
    s.hero(rad).item(HEALING).item(HEALING);
    s.hero(rad).set_combine_lock(HEALING, true);
    s.hero(rad).item(HEALING);
    s.advance(ms(150));
    assert!(
        !s.view(rad).has_item(GREAT),
        "locked healing lotuses do not combine into a Great Lotus"
    );
    s.hero(rad).set_combine_lock(HEALING, false);
    s.advance(ms(150));
    assert_eq!(held_items(&s, rad), vec![(GREAT, 1)]);
}

#[test]
fn a_cheese_or_greater_lotuses_locked_against_combining_keep_royale_from_being_built() {
    for lock_item in [GREATER, ItemId::CHEESE] {
        let (mut s, [rad, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
        s.hero(rad).item(GREATER).item(GREATER).item(ItemId::CHEESE);
        s.hero(rad).set_combine_lock(lock_item, true);
        s.hero(rad).item(GREATER);
        s.advance(ms(150));
        assert!(
            !s.view(rad).has_item(ItemId::ROYALE_WITH_CHEESE),
            "locking {lock_item:?} prevents Royale assembly"
        );
        s.hero(rad).set_combine_lock(lock_item, false);
        s.advance(ms(150));
        assert_eq!(
            held_items(&s, rad),
            vec![(ItemId::ROYALE_WITH_CHEESE, 1)],
            "unlocking {lock_item:?} builds Royale"
        );
    }
}

#[test]
fn team_replay_counts_a_scheduled_lotus_growth_while_the_pool_stays_in_fog() {
    use bota_core::DOTA_LOTUS_POOLS;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let pool = DOTA_LOTUS_POOLS[0];
    let (mut s, [axe, _sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(pool),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let pool_facts = |v: bota_testkit::TeamView<'_>| {
        let u = v
            .units()
            .find(|u| u.kind == UnitKind::LotusPool && u.pos == pool)
            .unwrap();
        let p = v.pools.iter().find(|p| p.id == u.id).unwrap();
        (p.lotuses, p.tier, p.next_in)
    };
    assert_eq!(pool_facts(s.view_of(axe)).0, 0);
    s.hero(axe).at(ARENA_WEST);
    s.set_game_time(179);
    s.advance(secs(1.1));
    assert_eq!(pool_facts(s.view_of(axe)).0, 1);
    s.assert_replay_view_matches_at_current(Team::Radiant, pool_facts);
}
