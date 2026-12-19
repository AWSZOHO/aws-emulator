// SPDX-License-Identifier: CC0-1.0

//! The request this task is serving, for the one layer of this service the framework hands
//! no request.
//!
//! The framework refuses a request before any handler runs — a value outside a declared
//! bound, an absent `@required` member — and asks the service for the words through
//! `Service::override_refusal`, which is handed the violations ALONE: not the operation the
//! request was routed to, and not the document it carried. AWS Batch words some of those
//! refusals from exactly those two facts (`crate::state::enum_value_refusals`): the same
//! `state` member is refused as a job queue's state on one operation and as a bare state on
//! another, and a device permission is refused by naming the `hostPath` of the device that
//! carried it, which is a SIBLING member of the refused one.
//!
//! The seam that can see both is the operation wrapper
//! `Service::override_operation` hands back ([`super::request_id_header`]): it serves the
//! operation the routing table names, so the framework keeps the whole
//! deserialize → validate → handle → serialize walk, and it holds the request while that walk
//! runs. This module is the scope it opens around it, read back by the refusal seam.
//!
//! Scoped around ONE operation's run, so what is in scope belongs to that request and to no
//! other, and nothing is carried between requests. A refusal raised outside a served request
//! — the authentication refusal the router renders before this service is asked anything —
//! reads nothing here, and the refusal seam states the wording that needs neither fact.
//!
//! `service_common::restated_refusal` is the shared home of this plumbing's operation half,
//! and this service-local scope records it as its migration target the way the other
//! service-local copies of a refusal seam's plumbing do: that module carries the operation
//! and the words a refusal chose, and neither of its directions carries the request
//! DOCUMENT a device-permission refusal is worded from, so teaching it a served request
//! belongs to the migration rather than to this fix.

use std::future::Future;

/// What a layer handed no request can still read about the request being served.
#[derive(Debug, Clone, Default)]
pub struct ServedRequest {
    /// The operation the request was routed to, as this service's routing table names it
    /// (which is that operation's own [`smithy_server_runtime::Operation::NAME`]).
    ///
    /// Owned, because a routing key borrows from the request: the scope outlives no request,
    /// but a task-local cannot carry that borrow.
    pub operation: String,
    /// The request's body exactly as it arrived, for the wording that reads a member of the
    /// request other than the refused one.
    ///
    /// A copy of a body the server has already buffered whole, and dropped with the scope
    /// when the request is answered, so what one request can hold here is the ceiling the
    /// serving path admits a body at (`vendor/server`: a larger one is answered 413 before
    /// any handler sees it) rather than anything a caller can choose freely.
    pub body: Vec<u8>,
    /// The body exactly as the CALLER sent it, for a request this service's frontend reads
    /// differently from the document it dispatched ([`super::frontend_values`]), and `None`
    /// for every request dispatched exactly as it arrived.
    ///
    /// One rule of that frontend resolves a value to the spelling the modelled member holds
    /// while AWS KEEPS the spelling the caller sent, so the resource the handler stores is
    /// built from the request as sent. Kept only where the two documents differ, so an
    /// untouched request carries one copy and not two.
    pub as_sent: Option<Vec<u8>>,
    /// Whether the job queue this request RECONFIGURES dispatches its work to service
    /// environments, for the refusal worded from the kind of queue a
    /// `jobStateTimeLimitActions` entry is being attached to
    /// ([`crate::state::reconfigured_job_queue_kind`]); `None` for a request that
    /// reconfigures no stored job queue.
    pub queue_runs_service_environments: Option<bool>,
}

tokio::task_local! {
    /// The request this task is serving, put in scope by [`serving`] before the framework's
    /// walk begins.
    static SERVED_REQUEST: ServedRequest;
}

/// Run `served` with `request` in scope, so the layers inside it can read what is being
/// served.
pub async fn serving<T>(request: ServedRequest, served: impl Future<Output = T>) -> T {
    SERVED_REQUEST.scope(request, served).await
}

/// What `read` makes of the request this task is serving, and `None` outside a served
/// request.
pub fn with_served_request<T>(read: impl FnOnce(&ServedRequest) -> T) -> Option<T> {
    SERVED_REQUEST.try_with(read).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request in scope is the one being served, and outside any scope there is none to
    /// read — the refusal the router raises before an operation is served.
    #[tokio::test]
    async fn the_request_in_scope_is_the_one_being_served() {
        assert_eq!(
            with_served_request(|served| served.operation.clone()),
            None,
            "expected no served request outside one"
        );
        let request = ServedRequest {
            operation: "CreateJobQueue".to_string(),
            body: b"{\"state\":\"PAUSED\"}".to_vec(),
            as_sent: None,
            queue_runs_service_environments: None,
        };
        let read = serving(request, async {
            with_served_request(|served| (served.operation.clone(), served.body.clone()))
        })
        .await;
        assert_eq!(
            read,
            Some((
                "CreateJobQueue".to_string(),
                b"{\"state\":\"PAUSED\"}".to_vec()
            )),
            "expected the served operation and body in scope"
        );
    }
}
