//! Void Spirit engine/wire/fog/creep/ward/portal checks outside the VScript oracle surface:
//! Intrinsic Edge exact AS bonus, Aether Remnant cast range/Shard creep burn/True Sight vs
//! invisible heroes & Observer Wards/SnY 50% SR/ResetHero, Dissimilate portal steering & outer ring,
//! Resonant Pulse old-pulse origin & barrier amounts vs Quill Spray, Astral Step unseen target &
//! ResetHero, and Ability Draft pool.

use dotaoss_core::{DOTA_ID, exact_attack_speed, move_towards};
use dotaoss_proto::{ModifierSpec, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::VOID_SPIRIT)
}

fn eastward(origin: Vec2) -> Target {
    Target::Vector {
        start: origin,
        end: east(origin, 100),
    }
}

#[test]
fn void_spirit_intrinsic_edge_as_aether_remnant_shard_truesight_sny_and_reset() {
    // Intrinsic Edge exact AS bonus under Break (+6.6 AS at L1).
    let (mut s0, [vs0, _]) = duel(me(), pudge_at(500));
    let as0 = exact_attack_speed(s0.view(vs0).as_view());
    s0.break_passives(vs0, 2.s());
    assert_eq!(
        as0 - exact_attack_speed(s0.view(vs0).as_view()),
        Fixed::from_ratio(66, 10)
    );

    // Out-of-range vector cast rejected while rooted + ResetHero cleans up live pull.
    let (mut s, [vs, foe]) = duel(
        me().level(15)
            .learn(Ab::AETHER_REMNANT, 4)
            .talent(TalentSlot::of::<2>()),
        pudge_at(400).item(Item::TOWN_PORTAL_SCROLL),
    );
    s.hero(vs).control(vs, ControlKind::Root, 15.s());
    s.measure(vs, |s| {
        s.hero(vs).cast_on(
            Ab::AETHER_REMNANT,
            Target::Vector {
                start: arena_east(4000),
                end: arena_east(5350),
            },
        );
        s.advance(0.6.s());
    })
    .casts()
    .by_seat(vs)
    .ability(Ab::AETHER_REMNANT)
    .assert_none();
    let rem_pos = ARENA_WEST + Vec2::from_ints(0, -200);
    s.hero(foe)
        .at(ARENA_WEST + Vec2::from_ints(400, -200))
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(Item::TOWN_PORTAL_SCROLL, Vec2::from_ints(15_000, 15_000));
    s.advance(100.ms());
    s.hero(vs)
        .cast_on(Ab::AETHER_REMNANT, eastward(rem_pos))
        .until_effect(foe, Ef::AETHER_REMNANT_PULL);
    // Pull moves victim toward remnant, is Basic-dispellable, and interrupts TP Scroll channel.
    // (Kept here because playerless VScript `ExecuteOrderFromTable` skips attaching
    // `modifier_void_spirit_aether_remnant_pull` in `vscript_oracle`.)
    s.advance(400.ms());
    assert!(s.view(foe).pos.x < ARENA_WEST.x + Fixed::from_int(380));
    s.hero(foe).dispel(false, false);
    s.expect_no_effect(foe, Ef::AETHER_REMNANT_PULL);
    s.advance(3.2.s());
    assert!(s.view(foe).pos.within(ARENA_WEST, Fixed::from_int(600)));

    // ResetHero cleans up an active pull.
    s.hero(vs).refresh_hero(true, true);
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(400, -200));
    s.hero(vs)
        .cast_on(Ab::AETHER_REMNANT, eastward(rem_pos))
        .until_effect(foe, Ef::AETHER_REMNANT_PULL);
    s.hero(vs).reset_hero();
    s.expect_no_effect(foe, Ef::AETHER_REMNANT_PULL);

    // Shard burns creeps every 0.5s (60 dmg) without consuming remnant.
    let (mut sc, [vsc, _]) = duel(
        me().level(10).learn(Ab::AETHER_REMNANT, 4).shard(),
        pudge_at(1200),
    );
    let creep = sc.spawn_demo_melee_creep(vsc, Team::Dire, arena_east(350));
    sc.hero(vsc).stun(creep, 6.s());
    let hp0 = sc.unit_view(creep).hp;
    let hits = sc
        .measure(vsc, |s| {
            s.hero(vsc)
                .cast_on(Ab::AETHER_REMNANT, eastward(arena_east(200)))
                .until_cast();
            s.wait_until(2.s(), "first burn tick", |s| s.unit_view(creep).hp < hp0);
            assert_eq!(hp0 - s.unit_view(creep).hp, 60);
            s.advance(1.2.s());
        })
        .damaged(creep)
        .by(Ab::AETHER_REMNANT)
        .amounts();
    assert!(hits.len() >= 2 && hits.iter().all(|&d| d == 60));

    // Shard True Sight reveals invisible hero (and gaze segment reveals Riki) but NOT Observer Ward.
    let (mut sf, [vsf, foef]) = arena_fog([
        me().level(10).learn(Ab::AETHER_REMNANT, 1).shard(),
        pudge_at(1850).items(["item_invis_sword", "item_ward_observer"]),
    ]);
    let origin = arena_east(300);
    let hidden_at = origin + Vec2::from_ints(200, 125);
    let map = dotaoss_core::map_of(DOTA_ID);
    let ward_at = [(0, 60), (60, 0), (0, -60), (-60, 0), (80, 60)]
        .into_iter()
        .map(|(dx, dy)| hidden_at + Vec2::from_ints(dx, dy))
        .find(|&p| dotaoss_core::ward_placement_allowed(map, p))
        .unwrap_or(hidden_at + Vec2::from_ints(0, 60));
    sf.hero(foef)
        .at(hidden_at)
        .use_item_on(Item::OBSERVER_WARD, ward_at)
        .until_cast()
        .use_item("item_invis_sword")
        .until_cast();
    sf.wait_until(1.s(), "foe invisible", |s| s.view(foef).is_invisible());
    sf.hero(vsf)
        .cast_on(Ab::AETHER_REMNANT, eastward(origin))
        .until_cast()
        .at(arena_east(-3000));
    sf.wait_until(1.2.s(), "watch path reveals invisible hero", |s| {
        s.entity_of(vsf, foef).is_some()
    });
    assert!(
        !sf.view_of(vsf)
            .units()
            .any(|u| u.team == Team::Dire && u.kind == UnitKind::Ward)
    );

    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    let (mut sr, [vsr, riki]) = TestServer::arena([
        me().at(RIVER).level(7).learn(Ab::AETHER_REMNANT, 4).shard(),
        Seat::dire(Hero::RIKI)
            .at(RIVER + Vec2::from_ints(565, -565))
            .level(6)
            .learn(Ab::CLOAK_AND_DAGGER, 1),
    ])
    .with_fog()
    .build();
    sr.advance(5.s());
    let riki_pos = sr.view(riki).pos;
    let rem_start = move_towards(riki_pos, RIVER, Fixed::from_int(620));
    sr.hero(vsr)
        .at(move_towards(rem_start, RIVER, Fixed::from_int(200)));
    sr.advance(100.ms());
    assert!(!sr.can_see_seat(vsr, riki));
    sr.hero(vsr)
        .cast_vector(Ab::AETHER_REMNANT, rem_start, riki_pos)
        .until_cast();
    sr.advance(700.ms());
    sr.hero(vsr).at(Vec2::from_ints(3000, 3000));
    sr.wait_until(1.s(), "gaze segment reveals Riki", |s| {
        s.can_see_seat(vsr, riki)
    });

    // 50% Status Resist halves 1.6s pull to ~0.8s.
    let (mut ss, [vss, foes]) = duel(me().level(10).learn(Ab::AETHER_REMNANT, 4), pudge_at(400));
    ss.hero(vss).apply_modifier(
        foes,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    ss.hero(vss)
        .cast_on(Ab::AETHER_REMNANT, eastward(arena_east(200)))
        .until_effect(foes, Ef::AETHER_REMNANT_PULL);
    let rem_dur = ss
        .view(foes)
        .effect_duration(Ef::AETHER_REMNANT_PULL)
        .expect("pull duration");
    assert!(rem_dur >= 0.7.s() && rem_dur <= 0.9.s());
}

#[test]
fn void_spirit_dissimilate_steering_pulse_origin_quill_spray_astral_unseen_and_ad_pool() {
    // Dissimilate L20R outer ring portal steering.
    let (mut s, [vs, foe]) = arena_facing([
        me().level(25)
            .learn(Ab::DISSIMILATE, 4)
            .talent(TalentSlot::of::<5>())
            .talent(TalentSlot::of::<6>()),
        pudge_at(520),
    ]);
    s.disarm_all(&[vs, foe], 15.s());
    let origin = s.view(vs).pos;
    let rad = (f64::from(s.view(vs).facing.brads) * std::f64::consts::TAU) / 65_536.0;
    let east_portal = origin
        + Vec2::from_ints(
            (520.0 * rad.cos()).round() as i32,
            (520.0 * rad.sin()).round() as i32,
        );
    s.hero(foe).at(east_portal + Vec2::from_ints(0, 150));
    s.hero(vs).cast(Ab::DISSIMILATE).until_cast();
    assert!(s.view(vs).is_out_of_game());
    s.hero(vs).move_to(east_portal);
    s.wait_for_effect_end(vs, Ef::DISSIMILATE_PHASE, 2.s());
    assert!(s.view(vs).pos.within(east_portal, Fixed::from_int(16)));
    assert!(s.view(foe).is_rooted());

    // Resonant Pulse follows Void Spirit on relocation and recasting stacks base barrier (40 + 40 = 80);
    // Quill Spray bypasses physical attack barrier.
    let (mut s2, [vs2, foe2]) = duel(
        me().level(12).learn(Ab::RESONANT_PULSE, 1).scepter(),
        pudge_at(420),
    );
    let hits2 = s2
        .measure(vs2, |s| {
            s.hero(vs2)
                .cast(Ab::RESONANT_PULSE)
                .until_cast()
                .at(arena_east(-1500))
                .refresh_hero(true, false)
                .cast(Ab::RESONANT_PULSE)
                .until_cast();
            s.advance(3.s());
        })
        .damaged(foe2)
        .by(Ab::RESONANT_PULSE)
        .amounts();
    assert_eq!(hits2, Vec::<i32>::new());
    assert_eq!(
        s2.view(vs2).barrier_remaining(Ef::RESONANT_PULSE_BARRIER),
        80
    );

    let (mut sb, [vsb, bb]) = TestServer::arena([
        me().level(18).learn(Ab::RESONANT_PULSE, 4).no_auto_attack(),
        Seat::dire(Hero::BRISTLEBACK)
            .east(150)
            .level(18)
            .learn(Ab::QUILL_SPRAY, 4)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    sb.hero(vsb)
        .cast(Ab::RESONANT_PULSE)
        .until_effect(vsb, Ef::RESONANT_PULSE_BARRIER);
    sb.advance(0.35.s());
    let b0 = sb.view(vsb).barrier_remaining(Ef::RESONANT_PULSE_BARRIER);
    let armor = sb.view(vsb).armor;
    let mark = sb.checkpoint();
    sb.hero(bb).cast(Ab::QUILL_SPRAY).until_hit_on(vsb);
    let exp_q = dotaoss_core::Damage::whole(85)
        .mitigate(Dk::Physical, armor, 0)
        .ceil();
    sb.observe_damage_since(mark, vsb)
        .by_ability(Ab::QUILL_SPRAY)
        .assert_eq(exp_q);
    assert_eq!(
        sb.view(vsb).barrier_remaining(Ef::RESONANT_PULSE_BARRIER),
        b0
    );

    // Astral Step onto unseen invisible unit rejected without spending charge + ResetHero clears mark.
    let (mut sf, [vsf, foef]) = arena_fog([
        me().level(25).learn(Ab::ASTRAL_STEP, 3),
        pudge_at(400).item("item_invis_sword"),
    ]);
    let foe_id = sf.entity_of(vsf, foef).unwrap();
    sf.hero(foef).use_item("item_invis_sword").until_cast();
    sf.wait_until(1.s(), "foe unseen", |s| s.entity_of(vsf, foef).is_none());
    let start_pos = sf.view(vsf).pos;
    sf.hero(vsf)
        .try_cast_on(Ab::ASTRAL_STEP, foe_id)
        .expect_any_rejected();
    assert_eq!(sf.view(vsf).pos, start_pos);
    assert_eq!(sf.view(vsf).ability(Ab::ASTRAL_STEP).charges(), 2);

    let (mut sr, [vsr, foer]) = duel(me().level(25).learn(Ab::ASTRAL_STEP, 3), pudge_at(400));
    sr.hero(vsr)
        .cast_on(Ab::ASTRAL_STEP, arena_east(800))
        .until_cast();
    sr.expect_effect(foer, Ef::ASTRAL_STEP_DEBUFF);
    sr.hero(vsr).reset_hero();
    sr.expect_no_effect(foer, Ef::ASTRAL_STEP_DEBUFF);

    let pool = dotaoss_core::draftable_kit(Hero::VOID_SPIRIT).expect("void spirit ad pool");
    assert_eq!(
        pool.basics,
        [Ab::AETHER_REMNANT, Ab::DISSIMILATE, Ab::RESONANT_PULSE]
    );
    assert_eq!(pool.ultimate, Ab::ASTRAL_STEP);
}
