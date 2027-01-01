//! Maledict (`witch_doctor_maledict`), Shard Voodoo Switcheroo (`witch_doctor_voodoo_switcheroo`),
//! and Death Ward (`witch_doctor_death_ward`, Dota 7.42a build 7029).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, CreepTier, DamageKind as Dk, EffectId as Ef, HeroId, ItemId,
    TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east, arena_offset,
};

#[test]
fn maledict_ranks_burst_undispellable_ignores_status_resist_gleipnir_and_l15l_l20r_spread() {
    // Maledict ranks 1-4:
    //   DPS 18/22/26/30 (0.5s ticks), burst 16/24/32/40% lost HP every 4s (3 bursts base / 4 with L15L +4s)
    //   CD 30/26/22/18s, mana 105/110/115/120, 200 radius (+60 Gleipnir = 260)
    //   undispellable by Strong Dispel (LC Press The Attack), ignores target Status Resistance (S&Y 16%),
    //   L20R spreads 75% burst damage via disjointable projectile within 800u without applying Maledict.
    let (mut s, [wd, foe, foe2, lc]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .learn(Ab::MALEDICT, 4)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<5>())
            .item("item_dagon_2"),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(15)
            .item("item_sange_and_yasha"),
        Seat::dire(HeroId::SVEN).east(720).level(15),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .offset(100, -280)
            .level(7)
            .learn(Ab::PRESS_THE_ATTACK, 4),
    ])
    .passive()
    .build();

    // 0. Bare Maledict 200u radius misses Axe at 245u from cast point (200 + 24 = 224 < 245)!
    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(55))
        .until_cast();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::MALEDICT).assert_false();

    // 1. Cast R4 Maledict (120 mana, 18s CD): undispellable by Strong Dispel (LC PTA); LC at (100, -280) is outside 200u AoE!
    s.hero(wd).refresh();
    s.advance(100.ms());
    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(300))
        .until_effect(foe, Ef::MALEDICT);
    s.observe(lc).has_effect(Ef::MALEDICT).assert_false();
    s.observe(wd)
        .ability(Ab::MALEDICT)
        .cooldown
        .assert_in(Interval::data("R4 Maledict 18s CD", 17.5.s()..=18.s()));
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, foe).until_cast();
    s.advance(3.2.s());
    s.observe(foe).has_effect(Ef::MALEDICT).assert_true();

    // Drop Axe HP with Dagon 2 right before the 4.0s burst (~350 dmg, so Axe has a crisp >300 HP deficit
    // even with PTA regen!) -> 1st burst deals heavy Maledict dmg + L20R spread damages Sven (no Maledict debuff)!
    let m_burst = s.checkpoint();
    s.hero(wd).use_item_on(ItemId::DAGON_2, foe).until_cast();
    s.advance(1.3.s());
    s.observe_damage_since(m_burst, foe)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "R4 Maledict 1st 40% lost-HP burst + DoT after Dagon 2 right before 4.0s (~90..150)",
            80..=165,
        ));
    s.observe_damage_since(m_burst, foe2)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "L20R Maledict spread projectile damages Sven at 420u away (dotaoss ~75..live 120; RED maledict_l20r_spread_burst_damage_matches_live_7029)",
            68..=125,
        ));
    s.observe(foe2).has_effect(Ef::MALEDICT).assert_false();

    // L15L (+4s -> 16s total) AND ignores Axe's 16% S&Y Status Resistance (16 * 0.84 = 13.44s):
    // Still active at ~14.5s (past 13.44s!), expired by ~17s!
    s.advance(9.7.s());
    s.observe(foe).has_effect(Ef::MALEDICT).assert_true();
    s.advance(2.5.s());
    s.observe(foe).has_effect(Ef::MALEDICT).assert_false();

    // 2. Gleipnir (+60 AoE -> 260u radius): now casting at the SAME 245u-offset point (`east(55)`) HITS Axe!
    s.hero(wd).item("item_gungir").refresh();
    s.advance(100.ms());
    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(55))
        .until_effect(foe, Ef::MALEDICT);
    s.observe(foe).has_effect(Ef::MALEDICT).assert_true();
}

#[test]
fn maledict_l20r_spread_projectile_is_disjointable_by_blink() {
    // L20R Maledict spread launches a 1200-speed disjointable tracking projectile at enemies within 800u.
    // Two enemies at 650u from Axe (`foe_blink` with Blink Dagger, `foe_stay` stationary control):
    // 650 / 1200 = 0.54s flight time -> blinking `foe_blink` 0.2s after the 4.0s burst disjoints the
    // projectile (0 damage), while `foe_stay` takes the full 75% spread damage!
    let (mut s, [wd, axe, foe_blink, foe_stay]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .learn(Ab::MALEDICT, 4)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<5>())
            .item("item_dagon_2"),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(15)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LICH)
            .east(850)
            .level(15)
            .item("item_blink"),
        Seat::dire(HeroId::LION).east(-450).level(15),
    ])
    .passive()
    .build();

    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(200))
        .until_effect(axe, Ef::MALEDICT);
    s.observe(foe_blink).has_effect(Ef::MALEDICT).assert_false();
    s.observe(foe_stay).has_effect(Ef::MALEDICT).assert_false();

    // Burst Axe right before 4.0s (at t=3.5s) -> burst fires at t=4.0s -> spread flies 0.54s (t=4.0..4.54s).
    s.advance(3.5.s());
    let m_spread = s.checkpoint();
    s.hero(wd).use_item_on(ItemId::DAGON_2, axe).until_cast();
    s.advance(700.ms());
    // At t=4.2s (~0.2s into 0.54s projectile flight), Lich Blinks away to disjoint!
    s.hero(foe_blink)
        .use_item_on("item_blink", arena_offset(850, 900))
        .until_cast();
    s.advance(1.s());

    // Disjointed target takes 0 Maledict spread damage; stationary control at identical 650u distance takes spread
    // (dotaoss ~70 vs live 121; pinned by RED maledict_l20r_spread_burst_damage_matches_live_7029).
    s.observe_damage_since(m_spread, foe_blink)
        .by_ability(Ab::MALEDICT)
        .assert_eq(0);
    s.observe_damage_since(m_spread, foe_stay)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "Stationary Lion at 650u takes L20R Maledict spread burst (dotaoss ~70..live 121; RED maledict_l20r_spread_burst_damage_matches_live_7029)",
            65..=126,
        ));
}

#[test]
fn maledict_l20r_spread_burst_damage_matches_live_7029() {
    // R4 Maledict (30 DPS, 40% burst) + L20R spread on L15 Axe (1440 HP, 30.05% MR) hit by Dagon 2
    // at t=3.5s, with stationary L15 Lion (33.5% MR) at 650u:
    // - Control: Axe takes the burst + DoT (~115 + ~35: live 150 / dotaoss 145), and Lion has no Maledict debuff.
    // - RED: dotaoss deals 75% of pre-burst raw (80 on Lion), whereas live Dota 7029 re-reads post-burst
    //   lost HP (~534) at 100% (534 * 0.40 * 0.665 = 142 — exceeding Axe's own 115 burst!).
    //   NOTE: Live contradicts KV `spread_pct=75` & tooltip ("75% of the burst damage") but never itself: every spread
    //   (142 here, 120 and 121 in the ranks and blink tests) is 100% of post-burst lost HP * 40%, so live wins.
    let (mut s, [wd, axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .learn(Ab::MALEDICT, 4)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<5>())
            .item("item_dagon_2"),
        Seat::dire(HeroId::AXE).east(200).level(15),
        Seat::dire(HeroId::LION).east(-450).level(15),
    ])
    .passive()
    .build();

    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(200))
        .until_effect(axe, Ef::MALEDICT);
    s.observe(lion).has_effect(Ef::MALEDICT).assert_false();

    s.advance(3.5.s());
    let m_burst = s.checkpoint();
    s.hero(wd).use_item_on(ItemId::DAGON_2, axe).until_cast();
    s.advance(1.7.s());

    // Control: primary Maledict target Axe takes burst + DoT (live 150 / dotaoss 145, both inside the burst window).
    s.observe_damage_since(m_burst, axe)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "Axe primary R4 Maledict Burst #1 + DoT fired (live 150 / dotaoss 145)",
            142..=158,
        ));
    // RED: Lion takes 142 on live Dota 7029 vs 80 in dotaoss!
    s.observe_damage_since(m_burst, lion)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "L20R Maledict spread deals 142 on live Dota 7029 vs 80 in dotaoss",
            136..=148,
        ));
}

#[test]
fn maledict_kaya_and_sange_backpack_mid_dot_spell_amp() {
    // R4 Maledict (30 DPS on 0.5s ticks + 40% burst at 4.0s) with Kaya & Sange (+10% spell amp):
    // Carried control = 130 in both engines; backpacked right after cast = 112 on live Dota 7029.
    let (mut s, [wd, foe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(15)
            .learn(Ab::MALEDICT, 4)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Kaya & Sange carried for first 4.5s window (130 in both engines).
    let m_carried = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(300))
        .until_effect(foe, Ef::MALEDICT);
    s.advance(4.5.s());
    s.observe_damage_since(m_carried, foe)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "R4 Maledict first 4.5s with Kaya & Sange carried (130 in both)",
            126..=134,
        ));
    s.advance(8.5.s());

    // Backpacked right after Maledict lands -> dynamic 112 on live Dota 7029.
    s.hero(wd).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(300))
        .until_effect(foe, Ef::MALEDICT);
    s.hero(wd).backpack(ItemId::KAYA_AND_SANGE, 0);
    s.advance(4.5.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "R4 Maledict first 4.5s with Kaya & Sange backpacked right after cast (live 112)",
            108..=118,
        ));
}

#[test]
fn death_ward_initial_shot_cadence_fires_immediately_on_spawn() {
    // R1 Death Ward (60 Pure dmg, 0.35s cast point, 0.22s BAT, 1000 proj speed) placed 175u from L15 CM:
    // On live Dota 7029, the ward fires immediately upon spawn at t=0.35s -> 5 shots land by 1.5s (300 Pure dmg),
    // whereas dotaoss waits 0.22s before its first shot -> only 4 shots land by 1.5s (240 Pure dmg)!
    // Steady-state control: the next 1.1s window (5 * 0.22s = 1.10s exact) lands 5 shots = 300 Pure in BOTH engines!
    let (mut s, [wd, cm]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(18)
            .learn(Ab::DEATH_WARD, 1),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(350)
            .level(15)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.advance(200.ms());
    let m_cad = s.checkpoint();
    s.hero(wd).cast_on(Ab::DEATH_WARD, arena_east(175));
    s.advance(1.5.s());
    // RED: 5 shots * 60 = 300 Pure on live Dota 7029 vs 4 shots * 60 = 240 in dotaoss!
    s.observe_damage_since(m_cad, cm).total().assert_eq(300);

    // Control: steady-state cadence over the next 1.1s (= 5 * 0.22s) lands 5 shots = 300 Pure in BOTH engines!
    let m_steady = s.checkpoint();
    s.advance(1.1.s());
    s.hero(wd).stop();
    s.observe_damage_since(m_steady, cm).total().assert_eq(300);
}

#[test]
fn death_ward_pure_bkb_range_ethereal_scepter_bounce_l25l_and_switcheroo() {
    // Death Ward ranks 1-3:
    //   60/90/120 (+35 L25L -> 155) Pure damage, pierces BKB, 600/625/650 attack range,
    //   8s channel (stopping cancels immediately), blocked by Ethereal (Ghost Scepter),
    //   Scepter 575 bounces hit secondary hero & creeps;
    //   Shard Voodoo Switcheroo starts 50s CD even without Death Ward learned.
    //   (Live Dota logs Death Ward hits from the ward summon unit with empty inflictor, so assert `.total()`.)
    let (mut s, [wd, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .east(-300)
            .level(18)
            .shard()
            .item("item_tranquil_boots"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(50)
            .level(15)
            .item("item_black_king_bar")
            .item("item_ghost")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Voodoo Switcheroo without Death Ward learned: starts 50s CD without turning WD invulnerable or dealing dmg!
    s.observe(wd).ability(Ab::DEATH_WARD).level.assert_eq(0);
    let m_sw0 = s.checkpoint();
    s.hero(wd).cast(Ab::VOODOO_SWITCHEROO);
    s.advance(400.ms());
    s.observe(wd).invulnerable.assert_false();
    s.observe(wd)
        .ability(Ab::VOODOO_SWITCHEROO)
        .cooldown
        .assert_in(Interval::data(
            "Switcheroo starts 50s CD even without Death Ward learned",
            48.5.s()..=50.s(),
        ));
    s.advance(1.5.s());
    s.observe_damage_since(m_sw0, foe1).total().assert_eq(0);

    // 2. R1 Death Ward attack range (600u): enemy at 700u from ward (-300 -> +400) is strictly OUT of R1 range (0 dmg),
    //    while stopping channel immediately halts Death Ward damage and never breaks Tranquil Boots!
    s.hero(wd).learn(Ab::DEATH_WARD, 1).refresh();
    s.hero(foe2).at(arena_offset(0, 1200));
    s.hero(foe1).refresh().at(arena_east(400));
    s.advance(100.ms());
    let m_oob = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::DEATH_WARD, arena_east(-300))
        .until_cast();
    s.advance(1.s());
    s.hero(wd).stop();
    s.observe_damage_since(m_oob, foe1).total().assert_eq(0);

    // Move foe1 inside range (350u: -300 -> +50), fire then stop -> 0 damage after stop AND Tranquils unbroken!
    s.hero(wd).refresh();
    s.hero(foe1).refresh().at(arena_east(50));
    s.advance(100.ms());
    s.hero(wd)
        .cast_on(Ab::DEATH_WARD, arena_east(-125))
        .until_cast();
    s.advance(600.ms());
    s.hero(wd).stop();
    s.observe(wd)
        .item("item_tranquil_boots")
        .cooldown
        .assert_eq(0.s());
    s.advance(300.ms());
    let m_stopped = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(m_stopped, foe1).total().assert_eq(0);

    // 3. Ethereal (Ghost Scepter) blocks Death Ward attacks (0 dmg)!
    s.hero(wd).refresh();
    s.hero(foe1).refresh();
    s.advance(100.ms());
    s.hero(foe1).use_item("item_ghost").until_cast();
    let m_eth = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::DEATH_WARD, arena_east(-125))
        .until_cast();
    s.advance(1.2.s());
    s.hero(wd).stop();
    s.observe_damage_since(m_eth, foe1).total().assert_eq(0);
    s.advance(4.s());

    // 4. L25 + R3 (650u range!) + L25L (+35 dmg -> 155 Pure) + Scepter:
    //    First confirm R3 hits foe1 at 630u (-300 -> +330, strictly inside R3 650u range!).
    s.hero(wd)
        .level(25)
        .learn(Ab::DEATH_WARD, 2)
        .scepter()
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .refresh();
    s.hero(foe1).refresh().at(arena_east(330));
    s.advance(100.ms());
    let m_r3_range = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::DEATH_WARD, arena_east(-300))
        .until_cast();
    s.advance(1.s());
    s.hero(wd).stop();
    s.observe_damage_since(m_r3_range, foe1)
        .total()
        .assert_in(Interval::data(
            "R3 Death Ward 650u range strikes foe1 at 630u (RED death_ward_initial_shot_cadence_fires_immediately_on_spawn 1-shot offset)",
            155..=620,
        ));

    // Next: pierces BKB on foe1 (+50), bounces to foe2 (+250) AND Dire creep (150, 150)!
    s.hero(wd).refresh();
    s.hero(foe1).refresh().at(arena_east(50));
    s.hero(foe2).refresh().at(arena_east(250));
    let creep = s.spawn_demo_melee_creep(wd, Team::Dire, arena_offset(150, 150));
    s.unit(creep).hold();
    s.advance(100.ms());
    s.hero(foe1).use_item("item_black_king_bar").until_cast();
    let m_scep = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::DEATH_WARD, arena_east(-150))
        .until_cast();
    s.advance(1.5.s());
    s.hero(wd).stop();
    s.advance(600.ms());
    // 155 Pure damage pierces BKB cleanly (6..9 shots = 930..1395; RED death_ward_initial_shot_cadence_fires_immediately_on_spawn).
    s.observe_damage_since(m_scep, foe1)
        .total()
        .assert_in(Interval::data(
            "L25L R3 Death Ward pierces BKB with 155 Pure shots (RED death_ward_initial_shot_cadence_fires_immediately_on_spawn)",
            930..=1550,
        ));
    s.observe_damage_since(m_scep, foe2)
        .total()
        .assert_in(Interval::data(
            "Scepter Death Ward bounces from BKB foe1 to foe2 (RED death_ward_initial_shot_cadence_fires_immediately_on_spawn)",
            930..=1550,
        ));
    s.observe_damage_since(m_scep, creep)
        .total()
        .assert_in(Interval::data(
            "Scepter Death Ward bounces onto nearby Dire creep",
            155..=620,
        ));
}

#[test]
fn voodoo_switcheroo_invulnerable_and_fires_mini_death_ward_shots() {
    // Standalone Voodoo Switcheroo test (L25 R3 Death Ward + L25L 155 Pure dmg, 2.5s duration, -45 AS -> 0.40s interval):
    // Checks invulnerability for 2.5s and mini Death Ward shots (930 in dotaoss = 6 shots vs 1085 on live = 7 shots;
    // the 1-shot initial-attack deficit is pinned by RED death_ward_initial_shot_cadence_fires_immediately_on_spawn).
    let (mut s, [wd, foe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(25)
            .shard()
            .learn(Ab::DEATH_WARD, 3)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(300)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m_sw = s.checkpoint();
    s.hero(wd).cast(Ab::VOODOO_SWITCHEROO).until_cast();
    s.advance(300.ms());
    s.observe(wd).invulnerable.assert_true();
    s.advance(2.6.s());
    s.observe(wd).invulnerable.assert_false();
    // 6 shots = 930 in dotaoss vs 7 shots = 1085 on live Dota 7029 (pinned by RED death_ward_initial_shot_cadence_fires_immediately_on_spawn).
    s.observe_damage_since(m_sw, foe)
        .total()
        .assert_in(Interval::data(
            "Voodoo Switcheroo mini Death Ward deals 930 dotaoss..1085 live Pure (RED death_ward_initial_shot_cadence_fires_immediately_on_spawn)",
            930..=1085,
        ));
}

#[test]
fn death_ward_scepter_no_lifesteal_matches_live_7029() {
    // Even though Valve KV still carries `scepter_lifesteal = 10`, live Dota 7.42a build 7029
    // does NOT heal Witch Doctor from Scepter Death Ward attacks (+15 HP regen-only in both engines).
    let (mut s, [wd, foe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(18)
            .scepter()
            .learn(Ab::DEATH_WARD, 3),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(wd).set_pools(40, 100);
    s.advance(100.ms());
    let hp0 = s.observe(wd).hp;
    let m_dw = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::DEATH_WARD, arena_east(150))
        .until_cast();
    s.advance(2.s());
    s.hero(wd).stop();
    // 8 shots = 960 in dotaoss vs 9 shots = 1080 on live Dota 7029 (pinned by RED death_ward_initial_shot_cadence_fires_immediately_on_spawn).
    s.observe_damage_since(m_dw, foe)
        .total()
        .assert_in(Interval::data(
            "Scepter R3 Death Ward deals 960 dotaoss..1080 live Pure in 2s (RED death_ward_initial_shot_cadence_fires_immediately_on_spawn)",
            960..=1080,
        ));
    // Natural regen only (~15 HP in both dotaoss and live Dota 7029), proving 0% lifesteal!
    (s.observe(wd).hp - hp0).assert_in(Interval::data(
        "Wounded Scepter WD gains regen-only HP (~15) with zero Death Ward lifesteal",
        10..=22,
    ));
}

#[test]
fn a_walk_ordered_inside_voodoo_switcheroo_is_lost() {
    let (mut s, [doctor, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .max_abilities()
            .shard(),
        Seat::dire(HeroId::PUDGE).east(280).level(20),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(doctor).cast(Ab::VOODOO_SWITCHEROO).until_cast();
    s.advance(1.s());
    // Control: he is gone from the field.
    s.observe(doctor).invulnerable.assert_true();
    s.hero(doctor).move_to(arena_east(-1000));
    s.advance(2.3.s());
    s.observe(doctor).invulnerable.assert_false();
    s.observe(doctor).pos.assert_eq(arena_east(0));
}

#[test]
fn maledict_dot_and_burst_deal_bkb_reduced_magic_damage() {
    // R4 Maledict (30 dps in 0.5s ticks, 40% lost-HP burst at 4.0s). When a hero already
    // afflicted by Maledict activates BKB and takes physical hits, live Dota 7.42a (`build 7029`)
    // and dotaoss both continue dealing BKB-reduced (60% MR) Magical DoT and burst damage.
    let (mut s, [wd, hitter, foe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(15)
            .learn(Ab::MALEDICT, 4),
        Seat::rad(HeroId::AXE)
            .offset(250, -100)
            .level(20)
            .item("item_hyperstone"),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(250))
        .until_effect(foe, Ef::MALEDICT);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mk_bkb = s.checkpoint();
    // Deal physical attacks during BKB so lost HP grows for the 4.0s Maledict burst.
    s.hero(hitter).attack(foe);
    s.advance(2.0.s());
    s.hero(hitter).stop();
    // Positive control: physical attacks land cleanly on BKB Axe in both engines.
    s.observe_damage_since(mk_bkb, foe)
        .by_attack()
        .assert_in(Interval::data("Physical attacks hit BKB Axe", 120..=500));
    s.advance(2.5.s());
    // Under BKB, Maledict DoT + 4.0s burst still deal BKB-reduced Magical damage in both engines.
    s.observe_damage_since(mk_bkb, foe)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "R4 Maledict DoT + 4s burst through BKB 60% MR",
            45..=140,
        ));
}

#[test]
fn maledict_l20r_burst_spread_hits_nearby_bkb_hero() {
    // With L20R Maledict Spread learned (`TalentSlot::of::<5>()`), when Maledict bursts on a
    // primary victim, live Dota 7.42a (`build 7029`) fires a spread projectile to nearby BKB
    // enemy heroes within 800u and deals BKB-reduced (60% MR) Magical damage; dotaoss skips BKB.
    let (mut s, [wd, primary, near_ctrl, near_bkb]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .learn(Ab::MALEDICT, 4)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<5>())
            .item("item_dagon_2"),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(15)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(650)
            .level(10)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(650, 120)
            .level(10)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(300))
        .until_effect(primary, Ef::MALEDICT);
    s.hero(wd).use_item_on("item_dagon_2", primary).until_cast();
    s.advance(2.5.s());
    s.hero(near_bkb)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(2.5.s());

    // Positive control: nearby non-BKB Lion receives the L20R spread burst projectile in both engines
    // (dotaoss 98, live 103).
    s.observe_damage_since(mk, near_ctrl)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "Non-BKB Lion at 350u takes L20R spread burst (dotaoss 98, live 103)",
            95..=110,
        ));
    // Nearby BKB Lion also takes BKB-reduced (60% MR) Magical L20R spread burst on live Dota 7029.
    s.observe_damage_since(mk, near_bkb)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "BKB Lion at ~370u takes BKB-reduced L20R spread burst (live 41)",
            35..=50,
        ));
}

/// Maledict takes heroes and what players control, and an illusion is both.
#[test]
#[ignore = "pv3 RED: Maledict passes illusions by"]
fn maledict_curses_an_illusion() {
    let (mut s, [wd, foe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .learn(Ab::MALEDICT, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(20)
            .item("item_manta")
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).use_item("item_manta");
    s.advance(500.ms());
    let image = s.illusion(foe, 0);
    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    s.observe_damage(foe).by_ability(Ab::MALEDICT).assert_gt(0);
    s.observe_damage(image)
        .by_ability(Ab::MALEDICT)
        .assert_gt(0);
}

/// The level 20 talent sends projectiles that deal 75% of the burst damage to every enemy within
/// 800. Dota sends the whole of a burst counted anew, more than the cursed hero himself took.
#[test]
#[ignore = "pv3 RED: the spread of a Maledict burst deals more than the burst, not 75% of it"]
fn maledict_spread_deals_three_quarters_of_the_burst() {
    let (mut s, [wd, cursed, bystander]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .learn(Ab::MALEDICT, 4)
            .talent("special_bonus_unique_witch_doctor_maledict_spread")
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(20)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(400, 500))
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(400))
        .until_effect(cursed, Ef::MALEDICT);
    s.observe(bystander).has_effect(Ef::MALEDICT).assert_false();
    s.hero(wd).hit(cursed, 1000, Dk::Pure);
    s.advance(3750.ms());
    let eve = s.checkpoint();
    s.advance(400.ms());
    // A burst of 40% of the health lost and one beat of 15, before the same magic resistance.
    let burst = s
        .observe_damage_since(eve, cursed)
        .by_ability(Ab::MALEDICT)
        .total()
        .value();
    assert!(burst > 250, "the burst lands");
    s.advance(600.ms());
    let share = (burst - 11) * 3 / 4;
    s.observe_damage_since(eve, bystander)
        .by_ability(Ab::MALEDICT)
        .assert_in(Interval::data(
            "three quarters of the burst",
            share - 8..=share + 8,
        ));
}

/// Lone Druid's Spirit Bear, called and standing beside its master.
fn call_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(200.ms());
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// `me` against Lone Druid, who stays far off while his Spirit Bear stands disarmed at `spot`.
fn against_a_bear(me: Seat, spot: Vec2) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [me, druid]) = TestServer::arena([
        me,
        Seat::dire(HeroId::LONE_DRUID)
            .at(arena_offset(0, 2200))
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.hero(me).control(bear, ControlKind::Disarm, 30.s());
    s.unit(bear).at(spot);
    s.advance(200.ms());
    (s, me, bear)
}

/// A Death Ward shoots at a Spirit Bear in its reach, as at any hero.
#[test]
#[ignore = "pv3 RED: a Death Ward passes a Spirit Bear by"]
fn death_ward_shoots_at_a_spirit_bear() {
    let doctor = Seat::rad(HeroId::WITCH_DOCTOR)
        .level(20)
        .learn(Ab::DEATH_WARD, 3)
        .no_auto_attack();
    let (mut s, doctor, bear) = against_a_bear(doctor, arena_east(450));
    s.hero(doctor).cast_on(Ab::DEATH_WARD, arena_east(100));
    s.advance(2.s());
    s.observe_damage(bear).assert_gt(0);
}

fn melee_creep(s: &mut TestServer, seat: SeatHandle, spot: Vec2) -> UnitHandle {
    s.spawn_demo_lane_creep(
        seat,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        spot,
    )
}

/// "The Death Ward can be controlled, and made to attack a specific target": a creep too.
#[test]
#[ignore = "pv3 RED: a Death Ward told to attack a creep does not"]
fn death_ward_shoots_at_the_creep_it_is_told_to_attack() {
    let (mut s, [doctor, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .learn(Ab::DEATH_WARD, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(2000)
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let creep = melee_creep(&mut s, doctor, arena_east(400));
    s.hero(doctor).cast_on(Ab::DEATH_WARD, arena_east(100));
    s.advance(600.ms());
    let ward = s.summoned(
        doctor,
        Ab::DEATH_WARD,
        "npc_dota_witch_doctor_death_ward",
        0,
    );
    s.observe_damage(creep).assert_eq(0);
    s.unit(ward).attack(creep);
    s.advance(1.5.s());
    s.observe_damage(creep).assert_gt(0);
}
