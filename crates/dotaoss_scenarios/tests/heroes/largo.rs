//! Largo (`npc_dota_hero_largo`, Dota 7.42a) black-box causal E2E tests.

use std::time::Duration;

use dotaoss_core::DOTA_RUNE_SPOTS;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, DraftedKit, EffectId as Ef, Fixed, HeroId, ItemId, RuneKind,
    SlotId, StatusFlags as Sf, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east,
};

use dotaoss_scenarios::helpers::{ab_amounts, passive_vs_pudge, pudge_kit, rad, wait_ab_hit};

fn largo_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::LARGO, lvl, skills, dx)
}

fn largo_frost_kit() -> DraftedKit {
    DraftedKit::new(
        SlotId(0),
        vec![
            Ab::FROST_SHIELD,
            Ab::FROGSTOMP,
            Ab::CROAK_OF_GENIUS,
            Ab::AMPHIBIAN_RHAPSODY,
        ],
    )
}

fn rhapsody_replay_duel() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::LARGO)
            .at(ARENA_EAST)
            .level(12)
            .max_abilities(),
    ])
    .with_fog()
    .with_replay_parity()
    .build()
}

#[test]
fn largo_l1_stats_and_view_within_max_ability_slots() {
    let (s, [largo, _]) = TestServer::arena_duel_held(HeroId::LARGO, HeroId::PUDGE, 300);
    let v = s.view(largo);
    assert_eq!(
        (v.move_speed, v.attack_range),
        (Fixed::from_int(290), Fixed::from_int(150))
    );
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence
        ),
        (
            Fixed::from_int(24),
            Fixed::from_int(14),
            Fixed::from_int(21)
        )
    );
    assert_eq!(
        v.ability_bar(),
        [
            Ab::CATCHY_LICK,
            Ab::FROGSTOMP,
            Ab::CROAK_OF_GENIUS,
            Ab::AMPHIBIAN_RHAPSODY
        ]
    );
}

#[test]
fn encore_innate_amplifies_friendly_buff_duration_and_shard_repeats_buff() {
    let (mut s, [largo, ally, _]) = TestServer::arena([
        rad(HeroId::LARGO, 10, &[(Ab::CROAK_OF_GENIUS, 1)]).shard(),
        Seat::rad(HeroId::PUDGE).east(150),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .build();

    // Base Croak of Genius L1 is 15s; at L10 Encore adds +25% (15% + 1%/lvl) -> 18.75s.
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, ally)
        .until_effect(ally, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    let dur = s
        .view(ally)
        .effect_duration(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .unwrap();
    // Encore extends the 450-frame buff by 25%, truncating the fractional frame.
    assert_eq!(dotaoss_scenarios::frames(dur), 15 * 30 * 125 / 100);
    s.expect_effect(largo, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
}

#[test]
fn catchy_lick_pulls_dispels_damages_regen_and_charges_talent() {
    let (mut s, [largo, foe]) = largo_p(20, &[(Ab::CATCHY_LICK, 4)], 450);
    s.hero(largo).talent(TalentSlot(5));
    s.hero(foe)
        .item(ItemId::PHASE_BOOTS)
        .use_item(ItemId::PHASE_BOOTS)
        .until_completed();

    let dist_before = s.view(foe).pos.x - s.view(largo).pos.x;
    assert_eq!(
        s.hero(largo)
            .cast_on(Ab::CATCHY_LICK, foe)
            .until_hit_on(foe)
            .amounts_on(foe),
        [249]
    );
    s.wait_forced_move_end(foe);
    assert!(s.view(foe).pos.x - s.view(largo).pos.x < dist_before - Fixed::from_int(200));
    s.expect_effect(largo, Ef::LARGO_CATCHY_LICK_BUFF);

    // Second charge from L20R casts immediately and deals identical damage.
    assert_eq!(
        s.hero(largo)
            .cast_on(Ab::CATCHY_LICK, foe)
            .until_hit_on(foe)
            .amounts_on(foe),
        [249]
    );
}

#[test]
fn frogstomp_pulses_damage_ministun_slow_bkb_and_l25_talent() {
    let (mut s, [largo, foe]) = largo_p(25, &[(Ab::FROGSTOMP, 4)], 300);
    s.hero(largo).talent(TalentSlot(1)).talent(TalentSlot(6));
    s.hero(foe).item("item_black_king_bar");

    let foe_pos = s.view(foe).pos;
    assert_eq!(
        s.hero(largo)
            .cast_on(Ab::FROGSTOMP, foe_pos)
            .until_hit_on(foe)
            .amounts_on(foe),
        [64]
    );
    s.expect_effect(foe, Ef::LARGO_FROGSTOMP_SLOW);

    // 7.42 BKB: wait for 0.1s ministun to end, then activate BKB; pulses still deal mitigated damage without stun.
    s.wait_status_end(foe, Sf::STUNNED);
    s.activate_bkb(foe);
    let bkb_mark = s.checkpoint();
    s.wait_until(2.s(), "2 BKB frogstomp pulses", |s| {
        ab_amounts(s, largo, bkb_mark, foe, Ab::FROGSTOMP).len() >= 2
    });
    assert_eq!(
        &ab_amounts(&s, largo, bkb_mark, foe, Ab::FROGSTOMP)[..2],
        &[26, 26]
    );
    s.expect_no_status(foe, Sf::STUNNED);
}

#[test]
fn croak_of_genius_reduces_mana_cost_and_reverberates_spell_damage() {
    let (mut s, [largo, foe]) = largo_p(
        15,
        &[
            (Ab::CATCHY_LICK, 4),
            (Ab::FROGSTOMP, 4),
            (Ab::CROAK_OF_GENIUS, 4),
        ],
        300,
    );
    s.hero(foe).item(ItemId::LOTUS_ORB);

    let base_cost = s.view(largo).ability_mana_cost(Ab::CATCHY_LICK);
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, largo)
        .until_effect(largo, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    assert!(s.view(largo).ability_mana_cost(Ab::CATCHY_LICK) < base_cost);

    // Catchy Lick triggers Croak reverberation DoT (40% of 340 over 5 beats -> 20 post-MR).
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe)
        .until_effect(foe, Ef::LARGO_CROAK_OF_GENIUS_DEBUFF);
    let mark = s.checkpoint();
    wait_ab_hit(&mut s, largo, mark, foe, Ab::CROAK_OF_GENIUS, 2.s());
    assert_eq!(ab_amounts(&s, largo, mark, foe, Ab::CROAK_OF_GENIUS)[0], 20);

    // Second spell hit stacks a separate independent Croak debuff instance.
    let foe_pos = s.view(foe).pos;
    s.hero(largo)
        .cast_on(Ab::FROGSTOMP, foe_pos)
        .until_damage_on(foe);
    let durs = s
        .view(foe)
        .effect_remainings(Ef::LARGO_CROAK_OF_GENIUS_DEBUFF);
    assert!(durs.len() >= 2 && durs[0] < durs[1]);

    // Basic dispel (Lotus Orb self-cast after Frogstomp 0.1s ministun ends) removes Croak reverb debuffs.
    s.wait_status_end(foe, Sf::STUNNED);
    s.activate_lotus(foe);
    s.expect_no_effect(foe, Ef::LARGO_CROAK_OF_GENIUS_DEBUFF);
    s.measure(largo, |s| s.advance(1.2.s()))
        .damaged(foe)
        .by_ability(Ab::CROAK_OF_GENIUS)
        .assert_none();
}

#[test]
fn self_cast_croak_of_genius_keeps_its_duration_when_largo_spends_mana() {
    let (mut s, [largo, foe]) = largo_p(15, &[(Ab::CATCHY_LICK, 4), (Ab::CROAK_OF_GENIUS, 4)], 350);

    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, largo)
        .until_effect(largo, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    let t0 = s.game_time();
    let rem0 = s
        .view(largo)
        .effect_remaining(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .unwrap();
    let mana0 = s.view(largo).mana;

    s.hero(largo).cast_on(Ab::CATCHY_LICK, foe).until_hit();
    assert!(s.view(largo).mana < mana0);
    let rem1 = s
        .view(largo)
        .effect_remaining(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .unwrap();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        rem1,
        rem0 - (s.game_time() - t0),
        "self-cast Croak keeps duration"
    );
}

#[test]
fn amphibian_rhapsody_stance_songs_groovin_scepter_and_reset() {
    let (mut s, [largo, ally, foe]) = TestServer::arena([
        rad(HeroId::LARGO, 20, &[(Ab::AMPHIBIAN_RHAPSODY, 3)])
            .scepter()
            .talent(TalentSlot(4)),
        Seat::rad(HeroId::PUDGE).east(120),
        Seat::dire(HeroId::PUDGE).east(250).no_auto_attack(),
    ])
    .build();

    let base_armor = s.view(largo).armor;
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY).until_cast();
    // Dota 7.42a build 6997: entering the stance leaves Disarm clear before the first song.
    s.expect_no_status(largo, Sf::DISARMED);
    assert_eq!(
        s.view(largo).ability_bar(),
        [
            Ab::LARGO_SONG_FIGHT_SONG,
            Ab::LARGO_SONG_DOUBLE_TIME,
            Ab::LARGO_SONG_GOOD_VIBRATIONS,
            Ab::AMPHIBIAN_RHAPSODY,
        ]
    );
    let base_song_mana = s.view(largo).ability_mana_cost(Ab::LARGO_SONG_FIGHT_SONG);

    // Strum Bullbelly Blitz (Fight Song) on beat -> 37 Magical to foe, 1 Groovin' stack, ally buff.
    let res = s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).capture_cast();
    assert_eq!(
        res.damaged(foe)
            .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
            .amounts(),
        [37]
    );
    assert!(s.view(largo).armor > base_armor);
    assert!(s.view(largo).ability_mana_cost(Ab::LARGO_SONG_FIGHT_SONG) < base_song_mana);
    s.expect_effect(ally, Ef::LARGO_FIGHT_SONG_BUFF);

    // Shared song cooldown + Scepter allows double-strumming a second distinct song on same beat.
    assert_eq!(
        s.view(largo).ability_level(Ab::LARGO_SONG_DOUBLE_TIME),
        Some(3)
    );
    assert!(
        s.view(largo)
            .ability_cooldown_remaining(Ab::LARGO_SONG_FIGHT_SONG)
            > Duration::ZERO
    );
    s.wait_ready(largo, Ab::LARGO_SONG_DOUBLE_TIME);
    let armor_1 = s.view(largo).armor;
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    assert!(s.view(largo).armor > armor_1);
    s.expect_effect(ally, Ef::LARGO_DOUBLE_TIME_BUFF);
    s.expect_effect(ally, Ef::LARGO_GROOVIN_ALLY_ARMOR);

    // Attack from buffed ally triggers bonus Magical damage from Fight Song.
    let song_bonus = s
        .measure(largo, |s| {
            s.hero(ally).attack(foe).until_hit().stop();
        })
        .damaged(foe)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .kind(DamageKind::Magical)
        .total();
    assert!(song_bonus > 0);

    // Next beat: strum Island Elixir to heal wounded ally.
    s.hero(ally).set_pools(50, 100);
    let ally_hp = s.view(ally).hp;
    s.wait_ready(largo, Ab::LARGO_SONG_GOOD_VIBRATIONS);
    s.hero(largo)
        .cast(Ab::LARGO_SONG_GOOD_VIBRATIONS)
        .until_cast();
    assert!(s.view(ally).hp > ally_hp);

    // ResetHero exits stance cleanly.
    s.hero(largo).reset_hero();
    s.expect_no_status(largo, Sf::DISARMED);
    assert_eq!(s.view(largo).ability_bar()[0], Ab::CATCHY_LICK);
}

#[test]
fn groovin_caps_at_four_five_and_six_by_ultimate_rank() {
    for (rank, hero_lvl, expected_cap) in [(1, 6, 4u32), (2, 12, 5), (3, 18, 6)] {
        let (mut s, [largo, _]) = TestServer::arena([
            rad(HeroId::LARGO, hero_lvl, &[(Ab::AMPHIBIAN_RHAPSODY, rank)]).held(),
            Seat::dire(HeroId::PUDGE).east(500).held(),
        ])
        .build();
        s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY).until_cast();
        let beat_origin = s.game_time();
        for beat in 0..8u32 {
            let target_t = beat_origin + f64::from(beat).s();
            if target_t > s.game_time() {
                s.advance(target_t - s.game_time());
            }
            s.hero(largo)
                .set_pools(100, 100)
                .cast(Ab::LARGO_SONG_FIGHT_SONG)
                .until_cast();
        }
        assert_eq!(
            s.view(largo).effect_stacks(Ef::LARGO_GROOVIN),
            Some(expected_cap),
            "rank {rank} Groovin' must cap at {expected_cap}"
        );
    }
}

#[test]
fn catchy_lick_allied_regen_requires_a_dispel_and_enemy_regen_requires_a_kill() {
    // Hold only (no Disarm debuff on ally, since Catchy Lick would dispel Disarm and grant regen).
    let (mut s, [largo, ally, foe]) = TestServer::arena([
        rad(HeroId::LARGO, 20, &[(Ab::CATCHY_LICK, 4)]).held(),
        Seat::rad(HeroId::PUDGE).east(200).held(),
        Seat::dire(HeroId::PUDGE).east(350).held(),
    ])
    .build();

    // Ally with no debuff: pulled, NO regen buff.
    s.hero(largo).cast_on(Ab::CATCHY_LICK, ally).until_cast();
    s.wait_forced_move_end(ally);
    s.expect_no_effect(largo, Ef::LARGO_CATCHY_LICK_BUFF);
    assert!(s.view(ally).pos.x < ARENA_WEST.x + Fixed::from_int(160));

    // Enemy with no buff that survives: NO regen buff.
    s.hero(largo).refresh();
    s.hero(foe).set_pools(50, 100);
    s.hero(largo).cast_on(Ab::CATCHY_LICK, foe).until_hit();
    assert!(s.is_alive(foe));
    s.expect_no_effect(largo, Ef::LARGO_CATCHY_LICK_BUFF);

    // Killing enemy grants Catchy Lick regen buff.
    s.hero(largo).refresh();
    s.hero(foe).set_pools(5, 100);
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe)
        .until_death_of(foe);
    s.expect_effect(largo, Ef::LARGO_CATCHY_LICK_BUFF);
}

#[test]
fn encore_shard_repeats_a_drafted_friendly_buff_to_the_nearest_ally() {
    let kits = vec![
        largo_frost_kit(),
        pudge_kit(1),
        DraftedKit::new(
            SlotId(2),
            vec![
                Ab::STORM_BOLT,
                Ab::GREAT_CLEAVE,
                Ab::WARCRY,
                Ab::GODS_STRENGTH,
            ],
        ),
        DraftedKit::new(
            SlotId(3),
            vec![
                Ab::DRAGON_SLAVE,
                Ab::LIGHT_STRIKE_ARRAY,
                Ab::FIERY_SOUL,
                Ab::LAGUNA_BLADE,
            ],
        ),
    ];
    let (mut s, [largo, far, near, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            rad(HeroId::LARGO, 6, &[(Ab::FROST_SHIELD, 1)])
                .at(ARENA_WEST)
                .shard(),
            Seat::rad(HeroId::PUDGE).east(300),
            Seat::rad(HeroId::SVEN).east(120),
            Seat::dire(HeroId::PUDGE).east(600),
        ])
        .build();

    s.hero(largo)
        .cast_on(Ab::FROST_SHIELD, largo)
        .until_effect(largo, Ef::LICH_FROST_SHIELD);
    s.expect_effect(near, Ef::LICH_FROST_SHIELD);
    s.expect_no_effect(far, Ef::LICH_FROST_SHIELD);
}

#[test]
fn catchy_lick_pulls_a_rune_over_three_tenths_of_a_second() {
    let (mut s, [largo, _]) = TestServer::arena([
        rad(HeroId::LARGO, 10, &[(Ab::CATCHY_LICK, 1)]).held(),
        Seat::dire(HeroId::PUDGE).east(-2000).held(),
    ])
    .with_spectator()
    .build();
    s.spawn_rune(RuneKind::Haste, ARENA_WEST);
    let rune_pos = s.full_view().rune_of_kind(RuneKind::Haste).unwrap().pos;
    s.hero(largo).hold().at(rune_pos - Vec2::from_ints(300, 0));
    let rune = *s.view_of(largo).rune_of_kind(RuneKind::Haste).unwrap();

    let cast_start = s.game_time();
    s.hero(largo).cast_on(Ab::CATCHY_LICK, rune.id).until_cast();
    let after_cast = s.game_time();
    s.wait_until(1.s(), "rune pulled to Largo", |s| {
        s.view_of(largo)
            .rune_of_kind(RuneKind::Haste)
            .is_none_or(|r| r.pos.within(s.view(largo).pos, Fixed::from_int(30)))
    });
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.game_time() - after_cast,
        300.ms(),
        "rune pull lasts ~0.3s"
    );
    assert!(s.game_time() > cast_start);
}

#[test]
fn blocked_catchy_lick_spends_one_charge_and_echo_spends_none() {
    let (mut s, [largo, foe]) = largo_p(20, &[(Ab::CATCHY_LICK, 4)], 400);
    s.hero(largo).talent(TalentSlot(5));
    s.hero(foe)
        .items(&[ItemId::LINKENS_SPHERE, ItemId::LOTUS_ORB]);

    s.activate_lotus(foe);
    let (foe_hp, largo_hp) = (s.view(foe).hp, s.view(largo).hp);
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe)
        .until_hit_on(largo);
    assert_eq!(s.view(largo).ability_charges(Ab::CATCHY_LICK), 1);
    assert_eq!(s.view(foe).hp, foe_hp);
    assert!(s.view(largo).hp < largo_hp);
}

#[test]
fn shard_encore_ignores_allied_creeps() {
    let (mut s, [largo, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![largo_frost_kit(), pudge_kit(1)])
        .seats([
            rad(HeroId::LARGO, 6, &[(Ab::FROST_SHIELD, 1)])
                .at(ARENA_WEST)
                .shard(),
            Seat::dire(HeroId::PUDGE).east(600),
        ])
        .build();
    let creep = s.spawn_demo_melee_creep(largo, Team::Radiant, arena_east(120));

    s.hero(largo)
        .cast_on(Ab::FROST_SHIELD, creep)
        .until_effect(creep, Ef::LICH_FROST_SHIELD);
    s.expect_no_effect(largo, Ef::LICH_FROST_SHIELD);
}

#[test]
fn shard_encore_duplicates_lotus_orb_on_largo_and_nearest_ally() {
    let (mut s, [largo, near, far, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO).shard().item(ItemId::LOTUS_ORB),
        Seat::rad(HeroId::PUDGE).east(140),
        Seat::rad(HeroId::SVEN).east(320),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .build();

    // 1. Cast Lotus Orb on allied hero -> both ally and Largo gain Echo Shell with single mana cost.
    let mana_before = s.view(largo).mana;
    s.hero(largo)
        .use_item_on(ItemId::LOTUS_ORB, near)
        .until_effect(near, Ef::LOTUS_ORB_ACTIVE);
    s.expect_effect(largo, Ef::LOTUS_ORB_ACTIVE);
    assert!(mana_before - s.view(largo).mana <= 175);

    // 2. Self-cast Lotus Orb -> both Largo and nearest ally gain Echo Shell (not far ally).
    s.wait_effect_end(largo, Ef::LOTUS_ORB_ACTIVE);
    s.hero(largo)
        .refresh()
        .use_item_on(ItemId::LOTUS_ORB, largo)
        .until_effect(largo, Ef::LOTUS_ORB_ACTIVE);
    s.expect_effect(near, Ef::LOTUS_ORB_ACTIVE);
    s.expect_no_effect(far, Ef::LOTUS_ORB_ACTIVE);
}

#[test]
fn shard_encore_duplicates_linkens_sphere_spellblock_independently() {
    let (mut s, [largo, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .shard()
            .item(ItemId::LINKENS_SPHERE),
        Seat::rad(HeroId::PUDGE).east(140),
        Seat::dire(HeroId::LION)
            .offset(350, -80)
            .level(10)
            .learn(Ab::HEX, 4),
        Seat::dire(HeroId::LION)
            .offset(350, 80)
            .level(10)
            .learn(Ab::HEX, 4),
    ])
    .passive()
    .build();

    s.hero(largo)
        .use_item_on(ItemId::LINKENS_SPHERE, ally)
        .until_completed();
    assert!(!s.view(largo).item_ready(ItemId::LINKENS_SPHERE));

    // Both foe1->ally and foe2->largo Hex casts are independently absorbed.
    s.hero(foe1).cast_on(Ab::HEX, ally).until_cast();
    s.hero(foe2).cast_on(Ab::HEX, largo).until_cast();
    s.expect_no_status(ally, Sf::HEXED);
    s.expect_no_status(largo, Sf::HEXED);
}

#[test]
fn enemy_largo_ability_bar_during_amphibian_rhapsody_matches_live_and_team_replay() {
    let (mut s, [axe, largo]) = rhapsody_replay_duel();
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY).until_cast();
    s.advance(0.3.s());
    assert!(
        s.view_of(largo)
            .hero_ability_bar(HeroId::LARGO)
            .unwrap()
            .contains(&Ab::LARGO_SONG_FIGHT_SONG)
    );
    assert!(s.view_of(axe).hero_ability_bar(HeroId::LARGO).is_some());
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.hero_ability_bar(HeroId::LARGO));
}

#[test]
fn largo_in_amphibian_rhapsody_reads_the_same_live_and_in_both_team_replays_on_every_tick() {
    let (mut s, [_, largo]) = rhapsody_replay_duel();
    let mark = s.checkpoint();
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY);
    s.advance(1.6.s());
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn catchy_lick_on_a_rune_refunds_its_mana() {
    let spot = DOTA_RUNE_SPOTS[0].at;
    let (mut s, [largo, _]) = TestServer::arena([
        rad(HeroId::LARGO, 4, &[(Ab::CATCHY_LICK, 1)]).at(spot + Vec2::from_ints(350, 0)),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = s.view_of(largo).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(largo).refresh();
    let before = s.view(largo).mana;
    assert_eq!(before, s.view(largo).max_mana);
    let cast_t = s
        .hero(largo)
        .cast_on(Ab::CATCHY_LICK, rune)
        .capture_cast()
        .events()
        .casts()
        .ability(Ab::CATCHY_LICK)
        .first_time()
        .unwrap();
    s.advance(0.5.s());
    assert_eq!(
        s.view(largo).ability_cooldown_remaining(Ab::CATCHY_LICK),
        15.s() - (s.game_time() - cast_t)
    );
    assert_eq!(s.view(largo).mana, before);
}

#[test]
fn largo_croak_of_genius_reverberates_spell_damage_without_double_magic_resistance() {
    let (mut s, [largo, axe]) = TestServer::arena([
        rad(
            HeroId::LARGO,
            15,
            &[(Ab::CATCHY_LICK, 4), (Ab::CROAK_OF_GENIUS, 4)],
        ),
        Seat::dire(HeroId::AXE)
            .east(300)
            .items([ItemId::CLOAK, ItemId::CLOAK])
            .passive(),
    ])
    .build();
    s.hero(axe).root_self(20.s());
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, largo)
        .until_effect(largo, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    let mark = s.checkpoint();
    s.hero(largo).cast_on(Ab::CATCHY_LICK, axe).until_cast();
    s.advance(6.2.s());
    let initial = s.ability_damage_since(largo, mark, Ab::CATCHY_LICK, axe);
    let reverb = s.ability_damage_since(largo, mark, Ab::CROAK_OF_GENIUS, axe);
    // Five equal pulses share 40% of the original mitigated hit. The wire ceils each.
    assert!(initial > 0);
    let pulse = (initial * 40 + 499) / 500;
    assert_eq!(reverb, 5 * pulse);
    assert_eq!(
        s.events_for(largo)
            .since(mark)
            .damaged(axe)
            .by_ability(Ab::CROAK_OF_GENIUS)
            .amounts(),
        [pulse; 5]
    );
}

#[test]
fn largo_shard_encore_repeats_essence_distiller_heal_to_largo() {
    let (mut s, [largo, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .shard()
            .item(ItemId::ESSENCE_DISTILLER),
        Seat::rad(HeroId::SVEN).east(200).passive(),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .build();
    s.hero(sven).root_self(15.s());
    s.hero(largo).destroy(axe);
    s.wait_until(1.s(), "Essence Distiller gains charge", |s| {
        s.view(largo).item_charges(ItemId::ESSENCE_DISTILLER) >= 1
    });
    s.hero(largo)
        .use_item_on(ItemId::ESSENCE_DISTILLER, sven)
        .until_effect(sven, Ef::ESSENCE_DISTILLER_HEAL);
    s.expect_effect(largo, Ef::ESSENCE_DISTILLER_HEAL);
}

#[test]
fn largo_groovin_armor_aura_persists_while_groovin_stacks_linger() {
    let (mut s, [largo, sven, _]) = TestServer::arena([
        rad(HeroId::LARGO, 20, &[(Ab::AMPHIBIAN_RHAPSODY, 3)]).talent(TalentSlot(4)),
        Seat::rad(HeroId::SVEN).east(200).passive(),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .build();
    s.hero(sven).root_self(20.s());
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_cast()
        .cast(Ab::LARGO_SONG_FIGHT_SONG)
        .until_cast();
    s.wait_ready(largo, Ab::LARGO_SONG_FIGHT_SONG);
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.wait_effect(sven, Ef::LARGO_GROOVIN_ALLY_ARMOR);
    s.expect_effect(largo, Ef::LARGO_GROOVIN);

    // Toggle Rhapsody OFF -> Groovin' stacks linger 5s and ally keeps armor aura.
    s.wait_ready(largo, Ab::AMPHIBIAN_RHAPSODY);
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY).until_cast();
    s.advance(1.s());
    s.expect_effect(largo, Ef::LARGO_GROOVIN);
    s.expect_effect(sven, Ef::LARGO_GROOVIN_ALLY_ARMOR);
}

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// [Track 1 / Undocumented Hunter #16] Largo Catchy Lick over-pulls target onto caster tile.
///
/// - Dota `7.42a`: Catchy Lick Lv4 stops victim ~75-93u in front of Largo (not on top of Largo).
/// - `DotaOSS`: pulls victim all the way onto Largo at `ARENA_WEST` (`(8000, 5000)`, 93u from `arena_east(93)`).
/// - Root cause: `crates/dotaoss_server/src/game/systems/largo.rs:507-533`.
#[test]
fn largo_catchy_lick_overpulls_onto_caster() {
    use dotaoss_proto::Fixed;
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [largo, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_largo"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("largo_catchy_lick"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.hero(largo).cast_on(ab("largo_catchy_lick"), axe);
    s.advance(0.9.s());

    // Rank four pulls up to 325 of 350. Clearance may move the landing by
    // a grid cell (64), but it must stay in front of Largo outside his hull.
    let landing = s.observe(axe).pos;
    landing.assert_outside(ARENA_WEST, Fixed::from_int(24));
    landing.assert_within(
        arena_east(25),
        dotaoss_testkit::Interval::data(
            "adjacent clear GridNav cell",
            Fixed::ZERO..=Fixed::from_int(64),
        ),
    );
}

/// Largo stays free of disarm on entering Amphibian Rhapsody, before playing a song.
#[test]
fn dotaoss_bug_entering_amphibian_rhapsody_does_not_immediately_disarm_largo() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [largo]) = TestServer::arena([Seat::rad(HeroId::LARGO)
        .level(6)
        .learn(Ab::AMPHIBIAN_RHAPSODY, 1)
        .passive()])
    .build();
    let _ = s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY);
    s.advance(300.ms());
    s.observe(largo).disarmed.assert_false();
}
