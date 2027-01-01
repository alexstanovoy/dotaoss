//! Snowball (W) + Launch Snowball rank sweep, ally boarding, talents, Linken's/Lotus, BKB, root/leash, and dispels.

use super::*;
use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatSpec, TestServer, arena_east, arena_offset,
};

#[test]
fn snowball_rank_sweep_damage_mana_cooldown_and_talents() {
    // Ranks 1..4: damage 80/140/200/260 (*0.73 on Pudge: 58/102/146/190), mana 75, CD 21/19/17/15s.
    // L15L (`special_bonus_unique_tusk_2`): +120 dmg -> 380 * 0.73 = 277.4.
    // L20R (`special_bonus_unique_tusk_6`): -6s CD -> 9s; Octarine (-20%) -> 7.2s.
    // L20 Tusk: INT = 18 + floor(19*1.8 = 34.2) = 52 -> max_mana = 75 + 52*12 = 699.
    let (mut s, [t, foe]) = duel(
        me().level(20),
        target_pudge(300).items(["item_vitality_booster", "item_vitality_booster"]),
    );

    for (expected_cd, lo, hi) in [
        (21.s(), 58, 59),
        (19.s(), 102, 103),
        (17.s(), 146, 147),
        (15.s(), 189, 190),
    ] {
        s.hero(t).at(ARENA_WEST).learn(Ab::SNOWBALL, 1).refresh();
        s.hero(foe).refresh();
        let mark = s.checkpoint();
        s.hero(t)
            .cast_on(Ab::SNOWBALL, foe)
            .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
        s.observe(t).mana.assert_eq(699 - 75);
        s.observe(t)
            .ability(Ab::SNOWBALL)
            .cooldown
            .assert_in(Interval::data(
                "Snowball CD on cast (0..=0.2s elapsed)",
                (expected_cd - 200.ms())..=expected_cd,
            ));
        s.hero(t).cast(Ab::LAUNCH_SNOWBALL).until_damage_on(foe);
        s.wait_effect_end(t, Ef::TUSK_SNOWBALL_MOVEMENT);
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::SNOWBALL)
            .assert_in(Interval::data("base snowball dmg * 0.73", lo..=hi));
        s.observe(foe).stunned.assert_true();
        s.wait_status_end(foe, Sf::STUNNED);
    }

    // L15L (+120 dmg) + L20R (-6s CD -> 9s): 380 * 0.73 = 277.4 -> 277..=278.
    s.hero(t)
        .at(ARENA_WEST)
        .talent("special_bonus_unique_tusk_2")
        .talent("special_bonus_unique_tusk_6")
        .refresh();
    s.hero(foe).refresh();
    let mark_tal = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.observe(t)
        .ability(Ab::SNOWBALL)
        .cooldown
        .assert_in(Interval::data("9s CD with L20R", 8800.ms()..=9010.ms()));
    s.hero(t).cast(Ab::LAUNCH_SNOWBALL).until_damage_on(foe);
    s.wait_effect_end(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.observe_damage_since(mark_tal, foe)
        .by_ability(Ab::SNOWBALL)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));

    // Octarine Core (-20% CDR): 9 * 0.8 = 7.2s.
    s.wait_status_end(foe, Sf::STUNNED);
    s.hero(t)
        .at(ARENA_WEST)
        .item("item_octarine_core")
        .refresh();
    s.hero(foe).refresh();
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.observe(t)
        .ability(Ab::SNOWBALL)
        .cooldown
        .assert_in(Interval::data("9 * 0.8 = 7.2s", 7000.ms()..=7210.ms()));
    s.hero(t).cast(Ab::LAUNCH_SNOWBALL).until_damage_on(foe);
}

#[test]
fn snowball_boards_clicked_ally_scales_damage_and_stun_and_leaves_bystander_outside() {
    // Clicking an ally inside 325 grab radius boards them (invulnerable), adding +115 damage
    // (R4 260 + 120 L15L + 115 = 495 * 0.73 = 361.35 -> 361..=362) and +0.2s stun (1.2 -> 1.4s).
    // Passive bystander CM at 100u who is NOT clicked stays outside Snowball.
    let (mut s, [t, foe, ally, bystander]) = arena_passive([
        me().level(18)
            .learn(Ab::SNOWBALL, 4)
            .talent("special_bonus_unique_tusk_2"),
        target_pudge(400).items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::rad(Hero::SVEN).east(100).passive(),
        Seat::rad(Hero::CRYSTAL_MAIDEN).east(-100).passive(),
    ]);
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.observe(t).invulnerable.assert_true();

    // Board ally by targeting them during windup; bystander stays unboarded.
    let _ = s.hero(t).attack(ally);
    s.advance(200.ms());
    s.observe(ally).invulnerable.assert_true();
    s.observe(bystander).invulnerable.assert_false();

    // Launch early: ally is released on impact, foe takes scaled 495 * 0.73 = 361..=362 damage
    // and 1.4s stun (still stunned at 1.25s, free by 1.6s).
    s.hero(t).cast(Ab::LAUNCH_SNOWBALL).until_damage_on(foe);
    s.wait_effect_end(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.advance(100.ms());
    s.observe(ally).invulnerable.assert_false();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SNOWBALL)
        .assert_in(Interval::data(
            "(260 + 120 + 115) * 0.73 = 361.35",
            361..=362,
        ));
    s.advance(1.15.s());
    s.observe(foe).stunned.assert_true();
    s.advance(400.ms());
    s.observe(foe).stunned.assert_false();
}

#[test]
fn snowball_boards_ally_mid_roll_and_releases_on_impact() {
    let (mut s, [t, ally, foe]) = arena_passive([
        me().level(18).learn(Ab::SNOWBALL, 4),
        Seat::rad(Hero::SVEN).east(150).passive(),
        target_pudge(600).items(["item_vitality_booster", "item_vitality_booster"]),
    ]);
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);

    // Launch without boarding Sven; board Sven mid-roll as Snowball approaches him.
    let _ = s.hero(t).cast(Ab::LAUNCH_SNOWBALL);
    s.advance(200.ms());
    s.observe(ally).invulnerable.assert_false();
    let _ = s.hero(t).attack(ally);
    s.advance(150.ms());
    s.observe(ally).invulnerable.assert_true();
    s.wait_effect_end(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.advance(100.ms());
    s.observe(ally).invulnerable.assert_false();
}

/// Live Dota 7.42a (build 7029): Tusk CAN cast Tag Team (`tusk_tag_team`) while winding up inside
/// Snowball (`cd ~15s`), and Ice Shards too (`snowball_allows_casting_ice_shards_while_inside`).
#[test]
fn snowball_allows_casting_tag_team_while_inside() {
    let (mut s, [t, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::SNOWBALL, 4), (Ab::TAG_TEAM, 4)]),
        target_pudge(500),
    );
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.hero(t).try_cast(Ab::TAG_TEAM).allow_rejected();
    s.advance(150.ms());
    s.observe(t)
        .ability(Ab::TAG_TEAM)
        .cooldown
        .assert_in(Interval::data(
            "15 s less the 0.15 s since",
            14.7.s()..=15.s(),
        ));
}

/// Live Dota 7.42a (build 7029): Tusk can cast Ice Shards (point target, 0.1s cast point) from
/// inside the Snowball during its windup (`cd > 13s` at R4 14s), so the in-Snowball cast allowance
/// is not limited to the IMMEDIATE Tag Team.
#[test]
fn snowball_allows_casting_ice_shards_while_inside() {
    let (mut s, [t, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::SNOWBALL, 4), (Ab::ICE_SHARDS, 4)]),
        target_pudge(500),
    );
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.hero(t)
        .try_cast_on(Ab::ICE_SHARDS, arena_east(500))
        .allow_rejected();
    s.advance(300.ms());
    s.observe(t)
        .ability(Ab::ICE_SHARDS)
        .cooldown
        .assert_in(Interval::data(
            "14 s less the 0.3 s since the shards",
            13.6.s()..=14.s(),
        ));
}

#[test]
fn snowball_lotus_does_not_reflect_during_windup() {
    // Unlike Linken's Sphere (blocks on cast), Lotus Orb waits for the Snowball's impact: 0.3s into
    // the windup Tusk is rolling and the Lotus holder is not.
    let (mut s, [t, foe]) = duel(
        me().level(18).learn(Ab::SNOWBALL, 4),
        target_pudge(350)
            .level(18)
            .items(["item_vitality_booster", "item_lotus_orb"]),
    );
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::TUSK_SNOWBALL_MOVEMENT)
        .assert_false();
}

#[test]
fn snowball_auto_launches_after_3s_windup_and_hits_secondary_enemies_along_path() {
    let (mut s, [t, mid_foe, primary]) = arena_passive([
        me().level(10).learn(Ab::SNOWBALL, 4),
        target_pudge(250),
        target_sven(500),
    ]);
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::SNOWBALL, primary)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    // Still winding up at 2.5s (no damage yet); auto-launches at 3.0s and hits both enemies.
    s.advance(2.5.s());
    s.observe(t)
        .has_effect(Ef::TUSK_SNOWBALL_MOVEMENT)
        .assert_true();
    s.observe_damage_since(mark, primary)
        .by_ability(Ab::SNOWBALL)
        .assert_eq(0);

    s.wait_for_damage_on(t, primary, 2.5.s());
    s.wait_effect_end(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    // Both mid_foe and primary take 260 * 0.73 = 189.8 -> 189..=190 and are stunned.
    s.observe_damage_since(mark, mid_foe)
        .total()
        .assert_in(Interval::data("260 * 0.73 = 189.8", 189..=190));
    s.observe_damage_since(mark, primary)
        .by_ability(Ab::SNOWBALL)
        .assert_in(Interval::data("260 * 0.73 = 189.8", 189..=190));
    s.observe(mid_foe).stunned.assert_true();
    s.observe(primary).stunned.assert_true();
}

/// Live Dota 7.42a (build 7029): Linken's Sphere blocks Snowball ON CAST (pops Linken's
/// immediately, Tusk never enters `modifier_tusk_snowball_movement`, Snowball goes on CD, 0 dmg).
#[test]
fn snowball_linkens_blocks_on_cast() {
    let (mut s, [t, mid_foe, primary]) = arena_passive([
        me().level(10).learn(Ab::SNOWBALL, 4),
        target_pudge(250),
        target_sven(500).item("item_sphere"),
    ]);
    let mark = s.checkpoint();
    s.hero(t).cast_on(Ab::SNOWBALL, primary).until_cast();
    s.advance(100.ms());
    s.observe(primary)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "14 s less the 0.1 s since",
            13.8.s()..=14.s(),
        ));
    s.observe(t)
        .has_effect(Ef::TUSK_SNOWBALL_MOVEMENT)
        .assert_false();
    s.observe(t)
        .ability(Ab::SNOWBALL)
        .cooldown
        .assert_in(Interval::data(
            "15 s less the 0.1 s since",
            14.8.s()..=15.s(),
        ));
    s.observe_damage_since(mark, mid_foe).total().assert_eq(0);
    s.observe_damage_since(mark, primary).total().assert_eq(0);
}

#[test]
fn snowball_lotus_reflects_on_impact() {
    // Lotus Orb reflects Snowball on impact back onto Tusk.
    let (mut s, [t, foe]) = duel(
        me().level(18).learn(Ab::SNOWBALL, 4),
        target_pudge(350)
            .level(18)
            .items(["item_vitality_booster", "item_lotus_orb"]),
    );
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.hero(t)
        .cast(Ab::LAUNCH_SNOWBALL)
        .until_effect(foe, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.observe(foe)
        .has_effect(Ef::TUSK_SNOWBALL_MOVEMENT)
        .assert_true();
}

#[test]
fn snowball_bkb_reduced_damage_no_stun_dispels_and_status_resist() {
    // BKB: Snowball deals 40% reduced magical damage (260 * 0.73 * 0.40 = 75.92 -> 75..=76)
    // and does not stun.
    let (mut s, [t, foe]) = duel(
        me().level(10).learn(Ab::SNOWBALL, 4),
        target_pudge(300).item("item_black_king_bar"),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.hero(t).cast(Ab::LAUNCH_SNOWBALL).until_damage_on(foe);
    s.wait_effect_end(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SNOWBALL)
        .assert_in(Interval::data("260 * 0.73 * 0.40 = 75.92", 75..=76));
    s.observe(foe).stunned.assert_false();

    // Basic Dispel does NOT remove Snowball stun; Strong Dispel DOES.
    let (mut s2, [t2, foe2]) = duel(me().level(10).learn(Ab::SNOWBALL, 4), target_pudge(300));
    s2.hero(t2)
        .cast_on(Ab::SNOWBALL, foe2)
        .until_effect(t2, Ef::TUSK_SNOWBALL_MOVEMENT);
    s2.hero(t2).cast(Ab::LAUNCH_SNOWBALL).until_damage_on(foe2);
    s2.wait_effect_end(t2, Ef::TUSK_SNOWBALL_MOVEMENT);
    s2.observe(foe2).stunned.assert_true();
    s2.basic_dispel_debuffs(foe2);
    s2.observe(foe2).stunned.assert_true();
    s2.strong_dispel_debuffs(foe2);
    s2.observe(foe2).stunned.assert_false();

    // Status Resistance (Ursa Enrage 50% + SnY 25% -> 62.5% SR): 1.2s stun shrinks to 0.45s.
    let (mut s3, [t3, ursa]) = duel(
        me().level(10).learn(Ab::SNOWBALL, 4),
        dire(Hero::URSA, 300)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha"),
    );
    s3.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s3.hero(t3)
        .cast_on(Ab::SNOWBALL, ursa)
        .until_effect(t3, Ef::TUSK_SNOWBALL_MOVEMENT);
    s3.hero(t3).cast(Ab::LAUNCH_SNOWBALL).until_damage_on(ursa);
    s3.wait_effect_end(t3, Ef::TUSK_SNOWBALL_MOVEMENT);
    s3.advance(650.ms());
    s3.observe(ursa).stunned.assert_false();
}

#[test]
fn snowball_disabled_by_root_and_leash_and_misses_cyclone_or_far_blink() {
    // Root disables Snowball.
    let (mut s, [t, foe]) = duel(
        me().level(10).learn(Ab::SNOWBALL, 4),
        target_pudge(400).item("item_cyclone"),
    );
    s.hero(t).root_self(2.s());
    s.hero(t)
        .try_cast_on(Ab::SNOWBALL, foe)
        .expect_any_rejected();
    s.wait_status_end(t, Sf::ROOTED);

    // Cyclone on target during Snowball arrival prevents damage and stun.
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.hero(foe).use_item_on("item_cyclone", foe).until_cast();
    let _ = s.hero(t).cast(Ab::LAUNCH_SNOWBALL);
    s.wait_effect_end(t, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SNOWBALL)
        .assert_eq(0);

    // Leash (Slark Pounce) disables Snowball.
    let (mut s2, [t2, slark]) = duel(
        me().level(10).learn(Ab::SNOWBALL, 4),
        dire(Hero::SLARK, 200).level(7).learn(Ab::POUNCE, 4),
    );
    s2.hero(slark)
        .face_toward(t2)
        .cast(Ab::POUNCE)
        .until_effect(t2, Ef::POUNCE_LEASH);
    s2.hero(t2)
        .try_cast_on(Ab::SNOWBALL, slark)
        .expect_any_rejected();

    // Target blinking far away mid-roll causes Snowball to expire at max 3.0s roll duration.
    let (mut s3, [t3, foe3]) = duel(
        me().level(10).learn(Ab::SNOWBALL, 4),
        target_pudge(500).item("item_blink"),
    );
    s3.hero(t3)
        .cast_on(Ab::SNOWBALL, foe3)
        .until_effect(t3, Ef::TUSK_SNOWBALL_MOVEMENT);
    let _ = s3.hero(t3).cast(Ab::LAUNCH_SNOWBALL);
    s3.advance(100.ms());
    s3.hero(foe3)
        .use_item_on("item_blink", arena_offset(-2000, 0))
        .until_cast();
    s3.wait_for_effect_end(t3, Ef::TUSK_SNOWBALL_MOVEMENT, 4.s());
    s3.observe(t3)
        .has_effect(Ef::TUSK_SNOWBALL_MOVEMENT)
        .assert_false();
}

/// [Track 2 / Run #1 C0052, C0142] Tusk Snowball sets `debuff_immune, muted, invulnerable, phased` and NOT `invisible`.
///
/// - Dota `7.42a`: while rolling in Snowball, Tusk is `debuff_immune=true, muted=true, invulnerable=true, phased=true, invisible=false`.
/// - `DotaOSS`: omits `debuff_immune` and `muted`, and sets `invisible=true`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/tusk.rs` + `stats.rs:3653`.
#[test]
fn dotaoss_bug_tusk_snowball_sets_debuff_immune_and_muted_not_invisible() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [tusk, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_tusk"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("tusk_snowball"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(600)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(tusk).cast_on(ab("tusk_snowball"), axe);
    s.advance(0.6.s());

    let obs = s.observe(tusk);
    obs.invulnerable.assert_true();
    obs.debuff_immune.assert_true();
    obs.muted.assert_true();
    obs.invisible.assert_false();
}

/// Out of the ball Tusk goes on to attack whom it was rolled at, his own attacks off or not.
#[test]
fn tusk_attacks_the_snowballs_target_when_he_comes_out() {
    let (mut s, [tusk, pudge]) = arena_passive([
        me().level(18).learn(Ab::SNOWBALL, 4),
        target_pudge(700).item("item_heart"),
    ]);
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(tusk).cast_on(Ab::SNOWBALL, pudge).until_cast();
    s.advance(200.ms());
    s.hero(tusk).cast(Ab::LAUNCH_SNOWBALL);
    s.advance(1.8.s());
    // Control: the ball has hit.
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::SNOWBALL)
        .assert_in(Interval::data("260 * 0.73", 189..=190));
    s.observe_damage_since(mark, pudge)
        .by_attack()
        .assert_in(Interval::data("one hit", 90..=112));
}

#[test]
fn snowball_blocks_casting_drinking_buddies_while_inside() {
    let (mut s, [tusk, ally, foe]) = arena_passive([
        me().level(18).learn(Ab::SNOWBALL, 4).shard(),
        Seat::rad(Hero::LINA).east(-300).passive(),
        target_pudge(600),
    ]);
    s.hero(tusk)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(tusk, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.hero(tusk)
        .try_cast_on(Ab::DRINKING_BUDDIES, ally)
        .allow_rejected();
    s.advance(250.ms());
    s.observe(tusk)
        .ability(Ab::DRINKING_BUDDIES)
        .cooldown
        .assert_eq(0.s());
    s.observe(ally)
        .has_effect(Ef::TUSK_DRINKING_BUDDIES_BUFF)
        .assert_false();
}

#[test]
fn snowball_impact_overrides_queued_move_move_stop_and_hold_orders_matching_live() {
    use dotaoss_proto::{NavTarget, Order};

    // Live Dota 7.42a: Snowball impact unconditionally clears queued/standing Move, Stop, and
    // Hold orders issued during Snowball and attacks the target (or stands at the impact spot if
    // the target dies on impact).
    let retreat = arena_east(-300);

    // 1. Move queued behind Snowball cast (auto-launch): Tusk still stays and attacks Pudge.
    let (mut s1, [t1, p1]) = arena_passive([
        me().level(18).learn(Ab::SNOWBALL, 4),
        target_pudge(600).items(["item_heart"; 2]),
    ]);
    s1.advance(100.ms());
    let m1 = s1.checkpoint();
    s1.hero(t1)
        .cast_on(Ab::SNOWBALL, p1)
        .until_effect(t1, Ef::TUSK_SNOWBALL_MOVEMENT);
    s1.hero(t1).order_queued(Order::Move {
        target: NavTarget::Pos(retreat),
    });
    s1.advance(5.0.s());
    s1.observe_damage_since(m1, p1)
        .by_attack()
        .assert_in(Interval::data(
            "Snowball overrides shift-queued Move and attacks Pudge",
            85..=400,
        ));

    // 2. Move, Stop, and Hold issued during Snowball roll: Tusk still attacks Pudge on impact.
    for kind in ["move", "stop", "hold"] {
        let (mut s2, [t2, p2]) = arena_passive([
            me().level(18).learn(Ab::SNOWBALL, 4),
            target_pudge(600).items(["item_heart"; 2]),
        ]);
        s2.advance(100.ms());
        let m2 = s2.checkpoint();
        s2.hero(t2)
            .cast_on(Ab::SNOWBALL, p2)
            .until_effect(t2, Ef::TUSK_SNOWBALL_MOVEMENT);
        s2.advance(150.ms());
        s2.hero(t2).cast(Ab::LAUNCH_SNOWBALL);
        s2.advance(100.ms());
        match kind {
            "move" => {
                s2.hero(t2).move_to(retreat);
            }
            "stop" => {
                s2.hero(t2).stop();
            }
            _ => {
                s2.hero(t2).hold();
            }
        }
        s2.advance(2.2.s());
        s2.observe_damage_since(m2, p2)
            .by_attack()
            .assert_in(Interval::data(
                "Snowball overrides in-roll order and attacks Pudge",
                85..=400,
            ));
    }

    // 3. Target dies on Snowball impact while two Moves were shift-queued: Tusk stays at impact spot.
    let (mut s3, [t3, p3]) =
        arena_passive([me().level(18).learn(Ab::SNOWBALL, 4), target_pudge(600)]);
    s3.hero(p3).set_vitals(Some(100), None);
    s3.advance(100.ms());
    s3.hero(t3)
        .cast_on(Ab::SNOWBALL, p3)
        .until_effect(t3, Ef::TUSK_SNOWBALL_MOVEMENT);
    s3.advance(150.ms());
    s3.hero(t3).cast(Ab::LAUNCH_SNOWBALL);
    s3.advance(100.ms());
    s3.hero(t3).order_queued(Order::Move {
        target: NavTarget::Pos(retreat),
    });
    s3.hero(t3).order_queued(Order::Move {
        target: NavTarget::Pos(arena_offset(-300, 300)),
    });
    s3.wait_effect_end(t3, Ef::TUSK_SNOWBALL_MOVEMENT);
    let impact_pos = s3.view(t3).pos;
    s3.advance(1.5.s());
    s3.observe(t3).pos.assert_eq(impact_pos);
}

/// A hero of the Radiant that does only what it is ordered to.
fn quiet_rad(hero: HeroId) -> SeatSpec {
    Seat::rad(hero).held().no_auto_attack()
}

/// A hero of the Dire that does only what it is ordered to.
fn quiet_dire(hero: HeroId) -> SeatSpec {
    Seat::dire(hero).held().no_auto_attack()
}

/// The snowball destroys the trees it rolls over.
#[test]
#[ignore = "pv3 RED: the snowball destroys the trees it rolls over (dotaoss leaves them)"]
fn snowball_fells_the_trees_in_its_way() {
    let (mut s, [tusk, foe]) = TestServer::arena([
        quiet_rad(HeroId::TUSK).level(7).learn(Ab::SNOWBALL, 4),
        quiet_dire(HeroId::PUDGE).level(7).east(900),
    ])
    .build();
    s.plant_tree(tusk, arena_east(400));
    s.plant_tree(tusk, arena_offset(550, 60));
    s.advance(100.ms());
    assert_eq!(s.view_of(tusk).planted_trees.len(), 2);
    s.hero(tusk)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(tusk, Ef::TUSK_SNOWBALL_MOVEMENT);
    s.hero(tusk).cast(Ab::LAUNCH_SNOWBALL).until_damage_on(foe);
    assert_eq!(s.view_of(tusk).planted_trees.len(), 0);
}

/// The snowball carries the units Tusk controls, as its tooltip says.
#[test]
#[ignore = "pv3 RED: the snowball carries the units Tusk controls (dotaoss: heroes only)"]
fn snowball_carries_a_creep_tusk_controls() {
    let (mut s, [tusk, foe]) = TestServer::arena([
        quiet_rad(HeroId::TUSK)
            .level(7)
            .learn(Ab::SNOWBALL, 4)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        quiet_dire(HeroId::PUDGE).level(7).east(900),
    ])
    .build();
    let creep = s.spawn_demo_neutral_at(tusk, NeutralKind::CentaurKhan, arena_offset(0, 150));
    s.hero(tusk)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.unit(creep).hold();
    s.advance(100.ms());
    assert_eq!(s.unit_view(creep).team, Team::Radiant, "Tusk controls it");
    s.hero(tusk)
        .cast_on(Ab::SNOWBALL, foe)
        .until_effect(tusk, Ef::TUSK_SNOWBALL_MOVEMENT);
    let _ = s.hero(tusk).attack(creep);
    s.advance(200.ms());
    s.observe(creep)
        .has_effect(Ef::TUSK_SNOWBALL_MOVEMENT)
        .assert_true();
}

/// Allies add to the damage and the stun of the snowball, not to its speed.
#[test]
#[ignore = "pv3 RED: allies inside do not speed the snowball up (live 650 a second with two; dotaoss 750)"]
fn snowball_rolls_no_faster_with_allies_inside() {
    let roll = |riders: usize| {
        let (mut s, [tusk, foe, sven, lina]) = TestServer::arena([
            quiet_rad(HeroId::TUSK).level(7).learn(Ab::SNOWBALL, 4),
            quiet_dire(HeroId::PUDGE).level(7).east(1100),
            quiet_rad(HeroId::SVEN).at(arena_offset(0, 120)),
            quiet_rad(HeroId::LINA).at(arena_offset(0, -120)),
        ])
        .build();
        s.hero(tusk)
            .cast_on(Ab::SNOWBALL, foe)
            .until_effect(tusk, Ef::TUSK_SNOWBALL_MOVEMENT);
        for ally in [sven, lina].into_iter().take(riders) {
            let _ = s.hero(tusk).attack(ally);
            s.advance(100.ms());
            s.observe(ally).invulnerable.assert_true();
        }
        s.hero(tusk).cast(Ab::LAUNCH_SNOWBALL).until_cast();
        let launched = s.game_time();
        s.wait_for_damage_on(tusk, foe, 3.s());
        s.game_time() - launched
    };
    let (alone, full) = (roll(0), roll(2));
    Interval::data("a tick either way", alone - 34.ms()..=alone + 34.ms())
        .assert_contains(full, "the roll with two allies");
}
