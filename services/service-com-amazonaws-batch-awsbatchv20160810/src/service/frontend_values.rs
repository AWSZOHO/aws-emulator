// SPDX-License-Identifier: CC0-1.0

//! How this service's frontend READS three values of a request body, before the model's
//! constraint walk sees them.
//!
//! Every rule is recorded behaviour of AWS Batch that is WIDER than a constraint the model
//! declares, so a request AWS accepts is refused unless the value is read the way Batch reads
//! it. None of them invents a value: each only resolves what the caller sent to the spelling
//! the modelled member holds, or drops a member that states nothing.
//!
//! * **An empty tag map is no tags.** `TagrisTagsMap` is `@length(min: 1, max: 50)` and the
//!   tag map arrives on Batch's own control-plane operations as an OPTIONAL member
//!   (`smithy_query(query="operation", operation="CreateComputeEnvironment")` — `tags` is not
//!   `@required` on any of them but the tagging endpoint's own write). A caller that supplies
//!   no tags — which is what an SDK wrapper or a template interpolating an empty variable
//!   sends — carries the member as an empty map, and the create is ACCEPTED: the resource is
//!   created with no tags and both tag surfaces report an empty map for it. The member's own
//!   minimum governs the entries of a map that is there to carry entries, so an empty one is
//!   read as the absent optional member it amounts to. The tagging endpoint's own write is
//!   left exactly as sent: `TagResource$tags` is `@required`, so an empty map there is a
//!   caller that named no tag to apply and is refused by that layer.
//! * **A listing's job status is read in any case.** `ListJobs$jobStatus` selects jobs by
//!   status, and the same status in either case selects the same jobs: a listing for the
//!   lower-case spelling of a `JobStatus` answers the page the declared spelling answers. So a
//!   status that matches a value the member's enum declares apart from its case is read as
//!   that declared value, and only a status that is no value of the enum in any case is
//!   refused — in that member's own words ([`crate::state::enum_value_detail`]).
//! * **A zero job execution timeout states no timeout.**
//!   `UpdatePolicy$jobExecutionTimeoutMinutes` is `@range(min: 1, max: 7200)`, so no policy can
//!   hold a job execution to zero minutes: zero is what a caller sends for a timeout it is not
//!   setting, and such an update is accepted — the policy is stored holding the timeout the
//!   member's own doc defaults it to, which is what a later read of the environment reports.
//!   A value that really is outside the range is left as sent and refused in that member's own
//!   sentence ([`crate::state::job_execution_timeout_range_message`]).
//!
//! # Why a seam and not a line in each handler
//!
//! Each value is refused BEFORE any handler runs: the framework's centralized walk checks
//! the constraints the model declares as it builds the input, so a handler never sees the
//! empty map, the lower-case status or the zero timeout at all. The only place the decision is
//! still open is the request, so the rules live in a rewrite of the body the dispatched
//! request carries ([`crate::service::request_id_header`] applies it), and deserialization,
//! constraint validation, the handler and every response stay the framework's and this
//! service's own. The caller's own request is what was authenticated — authentication happens
//! before any operation is named — and the
//! [`OperationContext`](smithy_server_runtime::OperationContext) still carries the parts the
//! client sent.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::serde_json::{Map, Value};

use super::{TAGGING_ENDPOINT_OPERATIONS, TAGS_MEMBER};

/// The member a listing's job-status selector arrives on (`ListJobs$jobStatus`,
/// `ListServiceJobs$jobStatus`).
const JOB_STATUS_MEMBER: &str = "jobStatus";

/// The operation whose request carries an infrastructure update policy
/// (`UpdateComputeEnvironment$updatePolicy`), which is the one request the zero-timeout rule
/// is about.
const UPDATE_POLICY_OPERATION: &str = "UpdateComputeEnvironment";

/// The member an `UpdateComputeEnvironment` carries its infrastructure update policy on.
const UPDATE_POLICY_MEMBER: &str = "updatePolicy";

/// The member of that policy that bounds the job execution
/// (`UpdatePolicy$jobExecutionTimeoutMinutes`).
const JOB_EXECUTION_TIMEOUT_MEMBER: &str = "jobExecutionTimeoutMinutes";

/// The header a request states the length of its body in, which a rewritten body changes.
const CONTENT_LENGTH_HEADER: &str = "content-length";

/// `req` as this service's frontend reads it, or `None` when it is already read exactly as
/// sent — which is every request but the ones this module's rules apply to.
///
/// `operation` is the name this service's routing table resolved for the request, which is
/// what says whether the tag map arrived on the tagging endpoint and which value set a status
/// selector is read against.
pub(super) fn as_read(operation: &str, req: &RtRequest) -> Option<RtRequest> {
    let bytes = req.body().bytes()?;
    if !carries_a_read_member(bytes) {
        return None;
    }
    let Ok(Value::Object(mut body)) = ::serde_json::from_slice::<Value>(bytes) else {
        return None;
    };
    // Each rule reports whether it changed the document; all of them run, so a request
    // carrying more than one such value is read correctly in one pass.
    let dropped = drop_empty_tag_map(operation, &mut body);
    let folded = fold_job_status(operation, &mut body);
    let unstated = drop_zero_job_execution_timeout(operation, &mut body);
    if !dropped && !folded && !unstated {
        return None;
    }
    rebuilt(req, &Value::Object(body))
}

/// Whether `body` names any of the members these rules read, which is what decides whether it
/// is worth parsing at all.
///
/// A scan for the member NAMES, not for the values: the framework parses every body once
/// already, so a request naming none of them must not pay for a second parse. A name that
/// appears somewhere else in the document (inside a tag key, say) only means the body is
/// parsed and then handed on untouched, which is what every rule below answers for it anyway.
fn carries_a_read_member(body: &[u8]) -> bool {
    [TAGS_MEMBER, JOB_STATUS_MEMBER, JOB_EXECUTION_TIMEOUT_MEMBER]
        .iter()
        .any(|member| {
            body.windows(member.len())
                .any(|window| window == member.as_bytes())
        })
}

/// Drop a `tags` member that arrived as an EMPTY map on an operation of Batch's own control
/// plane, reporting whether it was there.
///
/// The tagging endpoint's operations are left alone: `TagResource$tags` is the one `tags`
/// member this model declares `@required`, so an empty map is a different request there.
fn drop_empty_tag_map(operation: &str, body: &mut Map<String, Value>) -> bool {
    if TAGGING_ENDPOINT_OPERATIONS.contains(&operation) {
        return false;
    }
    let empty = body
        .get(TAGS_MEMBER)
        .and_then(Value::as_object)
        .is_some_and(Map::is_empty);
    if empty {
        body.remove(TAGS_MEMBER);
    }
    empty
}

/// Re-case a `jobStatus` that names a declared status in another case to the spelling that
/// status is declared with, reporting whether the document changed.
///
/// A value that matches no declared status in any case is left exactly as sent, so the walk
/// still refuses it and the refusal still echoes what the caller wrote.
fn fold_job_status(operation: &str, body: &mut Map<String, Value>) -> bool {
    let Some(declared) = status_selector(operation) else {
        return false;
    };
    let Some(stated) = body.get(JOB_STATUS_MEMBER).and_then(Value::as_str) else {
        return false;
    };
    let Some(resolved) = declared
        .iter()
        .find(|value| value.eq_ignore_ascii_case(stated))
    else {
        return false;
    };
    if *resolved == stated {
        return false;
    }
    let resolved = (*resolved).to_string();
    body.insert(JOB_STATUS_MEMBER.to_string(), Value::String(resolved));
    true
}

/// A `jobExecutionTimeoutMinutes` that states ZERO is read as an update policy that states no
/// timeout, reporting whether it was there.
///
/// Zero is not a timeout: the member's published range starts at 1, so no policy can hold a
/// job execution to zero minutes. It is what a caller sends for a timeout it is not setting —
/// the value an integer carries when it is left unset — and such an update is ACCEPTED, with
/// the policy taking the timeout its own doc defaults it to
/// ([`crate::state::job_execution_timeout_in_force`]). The member is therefore removed here,
/// so the request says what it means before the walk holds the value to a range a stated
/// timeout is what carries.
fn drop_zero_job_execution_timeout(operation: &str, body: &mut Map<String, Value>) -> bool {
    if operation != UPDATE_POLICY_OPERATION {
        return false;
    }
    let Some(policy) = body
        .get_mut(UPDATE_POLICY_MEMBER)
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    let zero = policy
        .get(JOB_EXECUTION_TIMEOUT_MEMBER)
        .and_then(Value::as_i64)
        == Some(0);
    if zero {
        policy.remove(JOB_EXECUTION_TIMEOUT_MEMBER);
    }
    zero
}

/// The value set the job-status selector of `operation` is read against, and `None` for an
/// operation that has no such selector.
///
/// Each set is the model's own, through the generated value constant of the enum that
/// operation's member targets (`ListJobs$jobStatus` -> `JobStatus`,
/// `ListServiceJobs$jobStatus` -> `ServiceJobStatus`), so nothing here restates the model.
fn status_selector(operation: &str) -> Option<&'static [&'static str]> {
    match operation {
        "ListJobs" => Some(crate::ops::types::JOB_STATUS_VALUES),
        "ListServiceJobs" => Some(crate::ops::types::SERVICE_JOB_STATUS_VALUES),
        _ => None,
    }
}

/// `req` carrying `body` instead of the document it arrived with: the same method, URI and
/// headers, with the stated length of the body corrected.
fn rebuilt(req: &RtRequest, body: &Value) -> Option<RtRequest> {
    let rendered = ::serde_json::to_vec(body).ok()?;
    let length = rendered.len().to_string();
    let mut out = RtRequest::new(SdkBody::from(rendered));
    out.set_uri(req.uri()).ok()?;
    out.set_method(req.method()).ok()?;
    for (name, value) in req.headers().iter() {
        // `append`, not `insert`: a repeated or multi-valued header must keep every value,
        // exactly as the router's own request rebuild does.
        out.headers_mut().append(name.to_string(), value.to_string());
    }
    // The rewritten body is a different number of bytes, so a request that declared its
    // length declares the new one. A decimal length is always a valid header value; a value
    // the HTTP layer refused would leave a length describing the body that is no longer
    // there, so the header is REMOVED in that case.
    if out.headers().get(CONTENT_LENGTH_HEADER).is_some()
        && out
            .headers_mut()
            .try_insert(CONTENT_LENGTH_HEADER, length)
            .is_err()
    {
        out.headers_mut().remove(CONTENT_LENGTH_HEADER);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The document `as_read` makes of `body` on `operation`, as a JSON value — and the
    /// document itself when the request is read exactly as sent.
    fn read(operation: &str, body: &Value) -> Value {
        let req = RtRequest::new(SdkBody::from(body.to_string()));
        match as_read(operation, &req) {
            Some(rewritten) => ::serde_json::from_slice(
                rewritten.body().bytes().expect("a buffered body"),
            )
            .expect("a JSON document"),
            None => body.clone(),
        }
    }

    /// RULE: an empty `tags` map on an operation of Batch's own plane is read as the absent
    /// optional member it amounts to, and the tagging endpoint's own write keeps the map it
    /// was sent.
    #[test]
    fn an_empty_optional_tag_map_is_read_as_no_tags() {
        // (case, operation, the body as sent, whether `tags` survives the read)
        let rows: Vec<(&str, &str, Value, bool)> = vec![
            (
                "a create carrying an empty map",
                "CreateComputeEnvironment",
                ::serde_json::json!({"computeEnvironmentName": "ce", "type": "MANAGED", "tags": {}}),
                false,
            ),
            (
                "a registration carrying an empty map",
                "RegisterJobDefinition",
                ::serde_json::json!({"jobDefinitionName": "jd", "type": "container", "tags": {}}),
                false,
            ),
            (
                "a submit carrying an empty map",
                "SubmitJob",
                ::serde_json::json!({"jobName": "j", "jobQueue": "q", "tags": {}}),
                false,
            ),
            (
                "a create carrying one tag",
                "CreateJobQueue",
                ::serde_json::json!({"jobQueueName": "q", "tags": {"team": "batch"}}),
                true,
            ),
            (
                "the tagging endpoint's write carrying an empty map",
                "TagResource",
                ::serde_json::json!({"tags": {}}),
                true,
            ),
        ];

        for (case, operation, body, survives) in rows {
            let read = read(operation, &body);
            assert_eq!(
                read.get(TAGS_MEMBER).is_some(),
                survives,
                "case {case:?}: expected the tag map to survive the read: {survives}, got {read}"
            );
            // Nothing but that member is touched.
            for (member, value) in body.as_object().expect("an object") {
                if member == TAGS_MEMBER {
                    continue;
                }
                assert_eq!(
                    read.get(member),
                    Some(value),
                    "case {case:?}: member {member} must be read as sent, got {read}"
                );
            }
        }
    }

    /// RULE: a listing's `jobStatus` is read in any case — every declared status of both
    /// listings, in several spellings — while a status that is no declared value in any case
    /// is left as sent for the walk to refuse.
    #[test]
    fn a_listings_job_status_is_read_in_any_case() {
        let spellings: [fn(&str) -> String; 3] = [
            str::to_lowercase,
            |status| status.to_lowercase().to_uppercase(),
            |status| {
                let mut letters = status.to_lowercase();
                letters.replace_range(..1, &status[..1].to_uppercase());
                letters
            },
        ];
        // Both listings, each against the value set its own member's enum declares.
        for (operation, declared) in [
            ("ListJobs", crate::ops::types::JOB_STATUS_VALUES),
            (
                "ListServiceJobs",
                crate::ops::types::SERVICE_JOB_STATUS_VALUES,
            ),
        ] {
            for status in declared {
                for spelling in spellings {
                    let sent = spelling(status);
                    let body = ::serde_json::json!({"jobQueue": "q", "jobStatus": &sent});
                    let read = read(operation, &body);
                    assert_eq!(
                        read.get(JOB_STATUS_MEMBER).and_then(Value::as_str),
                        Some(*status),
                        "case {operation} with {sent:?}: expected the declared spelling \
                         {status:?}, got {read}"
                    );
                }
            }
        }

        // A status that is no declared value, and a selector on an operation that has none:
        // read exactly as sent.
        for (case, operation, sent) in [
            ("a status outside the enum", "ListJobs", "COMPLETED"),
            ("its lower-case spelling", "ListJobs", "completed"),
            ("a declared status on another operation", "DescribeJobs", "RUNNING"),
        ] {
            let body = ::serde_json::json!({"jobStatus": sent});
            let read = read(operation, &body);
            assert_eq!(
                read.get(JOB_STATUS_MEMBER).and_then(Value::as_str),
                Some(sent),
                "case {case:?}: expected the value as sent, got {read}"
            );
        }
    }

    /// RULE: an update policy stating a ZERO job execution timeout is read as one stating no
    /// timeout, while every value that really is a timeout — inside the published range or
    /// outside it, at either end — is read exactly as sent.
    #[test]
    fn a_zero_job_execution_timeout_is_read_as_no_timeout() {
        // (case, the timeout the policy states, whether the member survives the read)
        let rows: Vec<(&str, i64, bool)> = vec![
            ("zero", 0, false),
            ("the published minimum", 1, true),
            ("the documented default", 30, true),
            ("the published maximum", 7200, true),
            ("one past the maximum", 7201, true),
            ("a negative timeout", -1, true),
        ];

        for (case, minutes, survives) in rows {
            let body = ::serde_json::json!({
                "computeEnvironment": "ce",
                "updatePolicy": {"jobExecutionTimeoutMinutes": minutes, "terminateJobsOnUpdate": true},
            });
            let read = read("UpdateComputeEnvironment", &body);
            let policy = &read[UPDATE_POLICY_MEMBER];
            assert_eq!(
                policy.get(JOB_EXECUTION_TIMEOUT_MEMBER).is_some(),
                survives,
                "case {case:?}: expected the timeout to survive the read: {survives}, got {read}"
            );
            assert_eq!(
                policy.get("terminateJobsOnUpdate"),
                Some(&::serde_json::json!(true)),
                "case {case:?}: the policy's other member must be read as sent, got {read}"
            );
        }
    }

    /// RULE: a body this module has nothing to read differently is handed on untouched — and
    /// a request whose body is not a JSON object at all is never rewritten.
    #[test]
    fn a_request_with_nothing_to_resolve_is_read_as_sent() {
        for (case, operation, body) in [
            ("an empty body", "CreateComputeEnvironment", String::new()),
            ("a body that is not an object", "ListJobs", "[1, 2]".to_string()),
            (
                "a create with no tag map",
                "CreateComputeEnvironment",
                ::serde_json::json!({"computeEnvironmentName": "ce"}).to_string(),
            ),
        ] {
            let req = RtRequest::new(SdkBody::from(body.clone()));
            assert!(
                as_read(operation, &req).is_none(),
                "case {case:?}: expected the request to be read as sent, got a rewrite of \
                 {body:?}"
            );
        }
    }
}
