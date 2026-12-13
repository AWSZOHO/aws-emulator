// SPDX-License-Identifier: CC0-1.0

//! `ListPipelineExecutions` is one of the operations this service's DATA endpoint
//! publishes no route for, so there is no listing to cover here: every request
//! naming it is answered the endpoint's unknown-operation document from the request
//! line alone, before any workspace or pipeline is resolved.
//!
//! That rule is covered by `unpublished_data_operations`, which exercises this
//! operation's route with and without the filters and the page size its input
//! models.
