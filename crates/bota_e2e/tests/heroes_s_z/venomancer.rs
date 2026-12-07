//! Protocol-only causal E2E tests for Venomancer (`npc_dota_hero_venomancer`).

use bota_core::rules;
use bota_proto::{
    AbilityId, ControlKind, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId, SlotId,
    TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn venomancer_l1_stats_projected_ult_slot_and_ward_def() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 400);
    {
        let st = s.view(v);
        assert_eq!(st.move_speed, Fixed::from_int(280));
        assert_eq!(st.max_mana, 303);
        assert_eq!(st.attack_damage_min, 46, "L1 Universal damage");
    }

    s.hero(v)
        .level(6)
        .learn(AbilityId::VENOMOUS_GALE, 1)
        .learn(AbilityId::SNAKEBITE, 1)
        .learn(AbilityId::PLAGUE_WARD, 1)
        .learn(AbilityId::NOXIOUS_PLAGUE, 1);
    let projected_r = s
        .view(v)
        .ability_bar()
        .iter()
        .position(|&id| id == AbilityId::NOXIOUS_PLAGUE)
        .expect("Noxious Plague on projected bar");
    assert_eq!(projected_r, 3, "Noxious Plague projected at slot 3");

    s.hero(v)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, secs(1.5));

    let w = bota_core::heroes::venomancer::PLAGUE_WARD_UNIT;
    assert_eq!(w.attack_time, 1400);
    assert_eq!(w.day_vision, 800);
    assert_eq!(w.hp_regen, bota_core::fixed(bota_core::Dec::of("0.25")));
    assert_eq!(w.collision, rules::HERO_COLLISION);
    assert_eq!(w.bound, rules::HERO_BOUND);
}

#[test]
fn venomous_gale_damage_slow_decay_dot_bkb_talent_cast_range_and_shard_wards() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 400);
    s.hero(v)
        .level(10)
        .learn(AbilityId::VENOMOUS_GALE, 4)
        .learn(AbilityId::PLAGUE_WARD, 2);
    s.disarm_all(&[v, foe], secs(60.0));

    let ms0 = s.view(foe).move_speed;
    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::VENOMOUS_GALE, foe_pos)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_VENOMOUS_GALE, secs(1.5));

    assert!(
        s.events_for(v)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::VENOMOUS_GALE)
            .total()
            > 0
    );
    let ms_early = s.view(foe).move_speed;
    assert!(ms_early < ms0, "Gale slows enemy");

    // 3s periodic DoT ticks AND Gale slow decays linearly over time.
    let mark_dot = s.checkpoint();
    s.advance(secs(7.0));
    assert!(
        s.events_for(v)
            .since(mark_dot)
            .damaged(foe)
            .by_ability(AbilityId::VENOMOUS_GALE)
            .total()
            > 0,
        "Gale periodic 3s Magical DoT must tick"
    );
    assert!(s.view(foe).has_effect(EffectId::VENOMANCER_VENOMOUS_GALE));
    assert!(
        s.view(foe).move_speed > ms_early,
        "Gale slow must decay over time"
    );

    // L10 Right talent (slot 1): -5s Venomous Gale CD (18s -> 13s).
    s.hero(v).talent(TalentSlot(1)).refresh_hero(true, true);
    s.hero(v)
        .cast_on(AbilityId::VENOMOUS_GALE, foe_pos)
        .until_cast_within(secs(1.5));
    let gale_cd = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::VENOMOUS_GALE);
    assert!(
        gale_cd >= secs(12.5) && gale_cd <= secs(13.1),
        "L10R must reduce Gale CD to 13s, got {gale_cd:?}"
    );

    // Cast range: 800 base, 1000 with Shard (tested while rooted at 900u).
    s.hero(v)
        .at(ARENA_WEST)
        .refresh_hero(true, true)
        .control(v, ControlKind::Root, secs(15.0));
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(900, 0));
    let far_pos = s.view(foe).pos;
    let mark_far = s.checkpoint();
    s.hero(v).cast_on(AbilityId::VENOMOUS_GALE, far_pos);
    s.advance(secs(0.6));
    assert!(
        !s.events_for(v)
            .since(mark_far)
            .casts()
            .by_seat(v)
            .ability(AbilityId::VENOMOUS_GALE)
            .any(),
        "without Shard, 900u exceeds 800 Gale cast range"
    );

    // With Shard: reaches 900u, spawns 2 Plague Wards on hero hit, and damages BKB'd enemy.
    s.hero(v).shard().refresh_hero(true, true);
    s.activate_bkb(foe);
    let wards_before = s
        .controlled_units(v, |u| {
            u.kind == UnitKind::WardCombat
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
        })
        .len();
    let mark_bkb = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::VENOMOUS_GALE, far_pos)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(2.0), "Shard Gale spawns 2 Plague Wards", |srv| {
        srv.controlled_units(v, |u| {
            u.kind == UnitKind::WardCombat
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
        })
        .len()
            == wards_before + 2
    });
    assert!(
        s.events_for(v)
            .since(mark_bkb)
            .damaged(foe)
            .by_ability(AbilityId::VENOMOUS_GALE)
            .total()
            > 0,
        "7.42 BKB must still take Gale Magical strike damage"
    );
}

#[test]
fn snakebite_damage_dot_cast_range_linkens_dispel_and_l20_undispellable() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 700);
    s.hero(v)
        .level(20)
        .learn(AbilityId::SNAKEBITE, 1)
        .control(v, ControlKind::Root, secs(15.0));
    s.disarm_all(&[v, foe], secs(60.0));

    // Cast range scales 600 (L1) -> 750 (L4): at 700u, L1 cannot cast while rooted; L4 can.
    let m0 = s.checkpoint();
    s.hero(v).cast_on(AbilityId::SNAKEBITE, foe);
    s.advance(secs(0.6));
    assert!(
        !s.events_for(v)
            .since(m0)
            .casts()
            .by_seat(v)
            .ability(AbilityId::SNAKEBITE)
            .any(),
        "L1 Snakebite (600 range) cannot reach 700u"
    );
    s.hero(v).stop();
    s.hero(v).learn(AbilityId::SNAKEBITE, 3);

    // Linken's Sphere blocks Snakebite.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let m_link = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::SNAKEBITE, foe)
        .until_cast_within(secs(1.5));
    s.advance(secs(0.5));
    assert_eq!(
        s.events_for(v)
            .since(m_link)
            .damaged(foe)
            .by_ability(AbilityId::SNAKEBITE)
            .total(),
        0
    );
    assert!(!s.view(foe).has_effect(EffectId::VENOMANCER_SNAKEBITE));
    let drop_at = s.view(foe).pos;
    s.hero(foe).drop_item(ItemId::LINKENS_SPHERE, drop_at);

    // Normal cast: instant damage + 0.5s DoT, removable by Basic Dispel.
    s.hero(v).refresh_hero(true, true);
    let m_hit = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::SNAKEBITE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_SNAKEBITE, secs(1.0));
    let instant_dmg = s
        .events_for(v)
        .since(m_hit)
        .damaged(foe)
        .by_ability(AbilityId::SNAKEBITE)
        .total();
    assert!(instant_dmg > 0);
    s.advance(secs(0.7));
    let total_dmg = s
        .events_for(v)
        .since(m_hit)
        .damaged(foe)
        .by_ability(AbilityId::SNAKEBITE)
        .total();
    assert!(total_dmg > instant_dmg, "Snakebite 0.5s DoT must tick");

    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::VENOMANCER_SNAKEBITE));

    // L20 Right talent (slot 5): Snakebite becomes undispellable even by Strong Dispel.
    s.hero(foe).refresh_hero(false, true);
    s.hero(v).talent(TalentSlot(5)).refresh_hero(true, true);
    s.hero(v)
        .cast_on(AbilityId::SNAKEBITE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_SNAKEBITE, secs(1.0));
    s.strong_dispel_debuffs(foe);
    assert!(
        s.view(foe).has_effect(EffectId::VENOMANCER_SNAKEBITE),
        "L20R talent makes Snakebite undispellable"
    );
}

#[test]
fn plague_ward_summon_talents_cap_and_poison_sting_innate() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 350);
    s.hero(v)
        .level(25)
        .learn(AbilityId::PLAGUE_WARD, 4)
        .talent(TalentSlot(0)) // L10L: +15% regen reduction
        .talent(TalentSlot(2)); // L15L: +10% slow
    s.disarm_all(&[foe], secs(60.0));

    // Hero attack applies Poison Sting (-18% slow with L15L).
    let ms0 = s.view(foe).move_speed;
    s.hero(v).attack(foe).until_hit_within(secs(2.0));
    s.hero(v).stop();
    assert!(s.view(foe).has_effect(EffectId::VENOMANCER_POISON_STING));
    assert_eq!(s.view(foe).move_speed, ms0.mul_ratio(82, 100));

    // Break suppresses Poison Sting on hero attack.
    s.basic_dispel_debuffs(foe);
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(v);
    s.disarm_all(&[foe], secs(60.0));
    s.hero(v).attack(foe).until_hit_within(secs(2.0));
    s.hero(v).stop();
    assert!(
        !s.view(foe).has_effect(EffectId::VENOMANCER_POISON_STING),
        "Break prevents Poison Sting application"
    );

    // L20L (-2s CD -> 3s) and L25L (2.5x ward HP 1125 / dmg 100).
    s.hero(v).talent(TalentSlot(4)).talent(TalentSlot(6));
    let spot = ARENA_WEST + Vec2::from_ints(150, 0);
    s.hero(v)
        .cast_on(AbilityId::PLAGUE_WARD, spot)
        .until_cast_within(secs(1.0));
    let cd = s.view(v).ability_cooldown_remaining(AbilityId::PLAGUE_WARD);
    assert!(
        cd >= secs(2.7) && cd <= secs(3.1),
        "L20L must cut Plague Ward CD to 3s, got {cd:?}"
    );

    let ward = s.controlled_unit(v, |u| {
        u.kind == UnitKind::WardCombat
            && u.summoned_by == Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
    });
    assert_eq!(s.unit_view(ward).max_hp, 1125);
    assert_eq!(s.unit_view(ward).attack_damage_min, 100);
    assert!(s.unit_view(ward).is_debuff_immune());

    // Ward attacks apply VENOMANCER_POISON_STING_WARD on a fresh creep.
    let creep = s.spawn_demo_melee_creep(v, Team::Dire, spot + Vec2::from_ints(200, 0));
    s.unit(ward).attack(creep).until_hit_within(secs(2.5));
    assert!(
        s.unit_view(creep)
            .has_effect(EffectId::VENOMANCER_POISON_STING_WARD)
    );

    // Cap enforcement: spawning many wards via WTF mode stays bounded at <= 24 (MAX_PLAGUE_WARDS_PER_OWNER).
    s.wtf(true);
    for i in 0..28 {
        s.hero(v)
            .cast_on(AbilityId::PLAGUE_WARD, spot + Vec2::from_ints(i * 10, 80))
            .until_cast_within(secs(1.0));
    }
    let ward_count = s
        .controlled_units(v, |u| {
            u.kind == UnitKind::WardCombat
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
        })
        .len();
    assert!(
        ward_count <= 24,
        "Plague Wards must be capped at 24, got {ward_count}"
    );
}

#[test]
fn noxious_plague_dot_spread_scepter_and_lotus_reflection_dedup() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VENOMANCER, HeroId::PUDGE, 400);
    s.hero(v)
        .level(18)
        .learn(AbilityId::NOXIOUS_PLAGUE, 3)
        .scepter();
    s.disarm_all(&[v, foe], secs(60.0));
    let foe2 = s.spawn_demo_melee_creep(v, Team::Dire, s.view(foe).pos + Vec2::from_ints(200, 0));

    let mr0 = s.view(foe).magic_resist;
    let mark = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, foe)
        .until_cast_within(secs(1.5));
    let cd = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::NOXIOUS_PLAGUE);
    assert!(
        cd >= secs(44.5) && cd <= secs(45.1),
        "Scepter cuts L3 Noxious Plague CD to 45s, got {cd:?}"
    );
    s.wait_for_effect(foe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, secs(1.5));
    assert!(
        s.events_for(v)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::NOXIOUS_PLAGUE)
            .total()
            > 0
    );
    assert!(s.view(foe).magic_resist < mr0, "Scepter reduces MR");
    assert!(
        !s.unit_view(foe2)
            .has_effect(EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
    );

    // Max-HP% DoT ticks every 0.25s, then spreads on 4s expiry with Scepter impact damage.
    let mark_dot = s.checkpoint();
    s.advance(secs(1.0));
    assert!(
        s.events_for(v)
            .since(mark_dot)
            .damaged(foe)
            .by_ability(AbilityId::NOXIOUS_PLAGUE)
            .total()
            > 0
    );
    let mark_spread = s.checkpoint();
    s.wait_for_unit_effect(
        foe2,
        EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS,
        secs(4.5),
    );
    assert!(
        s.events_for(v)
            .since(mark_spread)
            .damaged_unit(foe2.id())
            .by_ability(AbilityId::NOXIOUS_PLAGUE)
            .total()
            > 0,
        "Scepter spread must deal impact damage"
    );

    // Lotus Orb reflection keeps L3 4% max-HP/s and recasting deduplicates host.
    s.hero(v).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.activate_lotus(foe);
    let m_lotus = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(v, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, secs(1.5));
    s.advance(secs(1.1));
    let v_dot_hits = s
        .events_for(v)
        .since(m_lotus)
        .damaged(v)
        .by_ability(AbilityId::NOXIOUS_PLAGUE)
        .amounts();
    assert!(
        v_dot_hits.len() >= 3,
        "Lotus-reflected L3 Noxious Plague must tick on Venomancer"
    );
    // Recast on foe immediately: duplicate host deduplicates (at most 4 DoT beats per 1.0s, not 8!).
    s.hero(v).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(v)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, foe)
        .until_cast_within(secs(1.5));
    s.advance(secs(0.6));
    let m_dedup = s.checkpoint();
    s.advance(secs(1.0));
    let foe_beats = s
        .events_for(v)
        .since(m_dedup)
        .damaged(foe)
        .by_ability(AbilityId::NOXIOUS_PLAGUE)
        .amounts();
    assert!(
        foe_beats.len() <= 5,
        "duplicate Noxious Plague hosts must be deduplicated, got {} beats in 1s",
        foe_beats.len()
    );
}

#[test]
fn venomancer_abilities_work_on_drafted_non_venomancer_body() {
    let (mut s, [sven, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [
                    AbilityId::SNAKEBITE,
                    AbilityId::VENOMOUS_GALE,
                    AbilityId::PLAGUE_WARD,
                ],
                AbilityId::NOXIOUS_PLAGUE,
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
                .level(7)
                .learn(AbilityId::SNAKEBITE, 2),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();

    let mark = s.checkpoint();
    s.hero(sven)
        .cast_on(AbilityId::SNAKEBITE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(foe, EffectId::VENOMANCER_SNAKEBITE, secs(1.0));
    assert!(
        s.events_for(sven)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::SNAKEBITE)
            .total()
            > 0
    );
}
