// SPDX-License-Identifier: CC0-1.0

//! This suite's subject — whether a review summary announces the page this emulator served its
//! reviews at — no longer exists: `ReviewSourceSummary$sourceUrl` is "The URL where you can
//! read the reviews at their source", the page the SOURCE keeps for a listing on its own site,
//! and this catalog holds no such page at any of those sites, so the optional member is absent
//! on every entry, for an unreviewed listing and a reviewed one alike.
//!
//! The walk over the whole catalog, the per-entry rule and the agreement between `SearchListings`
//! and `GetListing` moved to [`crate::review_summaries_state_what_each_source_reports`], which
//! also owns the `Entry` projection this crate's other suites read a summary through.
