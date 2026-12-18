// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned by the siblings named
//! below, which publish and read the same two counters.
//!
//! It read what a deployed REST stage PUBLISHES to CloudWatch about its own response cache
//! for a method configured through a per-method settings path naming a resource path and an
//! HTTP method — one `CacheHitCount` and one `CacheMissCount` observation per request, 1 in
//! the counter the request belongs to and 0 in the other, a method whose settings cache
//! nothing observed in neither, and `FlushStageCache` making the next request a miss again.
//! Where that now lives:
//!
//! * the two counters per request, as the cache misses, hits and is flushed, are
//!   [`super::apigateway_proxy_stage_cache_series_count_the_function_runs`], whose rule states
//!   them in full — one observation of each counter per request, 1 in the one the request
//!   belongs to and 0 in the other, a stage with no cluster publishing NEITHER, and
//!   `FlushStageCache` adding one miss per emptied entry — and reads every one of them back
//!   through `GetMetricStatistics`, over a stage whose methods a Lambda function really runs;
//! * that a stage lacking the cluster publishes no cache series at all, beside the request
//!   counters, the latencies and the per-method dimensions, is
//!   [`super::apigateway_stage_request_metrics`], and the cluster gate itself is
//!   [`super::apigateway_stage_count_and_cache_cluster_gate`];
//! * the per-method `methodSettings` patch path — the resource path and HTTP method filled in
//!   by the caller, in both spellings of the pointer's leading separator — is applied and
//!   served as the setting of that method in
//!   [`super::apigateway_stage_cache_stale_until_flush`], which also pins the SERVING side of
//!   a held entry.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget; the next
//! change to touch this directory should delete it.
