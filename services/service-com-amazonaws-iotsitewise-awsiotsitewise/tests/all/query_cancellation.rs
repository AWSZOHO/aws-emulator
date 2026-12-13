// SPDX-License-Identifier: CC0-1.0

//! `CancelQuery` is one of the operations this service's DATA endpoint publishes no
//! route for, so there is no end-to-end behaviour to cover here: every request
//! naming it is answered the endpoint's unknown-operation document from the request
//! line alone, before any workspace or query is resolved.
//!
//! That rule, the whole census it applies to and the published operations it does
//! not touch are covered by `unpublished_data_operations`; the cancellation STATE a
//! stored query can stand in — and the empty result a query that never completed
//! answers — is covered by `query_results`, which records it in the store the way
//! this cancel would have.
