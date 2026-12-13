// SPDX-License-Identifier: CC0-1.0

//! Single integration-test target for this crate.
//!
//! Put a new suite at `tests/all/<name>.rs`: `automod` declares one `mod <name>;` per file
//! under `tests/all/`, so nothing is declared by hand and no suite can be left out.
//!
//! A suite left at the top level of `tests/` fails the build.

automod::dir!("tests/all");
