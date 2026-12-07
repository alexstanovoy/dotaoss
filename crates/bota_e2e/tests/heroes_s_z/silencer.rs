//! Protocol-only causal E2E tests for Silencer (`npc_dota_hero_silencer`, Dota 7.42a).

use crate::common::*;
use bota_proto::{Attribute, RulePreset};
use bota_testkit::{CausalEvent, arena_offset};

fn me() -> Seat {
    Seat::rad(Hero::SILENCER)
}

fn int_of(s: &TestServer, seat: SeatHandle) -> i32 {
    s.view(seat).attributes.intelligence.to_int()
}

fn reported_magic(raw: i32, magic_resist: Fixed) -> i32 {
    let resist_bp = magic_resist.mul_ratio(10_000, 1).to_int();
    let reduced = Fixed::from_int(raw).mul_ratio(10_000 - resist_bp, 10_000);
    let whole = reduced.to_int();
    whole + i32::from(reduced.raw > Fixed::from_int(whole).raw)
}

#[test]
fn silencer_l1_stats_and_brain_drain_permanent_steal_and_suffer_in_silence() {
    let (mut s, [sil, foe]) = TestServer::arena([me(), pudge_at(400)])
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .passive()
        .build();

    {
        let st = s.view(sil);
        assert_eq!(st.primary, Some(Attribute::Intelligence));
        assert_eq!(st.attributes.strength, Fixed::from_int(19));
        assert_eq!(st.attributes.agility, Fixed::from_int(22));
        assert_eq!(st.attributes.intelligence, Fixed::from_int(25));
        assert_eq!(st.move_speed, Fixed::from_int(300));
        assert_eq!(st.attack_range, Fixed::from_int(600));
        assert_eq!(st.ability_level(Ab::BRAIN_DRAIN), Some(1));
    }

    let before = [int_of(&s, sil), int_of(&s, foe)];
    s.hero(sil).item(Item::DAGON);
    let dagon = |s: &mut TestServer| {
        s.hero(sil)
            .use_item_on(Item::DAGON, foe)
            .until_hit_on(foe)
            .damage_on(foe)
    };

    // Suffer in Silence: +5.5% bonus damage to silenced enemies at L1, disabled by Break.
    let dmg_unsilenced = dagon(&mut s);
    s.hero(foe).refresh();
    s.hero(sil)
        .refresh()
        .control(foe, ControlKind::Silence, secs(4.0));
    let dmg_silenced = dagon(&mut s);
    assert!(
        dmg_silenced > dmg_unsilenced,
        "{dmg_silenced} <= {dmg_unsilenced}"
    );

    s.hero(foe).refresh();
    s.hero(sil)
        .refresh()
        .break_passives(secs(1.0))
        .control(foe, ControlKind::Silence, secs(4.0));
    assert_eq!(dagon(&mut s), dmg_unsilenced);

    // Permanent INT steal: dying while silenced gives +2/-2 INT; Silencer dying keeps stolen INT.
    s.hero(foe).refresh();
    s.hero(sil).refresh();
    s.wait_status_end(sil, Sf::BROKEN);
    let pre = [int_of(&s, sil), int_of(&s, foe)];
    s.hero(sil).control(foe, ControlKind::Silence, secs(4.0));
    for (k, v) in [(sil, foe), (foe, sil)] {
        s.deal_damage(k, v, 10_000, Dk::Pure);
        s.wait_death(v);
        s.wait_respawn(v);
    }
    assert_eq!([int_of(&s, sil), int_of(&s, foe)], [pre[0] + 2, pre[1] - 2]);

    // Aegis reincarnation does NOT trigger permanent INT steal.
    s.hero(sil).at(ARENA_WEST);
    s.hero(foe).at(arena_east(400));
    for (unit, killer) in [(sil, foe), (foe, sil)] {
        s.hero(unit).item("item_aegis");
        s.deal_damage(killer, unit, 10_000, Dk::Pure);
        s.wait_death(unit);
        s.wait_respawn(unit);
    }
    assert_eq!([int_of(&s, sil), int_of(&s, foe)], [pre[0] + 2, pre[1] - 2]);

    // ResetHero clears permanent INT steal cleanly.
    s.hero(sil).reset_hero();
    s.hero(foe).reset_hero();
    assert_eq!([int_of(&s, sil), int_of(&s, foe)], before);
}

#[test]
fn arcane_curse_deals_application_and_dot_pauses_while_silenced_and_extends_on_cast() {
    let (mut s, [sil, foe]) = duel(
        me().level(7).learn(Ab::ARCANE_CURSE, 4),
        pudge_at(400).level(6).learn(Ab::MEAT_HOOK, 1),
    );
    let (foe_pos, hp0) = (s.view(foe).pos, s.view(foe).hp);
    s.hero(sil)
        .cast_on(Ab::ARCANE_CURSE, foe_pos)
        .until_effect(foe, Ef::ARCANE_CURSE);
    assert!(s.view(foe).hp < hp0 - 40);

    // While silenced, Arcane Curse timer pauses.
    s.hero(sil).control(foe, ControlKind::Silence, secs(1.0));
    let left0 = s.view(foe).effect_remaining(Ef::ARCANE_CURSE).unwrap();
    s.advance(secs(0.6));
    assert_eq!(
        s.view(foe).effect_remaining(Ef::ARCANE_CURSE).unwrap(),
        left0
    );

    // Once silence ends, a real enemy spell cast extends Arcane Curse by 2s.
    s.wait_status_end(foe, Sf::SILENCED);
    let left_pre = s.view(foe).effect_remaining(Ef::ARCANE_CURSE).unwrap();
    s.hero(foe)
        .cast_on(Ab::MEAT_HOOK, foe_pos + Vec2::from_ints(0, 400))
        .until_cast();
    assert!(s.view(foe).effect_remaining(Ef::ARCANE_CURSE).unwrap() > left_pre + secs(1.5));
}

#[test]
fn glaives_of_wisdom_obeys_attack_cooldown_steals_int_deals_magical_bonus_and_shard_bounces() {
    let (mut s, [sil, foe]) = arena_facing([
        me().level(7).learn(Ab::GLAIVES_OF_WISDOM, 4).shard(),
        pudge_at(400).passive(),
    ]);
    let extra = s.spawn_demo_melee_creep(foe, Team::Dire, arena_offset(500, 80));
    let (sil_int, foe_int, extra_hp, foe_mr) = (
        int_of(&s, sil),
        int_of(&s, foe),
        s.unit_view(extra).hp,
        s.view(foe).magic_resist,
    );

    let log = s.measure(sil, |s| {
        s.hero(sil)
            .cast_on(Ab::GLAIVES_OF_WISDOM, foe)
            .until_damage_on(foe)
            .stop();
        s.wait_for_no_projectiles(sil, secs(2.0));
    });
    log.assert_order(&[
        CausalEvent::attack_launched(sil),
        CausalEvent::damaged(foe, Ab::GLAIVES_OF_WISDOM),
    ]);
    let raw = (sil_int + 7) * 80 / 100;
    let glaives_dmg = log
        .damaged(foe)
        .by(Ab::GLAIVES_OF_WISDOM)
        .kind(Dk::Magical)
        .total();
    assert_eq!(glaives_dmg, reported_magic(raw, foe_mr));
    assert!(glaives_dmg < raw);
    assert_eq!(
        [int_of(&s, sil), int_of(&s, foe)],
        [sil_int + 7, foe_int - 7]
    );
    assert!(s.try_unit_view(extra).is_none_or(|u| u.hp < extra_hp));

    s.hero(sil).toggle_auto(Ab::GLAIVES_OF_WISDOM);
    s.measure(sil, |s| {
        s.hero(sil).attack(foe).until_hit();
    })
    .damaged(foe)
    .by(Ab::GLAIVES_OF_WISDOM)
    .positive()
    .assert_any();
}

#[test]
fn last_word_triggers_on_spell_cast_or_expiry_and_l20_aoe_talent() {
    let (mut s, [sil, foe]) = duel(
        me().level(20)
            .learn(Ab::LAST_WORD, 4)
            .talent("special_bonus_unique_silencer_4"),
        pudge_at(400).level(6).learn(Ab::MEAT_HOOK, 1),
    );
    let extra = s.spawn_demo_melee_creep(foe, Team::Dire, arena_offset(450, 60));
    let foe_pos = s.view(foe).pos;
    s.hero(sil)
        .cast_on(Ab::LAST_WORD, foe_pos)
        .until_effect(foe, Ef::LAST_WORD);
    s.expect_effect(extra, Ef::LAST_WORD);

    // Enemy casting a spell triggers Last Word immediately.
    let hp0 = s.view(foe).hp;
    s.hero(foe)
        .cast_on(Ab::MEAT_HOOK, foe_pos + Vec2::from_ints(0, 400))
        .until_cast();
    s.wait_effect(foe, Ef::LAST_WORD_SILENCE);
    s.expect_no_effect(foe, Ef::LAST_WORD);
    s.expect_status(foe, Sf::SILENCED);
    assert!(s.view(foe).hp < hp0 - 100);

    // Secondary creep lets Last Word expire after 4s and takes Magical damage.
    let extra_hp = s.unit_view(extra).hp;
    let expired_dmg = ab_dmg(&mut s, sil, extra, Ab::LAST_WORD, |s| {
        s.wait_effect_end(extra, Ef::LAST_WORD)
    });
    assert!(expired_dmg > 100 && s.try_unit_view(extra).is_none_or(|u| u.hp < extra_hp - 100));
}

#[test]
fn global_silence_silences_cyclone_bkb_and_fog_while_skipping_out_of_world() {
    let (mut s, [sil, foe, bkb_foe, fog_foe, void, puck, od, astral_foe]) = TestServer::arena([
        me().level(18)
            .skills(&[(Ab::ARCANE_CURSE, 4), (Ab::GLOBAL_SILENCE, 3)])
            .scepter()
            .item("item_cyclone")
            .refresh(),
        pudge_at(400),
        sven_at(450),
        axe_at(3000),
        dire(Hero::VOID_SPIRIT, 480)
            .level(6)
            .learn(Ab::DISSIMILATE, 1),
        dire(Hero::PUCK, 500).level(6).learn(Ab::PHASE_SHIFT, 4),
        Seat::rad(Hero::OBSIDIAN_DESTROYER)
            .east(200)
            .level(7)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4),
        dire(Hero::LINA, 520),
    ])
    .with_fog()
    .with_spectator()
    .build();

    assert!(!s.can_see(sil, fog_foe));
    s.hero(sil)
        .use_item_on("item_cyclone", foe)
        .until_effect(foe, Ef::CYCLONE);
    assert!(s.view(foe).is_invulnerable() && !s.view(foe).is_out_of_game());

    s.activate_bkb(bkb_foe);
    s.hero(void).cast(Ab::DISSIMILATE).until_cast();
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, astral_foe)
        .until_cast();
    for b in [void, puck, astral_foe] {
        assert!(s.full_view().seat_hero(b).unwrap().is_out_of_game());
    }

    s.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
    for target in [foe, bkb_foe, fog_foe] {
        let u = s.full_view().seat_hero(target).unwrap();
        assert!(u.has_effect(Ef::GLOBAL_SILENCE) && u.has_effect(Ef::ARCANE_CURSE));
    }
    s.expect_status(bkb_foe, Sf::SILENCED);
    for b in [void, puck, astral_foe] {
        let u = s.full_view().seat_hero(b).unwrap();
        assert!(!u.has_effect(Ef::GLOBAL_SILENCE) && !u.has_effect(Ef::ARCANE_CURSE));
    }

    s.wait_until(secs(5.0), "all banishes end", |s| {
        [void, puck, astral_foe]
            .into_iter()
            .all(|h| !s.full_view().seat_hero(h).unwrap().is_out_of_game())
    });
    assert!(
        s.full_view()
            .seat_hero(foe)
            .unwrap()
            .has_effect(Ef::GLOBAL_SILENCE)
    );
    for b in [void, puck, astral_foe] {
        assert!(
            !s.full_view()
                .seat_hero(b)
                .unwrap()
                .has_effect(Ef::GLOBAL_SILENCE)
        );
    }
}

#[test]
fn silencer_brain_drain_suffer_in_silence_and_lotus_reflection_on_last_word() {
    let (mut s, [sil, foe]) = duel(
        me().level(10)
            .learn(Ab::LAST_WORD, 4)
            .talent(TalentSlot(0))
            .item(Item::DAGON),
        pudge_at(400).item(Item::DAGON),
    );
    // L10 + L10L (+7%): +17% bonus damage vs silenced.
    let base_dmg = s
        .hero(sil)
        .use_item_on(Item::DAGON, foe)
        .until_hit_on(foe)
        .damage_on(foe);
    s.hero(foe).refresh();
    s.hero(sil)
        .refresh()
        .control(foe, ControlKind::Silence, secs(4.0));
    let amp_dmg = s
        .hero(sil)
        .use_item_on(Item::DAGON, foe)
        .until_hit_on(foe)
        .damage_on(foe);
    assert!(amp_dmg >= base_dmg * 115 / 100, "{base_dmg} -> {amp_dmg}");

    // Lotus Orb Echo Shell reflects Last Word onto Silencer.
    s.hero(foe).refresh();
    s.wait_status_end(foe, Sf::SILENCED);
    s.activate_lotus(foe);
    s.hero(sil)
        .cast_on(Ab::LAST_WORD, foe)
        .until_effect(foe, Ef::LAST_WORD);
    s.expect_effect(sil, Ef::LAST_WORD);
}

#[test]
fn arcane_curse_damage_reaches_debuff_immunity_and_slow_activates_afterward() {
    let (mut s, [sil, foe]) = duel(
        me().level(7).learn(Ab::ARCANE_CURSE, 4),
        pudge_at(300).level(20).item("item_heart"),
    );
    let pace = s.view(foe).move_speed;
    s.hero(foe).spell_immune(secs(0.6));
    let (before, foe_pos) = (s.view(foe).hp, s.view(foe).pos);
    s.hero(sil)
        .cast_on(Ab::ARCANE_CURSE, foe_pos)
        .until_effect(foe, Ef::ARCANE_CURSE);
    assert!(s.view(foe).hp < before && s.view(foe).move_speed == pace);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    assert_eq!(s.view(foe).move_speed, pace.mul_ratio(75, 100));
}

#[test]
fn scepter_curse_expires_with_global_silence_and_overlap_only_ticks_once_in_either_order() {
    for global_first in [false, true] {
        let (mut s, [sil, foe]) = duel(
            me().level(18)
                .skills(&[(Ab::ARCANE_CURSE, 4), (Ab::GLOBAL_SILENCE, 3)])
                .scepter()
                .refresh(),
            pudge_at(300).level(18),
        );
        let foe_pos = s.view(foe).pos;
        let cast_one = |s: &mut TestServer, global: bool| {
            if global {
                s.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
            } else {
                s.hero(sil).cast_on(Ab::ARCANE_CURSE, foe_pos).until_cast();
            }
        };

        cast_one(&mut s, global_first);
        s.advance(ms(170));
        let hits = ab_hits(&mut s, sil, foe, Ab::ARCANE_CURSE, |s| {
            cast_one(s, !global_first);
            s.advance(secs(2.0));
        })
        .len();
        assert_eq!(hits, 3);

        s.wait_effect_end(foe, Ef::GLOBAL_SILENCE);
        s.expect_no_status(foe, Sf::SILENCED);
        assert!(!s.view(foe).effects.iter().any(|e| e.id == Ef::ARCANE_CURSE
            && e.inflictor == Some(Inflictor::Ability(Ab::GLOBAL_SILENCE))));
        s.expect_effect(foe, Ef::ARCANE_CURSE);
    }
}

#[test]
fn last_word_triggers_when_dismember_finishes() {
    let (mut s, [sil, foe]) = arena_facing([
        me().level(7).learn(Ab::LAST_WORD, 1).disarmed(),
        pudge_at(120).level(6).learn(Ab::DISMEMBER, 1),
    ]);
    s.hero(sil)
        .cast_on(Ab::LAST_WORD, foe)
        .until_effect(foe, Ef::LAST_WORD);
    s.hero(foe).cast_on(Ab::DISMEMBER, sil).until_cast();
    s.wait_until(secs(1.0), "Pudge channels Dismember", |s| {
        s.view(foe).is_channeling()
    });
    s.expect_effect(foe, Ef::LAST_WORD);
    s.expect_no_effect(foe, Ef::LAST_WORD_SILENCE);

    s.wait_for_channel_end(foe, secs(4.0));
    s.expect_no_effect(foe, Ef::LAST_WORD);
    s.expect_effect(foe, Ef::LAST_WORD_SILENCE);
}

#[test]
fn reflected_last_word_checks_spell_block_and_preserves_the_applied_level() {
    for spell_block in [true, false] {
        let mut rad = me()
            .level(7)
            .skills(&[(Ab::ARCANE_CURSE, 1), (Ab::LAST_WORD, 4)]);
        if spell_block {
            rad = rad.item(Item::LINKENS_SPHERE);
        }
        let (mut s, [sil, foe]) = duel(rad, pudge_at(350));
        s.activate_lotus(foe);
        s.hero(sil)
            .cast_on(Ab::LAST_WORD, foe)
            .until_effect(foe, Ef::LAST_WORD);
        assert_eq!(s.view(sil).has_effect(Ef::LAST_WORD), !spell_block);
        if spell_block {
            assert!(s.view(sil).item_cooldown(Item::LINKENS_SPHERE) > secs(0.0));
        } else {
            let foe_pos = s.view(foe).pos;
            s.hero(sil).cast_on(Ab::ARCANE_CURSE, foe_pos).until_cast();
            s.wait_effect(sil, Ef::LAST_WORD_SILENCE);
            assert_eq!(
                s.view(sil).effect_duration(Ef::LAST_WORD_SILENCE),
                Some(secs(6.0))
            );
        }
    }
}

#[test]
fn last_word_vision_follows_the_enchantment_without_revealing_invisibility() {
    let (mut s, [sil, foe]) = TestServer::arena([
        me().level(7).learn(Ab::LAST_WORD, 4),
        pudge_at(350).item("item_invis_sword"),
    ])
    .with_fog()
    .facing_each_other()
    .passive()
    .build();

    s.hero(sil)
        .cast_on(Ab::LAST_WORD, foe)
        .until_effect(foe, Ef::LAST_WORD);
    let remote = arena_east(3100);
    s.hero(foe).at(remote);
    assert!(s.can_see(sil, foe));

    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_status(foe, Sf::INVISIBLE);
    assert!(!s.can_see(sil, foe));

    s.dispel(foe, false, false);
    s.wait_effect_end(foe, Ef::LAST_WORD);
    s.hero(foe).move_to(east(remote, 50)).until_arrived();
    assert!(!s.can_see(sil, foe));
}

#[test]
fn glaives_bounce_from_lethal_hits_and_requires_the_bounce_to_land() {
    for (evasion, ethereal) in [(false, false), (true, false), (false, true)] {
        let mut third = dire(
            if evasion {
                Hero::WINDRUNNER
            } else {
                Hero::LION
            },
            500,
        )
        .passive();
        if evasion {
            third = third.level(7).learn(Ab::WINDRUN, 4);
        }
        if ethereal {
            third = third.item("item_ghost");
        }
        let (mut s, [sil, foe, extra]) = arena_facing([
            me().level(7).learn(Ab::GLAIVES_OF_WISDOM, 1).shard(),
            pudge_at(400).pools(1, 100).passive(),
            third,
        ]);
        if evasion {
            s.hero(extra).cast(Ab::WINDRUN).until_cast();
        }
        if ethereal {
            s.hero(extra).use_item("item_ghost").until_cast();
            s.wait_status(extra, Sf::ETHEREAL);
        }

        let extra_int = int_of(&s, extra);
        let mark = s.checkpoint();
        s.hero(sil)
            .cast_on(Ab::GLAIVES_OF_WISDOM, foe)
            .until_death_of(foe);
        let caster_int_at_kill = int_of(&s, sil);
        s.expect_no_effect(sil, Ef::GLAIVES_INT_BUFF);

        s.wait_for_no_projectiles(sil, secs(1.5));
        if evasion {
            s.events_for(sil)
                .since(mark)
                .misses()
                .on(extra)
                .assert_any();
        }
        let transferred = if evasion || ethereal { 0 } else { 4 };
        assert_eq!(int_of(&s, extra), extra_int - transferred);
        assert_eq!(int_of(&s, sil), caster_int_at_kill + transferred);
    }
}

#[test]
fn glaives_intelligence_activates_as_a_pair_and_each_hit_expires_independently() {
    let (mut s, [sil, foe]) = TestServer::arena([
        me().level(30).learn(Ab::GLAIVES_OF_WISDOM, 1),
        pudge_at(300).level(30).item("item_heart").passive(),
    ])
    .fixed_respawn(secs(0.5))
    .facing_each_other()
    .build();
    let before = [int_of(&s, sil), int_of(&s, foe)];

    s.hero(foe).spell_immune(secs(1.0));
    s.hero(sil)
        .cast_on(Ab::GLAIVES_OF_WISDOM, foe)
        .until_damage_on(foe)
        .stop();
    assert_eq!([int_of(&s, sil), int_of(&s, foe)], before);

    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    assert_eq!(
        [int_of(&s, sil), int_of(&s, foe)],
        [before[0] + 2, before[1] - 2]
    );

    // Reapplying debuff immunity suppresses both sides of the pair, then restores when it ends.
    s.hero(foe).spell_immune(secs(0.3));
    assert_eq!([int_of(&s, sil), int_of(&s, foe)], before);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    assert_eq!(
        [int_of(&s, sil), int_of(&s, foe)],
        [before[0] + 2, before[1] - 2]
    );

    // Wait 1.5s, hit again (+4/-4); first 10s stack expires independently back to +2/-2.
    s.advance(secs(1.5));
    s.hero(sil)
        .cast_on(Ab::GLAIVES_OF_WISDOM, foe)
        .until_damage_on(foe)
        .stop()
        .disarm_self(secs(11.0));
    assert_eq!(
        [int_of(&s, sil), int_of(&s, foe)],
        [before[0] + 4, before[1] - 4]
    );
    s.wait_until(secs(9.0), "first stack expires", |s| {
        int_of(s, sil) == before[0] + 2
    });
    assert_eq!(int_of(&s, foe), before[1] - 2);

    // Killing foe awards +1 permanent INT and clears the remaining temporary steal.
    s.kill_credited(sil, foe);
    s.wait_death(foe);
    s.wait_respawn(foe);
    assert_eq!(
        [int_of(&s, sil), int_of(&s, foe)],
        [before[0] + 1, before[1] - 1]
    );
    s.expect_no_effect(sil, Ef::GLAIVES_INT_BUFF);
}

#[test]
fn last_word_aoe_enchants_bkb_targets_and_deals_magical_damage_on_expiry() {
    let (mut s, [sil, foe, sec]) = arena_passive([
        me().level(20)
            .learn(Ab::LAST_WORD, 4)
            .talent("special_bonus_unique_silencer_4"),
        pudge_at(400),
        Seat::dire(Hero::LION).offset(450, 160),
    ]);
    s.activate_bkb(sec);

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(sil)
        .cast_on(Ab::LAST_WORD, foe_pos)
        .until_effect(sec, Ef::LAST_WORD);
    assert_eq!(s.view(sec).vision_grant, None);

    let raw = 240 + (int_of(&s, sil) - int_of(&s, sec)).max(0) * 5 / 2;
    let expected = reported_magic(raw, s.view(sec).magic_resist);
    assert!(expected > 0 && expected < raw);

    s.wait_effect(sec, Ef::LAST_WORD_SILENCE);
    s.expect_no_effect(sec, Ef::LAST_WORD);
    let dmg = s
        .events_for(sil)
        .since(mark)
        .damaged(sec)
        .by(Ab::LAST_WORD)
        .kind(Dk::Magical)
        .total();
    assert_eq!(dmg, expected);
    s.expect_status(sec, Sf::DEBUFF_IMMUNE);
    s.expect_no_status(sec, Sf::SILENCED);
    s.wait_status_end(sec, Sf::DEBUFF_IMMUNE);
    s.expect_status(sec, Sf::SILENCED);
}

#[test]
fn last_word_consumed_by_a_spell_cast_deals_magical_damage_through_bkb() {
    let (mut s, [sil, foe]) = duel(
        me().level(7).learn(Ab::LAST_WORD, 4),
        pudge_at(400).level(7).learn(Ab::MEAT_HOOK, 1),
    );
    s.activate_bkb(foe);
    s.hero(sil)
        .cast_on(Ab::LAST_WORD, foe)
        .until_effect(foe, Ef::LAST_WORD);
    let raw = 240 + (int_of(&s, sil) - int_of(&s, foe)).max(0) * 5 / 2;
    let expected = reported_magic(raw, s.view(foe).magic_resist);

    let aim = s.view(foe).pos + Vec2::from_ints(0, 400);
    let dmg = s
        .measure(sil, |s| {
            s.hero(foe).cast_on(Ab::MEAT_HOOK, aim).until_cast();
            s.wait_effect(foe, Ef::LAST_WORD_SILENCE);
        })
        .damaged(foe)
        .by(Ab::LAST_WORD)
        .kind(Dk::Magical)
        .total();
    s.expect_no_effect(foe, Ef::LAST_WORD);
    assert_eq!(dmg, expected);
    s.expect_status(foe, Sf::DEBUFF_IMMUNE);
    s.expect_no_status(foe, Sf::SILENCED);
}

#[test]
fn an_arcane_curse_its_target_lengthens_stays_within_its_full_length_for_clients() {
    let (mut s, [sil, foe]) = TestServer::arena([
        me().level(7).learn(Ab::ARCANE_CURSE, 4),
        pudge_at(400).level(7).learn(Ab::MEAT_HOOK, 1),
    ])
    .with_spectator()
    .facing_each_other()
    .passive()
    .build();

    let foe_pos = s.view(foe).pos;
    s.hero(sil)
        .cast_on(Ab::ARCANE_CURSE, foe_pos)
        .until_effect(foe, Ef::ARCANE_CURSE);
    assert_eq!(
        s.view(foe).effect_duration(Ef::ARCANE_CURSE),
        Some(secs(6.0))
    );

    let aim = foe_pos + Vec2::from_ints(0, 400);
    for _ in 0..2 {
        s.hero(foe)
            .refresh_hero(true, true)
            .cast_on(Ab::MEAT_HOOK, aim)
            .until_cast();
        s.advance(secs(1.0));
    }

    let u = s.full_view().seat_hero(foe).unwrap();
    let (rem, dur) = (
        u.effect_remaining(Ef::ARCANE_CURSE),
        u.effect_duration(Ef::ARCANE_CURSE),
    );
    assert!(
        rem > Some(secs(6.0)) && rem <= dur,
        "rem={rem:?}, dur={dur:?}"
    );
    s.advance(ms(150));
}

#[test]
fn silencer_brain_drain_caps_at_base_int_minus_one() {
    let (mut s, [sil, pa]) = arena_of([
        me(),
        dire(Hero::PHANTOM_ASSASSIN, 300).item("item_mystic_staff"),
    ]);
    for _ in 0..16 {
        s.hero(pa).suicide();
        s.wait_death(pa);
        s.hero(pa).respawn().at(arena_east(300)).stop();
    }
    assert!(s.view(sil).effect_stack_count(Ef::BRAIN_DRAIN_GAIN) <= 14);
}

/// Dota 7.42a: `silencer_glaives_of_wisdom` must NOT steal Intelligence from enemy illusions.
#[test]
fn silencer_glaives_of_wisdom_does_not_steal_int_from_illusion() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [sil, axe]) = TestServer::arena([
        me().at(RIVER).level(15).max_abilities(),
        Seat::dire(Hero::AXE)
            .at(east(RIVER, 300))
            .level(15)
            .item(Item::MANTA),
    ])
    .preset(RulePreset::SoloMid)
    .seed(13)
    .build();

    let ills = s.spawn_manta_illusions(axe);
    let int0 = s.view(sil).attributes.intelligence;
    s.hero(sil)
        .toggle_auto(Ab::GLAIVES_OF_WISDOM)
        .attack(ills[0])
        .until_hit_on(ills[0]);
    assert_eq!(s.view(sil).attributes.intelligence, int0);
}
