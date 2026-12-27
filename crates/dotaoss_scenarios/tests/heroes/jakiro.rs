//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Jakiro (`npc_dota_hero_jakiro`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

const DIRE_FOUNTAIN: Vec2 = Vec2::from_ints(16368, 15808);

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

// =============================================================================
// Section A: Base Stats, Growth (L1..L30), and Double Trouble Innate
// =============================================================================

#[test]
fn jakiro_base_stats_growth_l1_to_l30_and_double_trouble_scaling() {
    // Jakiro 7.42a (`build 7029`, Intelligence):
    // STR 25 (+2.8), AGI 15 (+1.2), INT 26 (+3.3), base armor 1, MS 290, attack range 400.
    // Double Trouble innate: level 1, fires 2 projectiles (0.2s delay), attack_damage_reduction
    // starts at 50% and drops 1%/lvl (~20% at L30).
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(1),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(10)
            .item(ItemId::HEART), // ranged (no innate melee damage block); armor ~4.2 -> phys mult ~0.80
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // L1: HP 700 (200+20*25), Mana 387 (75+12*26), Armor 3.5 (1+15/6), MS 290, innate L1.
    s.observe(jak).max_hp.assert_eq(700);
    s.observe(jak).max_mana.assert_eq(387);
    s.observe(jak).move_speed.assert_eq(fx(290));
    s.observe(jak).armor.assert_in(Interval::data(
        "L1 Jakiro armor 1 + 15/6 = 3.5",
        Fixed::from_ratio(349, 100)..=Fixed::from_ratio(351, 100),
    ));
    s.observe(jak)
        .ability(Ab::DOUBLE_TROUBLE)
        .level
        .assert_eq(1);

    // 1 attack cycle at 350u (< 400 range -> zero walking): fires 2 heads (0.2s apart).
    // L10 Lion armor = -1 + (15 + 9*1.5)/6 = 3.75 -> phys mult ~0.816 -> ~24/head (~48 total).
    let m1 = s.checkpoint();
    s.hero(jak).attack(foe).until_hit_on(foe);
    s.hero(jak).hold();
    s.observe(jak).pos.assert_eq(ARENA_WEST);
    let m1_h2 = s.checkpoint();
    s.advance(500.ms());
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "L1 Double Trouble 2 heads vs ranged L10 Lion (~24*2 = 48)",
        38..=56,
    ));
    s.observe_damage_since(m1_h2, foe).assert_in(Interval::data(
        "L1 Double Trouble 2nd head arrives 0.2s later (~24)",
        18..=29,
    ));

    // Level growth: L11 (STR 53, AGI 27, INT 59), L21 (STR 81, AGI 39, INT 92), L30 (STR 106, AGI 49.8, INT 121).
    s.hero(jak).level(11);
    s.advance(100.ms());
    s.observe(jak).max_hp.assert_eq(1260);
    s.observe(jak).max_mana.assert_eq(783);
    s.observe(jak).armor.assert_in(Interval::data(
        "L11 Jakiro armor 1 + 27/6 = 5.5",
        Fixed::from_ratio(549, 100)..=Fixed::from_ratio(551, 100),
    ));

    s.hero(jak).level(21);
    s.advance(100.ms());
    s.observe(jak).max_hp.assert_eq(1820);
    s.observe(jak).max_mana.assert_eq(1179);
    s.observe(jak).armor.assert_in(Interval::data(
        "L21 Jakiro armor 1 + 39/6 = 7.5",
        Fixed::from_ratio(749, 100)..=Fixed::from_ratio(751, 100),
    ));

    s.hero(jak).level(30);
    s.advance(100.ms());
    s.observe(jak).max_hp.assert_eq(2320);
    s.observe(jak).max_mana.assert_eq(1527);
    s.observe(jak).armor.assert_in(Interval::data(
        "L30 Jakiro armor 1 + 49.8/6 = 9.3",
        Fixed::from_ratio(915, 100)..=Fixed::from_ratio(940, 100),
    ));

    // L30 Double Trouble scaling: reduction drops from 49% to ~20% -> ~122 raw/head * 2 * 0.816 = ~199!
    let m30 = s.checkpoint();
    s.hero(jak).attack(foe).until_hit_on(foe);
    s.hero(jak).hold();
    s.advance(500.ms());
    s.observe_damage_since(m30, foe).assert_in(Interval::data(
        "L30 Double Trouble 2 heads at ~80% each (~199 on ranged L10 Lion)",
        175..=222,
    ));
}

#[test]
fn jakiro_double_trouble_not_breakable_and_second_head_skips_vanguard() {
    // 1. Silver Edge Break does NOT disable Double Trouble (2nd head still fires).
    // 2. With Sacred Relic (+55) vs melee Vanguard Sven (50 block): 2nd head skips Vanguard block (~43 dmg)!
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(1).item("item_relic"),
        Seat::dire(HeroId::SVEN)
            .east(140)
            .level(10)
            .item(ItemId::SILVER_EDGE)
            .item(ItemId::VANGUARD)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Apply Silver Edge Break to Jakiro.
    s.hero(foe).use_item(ItemId::SILVER_EDGE);
    s.advance(150.ms());
    s.hero(foe).attack(jak).until_hit_on(jak);
    s.hero(foe).hold();
    s.advance(100.ms());
    s.observe(jak).broken.assert_true();

    // While Broken, Jakiro still fires both heads, and head 2 bypasses Vanguard block (~43 dmg)!
    s.hero(foe).at(arena_east(320));
    s.advance(100.ms());
    s.hero(jak).attack(foe).until_hit_on(foe);
    s.hero(jak).hold();
    let m_h2 = s.checkpoint();
    s.advance(500.ms());
    s.observe_damage_since(m_h2, foe).assert_in(Interval::data(
        "Double Trouble 2nd head fires while Broken and skips Vanguard block (~43)",
        36..=50,
    ));
}

#[test]
fn double_trouble_reduces_attack_damage_stat() {
    // Live Dota 7.42a (`build 7029`): Double Trouble applies base damage reduction directly to
    // Jakiro's attack_damage stat: L1 bare = 30 (57 - floor(57*0.49)), L1 + Sacred Relic = 85 (30+55).
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(1),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Control: base HP/mana and innate level match in both engines.
    s.observe(jak).max_hp.assert_eq(700);
    s.observe(jak)
        .ability(Ab::DOUBLE_TROUBLE)
        .level
        .assert_eq(1);
    s.observe(jak).attack_damage.assert_eq(30);

    // Bonus flat damage (Sacred Relic +55) adds on top of reduced base: 30 + 55 = 85.
    s.hero(jak).item("item_relic");
    s.advance(100.ms());
    s.observe(jak).attack_damage.assert_eq(85);
    let _ = foe;
}

// =============================================================================
// Section B: Dual Breath (Q)
// =============================================================================

#[test]
fn dual_breath_rank_sweep_cd_slow_burn_talents_and_basic_dispel() {
    // R1..R4: CD 12/11/10/9 (-3.5 L15L = 5.5s), range 850 (+100% L25R = 1700),
    // burn 20/40/60/80 DPS (+100% L25R = 160), slow -25/-30/-35/-40% MS/AS, duration 5s,
    // Basic dispel (Manta) removes both slow and burn.
    // Sven + Manta: +6% MS (344.5), 28.25% MR (0.7175 mult).
    // MS with R1..R4 slow: 325 * (1.06 - 0.25/0.30/0.35/0.40) = 263.25 / 247 / 230.75 / 214.5.
    let (mut s, [jak, foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(25),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::MANTA)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(1200) // outside bare 850+275=1125 Dual Breath reach, inside L25R 1700 reach
            .item(ItemId::HEART), // 27% MR (0.73)
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    for (exp_cd, exp_ms_hundredths, exp_total) in [
        (12.s(), 26325, 76),  // live 80, dotaoss 72 (10-beat ceiling diff)
        (11.s(), 24700, 146), // live 150, dotaoss 144
        (10.s(), 23075, 218), // live 220, dotaoss 215
        (9.s(), 21450, 289),  // live 290, dotaoss 287
    ] {
        s.hero(jak)
            .learn(Ab::DUAL_BREATH, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(jak)
            .cast_on(Ab::DUAL_BREATH, arena_east(350))
            .until_cast();
        s.observe(jak)
            .ability(Ab::DUAL_BREATH)
            .cooldown
            .assert_in(Interval::data(
                "Dual Breath R1..R4 CD",
                (exp_cd - 250.ms())..=exp_cd,
            ));

        s.advance(650.ms());
        s.observe(foe)
            .has_effect(Ef::DUAL_BREATH_SLOW)
            .assert_true();
        s.observe(foe)
            .has_effect(Ef::DUAL_BREATH_BURN)
            .assert_true();
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Dual Breath R1..R4 MS slow on Sven+Manta (325*(1.06-slow))",
            Fixed::from_ratio(exp_ms_hundredths - 100, 100)
                ..=Fixed::from_ratio(exp_ms_hundredths + 100, 100),
        ));

        s.advance(5.4.s());
        s.observe(foe)
            .has_effect(Ef::DUAL_BREATH_BURN)
            .assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::DUAL_BREATH)
            .assert_in(Interval::data(
                "Dual Breath R1..R4 5s burn (10 beats of 10/20/30/40 * 0.7175)",
                (exp_total - 6)..=(exp_total + 6),
            ));
    }

    // Bare Dual Breath never reached far_foe at 1200u.
    s.observe_damage(far_foe)
        .by_ability(Ab::DUAL_BREATH)
        .assert_eq(0);

    // L15L (-3.5s CD -> 5.5s) + L25R (+100% range & burn dmg -> reaches far_foe at 1200u for 800*0.73=584)!
    s.hero(jak)
        .talent(TalentSlot::of::<2>()) // L15L -3.5s Dual Breath CD
        .talent(TalentSlot::of::<7>()) // L25R +100% range & burn dmg
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(far_foe).refresh_hero(true, true);
    s.advance(100.ms());
    let mt = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::DUAL_BREATH, arena_east(350))
        .until_cast();
    s.observe(jak)
        .ability(Ab::DUAL_BREATH)
        .cooldown
        .assert_in(Interval::data(
            "L15L Dual Breath CD 5.5s",
            5.25.s()..=5.55.s(),
        ));

    // Basic dispel (Manta) removes BOTH Dual Breath slow and burn!
    s.advance(700.ms());
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(Ef::DUAL_BREATH_SLOW)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::DUAL_BREATH_BURN)
        .assert_false();

    // far_foe at 1200u takes full L25R 5s burn (~584..590).
    s.advance(6.2.s());
    s.observe_damage_since(mt, far_foe)
        .by_ability(Ab::DUAL_BREATH)
        .assert_in(Interval::data(
            "L25R Dual Breath reaches 1200u for 800*0.73=584 (live 590)",
            574..=596,
        ));
}

#[test]
fn dual_breath_bkb_dormant_slow_kaya_dynamic_and_ignores_linkens_lotus() {
    // 1. Unit-targeted Dual Breath ignores Linken's Sphere and does NOT reflect off Lotus Orb.
    // 2. Against BKB: Fire burn damages through BKB while Ice slow stays dormant and wakes on BKB expiry.
    // 3. Backpacking Kaya mid-burn dynamically lowers subsequent burn ticks (not snapshotted).
    let (mut s, [jak, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(25)
            .skills(&[(Ab::DUAL_BREATH, 4)])
            .talent(TalentSlot::of::<7>()) // L25R 160 DPS
            .item(ItemId::KAYA),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb")
            .item(ItemId::HEART), // 28.44% MR (Linken's +16 INT -> 0.7156 mult)
        Seat::dire(HeroId::AXE)
            .offset(-350, 0)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Unit-targeted Dual Breath vs Linken's + Lotus: Linken's NOT popped, NOT reflected, hits foe!
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let mk = s.checkpoint();
    s.hero(jak).cast_on(Ab::DUAL_BREATH, foe).until_cast();
    s.advance(650.ms());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(jak)
        .has_effect(Ef::DUAL_BREATH_SLOW)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::DUAL_BREATH_BURN)
        .assert_true();

    // 2. Backpack Kaya immediately after burn applies: remaining 9 beats run unamped (dynamic, NOT snapshotted)!
    // 10 beats of 80 * 0.7156 = 572.5 unamped vs 618.3 snapshotted; 1 amped + 9 unamped = ~577!
    s.hero(jak).backpack(ItemId::KAYA, 0);
    s.advance(5.4.s());
    s.observe_damage_since(mk, foe)
        .by_ability(Ab::DUAL_BREATH)
        .assert_in(Interval::data(
            "Dual Breath Kaya backpacked mid-burn is dynamic (dotaoss 570 / live 574, below 618 snapshotted)",
            570..=574,
        ));

    // 3. BKB on bkb_foe (west, isolated from foe): fire burns through BKB, slow dormant then wakes!
    s.hero(jak).refresh_hero(true, true);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(6.5.s()); // ~2.5s left on 9s BKB (leaves room for turn + cast + 1.2s burn beat)
    let mb = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::DUAL_BREATH, arena_east(-350))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(mb, bkb_foe)
        .by_ability(Ab::DUAL_BREATH)
        .assert_in(Interval::data(
            "Dual Breath burns through BKB: dotaoss 1 beat (24) / live 2 beats (48, dual_breath_burn_ticks_immediately_on_fire_wave_impact)",
            24..=48,
        ));
    s.observe(bkb_foe).move_speed.assert_eq(fx(315));
    s.advance(1.5.s()); // BKB expired -> dormant -40% slow wakes (315 * 0.60 = 189)!
    s.observe(bkb_foe).move_speed.assert_in(Interval::data(
        "Dual Breath dormant slow wakes after BKB expiry (315*0.60=189)",
        fx(187)..=fx(191),
    ));
}

#[test]
fn dual_breath_burn_ticks_immediately_on_fire_wave_impact() {
    // Live Dota 7.42a (`build 7029`): Dual Breath fire wave deals its 1st burn beat immediately
    // on impact (L25R R4 80 raw * 0.73 = 58 dmg by +0.65s post-cast).
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(25)
            .skills(&[(Ab::DUAL_BREATH, 4)])
            .talent(TalentSlot::of::<7>()),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART), // 27% MR (0.73)
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::DUAL_BREATH, arena_east(350))
        .until_cast();
    // Fire wave arrives at ~0.2s + 350/1050 = ~0.53s post-cast.
    s.advance(650.ms());
    // In-test control: burn & slow modifiers are ALREADY applied in both engines at +0.65s!
    s.observe(foe)
        .has_effect(Ef::DUAL_BREATH_BURN)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::DUAL_BREATH_SLOW)
        .assert_true();
    // Beat 0 (80 * 0.73 = 58) ALREADY landed at t=0 in live Dota.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DUAL_BREATH)
        .assert_in(Interval::data(
            "Dual Breath L25R t=0 burn tick on fire wave hit (80*0.73=58)",
            54..=63,
        ));
}

// =============================================================================
// Section C: Ice Path (W)
// =============================================================================

#[test]
fn ice_path_ranks_delay_late_arrival_talents_gleipnir_bkb_dispel_and_tp_interrupt() {
    // R1..R4: CD 20/17/14/11, path_delay 0.2s, damage 50 (+100 L10L = 150),
    // stun 1.25/1.5/1.75/2.0 (+0.4 L20R = 2.4s), path_duration 3/3.5/4/4.5 (+0.4 L20R = 4.9s),
    // path_radius 150 (+Gleipnir 210), Strong dispel clears stun, BKB dormant stun wakes, TP interrupt.
    let (mut s, [jak, lc, foe, off_foe, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(20),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .offset(400, -240)
            .level(7)
            .skills(&[(Ab::PRESS_THE_ATTACK, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item("item_black_king_bar")
            .item(ItemId::HEART), // 27% MR (0.73)
        Seat::dire(HeroId::PUDGE)
            .offset(400, 195) // > 150+24=174 bare, < 210+24=234 Gleipnir
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(-300, 0)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. R1 Ice Path: CD 20s, 0.2s delay, 50*0.73=37 dmg, 1.25s stun, misses off_foe at 195u!
    s.hero(jak).learn(Ab::ICE_PATH, 1);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(800))
        .until_cast();
    s.observe(jak)
        .ability(Ab::ICE_PATH)
        .cooldown
        .assert_in(Interval::data("R1 Ice Path CD 20s", 19.6.s()..=20.s()));
    s.advance(100.ms()); // inside 0.2s path_delay -> unstunned!
    s.observe(foe).stunned.assert_false();
    s.advance(250.ms()); // t=0.35s post-cast -> stunned & damaged!
    s.observe(foe).stunned.assert_true();
    s.observe(foe).has_effect(Ef::ICE_PATH_STUN).assert_true();
    s.observe(off_foe)
        .has_effect(Ef::ICE_PATH_STUN)
        .assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::ICE_PATH)
        .assert_in(Interval::data("R1 Ice Path 50*0.73=36.5", 35..=39));

    // Late arrival: move tp_foe into R1 Ice Path (3.0s dur) at +2.65s -> released when path expires!
    s.advance(2.3.s());
    s.observe(foe).stunned.assert_false();
    s.hero(tp_foe).at(arena_east(550));
    s.advance(200.ms());
    s.observe(tp_foe)
        .has_effect(Ef::ICE_PATH_STUN)
        .assert_true();
    s.advance(700.ms());
    s.observe(tp_foe)
        .has_effect(Ef::ICE_PATH_STUN)
        .assert_false();

    // 2. R4 + L10L (+100 dmg -> 150*0.73=110) + L20R (+0.4s stun) + Gleipnir + Strong dispel!
    s.hero(tp_foe).at(arena_east(-300)).refresh_hero(true, true);
    s.hero(jak)
        .learn(Ab::ICE_PATH, 3)
        .talent(TalentSlot::of::<0>()) // L10L +100 Ice Path dmg
        .talent(TalentSlot::of::<5>()) // L20R +0.4s stun & path dur
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(off_foe).refresh_hero(true, true);
    s.advance(100.ms());

    let m4 = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(800))
        .until_cast();
    s.observe(jak)
        .ability(Ab::ICE_PATH)
        .cooldown
        .assert_in(Interval::data("R4 Ice Path CD 11s", 10.6.s()..=11.s()));
    s.advance(400.ms());
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::ICE_PATH)
        .assert_in(Interval::data("L10L Ice Path 150*0.73=109.5", 107..=112));
    // Gleipnir widens path_radius from 150 to 210 -> hits off_foe at 195u!
    s.observe(off_foe)
        .has_effect(Ef::ICE_PATH_STUN)
        .assert_true();

    // Strong dispel (Press the Attack) clears Ice Path stun!
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();

    // 3. BKB: mitigated Magical dmg (150*0.292=44), stun dormant during BKB and wakes on expiry!
    s.advance(4.6.s());
    s.hero(jak).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(7.2.s()); // ~1.8s left on BKB
    let mb = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(800))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(mb, foe)
        .by_ability(Ab::ICE_PATH)
        .assert_in(Interval::data(
            "L10L Ice Path vs BKB Sven 150*0.292=43.8",
            41..=47,
        ));
    s.observe(foe).stunned.assert_false();
    s.advance(1.5.s());
    s.observe(foe).stunned.assert_true();

    // 4. TP Scroll interrupt!
    s.hero(jak).refresh_hero(true, true);
    s.hero(tp_foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(tp_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(0.4.s());
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(-300))
        .until_cast();
    s.advance(3.2.s());
    s.observe(tp_foe).pos.assert_within(
        arena_east(-300),
        Interval::data("Ice Path interrupts TP Scroll channel", fx(0)..=fx(100)),
    );
}

#[test]
fn ice_path_snapshots_radius_on_cast_not_retroactively_widened_by_gleipnir() {
    // Live Dota 7.42a (`build 7029`): Ice Path snapshots path_radius (150u) on cast. Equipping
    // Gleipnir (+60 AoE) while Ice Path is already active does NOT retroactively stun off_foe (195u).
    let (mut s, [jak, foe, off_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(10)
            .skills(&[(Ab::ICE_PATH, 4)]),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(400, 195) // > 150+24=174 bare, < 210+24=234 Gleipnir
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Cast bare Ice Path -> stuns foe (control), misses off_foe.
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(800))
        .until_cast();
    s.advance(350.ms());
    s.observe(foe).has_effect(Ef::ICE_PATH_STUN).assert_true();
    s.observe(off_foe)
        .has_effect(Ef::ICE_PATH_STUN)
        .assert_false();

    // Equip Gleipnir AFTER cast -> existing Ice Path MUST NOT widen to hit off_foe!
    s.hero(jak).item("item_gungir");
    s.advance(300.ms());
    s.observe(off_foe)
        .has_effect(Ef::ICE_PATH_STUN)
        .assert_false();

    // Positive control: a NEW Ice Path cast WITH Gleipnir equipped DOES hit off_foe in both engines!
    s.advance(4.2.s());
    s.hero(jak).refresh_hero(true, true);
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(800))
        .until_cast();
    s.advance(400.ms());
    s.observe(off_foe)
        .has_effect(Ef::ICE_PATH_STUN)
        .assert_true();
}

// =============================================================================
// Section D: Liquid Fire & Liquid Ice (E1 / E2)
// =============================================================================

#[test]
fn liquid_fire_lockstep_shard_splash_talents_kaya_dispel_and_bkb() {
    // Lockstep leveling (Liquid Fire <-> Liquid Ice), shared CD without Shard, independent CD + 0 mana
    // with Shard, 300u AoE splash, L15R (+175 attack range) + Dragon Lance (+140 -> 715 range),
    // L25L (+3.5% max HP DPS), Kaya dynamic, Basic dispel (Manta), and BKB interaction.
    let (mut s, [jak, foe, near_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(25),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::MANTA)
            .item("item_black_king_bar")
            .item(ItemId::HEART), // 28.25% MR (0.7175), 1880 max HP (23+40+10=73 STR + Manta? 1880 HP)
        Seat::dire(HeroId::PUDGE)
            .east(550) // 200u from foe (< 300u Liquid Fire splash radius)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Lockstep leveling: learning Liquid Fire R1 levels Liquid Ice to R1!
    s.hero(jak).learn(Ab::LIQUID_FIRE, 1);
    s.advance(100.ms());
    s.observe(jak).ability(Ab::LIQUID_FIRE).level.assert_eq(1);
    s.observe(jak).ability(Ab::LIQUID_ICE).level.assert_eq(1);

    // 2. R4 without Shard: shared 4s CD with Liquid Ice, splashes near_foe, 48 DPS * 5s * 0.7175 = 172..180!
    s.hero(jak).learn(Ab::LIQUID_FIRE, 3);
    s.advance(100.ms());
    let mf = s.checkpoint();
    s.hero(jak).cast_on(Ab::LIQUID_FIRE, foe).until_cast();
    s.hero(jak).hold();
    s.observe(jak)
        .ability(Ab::LIQUID_ICE)
        .cooldown
        .assert_in(Interval::data(
            "Shared R4 Liquid Ice CD 4s",
            3.5.s()..=4.s(),
        ));
    s.advance(450.ms());
    s.observe(foe)
        .has_effect(Ef::LIQUID_FIRE_BURN)
        .assert_true();
    s.observe(near_foe)
        .has_effect(Ef::LIQUID_FIRE_BURN)
        .assert_true();
    s.advance(5.2.s());
    s.observe(foe)
        .has_effect(Ef::LIQUID_FIRE_BURN)
        .assert_false();
    s.observe_damage_since(mf, foe)
        .by_ability(Ab::LIQUID_FIRE)
        .assert_in(Interval::data(
            "R4 Liquid Fire 5s burn (240*0.7175=172, live 180)",
            168..=184,
        ));

    // 3. Shard: independent CDs (Liquid Ice leaves Liquid Fire at 0s CD).
    s.hero(jak).shard().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(jak).cast_on(Ab::LIQUID_ICE, foe).until_cast();
    s.hero(jak).hold();
    s.advance(300.ms());
    s.observe(jak)
        .ability(Ab::LIQUID_FIRE)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::LIQUID_ICE_DEBUFF)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R4 Liquid Ice -30% MS slow on Sven+Manta (325*(1.06-0.30)=247)",
        fx(245)..=fx(249),
    ));
    s.advance(5.2.s());

    // 4. L15R (+175 attack range) + Dragon Lance (+140) -> casts Liquid Fire at 700u without walking!
    //    L25L (+3.5% max HP): 48 + 3.5% * 1880 (65.8) = 113.8 DPS * 5s * 0.7175 = 408..410!
    //    Kaya backpacked right after impact confirms dynamic (not snapshotted) burn!
    s.hero(jak)
        .talent(TalentSlot::of::<3>()) // L15R +175 attack range
        .talent(TalentSlot::of::<6>()) // L25L +3.5% max HP on Liquid Fire & Ice
        .item(ItemId::DRAGON_LANCE)
        .item(ItemId::KAYA)
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(700)).refresh_hero(true, true);
    s.advance(100.ms());
    let ml25 = s.checkpoint();
    s.hero(jak).cast_on(Ab::LIQUID_FIRE, foe).until_cast();
    s.hero(jak).hold();
    s.observe(jak).pos.assert_eq(ARENA_WEST);
    s.advance(750.ms()); // after impact (700/1100 = 0.64s) -> backpack Kaya!
    s.hero(jak).backpack(ItemId::KAYA, 0);
    s.advance(5.4.s());
    s.observe_damage_since(ml25, foe)
        .by_ability(Ab::LIQUID_FIRE)
        .assert_in(Interval::data(
            "L25L R4 Liquid Fire 5s burn w/ Kaya backpacked (410 dyn vs 442 snap)",
            402..=420,
        ));

    // 5. Basic dispel (Manta) removes Liquid Fire burn!
    s.hero(jak).refresh_hero(true, true);
    s.hero(foe).at(arena_east(350)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(jak).cast_on(Ab::LIQUID_FIRE, foe).until_cast();
    s.hero(jak).hold();
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::LIQUID_FIRE_BURN)
        .assert_true();
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(Ef::LIQUID_FIRE_BURN)
        .assert_false();
}

#[test]
fn liquid_ice_bonus_instance_procs_on_items_and_basic_dispel() {
    // Liquid Ice `bonus_instance_damage_from_other_abilities` (R4 = 32 Magical -> 23 on 28.25% MR Sven):
    // 1. Procs once (+23..24) when Jakiro uses Dagon on the afflicted target (inside a 150ms window).
    // 2. Basic dispel (Manta) clears Liquid Ice debuff.
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(18)
            .skills(&[(Ab::LIQUID_FIRE, 4)])
            .shard()
            .item(ItemId::DAGON),
        Seat::dire(HeroId::SVEN)
            .east(320)
            .item(ItemId::MANTA)
            .item(ItemId::HEART), // 28.25% MR (0.7175 -> 32*0.7175 = 23)
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(jak).cast_on(Ab::LIQUID_ICE, foe).until_cast();
    s.hero(jak).hold();
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::LIQUID_ICE_DEBUFF)
        .assert_true();

    // Dagon triggers 1 bonus instance (+23..24).
    let md = s.checkpoint();
    s.hero(jak).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(md, foe)
        .by_ability(Ab::LIQUID_ICE)
        .assert_in(Interval::data(
            "Liquid Ice bonus instance on Dagon (32*0.7175=23)",
            21..=26,
        ));

    // Basic dispel (Manta) removes Liquid Ice debuff!
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(Ef::LIQUID_ICE_DEBUFF)
        .assert_false();
}

/// Dota starts Liquid Ice's cooldown when the empowered attack is released.
#[test]
fn dotaoss_bug_liquid_ice_waits_for_attack_windup_before_cooldown() {
    let (mut s, [jakiro, sven]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(18)
            .learn(Ab::LIQUID_FIRE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.observe(jakiro).ability(Ab::LIQUID_ICE).level.assert_eq(4);
    s.hero(jakiro).cast_on(Ab::LIQUID_ICE, sven);
    // Both sides are still winding up here; live lets the attack go around 500 ms after the order,
    // the wait before its first swing included.
    s.advance(300.ms());
    s.observe(jakiro)
        .ability(Ab::LIQUID_ICE)
        .cooldown
        .assert_eq(0.ms());
    s.advance(300.ms());
    s.observe(jakiro)
        .ability(Ab::LIQUID_ICE)
        .cooldown
        .assert_in(Interval::data(
            "The cooldown runs once the attack is released",
            1.ms()..=20.s(),
        ));
}

#[test]
fn liquid_ice_does_not_deal_periodic_base_damage_without_l25l() {
    // Live Dota 7.42a (`build 7029`): Without L25L (+3.5% max HP), R4 Liquid Ice deals 72 dmg on
    // impact/proc and ZERO (0) periodic damage over the remaining 5s duration.
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(20)
            .skills(&[(Ab::LIQUID_FIRE, 4)])
            .shard(),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART), // 27% MR (0.73), 325 MS
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(jak).cast_on(Ab::LIQUID_ICE, foe).until_cast();
    s.hero(jak).hold();
    s.advance(600.ms());
    // In-test control: Liquid Ice debuff and -30% MS slow are active in both engines.
    s.observe(foe)
        .has_effect(Ef::LIQUID_ICE_DEBUFF)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R4 Liquid Ice -30% slow on Sven (325*0.70=227.5)",
        fx(226)..=fx(229),
    ));

    // After impact (+0.6s .. +5.8s), live Dota deals ZERO periodic Liquid Ice damage!
    let m_post = s.checkpoint();
    s.advance(5.2.s());
    s.observe(foe)
        .has_effect(Ef::LIQUID_ICE_DEBUFF)
        .assert_false();
    s.observe_damage_since(m_post, foe)
        .by_ability(Ab::LIQUID_ICE)
        .assert_eq(0);
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::LIQUID_ICE)
        .assert_in(Interval::data(
            "R4 bare Liquid Ice total (live 72)",
            66..=78,
        ));
}

#[test]
fn liquid_ice_l25l_pct_health_damage_is_per_second_not_per_tick() {
    // Live Dota 7.42a (`build 7029`): L25L (+3.5% max HP) on R4 Liquid Ice ticks 1.75% max HP per
    // 0.5s beat (= 3.5% max HP/s = 10 beats * 20 = 200 on 1500-HP Pudge + 72 on hit = 272 total).
    let (mut s, [jak, foe, ctrl_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(25)
            .skills(&[(Ab::LIQUID_FIRE, 4)])
            .talent(TalentSlot::of::<6>()) // L25L +3.5% max HP on Liquid Fire & Ice
            .shard(),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::HEART), // 1500 HP, 27% MR (0.73)
        Seat::dire(HeroId::SVEN).east(-350).item(ItemId::HEART), // 1460 HP, 27% MR (0.73) — L25L Liquid Fire positive control
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Positive control: L25L talent IS active and scales Liquid Fire identically in both engines!
    // (48 + 3.5%*1460 = 99.1 DPS * 5s * 0.73 = 362..370)
    let m_ctrl = s.checkpoint();
    s.hero(jak).cast_on(Ab::LIQUID_FIRE, ctrl_foe).until_cast();
    s.hero(jak).hold();

    // L25L Liquid Ice on 1500-HP Pudge: 72 hit + 10 * (1.75%*1500*0.73 = 20) = 272 total!
    s.advance(200.ms());
    let m_ice = s.checkpoint();
    s.hero(jak).cast_on(Ab::LIQUID_ICE, foe).until_cast();
    s.hero(jak).hold();
    // Long enough for both 5s burns to finish whatever the turn and projectile time (at 5.8s live
    // sometimes still missed the last beat of each: 333 and 252).
    s.advance(6.8.s());

    s.observe_damage_since(m_ctrl, ctrl_foe)
        .by_ability(Ab::LIQUID_FIRE)
        .assert_in(Interval::data(
            "Positive control: L25L R4 Liquid Fire 5s burn on 1460-HP Sven (unpinned)",
            360..=370,
        ));
    s.observe_damage_since(m_ice, foe)
        .by_ability(Ab::LIQUID_ICE)
        .assert_in(Interval::data(
            "L25L R4 Liquid Ice 5s total on 1500-HP Pudge (72 hit + 200 DoT = 272)",
            258..=286,
        ));
}

// =============================================================================
// Section E: Macropyre (R)
// =============================================================================

#[test]
fn macropyre_ranks_linger_l20l_scepter_pure_bkb_ice_edges_refresher_kaya_and_death() {
    // Cast NORTH from (400, -150) to (400, 150) so lateral offsets lie along the open X-axis!
    // R1..R3: CD 90/80/70, damage 100/140/180 (+25 L20L = 205 DPS = 102.5/beat), 0.5s beat, 1s linger,
    // undispellable by Manta, Scepter converts to Pure piercing BKB + -60% ice-edge slow,
    // Kaya dynamic, Refresher overlapping zones do NOT stack, persists after Jakiro's death!
    let (mut s, [jak, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .offset(400, -150)
            .level(20)
            .skills(&[(Ab::MACROPYRE, 1)]),
        Seat::dire(HeroId::SVEN)
            .offset(400, 100) // 250u north on centerline
            .item("item_black_king_bar")
            .item(ItemId::MANTA)
            .item(ItemId::HEART), // 28.25% MR (0.7175)
        Seat::dire(HeroId::PUDGE)
            .offset(695, 100) // 250u north, 295u east: outside 274 bare burn, inside Scepter ice edge & Gleipnir
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Bare R1 Macropyre (100 DPS = 50/beat -> 36 on Sven+Manta; CD 90s; undispellable; 1s linger):
    let m1 = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_offset(400, 150))
        .until_cast();
    s.observe(jak)
        .ability(Ab::MACROPYRE)
        .cooldown
        .assert_in(Interval::data("R1 Macropyre CD 90s", 89.6.s()..=90.s()));
    s.advance(650.ms());
    s.observe(foe).has_effect(Ef::MACROPYRE_BURN).assert_true();
    s.observe(edge_foe)
        .has_effect(Ef::MACROPYRE_BURN)
        .assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MACROPYRE)
        .assert_in(Interval::data(
            "R1 Macropyre 1 beat at +0.65s (50*0.7175=36)",
            33..=40,
        ));

    // Undispellable by Manta!
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::MACROPYRE_BURN).assert_true();

    // Linger: leave Macropyre -> keeps burning for ~1s then expires!
    s.hero(foe).at(arena_offset(-200, 100));
    s.advance(400.ms());
    s.observe(foe).has_effect(Ef::MACROPYRE_BURN).assert_true();
    s.advance(900.ms());
    s.observe(foe).has_effect(Ef::MACROPYRE_BURN).assert_false();

    // Wait out bare R1 Macropyre (10s).
    s.advance(8.6.s());

    // 2. R3 + L20L (+25 DPS = 205 DPS = 102.5/beat) + Scepter (Pure, pierces BKB, -60% ice edge slow) + Gleipnir + Kaya!
    s.hero(jak)
        .learn(Ab::MACROPYRE, 2)
        .talent(TalentSlot::of::<4>()) // L20L +25 Macropyre DPS
        .scepter()
        .item("item_gungir")
        .item(ItemId::KAYA)
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_offset(400, 100))
        .refresh_hero(true, true);
    s.hero(edge_foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let m3 = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_offset(400, 150))
        .until_cast();
    s.observe(jak)
        .ability(Ab::MACROPYRE)
        .cooldown
        .assert_in(Interval::data("R3 Macropyre CD 70s", 69.6.s()..=70.s()));
    s.advance(1.2.s()); // 2 beats of Pure 102.5 * 1.08 = 221 (live 218)!
    s.observe(foe).has_effect(Ef::MACROPYRE_BURN).assert_true();
    s.observe(edge_foe)
        .has_effect(Ef::MACROPYRE_BURN)
        .assert_true();
    s.observe(edge_foe)
        .has_effect(Ef::MACROPYRE_ICE_SLOW)
        .assert_true();
    s.observe(edge_foe).move_speed.assert_in(Interval::data(
        "Scepter Macropyre ice edge -60% slow on Pudge (280*0.40=112)",
        fx(110)..=fx(114),
    ));
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::MACROPYRE)
        .assert_in(Interval::data(
            "Scepter L20L R3 Pure Macropyre + Kaya vs BKB (2 beats ~218..221)",
            210..=230,
        ));

    // Kaya backpack swap dynamically drops beat damage from ~110 to ~103!
    s.hero(jak).backpack(ItemId::KAYA, 0);
    let mk = s.checkpoint();
    s.advance(1.1.s()); // 2 beats * 102.5 = 205..206 (vs 221 if snapshotted)
    s.observe_damage_since(mk, foe)
        .by_ability(Ab::MACROPYRE)
        .assert_in(Interval::data(
            "Macropyre Kaya backpacked mid-burn drops to unamped (2 beats: dotaoss 204 / live 206)",
            204..=206,
        ));

    // Refresher double Macropyre does NOT stack DPS (stays 1x = 2 beats = 205..206, NOT 410)!
    s.hero(jak).refresh_hero(true, true);
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_offset(400, 150))
        .until_cast();
    let mov = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(mov, foe)
        .by_ability(Ab::MACROPYRE)
        .assert_in(Interval::data(
            "Refresher overlapping Macropyres do not stack (1x: dotaoss 204 / live 206)",
            204..=206,
        ));

    // Death persistence: killing Jakiro leaves Macropyre burning!
    let md = s.checkpoint();
    s.hero(foe).hit(jak, 5000, DamageKind::Pure);
    s.advance(1.2.s());
    s.observe(jak).alive.assert_false();
    s.observe_damage_since(md, foe)
        .by_ability(Ab::MACROPYRE)
        .assert_in(Interval::data(
            "Macropyre persists after Jakiro dies: 2 or 3 beats by beat phase (dotaoss 306 / live 206 and 309)",
            204..=309,
        ));
}

#[test]
fn macropyre_snapshots_width_on_cast_not_retroactively_widened_by_gleipnir() {
    // Live Dota 7.42a (`build 7029`): Macropyre snapshots path_width on cast. Equipping Gleipnir
    // (+60 AoE) while Macropyre is active does NOT retroactively burn wid_foe (295u laterally).
    let (mut s, [jak, foe, wid_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .offset(400, -150)
            .level(18)
            .skills(&[(Ab::MACROPYRE, 3)]),
        Seat::dire(HeroId::SVEN)
            .offset(400, 100)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).offset(695, 100).item(ItemId::HEART), // 295u east of centerline
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Cast bare Macropyre -> burns foe (control), misses wid_foe.
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_offset(400, 150))
        .until_cast();
    s.advance(650.ms());
    s.observe(foe).has_effect(Ef::MACROPYRE_BURN).assert_true();
    s.observe(wid_foe)
        .has_effect(Ef::MACROPYRE_BURN)
        .assert_false();

    // Equip Gleipnir AFTER cast -> existing Macropyre MUST NOT widen to burn wid_foe!
    s.hero(jak).item("item_gungir");
    s.advance(500.ms());
    s.observe(wid_foe)
        .has_effect(Ef::MACROPYRE_BURN)
        .assert_false();

    // Positive control: a NEW Macropyre cast WITH Gleipnir equipped DOES burn wid_foe in both engines!
    s.hero(jak).refresh_hero(true, true);
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_offset(400, 150))
        .until_cast();
    s.advance(800.ms());
    s.observe(wid_foe)
        .has_effect(Ef::MACROPYRE_BURN)
        .assert_true();
}

#[test]
fn macropyre_scepter_ice_edge_slow_pierces_bkb() {
    // Symmetric test at y=100 (250u north of Jakiro at (400,-150)):
    // p_ctrl at (685, 100) (285u east, no BKB) vs p_bkb at (115, 100) (285u west, BKB active).
    // Both live Dota 7.42a (`build 7029`) and dotaoss apply Scepter Macropyre ice-edge -60% slow
    // through BKB: Pudge 280 -> 112 MS, BKB Lion 290 -> 116 MS.
    let (mut s, [jak, p_ctrl, p_bkb]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .offset(400, -150)
            .level(18)
            .skills(&[(Ab::MACROPYRE, 3)])
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .offset(685, 100) // 285u east: inside ice edge (250+20+50=320)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(115, 100) // 285u west: exact symmetric mirror, with BKB
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(p_bkb).use_item("item_black_king_bar").until_cast();
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_offset(400, 150))
        .until_cast();
    s.advance(1.0.s());

    s.observe(p_ctrl)
        .has_effect(Ef::MACROPYRE_ICE_SLOW)
        .assert_true();
    s.observe(p_ctrl).move_speed.assert_in(Interval::data(
        "Non-BKB hero at 285u slowed -60% by Scepter ice edge (280*0.4=112)",
        fx(110)..=fx(114),
    ));

    s.observe(p_bkb)
        .has_effect(Ef::MACROPYRE_ICE_SLOW)
        .assert_true();
    s.observe(p_bkb).move_speed.assert_in(Interval::data(
        "BKB hero at symmetric 285u slowed -60% by Scepter ice edge (290*0.4=116)",
        fx(114)..=fx(118),
    ));
}

// Preserved legacy coverage (originally located in jakiro.rs).
#[test]
fn liquid_courage_alternates_faster_and_slower_after_four_hundred_damage() {
    let (mut s, [brew, axe]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(12)
            .item(ItemId::DAGON_5),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(brew).move_speed.assert_eq(fx(310));
    s.hero(axe).use_item_on(ItemId::DAGON_5, brew).until_cast();
    s.advance(100.ms());
    s.observe(brew).move_speed.assert_eq(fx(403));
    s.advance(1.1.s());
    s.observe(brew).move_speed.assert_eq(fx(279));
    s.advance(1.0.s());
    s.observe(brew).move_speed.assert_eq(fx(403));
}

#[test]
#[ignore = "pv3 RED: the ice wave of Dual Breath is too slow: it reaches a target 750 away 11 ticks after the cast on live, 15 in dotaoss"]
fn dual_breath_ice_reaches_750_units_within_13_ticks_of_the_cast() {
    let (mut s, [jakiro, near, far]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(7).learn(Ab::DUAL_BREATH, 4),
        Seat::dire(HeroId::PUDGE).east(250),
        Seat::dire(HeroId::PUDGE).east(750),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(jakiro)
        .cast_on(Ab::DUAL_BREATH, arena_east(300))
        .until_cast();
    s.advance(433.ms());
    // Control: it has passed the one 250 away.
    s.observe(near)
        .has_effect(Ef::DUAL_BREATH_SLOW)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::DUAL_BREATH_SLOW)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Dual Breath casts immediately at 1800u without walking into its 850u cast range (live: walks east with ability_cd 0 at +0.6s; dotaoss: casts at x=0 with cd > 0)"]
fn dual_breath_walks_into_850_cast_range_before_casting() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(7)
            .skills(&[(Ab::DUAL_BREATH, 4)]),
        Seat::dire(HeroId::AXE).east(1800).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: casting within 850u goes off immediately without walking.
    s.hero(jak)
        .cast_on(Ab::DUAL_BREATH, arena_east(700))
        .until_cast();
    s.observe(jak).pos.assert_within(
        ARENA_WEST,
        Interval::data("within 850u casts without walking", fx(0)..=fx(20)),
    );
    s.observe(jak)
        .ability(Ab::DUAL_BREATH)
        .cooldown
        .assert_in(Interval::data(
            "Dual Breath R4 cooldown after immediate cast",
            8.0.s()..=9.1.s(),
        ));

    // Ordering Dual Breath at 1800u must walk into 850u range first.
    s.hero(jak).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(jak).cast_on(Ab::DUAL_BREATH, arena_east(1800));
    s.advance(700.ms());
    s.observe(jak)
        .ability(Ab::DUAL_BREATH)
        .cooldown
        .assert_eq(0.ms());
    s.observe(jak).pos.assert_outside(ARENA_WEST, fx(120));
    let _ = foe;
}

#[test]
#[ignore = "pv3 RED: Ice Path casts immediately at 1800u without walking into its 1100u cast range (live: walks east with ability_cd 0 at +0.8s; dotaoss: casts immediately)"]
fn ice_path_walks_into_1100_cast_range_before_casting() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(7)
            .skills(&[(Ab::ICE_PATH, 4)]),
        Seat::dire(HeroId::AXE).east(1800).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: within 1100u casts immediately.
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(900))
        .until_cast();
    s.observe(jak).pos.assert_within(
        ARENA_WEST,
        Interval::data("within 1100u casts without walking", fx(0)..=fx(20)),
    );
    s.observe(jak)
        .ability(Ab::ICE_PATH)
        .cooldown
        .assert_in(Interval::data(
            "Ice Path R4 cooldown after immediate cast",
            10.0.s()..=12.1.s(),
        ));

    // Ordering Ice Path at 1800u must walk into 1100u range first.
    s.hero(jak).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(jak).cast_on(Ab::ICE_PATH, arena_east(1800));
    s.advance(800.ms());
    s.observe(jak)
        .ability(Ab::ICE_PATH)
        .cooldown
        .assert_eq(0.ms());
    s.observe(jak).pos.assert_outside(ARENA_WEST, fx(120));
    let _ = foe;
}

#[test]
#[ignore = "pv3 RED: Macropyre casts immediately at 1800u without walking into its 1400u cast range (live: walks east with ability_cd 0 at +0.8s; dotaoss: casts immediately)"]
fn macropyre_walks_into_1400_cast_range_before_casting() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(18)
            .skills(&[(Ab::MACROPYRE, 3)]),
        Seat::dire(HeroId::AXE).east(1800).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: within 1400u casts immediately.
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_east(1200))
        .until_cast();
    s.observe(jak).pos.assert_within(
        ARENA_WEST,
        Interval::data("within 1400u casts without walking", fx(0)..=fx(20)),
    );
    s.observe(jak)
        .ability(Ab::MACROPYRE)
        .cooldown
        .assert_in(Interval::data(
            "Macropyre R3 cooldown after immediate cast",
            68.0.s()..=70.5.s(),
        ));

    // Ordering Macropyre at 1800u must walk into 1400u range first.
    s.hero(jak).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(jak).cast_on(Ab::MACROPYRE, arena_east(1800));
    s.advance(800.ms());
    s.observe(jak)
        .ability(Ab::MACROPYRE)
        .cooldown
        .assert_eq(0.ms());
    s.observe(jak).pos.assert_outside(ARENA_WEST, fx(120));
    let _ = foe;
}

#[test]
#[ignore = "pv3 RED: Gleipnir widens Macropyre half-width by +60 instead of total width +60 (same half-width-before-AoE bug affects Jakiro, Kunkka, and Ember Spirit; live misses y=315 with 0 dmg, dotaoss burns y=315)"]
fn macropyre_gleipnir_adds_60_to_total_width_not_half_width() {
    // Macropyre path_width is 500; Gleipnir (+60 AoE) widens total width to 560 (half-width 280).
    // Note: the same half-width-before-AoE pattern exists in Jakiro, Kunkka, and Ember Spirit.
    // With 24u hero hull: y=295 is inside (<= 304) and burns; y=315 is outside (> 304) and takes 0.
    let (mut s, [jak, in_foe, out_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(18)
            .skills(&[(Ab::MACROPYRE, 3)])
            .item("item_gungir"),
        Seat::dire(HeroId::AXE).offset(500, 295).item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(500, -315)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_east(800))
        .until_cast();
    s.advance(1.6.s());
    // Control: lateral 295u is inside the 560-wide widened Macropyre.
    s.observe_damage_since(m, in_foe)
        .by_ability(Ab::MACROPYRE)
        .assert_in(Interval::data(
            "y=295 burns inside 560-wide Macropyre",
            150..=450,
        ));
    // Lateral 315u is outside half-width 280 + 24 hull = 304.
    s.observe_damage_since(m, out_foe)
        .by_ability(Ab::MACROPYRE)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Macropyre L20L (+25 DPS = 102.5/beat) truncates 0.5 damage per 0.5s beat (live: 1025..1030 Pure over 5s; dotaoss: 1020)"]
fn macropyre_l20l_keeps_half_point_per_beat_without_truncating() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(20)
            .skills(&[(Ab::MACROPYRE, 3)])
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(20)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: bare R3 Scepter Macropyre (180 DPS = 90/beat) deals exact 900 Pure over 10 beats.
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_east(350))
        .until_cast();
    s.advance(550.ms());
    let m0 = s.checkpoint();
    s.advance(5.0.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::MACROPYRE)
        .assert_in(Interval::data(
            "bare R3 Scepter Macropyre 10 beats = 900 Pure",
            900..=900,
        ));

    // Wait for first Macropyre + linger to end, learn L20L (+25 DPS -> 205 DPS = 102.5/beat).
    s.advance(18.s());
    s.hero(jak)
        .talent("special_bonus_unique_jakiro_7")
        .refresh_hero(true, true);
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_east(350))
        .until_cast();
    s.advance(550.ms());
    let m1 = s.checkpoint();
    s.advance(5.0.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MACROPYRE)
        .assert_in(Interval::data(
            "L20L R3 Scepter Macropyre 10 beats = 1025..1030 Pure",
            1025..=1030,
        ));
}

#[test]
#[ignore = "pv3 RED: Liquid Fire L25L (+3.5% max HP) truncates fractional per-beat burn (live: 370 on 1460-HP Sven; dotaoss: 360)"]
fn liquid_fire_l25l_pct_health_burn_keeps_fractional_damage() {
    let (mut s, [jak, base_foe, pct_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(25)
            .skills(&[(Ab::LIQUID_FIRE, 4)]),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(350, 300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: bare R4 Liquid Fire (48 DPS * 5s * 0.73 = ~175) matches both engines.
    let m0 = s.checkpoint();
    s.hero(jak).cast_on(Ab::LIQUID_FIRE, base_foe).until_cast();
    s.advance(6.2.s());
    s.observe_damage_since(m0, base_foe)
        .by_ability(Ab::LIQUID_FIRE)
        .assert_in(Interval::data(
            "bare R4 Liquid Fire 5s burn on 1460-HP Sven",
            168..=182,
        ));

    // L25L (+3.5% max HP/s) on 1460-HP Sven: live keeps fractional per-beat damage (370),
    // whereas dotaoss double-truncates each beat down to 360.
    s.hero(jak)
        .talent("special_bonus_unique_jakiro_3")
        .refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(jak).cast_on(Ab::LIQUID_FIRE, pct_foe).until_cast();
    s.advance(6.2.s());
    s.observe_damage_since(m1, pct_foe)
        .by_ability(Ab::LIQUID_FIRE)
        .assert_in(Interval::data(
            "L25L R4 Liquid Fire 5s burn on 1460-HP Sven (live 370 vs dotaoss 360)",
            366..=374,
        ));
}

#[test]
#[ignore = "pv3 RED: Jakiro Manta illusions do not inherit Double Trouble (live: reduced attack dmg and 2nd head launches; dotaoss: skips Double Trouble on illusions)"]
fn jakiro_manta_illusions_inherit_double_trouble_second_attack() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(15).item("item_manta"),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Jakiro's own Double Trouble reduces hero attack damage stat (live & dotaoss ~74).
    s.observe(jak).attack_damage.assert_in(Interval::data(
        "L15 Jakiro + Manta attack damage with Double Trouble reduction",
        70..=78,
    ));

    // Spawn Manta illusions and move hero away so only one illusion attacks.
    s.hero(jak).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(jak, 0);
    let ill1 = s.illusion(jak, 1);
    s.hero(jak).at(arena_east(-400)).hold();
    s.unit(ill1).at(arena_offset(-400, 200)).hold();
    s.unit(ill0).at(arena_east(50)).hold();
    s.advance(100.ms());

    // Illusion inherits Double Trouble attack damage reduction (~74, not unreduced ~106).
    s.observe(ill0).attack_damage.assert_in(Interval::data(
        "Jakiro Manta illusion attack damage inherits Double Trouble reduction",
        70..=78,
    ));
    let _ = foe;
}

#[test]
fn dual_breath_fire_wave_still_launches_when_jakiro_dies_during_delay() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(10)
            .skills(&[(Ab::DUAL_BREATH, 4)]),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::DUAL_BREATH, arena_east(400))
        .until_cast();
    // Kill Jakiro during the 0.2s fire_delay after ice wave launches.
    s.advance(50.ms());
    s.hero(foe).hit(jak, 5000, DamageKind::Pure);
    s.advance(1.5.s());

    s.observe(jak).alive.assert_false();
    s.observe(foe)
        .has_effect(Ef::DUAL_BREATH_BURN)
        .assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DUAL_BREATH)
        .assert_in(Interval::data(
            "Dual Breath fire wave burns after Jakiro dies",
            55..=140,
        ));
}

#[test]
fn jakiro_aether_lens_extends_dual_breath_and_ice_path_reach() {
    let (mut s, [jak, db_foe, ip_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(18)
            .skills(&[(Ab::DUAL_BREATH, 4), (Ab::ICE_PATH, 4)])
            .item("item_aether_lens"),
        Seat::dire(HeroId::AXE).east(950).item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(1200, 300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(jak)
        .cast_on(Ab::DUAL_BREATH, arena_east(950))
        .until_cast();
    s.advance(1.3.s());
    s.observe(db_foe)
        .has_effect(Ef::DUAL_BREATH_BURN)
        .assert_true();

    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_offset(1200, 300))
        .until_cast();
    s.advance(1.0.s());
    s.observe(ip_foe).stunned.assert_true();
}

mod dotaoss_only {
    use dotaoss_proto::{AbilityId as Ab, HeroId};
    use dotaoss_scenarios::Build as _;
    use dotaoss_testkit::{DurationExt, Seat, TestServer};

    #[test]
    #[ignore = "pv3 RED: Jakiro's Dual Breath, Ice Path, and Macropyre report told reach 0 (live: 850/1100/1400 bare and 1900/1300/1600 with L25R + Aether Lens; dotaoss: 0/0/0)"]
    fn jakiro_point_spells_tell_their_cast_ranges_and_bonuses() {
        let (mut s, [jak, _]) = TestServer::arena([
            Seat::rad(HeroId::JAKIRO).level(25).skills(&[
                (Ab::DUAL_BREATH, 4),
                (Ab::ICE_PATH, 4),
                (Ab::MACROPYRE, 3),
            ]),
            Seat::dire(HeroId::AXE).east(1500),
        ])
        .passive()
        .with_spectator()
        .build();
        let reaches = |s: &TestServer| {
            let v = s.view(jak);
            (
                v.ability(Ab::DUAL_BREATH).range(),
                v.ability(Ab::ICE_PATH).range(),
                v.ability(Ab::MACROPYRE).range(),
            )
        };
        assert_eq!(reaches(&s), (Some(850), Some(1100), Some(1400)));
        s.hero(jak)
            .talent("special_bonus_unique_jakiro_2")
            .item("item_aether_lens");
        s.advance(100.ms());
        assert_eq!(reaches(&s), (Some(1900), Some(1300), Some(1600)));
    }

    #[test]
    #[ignore = "pv3 RED: Liquid Fire and Liquid Ice told reach ignores attack-range bonuses (live: 600 bare, 905 = 600 + 175 L15R + 130 Dragon Lance; Aether Lens adds 0; dotaoss: 600)"]
    fn jakiro_liquid_orbs_tell_their_attack_and_cast_range_bonuses() {
        // Liquid Ice is linked to Liquid Fire (`linked: "jakiro_liquid_fire"`), so learning
        // Liquid Fire to rank 4 levels both to rank 4 without a duplicate BadCheat upgrade.
        let (mut s, [jak, _]) = TestServer::arena([
            Seat::rad(HeroId::JAKIRO)
                .level(15)
                .skills(&[(Ab::LIQUID_FIRE, 4)]),
            Seat::dire(HeroId::AXE).east(1500),
        ])
        .passive()
        .with_spectator()
        .build();
        assert_eq!(s.view(jak).ability(Ab::LIQUID_FIRE).range(), Some(600));
        assert_eq!(s.view(jak).ability(Ab::LIQUID_ICE).range(), Some(600));
        // Live Dota 7029: 600 base + 175 L15R + 130 Dragon Lance = 905 (Aether Lens adds 0).
        s.hero(jak)
            .talent("special_bonus_attack_range_175")
            .item("item_dragon_lance")
            .item("item_aether_lens");
        s.advance(100.ms());
        assert_eq!(s.view(jak).ability(Ab::LIQUID_FIRE).range(), Some(905));
        assert_eq!(s.view(jak).ability(Ab::LIQUID_ICE).range(), Some(905));
    }
}

/// Live 7029: Jakiro Dual Breath burn (`5.0s`) ignores Status Resistance
/// (`jakiro/definition.rs` omits `.with_fixed_duration()`).
#[test]
#[ignore = "pv3 RED: R4-071 Jakiro Dual Breath burn duration is shortened by Status Resistance (jakiro/definition.rs)"]
fn dual_breath_burn_ignores_status_resistance() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(7).learn(Ab::DUAL_BREATH, 4),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(jak)
        .cast_on(Ab::DUAL_BREATH, arena_east(350))
        .until_effect(foe, Ef::DUAL_BREATH_BURN);
    // 5.0s fixed duration: at +4.55s (> 4.20s SR-cut), Dual Breath burn must still be active!
    s.advance(4.55.s());
    s.observe(foe)
        .has_effect(Ef::DUAL_BREATH_BURN)
        .assert_true();
}

/// Live 7029: Jakiro Liquid Fire burn (`5.0s`) ignores Status Resistance
/// (`jakiro/definition.rs` omits `.with_fixed_duration()`).
#[test]
#[ignore = "pv3 RED: R4-072 Jakiro Liquid Fire burn duration is shortened by Status Resistance (jakiro/definition.rs)"]
fn liquid_fire_burn_ignores_status_resistance() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(7).learn(Ab::LIQUID_FIRE, 4),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(jak)
        .cast_on(Ab::LIQUID_FIRE, foe)
        .until_effect(foe, Ef::LIQUID_FIRE_BURN);
    s.hero(jak).hold();
    // 5.0s fixed duration: at +4.55s (> 4.20s SR-cut), Liquid Fire burn must still be active!
    s.advance(4.55.s());
    s.observe(foe)
        .has_effect(Ef::LIQUID_FIRE_BURN)
        .assert_true();
}

/// Live 7029: Jakiro Liquid Ice debuff (`5.0s`) ignores Status Resistance
/// (`jakiro/definition.rs` omits `.with_fixed_duration()`).
#[test]
#[ignore = "pv3 RED: R4-073 Jakiro Liquid Ice debuff duration is shortened by Status Resistance (jakiro/definition.rs)"]
fn liquid_ice_debuff_ignores_status_resistance() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(7)
            .learn(Ab::LIQUID_FIRE, 4)
            .shard(),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(jak)
        .cast_on(Ab::LIQUID_ICE, foe)
        .until_effect(foe, Ef::LIQUID_ICE_DEBUFF);
    s.hero(jak).hold();
    // 5.0s fixed duration: at +4.55s (> 4.20s SR-cut), Liquid Ice debuff must still be active!
    s.advance(4.55.s());
    s.observe(foe)
        .has_effect(Ef::LIQUID_ICE_DEBUFF)
        .assert_true();
}

/// Live 7029: Jakiro Macropyre linger burn (`1.0s`) ignores Status Resistance
/// (`jakiro/definition.rs` omits `.with_fixed_duration()`).
#[test]
#[ignore = "pv3 RED: R4-074 Jakiro Macropyre linger burn duration is shortened by Status Resistance (jakiro/definition.rs)"]
fn macropyre_burn_ignores_status_resistance() {
    let (mut s, [jak, foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(18).learn(Ab::MACROPYRE, 3),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(350)
            .level(10)
            .learn(Ab::BULLDOZE, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    // Bulldoze R4 grants 70% Status Resistance: SR-shortened 1.0s linger ends at 0.30s,
    // whereas live 7029 ignores SR and keeps Macropyre burn active for the full 1.00s!
    s.hero(foe).cast(Ab::BULLDOZE).until_cast();
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_east(350))
        .until_effect(foe, Ef::MACROPYRE_BURN);
    // Immediately move Spirit Breaker north out of Macropyre so only the 1.0s linger burn runs.
    s.hero(foe).at(arena_offset(350, 900)).hold();
    // 1.0s fixed linger: at +0.70s (>> 0.30s SR-cut, with 0.30s margin before 1.0s expiry), active!
    s.advance(700.ms());
    s.observe(foe).has_effect(Ef::MACROPYRE_BURN).assert_true();
}
