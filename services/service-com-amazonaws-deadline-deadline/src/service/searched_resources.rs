// SPDX-License-Identifier: CC0-1.0

//! The stage this API's front door takes once it knows WHO is calling: WHICH resources a
//! search is authorized against — and what it answers a search that names none.
//!
//! # The rule
//!
//! Deadline Cloud's management API is reached through a REST front door that decides whether
//! the caller may perform the action it asked for ON THE RESOURCES THE REQUEST NAMES, before
//! anything behind that layer reads the rest of the call. Most operations of this model name
//! that resource in the URI (`/farms/{farmId}`, `/farms/{farmId}/queues/{queueId}`, …), which
//! the model requires, so the model itself guarantees one is named and this stage has nothing
//! to decide for them.
//!
//! The four SEARCHES are the exception: each is scoped to a LIST of resources the body names
//! — the fleets a worker search covers, the queues a job, step or task search covers — and a
//! list is what a request can send carrying nothing at all. A search that names no resource
//! gives that layer nothing to authorize the caller against, so it is refused there, with that
//! layer's own answer and never with one of this service's modelled errors: HTTP 401, the wire
//! error code `UnauthorizedException` in `x-amzn-errortype`, and the one fixed sentence
//! `Unauthorized` under a lowercase `message`, with nothing else in the body — the same
//! refusal, stated in the same one place ([`::service_common::front_door`]), as the one this
//! endpoint gives a caller it could not verify at all ([`super`]). The model declares no such
//! shape, because the layer that answers is not the service.
//!
//! Which member carries those resources is read off the model, per operation
//! ([`SEARCHED_RESOURCES`]): `fleetIds` on `SearchWorkers`, "[t]he fleet ID of the workers to
//! search for", and `queueIds` on `SearchJobs`, `SearchSteps` and `SearchTasks`, "[t]he queue
//! ID to use in the job search"
//! (`smithy_query(query="operation", operation="SearchWorkers,SearchJobs,SearchSteps,SearchTasks")`).
//!
//! # Where it lands
//!
//! Ahead of everything the service itself would say about such a request: ahead of the front
//! door's own body-schema validation and ahead of the operation's modelled
//! `ValidationException`, because authorizing the caller for a resource comes before reading
//! what the call says about it. That those members are also `@required` and `@length min 1`
//! does not decide WHICH layer answers a request that breaks them, and the recorded answers of
//! this API show the two apart: a search that NAMES a fleet and breaks a modelled bound of its
//! own body — a `pageSize` past the ceiling the model publishes for it — is answered by the
//! body-schema layer, in that layer's bracketed finding about the value, while a search that
//! names no fleet at all is answered here, with the 401 the caller stage states. Both callers
//! are ones this endpoint accepts: it is what the request names, not who sent it, that tells
//! the two answers apart.
//!
//! It is taken in [`::smithy_server_runtime::Service::override_operation`], the one seam that
//! sees the whole request ahead of the modelled walk — a refused request reaches no handler,
//! so it reads nothing and leaves the store as it was.
//!
//! A search that DOES name a resource passes untouched and keeps every answer this service
//! gives it: the body-schema layer's findings about the rest of the body, this service's own
//! `ValidationException` for the values the URI carries, the resource refusals its handler
//! raises, and the results.
//!
//! Nothing here reads a credential or any state, and neither whether a named fleet or queue
//! EXISTS nor whether the identifier naming it is well formed is decided here: that a resource
//! is named at all is all this stage reads. Those questions are the service's own, answered
//! behind the door.

use ::aws_smithy_runtime_api::http::Request as RtRequest;

/// One search operation: the modelled operation name the protocol routes a request by, and
/// the body member that names the resources the search covers.
///
/// Every other operation of this model carries its target in a URI label the model requires
/// (see the module docs), so none of them is listed here.
struct SearchedResources {
    /// The operation, as the model names it and the routing key spells it.
    operation: &'static str,
    /// The member whose entries name the resources the search is authorized against, as the
    /// restJson1 body spells it.
    resources: &'static str,
}

/// The four searches of this model, each with the member that names what it searches.
const SEARCHED_RESOURCES: [SearchedResources; 4] = [
    SearchedResources {
        operation: "SearchJobs",
        resources: "queueIds",
    },
    SearchedResources {
        operation: "SearchSteps",
        resources: "queueIds",
    },
    SearchedResources {
        operation: "SearchTasks",
        resources: "queueIds",
    },
    SearchedResources {
        operation: "SearchWorkers",
        resources: "fleetIds",
    },
];

/// Whether the front door can read a resource that the request `req` to `operation` is
/// authorized against.
///
/// True for every operation that is not one of the four searches: there the model carries the
/// target in a URI label it requires, so a resource is named and this stage has nothing to
/// decide.
///
/// For a search, it is whether the body sends its scope member carrying at least one
/// identifier: a member the request omits, sends null, sends as something other than a list,
/// sends empty, or fills with blank strings alone names no resource. An entry is read for its
/// PRESENCE as a non-empty string and not for its form — a value in that slot names what the
/// caller asked to search — so a malformed identifier, and one naming nothing, are left to the
/// layers behind the door.
///
/// A body no reader can take members out of at all — absent, or not a JSON object — names no
/// resource either, and is refused the same way rather than left to the body-schema layer
/// behind the door: the caller is authorized for a resource BEFORE the body is read as the
/// operation's input, so there is no reading of it that could answer first. The bytes are
/// always there to read: every request reaches a service through the router's `dispatch`,
/// which is handed the WHOLE body already buffered
/// (`::smithy_server_runtime::MultiServiceRouter`'s `http::Request<bytes::Bytes>`), so a body
/// this endpoint serves is never a stream whose bytes are still to come.
pub(super) fn names_searched_resources(operation: &str, req: &RtRequest) -> bool {
    let Some(searched) = SEARCHED_RESOURCES
        .iter()
        .find(|searched| searched.operation == operation)
    else {
        return true;
    };
    let read = req
        .body()
        .bytes()
        .map(::serde_json::from_slice::<::serde_json::Value>);
    let Some(Ok(::serde_json::Value::Object(members))) = read else {
        return false;
    };
    members
        .get(searched.resources)
        .and_then(::serde_json::Value::as_array)
        .is_some_and(|named| {
            named
                .iter()
                .any(|id| id.as_str().is_some_and(|id| !id.is_empty()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request carrying `body`, as the pre-dispatch seam sees one.
    fn request(body: ::serde_json::Value) -> RtRequest {
        RtRequest::new(::aws_smithy_types::body::SdkBody::from(body.to_string()))
    }

    /// RULE: a search names a resource exactly when its scope member carries at least one
    /// identifier; every other operation names one by the model's own requirement.
    ///
    /// The rows differ along the operation (each of the four searches and two calls that
    /// search nothing), along what the member carries (one identifier, several, none, blanks,
    /// a value that is no list, null), and along whether the request carries that member — or
    /// a body at all.
    #[test]
    fn a_search_names_a_resource_only_when_its_scope_carries_an_identifier() {
        let queue = "queue-00000000000000000000000000000001";
        let fleet = "fleet-00000000000000000000000000000002";
        // (case, the routing key, the body, whether a resource is named)
        let rows: Vec<(&str, &str, ::serde_json::Value, bool)> = vec![
            (
                "a worker search naming one fleet",
                "SearchWorkers",
                ::serde_json::json!({"fleetIds": [fleet], "itemOffset": 0}),
                true,
            ),
            (
                "a task search naming several queues",
                "SearchTasks",
                ::serde_json::json!({
                    "queueIds": [queue, "queue-0000000000000000000000000000000a"],
                }),
                true,
            ),
            (
                "a job search naming an identifier of no modelled form",
                "SearchJobs",
                ::serde_json::json!({"queueIds": ["not-a-queue-id"]}),
                true,
            ),
            (
                "a worker search naming no fleet",
                "SearchWorkers",
                ::serde_json::json!({"fleetIds": [], "itemOffset": 0}),
                false,
            ),
            (
                "a job search naming no queue",
                "SearchJobs",
                ::serde_json::json!({"queueIds": [], "itemOffset": 0}),
                false,
            ),
            (
                "a step search naming no queue",
                "SearchSteps",
                ::serde_json::json!({"queueIds": [], "itemOffset": 0}),
                false,
            ),
            (
                "a task search naming no queue",
                "SearchTasks",
                ::serde_json::json!({"queueIds": [], "itemOffset": 0}),
                false,
            ),
            (
                "a worker search whose scope carries blanks alone",
                "SearchWorkers",
                ::serde_json::json!({"fleetIds": ["", ""]}),
                false,
            ),
            (
                "a worker search carrying no scope member at all",
                "SearchWorkers",
                ::serde_json::json!({"itemOffset": 0}),
                false,
            ),
            (
                "a worker search sending its scope member null",
                "SearchWorkers",
                ::serde_json::json!({"fleetIds": null}),
                false,
            ),
            (
                "a worker search whose scope member is not a list",
                "SearchWorkers",
                ::serde_json::json!({"fleetIds": fleet}),
                false,
            ),
            (
                "a worker search carrying another search's member",
                "SearchWorkers",
                ::serde_json::json!({"queueIds": [fleet], "itemOffset": 0}),
                false,
            ),
            (
                "a worker search whose body is not an object",
                "SearchWorkers",
                ::serde_json::json!("fleetIds"),
                false,
            ),
            (
                "an operation that searches nothing, carrying an empty list",
                "ListWorkers",
                ::serde_json::json!({"fleetIds": []}),
                true,
            ),
            (
                "an operation that searches nothing, carrying no body members",
                "GetFarm",
                ::serde_json::json!({}),
                true,
            ),
        ];

        for (case, operation, body, names) in rows {
            let actual = names_searched_resources(operation, &request(body));
            assert_eq!(
                actual, names,
                "case {case:?}: expected the stage to read a named resource = {names}, got \
                 {actual}"
            );
        }
    }
}
