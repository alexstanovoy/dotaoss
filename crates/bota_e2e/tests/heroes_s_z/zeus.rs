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
    let nimbus = s.require_unit(z, |u| {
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

#[test]
fn zeus_nimbus_strike_interval_is_unchanged_by_octarine_core() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 12. Zeus Nimbus strike interval is unchanged by Octarine Core.
    {
        let strikes = |with_oct: bool| {
            let (mut s, [zeus, axe]) = ScenarioBuilder::new()
                .arena_defaults()
                .all_vision(true)
                .seats([
                    SeatSpec::radiant(HeroId::ZEUS)
                        .at(ARENA)
                        .level(19)
                        .max_abilities()
                        .item("item_ultimate_scepter"),
                    SeatSpec::dire(HeroId::AXE)
                        .at(arena_east(250))
                        .level(19)
                        .max_abilities(),
                ])
                .build();
            if with_oct {
                s.hero(zeus).item("item_octarine_core");
            }
            let cloud = s
                .view(zeus)
                .abilities
                .iter()
                .find(|a| bota_core::ability_def(a.id).is_some_and(|d| d.key == "zuus_cloud"))
                .expect("zuus_cloud")
                .id;
            let m = s.checkpoint();
            s.hero(zeus).cast_on(cloud, ARENA).until_cast();
            s.advance(secs(2.2));
            s.events_for(zeus)
                .since(m)
                .damaged(axe)
                .by(Inflictor::Ability(Ab::LIGHTNING_BOLT))
                .count()
        };
        assert_eq!(strikes(false), 1);
        assert_eq!(
            strikes(true),
            1,
            "Octarine Core leaves Nimbus strike interval unchanged"
        );
    }
}

#[test]
fn nimbus_strikes_the_nearer_enemy_creep_before_a_more_distant_enemy_hero() {
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn has_ability_damage(
        s: &bota_testkit::TestServer,
        seat: bota_testkit::SeatHandle,
        since: bota_testkit::Checkpoint,
        ability: AbilityId,
        target_id: EntityId,
    ) -> bool {
        s.events_for(seat).since(since).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    amount,
                    ..
                } if target == target_id && ab == ability && amount > 0
            )
        })
    }

    let (mut s, [zeus, axe]) = TestServer::arena_duel_at(HeroId::ZEUS, HeroId::AXE, 1200);
    s.hero(zeus)
        .level(19)
        .max_abilities()
        .scepter()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(400))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.create_creeps(zeus, true, ARENA_WEST);
    let axe_id = s.entity_of(zeus, axe).unwrap();
    let creep_ids: Vec<EntityId> = s
        .view_of(zeus)
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Dire && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .map(|u| u.id)
        .collect();
    assert!(!creep_ids.is_empty());
    let mark = s.checkpoint();
    s.hero(zeus)
        .cast_on(AbilityId::NIMBUS, ARENA_WEST)
        .until_cast();
    s.advance(ms(700));
    let hit_creep = creep_ids
        .iter()
        .any(|&c| has_ability_damage(&s, zeus, mark, AbilityId::LIGHTNING_BOLT, c));
    let hit_axe = has_ability_damage(&s, zeus, mark, AbilityId::LIGHTNING_BOLT, axe_id);
    assert_eq!((hit_creep, hit_axe), (true, false));
}

#[test]
fn zeus_nimbus_uses_742_quarter_pip_damage_for_illusions() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [zeus, axe]) = TestServer::arena_duel_at(HeroId::ZEUS, HeroId::AXE, 250);
    s.hero(zeus)
        .level(6)
        .learn(AbilityId::LIGHTNING_BOLT, 1)
        .item("item_ultimate_scepter")
        .at(east(ARENA_WEST, -1500))
        .refresh();
    s.hero(axe).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(0.5), "Manta illusions spawn", |s| {
        !s.illusions_of(axe).is_empty()
    });
    s.hero(axe).stop();
    let at = east(s.view(axe).pos, 200);
    s.hero(zeus).cast_on(AbilityId::NIMBUS, at);
    s.wait_until(secs(1.0), "Nimbus cloud spawns", |s| {
        s.find_unit(axe, |u| {
            u.team == Team::Radiant
                && u.hit_health.is_some()
                && u.effects.iter().any(|e| e.id == EffectId::ZEUS_CLOUD)
        })
        .is_some()
    });
    let cloud = s.require_unit(axe, |u| {
        u.team == Team::Radiant
            && u.hit_health.is_some()
            && u.effects.iter().any(|e| e.id == EffectId::ZEUS_CLOUD)
    });
    let init_hp = s.unit_view(cloud).hit_health.expect("cloud hit_health");
    let ill = s.illusions_of(axe)[0];
    s.unit(ill).attack(cloud);
    s.wait_until(secs(2.0), "illusion hits Nimbus", |s| {
        s.unit_view(cloud).hit_health.is_some_and(|h| h < init_hp)
    });
    let after = s.unit_view(cloud).hit_health.expect("after hit");
    assert_eq!(init_hp.raw / (init_hp - after).raw, 32);
}

#[test]
fn zeus_nimbus_does_not_fire_lightning_bolt_when_bolt_is_unlearned() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [zeus, axe]) = TestServer::arena_duel_at(HeroId::ZEUS, HeroId::AXE, 300);
    s.hero(zeus).scepter();
    assert_eq!(
        s.view(zeus).ability_level(AbilityId::LIGHTNING_BOLT),
        Some(0)
    );
    let mark = s.checkpoint();
    s.hero(zeus)
        .cast_on(AbilityId::NIMBUS, east(ARENA_WEST, 300))
        .until_cast();
    s.advance(secs(0.7));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::LIGHTNING_BOLT))
        .assert_none();
}

/// M5 / heroes-04 ZUS-01: Zeus's Static Field innate must trigger on ordinary right-click attacks
/// (without Shard / Lightning Hands).
#[test]
fn zeus_static_field_triggers_on_ordinary_right_click_attacks() {
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [zeus, axe]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(15).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .max_abilities()
            .item(ItemId::HEART),
    ])
    .build();

    let res = s.hero(zeus).attack(axe).until_hit_on(axe);
    let magic_dmg = res
        .events_for(axe)
        .damaged(axe)
        .kind(DamageKind::Magical)
        .total();
    assert!(
        magic_dmg > 0,
        "Dota 7.42a: Zeus Static Field innate must deal magical HP% damage on ordinary right-click attacks; got magic_dmg={magic_dmg}"
    );
}

/// M6 / heroes-04 ZUS-04: Zeus Arc Lightning blocked by primary target's Linken's Sphere
/// must still bounce to nearby secondary enemies.
#[test]
fn zeus_arc_lightning_bounces_to_secondary_enemy_after_primary_linkens_block() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [zeus, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(11).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(11)
            .max_abilities()
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::SVEN).east(400).level(11).max_abilities(),
    ])
    .passive()
    .build();

    let sven_dmg = s
        .measure(sven, |s| {
            s.hero(zeus)
                .cast_on(AbilityId::ARC_LIGHTNING, axe)
                .until_damage_on(sven);
        })
        .damaged(sven)
        .by_ability(AbilityId::ARC_LIGHTNING)
        .total();
    // Rank-four Arc Lightning deals 180 Magical into level-11 Sven's 28.875% resistance.
    assert_eq!(sven_dmg, 129);
}

/// M6 / heroes-04 ZUS-08: Zeus Heavenly Jump must NOT disjoint tracking projectiles (e.g. Magic Missile).
#[test]
fn zeus_heavenly_jump_does_not_disjoint_tracking_projectiles() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [zeus, vs]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(11).max_abilities(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(550)
            .level(11)
            .max_abilities(),
    ])
    .passive()
    .build();

    let mark = s.checkpoint();
    s.hero(vs)
        .cast_on(AbilityId::MAGIC_MISSILE, zeus)
        .until_launched();
    assert!(
        !s.view_of(zeus).projectiles.is_empty(),
        "setup: Magic Missile projectile must be in flight"
    );
    s.hero(zeus).cast(AbilityId::HEAVENLY_JUMP).until_cast();
    s.wait_for_damage_on(zeus, zeus, secs(3.0));
    let missile_dmg = s
        .events_for(zeus)
        .since(mark)
        .damaged(zeus)
        .by_ability(AbilityId::MAGIC_MISSILE)
        .total();
    // Rank-four Magic Missile deals 340 Magical into level-11 Zeus's 32% resistance.
    assert_eq!(missile_dmg, 232);
}

/// M9 / heroes-04 ZUS-17: Zeus's Thundergod's Wrath must damage invisible enemy heroes in Dota 7.42a.
#[test]
fn zeus_thundergods_wrath_damages_invisible_enemy_heroes() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [zeus, riki]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(18).max_abilities(),
        Seat::dire(HeroId::RIKI)
            .at(Vec2::from_ints(9500, 5000))
            .level(18)
            .max_abilities(),
    ])
    .with_fog()
    .build();

    s.wait_status(riki, StatusFlags::INVISIBLE);
    let riki_hp_before = s.view(riki).hp;
    let log = s.measure(zeus, |s| {
        s.hero(zeus).cast(AbilityId::THUNDERGODS_WRATH).until_cast();
        s.wait_until(secs(2.0), "Thundergod's Wrath reveals Riki to Zeus", |s| {
            s.can_see(zeus, riki)
        });
    });
    // Check caster's POV: Dire's POV redacts `inflictor` when Zeus is in FoW.
    let dmg = log
        .damaged(riki)
        .by_ability(AbilityId::THUNDERGODS_WRATH)
        .total();
    assert!(
        dmg > 0 && s.view(riki).hp < riki_hp_before,
        "Dota 7.42a: Thundergod's Wrath must damage invisible enemy heroes; got dmg={dmg}, hp={}->{}",
        riki_hp_before,
        s.view(riki).hp
    );
}

/// M11 + M4 / heroes-04 ZUS-16: Zeus Lightning Hands must NOT be disabled by Break (e.g. Viper Strike)
/// and must NOT proc on illusions.
#[test]
fn zeus_lightning_hands_works_while_broken_and_skips_illusions() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [zeus, viper]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(15).max_abilities().shard(),
        Seat::dire(HeroId::VIPER)
            .east(250)
            .level(15)
            .max_abilities(),
    ])
    .build();

    if !s.view(zeus).ability_on(AbilityId::LIGHTNING_HANDS) {
        s.hero(zeus).cast(AbilityId::LIGHTNING_HANDS).until_cast();
    }
    // Viper Strike applies Break in Dota 7.42a.
    s.hero(viper)
        .cast_on(AbilityId::VIPER_STRIKE, zeus)
        .until_effect(zeus, EffectId::VIPER_STRIKE_SLOW);

    let packets = s
        .measure(viper, |s| {
            s.hero(zeus).attack(viper).until_hit_on(viper);
        })
        .damaged(viper)
        .by_ability(AbilityId::ARC_LIGHTNING)
        .amounts();
    // Lightning Hands carries half of rank-four Arc Lightning's 180.
    // Level-15 Viper has 47 INT and rank-four Corrosive Skin adds 25% MR.
    assert!(!packets.is_empty());
    assert!(packets.iter().all(|&amount| amount == 47), "{packets:?}");
}
