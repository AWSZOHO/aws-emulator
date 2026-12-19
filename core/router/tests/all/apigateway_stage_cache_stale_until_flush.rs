// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read what a client is SERVED while a cached stage holds an entry and after
//! `FlushStageCache` stops holding it. The hold and the flush are pinned, more sharply, by
//! [`super::apigateway_proxy_stage_cache_series_count_the_function_runs`]: it reads the same
//! hold through the RUNS of the function behind the stage — each miss one run, each hit none,
//! one more run per entry a flush empties — so an entry that was not held, or a flush that did
//! not drop one, fails there. The serving side over several times to live, which is what this
//! suite spanned, is this service crate's own
//! (`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/created_stage_response_cache.rs`:
//! the same `$context.requestId` backend, rows differing in the time to live the settings name
//! and in how many consecutive requests one run is). Whether a stage may hold entries at all —
//! the cache-cluster gate — is [`super::apigateway_stage_count_and_cache_cluster_gate`]'s.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
