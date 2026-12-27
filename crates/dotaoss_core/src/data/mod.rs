//! Item data and effects, exported only through catalogue rows.

mod item_mechanics;
pub use dotaoss_data::items;

pub(crate) use item_mechanics::ITEM_ROWS;
pub(crate) use items::ITEM_WARD_SENTRY;
