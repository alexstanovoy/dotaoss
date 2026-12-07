//! Behavioral protocol tests for Juggernaut (`npc_dota_hero_juggernaut`, Dota 7.42a):
//! Blade Fury, Healing Ward, Blade Dance, Bladeform, and Omnislash.

use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, RejectReason, StatusFlags, TalentSlot, Target, Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, Seat, SeatHandle, TestServer, arena_east, arena_offset, assert_duration_approx,
    east, ms, secs,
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
    assert!(
        s.view(jugg).move_speed >= base_ms + Fixed::from_int(45)
            && s.view(jugg).move_speed <= base_ms + Fixed::from_int(48)
    );
    let expected_mr = Fixed::ONE - (Fixed::ONE - base_mr).mul_ratio(20, 100);
    assert!((s.view(jugg).magic_resist.raw - expected_mr.raw).abs() <= 64);

    // End Basic Dispel cleanses dormant Crystal Nova applied mid-spin.
    s.hero(cm)
        .refresh()
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.wait_for_effect_end(jugg, Ef::BLADE_FURY, secs(6.0));
    s.advance(ms(50));
    s.expect_no_status(jugg, StatusFlags::DISARMED);
    s.expect_no_effect(jugg, Ef::CRYSTAL_NOVA);
    let dealt = s.ability_damage_since(jugg, mark_spin, Ab::BLADE_FURY, foe);
    assert!((550..=670).contains(&dealt), "got {dealt}");

    // Without Scepter against BKB foe: reduced Magical damage, zero normal attack launches.
    s.hero(jugg).refresh().hold();
    s.activate_bkb(foe);
    s.hero(foe).hold();
    let log_bkb = s.measure(jugg, |s| {
        s.hero(jugg).cast(Ab::BLADE_FURY).until_cast();
        s.hero(jugg).attack(foe);
        s.advance(secs(1.0));
    });
    log_bkb.damaged(foe).by_ability(Ab::BLADE_FURY).assert_any();
    log_bkb.attack_launched().by(jugg).assert_none();
    s.wait_for_effect_end(jugg, Ef::BLADE_FURY, secs(5.0));

    // With Scepter: periodic 75% physical attacks on BKB foe keep rhythm when AS rises.
    s.hero(jugg).scepter().refresh();
    s.activate_bkb(foe);
    let m_scep = s.checkpoint();
    s.hero(jugg).cast(Ab::BLADE_FURY).until_cast();
    s.wait_until(secs(1.5), "1st Scepter spin physical attack", |s| {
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
    s.advance(secs(2.5));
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
    assert!(gaps.iter().all(|&g| g + ms(35) >= steady));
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
    s.unit(creep).root_self(secs(15.0)).disarm_self(secs(15.0));

    let mc = s.checkpoint();
    s.hero(jugg).cast(Ab::BLADE_FURY).until_cast();
    let t_cast = s.game_time();
    s.advance(secs(4.95));
    s.expect_effect(jugg, Ef::BLADE_FURY);
    s.advance(ms(100));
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
            .all(|w| (ms(195)..=ms(205)).contains(&w[1].0.saturating_sub(w[0].0)))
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
    s.advance(secs(1.1));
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
    s.advance(secs(2.7));
    s.expect_no_effect(jugg, Ef::HEALING_WARD_HEAL);

    // Shard (+1 hit -> 2 hits) + L10R (-12s CD: 60s -> 48s).
    s.hero(jugg)
        .shard()
        .talent(TalentSlot(1))
        .refresh()
        .cast_on(Ab::HEALING_WARD, arena_east(100))
        .until_cast();
    assert_duration_approx(
        s.view(jugg).ability_cooldown_remaining(Ab::HEALING_WARD),
        secs(48.0),
        ms(300),
        "L10R -12s Healing Ward CD = 48s",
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
    s.hero(jugg).root_self(secs(30.0));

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
    assert!((2..=8).contains(&crits) && crit_heals == crits);

    // Break completely suspends Blade Dance (0 crits in 8 swings).
    s.hero(jugg).break_passives(secs(10.0));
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
        .root_self(secs(60.0))
        .disarm_self(secs(60.0))
        .at(ARENA_WEST);
    s.hero(nyx).root_self(secs(60.0));

    let (agi0, ms0) = (s.view(jugg).attributes.agility, s.view(jugg).move_speed);
    s.advance(secs(4.1));
    s.expect_effect(jugg, Ef::BLADEFORM);
    assert!(s.view(jugg).attributes.agility > agi0 && s.view(jugg).move_speed > ms0);
    s.advance(secs(22.0));
    assert_eq!(s.view(jugg).effect_stacks(Ef::BLADEFORM), Some(12));

    // Hostile non-removal damage resets BLADEFORM into 2.0s BLADEFORM_LINGER.
    let agi12 = s.view(jugg).attributes.agility;
    s.hero(nyx).at(arena_east(120)).attack(jugg).until_hit();
    s.hero(nyx).stop();
    s.wait_effect(jugg, Ef::BLADEFORM_LINGER);
    s.expect_no_effect(jugg, Ef::BLADEFORM);
    assert!((s.view(jugg).attributes.agility - agi12).abs() <= Fixed::from_ratio(1, 10));
    s.advance(secs(2.2));
    s.expect_no_effect(jugg, Ef::BLADEFORM_LINGER);
    assert_eq!(s.view(jugg).attributes.agility, agi0);

    // Vendetta Break (4s > 2s linger) prevents new Bladeform stacks until Break expires.
    s.advance(secs(2.2));
    s.expect_effect(jugg, Ef::BLADEFORM);
    s.hero(nyx)
        .cast(Ab::VENDETTA)
        .until_cast()
        .attack(jugg)
        .until_hit();
    s.hero(nyx).stop();
    s.wait_status(jugg, StatusFlags::BROKEN);
    s.advance(secs(2.2));
    s.expect_status(jugg, StatusFlags::BROKEN);
    s.expect_no_effect(jugg, Ef::BLADEFORM);
    s.advance(secs(1.5));
    s.expect_no_effect(jugg, Ef::BLADEFORM);
    s.wait_status_end(jugg, StatusFlags::BROKEN);

    // L10L (-1s gain time -> 1.0s): gains >= 2 stacks in 2.3s.
    s.hero(jugg).talent(TalentSlot(0));
    s.advance(secs(2.3));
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
            s.wait_for_effect_end(jugg, Ef::OMNISLASH, secs(5.0));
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
    sf.advance(secs(0.5));
    let creep = sf.spawn_demo_melee_creep(jf, Team::Dire, arena_east(150));
    sf.unit(creep).root_self(secs(10.0)).disarm_self(secs(10.0));
    sf.hero(jf).damage_on(creep, 540, DamageKind::Pure);
    let invis_hp0 = sf.view(foef).hp;
    sf.hero(jf).cast_on(Ab::OMNISLASH, creep).until_cast();
    sf.advance(secs(1.0));
    assert_eq!(sf.view(foef).hp, invis_hp0);
    sf.expect_no_effect(jf, Ef::OMNISLASH);

    // 3. Linken's Sphere blocks Omnislash on cast.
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
    sl.hero(jl).cast_on(Ab::OMNISLASH, fl).until_cast();
    sl.advance(ms(150));
    sl.expect_no_effect(jl, Ef::OMNISLASH);
}

#[test]
fn blade_fury_refuses_omnislash_and_allows_ward_items_and_tp_scroll() {
    let (mut s, [jugg, _]) = jugg_kit_arena();
    let c1 = s.spawn_demo_melee_creep(jugg, Team::Dire, arena_east(150));
    s.unit(c1).root_self(secs(30.0)).disarm_self(secs(30.0));

    s.hero(jugg).cast(Ab::BLADE_FURY).until_cast();
    s.advance(ms(300));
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
    s.advance(secs(0.6));
    s.hero(jugg).refresh().cast(Ab::BLADE_FURY).until_cast();
    let start_pos = s.view(jugg).pos;
    s.hero(jugg).use_item(ItemId::TOWN_PORTAL_SCROLL);
    s.wait_until(secs(3.5), "TP finishes during Blade Fury", |s| {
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
        s.unit(c).root_self(secs(20.0)).disarm_self(secs(20.0));
    }

    s.hero(jugg).cast_on(Ab::OMNISLASH, co1).until_cast();
    s.advance(ms(200));
    s.hero(jugg)
        .try_cast(Ab::BLADE_FURY)
        .expect_rejected(RejectReason::Disabled);
    s.hero(jugg)
        .try_order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::Disabled);
    assert_eq!(s.view(jugg).town_portal.as_ref().unwrap().cooldown_left, 0);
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

    let _ = s
        .hero(jugg)
        .try_use_item_on("item_blink", arena_offset(0, 400));
    let _ = s.hero(jugg).try_use_item_on(ItemId::FORCE_STAFF, jugg);
    s.advance(ms(150));
    assert!(s.view(jugg).item_ready("item_blink") && s.view(jugg).item_ready(ItemId::FORCE_STAFF));

    let dest = arena_offset(-300, 0);
    s.hero(jugg).move_to(dest);
    s.expect_effect(jugg, Ef::OMNISLASH);
    s.wait_for_effect_end(jugg, Ef::OMNISLASH, secs(4.0));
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
    assert!((s.view(sven).hp_regen - regen0 - ward_regen).abs() < Fixed::from_ratio(1, 1000));
}

#[test]
fn juggernaut_break_preserves_existing_bladeform_agility_and_speed() {
    let (mut s, [jugg, _]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT),
        Seat::dire(HeroId::SHADOW_DEMON).east(2000),
    ])
    .build();
    s.advance(secs(12.0));
    let stacks0 = s.view(jugg).effect_stacks(Ef::BLADEFORM).unwrap_or(0);
    assert!(stacks0 >= 4);
    let agi0 = s.view(jugg).attributes.agility;

    s.hero(jugg).break_passives(secs(5.0));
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
    s.wait_for_effect_end(jugg, Ef::OMNISLASH, secs(1.4));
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
    let interval = s.game_time().saturating_sub(t1).max(ms(34));

    // Wait interval + 67ms (< 150ms grace window): Omnislash stays active and picks up Axe.
    s.advance(interval + ms(67));
    s.expect_effect(jugg, Ef::OMNISLASH);
    let jpos = s.view(jugg).pos;
    s.hero(axe).at(east(jpos, 120));
    s.advance(interval + ms(170));
    assert!(s.view(jugg).has_effect(Ef::OMNISLASH) && s.view(axe).hp < axe_hp0);

    // Move Axe past 150ms empty-target grace window: Omnislash ends.
    s.hero(axe).at(arena_east(1500));
    s.wait_for_effect_end(jugg, Ef::OMNISLASH, interval + ms(300));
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
    s.wait_until(secs(5.0), "enemy creep deals damage to Juggernaut", |s| {
        s.events_for(jugg)
            .since(mark)
            .damaged(jugg)
            .positive()
            .any()
    });
    assert_eq!(s.view(jugg).effect_stacks(Ef::BLADEFORM).unwrap_or(0), 0);
}
