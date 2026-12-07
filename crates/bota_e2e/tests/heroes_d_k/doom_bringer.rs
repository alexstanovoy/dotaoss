//! Black-box causal end-to-end tests for Doom (`npc_dota_hero_doom_bringer`, Dota 7.42a).

use bota_core::{NeutralAbility, NeutralKind};
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, RejectReason, StatusFlags,
    TalentSlot, Team,
};
use bota_testkit::{ARENA_WEST, TestServer, arena_east, arena_offset, ms, secs};

#[test]
fn doom_bringer_l1_stats_and_innate_match_742_vpk() {
    let (s, [doom, _]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    let v = s.view(doom);
    assert_eq!(v.attributes.strength, Fixed::from_int(24));
    assert_eq!(v.attributes.agility, Fixed::from_int(15));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(15));
    assert_eq!(v.max_hp, 680);
    assert_eq!(v.max_mana, 255);
    assert_eq!(v.move_speed, Fixed::from_int(290));
    assert_eq!(v.attack_range, Fixed::from_int(175));
    // Verify Lvl? Pain innate is active at level 1 by landing a hit.
    let (mut s2, [doom2, foe2]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s2.hero(foe2).at(arena_east(150)).disarm_self(secs(5.0));
    s2.hero(doom2).attack(foe2).until_hit();
    assert!(s2.view(foe2).has_effect(EffectId::LVL_PAIN_DEBUFF));
}

#[test]
fn devour_consumes_neutral_steals_ability_respects_alt_cast_and_pays_bonus_gold() {
    let (mut s, [doom, _]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s.start_game();
    s.hero(doom).level(7).skills(&[
        (AbilityId::DEVOUR, 4),
        (AbilityId::SCORCHED_EARTH, 1),
        (AbilityId::INFERNAL_BLADE, 1),
        (AbilityId::DOOM, 1),
    ]);

    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_east(150));
    s.hero(doom)
        .cast_on(AbilityId::DEVOUR, centaur)
        .until_cast();
    assert!(s.try_unit_view(centaur).is_none(), "Devour kills neutral");
    assert!(s.view(doom).has_effect(EffectId::DEVOUR));
    assert_eq!(
        s.view(doom).ability_level(NeutralAbility::WarStomp.id()),
        Some(1)
    );

    // Alt-cast keeps previously stolen War Stomp when devouring another neutral.
    s.hero(doom).toggle_auto(AbilityId::DEVOUR).refresh();
    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_east(150));
    s.hero(doom).cast_on(AbilityId::DEVOUR, kobold).until_cast();
    assert!(
        s.view(doom)
            .try_ability(NeutralAbility::WarStomp.id())
            .is_some(),
        "alt-cast Devour must preserve stolen War Stomp"
    );

    // Stolen neutral abilities auto-level at 15:00 and 30:00.
    s.set_game_time(15 * 60 + 5);
    s.advance(ms(100));
    assert_eq!(
        s.view(doom).ability_level(NeutralAbility::WarStomp.id()),
        Some(2)
    );
    s.set_game_time(30 * 60 + 5);
    s.advance(ms(100));
    assert_eq!(
        s.view(doom).ability_level(NeutralAbility::WarStomp.id()),
        Some(3)
    );

    // Bonus gold (+140 at L4) pays out when digestion completes (66s).
    let gold_before = s.player(doom).gold();
    s.advance(secs(67.0));
    assert!(
        s.player(doom).gold() >= gold_before + 140,
        "Devour L4 must pay +140 bonus gold after digestion (delta={})",
        s.player(doom).gold() - gold_before
    );
}

#[test]
fn devour_shard_widens_and_amplifies_only_the_stolen_spell() {
    let measure = |with_shard: bool| -> (i32, i32) {
        let (mut s, [doom, foe]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
        s.hero(doom).level(7).skills(&[
            (AbilityId::DEVOUR, 4),
            (AbilityId::SCORCHED_EARTH, 4),
            (AbilityId::DOOM, 1),
        ]);
        if with_shard {
            s.hero(doom).shard();
        }
        // Place foe at 260u: inside War Stomp (250 + 24 hull = 274u) and Scorched Earth (600u).
        s.hero(foe).at(arena_east(260));
        let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_offset(0, 150));
        s.hero(doom)
            .cast_on(AbilityId::DEVOUR, centaur)
            .until_cast();
        let mark = s.checkpoint();
        s.hero(doom).cast(NeutralAbility::WarStomp.id()).until_hit();
        s.hero(doom).cast(AbilityId::SCORCHED_EARTH).until_cast();
        s.advance(secs(1.2));
        let stomp = s.ability_damage_since(doom, mark, NeutralAbility::WarStomp.id(), foe);
        let scorched = s.ability_damage_since(doom, mark, AbilityId::SCORCHED_EARTH, foe);
        (stomp, scorched)
    };
    let (stomp_base, scorched_base) = measure(false);
    let (stomp_shard, scorched_shard) = measure(true);
    assert!(stomp_base > 0 && scorched_base > 0);
    // Shard amplifies stolen War Stomp by +40%, leaving Scorched Earth unchanged.
    assert!(
        stomp_shard * 100 >= stomp_base * 135 && stomp_shard * 100 <= stomp_base * 145,
        "Shard must amplify stolen spell by +40% (base={stomp_base}, shard={stomp_shard})"
    );
    assert_eq!(scorched_shard, scorched_base);
}

#[test]
fn scorched_earth_buffs_speed_regen_and_damages_enemies_through_bkb() {
    let (mut s, [doom, foe]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s.hero(doom)
        .level(7)
        .skills(&[(AbilityId::SCORCHED_EARTH, 4)]);
    s.hero(foe)
        .level(10)
        .at(arena_east(300))
        .spell_immune(secs(6.0));
    let ms_before = s.view(doom).move_speed;
    let regen_before = s.view(doom).hp_regen;
    let mark = s.checkpoint();

    s.hero(doom).cast(AbilityId::SCORCHED_EARTH).until_cast();
    assert!(s.view(doom).has_effect(EffectId::SCORCHED_EARTH));
    assert_eq!(s.view(doom).move_speed, ms_before.mul_ratio(110, 100));
    assert!(s.view(doom).hp_regen > regen_before);

    s.advance(secs(1.2));
    assert!(
        s.ability_damage_since(doom, mark, AbilityId::SCORCHED_EARTH, foe) > 0,
        "Scorched Earth must damage Debuff-Immune enemies (reduced by BKB MR)"
    );
}

#[test]
fn scorched_earth_pulses_every_second_after_cast_and_none_on_cast() {
    let (mut s, [doom, foe]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s.hero(doom)
        .level(7)
        .skills(&[(AbilityId::SCORCHED_EARTH, 1)]);
    s.hero(foe).at(arena_east(2500));
    let creep = s.spawn_demo_melee_creep(doom, Team::Dire, arena_east(300));
    s.unit(creep).disarm_self(secs(10.0));
    let mark = s.checkpoint();

    s.hero(doom).cast(AbilityId::SCORCHED_EARTH).until_cast();
    let cast_time = s
        .events_for(doom)
        .since(mark)
        .casts()
        .ability(AbilityId::SCORCHED_EARTH)
        .first_time()
        .expect("cast time");
    s.advance(secs(4.15));

    let q = s
        .events_for(doom)
        .since(mark)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(AbilityId::SCORCHED_EARTH));
    assert_eq!(q.amounts(), vec![20, 20, 20, 20]);
    let offsets: Vec<u128> = q
        .times()
        .into_iter()
        .map(|t| t.saturating_sub(cast_time).as_millis())
        .collect();
    for (idx, ms_off) in offsets.into_iter().enumerate() {
        let want = (idx as u128 + 1) * 1000;
        assert!(
            ms_off.abs_diff(want) <= 50,
            "pulse {} expected at ~{want}ms after cast, got {ms_off}ms",
            idx + 1
        );
    }
}

#[test]
fn doom_burns_immediately_on_commit_then_every_second() {
    let (mut s, [doom, foe]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s.hero(doom).level(12).skills(&[(AbilityId::DOOM, 1)]);
    s.hero(foe)
        .level(18)
        .at(arena_east(300))
        .disarm_self(secs(10.0));
    let mark = s.checkpoint();

    s.hero(doom).cast_on(AbilityId::DOOM, foe).until_cast();
    let cast_time = s
        .events_for(doom)
        .since(mark)
        .casts()
        .ability(AbilityId::DOOM)
        .first_time()
        .expect("Doom cast time");
    s.advance(secs(3.2));

    let q = s
        .events_for(doom)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::DOOM));
    let amounts = q.amounts();
    assert_eq!(amounts.len(), 4);
    assert!(amounts.iter().all(|&a| a == amounts[0] && a > 0));
    let offsets: Vec<u128> = q
        .times()
        .into_iter()
        .map(|t| t.saturating_sub(cast_time).as_millis())
        .collect();
    for (idx, ms_off) in offsets.into_iter().enumerate() {
        let want = idx as u128 * 1000;
        assert!(
            ms_off.abs_diff(want) <= 50,
            "Doom burn {} expected at ~{want}ms from commit, got {ms_off}ms",
            idx + 1
        );
    }
}

#[test]
fn infernal_blade_applies_ministun_and_max_hp_pct_magical_burn() {
    let (mut s, [doom, foe]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s.hero(doom)
        .level(7)
        .skills(&[(AbilityId::INFERNAL_BLADE, 4)]);
    s.hero(foe)
        .level(15)
        .at(arena_east(150))
        .disarm_self(secs(10.0));
    let hp_before = s.view(foe).hp;

    s.hero(doom)
        .cast_on(AbilityId::INFERNAL_BLADE, foe)
        .until_effect(foe, EffectId::INFERNAL_BLADE_BURN);
    assert!(s.view(foe).is_stunned(), "Infernal Blade must ministun");
    assert!(s.view(foe).has_effect(EffectId::INFERNAL_BLADE_BURN));

    s.hero(doom).stop();
    s.advance(secs(4.2));
    assert!(
        hp_before - s.view(foe).hp > 250,
        "Infernal Blade must deal flat + max-HP% burn over 4s"
    );
}

#[test]
fn doom_pierces_bkb_silences_prevents_healing_deals_pure_dot_and_scepter_self_aura() {
    let (mut s, [doom, foe, ally]) =
        TestServer::arena_vs_two(HeroId::DOOM_BRINGER, HeroId::PUDGE, HeroId::SVEN);
    s.hero(doom)
        .level(25)
        .skills(&[(AbilityId::DOOM, 3)])
        .talent(TalentSlot(7));
    s.hero(foe)
        .level(18)
        .at(arena_east(300))
        .set_pools(60, 100)
        .spell_immune(secs(10.0));
    s.hero(ally).at(arena_east(350)).item("item_mekansm");
    let mark = s.checkpoint();

    s.hero(doom).cast_on(AbilityId::DOOM, foe).until_cast();
    assert!(s.view(foe).has_effect(EffectId::DOOM));
    assert!(s.view(foe).is_silenced(), "Doom silences through BKB");
    assert!(s.view(foe).is_muted(), "L25R Doom mutes through BKB");

    // Healing is prevented on Doomed target even from allied Mekansm.
    let hp_pre_heal = s.view(foe).hp;
    s.hero(ally).use_item("item_mekansm").until_cast();
    assert!(
        s.view(foe).hp <= hp_pre_heal,
        "Doom must prevent healing on target"
    );

    s.advance(secs(2.2));
    assert!(
        s.ability_damage_since(doom, mark, AbilityId::DOOM, foe) >= 100,
        "Doom must deal heavy Pure DoT through BKB"
    );

    // Scepter self-cast creates Doom aura around Doom without silencing Doom himself.
    s.hero(doom).scepter().refresh();
    let creep = s.spawn_demo_melee_creep(doom, Team::Dire, arena_east(150));
    s.hero(doom).cast_on(AbilityId::DOOM, doom).until_cast();
    assert!(s.view(doom).has_effect(EffectId::DOOM_AURA_SELF));
    assert!(!s.view(doom).is_silenced());
    s.wait_until(secs(0.5), "Scepter Doom aura applies Doom to creep", |s| {
        s.unit_view(creep).has_effect(EffectId::DOOM)
    });
}

#[test]
fn infernal_blade_ministun_activates_when_debuff_immunity_ends() {
    let (mut s, [doom, foe]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s.hero(doom)
        .level(7)
        .skills(&[(AbilityId::INFERNAL_BLADE, 4)]);
    s.hero(foe).at(arena_east(150)).disarm_self(secs(10.0));

    // Start Infernal Blade attack, apply short SpellImmunity right as it lands so stun is suppressed,
    // then activates once Debuff Immunity expires.
    s.hero(foe).spell_immune(secs(0.65));
    s.hero(doom)
        .cast_on(AbilityId::INFERNAL_BLADE, foe)
        .until_effect(foe, EffectId::STUNNED);
    assert!(s.view(foe).is_debuff_immune());
    assert!(!s.view(foe).is_stunned());

    s.wait_until(
        secs(1.0),
        "Infernal Blade stun activates once Debuff Immunity ends",
        |s| !s.view(foe).is_debuff_immune() && s.view(foe).is_stunned(),
    );
}

#[test]
fn doom_orders_reject_allies_and_require_scepter_to_target_self() {
    let (mut s, [doom, ally, _]) =
        TestServer::arena_trio(HeroId::DOOM_BRINGER, HeroId::PUDGE, HeroId::SVEN);
    s.hero(doom).level(18).skills(&[(AbilityId::DOOM, 3)]);
    s.hero(ally).at(arena_east(100));

    s.hero(doom)
        .try_cast_on(AbilityId::DOOM, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(doom)
        .try_cast_on(AbilityId::DOOM, doom)
        .expect_rejected(RejectReason::WrongTargetKind);

    s.hero(doom).scepter();
    s.hero(doom)
        .try_cast_on(AbilityId::DOOM, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(doom)
        .try_cast_on(AbilityId::DOOM, doom)
        .expect_accepted();
}

#[test]
fn lvl_pain_bursts_after_two_and_a_half_seconds_and_boosts_damage_and_radius_at_level_six() {
    let simulate = |level: u8| -> (i32, bool) {
        let (mut s, [doom, foe, nearby]) =
            TestServer::arena_vs_two(HeroId::DOOM_BRINGER, HeroId::PUDGE, HeroId::PUDGE);
        s.hero(doom)
            .level(12)
            .skills(&[(AbilityId::DOOM, 1)])
            .at(ARENA_WEST);
        s.hero(foe)
            .level(level)
            .at(arena_east(150))
            .disarm_self(secs(10.0));
        s.hero(nearby)
            .level(10)
            .at(arena_offset(150, 105))
            .disarm_self(secs(10.0));
        let mark = s.checkpoint();
        let nearby_hp_before = s.view(nearby).hp;

        s.hero(doom).attack(foe).until_hit();
        s.hero(doom).stop();
        assert!(s.view(foe).has_effect(EffectId::LVL_PAIN_DEBUFF));
        s.hero(doom).damage_on(foe, 100, DamageKind::Pure);

        // Wait for 2.5s curse burst.
        s.wait_for_effect_end(foe, EffectId::LVL_PAIN_DEBUFF, secs(3.0));
        let burst = s.ability_damage_since(doom, mark, AbilityId::LVL_PAIN, foe);
        assert!(burst > 0, "Lvl? Pain curse must burst on target");
        (burst, s.view(nearby).hp < nearby_hp_before)
    };

    let (base, base_splash) = simulate(5);
    let (boosted, boosted_splash) = simulate(6);
    assert!(boosted > base, "L6 target must boost Lvl? Pain damage");
    assert!(!base_splash, "L5 target must not splash to 105u");
    assert!(boosted_splash, "L6 target must splash to 105u");
}

#[test]
fn lvl_pain_respects_break_and_expires_after_its_caster_dies() {
    let (mut s, [doom, sd]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::SHADOW_DEMON);
    s.hero(sd)
        .level(6)
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .at(arena_east(150))
        .disarm_self(secs(20.0));
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, doom)
        .until_cast();
    s.wait_for_status(doom, StatusFlags::BROKEN, secs(2.0));

    s.hero(doom).attack(sd).until_hit();
    s.hero(doom).stop();
    assert!(
        !s.view(sd).has_effect(EffectId::LVL_PAIN_DEBUFF),
        "Break must suppress Lvl? Pain application"
    );

    s.wait_for_status_end(doom, StatusFlags::BROKEN, secs(10.0));
    s.hero(doom).attack(sd).until_hit();
    s.hero(doom).stop();
    assert!(s.view(sd).has_effect(EffectId::LVL_PAIN_DEBUFF));

    // Debuff survives caster death and expires on its 2.5s timer.
    s.hero(sd).destroy(doom);
    s.wait_for_death(doom, secs(1.0));
    assert!(s.view(sd).has_effect(EffectId::LVL_PAIN_DEBUFF));
    s.wait_for_effect_end(sd, EffectId::LVL_PAIN_DEBUFF, secs(3.0));
}

#[test]
fn devour_respects_neutral_creep_level_cap_and_helm_dominated_protection() {
    let (mut s, [doom, foe]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s.hero(doom).skills(&[(AbilityId::DEVOUR, 1)]);
    s.hero(foe)
        .at(arena_east(350))
        .item("item_helm_of_the_dominator");
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_east(150));
    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_east(180));

    // Rank-1 Devour (cap 4) refuses level-5 Centaur Conqueror (creep stays alive, Devour stays ready).
    let _ = s.hero(doom).try_cast_on(AbilityId::DEVOUR, centaur);
    s.advance(secs(0.6));
    assert!(
        s.try_unit_view(centaur).is_some(),
        "rank-1 Devour must not eat L5 Centaur"
    );
    assert!(s.view(doom).ability_ready(AbilityId::DEVOUR));

    s.hero(foe)
        .use_item_on("item_helm_of_the_dominator", kobold)
        .until_cast();
    s.wait_until(secs(1.0), "foe dominates kobold", |s| {
        s.unit_view(kobold).team == Team::Dire
    });
    let _ = s.hero(doom).try_cast_on(AbilityId::DEVOUR, kobold);
    s.advance(secs(0.6));
    assert!(
        s.try_unit_view(kobold).is_some(),
        "Devour must not consume enemy Helm-dominated creep-hero"
    );
    assert!(s.view(doom).ability_ready(AbilityId::DEVOUR));
}

#[test]
fn devour_with_shard_still_enforces_ordinary_neutral_creep_level_cap() {
    let (mut s, [doom, _]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s.hero(doom).skills(&[(AbilityId::DEVOUR, 1)]).shard();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_east(150));
    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_east(180));
    let dragon = s.spawn_demo_neutral_at(doom, NeutralKind::BlackDragon, arena_east(210));

    let _ = s.hero(doom).try_cast_on(AbilityId::DEVOUR, centaur);
    s.advance(secs(0.6));
    assert!(
        s.try_unit_view(centaur).is_some(),
        "Shard Devour rank 1 must still reject level-5 ordinary Centaur"
    );
    assert!(s.view(doom).ability_ready(AbilityId::DEVOUR));

    s.hero(doom).cast_on(AbilityId::DEVOUR, dragon).until_cast();
    assert!(
        s.try_unit_view(dragon).is_none(),
        "Shard Devour consumes Ancient"
    );
    s.hero(doom).refresh();
    s.hero(doom).cast_on(AbilityId::DEVOUR, kobold).until_cast();
    assert!(
        s.try_unit_view(kobold).is_none(),
        "Shard Devour consumes ordinary creep in cap"
    );
}

#[test]
fn an_infernal_blade_paid_from_soul_ring_mana_is_not_taken_again_when_the_grant_lapses() {
    let (mut s, [doom, foe]) = TestServer::arena_duel(HeroId::DOOM_BRINGER, HeroId::PUDGE);
    s.hero(doom)
        .level(7)
        .skills(&[(AbilityId::INFERNAL_BLADE, 4)])
        .item("item_soul_ring")
        .set_pools(100, 30)
        .toggle_auto(AbilityId::INFERNAL_BLADE);
    s.hero(foe)
        .level(15)
        .at(arena_east(150))
        .disarm_self(secs(20.0));

    // Rank-4 Infernal Blade costs 35 mana -> Soul Ring grant (170) has 135 unspent on lapse.
    let cost = 35;
    s.hero(doom).use_item("item_soul_ring").until_cast();
    s.hero(doom)
        .attack(foe)
        .until_effect(foe, EffectId::INFERNAL_BLADE_BURN);
    s.hero(doom).stop();

    // Wait for Soul Ring's 10s temporary mana grant to expire; check only unspent portion is removed.
    let mut prev_mana = s.view(doom).mana;
    let mut max_drop = 0i32;
    for _ in 0..115 {
        s.advance(ms(100));
        let cur = s.view(doom).mana;
        max_drop = max_drop.max(prev_mana - cur);
        prev_mana = cur;
        if max_drop >= 100 {
            break;
        }
    }
    let expected = 170 - cost;
    assert!(
        (expected - 3..=expected + 3).contains(&max_drop),
        "Soul Ring lapse must reclaim only unspent ~{expected} mana, dropped {max_drop}"
    );
}

#[test]
fn a_doomed_hero_may_be_denied_strictly_below_a_quarter_of_its_health_while_doomed() {
    let (mut s, [doom, foe, ally]) =
        TestServer::arena_vs_two(HeroId::DOOM_BRINGER, HeroId::PUDGE, HeroId::SVEN);
    s.hero(doom)
        .level(18)
        .skills(&[(AbilityId::DOOM, 1)])
        .disarm_self(secs(20.0));
    s.hero(foe)
        .level(18)
        .at(arena_east(300))
        .set_pools(24, 100)
        .disarm_self(secs(20.0));
    s.hero(ally).at(arena_east(380));

    // Without Doom, an ally cannot attack/deny a 24% HP hero.
    let mark0 = s.checkpoint();
    s.hero(ally).attack(foe);
    s.advance(secs(0.8));
    assert_eq!(
        s.events_for(ally)
            .since(mark0)
            .damaged(foe)
            .by_source_seat(ally)
            .total(),
        0,
        "without Doom, ally must not deny 24% HP hero"
    );

    // Under Doom above 25% HP (28%, stays >25% across one L1 burn), ally still cannot deny.
    s.hero(doom).cast_on(AbilityId::DOOM, foe).until_cast();
    s.hero(foe).set_pools(28, 100);
    let mark1 = s.checkpoint();
    s.hero(ally).attack(foe);
    s.advance(secs(0.8));
    assert_eq!(
        s.events_for(ally)
            .since(mark1)
            .damaged(foe)
            .by_source_seat(ally)
            .total(),
        0,
        "above 25% HP while Doomed, hero must not be deniable"
    );

    // Strictly below 25% HP (24%) while Doomed, ally can attack and damage/deny foe.
    s.hero(foe).set_pools(24, 100);
    let mark2 = s.checkpoint();
    s.hero(ally).attack(foe).until_hit();
    assert!(
        s.events_for(ally)
            .since(mark2)
            .damaged(foe)
            .by_source_seat(ally)
            .total()
            > 0,
        "below 25% HP while Doomed, ally must be able to deny"
    );
}

#[test]
fn doom_lvl_pain_still_detonates_after_doom_dies() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [doom, axe]) = TestServer::arena_duel_at(HeroId::DOOM_BRINGER, HeroId::AXE, 90);
    s.hero(doom)
        .attack(axe)
        .until_effect(axe, EffectId::LVL_PAIN_DEBUFF);
    let mark = s.checkpoint();
    s.hero(doom).suicide();
    s.wait_until(secs(3.5), "Lvl? Pain detonates after Doom dies", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::LVL_PAIN))
            .any()
    });
}

/// S11-04: Doom ultimate applies a Basic Dispel on cast (purging Frost Shield).
#[test]
fn doom_ultimate_applies_basic_dispel_on_cast() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [doom, lich]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DOOM, 1),
            SeatSpec::dire(HeroId::LICH)
                .at(Vec2::from_ints(8250, 5000))
                .learn(AbilityId::FROST_SHIELD, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[doom, lich], secs(15.0));

    s.hero(lich)
        .cast_on(AbilityId::FROST_SHIELD, lich)
        .until_cast();
    s.wait_for_effect(lich, EffectId::LICH_FROST_SHIELD, secs(0.5));

    s.hero(doom).face_toward(lich);
    s.hero(doom).cast_on(AbilityId::DOOM, lich).until_cast();
    s.wait_for_effect(lich, EffectId::DOOM, secs(1.0));
    assert!(
        !s.view(lich).has_effect(EffectId::LICH_FROST_SHIELD),
        "Doom must apply Basic Dispel on cast and purge Frost Shield"
    );
}

/// S11-05: Neutral abilities stolen by Doom Devour auto-level at 15:00 (-> 2) and 30:00 (-> 3).
#[test]
fn doom_devoured_neutral_ability_auto_levels_at_fifteen_minutes() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [doom, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER)
                .at(ARENA_WEST)
                .level(8)
                .learn(AbilityId::DEVOUR, 4),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.hold_and_disarm_all(&[doom, axe], secs(15.0));
    s.start_game();
    s.set_game_time(65);
    s.spawn_neutrals();

    let (creep_id, creep_pos, stolen_ability) = s
        .view_of(doom)
        .units()
        .find_map(|unit| {
            let kind = unit.neutral_creep.and_then(NeutralKind::of)?;
            if kind.def().ancient {
                return None;
            }
            let ability = kind.neutral().abilities.iter().copied().find(|ab| {
                let def = &ab.entry().def;
                !def.hidden && def.max_level >= 2
            })?;
            Some((unit.id, unit.pos, ability.id()))
        })
        .expect("non-ancient neutral creep with scaling ability exists");
    let creep = s.unit_handle(doom, creep_id);
    s.hero(doom)
        .at(Vec2::from_ints(
            creep_pos.x.to_int() - 120,
            creep_pos.y.to_int(),
        ))
        .face_toward(creep_pos)
        .hold();

    s.hero(doom).cast_on(AbilityId::DEVOUR, creep).until_cast();
    s.wait_until(
        secs(1.0),
        "Doom acquires devoured ability at level 1",
        |s| {
            s.view(doom)
                .abilities
                .iter()
                .find(|ab| ab.id == stolen_ability)
                .and_then(|ab| ab.level)
                == Some(1)
        },
    );

    s.set_game_time(15 * 60 + 5);
    s.advance(secs(0.4));
    assert_eq!(
        s.view(doom)
            .abilities
            .iter()
            .find(|ab| ab.id == stolen_ability)
            .and_then(|ab| ab.level),
        Some(2)
    );

    let expected_30 = bota_core::ability_def(stolen_ability).map_or(3, |d| 3u8.min(d.max_level));
    s.set_game_time(30 * 60 + 5);
    s.advance(secs(0.4));
    assert_eq!(
        s.view(doom)
            .abilities
            .iter()
            .find(|ab| ab.id == stolen_ability)
            .and_then(|ab| ab.level),
        Some(expected_30)
    );
}

/// M8 / heroes-01 H01-173: Doom must block all healing (`DISABLE_HEALING`) even when the doomed target
/// carries incoming restoration amplification (e.g. Sange & Yasha).
#[test]
fn doom_blocks_healing_even_with_restoration_amplification() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [doom, axe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(11).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(11)
            .max_abilities()
            .item(ItemId::SANGE_AND_YASHA)
            .item("item_mekansm")
            .pools(40, 100),
    ])
    .passive()
    .build();

    s.hero(doom)
        .cast_on(AbilityId::DOOM, axe)
        .until_effect(axe, EffectId::DOOM);
    let healed = s
        .measure(axe, |s| {
            s.hero(axe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .total();
    assert_eq!(
        healed, 0,
        "Dota 7.42a: Doom must completely block Mekansm healing even with Sange & Yasha restoration amp"
    );
}
