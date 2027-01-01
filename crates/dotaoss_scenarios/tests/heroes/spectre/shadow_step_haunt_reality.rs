//! Spectre Shadow Step (W), Haunt (R), Reality (D), and Scepter Fear scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn spectre_shadow_step_haunt_reality_root_disjoint_linkens_scepter_fear_and_backpack() {
    // Build 7029 Shadow Step / Haunt / Reality:
    //   Shadow Step CD = 24 / 21 / 18 / 15s, mana = 60/65/70/75, Linken's blocks on cast,
    //   Lotus Orb reflects Shadow Step (spawning an enemy illusion of the Lotus carrier!).
    //   Reality: 1.5s CD, 25 mana, 0.2s invuln travel, Root disables, disjoints projectiles.
    //   Haunt: CD = 160 / 150 / 140s (-20s Scepter -> 120s at R3), 6s duration.
    //   Scepter: first Reality during Haunt fears enemies in 400u for 2.0s with -50% MS slow
    //   (290 -> 145 MS); second Reality & Shadow Step Reality do NOT fear; backpacking Scepter
    //   before Reality cancels Fear!
    let (mut s, [spec, foe, second, cm]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(18)
            .learn(Ab::SHADOW_STEP, 4)
            .learn(Ab::HAUNT, 3)
            .item("item_ultimate_scepter")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(750)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 1)
            .items([
                "item_sphere",
                "item_lotus_orb",
                "item_aether_lens",
                "item_heart",
                "item_heart",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(900, 180)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(220)
            .level(6)
            .learn(Ab::FROSTBITE, 2)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Linken's Sphere blocks Shadow Step on cast (CD starts at 15s, no illusion spawned).
    s.hero(spec).cast_on(Ab::SHADOW_STEP, foe).until_cast();
    s.observe(spec)
        .ability(Ab::SHADOW_STEP)
        .cooldown
        .assert_in(Interval::data("R4 Shadow Step 15s CD", 14.0.s()..=15.0.s()));
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's popped on Shadow Step cast",
            10.s()..=14.s(),
        ));

    // 2. Root disables Reality (CM roots Spectre before Shadow Step spawns illusion so Dire sees
    //    unambiguous Spectre; Shadow Step casts while rooted, Reality is blocked until Root ends,
    //    and Lotus Orb reflects Shadow Step spawning a Dire VS illusion that attacks Spectre!).
    s.hero(spec).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(cm).cast_on(Ab::FROSTBITE, spec).until_cast();
    s.observe(spec).rooted.assert_true();
    let m_refl = s.checkpoint();
    s.hero(spec).cast_on(Ab::SHADOW_STEP, foe).until_cast();
    s.advance(100.ms());
    s.hero(spec)
        .try_cast_on(Ab::REALITY, arena_east(750))
        .allow_rejected();
    s.observe(spec).pos.assert_eq(ARENA_WEST);
    s.wait_status_end(spec, StatusFlags::ROOTED);

    // Reflected Shadow Step VS illusion attacked Spectre while rooted!
    s.observe_damage_since(m_refl, spec)
        .assert_in(Interval::data(
            "Lotus-reflected Shadow Step illusion attacks Spectre",
            20..=400,
        ));

    s.hero(spec)
        .cast_on(Ab::REALITY, arena_east(750))
        .until_cast();
    s.advance(500.ms());
    s.observe(spec).pos.assert_within(
        arena_east(750),
        Interval::data(
            "Reality arrives at Shadow Step illusion near foe",
            fx(0)..=fx(220),
        ),
    );
    s.observe(foe).has_effect(Ef::HAUNT_FEAR).assert_false();

    // Wait for reflected Shadow Step VS illusion (5.0s) to expire before step 3.
    s.advance(3.6.s());

    // 3. Reality disjoints incoming Magic Missile (750u / 1350 u/s = 0.56s flight > 0.30s Shadow Step cast!).
    //    Cast Shadow Step on `cm` (straight east, 0 turn time, no Linken's) while Magic Missile is mid-air!
    s.hero(spec).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_mm = s.checkpoint();
    s.hero(foe).cast_on(Ab::MAGIC_MISSILE, spec).until_cast();
    s.hero(spec).cast_on(Ab::SHADOW_STEP, cm).until_cast();
    s.hero(spec)
        .cast_on(Ab::REALITY, arena_east(220))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_mm, spec)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    s.observe(spec).stunned.assert_false();

    // 4. Haunt R3 with Scepter: 120s CD (140 - 20); first Reality onto `second` fears ONLY `second`
    //    for 2.0s with -50% MS slow (290 -> 145 MS); second Reality onto `cm` does NOT fear!
    s.hero(spec).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(spec).cast(Ab::HAUNT).until_cast();
    s.observe(spec)
        .ability(Ab::HAUNT)
        .cooldown
        .assert_in(Interval::data(
            "R3 Scepter Haunt 120s CD (140 - 20)",
            118.s()..=120.s(),
        ));
    s.advance(200.ms());
    s.hero(spec)
        .cast_on(Ab::REALITY, arena_offset(900, 180))
        .until_effect(second, Ef::HAUNT_FEAR);
    s.observe(second).has_effect(Ef::HAUNT_FEAR).assert_true();
    s.observe(second).move_speed.assert_eq(fx(145));
    s.observe(cm).has_effect(Ef::HAUNT_FEAR).assert_false();

    // Second Reality in same Haunt -> no second Fear on cm!
    s.advance(1.7.s());
    s.hero(spec)
        .cast_on(Ab::REALITY, arena_east(220))
        .until_cast();
    s.advance(350.ms());
    s.observe(cm).has_effect(Ef::HAUNT_FEAR).assert_false();

    // 5. Backpacking Scepter BEFORE first Haunt Reality cancels Haunt Fear!
    s.hero(spec).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(spec).cast(Ab::HAUNT).until_cast();
    s.advance(150.ms());
    s.hero(spec).backpack("item_ultimate_scepter", 0);
    s.hero(spec)
        .cast_on(Ab::REALITY, arena_offset(900, 180))
        .until_cast();
    s.advance(350.ms());
    s.observe(second).has_effect(Ef::HAUNT_FEAR).assert_false();
}

#[test]
fn spectre_shadow_step_illusion_chases_displaced_target_immediately() {
    // On live Dota 7029 the Shadow Step illusion starts running after a Force-Staffed Lion right
    // away, reaches him as he stops at east(720) and lands a hit.
    let (mut s, [spec, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(18)
            .learn(Ab::SHADOW_STEP, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([
                "item_force_staff",
                "item_travel_boots_2",
                "item_yasha",
                "item_wind_lace",
                "item_heart",
                "item_heart",
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: stationary Lion takes Shadow Step illusion attack damage in both engines.
    let m_stat = s.checkpoint();
    s.hero(spec).cast_on(Ab::SHADOW_STEP, foe).until_cast();
    s.advance(2.0.s());
    s.observe_damage_since(m_stat, foe)
        .assert_in(Interval::data(
            "Stationary Lion attacked by Shadow Step illusion",
            40..=600,
        ));

    // Wait for first illusion to expire (5s), put Lion at east(-300) facing east, cast Shadow Step,
    // immediately Force Staff Lion 600u east and run to east(720) — staying inside Spectre's 800u
    // night vision the entire time!
    // 900 MS live illusion catches Lion and hits; 398 MS DotaOSS illusion never catches up (0 dmg)!
    s.advance(3.5.s());
    s.hero(spec).refresh_hero(true, true);
    s.hero(foe).at(arena_east(-300)).stop();
    s.hero(foe).move_to(arena_east(0));
    s.advance(150.ms());
    s.hero(foe).stop();
    s.hero(spec).cast_on(Ab::SHADOW_STEP, foe).until_cast();
    s.hero(foe)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(550.ms());
    let m_chase = s.checkpoint();
    s.hero(foe).move_to(arena_east(720));
    let illusion = s.illusion(spec, 0);
    // Control: the illusion moves at 295 * 1.35 = 398.25 MS in both engines.
    s.observe(illusion)
        .move_speed
        .assert_eq(Fixed::from_ratio(1593, 4));
    // Live Dota 7029 illusion has already run >= 249u after Lion.
    s.observe(illusion)
        .pos
        .assert_outside(arena_east(-299), fx(150));
    s.advance(2.1.s());
    s.hero(foe).stop();
    s.observe_damage_since(m_chase, foe)
        .assert_in(Interval::data(
            "Shadow Step illusion catches Force-Staffed Lion when he stops (live 87 dmg)",
            35..=700,
        ));
}

#[test]
fn haunt_illusion_goes_with_the_enemy_it_haunts() {
    // Stock `destroy_if_target_is_dead` 1. The illusion of a Lion who lives lasts its 6 s, the
    // one of a Lion who falls goes with him.
    let (mut s, [spec, lion]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE).level(18).learn(Ab::HAUNT, 3),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();
    s.hero(spec).cast(Ab::HAUNT).until_cast();
    s.advance(300.ms());
    let haunting = s.illusion(spec, 0);
    s.observe(haunting).alive.assert_true();
    s.advance(700.ms());
    s.observe(haunting).alive.assert_true();
    s.hero(lion).suicide();
    s.advance(300.ms());
    s.observe(haunting).alive.assert_false();
}

#[test]
fn reality_has_the_level_of_shadow_step() {
    // Stock data: `LinkedAbility` of Shadow Step is Reality.
    let (mut s, [spectre, _]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(7)
            .learn(Ab::SHADOW_STEP, 1),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    // Control: at rank 1 both have it at 1.
    s.observe(spectre).ability(Ab::REALITY).level.assert_eq(1);
    s.hero(spectre).learn(Ab::SHADOW_STEP, 3);
    s.advance(100.ms());
    s.observe(spectre)
        .ability(Ab::SHADOW_STEP)
        .level
        .assert_eq(4);
    s.observe(spectre).ability(Ab::REALITY).level.assert_eq(4);
}

#[test]
#[ignore = "pv3 RED: a Haunt illusion follows a target that turns invisible (live 451 in 2 s; dotaoss stands)"]
fn haunt_illusion_follows_a_target_that_turns_invisible() {
    // Live: the illusion runs after an invisible Lion without striking him.
    let (mut s, [spectre, lion]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE).level(18).learn(Ab::HAUNT, 3),
        Seat::dire(HeroId::LION)
            .east(600)
            .level(10)
            .items(["item_invis_sword", "item_heart"]),
    ])
    .passive()
    .build();
    s.hero(spectre).cast(Ab::HAUNT).until_cast();
    s.hero(lion).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    let illusion = s.illusion(spectre, 0);
    s.observe(lion).invisible.assert_true();
    s.hero(lion).move_to(arena_east(1500));
    s.advance(2.s());
    s.observe(illusion)
        .pos
        .assert_outside(arena_east(600), fx(200));
}

#[test]
#[ignore = "pv3 RED: the fear of Haunt's Scepter leaves a debuff immune hero standing (live 290 and no step; dotaoss flees)"]
fn haunt_scepter_fear_leaves_a_debuff_immune_hero_standing() {
    // Live: the fear lies on Lina and does nothing while her Black King Bar runs.
    let (mut s, [spectre, lion, lina]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(18)
            .learn(Ab::HAUNT, 3)
            .scepter(),
        Seat::dire(HeroId::LION).east(600).level(10),
        Seat::dire(HeroId::LINA)
            .offset(600, 200)
            .level(10)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    let stand = arena_offset(600, 200);
    s.hero(spectre).cast(Ab::HAUNT).until_cast();
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.advance(200.ms());
    s.hero(spectre)
        .cast_on(Ab::REALITY, arena_east(600))
        .until_cast();
    s.advance(1.s());
    s.observe(lion).has_effect(Ef::HAUNT_FEAR).assert_true();
    s.observe(lina).move_speed.assert_eq(fx(290));
    s.observe(lina).pos.assert_eq(stand);
}

#[test]
#[ignore = "pv3 RED: a Haunt illusion appears on Spectre's side of its target (live 100 before him; dotaoss 72 behind)"]
fn haunt_illusion_appears_on_spectres_side_of_its_target() {
    // Live: 100 units from the target towards Spectre, whichever way the target looks.
    let (mut s, [spectre, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE).level(18).learn(Ab::HAUNT, 3),
        Seat::dire(HeroId::LION).east(900).level(10),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(spectre).cast(Ab::HAUNT).until_cast();
    let illusion = s.illusion(spectre, 0);
    s.observe(illusion).pos.assert_within(
        arena_east(800),
        Interval::data("100 units before the target", fx(0)..=fx(20)),
    );
}

#[test]
#[ignore = "pv3 RED: Reality waits until Spectre has turned to its illusion (live 4 ticks; dotaoss at once)"]
fn reality_waits_until_spectre_has_turned_to_its_illusion() {
    // Live: the illusion is behind her back, and she sets out four ticks after the order. The data
    // gives Reality no `IMMEDIATE`.
    let (mut s, [spectre, lion]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(18)
            .learn(Ab::SHADOW_STEP, 4),
        Seat::dire(HeroId::LION)
            .east(800)
            .level(10)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(spectre).cast_on(Ab::SHADOW_STEP, lion).until_cast();
    s.hero(spectre).move_to(arena_east(-100));
    s.advance(900.ms());
    s.hero(spectre).cast_on(Ab::REALITY, arena_east(800));
    s.advance(67.ms());
    s.observe(spectre).invulnerable.assert_false();
    s.advance(133.ms());
    s.observe(spectre).invulnerable.assert_true();
}
