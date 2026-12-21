//! Lightning Storm (E) and Aghanim's Scepter Nihilism (D / `leshrac_greater_lightning_storm`)
//! scenarios for Leshrac.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, leshrac_passive_vs_axe, use_bkb};

#[test]
fn leshrac_lightning_storm_all_ranks_mana_cd_delay_slow_and_l15r() {
    // Lightning Storm R1..R4:
    // mana: 80/100/120/140, cd: 4s, cast_point: 0.3s, jump_delay: 0.25s (0 dmg before 0.25s!),
    // damage: 90/140/190/240 (+80 L15R TalentSlot::of::<3>() -> 320), -75% MS slow for 0.45/0.7/0.95/1.2s.
    // L15 Leshrac INT = floor(22 + 14*3.5) = 71 -> max_mana = 75 + 71*12 = 927.
    // L1 Axe MR = 27.25% (mult 0.7275): 65, 102, 138, 175; L15R 320 -> 233.
    // L1 Axe MS 315 * 0.25 = 78.75 -> clamped to 100 floor MS!
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(15, &[], 350);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lesh).max_mana.assert_eq(927);

    for (mana, exp_dmg, slow_ms) in [
        (80i32, 65i32, 450u64),
        (100, 102, 700),
        (120, 138, 950),
        (140, 175, 1200),
    ] {
        s.hero(lesh)
            .learn(Ab::LIGHTNING_STORM, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(lesh).cast_on(Ab::LIGHTNING_STORM, foe).until_cast();

        s.observe(lesh).mana.assert_in(Interval::data(
            "Lightning Storm mana remaining from 927",
            (927 - mana)..=(927 - mana + 5),
        ));
        s.observe(lesh)
            .ability(Ab::LIGHTNING_STORM)
            .cooldown
            .assert_in(Interval::data("Lightning Storm 4s CD", 3.7.s()..=4.0.s()));

        // Wait 0.10s (< 0.25s jump_delay): first bolt has NOT struck yet!
        s.advance(100.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::LIGHTNING_STORM)
            .assert_eq(0);

        // Wait another 0.25s (t = 0.35s > 0.25s): first bolt struck + -75% slow active (MS 100 floor)!
        s.advance(250.ms());
        s.observe(foe)
            .has_effect(Ef::LESHRAC_LIGHTNING_STORM_SLOW)
            .assert_true();
        s.observe(foe).move_speed.assert_eq(fx(100));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::LIGHTNING_STORM)
            .assert_in(Interval::data(
                "Lightning Storm rank damage",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));

        // After slow_duration + 0.25s: slow expired (MS back to 315).
        s.advance((slow_ms + 250).ms());
        s.observe(foe)
            .has_effect(Ef::LESHRAC_LIGHTNING_STORM_SLOW)
            .assert_false();
        s.observe(foe).move_speed.assert_eq(fx(315));
    }

    // L15R TalentSlot::of::<3>(): +80 damage (240 -> 320 -> ~233 Magical on L1 Axe).
    s.hero(lesh)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(lesh).cast_on(Ab::LIGHTNING_STORM, foe).until_cast();
    s.advance(0.4.s());
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "L15R +80 Lightning Storm damage (~233)",
            229..=237,
        ));
}

#[test]
fn leshrac_lightning_storm_chain_bounces_radius_and_gleipnir() {
    // Chain jumps every 0.25s to nearest unhit visible enemy within 450 + Defilement (+60 Gleipnir).
    // L10 Leshrac INT 53 -> Defilement +31.8 -> bounce radius ~482 (+24 hull = 506).
    // With Gleipnir (+60 + 15*0.6 = +69) -> ~551 (+24 hull = 575).
    let (mut s, [lesh, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(10)
            .skills(&[(Ab::LIGHTNING_STORM, 4)]),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(450)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(985)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Bare: hits foe1 (t=0.25s) and foe2 (t=0.50s), misses foe3 (535u > 506u)!
    let m0 = s.checkpoint();
    s.hero(lesh).cast_on(Ab::LIGHTNING_STORM, foe1).until_cast();
    s.advance(0.35.s());
    s.observe_damage_since(m0, foe1)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data("Jump 1 hits foe1 (~175)", 172..=178));
    s.observe_damage_since(m0, foe2)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_eq(0);

    s.advance(0.75.s());
    s.observe_damage_since(m0, foe2)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data("Jump 2 hits foe2 (~175)", 172..=178));
    s.observe_damage_since(m0, foe3)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_eq(0);

    // With Gleipnir: Jump 3 now reaches foe3 at 535u!
    s.hero(lesh).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lesh).cast_on(Ab::LIGHTNING_STORM, foe1).until_cast();
    s.advance(1.1.s());
    s.observe_damage_since(m1, foe3)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "Gleipnir extends bounce radius to hit foe3 at 535u",
            172..=179,
        ));
}

#[test]
fn leshrac_lightning_storm_lotus_bkb_and_dispel() {
    let (mut s, [lesh, foe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(10)
            .skills(&[(Ab::LIGHTNING_STORM, 4)]),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Lotus Orb reflects Lightning Storm onto Leshrac, and Basic Dispel clears slow on foe!
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(lesh).cast_on(Ab::LIGHTNING_STORM, foe).until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m_lot, lesh)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "Lotus reflected Lightning Storm hits Leshrac (~164)",
            155..=175,
        ));
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::LESHRAC_LIGHTNING_STORM_SLOW)
        .assert_false();

    // 2. BKB: takes reduced Magical damage (~68..70) and slow is suppressed (MS stays 315)!
    s.hero(lesh).refresh_hero(true, true);
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(lesh).cast_on(Ab::LIGHTNING_STORM, foe).until_cast();
    s.advance(0.45.s());
    s.observe(foe).move_speed.assert_eq(fx(315));
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "Lightning Storm R4 vs BKB 60% MR (~68..70)",
            66..=73,
        ));
}

#[test]
#[ignore = "pv3 RED: Linken's Sphere blocks Lightning Storm primary target (0 dmg) while bounces still hit nearby bystander on live (176 dmg) vs aborts entire cast in dotaoss (0 dmg)"]
fn leshrac_lightning_storm_linkens_blocks_primary_but_bounces_continue() {
    // Positive control: without Linken's, primary and bystander both take ~176 in both engines.
    // With Linken's on primary: primary takes 0 in both, but bystander STILL takes 176 on live vs 0 in dotaoss!
    let (mut s, [lesh, primary, bystander]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(10)
            .skills(&[(Ab::LIGHTNING_STORM, 4)]),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control without Linken's:
    let m_ctrl = s.checkpoint();
    s.hero(lesh)
        .cast_on(Ab::LIGHTNING_STORM, primary)
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_ctrl, primary)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data("Control: primary takes ~175", 172..=179));
    s.observe_damage_since(m_ctrl, bystander)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "Control: bystander bounce takes ~176",
            172..=179,
        ));

    // Grant Linken's Sphere to primary: primary blocked (0), bystander STILL struck on live (176 vs dotaoss 0)!
    s.hero(lesh).refresh_hero(true, true);
    s.hero(primary)
        .item(ItemId::LINKENS_SPHERE)
        .set_pools(100, 100);
    s.hero(bystander).set_pools(100, 100);
    s.advance(100.ms());
    let m_link = s.checkpoint();
    s.hero(lesh)
        .cast_on(Ab::LIGHTNING_STORM, primary)
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_link, primary)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_eq(0);
    s.observe_damage_since(m_link, bystander)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "Lightning Storm bounces to bystander even when Linken's blocks primary (live 176 vs dotaoss 0)",
            172..=179,
        ));
}

#[test]
#[ignore = "pv3 RED: Lightning Storm evaluates Kaya spell amp dynamically per bounce on live (Jump 3 after dropping Kaya = 176) vs snapshotted at cast in dotaoss (186)"]
fn leshrac_lightning_storm_kaya_drop_mid_chain_is_dynamic() {
    // L10 Leshrac max_mana = 711 (+192 Kaya = 903). Kaya = +6% spell amp.
    // Positive control: keeping Kaya through Jump 3 deals 186 in both engines.
    // Dropping Kaya before Jump 3 (t=0.75s): live deals 176 vs dotaoss 186!
    let (mut s, [lesh, foe1, _foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(10)
            .skills(&[(Ab::LIGHTNING_STORM, 4)])
            .item(ItemId::KAYA),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.observe(lesh).max_mana.assert_eq(903);

    // Control keeping Kaya:
    let m_ctrl = s.checkpoint();
    s.hero(lesh).cast_on(Ab::LIGHTNING_STORM, foe1).until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_ctrl, foe3)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "Control: Jump 3 keeping Kaya deals ~186",
            183..=189,
        ));

    // Drop Kaya immediately after cast (before Jump 3 at t=0.75s):
    s.hero(lesh).refresh_hero(true, true);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lesh).cast_on(Ab::LIGHTNING_STORM, foe1).until_cast();
    s.hero(lesh)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(0.4.s());
    s.observe(lesh).max_mana.assert_eq(711);
    s.advance(0.6.s());
    s.observe_damage_since(m, foe3)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "Jump 3 after dropping Kaya (live 176 vs dotaoss 186)",
            172..=178,
        ));
}

#[test]
fn leshrac_scepter_nihilism_disarm_continuous_dispel_bkb_and_scepter_drop() {
    // Scepter grants Nihilism (`leshrac_greater_lightning_storm`):
    // mana 125, cd 25s, duration 4.0s, radius 550 (+Defilement),
    // continuously Basic-Dispels Leshrac (debuffs) & nearby enemies (buffs), and Disarms non-BKB enemies!
    // (Note: Ef::LESHRAC_NIHILISM / LESHRAC_NIHILISM_DEBUFF map to modifier_leshrac_greater_lightning_storm*
    // instead of live's modifier_leshrac_decrepify_aura / modifier_leshrac_decrepify, so verify directly via
    // DISARMED status and continuous dispel of Battle Hunger / Warcry.)
    let (mut s, [lesh, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(18)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(10)
            .skills(&[(Ab::WARCRY, 4)])
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(10)
            .skills(&[(Ab::BATTLE_HUNGER, 4)]),
    ])
    .passive()
    .build();

    s.observe(lesh)
        .ability(Ab::GREATER_LIGHTNING_STORM)
        .level
        .assert_eq(1);
    // L18 Leshrac INT 81 -> base max_mana 1047 (+295 Scepter = 1342).
    s.observe(lesh).max_mana.assert_eq(1342);

    // Apply dispellable debuff (Battle Hunger) to Leshrac and dispellable buff (Warcry) to Sven.
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, lesh).until_cast();
    s.hero(sven).cast(Ab::WARCRY).until_cast();
    s.advance(100.ms());
    s.observe(lesh).has_effect(Ef::BATTLE_HUNGER).assert_true();
    s.observe(sven).has_effect(Ef::WARCRY).assert_true();

    // Cast Nihilism: 125 mana, 25s CD, dispels Battle Hunger off Leshrac & Warcry off Sven, Disarms Sven & Axe!
    s.hero(lesh).cast(Ab::GREATER_LIGHTNING_STORM).until_cast();
    s.observe(lesh)
        .mana
        .assert_in(Interval::data("Nihilism 125 mana from 1342", 1217..=1225));
    s.observe(lesh)
        .ability(Ab::GREATER_LIGHTNING_STORM)
        .cooldown
        .assert_in(Interval::data("Nihilism 25s CD", 24.7.s()..=25.0.s()));
    s.advance(150.ms());
    s.observe(lesh).has_effect(Ef::BATTLE_HUNGER).assert_false();
    s.observe(sven).has_effect(Ef::WARCRY).assert_false();
    s.observe(sven).status(StatusFlags::DISARMED).assert_true();
    s.observe(axe).status(StatusFlags::DISARMED).assert_true();

    // Re-applying Battle Hunger mid-Nihilism is continuously Basic-Dispelled!
    s.hero(axe).refresh_hero(true, true);
    s.advance(50.ms());
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, lesh).until_cast();
    s.advance(200.ms());
    s.observe(lesh).has_effect(Ef::BATTLE_HUNGER).assert_false();

    // BKB on Sven removes Nihilism disarm while inside radius!
    use_bkb(&mut s, sven);
    s.advance(150.ms());
    s.observe(sven).status(StatusFlags::DISARMED).assert_false();

    // Dropping Scepter mid-Nihilism: Nihilism keeps disarming Axe until 4.0s expiry!
    s.hero(lesh)
        .drop_item("item_ultimate_scepter", offset(ARENA_WEST, -60, 0));
    s.advance(0.6.s());
    s.observe(lesh).max_mana.assert_eq(1047);
    s.observe(axe).status(StatusFlags::DISARMED).assert_true();

    // After 4.0s total duration: Nihilism ends and Axe is no longer disarmed!
    s.advance(3.6.s());
    s.observe(axe).status(StatusFlags::DISARMED).assert_false();
}

#[test]
fn leshrac_scepter_nihilism_disarm_has_zero_linger() {
    // Verified on live Dota 7029: Nihilism disarm has zero aura linger — once Force Staff pushes
    // an enemy outside the ~605u radius, DISARMED clears immediately in both live and dotaoss!
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(18, &[], 540);
    s.hero(lesh).item("item_ultimate_scepter");
    s.hero(foe)
        .face_toward(arena_east(1500))
        .item(ItemId::FORCE_STAFF);
    s.advance(100.ms());

    s.hero(lesh).cast(Ab::GREATER_LIGHTNING_STORM).until_cast();
    s.advance(200.ms());
    s.observe(foe).status(StatusFlags::DISARMED).assert_true();

    s.hero(foe)
        .use_item_on(ItemId::FORCE_STAFF, foe)
        .until_cast();
    s.advance(300.ms());
    s.observe(foe).pos.assert_outside(ARENA_WEST, fx(800));
    s.observe(foe).status(StatusFlags::DISARMED).assert_false();
}

#[test]
#[ignore = "pv3 RED: Ordering IMMEDIATE non-IGNORE_CHANNEL Scepter `leshrac_greater_lightning_storm` mid-TP Scroll cancels the TP and casts at once in dotaoss (SOFT: stays at ARENA_WEST, CD 21.8s left) while live Dota 7029 keeps channeling and casts it right after the TP completes (act: outside 800u, CD 24.3s left)"]
fn leshrac_scepter_greater_lightning_storm_immediate_does_not_cancel_tp_scroll() {
    // Positive control: bare TP Scroll completes (>800u from ARENA_WEST) in both engines.
    // Ordering IMMEDIATE non-IGNORE_CHANNEL Scepter Greater Lightning Storm mid-TP Scroll keeps TP channeling on live vs cancels in dotaoss!
    let (mut s, [lesh, _foe]) = leshrac_passive_vs_axe(18, &[], 800);
    s.hero(lesh)
        .item("item_ultimate_scepter")
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());

    // Control: bare TP Scroll completes!
    s.hero(lesh)
        .use_item_on("item_tpscroll", arena_east(-1800))
        .until_cast();
    s.advance(3.6.s());
    s.observe(lesh).pos.assert_outside(ARENA_WEST, fx(800));

    // Reset back to ARENA_WEST, start 2nd TP Scroll (>=1600u away -> Radiant fountain (2200,2200)), order Greater Lightning Storm mid-TP!
    s.hero(lesh)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lesh)
        .use_item_on("item_tpscroll", dotaoss_proto::Vec2::from_ints(2200, 2200))
        .until_cast();
    s.advance(0.6.s());
    s.hero(lesh)
        .try_cast(Ab::GREATER_LIGHTNING_STORM)
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(lesh).pos.assert_outside(ARENA_WEST, fx(800));
    // Live defers the order: the ability casts right after the 3.0s TP completes (25 - 1.1 = 24.3s left at +3.6s),
    // whereas dotaoss casts it at the order and cancels the TP (21.8s left).
    s.observe(lesh)
        .ability(Ab::GREATER_LIGHTNING_STORM)
        .cooldown
        .assert_in(Interval::data(
            "Scepter `leshrac_greater_lightning_storm` deferred until the TP completes: 25s CD cast ~3.1s after the TP order (live act 24.3s in 2 runs)",
            24200.ms()..=24400.ms(),
        ));

    // Positive control (same order outside a channel): it casts and enters its 25s cooldown in BOTH engines.
    s.hero(lesh).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lesh).cast(Ab::GREATER_LIGHTNING_STORM).until_cast();
    s.observe(lesh)
        .ability(Ab::GREATER_LIGHTNING_STORM)
        .cooldown
        .assert_in(Interval::data(
            "Control: Scepter Greater Lightning Storm 25s CD right after the cast",
            24800.ms()..=25000.ms(),
        ));
}
