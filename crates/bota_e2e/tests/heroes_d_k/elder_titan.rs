//! Black-box causal end-to-end tests for Elder Titan (`npc_dota_hero_elder_titan`, Dota 7.42a).

use bota_proto::{
    AbilityId, DamageKind, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId, SlotId,
    StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, ms, secs};

#[test]
fn elder_titan_l1_stats_momentum_innate_break_and_l25l_as() {
    let (mut s, [et, sd, second]) =
        TestServer::arena_vs_two(HeroId::ELDER_TITAN, HeroId::SHADOW_DEMON, HeroId::SVEN);
    s.hero(sd)
        .level(6)
        .at(arena_east(120))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(20.0));
    s.hero(second).at(arena_east(220)).disarm_self(secs(20.0));

    let v = s.view(et);
    assert_eq!(v.move_speed, Fixed::from_int(305));
    assert_eq!(v.attack_range, Fixed::from_int(150));
    let armor_no_boots = v.armor;

    // Boots of Speed (+45 MS) -> Momentum grants bonus armor.
    s.hero(et).item(ItemId::BOOTS);
    assert!(
        s.view(et).armor > armor_no_boots,
        "Momentum must grant bonus armor from bonus MS"
    );

    // Break suppresses Momentum armor bonus.
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, et)
        .until_cast();
    s.wait_for_status(et, StatusFlags::BROKEN, secs(2.0));
    assert_eq!(s.view(et).armor, armor_no_boots);
    s.wait_for_status_end(et, StatusFlags::BROKEN, secs(10.0));

    // L25L (+40% bonus MS as attack speed) increases attack speed.
    s.hero(et).level(25);
    let as_before = s.view(et).attack_speed;
    s.hero(et).talent(TalentSlot(6));
    assert!(s.view(et).attack_speed > as_before);

    // L10R +40% Cleave cleaves behind primary target.
    s.hero(et).talent(TalentSlot(1));
    let mark = s.checkpoint();
    s.hero(et).attack(sd).until_hit();
    assert!(
        s.events_for(et).since(mark).damaged(second).any(),
        "L10R +40% Cleave must cleave enemy behind target"
    );
}

#[test]
fn elder_titan_echo_stomp_dual_damage_sleep_wake_and_shard_teleport() {
    let (mut s, [et, foe, far_foe]) =
        TestServer::arena_vs_two(HeroId::ELDER_TITAN, HeroId::PUDGE, HeroId::SVEN);
    s.hero(et)
        .level(15)
        .skills(&[
            (AbilityId::ECHO_STOMP, 4),
            (AbilityId::ANCESTRAL_SPIRIT, 4),
            (AbilityId::EARTH_SPLITTER, 2),
        ])
        .talent(TalentSlot(0))
        .talent(TalentSlot(2))
        .shard();
    s.hero(foe).at(arena_east(200)).disarm_self(secs(20.0));
    s.hero(far_foe)
        .level(25)
        .at(arena_east(700))
        .disarm_self(secs(20.0));

    // Deploy Astral Spirit at +700 and enable Echo Stomp Shard autocast.
    s.hero(et)
        .cast_on(AbilityId::ANCESTRAL_SPIRIT, arena_east(700))
        .until_cast()
        .toggle_auto(AbilityId::ECHO_STOMP);
    s.advance(ms(400));

    let mark = s.checkpoint();
    s.hero(et)
        .cast(AbilityId::ECHO_STOMP)
        .until_effect(foe, EffectId::ECHO_STOMP_SLEEP);
    assert!(s.view(far_foe).has_effect(EffectId::ECHO_STOMP_SLEEP));
    assert!(s.events_for(et).since(mark).damaged(foe).any());
    assert!(s.events_for(et).since(mark).damaged(far_foe).any());

    // Shard reduces Echo Stomp L4 CD by 2s (11s -> 9s = 270 ticks).
    let cd = s.view(et).ability(AbilityId::ECHO_STOMP).cooldown_left;
    assert!((220..=270).contains(&cd), "expected Shard 9s CD, got {cd}");

    // Shard autocast teleported ET to Astral Spirit's position.
    assert!(
        s.view(et).pos.x > ARENA_WEST.x + Fixed::from_int(500),
        "Shard Echo Stomp autocast must teleport ET to Astral Spirit"
    );

    // After initial 0.2s stun, small hero damage (< 460 wake limit) does NOT wake; large damage wakes.
    s.advance(ms(350));
    s.hero(et).item(ItemId::DAGON_5);
    s.hero(et).attack(far_foe).until_hit();
    s.hero(et).stop();
    assert!(s.view(far_foe).has_effect(EffectId::ECHO_STOMP_SLEEP));
    s.hero(et).use_item_on(ItemId::DAGON_5, far_foe).until_hit();
    s.advance(ms(100));
    assert!(s.is_alive(far_foe));
    assert!(!s.view(far_foe).has_effect(EffectId::ECHO_STOMP_SLEEP));
}

#[test]
fn elder_titan_astral_spirit_move_return_buffs_and_scepter_immunity() {
    let (mut s, [et, foe]) = TestServer::arena_duel(HeroId::ELDER_TITAN, HeroId::PUDGE);
    // Place on dry ground (north of stream) so Wandering Waters stream bonus does not alter MS.
    let base_pos = Vec2::from_ints(8000, 5600);
    s.hero(et)
        .at(base_pos)
        .level(20)
        .skills(&[
            (AbilityId::ECHO_STOMP, 4),
            (AbilityId::ANCESTRAL_SPIRIT, 4),
            (AbilityId::EARTH_SPLITTER, 3),
        ])
        .talent(TalentSlot(3))
        .talent(TalentSlot(5))
        .scepter();
    s.hero(foe)
        .at(base_pos + Vec2::from_ints(500, 0))
        .disarm_self(secs(20.0));

    let dmg_before = s.view(et).attack_damage;
    let ms_before = s.view(et).move_speed;
    let mark = s.checkpoint();

    s.hero(et)
        .cast_on(
            AbilityId::ANCESTRAL_SPIRIT,
            base_pos + Vec2::from_ints(200, 0),
        )
        .until_cast();
    let et_slot = SlotId(et.index() as u8);
    s.wait_until(secs(1.0), "Astral Spirit spawns", |s| {
        s.view_of(et).units.iter().any(|u| {
            u.owner == Some(et_slot) && u.id != s.view(et).id && u.kind != UnitKind::Courier
        })
    });
    let spirit_id = s
        .view_of(et)
        .units
        .iter()
        .find(|u| u.owner == Some(et_slot) && u.id != s.view(et).id && u.kind != UnitKind::Courier)
        .expect("spirit")
        .id;
    let spirit = s.unit_handle(et, spirit_id);

    // Move Astral Spirit through foe -> deals Magical pass-through damage.
    s.unit(spirit)
        .move_to(base_pos + Vec2::from_ints(500, 0))
        .until_arrived();
    assert!(
        s.events_for(et).since(mark).damaged(foe).any(),
        "Astral Spirit pass-through must deal damage"
    );

    // Recall Spirit -> grants bonus damage (+110), MS (+10.5%), and Scepter Debuff Immunity!
    s.hero(et)
        .cast(AbilityId::RETURN_SPIRIT)
        .until_effect(et, EffectId::ANCESTRAL_SPIRIT_BUFF);
    assert!(s.view(et).has_effect(EffectId::ANCESTRAL_SPIRIT_IMMUNITY));
    assert!(s.view(et).is_debuff_immune());
    assert_eq!(s.view(et).attack_damage, dmg_before + 110);
    assert_eq!(s.view(et).move_speed, ms_before.mul_ratio(1105, 1000));
}

#[test]
fn elder_titan_natural_order_dual_aura_base_armor_and_mr_break_and_talent() {
    let (mut s, [et, foe, mid_foe]) =
        TestServer::arena_vs_two(HeroId::ELDER_TITAN, HeroId::PUDGE, HeroId::SVEN);
    s.hero(foe).at(arena_east(250)).disarm_self(secs(20.0));
    s.hero(mid_foe).at(arena_east(450)).disarm_self(secs(20.0));
    let mr_before = s.view(foe).magic_resist;
    assert!(s.view(foe).armor > Fixed::ZERO && mr_before > Fixed::ZERO);

    s.hero(et).level(20).skills(&[
        (AbilityId::ANCESTRAL_SPIRIT, 4),
        (AbilityId::NATURAL_ORDER, 4),
    ]);
    s.wait_for_effect(foe, EffectId::NATURAL_ORDER_ARMOR, secs(0.5));
    assert!(s.view(foe).has_effect(EffectId::NATURAL_ORDER_MAGIC_RESIST));
    assert_eq!(s.view(foe).armor, Fixed::ZERO);
    assert_eq!(s.view(foe).magic_resist, Fixed::ZERO);

    // Send Spirit far away: foe near ET keeps armor strip, but MR aura moves to Spirit.
    s.hero(et)
        .cast_on(AbilityId::ANCESTRAL_SPIRIT, arena_east(900))
        .until_cast();
    s.wait_for_effect_end(foe, EffectId::NATURAL_ORDER_MAGIC_RESIST, secs(1.5));
    assert_eq!(s.view(foe).armor, Fixed::ZERO);
    assert_eq!(s.view(foe).magic_resist, mr_before);

    // L20L (+150 Natural Order radius -> 525) reaches mid_foe at 450u.
    s.hero(et).talent(TalentSlot(4));
    s.wait_for_effect(mid_foe, EffectId::NATURAL_ORDER_ARMOR, secs(0.5));
}

#[test]
fn elder_titan_earth_splitter_delay_pull_slow_bkb_pierce_and_teardown() {
    let (mut s, [et, foe]) = TestServer::arena_duel(HeroId::ELDER_TITAN, HeroId::PUDGE);
    s.hero(et)
        .level(25)
        .skills(&[(AbilityId::EARTH_SPLITTER, 3)])
        .talent(TalentSlot(7));
    s.hero(foe)
        .at(Vec2::from_ints(
            ARENA_WEST.x.to_int() + 500,
            ARENA_WEST.y.to_int() + 200,
        ))
        .disarm_self(secs(15.0))
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();

    let before_x = s.view(foe).pos.x;
    let mark = s.checkpoint();
    s.hero(et)
        .cast_on(AbilityId::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    // L25R -60s CD: 90s -> 30s (900 ticks).
    let cd = s.view(et).ability(AbilityId::EARTH_SPLITTER).cooldown_left;
    assert!((895..=900).contains(&cd), "expected 30s CD, got {cd}");

    s.wait_for_effect(foe, EffectId::EARTH_SPLITTER, secs(4.0));
    assert!(s.events_for(et).since(mark).damaged(foe).total() > 100);
    assert_eq!(
        s.view(foe).pos,
        Vec2 {
            x: before_x,
            y: ARENA_WEST.y,
        },
        "Earth Splitter must pull BKB enemy onto crack line"
    );

    // ResetHero tears down in-flight Earth Splitter cleanly.
    s.hero(et)
        .refresh()
        .cast_on(AbilityId::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    s.hero(et).reset_hero();
    let mark_post = s.checkpoint();
    s.advance(secs(3.5));
    assert_eq!(
        s.events_for(et)
            .since(mark_post)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::EARTH_SPLITTER))
            .total(),
        0
    );
}

#[test]
fn natural_order_keeps_the_deployed_spirits_aura_during_break() {
    let (mut s, [et, foe, sd]) =
        TestServer::arena_vs_two(HeroId::ELDER_TITAN, HeroId::PUDGE, HeroId::SHADOW_DEMON);
    s.hero(et).level(20).skills(&[
        (AbilityId::ANCESTRAL_SPIRIT, 4),
        (AbilityId::NATURAL_ORDER, 4),
    ]);
    s.hero(foe).at(arena_east(900)).disarm_self(secs(20.0));
    s.hero(sd)
        .level(6)
        .at(arena_east(250))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(20.0));

    s.hero(et)
        .cast_on(AbilityId::ANCESTRAL_SPIRIT, arena_east(900))
        .until_cast();
    s.wait_for_effect(foe, EffectId::NATURAL_ORDER_MAGIC_RESIST, secs(1.0));

    // Break ET: deployed Spirit keeps stripping foe's MR while ET's armor aura is suppressed.
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, et)
        .until_cast();
    s.wait_for_status(et, StatusFlags::BROKEN, secs(2.0));
    s.advance(ms(500));
    assert!(s.view(foe).has_effect(EffectId::NATURAL_ORDER_MAGIC_RESIST));
    assert_eq!(s.view(foe).magic_resist, Fixed::ZERO);
    assert!(!s.view(foe).has_effect(EffectId::NATURAL_ORDER_ARMOR));
}

#[test]
fn echo_stomp_draft_without_astral_spirit_fires_both_damage_types() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::ECHO_STOMP,
                AbilityId::NATURAL_ORDER,
                AbilityId::BREATHE_FIRE,
            ],
            AbilityId::EARTH_SPLITTER,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s, [et, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::ELDER_TITAN)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::ECHO_STOMP, 4)
                .learn(AbilityId::NATURAL_ORDER, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(200)),
        ])
        .build();
    s.hero(foe).disarm_self(secs(10.0));

    let mark = s.checkpoint();
    s.hero(et)
        .cast(AbilityId::ECHO_STOMP)
        .until_effect(foe, EffectId::ECHO_STOMP_SLEEP);
    assert!(
        s.events_for(et)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ECHO_STOMP))
            .kind(DamageKind::Physical)
            .any()
    );
    assert!(
        s.events_for(et)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ECHO_STOMP))
            .kind(DamageKind::Magical)
            .any()
    );
    assert!(s.view(foe).has_effect(EffectId::NATURAL_ORDER_ARMOR));
    assert!(!s.view(foe).has_effect(EffectId::NATURAL_ORDER_MAGIC_RESIST));
}

#[test]
fn undeployed_learned_spirit_supplies_native_magical_stomp() {
    let (mut s, [et, foe]) = TestServer::arena_duel(HeroId::ELDER_TITAN, HeroId::PUDGE);
    s.hero(et).level(20).skills(&[
        (AbilityId::ECHO_STOMP, 4),
        (AbilityId::ANCESTRAL_SPIRIT, 4),
        (AbilityId::NATURAL_ORDER, 4),
    ]);
    s.hero(foe)
        .level(20)
        .at(arena_east(200))
        .disarm_self(secs(20.0));

    // 1. Learned Spirit undeployed -> both Physical & Magical stomp fire at ET.
    let mark1 = s.checkpoint();
    s.hero(et)
        .cast(AbilityId::ECHO_STOMP)
        .until_effect(foe, EffectId::ECHO_STOMP_SLEEP);
    assert!(
        s.events_for(et)
            .since(mark1)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ECHO_STOMP))
            .kind(DamageKind::Physical)
            .any()
    );
    assert!(
        s.events_for(et)
            .since(mark1)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ECHO_STOMP))
            .kind(DamageKind::Magical)
            .any()
    );

    // 2. Deploy and return Spirit, then Echo Stomp again -> both components still fire.
    s.hero(et)
        .cast_on(
            AbilityId::ANCESTRAL_SPIRIT,
            Vec2::from_ints(ARENA_WEST.x.to_int(), ARENA_WEST.y.to_int() + 500),
        )
        .until_cast();
    s.advance(ms(500));
    s.hero(et)
        .cast(AbilityId::RETURN_SPIRIT)
        .until_effect(et, EffectId::ANCESTRAL_SPIRIT_BUFF);
    s.hero(et).refresh();
    s.hero(foe).at(arena_east(200)).refresh();
    s.wait_for_effect_end(foe, EffectId::ECHO_STOMP_SLEEP, secs(6.0));
    let mark2 = s.checkpoint();
    s.hero(et)
        .cast(AbilityId::ECHO_STOMP)
        .until_effect(foe, EffectId::ECHO_STOMP_SLEEP);
    assert!(
        s.events_for(et)
            .since(mark2)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ECHO_STOMP))
            .kind(DamageKind::Physical)
            .any()
    );
    assert!(
        s.events_for(et)
            .since(mark2)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ECHO_STOMP))
            .kind(DamageKind::Magical)
            .any()
    );
}

#[test]
fn a_drafted_meepo_clone_carries_its_own_natural_order() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::ECHO_STOMP,
                AbilityId::ANCESTRAL_SPIRIT,
                AbilityId::NATURAL_ORDER,
            ],
            AbilityId::DIVIDED_WE_STAND,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s, [axe, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::NATURAL_ORDER, 1)
                .learn(AbilityId::DIVIDED_WE_STAND, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
        ])
        .build();
    s.hero(foe).disarm_self(secs(10.0));

    let clone = s.require_unit(axe, |u| {
        u.team == Team::Radiant && u.id != s.view(axe).id && u.kind == UnitKind::Hero
    });
    assert_eq!(
        s.unit_view(clone).ability_level(AbilityId::NATURAL_ORDER),
        Some(1)
    );

    // Move prime Axe far away while keeping clone next to foe.
    s.unit(clone).at(arena_east(200));
    s.hero(axe).at(arena_east(-4000));
    s.advance(ms(150));
    assert!(
        s.view(foe).has_effect(EffectId::NATURAL_ORDER_ARMOR),
        "drafted Meepo clone carries its own Natural Order aura"
    );
}

#[test]
fn elder_titan_astral_spirit_matches_move_speed_with_and_without_wind_lace() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::SlotId;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Astral Spirit matches Elder Titan's move speed with and without Wind Lace.
    for with_lace in [false, true] {
        let (mut s, [et, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::ELDER_TITAN)
                    .at(ARENA)
                    .learn(Ab::ANCESTRAL_SPIRIT, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(800)),
            ])
            .build();
        if with_lace {
            s.hero(et).item(ItemId::WIND_LACE);
        }
        let owner_ms = s.view(et).move_speed;
        s.hero(et)
            .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(250))
            .until_cast();
        s.wait_until(secs(1.0), "Astral Spirit spawns", |s| {
            s.view_of(et).units().any(|u| {
                u.owner == Some(SlotId(0))
                    && u.kind != UnitKind::Hero
                    && u.kind != UnitKind::Courier
            })
        });
        let spirit_ms = s
            .view_of(et)
            .units()
            .find(|u| {
                u.owner == Some(SlotId(0))
                    && u.kind != UnitKind::Hero
                    && u.kind != UnitKind::Courier
            })
            .expect("spirit")
            .move_speed;
        assert_eq!(
            spirit_ms, owner_ms,
            "Astral Spirit matches ET speed (lace={with_lace})"
        );
    }
}

#[test]
fn elder_titan_shard_echo_stomp_does_not_swap_while_frostbitten() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [et, cm]) =
        TestServer::arena_duel_at(HeroId::ELDER_TITAN, HeroId::CRYSTAL_MAIDEN, 250);
    s.hero(et)
        .level(7)
        .shard()
        .skills(&[(AbilityId::ANCESTRAL_SPIRIT, 1), (AbilityId::ECHO_STOMP, 1)])
        .at(ARENA_WEST)
        .disarm_self(secs(10.0))
        .stop();
    s.hero(cm)
        .level(7)
        .skills(&[(AbilityId::FROSTBITE, 4)])
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let stomp_slot = s
        .view(et)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::ECHO_STOMP)
        .expect("Echo Stomp slot") as u8;
    s.hero(et).order(Order::ToggleAuto {
        slot: bota_proto::AbilitySlot(stomp_slot),
    });
    s.hero(et)
        .cast_on(AbilityId::ANCESTRAL_SPIRIT, arena_east(480))
        .until_cast();
    s.hero(cm).cast_on(AbilityId::FROSTBITE, et).until_cast();
    s.wait_for_status(et, StatusFlags::ROOTED, secs(1.0));
    let origin = s.view(et).pos;
    s.hero(et).cast(AbilityId::ECHO_STOMP).until_cast();
    s.wait_for_effect(cm, EffectId::ECHO_STOMP_SLEEP, secs(2.5));
    assert!(s.view(et).has_status(StatusFlags::ROOTED));
    assert_eq!(s.view(et).pos, origin);
}

#[test]
fn elder_titan_echo_stomp_spirit_damage_and_sleep_match_742a() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::DamageKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [et, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::ELDER_TITAN)
                .at(ARENA)
                .level(8)
                .learn(Ab::ECHO_STOMP, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    let mr = s.view(axe).magic_resist;
    let m0 = s.checkpoint();
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(axe, Ef::ECHO_STOMP_SLEEP);
    let sleep_dur = s
        .view(axe)
        .effect_duration(Ef::ECHO_STOMP_SLEEP)
        .expect("Echo Stomp sleep duration");
    assert_eq!(sleep_dur, secs(4.4), "R4 Echo Stomp sleeps for 4.4s");
    s.advance(ms(100));
    let magic_dmg = s
        .events_for(axe)
        .since(m0)
        .damaged(axe)
        .by(Inflictor::Ability(Ab::ECHO_STOMP))
        .kind(DamageKind::Magical)
        .total();
    let expected = 200 * (Fixed::ONE.raw - mr.raw) / Fixed::ONE.raw;
    assert!(
        (magic_dmg - expected).abs() <= 2,
        "R4 Echo Stomp spirit magical damage ~{expected} (200 raw), got {magic_dmg}"
    );
}
