//! Largo (`npc_dota_hero_largo`, Dota 7.42a) black-box causal E2E tests.

use std::time::Duration;

use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, RuneKind,
    StatusFlags, TalentSlot, Team, Vec2,
};
use bota_proto::{DraftedKit, SlotId};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, ms, secs};

#[test]
fn largo_l1_stats_and_view_within_max_ability_slots() {
    let (s, [largo, _]) =
        TestServer::arena_duel_held(HeroId::LARGO, bota_proto::HeroId::PUDGE, 300);
    let v = s.view(largo);
    assert_eq!(v.move_speed, Fixed::from_int(290));
    assert_eq!(v.attack_range, Fixed::from_int(150));
    assert_eq!(v.attributes.strength, Fixed::from_int(24));
    assert_eq!(v.attributes.agility, Fixed::from_int(14));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(21));
    assert_eq!(
        v.ability_bar(),
        [
            AbilityId::CATCHY_LICK,
            AbilityId::FROGSTOMP,
            AbilityId::CROAK_OF_GENIUS,
            AbilityId::AMPHIBIAN_RHAPSODY,
        ]
    );
}

#[test]
fn encore_innate_amplifies_friendly_buff_duration_and_shard_repeats_buff() {
    let (mut s, [largo, ally, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::CROAK_OF_GENIUS, 1)
                .shard(),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();

    // Base Croak of Genius L1 is 15s; at L10 Encore adds +25% (15% + 1%/lvl) -> 18.75s.
    s.hero(largo)
        .cast_on(AbilityId::CROAK_OF_GENIUS, ally)
        .until_effect(ally, EffectId::LARGO_CROAK_OF_GENIUS_BUFF);
    let ally_dur = s
        .view(ally)
        .effect_duration(EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
        .expect("Croak of Genius duration");
    assert_duration_approx(ally_dur, secs(18.75), ms(50), "Encore extends Croak by 25%");
    assert!(
        s.view(largo)
            .has_effect(EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
    );
}

#[test]
fn catchy_lick_pulls_dispels_damages_regen_and_charges_talent() {
    let (mut s, [largo, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::CATCHY_LICK, 4)
                .talent(TalentSlot(5)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .item(ItemId::PHASE_BOOTS),
        ])
        .build();
    s.hold_and_disarm_all(&[largo, foe], secs(15.0));

    // Give enemy a basic-dispellable buff (Phase Boots active).
    s.hero(foe).use_item(ItemId::PHASE_BOOTS).until_completed();
    let dist_before = s.view(foe).pos.x - s.view(largo).pos.x;
    let mark = s.checkpoint();
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, foe)
        .until_hit();
    s.advance(ms(350));

    let dist_after = s.view(foe).pos.x - s.view(largo).pos.x;
    assert!(dist_after < dist_before - Fixed::from_int(200));
    assert_eq!(
        s.events_for(largo)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::CATCHY_LICK))
            .amounts(),
        [249]
    );
    assert!(s.view(largo).has_effect(EffectId::LARGO_CATCHY_LICK_BUFF));

    // Second charge from L20R casts immediately and deals identical damage.
    let mark2 = s.checkpoint();
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, foe)
        .until_hit();
    assert_eq!(
        s.events_for(largo)
            .since(mark2)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::CATCHY_LICK))
            .amounts(),
        [249]
    );
}

#[test]
fn frogstomp_pulses_damage_ministun_slow_bkb_and_l25_talent() {
    let (mut s, [largo, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::FROGSTOMP, 4)
                .talent(TalentSlot(1))
                .talent(TalentSlot(6)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[largo, foe], secs(15.0));

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(largo)
        .cast_on(AbilityId::FROGSTOMP, foe_pos)
        .until_damage_on(foe);
    assert_eq!(
        s.events_for(largo)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::FROGSTOMP))
            .amounts(),
        [64]
    );
    assert!(s.view(foe).has_effect(EffectId::LARGO_FROGSTOMP_SLOW));

    // 7.42 BKB: wait for 0.1s ministun to end, then activate BKB; pulses still deal mitigated damage without stun.
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(0.5));
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let bkb_mark = s.checkpoint();
    s.wait_until(secs(2.0), "2 BKB frogstomp pulses", |s| {
        s.events_for(largo)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::FROGSTOMP))
            .count()
            >= 2
    });
    assert_eq!(
        &s.events_for(largo)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::FROGSTOMP))
            .amounts()[..2],
        &[26, 26]
    );
    assert!(!s.view(foe).is_stunned());
}

#[test]
fn croak_of_genius_reduces_mana_cost_and_reverberates_spell_damage() {
    let (mut s, [largo, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::CATCHY_LICK, 4)
                .learn(AbilityId::FROGSTOMP, 4)
                .learn(AbilityId::CROAK_OF_GENIUS, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s.hold_and_disarm_all(&[largo, foe], secs(20.0));

    let base_cost = s.view(largo).ability_mana_cost(AbilityId::CATCHY_LICK);
    s.hero(largo)
        .cast_on(AbilityId::CROAK_OF_GENIUS, largo)
        .until_effect(largo, EffectId::LARGO_CROAK_OF_GENIUS_BUFF);
    assert!(s.view(largo).ability_mana_cost(AbilityId::CATCHY_LICK) < base_cost);

    // Catchy Lick triggers Croak reverberation DoT (40% of 340 over 5 beats -> 20 post-MR).
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, foe)
        .until_effect(foe, EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF);
    let reverb_mark = s.checkpoint();
    s.wait_until(secs(2.0), "first Croak reverb beat", |s| {
        s.events_for(largo)
            .since(reverb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::CROAK_OF_GENIUS))
            .any()
    });
    assert_eq!(
        s.events_for(largo)
            .since(reverb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::CROAK_OF_GENIUS))
            .amounts()[0],
        20
    );

    // Second spell hit stacks a separate independent Croak debuff instance.
    let foe_pos = s.view(foe).pos;
    s.hero(largo)
        .cast_on(AbilityId::FROGSTOMP, foe_pos)
        .until_damage_on(foe);
    let durs = s
        .view(foe)
        .effect_remainings(EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF);
    assert!(durs.len() >= 2 && durs[0] < durs[1]);

    // Basic dispel (Lotus Orb self-cast after Frogstomp 0.1s ministun ends) removes Croak reverb debuffs.
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(0.5));
    s.hero(foe)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed();
    assert!(
        !s.view(foe)
            .has_effect(EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF)
    );
    let dispel_mark = s.checkpoint();
    s.advance(secs(1.2));
    s.events_for(largo)
        .since(dispel_mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::CROAK_OF_GENIUS))
        .assert_none();
}

#[test]
fn self_cast_croak_of_genius_keeps_its_duration_when_largo_spends_mana() {
    let (mut s, [largo, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::CATCHY_LICK, 4)
                .learn(AbilityId::CROAK_OF_GENIUS, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[largo, foe], secs(15.0));

    s.hero(largo)
        .cast_on(AbilityId::CROAK_OF_GENIUS, largo)
        .until_effect(largo, EffectId::LARGO_CROAK_OF_GENIUS_BUFF);
    let t0 = s.game_time();
    let rem0 = s
        .view(largo)
        .effect_remaining(EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
        .unwrap();
    let mana0 = s.view(largo).mana;

    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, foe)
        .until_hit();
    assert!(s.view(largo).mana < mana0);
    let elapsed = s.game_time() - t0;
    let rem1 = s
        .view(largo)
        .effect_remaining(EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
        .unwrap();
    assert_duration_approx(
        rem1,
        rem0 - elapsed,
        ms(50),
        "self-cast Croak keeps duration",
    );
}

#[test]
fn amphibian_rhapsody_stance_songs_groovin_scepter_and_reset() {
    let (mut s, [largo, ally, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::AMPHIBIAN_RHAPSODY, 3)
                .scepter()
                .talent(TalentSlot(4)),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    let base_armor = s.view(largo).armor;
    s.hero(largo)
        .cast(AbilityId::AMPHIBIAN_RHAPSODY)
        .until_cast();
    assert!(s.view(largo).is_disarmed());
    assert_eq!(
        s.view(largo).ability_bar(),
        [
            AbilityId::LARGO_SONG_FIGHT_SONG,
            AbilityId::LARGO_SONG_DOUBLE_TIME,
            AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
            AbilityId::AMPHIBIAN_RHAPSODY,
        ]
    );
    let base_song_mana = s
        .view(largo)
        .ability_mana_cost(AbilityId::LARGO_SONG_FIGHT_SONG);

    // Strum Bullbelly Blitz (Fight Song) on beat -> 37 Magical to foe, 1 Groovin' stack, ally buff.
    let mark = s.checkpoint();
    s.hero(largo)
        .cast(AbilityId::LARGO_SONG_FIGHT_SONG)
        .until_cast();
    assert_eq!(
        s.events_for(largo)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::LARGO_SONG_FIGHT_SONG))
            .amounts(),
        [37]
    );
    assert!(s.view(largo).armor > base_armor);
    assert!(
        s.view(largo)
            .ability_mana_cost(AbilityId::LARGO_SONG_FIGHT_SONG)
            < base_song_mana
    );
    assert!(s.view(ally).has_effect(EffectId::LARGO_FIGHT_SONG_BUFF));

    // Shared song cooldown + Scepter allows double-strumming a second distinct song on same beat.
    assert_eq!(
        s.view(largo)
            .ability_level(AbilityId::LARGO_SONG_DOUBLE_TIME),
        Some(3)
    );
    assert!(
        s.view(largo)
            .ability_cooldown_remaining(AbilityId::LARGO_SONG_FIGHT_SONG)
            > Duration::ZERO
    );
    s.wait_until(secs(0.5), "Scepter double-strum cooldown ready", |s| {
        s.view(largo)
            .ability_ready(AbilityId::LARGO_SONG_DOUBLE_TIME)
    });
    let armor_1 = s.view(largo).armor;
    s.hero(largo)
        .cast(AbilityId::LARGO_SONG_DOUBLE_TIME)
        .until_cast();
    assert!(
        s.view(largo).armor > armor_1,
        "Scepter double-strum adds 2nd Groovin' stack"
    );
    assert!(s.view(ally).has_effect(EffectId::LARGO_DOUBLE_TIME_BUFF));
    assert!(s.view(ally).has_effect(EffectId::LARGO_GROOVIN_ALLY_ARMOR));

    // Attack from buffed ally triggers bonus Magical damage from Fight Song.
    let atk_mark = s.checkpoint();
    s.hero(ally).attack(foe).until_hit();
    s.hero(ally).stop();
    let song_bonus = s
        .events_for(largo)
        .since(atk_mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::LARGO_SONG_FIGHT_SONG))
        .kind(DamageKind::Magical)
        .total();
    assert!(
        song_bonus > 0,
        "Fight Song buffed ally attack must deal bonus magic damage"
    );

    // Next beat: strum Island Elixir to heal wounded ally.
    s.hero(ally).set_pools(50, 100);
    let ally_hp = s.view(ally).hp;
    s.wait_until(secs(2.0), "song cooldown ready for next beat", |s| {
        s.view(largo)
            .ability_ready(AbilityId::LARGO_SONG_GOOD_VIBRATIONS)
    });
    s.hero(largo)
        .cast(AbilityId::LARGO_SONG_GOOD_VIBRATIONS)
        .until_cast();
    assert!(s.view(ally).hp > ally_hp);

    // ResetHero exits stance cleanly.
    s.hero(largo).reset_hero();
    assert!(!s.view(largo).is_disarmed());
    assert_eq!(s.view(largo).ability_bar()[0], AbilityId::CATCHY_LICK);
}

#[test]
fn groovin_caps_at_four_five_and_six_by_ultimate_rank() {
    for (rank, hero_lvl, expected_cap) in [(1, 6, 4u32), (2, 12, 5), (3, 18, 6)] {
        let (mut s, [largo, _foe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LARGO)
                    .at(ARENA_WEST)
                    .level(hero_lvl)
                    .learn(AbilityId::AMPHIBIAN_RHAPSODY, rank),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            ])
            .build();
        s.hold_all(&[largo, _foe]);
        s.hero(largo)
            .cast(AbilityId::AMPHIBIAN_RHAPSODY)
            .until_cast();
        let beat_origin = s.game_time();
        for beat in 0..8u32 {
            let target_t = beat_origin + secs(f64::from(beat));
            if target_t > s.game_time() {
                s.advance(target_t - s.game_time());
            }
            s.hero(largo).set_pools(100, 100);
            s.hero(largo)
                .cast(AbilityId::LARGO_SONG_FIGHT_SONG)
                .until_cast();
        }
        assert_eq!(
            s.view(largo).effect_stacks(EffectId::LARGO_GROOVIN),
            Some(expected_cap),
            "rank {rank} Groovin' must cap at {expected_cap}"
        );
    }
}

#[test]
fn catchy_lick_allied_regen_requires_a_dispel_and_enemy_regen_requires_a_kill() {
    let (mut s, [largo, ally, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::CATCHY_LICK, 4),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    // Hold only (no Disarm debuff on ally, since Catchy Lick would dispel Disarm and grant regen).
    s.hold_all(&[largo, ally, foe]);

    // Ally with no debuff: pulled, NO regen buff.
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, ally)
        .until_cast();
    s.advance(ms(400));
    assert!(!s.view(largo).has_effect(EffectId::LARGO_CATCHY_LICK_BUFF));
    assert!(s.view(ally).pos.x < ARENA_WEST.x + Fixed::from_int(160));

    // Enemy with no buff that survives: NO regen buff.
    s.hero(largo).refresh();
    s.hero(foe).set_pools(50, 100);
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, foe)
        .until_hit();
    assert!(s.is_alive(foe));
    assert!(!s.view(largo).has_effect(EffectId::LARGO_CATCHY_LICK_BUFF));

    // Killing enemy grants Catchy Lick regen buff.
    s.hero(largo).refresh();
    s.hero(foe).set_pools(5, 100);
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, foe)
        .until_death_of(foe);
    assert!(s.view(largo).has_effect(EffectId::LARGO_CATCHY_LICK_BUFF));
}

#[test]
fn encore_shard_repeats_a_drafted_friendly_buff_to_the_nearest_ally() {
    let kits = vec![
        DraftedKit::new(
            SlotId(0),
            vec![
                AbilityId::FROST_SHIELD,
                AbilityId::FROGSTOMP,
                AbilityId::CROAK_OF_GENIUS,
                AbilityId::AMPHIBIAN_RHAPSODY,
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
        DraftedKit::new(
            SlotId(2),
            vec![
                AbilityId::STORM_BOLT,
                AbilityId::GREAT_CLEAVE,
                AbilityId::WARCRY,
                AbilityId::GODS_STRENGTH,
            ],
        ),
        DraftedKit::new(
            SlotId(3),
            vec![
                AbilityId::DRAGON_SLAVE,
                AbilityId::LIGHT_STRIKE_ARRAY,
                AbilityId::FIERY_SOUL,
                AbilityId::LAGUNA_BLADE,
            ],
        ),
    ];
    let (mut s, [largo, far, near, _foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FROST_SHIELD, 1)
                .shard(),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();

    s.hero(largo)
        .cast_on(AbilityId::FROST_SHIELD, largo)
        .until_effect(largo, EffectId::LICH_FROST_SHIELD);
    assert!(s.view(near).has_effect(EffectId::LICH_FROST_SHIELD));
    assert!(!s.view(far).has_effect(EffectId::LICH_FROST_SHIELD));
}

#[test]
fn catchy_lick_pulls_a_rune_over_three_tenths_of_a_second() {
    let (mut s, [largo, _foe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::CATCHY_LICK, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST - Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_all(&[largo, _foe]);
    s.spawn_rune(RuneKind::Haste, ARENA_WEST);
    let rune_pos = s
        .spectator()
        .current()
        .expect("spectator view")
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Haste)
        .expect("spawned rune in spectator view")
        .pos;
    s.hero(largo).hold().at(rune_pos - Vec2::from_ints(300, 0));
    let rune = *s
        .view_of(largo)
        .rune_of_kind(RuneKind::Haste)
        .expect("spawned rune visible");

    let cast_start = s.game_time();
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, rune.id)
        .until_cast();
    let after_cast = s.game_time();
    s.wait_until(secs(1.0), "rune pulled to Largo", |s| {
        s.view_of(largo)
            .rune_of_kind(RuneKind::Haste)
            .is_none_or(|r| r.pos.within(s.view(largo).pos, Fixed::from_int(30)))
    });
    let pull_dur = s.game_time() - after_cast;
    assert_duration_approx(pull_dur, ms(300), ms(100), "rune pull lasts ~0.3s");
    assert!(s.game_time() > cast_start);
}

#[test]
fn blocked_catchy_lick_spends_one_charge_and_echo_spends_none() {
    let (mut s, [largo, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::CATCHY_LICK, 4)
                .talent(TalentSlot(5)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::LINKENS_SPHERE)
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s.hold_and_disarm_all(&[largo, foe], secs(15.0));

    s.hero(foe)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed();
    let foe_hp = s.view(foe).hp;
    let largo_hp = s.view(largo).hp;
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, foe)
        .until_cast();
    s.advance(ms(300));
    assert_eq!(s.view(largo).ability_charges(AbilityId::CATCHY_LICK), 1);
    assert_eq!(s.view(foe).hp, foe_hp, "Linken's blocks Catchy Lick on foe");
    assert!(
        s.view(largo).hp < largo_hp,
        "Lotus Orb still reflects Catchy Lick onto Largo"
    );
}

#[test]
fn shard_encore_ignores_allied_creeps() {
    let kits = vec![
        DraftedKit::new(
            SlotId(0),
            vec![
                AbilityId::FROST_SHIELD,
                AbilityId::FROGSTOMP,
                AbilityId::CROAK_OF_GENIUS,
                AbilityId::AMPHIBIAN_RHAPSODY,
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
    let (mut s, [largo, _foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FROST_SHIELD, 1)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    let creep =
        s.spawn_demo_melee_creep(largo, Team::Radiant, ARENA_WEST + Vec2::from_ints(120, 0));

    s.hero(largo)
        .cast_on(AbilityId::FROST_SHIELD, creep)
        .until_cast();
    s.wait_for_unit_effect(creep, EffectId::LICH_FROST_SHIELD, secs(1.0));
    assert!(!s.view(largo).has_effect(EffectId::LICH_FROST_SHIELD));
}

#[test]
fn shard_encore_duplicates_lotus_orb_on_largo_and_nearest_ally() {
    let (mut s, [largo, near, far, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .shard()
                .item(ItemId::LOTUS_ORB),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(140, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(320, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();

    // 1. Cast Lotus Orb on allied hero -> both ally and Largo gain Echo Shell with single mana cost.
    let mana_before = s.view(largo).mana;
    s.hero(largo)
        .use_item_on(ItemId::LOTUS_ORB, near)
        .until_effect(near, EffectId::LOTUS_ORB_ACTIVE);
    assert!(s.view(largo).has_effect(EffectId::LOTUS_ORB_ACTIVE));
    assert!(
        mana_before - s.view(largo).mana <= 175,
        "Encore duplicate must spend no extra Lotus Orb mana (175)"
    );

    // 2. Self-cast Lotus Orb -> both Largo and nearest ally gain Echo Shell (not far ally).
    s.wait_for_effect_end(largo, EffectId::LOTUS_ORB_ACTIVE, secs(10.0));
    s.hero(largo).refresh();
    s.hero(largo)
        .use_item_on(ItemId::LOTUS_ORB, largo)
        .until_effect(largo, EffectId::LOTUS_ORB_ACTIVE);
    assert!(s.view(near).has_effect(EffectId::LOTUS_ORB_ACTIVE));
    assert!(!s.view(far).has_effect(EffectId::LOTUS_ORB_ACTIVE));
}

#[test]
fn shard_encore_duplicates_linkens_sphere_spellblock_independently() {
    let (mut s, [largo, ally, foe1, foe2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .shard()
                .item(ItemId::LINKENS_SPHERE),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(140, 0)),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(350, -80))
                .level(10)
                .learn(AbilityId::HEX, 4),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(350, 80))
                .level(10)
                .learn(AbilityId::HEX, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[largo, ally, foe1, foe2], secs(15.0));

    s.hero(largo)
        .use_item_on(ItemId::LINKENS_SPHERE, ally)
        .until_completed();
    assert!(!s.view(largo).item_ready(ItemId::LINKENS_SPHERE));

    // Both foe1->ally and foe2->largo Hex casts are independently absorbed!
    s.hero(foe1).cast_on(AbilityId::HEX, ally).until_cast();
    s.hero(foe2).cast_on(AbilityId::HEX, largo).until_cast();
    assert!(!s.view(ally).is_hexed());
    assert!(!s.view(largo).is_hexed());
}

#[test]
fn enemy_largo_ability_bar_during_amphibian_rhapsody_matches_live_and_team_replay() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [axe, largo]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LARGO)
                .at(ARENA_EAST)
                .level(12)
                .max_abilities(),
        ])
        .build();
    s.hero(largo)
        .cast(AbilityId::AMPHIBIAN_RHAPSODY)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.3));
    assert!(
        s.view_of(largo)
            .hero_ability_bar(HeroId::LARGO)
            .unwrap()
            .contains(&AbilityId::LARGO_SONG_FIGHT_SONG)
    );
    assert!(s.view_of(axe).hero_ability_bar(HeroId::LARGO).is_some());
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.hero_ability_bar(HeroId::LARGO));
}

#[test]
fn largo_in_amphibian_rhapsody_reads_the_same_live_and_in_both_team_replays_on_every_tick() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [_axe, largo]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LARGO)
                .at(ARENA_EAST)
                .level(12)
                .max_abilities(),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(largo).cast(AbilityId::AMPHIBIAN_RHAPSODY);
    s.advance(secs(1.6));
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn catchy_lick_on_a_rune_refunds_its_mana() {
    use bota_core::DOTA_RUNE_SPOTS;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RuneKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let spot = DOTA_RUNE_SPOTS[0].at;
    let (mut s, [largo, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(spot + Vec2::from_ints(350, 0))
                .level(4)
                .learn(AbilityId::CATCHY_LICK, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = s.view_of(largo).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(largo).refresh();
    let before = s.view(largo).mana;
    assert_eq!(before, s.view(largo).max_mana);
    let mark = s.checkpoint();
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, rune)
        .until_cast_within(secs(1.0));
    let cast_t = s
        .events_for(largo)
        .since(mark)
        .casts()
        .ability(AbilityId::CATCHY_LICK)
        .first_time()
        .unwrap();
    s.advance(secs(0.5));
    let elapsed = s.game_time() - cast_t;
    assert_eq!(
        s.view(largo)
            .ability_cooldown_remaining(AbilityId::CATCHY_LICK),
        secs(15.0) - elapsed
    );
    assert_eq!(s.view(largo).mana, before);
}

#[test]
fn largo_croak_of_genius_reverberates_spell_damage_without_double_magic_resistance() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [largo, axe]) = TestServer::arena_duel_at(HeroId::LARGO, HeroId::AXE, 300);
    s.hero(largo)
        .level(15)
        .skills(&[(AbilityId::CATCHY_LICK, 4), (AbilityId::CROAK_OF_GENIUS, 4)]);
    s.hero(axe)
        .item("item_cloak")
        .item("item_cloak")
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(300));
    s.hero(largo)
        .cast_on(AbilityId::CROAK_OF_GENIUS, largo)
        .until_cast();
    s.wait_for_effect(largo, EffectId::LARGO_CROAK_OF_GENIUS_BUFF, secs(1.0));
    let mark = s.checkpoint();
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, axe)
        .until_cast();
    s.advance(secs(6.2));
    let initial = s.ability_damage_since(largo, mark, AbilityId::CATCHY_LICK, axe);
    let reverb = s.ability_damage_since(largo, mark, AbilityId::CROAK_OF_GENIUS, axe);
    assert!(initial > 0);
    let expected = initial * 40 / 100;
    assert!(
        (reverb - expected).abs() <= 5,
        "initial={initial}, expected~={expected}, got={reverb}"
    );
}

#[test]
fn largo_shard_encore_repeats_essence_distiller_heal_to_largo() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [largo, sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(200)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(400)),
        ])
        .build();
    s.hero(largo).shard().item("item_essence_distiller");
    s.hero(sven)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(200));
    s.hero(largo).destroy(axe);
    s.advance(ms(100));
    assert!(
        s.view(largo)
            .item("item_essence_distiller")
            .charges
            .unwrap_or(0)
            >= 1
    );
    s.hero(largo)
        .use_item_on("item_essence_distiller", sven)
        .until_cast();
    s.advance(ms(150));
    assert!(s.view(sven).has_effect(EffectId::ESSENCE_DISTILLER_HEAL));
    assert!(
        s.view(largo).has_effect(EffectId::ESSENCE_DISTILLER_HEAL),
        "Shard Encore repeats Essence Distiller heal onto Largo"
    );
}

#[test]
fn largo_groovin_armor_aura_persists_while_groovin_stacks_linger() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [largo, sven, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::AMPHIBIAN_RHAPSODY, 3)
                .talent(TalentSlot(4)),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(200)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    s.hero(sven)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(200));
    s.hero(largo)
        .cast(AbilityId::AMPHIBIAN_RHAPSODY)
        .until_cast();
    s.advance(ms(100));
    s.hero(largo)
        .cast(AbilityId::LARGO_SONG_FIGHT_SONG)
        .until_cast();
    s.advance(secs(1.0));
    s.hero(largo)
        .cast(AbilityId::LARGO_SONG_FIGHT_SONG)
        .until_cast();
    s.advance(secs(0.7));
    assert!(s.view(largo).has_effect(EffectId::LARGO_GROOVIN));
    assert!(s.view(sven).has_effect(EffectId::LARGO_GROOVIN_ALLY_ARMOR));

    // Toggle Rhapsody OFF -> Groovin' stacks linger 5s and ally keeps armor aura!
    s.hero(largo)
        .cast(AbilityId::AMPHIBIAN_RHAPSODY)
        .until_cast();
    s.advance(secs(1.0));
    assert!(s.view(largo).has_effect(EffectId::LARGO_GROOVIN));
    assert!(
        s.view(sven).has_effect(EffectId::LARGO_GROOVIN_ALLY_ARMOR),
        "ally keeps Groovin' Armor Aura while stacks linger"
    );
}
