// SPDX-License-Identifier: CC0-1.0

//! This suite's subject — the address this emulator used to announce in
//! `ReviewSourceSummary$sourceUrl` for a reviews page it served itself — no longer exists: that
//! member is "The URL where you can read the reviews at their source", the page the SOURCE
//! keeps for a listing on its own site, and this catalog holds no such page at any of those
//! sites, so the optional member is absent on every entry.
//!
//! What a review summary does state, and that it announces no address, is pinned by
//! [`crate::review_summaries_state_what_each_source_reports`] over the whole catalog and by
//! [`crate::listing_media_addresses`] over every endpoint base this emulator can be reached at.
