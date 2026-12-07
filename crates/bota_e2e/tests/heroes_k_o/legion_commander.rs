//! Legion Commander (`npc_dota_hero_legion_commander`, Dota 7.42a) black-box causal E2E tests.

use bota_proto::{
    AbilityId, BarrierKind, ControlKind, EffectId, Fixed, HeroId, ItemId, ModifierSpec,
    RejectReason, TalentSlot, Team, Vec2,
};
use bota_proto::{DraftedKit, SlotId};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs, without_handles};

#[test]
fn overwhelming_odds_scaling_bkb_damage_post_mr_shard_barrier_and_talents() {
    let (mut s, [lc, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::OVERWHELMING_ODDS, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[lc, foe], secs(30.0));

    let c1 = s.spawn_demo_melee_creep(lc, Team::Dire, ARENA_WEST + Vec2::from_ints(150, 50));
    let _c2 = s.spawn_demo_melee_creep(lc, Team::Dire, ARENA_WEST + Vec2::from_ints(150, -50));

    // L4 Overwhelming Odds: 130 + 1*130 hero + 2*20 creeps = 300 raw Magical (219 through 27% MR).
    let as_before = s.view(lc).attack_speed;
    let mark = s.checkpoint();
    s.hero(lc).cast(AbilityId::OVERWHELMING_ODDS).until_hit();
    let log = s.events_for(lc).since(mark);
    assert_eq!(log.damaged(foe).total(), 219);
    assert_eq!(log.damaged_unit(c1.id()).total(), 300);
    assert_eq!(s.view(lc).attack_speed - as_before, 125);

    // 7.42 BKB: 300 * 73% * 40% = 88 damage hits BKB'd enemy, slow is suppressed.
    s.hero(lc).refresh();
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let ms_bkb = s.view(foe).move_speed;
    let bkb_mark = s.checkpoint();
    s.hero(lc).cast(AbilityId::OVERWHELMING_ODDS).until_hit();
    assert_eq!(
        s.events_for(lc).since(bkb_mark).damaged(foe).amounts(),
        [88]
    );
    assert_eq!(s.view(foe).move_speed, ms_bkb);

    // Shard (50% of post-MR hero damage as All barrier) + L10R (+30 AS) + L15L (+35 dmg/hero).
    s.hero(lc)
        .shard()
        .talent(TalentSlot(1))
        .talent(TalentSlot(2))
        .refresh();
    s.hero(lc).cast(AbilityId::OVERWHELMING_ODDS).until_hit();
    // Both creeps died (550 HP vs 300*2); foe has BKB: (130 + 165) * 73% * 40% = 86.14 -> 50% = 43.
    assert_eq!(s.view(lc).barrier_of_kind(BarrierKind::All), 43);
    assert_eq!(s.view(lc).attack_speed - as_before, 155);
}

#[test]
fn press_the_attack_friendly_only_strong_dispel_talent_and_scepter_always_affects_caster() {
    let (mut s, [lc, ally, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::PRESS_THE_ATTACK, 4),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(600, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lc, ally, foe], secs(20.0));

    // Enemy target rejected.
    s.hero(lc)
        .try_cast_on(AbilityId::PRESS_THE_ATTACK, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Strong dispel clears stun & grants +60 HP regen/s and bonus MS.
    s.hero(foe).stun(ally, secs(5.0));
    assert!(s.view(ally).is_stunned());
    let ms_before = s.view(ally).move_speed;
    let regen_before = s.view(ally).hp_regen;
    s.hero(lc)
        .cast_on(AbilityId::PRESS_THE_ATTACK, ally)
        .until_effect(ally, EffectId::PRESS_THE_ATTACK);
    assert!(!s.view(ally).is_stunned());
    assert!(
        (s.view(ally).hp_regen - regen_before - Fixed::from_int(60)).abs()
            <= Fixed::from_ratio(1, 2)
    );
    assert!(s.view(ally).move_speed > ms_before);

    // L15R (+40 regen -> +100) + Scepter always buffs caster even when ally is 600u away (>500u AoE).
    s.hero(lc).talent(TalentSlot(3)).scepter().refresh();
    let self_regen = s.view(lc).hp_regen;
    s.hero(lc)
        .cast_on(AbilityId::PRESS_THE_ATTACK, ally)
        .until_cast();
    let gained = s.view(lc).hp_regen - self_regen;
    assert!(
        (gained - Fixed::from_int(100)).abs() <= Fixed::from_int(2),
        "Scepter PTA must buff caster with +100 regen/s, got {gained:?}"
    );
}

#[test]
fn moment_of_courage_counter_max_as_break_and_outfight_them_ability_cast_stacking() {
    let (mut s, [lc, ally, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::OVERWHELMING_ODDS, 4)
                .learn(AbilityId::PRESS_THE_ATTACK, 4)
                .learn(AbilityId::MOMENT_OF_COURAGE, 4),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(10)
                .learn(AbilityId::WARCRY, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(100, 0))
                .level(20),
        ])
        .build();
    s.hold_all(&[lc, ally, foe]);
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    // Outfight Them! does NOT trigger on plain attacks, triggers & stacks on ability casts.
    let lc_armor_0 = s.view(lc).armor;
    let ally_armor_0 = s.view(ally).armor;
    s.hero(lc).attack(foe).until_hit();
    s.hero(lc).stop();
    assert_eq!(s.view(lc).armor, lc_armor_0);

    s.hero(lc).cast(AbilityId::OVERWHELMING_ODDS).until_cast();
    let lc_armor_1 = s.view(lc).armor;
    assert!(lc_armor_1 > lc_armor_0);
    assert_eq!(s.view(ally).armor, ally_armor_0);

    s.hero(lc)
        .cast_on(AbilityId::PRESS_THE_ATTACK, lc)
        .until_cast();
    assert!(s.view(lc).armor > lc_armor_1);
    assert_eq!(s.view(lc).effect_count(EffectId::OUTFIGHT_THEM_BUFF), 2);
    assert_eq!(s.view(ally).effect_count(EffectId::OUTFIGHT_THEM_BUFF), 0);

    // Ally casts Warcry within 1200u -> buffs ONLY the casting ally, not LC.
    s.hero(ally).cast(AbilityId::WARCRY).until_cast();
    assert_eq!(s.view(ally).effect_count(EffectId::OUTFIGHT_THEM_BUFF), 1);
    assert_eq!(s.view(lc).effect_count(EffectId::OUTFIGHT_THEM_BUFF), 2);

    // Moment of Courage: 4 enemy attacks proc counterattack + cooldown; lingering buff grants max AS.
    s.hero(foe).set_pools(100, 100);
    s.hero(foe).clear_modifiers(foe);
    s.wait_for_status_end(foe, bota_proto::StatusFlags::DISARMED, secs(11.0));
    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        secs(15.0),
    );
    s.hero(lc).attack(foe);
    let foe_hp_before = s.view(foe).hp;
    let mark = s.checkpoint();
    s.hero(foe).attack(lc);
    s.wait_until(secs(4.0), "MoC procs on 4th incoming attack", |s| {
        !s.view(lc).ability_ready(AbilityId::MOMENT_OF_COURAGE)
    });
    s.hero(foe).stop();
    s.hero(lc).stop();
    assert!(s.view(foe).hp < foe_hp_before);
    assert!(
        s.events_for(foe)
            .since(mark)
            .damaged(lc)
            .by_attack()
            .count()
            >= 4,
        "L4 MoC triggers on 4th incoming attack"
    );

    // While LC is disarmed (and targeting foe), lingering MoC buff grants huge attack speed without being consumed.
    s.wait_until(secs(1.0), "MoC off CD", |s| {
        s.view(lc).ability_ready(AbilityId::MOMENT_OF_COURAGE)
    });
    s.hero(lc).set_pools(100, 100);
    s.hero(foe).set_pools(100, 100);
    let as_before = s.view(lc).attack_speed;
    s.hero(lc).control(lc, ControlKind::Disarm, secs(3.0));
    s.hero(lc).attack(foe);
    s.hero(foe).attack(lc);
    s.wait_until(secs(4.0), "MoC lingering max AS", |s| {
        s.view(lc).attack_speed >= as_before + 500
    });
    s.hero(foe).stop();
    s.hero(lc).stop();

    // Break disables Moment of Courage.
    s.wait_for_status_end(lc, bota_proto::StatusFlags::DISARMED, secs(4.0));
    s.wait_until(secs(1.0), "MoC ready before Break", |s| {
        s.view(lc).ability_ready(AbilityId::MOMENT_OF_COURAGE)
    });
    s.hero(lc).set_pools(100, 100);
    s.hero(foe).set_pools(100, 100);
    s.apply_silver_edge_break(lc);
    let brk_mark = s.checkpoint();
    s.hero(lc).attack(foe);
    s.hero(foe).attack(lc);
    s.wait_until(secs(4.0), "5 hits under Break", |s| {
        s.events_for(foe)
            .since(brk_mark)
            .damaged(lc)
            .by_attack()
            .count()
            >= 5
    });
    s.hero(foe).stop();
    s.hero(lc).stop();
    assert!(s.view(lc).ability_ready(AbilityId::MOMENT_OF_COURAGE));
}

#[test]
fn duel_taunt_overwhelming_odds_l25_flat_cd_sr_sync_and_linkens() {
    let (mut s, [lc, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::OVERWHELMING_ODDS, 4)
                .learn(AbilityId::PRESS_THE_ATTACK, 4)
                .learn(AbilityId::DUEL, 3)
                .scepter()
                .talent(TalentSlot(6)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(20)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_all(&[lc, foe]);

    // Duel pierces BKB and taunts both; Overwhelming Odds IS castable during Duel.
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    s.hero(lc)
        .cast_on(AbilityId::DUEL, foe)
        .until_effect(foe, EffectId::DUEL);
    assert!(s.view(lc).is_taunted() && s.view(foe).is_taunted());
    s.hero(lc)
        .cast(AbilityId::OVERWHELMING_ODDS)
        .until_effect(lc, EffectId::OVERWHELMING_ODDS);

    // Winning Duel grants +30 permanent damage, Scepter Press the Attack, and L25L -25s flat CD.
    let dmg_before = s.view(lc).attack_damage;
    let cd_before = s.view(lc).ability_cooldown_remaining(AbilityId::DUEL);
    let t_before = s.game_time();
    s.hero(foe).set_pools(1, 100);
    s.wait_for_death(foe, secs(3.0));
    assert!(!s.view(lc).has_effect(EffectId::DUEL));
    assert_eq!(s.view(lc).attack_damage, dmg_before + 30);
    assert!(s.view(lc).has_effect(EffectId::PRESS_THE_ATTACK));
    let elapsed = s.game_time() - t_before;
    let cd_after = s.view(lc).ability_cooldown_remaining(AbilityId::DUEL);
    let dropped = cd_before.saturating_sub(cd_after + elapsed);
    assert!(
        dropped >= secs(24.5) && dropped <= secs(25.5),
        "L25L must subtract flat 25s from Duel cooldown (dropped {dropped:?})"
    );

    // Linken's Sphere blocks Duel (tested after BKB Duel so global Refresh doesn't reset Linken's).
    s.hero(foe)
        .respawn()
        .at(ARENA_WEST + Vec2::from_ints(150, 0))
        .hold();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(lc).refresh();
    s.hero(lc).cast_on(AbilityId::DUEL, foe).until_cast();
    assert!(!s.view(lc).has_effect(EffectId::DUEL));

    // ResetHero clears permanent Duel damage boost.
    s.hero(lc).reset_hero();
    assert!(!s.view(lc).has_effect(EffectId::DUEL_DAMAGE_BOOST));
}

#[test]
fn legion_commander_abilities_work_on_non_lc_body_ability_draft_and_deterministic() {
    let run = || {
        let kits = vec![
            DraftedKit::new(
                SlotId(0),
                vec![
                    AbilityId::OVERWHELMING_ODDS,
                    AbilityId::WARCRY,
                    AbilityId::OUTFIGHT_THEM,
                    AbilityId::GODS_STRENGTH,
                ],
            ),
            DraftedKit::new(
                SlotId(1),
                vec![
                    AbilityId::MEAT_HOOK,
                    AbilityId::ROT,
                    AbilityId::FLESH_HEAP,
                    AbilityId::DISMEMBER,
                ],
            ),
        ];
        let (mut s, [sven, foe]) = TestServer::builder()
            .arena_defaults()
            .seed(7)
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::OVERWHELMING_ODDS, 4),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(150, 0))
                    .item(ItemId::LOTUS_ORB),
            ])
            .build();
        let hp_before = s.view(foe).hp;
        let armor_before = s.view(sven).armor;
        s.hero(sven).cast(AbilityId::OVERWHELMING_ODDS).until_hit();
        assert!(s.view(foe).hp < hp_before);
        assert!(s.view(sven).armor > armor_before);
        without_handles(s.view_of(sven).as_view())
    };
    assert_eq!(run(), run());
}

#[test]
fn duel_shortened_by_target_status_resistance_ends_together_for_both() {
    let (mut s, [lc, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DUEL, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.set_status_resist(foe, 7500, secs(10.0));
    s.hero(lc)
        .cast_on(AbilityId::DUEL, foe)
        .until_effect(foe, EffectId::DUEL);

    let foe_left = s.view(foe).effect_remaining(EffectId::DUEL).unwrap();
    let lc_left = s.view(lc).effect_remaining(EffectId::DUEL).unwrap();
    assert!(
        foe_left <= secs(1.05),
        "target 75% SR shortens 4s Duel to ~1s: {foe_left:?}"
    );
    assert_eq!(lc_left, foe_left);
    s.wait_for_effect_end(foe, EffectId::DUEL, secs(2.0));
    assert!(!s.view(lc).has_effect(EffectId::DUEL));
}

#[test]
fn duel_ignores_caster_status_resistance() {
    let (mut s, [lc, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DUEL, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.set_status_resist(lc, 7500, secs(10.0));
    s.hero(lc)
        .cast_on(AbilityId::DUEL, foe)
        .until_effect(foe, EffectId::DUEL);

    let foe_left = s.view(foe).effect_remaining(EffectId::DUEL).unwrap();
    let lc_left = s.view(lc).effect_remaining(EffectId::DUEL).unwrap();
    assert!(
        foe_left >= secs(3.5),
        "caster SR must not shorten 4s Duel: {foe_left:?}"
    );
    assert_eq!(lc_left, foe_left);
}

#[test]
fn force_staff_blocked_on_legion_commander_during_duel() {
    use bota_proto::{AbilityId, EffectId, HeroId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, secs};
    // PATH-18: Force Staff blocked on Legion Commander during Duel.
    let (mut srv18, [lc, cm18, sven18]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DUEL, 1),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(-150, 0))
                .item(item("item_force_staff")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    srv18.hero(lc).cast_on(AbilityId::DUEL, sven18);
    srv18.wait_until(secs(1.0), "LC enters Duel", |s| {
        s.view(lc).has_effect(EffectId::DUEL)
    });
    let lc_pos0 = srv18.view(lc).pos;
    srv18.hero(cm18).use_item_on(item("item_force_staff"), lc);
    srv18.advance(secs(0.7));
    assert_eq!(
        srv18.view(lc).pos,
        lc_pos0,
        "PATH-18: Force Staff must not push Legion Commander out of Duel"
    );
}

#[test]
fn press_the_attack_keeps_each_overlapping_casts_movement_bonus() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lc, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(8150, 5000)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(9200, 5000)),
        ])
        .build();
    let base = s.view(axe).move_speed;
    s.hero(lc)
        .cast_on(AbilityId::PRESS_THE_ATTACK, axe)
        .until_effect(axe, EffectId::PRESS_THE_ATTACK);
    let single = s.view(axe).move_speed;
    assert!(single > base);
    s.hero(lc).refresh_hero(true, false);
    s.hero(lc)
        .cast_on(AbilityId::PRESS_THE_ATTACK, axe)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.2));
    let expected = single + (single - base);
    assert!((s.view(axe).move_speed - expected).abs() <= Fixed::from_ratio(1, 100));
}

#[test]
fn scepter_press_the_attack_can_cleanse_an_ally_by_targeting_the_ground() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lc, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(8350, 5000)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(9200, 5000)),
        ])
        .build();
    s.hero(axe).stun(axe, secs(5.0));
    assert!(s.view(axe).is_stunned());
    s.hero(lc)
        .cast_on(AbilityId::PRESS_THE_ATTACK, Vec2::from_ints(8300, 5000))
        .until_effect(axe, EffectId::PRESS_THE_ATTACK);
    assert!(!s.view(axe).is_stunned());
}

#[test]
fn legion_commander_can_cast_press_the_attack_during_duel() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lc, axe]) = TestServer::arena_duel_at(HeroId::LEGION_COMMANDER, HeroId::AXE, 140);
    s.hero(lc)
        .level(7)
        .learn(AbilityId::DUEL, 1)
        .learn(AbilityId::PRESS_THE_ATTACK, 1)
        .cast_on(AbilityId::DUEL, axe)
        .until_effect(lc, EffectId::DUEL);
    assert!(
        !s.view(lc).has_status(StatusFlags::SILENCED),
        "Duel does not silence caster"
    );
    s.hero(lc)
        .try_cast_on(AbilityId::PRESS_THE_ATTACK, lc)
        .expect_accepted();
    s.wait_for_effect(lc, EffectId::PRESS_THE_ATTACK, secs(0.5));
}

#[test]
fn legion_commander_moment_of_courage_waits_until_lc_is_attacking() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lc, sniper]) =
        TestServer::arena_duel_at(HeroId::LEGION_COMMANDER, HeroId::SNIPER, 450);
    s.hero(lc).learn(AbilityId::MOMENT_OF_COURAGE, 4);
    s.hero(sniper)
        .item("item_hyperstone")
        .item("item_hyperstone");
    let mark = s.checkpoint();
    s.hero(sniper).attack(lc);
    s.assert_stays(secs(4.0), "MoC does not trigger while LC is idle", |s| {
        s.view(lc)
            .ability_cooldown_remaining(AbilityId::MOMENT_OF_COURAGE)
            == secs(0.0)
            && !s.view(lc).has_effect(EffectId::MOMENT_OF_COURAGE_LIFESTEAL)
    });
    assert!(s.events_for(lc).since(mark).damaged(lc).count() >= 4);
}

#[test]
fn legion_commander_moment_of_courage_lifesteal_not_amplified_by_holy_locket() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [lc, axe]) = TestServer::arena_duel_at(HeroId::LEGION_COMMANDER, HeroId::AXE, 120);
    s.hero(lc)
        .level(15)
        .learn(AbilityId::MOMENT_OF_COURAGE, 4)
        .item("item_holy_locket")
        .set_pools(50, 100);
    for _ in 0..4 {
        s.hero(axe).item("item_vitality_booster");
    }
    s.hero(axe).item("item_hyperstone").item("item_hyperstone");
    let lc_id = s.view(lc).id;
    let axe_for_lc = s.entity_of(lc, axe).expect("LC sees Axe");
    s.hero(lc).attack(axe);
    s.hero(axe).attack(lc);
    let mut observed = None;
    for _ in 0..180 {
        let mark = s.checkpoint();
        s.advance(ms(34));
        let evs = s.events_for(lc).since(mark);
        if let Some(healed) = evs.all().find_map(|ev| match ev.kind {
            EventKind::Healed {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::MOMENT_OF_COURAGE)),
                amount,
                ..
            } if target == lc_id => Some(amount),
            _ => None,
        }) {
            let dmg = evs
                .all()
                .find_map(|ev| match ev.kind {
                    EventKind::Damaged {
                        source: Some(src),
                        target,
                        amount,
                        ..
                    } if src == lc_id && target == axe_for_lc => Some(amount),
                    _ => None,
                })
                .unwrap_or(0);
            if dmg > 0 {
                observed = Some((dmg, healed));
                break;
            }
        }
    }
    let (dmg, healed) = observed.expect("MoC counterattack lifesteal landed");
    assert!(
        (healed - dmg * 85 / 100).abs() <= 2,
        "dmg={dmg}, healed={healed}"
    );
}

/// H2-052: Legion Commander `Outfight Them!` (innate) must buff ONLY the hero who cast the spell,
/// NOT Legion Commander or other bystanders (live Dota 7.42a confirmed).
#[test]
fn legion_commander_outfight_them_buffs_only_casting_hero() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [lc, sven, lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER),
        Seat::rad(HeroId::SVEN)
            .east(150)
            .level(6)
            .learn(AbilityId::GODS_STRENGTH, 1),
        Seat::rad(HeroId::LION).east(300),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(sven)
        .cast(AbilityId::GODS_STRENGTH)
        .until_effect(sven, EffectId::OUTFIGHT_THEM_BUFF);
    s.expect_no_effect(lc, EffectId::OUTFIGHT_THEM_BUFF);
    s.expect_no_effect(lion, EffectId::OUTFIGHT_THEM_BUFF);
}
