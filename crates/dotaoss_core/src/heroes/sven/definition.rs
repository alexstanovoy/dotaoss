pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[STORM_BOLT, GREAT_CLEAVE, WARCRY, GODS_STRENGTH, WRATH_OF_GOD],
    effects: &[
        fleeting(138, "modifier_sven_warcry").with_stat(stats::warcry),
        fleeting(139, "modifier_sven_warcry_barrier"),
        buff(140, "modifier_sven_gods_strength").with_stat(stats::gods_strength),
        EffectDef {
            kept_through_death: true,
            ..hidden(141, "modifier_sven_wrath_of_god")
        },
        buff(142, "modifier_sven_stormbolt_hide"),
    ],
    data: &data::NPC_DOTA_HERO_SVEN,
    ability_data: data::ABILITY_ROWS,
};
