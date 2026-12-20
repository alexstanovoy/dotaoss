//! The world: one table per component, and the order a tick runs in.

pub use crate::engine::TeardownReason;
use crate::engine::{LazyBox, SparseTable, Specimen, StateHash, Table, impl_lazy_default};
use std::collections::VecDeque;

use dotaoss_proto::{CreepTier, Fixed, HeroId, Inflictor, SlotId, Team, UnitKind, Vec2};

use crate::engine::DeathAttribution;
use crate::game::world_tables::world_tables;
use crate::game::{
    AbilityBook, Action, AppliedModifiers, AuraScratch, Backdoor, Bounty, CampHome, Candidates,
    Def, Entity, EntityAllocator, Errand, Expiry, Exposure, Forest, Glyph, Handling, Health, Hit,
    HitTrigger, Hook, Hull, Inventory, Landed, Lane, LaneAi, Level, Loot, Mana, March, Mark,
    Missed, MissileCx, Modifier, Motion, NeutralAi, Orders, Place, Plan, Projectile, Purpose, Rax,
    RequiemLine, Route, Seat, SightCx, SightScratch, SpawnModifier, Spots, Stats, Target, Tier,
    Transform, UnitOrder, Upgrades, Visibility, missile_system, regenerate, visibility_system,
};
use crate::profile::{Phase, ScopeGuard};

const MAX_DAMAGE_WAVES: usize = 16;
/// How deep the blows a wave's blows set off at once land within the wave ([`World::feel_secondary_hits`]).
const MAX_SECONDARY_DEPTH: usize = 4;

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0xED)]
pub(super) struct AncientFall {
    pub(super) first: Option<(u32, Team)>,
}

/// Artificial night expiry tick for Night Stalker's Dark Ascension.
/// Emits zero bytes to [`StateHash`](crate::engine::StateHash) when `0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
pub struct DarkAscensionNight(pub u32);

impl crate::engine::StateHash for DarkAscensionNight {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        if self.0 != 0 {
            fnv.u8(0xD4);
            self.0.state_hash(fnv);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0xA2)]
pub(crate) struct DemoSettings {
    pub(crate) towers_disabled: bool,
}

/// Server-local startup option: when `true`, `Cheat::Teleport` strips lingering fountain aura.
/// Contributes zero bytes to [`StateHash`](crate::engine::StateHash) when `false`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
pub struct SkipFountainLinger(pub bool);

impl crate::engine::StateHash for SkipFountainLinger {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        if self.0 {
            fnv.u8(0xBC);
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
        pub specialist: LazyBox<crate::game::SpecialistState> = LazyBox::new();
        pub moon_glaives: LazyBox<crate::game::MoonGlaiveState> = LazyBox::new();
        /// Ticks since the match began.
        pub tick: u32 = 0;
        /// Active effect entities, contributing no bytes to the fingerprint when idle.
        pub owned_effects: LazyBox<crate::game::OwnedEffectRuntime> = LazyBox::new();
        /// A place per player.
        pub seats: Vec<Seat> = Vec::new();
        /// Next unnumbered player start to use on each side, in entity order.
        pub(super) next_hero_start: HeroStartCursor = HeroStartCursor::default();
        /// What each side's shop has left of every item sold from a limited
        /// stock, by side, then in catalog order.
        pub shop_stock: Vec<crate::game::ShopStock> = crate::game::fresh_stock(dotaoss_core::Catalogue::FULL);
        /// The items the match plays with: none past it is sold, given or held.
        pub catalogue: dotaoss_core::Catalogue = dotaoss_core::Catalogue::FULL;
        /// The completed result; `Team::Neutral` denotes a draw.
        pub winner: Option<Team> = None;
        /// The first Ancient destroyed on its tick, across separate damage batches.
        pub(super) ancient_fall: AncientFall = AncientFall::default();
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
        pub(crate) demo_settings: DemoSettings = DemoSettings::default();
        /// How far cheats moved the game clock and the time of day ahead of the
        /// tick (`-startgame`, the night toggle).
        pub clock_shift: dotaoss_proto::ClockShift = dotaoss_proto::ClockShift::default();
        /// Whether structures keep at least 1 hp and never fall.
        pub immortal_structures: bool = false;
        /// Whether heroes keep at least 1 hp and never die.
        pub immortal_heroes: bool = false;
        /// Server-local option: strips lingering fountain aura on `Cheat::Teleport`.
        /// Zero bytes in StateHash when `false`.
        pub skip_fountain_linger: SkipFountainLinger = SkipFountainLinger(false);
        /// Active Earthshaker Fissure walls blocking movement and pathing.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub fissures: crate::game::Fissures = crate::game::Fissures::default();
        /// The map it is played on.
        pub map: &'static dotaoss_core::MapDef = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        /// Authoritative match rules layered on top of the map geometry.
        pub rules: dotaoss_proto::MatchRules = dotaoss_core::default_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID));
        /// Where every roll of the dice comes from.
        pub rng: crate::game::MatchRng = crate::game::MatchRng::new(&[0; 32], 0);
        /// Which roster each camp put out last, so it never draws twice running.
        pub camp_last: Vec<u8> = Vec::new();
        /// Boss lifecycle state, indexed by the map's lair row.
        pub lairs: Vec<crate::game::Lair> = Vec::new();
        /// The forest as it stands: what is down, and what has been put up.
        pub trees: Box<Forest> = Box::new(Forest::default());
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
        pub glyphs: [Glyph; 2] = [Glyph::fresh(dotaoss_core::rules::Schedule::of(dotaoss_core::rules::DOTA_PREGAME_TICKS)); 2];
        /// Which of the map's objectives the match stands up.
        pub objectives: dotaoss_proto::ObjectiveSet = dotaoss_proto::ObjectiveSet::NONE;
        /// Trusted match setup's modifiers, put on each unit as it is stood up.
        pub spawn_modifiers: Vec<SpawnModifier> = Vec::new();
        /// The FOW viewers showing, at most [`MAX_FOW_VIEWERS`](crate::game::MAX_FOW_VIEWERS).
        pub fow_viewers: Vec<crate::game::FowViewer> = Vec::new();
        /// Trusted match setup's economic events still to come, in tick order.
        pub economy_events: crate::game::EconomySchedule = crate::game::EconomySchedule::default();
        /// Which kinds of rune the match spawns.
        pub runes: dotaoss_proto::RuneSet = dotaoss_proto::RuneSet::NONE;
        /// What the power runes have spawned in the cycle they are in.
        pub rune_cycle: dotaoss_core::PowerCycle = dotaoss_core::PowerCycle::default();
        /// How many river runes have been put out, which keys the draws of the
        /// next.
        pub rune_draws: u32 = 0;
        /// Both sides' Scan: charges and the scans that are looking. Absent for a side until it
        /// scans or a cheat touches its Scan, from when the clock alone tells the charges.
        pub scans: LazyBox<crate::game::ScanBook> = LazyBox::new();
        /// Neutral item crafting toggle and per-seat Madstone/offer state. Disabled by default,
        /// contributing zero bytes to the world fingerprint when off.
        pub neutral_crafting: LazyBox<crate::game::NeutralCraftingWorld> = LazyBox::new();
        /// Optional per-match rule overrides (death cap and fixed hero respawn duration).
        /// Absent by default, contributing zero bytes to the world fingerprint when unset.
        pub rule_overrides: RuleOverrides = RuleOverrides::default();
        /// Active Witch Doctor Death Wards and delayed Paralyzing Cask bounces.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub witch_doctor: LazyBox<crate::game::WitchDoctorState> = LazyBox::new();
        /// Item zones, scans, passive cooldowns, and reflection guard.
        /// Empty by default, contributing zero bytes to the world fingerprint when unused.
        pub item_wave_c: LazyBox<crate::game::ItemWaveCState> = LazyBox::new();
        /// Essence Distiller bottles and Bloodslinger shots.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub item_wave_d: LazyBox<crate::game::ItemWaveDState> = LazyBox::new();
        /// Manta splits, Meteor channels, Aeon procs, and Static Charge draws.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub item_wave_e: LazyBox<crate::game::ItemWaveEState> = LazyBox::new();
        /// Active Sniper Shrapnel zones, charges, and Assassinate kill tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub sniper: LazyBox<crate::game::SniperState> = LazyBox::new();
        /// Active Tidehunter Dead in the Water anchors, Leviathan's Catch fish, and level tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tidehunter: LazyBox<crate::game::TidehunterState> = LazyBox::new();
        /// Active Viper Nethertoxin projectiles/pools, Nose Dive flights, and Scepter ramp.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub viper: LazyBox<crate::game::ViperState> = LazyBox::new();
        /// Active Death Prophet effects and the shared ability charge slots.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub death_prophet: LazyBox<crate::game::DeathProphetState> = LazyBox::new();
        pub riki: LazyBox<crate::game::RikiState> = LazyBox::new();
        /// Active Slark Depth Shroud clouds, Barracuda timers, and Scepter Pounce charges.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub slark: LazyBox<crate::game::SlarkState> = LazyBox::new();
        /// Active Gyrocopter Homing Missiles, Call Down strikes, Afterburner stacks, and Side Gunner clocks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub gyrocopter: LazyBox<crate::game::GyrocopterState> = LazyBox::new();
        /// Active Razor Plasma Field rings, Static Links, and Storm Surge internal cooldowns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub razor: LazyBox<crate::game::RazorState> = LazyBox::new();
        pub crystal_maiden: LazyBox<crate::game::CrystalMaidenState> = LazyBox::new();
        /// Active neutral artifact runtime state (zones, barriers, procs, broken regalia).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub neutral_items_rt: LazyBox<crate::game::NeutralItemsState> = LazyBox::new();
        /// Recent non-fountain teleport starts for the 25s / 1100u multi-TP channel penalty.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub recent_teleports: crate::game::RecentTeleports = crate::game::RecentTeleports::default();
        /// Victims shared between the waves of one volley.
        pub(super) wave_hit_sets: crate::game::WaveHitSets = crate::game::WaveHitSets::default();
        /// Active tracked hero timed summons/wards (FIFO owner caps, hit-count health, ResetHero).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub timed_summons: crate::game::TimedSummons = crate::game::TimedSummons::default();
        /// Active Shadow Shaman Shackles channels and Urnaconda flights.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub shadow_shaman: LazyBox<crate::game::ShadowShamanState> = LazyBox::new();
        /// Active Mars Spear of Mars projectiles and Arena of Blood walls.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub mars: LazyBox<crate::game::MarsState> = LazyBox::new();
        /// Active Tusk Ice Shards flights, Snowballs, and Tag Team auras.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tusk: LazyBox<crate::game::TuskState> = LazyBox::new();
        /// Active Snapfire Firesnap Cookie hops, Lil' Shredder counters, Gobble Up bellies, and magma globs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub snapfire: LazyBox<crate::game::SnapfireState> = LazyBox::new();
        /// Active Dawnbreaker Starbreaker combos, Celestial Hammers, and Solar Guardian flights.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dawnbreaker: LazyBox<crate::game::DawnbreakerState> = LazyBox::new();
        /// Active Primal Beast Onslaughts, Tramples, Uproar waves, Rock Throws, and Pulverizes.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub primal_beast: LazyBox<crate::game::PrimalBeastState> = LazyBox::new();
        /// Active Dark Seer Vacuum pulls, Surge Shard trails, Normal Punch trackers, and Walls of Replica.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dark_seer: LazyBox<crate::game::DarkSeerState> = LazyBox::new();
        /// Active Huskar Burning Spear stacks, Shard cleanses, and Life Break leaps.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub huskar: LazyBox<crate::game::HuskarState> = LazyBox::new();
        /// Active Medusa Mystic Snakes, Gorgon's Grasp rings, and Stone Gaze trackers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub medusa: LazyBox<crate::game::MedusaState> = LazyBox::new();
        /// Active Centaur Warrunner Hoof Stomp wind-ups, Stampedes, and cart passengers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub centaur: LazyBox<crate::game::CentaurState> = LazyBox::new();
        /// Active Bloodseeker Blood Rites, Rupture trackers, and Thirst lingers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bloodseeker: LazyBox<crate::game::BloodseekerState> = LazyBox::new();
        /// Active Slardar Water Puddles, Corrosive Haze trails, and Guardian Sprint bursts.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub slardar: LazyBox<crate::game::SlardarState> = LazyBox::new();
        /// Active Leshrac Split Earth pulses, Diabolic Edict salvos, Lightning Storm chains, and Pulse Novas.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub leshrac: LazyBox<crate::game::LeshracState> = LazyBox::new();
        /// Active Bristleback rear-damage counters, Scepter Quill Spray barrages, and Shard Hairballs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bristleback: LazyBox<crate::game::BristlebackState> = LazyBox::new();
        /// Per-seat drafted ability kits for Ability Draft matches.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub drafted_kits: LazyBox<crate::game::DraftedKits> = LazyBox::new();
        /// Active Naga Siren splits, illusions, Rip Tide counters, Songs, and nets.
        /// Empty by default (zero bytes in StateHash).
        pub naga_siren: LazyBox<crate::game::NagaSirenState> = LazyBox::new();
        /// Active Dazzle Nothl Projection soul-to-body links and return trajectories.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dazzle: LazyBox<crate::game::DazzleState> = LazyBox::new();
        /// Active Earth Spirit Stone Remnants, kicks, rolls, pulls, and petrifications.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub earth_spirit: LazyBox<crate::game::EarthSpiritState> = LazyBox::new();
        /// Spirit Bear identities and bags, Entangle stacks and True Form runs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub lone_druid: LazyBox<crate::game::LoneDruidState> = LazyBox::new();
        /// Active Visage Soul Assumption charges, Cloak recoveries, and pending Stone Forms.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub visage: LazyBox<crate::game::VisageState> = LazyBox::new();
        /// Active Invoker orbs, delayed blasts, fronts, Ice Walls, landings and Cold Snaps.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub invoker: LazyBox<crate::game::InvokerState> = LazyBox::new();
        /// Active Kez Echo Slash echoes, Grappling Claw pulls, bleeds, Raptor Dances and veil marks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub kez: LazyBox<crate::game::KezState> = LazyBox::new();
        /// Hero-relative Bladeform clocks for Juggernaut.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub juggernaut: LazyBox<crate::game::JuggernautState> = LazyBox::new();
        /// Active Morphling Waveforms, Adaptive Strikes, shifted attributes and Morph forms.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub morphling: LazyBox<crate::game::MorphlingState> = LazyBox::new();
        /// Active Telekinesis lifts, Fade Bolts, Spell Steal flights, last stealable spells and
        /// Curiosity charges. Empty by default, contributing zero bytes to the world fingerprint.
        pub rubick: LazyBox<crate::game::RubickState> = LazyBox::new();
        /// Active Arc Warden Flux burns, Magnetic Fields, Spark Wraiths, Tempest Doubles and Runic
        /// Infusion stacks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub arc_warden: LazyBox<crate::game::ArcWardenState> = LazyBox::new();
        /// Chen's delayed recalls, Anointed Zealots, and Scepter Hand of God channels.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub chen: LazyBox<crate::game::ChenState> = LazyBox::new();
        /// Brewmaster's stances, Liquid Courage windows, barrels in flight, and pending splits.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub brewmaster: LazyBox<crate::game::BrewmasterState> = LazyBox::new();
        /// Meepo's Earthbind nets in flight.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub meepo: LazyBox<crate::game::MeepoState> = LazyBox::new();
        /// Active Beastmaster Wild Axes flights, Raptor clocks, and Thunderhide clocks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub beastmaster: LazyBox<crate::game::BeastmasterState> = LazyBox::new();
        /// Active Broodmother Spin Web zones, Spinner's Snare wires, and ability charges.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub broodmother: LazyBox<crate::game::BroodmotherState> = LazyBox::new();
        /// Active Techies bombs, mines, signs, M.A.D. barrels, and Reactive Tazer trackers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub techies: LazyBox<crate::game::TechiesState> = LazyBox::new();
        /// Active Tinker March zones/bots, Deploy Turrets, missiles, and Keen Conveyance channels.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tinker: LazyBox<crate::game::TinkerState> = LazyBox::new();
        /// Active Keeper of the Light channels, waves, knockbacks, Solar Binds, and Will-O-Wisp beacons.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub kotl: LazyBox<crate::game::KotlState> = LazyBox::new();
        /// Active Elder Titan Astral Spirits and Earth Splitter cracks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub elder_titan: LazyBox<crate::game::ElderTitanState> = LazyBox::new();
        /// Active Ringmaster channels, boxes, daggers, spotlights, wheels, charges, and souvenirs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub ringmaster: LazyBox<crate::game::RingmasterState> = LazyBox::new();
        /// Active Frogstomp pools, Rhapsody stances, and Catchy Lick charges and rune pulls.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub largo: LazyBox<crate::game::LargoState> = LazyBox::new();
        /// Active Bex & Bogg runtime state (Madness, Cosmic Horrors, Eldritch Grasp,
        /// Shriek, Howling Mass, Engorge, Tendrils). Zero bytes in StateHash when empty.
        pub bex: LazyBox<crate::game::BexState> = LazyBox::new();
        /// Active Oracle runtime state (Fortune's End channels/bolts, Rain of Destiny,
        /// False Promise delay buffers, Diviner's Deck). Zero bytes in StateHash when empty.
        pub oracle: LazyBox<crate::game::OracleState> = LazyBox::new();
        /// Active Io runtime state (Tether links, orbiting Spirits, Relocate anchors).
        /// Zero bytes in StateHash when empty.
        pub wisp: LazyBox<crate::game::WispState> = LazyBox::new();
        /// Active Hero Wave 5A runtime state (Chaos Knight Phantasm/Armageddon, Ogre Magi Multicast).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub wave5a: LazyBox<crate::game::Wave5aState> = LazyBox::new();
        /// Active Venomancer Venomous Gale waves and Noxious Plague hosts.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub venomancer: LazyBox<crate::game::VenomancerState> = LazyBox::new();
        /// Active Bounty Hunter Shuriken Toss flights and Shadow Walk fade states.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bounty_hunter: LazyBox<crate::game::BountyHunterState> = LazyBox::new();
        /// Active Abaddon Aphotic Shield tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub abaddon: LazyBox<crate::game::AbaddonState> = LazyBox::new();
        /// Active Drow Ranger Gust waves, Multishot volleys, and Glacier hills.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub drow_ranger: LazyBox<crate::game::DrowRangerState> = LazyBox::new();
        /// Active Lina delayed Light Strike Array and Laguna Blade strikes.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub lina: LazyBox<crate::game::LinaState> = LazyBox::new();
        /// Active Omniknight Shard delayed Purification recasts.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub omniknight: LazyBox<crate::game::OmniknightState> = LazyBox::new();
        /// Jakiro runtime state (delayed Dual Breath fire, Ice Paths, Macropyres, Double Trouble).
        pub jakiro: LazyBox<crate::game::JakiroState> = LazyBox::new();
        /// Active Muerta runtime state (charges, ricochets, The Calling zones). Empty by default.
        pub muerta: LazyBox<crate::game::MuertaState> = LazyBox::new();
        /// Active Alchemist runtime state (Unstable Concoction brews). Empty by default.
        pub alchemist: LazyBox<crate::game::AlchemistState> = LazyBox::new();
        /// Active Windranger Shackleshot origins, Powershot channels/arrows, Gale Force zones, and Focus Fire targets.
        /// Empty by default (zero bytes in StateHash).
        pub windrunner: LazyBox<crate::game::WindrunnerState> = LazyBox::new();
        /// Active Lifestealer Infest host links. Empty by default (zero bytes in StateHash).
        pub life_stealer: LazyBox<crate::game::LifeStealerState> = LazyBox::new();
        /// Runtime state for Magnus (Shockwave, Skewer, Horn Toss). Empty by default (zero bytes in StateHash).
        pub magnataur: LazyBox<crate::game::MagnataurState> = LazyBox::new();
        /// Runtime state for Nyx Assassin (Impale, Spiked Carapace, Scarab Metabolism). Empty by default (zero bytes in StateHash).
        pub nyx: LazyBox<crate::game::NyxAssassinState> = LazyBox::new();
        /// Active Ancient Apparition Ice Blast tracers, hail projectiles, and Ice Vortices.
        /// Empty by default (zero bytes in StateHash).
        pub ancient_apparition: LazyBox<crate::game::AncientApparitionState> = LazyBox::new();
        /// Active Disruptor Glimpse history/travels, Kinetic barriers, Static Storms, and Repulsion.
        /// Empty by default (zero bytes in StateHash).
        pub disruptor: LazyBox<crate::game::DisruptorState> = LazyBox::new();
        /// Active Tiny runtime state (Avalanche waves, Toss flights, Tree Throws, Volley channels, Toss charges).
        pub tiny: LazyBox<crate::game::TinyState> = LazyBox::new();
        /// Active Hoodwink runtime state (Acorns, Bushwhack nets/traps, Decoys, Boomerangs, Sharpshooter).
        pub hoodwink: LazyBox<crate::game::HoodwinkState> = LazyBox::new();
        /// Active Kunkka runtime state (torrents, X marks, tidal waves, ghostships, rum pools).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub kunkka: LazyBox<crate::game::KunkkaState> = LazyBox::new();
        /// Active Sand King runtime state (sand storms, epicenters, shard timers).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub sand_king: LazyBox<crate::game::SandKingState> = LazyBox::new();
        /// Active Pugna blasts, wards, life drains, and Scepter Oblivion Savant charges.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub pugna: LazyBox<crate::game::PugnaState> = LazyBox::new();
        /// Active Dark Willow brambles, Shadow Realm state, Cursed Crowns, Bedlams, and Terrorizes.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dark_willow: LazyBox<crate::game::DarkWillowState> = LazyBox::new();
        /// Active Storm Spirit remnants, Ball Lightning zips, Electric Vortex pulls, and Galvanized stacks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub storm_spirit: LazyBox<crate::game::StormSpiritState> = LazyBox::new();
        /// Active Devour charges and payouts, Doom auras, and Lvl? Pain curses.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub doom_bringer: LazyBox<crate::game::DoomBringerState> = LazyBox::new();
        /// Active Mirana Sacred Arrows, Leap flights, charge tables, and Moonlight Shadow buffs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub mirana: LazyBox<crate::game::MiranaState> = LazyBox::new();
        /// Active Enigma Malefice tracks, Eidolon split counters, and Black Hole channels.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub enigma: LazyBox<crate::game::EnigmaState> = LazyBox::new();
        /// Active Timbersaw Timber Chains, Reactive Armor Scepter bombs, Flamethrowers, and Chakrams.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub shredder: LazyBox<crate::game::ShredderState> = LazyBox::new();
        /// Active Outworld Destroyer Scepter cooldowns, Astral mana steals, and prisons.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub obsidian_destroyer: LazyBox<crate::game::ObsidianDestroyerState> = LazyBox::new();
        /// Active Winter Wyvern Arctic Burn hit-tracking and Eldwurm's Edda grants.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub winter_wyvern: LazyBox<crate::game::WinterWyvernState> = LazyBox::new();
        /// Active Weaver Time Lapse history, Swarm beetles, Shukuchi casts, Geminate queue, and Threads of Fate.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub weaver: LazyBox<crate::game::WeaverState> = LazyBox::new();
        /// Active Shadow Demon Disruptions, Disseminates, Shadow Poison waves/tracks, and Demonic Purges/Cleanses.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub shadow_demon: LazyBox<crate::game::ShadowDemonState> = LazyBox::new();
        /// Active Faceless Void dashes, backtrack damage history, dilations, and Chronospheres.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub faceless_void: LazyBox<crate::game::FacelessVoidState> = LazyBox::new();
        /// Active Nature's Prophet Wrath of Nature bounce chains.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub furion: LazyBox<crate::game::FurionState> = LazyBox::new();
        /// Active Death Pact health, Skeleton Walk fades, Burning Barrage and Burning Army.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub clinkz: LazyBox<crate::game::ClinkzState> = LazyBox::new();
        /// Active Clockwerk Battery Assault, Power Cogs, Rocket Flares, and Hookshots.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub rattletrap: LazyBox<crate::game::RattletrapState> = LazyBox::new();
        /// Active Bane Nightmares, Fiend's Grip channels/Scepter illusions, and Brain Sap primaries.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bane: LazyBox<crate::game::BaneState> = LazyBox::new();
        /// Active Spectre Spectral Daggers, dark path trails, and Shadow Step / Haunt illusions.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub spectre: LazyBox<crate::game::SpectreState> = LazyBox::new();
        /// Active Templar Assassin Psionic Traps, Meld anchors, Inner Peace timers, and Projections.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub templar_assassin: LazyBox<crate::game::TemplarAssassinState> = LazyBox::new();
        /// Active Puck Illusory Orbs and Dream Coil tethers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub puck: LazyBox<crate::game::PuckState> = LazyBox::new();
        /// Active Batrider Flamebreak flights, Firefly trails, and Flaming Lasso drags.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub batrider: LazyBox<crate::game::BatriderState> = LazyBox::new();
        /// Active Treant Protector vines, enchanted trees, Living Armor blocks, and Leech Seed pulses.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub treant: LazyBox<crate::game::TreantState> = LazyBox::new();
        /// Active Enchantress dominated creeps, Nature's Attendants clouds, and Little Friends orders. Emits zero bytes to `StateHash` when empty.
        pub enchantress: LazyBox<crate::game::EnchantressState> = LazyBox::new();
        /// Active Underlord Firestorms, Pits of Malice, Atrophy Aura stacks, and Fiend's Gate portals.
        /// Emits zero bytes to `StateHash` when empty.
        pub underlord: LazyBox<crate::game::UnderlordState> = LazyBox::new();
        /// Active Fire Remnants, Sleight of Fist, dashes, and Flame Guard burns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub ember_spirit: LazyBox<crate::game::EmberSpiritState> = LazyBox::new();
        /// Active Aether Remnants, pulls, Dissimilate portals, pulses, and mark targets.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub void_spirit: LazyBox<crate::game::VoidSpiritState> = LazyBox::new();
        /// Active Phoenix dives, Fire Spirits, Sun Ray beams, and Supernova Suns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub phoenix: LazyBox<crate::game::PhoenixState> = LazyBox::new();
        /// Active Pangolier Swashbuckle dashes, Shield Crash hops, Rolling Thunder, and Roll Up.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub pangolier: LazyBox<crate::game::PangolierState> = LazyBox::new();
        /// Active Marci Unleash flurries, shared Bodyguard barriers and counterattack cooldowns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub marci: LazyBox<crate::game::MarciState> = LazyBox::new();
        /// Active Grimstroke Stroke waves, Phantom's Embrace phantoms, Ink Swells, Soulbinds, and Dark Portraits.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub grimstroke: LazyBox<crate::game::GrimstrokeState> = LazyBox::new();
        /// Active Monkey King perches, leaps, Primal Spring channels, and Wukong's Command arenas.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub monkey_king: LazyBox<crate::game::MonkeyKingState> = LazyBox::new();
        /// Active Phantom Assassin Fan of Knives expanding rings.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub phantom_assassin: LazyBox<crate::game::PhantomAssassinState> = LazyBox::new();
        /// Active Troll Warlord Fervor trackers and Whirling Axes projectiles/spins.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub troll_warlord: LazyBox<crate::game::TrollWarlordState> = LazyBox::new();
        /// Active Phantom Lancer Doppelganger banishes and Phantom Rush trackers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub phantom_lancer: LazyBox<crate::game::PhantomLancerState> = LazyBox::new();
        /// Active Terrorblade Terror Wave rings and Reflection illusion links.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub terrorblade: LazyBox<crate::game::TerrorbladeState> = LazyBox::new();
        /// Tormentor lifecycle, Unyielding Shield, The Shining, and post-death Alleviation state.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tormentor: LazyBox<crate::game::TormentorState> = LazyBox::new();
        /// Tick until which Night Stalker's Dark Ascension forces artificial night (survives death).
        /// Zero by default, contributing zero bytes to the world fingerprint when unset.
        pub dark_ascension_until: DarkAscensionNight = DarkAscensionNight(0);
        /// Post-death 3-second hero vision circles whose radius tracks Day/Night transitions.
        pub death_visions: crate::game::DeathVisions = crate::game::DeathVisions::default();
        /// Active 0.5-second True Sight aura linger timers per `(entity, side)`.
        pub true_sight_lingers: crate::game::TrueSightLingers =
            crate::game::TrueSightLingers::default();
    }

    body {
        /// Where each entity stands.
        pub transform: Transform = stat_and_index_tracked;
        /// The room each entity takes.
        pub hull: Hull = tracked;
        /// Applied stat changes on each entity.
        pub applied: AppliedModifiers = stat_tracked;
        /// The push each entity being carried is under (holds vertical arc when both slots active).
        pub push: crate::game::Push;
        /// Concurrent horizontal push slot running alongside a vertical arc in `push`.
        pub horizontal_push: crate::game::Push;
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
        pub team: Team = stat_tracked;
        /// Health, for whatever can be hurt.
        pub health: Health = stat_tracked;
        /// Mana, for whatever spends it.
        pub mana: Mana = stat_tracked;
        /// Hero levels.
        pub level: Level = stat_tracked;
        /// Upgrade intervals a creep spawned after.
        pub upgrades: Upgrades = stat_tracked;
        /// What a creep was raised with at its spawn beyond its kind.
        pub stat_bonus: crate::game::StatBonus = stat_tracked;
        /// Building tiers.
        pub tier: Tier;
        /// What is on each entity.
        pub modifiers: crate::game::Modifiers = stat_and_index_tracked, crate::game::ModifierTable;
        /// The hook each entity that is one is flying.
        pub hook: Hook = new, SparseTable<Hook>;
        /// What each entity that is an ability's mark shows.
        pub mark: Mark = new, SparseTable<Mark>;
        /// The line of a requiem each entity that is one is flying.
        pub requiem_line: RequiemLine = new, SparseTable<RequiemLine>;
        /// The chain of damage each entity that is one is leaping along.
        pub chain: crate::game::Chain = new, SparseTable<crate::game::Chain>;
        /// The Blood Grenade each entity that is one is flying.
        pub grenade: crate::game::Grenade = new, SparseTable<crate::game::Grenade>;
        /// The errand each courier is on.
        pub errand: Errand = new, SparseTable<Errand>;
        /// How long each entity that stands for a time has left.
        pub expiry: Expiry;
        /// What a creep keeps while marching its lane.
        pub march: March;
        /// What a lane creep keeps about the fight it is in.
        pub lane_ai: LaneAi;
        /// What a neutral keeps about being drawn away.
        pub neutral_ai: NeutralAi = new, SparseTable<NeutralAi>;
        /// Which camp a neutral belongs to.
        pub camp_home: CampHome = new, SparseTable<CampHome>;
        /// Which kind of neutral each neutral is.
        pub neutral: dotaoss_core::NeutralKind = new, SparseTable<dotaoss_core::NeutralKind>;
        /// Which lane an entity belongs to.
        pub lane: Lane = new, SparseTable<Lane>;
        /// Which of its lane's two barracks a building is.
        pub rax: Rax = new, SparseTable<Rax>;
        /// Backdoor protection of the structures that have it.
        pub backdoor: Backdoor = new, SparseTable<Backdoor>;
        /// What killing an entity pays.
        pub bounty: Bounty;
        /// Each Outpost's home side.
        pub outpost: crate::game::Outpost = new, SparseTable<crate::game::Outpost>;
        /// The capture under way at each Outpost being captured.
        pub capture: crate::game::Capture = new, SparseTable<crate::game::Capture>;
        /// The standing-zone countdown of each entity that keeps one.
        pub zone: crate::game::Zone = new, SparseTable<crate::game::Zone>;
        /// Which seat owns an entity.
        pub owner: SlotId = stat_tracked;
        /// Which hero a hero entity is.
        pub hero: HeroId = stat_and_index_tracked;
        /// Which hero each entity that is an illusion shows as.
        pub illusion: crate::game::Illusion = stat_tracked;
        /// The rune each entity that is one is.
        pub rune: crate::game::Rune;
        /// What each Lotus Pool holds.
        pub pool: crate::game::LotusPool = new, SparseTable<crate::game::LotusPool>;
        /// What each entity carries.
        pub inventory: Inventory = stat_tracked;
        /// What each entity can cast.
        pub abilities: AbilityBook = stat_and_index_tracked;
        /// The stack each entity that is a ground item holds.
        pub loot: Loot = new, SparseTable<Loot>;
        /// Missiles in flight.
        pub projectile: Projectile;
        /// Each Twin Gate's pair and exit.
        pub gate: crate::game::TwinGate = new, SparseTable<crate::game::TwinGate>;
        /// Historical lane-creep spawn tier. Normal is represented by an absent row.
        pub creep_tier: CreepTier = new, SparseTable<CreepTier>;
        /// Expanding item waves, with independent per-cast hit history.
        pub area_wave: crate::game::AreaWave = new, SparseTable<crate::game::AreaWave>;
        /// The spell each entity that is one is striking in pulses.
        pub pulser: crate::game::Pulser = new, SparseTable<crate::game::Pulser>;
        /// The shot each entity that is one is bouncing on.
        pub bouncer: crate::game::Bouncer = new, SparseTable<crate::game::Bouncer>;
        /// The next eligible attempt for a neutral that let a cast opportunity pass.
        pub neutral_cast_wait: u32 = new, SparseTable<u32>;
        pub boulder: crate::game::BoulderFlight = new, SparseTable<crate::game::BoulderFlight>;
        pub shockwave: crate::game::Shockwave = new, SparseTable<crate::game::Shockwave>;
        /// Per-entity pseudo-random sequences (evasion, accuracy, pierce, crit, block).
        pub prd: crate::game::PrdBank;
        /// Homing spell projectiles in flight (Storm Hammer, Shadow Strike, Scream of Pain, ...).
        pub tracking: crate::game::TrackingProjectile;
        /// Directional ground waves and expanding cones (Earth Spike, Sonic Wave, ...).
        pub ground_wave: crate::game::GroundWave = new, SparseTable<crate::game::GroundWave>;
        /// Active Mana Drain channel state on Lion.
        pub mana_drain: crate::game::ManaDrainState = new, SparseTable<crate::game::ManaDrainState>;
        /// Dead enemy heroes tracked by Lion's To Hell innate.
        pub to_hell_victims: crate::game::ToHellVictims = new, SparseTable<crate::game::ToHellVictims>;
        pub(crate) hero_body_role: crate::game::HeroBodyRole = new, SparseTable<crate::game::HeroBodyRole>;
        pub(crate) inventory_role: crate::game::InventoryRole = new, SparseTable<crate::game::InventoryRole>;
        pub(crate) illusion_prd_serial: u32 = new, SparseTable<u32>;
        /// What a specialist body without a seat of its own owes on kinds of items; a seat's hero
        /// keeps these on its seat. Last, so a world without such waits hashes as it did before.
        pub(crate) body_item_clocks: crate::game::ItemClocks = new, SparseTable<crate::game::ItemClocks>;
        /// The teleport such a body is reading, or the sight its last one left.
        pub(crate) body_teleport: crate::game::Teleport = new, SparseTable<crate::game::Teleport>;
        /// First tick a delayed body can be included in a snapshot.
        pub(crate) reveal_at_tick: u32 = new, SparseTable<u32>;
        pub death_ward_attack: crate::game::DeathWardAttack = new, SparseTable<crate::game::DeathWardAttack>;
        /// Eligibility captured for the weapon attack still in windup.
        pub(crate) attack_windup: crate::game::AttackWindup = new, SparseTable<crate::game::AttackWindup>;
        /// The fractional payload of a homing spell with precise damage.
        pub(crate) tracking_damage_fraction: u16 = new, SparseTable<u16>;
        /// Echo origin for effects that resolve when a tracking missile lands.
        pub(crate) tracking_cast_origin: (dotaoss_proto::AbilityId, crate::game::CastOrigin) = new, SparseTable<(dotaoss_proto::AbilityId, crate::game::CastOrigin)>;
        /// Units shared with every demo player, without a player seat.
        pub demo_shared: bool = stat_tracked;
        /// Hero Demo towers hidden by the panel.
        pub demo_hidden: bool = new, SparseTable<bool>;
        /// The NPC model's original faction, independent of allegiance.
        pub(crate) model_team: Team = new, SparseTable<Team>;
        /// Hero Demo buttons also work while the player's body is off the map.
        pub(crate) demo_last_transform: Transform = new, SparseTable<Transform>;
        pub(crate) linear_flight: crate::game::LinearFlight = new, SparseTable<crate::game::LinearFlight>;
        /// Authoritative source of a summoned body's appearance.
        pub(crate) summoned_by: dotaoss_proto::Inflictor = new, SparseTable<dotaoss_proto::Inflictor>;
    }

    derived {
        /// The numbers each entity fights by, worked out afresh every tick.
        pub stats: Stats = stat_tracked;
        /// Which kind of unit each entity is.
        pub def: Def = stat_tracked;
    }

    scratch {
        /// Origin of the effect currently being dispatched through a legacy hook.
        pub(super) cast_origin: Option<(Entity, dotaoss_proto::AbilityId, crate::game::CastOrigin)> = None;
        pub(super) planar_redirect: Option<(Entity, dotaoss_proto::AbilityId)> = None;
        pub(super) planar_item_redirect: bool = false;
        pub(super) dirty_stats: LazyBox<crate::game::dirty_stats::DirtyStats> = LazyBox::new();
        pub(crate) building_tick_view: bool = false;
        /// Public match control state, maintained by the host while simulation is stopped.
        pub pause: Option<dotaoss_proto::PauseView> = None;
        /// First debug pause requested during the current tick.
        pub debug_pause_request: Option<SlotId> = None;
        /// The forest and the ground of [`World::map`].
        pub terrain: &'static crate::game::MapTerrain = crate::game::terrain_of(dotaoss_core::map_of(dotaoss_proto::MapId(0)));
        /// The ground as bodies meet it: what stands where, and the room a body
        /// has anywhere.
        pub clearance: Box<crate::game::Clearance> = Box::new(crate::game::Clearance::open());
        /// The same ground with structures, excluding trees for tree-walking bodies.
        pub tree_clearance: Box<crate::game::Clearance> = Box::new(crate::game::Clearance::open());
        /// The scratch routes are searched in.
        pub planner: crate::game::Planner = crate::game::Planner::new();
        /// The height of the ground everywhere.
        pub ground: Box<crate::game::Ground> = Box::new(crate::game::Ground::of(crate::game::terrain_of(dotaoss_core::map_of(dotaoss_proto::MapId(0)))));
        /// Which cells stop a sight line: high ground, trees and the map's own
        /// walls.
        pub sight_block: Box<dotaoss_core::SightBlock> = Box::new(dotaoss_core::SightBlock::of_ground(&|at| ground.tier(at)));
        /// The ground and the map's walls alone as sight lines meet them,
        /// laid once: what the forest of `sight_block` stands on.
        pub(crate) sight_terrain: Option<Box<dotaoss_core::SightBlock>> = None;
        /// The forest as `sight_block` was last laid from it.
        pub(crate) sight_stamp: crate::game::ForestStamp = crate::game::ForestStamp::default();
        /// The forest as `clearance` was last laid from it.
        pub(crate) ground_stamp: crate::game::ForestStamp = crate::game::ForestStamp::default();
        /// The structures as `clearance` was last laid from them, centre and
        /// collision size in entity order.
        pub(crate) laid_structures: Vec<(Vec2, Fixed)> = Vec::new();
        /// Reused room the structures each side still has are gathered in.
        pub(crate) standing_structures: Vec<(Team, dotaoss_core::StructureId)> = Vec::new();
        /// Blows felt this tick, for whatever answers to them.
        pub landed: VecDeque<Landed> = VecDeque::new();
        /// Attacks that missed this tick, for whatever answers to them.
        pub missed: VecDeque<Missed> = VecDeque::new();
        /// What abilities and items told of this tick. Drained by the tick.
        pub events: Vec<crate::game::Event> = Vec::new();
        /// The walked route of every lane, by team then lane, on the ground as
        /// it stood when laid. None since the ground last changed.
        pub lane_routes: Option<Box<[[Vec<dotaoss_proto::Vec2>; 3]; 2]>> = None;
        pub(super) backdoor_creep_scratch: Vec<(Vec2, Team)> = Vec::new();
        pub(super) linked_ability_scratch: Vec<(dotaoss_proto::AbilityId, u8)> = Vec::new();
        /// Eligible recipe ingredients from at most two containers of 16 slots.
        pub(super) recipe_scratch: Vec<(usize, crate::game::ItemStack)> = Vec::new();
        /// Reused stable entity snapshot for systems that mutate other world tables.
        pub(super) entity_scratch: Box<crate::game::carriers::EntityScratch> = Box::new(crate::game::carriers::EntityScratch::new());
        pub(super) carriers: Box<crate::game::carriers::CarrierIndex> = Box::new(crate::game::carriers::CarrierIndex::new());
        /// 128-bit active-hero presence bitset (`[u64; 2]`) synced from `hero` and `seats`.
        pub(crate) active_heroes: crate::game::carriers::HeroBitset = crate::game::carriers::HeroBitset::default();
        /// Whether this tick's systems take the entities from the last slot
        /// down rather than from the first up. Drawn afresh every tick.
        pub(crate) backwards: bool = false;
        /// Reused active-modifier buffer for systems that edit modifiers while
        /// reading them.
        pub(crate) modifier_scratch: Vec<(Modifier, Option<i32>)> = Vec::new();
        /// Units whose timed life ran out this tick, for the expiry pass to take
        /// away. Filled and emptied inside one tick.
        pub(crate) lapsed_lives: Vec<Entity> = Vec::new();
        /// Reused buffers the sight system reads the world into.
        pub(crate) sight_scratch: Box<SightScratch> = Box::new(SightScratch::new());
        sight_sources: LazyBox<crate::game::SightSources> = LazyBox::new();
        /// Who lit each lit Watcher, for trusted read-only audits. The simulation never
        /// reads it, so it is no part of the state.
        pub(crate) watcher_lightings: SparseTable<crate::game::WatcherLighting> = SparseTable::new();
        /// The seat whose unit planted each standing Observer Ward, taken as it was planted
        /// (a Tempest Double gone since still credits its seat), for trusted read-only audits.
        /// The simulation never reads it, so it is no part of the state.
        pub(crate) observer_planters: SparseTable<Option<SlotId>> = SparseTable::new();
        pub(crate) smoke_scratch: LazyBox<crate::game::SmokeScratch> = LazyBox::new();
        /// Reused room targets are chosen among.
        pub(crate) candidates: LazyBox<Candidates> = LazyBox::new();
        /// Reused room auras are handed out in.
        pub(crate) aura_scratch: LazyBox<AuraScratch> = LazyBox::new();
        /// Reused room sleeping neutrals look for what wakes them in.
        pub(crate) jungle_spots: LazyBox<Spots<Entity>> = LazyBox::new();
        /// A landing stays still until the damage phase applies its damage-first disable.
        pub(crate) landing_hold:Vec<Entity>=Vec::new();
        /// Units a forced motion moved this tick, kept in order: no body eases one of them apart
        /// from the bodies it came to, so a motion ends on the spot its data names.
        pub(crate) forced_steps: Vec<Entity> = Vec::new();
        /// Jumps made this tick and not yet told: they are told as the tick ends, with the sight of
        /// the tick. Never read by the simulation.
        pub(crate) jump_pending: Vec<crate::game::PendingJump> = Vec::new();
        /// The ability or item taking effect right now, which a jump it makes is told with.
        pub(crate) acting: Option<dotaoss_proto::Inflictor> = None;
        /// Where every body stood at the start of this tick's walking.
        pub bodies: Box<crate::game::BodyIndex> = Box::new(crate::game::BodyIndex::empty());
        pub(super) area_scratch: Box<crate::game::area_scratch::AreaScratch> = Box::new(crate::game::area_scratch::AreaScratch::new());
        /// The scratch local plans are searched in.
        pub local_scratch: LazyBox<crate::game::LocalScratch> = LazyBox::new();
        /// Reused room for the bodies the index is laid from.
        pub(crate) body_scratch: Vec<crate::game::Body> = Vec::new();
        pub(crate) separation_scratch: Vec<(i64, i64)> = Vec::new();
        pub(crate) slide_scratch: Vec<Entity> = Vec::new();
        pub(crate) plan_scratch: Vec<Vec2> = Vec::new();
        pub(crate) route_scratch: Route = Route::none();
        pub(crate) barrier_scratch: Vec<(Entity, Vec2)> = Vec::new();
        /// Reused room for the circles a stalled walker routes round.
        pub(crate) extra_scratch: Vec<(dotaoss_proto::Vec2, dotaoss_proto::Fixed)> = Vec::new();
        /// Reused swap buffer for [`World::resolve_free_pathing_transitions`].
        pub(crate) pathing_caps_scratch: Vec<crate::game::systems::item_runtime::PathingCapState> = Vec::new();
        /// Reused slot index buffer for [`World::note_ability_bars`].
        pub(crate) ability_bar_scratch: Vec<usize> = Vec::new();
        /// Reused damage-wave scratch buffers for [`World::step_damage`].
        pub(crate) felt_scratch: Vec<Landed> = Vec::new();
        pub(crate) wave_scratch: Vec<Landed> = Vec::new();
        pub(crate) missed_scratch: Vec<Missed> = Vec::new();
        /// Reused missile-resolution buffers for [`World::step_actions`].
        pub(crate) missile_orphans_scratch: Vec<crate::game::Orphan> = Vec::new();
        pub(crate) missile_resolved_scratch: Vec<super::ResolvedMissile> = Vec::new();
        pub(crate) denied_runes_scratch: Vec<(Entity, Entity)> = Vec::new();
        /// Reused scratch buffers for modifier removal and replacement hooks.
        pub(crate) removed_modifiers_scratch: Vec<Modifier> = Vec::new();
        pub(crate) replaced_modifiers_scratch: Vec<Modifier> = Vec::new();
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

    /// How a seeker breaks a tie between candidates it cannot otherwise tell apart: the seeded
    /// [`World::tie_rank`], then the slot, which only decides between two candidates the rank
    /// itself cannot part. The end of every ranking, so that none favors the side spawned into
    /// the lower slots.
    pub(crate) fn tie_key(&self, seeker: Entity, candidate: Entity) -> (u64, Entity) {
        (self.tie_rank(seeker, candidate), candidate)
    }

    /// The best of `candidates` by `key`, lowest first: the candidate `held`, if it is among
    /// them, comes before every other, and equal keys fall to [`World::tie_key`]. What a
    /// seeker that keeps its target while it stays valid picks by.
    pub(crate) fn best_ranked<K: Ord>(
        &self,
        seeker: Entity,
        held: Option<Entity>,
        candidates: impl IntoIterator<Item = Entity>,
        key: impl Fn(Entity) -> K,
    ) -> Option<Entity> {
        candidates
            .into_iter()
            .min_by_key(|&unit| (held != Some(unit), key(unit), self.tie_key(seeker, unit)))
    }

    /// The candidate nearest to `from`, breaking equal-distance ties with `seeker`'s seeded
    /// [`World::tie_key`] rather than entity slot order.
    pub fn nearest_seeded(
        &self,
        seeker: Entity,
        from: Vec2,
        candidates: impl IntoIterator<Item = Entity>,
    ) -> Option<Entity> {
        self.best_ranked(seeker, None, candidates, |unit| {
            self.pos(unit)
                .map_or(i64::MAX, |pos| pos.distance_squared(from))
        })
    }

    /// The stream of the random choices `caster` makes this tick, one per `ordinal`: a number
    /// each place that rolls keeps to itself, so two rolls of one caster in one tick never read
    /// the same draws. Nothing another fight draws moves it.
    pub(crate) fn spell_choice(&self, caster: Entity, ordinal: u16) -> crate::game::Stream {
        self.rng
            .for_spell_choice(crate::game::wire_id(caster), self.tick, ordinal)
    }

    /// The stream of the choices `caster` makes about `other` this tick, for a place that rolls
    /// once for every unit it meets.
    pub(crate) fn spell_choice_about(&self, caster: Entity, other: Entity) -> crate::game::Stream {
        let slot = other.index().0 % u32::from(u16::MAX);
        self.spell_choice(caster, slot as u16)
    }

    /// Takes a reusable stable snapshot of all entities currently standing,
    /// in the order this tick takes them.
    pub(crate) fn take_entity_snapshot(&mut self) -> Vec<Entity> {
        let mut entities = self.entity_scratch.take();
        entities.extend(self.entities.iter());
        if self.backwards {
            entities.reverse();
        }
        entities
    }

    /// Takes a reusable snapshot of the live entities with this component, in slot order.
    pub(super) fn snapshot_component<C: crate::engine::TableKeys>(
        &mut self,
        table: impl FnOnce(&Self) -> &C,
    ) -> Vec<Entity> {
        let mut entities = self.entity_scratch.take();
        table(self).push_live_keys(&self.entities, &mut entities);
        entities
    }

    /// Returns a consumed entity snapshot for reuse by the next system.
    pub(crate) fn recycle_entity_snapshot(&mut self, entities: Vec<Entity>) {
        self.entity_scratch.recycle(entities);
    }

    /// Adds an entity carrying no components.
    pub fn spawn(&mut self) -> Entity {
        let entity = self.entities.alloc();
        self.carriers.reserve(entity.index());
        self.entity_scratch.reserve(entity.index());
        self.area_scratch.reserve(entity.index());
        entity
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
        kind: dotaoss_proto::DamageKind,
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

    /// Combined per-inflictor spell amplification bonus (Doom Devour Shard + Rubick L25 stolen
    /// spell amp).
    pub(crate) fn inflictor_spell_amp_bp(
        &self,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
    ) -> i32 {
        let stolen = match inflictor {
            Some(Inflictor::Ability(ability)) => self.stolen_spell_amp_bp(source, ability),
            _ => 0,
        };
        self.devour_spell_amp_bp(source, inflictor)
            .saturating_add(stolen)
    }

    /// Leaves a blow carrying amplification captured by an in-flight source.
    pub(crate) fn push_hit_with_amp(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: dotaoss_proto::DamageKind,
        damage_amp_bp: i32,
        inflictor: Option<Inflictor>,
    ) {
        self.hits.push_back(Hit::spell(
            source,
            inflictor,
            target,
            amount,
            kind,
            damage_amp_bp.saturating_add(self.inflictor_spell_amp_bp(source, inflictor)),
        ));
    }

    /// Queues spell damage including its fractional part.
    pub(crate) fn push_damage_with_amp(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: dotaoss_core::Damage,
        kind: dotaoss_proto::DamageKind,
        damage_amp_bp: i32,
        inflictor: Option<Inflictor>,
    ) {
        if amount > dotaoss_core::Damage::ZERO {
            self.hits.push_back(Hit::spell_damage(
                source,
                inflictor,
                target,
                amount,
                kind,
                damage_amp_bp.saturating_add(self.inflictor_spell_amp_bp(source, inflictor)),
            ));
        }
    }

    /// Queues a non-lethal ability health cost on `caster` that ignores incoming damage
    /// amplification (`S10-24` shared hook).
    #[allow(dead_code)]
    pub(crate) fn push_health_cost(
        &mut self,
        caster: Entity,
        inflictor: Option<Inflictor>,
        amount: i32,
        kind: dotaoss_proto::DamageKind,
    ) {
        let mut hit = Hit::spell(
            Some(caster),
            inflictor,
            caster,
            amount,
            kind,
            dotaoss_core::rules::NOMINAL_BP,
        )
        .with_removal(true)
        .with_ignore_incoming_amp();
        hit.spell = false;
        hit.spares = true;
        self.hits.push_back(hit);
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
        kind: dotaoss_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        self.queue_reflected_hit(source, target, amount, kind, inflictor, false);
    }

    /// Non-lethal reflection, used by Queen of Pain's Scream of Pain self-reflection.
    pub(crate) fn push_sparing_reflected_hit(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: dotaoss_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        self.queue_reflected_hit(source, target, amount, kind, inflictor, true);
    }

    fn queue_reflected_hit(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: dotaoss_proto::DamageKind,
        inflictor: Option<Inflictor>,
        spares: bool,
    ) {
        let mut hit = Hit::spell(
            source,
            inflictor,
            target,
            amount,
            kind,
            dotaoss_core::rules::NOMINAL_BP,
        )
        .with_reactive();
        hit.spell = false;
        hit.spares = spares;
        self.hits.push_back(hit);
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
        kind: dotaoss_proto::DamageKind,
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
        let kind = dotaoss_proto::DamageKind::Physical;
        let damage_amp_bp = self.outgoing_damage_amp_bp(source, kind);
        self.hits.push_back(Hit {
            spell: false,
            category,
            ..Hit::spell(source, inflictor, target, amount, kind, damage_amp_bp)
        });
    }

    /// Lays a blow on the queue with an effect on top of its damage, which
    /// `inflictor` puts on as well.
    pub fn push_hit_with_effect(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: dotaoss_proto::DamageKind,
        effect: crate::game::HitEffect,
        inflictor: Option<Inflictor>,
    ) {
        let damage_amp_bp = self
            .outgoing_spell_amp_bp(source, kind)
            .saturating_add(self.inflictor_spell_amp_bp(source, inflictor));
        self.hits.push_back(
            Hit::spell(source, inflictor, target, amount, kind, damage_amp_bp).with_effect(effect),
        );
    }

    /// Tells an entity what to do, leaving what it is waiting on alone.
    pub fn set_order(&mut self, entity: Entity, order: UnitOrder) {
        match self.orders.get_mut(entity) {
            Some(orders) => {
                orders.current = order;
                orders.turning_to = None;
            }
            None => {
                self.orders.insert(
                    entity,
                    Orders {
                        current: order,
                        cooldown: 0,
                        release_cooldown: 0,
                        demoted: None,
                        pending: None,
                        pending_tolerance: None,
                        pending_gap: None,
                        turning_to: None,
                        immediate: None,
                    },
                );
            }
        }
    }

    /// Puts an entity on a side, and gives it its row of sight, seen by that
    /// side from this moment.
    pub fn set_team(&mut self, entity: Entity, team: Team) {
        if self
            .team
            .insert(entity, team)
            .is_some_and(|previous| previous != team)
        {
            let cast_by =
                |held: &Modifier| held.source == Some(entity) && held.flags.caster_team().is_some();
            for target in self.entities.iter() {
                if self
                    .modifiers
                    .get(target)
                    .is_some_and(|mods| mods.active().any(cast_by))
                    && let Some(modifiers) = self.modifiers.get_mut(target)
                {
                    for held in modifiers.iter_mut().filter(|held| cast_by(held)) {
                        held.flags.set_caster_team(team);
                    }
                }
            }
        }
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

impl World {
    #[inline(never)]
    pub(crate) fn teardown_unit_combat_state(&mut self, entity: Entity, reason: TeardownReason) {
        if !self.owned_effects.is_idle() {
            self.teardown_owned_effects(entity, reason);
        }
        if let TeardownReason::SpellLost(ability) = reason {
            self.end_searing_swoop_flight(entity, ability);
            return;
        }
        self.sync_active_heroes();
        let full = matches!(reason, TeardownReason::Reset | TeardownReason::Despawn);
        let reset = reason == TeardownReason::Reset;
        let is_hero_like = self.hero.contains(entity)
            || self.illusion.contains(entity)
            || self.is_creep_hero(entity);
        if full && !self.ground_wave.is_empty() && self.def.contains(entity) {
            self.teardown_ground_waves(entity);
        }

        if reset && self.dark_ascension_until.0 != 0 {
            self.clear_dark_ascension_on_reset(entity);
        }
        self.teardown_active_combat_effects(entity, reason, full, reset, is_hero_like);
        self.teardown_hero_runtime(entity, full, reset);
        if is_hero_like
            && self.active_heroes.may_have(dotaoss_core::KitMask::of_all(&[
                &dotaoss_core::heroes::enchantress::HERO,
                &dotaoss_core::heroes::abyssal_underlord::HERO,
            ]))
        {
            self.clear_wave_hero_modifiers(entity, full);
        }
        if !self.push.is_empty()
            && self
                .push
                .get(entity)
                .is_some_and(|push| push.effect == Some(dotaoss_proto::EffectId::BUNNY_HOP))
        {
            self.push.remove(entity);
        }
        if !self.kez.grapples.is_empty() {
            self.kez.grapples.retain(|g| g.owner != entity);
        }
        if !self.item_wave_c.grapple_pulls.is_empty() {
            self.item_wave_c.grapple_pulls.retain(|p| p.owner != entity);
        }
        if !self.ember_spirit.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::ember_spirit::HERO.kit_mask())
        {
            self.teardown_ember_spirit(entity, full);
        }
        if !self.void_spirit.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::void_spirit::HERO.kit_mask())
        {
            self.teardown_void_spirit(entity, full);
        }
        if full && !self.death_prophet.charges.is_empty() {
            self.clear_ability_charges(entity);
        }
        if !self.true_sight_lingers.0.is_empty() {
            self.true_sight_lingers
                .0
                .retain(|entry| entry.entity != entity);
        }
        if !self.phoenix.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::phoenix::HERO.kit_mask())
        {
            self.teardown_phoenix(entity, full);
        }
        if !self.pangolier.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::pangolier::HERO.kit_mask())
        {
            self.teardown_pangolier(entity, full);
        }
        if !self.marci.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::marci::HERO.kit_mask())
        {
            self.teardown_marci(entity, full);
        }
        if !self.grimstroke.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::grimstroke::HERO.kit_mask())
        {
            self.teardown_grimstroke(entity, full);
        }
        if !self.monkey_king.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::monkey_king::HERO.kit_mask())
        {
            self.cleanup_monkey_king(entity, full);
        }
        if !self.troll_warlord.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::troll_warlord::HERO.kit_mask())
        {
            self.cleanup_troll_warlord(entity, full);
        }
        if !self.phantom_lancer.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::phantom_lancer::HERO.kit_mask())
        {
            self.teardown_phantom_lancer(entity);
        }
        if !self.terrorblade.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::terrorblade::HERO.kit_mask())
        {
            self.teardown_terrorblade(entity, full);
        }
        if !self.earth_spirit.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::earth_spirit::HERO.kit_mask())
        {
            self.teardown_earth_spirit(entity, full);
        }
        if !self.visage.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::visage::HERO.kit_mask())
        {
            self.teardown_visage(entity, full);
        }
        if self.kind.get(entity) == Some(&UnitKind::Tormentor) || !self.tormentor.is_idle() {
            self.teardown_tormentor(entity, reason);
        }

        // Death and reincarnation preserve persistent neutral artifact state.
        let keep_persistent = matches!(
            reason,
            TeardownReason::Death | TeardownReason::Reincarnation
        );
        let slot = if reset {
            self.owner.get(entity).copied()
        } else {
            None
        };
        if !self.neutral_items_rt.is_idle() {
            self.clear_neutral_items_rt_for(entity, slot, keep_persistent);
        }

        if full {
            self.teardown_persistent_hero_effects(entity, reset);
            self.teardown_lingering_modifiers(entity, reset);
            self.teardown_lingering_missiles(entity, reset);
            self.teardown_lingering_ground_effects(entity, reset, slot);
            self.teardown_summons_and_projectiles(entity, reset);
        }
    }

    #[inline(never)]
    fn teardown_active_combat_effects(
        &mut self,
        entity: Entity,
        reason: TeardownReason,
        full: bool,
        reset: bool,
        is_hero_like: bool,
    ) {
        self.cancel_action(entity);
        if is_hero_like {
            self.rot_goes_out(entity);
            self.voodoo_restoration_off(entity);
            self.unholy_strength_off_on_death(entity);
            if !self.witch_doctor.is_idle()
                || self
                    .active_heroes
                    .may_have(dotaoss_core::heroes::witch_doctor::HERO.kit_mask())
            {
                self.clear_death_wards(entity, true);
            }
        }
        // Keyed on victims as well as casters: siphoned creeps must clear links at death.
        if !self.death_prophet.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::death_prophet::HERO.kit_mask())
        {
            self.on_death_death_prophet(entity);
        }
        if is_hero_like
            && self
                .active_heroes
                .may_have(dotaoss_core::heroes::crystal_maiden::HERO.kit_mask())
        {
            self.freezing_field_ends(entity, dotaoss_proto::Target::None);
        }
        if !self.crystal_maiden.is_idle() {
            self.crystal_maiden
                .freezing_field_dwell
                .retain(|d| d.caster != entity && d.target != entity);
            self.crystal_maiden.clone_hops.retain(|h| h.unit != entity);
        }
        if is_hero_like {
            if self
                .active_heroes
                .may_have(dotaoss_core::heroes::lion::HERO.kit_mask())
            {
                self.mana_drain_ends(entity, dotaoss_proto::Target::None);
            }
            if self
                .active_heroes
                .may_have(dotaoss_core::heroes::warlock::HERO.kit_mask())
            {
                self.upheaval_ends(entity, dotaoss_proto::Target::None);
            }
        }
        if !self.naga_siren.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::naga_siren::HERO.kit_mask())
        {
            self.clear_naga_siren_state(entity, full);
        }
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::lycan::HERO.kit_mask())
        {
            self.clear_lycan_state(entity, full);
        }
        if !self.beastmaster.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::beastmaster::HERO.kit_mask())
        {
            self.clear_beastmaster_state(entity, full);
        }
        if !self.broodmother.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::broodmother::HERO.kit_mask())
        {
            self.clear_broodmother_state(entity, full);
        }
        if matches!(reason, TeardownReason::Death) {
            if !self.techies.is_idle()
                || self
                    .active_heroes
                    .may_have(dotaoss_core::heroes::techies::HERO.kit_mask())
            {
                self.on_death_techies(entity);
            }
            if !self.bex.is_idle()
                || self
                    .active_heroes
                    .may_have(dotaoss_core::heroes::bex::HERO.kit_mask())
            {
                self.on_death_bex(entity);
            }
        }
        if !self.techies.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::techies::HERO.kit_mask())
        {
            self.teardown_techies(entity, full);
        }
        if !self.tinker.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::tinker::HERO.kit_mask())
        {
            self.teardown_tinker(entity, full);
        }
        if !self.kotl.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::keeper_of_the_light::HERO.kit_mask())
        {
            self.cleanup_kotl_entity(entity, full);
        }
        if !self.elder_titan.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::elder_titan::HERO.kit_mask())
        {
            self.cleanup_elder_titan_entity(entity, full);
        }
        if !self.ringmaster.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::ringmaster::HERO.kit_mask())
        {
            self.teardown_ringmaster(entity, full);
        }
        if !self.largo.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::largo::HERO.kit_mask())
        {
            self.teardown_largo(entity, full);
        }
        if !self.bex.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::bex::HERO.kit_mask())
        {
            self.teardown_bex(entity, full);
        }
        if !self.oracle.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::oracle::HERO.kit_mask())
        {
            self.teardown_oracle(entity, full);
        }
        if !self.wisp.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::wisp::HERO.kit_mask())
        {
            self.teardown_wisp(entity, full);
        }
        // Keyed on allied hosts too: creep hosts must end Riki's Tricks channel immediately.
        if !self.riki.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::riki::HERO.kit_mask())
        {
            self.teardown_tricks(entity);
        }
        if is_hero_like {
            if !self.item_wave_e.is_idle() {
                self.break_meteor(entity);
                self.item_wave_e.manta_splits.retain(|s| s.hero != entity);
            }
            self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
                matches!(
                    h.kind,
                    dotaoss_core::ModifierKind::MantaPhase
                        | dotaoss_core::ModifierKind::Pounce { .. }
                        | dotaoss_core::ModifierKind::EyeOfTheStorm { .. }
                        | dotaoss_core::ModifierKind::EarthshockHop { .. }
                ) || matches!(
                    h.effect_id(),
                    dotaoss_proto::EffectId::DARK_ASCENSION
                        | dotaoss_proto::EffectId::CRIPPLING_FEAR_AURA
                        | dotaoss_proto::EffectId::MIRROR_IMAGE_INVULN
                        | dotaoss_proto::EffectId::SONG_OF_THE_SIREN_AURA
                        | dotaoss_proto::EffectId::SHAPESHIFT
                        | dotaoss_proto::EffectId::SHAPESHIFT_TRANSFORM
                        | dotaoss_proto::EffectId::WOLF_BITE
                )
            });
            if reset {
                self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
                    h.effect_id() == dotaoss_proto::EffectId::DUEL_DAMAGE_BOOST
                });
            }
        }
    }

    #[inline(never)]
    fn teardown_hero_runtime(&mut self, entity: Entity, full: bool, reset: bool) {
        if !self.razor.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::razor::HERO.kit_mask())
        {
            self.teardown_static_links(entity, full);
        }
        if !self.shadow_shaman.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::shadow_shaman::HERO.kit_mask())
        {
            self.teardown_shadow_shaman(entity, full);
        }
        if !self.mars.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::mars::HERO.kit_mask())
        {
            self.teardown_mars(entity, full);
        }
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::spirit_breaker::HERO.kit_mask())
        {
            self.teardown_spirit_breaker(entity, full);
        }
        if !self.dazzle.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::dazzle::HERO.kit_mask())
        {
            self.teardown_dazzle(entity, full);
        }
        if !self.wave5a.is_idle() {
            self.wave5a.clear_for(entity);
        }
        if !self.bounty_hunter.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::bounty_hunter::HERO.kit_mask())
        {
            self.teardown_bounty_hunter(entity, full, reset);
        }
        if !self.abaddon.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::abaddon::HERO.kit_mask())
        {
            self.teardown_abaddon(entity, full);
        }
        if !self.drow_ranger.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::drow_ranger::HERO.kit_mask())
        {
            self.teardown_drow_ranger(entity, full);
        }
        if !self.lina.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::lina::HERO.kit_mask())
        {
            self.teardown_lina(entity, full);
        }
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::lich::HERO.kit_mask())
        {
            self.detach_chain_frost_lingers_on(entity);
        }
        if !self.omniknight.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::omniknight::HERO.kit_mask())
        {
            self.teardown_omniknight(entity, full);
        }
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::vengefulspirit::HERO.kit_mask())
        {
            self.teardown_vengefulspirit(entity, full);
        }
        if !self.jakiro.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::jakiro::HERO.kit_mask())
        {
            self.teardown_jakiro(entity, full);
        }
        if !self.tusk.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::tusk::HERO.kit_mask())
        {
            self.teardown_tusk(entity, full);
        }
        if !self.snapfire.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::snapfire::HERO.kit_mask())
        {
            self.teardown_snapfire(entity, full);
        }
        if !self.dawnbreaker.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::dawnbreaker::HERO.kit_mask())
        {
            self.teardown_dawnbreaker(entity, full);
        }
        if !self.primal_beast.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::primal_beast::HERO.kit_mask())
        {
            self.teardown_primal_beast(entity, full);
        }
        if !self.dark_seer.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::dark_seer::HERO.kit_mask())
        {
            self.teardown_dark_seer(entity, full);
        }
        if !self.huskar.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::huskar::HERO.kit_mask())
        {
            self.teardown_huskar(entity, full);
        }
        if !self.medusa.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::medusa::HERO.kit_mask())
        {
            self.teardown_medusa(entity, full);
        }
        if !self.centaur.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::centaur::HERO.kit_mask())
        {
            self.teardown_centaur(entity, full);
        }
        if !self.bloodseeker.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::bloodseeker::HERO.kit_mask())
        {
            self.teardown_bloodseeker(entity, full);
        }
        if !self.slardar.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::slardar::HERO.kit_mask())
        {
            self.teardown_slardar(entity, full);
        }
        if !self.leshrac.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::leshrac::HERO.kit_mask())
        {
            self.teardown_leshrac(entity, full);
        }
        if !self.bristleback.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::bristleback::HERO.kit_mask())
        {
            self.teardown_bristleback(entity, full);
        }
        if !self.muerta.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::muerta::HERO.kit_mask())
        {
            self.teardown_muerta(entity, full, reset);
        }
        if !self.phantom_assassin.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::phantom_assassin::HERO.kit_mask())
        {
            self.teardown_phantom_assassin(entity, full);
        }
        if !self.alchemist.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::alchemist::HERO.kit_mask())
        {
            self.teardown_alchemist(entity, full);
        }
        if !self.windrunner.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::windrunner::HERO.kit_mask())
        {
            self.teardown_windrunner(entity, full);
        }
        if !self.life_stealer.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::life_stealer::HERO.kit_mask())
        {
            self.teardown_life_stealer(entity, full);
        }
        if !self.magnataur.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::magnataur::HERO.kit_mask())
        {
            self.teardown_magnataur(entity, full);
        }
        if !self.nyx.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::nyx_assassin::HERO.kit_mask())
        {
            self.teardown_nyx_assassin(entity, full);
        }
        if !self.ancient_apparition.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::ancient_apparition::HERO.kit_mask())
        {
            self.teardown_ancient_apparition(entity, full);
        }
        if !self.disruptor.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::disruptor::HERO.kit_mask())
        {
            self.teardown_disruptor(entity, full);
        }
        if !self.tiny.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::tiny::HERO.kit_mask())
        {
            self.teardown_tiny(entity, full);
        }
        if !self.hoodwink.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::hoodwink::HERO.kit_mask())
        {
            self.teardown_hoodwink(entity, full);
        }
        if !self.kunkka.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::kunkka::HERO.kit_mask())
        {
            self.teardown_kunkka(entity, full);
        }
        if !self.sand_king.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::sand_king::HERO.kit_mask())
        {
            self.teardown_sand_king(entity, full);
        }
        if !self.pugna.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::pugna::HERO.kit_mask())
        {
            self.teardown_pugna(entity, full);
        }
        if !self.dark_willow.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::dark_willow::HERO.kit_mask())
        {
            self.teardown_dark_willow(entity, full);
        }
        if !self.storm_spirit.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::storm_spirit::HERO.kit_mask())
        {
            self.teardown_storm_spirit(entity, full);
        }
        if !self.doom_bringer.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::doom_bringer::HERO.kit_mask())
        {
            self.teardown_doom_bringer(entity, full);
        }
        if !self.mirana.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::mirana::HERO.kit_mask())
        {
            self.teardown_mirana(entity, full);
        }
        if !self.enigma.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::enigma::HERO.kit_mask())
        {
            self.teardown_enigma(entity, full);
        }
        if !self.shredder.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::shredder::HERO.kit_mask())
        {
            self.teardown_shredder(entity, full);
        }
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::silencer::HERO.kit_mask())
        {
            self.teardown_silencer(entity, full);
        }
        if !self.obsidian_destroyer.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::obsidian_destroyer::HERO.kit_mask())
        {
            self.teardown_obsidian_destroyer(entity, full);
        }
        if !self.winter_wyvern.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::winter_wyvern::HERO.kit_mask())
        {
            self.teardown_winter_wyvern(entity, full);
        }
        if !self.weaver.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::weaver::HERO.kit_mask())
        {
            self.teardown_weaver(entity, full);
        }
        if !self.shadow_demon.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::shadow_demon::HERO.kit_mask())
        {
            self.teardown_shadow_demon(entity, full);
        }
        if !self.faceless_void.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::faceless_void::HERO.kit_mask())
        {
            self.teardown_faceless_void(entity);
        }
        if !self.furion.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::furion::HERO.kit_mask())
        {
            self.teardown_furion(entity, full);
        }
        if !self.clinkz.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::clinkz::HERO.kit_mask())
        {
            self.teardown_clinkz(entity, full);
        }
        if !self.rattletrap.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::rattletrap::HERO.kit_mask())
        {
            self.teardown_rattletrap(entity, full);
        }
        if !self.bane.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::bane::HERO.kit_mask())
        {
            self.teardown_bane(entity, full);
        }
        if !self.spectre.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::spectre::HERO.kit_mask())
        {
            self.teardown_spectre(entity, full);
        }
        if !self.templar_assassin.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::templar_assassin::HERO.kit_mask())
        {
            self.teardown_templar_assassin(entity, full);
        }
        if !self.puck.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::puck::HERO.kit_mask())
        {
            self.teardown_puck(entity, full);
        }
        if !self.juggernaut.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::juggernaut::HERO.kit_mask())
        {
            self.teardown_juggernaut(entity);
        }
        if !self.batrider.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::batrider::HERO.kit_mask())
        {
            self.teardown_batrider(entity, full);
        }
        if !self.treant.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::treant::HERO.kit_mask())
        {
            self.teardown_treant(entity, full);
        }
        if !self.enchantress.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::enchantress::HERO.kit_mask())
        {
            self.teardown_enchantress(entity, full);
        }
        if !self.underlord.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::abyssal_underlord::HERO.kit_mask())
        {
            self.teardown_underlord(entity, full);
        }
    }

    #[inline(never)]
    fn teardown_persistent_hero_effects(&mut self, entity: Entity, reset: bool) {
        if !self.viper.is_idle() {
            self.viper.clear_unit(entity);
        }
        if !self.fissures.is_idle() {
            self.fissures.0.retain(|f| f.caster != entity);
        }
        if !self.to_hell_victims.is_empty() {
            self.to_hell_victims.remove(entity);
        }
        if !self.tidehunter.is_idle() {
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
                        |h| matches!(h.kind, dotaoss_core::ModifierKind::DeadInTheWater { .. }),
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
        }
        if !self.witch_doctor.cask_bounces.is_empty() {
            self.witch_doctor.cask_bounces.retain(|b| b.owner != entity);
        }
        if !self.death_prophet.silence_orbs.is_empty() {
            self.death_prophet
                .silence_orbs
                .retain(|o| o.owner != entity);
        }
        if !self.slark.is_idle() {
            self.slark.barracudas.retain(|b| b.unit != entity);
            self.slark.pounce_charges.retain(|c| c.unit != entity);
        }
    }

    #[inline(never)]
    fn teardown_lingering_modifiers(&mut self, entity: Entity, reset: bool) {
        if !self.venomancer.is_idle() {
            self.venomancer.gales.retain(|wave| wave.owner != entity);
            self.venomancer
                .plagues
                .retain(|spread| spread.victim != entity);
        }
        if reset || self.kind.get(entity) == Some(&UnitKind::Hero) {
            let live: Vec<Entity> = self.entities.iter().collect();
            for other in live {
                let removed =
                    self.remove_modifiers_where(other, crate::game::RemovalReason::Teardown, |h| {
                        h.source == Some(entity)
                            && (matches!(
                                h.kind,
                                dotaoss_core::ModifierKind::PounceLeash { .. }
                                    | dotaoss_core::ModifierKind::Malefice { .. }
                            ) || matches!(
                                h.effect_id(),
                                dotaoss_proto::EffectId::LVL_PAIN_DEBUFF
                                    | dotaoss_proto::EffectId::BANE_NIGHTMARE
                                    | dotaoss_proto::EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY
                                    | dotaoss_proto::EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
                                    | dotaoss_proto::EffectId::SONG_OF_THE_SIREN
                                    | dotaoss_proto::EffectId::SONG_OF_THE_SIREN_HEALING
                            ) || (reset
                                && (matches!(
                                    h.kind,
                                    dotaoss_core::ModifierKind::EssenceShiftDebuff
                                ) || h.effect_id() == dotaoss_proto::EffectId::ECLIPSE)))
                    });
                if removed > 0 {
                    self.ensure_stats(other);
                }
                if reset && let Some(c) = self.contacts.get_mut(other) {
                    c.0.retain(|k| {
                        !(k.source == entity && k.ability == dotaoss_proto::AbilityId::ECLIPSE)
                    });
                }
            }
        }
    }

    #[inline(never)]
    fn teardown_lingering_missiles(&mut self, entity: Entity, reset: bool) {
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
    }

    #[inline(never)]
    fn teardown_lingering_ground_effects(
        &mut self,
        entity: Entity,
        reset: bool,
        slot: Option<SlotId>,
    ) {
        if !self.gyrocopter.is_idle() {
            self.gyrocopter.afterburner.retain(|s| s.owner != entity);
            self.gyrocopter.side_gunners.retain(|c| c.owner != entity);
            self.gyrocopter
                .shard_rocket_skips
                .retain(|&(o, t)| o != entity && t != entity);
        }
        if !self.razor.storm_surge_cds.is_empty() {
            self.razor.storm_surge_cds.retain(|c| c.owner != entity);
        }
        if !self.sniper.shrapnel_charges.is_empty() {
            self.sniper.shrapnel_charges.retain(|c| c.owner != entity);
        }
        if !self.item_wave_c.is_idle() {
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
        }
        if !self.item_wave_d.ground_distillers.is_empty() {
            self.item_wave_d
                .ground_distillers
                .retain(|d| d.owner != entity);
        }
        if !self.grenade.is_empty() {
            self.teardown_grenades(entity);
        }
        if !self.item_wave_e.is_idle() {
            self.item_wave_e
                .manta_illusions
                .retain(|m| m.owner != entity && m.illusion != entity);
            if let Some(s) = slot {
                self.item_wave_e.aeon_procs.retain(|p| p.slot != s);
            }
        }
        if reset && !self.illusion.is_empty() {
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
    }

    #[inline(never)]
    fn teardown_summons_and_projectiles(&mut self, entity: Entity, reset: bool) {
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
            self.reset_moon_glaives(entity);
            let chains: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&e| self.chain.get(e).is_some_and(|c| c.source == entity))
                .collect();
            for m in chains {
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
                if let Some(at) = self.pos(m) {
                    self.tell_flight_end(m, at, None, dotaoss_proto::FlightEnd::Expired);
                }
                if matches!(p.payload, crate::game::TrackingPayload::Assassinate { .. }) {
                    self.clear_assassinate_mark(p.owner, p.target);
                }
                self.tracking.remove(m);
                self.despawn(m);
            }
        }
    }
}

/// Proof that an entity's world tables were torn down before its allocator slot is freed.
/// Constructed exclusively inside `world.rs` (`World::despawn` and `free_missile_after_teardown`).
pub(crate) struct TornDown(Entity, Option<DeathAttribution>);

impl TornDown {
    pub(crate) const fn into_parts(self) -> (Entity, Option<DeathAttribution>) {
        (self.0, self.1)
    }
}

/// Releases a missile whose only component rows are in these four tables.
pub(in crate::game) fn free_missile_after_teardown(
    missile: Entity,
    entities: &mut EntityAllocator,
    projectile: &mut crate::engine::Table<Projectile>,
    transform: &mut crate::engine::Table<Transform>,
    team: &mut crate::engine::Table<Team>,
    visibility: &mut crate::engine::Table<Visibility>,
) {
    projectile.remove(missile);
    transform.remove(missile);
    team.remove(missile);
    visibility.remove(missile);
    entities.free_after_teardown(TornDown(missile, None));
}

impl World {
    /// Single unified teardown for any body leaving the map (death, Hero Demo reset, seat
    /// removal, or despawn): cancels active actions/auras/swallow/warp, releases catching hooks
    /// and owned marks, and clears every body-ephemeral table declared in `world_tables!`.
    pub(crate) fn detach_body(&mut self, unit: Entity) {
        if self.cheats
            && self.is_primary_hero(unit)
            && let Some(place) = self.transform.get(unit).copied()
        {
            self.demo_last_transform.insert(unit, place);
        }
        self.eject_allies_of(unit);
        self.release_stormbolt_of(unit);
        self.cancel_action(unit);
        self.break_meteor(unit);
        self.rot_goes_out(unit);
        self.carry_fights_on(unit);
        if let Some(warp) = self.warp.remove(unit) {
            self.light_gates(warp.gate);
        }
        self.clear_body_tables(unit);
        if !self.hook.is_empty() {
            let hooks: Vec<Entity> = self
                .hook
                .iter()
                .filter_map(|(entity, hook)| {
                    (self.entities.contains(entity) && hook.caught == Some(unit)).then_some(entity)
                })
                .collect();
            for hook in hooks {
                self.let_go(hook);
            }
        }
        if !self.mark.is_empty() {
            let marks: Vec<Entity> = self
                .mark
                .iter()
                .filter_map(|(entity, mark)| {
                    (self.entities.contains(entity) && mark.owner == unit).then_some(entity)
                })
                .collect();
            for mark in marks {
                self.take_mark(mark);
            }
        }
    }

    /// Takes an entity out of the world, tearing down its combat/body state and clearing its
    /// component tables before releasing its allocator slot. False when the handle named nobody live.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        let attribution = self.death_attribution(entity);
        let attribution = (attribution.team.is_some()
            || attribution.kind.is_some()
            || attribution.owner.is_some()
            || attribution.combat_owner.is_some())
        .then_some(attribution);
        if self.broken(entity) {
            self.remove_broken_auras_from(entity);
        }
        let mut changes = super::systems::restoration::Changes::of(self.modifiers.get(entity));
        if let Some(on_it) = self.modifiers.get(entity) {
            for held in on_it.active() {
                changes.note(held.kind);
            }
        }
        self.visibility.remove(entity);
        self.observer_planters.remove(entity);
        self.watcher_lightings.remove(entity);
        self.applied.remove(entity);
        self.prd.remove(entity);
        let restored = if self.entities.contains(entity) {
            let restored = self.teardown_specialist(entity, TeardownReason::Despawn);
            self.detach_body(entity);
            self.teardown_unit_combat_state(entity, TeardownReason::Despawn);
            restored
        } else {
            self.clear_neutral_items_rt_for(entity, None, false);
            false
        };
        self.clear_all_tables(entity);
        let freed = self
            .entities
            .free_after_teardown(TornDown(entity, attribution));
        self.refresh_restoration(entity, changes);
        if restored {
            self.refresh_sight();
        }
        freed
    }

    pub(super) fn death_attribution(&self, entity: Entity) -> DeathAttribution {
        DeathAttribution {
            team: self.team.get(entity).copied(),
            kind: self.kind.get(entity).copied(),
            owner: self.owner.get(entity).copied(),
            combat_owner: self
                .combat_seat_of(entity)
                .map(|seat| self.seats[seat].slot),
        }
    }

    /// A world with a map's buildings standing and their pools full, under its default rules.
    pub fn on_map(map: &'static dotaoss_core::MapDef) -> World {
        World::on_map_with_rules(map, dotaoss_core::default_rules(map))
    }

    /// A world with a map's buildings standing and explicit match rules.
    pub fn on_map_with_rules(
        map: &'static dotaoss_core::MapDef,
        rules: dotaoss_proto::MatchRules,
    ) -> World {
        World::on_terrain_with_rules(map, crate::game::terrain_of(map), rules)
    }

    /// [`World::on_map`] with a forest and a ground of its own.
    pub fn on_terrain(
        map: &'static dotaoss_core::MapDef,
        terrain: &'static crate::game::MapTerrain,
    ) -> World {
        World::on_terrain_with_rules(map, terrain, dotaoss_core::default_rules(map))
    }

    /// [`World::on_map_with_rules`] with a forest and a ground of its own.
    pub fn on_terrain_with_rules(
        map: &'static dotaoss_core::MapDef,
        terrain: &'static crate::game::MapTerrain,
        rules: dotaoss_proto::MatchRules,
    ) -> World {
        let mut world = World::new();
        world.map = map;
        world.rules = rules;
        world.glyphs = [Glyph::fresh(world.schedule()); 2];
        world.terrain = terrain;
        world.clearance = Box::new(crate::game::Clearance::of_map(map));
        world.tree_clearance = Box::new(world.clearance.terrain_only());
        world.ground = Box::new(crate::game::Ground::of(terrain));
        world.trees = Box::new(Forest::of(map, terrain));
        world.lay_sight_block();
        for (index, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            world.spawn_building(
                dotaoss_core::fountain_of(team),
                team,
                map.fountains[index],
                Place::Fountain,
            );
            if let Some(at) = map.ancients[index] {
                world.spawn_building(dotaoss_core::ancient_of(team), team, at, Place::Ancient);
            }
            let towers = if index == 0 {
                map.radiant_towers
            } else {
                map.dire_towers
            };
            for (lane, tier, pos) in towers {
                world.spawn_building(
                    dotaoss_core::tower_def(*tier),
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
                    &dotaoss_core::BARRACKS_RANGED
                } else {
                    &dotaoss_core::BARRACKS_MELEE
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
                world.spawn_building(&dotaoss_core::FILLER, team, *pos, Place::Filler);
            }
        }
        world.settle();
        world.lay_passability();
        world
    }

    /// Whether heroes walk onto and through a unit, its kind's
    /// [`walkable`](dotaoss_core::KindDef::walkable): neither an obstacle laid on
    /// the ground nor a body.
    pub(crate) fn walked_through(&self, entity: Entity) -> bool {
        self.kind
            .get(entity)
            .is_some_and(|kind| dotaoss_core::kind_def(*kind).walkable)
    }

    /// Lays what stands on the ground afresh: every standing structure but
    /// what is walked through ([`World::walked_through`]) and every tree, at
    /// its collision size. Every walk and lane route is laid again on the
    /// new ground; on ground that did not change, nothing is.
    pub fn lay_passability(&mut self) {
        let mut structures = Vec::new();
        for entity in self.entities.iter() {
            let Some(kind) = self.kind.get(entity).copied() else {
                continue;
            };
            if !dotaoss_core::kind_def(kind).structure
                || !self.alive(entity)
                || self.walked_through(entity)
            {
                continue;
            }
            let (Some(at), Some(hull)) = (self.transform.get(entity), self.hull.get(entity)) else {
                continue;
            };
            structures.push((at.pos, hull.collision));
        }
        let forest_unchanged = self
            .ground_stamp
            .retake(&self.trees)
            .is_some_and(|(rooted, planted)| rooted.is_empty() && planted.is_empty());
        if forest_unchanged && structures == self.laid_structures {
            return;
        }
        self.laid_structures.clone_from(&structures);
        self.tree_clearance.set_circles(structures.clone());
        self.clearance.set_trees(
            self.trees.rooted_standing(),
            self.trees.planted().iter().map(|tree| tree.at),
        );
        self.clearance.set_circles(structures);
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
    pub fn walked_lanes(&mut self) -> &[[Vec<dotaoss_proto::Vec2>; 3]; 2] {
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
        let routes =
            crate::game::lane_routes_on(self.map, &self.rules, &self.clearance, &mut self.planner)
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
            let route = &routes[dotaoss_core::team_index(team)][usize::from(lane.0)];
            let nearest = route
                .iter()
                .enumerate()
                .min_by_key(|(_, spot)| at.distance_squared(**spot))
                .map_or(0, |(step, _)| step);
            march.next = nearest as u16;
        }
        self.lane_routes = Some(Box::new(routes));
    }

    /// Brings which cells stop a sight line in line with the forest as it
    /// now stands: the first time from the terrain up, then only about the
    /// trees that came or went since.
    pub fn lay_sight_block(&mut self) {
        let (ground, walls_of) = (&self.ground, self.terrain);
        let tier_at = |at| ground.tier(at);
        let terrain = self.sight_terrain.get_or_insert_with(|| {
            Box::new(dotaoss_core::SightBlock::of_terrain(
                &tier_at,
                &crate::game::build_fow_walls(walls_of),
            ))
        });
        let trees = &self.trees;
        let planted = || trees.planted().iter().map(|tree| tree.at);
        let Some((changed_rooted, changed_planted)) = self.sight_stamp.retake(trees) else {
            *self.sight_block = terrain.with_trees(&tier_at, trees.rooted_standing(), planted());
            return;
        };
        if changed_rooted.is_empty() && changed_planted.is_empty() {
            return;
        }
        let reach = i64::from(dotaoss_core::rules::units(dotaoss_core::TREE_SIGHT_SHARE_REACH).raw);
        let changed = || changed_rooted.iter().chain(changed_planted);
        let near_change = |at: Vec2| {
            changed().any(|changed| {
                (i64::from(changed.x.raw) - i64::from(at.x.raw)).abs() <= reach
                    && (i64::from(changed.y.raw) - i64::from(at.y.raw)).abs() <= reach
            })
        };
        self.sight_block.relay_trees(
            terrain,
            &tier_at,
            (changed_rooted, changed_planted),
            changed()
                .flat_map(|&at| trees.rooted_near(at, reach))
                .map(|index| trees.spots()[index]),
            planted().filter(|&at| near_change(at)),
        );
    }

    /// Brings stats, pools and who sees what into line with what stands.
    /// Called for a world just built and after anything is put into one.
    /// Pools follow their maxima as [`derive_stats`] moves them.
    pub fn settle(&mut self) {
        let _profile = self.scope(Phase::Settle);
        if self.tick == 0 {
            self.init_one_man_army();
        }
        self.sync_mirrored_inventories();
        self.refresh_stats();
        self.refresh_sight();
        self.note_what_is_shown();
    }

    /// Stops passive income and shares the seat's units with its remaining allies.
    pub fn abandon_seat(&mut self, slot: SlotId) {
        if let Some(seat) = self.seats.iter_mut().find(|seat| seat.slot == slot) {
            seat.abandoned = true;
        }
    }

    /// One tick, or no change after Map2 completes. The phases run in the
    /// order written, and applied stat changes run down last.
    pub fn step(&mut self) -> Vec<crate::game::Event> {
        if self.map2_finished() {
            return Vec::new();
        }
        self.tick_world()
    }

    /// The tick itself, whether or not the match is decided, returning a freshly allocated event Vec.
    pub(crate) fn tick_world(&mut self) -> Vec<crate::game::Event> {
        let mut events = Vec::new();
        self.tick_world_into(&mut events);
        events
    }

    /// The tick itself, appending all tick events into `events` without allocating a fresh buffer.
    pub(crate) fn tick_world_into(&mut self, events: &mut Vec<crate::game::Event>) {
        self.tick += 1;
        self.building_tick_view = true;
        self.tick_ability_grants();
        self.take_up_queues(events);
        // Who acts first within a tick wins every race decided in it: a
        // blow, a step into a gap, a target taken. Slots go to the side
        // spawned first, and in Dota neither side wins by standing, so each
        // tick takes them up or down the slots by a coin.
        self.backwards = self.rng.global(Purpose::TickOrder).below(2) == 1;
        let _profile = self.scope(Phase::Tick);
        self.timed(Phase::Upkeep, |world| world.step_upkeep(events));
        self.timed(Phase::Effects, World::step_effects);
        self.timed(Phase::Stats, World::refresh_stats);
        self.timed(Phase::Targeting, World::tick_targeting);
        self.timed(Phase::Movement, World::step_movement);
        self.resolve_free_pathing_transitions();
        self.tick_rune_disguise();
        self.tick_smoke_disguise();
        self.timed(Phase::Visibility, World::refresh_sight);
        self.step_tracking_phase();
        self.timed(Phase::Actions, |world| world.step_actions(events));
        self.timed(Phase::Damage, |world| world.step_damage(events));
        self.note_what_is_shown();
        self.flush_jumps(events);
        self.note_rune_spawns(events);
        self.tick_applied();
        // What Movement, Actions, Damage and the applied stat changes ran down moved settles
        // before anything shows it: the view reads the stat table as the tick leaves it, and the
        // next tick's own settlement would show a speed, a regeneration or a resistance a tick late.
        self.timed(Phase::Stats, World::refresh_stats);
        self.note_ability_bars();
        #[cfg(test)]
        self.assert_carrier_index();
        #[cfg(test)]
        self.modifiers.assert_payload_accounting();
        self.debug_assert_inherited_upgrades();
        #[cfg(test)]
        self.assert_view_stats_settled();
        self.building_tick_view = false;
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
        self.tick_substitutions();
        self.tick_expiries();
        self.ensure_neutral_offers();
    }

    /// Modifiers, hooks, requiem lines, grenades, the forest, backdoor
    /// protection, auras and Scan.
    fn step_effects(&mut self) {
        self.tick_item_effects();
        self.step_ability_clocks();
        self.tick_modifiers();
        self.step_kit_effects();
        self.tick_owned_effects();
        self.tick_neutral_items_rt();
        self.tick_rune_regeneration();
        self.tick_hooks();
        self.tick_requiem_lines();
        self.tick_shockwaves();
        self.tick_grenades();
        self.tick_ground_waves();
        self.tick_boulders();
        self.tick_area_waves();
        self.tick_ground_zones();
        self.tick_feasts();
        self.tick_forest();
        self.tick_backdoor();
        self.tick_auras();
        self.lift_fountain_invulnerability();
        self.tick_scans();
    }

    /// The tick of the game clock: the tick, moved on by `-startgame`. Every
    /// schedule of the match (waves, camps, the passive gold, the day) runs
    /// on it.
    pub fn clock(&self) -> u32 {
        self.tick.saturating_add(self.clock_shift.game.count())
    }

    /// The match's clock: the horn after its rules' pregame, and what is timed
    /// from it.
    pub fn schedule(&self) -> dotaoss_core::rules::Schedule {
        dotaoss_core::rules::Schedule::of(self.rules.pregame_ticks.count())
    }

    /// Shop geometry for this world's map and active shop range.
    pub fn shop_geometry(&self) -> dotaoss_core::MapShop<'static> {
        dotaoss_core::MapShop::new(self.map, &self.rules)
    }

    /// Permanent team-conditioned base blockers active under this match's rules.
    pub fn active_base_blockers(&self) -> &'static [dotaoss_core::BaseBlockerDef] {
        dotaoss_core::active_base_blockers(self.map, &self.rules)
    }

    /// The time of day now, moved on by the night toggle or active Eclipse temporary night.
    pub fn time_of_day(&self) -> dotaoss_core::TimeOfDay {
        let mut tod = dotaoss_core::time_of_day(
            self.clock().saturating_add(self.clock_shift.day.count()),
            self.schedule(),
        );
        if let Some(override_) = self.time_of_day_override() {
            tod.night = override_ == dotaoss_proto::TimeOfDayOverride::Night;
        }
        tod
    }

    pub(super) fn time_of_day_override(&self) -> Option<dotaoss_proto::TimeOfDayOverride> {
        use dotaoss_proto::TimeOfDayOverride;
        if self.dawnbreaker.forces_day(self.tick) || self.tick < self.phoenix.supernova_day_until {
            Some(TimeOfDayOverride::Day)
        } else if self.tick < self.dark_ascension_until.0 || self.has_eclipse_night() {
            Some(TimeOfDayOverride::Night)
        } else {
            None
        }
    }

    /// Who sees what, from where everything stands.
    pub(super) fn refresh_sight(&mut self) {
        self.expire_fow_viewers();
        let mut sources = std::mem::take(&mut self.sight_sources);
        sources.gather(self);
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
            scroll_sights: &sources.ordinary,
            fow_viewers: &self.fow_viewers,
            extra_true_sights: &sources.detection,
            remnant_sights: &sources.remnants,
            tick: self.tick,
            true_sight_linger: &mut self.true_sight_lingers.0,
            visibility: &mut self.visibility,
            sight: &mut self.sight_scratch,
        });
        self.sight_sources = sources;
        self.credit_true_sight();
        self.credit_viewers();
        self.sight_scratch.pass_shared = self.all_vision;
        if self.all_vision {
            self.share_vision();
        }
    }

    #[cfg(test)]
    pub(crate) fn extra_ordinary_sights_for_test(&self) -> Vec<dotaoss_core::vision::ExtraSight> {
        let mut out: Vec<dotaoss_core::vision::ExtraSight> = self
            .sight_sources
            .ordinary
            .areas
            .iter()
            .map(
                |&(team, at, radius, flying)| dotaoss_core::vision::ExtraSight {
                    team,
                    at,
                    radius,
                    flying,
                },
            )
            .collect();
        for entity in self.entities.iter() {
            let Some(crate::game::Exposure(cells)) = self.exposure.get(entity) else {
                continue;
            };
            for (team, cell) in [Team::Radiant, Team::Dire, Team::Neutral, Team::Demo]
                .into_iter()
                .zip(cells)
            {
                if let Some(cell) = cell.filter(|cell| self.tick <= cell.until) {
                    out.push(dotaoss_core::vision::ExtraSight {
                        team,
                        at: cell.at,
                        radius: dotaoss_core::rules::STRIKE_REVEAL_RADIUS,
                        flying: cell.flying,
                    });
                }
            }
        }
        for viewer in &self.fow_viewers {
            if viewer.until > self.tick && viewer.radius > 0 {
                out.push(dotaoss_core::vision::ExtraSight {
                    team: viewer.side,
                    at: viewer.at,
                    radius: viewer.radius,
                    flying: viewer.flying,
                });
            }
        }
        for &(team, at, radius, _, flying, _, _) in &self.sight_sources.detection {
            if radius > 0 {
                out.push(dotaoss_core::vision::ExtraSight {
                    team,
                    at,
                    radius,
                    flying,
                });
            }
        }
        let night = self.time_of_day().night;
        for dv in &self.death_visions.0 {
            let radius = if night {
                dv.night_radius
            } else {
                dv.day_radius
            };
            if dv.until > self.tick && radius > 0 {
                out.push(dotaoss_core::vision::ExtraSight {
                    team: dv.side,
                    at: dv.at,
                    radius,
                    flying: false,
                });
            }
        }
        out
    }

    /// Notes what each side's views show as the tick ended: the forest
    /// where its eyes reach, and the level of every hero they show, for its
    /// scoreboard. Read only by the views.
    fn note_what_is_shown(&mut self) {
        self.judge_what_moved();
        let lifted = self.fog_lifted();
        let sight = &mut self.sight_scratch;
        let (ground, sight_block) = (&self.ground, &self.sight_block);
        for team in [Team::Radiant, Team::Dire] {
            self.trees.learn(team, |cell| {
                lifted || sight.sees_cell(team, cell, ground, sight_block)
            });
        }
        self.note_sightings();
        self.note_lair_sightings();
        self.note_pool_sightings();
    }

    /// Returns the deterministic visible same-team illusion of `hero` seen by `team`, if any.
    pub(crate) fn visible_illusion_of(&self, team: Team, hero: Entity) -> Option<Entity> {
        self.illusion
            .iter()
            .filter_map(|(entity, illusion)| {
                (illusion.of == hero
                    && self.entities.contains(entity)
                    && self.team.get(entity) == self.team.get(hero)
                    && self.shows_as(entity) == hero
                    && self.shows(team, entity))
                .then_some(entity)
            })
            .min_by_key(|entity| entity.index().0)
    }

    /// Notes on each seat what every side shown its hero now saw of it, for
    /// that side's scoreboard. A visible illusion refreshes `at` and frozen
    /// level without ever reading the fogged hero's live `seat.level` or `seat.xp`.
    fn note_sightings(&mut self) {
        for index in 0..self.seats.len() {
            let Some(unit) = self.seats[index].unit else {
                continue;
            };
            for team in [Team::Radiant, Team::Dire] {
                let Some(side) = dotaoss_core::side_index(team) else {
                    continue;
                };
                if self.shows(team, unit) && !self.mischief_disguises(Some(team), unit) {
                    let seat = &mut self.seats[index];
                    seat.sighted[side] = crate::game::Sighting {
                        level: seat.level,
                        xp: seat.xp,
                        at: Some(self.tick),
                    };
                } else if let Some(illusion) = self.visible_illusion_of(team, unit) {
                    let frozen_level = self.level.get(illusion).map(|level| level.0);
                    let sighted = &mut self.seats[index].sighted[side];
                    if let Some(level) = frozen_level {
                        sighted.level = sighted.level.max(level);
                    }
                    sighted.at = Some(self.tick);
                }
            }
        }
    }

    /// Where everything means to go, the steps taken there, and bodies
    /// eased apart.
    fn step_movement(&mut self) {
        self.landing_hold.clear();
        let mut barrier_starts = std::mem::take(&mut self.barrier_scratch);
        self.disruptor_barrier_starts(&mut barrier_starts);
        let intent = self.scope(Phase::MovementIntent);
        self.tick_jungle();
        self.tick_moon_glaives();
        self.tick_neutral_spells();
        self.march_lanes();
        drop(intent);
        self.walk_bodies();
        self.push_apart_after_walk();
        self.enforce_pounce_leashes();
        self.enforce_arena_of_blood();
        self.enforce_drow_glaciers();
        self.enforce_disruptor_barriers(&barrier_starts);
        self.barrier_scratch = barrier_starts;
        self.tick_spectre();
        self.anchor_supernova_passengers();
        self.constrain_lasso_positions();
        self.constrain_fetch_positions();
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
        let mut orphans = std::mem::take(&mut self.missile_orphans_scratch);
        orphans.clear();
        let mut resolved = std::mem::take(&mut self.missile_resolved_scratch);
        resolved.clear();
        let mut denied_runes = std::mem::take(&mut self.denied_runes_scratch);
        denied_runes.clear();
        missile_system(MissileCx {
            entities: &mut self.entities,
            projectile: &mut self.projectile,
            transform: &mut self.transform,
            team: &mut self.team,
            visibility: &mut self.visibility,
            health: &self.health,
            rune: &self.rune,
            stats: &self.stats,
            kind: &self.kind,
            ground: &self.ground,
            hits: &mut self.hits,
            denied_runes: &mut denied_runes,
            orphans: &mut orphans,
            resolved: &mut resolved,
            distortion_fields: &distortion_fields,
        });
        for flight in resolved.drain(..) {
            self.tell_resolved_attack_flight(
                flight.missile,
                flight.team,
                flight.at,
                flight.target,
                flight.reason,
            );
        }
        for (attacker, rune) in denied_runes.drain(..) {
            self.destroy_rune_by_attack(attacker, rune);
        }
        self.let_loose_orphans(orphans.drain(..));
        self.missile_orphans_scratch = orphans;
        self.missile_resolved_scratch = resolved;
        self.denied_runes_scratch = denied_runes;
        events.append(&mut self.events);
    }

    /// Puts the blows landing this tick in an order drawn afresh.
    ///
    /// They were queued in the order their dealers act, which is slot order,
    /// the side spawned first ahead: whichever blow is felt first takes a
    /// last hit both sides land in the same tick, and in Dota neither side
    /// wins such a race by standing.
    fn shuffle_hits(&mut self) {
        if !self.arc_warden.is_idle() {
            self.screen_attacks_at_magnetic_fields();
        }
        let hits = self.hits.make_contiguous();
        let order = self.rng.hit_order();
        for last in (1..hits.len()).rev() {
            let pick = order.below(u32::try_from(last + 1).unwrap_or(u32::MAX)) as usize;
            hits.swap(last, pick);
        }
    }

    /// What answers to the attacks that missed this tick: Overpower spends its charge on one,
    /// Timbersaw's armor counts it resolved, and Counter Helix counts one that missed Axe.
    /// Blows felt, then what answers to them: drinks and item cooldowns
    /// broken, camps roused, damage credited, events and misses told, the
    /// dead buried, and what their fall told of (a channel it broke off) put
    /// into the tick's events with the rest.
    fn step_damage(&mut self, events: &mut Vec<crate::game::Event>) {
        self.sync_active_heroes();
        if !self.oracle.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::oracle::HERO.kit_mask())
        {
            self.settle_false_promises();
        }
        if !self.kez.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::kez::HERO.kit_mask())
        {
            self.parry_incoming_attacks();
        }
        let mut felt = std::mem::take(&mut self.felt_scratch);
        self.drain_damage_waves_into(&mut felt);
        if !self.dazzle.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::dazzle::HERO.kit_mask())
        {
            self.on_damage_dazzle(&mut felt);
        }
        self.note_hurt(&felt);
        if !self.rubick.curiosity.is_empty() && felt.iter().any(|hit| hit.fatal) {
            self.remember_curiosity_damage();
        }
        self.tell_of(&felt, events);
        self.settle_misses(events);
        let fallen: Vec<(Entity, Option<Entity>)> = felt
            .iter()
            .filter(|blow| blow.fatal)
            .map(|blow| (blow.target, blow.source))
            .collect();
        let slugger_ineligible: Vec<Entity> = if fallen.is_empty() {
            Vec::new()
        } else {
            felt.iter()
                .filter(|blow| {
                    blow.fatal
                        && ((blow.attack
                            && !blow.has_flag(dotaoss_core::DamageFlags::ENCHANT_TOTEM))
                            || matches!(blow.inflictor, Some(Inflictor::Item(_))))
                })
                .map(|blow| blow.target)
                .collect()
        };
        felt.clear();
        self.felt_scratch = felt;
        if !fallen.is_empty() {
            self.avenge(&fallen);
            self.bury_with_slugger_filter(fallen, &slugger_ineligible, events);
        }
        self.landing_hold.clear();
        self.forced_steps.clear();
        events.append(&mut self.events);
    }

    fn drain_damage_waves_into(&mut self, felt: &mut Vec<Landed>) {
        felt.clear();
        let mut wave = std::mem::take(&mut self.wave_scratch);
        for _ in 0..MAX_DAMAGE_WAVES {
            if self.hits.is_empty() && self.landed.is_empty() {
                wave.clear();
                self.wave_scratch = wave;
                return;
            }
            self.feel_hits_into(&mut wave);
            self.react_to_damage_wave(&wave);
            felt.append(&mut wave);
        }
        wave.clear();
        self.wave_scratch = wave;
        if !self.hits.is_empty() {
            debug_assert!(
                false,
                "damage propagation exceeded {MAX_DAMAGE_WAVES} waves"
            );
            self.hits.clear();
        }
    }

    fn react_to_damage_wave(&mut self, felt: &[Landed]) {
        if !self.bane.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::bane::HERO.kit_mask())
        {
            self.react_to_nightmare_hits(felt);
        }
        // What the blows that landed set off (a splash, a poison's first
        // beat) is felt in the same tick.
        if !self.doom_bringer.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::doom_bringer::HERO.kit_mask())
        {
            self.record_lvl_pain_damage(felt);
        }
        self.land_strikes(felt);
        if !self.batrider.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::batrider::HERO.kit_mask())
        {
            self.run_damage_bonus(felt, Self::on_damage_batrider);
        }
        if !self.treant.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::treant::HERO.kit_mask())
        {
            self.on_damage_treant(felt);
        }
        self.return_active_damage(felt);
        self.on_damage_tormentor(felt);
        self.on_damage_static_charge(felt);
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::tidehunter::HERO.kit_mask())
        {
            self.on_damage_kraken_shell(felt);
        }
        if !self.bristleback.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::bristleback::HERO.kit_mask())
        {
            self.on_damage_bristleback(felt);
        }
        self.on_damage_landed_neutral(felt);
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::warlock::HERO.kit_mask())
        {
            self.on_damage_warlock(felt);
        }
        if !self.ringmaster.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::ringmaster::HERO.kit_mask())
        {
            for blow in felt {
                if !blow.removal && !blow.reflected && blow.amount > 0 {
                    self.on_damage_ringmaster(blow.target, blow.source, blow.amount);
                }
            }
        }
        if !self.monkey_king.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::monkey_king::HERO.kit_mask())
        {
            self.on_damage_monkey_king(felt);
        }
        if !self.ancient_apparition.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::ancient_apparition::HERO.kit_mask())
        {
            self.on_damage_ancient_apparition(felt);
        }
        if !self.disruptor.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::disruptor::HERO.kit_mask())
        {
            self.on_damage_disruptor(felt);
        }
        if !self.spectre.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::spectre::HERO.kit_mask())
        {
            self.on_damage_spectre(felt);
        }
        if !self.shadow_demon.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::shadow_demon::HERO.kit_mask())
        {
            self.on_damage_shadow_demon(felt);
        }
        self.react_to_kit_damage(felt);
    }

    fn run_damage_bonus(&mut self, felt: &[Landed], observe: fn(&mut Self, &[Landed])) {
        // Bonus packets can trigger ordinary reactions, such as Blink damage lock
        // and Borrowed Time. They cannot feed another on-damage amplifier.
        let eligible;
        let inputs = if felt.iter().any(|hit| hit.damage_bonus) {
            eligible = felt
                .iter()
                .copied()
                .filter(|hit| !hit.damage_bonus)
                .collect::<Vec<_>>();
            eligible.as_slice()
        } else {
            felt
        };
        if inputs.is_empty() {
            return;
        }
        let first_bonus = self.hits.len();
        observe(self, inputs);
        for hit in self.hits.iter_mut().skip(first_bonus) {
            debug_assert_eq!(hit.category, crate::game::Category::Plain);
            hit.category = crate::game::Category::DamageBonus;
        }
    }

    /// What each kit does about the blows felt this tick, in its fixed order.
    #[inline(never)]
    fn react_to_kit_damage(&mut self, felt: &[Landed]) {
        if !self.weaver.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::weaver::HERO.kit_mask())
        {
            self.on_damage_weaver(felt);
        }
        if !self.treant.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::treant::HERO.kit_mask())
        {
            self.remove_exhausted_living_armor();
        }
        if !self.pangolier.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::pangolier::HERO.kit_mask())
        {
            self.on_damage_pangolier(felt);
        }
        if !self.grimstroke.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::grimstroke::HERO.kit_mask())
        {
            for blow in felt.iter() {
                self.on_damage_grimstroke(blow);
            }
        }
        if !self.elder_titan.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::elder_titan::HERO.kit_mask())
        {
            self.on_damage_elder_titan(felt);
        }
        if !self.largo.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::largo::HERO.kit_mask())
        {
            self.on_damage_largo(felt);
        }
        if !self.bex.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::bex::HERO.kit_mask())
        {
            self.on_damage_bex(felt);
        }
        if !self.oracle.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::oracle::HERO.kit_mask())
        {
            self.on_damage_oracle(felt);
        }
        if !self.wisp.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::wisp::HERO.kit_mask())
        {
            self.on_damage_wisp(felt);
        }
        if !self.visage.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::visage::HERO.kit_mask())
        {
            self.on_damage_visage(felt);
        }
        if !self.invoker.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::invoker::HERO.kit_mask())
        {
            self.on_damage_invoker(felt);
        }
        if !self.kez.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::kez::HERO.kit_mask())
        {
            self.on_damage_kez(felt);
        }
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::viper::HERO.kit_mask())
        {
            self.on_damage_corrosive_skin(felt);
        }
        self.steal_spell_life(felt);
        self.break_on_blows(felt);
        if !self.templar_assassin.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::templar_assassin::HERO.kit_mask())
        {
            for blow in felt.iter().filter(|blow| blow.amount > 0 && !blow.removal) {
                self.reset_inner_peace(blow.target);
            }
        }
        if !self.slark.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::slark::HERO.kit_mask())
        {
            self.on_neutral_damage_slark(felt);
        }
        self.damp_rune_regeneration(felt);
        self.rouse_camps(felt);
        self.owe_backdoor(felt);
        self.credit_damage(felt);
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::death_prophet::HERO.kit_mask())
        {
            self.record_exorcism_damage(felt);
        }
        self.note_thunderhide_damage(felt);
        if !self.gyrocopter.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::gyrocopter::HERO.kit_mask())
        {
            self.on_damage_gyrocopter(felt);
        }
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::skywrath_mage::HERO.kit_mask())
        {
            self.on_damage_skywrath_mage(felt);
        }
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::wraith_king::HERO.kit_mask())
        {
            self.on_damage_wraith_king(felt);
        }
        if !self.juggernaut.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::juggernaut::HERO.kit_mask())
        {
            self.on_damage_juggernaut(felt);
        }
        if !self.shadow_shaman.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::shadow_shaman::HERO.kit_mask())
        {
            self.on_damage_shadow_shaman(felt);
        }
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::undying::HERO.kit_mask())
        {
            self.on_damage_undying_bite(felt);
        }
        self.apply_dominate_damage_cooldown(felt);
        if !self.wave5a.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::ogre_magi::HERO.kit_mask())
        {
            self.on_damage_ogre_magi(felt);
        }
        if !self.abaddon.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::abaddon::HERO.kit_mask())
        {
            self.on_damage_abaddon(felt);
        }
        if !self.lina.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::lina::HERO.kit_mask())
        {
            self.on_damage_lina(felt);
        }
        if !self.jakiro.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::jakiro::HERO.kit_mask())
        {
            self.run_damage_bonus(felt, Self::on_damage_jakiro);
        }
        if !self.primal_beast.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::primal_beast::HERO.kit_mask())
        {
            self.on_damage_primal_beast(felt);
        }
        if !self.nyx.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::nyx_assassin::HERO.kit_mask())
        {
            self.on_damage_nyx_assassin(felt);
        }
        if !self.hoodwink.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::hoodwink::HERO.kit_mask())
        {
            self.on_damage_hoodwink(felt);
        }
        if !self.kunkka.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::kunkka::HERO.kit_mask())
        {
            self.on_damage_kunkka(felt);
        }
        if !self.pugna.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::pugna::HERO.kit_mask())
        {
            self.on_damage_pugna(felt);
        }
        if !self.faceless_void.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::faceless_void::HERO.kit_mask())
        {
            self.on_damage_faceless_void(felt);
        }
        if !self.bane.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::bane::HERO.kit_mask())
        {
            self.on_damage_bane(felt);
        }
        if !self.chen.is_idle()
            || self
                .active_heroes
                .may_have(dotaoss_core::heroes::chen::HERO.kit_mask())
        {
            self.on_damage_chen_recall(felt);
        }
        self.on_damage_specialists(felt);
    }

    /// Answers the attacks that missed this tick.
    fn settle_misses(&mut self, events: &mut Vec<crate::game::Event>) {
        if self.missed.is_empty() {
            return;
        }
        let mut missed = std::mem::take(&mut self.missed_scratch);
        missed.clear();
        missed.extend(self.missed.drain(..));
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::ursa::HERO.kit_mask())
        {
            self.on_attack_missed_ursa(&missed);
        }
        let check_shredder = self
            .active_heroes
            .may_have(dotaoss_core::heroes::shredder::HERO.kit_mask());
        let check_axe = self
            .active_heroes
            .may_have(dotaoss_core::heroes::axe::HERO.kit_mask());
        if check_shredder || check_axe {
            for miss in &missed {
                if let Some(attacker) = miss.source {
                    if check_shredder {
                        self.on_attack_resolved_shredder(attacker, miss.target);
                    }
                    if check_axe {
                        self.on_attacked_counter_helix(attacker, miss.target);
                    }
                }
            }
        }
        self.tell_of_misses(&missed, events);
        missed.clear();
        self.missed_scratch = missed;
    }

    /// Puts the waiting blows in an order drawn afresh and takes them off
    /// the health they land on; answers the ones that were felt.
    fn feel_hits_into(&mut self, felt: &mut Vec<Landed>) {
        self.prepare_hits();
        self.shuffle_hits();
        let (orphans, triggers) = self.settle_hit_queue(None);
        felt.clear();
        felt.extend(self.landed.drain(..));
        for blow in felt.iter().filter(|blow| blow.amount > 0) {
            self.refresh_shallow_grave_amp(blow.target);
        }
        self.apply_hit_triggers(triggers);
        self.feel_secondary_hits(felt);
        self.let_loose_orphans(orphans);
        for blow in felt.iter().filter(|blow| blow.tidebringer) {
            self.on_attack_landed_kunkka(blow);
        }
    }

    /// What changes the waiting blows before they are felt: Mistwoods Wayfarer's filter and the
    /// outgoing amplifications decided by the dealer's state.
    fn prepare_hits(&mut self) {
        self.filter_mistwoods_wayfarer_hits();
        if self
            .active_heroes
            .may_have(dotaoss_core::heroes::silencer::HERO.kit_mask())
        {
            self.amplify_silenced_damage();
        }
        self.amplify_partisans_brand();
    }

    /// Lands what the wave's blows set off at once (a shield's burst once a blow breaks it, a
    /// reflection) in the same wave, before anything answers to the wave: Brain Sap heals Bane
    /// after the Aphotic Shield it broke has burst on him (Dota 7.42a, build 6997). What those
    /// set off in turn lands too, down to [`MAX_SECONDARY_DEPTH`]; anything deeper waits for the
    /// next wave.
    fn feel_secondary_hits(&mut self, felt: &mut Vec<Landed>) {
        for _ in 0..MAX_SECONDARY_DEPTH {
            if self.hits.is_empty() {
                return;
            }
            self.prepare_hits();
            let mut secondary = std::mem::take(&mut self.hits);
            let (orphans, triggers) = self.settle_hit_queue(Some(&mut secondary));
            debug_assert!(secondary.is_empty(), "the hitting system drains its queue");
            let start = felt.len();
            felt.extend(self.landed.drain(..));
            for landed in &felt[start..] {
                if landed.amount > 0 {
                    self.refresh_shallow_grave_amp(landed.target);
                }
            }
            self.apply_hit_triggers(triggers);
            self.let_loose_orphans(orphans);
        }
    }
    pub(super) fn apply_hit_triggers(&mut self, triggers: Vec<HitTrigger>) {
        for trigger in triggers {
            match trigger {
                HitTrigger::Ability(activation) => {
                    self.tell_ability_triggered(activation.unit, activation.ability);
                }
                HitTrigger::AeonDisk(hero) => self.trigger_aeon_disk(hero),
                HitTrigger::FowlPlay(hero) => self.trigger_fowl_play(hero),
                HitTrigger::SpentBubble(unit) => {
                    self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |held| {
                        matches!(held.kind, dotaoss_core::ModifierKind::Spell { ability, amount: 0, .. }
                            if crate::game::is_bubble(ability))
                    });
                }
                HitTrigger::BorrowedTime(hero) => self.trigger_borrowed_time_dispel(hero),
                HitTrigger::BorrowedTimeHeal(hero, amount) => {
                    self.apply_borrowed_time_heal(hero, amount)
                }
                HitTrigger::Carapace(trigger) => self.trigger_spiked_carapace(trigger),
                HitTrigger::Objurgation(hero) => {
                    self.complete_objurgation_scepter_triggers(&[hero])
                }
                HitTrigger::FireShield {
                    target,
                    caster,
                    attacker,
                } => self.launch_fire_shield_retaliation(target, caster, attacker),
                HitTrigger::BarrierAbsorbed {
                    target,
                    effect,
                    absorbed,
                    reflected,
                    depleted,
                } => {
                    self.on_barrier_absorbed(target, effect, absorbed, reflected);
                    if depleted {
                        self.consume_depleted_kit_barriers(target);
                    }
                }
                HitTrigger::ItemProc {
                    item,
                    carrier,
                    target,
                } => self.tell_item_proc(item, carrier, target),
            }
        }
    }

    fn amplify_silenced_damage(&mut self) {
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
                    amt = (i64::from(amt) * i64::from(dotaoss_core::rules::NOMINAL_BP + amp_bp)
                        / i64::from(dotaoss_core::rules::NOMINAL_BP))
                    .clamp(0, i64::from(i32::MAX)) as i32;
                }
                let red_bp = self.brain_drain_damage_bp(hit.target);
                if red_bp > 0 && self.foes(src, hit.target) && self.silenced(src) {
                    amt = (i64::from(amt)
                        * i64::from((dotaoss_core::rules::NOMINAL_BP - red_bp).max(0))
                        / i64::from(dotaoss_core::rules::NOMINAL_BP))
                    .clamp(0, i64::from(i32::MAX)) as i32;
                }
            }
            self.hits[i].amount = amt;
        }
    }
}

pub(super) fn settle_summon_stats(
    summons: &crate::game::TimedSummons,
    only: Option<&[Entity]>,
    stats: &mut Table<Stats>,
) {
    debug_assert!(only.is_none_or(|entities| entities.is_sorted()));
    for summon in &summons.0 {
        if summon.fixed_hits.is_none_or(|hits| hits == 0)
            || only.is_some_and(|entities| entities.binary_search(&summon.entity).is_err())
        {
            continue;
        }
        let range = (summon.ability == dotaoss_proto::AbilityId::SKELETON_WALK)
            .then(|| stats.get(summon.owner).map(|stat| stat.attack_range))
            .flatten();
        if let Some(stat) = stats.get_mut_untracked(summon.entity) {
            if stat.hit_count.is_none() {
                stat.hit_count = Some(dotaoss_core::HitCount::pips(false));
            }
            stat.hp_regen = Fixed::ZERO;
            if let Some(range) = range {
                stat.attack_range = range;
                stat.acquisition = range;
            }
        }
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

const _: () = assert!(std::mem::size_of::<World>() <= 5632);

impl_lazy_default!(
    crate::game::SpecialistState,
    crate::game::MoonGlaiveState,
    crate::game::OwnedEffectRuntime,
    crate::game::ScanBook,
    crate::game::NeutralCraftingWorld,
    crate::game::WitchDoctorState,
    crate::game::ItemWaveCState,
    crate::game::ItemWaveDState,
    crate::game::ItemWaveEState,
    crate::game::SniperState,
    crate::game::TidehunterState,
    crate::game::ViperState,
    crate::game::DeathProphetState,
    crate::game::RikiState,
    crate::game::SlarkState,
    crate::game::GyrocopterState,
    crate::game::RazorState,
    crate::game::CrystalMaidenState,
    crate::game::NeutralItemsState,
    crate::game::ShadowShamanState,
    crate::game::MarsState,
    crate::game::TuskState,
    crate::game::SnapfireState,
    crate::game::DawnbreakerState,
    crate::game::PrimalBeastState,
    crate::game::DarkSeerState,
    crate::game::HuskarState,
    crate::game::MedusaState,
    crate::game::CentaurState,
    crate::game::BloodseekerState,
    crate::game::SlardarState,
    crate::game::LeshracState,
    crate::game::BristlebackState,
    crate::game::DraftedKits,
    crate::game::NagaSirenState,
    crate::game::DazzleState,
    crate::game::EarthSpiritState,
    crate::game::LoneDruidState,
    crate::game::VisageState,
    crate::game::InvokerState,
    crate::game::KezState,
    crate::game::JuggernautState,
    crate::game::MorphlingState,
    crate::game::RubickState,
    crate::game::ArcWardenState,
    crate::game::ChenState,
    crate::game::BrewmasterState,
    crate::game::MeepoState,
    crate::game::BeastmasterState,
    crate::game::BroodmotherState,
    crate::game::TechiesState,
    crate::game::TinkerState,
    crate::game::KotlState,
    crate::game::ElderTitanState,
    crate::game::RingmasterState,
    crate::game::LargoState,
    crate::game::BexState,
    crate::game::OracleState,
    crate::game::WispState,
    crate::game::Wave5aState,
    crate::game::VenomancerState,
    crate::game::BountyHunterState,
    crate::game::AbaddonState,
    crate::game::DrowRangerState,
    crate::game::LinaState,
    crate::game::OmniknightState,
    crate::game::JakiroState,
    crate::game::MuertaState,
    crate::game::AlchemistState,
    crate::game::WindrunnerState,
    crate::game::LifeStealerState,
    crate::game::MagnataurState,
    crate::game::NyxAssassinState,
    crate::game::AncientApparitionState,
    crate::game::DisruptorState,
    crate::game::TinyState,
    crate::game::HoodwinkState,
    crate::game::KunkkaState,
    crate::game::SandKingState,
    crate::game::PugnaState,
    crate::game::DarkWillowState,
    crate::game::StormSpiritState,
    crate::game::DoomBringerState,
    crate::game::MiranaState,
    crate::game::EnigmaState,
    crate::game::ShredderState,
    crate::game::ObsidianDestroyerState,
    crate::game::WinterWyvernState,
    crate::game::WeaverState,
    crate::game::ShadowDemonState,
    crate::game::FacelessVoidState,
    crate::game::FurionState,
    crate::game::ClinkzState,
    crate::game::RattletrapState,
    crate::game::BaneState,
    crate::game::SpectreState,
    crate::game::TemplarAssassinState,
    crate::game::PuckState,
    crate::game::BatriderState,
    crate::game::TreantState,
    crate::game::EnchantressState,
    crate::game::UnderlordState,
    crate::game::EmberSpiritState,
    crate::game::VoidSpiritState,
    crate::game::PhoenixState,
    crate::game::PangolierState,
    crate::game::MarciState,
    crate::game::GrimstrokeState,
    crate::game::MonkeyKingState,
    crate::game::PhantomAssassinState,
    crate::game::TrollWarlordState,
    crate::game::PhantomLancerState,
    crate::game::TerrorbladeState,
    crate::game::TormentorState,
    crate::game::dirty_stats::DirtyStats,
    crate::game::SightSources,
    crate::game::SmokeScratch,
    crate::game::Candidates,
    crate::game::AuraScratch,
    crate::game::Spots<Entity>,
    crate::game::LocalScratch,
);

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn hot_struct_size_ceilings() {
        assert!(
            std::mem::size_of::<World>() <= 6144,
            "World = {} B",
            std::mem::size_of::<World>()
        );
        assert!(
            std::mem::size_of::<Table<u8>>() <= 40,
            "Table = {} B",
            std::mem::size_of::<Table<u8>>()
        );
        assert!(
            std::mem::size_of::<crate::game::MatchRng>() <= 48,
            "MatchRng = {} B",
            std::mem::size_of::<crate::game::MatchRng>()
        );
        assert!(
            std::mem::size_of::<crate::game::Planner>() <= 40,
            "Planner = {} B",
            std::mem::size_of::<crate::game::Planner>()
        );
        assert!(
            std::mem::size_of::<crate::game::PrdBank>() <= 48,
            "PrdBank = {} B",
            std::mem::size_of::<crate::game::PrdBank>()
        );
        assert!(
            std::mem::size_of::<Modifier>() <= 56,
            "Modifier = {} B",
            std::mem::size_of::<Modifier>()
        );
        assert!(
            std::mem::size_of::<dotaoss_core::ModifierKind>() <= 24,
            "ModifierKind = {} B",
            std::mem::size_of::<dotaoss_core::ModifierKind>()
        );
        assert!(
            std::mem::size_of::<dotaoss_proto::ServerMsg>() <= 72,
            "ServerMsg = {} B",
            std::mem::size_of::<dotaoss_proto::ServerMsg>()
        );
        assert!(
            std::mem::size_of::<dotaoss_proto::ReplayRecord>() <= 72,
            "ReplayRecord = {} B",
            std::mem::size_of::<dotaoss_proto::ReplayRecord>()
        );
        assert!(
            std::mem::size_of::<dotaoss_proto::Order>() <= 24,
            "Order = {} B",
            std::mem::size_of::<dotaoss_proto::Order>()
        );
    }

    #[test]
    fn lazy_box_empty_hash_matches_default_for_all_world_states() {
        fn check<T: crate::engine::LazyDefault + StateHash>() {
            let mut empty_fnv = crate::engine::Fnv::new();
            LazyBox::<T>::new().state_hash(&mut empty_fnv);
            let mut default_fnv = crate::engine::Fnv::new();
            T::default().state_hash(&mut default_fnv);
            assert_eq!(
                empty_fnv.done(),
                default_fnv.done(),
                "LazyBox::<{}>::new() hash must equal Default::default() hash",
                std::any::type_name::<T>()
            );
        }
        check::<crate::game::SpecialistState>();
        check::<crate::game::MoonGlaiveState>();
        check::<crate::game::OwnedEffectRuntime>();
        check::<crate::game::ScanBook>();
        check::<crate::game::NeutralCraftingWorld>();
        check::<crate::game::WitchDoctorState>();
        check::<crate::game::ItemWaveCState>();
        check::<crate::game::ItemWaveDState>();
        check::<crate::game::ItemWaveEState>();
        check::<crate::game::SniperState>();
        check::<crate::game::TidehunterState>();
        check::<crate::game::ViperState>();
        check::<crate::game::DeathProphetState>();
        check::<crate::game::RikiState>();
        check::<crate::game::SlarkState>();
        check::<crate::game::GyrocopterState>();
        check::<crate::game::RazorState>();
        check::<crate::game::CrystalMaidenState>();
        check::<crate::game::NeutralItemsState>();
        check::<crate::game::ShadowShamanState>();
        check::<crate::game::MarsState>();
        check::<crate::game::TuskState>();
        check::<crate::game::SnapfireState>();
        check::<crate::game::DawnbreakerState>();
        check::<crate::game::PrimalBeastState>();
        check::<crate::game::DarkSeerState>();
        check::<crate::game::HuskarState>();
        check::<crate::game::MedusaState>();
        check::<crate::game::CentaurState>();
        check::<crate::game::BloodseekerState>();
        check::<crate::game::SlardarState>();
        check::<crate::game::LeshracState>();
        check::<crate::game::BristlebackState>();
        check::<crate::game::DraftedKits>();
        check::<crate::game::NagaSirenState>();
        check::<crate::game::DazzleState>();
        check::<crate::game::EarthSpiritState>();
        check::<crate::game::LoneDruidState>();
        check::<crate::game::VisageState>();
        check::<crate::game::InvokerState>();
        check::<crate::game::KezState>();
        check::<crate::game::JuggernautState>();
        check::<crate::game::MorphlingState>();
        check::<crate::game::RubickState>();
        check::<crate::game::ArcWardenState>();
        check::<crate::game::ChenState>();
        check::<crate::game::BrewmasterState>();
        check::<crate::game::MeepoState>();
        check::<crate::game::BeastmasterState>();
        check::<crate::game::BroodmotherState>();
        check::<crate::game::TechiesState>();
        check::<crate::game::TinkerState>();
        check::<crate::game::KotlState>();
        check::<crate::game::ElderTitanState>();
        check::<crate::game::RingmasterState>();
        check::<crate::game::LargoState>();
        check::<crate::game::BexState>();
        check::<crate::game::OracleState>();
        check::<crate::game::WispState>();
        check::<crate::game::Wave5aState>();
        check::<crate::game::VenomancerState>();
        check::<crate::game::BountyHunterState>();
        check::<crate::game::AbaddonState>();
        check::<crate::game::DrowRangerState>();
        check::<crate::game::LinaState>();
        check::<crate::game::OmniknightState>();
        check::<crate::game::JakiroState>();
        check::<crate::game::MuertaState>();
        check::<crate::game::AlchemistState>();
        check::<crate::game::WindrunnerState>();
        check::<crate::game::LifeStealerState>();
        check::<crate::game::MagnataurState>();
        check::<crate::game::NyxAssassinState>();
        check::<crate::game::AncientApparitionState>();
        check::<crate::game::DisruptorState>();
        check::<crate::game::TinyState>();
        check::<crate::game::HoodwinkState>();
        check::<crate::game::KunkkaState>();
        check::<crate::game::SandKingState>();
        check::<crate::game::PugnaState>();
        check::<crate::game::DarkWillowState>();
        check::<crate::game::StormSpiritState>();
        check::<crate::game::DoomBringerState>();
        check::<crate::game::MiranaState>();
        check::<crate::game::EnigmaState>();
        check::<crate::game::ShredderState>();
        check::<crate::game::ObsidianDestroyerState>();
        check::<crate::game::WinterWyvernState>();
        check::<crate::game::WeaverState>();
        check::<crate::game::ShadowDemonState>();
        check::<crate::game::FacelessVoidState>();
        check::<crate::game::FurionState>();
        check::<crate::game::ClinkzState>();
        check::<crate::game::RattletrapState>();
        check::<crate::game::BaneState>();
        check::<crate::game::SpectreState>();
        check::<crate::game::TemplarAssassinState>();
        check::<crate::game::PuckState>();
        check::<crate::game::BatriderState>();
        check::<crate::game::TreantState>();
        check::<crate::game::EnchantressState>();
        check::<crate::game::UnderlordState>();
        check::<crate::game::EmberSpiritState>();
        check::<crate::game::VoidSpiritState>();
        check::<crate::game::PhoenixState>();
        check::<crate::game::PangolierState>();
        check::<crate::game::MarciState>();
        check::<crate::game::GrimstrokeState>();
        check::<crate::game::MonkeyKingState>();
        check::<crate::game::PhantomAssassinState>();
        check::<crate::game::TrollWarlordState>();
        check::<crate::game::PhantomLancerState>();
        check::<crate::game::TerrorbladeState>();
        check::<crate::game::TormentorState>();
    }
}
