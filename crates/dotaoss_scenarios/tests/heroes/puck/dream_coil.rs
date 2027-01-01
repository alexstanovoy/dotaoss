//! Puck Dream Coil (R) & Scepter rapid-fire scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn puck_dream_coil_ranks_no_init_stun_break_talents_sny_bkb_and_scepter_backpack() {
    // Build 7029 Dream Coil:
    //   coil_duration = 5.0 / 5.5 / 6.0s (NOT shortened by SnY Status Resist!),
    //   coil_initial_damage = 175 / 250 / 325 (+200 L20L -> 525), NO initial stun,
    //   coil_break_damage = 200 / 300 / 400 (+200 L20L -> 600), break stun = 1.5 / 2.0 / 2.5s,
    //   CD = 80 / 75 / 70s (-30s L25R -> 40s), mana = 125 / 175 / 225, break_radius = 600.
    //   Scepter rapid-fire attacks through stun/disarm on Puck, continues after backpacking Scepter,
    //   and attacks BKB'd coiled targets (reduced magic break dmg without stun on snap!).
    let (mut s, [puck, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(25)
            .learn(Ab::DREAM_COIL, 3)
            .talent(TalentSlot::of::<4>()) // L20L +200 Dream Coil initial & break dmg
            .talent(TalentSlot::of::<7>()) // L25R -30s Dream Coil CD -> 40s
            .items(["item_ultimate_scepter", "item_hyperstone"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::SANGE_AND_YASHA,
                ItemId::BLINK_DAGGER,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(300, 160)
            .level(1)
            .items([
                "item_black_king_bar",
                "item_heart",
                "item_heart",
                "item_heart",
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Cast R3 Dream Coil with Scepter + L20L + L25R; backpack Scepter immediately after cast!
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_init = s.checkpoint();
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, arena_offset(300, 80))
        .until_effect(foe, Ef::DREAM_COIL);
    s.hero(puck).backpack("item_ultimate_scepter", 0);

    // Initial hit = 525 raw (~382 vs L1 Lion), NO initial stun, 40s CD, BKB'd foe coiled too!
    s.observe(foe).stunned.assert_false();
    s.observe(bkb_foe).has_effect(Ef::DREAM_COIL).assert_true();
    s.observe(puck)
        .ability(Ab::DREAM_COIL)
        .cooldown
        .assert_in(Interval::data(
            "L25R Dream Coil 40s CD",
            39.2.s()..=40.0.s(),
        ));
    s.observe_damage_since(m_init, foe)
        .by_ability(Ab::DREAM_COIL)
        .assert_in(Interval::data(
            "R3 + L20L Dream Coil initial 525 Magical (~382)",
            370..=395,
        ));

    // Leash prevents Blink Dagger while coiled.
    s.hero(foe)
        .try_use_item_on(ItemId::BLINK_DAGGER, arena_east(-350))
        .allow_rejected();
    s.advance(100.ms());
    s.observe(foe).pos.assert_eq(arena_east(300));

    // Scepter rapid-fire attacks BOTH foe and bkb_foe even while Puck is stunned & Scepter backpacked!
    // (Use total damage: live Dota 7029 attributes Scepter Coil attacks to `puck_dream_coil` while
    //  dotaoss attributes them to `__attack__`.)
    let m_rf = s.checkpoint();
    s.hero(foe).stun(puck, 2.5.s());
    s.advance(2.2.s());
    s.observe_damage_since(m_rf, foe).assert_in(Interval::data(
        "Scepter rapid-fire attacks foe while Puck stunned & backpacked",
        70..=750,
    ));
    s.observe_damage_since(m_rf, bkb_foe)
        .assert_in(Interval::data(
            "Scepter rapid-fire attacks BKB'd coiled target",
            70..=750,
        ));

    // SnY 20% SR does NOT shorten R3 6.0s coil duration (6.0 * 0.8 = 4.8s -> still coiled at 5.2s!).
    s.advance(2.9.s());
    s.observe(foe).has_effect(Ef::DREAM_COIL).assert_true();

    // Snap BKB'd target (> 600u): reduced Magical break dmg (~175 = 600 * 0.292) & NO stun!
    let m_bsnap = s.checkpoint();
    s.hero(bkb_foe).at(arena_offset(-350, 160)).stop();
    s.advance(250.ms());
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(m_bsnap, bkb_foe)
        .by_ability(Ab::DREAM_COIL)
        .assert_in(Interval::data(
            "Snapping BKB'd L20L coil deals reduced Magic dmg (~175)",
            155..=200,
        ));

    // Snap non-BKB target (> 600u): 600 Magical (~437) + break stun!
    let m_snap = s.checkpoint();
    s.hero(foe).at(arena_east(-350)).stop();
    s.wait_effect(foe, Ef::DREAM_COIL_BREAK_STUN);
    s.observe(foe).stunned.assert_true();
    s.observe(foe).has_effect(Ef::DREAM_COIL).assert_false();
    s.observe_damage_since(m_snap, foe)
        .by_ability(Ab::DREAM_COIL)
        .assert_in(Interval::data(
            "R3 + L20L break damage 600 Magical (~437)",
            425..=452,
        ));
    let _ = fx(0);
}

#[test]
fn puck_dream_coil_scepter_continues_attacking_during_break_stun_then_stops() {
    // Live Dota 7029: Scepter Dream Coil continues firing rapid-fire attacks at a snapped target
    // throughout `DREAM_COIL_BREAK_STUN` (2.5s), then stops once the break stun expires!
    let (mut s, [puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(18)
            .learn(Ab::DREAM_COIL, 3)
            .scepter()
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, arena_east(300))
        .until_effect(foe, Ef::DREAM_COIL);
    // 1. Scepter attacks land while coiled.
    let m_coiled = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m_coiled, foe)
        .assert_in(Interval::data(
            "Scepter rapid-fire hits while coiled",
            60..=550,
        ));

    // 2. Snap the coil (> 600u away), wait 0.9s for pre-snap projectile to settle, then measure
    //    1.5s inside the 2.5s break stun: Scepter continues attacking (~186..199 dmg)!
    s.hero(foe).at(arena_east(-350)).stop();
    s.wait_effect(foe, Ef::DREAM_COIL_BREAK_STUN);
    s.advance(900.ms());
    let m_stun = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_stun, foe)
        .assert_in(Interval::data(
            "Scepter Dream Coil keeps attacking during break stun (~186..199 dmg)",
            100..=320,
        ));

    // 3. Once break stun expires (+0.9s flight clearance), no further Scepter attacks fire (0 dmg).
    s.wait_effect_end(foe, Ef::DREAM_COIL_BREAK_STUN);
    s.advance(900.ms());
    let m_post = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_post, foe).assert_eq(0);
}

#[test]
fn puck_dream_coil_scepter_continues_attacking_after_puck_dies() {
    // Live Dota 7029: Scepter Dream Coil continues firing rapid-fire attacks at coiled enemies even
    // after Puck dies.
    let (mut s, [puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(18)
            .learn(Ab::DREAM_COIL, 3)
            .scepter()
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items(["item_dagon_5", "item_heart", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, arena_east(300))
        .until_effect(foe, Ef::DREAM_COIL);
    // Kill Puck immediately with Dagon 5 and wait 0.6s for any pre-death projectile to clear.
    s.hero(puck).set_vitals(Some(10), None);
    s.hero(foe).use_item_on("item_dagon_5", puck).until_cast();
    s.advance(100.ms());
    // Positive controls: Puck is dead and foe is still coiled!
    s.observe(puck).alive.assert_false();
    s.observe(foe).has_effect(Ef::DREAM_COIL).assert_true();
    s.advance(600.ms());
    let m_dead = s.checkpoint();
    s.advance(2.4.s());
    // The coil keeps attacking (~2..4 hits = 150..500 dmg).
    s.observe_damage_since(m_dead, foe)
        .assert_in(Interval::data(
            "Scepter Dream Coil keeps firing attacks after Puck dies (~150..=500 dmg)",
            120..=550,
        ));
}

#[test]
fn puck_dream_coil_scepter_rapid_fire_counts_as_dream_coil() {
    // Live Dota 7029 attributes Scepter Dream Coil's rapid-fire attacks to `puck_dream_coil`
    // rather than plain attacks.
    let (mut s, [puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(18)
            .learn(Ab::DREAM_COIL, 3)
            .scepter()
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART; 3])
            .passive(),
    ])
    .build();

    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, arena_east(300))
        .until_effect(foe, Ef::DREAM_COIL);
    // Skip past the initial coil damage so only Scepter rapid-fire strikes land in this window.
    s.advance(400.ms());
    let m_fire = s.checkpoint();
    s.advance(2.5.s());
    // Positive control: Scepter rapid-fire strikes actually land in both engines.
    s.observe_damage_since(m_fire, foe)
        .assert_in(Interval::data("Scepter rapid-fire hits land", 120..=600));
    s.observe_damage_since(m_fire, foe)
        .by_ability(Ab::DREAM_COIL)
        .assert_in(Interval::data(
            "rapid-fire hits attributed to puck_dream_coil",
            120..=600,
        ));
    s.observe_damage_since(m_fire, foe).by_attack().assert_eq(0);
}

#[test]
fn puck_dream_coil_scepter_does_not_attack_invisible_target() {
    // Live Dota 7029: Scepter Dream Coil rapid-fire stops attacking a coiled enemy that turns
    // invisible without True Sight, while still attacking a visible coiled enemy beside it.
    let (mut s, [puck, invis_foe, vis_foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(18)
            .learn(Ab::DREAM_COIL, 3)
            .scepter()
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items(["item_invis_sword", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(300, 140)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .all_vision(false)
    .build();

    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, arena_east(300))
        .until_effect(invis_foe, Ef::DREAM_COIL);
    s.observe(vis_foe).has_effect(Ef::DREAM_COIL).assert_true();
    s.hero(invis_foe).use_item("item_invis_sword").until_cast();
    // Wait for Shadow Blade fade (0.3s) and any pre-fade projectile flight to clear.
    s.advance(900.ms());
    s.observe(invis_foe).invisible.assert_true();

    let m_invis = s.checkpoint();
    s.advance(2.5.s());
    // Positive control: the visible coiled hero still takes Scepter rapid-fire attacks.
    s.observe_damage_since(m_invis, vis_foe)
        .assert_in(Interval::data(
            "visible coiled hero takes Scepter rapid-fire",
            120..=600,
        ));
    // Invisible coiled hero without True Sight takes 0 rapid-fire attacks.
    s.observe_damage_since(m_invis, invis_foe).assert_eq(0);
}

#[test]
fn puck_dream_coil_tethers_spirit_bear() {
    // Live Dota 7029: Dream Coil treats Lone Druid's Spirit Bear (creep-hero) as a hero target,
    // applying the coil tether and initial magical damage.
    let (mut s, [puck, ld]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(18)
            .learn(Ab::DREAM_COIL, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(350)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(300)).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, arena_east(300))
        .until_effect(ld, Ef::DREAM_COIL);
    s.advance(100.ms());
    // Positive control: Lone Druid himself is coiled and damaged.
    s.observe(ld).has_effect(Ef::DREAM_COIL).assert_true();
    s.observe_damage_since(m, ld)
        .by_ability(Ab::DREAM_COIL)
        .assert_in(Interval::data(
            "Dream Coil initial damage on hero",
            180..=260,
        ));
    // Spirit Bear must also be coiled and take initial Dream Coil damage.
    s.observe_unit(bear)
        .has_effect(Ef::DREAM_COIL)
        .assert_true();
    s.observe_damage_since(m, bear)
        .by_ability(Ab::DREAM_COIL)
        .assert_in(Interval::data(
            "Dream Coil initial damage on Spirit Bear",
            180..=260,
        ));
}

#[test]
fn puck_dream_coil_scepter_keeps_attacking_in_fog_and_after_puck_dies_without_all_vision() {
    let (mut s, [puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(18)
            .learn(Ab::DREAM_COIL, 3)
            .scepter()
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items(["item_dagon_5", "item_heart", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .all_vision(false)
    .build();

    // 1. Move Puck 3500u away into fog: non-invisible coiled foe still takes rapid-fire hits.
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, arena_east(300))
        .until_effect(foe, Ef::DREAM_COIL);
    s.hero(puck).at(arena_east(-3500)).hold();
    s.advance(600.ms());
    let m_fog = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m_fog, foe).assert_in(Interval::data(
        "Scepter Dream Coil keeps firing in fog when target is not invisible",
        120..=600,
    ));

    // 2. Kill Puck without all_vision: coil keeps firing after Puck dies.
    s.hero(puck)
        .at(dotaoss_testkit::ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(3.5.s());
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, arena_east(300))
        .until_effect(foe, Ef::DREAM_COIL);
    s.hero(puck).set_vitals(Some(10), None);
    s.hero(foe).use_item_on("item_dagon_5", puck).until_cast();
    s.advance(100.ms());
    s.observe(puck).alive.assert_false();
    s.advance(600.ms());
    let m_dead = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m_dead, foe)
        .assert_in(Interval::data(
            "Scepter Dream Coil keeps firing after Puck dies without all_vision",
            120..=600,
        ));
}

#[test]
#[ignore = "pv3 RED: no dispel takes off the stun of a broken Dream Coil"]
fn dream_coil_break_stun_is_taken_off_by_a_strong_dispel() {
    let (mut s, [puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK).level(18).learn(Ab::DREAM_COIL, 3),
        Seat::dire(HeroId::SVEN).east(300).level(20),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    s.hero(foe).at(arena_offset(300, 900));
    s.advance(300.ms());
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();

    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();
}
