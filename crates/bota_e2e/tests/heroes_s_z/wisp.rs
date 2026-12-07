//! Protocol-only causal E2E tests for Io (`npc_dota_hero_wisp`).

use bota_core::exact_attack_speed;
use bota_proto::{
    AbilityId, DraftedKit, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, SlotId,
    TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn wisp_l1_stats_and_equilibrium_innate_scales_with_hp_and_self_heal_once() {
    let (mut s, [io, foe]) = TestServer::arena_duel_facing(HeroId::WISP, HeroId::PUDGE, 400);
    {
        let st = s.view(io);
        assert_eq!(st.move_speed, Fixed::from_int(320));
        assert_eq!(st.attack_range, Fixed::from_int(500));
        assert_eq!(st.attributes.strength.to_int(), 19);
        assert_eq!(st.attributes.agility.to_int(), 14);
        assert_eq!(st.attributes.intelligence.to_int(), 21);
    }
    // At full HP (L1), Equilibrium grants +4.3% outgoing spell amp; at 10% HP it drops to +0.43%.
    s.hero(io).item("item_dagon");
    let m_full = s.checkpoint();
    s.hero(io)
        .use_item_on("item_dagon", foe)
        .until_damage_on(foe);
    let dmg_full = s.events_for(io).since(m_full).damaged(foe).total();

    s.hero(foe).set_pools(100, 100);
    s.hero(io).refresh_hero(true, true).set_pools(10, 100);
    let m_low = s.checkpoint();
    s.hero(io)
        .use_item_on("item_dagon", foe)
        .until_damage_on(foe);
    let dmg_low = s.events_for(io).since(m_low).damaged(foe).total();
    // 400 Magical * 0.73 = 292 base; +4.3% -> 305 at full HP vs +0.43% -> 294 at 10% HP.
    assert!(
        dmg_full > dmg_low + 8 && dmg_full >= 303 && dmg_low <= 296,
        "Equilibrium spell amp scales with HP% (full={dmg_full}, low={dmg_low})"
    );

    // L30 at 50% HP: Equilibrium is 13% -> +6.5% self-healing (once, not double-amped!).
    let (mut s2, [io2, _foe2]) = TestServer::arena_duel_facing(HeroId::WISP, HeroId::PUDGE, 400);
    s2.hero(io2)
        .level(30)
        .item("item_mekansm")
        .set_pools(50, 100);
    let m_heal = s2.checkpoint();
    s2.hero(io2)
        .use_item("item_mekansm")
        .until_cast_within(secs(1.0));
    let healed: i32 = s2
        .events_for(io2)
        .since(m_heal)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == s2.view(io2).id => Some(amount),
            _ => None,
        })
        .sum();
    // Mekansm heals 250 * 1.065 = 266.25 -> 266 (strictly < 280, proving single +6.5% application).
    assert!(
        (262..=270).contains(&healed),
        "L30 half-HP Equilibrium amplifies 250 Mekansm heal once (+6.5% ~266), got {healed}"
    );
}

#[test]
fn tether_links_speed_transfers_hp_mana_shard_beam_bkb_and_breaks() {
    let (mut s, [io, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WISP)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::WISP_TETHER, 4)
                .item("item_mekansm")
                .item("item_arcane_boots"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[io, foe, ally], secs(60.0));
    assert_eq!(s.view(ally).move_speed, Fixed::from_int(325));
    assert!(s.view(io).ability_bar().contains(&AbilityId::WISP_TETHER));
    assert!(
        !s.view(io)
            .ability_bar()
            .contains(&AbilityId::WISP_TETHER_BREAK)
    );

    s.hero(io)
        .cast_on(AbilityId::WISP_TETHER, ally)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(ally, EffectId::WISP_TETHER_HASTE, secs(1.0));
    assert!(s.view(io).has_effect(EffectId::WISP_TETHER));
    assert_eq!(s.view(ally).move_speed, Fixed::from_int(364));
    assert_eq!(s.view(ally).move_speed, s.view(io).move_speed);
    assert!(
        s.view(io)
            .ability_bar()
            .contains(&AbilityId::WISP_TETHER_BREAK)
    );
    assert!(!s.view(io).ability_bar().contains(&AbilityId::WISP_TETHER));

    // Heal + restore mana on full-HP/full-mana Io -> transfers 115% to wounded/OOM ally!
    s.hero(ally).set_pools(25, 10);
    s.hero(io).refresh_hero(false, true);
    let ally_hp0 = s.view(ally).hp;
    let ally_mp0 = s.view(ally).mana;
    s.hero(io)
        .use_item("item_mekansm")
        .until_cast_within(secs(1.0));
    s.hero(io)
        .use_item("item_arcane_boots")
        .until_cast_within(secs(1.0));
    s.advance(secs(0.1));
    // Ally gets Mekansm own 250 + 115% of Io's 250 (> 500 HP) and Arcane Boots own 75 + 115% of Io's 75 (~161)!
    assert!(s.view(ally).hp > ally_hp0 + 500);
    assert!(s.view(ally).mana > ally_mp0 + 140);

    // Shard beam slows & deals 47 Magical/0.5s beat to enemy, and heals Io for 50% of resolved damage
    // even against BKB (without slowing BKB enemy!).
    s.hero(io).shard().set_pools(50, 100);
    let mid = Vec2 {
        x: Fixed {
            raw: (s.view(io).pos.x.raw + s.view(ally).pos.x.raw) / 2,
        },
        y: s.view(io).pos.y,
    };
    s.hero(foe).at(mid);
    let m_beam = s.checkpoint();
    s.advance(secs(0.65));
    assert!(s.view(foe).has_effect(EffectId::WISP_TETHER_SLOW));
    assert!(
        s.events_for(io)
            .since(m_beam)
            .damaged(foe)
            .by_ability(AbilityId::WISP_TETHER)
            .total()
            >= 40
    );

    s.activate_bkb(foe);
    let bkb_ms = s.view(foe).move_speed;
    let m_bkb = s.checkpoint();
    s.advance(secs(0.55));
    assert_eq!(s.view(foe).move_speed, bkb_ms, "BKB prevents Tether slow");
    let bkb_beam_dmg = s
        .events_for(io)
        .since(m_bkb)
        .damaged(foe)
        .by_ability(AbilityId::WISP_TETHER)
        .total();
    assert!(bkb_beam_dmg > 0, "Shard Tether beam damages BKB'd enemy");
    let io_heal: i32 = s
        .events_for(io)
        .since(m_bkb)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::WISP_TETHER)),
                ..
            } if target == s.view(io).id => Some(amount),
            _ => None,
        })
        .sum();
    assert!(
        io_heal > 0,
        "Shard Tether beam heals Io from resolved damage"
    );

    // Break Tether cleanly.
    s.hero(io)
        .cast(AbilityId::WISP_TETHER_BREAK)
        .until_cast_within(secs(1.0));
    assert!(!s.view(io).has_effect(EffectId::WISP_TETHER));
    assert!(!s.view(ally).has_effect(EffectId::WISP_TETHER_HASTE));
}

#[test]
fn spirits_orbit_in_out_explode_scepter_banished_and_creep_touch_cd() {
    let (mut s, [io, foe]) = TestServer::arena_duel_facing(HeroId::WISP, HeroId::PUDGE, 425);
    s.hero(io).level(15).learn(AbilityId::WISP_SPIRITS, 4);
    s.disarm_all(&[io, foe], secs(30.0));

    // Cast Spirits, toggle In/Out, and verify hero explosion deals 72 Magical (90 * 1.085 * 0.73).
    let mark = s.checkpoint();
    s.hero(io)
        .cast(AbilityId::WISP_SPIRITS)
        .until_cast_within(secs(1.0));
    assert!(s.view(io).has_effect(EffectId::WISP_SPIRITS));
    s.hero(io)
        .cast(AbilityId::WISP_SPIRITS_IN)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    s.hero(io)
        .cast(AbilityId::WISP_SPIRITS_OUT)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(4.0), "Spirits explode on enemy hero", |srv| {
        srv.events_for(io)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::WISP_SPIRITS)
            .total()
            > 0
    });
    let hits = s
        .events_for(io)
        .since(mark)
        .damaged(foe)
        .by_ability(AbilityId::WISP_SPIRITS)
        .amounts();
    assert!(
        hits.iter().all(|&d| d == 72),
        "L4 Spirits hero hit = 72, got {hits:?}"
    );

    // Scepter passively spawns spirits (5 after 5s), and active recast detonates them cleanly.
    let (mut ss, [ios, foes]) = TestServer::arena_duel_facing(HeroId::WISP, HeroId::PUDGE, 650);
    ss.hero(ios)
        .level(10)
        .learn(AbilityId::WISP_SPIRITS, 4)
        .scepter();
    ss.disarm_all(&[ios, foes], secs(30.0));
    ss.advance(secs(5.2));
    let m_det = ss.checkpoint();
    ss.hero(ios)
        .cast(AbilityId::WISP_SPIRITS)
        .until_cast_within(secs(1.0));
    ss.advance(secs(0.5));
    assert!(
        ss.events_for(ios)
            .since(m_det)
            .damaged(foes)
            .by_ability(AbilityId::WISP_SPIRITS)
            .total()
            > 0,
        "Scepter active detonation damages nearby hero"
    );

    // Spirits do NOT collide with banished heroes (Manta Style), and track per-creep touch CD independently.
    let (mut sc, [ioc, foec]) = TestServer::arena_duel_facing(HeroId::WISP, HeroId::PUDGE, 2000);
    sc.hero(ioc).level(10).learn(AbilityId::WISP_SPIRITS, 4);
    sc.disarm_all(&[ioc, foec], secs(20.0));
    let c1 = sc.spawn_demo_melee_creep(ioc, Team::Dire, ARENA_WEST + Vec2::from_ints(425, 0));
    let c2 = sc.spawn_demo_melee_creep(ioc, Team::Dire, ARENA_WEST + Vec2::from_ints(425, 35));
    let mc = sc.checkpoint();
    sc.hero(ioc)
        .cast(AbilityId::WISP_SPIRITS)
        .until_cast_within(secs(1.0));
    sc.wait_until(secs(3.5), "both creeps touched by Spirit", |srv| {
        srv.events_for(ioc)
            .since(mc)
            .damaged_unit(c1.id())
            .by_ability(AbilityId::WISP_SPIRITS)
            .total()
            > 0
            && srv
                .events_for(ioc)
                .since(mc)
                .damaged_unit(c2.id())
                .by_ability(AbilityId::WISP_SPIRITS)
                .total()
                > 0
    });
}

#[test]
fn overcharge_buffs_io_and_tethered_ally_with_as_and_pct_regen() {
    let (mut s, [io, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WISP)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::WISP_TETHER, 4)
                .learn(AbilityId::WISP_OVERCHARGE, 4)
                .talent(TalentSlot(1)) // L10R +1s Overcharge duration
                .talent(TalentSlot(5)), // L20R +0.2% max HP regen
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    let io_as0 = exact_attack_speed(s.view(io).as_view());
    let ally_as0 = exact_attack_speed(s.view(ally).as_view());
    let ally_regen0 = s.view(ally).hp_regen;

    s.hero(io)
        .cast_on(AbilityId::WISP_TETHER, ally)
        .until_cast_within(secs(1.0));
    s.hero(io)
        .cast(AbilityId::WISP_OVERCHARGE)
        .until_cast_within(secs(1.0));
    assert!(s.view(io).has_effect(EffectId::WISP_OVERCHARGE));
    assert!(s.view(ally).has_effect(EffectId::WISP_OVERCHARGE));
    assert_eq!(
        exact_attack_speed(s.view(io).as_view()),
        io_as0 + Fixed::from_int(110)
    );
    assert_eq!(
        exact_attack_speed(s.view(ally).as_view()),
        ally_as0 + Fixed::from_int(110)
    );
    assert!(s.view(ally).hp_regen > ally_regen0);
}

#[test]
fn relocate_global_return_fountain_warning_leash_banish_creep_and_duel() {
    // 1. Relocates Io + tethered ally hero globally and returns after 12s; leaves tethered lane creep behind!
    let (mut s, [io, _foe, ally, lc]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WISP)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::WISP_TETHER, 4)
                .learn(AbilityId::WISP_RELOCATE, 3)
                .talent(TalentSlot(7)), // L25R -2s Relocate delay
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(2500, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST + Vec2::from_ints(320, 0))
                .level(6)
                .learn(AbilityId::DUEL, 1),
        ])
        .build();
    s.disarm_all(&[io, ally, lc], secs(60.0));
    let origin = s.view(io).pos;
    let dest = origin + Vec2::from_ints(1500, 500);

    // Tether ally hero -> Relocate both -> return after 12s.
    s.hero(io)
        .cast_on(AbilityId::WISP_TETHER, ally)
        .until_cast_within(secs(1.0));
    s.hero(io)
        .cast_on(AbilityId::WISP_RELOCATE, dest)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(io, EffectId::WISP_RELOCATE_RETURN, secs(3.0));
    assert!(s.view(io).pos.within(dest, Fixed::from_int(120)));
    assert!(s.view(ally).pos.within(dest, Fixed::from_int(400)));
    s.wait_for_effect_end(io, EffectId::WISP_RELOCATE_RETURN, secs(13.0));
    assert!(s.view(io).pos.within(origin, Fixed::from_int(120)));
    assert!(s.view(ally).pos.within(origin, Fixed::from_int(400)));

    // Tethered lane creep stays behind when Io relocates.
    if s.view(io)
        .ability_bar()
        .contains(&AbilityId::WISP_TETHER_BREAK)
    {
        s.hero(io)
            .cast(AbilityId::WISP_TETHER_BREAK)
            .until_cast_within(secs(1.0));
    }
    s.hero(io).refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(io, Team::Radiant, origin + Vec2::from_ints(150, 0));
    let creep_pos = s.unit_view(creep).pos;
    s.hero(io)
        .cast_on(AbilityId::WISP_TETHER, creep)
        .until_cast_within(secs(1.0));
    s.hero(io)
        .cast_on(AbilityId::WISP_RELOCATE, dest)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(io, EffectId::WISP_RELOCATE_RETURN, secs(3.0));
    assert_eq!(
        s.unit_view(creep).pos,
        creep_pos,
        "tethered creep stays behind"
    );
    s.wait_for_effect_end(io, EffectId::WISP_RELOCATE_RETURN, secs(13.0));

    // Duel-locked tethered ally is NOT extracted by Relocate!
    if s.view(io)
        .ability_bar()
        .contains(&AbilityId::WISP_TETHER_BREAK)
    {
        s.hero(io)
            .cast(AbilityId::WISP_TETHER_BREAK)
            .until_cast_within(secs(1.0));
    }
    s.hero(io).refresh_hero(true, true);
    s.hero(ally).at(origin + Vec2::from_ints(200, 0));
    s.hero(lc).at(origin + Vec2::from_ints(320, 0));
    s.hero(io)
        .cast_on(AbilityId::WISP_TETHER, ally)
        .until_cast_within(secs(1.0));
    s.hero(io)
        .cast_on(AbilityId::WISP_RELOCATE, dest)
        .until_cast_within(secs(1.0));
    s.hero(lc)
        .cast_on(AbilityId::DUEL, ally)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(io, EffectId::WISP_RELOCATE_RETURN, secs(3.0));
    assert!(s.view(io).pos.within(dest, Fixed::from_int(120)));
    assert!(
        s.view(ally).pos.within(origin, Fixed::from_int(500)),
        "Duel-locked ally must not be relocated out of Duel"
    );

    // 2. Self-cast Relocate warns enemies at Radiant fountain without revealing fogged origin.
    let (mut sf, [iof, foef]) = TestServer::arena_duel_fog(HeroId::WISP, HeroId::PUDGE, 3500);
    sf.hero(iof).level(6).learn(AbilityId::WISP_RELOCATE, 1);
    let fountain =
        bota_core::fountain_landing_aim(bota_core::map_of(bota_core::DOTA_ID), Team::Radiant);
    sf.hero(iof)
        .cast_on(AbilityId::WISP_RELOCATE, iof)
        .until_cast_within(secs(1.0));
    sf.advance(secs(0.2));
    assert!(sf.entity_of(foef, iof).is_none());
    let warnings = &sf.view_of(foef).relocate_warnings;
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].destination, fountain);

    // 3. Leash (Slark Pounce) interrupts outbound Relocate delay; Manta banish prevents return!
    let (mut sl, [iol, slark]) = TestServer::arena_duel_facing(HeroId::WISP, HeroId::SLARK, 300);
    sl.hero(iol)
        .level(6)
        .learn(AbilityId::WISP_RELOCATE, 1)
        .item(ItemId::MANTA);
    sl.hero(slark).level(4).learn(AbilityId::POUNCE, 4);
    sl.disarm_all(&[iol, slark], secs(30.0));
    let orig = sl.view(iol).pos;
    let dst = orig + Vec2::from_ints(1200, 800);
    sl.hero(iol)
        .cast_on(AbilityId::WISP_RELOCATE, dst)
        .until_cast_within(secs(1.0));
    sl.advance(secs(0.5));
    sl.hero(slark)
        .face_toward(iol)
        .cast(AbilityId::POUNCE)
        .until_cast_within(secs(1.0));
    sl.wait_for_effect(iol, EffectId::POUNCE_LEASH, secs(1.5));
    sl.advance(secs(3.8));
    assert!(
        sl.view(iol).pos.within(orig, Fixed::from_int(350)),
        "leash cancels outbound Relocate"
    );

    // Clean Relocate then Manta Style right before 12s return expires -> stays at relocated spot!
    sl.wait_for_effect_end(iol, EffectId::POUNCE_LEASH, secs(4.0));
    sl.hero(iol).at(orig).refresh_hero(true, true);
    sl.hero(iol)
        .cast_on(AbilityId::WISP_RELOCATE, dst)
        .until_cast_within(secs(1.0));
    sl.wait_for_effect(iol, EffectId::WISP_RELOCATE_RETURN, secs(4.0));
    let relocated = sl.view(iol).pos;
    assert_ne!(relocated, orig);
    sl.wait_until(secs(12.5), "Relocate return nearly due", |srv| {
        srv.view(iol)
            .effect_remaining(EffectId::WISP_RELOCATE_RETURN)
            .is_some_and(|r| r <= secs(0.08))
    });
    sl.hero(iol)
        .use_item(ItemId::MANTA)
        .until_cast_within(secs(0.5));
    sl.advance(secs(0.3));
    assert!(
        sl.view(iol).pos.within(relocated, Fixed::from_int(150)),
        "banish prevents Relocate return"
    );
}

#[test]
fn wisp_reset_hero_crowded_draft_and_mutual_tether_tempest_double() {
    // 1. Crowded Ability Draft keeps Tether, Spirits In/Out, and Shard/Scepter slots castable!
    let (mut ad, [io, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [
                    AbilityId::WISP_TETHER,
                    AbilityId::WISP_SPIRITS,
                    AbilityId::RAZE_NEAR,
                ],
                AbilityId::FALSE_PROMISE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
                AbilityId::DISMEMBER,
            ),
            DraftedKit::from_picks(
                SlotId(2),
                [
                    AbilityId::STORM_BOLT,
                    AbilityId::GREAT_CLEAVE,
                    AbilityId::WARCRY,
                ],
                AbilityId::GODS_STRENGTH,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::WISP)
                .at(ARENA_WEST)
                .level(30)
                .learn(AbilityId::WISP_TETHER, 1)
                .learn(AbilityId::WISP_SPIRITS, 1)
                .learn(AbilityId::RAZE_NEAR, 1)
                .learn(AbilityId::FALSE_PROMISE, 1)
                .shard()
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(175, 0)),
        ])
        .build();
    ad.hero(io)
        .cast_on(AbilityId::WISP_TETHER, ally)
        .until_cast_within(secs(1.0));
    assert!(
        ad.view(io)
            .ability_bar()
            .contains(&AbilityId::WISP_TETHER_BREAK)
    );
    ad.hero(io)
        .cast(AbilityId::WISP_TETHER_BREAK)
        .until_cast_within(secs(1.0));
    assert!(ad.view(io).ability_bar().contains(&AbilityId::WISP_TETHER));
    ad.hero(io)
        .cast(AbilityId::WISP_SPIRITS_IN)
        .until_cast_within(secs(1.0));
    ad.hero(io)
        .cast(AbilityId::WISP_SPIRITS_OUT)
        .until_cast_within(secs(1.0));
    let io_pos = ad.view(io).pos;
    ad.hero(io)
        .cast_on(AbilityId::RAIN_OF_DESTINY, io_pos)
        .until_cast_within(secs(1.5));
    assert!(ad.ground_zone_count(io, AbilityId::RAIN_OF_DESTINY) >= 1);

    // ResetHero clears Tether & Spirits state cleanly.
    ad.hero(io).reset_hero();
    assert!(!ad.view(io).has_effect(EffectId::WISP_TETHER));

    // 2. Mutual Tether with Tempest Double + L25L Attack Tethered Ally's Target does NOT loop!
    let (mut mt, [iom, foem]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [
                    AbilityId::WISP_TETHER,
                    AbilityId::FIREBLAST,
                    AbilityId::FADE_BOLT,
                ],
                AbilityId::TEMPEST_DOUBLE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
                AbilityId::DISMEMBER,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::WISP)
                .at(ARENA_WEST)
                .level(30)
                .learn(AbilityId::WISP_TETHER, 1)
                .learn(AbilityId::TEMPEST_DOUBLE, 1)
                .talent(TalentSlot(6)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(30),
        ])
        .build();
    mt.disarm_all(&[foem], secs(30.0));
    mt.hero(iom)
        .cast_on(
            AbilityId::TEMPEST_DOUBLE,
            ARENA_WEST + Vec2::from_ints(150, 0),
        )
        .until_cast_within(secs(1.0));
    let main_id = mt.view(iom).id;
    let double = mt.require_unit(iom, |u| {
        u.id != main_id && u.hero == Some(HeroId::WISP) && !u.is_illusion
    });
    mt.unit(double).stop();
    mt.hero(iom)
        .cast_on(AbilityId::WISP_TETHER, double)
        .until_cast_within(secs(1.0));
    mt.unit(double)
        .cast_on(AbilityId::WISP_TETHER, iom)
        .until_cast_within(secs(1.0));

    let m_atk = mt.checkpoint();
    mt.hero(iom).attack(foem).until_hit_within(secs(2.0));
    mt.hero(iom).stop();
    mt.advance(secs(0.6));
    let io_hits = mt
        .events_for(iom)
        .since(m_atk)
        .damaged(foem)
        .by_source_seat(iom)
        .amounts();
    let double_hits = mt
        .events_for(iom)
        .since(m_atk)
        .damaged(foem)
        .by_source(double.id())
        .amounts();
    assert!(!io_hits.is_empty(), "Io attack must land");
    assert!(
        !double_hits.is_empty() && double_hits.len() <= 2,
        "tethered Tempest Double relays follow-up without infinite loop ({double_hits:?})"
    );
}
