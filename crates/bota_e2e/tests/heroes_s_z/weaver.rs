//! Protocol-only causal E2E tests for Weaver (`npc_dota_hero_weaver`).

use bota_core::QUARTERS_A_PIP;
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn weaver_l1_stats_and_innate_threads_of_fate() {
    let (mut s, [w, foe]) = TestServer::arena_duel_facing(HeroId::WEAVER, HeroId::PUDGE, 400);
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

    s.disarm_all(&[foe], secs(60.0));
    s.hero(w).hold();
    let base = s.view(w).attack_damage_min;
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(900, 0));
    s.advance(secs(1.5));
    assert!(
        !s.view(foe)
            .has_effect(EffectId::THREADS_OF_FATE_ESTABLISHED)
    );

    // Damaging foe via hero attack starts setup; moving foe beyond 700u cancels it.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(400, 0));
    s.hero(w).attack(foe).until_hit_within(secs(2.0));
    s.hero(w).stop();
    s.advance(secs(0.65));
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(900, 0));
    s.advance(secs(0.7));
    assert!(
        !s.view(foe)
            .has_effect(EffectId::THREADS_OF_FATE_ESTABLISHED)
    );

    // Keeping foe within 700u establishes Threads of Fate (+10% damage + periodic slow).
    s.hero(foe)
        .set_pools(100, 100)
        .at(ARENA_WEST + Vec2::from_ints(400, 0));
    s.hero(w).attack(foe).until_hit_within(secs(2.0));
    s.disarm_all(&[w], secs(60.0));
    s.wait_for_effect(foe, EffectId::THREADS_OF_FATE_ESTABLISHED, secs(2.0));
    assert!(s.view(foe).has_effect(EffectId::SHUKUCHI_SLOW));
    assert_eq!(s.view(w).attack_damage_min, base + base * 10 / 100);

    // Periodic slow re-triggers after 6s cycle.
    s.wait_for_effect_end(foe, EffectId::SHUKUCHI_SLOW, secs(4.0));
    s.wait_for_effect(foe, EffectId::SHUKUCHI_SLOW, secs(7.5));
    assert!(
        s.view(foe)
            .has_effect(EffectId::THREADS_OF_FATE_ESTABLISHED)
    );

    // L10 Left talent (slot 0: +5% Threads damage -> +15%), disabled by Break.
    s.hero(w).level(10);
    let without_talent = s.view(w).attack_damage_min;
    s.hero(w).talent(TalentSlot(0));
    let with_talent = s.view(w).attack_damage_min;
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(w);
    let broken_base = s.view(w).attack_damage_min;
    assert_eq!(without_talent, broken_base + broken_base * 10 / 100);
    assert_eq!(with_talent, broken_base + broken_base * 15 / 100);
}

#[test]
fn the_swarm_latches_beetle_reduces_armor_physical_dot_spell_amp_and_destroy() {
    let (mut s, [w, foe]) = TestServer::arena_duel_facing(HeroId::WEAVER, HeroId::PUDGE, 300);
    s.hero(w).level(7).learn(AbilityId::THE_SWARM, 4);
    s.disarm_all(&[w, foe], secs(30.0));

    let armor0 = s.view(foe).armor;
    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(w)
        .cast_on(AbilityId::THE_SWARM, foe_pos)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(foe, EffectId::WEAVER_SWARM_DEBUFF, secs(2.0));
    s.advance(secs(1.2));

    assert!(s.view(foe).armor < armor0, "Swarm reduces enemy armor");
    assert!(
        s.events_for(w)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::THE_SWARM)
            .total()
            > 0,
        "Swarm deals periodic Physical damage"
    );

    // Only one beetle latches onto the lone host, with 5 pips HP; destroying it removes the debuff.
    let beetles = s.find_units(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::THE_SWARM))
    });
    assert_eq!(beetles.len(), 1, "only one beetle latches per host");
    assert_eq!(s.unit_view(beetles[0]).hp, 5 * QUARTERS_A_PIP);
    s.hero(foe).destroy(beetles[0]);
    s.wait_for_effect_end(foe, EffectId::WEAVER_SWARM_DEBUFF, secs(0.5));

    // Kaya spell amplification increases The Swarm and Shukuchi damage.
    let (mut sk, [wk, foek]) = TestServer::arena_duel_facing(HeroId::WEAVER, HeroId::PUDGE, 150);
    sk.hero(wk)
        .level(7)
        .learn(AbilityId::THE_SWARM, 4)
        .learn(AbilityId::SHUKUCHI, 4)
        .item(ItemId::KAYA);
    sk.disarm_all(&[wk, foek], secs(20.0));
    let mk_shuk = sk.checkpoint();
    sk.hero(wk)
        .cast(AbilityId::SHUKUCHI)
        .until_cast_within(secs(1.0));
    sk.advance(secs(0.6));
    assert_eq!(
        sk.events_for(wk)
            .since(mk_shuk)
            .damaged(foek)
            .by_ability(AbilityId::SHUKUCHI)
            .amounts(),
        vec![148],
        "Kaya amplifies L4 Shukuchi (190 * 1.06 * 0.73 = 148)"
    );
    let foek_pos = sk.view(foek).pos;
    let mk_sw = sk.checkpoint();
    sk.hero(wk)
        .cast_on(AbilityId::THE_SWARM, foek_pos)
        .until_cast_within(secs(1.0));
    sk.wait_for_effect(foek, EffectId::WEAVER_SWARM_DEBUFF, secs(1.5));
    let sw_hit = sk
        .events_for(wk)
        .since(mk_sw)
        .damaged(foek)
        .by_ability(AbilityId::THE_SWARM)
        .amounts()
        .first()
        .copied()
        .expect("Swarm tick hit");
    assert!(sw_hit >= 30, "Kaya amplifies Swarm tick, got {sw_hit}");
}

#[test]
fn shukuchi_unslowable_haste_invis_contact_once_shard_mark_and_geminate() {
    let (mut s, [w, foe]) = TestServer::arena_duel_facing(HeroId::WEAVER, HeroId::PUDGE, 100);
    s.hero(w)
        .level(10)
        .learn(AbilityId::THE_SWARM, 1)
        .learn(AbilityId::SHUKUCHI, 4)
        .learn(AbilityId::GEMINATE_ATTACK, 4)
        .shard();
    s.disarm_all(&[w, foe], secs(30.0));
    s.hero(foe).item("item_diffusal_blade");
    s.hero(foe)
        .use_item_on("item_diffusal_blade", w)
        .until_effect(w, EffectId::DIFFUSAL_BLADE_SLOW);
    // Drop Diffusal Blade so its +10 INT does not alter Pudge's base 27% MR for the 139 dmg check.
    let foe_drop = s.view(foe).pos;
    s.hero(foe).drop_item("item_diffusal_blade", foe_drop);

    let mark = s.checkpoint();
    s.hero(w)
        .cast(AbilityId::SHUKUCHI)
        .until_cast_within(secs(1.0));
    assert!(s.view(w).has_effect(EffectId::WEAVER_SHUKUCHI));
    assert_eq!(s.view(w).move_speed, Fixed::from_int(550));

    // L10R (+50 Shukuchi MS) raises min MS to 600.
    s.hero(w).talent(TalentSlot(1));
    assert_eq!(s.view(w).move_speed, Fixed::from_int(600));

    // Fade time 0.25s -> invisible, deals 139 Magical once, marks foe with Geminate mark.
    s.wait_until(secs(0.6), "Shukuchi invisible", |srv| {
        srv.view(w).is_invisible()
    });
    assert_eq!(
        s.events_for(w)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::SHUKUCHI)
            .amounts(),
        vec![139]
    );
    assert!(s.view(foe).has_effect(EffectId::SHUKUCHI_GEMINATE_MARK));

    let m_repeat = s.checkpoint();
    s.advance(secs(0.5));
    assert_eq!(
        s.events_for(w)
            .since(m_repeat)
            .damaged(foe)
            .by_ability(AbilityId::SHUKUCHI)
            .total(),
        0,
        "Shukuchi damages each enemy only once per cast"
    );

    // Exiting Shukuchi via attack triggers Shard mark strike on nearby creep; Geminate autocast fires bonus attack!
    let (mut s2, [w2, foe2]) = TestServer::arena_duel_facing(HeroId::WEAVER, HeroId::PUDGE, 300);
    s2.hero(w2)
        .level(7)
        .learn(AbilityId::THE_SWARM, 1)
        .learn(AbilityId::SHUKUCHI, 4)
        .learn(AbilityId::GEMINATE_ATTACK, 4)
        .shard();
    s2.disarm_all(&[foe2], secs(30.0));
    let creep = s2.spawn_demo_melee_creep(w2, Team::Dire, ARENA_WEST + Vec2::from_ints(0, 120));
    // Turn Geminate autocast OFF first so only Shukuchi mark fires on exit.
    if s2.view(w2).ability(AbilityId::GEMINATE_ATTACK).on {
        s2.hero(w2).toggle_auto(AbilityId::GEMINATE_ATTACK);
    }
    s2.hero(w2)
        .cast(AbilityId::SHUKUCHI)
        .until_cast_within(secs(1.0));
    s2.wait_until(secs(0.6), "Shukuchi invis + mark", |srv| {
        srv.view(w2).is_invisible()
            && srv
                .unit_view(creep)
                .has_effect(EffectId::SHUKUCHI_GEMINATE_MARK)
    });
    let m_exit = s2.checkpoint();
    s2.hero(w2).attack(foe2).until_hit_within(secs(2.0));
    s2.hero(w2).stop();
    s2.wait_for_no_projectiles(w2, secs(1.5));
    assert!(!s2.view(w2).is_invisible());
    assert!(
        !s2.unit_view(creep)
            .has_effect(EffectId::SHUKUCHI_GEMINATE_MARK)
    );
    assert!(
        s2.events_for(w2)
            .since(m_exit)
            .damaged_unit(creep.id())
            .total()
            > 0,
        "exiting Shukuchi fires Geminate strike on marked creep"
    );

    // Turn Geminate autocast ON + latch Swarm beetle onto a distant creep (within 1200 of target):
    // attacking foe2 triggers Geminate Attack (3s CD, bonus damage) AND strikes the Swarmed host!
    let host_at = ARENA_WEST + Vec2::from_ints(900, 10);
    let host = s2.spawn_demo_melee_creep(w2, Team::Dire, host_at);
    s2.unit(host).hold();
    s2.hero(w2)
        .cast_on(AbilityId::THE_SWARM, host_at)
        .until_cast_within(secs(1.0));
    s2.wait_for_unit_effect(host, EffectId::WEAVER_SWARM_DEBUFF, secs(3.0));
    s2.hero(w2).toggle_auto(AbilityId::GEMINATE_ATTACK);
    let m_gem = s2.checkpoint();
    s2.hero(w2).attack(foe2).until_hit_within(secs(2.0));
    s2.hero(w2).stop();
    s2.advance(secs(1.0));
    let cd = s2
        .view(w2)
        .ability_cooldown_remaining(AbilityId::GEMINATE_ATTACK);
    assert!(
        cd >= secs(1.5) && cd <= secs(3.1),
        "L4 Geminate Attack goes on 3s cooldown, got {cd:?}"
    );
    assert!(
        s2.events_for(w2).since(m_gem).damaged(foe2).total() > 110,
        "Geminate Attack fires double strike with +65 bonus damage"
    );
    assert!(
        s2.events_for(w2)
            .since(m_gem)
            .damaged_unit(host.id())
            .total()
            > 40,
        "Shard Geminate strikes Swarm host near attack target"
    );
}

#[test]
fn time_lapse_rewinds_pos_hp_mana_dispels_scepter_ally_buyback_aegis_and_ice_blast() {
    // 1. Rewinds position, HP, mana, Strong-Dispels debuffs, and Scepter targets ally.
    let (mut s, [w, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::WEAVER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::TIME_LAPSE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[w, foe, ally], secs(60.0));

    let start_pos = s.view(w).pos;
    let start_hp = s.view(w).hp;
    s.hero(w).set_pools(100, 60);
    s.advance(secs(1.2));
    let start_mana = s.view(w).mana;

    // Move away, wound self, apply slow, wait ~4.2s so t-5s lands inside the start plateau.
    s.hero(w)
        .at(start_pos + Vec2::from_ints(800, 0))
        .set_pools(30, 100);
    s.advance(secs(4.2));
    s.hero(foe).item("item_diffusal_blade");
    s.hero(foe)
        .use_item_on("item_diffusal_blade", w)
        .until_effect(w, EffectId::DIFFUSAL_BLADE_SLOW);
    // Drop Diffusal Blade so its +10 INT does not alter Pudge's base 27% MR for the 139 dmg check.
    let foe_drop = s.view(foe).pos;
    s.hero(foe).drop_item("item_diffusal_blade", foe_drop);
    s.hero(w)
        .cast(AbilityId::TIME_LAPSE)
        .until_cast_within(secs(1.0));
    assert_eq!(s.view(w).pos, start_pos);
    assert!((s.view(w).hp - start_hp).abs() < 10);
    assert!((s.view(w).mana - start_mana).abs() < 15);
    assert!(!s.view(w).is_stunned());

    // Scepter Ally Time Lapse restores ally's 5s-ago HP.
    s.hero(w).scepter().refresh_hero(true, true);
    let ally_hp0 = s.view(ally).hp;
    s.advance(secs(5.0));
    s.hero(ally).set_pools(20, 100);
    s.hero(w)
        .cast_on(AbilityId::TIME_LAPSE_ALLY, ally)
        .until_cast_within(secs(1.0));
    assert!((s.view(ally).hp - ally_hp0).abs() < 10);

    // 2. Rewinds to living history after Buyback AND after Aegis reincarnation.
    for aegis in [false, true] {
        let (mut sl, [wl, foel]) =
            TestServer::arena_duel_facing(HeroId::WEAVER, HeroId::PUDGE, 1000);
        sl.hero(wl)
            .level(6)
            .learn(AbilityId::TIME_LAPSE, 1)
            .add_gold(3000);
        if aegis {
            sl.hero(wl).item(ItemId::AEGIS);
        }
        sl.disarm_all(&[wl, foel], secs(30.0));
        let before_pos = sl.view(wl).pos;
        sl.hero(wl).set_pools(50, 100);
        let sampled_hp = sl.view(wl).hp;
        sl.advance(secs(5.1));
        sl.hero(wl).at(before_pos + Vec2::from_ints(450, 0));
        sl.deal_damage(foel, wl, 10_000, DamageKind::Pure);
        sl.wait_for_death(wl, secs(1.0));
        if aegis {
            sl.wait_for_respawn(wl, secs(6.0));
        } else {
            sl.hero(wl).buyback();
            sl.wait_for_respawn(wl, secs(1.0));
        }
        assert_ne!(sl.view(wl).pos, before_pos);
        sl.hero(wl)
            .cast(AbilityId::TIME_LAPSE)
            .until_cast_within(secs(1.0));
        assert_eq!(sl.view(wl).pos, before_pos);
        assert!(
            (sl.view(wl).hp - sampled_hp).abs() < 25,
            "Time Lapse after buyback/aegis (aegis={aegis}): expected ~{sampled_hp}, got {}",
            sl.view(wl).hp
        );
    }

    // 3. Rewinds health in BOTH directions (up AND down) even under Ancient Apparition Ice Blast!
    for (sampled_pct, current_pct) in [(90u8, 45u8), (45u8, 90u8)] {
        let (mut si, [wi, aa]) =
            TestServer::arena_duel_facing(HeroId::WEAVER, HeroId::ANCIENT_APPARITION, 800);
        si.hero(wi).level(12).learn(AbilityId::TIME_LAPSE, 2);
        si.hero(aa).level(6).learn(AbilityId::ICE_BLAST, 1);
        si.disarm_all(&[wi, aa], secs(30.0));

        // Hit Weaver with real Ice Blast.
        let wi_pos = si.view(wi).pos;
        si.hero(aa)
            .cast_on(AbilityId::ICE_BLAST, wi_pos)
            .until_cast_within(secs(1.0));
        si.advance(secs(0.3));
        si.hero(aa)
            .cast(AbilityId::ICE_BLAST_RELEASE)
            .until_cast_within(secs(1.0));
        si.wait_for_effect(wi, EffectId::ICE_BLAST, secs(3.0));

        let before = si.view(wi).pos;
        si.hero(wi).set_pools(sampled_pct, 100);
        let sampled_hp = si.view(wi).hp;
        si.advance(secs(5.1));
        si.hero(wi)
            .at(before + Vec2::from_ints(450, 0))
            .set_pools(current_pct, 100);
        let current_hp = si.view(wi).hp;
        si.hero(wi)
            .cast(AbilityId::TIME_LAPSE)
            .until_cast_within(secs(1.0));
        let rewound_hp = si.view(wi).hp;
        assert!(si.view(wi).has_effect(EffectId::ICE_BLAST));
        assert_eq!(si.view(wi).pos, before);
        assert!(
            if sampled_pct > current_pct {
                rewound_hp > current_hp + 200
            } else {
                rewound_hp < current_hp - 200
            },
            "Time Lapse must rewind HP both ways under Ice Blast ({sampled_pct}%->{current_pct}%: sampled={sampled_hp}, current={current_hp}, rewound={rewound_hp})"
        );
    }
}

#[test]
fn threads_of_fate_lingers_when_an_enemy_dies_during_setup() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [weaver, axe]) = TestServer::arena_duel_at(HeroId::WEAVER, HeroId::AXE, 140);
    s.hero(weaver)
        .level(6)
        .max_abilities()
        .refresh()
        .item("item_dagon");
    s.hero(axe).set_pools(35, 100);
    let base = s.view(weaver).attack_damage;
    let mark = s.checkpoint();
    s.hero(weaver).cast(AbilityId::SHUKUCHI);
    s.wait_until(secs(0.5), "Shukuchi damages Axe", |s| {
        s.events_for(weaver)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::SHUKUCHI))
            .any()
    });
    assert!(
        !s.view(axe)
            .has_effect(EffectId::THREADS_OF_FATE_ESTABLISHED)
    );
    s.hero(weaver)
        .use_item_on("item_dagon", axe)
        .until_death_of(axe);
    assert!(s.view(weaver).attack_damage > base);
}

/// M8 / heroes-04 WVR-06 & WR-01: Weaver's Shukuchi stays capped at 550 MS (not uncapped),
/// and Windranger's Tailwind grants +35% MS (not +35 flat).
#[test]
fn weaver_shukuchi_capped_at_550_and_windrunner_tailwind_is_percent_not_flat() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::assert_fixed_near;

    let (mut s, [weaver, wr, axe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER)
            .level(13)
            .max_abilities()
            .items([ItemId::TRAVEL_BOOTS, ItemId::YASHA]),
        Seat::rad(HeroId::WINDRUNNER)
            .east(-180)
            .level(13)
            .max_abilities(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();

    s.hero(weaver).cast(AbilityId::SHUKUCHI).until_cast();
    s.wait_status(weaver, StatusFlags::INVISIBLE);
    assert_fixed_near(
        s.view(weaver).move_speed,
        Fixed::from_int(550),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Shukuchi MS must cap at 550",
    );

    let wr_ms_before = s.view(wr).move_speed;
    assert_fixed_near(
        wr_ms_before,
        Fixed::from_int(285),
        Fixed::from_ratio(1, 1000),
        "setup: Windranger base movement speed",
    );
    s.hero(wr)
        .cast_on(AbilityId::SHACKLESHOT, axe)
        .until_effect(wr, EffectId::TAILWIND);
    let wr_gain = s.view(wr).move_speed - wr_ms_before;
    assert!(
        wr_gain >= Fixed::from_int(80),
        "Dota 7.42a: Tailwind must grant +35% (not +35 flat); got wr_gain={wr_gain:?}"
    );
}
