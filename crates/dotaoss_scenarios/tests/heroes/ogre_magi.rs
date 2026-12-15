//! Ogre Magi (`npc_dota_hero_ogre_magi`) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot,
};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{arena, assert_no_dmg_by, draft_arena, fx, passive_arena};

fn ogre() -> Seat {
    Seat::rad(HeroId::OGRE_MAGI)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

#[test]
fn ogre_magi_base_stats_dumb_luck_innate_and_ad_ready() {
    let (mut s, [ogre, _]) = TestServer::arena_duel(HeroId::OGRE_MAGI, HeroId::PUDGE);
    let st = s.view(ogre);
    assert_eq!(
        (
            st.attributes.strength,
            st.attributes.agility,
            st.attributes.intelligence,
            st.move_speed,
            st.max_mana,
        ),
        (fx(26), fx(14), Fixed::ZERO, fx(295), 276) // 7.42a L1 mana: 120 + 26*6 = 276
    );

    // INT items do not raise Intelligence or max mana under Dumb Luck; STR items add +6/STR.
    s.hero(ogre).item(ItemId::STAFF_OF_WIZARDRY);
    assert_eq!(
        (s.view(ogre).attributes.intelligence, s.view(ogre).max_mana),
        (Fixed::ZERO, 276)
    );
    s.hero(ogre).item(ItemId::OGRE_AXE);
    assert_eq!(s.view(ogre).max_mana, 336);

    // L10 Dumb Luck talent raises mana per STR from 6 to 9.
    s.hero(ogre).level(10);
    let mp0 = s.view(ogre).max_mana;
    s.hero(ogre)
        .talent("special_bonus_unique_ogre_magi_dumb_luck_mana");
    assert!(s.view(ogre).max_mana > mp0);

    // Ability Draft: Ogre body drafting foreign spells retains Dumb Luck (0 INT).
    let (s_ad, [ad_ogre, _]) = draft_arena(
        [
            (
                [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
            (
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ],
        [
            Seat::rad(HeroId::OGRE_MAGI).east(0),
            Seat::dire(HeroId::LION).east(300),
        ],
    );
    assert_eq!(
        (
            s_ad.view(ad_ogre).attributes.intelligence,
            s_ad.view(ad_ogre).max_mana
        ),
        (Fixed::ZERO, 276)
    );
}

#[test]
fn ogre_magi_fireblast_unrefined_scepter_bkb_and_linkens() {
    let (mut s, [ogre, foe]) = arena([
        ogre().level(15).learn(Ab::FIREBLAST, 4),
        pudge(350)
            .level(15)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ]);

    // L4 Fireblast deals 250 Magical damage and stuns.
    let hp0 = s.view(foe).hp;
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_cast();
    assert!(s.view(foe).hp < hp0);
    s.expect_status(foe, StatusFlags::STUNNED);

    // BKB: 7.42a Fireblast magical damage hits (mitigated), stun is blocked.
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(ogre).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let hp_bkb = s.view(foe).hp;
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_cast();
    assert!(s.view(foe).hp < hp_bkb);
    s.expect_no_status(foe, StatusFlags::STUNNED);

    // Scepter Unrefined Fireblast: costs 35% of current mana, damages and stuns.
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(ogre).scepter().set_pools(100, 50);
    let (mana0, hp_unr) = (s.view(ogre).mana, s.view(foe).hp);
    s.hero(ogre)
        .cast_on(Ab::UNREFINED_FIREBLAST, foe)
        .until_cast();
    assert_eq!(mana0 - s.view(ogre).mana, mana0 * 35 / 100);
    assert!(s.view(foe).hp < hp_unr);
    s.expect_status(foe, StatusFlags::STUNNED);
}

#[test]
fn ogre_magi_ignite_secondary_target_and_duration_extension() {
    let (mut s, [ogre, foe, foe2]) = arena([
        ogre().level(10).learn(Ab::IGNITE, 4),
        pudge(350),
        Seat::dire(HeroId::SVEN).offset(450, 150),
    ]);
    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_hit();
    s.wait_effect(foe, Ef::OGRE_IGNITE);
    s.wait_effect(foe2, Ef::OGRE_IGNITE);

    let left0 = s.view(foe).effect_remaining(Ef::OGRE_IGNITE).unwrap();
    s.hero(ogre).refresh().cast_on(Ab::IGNITE, foe).until_hit();
    assert!(s.view(foe).effect_remaining(Ef::OGRE_IGNITE).unwrap() > left0);
}

#[test]
fn ogre_magi_bloodlust_friendly_only_self_bonus_and_ally_bonus() {
    let (mut s, [ogre, ally, foe]) = arena([
        ogre().level(10).learn(Ab::BLOODLUST, 4),
        Seat::rad(HeroId::SVEN).east(100),
        pudge(300),
    ]);
    s.hero(ogre)
        .try_cast_on(Ab::BLOODLUST, foe)
        .expect_any_rejected();

    let (as_self0, as_ally0) = (s.view(ogre).attack_speed, s.view(ally).attack_speed);
    s.hero(ogre).cast_on(Ab::BLOODLUST, ogre).until_cast();
    s.expect_effect(ogre, Ef::BLOODLUST);
    assert_eq!(s.view(ogre).attack_speed, as_self0 + 100);

    s.hero(ogre)
        .refresh()
        .cast_on(Ab::BLOODLUST, ally)
        .until_cast();
    s.expect_effect(ally, Ef::BLOODLUST);
    assert_eq!(s.view(ally).attack_speed, as_ally0 + 80);
}

#[test]
fn ogre_magi_fire_shield_shard_friendly_only_absorb_and_retaliation() {
    let (mut s, [ogre, foe]) = arena([ogre().level(10).shard(), pudge(150)]);
    s.hero(ogre)
        .try_cast_on(Ab::FIRE_SHIELD, foe)
        .expect_any_rejected();

    s.hero(ogre).cast_on(Ab::FIRE_SHIELD, ogre).until_cast();
    assert_eq!(s.view(ogre).effect_stacks(Ef::FIRE_SHIELD), Some(3));

    // First enemy hero attack absorbs 85% and fires retaliatory fireball.
    let mark = s.checkpoint();
    let dmg_taken = s
        .hero(foe)
        .attack(ogre)
        .capture_hit()
        .damaged(ogre)
        .by_attack()
        .total();
    assert!(dmg_taken > 0 && dmg_taken < 25, "took {dmg_taken}");
    s.wait_until(2.s(), "Fire Shield retaliation hits attacker", |s| {
        s.events_for(ogre)
            .since(mark)
            .damaged(foe)
            .by(Ab::FIRE_SHIELD)
            .any()
    });
    assert_eq!(s.view(ogre).effect_stacks(Ef::FIRE_SHIELD), Some(2));

    for _ in 0..2 {
        s.hero(foe).attack(ogre).until_hit();
    }
    s.expect_no_effect(ogre, Ef::FIRE_SHIELD);
}

#[test]
fn ogre_magi_multicast_spells_break_reset_and_determinism() {
    let run_once = || {
        let (mut s, [ogre, foe]) = TestServer::arena([
            ogre()
                .level(25)
                .max_abilities()
                .talent("special_bonus_unique_ogre_magi_multicast_chance")
                .item(ItemId::HEART),
            pudge(350).level(25).no_auto_attack(),
        ])
        .immortal_heroes(true)
        .seed(42)
        .build();

        let cast_hits = |s: &mut TestServer| {
            s.measure(ogre, |s| {
                s.hero(ogre)
                    .refresh()
                    .cast_on(Ab::FIREBLAST, foe)
                    .until_cast();
                s.advance(2.s());
            })
            .damaged(foe)
            .by(Ab::FIREBLAST)
            .count()
        };
        let multi_hits = (0..8)
            .map(|_| cast_hits(&mut s))
            .find(|&h| h > 1)
            .expect("L3 Multicast with high STR must proc");
        let hp_after = s.view(foe).hp;

        // Break suppresses Multicast completely.
        s.hero(foe).refresh();
        s.apply_pure_break(ogre);
        s.expect_status(ogre, StatusFlags::BROKEN);
        assert_eq!(cast_hits(&mut s), 1, "Broken Ogre must not proc Multicast");

        // ResetHero clears any pending multicast waves.
        s.wait_status_end(ogre, StatusFlags::BROKEN);
        s.hero(ogre)
            .refresh()
            .cast_on(Ab::FIREBLAST, foe)
            .until_cast();
        s.hero(ogre).reset_hero();
        assert_no_dmg_by(&mut s, foe, foe, Ab::FIREBLAST, |s| s.advance(2.s()));

        (multi_hits, hp_after)
    };
    assert_eq!(run_once(), run_once());
}

#[test]
fn ogre_magi_order_learn_multicast_scepter_cast_speed_and_item_multicast_single_target() {
    let (mut s, [ogre, foe]) =
        TestServer::arena([ogre().level(6), pudge(350).level(25).no_auto_attack()])
            .immortal_heroes(true)
            .facing_each_other()
            .build();

    s.hero(ogre).learn_ability_order(Ab::MULTICAST);
    assert_eq!(s.view(ogre).ability_level(Ab::MULTICAST), Some(1));

    // Scepter bonus_cast_speed shortens Fireblast cast point (~450ms -> ~360ms).
    s.hero(ogre).learn(Ab::FIREBLAST, 1);
    let cp_base = s
        .hero(ogre)
        .cast_on(Ab::FIREBLAST, foe)
        .capture_cast()
        .elapsed;

    s.hero(ogre)
        .scepter()
        .shard()
        .level(25)
        .max_abilities()
        .refresh();
    let cp_scepter = s
        .hero(ogre)
        .cast_on(Ab::FIREBLAST, foe)
        .capture_cast()
        .elapsed;
    assert!(cp_scepter < cp_base, "{cp_scepter:?} < {cp_base:?}");

    s.hero(ogre).cast_on(Ab::FIRE_SHIELD, ogre).until_cast();
    s.expect_effect(ogre, Ef::FIRE_SHIELD);

    let hp_unr = s.view(foe).hp;
    s.hero(ogre)
        .cast_on(Ab::UNREFINED_FIREBLAST, foe)
        .until_cast();
    assert!(s.view(foe).hp < hp_unr);

    // Item Multicast (Dagon) NEVER hits the same single target multiple times.
    s.hero(ogre)
        .talent("special_bonus_unique_ogre_magi_multicast_chance")
        .items(&[ItemId::DAGON, ItemId::HEART])
        .refresh();
    let dagon_hits = s
        .measure(ogre, |s| {
            s.hero(ogre).use_item_on(ItemId::DAGON, foe).until_cast();
            s.advance(2.5.s());
        })
        .damaged(foe)
        .by(ItemId::DAGON)
        .count();
    assert_eq!(dagon_hits, 1);
}

#[test]
fn fire_shield_ignores_creeps_and_spends_one_charge_on_sniper_headshot() {
    let (mut s, [ogre, sniper]) = arena([
        ogre().level(10).shard(),
        Seat::dire(HeroId::SNIPER)
            .east(300)
            .level(7)
            .skills(&[(Ab::HEADSHOT, 4), (Ab::TAKE_AIM, 4)]),
    ]);
    s.hero(ogre).cast_on(Ab::FIRE_SHIELD, ogre).until_cast();
    assert_eq!(s.view(ogre).effect_stacks(Ef::FIRE_SHIELD), Some(3));

    // Enemy lane creep attack must NOT spend a Fire Shield charge.
    s.hero(sniper).disarm_self(4.s());
    let _creeps = s.spawn_wave_creeps_at(ogre, true, arena_east(90));
    s.wait_for_damage_on(ogre, ogre, 3.s());
    assert_eq!(s.view(ogre).effect_stacks(Ef::FIRE_SHIELD), Some(3));

    // Sniper attack + guaranteed Take Aim Headshot bonus damage spends only 1 charge (3 -> 2).
    s.wait_status_end(sniper, StatusFlags::DISARMED);
    s.hero(sniper).cast(Ab::TAKE_AIM).until_cast();
    s.hero(sniper).attack(ogre).until_hit();
    assert_eq!(s.view(ogre).effect_stacks(Ef::FIRE_SHIELD), Some(2));
}

#[test]
fn ogre_magi_fire_shield_multicast_skips_an_already_shielded_ogre() {
    let (mut s, [ogre, axe, _]) = arena([
        ogre()
            .level(30)
            .learn(Ab::MULTICAST, 1)
            .talent(TalentSlot(6))
            .items([ItemId::HEART; 3])
            .item("item_refresher")
            .shard()
            .refresh(),
        Seat::rad(HeroId::AXE).east(-800),
        Seat::dire(HeroId::SVEN),
    ]);
    assert!(s.view(ogre).attributes.strength.to_int() >= 240);
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ogre)
        .until_effect(ogre, Ef::FIRE_SHIELD);
    s.advance(2.s());
    s.hero(ogre).use_item("item_refresher").until_cast();
    s.hero(axe).at(arena_east(220));
    let t0 = s.game_time();
    let rem0 = s.view(ogre).effect_remaining(Ef::FIRE_SHIELD).unwrap();
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, axe)
        .until_effect(axe, Ef::FIRE_SHIELD);
    s.advance(0.8.s());
    let rem1 = s.view(ogre).effect_remaining(Ef::FIRE_SHIELD).unwrap();
    let elapsed = s.game_time() - t0;
    assert_eq!(
        dotaoss_scenarios::frames(rem1) + dotaoss_scenarios::frames(elapsed),
        dotaoss_scenarios::frames(rem0)
    );
}

/// S09-13: Ogre Magi Bloodlust rejects invulnerable Cycloned allied heroes.
#[test]
fn ogre_magi_bloodlust_rejects_invulnerable_hero() {
    let (mut s, [ogre, axe, _]) = passive_arena([
        ogre().learn(Ab::BLOODLUST, 1),
        Seat::rad(HeroId::AXE).east(150).item(ItemId::CYCLONE),
        Seat::dire(HeroId::LION).east(2250),
    ]);
    s.hero(axe)
        .use_item_on(ItemId::CYCLONE, axe)
        .until_effect(axe, Ef::CYCLONE);
    s.hero(ogre)
        .try_cast_on(Ab::BLOODLUST, axe)
        .allow_rejected();
    s.advance(1.s());
    s.expect_no_effect(axe, Ef::BLOODLUST);
}

/// H2-195: Ogre Magi Fire Shield must ignore spell damage (only blocks attacks).
#[test]
fn ogre_magi_fire_shield_ignores_spell_damage() {
    let (mut s, [ogre, lina]) = TestServer::arena([
        ogre().level(12).shard(),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(12)
            .learn(Ab::LAGUNA_BLADE, 3),
    ])
    .immortal_heroes(true)
    .passive()
    .build();

    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ogre)
        .until_effect(ogre, Ef::FIRE_SHIELD);
    let (stacks0, hp0) = (
        s.view(ogre).effect_stacks(Ef::FIRE_SHIELD).unwrap(),
        s.view(ogre).hp,
    );
    s.hero(lina)
        .cast_on(Ab::LAGUNA_BLADE, ogre)
        .until_hit_on(ogre);
    assert!(s.view(ogre).hp < hp0 - 400);
    assert_eq!(s.view(ogre).effect_stacks(Ef::FIRE_SHIELD), Some(stacks0));
}

/// Dota deals the first Ignite burn when the projectile hits.
#[test]
fn dotaoss_bug_ignite_burns_on_projectile_impact() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [ogre, axe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).learn(Ab::IGNITE, 1).passive(),
        Seat::dire(HeroId::AXE).east(180).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(ogre)
        .cast_on(Ab::IGNITE, axe)
        .until_effect(axe, Ef::OGRE_IGNITE);
    // One burn against level-one Axe is ceil(10 × (1 − 27.25%)) = 8.
    s.observe_damage_since(before, axe)
        .by_ability(Ab::IGNITE)
        .assert_eq(8);

    let again = s.checkpoint();
    s.hero(ogre).refresh().cast_on(Ab::IGNITE, axe).until_cast();
    // At speed 1000 the second shot covers 180 units in 6 ticks, well
    // before the first burn's one-second interval would have elapsed.
    s.advance(s.ticks_to_dur(dotaoss_proto::Ticks::new(6)));
    s.observe_damage_since(again, axe)
        .by_ability(Ab::IGNITE)
        .assert_eq(8);
}
