//! Protocol-only causal E2E tests for Undying (`npc_dota_hero_undying`).

use bota_core::{QUARTERS_A_PIP, exact_attack_speed};
use bota_proto::{
    AbilityId, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId,
    SlotId, TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn undying_spawn_stats_and_ceaseless_dirge_respawn_ignores_break_cdr_and_refresh() {
    let (mut s, [u, foe]) = TestServer::arena_duel_facing(HeroId::UNDYING, HeroId::PUDGE, 400);
    {
        let st = s.view(u);
        assert_eq!(st.attributes.strength, Fixed::from_int(22));
        assert_eq!(st.attributes.agility, Fixed::from_int(13));
        assert_eq!(st.attributes.intelligence, Fixed::from_int(27));
        assert_eq!(st.ability_level(AbilityId::CEASELESS_DIRGE), Some(1));
    }

    // L15 Undying with Octarine Core + Refresher Orb: Ceaseless Dirge triggers through Break,
    // sets 2.0s respawn and full 480s cooldown (ignoring CDR), and cannot be refreshed.
    s.hero(u)
        .level(15)
        .item(ItemId::OCTARINE_CORE)
        .item("item_refresher");
    s.apply_silver_edge_break(u);
    assert!(s.view(u).is_broken());

    s.deal_damage(foe, u, 50_000, DamageKind::Pure);
    s.wait_for_death(u, secs(1.0));

    let respawn_left = s.player(u).respawn_remaining();
    assert!(
        respawn_left >= secs(1.85) && respawn_left <= secs(2.05),
        "Ceaseless Dirge respawn delay must be 2.0s, got {respawn_left:?}"
    );

    s.wait_for_respawn(u, secs(2.2));
    assert!(s.view(u).has_effect(EffectId::CEASELESS_DIRGE_BUFF));
    let cd_after = s
        .view(u)
        .ability_cooldown_remaining(AbilityId::CEASELESS_DIRGE);
    assert!(
        cd_after >= secs(476.0) && cd_after <= secs(480.0),
        "Octarine Core must not reduce Ceaseless Dirge 480s cooldown, got {cd_after:?}"
    );

    // Refresher Orb must not refresh Ceaseless Dirge.
    s.hero(u)
        .use_item("item_refresher")
        .until_cast_within(secs(1.0));
    let cd_after_refresh = s
        .view(u)
        .ability_cooldown_remaining(AbilityId::CEASELESS_DIRGE);
    assert!(
        cd_after_refresh >= secs(475.0),
        "Refresher Orb must not reset Ceaseless Dirge cooldown, got {cd_after_refresh:?}"
    );

    // Buff expires after 2.0s.
    s.wait_for_effect_end(u, EffectId::CEASELESS_DIRGE_BUFF, secs(2.5));

    // Dying again while Ceaseless Dirge is on cooldown uses normal L15 respawn and grants no buff.
    s.deal_damage(foe, u, 50_000, DamageKind::Pure);
    s.wait_for_death(u, secs(1.0));
    assert!(
        s.player(u).respawn_remaining() > secs(10.0),
        "second death on CD must take normal L15 respawn"
    );
    s.wait_for_respawn(u, secs(65.0));
    assert!(!s.view(u).has_effect(EffectId::CEASELESS_DIRGE_BUFF));
}

#[test]
fn decay_str_steal_creep_double_damage_scepter_str_floor_and_independent_clocks() {
    let (mut s, [u, foe]) = TestServer::arena_duel_facing(HeroId::UNDYING, HeroId::PUDGE, 300);
    s.hero(u).level(7).learn(AbilityId::DECAY, 4);
    s.disarm_all(&[u, foe], secs(120.0));
    let foe_pos = s.view(foe).pos;
    let creep = s.spawn_demo_melee_creep(u, Team::Dire, foe_pos);

    let u_str0 = s.view(u).attributes.strength;
    let foe_str0 = s.view(foe).attributes.strength;
    let mark = s.checkpoint();

    s.hero(u)
        .cast_on(AbilityId::DECAY, foe_pos)
        .until_cast_within(secs(1.5));

    assert!(s.view(foe).has_effect(EffectId::DECAY_DEBUFF));
    assert!(s.view(u).has_effect(EffectId::DECAY_BUFF));
    assert_eq!(s.view(u).attributes.strength, u_str0 + Fixed::from_int(4));
    assert_eq!(
        s.view(foe).attributes.strength,
        foe_str0 - Fixed::from_int(4)
    );
    let hero_dmg = s
        .events_for(u)
        .since(mark)
        .damaged(foe)
        .by_ability(AbilityId::DECAY)
        .total();
    let creep_dmg = s
        .events_for(u)
        .since(mark)
        .damaged_unit(creep.id())
        .by_ability(AbilityId::DECAY)
        .total();
    assert!(
        creep_dmg > hero_dmg,
        "Decay deals 2x base damage to creeps ({creep_dmg} vs {hero_dmg})"
    );

    // Scepter steals 8 STR per hero hit (total 4 + 8 = 12).
    s.hero(u).scepter().refresh_hero(true, true);
    s.hero(u)
        .cast_on(AbilityId::DECAY, foe_pos)
        .until_cast_within(secs(1.5));
    assert_eq!(s.view(u).attributes.strength, u_str0 + Fixed::from_int(12));
    assert_eq!(
        s.view(foe).attributes.strength,
        foe_str0 - Fixed::from_int(12)
    );

    // Repeated Scepter Decays clamp victim STR at 1.0 (max_hp = 220) while Undying gets full 44 STR.
    for _ in 0..4 {
        s.hero(foe).refresh_hero(false, true);
        s.hero(u).refresh_hero(true, true);
        s.hero(u)
            .cast_on(AbilityId::DECAY, foe_pos)
            .until_cast_within(secs(1.5));
    }
    assert_eq!(s.view(foe).attributes.strength, Fixed::ONE);
    assert_eq!(s.view(foe).max_hp, 220);
    assert_eq!(s.view(u).attributes.strength, u_str0 + Fixed::from_int(44));

    // Each Decay steal expires on its own 35s clock.
    let (mut s2, [u2, foe2]) = TestServer::arena_duel_facing(HeroId::UNDYING, HeroId::PUDGE, 300);
    s2.hero(u2).level(7).learn(AbilityId::DECAY, 4);
    for seat in [u2, foe2] {
        s2.hero(seat)
            .control(seat, ControlKind::Disarm, secs(65.0))
            .control(seat, ControlKind::Root, secs(65.0));
    }
    let u2_str0 = s2.view(u2).attributes.strength;
    let foe2_str0 = s2.view(foe2).attributes.strength;
    let foe2_pos = s2.view(foe2).pos;

    s2.hero(u2)
        .cast_on(AbilityId::DECAY, foe2_pos)
        .until_cast_within(secs(1.5));
    s2.advance(secs(20.0));
    s2.hero(u2)
        .cast_on(AbilityId::DECAY, foe2_pos)
        .until_cast_within(secs(1.5));

    assert_eq!(
        s2.view(u2).attributes.strength,
        u2_str0 + Fixed::from_int(8)
    );
    assert_eq!(
        s2.view(foe2).attributes.strength,
        foe2_str0 - Fixed::from_int(8)
    );
    assert_eq!(s2.view(u2).effect_stacks(EffectId::DECAY_BUFF), Some(8));
    assert_eq!(s2.view(foe2).effect_stacks(EffectId::DECAY_DEBUFF), Some(8));
    assert!(s2.view(u2).effect_remaining(EffectId::DECAY_BUFF).unwrap() > secs(30.0));

    s2.advance(secs(16.0));
    assert_eq!(
        s2.view(u2).attributes.strength,
        u2_str0 + Fixed::from_int(4),
        "first Decay expires at 35s"
    );
    assert_eq!(
        s2.view(foe2).attributes.strength,
        foe2_str0 - Fixed::from_int(4)
    );
    assert_eq!(s2.view(u2).effect_stacks(EffectId::DECAY_BUFF), Some(4));
    assert_eq!(s2.view(foe2).effect_stacks(EffectId::DECAY_DEBUFF), Some(4));

    s2.advance(secs(20.0));
    assert_eq!(s2.view(u2).attributes.strength, u2_str0);
    assert_eq!(s2.view(foe2).attributes.strength, foe2_str0);
    assert!(!s2.view(u2).has_effect(EffectId::DECAY_BUFF));
    assert!(!s2.view(foe2).has_effect(EffectId::DECAY_DEBUFF));
}

#[test]
fn soul_rip_enemy_nuke_bkb_ally_heal_and_tombstone_pip_heal() {
    let (mut s, [u, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SOUL_RIP, 4)
                .learn(AbilityId::TOMBSTONE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-120, 0)),
        ])
        .build();
    s.disarm_all(&[u, foe, ally], secs(60.0));
    s.hero(foe).hold();

    // Spawn all 4 Dire creeps FIRST (so none is briefly Radiant next to a 10-HP Dire creep), then damage all 4.
    let mut creeps = Vec::new();
    for i in 0..4 {
        let c = s.spawn_demo_melee_creep(
            u,
            Team::Dire,
            ARENA_WEST + Vec2::from_ints(120 + i * 20, 120),
        );
        creeps.push(c);
    }
    for &c in &creeps {
        s.deal_damage_unit(u, c, 540, DamageKind::Pure);
    }

    // Cast Soul Rip on enemy hero: deals 4 * 50 = 200 Magical damage, spares low-HP creeps at 1 HP.
    let mark = s.checkpoint();
    s.hero(u)
        .cast_on(AbilityId::SOUL_RIP, foe)
        .until_cast_within(secs(1.5));
    let dmg = s
        .events_for(u)
        .since(mark)
        .damaged(foe)
        .by_ability(AbilityId::SOUL_RIP)
        .total();
    assert!(
        dmg > 100,
        "Soul Rip should deal > 100 post-MR damage, got {dmg}"
    );
    for &c in &creeps {
        assert_eq!(s.unit_view(c).hp, 1, "Soul Rip HP removal is non-lethal");
    }

    // 7.42 BKB: Soul Rip still deals Magical damage through BKB.
    s.activate_bkb(foe);
    s.hero(u).refresh_hero(true, true);
    let mark_bkb = s.checkpoint();
    s.hero(u)
        .cast_on(AbilityId::SOUL_RIP, foe)
        .until_cast_within(secs(1.5));
    let bkb_dmg = s
        .events_for(u)
        .since(mark_bkb)
        .damaged(foe)
        .by_ability(AbilityId::SOUL_RIP)
        .total();
    assert!(bkb_dmg > 0, "Soul Rip deals Magical damage through BKB");

    // Heal wounded allied hero (counts 4 creeps + 1 enemy hero = 5 * 50 = 250 HP).
    s.hero(ally).set_pools(20, 100);
    s.hero(u).refresh_hero(true, true);
    let ally_hp0 = s.view(ally).hp;
    s.hero(u)
        .cast_on(AbilityId::SOUL_RIP, ally)
        .until_cast_within(secs(1.5));
    assert!(
        s.view(ally).hp >= ally_hp0 + 250,
        "Soul Rip heals ally by 5 * 50 = 250"
    );

    // Heal damaged allied Tombstone by 4 pips (16 pip quarters) in an isolated arena without stray creeps.
    let (mut st, [ut, foet]) = TestServer::arena_duel_facing(HeroId::UNDYING, HeroId::PUDGE, 300);
    st.hero(ut)
        .level(7)
        .learn(AbilityId::SOUL_RIP, 4)
        .learn(AbilityId::TOMBSTONE, 4);
    st.disarm_all(&[ut], secs(60.0));
    let tomb_pos = ARENA_WEST + Vec2::from_ints(50, -50);
    st.hero(ut)
        .cast_on(AbilityId::TOMBSTONE, tomb_pos)
        .until_cast_within(secs(1.5));
    let tomb = st.require_unit(ut, |v| {
        v.kind == UnitKind::WardCombat
            && v.summoned_by == Some(Inflictor::Ability(AbilityId::TOMBSTONE))
    });
    // Damage Tombstone down by 3 pips using foe attacks (leaves it alive to be healed).
    st.hero(foet).at(tomb_pos + Vec2::from_ints(90, 0));
    let start_tomb_hp = st.unit_view(tomb).hp;
    for _ in 0..3 {
        st.hero(foet).attack(tomb).until_hit_within(secs(2.5));
        st.hero(foet).stop();
    }
    st.hero(foet).control(foet, ControlKind::Disarm, secs(30.0));
    let damaged_tomb_hp = st.unit_view(tomb).hp;
    assert!(damaged_tomb_hp < start_tomb_hp);

    st.hero(ut).refresh_hero(true, true);
    st.hero(ut)
        .cast_on(AbilityId::SOUL_RIP, tomb)
        .until_cast_within(secs(1.5));
    assert_eq!(
        st.unit_view(tomb).hp,
        (damaged_tomb_hp + 4 * QUARTERS_A_PIP).min(start_tomb_hp),
        "Soul Rip heals Tombstone by up to 4 pips"
    );
}

#[test]
fn tombstone_deathlust_zombies_shard_no_bunker_and_l25_death_talent() {
    let (mut s, [u, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::TOMBSTONE, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();

    // Disarm all heroes so nobody kills Tombstone/zombies during the spawn & Deathlust checks.
    s.disarm_all(&[foe], secs(60.0));
    s.disarm_all(&[u, ally], secs(60.0));

    // 7.42: Tombstone Shard ally-bunker removed -> unit-targeting an ally is rejected.
    s.hero(u)
        .try_cast_on(AbilityId::TOMBSTONE, ally)
        .expect_any_rejected();
    assert!(bota_core::effect_def(EffectId(399)).is_none());

    s.hero(u)
        .cast_on(AbilityId::TOMBSTONE, ARENA_WEST + Vec2::from_ints(120, 0))
        .until_cast_within(secs(1.5));
    assert!(!s.view(ally).is_out_of_game());

    s.wait_until(secs(2.0), "Tombstone spawns first Zombie", |srv| {
        srv.view_of(u).units.iter().any(|v| {
            v.team == Team::Radiant
                && v.kind != UnitKind::WardCombat
                && v.summoned_by == Some(Inflictor::Ability(AbilityId::UNDYING_BITE))
        })
    });
    let zombie_id = s
        .view_of(u)
        .units
        .iter()
        .find(|v| {
            v.team == Team::Radiant
                && v.kind != UnitKind::WardCombat
                && v.summoned_by == Some(Inflictor::Ability(AbilityId::UNDYING_BITE))
        })
        .expect("spawned tombstone zombie")
        .id;

    // After 2.8s at L4, Tombstone spawns a second Zombie wave (while foe is not BKB'd).
    s.wait_until(secs(3.2), "second tombstone zombie wave", |srv| {
        srv.view_of(u)
            .units
            .iter()
            .filter(|v| {
                v.team == Team::Radiant
                    && v.kind != UnitKind::WardCombat
                    && v.summoned_by == Some(Inflictor::Ability(AbilityId::UNDYING_BITE))
            })
            .count()
            >= 2
    });

    // Put foe under BKB and below 40% HP: existing Zombies gain Deathlust frenzy (+180 AS) and slow pierces BKB.
    s.activate_bkb(foe);
    s.hero(foe).set_pools(15, 100);
    let foe_ms_bkb = s.view(foe).move_speed;
    s.wait_until(
        secs(3.0),
        "Zombie triggers Deathlust frenzy on low-HP BKB target",
        |srv| {
            srv.view_of(u)
                .unit(zombie_id)
                .is_some_and(|z| z.has_effect(EffectId::TOMBSTONE_ZOMBIE_DEATHLUST))
        },
    );
    assert!(s.view(foe).has_effect(EffectId::TOMBSTONE_ZOMBIE_DEATHLUST));
    assert!(
        s.view(foe).move_speed < foe_ms_bkb,
        "Deathlust slow must pierce BKB"
    );
    let zombie_view = s.view_of(u).unit(zombie_id).expect("zombie alive");
    assert!(zombie_view.has_effect(EffectId::TOMBSTONE_ZOMBIE_DEATHLUST));
    assert_eq!(
        exact_attack_speed(zombie_view.as_view()),
        Fixed::from_int(180)
    );

    // L25 Left Talent (slot 6: Tombstone on Death) spawns a Tombstone when Undying dies.
    s.hero(u).level(25).talent(TalentSlot(6));
    let tombs_before = s
        .find_units(u, |v| {
            v.kind == UnitKind::WardCombat
                && v.summoned_by == Some(Inflictor::Ability(AbilityId::TOMBSTONE))
        })
        .len();
    s.deal_damage(foe, u, 50_000, DamageKind::Pure);
    s.wait_for_death(u, secs(1.0));
    let tombs_after = s
        .find_units(u, |v| {
            v.kind == UnitKind::WardCombat
                && v.summoned_by == Some(Inflictor::Ability(AbilityId::TOMBSTONE))
        })
        .len();
    assert_eq!(tombs_after, tombs_before + 1);
}

#[test]
fn undying_bite_unlocks_with_shard_strong_dispels_and_blocked_by_linkens() {
    let (mut s, [u, foe]) = TestServer::builder()
        .arena_defaults()
        .at_game_time(15 * 60)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .level(7)
                .gold(2000),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();

    let bite_def = bota_core::ability_def(AbilityId::UNDYING_BITE).unwrap();
    assert!(bite_def.granted_by_shard && !bite_def.hidden);
    assert!(!s.view(u).ability_bar().contains(&AbilityId::UNDYING_BITE));

    // Purchase Aghanim's Shard via real shop order at fountain, then return to arena.
    let fountain =
        bota_core::fountain_landing_aim(bota_core::map_of(bota_core::DOTA_ID), Team::Radiant);
    s.hero(u)
        .at(fountain)
        .buy("item_aghanims_shard")
        .at(ARENA_WEST)
        .face_toward(foe);
    assert_eq!(s.view(u).ability_level(AbilityId::UNDYING_BITE), Some(1));
    assert!(s.view(u).ability_bar().contains(&AbilityId::UNDYING_BITE));

    s.disarm_all(&[u, foe], secs(30.0));
    let pos0 = s.view(u).pos;
    let hp0 = s.view(foe).hp;
    let dmg0 = s.view(foe).attack_damage_min;
    let ms0 = s.view(foe).move_speed;

    s.hero(u)
        .cast_on(AbilityId::UNDYING_BITE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::UNDYING_BITE, secs(1.0));
    assert!(s.view(u).pos.x > pos0.x);
    assert!(s.view(foe).hp < hp0);
    assert!(s.view(foe).move_speed < ms0);
    assert!(s.view(foe).attack_damage_min < dmg0);

    // Strong dispel removes Undying Bite.
    s.strong_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::UNDYING_BITE));

    // Linken's Sphere blocks Undying Bite at cast time.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(u).at(ARENA_WEST).refresh_hero(true, true);
    let mark = s.checkpoint();
    s.hero(u)
        .cast_on(AbilityId::UNDYING_BITE, foe)
        .until_cast_within(secs(1.5));
    s.advance(secs(0.3));
    assert_eq!(
        s.events_for(u)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::UNDYING_BITE)
            .total(),
        0,
        "Linken's Sphere must block Undying Bite"
    );
    assert!(!s.view(foe).has_effect(EffectId::UNDYING_BITE));
}

#[test]
fn flesh_golem_strength_plague_zombie_basic_dispel_and_l25_talent() {
    let (mut s, [u, foe]) = TestServer::arena_duel_facing(HeroId::UNDYING, HeroId::PUDGE, 130);
    s.hero(u).level(18).learn(AbilityId::FLESH_GOLEM, 3);
    s.disarm_all(&[foe], secs(30.0));
    let str0 = s.view(u).attributes.strength;
    let ms0 = s.view(u).move_speed;

    s.hero(u)
        .cast(AbilityId::FLESH_GOLEM)
        .until_cast_within(secs(1.0));
    assert!(s.view(u).has_effect(EffectId::FLESH_GOLEM));
    assert_eq!(
        s.view(u).attributes.strength,
        str0 * Fixed::from_ratio(160, 100)
    );
    assert_eq!(s.view(u).move_speed, ms0 + Fixed::from_int(25));

    // L25 Right Talent (slot 7: +50% Flesh Golem STR -> +110% total -> 2.1x STR).
    s.hero(u).level(25);
    let str_base_25 = s.view(u).attributes.strength * Fixed::from_ratio(100, 160);
    s.hero(u).talent(TalentSlot(7));
    assert!(s.view(u).attributes.strength > str_base_25 * Fixed::from_int(2));

    // Attacking in Flesh Golem applies FLESH_GOLEM_PLAGUE (40% slow + 30% damage amp) and spawns Zombie.
    let foe_ms0 = s.view(foe).move_speed;
    s.hero(u).attack(foe).until_hit_within(secs(2.0));
    s.hero(u).stop();
    assert!(s.view(foe).has_effect(EffectId::FLESH_GOLEM_PLAGUE));
    assert_eq!(s.view(foe).move_speed, foe_ms0.mul_ratio(60, 100));
    // Verify 30% damage amplification: 100 Pure becomes 130.
    let mark = s.checkpoint();
    s.hero(u).damage_on(foe, 100, DamageKind::Pure);
    assert_eq!(s.events_for(u).since(mark).damaged(foe).total(), 130);
    assert!(
        !s.find_units(u, |v| {
            v.kind != UnitKind::Ward
                && v.summoned_by == Some(Inflictor::Ability(AbilityId::TOMBSTONE))
        })
        .is_empty()
            || !s.find_units(u, |v| v.kind == UnitKind::Summon).is_empty(),
        "Flesh Golem attack must spawn a Tombstone Zombie"
    );

    // Basic dispel removes Flesh Golem Plague.
    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::FLESH_GOLEM_PLAGUE));
}

#[test]
fn undying_abilities_work_on_non_undying_body_in_ability_draft() {
    let (mut s, [u, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [AbilityId::DECAY, AbilityId::SOUL_RIP, AbilityId::TOMBSTONE],
                AbilityId::FLESH_GOLEM,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
                AbilityId::DISMEMBER,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::DECAY, 4)
                .learn(AbilityId::SOUL_RIP, 4)
                .learn(AbilityId::TOMBSTONE, 4)
                .learn(AbilityId::FLESH_GOLEM, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();

    assert_eq!(s.view(u).ability_level(AbilityId::UNDYING_BITE), Some(1));
    let str0 = s.view(u).attributes.strength;
    let foe_pos = s.view(foe).pos;
    s.hero(u)
        .cast_on(AbilityId::DECAY, foe_pos)
        .until_cast_within(secs(1.5));
    assert_eq!(s.view(u).attributes.strength, str0 + Fixed::from_int(4));

    s.hero(u)
        .cast_on(AbilityId::UNDYING_BITE, foe)
        .until_cast_within(secs(1.5));
    assert!(s.view(foe).has_effect(EffectId::UNDYING_BITE));
}

#[test]
fn undying_ceaseless_dirge_auto_respawn_blocks_buyback() {
    use bota_proto::{DamageKind, HeroId, Order, Team, UnitKind};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};
    // ECON-08: Undying Ceaseless Dirge 2.0s auto-respawn blocks Order::Buyback.
    let (mut srv8, [undying, sven8]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING).at(ARENA_WEST).gold(5000),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let und_for_sven = srv8
        .find_unit(sven8, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    srv8.deal_damage_unit(sven8, und_for_sven, 3000, DamageKind::Pure);
    srv8.wait_for_death(undying, secs(1.0));
    assert!(
        !srv8.hero(undying).try_order(Order::Buyback).is_accepted(),
        "ECON-08: Ceaseless Dirge auto-respawn blocks buyback"
    );
}

#[test]
fn undying_shard_bite_persists_through_manta_executes_non_ancient_and_heals() {
    use bota_core::NeutralKind;
    use bota_core::rules;
    use bota_proto::AbilityId as Ab;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::SlotId;
    use bota_proto::StatusFlags;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1, 2 & 3. Undying Shard Bite: silence + melee conversion survive Manta basic dispel;
    //           instantly kills non-ancient Centaur Khan and spawns controllable zombie; heals for damage dealt.
    {
        let (mut s, [undying, drow]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::UNDYING)
                    .at(ARENA)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::dire(HeroId::DROW_RANGER)
                    .at(arena_east(200))
                    .item("item_manta"),
            ])
            .build();
        let ranged = s.view(drow).attack_range;
        s.hero(undying).cast_on(Ab::UNDYING_BITE, drow).until_cast();
        assert!(
            s.view(drow).has_status(StatusFlags::SILENCED) && s.view(drow).attack_range < ranged
        );
        s.hero(drow).use_item("item_manta").until_cast();
        s.advance(ms(250));
        assert!(
            s.view(drow).has_status(StatusFlags::SILENCED) && s.view(drow).attack_range < ranged
        );
    }
    {
        let (mut s, [undying, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::UNDYING)
                    .at(ARENA)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(1500)),
            ])
            .build();
        let khan = s.spawn_demo_neutral_at(undying, NeutralKind::CentaurKhan, arena_east(200));
        assert!(s.unit_view(khan).hp > 600);
        s.hero(undying).cast_on(Ab::UNDYING_BITE, khan).until_cast();
        s.wait_for_unit_gone(khan, secs(1.2));
        assert!(s.view_of(undying).units().any(|u| {
            u.owner == Some(SlotId(0))
                && u.kind != UnitKind::Hero
                && u.kind != UnitKind::Courier
                && u.pos.within(arena_east(200), rules::units(220))
        }));
    }
    {
        let (mut s, [undying, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::UNDYING)
                    .at(ARENA)
                    .level(18)
                    .max_abilities()
                    .shard(),
                SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            ])
            .build();
        s.hero(undying).set_pools(30, 100);
        let paid_min = bota_core::Damage::whole(250 + s.view(undying).attack_damage_min - 16)
            .mitigate(DamageKind::Physical, s.view(axe).armor, 0);
        let paid_max = bota_core::Damage::whole(250 + s.view(undying).attack_damage_max).mitigate(
            DamageKind::Physical,
            s.view(axe).armor,
            0,
        );
        let m = s.checkpoint();
        s.hero(undying).cast_on(Ab::UNDYING_BITE, axe).until_cast();
        s.advance(ms(600));
        let dmg = s
            .events_for(undying)
            .since(m)
            .damaged(axe)
            .by(Inflictor::Ability(Ab::UNDYING_BITE))
            .total();
        let healed = s.healed_on_by(undying, undying, Inflictor::Ability(Ab::UNDYING_BITE), m);
        assert!((paid_min.ceil()..=paid_max.ceil()).contains(&dmg));
        assert!((dmg - 1..=dmg).contains(&healed));
    }
}

#[test]
fn soul_rip_does_not_drain_invisible_riki() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [undying, axe, riki]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::UNDYING).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            SeatSpec::dire(HeroId::RIKI).at(arena_east(1400)),
        ])
        .build();
    s.hero(undying)
        .level(18)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(200))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(riki)
        .item("item_shadow_amulet")
        .at(arena_east(350))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(riki)
        .use_item_on("item_shadow_amulet", riki)
        .until_cast();
    s.wait_for_status(riki, StatusFlags::INVISIBLE, secs(2.5));
    assert!(s.entity_of(undying, riki).is_none());
    let mark = s.checkpoint();
    s.hero(undying)
        .cast_on(AbilityId::SOUL_RIP, axe)
        .until_cast();
    s.advance(secs(1.0));
    assert_eq!(
        s.ability_damage_since(riki, mark, AbilityId::SOUL_RIP, riki),
        0
    );
}

#[test]
fn destroying_a_tombstone_gives_no_experience() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [und, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .learn(AbilityId::TOMBSTONE, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    s.hero(und)
        .cast_on(AbilityId::TOMBSTONE, ARENA_WEST + Vec2::from_ints(500, 0))
        .until_cast_within(secs(1.0));
    let stone = s.require_unit(und, |u| {
        u.owner == Some(SlotId(0)) && u.kind == UnitKind::WardCombat
    });
    let xp_before = s.player(sven).xp;
    s.hero(sven).attack(stone);
    s.wait_for_unit_gone(stone, secs(20.0));
    assert_eq!(s.player(sven).xp - xp_before, 0);
}

#[test]
fn tombstone_zombies_die_with_their_target() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [und, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .learn(AbilityId::TOMBSTONE, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hero(und)
        .cast_on(AbilityId::TOMBSTONE, ARENA_WEST + Vec2::from_ints(400, 0))
        .until_cast_within(secs(1.0));
    s.wait_until(secs(2.0), "zombie spawns at Lion", |srv| {
        srv.view_of(und)
            .units()
            .any(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Summon)
    });
    s.hero(lion)
        .set_pools(1, 100)
        .damage(1000, DamageKind::Pure);
    s.wait_for_death(lion, secs(1.0));
    s.advance(secs(0.15));
    assert_eq!(
        s.view_of(und)
            .units()
            .filter(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Summon)
            .count(),
        0
    );
}

/// S10-06: Undying Shard Bite lands an attack triggering Flesh Golem plague and Desolator.
#[test]
fn undying_bite_lands_attack_triggering_flesh_golem_and_desolator() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [undying, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .level(6)
                .shard()
                .learn(AbilityId::FLESH_GOLEM, 1)
                .item("item_desolator"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(180, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));
    s.hero(undying).hold();

    s.hero(undying).cast(AbilityId::FLESH_GOLEM).until_cast();
    s.wait_for_effect(undying, EffectId::FLESH_GOLEM, secs(0.5));
    let armor_before = s.view(axe).armor;

    s.hero(undying).face_toward(axe);
    s.hero(undying)
        .cast_on(AbilityId::UNDYING_BITE, axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::UNDYING_BITE, secs(1.0));
    assert!(s.view(axe).has_effect(EffectId::FLESH_GOLEM_PLAGUE));
    assert!(s.view(axe).armor < armor_before);
}

/// S10-39: Undying Shard Bite creep-converted zombies inherit L15 `+20` Zombie Damage talent.
#[test]
fn undying_bite_creep_zombie_inherits_l15_zombie_damage_talent() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let measure = |with_talent: bool| -> i32 {
        let mut spec = SeatSpec::radiant(HeroId::UNDYING)
            .at(ARENA_WEST)
            .level(15)
            .shard();
        if with_talent {
            spec = spec.talent(TalentSlot(2));
        }
        let (mut s, [undying, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                spec,
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.hold_and_disarm_all(&[undying, axe], secs(15.0));

        let creep = s.spawn_wave_creep_at(undying, true, ARENA_WEST + Vec2::from_ints(120, 0));
        s.hero(undying).face_toward(creep);
        s.hero(undying)
            .cast_on(AbilityId::UNDYING_BITE, creep)
            .until_cast();
        s.wait_until(secs(1.0), "Undying Bite converts creep to Zombie", |s| {
            s.view_of(undying)
                .units()
                .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
        });
        s.view_of(undying)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .expect("converted zombie")
            .attack_damage
    };

    assert_eq!(measure(true) - measure(false), 20);
}

/// H3-226 (M1): `undying_bite` has `SpellImmunityType = SPELL_IMMUNITY_ENEMIES_NO`.
/// Live Dota 7.42a Run 1: BKB enemy is NOT debuffed/slowed by Zombie Bite.
#[test]
fn undying_bite_does_not_slow_debuff_immune_enemy() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [undying, axe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .shard(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(200, 0))
            .level(15)
            .max_abilities()
            .item("item_black_king_bar"),
    ])
    .preset(RulePreset::SoloMid)
    .seed(1)
    .build();

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);
    let ms_before = s.view(axe).move_speed;

    let _ = s.hero(undying).try_cast_on(AbilityId::UNDYING_BITE, axe);
    s.advance(secs(0.5));
    assert_eq!(
        s.view(axe).move_speed,
        ms_before,
        "Dota 7.42a: undying_bite (SPELL_IMMUNITY_ENEMIES_NO) must NOT slow a Debuff Immune enemy"
    );
}
