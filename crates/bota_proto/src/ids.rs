//! Identifiers and small enumerations used across every message.

use serde::{Deserialize, Serialize};

/// A handle to an entity in the world: a unit, a projectile or an item on the
/// ground.
///
/// A handle to a dead entity never becomes valid again. Meaningful only within
/// the match that issued it and, in a view through one side's eyes, only to
/// that side (see the [`contract`](crate::contract)).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    /// The side's own count, or in a view of everything the simulation's slot.
    pub idx: u32,
    /// Zero in a side's own handles; in a view of everything, the slot's
    /// generation, bumped every time the slot is reused and never zero.
    pub generation: u32,
}

/// A seat in the match, `0..` the number of seats.
///
/// Fixed for the whole match, so it is usable as an array index.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId(pub u8);

/// A side of the map, or nobody's side.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Team {
    /// The side spawning in the lower left corner.
    Radiant,
    /// The side spawning in the upper right corner.
    Dire,
    /// The jungle's own: hostile to both sides. No seat plays for it.
    Neutral,
}

impl Team {
    /// The side across the map; the jungle's own is nobody's enemy side.
    pub const fn enemy(self) -> Team {
        match self {
            Team::Radiant => Team::Dire,
            Team::Dire => Team::Radiant,
            Team::Neutral => Team::Neutral,
        }
    }
}

/// Selects one of the playable heroes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HeroId(pub u16);

impl HeroId {
    /// Pudge, the butcher.
    pub const PUDGE: HeroId = HeroId(0);
    /// Shadow Fiend, the nevermore.
    pub const SHADOW_FIEND: HeroId = HeroId(1);
    /// Sven, the rogue knight.
    pub const SVEN: HeroId = HeroId(2);
    /// Lion, the demon witch.
    pub const LION: HeroId = HeroId(3);
    /// Queen of Pain, Akasha.
    pub const QUEEN_OF_PAIN: HeroId = HeroId(4);
    /// Axe, Mogul Khan.
    pub const AXE: HeroId = HeroId(5);
    /// Witch Doctor, Zharvakko.
    pub const WITCH_DOCTOR: HeroId = HeroId(6);
    /// Earthshaker, Raigor Stonehoof.
    pub const EARTHSHAKER: HeroId = HeroId(7);
    /// Necrophos, Rotund'jere.
    pub const NECROPHOS: HeroId = HeroId(8);
    /// Sniper, Kardel Sharpeye.
    pub const SNIPER: HeroId = HeroId(9);
    /// Tidehunter, Leviathan.
    pub const TIDEHUNTER: HeroId = HeroId(10);
    /// Viper, the Netherdrake.
    pub const VIPER: HeroId = HeroId(11);
    /// Death Prophet, Krobelus.
    pub const DEATH_PROPHET: HeroId = HeroId(12);
    /// Riki, the Stealth Assassin.
    pub const RIKI: HeroId = HeroId(13);
    /// Slark, the Nightcrawler.
    pub const SLARK: HeroId = HeroId(14);
    /// Gyrocopter, Aurel.
    pub const GYROCOPTER: HeroId = HeroId(15);
    /// Razor, the Lightning Revenant.
    pub const RAZOR: HeroId = HeroId(16);
    /// Crystal Maiden, Rylai.
    pub const CRYSTAL_MAIDEN: HeroId = HeroId(17);
    /// Skywrath Mage, Dragonus.
    pub const SKYWRATH_MAGE: HeroId = HeroId(18);
    /// Luna, the Moon Rider.
    pub const LUNA: HeroId = HeroId(19);
    /// Wraith King, Ostarion.
    pub const WRAITH_KING: HeroId = HeroId(20);
    /// Juggernaut, Yurnero.
    pub const JUGGERNAUT: HeroId = HeroId(21);
    /// Zeus, the Lord of Heaven.
    pub const ZEUS: HeroId = HeroId(22);
    /// Lich, Ethreain.
    pub const LICH: HeroId = HeroId(23);
    /// Anti-Mage, Magina.
    pub const ANTIMAGE: HeroId = HeroId(24);
    /// Phantom Assassin, Mortred.
    pub const PHANTOM_ASSASSIN: HeroId = HeroId(25);
    pub const SHADOW_SHAMAN: HeroId = HeroId(26);
    pub const MARS: HeroId = HeroId(27);
    /// Legion Commander, Tresdin.
    pub const LEGION_COMMANDER: HeroId = HeroId(28);
    /// Ursa, Ulfsaar.
    pub const URSA: HeroId = HeroId(29);
    /// Spirit Breaker, Barathrum.
    pub const SPIRIT_BREAKER: HeroId = HeroId(30);
    /// Dazzle, the Shadow Priest.
    pub const DAZZLE: HeroId = HeroId(31);
    /// Dragon Knight, Davion.
    pub const DRAGON_KNIGHT: HeroId = HeroId(32);
    /// Undying, the Almighty Dirge.
    pub const UNDYING: HeroId = HeroId(33);
    /// Night Stalker, Balanar.
    pub const NIGHT_STALKER: HeroId = HeroId(34);
    /// Warlock, Demnok Lannik.
    pub const WARLOCK: HeroId = HeroId(35);
    /// Chaos Knight, Nessaj.
    pub const CHAOS_KNIGHT: HeroId = HeroId(36);
    /// Ogre Magi, Aggron Stonebreak.
    pub const OGRE_MAGI: HeroId = HeroId(37);
    pub const VENOMANCER: HeroId = HeroId(38);
    pub const BOUNTY_HUNTER: HeroId = HeroId(39);
    /// Abaddon, Lord of Avernus.
    pub const ABADDON: HeroId = HeroId(40);
    /// Drow Ranger, Traxex.
    pub const DROW_RANGER: HeroId = HeroId(41);
    /// Lina, the Slayer.
    pub const LINA: HeroId = HeroId(42);
    /// Omniknight, Purist Thunderwrath.
    pub const OMNIKNIGHT: HeroId = HeroId(43);
    /// Vengeful Spirit, Shendelzare.
    pub const VENGEFUL_SPIRIT: HeroId = HeroId(44);
    /// Jakiro, the Twin Head Dragon.
    pub const JAKIRO: HeroId = HeroId(45);
    pub const TUSK: HeroId = HeroId(46);
    pub const SNAPFIRE: HeroId = HeroId(47);
    pub const DAWNBREAKER: HeroId = HeroId(48);
    pub const PRIMAL_BEAST: HeroId = HeroId(49);
    pub const DARK_SEER: HeroId = HeroId(50);
    pub const HUSKAR: HeroId = HeroId(51);
    pub const MEDUSA: HeroId = HeroId(52);
    pub const CENTAUR: HeroId = HeroId(53);
    pub const BLOODSEEKER: HeroId = HeroId(54);
    pub const SLARDAR: HeroId = HeroId(55);
    pub const LESHRAC: HeroId = HeroId(56);
    pub const BRISTLEBACK: HeroId = HeroId(57);
    /// Muerta, the dead reckoning.
    pub const MUERTA: HeroId = HeroId(58);
    /// Alchemist, Razzil Darkbrew.
    pub const ALCHEMIST: HeroId = HeroId(59);
    /// Windranger, Lyralei.
    pub const WINDRUNNER: HeroId = HeroId(60);
    /// Lifestealer, N'aix.
    pub const LIFE_STEALER: HeroId = HeroId(61);
    /// Magnus, the Magnoceros.
    pub const MAGNATAUR: HeroId = HeroId(62);
    /// Nyx Assassin, the Zealot Scarab.
    pub const NYX_ASSASSIN: HeroId = HeroId(63);
    /// Ancient Apparition, Kaldr.
    pub const ANCIENT_APPARITION: HeroId = HeroId(64);
    /// Disruptor, the Stormcrafter.
    pub const DISRUPTOR: HeroId = HeroId(65);
    /// Tiny (`npc_dota_hero_tiny`).
    pub const TINY: HeroId = HeroId(66);
    /// Hoodwink (`npc_dota_hero_hoodwink`).
    pub const HOODWINK: HeroId = HeroId(67);
    /// Kunkka, the Admiral.
    pub const KUNKKA: HeroId = HeroId(68);
    /// Sand King, Crixalis.
    pub const SAND_KING: HeroId = HeroId(69);
    /// Pugna, the Oblivion.
    pub const PUGNA: HeroId = HeroId(70);
    /// Dark Willow, Mireska Sunbreeze.
    pub const DARK_WILLOW: HeroId = HeroId(71);
    /// Storm Spirit (`npc_dota_hero_storm_spirit`).
    pub const STORM_SPIRIT: HeroId = HeroId(72);
    /// Doom (`npc_dota_hero_doom_bringer`).
    pub const DOOM_BRINGER: HeroId = HeroId(73);
    /// Mirana, the Princess of the Moon.
    pub const MIRANA: HeroId = HeroId(74);
    /// Enigma, the Consumer of Worlds.
    pub const ENIGMA: HeroId = HeroId(75);
    /// Timbersaw, Rizzrack (`npc_dota_hero_shredder`).
    pub const SHREDDER: HeroId = HeroId(76);
    /// Silencer, Nortrom (`npc_dota_hero_silencer`).
    pub const SILENCER: HeroId = HeroId(77);
    /// Outworld Destroyer, Harbinger.
    pub const OBSIDIAN_DESTROYER: HeroId = HeroId(78);
    /// Winter Wyvern, Auroth.
    pub const WINTER_WYVERN: HeroId = HeroId(79);
    /// Weaver, Skitskurr.
    pub const WEAVER: HeroId = HeroId(80);
    /// Shadow Demon, Eredar.
    pub const SHADOW_DEMON: HeroId = HeroId(81);
    /// Faceless Void, Darkterror.
    pub const FACELESS_VOID: HeroId = HeroId(82);
    /// Nature's Prophet, Furion.
    pub const FURION: HeroId = HeroId(83);
    /// Clinkz, the Bone Fletcher.
    pub const CLINKZ: HeroId = HeroId(84);
    /// Clockwerk, Rattletrap.
    pub const RATTLETRAP: HeroId = HeroId(85);
    /// Bane, Atropos.
    pub const BANE: HeroId = HeroId(86);
    /// Spectre, Mercurial.
    pub const SPECTRE: HeroId = HeroId(87);
    /// Templar Assassin, Lanaya.
    pub const TEMPLAR_ASSASSIN: HeroId = HeroId(88);
    /// Puck, the Faerie Dragon.
    pub const PUCK: HeroId = HeroId(89);
    /// Batrider.
    pub const BATRIDER: HeroId = HeroId(90);
    /// Treant Protector, Rooftrellen.
    pub const TREANT: HeroId = HeroId(91);
    /// Enchantress, Aiushtha.
    pub const ENCHANTRESS: HeroId = HeroId(92);
    /// Underlord, Vrogros.
    pub const ABYSSAL_UNDERLORD: HeroId = HeroId(93);
    /// Ember Spirit, Xin.
    pub const EMBER_SPIRIT: HeroId = HeroId(94);
    /// Void Spirit, Inai.
    pub const VOID_SPIRIT: HeroId = HeroId(95);
    /// Phoenix, Icarus.
    pub const PHOENIX: HeroId = HeroId(96);
    /// Pangolier, Donté Panlin.
    pub const PANGOLIER: HeroId = HeroId(97);
    /// Marci.
    pub const MARCI: HeroId = HeroId(98);
    /// Grimstroke.
    pub const GRIMSTROKE: HeroId = HeroId(99);
    /// Monkey King, Sun Wukong.
    pub const MONKEY_KING: HeroId = HeroId(100);
    /// Troll Warlord, Jah'rakal.
    pub const TROLL_WARLORD: HeroId = HeroId(101);
    /// Phantom Lancer, Azwraith.
    pub const PHANTOM_LANCER: HeroId = HeroId(102);
    /// Terrorblade, the Demon Marauder.
    pub const TERRORBLADE: HeroId = HeroId(103);
    pub const NAGA_SIREN: HeroId = HeroId(104);
    pub const LYCAN: HeroId = HeroId(105);
    /// Beastmaster, Karroch.
    pub const BEASTMASTER: HeroId = HeroId(106);
    /// Broodmother, Black Arachnia.
    pub const BROODMOTHER: HeroId = HeroId(107);
    /// Techies, Squee, Spleen, and Spoon.
    pub const TECHIES: HeroId = HeroId(108);
    /// Tinker, Boush.
    pub const TINKER: HeroId = HeroId(109);
    /// Keeper of the Light, Ezalor.
    pub const KEEPER_OF_THE_LIGHT: HeroId = HeroId(110);
    /// Elder Titan, the Worldsmith.
    pub const ELDER_TITAN: HeroId = HeroId(111);
    /// Ringmaster, Cogliostro Kettle.
    pub const RINGMASTER: HeroId = HeroId(112);
    /// Largo, the Bard.
    pub const LARGO: HeroId = HeroId(113);
    /// Oracle, Nerif.
    pub const ORACLE: HeroId = HeroId(114);
    /// Io, the Guardian Wisp.
    pub const WISP: HeroId = HeroId(115);
    /// Earth Spirit, Kaolin.
    pub const EARTH_SPIRIT: HeroId = HeroId(116);
    /// Visage, the Bound Form of Necro'lic.
    pub const VISAGE: HeroId = HeroId(117);
    /// Invoker, the Arsenal Magus.
    pub const INVOKER: HeroId = HeroId(118);
    /// Kez, the Raven's Blade.
    pub const KEZ: HeroId = HeroId(119);
    /// Morphling, the Waveform.
    pub const MORPHLING: HeroId = HeroId(120);
    /// Rubick, the Grand Magus.
    pub const RUBICK: HeroId = HeroId(121);
    /// Arc Warden, Zet.
    pub const ARC_WARDEN: HeroId = HeroId(122);
    /// Lone Druid, Sylla.
    pub const LONE_DRUID: HeroId = HeroId(123);
    /// Chen, the Holy Knight.
    pub const CHEN: HeroId = HeroId(124);
    /// Brewmaster, Mangix.
    pub const BREWMASTER: HeroId = HeroId(125);
    /// Meepo, the Geomancer.
    pub const MEEPO: HeroId = HeroId(126);
}

/// Selects one kind of neutral creep: what it is called, how it looks and
/// what it can do. Neutral creeps are [`UnitKind::CreepNeutral`]; this tells
/// them apart.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NeutralId(pub u16);

/// Selects one specific ability, independent of which hero owns it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilityId(pub u16);

impl AbilityId {
    /// An empty projected slot reserved for an ability that is currently unavailable.
    pub const EMPTY: AbilityId = AbilityId(u16::MAX);

    /// Pudge's hook.
    pub const MEAT_HOOK: AbilityId = AbilityId(0);
    /// Pudge's rot: a toggle that burns everything near, its owner included.
    pub const ROT: AbilityId = AbilityId(1);
    /// Pudge's flesh heap: what he keeps of every enemy hero that falls near
    /// him.
    pub const FLESH_HEAP: AbilityId = AbilityId(2);
    /// Pudge's dismember: holds one unit and eats it.
    pub const DISMEMBER: AbilityId = AbilityId(3);
    /// A courier's burst of speed.
    pub const BURST: AbilityId = AbilityId(4);
    /// A courier putting back what it carries.
    pub const RETURN_ITEMS: AbilityId = AbilityId(5);
    /// A courier taking what waits in the stash.
    pub const TAKE_STASH: AbilityId = AbilityId(6);
    /// A courier handing over what it carries.
    pub const DELIVER: AbilityId = AbilityId(7);
    /// A courier's shield, which nothing gets through.
    pub const SHIELD: AbilityId = AbilityId(8);
    /// Shadow Fiend's nearest raze.
    pub const RAZE_NEAR: AbilityId = AbilityId(9);
    /// Shadow Fiend's middle raze.
    pub const RAZE_MID: AbilityId = AbilityId(10);
    /// Shadow Fiend's farthest raze.
    pub const RAZE_FAR: AbilityId = AbilityId(11);
    /// Shadow Fiend's requiem: a line for each soul gathered, which it does not
    /// spend.
    pub const REQUIEM: AbilityId = AbilityId(12);
    /// Shadow Fiend's necromastery: a soul kept of everything he brings down.
    /// Innate: it sits in no slot and is never learned.
    pub const NECROMASTERY: AbilityId = AbilityId(13);
    /// Shadow Fiend's presence: enemies standing near him wear less armor.
    pub const PRESENCE: AbilityId = AbilityId(14);
    /// Shadow Fiend's feast of souls: attacks and steps come faster for a while,
    /// and souls are taken from the enemies near him.
    pub const FEAST_OF_SOULS: AbilityId = AbilityId(15);
    /// Pudge's meat shield: damage taken is cut by a fixed amount for a while.
    pub const MEAT_SHIELD: AbilityId = AbilityId(77);
    /// Every hero's hidden `ability_capture`: a channel that takes an Outpost
    /// for its side. Never shown in a view: an attack order at an Outpost
    /// casts it.
    pub const CAPTURE: AbilityId = AbilityId(78);
    /// Every hero's hidden `ability_lamp_use`: a channel that lights a
    /// Watcher for its side, or puts out one the other side lit. Never shown
    /// in a view: an attack order at a Watcher casts it.
    pub const LAMP_USE: AbilityId = AbilityId(79);
    /// Every unit's hidden `twin_gate_portal_warp`: a channel at a Twin Gate
    /// that carries its caster to the other gate. Never shown in a view: an
    /// attack or move order at a Twin Gate casts it.
    pub const TWIN_GATE_WARP: AbilityId = AbilityId(87);
    /// Sven's Storm Hammer (`sven_storm_bolt`): a tracking bolt that damages
    /// and stuns enemies around the target.
    pub const STORM_BOLT: AbilityId = AbilityId(100);
    /// Sven's Great Cleave (`sven_great_cleave`): melee attacks cleave enemies
    /// in a trapezoid ahead of him.
    pub const GREAT_CLEAVE: AbilityId = AbilityId(101);
    /// Sven's Warcry (`sven_warcry`): immediate armor and movement speed buff
    /// to Sven and nearby allies.
    pub const WARCRY: AbilityId = AbilityId(102);
    /// Sven's God's Strength (`sven_gods_strength`): boosts base attack damage
    /// and grants slow resistance.
    pub const GODS_STRENGTH: AbilityId = AbilityId(103);
    /// Sven's Wrath of God (`sven_wrath_of_god`): innate bonus attack damage
    /// from Strength, scaling with hero level.
    pub const WRATH_OF_GOD: AbilityId = AbilityId(104);
    /// Lion's Earth Spike (`lion_impale`): a line or cone of rock spikes that
    /// damages and stuns enemies.
    pub const EARTH_SPIKE: AbilityId = AbilityId(105);
    /// Lion's Hex (`lion_voodoo`): instantly transforms an enemy into a frog.
    pub const HEX: AbilityId = AbilityId(106);
    /// Lion's Mana Drain (`lion_mana_drain`): channels to drain mana from
    /// enemies or transfer mana to allies.
    pub const MANA_DRAIN: AbilityId = AbilityId(107);
    /// Lion's Finger of Death (`lion_finger_of_death`): delayed magical burst
    /// with permanent kill stacks and empowered melee fist.
    pub const FINGER_OF_DEATH: AbilityId = AbilityId(108);
    /// Lion's To Hell and Back (`lion_to_hell_and_back`): innate debuff amp on
    /// kills/assists and spell amp on respawn.
    pub const TO_HELL_AND_BACK: AbilityId = AbilityId(109);
    /// Queen of Pain's Shadow Strike (`queenofpain_shadow_strike`): poisoned
    /// dagger dealing initial + periodic magical damage and decaying slow.
    pub const SHADOW_STRIKE: AbilityId = AbilityId(110);
    /// Queen of Pain's Blink (`queenofpain_blink`): short-distance teleport
    /// that disjoints projectiles.
    pub const QOP_BLINK: AbilityId = AbilityId(111);
    /// Queen of Pain's Scream of Pain (`queenofpain_scream_of_pain`): instant
    /// radial shriek launching non-disjointable homing projectiles.
    pub const SCREAM_OF_PAIN: AbilityId = AbilityId(112);
    /// Queen of Pain's Sonic Wave (`queenofpain_sonic_wave`): directional cone
    /// dealing Pure damage over time and knocking enemies back.
    pub const SONIC_WAVE: AbilityId = AbilityId(113);
    /// Queen of Pain's Succubus (`queenofpain_succubus`): innate proximity-scaled
    /// spell lifesteal that also applies to Pure damage.
    pub const SUCCUBUS: AbilityId = AbilityId(114);
    /// Axe's Berserker's Call (`axe_berserkers_call`): AoE taunt piercing debuff
    /// immunity and granting bonus armor.
    pub const BERSERKERS_CALL: AbilityId = AbilityId(115);
    /// Axe's Battle Hunger (`axe_battle_hunger`): Pure DoT with facing-away slow,
    /// removed on unit or building kill.
    pub const BATTLE_HUNGER: AbilityId = AbilityId(116);
    /// Axe's Counter Helix (`axe_counter_helix`): deterministic attack-counter
    /// Pure AoE spin.
    pub const COUNTER_HELIX: AbilityId = AbilityId(117);
    /// Axe's Culling Blade (`axe_culling_blade`): Pure execution threshold with
    /// hero-kill cooldown reset, allied boost, and permanent armor stacks.
    pub const CULLING_BLADE: AbilityId = AbilityId(118);
    /// Axe's One Man Army (`axe_one_man_army`): innate solo bonus Strength from armor.
    pub const ONE_MAN_ARMY: AbilityId = AbilityId(119);
    /// Witch Doctor's Paralyzing Cask (`witch_doctor_paralyzing_cask`): bouncing stun cask.
    pub const PARALYZING_CASK: AbilityId = AbilityId(120);
    /// Witch Doctor's Voodoo Restoration (`witch_doctor_voodoo_restoration`): toggleable allied heal aura.
    pub const VOODOO_RESTORATION: AbilityId = AbilityId(121);
    /// Witch Doctor's Maledict (`witch_doctor_maledict`): undispellable DoT with 4s lost-HP bursts.
    pub const MALEDICT: AbilityId = AbilityId(122);
    /// Witch Doctor's Voodoo Switcheroo (`witch_doctor_voodoo_switcheroo`): Shard-granted invulnerable ward form.
    pub const VOODOO_SWITCHEROO: AbilityId = AbilityId(123);
    /// Witch Doctor's Gris-Gris (`witch_doctor_gris_gris`): passive innate granting the Gris-Gris item.
    pub const GRIS_GRIS: AbilityId = AbilityId(124);
    /// Witch Doctor's Death Ward (`witch_doctor_death_ward`): channeled Pure-damage ward.
    pub const DEATH_WARD: AbilityId = AbilityId(125);
    /// Earthshaker's Fissure (`earthshaker_fissure`): impassable line wall, damage and stun.
    pub const FISSURE: AbilityId = AbilityId(126);
    /// Earthshaker's Enchant Totem (`earthshaker_enchant_totem`): empowered melee attack (Scepter leap + cleave).
    pub const ENCHANT_TOTEM: AbilityId = AbilityId(127);
    /// Earthshaker's Aftershock (`earthshaker_aftershock`): passive AoE stun and damage on ability casts.
    pub const AFTERSHOCK: AbilityId = AbilityId(128);
    /// Earthshaker's Echo Slam (`earthshaker_echo_slam`): AoE initial damage plus bouncing echoes.
    pub const ECHO_SLAM: AbilityId = AbilityId(129);
    /// Earthshaker's Slugger (`earthshaker_slugger`): passive innate launching slain enemies as projectiles.
    pub const SLUGGER: AbilityId = AbilityId(130);
    /// Necrophos's Death Pulse (`necrolyte_death_pulse`): area wave damaging enemies and healing allies.
    pub const DEATH_PULSE: AbilityId = AbilityId(131);
    /// Necrophos's Ghost Shroud (`necrolyte_ghost_shroud`): ethereal form with heal amp and slow aura.
    pub const GHOST_SHROUD: AbilityId = AbilityId(132);
    /// Necrophos's Heartstopper Aura (`necrolyte_heartstopper_aura`): periodic max-HP decay aura.
    pub const HEARTSTOPPER_AURA: AbilityId = AbilityId(133);
    /// Necrophos's Death Seeker (`necrolyte_death_seeker`): Shard-granted Death Pulse travel & ethereal.
    pub const DEATH_SEEKER: AbilityId = AbilityId(134);
    /// Necrophos's Sadist (`necrolyte_sadist`): innate kill-triggered stacking regen buff.
    pub const SADIST: AbilityId = AbilityId(135);
    /// Necrophos's Reaper's Scythe (`necrolyte_reapers_scythe`): stun + delayed missing-HP execute.
    pub const REAPERS_SCYTHE: AbilityId = AbilityId(136);
    /// Sniper's Shrapnel (`sniper_shrapnel`): charge-based AoE volley granting vision, DoT, and slow.
    pub const SHRAPNEL: AbilityId = AbilityId(137);
    /// Sniper's Headshot (`sniper_headshot`): passive attack proc dealing bonus damage, slow, and knockback.
    pub const HEADSHOT: AbilityId = AbilityId(138);
    /// Sniper's Take Aim (`sniper_take_aim`): passive attack range with active guaranteed Headshot, range, and vision.
    pub const TAKE_AIM: AbilityId = AbilityId(139);
    /// Sniper's Concussive Grenade (`sniper_concussive_grenade`): Shard-granted point AoE knockback, disarm, and slow.
    pub const CONCUSSIVE_GRENADE: AbilityId = AbilityId(140);
    /// Sniper's Keen Scope (`sniper_keen_scope`): innate bonus attack damage per 100 units of attack distance.
    pub const KEEN_SCOPE: AbilityId = AbilityId(141);
    /// Sniper's Assassinate (`sniper_assassinate`): long-range lock-on shot dealing attack + magical damage and stun.
    pub const ASSASSINATE: AbilityId = AbilityId(142);
    /// Tidehunter's Gush (`tidehunter_gush`): water bolt (or Scepter ground wave) slowing and reducing armor.
    pub const GUSH: AbilityId = AbilityId(143);
    /// Tidehunter's Kraken Shell (`tidehunter_kraken_shell`): passive damage block, strong dispel, and active boost.
    pub const KRAKEN_SHELL: AbilityId = AbilityId(144);
    /// Tidehunter's Anchor Smash (`tidehunter_anchor_smash`): instant AoE physical attack reducing base attack damage.
    pub const ANCHOR_SMASH: AbilityId = AbilityId(145);
    /// Tidehunter's Dead in the Water (`tidehunter_dead_in_the_water`): Shard-granted heavy anchor leash.
    pub const DEAD_IN_THE_WATER: AbilityId = AbilityId(146);
    /// Tidehunter's Ravage (`tidehunter_ravage`): expanding tentacle ring damaging and stunning enemies.
    pub const RAVAGE: AbilityId = AbilityId(147);
    /// Tidehunter's Leviathan's Catch (`tidehunter_leviathans_catch`): passive innate growing from hero kills and even levels.
    pub const LEVIATHANS_CATCH: AbilityId = AbilityId(148);
    /// Viper's Poison Attack (`viper_poison_attack`): stacking autocast attack modifier orb.
    pub const POISON_ATTACK: AbilityId = AbilityId(149);
    /// Viper's Nethertoxin (`viper_nethertoxin`): ramping magical DoT and attack-slow ground pool.
    pub const NETHERTOXIN: AbilityId = AbilityId(150);
    /// Viper's Corrosive Skin (`viper_corrosive_skin`): passive magic resist and damage retaliation.
    pub const CORROSIVE_SKIN: AbilityId = AbilityId(151);
    /// Viper's Nose Dive (`viper_nose_dive`): Scepter-granted dive releasing Nethertoxin and Corrosive Skin.
    pub const NOSE_DIVE: AbilityId = AbilityId(152);
    /// Viper's Predator (`viper_predator`): innate missing-HP physical attack damage.
    pub const PREDATOR: AbilityId = AbilityId(153);
    /// Viper's Viper Strike (`viper_viper_strike`): debuff-immunity-piercing DoT, decaying slow, and Break.
    pub const VIPER_STRIKE: AbilityId = AbilityId(154);
    /// Death Prophet's Crypt Swarm (`death_prophet_carrion_swarm`): expanding cone Magical wave.
    pub const CRYPT_SWARM: AbilityId = AbilityId(155);
    /// Death Prophet's Silence (`death_prophet_silence`): point-targeted AoE silence.
    pub const SILENCE: AbilityId = AbilityId(156);
    /// Death Prophet's Spirit Siphon (`death_prophet_spirit_siphon`): charge-based HP drain link.
    pub const SPIRIT_SIPHON: AbilityId = AbilityId(157);
    /// Death Prophet's Witchcraft (`death_prophet_witchcraft`): innate MS scaling and attack ghosts.
    pub const WITCHCRAFT: AbilityId = AbilityId(158);
    /// Death Prophet's Exorcism (`death_prophet_exorcism`): spirit swarm attacking nearby enemies.
    pub const EXORCISM: AbilityId = AbilityId(159);
    /// Riki's Smoke Screen (`riki_smoke_screen`): silence and miss cloud.
    pub const SMOKE_SCREEN: AbilityId = AbilityId(160);
    /// Riki's Blink Strike (`riki_blink_strike`): blink behind target unit.
    pub const BLINK_STRIKE: AbilityId = AbilityId(161);
    /// Riki's Tricks of the Trade (`riki_tricks_of_the_trade`): phased AoE backstab channel.
    pub const TRICKS_OF_THE_TRADE: AbilityId = AbilityId(162);
    /// Riki's Backstab (`riki_innate_backstab`): innate Agility-scaled rear attack damage.
    pub const RIKI_INNATE_BACKSTAB: AbilityId = AbilityId(163);
    /// Riki's Cloak and Dagger (`riki_backstab`): permanent invisibility and kill/assist bonus XP.
    pub const CLOAK_AND_DAGGER: AbilityId = AbilityId(164);
    /// Slark's Dark Pact (`slark_dark_pact`): delayed 10-pulse Strong Dispel and AoE Magical burst.
    pub const DARK_PACT: AbilityId = AbilityId(165);
    /// Slark's Pounce (`slark_pounce`): forward leap latching and leashing the first enemy hero hit.
    pub const POUNCE: AbilityId = AbilityId(166);
    /// Slark's Saltwater Shiv (`slark_saltwater_shiv`): autocast attack modifier stealing MS, HP regen, and restoration.
    pub const SALTWATER_SHIV: AbilityId = AbilityId(167);
    /// Slark's Depth Shroud (`slark_depth_shroud`): Shard-granted ground Shadow Dance cloud.
    pub const DEPTH_SHROUD: AbilityId = AbilityId(168);
    /// Slark's Essence Shift (`slark_essence_shift`): innate attribute drain and permanent kill Agility steal.
    pub const ESSENCE_SHIFT: AbilityId = AbilityId(169);
    /// Slark's Shadow Dance (`slark_shadow_dance`): undetectable shadow cloud and unseen Barracuda regen/MS.
    pub const SHADOW_DANCE: AbilityId = AbilityId(170);
    /// Gyrocopter's Rocket Barrage (`gyrocopter_rocket_barrage`): rapid nearby magical rockets.
    pub const ROCKET_BARRAGE: AbilityId = AbilityId(171);
    /// Gyrocopter's Homing Missile (`gyrocopter_homing_missile`): destroyable tracking stun missile.
    pub const HOMING_MISSILE: AbilityId = AbilityId(172);
    /// Gyrocopter's Flak Cannon (`gyrocopter_flak_cannon`): split-attack area barrage.
    pub const FLAK_CANNON: AbilityId = AbilityId(173);
    /// Gyrocopter's Afterburner (`gyrocopter_afterburner`): passive innate stacking MS on damage.
    pub const AFTERBURNER: AbilityId = AbilityId(174);
    /// Gyrocopter's Side Gunner (`gyrocopter_side_gunner_spawn_ability`): Scepter periodic auto-attack.
    pub const SIDE_GUNNER: AbilityId = AbilityId(175);
    /// Gyrocopter's Call Down (`gyrocopter_call_down`): delayed three-strike aerial barrage.
    pub const CALL_DOWN: AbilityId = AbilityId(176);
    /// Razor's Plasma Field (`razor_plasma_field`): expanding and contracting electric ring.
    pub const PLASMA_FIELD: AbilityId = AbilityId(177);
    /// Razor's Static Link (`razor_static_link`): continuous damage-draining leash.
    pub const STATIC_LINK: AbilityId = AbilityId(178);
    /// Razor's Storm Surge (`razor_storm_surge`): breakable reactive forked lightning passive.
    pub const STORM_SURGE: AbilityId = AbilityId(179);
    /// Razor's Unstable Current (`razor_unstable_current`): innate per-level movement speed bonus.
    pub const UNSTABLE_CURRENT: AbilityId = AbilityId(180);
    /// Razor's Eye of the Storm (`razor_eye_of_the_storm`): periodic armor-reducing lightning cloud.
    pub const EYE_OF_THE_STORM: AbilityId = AbilityId(181);
    /// Crystal Maiden's Crystal Nova (`crystal_maiden_crystal_nova`): AoE burst, slow, and flying vision.
    pub const CRYSTAL_NOVA: AbilityId = AbilityId(182);
    /// Crystal Maiden's Frostbite (`crystal_maiden_frostbite`): root, disarm, True Sight, and Magical DoT.
    pub const FROSTBITE: AbilityId = AbilityId(183);
    /// Crystal Maiden's Arcane Aura (`crystal_maiden_brilliance_aura`): global/proximity allied mana regen and self amp.
    pub const BRILLIANCE_AURA: AbilityId = AbilityId(184);
    /// Crystal Maiden's Crystal Clone (`crystal_maiden_crystal_clone`): Shard-granted slide and frozen statue.
    pub const CRYSTAL_CLONE: AbilityId = AbilityId(185);
    /// Crystal Maiden's Glacial Guard (`crystal_maiden_glacial_guard`): innate mana-to-physical-barrier passive.
    pub const GLACIAL_GUARD: AbilityId = AbilityId(186);
    /// Crystal Maiden's Freezing Field (`crystal_maiden_freezing_field`): channeled AoE ice explosions and slow.
    pub const FREEZING_FIELD: AbilityId = AbilityId(187);
    /// Crystal Maiden's Stop Freezing Field (`crystal_maiden_freezing_field_stop`): cancels Freezing Field.
    pub const FREEZING_FIELD_STOP: AbilityId = AbilityId(188);
    /// Skywrath Mage's Arcane Bolt (`skywrath_mage_arcane_bolt`): INT-scaling homing bolt.
    pub const ARCANE_BOLT: AbilityId = AbilityId(189);
    /// Skywrath Mage's Concussive Shot (`skywrath_mage_concussive_shot`): long-range homing AoE slow shot.
    pub const CONCUSSIVE_SHOT: AbilityId = AbilityId(190);
    /// Skywrath Mage's Ancient Seal (`skywrath_mage_ancient_seal`): single-target silence and magic resistance reduction.
    pub const ANCIENT_SEAL: AbilityId = AbilityId(191);
    /// Skywrath Mage's Shield of the Scion (`skywrath_mage_shield_of_the_scion`): innate magical barrier and INT stacks on hero spell damage.
    pub const SHIELD_OF_THE_SCION: AbilityId = AbilityId(192);
    /// Skywrath Mage's Mystic Flare (`skywrath_mage_mystic_flare`): AoE magical bombardment split among enemy heroes.
    pub const MYSTIC_FLARE: AbilityId = AbilityId(193);
    /// Luna's Lucent Beam (`luna_lucent_beam`): single-target magical nuke and mini-stun.
    pub const LUCENT_BEAM: AbilityId = AbilityId(194);
    /// Luna's Lunar Orbit (`luna_lunar_orbit`): revolving glaives dealing attack-scaled physical damage and reducing incoming damage.
    pub const LUNAR_ORBIT: AbilityId = AbilityId(195);
    /// Luna's Moon Glaives (`luna_moon_glaive`): passive bouncing physical attack glaives.
    pub const MOON_GLAIVE: AbilityId = AbilityId(196);
    /// Luna's Lunar Blessing (`luna_lunar_blessing`): innate aura granting attack damage and night vision.
    pub const LUNAR_BLESSING: AbilityId = AbilityId(197);
    /// Luna's Eclipse (`luna_eclipse`): repeated Lucent Beams on nearby enemies and temporary night.
    pub const ECLIPSE: AbilityId = AbilityId(198);
    /// Wraith King's Wraithfire Blast (`skeleton_king_hellfire_blast`): homing stun, slow, and Magical DoT.
    pub const WRAITHFIRE_BLAST: AbilityId = AbilityId(199);
    /// Wraith King's Bone Guard (`skeleton_king_bone_guard`): charge-based skeleton summons.
    pub const BONE_GUARD: AbilityId = AbilityId(200);
    /// Wraith King's Mortal Strike (`skeleton_king_mortal_strike`): cooldown-based critical strike and Shard curse.
    pub const MORTAL_STRIKE: AbilityId = AbilityId(201);
    /// Wraith King's Vampiric Spirit (`skeleton_king_vampiric_spirit`): innate lifesteal and Wraith death delay.
    pub const VAMPIRIC_SPIRIT: AbilityId = AbilityId(202);
    /// Wraith King's Reincarnation (`skeleton_king_reincarnation`): resurrection ultimate and AoE slow.
    pub const REINCARNATION: AbilityId = AbilityId(203);
    /// Juggernaut's Blade Fury (`juggernaut_blade_fury`): debuff-immune Magical spin.
    pub const BLADE_FURY: AbilityId = AbilityId(204);
    /// Juggernaut's Healing Ward (`juggernaut_healing_ward`): mobile percentage-HP healing ward summon.
    pub const HEALING_WARD: AbilityId = AbilityId(205);
    /// Juggernaut's Blade Dance (`juggernaut_blade_dance`): passive critical strike and L25 crit lifesteal.
    pub const BLADE_DANCE: AbilityId = AbilityId(206);
    /// Juggernaut's Bladeform (`juggernaut_bladeform`): innate stacking base Agility and movement speed.
    pub const BLADEFORM: AbilityId = AbilityId(207);
    /// Juggernaut's Omnislash (`juggernaut_omni_slash`): invulnerable multi-slash ultimate.
    pub const OMNISLASH: AbilityId = AbilityId(208);
    /// Zeus's Arc Lightning (`zuus_arc_lightning`): chain-bouncing lightning bolt.
    pub const ARC_LIGHTNING: AbilityId = AbilityId(209);
    /// Zeus's Lightning Bolt (`zuus_lightning_bolt`): unit/ground lightning strike with ministun and True Sight.
    pub const LIGHTNING_BOLT: AbilityId = AbilityId(210);
    /// Zeus's Heavenly Jump (`zuus_heavenly_jump`): forward hop shocking and slowing nearby enemies.
    pub const HEAVENLY_JUMP: AbilityId = AbilityId(211);
    /// Zeus's Nimbus (`zuus_cloud`): Scepter-granted global storm cloud firing Lightning Bolts.
    pub const NIMBUS: AbilityId = AbilityId(212);
    /// Zeus's Lightning Hands (`zuus_lightning_hands`): Shard-granted toggle attack speed and Arc Lightning proc.
    pub const LIGHTNING_HANDS: AbilityId = AbilityId(213);
    /// Zeus's Thundergod's Wrath (`zuus_thundergods_wrath`): global strike and True Sight on all enemy heroes.
    pub const THUNDERGODS_WRATH: AbilityId = AbilityId(214);
    /// Zeus's Static Field (`zuus_static_field`): innate current-HP% damage on ability hits.
    pub const STATIC_FIELD: AbilityId = AbilityId(215);
    /// Lich's Frost Blast (`lich_frost_nova`): unit-targeted burst + AoE damage and slow.
    pub const FROST_BLAST: AbilityId = AbilityId(216);
    /// Lich's Frost Shield (`lich_frost_shield`): allied attack damage reduction and periodic AoE slow/damage pulse.
    pub const FROST_SHIELD: AbilityId = AbilityId(217);
    /// Lich's Sinister Gaze (`lich_sinister_gaze`): channeled hypnotic pull and mana drain.
    pub const SINISTER_GAZE: AbilityId = AbilityId(218);
    /// Lich's Ice Spire (`lich_ice_spire`): Shard-granted icicle ward with slow aura and Chain Frost bounce anchor.
    pub const ICE_SPIRE: AbilityId = AbilityId(219);
    /// Lich's Death Charge (`lich_death_charge`): innate nearby-death mana restore and allied creep sacrifice.
    pub const DEATH_CHARGE: AbilityId = AbilityId(220);
    /// Lich's Chain Frost (`lich_chain_frost`): bouncing frost orb with escalating damage and slow.
    pub const CHAIN_FROST: AbilityId = AbilityId(221);
    /// Anti-Mage's Mana Break (`antimage_mana_break`): passive mana burn on attack.
    pub const MANA_BREAK: AbilityId = AbilityId(222);
    /// Anti-Mage's Blink (`antimage_blink`): short-distance teleport.
    pub const ANTIMAGE_BLINK: AbilityId = AbilityId(223);
    /// Anti-Mage's Counterspell (`antimage_counterspell`): passive magic resistance and active spell shield/reflect.
    pub const COUNTERSPELL: AbilityId = AbilityId(224);
    /// Anti-Mage's Persecutor (`antimage_persectur`): innate movement slow scaling with target's missing mana.
    pub const PERSECUTOR: AbilityId = AbilityId(225);
    /// Anti-Mage's Mana Void (`antimage_mana_void`): ministun and AoE damage per missing mana of primary target.
    pub const MANA_VOID: AbilityId = AbilityId(226);
    /// Phantom Assassin's Stifling Dagger (`phantom_assassin_stifling_dagger`): slowing dagger dealing attack + bonus damage.
    pub const STIFLING_DAGGER: AbilityId = AbilityId(227);
    /// Phantom Assassin's Phantom Strike (`phantom_assassin_phantom_strike`): unit-targeted blink granting attack speed and lifesteal.
    pub const PHANTOM_STRIKE: AbilityId = AbilityId(228);
    /// Phantom Assassin's Blur (`phantom_assassin_blur`): innate undetectable vanish and kill cooldown reduction.
    pub const BLUR: AbilityId = AbilityId(229);
    /// Phantom Assassin's Fan of Knives (`phantom_assassin_fan_of_knives`): Shard/Scepter AoE max-HP cut and Break.
    pub const FAN_OF_KNIVES: AbilityId = AbilityId(230);
    /// Phantom Assassin's Immaterial (`phantom_assassin_immaterial`): passive evasion.
    pub const IMMATERIAL: AbilityId = AbilityId(231);
    /// Phantom Assassin's Coup de Grace (`phantom_assassin_coup_de_grace`): passive critical strike via Deadly Focus.
    pub const COUP_DE_GRACE: AbilityId = AbilityId(232);
    pub const ETHER_SHOCK: AbilityId = AbilityId(233);
    pub const SHADOW_SHAMAN_VOODOO: AbilityId = AbilityId(234);
    pub const SHACKLES: AbilityId = AbilityId(235);
    pub const FOWL_PLAY: AbilityId = AbilityId(236);
    pub const URNACONDA: AbilityId = AbilityId(237);
    pub const MASS_SERPENT_WARD: AbilityId = AbilityId(238);
    pub const MARS_SPEAR: AbilityId = AbilityId(239);
    pub const GODS_REBUKE: AbilityId = AbilityId(240);
    pub const BULWARK: AbilityId = AbilityId(241);
    pub const DAUNTLESS: AbilityId = AbilityId(242);
    pub const ARENA_OF_BLOOD: AbilityId = AbilityId(243);
    /// Legion Commander's Overwhelming Odds (`legion_commander_overwhelming_odds`): AoE Magical nuke, attack speed, and Shard barrier.
    pub const OVERWHELMING_ODDS: AbilityId = AbilityId(244);
    /// Legion Commander's Press the Attack (`legion_commander_press_the_attack`): allied Strong Dispel, HP regen, and movement speed.
    pub const PRESS_THE_ATTACK: AbilityId = AbilityId(245);
    /// Legion Commander's Moment of Courage (`legion_commander_moment_of_courage`): counterattack lifesteal passive.
    pub const MOMENT_OF_COURAGE: AbilityId = AbilityId(246);
    /// Legion Commander's Outfight Them! (`legion_commander_outfight_them`): innate armor buff on allied ability casts.
    pub const OUTFIGHT_THEM: AbilityId = AbilityId(247);
    /// Legion Commander's Duel (`legion_commander_duel`): mutual forced-attack ultimate granting permanent damage on victory.
    pub const DUEL: AbilityId = AbilityId(248);
    /// Ursa's Earthshock (`ursa_earthshock`): forward hop, AoE Magical damage, slow, and Shard Fury Swipes stacks.
    pub const EARTHSHOCK: AbilityId = AbilityId(249);
    /// Ursa's Overpower (`ursa_overpower`): fixed-charge max attack speed and slow resistance buff.
    pub const OVERPOWER: AbilityId = AbilityId(250);
    /// Ursa's Fury Swipes (`ursa_fury_swipes`): stacking physical bonus damage per attack.
    pub const FURY_SWIPES: AbilityId = AbilityId(251);
    /// Ursa's Maul (`ursa_maul`): innate bonus attack damage from current HP.
    pub const MAUL: AbilityId = AbilityId(252);
    /// Ursa's Enrage (`ursa_enrage`): Strong Dispel, incoming damage reduction, and status resistance.
    pub const URSA_ENRAGE: AbilityId = AbilityId(253);
    /// Spirit Breaker's Charge of Darkness (`spirit_breaker_charge_of_darkness`).
    pub const CHARGE_OF_DARKNESS: AbilityId = AbilityId(254);
    /// Spirit Breaker's Bulldoze (`spirit_breaker_bulldoze`).
    pub const BULLDOZE: AbilityId = AbilityId(255);
    /// Spirit Breaker's Greater Bash (`spirit_breaker_greater_bash`).
    pub const GREATER_BASH: AbilityId = AbilityId(256);
    /// Spirit Breaker's Planar Pocket (`spirit_breaker_planar_pocket`).
    pub const PLANAR_POCKET: AbilityId = AbilityId(257);
    /// Spirit Breaker's Empowering Haste innate (`spirit_breaker_bull_rush`).
    pub const BULL_RUSH: AbilityId = AbilityId(258);
    /// Spirit Breaker's Nether Strike (`spirit_breaker_nether_strike`).
    pub const NETHER_STRIKE: AbilityId = AbilityId(259);
    /// Dazzle's Poison Touch (`dazzle_poison_touch`).
    pub const POISON_TOUCH: AbilityId = AbilityId(260);
    /// Dazzle's Shallow Grave (`dazzle_shallow_grave`).
    pub const SHALLOW_GRAVE: AbilityId = AbilityId(261);
    /// Dazzle's Shadow Wave (`dazzle_shadow_wave`).
    pub const SHADOW_WAVE: AbilityId = AbilityId(262);
    /// Dazzle's Through the Realm (`dazzle_through_the_realm`).
    pub const THROUGH_THE_REALM: AbilityId = AbilityId(263);
    /// Dazzle's Weave innate (`dazzle_innate_weave`).
    pub const INNATE_WEAVE: AbilityId = AbilityId(264);
    /// Dazzle's Nothl Projection (`dazzle_nothl_projection`).
    pub const NOTHL_PROJECTION: AbilityId = AbilityId(265);
    /// Dazzle's End Projection (`dazzle_nothl_projection_end`).
    pub const NOTHL_PROJECTION_END: AbilityId = AbilityId(266);
    /// Dragon Knight's Breathe Fire (`dragon_knight_breathe_fire`): cone Magical wave reducing enemy attack damage.
    pub const BREATHE_FIRE: AbilityId = AbilityId(267);
    /// Dragon Knight's Dragon Tail (`dragon_knight_dragon_tail`): melee stun (or 500-range homing projectile in Elder Dragon Form).
    pub const DRAGON_TAIL: AbilityId = AbilityId(268);
    /// Dragon Knight's Wyrm's Wrath (`dragon_knight_wyrms_wrath`): passive AoE radius bonus and bonus Magical attack damage.
    pub const WYRMS_WRATH: AbilityId = AbilityId(269);
    /// Dragon Knight's Fireball (`dragon_knight_fireball`): Shard-granted ground burn zone with lingering Magical DoT.
    pub const FIREBALL: AbilityId = AbilityId(270);
    /// Dragon Knight's Dragon Blood (`dragon_knight_dragon_blood`): innate bonus armor and HP regen (1.5x during Elder Dragon Form).
    pub const DRAGON_BLOOD: AbilityId = AbilityId(271);
    /// Dragon Knight's Elder Dragon Form (`dragon_knight_elder_dragon_form`): ranged dragon transformation with Corrosive Breath, Splash, and Frost Breath.
    pub const ELDER_DRAGON_FORM: AbilityId = AbilityId(272);
    /// Undying's Decay (`undying_decay`): AoE Magical damage (2x vs creeps) and temporary Strength steal from enemy heroes.
    pub const DECAY: AbilityId = AbilityId(273);
    /// Undying's Soul Rip (`undying_soul_rip`): unit-targeted Magical nuke or ally/Tombstone heal scaled by nearby units.
    pub const SOUL_RIP: AbilityId = AbilityId(274);
    /// Undying's Tombstone (`undying_tombstone`): summons a Tombstone that periodically spawns Deathlust Zombies (and bunkers an ally with Shard).
    pub const TOMBSTONE: AbilityId = AbilityId(275);
    /// Undying's Undying Bite (`undying_bite`): lunge attack dealing Physical damage and spawning a Zombie.
    pub const UNDYING_BITE: AbilityId = AbilityId(276);
    /// Undying's Ceaseless Dirge (`undying_ceaseless_dirge`): innate rapid fountain respawn on death with 480s cooldown.
    pub const CEASELESS_DIRGE: AbilityId = AbilityId(277);
    /// Undying's Flesh Golem (`undying_flesh_golem`): percentage Strength amplification, MS bonus, and plague/zombie on attack.
    pub const FLESH_GOLEM: AbilityId = AbilityId(278);
    /// Night Stalker's Void (`night_stalker_void`): magical nuke, slow, and night ministun (Shard AoE).
    pub const VOID: AbilityId = AbilityId(279);
    /// Night Stalker's Crippling Fear (`night_stalker_crippling_fear`): silence and DPS aura around caster.
    pub const CRIPPLING_FEAR: AbilityId = AbilityId(280);
    /// Night Stalker's Midnight Feast (`night_stalker_midnight_feast`): creep devour and passive attack heal.
    pub const MIDNIGHT_FEAST: AbilityId = AbilityId(281);
    /// Night Stalker's Hunter in the Night (`night_stalker_hunter_in_the_night`): innate night MS/AS/status resist.
    pub const HUNTER_IN_THE_NIGHT: AbilityId = AbilityId(282);
    /// Night Stalker's Dark Ascension (`night_stalker_darkness`): forced night, flying movement/vision, bonus damage.
    pub const DARK_ASCENSION: AbilityId = AbilityId(283);
    /// Warlock's Fatal Bonds (`warlock_fatal_bonds`): links enemies to share damage taken.
    pub const FATAL_BONDS: AbilityId = AbilityId(284);
    /// Warlock's Shadow Word (`warlock_shadow_word`): AoE ally heal and enemy magical DoT.
    pub const SHADOW_WORD: AbilityId = AbilityId(285);
    /// Warlock's Upheaval (`warlock_upheaval`): channeled ramping AoE slow, magical DoT, and Shard Imps.
    pub const UPHEAVAL: AbilityId = AbilityId(286);
    /// Warlock's Eldritch Summoning (`warlock_eldritch_summoning`): innate spawning exploding Minor Imps.
    pub const ELDRITCH_SUMMONING: AbilityId = AbilityId(287);
    /// Warlock's Chaotic Offering (`warlock_rain_of_chaos`): BKB-piercing AoE stun and Warlock Golem summon.
    pub const CHAOTIC_OFFERING: AbilityId = AbilityId(288);
    /// Chaos Knight's Chaos Bolt (`chaos_knight_chaos_bolt`): inverse-proportional random stun and Magical damage projectile.
    pub const CHAOS_BOLT: AbilityId = AbilityId(289);
    /// Chaos Knight's Reality Rift (`chaos_knight_reality_rift`): pulls caster, illusions, and target together with armor reduction.
    pub const REALITY_RIFT: AbilityId = AbilityId(290);
    /// Chaos Knight's Chaos Strike (`chaos_knight_chaos_strike`): passive chance-based critical strike with lifesteal.
    pub const CHAOS_STRIKE: AbilityId = AbilityId(291);
    /// Chaos Knight's Armageddon (`chaos_knight_armageddon`): innate movement speed build-up and directional charge with illusions.
    pub const ARMAGEDDON: AbilityId = AbilityId(292);
    /// Chaos Knight's Phantasm (`chaos_knight_phantasm`): brief invulnerability, Basic Dispel, and Strong Illusions.
    pub const PHANTASM: AbilityId = AbilityId(293);
    /// Chaos Knight's Armageddon cancel sub-ability (`chaos_knight_armageddons_flank_end`).
    pub const ARMAGEDDON_END: AbilityId = AbilityId(294);
    /// Ogre Magi's Fireblast (`ogre_magi_fireblast`): instant stun and Magical damage.
    pub const FIREBLAST: AbilityId = AbilityId(295);
    /// Ogre Magi's Ignite (`ogre_magi_ignite`): slowing Magical DoT projectile with secondary target.
    pub const IGNITE: AbilityId = AbilityId(296);
    /// Ogre Magi's Bloodlust (`ogre_magi_bloodlust`): friendly movement and attack speed buff (supports buildings).
    pub const BLOODLUST: AbilityId = AbilityId(297);
    /// Ogre Magi's Unrefined Fireblast (`ogre_magi_unrefined_fireblast`): Scepter stun and STR-scaling Magical damage costing % current mana.
    pub const UNREFINED_FIREBLAST: AbilityId = AbilityId(298);
    /// Ogre Magi's Fire Shield (`ogre_magi_smash`): Shard friendly layered attack-damage reduction shield firing retaliatory fireballs.
    pub const FIRE_SHIELD: AbilityId = AbilityId(299);
    /// Ogre Magi's Dumb Luck (`ogre_magi_dumb_luck`): innate 0 INT with Strength granting max mana and mana regen.
    pub const DUMB_LUCK: AbilityId = AbilityId(300);
    /// Ogre Magi's Multicast (`ogre_magi_multicast`): passive chance to repeat cast spells and targeted offensive items.
    pub const MULTICAST: AbilityId = AbilityId(301);
    pub const VENOMOUS_GALE: AbilityId = AbilityId(302);
    pub const SNAKEBITE: AbilityId = AbilityId(303);
    pub const PLAGUE_WARD: AbilityId = AbilityId(304);
    pub const POISON_STING: AbilityId = AbilityId(305);
    pub const NOXIOUS_PLAGUE: AbilityId = AbilityId(306);
    pub const SHURIKEN_TOSS: AbilityId = AbilityId(307);
    pub const JINADA: AbilityId = AbilityId(308);
    pub const SHADOW_WALK: AbilityId = AbilityId(309);
    pub const FRIENDLY_SHADOW: AbilityId = AbilityId(310);
    pub const BIG_GAME_HUNTER: AbilityId = AbilityId(311);
    pub const TRACK: AbilityId = AbilityId(312);
    pub const MIST_COIL: AbilityId = AbilityId(313);
    pub const APHOTIC_SHIELD: AbilityId = AbilityId(314);
    pub const CURSE_OF_AVERNUS: AbilityId = AbilityId(315);
    pub const WITHERING_MIST: AbilityId = AbilityId(316);
    pub const BORROWED_TIME: AbilityId = AbilityId(317);
    pub const FROST_ARROWS: AbilityId = AbilityId(318);
    pub const GUST: AbilityId = AbilityId(319);
    pub const MULTISHOT: AbilityId = AbilityId(320);
    pub const GLACIER: AbilityId = AbilityId(321);
    pub const PRECISION_AURA: AbilityId = AbilityId(322);
    pub const MARKSMANSHIP: AbilityId = AbilityId(323);
    pub const DRAGON_SLAVE: AbilityId = AbilityId(324);
    pub const LIGHT_STRIKE_ARRAY: AbilityId = AbilityId(325);
    pub const FIERY_SOUL: AbilityId = AbilityId(326);
    pub const FLAME_CLOAK: AbilityId = AbilityId(327);
    pub const SLOW_BURN: AbilityId = AbilityId(328);
    pub const LAGUNA_BLADE: AbilityId = AbilityId(329);
    pub const PURIFICATION: AbilityId = AbilityId(330);
    pub const REPEL: AbilityId = AbilityId(331);
    pub const HAMMER_OF_PURITY: AbilityId = AbilityId(332);
    pub const DEGEN_AURA: AbilityId = AbilityId(333);
    pub const GUARDIAN_ANGEL: AbilityId = AbilityId(334);
    pub const MAGIC_MISSILE: AbilityId = AbilityId(335);
    pub const WAVE_OF_TERROR: AbilityId = AbilityId(336);
    pub const VENGEANCE_AURA: AbilityId = AbilityId(337);
    pub const RETRIBUTION: AbilityId = AbilityId(338);
    pub const NETHER_SWAP: AbilityId = AbilityId(339);
    pub const DUAL_BREATH: AbilityId = AbilityId(340);
    pub const ICE_PATH: AbilityId = AbilityId(341);
    pub const LIQUID_FIRE: AbilityId = AbilityId(342);
    pub const LIQUID_ICE: AbilityId = AbilityId(343);
    pub const DOUBLE_TROUBLE: AbilityId = AbilityId(344);
    pub const MACROPYRE: AbilityId = AbilityId(345);
    pub const ICE_SHARDS: AbilityId = AbilityId(346);
    pub const SNOWBALL: AbilityId = AbilityId(347);
    pub const TAG_TEAM: AbilityId = AbilityId(348);
    pub const DRINKING_BUDDIES: AbilityId = AbilityId(349);
    pub const WALRUS_KICK: AbilityId = AbilityId(350);
    pub const WALRUS_PUNCH: AbilityId = AbilityId(351);
    pub const LAUNCH_SNOWBALL: AbilityId = AbilityId(352);
    pub const BITTER_CHILL: AbilityId = AbilityId(353);
    pub const SCATTERBLAST: AbilityId = AbilityId(354);
    pub const FIRESNAP_COOKIE: AbilityId = AbilityId(355);
    pub const LIL_SHREDDER: AbilityId = AbilityId(356);
    pub const GOBBLE_UP: AbilityId = AbilityId(357);
    pub const SPIT_CREEP: AbilityId = AbilityId(358);
    pub const MORTIMER_KISSES: AbilityId = AbilityId(359);
    pub const BOOMSTICK: AbilityId = AbilityId(360);
    pub const STARBREAKER: AbilityId = AbilityId(361);
    pub const CELESTIAL_HAMMER: AbilityId = AbilityId(362);
    pub const LUMINOSITY: AbilityId = AbilityId(363);
    pub const CONVERGE: AbilityId = AbilityId(364);
    pub const BREAK_OF_DAWN: AbilityId = AbilityId(365);
    pub const SOLAR_GUARDIAN: AbilityId = AbilityId(366);
    pub const DAWNBREAKER_LAND: AbilityId = AbilityId(367);
    pub const ONSLAUGHT: AbilityId = AbilityId(368);
    pub const TRAMPLE: AbilityId = AbilityId(369);
    pub const UPROAR: AbilityId = AbilityId(370);
    pub const ROCK_THROW: AbilityId = AbilityId(371);
    pub const ONSLAUGHT_RELEASE: AbilityId = AbilityId(372);
    pub const PULVERIZE: AbilityId = AbilityId(373);
    pub const COLOSSAL: AbilityId = AbilityId(374);
    pub const VACUUM: AbilityId = AbilityId(375);
    pub const ION_SHELL: AbilityId = AbilityId(376);
    pub const SURGE: AbilityId = AbilityId(377);
    pub const NORMAL_PUNCH: AbilityId = AbilityId(378);
    pub const AGGRANDIZE: AbilityId = AbilityId(379);
    pub const WALL_OF_REPLICA: AbilityId = AbilityId(380);
    pub const INNER_FIRE: AbilityId = AbilityId(381);
    pub const BURNING_SPEAR: AbilityId = AbilityId(382);
    pub const BERSERKERS_BLOOD: AbilityId = AbilityId(383);
    pub const BLOOD_MAGIC: AbilityId = AbilityId(384);
    pub const LIFE_BREAK: AbilityId = AbilityId(385);
    pub const SPLIT_SHOT: AbilityId = AbilityId(386);
    pub const MYSTIC_SNAKE: AbilityId = AbilityId(387);
    pub const GORGON_GRASP: AbilityId = AbilityId(388);
    pub const COLD_BLOODED: AbilityId = AbilityId(389);
    pub const MANA_SHIELD: AbilityId = AbilityId(390);
    pub const STONE_GAZE: AbilityId = AbilityId(391);
    pub const HOOF_STOMP: AbilityId = AbilityId(392);
    pub const DOUBLE_EDGE: AbilityId = AbilityId(393);
    pub const RETALIATE: AbilityId = AbilityId(394);
    pub const WORK_HORSE: AbilityId = AbilityId(395);
    pub const CENTAUR_MOUNT: AbilityId = AbilityId(396);
    pub const STAMPEDE: AbilityId = AbilityId(397);
    pub const HORSEPOWER: AbilityId = AbilityId(398);
    pub const BLOODRAGE: AbilityId = AbilityId(399);
    pub const BLOOD_RITE: AbilityId = AbilityId(400);
    pub const THIRST: AbilityId = AbilityId(401);
    pub const SANGUIVORE: AbilityId = AbilityId(402);
    pub const RUPTURE: AbilityId = AbilityId(403);
    pub const GUARDIAN_SPRINT: AbilityId = AbilityId(404);
    pub const SLITHEREEN_CRUSH: AbilityId = AbilityId(405);
    pub const BASH_OF_THE_DEEP: AbilityId = AbilityId(406);
    pub const SEABORN_SENTINEL: AbilityId = AbilityId(407);
    pub const CORROSIVE_HAZE: AbilityId = AbilityId(408);
    pub const SPLIT_EARTH: AbilityId = AbilityId(409);
    pub const DIABOLIC_EDICT: AbilityId = AbilityId(410);
    pub const LIGHTNING_STORM: AbilityId = AbilityId(411);
    pub const GREATER_LIGHTNING_STORM: AbilityId = AbilityId(412);
    pub const DEFILEMENT: AbilityId = AbilityId(413);
    pub const PULSE_NOVA: AbilityId = AbilityId(414);
    pub const VISCOUS_NASAL_GOO: AbilityId = AbilityId(415);
    pub const QUILL_SPRAY: AbilityId = AbilityId(416);
    pub const BRISTLEBACK: AbilityId = AbilityId(417);
    pub const HAIRBALL: AbilityId = AbilityId(418);
    pub const WARPATH: AbilityId = AbilityId(419);
    pub const PRICKLY: AbilityId = AbilityId(420);
    /// Muerta's Dead Shot (`muerta_dead_shot`): Magical shot slowing primary target and ricocheting to fear enemies.
    pub const DEAD_SHOT: AbilityId = AbilityId(421);
    /// Muerta's The Calling (`muerta_the_calling`): slowing ground zone with orbiting silencing revenants.
    pub const THE_CALLING: AbilityId = AbilityId(422);
    /// Muerta's Gunslinger (`muerta_gunslinger`): toggleable passive secondary attack proc.
    pub const GUNSLINGER: AbilityId = AbilityId(423);
    /// Muerta's Spectral Slug (`muerta_spectral_slug`): Shard-granted knockback and ethereal shot.
    pub const SPECTRAL_SLUG: AbilityId = AbilityId(424);
    /// Muerta's Pierce the Veil (`muerta_pierce_the_veil`): Basic Dispel, attack immunity, phased movement, and Magical attacks.
    pub const PIERCE_THE_VEIL: AbilityId = AbilityId(425);
    /// Muerta's Supernatural (`muerta_supernatural`): innate allowing attacks on Ethereal targets and spell amp stacks.
    pub const SUPERNATURAL: AbilityId = AbilityId(426);
    /// Alchemist's Acid Spray (`alchemist_acid_spray`): BKB-piercing Physical DoT and armor reduction zone.
    pub const ACID_SPRAY: AbilityId = AbilityId(427);
    /// Alchemist's Unstable Concoction (`alchemist_unstable_concoction`): brews an explosive stun and Physical damage flask.
    pub const UNSTABLE_CONCOCTION: AbilityId = AbilityId(428);
    /// Alchemist's Corrosive Weaponry (`alchemist_corrosive_weaponry`): stacking attack slow and outgoing damage reduction.
    pub const CORROSIVE_WEAPONRY: AbilityId = AbilityId(429);
    /// Alchemist's Berserk Potion (`alchemist_berserk_potion`): Shard-granted allied Basic Dispel, attack speed, move speed, and HP regen.
    pub const BERSERK_POTION: AbilityId = AbilityId(430);
    /// Alchemist's Chemical Rage (`alchemist_chemical_rage`): Basic Dispel, reduced BAT, HP regen, and move speed.
    pub const CHEMICAL_RAGE: AbilityId = AbilityId(431);
    /// Alchemist's Unstable Concoction Throw (`alchemist_unstable_concoction_throw`): throws the brewed concoction at an enemy hero.
    pub const UNSTABLE_CONCOCTION_THROW: AbilityId = AbilityId(432);
    /// Alchemist's Greevil's Greed (`alchemist_goblins_greed`): innate stacking kill gold, Bounty Rune multiplier, and Scepter synth bonuses.
    pub const GOBLINS_GREED: AbilityId = AbilityId(433);
    /// Windranger's Shackleshot (`windrunner_shackleshot`): latching projectile stun.
    pub const SHACKLESHOT: AbilityId = AbilityId(434);
    /// Windranger's Powershot (`windrunner_powershot`): channeled linear arrow destroying trees and dealing decaying Magical damage.
    pub const POWERSHOT: AbilityId = AbilityId(435);
    /// Windranger's Windrun (`windrunner_windrun`): 100% evasion and bonus movement speed.
    pub const WINDRUN: AbilityId = AbilityId(436);
    /// Windranger's Gale Force (`windrunner_gale_force`): Shard directional wind zone pushing enemies.
    pub const GALE_FORCE: AbilityId = AbilityId(437);
    /// Windranger's Cancel Focus Fire (`windrunner_focusfire_cancel`): cancels active Focus Fire.
    pub const FOCUSFIRE_CANCEL: AbilityId = AbilityId(438);
    /// Windranger's Focus Fire (`windrunner_focusfire`): rapid attacks on target while moving.
    pub const FOCUSFIRE: AbilityId = AbilityId(439);
    /// Windranger's Tailwind (`windrunner_tailwind`): innate bonus movement speed on cast (and attack with Scepter).
    pub const TAILWIND: AbilityId = AbilityId(440);
    /// Lifestealer's Rage (`life_stealer_rage`): Basic Dispel, Debuff Immunity, +80% MR, and bonus MS.
    pub const RAGE: AbilityId = AbilityId(441);
    /// Lifestealer's Open Wounds (`life_stealer_open_wounds`): decaying slow and allied lifesteal on target.
    pub const OPEN_WOUNDS: AbilityId = AbilityId(442);
    /// Lifestealer's Feast (`life_stealer_feast`): max-HP% physical damage, lifesteal, and permanent max HP on kills.
    pub const FEAST: AbilityId = AbilityId(443);
    /// Lifestealer's Ghoul Frenzy (`life_stealer_ghoul_frenzy`): innate level-scaling MS% and attack speed.
    pub const GHOUL_FRENZY: AbilityId = AbilityId(444);
    /// Lifestealer's Infest (`life_stealer_infest`): hides inside a unit and explodes on Consume.
    pub const INFEST: AbilityId = AbilityId(445);
    /// Lifestealer's Consume (`life_stealer_consume`): emerges from Infest host with AoE Magical damage.
    pub const CONSUME: AbilityId = AbilityId(446);
    /// Magnus's Shockwave (`magnataur_shockwave`): linear wave dealing Magical damage, pull, and slow.
    pub const SHOCKWAVE: AbilityId = AbilityId(447);
    /// Magnus's Empower (`magnataur_empower`): allied bonus base attack damage and melee cleave.
    pub const EMPOWER: AbilityId = AbilityId(448);
    /// Magnus's Skewer (`magnataur_skewer`): linear dash dragging enemy heroes, felling trees, and slowing.
    pub const SKEWER: AbilityId = AbilityId(449);
    /// Magnus's Horn Toss (`magnataur_horn_toss`): Scepter-granted toss behind Magnus with stun and slow.
    pub const HORN_TOSS: AbilityId = AbilityId(450);
    /// Magnus's Reverse Polarity (`magnataur_reverse_polarity`): BKB-piercing AoE pull, stun, and Magical damage.
    pub const REVERSE_POLARITY: AbilityId = AbilityId(451);
    /// Magnus's Solid Core (`magnataur_solid_core`): innate knockback reduction and slow resistance.
    pub const SOLID_CORE: AbilityId = AbilityId(452);
    /// Nyx Assassin's Impale (`nyx_assassin_impale`): linear ground spikes stunning and dealing Magical damage.
    pub const NYX_IMPALE: AbilityId = AbilityId(453);
    /// Nyx Assassin's Mind Flare (`nyx_assassin_jolt`): unit-target Magical damage and mana burn from max mana.
    pub const MIND_FLARE: AbilityId = AbilityId(454);
    /// Nyx Assassin's Spiked Carapace (`nyx_assassin_spiked_carapace`): negates and reflects first damage per enemy hero with stun.
    pub const SPIKED_CARAPACE: AbilityId = AbilityId(455);
    /// Nyx Assassin's Burrow (`nyx_assassin_burrow`): Scepter-granted immobile invisible state enhancing abilities.
    pub const BURROW: AbilityId = AbilityId(456);
    /// Nyx Assassin's Unburrow (`nyx_assassin_unburrow`): exits Burrow.
    pub const UNBURROW: AbilityId = AbilityId(457);
    /// Nyx Assassin's Vendetta (`nyx_assassin_vendetta`): phased invisibility with bonus Pure damage and Break on attack.
    pub const VENDETTA: AbilityId = AbilityId(458);
    /// Nyx Assassin's Scarab Metabolism (`nyx_assassin_scarab_metabolism`): innate out-of-combat regen and movement speed.
    pub const SCARAB_METABOLISM: AbilityId = AbilityId(459);
    /// Ancient Apparition's Cold Feet (`ancient_apparition_cold_feet`): Magical DoT that freezes unless the target moves out of break range.
    pub const COLD_FEET: AbilityId = AbilityId(460);
    /// Ancient Apparition's Ice Vortex (`ancient_apparition_ice_vortex`): ground zone slowing, dragging, damaging, and reducing Magic Resistance.
    pub const ICE_VORTEX: AbilityId = AbilityId(461);
    /// Ancient Apparition's Chilling Touch (`ancient_apparition_chilling_touch`): autocast attack modifier with bonus range, Magical damage, and slow.
    pub const CHILLING_TOUCH: AbilityId = AbilityId(462);
    /// Ancient Apparition's Bone Chill (`ancient_apparition_bone_chill`): innate stacking Strength reduction on spell damage.
    pub const BONE_CHILL: AbilityId = AbilityId(463);
    /// Ancient Apparition's Ice Blast (`ancient_apparition_ice_blast`): global tracer launching an anti-heal shattering hail blast.
    pub const ICE_BLAST: AbilityId = AbilityId(464);
    /// Ancient Apparition's Ice Blast Release (`ancient_apparition_ice_blast_release`): releases the Ice Blast hail projectile at the tracer's position.
    pub const ICE_BLAST_RELEASE: AbilityId = AbilityId(465);
    /// Disruptor's Thunder Strike (`disruptor_thunder_strike`): periodic AoE Magical lightning strikes with brief slow and vision.
    pub const THUNDER_STRIKE: AbilityId = AbilityId(466);
    /// Disruptor's Glimpse (`disruptor_glimpse`): sends an enemy hero back to their position 4 seconds ago with distance-scaled Magical damage.
    pub const GLIMPSE: AbilityId = AbilityId(467);
    /// Disruptor's Kinetic Field (`disruptor_kinetic_field`): delayed circular energy barrier trapping enemies.
    pub const KINETIC_FIELD: AbilityId = AbilityId(468);
    /// Disruptor's Kinetic Fence (`disruptor_kinetic_fence`): Shard-granted straight energy wall blocking enemy movement.
    pub const KINETIC_FENCE: AbilityId = AbilityId(469);
    /// Disruptor's Electromagnetic Repulsion (`disruptor_electromagnetic_repulsion`): innate damage-threshold AoE knockback and Magical damage.
    pub const ELECTROMAGNETIC_REPULSION: AbilityId = AbilityId(470);
    /// Disruptor's Static Storm (`disruptor_static_storm`): ground zone silencing (and with Scepter, muting) enemies with ramping Magical damage.
    pub const STATIC_STORM: AbilityId = AbilityId(471);
    /// Tiny's Avalanche (`tiny_avalanche`).
    pub const TINY_AVALANCHE: AbilityId = AbilityId(472);
    /// Tiny's Toss (`tiny_toss`).
    pub const TINY_TOSS: AbilityId = AbilityId(473);
    /// Tiny's Tree Grab (`tiny_tree_grab`).
    pub const TINY_TREE_GRAB: AbilityId = AbilityId(474);
    /// Tiny's Tree Volley (`tiny_tree_channel`, Aghanim's Scepter).
    pub const TINY_TREE_CHANNEL: AbilityId = AbilityId(475);
    /// Tiny's Insurmountable (`tiny_insurmountable`, innate).
    pub const TINY_INSURMOUNTABLE: AbilityId = AbilityId(476);
    /// Tiny's Grow (`tiny_grow`).
    pub const TINY_GROW: AbilityId = AbilityId(477);
    /// Tiny's Tree Throw (`tiny_toss_tree`).
    pub const TINY_TOSS_TREE: AbilityId = AbilityId(478);
    /// Hoodwink's Acorn Shot (`hoodwink_acorn_shot`).
    pub const HOODWINK_ACORN_SHOT: AbilityId = AbilityId(479);
    /// Hoodwink's Bushwhack (`hoodwink_bushwhack`).
    pub const HOODWINK_BUSHWHACK: AbilityId = AbilityId(480);
    /// Hoodwink's Scurry (`hoodwink_scurry`).
    pub const HOODWINK_SCURRY: AbilityId = AbilityId(481);
    /// Hoodwink's Decoy (`hoodwink_decoy`, Aghanim's Scepter).
    pub const HOODWINK_DECOY: AbilityId = AbilityId(482);
    /// Hoodwink's Hunter's Boomerang (`hoodwink_hunters_boomerang`, Aghanim's Shard).
    pub const HOODWINK_HUNTERS_BOOMERANG: AbilityId = AbilityId(483);
    /// Hoodwink's Sharpshooter (`hoodwink_sharpshooter`).
    pub const HOODWINK_SHARPSHOOTER: AbilityId = AbilityId(484);
    /// Hoodwink's Sharpshooter Release (`hoodwink_sharpshooter_release`).
    pub const HOODWINK_SHARPSHOOTER_RELEASE: AbilityId = AbilityId(485);
    /// Hoodwink's Mistwoods Wayfarer (`hoodwink_mistwoods_wayfarer`, innate).
    pub const HOODWINK_MISTWOODS_WAYFARER: AbilityId = AbilityId(486);
    /// Kunkka's Torrent (`kunkka_torrent`).
    pub const TORRENT: AbilityId = AbilityId(487);
    /// Kunkka's Tidebringer (`kunkka_tidebringer`).
    pub const TIDEBRINGER: AbilityId = AbilityId(488);
    /// Kunkka's X Marks the Spot (`kunkka_x_marks_the_spot`).
    pub const X_MARKS_THE_SPOT: AbilityId = AbilityId(489);
    /// Kunkka's Admiral's Rum innate (`kunkka_admirals_rum`).
    pub const ADMIRALS_RUM: AbilityId = AbilityId(490);
    /// Kunkka's Tidal Wave (`kunkka_tidal_wave`).
    pub const TIDAL_WAVE: AbilityId = AbilityId(491);
    /// Kunkka's Ghostship (`kunkka_ghostship`).
    pub const GHOSTSHIP: AbilityId = AbilityId(492);
    /// Kunkka's Return (`kunkka_return`).
    pub const KUNKKA_RETURN: AbilityId = AbilityId(493);
    /// Sand King's Burrowstrike (`sandking_burrowstrike`).
    pub const BURROWSTRIKE: AbilityId = AbilityId(494);
    /// Sand King's Sand Storm (`sandking_sand_storm`).
    pub const SAND_STORM: AbilityId = AbilityId(495);
    /// Sand King's Stinger (`sandking_scorpion_strike`).
    pub const SCORPION_STRIKE: AbilityId = AbilityId(496);
    /// Sand King's Epicenter (`sandking_epicenter`).
    pub const EPICENTER: AbilityId = AbilityId(497);
    /// Sand King's Caustic Finale innate (`sandking_caustic_finale`).
    pub const CAUSTIC_FINALE: AbilityId = AbilityId(498);
    /// Pugna's Nether Blast (`pugna_nether_blast`).
    pub const NETHER_BLAST: AbilityId = AbilityId(499);
    /// Pugna's Decrepify (`pugna_decrepify`).
    pub const DECREPIFY: AbilityId = AbilityId(500);
    /// Pugna's Nether Ward (`pugna_nether_ward`).
    pub const NETHER_WARD: AbilityId = AbilityId(501);
    /// Pugna's Oblivion Savant innate (`pugna_oblivion_savant`).
    pub const OBLIVION_SAVANT: AbilityId = AbilityId(502);
    /// Pugna's Life Drain (`pugna_life_drain`).
    pub const LIFE_DRAIN: AbilityId = AbilityId(503);
    /// Dark Willow's Bramble Maze (`dark_willow_bramble_maze`).
    pub const BRAMBLE_MAZE: AbilityId = AbilityId(504);
    /// Dark Willow's Shadow Realm (`dark_willow_shadow_realm`).
    pub const SHADOW_REALM: AbilityId = AbilityId(505);
    /// Dark Willow's Cursed Crown (`dark_willow_cursed_crown`).
    pub const CURSED_CROWN: AbilityId = AbilityId(506);
    /// Dark Willow's Bedlam (`dark_willow_bedlam`).
    pub const BEDLAM: AbilityId = AbilityId(507);
    /// Dark Willow's Pixie Dust innate (`dark_willow_pixie_dust`).
    pub const PIXIE_DUST: AbilityId = AbilityId(508);
    /// Dark Willow's Terrorize (`dark_willow_terrorize`).
    pub const TERRORIZE: AbilityId = AbilityId(509);
    /// Storm Spirit's Static Remnant (`storm_spirit_static_remnant`).
    pub const STATIC_REMNANT: AbilityId = AbilityId(510);
    /// Storm Spirit's Electric Vortex (`storm_spirit_electric_vortex`).
    pub const ELECTRIC_VORTEX: AbilityId = AbilityId(511);
    /// Storm Spirit's Overload (`storm_spirit_overload`).
    pub const OVERLOAD: AbilityId = AbilityId(512);
    /// Storm Spirit's Ball Lightning (`storm_spirit_ball_lightning`).
    pub const BALL_LIGHTNING: AbilityId = AbilityId(513);
    /// Storm Spirit's Galvanized innate (`storm_spirit_galvanized`).
    pub const GALVANIZED: AbilityId = AbilityId(514);
    /// Doom's Devour (`doom_bringer_devour`).
    pub const DEVOUR: AbilityId = AbilityId(515);
    /// Doom's Scorched Earth (`doom_bringer_scorched_earth`).
    pub const SCORCHED_EARTH: AbilityId = AbilityId(516);
    /// Doom's Infernal Blade (`doom_bringer_infernal_blade`).
    pub const INFERNAL_BLADE: AbilityId = AbilityId(517);
    /// Doom's Doom (`doom_bringer_doom`).
    pub const DOOM: AbilityId = AbilityId(518);
    /// Doom's Lvl? Pain innate (`doom_bringer_lvl_pain`).
    pub const LVL_PAIN: AbilityId = AbilityId(519);
    /// Mirana's Starstorm (`mirana_starfall`).
    pub const STARFALL: AbilityId = AbilityId(520);
    /// Mirana's Sacred Arrow (`mirana_arrow`).
    pub const SACRED_ARROW: AbilityId = AbilityId(521);
    /// Mirana's Leap (`mirana_leap`).
    pub const LEAP: AbilityId = AbilityId(522);
    /// Mirana's Celestial Quiver innate (`mirana_celestial_quiver`).
    pub const CELESTIAL_QUIVER: AbilityId = AbilityId(523);
    /// Mirana's Moonlight Shadow (`mirana_invis`).
    pub const MOONLIGHT_SHADOW: AbilityId = AbilityId(524);
    /// Enigma's Malefice (`enigma_malefice`).
    pub const MALEFICE: AbilityId = AbilityId(525);
    /// Enigma's Demonic Summoning (`enigma_demonic_conversion`).
    pub const DEMONIC_CONVERSION: AbilityId = AbilityId(526);
    /// Enigma's Midnight Pulse (`enigma_midnight_pulse`).
    pub const MIDNIGHT_PULSE: AbilityId = AbilityId(527);
    /// Enigma's Event Horizon innate (`enigma_event_horizon`).
    pub const EVENT_HORIZON: AbilityId = AbilityId(528);
    /// Enigma's Black Hole (`enigma_black_hole`).
    pub const BLACK_HOLE: AbilityId = AbilityId(529);
    /// Timbersaw's Whirling Death (`shredder_whirling_death`).
    pub const WHIRLING_DEATH: AbilityId = AbilityId(530);
    /// Timbersaw's Timber Chain (`shredder_timber_chain`).
    pub const TIMBER_CHAIN: AbilityId = AbilityId(531);
    /// Timbersaw's Reactive Armor (`shredder_reactive_armor`).
    pub const REACTIVE_ARMOR: AbilityId = AbilityId(532);
    /// Timbersaw's Flamethrower (`shredder_flamethrower`).
    pub const FLAMETHROWER: AbilityId = AbilityId(533);
    /// Timbersaw's Chakram (`shredder_chakram`).
    pub const CHAKRAM: AbilityId = AbilityId(534);
    /// Timbersaw's Return Chakram (`shredder_return_chakram`).
    pub const RETURN_CHAKRAM: AbilityId = AbilityId(535);
    /// Timbersaw's Exposure Therapy innate (`shredder_exposure_therapy`).
    pub const EXPOSURE_THERAPY: AbilityId = AbilityId(536);
    /// Silencer's Arcane Curse (`silencer_curse_of_the_silent`).
    pub const ARCANE_CURSE: AbilityId = AbilityId(537);
    /// Silencer's Glaives of Wisdom (`silencer_glaives_of_wisdom`).
    pub const GLAIVES_OF_WISDOM: AbilityId = AbilityId(538);
    /// Silencer's Last Word (`silencer_last_word`).
    pub const LAST_WORD: AbilityId = AbilityId(539);
    /// Silencer's Brain Drain innate (`silencer_brain_drain`).
    pub const BRAIN_DRAIN: AbilityId = AbilityId(540);
    /// Silencer's Global Silence (`silencer_global_silence`).
    pub const GLOBAL_SILENCE: AbilityId = AbilityId(541);
    /// Outworld Destroyer's Arcane Orb (`obsidian_destroyer_arcane_orb`).
    pub const ARCANE_ORB: AbilityId = AbilityId(542);
    /// Outworld Destroyer's Astral Imprisonment (`obsidian_destroyer_astral_imprisonment`).
    pub const ASTRAL_IMPRISONMENT: AbilityId = AbilityId(543);
    /// Outworld Destroyer's Objurgation (`obsidian_destroyer_objurgation`).
    pub const OBJURGATION: AbilityId = AbilityId(544);
    /// Outworld Destroyer's Essence Flux innate (`obsidian_destroyer_equilibrium`).
    pub const EQUILIBRIUM: AbilityId = AbilityId(545);
    /// Outworld Destroyer's Sanity's Eclipse (`obsidian_destroyer_sanity_eclipse`).
    pub const SANITY_ECLIPSE: AbilityId = AbilityId(546);
    /// Winter Wyvern's Arctic Burn (`winter_wyvern_arctic_burn`).
    pub const ARCTIC_BURN: AbilityId = AbilityId(547);
    /// Winter Wyvern's Splinter Blast (`winter_wyvern_splinter_blast`).
    pub const SPLINTER_BLAST: AbilityId = AbilityId(548);
    /// Winter Wyvern's Cold Embrace (`winter_wyvern_cold_embrace`).
    pub const COLD_EMBRACE: AbilityId = AbilityId(549);
    /// Winter Wyvern's Eldwurm's Edda innate (`winter_wyvern_eldwurms_edda`).
    pub const ELDWURMS_EDDA: AbilityId = AbilityId(550);
    /// Winter Wyvern's Winter's Curse (`winter_wyvern_winters_curse`).
    pub const WINTERS_CURSE: AbilityId = AbilityId(551);
    /// Weaver's The Swarm (`weaver_the_swarm`).
    pub const THE_SWARM: AbilityId = AbilityId(552);
    /// Weaver's Shukuchi (`weaver_shukuchi`).
    pub const SHUKUCHI: AbilityId = AbilityId(553);
    /// Weaver's Geminate Attack (`weaver_geminate_attack`).
    pub const GEMINATE_ATTACK: AbilityId = AbilityId(554);
    /// Weaver's Scepter Time Lapse Ally (`weaver_time_lapse_ally`).
    pub const TIME_LAPSE_ALLY: AbilityId = AbilityId(555);
    /// Weaver's Time Lapse (`weaver_time_lapse`).
    pub const TIME_LAPSE: AbilityId = AbilityId(556);
    /// Weaver's Threads of Fate innate (`weaver_threads_of_fate`).
    pub const THREADS_OF_FATE: AbilityId = AbilityId(557);
    /// Shadow Demon's Disruption (`shadow_demon_disruption`).
    pub const DISRUPTION: AbilityId = AbilityId(558);
    /// Shadow Demon's Disseminate (`shadow_demon_disseminate`).
    pub const DISSEMINATE: AbilityId = AbilityId(559);
    /// Shadow Demon's Shadow Poison (`shadow_demon_shadow_poison`).
    pub const SHADOW_POISON: AbilityId = AbilityId(560);
    /// Shadow Demon's Shadow Poison Release (`shadow_demon_shadow_poison_release`).
    pub const SHADOW_POISON_RELEASE: AbilityId = AbilityId(561);
    /// Shadow Demon's Shard Demonic Cleanse (`shadow_demon_demonic_cleanse`).
    pub const DEMONIC_CLEANSE: AbilityId = AbilityId(562);
    /// Shadow Demon's Demonic Purge (`shadow_demon_demonic_purge`).
    pub const DEMONIC_PURGE: AbilityId = AbilityId(563);
    /// Shadow Demon's Menace innate (`shadow_demon_menace`).
    pub const SHADOW_DEMON_MENACE: AbilityId = AbilityId(564);
    /// Faceless Void's Time Walk (`faceless_void_time_walk`): invulnerable dash backtracking recent damage (Scepter Time Lock AoE + Reverse Time Walk).
    pub const TIME_WALK: AbilityId = AbilityId(565);
    /// Faceless Void's Time Dilation (`faceless_void_time_dilation`): AoE cooldown slowdown, slow, and Magical DoT per frozen cooldown.
    pub const TIME_DILATION: AbilityId = AbilityId(566);
    /// Faceless Void's Time Lock (`faceless_void_time_lock`): PRNG BKB-piercing bash with bonus Magical damage and follow-up instant attack.
    pub const TIME_LOCK: AbilityId = AbilityId(567);
    /// Faceless Void's Reverse Time Walk (`faceless_void_time_walk_reverse`): Scepter sub-ability returning to the previous Time Walk origin.
    pub const TIME_WALK_REVERSE: AbilityId = AbilityId(568);
    /// Faceless Void's Distortion Field (`faceless_void_distortion_field`): innate slowing nearby enemy attack projectiles.
    pub const DISTORTION_FIELD: AbilityId = AbilityId(569);
    /// Faceless Void's Chronosphere (`faceless_void_chronosphere`): BKB-piercing dome freezing all units except caster-owned units.
    pub const CHRONOSPHERE: AbilityId = AbilityId(570);
    /// Nature's Prophet's Sprout (`furion_sprout`): ring of temporary trees with AoE Magical damage and vision.
    pub const SPROUT: AbilityId = AbilityId(571);
    /// Nature's Prophet's Teleportation (`furion_teleportation`): global teleport after a 3s cast point.
    pub const TELEPORTATION: AbilityId = AbilityId(572);
    /// Nature's Prophet's Nature's Call (`furion_force_of_nature`): converts nearby trees into controllable Treants.
    pub const FORCE_OF_NATURE: AbilityId = AbilityId(573);
    /// Nature's Prophet's Curse of the Oldgrowth (`furion_curse_of_the_forest`): Shard passive applying Magical DoT, slow, and reveal on attack.
    pub const CURSE_OF_THE_FOREST: AbilityId = AbilityId(574);
    /// Nature's Prophet's Spirit of the Forest (`furion_spirit_of_the_forest`): innate bonus base attack damage % per nearby tree and Treant.
    pub const SPIRIT_OF_THE_FOREST: AbilityId = AbilityId(575);
    /// Nature's Prophet's Wrath of Nature (`furion_wrath_of_nature`): global bouncing Magical strike with ramping damage and Scepter root.
    pub const WRATH_OF_NATURE: AbilityId = AbilityId(576);
    /// Clinkz's Strafe (`clinkz_strafe`): bonus attack speed and attack range for Clinkz and nearby Skeleton Archers.
    pub const STRAFE: AbilityId = AbilityId(577);
    /// Clinkz's Searing Arrows (`clinkz_searing_arrows`): orb attack dealing bonus Physical damage.
    pub const SEARING_ARROWS: AbilityId = AbilityId(578);
    /// Clinkz's Death Pact (`clinkz_death_pact`): charge-based creep consume granting heal and bonus max HP.
    pub const DEATH_PACT: AbilityId = AbilityId(579);
    /// Clinkz's Burning Barrage (`clinkz_burning_barrage`): Shard-granted channeled volley of piercing arrows.
    pub const BURNING_BARRAGE: AbilityId = AbilityId(580);
    /// Clinkz's Burning Army (`clinkz_burning_army`): Scepter-granted line of fiery Skeleton Archers.
    pub const BURNING_ARMY: AbilityId = AbilityId(581);
    /// Clinkz's Skeleton Walk (`clinkz_wind_walk`): invisibility and speed boost spawning Skeleton Archers on break.
    pub const SKELETON_WALK: AbilityId = AbilityId(582);
    /// Clinkz's Infernal Shred (`clinkz_infernal_shred`): innate stacking armor-piercing debuff on attacks.
    pub const INFERNAL_SHRED: AbilityId = AbilityId(583);
    /// Clockwerk's Battery Assault (`rattletrap_battery_assault`): periodic random-target shrapnel and ministun.
    pub const BATTERY_ASSAULT: AbilityId = AbilityId(584);
    /// Clockwerk's Power Cogs (`rattletrap_power_cogs`): ring of 8 electrified cogs trapping and shocking foes.
    pub const POWER_COGS: AbilityId = AbilityId(585);
    /// Clockwerk's Rocket Flare (`rattletrap_rocket_flare`): global AoE Magical rocket with slow and vision.
    pub const ROCKET_FLARE: AbilityId = AbilityId(586);
    /// Clockwerk's Overclocking (`rattletrap_overclocking`): Scepter cooldown refresh and ability supercharge.
    pub const OVERCLOCKING: AbilityId = AbilityId(587);
    /// Clockwerk's Jetpack (`rattletrap_jetpack`): Shard flying movement and speed buff.
    pub const JETPACK: AbilityId = AbilityId(588);
    /// Clockwerk's Hookshot (`rattletrap_hookshot`): long-range grappling hook with BKB-piercing AoE stun.
    pub const HOOKSHOT: AbilityId = AbilityId(589);
    /// Clockwerk's Armor Power (`rattletrap_armor_power`): innate outgoing damage % scaling with total armor.
    pub const ARMOR_POWER: AbilityId = AbilityId(590);
    /// Clockwerk's Jetpack Toggle (`rattletrap_jetpack_toggle`): linked sub-ability toggling Jetpack flight.
    pub const JETPACK_TOGGLE: AbilityId = AbilityId(591);
    /// Bane's Enfeeble (`bane_enfeeble`): reduces attack damage and cast range while dealing Pure DoT.
    pub const ENFEEBLE: AbilityId = AbilityId(592);
    /// Bane's Brain Sap (`bane_brain_sap`): Pure damage nuke healing Bane (AoE with Shard).
    pub const BRAIN_SAP: AbilityId = AbilityId(593);
    /// Bane's Nightmare (`bane_nightmare`): brief invulnerability then sleeps target; transfers on attack.
    pub const NIGHTMARE: AbilityId = AbilityId(594);
    /// Bane's Fiend's Grip (`bane_fiends_grip`): channeled BKB-piercing stun with Pure DoT and mana drain.
    pub const FIENDS_GRIP: AbilityId = AbilityId(595);
    /// Bane's Nightmare End (`bane_nightmare_end`): ends active Nightmare immediately.
    pub const NIGHTMARE_END: AbilityId = AbilityId(596);
    /// Bane's Ichor of Nyctasha (`bane_ichor_of_nyctasha`): innate stacking status resistance reduction on enemies.
    pub const ICHOR_OF_NYCTASHA: AbilityId = AbilityId(597);
    /// Spectre's Spectral Dagger (`spectre_spectral_dagger`): throws a shadow dagger leaving a phased haste/slow path.
    pub const SPECTRAL_DAGGER: AbilityId = AbilityId(598);
    /// Spectre's Shadow Step (`spectre_shadow_step`): creates a Spectre illusion attacking an enemy hero.
    pub const SHADOW_STEP: AbilityId = AbilityId(599);
    /// Spectre's Dispersion (`spectre_dispersion`): deflects incoming damage as AoE (active boost with Shard).
    pub const DISPERSION: AbilityId = AbilityId(600);
    /// Spectre's Reality (`spectre_reality`): swaps positions with the nearest Shadow Step or Haunt illusion.
    pub const REALITY: AbilityId = AbilityId(601);
    /// Spectre's Desolate (`spectre_desolate`): innate bonus Pure damage on attacks against isolated enemies.
    pub const DESOLATE: AbilityId = AbilityId(602);
    /// Spectre's Haunt (`spectre_haunt`): creates Spectre illusions attacking every enemy hero.
    pub const HAUNT: AbilityId = AbilityId(603);
    /// Templar Assassin's Refraction (`templar_assassin_refraction`): barrier absorb instances and bonus attack damage instances.
    pub const REFRACTION: AbilityId = AbilityId(604);
    /// Templar Assassin's Meld (`templar_assassin_meld`): stationary invisibility with bonus Physical damage and armor reduction strike.
    pub const MELD: AbilityId = AbilityId(605);
    /// Templar Assassin's Psi Blades (`templar_assassin_psi_blades`): bonus attack range and linear Pure damage spill.
    pub const PSI_BLADES: AbilityId = AbilityId(606);
    /// Templar Assassin's Trap (`templar_assassin_trap`): springs the closest Psionic Trap.
    pub const PSIONIC_TRAP_SPRING: AbilityId = AbilityId(607);
    /// Templar Assassin's Psionic Projection (`templar_assassin_trap_teleport`): Scepter channeled teleport to a Psionic Trap.
    pub const PSIONIC_PROJECTION: AbilityId = AbilityId(608);
    /// Templar Assassin's Psionic Trap (`templar_assassin_psionic_trap`): places invisible charging slow/DoT traps.
    pub const PSIONIC_TRAP: AbilityId = AbilityId(609);
    /// Templar Assassin's Inner Peace (`templar_assassin_inner_peace`): innate stationary HP and Mana regen ramp.
    pub const INNER_PEACE: AbilityId = AbilityId(610);
    /// Puck's Illusory Orb (`puck_illusory_orb`): linear Magical damage orb granting vision.
    pub const ILLUSORY_ORB: AbilityId = AbilityId(611);
    /// Puck's Waning Rift (`puck_waning_rift`): short blink with AoE Magical damage and Silence.
    pub const WANING_RIFT: AbilityId = AbilityId(612);
    /// Puck's Phase Shift (`puck_phase_shift`): channeled self-banish and projectile disjoint.
    pub const PHASE_SHIFT: AbilityId = AbilityId(613);
    /// Puck's Ethereal Jaunt (`puck_ethereal_jaunt`): teleports Puck to its active Illusory Orb.
    pub const ETHEREAL_JAUNT: AbilityId = AbilityId(614);
    /// Puck's Puckish (`puck_puckish`): innate HP and Mana restoration when disjointing attacks or spells.
    pub const PUCKISH: AbilityId = AbilityId(615);
    /// Puck's Dream Coil (`puck_dream_coil`): AoE Magical ministun and leash that damages and stuns on break.
    pub const DREAM_COIL: AbilityId = AbilityId(616);
    /// Batrider's Sticky Napalm (`batrider_sticky_napalm`): stacking AoE slow and damage amplification.
    pub const STICKY_NAPALM: AbilityId = AbilityId(617);
    /// Batrider's Flamebreak (`batrider_flamebreak`): explosive knockback projectile with Magical DoT and slow.
    pub const FLAMEBREAK: AbilityId = AbilityId(618);
    /// Batrider's Firefly (`batrider_firefly`): flying movement, tree destruction, and burning ground trail.
    pub const FIREFLY: AbilityId = AbilityId(619);
    /// Batrider's Smoldering Resin (`batrider_smoldering_resin`): innate burning resin Magical DoT on attacks.
    pub const SMOLDERING_RESIN: AbilityId = AbilityId(620);
    /// Batrider's Flaming Lasso (`batrider_flaming_lasso`): BKB-piercing stun dragging an enemy (and a second hero with Scepter).
    pub const FLAMING_LASSO: AbilityId = AbilityId(621);
    /// Treant Protector's Nature's Grasp (`treant_natures_grasp`): line of bramble vine patches dealing Magical DoT and slow.
    pub const NATURES_GRASP: AbilityId = AbilityId(622);
    /// Treant Protector's Leech Seed (`treant_leech_seed`): attack modifier dealing Magical damage, rooting, and pulsing AoE ally heal.
    pub const LEECH_SEED: AbilityId = AbilityId(623);
    /// Treant Protector's Living Armor (`treant_living_armor`): global friendly buff granting HP regen and decaying damage block.
    pub const LIVING_ARMOR: AbilityId = AbilityId(624);
    /// Treant Protector's Eyes in the Forest (`treant_eyes_in_the_forest`): Shard ability enchanting a tree for unobstructed vision.
    pub const EYES_IN_THE_FOREST: AbilityId = AbilityId(625);
    /// Treant Protector's Nature's Guise (`treant_natures_guise`): innate tree-walking, bonus MS, and invisibility near trees.
    pub const NATURES_GUISE: AbilityId = AbilityId(626);
    /// Treant Protector's Overgrowth (`treant_overgrowth`): BKB-piercing AoE root, disarm, and Magical DoT around the caster.
    pub const OVERGROWTH: AbilityId = AbilityId(627);
    /// The application hit from casting Sticky Napalm.
    pub const STICKY_NAPALM_APPLICATION_DAMAGE: AbilityId = AbilityId(628);
    /// Enchantress's Impetus (`enchantress_impetus`): distance-scaled Pure damage orb attack.
    pub const IMPETUS: AbilityId = AbilityId(629);
    /// Enchantress's Enchant (`enchantress_enchant`): enemy hero dispel/slow or creep domination.
    pub const ENCHANT: AbilityId = AbilityId(630);
    /// Enchantress's Nature's Attendants (`enchantress_natures_attendants`): orbiting healing wisps.
    pub const NATURES_ATTENDANTS: AbilityId = AbilityId(631);
    /// Enchantress's Sproink (`enchantress_bunny_hop`): Shard backwards leap firing Impetus spears.
    pub const BUNNY_HOP: AbilityId = AbilityId(632);
    /// Enchantress's Little Friends (`enchantress_little_friends`): Scepter root and creep frenzy.
    pub const LITTLE_FRIENDS: AbilityId = AbilityId(633);
    /// Enchantress's Untouchable (`enchantress_untouchable`): BKB-piercing attack speed slow passive.
    pub const UNTOUCHABLE: AbilityId = AbilityId(634);
    /// Enchantress's Rabble-Rouser (`enchantress_rabblerouser`): innate neutral/controlled creep damage amp.
    pub const RABBLEROUSER: AbilityId = AbilityId(635);
    /// Underlord's Firestorm (`abyssal_underlord_firestorm`): multi-wave Magical AoE and max-HP burn.
    pub const FIRESTORM: AbilityId = AbilityId(636);
    /// Underlord's Pit of Malice (`abyssal_underlord_pit_of_malice`): ground zone repeatedly rooting enemies.
    pub const PIT_OF_MALICE: AbilityId = AbilityId(637);
    /// Underlord's Atrophy Aura (`abyssal_underlord_atrophy_aura`): enemy base damage reduction and death damage stacks.
    pub const ATROPHY_AURA: AbilityId = AbilityId(638);
    /// Underlord's Invading Force (`abyssal_underlord_raid_boss`): innate post-teleport barrier and movement speed.
    pub const RAID_BOSS: AbilityId = AbilityId(639);
    /// Underlord's Fiend's Gate (`abyssal_underlord_dark_portal`): two-way global allied portal pair.
    pub const DARK_PORTAL: AbilityId = AbilityId(640);
    /// Ember Spirit's Searing Chains (`ember_spirit_searing_chains`): roots random nearby enemies and deals Magical DoT.
    pub const SEARING_CHAINS: AbilityId = AbilityId(641);
    /// Ember Spirit's Sleight of Fist (`ember_spirit_sleight_of_fist`): invulnerable rapid attacks on every enemy in AoE.
    pub const SLEIGHT_OF_FIST: AbilityId = AbilityId(642);
    /// Ember Spirit's Flame Guard (`ember_spirit_flame_guard`): Magical damage barrier with AoE burn while active.
    pub const FLAME_GUARD: AbilityId = AbilityId(643);
    /// Ember Spirit's Activate Fire Remnant (`ember_spirit_activate_fire_remnant`): dashes through active remnants exploding each.
    pub const ACTIVATE_FIRE_REMNANT: AbilityId = AbilityId(644);
    /// Ember Spirit's Immolation (`ember_spirit_immolation`): innate constant AoE Magical burn around self (and remnants with Shard).
    pub const IMMOLATION: AbilityId = AbilityId(645);
    /// Ember Spirit's Fire Remnant (`ember_spirit_fire_remnant`): charge-based spirit remnant placement.
    pub const FIRE_REMNANT: AbilityId = AbilityId(646);
    /// Void Spirit's Aether Remnant (`void_spirit_aether_remnant`): watching remnant pulling and damaging first enemy in gaze.
    pub const AETHER_REMNANT: AbilityId = AbilityId(647);
    /// Void Spirit's Dissimilate (`void_spirit_dissimilate`): banishes into steerable ground portals and damages on emerge.
    pub const DISSIMILATE: AbilityId = AbilityId(648);
    /// Void Spirit's Resonant Pulse (`void_spirit_resonant_pulse`): AoE Magical pulse granting Physical barrier scaled per hero hit.
    pub const RESONANT_PULSE: AbilityId = AbilityId(649);
    /// Void Spirit's Intrinsic Edge (`void_spirit_intrinsic_edge`): innate bonus secondary stats and damage from attributes.
    pub const INTRINSIC_EDGE: AbilityId = AbilityId(650);
    /// Void Spirit's Astral Step (`void_spirit_astral_step`): charge-based dash applying instant attacks, slow, and delayed detonation.
    pub const ASTRAL_STEP: AbilityId = AbilityId(651);
    /// Phoenix's Icarus Dive (`phoenix_icarus_dive`): elliptical arc flight burning and slowing enemies along the path.
    pub const ICARUS_DIVE: AbilityId = AbilityId(652);
    /// Phoenix's Fire Spirits (`phoenix_fire_spirits`): summons 5 launchable spirits at a % current HP cost.
    pub const FIRE_SPIRITS: AbilityId = AbilityId(653);
    /// Phoenix's Sun Ray (`phoenix_sun_ray`): turning beam dealing ramping Magical damage to enemies and healing allies.
    pub const SUN_RAY: AbilityId = AbilityId(654);
    /// Phoenix's Toggle Movement (`phoenix_sun_ray_toggle_move`): toggles slow forward flight during Sun Ray.
    pub const SUN_RAY_TOGGLE_MOVE: AbilityId = AbilityId(655);
    /// Phoenix's Supernova (`phoenix_supernova`): transforms into a hit-count Sun that burns nearby enemies and explodes to stun and rebirth.
    pub const SUPERNOVA: AbilityId = AbilityId(656);
    /// Phoenix's Launch Fire Spirit (`phoenix_launch_fire_spirit`): launches a Fire Spirit projectile at a target point.
    pub const LAUNCH_FIRE_SPIRIT: AbilityId = AbilityId(657);
    /// Phoenix's Stop Icarus Dive (`phoenix_icarus_dive_stop`): cancels Icarus Dive immediately at the current position.
    pub const ICARUS_DIVE_STOP: AbilityId = AbilityId(658);
    /// Phoenix's Stop Sun Ray (`phoenix_sun_ray_stop`): cancels Sun Ray immediately.
    pub const SUN_RAY_STOP: AbilityId = AbilityId(659);
    /// Phoenix's Dying Light (`phoenix_dying_light`): innate aura dealing missing-HP Magical damage to nearby enemies.
    pub const DYING_LIGHT: AbilityId = AbilityId(660);
    /// Pangolier's Swashbuckle (`pangolier_swashbuckle`): dash followed by 4 rapid line slashes applying instant attacks.
    pub const SWASHBUCKLE: AbilityId = AbilityId(661);
    /// Pangolier's Shield Crash (`pangolier_shield_crash`): forward hop dealing AoE Physical damage and granting an all-damage barrier per hero hit.
    pub const SHIELD_CRASH: AbilityId = AbilityId(662);
    /// Pangolier's Lucky Shot (`pangolier_lucky_shot`): passive attack proc applying armor reduction and attack speed slow.
    pub const LUCKY_SHOT: AbilityId = AbilityId(663);
    /// Pangolier's Roll Up (`pangolier_rollup`): Shard-granted stationary debuff-immune ball that pauses Rolling Thunder.
    pub const ROLLUP: AbilityId = AbilityId(664);
    /// Pangolier's Rolling Thunder (`pangolier_gyroshell`): basic dispel, debuff immunity, and steerable knockback/stun roll.
    pub const GYROSHELL: AbilityId = AbilityId(665);
    /// Pangolier's Stop Rolling (`pangolier_gyroshell_stop`): cancels Rolling Thunder immediately.
    pub const GYROSHELL_STOP: AbilityId = AbilityId(666);
    /// Pangolier's End Roll Up (`pangolier_rollup_stop`): cancels Roll Up immediately.
    pub const ROLLUP_STOP: AbilityId = AbilityId(667);
    /// Pangolier's Fortune Favors the Bold (`pangolier_fortune_favors_the_bold`): innate aura reducing enemy chance-based mechanics.
    pub const FORTUNE_FAVORS_THE_BOLD: AbilityId = AbilityId(668);
    /// Marci's Dispose (`marci_grapple`): grabs an ally or enemy and throws them behind Marci, damaging and slowing enemies on landing.
    pub const MARCI_DISPOSE: AbilityId = AbilityId(669);
    /// Marci's Rebound (`marci_companion_run`): bounds to a unit and lunges forward, stunning and damaging enemies while granting ally MS.
    pub const MARCI_REBOUND: AbilityId = AbilityId(670);
    /// Marci's Bodyguard (`marci_bodyguard`): passive lifesteal & damage; active shares stats, barrier, and counter-attacks for an allied hero.
    pub const MARCI_BODYGUARD: AbilityId = AbilityId(671);
    /// Marci's Special Delivery (`marci_special_delivery`): innate courier bonus levels/HP and active courier summon.
    pub const MARCI_SPECIAL_DELIVERY: AbilityId = AbilityId(672);
    /// Marci's Unleash (`marci_unleash`): grants rapid Fury attack combos that release slowing AoE pulses on the final strike.
    pub const MARCI_UNLEASH: AbilityId = AbilityId(673);
    /// Grimstroke's Stroke of Fate (`grimstroke_dark_artistry`): linear ink stroke dealing escalating Magical damage and slow.
    pub const STROKE_OF_FATE: AbilityId = AbilityId(674);
    /// Grimstroke's Phantom's Embrace (`grimstroke_ink_creature`): launches a destroyable silencing phantom that rends and refreshes CD if unbroken.
    pub const PHANTOMS_EMBRACE: AbilityId = AbilityId(675);
    /// Grimstroke's Ink Swell (`grimstroke_spirit_walk`): allied MS and periodic AoE tendrils that explode for scaling damage and stun.
    pub const INK_SWELL: AbilityId = AbilityId(676);
    /// Grimstroke's Dark Portrait (`grimstroke_dark_portrait`): Scepter-granted debuff-immune illusion of target enemy hero.
    pub const DARK_PORTRAIT: AbilityId = AbilityId(677);
    /// Grimstroke's Soulbind (`grimstroke_soul_chain`): BKB-piercing leash tethering two enemy heroes so single-target spells hit both.
    pub const SOULBIND: AbilityId = AbilityId(678);
    /// Grimstroke's Ink Trail (`grimstroke_ink_trail`): innate revealing ink trail reducing affected enemy heroes' damage to Grimstroke.
    pub const INK_TRAIL: AbilityId = AbilityId(679);
    /// Monkey King's Boundless Strike (`monkey_king_boundless_strike`): line stun and guaranteed critical strike.
    pub const BOUNDLESS_STRIKE: AbilityId = AbilityId(680);
    /// Monkey King's Tree Dance (`monkey_king_tree_dance`): leaps atop a target tree.
    pub const TREE_DANCE: AbilityId = AbilityId(681);
    /// Monkey King's Primal Spring (`monkey_king_primal_spring`): channeled leap off a tree dealing AoE magical damage and slow.
    pub const PRIMAL_SPRING: AbilityId = AbilityId(682);
    /// Monkey King's Primal Spring Early (`monkey_king_primal_spring_early`): releases Primal Spring channel early.
    pub const PRIMAL_SPRING_EARLY: AbilityId = AbilityId(683);
    /// Monkey King's Jingu Mastery (`monkey_king_jingu_mastery`): passive counter granting bonus damage and lifesteal charges.
    pub const JINGU_MASTERY: AbilityId = AbilityId(684);
    /// Monkey King's Mischief (`monkey_king_mischief`): innate disguise with brief damage immunity and projectile disjoint.
    pub const MISCHIEF: AbilityId = AbilityId(685);
    /// Monkey King's Revert Form (`monkey_king_untransform`): ends Mischief disguise.
    pub const UNTRANSFORM: AbilityId = AbilityId(686);
    /// Monkey King's Wukong's Command (`monkey_king_wukongs_command`): summons a circular arena of invulnerable monkey soldiers.
    pub const WUKONGS_COMMAND: AbilityId = AbilityId(687);
    /// Monkey King's Transfiguration (`monkey_king_transfiguration`): hidden sub-ability entry.
    pub const TRANSFIGURATION: AbilityId = AbilityId(688);
    /// Troll Warlord's Switch Stance (`troll_warlord_switch_stance`): innate toggle between Ranged and Melee stance.
    pub const SWITCH_STANCE: AbilityId = AbilityId(689);
    /// Troll Warlord's Whirling Axes (Ranged) (`troll_warlord_whirling_axes_ranged`): cone of slowing magical axes.
    pub const WHIRLING_AXES_RANGED: AbilityId = AbilityId(690);
    /// Troll Warlord's Whirling Axes (Melee) (`troll_warlord_whirling_axes_melee`): spinning axes dealing magical damage and blind.
    pub const WHIRLING_AXES_MELEE: AbilityId = AbilityId(691);
    /// Troll Warlord's Fervor (`troll_warlord_fervor`): passive stacking attack speed on consecutive attacks on the same target.
    pub const FERVOR: AbilityId = AbilityId(692);
    /// Troll Warlord's Berserker's Rage (`troll_warlord_berserkers_rage`): passive movement speed, melee ensnare, and ranged maim.
    pub const BERSERKERS_RAGE: AbilityId = AbilityId(693);
    /// Troll Warlord's Battle Trance (`troll_warlord_battle_trance`): forced-attack trance granting AS, MS, lifesteal, and death prevention.
    pub const BATTLE_TRANCE: AbilityId = AbilityId(694);
    /// Phantom Lancer's Spirit Lance (`phantom_lancer_spirit_lance`): homing magical lance slowing and spawning an illusion.
    pub const SPIRIT_LANCE: AbilityId = AbilityId(695);
    /// Phantom Lancer's Doppelganger (`phantom_lancer_doppelwalk`): basic dispel, disjoint, 1s vanish, shuffle, and 2 illusions.
    pub const DOPPELGANGER: AbilityId = AbilityId(696);
    /// Phantom Lancer's Phantom Rush (`phantom_lancer_phantom_edge`): toggleable attack-rush speed and evasion burst.
    pub const PHANTOM_RUSH: AbilityId = AbilityId(697);
    /// Phantom Lancer's Illusory Armaments (`phantom_lancer_illusory_armaments`): innate converting bonus attack damage into base damage for illusions.
    pub const ILLUSORY_ARMAMENTS: AbilityId = AbilityId(698);
    /// Phantom Lancer's Juxtapose (`phantom_lancer_juxtapose`): attack-proc illusion army and Shard invisibility decoy active.
    pub const JUXTAPOSE: AbilityId = AbilityId(699);
    /// Terrorblade's Reflection (`terrorblade_reflection`): AoE invulnerable enemy-hero illusions that slow and attack their source.
    pub const REFLECTION: AbilityId = AbilityId(700);
    /// Terrorblade's Conjure Image (`terrorblade_conjure_image`): spawns a high-damage Terrorblade illusion.
    pub const CONJURE_IMAGE: AbilityId = AbilityId(701);
    /// Terrorblade's Metamorphosis (`terrorblade_metamorphosis`): ranged demon form and illusion transformation aura.
    pub const METAMORPHOSIS: AbilityId = AbilityId(702);
    /// Terrorblade's Demon Zeal (`terrorblade_demon_zeal`): Shard-granted HP-cost attack speed, movement speed, and regen boost.
    pub const DEMON_ZEAL: AbilityId = AbilityId(703);
    /// Terrorblade's Terror Wave (`terrorblade_terror_wave`): Scepter-granted expanding magical fear ring and brief Metamorphosis.
    pub const TERROR_WAVE: AbilityId = AbilityId(704);
    /// Terrorblade's Sunder (`terrorblade_sunder`): swaps HP percentages with an ally or enemy hero above a minimum threshold.
    pub const SUNDER: AbilityId = AbilityId(705);
    /// Terrorblade's Dark Unity (`terrorblade_dark_unity`): innate aura amplifying damage of nearby illusions.
    pub const DARK_UNITY: AbilityId = AbilityId(706);
    pub const MIRROR_IMAGE: AbilityId = AbilityId(707);
    pub const ENSNARE: AbilityId = AbilityId(708);
    pub const RIP_TIDE: AbilityId = AbilityId(709);
    pub const REEL_IN: AbilityId = AbilityId(710);
    pub const EELSKIN: AbilityId = AbilityId(711);
    pub const SONG_OF_THE_SIREN: AbilityId = AbilityId(712);
    pub const SONG_OF_THE_SIREN_CANCEL: AbilityId = AbilityId(713);
    pub const SUMMON_WOLVES: AbilityId = AbilityId(714);
    pub const HOWL: AbilityId = AbilityId(715);
    pub const FERAL_IMPULSE: AbilityId = AbilityId(716);
    pub const WOLF_BITE: AbilityId = AbilityId(717);
    pub const PACK_HUNTER: AbilityId = AbilityId(718);
    pub const SHAPESHIFT: AbilityId = AbilityId(719);
    pub const LYCAN_WOLF_HIGHTAIL: AbilityId = AbilityId(720);
    pub const LYCAN_WOLF_CRIPPLE: AbilityId = AbilityId(721);
    pub const LYCAN_WOLF_INVISIBILITY: AbilityId = AbilityId(722);
    pub const REEL_IN_AD: AbilityId = AbilityId(723);
    /// Beastmaster's Wild Axes (`beastmaster_wild_axes`): boomerang axes felling trees and amplifying damage.
    pub const WILD_AXES: AbilityId = AbilityId(724);
    /// Beastmaster's Call of the Wild: Razorback (`beastmaster_summon_razorback`): summons a slowing Boar.
    pub const SUMMON_RAZORBACK: AbilityId = AbilityId(725);
    /// Beastmaster's Call of the Wild: Raptor (`beastmaster_summon_raptor`): summons diving Raptors.
    pub const SUMMON_RAPTOR: AbilityId = AbilityId(726);
    /// Beastmaster's Inner Beast (`beastmaster_inner_beast`): innate attack speed aura.
    pub const INNER_BEAST: AbilityId = AbilityId(727);
    /// Beastmaster's Call of the Wild: Thunderhide (`beastmaster_summon_thunderhide`): Scepter ancient summon.
    pub const SUMMON_THUNDERHIDE: AbilityId = AbilityId(728);
    /// Beastmaster's Primal Roar (`beastmaster_primal_roar`): BKB-piercing stun, side knockback and speed boost.
    pub const PRIMAL_ROAR: AbilityId = AbilityId(729);
    /// Broodmother's Insatiable Hunger (`broodmother_insatiable_hunger`): bonus attack damage and lifesteal.
    pub const INSATIABLE_HUNGER: AbilityId = AbilityId(730);
    /// Broodmother's Spin Web (`broodmother_spin_web`): charge-based permanent web zones granting free pathing and speed.
    pub const SPIN_WEB: AbilityId = AbilityId(731);
    /// Broodmother's Incapacitating Bite (`broodmother_incapacitating_bite`): passive slow, blind, and bonus damage.
    pub const INCAPACITATING_BITE: AbilityId = AbilityId(732);
    /// Broodmother's Spinner's Snare (`broodmother_sticky_snare`): Scepter tripwire line root and magical DoT.
    pub const STICKY_SNARE: AbilityId = AbilityId(733);
    /// Broodmother's Spider's Milk (`broodmother_spiders_milk`): innate heal on nearby enemy deaths.
    pub const SPIDERS_MILK: AbilityId = AbilityId(734);
    /// Broodmother's Spawn Spiderlings (`broodmother_spawn_spiderlings`): nuke spawning Spiderlings on kill.
    pub const SPAWN_SPIDERLINGS: AbilityId = AbilityId(735);
    /// Destroys the selected Spin Web.
    pub const DESTROY_SPIN_WEB: AbilityId = AbilityId(736);
    /// Techies' Sticky Bomb (`techies_sticky_bomb`): lobbed bomb latching onto enemy hero, slowing and exploding.
    pub const STICKY_BOMB: AbilityId = AbilityId(737);
    /// Techies' Reactive Tazer (`techies_reactive_tazer`): bonus MS, attacker disarm/damage/dispel, and AoE explosion.
    pub const REACTIVE_TAZER: AbilityId = AbilityId(738);
    /// Techies' Blast Off! (`techies_suicide`): leap to target point with non-lethal self-damage, AoE Magical damage, and stun.
    pub const BLAST_OFF: AbilityId = AbilityId(739);
    /// Techies' Mutually Assured Destruction (`techies_mutually_assured_destruction`): innate mana regen and death/Shard barrel explosion.
    pub const MUTUALLY_ASSURED_DESTRUCTION: AbilityId = AbilityId(740);
    /// Techies' Minefield Sign (`techies_minefield_sign`): Scepter sign protecting mines and triggering moving-enemy minefield.
    pub const MINEFIELD_SIGN: AbilityId = AbilityId(741);
    /// Techies' Proximity Mines (`techies_land_mines`): charge-based invisible mines detonating for Magical damage and MR reduction.
    pub const PROXIMITY_MINES: AbilityId = AbilityId(742);
    /// Techies' Reactive Tazer Detonate (`techies_reactive_tazer_stop`): early detonation sub-ability.
    pub const REACTIVE_TAZER_STOP: AbilityId = AbilityId(743);
    /// Techies' Focused Detonate (`techies_focused_detonate`): manual detonation sub-ability for Shard M.A.D. barrel.
    pub const FOCUSED_DETONATE: AbilityId = AbilityId(744);
    /// Tinker's Laser (`tinker_laser`): unit-target Pure damage, 100% blind, and Scepter Shrink Ray.
    pub const LASER: AbilityId = AbilityId(745);
    /// Tinker's March of the Machines (`tinker_march_of_the_machines`): waves of clockwork bots dealing Magical damage (and Scepter ally heal).
    pub const MARCH_OF_THE_MACHINES: AbilityId = AbilityId(746);
    /// Tinker's Deploy Turrets (`tinker_deploy_turrets`): drops 3 missile-firing turrets with impact knockback and damage.
    pub const DEPLOY_TURRETS: AbilityId = AbilityId(747);
    /// Tinker's Warp Flare (`tinker_warp_grenade`): Shard projectile dealing Magical damage, teleporting target away, and reducing range.
    pub const WARP_GRENADE: AbilityId = AbilityId(748);
    /// Tinker's Keen Conveyance (`tinker_keen_teleport`): channeled teleport to friendly structures/creeps/heroes scaling with Rearm.
    pub const KEEN_TELEPORT: AbilityId = AbilityId(749);
    /// Tinker's Rearm (`tinker_rearm`): channeled ability refreshing all other ability cooldowns.
    pub const REARM: AbilityId = AbilityId(750);
    /// Tinker's Eureka! (`tinker_eureka`): innate granting item cooldown reduction scaling with Intelligence.
    pub const EUREKA: AbilityId = AbilityId(751);
    /// Keeper of the Light's Illuminate (`keeper_of_the_light_illuminate`): channeled wave of light.
    pub const ILLUMINATE: AbilityId = AbilityId(752);
    /// Keeper of the Light's Blinding Light (`keeper_of_the_light_blinding_light`): AoE nuke, knockback, and blind.
    pub const BLINDING_LIGHT: AbilityId = AbilityId(753);
    /// Keeper of the Light's Chakra Magic (`keeper_of_the_light_chakra_magic`): ally mana restore and cooldown reduction.
    pub const CHAKRA_MAGIC: AbilityId = AbilityId(754);
    /// Keeper of the Light's Solar Bind (`keeper_of_the_light_radiant_bind`): Spirit Form magic resistance reduction and movement slow.
    pub const SOLAR_BIND: AbilityId = AbilityId(755);
    /// Keeper of the Light's Will-O-Wisp (`keeper_of_the_light_will_o_wisp`): Scepter hypnotic Ignis Fatuus beacon.
    pub const WILL_O_WISP: AbilityId = AbilityId(756);
    /// Keeper of the Light's Spirit Form (`keeper_of_the_light_spirit_form`): bonus speed, cast range, ghost Illuminate, and Solar Bind.
    pub const SPIRIT_FORM: AbilityId = AbilityId(757);
    /// Keeper of the Light's Release Illuminate (`keeper_of_the_light_illuminate_end`): releases charging Illuminate early.
    pub const ILLUMINATE_END: AbilityId = AbilityId(758);
    /// Keeper of the Light's Bright Speed (`keeper_of_the_light_bright_speed`): innate speed from Intelligence and movement vision.
    pub const BRIGHT_SPEED: AbilityId = AbilityId(759);
    /// Elder Titan's Echo Stomp (`elder_titan_echo_stomp`): channeled dual-source AoE damage and sleep.
    pub const ECHO_STOMP: AbilityId = AbilityId(760);
    /// Elder Titan's Astral Spirit (`elder_titan_ancestral_spirit`): controllable spirit passing through foes for returning hero buffs.
    pub const ANCESTRAL_SPIRIT: AbilityId = AbilityId(761);
    /// Elder Titan's Natural Order (`elder_titan_natural_order`): dual aura reducing base armor and base magic resistance.
    pub const NATURAL_ORDER: AbilityId = AbilityId(762);
    /// Elder Titan's Move Astral Spirit (`elder_titan_move_spirit`): commands active Astral Spirit to move to a point.
    pub const MOVE_SPIRIT: AbilityId = AbilityId(763);
    /// Elder Titan's Momentum (`elder_titan_momentum`): innate armor (and talent attack speed) from bonus movement speed.
    pub const MOMENTUM: AbilityId = AbilityId(764);
    /// Elder Titan's Earth Splitter (`elder_titan_earth_splitter`): delayed BKB-piercing line crack pulling, slowing, and dealing % max-HP damage.
    pub const EARTH_SPLITTER: AbilityId = AbilityId(765);
    /// Elder Titan's Return Astral Spirit (`elder_titan_return_spirit`): recalls active Astral Spirit to Elder Titan.
    pub const RETURN_SPIRIT: AbilityId = AbilityId(766);
    /// The generic 40% Cleave talent.
    pub const TALENT_CLEAVE_40: AbilityId = AbilityId(767);
    /// Ringmaster's Tame the Beasts (`ringmaster_tame_the_beasts`): channeled whip dealing AoE magical damage and fear.
    pub const TAME_THE_BEASTS: AbilityId = AbilityId(768);
    /// Ringmaster's Escape Act (`ringmaster_the_box`): mobile untargetable box for an allied hero.
    pub const ESCAPE_ACT: AbilityId = AbilityId(769);
    /// Ringmaster's Impalement Arts (`ringmaster_impalement`): charge-based linear dagger with max-HP% bleed and slow.
    pub const IMPALEMENT_ARTS: AbilityId = AbilityId(770);
    /// Ringmaster's empty Dark Carnival Souvenir slot (`ringmaster_empty_souvenir`).
    pub const EMPTY_SOUVENIR: AbilityId = AbilityId(771);
    /// Ringmaster's Spotlight (`ringmaster_spotlight`, Shard): sweeping True Sight, miss chance, and illusion damage.
    pub const SPOTLIGHT: AbilityId = AbilityId(772);
    /// Ringmaster's Wheel of Wonder (`ringmaster_wheel`): hypnotic wheel that mesmerizes, slows, burns, and explodes.
    pub const WHEEL_OF_WONDER: AbilityId = AbilityId(773);
    /// Ringmaster's Tame the Beasts early crack sub-ability (`ringmaster_tame_the_beasts_crack`).
    pub const TAME_THE_BEASTS_CRACK: AbilityId = AbilityId(774);
    /// Ringmaster's Dark Carnival Barker innate (`ringmaster_dark_carnival_souvenirs`).
    pub const DARK_CARNIVAL_SOUVENIRS: AbilityId = AbilityId(775);
    /// Ringmaster's Funhouse Mirror souvenir (`ringmaster_funhouse_mirror`).
    pub const FUNHOUSE_MIRROR: AbilityId = AbilityId(776);
    /// Ringmaster's Strongman Tonic souvenir (`ringmaster_strongman_tonic`).
    pub const STRONGMAN_TONIC: AbilityId = AbilityId(777);
    /// Ringmaster's Whoopee Cushion souvenir (`ringmaster_whoopee_cushion`).
    pub const WHOOPEE_CUSHION: AbilityId = AbilityId(778);
    /// Ringmaster's Unicycle souvenir (`ringmaster_summon_unicycle`).
    pub const SUMMON_UNICYCLE: AbilityId = AbilityId(779);
    /// Largo's Catchy Lick (`largo_catchy_lick`): pulls ally/enemy, basic dispels, damages enemies, grants regen.
    pub const CATCHY_LICK: AbilityId = AbilityId(780);
    /// Largo's Frogstomp (`largo_frogstomp`): ground AoE pulsing magical damage, ministuns, and slow.
    pub const FROGSTOMP: AbilityId = AbilityId(781);
    /// Largo's Croak of Genius (`largo_croak_of_genius`): ally mana cost reduction and reverberating spell damage.
    pub const CROAK_OF_GENIUS: AbilityId = AbilityId(782);
    /// Largo's Encore innate (`largo_encore`): buff duration amplification and Shard unit-target buff repeat.
    pub const ENCORE: AbilityId = AbilityId(783);
    /// Largo's Amphibian Rhapsody (`largo_amphibian_rhapsody`): toggle bard stance with rhythm songs and Groovin' stacks.
    pub const AMPHIBIAN_RHAPSODY: AbilityId = AbilityId(784);
    /// Largo's Bullbelly Blitz rhythm song (`largo_song_fight_song`).
    pub const LARGO_SONG_FIGHT_SONG: AbilityId = AbilityId(785);
    /// Largo's Hotfeet Hustle rhythm song (`largo_song_double_time`).
    pub const LARGO_SONG_DOUBLE_TIME: AbilityId = AbilityId(786);
    /// Largo's Island Elixir rhythm song (`largo_song_good_vibrations`).
    pub const LARGO_SONG_GOOD_VIBRATIONS: AbilityId = AbilityId(787);
    /// Oracle's Fortune's End (`oracle_fortunes_end`): channeled AoE purge, Magical nuke, and root.
    pub const FORTUNES_END: AbilityId = AbilityId(788);
    /// Oracle's Fate's Edict (`oracle_fates_edict`): disarms enemies or grants 100% magic resistance to allies.
    pub const FATES_EDICT: AbilityId = AbilityId(789);
    /// Oracle's Purifying Flames (`oracle_purifying_flames`): instant Magical burst (non-lethal on allies) followed by HP regeneration.
    pub const PURIFYING_FLAMES: AbilityId = AbilityId(790);
    /// Oracle's Rain of Destiny (`oracle_rain_of_destiny`): Shard ground zone healing allies and damaging enemies with heal amp shifts.
    pub const RAIN_OF_DESTINY: AbilityId = AbilityId(791);
    /// Oracle's Diviner's Deck (`oracle_diviners_deck`): Scepter passive drawing rotating Tarot Card buffs every 90s.
    pub const DIVINERS_DECK: AbilityId = AbilityId(792);
    /// Oracle's False Promise (`oracle_false_promise`): allied Strong Dispel delaying all incoming damage and doubling delayed heals.
    pub const FALSE_PROMISE: AbilityId = AbilityId(793);
    /// Oracle's Prognosticate (`oracle_prognosticate`): innate power rune and Roshan respawn foresight.
    pub const PROGNOSTICATE: AbilityId = AbilityId(794);
    /// Io's Tether (`wisp_tether`): links to an ally, matching movement speed and transferring HP/Mana restoration.
    pub const WISP_TETHER: AbilityId = AbilityId(795);
    /// Io's Spirits (`wisp_spirits`): summons 5 orbiting spirits that damage creeps and explode on enemy heroes.
    pub const WISP_SPIRITS: AbilityId = AbilityId(796);
    /// Io's Overcharge (`wisp_overcharge`): grants attack speed, spell amplification, and % max-HP regen to Io and tethered ally.
    pub const WISP_OVERCHARGE: AbilityId = AbilityId(797);
    /// Io's Spirits In (`wisp_spirits_in`): toggles orbiting spirits inward toward Io.
    pub const WISP_SPIRITS_IN: AbilityId = AbilityId(798);
    /// Io's Spirits Out (`wisp_spirits_out`): toggles orbiting spirits outward from Io.
    pub const WISP_SPIRITS_OUT: AbilityId = AbilityId(799);
    /// Io's Relocate (`wisp_relocate`): global delayed teleport for Io and tethered ally with automatic return.
    pub const WISP_RELOCATE: AbilityId = AbilityId(800);
    /// Io's Break Tether (`wisp_tether_break`): severs the active Tether link.
    pub const WISP_TETHER_BREAK: AbilityId = AbilityId(801);
    /// Io's Equilibrium (`wisp_equilibrium`): innate scaling outgoing damage amp at high HP and heal amp at low HP.
    pub const WISP_EQUILIBRIUM: AbilityId = AbilityId(802);
    /// Earth Spirit's Boulder Smash (`earth_spirit_boulder_smash`): kicks a Stone Remnant or unit.
    pub const BOULDER_SMASH: AbilityId = AbilityId(803);
    /// Earth Spirit's Rolling Boulder (`earth_spirit_rolling_boulder`): invulnerable roll that stuns on hero impact.
    pub const ROLLING_BOULDER: AbilityId = AbilityId(804);
    /// Earth Spirit's Geomagnetic Grip (`earth_spirit_geomagnetic_grip`): pulls a Stone Remnant or ally, silencing enemies.
    pub const GEOMAGNETIC_GRIP: AbilityId = AbilityId(805);
    /// Earth Spirit's Stone Remnant (`earth_spirit_stone_caller`): charge-based innate placing invulnerable Stone Remnants.
    pub const STONE_CALLER: AbilityId = AbilityId(806);
    /// Earth Spirit's Enchant Remnant (`earth_spirit_petrify`): Scepter ability turning a hero into a kickable stone.
    pub const PETRIFY: AbilityId = AbilityId(807);
    /// Earth Spirit's Magnetize (`earth_spirit_magnetize`): AoE magical DoT refreshed by Stone Remnants.
    pub const MAGNETIZE: AbilityId = AbilityId(808);
    /// Visage's Grave Chill (`visage_grave_chill`): drains MS and AS from an enemy for Visage and nearby Familiars.
    pub const GRAVE_CHILL: AbilityId = AbilityId(809);
    /// Visage's Soul Assumption (`visage_soul_assumption`): unleashes accumulated soul charges as magical burst.
    pub const SOUL_ASSUMPTION: AbilityId = AbilityId(810);
    /// Visage's Gravekeeper's Cloak (`visage_gravekeepers_cloak`): layered damage reduction passive and Familiar aura.
    pub const GRAVEKEEPERS_CLOAK: AbilityId = AbilityId(811);
    /// Visage's Stone Form self-cast (`visage_stone_form_self_cast`): commands the nearest ready Familiar to land.
    pub const STONE_FORM_SELF_CAST: AbilityId = AbilityId(812);
    /// Visage's Silent as the Grave (`visage_silent_as_the_grave`): innate flying/MS buff upgraded by Scepter with invisibility.
    pub const SILENT_AS_THE_GRAVE: AbilityId = AbilityId(813);
    /// Visage's Summon Familiars (`visage_summon_familiars`): summons controllable flying Familiars.
    pub const SUMMON_FAMILIARS: AbilityId = AbilityId(814);
    /// Visage's Familiar Stone Form (`visage_summon_familiars_stone_form`): Familiar ability that lands in Stone Form.
    pub const SUMMON_FAMILIARS_STONE_FORM: AbilityId = AbilityId(815);
    /// Gravekeeper's Cloak Shard ability that turns its bearer into stone.
    pub const CLOAK_STONE_FORM: AbilityId = AbilityId(816);
    /// A Familiar's command to return to its owner after a delay.
    pub const SUMMON_FAMILIARS_RECALL: AbilityId = AbilityId(817);
    /// Tormentor's Unyielding Shield (`miniboss_unyielding_shield`).
    pub const MINIBOSS_UNYIELDING_SHIELD: AbilityId = AbilityId(818);
    /// Tormentor's Reflect (`miniboss_reflect`).
    pub const MINIBOSS_REFLECT: AbilityId = AbilityId(819);
    /// Tormentor's The Shining (`miniboss_radiance`).
    pub const MINIBOSS_RADIANCE: AbilityId = AbilityId(820);
    /// Tormentor's Alleviation (`miniboss_alleviation`).
    pub const MINIBOSS_ALLEVIATION: AbilityId = AbilityId(821);
    /// Invoker's Quas (`invoker_quas`): conjures an ice orb granting HP regen per instance.
    pub const QUAS: AbilityId = AbilityId(822);
    /// Invoker's Wex (`invoker_wex`): conjures a storm orb granting move and attack speed per instance.
    pub const WEX: AbilityId = AbilityId(823);
    /// Invoker's Exort (`invoker_exort`): conjures a fire orb granting attack damage per instance.
    pub const EXORT: AbilityId = AbilityId(824);
    /// Invoker's Invoke (`invoker_invoke`): innate combining the three active orbs into a spell.
    pub const INVOKE: AbilityId = AbilityId(825);
    /// Invoker's Cold Snap (`invoker_cold_snap`, QQQ): freezes a target again whenever it takes damage.
    pub const COLD_SNAP: AbilityId = AbilityId(826);
    /// Invoker's Ghost Walk (`invoker_ghost_walk`, QQW): invisibility slowing nearby enemies.
    pub const GHOST_WALK: AbilityId = AbilityId(827);
    /// Invoker's Tornado (`invoker_tornado`, WWQ): linear cyclone lifting and dispelling enemies.
    pub const TORNADO: AbilityId = AbilityId(828);
    /// Invoker's E.M.P. (`invoker_emp`, WWW): delayed area mana burn dealing damage for mana burned.
    pub const EMP: AbilityId = AbilityId(829);
    /// Invoker's Alacrity (`invoker_alacrity`, WWE): attack speed and damage buff on an ally.
    pub const ALACRITY: AbilityId = AbilityId(830);
    /// Invoker's Chaos Meteor (`invoker_chaos_meteor`, EEW): rolling meteor burning enemies in its path.
    pub const CHAOS_METEOR: AbilityId = AbilityId(831);
    /// Invoker's Sun Strike (`invoker_sun_strike`, EEE): global delayed pure blast split among heroes.
    pub const SUN_STRIKE: AbilityId = AbilityId(832);
    /// Invoker's Forge Spirit (`invoker_forge_spirit`, EEQ): summons Forged Spirits.
    pub const FORGE_SPIRIT: AbilityId = AbilityId(833);
    /// Invoker's Ice Wall (`invoker_ice_wall`, QQE): wall of ice slowing and burning enemies.
    pub const ICE_WALL: AbilityId = AbilityId(834);
    /// Invoker's Deafening Blast (`invoker_deafening_blast`, QWE): cone wave knocking back and disarming.
    pub const DEAFENING_BLAST: AbilityId = AbilityId(835);
    /// A Forged Spirit's Melting Strike (`forged_spirit_melting_strike`): attacks strip armor.
    pub const FORGED_SPIRIT_MELTING_STRIKE: AbilityId = AbilityId(836);
    /// Kez's Echo Slash (`kez_echo_slash`, Katana): a forward slash that echoes along its line.
    pub const ECHO_SLASH: AbilityId = AbilityId(837);
    /// Kez's Grappling Claw (`kez_grappling_claw`, Katana): pulls Kez to an enemy, slowing and striking it.
    pub const GRAPPLING_CLAW: AbilityId = AbilityId(838);
    /// Kez's Kazurai Katana (`kez_kazurai_katana`, Katana): attacks bleed; the active impales and opens the bleed.
    pub const KAZURAI_KATANA: AbilityId = AbilityId(839);
    /// Kez's Switch Discipline (`kez_switch_weapons`): innate swap between the Katana and Sai stances.
    pub const SWITCH_DISCIPLINE: AbilityId = AbilityId(840);
    /// Kez's Raptor Dance (`kez_raptor_dance`, Katana ultimate): invulnerable strikes around Kez that heal him.
    pub const RAPTOR_DANCE: AbilityId = AbilityId(841);
    /// Kez's Falcon Rush (`kez_falcon_rush`, Sai): attacks echo for extra damage while it lasts.
    pub const FALCON_RUSH: AbilityId = AbilityId(842);
    /// Kez's Talon Toss (`kez_talon_toss`, Sai): a thrown talon that damages and silences.
    pub const TALON_TOSS: AbilityId = AbilityId(843);
    /// Kez's Shodo Sai (`kez_shodo_sai`, Sai): marked targets take a critical stun; the active parries.
    pub const SHODO_SAI: AbilityId = AbilityId(844);
    /// Kez's Raven's Veil (`kez_ravens_veil`, Sai ultimate): marks enemy heroes and turns Kez invisible.
    pub const RAVENS_VEIL: AbilityId = AbilityId(845);
    /// Ends Shodo Sai's parry early (`kez_shodo_sai_parry_cancel`).
    pub const SHODO_SAI_PARRY_CANCEL: AbilityId = AbilityId(846);
    /// Morphling's Waveform (`morphling_waveform`): an invulnerable surge damaging what it passes.
    pub const WAVEFORM: AbilityId = AbilityId(847);
    /// Morphling's Adaptive Strike (`morphling_adaptive_strike_agi`): damage by Agility, stun and knockback by Strength.
    pub const ADAPTIVE_STRIKE: AbilityId = AbilityId(848);
    /// Morphling's Attribute Shift (Agility Gain) (`morphling_morph_agi`): shifts Strength into Agility.
    pub const ATTRIBUTE_SHIFT_AGI: AbilityId = AbilityId(849);
    /// Morphling's Attribute Shift (Strength Gain) (`morphling_morph_str`): shifts Agility into Strength.
    pub const ATTRIBUTE_SHIFT_STR: AbilityId = AbilityId(850);
    /// Morphling's Morph (`morphling_replicate`): takes a hero's basic abilities as a form.
    pub const MORPH: AbilityId = AbilityId(851);
    /// Morphling's Morph toggle (`morphling_morph_replicate`): trades between its own form and the copied one.
    pub const MORPH_REPLICATE: AbilityId = AbilityId(852);
    /// Morphling's innate Ebb and Flow (`morphling_ebb_and_flow`).
    pub const EBB_AND_FLOW: AbilityId = AbilityId(853);
    /// Rubick's Telekinesis (`rubick_telekinesis`): lifts a unit and stuns where it lands.
    pub const TELEKINESIS: AbilityId = AbilityId(854);
    /// Rubick's Telekinesis Land (`rubick_telekinesis_land`): picks where the lifted unit lands.
    pub const TELEKINESIS_LAND: AbilityId = AbilityId(855);
    /// Rubick's Fade Bolt (`rubick_fade_bolt`): a bolt bouncing between enemies.
    pub const FADE_BOLT: AbilityId = AbilityId(856);
    /// Rubick's Arcane Supremacy (`rubick_arcane_supremacy`): cast range and spell amplification.
    pub const ARCANE_SUPREMACY: AbilityId = AbilityId(857);
    /// Rubick's Spell Steal (`rubick_spell_steal`): copies an enemy hero's last spell.
    pub const SPELL_STEAL: AbilityId = AbilityId(858);
    /// Rubick's innate Curiosity (`rubick_curiosity`).
    pub const CURIOSITY: AbilityId = AbilityId(859);
    /// Rubick's Telekinesis Land for a thrown ally or himself (`rubick_telekinesis_land_self`).
    pub const TELEKINESIS_LAND_SELF: AbilityId = AbilityId(860);
    /// Arc Warden's Flux (`arc_warden_flux`): a damage-over-time slow that works only while its target stands alone.
    pub const FLUX: AbilityId = AbilityId(861);
    /// Arc Warden's Magnetic Field (`arc_warden_magnetic_field`): a ground zone that evades outside attacks and speeds up inside allies.
    pub const MAGNETIC_FIELD: AbilityId = AbilityId(862);
    /// Arc Warden's Spark Wraith (`arc_warden_spark_wraith`): a delayed ground zone that launches one homing wraith.
    pub const SPARK_WRAITH: AbilityId = AbilityId(863);
    /// Arc Warden's Runic Infusion (`arc_warden_runic_infusion`): innate attribute stacks for each Power Rune taken.
    pub const RUNIC_INFUSION: AbilityId = AbilityId(864);
    /// Arc Warden's Tempest Double (`arc_warden_tempest_double`): summons a controllable copy that weakens over its lifetime.
    pub const TEMPEST_DOUBLE: AbilityId = AbilityId(865);
    /// Lone Druid's Entangle (`lone_druid_entangle`): stacks that root, with an area active.
    pub const LONE_DRUID_ENTANGLE: AbilityId = AbilityId(866);
    /// Lone Druid's Spirit Link (`lone_druid_spirit_link`): shared speed and lifesteal with the bear.
    pub const LONE_DRUID_SPIRIT_LINK: AbilityId = AbilityId(867);
    /// Lone Druid's Savage Roar (`lone_druid_savage_roar`): area fear and speed.
    pub const LONE_DRUID_SAVAGE_ROAR: AbilityId = AbilityId(868);
    /// Lone Druid's Summon Spirit Bear (`lone_druid_spirit_bear`): the persistent bear companion.
    pub const SPIRIT_BEAR: AbilityId = AbilityId(869);
    /// Lone Druid's True Form (`lone_druid_true_form`): melee transformation.
    pub const LONE_DRUID_TRUE_FORM: AbilityId = AbilityId(870);
    /// The bear's Return (`lone_druid_spirit_bear_return`): channelled teleport to the druid.
    pub const SPIRIT_BEAR_RETURN: AbilityId = AbilityId(871);
    /// The bear's Entangling Claws (`lone_druid_spirit_bear_entangle`).
    pub const SPIRIT_BEAR_ENTANGLE: AbilityId = AbilityId(872);
    /// The bear's Savage Roar (`lone_druid_savage_roar_bear`).
    pub const SAVAGE_ROAR_BEAR: AbilityId = AbilityId(873);
    /// The bear's Demolish (`lone_druid_spirit_bear_demolish`): bonus damage to buildings.
    pub const SPIRIT_BEAR_DEMOLISH: AbilityId = AbilityId(874);
    /// The bear's Spirit Link (`lone_druid_spirit_bear_spirit_link`).
    pub const SPIRIT_BEAR_SPIRIT_LINK: AbilityId = AbilityId(875);
    /// Chen's Penitence (`chen_penitence`): pure-damage projectile that slows and speeds allied attacks on its target.
    pub const PENITENCE: AbilityId = AbilityId(876);
    /// Chen's Holy Persuasion (`chen_holy_persuasion`): converts a creep in place, or cast on Chen recalls his army to him.
    pub const HOLY_PERSUASION: AbilityId = AbilityId(877);
    /// Chen's Divine Favor (`chen_divine_favor`): regeneration aura and an armor and heal amplification buff.
    pub const DIVINE_FAVOR: AbilityId = AbilityId(878);
    /// Chen's innate Zealot (`chen_zealot`): persuaded creeps' health floor and bonuses, and raising the Anointed Zealot.
    pub const ZEALOT: AbilityId = AbilityId(879);
    /// Chen's Hand of God (`chen_hand_of_god`): global heal of allied heroes and Chen's creeps.
    pub const HAND_OF_GOD: AbilityId = AbilityId(880);
    /// A persuaded creep's Anoint (`chen_anoint`): makes it Chen's one Anointed Zealot.
    pub const ANOINT: AbilityId = AbilityId(881);
    /// Brewmaster's Thunder Clap (`brewmaster_thunder_clap`): magical damage and a slow around him.
    pub const THUNDER_CLAP: AbilityId = AbilityId(882);
    /// Brewmaster's Cinder Brew (`brewmaster_cinder_brew`): douses an area, slowing; spell damage ignites the doused.
    pub const CINDER_BREW: AbilityId = AbilityId(883);
    /// Brewmaster's Drunken Brawler (`brewmaster_drunken_brawler`): cycles the Earth, Storm, Fire and Void stances.
    pub const DRUNKEN_BRAWLER: AbilityId = AbilityId(884);
    /// Brewmaster's innate Liquid Courage (`brewmaster_liquid_courage`): status resistance and speed after heavy damage.
    pub const LIQUID_COURAGE: AbilityId = AbilityId(885);
    /// Brewmaster's Primal Split (`brewmaster_primal_split`): splits into the Earth, Storm and Fire Brewlings.
    pub const PRIMAL_SPLIT: AbilityId = AbilityId(886);
    /// The Earth Brewling's Hurl Boulder (`brewmaster_earth_hurl_boulder`): a stunning magical projectile.
    pub const HURL_BOULDER: AbilityId = AbilityId(887);
    /// The Earth Brewling's Demolish (`brewmaster_earth_pulverize`): bonus damage to buildings.
    pub const DEMOLISH: AbilityId = AbilityId(888);
    /// The Earth Brewling's Earth Element (`brewmaster_earth_spell_immunity`): magic and status resistance.
    pub const EARTH_ELEMENT: AbilityId = AbilityId(889);
    /// The Storm Brewling's Dispel Magic (`brewmaster_storm_dispel_magic`): an area dispel that destroys summons.
    pub const DISPEL_MAGIC: AbilityId = AbilityId(890);
    /// The Storm Brewling's Cyclone (`brewmaster_storm_cyclone`): lifts an enemy out of the fight.
    pub const STORM_CYCLONE: AbilityId = AbilityId(891);
    /// The Storm Brewling's Wind Walk (`brewmaster_storm_wind_walk`): invisibility, speed and a bonus strike.
    pub const WIND_WALK: AbilityId = AbilityId(892);
    /// The Fire Brewling's Cinder Dash (`brewmaster_fire_pull`): drags a unit along a line, damaging enemies.
    pub const CINDER_DASH: AbilityId = AbilityId(893);
    /// The Fire Brewling's Permanent Immolation (`brewmaster_fire_permanent_immolation`): burns nearby enemies.
    pub const PERMANENT_IMMOLATION: AbilityId = AbilityId(894);
    /// The Fire Brewling's Permanent Phase (`brewmaster_fire_phase`): unobstructed movement and status resistance.
    pub const PERMANENT_PHASE: AbilityId = AbilityId(895);
    /// A Brewling's Scepter Cancel (`brewmaster_primal_split_cancel`): ends Primal Split early.
    pub const PRIMAL_SPLIT_CANCEL: AbilityId = AbilityId(896);
    /// Meepo's Earthbind (`meepo_earthbind`): a thrown net that roots an area and breaks teleports.
    pub const EARTHBIND: AbilityId = AbilityId(897);
    /// Meepo's Poof (`meepo_poof`): teleports to a Meepo, damaging enemies where it leaves and lands.
    pub const POOF: AbilityId = AbilityId(898);
    /// Meepo's Ransack (`meepo_ransack`): attacks steal health for every living Meepo.
    pub const RANSACK: AbilityId = AbilityId(899);
    /// Meepo's Scepter Dig (`meepo_petrify`): an invulnerable stone that restores health.
    pub const MEEPO_PETRIFY: AbilityId = AbilityId(900);
    /// Meepo's innate Geomancy (`meepo_geomancy`).
    pub const GEOMANCY: AbilityId = AbilityId(901);
    /// Meepo's Divided We Stand (`meepo_divided_we_stand`): controllable clones that live and die as one.
    pub const DIVIDED_WE_STAND: AbilityId = AbilityId(902);
    /// Meepo's Shard Fling (`meepo_fling_release`): throws a nearby Meepo at a point, slowing and damaging there.
    pub const FLING_RELEASE: AbilityId = AbilityId(903);
    /// A courier's Go to Secret Shop (`courier_go_to_secretshop`).
    pub const COURIER_GO_TO_SECRET_SHOP: AbilityId = AbilityId(904);
    /// A courier's Auto-Deliver toggle (`courier_autodeliver`).
    pub const COURIER_AUTODELIVER: AbilityId = AbilityId(905);
    /// A courier's Take Stash and Transfer Items (`courier_take_stash_and_transfer_items`).
    pub const COURIER_TAKE_STASH_AND_TRANSFER: AbilityId = AbilityId(906);
    /// A courier's Return Stash Items (`courier_return_stash_items`).
    pub const COURIER_RETURN_STASH: AbilityId = AbilityId(907);
    /// A courier's Transfer Items to Other Player (`courier_transfer_items_to_other_player`).
    pub const COURIER_TRANSFER_TO_OTHER: AbilityId = AbilityId(908);
}

/// Selects one purchasable item.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(pub u16);

impl ItemId {
    /// Boots of Speed.
    pub const BOOTS: ItemId = ItemId(0);
    pub const CLARITY: ItemId = ItemId(1);
    pub const HEALING_SALVE: ItemId = ItemId(2);
    pub const IRON_BRANCH: ItemId = ItemId(3);
    pub const OBSERVER_WARD: ItemId = ItemId(4);
    pub const QUELLING_BLADE: ItemId = ItemId(5);
    pub const SENTRY_WARD: ItemId = ItemId(6);
    pub const TANGO: ItemId = ItemId(7);
    pub const TOWN_PORTAL_SCROLL: ItemId = ItemId(8);
    pub const CIRCLET: ItemId = ItemId(9);
    /// Gauntlets of Strength.
    pub const GAUNTLETS: ItemId = ItemId(10);
    /// Slippers of Agility.
    pub const SLIPPERS: ItemId = ItemId(11);
    /// Mantle of Intelligence.
    pub const MANTLE: ItemId = ItemId(12);
    /// Belt of Strength.
    pub const BELT: ItemId = ItemId(13);
    /// Band of Elvenskin.
    pub const BAND: ItemId = ItemId(14);
    /// Robe of the Magi.
    pub const ROBE: ItemId = ItemId(15);
    pub const OGRE_AXE: ItemId = ItemId(16);
    pub const BLADE_OF_ALACRITY: ItemId = ItemId(17);
    pub const STAFF_OF_WIZARDRY: ItemId = ItemId(18);
    /// Gloves of Haste.
    pub const GLOVES: ItemId = ItemId(19);
    pub const BLADES_OF_ATTACK: ItemId = ItemId(20);
    pub const BROADSWORD: ItemId = ItemId(21);
    pub const QUARTERSTAFF: ItemId = ItemId(22);
    pub const RING_OF_PROTECTION: ItemId = ItemId(23);
    pub const CHAINMAIL: ItemId = ItemId(24);
    pub const RING_OF_REGEN: ItemId = ItemId(25);
    /// Sage's Mask.
    pub const SAGES_MASK: ItemId = ItemId(26);
    pub const VITALITY_BOOSTER: ItemId = ItemId(27);
    pub const ENERGY_BOOSTER: ItemId = ItemId(28);
    pub const POWER_TREADS: ItemId = ItemId(29);
    pub const PHASE_BOOTS: ItemId = ItemId(30);
    pub const BLINK_DAGGER: ItemId = ItemId(31);
    pub const BRACER: ItemId = ItemId(32);
    pub const WRAITH_BAND: ItemId = ItemId(33);
    pub const NULL_TALISMAN: ItemId = ItemId(34);
    pub const MAGIC_STICK: ItemId = ItemId(35);
    pub const MAGIC_WAND: ItemId = ItemId(36);
    /// The recipe a Bracer is built with.
    pub const RECIPE_BRACER: ItemId = ItemId(38);
    /// The recipe a Wraith Band is built with.
    pub const RECIPE_WRAITH_BAND: ItemId = ItemId(39);
    /// The recipe a Null Talisman is built with.
    pub const RECIPE_NULL_TALISMAN: ItemId = ItemId(40);
    /// The recipe a Magic Wand is built with.
    pub const RECIPE_MAGIC_WAND: ItemId = ItemId(41);
    /// Enchanted Mango.
    pub const MANGO: ItemId = ItemId(42);
    pub const EAGLESONG: ItemId = ItemId(43);
    pub const CLAYMORE: ItemId = ItemId(44);
    pub const TALISMAN_OF_EVASION: ItemId = ItemId(45);
    pub const BUTTERFLY: ItemId = ItemId(46);
    pub const JAVELIN: ItemId = ItemId(47);
    pub const DEMON_EDGE: ItemId = ItemId(48);
    pub const BLITZ_KNUCKLES: ItemId = ItemId(49);
    /// The recipe a Monkey King Bar is built with.
    pub const RECIPE_MONKEY_KING_BAR: ItemId = ItemId(50);
    pub const MONKEY_KING_BAR: ItemId = ItemId(51);
    pub const WIND_LACE: ItemId = ItemId(52);
    pub const BLOOD_GRENADE: ItemId = ItemId(53);
    /// What an Observer Ward and a Sentry Ward held by one seat make together:
    /// Dota's `item_ward_dispenser`. Never bought.
    pub const WARD_DISPENSER: ItemId = ItemId(54);
    /// The one Tango a Tango cast on an ally leaves in its bag: Dota's
    /// `item_tango_single`, "Tango (Shared)". Never bought, gone after a while.
    pub const TANGO_SHARED: ItemId = ItemId(55);
    /// Dota's `item_bottle`: three charges of health and mana, refilled at
    /// the fountain, and a place to keep a rune.
    pub const BOTTLE: ItemId = ItemId(56);
    /// Dota's `item_famango`, the Healing Lotus a Lotus Pool grows: eaten, it
    /// mends 125 health and mana; three combine into a Great Healing Lotus.
    pub const HEALING_LOTUS: ItemId = ItemId(57);
    /// Dota's `item_great_famango`: mends 400; two combine into a Greater
    /// Healing Lotus.
    pub const GREAT_HEALING_LOTUS: ItemId = ItemId(58);
    /// Dota's `item_greater_famango`: mends 900.
    pub const GREATER_HEALING_LOTUS: ItemId = ItemId(59);
    /// Dota's `item_cheese`: a consumable Roshan drops, eaten for health and
    /// mana, and half of Royale with Cheese.
    pub const CHEESE: ItemId = ItemId(60);
    /// Dota's `item_royale_with_cheese` (public name Block of Cheese): three
    /// Greater Healing Lotuses and a Cheese combine into it.
    pub const ROYALE_WITH_CHEESE: ItemId = ItemId(61);
    /// Dota's `item_shawl`: magic resistance.
    pub const SHAWL: ItemId = ItemId(80);
    /// Dota's `item_cloak`: magic resistance.
    pub const CLOAK: ItemId = ItemId(81);
    /// Dota's `item_lifesteal` (public name Morbid Mask): attack lifesteal.
    pub const MORBID_MASK: ItemId = ItemId(82);
    /// Dota's `item_voodoo_mask`: spell lifesteal.
    pub const VOODOO_MASK: ItemId = ItemId(83);
    /// Dota's `item_faerie_fire`: eaten at once for health; damage while carried.
    pub const FAERIE_FIRE: ItemId = ItemId(84);
    /// Dota's `item_blight_stone` (public name Orb of Blight): its carrier's
    /// attacks corrupt armor.
    pub const BLIGHT_STONE: ItemId = ItemId(85);
    /// Dota's `item_orb_of_venom`: its carrier's attacks poison, once each
    /// cooldown.
    pub const ORB_OF_VENOM: ItemId = ItemId(86);
    /// Dota's `item_orb_of_frost`: its carrier's attacks slow and cut Health
    /// Restoration.
    pub const ORB_OF_FROST: ItemId = ItemId(87);
    /// Aegis of the Immortal, reclaimed by Roshan.
    pub const AEGIS: ItemId = ItemId(88);
    /// Consumable ability cooldown refresh.
    pub const REFRESHER_SHARD: ItemId = ItemId(89);
    /// A planted lane-creep protection aura.
    pub const ROSHANS_BANNER: ItemId = ItemId(90);
    /// Dota's `item_infused_raindrop`: a charge blocks a share of a large
    /// magical blow.
    pub const INFUSED_RAINDROP: ItemId = ItemId(91);
    /// Dota's `item_ghost`, the Ghost Scepter: its use turns the user
    /// ethereal.
    pub const GHOST_SCEPTER: ItemId = ItemId(92);
    /// Dota's `item_chasm_stone`: its carrier's radii grow by its AoE bonus.
    pub const CHASM_STONE: ItemId = ItemId(93);
    /// Dota's `item_oblivion_staff`: intelligence, attack speed and mana regeneration.
    pub const OBLIVION_STAFF: ItemId = ItemId(94);
    /// Dota's `item_pers` (public name Perseverance): health and mana regeneration.
    pub const PERSEVERANCE: ItemId = ItemId(95);
    /// Dota's `item_soul_booster`: health and mana.
    pub const SOUL_BOOSTER: ItemId = ItemId(96);
    /// Dota's `item_falcon_blade`: health, mana regeneration and damage.
    pub const FALCON_BLADE: ItemId = ItemId(97);
    /// Dota's `item_yasha`: agility, attack speed and a percent of movement speed.
    pub const YASHA: ItemId = ItemId(99);
    /// Dota's `item_sange`: strength, slow resistance and Health Restoration.
    pub const SANGE: ItemId = ItemId(101);
    /// Dota's `item_kaya`: intelligence, spell amplification and mana regeneration amplification.
    pub const KAYA: ItemId = ItemId(103);
    /// Dota's `item_sange_and_yasha`: Sange's and Yasha's stats and status resistance.
    pub const SANGE_AND_YASHA: ItemId = ItemId(105);
    /// Dota's `item_kaya_and_sange`: Kaya's and Sange's stats and a cut of mana costs.
    pub const KAYA_AND_SANGE: ItemId = ItemId(106);
    /// Dota's `item_yasha_and_kaya`: Yasha's and Kaya's stats and cast speed.
    pub const YASHA_AND_KAYA: ItemId = ItemId(107);
    /// Dota's `item_aether_lens`: mana, mana regeneration and a cast range bonus.
    pub const AETHER_LENS: ItemId = ItemId(108);
    /// Dota's `item_octarine_core`: health, mana, mana regeneration and a cut of cooldowns.
    pub const OCTARINE_CORE: ItemId = ItemId(110);
    /// Dota's `item_dragon_lance`: strength, agility and a ranged carrier's attack range.
    pub const DRAGON_LANCE: ItemId = ItemId(112);
    /// Dota's `item_heart` (public name Heart of Tarrasque): strength and a share of the maximum
    /// and of the missing health regenerated.
    pub const HEART: ItemId = ItemId(114);
    /// Dota's `item_lesser_crit`: damage and a critical strike.
    pub const CRYSTALYS: ItemId = ItemId(117);
    /// Dota's `item_greater_crit`: damage and a critical strike.
    pub const DAEDALUS: ItemId = ItemId(119);
    /// Dota's `item_revenants_brooch`: damage, spell lifesteal and a critical strike landed as
    /// magic.
    pub const REVENANTS_BROOCH: ItemId = ItemId(121);
    /// Dota's `item_basher`: strength, damage and a bash.
    pub const SKULL_BASHER: ItemId = ItemId(123);
    /// Dota's `item_bfury`: damage, regeneration, a quell, a cleave and a tree felled.
    pub const BATTLE_FURY: ItemId = ItemId(125);
    /// Dota's `item_maelstrom`: damage, attack speed and chain lightning.
    pub const MAELSTROM: ItemId = ItemId(126);
    /// Dota's `item_specialists_array`: agility, damage and a split shot.
    pub const SPECIALISTS_ARRAY: ItemId = ItemId(128);
    /// Dota's `item_vanguard`: health, regeneration and a damage block.
    pub const VANGUARD: ItemId = ItemId(129);
    /// Dota's `item_grisgris`: Witch Doctor's innate gold-accumulating consumable.
    pub const GRISGRIS: ItemId = ItemId(230);
    pub const RECIPE_DAGON: ItemId = ItemId(273);
    pub const DAGON: ItemId = ItemId(274);
    pub const DAGON_2: ItemId = ItemId(275);
    pub const DAGON_3: ItemId = ItemId(276);
    pub const DAGON_4: ItemId = ItemId(277);
    pub const DAGON_5: ItemId = ItemId(278);
    pub const SKADI: ItemId = ItemId(279);
    pub const DESOLATOR: ItemId = ItemId(280);
    pub const MAGE_SLAYER: ItemId = ItemId(281);
    pub const RECIPE_WITCH_BLADE: ItemId = ItemId(282);
    pub const WITCH_BLADE: ItemId = ItemId(283);
    pub const RECIPE_DEVASTATOR: ItemId = ItemId(284);
    pub const DEVASTATOR: ItemId = ItemId(285);
    pub const RECIPE_HYDRAS_BREATH: ItemId = ItemId(286);
    pub const HYDRAS_BREATH: ItemId = ItemId(287);
    pub const RECIPE_DIFFUSAL_BLADE: ItemId = ItemId(288);
    pub const DIFFUSAL_BLADE: ItemId = ItemId(289);
    pub const RECIPE_DISPERSER: ItemId = ItemId(290);
    pub const DISPERSER: ItemId = ItemId(291);
    pub const ECHO_SABRE: ItemId = ItemId(292);
    /// Dota's `item_arcane_blink`: Arcane Blink.
    pub const ARCANE_BLINK: ItemId = ItemId(293);
    /// Dota's `item_swift_blink`: Swift Blink.
    pub const SWIFT_BLINK: ItemId = ItemId(294);
    /// Dota's `item_overwhelming_blink`: Overwhelming Blink.
    pub const OVERWHELMING_BLINK: ItemId = ItemId(295);
    /// Dota's `item_force_staff`: Force Staff.
    pub const FORCE_STAFF: ItemId = ItemId(296);
    /// Dota's `item_hurricane_pike`: Hurricane Pike.
    pub const HURRICANE_PIKE: ItemId = ItemId(297);
    /// Dota's `item_harpoon`: Harpoon.
    pub const HARPOON: ItemId = ItemId(298);
    /// Dota's `item_caduceus`: Caduceus.
    pub const CADUCEUS: ItemId = ItemId(299);
    /// Dota's `item_cyclone`: Eul's Scepter of Divinity.
    pub const CYCLONE: ItemId = ItemId(300);
    /// Dota's `item_wind_waker`: Wind Waker.
    pub const WIND_WAKER: ItemId = ItemId(301);
    /// Dota's `item_sphere`: Linken's Sphere.
    pub const LINKENS_SPHERE: ItemId = ItemId(302);
    /// Dota's `item_lotus_orb`: Lotus Orb.
    pub const LOTUS_ORB: ItemId = ItemId(303);
    /// Dota's `item_shadow_amulet`: Shadow Amulet.
    pub const SHADOW_AMULET: ItemId = ItemId(304);
    /// Dota's `item_glimmer_cape`: Glimmer Cape.
    pub const GLIMMER_CAPE: ItemId = ItemId(305);
    /// Dota's `item_invis_sword`: Shadow Blade.
    pub const SHADOW_BLADE: ItemId = ItemId(306);
    /// Dota's `item_silver_edge`: Silver Edge.
    pub const SILVER_EDGE: ItemId = ItemId(307);
    /// Dota's `item_dust`: Dust of Appearance.
    pub const DUST_OF_APPEARANCE: ItemId = ItemId(308);
    /// Dota's `item_gem`: Gem of True Sight.
    pub const GEM_OF_TRUE_SIGHT: ItemId = ItemId(309);
    /// Dota's `item_smoke_of_deceit`: Smoke of Deceit.
    pub const SMOKE_OF_DECEIT: ItemId = ItemId(310);
    /// Dota's `item_phylactery`: Phylactery.
    pub const PHYLACTERY: ItemId = ItemId(322);
    /// Dota's `item_urn_of_shadows`: death-charged ally heal or enemy DoT.
    pub const URN_OF_SHADOWS: ItemId = ItemId(325);
    /// Dota's `item_spirit_vessel`: upgraded Urn with % HP drain and heal reduction.
    pub const SPIRIT_VESSEL: ItemId = ItemId(327);
    /// Dota's `item_holy_locket`: upgraded Magic Wand with periodic charges and ally cast.
    pub const HOLY_LOCKET: ItemId = ItemId(329);
    /// Dota's `item_bloodslinger`: reusable Blood Grenade upgrade with decaying slow.
    pub const BLOODSLINGER: ItemId = ItemId(331);
    /// Dota's `item_essence_distiller`: upgraded Urn that can drop a latching ground soul bottle.
    pub const ESSENCE_DISTILLER: ItemId = ItemId(333);
    /// Dota's `item_consecrated_wraps`: recharging 3-charge all-damage barrier and speed burst.
    pub const CONSECRATED_WRAPS: ItemId = ItemId(335);
    /// Dota's `item_manta`: Manta Style.
    pub const MANTA: ItemId = ItemId(337);
    /// Dota's `item_armlet`: Armlet of Mordiggian.
    pub const ARMLET: ItemId = ItemId(338);
    /// Dota's `item_berserkers_sabatons`: Berserker's Sabatons.
    pub const BERSERKERS_SABATONS: ItemId = ItemId(339);
    /// Dota's `item_aeon_disk`: Aeon Disk.
    pub const AEON_DISK: ItemId = ItemId(340);
    /// Dota's `item_hand_of_midas`: Hand of Midas.
    pub const HAND_OF_MIDAS: ItemId = ItemId(341);
    /// Dota's `item_helm_of_the_dominator`: Helm of the Dominator.
    pub const HELM_OF_THE_DOMINATOR: ItemId = ItemId(342);
    /// Dota's `item_helm_of_the_overlord`: Helm of the Overlord.
    pub const HELM_OF_THE_OVERLORD: ItemId = ItemId(343);
    /// Dota's `item_travel_boots`: Boots of Travel.
    pub const TRAVEL_BOOTS: ItemId = ItemId(344);
    /// Dota's `item_travel_boots_2`: Boots of Travel 2.
    pub const TRAVEL_BOOTS_2: ItemId = ItemId(345);
    /// Dota's `item_meteor_hammer`: Meteor Hammer.
    pub const METEOR_HAMMER: ItemId = ItemId(346);
    /// Dota's `item_starforge`: Starforge.
    pub const STARFORGE: ItemId = ItemId(347);
    /// Dota's `item_mjollnir`: Mjollnir.
    pub const MJOLLNIR: ItemId = ItemId(348);
    /// Dota's `item_rapier`: Divine Rapier.
    pub const RAPIER: ItemId = ItemId(349);
    /// Eldwurm's Edda, granted by Winter Wyvern's innate.
    pub const ELDWURMS_EDDA: ItemId = ItemId(361);
    /// Greater Horn of Battle (`item_horn_of_battle_greater`), dropped by Tormentors.
    pub const HORN_OF_BATTLE_GREATER: ItemId = ItemId(362);
    /// Madstone Bundle (`item_madstone_bundle`), dropped on clearing neutral camps.
    pub const MADSTONE_BUNDLE: ItemId = ItemId(363);
}

/// What did something: the ability or the item a unit used, as Dota's combat
/// log names the inflictor of a blow. A blow, an effect, a missile or a
/// landing names one; who used it travels beside it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Inflictor {
    /// An ability: a hero's, a courier's or a neutral's, an innate included.
    Ability(AbilityId),
    /// An item, used or carried.
    Item(ItemId),
}

/// How an attack's missile looks: Dota's `ProjectileModel` of the kind of
/// unit that let it go, as the missile itself shows it whoever sees it. A
/// side's lane creeps, towers and fountain each throw their side's (the
/// missile's [`team`](crate::ProjectileView::team) tells which); every
/// upgrade of a creep throws its base unit's.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProjectileModel {
    /// A ranged lane creep's, of any upgrade.
    RangedCreep,
    /// A siege creep's, of any upgrade.
    SiegeCreep,
    /// A tower's.
    Tower,
    /// A fountain's.
    Fountain,
    /// A hero's, an illusion's included.
    Hero(HeroId),
    /// A neutral creep's.
    Neutral(NeutralId),
}

/// How something in a slot is aimed when it is used.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Aim {
    /// At nothing: it works on whoever used it.
    Own,
    /// At a spot on the ground.
    Point,
    Unit,
    /// At the tree standing on the spot it is pointed at.
    Tree,
    /// At an allied building: a spot on the ground carries to the building
    /// nearest it, a building is aimed at itself, and nothing at all aims at
    /// the fountain (Dota's double tap).
    Building,
    /// A direction from a position or an entity to a position.
    Vector,
}

/// Names one kind of timed effect a unit can be under.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EffectId(pub u16);

impl EffectId {
    /// Health mended over time by a Healing Salve.
    pub const MENDING: EffectId = EffectId(1);
    /// Mana mended over time by a Clarity.
    pub const CLARITY: EffectId = EffectId(2);
    /// Standing in the fountain's light.
    pub const FOUNTAIN: EffectId = EffectId(3);
    /// Unable to act.
    pub const STUNNED: EffectId = EffectId(4);
    pub const SLOWED: EffectId = EffectId(5);
    /// Burning, losing health.
    pub const BURNING: EffectId = EffectId(6);
    pub const HASTENED: EffectId = EffectId(7);
    /// Nothing gets through.
    pub const SHIELDED: EffectId = EffectId(8);
    /// Phased: moves through units.
    pub const PHASED: EffectId = EffectId(9);
    /// Flesh Heap stacks.
    pub const FLESH_HEAP: EffectId = EffectId(10);
    /// Souls gathered.
    pub const SOULS: EffectId = EffectId(11);
    /// Armor torn.
    pub const ARMOR_BROKEN: EffectId = EffectId(12);
    pub const GUARDED: EffectId = EffectId(13);
    pub const INSPIRED: EffectId = EffectId(14);
    /// Shadowraze stacks.
    pub const SHADOWRAZE: EffectId = EffectId(15);
    /// Rot burning.
    pub const ROT: EffectId = EffectId(16);
    /// Afraid, running from its fear.
    pub const FEARED: EffectId = EffectId(17);
    /// Magic resistance torn by a Requiem of Souls line: `ticks_left` only.
    pub const MAGIC_BROKEN: EffectId = EffectId(18);
    /// Feast of Souls under way on its caster: `ticks_left` until it ends,
    /// `stacks` the souls it has collected so far.
    pub const FEASTING: EffectId = EffectId(19);
    /// What a Feast of Souls left behind once it ended: `ticks_left` until
    /// the souls held past the cap are lost, `stacks` the souls it took from
    /// enemies that have died since.
    pub const FEAST_LINGER: EffectId = EffectId(20);
    /// A Blood Grenade's debuff: `ticks_left` until it lifts. The unit is
    /// slowed and loses health on every whole second since the first one
    /// landed.
    pub const BLOOD_GRENADE: EffectId = EffectId(21);
    /// The existing registered generic silence effect.
    pub const SILENCED: EffectId = EffectId(92);
    /// Cannot walk.
    pub const ROOTED: EffectId = EffectId(22);
    /// Cannot attack.
    pub const DISARMED: EffectId = EffectId(23);
    /// Its passives do nothing.
    pub const BROKEN: EffectId = EffectId(24);
    /// Under its side's Glyph of Fortification (`modifier_fountain_glyph`):
    /// takes no damage for `ticks_left` ticks.
    pub const FORTIFIED: EffectId = EffectId(56);
    /// A meat shield's block: `ticks_left` until it lifts, `stacks` the damage
    /// it takes off every blow.
    pub const MEAT_SHIELD: EffectId = EffectId(57);
    /// Held by a dismember: `ticks_left` until it lets go.
    pub const DISMEMBERED: EffectId = EffectId(58);
    /// Allied hero swallowed inside Pudge via Aghanim's Shard Dismember
    /// (`modifier_pudge_swallow_hide`): hidden, invulnerable, and healed.
    pub const PUDGE_SWALLOW_HIDE: EffectId = EffectId(137);
    /// Backdoor protection holding on a building
    /// (`modifier_backdoor_protection_active`): it takes less damage and mends
    /// what enemy blows took, while no enemy lane creep comes near.
    pub const BACKDOOR_PROTECTION: EffectId = EffectId(59);
    /// An illusion of a hero (`modifier_illusion`). Told to the illusion's
    /// own side alone: the other side sees it as the hero (see the
    /// [`contract`](crate::contract)).
    pub const ILLUSION: EffectId = EffectId(60);
    /// A unit that stands for a while, a ward or what a spell called up
    /// (`modifier_kill`): `ticks_left` until it is gone.
    pub const TIMED_LIFE: EffectId = EffectId(61);
    /// Dota's hidden `neutral_upgrade` modifier, which raises a neutral with
    /// the clock. Never on the wire: its worth shows in the neutral's stats.
    pub const NEUTRAL_UPGRADE: EffectId = EffectId(62);
    /// A courier risen to flight (`modifier_courier_flying`): it flies over
    /// closed ground and trees and sees as a flyer sees.
    pub const FLYING: EffectId = EffectId(63);
    /// A hero just risen at its fountain (`modifier_fountain_invulnerability`):
    /// invulnerable and untargetable until its player gives it a command, or
    /// until the fountain's Rejuvenation no longer holds on it.
    pub const FOUNTAIN_INVULNERABLE: EffectId = EffectId(64);
    /// The fountain's Fountain Damage (`modifier_fountain_passive`): its
    /// shots stack, splash and see through some evasion. Hidden, as Dota
    /// hides it: it shows only in what the shots do.
    pub const FOUNTAIN_PASSIVE: EffectId = EffectId(65);
    /// What the fountain's shots have stacked on a unit
    /// (`modifier_fountain_fury_swipes_damage_increase`): each shot of it
    /// deals more by the stack.
    pub const FOUNTAIN_DAMAGE: EffectId = EffectId(66);
    /// Sight given to a side: a Watcher lit for it (`modifier_lamp_on`),
    /// seeing for the side that lit it while it lasts.
    pub const VISION_GRANT: EffectId = EffectId(67);
    /// A Watcher put out by the side that did not light it
    /// (`modifier_lamp_off`): nobody may light it until it runs out.
    pub const LAMP_OFF: EffectId = EffectId(68);
    /// An Outpost the other side may not capture yet
    /// (`modifier_watch_tower_invulnerable`): until a tier-two tower of its
    /// home side falls.
    pub const CAPTURE_GUARD: EffectId = EffectId(69);
    /// A Shrine of Wisdom holding its experience for whoever gathers it.
    pub const SHRINE_READY: EffectId = EffectId(70);
    /// A Haste Rune (`modifier_rune_haste`): the unit moves at the haste
    /// speed at least, and no slow takes it below.
    pub const RUNE_HASTE: EffectId = EffectId(71);
    /// An Amplify Damage Rune (`modifier_rune_doubledamage`): more base
    /// attack damage and spell amplification.
    pub const RUNE_AMPLIFY_DAMAGE: EffectId = EffectId(72);
    /// An Arcane Rune (`modifier_rune_arcane`): shorter cooldowns, cheaper
    /// spells.
    pub const RUNE_ARCANE: EffectId = EffectId(73);
    /// A Regeneration Rune (`modifier_rune_regen`): a share of the maximum
    /// health and mana every second, `stacks` the percent now.
    pub const RUNE_REGENERATION: EffectId = EffectId(74);
    /// An Invisibility Rune (`modifier_rune_invis`): faded out of the other
    /// side's sight, until the unit attacks, casts or uses an item.
    pub const RUNE_INVISIBILITY: EffectId = EffectId(75);
    /// A Shield Rune (`modifier_rune_shield`): a barrier that takes damage
    /// before health does, `stacks` what is left of it.
    pub const RUNE_SHIELD: EffectId = EffectId(76);
    /// A drink from a Bottle (`modifier_bottle_regeneration`): health and
    /// mana mended over time, put out by an enemy hero's blow.
    pub const BOTTLE_REGENERATION: EffectId = EffectId(77);
    /// An Orb of Blight's Lesser Corruption (`modifier_blight_stone_buff`):
    /// armor taken off by the attacks of whoever carries one.
    pub const CORRUPTION: EffectId = EffectId(78);
    /// An Orb of Venom's Poison Attack (`modifier_item_orb_of_venom_slow`):
    /// magical damage every second.
    pub const POISON_ATTACK: EffectId = EffectId(79);
    /// An Orb of Frost's Frost (`modifier_orb_of_frost_debuff`): a slow and
    /// less Health Restoration.
    pub const FROST: EffectId = EffectId(80);
    /// Recovery when an Aegis expires or is reclaimed.
    pub const AEGIS_REGENERATION: EffectId = EffectId(81);
    /// A bash's stun (`modifier_bashed`): Roshan's Bash and a Skull Basher's.
    pub const BASHED: EffectId = EffectId(87);
    /// A Ghost Scepter's Ghost Form (`modifier_ghost_state`): ethereal, no
    /// attack in or out and no physical damage, more magic taken.
    pub const GHOST_FORM: EffectId = EffectId(98);
    /// Dota's `modifier_twin_gate_fx`: a Twin Gate glows and hums while a
    /// unit channels a warp through it, at either end. Told to a side only
    /// while it sees where the gate stands.
    pub const TWIN_GATE_ACTIVE: EffectId = EffectId(99);
    /// A Meat Hook's followthrough on its thrower
    /// (`modifier_pudge_meat_hook_followthrough`), never shown: stunned and muted until the
    /// hook latches or it runs out.
    pub const HOOK_FOLLOWTHROUGH: EffectId = EffectId(100);
    /// Disguise granted by the Invisibility Rune when the fade completes.
    pub const RUNE_DISGUISE: EffectId = EffectId(133);
    /// Sven's Warcry armor and movement speed buff (`modifier_sven_warcry`).
    pub const WARCRY: EffectId = EffectId(138);
    /// Sven's Aghanim's Shard Warcry physical damage barrier
    /// (`modifier_sven_warcry_barrier`).
    pub const WARCRY_BARRIER: EffectId = EffectId(139);
    /// Sven's God's Strength base damage and slow resistance buff
    /// (`modifier_sven_gods_strength`).
    pub const GODS_STRENGTH: EffectId = EffectId(140);
    /// Sven's Wrath of God innate passive (`modifier_sven_wrath_of_god`).
    pub const WRATH_OF_GOD: EffectId = EffectId(141);
    /// Sven travelling with Aghanim's Scepter alt-cast Storm Hammer
    /// (`modifier_sven_stormbolt_hide`): hidden and invulnerable in flight.
    pub const STORMBOLT_HIDE: EffectId = EffectId(142);
    /// Lion's Earth Spike stun (`modifier_lion_impale`).
    pub const LION_IMPALE: EffectId = EffectId(143);
    /// Lion's Hex (`modifier_lion_voodoo`).
    pub const LION_VOODOO: EffectId = EffectId(144);
    /// Lion's Mana Drain tether slow or ally speed buff (`modifier_lion_mana_drain`).
    pub const LION_MANA_DRAIN: EffectId = EffectId(145);
    /// Lion's Aghanim's Shard Mana Drain debuff immunity and magic resistance
    /// (`modifier_lion_mana_drain_immunity`).
    pub const LION_MANA_DRAIN_IMMUNITY: EffectId = EffectId(146);
    /// Lion's Finger of Death 0.25s delay marker (`modifier_lion_finger_of_death`).
    pub const LION_FINGER_OF_DEATH: EffectId = EffectId(147);
    /// Lion's Finger of Death 3s kill-stack grace period
    /// (`modifier_lion_finger_of_death_delay`).
    pub const LION_FINGER_OF_DEATH_DELAY: EffectId = EffectId(148);
    /// Lion's permanent Finger of Death kill stack counter
    /// (`modifier_lion_finger_of_death_kill_counter`).
    pub const LION_FINGER_OF_DEATH_KILL_COUNTER: EffectId = EffectId(149);
    /// Lion's empowered melee cleaving fist (`modifier_lion_finger_punch`).
    pub const LION_FINGER_PUNCH: EffectId = EffectId(150);
    /// Lion's To Hell debuff duration amp (`modifier_lion_to_hell_and_back_buff`).
    pub const LION_TO_HELL_AND_BACK_BUFF: EffectId = EffectId(151);
    /// Lion's Back From Hell respawn spell amp
    /// (`modifier_lion_to_hell_and_back_respawn_buff`).
    pub const LION_TO_HELL_AND_BACK_RESPAWN_BUFF: EffectId = EffectId(152);
    /// Queen of Pain's Shadow Strike debuff (`modifier_queenofpain_shadow_strike`).
    pub const QOP_SHADOW_STRIKE: EffectId = EffectId(153);
    /// Queen of Pain's Sonic Wave Pure damage over time
    /// (`modifier_queenofpain_sonic_wave_damage`).
    pub const QOP_SONIC_WAVE_DAMAGE: EffectId = EffectId(154);
    /// Queen of Pain's Sonic Wave knockback
    /// (`modifier_queenofpain_sonic_wave_knockback`).
    pub const QOP_SONIC_WAVE_KNOCKBACK: EffectId = EffectId(155);
    /// Queen of Pain's Succubus innate (`modifier_queenofpain_succubus`).
    pub const QOP_SUCCUBUS: EffectId = EffectId(156);
    /// Axe's Berserker's Call taunt (`modifier_axe_berserkers_call`).
    pub const BERSERKERS_CALL: EffectId = EffectId(157);
    /// Axe's Berserker's Call bonus armor (`modifier_axe_berserkers_call_armor`).
    pub const BERSERKERS_CALL_ARMOR: EffectId = EffectId(158);
    /// Axe's Battle Hunger debuff (`modifier_axe_battle_hunger`).
    pub const BATTLE_HUNGER: EffectId = EffectId(159);
    /// Axe's Battle Hunger L10 self movement speed (`modifier_axe_battle_hunger_self_movespeed`).
    pub const BATTLE_HUNGER_SELF_MOVESPEED: EffectId = EffectId(160);
    /// Axe's Counter Helix passive attack counter (`modifier_axe_counter_helix`).
    pub const COUNTER_HELIX: EffectId = EffectId(161);
    /// Axe's Counter Helix Scepter outgoing attack damage reduction
    /// (`modifier_axe_counter_helix_damage_reduction`).
    pub const COUNTER_HELIX_DAMAGE_REDUCTION: EffectId = EffectId(162);
    /// Axe's Culling Blade allied movement speed and armor boost
    /// (`modifier_axe_culling_blade_boost`).
    pub const CULLING_BLADE_BOOST: EffectId = EffectId(163);
    /// Axe's Culling Blade permanent armor kill stacks
    /// (`modifier_axe_culling_blade_permanent`).
    pub const CULLING_BLADE_PERMANENT: EffectId = EffectId(164);
    /// Axe's One Man Army innate solo Strength buff (`modifier_axe_one_man_army`).
    pub const ONE_MAN_ARMY: EffectId = EffectId(165);
    /// Witch Doctor's Voodoo Restoration active toggle aura (`modifier_voodoo_restoration_aura`).
    pub const VOODOO_RESTORATION_AURA: EffectId = EffectId(166);
    /// Witch Doctor's Voodoo Restoration allied heal effect (`modifier_voodoo_restoration_heal`).
    pub const VOODOO_RESTORATION_HEAL: EffectId = EffectId(167);
    /// Witch Doctor's Maledict curse (`modifier_maledict`).
    pub const MALEDICT: EffectId = EffectId(168);
    /// Witch Doctor's Voodoo Switcheroo hidden invulnerability (`modifier_witchdoctor_voodoo_switcheroo`).
    pub const VOODOO_SWITCHEROO: EffectId = EffectId(169);
    /// Witch Doctor's Gris-Gris gold accumulator (`modifier_item_grisgris_counter`).
    pub const GRISGRIS_COUNTER: EffectId = EffectId(170);
    pub const SKADI_SLOW: EffectId = EffectId(193);
    pub const DESOLATOR_CORRUPTION: EffectId = EffectId(194);
    pub const DESOLATOR_SOUL_STEALER: EffectId = EffectId(195);
    pub const MAGE_SLAYER_DEBUFF: EffectId = EffectId(196);
    pub const WITCH_BLADE_SLOW: EffectId = EffectId(197);
    pub const DEVASTATOR_SLOW: EffectId = EffectId(198);
    pub const DEVASTATOR_MAGIC_RESIST: EffectId = EffectId(199);
    pub const HYDRAS_BREATH_POISON: EffectId = EffectId(200);
    pub const DIFFUSAL_BLADE_SLOW: EffectId = EffectId(201);
    pub const DISPERSER_MOVESPEED_BUFF: EffectId = EffectId(202);
    pub const ECHO_SABRE_SLOW: EffectId = EffectId(203);
    /// Swift Blink phased movement speed and agility buff (`modifier_item_swift_blink_buff`).
    pub const SWIFT_BLINK: EffectId = EffectId(204);
    /// Overwhelming Blink slow and strength-scaled DoT (`modifier_item_overwhelming_blink_debuff`).
    pub const OVERWHELMING_BLINK: EffectId = EffectId(205);
    /// Hurricane Pike unlimited attack range and attack speed buff (`modifier_item_hurricane_pike_range`).
    pub const HURRICANE_PIKE_RANGE: EffectId = EffectId(206);
    /// Eul's Scepter cyclone invulnerability (`modifier_eul_cyclone`).
    pub const CYCLONE: EffectId = EffectId(207);
    /// Wind Waker cyclone invulnerability (`modifier_wind_waker`).
    pub const WIND_WAKER: EffectId = EffectId(208);
    /// Transferred Linken's Sphere spell block (`modifier_item_sphere_target`).
    pub const SPHERE_TARGET: EffectId = EffectId(209);
    /// Lotus Orb Echo Shell spell reflection (`modifier_item_lotus_orb_active`).
    pub const LOTUS_ORB_ACTIVE: EffectId = EffectId(210);
    /// Shadow Amulet fade invisibility (`modifier_item_shadow_amulet_fade`).
    pub const SHADOW_AMULET_FADE: EffectId = EffectId(211);
    /// Glimmer Cape fade invisibility and magic barrier (`modifier_item_glimmer_cape_fade`).
    pub const GLIMMER_CAPE_FADE: EffectId = EffectId(212);
    /// Shadow Blade windwalk invisibility (`modifier_item_invisibility_edge_windwalk`).
    pub const SHADOW_BLADE_INVIS: EffectId = EffectId(213);
    /// Silver Edge windwalk invisibility (`modifier_item_silver_edge_windwalk`).
    pub const SILVER_EDGE_INVIS: EffectId = EffectId(214);
    /// Dust of Appearance reveal and slow (`modifier_item_dustofappearance`).
    pub const DUST_OF_APPEARANCE: EffectId = EffectId(215);
    /// Caduceus / Phylactery enemy spell-proc slow (`modifier_item_caduceus_slow`).
    pub const CADUCEUS_SLOW: EffectId = EffectId(216);
    /// Caduceus allied spell-proc haste (`modifier_item_caduceus_haste`).
    pub const CADUCEUS_HASTE: EffectId = EffectId(217);
    /// Urn of Shadows ally heal (`modifier_item_urn_heal`).
    pub const URN_HEAL: EffectId = EffectId(218);
    /// Urn of Shadows enemy damage over time (`modifier_item_urn_damage`).
    pub const URN_DAMAGE: EffectId = EffectId(219);
    /// Spirit Vessel ally heal (`modifier_item_spirit_vessel_heal`).
    pub const SPIRIT_VESSEL_HEAL: EffectId = EffectId(220);
    /// Spirit Vessel enemy damage and heal reduction (`modifier_item_spirit_vessel_damage`).
    pub const SPIRIT_VESSEL_DAMAGE: EffectId = EffectId(221);
    /// Holy Locket active incoming heal amplification (`modifier_item_holy_locket_buff`).
    pub const HOLY_LOCKET_BUFF: EffectId = EffectId(222);
    /// Phylactery spell proc movement slow (`modifier_item_phylactery_slow`).
    pub const PHYLACTERY_SLOW: EffectId = EffectId(223);
    /// Bloodslinger impact debuff (`modifier_item_bloodslinger_debuff`).
    pub const BLOODSLINGER_DEBUFF: EffectId = EffectId(224);
    /// Essence Distiller ally heal (`modifier_item_essence_distiller_heal`).
    pub const ESSENCE_DISTILLER_HEAL: EffectId = EffectId(225);
    /// Essence Distiller enemy damage and vision reveal (`modifier_item_essence_distiller_damage`).
    pub const ESSENCE_DISTILLER_DAMAGE: EffectId = EffectId(226);
    /// Consecrated Wraps barrier and speed burst (`modifier_item_consecrated_wraps_barrier`).
    pub const CONSECRATED_WRAPS_BARRIER: EffectId = EffectId(227);
    /// Manta Style split invulnerability (`modifier_manta_phase`).
    pub const MANTA_PHASE: EffectId = EffectId(228);
    /// Armlet / Berserker's Sabatons active Unholy Strength (`modifier_item_armlet_unholy_strength`).
    pub const UNHOLY_STRENGTH: EffectId = EffectId(229);
    /// Aeon Disk Combo Breaker buff (`modifier_item_aeon_disk_buff`).
    pub const AEON_DISK_BUFF: EffectId = EffectId(230);
    /// Helm of the Dominator / Overlord dominated creep (`modifier_dominated`).
    pub const DOMINATED: EffectId = EffectId(231);
    /// Meteor Hammer / Starforge burn and slow debuff (`modifier_meteor_hammer_burn`).
    pub const METEOR_HAMMER_BURN: EffectId = EffectId(232);
    /// Mjollnir Static Charge ally buff (`modifier_item_mjollnir_static`).
    pub const MJOLLNIR_STATIC: EffectId = EffectId(233);
    /// Consecrated Wraps charge-gain movement speed burst (`modifier_item_consecrated_wraps_speed_buff`).
    pub const CONSECRATED_WRAPS_SPEED_BUFF: EffectId = EffectId(234);
    /// Starforge passive Frostfire Burn on stun expiry (`modifier_item_starforge_frostfire_burn`).
    pub const STARFORGE_FROSTFIRE_BURN: EffectId = EffectId(235);
    /// Earthshaker's Fissure stun (`modifier_earthshaker_fissure_stun`).
    pub const FISSURE_STUN: EffectId = EffectId(236);
    /// Earthshaker's Shard free pathing over his own Fissure (`modifier_earthshaker_fissure_shard_pathing`).
    pub const FISSURE_SHARD_PATHING: EffectId = EffectId(237);
    /// Earthshaker's Enchant Totem attack empowerment (`modifier_earthshaker_enchant_totem`).
    pub const ENCHANT_TOTEM: EffectId = EffectId(238);
    /// Earthshaker's Scepter Enchant Totem leap (`modifier_earthshaker_enchant_totem_leap`).
    pub const ENCHANT_TOTEM_LEAP: EffectId = EffectId(239);
    /// Earthshaker's Aftershock stun (`modifier_earthshaker_aftershock`).
    pub const AFTERSHOCK_STUN: EffectId = EffectId(240);
    /// Earthshaker's Slugger innate passive (`modifier_earthshaker_slugger`).
    pub const SLUGGER: EffectId = EffectId(241);
    /// Necrophos's Ghost Shroud active ethereal form (`modifier_necrolyte_ghost_shroud_active`).
    pub const NECROPHOS_GHOST_SHROUD: EffectId = EffectId(242);
    /// Necrophos's Ghost Shroud enemy slow aura (`modifier_necrolyte_ghost_shroud_aura_effect`).
    pub const NECROPHOS_GHOST_SHROUD_AURA: EffectId = EffectId(243);
    /// Necrophos's Heartstopper Aura enemy decay (`modifier_necrolyte_heartstopper_aura_effect`).
    pub const NECROPHOS_HEARTSTOPPER_AURA: EffectId = EffectId(244);
    /// Necrophos's Reaper's Scythe stun and delayed execute (`modifier_necrolyte_reapers_scythe`).
    pub const NECROPHOS_REAPERS_SCYTHE: EffectId = EffectId(245);
    /// Necrophos's Reaper's Scythe permanent kill regen counter (`modifier_necrolyte_reapers_scythe_kill_counter`).
    pub const NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER: EffectId = EffectId(246);
    /// Necrophos's Sadist innate stacking regen (`modifier_necrolyte_sadist_counter`).
    pub const NECROPHOS_SADIST_COUNTER: EffectId = EffectId(247);
    /// Necrophos's Death Seeker in-flight hide (`modifier_necrolyte_death_seeker`).
    pub const NECROPHOS_DEATH_SEEKER_HIDE: EffectId = EffectId(248);
    /// Sniper's Shrapnel area slow (`modifier_sniper_shrapnel_slow`).
    pub const SHRAPNEL_SLOW: EffectId = EffectId(249);
    /// Sniper's Headshot brief slow (`modifier_sniper_headshot_slow`).
    pub const HEADSHOT_SLOW: EffectId = EffectId(250);
    /// Sniper's Take Aim active buff (`modifier_sniper_take_aim_bonus`).
    pub const TAKE_AIM_BONUS: EffectId = EffectId(251);
    /// Sniper's Assassinate crosshair target mark (`modifier_sniper_assassinate`).
    pub const ASSASSINATE_TARGET: EffectId = EffectId(252);
    /// Sniper's Concussive Grenade slow (`modifier_sniper_concussive_grenade_slow`).
    pub const CONCUSSIVE_GRENADE_SLOW: EffectId = EffectId(253);
    /// Tidehunter's Gush movement slow and armor reduction (`modifier_tidehunter_gush`).
    pub const TIDEHUNTER_GUSH: EffectId = EffectId(254);
    /// Tidehunter's Kraken Shell damage tracker (`modifier_tidehunter_kraken_shell`).
    pub const TIDEHUNTER_KRAKEN_SHELL: EffectId = EffectId(255);
    /// Tidehunter's Kraken Shell active double-block and self slow (`modifier_tidehunter_kraken_shell_boost`).
    pub const TIDEHUNTER_KRAKEN_SHELL_BOOST: EffectId = EffectId(256);
    /// Tidehunter's Anchor Smash base attack damage reduction (`modifier_tidehunter_anchor_smash`).
    pub const TIDEHUNTER_ANCHOR_SMASH: EffectId = EffectId(257);
    /// Tidehunter's Ravage stun and tentacle air-time (`modifier_tidehunter_ravage`).
    pub const TIDEHUNTER_RAVAGE: EffectId = EffectId(258);
    /// Tidehunter's Dead in the Water anchor leash (`modifier_tidehunter_dead_in_the_water`).
    pub const TIDEHUNTER_DEAD_IN_THE_WATER: EffectId = EffectId(259);
    /// Tidehunter's Leviathan's Catch permanent growth stacks (`modifier_tidehunter_leviathans_catch`).
    pub const TIDEHUNTER_LEVIATHANS_CATCH: EffectId = EffectId(260);
    /// Viper's Poison Attack stacking debuff (`modifier_viper_poison_attack_slow`).
    pub const VIPER_POISON_ATTACK_SLOW: EffectId = EffectId(261);
    /// Viper's Nethertoxin pool debuff (`modifier_viper_nethertoxin`).
    pub const VIPER_NETHERTOXIN: EffectId = EffectId(262);
    /// Viper's Corrosive Skin retaliation debuff (`modifier_viper_corrosive_skin_slow`).
    pub const VIPER_CORROSIVE_SKIN_SLOW: EffectId = EffectId(263);
    /// Viper's Viper Strike debuff (`modifier_viper_viper_strike_slow`).
    pub const VIPER_STRIKE_SLOW: EffectId = EffectId(264);
    /// Viper's Nose Dive flight state (`modifier_viper_nose_dive`).
    pub const VIPER_NOSE_DIVE: EffectId = EffectId(265);
    /// Death Prophet's Crypt Swarm Shard 100% slow (`modifier_death_prophet_crypt_swarm_slow`).
    pub const CRYPT_SWARM_SLOW: EffectId = EffectId(266);
    /// Death Prophet's Silence (`modifier_death_prophet_silence`).
    pub const DEATH_PROPHET_SILENCE: EffectId = EffectId(267);
    /// Death Prophet's Spirit Siphon Scepter attack speed steal buff (`modifier_death_prophet_spirit_siphon`).
    pub const SPIRIT_SIPHON: EffectId = EffectId(268);
    /// Death Prophet's Spirit Siphon drain link debuff (`modifier_death_prophet_spirit_siphon_slow`).
    pub const SPIRIT_SIPHON_SLOW: EffectId = EffectId(269);
    /// Death Prophet's Exorcism active spirit swarm (`modifier_death_prophet_exorcism`).
    pub const EXORCISM: EffectId = EffectId(270);
    /// Death Prophet's Witchcraft innate (`modifier_death_prophet_witchcraft`).
    pub const WITCHCRAFT: EffectId = EffectId(271);
    /// Riki's Smoke Screen debuff (`modifier_riki_smoke_screen`).
    pub const RIKI_SMOKE_SCREEN: EffectId = EffectId(272);
    /// Riki's Blink Strike slow (`modifier_riki_blinkstrike_slow`).
    pub const RIKI_BLINKSTRIKE_SLOW: EffectId = EffectId(273);
    /// Riki's Tricks of the Trade phased invulnerability (`modifier_riki_tricks_of_the_trade_phase`).
    pub const RIKI_TRICKS_OF_THE_TRADE_PHASE: EffectId = EffectId(274);
    /// Riki's Scepter Tricks of the Trade allied speed boost (`modifier_riki_tricks_of_the_trade_ally`).
    pub const RIKI_TRICKS_OF_THE_TRADE_ALLY: EffectId = EffectId(275);
    /// Riki's Cloak and Dagger passive invisibility (`modifier_riki_backstab`).
    pub const RIKI_BACKSTAB: EffectId = EffectId(276);
    /// Riki's Backstab innate (`modifier_riki_innate_backstab`).
    pub const RIKI_INNATE_BACKSTAB: EffectId = EffectId(277);
    /// Slark's Dark Pact delay and pulsing (`modifier_slark_dark_pact`).
    pub const DARK_PACT: EffectId = EffectId(278);
    /// Slark's Pounce leap (`modifier_slark_pounce`).
    pub const POUNCE: EffectId = EffectId(279);
    /// Slark's Pounce leash tether (`modifier_slark_pounce_leash`).
    pub const POUNCE_LEASH: EffectId = EffectId(280);
    /// Slark's Saltwater Shiv enemy stat-steal debuff (`modifier_slark_saltwater_shiv_effect`).
    pub const SALTWATER_SHIV_DEBUFF: EffectId = EffectId(281);
    /// Slark's Saltwater Shiv self stat-steal buff (`modifier_slark_saltwater_shiv_buff`).
    pub const SALTWATER_SHIV_BUFF: EffectId = EffectId(282);
    /// Slark's temporary Essence Shift Agility buff (`modifier_slark_essence_shift_buff`).
    pub const ESSENCE_SHIFT_BUFF: EffectId = EffectId(283);
    /// Slark's temporary Essence Shift attribute-drain debuff (`modifier_slark_essence_shift_debuff_counter`).
    pub const ESSENCE_SHIFT_DEBUFF: EffectId = EffectId(284);
    /// Slark's permanent Essence Shift Agility stacks (`modifier_slark_essence_shift_permanent_buff`).
    pub const ESSENCE_SHIFT_PERMANENT: EffectId = EffectId(285);
    /// Slark's active Shadow Dance / Depth Shroud undetectable cloud (`modifier_slark_shadow_dance`).
    pub const SHADOW_DANCE: EffectId = EffectId(286);
    /// Slark's Barracuda passive MS and HP regen when unseen (`modifier_slark_shadow_dance_passive_regen`).
    pub const SHADOW_DANCE_PASSIVE_REGEN: EffectId = EffectId(287);
    /// Gyrocopter's Rocket Barrage active salvo buff (`modifier_gyrocopter_rocket_barrage`).
    pub const ROCKET_BARRAGE: EffectId = EffectId(288);
    /// Gyrocopter's Homing Missile target marker (`modifier_gyrocopter_homing_missile`).
    pub const HOMING_MISSILE: EffectId = EffectId(289);
    /// Gyrocopter's Flak Cannon split-attack buff (`modifier_gyrocopter_flak_cannon`).
    pub const FLAK_CANNON: EffectId = EffectId(290);
    /// Gyrocopter's Call Down movement slow (`modifier_gyrocopter_call_down_slow`).
    pub const CALL_DOWN_SLOW: EffectId = EffectId(291);
    /// Gyrocopter's Afterburner stacking movement speed buff (`modifier_gyrocopter_afterburner`).
    pub const AFTERBURNER: EffectId = EffectId(292);
    /// Razor's Plasma Field movement slow (`modifier_razor_plasma_field_slow`).
    pub const PLASMA_FIELD_SLOW: EffectId = EffectId(293);
    /// Razor's Static Link stolen damage buff (`modifier_razor_static_link_buff`).
    pub const STATIC_LINK_BUFF: EffectId = EffectId(294);
    /// Razor's Static Link drained damage debuff (`modifier_razor_static_link_debuff`).
    pub const STATIC_LINK_DEBUFF: EffectId = EffectId(295);
    /// Razor's Storm Surge movement slow (`modifier_razor_storm_surge_slow`).
    pub const STORM_SURGE_SLOW: EffectId = EffectId(296);
    /// Razor's Eye of the Storm active storm cloud (`modifier_razor_eye_of_the_storm`).
    pub const EYE_OF_THE_STORM: EffectId = EffectId(297);
    /// Razor's Eye of the Storm stacking armor reduction (`modifier_razor_eye_of_the_storm_armor`).
    pub const EYE_OF_THE_STORM_ARMOR: EffectId = EffectId(298);
    /// Razor's Unstable Current innate movement speed (`modifier_razor_unstable_current`).
    pub const UNSTABLE_CURRENT: EffectId = EffectId(299);
    /// Crystal Maiden's Crystal Nova slow (`modifier_crystal_maiden_crystal_nova`).
    pub const CRYSTAL_NOVA: EffectId = EffectId(300);
    /// Crystal Maiden's Glacial Guard physical barrier (`modifier_crystal_maiden_crystal_nova_barrier`).
    pub const CRYSTAL_NOVA_BARRIER: EffectId = EffectId(301);
    /// Crystal Maiden's Frostbite root, disarm, and DoT (`modifier_crystal_maiden_frostbite`).
    pub const FROSTBITE: EffectId = EffectId(302);
    /// Crystal Maiden's Arcane Aura mana regeneration (`modifier_crystal_maiden_brilliance_aura_effect`).
    pub const BRILLIANCE_AURA_EFFECT: EffectId = EffectId(303);
    /// Crystal Maiden's active Freezing Field (`modifier_crystal_maiden_freezing_field`).
    pub const FREEZING_FIELD: EffectId = EffectId(304);
    /// Crystal Maiden's Freezing Field enemy slow (`modifier_crystal_maiden_freezing_field_slow`).
    pub const FREEZING_FIELD_SLOW: EffectId = EffectId(305);
    /// Crystal Maiden's Crystal Clone statue marker (`modifier_crystal_maiden_crystal_clone_statue`).
    pub const CRYSTAL_CLONE_STATUE: EffectId = EffectId(306);
    /// Skywrath Mage's Concussive Shot movement slow (`modifier_skywrath_mage_concussive_shot_slow`).
    pub const CONCUSSIVE_SHOT_SLOW: EffectId = EffectId(307);
    /// Skywrath Mage's Ancient Seal silence and magic resistance reduction (`modifier_skywrath_mage_ancient_seal`).
    pub const ANCIENT_SEAL: EffectId = EffectId(308);
    /// Skywrath Mage's Shield of the Scion magical damage barrier (`modifier_skywrath_mage_shield_barrier`).
    pub const SHIELD_OF_THE_SCION_BARRIER: EffectId = EffectId(309);
    /// Skywrath Mage's Shield of the Scion stacking INT buff (`modifier_skywrath_mage_shard_bonus_counter`).
    pub const SHIELD_OF_THE_SCION_STACK: EffectId = EffectId(310);
    /// Luna's Lunar Orbit revolving glaives and damage reduction (`modifier_luna_moon_glaive_shield`).
    pub const LUNAR_ORBIT: EffectId = EffectId(311);
    /// Luna's Lunar Blessing attack damage and night vision aura (`modifier_luna_lunar_blessing_aura`).
    pub const LUNAR_BLESSING: EffectId = EffectId(312);
    /// Luna's active Eclipse (`modifier_luna_eclipse`).
    pub const ECLIPSE: EffectId = EffectId(313);
    /// Wraith King's Wraithfire Blast slow and Magical DoT (`modifier_skeleton_king_hellfire_blast`).
    pub const WRAITHFIRE_BLAST_DOT: EffectId = EffectId(314);
    /// Wraith King's Bone Guard charge counter (`modifier_skeleton_king_bone_guard`).
    pub const BONE_GUARD: EffectId = EffectId(315);
    /// Wraith King's Bone Guard skeleton summon marker (`modifier_skeleton_king_bone_guard_summon`).
    pub const BONE_GUARD_SUMMON: EffectId = EffectId(316);
    /// Wraith King's Wraithfire Blast skeleton focus buff (`modifier_skeleton_king_hellfire_blast_skeleton_buff`).
    pub const WRAITHFIRE_BLAST_SKELETON_BUFF: EffectId = EffectId(317);
    /// Wraith King's Mortal Strike Shard delayed Pure damage curse (`modifier_skeleton_king_curse`).
    pub const MORTAL_STRIKE_CURSE: EffectId = EffectId(318);
    /// Wraith King's Reincarnation AoE movement and attack slow (`modifier_skeleton_king_reincarnate_slow`).
    pub const REINCARNATE_SLOW: EffectId = EffectId(319);
    /// Wraith King's Vampiric Spirit Wraith death delay (`modifier_skeleton_king_reincarnation_scepter_active`).
    pub const WRAITH_DELAY: EffectId = EffectId(320);
    /// Juggernaut's active Blade Fury spin (`modifier_juggernaut_blade_fury`).
    pub const BLADE_FURY: EffectId = EffectId(321);
    /// Juggernaut's Healing Ward allied regeneration aura (`modifier_juggernaut_healing_ward_heal`).
    pub const HEALING_WARD_HEAL: EffectId = EffectId(322);
    /// Juggernaut's Bladeform innate Agility and MS stacks (`modifier_juggernaut_bladeform`).
    pub const BLADEFORM: EffectId = EffectId(323);
    /// Juggernaut's Bladeform damage linger timer (`modifier_juggernaut_bladeform_linger`).
    pub const BLADEFORM_LINGER: EffectId = EffectId(324);
    /// Juggernaut's active Omnislash invulnerability (`modifier_juggernaut_omnislash`).
    pub const OMNISLASH: EffectId = EffectId(325);
    /// Zeus's Heavenly Jump airborne leap (`modifier_zuus_heavenly_jump`).
    pub const ZEUS_HEAVENLY_JUMP: EffectId = EffectId(326);
    /// Zeus's Heavenly Jump movement/attack/cast slow (`modifier_zuus_static_field_slow`).
    pub const ZEUS_STATIC_FIELD_SLOW: EffectId = EffectId(327);
    /// Zeus's Shard Lightning Hands toggle buff (`modifier_zuus_lightning_hands`).
    pub const ZEUS_LIGHTNING_HANDS: EffectId = EffectId(328);
    /// Zeus's Scepter Nimbus cloud marker (`modifier_zuus_cloud`).
    pub const ZEUS_CLOUD: EffectId = EffectId(329);
    /// Lich's Frost Blast movement and attack slow (`modifier_lich_frostnova_slow`).
    pub const LICH_FROSTNOVA_SLOW: EffectId = EffectId(330);
    /// Lich's Frost Shield allied buff (`modifier_lich_frost_shield`).
    pub const LICH_FROST_SHIELD: EffectId = EffectId(331);
    /// Lich's Frost Shield pulse movement slow (`modifier_lich_frost_shield_slow`).
    pub const LICH_FROST_SHIELD_SLOW: EffectId = EffectId(332);
    /// Lich's Sinister Gaze hypnotic pull debuff (`modifier_lich_sinister_gaze`).
    pub const LICH_SINISTER_GAZE: EffectId = EffectId(333);
    /// Lich's Chain Frost movement and attack slow (`modifier_lich_chainfrost_slow`).
    pub const LICH_CHAINFROST_SLOW: EffectId = EffectId(334);
    /// Lich's Shard Ice Spire ward marker (`modifier_lich_ice_spire`).
    pub const LICH_ICE_SPIRE: EffectId = EffectId(335);
    /// Lich's Shard Ice Spire aura slow (`modifier_lich_ice_spire_debuff`).
    pub const LICH_ICE_SPIRE_DEBUFF: EffectId = EffectId(336);
    /// Anti-Mage's active Counterspell shield (`modifier_antimage_counterspell`).
    pub const COUNTERSPELL: EffectId = EffectId(337);
    /// Anti-Mage's Scepter post-Blink Empowered Mana Break buff (`modifier_antimage_empowered_mana_break`).
    pub const EMPOWERED_MANA_BREAK: EffectId = EffectId(338);
    /// Anti-Mage's Scepter Empowered Mana Break mana-lock debuff (`modifier_antimage_empowered_mana_break_debuff`).
    pub const EMPOWERED_MANA_BREAK_DEBUFF: EffectId = EffectId(339);
    /// Anti-Mage's Persecutor movement slow (`modifier_antimage_persectur_slow`).
    pub const PERSECUTOR_SLOW: EffectId = EffectId(340);
    /// Phantom Assassin's Stifling Dagger movement slow (`modifier_phantom_assassin_stiflingdagger`).
    pub const STIFLING_DAGGER_SLOW: EffectId = EffectId(341);
    /// Phantom Assassin's Phantom Strike attack speed and lifesteal buff (`modifier_phantom_assassin_phantom_strike`).
    pub const PHANTOM_STRIKE: EffectId = EffectId(342);
    /// Phantom Assassin's active Blur movement speed and vanish buff (`modifier_phantom_assassin_blur_active`).
    pub const BLUR_ACTIVE: EffectId = EffectId(343);
    /// Phantom Assassin's active Blur fade-out proximity state (`modifier_phantom_assassin_blurred`).
    pub const BLURRED: EffectId = EffectId(344);
    /// Phantom Assassin's Fan of Knives Break debuff (`modifier_phantom_assassin_fan_of_knives`).
    pub const FAN_OF_KNIVES: EffectId = EffectId(345);
    /// Phantom Assassin's Coup de Grace Deadly Focus buff (`modifier_phantom_assassin_mark_of_death`).
    pub const MARK_OF_DEATH: EffectId = EffectId(346);
    pub const SHADOW_SHAMAN_VOODOO: EffectId = EffectId(347);
    pub const SHADOW_SHAMAN_SHACKLES: EffectId = EffectId(348);
    pub const FOWL_PLAY_CHICKEN: EffectId = EffectId(349);
    pub const FOWL_PLAY_DAMAGE_REDUCTION: EffectId = EffectId(350);
    pub const FOWL_PLAY_INVULN: EffectId = EffectId(351);
    pub const SERPENT_WARD: EffectId = EffectId(352);
    pub const MARS_SPEAR_IMPALE: EffectId = EffectId(353);
    pub const MARS_SPEAR_STUN: EffectId = EffectId(354);
    pub const MARS_SPEAR_BURN: EffectId = EffectId(355);
    pub const MARS_GODS_REBUKE_SLOW: EffectId = EffectId(356);
    pub const MARS_BULWARK_ACTIVE: EffectId = EffectId(357);
    pub const MARS_DAUNTLESS: EffectId = EffectId(358);
    pub const MARS_ARENA_REGEN: EffectId = EffectId(359);
    pub const MARS_ARENA_KILL_BUFF: EffectId = EffectId(360);
    /// Legion Commander's Overwhelming Odds attack speed buff (`modifier_legion_commander_overwhelming_odds`).
    pub const OVERWHELMING_ODDS: EffectId = EffectId(361);
    /// Legion Commander's Overwhelming Odds Shard all-damage barrier (`modifier_legion_commander_overwhelming_odds_shield`).
    pub const OVERWHELMING_ODDS_SHIELD: EffectId = EffectId(362);
    /// Legion Commander's Overwhelming Odds brief movement slow (`modifier_legion_commander_intimidate_slow`).
    pub const OVERWHELMING_ODDS_SLOW: EffectId = EffectId(363);
    /// Legion Commander's Press the Attack HP regen and movement speed buff (`modifier_legion_commander_press_the_attack`).
    pub const PRESS_THE_ATTACK: EffectId = EffectId(364);
    /// Legion Commander's Press the Attack Debuff Immunity buff (`modifier_legion_commander_press_the_attack_immunity`).
    pub const PRESS_THE_ATTACK_IMMUNITY: EffectId = EffectId(365);
    /// Legion Commander's Moment of Courage attack counter (`modifier_legion_commander_moment_of_courage`).
    pub const MOMENT_OF_COURAGE: EffectId = EffectId(366);
    /// Legion Commander's Moment of Courage lifesteal counterattack buff (`modifier_legion_commander_moment_of_courage_lifesteal`).
    pub const MOMENT_OF_COURAGE_LIFESTEAL: EffectId = EffectId(367);
    /// Legion Commander's Outfight Them! armor buff (`modifier_legion_commander_outfight_them_buff`).
    pub const OUTFIGHT_THEM_BUFF: EffectId = EffectId(368);
    /// Legion Commander's Duel forced-attack taunt, silence, and mute (`modifier_legion_commander_duel`).
    pub const DUEL: EffectId = EffectId(369);
    /// Legion Commander's permanent Duel victory bonus attack damage (`modifier_legion_commander_duel_damage_boost`).
    pub const DUEL_DAMAGE_BOOST: EffectId = EffectId(370);
    /// Ursa's Earthshock movement slow (`modifier_ursa_earthshock`).
    pub const EARTHSHOCK_SLOW: EffectId = EffectId(371);
    /// Ursa's Earthshock forward hop motion (`modifier_ursa_earthshock_move`).
    pub const EARTHSHOCK_MOVE: EffectId = EffectId(372);
    /// Ursa's Overpower attack speed and slow resistance buff (`modifier_ursa_overpower`).
    pub const OVERPOWER: EffectId = EffectId(373);
    /// Ursa's Fury Swipes stacking physical damage debuff (`modifier_ursa_fury_swipes_damage_increase`).
    pub const FURY_SWIPES: EffectId = EffectId(374);
    /// Ursa's Enrage damage reduction and status resistance buff (`modifier_ursa_enrage`).
    pub const URSA_ENRAGE: EffectId = EffectId(375);
    /// Spirit Breaker's Charge of Darkness self charge state (`modifier_spirit_breaker_charge_of_darkness`).
    pub const CHARGE_OF_DARKNESS: EffectId = EffectId(376);
    /// Spirit Breaker's Charge of Darkness target marker (`modifier_spirit_breaker_charge_of_darkness_target`).
    pub const CHARGE_OF_DARKNESS_TARGET: EffectId = EffectId(377);
    /// Spirit Breaker's Bulldoze MS and status resistance buff (`modifier_spirit_breaker_bulldoze`).
    pub const BULLDOZE: EffectId = EffectId(378);
    /// Spirit Breaker's Bulldoze L20 talent damage barrier (`modifier_spirit_breaker_bulldoze_barrier`).
    pub const BULLDOZE_BARRIER: EffectId = EffectId(379);
    /// Spirit Breaker's Greater Bash knockback and stun (`modifier_spiritbreaker_greater_bash_knockback`).
    pub const GREATER_BASH_KNOCKBACK: EffectId = EffectId(380);
    /// Spirit Breaker's Greater Bash bonus movement speed (`modifier_spirit_breaker_greater_bash_speed`).
    pub const GREATER_BASH_SPEED: EffectId = EffectId(381);
    /// Spirit Breaker's Planar Pocket magic resistance and spell redirect (`modifier_spirit_breaker_planar_pocket`).
    pub const PLANAR_POCKET: EffectId = EffectId(382);
    /// Spirit Breaker's Planar Pocket target marker (`modifier_spirit_breaker_planar_pocket_aura`).
    pub const PLANAR_POCKET_AURA: EffectId = EffectId(383);
    /// Spirit Breaker's Empowering Haste innate MS buff (`modifier_spirit_breaker_bull_rush`).
    pub const BULL_RUSH: EffectId = EffectId(384);
    /// Dazzle's Poison Touch DoT and slow (`modifier_dazzle_poison_touch`).
    pub const POISON_TOUCH: EffectId = EffectId(385);
    /// Dazzle's Poison Touch Nothl Projection hex (`modifier_hexxed`).
    pub const POISON_TOUCH_HEX: EffectId = EffectId(386);
    /// Dazzle's Shallow Grave death prevention and heal amp (`modifier_dazzle_shallow_grave`).
    pub const SHALLOW_GRAVE: EffectId = EffectId(387);
    /// Dazzle's Weave innate stacking armor change (`modifier_dazzle_innate_weave_armor_counter`).
    pub const INNATE_WEAVE_ARMOR: EffectId = EffectId(388);
    /// Dazzle's Nothl Projection soul state (`modifier_dazzle_nothl_projection_soul_debuff`).
    pub const NOTHL_PROJECTION_SOUL: EffectId = EffectId(389);
    /// Dazzle's Nothl Projection physical body anchor (`modifier_dazzle_nothl_projection_physical_body_debuff`).
    pub const NOTHL_PROJECTION_BODY: EffectId = EffectId(390);
    /// Dragon Knight's Breathe Fire attack damage reduction (`modifier_dragonknight_breathefire_reduction`).
    pub const BREATHE_FIRE_REDUCTION: EffectId = EffectId(391);
    /// Dragon Knight's Fireball lingering Magical DoT (`modifier_dragon_knight_fireball_burn`).
    pub const FIREBALL_BURN: EffectId = EffectId(392);
    /// Dragon Knight's Elder Dragon Form transformation (`modifier_dragon_knight_dragon_form`).
    pub const ELDER_DRAGON_FORM: EffectId = EffectId(393);
    /// Dragon Knight's Elder Dragon Form Corrosive Breath DoT (`modifier_dragon_knight_corrosive_breath_dot`).
    pub const CORROSIVE_BREATH_DOT: EffectId = EffectId(394);
    /// Dragon Knight's Elder Dragon Form Frost Breath movement and attack slow (`modifier_dragon_knight_frost_breath_slow`).
    pub const FROST_BREATH_SLOW: EffectId = EffectId(395);
    /// Undying's Decay stolen Strength debuff (`modifier_undying_decay_debuff_counter`).
    pub const DECAY_DEBUFF: EffectId = EffectId(396);
    /// Undying's Decay gained Strength buff (`modifier_undying_decay_buff_counter`).
    pub const DECAY_BUFF: EffectId = EffectId(397);
    /// Undying's Tombstone Zombie Deathlust slow and frenzy (`modifier_undying_tombstone_zombie_modifier`).
    pub const TOMBSTONE_ZOMBIE_DEATHLUST: EffectId = EffectId(398);
    /// Undying's Shard Tombstone friendly bunker hide (`modifier_undying_tombstone_bunker_friendly`).
    pub const TOMBSTONE_BUNKER: EffectId = EffectId(399);
    /// Undying's Shard Tombstone bunker re-entry cooldown (`modifier_undying_tombstone_bunker_cooldown`).
    pub const TOMBSTONE_BUNKER_CD: EffectId = EffectId(400);
    /// Undying's Flesh Golem transformation (`modifier_undying_flesh_golem`).
    pub const FLESH_GOLEM: EffectId = EffectId(401);
    /// Undying's Flesh Golem attack slow and damage amplification debuff (`modifier_undying_flesh_golem_slow`).
    pub const FLESH_GOLEM_PLAGUE: EffectId = EffectId(402);
    /// Undying's Ceaseless Dirge post-respawn marker (`modifier_undying_ceaseless_dirge_buff`).
    pub const CEASELESS_DIRGE_BUFF: EffectId = EffectId(403);
    /// Night Stalker's Void movement and attack speed slow (`modifier_night_stalker_void`).
    pub const NIGHT_STALKER_VOID: EffectId = EffectId(404);
    /// Night Stalker's active Crippling Fear aura buff (`modifier_night_stalker_crippling_fear_aura`).
    pub const CRIPPLING_FEAR_AURA: EffectId = EffectId(405);
    /// Night Stalker's Crippling Fear silence debuff (`modifier_night_stalker_crippling_fear`).
    pub const CRIPPLING_FEAR: EffectId = EffectId(406);
    /// Night Stalker's Dark Ascension flight and bonus damage buff (`modifier_night_stalker_darkness`).
    pub const DARK_ASCENSION: EffectId = EffectId(407);
    /// Warlock's Fatal Bonds damage-sharing link (`modifier_warlock_fatal_bonds`).
    pub const FATAL_BONDS: EffectId = EffectId(408);
    /// Warlock's Shadow Word heal or magical DoT (`modifier_warlock_shadow_word`).
    pub const SHADOW_WORD: EffectId = EffectId(409);
    /// Warlock's Upheaval enemy slow (`modifier_warlock_upheaval`).
    pub const UPHEAVAL: EffectId = EffectId(410);
    /// Warlock's Upheaval allied attack speed buff (`modifier_warlock_upheaval_ally`).
    pub const UPHEAVAL_ALLY: EffectId = EffectId(411);
    /// Warlock Golem's Permanent Immolation and resistance aura (`modifier_warlock_golem_permanent_immolation`).
    pub const WARLOCK_GOLEM_IMMOLATION: EffectId = EffectId(412);
    /// Warlock Minor Imp hero-level movement speed scaling (`modifier_warlock_imp_speed`).
    pub const WARLOCK_IMP_SPEED: EffectId = EffectId(413);
    /// Chaos Knight's Reality Rift armor reduction debuff (`modifier_chaos_knight_reality_rift_debuff`).
    pub const REALITY_RIFT_DEBUFF: EffectId = EffectId(414);
    /// Chaos Knight's Phantasm brief invulnerability (`modifier_chaos_knight_phantasm`).
    pub const PHANTASM_INVULN: EffectId = EffectId(415);
    /// Chaos Knight's Armageddon windup phase (`modifier_chaos_knight_armageddon_windup`).
    pub const ARMAGEDDON_WINDUP: EffectId = EffectId(416);
    /// Chaos Knight's Armageddon active charge (`modifier_chaos_knight_armageddon_charge`).
    pub const ARMAGEDDON_CHARGE: EffectId = EffectId(417);
    /// Chaos Knight's Armageddon passive movement speed build-up (`modifier_chaos_knight_armageddon_speed`).
    pub const ARMAGEDDON_SPEED: EffectId = EffectId(418);
    /// Ogre Magi's Ignite slow and Magical DoT (`modifier_ogre_magi_ignite`).
    pub const OGRE_IGNITE: EffectId = EffectId(419);
    /// Ogre Magi's Bloodlust movement and attack speed buff (`modifier_ogre_magi_bloodlust`).
    pub const BLOODLUST: EffectId = EffectId(420);
    /// Ogre Magi's Fire Shield layered damage reduction buff (`modifier_ogre_magi_smash_buff`).
    pub const FIRE_SHIELD: EffectId = EffectId(421);
    pub const VENOMANCER_VENOMOUS_GALE: EffectId = EffectId(422);
    pub const VENOMANCER_SNAKEBITE: EffectId = EffectId(423);
    pub const VENOMANCER_POISON_STING: EffectId = EffectId(424);
    pub const VENOMANCER_POISON_STING_WARD: EffectId = EffectId(425);
    pub const VENOMANCER_PLAGUE_WARD: EffectId = EffectId(426);
    pub const VENOMANCER_NOXIOUS_PLAGUE_PRIMARY: EffectId = EffectId(427);
    pub const VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS: EffectId = EffectId(428);
    pub const VENOMANCER_NOXIOUS_PLAGUE_SECONDARY: EffectId = EffectId(429);
    pub const BOUNTY_HUNTER_WIND_WALK: EffectId = EffectId(430);
    pub const BOUNTY_HUNTER_WIND_WALK_SLOW: EffectId = EffectId(431);
    pub const BOUNTY_HUNTER_TRACK: EffectId = EffectId(432);
    pub const MIST_COIL_EFFECT: EffectId = EffectId(433);
    pub const MIST_COIL_ALLY_BUFF: EffectId = EffectId(434);
    pub const APHOTIC_SHIELD: EffectId = EffectId(435);
    pub const CURSE_OF_AVERNUS_DEBUFF: EffectId = EffectId(436);
    pub const CURSE_OF_AVERNUS_BUFF: EffectId = EffectId(437);
    pub const WITHERING_MIST: EffectId = EffectId(438);
    pub const BORROWED_TIME: EffectId = EffectId(439);
    pub const FROST_ARROWS_SLOW: EffectId = EffectId(440);
    pub const FROST_ARROWS_HYPOTHERMIA: EffectId = EffectId(441);
    pub const FROST_ARROWS_HYPOTHERMIA_SLOW: EffectId = EffectId(442);
    pub const GUST_SILENCE: EffectId = EffectId(443);
    pub const GUST_SELF_BUFF: EffectId = EffectId(444);
    pub const MULTISHOT_CHANNEL: EffectId = EffectId(445);
    pub const GLACIER_HILLTOP: EffectId = EffectId(446);
    pub const PRECISION_AURA_BUFF: EffectId = EffectId(447);
    pub const MARKSMANSHIP_ACTIVE: EffectId = EffectId(448);
    pub const LINA_FIERY_SOUL: EffectId = EffectId(449);
    pub const LINA_FLAME_CLOAK: EffectId = EffectId(450);
    pub const LINA_SLOW_BURN: EffectId = EffectId(451);
    pub const LINA_LAGUNA_BLADE: EffectId = EffectId(452);
    pub const LINA_SUPER_CHARGED: EffectId = EffectId(453);
    pub const OMNIKNIGHT_MARTYR: EffectId = EffectId(454);
    pub const HAMMER_OF_PURITY_SLOW: EffectId = EffectId(455);
    pub const HAMMER_OF_PURITY_HEAL: EffectId = EffectId(456);
    pub const DEGEN_AURA_EFFECT: EffectId = EffectId(457);
    pub const GUARDIAN_ANGEL_SELF: EffectId = EffectId(458);
    pub const GUARDIAN_ANGEL: EffectId = EffectId(459);
    pub const PURIFICATION_RECAST: EffectId = EffectId(460);
    pub const WAVE_OF_TERROR: EffectId = EffectId(461);
    pub const WAVE_OF_TERROR_BUFF: EffectId = EffectId(462);
    pub const VENGEANCE_AURA: EffectId = EffectId(463);
    pub const RETRIBUTION_TRACKER: EffectId = EffectId(464);
    pub const NETHER_SWAP_SHIELD: EffectId = EffectId(465);
    pub const VENGEANCE_HYBRID: EffectId = EffectId(466);
    pub const DUAL_BREATH_SLOW: EffectId = EffectId(467);
    pub const DUAL_BREATH_BURN: EffectId = EffectId(468);
    pub const ICE_PATH_STUN: EffectId = EffectId(469);
    pub const LIQUID_FIRE_BURN: EffectId = EffectId(470);
    pub const LIQUID_ICE_DEBUFF: EffectId = EffectId(471);
    pub const MACROPYRE_BURN: EffectId = EffectId(472);
    pub const MACROPYRE_ICE_SLOW: EffectId = EffectId(473);
    pub const TUSK_BITTER_CHILL_SLOW: EffectId = EffectId(474);
    pub const TUSK_ICE_SHARDS_SLOW: EffectId = EffectId(475);
    pub const TUSK_SNOWBALL_MOVEMENT: EffectId = EffectId(476);
    pub const TUSK_TAG_TEAM: EffectId = EffectId(477);
    pub const TUSK_TAG_TEAM_SLOW: EffectId = EffectId(478);
    pub const TUSK_DRINKING_BUDDIES_BUFF: EffectId = EffectId(479);
    pub const TUSK_WALRUS_KICK_AIR: EffectId = EffectId(480);
    pub const TUSK_WALRUS_KICK_SLOW: EffectId = EffectId(481);
    pub const TUSK_WALRUS_PUNCH_AIR: EffectId = EffectId(482);
    pub const TUSK_WALRUS_PUNCH_SLOW: EffectId = EffectId(483);
    pub const SNAPFIRE_SCATTERBLAST_SLOW: EffectId = EffectId(484);
    pub const SNAPFIRE_LIL_SHREDDER_BUFF: EffectId = EffectId(485);
    pub const SNAPFIRE_LIL_SHREDDER_DEBUFF: EffectId = EffectId(486);
    pub const SNAPFIRE_GOBBLE_UP_UNIT: EffectId = EffectId(487);
    pub const SNAPFIRE_GOBBLE_UP_BELLY: EffectId = EffectId(488);
    pub const SNAPFIRE_MORTIMER_KISSES: EffectId = EffectId(489);
    pub const SNAPFIRE_MAGMA_BURN_SLOW: EffectId = EffectId(490);
    pub const STARBREAKER_CASTER: EffectId = EffectId(491);
    pub const STARBREAKER_SLOW: EffectId = EffectId(492);
    pub const STARBREAKER_SMASH_STUN: EffectId = EffectId(493);
    pub const CELESTIAL_HAMMER_BURN: EffectId = EffectId(494);
    pub const LUMINOSITY_BUFF: EffectId = EffectId(495);
    pub const BREAK_OF_DAWN: EffectId = EffectId(496);
    pub const SOLAR_GUARDIAN_AIR: EffectId = EffectId(497);
    pub const SOLAR_GUARDIAN_STUN: EffectId = EffectId(498);
    pub const ONSLAUGHT_WINDUP: EffectId = EffectId(499);
    pub const ONSLAUGHT_RUSH: EffectId = EffectId(500);
    pub const TRAMPLE: EffectId = EffectId(501);
    pub const UPROAR_STACKS: EffectId = EffectId(502);
    pub const UPROAR_ROAR: EffectId = EffectId(503);
    pub const UPROAR_SLOW: EffectId = EffectId(504);
    pub const UPROAR_BREAK: EffectId = EffectId(505);
    pub const PULVERIZE_SELF: EffectId = EffectId(506);
    pub const PULVERIZE_TARGET: EffectId = EffectId(507);
    pub const COLOSSAL: EffectId = EffectId(508);
    pub const DARK_SEER_VACUUM: EffectId = EffectId(509);
    pub const DARK_SEER_ION_SHELL: EffectId = EffectId(510);
    pub const DARK_SEER_SURGE: EffectId = EffectId(511);
    pub const DARK_SEER_SURGE_TRAIL: EffectId = EffectId(512);
    pub const DARK_SEER_NORMAL_PUNCH_STUN: EffectId = EffectId(513);
    pub const DARK_SEER_WALL_SLOW: EffectId = EffectId(514);
    pub const HUSKAR_INNER_FIRE_DISARM: EffectId = EffectId(515);
    pub const HUSKAR_BURNING_SPEAR: EffectId = EffectId(516);
    pub const HUSKAR_BERSERKERS_BLOOD_SHARD: EffectId = EffectId(517);
    pub const HUSKAR_LIFE_BREAK_CHARGE: EffectId = EffectId(518);
    pub const HUSKAR_LIFE_BREAK_SLOW: EffectId = EffectId(519);
    pub const HUSKAR_LIFE_BREAK_TAUNT: EffectId = EffectId(520);
    pub const MEDUSA_SPLIT_SHOT: EffectId = EffectId(521);
    pub const GORGON_GRASP_ROOT: EffectId = EffectId(522);
    pub const STONE_GAZE: EffectId = EffectId(523);
    pub const STONE_GAZE_FACING: EffectId = EffectId(524);
    pub const STONE_GAZE_STONE: EffectId = EffectId(525);
    pub const HOOF_STOMP_WINDUP: EffectId = EffectId(526);
    pub const DOUBLE_EDGE_BUFF: EffectId = EffectId(527);
    pub const DOUBLE_EDGE_SLOW: EffectId = EffectId(528);
    pub const CENTAUR_STAMPEDE: EffectId = EffectId(529);
    pub const CENTAUR_STAMPEDE_SLOW: EffectId = EffectId(530);
    pub const CENTAUR_WORK_HORSE: EffectId = EffectId(531);
    pub const CENTAUR_CART: EffectId = EffectId(532);
    pub const BLOODRAGE: EffectId = EffectId(533);
    pub const BLOODSEEKER_THIRST_SPEED: EffectId = EffectId(534);
    pub const BLOODSEEKER_THIRST_VISION: EffectId = EffectId(535);
    pub const BLOODSEEKER_RUPTURE: EffectId = EffectId(536);
    pub const SLARDAR_SPRINT: EffectId = EffectId(537);
    pub const SLITHEREEN_CRUSH_SLOW: EffectId = EffectId(538);
    pub const SLARDAR_BASH_COUNTER: EffectId = EffectId(539);
    pub const SLARDAR_SEABORN_SENTINEL_RIVER: EffectId = EffectId(540);
    pub const SLARDAR_AMPLIFY_DAMAGE: EffectId = EffectId(541);
    pub const LESHRAC_DIABOLIC_EDICT: EffectId = EffectId(542);
    pub const LESHRAC_LIGHTNING_STORM_SLOW: EffectId = EffectId(543);
    pub const LESHRAC_NIHILISM: EffectId = EffectId(544);
    pub const LESHRAC_NIHILISM_DEBUFF: EffectId = EffectId(545);
    pub const LESHRAC_PULSE_NOVA: EffectId = EffectId(546);
    pub const BRISTLEBACK_VISCOUS_NASAL_GOO: EffectId = EffectId(547);
    pub const BRISTLEBACK_QUILL_SPRAY: EffectId = EffectId(548);
    pub const BRISTLEBACK_ACTIVE: EffectId = EffectId(549);
    pub const BRISTLEBACK_WARPATH: EffectId = EffectId(550);
    /// Muerta's Dead Shot primary impact slow (`modifier_muerta_dead_shot_slow`).
    pub const DEAD_SHOT_SLOW: EffectId = EffectId(551);
    /// Muerta's Dead Shot ricochet fear (`modifier_muerta_dead_shot_fear`).
    pub const DEAD_SHOT_FEAR: EffectId = EffectId(552);
    /// Muerta's The Calling aura slow (`modifier_muerta_the_calling_aura_slow`).
    pub const THE_CALLING_SLOW: EffectId = EffectId(553);
    /// Muerta's The Calling revenant silence (`modifier_muerta_the_calling_silence`).
    pub const THE_CALLING_SILENCE: EffectId = EffectId(554);
    /// Muerta's Spectral Slug ethereal slow and magic amp (`modifier_muerta_spectral_slug_ethereal`).
    pub const SPECTRAL_SLUG_ETHEREAL: EffectId = EffectId(555);
    /// Muerta's Pierce the Veil ethereal transformation (`modifier_muerta_pierce_the_veil_buff`).
    pub const PIERCE_THE_VEIL: EffectId = EffectId(556);
    /// Muerta's Supernatural innate spell amp stacks (`modifier_muerta_supernatural`).
    pub const SUPERNATURAL_STACKS: EffectId = EffectId(557);
    /// Alchemist's Acid Spray armor reduction (`modifier_alchemist_acid_spray`).
    pub const ACID_SPRAY: EffectId = EffectId(558);
    /// Alchemist's Unstable Concoction brewing state (`modifier_alchemist_unstable_concoction`).
    pub const UNSTABLE_CONCOCTION_BREW: EffectId = EffectId(559);
    /// Alchemist's Corrosive Weaponry stacking slow and damage reduction (`modifier_alchemist_corrosive_weaponry_debuff`).
    pub const CORROSIVE_WEAPONRY: EffectId = EffectId(560);
    /// Alchemist's Berserk Potion allied buff (`modifier_alchemist_berserk_potion`).
    pub const BERSERK_POTION: EffectId = EffectId(561);
    /// Alchemist's Greevil's Greed stacking gold bonus (`modifier_alchemist_goblins_greed`).
    pub const GOBLINS_GREED: EffectId = EffectId(562);
    /// Alchemist's Chemical Rage transformation (`modifier_alchemist_chemical_rage`).
    pub const CHEMICAL_RAGE: EffectId = EffectId(563);
    /// Alchemist's Scepter Synth gifted Scepter counter (`modifier_alchemist_scepter_synth`).
    pub const ALCHEMIST_SCEPTER_SYNTH: EffectId = EffectId(564);
    /// Windranger's Shackleshot latched stun (`modifier_windrunner_shackle_shot`).
    pub const SHACKLESHOT: EffectId = EffectId(565);
    /// Windranger's Powershot movement slow (`modifier_windrunner_powershot_slow`).
    pub const POWERSHOT_SLOW: EffectId = EffectId(566);
    /// Windranger's Windrun evasion and haste buff (`modifier_windrunner_windrun`).
    pub const WINDRUN: EffectId = EffectId(567);
    /// Windranger's Focus Fire active buff (`modifier_windrunner_focusfire`).
    pub const FOCUSFIRE: EffectId = EffectId(568);
    /// Windranger's Tailwind movement speed stack counter (`modifier_windrunner_tailwind_counter`).
    pub const TAILWIND: EffectId = EffectId(569);
    /// Lifestealer's Rage debuff immunity and magic resistance buff (`modifier_life_stealer_rage`).
    pub const RAGE: EffectId = EffectId(570);
    /// Lifestealer's Open Wounds decaying slow and lifesteal debuff (`modifier_life_stealer_open_wounds`).
    pub const OPEN_WOUNDS: EffectId = EffectId(571);
    /// Lifestealer's Feast permanent bonus max HP counter (`modifier_life_stealer_feast`).
    pub const FEAST: EffectId = EffectId(572);
    /// Lifestealer's Infest hidden/invulnerable passenger state (`modifier_life_stealer_infest`).
    pub const INFEST: EffectId = EffectId(573);
    /// Lifestealer's Infest host buff or Scepter enemy disarm (`modifier_life_stealer_infest_effect`).
    pub const INFEST_EFFECT: EffectId = EffectId(574);
    /// Lifestealer's Infest Aghanim's Shard periodic burn (`modifier_life_stealer_infest_dot`).
    pub const INFEST_DOT: EffectId = EffectId(575);
    /// Magnus's Shockwave movement slow (`modifier_magnataur_shockwave`).
    pub const MAGNATAUR_SHOCKWAVE: EffectId = EffectId(576);
    /// Magnus's Shockwave pull (`modifier_magnataur_shockwave_pull`).
    pub const MAGNATAUR_SHOCKWAVE_PULL: EffectId = EffectId(577);
    /// Magnus's Empower bonus damage and cleave buff (`modifier_magnataur_empower`).
    pub const MAGNATAUR_EMPOWER: EffectId = EffectId(578);
    /// Magnus's Skewer drag stun (`modifier_magnataur_skewer_impact`).
    pub const MAGNATAUR_SKEWER_IMPACT: EffectId = EffectId(579);
    /// Magnus's Skewer movement slow (`modifier_magnataur_skewer_slow`).
    pub const MAGNATAUR_SKEWER_SLOW: EffectId = EffectId(580);
    /// Magnus's Horn Toss airborne stun (`modifier_magnataur_horn_toss`).
    pub const MAGNATAUR_HORN_TOSS: EffectId = EffectId(581);
    /// Magnus's Horn Toss landing slow (`modifier_magnataur_horn_toss_slow`).
    pub const MAGNATAUR_HORN_TOSS_SLOW: EffectId = EffectId(582);
    /// Magnus's Reverse Polarity stun (`modifier_magnataur_reverse_polarity_stun`).
    pub const MAGNATAUR_RP_STUN: EffectId = EffectId(583);
    /// Magnus's Reverse Polarity L15R all-stats buff (`modifier_magnataur_reverse_polarity_stats`).
    pub const MAGNATAUR_RP_STATS: EffectId = EffectId(584);
    /// Nyx Assassin's Impale stun (`modifier_nyx_assassin_impale`).
    pub const NYX_IMPALE: EffectId = EffectId(585);
    /// Nyx Assassin's Spiked Carapace reflect shell (`modifier_nyx_assassin_spiked_carapace`).
    pub const NYX_SPIKED_CARAPACE: EffectId = EffectId(586);
    /// Nyx Assassin's Burrow Scepter state (`modifier_nyx_assassin_burrow`).
    pub const NYX_BURROW: EffectId = EffectId(587);
    /// Nyx Assassin's Vendetta invisibility buff (`modifier_nyx_assassin_vendetta`).
    pub const NYX_VENDETTA: EffectId = EffectId(588);
    /// Nyx Assassin's Shard Vendetta free pathing and speed burst (`modifier_nyx_assassin_vendetta_fast`).
    pub const NYX_VENDETTA_FAST: EffectId = EffectId(589);
    /// Nyx Assassin's Vendetta attack Break debuff (`modifier_nyx_assassin_vendetta_break`).
    pub const NYX_VENDETTA_BREAK: EffectId = EffectId(590);
    /// Nyx Assassin's Scarab Metabolism innate buff (`modifier_nyx_assassin_scarab_metabolism`).
    pub const NYX_SCARAB_METABOLISM: EffectId = EffectId(591);
    /// Ancient Apparition's Bone Chill stacking Strength reduction debuff (`modifier_ancient_apparition_bone_chill_debuff`).
    pub const BONE_CHILL_DEBUFF: EffectId = EffectId(592);
    /// Ancient Apparition's Cold Feet countdown debuff (`modifier_cold_feet`).
    pub const COLD_FEET: EffectId = EffectId(593);
    /// Ancient Apparition's Cold Feet freeze stun (`modifier_ancientapparition_coldfeet_freeze`).
    pub const COLD_FEET_FREEZE: EffectId = EffectId(594);
    /// Ancient Apparition's Ice Vortex slow and Magic Resistance debuff (`modifier_ice_vortex`).
    pub const ICE_VORTEX: EffectId = EffectId(595);
    /// Ancient Apparition's Chilling Touch movement slow (`modifier_chilling_touch_super_slow`).
    pub const CHILLING_TOUCH_SLOW: EffectId = EffectId(596);
    /// Ancient Apparition's Ice Blast Frostbitten anti-heal, DoT, and shatter debuff (`modifier_ice_blast`).
    pub const ICE_BLAST: EffectId = EffectId(597);
    /// Disruptor's Thunder Strike active lightning debuff (`modifier_disruptor_thunder_strike`).
    pub const THUNDER_STRIKE: EffectId = EffectId(598);
    /// Disruptor's Thunder Strike brief movement slow (`modifier_disruptor_thunder_strike_slow`).
    pub const THUNDER_STRIKE_SLOW: EffectId = EffectId(599);
    /// Disruptor's Static Storm silence (and Scepter mute) debuff (`modifier_disruptor_static_storm`).
    pub const STATIC_STORM: EffectId = EffectId(600);
    /// Tiny's Avalanche stun (`modifier_tiny_avalanche_stun`).
    pub const TINY_AVALANCHE_STUN: EffectId = EffectId(601);
    /// Tiny's Toss airborne state (`modifier_tiny_toss`).
    pub const TINY_TOSS: EffectId = EffectId(602);
    /// Tiny's Tree Grab held-tree charges (`modifier_tiny_tree_grab`).
    pub const TINY_TREE_GRAB: EffectId = EffectId(603);
    /// Tiny's Grow Shard landing slow (`modifier_tiny_grow_land_slow`).
    pub const TINY_GROW_LAND_SLOW: EffectId = EffectId(604);
    /// Hoodwink's Acorn Shot slow (`modifier_hoodwink_acorn_shot_slow`).
    pub const HOODWINK_ACORN_SHOT_SLOW: EffectId = EffectId(605);
    /// Hoodwink's Bushwhack trap stun & DoT (`modifier_hoodwink_bushwhack_trap`).
    pub const HOODWINK_BUSHWHACK_TRAP: EffectId = EffectId(606);
    /// Hoodwink's Scurry active buff (`modifier_hoodwink_scurry_active`).
    pub const HOODWINK_SCURRY_ACTIVE: EffectId = EffectId(607);
    /// Hoodwink's Decoy invisibility (`modifier_hoodwink_decoy_invisibility`).
    pub const HOODWINK_DECOY_INVIS: EffectId = EffectId(608);
    /// Hoodwink's Decoy illusion marker (`modifier_hoodwink_decoy_illusion`).
    pub const HOODWINK_DECOY_ILLUSION: EffectId = EffectId(609);
    /// Hoodwink's Hunter's Boomerang mark (`modifier_hoodwink_boomerang_mark`).
    pub const HOODWINK_BOOMERANG_MARK: EffectId = EffectId(610);
    /// Hoodwink's Sharpshooter windup (`modifier_hoodwink_sharpshooter_windup`).
    pub const HOODWINK_SHARPSHOOTER_WINDUP: EffectId = EffectId(611);
    /// Hoodwink's Sharpshooter Break & slow (`modifier_hoodwink_sharpshooter_debuff`).
    pub const HOODWINK_SHARPSHOOTER_DEBUFF: EffectId = EffectId(612);
    /// Hoodwink's Sharpshooter recoil (`modifier_hoodwink_sharpshooter_recoil`).
    pub const HOODWINK_SHARPSHOOTER_RECOIL: EffectId = EffectId(613);
    /// Kunkka's Torrent airborne stun (`modifier_kunkka_torrent`).
    pub const TORRENT_STUN: EffectId = EffectId(614);
    /// Kunkka's Torrent movement speed slow (`modifier_kunkka_torrent_slow`).
    pub const TORRENT_SLOW: EffectId = EffectId(615);
    /// Kunkka's Tidebringer L10 movement speed slow (`modifier_kunkka_tidebringer_slow`).
    pub const TIDEBRINGER_SLOW: EffectId = EffectId(616);
    /// Kunkka's Tidebringer L25 armor pierce debuff (`modifier_kunkka_tidebringer_armor_pierce`).
    pub const TIDEBRINGER_ARMOR_PIERCE: EffectId = EffectId(617);
    /// Kunkka's X Marks the Spot tether mark (`modifier_kunkka_x_marks_the_spot`).
    pub const X_MARKS_THE_SPOT: EffectId = EffectId(618);
    /// Kunkka's Admiral's Rum / Ghostship damage absorption and MS buff (`modifier_kunkka_ghost_ship_damage_absorb`).
    pub const GHOSTSHIP_RUM_ABSORB: EffectId = EffectId(619);
    /// Kunkka's Admiral's Rum / Ghostship delayed non-lethal damage pool (`modifier_kunkka_ghost_ship_damage_delay`).
    pub const GHOSTSHIP_RUM_DELAY: EffectId = EffectId(620);
    /// Kunkka's Tidal Wave knockback (`modifier_kunkka_tidal_wave_knockback`).
    pub const TIDAL_WAVE_KNOCKBACK: EffectId = EffectId(621);
    /// Sand King's Burrowstrike impale stun (`modifier_sandking_impale`).
    pub const BURROWSTRIKE_STUN: EffectId = EffectId(622);
    /// Sand King's Sand Storm self buff (`modifier_sandking_sand_storm`).
    pub const SAND_STORM: EffectId = EffectId(623);
    /// Sand King's Sand Storm L25 slow and blind debuff (`modifier_sandking_sand_storm_slow`).
    pub const SAND_STORM_SLOW: EffectId = EffectId(624);
    /// Sand King's Stinger movement slow (`modifier_sand_king_scorpion_strike_slow`).
    pub const SCORPION_STRIKE_SLOW: EffectId = EffectId(625);
    /// Sand King's Caustic Finale venom debuff (`modifier_sand_king_caustic_finale_orb`).
    pub const CAUSTIC_FINALE_ORB: EffectId = EffectId(626);
    /// Sand King's Epicenter active pulse aura (`modifier_sand_king_epicenter`).
    pub const EPICENTER: EffectId = EffectId(627);
    /// Sand King's Epicenter movement and attack slow (`modifier_sand_king_epicenter_slow`).
    pub const EPICENTER_SLOW: EffectId = EffectId(628);
    /// Pugna's Decrepify ethereal buff/debuff (`modifier_pugna_decrepify`).
    pub const PUGNA_DECREPIFY: EffectId = EffectId(629);
    /// Pugna's Nether Ward unit marker (`modifier_pugna_nether_ward`).
    pub const PUGNA_NETHER_WARD: EffectId = EffectId(630);
    /// Pugna's Nether Ward enemy aura (`modifier_pugna_nether_ward_aura`).
    pub const PUGNA_NETHER_WARD_AURA: EffectId = EffectId(631);
    /// Pugna's Life Drain caster channel buff (`modifier_pugna_life_drain_caster`).
    pub const PUGNA_LIFE_DRAIN_CASTER: EffectId = EffectId(632);
    /// Pugna's Life Drain target tether (`modifier_pugna_life_drain`).
    pub const PUGNA_LIFE_DRAIN: EffectId = EffectId(633);
    /// Dark Willow's Bramble Maze root and Magical DoT (`modifier_dark_willow_bramble_maze`).
    pub const BRAMBLE_MAZE_ROOT: EffectId = EffectId(634);
    /// Dark Willow's Shadow Realm untargetable phased buff (`modifier_dark_willow_shadow_realm_buff`).
    pub const SHADOW_REALM_BUFF: EffectId = EffectId(635);
    /// Dark Willow's Cursed Crown delayed stun debuff (`modifier_dark_willow_cursed_crown`).
    pub const CURSED_CROWN: EffectId = EffectId(636);
    /// Dark Willow's Bedlam orbiting wisp buff (`modifier_dark_willow_bedlam`).
    pub const DARK_WILLOW_BEDLAM: EffectId = EffectId(637);
    /// Dark Willow's Terrorize fountain-flee fear debuff (`modifier_dark_willow_debuff_fear`).
    pub const DARK_WILLOW_FEAR: EffectId = EffectId(638);
    /// Pugna's allied Decrepify ethereal buff.
    pub const PUGNA_DECREPIFY_ALLY: EffectId = EffectId(639);
    /// Storm Spirit's Galvanized mana regen counter (`modifier_storm_spirit_galvanized`).
    pub const GALVANIZED: EffectId = EffectId(640);
    /// Storm Spirit's Electric Vortex pull stun (`modifier_storm_spirit_electric_vortex_pull`).
    pub const ELECTRIC_VORTEX_PULL: EffectId = EffectId(641);
    /// Storm Spirit's Overload attack charge (`modifier_storm_spirit_overload`).
    pub const OVERLOAD: EffectId = EffectId(642);
    /// Storm Spirit's Overload slow debuff (`modifier_storm_spirit_overload_debuff`).
    pub const OVERLOAD_DEBUFF: EffectId = EffectId(643);
    /// Storm Spirit's Shard Electric Rave ally Overload buff (`modifier_storm_spirit_electric_rave`).
    pub const ELECTRIC_RAVE: EffectId = EffectId(644);
    /// Storm Spirit's Ball Lightning zip invulnerability (`modifier_storm_spirit_ball_lightning`).
    pub const BALL_LIGHTNING: EffectId = EffectId(645);
    /// Doom's Devour digestion buff (`modifier_doom_bringer_devour`).
    pub const DEVOUR: EffectId = EffectId(646);
    /// Doom's Scorched Earth aura buff (`modifier_doom_bringer_scorched_earth_effect`).
    pub const SCORCHED_EARTH: EffectId = EffectId(647);
    /// Doom's Infernal Blade burn debuff (`modifier_doom_bringer_infernal_blade_burn`).
    pub const INFERNAL_BLADE_BURN: EffectId = EffectId(648);
    /// Doom's Doom ultimate debuff (`modifier_doom_bringer_doom`).
    pub const DOOM: EffectId = EffectId(649);
    /// Doom's Scepter self-cast Doom aura (`modifier_doom_bringer_doom_aura_self`).
    pub const DOOM_AURA_SELF: EffectId = EffectId(650);
    /// Doom's Lvl? Pain debuff (`modifier_doom_bringer_lvl_pain_debuff`).
    pub const LVL_PAIN_DEBUFF: EffectId = EffectId(651);
    /// Mirana's Leap flight state (`modifier_mirana_leap`).
    pub const MIRANA_LEAP: EffectId = EffectId(652);
    /// Mirana's Leap attack speed and movement speed buff (`modifier_mirana_leap_buff`).
    pub const MIRANA_LEAP_BUFF: EffectId = EffectId(653);
    /// Mirana's Moonlight Shadow global allied invisibility and buff (`modifier_mirana_moonlight_shadow`).
    pub const MOONLIGHT_SHADOW: EffectId = EffectId(654);
    /// Mirana's Celestial Quiver innate charge buff (`modifier_mirana_celestial_quiver`).
    pub const CELESTIAL_QUIVER: EffectId = EffectId(655);
    /// Enigma's Malefice periodic stun and damage debuff (`modifier_enigma_malefice`).
    pub const ENIGMA_MALEFICE: EffectId = EffectId(656);
    /// Enigma's Demonic Summoning Eidolon stat buff (`modifier_demonic_conversion`).
    pub const ENIGMA_EIDOLON: EffectId = EffectId(657);
    /// Enigma's Midnight Pulse ground zone DoT indicator (`modifier_enigma_midnight_pulse_damage`).
    pub const ENIGMA_MIDNIGHT_PULSE: EffectId = EffectId(658);
    /// Enigma's Event Horizon moving-away slow aura (`modifier_enigma_event_horizon_aura_effect`).
    pub const ENIGMA_EVENT_HORIZON: EffectId = EffectId(659);
    /// Enigma's Black Hole BKB-piercing disable and pull (`modifier_enigma_black_hole_pull`).
    pub const ENIGMA_BLACK_HOLE: EffectId = EffectId(660);
    /// Timbersaw's Whirling Death primary attribute reduction (`modifier_shredder_whirling_death_debuff`).
    pub const WHIRLING_DEATH_DEBUFF: EffectId = EffectId(661);
    /// Timbersaw's Timber Chain pull motion state (`modifier_shredder_timber_chain`).
    pub const TIMBER_CHAIN: EffectId = EffectId(662);
    /// Timbersaw's Reactive Armor stacking armor and HP regen (`modifier_shredder_reactive_armor_stack`).
    pub const REACTIVE_ARMOR_STACK: EffectId = EffectId(663);
    /// Timbersaw's Reactive Armor Scepter barrier and explosion bomb (`modifier_shredder_reactive_armor_bomb`).
    pub const REACTIVE_ARMOR_BOMB: EffectId = EffectId(664);
    /// Timbersaw's Flamethrower active cone buff (`modifier_shredder_flamethrower`).
    pub const FLAMETHROWER: EffectId = EffectId(665);
    /// Timbersaw's Flamethrower burn and slow debuff (`modifier_shredder_flamethrower_damage`).
    pub const FLAMETHROWER_DAMAGE: EffectId = EffectId(666);
    /// Timbersaw's Chakram self-disarm while saw blade is out (`modifier_shredder_chakram_disarm`).
    pub const CHAKRAM_DISARM: EffectId = EffectId(667);
    /// Timbersaw's Chakram missing-HP-scaled slow debuff (`modifier_shredder_chakram_debuff`).
    pub const CHAKRAM_DEBUFF: EffectId = EffectId(668);
    /// Silencer's Arcane Curse DoT and slow debuff (`modifier_silencer_curse_of_the_silent`).
    pub const ARCANE_CURSE: EffectId = EffectId(669);
    /// Silencer's Glaives of Wisdom temporary stolen Intelligence buff (`modifier_silencer_glaives_of_wisdom_buff_counter`).
    pub const GLAIVES_INT_BUFF: EffectId = EffectId(670);
    /// Silencer's Glaives of Wisdom temporary lost Intelligence debuff (`modifier_silencer_glaives_of_wisdom_debuff_counter`).
    pub const GLAIVES_INT_DEBUFF: EffectId = EffectId(671);
    /// Silencer's Last Word enchantment timer debuff (`modifier_silencer_last_word`).
    pub const LAST_WORD: EffectId = EffectId(672);
    /// Silencer's Last Word triggered silence debuff (`modifier_silencer_last_word_disarm`).
    pub const LAST_WORD_SILENCE: EffectId = EffectId(673);
    /// Silencer's Brain Drain permanent stolen Intelligence buff (`modifier_silencer_brain_drain`).
    pub const BRAIN_DRAIN_GAIN: EffectId = EffectId(674);
    /// Silencer's Brain Drain permanent lost Intelligence debuff (`modifier_silencer_brain_drain_loss`).
    pub const BRAIN_DRAIN_LOSS: EffectId = EffectId(675);
    /// Silencer's Global Silence BKB-piercing silence (`modifier_silencer_global_silence`).
    pub const GLOBAL_SILENCE: EffectId = EffectId(676);
    /// Outworld Destroyer's Astral Imprisonment banishment (`modifier_obsidian_destroyer_astral_imprisonment_prison`).
    pub const ASTRAL_IMPRISONMENT_PRISON: EffectId = EffectId(677);
    /// Outworld Destroyer's Astral Imprisonment stolen max-mana debuff (`modifier_obsidian_destroyer_equilibrium_debuff_counter`).
    pub const ASTRAL_MANA_STEAL_DEBUFF: EffectId = EffectId(678);
    /// Outworld Destroyer's Astral Imprisonment stolen max-mana buff (`modifier_obsidian_destroyer_equilibrium_buff_counter`).
    pub const ASTRAL_MANA_STEAL_BUFF: EffectId = EffectId(679);
    /// Outworld Destroyer's Objurgation all-damage barrier (`modifier_obsidian_destroyer_equilibrium_barrier`).
    pub const OBJURGATION_BARRIER: EffectId = EffectId(680);
    /// Winter Wyvern's Arctic Burn flight buff (`modifier_winter_wyvern_arctic_burn_flight`).
    pub const ARCTIC_BURN_FLIGHT: EffectId = EffectId(681);
    /// Winter Wyvern's Arctic Burn slow & current-HP% burn (`modifier_winter_wyvern_arctic_burn_slow`).
    pub const ARCTIC_BURN_SLOW: EffectId = EffectId(682);
    /// Winter Wyvern's Splinter Blast movement slow (`modifier_winter_wyvern_splinter_blast_slow`).
    pub const SPLINTER_BLAST_SLOW: EffectId = EffectId(683);
    /// Winter Wyvern's Cold Embrace ice cocoon (`modifier_winter_wyvern_cold_embrace`).
    pub const COLD_EMBRACE: EffectId = EffectId(684);
    /// Winter Wyvern's Cold Embrace Shard attack damage buff (`modifier_winter_wyvern_cold_embrace_damage_buff`).
    pub const COLD_EMBRACE_DAMAGE_BUFF: EffectId = EffectId(685);
    /// Winter Wyvern's Winter's Curse primary target aura (`modifier_winter_wyvern_winters_curse_aura`).
    pub const WINTERS_CURSE_AURA: EffectId = EffectId(686);
    /// Winter Wyvern's Winter's Curse forced-attack taunt (`modifier_winter_wyvern_winters_curse`).
    pub const WINTERS_CURSE_TAUNT: EffectId = EffectId(687);
    /// Winter Wyvern's Eldwurm's Edda innate intelligence bonus (`modifier_winter_wyvern_eldwurms_edda`).
    pub const ELDWURMS_EDDA: EffectId = EffectId(688);
    /// Weaver's The Swarm armor-reduction debuff (`modifier_weaver_swarm_debuff`).
    pub const WEAVER_SWARM_DEBUFF: EffectId = EffectId(689);
    /// Weaver's Shukuchi stealth and speed buff (`modifier_weaver_shukuchi`).
    pub const WEAVER_SHUKUCHI: EffectId = EffectId(690);
    /// Weaver's Shard Shukuchi Geminate Attack mark (`modifier_shukuchi_geminate_attack_mark`).
    pub const SHUKUCHI_GEMINATE_MARK: EffectId = EffectId(691);
    /// Weaver's Threads of Fate established thread (`modifier_weaver_threads_of_fate_established`).
    pub const THREADS_OF_FATE_ESTABLISHED: EffectId = EffectId(692);
    /// Weaver's Shukuchi brief slow (`modifier_shukuchi_slow`).
    pub const SHUKUCHI_SLOW: EffectId = EffectId(693);
    /// Shadow Demon's Disruption banishment (`modifier_shadow_demon_disruption`).
    pub const SHADOW_DEMON_DISRUPTION: EffectId = EffectId(694);
    /// Shadow Demon's Disseminate damage-sharing link (`modifier_shadow_demon_disseminate`).
    pub const SHADOW_DEMON_DISSEMINATE: EffectId = EffectId(695);
    /// Shadow Demon's Shadow Poison stacking debuff (`modifier_shadow_demon_shadow_poison`).
    pub const SHADOW_DEMON_SHADOW_POISON: EffectId = EffectId(696);
    /// Shadow Demon's Shard Demonic Cleanse buff (`modifier_shadow_demon_demonic_cleanse`).
    pub const SHADOW_DEMON_DEMONIC_CLEANSE: EffectId = EffectId(697);
    /// Shadow Demon's Demonic Purge decaying slow and dispel (`modifier_shadow_demon_purge_slow`).
    pub const SHADOW_DEMON_PURGE_SLOW: EffectId = EffectId(698);
    /// Shadow Demon's Menace incoming damage amplification (`modifier_shadow_demon_menace_crushed`).
    pub const SHADOW_DEMON_MENACE: EffectId = EffectId(699);
    /// Faceless Void's Time Walk invulnerable dash (`modifier_faceless_void_time_walk`).
    pub const TIME_WALK: EffectId = EffectId(700);
    /// Faceless Void's Scepter Reverse Time Walk return window (`modifier_faceless_void_time_walk_shardbuff`).
    pub const TIME_WALK_REVERSE_READY: EffectId = EffectId(701);
    /// Faceless Void's Time Dilation cooldown freeze, slow, and DoT (`modifier_faceless_void_time_dilation_slow`).
    pub const TIME_DILATION_SLOW: EffectId = EffectId(702);
    /// Faceless Void's Shard Time Dilation self speed buff (`modifier_faceless_void_time_dilation_selfbuff`).
    pub const TIME_DILATION_SELFBUFF: EffectId = EffectId(703);
    /// Faceless Void's Time Lock BKB-piercing bash stun (`modifier_faceless_void_timelock_freeze`).
    pub const TIME_LOCK_FREEZE: EffectId = EffectId(704);
    /// Faceless Void's Chronosphere BKB-piercing freeze and True Sight (`modifier_faceless_void_chronosphere_freeze`).
    pub const CHRONOSPHERE_FREEZE: EffectId = EffectId(705);
    /// Faceless Void's Chronosphere self speed and attack speed buff (`modifier_faceless_void_chronosphere_selfbuff`).
    pub const CHRONOSPHERE_SELFBUFF: EffectId = EffectId(706);
    /// Nature's Prophet's Teleportation post-arrival barrier (`modifier_furion_teleport_shield`).
    pub const TELEPORTATION_SHIELD: EffectId = EffectId(707);
    /// Nature's Prophet's Curse of the Oldgrowth DoT, slow, and reveal (`modifier_furion_curse_of_the_forest`).
    pub const CURSE_OF_THE_FOREST: EffectId = EffectId(708);
    /// Nature's Prophet's Scepter Wrath of Nature root (`modifier_furion_sprout_entangle`).
    pub const WRATH_OF_NATURE_ENTANGLE: EffectId = EffectId(709);
    /// Nature's Prophet's Wrath of Nature bonus damage counter (`modifier_furion_wrathofnature_buff_counter`).
    pub const WRATH_OF_NATURE_BUFF: EffectId = EffectId(710);
    /// Nature's Prophet's Spirit of the Forest nearby-tree bonus damage (`modifier_furion_spirit_of_the_forest`).
    pub const SPIRIT_OF_THE_FOREST: EffectId = EffectId(711);
    /// Clinkz's Strafe attack speed and range buff (`modifier_clinkz_strafe`).
    pub const CLINKZ_STRAFE: EffectId = EffectId(712);
    /// Clinkz's Death Pact bonus max HP buff (`modifier_clinkz_death_pact`).
    pub const CLINKZ_DEATH_PACT: EffectId = EffectId(713);
    /// Clinkz's Skeleton Walk invisibility and speed buff (`modifier_clinkz_wind_walk`).
    pub const CLINKZ_WIND_WALK: EffectId = EffectId(714);
    /// Clinkz's Infernal Shred stacking armor-piercing debuff (`modifier_clinkz_infernal_shred_armor_piercing`).
    pub const CLINKZ_INFERNAL_SHRED: EffectId = EffectId(715);
    /// Clinkz's Burning Barrage channel buff (`modifier_clinkz_burning_barrage`).
    pub const CLINKZ_BURNING_BARRAGE: EffectId = EffectId(716);
    /// Clinkz's Burning Army Skeleton Archer marker (`modifier_clinkz_burning_army`).
    pub const CLINKZ_BURNING_ARMY: EffectId = EffectId(717);
    /// Clockwerk's Battery Assault active shrapnel buff (`modifier_rattletrap_battery_assault`).
    pub const BATTERY_ASSAULT: EffectId = EffectId(718);
    /// Clockwerk's Power Cog summon marker (`modifier_rattletrap_cog`).
    pub const POWER_COG: EffectId = EffectId(719);
    /// Clockwerk's Power Cog shock knockback stun (`modifier_rattletrap_cog_push`).
    pub const POWER_COG_PUSH: EffectId = EffectId(720);
    /// Clockwerk's Rocket Flare movement slow (`modifier_rattletrap_rocket_flare_slow`).
    pub const ROCKET_FLARE_SLOW: EffectId = EffectId(721);
    /// Clockwerk's Overclocking supercharge buff (`modifier_rattletrap_overclocking`).
    pub const OVERCLOCKING: EffectId = EffectId(722);
    /// Clockwerk's Overclocking post-expiry slow (`modifier_rattletrap_overclocking_debuff`).
    pub const OVERCLOCKING_DEBUFF: EffectId = EffectId(723);
    /// Clockwerk's Jetpack flying movement buff (`modifier_rattletrap_jetpack`).
    pub const JETPACK: EffectId = EffectId(724);
    /// Clockwerk's Hookshot travel/latch buff (`modifier_rattletrap_hookshot`).
    pub const HOOKSHOT: EffectId = EffectId(725);
    /// Armor gathered by consuming Chainmail.
    pub const ARMOR_POWER_CHAINMAIL: EffectId = EffectId(726);
    /// Bane's Enfeeble attack damage/cast range reduction and Pure DoT (`modifier_bane_enfeeble_effect`).
    pub const BANE_ENFEEBLE: EffectId = EffectId(727);
    /// Bane's Nightmare initial invulnerability (`modifier_bane_nightmare_invulnerable`).
    pub const BANE_NIGHTMARE_INVULN: EffectId = EffectId(728);
    /// Bane's Nightmare sleep disable (`modifier_bane_nightmare`).
    pub const BANE_NIGHTMARE: EffectId = EffectId(729);
    /// Bane's Fiend's Grip channeled disable (`modifier_bane_fiends_grip`).
    pub const BANE_FIENDS_GRIP: EffectId = EffectId(730);
    /// Bane's Ichor of Nyctasha stacking status resistance reduction (`modifier_bane_ichor_of_nyctasha_debuff`).
    pub const BANE_ICHOR_DEBUFF: EffectId = EffectId(731);
    /// Spectre's Spectral Dagger target trail marker (`modifier_spectre_spectral_dagger`).
    pub const SPECTRAL_DAGGER_TRACK: EffectId = EffectId(732);
    /// Spectre's Spectral Dagger path slow (`modifier_spectre_spectral_dagger_in_path`).
    pub const SPECTRAL_DAGGER_PATH: EffectId = EffectId(733);
    /// Spectre's Shard Dispersion active boost (`modifier_spectre_dispersion_boost`).
    pub const DISPERSION_BOOST: EffectId = EffectId(734);
    /// Spectre's Scepter Haunt/Reality fear debuff (`modifier_spectre_haunt_fear`).
    pub const HAUNT_FEAR: EffectId = EffectId(735);
    /// Spectral Dagger's movement speed buff.
    pub const SPECTRAL_DAGGER_HASTE: EffectId = EffectId(736);
    /// Spectral Dagger's terrain and collision bypass.
    pub const SPECTRAL_DAGGER_FREE_PATHING: EffectId = EffectId(737);
    /// Templar Assassin's Refraction defensive barrier (`modifier_templar_assassin_refraction_absorb`).
    pub const REFRACTION_ABSORB: EffectId = EffectId(738);
    /// Templar Assassin's Refraction bonus damage instances (`modifier_templar_assassin_refraction_damage`).
    pub const REFRACTION_DAMAGE: EffectId = EffectId(739);
    /// Templar Assassin's Meld stationary invisibility (`modifier_templar_assassin_meld`).
    pub const MELD: EffectId = EffectId(740);
    /// Templar Assassin's Meld armor reduction debuff (`modifier_templar_assassin_meld_armor`).
    pub const MELD_ARMOR: EffectId = EffectId(741);
    /// Templar Assassin's Psionic Trap ward marker (`modifier_templar_assassin_trap`).
    pub const PSIONIC_TRAP_UNIT: EffectId = EffectId(742);
    /// Templar Assassin's Psionic Trap slow and Magical DoT (`modifier_templar_assassin_trap_slow`).
    pub const PSIONIC_TRAP_SLOW: EffectId = EffectId(743);
    /// Templar Assassin's Inner Peace meditation regen buff (`modifier_templar_assassin_inner_peace`).
    pub const INNER_PEACE: EffectId = EffectId(744);
    /// Puck's Phase Shift self-banish (`modifier_puck_phase_shift`).
    pub const PHASE_SHIFT: EffectId = EffectId(745);
    /// Puck's Dream Coil leash tether (`modifier_puck_coiled`).
    pub const DREAM_COIL: EffectId = EffectId(746);
    /// Puck's Dream Coil break stun (`modifier_puck_coil_break_stun`).
    pub const DREAM_COIL_BREAK_STUN: EffectId = EffectId(747);
    /// Batrider's Sticky Napalm stacking debuff (`modifier_batrider_sticky_napalm`).
    pub const STICKY_NAPALM: EffectId = EffectId(748);
    /// Batrider's Smoldering Resin innate burn debuff (`modifier_batrider_smoldering_resin_debuff`).
    pub const SMOLDERING_RESIN: EffectId = EffectId(749);
    /// Batrider's Flamebreak burn and slow debuff (`modifier_flamebreak_damage`).
    pub const FLAMEBREAK_BURN: EffectId = EffectId(750);
    /// Batrider's Firefly flying and MS buff (`modifier_batrider_firefly`).
    pub const FIREFLY: EffectId = EffectId(751);
    /// Batrider's Flaming Lasso victim stun (`modifier_batrider_flaming_lasso`).
    pub const FLAMING_LASSO: EffectId = EffectId(752);
    /// Batrider's Flaming Lasso self disarm (`modifier_batrider_flaming_lasso_self`).
    pub const FLAMING_LASSO_SELF: EffectId = EffectId(753);
    /// Treant Protector's Nature's Guise tree-walking and invisibility buff (`modifier_treant_natures_guise_invis`).
    pub const NATURES_GUISE: EffectId = EffectId(754);
    /// Treant Protector's Nature's Guise damage cooldown (`modifier_treant_natures_guise_damage_cooldown`).
    pub const NATURES_GUISE_CD: EffectId = EffectId(755);
    /// Treant Protector's Nature's Grasp vine slow debuff (`modifier_treant_natures_grasp_damage`).
    pub const NATURES_GRASP: EffectId = EffectId(756);
    /// Treant Protector's Leech Seed root debuff (`modifier_treant_leech_seed_slow`).
    pub const LEECH_SEED: EffectId = EffectId(757);
    /// Treant Protector's Living Armor buff (`modifier_treant_living_armor`).
    pub const LIVING_ARMOR: EffectId = EffectId(758);
    /// Treant Protector's Overgrowth root, disarm, and Magical DoT debuff (`modifier_treant_overgrowth`).
    pub const OVERGROWTH: EffectId = EffectId(759);
    /// Treant Protector's Scepter Overgrowth Super Bloom buff (`modifier_treant_super_bloom`).
    pub const SUPER_BLOOM: EffectId = EffectId(760);
    /// Enchantress's Enchant dominated creep buff (`modifier_enchantress_enchant`).
    pub const ENCHANT_DOMINATE: EffectId = EffectId(761);
    /// Enchantress's Enchant enemy hero slow and bonus attack range (`modifier_enchantress_enchant_slow`).
    pub const ENCHANT_SLOW: EffectId = EffectId(762);
    /// Enchantress's Nature's Attendants active wisp cloud (`modifier_enchantress_natures_attendants`).
    pub const NATURES_ATTENDANTS: EffectId = EffectId(763);
    /// Enchantress's Sproink backwards leap (`modifier_enchantress_bunny_hop`).
    pub const BUNNY_HOP: EffectId = EffectId(764);
    /// Enchantress's Little Friends creep frenzy (`modifier_enchantress_little_friends`).
    pub const LITTLE_FRIENDS: EffectId = EffectId(765);
    /// Enchantress's Little Friends undispellable root (`modifier_enchantress_little_friends_aura`).
    pub const LITTLE_FRIENDS_ROOT: EffectId = EffectId(766);
    /// Enchantress's Untouchable attack speed slow (`modifier_enchantress_untouchable_slow`).
    pub const UNTOUCHABLE_SLOW: EffectId = EffectId(767);
    /// Enchantress's Rabble-Rouser neutral/controlled creep damage amp (`modifier_enchantress_rabblerouser`).
    pub const RABBLEROUSER: EffectId = EffectId(768);
    /// Underlord's Firestorm max-HP Magical burn (`modifier_abyssal_underlord_firestorm_burn`).
    pub const FIRESTORM_BURN: EffectId = EffectId(769);
    /// Underlord's Pit of Malice root (`modifier_abyssal_underlord_pit_of_malice_ensare`).
    pub const PIT_OF_MALICE_ROOT: EffectId = EffectId(770);
    /// Underlord's Pit of Malice talent slow (`modifier_abyssal_underlord_pit_of_malice_slow`).
    pub const PIT_OF_MALICE_SLOW: EffectId = EffectId(771);
    /// Underlord's Atrophy Aura enemy base damage reduction (`modifier_abyssal_underlord_atrophy_aura_effect`).
    pub const ATROPHY_AURA_DEBUFF: EffectId = EffectId(772);
    /// Underlord's Atrophy Aura temporary bonus damage (`modifier_abyssal_underlord_atrophy_aura_dmg_buff_counter`).
    pub const ATROPHY_AURA_DAMAGE: EffectId = EffectId(773);
    /// Underlord's Invading Force movement speed buff (`modifier_underlord_portal_buff`).
    pub const RAID_BOSS_BUFF: EffectId = EffectId(774);
    /// Underlord's Invading Force physical damage barrier (`modifier_underlord_portal_barrier`).
    pub const RAID_BOSS_BARRIER: EffectId = EffectId(775);
    /// Ember Spirit's Searing Chains root and Magical DoT (`modifier_ember_spirit_searing_chains`).
    pub const SEARING_CHAINS: EffectId = EffectId(776);
    /// Ember Spirit's Sleight of Fist invulnerable slash state (`modifier_ember_spirit_sleight_of_fist_caster`).
    pub const SLEIGHT_OF_FIST_CASTER: EffectId = EffectId(777);
    /// Ember Spirit's Flame Guard Magical barrier and burn (`modifier_ember_spirit_flame_guard`).
    pub const FLAME_GUARD: EffectId = EffectId(778);
    /// Ember Spirit's Activate Fire Remnant invulnerable dash (`modifier_ember_spirit_fire_remnant`).
    pub const FIRE_REMNANT_DASH: EffectId = EffectId(779);
    /// Ember Spirit's Immolation burn indicator (`modifier_ember_spirit_immolation_debuff`).
    pub const IMMOLATION_DEBUFF: EffectId = EffectId(780);
    /// Void Spirit's Aether Remnant pull disable (`modifier_void_spirit_aether_remnant_pull`).
    pub const AETHER_REMNANT_PULL: EffectId = EffectId(781);
    /// Void Spirit's Dissimilate banish phase (`modifier_void_spirit_dissimilate_phase`).
    pub const DISSIMILATE_PHASE: EffectId = EffectId(782);
    /// Void Spirit's Dissimilate L25L root (`modifier_void_spirit_dissimilate_root`).
    pub const DISSIMILATE_ROOT: EffectId = EffectId(783);
    /// Void Spirit's Resonant Pulse Physical barrier (`modifier_void_spirit_resonant_pulse_physical_buff`).
    pub const RESONANT_PULSE_BARRIER: EffectId = EffectId(784);
    /// Void Spirit's Resonant Pulse Scepter silence (`modifier_void_spirit_resonant_pulse_silence`).
    pub const RESONANT_PULSE_SILENCE: EffectId = EffectId(785);
    /// Void Spirit's Astral Step Void Mark slow and delayed detonation (`modifier_void_spirit_astral_step_debuff`).
    pub const ASTRAL_STEP_DEBUFF: EffectId = EffectId(786);
    /// Phoenix's Icarus Dive flight state (`modifier_phoenix_icarus_dive`).
    pub const ICARUS_DIVE: EffectId = EffectId(787);
    /// Phoenix's Icarus Dive Magical DoT and movement slow (`modifier_phoenix_icarus_dive_burn`).
    pub const ICARUS_DIVE_BURN: EffectId = EffectId(788);
    /// Phoenix's Fire Spirits active charge counter (`modifier_phoenix_fire_spirit_count`).
    pub const FIRE_SPIRIT_COUNT: EffectId = EffectId(789);
    /// Phoenix's Fire Spirits Magical DoT and attack speed slow (`modifier_phoenix_fire_spirit_burn`).
    pub const FIRE_SPIRIT_BURN: EffectId = EffectId(790);
    /// Phoenix's active Sun Ray beam state (`modifier_phoenix_sun_ray`).
    pub const SUN_RAY: EffectId = EffectId(791);
    /// Phoenix's Dying Light innate missing-HP burn aura (`modifier_phoenix_dying_light_debuff`).
    pub const DYING_LIGHT_DEBUFF: EffectId = EffectId(792);
    /// Phoenix's Supernova hidden/invulnerable state for Phoenix and Scepter ally (`modifier_phoenix_supernova_hiding`).
    pub const SUPERNOVA_HIDING: EffectId = EffectId(793);
    /// Phoenix's Supernova Sun egg unit aura (`modifier_phoenix_sun`).
    pub const PHOENIX_SUN: EffectId = EffectId(794);
    /// Phoenix's Supernova Sun burn debuff (`modifier_phoenix_sun_debuff`).
    pub const PHOENIX_SUN_DEBUFF: EffectId = EffectId(795);
    /// Pangolier's Swashbuckle brief slow debuff (`modifier_pangolier_swashbuckle_slow`).
    pub const SWASHBUCKLE_SLOW: EffectId = EffectId(796);
    /// Pangolier's Shield Crash airborne hop state (`modifier_pangolier_shield_crash_jump`).
    pub const SHIELD_CRASH_JUMP: EffectId = EffectId(797);
    /// Pangolier's Shield Crash all-damage barrier (`modifier_pangolier_shield_crash_buff`).
    pub const SHIELD_CRASH_BUFF: EffectId = EffectId(798);
    /// Pangolier's Lucky Shot armor reduction and attack speed slow (`modifier_pangolier_luckyshot_disarm`).
    pub const LUCKY_SHOT: EffectId = EffectId(799);
    /// Pangolier's Rolling Thunder debuff-immune roll state (`modifier_pangolier_gyroshell`).
    pub const GYROSHELL: EffectId = EffectId(800);
    /// Pangolier's Rolling Thunder / Roll Up stun debuff (`modifier_pangolier_gyroshell_stunned`).
    pub const GYROSHELL_STUNNED: EffectId = EffectId(801);
    /// Pangolier's Roll Up debuff-immune stationary ball state (`modifier_pangolier_rollup`).
    pub const ROLLUP: EffectId = EffectId(802);
    /// Pangolier's Fortune Favors the Bold enemy aura debuff (`modifier_pangolier_fortune_favors_the_bold_effect`).
    pub const FORTUNE_FAVORS_THE_BOLD: EffectId = EffectId(803);
    /// Marci's Dispose airborne toss motion (`modifier_marci_grapple_victim_motion`).
    pub const MARCI_DISPOSE_MOTION: EffectId = EffectId(804);
    /// Marci's Dispose landing movement slow (`modifier_marci_dispose_debuff`).
    pub const MARCI_DISPOSE_SLOW: EffectId = EffectId(805);
    /// Marci's Rebound allied movement speed buff (`modifier_marci_companion_run_ally_movespeed`).
    pub const MARCI_REBOUND_SPEED: EffectId = EffectId(806);
    /// Marci's Bodyguard allied protection buff (`modifier_marci_bodyguarded`).
    pub const MARCI_BODYGUARDED: EffectId = EffectId(807);
    /// Marci's Bodyguard shared all-damage barrier (`modifier_marci_bodyguard_barrier`).
    pub const MARCI_BODYGUARD_BARRIER: EffectId = EffectId(808);
    /// Marci's Unleash active transformation (`modifier_marci_unleash`).
    pub const MARCI_UNLEASH: EffectId = EffectId(809);
    /// Marci's Unleash Fury attack speed burst (`modifier_marci_unleash_flurry`).
    pub const MARCI_UNLEASH_FLURRY: EffectId = EffectId(810);
    /// Marci's Unleash cooldown between Fury combos (`modifier_marci_unleash_flurry_cooldown`).
    pub const MARCI_UNLEASH_FLURRY_CD: EffectId = EffectId(811);
    /// Marci's Unleash pulse movement and attack slow (`modifier_marci_unleash_flurry_pulse_debuff`).
    pub const MARCI_UNLEASH_PULSE_DEBUFF: EffectId = EffectId(812);
    /// Marci's Scepter Unleash pulse silence (`modifier_marci_unleash_pulse_silence`).
    pub const MARCI_UNLEASH_PULSE_SILENCE: EffectId = EffectId(813);
    /// Grimstroke's Stroke of Fate movement slow (`modifier_grimstroke_dark_artistry_slow`).
    pub const STROKE_OF_FATE_SLOW: EffectId = EffectId(814);
    /// Grimstroke's Phantom's Embrace silence and DoT (`modifier_grimstroke_ink_creature_debuff`).
    pub const PHANTOMS_EMBRACE_DEBUFF: EffectId = EffectId(815);
    /// Grimstroke's Ink Swell allied speed and tendril buff (`modifier_grimstroke_spirit_walk_buff`).
    pub const INK_SWELL_BUFF: EffectId = EffectId(816);
    /// Grimstroke's Dark Portrait debuff-immune illusion buff (`modifier_grimstroke_dark_portrait_buff`).
    pub const DARK_PORTRAIT_BUFF: EffectId = EffectId(817);
    /// Grimstroke's Soulbind leash (`modifier_grimstroke_soul_chain`).
    pub const SOULBIND: EffectId = EffectId(818);
    /// Grimstroke's Ink Trail reveal and damage reduction debuff (`modifier_grimstroke_ink_trail_debuff`).
    pub const INK_TRAIL_DEBUFF: EffectId = EffectId(819);
    /// Monkey King's Boundless Strike stun (`modifier_monkey_king_boundless_strike_stun`).
    pub const BOUNDLESS_STRIKE_STUN: EffectId = EffectId(820);
    /// Monkey King's Tree Dance perch (`modifier_monkey_king_bounce_perch`).
    pub const TREE_DANCE_PERCH: EffectId = EffectId(821);
    /// Monkey King's Tree Dance unperched stun when tree is felled (`modifier_monkey_king_unperched_stunned`).
    pub const TREE_DANCE_UNPERCHED_STUN: EffectId = EffectId(822);
    /// Monkey King's Primal Spring slow (`modifier_monkey_king_spring_slow`).
    pub const PRIMAL_SPRING_SLOW: EffectId = EffectId(823);
    /// Monkey King's Jingu Mastery stack counter on enemy hero (`modifier_monkey_king_quadruple_tap_counter`).
    pub const JINGU_MASTERY_COUNTER: EffectId = EffectId(824);
    /// Monkey King's Jingu Mastery empowered charges buff (`modifier_monkey_king_quadruple_tap_bonuses`).
    pub const JINGU_MASTERY_BUFF: EffectId = EffectId(825);
    /// Monkey King's Mischief disguise (`modifier_monkey_king_transform`).
    pub const MISCHIEF_TRANSFORM: EffectId = EffectId(826);
    /// Monkey King's Wukong's Command bonus armor while inside the ring (`modifier_monkey_king_fur_army_bonus_damage`).
    pub const WUKONGS_COMMAND_BUFF: EffectId = EffectId(827);
    /// Monkey King's Wukong's Command invulnerable soldier marker (`modifier_monkey_king_fur_army_soldier`).
    pub const WUKONGS_COMMAND_SOLDIER: EffectId = EffectId(828);
    /// Troll Warlord's Switch Stance melee form (`modifier_troll_warlord_berserkers_rage`).
    pub const TROLL_MELEE_STANCE: EffectId = EffectId(829);
    /// Troll Warlord's Berserker's Rage melee ensnare root (`modifier_troll_warlord_berserkers_rage_ensnare`).
    pub const BERSERKERS_RAGE_ENSNARE: EffectId = EffectId(830);
    /// Troll Warlord's Berserker's Rage ranged maim slow (`modifier_troll_warlord_berserkers_rage_maim`).
    pub const BERSERKERS_RAGE_MAIM: EffectId = EffectId(831);
    /// Troll Warlord's Whirling Axes (Ranged) movement slow (`modifier_troll_warlord_whirling_axes_slow`).
    pub const WHIRLING_AXES_SLOW: EffectId = EffectId(832);
    /// Troll Warlord's Whirling Axes (Melee) blind (`modifier_troll_warlord_whirling_axes_blind`).
    pub const WHIRLING_AXES_BLIND: EffectId = EffectId(833);
    /// Troll Warlord's Fervor attack speed stacks (`modifier_troll_warlord_fervor_stacks`).
    pub const FERVOR_STACKS: EffectId = EffectId(834);
    /// Troll Warlord's Battle Trance self buff (`modifier_troll_warlord_battle_trance`).
    pub const BATTLE_TRANCE: EffectId = EffectId(835);
    /// Troll Warlord's Battle Trance L20 allied attack speed buff (`modifier_troll_warlord_battle_trance_ally`).
    pub const BATTLE_TRANCE_ALLY: EffectId = EffectId(836);
    /// Phantom Lancer's Spirit Lance movement speed slow (`modifier_phantom_lancer_spirit_lance`).
    pub const SPIRIT_LANCE_SLOW: EffectId = EffectId(837);
    /// Phantom Lancer's Doppelganger out-of-world banish (`modifier_phantom_lancer_doppelwalk_phase`).
    pub const DOPPELGANGER_PHASE: EffectId = EffectId(838);
    /// Phantom Lancer's Phantom Rush speed and evasion boost (`modifier_phantom_lancer_phantom_edge_boost`).
    pub const PHANTOM_RUSH_BOOST: EffectId = EffectId(839);
    /// Phantom Lancer's Shard Juxtapose invisibility (`modifier_phantom_lancer_juxtapose_invisibility`).
    pub const JUXTAPOSE_INVIS: EffectId = EffectId(840);
    /// Phantom Lancer's Illusory Armaments innate buff (`modifier_phantom_lancer_illusory_armaments`).
    pub const ILLUSORY_ARMAMENTS_BUFF: EffectId = EffectId(841);
    /// Terrorblade's Reflection movement and attack speed slow (`modifier_terrorblade_reflection_slow`).
    pub const REFLECTION_SLOW: EffectId = EffectId(842);
    /// Terrorblade's Reflection invulnerable illusion marker (`modifier_terrorblade_reflection_invulnerability`).
    pub const REFLECTION_ILLUSION: EffectId = EffectId(843);
    /// Terrorblade's Metamorphosis ranged demon form (`modifier_terrorblade_metamorphosis`).
    pub const METAMORPHOSIS: EffectId = EffectId(844);
    /// Terrorblade's Demon Zeal berserk buff (`modifier_terrorblade_demon_zeal`).
    pub const DEMON_ZEAL: EffectId = EffectId(845);
    /// Terrorblade's Terror Wave fear debuff (`modifier_terrorblade_fear`).
    pub const TERROR_WAVE_FEAR: EffectId = EffectId(846);
    /// Terrorblade's Dark Unity nearby-illusion damage aura (`modifier_terrorblade_dark_unity`).
    pub const DARK_UNITY: EffectId = EffectId(847);
    pub const NAGA_EELSKIN: EffectId = EffectId(848);
    pub const MIRROR_IMAGE_INVULN: EffectId = EffectId(849);
    pub const ENSNARE: EffectId = EffectId(850);
    pub const REEL_IN: EffectId = EffectId(851);
    pub const RIP_TIDE: EffectId = EffectId(852);
    pub const SONG_OF_THE_SIREN_AURA: EffectId = EffectId(853);
    pub const SONG_OF_THE_SIREN: EffectId = EffectId(854);
    pub const SONG_OF_THE_SIREN_HEALING: EffectId = EffectId(855);
    pub const PACK_HUNTER_MARKED: EffectId = EffectId(856);
    pub const LYCAN_WOLF: EffectId = EffectId(857);
    pub const LYCAN_WOLF_INVIS: EffectId = EffectId(858);
    pub const HOWL: EffectId = EffectId(859);
    pub const FERAL_IMPULSE: EffectId = EffectId(860);
    pub const SHAPESHIFT: EffectId = EffectId(861);
    pub const SHAPESHIFT_SPEED: EffectId = EffectId(862);
    pub const WOLF_BITE: EffectId = EffectId(863);
    pub const LYCAN_WOLF_HIGHTAIL: EffectId = EffectId(864);
    pub const LYCAN_WOLF_CRIPPLE: EffectId = EffectId(865);
    pub const LYCAN_WOLF_FADE: EffectId = EffectId(866);
    pub const SHAPESHIFT_TRANSFORM: EffectId = EffectId(867);
    /// Beastmaster's Wild Axes stacking damage amplification debuff (`modifier_beastmaster_axe_stack_counter`).
    pub const WILD_AXES_AMP: EffectId = EffectId(868);
    /// Beastmaster's Razorback Boar poison slow (`modifier_beastmaster_boar_poison_effect`).
    pub const BOAR_POISON: EffectId = EffectId(869);
    /// Beastmaster's Raptor dive root (`modifier_beastmaster_hawk_dive_root`).
    pub const RAPTOR_ROOT: EffectId = EffectId(870);
    /// Beastmaster's Inner Beast attack speed aura (`modifier_beastmaster_inner_beast`).
    pub const INNER_BEAST: EffectId = EffectId(871);
    /// Beastmaster's Thunderhide Drum stacking aura (`modifier_beastmaster_thunderhide_drum_aura`).
    pub const THUNDERHIDE_DRUM: EffectId = EffectId(872);
    /// Beastmaster's Thunderhide Slam slow (`modifier_beastmaster_thunderhide_slam`).
    pub const THUNDERHIDE_SLAM: EffectId = EffectId(873);
    /// Beastmaster's Primal Roar secondary target slow (`modifier_beastmaster_primal_roar_slow`).
    pub const PRIMAL_ROAR_SLOW: EffectId = EffectId(874);
    /// Beastmaster's Primal Roar caster and unit haste (`modifier_beastmaster_primal_roar_speed`).
    pub const PRIMAL_ROAR_SPEED: EffectId = EffectId(875);
    /// Broodmother's Insatiable Hunger damage and lifesteal buff (`modifier_broodmother_insatiable_hunger`).
    pub const INSATIABLE_HUNGER: EffectId = EffectId(876);
    /// Broodmother's Spin Web unobstructed movement and haste buff (`modifier_broodmother_spin_web`).
    pub const SPIN_WEB: EffectId = EffectId(877);
    /// Broodmother's Incapacitating Bite slow and miss debuff (`modifier_broodmother_incapacitating_bite_orb`).
    pub const INCAPACITATING_BITE: EffectId = EffectId(878);
    /// Broodmother's Spinner's Snare root and magical DoT (`modifier_broodmother_sticky_snare_root`).
    pub const STICKY_SNARE_ROOT: EffectId = EffectId(879);
    /// Broodmother's Spider's Milk heal-over-time buff (`modifier_broodmother_spiders_milk_heal`).
    pub const SPIDERS_MILK_HEAL: EffectId = EffectId(880);
    /// Broodmother's Spawn Spiderlings spawn-on-death debuff (`modifier_broodmother_spawn_spiderlings`).
    pub const SPAWN_SPIDERLINGS: EffectId = EffectId(881);
    /// Broodmother's Spawn Spiderlings movement slow (`modifier_broodmother_spawn_spiderlings_slow`).
    pub const SPAWN_SPIDERLINGS_SLOW: EffectId = EffectId(882);
    /// Broodmother's Spiderling Poison Sting slow (`modifier_broodmother_poison_sting_debuff`).
    pub const SPIDERLING_POISON_STING: EffectId = EffectId(883);
    /// Broodmother's Spiderling Spawn Spiderite debuff (`modifier_broodmother_spawn_spiderite_debuff`).
    pub const SPAWN_SPIDERITE_DEBUFF: EffectId = EffectId(884);
    /// Techies' Sticky Bomb latch slow (`modifier_techies_sticky_bomb_slow`).
    pub const STICKY_BOMB_SLOW: EffectId = EffectId(885);
    /// Techies' Sticky Bomb post-explosion secondary slow (`modifier_techies_sticky_bomb_slow_secondary`).
    pub const STICKY_BOMB_SLOW_SECONDARY: EffectId = EffectId(886);
    /// Techies' Reactive Tazer active buff (`modifier_techies_reactive_tazer`).
    pub const REACTIVE_TAZER: EffectId = EffectId(887);
    /// Techies' Reactive Tazer disarm debuff (`modifier_techies_reactive_tazer_disarmed`).
    pub const REACTIVE_TAZER_DISARMED: EffectId = EffectId(888);
    /// Techies' Blast Off! mid-air leap state (`modifier_techies_suicide_leap`).
    pub const BLAST_OFF_LEAP: EffectId = EffectId(889);
    /// Techies' Proximity Mine invisibility (`modifier_techies_land_mine`).
    pub const PROXIMITY_MINE: EffectId = EffectId(890);
    /// Techies' Proximity Mine magic resistance reduction debuff (`modifier_techies_land_mine_burn`).
    pub const PROXIMITY_MINE_BURN: EffectId = EffectId(891);
    /// Tinker's Laser 100% blind debuff (`modifier_tinker_laser_blind`).
    pub const TINKER_LASER_BLIND: EffectId = EffectId(892);
    /// Tinker's Scepter Shrink Ray max HP reduction stacks (`modifier_tinker_shrink_ray`).
    pub const TINKER_SHRINK_RAY: EffectId = EffectId(893);
    /// Tinker's Scepter March of the Machines ally heal over time (`modifier_tinker_repair_bots`).
    pub const TINKER_REPAIR_BOTS: EffectId = EffectId(894);
    /// Tinker's Warp Flare range reduction and movement slow debuff (`modifier_tinker_warp_grenade`).
    pub const TINKER_WARP_GRENADE: EffectId = EffectId(895);
    /// Tinker's Rearm active channel indicator (`modifier_tinker_rearm`).
    pub const TINKER_REARM: EffectId = EffectId(896);
    /// Keeper of the Light's Blinding Light miss chance debuff (`modifier_keeper_of_the_light_blinding_light`).
    pub const BLINDING_LIGHT: EffectId = EffectId(897);
    /// Keeper of the Light's Solar Bind magic resistance reduction and movement slow (`modifier_keeper_of_the_light_radiant_bind`).
    pub const SOLAR_BIND: EffectId = EffectId(898);
    /// Keeper of the Light's Spirit Form active transformation (`modifier_keeper_of_the_light_spirit_form`).
    pub const SPIRIT_FORM: EffectId = EffectId(899);
    /// Keeper of the Light's Will-O-Wisp hypnosis (`modifier_keeper_of_the_light_will_o_wisp`).
    pub const WILL_O_WISP: EffectId = EffectId(900);
    /// Keeper of the Light's Will-O-Wisp Ignis Fatuus beacon marker (`modifier_keeper_of_the_light_will_o_wisp_beacon`).
    pub const WILL_O_WISP_BEACON: EffectId = EffectId(901);
    /// Elder Titan's Echo Stomp sleep (`modifier_elder_titan_echo_stomp`).
    pub const ECHO_STOMP_SLEEP: EffectId = EffectId(902);
    /// Elder Titan's Astral Spirit returning hero buff (`modifier_elder_titan_ancestral_spirit_buff`).
    pub const ANCESTRAL_SPIRIT_BUFF: EffectId = EffectId(903);
    /// Elder Titan's Aghanim's Scepter Astral Spirit debuff immunity (`modifier_elder_titan_ancestral_spirit_immunity`).
    pub const ANCESTRAL_SPIRIT_IMMUNITY: EffectId = EffectId(904);
    /// Elder Titan's Natural Order base armor reduction aura (`modifier_elder_titan_natural_order_armor`).
    pub const NATURAL_ORDER_ARMOR: EffectId = EffectId(905);
    /// Elder Titan's Natural Order base magic resistance reduction aura (`modifier_elder_titan_natural_order_magic_resistance`).
    pub const NATURAL_ORDER_MAGIC_RESIST: EffectId = EffectId(906);
    /// Elder Titan's Earth Splitter movement slow (`modifier_elder_titan_earth_splitter`).
    pub const EARTH_SPLITTER: EffectId = EffectId(907);
    /// Ringmaster Tame the Beasts fear debuff (`modifier_ringmaster_tame_the_beasts_fear`).
    pub const RINGMASTER_WHIP_FEAR: EffectId = EffectId(908);
    /// Ringmaster Tame the Beasts channeling buff (`modifier_ringmaster_tame_the_beasts`).
    pub const RINGMASTER_WHIP_CHANNEL: EffectId = EffectId(909);
    /// Ringmaster Escape Act box buff (`modifier_ringmaster_the_box_buff`).
    pub const RINGMASTER_ESCAPE_ACT: EffectId = EffectId(910);
    /// Ringmaster Impalement Arts bleed DoT (`modifier_ringmaster_impalement_bleed`).
    pub const RINGMASTER_IMPALEMENT_BLEED: EffectId = EffectId(911);
    /// Ringmaster Impalement Arts slow (`modifier_ringmaster_impalement_slow`).
    pub const RINGMASTER_IMPALEMENT_SLOW: EffectId = EffectId(912);
    /// Ringmaster Spotlight miss/reveal debuff (`modifier_ringmaster_spotlight_debuff`).
    pub const RINGMASTER_SPOTLIGHT_DEBUFF: EffectId = EffectId(913);
    /// Ringmaster Wheel of Wonder mesmerize (`modifier_ringmaster_wheel_mesmerize_facing`).
    pub const RINGMASTER_WHEEL_MESMERIZE: EffectId = EffectId(914);
    /// Ringmaster Wheel of Wonder aura slow (`modifier_ringmaster_wheel_debuff`).
    pub const RINGMASTER_WHEEL_SLOW: EffectId = EffectId(915);
    /// Ringmaster Strongman Tonic strength buff (`modifier_ringmaster_strongman_tonic_buff`).
    pub const RINGMASTER_STRONGMAN_TONIC: EffectId = EffectId(916);
    /// Ringmaster Whoopee Cushion slow (`modifier_ringmaster_whoopee_cushion_debuff`).
    pub const RINGMASTER_WHOOPEE_CUSHION_SLOW: EffectId = EffectId(917);
    /// Ringmaster Unicycle mount buff (`modifier_ringmaster_unicycle_movement`).
    pub const RINGMASTER_UNICYCLE: EffectId = EffectId(918);
    /// Ringmaster Dark Carnival Souvenir charge counter (`modifier_ringmaster_souvenir_charges`).
    pub const RINGMASTER_SOUVENIR_CHARGES: EffectId = EffectId(919);
    /// Largo Catchy Lick dispel/kill health regen buff (`modifier_largo_catchy_lick_buff`).
    pub const LARGO_CATCHY_LICK_BUFF: EffectId = EffectId(920);
    /// Largo Frogstomp movement slow (`modifier_largo_frogstomp_debuff`).
    pub const LARGO_FROGSTOMP_SLOW: EffectId = EffectId(921);
    /// Largo Croak of Genius ally buff (`modifier_largo_croak_of_genius_buff`).
    pub const LARGO_CROAK_OF_GENIUS_BUFF: EffectId = EffectId(922);
    /// Largo Croak of Genius reverberation DoT (`modifier_largo_croak_of_genius_debuff`).
    pub const LARGO_CROAK_OF_GENIUS_DEBUFF: EffectId = EffectId(923);
    /// Largo Amphibian Rhapsody active stance (`modifier_largo_amphibian_rhapsody_self`).
    pub const LARGO_AMPHIBIAN_RHAPSODY: EffectId = EffectId(924);
    /// Largo Groovin' stack buff (`modifier_largo_groovin`).
    pub const LARGO_GROOVIN: EffectId = EffectId(925);
    /// Largo Groovin' allied armor aura buff (`modifier_largo_amphibian_rhapsody_ambient_buff`).
    pub const LARGO_GROOVIN_ALLY_ARMOR: EffectId = EffectId(926);
    /// Largo Bullbelly Blitz attack/spell amp buff (`modifier_largo_song_attack_burst`).
    pub const LARGO_FIGHT_SONG_BUFF: EffectId = EffectId(927);
    /// Largo Hotfeet Hustle movement speed buff (`modifier_largo_song_speed_burst`).
    pub const LARGO_DOUBLE_TIME_BUFF: EffectId = EffectId(928);
    /// Largo Hotfeet Hustle slow resistance buff (`modifier_largo_song_speed_burst_slowres`).
    pub const LARGO_DOUBLE_TIME_SLOWRES: EffectId = EffectId(929);
    /// Oracle's Fortune's End root (`modifier_oracle_fortunes_end_purge`).
    pub const ORACLE_FORTUNES_END: EffectId = EffectId(930);
    /// Oracle's Fate's Edict disarm or 100% magic resistance (`modifier_oracle_fates_edict`).
    pub const ORACLE_FATES_EDICT: EffectId = EffectId(931);
    /// Oracle's Purifying Flames periodic heal (`modifier_oracle_purifying_flames`).
    pub const ORACLE_PURIFYING_FLAMES: EffectId = EffectId(932);
    /// Oracle's Rain of Destiny heal amplification shift (`modifier_oracle_rain_of_destiny`).
    pub const ORACLE_RAIN_OF_DESTINY: EffectId = EffectId(933);
    /// Oracle's False Promise damage and healing delay (`modifier_oracle_false_promise_timer`).
    pub const ORACLE_FALSE_PROMISE: EffectId = EffectId(934);
    /// Oracle's Prognosticate innate marker (`modifier_oracle_prognosticate`).
    pub const ORACLE_PROGNOSTICATE: EffectId = EffectId(935);
    /// Oracle's Diviner's Deck: Death (+40% spell amp) (`modifier_oracle_diviners_deck_death`).
    pub const ORACLE_DECK_DEATH: EffectId = EffectId(936);
    /// Oracle's Diviner's Deck: The Fool (+100% gold gain) (`modifier_oracle_diviners_deck_the_fool`).
    pub const ORACLE_DECK_THE_FOOL: EffectId = EffectId(937);
    /// Oracle's Diviner's Deck: The World (+150% intelligence) (`modifier_oracle_diviners_deck_the_world`).
    pub const ORACLE_DECK_THE_WORLD: EffectId = EffectId(938);
    /// Oracle's Diviner's Deck: The Lovers (+40% heal amp) (`modifier_oracle_diviners_deck_the_lovers`).
    pub const ORACLE_DECK_THE_LOVERS: EffectId = EffectId(939);
    /// Oracle's Diviner's Deck: The Tower (400 damage barrier) (`modifier_oracle_diviners_deck_the_tower`).
    pub const ORACLE_DECK_THE_TOWER: EffectId = EffectId(940);
    /// Io's Tether active link on Io (`modifier_wisp_tether`).
    pub const WISP_TETHER: EffectId = EffectId(941);
    /// Io's Tether bonus movement speed on tethered ally (`modifier_wisp_tether_haste`).
    pub const WISP_TETHER_HASTE: EffectId = EffectId(942);
    /// Io's Tether beam enemy move and attack slow (`modifier_wisp_tether_slow`).
    pub const WISP_TETHER_SLOW: EffectId = EffectId(943);
    /// Io's active Spirits orbit buff (`modifier_wisp_spirits`).
    pub const WISP_SPIRITS: EffectId = EffectId(944);
    /// Io's Scepter Spirits enemy hero slow (`modifier_wisp_spirits_slow`).
    pub const WISP_SPIRITS_SLOW: EffectId = EffectId(945);
    /// Io's Overcharge attack speed, spell amp, and % max-HP regen (`modifier_wisp_overcharge`).
    pub const WISP_OVERCHARGE: EffectId = EffectId(946);
    /// Io's Relocate return timer (`modifier_wisp_relocate_return`).
    pub const WISP_RELOCATE_RETURN: EffectId = EffectId(947);
    /// Fate's Edict's dispellable allied magic resistance.
    pub const ORACLE_FATES_EDICT_RESISTANCE: EffectId = EffectId(948);
    /// Earth Spirit's Boulder Smash movement slow (`modifier_earth_spirit_boulder_smash_debuff`).
    pub const BOULDER_SMASH_SLOW: EffectId = EffectId(949);
    /// Earth Spirit's Rolling Boulder invulnerable roll state (`modifier_earth_spirit_rolling_boulder_caster`).
    pub const ROLLING_BOULDER_CASTER: EffectId = EffectId(950);
    /// Earth Spirit's Geomagnetic Grip silence (`modifier_earth_spirit_geomagnetic_grip_debuff`).
    pub const GEOMAGNETIC_GRIP_SILENCE: EffectId = EffectId(951);
    /// Earth Spirit's Stone Remnant innate bonus attack damage (`modifier_earth_spirit_stone_caller_buff`).
    pub const STONE_CALLER_BUFF: EffectId = EffectId(952);
    /// Earth Spirit's Enchant Remnant petrification (`modifier_earth_spirit_petrify`).
    pub const EARTH_SPIRIT_PETRIFIED: EffectId = EffectId(953);
    /// Earth Spirit's Magnetize DoT debuff (`modifier_earth_spirit_magnetize`).
    pub const EARTH_SPIRIT_MAGNETIZE: EffectId = EffectId(954);
    /// Earth Spirit's L25 self-Magnetize aura (`modifier_earth_spirit_magnetize_self`).
    pub const EARTH_SPIRIT_MAGNETIZE_SELF: EffectId = EffectId(955);
    /// Visage's Grave Chill speed buff (`modifier_visage_grave_chill_buff`).
    pub const GRAVE_CHILL_BUFF: EffectId = EffectId(956);
    /// Visage's Grave Chill speed debuff (`modifier_visage_grave_chill_debuff`).
    pub const GRAVE_CHILL_DEBUFF: EffectId = EffectId(957);
    /// Visage's Gravekeeper's Cloak damage reduction layers (`modifier_visage_gravekeepers_cloak`).
    pub const GRAVEKEEPERS_CLOAK: EffectId = EffectId(958);
    /// Visage's Gravekeeper's Cloak aura on Familiars (`modifier_visage_gravekeepers_cloak_aura`).
    pub const GRAVEKEEPERS_CLOAK_AURA: EffectId = EffectId(959);
    /// Visage's Shard self-cast Stone Form (`modifier_visage_stone_form_self_cast`).
    pub const VISAGE_STONE_FORM: EffectId = EffectId(960);
    /// Visage's Silent as the Grave flight/invis buff (`modifier_visage_silent_as_the_grave`).
    pub const SILENT_AS_THE_GRAVE: EffectId = EffectId(961);
    /// Visage's Silent as the Grave bonus damage (`modifier_visage_silent_as_the_grave_bonus`).
    pub const SILENT_AS_THE_GRAVE_BONUS: EffectId = EffectId(962);
    /// Visage Familiar's Stone Form invulnerability and regen (`modifier_visage_summon_familiars_stone_form_buff`).
    pub const FAMILIAR_STONE_FORM: EffectId = EffectId(963);
    /// Visage L20 talent stacking armor reduction (`modifier_visage_armor_reduction`).
    pub const VISAGE_ARMOR_REDUCTION: EffectId = EffectId(964);
    /// Enchant Remnant on an enemy hero.
    pub const EARTH_SPIRIT_PETRIFIED_ENEMY: EffectId = EffectId(965);
    /// Tormentor's Unyielding Shield (`modifier_miniboss_unyielding_shield`).
    pub const MINIBOSS_UNYIELDING_SHIELD: EffectId = EffectId(966);
    /// Tormentor's Reflect (`modifier_miniboss_reflect`).
    pub const MINIBOSS_REFLECT: EffectId = EffectId(967);
    /// Tormentor's post-death Alleviation regen aura (`modifier_miniboss_alleviation_active`).
    pub const MINIBOSS_ALLEVIATION_ACTIVE: EffectId = EffectId(968);
    /// Tormentor's The Shining aura (`modifier_miniboss_radiance`).
    pub const MINIBOSS_RADIANCE: EffectId = EffectId(969);
    /// Quas orb instances and the Strength of its level (`modifier_invoker_quas_instance`).
    pub const INVOKER_QUAS_INSTANCE: EffectId = EffectId(970);
    /// Wex orb instances and the Agility of its level (`modifier_invoker_wex_instance`).
    pub const INVOKER_WEX_INSTANCE: EffectId = EffectId(971);
    /// Exort orb instances and the Intelligence of its level (`modifier_invoker_exort_instance`).
    pub const INVOKER_EXORT_INSTANCE: EffectId = EffectId(972);
    /// Cold Snap's freeze trigger (`modifier_invoker_cold_snap`).
    pub const COLD_SNAP: EffectId = EffectId(973);
    /// Ghost Walk's invisibility, speed change and regeneration (`modifier_invoker_ghost_walk_self`).
    pub const GHOST_WALK: EffectId = EffectId(974);
    /// Ghost Walk's enemy slow aura (`modifier_invoker_ghost_walk_enemy`).
    pub const GHOST_WALK_SLOW: EffectId = EffectId(975);
    /// Tornado's lift (`modifier_invoker_tornado`).
    pub const INVOKER_TORNADO: EffectId = EffectId(976);
    /// Alacrity's attack speed and damage (`modifier_invoker_alacrity`).
    pub const ALACRITY: EffectId = EffectId(977);
    /// Chaos Meteor's lingering burn (`modifier_invoker_chaos_meteor_burn`).
    pub const CHAOS_METEOR_BURN: EffectId = EffectId(978);
    /// Ice Wall's slow (`modifier_invoker_ice_wall_slow_debuff`).
    pub const ICE_WALL_SLOW: EffectId = EffectId(979);
    /// Melting Strike's stacking armor loss (`modifier_forged_spirit_melting_strike_debuff`).
    pub const MELTING_STRIKE: EffectId = EffectId(980);
    /// Deafening Blast's disarm (`modifier_invoker_deafening_blast_disarm`).
    pub const DEAFENING_BLAST_DISARM: EffectId = EffectId(981);
    /// Kez's Sai stance (`modifier_kez_sai_stance`): its attack range and Base Attack Time.
    pub const KEZ_SAI_STANCE: EffectId = EffectId(982);
    /// Damage after switching to the Katana (`modifier_kez_switch_weapons_katana_bonus`).
    pub const KEZ_KATANA_SWAP: EffectId = EffectId(983);
    /// Movement speed after switching to the Sai (`modifier_kez_switch_weapons_sai_bonus`).
    pub const KEZ_SAI_SWAP: EffectId = EffectId(984);
    /// Echo Slash's brief slow (`modifier_kez_echo_slash_tag_slow`).
    pub const ECHO_SLASH_SLOW: EffectId = EffectId(985);
    /// Grappling Claw's slow (`modifier_kez_grappling_claw_debuff`).
    pub const GRAPPLING_CLAW_SLOW: EffectId = EffectId(986);
    /// Kazurai Katana's bleed (`modifier_kez_kazurai_katana_bleed`).
    pub const KAZURAI_BLEED: EffectId = EffectId(987);
    /// Raptor Dance's invulnerable strikes (`modifier_kez_raptor_dance`).
    pub const RAPTOR_DANCE: EffectId = EffectId(988);
    /// Falcon Rush's echoing attacks (`modifier_kez_falcon_rush`).
    pub const FALCON_RUSH: EffectId = EffectId(989);
    /// Talon Toss's silence (`modifier_kez_talon_toss_silence`).
    pub const TALON_TOSS_SILENCE: EffectId = EffectId(990);
    /// Shodo Sai's vulnerability mark (`modifier_kez_shodo_sai_mark`).
    pub const SHODO_SAI_MARK: EffectId = EffectId(991);
    /// Shodo Sai's parry stance (`modifier_kez_shodo_sai_parry`).
    pub const SHODO_SAI_PARRY: EffectId = EffectId(992);
    /// Raven's Veil's invisibility and speed (`modifier_kez_ravens_veil_buff`).
    pub const RAVENS_VEIL: EffectId = EffectId(993);
    /// Raven's Veil's brief loss of vision (`modifier_kez_ravens_veil_blind`).
    pub const RAVENS_VEIL_BLIND: EffectId = EffectId(994);
    /// Waveform's invulnerable surge (`modifier_morphling_waveform`).
    pub const WAVEFORM: EffectId = EffectId(995);
    /// The points Attribute Shift moved (`modifier_morphling_morph`).
    pub const ATTRIBUTE_SHIFT: EffectId = EffectId(996);
    /// Attribute Shift into Agility running (`modifier_morphling_morph_agi`).
    pub const ATTRIBUTE_SHIFT_AGI: EffectId = EffectId(997);
    /// Attribute Shift into Strength running (`modifier_morphling_morph_str`).
    pub const ATTRIBUTE_SHIFT_STR: EffectId = EffectId(998);
    /// A Morph's copied form held (`modifier_morphling_replicate_manager`).
    pub const MORPH: EffectId = EffectId(999);
    /// A unit held aloft by Telekinesis (`modifier_rubick_telekinesis`).
    pub const TELEKINESIS: EffectId = EffectId(1000);
    /// The stun around a Telekinesis landing (`modifier_rubick_telekinesis_stun`).
    pub const TELEKINESIS_STUN: EffectId = EffectId(1001);
    /// Fade Bolt's damage reduction (`modifier_rubick_fade_bolt_debuff`).
    pub const FADE_BOLT_DEBUFF: EffectId = EffectId(1002);
    /// Arcane Supremacy's cast range and spell amplification (`modifier_rubick_arcane_supremacy`).
    pub const ARCANE_SUPREMACY: EffectId = EffectId(1003);
    /// Curiosity stacks (`modifier_rubick_curiosity`).
    pub const CURIOSITY: EffectId = EffectId(1004);
    /// Arc Warden's Flux slow, silence and burn (`modifier_arc_warden_flux`).
    pub const FLUX_DEBUFF: EffectId = EffectId(1005);
    /// Arc Warden's Magnetic Field attack speed (`modifier_arc_warden_magnetic_field`).
    pub const MAGNETIC_FIELD_BUFF: EffectId = EffectId(1006);
    /// Arc Warden's Spark Wraith impact slow (`modifier_arc_warden_spark_wraith_purge`).
    pub const SPARK_WRAITH_SLOW: EffectId = EffectId(1007);
    /// Arc Warden's Tempest Double ramping slow and blind (`modifier_arc_warden_tempest_double`).
    pub const TEMPEST_DOUBLE_PENALTY: EffectId = EffectId(1008);
    /// Arc Warden's Runic Infusion attribute stacks (`modifier_arc_warden_runic_infusion`).
    pub const RUNIC_INFUSION_STACKS: EffectId = EffectId(1009);
    /// Entangle root (`modifier_lone_druid_spirit_bear_entangle_effect`).
    pub const LONE_DRUID_ENTANGLED: EffectId = EffectId(1010);
    /// The druid's empowered attacks after Entangle (`modifier_lone_druid_entangle_buff`).
    pub const LONE_DRUID_ENTANGLE_BUFF: EffectId = EffectId(1011);
    /// Savage Roar fear (`modifier_lone_druid_savage_roar`).
    pub const LONE_DRUID_SAVAGE_ROAR_FEAR: EffectId = EffectId(1012);
    /// Spirit Link movement speed (`modifier_lone_druid_spirit_link`).
    pub const LONE_DRUID_SPIRIT_LINK_SPEED: EffectId = EffectId(1013);
    /// True Form (`modifier_lone_druid_true_form`).
    pub const LONE_DRUID_TRUE_FORM: EffectId = EffectId(1014);
    /// The bear's Return channel (`modifier_lone_druid_spirit_bear_return`).
    pub const SPIRIT_BEAR_RETURN: EffectId = EffectId(1015);
    /// Chen's Penitence slow on its target (`modifier_chen_penitence`).
    pub const PENITENCE: EffectId = EffectId(1016);
    /// Chen's Penitence attack speed on allies attacking its target (`modifier_chen_penitence_attack_speed_buff`).
    pub const PENITENCE_ATTACK_SPEED: EffectId = EffectId(1017);
    /// Chen's Divine Favor regeneration aura (`modifier_chen_divine_favor_aura`).
    pub const DIVINE_FAVOR_AURA: EffectId = EffectId(1018);
    /// Chen's Divine Favor armor and heal amplification (`modifier_chen_divine_favor_armor`).
    pub const DIVINE_FAVOR: EffectId = EffectId(1019);
    /// Chen's Hand of God heal over time (`modifier_chen_hand_of_god`).
    pub const HAND_OF_GOD: EffectId = EffectId(1020);
    /// Chen's Scepter Hand of God status resistance near the channel (`modifier_chen_hand_of_god_debuff_immune`).
    pub const HAND_OF_GOD_SCEPTER: EffectId = EffectId(1021);
    /// A persuaded creep's Zealot bonuses (`modifier_chen_holy_persuasion`).
    pub const HOLY_PERSUASION: EffectId = EffectId(1022);
    /// Chen's creeps waiting to be recalled (`modifier_chen_holy_persuasion_teleport`).
    pub const HOLY_PERSUASION_TELEPORT: EffectId = EffectId(1023);
    /// Chen's Anointed Zealot (`modifier_chen_anoint`).
    pub const ANOINT: EffectId = EffectId(1024);
    /// Brewmaster's Thunder Clap slow (`modifier_brewmaster_thunder_clap`).
    pub const THUNDER_CLAP: EffectId = EffectId(1025);
    /// Brewmaster's Cinder Brew douse (`modifier_brewmaster_cinder_brew`).
    pub const CINDER_BREW: EffectId = EffectId(1026);
    /// Brewmaster's ignited Cinder Brew burn (`modifier_brewmaster_cinder_brew_ignite`).
    pub const CINDER_BREW_IGNITE: EffectId = EffectId(1027);
    /// Brewmaster's Drunken Brawler stance (`modifier_brewmaster_drunken_brawler`).
    pub const DRUNKEN_BRAWLER: EffectId = EffectId(1028);
    /// Brewmaster's Brewed Up stance amplification (`modifier_brewmaster_drunken_brawler_brewed_up`).
    pub const BREWED_UP: EffectId = EffectId(1029);
    /// Brewmaster's Liquid Courage (`modifier_brewmaster_liquid_courage`).
    pub const LIQUID_COURAGE: EffectId = EffectId(1030);
    /// The Earth Brewling's Earth Element (`modifier_brewmaster_earth_spell_immunity`).
    pub const EARTH_ELEMENT: EffectId = EffectId(1031);
    /// The Storm Brewling's Cyclone (`modifier_brewmaster_storm_cyclone`).
    pub const STORM_CYCLONE: EffectId = EffectId(1032);
    /// The Storm Brewling's Wind Walk (`modifier_brewmaster_storm_wind_walk`).
    pub const WIND_WALK: EffectId = EffectId(1033);
    /// The Fire Brewling's Permanent Phase (`modifier_brewmaster_fire_phase`).
    pub const PERMANENT_PHASE: EffectId = EffectId(1034);
    /// Meepo's Earthbind root (`modifier_meepo_earthbind`).
    pub const EARTHBIND: EffectId = EffectId(1035);
    /// Meepo's Scepter Dig stone (`modifier_meepo_petrify`).
    pub const MEEPO_PETRIFY: EffectId = EffectId(1036);
    /// Meepo's Shard Fling slow (`modifier_meepo_fling_release_slow`).
    pub const FLING_SLOW: EffectId = EffectId(1037);
    /// A Shard Meepo carrying a unit to fling (`modifier_meepo_divided_we_stand_carrier`).
    pub const FLING_CARRIER: EffectId = EffectId(1038);
    /// A unit a Shard Meepo carries (`modifier_meepo_divided_we_stand_carried`).
    pub const FLING_CARRIED: EffectId = EffectId(1039);
    /// Tango health regeneration (`modifier_tango_heal`).
    pub const TANGO_HEAL: EffectId = EffectId(1040);
    /// Balmhook ally protection barrier (`modifier_item_balmhook_protection`).
    pub const BALMHOOK_PROTECTION: EffectId = EffectId(1041);
    /// Block of Cheese barrier (`modifier_royale_with_cheese`).
    pub const ROYALE_WITH_CHEESE_SHIELD: EffectId = EffectId(1042);
    /// Seeds of Serenity active ground regeneration aura (`modifier_item_seeds_of_serenity_active`).
    pub const SEEDS_OF_SERENITY_AURA: EffectId = EffectId(1043);
    /// Echo Sabre double-strike attack speed burst (`modifier_temp_attack_speed_boosted`).
    pub const ECHO_SABRE_HASTE: EffectId = EffectId(1044);
}

/// An index into a unit's ability slots, as listed in
/// [`UnitView::abilities`](crate::UnitView::abilities).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilitySlot(pub u8);

/// One of a hero's eight talents, as Dota's talent tree draws them.
///
/// Tier `n / 2` opens at hero level 10, 15, 20 and 25; an even slot is the
/// left of its tier, an odd one the right. What each slot of a hero is comes
/// with the hero, not over the wire. A hero without talents has no slots.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TalentSlot(pub u8);

impl TalentSlot {
    /// Slots in a whole tree.
    pub const COUNT: u8 = 8;

    /// Which tier it belongs to, from zero for the level-10 tier.
    pub const fn tier(self) -> u8 {
        self.0 / 2
    }

    /// The other talent of its tier.
    pub const fn other(self) -> TalentSlot {
        TalentSlot(self.0 ^ 1)
    }
}

/// One of a hero's sixteen item slots.
///
/// Slots 0-5 are the inventory, where items work; 6-8 the backpack, where
/// they are carried inert; 9-14 the stash waiting at the home shop; 15 the
/// town portal slot, which holds Town Portal Scrolls and nothing else.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemSlot(pub u8);

impl ItemSlot {
    /// Dota's dedicated town portal slot beside the inventory: scrolls work
    /// from it and never leave it but to be read.
    pub const TOWN_PORTAL: ItemSlot = ItemSlot(15);
    /// Dota's dedicated neutral item slot: holds the hero's crafted neutral
    /// artifact and enchantment, never dropped, sold, or backpacked.
    pub const NEUTRAL: ItemSlot = ItemSlot(16);
}

/// Selects the terrain and building geometry a match is played on.
///
/// Only two maps exist: `0` (`dota`, the full Dota 2 map) and `1` (`demo`, the
/// Hero Demo map). Legacy ids `2` and `3` are permanently retired and must never
/// be reused; game modes live in [`crate::MatchRules`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MapId(pub u16);

/// What kind of thing a unit in a view is.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnitKind {
    /// A hero controlled by a player or a bot.
    Hero,
    /// A melee lane creep.
    CreepMelee,
    /// A melee lane creep carrying the flag: resistant to magic, and mends
    /// the health of its own side nearby.
    CreepFlagbearer,
    /// A ranged lane creep.
    CreepRanged,
    CreepSiege,
    /// A neutral camp creep.
    CreepNeutral,
    /// A lane tower.
    Tower,
    /// The structure that ends the match when destroyed.
    Ancient,
    /// A barracks; while it stands, the enemy creeps of its kind in its lane
    /// stay plain.
    Barracks,
    /// The fountain, which mends its own side and attacks enemies in reach.
    Fountain,
    /// An observer ward placed by a hero.
    Ward,
    /// A courier, one to a seat, that carries what its owner bought.
    Courier,
    /// A filler: a statue standing in a base that does nothing but pay gold
    /// when it falls.
    Filler,
    /// An Outpost (`npc_dota_watch_tower`): an invulnerable building a side
    /// captures, and teleports to while it holds it.
    Outpost,
    /// A Watcher (`npc_dota_lantern`): an invulnerable lantern a hero lights
    /// for its side's sight.
    Watcher,
    /// A Shrine of Wisdom (`npc_dota_xp_fountain`): an invulnerable building
    /// that gives experience to the side whose hero gathers it.
    Shrine,
    /// A Lotus Pool (`npc_dota_lotus_pool`): an invulnerable building that
    /// grows healing lotuses for any hero standing in it to pluck.
    LotusPool,
    /// The neutral boss of the river pits.
    Roshan,
    /// A planted Roshan banner.
    Banner,
    /// A Twin Gate (`npc_dota_unit_twin_gate`): an invulnerable portal any
    /// unit channels at to be carried to the other gate.
    TwinGate,
    /// A Tormentor (`npc_dota_miniboss`): an immobile ancient boss in the corner chasm.
    Tormentor,
}

/// How strong a lane creep spawned: Dota's plain, super and mega creeps, each a unit of its own
/// (`npc_dota_creep_goodguys_melee`, `..._upgraded`, `..._upgraded_mega`) with its own look.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CreepTier {
    /// Neither of the others.
    Normal,
    /// Spawned once the enemy barracks of its kind in its lane has fallen:
    /// the melee or the ranged one, the ranged one for a siege creep.
    Super,
    /// Spawned once every enemy barracks has fallen.
    Mega,
}
