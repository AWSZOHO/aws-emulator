// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned by the siblings named
//! below, which drive it over the same Lambda-backed stage.
//!
//! It read what a deployed REST stage whose methods are RUN by an `AWS_PROXY` Lambda
//! integration serves while its cache cluster holds their answers — that a request the
//! cluster holds an unexpired entry for is answered with the integration not performed at
//! all, that a method whose settings do not cache it invokes the function for every request,
//! and that `FlushStageCache` sends the next request for that key back to the function —
//! observed through the per-run request id the handler answers. Where that now lives:
//!
//! * which requests reach the FUNCTION, over the same `AWS_PROXY` stage and the same per-run
//!   identification, is [`super::apigateway_proxy_stage_cache_series_count_the_function_runs`]:
//!   its rule is that a stage's `CacheMissCount` sum and its `IntegrationLatency` sample count
//!   are both exactly the number of distinct RUNS of its backing function — each miss one run,
//!   each hit none, and `FlushStageCache` one more per emptied entry — which cannot hold
//!   unless a held entry answers without the function and a flush returns the next request to
//!   it;
//! * the two flushes themselves — that `FlushStageCache` drops the entry however much of its
//!   time to live is left and the stage settles back on an `AVAILABLE` cluster, and that
//!   `FlushStageAuthorizersCache` empties a different cache and leaves that cluster where it
//!   was — are [`super::apigateway_proxy_stage_cache_flush_inside_the_live_ttl`];
//! * the serving side of a held entry, including the entry's time to live passing on its own
//!   and a method whose settings cache nothing performing its integration every time, is
//!   [`super::apigateway_stage_cache_stale_until_flush`], and the stage-level rule in the
//!   crate that owns the stage is
//!   `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/created_stage_response_cache.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget; the next
//! change to touch this directory should delete it.
