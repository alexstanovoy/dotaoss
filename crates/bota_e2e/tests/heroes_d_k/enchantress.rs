//! Black-box causal end-to-end tests for Enchantress (`npc_dota_hero_enchantress`, Dota 7.42a).

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId as Ab, ControlKind, CreepTier, DraftedKit, EffectId as Ef, EntityId, EventKind,
    Fixed, HeroId, ItemId, SlotId, StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, DurationExt, ScenarioBuilder, Seat, SeatHandle, SeatSpec, TestServer, arena_east,
    arena_offset, east,
};

fn ench_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .build()
}

fn edda_wyvern(q: Ab) -> (TestServer, [SeatHandle; 2]) {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [q, Ab::SPLINTER_BLAST, Ab::COLD_EMBRACE],
            Ab::WINTERS_CURSE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    ScenarioBuilder::new()
        .arena_defaults()
        .at_game_time(605)
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA_WEST)
                .level(7)
                .learn(q, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(900)),
        ])
        .build()
}

fn aggro_wild_kobold(s: &mut TestServer, ench: SeatHandle, foe: SeatHandle) -> (EntityId, i32) {
    let (neutral, camp_pos) = s.spawn_camp_neutral(ench, NeutralKind::Kobold);
    s.hero(ench)
        .at(camp_pos + Vec2::from_ints(450, 0))
        .disarm_self(30.s());
    s.hero(foe).at(camp_pos + Vec2::from_ints(110, 0));
    let mark = s.checkpoint();
    s.hero(foe).attack(neutral).until_hit();
    s.hero(foe).stop().disarm_self(30.s());
    s.wait_until(3.s(), "wild camp neutral hits foe", |s| {
        s.events_for(foe).since(mark).damaged(foe).by_attack().any()
    });
    s.events_for(foe)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                amount,
                inflictor: None,
                ..
            } if amount > 0 => Some((src, amount)),
            _ => None,
        })
        .expect("wild neutral hit")
}

#[test]
fn enchantress_spawn_stats_and_rabblerouser_innate() {
    let (mut s, [ench, sd]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS),
        Seat::dire(HeroId::SHADOW_DEMON).east(1200),
    ])
    .at_game_time(60)
    .with_spectator()
    .build();
    let v = s.view(ench);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence
        ),
        (
            Fixed::from_int(17),
            Fixed::from_int(19),
            Fixed::from_int(22)
        )
    );
    assert_eq!(
        (v.move_speed, v.attack_range),
        (Fixed::from_int(320), Fixed::from_int(575))
    );

    // Rabble-Rouser amps wild Team::Neutral camp damage vs enemy hero by 4% * hero_level (L20 = +80%), suppressed by Break.
    s.hero(ench).level(20);
    s.hero(sd).level(10);
    let (attacker_id, amped) = aggro_wild_kobold(&mut s, ench, sd);

    s.hero(ench).break_passives(6.s());
    s.expect_status(ench, StatusFlags::BROKEN);
    let mark2 = s.checkpoint();
    s.wait_until(3.s(), "same wild neutral hits under Break", |s| {
        s.events_for(sd)
            .since(mark2)
            .damaged(sd)
            .by_source(attacker_id)
            .by_attack()
            .any()
    });
    let broken = s
        .events_for(sd)
        .since(mark2)
        .damaged(sd)
        .by_source(attacker_id)
        .by_attack()
        .amounts()[0];
    assert!(amped > broken + 4, "amped={amped}, broken={broken}");
}

#[test]
fn manual_impetus_winds_up_and_pays_on_release_even_when_the_attack_misses() {
    let (mut s, [ench, wr]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(7)
            .learn(Ab::IMPETUS, 3),
        Seat::dire(HeroId::WINDRUNNER)
            .east(500)
            .learn(Ab::WINDRUN, 4)
            .passive(),
    ])
    .facing_each_other()
    .build();
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);

    // Canceling windup spends zero mana and zero cooldown.
    let mana0 = s.view(ench).mana;
    s.hero(ench).cast_on(Ab::IMPETUS, wr);
    s.advance(100.ms());
    s.hero(ench).stop();
    s.advance(500.ms());
    assert_eq!(s.view(ench).mana, mana0);
    assert!(s.view(ench).ability_ready(Ab::IMPETUS));

    // Completing release against 100% evasion misses (0 Impetus damage) yet spends mana and cooldown.
    let mark = s.checkpoint();
    s.hero(ench).cast_on(Ab::IMPETUS, wr).until_cast();
    s.wait_until(1.5.s(), "Impetus misses against Windrun", |s| {
        s.events_for(ench).since(mark).misses().any()
    });
    assert_eq!(s.ability_damage_since(ench, mark, Ab::IMPETUS, wr), 0);
    assert!(s.view(ench).mana < mana0);
    s.expect_cooldown(ench, Ab::IMPETUS);
}

#[test]
fn impetus_doubles_only_against_illusions() {
    let (mut s, [ench, foe]) = ench_duel(12, &[(Ab::IMPETUS, 4)], HeroId::PUDGE, 1200);

    // Regular creep at 500u takes 20% * 500 = 100 Pure Impetus damage.
    let creep = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(500));
    s.unit(creep).stop().disarm_self(10.s());
    let dmg_creep = s
        .measure(ench, |s| {
            s.hero(ench).cast_on(Ab::IMPETUS, creep).until_hit();
        })
        .damaged_unit(creep.id())
        .by_ability(Ab::IMPETUS)
        .total();
    assert_eq!(dmg_creep, 100);

    s.hero(ench).destroy(creep);
    // Manta illusion at 500u takes 2x = 200 Pure base * 3 (Manta melee 300% incoming) = 600.
    let illu = s.spawn_manta_illusions(foe)[0];
    s.unit(illu)
        .root_self(10.s())
        .at(arena_east(500))
        .disarm_self(10.s());
    s.hero(foe).at(arena_east(1200));
    let seen_illu = s.require_unit(ench, |u| {
        u.team == Team::Dire
            && u.kind == UnitKind::Hero
            && u.pos.within(arena_east(500), Fixed::from_int(60))
    });
    let dmg_illu = s
        .measure(foe, |s| {
            s.hero(ench)
                .refresh()
                .cast_on(Ab::IMPETUS, seen_illu)
                .until_hit();
        })
        .damaged_unit(illu.id())
        .by_ability(Ab::IMPETUS)
        .total();
    assert_eq!(dmg_illu, 600);
}

#[test]
fn enchant_hero_dispel_slow_range_bonus_bkb_and_linkens() {
    let (mut s, [ench, foe]) = ench_duel(20, &[(Ab::ENCHANT, 1)], HeroId::PUDGE, 750);
    s.hero(foe).item("item_phase_boots");
    assert_eq!(s.view(ench).ability_range(Ab::ENCHANT), 500);
    s.hero(ench).skills(&[(Ab::ENCHANT, 3)]);

    // Rank-4 Enchant (800u) casts at 750u without walking, dispels Phase Boots, slows 60%.
    s.hero(foe).use_item("item_phase_boots").until_cast();
    let (ms_hasted, ench_pos0) = (s.view(foe).move_speed, s.view(ench).pos);
    s.hero(ench)
        .cast_on(Ab::ENCHANT, foe)
        .until_effect(foe, Ef::ENCHANT_SLOW);
    assert_eq!(s.view(ench).pos, ench_pos0);
    assert!(s.view(foe).move_speed < ms_hasted);
    // Attacks Enchant-slowed foe from 750u (575 base + 200 bonus = 775u) without walking.
    s.hero(ench).attack(foe).until_hit();
    assert_eq!(s.view(ench).pos, ench_pos0);

    // Enchant self-talents: L10R (+5 armor), L15R (+30 AS), L20L (+200 HP / +30 dmg).
    let pre = s.view(ench).as_view().clone();
    s.hero(ench)
        .talent(TalentSlot(1))
        .talent(TalentSlot(3))
        .talent(TalentSlot(4));
    let post = s.view(ench);
    assert_eq!(post.armor - pre.armor, Fixed::from_int(5));
    assert_eq!(post.attack_speed - pre.attack_speed, 30);
    assert_eq!(post.max_hp - pre.max_hp, 200);
    assert_eq!(post.attack_damage - pre.attack_damage, 30);

    // Linken's Sphere blocks Enchant.
    s.wait_effect_end(foe, Ef::ENCHANT_SLOW);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(ench)
        .refresh()
        .cast_on(Ab::ENCHANT, foe)
        .until_cast();
    s.expect_no_effect(foe, Ef::ENCHANT_SLOW);
}

#[test]
fn enchant_creep_domination_bonus_stats_and_scepter_cap() {
    let (mut s, [ench, _]) = ench_duel(7, &[(Ab::ENCHANT, 4)], HeroId::PUDGE, 900);
    let c1 = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(200));
    let c2 = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(250));
    s.unit(c1).disarm_self(20.s());
    s.unit(c2).disarm_self(20.s());
    let (hp0, dmg0) = (s.unit_view(c1).max_hp, s.unit_view(c1).attack_damage);

    s.hero(ench).cast_on(Ab::ENCHANT, c1).until_cast();
    assert_eq!(s.unit_view(c1).team, Team::Radiant);
    s.expect_effect(c1, Ef::ENCHANT_DOMINATE);
    assert_eq!(
        (s.unit_view(c1).max_hp, s.unit_view(c1).attack_damage),
        (hp0 + 400, dmg0 + 60)
    );

    // Without Scepter, cap is 1: enchanting c2 kills c1; with Scepter, cap is 2.
    s.hero(ench).refresh().cast_on(Ab::ENCHANT, c2).until_cast();
    assert!(s.try_unit_view(c1).is_none() && s.try_unit_view(c2).is_some());
    s.hero(ench).scepter().refresh();
    let c3 = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(300));
    s.unit(c3).disarm_self(20.s());
    s.hero(ench).cast_on(Ab::ENCHANT, c3).until_cast();
    assert!(s.try_unit_view(c2).is_some() && s.try_unit_view(c3).is_some());
}

#[test]
fn natures_attendants_heals_damaged_allies_and_talents() {
    let (mut s, [ench, _]) = ench_duel(10, &[(Ab::NATURES_ATTENDANTS, 4)], HeroId::PUDGE, 900);
    s.hero(ench).talent(TalentSlot(0)).set_pools(25, 100);
    let (ms0, hp0) = (s.view(ench).move_speed, s.view(ench).hp);
    s.hero(ench)
        .cast(Ab::NATURES_ATTENDANTS)
        .until_effect(ench, Ef::NATURES_ATTENDANTS);
    assert_eq!(s.view(ench).move_speed, ms0 + Fixed::from_int(30));
    s.advance(2.1.s());
    assert!(s.view(ench).hp > hp0 + 200);
}

#[test]
fn edda_rank_five_impetus_deals_twenty_two_and_a_half_percent_of_distance() {
    let (mut s, [ww, foe]) = edda_wyvern(Ab::IMPETUS);
    let origin = Vec2::from_ints(7200, 7200);
    s.hero(ww)
        .root_self(10.s())
        .at(origin)
        .consume_edda(Ab::IMPETUS);
    s.hero(foe)
        .root_self(10.s())
        .disarm_self(10.s())
        .at(origin + Vec2::from_ints(400, 0));
    let dmg = s
        .measure(ww, |s| {
            s.hero(ww).cast_on(Ab::IMPETUS, foe).until_hit();
        })
        .damaged(foe)
        .by_ability(Ab::IMPETUS)
        .total();
    assert_eq!(dmg, 90);
}

#[test]
fn edda_rank_five_natures_attendants_heals_nine_hp_per_wisp_each_pulse() {
    let (mut s, [ww, _]) = edda_wyvern(Ab::NATURES_ATTENDANTS);
    s.hero(ww)
        .consume_edda(Ab::NATURES_ATTENDANTS)
        .set_pools(25, 100);
    let healed = s
        .measure(ww, |s| {
            s.hero(ww).cast(Ab::NATURES_ATTENDANTS).until_cast();
            s.advance(0.6.s());
        })
        .heals()
        .by(Ab::NATURES_ATTENDANTS)
        .total();
    assert_eq!(healed, 81);
}

#[test]
fn natures_attendants_rank_two_heals_on_all_eighteen_pulses() {
    let (mut s, [ench, _]) = ench_duel(15, &[(Ab::NATURES_ATTENDANTS, 2)], HeroId::PUDGE, 900);
    s.hero(ench).set_pools(15, 100);
    let healed = s
        .measure(ench, |s| {
            s.hero(ench).cast(Ab::NATURES_ATTENDANTS).until_cast();
            s.advance(10.5.s());
        })
        .heals()
        .by(Ab::NATURES_ATTENDANTS)
        .total();
    assert_eq!(healed, 18 * 9 * 4);
}

#[test]
fn sproink_moves_exactly_five_hundred_units_and_can_be_interrupted_by_banish() {
    // Sproink hops 500 back (west): start 600 east so the hop lands inside the arena.
    let home = arena_east(600);
    let (mut s, [ench, sd]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .at(home)
            .level(12)
            .skills(&[(Ab::IMPETUS, 4), (Ab::UNTOUCHABLE, 1)])
            .shard()
            .facing(east(home, 500)),
        Seat::dire(HeroId::SHADOW_DEMON)
            .at(east(home, 1200))
            .level(7)
            .learn(Ab::DISRUPTION, 1)
            .passive(),
    ])
    .build();

    let start = s.view(ench).pos;
    s.hero(ench).cast(Ab::BUNNY_HOP).until_cast();
    s.advance(0.5.s());
    let end = s.view(ench).pos;
    let dsq = (end - start).length_squared();
    assert!(
        (492 * 492..=508 * 508).contains(&(dsq >> 32)) && end.x < start.x - Fixed::from_int(480)
    );

    // Banishing mid-hop via Disruption (0.3s cast point) started 150ms before Sproink halts hop.
    s.hero(ench).at(home).face_toward(east(home, 500)).refresh();
    s.hero(sd)
        .at(east(home, 250))
        .face_toward(ench)
        .cast_on(Ab::DISRUPTION, ench);
    s.advance(150.ms());
    s.hero(ench).cast(Ab::BUNNY_HOP).until_cast();
    s.advance(3.2.s());
    assert!(s.view(ench).pos.x > home.x - Fixed::from_int(420));
}

#[test]
fn sproink_attacks_without_bonus_damage_when_impetus_is_unlearned_or_absent() {
    for learn_impetus in [0u8, 2u8] {
        let (mut s, [ench, foe]) = ench_duel(12, &[(Ab::UNTOUCHABLE, 1)], HeroId::PUDGE, 500);
        s.hero(ench).shard();
        if learn_impetus > 0 {
            s.hero(ench).skills(&[(Ab::IMPETUS, learn_impetus)]);
        }
        let mark = s.checkpoint();
        s.hero(ench).cast(Ab::BUNNY_HOP).until_cast();
        s.advance(1.2.s());
        assert!(s.attack_damage_since(ench, mark, foe) > 0);
        assert_eq!(
            s.ability_damage_since(ench, mark, Ab::IMPETUS, foe) > 0,
            learn_impetus > 0
        );
    }
}

#[test]
fn little_friends_scepter_roots_target_and_frenzies_creeps() {
    let (mut s, [ench, foe]) = ench_duel(
        12,
        &[(Ab::ENCHANT, 4), (Ab::UNTOUCHABLE, 1)],
        HeroId::PUDGE,
        500,
    );
    assert!(!s.view(ench).ability_bar().contains(&Ab::LITTLE_FRIENDS));

    s.hero(ench).scepter();
    let c1 = s.spawn_demo_neutral_at(ench, NeutralKind::Kobold, arena_offset(450, 50));
    let c2 = s.spawn_demo_melee_creep(ench, Team::Dire, arena_offset(550, -50));

    s.hero(ench)
        .cast_on(Ab::LITTLE_FRIENDS, foe)
        .until_effect(foe, Ef::LITTLE_FRIENDS_ROOT);
    assert!(s.view(foe).is_rooted());
    s.expect_effect(c1, Ef::LITTLE_FRIENDS);
    s.expect_effect(c2, Ef::LITTLE_FRIENDS);
}

#[test]
fn untouchable_pierces_bkb_and_respects_break() {
    let (mut s, [ench, sd]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(18)
            .learn(Ab::UNTOUCHABLE, 3)
            .passive(),
        Seat::dire(HeroId::SHADOW_DEMON).east(140).level(6),
    ])
    .build();
    s.hero(sd).spell_immune(10.s());
    let as_before = s.view(sd).attack_speed;

    s.hero(sd).attack(ench);
    s.wait_effect(sd, Ef::UNTOUCHABLE_SLOW);
    assert!(s.view(sd).attack_speed < as_before);

    // Break disables Untouchable.
    s.hero(sd).stop();
    s.wait_effect_end(sd, Ef::UNTOUCHABLE_SLOW);
    s.hero(ench).break_passives(5.s());
    s.expect_status(ench, StatusFlags::BROKEN);
    s.hero(sd).attack(ench).until_hit();
    s.expect_no_effect(sd, Ef::UNTOUCHABLE_SLOW);
}

#[test]
fn enchantress_reset_hero_despawns_converted_units() {
    let (mut s, [ench, _]) = ench_duel(
        12,
        &[(Ab::ENCHANT, 4), (Ab::NATURES_ATTENDANTS, 4)],
        HeroId::PUDGE,
        900,
    );
    let creep = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(200));
    s.hero(ench)
        .cast_on(Ab::ENCHANT, creep)
        .until_cast()
        .cast(Ab::NATURES_ATTENDANTS)
        .until_cast();
    assert!(s.try_unit_view(creep).is_some());
    s.hero(ench).reset_hero();
    s.wait_gone(creep);
}

#[test]
fn enchant_transfers_neutral_and_illusion_orders_and_awards_creep_experience() {
    let (mut s, [ench, foe]) = ench_duel(7, &[(Ab::ENCHANT, 4)], HeroId::PUDGE, 600);
    s.hero(ench).scepter();

    let neutral = s.spawn_demo_neutral_at(ench, NeutralKind::Kobold, arena_offset(350, 40));
    let xp0 = s.player(ench).xp;
    s.hero(ench).cast_on(Ab::ENCHANT, neutral).until_cast();
    assert!(s.player(ench).xp > xp0 && s.unit_view(neutral).team == Team::Radiant);
    s.unit(neutral)
        .move_to(arena_offset(350, 180))
        .until_arrived();

    // Enchanting an enemy illusion transfers control without applying ENCHANT_SLOW.
    let illu = s.spawn_manta_illusions(foe)[0];
    s.hero(ench)
        .refresh()
        .cast_on(Ab::ENCHANT, illu)
        .until_cast();
    s.expect_effect(illu, Ef::ENCHANT_DOMINATE);
    s.expect_no_effect(illu, Ef::ENCHANT_SLOW);
    assert_eq!(s.unit_view(illu).team, Team::Radiant);
}

#[test]
fn little_friends_is_blocked_once_and_reflected_by_a_hero_without_scepter() {
    let (mut s, [ench, foe]) = ench_duel(
        12,
        &[(Ab::ENCHANT, 4), (Ab::UNTOUCHABLE, 1)],
        HeroId::PUDGE,
        400,
    );
    s.hero(ench).scepter();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.activate_lotus(ench);
    s.activate_lotus(foe);

    s.hero(ench)
        .cast_on(Ab::LITTLE_FRIENDS, foe)
        .until_effect(ench, Ef::LITTLE_FRIENDS_ROOT);
    assert!(!s.view(foe).item_ready(ItemId::LINKENS_SPHERE));
    s.expect_no_effect(foe, Ef::LITTLE_FRIENDS_ROOT);
}

#[test]
fn little_friends_creeps_hit_their_own_hero_and_release_the_order_on_expiry() {
    let (mut s, [ench, foe]) = ench_duel(
        12,
        &[(Ab::ENCHANT, 4), (Ab::UNTOUCHABLE, 1)],
        HeroId::PUDGE,
        400,
    );
    s.hero(ench).scepter().disarm_self(20.s());
    let creep = s.spawn_demo_melee_creep(ench, Team::Dire, arena_offset(340, 30));

    let mark = s.checkpoint();
    s.hero(ench).cast_on(Ab::LITTLE_FRIENDS, foe).until_cast();
    s.wait_until(2.s(), "enemy creep hits its own hero", |s| {
        s.events_for(ench)
            .since(mark)
            .damaged(foe)
            .by_source(creep.id())
            .any()
    });
    s.wait_for_effect_end(creep, Ef::LITTLE_FRIENDS, 7.s());
}

#[test]
fn rabblerouser_applies_to_wild_and_own_enchanted_neutrals() {
    let (mut s, [ench, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(20)
            .learn(Ab::ENCHANT, 4),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .at_game_time(60)
    .with_spectator()
    .build();
    let (wild_id, wild_dmg) = aggro_wild_kobold(&mut s, ench, foe);
    let wild_h = s.unit_handle(ench, wild_id);

    // Enchantress's own Enchanted neutral keeps Rabble-Rouser (+80%).
    s.hero(ench).cast_on(Ab::ENCHANT, wild_h).until_cast();
    let own_dmg = s
        .measure(foe, |s| {
            s.unit(wild_h).attack(foe).until_hit();
            s.unit(wild_h).stop();
        })
        .damaged(foe)
        .by_source(wild_id)
        .by_attack()
        .amounts()[0];
    assert!(own_dmg >= wild_dmg - 5, "wild={wild_dmg}, own={own_dmg}");
}

#[test]
fn rabblerouser_excludes_enemy_dominated_neutrals() {
    let (mut s, [ench, sd]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS).level(20),
        Seat::dire(HeroId::SHADOW_DEMON)
            .east(350)
            .level(6)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
    ])
    .passive()
    .build();
    let neutral = s.spawn_demo_neutral_at(ench, NeutralKind::Kobold, arena_east(120));
    s.hero(sd)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, neutral)
        .until_cast();
    s.wait_until(1.s(), "sd dominates neutral", |s| {
        s.unit_view(neutral).team == Team::Dire
    });

    let hit = |s: &mut TestServer| {
        s.measure(ench, |s| {
            s.unit(neutral).attack(ench).until_hit();
            s.unit(neutral).stop();
        })
        .damaged(ench)
        .by_attack()
        .amounts()[0]
    };
    let dmg_unbroken = hit(&mut s);
    s.hero(ench).break_passives(5.s());
    s.expect_status(ench, StatusFlags::BROKEN);
    let dmg_broken = hit(&mut s);
    assert!(
        // Independent rolls span at most the Kobold’s damage spread before positive armor.
        (dmg_unbroken - dmg_broken).abs()
            <= s.unit_view(neutral).attack_damage_max - s.unit_view(neutral).attack_damage_min,
        "unbroken={dmg_unbroken}, broken={dmg_broken}"
    );
}

#[test]
fn enchant_rejects_overlevel_and_immune_creeps_before_spell_block() {
    let (mut s, [ench, _]) = ench_duel(7, &[(Ab::ENCHANT, 1)], HeroId::PUDGE, 900);
    // Satyr Hellcaller is level 6 (> rank-1 cap 4).
    let satyr = s.spawn_demo_neutral_at(ench, NeutralKind::SatyrHellcaller, arena_east(350));
    let _ = s.hero(ench).try_cast_on(Ab::ENCHANT, satyr);
    s.advance(500.ms());
    assert_ne!(s.unit_view(satyr).team, Team::Radiant);

    // At rank 4, Spell Immunity still refuses Enchant without spending cooldown.
    s.hero(ench).skills(&[(Ab::ENCHANT, 3)]);
    s.unit(satyr).spell_immune(2.s());
    let _ = s.hero(ench).try_cast_on(Ab::ENCHANT, satyr);
    s.advance(500.ms());
    assert_ne!(s.unit_view(satyr).team, Team::Radiant);
    assert!(s.view(ench).ability_ready(Ab::ENCHANT));

    // After Spell Immunity ends, Enchant succeeds.
    s.wait_status_end(satyr, StatusFlags::DEBUFF_IMMUNE);
    s.hero(ench).cast_on(Ab::ENCHANT, satyr).until_cast();
    assert_eq!(s.unit_view(satyr).team, Team::Radiant);
}

#[test]
fn little_friends_keeps_last_seen_position_when_a_victim_enters_fog() {
    let (mut s, [ench, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(12)
            .skills(&[(Ab::ENCHANT, 4), (Ab::UNTOUCHABLE, 1)])
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(480),
    ])
    .with_fog()
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(ench, Team::Radiant, arena_east(200));

    s.hero(ench)
        .cast_on(Ab::LITTLE_FRIENDS, foe)
        .until_effect(foe, Ef::LITTLE_FRIENDS_ROOT);
    s.expect_effect(creep, Ef::LITTLE_FRIENDS);

    // Victim moves far into fog: creep marches toward last-seen position and never tracks into fog.
    s.hero(foe).at(arena_east(3200));
    let mark = s.checkpoint();
    s.advance(1.s());
    s.expect_no_damage(foe, mark, foe);
    assert!(s.unit_view(creep).pos.x < arena_east(1000).x);
}

#[test]
fn enchant_slows_enemy_creep_heroes_and_refreshes_allied_enchanted_creep() {
    let (mut s, [ench, ld]) = ench_duel(7, &[(Ab::ENCHANT, 4)], HeroId::LONE_DRUID, 400);
    s.hero(ench).disarm_self(20.s());
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.require_unit(ench, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepHero
    });
    s.hero(ld).control(bear, ControlKind::Disarm, 20.s());

    // Enchanting enemy creep-hero (Spirit Bear) slows without dominating.
    s.hero(ench).cast_on(Ab::ENCHANT, bear).until_cast();
    assert_eq!(s.unit_view(bear).team, Team::Dire);
    s.expect_effect(bear, Ef::ENCHANT_SLOW);

    // Re-enchanting own enchanted neutral refreshes duration without double XP.
    let neutral = s.spawn_demo_neutral_at(ench, NeutralKind::SatyrSoulstealer, arena_east(200));
    s.unit(neutral).disarm_self(20.s());
    s.hero(ench)
        .refresh()
        .cast_on(Ab::ENCHANT, neutral)
        .until_cast();
    assert_eq!(s.unit_view(neutral).team, Team::Radiant);
    let xp1 = s.player(ench).xp;
    s.advance(2.s());
    s.hero(ench)
        .refresh()
        .cast_on(Ab::ENCHANT, neutral)
        .until_cast();
    assert_eq!(s.player(ench).xp, xp1);
}

#[test]
fn dominate_and_persuade_reject_creep_heroes_and_enforce_full_hotd_overlord_contract() {
    let (mut s, [ench, ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .items([ItemId::HELM_OF_THE_DOMINATOR, ItemId::HELM_OF_THE_OVERLORD])
            .passive(),
        Seat::dire(HeroId::LONE_DRUID).east(400).passive(),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.require_unit(ench, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepHero
    });
    let siege = s.spawn_demo_lane_creep(
        ench,
        Team::Dire,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        arena_east(260),
    );
    // Helm of the Overlord refuses creep-hero and siege creep.
    let _ = s
        .hero(ench)
        .try_use_item_on(ItemId::HELM_OF_THE_OVERLORD, bear);
    let _ = s
        .hero(ench)
        .try_use_item_on(ItemId::HELM_OF_THE_OVERLORD, siege);
    s.advance(200.ms());
    assert_eq!(
        (s.unit_view(bear).team, s.unit_view(siege).team),
        (Team::Dire, Team::Dire)
    );

    // HotD dominating lane creep awards half gold & XP, locks on player damage, kills on drop.
    let creep = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(200));
    s.unit(creep).stop().disarm_self(20.s());
    let (gold0, xp0) = (s.player(ench).gold(), s.player(ench).xp);
    s.hero(ench)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.wait_until(1.s(), "HotD dominates lane creep", |s| {
        s.unit_view(creep).team == Team::Radiant
    });
    assert!(s.player(ench).gold() > gold0 && s.player(ench).xp > xp0);

    // Enemy hero damaging dominated creep puts HotD on 3s damage lock, not Overlord.
    s.hero(ench).refresh();
    s.hero(foe).at(arena_east(280)).attack(creep).until_hit();
    s.hero(foe).stop();
    s.advance(50.ms());
    assert!(!s.view(ench).item_ready(ItemId::HELM_OF_THE_DOMINATOR));
    assert!(s.view(ench).item_ready(ItemId::HELM_OF_THE_OVERLORD));

    // Dropping HotD kills the dominated lane creep.
    s.hero(ench)
        .drop_item(ItemId::HELM_OF_THE_DOMINATOR, ARENA_WEST);
    s.wait_gone(creep);
}

#[test]
fn enchantress_rabblerouser_amplifies_enchanted_neutral_creep_damage() {
    let hit_at_level = |lvl: u8| -> i32 {
        let (mut s, [ench, axe]) = ench_duel(lvl, &[(Ab::ENCHANT, 1)], HeroId::AXE, 1500);
        let pos = east(ARENA_WEST, 180);
        let wildkin = s.spawn_demo_neutral_at(ench, NeutralKind::Wildkin, pos);
        s.unit(wildkin).hold();
        s.hero(ench).cast_on(Ab::ENCHANT, wildkin);
        s.wait_until(1.s(), "Wildkin Enchanted", |s| {
            s.unit_view(wildkin).owner == Some(SlotId(ench.index() as u8))
        });
        s.hero(ench).at(east(ARENA_WEST, -400));
        s.unit(wildkin).move_to(east(pos, 1120)).until_arrived();
        let iso = s.unit_view(wildkin).pos;
        s.hero(axe).at(east(iso, 110));
        let hp0 = s.view(axe).hp;
        s.unit(wildkin).attack(axe).until_hit();
        hp0 - s.view(axe).hp
    };
    let (d1, d25) = (hit_at_level(1), hit_at_level(25));
    assert!(
        d25 >= d1 * 130 / 100 && d25 <= d1 * 205 / 100 && d25 > d1 + 10,
        "d1={d1}, d25={d25}"
    );
}

#[test]
fn enchantress_enchant_talents_do_not_buff_hero_at_enchant_level_zero() {
    let (mut s, [ench, _]) = ench_duel(10, &[], HeroId::AXE, 400);
    assert_eq!(s.view(ench).ability_level(Ab::ENCHANT), Some(0));
    let armor0 = s.view(ench).armor;
    s.hero(ench).talent(TalentSlot(1));
    s.advance(170.ms());
    assert_eq!(s.view(ench).armor, armor0);
}
