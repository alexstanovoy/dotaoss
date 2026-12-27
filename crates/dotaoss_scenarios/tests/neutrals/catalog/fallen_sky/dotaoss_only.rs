//! What a client is told of the effects of Fallen Sky (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected name is the
//! `GetName` of the modifier a dedicated build 7029 server puts on in the same scenario.

use dotaoss_core::effect_def;
use dotaoss_proto::{HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item};

/// A client finds the tooltip, the icon and the particles of an effect by its name.
#[test]
#[ignore = "pv3 RED: an effect of Fallen Sky goes by a name that Dota gives to none (live: modifier_item_fallen_sky_burn; dotaoss: modifier_meteor_hammer_burn)"]
fn fallen_sky_burn_has_the_name_of_dota() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(4, "item_fallen_sky", None),
        Seat::dire(HeroId::LION).east(400).item("item_heart"),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sven)
        .use_neutral_on(arena_east(400))
        .until_damage_on(lion);
    s.advance(100.ms());
    let with = Some(Inflictor::Item(item("item_fallen_sky")));
    let view = s.view(lion);
    let rows = view.effects.iter().filter(|row| row.inflictor == with);
    let told = rows
        .filter_map(|row| effect_def(row.id))
        .map(|def| def.key)
        .collect::<Vec<_>>();
    // Live. dotaoss: the stun, and `modifier_meteor_hammer_burn`.
    assert_eq!(told, ["modifier_stunned", "modifier_item_fallen_sky_burn"]);
}

/// Fallen Sky's 1.0s descent banishes the caster invulnerable and stunned while in transit
/// (without pinning Source 2's tooltip-less internal `modifier_item_fallen_sky_land` key).
#[test]
fn fallen_sky_descent_banishes_caster_invulnerable_and_stunned() {
    let (mut s, [sven, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(4, "item_fallen_sky", None),
        Seat::dire(HeroId::LION).east(1000),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sven).use_neutral_on(arena_east(400)).until_cast();
    s.advance(300.ms());
    let v = s.view(sven);
    assert!(
        v.is_invulnerable(),
        "caster must be invulnerable during descent"
    );
    assert!(v.is_stunned(), "caster must be stunned during descent");
}
