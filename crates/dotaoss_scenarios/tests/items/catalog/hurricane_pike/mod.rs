//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Hurricane Pike (`item_hurricane_pike`)
//! and `item_recipe_hurricane_pike`.
//!
//! Covers: passive stats (+15 STR, +20 AGI, +15 INT, +200 HP, +130 ranged-only attack range —
//! 0 on melee, non-stacking with Dragon Lance & duplicate Pike), Manta illusion inheritance,
//! auto-combine preserving starred `item_force_staff*` cooldown, self/ally 600 u push over 0.5 s
//! with shared `"force"` 19 s CD & 150 mana cost, enemy mutual 425 u push + 5 unlimited-range
//! attacks with +100 AS exclusively against the pushed target for 5 s (started automatically on
//! live without an attack order), Root does not stop either push, BKB enemy (pushes
//! caster only), Linken's Sphere block, Silence vs Mute, standalone recipe non-activatable, and
//! non-VScript shop/lock/disassemble checks.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn hurricane_pike_passive_stats_ranged_only_range_no_lineage_stack_and_manta_illusions() {
    // L1 Sniper (ranged, 550 range, STR 19 -> 580 HP, AGI 27 -> 4.5 armor, INT 15 -> 255 mana):
    // + Hurricane Pike (+15 STR, +20 AGI, +15 INT, +200 HP, +130 ranged attack range -> 680 range)
    // + Manta (+10 STR, +26 AGI, +10 INT):
    //   max_hp = 580 + 300 + 200 + 200 = 1280; max_mana = 255 + 180 + 120 = 555; armor = 73/6.
    // Behavioral range checks:
    // - Sniper attacks foe at 640 u (> 550 base, < 680 Pike) WITHOUT moving!
    // - Adding Dragon Lance + 2nd Hurricane Pike adds stats, yet attacking at 740 u (> 680, < 810)
    //   forces Sniper to walk east (proving Dragon Lance lineage does NOT stack!).
    // - Melee Earthshaker + Hurricane Pike gains stats (640 + 300 + 200 = 1140 HP), yet attacking
    //   at 260 u (> 150 base, < 280) forces ES to walk east (0 melee range bonus!).
    let (mut s, [sniper, es, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .item(ItemId::HURRICANE_PIKE)
            .item("item_manta"),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, 300)
            .item(ItemId::HURRICANE_PIKE),
        Seat::dire(HeroId::LINA).east(640).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(sniper).max_hp.assert_eq(1280);
    s.observe(sniper).max_mana.assert_eq(555);
    s.observe(sniper)
        .armor
        .assert_ratio(73, 6, "Sniper + Pike + Manta armor");

    // 1. Sniper reaches 640 u without walking (680 range > 640)!
    s.hero(sniper).attack(foe).until_hit();
    s.hero(sniper).hold();
    s.observe(sniper).pos.assert_within(
        dotaoss_testkit::ARENA_WEST,
        Interval::data(
            "Sniper + Pike attacks 640 u without moving",
            Fixed::ZERO..=fx(10),
        ),
    );

    // 2. Manta illusion inherits stats (+200 HP -> 1280) and +130 ranged attack range (hits 640 u without moving)!
    s.hero(sniper).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(sniper, 0);
    let ill1 = s.illusion(sniper, 1);
    s.unit(ill1).at(dotaoss_testkit::arena_offset(-250, 200));
    s.unit(ill1).hold();
    s.hero(sniper).at(dotaoss_testkit::arena_offset(-250, 0));
    s.advance(100.ms());
    s.observe(ill0).max_hp.assert_eq(1280);
    s.unit(ill0).at(dotaoss_testkit::ARENA_WEST);
    s.advance(100.ms());
    s.unit(ill0).attack(foe).until_hit();
    s.unit(ill0).hold();
    s.observe(ill0).pos.assert_within(
        dotaoss_testkit::ARENA_WEST,
        Interval::data(
            "Manta illusion attacks 640 u without moving",
            Fixed::ZERO..=fx(15),
        ),
    );

    // 3. Adding Dragon Lance + 2nd Hurricane Pike stacks stats (1280 + 200 + 500 = 1980 HP),
    //    but does NOT stack attack range: foe at 760 u (> 680) requires walking east!
    s.unit(ill0).at(dotaoss_testkit::arena_offset(-350, 200));
    s.hero(sniper)
        .at(dotaoss_testkit::ARENA_WEST)
        .item("item_dragon_lance")
        .item(ItemId::HURRICANE_PIKE);
    s.hero(foe).at(arena_east(760));
    s.advance(100.ms());
    s.observe(sniper).max_hp.assert_eq(1980);
    s.hero(sniper).attack(foe).until_hit();
    s.hero(sniper).hold();
    s.observe(sniper).pos.assert_within(
        arena_east(80),
        Interval::data(
            "Dragon Lance + 2nd Pike do not stack range (walked ~80 u to 680 range)",
            Fixed::ZERO..=fx(45),
        ),
    );

    // 4. Melee Earthshaker gains stats (1140 HP, 471 mana), 0 bonus attack range (must walk to ~150 u)!
    s.observe(es).max_hp.assert_eq(1140);
    s.observe(es).max_mana.assert_eq(471);
    s.hero(sniper).at(dotaoss_testkit::arena_offset(-250, 0));
    s.hero(es).at(dotaoss_testkit::ARENA_WEST);
    s.hero(foe).at(arena_east(260));
    s.advance(100.ms());
    s.hero(es).attack(foe).until_hit();
    s.hero(es).hold();
    s.observe(es).pos.assert_within(
        arena_east(90),
        Interval::data(
            "melee ES walked ~90 u to 150 melee range (0 Pike range bonus)",
            Fixed::ZERO..=fx(45),
        ),
    );
}

#[test]
fn hurricane_pike_combine_preserves_force_cd_self_ally_600_push_and_shared_force_cd() {
    // 1. Starred Force Staff* preserves remaining cooldown on auto-combine into Hurricane Pike.
    let (mut s, [sniper, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .item(ItemId::FORCE_STAFF)
            .item("item_dragon_lance"),
        Seat::rad(HeroId::LINA).east(600),
        Seat::dire(HeroId::EARTHSHAKER).east(1600),
    ])
    .passive()
    .build();

    s.hero(sniper).face_toward(ally);
    s.advance(100.ms());
    s.hero(sniper)
        .use_item_on(ItemId::FORCE_STAFF, sniper)
        .until_cast();
    s.advance(1.0.s());
    s.hero(sniper).item("item_recipe_hurricane_pike");
    s.advance(100.ms());
    s.observe(sniper)
        .item(ItemId::HURRICANE_PIKE)
        .has
        .assert_true();
    s.observe(sniper)
        .item(ItemId::HURRICANE_PIKE)
        .cooldown
        .assert_in(Interval::data(
            "preserved Force Staff CD (~17.9s)",
            16.5.s()..=18.5.s(),
        ));

    // 2. Self-cast pushes caster 600 u in facing direction over 0.5 s (timeline mid-push + end),
    // spends 150 mana, and puts Force Staff on shared "force" 19 s CD!
    // Keep ally past 600 u (at 750) so caster does not collide with ally's hull during self-push.
    s.hero(sniper)
        .at(dotaoss_testkit::ARENA_WEST)
        .item(ItemId::FORCE_STAFF)
        .refresh_hero(true, true)
        .face_toward(foe);
    s.hero(ally).at(arena_east(750)).face_toward(foe);
    s.advance(100.ms());

    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, sniper)
        .until_cast();
    // Mid-push (~200 ms into 500 ms push -> ~240 u traveled).
    s.advance(200.ms());
    s.observe(sniper).pos.assert_within(
        arena_east(240),
        Interval::data("mid-push ~240 u east at 0.2s", Fixed::ZERO..=fx(90)),
    );
    s.observe(sniper)
        .item(ItemId::HURRICANE_PIKE)
        .cooldown
        .assert_in(Interval::data("19s CD after 0.2s", 18.6.s()..=19.s()));
    s.observe(sniper)
        .item(ItemId::FORCE_STAFF)
        .cooldown
        .assert_in(Interval::data(
            "shared force 19s CD on Force Staff",
            18.6.s()..=19.s(),
        ));
    // End of push (+400 ms -> total 600 ms): landed at +600 u east!
    s.advance(400.ms());
    s.observe(sniper).pos.assert_within(
        arena_east(600),
        Interval::data("600 u push completed", Fixed::ZERO..=fx(25)),
    );

    // 3. Ally-cast at 600 u (within 650 ally cast range) pushes ally 600 u in ally's facing direction!
    s.hero(sniper).at(dotaoss_testkit::ARENA_WEST).refresh();
    s.hero(ally).at(arena_east(600)).face_toward(foe);
    s.advance(100.ms());
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, ally)
        .until_cast();
    s.advance(600.ms());
    s.observe(ally).pos.assert_within(
        arena_east(1200),
        Interval::data(
            "ally pushed 600 u east from 600 -> 1200",
            Fixed::ZERO..=fx(25),
        ),
    );
}

#[test]
fn hurricane_pike_enemy_mutual_425_push_unlimited_range_5_attacks_and_100_as_target_only() {
    // Enemy cast (cast_range_enemy = 425):
    // - Sniper at ARENA_WEST, primary foe at east(300), bystander at offset(-300, 200).
    // - Mutual push 425 u each -> Sniper lands at -425, foe lands at +725 (1150 u apart, > 680 range!).
    // - Grants HURRICANE_PIKE_RANGE for 5.0 s: +100 AS (247 vs 147 base) and unlimited range ONLY vs `foe`!
    // - Attack cadence check:
    //   * On bystander `other` (147 AS -> 1.156 s/attack): over 2.0 s after 1st hit -> only 2 total hits (~104 dmg)!
    //   * On pushed `foe` (247 AS -> 0.688 s/attack): over 3.8 s -> all 5 unlimited-range hits land (~260 dmg),
    //     Sniper never walks from -425, and HURRICANE_PIKE_RANGE expires after the 5th attack!
    let (mut s, [sniper, foe, other]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(1)
            .item(ItemId::HURRICANE_PIKE),
        Seat::dire(HeroId::LINA).east(300).item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .offset(-300, 200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, foe)
        .until_cast();
    s.advance(600.ms());
    s.observe(sniper).pos.assert_within(
        arena_east(-425),
        Interval::data("caster pushed 425 u west", Fixed::ZERO..=fx(25)),
    );
    s.observe(foe).pos.assert_within(
        arena_east(725),
        Interval::data("enemy pushed 425 u east", Fixed::ZERO..=fx(25)),
    );
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_true();

    // 1. Attacking `other` (in normal 680 range) does NOT get +100 AS (1.156 s/hit -> 1.6 s after 1st hit = 2 hits)
    //    AND does NOT consume HURRICANE_PIKE_RANGE charges!
    let m_other = s.checkpoint();
    s.hero(sniper).attack(other).until_hit();
    s.advance(1.6.s());
    s.hero(sniper).hold();
    s.advance(300.ms());
    // L1 Sniper + Pike dmg = 60..66 vs L1 Lina armor 3.5 (mult 0.8264) -> 49.6..54.5 per hit -> 2 hits = 98..112!
    s.observe_damage_since(m_other, other)
        .by_attack()
        .assert_in(Interval::data(
            "2 hits at base 147 AS (no +100 AS vs other)",
            96..=114,
        ));
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_true();

    // 2. Wait out step 1's 5.0 s HURRICANE_PIKE_RANGE buff completely so step 2 starts a fresh
    //    5-attack buff in both engines, then cast Pike on foe and verify all 5 unlimited-range hits!
    s.advance(3.0.s());
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_false();

    s.hero(sniper).at(dotaoss_testkit::ARENA_WEST).refresh();
    s.hero(foe).at(arena_east(300));
    s.advance(100.ms());
    let m_foe = s.checkpoint();
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, foe)
        .until_cast();
    s.hero(sniper).attack(foe);
    // Mid-barrage at 2.2 s (during shots 3..4): Sniper is still at -425 firing across 1150 u!
    s.advance(2.2.s());
    s.observe(sniper).pos.assert_within(
        arena_east(-425),
        Interval::data(
            "Sniper fires unlimited-range attacks across 1150 u without moving",
            Fixed::ZERO..=fx(25),
        ),
    );
    // By 3.5 s all 5 attacks have launched & buff has ended; hold and wait 450 ms for the 5th projectile.
    s.advance(1.3.s());
    s.hero(sniper).hold();
    s.advance(450.ms());
    // 5 hits * (60..66 base + ~17 Keen Scope distance bonus at 1150 u) * 0.8264 (3.5 armor) = ~300..340!
    s.observe_damage_since(m_foe, foe)
        .by_attack()
        .assert_in(Interval::data(
            "5 unlimited-range attacks at +100 AS + Keen Scope (~300..340)",
            295..=345,
        ));
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_false();
}

#[test]
fn hurricane_pike_bkb_linkens_silence_vs_mute_and_standalone_recipe() {
    let (mut s, [sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .item(ItemId::HURRICANE_PIKE)
            .item("item_recipe_hurricane_pike"),
        Seat::dire(HeroId::LINA)
            .east(300)
            .item("item_black_king_bar")
            .item("item_sphere"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks enemy Hurricane Pike (neither moves, Linken's pops).
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, foe)
        .until_cast();
    s.advance(600.ms());
    s.observe(sniper).pos.assert_within(
        dotaoss_testkit::ARENA_WEST,
        Interval::data(
            "Linken's blocked Pike: caster stayed put",
            Fixed::ZERO..=fx(15),
        ),
    );
    s.observe(foe).pos.assert_within(
        arena_east(300),
        Interval::data(
            "Linken's blocked Pike: foe stayed put",
            Fixed::ZERO..=fx(15),
        ),
    );
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD triggered",
            12.5.s()..=14.s(),
        ));

    // 2. BKB enemy (with Linken's on CD): pushes caster 425 u back, BKB enemy stays put, caster gets buff!
    // Use refresh_hero (single-actor) so foe's Linken's Sphere stays on cooldown in both engines!
    s.hero(sniper).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, foe)
        .until_cast();
    s.advance(600.ms());
    s.observe(sniper).pos.assert_within(
        arena_east(-425),
        Interval::data(
            "BKB enemy: caster still pushed 425 u west",
            Fixed::ZERO..=fx(25),
        ),
    );
    s.observe(foe).pos.assert_within(
        arena_east(300),
        Interval::data("BKB enemy stays put", Fixed::ZERO..=fx(15)),
    );
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_true();

    // 3. Silence allows self-cast Hurricane Pike; Mute blocks cast (keep reject last).
    s.hero(sniper)
        .at(dotaoss_testkit::ARENA_WEST)
        .face_toward(foe)
        .refresh()
        .control(sniper, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, sniper)
        .until_cast();
    s.advance(600.ms());
    s.observe(sniper).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Silenced hero still self-casts Pike 600 u",
            Fixed::ZERO..=fx(25),
        ),
    );

    s.hero(sniper)
        .at(dotaoss_testkit::ARENA_WEST)
        .refresh()
        .mute(2.s());
    s.advance(100.ms());
    s.hero(sniper)
        .try_use_item_on(ItemId::HURRICANE_PIKE, sniper)
        .expect_any_rejected();
}

#[test]
fn hurricane_pike_standalone_recipe_is_non_activatable() {
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_recipe_hurricane_pike"),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.observe(sniper).max_hp.assert_eq(580);
    s.observe(sniper).max_mana.assert_eq(255);
    s.hero(sniper)
        .try_use_item("item_recipe_hurricane_pike")
        .expect_any_rejected();
}

#[test]
fn hurricane_pike_enemy_cast_attacks_the_pushed_target_without_an_attack_order() {
    // `.passive()` disables idle acquisition and `dota_player_units_auto_attack_after_spell` on
    // live, so only Hurricane Pike itself can start these attacks.
    let (mut s, [sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item(ItemId::HURRICANE_PIKE),
        Seat::dire(HeroId::LINA).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, foe)
        .until_cast();
    s.advance(600.ms());
    // The pair is pushed 425 u apart and the caster has the 5-attack buff.
    s.observe(sniper).pos.assert_within(
        arena_east(-425),
        Interval::data("caster pushed 425 u west", Fixed::ZERO..=fx(25)),
    );
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_true();

    // 3 hits by 2.4 s: 3 * (60..66 base + 0..17.25 Keen Scope at 1150 u) * 0.82645 (3.5 armor). Live
    // hits at 0.8, 1.5 and 2.2 s and next at 2.9 s; with no wait before the first swing
    // (dota-742a-7029-first-swing-waits-for-a-think) it is 0.5, 1.2, 1.9 and 2.6 s.
    s.advance(1.8.s());
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "3 auto-started Pike attacks by 2.4 s (live 183..184)",
            148..=207,
        ));
    // All 5 buffed attacks are spent by 3.8 s (live), well before the 5 s buff duration.
    s.advance(1.4.s());
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_false();
    s.advance(400.ms());
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_false();
}

#[test]
fn hurricane_pike_pushes_ignore_root_on_caster_and_target() {
    // Live 7029: a rooted Sniper still self-pushes 600 u, and a rooted Sniper casting on a rooted
    // enemy still separates both by 425 u each.
    let (mut s, [sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item(ItemId::HURRICANE_PIKE),
        Seat::dire(HeroId::LINA).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(foe).root_self(4.s());
    s.hero(sniper).root_self(4.s());
    s.advance(100.ms());
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, foe)
        .until_cast();
    s.advance(600.ms());
    s.observe(sniper).pos.assert_within(
        arena_east(-425),
        Interval::data("rooted caster pushed 425 u west", Fixed::ZERO..=fx(25)),
    );
    s.observe(foe).pos.assert_within(
        arena_east(725),
        Interval::data("rooted enemy pushed 425 u east", Fixed::ZERO..=fx(25)),
    );

    s.hero(sniper)
        .at(dotaoss_testkit::ARENA_WEST)
        .face_toward(foe)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sniper)
        .use_item_on(ItemId::HURRICANE_PIKE, sniper)
        .until_cast();
    s.advance(600.ms());
    s.observe(sniper).pos.assert_within(
        arena_east(600),
        Interval::data("rooted caster self-pushed 600 u", Fixed::ZERO..=fx(25)),
    );
}

#[test]
#[ignore = "pv3 RED: Hurricane Pike refuses to cast on a Dream-Coiled (leashed) enemy hero (live act cd=18.30s, range_buff=true, both pushed 425u; dotaoss cd=0s, range_buff=false, 0 push)"]
fn hurricane_pike_casts_on_dream_coiled_enemy_and_pushes_both() {
    // Live Dota 7029: casting Hurricane Pike on a Dream-Coiled (leashed) enemy hero succeeds,
    // puts Pike on cooldown, pushes both caster and enemy apart, and grants the range buff.
    let (mut s, [sniper, puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(10)
            .item(ItemId::HURRICANE_PIKE)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUCK)
            .offset(0, 200)
            .level(18)
            .learn(dotaoss_proto::AbilityId::DREAM_COIL, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(10)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    s.hero(puck)
        .cast_on(dotaoss_proto::AbilityId::DREAM_COIL, arena_east(300))
        .until_effect(foe, Ef::DREAM_COIL);
    // Positive control: foe is Dream Coiled (leashed) before Hurricane Pike cast.
    s.observe(foe).has_effect(Ef::DREAM_COIL).assert_true();

    s.hero(sniper)
        .try_use_item_on(ItemId::HURRICANE_PIKE, foe)
        .allow_rejected();
    s.advance(700.ms());
    s.observe(sniper)
        .item(ItemId::HURRICANE_PIKE)
        .cooldown
        .assert_in(Interval::data(
            "Hurricane Pike 19s CD started",
            17.s()..=19.s(),
        ));
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_true();
    s.observe(sniper).pos.assert_within(
        arena_east(-425),
        Interval::data("caster pushed 425 u west", Fixed::ZERO..=fx(35)),
    );
    s.observe(foe).pos.assert_within(
        arena_east(725),
        Interval::data("coiled enemy pushed east", Fixed::ZERO..=fx(150)),
    );
}

#[test]
#[ignore = "pv3 RED: Hurricane Pike grants unlimited attack range to a melee holder (live act 0 attack damage from rooted Sven at 850u; dotaoss 330 attack damage)"]
fn hurricane_pike_does_not_grant_unlimited_range_to_melee_holder() {
    // Live Dota 7029: a melee hero (Sven) casting Hurricane Pike on an enemy pushes both apart
    // and receives the buff, but CANNOT attack the pushed enemy from ~850u away while rooted.
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(18)
            .item(ItemId::HURRICANE_PIKE)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(18)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    s.hero(sven)
        .use_item_on(ItemId::HURRICANE_PIKE, foe)
        .until_cast();
    s.advance(600.ms());
    // Positive control: mutual push succeeded and Hurricane Pike range buff is present.
    s.observe(sven)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_true();
    s.observe(sven).pos.assert_outside(arena_east(250), fx(500));

    // Root Sven so he cannot walk into melee range, then order him to attack the pushed enemy.
    s.hero(sven).root_self(3.s());
    let m = s.checkpoint();
    s.hero(sven).attack(foe);
    s.advance(2.s());
    s.hero(sven).hold();
    // Melee Sven deals 0 attack damage from ~850u away.
    s.observe_damage_since(m, foe).by_attack().assert_eq(0);
}
