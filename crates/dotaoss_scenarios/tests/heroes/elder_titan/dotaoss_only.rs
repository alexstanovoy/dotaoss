//! What the client is told about Elder Titan (`npc_dota_hero_elder_titan`, Dota 7.42a build 7029):
//! ability bar order & visibility, Astral Spirit unit abilities, Scepter immunity modifier name,
//! and Natural Order `effect_stat` rows.

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use super::SPIRIT_KEY;

#[test]
fn elder_titan_bar_hides_spirit_subabilities_and_orders_momentum_before_earth_splitter() {
    // Live Dota 7029 L12 bare Elder Titan:
    //   0:echo_stomp(hid=false), 1:ancestral_spirit(hid=false), 2:natural_order(hid=false),
    //   3:move_spirit(hid=true), 4:momentum(hid=false), 5:earth_splitter(hid=false),
    //   6:return_spirit(hid=true).
    let (s, [et]) = TestServer::arena([Seat::rad(HeroId::ELDER_TITAN).level(12)])
        .with_spectator()
        .build();
    let hero = s.view(et);
    let shown: Vec<_> = hero
        .abilities
        .iter()
        .filter(|a| a.visible)
        .map(|a| a.id)
        .collect();
    assert_eq!(
        shown,
        [
            Ab::ECHO_STOMP,
            Ab::ANCESTRAL_SPIRIT,
            Ab::NATURAL_ORDER,
            Ab::MOMENTUM,
            Ab::EARTH_SPLITTER,
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Astral Spirit unit exposes an empty ability book instead of its three abilities (live 7029: elder_titan_echo_stomp_spirit, elder_titan_return_spirit, elder_titan_natural_order_spirit; dotaoss: [])"]
fn elder_titan_astral_spirit_carries_its_three_abilities() {
    // Live Dota 7029 Astral Spirit unit abilities:
    //   0:elder_titan_echo_stomp_spirit(lv=4), 1:elder_titan_return_spirit(lv=1),
    //   2:elder_titan_natural_order_spirit(lv=4).
    let (mut s, [et, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN).level(18).skills(&[
            (Ab::ECHO_STOMP, 4),
            (Ab::ANCESTRAL_SPIRIT, 4),
            (Ab::NATURAL_ORDER, 4),
        ]),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .with_spectator()
    .build();

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(300))
        .until_cast();
    let spirit = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.advance(100.ms());
    let book = &s.unit_view(spirit).abilities;
    assert_eq!(
        book.len(),
        3,
        "Astral Spirit must carry echo_stomp_spirit, return_spirit, natural_order_spirit; got {book:?}"
    );
}

#[test]
#[ignore = "pv3 RED: Scepter Astral Spirit Debuff Immunity uses an invented modifier key (live 7029: modifier_elder_titan_echo_stomp_magic_immune; dotaoss: modifier_elder_titan_ancestral_spirit_immunity)"]
fn elder_titan_scepter_immunity_has_the_name_of_dota() {
    // Live Dota 7029 names the Scepter Astral Spirit Debuff Immunity buff
    // `modifier_elder_titan_echo_stomp_magic_immune`, not `modifier_elder_titan_ancestral_spirit_immunity`.
    let (mut s, [et, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(18)
            .learn(Ab::ANCESTRAL_SPIRIT, 4)
            .scepter(),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .passive()
    .with_spectator()
    .build();

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(400))
        .until_cast();
    s.advance(300.ms());
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    let keys: Vec<_> = s
        .view(et)
        .effects
        .iter()
        .filter_map(|row| effect_def(row.id))
        .map(|def| def.key)
        .collect();
    assert!(
        keys.contains(&"modifier_elder_titan_ancestral_spirit_buff"),
        "Spirit buff present: {keys:?}"
    );
    assert!(
        keys.contains(&"modifier_elder_titan_echo_stomp_magic_immune"),
        "expected live modifier_elder_titan_echo_stomp_magic_immune, got {keys:?}"
    );
}

#[test]
#[ignore = "pv3 RED: Natural Order armor and magic resistance debuffs have no effect_stat rows for their stock tooltips (dotaoss: both stat=None)"]
fn elder_titan_natural_order_effects_have_stat_rows_for_their_tooltips() {
    // Stock tooltips print `%dMODIFIER_PROPERTY_TOOLTIP%%%` for both base armor and base MR reduction.
    let told = [Ef::NATURAL_ORDER_ARMOR, Ef::NATURAL_ORDER_MAGIC_RESIST].map(|id| {
        let def = effect_def(id).expect("Natural Order effect def");
        (def.key, def.stat.is_some())
    });
    assert_eq!(told, told.map(|(k, _)| (k, true)));
}

#[test]
#[ignore = "pv3 RED: Aghanim's Shard Echo Stomp teleport leaves the Astral Spirit on the map instead of consuming/returning it (live 7029 CAST_TOGGLE_ALT probe: spirit=gone; dotaoss: spirit remains present)"]
fn elder_titan_echo_stomp_shard_teleport_returns_spirit() {
    // Live Dota 7029 (verified via DOTA_UNIT_ORDER_CAST_TOGGLE_ALT probe because VScript export
    // lowers `toggle_auto` to `CAST_TOGGLE_AUTO` rather than `CAST_TOGGLE_ALT`): finishing Shard
    // alt-cast Echo Stomp teleports Elder Titan to the deployed Astral Spirit AND immediately
    // consumes/returns the Spirit (`spirit = gone`), rather than leaving it on the map.
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(18)
            .skills(&[(Ab::ECHO_STOMP, 4), (Ab::ANCESTRAL_SPIRIT, 4)])
            .shard(),
        Seat::dire(HeroId::AXE)
            .east(700)
            .item(dotaoss_proto::ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(600))
        .until_cast();
    let spirit = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.advance(100.ms());
    assert!(s.try_unit_view(spirit).is_some());

    s.hero(et).toggle_auto(Ab::ECHO_STOMP);
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe, Ef::ECHO_STOMP_SLEEP);
    s.advance(150.ms());
    // Positive control: Shard alt-cast teleported ET to +600.
    assert!(
        s.view(et)
            .pos
            .within(arena_east(600), dotaoss_proto::Fixed::from_int(60)),
        "ET teleported to Spirit at +600"
    );
    // Live 7029 consumes/returns the Spirit upon Shard teleport; dotaoss leaves it on the map.
    assert!(
        s.try_unit_view(spirit).is_none(),
        "Spirit must disappear when Shard Echo Stomp teleports ET to it"
    );
}
