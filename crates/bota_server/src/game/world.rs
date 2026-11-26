//! The world: one table per component, and the order a tick runs in.

use crate::engine::Specimen;
use std::collections::VecDeque;

use bota_proto::{CreepTier, HeroId, Inflictor, SlotId, Team, UnitKind, Vec2};

use crate::game::world_tables::world_tables;
use crate::game::{
    AbilityBook, Action, AppliedModifiers, AuraScratch, Backdoor, Bounty, CampHome, Candidates,
    Def, Entity, EntityAllocator, Errand, Expiry, Exposure, Forest, Glyph, Handling, Health, Hit,
    HitCx, Hook, Hull, Inventory, Landed, Lane, LaneAi, Level, Loot, Mana, March, Mark, Missed,
    MissileCx, Modifier, Modifiers, Motion, NeutralAi, Orders, Place, Plan, Projectile, Purpose,
    Rax, RequiemLine, Route, Seat, SightCx, SightScratch, SpawnModifier, Spots, Stats, StatsCx,
    Target, Tier, Transform, UnitOrder, Upgrades, Visibility, derive_stats, hitting_system,
    missile_system, regenerate, visibility_system,
};
use crate::profile::{Phase, ScopeGuard};

#[derive(Clone, Copy, Default, Specimen)]
pub(super) struct HeroStartCursor(pub(super) [u8; 2]);

impl crate::engine::StateHash for HeroStartCursor {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        if self.0 != [0; 2] {
            fnv.u8(0xb9);
            fnv.u8(self.0[0]);
            fnv.u8(self.0[1]);
        }
    }
}

/// Optional per-match rule overrides. Contributes zero bytes to the world fingerprint
/// when both overrides are absent so default matches keep identical digests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
pub struct RuleOverrides {
    pub death_limit: Option<u16>,
    pub fixed_respawn: Option<u32>,
}

impl crate::engine::StateHash for RuleOverrides {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        if let Some(limit) = self.death_limit {
            fnv.u8(0xba);
            limit.state_hash(fnv);
        }
        if let Some(ticks) = self.fixed_respawn {
            fnv.u8(0xbb);
            ticks.state_hash(fnv);
        }
    }
}

world_tables! {
    /// Everything a match is made of.
    ///
    /// Every component lives in a table of its own, and a table is absent for an
    /// entity the component does not apply to. A system takes the tables it needs
    /// and nothing else; [`World::step`] is the one place the order of a tick is
    /// written down.
    #[derive(Clone)]
    pub struct World;

    state {
        /// Ticks since the match began.
        pub tick: u32 = 0;
        /// A place per player.
        pub seats: Vec<Seat> = Vec::new();
        /// Next unnumbered player start to use on each side, in entity order.
        pub(super) next_hero_start: HeroStartCursor = HeroStartCursor::default();
        /// What each side's shop has left of every item sold from a limited
        /// stock, by side, then in catalog order.
        pub shop_stock: Vec<crate::game::ShopStock> = crate::game::fresh_stock(bota_core::Catalogue::FULL);
        /// The items the match plays with: none past it is sold, given or held.
        pub catalogue: bota_core::Catalogue = bota_core::Catalogue::FULL;
        /// The completed result; `Team::Neutral` denotes a Map2 draw.
        pub winner: Option<Team> = None;
        /// An eligible hero death already claimed First Blood. Shared kills do
        /// not advance an individual kill counter, so counters cannot retain it.
        pub first_blood_claimed: bool = false;
        /// Whether cheat orders are honoured.
        pub cheats: bool = false;
        /// Whether abilities and items cost no mana and leave no cooldown, for
        /// every unit (the `-wtf` cheat).
        pub wtf: bool = false;
        /// Whether lane waves and neutral camps keep from spawning on their
        /// clocks (the `-disablecreepspawn` cheat).
        pub creeps_halted: bool = false;
        /// Whether each side sees what either sees (the `-allvision` cheat).
        pub all_vision: bool = false;
        /// How far cheats moved the game clock and the time of day ahead of the
        /// tick (`-startgame`, the night toggle).
        pub clock_shift: bota_proto::ClockShift = bota_proto::ClockShift::default();
        /// Whether structures keep at least 1 hp and never fall.
        pub immortal_structures: bool = false;
        /// Whether heroes keep at least 1 hp and never die.
        pub immortal_heroes: bool = false;
        /// Active Earthshaker Fissure walls blocking movement and pathing.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub fissures: crate::game::Fissures = crate::game::Fissures::default();
        /// The map it is played on.
        pub map: &'static bota_core::MapDef = bota_core::map_of(bota_proto::MapId(0));
        /// Where every roll of the dice comes from.
        pub rng: crate::game::MatchRng = crate::game::MatchRng::new(&[0; 32], 0);
        /// Which roster each camp put out last, so it never draws twice running.
        pub camp_last: Vec<u8> = Vec::new();
        /// Boss lifecycle state, indexed by the map's lair row.
        pub lairs: Vec<crate::game::Lair> = Vec::new();
        /// The forest as it stands: what is down, and what has been put up.
        pub trees: Forest = Forest::default();
        /// Blows dealt and not yet felt. Filled and emptied inside one tick.
        pub hits: VecDeque<Hit> = VecDeque::new();
        /// Orders refused during the latest advance, including player requests
        /// rechecked before application and queued orders that no longer hold.
        /// Cleared when advancement starts; [`super::DelayLine::advance`]
        /// transfers these to its refusal output.
        pub refused: Vec<crate::game::RefusedOrder> = Vec::new();
        /// Which entities exist.
        pub entities: EntityAllocator = EntityAllocator::new();
        /// Each side's Glyph of Fortification: Radiant's, then Dire's.
        pub glyphs: [Glyph; 2] = [Glyph::fresh(bota_core::map_of(bota_proto::MapId(0)).schedule()); 2];
        /// Which of the map's objectives the match stands up.
        pub objectives: bota_proto::ObjectiveSet = bota_proto::ObjectiveSet::NONE;
        /// Trusted match setup's modifiers, put on each unit as it is stood up.
        pub spawn_modifiers: Vec<SpawnModifier> = Vec::new();
        /// The FOW viewers showing, at most [`MAX_FOW_VIEWERS`](crate::game::MAX_FOW_VIEWERS).
        pub fow_viewers: Vec<crate::game::FowViewer> = Vec::new();
        /// Trusted match setup's economic events still to come, in tick order.
        pub economy_events: crate::game::EconomySchedule = crate::game::EconomySchedule::default();
        /// Which kinds of rune the match spawns.
        pub runes: bota_proto::RuneSet = bota_proto::RuneSet::NONE;
        /// What the power runes have spawned in the cycle they are in.
        pub rune_cycle: bota_core::PowerCycle = bota_core::PowerCycle::default();
        /// How many river runes have been put out, which keys the draws of the
        /// next.
        pub rune_draws: u32 = 0;
        /// Both sides' Scan: charges and the scans that are looking. Absent for a side until it
        /// scans or a cheat touches its Scan, from when the clock alone tells the charges.
        pub scans: crate::game::ScanBook = crate::game::ScanBook::default();
        /// Neutral item crafting toggle and per-seat Madstone/offer state. Disabled by default,
        /// contributing zero bytes to the world fingerprint when off.
        pub neutral_crafting: crate::game::NeutralCraftingWorld = crate::game::NeutralCraftingWorld::default();
        /// Optional per-match rule overrides (death cap and fixed hero respawn duration).
        /// Absent by default, contributing zero bytes to the world fingerprint when unset.
        pub rule_overrides: RuleOverrides = RuleOverrides::default();
        /// Active Witch Doctor Death Wards and delayed Paralyzing Cask bounces.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub witch_doctor: crate::game::WitchDoctorState = crate::game::WitchDoctorState::default();
        /// Item Wave C zones, scans, passive cooldowns, and reflection guard.
        /// Empty by default, contributing zero bytes to the world fingerprint when unused.
        pub item_wave_c: crate::game::ItemWaveCState = crate::game::ItemWaveCState::default();
        /// Active Item Wave D state (Essence Distiller bottles, Bloodslinger shots, charge timers).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub item_wave_d: crate::game::ItemWaveDState = crate::game::ItemWaveDState::default();
        /// Active Item Wave E runtime state (Manta splits, Meteors, Midas recharges, Aeon procs).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub item_wave_e: crate::game::ItemWaveEState = crate::game::ItemWaveEState::default();
        /// Active Sniper Shrapnel zones, charges, and Assassinate kill tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub sniper: crate::game::SniperState = crate::game::SniperState::default();
        /// Active Tidehunter Dead in the Water anchors, Leviathan's Catch fish, and level tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tidehunter: crate::game::TidehunterState = crate::game::TidehunterState::default();
        /// Active Viper Nethertoxin projectiles/pools, Nose Dive flights, and Scepter ramp.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub viper: crate::game::ViperState = crate::game::ViperState::default();
        /// Active Death Prophet spirits, Silence projectiles, and ability charge slots.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub death_prophet: crate::game::DeathProphetState = crate::game::DeathProphetState::default();
        pub riki: crate::game::RikiState = crate::game::RikiState::default();
        /// Active Slark Depth Shroud clouds, Barracuda timers, and Scepter Pounce charges.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub slark: crate::game::SlarkState = crate::game::SlarkState::default();
        /// Active Gyrocopter Homing Missiles, Call Down strikes, Afterburner stacks, and Side Gunner clocks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub gyrocopter: crate::game::GyrocopterState = crate::game::GyrocopterState::default();
        /// Active Razor Plasma Field rings, Static Links, and Storm Surge internal cooldowns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub razor: crate::game::RazorState = crate::game::RazorState::default();
        pub crystal_maiden: crate::game::CrystalMaidenState =
            crate::game::CrystalMaidenState::default();
        /// Active Wave F4b neutral artifact runtime state (zones, barriers, procs, broken regalia).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub neutral_items_rt: crate::game::NeutralItemsState = crate::game::NeutralItemsState::default();
        /// Recent non-fountain teleport starts for the 25s / 1100u multi-TP channel penalty.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub recent_teleports: crate::game::RecentTeleports = crate::game::RecentTeleports::default();
        /// Active generic circular ground zones (DoT/HoT/modifiers/vision).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub ground_zones: crate::game::GroundZones = crate::game::GroundZones::default();
        /// Active generic directional linear/cone spell waves.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub linear_waves: crate::game::LinearWaves = crate::game::LinearWaves::default();
        /// Active tracked hero timed summons/wards (FIFO owner caps, hit-count health, ResetHero).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub timed_summons: crate::game::TimedSummons = crate::game::TimedSummons::default();
        /// Active Shadow Shaman Shackles channels and Urnaconda flights.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub shadow_shaman: crate::game::ShadowShamanState = crate::game::ShadowShamanState::default();
        /// Active Mars Spear of Mars projectiles and Arena of Blood walls.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub mars: crate::game::MarsState = crate::game::MarsState::default();
        /// Active Tusk Ice Shards flights, Snowballs, and Tag Team auras.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tusk: crate::game::TuskState = crate::game::TuskState::default();
        /// Active Snapfire Firesnap Cookie hops, Lil' Shredder counters, Gobble Up bellies, and magma globs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub snapfire: crate::game::SnapfireState = crate::game::SnapfireState::default();
        /// Active Dawnbreaker Starbreaker combos, Celestial Hammers, and Solar Guardian flights.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dawnbreaker: crate::game::DawnbreakerState = crate::game::DawnbreakerState::default();
        /// Active Primal Beast Onslaughts, Tramples, Uproar waves, Rock Throws, and Pulverizes.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub primal_beast: crate::game::PrimalBeastState = crate::game::PrimalBeastState::default();
        /// Active Dark Seer Vacuum pulls, Surge Shard trails, Normal Punch trackers, and Walls of Replica.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dark_seer: crate::game::DarkSeerState = crate::game::DarkSeerState::default();
        /// Active Huskar Burning Spear stacks, Shard cleanses, and Life Break leaps.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub huskar: crate::game::HuskarState = crate::game::HuskarState::default();
        /// Active Medusa Mystic Snakes, Gorgon's Grasp rings, and Stone Gaze trackers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub medusa: crate::game::MedusaState = crate::game::MedusaState::default();
        /// Active Centaur Warrunner Hoof Stomp wind-ups, Stampedes, and cart passengers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub centaur: crate::game::CentaurState = crate::game::CentaurState::default();
        /// Active Bloodseeker Blood Rites, Rupture trackers, and Thirst lingers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bloodseeker: crate::game::BloodseekerState = crate::game::BloodseekerState::default();
        /// Active Slardar Water Puddles, Corrosive Haze trails, and Guardian Sprint bursts.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub slardar: crate::game::SlardarState = crate::game::SlardarState::default();
        /// Active Leshrac Split Earth pulses, Diabolic Edict salvos, Lightning Storm chains, and Pulse Novas.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub leshrac: crate::game::LeshracState = crate::game::LeshracState::default();
        /// Active Bristleback rear-damage counters, Scepter Quill Spray barrages, and Shard Hairballs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bristleback: crate::game::BristlebackState = crate::game::BristlebackState::default();
        /// Per-seat drafted ability kits for Ability Draft matches.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub drafted_kits: crate::game::DraftedKits = crate::game::DraftedKits::default();
        /// Active Ursa L25R Earthshock ability charges. Empty by default (zero bytes in StateHash).
        pub earthshock_charges: crate::game::EarthshockChargeTable =
            crate::game::EarthshockChargeTable::default();
        /// Active Naga Siren splits, illusions, Rip Tide counters, Songs, and nets.
        /// Empty by default (zero bytes in StateHash).
        pub naga_siren: crate::game::NagaSirenState = crate::game::NagaSirenState::default();
        /// Active Dazzle Nothl Projection soul-to-body links and return trajectories.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dazzle: crate::game::DazzleState = crate::game::DazzleState::default();
        /// Active Earth Spirit Stone Remnants, kicks, rolls, pulls, and petrifications.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub earth_spirit: crate::game::EarthSpiritState = crate::game::EarthSpiritState::default();
        /// Active Visage Soul Assumption charges, Cloak recoveries, and pending Stone Forms.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub visage: crate::game::VisageState = crate::game::VisageState::default();
        /// Active Beastmaster Wild Axes flights, Raptor clocks, and Thunderhide clocks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub beastmaster: crate::game::BeastmasterState = crate::game::BeastmasterState::default();
        /// Active Broodmother Spin Web zones, Spinner's Snare wires, and ability charges.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub broodmother: crate::game::BroodmotherState = crate::game::BroodmotherState::default();
        /// Active Techies bombs, mines, signs, M.A.D. barrels, and Reactive Tazer trackers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub techies: crate::game::TechiesState = crate::game::TechiesState::default();
        /// Active Tinker March zones/bots, Deploy Turrets, missiles, and Keen Conveyance channels.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tinker: crate::game::TinkerState = crate::game::TinkerState::default();
        /// Active Keeper of the Light channels, waves, knockbacks, Solar Binds, and Will-O-Wisp beacons.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub kotl: crate::game::KotlState = crate::game::KotlState::default();
        /// Active Elder Titan Astral Spirits and Earth Splitter cracks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub elder_titan: crate::game::ElderTitanState = crate::game::ElderTitanState::default();
        /// Active Ringmaster channels, boxes, daggers, spotlights, wheels, charges, and souvenirs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub ringmaster: crate::game::RingmasterState = crate::game::RingmasterState::default();
        /// Active Frogstomp pools, Rhapsody stances, and Catchy Lick charges and rune pulls.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub largo: crate::game::LargoState = crate::game::LargoState::default();
        /// Active Oracle runtime state (Fortune's End channels/bolts, Rain of Destiny,
        /// False Promise delay buffers, Diviner's Deck). Zero bytes in StateHash when empty.
        pub oracle: crate::game::OracleState = crate::game::OracleState::default();
        /// Active Io runtime state (Tether links, orbiting Spirits, Relocate anchors).
        /// Zero bytes in StateHash when empty.
        pub wisp: crate::game::WispState = crate::game::WispState::default();
        /// Active Hero Wave 5A runtime state (Chaos Knight Phantasm/Armageddon, Ogre Magi Multicast).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub wave5a: crate::game::Wave5aState = crate::game::Wave5aState::default();
        /// Active Venomancer Venomous Gale waves and Noxious Plague hosts.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub venomancer: crate::game::VenomancerState = crate::game::VenomancerState::default();
        /// Active Bounty Hunter Shuriken Toss flights and Shadow Walk fade states.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bounty_hunter: crate::game::BountyHunterState = crate::game::BountyHunterState::default();
        /// Active Abaddon Aphotic Shield tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub abaddon: crate::game::AbaddonState = crate::game::AbaddonState::default();
        /// Active Drow Ranger Gust waves, Multishot volleys, and Glacier hills.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub drow_ranger: crate::game::DrowRangerState = crate::game::DrowRangerState::default();
        /// Active Lina delayed Light Strike Array and Laguna Blade strikes.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub lina: crate::game::LinaState = crate::game::LinaState::default();
        /// Active Omniknight Shard delayed Purification recasts.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub omniknight: crate::game::OmniknightState = crate::game::OmniknightState::default();
        /// Jakiro runtime state (delayed Dual Breath fire, Ice Paths, Macropyres, Double Trouble).
        pub jakiro: crate::game::JakiroState = crate::game::JakiroState::default();
        /// Active Muerta runtime state (charges, ricochets, The Calling zones). Empty by default.
        pub muerta: crate::game::MuertaState = crate::game::MuertaState::default();
        /// Active Alchemist runtime state (Unstable Concoction brews). Empty by default.
        pub alchemist: crate::game::AlchemistState = crate::game::AlchemistState::default();
        /// Active Windranger Shackleshot origins, Powershot channels/arrows, Gale Force zones, and Focus Fire targets.
        /// Empty by default (zero bytes in StateHash).
        pub windrunner: crate::game::WindrunnerState = crate::game::WindrunnerState::default();
        /// Active Lifestealer Infest host links. Empty by default (zero bytes in StateHash).
        pub life_stealer: crate::game::LifeStealerState = crate::game::LifeStealerState::default();
        /// Runtime state for Magnus (Shockwave, Skewer, Horn Toss). Empty by default (zero bytes in StateHash).
        pub magnataur: crate::game::MagnataurState = crate::game::MagnataurState::default();
        /// Runtime state for Nyx Assassin (Impale, Spiked Carapace, Scarab Metabolism). Empty by default (zero bytes in StateHash).
        pub nyx: crate::game::NyxAssassinState = crate::game::NyxAssassinState::default();
        /// Active Ancient Apparition Ice Blast tracers, hail projectiles, and Ice Vortices.
        /// Empty by default (zero bytes in StateHash).
        pub ancient_apparition: crate::game::AncientApparitionState =
            crate::game::AncientApparitionState::default();
        /// Active Disruptor Glimpse history/travels, Kinetic barriers, Static Storms, and Repulsion.
        /// Empty by default (zero bytes in StateHash).
        pub disruptor: crate::game::DisruptorState = crate::game::DisruptorState::default();
        /// Active Tiny runtime state (Avalanche waves, Toss flights, Tree Throws, Volley channels, Toss charges).
        pub tiny: crate::game::TinyState = crate::game::TinyState::default();
        /// Active Hoodwink runtime state (Acorns, Bushwhack nets/traps, Decoys, Boomerangs, Sharpshooter).
        pub hoodwink: crate::game::HoodwinkState = crate::game::HoodwinkState::default();
        /// Active Kunkka runtime state (torrents, X marks, tidal waves, ghostships, rum pools).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub kunkka: crate::game::KunkkaState = crate::game::KunkkaState::default();
        /// Active Sand King runtime state (sand storms, epicenters, shard timers).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub sand_king: crate::game::SandKingState = crate::game::SandKingState::default();
        /// Active Pugna blasts, wards, life drains, and Scepter Oblivion Savant charges.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub pugna: crate::game::PugnaState = crate::game::PugnaState::default();
        /// Active Dark Willow brambles, Shadow Realm state, Cursed Crowns, Bedlams, and Terrorizes.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dark_willow: crate::game::DarkWillowState = crate::game::DarkWillowState::default();
        /// Active Storm Spirit remnants, Ball Lightning zips, Electric Vortex pulls, and Galvanized stacks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub storm_spirit: crate::game::StormSpiritState = crate::game::StormSpiritState::default();
        /// Active Devour charges and payouts, Doom auras, and Lvl? Pain curses.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub doom_bringer: crate::game::DoomBringerState = crate::game::DoomBringerState::default();
        /// Active Mirana Sacred Arrows, Leap flights, charge tables, and Moonlight Shadow buffs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub mirana: crate::game::MiranaState = crate::game::MiranaState::default();
        /// Active Enigma Malefice tracks, Eidolon split counters, and Black Hole channels.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub enigma: crate::game::EnigmaState = crate::game::EnigmaState::default();
        /// Active Timbersaw Timber Chains, Reactive Armor Scepter bombs, Flamethrowers, and Chakrams.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub shredder: crate::game::ShredderState = crate::game::ShredderState::default();
        /// Active Outworld Destroyer Scepter cooldowns, Astral mana steals, and prisons.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub obsidian_destroyer: crate::game::ObsidianDestroyerState =
            crate::game::ObsidianDestroyerState::default();
        /// Active Winter Wyvern Arctic Burn hit-tracking and Eldwurm's Edda grants.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub winter_wyvern: crate::game::WinterWyvernState =
            crate::game::WinterWyvernState::default();
        /// Active Weaver Time Lapse history, Swarm beetles, Shukuchi casts, Geminate queue, and Threads of Fate.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub weaver: crate::game::WeaverState = crate::game::WeaverState::default();
        /// Active Shadow Demon Disruptions, Disseminates, Shadow Poison waves/tracks, and Demonic Purges/Cleanses.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub shadow_demon: crate::game::ShadowDemonState = crate::game::ShadowDemonState::default();
        /// Active Faceless Void dashes, backtrack damage history, dilations, and Chronospheres.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub faceless_void: crate::game::FacelessVoidState = crate::game::FacelessVoidState::default();
        /// Active Nature's Prophet Wrath of Nature bounce chains.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub furion: crate::game::FurionState = crate::game::FurionState::default();
        /// Active Death Pact health, Skeleton Walk fades, Burning Barrage and Burning Army.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub clinkz: crate::game::ClinkzState = crate::game::ClinkzState::default();
        /// Active Clockwerk Battery Assault, Power Cogs, Rocket Flares, and Hookshots.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub rattletrap: crate::game::RattletrapState = crate::game::RattletrapState::default();
        /// Active Bane Nightmares, Fiend's Grip channels/Scepter illusions, and Brain Sap primaries.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bane: crate::game::BaneState = crate::game::BaneState::default();
        /// Active Spectre Spectral Daggers, dark path trails, and Shadow Step / Haunt illusions.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub spectre: crate::game::SpectreState = crate::game::SpectreState::default();
        /// Active Templar Assassin Psionic Traps, Meld anchors, Inner Peace timers, and Projections.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub templar_assassin: crate::game::TemplarAssassinState =
            crate::game::TemplarAssassinState::default();
        /// Active Puck Illusory Orbs and Dream Coil tethers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub puck: crate::game::PuckState = crate::game::PuckState::default();
        /// Active Batrider Flamebreak flights, Firefly trails, and Flaming Lasso drags.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub batrider: crate::game::BatriderState = crate::game::BatriderState::default();
        /// Active Treant Protector vines, enchanted trees, Living Armor blocks, and Leech Seed pulses.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub treant: crate::game::TreantState = crate::game::TreantState::default();
        /// Active Enchantress dominated creeps, Nature's Attendants clouds, and Little Friends orders. Emits zero bytes to `StateHash` when empty.
        pub enchantress: crate::game::EnchantressState = crate::game::EnchantressState::default();
        /// Active Underlord Firestorms, Pits of Malice, Atrophy Aura stacks, and Fiend's Gate portals.
        /// Emits zero bytes to `StateHash` when empty.
        pub underlord: crate::game::UnderlordState = crate::game::UnderlordState::default();
        /// Active Fire Remnants, Sleight of Fist, dashes, and Flame Guard burns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub ember_spirit: crate::game::EmberSpiritState = crate::game::EmberSpiritState::default();
        /// Active Aether Remnants, pulls, Dissimilate portals, pulses, and mark targets.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub void_spirit: crate::game::VoidSpiritState = crate::game::VoidSpiritState::default();
        /// Spent ability charges that are recharging.
        pub ability_charges: crate::game::AbilityCharges = crate::game::AbilityCharges::default();
        /// Active Phoenix dives, Fire Spirits, Sun Ray beams, and Supernova Suns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub phoenix: crate::game::PhoenixState = crate::game::PhoenixState::default();
        /// Active Pangolier Swashbuckle dashes, Shield Crash hops, Rolling Thunder, and Roll Up.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub pangolier: crate::game::PangolierState = crate::game::PangolierState::default();
        /// Active Marci Unleash flurries, shared Bodyguard barriers and counterattack cooldowns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub marci: crate::game::MarciState = crate::game::MarciState::default();
        /// Active Grimstroke Stroke waves, Phantom's Embrace phantoms, Ink Swells, Soulbinds, and Dark Portraits.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub grimstroke: crate::game::GrimstrokeState = crate::game::GrimstrokeState::default();
        /// Active Monkey King perches, leaps, Primal Spring channels, and Wukong's Command arenas.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub monkey_king: crate::game::MonkeyKingState = crate::game::MonkeyKingState::default();
        /// Active Troll Warlord Fervor trackers and Whirling Axes projectiles/spins.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub troll_warlord: crate::game::TrollWarlordState = crate::game::TrollWarlordState::default();
        /// Active Phantom Lancer Doppelganger banishes and Phantom Rush trackers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub phantom_lancer: crate::game::PhantomLancerState = crate::game::PhantomLancerState::default();
        /// Active Terrorblade Terror Wave rings and Reflection illusion links.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub terrorblade: crate::game::TerrorbladeState = crate::game::TerrorbladeState::default();
        /// Tormentor lifecycle, Unyielding Shield, The Shining, and post-death Alleviation state.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tormentor: crate::game::TormentorState = crate::game::TormentorState::default();
    }

    body {
        /// Where each entity stands.
        pub transform: Transform;
        /// The room each entity takes.
        pub hull: Hull;
        /// Applied stat changes on each entity.
        pub applied: AppliedModifiers;
        /// The push each entity being carried is under.
        pub push: crate::game::Push;
        /// Non-evictable per-source contact clocks.
        pub contacts: crate::game::Contacts;
        /// The feast of souls each entity that cast one has on it.
        pub feast: crate::game::Feast;
        /// The route each walker is on.
        pub route: Route;
        /// The next stretch of each walker's walk.
        pub plan: Plan;
        /// How each walker has been moving.
        pub motion: Motion;
        /// The order each entity is following.
        pub orders: Orders;
        /// The orders each entity has queued behind the one it follows.
        pub queue: crate::game::OrderQueue;
        /// The orders each entity was given in a cast point, to carry out once
        /// the cast has gone off (Dota's pseudo-queue): the casts given there in
        /// turn, or the one move, attack or the like that replaced them.
        pub waiting: crate::game::OrderQueue;
        /// Who each entity is set on. Absent when it is set on nobody.
        pub target: Target;
        /// What each entity is doing.
        pub action: Action;
        /// The item errand each entity is walking to carry out.
        pub handling: Handling;
        /// Which sides see each entity, worked out afresh every tick.
        pub visibility: Visibility;
        /// Sight each entity showed the sides it struck at.
        pub exposure: Exposure;
        /// The warp each unit channelling at a Twin Gate has under way.
        pub warp: crate::game::Warp;
    }

    tables {
        /// What kind of thing each entity is.
        pub kind: UnitKind;
        /// Which side each entity is on.
        pub team: Team;
        /// Health, for whatever can be hurt.
        pub health: Health;
        /// Mana, for whatever spends it.
        pub mana: Mana;
        /// Hero levels.
        pub level: Level;
        /// Upgrade intervals a creep spawned after.
        pub upgrades: Upgrades;
        /// What a creep was raised with at its spawn beyond its kind.
        pub stat_bonus: crate::game::StatBonus;
        /// Building tiers.
        pub tier: Tier;
        /// What is on each entity.
        pub modifiers: Modifiers;
        /// The hook each entity that is one is flying.
        pub hook: Hook;
        /// What each entity that is an ability's mark shows.
        pub mark: Mark;
        /// The line of a requiem each entity that is one is flying.
        pub requiem_line: RequiemLine;
        /// The chain of damage each entity that is one is leaping along.
        pub chain: crate::game::Chain;
        /// The Blood Grenade each entity that is one is flying.
        pub grenade: crate::game::Grenade;
        /// The errand each courier is on.
        pub errand: Errand;
        /// How long each entity that stands for a time has left.
        pub expiry: Expiry;
        /// What a creep keeps while marching its lane.
        pub march: March;
        /// What a lane creep keeps about the fight it is in.
        pub lane_ai: LaneAi;
        /// What a neutral keeps about being drawn away.
        pub neutral_ai: NeutralAi;
        /// Which camp a neutral belongs to.
        pub camp_home: CampHome;
        /// Which kind of neutral each neutral is.
        pub neutral: bota_core::NeutralKind;
        /// Which lane an entity belongs to.
        pub lane: Lane;
        /// Which of its lane's two barracks a building is.
        pub rax: Rax;
        /// Backdoor protection of the structures that have it.
        pub backdoor: Backdoor;
        /// What killing an entity pays.
        pub bounty: Bounty;
        /// Each Outpost's home side.
        pub outpost: crate::game::Outpost;
        /// The capture under way at each Outpost being captured.
        pub capture: crate::game::Capture;
        /// The standing-zone countdown of each entity that keeps one.
        pub zone: crate::game::Zone;
        /// Which seat owns an entity.
        pub owner: SlotId;
        /// Which hero a hero entity is.
        pub hero: HeroId;
        /// Which hero each entity that is an illusion shows as.
        pub illusion: crate::game::Illusion;
        /// The rune each entity that is one is.
        pub rune: crate::game::Rune;
        /// What each Lotus Pool holds.
        pub pool: crate::game::LotusPool;
        /// What each entity carries.
        pub inventory: Inventory;
        /// What each entity can cast.
        pub abilities: AbilityBook;
        /// The stack each entity that is a ground item holds.
        pub loot: Loot;
        /// Missiles in flight.
        pub projectile: Projectile;
        /// Each Twin Gate's pair and exit.
        pub gate: crate::game::TwinGate;
        /// Historical lane-creep spawn tier. Normal is represented by an absent row.
        pub creep_tier: CreepTier;
        /// Expanding item waves, with independent per-cast hit history.
        pub area_wave: crate::game::AreaWave;
        /// The spell each entity that is one is striking in pulses.
        pub pulser: crate::game::Pulser;
        /// The shot each entity that is one is bouncing on.
        pub bouncer: crate::game::Bouncer;
        /// The next eligible attempt for a neutral that let a cast opportunity pass.
        pub neutral_cast_wait: u32;
        pub boulder: crate::game::BoulderFlight;
        pub shockwave: crate::game::Shockwave;
        /// Per-entity pseudo-random sequences (evasion, accuracy, pierce, crit, block).
        pub prd: crate::game::PrdBank;
        /// Homing spell projectiles in flight (Storm Hammer, Shadow Strike, Scream of Pain, ...).
        pub tracking: crate::game::TrackingProjectile;
        /// Directional ground waves and expanding cones (Earth Spike, Sonic Wave, ...).
        pub ground_wave: crate::game::GroundWave;
        /// Active Mana Drain channel state on Lion.
        pub mana_drain: crate::game::ManaDrainState;
        /// Dead enemy heroes tracked by Lion's To Hell innate.
        pub to_hell_victims: crate::game::ToHellVictims;
    }

    derived {
        /// The numbers each entity fights by, worked out afresh every tick.
        pub stats: Stats;
        /// Which kind of unit each entity is.
        pub def: Def;
    }

    scratch {
        /// The forest and the ground of [`World::map`].
        pub terrain: &'static crate::game::MapTerrain = crate::game::terrain_of(bota_core::map_of(bota_proto::MapId(0)));
        /// The ground as bodies meet it: what stands where, and the room a body
        /// has anywhere.
        pub clearance: crate::game::Clearance = crate::game::Clearance::open();
        /// The same ground with structures, excluding trees for tree-walking bodies.
        pub tree_clearance:crate::game::Clearance=crate::game::Clearance::open();
        /// The scratch routes are searched in.
        pub planner: crate::game::Planner = crate::game::Planner::new();
        /// The height of the ground everywhere.
        pub ground: crate::game::Ground = crate::game::Ground::of(crate::game::terrain_of(bota_core::map_of(bota_proto::MapId(0))));
        /// Which cells stop a sight line: high ground, trees and the map's own
        /// walls.
        pub sight_block: bota_core::SightBlock = bota_core::SightBlock::of_ground(&|at| ground.tier(at));
        /// Blows felt this tick, for whatever answers to them.
        pub landed: VecDeque<Landed> = VecDeque::new();
        /// Attacks that missed this tick, for whatever answers to them.
        pub missed: VecDeque<Missed> = VecDeque::new();
        /// What abilities and items told of this tick. Drained by the tick.
        pub events: Vec<crate::game::Event> = Vec::new();
        /// The walked route of every lane, by team then lane, on the ground as
        /// it stood when laid. None since the ground last changed.
        pub lane_routes: Option<[[Vec<bota_proto::Vec2>; 3]; 2]> = None;
        /// Reused stable entity snapshot for systems that mutate other world tables.
        pub(crate) entity_scratch: Vec<Entity> = Vec::new();
        /// Whether this tick's systems take the entities from the last slot
        /// down rather than from the first up. Drawn afresh every tick.
        pub(crate) backwards: bool = false;
        /// Reused active-modifier buffer for systems that edit modifiers while
        /// reading them.
        pub(crate) modifier_scratch: Vec<Modifier> = Vec::new();
        /// Units whose timed life ran out this tick, for the expiry pass to take
        /// away. Filled and emptied inside one tick.
        pub(crate) lapsed_lives: Vec<Entity> = Vec::new();
        /// Reused buffers the sight system reads the world into.
        pub(crate) sight_scratch: SightScratch = SightScratch::new();
        /// Reused room targets are chosen among.
        pub(crate) candidates: Candidates = Candidates::default();
        /// Reused room auras are handed out in.
        pub(crate) aura_scratch: AuraScratch = AuraScratch::default();
        /// Reused room sleeping neutrals look for what wakes them in.
        pub(crate) jungle_spots: Spots<Entity> = Spots::default();
        /// A landing stays still until the damage phase applies its damage-first disable.
        pub(crate) landing_hold:Vec<Entity>=Vec::new();
        /// Where every body stood at the start of this tick's walking.
        pub bodies: crate::game::BodyIndex = crate::game::BodyIndex::empty();
        /// The scratch local plans are searched in.
        pub local_scratch: crate::game::LocalScratch = crate::game::LocalScratch::new();
        /// Reused room for the bodies the index is laid from.
        pub(crate) body_scratch: Vec<crate::game::Body> = Vec::new();
        /// Reused room for the circles a stalled walker routes round.
        pub(crate) extra_scratch: Vec<(bota_proto::Vec2, bota_proto::Fixed)> = Vec::new();
    }
}

impl Default for World {
    fn default() -> Self {
        World::new()
    }
}

impl World {
    /// Starts timing a region of the tick, for the phase profile.
    pub(crate) fn scope(&self, phase: Phase) -> ScopeGuard {
        ScopeGuard::new(phase, self.tick, self.entities.len())
    }

    /// Where one entity puts another among those it cannot otherwise tell
    /// apart: a rank drawn from the match's seed for the pair of slots, the
    /// same every tick, so ties go to neither side by standing.
    pub(crate) fn tie_rank(&self, seeker: Entity, candidate: Entity) -> u64 {
        let seed = self.rng.seed();
        let mut key = u64::from_le_bytes([
            seed[0], seed[1], seed[2], seed[3], seed[4], seed[5], seed[6], seed[7],
        ]);
        for part in [seeker.index().0, candidate.index().0] {
            key = mix64(key ^ u64::from(part));
        }
        key
    }

    /// Takes a reusable stable snapshot of all entities currently standing,
    /// in the order this tick takes them.
    pub(crate) fn take_entity_snapshot(&mut self) -> Vec<Entity> {
        let mut entities = std::mem::take(&mut self.entity_scratch);
        assert!(entities.is_empty());
        entities.extend(self.entities.iter());
        if self.backwards {
            entities.reverse();
        }
        entities
    }

    /// Returns a consumed entity snapshot for reuse by the next system.
    pub(crate) fn recycle_entity_snapshot(&mut self, mut entities: Vec<Entity>) {
        entities.clear();
        assert!(self.entity_scratch.is_empty());
        self.entity_scratch = entities;
    }

    /// Adds an entity carrying no components.
    pub fn spawn(&mut self) -> Entity {
        self.entities.alloc()
    }

    /// Who an entity is set on, if it is set on anybody.
    pub fn target_of(&self, entity: Entity) -> Option<Entity> {
        self.target.get(entity).map(|Target(on)| *on)
    }

    /// Sets an entity on another.
    pub fn set_target(&mut self, entity: Entity, on: Entity) {
        self.target.insert(entity, Target(on));
        if let Some(orders) = self.orders.get_mut(entity) {
            orders.demoted = None;
        }
    }

    /// Lays a blow `inflictor` deals on the queue, felt and forgotten inside
    /// this tick.
    pub fn push_hit(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: bota_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        self.push_hit_with_effect(
            source,
            target,
            amount,
            kind,
            crate::game::HitEffect::None,
            inflictor,
        );
    }

    /// Leaves a blow carrying amplification captured by an in-flight source.
    pub(crate) fn push_hit_with_amp(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: bota_proto::DamageKind,
        damage_amp_bp: i32,
        inflictor: Option<Inflictor>,
    ) {
        self.hits.push_back(Hit::spell(
            source,
            inflictor,
            target,
            amount,
            kind,
            damage_amp_bp.saturating_add(self.devour_spell_amp_bp(source, inflictor)),
        ));
    }

    /// Leaves reflected damage on the queue (Dota's `DOTA_DAMAGE_FLAG_REFLECTION` +
    /// `NO_SPELL_AMPLIFICATION` + `NO_SPELL_LIFESTEAL`): unamplified, neither an attack nor a
    /// spell, so it respects armor and barriers without granting lifesteal, spell lifesteal, or
    /// triggering return damage in turn.
    pub(crate) fn push_reflected_hit(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: bota_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        self.hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source,
            inflictor,
            target,
            amount,
            kind,
            damage_amp_bp: bota_core::rules::NOMINAL_BP,
            attack: false,
            spell: false,
            striker: None,
            pierces: false,
            uphill: false,
            effect: crate::game::HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            reflected: true,
            pierces_immunity: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
            no_lifesteal: false,
            chaos_strike: false,
            vendetta: None,
            tidebringer: None,
        });
    }

    /// Non-lethal reflected damage (Dota's `DOTA_DAMAGE_FLAG_REFLECTION` +
    /// `NO_SPELL_AMPLIFICATION` + `NO_SPELL_LIFESTEAL` + `NON_LETHAL`): used by
    /// Queen of Pain's Scream of Pain self-reflection.
    pub(crate) fn push_sparing_reflected_hit(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: bota_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        self.hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source,
            inflictor,
            target,
            amount,
            kind,
            damage_amp_bp: bota_core::rules::NOMINAL_BP,
            attack: false,
            spell: false,
            striker: None,
            pierces: false,
            uphill: false,
            effect: crate::game::HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: true,
            reflected: true,
            pierces_immunity: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
            no_lifesteal: false,
            chaos_strike: false,
            vendetta: None,
            tidebringer: None,
        });
    }

    /// Lays on the queue a blow of `kind` that never takes the last point
    /// (Dota's non-lethal damage), however it is amplified on the way. One
    /// that `removes` health (Dota's HP Removal) is mitigated as damage of
    /// its kind and sets off nothing that answers to damage.
    pub(crate) fn push_sparing(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: bota_proto::DamageKind,
        inflictor: Option<Inflictor>,
        removes: bool,
    ) {
        // Spell amplification leaves HP Removal alone (Liquipedia, *Damage Manipulation*: it
        // "does not amplify damage flagged as HP removal").
        let damage_amp_bp = if removes {
            self.outgoing_damage_amp_bp(source, kind)
        } else {
            self.outgoing_spell_amp_bp(source, kind)
        };
        self.push_sparing_hit(
            Hit::spell(source, inflictor, target, amount, kind, damage_amp_bp)
                .with_removal(removes),
        );
    }

    /// Queues non-lethal damage with its outgoing amplification already set.
    pub(crate) fn push_sparing_hit(&mut self, mut hit: Hit) {
        hit.spares = true;
        self.hits.push_back(hit);
    }

    /// Lays a blow splashed off an attack on the queue: no spell's.
    pub(crate) fn push_splash_hit(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        inflictor: Option<Inflictor>,
        category: crate::game::Category,
    ) {
        let kind = bota_proto::DamageKind::Physical;
        let damage_amp_bp = self.outgoing_damage_amp_bp(source, kind);
        self.hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source,
            inflictor,
            target,
            amount,
            kind,
            damage_amp_bp,
            attack: false,
            spell: false,
            striker: None,
            pierces: false,
            uphill: false,
            effect: crate::game::HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            reflected: false,
            pierces_immunity: false,
            riders: crate::game::Riders::NONE,
            category,
            no_lifesteal: false,
            chaos_strike: false,
            vendetta: None,
            tidebringer: None,
        });
    }

    /// Lays a blow on the queue with an effect on top of its damage, which
    /// `inflictor` puts on as well.
    pub fn push_hit_with_effect(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: bota_proto::DamageKind,
        effect: crate::game::HitEffect,
        inflictor: Option<Inflictor>,
    ) {
        let damage_amp_bp = self
            .outgoing_spell_amp_bp(source, kind)
            .saturating_add(self.devour_spell_amp_bp(source, inflictor));
        self.hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source,
            inflictor,
            target,
            amount,
            kind,
            damage_amp_bp,
            attack: false,
            spell: true,
            striker: None,
            pierces: false,
            uphill: false,
            effect,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            reflected: false,
            pierces_immunity: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
            no_lifesteal: false,
            chaos_strike: false,
            vendetta: None,
            tidebringer: None,
        });
    }

    /// Tells an entity what to do, leaving what it is waiting on alone.
    pub fn set_order(&mut self, entity: Entity, order: UnitOrder) {
        match self.orders.get_mut(entity) {
            Some(orders) => orders.current = order,
            None => {
                self.orders.insert(
                    entity,
                    Orders {
                        current: order,
                        cooldown: 0,
                        release_cooldown: 0,
                        demoted: None,
                        pending: None,
                        immediate: None,
                    },
                );
            }
        }
    }

    /// Puts an entity on a side, and gives it its row of sight, seen by that
    /// side from this moment.
    pub fn set_team(&mut self, entity: Entity, team: Team) {
        self.team.insert(entity, team);
        match self.visibility.get_mut(entity) {
            Some(seen) => seen.add(team),
            None => {
                let mut seen = Visibility::NONE;
                seen.add(team);
                self.visibility.insert(entity, seen);
            }
        }
    }
}

/// Lifecycle reason for [`World::teardown_unit_combat_state`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TeardownReason {
    /// Normal unit death (`fight::bury_entity`).
    Death,
    /// Aegis / reincarnation death (`reincarnation::begin_reincarnation`).
    Reincarnation,
    /// Hero Demo reset or created-seat removal (`cheats::reset_hero` / `remove_created_seat`).
    Reset,
    /// Entity removal from the world (`World::despawn`).
    Despawn,
}

impl World {
    /// Single exhaustive teardown funnel for combat, hero, and item runtime state owned by
    /// `entity` across all four lifecycle boundaries (`Death`, `Reincarnation`, `Reset`, `Despawn`).
    pub(crate) fn teardown_unit_combat_state(&mut self, entity: Entity, reason: TeardownReason) {
        let full = matches!(reason, TeardownReason::Reset | TeardownReason::Despawn);
        let reset = matches!(reason, TeardownReason::Reset);

        // 1. Channels, toggles, and active combat modifiers that always end when leaving play.
        self.cancel_action(entity);
        self.rot_goes_out(entity);
        self.voodoo_restoration_off(entity);
        self.unholy_strength_off_on_death(entity);
        self.death_ward_ends(entity, bota_proto::Target::None);
        self.witch_doctor.death_wards.retain(|w| w.owner != entity);
        self.on_death_death_prophet(entity);
        self.freezing_field_ends(entity, bota_proto::Target::None);
        self.crystal_maiden
            .freezing_field_dwell
            .retain(|d| d.caster != entity && d.target != entity);
        self.crystal_maiden.clone_hops.retain(|h| h.unit != entity);
        self.mana_drain_ends(entity, bota_proto::Target::None);
        self.upheaval_ends(entity, bota_proto::Target::None);
        self.clear_naga_siren_state(entity, full);
        self.clear_lycan_state(entity, full);
        self.clear_beastmaster_state(entity, full);
        self.clear_broodmother_state(entity, full);
        if matches!(reason, TeardownReason::Death) {
            self.on_death_techies(entity);
        }
        self.teardown_techies(entity, full);
        self.teardown_tinker(entity, full);
        self.cleanup_kotl_entity(entity, full);
        self.cleanup_elder_titan_entity(entity, full);
        self.teardown_ringmaster(entity, full);
        self.teardown_largo(entity, full);
        self.teardown_oracle(entity, full);
        self.teardown_wisp(entity, full);
        self.tricks_ends(entity, bota_proto::Target::None);
        self.break_meteor(entity);
        self.item_wave_e.manta_splits.retain(|s| s.hero != entity);
        self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
            matches!(
                h.kind,
                bota_core::ModifierKind::MantaPhase
                    | bota_core::ModifierKind::Pounce { .. }
                    | bota_core::ModifierKind::EyeOfTheStorm { .. }
                    | bota_core::ModifierKind::EarthshockHop { .. }
            ) || matches!(
                h.kind.effect_id(),
                bota_proto::EffectId::DARK_ASCENSION
                    | bota_proto::EffectId::CRIPPLING_FEAR_AURA
                    | bota_proto::EffectId::MIRROR_IMAGE_INVULN
                    | bota_proto::EffectId::SONG_OF_THE_SIREN_AURA
                    | bota_proto::EffectId::SHAPESHIFT
                    | bota_proto::EffectId::SHAPESHIFT_TRANSFORM
                    | bota_proto::EffectId::WOLF_BITE
            )
        });
        if full {
            self.earthshock_charges.0.retain(|c| c.unit != entity);
        }
        if reset {
            self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
                h.kind.effect_id() == bota_proto::EffectId::DUEL_DAMAGE_BOOST
            });
        }
        self.teardown_static_links(entity, full);
        self.teardown_shadow_shaman(entity, full);
        self.teardown_mars(entity, full);
        self.teardown_spirit_breaker(entity, full);
        self.teardown_dazzle(entity, full);
        self.wave5a.clear_for(entity);
        self.teardown_venomancer(entity, full);
        self.teardown_bounty_hunter(entity, full);
        self.teardown_abaddon(entity, full);
        self.teardown_drow_ranger(entity, full);
        self.teardown_lina(entity, full);
        self.teardown_omniknight(entity, full);
        self.teardown_vengefulspirit(entity, full);
        self.teardown_jakiro(entity, full);
        self.teardown_tusk(entity, full);
        self.teardown_snapfire(entity, full);
        self.teardown_dawnbreaker(entity, full);
        self.teardown_primal_beast(entity, full);
        self.teardown_dark_seer(entity, full);
        self.teardown_huskar(entity, full);
        self.teardown_medusa(entity, full);
        self.teardown_centaur(entity, full);
        self.teardown_bloodseeker(entity, full);
        self.teardown_slardar(entity, full);
        self.teardown_leshrac(entity, full);
        self.teardown_bristleback(entity, full);
        self.teardown_muerta(entity, full, reset);
        self.teardown_alchemist(entity, full, reset);
        self.teardown_windrunner(entity, full);
        self.teardown_life_stealer(entity, reset);
        self.teardown_magnataur(entity, full);
        self.teardown_nyx_assassin(entity, full);
        self.teardown_ancient_apparition(entity, full);
        self.teardown_disruptor(entity, full);
        self.teardown_tiny(entity, full);
        self.teardown_hoodwink(entity, full);
        self.teardown_kunkka(entity, full);
        self.teardown_sand_king(entity, full);
        self.teardown_pugna(entity, full);
        self.teardown_dark_willow(entity, full);
        self.teardown_storm_spirit(entity, full);
        self.teardown_doom_bringer(entity, full);
        self.teardown_mirana(entity, full);
        self.teardown_enigma(entity, full);
        self.teardown_shredder(entity, full);
        self.teardown_silencer(entity, full);
        self.teardown_obsidian_destroyer(entity, full);
        self.teardown_winter_wyvern(entity, full);
        self.teardown_weaver(entity, full);
        self.teardown_shadow_demon(entity, full);
        self.teardown_faceless_void(entity, full);
        self.teardown_furion(entity, full);
        self.teardown_clinkz(entity, full);
        self.teardown_rattletrap(entity, full);
        self.teardown_bane(entity, full);
        self.teardown_spectre(entity, full);
        self.teardown_templar_assassin(entity, full);
        self.teardown_puck(entity, full);
        self.teardown_batrider(entity, full);
        self.teardown_treant(entity, full);
        self.teardown_enchantress(entity, full);
        self.teardown_underlord(entity);
        self.clear_wave_hero_modifiers(entity);
        if self
            .push
            .get(entity)
            .is_some_and(|push| push.effect == Some(bota_proto::EffectId::BUNNY_HOP))
        {
            self.push.remove(entity);
        }
        self.teardown_ember_spirit(entity, full);
        self.teardown_void_spirit(entity, full);
        if full {
            self.clear_ability_charges(entity);
        }
        self.teardown_phoenix(entity, full);
        self.teardown_pangolier(entity, full);
        self.teardown_marci(entity, full);
        self.teardown_grimstroke(entity, full);
        self.cleanup_monkey_king(entity, full);
        self.cleanup_troll_warlord(entity, full);
        self.teardown_phantom_lancer(entity);
        self.teardown_terrorblade(entity, full);
        self.teardown_earth_spirit(entity, full);
        self.teardown_visage(entity, full);
        self.teardown_tormentor(entity, reason);

        // 2. Neutral artifact runtime state (preserves persistent per-match fields on Death/Reincarnation).
        let keep_persistent = matches!(
            reason,
            TeardownReason::Death | TeardownReason::Reincarnation
        );
        let slot = if reset {
            self.owner.get(entity).copied()
        } else {
            None
        };
        self.clear_neutral_items_rt_for(entity, slot, keep_persistent);

        // 3. Full teardown of lingering hero & item runtime state on Reset or Despawn.
        if full {
            self.viper.clear_unit(entity);
            self.viper.shots.retain(|s| s.pool.owner != entity);
            self.viper.pools.retain(|p| p.owner != entity);
            self.fissures.0.retain(|f| f.caster != entity);
            self.to_hell_victims.remove(entity);
            self.tidehunter.even_levels.retain(|m| m.hero != entity);
            if !self.tidehunter.anchors.is_empty() {
                let mut removed_anchors = Vec::new();
                self.tidehunter.anchors.retain(|l| {
                    let drop =
                        l.caster == entity || l.anchor == entity || (reset && l.victim == entity);
                    if drop {
                        removed_anchors.push(*l);
                    }
                    !drop
                });
                for l in removed_anchors {
                    self.remove_modifiers_where(
                        l.victim,
                        crate::game::RemovalReason::Teardown,
                        |h| matches!(h.kind, bota_core::ModifierKind::DeadInTheWater { .. }),
                    );
                    if l.anchor != entity && self.entities.contains(l.anchor) {
                        self.despawn(l.anchor);
                    }
                }
            }
            if !self.tidehunter.fish.is_empty() {
                let mut removed_fish = Vec::new();
                self.tidehunter.fish.retain(|f| {
                    let drop = f.owner == entity || f.entity == entity;
                    if drop {
                        removed_fish.push(*f);
                    }
                    !drop
                });
                for f in removed_fish {
                    if f.entity != entity && self.entities.contains(f.entity) {
                        self.despawn(f.entity);
                    }
                }
            }
            self.witch_doctor.cask_bounces.retain(|b| b.owner != entity);
            self.death_prophet
                .silence_orbs
                .retain(|o| o.owner != entity);
            self.death_prophet.charges.retain(|c| c.owner != entity);
            self.slark.shrouds.retain(|s| s.owner != entity);
            self.slark.barracudas.retain(|b| b.unit != entity);
            self.slark.pounce_charges.retain(|c| c.unit != entity);
            if reset || self.kind.get(entity) == Some(&UnitKind::Hero) {
                let live: Vec<Entity> = self.entities.iter().collect();
                for other in live {
                    self.remove_modifiers_where(other, crate::game::RemovalReason::Teardown, |h| {
                        h.source == Some(entity)
                            && (matches!(h.kind, bota_core::ModifierKind::PounceLeash { .. })
                                || (reset
                                    && (matches!(
                                        h.kind,
                                        bota_core::ModifierKind::EssenceShiftDebuff
                                    ) || h.kind.effect_id() == bota_proto::EffectId::ECLIPSE)))
                    });
                    if reset {
                        if let Some(c) = self.contacts.get_mut(other) {
                            c.0.retain(|k| {
                                !(k.source == entity && k.ability == bota_proto::AbilityId::ECLIPSE)
                            });
                        }
                        if other != entity
                            && self.chain.get(other).is_some_and(|c| c.source == entity)
                        {
                            self.chain.remove(other);
                            self.entities.free(other);
                        }
                    }
                }
            }
            if !self.gyrocopter.missiles.is_empty() {
                let mut removed_missiles = Vec::new();
                self.gyrocopter.missiles.retain(|m| {
                    let drop = m.owner == entity || (reset && m.target == entity);
                    if drop {
                        removed_missiles.push(*m);
                    }
                    !drop
                });
                for m in removed_missiles {
                    self.clear_homing_marker(m.target, m.owner);
                    if m.entity != entity && self.entities.contains(m.entity) {
                        self.despawn(m.entity);
                    }
                }
            }
            self.gyrocopter.call_downs.retain(|s| s.owner != entity);
            self.gyrocopter.afterburner.retain(|s| s.owner != entity);
            self.gyrocopter.side_gunners.retain(|c| c.owner != entity);
            self.gyrocopter
                .shard_rocket_skips
                .retain(|&(o, t)| o != entity && t != entity);
            self.razor.rings.retain(|r| r.owner != entity);
            self.razor.delayed_rings.retain(|r| r.owner != entity);
            self.razor.storm_surge_cds.retain(|c| c.owner != entity);
            self.riki.smoke_clouds.retain(|c| c.owner != entity);
            self.sniper.shrapnel_zones.retain(|z| z.owner != entity);
            self.sniper.shrapnel_charges.retain(|c| c.owner != entity);
            self.sniper
                .assassinate_pending
                .retain(|&(t, s)| t != entity && s != entity);
            self.item_wave_c
                .echo_cooldowns
                .retain(|&(e, _)| e != entity);
            self.item_wave_c
                .spell_proc_cooldowns
                .retain(|&(e, _, _)| e != entity);
            self.item_wave_c.dust_zones.retain(|z| z.source != entity);
            self.item_wave_c
                .smoke_spreads
                .retain(|s| s.source != entity);
            self.item_wave_d
                .ground_distillers
                .retain(|d| d.owner != entity);
            self.item_wave_d.bloodslingers.retain(|b| b.owner != entity);
            self.item_wave_e
                .pending_meteors
                .retain(|m| m.caster != entity);
            self.item_wave_e
                .manta_illusions
                .retain(|m| m.owner != entity && m.illusion != entity);
            if let Some(s) = slot {
                self.item_wave_e.aeon_procs.retain(|p| p.slot != s);
            }
            self.ground_zones.0.retain(|z| z.owner != entity);
            self.linear_waves.0.retain(|w| w.owner != entity);
            self.wave5a.clear_for(entity);
            if reset {
                let owned_illusions: Vec<Entity> = self
                    .entities
                    .iter()
                    .filter(|&e| {
                        e != entity
                            && self.illusion.get(e).is_some_and(|i| i.owner() == entity)
                            && !self.enchantress.enchanted.iter().any(|c| c.creep == e)
                    })
                    .collect();
                for ill in owned_illusions {
                    self.despawn(ill);
                }
            }
            if !self.timed_summons.is_empty() {
                let mut removed_summons = Vec::new();
                self.timed_summons.0.retain(|s| {
                    let drop = (reset && s.owner == entity) || s.entity == entity;
                    if drop {
                        removed_summons.push(*s);
                    }
                    !drop
                });
                for s in removed_summons {
                    if s.entity != entity && self.entities.contains(s.entity) {
                        self.despawn(s.entity);
                    }
                }
            }
            if reset {
                let chains: Vec<Entity> = self
                    .entities
                    .iter()
                    .filter(|&e| self.chain.get(e).is_some_and(|c| c.source == entity))
                    .collect();
                for m in chains {
                    self.chain.remove(m);
                    self.despawn(m);
                }
                let tracked: Vec<(Entity, crate::game::TrackingProjectile)> = self
                    .entities
                    .iter()
                    .filter_map(|e| {
                        let p = *self.tracking.get(e)?;
                        (p.owner == entity || p.target == entity).then_some((e, p))
                    })
                    .collect();
                for (m, p) in tracked {
                    if matches!(p.payload, crate::game::TrackingPayload::Assassinate { .. }) {
                        self.clear_assassinate_mark(p.owner, p.target);
                    }
                    self.tracking.remove(m);
                    self.despawn(m);
                }
            }
        }
    }
}

impl World {
    /// Single unified teardown for any body leaving the map (death, Hero Demo reset, seat
    /// removal, or despawn): cancels active actions/auras/swallow/warp, releases catching hooks
    /// and owned marks, and clears every body-ephemeral table declared in `world_tables!`.
    pub(crate) fn detach_body(&mut self, unit: Entity) {
        self.eject_allies_of(unit);
        self.release_stormbolt_of(unit);
        self.viper.clear_unit(unit);
        self.cancel_action(unit);
        self.break_meteor(unit);
        self.rot_goes_out(unit);
        self.carry_fights_on(unit);
        if let Some(warp) = self.warp.remove(unit) {
            self.light_gates(warp.gate);
        }
        self.clear_body_tables(unit);
        let hooks: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&entity| {
                self.hook
                    .get(entity)
                    .is_some_and(|hook| hook.caught == Some(unit))
            })
            .collect();
        for hook in hooks {
            self.let_go(hook);
        }
        let marks: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&entity| self.mark.get(entity).is_some_and(|mark| mark.owner == unit))
            .collect();
        for mark in marks {
            self.take_mark(mark);
        }
    }

    /// Takes an entity out of the world, with its row of sight and its applied
    /// stat changes. False when the handle named nobody live. Its other
    /// components stay in their tables under the old generation.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        let mut changes = super::systems::restoration::Changes::of(self.modifiers.get(entity));
        if let Some(on_it) = self.modifiers.get(entity) {
            for held in on_it.active() {
                changes.note(held.kind);
            }
        }
        // A freed source must no longer satisfy a live receiver's active-state predicate.
        if changes.source {
            self.modifiers.remove(entity);
        }
        self.visibility.remove(entity);
        self.applied.remove(entity);
        self.prd.remove(entity);
        if self.entities.contains(entity) {
            self.teardown_unit_combat_state(entity, TeardownReason::Despawn);
        } else {
            self.clear_neutral_items_rt_for(entity, None, false);
        }
        let hooks: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&h| {
                self.hook
                    .get(h)
                    .is_some_and(|hook| hook.caught == Some(entity))
            })
            .collect();
        for hook in hooks {
            self.let_go(hook);
        }
        let freed = self.entities.free(entity);
        self.refresh_restoration(entity, changes);
        freed
    }

    /// A world with a map's buildings standing and their pools full.
    pub fn on_map(map: &'static bota_core::MapDef) -> World {
        World::on_terrain(map, crate::game::terrain_of(map))
    }

    /// [`World::on_map`] with a forest and a ground of its own.
    pub fn on_terrain(
        map: &'static bota_core::MapDef,
        terrain: &'static crate::game::MapTerrain,
    ) -> World {
        let mut world = World::new();
        world.map = map;
        world.glyphs = [Glyph::fresh(map.schedule()); 2];
        world.terrain = terrain;
        world.clearance = crate::game::Clearance::of_map(map);
        world.tree_clearance = world.clearance.terrain_only();
        world.ground = crate::game::Ground::of(terrain);
        world.trees = Forest::of(map, terrain);
        world.lay_sight_block();
        for (index, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            world.spawn_building(
                &bota_core::FOUNTAIN,
                team,
                map.fountains[index],
                Place::Fountain,
            );
            if let Some(at) = map.ancients[index] {
                world.spawn_building(bota_core::ancient_of(team), team, at, Place::Ancient);
            }
            let towers = if index == 0 {
                map.radiant_towers
            } else {
                map.dire_towers
            };
            for (lane, tier, pos) in towers {
                world.spawn_building(
                    bota_core::tower_def(*tier),
                    team,
                    *pos,
                    Place::Tower {
                        lane: *lane,
                        tier: *tier,
                    },
                );
            }
            for (lane, ranged, pos) in map.barracks[index] {
                let def = if *ranged {
                    &bota_core::BARRACKS_RANGED
                } else {
                    &bota_core::BARRACKS_MELEE
                };
                world.spawn_building(
                    def,
                    team,
                    *pos,
                    Place::Barracks {
                        lane: *lane,
                        ranged: *ranged,
                    },
                );
            }
            for pos in map.fillers[index] {
                world.spawn_building(&bota_core::FILLER, team, *pos, Place::Filler);
            }
        }
        world.settle();
        world.lay_passability();
        world
    }

    /// Whether heroes walk onto and through a unit, its kind's
    /// [`walkable`](bota_core::KindDef::walkable): neither an obstacle laid on
    /// the ground nor a body.
    pub(crate) fn walked_through(&self, entity: Entity) -> bool {
        self.kind
            .get(entity)
            .is_some_and(|kind| bota_core::kind_def(*kind).walkable)
    }

    /// Lays what stands on the ground afresh: every standing structure but
    /// what is walked through ([`World::walked_through`]) and every tree, at
    /// its collision size.
    pub fn lay_passability(&mut self) {
        let mut circles = Vec::new();
        for entity in self.entities.iter() {
            let Some(kind) = self.kind.get(entity).copied() else {
                continue;
            };
            if !bota_core::kind_def(kind).structure
                || !self.alive(entity)
                || self.walked_through(entity)
            {
                continue;
            }
            let (Some(at), Some(hull)) = (self.transform.get(entity), self.hull.get(entity)) else {
                continue;
            };
            circles.push((at.pos, hull.collision));
        }
        self.tree_clearance.set_circles(circles.clone());
        let tree_radius = bota_core::rules::units(bota_core::rules::TREE_RADIUS);
        circles.extend(self.standing_trees().map(|at| (at, tree_radius)));
        self.clearance.set_circles(circles);
        self.lane_routes = None;
        let walkers = self.take_entity_snapshot();
        for entity in walkers.iter().copied() {
            self.forget_walk(entity);
        }
        self.recycle_entity_snapshot(walkers);
    }

    /// The walked route of every lane on the ground as it now stands, by
    /// team then lane: laid the first time it is asked for since the ground
    /// changed.
    pub fn walked_lanes(&mut self) -> &[[Vec<bota_proto::Vec2>; 3]; 2] {
        if self.lane_routes.is_none() {
            self.lay_lane_routes();
        }
        self.lane_routes.as_ref().expect("laid above")
    }

    /// Lays the lane routes on the ground as it stands, and puts every
    /// marcher at the waypoint of its new route nearest to where it is.
    fn lay_lane_routes(&mut self) {
        // A live obstruction can close a lane. Keep its walked prefix until
        // the ground changes again.
        let routes = crate::game::lane_routes_on(self.map, &self.clearance, &mut self.planner)
            .map(|side| side.map(|route| route.unwrap_or_else(|blocked| blocked.prefix)));
        for entity in self.entities.iter() {
            let (Some(at), Some(team), Some(lane)) = (
                self.transform.get(entity).map(|t| t.pos),
                self.team.get(entity).copied(),
                self.lane.get(entity).copied(),
            ) else {
                continue;
            };
            let Some(march) = self.march.get_mut(entity) else {
                continue;
            };
            let route = &routes[bota_core::team_index(team)][usize::from(lane.0)];
            let nearest = route
                .iter()
                .enumerate()
                .min_by_key(|(_, spot)| at.distance_squared(**spot))
                .map_or(0, |(step, _)| step);
            march.next = nearest as u16;
        }
        self.lane_routes = Some(routes);
    }

    /// Lays out afresh which cells stop a sight line, from the forest as it
    /// now stands.
    pub fn lay_sight_block(&mut self) {
        self.sight_block = bota_core::SightBlock::lay(
            &|at| self.ground.tier(at),
            &crate::game::build_fow_walls(self.terrain),
            self.rooted_trees(),
            self.trees.planted().iter().map(|tree| tree.at),
        );
    }

    /// Every standing tree: the map's own, then the planted ones.
    fn standing_trees(&self) -> impl Iterator<Item = bota_proto::Vec2> + '_ {
        self.rooted_trees()
            .chain(self.trees.planted().iter().map(|tree| tree.at))
    }

    /// Every one of the map's own trees still standing, in
    /// [`tree_positions`] order.
    ///
    /// [`tree_positions`]: crate::game::tree_positions
    fn rooted_trees(&self) -> impl Iterator<Item = bota_proto::Vec2> + '_ {
        self.trees
            .spots()
            .iter()
            .enumerate()
            .filter(|(index, _)| self.trees.rooted_stands(*index))
            .map(|(_, at)| *at)
    }

    /// Brings stats, pools and who sees what into line with what stands.
    /// Called for a world just built and after anything is put into one.
    /// Pools follow their maxima as [`derive_stats`] moves them.
    pub fn settle(&mut self) {
        let _profile = self.scope(Phase::Settle);
        self.refresh_stats();
        self.refresh_sight();
        self.note_what_is_shown();
    }

    /// One tick, or no change after Map2 completes. The phases run in the
    /// order written, and applied stat changes run down last.
    pub fn step(&mut self) -> Vec<crate::game::Event> {
        if self.map2_finished() {
            return Vec::new();
        }
        self.tick_world()
    }

    /// The tick itself, whether or not the match is decided.
    pub(crate) fn tick_world(&mut self) -> Vec<crate::game::Event> {
        let mut events = Vec::new();
        self.tick += 1;
        self.take_up_queues(&mut events);
        // Who acts first within a tick wins every race decided in it: a
        // blow, a step into a gap, a target taken. Slots go to the side
        // spawned first, and in Dota neither side wins by standing, so each
        // tick takes them up or down the slots by a coin.
        self.backwards = self.rng.global(Purpose::TickOrder).below(2) == 1;
        let _profile = self.scope(Phase::Tick);
        self.timed(Phase::Upkeep, |world| world.step_upkeep(&mut events));
        self.timed(Phase::Effects, World::step_effects);
        self.timed(Phase::Stats, World::refresh_stats);
        self.timed(Phase::Targeting, World::tick_targeting);
        self.timed(Phase::Movement, World::step_movement);
        self.tick_rune_disguise();
        self.tick_smoke_disguise();
        self.timed(Phase::Visibility, World::refresh_sight);
        self.timed(Phase::Actions, |world| world.step_actions(&mut events));
        self.timed(Phase::Damage, |world| world.step_damage(&mut events));
        self.note_what_is_shown();
        self.note_rune_spawns(&mut events);
        self.scan_facts(&mut events);
        self.neutral_crafting_facts(&mut events);
        self.tick_applied();
        events
    }

    /// Runs one region of the tick, timed as `phase` for the phase profile.
    fn timed(&mut self, phase: Phase, run: impl FnOnce(&mut World)) {
        let _profile = self.scope(phase);
        run(self);
    }

    /// Waves, camps, the Shrines, cooldowns, item builds, gold, shop stock,
    /// respawns, couriers, item errands, sales and what runs out.
    fn step_upkeep(&mut self, events: &mut Vec<crate::game::Event>) {
        self.spawn_waves();
        self.fill_camps();
        self.tick_lairs();
        self.tick_tormentor();
        self.tick_runes();
        self.tick_shrines();
        self.tick_pools();
        self.tick_silencer();
        self.tick_gear();
        self.tick_bottles();
        self.assemble_bags();
        self.passive_gold();
        self.passive_experience(events);
        self.restock_shops();
        self.tick_respawns();
        self.tick_couriers();
        self.tick_handling();
        self.settle_sales();
        self.tick_expiries();
        self.ensure_neutral_offers();
    }

    /// Modifiers, hooks, requiem lines, grenades, the forest, backdoor
    /// protection, auras and Scan.
    fn step_effects(&mut self) {
        self.tick_item_wave_c();
        self.update_time_dilation();
        self.tick_modifiers();
        self.tick_axe();
        self.tick_earthshaker();
        self.tick_witch_doctor();
        self.tick_item_wave_d();
        self.tick_item_wave_e();
        self.tick_necrophos();
        self.tick_sniper();
        self.tick_tidehunter();
        self.tick_viper();
        self.tick_death_prophet();
        self.tick_riki();
        self.tick_slark();
        self.tick_gyrocopter();
        self.tick_razor();
        self.tick_crystal_maiden();
        self.tick_luna();
        self.tick_wraith_king();
        self.tick_juggernaut();
        self.tick_data_ability_charges();
        self.tick_phantom_assassin();
        self.tick_shadow_shaman();
        self.tick_mars();
        self.tick_legion_commander();
        self.tick_ursa();
        self.tick_spirit_breaker();
        self.tick_dazzle();
        self.tick_undying();
        self.tick_night_stalker();
        self.tick_warlock();
        self.tick_earth_spirit();
        self.tick_visage();
        self.tick_chaos_knight();
        self.tick_ogre_magi();
        self.tick_venomancer();
        self.tick_bounty_hunter();
        self.tick_abaddon();
        self.tick_drow_ranger();
        self.tick_lina();
        self.tick_omniknight();
        self.tick_vengefulspirit();
        self.tick_jakiro();
        self.tick_tusk();
        self.tick_snapfire();
        self.tick_dawnbreaker();
        self.tick_primal_beast();
        self.tick_dark_seer();
        self.tick_huskar();
        self.tick_medusa();
        self.tick_centaur();
        self.tick_bloodseeker();
        self.tick_slardar();
        self.tick_leshrac();
        self.tick_bristleback();
        self.tick_muerta();
        self.tick_alchemist();
        self.tick_windrunner();
        self.tick_life_stealer();
        self.tick_magnataur();
        self.tick_nyx_assassin();
        self.tick_ancient_apparition();
        self.tick_disruptor();
        self.tick_tiny();
        self.tick_hoodwink();
        self.tick_kunkka();
        self.tick_sand_king();
        self.tick_pugna();
        self.tick_dark_willow();
        self.tick_storm_spirit();
        self.tick_doom_bringer();
        self.tick_mirana();
        self.tick_enigma();
        self.tick_shredder();
        self.tick_obsidian_destroyer();
        self.tick_winter_wyvern();
        self.tick_weaver();
        self.tick_shadow_demon();
        self.tick_faceless_void();
        self.tick_furion();
        self.tick_clinkz();
        self.tick_rattletrap();
        self.tick_bane();
        self.tick_templar_assassin();
        self.tick_puck();
        self.tick_batrider();
        self.tick_treant();
        self.tick_enchantress();
        self.tick_underlord();
        self.tick_ability_charges();
        self.tick_ember_spirit();
        self.tick_void_spirit();
        self.tick_phoenix();
        self.tick_pangolier();
        self.tick_marci();
        self.tick_grimstroke();
        self.tick_monkey_king();
        self.tick_troll_warlord();
        self.tick_phantom_lancer();
        self.tick_terrorblade();
        self.tick_naga_siren();
        self.tick_lycan();
        self.tick_beastmaster();
        self.tick_broodmother();
        self.tick_techies();
        self.tick_tinker();
        self.tick_kotl();
        self.tick_elder_titan();
        self.tick_ringmaster();
        self.tick_largo();
        self.tick_oracle();
        self.tick_wisp();
        self.tick_neutral_items_rt();
        self.tick_rune_regeneration();
        self.tick_hooks();
        self.tick_requiem_lines();
        self.tick_shockwaves();
        self.tick_grenades();
        self.tick_tracking_projectiles();
        self.tick_ground_waves();
        self.tick_boulders();
        self.tick_area_waves();
        self.tick_ground_zones();
        self.tick_linear_waves();
        self.tick_feasts();
        self.tick_forest();
        self.tick_backdoor();
        self.tick_auras();
        self.lift_fountain_invulnerability();
        self.tick_scans();
    }

    /// Stats worked out afresh, pools following their maxima, and the
    /// structures guarded.
    pub(crate) fn refresh_stats(&mut self) {
        self.sync_shard_abilities();
        for seat in 0..self.seats.len() {
            if let Some(hero) = self.seats[seat].unit {
                self.track_backpack(hero);
            }
        }
        self.derive_stats_of(None);
        self.guard_structures();
        self.guard_cheated_heroes();
        self.wear_backdoor();
        self.wear_capture_guards();
    }

    /// One entity's stats worked out afresh within a tick, for what changes them before the
    /// tick's blows are felt (Ghost Form put on by an item's use).
    pub(crate) fn refresh_stats_of(&mut self, entity: Entity) {
        let was_immune = self
            .stats
            .get(entity)
            .is_some_and(|stats| stats.spell_immune);
        self.derive_stats_of(Some(entity));
        if was_immune
            != self
                .stats
                .get(entity)
                .is_some_and(|stats| stats.spell_immune)
        {
            let mut partners: Vec<_> = self
                .modifiers
                .get(entity)
                .into_iter()
                .flat_map(|mods| mods.active())
                .filter_map(|held| match held.kind {
                    bota_core::ModifierKind::GlaivesTransfer {
                        partner, amount, ..
                    } if amount < 0 => self.of_wire(partner),
                    _ => None,
                })
                .collect();
            partners.sort_unstable();
            partners.dedup();
            for partner in partners {
                self.derive_stats_of(Some(partner));
            }
        }
    }

    /// Every entity's stats, or `only` one's, worked out afresh.
    fn derive_stats_of(&mut self, only: Option<Entity>) {
        let night = self.time_of_day().night;
        let out_of_lane_creeps: Vec<Entity> = match only {
            Some(entity) => {
                if self.is_lane_creep_out_of_lane(entity) {
                    vec![entity]
                } else {
                    Vec::new()
                }
            }
            None => self
                .entities
                .iter()
                .filter(|&entity| self.is_lane_creep_out_of_lane(entity))
                .collect(),
        };
        derive_stats(StatsCx {
            lairs: &self.lairs,
            seats: &self.seats,
            entities: &self.entities,
            def: &self.def,
            level: &self.level,
            upgrades: &self.upgrades,
            bonus: &self.stat_bonus,
            inventory: &self.inventory,
            owner: &self.owner,
            team: &self.team,
            modifiers: &self.modifiers,
            applied: &self.applied,
            abilities: &self.abilities,
            illusion: &self.illusion,
            viper: &self.viper,
            ability_charges: &self.death_prophet.charges,
            timed_summons: &self.timed_summons,
            od_mana_steals: &self.obsidian_destroyer.mana_steals,
            weaver: &self.weaver,
            clinkz: &self.clinkz,
            rattletrap: &self.rattletrap,
            transform: &self.transform,
            stats: &mut self.stats,
            health: &mut self.health,
            mana: &mut self.mana,
            night,
            broken_regalia: &self.neutral_items_rt.broken_regalia,
            out_of_lane_creeps: &out_of_lane_creeps,
            destroyed_towers: self.pugna.destroyed_towers,
            only,
            wtf: self.wtf,
        });
        for s in &self.timed_summons.0 {
            let archer_range = (s.ability == bota_proto::AbilityId::SKELETON_WALK)
                .then(|| self.stats.get(s.owner).map(|stats| stats.attack_range))
                .flatten();
            if s.fixed_hits.is_some_and(|h| h > 0)
                && only.is_none_or(|one| one == s.entity)
                && let Some(st) = self.stats.get_mut(s.entity)
            {
                if st.hit_count.is_none() {
                    st.hit_count = Some(bota_core::HitCount::pips(false));
                }
                st.hp_regen = bota_proto::Fixed::ZERO;
                if let Some(range) = archer_range {
                    st.attack_range = range;
                    st.acquisition = range;
                }
            }
        }
        if !self.wisp.tethers.is_empty() {
            self.apply_wisp_tether_speed_match();
        }
    }

    /// The tick of the game clock: the tick, moved on by `-startgame`. Every
    /// schedule of the match (waves, camps, the passive gold, the day) runs
    /// on it.
    pub fn clock(&self) -> u32 {
        self.tick.saturating_add(self.clock_shift.game)
    }

    /// The match's clock: the horn after its map's pregame, and what is timed
    /// from it.
    pub fn schedule(&self) -> bota_core::rules::Schedule {
        self.map.schedule()
    }

    /// The time of day now, moved on by the night toggle or active Eclipse temporary night.
    pub fn time_of_day(&self) -> bota_core::TimeOfDay {
        let mut tod = bota_core::time_of_day(
            self.clock().saturating_add(self.clock_shift.day),
            self.schedule(),
        );
        if self
            .ground_zones
            .0
            .iter()
            .any(|z| z.ability == bota_proto::AbilityId::ECLIPSE && z.remaining_ticks > 0)
            || self
                .entities
                .iter()
                .any(|e| self.alive(e) && self.has_effect(e, bota_proto::EffectId::DARK_ASCENSION))
        {
            tod.night = true;
        }
        if self.dawnbreaker.solar_day_until > self.tick {
            tod.night = false;
        }
        tod
    }

    /// Who sees what, from where everything stands.
    pub(super) fn refresh_sight(&mut self) {
        self.expire_fow_viewers();
        let mut scroll_sights: Vec<(Team, Vec2, i32, bool)> = self.temporary_sights().collect();
        for entity in self.entities.iter() {
            if let Some(proj) = self.tracking.get(entity)
                && let (Some(side), Some(at)) = (self.team.get(entity).copied(), self.pos(entity))
            {
                if matches!(proj.payload, crate::game::TrackingPayload::StormBolt { .. }) {
                    let radius = bota_core::widened(
                        bota_core::rules::STORM_BOLT_VISION_RADIUS,
                        self.aoe_bonus_of(proj.owner),
                    );
                    scroll_sights.push((side, at, radius, true));
                } else if let crate::game::TrackingPayload::SpellHit { ability, .. } = proj.payload
                {
                    let r = match ability {
                        bota_proto::AbilityId::ARCANE_BOLT => self.ab_int(
                            proj.owner,
                            &bota_core::heroes::skywrath_mage::data::SKYWRATH_MAGE_ARCANE_BOLT,
                            "bolt_vision",
                            0,
                        ),
                        bota_proto::AbilityId::CONCUSSIVE_SHOT => self.ab_aoe(
                            proj.owner,
                            &bota_core::heroes::skywrath_mage::data::SKYWRATH_MAGE_CONCUSSIVE_SHOT,
                            "shot_vision",
                            0,
                        ),
                        _ => 0,
                    };
                    if r > 0 {
                        scroll_sights.push((side, at, r, true));
                    }
                }
            }
            if let Some(wave) = self.ground_wave.get(entity)
                && let crate::game::WavePayload::GushWave { vision_radius, .. } = wave.payload
                && let (Some(side), Some(at)) = (self.team.get(entity).copied(), self.pos(entity))
            {
                scroll_sights.push((side, at, vision_radius, true));
            }
        }
        scroll_sights.extend(self.item_wave_d_sights());
        scroll_sights.extend(self.hoodwink_sights());
        for link in &self.pugna.drains {
            if !link.ally
                && self.alive(link.caster)
                && let (Some(&side), Some(at)) = (self.team.get(link.caster), self.pos(link.target))
            {
                scroll_sights.push((side, at, 1, true));
            }
        }
        for entity in self.entities.iter() {
            if let Some(wave) = self.ground_wave.get(entity)
                && let crate::game::WavePayload::SluggerBody { vision, .. } = wave.payload
                && vision > 0
                && let (Some(at), Some(&side)) = (self.pos(entity), self.team.get(entity))
            {
                scroll_sights.push((side, at, vision, true));
            }
        }
        for zone in &self.sniper.shrapnel_zones {
            if self.tick >= zone.active_at && self.tick <= zone.expires_at {
                scroll_sights.push((zone.team, zone.center, zone.radius, true));
            }
        }
        scroll_sights.extend(self.linear_wave_sights());
        for zone in &self.ground_zones.0 {
            if zone.vision_radius > 0 && zone.remaining_ticks > 0 {
                scroll_sights.push((zone.team, zone.center, zone.vision_radius, false));
            }
        }
        scroll_sights.extend(self.vine_sights());
        for eye in &self.treant.eyes {
            if self.alive(eye.unit) && self.trees.spot(eye.tree).is_some() {
                scroll_sights.push((eye.team, eye.at, eye.vision_radius, true));
            }
        }
        for entity in self.entities.iter() {
            if self.alive(entity)
                && let Some(at) = self.pos(entity)
                && let Some(mods) = self.modifiers.get(entity)
            {
                for held in mods.active() {
                    if held.kind.effect_id() == bota_proto::EffectId::ASSASSINATE_TARGET
                        && let Some(src) = held.source
                        && let Some(side) = self.team.get(src).copied()
                    {
                        scroll_sights.push((
                            side,
                            at,
                            bota_core::rules::ASSASSINATE_VISION_RADIUS,
                            true,
                        ));
                    } else if held.kind.effect_id() == bota_proto::EffectId::BOUNTY_HUNTER_TRACK
                        && let Some(src) = held.source
                        && let Some(side) = self.team.get(src).copied()
                    {
                        let radius =
                            if self.has_bonus_key(src, "special_bonus_unique_bounty_hunter_8") {
                                self.stats
                                    .get(entity)
                                    .map_or(400, |s| s.vision.to_int().max(400))
                            } else {
                                400
                            };
                        scroll_sights.push((side, at, radius, true));
                    }
                }
            }
        }
        scroll_sights.extend(self.map.base_blockers.iter().map(|blocker| {
            (
                blocker.team,
                blocker.at,
                bota_core::BASE_BLOCKER_VISION,
                false,
            )
        }));
        let mut extra_true_sights = self.item_wave_c_sights();
        extra_true_sights.extend(self.item_wave_d_true_sights());
        extra_true_sights.extend(self.bloodseeker_true_sights());
        extra_true_sights.extend(self.slardar_true_sights());
        extra_true_sights.extend(self.chronosphere_sights());
        extra_true_sights.extend(self.sticky_snare_sights());
        visibility_system(SightCx {
            pits: self.map.boss_zones,
            entities: &self.entities,
            transform: &self.transform,
            team: &self.team,
            kind: &self.kind,
            stats: &self.stats,
            hull: &self.hull,
            ground: &self.ground,
            sight_block: &self.sight_block,
            exposure: &self.exposure,
            scroll_sights: &scroll_sights,
            fow_viewers: &self.fow_viewers,
            extra_true_sights: &extra_true_sights,
            remnant_sights: &self.aether_remnant_sights(),
            tick: self.tick,
            visibility: &mut self.visibility,
            sight: &mut self.sight_scratch,
        });
        if self.all_vision {
            self.share_vision();
        }
    }

    /// Notes what each side's views show as the tick ended: the forest
    /// where its eyes reach, and the level of every hero they show, for its
    /// scoreboard. Read only by the views.
    fn note_what_is_shown(&mut self) {
        self.judge_what_moved();
        let sight = &self.sight_scratch;
        let (ground, sight_block) = (&self.ground, &self.sight_block);
        let lifted = self.fog_lifted();
        for team in [Team::Radiant, Team::Dire] {
            let sees = |cell| lifted || sight.sees_cell(team, cell, ground, sight_block);
            self.trees.learn(
                team,
                |at| bota_core::tree_cells(at).any(sees),
                |at| bota_core::CellGrid::cell_of(at).is_some_and(sees),
            );
        }
        self.note_sightings();
        self.note_lair_sightings();
        self.note_pool_sightings();
    }

    /// Whether `team` sees `hero` or any same-team standing illusion of `hero`.
    pub(crate) fn shows_hero_or_illusion(&self, team: Team, hero: Entity) -> bool {
        self.shows(team, hero)
            || self.entities.iter().any(|entity| {
                self.shows_as(entity) == hero
                    && self.team.get(entity) == self.team.get(hero)
                    && self.shows(team, entity)
            })
    }

    /// Notes on each seat what every side shown its hero (or an illusion of it)
    /// now saw of it, for that side's scoreboard.
    fn note_sightings(&mut self) {
        for index in 0..self.seats.len() {
            let Some(unit) = self.seats[index].unit else {
                continue;
            };
            for team in [Team::Radiant, Team::Dire] {
                let shown = self.shows_hero_or_illusion(team, unit);
                let seat = &mut self.seats[index];
                if let (true, Some(side)) = (shown, bota_core::side_index(team)) {
                    seat.sighted[side] = crate::game::Sighting {
                        level: seat.level,
                        xp: seat.xp,
                        at: Some(self.tick),
                    };
                }
            }
        }
    }

    /// Where everything means to go, the steps taken there, and bodies
    /// eased apart.
    fn step_movement(&mut self) {
        self.landing_hold.clear();
        let barrier_starts = self.disruptor_barrier_starts();
        let intent = self.scope(Phase::MovementIntent);
        self.tick_jungle();
        self.tick_neutral_spells();
        self.march_lanes();
        drop(intent);
        self.walk_bodies();
        self.push_apart();
        self.enforce_pounce_leashes();
        self.enforce_arena_of_blood();
        self.enforce_drow_glaciers();
        self.enforce_disruptor_barriers(&barrier_starts);
        self.tick_spectre();
        self.anchor_supernova_passengers();
    }

    /// Attack orders tended, pools regenerated, actions run, missiles flown; what they told of goes into the tick's events.
    fn step_actions(&mut self, events: &mut Vec<crate::game::Event>) {
        self.tick_rush_trackers(true);
        self.tend_attack_orders();
        self.tend_spectre_illusions();
        regenerate(
            &self.entities,
            &self.stats,
            &mut self.health,
            &mut self.mana,
            &mut self.modifiers,
        );
        self.run_actions();
        self.block_arena_projectiles();
        let distortion_fields = self.active_distortion_fields();
        let mut orphans = Vec::new();
        missile_system(MissileCx {
            entities: &mut self.entities,
            projectile: &mut self.projectile,
            transform: &mut self.transform,
            team: &mut self.team,
            visibility: &mut self.visibility,
            health: &self.health,
            stats: &self.stats,
            kind: &self.kind,
            ground: &self.ground,
            hits: &mut self.hits,
            orphans: &mut orphans,
            distortion_fields: &distortion_fields,
        });
        self.let_loose_orphans(orphans);
        events.append(&mut self.events);
    }

    /// Puts the blows landing this tick in an order drawn afresh.
    ///
    /// They were queued in the order their dealers act, which is slot order,
    /// the side spawned first ahead: whichever blow is felt first takes a
    /// last hit both sides land in the same tick, and in Dota neither side
    /// wins such a race by standing.
    fn shuffle_hits(&mut self) {
        let hits = self.hits.make_contiguous();
        let order = self.rng.global(Purpose::HitOrder);
        for last in (1..hits.len()).rev() {
            let pick = order.below(u32::try_from(last + 1).unwrap_or(u32::MAX)) as usize;
            hits.swap(last, pick);
        }
    }

    /// Blows felt, then what answers to them: drinks and item cooldowns
    /// broken, camps roused, damage credited, events and misses told, the
    /// dead buried, and what their fall told of (a channel it broke off) put
    /// into the tick's events with the rest.
    fn step_damage(&mut self, events: &mut Vec<crate::game::Event>) {
        self.settle_false_promises();
        let mut felt = self.feel_hits();
        self.react_to_nightmare_hits(&felt);
        // What the blows that landed set off (a splash, a poison's first
        // beat) is felt in the same tick.
        self.record_lvl_pain_damage(&felt);
        self.land_strikes(&felt);
        self.finish_depleted_reactive_bombs();
        self.on_damage_batrider(&felt);
        self.on_damage_treant(&felt);
        self.return_active_damage(&felt);
        self.on_damage_tormentor(&felt);
        self.on_damage_item_wave_e(&felt);
        self.on_damage_kraken_shell(&felt);
        self.on_damage_bristleback(&felt);
        self.on_damage_landed_neutral(&felt);
        self.on_damage_warlock(&felt);
        for blow in &felt {
            if !blow.removal && !blow.reflected && blow.amount > 0 {
                self.on_damage_ringmaster(blow.target, blow.source, blow.amount);
            }
        }
        self.on_damage_monkey_king(&felt);
        if !self.hits.is_empty() {
            let followups = self.feel_hits();
            self.record_lvl_pain_damage(&followups);
            self.on_damage_batrider(&followups);
            self.on_damage_tormentor(&followups);
            felt.extend(followups);
        }
        self.on_damage_ancient_apparition(&felt);
        self.on_damage_disruptor(&felt);
        self.on_damage_spectre(&felt);
        if !self.hits.is_empty() {
            let next = self.feel_hits();
            self.react_to_nightmare_hits(&next);
            self.on_damage_spectre(&next);
            felt.extend(next);
            if !self.hits.is_empty() {
                let reflected = self.feel_hits();
                self.react_to_nightmare_hits(&reflected);
                felt.extend(reflected);
            }
        }
        self.finish_depleted_reactive_bombs();
        self.on_damage_shadow_demon(&felt);
        if !self.hits.is_empty() {
            let followup = self.feel_hits();
            self.on_damage_batrider(&followup);
            felt.extend(followup);
            if !self.hits.is_empty() {
                felt.extend(self.feel_hits());
            }
        }
        self.on_damage_weaver(&felt);
        self.remove_exhausted_living_armor();
        self.on_damage_pangolier(&felt);
        for blow in &felt {
            self.on_damage_grimstroke(blow);
        }
        self.on_damage_elder_titan(&felt);
        self.on_damage_largo(&felt);
        self.on_damage_oracle(&felt);
        self.on_damage_wisp(&felt);
        self.on_damage_visage(&felt);
        self.on_damage_corrosive_skin(&felt);
        self.steal_spell_life(&felt);
        self.burst_bubbles();
        self.break_on_blows(&felt);
        for blow in felt.iter().filter(|blow| blow.amount > 0 && !blow.removal) {
            self.reset_inner_peace(blow.target);
        }
        self.on_neutral_damage_slark(&felt);
        self.damp_rune_regeneration(&felt);
        self.rouse_camps(&felt);
        self.owe_backdoor(&felt);
        self.credit_damage(&felt);
        self.record_exorcism_damage(&felt);
        self.note_thunderhide_damage(&felt);
        self.on_damage_gyrocopter(&felt);
        self.on_damage_skywrath_mage(&felt);
        self.on_damage_wraith_king(&felt);
        self.on_damage_juggernaut(&felt);
        self.on_damage_shadow_shaman(&felt);
        self.on_damage_dazzle(&mut felt);
        self.on_damage_ogre_magi(&felt);
        self.on_damage_abaddon(&felt);
        self.on_damage_lina(&felt);
        self.on_damage_jakiro(&felt);
        self.on_damage_primal_beast(&felt);
        self.on_damage_nyx_assassin(&felt);
        self.on_damage_hoodwink(&felt);
        self.on_damage_kunkka(&felt);
        self.on_damage_pugna(&felt);
        self.on_damage_faceless_void(&felt);
        self.on_damage_bane(&felt);
        self.note_hurt(&felt);
        self.tell_of(&felt, events);
        let missed: Vec<Missed> = self.missed.drain(..).collect();
        self.on_attack_missed_ursa(&missed);
        for miss in &missed {
            if let Some(attacker) = miss.source {
                self.on_attack_resolved_shredder(attacker, miss.target);
            }
        }
        self.tell_of_misses(&missed, events);
        let fallen: Vec<(Entity, Option<Entity>)> = felt
            .iter()
            .filter(|blow| blow.fatal)
            .map(|blow| (blow.target, blow.source))
            .collect();
        self.avenge(&fallen);
        self.bury(fallen, events);
        self.landing_hold.clear();
        events.append(&mut self.events);
    }

    /// Puts the waiting blows in an order drawn afresh and takes them off
    /// the health they land on; answers the ones that were felt.
    fn feel_hits(&mut self) -> Vec<Landed> {
        self.filter_mistwoods_wayfarer_hits();
        // Silencer Brain Drain ("Suffer in Silence"): deal bonus damage to silenced targets
        // and take reduced damage from silenced attackers.
        for i in 0..self.hits.len() {
            let hit = self.hits[i];
            if hit.removal || hit.amount <= 0 {
                continue;
            }
            let mut amt = hit.amount;
            if let Some(src) = hit.source {
                let amp_bp = self.brain_drain_damage_bp(src);
                if amp_bp > 0 && self.foes(src, hit.target) && self.silenced(hit.target) {
                    amt = (i64::from(amt) * i64::from(bota_core::rules::NOMINAL_BP + amp_bp)
                        / i64::from(bota_core::rules::NOMINAL_BP))
                    .clamp(0, i64::from(i32::MAX)) as i32;
                }
                let red_bp = self.brain_drain_damage_bp(hit.target);
                if red_bp > 0 && self.foes(src, hit.target) && self.silenced(src) {
                    amt = (i64::from(amt)
                        * i64::from((bota_core::rules::NOMINAL_BP - red_bp).max(0))
                        / i64::from(bota_core::rules::NOMINAL_BP))
                    .clamp(0, i64::from(i32::MAX)) as i32;
                }
            }
            self.hits[i].amount = amt;
        }
        self.shuffle_hits();
        let rabblerousers = if self.hits.is_empty() {
            Vec::new()
        } else {
            self.rabblerousers()
        };
        let amplified = !rabblerousers.is_empty()
            || self.hits.iter().any(|hit| {
                hit.damage_amp_bp != bota_core::rules::NOMINAL_BP || hit.riders.amplified()
            });
        let mut blocks = Vec::new();
        let mut orphans = Vec::new();
        let mut aeon_triggers = Vec::new();
        let mut fowl_play_triggers = Vec::new();
        let mut borrowed_time_triggers = Vec::new();
        let mut borrowed_time_heals = Vec::new();
        let mut carapace_triggers = Vec::new();
        let mut objurgation_scepter_triggers = Vec::new();
        let cx = HitCx {
            timed_summons: &self.timed_summons,
            broodmother: &self.broodmother,
            abilities: &mut self.abilities,
            blocks: &mut blocks,
            aeon_triggers: &mut aeon_triggers,
            fowl_play_triggers: &mut fowl_play_triggers,
            borrowed_time_triggers: &mut borrowed_time_triggers,
            borrowed_time_heals: &mut borrowed_time_heals,
            carapace_triggers: &mut carapace_triggers,
            nyx: &mut self.nyx,
            objurgation_scepter_triggers: &mut objurgation_scepter_triggers,
            od_scepter_cds: &mut self.obsidian_destroyer.scepter_cd,
            seats: &self.seats,
            free_spells: self.wtf,
            hits: &mut self.hits,
            landed: &mut self.landed,
            transform: &self.transform,
            team: &self.team,
            owner: &self.owner,
            stats: &mut self.stats,
            health: &mut self.health,
            mana: &mut self.mana,
            level: &self.level,
            modifiers: &mut self.modifiers,
            kind: &self.kind,
            bodies: &self.bodies,
            rabblerousers: &rabblerousers,
            immortal_structures: self.immortal_structures,
            immortal_heroes: self.immortal_heroes,
            rng: &self.rng,
            prd: &mut self.prd,
            orphans: &mut orphans,
            missed: &mut self.missed,
            tick: self.tick,
            inventory: &mut self.inventory,
            illusion: &self.illusion,
            requiem_line: &mut self.requiem_line,
            neutral_items_rt: &mut self.neutral_items_rt,
            living_armor_blocks: &mut self.treant.living_armor_blocks,
            bodyguard_barriers: &mut self.marci.barriers,
            wtf: self.wtf,
        };
        if amplified {
            hitting_system::<true>(cx);
        } else {
            hitting_system::<false>(cx);
        }
        for activation in blocks {
            self.tell_ability_triggered(activation.unit, activation.ability);
        }
        for hero in aeon_triggers {
            self.trigger_aeon_disk(hero);
        }
        for hero in fowl_play_triggers {
            self.trigger_fowl_play(hero);
        }
        for hero in borrowed_time_triggers {
            self.trigger_borrowed_time_dispel(hero);
        }
        for (hero, amount) in borrowed_time_heals {
            self.apply_borrowed_time_heal(hero, amount);
        }
        self.sync_aphotic_shields_after_hits();
        for trig in carapace_triggers {
            self.trigger_spiked_carapace(trig);
        }
        if !objurgation_scepter_triggers.is_empty() {
            self.complete_objurgation_scepter_triggers(&objurgation_scepter_triggers);
        }
        self.let_loose_orphans(orphans);
        let felt: Vec<_> = self.landed.drain(..).collect();
        for blow in felt.iter().filter(|blow| blow.tidebringer) {
            self.on_attack_landed_kunkka(blow);
        }
        felt
    }
}

/// SplitMix64's finaliser: every bit of the input moves every bit of the
/// output. Integer only, the same on every platform.
fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}
