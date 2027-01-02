//! The world: one table per component, and the order a tick runs in.

pub use crate::engine::TeardownReason;
use crate::engine::{SparseTable, Specimen, StateHash, Table};
use std::collections::VecDeque;

use dotaoss_core::{Damage, rules};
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

/// Whether a hero has work in this match: its runtime state is not idle, or someone may hold its kit.
/// `state of hero` is a hero whose state goes by another name, and `_ of hero` one that keeps none.
#[macro_export]
macro_rules! in_play {
    ($world:ident, _ of $hero:ident) => {
        $world
            .active_heroes
            .may_have(dotaoss_core::heroes::$hero::HERO.kit_mask())
    };
    ($world:ident, $state:ident of $hero:ident) => {
        !$world.$state.is_idle() || in_play!($world, _ of $hero)
    };
    ($world:ident, $hero:ident) => {
        in_play!($world, $hero of $hero)
    };
}

/// Runs each hero's part of the work, in the order written, where the hero is [`in_play!`].
#[macro_export]
macro_rules! for_heroes {
    ($world:ident; $($state:tt $(of $hero:ident)? => $run:ident($($given:expr),*);)*) => {
        $(if in_play!($world, $state $(of $hero)?) {
            $world.$run($($given),*);
        })*
    };
}

#[derive(Clone, Copy, Default, Specimen)]
pub struct HeroStartCursor(pub [u8; 2]);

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
pub struct AncientFall {
    pub first: Option<(u32, Team)>,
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

/// Internal cheat-driven clock offsets (game clock and day/night clock), preserving exact
/// `StateHash` layout after `dotaoss_proto::ClockShift` was replaced by `MatchClock` on the wire.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct ClockShift {
    pub game: dotaoss_proto::Ticks,
    pub day: dotaoss_proto::Ticks,
}

/// Projection-only action-begin tracking (stored in `World` scratch; never hashed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionStamp {
    pub kind: u8,
    pub id: u16,
    pub phase_ord: u8,
    pub progress: u32,
    pub began: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0xA2)]
pub struct DemoSettings {
    pub towers_disabled: bool,
    pub regen_disabled: bool,
    pub xp_disabled: bool,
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
        pub specialist: @lazy crate::game::SpecialistState;
        pub moon_glaives: @lazy crate::game::MoonGlaiveState;
        /// Active Lunar Orbits and Eclipses.
        pub luna: @lazy crate::game::LunaState;
        /// Ticks since the match began.
        pub tick: u32 = 0;
        /// Active effect entities, contributing no bytes to the fingerprint when idle.
        pub owned_effects: @lazy crate::game::OwnedEffectRuntime;
        /// A place per player.
        pub seats: Vec<Seat> = Vec::new();
        /// Next unnumbered player start to use on each side, in entity order.
        pub next_hero_start: HeroStartCursor = HeroStartCursor::default();
        /// What each side's shop has left of every item sold from a limited
        /// stock, by side, then in catalog order.
        pub shop_stock: Vec<crate::game::ShopStock> = crate::game::fresh_stock(dotaoss_core::Catalogue::FULL);
        /// The items the match plays with: none past it is sold, given or held.
        pub catalogue: dotaoss_core::Catalogue = dotaoss_core::Catalogue::FULL;
        /// The completed result; `Team::Neutral` denotes a draw.
        pub winner: Option<Team> = None;
        /// The first Ancient destroyed on its tick, across separate damage batches.
        pub ancient_fall: AncientFall = AncientFall::default();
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
        pub demo_settings: DemoSettings = DemoSettings::default();
        /// How far cheats moved the game clock and the time of day ahead of the
        /// tick (`-startgame`, the night toggle).
        pub clock_shift: ClockShift = ClockShift::default();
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
        pub scans: @lazy crate::game::ScanBook;
        /// Neutral item crafting toggle and per-seat Madstone/offer state. Disabled by default,
        /// contributing zero bytes to the world fingerprint when off.
        pub neutral_crafting: @lazy crate::game::NeutralCraftingWorld;
        /// Optional per-match rule overrides (death cap and fixed hero respawn duration).
        /// Absent by default, contributing zero bytes to the world fingerprint when unset.
        pub rule_overrides: RuleOverrides = RuleOverrides::default();
        /// Active Witch Doctor Death Wards and delayed Paralyzing Cask bounces.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub witch_doctor: @lazy crate::game::WitchDoctorState;
        /// Passive attack-proc internal cooldown waits (e.g. Maelstrom / Mjollnir).
        /// Empty by default, contributing zero bytes to the world fingerprint when unused.
        pub item_proc_waits: @lazy crate::game::ItemProcWaitState;
        /// Gem scan viewers and stealth/disjoint hidden entity tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unused.
        pub item_detection: @lazy crate::game::ItemDetectionState;
        /// Flight/tree-walk landing caps and unit-targeted grapple pulls.
        /// Empty by default, contributing zero bytes to the world fingerprint when unused.
        pub motion_assist: @lazy crate::game::MotionAssistState;
        /// Last seen cast targets, active cast instances, and reflected-copy execution stack.
        /// Empty by default, contributing zero bytes to the world fingerprint when unused.
        pub cast_tracking: @lazy crate::game::CastTrackingState;
        /// Fractional temporary-mana spend ledger.
        /// Empty by default, contributing zero bytes to the world fingerprint when unused.
        pub temp_mana: @lazy crate::game::TempManaState;
        /// Dust of Appearance and Smoke of Deceit ground clouds.
        /// Empty by default, contributing zero bytes to the world fingerprint when unused.
        pub item_zones: @lazy crate::game::ItemZonesState;
        /// Essence Distiller ground soul bottles.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub soul_bottles: @lazy crate::game::SoulBottleState;
        /// Manta Style pending splits and illusions.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub manta: @lazy crate::game::MantaState;
        /// Active Meteor Hammer / Starforge channels.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub meteor_channels: @lazy crate::game::MeteorChannelState;
        /// Aeon Disk proc counts, Mjollnir Static Charge draws, and Echo Strike / Phylactery cooldowns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub item_proc_counters: @lazy crate::game::ItemProcCounterState;
        /// Active Sniper Shrapnel zones, charges, and Assassinate kill tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub sniper: @lazy crate::game::SniperState;
        /// Active Tidehunter Dead in the Water anchors, Leviathan's Catch fish, and level tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tidehunter: @lazy crate::game::TidehunterState;
        /// Active Viper Nethertoxin projectiles/pools, Nose Dive flights, and Scepter ramp.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub viper: @lazy crate::game::ViperState;
        /// Active Death Prophet effects and the shared ability charge slots.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub death_prophet: @lazy crate::game::DeathProphetState;
        pub riki: @lazy crate::game::RikiState;
        /// Active Slark Depth Shroud clouds, Barracuda timers, and Scepter Pounce charges.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub slark: @lazy crate::game::SlarkState;
        /// Active Gyrocopter Homing Missiles, Call Down strikes, Afterburner stacks, and Side Gunner clocks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub gyrocopter: @lazy crate::game::GyrocopterState;
        /// Active Razor Plasma Field rings, Static Links, and Storm Surge internal cooldowns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub razor: @lazy crate::game::RazorState;
        pub crystal_maiden: @lazy crate::game::CrystalMaidenState;
        /// Active neutral artifact runtime state (zones, barriers, procs, broken regalia).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub neutral_items_rt: @lazy crate::game::NeutralItemsState;
        /// Recent non-fountain teleport starts for the 25s / 1100u multi-TP channel penalty.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub recent_teleports: crate::game::RecentTeleports = crate::game::RecentTeleports::default();
        /// Victims shared between the waves of one volley.
        pub wave_hit_sets: crate::game::WaveHitSets = crate::game::WaveHitSets::default();
        /// Active tracked hero timed summons/wards (FIFO owner caps, hit-count health, ResetHero).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub timed_summons: crate::game::TimedSummons = crate::game::TimedSummons::default();
        /// Active Shadow Shaman Shackles channels and Urnaconda flights.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub shadow_shaman: @lazy crate::game::ShadowShamanState;
        /// Active Mars Spear of Mars projectiles and Arena of Blood walls.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub mars: @lazy crate::game::MarsState;
        /// Active Tusk Ice Shards flights, Snowballs, and Tag Team auras.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tusk: @lazy crate::game::TuskState;
        /// Active Snapfire Firesnap Cookie hops, Lil' Shredder counters, Gobble Up bellies, and magma globs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub snapfire: @lazy crate::game::SnapfireState;
        /// Active Dawnbreaker Starbreaker combos, Celestial Hammers, and Solar Guardian flights.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dawnbreaker: @lazy crate::game::DawnbreakerState;
        /// Active Primal Beast Onslaughts, Tramples, Uproar waves, Rock Throws, and Pulverizes.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub primal_beast: @lazy crate::game::PrimalBeastState;
        /// Active Dark Seer Vacuum pulls, Surge Shard trails, Normal Punch trackers, and Walls of Replica.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dark_seer: @lazy crate::game::DarkSeerState;
        /// Active Huskar Burning Spear stacks, Shard cleanses, and Life Break leaps.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub huskar: @lazy crate::game::HuskarState;
        /// Active Medusa Mystic Snakes, Gorgon's Grasp rings, and Stone Gaze trackers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub medusa: @lazy crate::game::MedusaState;
        /// Active Centaur Warrunner Hoof Stomp wind-ups, Stampedes, and cart passengers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub centaur: @lazy crate::game::CentaurState;
        /// Active Bloodseeker Blood Rites, Rupture trackers, and Thirst lingers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bloodseeker: @lazy crate::game::BloodseekerState;
        /// Active Slardar Water Puddles, Corrosive Haze trails, and Guardian Sprint bursts.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub slardar: @lazy crate::game::SlardarState;
        /// Active Leshrac Split Earth pulses, Diabolic Edict salvos, Lightning Storm chains, and Pulse Novas.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub leshrac: @lazy crate::game::LeshracState;
        /// Active Bristleback rear-damage counters, Scepter Quill Spray barrages, and Shard Hairballs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bristleback: @lazy crate::game::BristlebackState;
        /// Per-seat drafted ability kits for Ability Draft matches.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub drafted_kits: @lazy crate::game::DraftedKits;
        /// Active Naga Siren splits, illusions, Rip Tide counters, Songs, and nets.
        /// Empty by default (zero bytes in StateHash).
        pub naga_siren: @lazy crate::game::NagaSirenState;
        /// Dazzles in Nothl Projection: each one's soul, his body and how they move to each other.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dazzle: @lazy crate::game::DazzleState;
        /// Active Earth Spirit Stone Remnants, kicks, rolls, pulls, and petrifications.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub earth_spirit: @lazy crate::game::EarthSpiritState;
        /// Spirit Bear identities and bags, Entangle stacks and True Form runs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub lone_druid: @lazy crate::game::LoneDruidState;
        /// Active Visage Soul Assumption charges, Cloak recoveries, and pending Stone Forms.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub visage: @lazy crate::game::VisageState;
        /// Active Invoker orbs, delayed blasts, fronts, Ice Walls, landings and Cold Snaps.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub invoker: @lazy crate::game::InvokerState;
        /// Active Kez Echo Slash echoes, Grappling Claw pulls, bleeds, Raptor Dances and veil marks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub kez: @lazy crate::game::KezState;
        /// Hero-relative Bladeform clocks for Juggernaut.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub juggernaut: @lazy crate::game::JuggernautState;
        /// Active Morphling Waveforms, Adaptive Strikes, shifted attributes and Morph forms.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub morphling: @lazy crate::game::MorphlingState;
        /// Active Telekinesis lifts, Fade Bolts, Spell Steal flights, last stealable spells and
        /// Curiosity charges. Empty by default, contributing zero bytes to the world fingerprint.
        pub rubick: @lazy crate::game::RubickState;
        /// Active Arc Warden Flux burns, Magnetic Fields, Spark Wraiths, Tempest Doubles and Runic
        /// Infusion stacks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub arc_warden: @lazy crate::game::ArcWardenState;
        /// Chen's delayed recalls, Anointed Zealots, and Scepter Hand of God channels.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub chen: @lazy crate::game::ChenState;
        /// Brewmaster's stances, Liquid Courage windows, barrels in flight, and pending splits.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub brewmaster: @lazy crate::game::BrewmasterState;
        /// Meepo's Earthbind nets in flight.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub meepo: @lazy crate::game::MeepoState;
        /// Active Beastmaster Wild Axes flights, Raptor clocks, and Thunderhide clocks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub beastmaster: @lazy crate::game::BeastmasterState;
        /// Active Broodmother Spin Web zones, Spinner's Snare wires, and ability charges.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub broodmother: @lazy crate::game::BroodmotherState;
        /// Active Techies bombs, mines, signs, M.A.D. barrels, and Reactive Tazer trackers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub techies: @lazy crate::game::TechiesState;
        /// Active Tinker March zones/bots, Deploy Turrets, missiles, and Keen Conveyance channels.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tinker: @lazy crate::game::TinkerState;
        /// Active Keeper of the Light channels, waves, knockbacks, Solar Binds, and Will-O-Wisp beacons.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub kotl: @lazy crate::game::KotlState;
        /// Active Elder Titan Astral Spirits and Earth Splitter cracks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub elder_titan: @lazy crate::game::ElderTitanState;
        /// Active Ringmaster channels, boxes, daggers, spotlights, wheels, charges, and souvenirs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub ringmaster: @lazy crate::game::RingmasterState;
        /// Active Frogstomp pools, Rhapsody stances, and Catchy Lick charges and rune pulls.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub largo: @lazy crate::game::LargoState;
        /// Active Bex & Bogg runtime state (Madness, Cosmic Horrors, Eldritch Grasp,
        /// Shriek, Howling Mass, Engorge, Tendrils). Zero bytes in StateHash when empty.
        pub bex: @lazy crate::game::BexState;
        /// Active Oracle runtime state (Fortune's End channels/bolts, Rain of Destiny,
        /// False Promise delay buffers, Diviner's Deck). Zero bytes in StateHash when empty.
        pub oracle: @lazy crate::game::OracleState;
        /// Active Io runtime state (Tether links, orbiting Spirits, Relocate anchors).
        /// Zero bytes in StateHash when empty.
        pub wisp: @lazy crate::game::WispState;
        /// Active Hero Wave 5A runtime state (Chaos Knight Phantasm/Armageddon, Ogre Magi Multicast).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub wave5a: @lazy crate::game::Wave5aState;
        /// Active Venomancer Venomous Gale waves and Noxious Plague hosts.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub venomancer: @lazy crate::game::VenomancerState;
        /// Active Bounty Hunter Shuriken Toss flights and Shadow Walk fade states.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bounty_hunter: @lazy crate::game::BountyHunterState;
        /// Active Abaddon Aphotic Shield tracking.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub abaddon: @lazy crate::game::AbaddonState;
        /// Active Drow Ranger Gust waves, Multishot volleys, and Glacier hills.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub drow_ranger: @lazy crate::game::DrowRangerState;
        /// Active Lina delayed Light Strike Array and Laguna Blade strikes.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub lina: @lazy crate::game::LinaState;
        /// Active Omniknight Shard delayed Purification recasts.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub omniknight: @lazy crate::game::OmniknightState;
        /// Jakiro runtime state (delayed Dual Breath fire, Ice Paths, Macropyres, Double Trouble).
        pub jakiro: @lazy crate::game::JakiroState;
        /// Active Muerta runtime state (charges, ricochets, The Calling zones). Empty by default.
        pub muerta: @lazy crate::game::MuertaState;
        /// Active Alchemist runtime state (Unstable Concoction brews). Empty by default.
        pub alchemist: @lazy crate::game::AlchemistState;
        /// Active Windranger Shackleshot origins, Powershot channels/arrows, Gale Force zones, and Focus Fire targets.
        /// Empty by default (zero bytes in StateHash).
        pub windrunner: @lazy crate::game::WindrunnerState;
        /// Active Lifestealer Infest host links. Empty by default (zero bytes in StateHash).
        pub life_stealer: @lazy crate::game::LifeStealerState;
        /// Runtime state for Magnus (Shockwave, Skewer, Horn Toss). Empty by default (zero bytes in StateHash).
        pub magnataur: @lazy crate::game::MagnataurState;
        /// Runtime state for Nyx Assassin (Impale, Spiked Carapace, Scarab Metabolism). Empty by default (zero bytes in StateHash).
        pub nyx: @lazy crate::game::NyxAssassinState;
        /// Active Ancient Apparition Ice Blast tracers, hail projectiles, and Ice Vortices.
        /// Empty by default (zero bytes in StateHash).
        pub ancient_apparition: @lazy crate::game::AncientApparitionState;
        /// Active Disruptor Glimpse history/travels, Kinetic barriers, Static Storms, and Repulsion.
        /// Empty by default (zero bytes in StateHash).
        pub disruptor: @lazy crate::game::DisruptorState;
        /// Active Tiny runtime state (Avalanche waves, Toss flights, Tree Throws, Volley channels, Toss charges).
        pub tiny: @lazy crate::game::TinyState;
        /// Active Hoodwink runtime state (Acorns, Bushwhack nets/traps, Decoys, Boomerangs, Sharpshooter).
        pub hoodwink: @lazy crate::game::HoodwinkState;
        /// Active Kunkka runtime state (torrents, X marks, tidal waves, ghostships, rum pools).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub kunkka: @lazy crate::game::KunkkaState;
        /// Active Sand King runtime state (sand storms, epicenters, shard timers).
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub sand_king: @lazy crate::game::SandKingState;
        /// Active Pugna blasts, wards, life drains, and Scepter Oblivion Savant charges.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub pugna: @lazy crate::game::PugnaState;
        /// Active Dark Willow brambles, Shadow Realm state, Cursed Crowns, Bedlams, and Terrorizes.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub dark_willow: @lazy crate::game::DarkWillowState;
        /// Active Storm Spirit remnants, Ball Lightning zips, Electric Vortex pulls, and Galvanized stacks.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub storm_spirit: @lazy crate::game::StormSpiritState;
        /// Active Devour charges and payouts, Doom auras, and Lvl? Pain curses.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub doom_bringer: @lazy crate::game::DoomBringerState;
        /// Active Mirana Sacred Arrows, Leap flights, charge tables, and Moonlight Shadow buffs.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub mirana: @lazy crate::game::MiranaState;
        /// Active Enigma Malefice tracks, Eidolon split counters, and Black Hole channels.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub enigma: @lazy crate::game::EnigmaState;
        /// Active Timbersaw Timber Chains, Reactive Armor Scepter bombs, Flamethrowers, and Chakrams.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub shredder: @lazy crate::game::ShredderState;
        /// Active Outworld Destroyer Scepter cooldowns, Astral mana steals, and prisons.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub obsidian_destroyer: @lazy crate::game::ObsidianDestroyerState;
        /// Active Winter Wyvern Arctic Burn hit-tracking and Eldwurm's Edda grants.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub winter_wyvern: @lazy crate::game::WinterWyvernState;
        /// Active Weaver Time Lapse history, Swarm beetles, Shukuchi casts, Geminate queue, and Threads of Fate.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub weaver: @lazy crate::game::WeaverState;
        /// Active Shadow Demon Disruptions, Disseminates, Shadow Poison waves/tracks, and Demonic Purges/Cleanses.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub shadow_demon: @lazy crate::game::ShadowDemonState;
        /// Active Faceless Void dashes, backtrack damage history, dilations, and Chronospheres.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub faceless_void: @lazy crate::game::FacelessVoidState;
        /// Active Nature's Prophet Wrath of Nature bounce chains.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub furion: @lazy crate::game::FurionState;
        /// Active Death Pact health, Skeleton Walk fades, Burning Barrage and Burning Army.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub clinkz: @lazy crate::game::ClinkzState;
        /// Active Clockwerk Battery Assault, Power Cogs, Rocket Flares, and Hookshots.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub rattletrap: @lazy crate::game::RattletrapState;
        /// Active Bane Nightmares, Fiend's Grip channels/Scepter illusions, and Brain Sap primaries.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub bane: @lazy crate::game::BaneState;
        /// Active Spectre Spectral Daggers, dark path trails, and Shadow Step / Haunt illusions.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub spectre: @lazy crate::game::SpectreState;
        /// Active Templar Assassin Psionic Traps, Meld anchors, Inner Peace timers, and Projections.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub templar_assassin: @lazy crate::game::TemplarAssassinState;
        /// Active Puck Illusory Orbs and Dream Coil tethers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub puck: @lazy crate::game::PuckState;
        /// Active Batrider Flamebreak flights, Firefly trails, and Flaming Lasso drags.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub batrider: @lazy crate::game::BatriderState;
        /// Active Treant Protector vines, enchanted trees, Living Armor blocks, and Leech Seed pulses.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub treant: @lazy crate::game::TreantState;
        /// Active Enchantress dominated creeps, Nature's Attendants clouds, and Little Friends orders. Emits zero bytes to `StateHash` when empty.
        pub enchantress: @lazy crate::game::EnchantressState;
        /// Active Underlord Firestorms, Pits of Malice, Atrophy Aura stacks, and Fiend's Gate portals.
        /// Emits zero bytes to `StateHash` when empty.
        pub underlord: @lazy crate::game::UnderlordState;
        /// Active Fire Remnants, Sleight of Fist, dashes, and Flame Guard burns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub ember_spirit: @lazy crate::game::EmberSpiritState;
        /// Active Aether Remnants, pulls, Dissimilate portals, pulses, and mark targets.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub void_spirit: @lazy crate::game::VoidSpiritState;
        /// Bone Guards whose skeletons are still rising.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub wraith_king: @lazy crate::game::WraithKingState;
        /// Active Phoenix dives, Fire Spirits, Sun Ray beams, and Supernova Suns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub phoenix: @lazy crate::game::PhoenixState;
        /// Active Pangolier Swashbuckle dashes, Shield Crash hops, Rolling Thunder, and Roll Up.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub pangolier: @lazy crate::game::PangolierState;
        /// Active Marci Unleash flurries, shared Bodyguard barriers and counterattack cooldowns.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub marci: @lazy crate::game::MarciState;
        /// Active Grimstroke Stroke waves, Phantom's Embrace phantoms, Ink Swells, Soulbinds, and Dark Portraits.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub grimstroke: @lazy crate::game::GrimstrokeState;
        /// Active Monkey King perches, leaps, Primal Spring channels, and Wukong's Command arenas.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub monkey_king: @lazy crate::game::MonkeyKingState;
        /// Active Phantom Assassin Fan of Knives expanding rings.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub phantom_assassin: @lazy crate::game::PhantomAssassinState;
        /// Active Troll Warlord Fervor trackers and Whirling Axes projectiles/spins.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub troll_warlord: @lazy crate::game::TrollWarlordState;
        /// Active Phantom Lancer Doppelganger banishes and Phantom Rush trackers.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub phantom_lancer: @lazy crate::game::PhantomLancerState;
        /// Active Terrorblade Terror Wave rings and Reflection illusion links.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub terrorblade: @lazy crate::game::TerrorbladeState;
        /// Tormentor lifecycle, Unyielding Shield, The Shining, and post-death Alleviation state.
        /// Empty by default, contributing zero bytes to the world fingerprint when unset.
        pub tormentor: @lazy crate::game::TormentorState;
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
        pub hero_body_role: crate::game::HeroBodyRole = new, SparseTable<crate::game::HeroBodyRole>;
        pub inventory_role: crate::game::InventoryRole = new, SparseTable<crate::game::InventoryRole>;
        pub illusion_prd_serial: u32 = new, SparseTable<u32>;
        /// What a specialist body without a seat of its own owes on kinds of items; a seat's hero
        /// keeps these on its seat. Last, so a world without such waits hashes as it did before.
        pub body_item_clocks: crate::game::ItemClocks = new, SparseTable<crate::game::ItemClocks>;
        /// The teleport such a body is reading, or the sight its last one left.
        pub body_teleport: crate::game::Teleport = new, SparseTable<crate::game::Teleport>;
        /// First tick a delayed body can be included in a snapshot.
        pub reveal_at_tick: u32 = new, SparseTable<u32>;
        pub death_ward_attack: crate::game::DeathWardAttack = new, SparseTable<crate::game::DeathWardAttack>;
        /// Eligibility captured for the weapon attack still in windup.
        pub attack_windup: crate::game::AttackWindup = new, SparseTable<crate::game::AttackWindup>;
        /// The fractional payload of a homing spell with precise damage.
        pub tracking_damage_fraction: u16 = new, SparseTable<u16>;
        /// Echo origin for effects that resolve when a tracking missile lands.
        pub tracking_cast_origin: crate::game::CastOrigin = new, SparseTable<crate::game::CastOrigin>;
        /// Units shared with every demo player, without a player seat.
        pub demo_shared: bool = stat_tracked;
        /// Hero Demo towers hidden by the panel.
        pub demo_hidden: bool = new, SparseTable<bool>;
        /// The NPC model's original faction, independent of allegiance.
        pub model_team: Team = new, SparseTable<Team>;
        /// Hero Demo buttons also work while the player's body is off the map.
        pub demo_last_transform: Transform = new, SparseTable<Transform>;
        pub linear_flight: crate::game::LinearFlight = new, SparseTable<crate::game::LinearFlight>;
        /// Authoritative source of a summoned body's appearance.
        pub summoned_by: dotaoss_proto::Inflictor = new, SparseTable<dotaoss_proto::Inflictor>;
    }

    derived {
        /// The numbers each entity fights by, worked out afresh every tick.
        pub stats: Stats = stat_tracked;
        /// Which kind of unit each entity is.
        pub def: Def = stat_tracked;
    }

    scratch {
        /// Origin of the effect currently being dispatched through a legacy hook.
        pub cast_origin: Option<(Entity, dotaoss_proto::AbilityId, crate::game::CastOrigin)> = None;
        pub planar_redirect: Option<(Entity, dotaoss_proto::AbilityId)> = None;
        pub planar_item_redirect: bool = false;
        pub dirty_stats: @lazy crate::game::dirty_stats::DirtyStats;
        pub building_tick_view: bool = false;
        /// Public match control state, maintained by the host while simulation is stopped.
        pub pause: Option<dotaoss_proto::PauseView> = None;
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
        pub sight_terrain: Option<Box<dotaoss_core::SightBlock>> = None;
        /// The forest as `sight_block` was last laid from it.
        pub sight_stamp: crate::game::ForestStamp = crate::game::ForestStamp::default();
        /// The forest as `clearance` was last laid from it.
        pub ground_stamp: crate::game::ForestStamp = crate::game::ForestStamp::default();
        /// The structures as `clearance` was last laid from them, centre and
        /// collision size in entity order.
        pub laid_structures: Vec<(Vec2, Fixed)> = Vec::new();
        /// Reused room the structures each side still has are gathered in.
        pub standing_structures: Vec<(Team, dotaoss_core::StructureId)> = Vec::new();
        /// Blows felt this tick, for whatever answers to them.
        pub landed: VecDeque<Landed> = VecDeque::new();
        /// Attacks that missed this tick, for whatever answers to them.
        pub missed: VecDeque<Missed> = VecDeque::new();
        /// What abilities and items told of this tick. Drained by the tick.
        pub events: Vec<crate::game::Event> = Vec::new();
        /// The walked route of every lane, by team then lane, on the ground as
        /// it stood when laid. None since the ground last changed.
        pub lane_routes: Option<Box<[[Vec<dotaoss_proto::Vec2>; 3]; 2]>> = None;
        pub backdoor_creep_scratch: Vec<(Vec2, Team)> = Vec::new();
        pub linked_ability_scratch: Vec<(dotaoss_proto::AbilityId, u8)> = Vec::new();
        /// How often the world has changed. The simulation never reads it: it tells an order checked against this world from
        /// one checked against the world before.
        pub epoch: crate::game::admission::Epoch = crate::game::admission::Epoch::default();
        /// The orders whose carrying out found what their check had ruled out.
        pub drifts: crate::game::Drifts = crate::game::Drifts::default();
        /// Eligible recipe ingredients from at most two containers of 16 slots.
        pub recipe_scratch: Vec<(usize, crate::game::ItemStack)> = Vec::new();
        /// Reused stable entity snapshot for systems that mutate other world tables.
        pub entity_scratch: Box<crate::game::carriers::EntityScratch> = Box::new(crate::game::carriers::EntityScratch::new());
        pub carriers: Box<crate::game::carriers::CarrierIndex> = Box::new(crate::game::carriers::CarrierIndex::new());
        /// 128-bit active-hero presence bitset (`[u64; 2]`) synced from `hero` and `seats`.
        pub active_heroes: crate::game::carriers::HeroBitset = crate::game::carriers::HeroBitset::default();
        /// Whether this tick's systems take the entities from the last slot
        /// down rather than from the first up. Drawn afresh every tick.
        pub backwards: bool = false;
        /// Reused active-modifier buffer for systems that edit modifiers while
        /// reading them.
        pub modifier_scratch: Vec<(Modifier, Option<i32>)> = Vec::new();
        /// Units whose timed life ran out this tick, for the expiry pass to take
        /// away. Filled and emptied inside one tick.
        pub lapsed_lives: Vec<Entity> = Vec::new();
        /// Reused buffers the sight system reads the world into.
        pub sight_scratch: Box<SightScratch> = Box::new(SightScratch::new());
        sight_sources: @lazy crate::game::SightSources;
        /// Who lit each lit Watcher, for trusted read-only audits. The simulation never
        /// reads it, so it is no part of the state.
        pub watcher_lightings: SparseTable<crate::game::WatcherLighting> = SparseTable::new();
        /// The seat whose unit planted each standing Observer Ward, taken as it was planted
        /// (a Tempest Double gone since still credits its seat), for trusted read-only audits.
        /// The simulation never reads it, so it is no part of the state.
        pub observer_planters: SparseTable<Option<SlotId>> = SparseTable::new();
        pub smoke_scratch: @lazy crate::game::SmokeScratch;
        /// Reused room targets are chosen among.
        pub candidates: @lazy Candidates;
        /// Reused room auras are handed out in.
        pub aura_scratch: @lazy AuraScratch;
        /// Reused room sleeping neutrals look for what wakes them in.
        pub jungle_spots: @lazy Spots<Entity>;
        /// A landing stays still until the damage phase applies its damage-first disable.
        pub landing_hold:Vec<Entity>=Vec::new();
        /// Entities whose stun (`true`) or root (`false`) expired naturally in Upkeep this tick:
        /// final held tick takes no walking step, cleared at the end of `step_movement`.
        pub walk_hold_on_expiry: Vec<(Entity, bool)> = Vec::new();
        /// Units a forced motion moved this tick, kept in order: no body eases one of them apart
        /// from the bodies it came to, so a motion ends on the spot its data names.
        pub forced_steps: Vec<Entity> = Vec::new();
        /// Jumps made this tick and not yet told: they are told as the tick ends, with the sight of
        /// the tick. Never read by the simulation.
        pub jump_pending: Vec<crate::game::PendingJump> = Vec::new();
        /// Tick-local visibility inputs for `Event::ItemUsed` events finalized after actions and
        /// stat refreshes settle. Never read by the simulation.
        pub item_use_meta_scratch: Vec<crate::game::systems::item_runtime::ItemUseVisibilityMeta> = Vec::new();
        /// The ability or item taking effect right now, which a jump it makes is told with.
        pub acting: Option<dotaoss_proto::Inflictor> = None;
        /// Where every body stood at the start of this tick's walking.
        pub bodies: Box<crate::game::BodyIndex> = Box::new(crate::game::BodyIndex::empty());
        pub area_scratch: Box<crate::game::area_scratch::AreaScratch> = Box::new(crate::game::area_scratch::AreaScratch::new());
        /// The scratch local plans are searched in.
        pub local_scratch: @lazy crate::game::LocalScratch;
        /// Reused room for the bodies the index is laid from.
        pub body_scratch: Vec<crate::game::Body> = Vec::new();
        pub separation_scratch: Vec<(i64, i64)> = Vec::new();
        pub slide_scratch: Vec<Entity> = Vec::new();
        pub plan_scratch: Vec<Vec2> = Vec::new();
        pub route_scratch: Route = Route::none();
        pub barrier_scratch: Vec<(Entity, Vec2)> = Vec::new();
        /// Reused room for the circles a stalled walker routes round.
        pub extra_scratch: Vec<(dotaoss_proto::Vec2, dotaoss_proto::Fixed)> = Vec::new();
        /// Reused swap buffer for [`World::resolve_free_pathing_transitions`].
        pub pathing_caps_scratch: Vec<crate::game::systems::item_runtime::PathingCapState> = Vec::new();
        /// Reused slot index buffer for [`World::note_ability_bars`].
        pub ability_bar_scratch: Vec<usize> = Vec::new();
        /// Reused damage-wave scratch buffers for [`World::step_damage`].
        pub felt_scratch: Vec<Landed> = Vec::new();
        pub wave_scratch: Vec<Landed> = Vec::new();
        pub missed_scratch: Vec<Missed> = Vec::new();
        /// Reused missile-resolution buffers for [`World::step_actions`].
        pub missile_orphans_scratch: Vec<crate::game::Orphan> = Vec::new();
        pub missile_resolved_scratch: Vec<super::ResolvedMissile> = Vec::new();
        pub denied_runes_scratch: Vec<(Entity, Entity)> = Vec::new();
        /// Reused scratch buffers for modifier removal and replacement hooks.
        pub removed_modifiers_scratch: Vec<Modifier> = Vec::new();
        pub replaced_modifiers_scratch: Vec<Modifier> = Vec::new();
        /// Projection-only tracking of when each entity's current action began (never hashed).
        pub action_began: SparseTable<ActionStamp> = SparseTable::new();
        /// Projection-only Tormentor last death clock and per-side alive sighting flags (never hashed).
        pub tormentor_fell_at: Option<u32> = None;
        pub tormentor_known_alive: [bool; 2] = [false, false];
        /// Projection-only monotonic ground-zone instance counter (never hashed).
        pub next_zone_id: u32 = 0;
    }
}

#[cfg(any(test, feature = "testing"))]
impl Default for World {
    fn default() -> Self {
        World::new(&crate::game::systems::kit_calls::STUB_KITS)
    }
}

impl World {
    /// Allocates a monotonic non-zero creation-time identity for a ground zone (projection-only).
    #[inline]
    pub fn alloc_zone_id(&mut self) -> u32 {
        self.next_zone_id = self.next_zone_id.wrapping_add(1);
        if self.next_zone_id == 0 {
            self.next_zone_id = 1;
        }
        self.next_zone_id
    }

    /// Starts timing a region of the tick, for the phase profile.
    pub fn scope(&self, phase: Phase) -> ScopeGuard {
        ScopeGuard::new(phase, self.tick, self.entities.len())
    }

    /// Where one entity puts another among those it cannot otherwise tell
    /// apart: a rank drawn from the match's seed for the pair of slots, the
    /// same every tick, so ties go to neither side by standing.
    pub fn tie_rank(&self, seeker: Entity, candidate: Entity) -> u64 {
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
    pub fn tie_key(&self, seeker: Entity, candidate: Entity) -> (u64, Entity) {
        (self.tie_rank(seeker, candidate), candidate)
    }

    /// The best of `candidates` by `key`, lowest first: the candidate `held`, if it is among
    /// them, comes before every other, and equal keys fall to [`World::tie_key`]. What a
    /// seeker that keeps its target while it stays valid picks by.
    pub fn best_ranked<K: Ord>(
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
    pub fn spell_choice(&self, caster: Entity, ordinal: u16) -> crate::game::Stream {
        self.rng
            .for_spell_choice(crate::game::wire_id(caster), self.tick, ordinal)
    }

    /// The stream of the choices `caster` makes about `other` this tick, for a place that rolls
    /// once for every unit it meets.
    pub fn spell_choice_about(&self, caster: Entity, other: Entity) -> crate::game::Stream {
        let slot = other.index().0 % u32::from(u16::MAX);
        self.spell_choice(caster, slot as u16)
    }

    /// Takes a reusable stable snapshot of all entities currently standing,
    /// in the order this tick takes them.
    pub fn take_entity_snapshot(&mut self) -> Vec<Entity> {
        let mut entities = self.entity_scratch.take();
        entities.extend(self.entities.iter());
        if self.backwards {
            entities.reverse();
        }
        entities
    }

    /// Takes a reusable snapshot of the live entities with this component, in slot order.
    pub fn snapshot_component<C: crate::engine::TableKeys>(
        &mut self,
        table: impl FnOnce(&Self) -> &C,
    ) -> Vec<Entity> {
        let mut entities = self.entity_scratch.take();
        table(self).push_live_keys(&self.entities, &mut entities);
        entities
    }

    /// Returns a consumed entity snapshot for reuse by the next system.
    pub fn recycle_entity_snapshot(&mut self, entities: Vec<Entity>) {
        self.entity_scratch.recycle(entities);
    }

    /// Adds an entity carrying no components.
    pub fn spawn(&mut self) -> Entity {
        self.mark_changed();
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
        amount: impl Into<Damage>,
        kind: dotaoss_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        let fallback = if source.is_some() {
            dotaoss_core::Credit::Body
        } else {
            dotaoss_core::Credit::World
        };
        self.hits.push_back(Hit::spell_damage(
            source,
            dotaoss_core::Credit::from_option(inflictor, fallback),
            target,
            amount,
            kind,
        ));
    }

    /// As [`World::push_hit`], leaving out a blow that deals nothing.
    pub fn push_damage(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: Damage,
        kind: dotaoss_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        if amount > Damage::ZERO {
            self.push_hit(source, target, amount, kind, inflictor);
        }
    }

    /// What `inflictor` itself adds to the amplification of the spells it deals, in basis points:
    /// Doom's Devour Shard and Rubick's stolen spells.
    pub fn inflictor_spell_amp_bp(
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

    /// Leaves reflected damage on the queue (Dota's `DOTA_DAMAGE_FLAG_REFLECTION` +
    /// `NO_SPELL_AMPLIFICATION` + `NO_SPELL_LIFESTEAL`): unamplified, neither an attack nor a
    /// spell, so it respects armor and barriers without granting lifesteal, spell lifesteal, or
    /// triggering return damage in turn.
    pub fn push_reflected_hit(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: dotaoss_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        self.hits.push_back(Hit::reflection(
            source,
            target,
            amount,
            kind,
            dotaoss_core::Credit::from_option(inflictor, dotaoss_core::Credit::Body),
        ));
    }

    /// Non-lethal reflection, used by Queen of Pain's Scream of Pain self-reflection.
    pub fn push_sparing_reflected_hit(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: dotaoss_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        self.push_sparing_hit(Hit::reflection(
            source,
            target,
            amount,
            kind,
            dotaoss_core::Credit::from_option(inflictor, dotaoss_core::Credit::Body),
        ));
    }

    /// Lays on the queue a spell's blow of `kind` that never takes the last point
    /// (Dota's non-lethal damage), however it is amplified on the way.
    pub fn push_sparing(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        kind: dotaoss_proto::DamageKind,
        inflictor: Option<Inflictor>,
    ) {
        let fallback = if source.is_some() {
            dotaoss_core::Credit::Body
        } else {
            dotaoss_core::Credit::World
        };
        self.push_sparing_hit(Hit::spell_damage(
            source,
            dotaoss_core::Credit::from_option(inflictor, fallback),
            target,
            amount,
            kind,
        ));
    }

    /// Queues non-lethal damage.
    pub fn push_sparing_hit(&mut self, mut hit: Hit) {
        hit.spares = true;
        self.hits.push_back(hit);
    }

    /// Lays a blow splashed off an attack on the queue: no spell's.
    pub fn push_splash_hit(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: impl Into<Damage>,
        inflictor: Option<Inflictor>,
        category: crate::game::Category,
    ) {
        let kind = dotaoss_proto::DamageKind::Physical;
        let share_bp = self.outgoing_damage_amp_bp(source, kind);
        self.hits.push_back(Hit {
            category,
            ..Hit::attack_bonus(
                source,
                dotaoss_core::Credit::from_option(inflictor, dotaoss_core::Credit::Attack),
                target,
                amount,
                kind,
                share_bp,
            )
        });
    }

    /// What an ability of `by` adds to the attack that landed on `on`, at the share the attack
    /// itself was dealt at: no spell's.
    pub fn attack_bonus(
        &self,
        by: Entity,
        ability: dotaoss_proto::AbilityId,
        on: Entity,
        amount: impl Into<Damage>,
        kind: dotaoss_proto::DamageKind,
    ) -> Hit {
        let share_bp = self.outgoing_damage_amp_bp(Some(by), kind);
        Hit::attack_bonus(
            Some(by),
            dotaoss_core::Credit::Ability(ability),
            on,
            amount,
            kind,
            share_bp,
        )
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
        let fallback = if source.is_some() {
            dotaoss_core::Credit::Body
        } else {
            dotaoss_core::Credit::World
        };
        self.hits.push_back(
            Hit::spell_damage(
                source,
                dotaoss_core::Credit::from_option(inflictor, fallback),
                target,
                amount,
                kind,
            )
            .with_effect(effect),
        );
    }

    /// Tells an entity what to do, leaving what it is waiting on and the turn it is making alone.
    pub fn set_order(&mut self, entity: Entity, order: UnitOrder) {
        self.mark_changed();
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
        self.mark_changed();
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
    pub fn teardown_unit_combat_state(&mut self, entity: Entity, reason: TeardownReason) {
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
        if !self.motion_assist.grapple_pulls.is_empty() {
            self.motion_assist
                .grapple_pulls
                .retain(|p| p.owner != entity);
        }
        for_heroes! { self;
            ember_spirit => teardown_ember_spirit(entity, full);
            void_spirit => teardown_void_spirit(entity, full);
        }
        if !self.wraith_king.is_idle() {
            self.wraith_king.rising.retain(|guard| guard.wk != entity);
        }
        if full && !self.death_prophet.charges.is_empty() {
            self.clear_ability_charges(entity);
        }
        if !self.true_sight_lingers.0.is_empty() {
            self.true_sight_lingers
                .0
                .retain(|entry| entry.entity != entity);
        }
        for_heroes! { self;
            phoenix => teardown_phoenix(entity, full);
            pangolier => teardown_pangolier(entity, full);
            marci => teardown_marci(entity, full);
            grimstroke => teardown_grimstroke(entity, full);
            monkey_king => cleanup_monkey_king(entity, full);
            troll_warlord => cleanup_troll_warlord(entity, full);
            phantom_lancer => teardown_phantom_lancer(entity);
            terrorblade => teardown_terrorblade(entity, full);
            earth_spirit => teardown_earth_spirit(entity, full);
            visage => teardown_visage(entity, full);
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
        self.drop_turning_to(entity);
        if is_hero_like {
            self.rot_goes_out(entity);
            self.voodoo_restoration_off(entity);
            self.unholy_strength_off_on_death(entity);
            for_heroes! { self;
                witch_doctor => clear_death_wards(entity, true);
            }
        }
        // Keyed on victims as well as casters: siphoned creeps must clear links at death.
        for_heroes! { self;
            death_prophet => on_death_death_prophet(entity);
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
            for_heroes! { self;
                _ of lion => mana_drain_ends(entity, dotaoss_proto::Target::None);
                _ of warlock => upheaval_ends(entity, dotaoss_proto::Target::None);
            }
        }
        for_heroes! { self;
            naga_siren => clear_naga_siren_state(entity, full);
            _ of lycan => clear_lycan_state(entity, full);
            beastmaster => clear_beastmaster_state(entity, full);
            broodmother => clear_broodmother_state(entity, full);
        }
        if matches!(reason, TeardownReason::Death) {
            for_heroes! { self;
                techies => on_death_techies(entity);
                bex => on_death_bex(entity);
            }
        }
        for_heroes! { self;
            techies => teardown_techies(entity, full);
            tinker => teardown_tinker(entity, full);
            kotl of keeper_of_the_light => cleanup_kotl_entity(entity, full);
            elder_titan => cleanup_elder_titan_entity(entity, full);
            ringmaster => teardown_ringmaster(entity, full);
            largo => teardown_largo(entity, full);
            bex => teardown_bex(entity, full);
            oracle => teardown_oracle(entity, full);
            wisp => teardown_wisp(entity, full);
        }
        // Keyed on allied hosts too: Riki's Tricks must forget a creep it was cast on.
        for_heroes! { self;
            riki => teardown_tricks(entity);
        }
        if is_hero_like {
            if !self.meteor_channels.is_idle() {
                self.break_meteor(entity);
            }
            if !self.manta.splits.is_empty() {
                self.manta.splits.retain(|s| s.hero != entity);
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
                )
            });
            if reset {
                self.remove_effect(
                    entity,
                    crate::game::RemovalReason::Teardown,
                    dotaoss_proto::EffectId::DUEL_DAMAGE_BOOST,
                );
            }
        }
    }

    #[inline(never)]
    fn teardown_hero_runtime(&mut self, entity: Entity, full: bool, reset: bool) {
        for_heroes! { self;
            razor => teardown_static_links(entity, full);
            shadow_shaman => teardown_shadow_shaman(entity, full);
            mars => teardown_mars(entity, full);
            _ of spirit_breaker => teardown_spirit_breaker(entity, full);
            dazzle => teardown_dazzle(entity, full);
        }
        if !self.wave5a.is_idle() {
            self.wave5a.clear_for(entity);
        }
        for_heroes! { self;
            bounty_hunter => teardown_bounty_hunter(entity, full, reset);
            abaddon => teardown_abaddon(entity, full);
            drow_ranger => teardown_drow_ranger(entity, full);
            lina => teardown_lina(entity, full);
            _ of lich => detach_chain_frost_lingers_on(entity);
            omniknight => teardown_omniknight(entity, full);
            _ of vengefulspirit => teardown_vengefulspirit(entity, full);
            jakiro => teardown_jakiro(entity, full);
            tusk => teardown_tusk(entity, full);
            snapfire => teardown_snapfire(entity, full);
            dawnbreaker => teardown_dawnbreaker(entity, full);
            primal_beast => teardown_primal_beast(entity, full);
            dark_seer => teardown_dark_seer(entity, full);
            huskar => teardown_huskar(entity, full);
            medusa => teardown_medusa(entity, full);
            centaur => teardown_centaur(entity, full);
            bloodseeker => teardown_bloodseeker(entity, full);
            slardar => teardown_slardar(entity, full);
            leshrac => teardown_leshrac(entity, full);
            bristleback => teardown_bristleback(entity, full);
            muerta => teardown_muerta(entity, full, reset);
            phantom_assassin => teardown_phantom_assassin(entity, full);
            alchemist => teardown_alchemist(entity, full);
            windrunner => teardown_windrunner(entity, full);
            life_stealer => teardown_life_stealer(entity, full);
            magnataur => teardown_magnataur(entity, full);
            nyx of nyx_assassin => teardown_nyx_assassin(entity, full);
            ancient_apparition => teardown_ancient_apparition(entity, full);
            disruptor => teardown_disruptor(entity, full);
            tiny => teardown_tiny(entity, full);
            hoodwink => teardown_hoodwink(entity, full);
            kunkka => teardown_kunkka(entity, full);
            sand_king => teardown_sand_king(entity, full);
            pugna => teardown_pugna(entity, full);
            dark_willow => teardown_dark_willow(entity, full);
            storm_spirit => teardown_storm_spirit(entity, full);
            doom_bringer => teardown_doom_bringer(entity, full);
            mirana => teardown_mirana(entity, full);
            enigma => teardown_enigma(entity, full);
            shredder => teardown_shredder(entity, full);
            _ of silencer => teardown_silencer(entity, full);
            obsidian_destroyer => teardown_obsidian_destroyer(entity, full);
            winter_wyvern => teardown_winter_wyvern(entity, full);
            weaver => teardown_weaver(entity, full);
            shadow_demon => teardown_shadow_demon(entity, full);
            faceless_void => teardown_faceless_void(entity);
            furion => teardown_furion(entity, full);
            clinkz => teardown_clinkz(entity, full);
            rattletrap => teardown_rattletrap(entity, full);
            bane => teardown_bane(entity, full);
            spectre => teardown_spectre(entity, full);
            templar_assassin => teardown_templar_assassin(entity, full);
            puck => teardown_puck(entity, full);
            juggernaut => teardown_juggernaut(entity);
            batrider => teardown_batrider(entity, full);
            treant => teardown_treant(entity, full);
            enchantress => teardown_enchantress(entity, full);
            underlord of abyssal_underlord => teardown_underlord(entity, full);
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
        if !self.slark.is_idle() {
            self.slark.barracudas.retain(|b| b.unit != entity);
            self.slark.pounce_charges.retain(|c| c.unit != entity);
        }
    }

    #[inline(never)]
    fn teardown_lingering_modifiers(&mut self, entity: Entity, reset: bool) {
        if !self.venomancer.is_idle() {
            self.venomancer.forget(entity);
        }
        if !self.luna.is_idle() {
            self.luna.forget(entity);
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
        }
        if !self.razor.storm_surge_cds.is_empty() {
            self.razor.storm_surge_cds.retain(|c| c.owner != entity);
        }
        if !self.sniper.shrapnel_charges.is_empty() {
            self.sniper.shrapnel_charges.retain(|c| c.owner != entity);
        }
        if !self.item_zones.is_idle() {
            self.item_zones.dust_zones.retain(|z| z.source != entity);
            self.item_zones.smoke_spreads.retain(|s| s.source != entity);
        }
        if !self.soul_bottles.ground_distillers.is_empty() {
            self.soul_bottles
                .ground_distillers
                .retain(|d| d.owner != entity);
        }
        if !self.grenade.is_empty() {
            self.teardown_grenades(entity);
        }
        if !self.manta.illusions.is_empty() {
            self.manta
                .illusions
                .retain(|m| m.owner != entity && m.illusion != entity);
        }
        if !self.item_proc_counters.is_idle() {
            self.item_proc_counters
                .echo_cooldowns
                .retain(|&(e, _)| e != entity);
            self.item_proc_counters
                .spell_proc_cooldowns
                .retain(|&(e, _, _)| e != entity);
            if let Some(s) = slot {
                self.item_proc_counters.aeon_procs.retain(|p| p.slot != s);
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
pub struct TornDown(Entity, Option<DeathAttribution>);

impl TornDown {
    pub const fn into_parts(self) -> (Entity, Option<DeathAttribution>) {
        (self.0, self.1)
    }
}

/// Releases a missile whose only component rows are in these four tables.
pub fn free_missile_after_teardown(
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
    pub fn detach_body(&mut self, unit: Entity) {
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
        self.mark_changed();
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

    pub fn death_attribution(&self, entity: Entity) -> DeathAttribution {
        let actor = self.stands_in_for(entity).unwrap_or(entity);
        DeathAttribution {
            team: self.team.get(entity).copied(),
            kind: self.kind.get(entity).copied(),
            owner: self.owner.get(entity).copied(),
            combat_owner: self
                .combat_seat_of(entity)
                .map(|seat| self.seats[seat].slot),
            seen_by_radiant: self.sees_now(Team::Radiant, actor),
            seen_by_dire: self.sees_now(Team::Dire, actor),
        }
    }

    /// A world with a map's buildings standing and their pools full, under its default rules.
    pub fn on_map(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        map: &'static dotaoss_core::MapDef,
    ) -> World {
        World::on_map_with_rules(kits, map, dotaoss_core::default_rules(map))
    }

    /// A world with a map's buildings standing and explicit match rules.
    pub fn on_map_with_rules(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        map: &'static dotaoss_core::MapDef,
        rules: dotaoss_proto::MatchRules,
    ) -> World {
        World::on_terrain_with_rules(kits, map, crate::game::terrain_of(map), rules)
    }

    /// [`World::on_map`] with a forest and a ground of its own.
    pub fn on_terrain(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        map: &'static dotaoss_core::MapDef,
        terrain: &'static crate::game::MapTerrain,
    ) -> World {
        World::on_terrain_with_rules(kits, map, terrain, dotaoss_core::default_rules(map))
    }

    /// [`World::on_map_with_rules`] with a forest and a ground of its own.
    pub fn on_terrain_with_rules(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        map: &'static dotaoss_core::MapDef,
        terrain: &'static crate::game::MapTerrain,
        rules: dotaoss_proto::MatchRules,
    ) -> World {
        let mut world = World::new(kits);
        world.map = map;
        world.rules = rules;
        world.creeps_halted = rules.preset == dotaoss_proto::RulePreset::HeroDemo;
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
    pub fn walked_through(&self, entity: Entity) -> bool {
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
            self.trees.rooted_standing().chain(
                self.trees
                    .planted()
                    .iter()
                    .filter(|tree| !tree.is_ironwood())
                    .map(|tree| tree.at),
            ),
            self.trees
                .planted()
                .iter()
                .filter(|tree| tree.is_ironwood())
                .map(|tree| tree.at),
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
        self.mark_changed();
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
        self.mark_changed();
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
    pub fn tick_world(&mut self) -> Vec<crate::game::Event> {
        let mut events = Vec::new();
        self.tick_world_into(&mut events);
        events
    }

    /// The tick itself, appending all tick events into `events` without allocating a fresh buffer.
    pub fn tick_world_into(&mut self, events: &mut Vec<crate::game::Event>) {
        self.mark_changed();
        self.tick += 1;
        self.building_tick_view = true;
        self.item_use_meta_scratch.clear();
        // Item uses carried out with this tick's orders were told before the tick and keep that audience.
        let tick_events_from = events.len();
        self.tick_ability_grants();
        self.take_up_queues(events);
        // Who acts first within a tick wins every race decided in it: a
        // blow, a step into a gap, a target taken. Slots go to the side
        // spawned first, and in Dota neither side wins by standing, so each
        // tick takes them up or down the slots by a coin.
        self.backwards = self.rng.global(Purpose::TickOrder).below(2) == 1;
        let _profile = self.scope(Phase::Tick);
        self.walk_hold_on_expiry.clear();
        self.modifiers.set_walked_this_tick(false);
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
        self.tick_applied();
        // What Movement, Actions, Damage and the applied stat changes ran down moved settles
        // before anything shows it: the view reads the stat table as the tick leaves it, and the
        // next tick's own settlement would show a speed, a regeneration or a resistance a tick late.
        self.timed(Phase::Stats, World::refresh_stats);
        self.finalize_item_used_events(&mut events[tick_events_from..]);
        self.note_ability_bars();
        #[cfg(any(test, feature = "testing"))]
        if self.run_test_invariants() {
            self.assert_carrier_index();
            self.modifiers.assert_payload_accounting();
            self.assert_view_stats_settled();
        }
        self.debug_assert_inherited_upgrades();
        self.building_tick_view = false;
    }

    /// True only for internal simulation / facade unit tests (`dotaoss_sim --lib` and
    /// `dotaoss_world --lib`), keeping integration and scenario binaries on pure production
    /// `World::step()` even when `feature = "testing"` is unified across a workspace test build.
    #[cfg(any(test, feature = "testing"))]
    #[inline]
    pub(crate) fn run_test_invariants(&self) -> bool {
        #[cfg(test)]
        {
            true
        }
        #[cfg(not(test))]
        {
            self.kits.run_test_invariants
        }
    }

    /// Runs one region of the tick, timed as `phase` for the phase profile.
    fn timed(&mut self, phase: Phase, run: impl FnOnce(&mut World)) {
        let _profile = self.scope(phase);
        run(self);
    }

    /// Waves, camps, the Shrines, cooldowns, item builds, gold, shop stock,
    /// respawns, couriers, item errands, sales and what runs out.
    fn step_upkeep(&mut self, events: &mut Vec<crate::game::Event>) {
        self.reset_target_dummies();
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

    /// Tick driving the day/night cycle; frozen at the horn in Hero Demo unless shifted by cheat.
    pub fn day_clock(&self) -> u32 {
        let base = if self.rules.preset == dotaoss_proto::RulePreset::HeroDemo {
            self.schedule().horn
        } else {
            self.clock()
        };
        base.saturating_add(self.clock_shift.day.count())
    }

    /// The time of day now, moved on by the night toggle or active Eclipse temporary night.
    pub fn time_of_day(&self) -> dotaoss_core::TimeOfDay {
        let mut tod = dotaoss_core::time_of_day(self.day_clock(), self.schedule());
        if let Some(override_) = self.time_of_day_override() {
            tod.night = override_ == dotaoss_proto::TimeOfDayOverride::Night;
        }
        tod
    }

    pub fn time_of_day_override(&self) -> Option<dotaoss_proto::TimeOfDayOverride> {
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
    pub fn refresh_sight(&mut self) {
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

    #[cfg(any(test, feature = "testing"))]
    pub fn extra_ordinary_sights_for_test(&self) -> Vec<dotaoss_core::vision::ExtraSight> {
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
        for team in [Team::Radiant, Team::Dire] {
            let mut mischief_ids = [dotaoss_proto::EntityId::new(0, 0); 16];
            let mut count = 0usize;
            for (entity, _) in self.hero.iter() {
                let Some(slot) = mischief_ids.get_mut(count) else {
                    break;
                };
                if self.open_mischief_tree_disguise(team, entity) {
                    *slot = crate::game::wire_id(entity);
                    count += 1;
                }
            }
            if let Some(ids) = mischief_ids.get_mut(..count) {
                if ids.len() > 1 {
                    ids.sort_unstable();
                }
                self.trees.learn_mischief_trees(team, ids);
            }
        }
        self.note_sightings();
        self.note_lair_sightings();
        self.note_pool_sightings();
        self.note_action_begans();
    }

    /// Updates projection-only action begin ticks so `UnitActionView::began` stays constant
    /// throughout each attack, cast, channel, or backswing without touching simulation state.
    pub fn note_action_begans(&mut self) {
        let now = self.tick;
        let entities = self.take_entity_snapshot();
        for &entity in &entities {
            let entry = self
                .action
                .get(entity)
                .and_then(|action| match action.state {
                    crate::game::ActionState::Ready => None,
                    crate::game::ActionState::Attack { phase, .. } => Some((1u8, 0u16, phase)),
                    crate::game::ActionState::CastAbility { slot, phase, .. } => {
                        let id = self.ability_in(entity, slot).0;
                        Some((2u8, id, phase))
                    }
                    crate::game::ActionState::UseItem { slot, phase, .. } => {
                        Some((3u8, u16::from(slot.index()), phase))
                    }
                });
            let Some((kind, id, phase)) = entry else {
                self.action_began.remove(entity);
                continue;
            };
            let (phase_ord, progress) = match phase {
                crate::game::ActionPhase::Before { progress } => (0u8, progress),
                crate::game::ActionPhase::During { progress } => (1u8, progress),
                crate::game::ActionPhase::After { progress } => (2u8, progress),
            };
            let began = match self.action_began.get(entity) {
                Some(prev)
                    if prev.kind == kind
                        && prev.id == id
                        && (phase_ord > prev.phase_ord
                            || (phase_ord == prev.phase_ord && progress >= prev.progress)) =>
                {
                    prev.began
                }
                _ => now,
            };
            self.action_began.insert(
                entity,
                ActionStamp {
                    kind,
                    id,
                    phase_ord,
                    progress,
                    began,
                },
            );
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Returns the deterministic visible same-team illusion of `hero` seen by `team`, if any.
    pub fn visible_illusion_of(&self, team: Team, hero: Entity) -> Option<Entity> {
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
        self.walk_hold_on_expiry.clear();
    }

    /// Attack orders tended, pools regenerated, actions run, missiles flown; what they told of goes into the tick's events.
    fn step_actions(&mut self, events: &mut Vec<crate::game::Event>) {
        self.tick_rush_trackers(true);
        self.tend_attack_orders();
        self.tend_spectre_illusions();
        if !self.demo_settings.regen_disabled {
            regenerate(
                &self.entities,
                &self.stats,
                &mut self.health,
                &mut self.mana,
                &mut self.modifiers,
            );
        }
        self.run_actions();
        if !self.owned_effects.records.undying_bites.is_empty() {
            self.tick_undying(true);
        }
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
            hull: &self.hull,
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
        for_heroes! { self;
            oracle => settle_false_promises();
            kez => parry_incoming_attacks();
        }
        let mut felt = std::mem::take(&mut self.felt_scratch);
        self.drain_damage_waves_into(&mut felt);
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
        for_heroes! { self;
            bane => react_to_nightmare_hits(felt);
        }
        // What the blows that landed set off (a splash, a poison's first
        // beat) is felt in the same tick.
        for_heroes! { self;
            doom_bringer => record_lvl_pain_damage(felt);
        }
        self.land_strikes(felt);
        for_heroes! { self;
            batrider => run_damage_bonus(felt, Self::on_damage_batrider);
            treant => on_damage_treant(felt);
        }
        self.return_active_damage(felt);
        self.on_damage_tormentor(felt);
        self.on_damage_static_charge(felt);
        for_heroes! { self;
            _ of tidehunter => on_damage_kraken_shell(felt);
            bristleback => on_damage_bristleback(felt);
        }
        self.on_damage_landed_neutral(felt);
        for_heroes! { self;
            _ of warlock => on_damage_warlock(felt);
        }
        if in_play!(self, ringmaster) {
            for blow in felt {
                if !blow.removal && !blow.reflected && blow.amount > 0 {
                    self.on_damage_ringmaster(blow.target, blow.source, blow.amount);
                }
            }
        }
        for_heroes! { self;
            monkey_king => on_damage_monkey_king(felt);
            ancient_apparition => on_damage_ancient_apparition(felt);
            disruptor => on_damage_disruptor(felt);
            spectre => on_damage_spectre(felt);
            shadow_demon => on_damage_shadow_demon(felt);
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
        for_heroes! { self;
            weaver => on_damage_weaver(felt);
            treant => remove_exhausted_living_armor();
            pangolier => on_damage_pangolier(felt);
        }
        if in_play!(self, grimstroke) {
            for blow in felt.iter() {
                self.on_damage_grimstroke(blow);
            }
        }
        for_heroes! { self;
            elder_titan => on_damage_elder_titan(felt);
            largo => on_damage_largo(felt);
            _ of legion_commander => on_damage_legion_commander(felt);
            _ of lycan => on_damage_lycan(felt);
            bex => on_damage_bex(felt);
            oracle => on_damage_oracle(felt);
            wisp => on_damage_wisp(felt);
            visage => on_damage_visage(felt);
            invoker => on_damage_invoker(felt);
            kez => on_damage_kez(felt);
            _ of viper => on_damage_corrosive_skin(felt);
        }
        self.steal_spell_life(felt);
        self.break_on_blows(felt);
        if in_play!(self, templar_assassin) {
            for blow in felt.iter().filter(|blow| blow.amount > 0 && !blow.removal) {
                self.reset_inner_peace(blow.target);
            }
        }
        for_heroes! { self;
            slark => on_neutral_damage_slark(felt);
        }
        self.damp_rune_regeneration(felt);
        self.rouse_camps(felt);
        self.owe_backdoor(felt);
        self.credit_damage(felt);
        for_heroes! { self;
            _ of death_prophet => record_exorcism_damage(felt);
        }
        self.note_thunderhide_damage(felt);
        for_heroes! { self;
            gyrocopter => on_damage_gyrocopter(felt);
            _ of skywrath_mage => on_damage_skywrath_mage(felt);
            _ of wraith_king => on_damage_wraith_king(felt);
            juggernaut => on_damage_juggernaut(felt);
            shadow_shaman => on_damage_shadow_shaman(felt);
            _ of undying => on_damage_undying_bite(felt);
        }
        self.apply_dominate_damage_cooldown(felt);
        for_heroes! { self;
            wave5a of ogre_magi => on_damage_ogre_magi(felt);
            abaddon => on_damage_abaddon(felt);
            lina => on_damage_lina(felt);
            jakiro => run_damage_bonus(felt, Self::on_damage_jakiro);
            primal_beast => on_damage_primal_beast(felt);
            nyx of nyx_assassin => on_damage_nyx_assassin(felt);
            hoodwink => on_damage_hoodwink(felt);
            kunkka => on_damage_kunkka(felt);
            pugna => on_damage_pugna(felt);
            faceless_void => on_damage_faceless_void(felt);
            bane => on_damage_bane(felt);
            chen => on_damage_chen_recall(felt);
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
        for_heroes! { self;
            _ of ursa => on_attack_missed_ursa(&missed);
        }
        if in_play!(self, _ of zeus) {
            for miss in &missed {
                if let Some(attacker) = miss.source {
                    self.on_attack_missed_zeus(attacker, miss.target);
                }
            }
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
        let mut hits = std::mem::take(&mut self.hits);
        let (orphans, triggers) = self.settle_hit_queue(&mut hits);
        debug_assert!(self.hits.is_empty(), "a settling blow queues beside it");
        self.hits = hits;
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

    /// What changes the waiting blows before they are felt: Mistwoods Wayfarer's filter and Brain
    /// Drain.
    pub fn prepare_hits(&mut self) {
        self.filter_mistwoods_wayfarer_hits();
        for_heroes! { self;
            _ of silencer => amplify_silenced_damage();
        }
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
            let (orphans, triggers) = self.settle_hit_queue(&mut secondary);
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
    pub fn apply_hit_triggers(&mut self, triggers: Vec<HitTrigger>) {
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
                HitTrigger::BorrowedTimeHeal(hero, healed) => {
                    self.tell_borrowed_time_heal(hero, healed)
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
                HitTrigger::AbilityProc {
                    ability,
                    carrier,
                    target,
                } => self.tell_ability_proc(ability, carrier, target),
                HitTrigger::ManaBreakEmpowered {
                    attacker,
                    target,
                    debuff_ticks,
                } => self.apply_empowered_mana_break_debuff(attacker, target, debuff_ticks),
                HitTrigger::MagicBlock {
                    item,
                    carrier,
                    attacker,
                } => {
                    self.tell_item_proc(item, carrier, attacker);
                }
                // The wait began as the blow landed, before the next one met the item.
                HitTrigger::ImpactWait { .. } => {}
            }
        }
    }

    fn amplify_silenced_damage(&mut self) {
        // Silencer Brain Drain ("Suffer in Silence"): deal bonus damage to silenced targets
        // and take reduced damage from silenced attackers.
        for i in 0..self.hits.len() {
            let hit = self.hits[i];
            let Some(src) = hit.source.filter(|_| !hit.removal) else {
                continue;
            };
            if !self.foes(src, hit.target) {
                continue;
            }
            let mut amount = hit.amount;
            let raised_bp = self.brain_drain_damage_bp(src);
            if raised_bp > 0 && self.silenced(hit.target) {
                amount = amount.basis_points(rules::NOMINAL_BP + raised_bp);
            }
            let cut_bp = self.brain_drain_damage_bp(hit.target);
            if cut_bp > 0 && self.silenced(src) {
                amount = amount.basis_points(rules::NOMINAL_BP - cut_bp);
            }
            self.hits[i].amount = amount;
        }
    }
}

pub fn settle_summon_stats(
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

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn hot_struct_size_ceilings() {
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
}
