//! Work that belongs to an ability, an effect on a recipient, or a running spell.
//!
//! A tick may be skipped only if running it would be a pure no-op on world state.
//! Each runtime state's exhaustive idle check accounts for every field. Carrier
//! and shared-pool checks cover work that lives outside that runtime state.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

use crate::game::{World, carriers::Carrier};

#[macro_export]
macro_rules! tick {
    ($world:ident, $run:ident, $($pool:expr),* $(; $($key:ident $(($id:expr))?),+)? ) => {
        if false $(|| $pool)* $(|| $world.has_synced_carriers(&[$(Carrier::$key $(($id))?),+]))? {
            #[cfg(any(test, feature = "testing"))]
            $world.flush_kit_gate_batch();
            $world.$run();
            $world.sync_carriers();
        } else {
            #[cfg(any(test, feature = "testing"))]
            $world.record_skipped_kit_tick(stringify!($run), World::$run);
        }
    };
}

#[cfg(any(test, feature = "testing"))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum KitGateVerifyMode {
    Off,
    Batched,
    Strict,
}

#[cfg(any(test, feature = "testing"))]
struct KitGateBatch {
    before_hash: Option<u64>,
    names: [&'static str; 128],
    len: usize,
    hash_calls: usize,
}

#[cfg(any(test, feature = "testing"))]
impl KitGateBatch {
    const fn new() -> Self {
        Self {
            before_hash: None,
            names: [""; 128],
            len: 0,
            hash_calls: 0,
        }
    }
}

#[cfg(any(test, feature = "testing"))]
thread_local! {
    static FORCE_KIT_GATE_MODE: std::cell::Cell<Option<KitGateVerifyMode>> =
        const { std::cell::Cell::new(None) };
    static KIT_GATE_BATCH: std::cell::RefCell<Option<KitGateBatch>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "testing"))]
fn active_kit_gate_verify_mode() -> KitGateVerifyMode {
    if let Some(forced) = FORCE_KIT_GATE_MODE.with(std::cell::Cell::get) {
        return forced;
    }
    static ENV_MODE: std::sync::OnceLock<KitGateVerifyMode> = std::sync::OnceLock::new();
    *ENV_MODE.get_or_init(
        || match std::env::var("DOTAOSS_VERIFY_KIT_GATES").as_deref() {
            Ok("strict") => KitGateVerifyMode::Strict,
            Ok("1") => KitGateVerifyMode::Batched,
            _ => KitGateVerifyMode::Off,
        },
    )
}

#[cfg(any(test, feature = "testing"))]
pub fn with_kit_gate_checks(run: impl FnOnce()) {
    FORCE_KIT_GATE_MODE.with(|forced| {
        struct Restore<'a>(
            &'a std::cell::Cell<Option<KitGateVerifyMode>>,
            Option<KitGateVerifyMode>,
        );
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.set(self.1);
            }
        }
        let _restore = Restore(forced, forced.replace(Some(KitGateVerifyMode::Batched)));
        run();
    });
}

#[cfg(any(test, feature = "testing"))]
pub fn with_kit_gate_batch<R>(run: impl FnOnce() -> R) -> (R, usize) {
    struct Guard(Option<KitGateBatch>);
    impl Drop for Guard {
        fn drop(&mut self) {
            KIT_GATE_BATCH.with(|slot| {
                *slot.borrow_mut() = self.0.take();
            });
        }
    }
    let previous = KIT_GATE_BATCH.with(|slot| slot.borrow_mut().replace(KitGateBatch::new()));
    let _guard = Guard(previous);
    let result = run();
    let hash_calls = KIT_GATE_BATCH.with(|slot| slot.borrow().as_ref().map_or(0, |b| b.hash_calls));
    (result, hash_calls)
}

impl World {
    #[cfg(any(test, feature = "testing"))]
    pub fn verify_skipped_kit_tick(&mut self, name: &str, run: fn(&mut World)) {
        if active_kit_gate_verify_mode() != KitGateVerifyMode::Off {
            let before = self.hash();
            run(self);
            assert_eq!(
                self.hash(),
                before,
                "skipped {name} changed world state at tick {}",
                self.tick
            );
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn record_skipped_kit_tick(&mut self, name: &'static str, run: fn(&mut World)) {
        match active_kit_gate_verify_mode() {
            KitGateVerifyMode::Off => {}
            KitGateVerifyMode::Strict => self.verify_skipped_kit_tick(name, run),
            KitGateVerifyMode::Batched => {
                let state = KIT_GATE_BATCH.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .map(|batch| (batch.before_hash.is_some(), batch.len >= batch.names.len()))
                });
                let Some((has_before, is_full)) = state else {
                    self.verify_skipped_kit_tick(name, run);
                    return;
                };
                if is_full {
                    self.flush_kit_gate_batch();
                }
                if !has_before || is_full {
                    let before = self.hash();
                    KIT_GATE_BATCH.with(|slot| {
                        if let Some(batch) = slot.borrow_mut().as_mut() {
                            batch.before_hash = Some(before);
                            batch.len = 0;
                            batch.hash_calls += 1;
                        }
                    });
                }
                KIT_GATE_BATCH.with(|slot| {
                    if let Some(batch) = slot.borrow_mut().as_mut() {
                        batch.names[batch.len] = name;
                        batch.len += 1;
                    }
                });
                run(self);
            }
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn flush_kit_gate_batch(&self) {
        let pending = KIT_GATE_BATCH.with(|slot| {
            let mut guard = slot.borrow_mut();
            let batch = guard.as_mut()?;
            let before = batch.before_hash.take()?;
            let count = batch.len;
            let first = batch.names[0];
            let last = batch.names[count - 1];
            batch.len = 0;
            batch.hash_calls += 1;
            Some((before, count, first, last))
        });
        let Some((before, count, first, last)) = pending else {
            return;
        };
        let after = self.hash();
        if after != before {
            if count == 1 {
                panic!(
                    "skipped {first} changed world state at tick {} (before={before:#018x}, after={after:#018x})",
                    self.tick
                );
            }
            panic!(
                "skipped kit batch ({count} kits: {first}..={last}) changed world state at tick {} (before={before:#018x}, after={after:#018x}; set DOTAOSS_VERIFY_KIT_GATES=strict to pinpoint)",
                self.tick
            );
        }
    }

    #[inline]
    pub fn has_synced_carriers(&self, keys: &[Carrier]) -> bool {
        keys.iter().any(|&key| self.carriers.any(key))
    }

    pub fn has_carriers(&mut self, keys: &[Carrier]) -> bool {
        self.sync_carriers();
        self.has_synced_carriers(keys)
    }

    pub fn step_ability_clocks(&mut self) {
        self.tick_ability_charges();
        self.update_time_dilation();
    }

    pub fn step_kit_effects(&mut self) {
        #[cfg(any(test, feature = "testing"))]
        if active_kit_gate_verify_mode() == KitGateVerifyMode::Batched {
            let _ = self.step_kit_effects_batched();
            return;
        }
        self.step_kit_effects_inner();
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn step_kit_effects_batched(&mut self) -> usize {
        let (_, hash_calls) = with_kit_gate_batch(|| {
            self.step_kit_effects_inner();
            self.flush_kit_gate_batch();
        });
        hash_calls
    }

    fn step_kit_effects_inner(&mut self) {
        self.sync_carriers();
        self.step_axe_to_mars();
        self.step_legion_to_ogre();
        self.step_venomancer_to_centaur();
        self.step_bloodseeker_to_disruptor();
        self.step_tiny_to_enigma();
        self.step_shredder_to_underlord();
        self.step_ember_to_naga();
        self.step_lycan_to_wisp();
        self.step_specialists();
    }

    #[inline(never)]
    fn step_axe_to_mars(&mut self) {
        tick!(self, tick_axe, ; Ability(Ab::BATTLE_HUNGER), Effect(Ef::ONE_MAN_ARMY), Effect(Ef::BATTLE_HUNGER), Effect(Ef::BATTLE_HUNGER_SELF_MOVESPEED), BattleHungerMoveSpeedTalent);
        let fissures_before = self.fissures.0.len();
        tick!(self, tick_earthshaker, fissures_before > 0);
        if self.fissures.0.len() < fissures_before {
            let entities = self.take_entity_snapshot();
            for entity in entities.iter().copied() {
                if self
                    .route
                    .get(entity)
                    .is_some_and(|r| !r.corners.is_empty())
                {
                    self.forget_walk(entity);
                }
            }
            self.recycle_entity_snapshot(entities);
        }
        tick!(self, tick_witch_doctor, !self.witch_doctor.is_idle(), !self.death_ward_attack.is_empty(); Effect(Ef::GRISGRIS_COUNTER));
        #[cfg(any(test, feature = "testing"))]
        self.flush_kit_gate_batch();
        if !self.soul_bottles.ground_distillers.is_empty() {
            self.tick_ground_distillers();
            self.sync_carriers();
        }
        self.tick_special_items();
        self.sync_carriers();
        tick!(self, tick_necrophos, ; Ability(Ab::HEARTSTOPPER_AURA), Effect(Ef::NECROPHOS_GHOST_SHROUD));
        tick!(self, tick_sniper, !self.sniper.is_idle(), !self.owned_effects.records.shrapnel_zones.is_empty(); Effect(Ef::ASSASSINATE_TARGET));
        tick!(self, tick_tidehunter, !self.tidehunter.is_idle(); Ability(Ab::LEVIATHANS_CATCH), Effect(Ef::TIDEHUNTER_LEVIATHANS_CATCH));
        tick!(
            self,
            tick_viper,
            !self.viper.is_idle(),
            !self.owned_effects.records.nethertoxin_shots.is_empty(),
            !self.owned_effects.records.nethertoxin_pools.is_empty()
        );
        tick!(self, tick_death_prophet, !self.death_prophet.is_idle(); Ability(Ab::SPIRIT_SIPHON), Ability(Ab::CRYPT_SWARM));
        tick!(self, tick_riki, !self.riki.is_idle(); Ability(Ab::CLOAK_AND_DAGGER));
        tick!(self, tick_slark, !self.slark.is_idle(), !self.owned_effects.records.shrouds.is_empty(); Ability(Ab::SHADOW_DANCE), Effect(Ef::DARK_PACT), Effect(Ef::POUNCE));
        tick!(self, tick_gyrocopter, !self.gyrocopter.is_idle(), !self.owned_effects.records.call_downs.is_empty(); Ability(Ab::SIDE_GUNNER), Ability(Ab::FLAK_CANNON));
        tick!(self, tick_razor, !self.razor.is_idle(), !self.owned_effects.records.plasma_rings.is_empty(), !self.owned_effects.records.delayed_plasma_rings.is_empty(); Effect(Ef::EYE_OF_THE_STORM));
        tick!(self, tick_crystal_maiden, !self.crystal_maiden.is_idle(); Ability(Ab::BRILLIANCE_AURA));
        tick!(self, tick_luna, !self.luna.is_idle(); Ability(Ab::LUNAR_BLESSING));
        tick!(
            self,
            tick_wraith_king,
            !self.wraith_king.is_idle(),
            self.has_timed_summon(Ab::BONE_GUARD);
            Ability(Ab::VAMPIRIC_SPIRIT)
        );
        tick!(self, tick_juggernaut, ; Ability(Ab::BLADEFORM), Effect(Ef::BLADE_FURY), Effect(Ef::OMNISLASH));
        tick!(self, tick_phantom_assassin, !self.phantom_assassin.is_idle(); Ability(Ab::PHANTOM_STRIKE), Effect(Ef::BLUR_ACTIVE), Effect(Ef::BLURRED));
        tick!(self, tick_shadow_shaman, !self.shadow_shaman.is_idle());
        tick!(self, tick_mars, !self.mars.is_idle(); Ability(Ab::DAUNTLESS));
    }

    fn tick_undying_effects(&mut self) {
        self.tick_undying(false);
    }

    #[inline(never)]
    fn step_legion_to_ogre(&mut self) {
        tick!(self, tick_legion_commander, ; Ability(Ab::MOMENT_OF_COURAGE), Effect(Ef::DUEL));
        tick!(self, tick_ursa, ; Effect(Ef::EARTHSHOCK_MOVE));
        tick!(self, tick_spirit_breaker, ; Effect(Ef::CHARGE_OF_DARKNESS), Effect(Ef::PLANAR_POCKET_AURA), Effect(Ef::GREATER_BASH_KNOCKBACK));
        tick!(self, tick_dazzle, !self.dazzle.is_idle(); Effect(Ef::SHALLOW_GRAVE));
        tick!(
            self,
            tick_undying_effects,
            self.has_timed_summon(Ab::TOMBSTONE),
            !self.owned_effects.records.undying_bites.is_empty()
        );
        tick!(self, tick_night_stalker, ; Effect(Ef::CRIPPLING_FEAR_AURA));
        tick!(self, tick_warlock, self.has_ground_zone(Ab::UPHEAVAL), self.has_timed_summon(Ab::ELDRITCH_SUMMONING); Effect(Ef::WARLOCK_GOLEM_IMMOLATION));
        tick!(self, tick_earth_spirit, !self.earth_spirit.is_idle(); Ability(Ab::STONE_CALLER));
        tick!(self, tick_visage, !self.visage.is_idle(); Ability(Ab::GRAVEKEEPERS_CLOAK), Ability(Ab::SOUL_ASSUMPTION));
        tick!(self, tick_invoker, !self.invoker.is_idle(); Effect(Ef::GHOST_WALK));
        tick!(self, tick_orb_bonuses, ; Ability(Ab::QUAS), Ability(Ab::WEX), Ability(Ab::EXORT));
        tick!(self, tick_kez, !self.kez.is_idle(); Ability(Ab::SWITCH_DISCIPLINE), Effect(Ef::SHODO_SAI_PARRY));
        tick!(self, tick_morphling, !self.morphling.is_idle(); Effect(Ef::ATTRIBUTE_SHIFT_AGI), Effect(Ef::ATTRIBUTE_SHIFT_STR));
        tick!(self, tick_chaos_knight, !self.wave5a.is_idle(); Ability(Ab::ARMAGEDDON));
        tick!(self, tick_ogre_magi, !self.wave5a.is_idle());
    }

    #[inline(never)]
    fn step_venomancer_to_centaur(&mut self) {
        tick!(self, tick_venomous_gales, !self.venomancer.gales.is_empty());
        tick!(self, tick_bounty_hunter, !self.bounty_hunter.is_idle());
        tick!(self, tick_drow_ranger, !self.drow_ranger.is_idle(); Ability(Ab::PRECISION_AURA), Ability(Ab::MARKSMANSHIP));
        tick!(self, tick_lina, !self.lina.is_idle(); Effect(Ef::LINA_FIERY_SOUL));
        tick!(self, tick_omniknight, !self.omniknight.is_idle(); Ability(Ab::DEGEN_AURA), Effect(Ef::GUARDIAN_ANGEL_SELF));
        tick!(self, tick_vengefulspirit, ; Ability(Ab::VENGEANCE_AURA));
        tick!(
            self,
            tick_jakiro,
            !self.jakiro.is_idle(),
            !self.owned_effects.records.dual_breath_fires.is_empty(),
            !self.owned_effects.records.macropyres.is_empty()
        );
        tick!(self, tick_tusk, !self.tusk.is_idle(); Ability(Ab::BITTER_CHILL));
        tick!(self, tick_snapfire, !self.snapfire.is_idle());
        tick!(self, tick_dawnbreaker, !self.dawnbreaker.is_idle(); Ability(Ab::BREAK_OF_DAWN));
        tick!(self, tick_primal_beast, !self.primal_beast.is_idle(); Ability(Ab::COLOSSAL));
        tick!(self, tick_dark_seer, !self.dark_seer.is_idle(); Ability(Ab::NORMAL_PUNCH));
        tick!(self, tick_huskar, !self.huskar.is_idle());
        tick!(self, tick_medusa, !self.medusa.is_idle());
        tick!(self, tick_centaur, !self.centaur.is_idle(); Ability(Ab::RETALIATE));
    }

    #[inline(never)]
    fn step_bloodseeker_to_disruptor(&mut self) {
        tick!(self, tick_bloodseeker, !self.bloodseeker.is_idle(), !self.owned_effects.records.blood_rites.is_empty(); Ability(Ab::THIRST), Ability(Ab::RUPTURE), Effect(Ef::BLOODRAGE));
        tick!(self, tick_slardar, !self.slardar.is_idle(); Ability(Ab::SEABORN_SENTINEL), Ability(Ab::BASH_OF_THE_DEEP));
        tick!(self, tick_leshrac, !self.leshrac.is_idle(); Effect(Ef::LESHRAC_NIHILISM), Effect(Ef::LESHRAC_NIHILISM_DEBUFF));
        tick!(self, tick_bristleback, !self.bristleback.is_idle(); Ability(Ab::QUILL_SPRAY));
        tick!(self, tick_muerta, !self.muerta.is_idle());
        tick!(self, tick_alchemist, !self.alchemist.is_idle(); Ability(Ab::GOBLINS_GREED));
        tick!(
            self,
            tick_windrunner,
            !self.windrunner.is_idle(),
            !self.owned_effects.records.powershot_arrows.is_empty(),
            !self.owned_effects.records.gale_zones.is_empty()
        );
        tick!(self, tick_life_stealer, !self.life_stealer.is_idle(); Effect(Ef::OPEN_WOUNDS));
        tick!(self, tick_magnataur, !self.magnataur.is_idle());
        tick!(self, tick_nyx_assassin, !self.nyx.is_idle(); Ability(Ab::SCARAB_METABOLISM), Effect(Ef::NYX_BURROW));
        tick!(self, tick_ancient_apparition, !self.ancient_apparition.is_idle(), !self.owned_effects.records.vortices.is_empty(); Effect(Ef::COLD_FEET), Effect(Ef::ICE_BLAST));
        tick!(self, tick_disruptor, !self.disruptor.is_idle(); Ability(Ab::GLIMPSE), Effect(Ef::THUNDER_STRIKE));
    }

    #[inline(never)]
    fn step_tiny_to_enigma(&mut self) {
        tick!(self, tick_tiny, !self.tiny.is_idle());
        tick!(self, tick_hoodwink, !self.hoodwink.is_idle());
        tick!(self, tick_kunkka, !self.kunkka.is_idle());
        tick!(self, tick_sand_king, !self.sand_king.is_idle(); Ability(Ab::EPICENTER));
        tick!(self, tick_pugna, !self.pugna.is_idle());
        tick!(
            self,
            tick_dark_willow,
            !self.dark_willow.is_idle() || !self.owned_effects.records.terrorizes.is_empty()
        );
        tick!(self, tick_storm_spirit, !self.storm_spirit.is_idle(); Ability(Ab::GALVANIZED));
        tick!(self, tick_doom_bringer, !self.doom_bringer.is_idle(); Ability(Ab::DEVOUR), Ability(Ab::SCORCHED_EARTH), Effect(Ef::SCORCHED_EARTH));
        tick!(self, tick_mirana, !self.mirana.is_idle());
        tick!(self, tick_enigma, !self.enigma.is_idle(); Ability(Ab::EVENT_HORIZON));
    }

    #[inline(never)]
    fn step_shredder_to_underlord(&mut self) {
        tick!(self, tick_shredder, !self.shredder.is_idle());
        tick!(
            self,
            tick_obsidian_destroyer,
            !self.obsidian_destroyer.is_idle()
        );
        tick!(self, tick_winter_wyvern, !self.winter_wyvern.is_idle(); Ability(Ab::ELDWURMS_EDDA), Effect(Ef::WINTERS_CURSE_AURA));
        tick!(self, tick_weaver, !self.weaver.is_idle(); Ability(Ab::TIME_LAPSE));
        tick!(self, tick_shadow_demon, !self.shadow_demon.is_idle());
        tick!(self, tick_faceless_void, !self.faceless_void.is_idle());
        tick!(self, tick_furion, !self.furion.is_idle());
        tick!(self, tick_clinkz, !self.clinkz.is_idle());
        tick!(self, tick_rattletrap, !self.rattletrap.is_idle());
        tick!(self, tick_bane, !self.bane.is_idle());
        tick!(self, tick_templar_assassin, !self.templar_assassin.is_idle(); Ability(Ab::INNER_PEACE));
        tick!(self, tick_puck, !self.puck.is_idle());
        tick!(self, tick_batrider, !self.batrider.is_idle());
        tick!(self, tick_treant, !self.treant.is_idle(); Ability(Ab::NATURES_GUISE));
        tick!(self, tick_enchantress, !self.enchantress.is_idle());
        tick!(self, tick_underlord, !self.underlord.is_idle(); Ability(Ab::ATROPHY_AURA));
    }

    #[inline(never)]
    fn step_ember_to_naga(&mut self) {
        tick!(self, tick_ember_spirit, !self.ember_spirit.is_idle(); Ability(Ab::IMMOLATION));
        tick!(self, tick_void_spirit, !self.void_spirit.is_idle());
        tick!(self, tick_phoenix, !self.phoenix.is_idle(); Ability(Ab::DYING_LIGHT));
        tick!(self, tick_pangolier, !self.pangolier.is_idle(); Ability(Ab::FORTUNE_FAVORS_THE_BOLD));
        tick!(self, tick_marci, !self.marci.is_idle());
        tick!(self, tick_grimstroke, !self.grimstroke.is_idle());
        tick!(self, tick_monkey_king, !self.monkey_king.is_idle(); Ability(Ab::WUKONGS_COMMAND));
        tick!(self, tick_troll_warlord, !self.troll_warlord.is_idle(); Effect(Ef::FERVOR_STACKS));
        tick!(self, tick_phantom_lancer, !self.phantom_lancer.is_idle(); Ability(Ab::PHANTOM_RUSH));
        tick!(self, tick_terrorblade, !self.terrorblade.is_idle(); Ability(Ab::DARK_UNITY), Effect(Ef::METAMORPHOSIS));
        tick!(self, tick_naga_siren, !self.naga_siren.is_idle(); Ability(Ab::EELSKIN));
    }

    #[inline(never)]
    fn step_lycan_to_wisp(&mut self) {
        tick!(self, tick_lycan, self.has_timed_summon(Ab::SUMMON_WOLVES); Ability(Ab::FERAL_IMPULSE), Effect(Ef::SHAPESHIFT));
        tick!(self, tick_beastmaster, !self.beastmaster.is_idle(), self.has_timed_summon(Ab::SUMMON_RAZORBACK); Ability(Ab::INNER_BEAST));
        tick!(self, tick_broodmother, !self.broodmother.is_idle());
        tick!(self, tick_techies, !self.techies.is_idle());
        tick!(self, tick_tinker, !self.tinker.is_idle());
        tick!(self, tick_kotl, !self.kotl.is_idle(); Ability(Ab::SPIRIT_FORM), Ability(Ab::BRIGHT_SPEED));
        tick!(self, tick_elder_titan, !self.elder_titan.is_idle(); Ability(Ab::NATURAL_ORDER));
        tick!(self, tick_ringmaster, !self.ringmaster.is_idle());
        tick!(self, tick_largo, !self.largo.is_idle());
        tick!(self, tick_bex, !self.bex.is_idle());
        tick!(self, tick_oracle, !self.oracle.is_idle(), !self.owned_effects.records.rain_zones.is_empty(); Ability(Ab::PROGNOSTICATE), Ability(Ab::DIVINERS_DECK), Effect(Ef::ORACLE_FORTUNES_END));
        tick!(self, tick_wisp, !self.wisp.is_idle(); Ability(Ab::WISP_SPIRITS));
        tick!(self, tick_chen, !self.chen.is_idle(); Ability(Ab::DIVINE_FAVOR), Effect(Ef::PENITENCE), Effect(Ef::HOLY_PERSUASION));
        tick!(self, tick_brewmaster, !self.brewmaster.is_idle(); Ability(Ab::DRUNKEN_BRAWLER), Ability(Ab::PERMANENT_IMMOLATION), Effect(Ef::DRUNKEN_BRAWLER));
        tick!(self, tick_meepo, !self.meepo.is_idle(); Ability(Ab::DIVIDED_WE_STAND), Ability(Ab::GEOMANCY));
    }

    #[inline(never)]
    fn step_specialists(&mut self) {
        tick!(self, tick_rubick, !self.rubick.is_idle(); Ability(Ab::SPELL_STEAL), Ability(Ab::ARCANE_SUPREMACY), Ability(Ab::CURIOSITY), Effect(Ef::ARCANE_SUPREMACY), Effect(Ef::CURIOSITY));
        tick!(self, tick_arc_warden, !self.arc_warden.is_idle());
        tick!(self, tick_lone_druid, !self.lone_druid.is_idle(); Ability(Ab::LONE_DRUID_SPIRIT_LINK));
    }

    fn has_timed_summon(&self, ability: Ab) -> bool {
        self.timed_summons
            .0
            .iter()
            .any(|summon| summon.ability == ability)
    }

    fn has_ground_zone(&self, ability: Ab) -> bool {
        self.owned_effects
            .records
            .ground_zones
            .iter()
            .any(|zone| zone.ability == ability)
    }
}
