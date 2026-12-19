// SPDX-License-Identifier: CC0-1.0

//! WHERE this service reaches the ONE id a request is answered under.
//!
//! Every Route 53 response names the request it answers: the `x-amzn-RequestId` header an SDK
//! surfaces as `ResponseMetadata.RequestId`, and the `RequestId` element of this service's
//! `<ErrorResponse>` envelope ([`super::envelope`]) are the same id for the same request. For
//! the operations that submit a change batch it is also the id the BATCH is recorded under,
//! which is what `ChangeBatchSummary$RequestId` ("the request ID of the call that submitted
//! the change batch. CloudTrail records the same value in `requestID`") is the join key
//! between a change, its history summary and its audit record.
//!
//! So the id has to be ONE value for one request, decided before the walk begins and readable
//! both by the handler that records it and by the seam that finishes the response. That rule
//! is the TREE's, not this service's: [`::service_common::query_error_envelope`] owns the
//! scope that decides it, the reader a handler takes it from and the idempotent reporters that
//! state it on the way out. This module is only the name this crate reaches them by, so no
//! second copy of any of it lives here.

pub use ::service_common::query_error_envelope::{
    answered_under_one_request_id, new_request_id, served_request_id,
    with_stated_request_id_header,
};
