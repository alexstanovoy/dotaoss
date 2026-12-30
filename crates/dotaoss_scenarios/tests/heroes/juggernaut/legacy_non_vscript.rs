//! Legacy non-VScript Juggernaut coverage preserved intact:
//! Healing Ward hits-to-kill (1 bare, 2 with Shard), Omnislash vs enemy tower,
//! Omnislash 150ms grace period with teleporting target, and Bladeform creep-damage reset.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team, UnitKind};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset, east};

#[test]
fn juggernaut_legacy_ward_hits_to_kill_tower_grace_and_creep_bladeform() {
    // 1. Healing Ward dies in 1 hero hit bare, 2 hero hits with Shard!
    let (mut s, [jugg, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(20)
            .learn(Ab::HEALING_WARD, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .items(["item_hyperstone"; 2]),
    ])
    .build();
    let kill_ward_hits = |s: &mut TestServer| {
        let ward = s.require_unit(foe, |u| {
            u.team == Team::Radiant && u.kind == UnitKind::WardCombat
        });
        s.measure(foe, |s| {
            s.hero(foe).attack(ward);
            s.wait_gone(ward);
            s.hero(foe).stop();
        })
        .damaged_unit(ward.id())
        .by_attack()
        .count()
    };
    s.hero(jugg)
        .cast_on(Ab::HEALING_WARD, arena_east(100))
        .until_cast();
    assert_eq!(kill_ward_hits(&mut s), 1);

    s.hero(jugg)
        .shard()
        .refresh()
        .cast_on(Ab::HEALING_WARD, arena_east(100))
        .until_cast();
    assert_eq!(kill_ward_hits(&mut s), 2);

    // 2. Omnislash does not target enemy towers.
    let (mut st, [jt, axe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(6)
            .learn(Ab::OMNISLASH, 1),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_structures(false)
    .build();
    let tower = st.tower(axe, Team::Dire, 1, 1);
    let (tower_pos, tower_hp0) = (st.unit_view(tower).pos, st.unit_view(tower).hp);
    st.hero(axe).at(east(tower_pos, -140)).set_pools(1, 100);
    st.hero(jt)
        .at(east(tower_pos, -240))
        .cast_on(Ab::OMNISLASH, axe)
        .until_effect(jt, Ef::OMNISLASH);
    st.wait_for_effect_end(jt, Ef::OMNISLASH, 1.4.s());
    assert!(!st.is_alive(axe) && st.unit_view(tower).hp == tower_hp0);

    // 3. Omnislash 150ms grace window picks up a new target before ending.
    let (mut sg, [jg, cm, lina, axeg]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(6)
            .learn(Ab::OMNISLASH, 1),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(120).pools(1, 100),
        Seat::dire(HeroId::LINA).east(150).pools(1, 100),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .build();
    let axe_hp0 = sg.view(axeg).hp;
    sg.hero(jg).cast_on(Ab::OMNISLASH, cm);
    sg.wait_death(cm);
    let t1 = sg.game_time();
    sg.wait_death(lina);
    let interval = sg.game_time().saturating_sub(t1).max(34.ms());
    sg.advance(interval + 67.ms());
    sg.expect_effect(jg, Ef::OMNISLASH);
    let jpos = sg.view(jg).pos;
    sg.hero(axeg).at(east(jpos, 120));
    sg.advance(interval + 170.ms());
    assert!(sg.view(jg).has_effect(Ef::OMNISLASH) && sg.view(axeg).hp < axe_hp0);

    // 4. Bladeform resets on enemy creep damage.
    let (mut sc, [jc, _]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .immortal_heroes(true)
    .build();
    sc.wait_stacks(jc, Ef::BLADEFORM, 1);
    let mark = sc.checkpoint();
    sc.create_creeps(jc, true, arena_east(80));
    sc.wait_until(5.s(), "enemy creep deals damage to Juggernaut", |s| {
        s.events_for(jc).since(mark).damaged(jc).positive().any()
    });
    assert_eq!(sc.view(jc).effect_stacks(Ef::BLADEFORM).unwrap_or(0), 0);
}

#[test]
fn blade_fury_scepter_skips_closer_astral_spirit_and_lands_all_three_attacks() {
    let (mut s, [j, axe, et]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .learn(Ab::BLADE_FURY, 4)
            .scepter()
            .item("item_moon_shard")
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .offset(120, 60)
            .level(25)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::ELDER_TITAN)
            .east(900)
            .level(18)
            .learn(Ab::ANCESTRAL_SPIRIT, 4)
            .passive(),
    ])
    .build();
    s.hero(j).break_passives(10.s());
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_offset(120, 10))
        .until_cast();
    let spirit = s.summoned(
        et,
        Ab::ANCESTRAL_SPIRIT,
        "npc_dota_elder_titan_ancestral_spirit",
        0,
    );
    s.advance(100.ms());
    s.observe_unit(spirit).alive.assert_true();

    let hits = s
        .measure(j, |s| {
            s.hero(j).cast(Ab::BLADE_FURY).until_cast();
            s.hero(j).move_to(arena_offset(320, 0));
            s.advance(1.s());
        })
        .damaged(axe)
        .by_attack()
        .count();
    assert_eq!(
        hits, 3,
        "Scepter Blade Fury must skip closer invulnerable Astral Spirit and land all 3 attacks on Axe"
    );
}
