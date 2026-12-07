//! Protocol-only causal E2E tests for Techies (`npc_dota_hero_techies`, Dota 7.42a).

use bota_proto::{
    AbilityId, AbilitySlot, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId,
    Inflictor, ItemId, MAX_ABILITY_SLOTS, Order, SlotId, TalentSlot, Target, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, ms, secs};

#[test]
fn techies_l1_stats_and_mad_passive_mana_regen_break_and_death_barrel() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_facing(HeroId::TECHIES, HeroId::PUDGE, 150);
    let st = s.view(hero);
    assert_eq!(st.max_hp, 580);
    assert_eq!(st.max_mana, 375);
    assert_eq!(st.move_speed, Fixed::from_int(310));
    assert_eq!(st.attack_range, Fixed::from_int(600));

    let regen_normal = st.mana_regen;
    // Break disables M.A.D. passive mana regen (+0.4125 mana/sec = 0.011 * 375).
    s.apply_silver_edge_break(hero);
    let regen_broken = s.view(hero).mana_regen;
    assert_fixed_near(
        regen_normal - regen_broken,
        Fixed::from_ratio(4125, 10_000),
        bota_proto::Fixed { raw: 16 },
        "Break disables M.A.D. passive mana regen",
    );

    // Dying drops a M.A.D. death barrel that explodes and damages nearby foe.
    s.wait_until(secs(6.0), "break ends", |srv| !srv.view(hero).is_broken());
    let enemy_hp_before = s.view(foe).hp;
    let mark = s.checkpoint();
    s.kill_attributed(foe, hero);
    s.wait_for_damage_on(hero, foe, secs(2.5));
    assert!(
        s.view(foe).hp < enemy_hp_before,
        "M.A.D. death barrel must damage nearby enemy"
    );
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
        .positive()
        .assert_any();
}

#[test]
fn techies_sticky_bomb_latch_slow_explosion_talents_and_bkb() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::STICKY_BOMB, 4)
                .talent(TalentSlot(5))
                .talent(TalentSlot(6)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(25),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));

    let aim = s.view(foe).pos - Vec2::from_ints(210, 0);
    let hp_before = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::STICKY_BOMB, aim)
        .until_cast();
    // Bomb flies and walks toward foe before latching.
    s.advance(secs(1.2));
    assert!(!s.view(foe).has_effect(EffectId::STICKY_BOMB_SLOW));
    s.wait_for_effect(foe, EffectId::STICKY_BOMB_SLOW, secs(1.5));

    // After 1.5s countdown, explodes for heavy Magical damage + stun + secondary slow.
    s.wait_for_effect(foe, EffectId::STICKY_BOMB_SLOW_SECONDARY, secs(2.5));
    assert!(s.view(foe).has_effect(EffectId::STUNNED));
    let dealt = hp_before - s.view(foe).hp;
    assert!(
        dealt >= 300,
        "Sticky Bomb + L20R should deal heavy Magical damage (dealt {dealt})"
    );

    // 7.42 BKB: Magical damage lands through BKB, while L25L stun stays dormant.
    s.wait_for_effect_end(foe, EffectId::STUNNED, secs(2.5));
    s.hero(foe).refresh();
    s.hero(hero).refresh();
    s.activate_bkb(foe);
    let hp_bkb = s.view(foe).hp;
    let aim2 = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::STICKY_BOMB, aim2)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp_bkb);
    assert!(
        !s.view(foe).is_stunned(),
        "Sticky Bomb stun must stay dormant under BKB"
    );
}

#[test]
fn techies_reactive_tazer_ms_retaliation_disarm_and_early_detonate() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::REACTIVE_TAZER, 4)
                .talent(TalentSlot(2)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hero(hero).control(hero, ControlKind::Disarm, secs(15.0));

    let ms_before = s.view(hero).move_speed.to_int();
    s.hero(hero)
        .cast_on(AbilityId::REACTIVE_TAZER, hero)
        .until_effect(hero, EffectId::REACTIVE_TAZER);
    assert_eq!(
        s.view(hero).effect_duration(EffectId::REACTIVE_TAZER),
        Some(secs(7.5)),
        "L15L +25% Reactive Tazer duration extends 6s -> 7.5s"
    );
    assert!((s.view(hero).move_speed.to_int() - ms_before * 130 / 100).abs() <= 1);

    // Enemy attacking Techies takes Magical retaliation and is disarmed.
    let enemy_hp_before = s.view(foe).hp;
    s.hero(foe).attack(hero).until_hit();
    assert!(s.view(foe).hp < enemy_hp_before);
    assert!(s.view(foe).has_effect(EffectId::REACTIVE_TAZER_DISARMED));
    assert!(s.view(foe).is_disarmed());

    // Early detonation via REACTIVE_TAZER_STOP explodes and removes buff.
    let hp_before_det = s.view(foe).hp;
    s.hero(hero)
        .cast(AbilityId::REACTIVE_TAZER_STOP)
        .until_cast();
    assert!(!s.view(hero).has_effect(EffectId::REACTIVE_TAZER));
    assert!(s.view(foe).hp < hp_before_det);
}

#[test]
fn techies_blast_off_leap_nonlethal_self_damage_aoe_stun_and_talents() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::BLAST_OFF, 4)
                .talent(TalentSlot(3))
                .talent(TalentSlot(4))
                .item("item_branches"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(20),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    // Plant an Iron Branch tree beside foe so Blast Off landing destroys it.
    let dest = s.view(foe).pos;
    s.hero(hero)
        .at(dest + Vec2::from_ints(-120, 0))
        .use_item_on("item_branches", dest + Vec2::from_ints(70, 0))
        .until_cast();
    assert_eq!(s.view_of(hero).planted_trees.len(), 1);
    s.hero(hero).at(ARENA_WEST);

    let enemy_hp_before = s.view(foe).hp;
    let self_hp_before = s.view(hero).hp;
    s.hero(hero)
        .cast_on(AbilityId::BLAST_OFF, dest)
        .until_cast();
    // L20L reduces cooldown from 25s to 10s.
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::BLAST_OFF),
        secs(10.0)
    );

    s.wait_for_effect(foe, EffectId::STUNNED, secs(1.5));
    assert!(
        s.view_of(hero).planted_trees.is_empty(),
        "Blast Off landing destroys trees"
    );
    assert!(s.is_alive(hero), "Blast Off self-damage is non-lethal");
    assert!(s.view(hero).hp < self_hp_before);
    assert!(
        enemy_hp_before - s.view(foe).hp >= 450,
        "Blast Off + L15R should deal heavy Magical damage"
    );
}

#[test]
fn techies_proximity_mines_charges_spacing_detonation_and_scepter_sign() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::PROXIMITY_MINES, 3)
                .talent(TalentSlot(1))
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(700, 0))
                .level(25),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));
    // Scepter increases cast range from 450 to 750 (verify casting at 700u while rooted).
    let origin = s.view(hero).pos;
    let far_pos = origin + Vec2::from_ints(0, 700);
    s.hero(hero).control(hero, ControlKind::Root, secs(1.0));
    s.hero(hero)
        .cast_on(AbilityId::PROXIMITY_MINES, far_pos)
        .until_cast();
    s.wait_for_effect_end(hero, EffectId::ROOTED, secs(1.5));

    let p1 = origin + Vec2::from_ints(100, 0);
    let p_too_close = origin + Vec2::from_ints(200, 0);
    s.hero(hero)
        .cast_on(AbilityId::PROXIMITY_MINES, p1)
        .until_cast();
    // Spacing < 350u must refuse to plant a new mine (mine count and charges unchanged).
    let mines_before = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(AbilityId::PROXIMITY_MINES))
        .count();
    let charges_before = s.view(hero).ability(AbilityId::PROXIMITY_MINES).charges;
    s.advance(ms(350));
    let _ = s
        .hero(hero)
        .try_cast_on(AbilityId::PROXIMITY_MINES, Target::Pos(p_too_close));
    s.advance(secs(0.5));
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::PROXIMITY_MINES))
            .count(),
        mines_before,
        "Proximity Mine spacing < 350u must not plant a new mine"
    );
    assert_eq!(
        s.view(hero).ability(AbilityId::PROXIMITY_MINES).charges,
        charges_before,
        "Rejected spacing must not consume a Proximity Mine charge"
    );

    // Plant Minefield Sign at Techies's feet (10u cast range) -> mine under sign is invulnerable.
    s.hero(hero).stop();
    let sign_pos = s.view(hero).pos;
    s.hero(hero)
        .cast_on(AbilityId::MINEFIELD_SIGN, sign_pos)
        .until_cast();
    s.advance(secs(1.2));
    let mine = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(AbilityId::PROXIMITY_MINES))
        .find(|m| {
            (m.pos.x - p1.x).abs() < Fixed::from_int(80)
                && (m.pos.y - p1.y).abs() < Fixed::from_int(80)
        })
        .expect("proximity mine unit at p1");
    assert!(
        mine.is_invulnerable(),
        "Mine under Minefield Sign must be invulnerable"
    );

    // Move enemy onto mine -> primes for 1s and detonates, applying MR reduction debuff.
    let enemy_hp_before = s.view(foe).hp;
    s.hero(foe).at(p1);
    s.wait_for_effect(foe, EffectId::PROXIMITY_MINE_BURN, secs(2.0));
    assert!(s.view(foe).hp < enemy_hp_before);

    // Moving enemy hero inside triggered Scepter Minefield Sign takes move damage.
    let hp_before_move = s.view(foe).hp;
    s.hero(foe).at(sign_pos);
    s.advance(ms(100));
    s.hero(foe).at(sign_pos + Vec2::from_ints(250, 0));
    s.advance(ms(100));
    assert!(
        s.view(foe).hp < hp_before_move,
        "Triggered Scepter Minefield Sign must damage moving enemy heroes"
    );
}

#[test]
fn techies_shard_mad_barrel_focused_detonate_and_reset_cleanup() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .level(10)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let aim = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::MUTUALLY_ASSURED_DESTRUCTION, aim)
        .until_cast();
    s.wait_until(secs(1.5), "M.A.D. barrel planted", |srv| {
        srv.view(hero)
            .try_ability(AbilityId::FOCUSED_DETONATE)
            .is_some()
    });
    let barrel = s.require_unit(hero, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
    });

    let mark = s.checkpoint();
    s.hero(hero).cast(AbilityId::FOCUSED_DETONATE).until_cast();
    // Arming keeps barrel alive for 1.5s fuse before exploding for 255 Magical damage!
    s.advance(secs(1.4));
    assert!(s.try_unit_view(barrel).is_some());
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
        .assert_none();
    s.wait_for_unit_gone(barrel, secs(0.5));
    assert_eq!(
        s.events_for(hero)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
            .total(),
        255
    );

    // Wire ability bar stays within MAX_ABILITY_SLOTS.
    for u in &s.view_of(hero).units {
        assert!(u.abilities.len() <= MAX_ABILITY_SLOTS);
    }

    // Plant mines + sign + barrel, then ResetHero cleans everything up cleanly.
    s.hero(hero)
        .learn(AbilityId::PROXIMITY_MINES, 1)
        .scepter()
        .refresh();
    let near = s.view(hero).pos;
    s.hero(hero)
        .cast_on(AbilityId::PROXIMITY_MINES, near)
        .until_cast();
    s.hero(hero)
        .cast_on(AbilityId::MINEFIELD_SIGN, near)
        .until_cast();
    s.hero(hero)
        .cast_on(AbilityId::MUTUALLY_ASSURED_DESTRUCTION, aim)
        .until_cast();
    s.hero(hero).reset_hero();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::PROXIMITY_MINES))
            .count(),
        0
    );
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
            .count(),
        0
    );
}

#[test]
fn techies_tazer_teardown_keeps_the_other_casters_buff_until_dispel() {
    let (mut s, [hero, foe, second]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::REACTIVE_TAZER, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST + Vec2::from_ints(100, 0))
                .level(15)
                .learn(AbilityId::REACTIVE_TAZER, 4),
        ])
        .build();
    s.disarm_all(&[hero, foe, second], secs(15.0));

    s.hero(hero)
        .cast_on(AbilityId::REACTIVE_TAZER, hero)
        .until_cast();
    s.hero(second)
        .cast_on(AbilityId::REACTIVE_TAZER, hero)
        .until_cast();

    // Killing second Techies leaves first Techies's Reactive Tazer intact until basic dispel.
    s.deal_damage(foe, second, 10_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "second Techies dies", |srv| {
        !srv.is_alive(second)
    });
    assert!(s.view(hero).has_effect(EffectId::REACTIVE_TAZER));

    s.basic_dispel_buffs_on(foe, hero);
    assert!(!s.view(hero).has_effect(EffectId::REACTIVE_TAZER));
}

#[test]
fn techies_mines_ignore_remote_true_sight_and_become_visible_at_proximity() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::TECHIES, HeroId::PUDGE, 650);
    s.hero(hero).level(12).learn(AbilityId::PROXIMITY_MINES, 1);
    s.hero(foe).item(ItemId::GEM_OF_TRUE_SIGHT);
    let at = s.view(hero).pos;

    s.hero(hero)
        .cast_on(AbilityId::PROXIMITY_MINES, at)
        .until_cast();
    s.advance(secs(1.2));
    let mine_id = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(AbilityId::PROXIMITY_MINES))
        .next()
        .expect("mine")
        .id;
    assert_eq!(
        s.view_of(hero).unit(mine_id).unwrap().vision_radius,
        Some(Fixed::from_int(64))
    );
    // Remote Gem True Sight (650u away, outside mine reveal radius) does NOT show the mine.
    assert!(
        s.view_of(foe)
            .units
            .iter()
            .all(|u| u.summoned_by != Some(Inflictor::Ability(AbilityId::PROXIMITY_MINES))),
        "Mine must stay hidden from remote Gem True Sight"
    );

    // Moving within 400u proximity reveals the mine.
    s.hero(foe).at(at + Vec2::from_ints(400, 0));
    s.advance(ms(100));
    assert!(
        s.view_of(foe)
            .units
            .iter()
            .any(|u| u.summoned_by == Some(Inflictor::Ability(AbilityId::PROXIMITY_MINES))),
        "Mine must become visible within 400u proximity"
    );
}

#[test]
fn techies_drafted_body_can_plant_and_detonate_through_projected_slots() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::LASER,
                AbilityId::REACTIVE_TAZER,
                AbilityId::MARCH_OF_THE_MACHINES,
            ],
            AbilityId::REARM,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(230, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let aim = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::MUTUALLY_ASSURED_DESTRUCTION, aim)
        .until_cast();
    s.wait_until(secs(1.5), "drafted M.A.D. barrel planted", |srv| {
        srv.view(hero)
            .try_ability(AbilityId::FOCUSED_DETONATE)
            .is_some()
    });
    let barrel = s.require_unit(hero, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
    });

    let mark = s.checkpoint();
    s.hero(hero).cast(AbilityId::FOCUSED_DETONATE).until_cast();
    assert!(s.try_unit_view(barrel).is_some());
    s.advance(secs(1.4));
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
        .assert_none();
    s.wait_for_unit_gone(barrel, secs(0.5));
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
        .positive()
        .assert_any();
}

#[test]
fn techies_queued_mad_cast_uses_the_projected_slot() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(230, 0)),
        ])
        .build();
    let slot_idx = s
        .view(hero)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::MUTUALLY_ASSURED_DESTRUCTION)
        .expect("M.A.D. in projected bar");
    assert_eq!(slot_idx, 3);

    s.hero(hero).hold();
    let order = Order::Cast {
        slot: AbilitySlot(slot_idx as u8),
        target: Target::Pos(s.view(foe).pos),
    };
    s.hero(hero).order_queued(order);
    assert_eq!(s.view(hero).queue, [order]);
    s.hero(hero).stop();
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::MUTUALLY_ASSURED_DESTRUCTION, foe_pos)
        .until_cast();
    s.wait_until(secs(1.5), "M.A.D. barrel planted", |srv| {
        srv.view(hero)
            .try_ability(AbilityId::FOCUSED_DETONATE)
            .is_some()
    });
}

#[test]
fn techies_expanded_kit_keeps_unlocked_extras_at_the_wire_limit() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::STORM_BOLT,
                AbilityId::LIGHTNING_BOLT,
                AbilityId::STICKY_BOMB,
            ],
            AbilityId::REARM,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .level(25)
                .max_abilities()
                .scepter()
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(230, 0)),
        ])
        .build();
    let at = s.view(hero).pos;
    s.hero(hero)
        .cast_on(AbilityId::MUTUALLY_ASSURED_DESTRUCTION, at)
        .until_cast();
    s.wait_until(secs(1.5), "barrel planted", |srv| {
        srv.view(hero)
            .try_ability(AbilityId::FOCUSED_DETONATE)
            .is_some()
    });

    assert_eq!(s.view(hero).abilities.len(), MAX_ABILITY_SLOTS);
    for id in [
        AbilityId::NIMBUS,
        AbilityId::KEEN_TELEPORT,
        AbilityId::WARP_GRENADE,
        AbilityId::FOCUSED_DETONATE,
    ] {
        assert!(
            s.view(hero).try_ability(id).is_some(),
            "expanded Techies kit must expose {id:?} on the projected ability bar"
        );
    }
}

#[test]
fn oracle_w23b_mad_skips_aegis_and_reincarnation_and_fires_on_true_death() {
    // 1. Aegis of the Immortal intercepts lethal blow without dropping a M.A.D. barrel;
    //    subsequent true death drops one.
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .item("item_aegis"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));
    let mark_aegis = s.checkpoint();
    s.kill_attributed(foe, hero);
    s.advance(secs(2.2));
    s.events_for(hero)
        .since(mark_aegis)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
        .assert_none();
    s.wait_for_respawn(hero, secs(5.0));

    let mark_true = s.checkpoint();
    s.kill_attributed(foe, hero);
    s.wait_for_damage_on(hero, foe, secs(2.5));
    s.events_for(hero)
        .since(mark_true)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
        .positive()
        .assert_any();

    // 2. Wraith King Reincarnation (drafted onto Techies) intercepts lethal blow without M.A.D.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::STICKY_BOMB,
                AbilityId::REACTIVE_TAZER,
                AbilityId::BLAST_OFF,
            ],
            AbilityId::REINCARNATION,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut ad, [ad_hero, ad_foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::REINCARNATION, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    ad.disarm_all(&[ad_hero, ad_foe], secs(20.0));
    let mark_reinc = ad.checkpoint();
    ad.kill_attributed(ad_foe, ad_hero);
    ad.advance(secs(2.2));
    ad.events_for(ad_hero)
        .since(mark_reinc)
        .damaged(ad_foe)
        .by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
        .assert_none();
    ad.wait_for_respawn(ad_hero, secs(4.0));

    let mark_true2 = ad.checkpoint();
    ad.kill_attributed(ad_foe, ad_hero);
    ad.wait_for_damage_on(ad_hero, ad_foe, secs(2.5));
    ad.events_for(ad_hero)
        .since(mark_true2)
        .damaged(ad_foe)
        .by(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION))
        .positive()
        .assert_any();
}

#[test]
fn reactive_tazer_can_target_allied_spirit_bear_creep_hero() {
    let (mut s, [hero, _foe, ld]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::REACTIVE_TAZER, 2),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::radiant(HeroId::LONE_DRUID).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = s.require_unit(ld, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SPIRIT_BEAR))
    });
    s.hero(hero)
        .cast_on(AbilityId::REACTIVE_TAZER, bear)
        .until_cast();
    s.wait_for_unit_effect(bear, EffectId::REACTIVE_TAZER, secs(1.0));
}

#[test]
fn techies_blast_off_reports_its_nonlethal_pure_self_damage_live_and_in_team_replay() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [tech, _axe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .learn(AbilityId::BLAST_OFF, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    let before = s.view(tech).hp;
    let mark = s.checkpoint();
    s.hero(tech)
        .cast_on(AbilityId::BLAST_OFF, ARENA_WEST + Vec2::from_ints(350, 0));
    s.advance(secs(2.0));
    let after = s.view(tech).hp;
    assert!(0 < after && after < before);
    let self_dmg = |e: &EventKind| {
        matches!(
            e,
            EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                kind: DamageKind::Pure,
                inflictor: Some(Inflictor::Ability(AbilityId::BLAST_OFF)),
                ..
            } if src == target && *amount > 0
        )
    };
    let live = s
        .events_for(tech)
        .since(mark)
        .all()
        .filter(|e| self_dmg(&e.kind))
        .count();
    let replay = s
        .project_replay_events(Team::Radiant)
        .into_iter()
        .filter(|e| self_dmg(&e.kind))
        .count();
    assert_eq!((live, replay), (1, 1));
}

#[test]
fn techies_shard_mad_does_no_damage_until_the_detonation_fuse_runs_out() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    use std::time::Duration;

    let (mut s, [tech, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(tech)
        .cast_on(AbilityId::MUTUALLY_ASSURED_DESTRUCTION, ARENA_WEST)
        .until_cast_within(secs(1.5));
    let mark = s.checkpoint();
    s.hero(tech)
        .cast(AbilityId::FOCUSED_DETONATE)
        .until_cast_within(secs(0.5));
    // 1.5s fuse (45 ticks): zero damage at 1.466s (44 ticks), 1 blast at 1.5s (45 ticks).
    s.advance(Duration::from_nanos(44 * 1_000_000_000 / 30));
    s.events_for(tech)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION)
        .assert_none();
    s.advance(ms(34));
    assert_eq!(
        s.events_for(tech)
            .since(mark)
            .damaged(axe)
            .by_ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION)
            .count(),
        1
    );
}

#[test]
fn techies_shard_mad_stays_hidden_from_enemies_before_detonation() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [tech, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    assert!(s.entity_of(axe, tech).is_some());
    let site = Vec2::from_ints(8130, 5000);
    s.hero(tech)
        .cast_on(AbilityId::MUTUALLY_ASSURED_DESTRUCTION, site)
        .until_cast_within(secs(1.5));
    s.advance(secs(2.0));
    let barrel = |seat: SeatHandle| {
        s.view_of(seat).units().any(|u| {
            u.kind == UnitKind::WardCombat
                && u.team == Team::Radiant
                && u.pos.within(site, Fixed::from_int(48))
        })
    };
    assert!(barrel(tech));
    assert!(!barrel(axe));
}

#[test]
fn techies_blast_off_leap_allows_casting_spells_instead_of_self_stun() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [techies, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA)
                .level(2)
                .learn(Ab::BLAST_OFF, 1)
                .learn(Ab::REACTIVE_TAZER, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    s.hero(techies)
        .cast_on(Ab::BLAST_OFF, arena_east(800))
        .until_effect(techies, Ef::BLAST_OFF_LEAP);
    s.hero(techies)
        .cast_on(Ab::REACTIVE_TAZER, techies)
        .until_effect(techies, Ef::REACTIVE_TAZER);
}

#[test]
fn techies_proximity_mine_bounty_is_15_gold() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [techies, drow]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA)
                .level(6)
                .learn(Ab::PROXIMITY_MINES, 1),
            SeatSpec::dire(HeroId::DROW_RANGER)
                .at(arena_east(900))
                .item("item_moon_shard")
                .item("item_moon_shard")
                .item("item_moon_shard"),
        ])
        .build();
    s.hero(techies)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(200))
        .until_cast();
    s.hero(techies).at(arena_east(-1200)).stop();
    s.advance(secs(1.4));
    s.hero(drow).at(arena_east(320)).move_to(arena_east(310));
    s.wait_until(secs(0.5), "Dire sees priming mine", |s| {
        s.view_of(drow)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
    });
    let mine_id = s
        .view_of(drow)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .expect("mine")
        .id;
    let gold0 = s.player(drow).gold.unwrap();
    let hp0 = s.view(drow).hp;
    s.hero(drow).attack(mine_id);
    s.wait_until(secs(1.0), "Drow destroys mine", |s| {
        s.view_of(drow).unit(mine_id).is_none()
    });
    assert!(
        s.view(drow).hp >= hp0,
        "mine destroyed rather than detonated"
    );
    assert_eq!(
        s.player(drow).gold.unwrap() - gold0,
        15,
        "Proximity Mine bounty is exact 15 gold"
    );
}
