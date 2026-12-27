//! What a player sees of Underlord's effects. The expected values were read off `FindAllModifiers`
//! and `GetStackCount` on Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_offset};

#[test]
#[ignore = "pv3 RED: the icon of Atrophy Aura's bonus has no count, where Dota's shows the damage it adds (live act 8, 16, 61; dotaoss None three times)"]
fn atrophy_aura_icon_counts_the_damage_it_adds() {
    // `modifier_abyssal_underlord_atrophy_aura_dmg_buff_counter`: 8 a creep and 45 a hero at rank 4.
    let (mut s, [underlord, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(20)
            .learn(Ab::ATROPHY_AURA, 4),
        Seat::dire(HeroId::AXE).east(300).level(1),
    ])
    .passive()
    .build();
    let creeps =
        [200, -200].map(|y| s.spawn_demo_melee_creep(underlord, Team::Dire, arena_offset(300, y)));
    let bare = s.view(underlord).attack_damage_min;

    let mut damage = Vec::new();
    let mut counts = Vec::new();
    for creep in creeps {
        s.hero(underlord).hit(creep, 3000, DamageKind::Pure);
        damage.push(s.view(underlord).attack_damage_min - bare);
        counts.push(s.view(underlord).effect_stacks(Ef::ATROPHY_AURA_DAMAGE));
    }
    s.hero(underlord).hit(foe, 5000, DamageKind::Pure);
    damage.push(s.view(underlord).attack_damage_min - bare);
    counts.push(s.view(underlord).effect_stacks(Ef::ATROPHY_AURA_DAMAGE));

    // Control: the damage itself is right.
    assert_eq!(damage, [8, 16, 61]);
    assert_eq!(counts, [Some(8), Some(16), Some(61)]);
}

#[test]
#[ignore = "pv3 RED: Invading Force shows a second icon for its barrier, where Dota has one for both (live act 1 modifier; dotaoss 2 effects)"]
fn invading_force_shows_one_icon() {
    // Dota 7029: `modifier_underlord_portal_buff`, "Barrier absorbs .. physical damage. Gaining ..
    // movement speed."
    let (mut s, [_, prophet]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD).level(20),
        Seat::rad(HeroId::FURION)
            .east(300)
            .level(20)
            .learn(Ab::TELEPORTATION, 4),
    ])
    .passive()
    .build();
    let before: Vec<_> = s.view(prophet).effects.iter().map(|e| e.id).collect();
    s.hero(prophet)
        .cast_on(Ab::TELEPORTATION, arena_offset(600, 300))
        .until_effect(prophet, Ef::RAID_BOSS_BUFF);
    // Control: the barrier is there.
    assert_eq!(s.view(prophet).barriers.len(), 1);
    let shown: Vec<_> = s
        .view(prophet)
        .effects
        .iter()
        .map(|e| e.id)
        .filter(|id| !before.contains(id))
        .collect();
    assert_eq!(shown, [Ef::RAID_BOSS_BUFF]);
}

#[test]
#[ignore = "pv3 RED: Fiend's Gate portals override vision to 0/0 instead of 500/500 day/night vision (live 7029: dayv=500, nightv=500; dotaoss: can_see at 300u=false)"]
fn fiends_gate_portals_provide_500_day_and_night_vision() {
    // Live Dota 7029: both `npc_dota_unit_underlord_portal` endpoints have 500 day and 500 night
    // vision, revealing an enemy hero standing 300u away from the exit portal in fog.
    let (mut s, [ul, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(18)
            .learn(Ab::DARK_PORTAL, 3),
        Seat::dire(HeroId::AXE).east(2300),
    ])
    .with_fog()
    .passive()
    .build();
    s.advance(100.ms());

    // Control: enemy at 2300u east is hidden in fog before Fiend's Gate is cast.
    assert!(!s.can_see(ul, foe));

    // Cast Fiend's Gate exit at 2000u east (300u from foe, inside 500u portal vision).
    s.hero(ul)
        .cast_on(Ab::DARK_PORTAL, dotaoss_testkit::arena_east(2000))
        .until_cast();
    s.advance(300.ms());
    assert!(s.can_see(ul, foe));
}
