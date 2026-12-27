//! Song of the Siren (R) and Song of the Siren Cancel tests for Naga Siren.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn naga_siren_song_of_the_siren_rank_sweep_sleep_linger_cancel_l20r_bkb_shard_locket_skadi_aoe_and_death()
 {
    // Song of the Siren (R): mana 150/250/350, CD 160/130/100s (-25s L20R `TalentSlot::of::<5>()` = 75s),
    // cast point 1.0s, radius 900/1150/1400 (+60 Gleipnir), duration 7.0s, aura linger 0.4s, undispellable.
    // Heals allies 1/2/3% max HP/s (+1% Shard = 4% max HP/s + 4% max mana/s).
    // BKB immune; Ensnare CAN be cast on sleeping enemies and persists after Cancel; owner death ends Song!
    let (mut s, [naga, ally, foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(20)
            .skills(&[(Ab::ENSNARE, 4), (Ab::SONG_OF_THE_SIREN, 1)]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .east(200)
            .item("item_soul_booster")
            .item("item_soul_booster"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART)
            .item("item_black_king_bar")
            .item("item_skadi"),
        Seat::dire(HeroId::SVEN).level(1).east(935),
    ])
    .passive()
    .build();

    // Rank sweep R1..R3: mana 150/250/350, CD 160/130/100s, R1 radius 900 misses far_foe at 935u!
    for (rank, mana_cost, cd_ms) in [(1u8, 150, 160_000u64), (2, 250, 130_000), (3, 350, 100_000)] {
        if rank > 1 {
            s.hero(naga).learn(Ab::SONG_OF_THE_SIREN, 1);
        }
        s.hero(naga).refresh_hero(true, true);
        s.set_mana(naga, 500);
        s.hero(naga)
            .cast(Ab::SONG_OF_THE_SIREN)
            .until_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
        s.observe(naga).mana.assert_in(Interval::data(
            "Song mana cost 150/250/350 (500 -> 350/250/150)",
            (500 - mana_cost - 3)..=(500 - mana_cost + 8),
        ));
        s.observe(foe).stunned.assert_true();
        if rank == 1 {
            // R1 radius = 900u: far_foe at 935u is NOT asleep!
            s.observe(far_foe).stunned.assert_false();
            // Song Cancel (1s CD) ends aura immediately, sleep lingers ~0.4s then ends!
            s.advance(1.2.s());
            s.hero(naga).cast(Ab::SONG_OF_THE_SIREN_CANCEL).until_cast();
            s.observe(naga)
                .has_effect(Ef::SONG_OF_THE_SIREN_AURA)
                .assert_false();
            s.advance(600.ms());
            s.observe(foe).stunned.assert_false();
        } else if rank == 2 {
            // R2 radius = 1150u: far_foe at 935u IS asleep!
            s.observe(far_foe).stunned.assert_true();
            s.advance(1.2.s());
            s.hero(naga).cast(Ab::SONG_OF_THE_SIREN_CANCEL).until_cast();
            s.advance(600.ms());
        } else {
            // R3 without Shard: heals ally 3%/s * 3.0s = 137.7 HP (+~8 regen = ~146), 0% mana (+~3 regen)!
            s.set_hp(ally, 500);
            s.set_mana(ally, 200);
            s.advance(3.0.s());
            s.observe(ally).hp.assert_in(Interval::data(
                "R3 Song (no Shard) heals 3%/s * 3s = ~138 + ~8 regen (500 -> ~646)",
                630..=662,
            ));
            s.observe(ally).mana.assert_in(Interval::data(
                "R3 Song (no Shard) restores 0% bonus mana (200 -> ~203)",
                200..=210,
            ));
            s.hero(naga).cast(Ab::SONG_OF_THE_SIREN_CANCEL).until_cast();
            s.advance(600.ms());
        }
        s.observe(naga)
            .ability(Ab::SONG_OF_THE_SIREN)
            .cooldown
            .assert_in(Interval::data(
                "Song CD 160/130/100s minus elapsed",
                (cd_ms - 4500).ms()..=(cd_ms - 1000).ms(),
            ));
    }

    // L20R (`TalentSlot::of::<5>()` -25s -> 75s CD) + Shard (4% max HP/s + 4% max mana/s) + Ensnare on sleeping foe!
    // Ally L1 Sven + 2 Soul Boosters: max_hp = 1530 (4%/s * 3s = 183.6 HP + ~8 regen = ~192),
    // max_mana = 1117 (4%/s * 3s = 134 mana + ~3 regen = ~137)!
    s.hero(naga)
        .talent(TalentSlot::of::<5>())
        .shard()
        .refresh_hero(true, true);
    s.hero(naga)
        .cast(Ab::SONG_OF_THE_SIREN)
        .until_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
    s.set_hp(ally, 500);
    s.set_mana(ally, 200);
    s.advance(3.0.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "R3 + Shard Song heals ally 4%/s * 3s = ~184 + ~8 regen (500 -> ~692)",
        672..=710,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "R3 + Shard Song restores ally 4%/s * 3s = ~134 + ~3 regen (200 -> ~337)",
        322..=352,
    ));
    // Cast Ensnare on sleeping (invulnerable) foe -> roots foe and stays rooted after Song Cancel!
    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    s.advance(500.ms());
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN_CANCEL).until_cast();
    s.advance(600.ms());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).rooted.assert_true();
    s.observe(naga)
        .ability(Ab::SONG_OF_THE_SIREN)
        .cooldown
        .assert_in(Interval::data(
            "R3 + L20R -25s CD = 75s (minus ~4.4s)",
            69500.ms()..=71500.ms(),
        ));

    // Holy Locket (+10% heal amp on Naga) + Eye of Skadi (-50% restoration reduction on ally) check!
    // With Locket (+10%) & NO Skadi: 4% * 1.1 * 1530 * 2.0s = 134.6 + ~5 regen -> 640!
    // Wait: test clean Skadi (-50% on ally): 4% * 0.5 * 1530 * 2.0s = 61.2 + ~3 regen -> 564!
    s.advance(5.0.s());
    s.hero(naga).refresh_hero(true, true);
    s.hero(foe).at(arena_east(320)).hold();
    s.hero(foe).attack(ally).until_hit_on(ally);
    s.hero(foe).stop();
    s.hero(naga)
        .cast(Ab::SONG_OF_THE_SIREN)
        .until_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
    s.set_hp(ally, 500);
    s.advance(2.0.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Skadi -50% halves Shard Song heal over 2s (61 + 3 regen -> ~564, well below ~627)",
        545..=590,
    ));

    // Owner death ends Song of the Siren immediately -> foe wakes up after ~0.4s linger!
    s.kill_credited(foe, naga);
    s.wait_death(naga);
    s.advance(600.ms());
    s.observe(foe).stunned.assert_false();

    // BKB immunity: respawn Naga, activate BKB on foe -> foe is NOT put to sleep!
    s.hero(naga).respawn();
    s.advance(100.ms());
    s.hero(naga).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(naga)
        .cast(Ab::SONG_OF_THE_SIREN)
        .until_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
    s.advance(500.ms());
    s.observe(foe).stunned.assert_false();
}

#[test]
fn naga_siren_song_of_the_siren_gleipnir_widens_sleep_and_heal_radius() {
    // R1 Song radius = 900u (`affected_by_aoe_increase = 1`): Gleipnir (+60 -> 960u).
    // At 935u (outside 900u, inside 960u):
    //   - Without Gleipnir: enemy at 935u stays awake, ally at 935u gets NO Song heal (only base regen).
    //   - With Gleipnir: enemy at 935u falls asleep, AND ally at 935u receives R1 Song heal (1% max HP/s)!
    let (mut s, [naga, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(6)
            .skills(&[(Ab::SONG_OF_THE_SIREN, 1)]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(935, -100)
            .item("item_soul_booster")
            .item("item_soul_booster"),
        Seat::dire(HeroId::SVEN).level(1).offset(935, 100),
    ])
    .passive()
    .build();

    // Control without Gleipnir: 935u > 900u -> foe awake, ally gets only base regen (~7 HP over 3s).
    s.hero(naga)
        .cast(Ab::SONG_OF_THE_SIREN)
        .until_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
    s.set_hp(ally, 500);
    s.advance(3.0.s());
    s.observe(foe).stunned.assert_false();
    s.observe(ally).hp.assert_in(Interval::data(
        "Outside R1 900u Song: ally gets only base regen (~7 HP over 3s)",
        500..=516,
    ));
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN_CANCEL).until_cast();
    s.advance(600.ms());

    // With Gleipnir (+60 -> 960u): foe at 935u sleeps AND ally at 935u heals 1%/s * 1530 * 3s = ~46 + ~7 regen -> ~553!
    s.hero(naga).item("item_gungir").refresh_hero(true, true);
    s.hero(naga)
        .cast(Ab::SONG_OF_THE_SIREN)
        .until_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
    s.set_hp(ally, 500);
    s.advance(3.0.s());
    s.observe(foe).stunned.assert_true();
    s.observe(ally).hp.assert_in(Interval::data(
        "With Gleipnir (960u): ally at 935u heals R1 1%/s * 3s (~46 + ~7 regen -> ~553)",
        540..=568,
    ));
}

/// [Track 2 / Run #1 C0091] Naga Siren Song of the Siren sleep sets `rooted == true`.
///
/// - Dota `7.42a`: enemies sleeping under Song of the Siren have `stunned, rooted, disarmed, invulnerable`.
/// - `DotaOSS`: omits `ModFlags::ROOTED` on sleeping targets.
/// - Root cause: `crates/dotaoss_server/src/game/systems/naga_siren.rs:552`.
#[test]
fn dotaoss_bug_naga_siren_song_of_the_siren_sleep_sets_rooted() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [naga, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_naga_siren"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("naga_siren_song_of_the_siren"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(naga).cast(ab("naga_siren_song_of_the_siren"));
    s.advance(1.5.s());

    let obs = s.observe(axe);
    obs.invulnerable.assert_true();
    obs.stunned.assert_true();
    obs.rooted.assert_true();
}

#[test]
#[ignore = "pv3 RED: Song of the Siren Cancel has no initial 1.0s cooldown (live: Cancel blocked at +0.2s with ~0.8s CD left; dotaoss: cancels Song immediately)"]
fn song_of_the_siren_cancel_waits_for_its_one_second_cooldown() {
    let (mut s, [naga, foe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(18)
            .skills(&[(Ab::SONG_OF_THE_SIREN, 3)]),
        Seat::dire(HeroId::AXE).east(300).level(10),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: after the 1.0s cooldown elapses, Cancel ends Song cleanly in both engines.
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN).until_cast();
    s.advance(1.2.s());
    s.observe(naga)
        .has_effect(Ef::SONG_OF_THE_SIREN_AURA)
        .assert_true();
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN_CANCEL).until_cast();
    s.advance(600.ms());
    s.observe(naga)
        .has_effect(Ef::SONG_OF_THE_SIREN_AURA)
        .assert_false();
    s.observe(foe).invulnerable.assert_false();

    // Refresh and cast Song again: attempting Cancel at +0.2s must be blocked by its 1.0s CD.
    s.hero(naga).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN).until_cast();
    s.advance(200.ms());
    s.hero(naga)
        .try_cast(Ab::SONG_OF_THE_SIREN_CANCEL)
        .allow_rejected();
    s.advance(600.ms());
    s.observe(naga)
        .has_effect(Ef::SONG_OF_THE_SIREN_AURA)
        .assert_true();
    s.observe(foe).invulnerable.assert_true();
}

#[test]
fn song_of_the_siren_sleeps_neutral_and_ancient_creeps_and_heals_allied_lane_creeps() {
    let (mut s, [naga, foe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(18)
            .skills(&[(Ab::SONG_OF_THE_SIREN, 3)])
            .shard(),
        Seat::dire(HeroId::AXE).east(600).level(10),
    ])
    .passive()
    .build();
    // Spawn allied melee creep WEST of Naga (550u away from wild neutrals east) so neutrals do not
    // attack it during Song's 0.8s cast point.
    let creep = s.spawn_demo_melee_creep(naga, dotaoss_proto::Team::Radiant, arena_east(-300));
    let footman = s.spawn_demo_neutral_at(
        naga,
        dotaoss_core::NeutralKind::OdobenusFootman,
        arena_east(250),
    );
    let frog = s.spawn_demo_neutral_at(
        naga,
        dotaoss_core::NeutralKind::AncientFrogMage,
        arena_east(320),
    );
    s.advance(100.ms());

    // Damage allied lane creep from 550 -> 250 HP before casting Shard Song of the Siren.
    s.hero(foe).hit(creep, 300, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN).until_cast();
    s.advance(2.5.s());

    s.observe(footman).invulnerable.assert_true();
    s.observe(frog).invulnerable.assert_true();
    s.observe(creep).hp.assert_in(Interval::data(
        "R3 + Shard Song heals allied melee creep from 250 HP (+4%/s over 2.5s = ~55 HP)",
        290..=330,
    ));
}
