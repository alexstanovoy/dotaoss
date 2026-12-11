//! Protocol-only causal E2E tests for Techies (`npc_dota_hero_techies`, Dota 7.42a).

use crate::common::*;
use bota_proto::{AbilitySlot, DraftedKit, EventKind, MAX_ABILITY_SLOTS, Order, SlotId, Target};
use bota_testkit::arena_offset;
use bota_testkit::assert_duration_approx;

fn me() -> Seat {
    Seat::rad(Hero::TECHIES)
}

fn ad_duel(
    dx: i32,
    basics: [Ab; 3],
    ult: Ab,
    tech: impl FnOnce(Seat) -> Seat,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::from_picks(SlotId(0), basics, ult),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .facing_each_other()
        .seats([tech(me().at(ARENA_WEST)).passive(), pudge_at(dx).passive()])
        .build()
}

#[test]
fn techies_l1_stats_and_mad_passive_mana_regen_break_and_death_barrel() {
    let (mut s, [hero, foe]) = duel(me(), pudge_at(150));
    let st = s.view(hero);
    assert_eq!(st.max_hp, 580);
    assert_eq!(st.max_mana, 375);
    assert_eq!(st.move_speed, Fixed::from_int(310));
    assert_eq!(st.attack_range, Fixed::from_int(600));

    // Break disables M.A.D. passive mana regen (+0.4125 mana/sec = 0.0011 * 375, paid as thirty truncated grants).
    let regen_normal = st.mana_regen;
    s.break_passives(hero, 1.s());
    assert_fixed_near(
        regen_normal - s.view(hero).mana_regen,
        Fixed::from_ratio(4125, 10_000 * 30).mul_ratio(30, 1),
        Fixed::ZERO,
        "Break disables M.A.D. passive mana regen",
    );

    // Dying drops a M.A.D. death barrel that explodes and damages nearby foe.
    s.wait_status_end(hero, Sf::BROKEN);
    let hp0 = s.view(foe).hp;
    s.measure(hero, |s| {
        s.kill_credited(foe, hero);
        s.wait_for_damage_on(hero, foe, 2.5.s());
    })
    .damaged(foe)
    .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
    .positive()
    .assert_any();
    assert!(s.view(foe).hp < hp0);
}

#[test]
fn techies_sticky_bomb_latch_slow_explosion_talents_and_bkb() {
    let (mut s, [hero, foe]) = duel(
        me().level(25)
            .learn(Ab::STICKY_BOMB, 4)
            .talent(TalentSlot(5))
            .talent(TalentSlot(6)),
        pudge_at(300).level(25),
    );
    let aim = east(s.view(foe).pos, -210);
    let hp0 = s.view(foe).hp;
    s.hero(hero).cast_on(Ab::STICKY_BOMB, aim).until_cast();
    // Bomb flies and walks toward foe before latching.
    s.advance(1.2.s());
    s.expect_no_effect(foe, Ef::STICKY_BOMB_SLOW);
    s.wait_effect(foe, Ef::STICKY_BOMB_SLOW);

    // After 1.5s countdown, explodes for heavy Magical damage + stun + secondary slow.
    s.wait_for_effect(foe, Ef::STICKY_BOMB_SLOW_SECONDARY, 2.5.s());
    s.expect_effect(foe, Ef::STUNNED);
    let dealt = hp0 - s.view(foe).hp;
    assert!(dealt >= 300, "Sticky Bomb + L20R dealt {dealt}");

    // 7.42 BKB: Magical damage lands through BKB, while L25L stun stays dormant.
    s.wait_for_effect_end(foe, Ef::STUNNED, 2.5.s());
    s.hero(foe).refresh();
    s.hero(hero).refresh();
    s.activate_bkb(foe);
    let (hp_bkb, aim2) = (s.view(foe).hp, s.view(foe).pos);
    s.hero(hero)
        .cast_on(Ab::STICKY_BOMB, aim2)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp_bkb && !s.view(foe).is_stunned());
}

#[test]
fn techies_reactive_tazer_ms_retaliation_disarm_and_early_detonate() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(15)
            .learn(Ab::REACTIVE_TAZER, 4)
            .talent(TalentSlot(2))
            .passive(),
        pudge_at(150),
    ]);

    let ms0 = s.view(hero).move_speed.to_int();
    s.hero(hero)
        .cast_on(Ab::REACTIVE_TAZER, hero)
        .until_effect(hero, Ef::REACTIVE_TAZER);
    assert_eq!(
        s.view(hero).effect_duration(Ef::REACTIVE_TAZER),
        Some(7.5.s())
    );
    assert!((s.view(hero).move_speed.to_int() - ms0 * 130 / 100).abs() <= 1);

    // Enemy attacking Techies takes Magical retaliation and is disarmed.
    let hp0 = s.view(foe).hp;
    s.hero(foe).attack(hero).until_hit();
    assert!(s.view(foe).hp < hp0 && s.view(foe).is_disarmed());
    s.expect_effect(foe, Ef::REACTIVE_TAZER_DISARMED);

    // Early detonation via REACTIVE_TAZER_STOP explodes and removes buff.
    let hp1 = s.view(foe).hp;
    s.hero(hero).cast(Ab::REACTIVE_TAZER_STOP).until_cast();
    s.expect_no_effect(hero, Ef::REACTIVE_TAZER);
    assert!(s.view(foe).hp < hp1);
}

#[test]
fn techies_blast_off_leap_nonlethal_self_damage_aoe_stun_and_talents() {
    let (mut s, [hero, foe]) = duel(
        me().level(20)
            .learn(Ab::BLAST_OFF, 4)
            .talent(TalentSlot(3))
            .talent(TalentSlot(4)),
        pudge_at(500).level(20),
    );
    let dest = s.view(foe).pos;
    s.plant_tree(hero, east(dest, 70));
    assert_eq!(s.view_of(hero).planted_trees.len(), 1);
    s.hero(hero).at(ARENA_WEST);

    let (foe_hp, self_hp) = (s.view(foe).hp, s.view(hero).hp);
    s.hero(hero).cast_on(Ab::BLAST_OFF, dest).until_cast();
    // L20L reduces cooldown from 25s to 10s.
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(Ab::BLAST_OFF),
        10.s()
    );
    s.wait_effect(foe, Ef::STUNNED);
    assert!(s.view_of(hero).planted_trees.is_empty());
    assert!(s.is_alive(hero) && s.view(hero).hp < self_hp);
    assert!(foe_hp - s.view(foe).hp >= 450);
}

#[test]
fn techies_proximity_mines_charges_spacing_detonation_and_scepter_sign() {
    let (mut s, [hero, foe]) = duel(
        me().level(18)
            .learn(Ab::PROXIMITY_MINES, 3)
            .talent(TalentSlot(1))
            .scepter(),
        pudge_at(700).level(25),
    );
    // Scepter increases cast range from 450 to 750 (verify casting at 700u while rooted).
    let origin = s.view(hero).pos;
    s.hero(hero).control(hero, ControlKind::Root, 1.s());
    s.hero(hero)
        .cast_on(Ab::PROXIMITY_MINES, origin + Vec2::from_ints(0, 700))
        .until_cast();
    s.wait_effect_end(hero, Ef::ROOTED);

    let (p1, p_too_close) = (east(origin, 100), east(origin, 200));
    s.hero(hero).cast_on(Ab::PROXIMITY_MINES, p1).until_cast();
    // Spacing < 350u must refuse to plant a new mine (mine count and charges unchanged).
    let mines0 = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(Ab::PROXIMITY_MINES))
        .count();
    let charges0 = s.view(hero).ability(Ab::PROXIMITY_MINES).charges;
    s.advance(350.ms());
    let _ = s
        .hero(hero)
        .try_cast_on(Ab::PROXIMITY_MINES, Target::Pos(p_too_close));
    s.advance(0.5.s());
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(Ab::PROXIMITY_MINES))
            .count(),
        mines0
    );
    assert_eq!(s.view(hero).ability(Ab::PROXIMITY_MINES).charges, charges0);

    // Plant Minefield Sign at Techies's feet (10u cast range) -> mine under sign is invulnerable.
    s.hero(hero).stop();
    let sign_pos = s.view(hero).pos;
    s.hero(hero)
        .cast_on(Ab::MINEFIELD_SIGN, sign_pos)
        .until_cast();
    s.advance(1.2.s());
    let mine = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(Ab::PROXIMITY_MINES))
        .find(|m| m.pos.within(p1, Fixed::from_int(80)))
        .expect("proximity mine at p1");
    assert!(mine.is_invulnerable());

    // Move enemy onto mine -> primes for 1s and detonates, applying MR reduction debuff.
    let hp0 = s.view(foe).hp;
    s.hero(foe).at(p1);
    s.wait_for_effect(foe, Ef::PROXIMITY_MINE_BURN, 2.s());
    assert!(s.view(foe).hp < hp0);

    // Moving enemy hero inside triggered Scepter Minefield Sign takes move damage.
    let hp1 = s.view(foe).hp;
    s.hero(foe).at(sign_pos);
    s.advance(100.ms());
    s.hero(foe).at(east(sign_pos, 250));
    s.advance(100.ms());
    assert!(s.view(foe).hp < hp1);
}

#[test]
fn techies_shard_mad_barrel_focused_detonate_and_reset_cleanup() {
    let (mut s, [hero, foe]) = duel(me().level(10).shard(), pudge_at(250));
    let aim = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, aim)
        .until_cast();
    s.wait_until(1.5.s(), "M.A.D. barrel planted", |s| {
        s.view(hero).try_ability(Ab::FOCUSED_DETONATE).is_some()
    });
    let barrel = s.wait_summons(hero, Ab::MUTUALLY_ASSURED_DESTRUCTION, 1)[0];

    let mark = s.checkpoint();
    s.hero(hero).cast(Ab::FOCUSED_DETONATE).until_cast();
    // Arming keeps barrel alive for 1.5s fuse before exploding for 255 Magical damage.
    s.advance(1.4.s());
    assert!(s.try_unit_view(barrel).is_some());
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
        .assert_none();
    s.wait_gone(barrel);
    assert_eq!(
        s.events_for(hero)
            .since(mark)
            .damaged(foe)
            .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
            .total(),
        255
    );
    for u in &s.view_of(hero).units {
        assert!(u.abilities.len() <= MAX_ABILITY_SLOTS);
    }

    // Plant mines + sign + barrel, then ResetHero cleans everything up cleanly.
    s.hero(hero)
        .learn(Ab::PROXIMITY_MINES, 1)
        .scepter()
        .refresh();
    let near = s.view(hero).pos;
    s.hero(hero).cast_on(Ab::PROXIMITY_MINES, near).until_cast();
    s.hero(hero).cast_on(Ab::MINEFIELD_SIGN, near).until_cast();
    s.hero(hero)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, aim)
        .until_cast();
    s.hero(hero).reset_hero();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(Ab::PROXIMITY_MINES))
            .count(),
        0
    );
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(Ab::MUTUALLY_ASSURED_DESTRUCTION))
            .count(),
        0
    );
}

#[test]
fn techies_tazer_teardown_keeps_the_other_casters_buff_until_dispel() {
    let (mut s, [hero, foe, second]) = arena_passive([
        me().level(15).learn(Ab::REACTIVE_TAZER, 4),
        pudge_at(250),
        me().east(100).level(15).learn(Ab::REACTIVE_TAZER, 4),
    ]);

    s.hero(hero).cast_on(Ab::REACTIVE_TAZER, hero).until_cast();
    s.hero(second)
        .cast_on(Ab::REACTIVE_TAZER, hero)
        .until_cast();

    // Killing second Techies leaves first Techies's Reactive Tazer intact until basic dispel.
    s.deal_damage(foe, second, 10_000, Dk::Pure);
    s.wait_death(second);
    s.expect_effect(hero, Ef::REACTIVE_TAZER);

    s.dispel(hero, false, true);
    s.expect_no_effect(hero, Ef::REACTIVE_TAZER);
}

#[test]
fn techies_mines_ignore_remote_true_sight_and_become_visible_at_proximity() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(12).learn(Ab::PROXIMITY_MINES, 1),
        pudge_at(650).item(Item::GEM_OF_TRUE_SIGHT),
    ])
    .with_fog()
    .build();
    let at = s.view(hero).pos;
    s.hero(hero).cast_on(Ab::PROXIMITY_MINES, at).until_cast();
    s.advance(1.2.s());
    let mine = s.wait_summons(hero, Ab::PROXIMITY_MINES, 1)[0];
    assert_eq!(s.unit_view(mine).vision_radius, Some(Fixed::from_int(64)));

    // Remote Gem True Sight (650u away, outside mine reveal radius) does NOT show the mine.
    let foe_sees_mine = |s: &TestServer| {
        s.view_of(foe)
            .units()
            .any(|u| u.summoned_by == Some(Inflictor::Ability(Ab::PROXIMITY_MINES)))
    };
    assert!(!foe_sees_mine(&s));

    // Moving within 400u proximity reveals the mine.
    s.hero(foe).at(east(at, 400));
    s.wait_until(0.5.s(), "mine revealed within 400u", foe_sees_mine);
}

#[test]
fn techies_drafted_body_can_plant_and_detonate_through_projected_slots() {
    let (mut s, [hero, foe]) = ad_duel(
        230,
        [Ab::LASER, Ab::REACTIVE_TAZER, Ab::MARCH_OF_THE_MACHINES],
        Ab::REARM,
        |h| h.shard(),
    );

    let aim = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, aim)
        .until_cast();
    s.wait_until(1.5.s(), "drafted M.A.D. barrel planted", |s| {
        s.view(hero).try_ability(Ab::FOCUSED_DETONATE).is_some()
    });
    let barrel = s.wait_summons(hero, Ab::MUTUALLY_ASSURED_DESTRUCTION, 1)[0];

    let mark = s.checkpoint();
    s.hero(hero).cast(Ab::FOCUSED_DETONATE).until_cast();
    assert!(s.try_unit_view(barrel).is_some());
    s.advance(1.4.s());
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
        .assert_none();
    s.wait_gone(barrel);
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
        .positive()
        .assert_any();
}

#[test]
fn techies_queued_mad_cast_uses_the_projected_slot() {
    let (mut s, [hero, foe]) = duel(me().shard(), pudge_at(230));
    let slot_idx = s
        .view(hero)
        .abilities
        .iter()
        .position(|a| a.id == Ab::MUTUALLY_ASSURED_DESTRUCTION)
        .expect("M.A.D. in projected bar");
    assert_eq!(slot_idx, 3);

    s.hero(hero).hold();
    let foe_pos = s.view(foe).pos;
    let order = Order::Cast {
        slot: AbilitySlot(slot_idx as u8),
        target: Target::Pos(foe_pos),
    };
    s.hero(hero).order_queued(order);
    assert_eq!(s.view(hero).queue, [order]);
    s.hero(hero)
        .stop()
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, foe_pos)
        .until_cast();
    s.wait_until(1.5.s(), "M.A.D. barrel planted", |s| {
        s.view(hero).try_ability(Ab::FOCUSED_DETONATE).is_some()
    });
}

#[test]
fn techies_expanded_kit_keeps_unlocked_extras_at_the_wire_limit() {
    let (mut s, [hero, _foe]) = ad_duel(
        230,
        [Ab::STORM_BOLT, Ab::LIGHTNING_BOLT, Ab::STICKY_BOMB],
        Ab::REARM,
        |h| h.level(25).max_abilities().scepter().shard(),
    );

    let at = s.view(hero).pos;
    s.hero(hero)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, at)
        .until_cast();
    s.wait_until(1.5.s(), "barrel planted", |s| {
        s.view(hero).try_ability(Ab::FOCUSED_DETONATE).is_some()
    });
    assert_eq!(s.view(hero).abilities.len(), MAX_ABILITY_SLOTS);
    for id in [
        Ab::NIMBUS,
        Ab::KEEN_TELEPORT,
        Ab::WARP_GRENADE,
        Ab::FOCUSED_DETONATE,
    ] {
        assert!(s.view(hero).try_ability(id).is_some(), "missing {id:?}");
    }
}

#[test]
fn oracle_w23b_mad_skips_aegis_and_reincarnation_and_fires_on_true_death() {
    let verify_intercept_then_true_death =
        |s: &mut TestServer, hero: SeatHandle, foe: SeatHandle| {
            assert_no_ab_dmg(s, hero, foe, Ab::MUTUALLY_ASSURED_DESTRUCTION, |s| {
                s.kill_credited(foe, hero);
                s.advance(2.2.s());
            });
            s.wait_for_respawn(hero, 5.s());

            s.measure(hero, |s| {
                s.kill_credited(foe, hero);
                s.wait_for_damage_on(hero, foe, 2.5.s());
            })
            .damaged(foe)
            .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
            .positive()
            .assert_any();
        };

    // 1. Aegis of the Immortal intercepts lethal blow without M.A.D.; true death drops barrel.
    let (mut s, [hero, foe]) = duel(me().item("item_aegis"), pudge_at(150));
    verify_intercept_then_true_death(&mut s, hero, foe);

    // 2. Wraith King Reincarnation (drafted onto Techies) intercepts lethal blow without M.A.D.
    let (mut ad, [ad_hero, ad_foe]) = ad_duel(
        150,
        [Ab::STICKY_BOMB, Ab::REACTIVE_TAZER, Ab::BLAST_OFF],
        Ab::REINCARNATION,
        |h| h.level(6).learn(Ab::REINCARNATION, 1),
    );
    verify_intercept_then_true_death(&mut ad, ad_hero, ad_foe);
}

#[test]
fn reactive_tazer_can_target_allied_spirit_bear_creep_hero() {
    let (mut s, [hero, _foe, ld]) = arena_facing([
        me().level(6).learn(Ab::REACTIVE_TAZER, 2),
        pudge_at(400),
        Seat::rad(Hero::LONE_DRUID).east(150),
    ]);
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.wait_summons(ld, Ab::SPIRIT_BEAR, 1)[0];
    s.hero(hero)
        .cast_on(Ab::REACTIVE_TAZER, bear)
        .until_effect(bear, Ef::REACTIVE_TAZER);
}

#[test]
fn techies_blast_off_reports_its_nonlethal_pure_self_damage_live_and_in_team_replay() {
    let (mut s, [tech, _axe]) = TestServer::arena([me().learn(Ab::BLAST_OFF, 1), axe_at(450)])
        .with_replay_parity()
        .build();
    let before = s.view(tech).hp;
    let mark = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::BLAST_OFF, arena_east(350))
        .until_damage_on(tech);
    let after = s.view(tech).hp;
    assert!(0 < after && after < before);
    let self_dmg = |e: &EventKind| {
        matches!(
            e,
            EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                kind: Dk::Pure,
                inflictor: Some(Inflictor::Ability(Ab::BLAST_OFF)),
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
    let (mut s, [tech, axe]) = arena_of([me().shard(), Seat::dire(Hero::AXE).at(ARENA_EAST)]);
    s.hero(tech)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, ARENA_WEST)
        .until_cast_within(1.5.s());
    let mark = s.checkpoint();
    s.hero(tech)
        .cast(Ab::FOCUSED_DETONATE)
        .until_cast_within(0.5.s());
    let t0 = s.game_time();
    // 1.5s fuse: zero damage just before 1.5s, 1 blast at 1.5s.
    s.advance(1450.ms());
    s.events_for(tech)
        .since(mark)
        .damaged(axe)
        .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
        .assert_none();
    s.wait_for_damage_on(tech, axe, 150.ms());
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(s.game_time() - t0, 1.5.s(), 0.ms(), "1.5s M.A.D. fuse");
    assert_eq!(
        s.events_for(tech)
            .since(mark)
            .damaged(axe)
            .by(Ab::MUTUALLY_ASSURED_DESTRUCTION)
            .count(),
        1
    );
}

#[test]
fn techies_shard_mad_stays_hidden_from_enemies_before_detonation() {
    let (mut s, [tech, axe]) =
        TestServer::arena([me().shard(), Seat::dire(Hero::AXE).at(ARENA_EAST)])
            .with_fog()
            .build();
    assert!(s.entity_of(axe, tech).is_some());
    let site = arena_offset(130, 0);
    s.hero(tech)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, site)
        .until_cast_within(1.5.s());
    s.advance(2.s());
    let sees_barrel = |seat: SeatHandle| {
        s.view_of(seat).units().any(|u| {
            u.kind == UnitKind::WardCombat
                && u.team == Team::Radiant
                && u.pos.within(site, Fixed::from_int(48))
        })
    };
    assert!(sees_barrel(tech));
    assert!(!sees_barrel(axe));
}

#[test]
fn techies_blast_off_leap_allows_casting_spells_instead_of_self_stun() {
    let (mut s, [techies, _axe]) = arena_of([
        me().level(2)
            .skills(&[(Ab::BLAST_OFF, 1), (Ab::REACTIVE_TAZER, 1)]),
        axe_at(2000),
    ]);
    s.hero(techies)
        .cast_on(Ab::BLAST_OFF, arena_east(800))
        .until_effect(techies, Ef::BLAST_OFF_LEAP);
    s.hero(techies)
        .cast_on(Ab::REACTIVE_TAZER, techies)
        .until_effect(techies, Ef::REACTIVE_TAZER);
}

#[test]
fn techies_proximity_mine_bounty_is_15_gold() {
    let (mut s, [techies, drow]) = TestServer::arena([
        me().level(6).learn(Ab::PROXIMITY_MINES, 1),
        dire(Hero::DROW_RANGER, 900)
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_moon_shard"),
    ])
    .with_fog()
    .build();
    s.hero(techies)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(200))
        .until_cast();
    s.hero(techies).at(arena_east(-1200)).stop();
    s.advance(1.4.s());
    s.hero(drow).at(arena_east(320)).move_to(arena_east(310));
    let mine = s.wait_spawn(drow, "Dire sees priming mine", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::WardCombat
    });
    let (gold0, hp0) = (s.player(drow).gold(), s.view(drow).hp);
    s.hero(drow).attack(mine);
    s.wait_gone(mine);
    assert!(
        s.view(drow).hp >= hp0,
        "mine destroyed rather than detonated"
    );
    assert_eq!(s.player(drow).gold() - gold0, 15);
}
