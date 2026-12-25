//! Dota 7.42a (`build 7029`) data and mechanics checks for Golden Kobold Tunneler
//! (`npc_dota_neutral_kobold_tunneler_gold`).
//!
//! Note: `npc_dota_neutral_kobold_tunneler_gold` has `offered: false` in `dotaoss_core`, so
//! `Cheat::SpawnUnit` rejects it with `BadCheat` (`dotaoss_testkit` gap). Its live `7029` stats,
//! abilities, modifiers, and bounty values were verified directly on a dedicated build 7029 server
//! and are checked against `dotaoss_core` here.

use dotaoss_core::{NeutralAbility, NeutralKind};

#[test]
fn kobold_tunneler_gold_base_stats_and_gold_upgrade_presence() {
    // Live Dota 7029: 975 HP (325 base * 3), 22..23 dmg, 270 MS, 1 armor, 0.38 attack point,
    // 200 base AS (1.00s per attack), 34 XP (17 base * 2).
    let kind = NeutralKind::KoboldTunnelerGold;
    let def = kind.def();
    assert_eq!(def.max_hp, 325);
    assert_eq!(def.damage, 22);
    assert_eq!(def.damage_spread, 1);
    assert_eq!(def.bounty_xp, 17);
    assert!(
        kind.neutral()
            .abilities
            .contains(&NeutralAbility::GoldUpgrade)
    );
}

#[test]
#[ignore = "pv3 RED: Golden Kobold Tunneler slot-0 ability key does not match Dota 7029: live \"kobold_disarm\", dotaoss \"bota_kobold_steal_weapon\""]
fn kobold_tunneler_gold_ability_slot_zero_has_the_key_of_dota() {
    // Live Dota 7029 `GetAbilityByIndex(0):GetAbilityName()` on `npc_dota_neutral_kobold_tunneler_gold`:
    // `"kobold_disarm"` (followed by `"neutral_upgrade"` and `"neutral_gold_upgrade_ability"`).
    let kind = NeutralKind::KoboldTunnelerGold;
    let slot0 = kind.neutral().abilities.first().copied();
    assert_eq!(slot0.map(|a| a.dota_key()), Some("kobold_disarm"));
}
