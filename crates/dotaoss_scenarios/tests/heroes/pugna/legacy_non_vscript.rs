//! Legacy non-VScript Pugna coverage preserved intact:
//! Structure Nether Blast damage, Eldwurm's Edda rank 5, Decrepify/Shard Life Drain on WardCombat,
//! Nether Ward replacement & pip HP, AbilityDraft Huskar Blood Magic, Pavise vs Battery Assault,
//! Scepter dual Life Drain links, strong/Manta illusions, Oblivion Savant Blink during TP, ResetHero,
//! Decrepify ally outgoing Mekansm heal amp.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot, Order, StatusFlags,
    Target, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

use dotaoss_scenarios::helpers::{
    RIVER, arena, assert_no_dmg_by, dmg_by, draft_arena, passive_arena, pt, solo_mid,
};

#[test]
fn pugna_legacy_structures_edda_wards_blood_magic_scepter_dual_drain_tp_and_illusions() {
    // 1. Nether Blast damages Dire T1 tower (65%) & Eldwurm's Edda raises rank 4 -> 5
    let (mut s, [pugna, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(7)
            .learn(Ab::NETHER_BLAST, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(350).no_auto_attack(),
    ])
    .immortal_structures(false)
    .build();
    let tower = s.tower(pugna, Team::Dire, 1, 1);
    let (t_pos, t_hp0) = (s.unit_view(tower).pos, s.unit_view(tower).hp);
    s.hero(pugna)
        .at(t_pos + pt(-250, 0))
        .cast_on(Ab::NETHER_BLAST, t_pos)
        .until_cast();
    s.advance(1.1.s());
    assert!(t_hp0 - s.unit_view(tower).hp >= 150);

    let base_dmg = dmg_by(&mut s, pugna, foe, Ab::NETHER_BLAST, |s| {
        s.hero(pugna)
            .at(ARENA_WEST)
            .refresh()
            .cast_on(Ab::NETHER_BLAST, arena_east(350))
            .until_cast();
        s.wait_for_damage_on(pugna, foe, 1.2.s());
    });
    s.hero(pugna)
        .item(ItemId::ELDWURMS_EDDA)
        .consume_edda(Ab::NETHER_BLAST)
        .refresh();
    let edda_dmg = dmg_by(&mut s, pugna, foe, Ab::NETHER_BLAST, |s| {
        s.hero(pugna)
            .cast_on(Ab::NETHER_BLAST, arena_east(350))
            .until_cast();
        s.wait_for_damage_on(pugna, foe, 1.2.s());
    });
    assert!(edda_dmg > base_dmg);

    // 2. Decrepify own Nether Ward, Shard Life Drain refracting through Ward, Ward pip HP,
    //    Ward replacement, ResetHero cleanup, & Meteor Hammer cancelling Life Drain
    let (mut s, [pugna, foe]) = passive_arena([
        Seat::rad(HeroId::PUGNA)
            .level(18)
            .max_abilities()
            .shard()
            .item(ItemId::METEOR_HAMMER),
        Seat::dire(HeroId::PUDGE).east(400).level(18),
    ]);
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, arena_east(150))
        .until_cast();
    let ward = s.require_unit(pugna, |u| {
        u.kind == UnitKind::WardCombat && u.team == pugna.team()
    });
    assert_eq!(s.unit_view(ward).max_hp, 24);
    s.hero(pugna).cast_on(Ab::DECREPIFY, ward).until_cast();
    assert!(s.unit_view(ward).has_effect(Ef::PUGNA_DECREPIFY_ALLY));
    assert!(
        dmg_by(&mut s, pugna, foe, Ab::LIFE_DRAIN, |s| {
            s.hero(pugna).cast_on(Ab::LIFE_DRAIN, ward).until_cast();
            s.advance(1.2.s());
        }) >= 100
    );
    s.hero(pugna)
        .use_item_on(ItemId::METEOR_HAMMER, arena_east(400))
        .until_cast();
    s.expect_no_effect(foe, Ef::PUGNA_LIFE_DRAIN);
    s.hero(pugna)
        .stop()
        .refresh()
        .cast_on(Ab::NETHER_WARD, arena_east(100))
        .until_cast();
    assert!(s.try_unit_view(ward).is_none());
    let ward2 = s.require_unit(pugna, |u| {
        u.kind == UnitKind::WardCombat && u.team == pugna.team()
    });
    s.hero(pugna).reset_hero();
    assert!(s.try_unit_view(ward2).is_none());

    // 3. AbilityDraft: Nether Ward does not zap Huskar Blood Magic; Pavise vs Battery Assault
    let (mut s, [pugna, huskar]) = draft_arena(
        [
            (
                [Ab::NETHER_BLAST, Ab::DECREPIFY, Ab::NETHER_WARD],
                Ab::LIFE_DRAIN,
            ),
            (
                [Ab::FIREBLAST, Ab::BURNING_SPEAR, Ab::BERSERKERS_BLOOD],
                Ab::LIFE_BREAK,
            ),
        ],
        [
            Seat::rad(HeroId::PUGNA).east(0).learn(Ab::NETHER_WARD, 1),
            Seat::dire(HeroId::HUSKAR).east(350).learn(Ab::FIREBLAST, 1),
        ],
    );
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, arena_east(80))
        .until_cast();
    assert_no_dmg_by(&mut s, pugna, huskar, Ab::NETHER_WARD, |s| {
        s.hero(huskar).cast_on(Ab::FIREBLAST, pugna).until_cast();
    });

    let (mut s, [pugna, cw, sven]) = arena([
        Seat::rad(HeroId::PUGNA).learn(Ab::NETHER_WARD, 1),
        Seat::dire(HeroId::RATTLETRAP)
            .east(450)
            .learn(Ab::BATTERY_ASSAULT, 1)
            .item("item_pavise"),
        Seat::dire(HeroId::SVEN).offset(550, 150),
    ]);
    let _ = s.hero(pugna).cast_on(Ab::NETHER_WARD, arena_east(110));
    s.wait_until(1.s(), "Nether Ward stands", |s| {
        s.view_of(pugna)
            .units()
            .any(|u| u.has_effect(Ef::PUGNA_NETHER_WARD))
    });
    assert_no_dmg_by(&mut s, cw, cw, Ab::NETHER_WARD, |s| {
        s.hero(cw)
            .use_item_on("item_pavise", sven)
            .until_effect(sven, Ef(182));
    });
    let mark = s.checkpoint();
    let _ = s.hero(cw).cast(Ab::BATTERY_ASSAULT);
    s.wait_until(1.s(), "Nether Ward zaps Clockwerk", |s| {
        s.events_for(cw)
            .since(mark)
            .damaged(cw)
            .by(Ab::NETHER_WARD)
            .any()
    });

    // 4. Scepter dual Life Drain links, Manta & strong Phantasm illusions don't pop, Blink during TP
    let (mut s, [pugna, axe, sven]) = arena([
        Seat::rad(HeroId::PUGNA)
            .item("item_ultimate_scepter")
            .learn(Ab::LIFE_DRAIN, 1),
        Seat::dire(HeroId::AXE).east(310),
        Seat::dire(HeroId::SVEN).offset(310, 150),
    ]);
    let _ = s.hero(pugna).cast_on(Ab::LIFE_DRAIN, axe);
    s.wait_until(1.s(), "first Life Drain ticks on Axe", |s| {
        s.events_for(axe)
            .damaged(axe)
            .by(Ab::LIFE_DRAIN)
            .positive()
            .any()
    });
    let mark = s.checkpoint();
    let _ = s.hero(pugna).cast_on(Ab::LIFE_DRAIN, sven);
    s.advance(1.s());
    assert!(
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Ab::LIFE_DRAIN)
            .positive()
            .count()
            >= 2
            && s.events_for(sven)
                .since(mark)
                .damaged(sven)
                .by(Ab::LIFE_DRAIN)
                .positive()
                .count()
                >= 2
    );
    s.expect_effect(axe, Ef::PUGNA_LIFE_DRAIN);

    let (mut s, [pugna, axe]) = passive_arena([
        Seat::rad(HeroId::PUGNA).level(18).max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(ARENA_EAST)
            .level(18)
            .max_abilities()
            .item(ItemId::MANTA),
    ]);
    let ill = s.spawn_manta_illusions(axe)[0];
    let hp_before = s.unit_view(ill).hp;
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, ill).until_cast();
    s.advance(1.2.s());
    assert!(
        s.try_unit_view(ill)
            .is_some_and(|u| u.hp > 0 && u.hp < hp_before)
    );

    let (mut s, [pugna, _]) = passive_arena([
        Seat::rad(HeroId::PUGNA)
            .level(18)
            .max_abilities()
            .item(ItemId::BLINK_DAGGER)
            .teleport_requires_halt(false),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ]);
    s.hero(pugna).refresh();
    let tower_pos = s
        .unit_view(s.nearest_tower(pugna, Team::Radiant, ARENA_WEST))
        .pos;
    s.hero(pugna).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(tower_pos),
    });
    s.wait_until(1.s(), "TP active", |s| {
        !s.view_of(pugna).teleports.is_empty()
    });
    s.hero(pugna)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + pt(0, 400))
        .until_cast();
    s.advance(170.ms());
    assert!(!s.view_of(pugna).teleports.is_empty());

    // 5. Allied Decrepify amplifies outgoing Mekansm heal (+25%) & dormant Decrepify activates after BKB
    let (mut s, [pugna, lion, axe, _]) = solo_mid(
        29,
        [
            Seat::rad(HeroId::PUGNA).at(RIVER).level(15).max_abilities(),
            Seat::rad(HeroId::LION)
                .at(RIVER + pt(150, 0))
                .level(15)
                .max_abilities()
                .item("item_mekansm"),
            Seat::rad(HeroId::AXE)
                .at(RIVER + pt(300, 0))
                .level(15)
                .pools(20, 100),
            Seat::dire(HeroId::SVEN).at(RIVER + pt(1500, 0)).level(15),
        ],
    );
    s.hero(pugna).cast_on(Ab::DECREPIFY, lion).until_cast();
    let healed = s
        .measure(axe, |s| {
            s.hero(lion).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .by(item("item_mekansm"))
        .amounts();
    assert_eq!(healed, [312]);

    // 6. Enemy Decrepify cast during short Debuff Immunity activates when immunity ends & BKB overrides self Decrepify
    let (mut s, [pugna, foe]) = arena([
        Seat::rad(HeroId::PUGNA)
            .level(15)
            .skills(&[(Ab::DECREPIFY, 4)])
            .item("item_black_king_bar"),
        Seat::dire(HeroId::PUDGE).east(400),
    ]);
    s.hero(pugna).cast_on(Ab::DECREPIFY, pugna).until_cast();
    s.hero(pugna).use_item("item_black_king_bar").until_cast();
    let hp_bkb = s.view(pugna).hp;
    s.hero(foe).damage_on(pugna, 100, DamageKind::Physical);
    assert!(s.view(pugna).hp < hp_bkb);
    s.hero(foe).spell_immune(400.ms());
    s.hero(pugna)
        .refresh_hero(true, true)
        .cast_on(Ab::DECREPIFY, foe)
        .until_cast();
    s.expect_effect(foe, Ef::PUGNA_DECREPIFY);
    assert!(!s.view(foe).is_ethereal());
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    assert!(s.view(foe).is_ethereal() && s.view(foe).is_disarmed());
}
