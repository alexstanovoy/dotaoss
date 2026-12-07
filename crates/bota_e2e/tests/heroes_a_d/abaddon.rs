//! Causal, protocol-only migration of `abaddon.rs` (14 tests).

use bota_proto::{
    AbilityId, ControlKind, CreepTier, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ObjectiveKind, ObjectiveSet, Order, StatusFlags, TalentSlot, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, east, ms, offset, secs};

#[test]
fn abaddon_base_stats_and_withering_mist_innate_scales_and_breaks() {
    let (mut s, [ab, foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 450);
    s.hero(ab)
        .control(ab, ControlKind::Disarm, secs(60.0))
        .hold();
    s.hero(foe).hold();
    let v = s.view(ab);
    assert_eq!(v.attributes.strength.to_int(), 21);
    assert_eq!(v.attributes.agility.to_int(), 22);
    assert_eq!(v.attributes.intelligence.to_int(), 19);
    assert_eq!(v.move_speed.to_int(), 325);

    // Damage from Abaddon's spell/attack to a wounded enemy applies Withering Mist heal reduction.
    s.hero(ab).level(15).learn(AbilityId::MIST_COIL, 1);
    s.hero(foe)
        .item(ItemId::HEART)
        .item("item_flask")
        .item("item_flask")
        .item("item_flask");
    s.set_hp(foe, 300);
    let reg_plain = {
        s.hero(foe).use_item_on("item_flask", foe);
        s.advance(ms(70));
        s.view(foe).hp_regen
    };
    s.hero(ab)
        .cast_on(AbilityId::MIST_COIL, foe)
        .until_effect(foe, EffectId::WITHERING_MIST);
    s.hero(ab).hold();
    s.set_hp(foe, 300);
    s.hero(foe).use_item_on("item_flask", foe);
    s.advance(ms(70));
    let reg_wm = s.view(foe).hp_regen;
    assert!(
        reg_wm < reg_plain,
        "Withering Mist must reduce Salve regen ({reg_wm} < {reg_plain})"
    );

    // L15R talent (`special_bonus_unique_abaddon_6`, slot 3) deepens Withering Mist reduction.
    s.hero(ab)
        .talent(TalentSlot(3))
        .refresh()
        .cast_on(AbilityId::MIST_COIL, foe)
        .until_cast();
    s.hero(ab).hold();
    s.advance(secs(0.35));
    s.set_hp(foe, 300);
    s.hero(foe).use_item_on("item_flask", foe);
    s.advance(ms(70));
    let reg_talented = s.view(foe).hp_regen;
    assert!(
        reg_talented < reg_wm,
        "L15R talent must deepen Withering Mist ({reg_talented} < {reg_wm})"
    );

    // Item damage (Dagon) must NOT apply Withering Mist.
    s.hero(foe).set_pools(100, 100);
    s.wait_for_effect_end(foe, EffectId::WITHERING_MIST, secs(6.0));
    s.hero(ab)
        .item("item_dagon")
        .use_item_on("item_dagon", foe)
        .until_hit();
    s.hero(ab).hold();
    assert!(!s.view(foe).has_effect(EffectId::WITHERING_MIST));

    // Break disables Withering Mist application.
    s.hero(ab).refresh().hold();
    s.apply_silver_edge_break(ab);
    assert!(s.view(ab).has_status(StatusFlags::BROKEN));
    s.hero(ab).cast_on(AbilityId::MIST_COIL, foe).until_cast();
    s.hero(ab).hold();
    s.advance(secs(0.35));
    assert!(!s.view(foe).has_effect(EffectId::WITHERING_MIST));
}

#[test]
fn mist_coil_damages_enemy_heals_ally_denies_self_and_scepter_aoe_attack() {
    let (mut s, [ab, foe, undying]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MIST_COIL, 4)
                .learn(AbilityId::CURSE_OF_AVERNUS, 4),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::UNDYING)
                .at(east(ARENA_WEST, 1800))
                .level(18)
                .learn(AbilityId::FLESH_GOLEM, 3),
        ])
        .build();
    s.hero(ab)
        .control(ab, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(ab).control(foe, ControlKind::Disarm, secs(60.0));
    s.hero(foe).hold();
    s.hero(undying).hold();

    // Cannot target self: cast never commits, spends no cooldown or HP.
    let m0 = s.checkpoint();
    s.hero(ab).cast_on(AbilityId::MIST_COIL, ab);
    s.advance(secs(0.5));
    s.events_for(ab)
        .since(m0)
        .casts()
        .by_seat(ab)
        .ability(AbilityId::MIST_COIL)
        .assert_none();
    assert_eq!(
        s.view(ab).ability_cooldown_remaining(AbilityId::MIST_COIL),
        secs(0.0)
    );

    // Enemy target: 128 self-damage, 234 post-27%-MR Magical damage + slow.
    let m1 = s.checkpoint();
    let coil = Inflictor::Ability(AbilityId::MIST_COIL);
    s.hero(ab).cast_on(AbilityId::MIST_COIL, foe).until_cast();
    s.wait_until(secs(1.0), "Mist Coil projectile hits foe", |s| {
        s.events_for(ab).since(m1).damaged(foe).by(coil).any()
    });
    assert_eq!(
        s.events_for(ab).since(m1).damaged(ab).by(coil).amounts(),
        [128]
    );
    assert_eq!(
        s.events_for(ab).since(m1).damaged(foe).by(coil).amounts(),
        [234]
    );
    assert!(s.view(foe).has_effect(EffectId::MIST_COIL_EFFECT));

    // Ally target: heals ally by 320 and grants +60% MS (325 -> 520).
    let ally = s.spawn_demo_lane_creep(
        ab,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 150),
    );
    assert_eq!(s.unit_view(ally).move_speed, Fixed::from_int(325));
    s.set_unit_hp(ally, 100);
    let hp_ally0 = s.unit_view(ally).hp;
    s.hero(ab)
        .refresh()
        .cast_on(AbilityId::MIST_COIL, ally)
        .until_cast();
    s.wait_until(secs(1.0), "Mist Coil heals ally", |s| {
        s.unit_view(ally).has_effect(EffectId::MIST_COIL_ALLY_BUFF)
    });
    assert!((s.unit_view(ally).hp - (hp_ally0 + 320)).abs() <= 1);
    assert_eq!(s.unit_view(ally).move_speed, Fixed::from_int(520));

    // L10L talent (`special_bonus_unique_abaddon_7`, slot 0) adds +125 cast range (625 -> 750):
    // without talent, casting on a foe 700u away forces Abaddon to walk closer; with talent, he casts from place.
    assert_eq!(s.view(ab).ability(AbilityId::MIST_COIL).range, Some(625));
    let orig_foe_pos = s.view(foe).pos;
    s.hero(ab).at(ARENA_WEST).refresh().hold();
    s.hero(foe).at(east(ARENA_WEST, 700)).hold();
    s.hero(ab).cast_on(AbilityId::MIST_COIL, foe).until_cast();
    assert!(
        s.view(ab).pos.x > ARENA_WEST.x,
        "without L10L talent, Abaddon walks closer from 700u to cast 625-range Mist Coil"
    );
    s.hero(ab)
        .at(ARENA_WEST)
        .talent(TalentSlot(0))
        .refresh()
        .hold();
    s.hero(ab).cast_on(AbilityId::MIST_COIL, foe).until_cast();
    assert_eq!(
        s.view(ab).pos,
        ARENA_WEST,
        "with L10L +125 range talent (750u), Abaddon casts from 700u without moving"
    );
    s.hero(foe).at(orig_foe_pos).hold();

    // BKB'd enemy still takes 7.42 Magical damage (94) and attaches Mist Coil slow.
    s.hero(foe)
        .refresh()
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    let m2 = s.checkpoint();
    s.hero(ab)
        .refresh()
        .cast_on(AbilityId::MIST_COIL, foe)
        .until_cast();
    s.wait_until(secs(1.0), "Mist Coil hits BKB foe", |s| {
        s.events_for(ab).since(m2).damaged(foe).by(coil).any()
    });
    assert_eq!(
        s.events_for(ab)
            .since(m2)
            .damaged(foe)
            .by(coil)
            .amounts()
            .first(),
        Some(&94)
    );
    assert!(s.view(foe).has_effect(EffectId::MIST_COIL_EFFECT));

    // Scepter: AoE Mist Coil hits secondary enemies (320 on 0% MR creep), heals nearby ally (320),
    // and performs instant attack applying Curse of Avernus!
    s.wait_until(secs(10.0), "foe BKB expires", |s| {
        !s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE)
    });
    s.hero(ab).clear_modifiers(ab).scepter().refresh();
    s.hero(foe).refresh();
    let foe_pos = s.view(foe).pos;
    let extra_foe = s.spawn_demo_lane_creep(
        ab,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(foe_pos, 200),
    );
    let nearby_ally = s.spawn_demo_lane_creep(
        ab,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(foe_pos, 150),
    );
    s.set_unit_hp(nearby_ally, 100);
    let m3 = s.checkpoint();
    s.hero(ab).cast_on(AbilityId::MIST_COIL, foe).until_cast();
    s.wait_until(secs(1.0), "Scepter Mist Coil hits foe", |s| {
        s.events_for(ab).since(m3).damaged(foe).by(coil).any()
    });
    s.advance(ms(100));
    assert_eq!(
        s.events_for(ab)
            .since(m3)
            .damaged_unit(extra_foe.id())
            .by(coil)
            .amounts(),
        [320]
    );
    assert!(s.events_for(ab).since(m3).all().any(|ev| matches!(
        ev.kind,
        EventKind::Healed { target, amount: 320, inflictor: Some(inf), .. }
            if target == nearby_ally.id() && inf == coil
    )));
    assert!(s.view(foe).has_effect(EffectId::CURSE_OF_AVERNUS_DEBUFF));
    s.kill_unit(extra_foe);
    s.kill_unit(nearby_ally);

    // Self-cost cannot self-kill in 7.42 (spares at 1 HP).
    s.hero(ab).refresh();
    s.hero(foe)
        .refresh()
        .control(foe, bota_proto::ControlKind::Disarm, secs(5.0))
        .hold();
    s.set_hp(ab, 50);
    let m4 = s.checkpoint();
    s.hero(ab).cast_on(AbilityId::MIST_COIL, foe);
    s.wait_until(secs(0.6), "Mist Coil self-cost lands", |s| {
        s.events_for(ab).since(m4).damaged(ab).by(coil).any()
    });
    assert!(s.is_alive(ab) && s.view(ab).hp == 1);

    // Settled owner ruling S10-24: Health Cost ignores incoming damage amp (e.g. Flesh Golem +30%).
    s.hero(ab).refresh();
    s.hero(foe).refresh();
    s.hero(undying)
        .at(east(ARENA_WEST, 100))
        .cast(AbilityId::FLESH_GOLEM)
        .until_effect(undying, EffectId::FLESH_GOLEM);
    s.hero(undying)
        .attack(ab)
        .until_effect(ab, EffectId::FLESH_GOLEM_PLAGUE);
    s.hero(undying).stop();
    let m5 = s.checkpoint();
    s.hero(ab).cast_on(AbilityId::MIST_COIL, foe).until_cast();
    s.wait_until(secs(1.0), "Mist Coil under Plague hits foe", |s| {
        s.events_for(ab).since(m5).damaged(foe).by(coil).any()
    });
    assert_eq!(
        s.events_for(ab).since(m5).damaged(ab).by(coil).amounts(),
        [128]
    );
}

#[test]
fn aphotic_shield_friendly_only_strong_dispel_barrier_explosion_shard_and_charges() {
    let (mut s, [ab, foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 300);
    s.hero(ab).level(25).learn(AbilityId::APHOTIC_SHIELD, 4);
    s.hero(ab)
        .try_cast_on(AbilityId::APHOTIC_SHIELD, foe)
        .expect_any_rejected();

    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    let ally = s.spawn_demo_lane_creep(
        ab,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 120),
    );
    s.hero(foe).stun(ally, secs(4.0));
    assert!(s.unit_view(ally).has_status(StatusFlags::STUNNED));

    s.hero(ab)
        .cast_on(AbilityId::APHOTIC_SHIELD, ally)
        .until_cast();
    assert!(!s.unit_view(ally).has_status(StatusFlags::STUNNED));
    assert!(s.unit_view(ally).has_effect(EffectId::APHOTIC_SHIELD));

    // Breaking barrier absorbs 210 and explodes for Magical damage even on BKB'd enemy (62).
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    let ally_hp0 = s.unit_view(ally).hp;
    let m1 = s.checkpoint();
    s.hero(foe).damage_on(ally, 210, DamageKind::Pure);
    s.advance(ms(70));
    assert_eq!(s.unit_view(ally).hp, ally_hp0);
    assert!(!s.unit_view(ally).has_effect(EffectId::APHOTIC_SHIELD));
    assert_eq!(s.events_for(ab).since(m1).damaged(foe).amounts(), [62]);

    // Shard + L20R (+80 absorb -> 290) + L25L (2 charges): explodes for [159, 212].
    s.wait_until(secs(10.0), "BKB expires", |s| {
        !s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE)
    });
    s.hero(ab)
        .shard()
        .talent(TalentSlot(5))
        .talent(TalentSlot(6))
        .refresh()
        .cast_on(AbilityId::APHOTIC_SHIELD, ab)
        .until_effect(ab, EffectId::APHOTIC_SHIELD);
    let m2 = s.checkpoint();
    s.hero(foe).damage_on(ab, 290, DamageKind::Pure);
    s.advance(ms(70));
    let mut shard_hits = s.events_for(ab).since(m2).damaged(foe).amounts();
    shard_hits.sort_unstable();
    assert_eq!(shard_hits, [159, 212]);
}

#[test]
fn curse_of_avernus_slows_dots_grants_ally_as_and_respects_break() {
    let (mut s, [ab, foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 120);
    s.hero(ab).level(25).learn(AbilityId::CURSE_OF_AVERNUS, 4);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(280));
    let base_as = s.view(ab).attack_speed;

    let mark = s.checkpoint();
    s.hero(ab)
        .attack(foe)
        .until_effect(foe, EffectId::CURSE_OF_AVERNUS_DEBUFF);
    s.hero(ab).stop();
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(210));
    assert!(s.view(ab).has_effect(EffectId::CURSE_OF_AVERNUS_BUFF));
    assert_eq!(s.view(ab).attack_speed, base_as + 45);

    s.advance(secs(1.2));
    let beats = s
        .events_for(ab)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::CURSE_OF_AVERNUS))
        .amounts();
    assert!(
        !beats.is_empty() && beats.iter().all(|&b| b == 14),
        "beats={beats:?}"
    );

    // Allied attacker hitting cursed target gains +30 AS.
    let ally = s.spawn_demo_lane_creep(
        ab,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(s.view(foe).pos, 80),
    );
    let ally_as0 = s.unit_view(ally).attack_speed;
    s.unit(ally).attack(foe).until_hit();
    assert_eq!(s.unit_view(ally).attack_speed, ally_as0 + 30);

    // Break prevents Curse of Avernus application.
    s.wait_for_effect_end(foe, EffectId::CURSE_OF_AVERNUS_DEBUFF, secs(6.0));
    s.apply_silver_edge_break(ab);
    s.hero(ab).attack(foe).until_hit();
    assert!(!s.view(foe).has_effect(EffectId::CURSE_OF_AVERNUS_DEBUFF));
}

#[test]
fn borrowed_time_active_while_stunned_not_silenced_auto_triggers_heals_and_breaks() {
    let (mut s, [ab, foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 500);
    s.hero(ab)
        .level(20)
        .learn(AbilityId::APHOTIC_SHIELD, 4)
        .learn(AbilityId::BORROWED_TIME, 3)
        .control(ab, ControlKind::Disarm, secs(60.0));

    // Refused while silenced.
    s.hero(ab).hold();
    s.hero(foe).hold();
    s.hero(foe).control(ab, ControlKind::Silence, secs(0.5));
    s.hero(ab).cast(AbilityId::BORROWED_TIME);
    s.advance(ms(200));
    assert!(!s.view(ab).has_effect(EffectId::BORROWED_TIME));
    assert_eq!(
        s.view(ab)
            .ability_cooldown_remaining(AbilityId::BORROWED_TIME),
        secs(0.0)
    );
    s.wait_until(secs(1.0), "Silence expires", |s| {
        !s.view(ab).has_status(StatusFlags::SILENCED)
    });

    // Castable while stunned; Strong Dispels stun, bypasses Aphotic Shield barrier, heals full 500.
    s.hero(ab)
        .set_pools(10, 100)
        .cast_on(AbilityId::APHOTIC_SHIELD, ab)
        .until_effect(ab, EffectId::APHOTIC_SHIELD);
    s.hero(foe).stun(ab, secs(3.0));
    s.hero(ab)
        .cast(AbilityId::BORROWED_TIME)
        .until_effect(ab, EffectId::BORROWED_TIME);
    assert!(!s.view(ab).has_status(StatusFlags::STUNNED));
    let hp_pre = s.view(ab).hp;
    s.hero(foe).damage_on(ab, 500, DamageKind::Pure);
    s.advance(ms(40));
    assert!((s.view(ab).hp - (hp_pre + 500)).abs() <= 2);
    assert!(s.view(ab).has_effect(EffectId::APHOTIC_SHIELD));

    // Passive auto-trigger below 400 HP converts enemy triggering blow into healing.
    s.hero(foe).at(east(ARENA_WEST, 2000)).hold();
    s.hero(ab).at(ARENA_WEST).hold();
    s.wait_for_effect_end(ab, EffectId::BORROWED_TIME, secs(8.0));
    s.wait_for_effect_end(ab, EffectId::APHOTIC_SHIELD, secs(16.0));
    s.hero(ab).refresh().hold();
    s.hero(foe)
        .at(east(ARENA_WEST, 500))
        .hold()
        .item(ItemId::DAGON);
    s.set_hp(ab, 480);
    let hp_trig = s.view(ab).hp;
    s.hero(foe).use_item_on(ItemId::DAGON, ab);
    s.wait_for_effect(ab, EffectId::BORROWED_TIME, secs(1.0));
    assert!(
        s.view(ab).hp > hp_trig,
        "auto-trigger converts triggering Dagon blow into healing"
    );

    // Break prevents passive auto-trigger.
    s.wait_for_effect_end(ab, EffectId::BORROWED_TIME, secs(8.0));
    s.hero(ab).clear_modifiers(ab).refresh().hold();
    s.apply_silver_edge_break(ab);
    s.hero(foe).at(east(ARENA_WEST, 500)).hold();
    s.set_hp(ab, 480);
    let hp_brk = s.view(ab).hp;
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON, ab);
    s.advance(ms(200));
    assert!(!s.view(ab).has_effect(EffectId::BORROWED_TIME));
    assert!(
        s.view(ab).hp < hp_brk,
        "broken Abaddon takes Dagon damage instead of auto-triggering"
    );
}

#[test]
fn abaddon_teardown_and_determinism() {
    let run = || {
        let (mut s, [ab, foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 350);
        s.hero(ab)
            .level(18)
            .learn(AbilityId::MIST_COIL, 4)
            .learn(AbilityId::APHOTIC_SHIELD, 4)
            .learn(AbilityId::CURSE_OF_AVERNUS, 4)
            .learn(AbilityId::BORROWED_TIME, 3)
            .cast_on(AbilityId::APHOTIC_SHIELD, ab)
            .until_effect(ab, EffectId::APHOTIC_SHIELD);
        s.hero(ab).cast_on(AbilityId::MIST_COIL, foe).until_hit();
        let snap = s.view_of(ab).as_view().clone();
        s.hero(ab).reset_hero();
        s.advance(ms(70));
        assert!(!s.view(ab).has_effect(EffectId::APHOTIC_SHIELD));
        assert!(s.view(ab).barriers.is_empty());
        snap
    };
    assert_eq!(run(), run());
}

#[test]
fn abaddon_projected_view_slot_order_allows_learning_and_casting_borrowed_time() {
    let (mut s, [ab, _foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 300);
    s.hero(ab).level(6);
    let slot = s
        .view(ab)
        .try_ability_slot(AbilityId::BORROWED_TIME)
        .expect("Borrowed Time visible in HUD");
    s.hero(ab).order(Order::Learn { slot });
    assert_eq!(s.view(ab).ability_level(AbilityId::BORROWED_TIME), Some(1));
    s.hero(ab)
        .cast(AbilityId::BORROWED_TIME)
        .until_effect(ab, EffectId::BORROWED_TIME);
}

#[test]
fn patch_742a_withering_mist_and_curse_talent_scale_from_the_updated_values() {
    let (mut s, [ab, foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 200);
    s.hero(ab).hold();
    s.hero(foe).hold();
    s.hero(foe).level(25).item("item_heart").item("item_cheese");
    s.hero(ab).learn(AbilityId::CURSE_OF_AVERNUS, 1);

    // Level 1 Withering Mist max heal reduction = 36% (Cheese 2500 -> ~1600 at critical HP).
    s.set_hp(foe, 100);
    s.hero(ab)
        .attack(foe)
        .until_effect(foe, EffectId::WITHERING_MIST);
    s.hero(ab).hold();
    let m1 = s.checkpoint();
    s.hero(foe).use_item("item_cheese").until_cast();
    let cheese = bota_core::item_by_key("item_cheese").expect("cheese");
    let heal_l1 = s.healed_on_by(foe, foe, Inflictor::Item(cheese), m1);

    // Level 10 Withering Mist max heal reduction = 45% (stronger reduction than L1).
    s.hero(ab).level(10);
    s.hero(foe).item("item_cheese").refresh_hero(true, false);
    s.set_hp(foe, 100);
    s.hero(ab).attack(foe).until_hit();
    s.hero(ab).hold();
    let m2 = s.checkpoint();
    s.hero(foe).use_item("item_cheese").until_cast();
    let heal_l10 = s.healed_on_by(foe, foe, Inflictor::Item(cheese), m2);
    assert!(
        heal_l10 < heal_l1,
        "L10 WM ({heal_l10}) must reduce healing more than L1 ({heal_l1})"
    );

    // L10R talent (slot 1): Curse of Avernus L1 DPS raised to 32 (16 per 0.5s beat on 0% MR creep).
    s.hero(ab).talent(TalentSlot(1));
    let creep = s.spawn_demo_lane_creep(
        ab,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 120),
    );
    let m3 = s.checkpoint();
    s.hero(ab).attack(creep).until_hit();
    s.hero(ab).stop();
    s.advance(secs(0.6));
    let beats = s
        .events_for(ab)
        .since(m3)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(AbilityId::CURSE_OF_AVERNUS))
        .amounts();
    assert_eq!(beats.first(), Some(&16));
}

#[test]
fn borrowed_time_heals_without_spending_aeon_disk() {
    let (mut s, [ab, foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 400);
    s.hero(ab)
        .level(6)
        .learn(AbilityId::BORROWED_TIME, 1)
        .item(ItemId::AEON_DISK)
        .set_pools(10, 100)
        .hold();
    s.hero(foe).hold();
    s.hero(ab)
        .cast(AbilityId::BORROWED_TIME)
        .until_effect(ab, EffectId::BORROWED_TIME);
    let hp = s.view(ab).hp;
    s.hero(foe).damage_on(ab, 300, DamageKind::Pure);
    s.advance(ms(40));
    assert_eq!(s.view(ab).item_cooldown(ItemId::AEON_DISK), secs(0.0));
    assert!((s.view(ab).hp - (hp + 300)).abs() <= 2);
}

#[test]
fn borrowed_time_heals_a_blow_past_what_a_fixed_holds_to_full_health() {
    let (mut s, [ab, foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 300);
    s.hero(ab)
        .level(20)
        .learn(AbilityId::BORROWED_TIME, 3)
        .cast(AbilityId::BORROWED_TIME)
        .until_effect(ab, EffectId::BORROWED_TIME);
    s.set_hp(ab, 200);
    s.deal_damage(foe, ab, 4000, DamageKind::Pure);
    s.advance(ms(40));
    assert!(s.is_alive(ab));
    assert_eq!(s.view(ab).hp, s.view(ab).max_hp);
}

#[test]
fn broken_abaddon_can_still_cast_borrowed_time_manually() {
    let (mut s, [ab, _foe]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::PUDGE, 300);
    s.hero(ab).level(6).learn(AbilityId::BORROWED_TIME, 1);
    s.apply_silver_edge_break(ab);
    assert!(s.view(ab).has_status(StatusFlags::BROKEN));
    s.hero(ab)
        .cast(AbilityId::BORROWED_TIME)
        .until_effect(ab, EffectId::BORROWED_TIME);
}

#[test]
fn mist_coil_can_target_roshan_as_a_basic_enemy() {
    let (mut s, [ab, _foe]) = TestServer::builder()
        .all_vision(true)
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .level(7)
                .learn(AbilityId::MIST_COIL, 4),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 800)),
        ])
        .build();
    let (roshan, pos) = s.find_roshan_in_pit(ab);
    s.hero(ab).at(east(pos, -200)).hold();
    let mark = s.checkpoint();
    s.hero(ab)
        .cast_on(AbilityId::MIST_COIL, roshan)
        .until_cast();
    assert_eq!(
        s.events_for(ab)
            .since(mark)
            .casts()
            .by_seat(ab)
            .ability(AbilityId::MIST_COIL)
            .count(),
        1
    );
}

#[test]
fn mist_coil_heals_an_allied_forged_spirit() {
    let (mut s, [ab, invoker, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .level(3)
                .learn(AbilityId::MIST_COIL, 1),
            SeatSpec::radiant(HeroId::INVOKER)
                .at(east(ARENA_WEST, 250))
                .level(6)
                .learn(AbilityId::QUAS, 1)
                .learn(AbilityId::EXORT, 1),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 900)),
        ])
        .build();
    s.hero(invoker)
        .cast(AbilityId::EXORT)
        .until_cast()
        .cast(AbilityId::EXORT)
        .until_cast()
        .cast(AbilityId::QUAS)
        .until_cast()
        .cast(AbilityId::INVOKE)
        .until_cast()
        .cast(AbilityId::FORGE_SPIRIT)
        .until_cast();
    let spirit = s.summons_of(invoker)[0];
    s.set_unit_hp(spirit, 100);
    let mark = s.checkpoint();
    s.hero(ab)
        .cast_on(AbilityId::MIST_COIL, spirit)
        .until_cast();
    s.advance(secs(0.6));
    let heals: Vec<i32> = s
        .events_for(ab)
        .since(mark)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::MIST_COIL)),
                ..
            } if target == spirit.id() => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(heals, [95]);
}

#[test]
fn scepter_mist_coil_heals_an_ally_near_the_primary_target_for_320() {
    let (mut s, [ab, foe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MIST_COIL, 4)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 350)),
            SeatSpec::radiant(HeroId::LION).at(offset(ARENA_WEST, 350, 150)),
        ])
        .build();
    s.hero(ab).hold();
    s.hero(foe).hold();
    s.hero(lion).hold();
    s.set_hp(lion, 100);
    let mark = s.checkpoint();
    let coil = Inflictor::Ability(AbilityId::MIST_COIL);
    s.hero(ab).cast_on(AbilityId::MIST_COIL, foe).until_cast();
    s.wait_until(secs(1.0), "Scepter Mist Coil reaches foe", |s| {
        s.events_for(ab).since(mark).damaged(foe).by(coil).any()
    });
    assert_eq!(s.healed_on_by(ab, lion, coil, mark), 320);
}

#[test]
fn abaddon_withering_mist_tracks_target_current_health_for_healing() {
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let salve_regen = |health: u8| -> Fixed {
        let (mut s, [ab, lina]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::LINA, 100);
        s.hero(lina).item("item_flask");
        s.hero(ab)
            .attack(lina)
            .until_effect(lina, EffectId::WITHERING_MIST);
        s.hero(ab).stop();
        s.hero(lina)
            .set_pools(health, 100)
            .use_item_on("item_flask", lina);
        s.advance(ms(70));
        assert!(s.view(lina).has_effect(EffectId::WITHERING_MIST));
        s.view(lina).hp_regen
    };
    assert!(salve_regen(80) > salve_regen(25));
}

#[test]
fn abaddon_rank_one_curse_grants_twenty_two_and_a_half_attack_speed() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [aba, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .learn(AbilityId::CURSE_OF_AVERNUS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.disarm_all(&[axe], secs(10.0));
    let base_speed = u32::try_from(s.view(aba).attack_speed).unwrap();
    assert_eq!(base_speed, 122);
    s.hero(aba)
        .attack(axe)
        .until_effect(aba, EffectId::CURSE_OF_AVERNUS_BUFF);
    let denom = base_speed * 2 + 45;
    let expected = (1500 * 200 * 2 + denom) / (2 * denom);
    assert_eq!(s.view(aba).attack_time, expected);
}

/// S10-03: Abaddon Curse of Avernus applies to enemy towers on attack.
#[test]
fn abaddon_curse_of_avernus_applies_to_enemy_towers() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [abaddon, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .learn(AbilityId::CURSE_OF_AVERNUS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));

    let tower = s.nearest_tower(abaddon, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(abaddon)
        .at(tower_pos + Vec2::from_ints(-140, 0))
        .hold();

    let hp_before = s.unit_view(tower).hp;
    s.hero(abaddon).attack(tower);
    s.wait_until(secs(2.0), "Abaddon attacks enemy tower", |s| {
        s.unit_view(tower).hp < hp_before
    });
    assert!(
        s.unit_view(tower)
            .has_effect(EffectId::CURSE_OF_AVERNUS_DEBUFF),
        "Abaddon attack on enemy tower must apply CURSE_OF_AVERNUS_DEBUFF"
    );
}

/// S10-24: Abaddon Mist Coil self-cost is a Health Cost unaffected by incoming damage amp.
#[test]
fn abaddon_mist_coil_health_cost_ignores_incoming_damage_amplification() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [abaddon, undying]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MIST_COIL, 4),
            SeatSpec::dire(HeroId::UNDYING)
                .at(ARENA_WEST + Vec2::from_ints(140, 0))
                .level(18)
                .learn(AbilityId::FLESH_GOLEM, 3),
        ])
        .build();
    s.hold_and_disarm_all(&[abaddon], secs(15.0));
    s.hero(undying).hold();

    s.hero(undying).cast(AbilityId::FLESH_GOLEM).until_cast();
    s.wait_for_effect(undying, EffectId::FLESH_GOLEM, secs(0.5));
    s.hero(undying).attack(abaddon).until_hit();
    s.wait_for_effect(abaddon, EffectId::FLESH_GOLEM_PLAGUE, secs(0.5));
    s.hero(undying).hold();
    s.advance(ms(100));

    let mark = s.checkpoint();
    s.hero(abaddon).face_toward(undying);
    s.hero(abaddon)
        .cast_on(AbilityId::MIST_COIL, undying)
        .until_cast();
    s.advance(ms(100));
    let self_cost = s
        .events_for(abaddon)
        .since(mark)
        .damaged(abaddon)
        .by(Inflictor::Ability(AbilityId::MIST_COIL))
        .amounts();
    assert_eq!(self_cost, vec![128]);
}

/// Local / heroes-01 H01-001, H01-002: Abaddon Shard Aphotic Shield must immediately reflect 75%
/// absorbed damage while active.
#[test]
fn abaddon_scepter_mist_coil_heals_allies_and_shard_shield_reflects_on_absorb() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ab, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON).level(18).max_abilities().shard(),
        Seat::rad(HeroId::SVEN).east(-180).level(18).max_abilities(),
        Seat::dire(HeroId::LINA).east(250).level(18).max_abilities(),
    ])
    .build();

    s.hero(ab)
        .cast_on(AbilityId::APHOTIC_SHIELD, ab)
        .until_effect(ab, EffectId::APHOTIC_SHIELD);
    assert_eq!(
        s.view(ab).effect_stacks(EffectId::APHOTIC_SHIELD),
        Some(210),
        "damage_absorb at level 4"
    );
    // Single right-click (~70 dmg) leaves 210-HP shield intact, must immediately reflect 75% to Lina.
    let mark = s.checkpoint();
    s.hero(sven).hold();
    s.hero(ab).hold();
    s.hero(lina).attack(ab);
    s.wait_until(
        secs(3.0),
        "Aphotic Shield reflects absorbed damage to Lina",
        |s| {
            s.events_for(lina)
                .since(mark)
                .damaged(lina)
                .by_ability(AbilityId::APHOTIC_SHIELD)
                .positive()
                .any()
        },
    );
    s.expect_effect(ab, EffectId::APHOTIC_SHIELD);
}
