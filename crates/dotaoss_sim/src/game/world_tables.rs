//! The one list of what a [`World`](crate::game::World) holds, and what of it the fingerprint covers.

/// Declares the world: its fields, [`World::new`] and [`World::hash`] come out of the one list, so a
/// part of the world cannot be left out of the fingerprint by forgetting it.
///
/// - `state`: whole-match values, eaten in the order written.
/// - `tables`: the component tables, eaten entity by entity, each row after the number of its table.
/// - `derived`: tables worked out afresh from the rest every tick; a copy of what is hashed.
/// - `scratch`: caches, buffers and what the map and the rules fix; none of it is state.
///
/// A field of `state` or `tables` is read by [`StateHash`](crate::engine::StateHash) and, in tests,
/// proven to move the fingerprint when it changes. `state` and `scratch` fields start from their
/// initialiser, which may name the fields before it.
#[macro_export]
macro_rules! world_tables {
    (@field_ty @lazy $ty:ty) => { $crate::engine::LazyBox<$ty> };
    (@field_ty $ty:ty) => { $ty };
    (@field_init @lazy) => { $crate::engine::LazyBox::new() };
    (@field_init = $init:expr) => { $init };
    (@impl_lazy @lazy $ty:ty) => {
        impl $crate::engine::LazyDefault for $ty {
            const EMPTY_HASH_ZERO: bool = true;
            #[inline]
            fn empty() -> &'static Self {
                static EMPTY: std::sync::LazyLock<$ty> = std::sync::LazyLock::new(<$ty>::default);
                &EMPTY
            }
        }
    };
    (@impl_lazy $ty:ty) => {};
    (@test_lazy_hash @lazy $ty:ty) => {
        {
            let mut empty_fnv = $crate::engine::Fnv::new();
            $crate::engine::StateHash::state_hash(
                &$crate::engine::LazyBox::<$ty>::new(),
                &mut empty_fnv,
            );
            let mut default_fnv = $crate::engine::Fnv::new();
            $crate::engine::StateHash::state_hash(&<$ty>::default(), &mut default_fnv);
            assert_eq!(
                empty_fnv.done(),
                default_fnv.done(),
                "LazyBox::<{}>::new() hash must equal Default::default() hash",
                std::any::type_name::<$ty>(),
            );
        }
    };
    (@test_lazy_hash $ty:ty) => {};
    (@test_lazy_idle @lazy $ty:ty) => {
        {
            assert!(
                <$ty>::default().is_idle(),
                "{}::default() must report is_idle() == true",
                std::any::type_name::<$ty>(),
            );
            assert!(
                !<$ty as $crate::engine::Specimen>::high().is_idle(),
                "{}::high() must report is_idle() == false",
                std::any::type_name::<$ty>(),
            );
        }
    };
    (@test_lazy_idle $ty:ty) => {};
    (@type $comp:ty, $custom:ty) => { $custom };
    (@type $comp:ty) => { $crate::engine::Table<$comp> };
    (@table $init:ident, $custom:ty) => { <$custom>::$init() };
    (@table $init:ident) => { $crate::engine::Table::$init() };
    (@table) => { $crate::engine::Table::new() };

    (
        $(#[$meta:meta])*
        pub struct World;

        state {
            $($(#[$sm:meta])* $svis:vis $sname:ident : $(@ $slazy:ident)? $sty:ty $(= $sinit:expr)?;)*
        }

        body {
            $($(#[$bm:meta])* $bvis:vis $bname:ident : $bcomp:ty $(= $binit:ident)?;)*
        }

        tables {
            $($(#[$tm:meta])* $tvis:vis $tname:ident : $comp:ty $(= $tinit:ident $(, $tcustom:ty)?)?;)*
        }

        derived {
            $($(#[$dm:meta])* $dvis:vis $dname:ident : $dcomp:ty $(= $dinit:ident)?;)*
        }

        scratch {
            $($(#[$xm:meta])* $xvis:vis $xname:ident : $(@ $xlazy:ident)? $xty:ty $(= $xinit:expr)?;)*
        }
    ) => {
        $(world_tables!(@impl_lazy $(@ $slazy)? $sty);)*
        $(world_tables!(@impl_lazy $(@ $xlazy)? $xty);)*

        $(#[$meta])*
        pub struct World {
            /// Explicit hero kit function table passed at match creation (excluded from StateHash).
            pub kits: &'static $crate::game::systems::kit_calls::KitCalls,
            $($(#[$sm])* $svis $sname: world_tables!(@field_ty $(@ $slazy)? $sty),)*
            $($(#[$bm])* $bvis $bname: $crate::engine::Table<$bcomp>,)*
            $($(#[$tm])* $tvis $tname: world_tables!(@type $comp $($(, $tcustom)?)?),)*
            $($(#[$dm])* $dvis $dname: $crate::engine::Table<$dcomp>,)*
            $($(#[$xm])* $xvis $xname: world_tables!(@field_ty $(@ $xlazy)? $xty),)*
        }

        impl World {
            /// A world at tick zero with nothing in it, on the Dota map.
            pub fn new(kits: &'static $crate::game::systems::kit_calls::KitCalls) -> World {
                $(let $sname = world_tables!(@field_init $(@ $slazy)? $(= $sinit)?);)*
                $(let $xname = world_tables!(@field_init $(@ $xlazy)? $(= $xinit)?);)*
                World {
                    kits,
                    $($sname,)*
                    $($bname: world_tables!(@table $($binit)?),)*
                    $($tname: world_tables!(@table $($tinit $(, $tcustom)?)?),)*
                    $($dname: world_tables!(@table $($dinit)?),)*
                    $($xname,)*
                }
            }

            /// Clears every body-ephemeral table row for `unit` (called when a body leaves the
            /// map on death, reset, or removal).
            pub fn clear_body_tables(&mut self, unit: $crate::engine::Entity) {
                $(self.$bname.remove(unit);)*
            }

            /// Clears every component table (`body`, `tables`, and `derived`) for `entity`.
            pub fn clear_all_tables(&mut self, entity: $crate::engine::Entity) {
                $(self.$bname.remove(entity);)*
                $(self.$tname.remove(entity);)*
                $(self.$dname.remove(entity);)*
            }

            /// Names every component table (`body`, `tables`, and `derived`) currently holding `entity`.
            #[cfg(any(test, feature = "testing"))]
            pub fn tables_holding(
                &self,
                entity: $crate::engine::Entity,
            ) -> impl Iterator<Item = &'static str> + '_ {
                [
                    $((stringify!($bname), self.$bname.contains(entity)),)*
                    $((stringify!($tname), self.$tname.contains(entity)),)*
                    $((stringify!($dname), self.$dname.contains(entity)),)*
                ]
                .into_iter()
                .filter_map(|(name, present)| present.then_some(name))
            }

            /// A fingerprint of everything a tick acts on: the match-wide state, then every live entity
            /// with a row for each table it has.
            pub fn hash(&self) -> u64 {
                /// The number each hashed table is told by.
                #[allow(non_camel_case_types, dead_code)]
                #[repr(u8)]
                enum Row {
                    $($bname,)*
                    $($tname),*
                }

                let mut fnv = $crate::engine::Fnv::new();
                $($crate::engine::StateHash::state_hash(&self.$sname, &mut fnv);)*
                for entity in self.entities.iter() {
                    fnv.entity(entity);
                    $(
                        if let Some(row) = self.$bname.get(entity) {
                            fnv.u8(Row::$bname as u8);
                            $crate::engine::StateHash::state_hash(row, &mut fnv);
                        }
                    )*
                    $(
                        self.$tname.hash_row(entity, Row::$tname as u8, &mut fnv);
                    )*
                }
                fnv.done()
            }
        }

        #[cfg(test)]
        mod fingerprint {
            use super::*;
            use $crate::engine::Specimen;

            #[test]
            fn every_part_of_the_world_moves_the_fingerprint() {
                $({
                    let mut world = World::new(&$crate::game::systems::kit_calls::STUB_KITS);
                    world.$sname = <world_tables!(@field_ty $(@ $slazy)? $sty) as Specimen>::low();
                    let low = world.hash();
                    world.$sname = <world_tables!(@field_ty $(@ $slazy)? $sty) as Specimen>::high();
                    assert_ne!(
                        low,
                        world.hash(),
                        "the fingerprint ignores {}",
                        stringify!($sname)
                    );
                })*
                $({
                    let mut world = World::new(&$crate::game::systems::kit_calls::STUB_KITS);
                    let entity = world.spawn();
                    let none = world.hash();
                    world.$bname.insert(entity, <$bcomp as Specimen>::low());
                    let low = world.hash();
                    world.$bname.insert(entity, <$bcomp as Specimen>::high());
                    let high = world.hash();
                    assert!(
                        none != low && low != high && none != high,
                        "the fingerprint ignores {}",
                        stringify!($bname)
                    );
                })*
                $({
                    let mut world = World::new(&$crate::game::systems::kit_calls::STUB_KITS);
                    let entity = world.spawn();
                    let none = world.hash();
                    world.$tname.insert(entity, <$comp as Specimen>::low());
                    let low = world.hash();
                    world.$tname.insert(entity, <$comp as Specimen>::high());
                    let high = world.hash();
                    assert!(
                        none != low && low != high && none != high,
                        "the fingerprint ignores {}",
                        stringify!($tname)
                    );
                })*
                $crate::game::owned_effect_records::OwnedEffectRecords::assert_pool_fingerprints();
            }

            #[test]
            fn lazy_box_empty_hash_matches_default_for_all_world_states() {
                $(world_tables!(@test_lazy_hash $(@ $slazy)? $sty);)*
            }

            #[test]
            fn lazy_state_is_idle_matches_default_and_rejects_specimen_high() {
                $(world_tables!(@test_lazy_idle $(@ $slazy)? $sty);)*
                assert!($crate::game::Fissures::default().is_idle());
                assert!(!<$crate::game::Fissures as Specimen>::high().is_idle());
            }
        }
    };
}
pub use world_tables;
