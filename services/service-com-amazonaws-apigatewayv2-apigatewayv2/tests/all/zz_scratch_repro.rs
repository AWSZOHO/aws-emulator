// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — a husk, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! It held the in-process reproductions this crate's fix for
//! `20261217T015435Z-apigatewayv2-data-plane-3-net-new-causes-websocket` was diagnosed with: the
//! reserved stage name written as a path prefix, and a stage pinned to one deployment serving
//! that deployment's snapshot while the api's integration moved under it. Both rules are STATED
//! and SPANNED by suites of their own —
//! [`crate::http_api_default_stage_name_is_not_a_path_prefix`] for the first, and
//! [`crate::stage_pinned_deployment_snapshot`] with
//! [`crate::auto_deploy_republishes`] for the second — so what was here was a second driving of
//! them, and it asserts nothing, on purpose.
