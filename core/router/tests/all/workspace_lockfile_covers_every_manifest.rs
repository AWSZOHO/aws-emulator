// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the TEXT of two generated files — the committed manifests and the committed
//! `Cargo.lock` — and paired them, starting no router and calling no service, so it needed
//! none of the service crates this crate's one integration-test target links, whose compiled
//! code has to stay inside the link budget.
//!
//! The rule it read, and the rules the suites built on its readers read — every declared
//! dependency carried by the lock; ONE locked copy of each component the workspace pins
//! deliberately, at or past the release it pins and below the release it refuses; an exact
//! requirement where the crates around a component are built against one release; and no
//! service manifest requirement admitting a release pinned away from — are now read over the
//! same two files in a crate whose test target links that crate alone, at
//! `services/smithy-model-embed/tests/all/workspace_locked_component_pins.rs`. The components
//! the suites that read through these readers pinned — the SQL engine, the JSON reader, the
//! Ed25519 pair and the Python guest's parser and arithmetic crates — are the rows of its
//! pinned-component table.
