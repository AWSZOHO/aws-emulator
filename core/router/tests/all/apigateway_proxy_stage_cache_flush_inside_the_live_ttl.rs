// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove a cached REST stage whose backend answers a fresh value per request and read what a
//! run of identical requests carried before and after `FlushStageCache` — the HOLD and the
//! FLUSH. Both are pinned, more sharply, by
//! [`super::apigateway_proxy_stage_cache_series_count_the_function_runs`], which counts the RUNS
//! of the function behind the stage (each miss one run, each hit none, and one more run per
//! entry a flush empties) and so cannot pass unless the entry was really held and the flush
//! really dropped it; and the whole trajectory — the hold over several times to live, the flush
//! dropping an entry whose time to live is still live, and a flush of the AUTHORIZERS cache
//! leaving the response cluster `AVAILABLE` — is this service crate's own
//! (`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/created_stage_response_cache.rs`,
//! which drives the same `$context.requestId` backend over the real wire path).
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
