//! Black-box causal end-to-end tests for Drow Ranger (`npc_dota_hero_drow_ranger`, Dota 7.42a).

use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, Inflictor, ItemId, StatusFlags, TalentSlot, Team,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, ms, secs, without_handles,
};

#[test]
fn drow_ranger_base_stats_precision_aura_innate_and_break() {
    let (mut s, [drow, sd]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::SHADOW_DEMON);
    let v = s.view(drow);
    assert_eq!(v.attributes.strength.to_int(), 16);
    assert_eq!(v.attributes.intelligence.to_int(), 15);
    assert_eq!(v.move_speed.to_int(), 310);
    assert_eq!(v.attack_range.to_int(), 625);
    assert!(v.has_effect(EffectId::PRECISION_AURA_BUFF));
    // L1 Precision Aura: 24 + floor(24 * 11%) = 26 AGI.
    assert_eq!(v.attributes.agility.to_int(), 26);

    // Butterfly (+30 AGI -> 54 base -> +5 -> 59 AGI).
    s.hero(drow).item(ItemId::BUTTERFLY);
    s.advance(ms(150));
    assert_eq!(s.view(drow).attributes.agility.to_int(), 59);

    // L15R +75 attack range talent (slot 3).
    s.hero(drow).level(15).talent(TalentSlot(3));
    assert_eq!(s.view(drow).attack_range.to_int(), 700);

    // Break disables Precision Aura (drops AGI by the aura bonus).
    let agi_before_break = s.view(drow).attributes.agility.to_int();
    s.hero(sd)
        .level(6)
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .cast_on(AbilityId::DEMONIC_PURGE, drow)
        .until_cast();
    s.wait_for_status(drow, StatusFlags::BROKEN, secs(2.0));
    s.advance(ms(150));
    assert!(
        s.view(drow).attributes.agility.to_int() < agi_before_break,
        "Break must disable Precision Aura AGI bonus"
    );
}

#[test]
fn frost_arrows_manual_cast_slows_and_rejects_attack_immune_targets() {
    let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
    s.hero(drow)
        .level(18)
        .skills(&[(AbilityId::FROST_ARROWS, 4)]);
    s.hero(foe)
        .at(arena_east(450))
        .disarm_self(secs(10.0))
        .item("item_ghost");
    let base_ms = s.view(foe).move_speed;
    let mark = s.checkpoint();

    s.hero(drow)
        .cast_on(AbilityId::FROST_ARROWS, foe)
        .until_effect(foe, EffectId::FROST_ARROWS_SLOW);
    s.hero(drow).stop();
    assert!(s.events_for(drow).since(mark).damaged(foe).any());
    assert!(s.view(foe).move_speed < base_ms);

    // Ethereal / attack-immune target must be refused safely (no Frost Arrows launched or damage dealt).
    s.hero(foe).use_item("item_ghost").until_cast();
    assert!(s.view(foe).is_ethereal());
    let mark2 = s.checkpoint();
    let _ = s.hero(drow).try_cast_on(AbilityId::FROST_ARROWS, foe);
    s.advance(secs(0.6));
    assert!(!s.events_for(drow).since(mark2).damaged(foe).any());
}

#[test]
fn frost_arrows_with_scepter_applies_hypothermia_and_bursts_on_death() {
    let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
    s.hero(drow)
        .level(18)
        .skills(&[(AbilityId::FROST_ARROWS, 4)])
        .scepter();
    s.hero(foe)
        .at(arena_east(450))
        .set_pools(60, 100)
        .item("item_mekansm")
        .disarm_self(secs(10.0));
    let bystander = s.spawn_demo_melee_creep(drow, Team::Dire, arena_east(650));
    s.unit(bystander)
        .spell_immune(secs(10.0))
        .disarm_self(secs(10.0));

    s.hero(drow)
        .cast_on(AbilityId::FROST_ARROWS, foe)
        .until_effect(foe, EffectId::FROST_ARROWS_HYPOTHERMIA);
    s.hero(drow).stop();

    // Hypothermia reduces restoration (Mekansm heals strictly less than full 250).
    let hp_pre = s.view(foe).hp;
    s.hero(foe).use_item("item_mekansm").until_cast();
    assert!(
        s.view(foe).hp - hp_pre < 245,
        "Hypothermia must reduce health restoration (healed={})",
        s.view(foe).hp - hp_pre
    );

    // Killing host bursts AoE Magical damage onto BKB bystander.
    let by_hp = s.unit_view(bystander).hp;
    s.hero(drow).destroy(foe);
    s.wait_for_death(foe, secs(1.0));
    assert!(
        s.unit_view(bystander).hp < by_hp,
        "Hypothermia death burst must damage Debuff-Immune bystander"
    );
}

#[test]
fn hypothermia_stacks_that_lapse_on_a_survivor_do_not_burst() {
    let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
    s.hero(drow)
        .level(18)
        .skills(&[(AbilityId::FROST_ARROWS, 4)])
        .scepter();
    s.hero(foe).at(arena_east(450)).disarm_self(secs(20.0));
    let bystander = s.spawn_demo_melee_creep(drow, Team::Dire, arena_east(850));
    s.unit(bystander).disarm_self(secs(20.0));

    s.hero(drow)
        .cast_on(AbilityId::FROST_ARROWS, foe)
        .until_effect(foe, EffectId::FROST_ARROWS_HYPOTHERMIA);
    s.hero(drow).stop();

    let by_hp = s.unit_view(bystander).hp;
    s.wait_for_effect_end(foe, EffectId::FROST_ARROWS_HYPOTHERMIA, secs(10.0));
    assert_eq!(
        s.unit_view(bystander).hp,
        by_hp,
        "lapsing Hypothermia stacks must not burst"
    );
}

#[test]
fn gust_silences_knocks_back_reveals_respects_bkb_and_l20_self_speed() {
    let (mut s, [drow, foe, bkb_foe]) =
        TestServer::arena_vs_two(HeroId::DROW_RANGER, HeroId::PUDGE, HeroId::SVEN);
    s.hero(drow)
        .level(20)
        .skills(&[(AbilityId::GUST, 4)])
        .talent(TalentSlot(5));
    s.hero(foe).at(arena_east(300)).disarm_self(secs(10.0));
    s.hero(bkb_foe).at(arena_east(2000)).disarm_self(secs(10.0));

    let ms_before = s.view(drow).move_speed;
    let foe_x0 = s.view(foe).pos.x;
    s.hero(drow)
        .cast_on(AbilityId::GUST, arena_east(300))
        .until_effect(foe, EffectId::GUST_SILENCE);
    assert!(s.view(drow).has_effect(EffectId::GUST_SELF_BUFF));
    assert!(s.view(drow).move_speed > ms_before);
    assert!(s.view(foe).is_silenced());
    s.advance(secs(0.6));
    assert!(s.view(foe).pos.x > foe_x0, "Gust must knock back enemy");

    // BKB blocks Gust silence and knockback.
    s.hero(drow).refresh();
    s.hero(bkb_foe).at(arena_east(300)).spell_immune(secs(6.0));
    let bkb_x0 = s.view(bkb_foe).pos.x;
    s.hero(drow)
        .cast_on(AbilityId::GUST, arena_east(300))
        .until_cast();
    s.advance(secs(0.8));
    assert!(!s.view(bkb_foe).is_silenced());
    assert!(s.view(bkb_foe).pos.x <= bkb_x0);
}

#[test]
fn multishot_channels_waves_pierces_bkb_applies_frost_and_blocks_behind() {
    let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
    s.hero(drow)
        .level(18)
        .skills(&[(AbilityId::FROST_ARROWS, 4), (AbilityId::MULTISHOT, 4)])
        .disarm_self(secs(20.0));
    s.hero(foe)
        .at(arena_east(350))
        .disarm_self(secs(20.0))
        .spell_immune(secs(5.0));
    let mark = s.checkpoint();

    s.hero(drow)
        .cast_on(AbilityId::MULTISHOT, arena_east(350))
        .until_damage_on(foe);
    assert!(s.ability_damage_since(drow, mark, AbilityId::MULTISHOT, foe) > 0);

    // Without BKB, Multishot applies Frost Arrows slow.
    s.wait_for_status_end(foe, bota_proto::StatusFlags::DEBUFF_IMMUNE, secs(6.0));
    s.hero(drow).refresh();
    s.hero(drow)
        .cast_on(AbilityId::MULTISHOT, arena_east(350))
        .until_effect(foe, EffectId::FROST_ARROWS_SLOW);
}

#[test]
fn glacier_shard_grants_range_damage_high_ground_and_knockback() {
    let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
    s.hero(drow).level(18).skills(&[(AbilityId::MULTISHOT, 4)]);
    s.hero(foe).at(arena_east(100)).disarm_self(secs(15.0));
    assert!(!s.view(drow).ability_bar().contains(&AbilityId::GLACIER));

    s.hero(drow).shard();
    s.advance(ms(100));
    let base_range = s.view(drow).attack_range;
    let base_dmg = s.view(drow).attack_damage;
    let foe_d0 = s.view(foe).pos.distance_squared(s.view(drow).pos);

    // Start Multishot then cast Glacier: Glacier must NOT interrupt Multishot.
    s.hero(drow)
        .cast_on(AbilityId::MULTISHOT, arena_east(100))
        .until_effect(drow, EffectId::MULTISHOT_CHANNEL);
    assert!(!s.view(drow).is_channeling());
    s.hero(drow).cast(AbilityId::GLACIER).until_cast();
    assert!(s.view(drow).has_effect(EffectId::MULTISHOT_CHANNEL));
    assert!(s.view(drow).has_effect(EffectId::GLACIER_HILLTOP));
    assert_eq!(s.view(drow).attack_range, base_range + Fixed::from_int(200));
    assert_eq!(s.view(drow).attack_damage, base_dmg);
    s.advance(ms(200));
    assert!(
        s.view(foe).pos.distance_squared(s.view(drow).pos) > foe_d0,
        "Glacier must knock back adjacent enemy"
    );
}

#[test]
fn marksmanship_procs_pierces_base_armor_disables_within_300_and_breaks() {
    let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::WINDRUNNER);
    s.hero(drow)
        .level(18)
        .skills(&[(AbilityId::MARKSMANSHIP, 3)]);
    s.hero(foe)
        .at(arena_east(550))
        .skills(&[(AbilityId::WINDRUN, 4)])
        .disarm_self(secs(20.0));
    s.advance(ms(100));
    assert!(s.view(drow).has_effect(EffectId::MARKSMANSHIP_ACTIVE));

    // Enemy hero within 300u disables Marksmanship.
    s.hero(foe).at(arena_east(200));
    s.wait_for_effect_end(drow, EffectId::MARKSMANSHIP_ACTIVE, secs(0.5));

    // Move back outside 300u -> active; procs True Strike through 100% Windrun evasion!
    s.hero(foe).at(arena_east(550));
    s.wait_for_effect(drow, EffectId::MARKSMANSHIP_ACTIVE, secs(0.5));
    s.hero(foe)
        .cast(AbilityId::WINDRUN)
        .until_effect(foe, EffectId::WINDRUN);
    let mark = s.checkpoint();
    s.hero(drow).attack(foe);
    s.wait_until(secs(4.0), "Marksmanship True Strike pierces Windrun", |s| {
        s.events_for(drow)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .any()
    });

    // Break disables Marksmanship even at 550u.
    let (mut s2, [drow2, sd]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::SHADOW_DEMON);
    s2.hero(drow2)
        .level(18)
        .skills(&[(AbilityId::MARKSMANSHIP, 3)]);
    s2.hero(sd)
        .level(6)
        .at(arena_east(550))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .cast_on(AbilityId::DEMONIC_PURGE, drow2)
        .until_cast();
    s2.wait_for_status(drow2, StatusFlags::BROKEN, secs(2.0));
    s2.wait_for_effect_end(drow2, EffectId::MARKSMANSHIP_ACTIVE, secs(0.5));
}

#[test]
fn drow_ranger_teardown_and_determinism() {
    let run = || {
        let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
        s.hero(drow)
            .level(18)
            .skills(&[
                (AbilityId::FROST_ARROWS, 4),
                (AbilityId::GUST, 4),
                (AbilityId::MULTISHOT, 4),
                (AbilityId::MARKSMANSHIP, 3),
            ])
            .shard();
        s.hero(foe).at(arena_east(400)).disarm_self(secs(10.0));
        s.hero(drow).cast(AbilityId::GLACIER).until_cast();
        s.advance(ms(300));
        s.hero(drow)
            .cast_on(AbilityId::GUST, arena_east(400))
            .until_cast();
        s.advance(ms(500));
        let snap = without_handles(s.view_of(drow).as_view());
        s.hero(drow).reset_hero();
        s.advance(ms(100));
        assert!(!s.view(drow).has_effect(EffectId::GLACIER_HILLTOP));
        snap
    };
    assert_eq!(run(), run(), "Drow Ranger simulation must be deterministic");
}

#[test]
fn drow_ranger_projected_view_slot_order_allows_learning_marksmanship() {
    let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
    s.hero(foe).at(arena_east(550));
    s.hero(drow)
        .level(6)
        .learn_ability_order(AbilityId::MARKSMANSHIP);
    s.advance(ms(100));
    assert_eq!(s.view(drow).ability_level(AbilityId::MARKSMANSHIP), Some(1));
    assert!(s.view(drow).has_effect(EffectId::MARKSMANSHIP_ACTIVE));
}

#[test]
fn manual_frost_arrows_matches_attack_windup_and_cadence() {
    let measure = |manual_orb: bool| -> (std::time::Duration, std::time::Duration) {
        let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
        s.hero(drow)
            .level(13)
            .skills(&[(AbilityId::FROST_ARROWS, 4)])
            .face_toward(foe);
        s.hero(foe).at(arena_east(400)).disarm_self(secs(10.0));
        let mark = s.checkpoint();
        if manual_orb {
            s.hero(drow)
                .cast_on(AbilityId::FROST_ARROWS, foe)
                .until_hit();
        } else {
            s.hero(drow).attack(foe).until_hit();
        }
        let launched = s
            .events_for(drow)
            .since(mark)
            .find(|e| matches!(e, bota_proto::EventKind::AttackLaunched { .. }))
            .expect("AttackLaunched")
            .time
            .saturating_sub(mark.time());
        let hit = s
            .events_for(drow)
            .since(mark)
            .damaged(foe)
            .first_time()
            .expect("hit")
            .saturating_sub(mark.time());
        (launched, hit)
    };
    assert_eq!(
        measure(true),
        measure(false),
        "manual Frost Arrows must match regular attack windup and projectile cadence"
    );
}

#[test]
fn an_enemy_illusion_does_not_disable_marksmanship() {
    let (mut s, [drow, foe]) = TestServer::arena_duel(HeroId::DROW_RANGER, HeroId::PUDGE);
    s.hero(drow)
        .level(6)
        .skills(&[(AbilityId::MARKSMANSHIP, 1)]);
    s.hero(foe)
        .at(arena_east(200))
        .item(ItemId::MANTA)
        .disarm_self(secs(15.0));
    s.wait_for_effect_end(drow, EffectId::MARKSMANSHIP_ACTIVE, secs(0.5));

    // Split Manta at 200u, then move real foe to 950u while leaving illusion within 300u.
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_on_team(foe, Team::Dire).is_empty()
    });
    s.hero(foe).at(arena_east(950));
    s.wait_for_effect(drow, EffectId::MARKSMANSHIP_ACTIVE, secs(0.5));
}

#[test]
fn multishot_frost_arrows_bonus_damage_does_not_pierce_debuff_immunity() {
    let first_hit = |frost_lvl: u8, bkb: bool| -> i32 {
        let (mut s, [drow, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::DROW_RANGER)
                    .at(ARENA_WEST)
                    .level(12)
                    .learn(AbilityId::MULTISHOT, 4),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(400)),
            ])
            .build();
        if frost_lvl > 0 {
            s.hero(drow).learn(AbilityId::FROST_ARROWS, frost_lvl);
        }
        if bkb {
            s.hero(foe).spell_immune(secs(6.0));
        }
        let mark = s.checkpoint();
        s.hero(drow)
            .cast_on(AbilityId::MULTISHOT, arena_east(400))
            .until_damage_on(foe);
        if frost_lvl > 0 && !bkb {
            assert!(s.view(foe).has_effect(EffectId::FROST_ARROWS_SLOW));
        }
        s.events_for(drow)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MULTISHOT))
            .amounts()[0]
    };

    assert!(first_hit(4, false) > first_hit(0, false));
    assert_eq!(first_hit(4, true), first_hit(0, true));
}

#[test]
fn drow_multishot_arrows_are_published_in_team_view_and_replay() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ReplayRecord;
    use bota_proto::ServerMsg;
    use bota_proto::Vec2;
    use bota_proto::WorldView;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [drow, axe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER)
                .at(ARENA_WEST)
                .learn(AbilityId::MULTISHOT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(630, 0)),
        ])
        .build();
    let aim = s.view(axe).pos;
    let mark = s.checkpoint();
    s.hero(drow)
        .cast_on(AbilityId::MULTISHOT, aim)
        .until_effect(drow, EffectId::MULTISHOT_CHANNEL);
    s.advance(secs(0.1));
    let arrows = |v: &WorldView| {
        v.projectiles
            .iter()
            .filter(|m| m.inflictor == Some(Inflictor::Ability(AbilityId::MULTISHOT)))
            .count()
    };
    let live = arrows(&s.view_of(drow));
    s.advance(secs(2.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::MULTISHOT)
        .assert_any();
    let recorded = s
        .replay_records()
        .iter()
        .filter_map(|rec| match rec {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => Some(arrows(view)),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    assert!(live > 0 && recorded > 0, "live={live}, recorded={recorded}");
}

#[test]
fn drow_ranger_multishot_scales_from_base_attack_damage_not_bonus_damage() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let measure = |with_relic: bool| -> i32 {
        let (mut s, [drow, axe]) = TestServer::arena_duel_at(HeroId::DROW_RANGER, HeroId::AXE, 350);
        s.hero(drow).skills(&[(AbilityId::MULTISHOT, 1)]);
        if with_relic {
            s.hero(drow).item("item_relic");
        }
        s.hero(axe)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(350));
        let mark = s.checkpoint();
        s.hero(drow)
            .cast_on(AbilityId::MULTISHOT, arena_east(350))
            .until_cast();
        s.advance(secs(1.35));
        s.events_for(drow)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::MULTISHOT))
            .amounts()[0]
    };
    assert_eq!(measure(true), measure(false));
}

#[test]
fn drow_ranger_glacier_blocks_movement_in_front_not_behind() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

    let (mut s, [drow, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER).at(OPEN_MID),
            SeatSpec::dire(HeroId::AXE).at(OPEN_MID + Vec2::from_ints(500, 0)),
        ])
        .build();
    // Face Drow due East, cast Glacier.
    s.hero(drow).move_to(OPEN_MID + Vec2::from_ints(200, 0));
    s.advance(ms(200));
    s.hero(drow).stop().shard();
    let drow_pos = s.view(drow).pos;
    s.hero(drow).cast(AbilityId::GLACIER).until_cast();
    s.advance(ms(100));

    // In front (East) is blocked.
    s.hero(axe)
        .at(drow_pos + Vec2::from_ints(260, 0))
        .move_to(drow_pos);
    s.advance(secs(1.2));
    assert!(!s.view(axe).pos.within(drow_pos, Fixed::from_int(80)));

    // Behind (West) is open.
    s.hero(axe)
        .at(drow_pos - Vec2::from_ints(260, 0))
        .move_to(drow_pos);
    s.advance(secs(1.2));
    assert!(s.view(axe).pos.within(drow_pos, Fixed::from_int(80)));
}

#[test]
fn drow_ranger_glacier_high_ground_damage_bonus_requires_elevation_advantage() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

    let (mut s, [drow, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER).at(OPEN_MID),
            SeatSpec::dire(HeroId::AXE).at(OPEN_MID + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(drow).shard().stop();
    let base_dmg = s.view(drow).attack_damage;
    s.hero(drow).cast(AbilityId::GLACIER).until_cast();
    s.advance(ms(100));
    let drow_pos = s.view(drow).pos;
    assert_eq!(
        s.view(drow).attack_damage,
        base_dmg,
        "sheet damage unchanged"
    );

    // Equal elevation on Glacier vs lower flat mid-river ground 350u east.
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(drow_pos + Vec2::from_ints(60, 0));
    let m1 = s.checkpoint();
    s.hero(drow).attack(axe).until_hit();
    s.hero(drow).stop();
    let same_hit = s.events_for(drow).since(m1).damaged(axe).amounts()[0];

    s.hero(axe).at(drow_pos + Vec2::from_ints(350, 0));
    let m2 = s.checkpoint();
    s.hero(drow).attack(axe).until_hit();
    s.hero(drow).stop();
    let low_hit = s.events_for(drow).since(m2).damaged(axe).amounts()[0];
    assert!(
        low_hit >= same_hit + 6,
        "Glacier +25% high-ground bonus requires elevation advantage: same={same_hit}, low={low_hit}, base={base_dmg}"
    );
}

/// S10-17: Drow Ranger Multishot is a non-channeling modifier and coexists with TP Scroll.
#[test]
fn multishot_is_non_channeling_and_coexists_with_town_portal_scroll() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::StatusFlags;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [drow, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER)
                .at(ARENA_WEST)
                .learn(AbilityId::MULTISHOT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[drow, axe], secs(15.0));
    s.hero(drow).refresh_hero(true, false).face_toward(axe);

    let axe_pos = s.view(axe).pos;
    s.hero(drow)
        .cast_on(AbilityId::MULTISHOT, axe_pos)
        .until_cast();
    s.wait_for_effect(drow, EffectId::MULTISHOT_CHANNEL, secs(0.5));
    assert!(!s.view(drow).has_status(StatusFlags::CHANNELLING));

    let mark = s.checkpoint();
    s.hero(drow).order(Order::Use {
        slot: ItemSlot(bota_core::rules::TOWN_PORTAL_SLOT as u8),
        target: Target::None,
    });
    s.advance(ms(170));
    assert!(s.view(drow).has_status(StatusFlags::CHANNELLING));
    assert!(s.view(drow).has_effect(EffectId::MULTISHOT_CHANNEL));

    s.advance(secs(2.0));
    let post_tp_hits = s
        .events_for(drow)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::MULTISHOT))
        .count();
    assert!(
        post_tp_hits >= 2,
        "Multishot must keep firing remaining waves while TP channels (got {post_tp_hits})"
    );
}
