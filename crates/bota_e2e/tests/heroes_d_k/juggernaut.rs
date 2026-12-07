//! Behavioral protocol tests for Juggernaut (`npc_dota_hero_juggernaut`, Dota 7.42a):
//! Blade Fury (dispel, immunity, exact 25x17 cadence, 150-tick end, Scepter spin attacks),
//! Healing Ward (regen, linger, 1/2 hits to kill, Shard, CD talent), Blade Dance (PRD crit,
//! L20 mult, L25 lifesteal, Break), Bladeform (innate, 12-stack cap, Break, linger filter, L10),
//! and Omnislash (invulnerability, jumps, early end on fog/invis, Linken's, L25 duration,
//! mutual cast refusal, Healing Ward & items & TP Scroll & queued orders during both).

use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order,
    RejectReason, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn blade_fury_dispels_immunity_l15_ms_bkb_scepter_attacks_and_exact_25_beat_cadence() {
    // 1. Start & end Basic Dispel, Disarm, Debuff Immunity (+80% MR stacked), L15L +45 MS, ~575-670 dmg over 5s,
    // BKB takes reduced magical dmg without normal swings, Scepter lands 75% physical attacks even during spin!
    let (mut s, [jugg, cm, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::BLADE_FURY, 4)
                .talent(TalentSlot(2)), // L15L +45 Blade Fury MS
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(arena_offset(0, 450))
                .level(7)
                .learn(AbilityId::CRYSTAL_NOVA, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(200)),
        ])
        .build();
    s.hero(cm)
        .root_self(secs(40.0))
        .disarm_self(secs(40.0))
        .at(arena_offset(0, 450));
    s.hero(foe)
        .root_self(secs(40.0))
        .disarm_self(secs(40.0))
        .item("item_black_king_bar")
        .at(arena_east(200));

    let base_ms = s.view(jugg).move_speed;
    let base_mr = s.view(jugg).magic_resist;
    // Apply Basic-dispellable Crystal Nova slow before Blade Fury.
    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(jugg, EffectId::CRYSTAL_NOVA, secs(1.5));

    let mark_spin = s.checkpoint();
    s.hero(jugg).cast(AbilityId::BLADE_FURY).until_cast();
    s.advance(ms(50));
    assert!(s.view(jugg).has_effect(EffectId::BLADE_FURY));
    assert!(s.view(jugg).has_status(StatusFlags::DISARMED));
    assert!(s.view(jugg).has_status(StatusFlags::DEBUFF_IMMUNE));
    assert!(
        !s.view(jugg).has_effect(EffectId::CRYSTAL_NOVA),
        "start Basic Dispel"
    );
    // L15L adds flat +45 MS (scaled by Bladeform's active % MS bonus, so delta is >= +45 MS).
    assert!(
        s.view(jugg).move_speed >= base_ms + Fixed::from_int(45)
            && s.view(jugg).move_speed <= base_ms + Fixed::from_int(48),
        "L15L +45 Blade Fury MS: before={base_ms}, during={}",
        s.view(jugg).move_speed
    );
    // 80% immunity MR stacked multiplicatively on base MR.
    let expected_mr = Fixed::ONE - (Fixed::ONE - base_mr).mul_ratio(20, 100);
    assert!((s.view(jugg).magic_resist.raw - expected_mr.raw).abs() <= 64);

    // Apply dormant Crystal Nova mid-spin -> Blade Fury's end Basic Dispel cleanses it when 5.0s spin ends!
    s.hero(cm)
        .refresh()
        .cast_on(AbilityId::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.wait_for_effect_end(jugg, EffectId::BLADE_FURY, secs(6.0));
    s.advance(ms(50));
    assert!(!s.view(jugg).has_status(StatusFlags::DISARMED));
    assert!(
        !s.view(jugg).has_effect(EffectId::CRYSTAL_NOVA),
        "end Basic Dispel must cleanse dormant debuff"
    );
    let dealt = s.ability_damage_since(jugg, mark_spin, AbilityId::BLADE_FURY, foe);
    assert!(
        (550..=670).contains(&dealt),
        "expected ~575-620 dmg over 5s, got {dealt}"
    );

    // Without Scepter against BKB foe: reduced Magical damage lands, zero normal attack launches during spin.
    s.hero(foe)
        .refresh()
        .use_item("item_black_king_bar")
        .until_cast();
    let m_bkb = s.checkpoint();
    s.hero(jugg).cast(AbilityId::BLADE_FURY).until_cast();
    s.hero(jugg).attack(foe);
    s.advance(secs(1.0));
    assert!(s.ability_damage_since(jugg, m_bkb, AbilityId::BLADE_FURY, foe) > 0);
    assert!(
        !s.events_for(jugg)
            .since(m_bkb)
            .all()
            .any(|e| matches!(e.kind, EventKind::AttackLaunched { .. })),
        "disarmed Juggernaut must not launch normal swings during Blade Fury"
    );
    s.wait_for_effect_end(jugg, EffectId::BLADE_FURY, secs(5.0));

    // With Scepter: Blade Fury performs periodic 75% physical attacks on BKB foe and keeps rhythm when AS rises!
    s.hero(jugg).scepter().refresh();
    s.hero(foe)
        .refresh()
        .use_item("item_black_king_bar")
        .until_cast();
    let m_scep = s.checkpoint();
    s.hero(jugg).cast(AbilityId::BLADE_FURY).until_cast();
    s.wait_until(secs(1.5), "1st Scepter spin physical attack", |s| {
        s.events_for(jugg)
            .since(m_scep)
            .damaged(foe)
            .by_attack()
            .count()
            >= 1
    });
    // Boost AS mid-spin (+180 AS from 3 Hyperstones) -> rhythm accelerates cleanly without sub-cadence double-hits!
    s.hero(jugg)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_hyperstone");
    s.advance(secs(2.5));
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
            } if Some(target) == s.entity_of(jugg, foe) => Some((e.time, amount)),
            _ => None,
        })
        .collect();
    let phys_total: i32 = phys_events.iter().map(|&(_, a)| a).sum();
    assert!(
        phys_events.len() >= 4,
        "Scepter spin must land >= 4 physical attacks: {phys_events:?}"
    );
    assert!(
        phys_total >= 100,
        "Scepter spin physical dmg >= 100 (got {phys_total})"
    );
    let gaps: Vec<_> = phys_events
        .windows(2)
        .map(|w| w[1].0.saturating_sub(w[0].0))
        .collect();
    let steady = *gaps.last().unwrap();
    assert!(
        gaps.iter().all(|&g| g + ms(35) >= steady),
        "Scepter Blade Fury attacks keep rhythm through AS change: {gaps:?}"
    );

    // 2. Exact L1 Blade Fury cadence: 25 blows of 17 dmg every 6 ticks (200ms) starting on cast tick, ending at exact 5.0s (150t)!
    let (mut sc, [jc, _fc]) = TestServer::arena_duel_at(HeroId::JUGGERNAUT, HeroId::PUDGE, 1200);
    sc.hero(jc)
        .level(6)
        .skills(&[(AbilityId::BLADE_FURY, 1)])
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    let creep = sc.spawn_demo_melee_creep(jc, Team::Dire, arena_east(150));
    sc.unit(creep).root_self(secs(15.0)).disarm_self(secs(15.0));
    let mc = sc.checkpoint();
    sc.hero(jc).cast(AbilityId::BLADE_FURY).until_cast();
    let t_cast = sc.game_time();
    sc.advance(secs(4.95));
    assert!(
        sc.view(jc).has_effect(EffectId::BLADE_FURY),
        "still spinning just before 5.0s"
    );
    sc.advance(ms(100));
    assert!(
        !sc.view(jc).has_effect(EffectId::BLADE_FURY),
        "gone at 5.0s (150 ticks)"
    );
    let blows: Vec<(std::time::Duration, i32)> = sc
        .events_for(jc)
        .since(mc)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::BLADE_FURY)),
                ..
            } if target == creep.id() => Some((e.time.saturating_sub(t_cast), amount)),
            _ => None,
        })
        .collect();
    assert_eq!(blows.len(), 25, "L1 Blade Fury must deal strictly 25 blows");
    assert!(blows.iter().all(|&(_, a)| a == 17));
    for w in blows.windows(2) {
        let dt = w[1].0.saturating_sub(w[0].0);
        assert!(
            (ms(195)..=ms(205)).contains(&dt),
            "6-tick (200ms) cadence: {dt:?}"
        );
    }
}

#[test]
fn healing_ward_regen_linger_hits_to_kill_shard_and_cd_talent() {
    let (mut s, [jugg, foe]) = TestServer::arena_duel_at(HeroId::JUGGERNAUT, HeroId::PUDGE, 200);
    s.hero(jugg)
        .level(20)
        .skills(&[(AbilityId::HEALING_WARD, 4)])
        .root_self(secs(30.0))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .at(arena_east(200));
    s.hero(jugg).set_pools(25, 100);
    let hp_low = s.view(jugg).hp;

    s.hero(jugg)
        .cast_on(AbilityId::HEALING_WARD, arena_east(100))
        .until_cast();
    s.advance(secs(1.1));
    assert!(s.view(jugg).has_effect(EffectId::HEALING_WARD_HEAL));
    assert!(
        s.view(jugg).hp > hp_low + 60,
        "L4 Healing Ward heals >= 5%/s"
    );

    // Base ward dies in 1 hero hit; aura lingers 2.5s after ward death!
    let ward_wire = s
        .view_of(foe)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .expect("Dire sees Healing Ward")
        .id;
    let m1 = s.checkpoint();
    s.hero(foe).order(Order::Attack {
        target: Target::Unit(ward_wire),
    });
    s.wait_until(secs(2.0), "base ward destroyed", |s| {
        !s.view_of(foe).units.iter().any(|u| u.id == ward_wire)
    });
    s.hero(foe).stop();
    assert_eq!(
        s.events_for(foe)
            .since(m1)
            .damaged_unit(ward_wire)
            .by_attack()
            .count(),
        1,
        "base Healing Ward dies in 1 hero hit"
    );
    assert!(
        s.view(jugg).has_effect(EffectId::HEALING_WARD_HEAL),
        "aura lingers"
    );
    s.advance(secs(2.7));
    assert!(
        !s.view(jugg).has_effect(EffectId::HEALING_WARD_HEAL),
        "linger ends after 2.5s"
    );

    // Shard (+1 hit -> 2 hits to kill; +1.5% heal) + L10R (-12s CD: 60s -> 48s = 1440t)!
    s.hero(jugg).shard().talent(TalentSlot(1)).refresh();
    s.hero(jugg)
        .cast_on(AbilityId::HEALING_WARD, arena_east(100))
        .until_cast();
    let cd = s.view(jugg).ability(AbilityId::HEALING_WARD).cooldown_left;
    assert!(
        (1430..=1442).contains(&cd),
        "L10R -12s Healing Ward CD = 48s (~1440t, got {cd})"
    );
    let ward2 = s
        .view_of(foe)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .expect("Shard Healing Ward")
        .id;
    let m2 = s.checkpoint();
    s.hero(foe).order(Order::Attack {
        target: Target::Unit(ward2),
    });
    s.wait_until(secs(3.0), "Shard ward destroyed", |s| {
        !s.view_of(foe).units.iter().any(|u| u.id == ward2)
    });
    assert_eq!(
        s.events_for(foe)
            .since(m2)
            .damaged_unit(ward2)
            .by_attack()
            .count(),
        2,
        "Shard Healing Ward dies on 2nd hero hit"
    );
}

#[test]
fn blade_dance_prd_crit_l20_l25_lifesteal_and_break() {
    let (mut s, [jugg, nyx, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::BLADE_DANCE, 4)
                .talent(TalentSlot(5)) // L20R +15% crit mult -> 215%
                .talent(TalentSlot(6)), // L25L +40% crit lifesteal
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(arena_offset(0, 150))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(140)).level(30),
        ])
        .build();
    s.hero(jugg)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_hyperstone")
        .root_self(secs(30.0));
    s.hero(nyx).root_self(secs(30.0)).at(arena_offset(0, 150));
    s.hero(foe)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(140));

    let mut crits = 0u32;
    let mut crit_heals = 0u32;
    for _ in 0..12 {
        s.hero(jugg).set_pools(25, 100);
        s.hero(foe).set_pools(100, 100);
        let hp0 = s.view(jugg).hp;
        let mark = s.checkpoint();
        s.hero(jugg).attack(foe).until_hit();
        s.hero(jugg).stop();
        let was_crit = s
            .events_for(jugg)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Damaged { critical: true, .. }));
        if was_crit {
            crits += 1;
            if s.view(jugg).hp > hp0 + 50 {
                crit_heals += 1;
            }
        }
    }
    assert!(
        (2..=8).contains(&crits),
        "expected ~4 PRD crits in 12 swings, got {crits}"
    );
    assert_eq!(
        crit_heals, crits,
        "L25L crit lifesteal must heal on every Blade Dance crit"
    );

    // Break (Nyx Vendetta) completely suspends Blade Dance (0 crits in 10 swings)!
    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    s.hero(nyx).attack(jugg).until_hit();
    s.hero(nyx).stop();
    s.wait_for_status(jugg, StatusFlags::BROKEN, secs(1.5));
    let m_brk = s.checkpoint();
    for _ in 0..8 {
        if !s.view(jugg).has_status(StatusFlags::BROKEN) {
            break;
        }
        s.hero(jugg).attack(foe).until_hit();
        s.hero(jugg).stop();
    }
    let brk_crits = s
        .events_for(jugg)
        .since(m_brk)
        .all()
        .filter(|e| matches!(e.kind, EventKind::Damaged { critical: true, .. }))
        .count();
    assert_eq!(brk_crits, 0, "Broken Juggernaut must never crit");
}

#[test]
fn bladeform_innate_12_cap_break_linger_hostile_only_and_l10_talent() {
    // 1. Fresh L1 Juggernaut carries Bladeform (kept across ResetHero), stacks every 2s up to 12,
    // Break keeps bonuses without adding stacks, hostile damage (hero or creep) triggers 2s linger,
    // L10L cuts gain interval to 1.0s!
    let (mut s, [jugg, nyx]) =
        TestServer::arena_duel_at(HeroId::JUGGERNAUT, HeroId::NYX_ASSASSIN, 450);
    s.hero(jugg).reset_hero();
    s.hero(jugg)
        .level(10)
        .root_self(secs(60.0))
        .disarm_self(secs(60.0))
        .at(ARENA_WEST);
    s.hero(nyx)
        .level(6)
        .skills(&[(AbilityId::VENDETTA, 1)])
        .root_self(secs(60.0))
        .at(arena_east(450));

    let agi0 = s.view(jugg).attributes.agility;
    let ms0 = s.view(jugg).move_speed;
    // Wait 4.1s -> 2 stacks; wait 25s total -> stops at 12 stacks!
    s.advance(secs(4.1));
    assert!(s.view(jugg).has_effect(EffectId::BLADEFORM));
    assert!(s.view(jugg).attributes.agility > agi0);
    assert!(s.view(jugg).move_speed > ms0);
    s.advance(secs(22.0));
    assert_eq!(
        s.view(jugg)
            .effect(EffectId::BLADEFORM)
            .and_then(|e| e.stacks),
        Some(12),
        "Bladeform caps at 12 stacks"
    );

    // Hostile non-removal damage (enemy hero attack) resets BLADEFORM into 2.0s BLADEFORM_LINGER!
    let agi12 = s.view(jugg).attributes.agility;
    s.hero(nyx).at(arena_east(120));
    s.hero(nyx).attack(jugg).until_hit();
    s.hero(nyx).stop();
    s.wait_for_effect(jugg, EffectId::BLADEFORM_LINGER, secs(1.0));
    assert!(!s.view(jugg).has_effect(EffectId::BLADEFORM));
    assert!(
        (s.view(jugg).attributes.agility - agi12).abs() <= Fixed::from_ratio(1, 10),
        "bonuses stay during 2s linger: {agi12} -> {}",
        s.view(jugg).attributes.agility
    );
    s.advance(secs(2.2));
    assert!(!s.view(jugg).has_effect(EffectId::BLADEFORM_LINGER));
    assert_eq!(s.view(jugg).attributes.agility, agi0);

    // Break (Nyx Vendetta: 4.0s Break, outlasts 2.0s linger) prevents new Bladeform stacks until Break expires!
    s.advance(secs(2.2));
    assert!(s.view(jugg).has_effect(EffectId::BLADEFORM));
    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    s.hero(nyx).attack(jugg).until_hit();
    s.hero(nyx).stop();
    s.wait_for_status(jugg, StatusFlags::BROKEN, secs(1.0));
    s.advance(secs(2.2)); // linger expires while still Broken for ~1.8s
    assert!(s.view(jugg).has_status(StatusFlags::BROKEN));
    assert!(!s.view(jugg).has_effect(EffectId::BLADEFORM));
    s.advance(secs(1.5));
    assert!(
        !s.view(jugg).has_effect(EffectId::BLADEFORM),
        "Broken Juggernaut must not accrue Bladeform stacks"
    );
    s.wait_until(secs(3.0), "Vendetta Break expires", |s| {
        !s.view(jugg).has_status(StatusFlags::BROKEN)
    });

    // L10L (-1s stack gain time -> 1.0s): gains >= 2 stacks in 2.3s!
    s.hero(jugg).talent(TalentSlot(0));
    s.advance(secs(2.3));
    assert!(
        s.view(jugg)
            .effect(EffectId::BLADEFORM)
            .and_then(|e| e.stacks)
            .unwrap_or(0)
            >= 2,
        "L10L -1s Bladeform gain time grants >= 2 stacks in ~2.3s"
    );
}

#[test]
fn omnislash_invulnerability_invis_early_end_linkens_l25_and_spin_item_tp_order_rules() {
    // 1. Omnislash L3: invulnerable, deals >= 600 dmg over 3.5s, ends early if only remaining enemy is invisible,
    // blocked by Linken's, L25R adds +1.0s duration!
    let (mut s, [jugg, foe]) = TestServer::arena_duel_at(HeroId::JUGGERNAUT, HeroId::PUDGE, 250);
    s.hero(jugg)
        .level(25)
        .skills(&[(AbilityId::BLADE_DANCE, 4), (AbilityId::OMNISLASH, 3)]);
    s.hero(foe)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(250));

    let m = s.checkpoint();
    s.hero(jugg).cast_on(AbilityId::OMNISLASH, foe).until_cast();
    assert!(s.view(jugg).has_effect(EffectId::OMNISLASH));
    assert!(s.view(jugg).has_status(StatusFlags::INVULNERABLE));
    s.wait_for_effect_end(jugg, EffectId::OMNISLASH, secs(5.0));
    let dealt = s.events_for(jugg).since(m).damaged(foe).total();
    assert!(
        dealt >= 600,
        "Omnislash L3 must deal >= 600 dmg (got {dealt})"
    );

    // Early termination when creep dies and nearby enemy hero is invisible in fog!
    let (mut sf, [jf, foef]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::BLADE_DANCE, 4)
                .learn(AbilityId::OMNISLASH, 3),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(200)),
        ])
        .build();
    sf.hero(foef)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .item(ItemId::SHADOW_BLADE)
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast();
    sf.advance(secs(0.5));
    let creep = sf.spawn_demo_melee_creep(jf, Team::Dire, arena_east(150));
    sf.unit(creep).root_self(secs(10.0)).disarm_self(secs(10.0));
    sf.hero(jf).damage_on(creep, 540, DamageKind::Pure);
    let invis_hp0 = sf.view(foef).hp;
    sf.hero(jf)
        .cast_on(AbilityId::OMNISLASH, creep)
        .until_cast();
    sf.advance(secs(1.0));
    assert_eq!(
        sf.view(foef).hp,
        invis_hp0,
        "Omnislash must not jump to invisible enemy"
    );
    assert!(
        !sf.view(jf).has_effect(EffectId::OMNISLASH),
        "Omnislash ends early with no visible target"
    );

    // Linken's Sphere blocks Omnislash on cast.
    let (mut sl, [jl, fl]) = TestServer::arena_duel_at(HeroId::JUGGERNAUT, HeroId::PUDGE, 250);
    sl.hero(jl).level(25).skills(&[(AbilityId::OMNISLASH, 3)]);
    sl.hero(fl)
        .item(ItemId::LINKENS_SPHERE)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    sl.hero(jl).cast_on(AbilityId::OMNISLASH, fl).until_cast();
    sl.advance(ms(150));
    assert!(
        !sl.view(jl).has_effect(EffectId::OMNISLASH),
        "Linken's blocks Omnislash"
    );

    // 2. Mutual refusal: Omnislash refused during Blade Fury, Blade Fury refused during Omnislash;
    // Healing Ward castable in BOTH; TP Scroll works during Blade Fury and is refused during Omnislash!
    let (mut sm, [jm, fm]) = TestServer::arena_duel_at(HeroId::JUGGERNAUT, HeroId::PUDGE, 1200);
    sm.hero(jm)
        .level(6)
        .skills(&[
            (AbilityId::BLADE_FURY, 1),
            (AbilityId::HEALING_WARD, 1),
            (AbilityId::OMNISLASH, 1),
        ])
        .item("item_black_king_bar")
        .item("item_phase_boots")
        .item("item_blink")
        .item(ItemId::FORCE_STAFF)
        .refresh();
    let c1 = sm.spawn_demo_melee_creep(jm, Team::Dire, arena_east(150));
    sm.unit(c1).root_self(secs(30.0)).disarm_self(secs(30.0));
    sm.hero(fm).root_self(secs(30.0)).disarm_self(secs(30.0));

    // During Blade Fury: Omnislash refused (Disabled, 0 CD), Healing Ward + BKB + Phase + Blink + Force Staff + TP Scroll ALL work!
    sm.hero(jm).cast(AbilityId::BLADE_FURY).until_cast();
    sm.advance(ms(300));
    sm.hero(jm)
        .try_cast_on(AbilityId::OMNISLASH, c1)
        .expect_rejected(RejectReason::Disabled);
    assert!(sm.view(jm).ability_ready(AbilityId::OMNISLASH));
    sm.hero(jm)
        .cast_on(AbilityId::HEALING_WARD, arena_offset(0, 150))
        .until_cast();
    assert!(sm.view(jm).has_effect(EffectId::BLADE_FURY));
    sm.hero(jm).use_item("item_phase_boots").until_cast();
    sm.hero(jm)
        .use_item_on("item_blink", arena_offset(0, 350))
        .until_cast();
    sm.hero(jm)
        .use_item_on(ItemId::FORCE_STAFF, jm)
        .until_cast();
    // Wait for Force Staff push to finish before refreshing and testing TP Scroll during Blade Fury.
    sm.advance(secs(0.6));
    sm.hero(jm).refresh();
    sm.hero(jm).cast(AbilityId::BLADE_FURY).until_cast();
    let start_pos = sm.view(jm).pos;
    sm.hero(jm).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    });
    sm.wait_until(secs(3.5), "TP finishes during Blade Fury", |s| {
        !s.view(jm).pos.within(start_pos, Fixed::from_int(1000))
    });
    assert!(
        sm.view(jm).town_portal.is_none(),
        "last TP Scroll charge consumed on teleport"
    );

    // During Omnislash: Blade Fury & TP Scroll refused (Disabled), BKB & Phase Boots & Healing Ward work,
    // Blink & Force Staff do not execute, and Move order waits until Omnislash ends!
    let (mut so, [jo, _fo]) = TestServer::arena_duel_at(HeroId::JUGGERNAUT, HeroId::PUDGE, 1200);
    so.hero(jo)
        .level(6)
        .skills(&[
            (AbilityId::BLADE_FURY, 1),
            (AbilityId::HEALING_WARD, 1),
            (AbilityId::OMNISLASH, 1),
        ])
        .item("item_black_king_bar")
        .item("item_phase_boots")
        .item("item_blink")
        .item(ItemId::FORCE_STAFF)
        .refresh();
    let co1 = so.spawn_demo_melee_creep(jo, Team::Dire, arena_east(150));
    let co2 = so.spawn_demo_melee_creep(jo, Team::Dire, arena_offset(250, 60));
    so.unit(co1).root_self(secs(20.0)).disarm_self(secs(20.0));
    so.unit(co2).root_self(secs(20.0)).disarm_self(secs(20.0));
    so.hero(jo).cast_on(AbilityId::OMNISLASH, co1).until_cast();
    so.advance(ms(200));
    so.hero(jo)
        .try_cast(AbilityId::BLADE_FURY)
        .expect_rejected(RejectReason::Disabled);
    so.hero(jo)
        .try_order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::Disabled);
    assert_eq!(so.view(jo).town_portal.as_ref().unwrap().cooldown_left, 0);
    so.hero(jo)
        .cast_on(AbilityId::HEALING_WARD, arena_offset(0, 150))
        .until_cast();
    so.hero(jo).use_item("item_phase_boots").until_cast();
    so.hero(jo).use_item("item_black_king_bar").until_cast();
    assert!(so.view(jo).item("item_phase_boots").cooldown_left > 0);
    assert!(so.view(jo).item("item_black_king_bar").cooldown_left > 0);
    // Blink & Force Staff are refused (or remain off CD) during Omnislash.
    let _ = so
        .hero(jo)
        .try_use_item_on("item_blink", arena_offset(0, 400));
    let _ = so.hero(jo).try_use_item_on(ItemId::FORCE_STAFF, jo);
    so.advance(ms(150));
    assert_eq!(so.view(jo).item("item_blink").cooldown_left, 0);
    assert_eq!(so.view(jo).item(ItemId::FORCE_STAFF).cooldown_left, 0);
    // Move order mid-Omnislash does not cancel it and takes effect after Omnislash finishes!
    let dest = arena_offset(-300, 0);
    so.hero(jo).move_to(dest);
    assert!(so.view(jo).has_effect(EffectId::OMNISLASH));
    so.wait_for_effect_end(jo, EffectId::OMNISLASH, secs(4.0));
    so.wait_until(
        secs(3.0),
        "Juggernaut walks to move dest after Omnislash",
        |s| s.view(jo).pos.within(dest, Fixed::from_int(40)),
    );
    let _ = Vec2::ZERO;
}

#[test]
fn juggernaut_healing_ward_adds_percentage_health_regeneration_to_allied_heroes() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let (mut s, [jugg, sven, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(ARENA_WEST)
                .learn(AbilityId::HEALING_WARD, 1),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 220)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 900)),
        ])
        .build();
    let regen0 = s.view(sven).hp_regen;
    let ward_regen = Fixed::from_ratio(s.view(sven).max_hp * 2, 100);
    let __v1 = s.view(sven).pos;
    s.hero(jugg)
        .cast_on(AbilityId::HEALING_WARD, __v1)
        .until_effect(sven, EffectId::HEALING_WARD_HEAL);
    let gained = s.view(sven).hp_regen - regen0;
    assert!((gained - ward_regen).abs() < Fixed::from_ratio(1, 1000));
}

#[test]
fn juggernaut_break_preserves_existing_bladeform_agility_and_speed() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [jugg, sd]) =
        TestServer::arena_duel_at(HeroId::JUGGERNAUT, HeroId::SHADOW_DEMON, 2000);
    s.hero(sd)
        .level(6)
        .learn(AbilityId::DEMONIC_PURGE, 1)
        .item("item_ultimate_scepter");
    s.advance(secs(12.0));
    let stacks0 = s.view(jugg).effect_stacks(EffectId::BLADEFORM).unwrap_or(0);
    assert!(stacks0 >= 4);
    let agi0 = s.view(jugg).attributes.agility;

    let __v1 = s.view(jugg).pos;
    s.hero(sd).at(east(__v1, 400));
    s.hero(sd).cast_on(AbilityId::DEMONIC_PURGE, jugg);
    s.wait_until(secs(1.0), "Scepter Demonic Purge breaks Jugg", |s| {
        s.view(jugg).has_status(StatusFlags::BROKEN)
    });
    assert_eq!(
        s.view(jugg).effect_stacks(EffectId::BLADEFORM),
        Some(stacks0)
    );
    assert_eq!(s.view(jugg).attributes.agility, agi0);
}

#[test]
fn juggernaut_omnislash_does_not_target_enemy_towers() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [jugg, axe]) = TestServer::builder()
        .arena_defaults()
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .level(6)
                .learn(AbilityId::OMNISLASH, 1),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let tower = s.tower(axe, Team::Dire, 1, 1);
    let tower_pos = s.unit_view(tower).pos;
    let tower_hp0 = s.unit_view(tower).hp;
    s.hero(axe).at(east(tower_pos, -140)).set_pools(1, 100);
    s.hero(jugg).at(east(tower_pos, -240));
    s.hero(jugg)
        .cast_on(AbilityId::OMNISLASH, axe)
        .until_effect(jugg, EffectId::OMNISLASH);
    s.wait_for_effect_end(jugg, EffectId::OMNISLASH, secs(1.4));
    assert!(!s.is_alive(axe));
    assert_eq!(s.unit_view(tower).hp, tower_hp0);
}

#[test]
fn juggernaut_omnislash_waits_grace_period_before_ending() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [jugg, cm, lina, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::OMNISLASH, 1),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN).at(east(ARENA_WEST, 120)),
            SeatSpec::dire(HeroId::LINA).at(east(ARENA_WEST, 150)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 1500)),
        ])
        .build();
    s.hero(cm).set_pools(1, 100);
    s.hero(lina).set_pools(1, 100);
    let axe_hp0 = s.view(axe).hp;
    s.hero(jugg).cast_on(AbilityId::OMNISLASH, cm);
    s.wait_until(secs(2.0), "CM dies to slash #1", |s| !s.is_alive(cm));
    let t1 = s.game_time();
    s.wait_until(secs(2.0), "Lina dies to slash #2", |s| !s.is_alive(lina));
    let t2 = s.game_time();
    let interval = t2.saturating_sub(t1).max(ms(34));

    // Wait interval + 67ms (< 150ms grace window): Omnislash stays active and picks up Axe.
    s.advance(interval + ms(67));
    assert!(s.view(jugg).has_effect(EffectId::OMNISLASH));
    let __v1 = s.view(jugg).pos;
    s.hero(axe).at(east(__v1, 120));
    s.advance(interval + ms(170));
    assert!(s.view(jugg).has_effect(EffectId::OMNISLASH) && s.view(axe).hp < axe_hp0);

    // Move Axe away past the 150ms empty-target grace window: Omnislash ends.
    s.hero(axe).at(east(ARENA_WEST, 1500));
    s.wait_for_effect_end(jugg, EffectId::OMNISLASH, interval + ms(300));
}

/// H2-018: Juggernaut Bladeform must reset stacks & enter linger on enemy lane creep damage
/// (live Dota 7.42a confirmed: creep attack resets `1 -> 0`).
#[test]
fn juggernaut_bladeform_fades_on_creep_damage() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [jugg, _axe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .immortal_heroes(true)
    .build();

    s.wait_stacks(jugg, EffectId::BLADEFORM, 1);
    let mark = s.checkpoint();
    s.create_creeps(jugg, true, arena_east(80));
    s.wait_until(secs(5.0), "enemy creep deals damage to Juggernaut", |s| {
        s.events_for(jugg)
            .since(mark)
            .damaged(jugg)
            .positive()
            .any()
    });

    let stacks_after = s.view(jugg).effect_stacks(EffectId::BLADEFORM).unwrap_or(0);
    assert_eq!(
        stacks_after, 0,
        "Juggernaut Bladeform did not reset on lane creep attack (H2-018)"
    );
}
