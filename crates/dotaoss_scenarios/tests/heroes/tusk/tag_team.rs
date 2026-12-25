//! Tag Team (E) rank sweep, aura radius/duration, L10R talent, allied heroes vs summons, slow, BKB, and dispels.

use super::*;
use dotaoss_proto::fixed;
use dotaoss_testkit::Interval;

#[test]
fn tag_team_rank_sweep_bonus_physical_damage_mana_cooldown_and_l10_duration() {
    // Ranks 1..4: bonus physical damage 25/50/75/100 (folded into attack hit in Dota 7.42a),
    // mana 70, CD 24/21/18/15s (IMMEDIATE), duration 6s (+2s L10R -> 8s).
    // L11 Tusk: STR = 62 -> atk = 91..95, max_mana = 507.
    // On 2-armor melee creep (* 1/1.12 = 0.89286):
    // R1 (+25): (91..95 + 25) * 0.89286 = 103..108
    // R2 (+50): (91..95 + 50) * 0.89286 = 125..130
    // R3 (+75): (91..95 + 75) * 0.89286 = 148..152
    // R4 (+100): (91..95 + 100) * 0.89286 = 170..175
    let (mut s, [t, foe]) = duel(me().level(11), target_pudge(1500));
    let creep = s.spawn_demo_melee_creep(t, Team::Dire, arena_east(120));
    s.advance(33.ms());

    for (expected_cd, lo, hi) in [
        (24.s(), 103, 108),
        (21.s(), 125, 130),
        (18.s(), 148, 153),
        (15.s(), 170, 175),
    ] {
        s.hero(t).learn(Ab::TAG_TEAM, 1).refresh();
        s.set_hp(creep, 550);
        s.hero(t)
            .cast(Ab::TAG_TEAM)
            .until_effect(creep, Ef::TUSK_TAG_TEAM);
        s.observe(t).mana.assert_eq(507 - 70);
        s.observe(t)
            .ability(Ab::TAG_TEAM)
            .cooldown
            .assert_in(Interval::data(
                "IMMEDIATE Tag Team CD (0..=0.15s elapsed)",
                (expected_cd - 150.ms())..=expected_cd,
            ));
        let mark = s.checkpoint();
        s.hero(t).attack(creep).until_hit().stop();
        s.observe_damage_since(mark, creep)
            .total()
            .assert_in(Interval::data(
                "(91..95 + bonus) * 1/1.12 (2 armor)",
                lo..=hi,
            ));
    }

    // Base duration = 6s (expired by 6.5s); L10R (`special_bonus_unique_tusk_3`) extends to 8s.
    s.hero(foe).at(arena_east(200));
    s.hero(t).refresh();
    s.hero(t)
        .cast(Ab::TAG_TEAM)
        .until_effect(foe, Ef::TUSK_TAG_TEAM);
    s.advance(6.5.s());
    s.observe(foe).has_effect(Ef::TUSK_TAG_TEAM).assert_false();

    s.hero(t).talent("special_bonus_unique_tusk_3").refresh();
    s.hero(t)
        .cast(Ab::TAG_TEAM)
        .until_effect(foe, Ef::TUSK_TAG_TEAM);
    s.advance(6.8.s());
    s.observe(foe).has_effect(Ef::TUSK_TAG_TEAM).assert_true();
    s.advance(1.8.s());
    s.observe(foe).has_effect(Ef::TUSK_TAG_TEAM).assert_false();
}

#[test]
fn tag_team_aura_radius_aoe_bonus_drops_on_distance_and_death() {
    // 350 radius aura: active at 250, absent at 380, present at 380 with Gleipnir (+60 -> 410),
    // drops when Tusk moves away or dies.
    let (mut s, [t, near_foe, far_foe]) = arena_passive([
        me().level(10).learn(Ab::TAG_TEAM, 4),
        target_pudge(250),
        target_sven(380),
    ]);
    s.hero(t)
        .cast(Ab::TAG_TEAM)
        .until_effect(near_foe, Ef::TUSK_TAG_TEAM);
    s.advance(150.ms());
    s.observe(near_foe)
        .has_effect(Ef::TUSK_TAG_TEAM)
        .assert_true();
    s.observe(far_foe)
        .has_effect(Ef::TUSK_TAG_TEAM)
        .assert_false();

    // Moving Tusk away drops the aura from near_foe.
    s.hero(t).at(dotaoss_testkit::arena_offset(-700, 200));
    s.wait_for_effect_end(near_foe, Ef::TUSK_TAG_TEAM, 1.5.s());
    s.observe(near_foe)
        .has_effect(Ef::TUSK_TAG_TEAM)
        .assert_false();

    // Gleipnir widens a fresh Tag Team aura radius from 350 to 410, covering far_foe at 380u,
    // and Tusk dying drops the aura.
    let (mut s2, [t2, far_foe2]) = duel(
        me().level(10).learn(Ab::TAG_TEAM, 4).item("item_gungir"),
        target_sven(380),
    );
    s2.hero(t2)
        .cast(Ab::TAG_TEAM)
        .until_effect(far_foe2, Ef::TUSK_TAG_TEAM);
    s2.observe(far_foe2)
        .has_effect(Ef::TUSK_TAG_TEAM)
        .assert_true();

    s2.kill_credited(far_foe2, t2);
    s2.wait_for_effect_end(far_foe2, Ef::TUSK_TAG_TEAM, 1.5.s());
    s2.observe(far_foe2)
        .has_effect(Ef::TUSK_TAG_TEAM)
        .assert_false();
}

#[test]
fn tag_team_slow_75_pct_basic_dispel_and_undispellable_aura() {
    // 75% MS slow for 0.5s: Sven (325 MS -> floor 100 MS). Basic Dispel removes the slow
    // (`modifier_tusk_tag_team_slow`), while `modifier_tusk_tag_team` aura persists.
    let (mut s, [t, foe]) = duel(me().level(10).learn(Ab::TAG_TEAM, 4), target_sven(120));
    s.hero(t)
        .cast(Ab::TAG_TEAM)
        .until_effect(foe, Ef::TUSK_TAG_TEAM);
    s.hero(t).attack(foe).until_hit().stop();
    s.observe(foe)
        .has_effect(Ef::TUSK_TAG_TEAM_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fixed!(100));

    s.basic_dispel_debuffs(foe);
    s.observe(foe)
        .has_effect(Ef::TUSK_TAG_TEAM_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(325));
    s.observe(foe).has_effect(Ef::TUSK_TAG_TEAM).assert_true();

    // Without dispel, slow expires naturally after 0.5s.
    s.hero(t).attack(foe).until_hit().stop();
    s.observe(foe)
        .has_effect(Ef::TUSK_TAG_TEAM_SLOW)
        .assert_true();
    s.advance(700.ms());
    s.observe(foe)
        .has_effect(Ef::TUSK_TAG_TEAM_SLOW)
        .assert_false();
}

#[test]
fn tag_team_procs_for_allied_heroes_and_not_allied_lycan_wolves() {
    // Allied hero (L1 Sven, atk 61..63) procs Tag Team R4 (+100) on L1 Lina (ranged, 3.5 armor -> *0.8264):
    // (61..65 + 100) * 0.8264 = 133..137 (vs ~51 without Tag Team) + slow.
    let (mut s, [t, ally, lina]) = arena_passive([
        me().level(10).learn(Ab::TAG_TEAM, 4),
        Seat::rad(Hero::SVEN).east(220).passive(),
        dire(Hero::LINA, 130),
    ]);
    s.hero(t)
        .cast(Ab::TAG_TEAM)
        .until_effect(lina, Ef::TUSK_TAG_TEAM);
    let mark = s.checkpoint();
    s.hero(ally).attack(lina).until_hit().stop();
    s.observe_damage_since(mark, lina)
        .total()
        .assert_in(Interval::data(
            "(61..65 + 100) * 0.8264 (3.5 armor)",
            132..=139,
        ));
    s.observe(lina)
        .has_effect(Ef::TUSK_TAG_TEAM_SLOW)
        .assert_true();

    // Allied Lycan summoned wolf does NOT proc Tag Team bonus damage (plain L1 wolf <= 50 dmg, not >100).
    let (mut s2, [t2, lycan, lina2]) = arena_passive([
        me().level(10).learn(Ab::TAG_TEAM, 4),
        Seat::rad(Hero::LYCAN)
            .east(220)
            .learn(Ab::SUMMON_WOLVES, 1)
            .passive(),
        dire(Hero::LINA, 130),
    ]);
    s2.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf = s2.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf1", 0);
    s2.hero(t2)
        .cast(Ab::TAG_TEAM)
        .until_effect(lina2, Ef::TUSK_TAG_TEAM);
    let mark_w = s2.checkpoint();
    s2.unit(wolf).attack(lina2).until_hit().stop();
    s2.observe_damage_since(mark_w, lina2)
        .total()
        .assert_in(Interval::data(
            "plain L1 Lycan wolf hit without +100 Tag Team",
            15..=50,
        ));
}

/// Live Dota 7.42a (build 7029): Tag Team's `+100` bonus physical damage pierces BKB (7.33+ Debuff
/// Immunity does not block physical damage: L12 Tusk + R4 Tag Team deals `(96 + 100) * 0.8264 = 162..163`
/// to BKB L1 Lina while the 75% move slow is suppressed, `ms == 290`). `dotaoss` checks
/// `blocks_instant_effect(v, false)` (`systems/tusk.rs:511, 938`), blocking the bonus physical damage
/// (`~79` total). Same root cause as `tag_team_aura_debuff_reaches_bkb_enemy`: the aura must mark
/// debuff-immune enemies.
#[test]
fn tag_team_bonus_physical_damage_pierces_bkb_while_slow_is_blocked() {
    let (mut s, [t, lina]) = duel(
        me().level(12).learn(Ab::TAG_TEAM, 4),
        dire(Hero::LINA, 130).item("item_black_king_bar"),
    );
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.hero(t).cast(Ab::TAG_TEAM).until_cast();
    let mark_bkb = s.checkpoint();
    s.hero(t).attack(lina).until_hit().stop();
    s.observe_damage_since(mark_bkb, lina)
        .total()
        .assert_in(Interval::data(
            "(94..98 + 100) * 0.8264 (3.5 armor) through BKB",
            158..=168,
        ));
    s.observe(lina).move_speed.assert_eq(fixed!(290));
}

/// Live Dota 7.42a (build 7029): the Tag Team aura lays `modifier_tusk_tag_team` on a BKB'd enemy
/// inside its radius (only the 75% slow is blocked). `dotaoss` skips debuff-immune enemies when
/// laying the aura (`systems/tusk.rs:938`, `blocks_instant_effect`).
#[test]
fn tag_team_aura_debuff_reaches_bkb_enemy() {
    let (mut s, [t, lina]) = duel(
        me().level(12).learn(Ab::TAG_TEAM, 4),
        dire(Hero::LINA, 130).item("item_black_king_bar"),
    );
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.hero(t).cast(Ab::TAG_TEAM).until_cast();
    s.advance(300.ms());
    s.observe(lina).has_effect(Ef::TUSK_TAG_TEAM).assert_true();
}

/// Live Dota 7.42a (build 7029): Tag Team's `+100` joins the attack's damage BEFORE the critical
/// strike, so Walrus PUNCH! R3 multiplies it: L18 Tusk on L1 Lina (3.5 armor, `* 0.82645`) deals
/// `(118..122 + 120 + 100) * 3 * 0.82645 = 838..848` (Dota reports `848`). `dotaoss` lands the bonus
/// as a separate uncritted hit (`systems/tusk.rs:536`, `on_attack_landed_tag_team`):
/// `((118..122 + 120) * 3 + 100) * 0.82645 = 673..683`.
#[test]
fn tag_team_bonus_damage_is_multiplied_by_walrus_punch_crit() {
    let (mut s, [t, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::WALRUS_PUNCH, 3), (Ab::TAG_TEAM, 4)]),
        dire(Hero::LINA, 120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    s.hero(t)
        .cast(Ab::TAG_TEAM)
        .until_effect(foe, Ef::TUSK_TAG_TEAM);
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::WALRUS_PUNCH, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR)
        .stop();
    s.observe_damage_since(mark, foe)
        .total()
        .assert_in(Interval::data(
            "(118..122 + 120 + 100) * 3 * 0.82645 = 838..848",
            837..=849,
        ));
}

#[test]
fn tag_team_negative_controls_and_octarine_cdr() {
    let (mut s, [t, _foe]) = duel(
        me().level(11)
            .learn(Ab::TAG_TEAM, 4)
            .item("item_octarine_core"),
        target_pudge(500),
    );
    s.hero(t).control(t, ControlKind::Silence, 1.5.s());
    s.observe(t).silenced.assert_true();
    s.hero(t).try_cast(Ab::TAG_TEAM).allow_rejected();
    s.advance(150.ms());
    s.observe(t).ability(Ab::TAG_TEAM).cooldown.assert_eq(0.s());
    s.wait_status_end(t, Sf::SILENCED);

    s.set_mana(t, 50);
    s.hero(t).try_cast(Ab::TAG_TEAM).expect_any_rejected();

    // Octarine Core (-20% CDR): 15 * 0.8 = 12.0s.
    s.hero(t).refresh();
    s.hero(t).cast(Ab::TAG_TEAM).until_cast();
    s.observe(t)
        .ability(Ab::TAG_TEAM)
        .cooldown
        .assert_in(Interval::data(
            "15 * 0.8 = 12.0s (IMMEDIATE)",
            11850.ms()..=12010.ms(),
        ));
}

#[test]
#[ignore = "pv3 RED: Tag Team aura refreshes for 2 ticks (0.067s) instead of live 0.50s linger (live 7029 modifier_tusk_tag_team=true at +0.30s outside 350u, dotaoss false)"]
fn tag_team_aura_lingers_half_a_second_after_leaving_radius() {
    let (mut s, [tusk, foe]) = duel(me().level(10).learn(Ab::TAG_TEAM, 4), target_pudge(200));
    s.hero(tusk)
        .cast(Ab::TAG_TEAM)
        .until_effect(foe, Ef::TUSK_TAG_TEAM);

    // Control: active inside 350u radius in both engines.
    s.observe(foe).has_effect(Ef::TUSK_TAG_TEAM).assert_true();

    // Move Pudge outside the 350u aura; live lingers 0.50s (still present at +0.30s, gone by +0.75s).
    s.hero(foe).at(arena_east(1200));
    s.advance(300.ms());
    s.observe(foe).has_effect(Ef::TUSK_TAG_TEAM).assert_true();

    // Control: expired past the 0.50s linger window in both engines.
    s.advance(450.ms());
    s.observe(foe).has_effect(Ef::TUSK_TAG_TEAM).assert_false();
}

#[test]
fn tag_team_bonus_damage_does_not_proc_on_allied_lane_creep_attacks() {
    // Allied Radiant melee creep (19..23 Basic attack vs Hero armor 0.75x) hitting L1 Lina
    // (3.5 armor -> 0.82645x, ranged so 0 innate melee block) does NOT receive Tag Team's +100:
    // both bare and under Tag Team R4 deal (19..23) * 0.75 * 0.82645 = 11.8..14.3 -> 11..=16.
    let (mut s, [tusk, lina]) = duel(
        me().level(10).learn(Ab::TAG_TEAM, 4),
        dire(Hero::LINA, 160).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    let creep = s.spawn_demo_melee_creep(tusk, Team::Radiant, arena_east(80));
    s.advance(66.ms());

    let m_ctrl = s.checkpoint();
    s.unit(creep).attack(lina).until_damage_on(lina).stop();
    s.observe_damage_since(m_ctrl, lina)
        .by_attack()
        .assert_in(Interval::data(
            "plain allied melee creep hit without Tag Team",
            11..=16,
        ));

    s.advance(1.2.s());
    s.hero(tusk)
        .cast(Ab::TAG_TEAM)
        .until_effect(lina, Ef::TUSK_TAG_TEAM);
    let m_tt = s.checkpoint();
    s.unit(creep).attack(lina).until_damage_on(lina).stop();
    s.observe_damage_since(m_tt, lina)
        .by_attack()
        .assert_in(Interval::data(
            "allied melee creep hit under Tag Team still deals plain creep damage (11..=16)",
            11..=16,
        ));
}
