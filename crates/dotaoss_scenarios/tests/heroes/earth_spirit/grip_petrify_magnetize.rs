//! Geomagnetic Grip (E), Enchant Remnant (Scepter), and Magnetize (R) scenarios for Earth Spirit.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

// =============================================================================
// Geomagnetic Grip (E)
// =============================================================================

#[test]
fn geomagnetic_grip_ranks_shard_l20l_gleipnir_ally_pull_and_dispel() {
    let (mut s, [es, ally, foe, off_foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(20),
        Seat::rad(HeroId::LION).east(900).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::MANTA)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(400, 225)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    for (exp_dmg, exp_dur) in [
        (54, 2.3.s()),
        (108, 2.7.s()),
        (162, 3.1.s()),
        (216, 3.5.s()),
    ] {
        s.hero(es)
            .learn(Ab::GEOMAGNETIC_GRIP, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(700));
        s.advance(100.ms());
        s.hero(es)
            .cast_on(Ab::GEOMAGNETIC_GRIP, arena_east(700))
            .until_cast();
        s.observe(es)
            .ability(Ab::GEOMAGNETIC_GRIP)
            .cooldown
            .assert_in(Interval::data("Bare Grip CD 13s", 12.7.s()..=13.s()));
        // Stone travels 300u at 900u/s = 0.33s (+0.1s cast point = 0.43s); check at +0.60s.
        s.advance(600.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::GEOMAGNETIC_GRIP)
            .assert_in(Interval::data(
                "Grip R1..R4 dmg on Sven+Manta",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
        s.observe(foe)
            .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
            .assert_true();
        s.observe(foe).silenced.assert_true();
        s.observe(off_foe)
            .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
            .assert_false();

        // Hit at ~0.33s post-cast (0.27s elapsed at +0.60s): advance exp_dur - 0.65s (still active), then +0.75s.
        s.advance(exp_dur - 650.ms());
        s.observe(foe)
            .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
            .assert_true();
        s.advance(750.ms());
        s.observe(foe)
            .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
            .assert_false();
    }

    // L20L (+225 dmg -> 525*0.7224=379) + Shard (-3s CD -> 10s) + Gleipnir (hits off_foe at 225u)!
    s.hero(es)
        .talent(TalentSlot::of::<4>())
        .shard()
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(off_foe).refresh_hero(true, true);
    s.advance(100.ms());
    let mt = s.checkpoint();
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(700));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::GEOMAGNETIC_GRIP, arena_east(700))
        .until_cast();
    s.observe(es)
        .ability(Ab::GEOMAGNETIC_GRIP)
        .cooldown
        .assert_in(Interval::data("Shard Grip CD 10s", 9.7.s()..=10.s()));
    s.advance(600.ms());
    s.observe_damage_since(mt, foe)
        .by_ability(Ab::GEOMAGNETIC_GRIP)
        .assert_in(Interval::data("L20L Grip 525*0.7224=379", 375..=383));
    s.observe(off_foe)
        .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
        .assert_true();

    // Basic dispel (Manta) removes Grip silence.
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
        .assert_false();

    // Shard allied hero pull at 900u (> 700u bare, < 1050u Shard): pulls at 900u/s (450u at +0.5s),
    // deals 0 damage to foe in path, and silences foe in path!
    s.hero(es).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let ma = s.checkpoint();
    s.hero(es).cast_on(Ab::GEOMAGNETIC_GRIP, ally).until_cast();
    s.observe(es).pos.assert_eq(ARENA_WEST);
    s.advance(500.ms());
    s.observe(ally).pos.assert_within(
        arena_east(450),
        Interval::data(
            "Shard Grip pulls ally at 900u/s (900 -> 450 in 0.5s)",
            fx(0)..=fx(40),
        ),
    );
    s.advance(1.0.s());
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Shard Grip pull ends near ES: dotaoss 19u / live 180..205u here, 120u in shard_grip_stops_a_pulled_ally_120_units_from_earth_spirit",
            fx(0)..=fx(215),
        ),
    );
    s.observe_damage_since(ma, foe)
        .by_ability(Ab::GEOMAGNETIC_GRIP)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
        .assert_true();
}

#[test]
fn geomagnetic_grip_refuses_duel_chronosphere_and_earthbind() {
    let (mut s, [es, ally, lc, void, meepo]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .skills(&[(Ab::GEOMAGNETIC_GRIP, 4)])
            .shard()
            .scepter(),
        Seat::rad(HeroId::SVEN).east(600).item(ItemId::HEART),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .east(720)
            .level(6)
            .skills(&[(Ab::DUEL, 1)]),
        Seat::dire(HeroId::FACELESS_VOID)
            .offset(600, 150)
            .level(6)
            .skills(&[(Ab::CHRONOSPHERE, 1)]),
        Seat::dire(HeroId::MEEPO)
            .offset(630, -150)
            .level(6)
            .skills(&[(Ab::EARTHBIND, 1)]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, arena_east(600))
        .until_cast();
    s.advance(600.ms());
    s.observe(ally).has_effect(Ef::EARTHBIND).assert_true();
    s.hero(es)
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, ally)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(ally).pos.assert_within(
        arena_east(600),
        Interval::data("Earthbind prevents Grip pull", fx(0)..=fx(20)),
    );
    s.advance(2.0.s());

    s.hero(lc).cast_on(Ab::DUEL, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally).has_effect(Ef::DUEL).assert_true();
    s.hero(es)
        .refresh_hero(true, true)
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, ally)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(ally).pos.assert_within(
        arena_east(600),
        Interval::data("Duel prevents Grip pull", fx(0)..=fx(60)),
    );
    s.advance(4.5.s());

    s.hero(ally).at(arena_east(600)).refresh_hero(true, true);
    s.hero(void)
        .cast_on(Ab::CHRONOSPHERE, arena_east(600))
        .until_cast();
    s.advance(450.ms());
    s.observe(ally)
        .has_effect(Ef::CHRONOSPHERE_FREEZE)
        .assert_true();
    s.hero(es)
        .refresh_hero(true, true)
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, ally)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(ally).pos.assert_within(
        arena_east(600),
        Interval::data("Chronosphere prevents Grip pull", fx(0)..=fx(20)),
    );
}

#[test]
fn geomagnetic_grip_refuses_black_hole() {
    let (mut s, [es, ally, enigma]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .skills(&[(Ab::GEOMAGNETIC_GRIP, 4)])
            .shard(),
        Seat::rad(HeroId::SVEN).east(600).item(ItemId::HEART),
        Seat::dire(HeroId::ENIGMA)
            .east(850)
            .level(6)
            .skills(&[(Ab::BLACK_HOLE, 1)]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(enigma)
        .cast_on(Ab::BLACK_HOLE, arena_east(600))
        .until_cast();
    s.advance(400.ms());
    s.observe(ally)
        .has_effect(Ef::ENIGMA_BLACK_HOLE)
        .assert_true();
    s.hero(es)
        .try_cast_on(Ab::GEOMAGNETIC_GRIP, ally)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(ally).pos.assert_within(
        arena_east(600),
        Interval::data("Black Hole prevents Grip pull", fx(0)..=fx(40)),
    );
}

// =============================================================================
// Enchant Remnant (Scepter Petrify)
// =============================================================================

#[test]
fn enchant_remnant_scepter_states_ally_range_shatter_gleipnir_bkb_linkens_and_lotus() {
    // Scepter Petrify: mana 150, CD 45s, duration 2.4s, shatter 450 Magical in 450 AoE (+Gleipnir 510)
    // to nearby enemies, enemy range 175 vs ally range 500, stunned+ethereal+invulnerable+phased,
    // BKB spends CD without petrifying/shattering, Linken's blocks & Lotus reflects.
    let (mut s, [es, ally, foe, near_foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(18).scepter(),
        Seat::rad(HeroId::LION).east(-380).item(ItemId::HEART), // inside 500u ally cast range
        Seat::dire(HeroId::SVEN)
            .east(150)
            .item("item_black_king_bar")
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(320) // 170u from foe: inside 450u bare shatter AoE
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(640) // 490u from foe: > 450+24=474 bare, < 510+24=534 Gleipnir!
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Enemy petrify: states (stunned, ethereal, invulnerable, phased), 45s CD, 2.4s shatter hits
    //    near_foe (450*0.73=329) and misses edge_foe (490u > 474 bare).
    s.hero(foe).backpack(ItemId::LINKENS_SPHERE, 0);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(es).cast_on(Ab::PETRIFY, foe).until_cast();
    s.advance(400.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).invulnerable.assert_true();
    s.observe(foe).ethereal.assert_true();
    s.observe(foe).phased.assert_true();
    s.observe(es)
        .ability(Ab::PETRIFY)
        .cooldown
        .assert_in(Interval::data("Petrify hero CD 45s", 44.2.s()..=45.s()));

    s.advance(2.3.s());
    s.observe(foe).invulnerable.assert_false();
    s.observe_damage_since(m1, near_foe)
        .by_ability(Ab::PETRIFY)
        .assert_in(Interval::data(
            "Petrify shatter hits near_foe 450*0.73=329",
            324..=333,
        ));
    s.observe_damage_since(m1, edge_foe)
        .by_ability(Ab::PETRIFY)
        .assert_eq(0);

    // 2. Gleipnir (+60 AoE -> 510u) widens Petrify shatter to hit edge_foe at 490u!
    s.hero(es).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(edge_foe).refresh_hero(true, true);
    s.advance(100.ms());
    let mg = s.checkpoint();
    s.hero(es).cast_on(Ab::PETRIFY, foe).until_cast();
    s.advance(2.7.s());
    s.observe_damage_since(mg, edge_foe)
        .by_ability(Ab::PETRIFY)
        .assert_in(Interval::data(
            "Gleipnir widens Petrify shatter to 510u (hits 490u)",
            320..=336,
        ));

    // 3. Ally cast range 500u (casts on ally at -380u without walking!).
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es).cast_on(Ab::PETRIFY, ally).until_cast();
    s.observe(es).pos.assert_eq(ARENA_WEST);
    s.advance(200.ms());
    s.observe(ally).invulnerable.assert_true();
    s.observe(ally).ethereal.assert_true();

    // 4. Linken's blocks & Lotus reflects Petrify onto Earth Spirit!
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .refresh_hero(true, true);
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(es).cast_on(Ab::PETRIFY, foe).until_cast();
    s.advance(300.ms());
    s.observe(foe).invulnerable.assert_false();
    s.observe(es).invulnerable.assert_true();
    s.observe(es).ethereal.assert_true();
}

#[test]
fn enchant_remnant_does_not_spend_cooldown_on_bkb_enemy() {
    // Control: casting Petrify on a non-BKB enemy spends 45s CD and petrifies them in both engines.
    // Bug: attempting to cast Petrify on an active BKB enemy is rejected (0 CD spent) in live Dota
    // 7029, whereas dotaoss spends the 45s cooldown and 150 mana without petrifying.
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(18).scepter(),
        Seat::dire(HeroId::SVEN)
            .east(150)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: non-BKB foe gets petrified and spends 45s CD.
    s.hero(es).cast_on(Ab::PETRIFY, foe).until_cast();
    s.advance(300.ms());
    s.observe(foe).invulnerable.assert_true();
    s.observe(es)
        .ability(Ab::PETRIFY)
        .cooldown
        .assert_in(Interval::data("Petrify 45s CD - 0.3s", 44.6.s()..=44.8.s()));

    // After expiry + refresh, activate BKB on foe -> live Dota does NOT cast Petrify (CD stays 0)!
    s.advance(2.4.s());
    s.hero(es).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(es).try_cast_on(Ab::PETRIFY, foe).allow_rejected();
    s.advance(500.ms());
    s.observe(foe).invulnerable.assert_false();
    s.observe(es)
        .ability(Ab::PETRIFY)
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
}

#[test]
fn enchant_remnant_shatter_damages_nearby_enemies_not_petrified_target() {
    // Control: nearby enemy (near_foe at 170u) takes 329 Magical shatter damage in BOTH engines.
    // Bug: the petrified enemy hero itself (foe) takes 0 damage in live Dota 7029, whereas dotaoss
    // (`earth_spirit.rs:888`) damages foe for 329 too.
    let (mut s, [es, foe, near_foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(18).scepter(),
        Seat::dire(HeroId::SVEN).east(150).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(320).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(es).cast_on(Ab::PETRIFY, foe).until_cast();
    s.advance(2.7.s());
    s.observe_damage_since(m, near_foe)
        .by_ability(Ab::PETRIFY)
        .assert_in(Interval::data(
            "Control: nearby enemy takes 329 shatter dmg",
            324..=333,
        ));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PETRIFY)
        .assert_eq(0);
}

// =============================================================================
// Magnetize (R)
// =============================================================================

#[test]
fn magnetize_ranks_stone_refresh_spread_propagation_bkb_dispel_and_death_persist() {
    let (mut s, [es, foe, spread_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(25).skills(&[
            (Ab::BOULDER_SMASH, 4),
            (Ab::GEOMAGNETIC_GRIP, 1),
            (Ab::MAGNETIZE, 1),
        ]),
        Seat::dire(HeroId::SVEN)
            .east(220)
            .item(ItemId::MANTA)
            .item(ItemId::HEART), // 27.76% MR (0.7224)
        Seat::dire(HeroId::PUDGE)
            .east(760) // outside 350u cast, inside 600u stone at east(300)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(0, 180)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. R1 Magnetize (40 DPS * 0.7224 = 28.9/s; CD 100s; 6s -> 173 total): check +0.2s, +1.2s, +6.3s.
    let m1 = s.checkpoint();
    s.hero(es).cast(Ab::MAGNETIZE).until_cast();
    s.observe(es)
        .ability(Ab::MAGNETIZE)
        .cooldown
        .assert_in(Interval::data("R1 Magnetize CD 100s", 99.6.s()..=100.s()));
    s.observe(foe)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_true();
    s.observe(spread_foe)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_false();

    s.advance(200.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MAGNETIZE)
        .assert_eq(0);
    s.advance(1.0.s()); // t=1.2s
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MAGNETIZE)
        .assert_in(Interval::data(
            "R1 Magnetize at +1.2s (40*0.7224=29)",
            26..=32,
        ));
    s.advance(5.1.s()); // t=6.3s
    s.observe(foe)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MAGNETIZE)
        .assert_in(Interval::data(
            "R1 Magnetize full 6s: dotaoss 6 ticks (174) / live 180 (magnetize_ticks_every_half_second_not_full_second)",
            174..=180,
        ));

    // 2. R3 + L20R (+35 DPS -> 155 DPS; CD 80s) + BKB pierce + stone spread + slow/silence propagation
    //    (propagated R1 Grip silence uses 2.3s, not 5.0s!) + Basic dispel + death persistence!
    s.hero(es)
        .learn(Ab::MAGNETIZE, 2)
        .talent(TalentSlot::of::<5>()) // +35 Magnetize DPS
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(spread_foe).refresh_hero(true, true);
    s.hero(bkb_foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let m3 = s.checkpoint();
    s.hero(es).cast(Ab::MAGNETIZE).until_cast();
    s.observe(es)
        .ability(Ab::MAGNETIZE)
        .cooldown
        .assert_in(Interval::data("R3 Magnetize CD 80s", 79.6.s()..=80.s()));
    s.observe(bkb_foe)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_true();
    s.advance(1.2.s());
    s.observe_damage_since(m3, bkb_foe)
        .by_ability(Ab::MAGNETIZE)
        .assert_in(Interval::data(
            "1.2s of Magnetize on the BKB foe (46 in both engines)",
            46..=46,
        ));

    // Place stone at east(300) -> spreads Magnetize to spread_foe at east(760)!
    s.advance(2.5.s());
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(300));
    s.advance(300.ms());
    s.observe(spread_foe)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_true();

    // Propagate R1 Grip silence (2.3s) & R4 Boulder Smash slow from foe to spread_foe!
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(260));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::GEOMAGNETIC_GRIP, arena_east(260))
        .until_cast();
    s.advance(400.ms());
    s.observe(foe)
        .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
        .assert_true();
    s.observe(spread_foe)
        .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
        .assert_true();

    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(80));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(220))
        .until_cast();
    s.advance(350.ms());
    s.observe(foe)
        .has_effect(Ef::BOULDER_SMASH_SLOW)
        .assert_true();
    s.observe(spread_foe)
        .has_effect(Ef::BOULDER_SMASH_SLOW)
        .assert_true();

    // Basic dispel (Manta) removes Magnetize from foe cleanly!
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_false();

    // Propagated R1 Grip silence expires at ~2.3s (cleared by +2.5s post-hit)!
    s.advance(1.9.s());
    s.observe(spread_foe)
        .has_effect(Ef::GEOMAGNETIC_GRIP_SILENCE)
        .assert_false();

    // Death persistence: kill ES -> Magnetize on spread_foe keeps ticking!
    let md = s.checkpoint();
    s.hero(foe).hit(es, 5000, DamageKind::Pure);
    s.advance(1.5.s());
    s.observe(es).alive.assert_false();
    s.observe_damage_since(md, spread_foe)
        .by_ability(Ab::MAGNETIZE)
        .assert_in(Interval::data(
            "1.5s after ES died: live 3 half-second ticks (171) / dotaoss 2 one-second ticks (226): magnetize_ticks_every_half_second_not_full_second",
            169..=226,
        ));
}

#[test]
fn magnetize_ticks_every_half_second_not_full_second() {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(6)
            .skills(&[(Ab::MAGNETIZE, 1)]),
        Seat::dire(HeroId::SVEN).east(220).item(ItemId::HEART), // 27% MR (0.73)
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(es).cast(Ab::MAGNETIZE).until_cast();
    s.advance(700.ms()); // live Dota already ticked at 0.5s for 20*0.73 = 14.6!
    s.observe_damage_since(m, foe)
        .by_ability(Ab::MAGNETIZE)
        .assert_in(Interval::data(
            "R1 Magnetize 0.5s tick at +0.7s (20*0.73=14.6)",
            12..=17,
        ));

    // Control: at +1.2s both engines have dealt 1s of DPS (40*0.73 = 29).
    s.advance(500.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::MAGNETIZE)
        .assert_in(Interval::data(
            "Control: R1 Magnetize at +1.2s (40*0.73=29)",
            26..=32,
        ));
}

fn l25r_self_magnetize_arena() -> (TestServer, [dotaoss_testkit::SeatHandle; 2]) {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(25)
            .skills(&[(Ab::MAGNETIZE, 3)]),
        Seat::dire(HeroId::SVEN)
            .east(220)
            .item(ItemId::MANTA)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(es).talent(TalentSlot::of::<7>()); // L25R Magnetize self
    s.advance(100.ms());

    s.hero(es).cast(Ab::MAGNETIZE).until_cast();
    s.advance(100.ms());
    // Control: enemy inside 350u gets Magnetize in both engines.
    s.observe(foe)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_true();
    (s, [es, foe])
}

#[test]
fn magnetize_l25r_self_magnetize_puts_the_magnetize_modifier_on_earth_spirit() {
    let (s, [es, _foe]) = l25r_self_magnetize_arena();
    s.observe(es)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_true();
}

#[test]
fn magnetize_l25r_self_magnetize_does_not_reapply_to_a_dispelled_enemy() {
    let (mut s, [_es, foe]) = l25r_self_magnetize_arena();
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(250.ms());
    s.observe(foe)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_false();
}

#[test]
fn shard_grip_stops_a_pulled_ally_120_units_from_earth_spirit() {
    let (mut s, [es, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(20)
            .skills(&[(Ab::GEOMAGNETIC_GRIP, 4)]),
        Seat::rad(HeroId::LION).east(900).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).offset(400, 225),
    ])
    .passive()
    .build();
    s.hero(es).shard().refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(es).cast_on(Ab::GEOMAGNETIC_GRIP, ally).until_cast();
    s.advance(500.ms());
    // Control: the pull runs at 900u/s in both engines (900 -> 450 after 0.5s).
    s.observe(ally).pos.assert_within(
        arena_east(450),
        Interval::data("Shard Grip pulls the ally at 900u/s", fx(0)..=fx(40)),
    );
    s.advance(1.5.s());
    s.observe(ally).pos.assert_outside(ARENA_WEST, fx(100));
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data("pull ends 120u from ES (live)", fx(0)..=fx(140)),
    );
}

/// Live 7029: with Gleipnir (+60 AoE), Shard Geomagnetic Grip ally pull stops at ~180..205u
/// (measured 194.25u), whereas `earth_spirit.rs:1224` uses unwidened `GEOMAGNETIC_GRIP_HERO_STOP`
/// (120u).
#[test]
fn earth_spirit_shard_grip_with_gleipnir_stops_pulled_ally_at_widened_radius() {
    let (mut s, [es, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(20)
            .skills(&[(Ab::GEOMAGNETIC_GRIP, 4)])
            .shard()
            .item("item_gungir"),
        Seat::rad(HeroId::LION).east(900).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).offset(400, 350),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(es).cast_on(Ab::GEOMAGNETIC_GRIP, ally).until_cast();
    s.advance(1.8.s());
    // Live 7029 stops pulled ally at ~180..205u with Gleipnir; dotaoss stops at 120u.
    s.observe(ally).pos.assert_outside(ARENA_WEST, fx(175));
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Gleipnir Shard Grip ally pull ends 180..205u from ES",
            fx(0)..=fx(210),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: an enchanted Stone Remnant shatters at once"]
fn enchanted_stone_remnant_shatters_after_its_duration() {
    let (mut s, [spirit, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(18).scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(spirit)
        .cast_on(Ab::STONE_CALLER, arena_offset(100, 0))
        .until_cast();
    s.advance(200.ms());

    let enchanted = s.checkpoint();
    s.hero(spirit)
        .cast_on(Ab::PETRIFY, arena_offset(100, 0))
        .until_cast();
    s.advance(2.s());
    s.observe_damage_since(enchanted, foe)
        .by_ability(Ab::PETRIFY)
        .assert_eq(0);
    s.advance(700.ms());
    s.observe_damage_since(enchanted, foe)
        .by_ability(Ab::PETRIFY)
        .assert_in(Interval::data(
            "450 magic damage on Pudge's resistance",
            317..=322,
        ));
}

#[test]
#[ignore = "pv3 RED: Magnetize hands a silence on to creeps"]
fn magnetized_creep_does_not_share_the_silence_of_a_hero() {
    let (mut s, [spirit, sharer, gripped]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .skills(&[(Ab::MAGNETIZE, 3), (Ab::GEOMAGNETIC_GRIP, 4)]),
        Seat::dire(HeroId::PUDGE)
            .offset(-200, 100)
            .level(10)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(100, -250)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let khan = s.spawn_demo_neutral_at(spirit, NeutralKind::CentaurKhan, arena_offset(-250, -100));
    s.unit(khan).hold();
    s.advance(100.ms());
    s.hero(spirit).cast(Ab::MAGNETIZE).until_cast();
    s.advance(100.ms());

    // The stone is dragged through Sven alone.
    s.hero(spirit)
        .cast_on(Ab::STONE_CALLER, arena_offset(100, -500))
        .until_cast();
    s.advance(100.ms());
    s.hero(spirit)
        .cast_on(Ab::GEOMAGNETIC_GRIP, arena_offset(100, -500))
        .until_cast();
    s.advance(400.ms());

    s.observe(gripped).silenced.assert_true();
    s.observe(sharer).silenced.assert_true();
    s.observe(khan)
        .has_effect(Ef::EARTH_SPIRIT_MAGNETIZE)
        .assert_true();
    s.observe(khan).silenced.assert_false();
}
