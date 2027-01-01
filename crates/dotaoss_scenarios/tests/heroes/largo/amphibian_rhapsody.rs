//! Amphibian Rhapsody (`largo_amphibian_rhapsody`) and 3 Rhythm Songs tests (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{manta_image_at, spirit_bear_at};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_offset};

use super::fx;

#[test]
fn amphibian_rhapsody_stance_songs_groovin_and_l20_ally_armor_linger() {
    // R3 Amphibian Rhapsody: entering stance does NOT disarm Largo;
    // Groovin' grants +4 armor/stack (max 6 at R3), L20L (Slot 4) shares 50% (+2/stack) to allies,
    // lingers 5s after exiting Rhapsody!
    // L20 Largo base armor = 2 + (14 + 19*1.3)/6 = 8.45; L1 Lion base armor = 3.0.
    // Beat 1 (t=0s): Hotfeet Hustle (Double Time) -> +24% MS (359.6), 1 stack (Largo 12.45, ally 5.0).
    // Beat 2 (t=1s): Island Elixir (Good Vibrations) -> +80 HP heal, 2 stacks (Largo 16.45, ally 7.0).
    // Beat 3 (t=2s): Bullbelly Blitz (Fight Song) -> burst + ally attack +30% bonus Magical damage,
    //                3 stacks (Largo 20.45, ally 9.0), then exit Rhapsody and verify 5s linger!
    let (mut s, [largo, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(20)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3)
            .talent(TalentSlot::of::<4>()) // 50% Groovin' armor shared to allies
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION).east(150).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.observe(largo).disarmed.assert_false();

    // Beat 1 (t=0.0s): strum Hotfeet Hustle (Double Time) -> +24% MS (359.6) & 1 stack (+4 / +2 armor)!
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .move_speed
        .assert_ratio(1798, 5, "R3 Double Time ally MS 290 * 1.24 = 359.6");
    s.observe(largo).armor.assert_in(Interval::data(
        "L20 Largo armor 8.45 + 4 (1 Groovin' stack) = 12.45",
        Fixed::from_raw(12 * 65536 + 26000)..=Fixed::from_raw(12 * 65536 + 33000),
    ));
    s.observe(ally).armor.assert_eq(fx(5));

    // Beat 2 (t=1.0s): strum Island Elixir (Good Vibrations) -> heals wounded ally by 80 HP & 2 stacks!
    s.advance(900.ms());
    s.set_hp(ally, 300);
    let hp0 = s.observe(ally).hp;
    s.hero(largo)
        .cast(Ab::LARGO_SONG_GOOD_VIBRATIONS)
        .until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - hp0).assert_in(Interval::data("R3 Island Elixir heals 80 HP", 79..=84));
    s.observe(largo).armor.assert_in(Interval::data(
        "L20 Largo armor 8.45 + 8 (2 Groovin' stacks) = 16.45",
        Fixed::from_raw(16 * 65536 + 26000)..=Fixed::from_raw(16 * 65536 + 33000),
    ));
    s.observe(ally).armor.assert_eq(fx(7));

    // Beat 3 (t=2.0s): strum Bullbelly Blitz (Fight Song) -> burst + 3 stacks (+12 / +6 armor)!
    s.advance(900.ms());
    let m_fs = s.checkpoint();
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_fs, foe)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_in(Interval::data(
            "R3 Fight Song burst (50 raw vs Lion MR; live 40, dotaoss 37: RED amphibian_rhapsody_fight_song_first_strum_self_amplifies_burst)",
            37..=40,
        ));
    s.observe(largo).armor.assert_in(Interval::data(
        "L20 Largo armor 8.45 + 12 (3 Groovin' stacks) = 20.45",
        Fixed::from_raw(20 * 65536 + 26000)..=Fixed::from_raw(20 * 65536 + 33000),
    ));
    s.observe(ally).armor.assert_eq(fx(9));

    // Ally attack during 1s Fight Song deals boosted total damage (~52-58 vs ~43 unbuffed)!
    let m_atk = s.checkpoint();
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.hero(ally).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_atk, foe)
        .total()
        .assert_in(Interval::data(
            "Ally attack during R3 Fight Song deals attack (~43) + 30% bonus Magical (~11) = ~54",
            48..=62,
        ));

    // Exit Rhapsody (well past 1.5s toggle CD): 3 Groovin' stacks linger for 5s on both Largo and ally!
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY);
    s.advance(1.s());
    s.observe(largo)
        .has_effect(Ef::LARGO_AMPHIBIAN_RHAPSODY)
        .assert_false();
    s.observe(largo).armor.assert_in(Interval::data(
        "L20 Largo armor lingers at 8.45 + 12 (3 stacks) = 20.45",
        Fixed::from_raw(20 * 65536 + 26000)..=Fixed::from_raw(20 * 65536 + 33000),
    ));
    s.observe(ally).armor.assert_eq(fx(9));
}

#[test]
fn amphibian_rhapsody_fight_song_first_strum_self_amplifies_burst() {
    // On live Dota 7029, Bullbelly Blitz (Fight Song) applies its +10% spell amp buff BEFORE dealing
    // its 50 raw burst damage: Beat 1 deals 50 * 1.10 * 0.72625 = 40 (not 36)!
    // Control: Beat 2 (850ms later, while Beat 1's 1.0s +10% spell amp buff is active) deals 40 in both engines.
    let (mut s, [largo, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::dire(HeroId::LION).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);

    // Beat 1: first Fight Song strum deals 40 on live 7029 (self-amped by its own +10% spell amp).
    let m1 = s.checkpoint();
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_in(Interval::data(
            "R3 Fight Song Beat 1 self-amped by +10% spell amp (50 * 1.10 * 0.72625 = 40)",
            39..=41,
        ));

    // Control: Beat 2 (850ms later, still inside Beat 1's 1.0s +10% buff) deals 40 in both engines!
    s.advance(800.ms());
    let m2 = s.checkpoint();
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_in(Interval::data(
            "Control: R3 Fight Song Beat 2 with active +10% spell amp deals 40",
            39..=41,
        ));
}

#[test]
fn amphibian_rhapsody_ignore_silence_and_manta_illusion() {
    // Amphibian Rhapsody has `IGNORE_SILENCE`: silenced Largo can still toggle Rhapsody ON!
    // Manta illusions do NOT copy Rhapsody stance, and Double Time (+24% MS) applies to Manta illusions
    // (Manta +6% MS + Double Time +24% MS -> 290 * 1.30 = 377).
    let (mut s, [largo, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3)
            .item("item_manta"),
        Seat::dire(HeroId::LION)
            .east(300)
            .item("item_orchid")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Silenced by Orchid -> can STILL toggle Amphibian Rhapsody ON!
    s.hero(foe).use_item_on("item_orchid", largo).until_cast();
    s.observe(largo).silenced.assert_true();
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.observe(largo)
        .has_effect(Ef::LARGO_AMPHIBIAN_RHAPSODY)
        .assert_true();

    // Wait for Orchid to end, spawn Manta illusion, verify Double Time MS buff applies to Manta illusion!
    s.advance(5.2.s());
    s.hero(largo).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(largo, 0);
    s.unit(illu).hold();
    s.observe(illu)
        .has_effect(Ef::LARGO_AMPHIBIAN_RHAPSODY)
        .assert_false();
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    s.advance(100.ms());
    s.observe(illu).move_speed.assert_in(Interval::data(
        "Manta illusion (+6%) receives R3 Double Time (+24%): 290 * 1.30 = 377",
        Fixed::from_raw(373 * 65536)..=Fixed::from_raw(381 * 65536),
    ));
}

#[test]
fn amphibian_rhapsody_disarms_largo_during_active_rhapsody() {
    let (mut s, [largo, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(400).held().no_auto_attack(),
    ])
    .build();

    // Control before entering stance: not disarmed.
    s.observe(largo).disarmed.assert_false();
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    s.advance(100.ms());
    s.observe(largo).disarmed.assert_true();

    // Control after exiting Rhapsody: disarm clears.
    s.advance(1.6.s());
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY);
    s.advance(200.ms());
    s.observe(largo)
        .has_effect(Ef::LARGO_AMPHIBIAN_RHAPSODY)
        .assert_false();
    s.observe(largo).disarmed.assert_false();
}

#[test]
fn amphibian_rhapsody_scepter_double_song_and_l25_song_amp() {
    // Scepter: double_song=1 allows 2 distinct songs chorded on the same beat + damage_per_stack!
    // L25R (Slot 7): +15 Fight Song burst (50 -> 65), +4 damage_per_stack (14 -> 18), +30% Island Elixir heal (80 -> 104)!
    let (mut s, [largo, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(25)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3)
            .scepter()
            .talent(TalentSlot::of::<7>()),
        Seat::rad(HeroId::LION).east(150),
        Seat::dire(HeroId::LION).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);

    // Beat 1: strum Fight Song AND Island Elixir together as a Scepter double-song chord!
    s.set_hp(ally, 300);
    let hp0 = s.observe(ally).hp;
    let m = s.checkpoint();
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG);
    s.hero(largo)
        .try_cast(Ab::LARGO_SONG_GOOD_VIBRATIONS)
        .allow_rejected();
    s.advance(200.ms());
    (s.observe(ally).hp - hp0).assert_in(Interval::data(
        "L25R +30% Island Elixir heals 104 HP",
        100..=110,
    ));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_in(Interval::data(
            "L25R + Scepter double-song Fight Song burst ((65 + 18) * 1.13 * 0.72625 = ~69)",
            65..=73,
        ));

    // Positive control on Beat 2 (1.0s later): single Island Elixir heals 104 HP in both engines!
    s.advance(800.ms());
    s.set_hp(ally, 300);
    let hp_ctrl = s.observe(ally).hp;
    s.hero(largo)
        .cast(Ab::LARGO_SONG_GOOD_VIBRATIONS)
        .until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - hp_ctrl).assert_in(Interval::data(
        "Control: single L25R Island Elixir on Beat 2 heals 104 HP in both engines",
        100..=110,
    ));
}

#[test]
fn amphibian_rhapsody_gleipnir_widens_song_radius_800_to_860() {
    // Check `unwired.txt` radius=800 (affected_by_aoe_increase=1): Gleipnir (+60 AoE -> 860u).
    // Foe at 845u misses bare 800 (+24 hull = 824), hits with Gleipnir 860 (+24 hull = 884)!
    // In-test control: foe_in at 500u is hit on BOTH Beat 1 (bare) and Beat 2 (with Gleipnir).
    let (mut s, [largo, foe_in, foe_edge]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(845).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    let m0 = s.checkpoint();
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m0, foe_in)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_in(Interval::data(
            "Control: bare 800u Fight Song hits foe at 500u (live 40, dotaoss 37: RED amphibian_rhapsody_fight_song_first_strum_self_amplifies_burst)",
            37..=40,
        ));
    s.observe_damage_since(m0, foe_edge)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_eq(0);

    // Equip Gleipnir (+60 AoE -> 860u), strum Beat 2 at +900ms (t=1.0s), verify foe_in AND foe_edge at 845u!
    s.hero(largo).item("item_gungir");
    s.advance(900.ms());
    let m1 = s.checkpoint();
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe_in)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_in(Interval::data(
            "Control: Beat 2 Fight Song fires and hits foe at 500u (50 raw * 1.10 self amp * 0.72625 = 40 in both)",
            39..=41,
        ));
    s.observe_damage_since(m1, foe_edge)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_in(Interval::data(
            "Gleipnir widens Rhapsody song radius 800 -> 860 to hit 845u (40 in both)",
            39..=41,
        ));
}

#[test]
fn amphibian_rhapsody_toggle_during_tp_scroll_channel() {
    // Amphibian Rhapsody has `TOGGLE | IMMEDIATE | IGNORE_CHANNEL | IGNORE_SILENCE`:
    // toggling Rhapsody mid-TP Scroll MUST keep TP Scroll channeling AND enter Rhapsody!
    let (mut s, [largo, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(6)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 1)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();
    let rad_fountain = s.fountain_pos(Team::Radiant);

    s.hero(largo)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_fountain);
    s.advance(1.s());
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.advance(100.ms());
    s.observe(largo)
        .has_effect(Ef::LARGO_AMPHIBIAN_RHAPSODY)
        .assert_true();
    // TP Scroll completes to Radiant fountain (~3.0s total channel)!
    s.advance(2.5.s());
    s.observe(largo).pos.assert_within(
        rad_fountain,
        Interval::data(
            "Toggling IGNORE_CHANNEL Amphibian Rhapsody keeps TP Scroll completing to fountain",
            fx(0)..=fx(900),
        ),
    );
}

#[test]
fn amphibian_rhapsody_song_mid_tp_scroll_channel() {
    // Control: strumming Fight Song BEFORE TP deals R1 burst damage (24 raw -> ~17..19).
    // Test: ordering Fight Song (`IMMEDIATE` WITHOUT `IGNORE_CHANNEL`) mid-TP Scroll channel keeps
    // TP Scroll completing on live Dota 7029 without firing Fight Song!
    let (mut s, [largo, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(6)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 1)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::LION).east(400).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let rad_fountain = s.fountain_pos(Team::Radiant);

    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    // Positive control: Fight Song deals R1 burst when NOT channeling TP Scroll.
    let m_ctrl = s.checkpoint();
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_in(Interval::data(
            "Control: R1 Fight Song burst (24 raw vs Lion MR)",
            16..=20,
        ));

    // Start TP Scroll, then order Fight Song mid-TP (on next beat ~900ms later) -> 0 dmg & TP completes!
    s.hero(largo)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_fountain);
    s.advance(900.ms());
    let m = s.checkpoint();
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG);
    s.advance(2.6.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_eq(0);
    s.observe(largo).pos.assert_within(
        rad_fountain,
        Interval::data(
            "Ordering non-IGNORE_CHANNEL Fight Song mid-TP keeps TP completing",
            fx(0)..=fx(900),
        ),
    );
}

#[test]
fn amphibian_rhapsody_can_be_switched_off_at_once() {
    let (mut s, [largo, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY);
    s.advance(200.ms());
    // Control: the stance is on.
    s.observe(largo)
        .ability(Ab::AMPHIBIAN_RHAPSODY)
        .on
        .assert_true();
    s.observe(largo)
        .ability(Ab::AMPHIBIAN_RHAPSODY)
        .cooldown
        .assert_eq(0.s());
}

/// Strumming a song off-beat (at +0.55s, outside the 0.4s grace window) does not trigger the
/// song, spend mana, heal, or add a Groovin' stack. Control: the on-beat Beat 1 strum works.
#[test]
fn largo_amphibian_rhapsody_rejects_an_off_beat_song_strum() {
    let (mut s, [largo, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();

    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    // Control: Beat 1 on-beat strum grants 1 Groovin' stack (+4 armor: 8.017 -> 12.017).
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(100.ms());
    s.observe(largo).armor.assert_in(Interval::data(
        "Control: Beat 1 adds 1 Groovin' stack (8.017 + 4 = 12.017)",
        Fixed::from_ratio(1195, 100)..=Fixed::from_ratio(1208, 100),
    ));

    // Strum Good Vibrations off-beat at +0.55s: must not heal, spend mana, or add a 2nd stack.
    s.advance(450.ms());
    s.set_hp(largo, 800);
    s.hero(largo).set_vitals(None, Some(500));
    s.hero(largo)
        .try_cast(Ab::LARGO_SONG_GOOD_VIBRATIONS)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(largo).armor.assert_in(Interval::data(
        "Off-beat strum adds no Groovin' stack (stays 12.017)",
        Fixed::from_ratio(1195, 100)..=Fixed::from_ratio(1208, 100),
    ));
    s.observe(largo).mana.assert_in(Interval::data(
        "Off-beat strum spends no mana (~500)",
        499..=502,
    ));
    s.observe(largo).hp.assert_in(Interval::data(
        "Off-beat Good Vibrations does not heal (~800..802)",
        799..=804,
    ));
}

/// R1 Double Time with L25R (+30% song effects -> 16% * 1.3 = 20.8% MS) gives allied Lion
/// 290 * 1.208 = 350.32 MS instead of truncating 20.8% to 20% (348.0 MS).
/// Control: without L25R, bare R1 Double Time (+16%) gives 290 * 1.16 = 336.4 MS in both engines.
#[test]
fn largo_double_time_l25r_keeps_fractional_move_speed_bonus() {
    let (mut s, [largo, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(25)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 1),
        Seat::rad(HeroId::LION).east(150),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();

    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    // Control: bare R1 (+16% -> 290 * 1.16 = 336.4).
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .move_speed
        .assert_ratio(1682, 5, "Control: R1 Double Time +16% = 336.4 MS");

    // Train L25R (+30% -> 20.8% MS) and strum on Beat 2 (+900ms): 290 * 1.208 = 350.32 MS!
    s.hero(largo).talent(TalentSlot::of::<7>());
    s.advance(900.ms());
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .move_speed
        .assert_ratio(8758, 25, "R1 + L25R Double Time +20.8% = 350.32 MS");
}

/// R3 Double Time grants 80% slow resistance for 0.3s, cutting Lich's -25% Frost Blast slow to -5%
/// (290 * 1.19 = 345.1 MS), then returning to +24% - 25% = 287.1 MS once the 0.3s window ends.
#[test]
fn largo_double_time_grants_slow_resistance_for_0_3s() {
    let (mut s, [largo, ally, lich]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::rad(HeroId::LION).east(150),
        Seat::dire(HeroId::LICH)
            .east(450)
            .level(10)
            .learn(Ab::FROST_BLAST, 4),
    ])
    .passive()
    .build();

    s.hero(lich).cast_on(Ab::FROST_BLAST, ally).until_cast();
    s.advance(0.1.s());
    s.observe(ally)
        .move_speed
        .assert_ratio(435, 2, "Frost Blast -25% slow: 217.5 MS");
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    s.advance(0.1.s());
    s.observe(ally).move_speed.assert_ratio(
        3451,
        10,
        "R3 Double Time +24% MS & 80% slow resist = 345.1 MS",
    );
    s.advance(0.4.s());
    s.observe(ally).move_speed.assert_ratio(
        2871,
        10,
        "After 0.3s slow resist ends: +24% - 25% = 287.1 MS",
    );
}

/// Fight Song's +30% bonus magical attack damage has no ability inflictor on live Dota 7029
/// (unlike the burst damage when the song is strummed).
#[test]
fn largo_fight_song_attack_bonus_damage_is_unattributed_to_ability() {
    let (mut s, [largo, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(120)
            .level(10)
            .item("item_relic")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(260)
            .level(10)
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    // Control: the Fight Song burst itself IS attributed to LARGO_SONG_FIGHT_SONG (~36..40).
    let m_burst = s.checkpoint();
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_burst, foe)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_in(Interval::data(
            "Control: Fight Song burst attributed",
            34..=42,
        ));

    // Ally attack during Fight Song: deals ~82..92 total (~48 phys + ~38 bonus magic),
    // with 0 attributed to LARGO_SONG_FIGHT_SONG on live Dota 7029.
    let m_atk = s.checkpoint();
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.hero(ally).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_atk, foe)
        .total()
        .assert_in(Interval::data(
            "Ally attack + Fight Song bonus magic deals ~80..95 total",
            76..=98,
        ));
    s.observe_damage_since(m_atk, foe)
        .by_ability(Ab::LARGO_SONG_FIGHT_SONG)
        .assert_eq(0);
}

/// Live Island Elixir heals an allied creep-hero like a hero, and no lane creep.
#[test]
#[ignore = "pv3 RED: Island Elixir passes an allied creep-hero by"]
fn island_elixir_heals_an_allied_spirit_bear() {
    let (mut s, [largo, druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::rad(HeroId::LONE_DRUID).offset(0, 200).level(10),
        Seat::dire(HeroId::LION).east(500),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_offset(100, 250));
    s.set_hp(bear, 500);
    s.set_hp(largo, 500);
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.hero(largo)
        .cast(Ab::LARGO_SONG_GOOD_VIBRATIONS)
        .until_cast();
    s.advance(66.ms());
    let healed = || Interval::data("80 and a moment of regeneration", 578..=586);
    // Control: Largo himself is healed.
    s.observe(largo).hp.assert_in(healed());
    s.observe(bear).hp.assert_in(healed());
}

/// Live Bullbelly Blitz gives its spell amplification and magic damage to an allied creep-hero.
#[test]
#[ignore = "pv3 RED: Bullbelly Blitz passes an allied creep-hero by"]
fn bullbelly_blitz_empowers_an_allied_spirit_bear() {
    let (mut s, [largo, druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::rad(HeroId::LONE_DRUID).offset(0, 200).level(10),
        Seat::dire(HeroId::LION).east(500),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_offset(100, 250));
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(66.ms());
    // Control: the druid beside it has the song.
    s.observe(druid)
        .has_effect(Ef::LARGO_FIGHT_SONG_BUFF)
        .assert_true();
    s.observe(bear)
        .has_effect(Ef::LARGO_FIGHT_SONG_BUFF)
        .assert_true();
}

/// Live the attacks of an illusion get nothing of Bullbelly Blitz, though it wears the song.
#[test]
#[ignore = "pv3 RED: Bullbelly Blitz adds the whole magic damage to an illusion's attack"]
fn bullbelly_blitz_adds_nothing_to_the_attack_of_an_illusion() {
    let (mut s, [largo, sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::rad(HeroId::SVEN)
            .offset(0, 200)
            .level(10)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION)
            .offset(130, 200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let image = manta_image_at(&mut s, sven, (0, 200), (260, 200));
    let blow = || Interval::data("a third of Sven's blow through 3 armor", 27..=32);
    // Control: a blow without the song.
    let plain = s.checkpoint();
    s.unit(image).attack(foe).until_hit_on(foe);
    s.unit(image).hold();
    s.advance(100.ms());
    s.observe_damage_since(plain, foe).total().assert_in(blow());

    s.advance(1.5.s());
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(66.ms());
    let sung = s.checkpoint();
    s.unit(image).attack(foe).until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(sung, foe).total().assert_in(blow());
}

/// The level 20 talent shares half of Groovin' armor. Live heroes and creep-heroes have it, and a
/// lane creep beside them does not.
#[test]
#[ignore = "pv3 RED: Groovin' armor is shared with lane creeps"]
fn groovin_armor_is_not_shared_with_lane_creeps() {
    let (mut s, [largo, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(20)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3)
            .talent(TalentSlot::of::<4>()),
        Seat::rad(HeroId::LION).offset(0, 200),
        Seat::dire(HeroId::AXE).east(1400),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(largo, Team::Radiant, arena_offset(0, -200));
    s.unit(creep).hold();
    s.observe(creep).armor.assert_eq(fx(2));
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    s.advance(600.ms());
    // Control: half of the 4 armor of one stack on Lion's 3.
    s.observe(ally).armor.assert_eq(fx(5));
    s.observe(creep).armor.assert_eq(fx(2));
}

/// The songs are parts of Amphibian Rhapsody, and live strumming one charges no Magic Stick.
#[test]
#[ignore = "pv3 RED: every song of Amphibian Rhapsody charges a Magic Stick"]
fn songs_of_amphibian_rhapsody_charge_no_magic_stick() {
    let (mut s, [largo, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::CROAK_OF_GENIUS, 1)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::dire(HeroId::AXE).east(500).item("item_magic_stick"),
    ])
    .passive()
    .build();
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, largo)
        .until_cast();
    s.advance(200.ms());
    // Control: an ability of his does.
    s.observe(foe).item("item_magic_stick").charges.assert_eq(1);
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    s.advance(200.ms());
    // Control: the song was played.
    s.observe(largo)
        .has_effect(Ef::LARGO_DOUBLE_TIME_BUFF)
        .assert_true();
    s.observe(foe).item("item_magic_stick").charges.assert_eq(1);
}

/// Live a basic dispel takes the Groovin' stacks off Largo with the song's own buff, while he goes
/// on playing.
#[test]
#[ignore = "pv3 RED: a basic dispel leaves Groovin' on Largo"]
fn groovin_is_taken_off_largo_by_a_basic_dispel() {
    let (mut s, [largo, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::dire(HeroId::AXE).east(1400),
    ])
    .passive()
    .build();
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.hero(largo).cast(Ab::LARGO_SONG_FIGHT_SONG).until_cast();
    s.advance(66.ms());
    // Control: a strum on the beat gave a stack.
    s.observe(largo).has_effect(Ef::LARGO_GROOVIN).assert_true();
    s.dispel(largo, false, true);
    s.advance(66.ms());
    // Controls: the dispel took the song's buff and left the ultimate itself.
    s.observe(largo)
        .has_effect(Ef::LARGO_FIGHT_SONG_BUFF)
        .assert_false();
    s.observe(largo)
        .has_effect(Ef::LARGO_AMPHIBIAN_RHAPSODY)
        .assert_true();
    s.observe(largo)
        .has_effect(Ef::LARGO_GROOVIN)
        .assert_false();
}

/// "Increases nearby friendly units' movement speed": live an allied courier is one of them.
#[test]
#[ignore = "pv3 RED: Hotfeet Hustle passes an allied courier by"]
fn hotfeet_hustle_hastens_an_allied_courier() {
    let (mut s, [largo, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(18)
            .learn(Ab::AMPHIBIAN_RHAPSODY, 3),
        Seat::dire(HeroId::AXE).east(1400),
    ])
    .passive()
    .build();
    let courier = s.bind_courier(largo);
    s.unit(courier).at(arena_offset(200, 0)).hold();
    s.hero(largo)
        .cast(Ab::AMPHIBIAN_RHAPSODY)
        .until_effect(largo, Ef::LARGO_AMPHIBIAN_RHAPSODY);
    s.hero(largo).cast(Ab::LARGO_SONG_DOUBLE_TIME).until_cast();
    s.advance(66.ms());
    // Control: the song was played.
    s.observe(largo)
        .has_effect(Ef::LARGO_DOUBLE_TIME_BUFF)
        .assert_true();
    s.observe(courier)
        .has_effect(Ef::LARGO_DOUBLE_TIME_BUFF)
        .assert_true();
}
