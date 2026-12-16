// SPDX-License-Identifier: CC0-1.0

//! `GetSprites`' published-footprint rules are pinned beside the rest of the
//! sprite-index suites, not here: `map_assets.rs` holds the golden tables of
//! published plates (`a_plate_is_reported_at_the_footprint_its_own_sheet_publishes`
//! carries the plates whose footprints this catalog reads per colour scheme)
//! and the packing rule
//! (`the_iconography_abuts_in_listing_order_and_wraps_at_the_sheet_width`),
//! while `published_plate_catalog.rs` holds the per-sheet comparisons. This
//! file deliberately carries no case of its own, so those rules are checked
//! once.
