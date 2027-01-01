//! Wave of Terror (W) tests for Vengeful Spirit:
//! - Ranks 1..=4 damage (60/80/100/120 `by_ability(Ab::WAVE_OF_TERROR)`), CD (16/14/12/10s),
//!   armor reduction (-3/-4/-5/-6), basic dispellable,
//! - Bare width geometry (`wave_width = 325`: hits at 300u, misses at 370u),
//! - Gleipnir does NOT widen `wave_width` on live 7029,
//! - BKB blocks Wave of Terror debuff (60% reduced Magical dmg),
//! - L15R (-3 armor -> -9 total) + L20R (25% steal -> `Ef::WAVE_OF_TERROR_BUFF` formula),
//! - Kaya drop mid-flight uses current spell amp.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

#[test]
fn wave_of_terror_ranks_1_to_4_l15r_width_dispel_and_bkb() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT).level(20).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // L15 Pudge bare armor = 5.4333, bare MR ~30.15% (0.6985x).
    // Ranks 1..=4: dmg 60/80/100/120 -> ~42/56/70/84, CD 16/14/12/10s, armor -3/-4/-5/-6, basic dispellable.
    let foe_base_armor = 5.4333_f64;
    for (cd_secs, arm_red, dmg_lo, dmg_hi) in [
        (16u64, 3.0_f64, 38, 46),
        (14, 4.0, 52, 60),
        (12, 5.0, 65, 75),
        (10, 6.0, 79, 89),
    ] {
        s.hero(vs)
            .learn(Ab::WAVE_OF_TERROR, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(vs)
            .cast_on(Ab::WAVE_OF_TERROR, arena_east(450))
            .until_effect(foe, Ef::WAVE_OF_TERROR);
        s.observe(vs)
            .ability(Ab::WAVE_OF_TERROR)
            .cooldown
            .assert_in(Interval::data(
                "Wave of Terror rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::WAVE_OF_TERROR)
            .assert_in(Interval::data(
                "Wave of Terror rank damage",
                dmg_lo..=dmg_hi,
            ));
        let exp_arm = ((foe_base_armor - arm_red) * 65536.0).round() as i32;
        s.observe(foe).armor.assert_in(Interval::data(
            "Wave of Terror rank armor reduction",
            Fixed { raw: exp_arm - 400 }..=Fixed { raw: exp_arm + 400 },
        ));
        s.dispel(foe, false, false);
        s.observe(foe).has_effect(Ef::WAVE_OF_TERROR).assert_false();
    }

    // L15R (-3 armor -> -9 total: 5.43 - 9 = -3.57).
    s.hero(vs)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true)
        .cast_on(Ab::WAVE_OF_TERROR, arena_east(450))
        .until_effect(foe, Ef::WAVE_OF_TERROR);
    let exp_foe_l15 = ((foe_base_armor - 9.0) * 65536.0).round() as i32;
    s.observe(foe).armor.assert_in(Interval::data(
        "L15R Wave of Terror -9 armor (-3.57)",
        Fixed {
            raw: exp_foe_l15 - 400,
        }..=Fixed {
            raw: exp_foe_l15 + 400,
        },
    ));
    s.dispel(foe, false, false);

    // Bare wave_width = 325 (+24 hull = 349): cast NORTH toward (0, 800):
    // hits at (300, 200), misses at (370, 200).
    s.hero(foe).at(arena_offset(300, 200)).hold();
    s.hero(vs).refresh_hero(true, true);
    let m_in = s.checkpoint();
    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_offset(0, 800))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_in, foe)
        .by_ability(Ab::WAVE_OF_TERROR)
        .assert_in(Interval::data(
            "Bare Wave of Terror hits at (300, 200) (~84)",
            78..=90,
        ));
    s.dispel(foe, false, false);

    s.hero(foe).at(arena_offset(370, 200)).hold();
    s.hero(vs).refresh_hero(true, true);
    let m_out = s.checkpoint();
    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_offset(0, 800))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_out, foe)
        .by_ability(Ab::WAVE_OF_TERROR)
        .assert_eq(0);

    // BKB blocks Wave of Terror armor debuff (and 60% reduces Magical dmg -> ~33).
    s.hero(foe)
        .at(arena_east(450))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(vs).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_east(450))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::WAVE_OF_TERROR)
        .assert_in(Interval::data("R4 Wave of Terror vs BKB (~33)", 29..=38));
    let exp_foe_bkb = (foe_base_armor * 65536.0).round() as i32;
    s.observe(foe).armor.assert_in(Interval::data(
        "BKB blocks Wave of Terror armor shred",
        Fixed {
            raw: exp_foe_bkb - 400,
        }..=Fixed {
            raw: exp_foe_bkb + 400,
        },
    ));
}

#[test]
fn wave_of_terror_width_not_widened_by_gleipnir() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .learn(Ab::WAVE_OF_TERROR, 4)
            .item("item_gungir")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(300, 200))
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // Control: with Gleipnir held, Wave of Terror cast north hits foe at (300, 200) inside bare 325 width.
    let m_in = s.checkpoint();
    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_offset(0, 800))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_in, foe)
        .by_ability(Ab::WAVE_OF_TERROR)
        .assert_in(Interval::data(
            "Control: Wave of Terror hits at (300, 200) (~84)",
            78..=90,
        ));
    s.dispel(foe, false, false);

    // At (370, 200) (outside bare 325+24=349, inside 400+24=424): live 7029 deals 0: the width keeps
    // the bonus there was when the spell was last levelled.
    s.hero(foe).at(arena_offset(370, 200)).hold();
    s.hero(vs).refresh_hero(true, true);
    let m_gl = s.checkpoint();
    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_offset(0, 800))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_gl, foe)
        .by_ability(Ab::WAVE_OF_TERROR)
        .assert_eq(0);
}

#[test]
fn wave_of_terror_l20r_steal_grants_enemy_armor_and_damage() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(20)
            .learn(Ab::WAVE_OF_TERROR, 4)
            .talent(TalentSlot::of::<3>()) // L15R: -3 armor (-9 total)
            .talent(TalentSlot::of::<5>()) // L20R: 25% steal
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // Control: L20 VS bare armor = 12.70, bare avg dmg = 107 in both engines; buff attaches on hit.
    let bare_arm = (12.70_f64 * 65536.0).round() as i32;
    s.observe(vs).armor.assert_in(Interval::data(
        "L20 VS bare armor (12.70)",
        Fixed {
            raw: bare_arm - 350,
        }..=Fixed {
            raw: bare_arm + 350,
        },
    ));
    s.observe(vs)
        .attack_damage
        .assert_in(Interval::data("L20 VS bare avg dmg (107)", 106..=108));

    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_east(450))
        .until_effect(foe, Ef::WAVE_OF_TERROR);
    s.observe(vs)
        .has_effect(Ef::WAVE_OF_TERROR_BUFF)
        .assert_true();
    // Live 7029 steals actual enemy armor (+1.25 -> 13.95) and damage (+57 -> 164);
    // dotaoss uses static ability values (+2.25 armor -> 14.90, outgoing_damage_pct +6% -> 113).
    let live_arm = (13.95_f64 * 65536.0).round() as i32;
    s.observe(vs).armor.assert_in(Interval::data(
        "L20R Wave of Terror steal armor on live 7029 (13.95)",
        Fixed {
            raw: live_arm - 400,
        }..=Fixed {
            raw: live_arm + 400,
        },
    ));
    s.observe(vs).attack_damage.assert_in(Interval::data(
        "L20R Wave of Terror steal attack dmg on live 7029 (164)",
        160..=168,
    ));
}

#[test]
fn wave_of_terror_l20r_steals_from_every_hero_it_hits() {
    let pudge_at = |east| {
        Seat::dire(HeroId::PUDGE)
            .east(east)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive()
    };
    let (mut s, [vs, near, far]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(20)
            .learn(Ab::WAVE_OF_TERROR, 4)
            .talent(TalentSlot::of::<5>()) // L20R: 25% steal
            .passive(),
        pudge_at(300),
        pudge_at(1100),
    ])
    .build();
    s.observe(vs)
        .attack_damage
        .assert_in(Interval::data("L20 VS bare", 106..=108));
    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_east(1100))
        .until_effect(near, Ef::WAVE_OF_TERROR);
    s.observe(vs).attack_damage.assert_in(Interval::data(
        "and a quarter of one Pudge's 195",
        154..=157,
    ));
    s.wait_effect(far, Ef::WAVE_OF_TERROR);
    s.observe(vs)
        .attack_damage
        .assert_in(Interval::data("and of another's", 202..=206));
}

#[test]
fn wave_of_terror_kaya_drop_mid_flight_uses_current_spell_amp() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .learn(Ab::WAVE_OF_TERROR, 4)
            .item(ItemId::KAYA)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(1150)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // Control WITH Kaya held: max_mana=651, dmg ~89 in both engines.
    s.observe(vs).max_mana.assert_eq(651);
    let m_held = s.checkpoint();
    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_east(1150))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_held, foe)
        .by_ability(Ab::WAVE_OF_TERROR)
        .assert_in(Interval::data(
            "R4 Wave of Terror with Kaya held (~89)",
            86..=92,
        ));
    s.dispel(foe, false, false);

    // Drop Kaya mid-flight: max_mana drops 651 -> 459 BEFORE arrival; live deals 84.
    s.hero(vs).at(ARENA_WEST).hold().refresh_hero(true, true);
    let m_drop = s.checkpoint();
    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_east(1150))
        .until_cast();
    s.hero(vs).drop_item(ItemId::KAYA, arena_offset(0, 60));
    s.advance(200.ms());
    s.observe(vs).max_mana.assert_eq(459);
    s.advance(750.ms());
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::WAVE_OF_TERROR)
        .assert_in(Interval::data(
            "R4 Wave of Terror after dropping Kaya mid-flight (~84)",
            81..=86,
        ));
}

#[test]
fn wave_of_terror_reduces_base_attack_damage_only_not_bonus_damage() {
    // L15 Pudge bare avg dmg = 197 (2x Heart); with Sacred Relic (+55 bonus dmg) = 252.
    // R4 Wave of Terror (-25%):
    // - Control bare Pudge: 197 - 25% of 197 (49) = 148.
    // - Sacred Relic Pudge: 252 - 49 = 203 (not 252 * 0.75 = 189).
    let (mut s, [vs, bare, relic]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .learn(Ab::WAVE_OF_TERROR, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_relic")
            .passive(),
    ])
    .build();

    s.observe(bare)
        .attack_damage
        .assert_in(Interval::data("L15 Pudge bare avg dmg (197)", 195..=199));
    s.observe(relic).attack_damage.assert_in(Interval::data(
        "L15 Pudge + Sacred Relic avg dmg (252)",
        250..=254,
    ));

    s.hero(vs)
        .cast_on(Ab::WAVE_OF_TERROR, arena_east(450))
        .until_effect(relic, Ef::WAVE_OF_TERROR);
    // Control: bare Pudge loses 25% of his base damage (~148).
    s.observe(bare).attack_damage.assert_in(Interval::data(
        "Control: bare Pudge after -25% Wave (~148)",
        146..=150,
    ));
    // Sacred Relic's +55 bonus damage is untouched: 252 - 49 = 203 (not 189).
    s.observe(relic).attack_damage.assert_in(Interval::data(
        "Sacred Relic Pudge after -25% base-only Wave (~203)",
        201..=205,
    ));
}

/// Two seats, and the Spirit Bear of an enemy Lone Druid put where the test wants it.
fn with_spirit_bear(seats: [Seat; 2], bear_at: i32) -> (TestServer, [SeatHandle; 3], UnitHandle) {
    let [first, second] = seats;
    let druid = Seat::dire(HeroId::LONE_DRUID)
        .level(7)
        .offset(900, 900)
        .passive();
    let (mut s, seats) = TestServer::arena([first, second, druid]).build();
    s.hero(seats[2]).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(seats[2], Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(bear_at)).hold();
    (s, seats, bear)
}

/// Lets a Wave of Terror with its stealing talent go through `victim`, 500 units away, and tells
/// whether it stole anything.
fn wave_steals_from(s: &mut TestServer, vengeful: SeatHandle, victim: UnitHandle) -> bool {
    s.unit(victim).at(arena_east(500)).hold();
    let mark = s.checkpoint();
    s.hero(vengeful)
        .cast_on(Ab::WAVE_OF_TERROR, arena_east(600))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(mark, victim)
        .by_ability(Ab::WAVE_OF_TERROR)
        .assert_ge(1);
    s.observe(vengeful)
        .has_effect(Ef::WAVE_OF_TERROR_BUFF)
        .into_inner()
}

/// Vengeful Spirit whose Wave of Terror steals.
fn stealing_vengeful_spirit() -> Seat {
    Seat::rad(HeroId::VENGEFUL_SPIRIT)
        .level(25)
        .learn(Ab::WAVE_OF_TERROR, 4)
        .talent(TalentSlot::of::<5>())
        .passive()
}

#[test]
#[ignore = "pv3 RED: Wave of Terror steals nothing from a Spirit Bear"]
fn wave_of_terror_steals_from_a_spirit_bear() {
    let (mut s, [vengeful, _, _], bear) = with_spirit_bear(
        [
            stealing_vengeful_spirit(),
            Seat::rad(HeroId::SVEN).offset(-300, 0).passive(),
        ],
        500,
    );
    assert!(wave_steals_from(&mut s, vengeful, bear));
}

#[test]
#[ignore = "pv3 RED: Wave of Terror steals from an image"]
fn wave_of_terror_steals_nothing_from_an_image() {
    let (mut s, [vengeful, axe]) = TestServer::arena([
        stealing_vengeful_spirit(),
        Seat::dire(HeroId::AXE).level(20).offset(900, 900).passive(),
    ])
    .build();
    let image = s.spawn_manta_illusions(axe)[0];
    s.hero(axe).at(arena_offset(900, 900)).hold();
    assert!(!wave_steals_from(&mut s, vengeful, image));
}
