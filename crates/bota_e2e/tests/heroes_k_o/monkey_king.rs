//! Monkey King (`npc_dota_hero_monkey_king`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, AbilitySlot, ControlKind, DamageKind, EffectId, Fixed, HeroId, ItemId, Order,
    RejectReason, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, UnitTemplateId, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, ms, secs};

#[test]
fn monkey_king_l1_stats_slot_count_and_ad_draftable_kit() {
    let (s, [mk, _foe]) =
        TestServer::arena_duel_held(HeroId::MONKEY_KING, bota_proto::HeroId::PUDGE, 250);
    let v = s.view(mk);
    assert_eq!(v.attack_damage_min, 52);
    assert_eq!(v.attack_damage_max, 56);
    assert_eq!(v.move_speed, Fixed::from_int(300));
    assert_eq!(v.attack_range, Fixed::from_int(300));
    assert!(v.abilities.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS);

    let pool = bota_core::draftable_kit(HeroId::MONKEY_KING).expect("mk ad pool");
    assert_eq!(
        pool.basics,
        [
            AbilityId::BOUNDLESS_STRIKE,
            AbilityId::TREE_DANCE,
            AbilityId::JINGU_MASTERY,
        ]
    );
    assert_eq!(pool.ultimate, AbilityId::WUKONGS_COMMAND);
    assert_eq!(
        bota_core::draft_bundle(AbilityId::TREE_DANCE),
        &[AbilityId::PRIMAL_SPRING, AbilityId::PRIMAL_SPRING_EARLY]
    );
}

#[test]
fn boundless_strike_shard_default_line_and_alt_cast_landing() {
    let (mut s, [mk, foe, far]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::BOUNDLESS_STRIKE, 4)
                .learn(AbilityId::TREE_DANCE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .item("item_heart")
                .item("item_heart"),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(1100, 280))
                .item("item_heart"),
        ])
        .build();
    s.hold_and_disarm_all(&[mk, foe, far], secs(25.0));

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(mk)
        .cast_on(AbilityId::BOUNDLESS_STRIKE, foe_pos)
        .until_cast();
    s.wait_for_effect(foe, EffectId::BOUNDLESS_STRIKE_STUN, secs(1.0));
    assert!(s.events_for(mk).since(mark).damaged(foe).count() >= 1);
    assert!(s.view(foe).is_stunned());

    // 7.42a BKB dormancy + Shard default line (MK stays put, Primal Spring hits line & far).
    s.wait_for_effect_end(foe, EffectId::BOUNDLESS_STRIKE_STUN, secs(3.0));
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    s.hero(mk)
        .shard()
        .talent(TalentSlot(4))
        .refresh_hero(true, true);

    let start_pos = s.view(mk).pos;
    let m2 = s.checkpoint();
    s.hero(mk)
        .cast_on(AbilityId::BOUNDLESS_STRIKE, foe_pos)
        .until_cast();
    s.wait_for_effect(far, EffectId::PRIMAL_SPRING_SLOW, secs(1.5));
    assert_eq!(s.view(mk).pos, start_pos);
    assert!(s.events_for(mk).since(m2).damaged(foe).count() >= 1);
    assert!(s.events_for(mk).since(m2).damaged(far).count() >= 1);
    assert!(s.view(foe).has_effect(EffectId::PRIMAL_SPRING_SLOW));
    assert!(s.view(foe).has_effect(EffectId::BOUNDLESS_STRIKE_STUN));
    assert!(!s.view(foe).is_stunned(), "BKB suppresses the stun");

    // Alt-cast (ToggleAuto) leaps MK to the end of the cast point (~950u east).
    s.wait_for_effect_end(foe, EffectId::PRIMAL_SPRING_SLOW, secs(5.0));
    s.hero(mk)
        .refresh_hero(true, true)
        .toggle_auto(AbilityId::BOUNDLESS_STRIKE);
    let m3 = s.checkpoint();
    let alt_aim = start_pos + Vec2::from_ints(950, 0);
    s.hero(mk)
        .cast_on(AbilityId::BOUNDLESS_STRIKE, alt_aim)
        .until_cast();
    s.wait_until(secs(1.5), "Alt-cast Boundless Strike lands near aim", |s| {
        s.view(mk).pos.within(alt_aim, Fixed::from_int(80)) && s.view(mk).forced.is_none()
    });
    assert!(s.events_for(mk).since(m3).damaged(far).count() >= 1);
    assert!(!s.view(foe).has_effect(EffectId::PRIMAL_SPRING_SLOW));
}

#[test]
fn boundless_strike_shard_alt_cast_stops_at_staff_range() {
    let (mut s, [mk, foe]) =
        TestServer::arena_duel_held(HeroId::MONKEY_KING, bota_proto::HeroId::PUDGE, -450);
    s.hero(mk)
        .learn(AbilityId::BOUNDLESS_STRIKE, 1)
        .shard()
        .item(ItemId::AETHER_LENS)
        .toggle_auto(AbilityId::BOUNDLESS_STRIKE);
    s.hold_and_disarm_all(&[mk, foe], secs(10.0));

    // Aether Lens (+225 cast range -> 1325) lets MK cast immediately at +1250 without walking;
    // the Shard alt-cast leap still clamps at the 1100u staff length.
    let start = s.view(mk).pos;
    s.hero(mk)
        .cast_on(
            AbilityId::BOUNDLESS_STRIKE,
            start + Vec2::from_ints(1250, 0),
        )
        .until_cast();
    s.wait_until(secs(1.0), "alt-cast stops at 1100u staff range", |s| {
        s.view(mk).forced.is_none() && s.view(mk).pos != start
    });
    assert!(
        s.view(mk)
            .pos
            .within(start + Vec2::from_ints(1100, 0), Fixed::from_int(25)),
        "alt-cast must stop at 1100u staff range (start={start:?}, landed={:?})",
        s.view(mk).pos
    );
}

#[test]
fn tree_dance_perch_cut_tree_stun_damage_cooldown_and_primal_spring_early_bkb() {
    let (mut s, [mk, foe]) =
        TestServer::arena_duel_held(HeroId::MONKEY_KING, bota_proto::HeroId::PUDGE, 300);
    s.hero(mk).level(15).learn(AbilityId::TREE_DANCE, 4);
    s.hold_and_disarm_all(&[mk, foe], secs(25.0));

    let tree_pos = ARENA_WEST + Vec2::from_ints(300, 150);
    s.plant_tree(mk, tree_pos);

    // L10R (+200 Tree Dance range: 1000 -> 1200): tree at 1150u is reachable without walking after L10R.
    let far_tree = ARENA_WEST + Vec2::from_ints(1150, 0);
    s.plant_tree(mk, far_tree);
    let base_start = s.view(mk).pos;
    s.hero(mk).talent(TalentSlot(1));
    s.hero(mk)
        .cast_on(AbilityId::TREE_DANCE, far_tree)
        .until_cast();
    assert_eq!(
        s.view(mk).pos,
        base_start,
        "L10R +200 Tree Dance range casts at 1150u without walking first"
    );
    s.wait_for_effect(mk, EffectId::TREE_DANCE_PERCH, secs(2.5));
    s.hero(mk).at(ARENA_WEST).hold().refresh_hero(true, true);

    s.hero(mk)
        .cast_on(AbilityId::TREE_DANCE, tree_pos)
        .until_cast();
    s.wait_for_effect(mk, EffectId::TREE_DANCE_PERCH, secs(1.5));

    // Primal Spring early release hits BKB'd enemy for Magical damage; slow stays dormant under BKB.
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let before_speed = s.view(foe).move_speed;
    let foe_pos = s.view(foe).pos;
    let ps_mark = s.checkpoint();
    s.hero(mk).cast_on(AbilityId::PRIMAL_SPRING, foe_pos);
    s.wait_until(secs(0.8), "Primal Spring channeling", |s| {
        s.view(mk).channel.is_some()
    });
    s.advance(secs(0.3));
    s.hero(mk).cast(AbilityId::PRIMAL_SPRING_EARLY).until_cast();
    s.wait_for_effect_end(mk, EffectId::TREE_DANCE_PERCH, secs(1.5));
    s.wait_until(secs(1.5), "Primal Spring damages BKB'd enemy", |s| {
        s.events_for(mk).since(ps_mark).damaged(foe).count() >= 1
    });
    assert!(s.view(foe).has_effect(EffectId::PRIMAL_SPRING_SLOW));
    assert_eq!(s.view(foe).move_speed, before_speed);

    // Enemy hero damage on ground puts Tree Dance on 3s cooldown.
    s.hero(foe).item("item_dagon").refresh_hero(true, true);
    s.hero(foe).use_item_on("item_dagon", mk).until_hit();
    assert_duration_approx(
        s.view(mk).ability_cooldown_remaining(AbilityId::TREE_DANCE),
        secs(3.0),
        ms(150),
        "ground hero damage applies 3s Tree Dance CD",
    );

    // Perch again and fell the tree with Quelling Blade -> 3s unperched stun.
    s.hero(mk).refresh_hero(true, true);
    s.hero(mk)
        .cast_on(AbilityId::TREE_DANCE, tree_pos)
        .until_cast();
    s.wait_for_effect(mk, EffectId::TREE_DANCE_PERCH, secs(1.5));
    s.hero(foe)
        .at(tree_pos + Vec2::from_ints(120, 0))
        .hold()
        .item(ItemId::QUELLING_BLADE);
    s.hero(foe)
        .use_item_on(ItemId::QUELLING_BLADE, tree_pos)
        .until_completed();
    s.wait_for_effect(mk, EffectId::TREE_DANCE_UNPERCHED_STUN, secs(1.0));
    assert!(s.view(mk).is_stunned());
}

#[test]
fn jingu_mastery_four_hits_charges_lifesteal_break_and_talents() {
    let (mut s, [mk, foe]) =
        TestServer::arena_duel_held(HeroId::MONKEY_KING, bota_proto::HeroId::PUDGE, 150);
    s.hero(mk)
        .level(25)
        .learn(AbilityId::JINGU_MASTERY, 4)
        .item("item_hyperstone");
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .item("item_heart")
        .item("item_heart");

    let base_dmg = s.view(mk).attack_damage_min;

    // 4 real attacks stack Jingu Mastery counter then grant Jingu buff (+180 damage).
    s.hero(mk).attack(foe);
    s.wait_for_effect(foe, EffectId::JINGU_MASTERY_COUNTER, secs(2.0));
    assert!(!s.view(mk).has_effect(EffectId::JINGU_MASTERY_BUFF));
    s.wait_for_effect(mk, EffectId::JINGU_MASTERY_BUFF, secs(5.0));
    s.hero(mk).hold();
    assert!(!s.view(foe).has_effect(EffectId::JINGU_MASTERY_COUNTER));
    assert_eq!(s.view(mk).attack_damage_min, base_dmg + 180);

    // Hurt MK and spend all 4 Jingu charges -> heals via lifesteal and consumes buff.
    s.hero(foe).damage_on(mk, 800, DamageKind::Pure);
    let hp_hurt = s.view(mk).hp;
    s.hero(mk).attack(foe);
    s.wait_for_effect_end(mk, EffectId::JINGU_MASTERY_BUFF, secs(5.0));
    s.hero(mk).hold();
    assert!(
        s.view(mk).hp > hp_hurt + 100,
        "Jingu Mastery must heal via lifesteal"
    );

    // Break prevents counter stacking. Move foe away during apply_break so MK doesn't auto-attack before Break lands.
    let foe_spot = s.view(foe).pos;
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1000, 0)).hold();
    s.apply_silver_edge_break(mk);
    s.hero(foe).at(foe_spot).hold();
    let bmark = s.checkpoint();
    s.hero(mk).attack(foe);
    s.wait_until(secs(2.0), "broken MK lands attack", |s| {
        s.events_for(mk)
            .since(bmark)
            .damaged(foe)
            .by_attack()
            .count()
            >= 1
    });
    s.hero(mk).hold();
    assert!(
        !s.view(foe).has_effect(EffectId::JINGU_MASTERY_COUNTER),
        "Break must disable Jingu counter stacking"
    );
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1000, 0)).hold();
    s.wait_for_status_end(mk, StatusFlags::BROKEN, secs(6.0));
    s.hero(foe).at(foe_spot).hold();

    // L20R (undispellable) + L25R (3 required hits).
    s.hero(mk).talent(TalentSlot(5)).talent(TalentSlot(7));
    let tmark = s.checkpoint();
    s.hero(mk).attack(foe);
    s.wait_for_effect(mk, EffectId::JINGU_MASTERY_BUFF, secs(4.0));
    s.hero(mk).hold();
    assert_eq!(
        s.events_for(mk)
            .since(tmark)
            .damaged(foe)
            .by_attack()
            .count(),
        3,
        "L25R requires 3 hits for Jingu Mastery"
    );
    // Basic dispel via enemy Nullifier/Eul's does not remove L20R Jingu buff (test Eul's basic dispel).
    s.hero(foe).item(ItemId::CYCLONE).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::CYCLONE, mk)
        .until_completed();
    assert!(
        s.view(mk).has_effect(EffectId::JINGU_MASTERY_BUFF),
        "L20R Jingu buff must be undispellable"
    );
}

#[test]
fn mischief_disjoint_damage_immunity_untransform_and_level_cooldown() {
    let (mut s, [mk, foe]) =
        TestServer::arena_duel_held(HeroId::MONKEY_KING, bota_proto::HeroId::PUDGE, 160);
    s.hold_and_disarm_all(&[mk, foe], secs(15.0));
    s.hero(foe).item("item_dagon");

    let base_ms = s.view(mk).move_speed;
    s.hero(mk).cast(AbilityId::MISCHIEF).until_cast();
    assert!(s.view(mk).has_effect(EffectId::MISCHIEF_TRANSFORM));
    assert!(
        s.view(mk).move_speed > base_ms,
        "Mischief grants +8% move speed"
    );

    // During the 0.1s damage immunity window, instant Dagon damage is negated.
    let hp_before = s.view(mk).hp;
    s.hero(foe).use_item_on("item_dagon", mk).until_completed();
    assert_eq!(
        s.view(mk).hp,
        hp_before,
        "Mischief must block damage during 0.1s damage-immunity window"
    );

    // Untransform restores Mischief onto the bar showing its L1 24.0s cooldown.
    s.hero(mk).cast(AbilityId::UNTRANSFORM).until_cast();
    assert!(!s.view(mk).has_effect(EffectId::MISCHIEF_TRANSFORM));
    assert_duration_approx(
        s.view(mk).ability_cooldown_remaining(AbilityId::MISCHIEF),
        secs(23.8),
        ms(300),
        "L1 Mischief CD is 24.0s",
    );
}

#[test]
fn wukongs_command_soldiers_armor_leave_ring_l25_scepter_and_reset_hero_determinism() {
    let run = || {
        let (mut s, [mk, foe]) = TestServer::builder()
            .seed(42)
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::MONKEY_KING)
                    .at(ARENA_WEST)
                    .level(25)
                    .learn(AbilityId::WUKONGS_COMMAND, 3),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(250, 0))
                    .item("item_heart")
                    .item("item_heart"),
            ])
            .build();
        s.hold_and_disarm_all(&[mk, foe], secs(30.0));

        let armor_before = s.view(mk).armor;
        let mark = s.checkpoint();
        s.hero(mk)
            .cast_on(AbilityId::WUKONGS_COMMAND, ARENA_WEST)
            .until_cast();
        assert_eq!(
            s.view(mk).armor,
            armor_before + Fixed::from_int(25),
            "Wukong's Command L3 grants +25 armor inside ring"
        );
        s.wait_until(secs(2.0), "Wukong soldiers attack foe inside ring", |s| {
            s.events_for(mk).since(mark).damaged(foe).count() >= 1
        });

        // Leaving ring ends Wukong's Command.
        s.hero(mk).at(ARENA_WEST + Vec2::from_ints(1200, 0)).hold();
        s.wait_for_effect_end(mk, EffectId::WUKONGS_COMMAND_BUFF, secs(0.5));

        // L25L talent (+1 ring -> outer ring reaches foe at 880u).
        s.hero(mk)
            .talent(TalentSlot(6))
            .at(ARENA_WEST)
            .hold()
            .refresh_hero(true, true);
        s.hero(foe).at(ARENA_WEST + Vec2::from_ints(880, 0)).hold();
        let outer_mark = s.checkpoint();
        s.hero(mk)
            .cast_on(AbilityId::WUKONGS_COMMAND, ARENA_WEST)
            .until_cast();
        s.wait_until(secs(2.5), "L25L outer ring soldiers reach 880u", |s| {
            s.events_for(mk).since(outer_mark).damaged(foe).count() >= 1
        });
        s.hero(mk).at(ARENA_WEST + Vec2::from_ints(1500, 0)).hold();
        s.wait_for_effect_end(mk, EffectId::WUKONGS_COMMAND_BUFF, secs(0.5));

        // Scepter spawns periodic soldier near MK that attacks nearby foe even while MK is disarmed.
        s.hero(mk).at(ARENA_WEST).hold().scepter();
        s.hero(foe).at(ARENA_WEST + Vec2::from_ints(200, 0)).hold();
        let scep_mark = s.checkpoint();
        s.wait_until(secs(5.5), "Scepter soldier spawns and strikes foe", |s| {
            s.events_for(mk).since(scep_mark).damaged(foe).count() >= 1
        });
        let foe_hp_after = s.view(foe).hp;

        // ResetHero clears Wukong's Command state cleanly.
        s.hero(mk).reset_hero();
        assert!(!s.view(mk).has_effect(EffectId::WUKONGS_COMMAND_BUFF));
        (foe_hp_after, s.view(mk).pos, s.view(mk).armor)
    };
    assert_eq!(run(), run(), "Monkey King simulation must be deterministic");
}

#[test]
fn tree_dance_respects_known_forest_and_shared_motion_interrupts() {
    // 1. Casting Tree Dance on bare ground fails; planting a tree makes it legal.
    // 2. Interrupting mid-leap with Stun, Hex, or Banish aborts the leap without perching.
    for kind in ["stun", "hex", "banish"] {
        let (mut s, [mk, foe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::MONKEY_KING)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::TREE_DANCE, 2),
                SeatSpec::dire(if kind == "hex" {
                    HeroId::LION
                } else {
                    HeroId::OBSIDIAN_DESTROYER
                })
                .at(ARENA_WEST + Vec2::from_ints(200, 150))
                .level(6)
                .learn(
                    if kind == "hex" {
                        AbilityId::HEX
                    } else {
                        AbilityId::ASTRAL_IMPRISONMENT
                    },
                    1,
                ),
            ])
            .build();
        s.hold_and_disarm_all(&[mk, foe], secs(15.0));

        let tree = ARENA_WEST + Vec2::from_ints(350, 0);
        let slot = s.view(mk).ability_slot(AbilityId::TREE_DANCE);
        let order = Order::Cast {
            slot,
            target: Target::Pos(tree),
        };
        assert_eq!(
            s.server_admission(mk, None, order, false),
            Err(RejectReason::UnknownTarget),
            "{kind}: bare ground must be refused"
        );
        s.plant_tree(mk, tree);
        assert_eq!(s.server_admission(mk, None, order, false), Ok(()));

        s.hero(mk).cast_on(AbilityId::TREE_DANCE, tree).until_cast();
        s.wait_until(secs(0.6), "MK enters Tree Dance leap", |s| {
            s.view(mk).forced.is_some()
        });
        assert_eq!(
            s.view(mk).ability_cooldown_remaining(AbilityId::TREE_DANCE),
            secs(0.0),
            "Tree Dance CD starts on landing, not launch"
        );
        match kind {
            "stun" => {
                s.hero(foe).control(mk, ControlKind::Stun, secs(0.5));
            }
            "hex" => {
                s.hero(foe).cast_on(AbilityId::HEX, mk).until_cast();
            }
            _ => {
                s.hero(foe)
                    .cast_on(AbilityId::ASTRAL_IMPRISONMENT, mk)
                    .until_cast();
            }
        }
        s.advance(secs(0.3));
        assert!(s.view(mk).forced.is_none(), "{kind}: leap aborted");
        assert!(!s.view(mk).has_effect(EffectId::TREE_DANCE_PERCH));
        assert!(
            !s.view(mk).pos.within(tree, Fixed::from_int(100)),
            "{kind}: MK must not reach the tree"
        );
    }
}

#[test]
fn mischief_projects_a_disguise_and_creep_damage_reverts_it() {
    let (mut s, [mk, foe]) =
        TestServer::arena_duel_held(HeroId::MONKEY_KING, bota_proto::HeroId::PUDGE, 400);
    s.hold_and_disarm_all(&[mk, foe], secs(15.0));

    s.hero(mk).cast(AbilityId::MISCHIEF).until_cast();
    let dire_view = s.view_of(foe);
    let unit = dire_view
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("disguised MK visible as Radiant melee creep");
    assert_eq!(
        unit.template,
        UnitTemplateId::of_key("npc_dota_creep_goodguys_melee")
    );
    assert!(unit.hero.is_none());
    assert!(unit.owner.is_none());
    assert!(!unit.has_effect(EffectId::MISCHIEF_TRANSFORM));
    assert!(
        dire_view
            .players
            .iter()
            .find(|p| p.slot == SlotId(0))
            .unwrap()
            .unit
            .is_none()
    );
    assert!(!s.view(mk).is_invulnerable());

    // Moving enemy hero within 200u reveals MK's real hero identity.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(190, 0)).hold();
    let mk_id_for_foe = s.entity_of(foe, mk).expect("revealed MK visible to foe");
    let revealed = s.view_of(foe).unit(mk_id_for_foe).expect("revealed MK");
    assert_eq!(revealed.hero, Some(HeroId::MONKEY_KING));
    assert_eq!(
        revealed.template,
        UnitTemplateId::of_key("npc_dota_hero_monkey_king")
    );

    // After the 0.1s damage immunity expires, enemy creep attack reverts Mischief.
    s.advance(secs(0.2));
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(60, 0));
    s.unit(creep).attack(mk);
    s.wait_for_effect_end(mk, EffectId::MISCHIEF_TRANSFORM, secs(2.5));
}

#[test]
fn wukong_soldiers_keep_owner_jingu_and_transfiguration_uses_ultimate_button() {
    let (mut s, [mk, foe]) =
        TestServer::arena_duel_held(HeroId::MONKEY_KING, bota_proto::HeroId::PUDGE, 295);
    s.hero(mk)
        .level(18)
        .learn(AbilityId::JINGU_MASTERY, 4)
        .learn(AbilityId::WUKONGS_COMMAND, 3)
        .item("item_hyperstone");
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .item("item_heart")
        .item("item_heart");

    // Stack Jingu Mastery to 4 charges.
    s.hero(mk).attack(foe);
    s.wait_for_effect(mk, EffectId::JINGU_MASTERY_BUFF, secs(5.0));
    s.hero(mk).hold();
    s.hero(mk).control(mk, ControlKind::Disarm, secs(10.0));

    let mark = s.checkpoint();
    s.hero(mk)
        .cast_on(AbilityId::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.wait_until(secs(2.5), "Wukong soldiers strike foe", |s| {
        s.events_for(mk).since(mark).damaged(foe).count() >= 1
    });
    assert!(
        s.view(mk).has_effect(EffectId::JINGU_MASTERY_BUFF),
        "Wukong soldiers must not spend owner's Jingu buff"
    );
    // End Wukong's Command by leaving the ring, return, and verify MK still holds all 4 empowered Jingu charges!
    s.hero(mk).at(ARENA_WEST + Vec2::from_ints(1200, 0)).hold();
    s.wait_for_effect_end(mk, EffectId::WUKONGS_COMMAND_BUFF, secs(0.6));
    s.hero(mk).at(ARENA_WEST).hold();
    s.wait_for_status_end(mk, StatusFlags::DISARMED, secs(11.0));
    let jmark = s.checkpoint();
    s.hero(mk).attack(foe);
    s.wait_for_effect_end(mk, EffectId::JINGU_MASTERY_BUFF, secs(5.0));
    s.hero(mk).hold();
    assert_eq!(
        s.events_for(mk)
            .since(jmark)
            .damaged(foe)
            .by_attack()
            .count(),
        4,
        "Wukong soldiers must not spend any of owner's 4 Jingu charges"
    );

    // Transfiguration uses the ultimate button slot targeted on a ring soldier position (inner ring at +300,0).
    s.hero(mk).refresh_hero(true, true);
    let ult_slot = s.view(mk).ability_slot(AbilityId::WUKONGS_COMMAND);
    s.hero(mk)
        .cast_on(AbilityId::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    let soldier_spot = ARENA_WEST + Vec2::from_ints(300, 0);
    assert_eq!(
        s.view(mk).ability_slot(AbilityId::TRANSFIGURATION),
        ult_slot,
        "Transfiguration occupies the ultimate button while Wukong's Command is active"
    );
    s.wait_until(
        secs(2.0),
        "Transfiguration initial cooldown finishes",
        |s| {
            s.view(mk)
                .ability_cooldown_remaining(AbilityId::TRANSFIGURATION)
                == secs(0.0)
        },
    );
    s.hero(mk).order(Order::Cast {
        slot: ult_slot,
        target: Target::Pos(soldier_spot),
    });
    s.wait_for_effect(mk, EffectId::WUKONGS_COMMAND_SOLDIER, secs(1.0));
    assert!(s.view(mk).pos.within(soldier_spot, Fixed::from_int(80)));
    assert!(s.view(mk).is_invulnerable());
}

#[test]
fn mischief_grants_damage_only_immunity_while_hex_and_ravage_stun_apply() {
    // Part 1: Mischief blocks damage for 0.1s while Lion Hex still applies, then damage lands after.
    {
        let (mut s, [mk, lion]) =
            TestServer::arena_duel_held(HeroId::MONKEY_KING, HeroId::LION, 200);
        s.hero(lion)
            .level(6)
            .learn(AbilityId::HEX, 1)
            .item("item_dagon");
        s.hold_and_disarm_all(&[mk, lion], secs(15.0));

        s.hero(mk).cast(AbilityId::MISCHIEF).until_cast();
        assert!(!s.view(mk).is_invulnerable());
        let hp0 = s.view(mk).hp;
        s.hero(lion).use_item_on("item_dagon", mk).until_completed();
        assert_eq!(s.view(mk).hp, hp0, "Mischief blocks damage during 0.1s");
        s.hero(lion).cast_on(AbilityId::HEX, mk).until_cast();
        assert!(s.view(mk).has_status(StatusFlags::HEXED));

        s.advance(secs(0.15));
        s.hero(lion).refresh_hero(true, true);
        s.hero(lion).use_item_on("item_dagon", mk).until_hit();
        assert!(s.view(mk).hp < hp0);
    }

    // Part 2: Tidehunter Ravage stuns MK right through Mischief's 0.1s damage immunity.
    {
        let (mut s, [mk, tide]) =
            TestServer::arena_duel_held(HeroId::MONKEY_KING, HeroId::TIDEHUNTER, 80);
        s.hero(tide).level(6).learn(AbilityId::RAVAGE, 1);
        s.hold_and_disarm_all(&[mk, tide], secs(10.0));

        s.hero(mk).cast(AbilityId::MISCHIEF).until_cast();
        s.hero(tide).cast(AbilityId::RAVAGE).until_cast();
        s.wait_for_status(mk, StatusFlags::STUNNED, secs(0.5));
    }
}

#[test]
fn mischief_conceals_identity_talents_sighting_stats_and_aggro() {
    let (mut s, [mk, foe]) =
        TestServer::arena_duel_held(HeroId::MONKEY_KING, bota_proto::HeroId::PUDGE, 450);
    s.hero(mk)
        .level(10)
        .learn(AbilityId::BOUNDLESS_STRIKE, 4)
        .learn(AbilityId::TREE_DANCE, 4)
        .learn(AbilityId::WUKONGS_COMMAND, 1)
        .talent(TalentSlot(0));
    s.hold_and_disarm_all(&[mk, foe], secs(15.0));

    let before = s.view_of(foe);
    let founding_id = before
        .players
        .iter()
        .find(|p| p.slot == SlotId(0))
        .and_then(|p| p.unit)
        .expect("MK visible before Mischief");
    let before_seen_at = before.players[0].seen_at;
    let before_level = before.players[0].level;
    assert!(!before.talents.iter().any(|t| t.slot == SlotId(0)));
    assert!(s.view_of(mk).talents.iter().any(|t| t.slot == SlotId(0)));

    // Disguise FIRST, then level up while disguised: Dire must see an alias EntityId with melee
    // creep stats and stale PlayerView::seen_at/level.
    s.hero(mk).cast(AbilityId::MISCHIEF).until_cast();
    s.hero(mk).level(12);
    s.advance(secs(0.1));

    let disguised = s.view_of(foe);
    let unit = disguised
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("disguised MK projected as melee creep");
    assert_ne!(
        unit.id, founding_id,
        "Mischief must allocate an alias EntityId"
    );
    assert!(disguised.players[0].unit.is_none());
    assert!(!disguised.talents.iter().any(|t| t.slot == SlotId(0)));
    assert_eq!(
        (disguised.players[0].seen_at, disguised.players[0].level),
        (before_seen_at, before_level),
        "PlayerView::seen_at and level must not update while disguised"
    );
    assert!(!disguised.aggro.iter().any(|a| a.unit == unit.id));

    let creep = &bota_core::MELEE_CREEP;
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
            creep.max_hp,
            creep.max_hp,
            creep.max_mana,
            creep.max_mana,
            Fixed::from_int(creep.move_speed),
            Fixed::from_int(creep.armor),
            Fixed::from_int(creep.collision),
            Fixed::from_int(creep.bound),
        )
    );
}

#[test]
fn primal_spring_early_accepts_a_point_while_preserving_the_original_landing() {
    let (mut s, [mk, foe]) =
        TestServer::arena_duel_held(HeroId::MONKEY_KING, bota_proto::HeroId::PUDGE, 600);
    s.hero(mk).level(15).learn(AbilityId::TREE_DANCE, 4);
    s.hold_and_disarm_all(&[mk, foe], secs(15.0));

    let tree = ARENA_WEST + Vec2::from_ints(220, 0);
    s.plant_tree(mk, tree);
    let target = s.view(foe).pos;

    s.hero(mk).cast_on(AbilityId::TREE_DANCE, tree).until_cast();
    s.wait_for_effect(mk, EffectId::TREE_DANCE_PERCH, secs(1.5));

    s.hero(mk).cast_on(AbilityId::PRIMAL_SPRING, target);
    s.wait_until(secs(0.6), "Primal Spring channeling", |s| {
        s.view(mk).channel.is_some()
    });
    s.advance(secs(0.25));

    // Send PRIMAL_SPRING_EARLY with cursor point = tree: ends channel and still lands at `target`!
    let early_slot = s.view(mk).ability_slot(AbilityId::PRIMAL_SPRING_EARLY);
    s.hero(mk).order(Order::Cast {
        slot: early_slot,
        target: Target::Pos(tree),
    });
    s.wait_until(secs(0.2), "early release ends channel", |s| {
        s.view(mk).channel.is_none()
    });
    s.wait_until(secs(1.5), "MK lands at original target", |s| {
        s.view(mk).forced.is_none() && s.view(mk).pos.within(target, Fixed::from_int(40))
    });
    let _ = AbilitySlot(0);
}

#[test]
fn controlled_ghost_damage_locks_monkey_kings_tree_dance() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    use std::time::Duration;

    let (mut s, [axe, mk]) = TestServer::builder()
        .arena_defaults()
        .seed(3)
        .master_key([3; 32])
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_helm_of_the_dominator"),
            SeatSpec::dire(HeroId::MONKEY_KING)
                .at(ARENA_EAST)
                .learn(AbilityId::TREE_DANCE, 1),
        ])
        .build();
    let at = ARENA_WEST + Vec2::from_ints(200, 0);
    let ghost = s.spawn_demo_neutral_at(axe, NeutralKind::Ghost, at);
    s.hero(axe).at(at + Vec2::from_ints(40, 0)).face_toward(at);
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", ghost)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Ghost converted", |srv| {
        srv.find_unit(axe, |u| {
            u.neutral_creep == Some(NeutralKind::Ghost.id()) && u.team == Team::Radiant
        })
        .is_some()
    });
    let dom = s.require_unit(axe, |u| {
        u.neutral_creep == Some(NeutralKind::Ghost.id()) && u.team == Team::Radiant
    });
    let gpos = s.unit_view(dom).pos;
    s.disarm_all(&[axe, mk], secs(10.0));
    s.hero(mk).at(gpos + Vec2::from_ints(220, 0));
    assert_eq!(
        s.view(mk).ability_cooldown_remaining(AbilityId::TREE_DANCE),
        Duration::ZERO
    );
    s.unit(dom).attack(mk).until_hit_within(secs(3.0));
    assert_eq!(
        s.view(mk).ability_cooldown_remaining(AbilityId::TREE_DANCE),
        secs(3.0)
    );
}

/// S09-41: Mischief disguise hides `AggroView` in replay (`TeamProjector`) and `LevelUp` live.
#[test]
fn mischief_disguise_hides_aggro_in_replay_and_level_up_live() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ServerMsg;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_replay::project::TeamProjector;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let mk_spot = ARENA_WEST + Vec2::from_ints(450, 0);
    let (mut s, [axe, mk]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::MONKEY_KING).at(mk_spot),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));

    // Spawn a Radiant creep right beside Monkey King to trigger aggressive stance without revealing Mischief.
    let _creep = s.spawn_wave_creep_at(axe, false, mk_spot + Vec2::from_ints(-100, 0));
    s.hero(mk).cast(AbilityId::MISCHIEF).until_cast();
    s.wait_for_effect(mk, EffectId::MISCHIEF_TRANSFORM, secs(1.0));
    s.advance(ms(150));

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

    let mark = s.checkpoint();
    s.hero(mk).experience(500);
    s.advance(ms(100));
    assert!(
        !s.events_for(axe)
            .since(mark)
            .raw()
            .iter()
            .any(|ev| matches!(ev.kind, EventKind::LevelUp { unit, .. } if unit == mk_rad_id)),
        "live Radiant events must not emit LevelUp naming Mischief-disguised MK"
    );

    let mut projector = TeamProjector::new(Team::Radiant);
    let mut leaked_aggro = false;
    for record in s.replay_records() {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(&record) {
            for agg in &view.aggro {
                if view
                    .unit(agg.unit)
                    .is_some_and(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
                {
                    leaked_aggro = true;
                }
            }
        }
    }
    assert!(
        !leaked_aggro,
        "TeamProjector must strip AggroView from Mischief-disguised MK"
    );
}

#[test]
fn monkey_king_boundless_strike_hits_tormentor() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [mk, _axe]) = ScenarioBuilder::new()
        .map(bota_core::DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(ARENA)
                .learn(Ab::BOUNDLESS_STRIKE, 1)
                .item("item_rapier"),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    s.start_game();
    s.set_game_time(900);
    s.advance(ms(200));
    let tpos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("Tormentor spawned at 15:00")
        .pos;
    s.hero(mk).at(tpos + Vec2::from_ints(-250, 0)).stop();
    s.advance(ms(150));
    let tormentor_id = s
        .view_of(mk)
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("MK sees Tormentor")
        .id;
    let m0 = s.checkpoint();
    s.hero(mk).cast_on(Ab::BOUNDLESS_STRIKE, tpos).until_cast();
    s.advance(secs(1.0));
    assert!(
        s.events_for(mk)
            .since(m0)
            .damaged_unit(tormentor_id)
            .by(Inflictor::Ability(Ab::BOUNDLESS_STRIKE))
            .any(),
        "Boundless Strike must hit Tormentor"
    );
}

#[test]
fn monkey_king_transfiguration_disjoints_projectiles() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::ControlKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [mk, vs]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(ARENA)
                .level(6)
                .learn(Ab::WUKONGS_COMMAND, 1),
            SeatSpec::dire(HeroId::VENGEFUL_SPIRIT)
                .at(arena_east(600))
                .learn(Ab::MAGIC_MISSILE, 1),
        ])
        .build();
    s.hero(mk).control(mk, ControlKind::Disarm, secs(20.0));
    s.hero(vs).control(vs, ControlKind::Disarm, secs(20.0));
    s.hero(mk).cast_on(Ab::WUKONGS_COMMAND, ARENA).until_cast();
    s.advance(secs(1.2));
    s.hero(mk).at(ARENA).stop();
    s.hero(vs).at(arena_east(620)).stop();
    s.advance(ms(100));

    let hp0 = s.view(mk).hp;
    let m0 = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, mk);
    s.wait_until(secs(1.0), "Magic Missile mid-flight", |s| {
        s.view_of(mk)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::MAGIC_MISSILE)))
    });
    s.hero(mk)
        .cast_on(Ab::TRANSFIGURATION, arena_east(300))
        .until_effect(mk, Ef::WUKONGS_COMMAND_SOLDIER);
    assert!(
        !s.view_of(mk)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::MAGIC_MISSILE))),
        "Transfiguration disjoints Magic Missile immediately on swap"
    );
    s.advance(secs(1.5));
    assert_eq!(
        s.events_for(mk)
            .since(m0)
            .damaged(mk)
            .by(Inflictor::Ability(Ab::MAGIC_MISSILE))
            .total(),
        0
    );
    assert!(s.view(mk).hp >= hp0);
}

#[test]
fn monkey_king_tree_dance_leap_interrupted_by_root() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const MID_OPEN: Vec2 = Vec2::from_ints(9000, 9000);

    let (mut s, [mk, cm]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(MID_OPEN)
                .learn(Ab::TREE_DANCE, 1),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(MID_OPEN + Vec2::from_ints(1200, 0))
                .learn(Ab::FROSTBITE, 1),
        ])
        .build();
    let tree_a = MID_OPEN + Vec2::from_ints(-180, 0);
    let tree_b = MID_OPEN + Vec2::from_ints(320, 0);
    s.plant_tree(mk, tree_a);
    s.hero(mk).at(MID_OPEN + Vec2::from_ints(180, 0));
    s.plant_tree(mk, tree_b);
    s.hero(mk).at(MID_OPEN + Vec2::from_ints(-300, 0)).stop();
    s.advance(ms(100));

    s.hero(mk).cast_on(Ab::TREE_DANCE, tree_a).until_cast();
    s.wait_until(
        secs(2.5),
        "MK perched on Tree A and Tree Dance ready",
        |s| s.view(mk).has_effect(Ef::TREE_DANCE_PERCH) && s.view(mk).ability_ready(Ab::TREE_DANCE),
    );
    s.hero(mk).cast_on(Ab::TREE_DANCE, tree_b);
    s.hero(cm).at(MID_OPEN + Vec2::from_ints(100, 150)).stop();
    s.advance(ms(100));
    s.hero(cm).cast_on(Ab::FROSTBITE, mk).until_cast();
    s.advance(secs(1.2));
    assert!(
        !s.view(mk).has_effect(Ef::TREE_DANCE_PERCH),
        "Rooting Monkey King mid-Tree Dance leap interrupts the leap"
    );
}

/// H2-146: Monkey King Boundless Strike hitting 3 enemy heroes spends only ONE Jingu Mastery charge
/// (live Dota 7.42a confirmed: 4 -> 3, NOT 4 -> 1).
#[test]
fn monkey_king_boundless_strike_spends_single_jingu_charge() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [mk, axe, sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(12)
            .skills(&[
                (AbilityId::BOUNDLESS_STRIKE, 4),
                (AbilityId::JINGU_MASTERY, 4),
            ])
            .item("item_moon_shard"),
        Seat::dire(HeroId::AXE).east(180).level(12),
        Seat::dire(HeroId::SVEN).east(350).level(12),
        Seat::dire(HeroId::LION).east(520).level(12),
    ])
    .immortal_heroes(true)
    .build();

    // Build 4 Jingu Mastery stacks by attacking Axe 4 times.
    s.hero(mk).attack(axe);
    s.wait_for_effect(mk, EffectId::JINGU_MASTERY_BUFF, secs(10.0));
    s.hero(mk).stop();

    s.hero(mk)
        .cast_on(AbilityId::BOUNDLESS_STRIKE, arena_east(520))
        .until_cast();
    s.hero(mk).stop();
    s.wait_effect(axe, EffectId::BOUNDLESS_STRIKE_STUN);
    s.expect_effect(sven, EffectId::BOUNDLESS_STRIKE_STUN);
    s.expect_effect(lion, EffectId::BOUNDLESS_STRIKE_STUN);
    s.expect_effect(mk, EffectId::JINGU_MASTERY_BUFF);

    // Count remaining Jingu Mastery buffed attacks on Axe until JINGU_MASTERY_BUFF drops:
    // 4 initial charges - 1 spent on Boundless Strike = exactly 3 remaining charges.
    let remaining_charges = s
        .measure(mk, |s| {
            s.hero(mk).attack(axe);
            s.wait_effect_end(mk, EffectId::JINGU_MASTERY_BUFF);
        })
        .damaged(axe)
        .by_attack()
        .count();
    assert_eq!(
        remaining_charges, 3,
        "Boundless Strike hitting 3 heroes left {remaining_charges} Jingu charges instead of 3 (H2-146)"
    );
}
