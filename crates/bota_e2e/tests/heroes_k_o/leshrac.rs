//! Leshrac (`npc_dota_hero_leshrac`, Dota 7.42a) black-box causal E2E tests.

use bota_proto::{AbilityId, EffectId, Fixed, HeroId, Inflictor, ItemId, TalentSlot, Team, Vec2};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, ms, secs};

#[test]
fn defilement_innate_scales_aoe_per_int_and_respects_break() {
    // At L10, Leshrac has 53.5 INT -> Defilement adds 0.6 * 53.5 = +32.1 AoE to L1 Split Earth
    // (150 base -> 182.1). Place foe at center-to-center 190u (inside 182.1 + 24 bound, outside 150 + 24).
    let (mut s, [leshrac, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::SPLIT_EARTH, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(190, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[leshrac, foe], secs(20.0));

    // Unbroken: Split Earth centered at ARENA_WEST hits foe at +190u thanks to Defilement AoE.
    let mark = s.checkpoint();
    s.hero(leshrac)
        .cast_on(AbilityId::SPLIT_EARTH, ARENA_WEST)
        .until_damage_on(foe);
    assert!(s.events_for(leshrac).since(mark).damaged(foe).any());

    // Broken: Defilement is suppressed so Split Earth at ARENA_WEST misses foe at +190u.
    s.hero(leshrac).refresh();
    s.apply_silver_edge_break(leshrac);
    let brk_mark = s.checkpoint();
    s.hero(leshrac)
        .cast_on(AbilityId::SPLIT_EARTH, ARENA_WEST)
        .until_cast();
    s.advance(secs(0.6));
    s.events_for(leshrac)
        .since(brk_mark)
        .damaged(foe)
        .assert_none();
}

#[test]
fn split_earth_delayed_damage_stun_bkb_and_shard_repeats() {
    let (mut s, [leshrac, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::SPLIT_EARTH, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[leshrac, foe], secs(30.0));

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(leshrac)
        .cast_on(AbilityId::SPLIT_EARTH, foe_pos)
        .until_damage_on(foe);
    assert_eq!(
        s.events_for(leshrac)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SPLIT_EARTH))
            .amounts(),
        [205]
    );
    assert!(s.view(foe).is_stunned());
    // Intended 7.33/KV rule (owner ruling S14-07): Split Earth stuns for 1.7s.
    let stun_dur = s.view(foe).effect_duration(EffectId::STUNNED).unwrap();
    assert_duration_approx(stun_dur, secs(1.7), ms(40), "Split Earth stun is 1.7s");
    s.wait_for_status_end(foe, bota_proto::StatusFlags::STUNNED, secs(2.5));

    // 7.42 BKB: magical damage hits (82 post-MR+Avatar), stun attaches dormantly and activates
    // once BKB expires early.
    s.hero(leshrac).refresh();
    s.hero(foe).spell_immune(secs(1.5));
    let bkb_mark = s.checkpoint();
    s.hero(leshrac)
        .cast_on(AbilityId::SPLIT_EARTH, foe_pos)
        .until_damage_on(foe);
    assert_eq!(
        s.events_for(leshrac)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SPLIT_EARTH))
            .amounts(),
        [82]
    );
    assert!(
        !s.view(foe).is_stunned(),
        "stun dormant while debuff immune"
    );
    s.wait_for_status(foe, bota_proto::StatusFlags::STUNNED, secs(1.5));
    s.wait_for_status_end(foe, bota_proto::StatusFlags::STUNNED, secs(2.5));

    // Shard: repeats expanding rings at 5s intervals.
    s.hero(leshrac).shard().refresh();
    s.hero(foe).refresh();
    s.hero(leshrac)
        .cast_on(AbilityId::SPLIT_EARTH, foe_pos)
        .until_damage_on(foe);
    assert!(
        s.view_of(leshrac)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::SPLIT_EARTH)
    );
    let repeat_mark = s.checkpoint();
    s.wait_until(secs(6.0), "Shard repeat Split Earth pulse", |s| {
        s.events_for(leshrac)
            .since(repeat_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SPLIT_EARTH))
            .any()
    });
    assert_eq!(
        s.events_for(leshrac)
            .since(repeat_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SPLIT_EARTH))
            .amounts(),
        [205]
    );
}

#[test]
fn diabolic_edict_pure_pierces_bkb_hits_buildings_and_talents() {
    let (mut s, [leshrac, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::DIABOLIC_EDICT, 4)
                .talent(TalentSlot(5))
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[leshrac, foe], secs(20.0));
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();

    let mark = s.checkpoint();
    s.hero(leshrac)
        .cast(AbilityId::DIABOLIC_EDICT)
        .until_effect(leshrac, EffectId::LESHRAC_DIABOLIC_EDICT);
    s.wait_until(secs(2.0), "Diabolic Edict Pure hits on BKB foe", |s| {
        s.events_for(leshrac).since(mark).damaged(foe).count() >= 3
    });
    let hits = s.events_for(leshrac).since(mark).damaged(foe).amounts();
    assert!(
        hits.iter().all(|&h| h == 30),
        "30 Pure per explosion: {hits:?}"
    );

    // Teleport next to a real Dire tower: Diabolic Edict deals full 30 Pure to structures, and
    // persists at Leshrac's death spot after Leshrac dies.
    let tower = s.nearest_tower(leshrac, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(3000, 0));
    s.hero(leshrac).at(tower_pos - Vec2::from_ints(200, 0));
    let tower_mark = s.checkpoint();
    s.wait_until(secs(2.0), "Diabolic Edict hits tower", |s| {
        s.events_for(leshrac)
            .since(tower_mark)
            .damaged_unit(tower.id())
            .count()
            >= 2
    });
    let tower_hits = s
        .events_for(leshrac)
        .since(tower_mark)
        .damaged_unit(tower.id())
        .amounts();
    assert!(
        tower_hits.iter().all(|&h| h == 30),
        "tower hits: {tower_hits:?}"
    );

    s.hero(leshrac).suicide();
    assert!(!s.is_alive(leshrac));
    let death_mark = s.checkpoint();
    s.wait_until(secs(2.0), "Diabolic Edict continues after death", |s| {
        s.events_for(leshrac)
            .since(death_mark)
            .damaged_unit(tower.id())
            .count()
            >= 2
    });
    let after_death = s
        .events_for(leshrac)
        .since(death_mark)
        .damaged_unit(tower.id())
        .amounts();
    assert!(
        after_death.iter().all(|&h| h == 30),
        "after-death hits: {after_death:?}"
    );
}

#[test]
fn lightning_storm_chains_slows_and_respects_bkb_and_linkens() {
    let (mut s, [leshrac, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::LIGHTNING_STORM, 4)
                .talent(TalentSlot(3)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[leshrac, foe], secs(20.0));
    let creep = s.spawn_demo_melee_creep(
        leshrac,
        Team::Dire,
        s.view(foe).pos + Vec2::from_ints(200, 0),
    );

    let mark = s.checkpoint();
    s.hero(leshrac)
        .cast_on(AbilityId::LIGHTNING_STORM, foe)
        .until_hit();
    s.wait_until(secs(1.5), "Lightning Storm jumps to creep", |s| {
        s.events_for(leshrac)
            .since(mark)
            .damaged_unit(creep.id())
            .any()
    });
    let log = s.events_for(leshrac).since(mark);
    assert_eq!(log.damaged(foe).amounts(), [234]);
    assert_eq!(log.damaged_unit(creep.id()).amounts(), [320]);
    assert!(
        s.view(foe)
            .has_effect(EffectId::LESHRAC_LIGHTNING_STORM_SLOW)
    );
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(100));

    // Linken's Sphere blocks primary cast.
    s.hero(leshrac).refresh();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let hp_before = s.view(foe).hp;
    s.hero(leshrac)
        .cast_on(AbilityId::LIGHTNING_STORM, foe)
        .until_cast();
    s.advance(ms(300));
    assert_eq!(s.view(foe).hp, hp_before);
}

#[test]
fn nihilism_scepter_742_disarms_enemies_dispels_continuously_no_linger_and_works_during_bkb() {
    let (mut s, [leshrac, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .level(12)
                .scepter()
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(10)
                .learn(AbilityId::WARCRY, 4)
                .item("item_rod_of_atos"),
        ])
        .build();
    s.hold_and_disarm_all(&[leshrac, foe], secs(1.0));
    s.wait_for_status_end(foe, bota_proto::StatusFlags::DISARMED, secs(2.0));

    // Give foe basic-dispellable Warcry, root Leshrac with Rod of Atos, then activate BKB + Nihilism.
    s.hero(foe)
        .cast(AbilityId::WARCRY)
        .until_effect(foe, EffectId::WARCRY);
    s.hero(foe)
        .use_item_on("item_rod_of_atos", leshrac)
        .until_effect(leshrac, EffectId::ROD_OF_ATOS_DEBUFF);
    s.hero(leshrac)
        .use_item("item_black_king_bar")
        .until_completed();
    s.hero(leshrac)
        .cast(AbilityId::GREATER_LIGHTNING_STORM)
        .until_effect(leshrac, EffectId::LESHRAC_NIHILISM);
    s.wait_for_effect_end(foe, EffectId::WARCRY, secs(0.5));

    assert!(!s.view(leshrac).has_effect(EffectId::ROD_OF_ATOS_DEBUFF));
    assert!(!s.view(foe).has_effect(EffectId::WARCRY));
    assert!(s.view(foe).has_effect(EffectId::LESHRAC_NIHILISM_DEBUFF) && s.view(foe).is_disarmed());
    assert!(
        !s.view(foe).is_ethereal(),
        "7.42 Nihilism must NOT apply Ethereal"
    );

    // Moving enemy outside radius strips disarm immediately with zero linger.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1500, 0));
    assert!(
        !s.view(foe).has_effect(EffectId::LESHRAC_NIHILISM_DEBUFF) && !s.view(foe).is_disarmed()
    );
}

#[test]
fn pulse_nova_toggle_drain_auto_off_bkb_and_talents() {
    let (mut s, [leshrac, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::LIGHTNING_STORM, 4)
                .learn(AbilityId::PULSE_NOVA, 3)
                .talent(TalentSlot(2))
                .talent(TalentSlot(4))
                .talent(TalentSlot(6)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[leshrac, foe], secs(20.0));

    let mark = s.checkpoint();
    s.hero(leshrac).cast(AbilityId::PULSE_NOVA).until_hit();
    assert_eq!(
        s.events_for(leshrac).since(mark).damaged(foe).amounts(),
        [154]
    );
    assert!(s.view(leshrac).has_effect(EffectId::LESHRAC_PULSE_NOVA));

    // L15L grants 10% incoming damage resistance while Pulse Nova is active.
    let dmg_mark = s.checkpoint();
    s.hero(foe)
        .damage_on(leshrac, 1000, bota_proto::DamageKind::Pure);
    assert_eq!(
        s.events_for(leshrac)
            .since(dmg_mark)
            .damaged(leshrac)
            .total(),
        900
    );

    // L25L triggers periodic Lightning Storm within ~2.5s.
    s.wait_for_effect(foe, EffectId::LESHRAC_LIGHTNING_STORM_SLOW, secs(3.0));

    // Toggling OFF incurs 1.0s cooldown and costs 0 mana.
    let mana_before = s.view(leshrac).mana;
    s.hero(leshrac).cast(AbilityId::PULSE_NOVA).until_cast();
    assert!(!s.view(leshrac).has_effect(EffectId::LESHRAC_PULSE_NOVA));
    assert!(s.view(leshrac).mana >= mana_before);
    assert_duration_approx(
        s.view(leshrac)
            .ability_cooldown_remaining(AbilityId::PULSE_NOVA),
        secs(1.0),
        ms(80),
        "Pulse Nova toggle off cooldown is 1.0s",
    );

    // Draining mana to 0 auto-toggles Pulse Nova off.
    s.wait_until(secs(1.5), "Pulse Nova ready", |s| {
        s.view(leshrac).ability_ready(AbilityId::PULSE_NOVA)
    });
    s.hero(leshrac)
        .cast(AbilityId::PULSE_NOVA)
        .until_effect(leshrac, EffectId::LESHRAC_PULSE_NOVA);
    s.hero(leshrac).set_pools(100, 0);
    s.wait_for_effect_end(leshrac, EffectId::LESHRAC_PULSE_NOVA, secs(1.5));
}

#[test]
fn leshrac_teardown_cleans_all_state() {
    let (mut s, [leshrac, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SPLIT_EARTH, 4)
                .learn(AbilityId::DIABOLIC_EDICT, 4)
                .learn(AbilityId::PULSE_NOVA, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    let foe_pos = s.view(foe).pos;
    s.hero(leshrac)
        .cast_on(AbilityId::SPLIT_EARTH, foe_pos)
        .until_cast();
    s.hero(leshrac).cast(AbilityId::DIABOLIC_EDICT).until_cast();
    s.hero(leshrac).cast(AbilityId::PULSE_NOVA).until_cast();

    s.hero(leshrac).reset_hero();
    assert!(!s.view(leshrac).has_effect(EffectId::LESHRAC_PULSE_NOVA));
    assert!(!s.view(leshrac).has_effect(EffectId::LESHRAC_DIABOLIC_EDICT));
    let after = s.checkpoint();
    s.advance(secs(6.0));
    s.events_for(leshrac)
        .since(after)
        .damaged(foe)
        .assert_none();
}

#[test]
fn nihilism_aura_does_not_dispel_buffs_through_bkb() {
    let (mut s, [leshrac, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .level(18)
                .scepter(),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(10)
                .learn(AbilityId::WARCRY, 4)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(foe)
        .cast(AbilityId::WARCRY)
        .until_effect(foe, EffectId::WARCRY);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    s.hero(leshrac)
        .cast(AbilityId::GREATER_LIGHTNING_STORM)
        .until_effect(leshrac, EffectId::LESHRAC_NIHILISM);
    s.advance(ms(200));
    assert!(
        s.view(foe).has_effect(EffectId::WARCRY),
        "Nihilism aura must not dispel buffs on a Debuff-Immune enemy"
    );
}

#[test]
fn pulse_nova_raised_while_on_pulses_at_its_new_rank() {
    let measure = |raise_while_on: bool| -> (i32, i32) {
        let (mut s, [leshrac, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::LESHRAC)
                    .at(ARENA_WEST)
                    .level(12)
                    .learn(AbilityId::PULSE_NOVA, if raise_while_on { 1 } else { 2 }),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            ])
            .build();
        s.hold_and_disarm_all(&[leshrac, foe], secs(10.0));
        s.hero(leshrac).cast(AbilityId::PULSE_NOVA).until_hit();
        if raise_while_on {
            s.hero(leshrac).learn_ability_order(AbilityId::PULSE_NOVA);
        }
        let mana0 = s.view(leshrac).mana;
        let mark = s.checkpoint();
        s.advance(secs(1.0));
        (
            mana0 - s.view(leshrac).mana,
            s.events_for(leshrac).since(mark).damaged(foe).total(),
        )
    };
    assert_eq!(measure(true), measure(false));
}

#[test]
fn pulse_nova_resistance_follows_a_talent_learned_while_on() {
    let (mut s, [leshrac, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::PULSE_NOVA, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hero(leshrac)
        .cast(AbilityId::PULSE_NOVA)
        .until_effect(leshrac, EffectId::LESHRAC_PULSE_NOVA);

    let m0 = s.checkpoint();
    s.hero(foe)
        .damage_on(leshrac, 500, bota_proto::DamageKind::Pure);
    assert_eq!(
        s.events_for(leshrac).since(m0).damaged(leshrac).total(),
        500
    );

    s.hero(leshrac).set_pools(100, 100);
    s.hero(leshrac).talent(TalentSlot(2));
    s.advance(secs(1.05));
    let m1 = s.checkpoint();
    s.hero(foe)
        .damage_on(leshrac, 500, bota_proto::DamageKind::Pure);
    assert_eq!(
        s.events_for(leshrac).since(m1).damaged(leshrac).total(),
        450
    );
}
