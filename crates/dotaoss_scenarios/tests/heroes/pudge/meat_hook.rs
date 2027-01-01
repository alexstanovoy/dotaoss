//! Meat Hook (`pudge_meat_hook`) tests for Pudge (`npc_dota_hero_pudge`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, TalentSlot, Team};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn meat_hook_ranks_pure_damage_mana_cd_talents_kaya_bkb_and_tp_cancel() {
    // Meat Hook: Pure 150/220/290/360 (+150 L15L TalentSlot::of::<2>() -> 510), mana 120,
    // CD 18/16/14/12s (-4s L20L TalentSlot::of::<4>() -> 8s), range 1300 (+100 Shard -> 1400),
    // pierces BKB (pulls + full Pure dmg), cancels enemy TP Scroll, scales with Kaya (+6% Pure!).
    // L20 Pudge + Energy Booster: INT 16+19*1.8 = 50.2 -> 50 -> max_mana = 75 + 50*12 + 250 = 925.
    let (mut s, [p, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(20)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(500).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_tpscroll",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Ranks 1..4 Pure damage (150/220/290/360), mana (925 - 120 = 805), CD (18/16/14/12s), pull to caster!
    for (exp_dmg, exp_cd_ms) in [
        (150, 18_000u64),
        (220, 16_000),
        (290, 14_000),
        (360, 12_000),
    ] {
        s.hero(p).learn(Ab::MEAT_HOOK, 1).refresh_hero(true, true);
        s.hero(foe)
            .at(arena_east(500))
            .hold()
            .refresh_hero(true, true);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(p)
            .cast_on(Ab::MEAT_HOOK, arena_east(500))
            .until_damage_on(foe);
        s.observe_damage_since(mk, foe).assert_eq(exp_dmg);
        s.observe(p).mana.assert_in(Interval::data(
            "Meat Hook remaining mana (925-120)",
            802..=808,
        ));
        s.observe(p)
            .ability(Ab::MEAT_HOOK)
            .cooldown
            .assert_in(Interval::data(
                "Meat Hook rank CD",
                Duration::from_millis(exp_cd_ms - 800)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        s.advance(0.6.s());
        s.observe(foe).pos.assert_within(
            ARENA_WEST,
            Interval::data("Meat Hook drags foe to Pudge", fx(0)..=fx(120)),
        );
    }

    // 2. Pierces BKB (pulls + full Pure 360 dmg) & cancels enemy TP Scroll!
    s.hero(p).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(500))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1200));
    s.advance(0.4.s());
    let mk_bkb = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(500))
        .until_damage_on(foe);
    s.observe_damage_since(mk_bkb, foe).assert_eq(360);
    s.advance(3.2.s());
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "BKB-piercing Hook cancelled TP and pulled foe to Pudge",
            fx(0)..=fx(120),
        ),
    );

    // 3. L15L (+150 dmg -> 510), L20L (-4s CD -> 8s), and Kaya (+6% Pure -> 510*1.06 = 540.6)!
    s.hero(p)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .item("item_kaya")
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(500))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let mk_tal = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(500))
        .until_damage_on(foe);
    s.observe_damage_since(mk_tal, foe)
        .assert_in(Interval::data(
            "R4 + L15L (510) * Kaya (+6% = ~541)",
            538..=544,
        ));
    s.observe(p)
        .ability(Ab::MEAT_HOOK)
        .cooldown
        .assert_in(Interval::data(
            "L20L Meat Hook CD = 8s",
            7200.ms()..=8100.ms(),
        ));
}

#[test]
fn meat_hook_shard_distance_damage_range_ally_save_creeps_ancients_and_linkens_lotus() {
    // Shard: +100 cast range (1400), +20% pull distance bonus Pure dmg (min 10), NO ally CD refund.
    // Ally save: pulls ally without damage or stun.
    // Lane creep & non-Ancient neutral: instant kill; Ancient Black Dragon: passes through untouched.
    // Point-targeted skillshot ignores Linken's Sphere and Lotus Orb!
    let (mut s, [p, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(10)
            .learn(Ab::MEAT_HOOK, 4)
            .shard()
            .item("item_energy_booster"),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, 220)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).level(1).east(1000).items([
            "item_sphere",
            "item_lotus_orb",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(p, Team::Dire, arena_offset(400, -140));
    let ancient = s.spawn_demo_neutral_at(p, NeutralKind::BlackDragon, arena_offset(400, 140));
    s.unit(creep).hold();
    s.unit(ancient).hold();
    s.advance(100.ms());

    // 1. Shard Hook at 1000u ignores Linken's + Lotus AND adds 20% distance bonus (~190 -> 550 Pure)!
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let mk_foe = s.checkpoint();
    let mk_p = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(1000))
        .until_damage_on(foe);
    s.advance(0.9.s());
    s.observe_damage_since(mk_foe, foe)
        .assert_in(Interval::data(
            "Shard R4 Hook at 1000u: 360 + ~190 distance bonus = ~550 Pure",
            535..=570,
        ));
    s.observe_damage_since(mk_p, p).assert_eq(0);
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Shard Hook pulled Linken+Lotus foe to Pudge",
            fx(0)..=fx(120),
        ),
    );

    // 2. Ally save: pulls ally from east(600) with 0 damage, no stun, and full 12s CD (no refund!).
    s.hero(foe).at(arena_east(1400)).hold();
    s.hero(ally).at(arena_east(600)).hold();
    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_ally = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(600))
        .until_cast();
    s.advance(1.1.s());
    s.observe_damage_since(mk_ally, ally).assert_eq(0);
    s.observe(ally).stunned.assert_false();
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data("Ally hooked to Pudge", fx(0)..=fx(120)),
    );
    s.observe(p)
        .ability(Ab::MEAT_HOOK)
        .cooldown
        .assert_in(Interval::data(
            "Shard ally hook keeps full 12s CD",
            10.s()..=12.s(),
        ));

    // 3. Lane creep instant-killed; Ancient Black Dragon passes through unharmed!
    s.hero(ally).at(arena_offset(0, 220)).hold();
    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_offset(400, -140))
        .until_cast();
    s.advance(0.9.s());
    s.observe(creep).alive.assert_false();

    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_anc = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_offset(400, 140))
        .until_cast();
    s.advance(1.1.s());
    s.observe(ancient).alive.assert_true();
    s.observe_damage_since(mk_anc, ancient).assert_eq(0);
}

#[test]
fn meat_hook_followthrough_states_latch_release_drag_phasing_and_first_tick_drag() {
    // Preserves and unifies the 4 VScript-clean Meat Hook mechanical parity tests:
    //   1. In-flight followthrough roots, mutes, and disarms Pudge without stunning him.
    //   2. Latch immediately frees Pudge from followthrough (muted=false, rooted=false).
    //   3. Hooked hero is stunned and phased while dragged back.
    //   4. First tick after latch does not teleport-jump the victim.
    let (mut s, [p, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1),
        Seat::dire(HeroId::SVEN).offset(0, 220),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. In-flight followthrough (throwing into empty space east(1300)): rooted+muted+disarmed, NOT stunned!
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(1300))
        .until_cast();
    s.advance(200.ms());
    s.observe(p).muted.assert_true();
    s.observe(p).stunned.assert_false();
    s.observe(p).rooted.assert_true();
    s.observe(p).disarmed.assert_true();
    s.advance(1.6.s());

    // 2. Latch on Sven at east(800): first tick stays at east(800), then Pudge is freed and Sven is stunned+phased!
    s.hero(p).refresh_hero(true, true);
    s.hero(foe).at(arena_east(800)).hold();
    s.advance(100.ms());
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_damage_on(foe);
    s.advance(33.ms());
    s.observe(foe).pos.assert_eq(arena_east(800));
    s.advance(167.ms());
    s.observe(p).muted.assert_false();
    s.observe(p).rooted.assert_false();
    s.observe(foe).stunned.assert_true();
    s.observe(foe).phased.assert_true();
}

/// Meat Hook drags its victim right in front of Pudge clear of his 24+24=48u hero hull without
/// displacing Pudge (without pinning Source 2's +29u radial clear-space search constant).
#[test]
fn meat_hook_sets_its_victim_down_clear_in_front_of_pudge() {
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(7)
            .learn(Ab::MEAT_HOOK, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .level(10)
            .east(500)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(500))
        .until_damage_on(foe);
    // Control: hooked where he stood.
    s.observe(foe).pos.assert_eq(arena_east(500));
    s.advance(1.s());
    s.observe(pudge).pos.assert_within(
        ARENA_WEST,
        Interval::data("Pudge stays at cast spot", fx(0)..=fx(8)),
    );
    s.observe(foe).pos.assert_outside(ARENA_WEST, fx(40));
    s.observe(foe).pos.assert_within(
        arena_east(62),
        Interval::data("clear in front of Pudge (42..=82u)", fx(0)..=fx(20)),
    );
}

#[test]
fn meat_hook_shard_bonus_is_20_percent_of_880_units_for_an_enemy_1000_away() {
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(10).learn(Ab::MEAT_HOOK, 4),
        Seat::dire(HeroId::LINA).east(1000).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Control: 360 without the Shard, at the same distance.
    let plain = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1000))
        .until_damage_on(foe);
    s.advance(1.s());
    s.observe_damage_since(plain, foe).assert_eq(360);

    s.hero(pudge).shard().refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(true, true)
        .at(arena_east(1000))
        .hold();
    s.advance(100.ms());
    let cast = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1000))
        .until_damage_on(foe);
    s.advance(1.s());
    // 360 of the hook and 20% of the way it flew until it touched her.
    s.observe_damage_since(cast, foe)
        .assert_in(Interval::data("360 + 0.2 * 880", 536..=536));
}

#[test]
fn meat_hook_continues_and_damages_target_when_pudge_dies_mid_flight() {
    // Positive control: while Pudge stays alive, R4 Meat Hook at 800u deals 360 Pure damage.
    // Failing contract: when Pudge is killed mid-flight, live Dota 7029 lets the hook finish its
    // flight and deal 360 Pure damage, while dotaoss despawns the hook immediately (0 damage).
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(7).learn(Ab::MEAT_HOOK, 4),
        Seat::dire(HeroId::AXE)
            .east(800)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: alive Pudge hook lands for 360 Pure.
    let m0 = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_damage_on(foe);
    s.advance(1.0.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::MEAT_HOOK)
        .assert_eq(360);

    // Reset, throw hook again, then kill Pudge mid-flight (~200ms after cast -> hook ~290u out).
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).at(arena_east(800)).refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_cast();
    s.advance(150.ms());
    s.set_hp(pudge, 100);
    s.hero(foe)
        .damage_on(pudge, 500, dotaoss_proto::DamageKind::Pure);
    s.advance(1.2.s());
    s.observe(pudge).alive.assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MEAT_HOOK)
        .assert_eq(360);
}

#[test]
fn meat_hook_emits_landed_on_latch_tick_with_fog_privacy_and_replay_parity() {
    use dotaoss_proto::{EventKind, FlightEnd, Inflictor, RuneKind};

    let (mut s, [pudge, ally, foe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            Seat::rad(HeroId::PUDGE)
                .level(7)
                .learn(Ab::MEAT_HOOK, 4)
                .at(ARENA_WEST)
                .passive(),
            Seat::rad(HeroId::SVEN)
                .level(7)
                .at(arena_east(650))
                .passive(),
            Seat::dire(HeroId::LINA)
                .level(7)
                .at(arena_offset(0, 4500))
                .item("item_vitality_booster")
                .passive(),
        ])
        .build();
    let far_dire = s.fountain_stand_pos(Team::Dire);
    s.hero(foe).at(far_dire).hold();
    s.advance(100.ms());
    assert!(
        s.entity_of(foe, pudge).is_none() && s.entity_of(foe, ally).is_none(),
        "Dire hero at fountain must not see Radiant Pudge or Sven"
    );

    let find_landed = |s: &TestServer, viewer: dotaoss_testkit::SeatHandle, mark| {
        s.events_for(viewer)
            .since(mark)
            .all()
            .filter_map(|ev| match ev.kind {
                EventKind::Landed {
                    inflictor,
                    missile,
                    at,
                    ..
                } if inflictor == Inflictor::Ability(Ab::MEAT_HOOK) => Some((ev.time, missile, at)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let find_ended = |s: &TestServer, viewer: dotaoss_testkit::SeatHandle, mark, id| {
        s.events_for(viewer)
            .since(mark)
            .all()
            .find_map(|ev| match ev.kind {
                EventKind::ProjectileEnded {
                    missile: ended_id,
                    reason: FlightEnd::Impact,
                    ..
                } if ended_id == id => Some(ev.time),
                _ => None,
            })
    };

    // 1. Ally hero hooked in Dire's fog: Radiant receives Landed strictly before ProjectileEnded,
    //    while fogged Dire receives zero Landed events.
    let m_ally = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(650))
        .until_cast();
    s.advance(1.2.s());
    let rad_ally_landed = find_landed(&s, pudge, m_ally);
    assert_eq!(rad_ally_landed.len(), 1, "expected 1 Landed for ally hook");
    let (ally_land_tick, ally_missile, _) = rad_ally_landed[0];
    let ally_missile = ally_missile.expect("hook Landed carries missile id");
    let ally_end_tick = find_ended(&s, pudge, m_ally, ally_missile)
        .expect("hook ProjectileEnded after dragging ally back");
    assert!(
        ally_land_tick < ally_end_tick,
        "ally hook Landed ({ally_land_tick:?}) must arrive before ProjectileEnded ({ally_end_tick:?})"
    );
    assert!(
        find_landed(&s, foe, m_ally).is_empty(),
        "enemy in fog must not receive leaked Landed event for ally hook"
    );

    // 2. Enemy hero hooked in shared vision: both Radiant and Dire receive Landed on the exact
    //    latch/damage tick, strictly before ProjectileEnded at let_go().
    s.hero(ally).at(arena_offset(0, -400)).hold();
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).at(arena_east(650)).hold();
    s.advance(100.ms());
    let m_enemy = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(650))
        .until_cast();
    s.advance(1.2.s());
    let rad_enemy_landed = find_landed(&s, pudge, m_enemy);
    let dire_enemy_landed = find_landed(&s, foe, m_enemy);
    assert_eq!(
        rad_enemy_landed.len(),
        1,
        "expected 1 Radiant Landed for enemy hook"
    );
    assert_eq!(
        dire_enemy_landed.len(),
        1,
        "expected 1 Dire Landed for enemy hook"
    );
    let (enemy_land_tick, enemy_missile, _) = rad_enemy_landed[0];
    assert_eq!(enemy_land_tick, dire_enemy_landed[0].0);
    let dmg_tick = s
        .events_for(pudge)
        .since(m_enemy)
        .all()
        .find_map(|ev| match ev.kind {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(Ab::MEAT_HOOK)),
                ..
            } => Some(ev.time),
            _ => None,
        })
        .expect("Meat Hook damage event");
    assert_eq!(
        enemy_land_tick, dmg_tick,
        "enemy hook Landed must arrive on the exact latch/damage tick"
    );
    let enemy_end_tick = find_ended(
        &s,
        pudge,
        m_enemy,
        enemy_missile.expect("enemy hook missile id"),
    )
    .expect("enemy hook ProjectileEnded");
    assert!(
        enemy_land_tick < enemy_end_tick,
        "enemy hook Landed ({enemy_land_tick:?}) must arrive before ProjectileEnded ({enemy_end_tick:?})"
    );

    // 3. Neutral creep executed in Dire's fog: Radiant receives Landed strictly before
    //    ProjectileEnded, Dire receives zero Landed events.
    s.hero(foe).at(far_dire).hold();
    s.hero(pudge).refresh_hero(true, true);
    let neutral = s.spawn_demo_neutral_at(pudge, NeutralKind::Kobold, arena_east(650));
    s.unit(neutral).hold();
    s.advance(100.ms());
    let m_creep = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(650))
        .until_cast();
    s.advance(1.2.s());
    s.observe(neutral).alive.assert_false();
    let rad_creep_landed = find_landed(&s, pudge, m_creep);
    assert_eq!(
        rad_creep_landed.len(),
        1,
        "expected 1 Landed for creep execution"
    );
    let (creep_land_tick, creep_missile, _) = rad_creep_landed[0];
    let creep_end_tick = find_ended(
        &s,
        pudge,
        m_creep,
        creep_missile.expect("creep hook missile id"),
    )
    .expect("creep hook ProjectileEnded");
    assert!(
        creep_land_tick < creep_end_tick,
        "creep hook Landed ({creep_land_tick:?}) must arrive before ProjectileEnded ({creep_end_tick:?})"
    );
    assert!(
        find_landed(&s, foe, m_creep).is_empty(),
        "enemy in fog must not receive leaked Landed event for neutral creep hook"
    );

    // 4. Lone enemy lane creep executed with no other Dire vision nearby: tests replay parity too.
    s.hero(pudge).refresh_hero(true, true);
    let dire_creep = s.spawn_demo_melee_creep(pudge, Team::Dire, arena_east(650));
    s.unit(dire_creep).hold();
    s.advance(100.ms());
    let m_dcreep = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(650))
        .until_cast();
    s.advance(1.2.s());
    s.observe(dire_creep).alive.assert_false();
    let rad_dcreep_landed = find_landed(&s, pudge, m_dcreep);
    assert_eq!(
        rad_dcreep_landed.len(),
        1,
        "expected 1 Landed for Dire creep execution"
    );
    let (dcreep_land_tick, dcreep_missile, _) = rad_dcreep_landed[0];
    let dcreep_end_tick = find_ended(
        &s,
        pudge,
        m_dcreep,
        dcreep_missile.expect("Dire creep hook missile id"),
    )
    .expect("Dire creep hook ProjectileEnded");
    assert!(dcreep_land_tick < dcreep_end_tick);

    // 5. Rune hooked in Dire's fog: Radiant receives Landed strictly before ProjectileEnded,
    //    Dire receives zero Landed events.
    let rune = s.spawn_rune_visible(pudge, RuneKind::Haste, arena_east(650));
    s.hero(pudge)
        .at(dotaoss_testkit::offset(rune.pos, -650, 0))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_rune = s.checkpoint();
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, rune.pos).until_cast();
    s.advance(1.2.s());
    let rad_rune_landed = find_landed(&s, pudge, m_rune);
    assert_eq!(rad_rune_landed.len(), 1, "expected 1 Landed for rune hook");
    let (rune_land_tick, rune_missile, _) = rad_rune_landed[0];
    let rune_end_tick = find_ended(
        &s,
        pudge,
        m_rune,
        rune_missile.expect("rune hook missile id"),
    )
    .expect("rune hook ProjectileEnded");
    assert!(rune_land_tick < rune_end_tick);
    assert!(
        find_landed(&s, foe, m_rune).is_empty(),
        "enemy in fog must not receive leaked Landed event for fogged rune hook"
    );
}

#[test]
fn meat_hook_clears_prior_walk_but_preserves_orders_given_during_drag() {
    let (mut s, [pudge, enemy, ally]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(7).learn(Ab::MEAT_HOOK, 4),
        Seat::dire(HeroId::AXE)
            .east(900)
            .items(["item_heart", "item_black_king_bar"]),
        Seat::rad(HeroId::LION).offset(0, 900).item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. A move ordered BEFORE the hook lands is forgotten upon release.
    s.hero(enemy).move_to(arena_east(1800));
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(900))
        .until_damage_on(enemy);
    s.advance(1.5.s());
    let landed_enemy = s.view(enemy).pos;
    s.advance(1.s());
    s.observe(enemy).pos.assert_eq(landed_enemy);

    // 2. BKB ordered DURING the drag is preserved and fires immediately on landing.
    s.hero(pudge).refresh_hero(true, true);
    s.hero(enemy).at(arena_east(900)).hold();
    s.advance(100.ms());
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(900))
        .until_damage_on(enemy);
    s.advance(100.ms());
    s.observe(enemy).stunned.assert_true();
    s.hero(enemy).use_item("item_black_king_bar");
    s.advance(1.2.s());
    s.observe(enemy).debuff_immune.assert_true();

    // 3. A move ordered DURING the drag (enemy and hooked ally) executes after landing.
    s.hero(pudge).refresh_hero(true, true);
    s.hero(enemy).dispel(true, true).at(arena_east(900)).hold();
    s.advance(100.ms());
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(900))
        .until_damage_on(enemy);
    s.advance(100.ms());
    s.hero(enemy).move_to(arena_east(1400));
    s.advance(1.8.s());
    s.observe(enemy).pos.assert_outside(ARENA_WEST, fx(250));

    s.hero(pudge).refresh_hero(true, true);
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, dotaoss_testkit::arena_offset(0, 900))
        .until_cast();
    s.wait_until(2.s(), "hook catches ally", |s| {
        s.view(ally).pos.y < dotaoss_testkit::arena_offset(0, 880).y
    });
    s.hero(ally).move_to(dotaoss_testkit::arena_offset(0, 1400));
    s.advance(1.8.s());
    s.observe(ally).pos.assert_outside(ARENA_WEST, fx(250));
}

/// The ability's own note: it "interrupts channeling spells of the primary target if it's an
/// enemy".
#[test]
#[ignore = "pv3 RED: Meat Hook leaves an ally's channel running (live Freezing Field goes on through the drag; dotaoss ends it)"]
fn meat_hook_leaves_an_allys_channel_running() {
    let (mut s, [pudge, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(10)
            .learn(Ab::MEAT_HOOK, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .east(700)
            .level(10)
            .learn(Ab::FREEZING_FIELD, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(2500).held().no_auto_attack(),
    ])
    .build();
    s.hero(ally).cast(Ab::FREEZING_FIELD).until_cast();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(700))
        .until_cast();
    s.advance(1500.ms());
    // Control: the hook brought her.
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "set down in front of Pudge",
            Fixed::ZERO..=Fixed::from_int(150),
        ),
    );
    s.observe(ally).has_effect(Ef::FREEZING_FIELD).assert_true();
}
