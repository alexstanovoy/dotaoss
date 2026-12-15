//! Protocol-only causal E2E tests for Wraith King (`npc_dota_hero_skeleton_king`).

use dotaoss_scenarios::helpers::prelude::*;
use std::time::Duration;

use dotaoss_core::exact_attack_speed;
use dotaoss_proto::RejectReason;

fn me() -> Seat {
    Seat::rad(Hero::WRAITH_KING)
}

#[test]
fn wraithfire_blast_projectile_stun_dot_slow_skeleton_focus_talents_and_linkens() {
    let (mut s, [wk, foe]) = duel(
        me().level(15)
            .skills(&[(Ab::WRAITHFIRE_BLAST, 4), (Ab::BONE_GUARD, 4)]),
        pudge_at(360),
    );
    let ms0 = s.view(foe).move_speed;

    // L4 Wraithfire Blast: 103 post-MR impact, 1.8s stun, then 2.0s -20% slow + 2x 59 DoT.
    let impact = s
        .measure(wk, |s| {
            s.hero(wk)
                .cast_on(Ab::WRAITHFIRE_BLAST, foe)
                .until_effect(foe, Ef::WRAITHFIRE_BLAST_DOT);
        })
        .damaged(foe)
        .by(Ab::WRAITHFIRE_BLAST)
        .amounts();
    assert!(s.view(foe).is_stunned() && s.view(foe).move_speed < ms0);
    assert_eq!(impact, [103]);

    // During 1.8s stun, no DoT ticks fire yet.
    assert_no_ab_dmg(&mut s, wk, foe, Ab::WRAITHFIRE_BLAST, |s| {
        s.wait_for_status_end(foe, Sf::STUNNED, 2.2.s());
    });
    s.expect_effect(foe, Ef::WRAITHFIRE_BLAST_DOT);

    // Post-stun 2.0s DoT deals two 1.0s ticks of 59 each.
    let dot_hits = s
        .measure(wk, |s| {
            s.wait_for_effect_end(foe, Ef::WRAITHFIRE_BLAST_DOT, 2.5.s());
        })
        .damaged(foe)
        .by(Ab::WRAITHFIRE_BLAST)
        .amounts();
    assert_eq!(dot_hits, [59, 59]);

    // 4 creep kills -> 2 Bone Guard skeletons; Wraithfire Blast buffs skeletons (+25 AS, +MS).
    for i in 0..4 {
        let c = s.spawn_demo_melee_creep(
            wk,
            Team::Dire,
            ARENA_WEST + Vec2::from_ints(120 + i * 20, 120),
        );
        s.kill_unit_attributed(wk, c);
        s.wait_for_unit_gone(c, 1.s());
    }
    s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
    let skels = s.wait_summons(wk, Ab::BONE_GUARD, 2);
    let skel_as0 = exact_attack_speed(s.unit_view(skels[0]).as_view());
    let skel_ms0 = s.unit_view(skels[0]).move_speed;

    // L10L (+2s DoT -> 4s) and L15R (+0.4s stun -> 2.2s) -> total duration ~6.2s (> 5.8s).
    s.hero(wk)
        .talent(TalentSlot(0))
        .talent(TalentSlot(3))
        .refresh_hero(true, true)
        .cast_on(Ab::WRAITHFIRE_BLAST, foe)
        .until_cast();
    s.wait_for_unit_effect(skels[0], Ef::WRAITHFIRE_BLAST_SKELETON_BUFF, 1.s());
    s.wait_for_effect(foe, Ef::WRAITHFIRE_BLAST_DOT, 2.s());
    assert_eq!(
        exact_attack_speed(s.unit_view(skels[0]).as_view()),
        skel_as0 + Fixed::from_int(25)
    );
    assert!(s.unit_view(skels[0]).move_speed > skel_ms0);
    assert!(
        s.view(foe)
            .effect_duration(Ef::WRAITHFIRE_BLAST_DOT)
            .unwrap()
            >= 5.8.s()
    );

    // Linken's Sphere blocks Wraithfire Blast on impact.
    s.dispel(foe, true, false);
    s.hero(foe).item(Item::LINKENS_SPHERE);
    s.hero(wk)
        .refresh_hero(true, true)
        .cast_on(Ab::WRAITHFIRE_BLAST, foe)
        .until_cast();
    s.wait_for_no_projectiles(wk, 1.5.s());
    s.expect_no_effect(foe, Ef::WRAITHFIRE_BLAST_DOT);
}

#[test]
fn bone_guard_charges_break_skeleton_reincarnation_invis_and_l20_min_spawn() {
    let (mut s, [wk, foe, lion]) = arena_passive([
        me().level(20).learn(Ab::BONE_GUARD, 4),
        pudge_at(1500),
        dire(Hero::LION, 200),
    ]);
    assert_eq!(s.view(wk).effect_stacks(Ef::BONE_GUARD).unwrap_or(0), 0);

    // 1 creep kill = 0.5 charge (0 full); 2nd = 1 charge; enemy hero kill = +2 (total 3).
    let c1 = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(120));
    let c2 = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(140));
    s.kill_unit_attributed(wk, c1);
    s.wait_for_unit_gone(c1, 1.s());
    assert_eq!(s.view(wk).effect_stacks(Ef::BONE_GUARD).unwrap_or(0), 0);
    s.kill_unit_attributed(wk, c2);
    s.wait_for_unit_gone(c2, 1.s());
    assert_eq!(s.view(wk).effect_stacks(Ef::BONE_GUARD), Some(1));
    s.kill_attributed(wk, lion);
    s.wait_death(lion);
    assert_eq!(s.view(wk).effect_stacks(Ef::BONE_GUARD), Some(3));

    // While Broken, creep kills grant 0 charges.
    s.break_passives(wk, 5.s());
    for dx in [120, 140] {
        let c = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(dx));
        s.kill_unit_attributed(wk, c);
        s.wait_for_unit_gone(c, 1.s());
    }
    assert_eq!(s.view(wk).effect_stacks(Ef::BONE_GUARD), Some(3));

    // Cast Bone Guard consumes 3 charges, spawns 3 skeletons (+15 dmg = 44), each reincarnates ONCE.
    s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
    assert_eq!(s.view(wk).effect_stacks(Ef::BONE_GUARD).unwrap_or(0), 0);
    let skels = s.wait_summons(wk, Ab::BONE_GUARD, 3);
    let skel = skels[0];
    assert_eq!(s.unit_view(skel).attack_damage_min, 29 + 15);

    s.deal_damage_unit(foe, skel, 5000, Dk::Pure);
    assert!(s.unit_view(skel).is_out_of_game() && s.unit_view(skel).is_invulnerable());
    s.wait_until(3.5.s(), "skeleton reincarnates", |s| {
        !s.unit_view(skel).is_out_of_game()
    });
    assert_eq!(s.unit_view(skel).hp, s.unit_view(skel).max_hp);
    s.deal_damage_unit(foe, skel, 5000, Dk::Pure);
    s.wait_for_unit_gone(skel, 1.s());

    // 0 charges without L20L spawns 0; with L20L (slot 4) spawns 5 skeletons.
    let count_skels = |s: &TestServer| summons(s, wk, Ab::BONE_GUARD).len();
    let before_zero = count_skels(&s);
    s.hero(wk).refresh_hero(true, true);
    s.hero(wk).try_cast(Ab::BONE_GUARD).allow_rejected();
    s.advance(0.3.s());
    assert_eq!(count_skels(&s), before_zero);
    s.hero(wk)
        .refresh_hero(true, true)
        .talent(TalentSlot(4))
        .cast(Ab::BONE_GUARD)
        .until_cast();
    assert_eq!(count_skels(&s), before_zero + 5);

    // Idle Bone Guard skeletons do NOT acquire an invisible hero in fog until revealed.
    let (mut sf, [wkf, svenf]) = TestServer::arena([
        me().level(20)
            .learn(Ab::BONE_GUARD, 4)
            .talent(TalentSlot(4)),
        sven_at(350).item("item_invis_sword"),
    ])
    .with_fog()
    .with_spectator()
    .facing_each_other()
    .passive()
    .build();
    sf.hero(svenf).use_item("item_invis_sword").until_cast();
    sf.wait_until(1.s(), "Sven invisible", |s| s.view(svenf).is_invisible());
    assert_no_dmg(&mut sf, svenf, svenf, |s| {
        s.hero(wkf).cast(Ab::BONE_GUARD).until_cast();
        s.advance(1.5.s());
    });
    let m_dust = sf.checkpoint();
    sf.hero(wkf)
        .item(Item::DUST_OF_APPEARANCE)
        .use_item(Item::DUST_OF_APPEARANCE)
        .until_cast();
    sf.wait_until(3.s(), "skeletons acquire revealed Sven", |s| {
        s.events_for(wkf).since(m_dust).damaged(svenf).total() > 0
    });
}

#[test]
fn mortal_strike_cooldown_crit_shard_pure_curse_lifesteal_and_l25_talent() {
    let (mut s, [wk, foe]) = arena_facing([
        me().level(25)
            .learn(Ab::MORTAL_STRIKE, 4)
            .shard()
            .pools(25, 100),
        pudge_at(150).passive(),
    ]);

    // Off-CD Mortal Strike: 280% crit (>= 220 dmg), 5.0s CD, applies 3.0s Shard curse.
    let crit_dealt = s
        .measure(wk, |s| {
            s.hero(wk).attack(foe).until_hit().stop();
        })
        .damaged(foe)
        .total();
    assert!(crit_dealt >= 220, "crit_dealt={crit_dealt}");
    // Stop spends one frame after the crit.
    assert_eq!(
        s.view(wk).ability(Ab::MORTAL_STRIKE).cooldown_left,
        dotaoss_proto::Ticks::new(5 * 30 - 1)
    );
    s.expect_effect(foe, Ef::MORTAL_STRIKE_CURSE);

    // While on CD, follow-up attack is a plain 100% hit.
    let plain_dealt = s
        .measure(wk, |s| {
            s.hero(wk).attack(foe).until_hit().stop();
        })
        .damaged(foe)
        .total();
    assert!(plain_dealt * 2 < crit_dealt);

    // After 3.0s, Shard curse pops for 75% of initial crit as Pure damage & heals WK via lifesteal.
    s.hero(wk).set_pools(25, 100);
    let wk_hp0 = s.view(wk).hp;
    let curse_dmg = s
        .measure(wk, |s| {
            s.wait_for_effect_end(foe, Ef::MORTAL_STRIKE_CURSE, 3.5.s());
        })
        .damaged(foe)
        .total();
    assert_eq!(curse_dmg, crit_dealt * 75 / 100);
    assert!(s.view(wk).hp > wk_hp0 + 30);

    // L25R (slot 7: -2s Mortal Strike CD -> 3.0s).
    s.hero(wk)
        .talent(TalentSlot(7))
        .refresh_hero(true, true)
        .attack(foe)
        .until_hit()
        .stop();
    // Stop spends one frame after the crit.
    assert_eq!(
        s.view(wk).ability(Ab::MORTAL_STRIKE).cooldown_left,
        dotaoss_proto::Ticks::new(3 * 30 - 1)
    );
}

#[test]
fn vampiric_spirit_lifesteal_wraith_delay_scepter_ally_aura_and_break() {
    let (mut s, [wk, foe]) = duel(me(), pudge_at(200));
    assert_eq!(s.view(wk).ability_level(Ab::VAMPIRIC_SPIRIT), Some(1));
    s.hero(wk).reset_hero();
    assert_eq!(s.view(wk).ability_level(Ab::VAMPIRIC_SPIRIT), Some(1));

    s.hero(wk).at(ARENA_WEST).level(12).talent(TalentSlot(1)); // L10R +8% lifesteal
    let base_as = exact_attack_speed(s.view(wk).as_view());

    s.hero(wk).set_pools(10, 100);
    s.hit_with_dagon(foe, wk);
    assert!(s.is_alive(wk) && s.view(wk).hp == 1 && s.view(wk).is_phased());
    s.expect_effect(wk, Ef::WRAITH_DELAY);
    assert_eq!(
        exact_attack_speed(s.view(wk).as_view()),
        base_as + Fixed::from_int(55)
    );

    // Extra fatal hits keep WK at 1 HP; expiry kills credited to original killer.
    s.deal_damage(foe, wk, 5_000, Dk::Pure);
    assert!(s.is_alive(wk) && s.view(wk).hp == 1);
    s.wait_for_death(wk, 6.s());
    assert_eq!(s.player(foe).kills, 1);

    // Scepter ally aura AND Break (Break disables lifesteal only, NOT Wraith Delay).
    let (mut s2, [wk2, foe2, ally2]) = arena_passive([
        me().level(12).scepter(),
        pudge_at(200),
        Seat::rad(Hero::SVEN).east(400),
    ]);
    let ally_as0 = exact_attack_speed(s2.view(ally2).as_view());
    s2.break_passives(wk2, 5.s());
    assert!(s2.view(wk2).is_broken());

    s2.deal_damage(foe2, ally2, 10_000, Dk::Pure);
    assert!(s2.is_alive(ally2));
    s2.expect_effect(ally2, Ef::WRAITH_DELAY);
    assert_eq!(
        exact_attack_speed(s2.view(ally2).as_view()),
        ally_as0 + Fixed::from_int(55)
    );
    s2.deal_damage(foe2, wk2, 10_000, Dk::Pure);
    assert!(s2.is_alive(wk2));
    s2.expect_effect(wk2, Ef::WRAITH_DELAY);
}

#[test]
fn reincarnation_passive_self_cast_slow_skeletons_aegis_priority_scepter_and_l25_blast() {
    let (mut s, [wk, foe, ally]) = arena_passive([
        me().level(25)
            .skills(&[
                (Ab::WRAITHFIRE_BLAST, 4),
                (Ab::BONE_GUARD, 4),
                (Ab::MORTAL_STRIKE, 4),
                (Ab::REINCARNATION, 3),
            ])
            .talent(TalentSlot(6)) // L25L Reincarnation casts Wraithfire Blast
            .scepter()
            .item(Item::AEGIS),
        pudge_at(300).level(25).item(Item::MAGIC_STICK),
        Seat::rad(Hero::SVEN).east(-250),
    ]);

    // Passive Reincarnation triggers BEFORE Aegis, slows foe, spawns 4 skeletons, fires L25 Blast.
    s.deal_damage(foe, wk, 10_000, Dk::Pure);
    assert!(!s.is_alive(wk) && s.player(wk).deaths == 0);
    s.expect_effect(foe, Ef::REINCARNATE_SLOW);
    assert_eq!(s.wait_summons(wk, Ab::BONE_GUARD, 4).len(), 4);
    s.wait_effect(foe, Ef::WRAITHFIRE_BLAST_DOT);
    assert!(s.view(foe).is_stunned());

    s.wait_for_respawn(wk, 3.5.s());
    assert_eq!(s.view(wk).hp, s.view(wk).max_hp);
    assert!(s.view(wk).has_item(Item::AEGIS));
    // Rank 3 starts at 120s, less 10s from Scepter and 3s spent dead.
    assert_eq!(
        s.view(wk).ability_cooldown_remaining(Ab::REINCARNATION),
        (120 - 10 - 3).s()
    );

    // Active self-cast Reincarnation rejects ally target and charges enemy Magic Stick.
    s.hero(wk).refresh_hero(true, true);
    s.dispel(foe, true, false);
    s.hero(wk)
        .try_cast_on(Ab::REINCARNATION, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
    let stick0 = s.view(foe).item(Item::MAGIC_STICK).charges;
    s.hero(wk).cast_on(Ab::REINCARNATION, wk).until_cast();
    s.expect_effect(foe, Ef::REINCARNATE_SLOW);
    assert_eq!(
        s.view(foe).item(Item::MAGIC_STICK).charges,
        stick0.map(|c| c + 1)
    );
}

#[test]
fn wraith_king_wraith_delay_reduces_respawn_timer_by_wraith_duration() {
    let measure_respawn = |hero: Hero| -> Duration {
        let (mut s, [victim, lina]) = arena_of([
            Seat::rad(hero).level(10).pools(1, 100),
            dire(Hero::LINA, 300).level(6).learn(Ab::LAGUNA_BLADE, 1),
        ]);
        s.hero(lina).cast_on(Ab::LAGUNA_BLADE, victim);
        s.wait_until(6.s(), "victim enters respawn", |s| {
            s.player(victim).respawn_remaining() > Duration::ZERO
        });
        s.player(victim).respawn_remaining()
    };
    let (plain, wk) = (
        measure_respawn(Hero::AXE),
        measure_respawn(Hero::WRAITH_KING),
    );
    assert!(wk + 3.s() <= plain, "plain={plain:?}, wk={wk:?}");
}

#[test]
fn wraith_king_shard_reincarnation_skips_skeletons_when_bone_guard_is_unlearned() {
    let (mut s, [wk, _axe]) = arena_of([
        me().level(6).shard().learn(Ab::REINCARNATION, 1).held(),
        axe_at(1200),
    ]);
    let count_rad = |s: &TestServer| {
        s.view_of(wk)
            .units()
            .filter(|u| {
                u.team == Team::Radiant && !matches!(u.kind, UnitKind::Hero | UnitKind::Courier)
            })
            .count()
    };
    let before = count_rad(&s);
    s.hero(wk).cast(Ab::REINCARNATION).until_cast();
    s.advance(1.s());
    assert_eq!(count_rad(&s).saturating_sub(before), 0);
}

#[test]
fn wraith_king_wraithfire_blast_dot_and_slow_start_after_stun_ends() {
    let (mut s, [wk, axe]) = arena_of([me().level(8).learn(Ab::WRAITHFIRE_BLAST, 4), axe_at(250)]);
    s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, axe).until_cast();
    s.wait_for_status(axe, Sf::STUNNED, 1.5.s());
    s.wait_for_status_end(axe, Sf::STUNNED, 2.5.s());
    s.advance(1.83.s());
    s.expect_effect(axe, Ef::WRAITHFIRE_BLAST_DOT);
    s.advance(350.ms());
    s.expect_no_effect(axe, Ef::WRAITHFIRE_BLAST_DOT);
}

/// [Track 2 / Run #1 C0065] Wraith King Bone Guard is castable at 0 charges (spends mana & goes on CD).
///
/// - Dota `7.42a`: casting `skeleton_king_bone_guard` at 0 charges succeeds (spends mana).
/// - `DotaOSS`: refuses cast when `charges == 0` (mana unchanged).
/// - Root cause: `crates/dotaoss_server/src/game/systems/wraith_king.rs:172-176`.
#[test]
fn dotaoss_bug_wraith_king_bone_guard_castable_at_zero_charges() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [wk, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_skeleton_king"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("skeleton_king_bone_guard"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let mp0 = s.observe(wk).mana.into_inner();
    s.hero(wk).cast(ab("skeleton_king_bone_guard"));
    s.advance(0.6.s());

    // Dota 7.42a: spends Bone Guard mana (70 -> mp0 - ~70); DotaOSS refuses cast (mana == mp0).
    s.observe(wk).mana.assert_lt(mp0 - 40);
}
