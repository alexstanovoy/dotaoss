//! Riki (`npc_dota_hero_riki`) Dota 7.42 behavioral E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId,
    RejectReason, SlotId, StatusFlags, Team, Vec2,
};
use bota_testkit::{ScenarioBuilder, SeatSpec, ms, secs};

const HOME: Vec2 = Vec2::from_ints(8000, 5200);

#[test]
fn riki_base_stats_innate_backstab_angle_potency_illusion_break_and_talent() {
    let (mut s, [riki, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(HOME)
                .item("item_diffusal_blade")
                .item("item_manta"),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(HOME + Vec2::from_ints(200, 0))
                .level(15),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));
    // Face foe East (away from Riki to the West).
    s.hero(foe).move_to(HOME + Vec2::from_ints(320, 0));
    s.advance(ms(250));
    s.hero(foe)
        .at(HOME + Vec2::from_ints(200, 0))
        .stop()
        .control(foe, ControlKind::Root, secs(30.0));

    let single_hit = |s: &mut bota_testkit::TestServer, riki_pos: Vec2| -> (i32, i32) {
        s.hero(foe).set_pools(100, 100);
        let mp0 = s.view(foe).mana;
        s.hero(riki).at(riki_pos);
        let m = s.checkpoint();
        s.hero(riki).attack(foe);
        s.wait_until(secs(2.0), "Riki lands one attack", |s| {
            s.events_for(foe).since(m).damaged(foe).count() >= 1
        });
        s.hero(riki).stop();
        let dmg = s.events_for(foe).since(m).damaged(foe).total();
        let burned = mp0 - s.view(foe).mana;
        (dmg, burned)
    };

    // Behind foe (West of East-facing foe) -> Backstab + +10% Diffusal mana burn potency.
    let (dmg_behind, burn_behind) = single_hit(&mut s, HOME + Vec2::from_ints(120, 0));
    let (dmg_front, burn_front) = single_hit(&mut s, HOME + Vec2::from_ints(280, 0));
    assert!(
        dmg_behind > dmg_front,
        "backstab ({dmg_behind}) exceeds frontal hit ({dmg_front})"
    );
    assert!(
        burn_behind > burn_front,
        "backstab +10% item potency amplifies Diffusal burn ({burn_behind} vs {burn_front})"
    );

    // Break disables Backstab.
    s.apply_pure_break(riki);
    let (dmg_broken, _) = single_hit(&mut s, HOME + Vec2::from_ints(120, 0));
    assert!(
        dmg_broken < dmg_behind,
        "Break disables Backstab bonus damage ({dmg_broken} < {dmg_behind})"
    );
    s.wait_for_status_end(riki, StatusFlags::BROKEN, secs(5.0));

    // L20 talent BackstabMultiplier increases Backstab damage.
    s.hero(riki).level(20).talent("special_bonus_unique_riki_5");
    s.advance(ms(50));
    let (dmg_tal_front, _) = single_hit(&mut s, HOME + Vec2::from_ints(280, 0));
    let (dmg_tal_behind, _) = single_hit(&mut s, HOME + Vec2::from_ints(120, 0));
    assert!(
        dmg_tal_behind - dmg_tal_front > dmg_behind - dmg_front,
        "L20 BackstabMultiplier increases Backstab bonus"
    );

    // Illusion deals NO Backstab bonus damage.
    s.hero(riki).at(HOME + Vec2::from_ints(120, 0)).stop();
    s.hero(riki).use_item("item_manta").until_cast();
    s.advance(ms(250));
    let ills: Vec<_> = s
        .view_of(riki)
        .units()
        .filter(|u| u.team == Team::Radiant && u.is_illusion)
        .map(|u| u.id)
        .collect();
    assert!(!ills.is_empty(), "Manta spawns Riki illusions");
    let ill = s.unit_handle(riki, ills[0]);
    for &extra in &ills[1..] {
        s.hero(riki).destroy(extra);
    }
    s.hero(riki).at(HOME + Vec2::from_ints(-1200, 0)).stop();
    s.unit(ill).at(HOME + Vec2::from_ints(120, 0));
    let m_ib = s.checkpoint();
    s.unit(ill).attack(foe);
    s.wait_until(secs(2.0), "illusion back hit", |s| {
        s.events_for(foe).since(m_ib).damaged(foe).count() >= 1
    });
    s.unit(ill).stop();
    let ill_behind = s.events_for(foe).since(m_ib).damaged(foe).total();
    s.unit(ill).at(HOME + Vec2::from_ints(280, 0));
    let m_if = s.checkpoint();
    s.unit(ill).attack(foe);
    s.wait_until(secs(2.0), "illusion front hit", |s| {
        s.events_for(foe).since(m_if).damaged(foe).count() >= 1
    });
    s.unit(ill).stop();
    let ill_front = s.events_for(foe).since(m_if).damaged(foe).total();
    assert!(
        (ill_behind - ill_front).abs() <= 15,
        "illusion gets no Backstab bonus (behind={ill_behind}, front={ill_front})"
    );
}

#[test]
fn smoke_screen_silences_blinds_shard_armor_ally_block_talents_and_bkb() {
    let (mut s, [riki, foe, enemy_riki, abaddon]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(HOME)
                .level(15)
                .learn(Ab::SMOKE_SCREEN, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(250, 0))
                .level(15)
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::RIKI)
                .at(HOME + Vec2::from_ints(450, 100))
                .level(6)
                .learn(Ab::BLINK_STRIKE, 1),
            SeatSpec::dire(HeroId::ABADDON)
                .at(HOME + Vec2::from_ints(700, -100))
                .level(6)
                .learn(Ab::APHOTIC_SHIELD, 1),
        ])
        .build();
    for seat in [riki, foe, abaddon] {
        s.hero(seat)
            .control(seat, ControlKind::Disarm, secs(25.0))
            .control(seat, ControlKind::Root, secs(25.0));
    }
    s.hero(enemy_riki)
        .control(enemy_riki, ControlKind::Disarm, secs(25.0));
    let enemy_pos = s.view(foe).pos;
    let base_armor = s.view(foe).armor;

    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(ms(400));
    assert!(s.view(foe).has_status(StatusFlags::SILENCED));
    assert_eq!(s.view(foe).armor, base_armor, "no armor loss without Shard");
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(ms(100));
    assert!(
        s.view(foe).has_status(StatusFlags::SILENCED),
        "Smoke Screen is undispellable while inside cloud"
    );

    // Shard adds -5 armor reduction AND blocks enemy's ally from targeting them.
    s.hero(riki).shard().refresh_hero(true, true);
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(ms(400));
    assert_eq!(
        s.view(foe).armor,
        base_armor - Fixed::from_int(5),
        "Shard Smoke Screen reduces armor by 5"
    );
    s.hero(enemy_riki)
        .try_cast_on(Ab::BLINK_STRIKE, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // L15 talent reduces Smoke Screen cooldown from 13s to 10s.
    s.hero(riki)
        .talent("special_bonus_unique_riki_3")
        .refresh_hero(true, true);
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, HOME + Vec2::from_ints(-250, 0))
        .until_cast();
    let cd = s.view(riki).ability_cooldown_remaining(Ab::SMOKE_SCREEN);
    assert!(
        cd <= secs(10.1) && cd >= secs(9.5),
        "L15 Smoke Screen cooldown 10s (got {cd:?})"
    );

    // Wait for old cloud to expire, activate BKB -> Smoke Screen does not pierce Debuff Immunity.
    s.advance(secs(7.5));
    assert!(!s.view(foe).has_status(StatusFlags::SILENCED));
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(riki).refresh_hero(true, true);
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(ms(400));
    assert!(
        !s.view(foe).has_status(StatusFlags::SILENCED),
        "Smoke Screen does not pierce Debuff Immunity"
    );
}

#[test]
fn blink_strike_root_bkb_ally_cloak_talents_landing_and_item_procs() {
    let (mut s, [riki, foe, ally]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(HOME)
                .level(25)
                .learn(Ab::BLINK_STRIKE, 4)
                .learn(Ab::CLOAK_AND_DAGGER, 3)
                .item("item_diffusal_blade")
                .item("item_desolator"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(500, 0))
                .level(20)
                .item("item_black_king_bar"),
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME + Vec2::from_ints(200, 250))
                .level(10),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(ally).control(ally, ControlKind::Disarm, secs(20.0));
    s.hero(foe).move_to(HOME + Vec2::from_ints(620, 0));
    s.advance(ms(250));
    s.hero(foe)
        .at(HOME + Vec2::from_ints(500, 0))
        .stop()
        .control(foe, ControlKind::Root, secs(20.0));

    // Disabled by Root.
    s.hero(foe).control(riki, ControlKind::Root, secs(1.0));
    s.hero(riki)
        .try_cast_on(Ab::BLINK_STRIKE, foe)
        .expect_rejected(RejectReason::Disabled);
    s.advance(secs(1.1));

    // Cast on normal enemy -> lands 55u behind facing, deals damage + Diffusal + Desolator + slow.
    let foe_pos = s.view(foe).pos;
    let hp0 = s.view(foe).hp;
    let mp0 = s.view(foe).mana;
    let armor0 = s.view(foe).armor;
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
    s.advance(ms(200));
    assert!(
        s.view(riki)
            .pos
            .within(foe_pos - Vec2::from_ints(55, 0), Fixed::from_int(15)),
        "Blink Strike lands ~55u behind East-facing foe (got {:?} vs {:?})",
        s.view(riki).pos,
        foe_pos - Vec2::from_ints(55, 0)
    );
    assert!(s.view(foe).hp < hp0, "Blink Strike deals damage");
    assert!(
        s.view(foe).mana < mp0,
        "Blink Strike procs Diffusal mana burn"
    );
    assert!(
        s.view(foe).armor < armor0,
        "Blink Strike procs Desolator armor reduction"
    );
    assert!(
        s.view(foe).has_effect(Ef::RIKI_BLINKSTRIKE_SLOW),
        "Blink Strike applies slow debuff"
    );

    // Also pierces Debuff Immunity (BKB): still blinks behind and deals physical damage.
    s.hero(riki).at(HOME).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let bkb_hp0 = s.view(foe).hp;
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
    s.advance(ms(200));
    assert!(
        s.view(foe).hp < bkb_hp0,
        "Blink Strike deals physical damage through BKB"
    );

    // Ally jump deals no damage and does NOT break Cloak and Dagger invisibility.
    s.hero(riki).stop();
    s.hero(foe).at(HOME + Vec2::from_ints(2000, 0));
    s.wait_until(secs(4.5), "Riki fades into Cloak and Dagger", |s| {
        s.view(riki).is_invisible()
    });
    let ally_hp0 = s.view(ally).hp;
    s.hero(riki).refresh_hero(true, true);
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, ally).until_cast();
    s.advance(ms(200));
    assert_eq!(
        s.view(ally).hp,
        ally_hp0,
        "ally Blink Strike deals 0 damage"
    );
    assert!(
        s.view(riki).is_invisible(),
        "ally Blink Strike preserves Cloak and Dagger invisibility"
    );

    // L20 cooldown (-1s: 4s -> 3s via riki_5) and L25 cast range (+500: 900 -> 1400 via riki_9).
    s.hero(riki)
        .at(HOME)
        .talent("special_bonus_unique_riki_5")
        .talent("special_bonus_unique_riki_9")
        .refresh_hero(true, true);
    s.hero(ally).at(HOME + Vec2::from_ints(1350, 0)).stop();
    s.advance(ms(50));
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, ally).until_cast();
    assert!(
        s.view(riki)
            .pos
            .within(HOME + Vec2::from_ints(1350, 0), Fixed::from_int(120)),
        "L25 Blink Strike reaches 1350u without walking"
    );
    let cd = s.view(riki).ability_cooldown_remaining(Ab::BLINK_STRIKE);
    assert!(
        cd <= secs(3.1) && cd >= secs(2.5),
        "L20 Blink Strike cooldown 3s (got {cd:?})"
    );
}

#[test]
fn tricks_of_the_trade_phase_smoke_scepter_pocket_and_on_hit_procs() {
    let (mut s, [riki, foe, ally]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(HOME)
                .level(25)
                .learn(Ab::SMOKE_SCREEN, 1)
                .learn(Ab::TRICKS_OF_THE_TRADE, 4)
                .item("item_diffusal_blade")
                .item("item_desolator")
                .item("item_lifesteal")
                .item("item_greater_crit")
                .item("item_basher"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(150, 0))
                .level(25),
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME + Vec2::from_ints(300, 0))
                .level(10),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));
    s.hero(ally).control(ally, ControlKind::Disarm, secs(30.0));
    s.hero(riki).set_pools(40, 100);
    let riki_hp0 = s.view(riki).hp;
    let foe_pos = s.view(foe).pos;
    let foe_hp0 = s.view(foe).hp;
    let foe_mp0 = s.view(foe).mana;
    let foe_arm0 = s.view(foe).armor;

    let m0 = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, foe_pos)
        .until_cast();
    s.wait_until(secs(0.6), "Riki phased out during Tricks", |s| {
        s.view(riki).has_status(StatusFlags::INVULNERABLE) && s.view(riki).is_invisible()
    });
    // Cast Smoke Screen during Tricks -> does NOT cancel Tricks.
    s.hero(riki).cast_on(Ab::SMOKE_SCREEN, foe_pos).until_cast();
    s.advance(ms(150));
    assert!(
        s.view(riki).has_status(StatusFlags::INVULNERABLE),
        "Smoke Screen during Tricks does not cancel Tricks"
    );
    assert!(s.view(foe).has_status(StatusFlags::SILENCED));
    s.wait_for_channel_end(riki, secs(2.5));
    assert!(
        s.view(foe).hp < foe_hp0 - 300,
        "Tricks 4 waves deal heavy damage"
    );
    assert!(
        s.view(foe).mana < foe_mp0,
        "Tricks triggers Diffusal mana burn"
    );
    assert!(
        s.view(foe).armor < foe_arm0,
        "Tricks triggers Desolator corruption"
    );
    assert!(
        s.view(riki).hp > riki_hp0 + 100,
        "Tricks triggers Lifesteal"
    );

    // Run 2 more Tricks channels so PRD guarantees Crit (30%) and Bash (25%).
    let mut saw_bash = false;
    for _ in 0..2 {
        s.hero(foe).set_pools(100, 100);
        s.hero(riki).refresh_hero(true, true);
        s.hero(riki)
            .cast_on(Ab::TRICKS_OF_THE_TRADE, foe_pos)
            .until_cast();
        for _ in 0..22 {
            s.advance(ms(100));
            if s.view(foe).is_stunned() {
                saw_bash = true;
            }
        }
    }
    let saw_crit = s
        .events_for(foe)
        .since(m0)
        .all()
        .any(|ev| matches!(ev.kind, EventKind::Damaged { critical: true, .. }));
    assert!(saw_crit, "Tricks triggers Daedalus crit");
    assert!(saw_bash, "Tricks triggers Skull Basher stun");

    // L25 cooldown (-4s: 12s -> 8s via riki_6) and Scepter cast range 900 + pocket inside ally (+15% MS, follows ally).
    s.hero(riki)
        .at(HOME)
        .talent("special_bonus_unique_riki_6")
        .scepter()
        .refresh_hero(true, true);
    s.hero(ally).at(HOME + Vec2::from_ints(850, 0)).stop();
    s.advance(ms(50));
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ally)
        .until_cast();
    s.wait_until(
        secs(0.6),
        "Riki pocketed inside ally from 850u (Scepter 900 range)",
        |s| s.view(riki).has_status(StatusFlags::INVULNERABLE),
    );
    assert_eq!(
        s.view(ally).move_speed,
        Fixed::from_ratio(37_375, 100),
        "Scepter pocket grants ally +15% MS"
    );
    let moved = s.view(ally).pos + Vec2::from_ints(150, 0);
    s.hero(ally).at(moved).stop();
    s.advance(ms(100));
    assert_eq!(
        s.view(riki).pos,
        s.view(ally).pos,
        "Riki follows pocket host ally"
    );
    let cd = s
        .view(riki)
        .ability_cooldown_remaining(Ab::TRICKS_OF_THE_TRADE);
    assert!(cd <= secs(8.1), "L25 Tricks cooldown <= 8s (got {cd:?})");
}

#[test]
fn cloak_and_dagger_fade_talent_ms_break_attack_and_kill_assist_bonus_xp() {
    let (mut s, [riki, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(HOME)
                .level(18)
                .learn(Ab::SMOKE_SCREEN, 1)
                .learn(Ab::CLOAK_AND_DAGGER, 3),
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME + Vec2::from_ints(200, 0))
                .level(10)
                .item("item_dagon"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(900, 0))
                .level(1),
        ])
        .build();
    let base_ms = s.view(riki).move_speed;

    // Wait for initial fade, break invis via attack, then verify R3 exact 2.0s fade delay.
    s.wait_until(secs(4.5), "initial Cloak and Dagger fade", |s| {
        s.view(riki).is_invisible()
    });
    s.hero(foe)
        .at(HOME + Vec2::from_ints(120, 0))
        .control(foe, ControlKind::Disarm, secs(10.0));
    s.hero(riki).attack(foe);
    s.wait_until(
        secs(1.5),
        "attack breaks invis to start fresh R3 fade",
        |s| !s.view(riki).is_invisible(),
    );
    s.hero(riki).stop();
    s.hero(foe).at(HOME + Vec2::from_ints(900, 0)).stop();
    s.advance(secs(1.0));
    assert!(!s.view(riki).is_invisible(), "still fading at 1.0s");
    s.wait_until(secs(1.5), "invisible after R3 2.0s fade", |s| {
        s.view(riki).is_invisible()
    });
    assert!(
        s.view_of(foe).units().all(|u| u.hero != Some(HeroId::RIKI)),
        "Dire cannot see invisible Riki without True Sight"
    );

    // L10 talent grants +10% MS while invisible (315 * 1.10 = 346.5).
    s.hero(riki).talent("special_bonus_unique_riki_8");
    s.advance(ms(100));
    assert_eq!(
        s.view(riki).move_speed,
        Fixed::from_ratio(3465, 10),
        "L10 talent grants +10% MS while invisible"
    );

    // Casting Smoke Screen far from self does NOT break Cloak and Dagger invisibility (and leaves HOME clear for Break probe).
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, HOME + Vec2::from_ints(-550, 0))
        .until_cast();
    s.advance(ms(200));
    assert!(
        s.view(riki).is_invisible(),
        "Smoke Screen does not break Cloak and Dagger"
    );

    // Break reveals Riki and disables invisible MS bonus, then resumes after Break.
    s.apply_pure_break(riki);
    s.advance(ms(50));
    assert!(!s.view(riki).is_invisible(), "Break reveals Riki");
    assert_eq!(
        s.view(riki).move_speed,
        base_ms,
        "Break removes invis MS bonus"
    );
    s.wait_until(secs(6.0), "invis resumes after Break", |s| {
        s.view(riki).is_invisible()
    });

    // Attacking breaks Cloak and Dagger, and hero kill grants +300 bonus XP at R3!
    let riki_slot = SlotId(riki.index() as u8);
    s.hero(foe).at(HOME + Vec2::from_ints(120, 0)).stop();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(10.0))
        .set_pools(25, 100);
    let xp_before_kill = s.full_view().player(riki_slot).unwrap().xp;
    s.hero(riki).attack(foe);
    s.wait_until(secs(1.5), "attack breaks Cloak and Dagger", |s| {
        !s.view(riki).is_invisible()
    });
    s.hero(ally).at(HOME + Vec2::from_ints(-3000, 0));
    s.wait_until(secs(5.0), "Riki kills foe", |s| s.try_view(foe).is_none());
    let kill_xp_gain = s.full_view().player(riki_slot).unwrap().xp - xp_before_kill;
    let base_l1_kill_xp = bota_core::hero_kill_xp(0, 0, 1);
    assert_eq!(
        kill_xp_gain,
        base_l1_kill_xp + 300,
        "Riki gains +300 bonus XP on hero kill at Cloak and Dagger R3"
    );

    // Assist bonus XP (+50 at R1): Riki hurts foe, then ally kills foe.
    let (mut sa, [ra, aa, fa]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(HOME)
                .level(6)
                .learn(Ab::CLOAK_AND_DAGGER, 1),
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME + Vec2::from_ints(150, 0))
                .level(10)
                .item("item_dagon"),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(HOME + Vec2::from_ints(120, 0))
                .level(1),
        ])
        .build();
    let ra_slot = SlotId(ra.index() as u8);
    sa.hero(fa).control(fa, ControlKind::Disarm, secs(10.0));
    let xp0 = sa.full_view().player(ra_slot).unwrap().xp;
    let m_hit = sa.checkpoint();
    sa.hero(ra).attack(fa);
    sa.wait_until(secs(2.0), "Riki hits foe for assist credit", |s| {
        s.events_for(fa).since(m_hit).damaged(fa).count() >= 1
    });
    sa.hero(ra).at(HOME + Vec2::from_ints(-2500, 0)).stop();
    sa.hero(fa).damage(350, DamageKind::Pure);
    sa.hero(aa).use_item_on("item_dagon", fa).until_cast();
    sa.wait_until(secs(1.0), "ally kills foe", |s| s.try_view(fa).is_none());
    assert_eq!(
        sa.full_view().player(ra_slot).unwrap().xp - xp0,
        50,
        "Riki gains +50 bonus XP for assist at Cloak and Dagger R1"
    );
}

#[test]
fn smoke_screen_and_blink_strike_cast_at_eldwurms_edda_fifth_rank() {
    let (mut s, [riki, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(HOME)
                .level(7)
                .learn(Ab::SMOKE_SCREEN, 4)
                .learn(Ab::BLINK_STRIKE, 4)
                .item("item_eldwurms_edda"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(250, 0))
                .level(15),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    s.hero(riki).consume_edda(Ab::SMOKE_SCREEN);
    s.advance(ms(50));
    assert_eq!(s.view(riki).ability_level(Ab::SMOKE_SCREEN), Some(5));
    let enemy_pos = s.view(foe).pos;
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(ms(400));
    assert!(
        s.view(foe).has_status(StatusFlags::SILENCED),
        "Edda fifth-rank Smoke Screen silences"
    );

    // Fifth-rank Blink Strike via Eldwurm's Edda in a fresh match.
    let (mut s2, [riki2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(HOME)
                .level(7)
                .learn(Ab::BLINK_STRIKE, 4)
                .item("item_eldwurms_edda"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(250, 0))
                .level(15),
        ])
        .build();
    s2.hero(foe2).control(foe2, ControlKind::Disarm, secs(10.0));
    s2.hero(riki2).consume_edda(Ab::BLINK_STRIKE);
    s2.advance(ms(50));
    assert_eq!(s2.view(riki2).ability_level(Ab::BLINK_STRIKE), Some(5));
    let hp0 = s2.view(foe2).hp;
    s2.hero(riki2).cast_on(Ab::BLINK_STRIKE, foe2).until_cast();
    s2.advance(ms(200));
    assert!(
        s2.view(foe2).hp < hp0,
        "Edda fifth-rank Blink Strike strikes enemy"
    );
}

#[test]
fn riki_smoke_screen_publishes_its_visible_zone_with_a_private_timer() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_proto::WorldView;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;

    let (mut s, [riki, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(ARENA_WEST)
                .learn(AbilityId::SMOKE_SCREEN, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let center = ARENA_WEST + Vec2::from_ints(200, 0);
    s.hero(riki)
        .cast_on(AbilityId::SMOKE_SCREEN, center)
        .until_effect(axe, EffectId::RIKI_SMOKE_SCREEN);
    let zone = |v: &WorldView| {
        v.ground_zones
            .iter()
            .find(|z| z.ability == AbilityId::SMOKE_SCREEN && z.center == center && z.radius == 400)
            .map(|z| z.remaining_ticks)
    };
    assert_eq!(zone(&s.view_of(riki)), Some(135));
    assert_eq!(zone(&s.view_of(axe)), Some(0));
}

#[test]
fn riki_scepter_tricks_of_the_trade_ground_cast_gets_ally_bonus() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [riki, sven]) = TestServer::arena_duel_at(HeroId::RIKI, HeroId::SVEN, 150);
    s.hero(riki)
        .level(6)
        .skills(&[(AbilityId::TRICKS_OF_THE_TRADE, 1)])
        .scepter();
    s.hero(sven)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(150));
    let sven_id = s.entity_of(riki, sven).unwrap();
    let m0 = s.checkpoint();
    s.hero(riki)
        .cast_on(AbilityId::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    let mut phase_ticks = 0u32;
    let mut attacks = 0usize;
    let mut backstabs = 0usize;
    let mut count_events = |s: &bota_testkit::TestServer, mark| {
        for e in s.events_for(riki).since(mark).all() {
            match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if target == sven_id && amount > 0 => attacks += 1,
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::RIKI_INNATE_BACKSTAB)),
                    ..
                } if target == sven_id && amount > 0 => backstabs += 1,
                _ => {}
            }
        }
    };
    if s.view(riki)
        .has_effect(EffectId::RIKI_TRICKS_OF_THE_TRADE_PHASE)
    {
        phase_ticks += 1;
        count_events(&s, m0);
    }
    for _ in 0..110 {
        let m = s.checkpoint();
        s.advance(ms(33));
        if s.view(riki)
            .has_effect(EffectId::RIKI_TRICKS_OF_THE_TRADE_PHASE)
        {
            phase_ticks += 1;
            count_events(&s, m);
        }
    }
    assert_eq!((attacks, backstabs, phase_ticks), (4, 4, 60));
}

#[test]
fn riki_l15_tricks_base_attack_damage_talent_scales_off_bonus_damage() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::TalentSlot;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let measure = |with_talent: bool| -> i32 {
        let (mut s, [riki, sven]) = TestServer::arena_duel_at(HeroId::RIKI, HeroId::SVEN, 350);
        s.hero(riki)
            .level(15)
            .skills(&[(AbilityId::TRICKS_OF_THE_TRADE, 4)])
            .item(ItemId::RAPIER)
            .item(ItemId::RAPIER);
        if with_talent {
            s.hero(riki).talent(TalentSlot(3));
        }
        s.hero(sven)
            .level(25)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(350));
        let mark = s.checkpoint();
        s.hero(riki)
            .cast_on(AbilityId::TRICKS_OF_THE_TRADE, ARENA_WEST)
            .until_cast();
        s.wait_until(secs(1.5), "Tricks hits Sven", |s| {
            s.events_for(sven)
                .since(mark)
                .damaged(sven)
                .by_attack()
                .count()
                >= 1
        });
        s.events_for(sven)
            .since(mark)
            .damaged(sven)
            .by_attack()
            .amounts()[0]
    };
    let delta = measure(true) - measure(false);
    assert!(
        (1..=15).contains(&delta),
        "L15 Tricks scales off base dmg only, got delta={delta}"
    );
}
