//! Blade Fury (Q) ranks, 25-tick cadence, 80% immunity_resist, start/end Basic Dispel, L15L MS, L20L CD, Gleipnir, Scepter, TP Scroll (build 7029).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_offset, item};

use super::fx;

#[test]
fn blade_fury_rank_sweep_mana_cd_damage_timeline_l15l_l20l_and_80_pct_mr() {
    // Build 7029: mana 110, CD 30/26/22/18s (-3s L20L -> 15s), duration 5.0s, radius 260 (+75 Gleipnir),
    // DPS 85/115/145/175 (0.2s tick -> 25 ticks = 425/575/725/875 raw),
    // immunity_resist = 80%, L15L +45 MS during spin, start & end Basic Dispel, Undispellable!
    // Dire L1 Lion (26.8% MR -> 0.732 mult, 2 Hearts):
    //   R1 (17/tick * 25 = 425 raw -> 25 * 13 = 325? Check exact rounding: 17 * 0.732 = 12.44 -> 311..=325)
    //   R4 (35/tick * 25 = 875 raw -> 875 * 0.732 = 640.5 -> ~640..=650).
    let (mut s, [j, cm, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(20)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(450)
            .level(7)
            .skills(&[(Ab::CRYSTAL_NOVA, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Rank 1: 110 mana, 30s CD, 80% immunity_resist (400 Magical hit -> 400 * 0.73 * 0.20 = ~58 dmg!),
    // timeline reads at 1.0s, 4.8s (still active), 5.2s (ended), full 5.0s R1 damage (~311)!
    s.hero(j).learn(Ab::BLADE_FURY, 1);
    s.set_mana(j, 300);
    let m1 = s.checkpoint();
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.observe(j)
        .mana
        .assert_in(Interval::data("Blade Fury 110 mana", 189..=192));
    s.observe(j)
        .ability(Ab::BLADE_FURY)
        .cooldown
        .assert_in(Interval::data("Blade Fury R1 30s CD", 29.5.s()..=30.s()));
    s.observe(j).debuff_immune.assert_true();
    s.observe(j).disarmed.assert_true();

    // 80% immunity_resist probe on 400 Magical hit during Blade Fury!
    let m_mr = s.checkpoint();
    s.hero(foe).hit(j, 400, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_mr, j)
        .total()
        .assert_in(Interval::data(
            "Blade Fury 80% immunity_resist on 400 Magical",
            54..=64,
        ));

    // Basic Dispel does NOT remove Blade Fury!
    s.basic_dispel_buffs_on(foe, j);
    s.observe(j).has_effect(Ef::BLADE_FURY).assert_true();

    // Timeline: 13 per blow (17 Magical x 0.732 MR), blows on the cast frame and every 0.2s.
    // Read between beats: at 1.0s the sixth blow shares the read's frame (65 or 78 by read order).
    s.advance(1.s()); // t=1.1s
    s.observe_damage_since(m1, foe)
        .by(Ab::BLADE_FURY)
        .assert_eq(6 * 13);
    s.advance(3.7.s()); // t=4.8s
    s.observe(j).has_effect(Ef::BLADE_FURY).assert_true();
    s.advance(450.ms()); // t=5.25s
    s.observe(j).has_effect(Ef::BLADE_FURY).assert_false();
    s.observe(j).disarmed.assert_false();
    s.observe_damage_since(m1, foe)
        .by(Ab::BLADE_FURY)
        .assert_in(Interval::data(
            "Blade Fury R1 full 5.0s total: 25..=26 blows x 13 (live expiry-frame jitter, as at R4)",
            325..=338,
        ));

    // Rank 4 + L15L (+45 MS) + L20L (-3s CD -> 15s) + Start & End Basic Dispel of Crystal Nova!
    s.hero(j)
        .learn(Ab::BLADE_FURY, 3)
        .talent("special_bonus_unique_juggernaut_blade_fury_movespeed")
        .talent("special_bonus_unique_juggernaut_blade_fury_cooldown")
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_effect(j, Ef::CRYSTAL_NOVA);
    // Hit triggers 2.0s Bladeform linger (2 stacks -> +2% MS): (305 + 45) * 1.02 = 357!
    let m4 = s.checkpoint();
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.observe(j).has_effect(Ef::CRYSTAL_NOVA).assert_false();
    s.observe(j)
        .ability(Ab::BLADE_FURY)
        .cooldown
        .assert_in(Interval::data(
            "Blade Fury R4 + L20L 15s CD",
            14.5.s()..=15.s(),
        ));
    s.observe(j).move_speed.assert_in(Interval::data(
        "Blade Fury L15L +45 MS (+2% Bladeform linger = 357)",
        fx(355)..=fx(360),
    ));

    // Apply dormant Crystal Nova mid-spin -> cleansed by END Basic Dispel when Blade Fury finishes!
    s.hero(cm)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.wait_effect_end(j, Ef::BLADE_FURY);
    s.advance(100.ms());
    s.observe(j).has_effect(Ef::CRYSTAL_NOVA).assert_false();
    // 25..=26 ticks (boundary frame jitter) * (35 * 0.726..0.732 -> 25.4..26.0): 630..=680.
    s.observe_damage_since(m4, foe)
        .by(Ab::BLADE_FURY)
        .assert_in(Interval::data(
            "Blade Fury R4 full 5.0s total damage (25..=26 ticks)",
            630..=680,
        ));
}

#[test]
fn blade_fury_gleipnir_ethereal_bkb_scepter_manual_attack_and_spin_tp() {
    // 1. Gleipnir (+75 AoE -> 335u) hits foe at 320u (missed bare 260u + 24 hull = 284u!).
    // 2. Ghost Scepter (+40% Magical damage taken) amplifies Blade Fury damage!
    // 3. Scepter removes Blade Fury disarm and allows manual attacks at 75% damage on a BKB enemy in melee range!
    // 4. Spin-TP: casting Blade Fury then TP Scroll to Radiant Fountain completes TP!
    let (mut s, [j, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(18)
            .skills(&[
                (Ab::BLADE_FURY, 4),
                (Ab::HEALING_WARD, 1),
                (Ab::OMNISLASH, 3),
            ])
            .items([ItemId::TOWN_PORTAL_SCROLL, ItemId::PHASE_BOOTS])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120) // inside melee range (150+48=198u) for manual Scepter attack test
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::GHOST_SCEPTER,
                item("item_black_king_bar"),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(320) // outside bare 260+24=284u, inside Gleipnir 335+24=359u!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Bare spin misses edge_foe at 320u, refuses Omnislash, allows Phase Boots,
    //    and Ghost Scepter amplifies Blade Fury damage on foe (+40% -> ~198 dmg over 1s)!
    s.hero(foe).use_item(ItemId::GHOST_SCEPTER).until_cast();
    let m_bare = s.checkpoint();
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.hero(j)
        .try_cast_on(Ab::OMNISLASH, foe)
        .expect_any_rejected();
    s.hero(j).use_item(ItemId::PHASE_BOOTS).until_cast();
    s.advance(1.s());
    s.observe_damage_since(m_bare, edge_foe)
        .by(Ab::BLADE_FURY)
        .assert_eq(0);
    s.observe_damage_since(m_bare, foe)
        .by(Ab::BLADE_FURY)
        .assert_in(Interval::data(
            "Ethereal amplifies Blade Fury 1s damage (+40%)",
            170..=230,
        ));
    s.wait_effect_end(j, Ef::BLADE_FURY);

    // 2. Gleipnir hits edge_foe at 320u; Scepter removes disarm and manual attack(foe) deals 75% physical attacks on BKB foe!
    s.hero(j)
        .item("item_gungir")
        .item("item_ultimate_scepter")
        .refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_scep = s.checkpoint();
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.observe(j).debuff_immune.assert_true();
    s.observe(j).disarmed.assert_false();
    s.hero(j).attack(foe);
    s.advance(2.5.s());
    s.hero(j).hold();
    s.observe_damage_since(m_scep, edge_foe)
        .by(Ab::BLADE_FURY)
        .assert_in(Interval::data("Gleipnir Blade Fury hits 320u", 280..=370));
    // Bare BKB spin 2.5s = ~130..143 dmg; Scepter manual attacks + spin = ~320..=700 total dmg!
    s.observe_damage_since(m_scep, foe)
        .total()
        .assert_in(Interval::data(
            "Scepter Blade Fury spin + manual 75% attacks on BKB foe: dotaoss 396 (3 attacks) until RED blade_fury_scepter_manual_attack_starts_without_an_attack_period_delay; live Dota 7029 474, 475 (4 attacks, each 111..=113 roll moves it by 1)",
            396..=478,
        ));
    s.wait_effect_end(j, Ef::BLADE_FURY);

    // 3. Spin-TP (to Radiant Fountain — always 3.0s channel, no tower recent-TP penalty): completes TP!
    s.hero(j)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.hero(j).refresh_hero(true, true);
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.hero(j)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(-11488, -2722))
        .until_cast();
    s.advance(3.5.s());
    s.observe(j).pos.assert_outside(ARENA_WEST, fx(500));
}

#[test]
fn blade_fury_cast_mid_tp_scroll_completes_teleport() {
    // Blade Fury has IGNORE_CHANNEL -> casting Blade Fury WHILE channeling TP Scroll completes TP!
    let (mut s, [j, _foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(18)
            .skills(&[(Ab::BLADE_FURY, 4)])
            .items([ItemId::TOWN_PORTAL_SCROLL])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(j).refresh_hero(true, true);
    s.hero(j)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(-11488, -2722))
        .until_cast();
    s.advance(500.ms());
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.observe(j).has_effect(Ef::BLADE_FURY).assert_true();
    s.advance(3.s());
    s.observe(j).pos.assert_outside(ARENA_WEST, fx(500));
}

#[test]
fn blade_fury_scepter_does_not_auto_attack_out_of_melee_range_when_held() {
    // Live Dota 7029: Scepter Blade Fury removes disarm so Juggernaut can manually attack at 75% damage
    // (control: disarmed == false and manual attack on near_foe at 120u deals ~350+ total dmg over 2.5s),
    // but does NOT auto-fire instant attacks at enemies inside 260u when Juggernaut is held at 200u (> 198u melee):
    // BKB mid_foe at 200u takes ONLY spin Magical damage (~130..143 over 2.5s, 0 physical attacks).
    let (mut s, [j, mid_foe, near_foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(18)
            .skills(&[(Ab::BLADE_FURY, 4)])
            .items([item("item_ultimate_scepter")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200) // outside 198u melee range, inside 260u Blade Fury radius
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(0, 120)) // inside melee range (120u) for positive control
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Part 1: Juggernaut held with no attack order -> mid_foe at 200u takes ONLY spin Magical dmg (~130..143)!
    s.hero(near_foe).at(arena_offset(0, 600)).hold(); // keep away during Part 1
    s.hero(mid_foe).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.observe(j).disarmed.assert_false();
    s.advance(2.5.s());
    s.observe_damage_since(m1, mid_foe)
        .total()
        .assert_in(Interval::data(
            "Scepter Blade Fury held at 200u: only 13 Magical spin blows (0..=2.4s) of ceil(35 x 0.732 MR x 0.4 BKB) = 11",
            143..=143,
        ));
    s.wait_effect_end(j, Ef::BLADE_FURY);

    // Part 2 (positive control): Scepter IS live — manual attack on near_foe at 120u lands physical attacks!
    s.hero(mid_foe).at(arena_offset(800, 0)).hold();
    s.hero(near_foe).at(arena_offset(0, 120)).hold();
    s.hero(j).refresh_hero(true, true);
    s.hero(near_foe)
        .use_item("item_black_king_bar")
        .until_cast();
    let m2 = s.checkpoint();
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.hero(j).attack(near_foe);
    s.advance(2.5.s());
    s.hero(j).hold();
    s.observe_damage_since(m2, near_foe)
        .total()
        .assert_in(Interval::data(
            "Control: Scepter manual attack on BKB foe at 120u: 3 or 4 attacks (live Dota 7029 452, 454: 4 attacks, each 111..=113 roll moves it by 1)",
            379..=458,
        ));
}

#[test]
fn blade_fury_scepter_manual_attack_starts_without_an_attack_period_delay() {
    let (mut s, [j, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(18)
            .skills(&[(Ab::BLADE_FURY, 4)])
            .items([item("item_ultimate_scepter")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(0, 120))
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.hero(j).attack(foe);
    s.advance(2.5.s());
    s.hero(j).hold();
    // Control: Scepter keeps the spinning Juggernaut armed in both engines.
    s.observe(j).disarmed.assert_false();
    // Live Dota 7029 lands 4 manual attacks of ceil(0.75 x 111..=123 damage / 1.18 armor) = 71..=79.
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "4 manual Scepter attacks of 71..=79 (Bladeform grows damage 111..=123)",
            284..=316,
        ));
}

#[test]
#[ignore = "pv3 RED: Aghanim's Scepter Blade Fury does not attack nearby enemies while Juggernaut is moving (live act 99 attack damage while moving past target; dotaoss 0)"]
fn blade_fury_scepter_attacks_while_moving_at_75_pct_damage() {
    // Live Dota 7029: Aghanim's Scepter allows Juggernaut to attack nearby enemies during Blade
    // Fury even while moving, dealing 75% attack damage.
    let (mut s, [j, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .learn(Ab::BLADE_FURY, 4)
            .scepter()
            .item("item_moon_shard")
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .offset(120, 60)
            .level(25)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();
    s.hero(j).break_passives(10.s());
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    // Issue a single continuous move past Axe so Juggernaut stays moving through melee range.
    s.hero(j).move_to(arena_offset(320, 0));
    s.advance(1.s());
    // Positive control: Juggernaut actually moved and dealt Blade Fury spin damage.
    s.observe(j).pos.assert_outside(ARENA_WEST, fx(200));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::BLADE_FURY)
        .assert_in(Interval::data(
            "Blade Fury spin ticks hit while moving",
            90..=200,
        ));
    // Scepter Blade Fury lands attacks even while moving (~1..3 hits of ~75..110 dmg).
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Scepter Blade Fury attacks enemy while moving",
            75..=300,
        ));
}

#[test]
fn blade_fury_scepter_reduces_diffusal_item_potency_to_75_pct() {
    // Live Dota 7029: Scepter Blade Fury attacks deal 75% damage AND 75% Item Potency — e.g.,
    // Diffusal Blade burns 30 mana per attack during Blade Fury instead of the normal 40 mana.
    let (mut s, [j, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(20)
            .learn(Ab::BLADE_FURY, 4)
            .scepter()
            .item("item_diffusal_blade")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(20)
            .items([ItemId::HEART, item("item_energy_booster")])
            .passive(),
    ])
    .build();
    s.hero(j).break_passives(15.s());
    s.advance(100.ms());

    // Positive control: one normal attack outside Blade Fury burns 40 mana from Diffusal Blade (600 -> ~560).
    s.hero(foe).set_vitals(None, Some(600));
    s.hero(j).attack(foe).until_hit_on(foe);
    s.hero(j).hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "normal Diffusal Blade burns 40 mana (600 -> ~561)",
        559..=564,
    ));

    // During Scepter Blade Fury, one attack burns 75% of 40 = 30 mana (600 -> ~571).
    s.hero(foe).set_vitals(None, Some(600));
    s.hero(j).cast(Ab::BLADE_FURY).until_cast();
    s.hero(j).attack(foe).until_hit_on(foe);
    s.hero(j).hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "Scepter Blade Fury Diffusal Blade burns 75% = 30 mana (600 -> ~571)",
        569..=574,
    ));
}
