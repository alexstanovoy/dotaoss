//! Protocol-only causal E2E tests for Wraith King (`npc_dota_hero_skeleton_king`).

use bota_core::exact_attack_speed;
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, RejectReason, StatusFlags,
    TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn wraithfire_blast_projectile_stun_dot_slow_skeleton_focus_talents_and_linkens() {
    let (mut s, [wk, foe]) = TestServer::arena_duel_facing(HeroId::WRAITH_KING, HeroId::PUDGE, 360);
    s.hero(wk)
        .level(15)
        .learn(AbilityId::WRAITHFIRE_BLAST, 4)
        .learn(AbilityId::BONE_GUARD, 4);
    s.disarm_all(&[wk, foe], secs(60.0));
    let ms0 = s.view(foe).move_speed;

    // Cast L4 Wraithfire Blast: 140 impact (103 through 27% MR), 1.8s stun, then 2.0s -20% slow + 2x 59 DoT!
    let mark = s.checkpoint();
    s.hero(wk)
        .cast_on(AbilityId::WRAITHFIRE_BLAST, foe)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(foe, EffectId::WRAITHFIRE_BLAST_DOT, secs(1.5));
    assert!(s.view(foe).is_stunned());
    assert!(s.view(foe).move_speed < ms0);
    assert_eq!(
        s.events_for(wk)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::WRAITHFIRE_BLAST)
            .amounts(),
        vec![103],
        "L4 Wraithfire Blast impact damage"
    );

    // During 1.8s stun, no DoT ticks fire yet.
    let m_stun = s.checkpoint();
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(2.2));
    assert_eq!(
        s.events_for(wk)
            .since(m_stun)
            .damaged(foe)
            .by_ability(AbilityId::WRAITHFIRE_BLAST)
            .total(),
        0,
        "DoT must not tick while 1.8s stun is running"
    );
    assert!(s.view(foe).has_effect(EffectId::WRAITHFIRE_BLAST_DOT));

    // Post-stun 2.0s DoT deals two 1.0s ticks of 59 each.
    let m_dot = s.checkpoint();
    s.wait_for_effect_end(foe, EffectId::WRAITHFIRE_BLAST_DOT, secs(2.5));
    assert_eq!(
        s.events_for(wk)
            .since(m_dot)
            .damaged(foe)
            .by_ability(AbilityId::WRAITHFIRE_BLAST)
            .amounts(),
        vec![59, 59]
    );

    // Spawn 2 Bone Guard skeletons via 4 creep kills -> casting Wraithfire Blast buffs skeletons (+25 AS, +MS).
    for i in 0..4 {
        let c = s.spawn_demo_melee_creep(
            wk,
            Team::Dire,
            ARENA_WEST + Vec2::from_ints(120 + i * 20, 120),
        );
        s.kill_unit_attributed(wk, c);
        s.wait_for_unit_gone(c, secs(1.0));
    }
    s.hero(wk)
        .cast(AbilityId::BONE_GUARD)
        .until_cast_within(secs(1.0));
    let skels = s.find_units(wk, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::BONE_GUARD))
    });
    assert_eq!(skels.len(), 2);
    let skel_as0 = exact_attack_speed(s.unit_view(skels[0]).as_view());
    let skel_ms0 = s.unit_view(skels[0]).move_speed;

    // Learn L10L (+2s DoT duration -> 4s) and L15R (+0.4s stun -> 2.2s) and cast Wraithfire Blast!
    s.hero(wk)
        .talent(TalentSlot(0))
        .talent(TalentSlot(3))
        .refresh_hero(true, true);
    s.hero(wk)
        .cast_on(AbilityId::WRAITHFIRE_BLAST, foe)
        .until_cast_within(secs(1.0));
    s.wait_for_unit_effect(
        skels[0],
        EffectId::WRAITHFIRE_BLAST_SKELETON_BUFF,
        secs(1.0),
    );
    s.wait_for_effect(foe, EffectId::WRAITHFIRE_BLAST_DOT, secs(2.0));
    assert_eq!(
        exact_attack_speed(s.unit_view(skels[0]).as_view()),
        skel_as0 + Fixed::from_int(25)
    );
    assert!(s.unit_view(skels[0]).move_speed > skel_ms0);
    // Verify L15R (+0.4s stun -> 2.2s) + L10L (+2s DoT -> 4s) -> total WRAITHFIRE_BLAST_DOT > 5.8s!
    let total_dot = s
        .view(foe)
        .effect_duration(EffectId::WRAITHFIRE_BLAST_DOT)
        .expect("talented Wraithfire Blast duration");
    assert!(
        total_dot >= secs(5.8),
        "L10L+L15R Wraithfire Blast total duration ~6.2s, got {total_dot:?}"
    );

    // Linken's Sphere blocks Wraithfire Blast on impact.
    s.strong_dispel_debuffs(foe);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(wk).refresh_hero(true, true);
    s.hero(wk)
        .cast_on(AbilityId::WRAITHFIRE_BLAST, foe)
        .until_cast_within(secs(1.0));
    s.wait_for_no_projectiles(wk, secs(1.5));
    assert!(!s.view(foe).has_effect(EffectId::WRAITHFIRE_BLAST_DOT));
}

#[test]
fn bone_guard_charges_break_skeleton_reincarnation_invis_and_l20_min_spawn() {
    let (mut s, [wk, foe, lion]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WRAITH_KING)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::BONE_GUARD, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[wk, foe, lion], secs(60.0));
    assert_eq!(
        s.view(wk).effect_stacks(EffectId::BONE_GUARD).unwrap_or(0),
        0
    );

    // 1 creep kill = 0.5 charge (0 full); 2nd creep kill = 1 charge; enemy hero kill = +2 (total 3).
    let c1 = s.spawn_demo_melee_creep(wk, Team::Dire, ARENA_WEST + Vec2::from_ints(120, 0));
    let c2 = s.spawn_demo_melee_creep(wk, Team::Dire, ARENA_WEST + Vec2::from_ints(140, 0));
    s.kill_unit_attributed(wk, c1);
    s.wait_for_unit_gone(c1, secs(1.0));
    assert_eq!(
        s.view(wk).effect_stacks(EffectId::BONE_GUARD).unwrap_or(0),
        0
    );
    s.kill_unit_attributed(wk, c2);
    s.wait_for_unit_gone(c2, secs(1.0));
    assert_eq!(s.view(wk).effect_stacks(EffectId::BONE_GUARD), Some(1));
    s.kill_attributed(wk, lion);
    s.wait_for_death(lion, secs(1.0));
    assert_eq!(s.view(wk).effect_stacks(EffectId::BONE_GUARD), Some(3));

    // While Broken, creep kills grant 0 charges.
    s.apply_silver_edge_break(wk);
    s.disarm_all(&[wk, foe], secs(60.0));
    for dx in [120, 140] {
        let c = s.spawn_demo_melee_creep(wk, Team::Dire, ARENA_WEST + Vec2::from_ints(dx, 0));
        s.kill_unit_attributed(wk, c);
        s.wait_for_unit_gone(c, secs(1.0));
    }
    assert_eq!(s.view(wk).effect_stacks(EffectId::BONE_GUARD), Some(3));

    // Cast Bone Guard consumes 3 charges, spawns 3 skeletons (+15 dmg = 44), each reincarnates ONCE after 3.0s!
    s.hero(wk)
        .cast(AbilityId::BONE_GUARD)
        .until_cast_within(secs(1.0));
    assert_eq!(
        s.view(wk).effect_stacks(EffectId::BONE_GUARD).unwrap_or(0),
        0
    );
    let skels = s.find_units(wk, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::BONE_GUARD))
    });
    assert_eq!(skels.len(), 3);
    let skel = skels[0];
    assert_eq!(s.unit_view(skel).attack_damage_min, 29 + 15);

    // First death -> 3.0s reincarnation (out_of_game + invulnerable), then rises at full HP.
    s.deal_damage_unit(foe, skel, 5000, DamageKind::Pure);
    assert!(s.unit_view(skel).is_out_of_game());
    assert!(s.unit_view(skel).is_invulnerable());
    s.wait_until(secs(3.5), "skeleton reincarnates", |srv| {
        !srv.unit_view(skel).is_out_of_game()
    });
    assert_eq!(s.unit_view(skel).hp, s.unit_view(skel).max_hp);

    // Second death is permanent.
    s.deal_damage_unit(foe, skel, 5000, DamageKind::Pure);
    s.wait_for_unit_gone(skel, secs(1.0));

    // At 0 charges without L20L, cast spawns 0 new skeletons; with L20L (slot 4), casting at 0 charges spawns 5 skeletons.
    let before_zero = s
        .find_units(wk, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::BONE_GUARD))
        })
        .len();
    s.hero(wk).refresh_hero(true, true);
    let _ = s.hero(wk).try_cast(AbilityId::BONE_GUARD);
    s.advance(secs(0.3));
    assert_eq!(
        s.find_units(wk, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::BONE_GUARD))
        })
        .len(),
        before_zero
    );
    s.hero(wk).talent(TalentSlot(4));
    s.hero(wk)
        .cast(AbilityId::BONE_GUARD)
        .until_cast_within(secs(1.0));
    assert_eq!(
        s.find_units(wk, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::BONE_GUARD))
        })
        .len(),
        before_zero + 5
    );

    // Idle Bone Guard skeletons do NOT acquire an invisible hero in fog until revealed.
    let (mut sf, [wkf, svenf]) = TestServer::arena_duel_fog(HeroId::WRAITH_KING, HeroId::SVEN, 350);
    sf.hero(wkf)
        .level(20)
        .learn(AbilityId::BONE_GUARD, 4)
        .talent(TalentSlot(4));
    sf.hero(svenf).item("item_invis_sword");
    sf.disarm_all(&[wkf, svenf], secs(30.0));
    sf.hero(svenf)
        .use_item("item_invis_sword")
        .until_cast_within(secs(1.0));
    sf.wait_until(secs(1.0), "Sven invisible", |srv| {
        srv.view(svenf).is_invisible()
    });
    let m_invis = sf.checkpoint();
    sf.hero(wkf)
        .cast(AbilityId::BONE_GUARD)
        .until_cast_within(secs(1.0));
    sf.advance(secs(1.5));
    assert_eq!(
        sf.events_for(svenf).since(m_invis).damaged(svenf).total(),
        0,
        "idle skeletons must not attack invisible hero"
    );
    // Break Sven's invis via Dust of Appearance -> skeletons acquire and damage Sven!
    sf.hero(wkf)
        .item(ItemId::DUST_OF_APPEARANCE)
        .use_item(ItemId::DUST_OF_APPEARANCE)
        .until_cast_within(secs(1.0));
    sf.wait_until(secs(3.0), "skeletons acquire revealed Sven", |srv| {
        srv.events_for(wkf).since(m_invis).damaged(svenf).total() > 0
    });
}

#[test]
fn mortal_strike_cooldown_crit_shard_pure_curse_lifesteal_and_l25_talent() {
    let (mut s, [wk, foe]) = TestServer::arena_duel_facing(HeroId::WRAITH_KING, HeroId::PUDGE, 150);
    s.hero(wk)
        .level(25)
        .learn(AbilityId::MORTAL_STRIKE, 4)
        .shard();
    s.disarm_all(&[foe], secs(30.0));
    s.hero(wk).set_pools(25, 100);

    // 1. Off-CD Mortal Strike guarantees 280% crit (>= 220 dmg), 5.0s CD, applies 3.0s Shard curse.
    let m1 = s.checkpoint();
    s.hero(wk).attack(foe).until_hit_within(secs(2.0));
    s.hero(wk).stop();
    let crit_dealt = s.events_for(wk).since(m1).damaged(foe).total();
    assert!(
        crit_dealt >= 220,
        "expected L4 Mortal Strike crit >= 220, got {crit_dealt}"
    );
    let cd = s
        .view(wk)
        .ability_cooldown_remaining(AbilityId::MORTAL_STRIKE);
    assert!(
        cd >= secs(4.7) && cd <= secs(5.1),
        "L4 Mortal Strike CD = 5s, got {cd:?}"
    );
    assert!(s.view(foe).has_effect(EffectId::MORTAL_STRIKE_CURSE));

    // 2. While on CD, follow-up attack is a plain 100% hit.
    let m2 = s.checkpoint();
    s.hero(wk).attack(foe).until_hit_within(secs(2.0));
    s.hero(wk).stop();
    let plain_dealt = s.events_for(wk).since(m2).damaged(foe).total();
    assert!(
        plain_dealt * 2 < crit_dealt,
        "on-CD hit must not crit ({plain_dealt} vs {crit_dealt})"
    );

    // 3. After 3.0s, Shard curse pops for 75% of initial crit as Pure damage & heals WK via lifesteal!
    s.hero(wk).set_pools(25, 100);
    let wk_hp0 = s.view(wk).hp;
    let m3 = s.checkpoint();
    s.wait_for_effect_end(foe, EffectId::MORTAL_STRIKE_CURSE, secs(3.5));
    let curse_dmg = s.events_for(wk).since(m3).damaged(foe).total();
    assert!(
        (curse_dmg - crit_dealt * 75 / 100).abs() <= 5,
        "Shard curse pops for 75% of {crit_dealt} as Pure, got {curse_dmg}"
    );
    assert!(
        s.view(wk).hp > wk_hp0 + 30,
        "Shard curse heals WK via Vampiric Spirit lifesteal"
    );

    // 4. L25R (slot 7: -2s Mortal Strike CD -> 3.0s).
    s.hero(wk).talent(TalentSlot(7)).refresh_hero(true, true);
    s.hero(wk).attack(foe).until_hit_within(secs(2.0));
    s.hero(wk).stop();
    let cd_tal = s
        .view(wk)
        .ability_cooldown_remaining(AbilityId::MORTAL_STRIKE);
    assert!(
        cd_tal >= secs(2.7) && cd_tal <= secs(3.1),
        "L25R CD = 3s, got {cd_tal:?}"
    );
}

#[test]
fn vampiric_spirit_lifesteal_wraith_delay_scepter_ally_aura_and_break() {
    // 1. Fresh L1 WK has innate VAMPIRIC_SPIRIT (survives ResetHero); lethal triggers Wraith Delay.
    let (mut s, [wk, foe]) = TestServer::arena_duel_facing(HeroId::WRAITH_KING, HeroId::PUDGE, 200);
    assert_eq!(
        s.view(wk).ability_level(AbilityId::VAMPIRIC_SPIRIT),
        Some(1)
    );
    s.hero(wk).reset_hero();
    assert_eq!(
        s.view(wk).ability_level(AbilityId::VAMPIRIC_SPIRIT),
        Some(1)
    );

    s.hero(wk).at(ARENA_WEST).level(12).talent(TalentSlot(1)); // L10R +8% lifesteal
    s.disarm_all(&[wk, foe], secs(30.0));
    let base_as = exact_attack_speed(s.view(wk).as_view());

    s.hero(wk).set_pools(10, 100);
    s.hit_with_dagon(foe, wk);
    assert!(s.is_alive(wk), "WK survives fatal damage in Wraith Delay");
    assert_eq!(s.view(wk).hp, 1);
    assert!(s.view(wk).has_effect(EffectId::WRAITH_DELAY));
    assert_eq!(
        exact_attack_speed(s.view(wk).as_view()),
        base_as + Fixed::from_int(55)
    );
    assert!(s.view(wk).is_phased());

    // Extra fatal hits during Wraith Delay keep WK at 1 HP; expiry kills credited to original killer.
    s.deal_damage(foe, wk, 5_000, DamageKind::Pure);
    assert!(s.is_alive(wk));
    assert_eq!(s.view(wk).hp, 1);
    s.wait_for_death(wk, secs(6.0));
    assert_eq!(s.player(foe).kills, 1);

    // 2. Scepter ally aura AND Break (Build 6997: Break disables lifesteal only, NOT Wraith Delay!).
    let (mut s2, [wk2, foe2, ally2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WRAITH_KING)
                .at(ARENA_WEST)
                .level(12)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let ally_as0 = exact_attack_speed(s2.view(ally2).as_view());
    s2.apply_silver_edge_break(wk2);
    s2.disarm_all(&[wk2, foe2, ally2], secs(30.0));
    assert!(s2.view(wk2).is_broken());

    s2.deal_damage(foe2, ally2, 10_000, DamageKind::Pure);
    assert!(s2.is_alive(ally2) && s2.view(ally2).has_effect(EffectId::WRAITH_DELAY));
    assert_eq!(
        exact_attack_speed(s2.view(ally2).as_view()),
        ally_as0 + Fixed::from_int(55)
    );
    s2.deal_damage(foe2, wk2, 10_000, DamageKind::Pure);
    assert!(
        s2.is_alive(wk2) && s2.view(wk2).has_effect(EffectId::WRAITH_DELAY),
        "Broken WK still enters Wraith Delay on fatal damage"
    );
}

#[test]
fn reincarnation_passive_self_cast_slow_skeletons_aegis_priority_scepter_and_l25_blast() {
    let (mut s, [wk, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WRAITH_KING)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::WRAITHFIRE_BLAST, 4)
                .learn(AbilityId::BONE_GUARD, 4)
                .learn(AbilityId::MORTAL_STRIKE, 4)
                .learn(AbilityId::REINCARNATION, 3)
                .talent(TalentSlot(6)) // L25L Reincarnation casts Wraithfire Blast
                .scepter()
                .item(ItemId::AEGIS),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(25)
                .item(ItemId::MAGIC_STICK),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-250, 0)),
        ])
        .build();
    s.disarm_all(&[wk, foe, ally], secs(60.0));

    // 1. Passive Reincarnation triggers BEFORE Aegis, slows foe, spawns 4 skeletons, fires L25 Blast!
    s.deal_damage(foe, wk, 10_000, DamageKind::Pure);
    assert!(!s.is_alive(wk), "WK reincarnating off the map");
    assert_eq!(s.player(wk).deaths, 0, "Reincarnation is not a death");
    assert!(s.view(foe).has_effect(EffectId::REINCARNATE_SLOW));
    assert_eq!(
        s.find_units(wk, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::BONE_GUARD))
        })
        .len(),
        4
    );
    s.wait_for_effect(foe, EffectId::WRAITHFIRE_BLAST_DOT, secs(1.0));
    assert!(
        s.view(foe).is_stunned(),
        "L25L Reincarnation Wraithfire Blast stuns foe"
    );

    s.wait_for_respawn(wk, secs(3.5));
    assert_eq!(s.view(wk).hp, s.view(wk).max_hp);
    assert!(
        s.view(wk).has_item(ItemId::AEGIS),
        "Aegis preserved when Reincarnation triggers"
    );
    // Scepter cuts L3 Reincarnation CD from 120s to 110s.
    let cd = s
        .view(wk)
        .ability_cooldown_remaining(AbilityId::REINCARNATION);
    assert!(
        cd >= secs(105.0) && cd <= secs(110.1),
        "Scepter L3 Reincarnation CD = 110s, got {cd:?}"
    );

    // 2. Active self-cast Reincarnation: rejects targeting another ally, charges enemy Magic Stick!
    s.hero(wk).refresh_hero(true, true);
    s.strong_dispel_debuffs(foe);
    s.hero(wk)
        .try_cast_on(AbilityId::REINCARNATION, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
    let stick_before = s.view(foe).item(ItemId::MAGIC_STICK).charges;
    s.hero(wk)
        .cast_on(AbilityId::REINCARNATION, wk)
        .until_cast_within(secs(1.0));
    assert!(s.view(foe).has_effect(EffectId::REINCARNATE_SLOW));
    assert_eq!(
        s.view(foe).item(ItemId::MAGIC_STICK).charges,
        stick_before.map(|c| c + 1),
        "self-cast Reincarnation charges nearby enemy Magic Stick"
    );
}

#[test]
fn wraith_king_wraith_delay_reduces_respawn_timer_by_wraith_duration() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let measure_respawn = |hero: HeroId| -> std::time::Duration {
        let (mut s, [victim, lina]) = TestServer::arena_duel_at(hero, HeroId::LINA, 300);
        s.hero(victim).level(10).set_pools(1, 100);
        s.hero(lina)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1)
            .cast_on(AbilityId::LAGUNA_BLADE, victim);
        s.wait_until(secs(6.0), "victim enters respawn", |s| {
            s.player(victim).respawn_remaining() > secs(0.0)
        });
        s.player(victim).respawn_remaining()
    };
    let plain = measure_respawn(HeroId::AXE);
    let wk = measure_respawn(HeroId::WRAITH_KING);
    assert!(wk + secs(3.0) <= plain, "plain={plain:?}, wk={wk:?}");
}

#[test]
fn wraith_king_shard_reincarnation_skips_skeletons_when_bone_guard_is_unlearned() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [wk, axe]) = TestServer::arena_duel_at(HeroId::WRAITH_KING, HeroId::AXE, 1200);
    let _ = axe;
    s.hero(wk)
        .level(6)
        .shard()
        .skills(&[(AbilityId::REINCARNATION, 1)])
        .at(ARENA_WEST)
        .stop();
    let count_rad = |s: &bota_testkit::TestServer| {
        s.view_of(wk)
            .units
            .iter()
            .filter(|u| {
                u.team == Team::Radiant && !matches!(u.kind, UnitKind::Hero | UnitKind::Courier)
            })
            .count()
    };
    let before = count_rad(&s);
    s.hero(wk).cast(AbilityId::REINCARNATION).until_cast();
    s.advance(secs(1.0));
    assert_eq!(count_rad(&s).saturating_sub(before), 0);
}

#[test]
fn wraith_king_wraithfire_blast_dot_and_slow_start_after_stun_ends() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [wk, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::WRAITH_KING)
                .at(ARENA)
                .level(8)
                .learn(Ab::WRAITHFIRE_BLAST, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
        ])
        .build();
    s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, axe).until_cast();
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.5));
    s.wait_for_status_end(axe, StatusFlags::STUNNED, secs(2.5));
    s.advance(secs(1.83));
    assert!(
        s.view(axe).has_effect(Ef::WRAITHFIRE_BLAST_DOT),
        "2.0s DoT still active 1.83s after stun ends"
    );
    s.advance(ms(350));
    assert!(!s.view(axe).has_effect(Ef::WRAITHFIRE_BLAST_DOT));
}
