// SPDX-License-Identifier: CC0-1.0

//! `CancelPipelineExecution` is one of the operations this service's DATA endpoint
//! publishes no route for — it addresses one pipeline execution, and the only
//! operation that mints one is unpublished too — so there is no cancellation to
//! cover here: every request naming it is answered the endpoint's unknown-operation
//! document from the request line alone.
//!
//! That rule is covered by `unpublished_data_operations`, with and without the
//! `reason` this operation's input models.
