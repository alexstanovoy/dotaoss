//! Behavioral protocol tests for Juggernaut (`npc_dota_hero_juggernaut`, Dota 7.42a):
//! Blade Fury, Healing Ward, Blade Dance, Bladeform, and Omnislash.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, RejectReason, StatusFlags, TalentSlot, Target, Team, UnitKind,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset, east,
};

fn jugg_kit_arena() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(6)
            .skills(&[
                (Ab::BLADE_FURY, 1),
                (Ab::HEALING_WARD, 1),
                (Ab::OMNISLASH, 1),
            ])
            .item("item_black_king_bar")
            .item("item_phase_boots")
            .item("item_blink")
            .item(ItemId::FORCE_STAFF)
            .refresh(),
        Seat::dire(HeroId::PUDGE).east(1200).passive(),
    ])
    .build()
}

#[test]
fn blade_fury_dispels_immunity_l15_ms_bkb_and_scepter_attacks() {
    let (mut s, [jugg, cm, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(15)
            .learn(Ab::BLADE_FURY, 4)
            .talent(TalentSlot(2)), // L15L +45 Blade Fury MS
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(0, 450)
            .level(7)
            .learn(Ab::CRYSTAL_NOVA, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(200).passive(),
    ])
    .build();
    let (base_ms, base_mr) = (s.view(jugg).move_speed, s.view(jugg).magic_resist);
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_effect(jugg, Ef::CRYSTAL_NOVA);

    let mark_spin = s.checkpoint();
    s.hero(jugg)
        .cast(Ab::BLADE_FURY)
        .until_effect(jugg, Ef::BLADE_FURY);
    s.expect_status(jugg, StatusFlags::DISARMED);
    s.expect_status(jugg, StatusFlags::DEBUFF_IMMUNE);
    s.expect_no_effect(jugg, Ef::CRYSTAL_NOVA);
    assert_eq!(s.view(jugg).move_speed, base_ms + Fixed::from_int(45));
    // Apply 80% resistance to the remaining share in whole basis points.
    assert_eq!(
        s.view(jugg).magic_resist_bp(),
        10000 - (10000 - dotaoss_core::magic_resist_bp(base_mr)) * 20 / 100
    );

    // End Basic Dispel cleanses dormant Crystal Nova applied mid-spin.
    s.hero(cm)
        .refresh()
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.wait_for_effect_end(jugg, Ef::BLADE_FURY, 6.s());
    s.advance(50.ms());
    s.expect_no_status(jugg, StatusFlags::DISARMED);
    s.expect_no_effect(jugg, Ef::CRYSTAL_NOVA);
    let dealt = s.ability_damage_since(jugg, mark_spin, Ab::BLADE_FURY, foe);
    // 25 pulses at 175 DPS * 0.2s each. Round each hit up after Pudge’s resistance.
    assert_eq!(
        dealt,
        25 * ((35 * (10000 - s.view(foe).magic_resist_bp()) + 9999) / 10000)
    );

    // Without Scepter against BKB foe: reduced Magical damage, zero normal attack launches.
    s.hero(jugg).refresh().hold();
    s.activate_bkb(foe);
    s.hero(foe).hold();
    let log_bkb = s.measure(jugg, |s| {
        s.hero(jugg).cast(Ab::BLADE_FURY).until_cast();
        s.hero(jugg).attack(foe);
        s.advance(1.s());
    });
    log_bkb.damaged(foe).by_ability(Ab::BLADE_FURY).assert_any();
    log_bkb.attack_launched().by(jugg).assert_none();
    s.wait_for_effect_end(jugg, Ef::BLADE_FURY, 5.s());

    // With Scepter: periodic 75% physical attacks on BKB foe keep rhythm when AS rises.
    s.hero(jugg).scepter().refresh();
    s.activate_bkb(foe);
    let m_scep = s.checkpoint();
    s.hero(jugg).cast(Ab::BLADE_FURY).until_cast();
    s.wait_until(1.5.s(), "1st Scepter spin physical attack", |s| {
        s.events_for(jugg)
            .since(m_scep)
            .damaged(foe)
            .by_attack()
            .any()
    });
    s.hero(jugg)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_hyperstone");
    s.advance(2.5.s());
    let foe_id = s.entity_of(jugg, foe);
    let phys_events: Vec<(std::time::Duration, i32)> = s
        .events_for(jugg)
        .since(m_scep)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                inflictor: None,
                ..
            } if Some(target) == foe_id => Some((e.time, amount)),
            _ => None,
        })
        .collect();
    assert!(phys_events.len() >= 4 && phys_events.iter().map(|&(_, a)| a).sum::<i32>() >= 100);
    let gaps: Vec<_> = phys_events
        .windows(2)
        .map(|w| w[1].0.saturating_sub(w[0].0))
        .collect();
    let steady = *gaps.last().unwrap();
    assert!(gaps.iter().all(|&g| g + 35.ms() >= steady));
}

#[test]
fn blade_fury_l1_exact_25_beat_cadence_and_150_tick_duration() {
    let (mut s, [jugg, _]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(6)
            .learn(Ab::BLADE_FURY, 1),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(jugg, Team::Dire, arena_east(150));
    s.unit(creep).root_self(15.s()).disarm_self(15.s());

    let mc = s.checkpoint();
    s.hero(jugg).cast(Ab::BLADE_FURY).until_cast();
    let t_cast = s.game_time();
    s.advance(4.95.s());
    s.expect_effect(jugg, Ef::BLADE_FURY);
    s.advance(100.ms());
    s.expect_no_effect(jugg, Ef::BLADE_FURY);
    let blows: Vec<(std::time::Duration, i32)> = s
        .events_for(jugg)
        .since(mc)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::BLADE_FURY)),
                ..
            } if target == creep.id() => Some((e.time.saturating_sub(t_cast), amount)),
            _ => None,
        })
        .collect();
    assert!(blows.len() == 25 && blows.iter().all(|&(_, a)| a == 17));
    assert!(
        blows
            .windows(2)
            .all(|w| (195.ms()..=205.ms()).contains(&w[1].0.saturating_sub(w[0].0)))
    );
}

#[test]
fn healing_ward_regen_linger_hits_to_kill_shard_and_cd_talent() {
    let (mut s, [jugg, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(20)
            .learn(Ab::HEALING_WARD, 4)
            .pools(25, 100)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .items(["item_hyperstone"; 2]),
    ])
    .build();
    let hp_low = s.view(jugg).hp;
    s.hero(jugg)
        .cast_on(Ab::HEALING_WARD, arena_east(100))
        .until_cast();
    s.advance(1.1.s());
    s.expect_effect(jugg, Ef::HEALING_WARD_HEAL);
    assert!(s.view(jugg).hp > hp_low + 60);

    // Base ward dies in 1 hero hit; aura lingers 2.5s after ward death.
    let kill_ward_hits = |s: &mut TestServer| {
        let ward = s.require_unit(foe, |u| {
            u.team == Team::Radiant && u.kind == UnitKind::WardCombat
        });
        s.measure(foe, |s| {
            s.hero(foe).attack(ward);
            s.wait_gone(ward);
            s.hero(foe).stop();
        })
        .damaged_unit(ward.id())
        .by_attack()
        .count()
    };
    assert_eq!(kill_ward_hits(&mut s), 1);
    s.expect_effect(jugg, Ef::HEALING_WARD_HEAL);
    s.advance(2.7.s());
    s.expect_no_effect(jugg, Ef::HEALING_WARD_HEAL);

    // Shard (+1 hit -> 2 hits) + L10R (-12s CD: 60s -> 48s).
    s.hero(jugg)
        .shard()
        .talent(TalentSlot(1))
        .refresh()
        .cast_on(Ab::HEALING_WARD, arena_east(100))
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(jugg).ability_cooldown_remaining(Ab::HEALING_WARD),
        48.s(),
        "L10R -12s Healing Ward CD = 48s"
    );
    assert_eq!(kill_ward_hits(&mut s), 2);
}

#[test]
fn blade_dance_prd_crit_l20_l25_lifesteal_and_break() {
    let (mut s, [jugg, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .learn(Ab::BLADE_DANCE, 4)
            .talent(TalentSlot(5)) // L20R +15% crit mult
            .talent(TalentSlot(6)) // L25L +40% crit lifesteal
            .items(["item_hyperstone"; 3]),
        Seat::dire(HeroId::PUDGE).east(140).level(30).passive(),
    ])
    .build();
    s.hero(jugg).root_self(30.s());

    let (mut crits, mut crit_heals) = (0u32, 0u32);
    for _ in 0..12 {
        s.hero(jugg).set_pools(25, 100);
        s.hero(foe).set_pools(100, 100);
        let hp0 = s.view(jugg).hp;
        let was_crit = s
            .hero(jugg)
            .attack(foe)
            .until_hit_on(foe)
            .events()
            .damaged(foe)
            .critical()
            .any();
        s.hero(jugg).stop();
        if was_crit {
            crits += 1;
            if s.view(jugg).hp > hp0 + 50 {
                crit_heals += 1;
            }
        }
    }
    // Central 99.9% PRD interval for 12 swings. Starting with zero misses,
    // P(crit on attempt n) = min(1, n * 0.1579831) for 35% Blade Dance.
    // Summing the hit/reset and miss/advance branches gives P(<2) < 0.000056
    // and P(>8) < 0.000047. Each adjacent endpoint would exceed 0.0005.
    assert!((2..=8).contains(&crits));
    assert_eq!(crit_heals, crits);

    // Break completely suspends Blade Dance (0 crits in 8 swings).
    s.hero(jugg).break_passives(10.s());
    s.expect_status(jugg, StatusFlags::BROKEN);
    let brk_crits = s
        .measure(jugg, |s| {
            for _ in 0..8 {
                s.hero(jugg).attack(foe).until_hit();
                s.hero(jugg).stop();
            }
        })
        .damaged(foe)
        .critical()
        .count();
    assert_eq!(brk_crits, 0);
}

#[test]
fn bladeform_innate_12_cap_break_linger_hostile_only_and_l10_talent() {
    let (mut s, [jugg, nyx]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT).level(10).passive(),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(450)
            .level(6)
            .learn(Ab::VENDETTA, 1),
    ])
    .build();
    s.hero(jugg)
        .reset_hero()
        .level(10)
        .root_self(60.s())
        .disarm_self(60.s())
        .at(ARENA_WEST);
    s.hero(nyx).root_self(60.s());

    let (agi0, ms0) = (s.view(jugg).attributes.agility, s.view(jugg).move_speed);
    s.advance(4.1.s());
    s.expect_effect(jugg, Ef::BLADEFORM);
    assert!(s.view(jugg).attributes.agility > agi0 && s.view(jugg).move_speed > ms0);
    s.advance(22.s());
    assert_eq!(s.view(jugg).effect_stacks(Ef::BLADEFORM), Some(12));

    // Hostile non-removal damage resets BLADEFORM into 2.0s BLADEFORM_LINGER.
    let agi12 = s.view(jugg).attributes.agility;
    s.hero(nyx).at(arena_east(120)).attack(jugg).until_hit();
    s.hero(nyx).stop();
    s.wait_effect(jugg, Ef::BLADEFORM_LINGER);
    s.expect_no_effect(jugg, Ef::BLADEFORM);
    // Keep checking the integral part while the fractional loss has a pending contract.
    assert_eq!(s.view(jugg).attributes.agility.to_int(), agi12.to_int());
    s.advance(2.2.s());
    s.expect_no_effect(jugg, Ef::BLADEFORM_LINGER);
    assert_eq!(s.view(jugg).attributes.agility, agi0);

    // Vendetta Break (4s > 2s linger) prevents new Bladeform stacks until Break expires.
    s.advance(2.2.s());
    s.expect_effect(jugg, Ef::BLADEFORM);
    s.hero(nyx)
        .cast(Ab::VENDETTA)
        .until_cast()
        .attack(jugg)
        .until_hit();
    s.hero(nyx).stop();
    s.wait_status(jugg, StatusFlags::BROKEN);
    s.advance(2.2.s());
    s.expect_status(jugg, StatusFlags::BROKEN);
    s.expect_no_effect(jugg, Ef::BLADEFORM);
    s.advance(1.5.s());
    s.expect_no_effect(jugg, Ef::BLADEFORM);
    s.wait_status_end(jugg, StatusFlags::BROKEN);

    // L10L (-1s gain time -> 1.0s): gains >= 2 stacks in 2.3s.
    s.hero(jugg).talent(TalentSlot(0));
    s.advance(2.3.s());
    assert!(s.view(jugg).effect_stacks(Ef::BLADEFORM).unwrap_or(0) >= 2);
}

#[test]
fn omnislash_invulnerability_invis_early_end_and_linkens_block() {
    // 1. Invulnerable, deals >= 600 dmg over 3.5s.
    let (mut s, [jugg, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .skills(&[(Ab::BLADE_DANCE, 4), (Ab::OMNISLASH, 3)]),
        Seat::dire(HeroId::PUDGE).east(250).passive(),
    ])
    .build();
    let dmg = s
        .measure(jugg, |s| {
            s.hero(jugg)
                .cast_on(Ab::OMNISLASH, foe)
                .until_effect(jugg, Ef::OMNISLASH);
            s.expect_status(jugg, StatusFlags::INVULNERABLE);
            s.wait_for_effect_end(jugg, Ef::OMNISLASH, 5.s());
        })
        .damaged(foe)
        .total();
    assert!(dmg >= 600);

    // 2. Ends early when creep dies and nearby enemy hero is invisible in fog.
    let (mut sf, [jf, foef]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .skills(&[(Ab::BLADE_DANCE, 4), (Ab::OMNISLASH, 3)]),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .item(ItemId::SHADOW_BLADE)
            .passive(),
    ])
    .with_fog()
    .build();
    sf.hero(foef).use_item(ItemId::SHADOW_BLADE).until_cast();
    sf.advance(0.5.s());
    let creep = sf.spawn_demo_melee_creep(jf, Team::Dire, arena_east(150));
    sf.unit(creep).root_self(10.s()).disarm_self(10.s());
    sf.hero(jf).damage_on(creep, 540, DamageKind::Pure);
    let invis_hp0 = sf.view(foef).hp;
    sf.hero(jf).cast_on(Ab::OMNISLASH, creep).until_cast();
    sf.advance(1.s());
    assert_eq!(sf.view(foef).hp, invis_hp0);
    sf.expect_no_effect(jf, Ef::OMNISLASH);

    // 3. Linken's Sphere blocks Omnislash's initial slash, while Juggernaut still enters Omnislash
    //    (Dota 7.42a build 6997).
    let (mut sl, [jl, fl]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .learn(Ab::OMNISLASH, 3),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .item(ItemId::LINKENS_SPHERE)
            .passive(),
    ])
    .build();
    let hp0 = sl.view(fl).hp;
    sl.hero(jl).cast_on(Ab::OMNISLASH, fl).until_cast();
    assert!(!sl.view(fl).item_ready(ItemId::LINKENS_SPHERE));
    assert_eq!(sl.view(fl).hp, hp0);
    sl.expect_effect(jl, Ef::OMNISLASH);
}

#[test]
fn blade_fury_refuses_omnislash_and_allows_ward_items_and_tp_scroll() {
    let (mut s, [jugg, _]) = jugg_kit_arena();
    let c1 = s.spawn_demo_melee_creep(jugg, Team::Dire, arena_east(150));
    s.unit(c1).root_self(30.s()).disarm_self(30.s());

    s.hero(jugg).cast(Ab::BLADE_FURY).until_cast();
    s.advance(300.ms());
    s.hero(jugg)
        .try_cast_on(Ab::OMNISLASH, c1)
        .expect_rejected(RejectReason::Disabled);
    assert!(s.view(jugg).ability_ready(Ab::OMNISLASH));
    s.hero(jugg)
        .cast_on(Ab::HEALING_WARD, arena_offset(0, 150))
        .until_cast()
        .use_item("item_phase_boots")
        .until_cast()
        .use_item_on("item_blink", arena_offset(0, 350))
        .until_cast()
        .use_item_on(ItemId::FORCE_STAFF, jugg)
        .until_cast();
    s.expect_effect(jugg, Ef::BLADE_FURY);

    // Wait for Force Staff push, then TP Scroll works during Blade Fury.
    s.advance(0.6.s());
    s.hero(jugg).refresh().cast(Ab::BLADE_FURY).until_cast();
    let start_pos = s.view(jugg).pos;
    s.hero(jugg).use_item(ItemId::TOWN_PORTAL_SCROLL);
    s.wait_until(3.5.s(), "TP finishes during Blade Fury", |s| {
        !s.view(jugg).pos.within(start_pos, Fixed::from_int(1000))
    });
    assert!(s.view(jugg).town_portal.is_none());
}

#[test]
fn omnislash_refuses_blade_fury_and_tp_allows_ward_bkb_phase_and_queues_move() {
    let (mut s, [jugg, _]) = jugg_kit_arena();
    let co1 = s.spawn_demo_melee_creep(jugg, Team::Dire, arena_east(150));
    let co2 = s.spawn_demo_melee_creep(jugg, Team::Dire, arena_offset(250, 60));
    for c in [co1, co2] {
        s.unit(c).root_self(20.s()).disarm_self(20.s());
    }

    s.hero(jugg).cast_on(Ab::OMNISLASH, co1).until_cast();
    s.advance(200.ms());
    s.hero(jugg)
        .try_cast(Ab::BLADE_FURY)
        .expect_rejected(RejectReason::Disabled);
    s.hero(jugg)
        .try_order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::Disabled);
    assert_eq!(
        s.view(jugg).town_portal.as_ref().unwrap().cooldown_left,
        dotaoss_proto::Ticks::ZERO
    );
    s.hero(jugg)
        .cast_on(Ab::HEALING_WARD, arena_offset(0, 150))
        .until_cast()
        .use_item("item_phase_boots")
        .until_cast()
        .use_item("item_black_king_bar")
        .until_cast();
    assert!(
        !s.view(jugg).item_ready("item_phase_boots")
            && !s.view(jugg).item_ready("item_black_king_bar")
    );

    s.hero(jugg)
        .try_use_item_on("item_blink", arena_offset(0, 400))
        .allow_rejected();
    s.hero(jugg)
        .try_use_item_on(ItemId::FORCE_STAFF, jugg)
        .allow_rejected();
    s.advance(150.ms());
    assert!(s.view(jugg).item_ready("item_blink") && s.view(jugg).item_ready(ItemId::FORCE_STAFF));

    let dest = arena_offset(-300, 0);
    s.hero(jugg).move_to(dest);
    s.expect_effect(jugg, Ef::OMNISLASH);
    s.wait_for_effect_end(jugg, Ef::OMNISLASH, 4.s());
    s.wait_within(jugg, dest, 40);
}

#[test]
fn juggernaut_healing_ward_adds_percentage_health_regeneration_to_allied_heroes() {
    let (mut s, [jugg, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT).learn(Ab::HEALING_WARD, 1),
        Seat::rad(HeroId::SVEN).east(220),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .build();
    let regen0 = s.view(sven).hp_regen;
    let ward_regen = Fixed::from_ratio(s.view(sven).max_hp * 2, 100);
    let pos = s.view(sven).pos;
    s.hero(jugg)
        .cast_on(Ab::HEALING_WARD, pos)
        .until_effect(sven, Ef::HEALING_WARD_HEAL);
    assert_eq!(
        s.view(sven).hp_regen - regen0,
        ward_regen.mul_ratio(1, 30).mul_ratio(30, 1)
    );
}

#[test]
fn juggernaut_break_preserves_existing_bladeform_agility_and_speed() {
    let (mut s, [jugg, _]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT),
        Seat::dire(HeroId::SHADOW_DEMON).east(2000),
    ])
    .build();
    s.advance(12.s());
    let stacks0 = s.view(jugg).effect_stacks(Ef::BLADEFORM).unwrap_or(0);
    assert!(stacks0 >= 4);
    let agi0 = s.view(jugg).attributes.agility;

    s.hero(jugg).break_passives(5.s());
    s.expect_status(jugg, StatusFlags::BROKEN);
    assert_eq!(s.view(jugg).effect_stacks(Ef::BLADEFORM), Some(stacks0));
    assert_eq!(s.view(jugg).attributes.agility, agi0);
}

#[test]
fn juggernaut_omnislash_does_not_target_enemy_towers() {
    let (mut s, [jugg, axe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(6)
            .learn(Ab::OMNISLASH, 1),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_structures(false)
    .build();
    let tower = s.tower(axe, Team::Dire, 1, 1);
    let (tower_pos, tower_hp0) = (s.unit_view(tower).pos, s.unit_view(tower).hp);
    s.hero(axe).at(east(tower_pos, -140)).set_pools(1, 100);
    s.hero(jugg)
        .at(east(tower_pos, -240))
        .cast_on(Ab::OMNISLASH, axe)
        .until_effect(jugg, Ef::OMNISLASH);
    s.wait_for_effect_end(jugg, Ef::OMNISLASH, 1.4.s());
    assert!(!s.is_alive(axe) && s.unit_view(tower).hp == tower_hp0);
}

#[test]
fn juggernaut_omnislash_waits_grace_period_before_ending() {
    let (mut s, [jugg, cm, lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(6)
            .learn(Ab::OMNISLASH, 1),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(120).pools(1, 100),
        Seat::dire(HeroId::LINA).east(150).pools(1, 100),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .build();
    let axe_hp0 = s.view(axe).hp;
    s.hero(jugg).cast_on(Ab::OMNISLASH, cm);
    s.wait_death(cm);
    let t1 = s.game_time();
    s.wait_death(lina);
    let interval = s.game_time().saturating_sub(t1).max(34.ms());

    // Wait interval + 67ms (< 150ms grace window): Omnislash stays active and picks up Axe.
    s.advance(interval + 67.ms());
    s.expect_effect(jugg, Ef::OMNISLASH);
    let jpos = s.view(jugg).pos;
    s.hero(axe).at(east(jpos, 120));
    s.advance(interval + 170.ms());
    assert!(s.view(jugg).has_effect(Ef::OMNISLASH) && s.view(axe).hp < axe_hp0);

    // Move Axe past 150ms empty-target grace window: Omnislash ends.
    s.hero(axe).at(arena_east(1500));
    s.wait_for_effect_end(jugg, Ef::OMNISLASH, interval + 300.ms());
}

#[test]
fn juggernaut_bladeform_fades_on_creep_damage() {
    let (mut s, [jugg, _]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .immortal_heroes(true)
    .build();
    s.wait_stacks(jugg, Ef::BLADEFORM, 1);
    let mark = s.checkpoint();
    s.create_creeps(jugg, true, arena_east(80));
    s.wait_until(5.s(), "enemy creep deals damage to Juggernaut", |s| {
        s.events_for(jugg)
            .since(mark)
            .damaged(jugg)
            .positive()
            .any()
    });
    assert_eq!(s.view(jugg).effect_stacks(Ef::BLADEFORM).unwrap_or(0), 0);
}

/// Bladeform retains its full agility during the two-second linger. At level
/// ten the twelve-stack bonus has a fractional part, also retained in 7.42a.
#[test]
fn dotaoss_bug_bladeform_keeps_fractional_agility_during_linger() {
    let (mut s, [jugg, nyx]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT).level(10),
        Seat::dire(HeroId::NYX_ASSASSIN).east(120),
    ])
    .passive()
    .build();
    s.wait_until(30.s(), "Bladeform is fully stacked", |s| {
        s.view(jugg).effect_stacks(Ef::BLADEFORM) == Some(12)
    });
    let before = s.view(jugg).attributes.agility;
    s.hero(nyx).attack(jugg).until_hit().stop();
    s.wait_effect(jugg, Ef::BLADEFORM_LINGER);
    assert_eq!(s.view(jugg).attributes.agility, before);
}

/// Taking hostile damage at 0 stacks resets Bladeform's 2.0s hero-relative stack timer rather than
/// firing on global `world.tick % 60 == 0` boundaries (Dota 7.42a build 6997).
#[test]
fn juggernaut_bladeform_timer_resets_relative_to_damage_not_global_tick() {
    let (mut s, [jugg, zeus]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .at(ARENA_WEST)
            .level(18)
            .disarmed(),
        Seat::dire(HeroId::ZEUS)
            .east(350)
            .level(18)
            .learn(Ab::ARC_LIGHTNING, 1)
            .disarmed(),
    ])
    .passive()
    .build();

    // Gain 1 stack, trigger linger with a real hit, and wait for linger to expire cleanly (0 stacks).
    s.wait_stacks(jugg, Ef::BLADEFORM, 1);
    s.hero(zeus)
        .cast_on(Ab::ARC_LIGHTNING, jugg)
        .until_effect(jugg, Ef::BLADEFORM_LINGER);
    s.wait_effect_end(jugg, Ef::BLADEFORM_LINGER);
    let base_ms = s.view(jugg).move_speed;
    assert_eq!(s.view(jugg).effect_stacks(Ef::BLADEFORM).unwrap_or(0), 0);

    // Wait 1.0s (halfway to stack #1), then deal hostile damage again to reset the hero-relative clock.
    s.advance(1.0.s());
    assert_eq!(s.view(jugg).effect_stacks(Ef::BLADEFORM).unwrap_or(0), 0);
    s.hero(zeus).refresh();
    let mark = s.checkpoint();
    s.hero(zeus).cast_on(Ab::ARC_LIGHTNING, jugg);
    s.wait_until(1.5.s(), "second Arc Lightning hits Juggernaut", |s| {
        s.events_for(jugg)
            .since(mark)
            .damaged(jugg)
            .positive()
            .any()
    });

    // 1.2s after the second hit (>2.0s since linger ended, <2.0s since damage): still 0 stacks.
    s.advance(1.2.s());
    assert_eq!(s.view(jugg).effect_stacks(Ef::BLADEFORM).unwrap_or(0), 0);
    assert_eq!(s.view(jugg).move_speed, base_ms);

    // 1.0s later (2.2s after the second hit): the hero-relative 2.0s timer has granted stack #1.
    s.advance(1.0.s());
    assert_eq!(s.view(jugg).effect_stacks(Ef::BLADEFORM), Some(1));
}

/// Juggernaut Bladeform uses a hero-relative timer rather than global tick multiples (Dota 7.42a build 6997).
///
/// The hero-relative Bladeform clock is implemented in `systems/juggernaut.rs` and covered causally
/// by `heroes::juggernaut::juggernaut_bladeform_timer_resets_relative_to_damage_not_global_tick`.
/// This test remains ignored because `dotaoss_testkit::TestServer::arena` burns 13 setup ticks (0.433s)
/// before `s.advance(1.2.s())`, pushing Laguna Blade's hit past 2.0s from hero spawn (tick 67 > 60)
/// whereas the VScript oracle executes setup at tick 0 (Laguna Blade hits at tick 55 < 60).
#[test]
#[ignore = "pv3 RED: W22 blocked on dotaoss_testkit 13-tick arena setup overhead (hero-relative clock fixed in juggernaut.rs)"]
fn dotaoss_bug_juggernaut_bladeform_hero_relative_timer() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [jugg, lina]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_juggernaut"))
            .at(ARENA_WEST)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(350)
            .level(18)
            .learn(ab("lina_laguna_blade"), 1)
            .disarmed(),
    ])
    .passive()
    .build();

    // Advance to t=1.2s, then hit Jugg with Laguna Blade (clears Bladeform at ~t=1.7s).
    s.advance(1.2.s());
    let base_ms = s.observe(jugg).move_speed.into_inner();
    s.hero(lina).cast_on(ab("lina_laguna_blade"), jugg);
    // By t=2.2s (~0.5s after damage landed), Dota has 0 Bladeform stacks (base MS 300).
    // DotaOSS fires a global tick % 60 == 0 stack at t=2.0s, boosting MS above base.
    s.advance(1.0.s());

    s.observe(jugg).move_speed.assert_eq(base_ms);
}

/// Juggernaut Blade Fury with Aghanim's Scepter grants debuff immunity without disarming (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_juggernaut_blade_fury_scepter_does_not_disarm() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [jugg, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_juggernaut"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("juggernaut_blade_fury"), 4)
            .scepter(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(jugg).cast(ab("juggernaut_blade_fury"));
    s.advance(0.5.s());

    s.observe(jugg).debuff_immune.assert_true();
    s.observe(jugg).disarmed.assert_false();
}

#[test]
fn juggernaut_omnislash_jump_radius_ignores_shivas_guard_aoe_bonus() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::Fixed;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;
    use dotaoss_testkit::arena_offset as offset;

    let (mut s, [jugg, axe, sven]) = arena_all([
        Seat::rad(HeroId::JUGGERNAUT)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .item("item_shivas_guard")
            .refresh(),
        Seat::dire(HeroId::AXE).at(east(250)),
        Seat::dire(HeroId::SVEN).at(offset(0, -1500)),
    ]);
    s.hero(jugg).cast_on(AbilityId::OMNISLASH, axe);
    s.wait_for_effect(jugg, EffectId::OMNISLASH, 2.s());
    let first_pos = s.view(jugg).pos;
    s.hero(sven).at(first_pos + Vec2::from_ints(0, 475));
    let (sven_pos, radius, hp0) = {
        let snap = s.view(sven);
        (snap.pos, Fixed::from_int(425) + snap.bound, snap.hp)
    };
    assert!(
        !first_pos.within(sven_pos, radius)
            && first_pos.within(sven_pos, radius + Fixed::from_int(60))
    );

    let ev = s.measure(sven, |s| {
        s.hero(jugg).destroy(axe);
        s.wait_for_effect_end(jugg, EffectId::OMNISLASH, 1.5.s());
        s.hero(jugg).stop();
    });
    ev.damaged(sven)
        .by_ability(AbilityId::OMNISLASH)
        .assert_none();
    assert_eq!(s.view(sven).hp, hp0);
}
