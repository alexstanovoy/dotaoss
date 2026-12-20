//! Ordered camp compositions by size and spawn type.
//! These rosters are held until maps use the matching spawn ranges and all roster kinds can be offered.

use crate::NeutralKind as K;
use crate::NeutralKind;

/// Each size's rows in spawn type order, including flooded rows and empty rows.
pub const PATCH_CAMP_ROSTERS: [&[&[NeutralKind]]; 4] = [
    &[
        &[K::Kobold, K::Kobold, K::KoboldTunneler, K::KoboldTaskmaster],
        &[
            K::ForestTrollBerserker,
            K::ForestTrollBerserker,
            K::KoboldTaskmaster,
        ],
        &[
            K::ForestTrollBerserker,
            K::ForestTrollBerserker,
            K::ForestTrollHighPriest,
        ],
        &[K::GnollAssassin, K::GnollAssassin, K::GnollAssassin],
        &[K::FelBeast, K::FelBeast, K::Ghost],
        &[K::HarpyScout, K::HarpyScout, K::HarpyStorm],
        &[K::Tadpole, K::Tadpole, K::Tadpole],
    ],
    &[
        &[K::OgreMauler, K::OgreMauler, K::OgreMagi],
        &[K::GiantWolf, K::GiantWolf, K::AlphaWolf],
        &[K::Radigull, K::Radigull],
        &[
            K::SatyrTrickster,
            K::SatyrTrickster,
            K::SatyrSoulstealer,
            K::SatyrSoulstealer,
        ],
        &[K::MudGolem, K::MudGolem],
        &[K::OdobenusFootman, K::OdobenusFootman, K::OdobenusFrostmage],
        &[K::FrogletMage, K::Froglet, K::Froglet],
    ],
    &[
        &[K::CentaurOutrunner, K::CentaurKhan, K::CentaurOutrunner],
        &[K::EimermoleForeman, K::Eimermole],
        &[K::Wildkin, K::Wildkin, K::EnragedWildkin],
        &[K::PolarFurbolgChampion, K::PolarFurbolgUrsaWarrior],
        &[K::SatyrSoulstealer, K::SatyrSoulstealer, K::SatyrHellcaller],
        &[K::DarkTroll, K::DarkTroll, K::DarkTrollWarlord],
        &[K::GrownFrogMage, K::GrownFrog, K::GrownFrog],
    ],
    &[
        &[K::RockGolem, K::RockGolem, K::GraniteGolem],
        &[K::OgreSealPup, K::OgreSealPup, K::OgreSeal],
        &[K::FrostbittenGolem, K::FrostbittenGolem, K::IceShaman],
        &[K::BlackDrake, K::BlackDrake, K::BlackDragon],
        &[K::ProwlerAcolyte, K::ProwlerAcolyte, K::ProwlerShaman],
        &[],
        &[K::AncientFrogMage, K::AncientFrog, K::AncientFrog],
    ],
];
