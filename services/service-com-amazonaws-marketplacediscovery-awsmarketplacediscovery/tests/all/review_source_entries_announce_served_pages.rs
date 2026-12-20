// SPDX-License-Identifier: CC0-1.0

//! This suite's subject — the per-entry rule for a reviews page this emulator served itself and
//! announced in `ReviewSourceSummary$sourceUrl` — no longer exists: that member is "The URL
//! where you can read the reviews at their source", the page the SOURCE keeps for a listing on
//! its own site, and this catalog holds no such page at any of those sites, so the optional
//! member is absent on every entry.
//!
//! The per-entry rule as it now reads — every entry states its source, its rating and its count,
//! and announces no address — is pinned by
//! [`crate::review_summaries_state_what_each_source_reports`] over every entry of every summary
//! of the whole catalog.
