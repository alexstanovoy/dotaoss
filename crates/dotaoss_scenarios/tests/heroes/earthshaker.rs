//! Comprehensive protocol-only causal E2E tests for Earthshaker (`npc_dota_hero_earthshaker`).
//!
//! Verified against live Dota 7.42a (`build 7029`).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, HeroId as Hero, StatusFlags as Sf,
    Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    effect, fixed,
};

fn duel(a: Seat, b: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([a, b]).passive().build()
}

fn arena_facing<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).facing_each_other().build()
}

fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

fn me() -> Seat {
    Seat::rad(Hero::EARTHSHAKER)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

// =============================================================================
// 1. Base Stats, Level Growth, L10R Base Damage, and Innate (Slugger)
// =============================================================================

/// Build 7029 `npc_dota_hero_earthshaker`:
/// L1: STR 22 (HP 200 + 440 = 640), AGI 12 (armor 2 + 12/6 = 4.0), INT 18 (mana 75 + 216 = 291),
/// MS 315, attack damage 29..39 + 22 = 51..61 (avg 56).
/// L10 (+9 levels): STR 22 + 33.3 = 55.3 (floor 55 -> HP 1300, avg dmg 34 + 55 = 89),
/// AGI 12 + 12.6 = 24.6 (armor 2 + 24.6/6 = 6.1), INT 18 + 18.9 = 36.9 (floor 36 -> mana 507).
/// L10R (`special_bonus_attack_base_damage_25`): +25 BASE attack damage (89 -> 114),
/// doubled by R1 Enchant Totem (+100% base -> 228).
#[test]
fn earthshaker_base_stats_level_growth_and_l10r_base_damage() {
    let (mut s, [es, _foe]) = duel(me(), lina_at(600));
    s.observe(es).max_hp.assert_eq(640);
    s.observe(es).max_mana.assert_eq(291);
    s.observe(es).armor.assert_eq(fixed!(4));
    s.observe(es).move_speed.assert_eq(fixed!(315));
    s.observe(es).attack_damage.assert_eq(56);

    s.hero(es).level(10).learn(Ab::ENCHANT_TOTEM, 1);
    s.observe(es).max_hp.assert_eq(1300);
    s.observe(es).max_mana.assert_eq(507);
    s.observe(es).armor.assert_in(Interval::data(
        "L10 armor 2 + 24.6/6 = 6.1 Q16.16 rounding",
        Fixed::from_ratio(60_995, 10_000)..=Fixed::from_ratio(61_005, 10_000),
    ));
    s.observe(es).attack_damage.assert_eq(89);

    s.hero(es).talent("special_bonus_attack_base_damage_25");
    s.advance(100.ms());
    s.observe(es).attack_damage.assert_eq(114);
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.observe(es).attack_damage.assert_eq(228);
}

/// Innate Slugger (`earthshaker_slugger`):
/// - Plain auto-attack kill does NOT launch a body (`0` damage to enemies behind).
/// - Enchant Totem creep kill launches the creep body (`(27 + 3*lvl) + 7% max_hp` magical damage;
///   at L1 on 550 HP melee creep: 30 + 38.5 = 68.5 -> ~49 on Lina 28.5% MR).
/// - Hero kill launches the hero body (`(135 + 15*lvl) + 7% max_hp` magical damage;
///   at L10 on 620 HP Lina: 285 + 43.4 = 328.4 -> ~235 on second Lina).
/// - Break disables Slugger on Enchant Totem kills (`0` damage).
#[test]
fn earthshaker_slugger_creep_hero_bodies_plain_attack_exclusion_and_break() {
    let (mut s, [es, foe_back, foe_victim]) = arena_facing([
        me().level(1)
            .learn(Ab::ENCHANT_TOTEM, 1)
            .held()
            .no_auto_attack(),
        lina_at(550).item("item_heart").passive(),
        Seat::dire(Hero::LINA).east(1300).passive(),
    ]);

    // 1. Plain auto-attack creep kill does NOT trigger Slugger.
    let c_plain = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.advance(100.ms());
    s.unit(c_plain).root_self(15.s()).disarm_self(15.s());
    s.hero(es).damage_on(c_plain, 520, Dk::Pure);
    s.advance(100.ms());
    let m_plain = s.checkpoint();
    s.hero(es).attack(c_plain).until_death_of(c_plain);
    s.hero(es).stop();
    s.advance(0.6.s());
    s.observe_damage_since(m_plain, foe_back).assert_eq(0);

    // 2. Enchant Totem creep kill launches slain body east into foe_back (~49 magical damage at L1).
    let c_totem = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.advance(100.ms());
    s.unit(c_totem).root_self(15.s()).disarm_self(15.s());
    s.hero(es).damage_on(c_totem, 520, Dk::Pure);
    s.advance(100.ms());
    let m_creep = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.hero(es).attack(c_totem).until_death_of(c_totem);
    s.hero(es).stop();
    s.advance(0.6.s());
    // (27 + 3*1 + 550*0.07) * 0.715 = 68.5 * 0.715 = 49.0.
    s.observe_damage_since(m_creep, foe_back)
        .assert_in(Interval::data(
            "L1 Slugger creep body magical damage on Lina",
            46..=53,
        ));

    // 3. Break suppresses Slugger on Enchant Totem creep kill.
    s.hero(es).refresh_hero(true, true);
    s.break_passives(es, 2.5.s());
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    let c_brk = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.advance(100.ms());
    s.unit(c_brk).root_self(15.s()).disarm_self(15.s());
    s.hero(es).damage_on(c_brk, 520, Dk::Pure);
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.hero(es).attack(c_brk).until_death_of(c_brk);
    s.hero(es).stop();
    s.advance(0.6.s());
    s.observe_damage_since(m_brk, foe_back).assert_eq(0);
    s.wait_status_end(es, Sf::BROKEN);

    // 4. L10 Enchant Totem hero kill launches slain hero body into foe_back (~235 magical damage).
    s.hero(es).level(10).refresh_hero(true, true);
    s.hero(foe_victim).at(arena_east(130)).set_pools(5, 100);
    s.hero(foe_back).refresh_hero(true, true);
    s.advance(100.ms());
    let m_hero = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.hero(es).attack(foe_victim).until_death_of(foe_victim);
    s.hero(es).stop();
    s.advance(0.6.s());
    // (135 + 15*10 + 620*0.07) * 0.715 = 328.4 * 0.715 = 234.8.
    s.observe_damage_since(m_hero, foe_back)
        .assert_in(Interval::data(
            "L10 Slugger hero body magical damage on Lina",
            226..=245,
        ));
}

// =============================================================================
// 2. Fissure (Q) & Shard
// =============================================================================

/// Fissure rank sweep (ranks 1..4):
/// - Mana 115 / 120 / 125 / 130, CD 18 / 17 / 16 / 15s, cast point 0.69s, range 1600u.
/// - Magical damage 100 / 160 / 220 / 280 (on Lina 28.5% MR: 71 / 114 / 157 / 200).
/// - Stun duration 1.0 / 1.2 / 1.4 / 1.6s; pushes unit off Fissure line (<= 300u).
#[test]
fn earthshaker_fissure_rank_sweep_mana_cd_damage_stun_and_push() {
    let cases: [(u8, i32, u64, i32, i32, u64, u64); 4] = [
        // (rank, mana_cost, cd_s, dmg_lo, dmg_hi, stun_ms, wall_ms)
        (1, 115, 18, 70, 74, 1000, 6500),
        (2, 120, 17, 112, 117, 1200, 7000),
        (3, 125, 16, 155, 160, 1400, 7500),
        (4, 130, 15, 198, 204, 1600, 8000),
    ];
    let (mut s, [es, foe]) = duel(me().level(7), lina_at(600).item("item_heart"));
    // L7 ES: INT 18 + 6*2.1 = 30.6 (floor 30 -> max_mana 75 + 360 = 435).
    let max_mana = 435;

    for (rank, mana_cost, cd_s, dmg_lo, dmg_hi, stun_ms, wall_ms) in cases {
        s.hero(es).learn(Ab::FISSURE, 1).refresh_hero(true, true);
        s.hero(foe).at(arena_east(600)).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(es)
            .cast_on(Ab::FISSURE, arena_east(600))
            .until_effect(foe, Ef::FISSURE_STUN);
        s.observe(es).mana.assert_in(Interval::data(
            &format!("Fissure R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 2),
        ));
        s.observe(es)
            .ability(Ab::FISSURE)
            .cooldown
            .assert_in(Interval::data(
                &format!("Fissure R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::FISSURE)
            .assert_in(Interval::data(
                &format!("Fissure R{rank} magical damage on Lina"),
                dmg_lo..=dmg_hi,
            ));
        // Unit on Fissure line is pushed aside within <= 300u.
        s.observe(foe)
            .pos
            .assert_outside(arena_east(600), fixed!(10));
        s.observe(foe).pos.assert_within(
            arena_east(600),
            Interval::data("Fissure max push <= 300u", fixed!(0)..=fixed!(300)),
        );

        // Stun timeline: still stunned at (stun_ms - 250ms), unstunned at (stun_ms + 250ms).
        s.advance((stun_ms - 250).ms());
        s.observe(foe).stunned.assert_true();
        s.advance(500.ms());
        s.observe(foe).stunned.assert_false();
        // Wait for the Fissure wall to expire before placing foe back at east(600) for the next rank.
        if rank < 4 {
            s.advance((wall_ms - stun_ms + 300).ms());
        }
    }
}

/// Fissure wall blocking, dispel rules, BKB, and talents:
/// - Basic dispel does NOT remove Fissure stun; Strong dispel DOES.
/// - Wall blocks walking across while active and allows crossing after 6.5s expiry.
/// - BKB blocks Fissure stun while 40% magical damage passes through.
/// - L10L (`special_bonus_unique_earthshaker_4`, +75 dmg -> 355 at R4 -> ~254 on Lina) and
///   L15R (`special_bonus_unique_earthshaker_3`, +200 range -> 1800) hit foe 1700u away without moving.
#[test]
fn earthshaker_fissure_wall_dispel_bkb_and_talents() {
    let (mut s, [es, foe]) = arena_passive([
        me().at(arena_east(-350)).level(15).learn(Ab::FISSURE, 1),
        lina_at(600).items(["item_heart", "item_black_king_bar"]),
    ]);

    // 1. Basic dispel does NOT clear Fissure stun; Strong dispel DOES.
    s.hero(es)
        .cast_on(Ab::FISSURE, arena_east(600))
        .until_effect(foe, Ef::FISSURE_STUN);
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, true, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();

    // 2. Wall blocks walking north -> south while active (stays north of y=-20), clears after 6.5s.
    let north = arena_offset(600, 150);
    let south = arena_offset(600, -150);
    s.hero(foe).at(north).move_to(south);
    s.advance(1.1.s());
    s.observe(foe).pos.assert_outside(south, fixed!(120));

    s.advance(6.2.s());
    s.hero(foe).at(north).move_to(south).until_arrived();
    s.observe(foe).pos.assert_within(
        south,
        Interval::data("Walked across after wall expiry", fixed!(0)..=fixed!(25)),
    );

    // 3. L10L (+75 dmg) + L15R (+200 range -> 1800): R4 Fissure hits foe 1700u away (east(-350) -> east(1350))
    // without Earthshaker walking east!
    s.hero(es)
        .learn(Ab::FISSURE, 3)
        .talent("special_bonus_unique_earthshaker_4")
        .talent("special_bonus_unique_earthshaker_3")
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(1350)).refresh_hero(true, true);
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::FISSURE, arena_east(1350))
        .until_effect(foe, Ef::FISSURE_STUN);
    s.observe(es).pos.assert_eq(arena_east(-350));
    // (280 + 75) * 0.715 = 253.8 -> 252..256.
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::FISSURE)
        .assert_in(Interval::data(
            "R4 + L10L (+75) Fissure at 1700u",
            250..=258,
        ));

    // 4. BKB blocks Fissure stun while taking 40% magical damage (355 * 0.715 * 0.40 = 101.5).
    // Wait for the R4 wall (8.0s) to expire before placing foe on east(400).
    s.dispel(foe, true, false);
    s.advance(8.3.s());
    s.hero(es).refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::FISSURE, arena_east(400))
        .until_cast();
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::FISSURE)
        .assert_in(Interval::data(
            "R4 + L10L Fissure 40% magical dmg through BKB",
            98..=106,
        ));
}

/// Fissure Shard:
/// - Reduces Fissure CD by -2s (18s -> 16s at R1).
/// - Triggers Aftershock along active Fissure on Enchant Totem cast 900u away, dealing full
///   Aftershock damage (65 -> ~46 on Lina) and 50% stun duration (0.5s at R1 Aftershock).
/// - Earthshaker is still blocked by his own Fissure wall in Dota 7.42a (`build 7029`).
#[test]
fn earthshaker_fissure_shard_cd_aftershock_along_wall_and_self_blocking() {
    let (mut s, [es, foe]) = duel(
        me().level(4)
            .skills(&[
                (Ab::FISSURE, 1),
                (Ab::ENCHANT_TOTEM, 1),
                (Ab::AFTERSHOCK, 1),
            ])
            .shard(),
        lina_at(900).item("item_heart"),
    );

    s.hero(es)
        .cast_on(Ab::FISSURE, arena_east(900))
        .until_cast();
    // Shard Fissure R1 CD: 18 - 2 = 16s.
    s.observe(es)
        .ability(Ab::FISSURE)
        .cooldown
        .assert_in(Interval::data(
            "Shard R1 Fissure 16s CD",
            15.6.s()..=16.0.s(),
        ));

    // Wait for Fissure stun to end, then Enchant Totem at ARENA_WEST (900u from foe) procs Aftershock along Fissure!
    s.wait_effect_end(foe, Ef::FISSURE_STUN);
    let mark = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_damage_on(foe);
    s.observe(foe).stunned.assert_true();
    // R1 Aftershock 65 * 0.715 = 46.5.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_in(Interval::data(
            "Shard Fissure Aftershock R1 damage",
            44..=49,
        ));
    // 50% stun duration (0.5s): still stunned at 0.25s, unstunned at 0.7s.
    s.advance(250.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(450.ms());
    s.observe(foe).stunned.assert_false();

    // Earthshaker himself is still blocked by his own Shard Fissure wall.
    let north = arena_offset(650, 160);
    let south = arena_offset(650, -160);
    s.hero(es).at(north).move_to(south);
    s.advance(1.2.s());
    s.observe(es).pos.assert_outside(south, fixed!(120));
}

// =============================================================================
// 3. Enchant Totem (W) & Scepter
// =============================================================================

/// Enchant Totem rank sweep (ranks 1..4) + talents + bonus damage non-scaling + dispel + evasion:
/// - Mana 45 / 55 / 65 / 75, CD 5s (-1.5s L25L -> 3.5s), +100% / +200% / +300% / +400% (+65% L20L -> +465%)
///   of BASE attack damage only (Demon Edge +40 bonus damage is NOT multiplied).
/// - +100 attack range (hits at 220u without walking), consumed on hit, basic dispellable.
/// - Does NOT grant True Strike (misses Windrun and keeps buff intact on miss).
#[test]
fn earthshaker_enchant_totem_rank_sweep_talents_dispel_and_no_true_strike() {
    let cases: [(u8, i32, i32); 4] = [
        // (rank, mana_cost, pct_bonus)
        (1, 45, 100),
        (2, 55, 200),
        (3, 65, 300),
        (4, 75, 400),
    ];
    let (mut s, [es, foe, wr]) = arena_facing([
        me().level(25)
            .item("item_demon_edge")
            .held()
            .no_auto_attack(),
        lina_at(220).item("item_heart").passive(),
        Seat::dire(Hero::WINDRUNNER)
            .east(120)
            .learn(Ab::WINDRUN, 1)
            .passive(),
    ]);
    // L25 ES: STR 22 + 24*3.7 = 110.8 (floor 110) -> base avg dmg 34 + 110 = 144 (+40 Demon Edge = 184).
    // INT 18 + 24*2.1 = 68.4 (floor 68) -> max_mana 75 + 816 = 891.
    let base_dmg = 144;
    let max_mana = 891;

    for (rank, mana_cost, pct) in cases {
        s.hero(es)
            .learn(Ab::ENCHANT_TOTEM, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
        s.observe(es).mana.assert_in(Interval::data(
            &format!("Enchant Totem R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 2),
        ));
        s.observe(es)
            .ability(Ab::ENCHANT_TOTEM)
            .cooldown
            .assert_in(Interval::data("Enchant Totem 5.0s CD", 4.7.s()..=5.0.s()));
        // Base damage * (1 + pct/100) + 40 flat Demon Edge (NOT multiplied!).
        s.observe(es).attack_damage.assert_in(Interval::data(
            &format!("Enchant Totem R{rank} +{pct}% base dmg + 40 flat"),
            (base_dmg * (100 + pct) / 100 + 38)..=(base_dmg * (100 + pct) / 100 + 42),
        ));
        // Basic enemy dispel removes Enchant Totem buff.
        s.dispel(es, false, true);
        s.advance(50.ms());
        s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_false();
    }

    // L20L (+65% -> +465% base dmg) + L25L (-1.5s CD -> 3.5s).
    s.hero(es)
        .talent("special_bonus_unique_earthshaker_totem_damage")
        .talent("special_bonus_unique_earthshaker")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.observe(es)
        .ability(Ab::ENCHANT_TOTEM)
        .cooldown
        .assert_in(Interval::data(
            "L25L Enchant Totem 3.5s CD",
            3.2.s()..=3.5.s(),
        ));
    // 144 * 5.65 + 40 = 853.
    s.observe(es).attack_damage.assert_in(Interval::data(
        "R4 + L20L (+465%) base dmg + 40 flat",
        848..=858,
    ));

    // Does NOT grant True Strike: attacking Windrunning WR misses (0 damage) and keeps buff!
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m_miss = s.checkpoint();
    s.hero(es).attack(wr);
    s.advance(0.8.s());
    s.hero(es).stop();
    s.observe_damage_since(m_miss, wr).assert_eq(0);
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_true();

    // Attacking Lina at 220u lands via +100 bonus attack range without walking and consumes buff!
    let m_hit = s.checkpoint();
    s.hero(es).attack(foe).until_damage_on(foe);
    s.hero(es).stop();
    s.observe(es).pos.assert_eq(ARENA_WEST);
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_false();
    // ~853 / 1.21 = 705 physical damage.
    s.observe_damage_since(m_hit, foe).assert_in(Interval::data(
        "L25 + L20L Enchant Totem hit on Lina",
        670..=740,
    ));
}

/// Scepter Enchant Totem:
/// - Self-cast (`cast_on(ENCHANT_TOTEM, es)`) empowers in place & triggers Aftershock without leaping.
/// - Point-target leap travels 550u in 0.8s and triggers Aftershock on landing.
/// - Scepter grants 50% Cleave hitting enemies behind the primary target.
#[test]
fn earthshaker_enchant_totem_scepter_self_cast_leap_and_cleave() {
    let (mut s, [es, foe_front, foe_back]) = arena_facing([
        me().level(10)
            .skills(&[(Ab::ENCHANT_TOTEM, 4), (Ab::AFTERSHOCK, 1)])
            .scepter()
            .held()
            .no_auto_attack(),
        lina_at(650).item("item_heart").passive(),
        Seat::dire(Hero::LINA)
            .east(850)
            .item("item_heart")
            .passive(),
    ]);

    // 1. Self-cast empowers in place without leaping.
    s.hero(es).cast_on(Ab::ENCHANT_TOTEM, es).until_cast();
    s.observe(es).pos.assert_eq(ARENA_WEST);
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_true();

    // 2. Point-target leap lands at east(550) (100u from foe_front) and triggers Aftershock on landing!
    s.hero(es).refresh_hero(true, true);
    let m_leap = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::ENCHANT_TOTEM, arena_east(550))
        .until_damage_on(foe_front);
    s.observe(es).pos.assert_within(
        arena_east(550),
        Interval::data(
            "Scepter Enchant Totem leap destination",
            fixed!(0)..=fixed!(15),
        ),
    );
    s.observe(foe_front).stunned.assert_true();
    s.observe_damage_since(m_leap, foe_front)
        .by_ability(Ab::AFTERSHOCK)
        .assert_in(Interval::data("Landing Aftershock R1 damage", 44..=49));

    // 3. Scepter 50% Cleave hits foe_back (200u behind foe_front) when Earthshaker attacks foe_front!
    let m_cleave = s.checkpoint();
    s.hero(es).attack(foe_front).until_damage_on(foe_front);
    s.hero(es).stop();
    s.advance(100.ms());
    // L10 ES R4 Totem dmg ~89 * 5 = 445 -> 50% cleave = 222 raw -> 222 / 1.21 = ~183 on Lina!
    s.observe_damage_since(m_cleave, foe_back)
        .assert_in(Interval::data(
            "Scepter Enchant Totem 50% cleave on behind Lina",
            165..=205,
        ));
}

/// Live Dota 7029: Root (Rod of Atos) blocks point-target Scepter Enchant Totem leap (`pos` stays
/// at `ARENA_WEST`, Enchant Totem is NOT cast), while self-cast (`cast_on(ENCHANT_TOTEM, es)`) still
/// works in place while Rooted.
#[test]
fn earthshaker_scepter_enchant_totem_point_leap_blocked_by_root() {
    let (mut s, [es, foe]) = arena_passive([
        me().level(10)
            .skills(&[(Ab::ENCHANT_TOTEM, 4), (Ab::AFTERSHOCK, 1)])
            .scepter(),
        lina_at(650).item("item_rod_of_atos"),
    ]);

    // Control (passes in both engines): Rod of Atos roots ES, and self-cast Enchant Totem works in place while Rooted.
    s.hero(foe)
        .use_item_on("item_rod_of_atos", es)
        .until_effect(es, Ef::ROD_OF_ATOS_DEBUFF);
    s.observe(es).rooted.assert_true();
    s.hero(es).cast_on(Ab::ENCHANT_TOTEM, es).until_cast();
    s.observe(es).pos.assert_eq(ARENA_WEST);
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_true();

    // Clear buff, re-root ES, and test point-target leap while Rooted.
    s.dispel(es, false, true);
    s.hero(es).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on("item_rod_of_atos", es)
        .until_effect(es, Ef::ROD_OF_ATOS_DEBUFF);
    s.observe(es).rooted.assert_true();

    // Live Dota 7029: point-target leap is blocked while rooted (stays at ARENA_WEST, no buff).
    // Wait 1.1s (> 0.5s cast point, well into leap) so that a leap would show, still rooted.
    s.hero(es)
        .try_cast_on(Ab::ENCHANT_TOTEM, arena_east(500))
        .allow_rejected();
    s.advance(1.1.s());
    s.observe(es).pos.assert_eq(ARENA_WEST);
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_false();
}

// =============================================================================
// 4. Aftershock (E)
// =============================================================================

/// Aftershock rank sweep (ranks 1..4) + L15L talent + Gleipnir + Break + BKB + item non-trigger:
/// - Damage: 65 / 90 / 115 / 140 (+50 L15L `special_bonus_unique_earthshaker_6` -> 190).
/// - Stun: 1.0 / 1.1 / 1.2 / 1.3s (Strong dispellable only).
/// - Radius 350u (Gleipnir -> 410u). Items (Shiva's Guard) do NOT trigger Aftershock.
/// - Break suppresses Aftershock; BKB blocks stun while taking 40% magical damage.
#[test]
fn earthshaker_aftershock_rank_sweep_talent_gleipnir_break_bkb_and_items() {
    let cases: [(u8, i32, i32, u64); 4] = [
        // (rank, dmg_lo, dmg_hi, stun_ms)
        (1, 44, 49, 1000),
        (2, 62, 67, 1100),
        (3, 80, 85, 1200),
        (4, 98, 103, 1300),
    ];
    let (mut s, [es, foe]) = arena_passive([
        me().level(15)
            .learn(Ab::ENCHANT_TOTEM, 1)
            .item("item_shivas_guard"),
        lina_at(250).items(["item_heart", "item_black_king_bar"]),
    ]);

    // 1. Rank sweep R1..R4.
    for (rank, dmg_lo, dmg_hi, stun_ms) in cases {
        s.hero(es).learn(Ab::AFTERSHOCK, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(es).cast(Ab::ENCHANT_TOTEM).until_damage_on(foe);
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::AFTERSHOCK)
            .assert_in(Interval::data(
                &format!("Aftershock R{rank} damage on Lina"),
                dmg_lo..=dmg_hi,
            ));
        s.advance((stun_ms - 250).ms());
        s.observe(foe).stunned.assert_true();
        s.advance(500.ms());
        s.observe(foe).stunned.assert_false();
    }

    // 2. Active item (Shiva's Guard) does NOT trigger Aftershock; let its expanding ring finish before step 3.
    let m_item = s.checkpoint();
    s.hero(es).use_item("item_shivas_guard").until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_item, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_eq(0);
    s.advance(2.5.s());

    // 3. L15L (+50 dmg -> 190 * 0.715 = 136) + Gleipnir (+60 AoE -> 410u hits foe at 390u!).
    s.hero(foe).at(arena_east(390)).refresh_hero(true, true);
    s.hero(es)
        .talent("special_bonus_unique_earthshaker_6")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_in(Interval::data(
            "R4 + L15L (+50) Aftershock at 390u via Gleipnir",
            133..=140,
        ));
    s.dispel(foe, true, false);

    // 4. Break disables Aftershock completely (0 dmg, no stun).
    s.hero(es).refresh_hero(true, true);
    s.break_passives(es, 2.s());
    let m_brk = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_eq(0);
    s.wait_status_end(es, Sf::BROKEN);

    // 5. BKB blocks Aftershock stun while taking 40% magical damage (190 * 0.715 * 0.40 = 54.3).
    s.hero(es).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_in(Interval::data(
            "R4 + L15L Aftershock 40% magical dmg through BKB",
            51..=58,
        ));
}

// =============================================================================
// 5. Echo Slam (R)
// =============================================================================

/// Echo Slam rank sweep (ranks 1..3) + isolated hero vs 2 heroes vs creeps vs Manta illusions:
/// - Mana 150 / 200 / 250, CD 125 / 115 / 105s, initial 100 / 140 / 180, echo 60 / 80 / 100.
/// - Isolated hero takes initial ONLY (0 self-echoes).
/// - 2 enemy heroes bounce 2 echoes to each other; creeps and Manta illusions emit 1 echo each!
#[test]
fn earthshaker_echo_slam_rank_sweep_hero_creep_and_illusion_echoes() {
    let cases: [(u8, i32, u64, i32, i32); 3] = [
        // (rank, mana, cd_s, isolated_lo, isolated_hi)
        (1, 150, 125, 70, 74),
        (2, 200, 115, 98, 103),
        (3, 250, 105, 126, 132),
    ];
    let (mut s, [es, foe1, foe2]) = arena_passive([
        me().level(18),
        lina_at(450).items(["item_heart", "item_manta"]),
        Seat::dire(Hero::LINA).east(1400).item("item_heart"), // out of 700u range during isolated sweep
    ]);
    // L18 ES: INT 18 + 17*2.1 = 53.7 (floor 53 -> max_mana 75 + 636 = 711).
    let max_mana = 711;

    // 1. Isolated hero rank sweep: initial damage ONLY (0 self-echoes).
    for (rank, mana_cost, cd_s, lo, hi) in cases {
        s.hero(es).learn(Ab::ECHO_SLAM, 1).refresh_hero(true, true);
        s.hero(foe1).refresh_hero(true, true);
        s.advance(100.ms());
        let mark = s.checkpoint();
        s.hero(es).cast(Ab::ECHO_SLAM).until_cast();
        s.observe(es).mana.assert_in(Interval::data(
            &format!("Echo Slam R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 2),
        ));
        s.observe(es)
            .ability(Ab::ECHO_SLAM)
            .cooldown
            .assert_in(Interval::data(
                &format!("Echo Slam R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));
        s.advance(0.6.s());
        s.observe_damage_since(mark, foe1)
            .by_ability(Ab::ECHO_SLAM)
            .assert_in(Interval::data(
                &format!("Isolated R{rank} Echo Slam initial only"),
                lo..=hi,
            ));
    }

    // 2. Two heroes + 2 melee creeps at R3:
    // Each hero gets initial (180) + 2 hero echoes (200) + 2 creep echoes (200) = 580 raw * 0.715 = 415!
    s.hero(foe2)
        .at(arena_offset(450, 120))
        .refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    let c1 = s.spawn_demo_melee_creep(es, Team::Dire, arena_offset(350, 80));
    let c2 = s.spawn_demo_melee_creep(es, Team::Dire, arena_offset(350, -80));
    s.unit(c1).root_self(10.s()).disarm_self(10.s());
    s.unit(c2).root_self(10.s()).disarm_self(10.s());
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    let m_multi = s.checkpoint();
    s.hero(es).cast(Ab::ECHO_SLAM).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_multi, foe1)
        .by_ability(Ab::ECHO_SLAM)
        .assert_in(Interval::data(
            "R3 Echo Slam: 180 initial + 2 hero + 2 creep echoes = 580 raw",
            406..=424,
        ));
    s.observe_damage_since(m_multi, foe2)
        .by_ability(Ab::ECHO_SLAM)
        .assert_in(Interval::data(
            "R3 Echo Slam on 2nd hero: 580 raw",
            406..=424,
        ));

    // 3. Manta illusions emit 1 echo each (2 illusions -> 180 + 2*100 = 380 raw * 0.7025 = 267 on foe1;
    // c1 and c2 already died from the 580 raw Echo Slam above; move foe2 out of 700u range).
    s.hero(foe2).at(arena_east(1400));
    s.hero(foe1).refresh_hero(true, true);
    s.hero(foe1).use_item("item_manta").until_cast();
    s.advance(250.ms());
    s.hero(es).refresh_hero(true, true);
    let m_manta = s.checkpoint();
    s.hero(es).cast(Ab::ECHO_SLAM).until_cast();
    s.advance(1.2.s());
    // Lina + Manta (+10 INT -> MR 29.75%): 380 * 0.7025 = 267 (vs 580 * 0.7025 = 407 if illusions gave 2 echoes!).
    s.observe_damage_since(m_manta, foe1)
        .by_ability(Ab::ECHO_SLAM)
        .assert_in(Interval::data(
            "R3 Echo Slam with 2 Manta illusions (1 echo each = 380 raw)",
            258..=280,
        ));
}

/// Echo Slam talents, items, BKB, Gleipnir, and Refresher double-cast:
/// - L20R (`special_bonus_unique_earthshaker_2`): +45 echo damage (100 -> 145 at R3).
/// - L25R (`special_bonus_unique_earthshaker_echo_cd`): -50% CD (105s -> 52.5s), stacking
///   multiplicatively with Octarine Core (-20% -> 42.0s!).
/// - Gleipnir (+60 AoE -> 760u) reaches foe at 735u; Kaya (+6%) amps Echo Slam; BKB cuts by 60%.
#[test]
fn earthshaker_echo_slam_talents_octarine_gleipnir_kaya_bkb_and_refresher() {
    let (mut s, [es, foe1, foe2]) = arena_passive([
        me().level(25)
            .learn(Ab::ECHO_SLAM, 3)
            .talent("special_bonus_unique_earthshaker_2")
            .talent("special_bonus_unique_earthshaker_echo_cd")
            .items([
                "item_octarine_core",
                "item_gungir",
                "item_kaya",
                "item_refresher",
            ]),
        lina_at(500).items(["item_heart", "item_heart", "item_black_king_bar"]),
        Seat::dire(Hero::LINA)
            .east(735) // > 700u base, < 760u Gleipnir!
            .items(["item_heart", "item_heart"]),
    ]);

    // 1. Cast Echo Slam with L20R (+45 echo -> 145), L25R (-50% CD) + Octarine (-20%) = 42.0s CD,
    // Gleipnir catching foe2 at 735u, and Kaya (+6% spell amp):
    // foe1 & foe2 each receive (180 + 2*145) = 470 * 1.06 * 0.715 = 356!
    let m1 = s.checkpoint();
    s.hero(es).cast(Ab::ECHO_SLAM).until_cast();
    s.observe(es)
        .ability(Ab::ECHO_SLAM)
        .cooldown
        .assert_in(Interval::data(
            "R3 Echo Slam * 0.50 (L25R) * 0.80 (Octarine) = 42.0s",
            41.5.s()..=42.2.s(),
        ));
    s.advance(1.2.s());
    s.observe_damage_since(m1, foe1)
        .by_ability(Ab::ECHO_SLAM)
        .assert_in(Interval::data(
            "R3 + L20R + Kaya Echo Slam on foe1",
            346..=366,
        ));
    s.observe_damage_since(m1, foe2)
        .by_ability(Ab::ECHO_SLAM)
        .assert_in(Interval::data(
            "R3 + L20R + Kaya Echo Slam via Gleipnir at 735u on foe2",
            346..=366,
        ));

    // 2. Refresher double-cast while foe1 pops BKB: foe1 takes 40% (~142), foe2 takes full (~356)!
    s.hero(es).use_item("item_refresher").until_cast();
    s.hero(foe1).use_item("item_black_king_bar").until_cast();
    let m2 = s.checkpoint();
    s.hero(es).cast(Ab::ECHO_SLAM).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m2, foe1)
        .by_ability(Ab::ECHO_SLAM)
        .assert_in(Interval::data(
            "Refreshed R3 + L20R + Kaya Echo Slam through BKB 60% MR",
            135..=150,
        ));
    s.observe_damage_since(m2, foe2)
        .by_ability(Ab::ECHO_SLAM)
        .assert_in(Interval::data(
            "Refreshed R3 + L20R + Kaya Echo Slam on foe2",
            346..=366,
        ));
}

// =============================================================================
// 6. Meta-review probes
// =============================================================================

/// An invisible enemy hero (Shadow Blade, Earthshaker has no True Sight) is still hit by Echo
/// Slam and still emits its 2 hero echoes: the visible Lina takes `180 + 2 * 100 = 380` raw
/// (`380 * 0.715 = 271.7`, 273 as each damage instance rounds), the invisible one the same.
#[test]
fn earthshaker_echo_slam_invisible_hero_still_takes_and_emits_echoes() {
    let (mut s, [es, foe1, foe2]) = arena_passive([
        me().level(18).learn(Ab::ECHO_SLAM, 3),
        lina_at(450).item("item_heart"),
        Seat::dire(Hero::LINA)
            .offset(450, 150)
            .items(["item_heart", "item_invis_sword"]),
    ]);
    s.hero(foe2).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(foe2).invisible.assert_true();

    let mark = s.checkpoint();
    s.hero(es).cast(Ab::ECHO_SLAM).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(mark, foe1)
        .by_ability(Ab::ECHO_SLAM)
        .assert_eq(273);
    s.observe_damage_since(mark, foe2)
        .by_ability(Ab::ECHO_SLAM)
        .assert_eq(273);
}

/// Dota leaves the ally 110 units to the side of Fissure in place.
#[test]
fn fissure_leaves_nearby_allies_outside_its_wall_in_place() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;
    use dotaoss_testkit::arena_offset;

    let at = arena_offset(90, 110);
    let (mut s, [shaker, axe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .learn(Ab::FISSURE, 1)
            .passive(),
        Seat::rad(HeroId::AXE).at(at).passive(),
    ])
    .build();
    s.hero(shaker)
        .cast_on(Ab::FISSURE, arena_east(400))
        .until_cast();
    s.advance(166.ms());
    s.observe(axe).pos.assert_eq(at);
}

/// Dota leaves Scepter Enchant Totem ready after a no-target order.
/// `crates/dotaoss_server/src/game/systems/earthshaker.rs:161` applies the Enchant Totem buff
/// before validating the upgraded spell's target. Rule class is upgraded cast targeting.
#[test]
fn scepter_enchant_totem_requires_a_targeted_order() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [shaker]) = TestServer::arena([Seat::rad(HeroId::EARTHSHAKER)
        .learn(Ab::ENCHANT_TOTEM, 1)
        .scepter()
        .passive()])
    .build();
    s.hero(shaker).try_cast(Ab::ENCHANT_TOTEM).allow_rejected();
    s.advance(800.ms());
    s.observe(shaker)
        .ability(Ab::ENCHANT_TOTEM)
        .cooldown
        .assert_eq(0.s());
}

/// Fissure moves who stands in its ridge straight out of it: 81 units from its line, by the
/// shorter way, and leaves alone who is that far off already.
#[test]
fn earthshaker_fissure_moves_its_victims_81_units_straight_off_its_line() {
    let (mut s, [es, in_ridge, beside_it]) = arena_passive([
        me().level(7).skills(&[(Ab::FISSURE, 4)]),
        lina_at(700).at(arena_offset(700, 40)).item("item_heart"),
        lina_at(900).at(arena_offset(900, -90)).item("item_heart"),
    ]);
    let cast = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::FISSURE, arena_east(1000))
        .until_effect(in_ridge, Ef::FISSURE_STUN);
    s.advance(500.ms());
    // Control: both are hit and stunned.
    for lina in [in_ridge, beside_it] {
        s.observe(lina).stunned.assert_true();
        s.observe_damage_since(cast, lina)
            .by_ability(Ab::FISSURE)
            .assert_in(Interval::data("280 * 0.715", 199..=201));
    }
    let settled = || Interval::data("the rounding of a hull", fixed!(0)..=fixed!(2));
    s.observe(in_ridge)
        .pos
        .assert_within(arena_offset(700, 81), settled());
    s.observe(beside_it)
        .pos
        .assert_within(arena_offset(900, -90), settled());
}

/// Off-axis Fissure casts (3, 11, 23 degrees) push both off-line and exact-on-line victims
/// straight perpendicular off the ridge (81u from the line, <= 2u drift along the cast ray),
/// rather than falling back to `find_clear_space` ring spots 13..29u along the line.
#[test]
fn earthshaker_fissure_off_axis_casts_push_victims_straight_perpendicular() {
    let angles: [(i32, i32, &str); 3] = [
        (1000, 52, "3 deg"),
        (1000, 194, "11 deg"),
        (1000, 424, "23 deg"),
    ];
    for (ax, ay, label) in angles {
        let len = (i64::from(ax) * i64::from(ax) + i64::from(ay) * i64::from(ay)).isqrt();
        let dx_milli = i64::from(ax) * 1000 / len;
        let dy_milli = i64::from(ay) * 1000 / len;
        let off_x = (dx_milli * 600 - dy_milli * 40) / 1000;
        let off_y = (dy_milli * 600 + dx_milli * 40) / 1000;
        let on_x = (dx_milli * 800) / 1000;
        let on_y = (dy_milli * 800) / 1000;

        let (mut s, [es, off_line, on_line]) = arena_passive([
            me().level(7).skills(&[(Ab::FISSURE, 4)]),
            lina_at(600)
                .at(arena_offset(off_x as i32, off_y as i32))
                .item("item_heart"),
            lina_at(800)
                .at(arena_offset(on_x as i32, on_y as i32))
                .item("item_heart"),
        ]);
        let before_off = s.view(off_line).pos;
        let before_on = s.view(on_line).pos;
        s.hero(es)
            .cast_on(Ab::FISSURE, arena_offset(ax, ay))
            .until_effect(off_line, Ef::FISSURE_STUN);
        s.advance(100.ms());

        let es_view = s.view_of(es);
        let wall = es_view
            .ground_zones
            .iter()
            .find(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::FISSURE))
            .expect("active Fissure wall in view");
        let dotaoss_proto::ZoneShape::Wall { end, .. } = wall.shape else {
            panic!("expected Wall shape for Fissure");
        };
        let start = wall.at;
        let wx = i128::from(end.x.raw) - i128::from(start.x.raw);
        let wy = i128::from(end.y.raw) - i128::from(start.y.raw);
        let wlen = (wx * wx + wy * wy).isqrt().max(1);
        let one = i128::from(Fixed::ONE.raw);

        for (case_name, handle, before) in [
            ("40u off-line", off_line, before_off),
            ("exact on-line", on_line, before_on),
        ] {
            let after = s.view(handle).pos;
            let mvx = i128::from(after.x.raw) - i128::from(before.x.raw);
            let mvy = i128::from(after.y.raw) - i128::from(before.y.raw);
            let along_drift = (mvx * wx + mvy * wy).abs() / wlen;
            assert!(
                along_drift <= 2 * one,
                "{label} ({case_name}): victim drifted {:.2}u along Fissure instead of pushing straight perpendicular",
                along_drift as f64 / one as f64
            );

            let apx = i128::from(after.x.raw) - i128::from(start.x.raw);
            let apy = i128::from(after.y.raw) - i128::from(start.y.raw);
            let perp_dist = (apx * wy - apy * wx).abs() / wlen;
            assert!(
                (79 * one..=83 * one).contains(&perp_dist),
                "{label} ({case_name}): expected ~81u perpendicular clearance, got {:.2}u",
                perp_dist as f64 / one as f64
            );
        }
    }
}

/// Aghanim's Shard: "releases an Aftershock along its path ... when Earthshaker casts another
/// ability". Fissure is not another one.
#[test]
fn earthshaker_shard_fissure_releases_no_aftershock_by_its_own_cast() {
    let (mut s, [es, foe]) = arena_passive([
        me().level(12)
            .skills(&[
                (Ab::FISSURE, 4),
                (Ab::ENCHANT_TOTEM, 1),
                (Ab::AFTERSHOCK, 4),
            ])
            .shard(),
        lina_at(1000).item("item_heart"),
    ]);
    let own = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::FISSURE, arena_east(1000))
        .until_effect(foe, Ef::FISSURE_STUN);
    s.advance(500.ms());
    // dotaoss deals the 140 of rank 4 to a Lina 1000 units away.
    s.observe_damage_since(own, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_eq(0);

    // Control: another ability does release it.
    let other = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(other, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_in(Interval::data("140 * 0.715", 99..=101));
}

/// Aghanim's Scepter: the leap to a point has no cast point (the 0.5 s are the totem's in place).
#[test]
fn earthshaker_scepter_totem_leaps_at_once() {
    let (mut s, [es, foe]) = arena_passive([
        me().level(10)
            .skills(&[(Ab::ENCHANT_TOTEM, 4), (Ab::AFTERSHOCK, 1)])
            .scepter(),
        lina_at(900).item("item_heart"),
    ]);
    s.advance(200.ms());
    let leap = s.checkpoint();
    s.hero(es).cast_on(Ab::ENCHANT_TOTEM, arena_east(900));
    s.advance(400.ms());
    // Live he is 200 units on his way; in dotaoss he has not left.
    s.observe(es).pos.assert_outside(ARENA_WEST, fixed!(100));
    // Control: he comes down beside her in both.
    s.advance(1.4.s());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(leap, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_in(Interval::data("65 * 0.715", 46..=47));
}

#[test]
fn earthshaker_totem_blow_is_the_damage_of_the_ability() {
    let (mut s, [es, foe]) = arena_passive([
        me().level(10).skills(&[(Ab::ENCHANT_TOTEM, 4)]),
        lina_at(130).item("item_heart"),
    ]);
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    let blow = s.checkpoint();
    s.hero(es).attack(foe).until_damage_on(foe);
    s.hero(es).stop();
    let whole = || Interval::data("five times 84..=94, through 3.5 armor", 347..=389);
    // Control: the blow landed, five times as hard.
    s.observe_damage_since(blow, foe).total().assert_in(whole());
    // Live: `earthshaker_enchant_totem`. dotaoss: 0 of it, an attack without an ability.
    s.observe_damage_since(blow, foe)
        .by_ability(Ab::ENCHANT_TOTEM)
        .assert_in(whole());
}

/// Aghanim's Scepter Enchant Totem leap grants `modifier_earthshaker_enchant_totem` upon landing,
/// not at cast start. Interrupting the leap mid-air with Eul's Scepter prevents both the Enchant
/// Totem buff and Aftershock.
#[test]
fn earthshaker_scepter_totem_leap_grants_buff_on_landing_not_mid_leap() {
    let (mut s, [es, _foe]) = arena_passive([
        me().level(10)
            .skills(&[(Ab::ENCHANT_TOTEM, 4), (Ab::AFTERSHOCK, 4)])
            .scepter(),
        lina_at(1100).item("item_heart"),
    ]);
    s.advance(200.ms());

    // Control: self-cast Enchant Totem applies the buff right after cast finishes.
    s.hero(es).cast_on(Ab::ENCHANT_TOTEM, es).until_cast();
    s.advance(100.ms());
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_true();

    // Clear buff & reset cooldown, then leap 800 units east.
    s.hero(es).refresh_hero(true, true);
    s.dispel(es, false, true);
    s.advance(100.ms());
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_false();

    s.hero(es).cast_on(Ab::ENCHANT_TOTEM, arena_east(800));
    // At 0.65s both engines are mid-leap (live starts at 0.0s for ~1.0s; dotaoss at 0.5s for ~1.0s).
    s.advance(650.ms());
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_false();

    // Control: after landing, the Enchant Totem buff is active in both engines.
    s.advance(1.2.s());
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_true();
}

/// Interrupting an Aghanim's Scepter Enchant Totem leap mid-air with Eul's Scepter aborts the
/// landing: Earthshaker receives neither the Enchant Totem buff nor Aftershock on nearby foes.
#[test]
fn earthshaker_scepter_totem_interrupted_by_euls_grants_no_buff_or_aftershock() {
    let (mut s, [es, foe]) = arena_passive([
        me().level(10)
            .skills(&[(Ab::ENCHANT_TOTEM, 4), (Ab::AFTERSHOCK, 4)])
            .scepter(),
        lina_at(500).items(["item_cyclone", "item_heart"]),
    ]);
    s.advance(200.ms());

    let leap = s.checkpoint();
    s.hero(es).cast_on(Ab::ENCHANT_TOTEM, arena_east(800));
    s.advance(650.ms());
    // Control: Earthshaker is airborne and has not triggered Aftershock yet.
    s.observe_damage_since(leap, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_eq(0);

    // Enemy interrupts the leap with Eul's Scepter mid-air.
    s.hero(foe).use_item_on("item_cyclone", es).until_cast();
    s.advance(3.2.s());

    // Control: Cyclone has ended and Aftershock never fired.
    s.observe(es).invulnerable.assert_false();
    s.observe_damage_since(leap, foe)
        .by_ability(Ab::AFTERSHOCK)
        .assert_eq(0);
    // Live grants Enchant Totem only on landing, so interrupting mid-leap grants no buff.
    s.observe(es).has_effect(Ef::ENCHANT_TOTEM).assert_false();
}

/// Innate Slugger does not launch a damaging corpse body when Earthshaker kills an enemy hero
/// illusion (such as a Manta Style illusion).
#[test]
fn earthshaker_slugger_does_not_launch_body_on_enemy_illusion_kill() {
    let (mut s, [es, foe_manta, foe_back]) = arena_facing([
        me().level(18)
            .learn(Ab::ENCHANT_TOTEM, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(120, 140))
            .items(["item_manta", "item_heart"])
            .passive(),
        // 500u east: outside Aftershock (350u), well inside Slugger's 800u travel line.
        lina_at(500).item("item_heart").passive(),
    ]);

    // Control: killing a real Dire melee creep at east(120) with Enchant Totem launches a Slugger
    // body into foe_back ((27 + 3*18) + 7%*550 = 119.5 -> ~85 magical dmg on 28.5% MR Lina).
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.advance(100.ms());
    s.unit(creep).root_self(15.s()).disarm_self(15.s());
    s.hero(es).damage_on(creep, 520, Dk::Pure);
    s.advance(100.ms());
    let m_ctrl = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.hero(es).attack(creep).until_death_of(creep);
    s.hero(es).stop();
    s.advance(600.ms());
    s.observe_damage_since(m_ctrl, foe_back)
        .by_ability(Ab::SLUGGER)
        .assert_in(Interval::data("L18 Slugger creep body (~85 dmg)", 78..=94));

    // Spawn enemy Manta illusion at east(120), move real foe_manta away, kill illusion with Totem.
    s.hero(foe_manta).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(foe_manta, 0);
    let ill1 = s.illusion(foe_manta, 1);
    s.unit(ill1).at(arena_offset(-300, 140)).hold();
    s.hero(foe_manta).at(arena_offset(-300, -140)).stop();
    s.unit(ill0).at(arena_east(120)).hold();
    s.hero(es).refresh_hero(true, true);
    s.hero(es).damage_on(ill0, 300, Dk::Pure);
    s.advance(100.ms());

    let m_ill = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.hero(es).attack(ill0).until_death_of(ill0);
    s.hero(es).stop();
    s.advance(600.ms());
    s.observe_damage_since(m_ill, foe_back)
        .by_ability(Ab::SLUGGER)
        .assert_eq(0);
}

mod dotaoss_only {
    use dotaoss_core::{Laying, effect_stat};
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId as Hero};
    use dotaoss_scenarios::Build as _;
    use dotaoss_testkit::{DurationExt, Seat, TestServer};

    /// Live Dota 7.42a (`GetEffectiveCastRange`): Scepter Enchant Totem reports 950 cast range.
    #[test]
    fn earthshaker_scepter_enchant_totem_tells_its_950_leap_range() {
        let (mut s, [es]) = TestServer::arena([Seat::rad(Hero::EARTHSHAKER)
            .level(10)
            .learn(Ab::ENCHANT_TOTEM, 4)])
        .passive()
        .build();
        s.advance(100.ms());
        // Control: without Scepter, Enchant Totem is a no-target self buff with 0 cast range.
        assert_eq!(s.view(es).ability(Ab::ENCHANT_TOTEM).range(), Some(0));

        s.hero(es).scepter();
        s.advance(100.ms());
        assert_eq!(s.view(es).ability(Ab::ENCHANT_TOTEM).range(), Some(950));
    }

    /// Live Dota 7.42a (`GetEffectiveCastRange`): Fissure reports 1600 cast range before the level
    /// 15 right talent (`special_bonus_unique_earthshaker_3`, +200 Fissure range) and 1800 after.
    #[test]
    fn earthshaker_fissure_l15r_tells_1800_cast_range() {
        let (mut s, [es]) =
            TestServer::arena([Seat::rad(Hero::EARTHSHAKER).level(15).learn(Ab::FISSURE, 4)])
                .passive()
                .build();
        s.advance(100.ms());
        // Control: base Fissure range is 1600.
        assert_eq!(s.view(es).ability(Ab::FISSURE).range(), Some(1600));

        s.hero(es).talent("special_bonus_unique_earthshaker_3");
        s.advance(100.ms());
        assert_eq!(s.view(es).ability(Ab::FISSURE).range(), Some(1800));
    }

    /// Live Dota 7.42a: `modifier_earthshaker_enchant_totem` adds +100/200/300/400% base damage
    /// and +100 attack range, which its tooltip stat row should report.
    #[test]
    fn earthshaker_enchant_totem_has_a_stat_row() {
        let row = effect_stat(Ef::ENCHANT_TOTEM, &Laying::unbonused(3));
        assert_eq!(row.map(|s| s.delta.damage_bp), Some(40_000));
    }
}

#[test]
#[ignore = "pv3 RED: an Aftershock victim wears the passive of Earthshaker in place of a stun"]
fn aftershock_victim_wears_the_plain_stun() {
    let (mut s, [shaker, foe]) = TestServer::arena([
        Seat::rad(Hero::EARTHSHAKER)
            .level(18)
            .skills(&[(Ab::AFTERSHOCK, 4), (Ab::ENCHANT_TOTEM, 4)]),
        Seat::dire(Hero::SVEN).east(180).level(10),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(shaker).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe)
        .has_effect(effect("modifier_earthshaker_aftershock"))
        .assert_false();
}
