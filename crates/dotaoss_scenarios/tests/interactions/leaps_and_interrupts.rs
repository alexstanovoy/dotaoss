//! Vertical leaps, jumps, perches, mid-leap interruptions, and airborne targeting/vision parity
//! against Dota 7.42a (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, EffectId, Fixed, ForcedPhase, HeroId, ItemId, StatusFlags, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{ab_key as ab, hero_key as hero};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    effect,
};

const EAST: Vec2 = arena_east(1500);
const WEST: Vec2 = arena_east(-1500);

fn within(radius: i32, why: &str) -> Interval<Fixed> {
    Interval::data(why, Fixed::ZERO..=Fixed::from_int(radius))
}

/// Steps tick by tick for `ticks` ticks, returning the peak projected `ForcedView.height`
/// (in whole world units) and whether any `ForcedView` was observed.
fn sample_peak_forced_height(s: &mut TestServer, target: SeatHandle, ticks: u32) -> (i32, bool) {
    let mut peak = 0i32;
    let mut saw_any = false;
    for _ in 0..ticks {
        s.advance(1.ms());
        if let Some(view) = s.view(target).forced {
            saw_any = true;
            peak = peak.max(view.height.to_int());
        }
    }
    (peak, saw_any)
}

/// Waits until `target` begins moving away from `start`, confirming mid-flight start.
fn wait_flight_start(s: &mut TestServer, target: SeatHandle, start: Vec2) {
    s.wait_until(2.s(), "leap flight to start", |s| {
        s.view(target).pos != start
    });
}

// ============================================================================
// PART 1: Mid-Leap Interruption & Displacement Discrepancies (pv3 RED)
// ============================================================================

#[test]
fn black_hole_cancels_enchant_totem_scepter_leap_and_suppresses_aftershock() {
    let (mut s, [es, enigma, dummy]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter()
            .learn(ab("earthshaker_enchant_totem"), 4)
            .learn(ab("earthshaker_aftershock"), 4),
        Seat::dire(HeroId::ENIGMA)
            .at(arena_offset(300, -340))
            .facing(arena_offset(300, 0))
            .level(20)
            .learn(ab("enigma_black_hole"), 3),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(700, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    s.hero(es)
        .cast_on(ab("earthshaker_enchant_totem"), arena_east(700))
        .until_departed();
    s.advance(150.ms());
    s.hero(enigma)
        .cast_on(ab("enigma_black_hole"), arena_offset(300, -60))
        .until_cast();
    s.advance(2.s());

    s.observe(es)
        .pos
        .assert_within(arena_offset(300, -60), within(160, "held in Black Hole"));
    s.observe_damage(dummy)
        .by_ability(ab("earthshaker_aftershock"))
        .assert_eq(0);
}

#[test]
fn black_hole_cancels_techies_blast_off_and_suppresses_damage() {
    let (mut s, [techies, enigma, dummy]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_techies"))
            .east(0)
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART)
            .learn(ab("techies_suicide"), 4),
        Seat::dire(HeroId::ENIGMA)
            .at(arena_offset(280, -340))
            .facing(arena_offset(280, 0))
            .level(20)
            .learn(ab("enigma_black_hole"), 3),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(650, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    s.hero(techies)
        .cast_on(ab("techies_suicide"), arena_east(650))
        .until_departed();
    s.advance(100.ms());
    s.hero(enigma)
        .cast_on(ab("enigma_black_hole"), arena_offset(280, -60))
        .until_cast();
    s.advance(2.s());

    s.observe(techies)
        .pos
        .assert_within(arena_offset(280, -60), within(160, "held in Black Hole"));
    s.observe_damage(dummy)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
    s.observe_damage(techies)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
}

#[test]
fn black_hole_cancels_pangolier_shield_crash_and_suppresses_impact() {
    let (mut s, [pango, enigma, dummy]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pangolier"))
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("pangolier_shield_crash"), 4),
        Seat::dire(HeroId::ENIGMA)
            .at(arena_offset(110, -340))
            .facing(arena_offset(110, 0))
            .level(20)
            .learn(ab("enigma_black_hole"), 3),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(225, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // Enigma Black Hole has a 0.30s cast point while Shield Crash has a 0.0s cast point and 0.40s hop.
    // Start Black Hole 150ms before Shield Crash so Black Hole activates at +0.15s into Pango's
    // 0.40s leap (with 250ms margin before landing — 100% deterministic across tick phases).
    s.hero(enigma)
        .cast_on(ab("enigma_black_hole"), arena_offset(110, -60));
    s.advance(150.ms());
    s.hero(pango).cast(ab("pangolier_shield_crash"));
    s.advance(1.5.s());

    s.observe_damage(dummy)
        .by_ability(ab("pangolier_shield_crash"))
        .assert_eq(0);
    s.observe(pango)
        .has_effect(effect("modifier_pangolier_shield_crash_buff"))
        .assert_false();
}

#[test]
fn black_hole_pulls_tossed_hero_away_from_toss_target() {
    let (mut s, [tiny, victim, dest_ally, enigma]) = TestServer::arena([
        Seat::dire(HeroId::TINY)
            .east(-80)
            .facing(EAST)
            .level(20)
            .learn(ab("tiny_toss"), 4),
        Seat::rad(HeroId::SVEN)
            .east(0)
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART),
        Seat::rad(hero("npc_dota_hero_centaur"))
            .east(650)
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
        Seat::dire(HeroId::ENIGMA)
            .at(arena_offset(280, -340))
            .facing(arena_offset(280, 0))
            .level(20)
            .learn(ab("enigma_black_hole"), 3),
    ])
    .passive()
    .build();

    let start = s.view(victim).pos;
    s.hero(tiny).cast_on(ab("tiny_toss"), dest_ally);
    wait_flight_start(&mut s, victim, start);
    s.advance(150.ms());
    s.hero(enigma)
        .cast_on(ab("enigma_black_hole"), arena_offset(280, -60))
        .until_cast();
    s.advance(2.s());

    s.observe(victim)
        .pos
        .assert_within(arena_offset(280, -60), within(160, "held in Black Hole"));
    s.observe_damage(dest_ally)
        .by_ability(ab("tiny_toss"))
        .assert_eq(0);
}

#[test]
fn chronosphere_freezes_enchant_totem_and_blast_off_midair_and_cancels_impact() {
    let (mut s, [es, techies, fv, dummy]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter()
            .learn(ab("earthshaker_enchant_totem"), 4)
            .learn(ab("earthshaker_aftershock"), 4),
        Seat::rad(hero("npc_dota_hero_techies"))
            .at(arena_offset(0, 60))
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART)
            .learn(ab("techies_suicide"), 4),
        Seat::dire(HeroId::FACELESS_VOID)
            .at(arena_offset(280, -320))
            .facing(arena_offset(280, 0))
            .level(20)
            .learn(ab("faceless_void_chronosphere"), 3),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(700, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // Cast Chronosphere AFTER both leaps are airborne so neither is pre-stunned on cast.
    let es0 = s.view(es).pos;
    s.hero(es)
        .cast_on(ab("earthshaker_enchant_totem"), arena_east(700));
    wait_flight_start(&mut s, es, es0);
    s.advance(120.ms());
    s.hero(fv)
        .cast_on(ab("faceless_void_chronosphere"), arena_east(300))
        .until_cast();
    s.advance(2.5.s());

    // Live 7029: Earthshaker freezes mid-air (~x=296, z=594), drops there, 0 Aftershock damage.
    assert!(
        s.view(es).pos.x.to_int() < arena_east(500).x.to_int(),
        "Earthshaker must freeze inside Chronosphere, got {:?}",
        s.view(es).pos
    );
    s.observe_damage(dummy)
        .by_ability(ab("earthshaker_aftershock"))
        .assert_eq(0);

    // Wait for the first 4.75s Chronosphere (at x=300, covering Techies at x=0) to end before
    // testing Techies Blast Off! entering a fresh Chronosphere dome at x=620 (outside x=0).
    s.wait_effect_end(techies, EffectId::CHRONOSPHERE_FREEZE);
    s.hero(fv).refresh_hero(true, true);
    s.hero(fv)
        .cast_on(ab("faceless_void_chronosphere"), arena_offset(620, 60))
        .until_cast();
    let t0 = s.view(techies).pos;
    s.hero(techies)
        .cast_on(ab("techies_suicide"), arena_offset(700, 60));
    wait_flight_start(&mut s, techies, t0);
    s.advance(2.s());

    assert!(
        s.view(techies).pos.x.to_int() < arena_east(500).x.to_int(),
        "Techies must freeze on entering Chronosphere, got {:?}",
        s.view(techies).pos
    );
    s.observe_damage(dummy)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
    s.observe_damage(techies)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
}

#[test]
fn chronosphere_interrupts_shield_crash_and_unperches_monkey_king() {
    let (mut s, [pango, mk, fv, dummy]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pangolier"))
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("pangolier_shield_crash"), 4),
        Seat::rad(HeroId::MONKEY_KING)
            .at(arena_offset(200, 120))
            .facing(EAST)
            .level(20)
            .learn(ab("monkey_king_tree_dance"), 4),
        Seat::dire(HeroId::FACELESS_VOID)
            .at(arena_offset(200, -260))
            .facing(arena_offset(200, 0))
            .level(20)
            .learn(ab("faceless_void_chronosphere"), 3),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(250, 180))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    let tree = arena_offset(220, 40);
    s.plant_tree(mk, tree);
    s.hero(mk)
        .cast_on(ab("monkey_king_tree_dance"), tree)
        .until_effect(mk, EffectId::TREE_DANCE_PERCH);

    s.hero(fv)
        .cast_on(ab("faceless_void_chronosphere"), arena_east(180))
        .until_cast();
    s.hero(pango).cast(ab("pangolier_shield_crash"));
    s.advance(1.5.s());

    s.observe(mk)
        .has_effect(EffectId::TREE_DANCE_PERCH)
        .assert_false();
    s.observe(mk)
        .has_effect(EffectId::TREE_DANCE_UNPERCHED_STUN)
        .assert_false();
    s.observe_damage(dummy)
        .by_ability(ab("pangolier_shield_crash"))
        .assert_eq(0);
    s.observe(pango)
        .has_effect(effect("modifier_pangolier_shield_crash_buff"))
        .assert_false();
}

#[test]
fn force_staff_cancels_enchant_totem_scepter_aftershock() {
    let (mut s, [es, lion, dest_dummy, far_dummy]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter()
            .learn(ab("earthshaker_enchant_totem"), 4)
            .learn(ab("earthshaker_aftershock"), 4),
        Seat::dire(HeroId::LION)
            .at(arena_offset(200, -240))
            .facing(arena_offset(200, 0))
            .level(20)
            .item(ItemId::FORCE_STAFF),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(500, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(850, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    let start = s.view(es).pos;
    s.hero(es)
        .cast_on(ab("earthshaker_enchant_totem"), arena_east(500));
    wait_flight_start(&mut s, es, start);
    s.advance(120.ms());
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, es)
        .until_cast();
    s.advance(1.5.s());

    // Live 7029: Force Staff overrides ES's horizontal leap (carrying him ~600u past interrupt
    // to ~x=727) AND cancels Aftershock (0 damage to both original destination and pushed landing).
    s.observe_damage(dest_dummy)
        .by_ability(ab("earthshaker_aftershock"))
        .assert_eq(0);
    s.observe_damage(far_dummy)
        .by_ability(ab("earthshaker_aftershock"))
        .assert_eq(0);
}

#[test]
fn force_staff_cancels_techies_blast_off_enemy_and_self_damage() {
    let (mut s, [techies, lion, dummy]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_techies"))
            .east(0)
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART)
            .learn(ab("techies_suicide"), 4),
        Seat::dire(HeroId::LION)
            .at(arena_offset(200, -240))
            .facing(arena_offset(200, 0))
            .level(20)
            .item(ItemId::FORCE_STAFF),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(650, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    s.hero(techies)
        .cast_on(ab("techies_suicide"), arena_east(650))
        .until_departed();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, techies)
        .until_cast();
    s.advance(1.5.s());

    s.observe_damage(dummy)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
    s.observe_damage(techies)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
}

#[test]
fn force_staff_cancels_pangolier_shield_crash_impact() {
    let (mut s, [pango, lion, dummy]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pangolier"))
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("pangolier_shield_crash"), 4),
        Seat::dire(HeroId::LION)
            .at(arena_offset(100, -240))
            .facing(arena_offset(100, 0))
            .level(20)
            .item(ItemId::FORCE_STAFF),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(225, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    let start = s.view(pango).pos;
    s.hero(pango).cast(ab("pangolier_shield_crash"));
    wait_flight_start(&mut s, pango, start);
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, pango)
        .until_cast();
    s.advance(1.s());

    assert!(
        s.view(pango).pos.x.to_int() > arena_east(500).x.to_int(),
        "Force Staff should carry Pangolier past x=500, got {:?}",
        s.view(pango).pos
    );
    s.observe_damage(dummy)
        .by_ability(ab("pangolier_shield_crash"))
        .assert_eq(0);
    s.observe(pango)
        .has_effect(effect("modifier_pangolier_shield_crash_buff"))
        .assert_false();
}

#[test]
fn force_staff_interrupts_firesnap_cookie_and_triggers_impact_at_interrupt_spot() {
    let (mut s, [snapfire, lion, mid_dummy, far_dummy]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("snapfire_firesnap_cookie"), 4),
        Seat::dire(HeroId::LION)
            .at(arena_offset(100, -240))
            .facing(arena_offset(100, 0))
            .level(20)
            .item(ItemId::FORCE_STAFF),
        // Within 300u of interrupt spot (x~60), outside 300u of normal landing (x~425).
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(60, 220))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
        // Within 300u of normal landing (x~425), outside 300u of interrupt spot (x~60).
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(550, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    let start = s.view(snapfire).pos;
    s.hero(snapfire)
        .cast_on(ab("snapfire_firesnap_cookie"), snapfire);
    wait_flight_start(&mut s, snapfire, start);
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, snapfire)
        .until_cast();
    s.advance(1.s());

    assert!(
        s.view(snapfire).pos.x.to_int() > arena_east(550).x.to_int(),
        "Force Staff should carry Snapfire past x=550, got {:?}",
        s.view(snapfire).pos
    );
    s.observe_damage(mid_dummy)
        .by_ability(ab("snapfire_firesnap_cookie"))
        .assert_in(Interval::data("Cookie impact at interrupt spot", 150..=400));
    s.observe_damage(far_dummy)
        .by_ability(ab("snapfire_firesnap_cookie"))
        .assert_eq(0);
}

#[test]
fn duel_cancels_monkey_king_tree_dance_leap_midair() {
    let (mut s, [mk, lc]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("monkey_king_tree_dance"), 4),
        Seat::dire(hero("npc_dota_hero_legion_commander"))
            .at(arena_offset(180, -100))
            .facing(arena_offset(180, 0))
            .level(20)
            .learn(ab("legion_commander_duel"), 3),
    ])
    .passive()
    .build();

    let tree = arena_east(650);
    s.plant_tree(mk, tree);
    let start = s.view(mk).pos;
    s.hero(mk).cast_on(ab("monkey_king_tree_dance"), tree);
    wait_flight_start(&mut s, mk, start);
    s.advance(60.ms());
    s.hero(lc)
        .cast_on(ab("legion_commander_duel"), mk)
        .until_cast();
    s.advance(1.s());

    assert!(
        s.view(mk).pos.x.to_int() < arena_east(420).x.to_int(),
        "Duel must stop Tree Dance leap mid-air short of tree, got {:?}",
        s.view(mk).pos
    );
    s.observe(mk)
        .has_effect(EffectId::TREE_DANCE_PERCH)
        .assert_false();
}

#[test]
fn euls_cyclone_cancels_tiny_toss_landing_damage() {
    let (mut s, [tiny, victim, dest_ally, lion]) = TestServer::arena([
        Seat::dire(HeroId::TINY)
            .east(-80)
            .facing(EAST)
            .level(20)
            .learn(ab("tiny_toss"), 4),
        Seat::rad(HeroId::SVEN)
            .east(0)
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART),
        Seat::rad(hero("npc_dota_hero_centaur"))
            .east(650)
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
        Seat::dire(HeroId::LION)
            .at(arena_offset(200, -240))
            .facing(arena_offset(200, 0))
            .level(20)
            .item("item_cyclone"),
    ])
    .passive()
    .build();

    let start = s.view(victim).pos;
    s.hero(tiny).cast_on(ab("tiny_toss"), dest_ally);
    wait_flight_start(&mut s, victim, start);
    s.advance(120.ms());
    s.hero(lion)
        .use_item_on("item_cyclone", victim)
        .until_cast();
    s.advance(3.s());

    assert!(
        s.view(victim).pos.x.to_int() < arena_east(400).x.to_int(),
        "Eul's must stop Toss flight mid-air, got {:?}",
        s.view(victim).pos
    );
    s.observe_damage(dest_ally)
        .by_ability(ab("tiny_toss"))
        .assert_eq(0);
    s.observe_damage(victim)
        .by_ability(ab("tiny_toss"))
        .assert_eq(0);
}

#[test]
fn euls_cyclone_cancels_techies_blast_off_and_self_damage() {
    let (mut s, [techies, lion, dummy]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_techies"))
            .east(0)
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART)
            .learn(ab("techies_suicide"), 4),
        Seat::dire(HeroId::LION)
            .at(arena_offset(200, -240))
            .facing(arena_offset(200, 0))
            .level(20)
            .item("item_cyclone"),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(650, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    s.hero(techies)
        .cast_on(ab("techies_suicide"), arena_east(650))
        .until_departed();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_cyclone", techies)
        .until_cast();
    s.advance(3.s());

    assert!(
        s.view(techies).pos.x.to_int() < arena_east(400).x.to_int(),
        "Eul's must stop Blast Off mid-air, got {:?}",
        s.view(techies).pos
    );
    s.observe_damage(dummy)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
    s.observe_damage(techies)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
}

#[test]
fn hard_stun_hex_and_root_cancel_enchant_totem_scepter_leap_and_aftershock() {
    for mode in ["stun", "hex", "root"] {
        let (mut s, [es, lion, dummy]) = TestServer::arena([
            Seat::rad(HeroId::EARTHSHAKER)
                .east(0)
                .facing(EAST)
                .level(20)
                .scepter()
                .learn(ab("earthshaker_enchant_totem"), 4)
                .learn(ab("earthshaker_aftershock"), 4),
            Seat::dire(HeroId::LION)
                .at(arena_offset(220, -180))
                .facing(arena_offset(220, 0))
                .level(20)
                .learn(ab("lion_voodoo"), 4)
                .items(["item_abyssal_blade", "item_rod_of_atos"]),
            Seat::dire(hero("npc_dota_hero_centaur"))
                .at(arena_offset(700, 120))
                .level(25)
                .items([ItemId::HEART, ItemId::HEART]),
        ])
        .passive()
        .build();

        let start = s.view(es).pos;
        s.hero(es)
            .cast_on(ab("earthshaker_enchant_totem"), arena_east(700));
        wait_flight_start(&mut s, es, start);
        s.advance(100.ms());
        match mode {
            "stun" => {
                s.hero(lion)
                    .use_item_on("item_abyssal_blade", es)
                    .until_cast();
            }
            "hex" => {
                s.hero(lion).cast_on(ab("lion_voodoo"), es).until_cast();
            }
            "root" => {
                s.hero(lion)
                    .use_item_on("item_rod_of_atos", es)
                    .until_cast();
            }
            _ => unreachable!(),
        }
        s.advance(1.5.s());

        assert!(
            s.view(es).pos.x.to_int() < arena_east(500).x.to_int(),
            "{mode} must stop Earthshaker's leap mid-air, got {:?}",
            s.view(es).pos
        );
        s.observe_damage(dummy)
            .by_ability(ab("earthshaker_aftershock"))
            .assert_eq(0);
    }
}

#[test]
fn hard_stun_and_hex_do_not_cancel_slark_pounce() {
    for mode in ["stun", "hex"] {
        let (mut s, [slark, lion, target]) = TestServer::arena([
            Seat::rad(HeroId::SLARK)
                .east(0)
                .facing(EAST)
                .level(20)
                .learn(ab("slark_pounce"), 4),
            Seat::dire(HeroId::LION)
                .at(arena_offset(200, -240))
                .facing(arena_offset(200, 0))
                .level(20)
                .learn(ab("lion_voodoo"), 4)
                .item("item_abyssal_blade"),
            Seat::dire(hero("npc_dota_hero_centaur"))
                .east(550)
                .level(25)
                .items([ItemId::HEART, ItemId::HEART]),
        ])
        .passive()
        .build();

        let start = s.view(slark).pos;
        s.hero(slark).cast(ab("slark_pounce"));
        wait_flight_start(&mut s, slark, start);
        s.advance(60.ms());
        match mode {
            "stun" => {
                s.hero(lion)
                    .use_item_on("item_abyssal_blade", slark)
                    .until_cast();
            }
            "hex" => {
                s.hero(lion).cast_on(ab("lion_voodoo"), slark).until_cast();
            }
            _ => unreachable!(),
        }
        s.advance(1.s());

        assert!(
            s.view(slark).pos.x.to_int() > arena_east(460).x.to_int(),
            "{mode} must not cancel Slark Pounce mid-air, got {:?}",
            s.view(slark).pos
        );
        s.observe(target)
            .has_effect(effect("modifier_slark_pounce_leash"))
            .assert_true();
    }
}

#[test]
fn chronosphere_telekinesis_reverse_polarity_and_flaming_lasso_interrupt_slark_pounce() {
    // 1. Chronosphere freezes Slark mid-Pounce instead of letting him fly through.
    {
        let (mut s, [slark, fv]) = TestServer::arena([
            Seat::rad(HeroId::SLARK)
                .east(0)
                .facing(EAST)
                .level(20)
                .learn(ab("slark_pounce"), 4),
            Seat::dire(HeroId::FACELESS_VOID)
                .at(arena_offset(450, -300))
                .facing(arena_east(450))
                .level(20)
                .learn(ab("faceless_void_chronosphere"), 3),
        ])
        .passive()
        .build();

        // Start Chronosphere (0.35s cast point) and Pounce together so Chronosphere lands mid-leap.
        let start = s.view(slark).pos;
        s.hero(fv)
            .cast_on(ab("faceless_void_chronosphere"), arena_east(450));
        s.hero(slark).cast(ab("slark_pounce"));
        wait_flight_start(&mut s, slark, start);
        s.advance(1.s());

        assert!(
            s.view(slark).pos.x.to_int() > arena_east(100).x.to_int()
                && s.view(slark).pos.x.to_int() < arena_east(500).x.to_int(),
            "Chronosphere must freeze Slark mid-Pounce, got {:?}",
            s.view(slark).pos
        );
        s.observe(slark)
            .has_effect(EffectId::CHRONOSPHERE_FREEZE)
            .assert_true();
    }

    // 2. Telekinesis stops Slark mid-Pounce at the lift point instead of letting him fly to 700.
    {
        let (mut s, [slark, rubick]) = TestServer::arena([
            Seat::rad(HeroId::SLARK)
                .east(0)
                .facing(EAST)
                .level(20)
                .learn(ab("slark_pounce"), 4),
            Seat::dire(HeroId::RUBICK)
                .at(arena_offset(200, -240))
                .facing(arena_offset(200, 0))
                .level(20)
                .learn(ab("rubick_telekinesis"), 4),
        ])
        .passive()
        .build();

        let start = s.view(slark).pos;
        s.hero(slark).cast(ab("slark_pounce"));
        wait_flight_start(&mut s, slark, start);
        s.advance(60.ms());
        s.hero(rubick)
            .cast_on(ab("rubick_telekinesis"), slark)
            .until_cast();
        s.advance(500.ms());

        assert!(
            s.view(slark).pos.x.to_int() < arena_east(400).x.to_int(),
            "Telekinesis must interrupt Slark mid-Pounce, got {:?}",
            s.view(slark).pos
        );
        s.observe(slark)
            .has_effect(EffectId::TELEKINESIS)
            .assert_true();
    }

    // 3. Reverse Polarity pulls and holds Slark beside Magnus instead of letting him fly to 700.
    {
        let (mut s, [slark, magnus]) = TestServer::arena([
            Seat::rad(HeroId::SLARK)
                .east(0)
                .facing(EAST)
                .level(20)
                .learn(ab("slark_pounce"), 4),
            Seat::dire(HeroId::MAGNATAUR)
                .at(arena_offset(300, -180))
                .facing(arena_offset(300, 0))
                .level(20)
                .learn(ab("magnataur_reverse_polarity"), 3),
        ])
        .passive()
        .build();

        s.hero(magnus).cast(ab("magnataur_reverse_polarity"));
        s.hero(slark).cast(ab("slark_pounce"));
        s.advance(1.s());

        s.observe(slark)
            .has_effect(EffectId::MAGNATAUR_RP_STUN)
            .assert_true();
        s.observe(slark).pos.assert_within(
            arena_offset(300, -100),
            within(160, "held by Reverse Polarity"),
        );
    }

    // 4. Flaming Lasso stops Slark's Pounce immediately and drags him back toward Batrider.
    {
        let (mut s, [slark, bat]) = TestServer::arena([
            Seat::rad(HeroId::SLARK)
                .east(0)
                .facing(EAST)
                .level(20)
                .learn(ab("slark_pounce"), 4),
            Seat::dire(HeroId::BATRIDER)
                .at(arena_offset(240, -90))
                .facing(arena_offset(240, 0))
                .level(20)
                .learn(ab("batrider_flaming_lasso"), 3),
        ])
        .passive()
        .build();

        let start = s.view(slark).pos;
        s.hero(slark).cast(ab("slark_pounce"));
        wait_flight_start(&mut s, slark, start);
        s.hero(bat)
            .cast_on(ab("batrider_flaming_lasso"), slark)
            .until_effect(slark, EffectId::FLAMING_LASSO);
        let at_lasso = s.view(slark).pos;
        s.advance(300.ms());

        assert!(
            s.view(slark).pos.x.to_int() <= at_lasso.x.to_int() + 40,
            "Flaming Lasso must stop Slark's Pounce immediately (at lasso {at_lasso:?}, later {:?})",
            s.view(slark).pos
        );
        assert!(
            s.view(slark).pos.x.to_int() < arena_east(460).x.to_int(),
            "Flaming Lasso must prevent Slark from flying on to Pounce destination, got {:?}",
            s.view(slark).pos
        );
    }
}

// (Root and Leash on Monkey King Tree Dance leap already match live 7029; verified in Part 3.)

#[test]
fn root_halts_pangolier_shield_crash_horizontal_motion_while_preserving_impact() {
    let (mut s, [pango, cm, dummy]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pangolier"))
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("pangolier_shield_crash"), 4),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(100, -200))
            .facing(arena_offset(100, 0))
            .level(20)
            .learn(ab("crystal_maiden_frostbite"), 4),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(100, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // Frostbite has a 0.30s cast point plus turn time while Shield Crash lasts 0.40s (12 ticks),
    // so Crystal Maiden starts casting before takeoff for Frostbite to land mid-air.
    s.hero(cm).cast_on(ab("crystal_maiden_frostbite"), pango);
    s.advance(200.ms());
    s.hero(pango)
        .cast(ab("pangolier_shield_crash"))
        .until_cast();
    s.advance(1.s());

    // Mid-air root freezes horizontal movement well short of the full 225u hop
    // (live Dota 7.42a: 75u at tick 4; dotaoss: 56.25u at tick 3), while landing
    // damage & Shield Crash barrier still apply.
    s.observe(pango).pos.assert_within(
        arena_east(0),
        within(
            120,
            "mid-air Frostbite halts Shield Crash horizontal travel short of 225u",
        ),
    );
    s.observe_damage(dummy)
        .by_ability(ab("pangolier_shield_crash"))
        .assert_in(Interval::data("Shield Crash impact still fires", 100..=400));
    s.observe(pango)
        .has_effect(effect("modifier_pangolier_shield_crash_buff"))
        .assert_true();
}

#[test]
fn vacuum_cancels_mirana_leap_and_enchant_totem_scepter() {
    let (mut s, [es, mirana, seer, dummy]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter()
            .learn(ab("earthshaker_enchant_totem"), 4)
            .learn(ab("earthshaker_aftershock"), 4),
        Seat::rad(HeroId::MIRANA)
            .at(arena_offset(0, 60))
            .facing(EAST)
            .level(20)
            .learn(ab("mirana_leap"), 4),
        Seat::dire(HeroId::DARK_SEER)
            .at(arena_offset(200, -340))
            .facing(arena_offset(200, 0))
            .level(20)
            .learn(ab("dark_seer_vacuum"), 4),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(700, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    s.hero(es)
        .cast_on(ab("earthshaker_enchant_totem"), arena_east(700))
        .until_departed();
    s.hero(mirana).cast(ab("mirana_leap"));
    s.advance(100.ms());
    let vac_center = arena_offset(200, -140);
    s.hero(seer)
        .cast_on(ab("dark_seer_vacuum"), vac_center)
        .until_cast();
    s.advance(1.5.s());

    s.observe(es)
        .pos
        .assert_within(vac_center, within(120, "Earthshaker pulled to Vacuum"));
    s.observe(mirana)
        .pos
        .assert_within(vac_center, within(120, "Mirana pulled to Vacuum"));
    s.observe_damage(dummy)
        .by_ability(ab("earthshaker_aftershock"))
        .assert_eq(0);
}

#[test]
fn nether_swap_and_glimpse_cancel_techies_blast_off_and_mirana_leap() {
    let (mut s, [techies, mirana, venge, disruptor, dummy]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_techies"))
            .east(0)
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART)
            .learn(ab("techies_suicide"), 4),
        Seat::rad(HeroId::MIRANA)
            .at(arena_offset(0, 60))
            .facing(EAST)
            .level(20)
            .learn(ab("mirana_leap"), 4),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .at(arena_offset(250, -450))
            .facing(arena_offset(250, 0))
            .level(20)
            .learn(ab("vengefulspirit_nether_swap"), 3),
        Seat::dire(HeroId::DISRUPTOR)
            .at(arena_offset(-200, -350))
            .facing(EAST)
            .level(20)
            .learn(ab("disruptor_glimpse"), 4),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(650, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // Establish Mirana's Glimpse history at x=-400, then move her to x=0.
    s.hero(mirana).at(arena_offset(-400, 60));
    s.advance(4.5.s());
    s.hero(mirana).at(arena_offset(0, 60)).face_toward(EAST);

    s.hero(techies)
        .cast_on(ab("techies_suicide"), arena_east(650))
        .until_departed();
    s.advance(100.ms());
    s.hero(venge)
        .cast_on(ab("vengefulspirit_nether_swap"), techies)
        .until_cast();

    // Glimpse Mirana while leaping forward (400u travel takes ~0.67s, so leap at +400ms mid-glimpse).
    s.hero(disruptor)
        .cast_on(ab("disruptor_glimpse"), mirana)
        .until_cast();
    s.advance(400.ms());
    s.hero(mirana).cast(ab("mirana_leap"));
    s.advance(1.5.s());

    s.observe(techies).pos.assert_within(
        arena_offset(250, -450),
        within(100, "Techies stays at Swap target"),
    );
    s.observe_damage(dummy)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
    s.observe_damage(techies)
        .by_ability(ab("techies_suicide"))
        .assert_eq(0);
    s.observe(mirana).pos.assert_within(
        arena_offset(-400, 60),
        within(120, "Mirana stays at Glimpse origin"),
    );
}

#[test]
fn monkey_king_perched_on_tree_is_hidden_from_ground_level_enemies() {
    let (mut s, [mk, foe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("monkey_king_tree_dance"), 4),
        Seat::dire(HeroId::AXE).east(360).facing(WEST).level(20),
    ])
    .with_fog()
    .passive()
    .build();

    let tree = arena_east(220);
    s.plant_tree(mk, tree);
    s.hero(mk)
        .cast_on(ab("monkey_king_tree_dance"), tree)
        .until_effect(mk, EffectId::TREE_DANCE_PERCH);
    s.advance(300.ms());

    // Live 7029: Axe stands 140u away on flat ground with no flying vision -> cannot see perched MK.
    s.observe_visible(foe, mk).assert_false();
}

#[test]
fn taunt_unperches_monkey_king_without_tree_cut_stun() {
    let (mut s, [mk, lc]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("monkey_king_tree_dance"), 4),
        Seat::dire(hero("npc_dota_hero_legion_commander"))
            .east(300)
            .facing(WEST)
            .level(20)
            .learn(ab("legion_commander_duel"), 3),
    ])
    .passive()
    .build();

    let tree = arena_east(240);
    s.plant_tree(mk, tree);
    s.hero(mk)
        .cast_on(ab("monkey_king_tree_dance"), tree)
        .until_effect(mk, EffectId::TREE_DANCE_PERCH);

    s.hero(lc)
        .cast_on(ab("legion_commander_duel"), mk)
        .until_cast();
    s.advance(300.ms());

    s.observe(mk)
        .has_effect(EffectId::TREE_DANCE_PERCH)
        .assert_false();
    s.observe(mk)
        .has_effect(EffectId::TREE_DANCE_UNPERCHED_STUN)
        .assert_false();
}

#[test]
fn dueled_monkey_king_unperches_clear_of_adjacent_hero() {
    // Regression (`LA-020` / P2-3): when Legion Commander Duels a perched Monkey King while Sven
    // stands beside the tree, Duel phasing must not leave Monkey King stuck overlapping Sven once
    // Duel ends.
    let tree = arena_east(240);
    let (mut s, [mk, lc, sven]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .east(0)
            .facing(EAST)
            .level(20)
            .items([ItemId::HEART; 2])
            .learn(ab("monkey_king_tree_dance"), 4),
        Seat::dire(hero("npc_dota_hero_legion_commander"))
            .east(360)
            .facing(WEST)
            .level(20)
            .items([ItemId::HEART; 2])
            .learn(ab("legion_commander_duel"), 1),
        Seat::dire(HeroId::SVEN)
            .east(295)
            .level(20)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();

    s.plant_tree(mk, tree);
    s.hero(mk)
        .cast_on(ab("monkey_king_tree_dance"), tree)
        .until_effect(mk, EffectId::TREE_DANCE_PERCH);
    s.hero(lc)
        .cast_on(ab("legion_commander_duel"), mk)
        .until_cast();
    s.advance(300.ms());
    s.observe(mk)
        .has_effect(EffectId::TREE_DANCE_PERCH)
        .assert_false();
    // Wait for Rank 1 Duel (4.25s) to finish plus settle buffer.
    s.advance(5.5.s());
    s.observe(mk).has_effect(EffectId::DUEL).assert_false();

    let mk_pos = s.view(mk).pos;
    let sven_pos = s.view(sven).pos;
    let dist = dotaoss_core::isqrt64(mk_pos.distance_squared(sven_pos))
        / i64::from(dotaoss_proto::Fixed::ONE.raw);
    assert!(
        dist >= 48,
        "dueled Monkey King must not remain stuck inside adjacent Sven after Duel ends (dist={dist}, mk={mk_pos:?}, sven={sven_pos:?})"
    );
}

// ============================================================================
// PART 2: Projected ForcedView.height Parity Discrepancies (pv3 RED)
// ============================================================================

#[test]
fn earthshaker_scepter_totem_peak_height_is_about_608_not_950() {
    let (mut s, [es, _]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter()
            .learn(ab("earthshaker_enchant_totem"), 4),
        Seat::dire(HeroId::AXE).east(1200).level(20),
    ])
    .passive()
    .build();

    let start = s.view(es).pos;
    s.hero(es)
        .cast_on(ab("earthshaker_enchant_totem"), arena_east(900));
    wait_flight_start(&mut s, es, start);
    let mut peak = 0i32;
    let mut airborne_ticks = u32::from(s.view(es).forced.is_some());
    if let Some(view) = s.view(es).forced {
        peak = peak.max(view.height.to_int());
    }
    for _ in 0..45 {
        s.advance(1.ms());
        if let Some(view) = s.view(es).forced {
            airborne_ticks += 1;
            peak = peak.max(view.height.to_int());
        }
    }
    assert!(
        airborne_ticks > 0,
        "expected ForcedView during Enchant Totem leap"
    );
    assert!(
        (580..=640).contains(&peak),
        "live 7029 peak Z is 607.5u, got {peak}"
    );
    assert!(
        (31..=35).contains(&airborne_ticks),
        "expected ~33-tick Scepter Enchant Totem flight (1.10s), got {airborne_ticks} ticks"
    );
}

#[test]
fn cyclone_peak_height_is_about_470_not_250() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .east(0)
            .facing(EAST)
            .level(20)
            .item("item_cyclone"),
        Seat::dire(HeroId::AXE).east(1200).level(20),
    ])
    .passive()
    .build();

    s.hero(lina).use_item_on("item_cyclone", lina).until_cast();
    let (peak, saw) = sample_peak_forced_height(&mut s, lina, 80);
    assert!(saw, "expected ForcedView during Eul's Cyclone");
    assert!(
        (440..=500).contains(&peak),
        "live 7029 Cyclone peak Z is 469.9u, got {peak}"
    );
}

#[test]
fn slark_pounce_peak_height_is_about_164_not_125() {
    let (mut s, [slark, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("slark_pounce"), 4),
        Seat::dire(HeroId::AXE).east(1200).level(20),
    ])
    .passive()
    .build();

    s.hero(slark).cast(ab("slark_pounce"));
    let (peak, saw) = sample_peak_forced_height(&mut s, slark, 35);
    assert!(saw, "expected ForcedView during Slark Pounce");
    assert!(
        (150..=180).contains(&peak),
        "live 7029 Slark Pounce peak Z is 164.0u, got {peak}"
    );
}

#[test]
fn mirana_leap_techies_blast_off_and_shield_crash_report_airborne_heights() {
    let (mut s, [mirana, techies, pango, _]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("mirana_leap"), 4),
        Seat::rad(hero("npc_dota_hero_techies"))
            .at(arena_offset(0, 200))
            .facing(EAST)
            .level(20)
            .learn(ab("techies_suicide"), 4),
        Seat::rad(hero("npc_dota_hero_pangolier"))
            .at(arena_offset(0, -200))
            .facing(EAST)
            .level(20)
            .learn(ab("pangolier_shield_crash"), 4),
        Seat::dire(HeroId::AXE).east(1500).level(20),
    ])
    .passive()
    .build();

    s.hero(mirana).cast(ab("mirana_leap"));
    let (mirana_peak, _) = sample_peak_forced_height(&mut s, mirana, 25);
    assert!(
        (165..=205).contains(&mirana_peak),
        "live 7029 Mirana Leap peak Z is 186.7u, got {mirana_peak}"
    );

    let t0 = s.view(techies).pos;
    s.hero(techies)
        .cast_on(ab("techies_suicide"), arena_offset(650, 200));
    wait_flight_start(&mut s, techies, t0);
    let (techies_peak, _) = sample_peak_forced_height(&mut s, techies, 30);
    assert!(
        (255..=305).contains(&techies_peak),
        "live 7029 Techies Blast Off peak Z is 281.1u, got {techies_peak}"
    );

    s.hero(pango).cast(ab("pangolier_shield_crash"));
    let (pango_peak, _) = sample_peak_forced_height(&mut s, pango, 20);
    assert!(
        (225..=275).contains(&pango_peak),
        "live 7029 Pangolier Shield Crash peak Z is 250.0u, got {pango_peak}"
    );
}

#[test]
fn vertical_knockups_torrent_impale_walrus_punch_and_horn_toss_report_airborne_heights() {
    let (mut s, [kunkka, lion, tusk, magnus, victim]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("kunkka_torrent"), 4),
        Seat::rad(HeroId::LION)
            .at(arena_offset(0, 120))
            .facing(EAST)
            .level(20)
            .learn(ab("lion_impale"), 4),
        Seat::rad(hero("npc_dota_hero_tusk"))
            .at(arena_offset(200, 0))
            .facing(EAST)
            .level(20)
            .learn(ab("tusk_walrus_punch"), 3),
        Seat::rad(hero("npc_dota_hero_magnataur"))
            .at(arena_offset(200, -120))
            .facing(EAST)
            .level(20)
            .scepter(),
        Seat::dire(HeroId::AXE)
            .east(300)
            .facing(WEST)
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // 1. Lion Earth Spike (live 7029: 349.8u).
    s.hero(lion).cast_on(ab("lion_impale"), victim).until_cast();
    let (impale_peak, _) = sample_peak_forced_height(&mut s, victim, 30);
    assert!(
        (320..=380).contains(&impale_peak),
        "live 7029 Lion Earth Spike peak Z is 349.8u, got {impale_peak}"
    );

    // 2. Kunkka Torrent (live 7029: 350.0u).
    s.dispel(victim, true, false);
    s.hero(kunkka)
        .cast_on(ab("kunkka_torrent"), arena_east(300))
        .until_cast();
    s.advance(1.5.s());
    let (torrent_peak, _) = sample_peak_forced_height(&mut s, victim, 45);
    assert!(
        (320..=380).contains(&torrent_peak),
        "live 7029 Kunkka Torrent peak Z is 350.0u, got {torrent_peak}"
    );

    // 3. Tusk Walrus Punch (live 7029: 650.0u).
    s.dispel(victim, true, false);
    s.hero(tusk)
        .cast_on(ab("tusk_walrus_punch"), victim)
        .until_cast();
    let (punch_peak, _) = sample_peak_forced_height(&mut s, victim, 35);
    assert!(
        (610..=690).contains(&punch_peak),
        "live 7029 Walrus Punch peak Z is 650.0u, got {punch_peak}"
    );

    // 4. Magnus Horn Toss (live 7029: 300.0u).
    s.dispel(victim, true, false);
    s.hero(victim).at(arena_offset(280, -120));
    s.hero(magnus).cast(ab("magnataur_horn_toss")).until_cast();
    let (horn_peak, _) = sample_peak_forced_height(&mut s, victim, 25);
    assert!(
        (270..=330).contains(&horn_peak),
        "live 7029 Magnus Horn Toss peak Z is 300.0u, got {horn_peak}"
    );
}

#[test]
fn walrus_kick_and_enchantress_sproink_report_nonzero_airborne_heights() {
    let (mut s, [tusk, ench, victim]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_tusk"))
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter(),
        Seat::rad(HeroId::ENCHANTRESS)
            .at(arena_offset(0, 300))
            .facing(EAST)
            .level(20)
            .shard(),
        Seat::dire(HeroId::AXE)
            .east(120)
            .facing(WEST)
            .level(25)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(ench).cast(ab("enchantress_bunny_hop")).until_cast();
    let (sproink_peak, _) = sample_peak_forced_height(&mut s, ench, 20);
    assert!(
        (135..=165).contains(&sproink_peak),
        "live 7029 Enchantress Sproink peak Z is 150.0u, got {sproink_peak}"
    );

    s.hero(tusk)
        .cast_on(ab("tusk_walrus_kick"), victim)
        .until_cast();
    let (kick_peak, _) = sample_peak_forced_height(&mut s, victim, 35);
    assert!(
        (440..=505).contains(&kick_peak),
        "live 7029 Tusk Walrus Kick peak Z is 473.5u, got {kick_peak}"
    );
}

#[test]
fn marci_dispose_rebound_and_cm_crystal_clone_heights_match_live_7029() {
    let (mut s, [marci, ally, cm, victim]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("marci_grapple"), 4)
            .learn(ab("marci_companion_run"), 4),
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(250, 200))
            .facing(EAST)
            .level(20),
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(0, -250))
            .facing(EAST)
            .level(20)
            .shard(),
        Seat::dire(HeroId::AXE)
            .east(120)
            .facing(WEST)
            .level(25)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Marci Dispose (live 7029: 149.3u, not 250u).
    s.hero(marci)
        .cast_on(ab("marci_grapple"), victim)
        .until_cast();
    let (dispose_peak, _) = sample_peak_forced_height(&mut s, victim, 22);
    assert!(
        (135..=165).contains(&dispose_peak),
        "live 7029 Marci Dispose peak Z is 149.3u, got {dispose_peak}"
    );

    // 2. Crystal Maiden Crystal Clone (live 7029: flat HMC slide, peak Z = 0, not 50u).
    s.hero(cm)
        .cast_on(ab("crystal_maiden_crystal_clone"), arena_offset(275, -250))
        .until_cast();
    let (clone_peak, _) = sample_peak_forced_height(&mut s, cm, 18);
    assert_eq!(
        clone_peak, 0,
        "live 7029 Crystal Clone is purely horizontal (peak Z = 0), got {clone_peak}"
    );

    // 3. Marci Rebound (live 7029: 199.8u, not 250u).
    s.hero(marci)
        .cast_vector(ab("marci_companion_run"), ally, arena_offset(650, 200))
        .until_cast();
    let (rebound_peak, _) = sample_peak_forced_height(&mut s, marci, 35);
    assert!(
        (180..=220).contains(&rebound_peak),
        "live 7029 Marci Rebound peak Z is 199.8u, got {rebound_peak}"
    );
}

#[test]
fn monkey_king_tree_dance_leap_height_scales_with_distance_up_to_200() {
    let (mut s, [mk, _]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("monkey_king_tree_dance"), 4),
        Seat::dire(HeroId::AXE).east(1500).level(20),
    ])
    .passive()
    .build();

    let near_tree = arena_east(300);
    s.plant_tree(mk, near_tree);
    let start = s.view(mk).pos;
    s.hero(mk).cast_on(ab("monkey_king_tree_dance"), near_tree);
    wait_flight_start(&mut s, mk, start);
    let (near_peak, saw) = sample_peak_forced_height(&mut s, mk, 20);
    assert!(saw, "expected ForcedView during Tree Dance leap");
    assert!(
        (85..=115).contains(&near_peak),
        "live 7029 300u Tree Dance peak Z is 99.8u (dist/3), got {near_peak}"
    );
}

// ============================================================================
// PART 3: Verified Live 7029 Parity Tests (GREEN)
// ============================================================================

#[test]
fn mid_leap_heroes_remain_targetable_and_use_2d_xy_cast_and_melee_range() {
    // Live 7029: leaping heroes are 100% targetable; cast range and melee attack range are 2D XY
    // (ignoring Z height even at peak altitude >500u). Eul's Cyclone makes targets invulnerable;
    // Dawnbreaker Solar Guardian marks caster out-of-world during flight.
    let (mut s, [es, lina, sven, dawn, ally]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter()
            .item(ItemId::HEART)
            .learn(ab("earthshaker_enchant_totem"), 4),
        // Placed 590u south of leap midpoint (within 600u 2D Laguna range, >800u 3D if Z counted).
        Seat::dire(HeroId::LINA)
            .at(arena_offset(200, -590))
            .facing(arena_offset(200, 0))
            .level(20)
            .learn(ab("lina_laguna_blade"), 3)
            .item("item_cyclone"),
        // Melee attacker right beside Earthshaker's leap path.
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(180, 90))
            .facing(arena_offset(180, 0))
            .level(20),
        Seat::rad(hero("npc_dota_hero_dawnbreaker"))
            .at(arena_offset(-400, 400))
            .level(20)
            .learn(ab("dawnbreaker_solar_guardian"), 3),
        Seat::rad(HeroId::AXE).at(arena_offset(100, 400)).level(20),
    ])
    .passive()
    .build();

    // 1. Mid-leap Laguna Blade casts without walking (2D XY range) and melee Sven lands a hit.
    let es0 = s.view(es).pos;
    let lina0 = s.view(lina).pos;
    s.hero(es)
        .cast_on(ab("earthshaker_enchant_totem"), arena_east(400));
    wait_flight_start(&mut s, es, es0);
    s.advance(120.ms());
    assert!(
        s.view(es)
            .forced
            .is_some_and(|f| f.phase == ForcedPhase::Airborne && f.height.to_int() > 200),
        "Earthshaker should be high airborne"
    );
    s.hero(lina).cast_on(ab("lina_laguna_blade"), es);
    s.hero(sven).attack(es);
    s.advance(1.2.s());

    s.observe(lina).pos.assert_eq(lina0);
    s.observe_damage(es)
        .by_ability(ab("lina_laguna_blade"))
        .assert_in(Interval::data("Laguna Blade hit airborne ES", 400..=1100));
    s.observe_damage(es)
        .by_attack()
        .assert_in(Interval::data("melee attack hit airborne ES", 40..=300));

    // 2. Eul's Cyclone makes target invulnerable mid-air.
    s.hero(lina).use_item_on("item_cyclone", lina).until_cast();
    s.observe(lina).invulnerable.assert_true();

    // 3. Dawnbreaker Solar Guardian lifts caster out-of-world (hidden & untargetable).
    let ally_pos = s.view(ally).pos;
    s.hero(dawn)
        .cast_on(ab("dawnbreaker_solar_guardian"), ally_pos)
        .until_effect(dawn, EffectId::SOLAR_GUARDIAN_AIR);
    s.observe(dawn)
        .has_effect(EffectId::SOLAR_GUARDIAN_AIR)
        .assert_true();
    s.observe_visible(lina, dawn).assert_false();
}

#[test]
fn mid_leap_heroes_do_not_disjoint_tracking_spell_or_attack_projectiles() {
    // Live 7029: none of ES Aghs Totem, Snapfire Cookie, Slark Pounce, Mirana Leap,
    // Techies Blast Off, or Pangolier Shield Crash disjoints tracking spell or attack missiles.
    let (mut s, [mirana, slark, snapfire, venge, cm]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .east(0)
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART)
            .learn(ab("mirana_leap"), 4),
        Seat::rad(HeroId::SLARK)
            .at(arena_offset(0, 150))
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART)
            .learn(ab("slark_pounce"), 4),
        Seat::rad(HeroId::SNAPFIRE)
            .at(arena_offset(0, -150))
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART)
            .learn(ab("snapfire_firesnap_cookie"), 4),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(-450)
            .facing(EAST)
            .level(20)
            .learn(ab("vengefulspirit_magic_missile"), 4),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(-450, 150))
            .facing(EAST)
            .level(20),
    ])
    .passive()
    .build();

    // 1. Magic Missile tracks Mirana Leap.
    s.hero(venge)
        .cast_on(ab("vengefulspirit_magic_missile"), mirana)
        .until_cast();
    s.hero(mirana).cast(ab("mirana_leap"));
    s.advance(1.5.s());
    s.observe_damage(mirana)
        .by_ability(ab("vengefulspirit_magic_missile"))
        .assert_in(Interval::data(
            "Magic Missile tracked Mirana Leap",
            150..=400,
        ));

    // 2. Ranged attack projectile tracks Slark Pounce.
    s.hero(cm).attack(slark);
    s.advance(400.ms());
    s.hero(slark).cast(ab("slark_pounce"));
    s.hero(cm).stop();
    s.advance(1.5.s());
    s.observe_damage(slark)
        .by_attack()
        .assert_in(Interval::data(
            "ranged attack tracked Slark Pounce",
            20..=150,
        ));

    // 3. Magic Missile tracks Snapfire Firesnap Cookie.
    s.hero(venge).refresh_hero(true, true);
    s.hero(venge)
        .cast_on(ab("vengefulspirit_magic_missile"), snapfire)
        .until_cast();
    s.hero(snapfire)
        .cast_on(ab("snapfire_firesnap_cookie"), snapfire);
    s.advance(1.5.s());
    s.observe_damage(snapfire)
        .by_ability(ab("vengefulspirit_magic_missile"))
        .assert_in(Interval::data("Magic Missile tracked Cookie", 150..=400));
}

#[test]
fn airborne_hero_on_flat_ground_suffers_no_uphill_miss() {
    // Live 7029: uphill miss compares terrain GetGroundHeight, not GetAbsOrigin().z;
    // ranged attacks against an airborne hero on flat ground (Z > 128) have 0% uphill miss.
    let (mut s, [es, sniper]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter()
            .items([ItemId::HEART, ItemId::HEART])
            .learn(ab("earthshaker_enchant_totem"), 4),
        Seat::dire(HeroId::SNIPER)
            .east(-450)
            .facing(EAST)
            .level(20)
            .items(["item_moon_shard", "item_moon_shard"]),
    ])
    .passive()
    .build();

    let start = s.view(es).pos;
    s.hero(es)
        .cast_on(ab("earthshaker_enchant_totem"), arena_east(400));
    wait_flight_start(&mut s, es, start);
    s.hero(sniper).attack(es);
    s.advance(1.s());

    // Sniper with 2x Moon Shard fires projectiles while ES is airborne (Z > 200);
    // every projectile lands with 0 uphill miss.
    s.advance(1.5.s());
    s.observe_damage(es).by_attack().assert_in(Interval::data(
        "ranged attacks hit airborne hero",
        50..=1500,
    ));
}

#[test]
fn non_perch_leaps_do_not_grant_flying_vision_over_trees_while_tree_perch_does() {
    // Live 7029: high-Z leaps (e.g. ES Aghs Enchant Totem at Z=607.5) do NOT grant unobstructed
    // flying vision over trees, whereas Monkey King Tree Perch grants flying vision over trees
    // and felling MK's tree triggers the 4s unperched stun.
    let (mut s, [es, mk, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter()
            .learn(ab("earthshaker_enchant_totem"), 4),
        Seat::rad(HeroId::MONKEY_KING)
            .at(arena_offset(-2000, 0))
            .facing(EAST)
            .level(20)
            .learn(ab("monkey_king_tree_dance"), 4),
        Seat::dire(HeroId::AXE)
            .at(arena_offset(520, 0))
            .facing(WEST)
            .level(20)
            .item(ItemId::QUELLING_BLADE),
    ])
    .with_fog()
    .passive()
    .build();

    // Two staggered rows of planted trees between ES (x=0..180) and Axe (x=520) leaving no sight gap.
    for dy in [-260, -130, 0, 130, 260] {
        s.plant_tree(es, arena_offset(350, dy));
    }
    for dy in [-195, -65, 65, 195] {
        s.plant_tree(es, arena_offset(430, dy));
    }
    s.advance(100.ms());
    s.observe_visible(es, foe).assert_false();

    // Earthshaker leaps high into the air behind the tree wall: no flying vision status and
    // cannot see Axe behind the trees.
    let es0 = s.view(es).pos;
    s.hero(es)
        .cast_on(ab("earthshaker_enchant_totem"), arena_east(-180));
    wait_flight_start(&mut s, es, es0);
    let mut saw_foe_in_air = false;
    for _ in 0..25 {
        s.advance(1.ms());
        s.expect_no_status(es, StatusFlags::FLYING_VISION);
        if s.can_see(es, foe) {
            saw_foe_in_air = true;
        }
    }
    assert!(
        !saw_foe_in_air,
        "non-perch Enchant Totem leap must not grant flying vision over trees"
    );

    // Monkey King perches on a tree behind the same tree wall -> gains flying vision over trees!
    let perch_tree = arena_offset(180, 0);
    s.plant_tree(mk, perch_tree);
    s.hero(mk).at(ARENA_WEST);
    s.hero(mk)
        .cast_on(ab("monkey_king_tree_dance"), perch_tree)
        .until_effect(mk, EffectId::TREE_DANCE_PERCH);
    s.advance(100.ms());
    s.expect_status(mk, StatusFlags::FLYING_VISION);
    s.observe_visible(mk, foe).assert_true();

    // Cutting MK's tree applies the unperched stun (4.0s).
    s.hero(foe).at(arena_offset(320, 0));
    s.hero(foe)
        .use_item_on(ItemId::QUELLING_BLADE, perch_tree)
        .until_cast();
    s.advance(100.ms());
    s.observe(mk)
        .has_effect(EffectId::TREE_DANCE_PERCH)
        .assert_false();
    s.observe(mk)
        .has_effect(EffectId::TREE_DANCE_UNPERCHED_STUN)
        .assert_true();
}

#[test]
fn knockback_heights_match_live_for_flamebreak_concussive_grenade_wheel_and_flat_force_staff() {
    // Live 7029: Flamebreak (99.7u), Concussive Grenade (100.0u), Wheel of Wonder (99.7u)
    // all lift ~100u; Force Staff and Hurricane Pike are purely horizontal (height=0).
    let (mut s, [bat, sniper, victim]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("batrider_flamebreak"), 4)
            .item(ItemId::FORCE_STAFF),
        Seat::rad(HeroId::SNIPER)
            .at(arena_offset(0, 150))
            .facing(EAST)
            .level(20)
            .shard(),
        Seat::dire(HeroId::AXE)
            .east(300)
            .facing(WEST)
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // 1. Batrider Flamebreak (~100u).
    s.hero(bat)
        .cast_on(ab("batrider_flamebreak"), arena_east(240))
        .until_cast();
    let (fb_peak, fb_saw) = sample_peak_forced_height(&mut s, victim, 30);
    assert!(fb_saw, "expected ForcedView during Flamebreak");
    assert!(
        (85..=110).contains(&fb_peak),
        "live 7029 Flamebreak peak Z is 99.7u, got {fb_peak}"
    );

    // 2. Sniper Concussive Grenade (~100u).
    s.hero(victim).at(arena_east(300));
    s.hero(sniper)
        .cast_on(ab("sniper_concussive_grenade"), arena_east(260))
        .until_cast();
    let (cg_peak, cg_saw) = sample_peak_forced_height(&mut s, victim, 30);
    assert!(cg_saw, "expected ForcedView during Concussive Grenade");
    assert!(
        (85..=110).contains(&cg_peak),
        "live 7029 Concussive Grenade peak Z is 100.0u, got {cg_peak}"
    );

    // 3. Force Staff is purely flat (height = 0).
    s.hero(victim).at(arena_east(300));
    s.hero(bat)
        .use_item_on(ItemId::FORCE_STAFF, victim)
        .until_cast();
    let (fs_peak, fs_saw) = sample_peak_forced_height(&mut s, victim, 20);
    assert!(fs_saw, "expected ForcedView during Force Staff");
    assert_eq!(fs_peak, 0, "Force Staff must stay flat (height=0)");
}

#[test]
fn non_cancelling_disables_do_not_interrupt_cookie_mirana_leap_blast_off_or_toss() {
    // Live 7029: non-motion disables (Hard Stun, Hex, Root, Silence) do NOT cancel Snapfire
    // Firesnap Cookie, Mirana Leap, Techies Blast Off, or Tiny Toss.
    let (mut s, [snapfire, mirana, techies, lion, silencer, dummy]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("snapfire_firesnap_cookie"), 4),
        Seat::rad(HeroId::MIRANA)
            .at(arena_offset(0, 200))
            .facing(EAST)
            .level(20)
            .learn(ab("mirana_leap"), 4),
        Seat::rad(hero("npc_dota_hero_techies"))
            .at(arena_offset(0, -200))
            .facing(EAST)
            .level(20)
            .item(ItemId::HEART)
            .learn(ab("techies_suicide"), 4),
        Seat::dire(HeroId::LION)
            .at(arena_offset(200, 0))
            .facing(WEST)
            .level(20)
            .learn(ab("lion_voodoo"), 4)
            .items(["item_abyssal_blade", "item_rod_of_atos"]),
        Seat::dire(HeroId::SILENCER)
            .at(arena_offset(200, 350))
            .facing(WEST)
            .level(20)
            .learn(ab("silencer_global_silence"), 3),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(425, 0))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // 1. Abyssal Stun mid-air does NOT cancel Snapfire Cookie (finishes 425u hop + deals impact dmg).
    let sf0 = s.view(snapfire).pos;
    s.hero(snapfire)
        .cast_on(ab("snapfire_firesnap_cookie"), snapfire);
    wait_flight_start(&mut s, snapfire, sf0);
    s.hero(lion)
        .use_item_on("item_abyssal_blade", snapfire)
        .until_cast();
    s.advance(1.s());
    assert!(
        s.view(snapfire).pos.x.to_int() > arena_east(360).x.to_int(),
        "Hard stun must not cancel Firesnap Cookie, got {:?}",
        s.view(snapfire).pos
    );
    s.observe_damage(dummy)
        .by_ability(ab("snapfire_firesnap_cookie"))
        .assert_in(Interval::data("Cookie impact still fires", 150..=400));

    // 2. Lion Hex + Global Silence do NOT cancel Mirana Leap (finishes ~575u+ leap).
    let m0 = s.view(mirana).pos;
    s.hero(mirana).cast(ab("mirana_leap"));
    wait_flight_start(&mut s, mirana, m0);
    s.hero(lion).cast_on(ab("lion_voodoo"), mirana).until_cast();
    s.hero(silencer).cast(ab("silencer_global_silence"));
    s.advance(1.s());
    assert!(
        s.view(mirana).pos.x.to_int() > arena_east(500).x.to_int(),
        "Hex and Silence must not cancel Mirana Leap, got {:?}",
        s.view(mirana).pos
    );

    // 3. Rod of Atos Root mid-air does NOT cancel Techies Blast Off.
    s.dispel(techies, true, false);
    let t0 = s.view(techies).pos;
    s.hero(techies)
        .cast_on(ab("techies_suicide"), arena_offset(650, -200));
    wait_flight_start(&mut s, techies, t0);
    s.hero(lion)
        .use_item_on("item_rod_of_atos", techies)
        .until_cast();
    s.advance(1.5.s());
    assert!(
        s.view(techies).pos.x.to_int() > arena_east(580).x.to_int(),
        "Root must not cancel Techies Blast Off, got {:?}",
        s.view(techies).pos
    );
}

#[test]
fn euls_cyclone_cancels_enchant_totem_scepter_leap_and_aftershock() {
    // Live 7029: Eul's Cyclone replaces Earthshaker Scepter Enchant Totem mid-air, holds him at
    // the cyclone spot, and cancels Aftershock (0 damage).
    let (mut s, [es, lion, dummy]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .east(0)
            .facing(EAST)
            .level(20)
            .scepter()
            .learn(ab("earthshaker_enchant_totem"), 4)
            .learn(ab("earthshaker_aftershock"), 4),
        Seat::dire(HeroId::LION)
            .at(arena_offset(200, -240))
            .facing(arena_offset(200, 0))
            .level(20)
            .item("item_cyclone"),
        Seat::dire(hero("npc_dota_hero_centaur"))
            .at(arena_offset(700, 120))
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    let start = s.view(es).pos;
    s.hero(es)
        .cast_on(ab("earthshaker_enchant_totem"), arena_east(700));
    wait_flight_start(&mut s, es, start);
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_cyclone", es).until_cast();
    s.advance(3.s());

    assert!(
        s.view(es).pos.x.to_int() < arena_east(400).x.to_int(),
        "Eul's must stop Earthshaker's leap mid-air, got {:?}",
        s.view(es).pos
    );
    s.observe_damage(dummy)
        .by_ability(ab("earthshaker_aftershock"))
        .assert_eq(0);
}

#[test]
fn root_and_leash_cancel_monkey_king_tree_dance_leap() {
    // Live 7029: Mid-air Root (Rod of Atos) and Leash (Dream Coil) drop Monkey King short of
    // his target tree and prevent perching.
    for mode in ["root", "leash"] {
        let (mut s, [mk, puck]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING)
                .east(0)
                .facing(EAST)
                .level(20)
                .learn(ab("monkey_king_tree_dance"), 4),
            Seat::dire(HeroId::PUCK)
                .at(arena_offset(220, -240))
                .facing(arena_offset(220, 0))
                .level(20)
                .learn(ab("puck_dream_coil"), 3)
                .item("item_rod_of_atos"),
        ])
        .passive()
        .build();

        let tree = arena_east(650);
        s.plant_tree(mk, tree);
        let start = s.view(mk).pos;
        s.hero(mk).cast_on(ab("monkey_king_tree_dance"), tree);
        wait_flight_start(&mut s, mk, start);
        s.advance(60.ms());
        match mode {
            "root" => {
                s.hero(puck)
                    .use_item_on("item_rod_of_atos", mk)
                    .until_cast();
            }
            "leash" => {
                let mk_pos = s.view(mk).pos;
                s.hero(puck)
                    .cast_on(ab("puck_dream_coil"), mk_pos)
                    .until_cast();
            }
            _ => unreachable!(),
        }
        s.advance(1.s());

        assert!(
            s.view(mk).pos.x.to_int() < arena_east(420).x.to_int(),
            "{mode} must stop Tree Dance leap mid-air short of tree, got {:?}",
            s.view(mk).pos
        );
        s.observe(mk)
            .has_effect(EffectId::TREE_DANCE_PERCH)
            .assert_false();
    }
}

/// Enigma holds a Black Hole between `leaper` and himself. Its pull begins 230 units ahead of them.
fn leaper_before_a_black_hole(leaper: Seat) -> (TestServer, SeatHandle) {
    let (mut s, [leaper, enigma]) = TestServer::arena([
        leaper,
        Seat::dire(HeroId::ENIGMA)
            .east(900)
            .level(20)
            .learn(Ab::BLACK_HOLE, 3),
    ])
    .passive()
    .build();
    s.hero(enigma)
        .cast_on(Ab::BLACK_HOLE, arena_east(650))
        .until_cast();
    s.advance(100.ms());
    (s, leaper)
}

/// Tells that the pull took the leaper at the rim, not at the end of the leap.
fn assert_caught_at_the_rim(s: &mut TestServer, leaper: SeatHandle) {
    s.advance(400.ms());
    s.observe(leaper).stunned.assert_true();
    s.observe(leaper).pos.assert_within(
        arena_east(0),
        Interval::data(
            "the rim and 0.3 s of pull",
            Fixed::ZERO..=Fixed::from_int(290),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: Black Hole ends a Force Staff push at its rim (live 249 units; dotaoss 488)"]
fn black_hole_ends_a_force_staff_push() {
    let sven = Seat::rad(HeroId::SVEN).level(20).item(ItemId::FORCE_STAFF);
    let (mut s, leaper) = leaper_before_a_black_hole(sven);
    s.hero(leaper)
        .face_toward(arena_east(900))
        .use_item_on(ItemId::FORCE_STAFF, leaper)
        .until_cast();
    assert_caught_at_the_rim(&mut s, leaper);
}

#[test]
#[ignore = "pv3 RED: Black Hole ends a leap with the Pogo Stick at its rim (live 227 units; dotaoss 365)"]
fn black_hole_ends_a_pogo_stick_leap() {
    let pudge = Seat::rad(HeroId::PUDGE)
        .level(20)
        .neutral(1, "item_pogo_stick", None);
    let (mut s, leaper) = leaper_before_a_black_hole(pudge);
    s.hero(leaper)
        .face_toward(arena_east(900))
        .use_neutral()
        .until_cast();
    assert_caught_at_the_rim(&mut s, leaper);
}

#[test]
#[ignore = "pv3 RED: Black Hole ends Sproink's hop at its rim (live 219 units; dotaoss 514)"]
fn black_hole_ends_a_sproink_hop() {
    let enchantress = Seat::rad(HeroId::ENCHANTRESS).level(20).shard();
    let (mut s, leaper) = leaper_before_a_black_hole(enchantress);
    s.hero(leaper)
        .face_toward(arena_east(-900))
        .cast(Ab::BUNNY_HOP)
        .until_cast();
    assert_caught_at_the_rim(&mut s, leaper);
}

#[test]
#[ignore = "pv3 RED: Force Staff ends Icarus Dive (live Phoenix stays where it was pushed; dotaoss it flies home)"]
fn force_staff_ends_icarus_dive() {
    let (mut s, [phoenix, lina]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(20)
            .learn(Ab::ICARUS_DIVE, 4),
        Seat::dire(HeroId::LINA)
            .east(-350)
            .level(20)
            .item(ItemId::FORCE_STAFF),
    ])
    .passive()
    .build();
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(900))
        .until_cast();
    s.advance(300.ms());
    s.hero(lina)
        .face_toward(phoenix)
        .use_item_on(ItemId::FORCE_STAFF, phoenix)
        .until_cast();
    s.advance(2500.ms());
    s.observe(phoenix)
        .pos
        .assert_outside(arena_east(0), Fixed::from_int(400));
}
