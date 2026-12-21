//! Elder Titan Echo Stomp tests: ranks, dual physical+magical damage, sleep/wake/initial stun,
//! channel cancel, AoE/Gleipnir, dispel/BKB/status resist/Kaya, talents (L10L/L15L), and
//! Shard teleport + CD/Octarine + root block (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, StatusFlags,
    TalentSlot, Target, Team,
};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{SPIRIT_KEY, et_passive_vs, fx};

#[test]
fn elder_titan_echo_stomp_all_ranks_mana_cd_damage_and_sleep_status() {
    // Echo Stomp: mana 100 all ranks, CD 14/13/12/11, channel 1.3s + cast point 0.4s = 1.7s.
    // Undeployed: fires BOTH Physical (65/110/155/200) and Magical (65/110/155/200) at ET.
    // Target: L1 Pudge (armor 13/6 -> phys mult 100/113 = 0.8850; MR 27.0% -> mag mult 0.73).
    // Combined expected damage: R1 105, R2 178, R3 250, R4 323.
    // Sleep duration: 2.0 / 2.8 / 3.6 / 4.4s; stunned + disarmed while asleep.
    let (mut s, [et, foe]) = et_passive_vs(HeroId::PUDGE, 200, 8, &[]);
    s.hero(foe).item(ItemId::HEART);

    let cases: [(u64, i32, u64); 4] = [
        (14, 105, 2000),
        (13, 178, 2800),
        (12, 250, 3600),
        (11, 323, 4400),
    ];

    for (cd_s, dmg, sleep_ms) in cases {
        s.hero(et)
            .learn(Ab::ECHO_STOMP, 1)
            .refresh_hero(true, true)
            .set_vitals(None, Some(300));
        s.hero(foe).dispel(true, false).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(et).cast(Ab::ECHO_STOMP);
        // Mid-channel check (after 0.4s cast point + 0.5s channel = 0.9s): mana spent, no hit yet.
        s.advance(900.ms());
        s.observe(et).mana.assert_in(Interval::data(
            "100 mana spent on Echo Stomp + ~0.9s regen",
            200..=205,
        ));
        s.observe_damage_since(m, foe).assert_eq(0);
        s.observe(foe)
            .has_effect(Ef::ECHO_STOMP_SLEEP)
            .assert_false();

        // Wait for stomp to complete.
        s.wait_effect(foe, Ef::ECHO_STOMP_SLEEP);
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ECHO_STOMP)
            .assert_in(Interval::data(
                "Echo Stomp Physical+Magical vs L1 Pudge",
                (dmg - 1)..=(dmg + 2),
            ));
        s.observe(et)
            .ability(Ab::ECHO_STOMP)
            .cooldown
            .assert_in(Interval::data(
                "Echo Stomp CD remaining right after 1.3s channel",
                ((cd_s * 1000) - 1500).ms()..=((cd_s * 1000) - 1100).ms(),
            ));

        // Sleep sets BOTH stunned and disarmed.
        s.advance(250.ms());
        s.observe(foe).stunned.assert_true();
        s.observe(foe).disarmed.assert_true();

        // Still asleep 250ms before end, awake 250ms after end.
        s.advance((sleep_ms - 500).ms());
        s.observe(foe)
            .has_effect(Ef::ECHO_STOMP_SLEEP)
            .assert_true();
        s.advance(500.ms());
        s.observe(foe)
            .has_effect(Ef::ECHO_STOMP_SLEEP)
            .assert_false();
    }
}

#[test]
fn elder_titan_echo_stomp_split_hero_physical_vs_spirit_magical_and_undeployed_recalled() {
    // Deploy Astral Spirit at +900 (near foe_mag) while ET stands at 0 (near foe_phys at +200).
    // R4: Hero stomp deals Physical 200 (vs L1 Pudge -> 177), Spirit deals Magical 200 (-> 146).
    let (mut s, [et, foe_phys, foe_mag]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(8)
            .skills(&[(Ab::ECHO_STOMP, 4), (Ab::ANCESTRAL_SPIRIT, 4)]),
        Seat::dire(HeroId::PUDGE).east(200).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(900))
        .until_cast();
    let _sp = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.advance(200.ms());

    let m = s.checkpoint();
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe_phys, Ef::ECHO_STOMP_SLEEP);
    s.observe(foe_mag)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_true();
    s.observe_damage_since(m, foe_phys)
        .by_ability(Ab::ECHO_STOMP)
        .assert_in(Interval::data(
            "R4 Hero Physical Echo Stomp (200 * 100/113)",
            176..=178,
        ));
    s.observe_damage_since(m, foe_mag)
        .by_ability(Ab::ECHO_STOMP)
        .assert_in(Interval::data(
            "R4 Spirit Magical Echo Stomp (200 * 0.73)",
            145..=147,
        ));

    // Recall Spirit, stomp again -> undeployed learned Spirit fires BOTH at ET (323).
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.hero(et).refresh_hero(true, true);
    s.hero(foe_phys).dispel(true, false).set_pools(100, 100);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe_phys, Ef::ECHO_STOMP_SLEEP);
    s.observe_damage_since(m2, foe_phys)
        .by_ability(Ab::ECHO_STOMP)
        .assert_in(Interval::data(
            "Recalled Spirit fires both Physical+Magical at ET (177+146)",
            322..=324,
        ));
}

#[test]
fn elder_titan_echo_stomp_stun_mid_channel_cancels_both_hero_and_spirit() {
    // Confirmed on live Dota 7029: stunning ET mid-channel (0.7s) cancels BOTH ET's physical stomp
    // and the deployed Astral Spirit's magical stomp (neither target is damaged or slept).
    let (mut s, [et, foe_near, foe_far]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(8)
            .skills(&[(Ab::ECHO_STOMP, 4), (Ab::ANCESTRAL_SPIRIT, 4)]),
        Seat::dire(HeroId::PUDGE).east(200).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(900))
        .until_cast();
    let _sp = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.advance(150.ms());

    let m = s.checkpoint();
    s.hero(et).cast(Ab::ECHO_STOMP);
    s.advance(700.ms());
    s.hero(et).stun_self(1.s());
    s.advance(1.3.s());

    s.observe_damage_since(m, foe_near)
        .by_ability(Ab::ECHO_STOMP)
        .assert_eq(0);
    s.observe(foe_near)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();
    s.observe_damage_since(m, foe_far)
        .by_ability(Ab::ECHO_STOMP)
        .assert_eq(0);
    s.observe(foe_far)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();
}

#[test]
fn elder_titan_echo_stomp_radius_boundary_and_gleipnir_aoe() {
    // Echo Stomp radius 475 (+ hull 24 = 499); Gleipnir (+60 AoE) -> 535 (+ hull 24 = 559).
    // Place all heroes along the clear east-west arena corridor (east 0..=1400), >=100u apart!
    let (mut s, [et, inside, mid, outside]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .east(600)
            .level(8)
            .learn(Ab::ECHO_STOMP, 4),
        Seat::dire(HeroId::PUDGE).east(120), // 480u west of ET (inside 499)
        Seat::dire(HeroId::PUDGE).east(1125), // 525u east of ET (outside 499, inside 559)
        Seat::dire(HeroId::PUDGE).east(20),  // 580u west of ET (100u from inside, outside 559)
    ])
    .passive()
    .build();

    // Bare (475+24=499): 480 inside, 525 and 580 outside.
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(inside, Ef::ECHO_STOMP_SLEEP);
    s.observe(mid)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();
    s.observe(outside)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();

    // With Gleipnir (+60 -> 535+24=559): 525 now inside, 580 still outside.
    s.hero(inside).dispel(true, false);
    s.hero(et).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(mid, Ef::ECHO_STOMP_SLEEP);
    s.observe(inside)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_true();
    s.observe(outside)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();
}

#[test]
fn elder_titan_echo_stomp_l10l_damage_l15l_wake_threshold_and_lane_creep_no_wake() {
    // L10L (+65 stomp_damage): R4 becomes 265 Physical (234.5) + 265 Magical (193.45) = 428..=429.
    // L15L (+210 wake_damage_limit): R4 wake threshold = 250 + 210 = 460.
    // After initial 0.2s stun: 400 Pure (< 460) keeps asleep; +100 Pure (total 500 >= 460) wakes.
    // Non-player lane creep attacks do NOT wake Echo Stomp sleep.
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(15)
            .learn(Ab::ECHO_STOMP, 4)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>()),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe, Ef::ECHO_STOMP_SLEEP);
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ECHO_STOMP)
        .assert_in(Interval::data(
            "R4+L10L Echo Stomp (265 Phys + 265 Mag vs L1 Pudge)",
            427..=430,
        ));

    // Past initial 0.2s stun: 400 Pure (< 460) stays asleep; +100 Pure (>= 460) wakes.
    s.advance(300.ms());
    s.hero(et).hit(foe, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_true();

    s.hero(et).hit(foe, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();

    // Fresh Echo Stomp + 1 quick lane creep hit (well within 4.4s sleep) does NOT wake!
    s.hero(et).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    let creep = s.spawn_demo_melee_creep(et, Team::Radiant, arena_east(120));
    s.unit(creep).hold();
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe, Ef::ECHO_STOMP_SLEEP);
    s.advance(300.ms());
    s.unit(creep).attack(foe).until_hit_on(foe);
    s.unit(creep).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: dotaoss ignores damage dealt during Echo Stomp's 0.2s initial stun for wake_damage_limit, while live Dota 7029 counts it and wakes after initial stun"]
fn elder_titan_echo_stomp_initial_stun_damage_counts_toward_wake_threshold() {
    // Positive control: 600 Pure during initial 0.2s stun does NOT wake during the 0.2s stun itself
    // (both engines keep sleep at t+110ms).
    // After 0.2s stun ends, a subsequent 400 Pure hit (< 460 alone, but 600+400 = 1000 >= 460):
    //   Live Dota 7029: wakes immediately (has_effect == false).
    //   DotaOSS: ignored the 600 during initial stun -> still asleep (has_effect == true).
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(15)
            .learn(Ab::ECHO_STOMP, 4)
            .talent(TalentSlot::of::<2>()),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe, Ef::ECHO_STOMP_SLEEP);

    // Control during initial 0.2s stun: stays asleep right after 600 Pure hit.
    s.advance(60.ms());
    s.hero(et).hit(foe, 600, DamageKind::Pure);
    s.advance(50.ms());
    s.observe(foe)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_true();

    // After 0.2s initial stun ends, a 400 Pure hit (< 460) wakes because 600+400 >= 460!
    s.advance(200.ms());
    s.hero(et).hit(foe, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();
}

#[test]
fn elder_titan_echo_stomp_dispel_bkb_status_resist_and_kaya() {
    // 1. Kaya (+6% spell amp): R4 Echo Stomp 323 * 1.06 = 342.4 -> 342..=344 vs L1 Pudge.
    // 2. Basic dispel does NOT remove Echo Stomp sleep; Strong dispel DOES.
    // 3. Status Resistance (S&Y 20%): R4 sleep 4.4s -> 3.52s.
    // 4. BKB (Debuff Immunity, 60% MR): modifier attaches dormant (NOT stunned/disarmed!),
    //    Physical + 60%-MR-reduced Magical damage still lands (212*100/113 + 212*0.73*0.40 = 187.6+61.9 = 250).
    let (mut s, [et, foe_dispel, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(8)
            .learn(Ab::ECHO_STOMP, 4)
            .item(ItemId::KAYA),
        Seat::dire(HeroId::PUDGE).east(200).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(0, 200)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Kaya amp + Basic vs Strong dispel on foe_dispel, while foe_bkb has BKB active!
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe_dispel, Ef::ECHO_STOMP_SLEEP);
    s.observe_damage_since(m1, foe_dispel)
        .by_ability(Ab::ECHO_STOMP)
        .assert_in(Interval::data(
            "R4 Echo Stomp + Kaya (+6% spell amp) vs L1 Pudge",
            342..=344,
        ));

    // BKB'd target takes Physical (187.6) + 60%-MR-reduced Magical (61.9) = 250 and is NOT stunned!
    s.observe(foe_bkb).debuff_immune.assert_true();
    s.observe(foe_bkb).stunned.assert_false();
    s.observe(foe_bkb).disarmed.assert_false();
    s.observe_damage_since(m1, foe_bkb)
        .by_ability(Ab::ECHO_STOMP)
        .assert_in(Interval::data(
            "R4 Echo Stomp + Kaya vs BKB'd L1 Pudge (Phys 188 + 60%-MR Mag 62 = 250)",
            248..=252,
        ));

    // Basic dispel fails, Strong dispel removes Echo Stomp sleep.
    s.advance(300.ms());
    s.hero(foe_dispel).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe_dispel)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_true();
    s.hero(foe_dispel).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe_dispel)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();

    // 3. Status resistance (S&Y 20%): 4.4 * 0.8 = 3.52s (asleep at 3.2s, awake at 3.8s).
    s.hero(et).refresh_hero(true, true);
    s.hero(foe_dispel)
        .item(ItemId::SANGE_AND_YASHA)
        .set_pools(100, 100);
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe_dispel, Ef::ECHO_STOMP_SLEEP);
    s.advance(3.2.s());
    s.observe(foe_dispel)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_true();
    s.advance(600.ms());
    s.observe(foe_dispel)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();
}

#[test]
fn elder_titan_echo_stomp_shard_cd_octarine_and_root_blocks_teleport() {
    // Shard: -2s CD (R4: 11s -> 9s; with Octarine 20% CDR: 9 * 0.8 = 7.2s, minus 1.3s channel = 5.9s).
    // Autocast OFF: stays at origin. Autocast ON while Rooted (Frostbite): teleport blocked.
    let (mut s, [et, cm]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(10)
            .skills(&[(Ab::ECHO_STOMP, 4), (Ab::ANCESTRAL_SPIRIT, 4)])
            .shard(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(250)
            .level(7)
            .learn(Ab::FROSTBITE, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Autocast OFF: stays at origin, Shard CD = 9s (minus 1.3s channel = ~7.7s).
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(600))
        .until_cast();
    let _sp1 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(cm, Ef::ECHO_STOMP_SLEEP);
    s.observe(et).pos.assert_within(
        arena_east(0),
        Interval::data("Shard autocast OFF does not teleport ET", fx(0)..=fx(20)),
    );
    s.observe(et)
        .ability(Ab::ECHO_STOMP)
        .cooldown
        .assert_in(Interval::data(
            "R4 Shard Echo Stomp CD (9s - 1.3s channel)",
            7.5.s()..=7.9.s(),
        ));

    // 2. Autocast ON + Octarine Core (20% CDR -> 7.2s CD) + Rooted (Frostbite): teleport blocked!
    s.hero(cm).dispel(true, false).set_pools(100, 100);
    s.hero(et)
        .item(ItemId::OCTARINE_CORE)
        .refresh_hero(true, true)
        .toggle_auto(Ab::ECHO_STOMP);
    s.hero(cm).cast_on(Ab::FROSTBITE, et).until_cast();
    s.wait_status(et, StatusFlags::ROOTED);
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(cm, Ef::ECHO_STOMP_SLEEP);
    s.observe(et).rooted.assert_true();
    s.observe(et).pos.assert_within(
        arena_east(0),
        Interval::data("Rooted ET does not Shard-swap to Spirit", fx(0)..=fx(20)),
    );
    s.observe(et)
        .ability(Ab::ECHO_STOMP)
        .cooldown
        .assert_in(Interval::data(
            "R4 Shard + Octarine (20% CDR) Echo Stomp CD (7.2s - 1.3s channel)",
            5.7.s()..=6.1.s(),
        ));
}

#[test]
fn elder_titan_echo_stomp_blocked_by_silence_and_insufficient_mana() {
    let (mut s, [et, foe]) = et_passive_vs(HeroId::PUDGE, 200, 8, &[(Ab::ECHO_STOMP, 4)]);
    // Insufficient mana (< 100): rejected.
    s.hero(et).set_vitals(None, Some(50));
    s.hero(et).try_cast(Ab::ECHO_STOMP).expect_any_rejected();

    // Silenced: cast cannot execute even with full mana.
    s.hero(et)
        .set_vitals(None, Some(300))
        .control(Target::None, ControlKind::Silence, 2.s());
    s.observe(et).silenced.assert_true();
    s.hero(et).try_cast(Ab::ECHO_STOMP).allow_rejected();
    s.advance(1.8.s());
    s.observe(foe)
        .has_effect(Ef::ECHO_STOMP_SLEEP)
        .assert_false();

    // Control: once silence ends, cast succeeds.
    s.wait_status_end(et, StatusFlags::SILENCED);
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe, Ef::ECHO_STOMP_SLEEP);
}
