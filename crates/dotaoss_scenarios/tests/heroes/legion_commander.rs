//! Legion Commander (`npc_dota_hero_legion_commander`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_core::heroes::legion_commander::data::{
    LEGION_COMMANDER_OUTFIGHT_THEM_V, LEGION_COMMANDER_OVERWHELMING_ODDS_V,
};
use dotaoss_proto::{
    AbilityId as Ab, BarrierKind, ControlKind, DraftedKit, EffectId as Ef, Fixed, HeroId, ItemId,
    ModifierSpec, RejectReason, SlotId, StatusFlags as Sf, TalentSlot, Team,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    without_handles,
};

use dotaoss_scenarios::helpers::{
    ally, arena_facing, arena_passive, dire, duel_vs_pudge, pudge_kit, rad,
};

fn lc_duel(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    duel_vs_pudge(HeroId::LEGION_COMMANDER, lvl, skills, dx)
}

fn pta_trio(axe_dx: i32, scepter: bool) -> (TestServer, [SeatHandle; 3]) {
    let mut lc = Seat::rad(HeroId::LEGION_COMMANDER)
        .level(18)
        .max_abilities()
        .refresh();
    if scepter {
        lc = lc.scepter();
    }
    TestServer::arena([
        lc,
        Seat::rad(HeroId::AXE).east(axe_dx),
        Seat::dire(HeroId::SVEN).east(1200),
    ])
    .build()
}

#[test]
fn overwhelming_odds_scaling_bkb_damage_post_mr_shard_barrier_and_talents() {
    let (mut s, [lc, foe]) = arena_passive([
        rad(HeroId::LEGION_COMMANDER, 15, &[(Ab::OVERWHELMING_ODDS, 4)]),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .item("item_black_king_bar"),
    ]);

    let c1 = s.spawn_demo_melee_creep(lc, Team::Dire, arena_offset(150, 50));
    let _c2 = s.spawn_demo_melee_creep(lc, Team::Dire, arena_offset(150, -50));

    // L4 Overwhelming Odds: 130 + 1*130 hero + 2*20 creeps = 300 raw Magical (219 through 27% MR).
    let as_before = s.view(lc).attack_speed;
    let res = s.hero(lc).cast(Ab::OVERWHELMING_ODDS).capture_hit();
    assert_eq!((res.damage_on(foe), res.damage_on(c1)), (219, 300));
    assert_eq!(s.view(lc).attack_speed - as_before, 125);

    // 7.42 BKB: 300 * 73% * 40% = 88 damage hits BKB'd enemy, slow is suppressed.
    s.hero(lc).refresh();
    s.activate_bkb(foe);
    let ms_bkb = s.view(foe).move_speed;
    assert_eq!(
        s.hero(lc)
            .cast(Ab::OVERWHELMING_ODDS)
            .capture_hit()
            .amounts_on(foe),
        [88]
    );
    assert_eq!(s.view(foe).move_speed, ms_bkb);

    // Shard (50% of post-MR hero damage as All barrier) + L10R (+30 AS) + L15L (+35 dmg/hero).
    s.hero(lc)
        .shard()
        .talent(TalentSlot(1))
        .talent(TalentSlot(2))
        .refresh()
        .cast(Ab::OVERWHELMING_ODDS)
        .until_hit();
    assert_eq!(
        (
            s.view(lc).barrier_of_kind(BarrierKind::All),
            s.view(lc).attack_speed - as_before
        ),
        (43, 155)
    );
}

#[test]
fn press_the_attack_friendly_only_strong_dispel_talent_and_scepter_always_affects_caster() {
    let (mut s, [lc, friend, foe]) = TestServer::arena([
        rad(HeroId::LEGION_COMMANDER, 15, &[(Ab::PRESS_THE_ATTACK, 4)]),
        Seat::rad(HeroId::SVEN).east(600),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();

    s.hero(lc)
        .try_cast_on(Ab::PRESS_THE_ATTACK, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Strong dispel clears stun & grants +60 HP regen/s and bonus MS.
    s.hero(foe).stun(friend, 5.s());
    s.expect_status(friend, Sf::STUNNED);
    let (ms_before, regen_before) = (s.view(friend).move_speed, s.view(friend).hp_regen);
    s.hero(lc)
        .cast_on(Ab::PRESS_THE_ATTACK, friend)
        .until_effect(friend, Ef::PRESS_THE_ATTACK);
    s.expect_no_status(friend, Sf::STUNNED);
    assert_eq!(s.view(friend).hp_regen - regen_before, Fixed::from_int(60));
    assert!(s.view(friend).move_speed > ms_before);

    // L15R (+40 regen -> +100) + Scepter always buffs caster even when ally is 600u away (>500u AoE).
    s.hero(lc).talent(TalentSlot(3)).scepter().refresh();
    let self_regen = s.view(lc).hp_regen;
    s.hero(lc)
        .cast_on(Ab::PRESS_THE_ATTACK, friend)
        .until_cast();
    // The level 15 talent raises the rate to 100 HP/s. Each of the 30 grants truncates.
    assert_eq!(
        s.view(lc).hp_regen - self_regen,
        Fixed::from_ratio(100, 30).mul_ratio(30, 1)
    );
}

#[test]
fn moment_of_courage_counter_max_as_break_and_outfight_them_ability_cast_stacking() {
    let (mut s, [lc, friend, foe]) = TestServer::arena([
        rad(
            HeroId::LEGION_COMMANDER,
            20,
            &[
                (Ab::OVERWHELMING_ODDS, 4),
                (Ab::PRESS_THE_ATTACK, 4),
                (Ab::MOMENT_OF_COURAGE, 4),
            ],
        )
        .held(),
        ally(HeroId::SVEN, 300, 10, &[(Ab::WARCRY, 4)]).held(),
        dire(HeroId::PUDGE, 100, 20, &[]).held(),
    ])
    .build();
    s.hero(foe).disarm_self(10.s());

    // Outfight Them! does NOT trigger on plain attacks, triggers & stacks on ability casts.
    let (lc_armor_0, ally_armor_0) = (s.view(lc).armor, s.view(friend).armor);
    s.hero(lc).attack(foe).until_hit().stop();
    assert_eq!(s.view(lc).armor, lc_armor_0);

    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    let lc_armor_1 = s.view(lc).armor;
    assert!(lc_armor_1 > lc_armor_0 && s.view(friend).armor == ally_armor_0);

    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, lc).until_cast();
    assert!(s.view(lc).armor > lc_armor_1);
    assert_eq!(
        (
            s.view(lc).effect_count(Ef::OUTFIGHT_THEM_BUFF),
            s.view(friend).effect_count(Ef::OUTFIGHT_THEM_BUFF)
        ),
        (2, 0)
    );

    // Ally casts Warcry within 1200u -> buffs ONLY the casting ally, not LC.
    s.hero(friend).cast(Ab::WARCRY).until_cast();
    assert_eq!(
        (
            s.view(friend).effect_count(Ef::OUTFIGHT_THEM_BUFF),
            s.view(lc).effect_count(Ef::OUTFIGHT_THEM_BUFF)
        ),
        (1, 2)
    );

    // Moment of Courage: 4 enemy attacks proc counterattack + cooldown; lingering buff grants max AS.
    s.hero(foe).set_pools(100, 100).clear_modifiers(foe);
    s.wait_for_status_end(foe, Sf::DISARMED, 11.s());
    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        15.s(),
    );
    s.hero(lc).attack(foe);
    let (foe_hp_before, mark) = (s.view(foe).hp, s.checkpoint());
    s.hero(foe).attack(lc);
    s.wait_until(4.s(), "MoC procs on 4th incoming attack", |s| {
        !s.view(lc).ability_ready(Ab::MOMENT_OF_COURAGE)
    });
    s.hero(foe).stop();
    s.hero(lc).stop();
    assert!(
        s.view(foe).hp < foe_hp_before
            && s.events_for(foe)
                .since(mark)
                .damaged(lc)
                .by_attack()
                .count()
                >= 4
    );

    // While LC is disarmed (and targeting foe), lingering MoC buff grants huge attack speed without being consumed.
    s.wait_ready(lc, Ab::MOMENT_OF_COURAGE);
    s.hero(lc).set_pools(100, 100);
    s.hero(foe).set_pools(100, 100);
    let as_before = s.view(lc).attack_speed;
    s.hero(lc)
        .control(lc, ControlKind::Disarm, 3.s())
        .attack(foe);
    s.hero(foe).attack(lc);
    s.wait_until(4.s(), "MoC lingering max AS", |s| {
        s.view(lc).attack_speed >= as_before + 500
    });
    s.hero(foe).stop();
    s.hero(lc).stop();

    // Break disables Moment of Courage.
    s.wait_status_end(lc, Sf::DISARMED);
    s.wait_ready(lc, Ab::MOMENT_OF_COURAGE);
    s.hero(lc).set_pools(100, 100);
    s.hero(foe).set_pools(100, 100);
    s.break_passives(lc, 4.s());
    let brk_mark = s.checkpoint();
    s.hero(lc).attack(foe);
    s.hero(foe).attack(lc);
    s.wait_until(4.s(), "5 hits under Break", |s| {
        s.events_for(foe)
            .since(brk_mark)
            .damaged(lc)
            .by_attack()
            .count()
            >= 5
    });
    s.hero(foe).stop();
    s.hero(lc).stop();
    assert!(s.view(lc).ability_ready(Ab::MOMENT_OF_COURAGE));
}

#[test]
fn duel_taunt_overwhelming_odds_l25_flat_cd_sr_sync_and_linkens() {
    let (mut s, [lc, foe]) = arena_facing([
        rad(
            HeroId::LEGION_COMMANDER,
            25,
            &[
                (Ab::OVERWHELMING_ODDS, 4),
                (Ab::PRESS_THE_ATTACK, 4),
                (Ab::DUEL, 3),
            ],
        )
        .scepter()
        .talent(TalentSlot(6))
        .held(),
        dire(HeroId::PUDGE, 150, 20, &[])
            .item("item_black_king_bar")
            .held(),
    ]);

    // Duel pierces BKB, phases both, and taunts the challenged foe; Overwhelming Odds IS castable during Duel.
    s.activate_bkb(foe);
    s.hero(lc)
        .cast_on(Ab::DUEL, foe)
        .until_effect(foe, Ef::DUEL);
    s.expect_no_status(lc, Sf::TAUNTED);
    s.expect_status(lc, Sf::PHASED);
    s.expect_status(foe, Sf::TAUNTED);
    s.expect_status(foe, Sf::PHASED);
    s.hero(lc)
        .cast(Ab::OVERWHELMING_ODDS)
        .until_effect(lc, Ef::OVERWHELMING_ODDS);

    // Winning Duel grants +30 permanent damage, Scepter Press the Attack, and L25L -25s flat CD.
    let (dmg_before, cd_before, t_before) = (
        s.view(lc).attack_damage,
        s.view(lc).ability_cooldown_remaining(Ab::DUEL),
        s.game_time(),
    );
    s.hero(foe).set_pools(1, 100);
    s.wait_death(foe);
    s.expect_no_effect(lc, Ef::DUEL);
    assert_eq!(s.view(lc).attack_damage, dmg_before + 30);
    s.expect_effect(lc, Ef::PRESS_THE_ATTACK);
    let dropped = cd_before.saturating_sub(
        s.view(lc).ability_cooldown_remaining(Ab::DUEL) + (s.game_time() - t_before),
    );
    assert!(dropped >= 24.5.s() && dropped <= 25.5.s());

    // Linken's Sphere blocks Duel.
    s.hero(foe)
        .respawn()
        .at(arena_east(150))
        .hold()
        .item(ItemId::LINKENS_SPHERE);
    s.hero(lc).refresh().cast_on(Ab::DUEL, foe).until_cast();
    s.expect_no_effect(lc, Ef::DUEL);

    // ResetHero clears permanent Duel damage boost.
    s.hero(lc).reset_hero();
    s.expect_no_effect(lc, Ef::DUEL_DAMAGE_BOOST);
}

#[test]
fn legion_commander_abilities_work_on_non_lc_body_ability_draft_and_deterministic() {
    let run = || {
        let kits = vec![
            DraftedKit::new(
                SlotId(0),
                vec![
                    Ab::OVERWHELMING_ODDS,
                    Ab::WARCRY,
                    Ab::OUTFIGHT_THEM,
                    Ab::GODS_STRENGTH,
                ],
            ),
            pudge_kit(1),
        ];
        let (mut s, [sven, foe]) = TestServer::builder()
            .arena_defaults()
            .seed(7)
            .ability_draft(kits)
            .seats([
                rad(HeroId::SVEN, 10, &[(Ab::OVERWHELMING_ODDS, 4)]).at(ARENA_WEST),
                Seat::dire(HeroId::PUDGE).east(150).item(ItemId::LOTUS_ORB),
            ])
            .build();
        let (hp_before, armor_before) = (s.view(foe).hp, s.view(sven).armor);
        s.hero(sven).cast(Ab::OVERWHELMING_ODDS).until_hit();
        assert!(s.view(foe).hp < hp_before && s.view(sven).armor > armor_before);
        without_handles(s.view_of(sven).as_view())
    };
    assert_eq!(run(), run());
}

#[test]
fn duel_shortened_by_target_status_resistance_ends_together_for_both() {
    let (mut s, [lc, foe]) = lc_duel(6, &[(Ab::DUEL, 1)], 150);
    s.set_status_resist(foe, 7500, 10.s());
    s.hero(lc)
        .cast_on(Ab::DUEL, foe)
        .until_effect(foe, Ef::DUEL);

    let foe_left = s.view(foe).effect_remaining(Ef::DUEL).unwrap();
    assert!(foe_left <= 1.05.s());
    assert_eq!(s.view(lc).effect_remaining(Ef::DUEL).unwrap(), foe_left);
    s.wait_effect_end(foe, Ef::DUEL);
    s.expect_no_effect(lc, Ef::DUEL);
}

#[test]
fn duel_ignores_caster_status_resistance() {
    let (mut s, [lc, foe]) = lc_duel(6, &[(Ab::DUEL, 1)], 150);
    s.set_status_resist(lc, 7500, 10.s());
    s.hero(lc)
        .cast_on(Ab::DUEL, foe)
        .until_effect(foe, Ef::DUEL);

    let foe_left = s.view(foe).effect_remaining(Ef::DUEL).unwrap();
    assert!(foe_left >= 3.5.s());
    assert_eq!(s.view(lc).effect_remaining(Ef::DUEL).unwrap(), foe_left);
}

#[test]
fn force_staff_blocked_on_legion_commander_during_duel() {
    let (mut s, [lc, cm, sven]) = TestServer::arena([
        rad(HeroId::LEGION_COMMANDER, 6, &[(Ab::DUEL, 1)]),
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .east(-150)
            .item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::SVEN).east(120),
    ])
    .build();
    s.hero(lc)
        .cast_on(Ab::DUEL, sven)
        .until_effect(lc, Ef::DUEL);
    let lc_pos0 = s.view(lc).pos;
    s.hero(cm).use_item_on(ItemId::FORCE_STAFF, lc);
    s.advance(0.7.s());
    assert_eq!(s.view(lc).pos, lc_pos0);
}

#[test]
fn press_the_attack_keeps_each_overlapping_casts_movement_bonus() {
    let (mut s, [lc, axe, _]) = pta_trio(150, false);
    let base = s.view(axe).move_speed;
    s.hero(lc)
        .cast_on(Ab::PRESS_THE_ATTACK, axe)
        .until_effect(axe, Ef::PRESS_THE_ATTACK);
    let single = s.view(axe).move_speed;
    assert!(single > base);
    s.hero(lc)
        .refresh_hero(true, false)
        .cast_on(Ab::PRESS_THE_ATTACK, axe)
        .until_cast();
    // Combine both 22% bonuses before truncating to Q16.16.
    assert_eq!(single, base.mul_ratio(122, 100));
    let expected = base.mul_ratio(144, 100);
    assert_eq!(s.view(axe).move_speed, expected);
}

#[test]
fn scepter_press_the_attack_can_cleanse_an_ally_by_targeting_the_ground() {
    let (mut s, [lc, axe, _]) = pta_trio(350, true);
    s.hero(axe).stun(axe, 5.s());
    s.expect_status(axe, Sf::STUNNED);
    s.hero(lc)
        .cast_on(Ab::PRESS_THE_ATTACK, arena_east(300))
        .until_effect(axe, Ef::PRESS_THE_ATTACK);
    s.expect_no_status(axe, Sf::STUNNED);
}

#[test]
fn legion_commander_can_cast_press_the_attack_during_duel() {
    let (mut s, [lc, axe]) = TestServer::arena([
        rad(
            HeroId::LEGION_COMMANDER,
            7,
            &[(Ab::DUEL, 1), (Ab::PRESS_THE_ATTACK, 1)],
        ),
        Seat::dire(HeroId::AXE).east(140),
    ])
    .build();
    s.hero(lc).cast_on(Ab::DUEL, axe).until_effect(lc, Ef::DUEL);
    s.expect_no_status(lc, Sf::SILENCED);
    s.hero(lc)
        .try_cast_on(Ab::PRESS_THE_ATTACK, lc)
        .expect_accepted();
    s.wait_effect(lc, Ef::PRESS_THE_ATTACK);
}

#[test]
fn legion_commander_moment_of_courage_waits_until_lc_is_attacking() {
    let (mut s, [lc, sniper]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER).learn(Ab::MOMENT_OF_COURAGE, 4),
        Seat::dire(HeroId::SNIPER)
            .east(450)
            .items(["item_hyperstone", "item_hyperstone"]),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(sniper).attack(lc);
    s.assert_stays(4.s(), "MoC does not trigger while LC is idle", |s| {
        s.view(lc).ability_ready(Ab::MOMENT_OF_COURAGE)
            && !s.view(lc).has_effect(Ef::MOMENT_OF_COURAGE_LIFESTEAL)
    });
    assert!(s.events_for(lc).since(mark).damaged(lc).count() >= 4);
}

#[test]
fn legion_commander_moment_of_courage_lifesteal_not_amplified_by_holy_locket() {
    let (mut s, [lc, axe]) = TestServer::arena([
        rad(HeroId::LEGION_COMMANDER, 15, &[(Ab::MOMENT_OF_COURAGE, 4)])
            .item(ItemId::HOLY_LOCKET)
            .pools(50, 100),
        Seat::dire(HeroId::AXE).east(120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_hyperstone",
            "item_hyperstone",
        ]),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(lc).attack(axe);
    s.hero(axe).attack(lc);
    s.wait_until(6.s(), "MoC counterattack lifesteal", |s| {
        s.events_for(lc)
            .since(mark)
            .heals()
            .on(lc)
            .by(Ab::MOMENT_OF_COURAGE)
            .any()
    });
    let evs = s.events_for(lc).since(mark);
    let healed = evs.heals().on(lc).by(Ab::MOMENT_OF_COURAGE).amounts()[0];
    let dmg = *evs
        .damaged(axe)
        .by_source_seat(lc)
        .by_attack()
        .amounts()
        .last()
        .unwrap();
    // Damage ceils on the wire, the heal floors 85% of the fractional amount.
    assert!(((dmg - 1) * 85 / 100..=dmg * 85 / 100).contains(&healed));
}

/// H2-052: Legion Commander `Outfight Them!` (innate) buffs ONLY the casting hero.
#[test]
fn legion_commander_outfight_them_buffs_only_casting_hero() {
    let (mut s, [lc, sven, lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER),
        ally(HeroId::SVEN, 150, 6, &[(Ab::GODS_STRENGTH, 1)]),
        Seat::rad(HeroId::LION).east(300),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(sven)
        .cast(Ab::GODS_STRENGTH)
        .until_effect(sven, Ef::OUTFIGHT_THEM_BUFF);
    s.expect_no_effect(lc, Ef::OUTFIGHT_THEM_BUFF);
    s.expect_no_effect(lion, Ef::OUTFIGHT_THEM_BUFF);
}

#[test]
fn legion_commander_duel_status_flags_caster_and_target() {
    let (mut s, [lc, axe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(18)
            .learn(Ab::DUEL, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(180).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(lc).cast_on(Ab::DUEL, axe);
    s.advance(0.5.s());

    s.observe(lc).phased.assert_true();
    s.observe(axe).phased.assert_true();
    s.observe(lc).taunted.assert_false();
    s.observe(axe).taunted.assert_true();
    s.observe(lc).muted.assert_true();
    s.observe(axe).muted.assert_true();
    s.observe(axe).silenced.assert_true();
}

/// Outfight Them!'s armor: the innate's armor, which grows with her level, on Legion Commander
/// when she casts, and its ally factor of it on an allied hero casting near her.
#[test]
fn outfight_them_armor_is_whole_on_legion_commander_and_halved_on_an_ally() {
    let (mut s, [lc, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(10)
            .learn(Ab::OVERWHELMING_ODDS, 1)
            .passive(),
        ally(HeroId::SVEN, 150, 6, &[(Ab::GODS_STRENGTH, 1)]).passive(),
        Seat::dire(HeroId::AXE).east(900).passive(),
    ])
    .build();
    let outfit = LEGION_COMMANDER_OUTFIGHT_THEM_V;
    // Its armor gains a tenth of a point a level of hers: level 10.
    let whole = Fixed::from_int(outfit.armor.first().int()) + Fixed::from_int(1);
    let ally_factor = outfit.ally_factor.first().int();

    let lc_armor = s.observe(lc).armor;
    s.hero(lc)
        .cast(Ab::OVERWHELMING_ODDS)
        .until_effect(lc, Ef::OUTFIGHT_THEM_BUFF);
    (s.observe(lc).armor - lc_armor).assert_eq(whole);

    let sven_armor = s.observe(sven).armor;
    s.hero(sven)
        .cast(Ab::GODS_STRENGTH)
        .until_effect(sven, Ef::OUTFIGHT_THEM_BUFF);
    (s.observe(sven).armor - sven_armor).assert_eq(whole.mul_ratio(ally_factor, 100));
}

#[test]
fn overwhelming_odds_slows_its_victims_to_the_least_move_speed() {
    let (mut s, [lc, axe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .learn(Ab::OVERWHELMING_ODDS, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(300).passive(),
    ])
    .build();
    assert_eq!(
        LEGION_COMMANDER_OVERWHELMING_ODDS_V
            .movement_slow
            .first()
            .int(),
        100,
        "a whole slow leaves its victim at the least move speed"
    );

    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_damage_on(axe);
    s.observe(axe).move_speed.assert_eq(Fixed::from_int(100));
}

#[test]
fn skills_duel_mutes_both_and_taunts_only_the_challenged_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [legion, sven]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(6)
            .learn(Ab::DUEL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(legion).cast_on(Ab::DUEL, sven).until_cast();
    s.advance(166.ms());
    s.observe(legion).muted.assert_true();
    s.observe(sven).muted.assert_true();
    s.observe(legion).silenced.assert_false();
    s.observe(sven).silenced.assert_true();
    s.observe(sven).taunted.assert_true();
    s.observe(legion).taunted.assert_false();
}

#[test]
fn duel_victory_and_scepter_synthesis_persist_through_death_and_aegis() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [lc, cm]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(6)
            .learn(Ab::DUEL, 1),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(120).level(1),
    ])
    .fixed_respawn(1.s())
    .build();
    s.hero(cm).set_pools(1, 0);
    s.hero(lc)
        .cast_on(Ab::DUEL, cm)
        .until_effect(lc, Ef::DUEL_DAMAGE_BOOST);

    s.hero(lc).item(ItemId::AEGIS);
    s.hero(cm).respawn();
    s.hero(cm).destroy(lc);
    s.wait_until(8.s(), "Aegis reincarnates LC", |s| s.is_alive(lc));
    s.expect_effect(lc, Ef::DUEL_DAMAGE_BOOST);

    s.hero(cm).destroy(lc);
    s.wait_for_respawn(lc, 3.s());
    s.expect_effect(lc, Ef::DUEL_DAMAGE_BOOST);

    let (mut sa, [alc, axe, dire]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).east(120),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .fixed_respawn(1.s())
    .build();
    sa.hero(alc)
        .use_item_on("item_ultimate_scepter", axe)
        .until_effect(alc, Ef::ALCHEMIST_SCEPTER_SYNTH);
    sa.hero(dire).destroy(alc);
    sa.wait_for_respawn(alc, 3.s());
    sa.expect_effect(alc, Ef::ALCHEMIST_SCEPTER_SYNTH);
}
