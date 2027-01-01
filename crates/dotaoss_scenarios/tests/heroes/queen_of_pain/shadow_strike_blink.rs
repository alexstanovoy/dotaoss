//! Shadow Strike (Q) ranks, DoT timeline, exponential slow decay, L15R interval, Manta disjoint, Linken's, BKB, Scepter AoE/pop/death/backpack, and Blink (W) ranks, min/max clamp, Root, L25R CD, Shard departure/arrival & BKB (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item,
};

use super::fx;

#[test]
fn shadow_strike_ranks_mana_cd_dot_timeline_l15r_disjoint_linkens_dispel_and_slow_decay() {
    // Build 7029: mana 100/105/110/115, CD 11/9/7/5s, range 450/500/550/600, speed 900, duration 13s,
    // initial 50/80/110/140, DoT 25/50/75/100 every 3.0s (-1s L15R -> 2.0s), slow -25/-35/-45/-55% stepped decay!
    // Disjointable by Manta, blocked by Linken's, Basic Dispellable (Lotus Orb)!
    let (mut s, [qop, axe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(15)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(260)
            .level(15)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::MANTA,
                ItemId::LINKENS_SPHERE,
                ItemId::LOTUS_ORB,
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1 (100 mana, 11s CD): blocked by Linken's Sphere!
    s.hero(qop).learn(Ab::SHADOW_STRIKE, 1);
    s.set_mana(qop, 300);
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, axe).until_cast();
    s.observe(qop)
        .mana
        .assert_in(Interval::data("Shadow Strike R1 100 mana", 199..=204));
    s.observe(qop)
        .ability(Ab::SHADOW_STRIKE)
        .cooldown
        .assert_in(Interval::data("Shadow Strike R1 11s CD", 10.5.s()..=11.s()));
    s.advance(600.ms());
    s.observe(axe)
        .has_effect(Ef::QOP_SHADOW_STRIKE)
        .assert_false();
    s.hero(axe)
        .move_item_to(ItemId::LINKENS_SPHERE, ItemSlot::of::<6>());

    // 2. Manta disjoint avoids Shadow Strike projectile!
    s.hero(qop)
        .learn(Ab::SHADOW_STRIKE, 3)
        .refresh_hero(true, true);
    s.hero(axe).at(arena_east(500)).hold(); // 500u -> ~0.55s projectile flight
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, axe).until_cast();
    s.advance(100.ms()); // dagger in flight
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.advance(800.ms());
    s.observe(axe)
        .has_effect(Ef::QOP_SHADOW_STRIKE)
        .assert_false();
    let ill0 = s.illusion(axe, 0);
    let ill1 = s.illusion(axe, 1);
    s.hero(axe).destroy(ill0);
    s.hero(axe).destroy(ill1);

    // 3. R4 (115 mana, 5s CD): initial 140 + stepped exponential slow decay + DoT ticks!
    // Axe has Manta (+6% MS): initial -55% slow -> 315 * (1 + 0.06 - 0.55) = 160.65 MS;
    // after 3.4s walking (3 decay steps: -28.45%) -> 315 * (1 + 0.06 - 0.2845) = 244.28 MS!
    s.hero(axe).at(arena_east(260)).hold().set_pools(100, 100);
    s.hero(qop).refresh_hero(true, true);
    s.set_mana(qop, 300);
    let m4 = s.checkpoint();
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, axe).until_cast();
    s.observe(qop)
        .mana
        .assert_in(Interval::data("Shadow Strike R4 115 mana", 184..=189));
    s.observe(qop)
        .ability(Ab::SHADOW_STRIKE)
        .cooldown
        .assert_in(Interval::data("Shadow Strike R4 5s CD", 4.5.s()..=5.s()));
    s.advance(700.ms()); // ~0.4s after impact -> initial -55% slow (+6% Manta = 160.65)!
    s.observe(axe)
        .has_effect(Ef::QOP_SHADOW_STRIKE)
        .assert_true();
    s.observe(axe).move_speed.assert_in(Interval::data(
        "Shadow Strike R4 initial -55% slow + 6% Manta (160.65)",
        fx(160)..=fx(162),
    ));
    s.observe_damage_since(m4, axe)
        .by(Ab::SHADOW_STRIKE)
        .assert_in(Interval::data("Shadow Strike R4 initial 140 hit", 92..=112));
    // Walk Axe west so live Dota steps lazy slow timer: at +3.0s (~3.4s post-impact), 3 decay steps -> 244.28 MS + 1 DoT tick!
    s.hero(axe).move_to(arena_east(-600));
    s.advance(3.s());
    s.observe(axe).move_speed.assert_in(Interval::data(
        "Shadow Strike R4 stepped slow at 3.4s + 6% Manta (~244.3)",
        fx(240)..=fx(249),
    ));
    s.observe_damage_since(m4, axe)
        .by(Ab::SHADOW_STRIKE)
        .assert_in(Interval::data(
            "Shadow Strike R4 initial + 1st DoT tick",
            160..=190,
        ));

    // Basic Dispel (Lotus Orb) cleanses Shadow Strike!
    s.hero(axe).at(arena_east(260)).hold();
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.observe(axe)
        .has_effect(Ef::QOP_SHADOW_STRIKE)
        .assert_false();
    s.advance(6.2.s()); // wait Lotus Orb off

    // 4. L15R (-1s interval: 3s -> 2s): fires initial + 2 DoT ticks within 4.8s (~235..250)!
    s.hero(qop)
        .talent("special_bonus_unique_queen_of_pain_4")
        .refresh_hero(true, true);
    let m_l15 = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, axe)
        .until_effect(axe, Ef::QOP_SHADOW_STRIKE);
    s.advance(4.8.s());
    s.observe_damage_since(m_l15, axe)
        .by(Ab::SHADOW_STRIKE)
        .assert_in(Interval::data(
            "Shadow Strike L15R 2s interval (initial + 2 ticks)",
            225..=275,
        ));
}

#[test]
fn shadow_strike_scepter_point_order_aoe_gleipnir_dispel_reapply_and_no_death_pop() {
    // Build 7029 Scepter Shadow Strike:
    //   1. Requires point order (refuses unit order), hits AoE 300 (+75 Gleipnir -> 375).
    //   2. Dispel or re-apply emits Scream of Pain hitting nearby enemy + 25% self-reflect to QoP.
    //   3. Killing a Scepter-Shadow-Struck hero does NOT emit Scream of Pain (verified live Dota = 0).
    let (mut s, [qop, foe, foe2, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .skills(&[(Ab::SHADOW_STRIKE, 4), (Ab::SCREAM_OF_PAIN, 4)])
            .items([item("item_ultimate_scepter")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::LOTUS_ORB])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(550) // 150u from foe (inside 300u Scepter AoE!)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(760) // 360u from foe: outside bare 300+24=324u, inside Gleipnir 375+24=399u!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Scepter Shadow Strike refuses unit order, accepts point order!
    s.hero(qop)
        .try_cast_on(Ab::SHADOW_STRIKE, foe)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(qop)
        .ability(Ab::SHADOW_STRIKE)
        .cooldown
        .assert_eq(0.s());

    // 2. Bare Scepter point cast at east(400) hits foe & foe2 (150u), misses edge_foe (360u)!
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, arena_east(400))
        .until_cast();
    s.wait_effect(foe, Ef::QOP_SHADOW_STRIKE);
    s.wait_effect(foe2, Ef::QOP_SHADOW_STRIKE);
    s.advance(300.ms());
    s.observe(edge_foe)
        .has_effect(Ef::QOP_SHADOW_STRIKE)
        .assert_false();

    // 3. Dispel on foe emits Scream of Pain hitting foe2 (~252) & edge_foe (~252) + 25% self-reflect (~162 from 2 heroes)!
    let m_pop = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_pop, foe2)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Scepter Shadow Strike dispel Scream on foe2",
            220..=280,
        ));
    s.observe_damage_since(m_pop, qop)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Scepter Scream 25% self-reflect on QoP (2 targets)",
            100..=180,
        ));

    // 4. Gleipnir widens Scepter AoE 300 -> 375 (hits edge_foe at 360u!) & re-apply pops Scream on foe2!
    s.hero(qop).item("item_gungir").refresh_hero(true, true);
    let m_re = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, arena_east(400))
        .until_cast();
    s.wait_effect(edge_foe, Ef::QOP_SHADOW_STRIKE);
    s.advance(600.ms());
    s.observe_damage_since(m_re, foe2)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Scepter Shadow Strike re-apply pops Scream",
            220..=280,
        ));

    // 5. Killing a Scepter-Shadow-Struck hero does NOT pop Scream of Pain onto nearby foe2!
    let m_kill = s.checkpoint();
    s.hero(qop).hit(foe, 4000, dotaoss_proto::DamageKind::Pure);
    s.advance(800.ms());
    s.observe(foe).alive.assert_false();
    s.observe_damage_since(m_kill, foe2)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_eq(0);
}

#[test]
fn blink_ranks_min_max_clamp_root_l25r_cd_and_shard_departure_arrival_booms() {
    // Build 7029: mana 65, CD 12/10/8/6s (-2s L25R -> 4s), range 1075/1150/1225/1300, min 200,
    // ROOT_DISABLES, Shard: 125 Magical & 1.75s silence in 300 AoE at BOTH departure & arrival!
    let (mut s, [qop, foe_start, foe_end]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(25)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(0, 150)) // inside departure 300u boom, clear of east(200) min blink!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(950) // inside arrival 300u boom (when blinking to east(900))
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1 (65 mana, 12s CD): min_blink_range = 200 (aiming 50u east blinks 200u)!
    s.hero(qop).learn(Ab::QOP_BLINK, 1);
    s.set_mana(qop, 200);
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, arena_east(50))
        .until_cast();
    s.observe(qop)
        .mana
        .assert_in(Interval::data("Blink 65 mana", 134..=139));
    s.observe(qop)
        .ability(Ab::QOP_BLINK)
        .cooldown
        .assert_in(Interval::data("Blink R1 12s CD", 11.5.s()..=12.s()));
    s.observe(qop).pos.assert_within(
        arena_east(200),
        Interval::data("Blink min 200u clamp", fx(0)..=fx(15)),
    );

    // 2. R4 + Shard: 6s CD, departure & arrival booms deal 125 Magical (~91) + 1.75s silence!
    s.hero(qop)
        .at(ARENA_WEST)
        .hold()
        .learn(Ab::QOP_BLINK, 3)
        .shard()
        .refresh_hero(true, true);
    let m_sh = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, arena_east(900))
        .until_cast();
    s.observe(qop)
        .ability(Ab::QOP_BLINK)
        .cooldown
        .assert_in(Interval::data("Blink R4 6s CD", 5.5.s()..=6.s()));
    s.observe(foe_start).silenced.assert_true();
    s.observe(foe_end).silenced.assert_true();
    s.observe_damage_since(m_sh, foe_start)
        .by(Ab::QOP_BLINK)
        .assert_in(Interval::data(
            "Blink Shard departure 125 Magical",
            84..=100,
        ));
    s.observe_damage_since(m_sh, foe_end)
        .by(Ab::QOP_BLINK)
        .assert_in(Interval::data("Blink Shard arrival 125 Magical", 84..=100));
    s.advance(1.5.s());
    s.observe(foe_end).silenced.assert_true();
    s.advance(450.ms()); // > 1.75s
    s.observe(foe_end).silenced.assert_false();

    // 3. Root disables Blink; L25R (-2s CD -> 4s) + overshoot clamps to 1300u!
    s.hero(qop)
        .at(ARENA_WEST)
        .hold()
        .talent("special_bonus_unique_queen_of_pain_6")
        .refresh_hero(true, true);
    s.hero(qop).root_self(1.5.s());
    s.hero(qop)
        .try_cast_on(Ab::QOP_BLINK, arena_east(500))
        .expect_any_rejected();
    s.advance(1.7.s());
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, arena_east(2500))
        .until_cast();
    s.observe(qop)
        .ability(Ab::QOP_BLINK)
        .cooldown
        .assert_in(Interval::data("Blink L25R 4s CD", 3.5.s()..=4.s()));
    s.observe(qop).pos.assert_within(
        arena_east(1300),
        Interval::data("Blink R4 1300u max clamp", fx(0)..=fx(25)),
    );
}

#[test]
fn blink_shard_boom_deals_reduced_magical_damage_through_bkb() {
    // Blink Shard arrival boom deals 125 * 0.732 * 0.40 = 37 Magical damage to a BKB enemy
    // while blocking the silence (bkb_foe.silenced == false); non-BKB foe_end takes 91 and IS silenced.
    let (mut s, [qop, foe_end, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .skills(&[(Ab::QOP_BLINK, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(950)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(900, 180))
            .level(1)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, arena_east(900))
        .until_cast();
    // Controls: non-BKB takes 91 & silenced; BKB NOT silenced!
    s.observe(foe_end).silenced.assert_true();
    s.observe(bkb_foe).silenced.assert_false();
    s.observe_damage_since(m, foe_end)
        .by(Ab::QOP_BLINK)
        .assert_in(Interval::data(
            "Control: Blink Shard 125 Magical on non-BKB",
            84..=100,
        ));
    // RED: BKB enemy takes 60%-MR-reduced Magical damage (~37 on live Dota vs 0 in dotaoss)!
    s.observe_damage_since(m, bkb_foe)
        .by(Ab::QOP_BLINK)
        .assert_in(Interval::data(
            "Blink Shard 125 Magical reduced by BKB 60% MR (~37)",
            28..=45,
        ));
}

#[test]
fn scream_and_shadow_strike_vs_bkb_probe() {
    // Probe live Dota 7029: under 7.42a BKB (Debuff Immunity + 60% MR),
    //   1. Does Scream of Pain R4 (345 Magical) deal ~101 (40%-scaled) damage to a BKB enemy, or 0?
    //   2. Does Shadow Strike R4 cast before BKB deal ~41 (40%-scaled) impact damage on a BKB enemy, or 0?
    //   (dotaoss scream_bolt_impact & qop_dagger_impact both return early on is_spell_blocked -> 0!)
    let (mut s, [qop, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .skills(&[(Ab::SHADOW_STRIKE, 4), (Ab::SCREAM_OF_PAIN, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(300, 160))
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_sc = s.checkpoint();
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.advance(700.ms());
    // Control: non-BKB foe takes ~252 Magical!
    s.observe_damage_since(m_sc, foe)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Control: Scream R4 345 Magical on non-BKB",
            230..=270,
        ));
    // BKB foe takes 345 * 0.732 * 0.40 = ~101 Magical through 60% BKB MR!
    s.observe_damage_since(m_sc, bkb_foe)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Scream R4 Magical damage through BKB (~101)",
            80..=120,
        ));
}

#[test]
fn qop_aether_blink_and_midflight_bkb_shadow_strike() {
    // 1. Aether Lens (+225 cast range) extends Blink R4 max range (1300 -> 1500..1525).
    // 2. Shadow Strike cast before BKB, foe activates BKB mid-flight: applies dormant debuff (true)
    //    and deals 60%-MR-reduced Magical impact damage (~41)!
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .skills(&[(Ab::SHADOW_STRIKE, 4), (Ab::QOP_BLINK, 4)])
            .items([item("item_aether_lens")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Aether Lens extends Blink R4 past bare 1300u (~1500..1525u)!
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, arena_east(2500))
        .until_cast();
    s.observe(qop).pos.assert_within(
        arena_east(1525),
        Interval::data("Aether Lens Blink R4 1500..1525u", fx(0)..=fx(30)),
    );
    s.hero(qop).at(ARENA_WEST).hold().refresh_hero(true, true);

    // 2. Shadow Strike cast on foe -> foe pops BKB mid-flight -> dormant debuff & ~41 Magical impact!
    let m_bkb = s.checkpoint();
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, foe).until_cast();
    s.advance(100.ms()); // dagger in flight (450u / 900 = 0.5s)
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(700.ms());
    s.observe(foe)
        .has_effect(Ef::QOP_SHADOW_STRIKE)
        .assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by(Ab::SHADOW_STRIKE)
        .assert_in(Interval::data(
            "Shadow Strike mid-flight BKB impact (~41)",
            30..=50,
        ));
}

#[test]
fn shadow_strike_scepter_backpack_before_dispel_cancels_scream_pop() {
    // Live Dota 7029: Scepter Shadow Strike checks HasScepter() dynamically when the debuff is dispelled:
    //   - Control (Scepter kept in inventory): dispelling foe pops Scream of Pain onto foe2 (~252 dmg)!
    //   - Scepter backpacked before dispel: dispelling foe emits NO Scream of Pain (0 dmg on foe2).
    let (mut s, [qop, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .skills(&[(Ab::SHADOW_STRIKE, 4), (Ab::SCREAM_OF_PAIN, 4)])
            .items([item("item_ultimate_scepter")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::LOTUS_ORB])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(860) // 410u from foe: outside 375u Scepter SS AoE, inside 550u Scream
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: keeping Scepter in inventory -> dispelling foe pops Scream onto foe2 (~252)!
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, arena_east(450))
        .until_cast();
    s.wait_effect(foe, Ef::QOP_SHADOW_STRIKE);
    let m_ctrl = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_ctrl, foe2)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_eq(251);
    s.advance(6.2.s()); // wait Lotus Orb off

    // Backpack Scepter AFTER Shadow Strike lands, BEFORE foe dispels -> 0 Scream damage.
    s.hero(qop).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe2).set_pools(100, 100);
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, arena_east(450))
        .until_cast();
    s.wait_effect(foe, Ef::QOP_SHADOW_STRIKE);
    s.hero(qop)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_bp, foe2)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_eq(0);
}

/// "When Shadow Strike ends or is re-applied to an enemy Hero, the target emits a Scream of Pain".
/// The split of a Manta Style sheds the strike and hides its owner for a tenth of a second.
#[test]
#[ignore = "pv3 RED: a Shadow Strike shed by Manta Style screams at its owner too (live 242 as the split ends; dotaoss 0)"]
fn shadow_strike_by_scepter_screams_when_manta_style_sheds_it() {
    let (mut s, [queen, sven]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .learn(Ab::SHADOW_STRIKE, 4)
            .learn(Ab::SCREAM_OF_PAIN, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .level(10)
            .east(250)
            .items(["item_manta", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(queen)
        .cast_on(Ab::SHADOW_STRIKE, arena_east(250))
        .until_cast();
    s.advance(1.s());
    s.observe(sven)
        .has_effect(Ef::QOP_SHADOW_STRIKE)
        .assert_true();
    let mark = s.checkpoint();
    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(1.s());
    // Control: the split shed the strike.
    s.observe(sven)
        .has_effect(Ef::QOP_SHADOW_STRIKE)
        .assert_false();
    s.observe_damage_since(mark, sven)
        .by_ability(Ab::SCREAM_OF_PAIN)
        .assert_gt(0);
}
