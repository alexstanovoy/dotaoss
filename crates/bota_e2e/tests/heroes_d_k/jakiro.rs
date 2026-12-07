//! Behavioral protocol tests for Jakiro (`npc_dota_hero_jakiro`, Dota 7.42a).

use bota_proto::{
    AbilityId, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, StatusFlags, TalentSlot,
    Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn dual_breath_and_ice_path_damage_slow_stun_and_dormant_742_bkb() {
    // 1. Dual Breath: Ice slows Pudge 280 -> 168 (-40%), Fire burns; BKB takes burn while slow stays dormant then wakes!
    let (mut s, [jak, foe]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::PUDGE, 400);
    s.hero(jak)
        .level(10)
        .skills(&[(AbilityId::DUAL_BREATH, 4)])
        .root_self(secs(30.0))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(400));
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(280));
    let hp0 = s.view(foe).hp;
    s.hero(jak)
        .cast_on(AbilityId::DUAL_BREATH, arena_east(400))
        .until_cast();
    s.advance(secs(1.8));
    assert!(s.view(foe).has_effect(EffectId::DUAL_BREATH_SLOW));
    assert!(s.view(foe).has_effect(EffectId::DUAL_BREATH_BURN));
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(168));
    assert!(s.view(foe).hp < hp0);

    // BKB: Fire burn hits, Ice slow dormant during BKB and wakes up once BKB expires!
    let (mut sb, [jak_b, foe_b]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::PUDGE, 400);
    sb.hero(jak_b)
        .level(10)
        .skills(&[(AbilityId::DUAL_BREATH, 4)])
        .root_self(secs(30.0))
        .disarm_self(secs(30.0));
    sb.hero(foe_b)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .item("item_black_king_bar")
        .at(arena_east(400))
        .use_item("item_black_king_bar")
        .until_cast();
    // Wait until ~1.5s remain on 9s BKB (t+7.3s), cast Dual Breath, verify slow dormant during BKB and wakes right when BKB expires!
    sb.advance(secs(7.3));
    let ms_bkb = sb.view(foe_b).move_speed;
    let hp_bkb = sb.view(foe_b).hp;
    sb.hero(jak_b)
        .cast_on(AbilityId::DUAL_BREATH, arena_east(400))
        .until_cast();
    sb.advance(secs(1.0));
    assert!(sb.view(foe_b).has_status(StatusFlags::DEBUFF_IMMUNE));
    assert!(
        sb.view(foe_b).hp < hp_bkb,
        "7.42 BKB takes Dual Breath burn"
    );
    assert_eq!(
        sb.view(foe_b).move_speed,
        ms_bkb,
        "Ice slow suppressed under BKB"
    );
    sb.wait_until(secs(3.0), "BKB expires", |s| {
        !s.view(foe_b).has_status(StatusFlags::DEBUFF_IMMUNE)
    });
    sb.advance(ms(50));
    assert_eq!(
        sb.view(foe_b).move_speed,
        Fixed::from_int(168),
        "dormant Dual Breath slow wakes after BKB expires"
    );

    // 2. Ice Path: 37 Magical dmg + stun; BKB takes 15 Magical dmg and stun wakes after BKB expires!
    let (mut si, [jak_i, foe_i]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::PUDGE, 500);
    si.hero(jak_i)
        .level(10)
        .skills(&[(AbilityId::ICE_PATH, 4)])
        .root_self(secs(30.0))
        .disarm_self(secs(30.0));
    si.hero(foe_i)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .item("item_black_king_bar")
        .at(arena_east(500));
    let m_i = si.checkpoint();
    si.hero(jak_i)
        .cast_on(AbilityId::ICE_PATH, arena_east(500))
        .until_cast();
    si.advance(secs(1.2));
    assert_eq!(
        si.ability_damage_since(jak_i, m_i, AbilityId::ICE_PATH, foe_i),
        37
    );
    assert!(si.view(foe_i).has_effect(EffectId::ICE_PATH_STUN));
    assert!(si.view(foe_i).has_status(StatusFlags::STUNNED));

    si.wait_for_effect_end(foe_i, EffectId::ICE_PATH_STUN, secs(4.0));
    si.hero(jak_i).refresh();
    si.hero(foe_i).use_item("item_black_king_bar").until_cast();
    // 1st-use BKB is 9.0s -> cast Ice Path at t+6.7s (~0.65s cast point + 0.5s form -> hits around t+7.85s)
    // so stun is suppressed while BKB is still up and wakes when BKB expires at t+9.0s!
    si.advance(secs(6.7));
    let m_ib = si.checkpoint();
    si.hero(jak_i)
        .cast_on(AbilityId::ICE_PATH, arena_east(500))
        .until_cast();
    si.advance(secs(0.7));
    assert!(si.view(foe_i).has_status(StatusFlags::DEBUFF_IMMUNE));
    assert_eq!(
        si.ability_damage_since(jak_i, m_ib, AbilityId::ICE_PATH, foe_i),
        15
    );
    assert!(
        !si.view(foe_i).has_status(StatusFlags::STUNNED),
        "stun suppressed under BKB"
    );
    si.wait_until(secs(3.0), "BKB expires", |s| {
        !s.view(foe_i).has_status(StatusFlags::DEBUFF_IMMUNE)
    });
    assert!(
        si.view(foe_i).has_status(StatusFlags::STUNNED),
        "dormant Ice Path stun wakes after BKB"
    );
}

#[test]
fn liquid_fire_and_ice_lockstep_shared_or_shard_cd_bkb_range_and_tower_target() {
    // 1. Lockstep leveling: 1 point in Liquid Fire raises BOTH Liquid Fire and Liquid Ice to 1!
    let (mut s, [jak, foe]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::PUDGE, 400);
    s.hero(jak).skills(&[(AbilityId::LIQUID_FIRE, 1)]);
    assert_eq!(s.view(jak).ability(AbilityId::LIQUID_FIRE).level, Some(1));
    assert_eq!(s.view(jak).ability(AbilityId::LIQUID_ICE).level, Some(1));

    // Without Shard, casting Liquid Fire puts BOTH on 4s (120t) CD and splashes burn to nearby creep.
    s.hero(jak).level(10).skills(&[(AbilityId::LIQUID_FIRE, 3)]);
    s.hero(foe)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(400));
    let creep = s.spawn_demo_melee_creep(jak, Team::Dire, arena_east(550));
    s.unit(creep).root_self(secs(25.0)).disarm_self(secs(25.0));
    s.hero(jak)
        .cast_on(AbilityId::LIQUID_FIRE, foe)
        .until_cast();
    s.advance(secs(0.7));
    assert!(s.view(foe).has_effect(EffectId::LIQUID_FIRE_BURN));
    assert!(s.unit_view(creep).has_effect(EffectId::LIQUID_FIRE_BURN));
    assert!(
        s.view(jak).ability(AbilityId::LIQUID_ICE).cooldown_left > 80,
        "without Shard, Liquid Fire shares CD with Liquid Ice"
    );

    // With Shard, Liquid Fire and Liquid Ice have independent cooldowns!
    for (ab, other, ef) in [
        (
            AbilityId::LIQUID_FIRE,
            AbilityId::LIQUID_ICE,
            EffectId::LIQUID_FIRE_BURN,
        ),
        (
            AbilityId::LIQUID_ICE,
            AbilityId::LIQUID_FIRE,
            EffectId::LIQUID_ICE_DEBUFF,
        ),
    ] {
        let (mut sh, [jh, fh]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::PUDGE, 400);
        sh.hero(jh)
            .level(10)
            .skills(&[(AbilityId::LIQUID_FIRE, 4)])
            .shard();
        sh.hero(fh)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(400));
        sh.hero(jh).cast_on(ab, fh).until_cast();
        assert!(sh.view(jh).ability(ab).cooldown_left > 100);
        assert_eq!(
            sh.view(jh).ability(other).cooldown_left,
            0,
            "Shard splits Liquid Fire/Ice CDs"
        );
        sh.advance(secs(0.8));
        assert!(sh.view(fh).has_effect(ef));
    }

    // 2. BKB: Liquid Fire still castable on BKB (burn dormant, AS slow suppressed);
    // Liquid Ice attack bonus (24 dmg) suppressed under BKB and resumes once BKB ends!
    let (mut sb, [jb, fb]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::PUDGE, 350);
    sb.hero(jb).level(10).skills(&[(AbilityId::LIQUID_FIRE, 4)]);
    sb.hero(fb)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .item("item_black_king_bar")
        .at(arena_east(350))
        .use_item("item_black_king_bar")
        .until_cast();
    let as0 = sb.view(fb).attack_speed;
    sb.hero(jb).cast_on(AbilityId::LIQUID_FIRE, fb).until_cast();
    sb.advance(secs(0.8));
    assert!(sb.view(fb).has_effect(EffectId::LIQUID_FIRE_BURN));
    assert_eq!(
        sb.view(fb).attack_speed,
        as0,
        "Liquid Fire AS slow suppressed under BKB"
    );

    // Liquid Ice (4.0s duration) on 9.0s BKB: wait 4.8s -> lands around t+6.2s while BKB still has ~2.8s left,
    // dormant during BKB (no 24-dmg attack-bonus proc), then procs 24 dmg once BKB ends around t+9.0s!
    sb.advance(secs(4.8));
    sb.hero(jb)
        .refresh()
        .cast_on(AbilityId::LIQUID_ICE, fb)
        .until_cast();
    sb.advance(secs(0.5));
    assert!(sb.view(fb).has_effect(EffectId::LIQUID_ICE_DEBUFF));
    assert!(sb.view(fb).has_status(StatusFlags::DEBUFF_IMMUNE));
    let m_during = sb.checkpoint();
    sb.hero(jb).attack(fb).until_hit();
    sb.hero(jb).stop();
    // Filter specifically for the 24-dmg on-hit bonus proc (excluding periodic 30-dmg Magical DoT ticks!).
    let during_hits = sb
        .events_for(jb)
        .since(m_during)
        .damaged(fb)
        .by(Inflictor::Ability(AbilityId::LIQUID_ICE))
        .amounts();
    assert!(
        !during_hits.contains(&24),
        "dormant Liquid Ice must not proc 24-dmg attack bonus during BKB: {during_hits:?}"
    );
    sb.wait_until(secs(4.0), "BKB expires", |s| {
        !s.view(fb).has_status(StatusFlags::DEBUFF_IMMUNE)
    });
    assert!(sb.view(fb).has_effect(EffectId::LIQUID_ICE_DEBUFF));
    let m_after = sb.checkpoint();
    sb.hero(jb).attack(fb).until_hit();
    sb.hero(jb).stop();
    let after_hits = sb
        .events_for(jb)
        .since(m_after)
        .damaged(fb)
        .by(Inflictor::Ability(AbilityId::LIQUID_ICE))
        .amounts();
    assert!(
        after_hits.contains(&24),
        "Liquid Ice must proc 24-dmg attack bonus once BKB expires: {after_hits:?}"
    );

    // 3. Extended attack range (L15R +175 + Dragon Lance +140): both Liquid Fire & Ice cast at 705u without walking!
    for (ab, ef) in [
        (AbilityId::LIQUID_FIRE, EffectId::LIQUID_FIRE_BURN),
        (AbilityId::LIQUID_ICE, EffectId::LIQUID_ICE_DEBUFF),
    ] {
        let (mut sr, [jr, fr]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::PUDGE, 705);
        sr.hero(jr)
            .level(15)
            .skills(&[(AbilityId::LIQUID_FIRE, 4)])
            .talent(TalentSlot(3))
            .item(ItemId::DRAGON_LANCE)
            .at(ARENA_WEST);
        sr.hero(fr)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(705));
        let from = sr.view(jr).pos;
        sr.hero(jr).cast_on(ab, fr).until_cast();
        sr.advance(secs(1.2));
        assert!(sr.view(fr).has_effect(ef));
        assert_eq!(sr.view(jr).pos, from, "{ab:?} reaches 705u without walking");
    }

    // 4. Liquid Fire targets enemy tower and burns it!
    let (mut st, [jt, _ft]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::JAKIRO)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::LIQUID_FIRE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(900)),
        ])
        .build();
    let tower = st
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .expect("Dire tower")
        .clone();
    st.hero(jt)
        .invulnerable(true)
        .at(tower.pos - Vec2::from_ints(300, 0));
    st.advance(ms(100));
    let tower_wire = st
        .view_of(jt)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Tower
                && u.pos.within(tower.pos, Fixed::from_int(32))
        })
        .expect("Jakiro sees Dire tower")
        .id;
    let tower_hp0 = tower.hp;
    let lf_slot = bota_proto::AbilitySlot(
        st.view(jt)
            .abilities
            .iter()
            .position(|a| a.id == AbilityId::LIQUID_FIRE)
            .unwrap() as u8,
    );
    st.hero(jt).order(bota_proto::Order::Cast {
        slot: lf_slot,
        target: Target::Unit(tower_wire),
    });
    st.advance(secs(1.5));
    let tower_after = st.spectator().current().unwrap().unit(tower.id).unwrap();
    assert!(
        tower_after
            .effects
            .iter()
            .any(|e| e.id == EffectId::LIQUID_FIRE_BURN)
    );
    assert!(tower_after.hp < tower_hp0);
}

#[test]
fn double_trouble_fires_two_projectiles_skips_vanguard_block_and_manual_orb_waits_for_attack_cd() {
    // 1. Double Trouble fires 2 projectiles per attack; with Rapier vs Vanguard Pudge, 2nd projectile skips damage block!
    let (mut s, [jak, foe]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::PUDGE, 350);
    s.hero(jak).item(ItemId::RAPIER).root_self(secs(30.0));
    s.hero(foe)
        .level(25)
        .item(ItemId::VANGUARD)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(350));

    let mut primary_dmgs = Vec::new();
    let mut second_dmgs = Vec::new();
    for _ in 0..8 {
        s.hero(foe).set_pools(100, 100);
        let mark = s.checkpoint();
        s.hero(jak).attack(foe);
        s.wait_until(secs(3.0), "two Double Trouble hits land", |s| {
            s.events_for(jak)
                .since(mark)
                .damaged(foe)
                .by_attack()
                .count()
                >= 2
        });
        s.hero(jak).stop();
        let amts = s
            .events_for(jak)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .amounts();
        primary_dmgs.push(amts[0]);
        second_dmgs.push(amts[1]);
        s.advance(secs(1.5));
    }
    let max_second = *second_dmgs.iter().max().unwrap();
    let min_second = *second_dmgs.iter().min().unwrap();
    // Spread is only ~8 dmg on Jakiro; Vanguard blocks 50 dmg so primary has drops of >= 40 while second NEVER drops by 50!
    assert!(
        max_second - min_second < 25,
        "Double Trouble 2nd projectile must never roll Vanguard 50-dmg block: second={second_dmgs:?}, primary={primary_dmgs:?}"
    );
    let min_primary = *primary_dmgs.iter().min().unwrap();
    assert!(
        max_second - min_primary >= 30,
        "Vanguard must block at least one primary attack for comparison: primary={primary_dmgs:?}, second={second_dmgs:?}"
    );

    // 2. Manual Liquid Fire/Ice requires a ready attack (does not fire mid-attack-cooldown).
    for ab in [AbilityId::LIQUID_FIRE, AbilityId::LIQUID_ICE] {
        let (mut sm, [jm, fm]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::PUDGE, 250);
        sm.hero(jm).skills(&[(AbilityId::LIQUID_FIRE, 1)]);
        sm.hero(fm)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(250));
        let m = sm.checkpoint();
        sm.hero(jm).attack(fm);
        sm.wait_until(secs(1.5), "normal attack launches", |s| {
            s.events_for(jm)
                .since(m)
                .all()
                .any(|e| matches!(e.kind, EventKind::AttackLaunched { .. }))
        });
        let mana0 = sm.view(jm).mana;
        sm.hero(jm).cast_on(ab, fm);
        sm.advance(ms(100));
        assert_eq!(
            sm.view(jm).ability(ab).cooldown_left,
            0,
            "orb waits for attack CD"
        );
        assert!(sm.view(jm).mana >= mana0);
    }
}

#[test]
fn macropyre_scepter_pure_bkb_pierce_ice_edge_slow_and_reset_teardown() {
    let (mut s, [jak, foe, edge_foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JAKIRO)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MACROPYRE, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(500)),
            SeatSpec::dire(HeroId::SVEN).at(arena_offset(500, 300)),
        ])
        .build();
    for u in [jak, foe, edge_foe] {
        s.hero(u).root_self(secs(25.0)).disarm_self(secs(25.0));
    }
    s.hero(foe)
        .item("item_black_king_bar")
        .at(arena_east(500))
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(edge_foe)
        .item("item_black_king_bar")
        .at(arena_offset(500, 300))
        .use_item("item_black_king_bar")
        .until_cast();
    let edge_ms0 = s.view(edge_foe).move_speed;
    let mark = s.checkpoint();
    s.hero(jak)
        .cast_on(AbilityId::MACROPYRE, arena_east(500))
        .until_cast();
    s.advance(secs(2.0));
    let hits = s
        .events_for(jak)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MACROPYRE))
        .amounts();
    assert!(
        !hits.is_empty() && hits.iter().all(|&h| h == 90),
        "Scepter Macropyre deals 90 Pure/tick through BKB: {hits:?}"
    );
    assert!(s.view(foe).has_effect(EffectId::MACROPYRE_BURN));
    assert!(s.view(edge_foe).has_effect(EffectId::MACROPYRE_ICE_SLOW));
    assert!(!s.view(edge_foe).has_effect(EffectId::MACROPYRE_BURN));
    assert_eq!(
        s.view(edge_foe).move_speed,
        edge_ms0.mul_ratio(40, 100),
        "Scepter Macropyre ice-edge 60% slow pierces BKB"
    );

    // ResetHero tears down active Macropyre zones so no further Macropyre damage lands.
    s.hero(jak).reset_hero();
    s.advance(secs(0.6));
    let m_after = s.checkpoint();
    s.advance(secs(1.2));
    assert_eq!(
        s.ability_damage_since(jak, m_after, AbilityId::MACROPYRE, foe),
        0
    );
}
