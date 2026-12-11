use bota_proto::{HeroId, UnitTemplateId};
use bota_testkit::{DurationExt, Seat, TestServer};

#[test]
fn book_of_the_dead_publishes_the_rank_three_unit_templates() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .item("item_demonicon")
            .disarmed()
            .held(),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .east(300)
            .disarmed()
            .held(),
    ])
    .build();
    s.hero(sven).use_item("item_demonicon").until_cast();
    s.advance(100.ms());
    let mut units: Vec<_> = s
        .summons_of(sven)
        .into_iter()
        .map(|body| {
            let u = s.unit_view(body);
            (u.template.and_then(UnitTemplateId::key), u.max_hp)
        })
        .collect();
    units.sort_unstable();
    let archer = (Some("npc_dota_necronomicon_archer_3"), 1300);
    let warrior = (Some("npc_dota_necronomicon_warrior_3"), 1600);
    assert_eq!(units, [archer, archer, warrior, warrior]);
}
