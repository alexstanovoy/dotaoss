//! Normal Punch (Scepter) and Wall of Replica (R) tests for Dark Seer: stationary & charged
//! punch, True Strike, Break, BKB, creeps, Scepter drop, Wall ranks/CD/L10R/L20R/vector cast,
//! Scepter length multiplier check, Diffusal replica potency, BKB piercing slow, and death persistence.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use dotaoss_scenarios::helpers::fx;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::UnitHandle;

#[test]
fn normal_punch_stationary_vs_charged_true_strike_break_and_illusion_delay() {
    let (mut s, [d, wr]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .skills(&[(Ab::SURGE, 4), (Ab::WALL_OF_REPLICA, 3)])
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(120)
            .level(10)
            .learn(Ab::WINDRUN, 4)
            .passive(),
    ])
    .build();

    // 1. Stationary punch (0 travel): 10 raw magical (~7..8 vs L10 WR), 0.2s stun, 10s CD, 0.25s delayed illusion!
    s.observe(d).ability(Ab::NORMAL_PUNCH).level.assert_eq(1);
    let m0 = s.checkpoint();
    s.hero(d).attack(wr).until_hit_on(wr);
    s.hero(d).stop();
    s.advance(100.ms());
    s.observe(wr).stunned.assert_true();
    s.observe_damage_since(m0, wr)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_in(Interval::data(
            "Stationary Normal Punch 10 raw vs L10 WR (~28% MR)",
            7..=8,
        ));
    s.observe(d)
        .ability(Ab::NORMAL_PUNCH)
        .cooldown
        .assert_in(Interval::data("Normal Punch 10s CD", 9.6.s()..=10.s()));
    // Illusion spawns after 0.25s delay: verify using a Dire Dark Seer replica below (because
    // `s.illusion(owner, 0)` matches `u:GetUnitName() == owner:GetUnitName()` in VScript).
    s.advance(400.ms());

    // 2. Charged punch (travel >= 1100u via Surge inside clear arena) + True Strike through Windrun 100% evasion!
    s.hero(d)
        .at(arena_east(-250))
        .refresh_hero(true, true)
        .hold();
    s.hero(wr).at(arena_east(350)).set_pools(100, 100).hold();
    s.hero(d)
        .cast_on(Ab::SURGE, d)
        .until_effect(d, Ef::DARK_SEER_SURGE);
    // Run >1250u inside clear arena: (-250,0) -> (-250,420) -> (350,420) -> attack WR at (350,0) (~1250u in 2.3s < 3.0s).
    s.hero(d).move_to(arena_offset(-250, 420));
    s.advance(850.ms());
    s.hero(d).move_to(arena_offset(350, 420));
    s.advance(1150.ms());
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m1 = s.checkpoint();
    s.hero(d).attack(wr).until_hit_on(wr);
    s.hero(d).stop();
    s.advance(100.ms());
    s.observe(wr).stunned.assert_true();
    // Max damage 400 raw vs L10 WR (~28.5% MR -> ~286).
    s.observe_damage_since(m1, wr)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_in(Interval::data(
            "Full-distance 400 Normal Punch vs L10 WR",
            275..=295,
        ));
    // Knocked back ~350u from (350, 0) -> outside 250u radius.
    s.advance(1.1.s());
    s.observe(wr).pos.assert_outside(arena_east(350), fx(250));
}

#[test]
fn normal_punch_not_breakable_by_silver_edge() {
    let (mut s, [d, wr]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER).east(120).level(10).passive(),
    ])
    .build();

    // In-test control: unbroken stationary punch procs Normal Punch (7..8 dmg, 10s CD).
    let m0 = s.checkpoint();
    s.hero(d).attack(wr).until_hit_on(wr);
    s.hero(d).stop();
    s.observe_damage_since(m0, wr)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_in(Interval::data(
            "Control unbroken stationary Normal Punch vs L10 WR",
            7..=8,
        ));
    s.observe(d)
        .ability(Ab::NORMAL_PUNCH)
        .cooldown
        .assert_in(Interval::data(
            "Control unbroken Normal Punch 10s CD",
            9.6.s()..=10.s(),
        ));

    // Under Silver Edge Break, Normal Punch is NOT breakable in 7.42a and STILL procs!
    s.advance(10.2.s());
    s.hero(wr).at(arena_east(120)).hold();
    s.apply_silver_edge_break(d);
    s.observe(d).broken.assert_true();
    let m1 = s.checkpoint();
    s.hero(d).attack(wr).until_hit_on(wr);
    s.hero(d).stop();
    s.observe_damage_since(m1, wr)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_in(Interval::data(
            "Broken Dark Seer still procs Normal Punch (live 7029 = 7)",
            7..=8,
        ));
    s.observe(d)
        .ability(Ab::NORMAL_PUNCH)
        .cooldown
        .assert_in(Interval::data(
            "Broken Dark Seer Normal Punch goes on 10s CD",
            9.6.s()..=10.s(),
        ));
}

#[test]
fn normal_punch_bkb_and_creep_and_scepter_drop() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .item("item_ultimate_scepter")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(10)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // 1. Creep: check whether Normal Punch procs on a lane creep (KV: HERO|BASIC, dotaoss: hero only).
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_east(-120));
    s.unit(creep).hold();
    let mc = s.checkpoint();
    s.hero(d).attack(creep).until_hit_on(creep);
    s.hero(d).stop();
    s.observe_damage_since(mc, creep)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_eq(0);
    s.observe(d)
        .ability(Ab::NORMAL_PUNCH)
        .cooldown
        .assert_eq(0.s());
    s.hero(d).destroy(creep);

    // 2. BKB'd enemy hero: in Dota 7.42a, Normal Punch still triggers its 10s CD and deals
    // reduced Magical damage (10 * 0.4 BKB * ~0.72 MR = 3) without stunning!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    let mb = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).stop();
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();
    s.observe(d)
        .ability(Ab::NORMAL_PUNCH)
        .cooldown
        .assert_in(Interval::data(
            "Normal Punch goes on 10s CD vs BKB hero",
            9.6.s()..=10.s(),
        ));
    s.observe_damage_since(mb, foe)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_eq(3);

    // 3. Dropping Scepter removes Normal Punch trigger on non-BKB hero.
    s.advance(10.2.s());
    s.observe(foe).debuff_immune.assert_false();
    s.hero(d).drop_item("item_ultimate_scepter", ARENA_WEST);
    s.advance(100.ms());
    let md = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).stop();
    s.observe_damage_since(md, foe)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_eq(0);
}

#[test]
fn wall_of_replica_ranks_1_to_3_bkb_slow_l10r_l20r_vector_and_diffusal_replica() {
    // Use a Dire Dark Seer target for replica binding (`s.illusion(d, 0)` requires matching unit
    // name in VScript) and a Dire Lina target for clean non-melee-block damage & Diffusal checks.
    let (mut s, [d, foe_ds, lina]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).level(20).passive(),
        Seat::dire(HeroId::DARK_SEER)
            .east(250)
            .level(10)
            .item(ItemId::DIFFUSAL_BLADE)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::LINA)
            .offset(250, 320)
            .level(10)
            .passive(),
    ])
    .build();

    // 1. Vector cast dragging north (0, +250) -> wall runs PERPENDICULAR (east-west along y=0),
    // hitting foe_ds at (250, 0) and MISSING Lina at (250, 320)!
    // BKB'd foe_ds still gets 40% slow (295 * 0.6 = 177), takes mitigated wall damage (R1 25 raw),
    // and spawns a Diffusal-carrying replica!
    s.hero(d).learn(Ab::WALL_OF_REPLICA, 1);
    s.hero(foe_ds).use_item("item_black_king_bar").until_cast();
    s.observe(foe_ds).debuff_immune.assert_true();

    let start = arena_east(250);
    let m1 = s.checkpoint();
    s.hero(d)
        .cast_vector(Ab::WALL_OF_REPLICA, start, offset(start, 0, 250))
        .until_cast();
    s.observe(d)
        .ability(Ab::WALL_OF_REPLICA)
        .cooldown
        .assert_in(Interval::data("Wall of Replica 80s CD", 79.7.s()..=80.s()));
    s.advance(200.ms());
    s.observe(foe_ds)
        .has_effect(Ef::DARK_SEER_WALL_SLOW)
        .assert_true();
    s.observe(foe_ds).move_speed.assert_eq(fx(177));
    // R1 Wall damage 25 raw vs BKB L10 Dark Seer (INT 47 -> ~29.7% MR + 60% BKB -> ~7).
    s.observe_damage_since(m1, foe_ds)
        .by_ability(Ab::WALL_OF_REPLICA)
        .assert_in(Interval::data(
            "R1 Wall 25 Magical vs BKB L10 Dark Seer",
            6..=9,
        ));
    // Lina at (250, 320) is off the east-west wall -> NOT slowed!
    s.observe(lina)
        .has_effect(Ef::DARK_SEER_WALL_SLOW)
        .assert_false();

    // Replica copies Diffusal Blade at 60% replica_effectiveness -> burns 40 * 0.6 = 24 mana on Lina!
    // L10 Lina INT = 30 + 9*3.8 = 64.2 -> 64 INT -> max_mana = 75 + 64*12 = 843.
    let rep = s.illusion(d, 0);
    s.unit(rep).at(arena_offset(250, 200)).hold();
    s.observe(lina).mana.assert_eq(843);
    s.unit(rep).attack(lina).until_hit_on(lina);
    s.unit(rep).stop();
    s.observe(lina).mana.assert_in(Interval::data(
        "843 max_mana - 24 Diffusal burn (+ 0..3 regen)",
        819..=822,
    ));

    // 2. R3 Wall + L20R (TalentSlot::of::<5>(), -40s CD -> 40s) + R3 wall damage (55 raw vs non-BKB Lina ~31.4% MR -> 37..39).
    s.hero(d).destroy(rep);
    s.hero(d)
        .learn(Ab::WALL_OF_REPLICA, 2)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    let lpos = arena_offset(250, 320);
    let m3 = s.checkpoint();
    s.hero(d)
        .cast_vector(Ab::WALL_OF_REPLICA, lpos, offset(lpos, 250, 0))
        .until_cast();
    s.observe(d)
        .ability(Ab::WALL_OF_REPLICA)
        .cooldown
        .assert_in(Interval::data(
            "L20R Wall of Replica CD 40s",
            39.7.s()..=40.s(),
        ));
    s.advance(200.ms());
    s.observe_damage_since(m3, lina)
        .by_ability(Ab::WALL_OF_REPLICA)
        .assert_in(Interval::data(
            "R3 Wall 55 Magical vs L10 Lina (~31.4% MR)",
            36..=40,
        ));
}

#[test]
fn wall_of_replica_l10r_outgoing_and_200pct_incoming_damage() {
    // Clean single-wall test with L10R (`special_bonus_unique_dark_seer_7`, +15% Wall replica
    // outgoing damage: R3 90% -> 105%) learned at spawn, plus 200% incoming damage check.
    let (mut s, [d, _foe_ds, lina]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(20)
            .learn(Ab::WALL_OF_REPLICA, 3)
            .talent(TalentSlot::of::<1>())
            .passive(),
        Seat::dire(HeroId::DARK_SEER).east(-200).level(10).passive(),
        Seat::dire(HeroId::LINA)
            .offset(250, 320)
            .level(10)
            .passive(),
    ])
    .build();

    let fpos = arena_east(-200);
    s.hero(d)
        .cast_vector(Ab::WALL_OF_REPLICA, fpos, offset(fpos, 250, 0))
        .until_cast();
    s.advance(200.ms());
    let rep = s.illusion(d, 0);
    s.unit(rep).at(arena_offset(250, 200)).hold();
    // L10 Dark Seer base dmg = 78..84 vs L10 Lina armor 7.4 (0.6925 phys factor):
    // At 90% (no L10R): 48.6..52.3 -> 48..53.
    // At 105% (with L10R): 56.7..61.1 -> 56..62.
    let md = s.checkpoint();
    s.unit(rep).attack(lina).until_hit_on(lina);
    s.unit(rep).stop();
    s.observe_damage_since(md, lina)
        .by_attack()
        .assert_in(Interval::data(
            "R3 + L10R Wall replica (105% outgoing) 1 hit on L10 Lina",
            55..=63,
        ));
    // Wall replica takes 200% incoming damage (100 Pure hit -> 200 HP lost).
    let m_inc = s.checkpoint();
    s.hero(lina)
        .damage_on(rep, 100, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_inc, rep).total().assert_eq(200);
}

#[test]
fn wall_of_replica_persists_through_dark_seer_death_and_aegis() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .learn(Ab::WALL_OF_REPLICA, 3)
            .learn(Ab::ION_SHELL, 4)
            .item("item_aegis")
            .passive(),
        Seat::dire(HeroId::DARK_SEER).east(400).level(10).passive(),
    ])
    .build();

    let center = arena_east(200);
    s.hero(d)
        .cast_vector(Ab::WALL_OF_REPLICA, center, offset(center, 0, 250))
        .until_cast();
    // Kill Dark Seer (triggers Aegis): while Dark Seer is reincarnating, walking foe through
    // the wall STILL slows foe and spawns his replica!
    s.set_hp(d, 50);
    s.hero(foe)
        .damage_on(d, 200, dotaoss_proto::DamageKind::Pure);
    s.advance(500.ms());
    s.hero(foe).at(center).hold();
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::DARK_SEER_WALL_SLOW)
        .assert_true();
    let rep = s.illusion(d, 0);
    s.observe(rep).alive.assert_true();

    // Dark Seer reincarnates from Aegis.
    s.advance(5.2.s());
    s.observe(d).alive.assert_true();
    s.observe(d).item("item_aegis").has.assert_false();
}

#[test]
fn wall_of_replica_width_gleipnir_scepter_and_non_heroes() {
    let center = arena_offset(-250, 200);
    let (mut s, [d, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .at(arena_offset(-250, 50))
            .level(18)
            .learn(Ab::WALL_OF_REPLICA, 3)
            .passive(),
        // Wall centered at (-250, 200) running SE (1, -1) (perpendicular to NE drag (+200, +200)):
        // bare half-width = 650u.
        // Axe at (150, -200) is 400*sqrt(2) = 566u along wall (INSIDE bare 650u).
        // Sven at (280, -330) is 530*sqrt(2) = 750u along wall (OUTSIDE bare 650u + 50 + 24 = 724u).
        Seat::dire(HeroId::AXE)
            .offset(150, -200)
            .level(10)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .offset(280, -330)
            .level(10)
            .passive(),
    ])
    .build();

    // 1. Bare Wall (width 1300 -> half 650): hits Axe at 566u, misses Sven at 750u.
    // Creep at (0, -50) (354u along wall) is NOT replicated or slowed by Wall!
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(0, -50));
    s.unit(creep).hold();
    let m1 = s.checkpoint();
    s.hero(d)
        .cast_vector(Ab::WALL_OF_REPLICA, center, offset(center, 200, 200))
        .until_cast();
    s.advance(250.ms());
    s.observe(axe)
        .has_effect(Ef::DARK_SEER_WALL_SLOW)
        .assert_true();
    s.observe(sven)
        .has_effect(Ef::DARK_SEER_WALL_SLOW)
        .assert_false();
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::WALL_OF_REPLICA)
        .assert_eq(0);
    s.hero(d).destroy(creep);

    // 2. Gleipnir (+75 width -> half 687.5u, or +75+50+24 in dotaoss): probe Sven at (280, -330) = 750u
    // AND drop Gleipnir before checking Scepter at 750u!
    s.hero(d).item("item_gungir").refresh_hero(true, true);
    s.hero(d)
        .cast_vector(Ab::WALL_OF_REPLICA, center, offset(center, 200, 200))
        .until_cast();
    s.advance(250.ms());
    // Wait: at 672u (225, -275), bare 650u misses if no +50 half-thickness; let's probe 750u first!
    s.observe(sven)
        .has_effect(Ef::DARK_SEER_WALL_SLOW)
        .assert_true();

    // 3. Move Sven out of Wall #2 to (330, -380) = 820u, drop Gleipnir, wait >1.0s for Wall #2 slow
    // to expire completely, THEN cast Scepter Wall #3 to probe scepter_length_multiplier=2 cleanly!
    s.hero(sven).at(arena_offset(330, -380)).hold();
    s.hero(d).drop_item("item_gungir", arena_offset(-250, 50));
    s.advance(1.3.s());
    s.observe(sven)
        .has_effect(Ef::DARK_SEER_WALL_SLOW)
        .assert_false();
    s.hero(d).scepter().refresh_hero(true, true);
    s.hero(d)
        .cast_vector(Ab::WALL_OF_REPLICA, center, offset(center, 200, 200))
        .until_cast();
    s.advance(250.ms());
    s.observe(sven)
        .has_effect(Ef::DARK_SEER_WALL_SLOW)
        .assert_false();
}

#[test]
fn normal_punch_manta_illusion_does_not_proc_normal_punch() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .scepter()
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(120).level(10).passive(),
    ])
    .build();

    s.hero(d).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill0 = s.illusion(d, 0);
    let ill1 = s.illusion(d, 1);
    s.hero(d).destroy(ill1);
    // 110u north of Pudge: clear of both heroes' hulls and inside melee range.
    s.unit(ill0).at(arena_offset(120, 110)).hold();
    let m = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();
}

/// Live Dota 7029: Normal Punch's knockback (`modifier_knockback`) ends after its fixed duration
/// (~0.62 s) even when the victim is strong-dispelled and walks straight back against the 350 u/s
/// push at >350 MS, allowing the victim to move west and cast Storm Bolt cleanly.
#[test]
fn normal_punch_knockback_ends_after_strong_dispel_while_walking_against_it() {
    let (mut s, [d, sven]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .learn(Ab::SURGE, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(900)
            .level(10)
            .learn(Ab::STORM_BOLT, 1)
            .items(["item_travel_boots", "item_yasha", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Charge Normal Punch distance (>750u) by Surging east from ARENA_WEST to east(780).
    s.hero(d)
        .cast_on(Ab::SURGE, d)
        .until_effect(d, Ef::DARK_SEER_SURGE);
    s.hero(d).move_to(arena_east(780));
    s.advance(1.6.s());

    // Control: Normal Punch lands, stuns Sven, and starts pushing him east.
    let m_punch = s.checkpoint();
    s.hero(d).attack(sven).until_hit_on(sven);
    s.hero(d).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_punch, sven)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_in(Interval::data("Charged Normal Punch damage", 150..=320));
    s.observe(sven).stunned.assert_true();

    // Strong-dispel the stun mid-knockback and immediately order Sven (MS ~440 > 350 push speed)
    // to walk west toward ARENA_WEST, then cast Storm Bolt on Dark Seer once knockback ends.
    s.hero(sven).dispel(true, false);
    s.hero(sven).move_to(ARENA_WEST);
    s.advance(1.4.s());
    s.observe(sven).pos.assert_within(
        arena_east(480),
        Interval::data(
            "Knockback ended on schedule and Sven walked west (~east(480))",
            fx(0)..=fx(260),
        ),
    );
    s.hero(sven).cast_on(Ab::STORM_BOLT, d);
    s.advance(0.6.s());
    s.observe(sven)
        .ability(Ab::STORM_BOLT)
        .cooldown
        .assert_in(Interval::data(
            "Storm Bolt cast cleanly after knockback",
            19.s()..=21.5.s(),
        ));
}

/// Live Dota 7029: a Normal Punch illusion spawns after 0.25 s and immediately starts attacking
/// the punched hero with zero player orders, even with idle auto-attack off.
#[test]
fn normal_punch_illusion_starts_attacking_its_original_hero() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(120)
            .level(10)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m_punch = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).stop();
    // Control: Normal Punch procs on Lina and goes on its 10s CD in both engines.
    s.observe_damage_since(m_punch, foe)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_in(Interval::data(
            "Stationary Normal Punch magic damage",
            6..=9,
        ));
    s.observe(d)
        .ability(Ab::NORMAL_PUNCH)
        .cooldown
        .assert_in(Interval::data("Normal Punch 10s CD", 9.5.s()..=10.s()));

    // Wait 2.0s after the punch (0.25s spawn delay + ~1.75s attacking) with no orders given.
    let m_ill = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m_ill, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Normal Punch illusion auto-attacks the punched hero",
            25..=250,
        ));
}

/// Live Dota 7029: Blinking 1050 u with Blink Dagger charges Normal Punch to only ~155 Magical
/// damage on L10 Windrunner (capped well below walking 1050 u), whereas dotaoss counts the full
/// instant Blink displacement (277 Magical damage).
#[test]
fn normal_punch_blink_dagger_distance_is_capped_below_full_walk_damage() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .scepter()
            .item(ItemId::BLINK_DAGGER)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(120)
            .level(10)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // Control: stationary Normal Punch deals 7 Magical damage on L10 WR in both engines.
    let m0 = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).stop();
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_in(Interval::data("Control stationary Normal Punch = 7", 6..=8));

    // Wait 10.5 s for Normal Punch's 10 s CD and 3 s movement trail to clear naturally, move WR
    // to east(1150), wait 0.5 s settled, then Blink 1050 u east.
    s.hero(foe).at(arena_east(1150)).set_pools(100, 100).hold();
    s.advance(10.5.s());
    s.hero(d)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1050))
        .until_cast();
    let m = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).stop();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_in(Interval::data(
            "1050 u Blink-charged Normal Punch deals 155 on live (not full-walk 265)",
            145..=170,
        ));
}

/// Calls Lone Druid's bear, disarmed, to `at`.
fn bear_at(s: &mut TestServer, druid: SeatHandle, at: dotaoss_proto::Vec2) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).disarm_self(60.s());
    s.unit(bear).at(at).hold();
    bear
}

/// Dota's punch lands on a Spirit Bear, which its script counts among heroes.
#[test]
#[ignore = "pv3 RED: Normal Punch passes a Spirit Bear by"]
fn normal_punch_strikes_a_spirit_bear() {
    let (mut s, [seer, druid]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID).east(800).level(10).passive(),
    ])
    .build();
    let bear = bear_at(&mut s, druid, arena_offset(0, 150));
    let mark = s.checkpoint();
    s.hero(seer).attack(bear).until_hit_on(bear);
    s.hero(seer).stop();
    s.advance(100.ms());
    s.observe(bear).stunned.assert_true();
    s.observe_damage_since(mark, bear)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_in(Interval::data("10 on 25% magic resistance", 7..=8));
}

/// Dota's wall slows and burns a Spirit Bear that stands in it: 55 on 25% magic resistance.
#[test]
#[ignore = "pv3 RED: Wall of Replica lets a Spirit Bear through"]
fn wall_of_replica_slows_and_burns_a_spirit_bear() {
    let (mut s, [seer, druid]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .learn(Ab::WALL_OF_REPLICA, 3),
        Seat::dire(HeroId::LONE_DRUID).east(1200).level(10),
    ])
    .passive()
    .build();
    let bear = bear_at(&mut s, druid, arena_east(300));
    let mark = s.checkpoint();
    s.hero(seer)
        .cast_on(Ab::WALL_OF_REPLICA, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    s.observe(bear)
        .has_effect(Ef::DARK_SEER_WALL_SLOW)
        .assert_true();
    s.observe_damage_since(mark, bear)
        .by_ability(Ab::WALL_OF_REPLICA)
        .assert_in(Interval::data("55 * 0.75", 41..=42));
}

/// Dota's replica has the health and the mana its original has as it is made.
#[test]
#[ignore = "pv3 RED: a replica of a wounded hero comes out of the wall unhurt"]
fn wall_of_replica_copies_the_health_and_mana_of_its_victim() {
    let (mut s, [seer, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .learn(Ab::WALL_OF_REPLICA, 3),
        Seat::dire(HeroId::DARK_SEER).east(300).level(10),
    ])
    .passive()
    .build();
    s.hero(foe).set_pools(40, 30);
    s.hero(seer)
        .cast_on(Ab::WALL_OF_REPLICA, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    let replica = s.illusion(seer, 0);
    s.observe(replica).max_hp.assert_eq(1060);
    s.observe(replica).hp.assert_in(Interval::data(
        "424 less the wall's 38, and its regen",
        384..=391,
    ));
    s.observe(replica)
        .mana
        .assert_in(Interval::data("30% of 639 and its regen", 191..=193));
}

/// Dota's Normal Punch knocks out a replica as hurt as its victim.
#[test]
#[ignore = "pv3 RED: Normal Punch knocks an unhurt replica out of a wounded hero"]
fn normal_punch_replica_copies_the_health_and_mana_of_its_victim() {
    let (mut s, [seer, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::DARK_SEER).east(120).level(10).passive(),
    ])
    .build();
    s.hero(foe).set_pools(40, 30);
    s.hero(seer).attack(foe).until_hit_on(foe);
    s.hero(seer).stop();
    s.advance(400.ms());
    let replica = s.illusion(seer, 0);
    s.observe(replica).max_hp.assert_eq(1060);
    s.observe(replica)
        .hp
        .assert_in(Interval::data("424 less a blow and the punch", 330..=390));
    s.observe(replica)
        .mana
        .assert_in(Interval::data("30% of 639 and its regen", 191..=193));
}

/// A replica that Normal Punch knocks out strikes with the share of damage that Wall of Replica
/// gives its replicas, at the rank the wall has: 90% at the third and 70% at the first.
/// `replica_effectiveness` is the potency of its items and no share of damage.
#[test]
#[ignore = "pv3 RED: a Normal Punch replica strikes for the 60% that is its item potency"]
fn normal_punch_replica_strikes_with_the_damage_share_of_the_wall() {
    for (rank, one_blow) in [(3, 66..=72), (1, 51..=57)] {
        let (mut s, [seer, foe]) = TestServer::arena([
            Seat::rad(HeroId::DARK_SEER)
                .level(18)
                .learn(Ab::WALL_OF_REPLICA, rank)
                .scepter()
                .held()
                .no_auto_attack(),
            Seat::dire(HeroId::LINA).east(120).level(20).passive(),
        ])
        .build();
        s.hero(seer).attack(foe).until_hit_on(foe);
        s.hero(seer).stop();
        let after_the_punch = s.checkpoint();
        s.advance(1400.ms());
        s.observe_damage_since(after_the_punch, foe)
            .by_attack()
            .assert_in(Interval::data(
                "one blow of 129 at the wall's share, past 11.7 armor",
                one_blow,
            ));
    }
}

/// Dota: the wall copies a Spirit Bear as it copies a hero.
#[test]
#[ignore = "pv3 RED: Wall of Replica raises no replica of a Spirit Bear (live it does, as Reflection, Disruption and Dark Portrait do)"]
fn wall_of_replica_raises_a_replica_of_a_spirit_bear() {
    let (mut s, [seer, druid]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .learn(Ab::WALL_OF_REPLICA, 3),
        Seat::dire(HeroId::LONE_DRUID).east(1200).level(10),
    ])
    .passive()
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(300)).hold();
    s.hero(seer)
        .cast_on(Ab::WALL_OF_REPLICA, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    let replicas = s.find_units(seer, |unit| {
        unit.is_illusion && unit.team == Team::Radiant && unit.hp > 0
    });
    assert_eq!(replicas.len(), 1, "replicas on Dark Seer's side");
}
