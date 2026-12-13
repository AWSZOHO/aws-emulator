// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It pointed at the two suites that pinned the single-locked-copy rule for the Python
//! guest's arbitrary-precision arithmetic through the shared lock and manifest readers.
//! Those readers and the rules they stated — every declared dependency carried by the
//! committed lock, and ONE locked copy of each component the workspace pins deliberately, at
//! or past the release its manifests require — are now read over the same two files in
//! `services/smithy-model-embed/tests/all/workspace_locked_component_pins.rs`, in a crate
//! whose test target links that crate alone rather than every service crate of the
//! workspace, whose compiled code has to stay inside the link budget.
