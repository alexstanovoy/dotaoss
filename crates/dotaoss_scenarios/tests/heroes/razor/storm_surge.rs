//! Storm Surge (`razor_storm_surge`): ranks 1–4 damage & slow on targeted spell, 3-target cap
//! with hero priority, internal CD (2.5s / Shard 0.5s during Eye), targeted item (Dagon) negative,
//! BKB negative, Linken's probe, Break, L20L (+35% dmg / +35 slow), search radius hull reach
//! (740u + 760u Gleipnir widening), Shard hitting all enemies inside Eye of the Storm,
//! and 20% attack proc check.

use dotaoss_proto::{AbilityId as Ab, DemoUnit, EffectId as Ef, Fixed, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset};

use super::{axe_l1_magic, fx, pudge_l1_magic};
use dotaoss_core::NeutralKind;

#[test]
fn storm_surge_ranks_1_to_4_spell_target_hero_priority_l20l_break_and_gleipnir() {
    // KV 7029 `razor_storm_surge`:
    //   strike_damage: 65 / 100 / 135 / 170 (+35% L20L -> 229.5)
    //   strike_move_slow_pct: 25 / 30 / 35 / 40% (+35 L20L -> 75%) for 1.0s
    //   strike_target_count: 3 (prioritizes heroes), strike_search_radius: 700 (+75 Gleipnir = 775)
    //   strike_internal_cd: 2.5s, Breakable, 100% on enemy unit-targeted spell!
    let (mut s, [r, lion, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR).level(20).learn(Ab::STORM_SURGE, 1),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(6)
            .learn(Ab::HEX, 1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(650)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .at(offset(arena_east(450), 0, 180))
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    // Spawn a closer Dire melee creep at (300, -60): Storm Surge hits <= 3 targets and prioritizes
    // ALL 3 heroes (Lion, Sven, Axe) over the closer melee creep -> creep takes 0!
    let c1 = s.spawn_demo_melee_creep(r, Team::Dire, offset(arena_east(300), 0, -60));
    s.advance(100.ms());
    s.unit(c1).hold();

    // R1 (65 dmg, -25% slow): Lion casts Hex on Razor -> hits Lion, Sven, Axe (hero priority!), NOT closer creep c1!
    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, sven)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(pudge_l1_magic(65));
    s.observe(sven)
        .has_effect(Ef::STORM_SURGE_SLOW)
        .assert_true();
    s.observe(sven)
        .move_speed
        .assert_eq(Fixed::from_ratio(325 * 75, 100));
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::STORM_SURGE)
        .assert_in(Interval::data(
            "R1 Storm Surge hits casting Lion (~46)",
            45..=50,
        ));
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(axe_l1_magic(65));
    // 3-target cap + hero priority: closer creep c1 is untouched!
    s.observe_damage_since(m1, c1)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(0);

    // Wait out Hex (2.5s) & internal CD (2.5s); upgrade to R4 + L20L (`special_bonus_unique_razor_storm_surge_damage_and_slow`):
    // 170 * 1.35 = 229.5 dmg (on Sven 73%: 168!), -75% slow (325 * 0.25 = 81.25 -> floor 100 MS!).
    s.advance(3.2.s());
    s.hero(r)
        .learn(Ab::STORM_SURGE, 3)
        .talent("special_bonus_unique_razor_storm_surge_damage_and_slow");
    s.hero(lion).refresh_hero(true, true);
    let m4 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m4, sven)
        .by_ability(Ab::STORM_SURGE)
        .assert_in(Interval::data(
            "R4+L20L Storm Surge on L1 Sven (229.5 * 0.73 = 167.5)",
            166..=169,
        ));
    s.observe(sven).move_speed.assert_eq(fx(100));

    // Gleipnir widens search radius: test geometry probe separately; here verify Break & L20L!
    // Break disables Storm Surge -> 0 damage on targeted spell!
    s.advance(3.2.s());
    s.break_passives(r, 3.0.s());
    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_brk, lion)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(0);
}

#[test]
fn storm_surge_search_radius_centers_on_triggering_enemy_not_razor() {
    // Live Dota 7029 centers Storm Surge's 700u (+75 Gleipnir) search radius on the TRIGGERING
    // enemy (`lion` at east(450)), not on Razor:
    //   - Control: Sven at east(650) (200u from Lion, 650u from Razor) -> hit (125).
    //   - Test 1: Sven at east(850) (400u from Lion <= 700u, 850u from Razor > 700u) -> hit (125).
    //   - Test 2: Sven at offset(-320, 0) (320u from Razor <= 700u, 770u from Lion > 700u) ->
    //     missed bare (0) and hit with Gleipnir (+75 -> 775u from Lion: 125).
    let (mut s, [r, lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(10)
            .learn(Ab::STORM_SURGE, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(6)
            .learn(Ab::HEX, 1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(650)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Sven at east(650) (200u from Lion, 650u from Razor) -> hit (125) in BOTH!
    let m_ctrl = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, sven)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(pudge_l1_magic(170));

    // Test 1: Sven at east(850) (400u from Lion, 850u from Razor) -> hit (125).
    s.advance(3.2.s());
    s.hero(sven).at(arena_east(850)).hold();
    s.hero(lion).refresh_hero(true, true);
    let m_e850 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_e850, sven)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(pudge_l1_magic(170));

    // Test 2: Sven at east(-320) (320u from Razor, 770u from Lion) -> missed bare (0).
    s.advance(3.2.s());
    s.hero(sven).at(arena_east(-320)).hold();
    s.hero(lion).refresh_hero(true, true);
    let m_w320 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_w320, sven)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(0);

    // Control 2 / Gleipnir on Lion-centered search: equip Gleipnir (+75 -> 775u from Lion):
    // Sven at east(-320) (770u from Lion) is now HIT (125).
    s.advance(3.2.s());
    s.hero(r).item("item_gungir");
    s.hero(lion).refresh_hero(true, true);
    let m_gl = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_gl, sven)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(pudge_l1_magic(170));
}

#[test]
fn storm_surge_targeted_item_bkb_and_internal_cd() {
    // Verified on live Dota 7029:
    //   1. Unit-targeted item (`item_dagon`) does NOT trigger Storm Surge (0 dmg).
    //   2. Storm Surge does NOT pierce BKB (0 dmg on BKB'd Axe, while non-BKB Lion is hit).
    //   3. Bare internal CD is 2.5s: 2nd targeted spell at +1.0s deals 0 dmg; at +3.0s deals full dmg.
    let (mut s, [r, lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(10)
            .learn(Ab::STORM_SURGE, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(6)
            .learn(Ab::HEX, 1)
            .item("item_dagon")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(300)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Targeted item (Dagon) on Razor -> does NOT trigger Storm Surge (0 dmg)!
    let m_item = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon", r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_item, lion)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(0);

    // 2. BKB on Axe + Lion casts Hex -> hits Lion (~120), does NOT hit BKB'd Axe (0)!
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, lion)
        .by_ability(Ab::STORM_SURGE)
        .assert_in(Interval::data(
            "R4 Storm Surge hits casting Lion (~120)",
            118..=125,
        ));
    s.observe_damage_since(m_bkb, axe)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(0);

    // 3. Internal CD 2.5s: Hex again at +1.0s -> 0 dmg; Hex again after +2.8s -> hits (~120)!
    s.advance(1.0.s());
    s.hero(lion).refresh_hero(true, true);
    let m_cd = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_cd, lion)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(0);

    s.advance(2.8.s());
    s.hero(lion).refresh_hero(true, true);
    let m_ok = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ok, lion)
        .by_ability(Ab::STORM_SURGE)
        .assert_in(Interval::data(
            "Storm Surge fires again after 2.5s internal CD (~120)",
            118..=125,
        ));
}

#[test]
fn storm_surge_shard_during_eye_of_the_storm_hits_all_in_storm_and_reduces_cd() {
    // Shard during Eye of the Storm:
    //   - `hit_targets_inside_eye_of_the_storm = 1`: hits ALL enemies inside Eye radius (500u),
    //     exceeding the normal 3-target cap!
    //   - `strike_cd_reduction_during_storm = 2.0s`: internal CD drops 2.5s -> 0.5s!
    let (mut s, [r, lion]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .skills(&[(Ab::STORM_SURGE, 4), (Ab::EYE_OF_THE_STORM, 3)])
            .shard()
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(6)
            .learn(Ab::HEX, 1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    // Spawn 4 Dire melee creeps inside 500u Eye radius -> total 5 enemies (Lion + 4 creeps)!
    let c1 = s.spawn_demo_melee_creep(r, Team::Dire, offset(arena_east(220), 0, 100));
    let c2 = s.spawn_demo_melee_creep(r, Team::Dire, offset(arena_east(220), 0, -100));
    let c3 = s.spawn_demo_melee_creep(r, Team::Dire, offset(arena_east(320), 0, 100));
    let c4 = s.spawn_demo_melee_creep(r, Team::Dire, offset(arena_east(320), 0, -100));
    s.advance(100.ms());
    for c in [c1, c2, c3, c4] {
        s.unit(c).hold();
    }

    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::STORM_SURGE)
        .assert_in(Interval::data("Shard Storm Surge hits Lion", 118..=130));
    for c in [c1, c2, c3, c4] {
        s.observe_damage_since(m1, c)
            .by_ability(Ab::STORM_SURGE)
            .assert_eq(170);
    }

    // Internal CD reduced to 0.5s during Eye: wait 0.8s (< bare 2.5s!) + refresh Lion Hex -> triggers AGAIN!
    s.advance(0.8.s());
    s.hero(lion).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, r).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, lion)
        .by_ability(Ab::STORM_SURGE)
        .assert_in(Interval::data(
            "Shard 0.5s internal CD lets Storm Surge fire again at +0.8s",
            118..=130,
        ));
}

#[test]
fn storm_surge_attack_proc_rate_and_break_blocks_attack_procs() {
    // Under Break: 3.5s of attacks deal 0 Storm Surge damage.
    // Unbroken with Shard + Eye of the Storm (40% proc chance, 0.5s CD) over 10s (~15+ attacks,
    // P(0 procs) = 0.6^15 = 4.7e-4, >3.5σ): at least 1 Storm Surge proc fires!
    // Give Axe 4x Heart so Axe comfortably survives Eye + Storm Surge over the full 10s window!
    let (mut s, [r, axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .skills(&[(Ab::STORM_SURGE, 4), (Ab::EYE_OF_THE_STORM, 3)])
            .shard()
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(140)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Broken: Axe attacks Razor for 3.5s -> 0 Storm Surge damage!
    s.break_passives(r, 4.0.s());
    let m_brk = s.checkpoint();
    s.hero(axe).attack(r);
    s.advance(3.5.s());
    s.hero(axe).stop();
    s.observe_damage_since(m_brk, axe)
        .by_ability(Ab::STORM_SURGE)
        .assert_eq(0);

    // Unbroken + Eye + Shard (40% per hit, 0.5s CD): over 10s (~15 hits, P(0)=4.7e-4 >3.5σ):
    s.advance(0.8.s());
    s.observe(r).broken.assert_false();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    let m_proc = s.checkpoint();
    s.hero(axe).attack(r);
    s.advance(10.0.s());
    s.hero(axe).stop();
    s.observe_damage_since(m_proc, axe)
        .by_ability(Ab::STORM_SURGE)
        .assert_in(Interval::data(
            "Shard+Eye 40% Storm Surge attack procs over 10s (~15 hits, P(0)<5e-4 >3.5sigma)",
            axe_l1_magic(170)..=axe_l1_magic(170) * 18,
        ));
}

#[test]
fn storm_surge_damage_is_amplified_by_kaya_spell_amp() {
    // R4 Storm Surge (170 magic) against L1 Lion (26.4% MR -> 125 bare, +10% Kaya & Sange -> 137).
    let (mut s, [r_bare, r_kaya, lion_a, lion_b]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(7)
            .learn(Ab::STORM_SURGE, 4)
            .item(ItemId::HEART),
        Seat::rad(HeroId::RAZOR)
            .offset(0, 1600)
            .level(7)
            .learn(Ab::STORM_SURGE, 4)
            .item(ItemId::HEART)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .learn(Ab::HEX, 1)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LION)
            .offset(350, 1600)
            .level(1)
            .learn(Ab::HEX, 1)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: bare Razor deals unamplified R4 Storm Surge damage (~124..126).
    let m_bare = s.checkpoint();
    s.hero(lion_a).cast_on(Ab::HEX, r_bare).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_bare, lion_a)
        .by_ability(Ab::STORM_SURGE)
        .assert_in(Interval::data(
            "control: bare Storm Surge (~125)",
            123..=127,
        ));

    // Kaya & Sange (+10% spell amp) amplifies Storm Surge (~136..139).
    let m_kaya = s.checkpoint();
    s.hero(lion_b).cast_on(Ab::HEX, r_kaya).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_kaya, lion_b)
        .by_ability(Ab::STORM_SURGE)
        .assert_in(Interval::data(
            "Kaya & Sange +10% amplified Storm Surge (~137)",
            135..=140,
        ));
}

/// Storm Surge strikes its trigger and two more, those of the trigger's own kind first: a creep's
/// spell brings it down on creeps, with three heroes just as near.
#[test]
fn storm_surge_set_off_by_a_creep_strikes_creeps_before_heroes() {
    let (mut s, [razor, lion, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR).level(20).learn(Ab::STORM_SURGE, 4),
        Seat::dire(HeroId::LION).east(450),
        Seat::dire(HeroId::SVEN).east(600),
        Seat::dire(HeroId::AXE).offset(450, 180),
    ])
    .passive()
    .build();
    let harpy = DemoUnit::Neutral {
        id: NeutralKind::HarpyStorm.id(),
    };
    let harpy = s.spawn_unit(lion, Team::Dire, harpy, arena_offset(300, 100));
    let near = s.spawn_demo_melee_creep(lion, Team::Dire, arena_offset(300, 250));
    let nearer = s.spawn_demo_melee_creep(lion, Team::Dire, arena_offset(200, 180));
    s.advance(100.ms());
    for creep in [harpy, near, nearer] {
        s.unit(creep).hold();
    }
    let mark = s.checkpoint();
    let lightning = ab("harpy_storm_chain_lightning");
    s.unit(harpy).cast_on(lightning, razor).until_cast();
    s.advance(200.ms());
    for creep in [harpy, near, nearer] {
        s.observe_damage_since(mark, creep)
            .by_ability(Ab::STORM_SURGE)
            .assert_eq(170);
    }
    for hero in [lion, sven, axe] {
        s.observe_damage_since(mark, hero)
            .by_ability(Ab::STORM_SURGE)
            .assert_eq(0);
    }
}

/// Among candidates of the trigger's own kind, Storm Surge strikes the nearest units rather than
/// taking the lowest entity slots.
#[test]
fn storm_surge_strikes_nearest_targets_of_trigger_kind_not_lowest_slots() {
    let (mut s, [razor, lion, sven, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR).level(20).learn(Ab::STORM_SURGE, 4),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(6)
            .learn(Ab::HEX, 1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(450, 600)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(450, -600)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(550).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, razor).until_cast();
    s.advance(150.ms());

    let dmg = |s: &TestServer, seat| {
        s.events_for(seat)
            .since(mark)
            .damaged(seat)
            .by_ability(Ab::STORM_SURGE)
            .total()
    };
    let (lion_dmg, sven_dmg, axe_dmg, pudge_dmg) =
        (dmg(&s, lion), dmg(&s, sven), dmg(&s, axe), dmg(&s, pudge));
    assert!(lion_dmg > 0, "trigger Lion must be struck");
    assert!(
        pudge_dmg > 0,
        "nearest bystander Pudge (100u from Lion) must be struck; got lion={lion_dmg} sven={sven_dmg} axe={axe_dmg} pudge={pudge_dmg}"
    );
    assert_eq!(
        sven_dmg, 0,
        "farther bystander Sven (600u from Lion) must not beat Pudge by slot order; got lion={lion_dmg} sven={sven_dmg} axe={axe_dmg} pudge={pudge_dmg}"
    );
    assert!(
        axe_dmg > 0,
        "third Storm Surge target must strike Axe; got lion={lion_dmg} sven={sven_dmg} axe={axe_dmg} pudge={pudge_dmg}"
    );
}
