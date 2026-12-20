//! The planted Banner: hit-count health and a protection aura, by its item level.
const ITEM_ROSHANS_BANNER: crate::ScriptData = crate::ScriptData {
    behavior: crate::Behavior::NONE,
    key: "item_roshans_banner",
    values: crate::item_table::script_values(dotaoss_proto::ItemId::ROSHANS_BANNER),
};

/// Each upgrade of the planted ward uses the same script's health and aura rows.
static BANNER_AURAS: [[crate::Aura; 1]; 3] = [[banner_aura(0)], [banner_aura(1)], [banner_aura(2)]];
pub static BANNERS: [crate::UnitDef; 3] = [banner(0), banner(1), banner(2)];

const fn banner(level: usize) -> crate::UnitDef {
    use crate::{HitCount, QUARTERS_A_PIP};
    // 7.42: "Now has fragile pip health". Its `health` is its pips, its health counted in
    // quarter pips ([`HitCount::pips`]): a ranged hero's, a tower's or the fountain's attack
    // takes one, a melee hero's or Roshan's two (Fragile), anything else's a quarter.
    let pips = ITEM_ROSHANS_BANNER.value("health")[level].int();
    assert!(ITEM_ROSHANS_BANNER.value("health_tooltip")[level].int() == pips);
    crate::unit_data::ROSHANS_BANNER_DEF
        .with_kind(dotaoss_proto::UnitKind::Banner)
        .with_max_hp(QUARTERS_A_PIP * pips)
        .with_hit_count(Some(HitCount::pips(true)))
        .with_spell_immune(true)
        .with_auras(&BANNER_AURAS[level])
}
const fn banner_aura(level: usize) -> crate::Aura {
    crate::Aura {
        growth_clock: None,
        whom: crate::Whom::Allies,
        reaches: crate::Reach::LaneCreeps,
        radius: ITEM_ROSHANS_BANNER.value("radius")[level].int(),
        linger: ITEM_ROSHANS_BANNER
            .first("buff_linger_duration")
            .secs()
            .ticks(),
        breakable: false,
        invulnerable: true,
        water: false,
        modifier: crate::AuraModifier::Kind(crate::ModifierKind::Fortified),
    }
}
const _: () = assert!(ITEM_ROSHANS_BANNER.first("max_level").int() == BANNERS.len() as i32);

// The client may draw hit-count health by kind; this combat quantity is level-independent.
const _: () = {
    let mut level = 0;
    let block = crate::QUARTERS_A_PIP * dotaoss_proto::Fixed::ONE.raw;
    while level < BANNERS.len() {
        let banner = &BANNERS[level];
        let share = banner.hit_count.expect("hits").taken(
            crate::Striker::RangedHero,
            dotaoss_proto::Fixed::from_int(banner.max_hp),
        );
        assert!(share.raw == block);
        assert!(share.raw & ((1 << dotaoss_proto::Fixed::FRAC_BITS) - 1) == 0);
        level += 1;
    }
};
