//! Area-trigger loaded-grid resolver (`trigger_loaded_grid`) plus re-exports
//! of the static template and world catalogs from `world-static-data`.

pub(crate) mod trigger_loaded_grid;
pub(crate) use world_static_data::area::{trigger_template_catalog, trigger_world_catalog};
