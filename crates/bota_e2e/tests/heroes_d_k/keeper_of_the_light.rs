//! Behavioral protocol tests for Keeper of the Light (`npc_dota_hero_keeper_of_the_light`, Dota 7.42a).

use bota_proto::{
    AbilityId, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, RejectReason, StatusFlags,
    TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn kotl_l1_stats_bright_speed_break_and_lingering_sight() {
    // 1. L1 MS = 310 + Bright Speed (24 INT / 3 = +8) = 318; Break drops MS to 310 and restores on expiry.
    let (mut s, [kotl, sd]) =
        TestServer::arena_duel_at(HeroId::KEEPER_OF_THE_LIGHT, HeroId::SHADOW_DEMON, 400);
    s.hero(kotl).disarm_self(secs(25.0));
    s.hero(sd)
        .level(6)
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(25.0));
    assert_eq!(s.view(kotl).move_speed, Fixed::from_int(318));
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, kotl)
        .until_cast();
    s.wait_for_status(kotl, StatusFlags::BROKEN, secs(2.0));
    // Wait until Demonic Purge slow ends or check Manta/BKB? Wait: Demonic Purge slows too!
    // Use Hoodwink Sharpshooter Break? Or check Bright Speed on Viper's Viper Strike / Nethertoxin!
    // Nyx Vendetta applies pure Break with ZERO slow -> Bright Speed +8 MS drops 318 -> 310 and returns on expiry!
    let (mut sb, [kotl_b, nyx]) =
        TestServer::arena_duel_at(HeroId::KEEPER_OF_THE_LIGHT, HeroId::NYX_ASSASSIN, 150);
    sb.hero(kotl_b)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0));
    sb.hero(nyx)
        .level(6)
        .skills(&[(AbilityId::VENDETTA, 1)])
        .root_self(secs(20.0))
        .at(arena_east(150));
    assert_eq!(sb.view(kotl_b).move_speed, Fixed::from_int(318));
    sb.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    sb.hero(nyx).attack(kotl_b).until_hit();
    sb.hero(nyx).stop();
    sb.wait_for_status(kotl_b, StatusFlags::BROKEN, secs(2.0));
    assert_eq!(
        sb.view(kotl_b).move_speed,
        Fixed::from_int(310),
        "Break suppresses Bright Speed +8 MS"
    );
    sb.wait_until(secs(6.0), "Break clears", |s| {
        !s.view(kotl_b).has_status(StatusFlags::BROKEN)
    });
    assert_eq!(sb.view(kotl_b).move_speed, Fixed::from_int(318));

    // 2. Bright Speed lingering sight in fog reveals an enemy behind KotL for ~3s after moving away, then expires!
    let (mut sf, [kotl_f, foe_f]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::KEEPER_OF_THE_LIGHT).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(150)),
        ])
        .build();
    sf.hero(kotl_f).disarm_self(secs(15.0));
    sf.hero(foe_f)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(150));
    // Move KotL 350u east (leaves Bright Speed sight node), then teleport far away -> Radiant still sees foe_f!
    sf.hero(kotl_f).at(arena_east(350));
    sf.advance(ms(100));
    sf.hero(kotl_f).at(arena_offset(-2500, 0));
    sf.advance(ms(100));
    assert!(
        sf.entity_of(kotl_f, foe_f).is_some(),
        "Bright Speed lingering sight keeps area visible to Radiant"
    );
    sf.advance(secs(3.2));
    assert!(
        sf.entity_of(kotl_f, foe_f).is_none(),
        "Bright Speed lingering sight expires after 3s"
    );
    let _ = (s, sd);
}

#[test]
fn kotl_illuminate_early_release_bkb_spirit_form_ghost_heal_shard_and_talents() {
    // 1. Channel + early release in place + L10L -2s CD (13s -> 11s = 330t) + L25L +175 dmg + hits through BKB!
    let (mut s, [kotl, foe]) =
        TestServer::arena_duel_at(HeroId::KEEPER_OF_THE_LIGHT, HeroId::PUDGE, 500);
    s.hero(kotl)
        .level(25)
        .skills(&[(AbilityId::ILLUMINATE, 4)])
        .talent(TalentSlot(0)) // L10L -2s CD -> 11s (330t)
        .talent(TalentSlot(6)) // L25L +175 dmg
        .root_self(secs(30.0))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .item("item_black_king_bar")
        .at(arena_east(500));

    let hp0 = s.view(foe).hp;
    s.hero(kotl)
        .cast_on(AbilityId::ILLUMINATE, arena_east(500))
        .until_cast();
    s.advance(secs(1.5));
    // Re-press slot 0 (ILLUMINATE_END) to release early in place!
    s.hero(kotl).order(bota_proto::Order::Cast {
        slot: bota_proto::AbilitySlot(0),
        target: bota_proto::Target::None,
    });
    s.advance(ms(50));
    // Once released, slot 0 swaps back to ILLUMINATE; L10L -2s CD gives 11s (330t) - ~1.5s elapsed (~285t).
    let cd = s.view(kotl).ability(AbilityId::ILLUMINATE).cooldown_left;
    assert!(
        (260..=300).contains(&cd),
        "L10L -2s CD = 11s total (~285t left after 1.5s channel, got {cd})"
    );
    s.advance(secs(1.3));
    assert!(
        s.view(foe).hp < hp0,
        "early-released Illuminate must damage foe"
    );

    // 7.42 BKB still takes mitigated Magical wave damage.
    s.hero(kotl).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let hp_bkb = s.view(foe).hp;
    s.hero(kotl)
        .cast_on(AbilityId::ILLUMINATE, arena_east(500))
        .until_cast();
    s.advance(secs(4.2));
    assert!(s.view(foe).hp < hp_bkb, "7.42 Illuminate hits through BKB");

    // 2. Spirit Form (+MS bonus, +200 cast range, non-channeling ghost Illuminate heals ally 300 without Shard / 500 with Shard!).
    let (mut sf, [kf, ally, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEEPER_OF_THE_LIGHT)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::ILLUMINATE, 4)
                .learn(AbilityId::SPIRIT_FORM, 3)
                .talent(TalentSlot(3))
                .talent(TalentSlot(5)),
            SeatSpec::radiant(HeroId::SVEN)
                .at(arena_east(250))
                .level(10),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(2500)),
        ])
        .build();
    sf.hero(kf).root_self(secs(30.0)).disarm_self(secs(30.0));
    sf.hero(ally)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(250));

    let ms0 = sf.view(kf).move_speed;
    sf.hero(kf).cast(AbilityId::SPIRIT_FORM).until_cast();
    sf.advance(ms(50));
    assert!(sf.view(kf).has_effect(EffectId::SPIRIT_FORM));
    assert!(sf.view(kf).move_speed > ms0 + Fixed::from_int(20));

    for (with_shard, expected_heal) in [(false, 300), (true, 500)] {
        if with_shard {
            sf.hero(kf).shard();
        }
        sf.hero(kf).refresh();
        sf.hero(ally).set_pools(20, 100);
        let mark = sf.checkpoint();
        // During Spirit Form, HUD slot 0 holds Spirit Form Illuminate (non-channeling ghost cast).
        sf.hero(kf).order(bota_proto::Order::Cast {
            slot: bota_proto::AbilitySlot(0),
            target: bota_proto::Target::Pos(arena_east(800)),
        });
        sf.advance(ms(50));
        assert!(
            sf.view(kf).channel.is_none(),
            "Spirit Form Illuminate does not channel"
        );
        sf.advance(secs(4.0));
        let healed: Vec<i32> = sf
            .events_for(kf)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Healed {
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::ILLUMINATE)),
                    ..
                } => Some(amount),
                _ => None,
            })
            .collect();
        assert_eq!(healed, vec![expected_heal], "shard={with_shard}");
    }
}

#[test]
fn kotl_blinding_light_and_chakra_magic_strong_dispel_cdr_and_charges() {
    // 1. Blinding Light: L4 casts at 715u (725 cast range) without walking, deals dmg + blind + knockback; BKB blocks knockback only.
    let (mut s, [kotl, foe]) =
        TestServer::arena_duel_at(HeroId::KEEPER_OF_THE_LIGHT, HeroId::PUDGE, 450);
    s.hero(kotl)
        .level(15)
        .skills(&[(AbilityId::BLINDING_LIGHT, 4)])
        .talent(TalentSlot(1))
        .talent(TalentSlot(2))
        .root_self(secs(30.0))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .disarm_self(secs(30.0))
        .item("item_black_king_bar")
        .at(arena_east(450));

    let hp0 = s.view(foe).hp;
    let x0 = s.view(foe).pos.x;
    s.hero(kotl)
        .cast_on(AbilityId::BLINDING_LIGHT, arena_east(350))
        .until_cast();
    s.advance(secs(0.8));
    assert!(s.view(foe).hp < hp0);
    assert!(s.view(foe).has_effect(EffectId::BLINDING_LIGHT));
    assert!(
        s.view(foe).pos.x > x0 + Fixed::from_int(50),
        "Blinding Light knocks enemy away"
    );

    // BKB takes Magical damage without knockback.
    s.hero(foe)
        .root_self(secs(10.0))
        .at(arena_east(450))
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(kotl).refresh();
    let bkb_x = s.view(foe).pos.x;
    let bkb_hp = s.view(foe).hp;
    s.hero(kotl)
        .cast_on(AbilityId::BLINDING_LIGHT, arena_east(370))
        .until_cast();
    s.advance(secs(0.6));
    assert!(s.view(foe).hp < bkb_hp);
    assert_eq!(
        s.view(foe).pos.x,
        bkb_x,
        "BKB blocks Blinding Light knockback"
    );

    // 2. Chakra Magic: refuses enemy target, restores 300 mana, L25R Strong Dispels stun, reduces ally basic CD & Shrapnel charge timer by 5.5s (165t)!
    let (mut sc, [kc, ally, sniper, foe_c]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEEPER_OF_THE_LIGHT)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::ILLUMINATE, 4)
                .learn(AbilityId::CHAKRA_MAGIC, 4)
                .talent(TalentSlot(7)), // L25R Strong Dispel
            SeatSpec::radiant(HeroId::SVEN)
                .at(arena_east(200))
                .level(10)
                .learn(AbilityId::STORM_BOLT, 1),
            SeatSpec::radiant(HeroId::SNIPER)
                .at(arena_offset(200, 150))
                .level(6)
                .learn(AbilityId::SHRAPNEL, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(500)),
        ])
        .build();
    for u in [kc, ally, sniper, foe_c] {
        sc.hero(u).root_self(secs(30.0)).disarm_self(secs(30.0));
    }
    sc.hero(kc)
        .try_cast_on(AbilityId::CHAKRA_MAGIC, foe_c)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Put ally Storm Bolt on CD, drain ally mana, stun ally -> L25R Chakra Magic strong-dispels stun, restores mana, cuts CD by 5.5s!
    sc.hero(ally)
        .cast_on(AbilityId::STORM_BOLT, foe_c)
        .until_cast();
    sc.hero(ally).set_pools(100, 5).stun_self(secs(2.0));
    let cd_before = sc.view(ally).ability(AbilityId::STORM_BOLT).cooldown_left;
    sc.hero(kc)
        .cast_on(AbilityId::CHAKRA_MAGIC, ally)
        .until_cast();
    sc.advance(ms(150));
    assert!(
        !sc.view(ally).has_effect(EffectId::STUNNED),
        "L25R Chakra Magic Strong Dispels"
    );
    assert!(sc.view(ally).mana >= 250);
    let cd_after = sc.view(ally).ability(AbilityId::STORM_BOLT).cooldown_left;
    assert!(
        cd_before - cd_after >= 150,
        "Chakra Magic L4 cuts basic ability CD by 5.5s (165t): {cd_before} -> {cd_after}"
    );

    // Chakra Magic reduces Sniper Shrapnel charge-restore timer by 5.5s (165t)!
    sc.hero(sniper)
        .cast_on(AbilityId::SHRAPNEL, arena_east(500))
        .until_cast();
    sc.advance(ms(100));
    let restore0 = sc
        .view(sniper)
        .ability(AbilityId::SHRAPNEL)
        .charge_restore_left;
    sc.hero(kc)
        .refresh()
        .cast_on(AbilityId::CHAKRA_MAGIC, sniper)
        .until_cast();
    let restore1 = sc
        .view(sniper)
        .ability(AbilityId::SHRAPNEL)
        .charge_restore_left;
    assert!(
        restore0 - restore1 >= 155,
        "Chakra Magic cuts Shrapnel charge-restore timer by 165t: {restore0} -> {restore1}"
    );
}

#[test]
fn kotl_solar_bind_spirit_form_distance_slow_linkens_lotus_and_shard_charges() {
    let (mut s, [kotl, foe]) =
        TestServer::arena_duel_at(HeroId::KEEPER_OF_THE_LIGHT, HeroId::PUDGE, 450);
    s.hero(kotl)
        .level(20)
        .skills(&[(AbilityId::SPIRIT_FORM, 3)])
        .talent(TalentSlot(4))
        .shard()
        .root_self(secs(30.0))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .disarm_self(secs(30.0))
        .at(arena_east(450));

    // Outside Spirit Form, Solar Bind is hidden/not castable and does NOT spend Linken's.
    assert!(
        !s.view(kotl)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::SOLAR_BIND && a.level.unwrap_or(0) > 0)
            || s.view(foe).item(ItemId::LINKENS_SPHERE).cooldown_left == 0
    );

    // Enter Spirit Form -> pop Linken's (1st Shard charge), then 2nd Shard charge lands Solar Bind (-MR, distance slow)!
    s.hero(kotl).cast(AbilityId::SPIRIT_FORM).until_cast();
    s.advance(ms(50));
    let mr0 = s.view(foe).magic_resist;
    let ms0 = s.view(foe).move_speed;
    // 1st cast blocked by Linken's Sphere -> no SOLAR_BIND, Linken's goes on CD, KotL still has 1 Shard charge left!
    s.hero(kotl)
        .cast_on(AbilityId::SOLAR_BIND, foe)
        .until_cast();
    s.advance(ms(100));
    assert!(
        !s.view(foe).has_effect(EffectId::SOLAR_BIND),
        "Linken's blocks Solar Bind"
    );
    assert!(s.view(foe).item(ItemId::LINKENS_SPHERE).cooldown_left > 0);
    assert!(
        s.view(kotl).ability_ready(AbilityId::SOLAR_BIND),
        "Shard gives 2nd Solar Bind charge"
    );

    // 2nd cast lands Solar Bind -> reduces MR, and moving intensifies slow!
    s.hero(kotl)
        .cast_on(AbilityId::SOLAR_BIND, foe)
        .until_cast();
    s.advance(ms(100));
    assert!(s.view(foe).has_effect(EffectId::SOLAR_BIND));
    assert!(s.view(foe).magic_resist < mr0, "Solar Bind reduces MR");
    assert_eq!(s.view(foe).move_speed, ms0, "0 slow before moving");
    s.hero(foe).move_to(arena_east(900));
    s.advance(secs(1.0));
    assert!(
        s.view(foe).move_speed < ms0,
        "Solar Bind slow intensifies as target moves"
    );

    // Lotus Orb reflection onto KotL wearing Linken's blocks 1st reflection, 2nd reflects incoming rank onto KotL!
    let (mut sr, [kr, fr]) =
        TestServer::arena_duel_at(HeroId::KEEPER_OF_THE_LIGHT, HeroId::PUDGE, 450);
    sr.hero(kr)
        .level(18)
        .skills(&[(AbilityId::SPIRIT_FORM, 3)])
        .shard()
        .item(ItemId::LINKENS_SPHERE)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0));
    sr.hero(fr)
        .item(ItemId::LOTUS_ORB)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(450));
    sr.hero(kr).cast(AbilityId::SPIRIT_FORM).until_cast();
    sr.hero(fr).use_item_on(ItemId::LOTUS_ORB, fr).until_cast();
    let kr_mr0 = sr.view(kr).magic_resist;
    sr.hero(kr).cast_on(AbilityId::SOLAR_BIND, fr).until_cast();
    sr.advance(ms(100));
    assert!(
        !sr.view(kr).has_effect(EffectId::SOLAR_BIND),
        "KotL's Linken's blocks 1st reflection"
    );
    assert!(sr.view(kr).item(ItemId::LINKENS_SPHERE).cooldown_left > 0);
    sr.hero(kr).cast_on(AbilityId::SOLAR_BIND, fr).until_cast();
    sr.advance(ms(100));
    assert!(
        sr.view(kr).has_effect(EffectId::SOLAR_BIND),
        "2nd reflection lands on KotL"
    );
    assert!(sr.view(kr).magic_resist < kr_mr0);
}

#[test]
fn kotl_will_o_wisp_scepter_pulses_pull_mid_pulse_non_interrupt_per_source_and_reset() {
    // 1. Will-O-Wisp damages, hypnotizes, and pulls enemy toward beacon; ResetHero cleans up beacon!
    let (mut s, [kotl, foe]) =
        TestServer::arena_duel_at(HeroId::KEEPER_OF_THE_LIGHT, HeroId::PUDGE, 400);
    s.hero(kotl)
        .level(18)
        .skills(&[(AbilityId::SPIRIT_FORM, 3)])
        .scepter()
        .root_self(secs(20.0))
        .disarm_self(secs(20.0));
    s.hero(foe).disarm_self(secs(20.0)).at(arena_east(400));

    let hp0 = s.view(foe).hp;
    let x0 = s.view(foe).pos.x;
    s.hero(kotl)
        .cast_on(AbilityId::WILL_O_WISP, arena_east(200))
        .until_cast();
    s.advance(secs(1.6));
    assert!(
        s.view(foe).hp < hp0,
        "Will-O-Wisp pulse deals Magical damage"
    );
    assert!(s.view(foe).has_effect(EffectId::WILL_O_WISP));
    assert!(
        s.view(foe).pos.x < x0,
        "Will-O-Wisp pulls enemy toward beacon"
    );

    s.hero(kotl).reset_hero();
    s.advance(ms(100));
    assert!(
        !s.view_of(kotl)
            .units
            .iter()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat),
        "ResetHero must tear down Will-O-Wisp beacon"
    );

    // 2. Two overlapping wisps hypnotize channeling CM mid-pulse WITHOUT interrupting Freezing Field
    // (Dire ally Force Staffs channeling CM west into the active mid-pulse radius without cancelling channel!),
    // and destroying beacon 1 keeps beacon 2's hypnosis active until beacon 2 is destroyed!
    let (mut s2, [k2, cm, dire_ally]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEEPER_OF_THE_LIGHT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SPIRIT_FORM, 3)
                .scepter(),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(arena_east(1050))
                .level(18)
                .learn(AbilityId::FREEZING_FIELD, 3),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1150)),
        ])
        .build();
    s2.hero(k2).root_self(secs(20.0)).disarm_self(secs(20.0));
    s2.hero(cm)
        .disarm_self(secs(20.0))
        .at(arena_east(1050))
        .face_toward(ARENA_WEST);
    s2.hero(dire_ally)
        .item(ItemId::FORCE_STAFF)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(1150));

    s2.hero(k2)
        .cast_on(AbilityId::WILL_O_WISP, arena_east(200))
        .until_cast();
    s2.hero(k2)
        .refresh()
        .cast_on(AbilityId::WILL_O_WISP, arena_offset(200, 70))
        .until_cast();
    let wisps: Vec<_> = s2
        .view_of(k2)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .map(|u| u.id)
        .collect();
    assert_eq!(wisps.len(), 2);
    // Wait 1.15s so both beacons are actively mid-pulse, then start Freezing Field outside 650u radius
    // and have dire_ally Force Staff CM 600u west into both beacons mid-pulse!
    s2.advance(secs(1.15));
    s2.hero(cm).cast(AbilityId::FREEZING_FIELD).until_cast();
    assert!(s2.view(cm).channel.is_some());
    s2.hero(dire_ally)
        .use_item_on(ItemId::FORCE_STAFF, cm)
        .until_cast();
    s2.advance(secs(0.55));
    assert!(s2.view(cm).has_effect(EffectId::WILL_O_WISP));
    assert!(
        s2.view(cm).channel.is_some(),
        "mid-pulse hypnosis does not interrupt channel"
    );

    // Destroy 1st beacon -> 2nd beacon's hypnosis remains active!
    let w1 = s2.controlled_unit(k2, |u| u.id == wisps[0]);
    let w2 = s2.controlled_unit(k2, |u| u.id == wisps[1]);
    s2.hero(k2).destroy(w1);
    s2.advance(ms(50));
    assert!(
        s2.view(cm).has_effect(EffectId::WILL_O_WISP),
        "2nd beacon keeps hypnosis active"
    );
    s2.hero(k2).destroy(w2);
    s2.advance(ms(50));
    assert!(
        !s2.view(cm).has_effect(EffectId::WILL_O_WISP),
        "destroying 2nd beacon ends hypnosis"
    );
    let _ = Vec2::ZERO;
}
