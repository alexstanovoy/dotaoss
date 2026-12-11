//! Protocol-only causal E2E tests for Weaver (`npc_dota_hero_weaver`).

use crate::common::*;
use bota_core::QUARTERS_A_PIP;

fn me() -> Seat {
    Seat::rad(Hero::WEAVER)
}

#[test]
fn weaver_l1_stats_and_innate_threads_of_fate() {
    let (mut s, [w, foe]) = arena_facing([me().held(), pudge_at(400).passive()]);
    {
        let st = s.view(w);
        assert_eq!(st.attributes.strength, Fixed::from_int(16));
        assert_eq!(st.attributes.agility, Fixed::from_int(17));
        assert_eq!(st.attributes.intelligence, Fixed::from_int(20));
        assert_eq!(st.max_hp, 520);
        assert_eq!(st.max_mana, 315);
        assert_eq!(st.attack_damage_min, 54);
        assert_eq!(st.attack_damage_max - st.attack_damage_min, 6);
        assert_eq!(st.move_speed, Fixed::from_int(275));
        assert_eq!(st.attack_range, Fixed::from_int(425));
    }

    let base = s.view(w).attack_damage_min;
    s.hero(foe).at(arena_east(900));
    s.advance(1.5.s());
    s.expect_no_effect(foe, Ef::THREADS_OF_FATE_ESTABLISHED);

    // Damaging foe via hero attack starts setup; moving foe beyond 700u cancels it.
    s.hero(foe).at(arena_east(400));
    s.hero(w).attack(foe).until_hit().stop();
    s.advance(0.65.s());
    s.hero(foe).at(arena_east(900));
    s.advance(0.7.s());
    s.expect_no_effect(foe, Ef::THREADS_OF_FATE_ESTABLISHED);

    // Keeping foe within 700u establishes Threads of Fate (+10% damage + periodic slow).
    s.hero(foe).set_pools(100, 100).at(arena_east(400));
    s.hero(w).attack(foe).until_hit();
    s.disarm_all(&[w], 60.s());
    s.wait_effect(foe, Ef::THREADS_OF_FATE_ESTABLISHED);
    s.expect_effect(foe, Ef::SHUKUCHI_SLOW);
    assert_eq!(s.view(w).attack_damage_min, base + base * 10 / 100);

    // Periodic slow re-triggers after 6s cycle.
    s.wait_for_effect_end(foe, Ef::SHUKUCHI_SLOW, 4.s());
    s.wait_for_effect(foe, Ef::SHUKUCHI_SLOW, 7.5.s());
    s.expect_effect(foe, Ef::THREADS_OF_FATE_ESTABLISHED);

    // L10 Left talent (slot 0: +5% Threads damage -> +15%), disabled by Break.
    s.hero(w).level(10);
    let without_talent = s.view(w).attack_damage_min;
    s.hero(w).talent(TalentSlot(0));
    let with_talent = s.view(w).attack_damage_min;
    s.break_passives(w, 2.s());
    let broken_base = s.view(w).attack_damage_min;
    assert_eq!(without_talent, broken_base + broken_base * 10 / 100);
    assert_eq!(with_talent, broken_base + broken_base * 15 / 100);
}

#[test]
fn the_swarm_latches_beetle_reduces_armor_physical_dot_spell_amp_and_destroy() {
    let (mut s, [w, foe]) = duel(me().level(7).learn(Ab::THE_SWARM, 4), pudge_at(300));
    let armor0 = s.view(foe).armor;
    let foe_pos = s.view(foe).pos;
    let dmg = s
        .measure(w, |s| {
            s.hero(w)
                .cast_on(Ab::THE_SWARM, foe_pos)
                .until_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
            s.advance(1.2.s());
        })
        .damaged(foe)
        .by(Ab::THE_SWARM)
        .total();
    assert!(s.view(foe).armor < armor0 && dmg > 0);

    // Only one beetle latches onto the lone host, with 5 pips HP; destroying it removes the debuff.
    let beetles = summons(&s, w, Ab::THE_SWARM);
    assert_eq!(beetles.len(), 1);
    assert_eq!(s.unit_view(beetles[0]).hp, 5 * QUARTERS_A_PIP);
    s.hero(foe).destroy(beetles[0]);
    s.wait_for_effect_end(foe, Ef::WEAVER_SWARM_DEBUFF, 0.5.s());

    // Kaya spell amplification increases The Swarm and Shukuchi damage.
    let (mut sk, [wk, foek]) = duel(
        me().level(7)
            .skills(&[(Ab::THE_SWARM, 4), (Ab::SHUKUCHI, 4)])
            .item(Item::KAYA),
        pudge_at(150),
    );
    let shuk_hits = sk
        .measure(wk, |s| {
            s.hero(wk).cast(Ab::SHUKUCHI).until_cast();
            s.advance(0.6.s());
        })
        .damaged(foek)
        .by(Ab::SHUKUCHI)
        .amounts();
    assert_eq!(shuk_hits, [148]);

    let foek_pos = sk.view(foek).pos;
    let sw_hit = sk
        .measure(wk, |s| {
            s.hero(wk)
                .cast_on(Ab::THE_SWARM, foek_pos)
                .until_effect(foek, Ef::WEAVER_SWARM_DEBUFF);
        })
        .damaged(foek)
        .by(Ab::THE_SWARM)
        .amounts()[0];
    assert!(sw_hit >= 30, "Kaya amplifies Swarm tick, got {sw_hit}");
}

#[test]
fn shukuchi_unslowable_haste_invis_contact_once_shard_mark_and_geminate() {
    let (mut s, [w, foe]) = duel(
        me().level(10)
            .skills(&[
                (Ab::THE_SWARM, 1),
                (Ab::SHUKUCHI, 4),
                (Ab::GEMINATE_ATTACK, 4),
            ])
            .shard(),
        pudge_at(100).item("item_diffusal_blade"),
    );
    s.hero(foe)
        .use_item_on("item_diffusal_blade", w)
        .until_effect(w, Ef::DIFFUSAL_BLADE_SLOW);
    let foe_drop = s.view(foe).pos;
    s.hero(foe).drop_item("item_diffusal_blade", foe_drop);

    let shuk_hits = s
        .measure(w, |s| {
            s.hero(w).cast(Ab::SHUKUCHI).until_cast();
            s.expect_effect(w, Ef::WEAVER_SHUKUCHI);
            assert_eq!(s.view(w).move_speed, Fixed::from_int(550));
            // L10R (+50 Shukuchi MS) raises min MS to 600.
            s.hero(w).talent(TalentSlot(1));
            assert_eq!(s.view(w).move_speed, Fixed::from_int(600));
            s.wait_until(0.6.s(), "Shukuchi invisible", |s| s.view(w).is_invisible());
        })
        .damaged(foe)
        .by(Ab::SHUKUCHI)
        .amounts();
    assert_eq!(shuk_hits, [139]);
    s.expect_effect(foe, Ef::SHUKUCHI_GEMINATE_MARK);

    assert_no_ab_dmg(&mut s, w, foe, Ab::SHUKUCHI, |s| {
        s.advance(0.5.s());
    });

    // Exiting Shukuchi via attack triggers Shard mark strike on nearby creep; Geminate autocast fires bonus attack.
    let (mut s2, [w2, foe2]) = arena_facing([
        me().level(7)
            .skills(&[
                (Ab::THE_SWARM, 1),
                (Ab::SHUKUCHI, 4),
                (Ab::GEMINATE_ATTACK, 4),
            ])
            .shard(),
        pudge_at(300).passive(),
    ]);
    let creep = s2.spawn_demo_melee_creep(w2, Team::Dire, ARENA_WEST + Vec2::from_ints(0, 120));
    if s2.view(w2).ability(Ab::GEMINATE_ATTACK).on {
        s2.hero(w2).toggle_auto(Ab::GEMINATE_ATTACK);
    }
    s2.hero(w2).cast(Ab::SHUKUCHI).until_cast();
    s2.wait_until(0.6.s(), "Shukuchi invis + mark", |s| {
        s.view(w2).is_invisible() && s.unit_view(creep).has_effect(Ef::SHUKUCHI_GEMINATE_MARK)
    });
    let exit_dmg = s2
        .measure(w2, |s| {
            s.hero(w2).attack(foe2).until_hit().stop();
            s.wait_for_no_projectiles(w2, 1.5.s());
        })
        .damaged(creep)
        .total();
    assert!(!s2.view(w2).is_invisible() && exit_dmg > 0);
    s2.expect_no_effect(creep, Ef::SHUKUCHI_GEMINATE_MARK);

    // Geminate autocast ON + Swarmed distant creep: double strike (+65 bonus) + Shard strikes Swarm host.
    let host_at = ARENA_WEST + Vec2::from_ints(900, 10);
    let host = s2.spawn_demo_melee_creep(w2, Team::Dire, host_at);
    s2.unit(host).hold();
    s2.hero(w2)
        .cast_on(Ab::THE_SWARM, host_at)
        .until_effect(host, Ef::WEAVER_SWARM_DEBUFF);
    s2.hero(w2).toggle_auto(Ab::GEMINATE_ATTACK);
    let gem_log = s2.measure(w2, |s| {
        s.hero(w2).attack(foe2);
        s.wait_until(1.s(), "Geminate starts its cooldown", |s| {
            !s.view(w2).ability_ready(Ab::GEMINATE_ATTACK)
        });
        assert_eq!(
            s.view(w2).ability_cooldown_remaining(Ab::GEMINATE_ATTACK),
            3.s()
        );
        s.wait_for_damage_on(w2, foe2, 1.s());
        s.hero(w2).stop();
        s.advance(1.s());
    });
    assert!(gem_log.damaged(foe2).total() > 110);
    assert!(gem_log.damaged(host).total() > 40);
}

#[test]
fn time_lapse_rewinds_pos_hp_mana_dispels_and_scepter_targets_ally() {
    let (mut s, [w, foe, ally]) = arena_passive([
        me().level(6).learn(Ab::TIME_LAPSE, 1),
        pudge_at(500).item("item_diffusal_blade"),
        Seat::rad(Hero::SVEN).east(200),
    ]);

    let (start_pos, start_hp) = (s.view(w).pos, s.view(w).hp);
    s.hero(w).set_pools(100, 60);
    s.advance(1.2.s());
    let start_mana = s.view(w).mana;

    // Move away, wound self, apply slow, wait ~4.2s so t-5s lands inside start plateau.
    s.hero(w).at(east(start_pos, 800)).set_pools(30, 100);
    s.advance(4.2.s());
    s.hero(foe)
        .use_item_on("item_diffusal_blade", w)
        .until_effect(w, Ef::DIFFUSAL_BLADE_SLOW);
    let foe_drop = s.view(foe).pos;
    s.hero(foe).drop_item("item_diffusal_blade", foe_drop);
    s.hero(w).cast(Ab::TIME_LAPSE).until_cast();
    assert_eq!(s.view(w).pos, start_pos);
    assert_eq!(s.view(w).hp, start_hp);
    assert_eq!(s.view(w).mana, start_mana);
    assert!(!s.view(w).is_stunned());

    // Scepter Ally Time Lapse restores ally's 5s-ago HP.
    s.hero(w).scepter().refresh_hero(true, true);
    let ally_hp0 = s.view(ally).hp;
    s.advance(5.s());
    s.hero(ally).set_pools(20, 100);
    s.hero(w).cast_on(Ab::TIME_LAPSE_ALLY, ally).until_cast();
    assert_eq!(s.view(ally).hp, ally_hp0);
}

#[test]
fn time_lapse_rewinds_to_living_history_after_buyback_and_aegis() {
    for aegis in [false, true] {
        let (mut s, [w, foe]) = duel(
            {
                let h = me().level(6).learn(Ab::TIME_LAPSE, 1).gold(3000);
                if aegis { h.item(Item::AEGIS) } else { h }
            },
            pudge_at(1000),
        );
        let before_pos = s.view(w).pos;
        let start = s.game_time();
        s.hero(w).set_pools(50, 100);
        let half = s.view(w).max_hp / 2;
        let regen = s.view(w).hp_regen;
        s.advance(5.1.s());
        s.hero(w).at(east(before_pos, 450));
        s.deal_damage(foe, w, 10_000, Dk::Pure);
        s.wait_death(w);
        let died = s.game_time();
        if aegis {
            s.wait_for_respawn(w, 6.s());
        } else {
            s.hero(w).buyback();
            s.wait_for_respawn(w, 1.s());
        }
        let respawn = s.game_time();
        assert_ne!(s.view(w).pos, before_pos);
        s.hero(w).cast(Ab::TIME_LAPSE).until_cast();
        assert_eq!(s.view(w).pos, before_pos);
        // Time Lapse counts only living time. The 50% snapshot regenerates
        // until the point five living seconds before cast completion.
        let living = bota_e2e::frames(died - start) + bota_e2e::frames(s.game_time() - respawn);
        let at = living - 5 * 30;
        let sampled_hp = half + regen.mul_ratio(at, 30).to_int();
        assert_eq!(s.view(w).hp, sampled_hp, "aegis={aegis}, age={at}");
    }
}

#[test]
fn time_lapse_rewinds_hp_both_directions_under_ice_blast() {
    for (sampled_pct, current_pct) in [(90u8, 45u8), (45u8, 90u8)] {
        let (mut s, [w, aa]) = duel(
            me().level(12).learn(Ab::TIME_LAPSE, 2),
            dire(Hero::ANCIENT_APPARITION, 800)
                .level(6)
                .learn(Ab::ICE_BLAST, 1),
        );
        let w_pos = s.view(w).pos;
        s.hero(aa).cast_on(Ab::ICE_BLAST, w_pos).until_cast();
        s.advance(0.3.s());
        s.hero(aa)
            .cast(Ab::ICE_BLAST_RELEASE)
            .until_effect(w, Ef::ICE_BLAST);

        let before = s.view(w).pos;
        s.hero(w).set_pools(sampled_pct, 100);
        s.advance(5.1.s());
        s.hero(w).at(east(before, 450)).set_pools(current_pct, 100);
        let current_hp = s.view(w).hp;
        s.hero(w).cast(Ab::TIME_LAPSE).until_cast();
        let rewound_hp = s.view(w).hp;
        s.expect_effect(w, Ef::ICE_BLAST);
        assert_eq!(s.view(w).pos, before);
        assert!(
            if sampled_pct > current_pct {
                rewound_hp > current_hp + 200
            } else {
                rewound_hp < current_hp - 200
            },
            "{sampled_pct}%->{current_pct}%: current={current_hp}, rewound={rewound_hp}"
        );
    }
}

#[test]
fn threads_of_fate_lingers_when_an_enemy_dies_during_setup() {
    let (mut s, [weaver, axe]) = arena_of([
        me().level(6).max_abilities().refresh().item("item_dagon"),
        axe_at(140),
    ]);
    s.hero(axe).set_pools(35, 100);
    let base = s.view(weaver).attack_damage;
    let mark = s.checkpoint();
    s.hero(weaver).cast(Ab::SHUKUCHI);
    s.wait_until(0.5.s(), "Shukuchi damages Axe", |s| {
        s.events_for(weaver)
            .since(mark)
            .damaged(axe)
            .by(Ab::SHUKUCHI)
            .any()
    });
    s.expect_no_effect(axe, Ef::THREADS_OF_FATE_ESTABLISHED);
    s.hero(weaver)
        .use_item_on("item_dagon", axe)
        .until_death_of(axe);
    assert!(s.view(weaver).attack_damage > base);
}

/// M8 / heroes-04 WVR-06 & WR-01: Shukuchi caps at 550 MS, and Tailwind grants +35% MS (not +35 flat).
#[test]
fn weaver_shukuchi_capped_at_550_and_windrunner_tailwind_is_percent_not_flat() {
    let (mut s, [weaver, wr, axe]) = TestServer::arena([
        me().level(13)
            .max_abilities()
            .items([Item::TRAVEL_BOOTS, Item::YASHA]),
        Seat::rad(Hero::WINDRUNNER)
            .east(-180)
            .level(13)
            .max_abilities(),
        axe_at(250),
    ])
    .passive()
    .build();

    s.hero(weaver).cast(Ab::SHUKUCHI).until_cast();
    s.wait_status(weaver, Sf::INVISIBLE);
    // Fixed-point arithmetic gives the value exactly.
    assert_fixed_near(
        s.view(weaver).move_speed,
        Fixed::from_int(550),
        Fixed::ZERO,
        "Shukuchi MS caps at 550",
    );

    let wr_ms0 = s.view(wr).move_speed;
    // Fixed-point arithmetic gives the value exactly.
    assert_fixed_near(wr_ms0, Fixed::from_int(285), Fixed::ZERO, "WR base MS");
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, axe)
        .until_effect(wr, Ef::TAILWIND);
    assert!(s.view(wr).move_speed - wr_ms0 >= Fixed::from_int(80));
}
