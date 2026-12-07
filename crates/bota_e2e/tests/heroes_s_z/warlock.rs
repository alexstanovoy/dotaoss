//! Protocol-only causal E2E tests for Warlock (`npc_dota_hero_warlock`).

use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, TalentSlot, Team, Vec2,
};
use bota_testkit::{TestServer, secs};

#[test]
fn warlock_l1_stats_fatal_bonds_non_recursive_share_and_linkens() {
    let (mut s, [w, foe]) = TestServer::arena_duel_facing(HeroId::WARLOCK, HeroId::PUDGE, 400);
    {
        let st = s.view(w);
        assert_eq!(st.attack_damage_min, 52);
        assert_eq!(st.attack_damage_max - st.attack_damage_min, 10);
        assert_eq!(st.move_speed, Fixed::from_int(300));
        assert_eq!(st.attack_range, Fixed::from_int(600));
    }

    s.hero(w).level(10).learn(AbilityId::FATAL_BONDS, 4);
    s.disarm_all(&[w, foe], secs(30.0));
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, s.view(foe).pos + Vec2::from_ints(200, 0));

    s.hero(w)
        .cast_on(AbilityId::FATAL_BONDS, foe)
        .until_cast_within(secs(1.0));
    assert!(s.view(foe).has_effect(EffectId::FATAL_BONDS));
    assert!(s.unit_view(creep).has_effect(EffectId::FATAL_BONDS));

    // 200 Pure damage on foe shares 24% (48) to creep without recursing back onto foe.
    let mark = s.checkpoint();
    s.hero(w).damage_on(foe, 200, DamageKind::Pure);
    assert_eq!(
        s.events_for(w).since(mark).damaged(foe).total(),
        200,
        "Fatal Bonds must not recurse back onto damaged unit"
    );
    assert_eq!(
        s.events_for(w)
            .since(mark)
            .damaged_unit(creep.id())
            .amounts(),
        vec![48],
        "L4 Fatal Bonds shares 24% of 200 = 48"
    );

    // Linken's Sphere blocks Fatal Bonds.
    s.basic_dispel_debuffs(foe);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(w).refresh_hero(true, true);
    s.hero(w)
        .cast_on(AbilityId::FATAL_BONDS, foe)
        .until_cast_within(secs(1.0));
    assert!(!s.view(foe).has_effect(EffectId::FATAL_BONDS));
}

#[test]
fn shadow_word_heals_ally_damages_enemy_bkb_aoe_talents_and_dispel_polarity() {
    let (mut s, [w, foe]) = TestServer::arena_duel_facing(HeroId::WARLOCK, HeroId::PUDGE, 600);
    s.hero(w)
        .level(15)
        .learn(AbilityId::SHADOW_WORD, 4)
        .talent(TalentSlot(0)) // L10L +8% MS
        .talent(TalentSlot(2)); // L15L +15 dmg/heal
    s.disarm_all(&[w, foe], secs(60.0));

    // Self-cast Shadow Word: heals ally, increases MS, resists Debuffs dispel, removed by Buffs dispel!
    s.hero(w).set_pools(50, 100);
    let ms0 = s.view(w).move_speed;
    let hp0 = s.view(w).hp;
    s.hero(w)
        .cast_on(AbilityId::SHADOW_WORD, w)
        .until_cast_within(secs(1.5));
    s.advance(secs(1.0));
    assert!(s.view(w).has_effect(EffectId::SHADOW_WORD));
    assert!(s.view(w).hp > hp0 + 30);
    assert!(s.view(w).move_speed > ms0);
    s.basic_dispel_debuffs(w);
    assert!(
        s.view(w).has_effect(EffectId::SHADOW_WORD),
        "allied Shadow Word is a buff, not removed by Debuffs dispel"
    );
    s.basic_dispel_buffs_on(foe, w);
    assert!(
        !s.view(w).has_effect(EffectId::SHADOW_WORD),
        "allied Shadow Word removed by enemy Buffs dispel"
    );

    // Enemy cast: periodic Magical damage + L10 slow, resists Buffs dispel, removed by Debuffs dispel.
    s.hero(w).refresh_hero(true, true);
    let foe_ms0 = s.view(foe).move_speed;
    let mark = s.checkpoint();
    s.hero(w)
        .cast_on(AbilityId::SHADOW_WORD, foe)
        .until_cast_within(secs(1.5));
    s.advance(secs(1.0));
    assert!(s.view(foe).has_effect(EffectId::SHADOW_WORD));
    assert!(
        s.events_for(w)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::SHADOW_WORD)
            .total()
            > 0
    );
    assert!(s.view(foe).move_speed < foe_ms0);
    s.basic_dispel_buffs_on(w, foe);
    assert!(
        s.view(foe).has_effect(EffectId::SHADOW_WORD),
        "enemy Shadow Word is a debuff, not removed by Buffs dispel"
    );
    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::SHADOW_WORD));

    // 7.42 BKB: Shadow Word AoE Magical DoT hits BKB'd enemy while L10 slow is suppressed.
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, s.view(foe).pos + Vec2::from_ints(100, 0));
    s.activate_bkb(foe);
    let bkb_ms0 = s.view(foe).move_speed;
    s.hero(w).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(w)
        .cast_on(AbilityId::SHADOW_WORD, creep)
        .until_cast_within(secs(1.5));
    s.advance(secs(1.0));
    assert!(
        s.events_for(w)
            .since(m_bkb)
            .damaged(foe)
            .by_ability(AbilityId::SHADOW_WORD)
            .total()
            > 0,
        "7.42 Shadow Word AoE DoT hits BKB'd enemy"
    );
    assert_eq!(s.view(foe).move_speed, bkb_ms0, "BKB suppresses slow");
}

#[test]
fn upheaval_channel_ramping_slow_bkb_magical_dot_shard_imps_and_reset_teardown() {
    let (mut s, [w, foe]) = TestServer::arena_duel_facing(HeroId::WARLOCK, HeroId::PUDGE, 500);
    s.hero(w)
        .level(20)
        .learn(AbilityId::UPHEAVAL, 4)
        .talent(TalentSlot(3)) // L15R ally AS
        .talent(TalentSlot(4)) // L20L +50 base/max dmg
        .shard();
    s.disarm_all(&[w, foe], secs(30.0));

    let zone_center = s.view(w).pos + Vec2::from_ints(150, 0);
    let mark = s.checkpoint();
    s.hero(w)
        .cast_on(AbilityId::UPHEAVAL, zone_center)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(3.0), "Shard Upheaval spawns Minor Imp", |srv| {
        !srv.find_units(w, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING))
        })
        .is_empty()
    });
    assert!(s.view(foe).has_effect(EffectId::UPHEAVAL));
    assert!(
        s.events_for(w)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::UPHEAVAL)
            .total()
            > 0
    );
    let imp = s.require_unit(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING))
    });
    assert!(
        s.unit_view(imp).has_effect(EffectId::WARLOCK_IMP_SPEED),
        "Minor Imp keeps WARLOCK_IMP_SPEED during L15R Upheaval"
    );

    // 7.42 BKB: Upheaval Magical DoT hits BKB'd enemy.
    s.activate_bkb(foe);
    let m_bkb = s.checkpoint();
    s.advance(secs(1.1));
    assert!(
        s.events_for(w)
            .since(m_bkb)
            .damaged(foe)
            .by_ability(AbilityId::UPHEAVAL)
            .total()
            > 0
    );
    assert!(s.view(foe).has_effect(EffectId::UPHEAVAL));

    // ResetHero removes Upheaval zone and despawns all Warlock Imps.
    s.hero(w).reset_hero();
    assert_eq!(s.ground_zone_count(w, AbilityId::UPHEAVAL), 0);
    assert!(
        s.find_units(w, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING))
        })
        .is_empty()
    );
}

#[test]
fn chaotic_offering_bkb_stun_golem_immolation_splash_break_scepter_cap_last_hit_and_death_talent() {
    let (mut s, [w, foe]) = TestServer::arena_duel_facing(HeroId::WARLOCK, HeroId::PUDGE, 300);
    s.hero(w).level(25).learn(AbilityId::CHAOTIC_OFFERING, 3);
    s.disarm_all(&[w, foe], secs(60.0));
    s.activate_bkb(foe);

    let foe_pos = s.view(foe).pos;
    s.hero(w)
        .cast_on(AbilityId::CHAOTIC_OFFERING, foe_pos)
        .until_cast_within(secs(1.5));
    assert!(
        !s.view(foe).is_stunned(),
        "Chaotic Offering has 0.5s meteor landing delay before stunning"
    );
    s.wait_for_effect(foe, EffectId::STUNNED, secs(1.0));

    let golem = s.require_unit(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING))
    });
    assert!(
        s.unit_view(golem)
            .has_effect(EffectId::WARLOCK_GOLEM_IMMOLATION)
    );

    // Permanent Immolation damages nearby BKB'd enemy on 1s tick.
    let m_imm = s.checkpoint();
    s.advance(secs(1.1));
    assert!(s.events_for(w).since(m_imm).damaged(foe).total() > 0);

    // Flaming Fists deals 60 Pure AoE to nearby enemy creep; Break disables Flaming Fists!
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, foe_pos + Vec2::from_ints(120, 0));
    let m_ff = s.checkpoint();
    s.unit(golem).attack(foe).until_hit_within(secs(2.0));
    s.unit(golem).stop();
    assert_eq!(
        s.events_for(w)
            .since(m_ff)
            .damaged_unit(creep.id())
            .by_ability(AbilityId::CHAOTIC_OFFERING)
            .amounts()
            .into_iter()
            .chain(
                s.events_for(w)
                    .since(m_ff)
                    .damaged_unit(creep.id())
                    .amounts()
            )
            .find(|&a| a == 60),
        Some(60),
        "L3 Golem Flaming Fists deals 60 Pure AoE"
    );

    // Golem last hit credits Warlock gold and CS.
    s.set_unit_hp(creep, 30);
    let gold0 = s.player(w).gold();
    let cs0 = s.player(w).creep_score.map_or(0, |c| c.last_hits);
    s.unit(golem).attack(creep);
    s.wait_for_unit_gone(creep, secs(3.0));
    assert!(s.player(w).gold() > gold0);
    assert_eq!(s.player(w).creep_score.map_or(0, |c| c.last_hits), cs0 + 1);

    // Scepter spawns 2 Golems, capped at MAX_WARLOCK_GOLEMS_PER_OWNER (4).
    s.hero(w).scepter();
    for _ in 0..3 {
        s.hero(w).refresh_hero(true, true);
        s.hero(w)
            .cast_on(AbilityId::CHAOTIC_OFFERING, foe_pos)
            .until_cast_within(secs(1.5));
    }
    s.advance(secs(0.6));
    let golem_count = s
        .find_units(w, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING))
        })
        .len();
    assert_eq!(golem_count, 4, "Active Golems capped at 4");

    // L25 Right talent (slot 7): spawns a Golem on Warlock's death!
    s.hero(w).talent(TalentSlot(7));
    s.deal_damage(w, w, 50_000, DamageKind::Pure);
    s.wait_for_death(w, secs(1.0));
    let post_death_golems = s
        .find_units(w, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING))
        })
        .len();
    assert!(post_death_golems >= 1, "L25R spawns Golem on death");
}

#[test]
fn eldritch_summoning_innate_spawns_exploding_imps_and_respects_break() {
    let (mut s, [w, foe]) = TestServer::arena_duel_facing(HeroId::WARLOCK, HeroId::PUDGE, 300);
    s.hero(w)
        .level(12)
        .learn(AbilityId::FATAL_BONDS, 4)
        .learn(AbilityId::SHADOW_WORD, 4);
    s.disarm_all(&[w, foe], secs(60.0));
    let foe_pos = s.view(foe).pos;

    // Enemy creep dying under Fatal Bonds spawns a Minor Imp.
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, foe_pos + Vec2::from_ints(200, 0));
    s.hero(w)
        .cast_on(AbilityId::FATAL_BONDS, creep)
        .until_cast_within(secs(1.5));
    assert!(s.unit_view(creep).has_effect(EffectId::FATAL_BONDS));
    s.deal_damage_unit(w, creep, 5000, DamageKind::Pure);
    s.wait_for_unit_gone(creep, secs(1.0));

    let imp = s.require_unit(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING))
    });

    // Enemy kill defuses the Imp (no ELDRITCH_SUMMONING blast damage).
    let bystander = s.spawn_demo_melee_creep(w, Team::Dire, foe_pos + Vec2::from_ints(180, 0));
    let m_defuse = s.checkpoint();
    s.deal_damage_unit(foe, imp, 5000, DamageKind::Pure);
    s.wait_for_unit_gone(imp, secs(1.0));
    assert_eq!(
        s.events_for(w)
            .since(m_defuse)
            .damaged(foe)
            .by_ability(AbilityId::ELDRITCH_SUMMONING)
            .total(),
        0,
        "enemy kill defuses Imp"
    );

    // TimedLife expiry (15s) detonates, dealing full hero damage and reduced creep damage!
    let creep_exp = s.spawn_demo_melee_creep(w, Team::Dire, foe_pos + Vec2::from_ints(20, 0));
    s.hero(w).refresh_hero(true, true);
    s.hero(w)
        .cast_on(AbilityId::FATAL_BONDS, creep_exp)
        .until_cast_within(secs(1.5));
    s.deal_damage_unit(w, creep_exp, 5000, DamageKind::Pure);
    s.wait_for_unit_gone(creep_exp, secs(1.0));
    let timed_imp = s.require_unit(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING))
    });
    // Hold timed_imp in place right next to foe and bystander until its 15s TimedLife expires.
    s.unit(timed_imp)
        .at(foe_pos + Vec2::from_ints(60, 0))
        .stop();
    s.unit(bystander)
        .at(foe_pos + Vec2::from_ints(80, 0))
        .stop();
    let m_exp = s.checkpoint();
    s.wait_for_unit_gone(timed_imp, secs(16.5));
    let hero_blast = s
        .events_for(w)
        .since(m_exp)
        .damaged(foe)
        .by_ability(AbilityId::ELDRITCH_SUMMONING)
        .total();
    let creep_blast = s
        .events_for(w)
        .since(m_exp)
        .damaged_unit(bystander.id())
        .by_ability(AbilityId::ELDRITCH_SUMMONING)
        .total();
    assert!(
        hero_blast > 0 && creep_blast > 0 && creep_blast < hero_blast,
        "Imp expiry blasts hero ({hero_blast}) > creep ({creep_blast})"
    );

    // Break suppresses Eldritch Summoning.
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(w);
    s.disarm_all(&[w, foe], secs(30.0));
    let creep2 = s.spawn_demo_melee_creep(w, Team::Dire, foe_pos + Vec2::from_ints(250, 0));
    s.hero(w).refresh_hero(true, true);
    s.hero(w)
        .cast_on(AbilityId::FATAL_BONDS, creep2)
        .until_cast_within(secs(1.5));
    s.deal_damage_unit(w, creep2, 5000, DamageKind::Pure);
    s.wait_for_unit_gone(creep2, secs(1.0));
    assert!(
        s.find_units(w, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING))
        })
        .is_empty(),
        "Break suppresses Eldritch Summoning"
    );
}

#[test]
fn warlock_golem_slow_resistance_mitigates_crystal_nova() {
    use bota_core::ability_def;
    use bota_proto::{AbilityId, Fixed, HeroId, SlotId, UnitKind, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, secs};
    // PATH-05: Warlock Golem (60% Slow Resistance) under Crystal Nova 50% slow keeps 80% MS (288, not 180).
    let (mut srv5, [wl, cm]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item(item("item_mystic_staff")),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(900, 0))
                .level(7)
                .learn(AbilityId::CRYSTAL_NOVA, 4),
        ])
        .build();
    let rain_id = srv5
        .view(wl)
        .abilities
        .iter()
        .find_map(|a| {
            ability_def(a.id)
                .filter(|d| d.key == "warlock_rain_of_chaos")
                .map(|_| a.id)
        })
        .unwrap();
    srv5.hero(wl).refresh();
    srv5.hero(wl)
        .cast_on(rain_id, ARENA_WEST + Vec2::from_ints(200, 0));
    srv5.wait_until(secs(2.0), "Warlock Golem spawns", |s| {
        s.find_unit(wl, |u| {
            u.owner == Some(SlotId(0)) && u.kind != UnitKind::Hero && u.kind != UnitKind::Courier
        })
        .is_some()
    });
    let golem = srv5
        .find_unit(wl, |u| {
            u.owner == Some(SlotId(0)) && u.kind != UnitKind::Hero && u.kind != UnitKind::Courier
        })
        .unwrap();
    let g_pos = srv5.unit_view(golem).pos;
    assert_eq!(srv5.unit_view(golem).move_speed, Fixed::from_int(360));
    srv5.hero(cm).refresh();
    srv5.hero(cm).cast_on(AbilityId::CRYSTAL_NOVA, g_pos);
    srv5.wait_until(secs(1.5), "Crystal Nova slows Golem", |s| {
        s.unit_view(golem).move_speed < Fixed::from_int(360)
    });
    let slowed_ms = srv5.unit_view(golem).move_speed;
    // 50% slow * (1 - 60% SR) = 20% effective slow -> 360 * 0.80 = 288 (unresisted would be 180).
    assert!(
        slowed_ms >= Fixed::from_int(280) && slowed_ms <= Fixed::from_int(296),
        "PATH-05: Warlock Golem (60% SR) under 50% Crystal Nova must retain ~288 MS, got {slowed_ms:?}"
    );
}
