// SPDX-License-Identifier: CC0-1.0

//! Superseded suite, intentionally empty.
//!
//! It was written on this branch to port the QuickSight dashboard, asset-bundle-export and
//! reported-member rows out of the router's one test target, which links every service crate
//! and has to stay inside the link budget. While the branch was in review mainline performed
//! that move itself, carrying the original suites over unchanged, so those rows now live
//! beside this file as `dashboard_create_and_describe.rs`, `asset_bundle_export.rs`,
//! `modelled_enum_catalogs.rs` and `reported_resource_members.rs` — a second copy of the same
//! tables would be duplication rather than coverage.
//!
//! The file is left without items because nothing in this checkout can remove a file; the
//! rules it drove are asserted by the four suites named above.
