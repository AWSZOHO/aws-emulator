// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned in full by the siblings
//! named below, and the started-process trajectory it drove it over is pinned by the other
//! started-emulator suites of this same api surface.
//!
//! It read the stage RESPONSE CACHE and the two cache flushes as a client of the running
//! binary reaches them — that a method whose stage settings enable caching, on a cluster that
//! is up, is answered from the entry the cluster holds rather than by performing its
//! integration again, that `FlushStageCache` drops that entry however much of its time to live
//! is left, and that `FlushStageAuthorizersCache` empties a different cache and leaves the
//! cluster where it was. Where that now lives:
//!
//! * the rule itself, over the same host forms, times to live and run lengths, is
//!   [`super::apigateway_proxy_stage_cache_flush_inside_the_live_ttl`] with the router
//!   assembled in the test's own process, and
//!   `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/created_stage_response_cache.rs`
//!   in the crate that owns the stage;
//! * that a client holding nothing but a published invoke address reaches a freshly deployed
//!   stage over a real TLS socket of the STARTED binary, with no credential at all, is pinned
//!   by the started-emulator suites beside this one — among them
//!   [`super::apigateway_streamed_proxy_answer_on_a_started_emulator`],
//!   [`super::apigateway_started_token_authorizer_gate`] and
//!   [`super::apigateway_started_cognito_user_pools_gate`] — and by
//!   [`super::boot_serve`] for the boot itself.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
