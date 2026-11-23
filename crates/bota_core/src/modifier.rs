//! What a modifier does to whatever wears it, and how much of it there is.

use bota_proto::{DamageKind, EffectId, Fixed, ItemId, StatusFlags, Team};

use crate::{Act, Buff, NeutralAbility, Spell, Strike, Then, Throe, WATER_BUBBLE_EFFECT, rules};

/// What a registered control modifier prevents; shared with the bounded control cheat.
pub use bota_proto::ControlKind as Control;
/// O(1), the registered effect used by a generic control modifier.
pub fn control_effect(control: Control) -> EffectId {
    match control {
        Control::Stun => EffectId::STUNNED,
        Control::Root => EffectId::ROOTED,
        Control::Disarm => EffectId::DISARMED,
        Control::Silence => EffectId::SILENCED,
    }
}

/// One kind of modifier, with what there is of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierKind {
    /// The intrinsic policy and progress of a journey between a boss's homes.
    Journey {
        ability: NeutralAbility,
        stops: u8,
        throws: u8,
    },

    /// Health mends faster.
    Mending {
        /// Points a tick, rounded up to the raw unit so a whole drink gives
        /// the points the item names.
        per_tick: Fixed,
        /// Whether a blow that [`breaks_regen`](crate::breaks_regen) puts it out.
        breaks: bool,
    },
    /// Mana mends faster.
    Clarity {
        /// Points a tick, rounded up to the raw unit so a whole drink gives
        /// the points the item names.
        per_tick: Fixed,
        /// Whether a blow that [`breaks_regen`](crate::breaks_regen) puts it out.
        breaks: bool,
    },
    /// Health and mana both mend faster, for standing in a fountain.
    Fountain {
        /// Percent of the maximum health mended a second.
        hp_pct: i32,
        /// Percent of the maximum mana mended a second.
        mana_pct: i32,
    },
    /// Cannot act at all: it neither walks, nor turns, nor swings, nor casts.
    Stunned,
    /// Nothing gets through: damage passes it by while it holds.
    Shielded,
    /// Walks through the bodies in its way, and nothing eases it out of one.
    Phased,
    /// Flies: closed ground, trees and bodies are nothing to it, and it sees
    /// past height and trees. Dota's `modifier_courier_flying`, which a
    /// courier wears from its owner's [`rules::COURIER_FLYING_LEVEL`] on.
    Flying,
    /// Invulnerable and untargetable: a hero risen at its fountain
    /// (`modifier_fountain_invulnerability`), "until the respawning hero is
    /// issued a command" (Liquipedia, *Hero (unit type)*, Respawning), and
    /// while the fountain's Rejuvenation Aura, which provides it, holds on it.
    FountainInvulnerable,
    /// The fountain's Fountain Damage, as Dota's `modifier_fountain_passive`
    /// (Liquipedia, *Fountain*): every shot of it first stacks
    /// [`ModifierKind::FountainDamage`] on what it lands on and deals
    /// [`rules::FOUNTAIN_STACK_DAMAGE`] more by the stack, splashes
    /// [`rules::FOUNTAIN_SPLASH_PCT`] percent of itself on every other enemy
    /// within [`rules::FOUNTAIN_SPLASH_RADIUS`], ward and building aside, and
    /// [`rules::FOUNTAIN_ACCURACY_PCT`] percent of its shots go through
    /// evasion.
    FountainPassive,
    /// The fountain's shots stacked on a unit, as Dota's
    /// `modifier_fountain_fury_swipes_damage_increase`: each landed shot adds
    /// one and refreshes them all to [`rules::FOUNTAIN_STACK_TICKS`].
    FountainDamage {
        /// Shots stacked, one at least.
        stacks: u32,
    },
    /// Walks slower, by `pct` percent of what it would.
    Slowed {
        /// Percent taken off its speed.
        pct: i32,
    },
    /// Walks faster, by `pct` percent of what it would.
    Hastened {
        /// Percent added to its speed.
        pct: i32,
    },
    /// Dota's hasted movement: walks faster by `pct` percent of what it
    /// would, and no slow takes anything from it while it holds
    /// (Liquipedia, Courier, Speed Burst: "Grants the Courier hasted
    /// movement, meaning it cannot be slowed while affected").
    Haste {
        /// Percent added to its speed.
        pct: i32,
    },
    /// Wears less armor, and keeps less magic out, for standing near a dark presence.
    ArmorBroken {
        /// Armor taken off.
        armor: Fixed,
        /// Percent added to the share of magic damage let through (7.42).
        magic_pct: i32,
    },
    /// Keeps less magic out for having been crossed by a requiem: what its
    /// resistance lets through grows by `pct` percent.
    MagicBroken {
        /// Percent added to the share of magic damage let through.
        pct: i32,
    },
    /// Wears more armor and mends faster for standing by a tower of its own.
    Guarded {
        /// Armor added, in whole points.
        armor: i32,
        /// Health mended, in hundredths of a point a second.
        hp_per_second: i32,
    },
    /// Mends faster and shrugs off more magic for marching beside the one
    /// carrying the flag.
    Inspired {
        /// Health mended, in hundredths of a point a second.
        hp_per_second: i32,
        /// Magic resistance, percent, multiplying with what is already there.
        magic_resist_pct: i32,
    },
    /// Losing health over time to whoever put it on.
    Burning {
        /// Damage each beat of [`rules::BURN_PERIOD_TICKS`].
        amount: i32,
        /// Which reduction the damage answers to.
        kind: DamageKind,
        /// Whether it may take the last point of health.
        lethal: bool,
    },
    /// Held by a dismember: bites at the beats [`crate::dismember_bite_tick`]
    /// names for as long as it runs, for the caster's level in it.
    Dismembered {
        /// The dismember's level, counted from zero.
        level: u8,
        /// Bites it takes in all, the first as it takes hold.
        bites: u8,
        /// Milliseconds of its channel, which the bites share.
        channel_ms: u16,
    },
    /// An allied hero swallowed by Pudge's Aghanim's Shard Dismember: hidden,
    /// invulnerable, carried with Pudge, healed over time, and able to exit via
    /// an order once `lock_ticks` counts down to zero.
    Swallowed {
        /// Ticks remaining before the swallowed ally may exit by issuing an order.
        lock_ticks: u16,
    },
    /// Takes `amount` off every blow that reaches it.
    MeatShield {
        /// Damage taken off each blow.
        amount: i32,
    },
    /// Additional damage (and with Shard, stacking slow) from subsequent Shadowrazes
    /// by whoever put it on.
    Shadowraze {
        /// Successful hits held, in `1..=rules::RAZE_MAX_STACKS`.
        stacks: u8,
        /// Movement speed slow percent per stack (`0` without Aghanim's Shard).
        slow_pct: u8,
    },
    /// The rot, switched on, as Dota's `modifier_pudge_rot` on its owner: it
    /// burns him, never to death, and lays [`ModifierKind::Rotting`] on the
    /// enemies standing in it.
    Rot {
        /// Which level of it is running, counted from zero.
        level: u8,
        /// The tick it was switched on at: it burns then and every
        /// [`rules::ROT_TICK_TICKS`] after.
        since: u32,
    },
    /// Standing in an enemy's rot, as Dota's `modifier_pudge_rot` on them:
    /// burned by whoever's rot it is, by the rot's level, and slowed by what
    /// the rot's owner slows.
    Rotting {
        /// The rot's level, counted from zero.
        level: u8,
        /// Percent of speed it takes.
        slow_pct: u8,
        /// Health restoration reduction percent (`0` without Aghanim's Scepter).
        regen_cut_pct: u8,
        /// The tick it was laid on at: the rot burns it then and every
        /// [`rules::ROT_TICK_TICKS`] after while it stands in it.
        since: u32,
    },
    /// Runs from whoever put it on, and neither swings nor casts, until it
    /// lifts.
    Feared,
    /// Walks slower by its grenade's [`slow_pct`](crate::Grenade::slow_pct)
    /// percent, and takes its [`damage_per_second`](crate::Grenade::damage_per_second)
    /// magical damage from whoever put it on every whole second after `since`.
    BloodGrenade {
        /// The tick the first Blood Grenade of the run landed.
        since: u32,
    },
    /// Cannot walk; it may still swing and cast.
    Rooted,
    /// Cannot swing.
    Disarmed,
    /// Its passives do nothing, its auras included.
    Broken,
    /// What the flesh heap has kept: one for every enemy hero that fell near
    /// its bearer. Kept through death.
    FleshHeap {
        /// Heroes kept.
        count: u32,
    },
    /// The souls the necromastery has gathered, those a feast took
    /// included. Kept through death.
    Souls {
        /// Souls held.
        count: u32,
    },
    /// A feast of souls under way on its caster: he attacks and walks faster,
    /// and souls are taken from the enemies near him. Dota's basic dispel
    /// ends it.
    Feasting {
        /// The level it was cast at, counted from zero.
        level: u8,
        /// Souls it has taken so far.
        souls: u16,
    },
    /// What a feast left once it ended: the souls it took from enemies that
    /// have died since, held past the cap until it runs out.
    FeastLinger {
        /// Souls held past the cap.
        souls: u16,
    },
    /// What the clock has raised a neutral by: Dota's hidden `neutral_upgrade`
    /// modifier. Each interval adds what the neutral's `per_upgrade` says.
    NeutralUpgrade {
        /// Intervals it has been raised by.
        count: u32,
    },
    /// A unit that stands for a while, as Dota's `modifier_kill`: it is gone
    /// when this runs out.
    TimedLife,
    /// What makes a unit an illusion, as Dota's `modifier_illusion`: put on
    /// by what made it, for as long as the illusion lasts. The illusion is
    /// gone when it runs out, and only the illusion's own side is told of it.
    Illusion,
    /// A building's backdoor protection, worn while it holds: it takes
    /// [`rules::BACKDOOR_DAMAGE_PCT`] percent of the damage that reaches it
    /// and mends what enemy blows took.
    BackdoorProtection,
    /// Under its side's Glyph of Fortification (`modifier_fountain_glyph`):
    /// takes no damage. Put on the structures and lane creeps that stand
    /// when the Glyph is used, each with its own time.
    Fortified,
    /// Sight given to a side from where the wearer stands, a ground
    /// viewer of that side as long as it lasts: a Watcher lit by a hero of
    /// `side` (`modifier_lamp_on`), seeing `day` far by day and `night` by
    /// night for it.
    VisionGrant {
        /// The side it sees for.
        side: Team,
        /// How far it sees by day, in world units.
        day: i32,
        /// How far it sees by night, in world units.
        night: i32,
    },
    /// A Watcher put out (`modifier_lamp_off`): nobody may light it while
    /// it lasts.
    LampOff,
    /// An Outpost the other side may not capture yet
    /// (`modifier_watch_tower_invulnerable`), worn while every tier-two tower
    /// of its home side stands and that side holds it.
    CaptureGuard,
    /// A Shrine of Wisdom holding the experience of its last activation for
    /// whoever gathers it.
    ShrineReady,
    /// A Haste Rune (`modifier_rune_haste`): the wearer moves at
    /// [`HASTE_RUNE_SPEED`](crate::HASTE_RUNE_SPEED) at least, and nothing
    /// slows it below that.
    RuneHaste,
    /// An Amplify Damage Rune (`modifier_rune_doubledamage`): the main
    /// attack damage grows by [`AMPLIFY_DAMAGE_PCT`](crate::AMPLIFY_DAMAGE_PCT)
    /// percent and spells deal [`AMPLIFY_SPELL_AMP_BP`](crate::AMPLIFY_SPELL_AMP_BP)
    /// basis points more.
    RuneAmplifyDamage,
    /// An Arcane Rune (`modifier_rune_arcane`): cooldowns are
    /// [`ARCANE_COOLDOWN_CUT_BP`](crate::ARCANE_COOLDOWN_CUT_BP) shorter and
    /// mana costs [`ARCANE_MANA_CUT_BP`](crate::ARCANE_MANA_CUT_BP) lower,
    /// basis points of what they would be.
    RuneArcane,
    /// A Regeneration Rune (`modifier_rune_regen`): a share of the maximum
    /// health and mana mends every second, until both pools are full. Each
    /// one taken is an instance of its own.
    RuneRegeneration {
        /// Ticks the share stays at
        /// [`REGENERATION_DAMPED_PCT`](crate::REGENERATION_DAMPED_PCT) for a
        /// blow from a hero: zero while it mends at full rate.
        damped: u16,
    },
    /// An Invisibility Rune (`modifier_rune_invis`): after
    /// [`INVISIBILITY_FADE_TICKS`](crate::INVISIBILITY_FADE_TICKS) the wearer
    /// is seen only through true sight, until it attacks, casts or uses an
    /// item.
    RuneInvisibility,
    /// A Shield Rune (`modifier_rune_shield`): a barrier of `left` health
    /// that takes damage of every kind before health does.
    RuneShield {
        /// Damage the barrier still takes.
        left: i32,
    },
    /// A drink of a Bottle (`modifier_bottle_regeneration`): health and mana
    /// mend over time, until a blow from an enemy hero puts it out.
    BottleRegeneration {
        /// Hundredths of a point of health a tick.
        hp_per_tick: i32,
        /// Hundredths of a point of mana a tick.
        mana_per_tick: i32,
    },
    /// What an item's passive laid on whatever its carrier's attack struck:
    /// its [`OnAttack`](crate::OnAttack), every number of which the item's
    /// row holds.
    Laid {
        /// The item that laid it.
        item: ItemId,
        /// The tick it was laid, kept when another blow freshens it: its
        /// beats fall on every whole second since.
        since: u32,
        /// Attack potency that governs its marked values until it expires.
        potency: crate::ItemPotency,
    },
    /// Ethereal form (Dota's Ghost Form, `modifier_ghost_state`): attacked by nothing and
    /// attacking nothing, no physical damage taken, and magic resistance letting through `pct`
    /// percent more. While its wearer is spell immune it does nothing (Dota 7.39e: "Ghost Form
    /// is no longer active while the wearer is Debuff Immune").
    Ethereal {
        /// Percent added to the share of magic damage let through.
        pct: i32,
    },
    /// A Twin Gate a warp is channelled through, at either end
    /// (`modifier_twin_gate_fx`): it glows and hums while it lasts.
    TwinGateActive,
    /// A Meat Hook's followthrough on its thrower
    /// (`modifier_pudge_meat_hook_followthrough`): stunned and muted until the hook latches or
    /// it runs out (Dota 7.34: "Cast stun on Pudge"; Liquipedia, *Pudge*).
    HookFollowthrough,
    /// What a neutral's spell left, at the level it was cast at. `amount`
    /// is the spell's own count: the blows a Steal Weapon has counted, the
    /// magical damage a bubble has left to soak.
    Spell {
        ability: NeutralAbility,
        level: u8,
        amount: u16,
    },
    /// Percentage-of-maximum recovery, recalculated as the pools change.
    Recovery {
        health_pct: i32,
        mana_pct: i32,
    },
    /// An aura's fractional armor bonus and its registered effect.
    BonusArmor {
        armor: Fixed,
        effect: EffectId,
    },
    Control {
        control: Control,
        effect: EffectId,
    },
    DelayedSpell {
        ability: NeutralAbility,
        level: u8,
    },
    AuraEmitter {
        ability: NeutralAbility,
        level: u8,
    },
    /// An item effect, resolved through its data row just as a neutral spell is.
    ItemBuff {
        item: ItemId,
        index: u8,
        amount: i32,
        since: u32,
    },
    /// A timed form of the simulator's spell-immunity predicate.
    SpellImmunity,
    /// The Invisibility Rune's separate protection from True Sight.
    RuneDisguise,
    /// Sven's Warcry (`modifier_sven_warcry`): bonus armor and movement speed.
    /// Basic-dispellable without Aghanim's Shard; undispellable with Shard.
    Warcry {
        armor: i32,
        move_pct: i32,
        undispellable: bool,
    },
    /// Sven's Aghanim's Shard Warcry physical damage barrier
    /// (`modifier_sven_warcry_barrier`): absorbs physical damage before health.
    WarcryBarrier {
        left: i32,
    },
    /// Sven's God's Strength (`modifier_sven_gods_strength`): boosts base
    /// (white) attack damage and grants slow resistance. Undispellable.
    GodsStrength {
        damage_pct: i32,
        slow_resist_pct: i32,
    },
    /// Sven's Wrath of God innate (`modifier_sven_wrath_of_god`): flat (green)
    /// bonus attack damage scaling with total Strength and hero level.
    WrathOfGod,
    /// Sven travelling with Aghanim's Scepter alt-cast Storm Hammer
    /// (`modifier_sven_stormbolt_hide`): hidden, invulnerable, and untargetable.
    StormboltHide,
    /// Hexed into a critter (reusable for Lion Hex, Scythe of Vyse, Shadow Shaman):
    /// sets base movement speed to `movespeed`, silences, mutes items, and disarms;
    /// does not break passives. Instantly destroys illusions on apply.
    Hexed {
        movespeed: i32,
        effect: EffectId,
    },
    /// Lion's Earth Spike stun (`modifier_lion_impale`): stunned, strong-dispellable.
    /// Deals `damage` (with `damage_amp_bp`) when the 0.5s knock-up lands at tick `land_at`.
    EarthSpikeStun {
        damage: i32,
        damage_amp_bp: i32,
        land_at: u32,
    },
    /// Lion's Mana Drain tether (`modifier_lion_mana_drain`): slows enemies (with True Sight)
    /// or hastens allies while channeled.
    ManaDrain {
        move_pct: i32,
        ally: bool,
    },
    /// Lion's Aghanim's Shard Mana Drain buff (`modifier_lion_mana_drain_immunity`):
    /// Debuff Immunity and bonus magic resistance while channeling.
    ManaDrainImmunity {
        magic_resist_pct: i32,
    },
    /// Lion's Finger of Death 0.25s delay marker (`modifier_lion_finger_of_death`):
    /// resolves magical damage and Scepter splash on expiry unless dodged.
    FingerOfDeathDelay {
        damage: i32,
        damage_amp_bp: i32,
        splash_radius: i32,
        grace_ticks: u32,
    },
    /// Lion's Finger of Death 3.0s kill-stack grace period
    /// (`modifier_lion_finger_of_death_delay`).
    FingerOfDeathGrace,
    /// Lion's permanent Finger of Death kill stack counter
    /// (`modifier_lion_finger_of_death_kill_counter`), kept through death.
    FingerOfDeathKillCounter {
        count: u32,
    },
    /// Lion's empowered melee cleaving fist (`modifier_lion_finger_punch`):
    /// overrides attack to melee (`250` range), grants `+30` MS, bonus physical damage,
    /// and melee cleave.
    FingerPunch {
        level: u8,
        cleave_pct: u8,
    },
    /// Lion's To Hell innate buff (`modifier_lion_to_hell_and_back_buff`):
    /// `+20%` outgoing debuff duration amp while a killed/assisted enemy hero is dead.
    ToHellAndBackBuff {
        debuff_amp_pct: i32,
    },
    /// Lion's Back From Hell innate buff (`modifier_lion_to_hell_and_back_respawn_buff`):
    /// `+15%` spell amp for `90s` after respawn/Aegis until Lion gets a kill or assist.
    ToHellAndBackRespawnBuff {
        spell_amp_pct: i32,
    },
    /// Queen of Pain's Shadow Strike debuff (`modifier_queenofpain_shadow_strike`):
    /// periodic magical damage, linearly decaying movement slow, and `<25%` HP ally deny.
    ShadowStrike {
        /// Initial slow magnitude (positive percent, e.g. 25..55).
        slow_pct: u8,
        /// Magical damage dealt per interval tick.
        tick_damage: i32,
        /// Ticks between periodic damage beats (`90` for 3.0s, `60` for 2.0s w/ L15 talent).
        interval_ticks: u16,
        /// Game tick when applied (for periodic DoT cadence).
        since: u32,
        /// Whether Aghanim's Scepter emits a Scream of Pain when ending/dispelled/re-applied on a hero.
        scepter_scream: bool,
        /// Snapshot of outgoing spell amp when applied.
        damage_amp_bp: i32,
    },
    /// Queen of Pain's Sonic Wave Pure damage over time (`modifier_queenofpain_sonic_wave_damage`).
    SonicWaveDamage {
        total_damage: i32,
        tick_rate_ticks: u16,
        total_beats: u16,
        beats_done: u16,
        since: u32,
        damage_amp_bp: i32,
    },
    /// Queen of Pain's Sonic Wave forced knockback (`modifier_queenofpain_sonic_wave_knockback`).
    SonicWaveKnockback {
        /// Unit direction vector scaled by 1000 (`[-1000, 1000]`).
        dir_x_milli: i16,
        dir_y_milli: i16,
        /// Total knockback distance in world units (widened by AoE bonus).
        distance: i32,
        /// Total duration in ticks (`42` for 1.4s).
        total_ticks: u16,
        /// Ticks already stepped (`0..total_ticks`).
        step_done: u16,
    },
    /// Queen of Pain's Succubus innate (`modifier_queenofpain_succubus`): breakable.
    Succubus,
    /// Reusable forced-attack taunt (e.g. Axe's Berserker's Call, Legion Commander's Duel):
    /// blocks manual orders/casts/items and forces the victim to attack `Modifier.source`.
    Taunted {
        effect: EffectId,
    },
    /// Axe's Berserker's Call bonus armor buff (`modifier_axe_berserkers_call_armor`).
    BerserkersCallArmor {
        armor: i32,
    },
    /// Axe's Battle Hunger Pure DoT and conditional facing-away slow (`modifier_axe_battle_hunger`).
    BattleHunger {
        tick_damage: i32,
        slow_pct: u8,
        since: u32,
        damage_amp_bp: i32,
        facing_away: bool,
        stacks_independently: bool,
    },
    /// Axe's Battle Hunger L10 self movement speed buff (`modifier_axe_battle_hunger_self_movespeed`).
    BattleHungerSelfMoveSpeed {
        pct: u16,
    },
    /// Axe's Counter Helix deterministic attack counter (`modifier_axe_counter_helix`).
    CounterHelix {
        count: u8,
        ready_tick: u32,
    },
    /// Axe's Counter Helix Scepter outgoing attack damage reduction
    /// (`modifier_axe_counter_helix_damage_reduction`), up to 5 stacks (`-12%` each).
    CounterHelixDamageReduction {
        stacks: u8,
    },
    /// Axe's Culling Blade allied movement speed and armor boost (`modifier_axe_culling_blade_boost`).
    CullingBladeBoost {
        armor: i32,
        move_pct: u8,
    },
    /// Axe's permanent Culling Blade hero-kill armor stacks (`modifier_axe_culling_blade_permanent`).
    CullingBladePermanent {
        count: u32,
    },
    /// Axe's One Man Army innate (`modifier_axe_one_man_army`): solo bonus STR = 50% total armor.
    OneManArmy {
        linger_ticks: u16,
    },
    /// Witch Doctor's Voodoo Restoration active toggle aura (`modifier_voodoo_restoration_aura`).
    VoodooRestorationAura {
        level: u8,
        since: u32,
    },
    /// Witch Doctor's Voodoo Restoration allied heal indicator (`modifier_voodoo_restoration_heal`).
    VoodooRestorationHeal,
    /// Witch Doctor's Maledict curse (`modifier_maledict`): undispellable DoT + 4s lost-HP bursts.
    Maledict {
        dps: i32,
        burst_pct: u8,
        start_hp: i32,
        burst_interval: u16,
        bursts_done: u8,
        total_bursts: u8,
        since: u32,
        damage_amp_bp: i32,
        spread_on_death: bool,
        spread_pct: u8,
        spread_radius: i32,
    },
    /// Witch Doctor's Voodoo Switcheroo hidden invulnerability (`modifier_witchdoctor_voodoo_switcheroo`).
    VoodooSwitcheroo,
    /// Witch Doctor's Gris-Gris gold accumulator (`modifier_item_grisgris_counter`).
    GrisGrisCounter {
        gold: u32,
        since: u32,
    },
}

impl ModifierKind {
    /// The number the wire names this kind of modifier with.
    pub const fn effect_id(self) -> EffectId {
        match self {
            ModifierKind::SpellImmunity => EffectId(122),
            ModifierKind::RuneDisguise => EffectId::RUNE_DISGUISE,
            ModifierKind::ItemBuff { item, index, .. } => {
                crate::ITEMS[item.0 as usize].modifiers[index as usize].effect
            }
            ModifierKind::Journey { ability, .. } => match crate::migration_of(ability) {
                Some(policy) => policy.effect,
                None => panic!("journey without movement policy"),
            },
            ModifierKind::DelayedSpell { ability, .. } => match *ability.spell() {
                Spell::Cast {
                    act: Act::Roar(spec),
                    ..
                } => spec.windup_effect,
                _ => panic!("not a delayed spell"),
            },
            ModifierKind::AuraEmitter { ability, .. } => match *ability.spell() {
                Spell::Cast {
                    act: Act::Roar(spec),
                    ..
                } => spec.emitter_effect,
                _ => panic!("not an aura spell"),
            },
            ModifierKind::Control { effect, .. } => effect,
            ModifierKind::BonusArmor { effect, .. } => effect,
            ModifierKind::Recovery { .. } => EffectId::AEGIS_REGENERATION,
            ModifierKind::Mending { .. } => EffectId::MENDING,
            ModifierKind::Clarity { .. } => EffectId::CLARITY,
            ModifierKind::Fountain { .. } => EffectId::FOUNTAIN,
            ModifierKind::Stunned => EffectId::STUNNED,
            ModifierKind::Shielded => EffectId::SHIELDED,
            ModifierKind::Slowed { .. } => EffectId::SLOWED,
            ModifierKind::Hastened { .. } | ModifierKind::Haste { .. } => EffectId::HASTENED,
            ModifierKind::Burning { .. } => EffectId::BURNING,
            ModifierKind::Phased => EffectId::PHASED,
            ModifierKind::Flying => EffectId::FLYING,
            ModifierKind::FountainInvulnerable => EffectId::FOUNTAIN_INVULNERABLE,
            ModifierKind::FountainPassive => EffectId::FOUNTAIN_PASSIVE,
            ModifierKind::FountainDamage { .. } => EffectId::FOUNTAIN_DAMAGE,
            ModifierKind::ArmorBroken { .. } => EffectId::ARMOR_BROKEN,
            ModifierKind::MagicBroken { .. } => EffectId::MAGIC_BROKEN,
            ModifierKind::Guarded { .. } => EffectId::GUARDED,
            ModifierKind::Inspired { .. } => EffectId::INSPIRED,
            ModifierKind::Shadowraze { .. } => EffectId::SHADOWRAZE,
            ModifierKind::Rot { .. } | ModifierKind::Rotting { .. } => EffectId::ROT,
            ModifierKind::Feared => EffectId::FEARED,
            ModifierKind::BloodGrenade { .. } => EffectId::BLOOD_GRENADE,
            ModifierKind::Rooted => EffectId::ROOTED,
            ModifierKind::Disarmed => EffectId::DISARMED,
            ModifierKind::Broken => EffectId::BROKEN,
            ModifierKind::BackdoorProtection => EffectId::BACKDOOR_PROTECTION,
            ModifierKind::TimedLife => EffectId::TIMED_LIFE,
            ModifierKind::Illusion => EffectId::ILLUSION,
            ModifierKind::Fortified => EffectId::FORTIFIED,
            ModifierKind::NeutralUpgrade { .. } => EffectId::NEUTRAL_UPGRADE,
            ModifierKind::VisionGrant { .. } => EffectId::VISION_GRANT,
            ModifierKind::LampOff => EffectId::LAMP_OFF,
            ModifierKind::CaptureGuard => EffectId::CAPTURE_GUARD,
            ModifierKind::ShrineReady => EffectId::SHRINE_READY,
            ModifierKind::FleshHeap { .. } => EffectId::FLESH_HEAP,
            ModifierKind::Souls { .. } => EffectId::SOULS,
            ModifierKind::Feasting { .. } => EffectId::FEASTING,
            ModifierKind::FeastLinger { .. } => EffectId::FEAST_LINGER,
            ModifierKind::Spell { ability, .. } => match spell_effect(ability) {
                Some(effect) => effect,
                None => panic!("a spell without a modifier left one"),
            },
            ModifierKind::Dismembered { .. } => EffectId::DISMEMBERED,
            ModifierKind::Swallowed { .. } => EffectId::PUDGE_SWALLOW_HIDE,
            ModifierKind::MeatShield { .. } => EffectId::MEAT_SHIELD,
            ModifierKind::RuneHaste => EffectId::RUNE_HASTE,
            ModifierKind::RuneAmplifyDamage => EffectId::RUNE_AMPLIFY_DAMAGE,
            ModifierKind::RuneArcane => EffectId::RUNE_ARCANE,
            ModifierKind::RuneRegeneration { .. } => EffectId::RUNE_REGENERATION,
            ModifierKind::RuneInvisibility => EffectId::RUNE_INVISIBILITY,
            ModifierKind::RuneShield { .. } => EffectId::RUNE_SHIELD,
            ModifierKind::BottleRegeneration { .. } => EffectId::BOTTLE_REGENERATION,
            ModifierKind::Laid { item, .. } => match crate::ITEMS[item.0 as usize].on_attack {
                Some(laid) => laid.effect,
                None => panic!("an item that lays nothing laid a modifier"),
            },
            ModifierKind::Ethereal { .. } => EffectId::GHOST_FORM,
            ModifierKind::TwinGateActive => EffectId::TWIN_GATE_ACTIVE,
            ModifierKind::HookFollowthrough => EffectId::HOOK_FOLLOWTHROUGH,
            ModifierKind::Warcry { .. } => EffectId::WARCRY,
            ModifierKind::WarcryBarrier { .. } => EffectId::WARCRY_BARRIER,
            ModifierKind::GodsStrength { .. } => EffectId::GODS_STRENGTH,
            ModifierKind::WrathOfGod => EffectId::WRATH_OF_GOD,
            ModifierKind::StormboltHide => EffectId::STORMBOLT_HIDE,
            ModifierKind::Hexed { effect, .. } => effect,
            ModifierKind::EarthSpikeStun { .. } => EffectId::LION_IMPALE,
            ModifierKind::ManaDrain { .. } => EffectId::LION_MANA_DRAIN,
            ModifierKind::ManaDrainImmunity { .. } => EffectId::LION_MANA_DRAIN_IMMUNITY,
            ModifierKind::FingerOfDeathDelay { .. } => EffectId::LION_FINGER_OF_DEATH,
            ModifierKind::FingerOfDeathGrace => EffectId::LION_FINGER_OF_DEATH_DELAY,
            ModifierKind::FingerOfDeathKillCounter { .. } => {
                EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER
            }
            ModifierKind::FingerPunch { .. } => EffectId::LION_FINGER_PUNCH,
            ModifierKind::ToHellAndBackBuff { .. } => EffectId::LION_TO_HELL_AND_BACK_BUFF,
            ModifierKind::ToHellAndBackRespawnBuff { .. } => {
                EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF
            }
            ModifierKind::ShadowStrike { .. } => EffectId::QOP_SHADOW_STRIKE,
            ModifierKind::SonicWaveDamage { .. } => EffectId::QOP_SONIC_WAVE_DAMAGE,
            ModifierKind::SonicWaveKnockback { .. } => EffectId::QOP_SONIC_WAVE_KNOCKBACK,
            ModifierKind::Succubus => EffectId::QOP_SUCCUBUS,
            ModifierKind::Taunted { effect } => effect,
            ModifierKind::BerserkersCallArmor { .. } => EffectId::BERSERKERS_CALL_ARMOR,
            ModifierKind::BattleHunger { .. } => EffectId::BATTLE_HUNGER,
            ModifierKind::BattleHungerSelfMoveSpeed { .. } => {
                EffectId::BATTLE_HUNGER_SELF_MOVESPEED
            }
            ModifierKind::CounterHelix { .. } => EffectId::COUNTER_HELIX,
            ModifierKind::CounterHelixDamageReduction { .. } => {
                EffectId::COUNTER_HELIX_DAMAGE_REDUCTION
            }
            ModifierKind::CullingBladeBoost { .. } => EffectId::CULLING_BLADE_BOOST,
            ModifierKind::CullingBladePermanent { .. } => EffectId::CULLING_BLADE_PERMANENT,
            ModifierKind::OneManArmy { .. } => EffectId::ONE_MAN_ARMY,
            ModifierKind::VoodooRestorationAura { .. } => EffectId::VOODOO_RESTORATION_AURA,
            ModifierKind::VoodooRestorationHeal => EffectId::VOODOO_RESTORATION_HEAL,
            ModifierKind::Maledict { .. } => EffectId::MALEDICT,
            ModifierKind::VoodooSwitcheroo => EffectId::VOODOO_SWITCHEROO,
            ModifierKind::GrisGrisCounter { .. } => EffectId::GRISGRIS_COUNTER,
        }
    }

    /// Whether this specific modifier instance cannot be dispelled even if its
    /// effect row is dispellable (e.g. Aghanim's Shard Warcry).
    pub const fn undispellable(self) -> bool {
        matches!(
            self,
            ModifierKind::Warcry {
                undispellable: true,
                ..
            }
        )
    }

    /// Whether whatever wears it takes nobody on of its own accord, as Dota's
    /// `MODIFIER_PROPERTY_DISABLE_AUTOATTACK`: the fountain invulnerability's
    /// ("Players with the Fountain Invulnerablility buff will no longer
    /// auto-attack and break the buff when an enemy is within range", Dota's
    /// Spring Cleaning 2022).
    pub const fn disables_auto_attack(self) -> bool {
        matches!(self, ModifierKind::FountainInvulnerable)
    }

    /// Whether wearing it keeps a unit from hiding: it is seen though it would be invisible,
    /// as a dismember's hold or enemy Mana Drain reveals what it holds.
    pub const fn reveals(self) -> bool {
        matches!(
            self,
            ModifierKind::Dismembered { .. } | ModifierKind::ManaDrain { ally: false, .. }
        )
    }

    /// Whether wearing it keeps a unit from using items: Dota's `MODIFIER_STATE_MUTED`.
    pub const fn mutes(self) -> bool {
        matches!(
            self,
            ModifierKind::HookFollowthrough | ModifierKind::Hexed { .. }
        )
    }

    /// The permanent Finger of Death kill stacks, `count` of them.
    pub const fn finger_kills(count: u32) -> ModifierKind {
        ModifierKind::FingerOfDeathKillCounter { count }
    }

    /// The permanent Culling Blade hero-kill stacks, `count` of them.
    pub const fn culling_blade_kills(count: u32) -> ModifierKind {
        ModifierKind::CullingBladePermanent { count }
    }

    /// The souls the necromastery holds, `count` of them.
    pub const fn souls(count: u32) -> ModifierKind {
        ModifierKind::Souls { count }
    }

    /// The flesh heap keeping `count` heroes.
    pub const fn flesh_heap(count: u32) -> ModifierKind {
        ModifierKind::FleshHeap { count }
    }

    /// The neutral upgrade, raised `count` intervals.
    pub const fn neutral_upgrade(count: u32) -> ModifierKind {
        ModifierKind::NeutralUpgrade { count }
    }

    /// The [`StatusFlags`] bits it sets on whatever wears it: what holds,
    /// slows, burns or frightens it and what keeps magic off it. A neutral's
    /// spell sets what its own modifier does ([`spell_statuses`]).
    /// Seal of Disapproval's slow stays attached during debuff immunity so it can resume.
    pub fn seal_slow_suppressed(self, immune: bool) -> bool {
        immune
            && matches!(
                self,
                Self::Spell {
                    ability: NeutralAbility::SealDisapprovalAura,
                    ..
                }
            )
    }

    /// The control semantics, including the older dedicated modifier kinds.
    pub fn controls(self, kind: Control) -> bool {
        match self {
            ModifierKind::Control { control, .. } => control == kind,
            ModifierKind::DelayedSpell { .. }
            | ModifierKind::Stunned
            | ModifierKind::EarthSpikeStun { .. }
            | ModifierKind::HookFollowthrough
            | ModifierKind::StormboltHide
            | ModifierKind::VoodooSwitcheroo => kind == Control::Stun,
            ModifierKind::Hexed { .. } => matches!(kind, Control::Silence | Control::Disarm),
            ModifierKind::Swallowed { lock_ticks } => lock_ticks > 0 && kind == Control::Stun,
            ModifierKind::Rooted => kind == Control::Root,
            ModifierKind::Disarmed => kind == Control::Disarm,
            _ => false,
        }
    }

    pub fn statuses(self) -> u16 {
        match self {
            ModifierKind::DelayedSpell { .. }
            | ModifierKind::Stunned
            | ModifierKind::EarthSpikeStun { .. }
            | ModifierKind::Control {
                control: Control::Stun,
                ..
            } => StatusFlags::STUNNED,
            ModifierKind::Swallowed { lock_ticks } if lock_ticks > 0 => StatusFlags::STUNNED,
            ModifierKind::Shielded
            | ModifierKind::SpellImmunity
            | ModifierKind::ManaDrainImmunity { .. } => StatusFlags::MAGIC_IMMUNE,
            ModifierKind::Slowed { .. } | ModifierKind::ManaDrain { ally: false, .. } => {
                StatusFlags::SLOWED
            }
            ModifierKind::Shadowraze { slow_pct, .. } if slow_pct > 0 => StatusFlags::SLOWED,
            ModifierKind::Burning { .. }
            | ModifierKind::Dismembered { .. }
            | ModifierKind::Rot { .. } => StatusFlags::DOT,
            ModifierKind::Rotting { .. } | ModifierKind::ShadowStrike { .. } => {
                StatusFlags::SLOWED | StatusFlags::DOT
            }
            ModifierKind::SonicWaveDamage { .. } | ModifierKind::Maledict { .. } => {
                StatusFlags::DOT
            }
            ModifierKind::BattleHunger { facing_away, .. } => {
                StatusFlags::DOT | if facing_away { StatusFlags::SLOWED } else { 0 }
            }
            ModifierKind::Feared => StatusFlags::FEARED,
            ModifierKind::BloodGrenade { .. } => StatusFlags::SLOWED | StatusFlags::DOT,
            ModifierKind::Laid { item, .. } => match crate::ITEMS[item.0 as usize].on_attack {
                Some(laid) => {
                    let slows = laid.slow_pct > 0 || laid.ranged_slow_pct > 0;
                    (if laid.dps > 0 { StatusFlags::DOT } else { 0 })
                        | (if slows { StatusFlags::SLOWED } else { 0 })
                }
                None => 0,
            },
            ModifierKind::ItemBuff { .. } => {
                let slow = self
                    .stat_buff()
                    .is_some_and(|(buff, level)| buff.get(crate::Stat::MovePct, level) < 0);
                let burns =
                    crate::item_modifier(self).is_some_and(|template| template.pulse.is_some());
                (if slow { StatusFlags::SLOWED } else { 0 })
                    | (if burns { StatusFlags::DOT } else { 0 })
            }
            ModifierKind::Spell {
                ability,
                level,
                amount,
            } => spell_statuses(ability, level, amount),
            _ => 0,
        }
    }

    /// The count the wire shows beside it, for a kind that keeps one.
    pub const fn stacks(self) -> Option<u32> {
        match self {
            ModifierKind::ItemBuff {
                item,
                index,
                amount,
                ..
            } if crate::ITEMS[item.0 as usize].modifiers[index as usize]
                .barrier
                .is_some()
                || crate::ITEMS[item.0 as usize].modifiers[index as usize].stacking =>
            {
                Some(if amount > 0 { amount as u32 } else { 0 })
            }
            ModifierKind::Journey { stops, .. } => Some(stops as u32),
            ModifierKind::Shadowraze { stacks, .. } => Some(stacks as u32),
            ModifierKind::MeatShield { amount } => Some(amount as u32),
            ModifierKind::FleshHeap { count }
            | ModifierKind::FountainDamage { stacks: count }
            | ModifierKind::Souls { count }
            | ModifierKind::FingerOfDeathKillCounter { count }
            | ModifierKind::CullingBladePermanent { count }
            | ModifierKind::GrisGrisCounter { gold: count, .. }
            | ModifierKind::NeutralUpgrade { count } => Some(count),
            ModifierKind::CounterHelix { count, .. } => Some(count as u32),
            ModifierKind::CounterHelixDamageReduction { stacks } => Some(stacks as u32),
            ModifierKind::Feasting { souls, .. } | ModifierKind::FeastLinger { souls } => {
                Some(souls as u32)
            }
            ModifierKind::RuneShield { left } | ModifierKind::WarcryBarrier { left } => {
                Some(if left > 0 { left as u32 } else { 0 })
            }
            ModifierKind::RuneRegeneration { damped } => Some(if damped > 0 {
                crate::REGENERATION_DAMPED_PCT as u32
            } else {
                crate::REGENERATION_PCT as u32
            }),
            _ => None,
        }
    }

    /// Whether, of two instances of one aura on a unit, this one is the
    /// stronger than `other`. Two instances of one aura do not stack and the
    /// stronger applies; different auras stack (Liquipedia, *Aura*;
    /// *Buildings*: "Multiple instances of Tower Protection aura do not
    /// stack"). The stronger presence tears more armor; a tower's
    /// protection adds more armor, then more regeneration; a flagbearer's
    /// inspiration lends more magic resistance, then more regeneration; a
    /// fountain mends a larger share of health, then of mana; a neutral's
    /// spell is held at a higher level, which its values grow with. Of two
    /// equal ones neither is the stronger.
    pub fn outranks(self, other: ModifierKind) -> bool {
        match (self, other) {
            (
                ModifierKind::ItemBuff {
                    item,
                    index,
                    amount,
                    ..
                },
                ModifierKind::ItemBuff {
                    item: theirs,
                    index: their_index,
                    amount: their_amount,
                    ..
                },
            ) => {
                let ours = crate::ITEMS[item.0 as usize].modifiers[index as usize];
                let their = crate::ITEMS[theirs.0 as usize].modifiers[their_index as usize];
                ours.effect == their.effect
                    && (amount > their_amount || ours.priority > their.priority)
            }
            (
                ModifierKind::BonusArmor { armor, effect },
                ModifierKind::BonusArmor {
                    armor: their,
                    effect: their_effect,
                },
            ) => effect == their_effect && armor > their,
            (
                ModifierKind::ArmorBroken { armor, magic_pct },
                ModifierKind::ArmorBroken {
                    armor: theirs,
                    magic_pct: their_magic,
                },
            ) => (armor, magic_pct) > (theirs, their_magic),
            (
                ModifierKind::Guarded {
                    armor,
                    hp_per_second,
                },
                ModifierKind::Guarded {
                    armor: their_armor,
                    hp_per_second: their_regen,
                },
            ) => (armor, hp_per_second) > (their_armor, their_regen),
            (
                ModifierKind::Inspired {
                    hp_per_second,
                    magic_resist_pct,
                },
                ModifierKind::Inspired {
                    hp_per_second: their_regen,
                    magic_resist_pct: their_resist,
                },
            ) => (magic_resist_pct, hp_per_second) > (their_resist, their_regen),
            (
                ModifierKind::Fountain { hp_pct, mana_pct },
                ModifierKind::Fountain {
                    hp_pct: their_hp,
                    mana_pct: their_mana,
                },
            ) => (hp_pct, mana_pct) > (their_hp, their_mana),
            (
                ModifierKind::Spell { ability, level, .. },
                ModifierKind::Spell {
                    ability: theirs,
                    level: their_level,
                    ..
                },
            ) => ability == theirs && level > their_level,
            _ => false,
        }
    }

    /// The same stat representation for spells and item grants.
    pub const fn stat_buff(self) -> Option<(crate::Buff, u8)> {
        match self {
            Self::ItemBuff {
                item,
                index,
                amount,
                ..
            } => {
                let template = crate::ITEMS[item.0 as usize].modifiers[index as usize];
                let buff = if template.stacking {
                    template.buff.scaled(amount)
                } else {
                    template.buff
                };
                Some((buff, 1))
            }
            Self::Spell { ability, level, .. } => match spell_buff(ability) {
                Some(buff) => Some((buff, level)),
                None => None,
            },
            _ => None,
        }
    }

    /// What an aura of this kind hands out from a source that spawned after
    /// `steps` upgrade intervals. Only the flagbearer's inspiration grows.
    #[inline]
    pub fn grown(self, steps: u32) -> ModifierKind {
        match self {
            ModifierKind::Inspired {
                hp_per_second,
                magic_resist_pct,
            } => {
                let steps = steps.min(rules::FLAGBEARER_AURA_MAGIC_RESIST_CAP) as i32;
                ModifierKind::Inspired {
                    hp_per_second,
                    magic_resist_pct: magic_resist_pct
                        + rules::FLAGBEARER_AURA_MAGIC_RESIST_PCT * steps,
                }
            }
            other => other,
        }
    }
}

/// The effect a spell's own modifier shows, if the spell leaves one.
pub const fn spell_effect(ability: NeutralAbility) -> Option<EffectId> {
    match *ability.spell() {
        Spell::Cast {
            act: Act::Roar(spec),
            ..
        } => Some(spec.damage_effect),
        Spell::Intrinsic { effect, .. } | Spell::Block { effect, .. } => Some(effect),
        Spell::Aura(aura) => Some(aura.effect),
        Spell::Storm { effect, .. }
        | Spell::Strike(Strike::Bash { effect, .. })
        | Spell::Strike(Strike::Lay { effect, .. })
        | Spell::Strike(Strike::Petrify { effect, .. })
        | Spell::Throe(Throe::Rouse { effect, .. })
        | Spell::Throe(Throe::Split { effect, .. }) => Some(effect),
        Spell::Strike(Strike::Disarm { counter, .. }) => Some(counter),
        Spell::Cast { act, .. } => match act {
            Act::Stomp {
                then: Then::Wear { effect, .. },
                ..
            }
            | Act::Enrage { effect, .. } => Some(effect),
            Act::Bubble { .. } => Some(WATER_BUBBLE_EFFECT),
            Act::Purge { .. } => Some(crate::PURGE_EFFECT),
            Act::Pulses { effect, .. }
            | Act::Leap { effect, .. }
            | Act::Ricochet { effect, .. } => Some(effect),
            _ => None,
        },
        _ => None,
    }
}

/// The [`StatusFlags`] bits a neutral spell's own modifier sets at `level`:
/// SLOWED for a buff that takes movement speed (a purge's while its falling
/// `amount` holds), DOT for a strike that burns on its beat or a storm.
pub fn spell_statuses(ability: NeutralAbility, level: u8, amount: u16) -> u16 {
    let slows = match ability {
        NeutralAbility::Purge => amount > 0,
        _ => spell_buff(ability).is_some_and(|buff| buff.get(crate::Stat::MovePct, level) < 0),
    };
    let burns = match *ability.spell() {
        Spell::Strike(Strike::Lay { dps, .. }) => crate::at_level(&dps, level) > 0,
        Spell::Strike(Strike::Petrify { dps, .. }) => dps > 0,
        Spell::Storm { .. } => true,
        _ => false,
    };
    let mut bits = 0;
    if slows {
        bits |= StatusFlags::SLOWED;
    }
    if burns {
        bits |= StatusFlags::DOT;
    }
    bits
}

/// What a spell's own modifier does to the stats of whatever wears it, if
/// the spell's modifier does anything to them. A purge's slow is the
/// modifier's own `amount`, falling as it wears off.
pub const fn spell_buff(ability: NeutralAbility) -> Option<Buff> {
    match *ability.spell() {
        Spell::Cast {
            act: Act::Roar(spec),
            ..
        } => Some(spec.buff),
        Spell::Intrinsic { buff, .. } | Spell::Block { buff, .. } => Some(buff),
        Spell::Aura(aura) => Some(aura.buff),
        Spell::Storm { buff, .. }
        | Spell::Strike(Strike::Lay { buff, .. })
        | Spell::Throe(Throe::Rouse { buff, .. }) => Some(buff),
        Spell::Cast {
            act:
                Act::Pulses { slow: buff, .. }
                | Act::Leap { slow: buff, .. }
                | Act::Ricochet { slow: buff, .. },
            ..
        } => Some(buff),
        Spell::Throe(Throe::Split { slow_pct, .. }) => {
            Some(Buff::of(crate::Stat::MovePct, [-slow_pct; 4]))
        }
        Spell::Cast {
            act:
                Act::Stomp {
                    then: Then::Wear { buff, .. },
                    ..
                }
                | Act::Enrage { buff, .. },
            ..
        } => Some(buff),
        _ => None,
    }
}
