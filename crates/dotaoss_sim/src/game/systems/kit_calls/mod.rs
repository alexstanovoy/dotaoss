//! Generated per-hero dispatch tables for `dotaoss_sim`.

pub mod abaddon;
pub mod abyssal_underlord;
pub mod alchemist;
pub mod ancient_apparition;
pub mod antimage;
pub mod arc_warden;
pub mod axe;
pub mod bane;
pub mod batrider;
pub mod beastmaster;
pub mod bex;
pub mod bloodseeker;
pub mod bounty_hunter;
pub mod brewlings;
pub mod brewmaster;
pub mod bristleback;
pub mod broodmother;
pub mod centaur;
pub mod chaos_knight;
pub mod chen;
pub mod clinkz;
pub mod crystal_maiden;
pub mod dark_seer;
pub mod dark_willow;
pub mod dawnbreaker;
pub mod dazzle;
pub mod death_prophet;
pub mod disruptor;
pub mod doom_bringer;
pub mod dragon_knight;
pub mod drow_ranger;
pub mod earth_spirit;
pub mod earthshaker;
pub mod elder_titan;
pub mod ember_spirit;
pub mod enchantress;
pub mod enigma;
pub mod faceless_void;
pub mod feast;
pub mod fiend;
pub mod furion;
pub mod grimstroke;
pub mod gyrocopter;
pub mod hoodwink;
pub mod hook;
pub mod huskar;
pub mod invoker;
pub mod invoker_spells;
pub mod invoker_ticks;
pub mod jakiro;
pub mod juggernaut;
pub mod keeper_of_the_light;
pub mod kez;
pub mod kez_ticks;
pub mod kunkka;
pub mod largo;
pub mod legion_commander;
pub mod leshrac;
pub mod lich;
pub mod life_stealer;
pub mod lina;
pub mod lion;
pub mod lone_druid;
pub mod luna;
pub mod lycan;
pub mod magnataur;
pub mod marci;
pub mod mars;
pub mod medusa;
pub mod meepo;
pub mod mirana;
pub mod monkey_king;
pub mod morphling;
pub mod morphling_ticks;
pub mod muerta;
pub mod naga_siren;
pub mod necrophos;
pub mod night_stalker;
pub mod nyx_assassin;
pub mod obsidian_destroyer;
pub mod ogre_magi;
pub mod omniknight;
pub mod oracle;
pub mod pangolier;
pub mod phantom_assassin;
pub mod phantom_lancer;
pub mod phoenix;
pub mod primal_beast;
pub mod puck;
pub mod pudge;
pub mod pugna;
pub mod queen_of_pain;
pub mod rattletrap;
pub mod razor;
pub mod riki;
pub mod ringmaster;
pub mod rubick;
pub mod rubick_curiosity;
pub mod rubick_steal;
pub mod sand_king;
pub mod shadow_demon;
pub mod shadow_shaman;
pub mod shredder;
pub mod silencer;
pub mod skywrath_mage;
pub mod slardar;
pub mod slark;
pub mod snapfire;
pub mod sniper;
pub mod spectre;
pub mod spirit_breaker;
pub mod storm_spirit;
pub mod sven;
pub mod techies;
pub mod templar_assassin;
pub mod terrorblade;
pub mod tidehunter;
pub mod tinker;
pub mod tiny;
pub mod treant;
pub mod troll_warlord;
pub mod tusk;
pub mod undying;
pub mod ursa;
pub mod vengefulspirit;
pub mod venomancer;
pub mod viper;
pub mod visage;
pub mod void_spirit;
pub mod warlock;
pub mod weaver;
pub mod windrunner;
pub mod winter_wyvern;
pub mod wisp;
pub mod witch_doctor;
pub mod wraith_king;
pub mod zeus;

#[derive(Clone, Copy)]
pub struct KitCalls {
    pub abaddon: abaddon::Calls,
    pub abyssal_underlord: abyssal_underlord::Calls,
    pub alchemist: alchemist::Calls,
    pub ancient_apparition: ancient_apparition::Calls,
    pub antimage: antimage::Calls,
    pub arc_warden: arc_warden::Calls,
    pub axe: axe::Calls,
    pub bane: bane::Calls,
    pub batrider: batrider::Calls,
    pub beastmaster: beastmaster::Calls,
    pub bex: bex::Calls,
    pub bloodseeker: bloodseeker::Calls,
    pub bounty_hunter: bounty_hunter::Calls,
    pub brewlings: brewlings::Calls,
    pub brewmaster: brewmaster::Calls,
    pub bristleback: bristleback::Calls,
    pub broodmother: broodmother::Calls,
    pub centaur: centaur::Calls,
    pub chaos_knight: chaos_knight::Calls,
    pub chen: chen::Calls,
    pub clinkz: clinkz::Calls,
    pub crystal_maiden: crystal_maiden::Calls,
    pub dark_seer: dark_seer::Calls,
    pub dark_willow: dark_willow::Calls,
    pub dawnbreaker: dawnbreaker::Calls,
    pub dazzle: dazzle::Calls,
    pub death_prophet: death_prophet::Calls,
    pub disruptor: disruptor::Calls,
    pub doom_bringer: doom_bringer::Calls,
    pub dragon_knight: dragon_knight::Calls,
    pub drow_ranger: drow_ranger::Calls,
    pub earth_spirit: earth_spirit::Calls,
    pub earthshaker: earthshaker::Calls,
    pub elder_titan: elder_titan::Calls,
    pub ember_spirit: ember_spirit::Calls,
    pub enchantress: enchantress::Calls,
    pub enigma: enigma::Calls,
    pub faceless_void: faceless_void::Calls,
    pub feast: feast::Calls,
    pub fiend: fiend::Calls,
    pub furion: furion::Calls,
    pub grimstroke: grimstroke::Calls,
    pub gyrocopter: gyrocopter::Calls,
    pub hoodwink: hoodwink::Calls,
    pub hook: hook::Calls,
    pub huskar: huskar::Calls,
    pub invoker: invoker::Calls,
    pub invoker_spells: invoker_spells::Calls,
    pub invoker_ticks: invoker_ticks::Calls,
    pub jakiro: jakiro::Calls,
    pub juggernaut: juggernaut::Calls,
    pub keeper_of_the_light: keeper_of_the_light::Calls,
    pub kez: kez::Calls,
    pub kez_ticks: kez_ticks::Calls,
    pub kunkka: kunkka::Calls,
    pub largo: largo::Calls,
    pub legion_commander: legion_commander::Calls,
    pub leshrac: leshrac::Calls,
    pub lich: lich::Calls,
    pub life_stealer: life_stealer::Calls,
    pub lina: lina::Calls,
    pub lion: lion::Calls,
    pub lone_druid: lone_druid::Calls,
    pub luna: luna::Calls,
    pub lycan: lycan::Calls,
    pub magnataur: magnataur::Calls,
    pub marci: marci::Calls,
    pub mars: mars::Calls,
    pub medusa: medusa::Calls,
    pub meepo: meepo::Calls,
    pub mirana: mirana::Calls,
    pub monkey_king: monkey_king::Calls,
    pub morphling: morphling::Calls,
    pub morphling_ticks: morphling_ticks::Calls,
    pub muerta: muerta::Calls,
    pub naga_siren: naga_siren::Calls,
    pub necrophos: necrophos::Calls,
    pub night_stalker: night_stalker::Calls,
    pub nyx_assassin: nyx_assassin::Calls,
    pub obsidian_destroyer: obsidian_destroyer::Calls,
    pub ogre_magi: ogre_magi::Calls,
    pub omniknight: omniknight::Calls,
    pub oracle: oracle::Calls,
    pub pangolier: pangolier::Calls,
    pub phantom_assassin: phantom_assassin::Calls,
    pub phantom_lancer: phantom_lancer::Calls,
    pub phoenix: phoenix::Calls,
    pub primal_beast: primal_beast::Calls,
    pub puck: puck::Calls,
    pub pudge: pudge::Calls,
    pub pugna: pugna::Calls,
    pub queen_of_pain: queen_of_pain::Calls,
    pub rattletrap: rattletrap::Calls,
    pub razor: razor::Calls,
    pub riki: riki::Calls,
    pub ringmaster: ringmaster::Calls,
    pub rubick: rubick::Calls,
    pub rubick_curiosity: rubick_curiosity::Calls,
    pub rubick_steal: rubick_steal::Calls,
    pub sand_king: sand_king::Calls,
    pub shadow_demon: shadow_demon::Calls,
    pub shadow_shaman: shadow_shaman::Calls,
    pub shredder: shredder::Calls,
    pub silencer: silencer::Calls,
    pub skywrath_mage: skywrath_mage::Calls,
    pub slardar: slardar::Calls,
    pub slark: slark::Calls,
    pub snapfire: snapfire::Calls,
    pub sniper: sniper::Calls,
    pub spectre: spectre::Calls,
    pub spirit_breaker: spirit_breaker::Calls,
    pub storm_spirit: storm_spirit::Calls,
    pub sven: sven::Calls,
    pub techies: techies::Calls,
    pub templar_assassin: templar_assassin::Calls,
    pub terrorblade: terrorblade::Calls,
    pub tidehunter: tidehunter::Calls,
    pub tinker: tinker::Calls,
    pub tiny: tiny::Calls,
    pub treant: treant::Calls,
    pub troll_warlord: troll_warlord::Calls,
    pub tusk: tusk::Calls,
    pub undying: undying::Calls,
    pub ursa: ursa::Calls,
    pub vengefulspirit: vengefulspirit::Calls,
    pub venomancer: venomancer::Calls,
    pub viper: viper::Calls,
    pub visage: visage::Calls,
    pub void_spirit: void_spirit::Calls,
    pub warlock: warlock::Calls,
    pub weaver: weaver::Calls,
    pub windrunner: windrunner::Calls,
    pub winter_wyvern: winter_wyvern::Calls,
    pub wisp: wisp::Calls,
    pub witch_doctor: witch_doctor::Calls,
    pub wraith_king: wraith_king::Calls,
    pub zeus: zeus::Calls,
    /// Compile-time ordered fall/reincarnation hooks assembled across all kits by `dotaoss_world`.
    pub fall_hooks: &'static [super::hooks::FallHook],
    #[cfg(feature = "testing")]
    pub run_test_invariants: bool,
}

#[cfg(any(test, feature = "testing"))]
pub static STUB_KITS: KitCalls = KitCalls {
    abaddon: abaddon::STUB,
    abyssal_underlord: abyssal_underlord::STUB,
    alchemist: alchemist::STUB,
    ancient_apparition: ancient_apparition::STUB,
    antimage: antimage::STUB,
    arc_warden: arc_warden::STUB,
    axe: axe::STUB,
    bane: bane::STUB,
    batrider: batrider::STUB,
    beastmaster: beastmaster::STUB,
    bex: bex::STUB,
    bloodseeker: bloodseeker::STUB,
    bounty_hunter: bounty_hunter::STUB,
    brewlings: brewlings::STUB,
    brewmaster: brewmaster::STUB,
    bristleback: bristleback::STUB,
    broodmother: broodmother::STUB,
    centaur: centaur::STUB,
    chaos_knight: chaos_knight::STUB,
    chen: chen::STUB,
    clinkz: clinkz::STUB,
    crystal_maiden: crystal_maiden::STUB,
    dark_seer: dark_seer::STUB,
    dark_willow: dark_willow::STUB,
    dawnbreaker: dawnbreaker::STUB,
    dazzle: dazzle::STUB,
    death_prophet: death_prophet::STUB,
    disruptor: disruptor::STUB,
    doom_bringer: doom_bringer::STUB,
    dragon_knight: dragon_knight::STUB,
    drow_ranger: drow_ranger::STUB,
    earth_spirit: earth_spirit::STUB,
    earthshaker: earthshaker::STUB,
    elder_titan: elder_titan::STUB,
    ember_spirit: ember_spirit::STUB,
    enchantress: enchantress::STUB,
    enigma: enigma::STUB,
    faceless_void: faceless_void::STUB,
    feast: feast::STUB,
    fiend: fiend::STUB,
    furion: furion::STUB,
    grimstroke: grimstroke::STUB,
    gyrocopter: gyrocopter::STUB,
    hoodwink: hoodwink::STUB,
    hook: hook::STUB,
    huskar: huskar::STUB,
    invoker: invoker::STUB,
    invoker_spells: invoker_spells::STUB,
    invoker_ticks: invoker_ticks::STUB,
    jakiro: jakiro::STUB,
    juggernaut: juggernaut::STUB,
    keeper_of_the_light: keeper_of_the_light::STUB,
    kez: kez::STUB,
    kez_ticks: kez_ticks::STUB,
    kunkka: kunkka::STUB,
    largo: largo::STUB,
    legion_commander: legion_commander::STUB,
    leshrac: leshrac::STUB,
    lich: lich::STUB,
    life_stealer: life_stealer::STUB,
    lina: lina::STUB,
    lion: lion::STUB,
    lone_druid: lone_druid::STUB,
    luna: luna::STUB,
    lycan: lycan::STUB,
    magnataur: magnataur::STUB,
    marci: marci::STUB,
    mars: mars::STUB,
    medusa: medusa::STUB,
    meepo: meepo::STUB,
    mirana: mirana::STUB,
    monkey_king: monkey_king::STUB,
    morphling: morphling::STUB,
    morphling_ticks: morphling_ticks::STUB,
    muerta: muerta::STUB,
    naga_siren: naga_siren::STUB,
    necrophos: necrophos::STUB,
    night_stalker: night_stalker::STUB,
    nyx_assassin: nyx_assassin::STUB,
    obsidian_destroyer: obsidian_destroyer::STUB,
    ogre_magi: ogre_magi::STUB,
    omniknight: omniknight::STUB,
    oracle: oracle::STUB,
    pangolier: pangolier::STUB,
    phantom_assassin: phantom_assassin::STUB,
    phantom_lancer: phantom_lancer::STUB,
    phoenix: phoenix::STUB,
    primal_beast: primal_beast::STUB,
    puck: puck::STUB,
    pudge: pudge::STUB,
    pugna: pugna::STUB,
    queen_of_pain: queen_of_pain::STUB,
    rattletrap: rattletrap::STUB,
    razor: razor::STUB,
    riki: riki::STUB,
    ringmaster: ringmaster::STUB,
    rubick: rubick::STUB,
    rubick_curiosity: rubick_curiosity::STUB,
    rubick_steal: rubick_steal::STUB,
    sand_king: sand_king::STUB,
    shadow_demon: shadow_demon::STUB,
    shadow_shaman: shadow_shaman::STUB,
    shredder: shredder::STUB,
    silencer: silencer::STUB,
    skywrath_mage: skywrath_mage::STUB,
    slardar: slardar::STUB,
    slark: slark::STUB,
    snapfire: snapfire::STUB,
    sniper: sniper::STUB,
    spectre: spectre::STUB,
    spirit_breaker: spirit_breaker::STUB,
    storm_spirit: storm_spirit::STUB,
    sven: sven::STUB,
    techies: techies::STUB,
    templar_assassin: templar_assassin::STUB,
    terrorblade: terrorblade::STUB,
    tidehunter: tidehunter::STUB,
    tinker: tinker::STUB,
    tiny: tiny::STUB,
    treant: treant::STUB,
    troll_warlord: troll_warlord::STUB,
    tusk: tusk::STUB,
    undying: undying::STUB,
    ursa: ursa::STUB,
    vengefulspirit: vengefulspirit::STUB,
    venomancer: venomancer::STUB,
    viper: viper::STUB,
    visage: visage::STUB,
    void_spirit: void_spirit::STUB,
    warlock: warlock::STUB,
    weaver: weaver::STUB,
    windrunner: windrunner::STUB,
    winter_wyvern: winter_wyvern::STUB,
    wisp: wisp::STUB,
    witch_doctor: witch_doctor::STUB,
    wraith_king: wraith_king::STUB,
    zeus: zeus::STUB,
    fall_hooks: &[],
    #[cfg(feature = "testing")]
    run_test_invariants: true,
};
