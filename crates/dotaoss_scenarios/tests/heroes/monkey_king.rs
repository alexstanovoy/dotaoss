//! Monkey King (`npc_dota_hero_monkey_king`) Dota 7.42a end-to-end tests.

use std::time::Duration;

use dotaoss_core::NeutralKind;
use dotaoss_core::projection::SideProjector;
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, Order, RejectReason, ServerMsg, SlotId, StatusFlags as Sf, TalentSlot, Target, Team,
    UnitKind, UnitTemplateId, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::{arena_facing, arena_passive, dire, passive_vs_pudge, rad};

fn mk_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::MONKEY_KING, lvl, skills, dx)
}

fn wait_dmg(
    s: &mut TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
    foe: SeatHandle,
    t: Duration,
) {
    s.wait_until(t, "damage lands on foe", |s| {
        s.events_for(viewer).since(mark).damaged(foe).any()
    });
}

#[test]
fn monkey_king_l1_stats_slot_count_and_ad_draftable_kit() {
    let (s, [mk, _]) = mk_p(1, &[], 250);
    let v = s.view(mk);
    assert_eq!((v.attack_damage_min, v.attack_damage_max), (52, 56));
    assert_eq!(
        (v.move_speed, v.attack_range),
        (Fixed::from_int(300), Fixed::from_int(300))
    );
    assert!(v.abilities.len() <= dotaoss_proto::game_limits::MAX_ABILITY_SLOTS);

    let pool = dotaoss_core::draftable_kit(HeroId::MONKEY_KING).expect("mk ad pool");
    assert_eq!(
        pool.basics,
        [Ab::BOUNDLESS_STRIKE, Ab::TREE_DANCE, Ab::JINGU_MASTERY]
    );
    assert_eq!(pool.ultimate, Ab::WUKONGS_COMMAND);
    assert_eq!(
        dotaoss_core::draft_bundle(Ab::TREE_DANCE),
        &[Ab::PRIMAL_SPRING, Ab::PRIMAL_SPRING_EARLY]
    );
}

#[test]
fn boundless_strike_shard_default_line_and_alt_cast_landing() {
    let (mut s, [mk, foe, far]) = arena_passive([
        rad(
            HeroId::MONKEY_KING,
            25,
            &[(Ab::BOUNDLESS_STRIKE, 4), (Ab::TREE_DANCE, 4)],
        ),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .items([ItemId::HEART, ItemId::HEART]),
        Seat::dire(HeroId::AXE)
            .offset(1100, 280)
            .item(ItemId::HEART),
    ]);

    let foe_pos = s.view(foe).pos;
    s.measure(mk, |s| {
        s.hero(mk)
            .cast_on(Ab::BOUNDLESS_STRIKE, foe_pos)
            .until_effect(foe, Ef::BOUNDLESS_STRIKE_STUN);
    })
    .damaged(foe)
    .assert_any();
    s.expect_status(foe, Sf::STUNNED);

    // BKB dormancy + Shard default line (MK stays put, Primal Spring hits line & far).
    s.wait_effect_end(foe, Ef::BOUNDLESS_STRIKE_STUN);
    s.activate_bkb(foe);
    s.hero(mk)
        .shard()
        .talent(TalentSlot(4))
        .refresh_hero(true, true);

    let start_pos = s.view(mk).pos;
    let m2 = s.measure(mk, |s| {
        s.hero(mk)
            .cast_on(Ab::BOUNDLESS_STRIKE, foe_pos)
            .until_effect(far, Ef::PRIMAL_SPRING_SLOW);
    });
    m2.damaged(foe).assert_any();
    m2.damaged(far).assert_any();
    assert_eq!(s.view(mk).pos, start_pos);
    s.expect_effect(foe, Ef::PRIMAL_SPRING_SLOW);
    s.expect_effect(foe, Ef::BOUNDLESS_STRIKE_STUN);
    s.expect_no_status(foe, Sf::STUNNED);

    // Alt-cast (ToggleAuto) leaps MK to the end of the cast point (~950u east).
    s.wait_effect_end(foe, Ef::PRIMAL_SPRING_SLOW);
    s.hero(mk)
        .refresh_hero(true, true)
        .toggle_auto(Ab::BOUNDLESS_STRIKE);
    let alt_aim = start_pos + Vec2::from_ints(950, 0);
    s.measure(mk, |s| {
        s.hero(mk)
            .cast_on(Ab::BOUNDLESS_STRIKE, alt_aim)
            .until_cast();
        s.wait_until(1.5.s(), "Alt-cast Boundless Strike lands near aim", |s| {
            s.view(mk).pos.within(alt_aim, Fixed::from_int(80)) && s.view(mk).forced.is_none()
        });
    })
    .damaged(far)
    .assert_any();
    s.expect_no_effect(foe, Ef::PRIMAL_SPRING_SLOW);
}

#[test]
fn boundless_strike_shard_alt_cast_stops_at_staff_range() {
    let (mut s, [mk, _]) = mk_p(1, &[(Ab::BOUNDLESS_STRIKE, 1)], -450);
    s.hero(mk)
        .shard()
        .item(ItemId::AETHER_LENS)
        .toggle_auto(Ab::BOUNDLESS_STRIKE);

    // Aether Lens (+225 cast range -> 1325) casts at +1250 without walking; leap clamps at 1100u.
    let start = s.view(mk).pos;
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, start + Vec2::from_ints(1250, 0))
        .until_cast();
    s.wait_until(1.s(), "alt-cast stops at 1100u staff range", |s| {
        s.view(mk).forced.is_none() && s.view(mk).pos != start
    });
    s.observe(mk)
        .pos
        .assert_eq(start + Vec2::from_ints(1100, 0));
}

#[test]
fn tree_dance_perch_cut_tree_stun_damage_cooldown_and_primal_spring_early_bkb() {
    let (mut s, [mk, foe]) = mk_p(15, &[(Ab::TREE_DANCE, 4)], 300);
    let (tree_pos, far_tree) = (arena_offset(300, 150), arena_east(1150));
    s.time_of_day(false);
    s.plant_tree(mk, tree_pos);
    s.plant_tree(mk, far_tree);

    // L10R (+200 Tree Dance range: 1000 -> 1200) casts at 1150u without walking first.
    let base_start = s.view(mk).pos;
    s.hero(mk)
        .talent(TalentSlot(1))
        .cast_on(Ab::TREE_DANCE, far_tree)
        .until_cast();
    assert_eq!(s.view(mk).pos, base_start);
    s.wait_effect(mk, Ef::TREE_DANCE_PERCH);
    s.hero(mk).at(ARENA_WEST).hold().refresh_hero(true, true);

    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, tree_pos)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);

    // Primal Spring early release hits BKB'd enemy for Magical damage; slow stays dormant under BKB.
    s.activate_bkb(foe);
    let (before_speed, foe_pos) = (s.view(foe).move_speed, s.view(foe).pos);
    s.measure(mk, |s| {
        let mark = s.checkpoint();
        s.hero(mk).cast_on(Ab::PRIMAL_SPRING, foe_pos);
        s.wait_until(0.8.s(), "Primal Spring channeling", |s| {
            s.view(mk).channel.is_some()
        });
        s.advance(0.3.s());
        s.hero(mk).cast(Ab::PRIMAL_SPRING_EARLY).until_cast();
        s.wait_effect_end(mk, Ef::TREE_DANCE_PERCH);
        wait_dmg(s, mk, mark, foe, 1.5.s());
    })
    .damaged(foe)
    .assert_any();
    s.expect_effect(foe, Ef::PRIMAL_SPRING_SLOW);
    assert_eq!(s.view(foe).move_speed, before_speed);

    // Enemy hero damage on ground puts Tree Dance on 3s cooldown.
    s.hero(foe)
        .item(ItemId::DAGON)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON, mk)
        .until_hit();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(mk).ability_cooldown_remaining(Ab::TREE_DANCE),
        3.s(),
        "ground hero damage applies 3s Tree Dance CD"
    );

    // Perch again and fell the tree with Quelling Blade -> 3s unperched stun.
    s.hero(mk)
        .refresh_hero(true, true)
        .cast_on(Ab::TREE_DANCE, tree_pos)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.hero(foe)
        .at(tree_pos + Vec2::from_ints(120, 0))
        .hold()
        .item(ItemId::QUELLING_BLADE)
        .use_item_on(ItemId::QUELLING_BLADE, tree_pos)
        .until_completed();
    s.wait_effect(mk, Ef::TREE_DANCE_UNPERCHED_STUN);
    s.expect_status(mk, Sf::STUNNED);
}

#[test]
fn jingu_mastery_four_hits_charges_lifesteal_break_and_talents() {
    let (mut s, [mk, foe]) = arena_facing([
        rad(HeroId::MONKEY_KING, 25, &[(Ab::JINGU_MASTERY, 4)]).item("item_hyperstone"),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .items([ItemId::HEART, ItemId::HEART]),
    ]);
    s.hero(foe).disarm_self(30.s());
    let base_dmg = s.view(mk).attack_damage_min;

    // 4 real attacks stack Jingu Mastery counter then grant Jingu buff (+180 damage).
    s.hero(mk).attack(foe);
    s.wait_effect(foe, Ef::JINGU_MASTERY_COUNTER);
    s.expect_no_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).hold();
    s.expect_no_effect(foe, Ef::JINGU_MASTERY_COUNTER);
    assert_eq!(s.view(mk).attack_damage_min, base_dmg + 180);

    // Hurt MK and spend all 4 Jingu charges -> heals via lifesteal and consumes buff.
    s.hero(foe).damage_on(mk, 800, DamageKind::Pure);
    let hp_hurt = s.view(mk).hp;
    s.hero(mk).attack(foe);
    s.wait_effect_end(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).hold();
    assert!(s.view(mk).hp > hp_hurt + 100);

    // Break prevents counter stacking.
    let foe_spot = s.view(foe).pos;
    s.hero(foe).at(arena_east(1000)).hold();
    s.break_passives(mk, 4.s());
    s.hero(foe).at(foe_spot).hold();
    s.hero(mk).attack(foe).until_hit().hold();
    s.expect_no_effect(foe, Ef::JINGU_MASTERY_COUNTER);
    s.hero(foe).at(arena_east(1000)).hold();
    s.wait_status_end(mk, Sf::BROKEN);
    s.hero(foe).at(foe_spot).hold();

    // L20R (undispellable) + L25R (3 required hits).
    s.hero(mk).talent(TalentSlot(5)).talent(TalentSlot(7));
    let hits = s
        .measure(mk, |s| {
            s.hero(mk).attack(foe);
            s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
            s.hero(mk).hold();
        })
        .damaged(foe)
        .by_attack()
        .count();
    assert_eq!(hits, 3, "L25R requires 3 hits for Jingu Mastery");
    s.hero(foe)
        .item(ItemId::CYCLONE)
        .refresh_hero(true, true)
        .use_item_on(ItemId::CYCLONE, mk)
        .until_completed();
    s.expect_effect(mk, Ef::JINGU_MASTERY_BUFF);
}

#[test]
fn mischief_disjoint_damage_immunity_untransform_and_level_cooldown() {
    let (mut s, [mk, foe]) = mk_p(1, &[], 160);
    s.hero(foe).item(ItemId::DAGON);

    let base_ms = s.view(mk).move_speed;
    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    let started = s.game_time();
    s.expect_effect(mk, Ef::MISCHIEF_TRANSFORM);
    assert!(s.view(mk).move_speed > base_ms);

    let hp_before = s.view(mk).hp;
    s.hero(foe).use_item_on(ItemId::DAGON, mk).until_completed();
    assert_eq!(s.view(mk).hp, hp_before, "0.1s damage immunity");

    s.hero(mk).cast(Ab::UNTRANSFORM).until_cast();
    s.expect_no_effect(mk, Ef::MISCHIEF_TRANSFORM);
    // Count the Dagon and Untransform orders against the 24 s cooldown.
    assert_eq!(
        dotaoss_scenarios::frames(s.view(mk).ability_cooldown_remaining(Ab::MISCHIEF))
            + dotaoss_scenarios::frames(s.game_time() - started),
        24 * 30
    );
}

#[test]
fn wukongs_command_soldiers_armor_leave_ring_l25_scepter_and_reset_hero_determinism() {
    let run = || {
        let (mut s, [mk, foe]) = TestServer::arena([
            rad(HeroId::MONKEY_KING, 25, &[(Ab::WUKONGS_COMMAND, 3)]),
            Seat::dire(HeroId::PUDGE)
                .east(250)
                .items([ItemId::HEART, ItemId::HEART]),
        ])
        .seed(42)
        .facing_each_other()
        .passive()
        .build();

        let armor_before = s.view(mk).armor;
        let mark = s.checkpoint();
        s.hero(mk)
            .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
            .until_cast();
        assert_eq!(s.view(mk).armor, armor_before + Fixed::from_int(25));
        wait_dmg(&mut s, mk, mark, foe, 2.s());

        s.hero(mk).at(arena_east(1200)).hold();
        s.wait_effect_end(mk, Ef::WUKONGS_COMMAND_BUFF);

        // L25L talent (+1 ring -> outer ring reaches foe at 880u).
        s.hero(mk)
            .talent(TalentSlot(6))
            .at(ARENA_WEST)
            .hold()
            .refresh_hero(true, true);
        s.hero(foe).at(arena_east(880)).hold();
        let outer_mark = s.checkpoint();
        s.hero(mk)
            .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
            .until_cast();
        wait_dmg(&mut s, mk, outer_mark, foe, 2.5.s());
        s.hero(mk).at(arena_east(1500)).hold();
        s.wait_effect_end(mk, Ef::WUKONGS_COMMAND_BUFF);

        // Scepter spawns periodic soldier near MK that attacks nearby foe even while MK is disarmed.
        s.hero(mk).at(ARENA_WEST).hold().scepter();
        s.hero(foe).at(arena_east(200)).hold();
        let scep_mark = s.checkpoint();
        wait_dmg(&mut s, mk, scep_mark, foe, 5.5.s());
        let foe_hp_after = s.view(foe).hp;

        s.hero(mk).reset_hero();
        s.expect_no_effect(mk, Ef::WUKONGS_COMMAND_BUFF);
        (foe_hp_after, s.view(mk).pos, s.view(mk).armor)
    };
    assert_eq!(run(), run(), "Monkey King simulation must be deterministic");
}

#[test]
fn tree_dance_respects_known_forest_and_shared_motion_interrupts() {
    for kind in ["stun", "hex", "banish"] {
        let (foe_hero, foe_ab) = if kind == "hex" {
            (HeroId::LION, Ab::HEX)
        } else {
            (HeroId::OBSIDIAN_DESTROYER, Ab::ASTRAL_IMPRISONMENT)
        };
        let (mut s, [mk, foe]) = TestServer::arena([
            rad(HeroId::MONKEY_KING, 6, &[(Ab::TREE_DANCE, 2)]),
            Seat::dire(foe_hero)
                .offset(200, 150)
                .level(6)
                .learn(foe_ab, 1),
        ])
        .passive()
        .build();

        let tree = arena_east(350);
        let order = Order::Cast {
            slot: s.view(mk).ability_slot(Ab::TREE_DANCE),
            target: Target::Pos(tree),
        };
        assert_eq!(
            s.server_admission(mk, None, order, false),
            Err(RejectReason::UnknownTarget),
            "{kind}: bare ground must be refused"
        );
        s.plant_tree(mk, tree);
        assert_eq!(s.server_admission(mk, None, order, false), Ok(()));

        s.hero(mk).cast_on(Ab::TREE_DANCE, tree).until_cast();
        s.wait_forced_move(mk);
        assert_eq!(
            s.view(mk).ability_cooldown_remaining(Ab::TREE_DANCE),
            Duration::ZERO
        );
        match kind {
            "stun" => {
                s.hero(foe).control(mk, ControlKind::Stun, 0.5.s());
            }
            "hex" => {
                s.hero(foe).cast_on(Ab::HEX, mk).until_cast();
            }
            _ => {
                s.hero(foe)
                    .cast_on(Ab::ASTRAL_IMPRISONMENT, mk)
                    .until_cast();
            }
        }
        s.advance(0.3.s());
        assert!(s.view(mk).forced.is_none(), "{kind}: leap aborted");
        s.expect_no_effect(mk, Ef::TREE_DANCE_PERCH);
        assert!(!s.view(mk).pos.within(tree, Fixed::from_int(100)));
    }
}

#[test]
fn mischief_projects_a_disguise_and_creep_damage_reverts_it() {
    let (mut s, [mk, foe]) = mk_p(1, &[], 400);
    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    let dire_view = s.view_of(foe);
    let unit = dire_view
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("disguised MK visible as Radiant melee creep");
    assert_eq!(
        unit.template,
        UnitTemplateId::of_key("npc_dota_creep_goodguys_melee")
    );
    assert!(unit.hero.is_none() && unit.owner.is_none());
    assert!(!unit.has_effect(Ef::MISCHIEF_TRANSFORM));
    assert!(
        dire_view
            .players
            .iter()
            .find(|p| p.slot == SlotId(0))
            .unwrap()
            .unit
            .is_none()
    );
    s.expect_no_status(mk, Sf::INVULNERABLE);

    // Moving enemy hero within 200u reveals MK's real hero identity.
    s.hero(foe).at(arena_east(190)).hold();
    let mk_id_for_foe = s.entity_of(foe, mk).expect("revealed MK visible to foe");
    let revealed = s.view_of(foe).unit(mk_id_for_foe).expect("revealed MK");
    assert_eq!(revealed.hero, Some(HeroId::MONKEY_KING));
    assert_eq!(
        revealed.template,
        UnitTemplateId::of_key("npc_dota_hero_monkey_king")
    );

    // After the 0.1s damage immunity expires, enemy creep attack reverts Mischief.
    s.advance(0.2.s());
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(60));
    s.unit(creep).attack(mk);
    s.wait_effect_end(mk, Ef::MISCHIEF_TRANSFORM);
}

#[test]
fn wukong_soldiers_keep_owner_jingu_and_transfiguration_uses_ultimate_button() {
    let (mut s, [mk, foe]) = arena_facing([
        rad(
            HeroId::MONKEY_KING,
            18,
            &[(Ab::JINGU_MASTERY, 4), (Ab::WUKONGS_COMMAND, 3)],
        )
        .item("item_hyperstone"),
        Seat::dire(HeroId::PUDGE)
            .east(295)
            .items([ItemId::HEART, ItemId::HEART]),
    ]);
    s.hero(foe).disarm_self(30.s());

    s.hero(mk).attack(foe);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).hold().disarm_self(10.s());

    let mark = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    wait_dmg(&mut s, mk, mark, foe, 2.5.s());
    s.expect_effect(mk, Ef::JINGU_MASTERY_BUFF);

    s.hero(mk).at(arena_east(1200)).hold();
    s.wait_effect_end(mk, Ef::WUKONGS_COMMAND_BUFF);
    s.hero(mk).at(ARENA_WEST).hold();
    s.wait_for_status_end(mk, Sf::DISARMED, 11.s());
    let spent = s
        .measure(mk, |s| {
            s.hero(mk).attack(foe);
            s.wait_effect_end(mk, Ef::JINGU_MASTERY_BUFF);
            s.hero(mk).hold();
        })
        .damaged(foe)
        .by_attack()
        .count();
    assert_eq!(spent, 4, "soldiers must not spend owner's 4 Jingu charges");

    // Transfiguration uses the ultimate button slot targeted on a ring soldier position.
    s.hero(mk).refresh_hero(true, true);
    let ult_slot = s.view(mk).ability_slot(Ab::WUKONGS_COMMAND);
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    let soldier_spot = arena_east(300);
    assert_eq!(s.view(mk).ability_slot(Ab::TRANSFIGURATION), ult_slot);
    s.wait_ready(mk, Ab::TRANSFIGURATION);
    s.hero(mk).order(Order::Cast {
        slot: ult_slot,
        target: Target::Pos(soldier_spot),
    });
    s.wait_effect(mk, Ef::WUKONGS_COMMAND_SOLDIER);
    s.observe(mk).pos.assert_eq(soldier_spot);
    s.expect_status(mk, Sf::INVULNERABLE);
}

#[test]
fn mischief_grants_damage_only_immunity_while_hex_and_ravage_stun_apply() {
    {
        let (mut s, [mk, lion]) = arena_passive([
            Seat::rad(HeroId::MONKEY_KING),
            dire(HeroId::LION, 200, 6, &[(Ab::HEX, 1)]).item(ItemId::DAGON),
        ]);
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.expect_no_status(mk, Sf::INVULNERABLE);
        let hp0 = s.view(mk).hp;
        s.hero(lion)
            .use_item_on(ItemId::DAGON, mk)
            .until_completed();
        assert_eq!(s.view(mk).hp, hp0, "Mischief blocks damage during 0.1s");
        s.hero(lion).cast_on(Ab::HEX, mk).until_cast();
        s.expect_status(mk, Sf::HEXED);

        s.advance(0.15.s());
        s.hero(lion)
            .refresh_hero(true, true)
            .use_item_on(ItemId::DAGON, mk)
            .until_hit();
        assert!(s.view(mk).hp < hp0);
    }
    {
        let (mut s, [mk, tide]) = arena_passive([
            Seat::rad(HeroId::MONKEY_KING),
            dire(HeroId::TIDEHUNTER, 80, 6, &[(Ab::RAVAGE, 1)]),
        ]);
        s.hero(mk).cast(Ab::MISCHIEF).until_cast();
        s.hero(tide).cast(Ab::RAVAGE).until_cast();
        s.wait_status(mk, Sf::STUNNED);
    }
}

#[test]
fn mischief_conceals_identity_talents_sighting_stats_and_aggro() {
    let (mut s, [mk, foe]) = mk_p(
        10,
        &[
            (Ab::BOUNDLESS_STRIKE, 4),
            (Ab::TREE_DANCE, 4),
            (Ab::WUKONGS_COMMAND, 1),
        ],
        450,
    );
    s.hero(mk).talent(TalentSlot(0));

    let before = s.view_of(foe);
    let founding_id = before
        .players
        .iter()
        .find(|p| p.slot == SlotId(0))
        .and_then(|p| p.unit)
        .expect("MK visible before Mischief");
    let (before_seen_at, before_level) = (before.players[0].seen_at, before.players[0].level);
    assert!(!before.talents.iter().any(|t| t.slot == SlotId(0)));
    assert!(s.view_of(mk).talents.iter().any(|t| t.slot == SlotId(0)));

    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    s.hero(mk).level(12);
    s.advance(0.1.s());

    let disguised = s.view_of(foe);
    let unit = disguised
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("disguised MK projected as melee creep");
    assert_ne!(unit.id, founding_id, "Mischief allocates alias EntityId");
    assert!(disguised.players[0].unit.is_none());
    assert!(!disguised.talents.iter().any(|t| t.slot == SlotId(0)));
    assert_eq!(
        (disguised.players[0].seen_at, disguised.players[0].level),
        (before_seen_at, before_level)
    );
    assert!(!disguised.aggro.iter().any(|a| a.unit == unit.id));

    let c = &dotaoss_core::MELEE_CREEP;
    assert_eq!(
        (
            unit.hp,
            unit.max_hp,
            unit.mana,
            unit.max_mana,
            unit.move_speed,
            unit.armor,
            unit.collision,
            unit.bound
        ),
        (
            c.max_hp,
            c.max_hp,
            c.max_mana,
            c.max_mana,
            Fixed::from_int(c.move_speed),
            Fixed::from_int(c.armor),
            Fixed::from_int(c.collision),
            Fixed::from_int(c.bound),
        )
    );
}

#[test]
fn primal_spring_early_accepts_a_point_while_preserving_the_original_landing() {
    let (mut s, [mk, foe]) = mk_p(15, &[(Ab::TREE_DANCE, 4)], 600);
    let tree = arena_east(220);
    s.plant_tree(mk, tree);
    let target = s.view(foe).pos;

    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, tree)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.hero(mk).cast_on(Ab::PRIMAL_SPRING, target);
    s.wait_until(0.6.s(), "Primal Spring channeling", |s| {
        s.view(mk).channel.is_some()
    });
    s.advance(0.25.s());

    let early_slot = s.view(mk).ability_slot(Ab::PRIMAL_SPRING_EARLY);
    s.hero(mk).order(Order::Cast {
        slot: early_slot,
        target: Target::Pos(tree),
    });
    s.wait_until(0.2.s(), "early release ends channel", |s| {
        s.view(mk).channel.is_none()
    });
    s.wait_until(1.5.s(), "MK lands at original target", |s| {
        s.view(mk).forced.is_none() && s.view(mk).pos.within(target, Fixed::from_int(40))
    });
}

#[test]
fn controlled_ghost_damage_locks_monkey_kings_tree_dance() {
    let (mut s, [axe, mk]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::MONKEY_KING)
            .east(250)
            .learn(Ab::TREE_DANCE, 1),
    ])
    .seed(3)
    .master_key([3; 32])
    .build();
    let at = arena_east(200);
    let ghost = s.spawn_demo_neutral_at(axe, NeutralKind::Ghost, at);
    s.hero(axe)
        .at(at + Vec2::from_ints(40, 0))
        .face_toward(at)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, ghost)
        .until_cast_within(1.s());
    let is_dom = |u: &dotaoss_proto::UnitView| {
        u.neutral_creep == Some(NeutralKind::Ghost.id()) && u.team == Team::Radiant
    };
    s.wait_until(1.s(), "Ghost converted", |s| {
        s.find_unit(axe, is_dom).is_some()
    });
    let dom = s.require_unit(axe, is_dom);
    let gpos = s.unit_view(dom).pos;
    s.disarm_all(&[axe, mk], 10.s());
    s.hero(mk).at(gpos + Vec2::from_ints(220, 0));
    assert_eq!(
        s.view(mk).ability_cooldown_remaining(Ab::TREE_DANCE),
        Duration::ZERO
    );
    s.unit(dom).attack(mk).until_hit_within(3.s());
    assert_eq!(s.view(mk).ability_cooldown_remaining(Ab::TREE_DANCE), 3.s());
}

#[test]
fn mischief_disguise_hides_aggro_in_replay_and_level_up_live() {
    let mk_spot = arena_east(450);
    let (mut s, [axe, mk]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::MONKEY_KING).at(mk_spot),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    s.hold_and_disarm_all(&[axe], 15.s());

    let _creep = s.spawn_wave_creep_at(axe, false, mk_spot + Vec2::from_ints(-100, 0));
    s.hero(mk)
        .cast(Ab::MISCHIEF)
        .until_effect(mk, Ef::MISCHIEF_TRANSFORM);
    s.advance(150.ms());

    let mk_rad_id = s
        .view_of(axe)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::CreepMelee
                && u.pos.within(mk_spot, Fixed::from_int(80))
        })
        .expect("disguised MK visible to Radiant as CreepMelee")
        .id;
    assert!(s.view_of(axe).aggro.iter().all(|a| a.unit != mk_rad_id));

    s.measure(axe, |s| {
        s.hero(mk).experience(500);
        s.advance(100.ms());
    })
    .assert_never(
        "LevelUp naming disguised MK",
        |k| matches!(k, EventKind::LevelUp { unit, .. } if *unit == mk_rad_id),
    );

    let mut projector = SideProjector::for_replay(Team::Radiant);
    let leaked_aggro = s.replay_records().into_iter().any(|record| {
        let Some(ServerMsg::Tick(rec)) = projector.project_record(&record) else {
            return false;
        };
        let view = &rec.view;
        view.aggro.iter().any(|agg| {
            view.unit(agg.unit)
                .is_some_and(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        })
    });
    assert!(
        !leaked_aggro,
        "TeamProjector must strip AggroView from Mischief-disguised MK"
    );
}

#[test]
fn monkey_king_boundless_strike_hits_tormentor() {
    let (mut s, [mk, _]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .learn(Ab::BOUNDLESS_STRIKE, 1)
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.set_game_time(900);
    s.advance(200.ms());
    let tpos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("Tormentor spawned at 15:00")
        .pos;
    s.hero(mk).at(tpos + Vec2::from_ints(-250, 0)).stop();
    s.advance(150.ms());
    let tormentor = s.require_unit(mk, |u| u.kind == UnitKind::Tormentor);
    s.measure(mk, |s| {
        s.hero(mk).cast_on(Ab::BOUNDLESS_STRIKE, tpos).until_cast();
        s.advance(1.s());
    })
    .damaged(tormentor)
    .by_ability(Ab::BOUNDLESS_STRIKE)
    .assert_any();
}

#[test]
fn monkey_king_transfiguration_disjoints_projectiles() {
    let (mut s, [mk, vs]) = TestServer::arena([
        rad(HeroId::MONKEY_KING, 6, &[(Ab::WUKONGS_COMMAND, 1)]),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(600)
            .learn(Ab::MAGIC_MISSILE, 1),
    ])
    .passive()
    .build();
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.wait_ready(mk, Ab::TRANSFIGURATION);
    s.hero(mk).at(ARENA_WEST).stop();
    s.hero(vs).at(arena_east(620)).stop();
    s.advance(100.ms());

    let hp0 = s.view(mk).hp;
    let mark = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, mk);
    let missile_in_flight = |s: &TestServer| {
        s.view_of(mk)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::MAGIC_MISSILE)))
    };
    s.wait_until(1.s(), "Magic Missile mid-flight", missile_in_flight);
    s.hero(mk)
        .cast_on(Ab::TRANSFIGURATION, arena_east(300))
        .until_effect(mk, Ef::WUKONGS_COMMAND_SOLDIER);
    assert!(!missile_in_flight(&s));
    s.advance(1.5.s());
    s.events_for(mk)
        .since(mark)
        .damaged(mk)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_none();
    assert!(s.view(mk).hp >= hp0);
}

#[test]
fn monkey_king_tree_dance_leap_interrupted_by_root() {
    const MID_OPEN: Vec2 = Vec2::from_ints(9000, 9000);
    let (mut s, [mk, cm]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .at(MID_OPEN)
            .learn(Ab::TREE_DANCE, 1),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(MID_OPEN + Vec2::from_ints(1200, 0))
            .learn(Ab::FROSTBITE, 1),
    ])
    .build();
    let (tree_a, tree_b) = (
        MID_OPEN + Vec2::from_ints(-180, 0),
        MID_OPEN + Vec2::from_ints(320, 0),
    );
    s.plant_tree(mk, tree_a);
    s.hero(mk).at(MID_OPEN + Vec2::from_ints(180, 0));
    s.plant_tree(mk, tree_b);
    s.hero(mk).at(MID_OPEN + Vec2::from_ints(-300, 0)).stop();
    s.advance(100.ms());

    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, tree_a)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.wait_ready(mk, Ab::TREE_DANCE);
    s.hero(mk).cast_on(Ab::TREE_DANCE, tree_b);
    s.hero(cm).at(MID_OPEN + Vec2::from_ints(100, 150)).stop();
    s.advance(100.ms());
    s.hero(cm).cast_on(Ab::FROSTBITE, mk).until_cast();
    s.advance(1.2.s());
    s.expect_no_effect(mk, Ef::TREE_DANCE_PERCH);
}

#[test]
fn monkey_king_boundless_strike_spends_single_jingu_charge() {
    let (mut s, [mk, axe, sven, lion]) = TestServer::arena([
        rad(
            HeroId::MONKEY_KING,
            12,
            &[(Ab::BOUNDLESS_STRIKE, 4), (Ab::JINGU_MASTERY, 4)],
        )
        .item("item_moon_shard"),
        dire(HeroId::AXE, 180, 12, &[]),
        dire(HeroId::SVEN, 350, 12, &[]),
        dire(HeroId::LION, 520, 12, &[]),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(mk).attack(axe);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).stop();

    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(520))
        .until_cast()
        .stop();
    s.wait_effect(axe, Ef::BOUNDLESS_STRIKE_STUN);
    for foe in [sven, lion] {
        s.expect_effect(foe, Ef::BOUNDLESS_STRIKE_STUN);
    }
    s.expect_effect(mk, Ef::JINGU_MASTERY_BUFF);

    // 4 initial charges - 1 spent on Boundless Strike = 3 remaining charges.
    let remaining_charges = s
        .measure(mk, |s| {
            s.hero(mk).attack(axe);
            s.wait_effect_end(mk, Ef::JINGU_MASTERY_BUFF);
        })
        .damaged(axe)
        .by_attack()
        .count();
    assert_eq!(remaining_charges, 3);
}

/// Wukong's Command soldiers travel out to the ring before attacking in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_wukongs_command_soldiers_do_not_attack_immediately() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [monkey, beast]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(19)
            .learn(Ab::WUKONGS_COMMAND, 1)
            .passive(),
        Seat::dire(HeroId::PRIMAL_BEAST)
            .east(240)
            .level(11)
            .passive(),
    ])
    .build();
    let hp_before = s.observe(beast).hp;
    s.hero(monkey)
        .cast_on(Ab::WUKONGS_COMMAND, arena_east(240))
        .until_cast();
    s.advance(500.ms());
    (hp_before - s.observe(beast).hp).assert_eq(0);
}

/// Tree Dance phases and disarms Monkey King while he perches in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_tree_dance_disarms_monkey_king_on_the_perch() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let origin = ARENA_WEST;
    let tree = origin + Vec2::from_ints(145, 0);
    let (mut s, [monkey_king, _]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .at(origin)
            .learn(Ab::TREE_DANCE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(origin + Vec2::from_ints(350, 0))
            .passive(),
    ])
    .build();
    s.plant_tree(monkey_king, tree);
    s.hero(monkey_king)
        .cast_on(Ab::TREE_DANCE, tree)
        .until_cast();
    s.advance(333.ms());
    s.observe(monkey_king).phased.assert_true();
    s.observe(monkey_king).disarmed.assert_true();
}
