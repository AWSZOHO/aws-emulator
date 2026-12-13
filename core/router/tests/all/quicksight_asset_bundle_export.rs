// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! Every call it made was a call to ONE service — including the plain HTTP fetch of the
//! address a finished job hands out, which this service serves itself — so it has moved
//! into that service's own crate, where its cases now live unchanged as
//! `services/service-com-amazonaws-quicksight-quicksight-20180401/tests/all/asset_bundle_export.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget: a suite
//! that needs a single service costs that budget nothing where it belongs.
