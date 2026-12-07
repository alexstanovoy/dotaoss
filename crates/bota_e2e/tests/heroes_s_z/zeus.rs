//! Protocol-only causal E2E tests for Zeus (`npc_dota_hero_zuus`).

use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, ItemId, TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn zeus_base_stats_and_l10_hp_talent() {
    let (mut s, [z, _foe]) = TestServer::arena_duel_facing(HeroId::ZEUS, HeroId::PUDGE, 400);
    {
        let st = s.view(z);
        assert_eq!(st.attributes.strength, Fixed::from_int(21));
        assert_eq!(st.attributes.agility, Fixed::from_int(11));
        assert_eq!(st.attributes.intelligence, Fixed::from_int(23));
        assert_eq!(st.move_speed, Fixed::from_int(305));
        assert_eq!(st.attack_range, Fixed::from_int(365));
        assert_eq!(st.max_hp, 620);
        assert_eq!(st.max_mana, 351);
    }
    s.hero(z).level(10);
    let hp_l10 = s.view(z).max_hp;
    s.hero(z).talent(TalentSlot(0)); // L10L +200 HP
    assert_eq!(s.view(z).max_hp, hp_l10 + 200);
}

#[test]
fn arc_lightning_bounces_static_field_talents_linkens_and_reset() {
    let (mut s, [z, foe]) = TestServer::arena_duel_facing(HeroId::ZEUS, HeroId::PUDGE, 300);
    s.hero(z).level(20).learn(AbilityId::ARC_LIGHTNING, 4);
    s.disarm_all(&[z, foe], secs(30.0));
    let c1 = s.spawn_demo_melee_creep(z, Team::Dire, ARENA_WEST + Vec2::from_ints(550, 0));
    let c2 = s.spawn_demo_melee_creep(z, Team::Dire, ARENA_WEST + Vec2::from_ints(800, 0));

    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(AbilityId::ARC_LIGHTNING, foe)
        .until_cast_within(secs(1.0));
    let base_cd = s
        .view(z)
        .ability_cooldown_remaining(AbilityId::ARC_LIGHTNING);
    assert!(
        base_cd >= secs(1.4) && base_cd <= secs(1.65),
        "L4 Arc CD = 1.6s, got {base_cd:?}"
    );
    assert_eq!(
        s.view(z).ability(AbilityId::ARC_LIGHTNING).mana_cost,
        Some(100)
    );
    s.advance(secs(0.9));

    assert_eq!(
        s.events_for(z)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::ARC_LIGHTNING)
            .amounts(),
        vec![132]
    );
    assert_eq!(
        s.events_for(z)
            .since(mark)
            .damaged_unit(c1.id())
            .by_ability(AbilityId::ARC_LIGHTNING)
            .amounts(),
        vec![180]
    );
    assert_eq!(
        s.events_for(z)
            .since(mark)
            .damaged_unit(c2.id())
            .by_ability(AbilityId::ARC_LIGHTNING)
            .amounts(),
        vec![180]
    );
    // Static Field bonus damage also landed on primary target (> 140 total).
    assert!(s.events_for(z).since(mark).damaged(foe).total() > 140);

    // L15L (-20% Arc CD & mana: 1.6s -> 1.28s, 100 -> 80) & L20R (+60 Arc damage: 180 -> 240).
    s.hero(z)
        .talent(TalentSlot(2))
        .talent(TalentSlot(5))
        .refresh_hero(true, true);
    assert_eq!(
        s.view(z).ability(AbilityId::ARC_LIGHTNING).mana_cost,
        Some(80)
    );
    let c3 = s.spawn_demo_melee_creep(z, Team::Dire, ARENA_WEST + Vec2::from_ints(450, 0));
    let m2 = s.checkpoint();
    s.hero(z)
        .cast_on(AbilityId::ARC_LIGHTNING, c3)
        .until_cast_within(secs(1.0));
    let tal_cd = s
        .view(z)
        .ability_cooldown_remaining(AbilityId::ARC_LIGHTNING);
    assert!(
        tal_cd >= secs(1.1) && tal_cd <= secs(1.35),
        "L15L CD = 1.28s, got {tal_cd:?}"
    );
    assert_eq!(
        s.events_for(z)
            .since(m2)
            .damaged_unit(c3.id())
            .by_ability(AbilityId::ARC_LIGHTNING)
            .amounts(),
        vec![240],
        "L20R raises L4 Arc Lightning damage to 240"
    );

    // Linken's Sphere blocks Arc Lightning on cast.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(z).refresh_hero(true, true);
    let m_link = s.checkpoint();
    s.hero(z)
        .cast_on(AbilityId::ARC_LIGHTNING, foe)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.3));
    assert_eq!(
        s.events_for(z)
            .since(m_link)
            .damaged(foe)
            .by_ability(AbilityId::ARC_LIGHTNING)
            .total(),
        0
    );

    s.hero(z).reset_hero();
}

#[test]
fn lightning_bolt_ground_search_hero_priority_and_l20_l25_talents() {
    let (mut s, [z, foe]) = TestServer::arena_duel_facing(HeroId::ZEUS, HeroId::PUDGE, 500);
    s.hero(z).level(25).learn(AbilityId::LIGHTNING_BOLT, 4);
    s.disarm_all(&[z, foe], secs(30.0));
    let foe_pos = s.view(foe).pos;
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, foe_pos + Vec2::from_ints(-50, 0));
    let aim_pt = foe_pos + Vec2::from_ints(-100, 0);

    // Ground cast searches 325 radius prioritizing hero over creep (278 on Pudge, 0 on creep).
    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(AbilityId::LIGHTNING_BOLT, aim_pt)
        .until_cast_within(secs(1.0));
    assert_eq!(
        s.events_for(z)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::LIGHTNING_BOLT)
            .amounts(),
        vec![278]
    );
    assert_eq!(
        s.events_for(z)
            .since(mark)
            .damaged_unit(creep.id())
            .by_ability(AbilityId::LIGHTNING_BOLT)
            .total(),
        0
    );
    assert!(s.view(foe).is_stunned());

    // L20L (+0.5s ministun -> 0.85s) & L25R (325 AoE hits both hero and creep!).
    s.wait_for_status_end(foe, bota_proto::StatusFlags::STUNNED, secs(1.0));
    s.hero(z)
        .talent(TalentSlot(4))
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(z)
        .cast_on(AbilityId::LIGHTNING_BOLT, foe)
        .until_cast_within(secs(1.0));
    assert_eq!(
        s.events_for(z)
            .since(m2)
            .damaged(foe)
            .by_ability(AbilityId::LIGHTNING_BOLT)
            .amounts(),
        vec![278]
    );
    assert_eq!(
        s.events_for(z)
            .since(m2)
            .damaged_unit(creep.id())
            .by_ability(AbilityId::LIGHTNING_BOLT)
            .amounts(),
        vec![380]
    );
    s.advance(secs(0.5));
    assert!(
        s.view(foe).is_stunned(),
        "L20L keeps foe stunned past 0.35s"
    );
}

#[test]
fn heavenly_jump_hop_slow_and_l10_l25_talents() {
    let (mut s, [z, foe]) = TestServer::arena_duel_facing(HeroId::ZEUS, HeroId::PUDGE, 400);
    s.hero(z).level(25).learn(AbilityId::HEAVENLY_JUMP, 4);
    s.disarm_all(&[z, foe], secs(30.0));
    let c1 = s.spawn_demo_melee_creep(z, Team::Dire, ARENA_WEST + Vec2::from_ints(500, 0));
    let start_pos = s.view(z).pos;
    let foe_ms0 = s.view(foe).move_speed;

    // Without L10R (+1 target), hits hero only (73) and leaps forward over 0.5s.
    let mark = s.checkpoint();
    s.hero(z)
        .cast(AbilityId::HEAVENLY_JUMP)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.55));
    assert!(s.view(z).pos.x > start_pos.x + Fixed::from_int(400));
    assert_eq!(
        s.events_for(z)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::HEAVENLY_JUMP)
            .amounts(),
        vec![73]
    );
    assert_eq!(
        s.events_for(z)
            .since(mark)
            .damaged_unit(c1.id())
            .by_ability(AbilityId::HEAVENLY_JUMP)
            .total(),
        0
    );
    assert!(s.view(foe).has_effect(EffectId::ZEUS_STATIC_FIELD_SLOW));
    assert!(s.view(foe).move_speed < foe_ms0);

    // L10R (+1 target) + L25L (+3 charges): hits both hero and creep with 0 CD while charges remain!
    s.hero(z)
        .at(start_pos)
        .talent(TalentSlot(1))
        .talent(TalentSlot(6))
        .refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(z)
        .cast(AbilityId::HEAVENLY_JUMP)
        .until_cast_within(secs(1.0));
    assert_eq!(
        s.events_for(z)
            .since(m2)
            .damaged(foe)
            .by_ability(AbilityId::HEAVENLY_JUMP)
            .amounts(),
        vec![73]
    );
    assert_eq!(
        s.events_for(z)
            .since(m2)
            .damaged_unit(c1.id())
            .by_ability(AbilityId::HEAVENLY_JUMP)
            .amounts(),
        vec![100]
    );
    assert_eq!(
        s.view(z)
            .ability_cooldown_remaining(AbilityId::HEAVENLY_JUMP),
        secs(0.0)
    );
}

#[test]
fn scepter_nimbus_shard_lightning_hands_and_thundergods_wrath() {
    let (mut s, [z, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::ZEUS)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::ARC_LIGHTNING, 4)
                .learn(AbilityId::LIGHTNING_BOLT, 4)
                .learn(AbilityId::THUNDERGODS_WRATH, 3)
                .scepter()
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(20),
        ])
        .build();
    s.disarm_all(&[foe], secs(60.0));

    // 1. Shard Lightning Hands auto-enables, procs Arc Lightning on attack, toggles, survives death!
    assert!(s.view(z).has_effect(EffectId::ZEUS_LIGHTNING_HANDS));
    let c1 = s.spawn_demo_melee_creep(z, Team::Dire, ARENA_WEST + Vec2::from_ints(450, 0));
    let m_lh = s.checkpoint();
    s.hero(z).attack(foe).until_hit_within(secs(2.0));
    s.hero(z).stop();
    s.advance(secs(0.4));
    assert!(
        s.events_for(z).since(m_lh).damaged_unit(c1.id()).total() > 0,
        "Lightning Hands attack procs Arc Lightning onto nearby creep"
    );

    s.hero(z)
        .cast(AbilityId::LIGHTNING_HANDS)
        .until_cast_within(secs(1.0));
    assert!(!s.view(z).has_effect(EffectId::ZEUS_LIGHTNING_HANDS));
    s.hero(z)
        .cast(AbilityId::LIGHTNING_HANDS)
        .until_cast_within(secs(1.0));
    assert!(s.view(z).has_effect(EffectId::ZEUS_LIGHTNING_HANDS));

    // Persists through death and respawn.
    s.deal_damage(foe, z, 20_000, DamageKind::Pure);
    s.wait_for_death(z, secs(1.0));
    s.wait_for_respawn(z, secs(1.5));
    s.hero(z).at(ARENA_WEST);
    assert!(s.view(z).has_effect(EffectId::ZEUS_LIGHTNING_HANDS));
    s.hero(z)
        .cast(AbilityId::LIGHTNING_HANDS)
        .until_cast_within(secs(1.0));

    // 2. Scepter Nimbus strikes BKB enemy (105) then non-BKB enemy 2.5s later (262).
    s.hero(foe).destroy(c1);
    s.disarm_all(&[z, foe], secs(30.0));
    s.hero(foe).spell_immune(secs(0.7));
    let foe_pos = s.view(foe).pos;
    let m_nim1 = s.checkpoint();
    s.hero(z)
        .cast_on(AbilityId::NIMBUS, foe_pos)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.3));
    let nimbus = s.controlled_unit(z, |u| {
        u.kind == UnitKind::WardCombat && u.effects.iter().any(|e| e.id == EffectId::ZEUS_CLOUD)
    });
    assert_eq!(
        s.events_for(z)
            .since(m_nim1)
            .damaged(foe)
            .by_ability(AbilityId::LIGHTNING_BOLT)
            .amounts(),
        vec![105]
    );
    s.wait_for_status_end(foe, bota_proto::StatusFlags::DEBUFF_IMMUNE, secs(1.0));
    let m_nim2 = s.checkpoint();
    s.advance(secs(2.6));
    assert_eq!(
        s.events_for(z)
            .since(m_nim2)
            .damaged(foe)
            .by_ability(AbilityId::LIGHTNING_BOLT)
            .amounts(),
        vec![262]
    );
    s.hero(foe).destroy(nimbus);

    // 3. Thundergod's Wrath + L15R (+65 dmg -> 640 raw -> 440 post-MR on L20 Pudge).
    s.hero(z).talent(TalentSlot(3)).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    let m_wrath = s.checkpoint();
    s.hero(z)
        .cast(AbilityId::THUNDERGODS_WRATH)
        .until_cast_within(secs(1.0));
    assert_eq!(
        s.events_for(z)
            .since(m_wrath)
            .damaged(foe)
            .by_ability(AbilityId::THUNDERGODS_WRATH)
            .amounts(),
        vec![440]
    );

    // Unseen invisible enemy hero under fog is revealed by Thundergod's Wrath True Sight!
    let (mut sf, [zf, foef]) = TestServer::arena_duel_fog(HeroId::ZEUS, HeroId::PUDGE, 600);
    sf.hero(zf)
        .level(20)
        .learn(AbilityId::THUNDERGODS_WRATH, 3)
        .talent(TalentSlot(3));
    sf.hero(foef).level(20).item("item_invis_sword");
    sf.hero(foef)
        .use_item("item_invis_sword")
        .until_cast_within(secs(1.0));
    sf.wait_until(secs(1.0), "foe hidden in fog/invis", |srv| {
        srv.entity_of(zf, foef).is_none()
    });
    let m_invis = sf.checkpoint();
    sf.hero(zf)
        .cast(AbilityId::THUNDERGODS_WRATH)
        .until_cast_within(secs(1.0));
    assert!(
        sf.entity_of(zf, foef).is_some(),
        "Thundergod's Wrath True Sight must reveal invisible enemy hero"
    );
    // Real Dota 7.42a (build 6997): Thundergod's Wrath reveals AND damages unseen invisible enemies.
    let invis_dmg = sf
        .events_for(zf)
        .since(m_invis)
        .damaged(foef)
        .by_ability(AbilityId::THUNDERGODS_WRATH)
        .total();
    assert_eq!(
        invis_dmg, 440,
        "Thundergod's Wrath must deal full damage to unseen invisible enemy hero"
    );
}
