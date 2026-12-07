//! Protocol-only causal E2E tests for Silencer (`npc_dota_hero_silencer`, Dota 7.42a).

use bota_core::rules;
use bota_proto::{
    AbilityId, Attribute, ControlKind, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

fn int_of(s: &TestServer, seat: bota_testkit::SeatHandle) -> i32 {
    s.view(seat).attributes.intelligence.to_int()
}

fn reported_magic(raw: i32, magic_resist: Fixed) -> i32 {
    let resist_bp = magic_resist.mul_ratio(10_000, 1).to_int();
    let reduced = Fixed::from_int(raw).mul_ratio(10_000 - resist_bp, 10_000);
    let whole = reduced.to_int();
    if reduced.raw > Fixed::from_int(whole).raw {
        whole + 1
    } else {
        whole
    }
}

#[test]
fn silencer_l1_stats_and_brain_drain_permanent_steal_and_suffer_in_silence() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::SILENCER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();

    let st = s.view(hero);
    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(19));
    assert_eq!(st.attributes.agility, Fixed::from_int(22));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(25));
    assert_eq!(st.move_speed, Fixed::from_int(300));
    assert_eq!(st.attack_range, Fixed::from_int(600));
    assert_eq!(st.ability_level(AbilityId::BRAIN_DRAIN), Some(1));

    let before = [int_of(&s, hero), int_of(&s, foe)];
    s.disarm_all(&[hero, foe], secs(15.0));

    // Suffer in Silence: Silencer deals +5.5% bonus damage to silenced enemies at L1, disabled by Break.
    s.hero(hero).item(ItemId::DAGON);
    let m0 = s.checkpoint();
    s.hero(hero)
        .use_item_on(ItemId::DAGON, foe)
        .until_damage_on(foe);
    let dmg_unsilenced = s
        .events_for(hero)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();

    s.hero(foe).refresh();
    s.hero(hero).refresh();
    s.hero(hero).control(foe, ControlKind::Silence, secs(4.0));
    let m1 = s.checkpoint();
    s.hero(hero)
        .use_item_on(ItemId::DAGON, foe)
        .until_damage_on(foe);
    let dmg_silenced = s
        .events_for(hero)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    assert!(
        dmg_silenced > dmg_unsilenced,
        "Suffer in Silence must amplify damage vs silenced foe ({dmg_silenced} > {dmg_unsilenced})"
    );

    // Under Break, Brain Drain damage amplification is suppressed.
    s.hero(foe).refresh();
    s.hero(hero).refresh();
    s.hero(foe).clear_modifiers(foe);
    s.hero(hero).control(hero, ControlKind::Disarm, secs(0.05));
    s.advance(secs(0.1));
    s.apply_silver_edge_break(hero);
    s.hero(hero).control(foe, ControlKind::Silence, secs(4.0));
    let m2 = s.checkpoint();
    s.hero(hero)
        .use_item_on(ItemId::DAGON, foe)
        .until_damage_on(foe);
    let dmg_broken = s
        .events_for(hero)
        .since(m2)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    assert_eq!(
        dmg_broken, dmg_unsilenced,
        "Break must disable Brain Drain Suffer in Silence amplification"
    );

    // Permanent INT steal: dying while silenced gives +2/-2 INT (silenced bonus);
    // Silencer dying does not lose stolen INT.
    s.hero(foe).refresh();
    s.hero(hero).refresh();
    s.wait_until(secs(6.0), "Silver Edge break expires", |srv| {
        !srv.view(hero).is_broken()
    });
    let pre_steal = [int_of(&s, hero), int_of(&s, foe)];
    s.hero(hero).control(foe, ControlKind::Silence, secs(4.0));
    s.deal_damage(hero, foe, 10_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "foe dies", |srv| !srv.is_alive(foe));
    s.wait_for_respawn(foe, secs(2.0));
    s.deal_damage(foe, hero, 10_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "Silencer dies", |srv| !srv.is_alive(hero));
    s.wait_for_respawn(hero, secs(2.0));
    assert_eq!(
        [int_of(&s, hero), int_of(&s, foe)],
        [pre_steal[0] + 2, pre_steal[1] - 2]
    );

    // Aegis reincarnation does NOT trigger permanent INT steal.
    s.hero(hero).at(ARENA_WEST);
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(400, 0));
    for (unit, killer) in [(hero, foe), (foe, hero)] {
        s.hero(unit).item("item_aegis");
        s.deal_damage(killer, unit, 10_000, DamageKind::Pure);
        s.wait_until(secs(1.0), "Aegis reincarnation begins", |srv| {
            !srv.is_alive(unit)
        });
        s.wait_for_respawn(unit, secs(7.0));
    }
    assert_eq!(
        [int_of(&s, hero), int_of(&s, foe)],
        [pre_steal[0] + 2, pre_steal[1] - 2]
    );

    // ResetHero clears permanent INT steal cleanly.
    s.hero(hero).reset_hero();
    s.hero(foe).reset_hero();
    assert_eq!([int_of(&s, hero), int_of(&s, foe)], before);
}

#[test]
fn arcane_curse_deals_application_and_dot_pauses_while_silenced_and_extends_on_cast() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ARCANE_CURSE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(6)
                .learn(AbilityId::MEAT_HOOK, 1),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let foe_pos = s.view(foe).pos;
    let hp_before = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_CURSE, foe_pos)
        .until_effect(foe, EffectId::ARCANE_CURSE);
    assert!(
        s.view(foe).hp < hp_before - 40,
        "Arcane Curse must deal instant application Magical damage"
    );

    // While silenced, Arcane Curse timer pauses.
    s.hero(hero).control(foe, ControlKind::Silence, secs(1.0));
    let left_before = s
        .view(foe)
        .effect_remaining(EffectId::ARCANE_CURSE)
        .expect("curse remaining");
    s.advance(secs(0.6));
    let left_after = s
        .view(foe)
        .effect_remaining(EffectId::ARCANE_CURSE)
        .expect("curse remaining");
    assert_eq!(
        left_after, left_before,
        "Arcane Curse timer must pause while target is Silenced"
    );

    // Once silence ends, a real enemy spell cast extends Arcane Curse by 2s.
    s.wait_until(secs(1.5), "silence expires", |srv| {
        !srv.view(foe).is_silenced()
    });
    let left_pre_cast = s
        .view(foe)
        .effect_remaining(EffectId::ARCANE_CURSE)
        .expect("curse remaining before cast");
    let hook_aim = foe_pos + Vec2::from_ints(0, 400);
    s.hero(foe)
        .cast_on(AbilityId::MEAT_HOOK, hook_aim)
        .until_cast();
    let left_post_cast = s
        .view(foe)
        .effect_remaining(EffectId::ARCANE_CURSE)
        .expect("curse remaining after cast");
    assert!(
        left_post_cast > left_pre_cast + secs(1.5),
        "Enemy spell cast must extend Arcane Curse by 2s ({left_pre_cast:?} -> {left_post_cast:?})"
    );
}

#[test]
fn glaives_of_wisdom_obeys_attack_cooldown_steals_int_deals_magical_bonus_and_shard_bounces() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::GLAIVES_OF_WISDOM, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let extra = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(500, 80));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    let sil_int_before = int_of(&s, hero);
    let foe_int_before = int_of(&s, foe);
    let extra_hp_before = s.unit_view(extra).hp;
    let foe_mr = s.view(foe).magic_resist;

    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::GLAIVES_OF_WISDOM, foe)
        .until_damage_on(foe);
    s.hero(hero).stop();
    s.wait_for_no_projectiles(hero, secs(2.0));

    let log = s.events_for(hero).since(mark);
    log.assert_happens_before(
        "attack launched",
        |ev| matches!(ev, EventKind::AttackLaunched { .. }),
        "glaives damage",
        |ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::GLAIVES_OF_WISDOM)),
                    ..
                }
            )
        },
    );
    let raw = (sil_int_before + 7) * 80 / 100;
    let expected = reported_magic(raw, foe_mr);
    let glaives_dmg = log
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::GLAIVES_OF_WISDOM))
        .kind(DamageKind::Magical)
        .total();
    assert_eq!(glaives_dmg, expected);
    assert!(glaives_dmg < raw);

    assert_eq!(
        int_of(&s, hero),
        sil_int_before + 7,
        "L4 + Shard Glaives must temporarily steal 7 INT"
    );
    assert_eq!(int_of(&s, foe), foe_int_before - 7);
    assert!(
        s.try_unit_view(extra)
            .is_none_or(|u| u.hp < extra_hp_before),
        "Shard Glaives must bounce to a nearby enemy within 450 range"
    );

    // Toggle autocast on and attack normally -> still procs Glaives of Wisdom.
    s.hero(hero).toggle_auto(AbilityId::GLAIVES_OF_WISDOM);
    let m2 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.events_for(hero)
        .since(m2)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::GLAIVES_OF_WISDOM))
        .positive()
        .assert_any();
}

#[test]
fn last_word_triggers_on_spell_cast_or_expiry_and_l20_aoe_talent() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::LAST_WORD, 4)
                .talent("special_bonus_unique_silencer_4"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(6)
                .learn(AbilityId::MEAT_HOOK, 1),
        ])
        .build();
    let extra = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(450, 60));
    s.disarm_all(&[hero, foe], secs(15.0));

    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::LAST_WORD, foe_pos)
        .until_effect(foe, EffectId::LAST_WORD);
    assert!(
        s.unit_view(extra).has_effect(EffectId::LAST_WORD),
        "L20L talent must apply Last Word in 250 AoE around primary target"
    );

    // Enemy casting a spell triggers Last Word immediately.
    let hp_before = s.view(foe).hp;
    s.hero(foe)
        .cast_on(AbilityId::MEAT_HOOK, foe_pos + Vec2::from_ints(0, 400))
        .until_cast();
    s.wait_for_effect(foe, EffectId::LAST_WORD_SILENCE, secs(1.0));
    assert!(!s.view(foe).has_effect(EffectId::LAST_WORD));
    assert!(s.view(foe).is_silenced());
    assert!(s.view(foe).hp < hp_before - 100);

    // Secondary creep lets Last Word expire after 4s and takes Magical damage.
    let extra_hp_before = s.unit_view(extra).hp;
    let m_exp = s.checkpoint();
    s.advance(secs(4.2));
    assert!(
        s.try_unit_view(extra)
            .is_none_or(|u| !u.effects.iter().any(|e| e.id == EffectId::LAST_WORD)),
        "Last Word must expire after 4s"
    );
    let extra_expired_dmg = s.events_for(hero).since(m_exp).all().any(|ev| {
        matches!(
            ev.kind,
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(AbilityId::LAST_WORD)),
                amount,
                ..
            } if amount > 100
        )
    });
    assert!(
        extra_expired_dmg
            && s.try_unit_view(extra)
                .is_none_or(|u| u.hp < extra_hp_before - 100),
        "Expired Last Word must deal Magical damage"
    );
}

#[test]
fn global_silence_silences_cyclone_bkb_and_fog_while_skipping_out_of_world() {
    let (mut s, [hero, foe, bkb_foe, fog_foe, void, puck, od, astral_foe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::ARCANE_CURSE, 4)
                .learn(AbilityId::GLOBAL_SILENCE, 3)
                .scepter()
                .item("item_cyclone")
                .refresh(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(450, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
            SeatSpec::dire(HeroId::VOID_SPIRIT)
                .at(ARENA_WEST + Vec2::from_ints(480, 0))
                .level(6)
                .learn(AbilityId::DISSIMILATE, 1),
            SeatSpec::dire(HeroId::PUCK)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(6)
                .learn(AbilityId::PHASE_SHIFT, 4),
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            SeatSpec::dire(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(520, 0)),
        ])
        .build();

    // Fog Axe is hidden from Radiant.
    assert!(s.entity_of(hero, fog_foe).is_none());

    // Cyclone foe, BKB Sven, banish Void Spirit / Puck / Astral Lina.
    s.hero(hero)
        .use_item_on("item_cyclone", foe)
        .until_effect(foe, EffectId::CYCLONE);
    assert!(s.view(foe).is_invulnerable() && !s.view(foe).is_out_of_game());

    s.activate_bkb(bkb_foe);
    s.hero(void).cast(AbilityId::DISSIMILATE).until_cast();
    s.hero(puck).cast(AbilityId::PHASE_SHIFT).until_cast();
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, astral_foe)
        .until_cast();
    assert!(s.full_view().seat_hero(void).unwrap().is_out_of_game());
    assert!(s.full_view().seat_hero(puck).unwrap().is_out_of_game());
    assert!(
        s.full_view()
            .seat_hero(astral_foe)
            .unwrap()
            .is_out_of_game()
    );

    s.hero(hero).cast(AbilityId::GLOBAL_SILENCE).until_cast();

    // Hits Cyclone, BKB (piercing + Scepter Arcane Curse), and Fog Axe.
    for silenced in [foe, bkb_foe, fog_foe] {
        let u = s.full_view().seat_hero(silenced).unwrap();
        assert!(u.effects.iter().any(|e| e.id == EffectId::GLOBAL_SILENCE));
        assert!(u.effects.iter().any(|e| e.id == EffectId::ARCANE_CURSE));
    }
    assert!(
        s.view(bkb_foe).is_silenced(),
        "Global Silence must pierce Debuff Immunity (BKB)"
    );

    // Skips all three out-of-world banished heroes.
    for banished in [void, puck, astral_foe] {
        let u = s.full_view().seat_hero(banished).unwrap();
        assert!(!u.effects.iter().any(|e| e.id == EffectId::GLOBAL_SILENCE));
        assert!(!u.effects.iter().any(|e| e.id == EffectId::ARCANE_CURSE));
    }

    // Even after banishes end, banished heroes still have no Global Silence while Cyclone foe keeps it.
    s.advance(secs(4.3));
    assert!(
        s.full_view()
            .seat_hero(foe)
            .unwrap()
            .has_effect(EffectId::GLOBAL_SILENCE)
    );
    for banished in [void, puck, astral_foe] {
        assert!(
            !s.full_view()
                .seat_hero(banished)
                .unwrap()
                .has_effect(EffectId::GLOBAL_SILENCE)
        );
    }
}

#[test]
fn silencer_brain_drain_suffer_in_silence_and_lotus_reflection_on_last_word() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::LAST_WORD, 4)
                .talent(TalentSlot(0))
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::DAGON),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    // L10 + L10L (+7%): 5 + 0.5*10 + 7 = 17% bonus damage vs silenced.
    let m0 = s.checkpoint();
    s.hero(hero)
        .use_item_on(ItemId::DAGON, foe)
        .until_damage_on(foe);
    let base_dmg = s
        .events_for(hero)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();

    s.hero(hero).refresh();
    s.hero(foe).refresh();
    s.hero(hero).control(foe, ControlKind::Silence, secs(4.0));
    let m1 = s.checkpoint();
    s.hero(hero)
        .use_item_on(ItemId::DAGON, foe)
        .until_damage_on(foe);
    let amp_dmg = s
        .events_for(hero)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    assert!(
        amp_dmg >= base_dmg * 115 / 100,
        "L10 + L10L Brain Drain must grant +17% damage vs silenced ({base_dmg} -> {amp_dmg})"
    );

    // Lotus Orb Echo Shell reflects Last Word onto Silencer.
    s.hero(foe).refresh();
    s.wait_until(secs(5.0), "silence expires", |srv| {
        !srv.view(foe).is_silenced()
    });
    s.activate_lotus(foe);
    s.hero(hero)
        .cast_on(AbilityId::LAST_WORD, foe)
        .until_effect(foe, EffectId::LAST_WORD);
    assert!(
        s.view(hero).has_effect(EffectId::LAST_WORD),
        "Echo Shell must reflect Last Word onto Silencer"
    );
}

#[test]
fn arcane_curse_damage_reaches_debuff_immunity_and_slow_activates_afterward() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ARCANE_CURSE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(20)
                .item("item_heart"),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let pace = s.view(foe).move_speed;
    s.hero(foe).spell_immune(secs(0.6));
    let before = s.view(foe).hp;

    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_CURSE, foe_pos)
        .until_effect(foe, EffectId::ARCANE_CURSE);
    assert!(s.view(foe).hp < before);
    assert_eq!(s.view(foe).move_speed, pace);

    s.wait_until(secs(1.0), "debuff immunity ends", |srv| {
        !srv.view(foe).is_debuff_immune()
    });
    // Level 4 Arcane Curse movespeed -25%.
    assert_eq!(s.view(foe).move_speed, pace.mul_ratio(75, 100));
}

#[test]
fn scepter_curse_expires_with_global_silence_and_overlap_only_ticks_once_in_either_order() {
    for global_first in [false, true] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::SILENCER)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(AbilityId::ARCANE_CURSE, 4)
                    .learn(AbilityId::GLOBAL_SILENCE, 3)
                    .scepter()
                    .refresh(),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(300, 0))
                    .level(18),
            ])
            .build();
        s.disarm_all(&[hero, foe], secs(15.0));
        let foe_pos = s.view(foe).pos;

        if global_first {
            s.hero(hero).cast(AbilityId::GLOBAL_SILENCE).until_cast();
            s.advance(ms(170));
            let mark = s.checkpoint();
            s.hero(hero)
                .cast_on(AbilityId::ARCANE_CURSE, foe_pos)
                .until_cast();
            s.advance(secs(2.0));
            let hits = s
                .events_for(hero)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(AbilityId::ARCANE_CURSE))
                .count();
            assert_eq!(hits, 3, "the second application and two periodic beats");
        } else {
            s.hero(hero)
                .cast_on(AbilityId::ARCANE_CURSE, foe_pos)
                .until_cast();
            s.advance(ms(170));
            let mark = s.checkpoint();
            s.hero(hero).cast(AbilityId::GLOBAL_SILENCE).until_cast();
            s.advance(secs(2.0));
            let hits = s
                .events_for(hero)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(AbilityId::ARCANE_CURSE))
                .count();
            assert_eq!(hits, 3, "the second application and two periodic beats");
        }

        s.wait_for_effect_end(foe, EffectId::GLOBAL_SILENCE, secs(6.0));
        assert!(!s.view(foe).is_silenced());
        assert!(
            !s.view(foe).effects.iter().any(|e| {
                e.id == EffectId::ARCANE_CURSE
                    && e.inflictor == Some(Inflictor::Ability(AbilityId::GLOBAL_SILENCE))
            }),
            "Scepter Arcane Curse must expire with Global Silence"
        );
        assert!(
            s.view(foe).has_effect(EffectId::ARCANE_CURSE),
            "the direct curse survives"
        );
    }
}

#[test]
fn last_word_triggers_when_dismember_finishes() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::LAST_WORD, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(6)
                .learn(AbilityId::DISMEMBER, 1),
        ])
        .build();
    s.hero(hero).control(hero, ControlKind::Disarm, secs(10.0));

    s.hero(hero)
        .cast_on(AbilityId::LAST_WORD, foe)
        .until_effect(foe, EffectId::LAST_WORD);
    s.hero(foe).cast_on(AbilityId::DISMEMBER, hero).until_cast();
    s.wait_until(secs(1.0), "Pudge channels Dismember", |srv| {
        srv.view(foe).is_channeling()
    });
    assert!(s.view(foe).has_effect(EffectId::LAST_WORD));
    assert!(!s.view(foe).has_effect(EffectId::LAST_WORD_SILENCE));

    s.wait_until(secs(4.0), "Dismember finishes", |srv| {
        !srv.view(foe).is_channeling()
    });
    assert!(!s.view(foe).has_effect(EffectId::LAST_WORD));
    assert!(s.view(foe).has_effect(EffectId::LAST_WORD_SILENCE));
}

#[test]
fn reflected_last_word_checks_spell_block_and_preserves_the_applied_level() {
    for spell_block in [true, false] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::SILENCER)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::ARCANE_CURSE, 1)
                    .learn(AbilityId::LAST_WORD, 4),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            ])
            .build();
        s.disarm_all(&[hero, foe], secs(10.0));
        if spell_block {
            s.hero(hero).item(ItemId::LINKENS_SPHERE);
        }
        s.activate_lotus(foe);
        s.hero(hero)
            .cast_on(AbilityId::LAST_WORD, foe)
            .until_effect(foe, EffectId::LAST_WORD);

        assert_eq!(s.view(hero).has_effect(EffectId::LAST_WORD), !spell_block);
        if spell_block {
            assert!(
                s.view(hero).item_cooldown(ItemId::LINKENS_SPHERE) > secs(0.0),
                "Linken's Sphere must go on cooldown when blocking reflected Last Word"
            );
        } else {
            // Trigger reflected Last Word by casting Arcane Curse; must apply L4 6s silence.
            let foe_pos = s.view(foe).pos;
            s.hero(hero)
                .cast_on(AbilityId::ARCANE_CURSE, foe_pos)
                .until_cast();
            s.wait_for_effect(hero, EffectId::LAST_WORD_SILENCE, secs(1.0));
            assert_eq!(
                s.view(hero).effect_duration(EffectId::LAST_WORD_SILENCE),
                Some(secs(6.0))
            );
        }
    }
}

#[test]
fn last_word_vision_follows_the_enchantment_without_revealing_invisibility() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::SILENCER, HeroId::PUDGE, 350);
    s.hero(hero).level(7).learn(AbilityId::LAST_WORD, 4);
    s.disarm_all(&[hero, foe], secs(10.0));

    s.hero(hero)
        .cast_on(AbilityId::LAST_WORD, foe)
        .until_effect(foe, EffectId::LAST_WORD);

    let remote = ARENA_WEST + Vec2::from_ints(3100, 0);
    s.hero(foe).at(remote);
    assert!(
        s.entity_of(hero, foe).is_some(),
        "Last Word must reveal target through fog"
    );

    // Shadow Blade invisibility hides foe despite Last Word vision.
    s.hero(foe).item("item_invis_sword");
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_until(secs(1.0), "foe turns invisible", |srv| {
        srv.view(foe).is_invisible()
    });
    assert!(
        s.entity_of(hero, foe).is_none(),
        "Last Word vision must not grant True Sight over invisibility"
    );

    // Basic dispel removes Last Word and its vision grant.
    s.basic_dispel_debuffs(foe);
    s.wait_until(secs(1.0), "Last Word dispelled", |srv| {
        !srv.view(foe).has_effect(EffectId::LAST_WORD)
    });
    // Break invisibility by moving/attacking; Radiant still must not see foe in fog.
    s.hero(foe).move_to(remote + Vec2::from_ints(50, 0));
    s.advance(secs(0.2));
    assert!(s.entity_of(hero, foe).is_none());
}

#[test]
fn glaives_bounce_from_lethal_hits_and_requires_the_bounce_to_land() {
    for (evasion, ethereal) in [(false, false), (true, false), (false, true)] {
        let (mut s, [hero, foe, extra]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::SILENCER)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::GLAIVES_OF_WISDOM, 1)
                    .shard(),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
                SeatSpec::dire(if evasion {
                    HeroId::WINDRUNNER
                } else {
                    HeroId::LION
                })
                .at(ARENA_WEST + Vec2::from_ints(500, 0)),
            ])
            .build();
        s.disarm_all(&[foe, extra], secs(10.0));
        if evasion {
            s.hero(extra).level(7).learn(AbilityId::WINDRUN, 4);
            s.hero(extra).cast(AbilityId::WINDRUN).until_cast();
        }
        if ethereal {
            s.hero(extra).item("item_ghost");
            s.hero(extra).use_item("item_ghost").until_cast();
            s.wait_until(secs(1.0), "extra is ethereal", |srv| {
                srv.view(extra).is_ethereal()
            });
        }
        // Lower foe so a single Glaive kills it.
        s.hero(foe).set_pools(1, 100);
        let extra_int = int_of(&s, extra);
        let mark = s.checkpoint();
        s.hero(hero)
            .cast_on(AbilityId::GLAIVES_OF_WISDOM, foe)
            .until_death_of(foe);
        // Permanent Brain Drain INT is awarded on kill; temp GLAIVES_INT_BUFF is NOT applied from dead foe.
        let caster_int_at_kill = int_of(&s, hero);
        assert!(!s.view(hero).has_effect(EffectId::GLAIVES_INT_BUFF));

        s.wait_for_no_projectiles(hero, secs(1.5));
        let log = s.events_for(hero).since(mark);
        if evasion {
            let extra_id = s.entity_of(hero, extra).expect("extra visible");
            assert!(
                log.all().any(
                    |e| matches!(e.kind, EventKind::Missed { target, .. } if target == extra_id)
                ),
                "100% evasion must make bounced Glaive miss"
            );
        }
        let transferred = if evasion || ethereal { 0 } else { 4 };
        assert_eq!(int_of(&s, extra), extra_int - transferred);
        assert_eq!(int_of(&s, hero), caster_int_at_kill + transferred);
    }
}

#[test]
fn glaives_intelligence_activates_as_a_pair_and_each_hit_expires_independently() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(30)
                .learn(AbilityId::GLAIVES_OF_WISDOM, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(30)
                .item("item_heart"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    let before = [int_of(&s, hero), int_of(&s, foe)];

    s.hero(foe).spell_immune(secs(1.0));
    s.hero(hero)
        .cast_on(AbilityId::GLAIVES_OF_WISDOM, foe)
        .until_damage_on(foe);
    s.hero(hero).stop();
    s.hero(hero).stop();
    assert_eq!([int_of(&s, hero), int_of(&s, foe)], before);

    s.wait_until(secs(1.5), "first BKB ends", |srv| {
        !srv.view(foe).is_debuff_immune()
    });
    assert_eq!(
        [int_of(&s, hero), int_of(&s, foe)],
        [before[0] + 2, before[1] - 2]
    );

    // Reapplying debuff immunity suppresses both sides of the pair, then restores when it ends.
    s.hero(foe).spell_immune(secs(0.3));
    assert_eq!([int_of(&s, hero), int_of(&s, foe)], before);
    s.wait_until(secs(0.6), "second BKB ends", |srv| {
        !srv.view(foe).is_debuff_immune()
    });
    assert_eq!(
        [int_of(&s, hero), int_of(&s, foe)],
        [before[0] + 2, before[1] - 2]
    );

    // Wait 1.5s, then hit again: stacks to +4/-4, then when first 10s stack expires drops to +2/-2.
    s.advance(secs(1.5));
    s.hero(hero)
        .cast_on(AbilityId::GLAIVES_OF_WISDOM, foe)
        .until_damage_on(foe);
    s.hero(hero).stop();
    s.hero(hero).control(hero, ControlKind::Disarm, secs(11.0));
    assert_eq!(
        [int_of(&s, hero), int_of(&s, foe)],
        [before[0] + 4, before[1] - 4]
    );
    s.wait_until(secs(9.0), "first stack expires independently", |srv| {
        int_of(srv, hero) == before[0] + 2
    });
    assert_eq!(int_of(&s, foe), before[1] - 2);

    // Killing foe awards +1 permanent INT and clears the remaining temporary steal.
    s.kill_attributed(hero, foe);
    s.wait_until(secs(1.0), "foe dies", |srv| !srv.is_alive(foe));
    s.wait_for_respawn(foe, secs(2.0));
    assert_eq!(
        [int_of(&s, hero), int_of(&s, foe)],
        [before[0] + 1, before[1] - 1]
    );
    assert!(!s.view(hero).has_effect(EffectId::GLAIVES_INT_BUFF));
}

#[test]
fn last_word_aoe_enchants_bkb_targets_and_deals_magical_damage_on_expiry() {
    let (mut s, [hero, foe, secondary]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::LAST_WORD, 4)
                .talent("special_bonus_unique_silencer_4"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(450, 160)),
        ])
        .build();
    s.disarm_all(&[hero, foe, secondary], secs(15.0));
    s.activate_bkb(secondary);

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::LAST_WORD, foe_pos)
        .until_effect(secondary, EffectId::LAST_WORD);
    assert_eq!(s.view(secondary).vision_grant, None);

    let mr = s.view(secondary).magic_resist;
    let diff = (int_of(&s, hero) - int_of(&s, secondary)).max(0);
    let raw = 240 + diff * 5 / 2;
    let expected = reported_magic(raw, mr);
    assert!(expected > 0 && expected < raw);

    s.wait_for_effect(secondary, EffectId::LAST_WORD_SILENCE, secs(4.5));
    assert!(!s.view(secondary).has_effect(EffectId::LAST_WORD));
    let dmg = s
        .events_for(hero)
        .since(mark)
        .damaged(secondary)
        .by(Inflictor::Ability(AbilityId::LAST_WORD))
        .kind(DamageKind::Magical)
        .total();
    assert_eq!(dmg, expected);
    assert!(s.view(secondary).is_debuff_immune());
    assert!(!s.view(secondary).is_silenced());

    // Once BKB ends, the remaining Last Word silence activates.
    s.wait_until(secs(6.5), "BKB ends on secondary", |srv| {
        !srv.view(secondary).is_debuff_immune()
    });
    assert!(
        s.view(secondary).is_silenced(),
        "the remaining silence activates once BKB ends"
    );
}

#[test]
fn last_word_consumed_by_a_spell_cast_deals_magical_damage_through_bkb() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::LAST_WORD, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(7)
                .learn(AbilityId::MEAT_HOOK, 1),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    s.activate_bkb(foe);

    s.hero(hero)
        .cast_on(AbilityId::LAST_WORD, foe)
        .until_effect(foe, EffectId::LAST_WORD);
    let mr = s.view(foe).magic_resist;
    let diff = (int_of(&s, hero) - int_of(&s, foe)).max(0);
    let expected = reported_magic(240 + diff * 5 / 2, mr);

    let mark = s.checkpoint();
    let aim = s.view(foe).pos + Vec2::from_ints(0, 400);
    s.hero(foe).cast_on(AbilityId::MEAT_HOOK, aim).until_cast();
    s.wait_for_effect(foe, EffectId::LAST_WORD_SILENCE, secs(1.0));
    assert!(!s.view(foe).has_effect(EffectId::LAST_WORD));
    let dmg = s
        .events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::LAST_WORD))
        .kind(DamageKind::Magical)
        .total();
    assert_eq!(dmg, expected);
    assert!(s.view(foe).is_debuff_immune());
    assert!(!s.view(foe).is_silenced());
}

#[test]
fn an_arcane_curse_its_target_lengthens_stays_within_its_full_length_for_clients() {
    // TestServer validates every snapshot through real ClientSession + fogless spectator.
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ARCANE_CURSE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(7)
                .learn(AbilityId::MEAT_HOOK, 1),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::ARCANE_CURSE, foe_pos)
        .until_effect(foe, EffectId::ARCANE_CURSE);
    let base_dur = s
        .view(foe)
        .effect_duration(EffectId::ARCANE_CURSE)
        .expect("base curse duration");
    assert_eq!(base_dur, secs(6.0));

    let aim = foe_pos + Vec2::from_ints(0, 400);
    for _ in 0..2 {
        s.hero(foe).refresh_hero(true, true);
        s.hero(foe).cast_on(AbilityId::MEAT_HOOK, aim).until_cast();
        s.advance(secs(1.0));
    }

    let eff = s
        .full_view()
        .seat_hero(foe)
        .unwrap()
        .effect(EffectId::ARCANE_CURSE)
        .expect("lengthened curse");
    assert!(
        eff.ticks_left > Some(6 * rules::TICKS_PER_SECOND),
        "lengthened curse must outlast its initial 6s duration ({eff:?})"
    );
    assert!(
        eff.ticks_left <= eff.ticks_total,
        "ticks_left must stay <= ticks_total for ClientSession acceptance ({eff:?})"
    );
    // Advancing steps validates every subsequent spectator + seat ClientSession snapshot cleanly.
    s.advance(ms(150));
}

#[test]
fn silencer_brain_drain_caps_at_base_int_minus_one() {
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 6. Silencer Brain Drain caps at base INT - 1 (never steals Mystic Staff bonus INT).
    {
        let (mut s, [silencer, pa]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SILENCER).at(ARENA),
                SeatSpec::dire(HeroId::PHANTOM_ASSASSIN)
                    .at(arena_east(300))
                    .item("item_mystic_staff"),
            ])
            .build();
        for _ in 0..16 {
            s.hero(pa).suicide();
            s.advance(ms(100));
            s.hero(pa).respawn().at(arena_east(300)).stop();
        }
        let stolen = s
            .view(silencer)
            .effect_stacks(Ef::BRAIN_DRAIN_GAIN)
            .unwrap_or(0);
        assert!(
            stolen <= 14,
            "Brain Drain caps at 14 from L1 PA (15 base INT), got {stolen}"
        );
    }
}

/// H3-094 (M4): `silencer_glaives_of_wisdom` must NOT steal Intelligence from enemy illusions.
/// Live Dota 7.42a Run 1: `silencer_int_gained_from_illu = 0`.
#[test]
fn silencer_glaives_of_wisdom_does_not_steal_int_from_illusion() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Order;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [silencer, axe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .at(RIVER)
            .level(15)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .item(ItemId::MANTA),
    ])
    .preset(RulePreset::SoloMid)
    .seed(13)
    .build();

    let ills = s.spawn_manta_illusions(axe);
    let int_before = s.view(silencer).attributes.intelligence;
    let glaives = s.view(silencer).ability_slot(AbilityId::GLAIVES_OF_WISDOM);
    s.hero(silencer).order(Order::ToggleAuto { slot: glaives });
    s.hero(silencer).attack(ills[0]).until_hit_on(ills[0]);

    assert_eq!(
        s.view(silencer).attributes.intelligence,
        int_before,
        "Dota 7.42a: Glaives of Wisdom must NOT steal INT from enemy illusions"
    );
}
