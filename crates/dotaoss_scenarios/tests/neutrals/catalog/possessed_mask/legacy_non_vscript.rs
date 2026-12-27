//! Non-VScript Tier 1 Madstone crafting, recrafting-away stops flat heal, and zero heal against
//! enemy towers and observer wards for Possessed Mask (`item_possessed_mask`).

use dotaoss_proto::{HeroId, ItemId, Team, UnitKind};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item, neutral_tier_of, offset};

#[test]
fn possessed_mask_is_tier_1_recrafting_away_stops_heal_and_no_tower_or_ward_heal() {
    assert_eq!(neutral_tier_of("item_possessed_mask"), Some(1));

    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_gem").neutral(
            1,
            "item_possessed_mask",
            Some(item("item_enhancement_alert")),
        ),
        Seat::dire(HeroId::LINA)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::OBSERVER_WARD),
    ])
    .passive()
    .build();

    // 1. Zero Possessed Mask heal when attacking an enemy Observer Ward!
    s.hero(foe)
        .use_item_on(ItemId::OBSERVER_WARD, arena_east(120))
        .until_cast();
    s.advance(100.ms());
    let ward = s.require_unit(es, |u| u.team == Team::Dire && u.kind == UnitKind::Ward);
    s.hero(es).set_vitals(Some(200), None);
    let m_ward = s.checkpoint();
    s.hero(es).attack(ward).until_hit();
    s.hero(es).hold();
    assert_eq!(
        s.events_for(es)
            .since(m_ward)
            .heals()
            .on(es)
            .by(item("item_possessed_mask"))
            .total(),
        0,
        "Possessed Mask must not heal on wards"
    );

    // 2. Zero Possessed Mask heal when attacking an enemy Tower!
    let tower = s
        .view_of(es)
        .building_of(Team::Dire, UnitKind::Tower)
        .unwrap();
    let (tid, tpos) = (tower.id, tower.pos);
    s.hero(es)
        .at(offset(tpos, -120, 0))
        .set_vitals(Some(200), None);
    s.advance(100.ms());
    let m_tower = s.checkpoint();
    s.hero(es).attack(tid).until_hit();
    s.hero(es).hold();
    assert_eq!(
        s.events_for(es)
            .since(m_tower)
            .heals()
            .on(es)
            .by(item("item_possessed_mask"))
            .total(),
        0,
        "Possessed Mask must not heal on towers"
    );

    // 3. Equipping another T1 artifact removes Possessed Mask -> hitting foe grants 0 Possessed Mask heal!
    s.hero(foe).at(arena_east(120));
    s.hero(es)
        .at(dotaoss_testkit::ARENA_WEST)
        .equip_neutral(
            1,
            item("item_chipped_vest"),
            Some(item("item_enhancement_alert")),
            false,
        )
        .set_vitals(Some(200), None);
    s.advance(100.ms());
    let m_recraft = s.checkpoint();
    s.hero(es).attack(foe).until_hit();
    s.hero(es).hold();
    assert_eq!(
        s.events_for(es)
            .since(m_recraft)
            .heals()
            .on(es)
            .by(item("item_possessed_mask"))
            .total(),
        0,
        "Replacing Possessed Mask must stop flat 7 HP heal"
    );
}
