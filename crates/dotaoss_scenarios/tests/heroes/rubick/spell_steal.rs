//! Spell Steal (`rubick_spell_steal`) tests for Rubick (`npc_dota_hero_rubick`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, CooldownView, EffectId as Ef, HeroId, TalentSlot, Ticks};
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east};

#[test]
fn spell_steal_ranks_cd_mana_stolen_cdr_bkb_linkens_lotus_scepter_two_slots_and_death() {
    // Spell Steal: mana 25, CD 16/10/4s, stolen CDR 10/20/30% (Sven R4 Warcry 24s -> 16.8s at R3),
    // pierces BKB, blocked by Linken's Sphere, IGNORES Lotus Orb, Scepter holds 2 spells,
    // death clears stolen spells!
    let (mut s, [r, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(25)
            .items(["item_energy_booster", "item_energy_booster"]),
        Seat::dire(HeroId::SVEN)
            .level(6)
            .east(350)
            .skills(&[(Ab::WARCRY, 4), (Ab::STORM_BOLT, 4)])
            .items([
                "item_sphere",
                "item_lotus_orb",
                "item_black_king_bar",
                "item_energy_booster",
                "item_vitality_booster",
            ]),
        Seat::dire(HeroId::LINA)
            .level(6)
            .offset(350, 200)
            .learn(Ab::DRAGON_SLAVE, 4)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's blocks Spell Steal -> Rubick does NOT gain Warcry!
    s.hero(sven).cast(Ab::WARCRY).until_cast();
    s.hero(r).learn(Ab::SPELL_STEAL, 1);
    s.advance(100.ms());
    s.hero(r).cast_on(Ab::SPELL_STEAL, sven).until_cast();
    s.advance(0.6.s());
    s.observe(r).assert_lacks_ability(Ab::WARCRY);

    // 2. Ranks 1..3 CD (16/10/4s), pierces BKB & ignores Lotus Orb!
    s.hero(sven).backpack("item_sphere", 0);
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    for (idx, exp_cd_ms) in [16_000u64, 10_000, 4_000].into_iter().enumerate() {
        if idx > 0 {
            s.hero(r).learn(Ab::SPELL_STEAL, 1);
        }
        s.hero(r).refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(r).cast_on(Ab::SPELL_STEAL, sven).until_cast();
        s.observe(r)
            .ability(Ab::SPELL_STEAL)
            .cooldown
            .assert_in(Interval::data(
                "Spell Steal rank CD",
                Duration::from_millis(exp_cd_ms - 400)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        s.advance(0.5.s());
        s.observe(r).ability(Ab::WARCRY).level.assert_eq(4);
    }

    // 3. Stolen CDR at R3 Spell Steal = 30% (Sven R4 Warcry 24s -> 16.8s)!
    s.hero(r).cast(Ab::WARCRY).until_cast();
    s.observe(r)
        .ability(Ab::WARCRY)
        .cooldown
        .assert_in(Interval::data(
            "R3 Spell Steal 30% CDR on R4 Warcry (24s -> 16.8s)",
            16_200.ms()..=17_000.ms(),
        ));

    // 4. Without Scepter, stealing Dragon Slave replaces Warcry (0);
    //    WITH Scepter, stealing Warcry back keeps BOTH Warcry AND Dragon Slave!
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.hero(r).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(r).cast_on(Ab::SPELL_STEAL, lina).until_cast();
    s.advance(0.6.s());
    s.observe(r).ability(Ab::DRAGON_SLAVE).level.assert_eq(4);
    s.observe(r).assert_lacks_ability(Ab::WARCRY);

    s.hero(r)
        .item("item_ultimate_scepter")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(r).cast_on(Ab::SPELL_STEAL, sven).until_cast();
    s.advance(0.6.s());
    s.observe(r).ability(Ab::WARCRY).level.assert_eq(4);
    s.observe(r).ability(Ab::DRAGON_SLAVE).level.assert_eq(4);

    // 5. Death clears stolen spells!
    s.hero(r).suicide();
    s.advance(200.ms());
    s.observe(r).alive.assert_false();
    s.observe(r).assert_lacks_ability(Ab::WARCRY);
    s.observe(r).assert_lacks_ability(Ab::DRAGON_SLAVE);
}

#[test]
fn spell_steal_l25l_30pct_spell_amp_applies_to_stolen_dragon_slave() {
    // Live Dota 7029: learning L25L (`special_bonus_unique_rubick_5`, +30% stolen spell amp)
    // increases stolen R4 Dragon Slave damage on L6 Lina from 170 -> 220 (+30%).
    let (mut s, [r, lina]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(25)
            .learn(Ab::SPELL_STEAL, 3)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA)
            .level(6)
            .east(350)
            .learn(Ab::DRAGON_SLAVE, 4)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.hero(r).cast_on(Ab::SPELL_STEAL, lina).until_cast();
    s.advance(0.6.s());
    s.observe(r).ability(Ab::DRAGON_SLAVE).level.assert_eq(4);

    // In-test control passing in both engines: baseline stolen R4 Dragon Slave deals ~170!
    let mk0 = s.checkpoint();
    s.hero(r)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(mk0, lina).assert_in(Interval::data(
        "Control: baseline stolen R4 Dragon Slave (170)",
        170..=170,
    ));

    // Learn L25L (+30% stolen spell amp): live Dota 7029 deals 220.
    s.hero(r)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    let mk1 = s.checkpoint();
    s.hero(r)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(mk1, lina).assert_in(Interval::data(
        "L25L (+30%) stolen R4 Dragon Slave deals 220",
        220..=220,
    ));
}

/// Dota 7.42a (build 7029): a soul's Spell Steal never goes off, while its Fade Bolt does, so what
/// sent the soul out and what calls it home stay with it.
#[test]
fn spell_steal_does_not_go_off_for_the_soul_of_a_rubick_in_a_stolen_nothl_projection() {
    use dotaoss_proto::EffectId as Ef;

    let (mut s, [rubick, dazzle, lion]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(25)
            .skills(&[(Ab::SPELL_STEAL, 3), (Ab::FADE_BOLT, 4)]),
        Seat::dire(HeroId::DAZZLE)
            .level(18)
            .east(400)
            .learn(Ab::NOTHL_PROJECTION, 3),
        Seat::dire(HeroId::LION)
            .level(18)
            .offset(400, 200)
            .learn(Ab::EARTH_SPIKE, 4),
    ])
    .passive()
    .build();
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(600))
        .until_cast();
    s.advance(1.5.s());
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, dazzle).until_cast();
    s.advance(1.s());
    s.hero(rubick).refresh_hero(true, true);
    s.hero(rubick)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(-200))
        .until_effect(rubick, Ef::NOTHL_PROJECTION_BODY);
    let soul = s.summoned(rubick, Ab::NOTHL_PROJECTION, "npc_dota_hero_rubick", 0);
    s.advance(1.2.s());
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_east(900))
        .until_cast();
    s.advance(1.s());

    s.unit(soul).cast_on(Ab::FADE_BOLT, lion).until_cast();
    s.advance(300.ms());
    s.unit(soul)
        .try_cast_on(Ab::SPELL_STEAL, lion)
        .allow_rejected();
    s.advance(1.5.s());
    s.observe(soul)
        .ability(Ab::SPELL_STEAL)
        .cooldown
        .assert_eq(0.ms());
    s.observe(soul).assert_lacks_ability(Ab::EARTH_SPIKE);
    s.observe(soul)
        .ability(Ab::NOTHL_PROJECTION_END)
        .level
        .assert_eq(3);

    s.unit(soul).cast(Ab::NOTHL_PROJECTION_END);
    s.wait_effect_end(rubick, Ef::NOTHL_PROJECTION_BODY);
    s.observe(rubick).stunned.assert_false();
    s.observe(rubick)
        .ability(Ab::NOTHL_PROJECTION)
        .level
        .assert_eq(3);
}

#[test]
fn rubick_scepter_second_stolen_spell_persists_when_scepter_is_backpacked_or_dropped() {
    let (mut s, [rubick, lina, lion]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(18)
            .learn(Ab::SPELL_STEAL, 3)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 4),
        Seat::dire(HeroId::LION)
            .offset(350, 200)
            .level(7)
            .learn(Ab::EARTH_SPIKE, 4),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_east(800))
        .until_cast();
    s.advance(500.ms());

    s.hero(rubick).cast_on(Ab::SPELL_STEAL, lina).until_cast();
    s.advance(600.ms());
    s.hero(rubick).refresh_hero(true, true);
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, lion).until_cast();
    s.advance(600.ms());

    // Control: Rubick holds both stolen spells.
    s.observe(rubick)
        .ability(Ab::EARTH_SPIKE)
        .level
        .assert_eq(4);
    s.observe(rubick)
        .ability(Ab::DRAGON_SLAVE)
        .level
        .assert_eq(4);

    // Move Scepter to backpack -> both stolen spells remain on the bar.
    s.hero(rubick).backpack("item_ultimate_scepter", 0);
    s.advance(400.ms());
    s.observe(rubick)
        .ability(Ab::EARTH_SPIKE)
        .level
        .assert_eq(4);
    s.observe(rubick)
        .ability(Ab::DRAGON_SLAVE)
        .level
        .assert_eq(4);
}

/// Curiosity lengthens every buff Rubick gives. A stolen Moonlight Shadow holds that long on him
/// and his ally, a fade broken on the way changes neither its end nor its full length, and the
/// time left never passes the full length.
#[test]
fn stolen_moonlight_shadow_holds_for_its_curiosity_lengthened_duration() {
    let (mut s, [rubick, ally, mirana]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(25)
            .learn(Ab::SPELL_STEAL, 3)
            .items(["item_energy_booster", "item_energy_booster"]),
        Seat::rad(HeroId::AXE)
            .offset(0, 200)
            .level(7)
            .learn(Ab::BERSERKERS_CALL, 1),
        Seat::dire(HeroId::MIRANA)
            .level(18)
            .east(400)
            .learn(Ab::MOONLIGHT_SHADOW, 3),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(mirana).cast(Ab::MOONLIGHT_SHADOW).until_cast();
    let plain = moonlight_clock(&s, mirana).total;
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, mirana).until_cast();
    s.advance(0.6.s());
    s.hero(rubick).cast(Ab::MOONLIGHT_SHADOW).until_cast();

    let laid = [rubick, ally].map(|seat| (seat, moonlight_clock(&s, seat)));
    for (seat, clock) in laid {
        assert!(clock.total > plain, "{seat:?}: {clock:?} against {plain:?}");
        assert!(clock.left <= clock.total, "{seat:?}: {clock:?}");
    }
    let began = s.view_of(ally).as_view().tick;
    s.advance(3.s());
    s.observe(ally).invisible.assert_true();
    s.hero(ally).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(ally).invisible.assert_false();
    for (seat, clock) in laid {
        let now = moonlight_clock(&s, seat);
        let passed = s.view_of(ally).as_view().tick.index() - began.index();
        assert_eq!(now.total, clock.total, "{seat:?}");
        assert_eq!(now.left.count() + passed, clock.left.count(), "{seat:?}");
    }

    let left = moonlight_clock(&s, ally).left.count();
    s.advance(s.ticks_to_dur(Ticks::new(left - 2)));
    s.observe(ally)
        .has_effect(Ef::MOONLIGHT_SHADOW)
        .assert_true();
    s.advance(s.ticks_to_dur(Ticks::new(3)));
    s.observe(ally)
        .has_effect(Ef::MOONLIGHT_SHADOW)
        .assert_false();
}

fn moonlight_clock(s: &TestServer, seat: SeatHandle) -> CooldownView {
    s.view(seat)
        .effect(Ef::MOONLIGHT_SHADOW)
        .and_then(|effect| effect.time)
        .expect("a hero under Moonlight Shadow")
}
