// SPDX-License-Identifier: CC0-1.0

//! WHERE the ROLE a bulk thing provisioning task runs under is read: in FRONT of the
//! request's own shape.
//!
//! `StartThingRegistrationTask` reads its input file under the role `roleArn` names ("The IAM
//! role ARN that grants permission the input file"), and AWS reads that ARN BEFORE it reports
//! anything about the request's members: a `roleArn` that is not a well-formed IAM role ARN is
//! refused on the ARN itself, with the modelled `InvalidRequestException` (HTTP 400) and the
//! fixed sentence that names the member and says what is wrong with its value. A request that
//! carries no `roleArn` at all is refused the same way — nothing is a valid ARN — rather than
//! with the constraint clause an absent `@required` member would otherwise earn, which is what
//! this service's recorded refusals of a start that leaves one member out show: the body, the
//! bucket and the key each earn the clause, and the role earns this sentence.
//!
//! This decides nothing the operation does not decide for itself — the handler reads the same
//! `roleArn` and refuses a role IAM answers it cannot assume
//! ([`crate::state::thing_registration`]) — except the ORDER, which is the only thing the
//! centralized deserialize -> validate -> handle walk cannot express, since a handler runs
//! only after modelled-constraint enforcement. A value that IS a well-formed role ARN passes
//! straight through to it, whichever account it names.

use ::aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};

/// The operation that STARTS a bulk thing provisioning task: the one operation this decision
/// is about (`smithy_query(query="operation",operation="StartThingRegistrationTask")` binds
/// `roleArn` as a required body member).
const START_OPERATION: &str = "StartThingRegistrationTask";

/// The body member that start names the role at.
const ROLE_ARN_MEMBER: &str = "roleArn";

/// The sentence AWS IoT refuses a `roleArn` that is no IAM role ARN with: FIXED text naming
/// the member, with nothing of the request in it — the value is not echoed, so a caller that
/// sent the wrong one learns which member was not read rather than what this service made of
/// it.
pub const INVALID_ROLE_ARN_MESSAGE: &str = "RoleArn is not a valid ARN.";

/// The refusal this request is answered with when its `roleArn` names no IAM role, or `None`
/// for every request this decision does not refuse — one naming another operation, one whose
/// body is not a JSON object (the framework answers a body it cannot read) and one whose
/// `roleArn` is a well-formed IAM role ARN.
pub fn refusal(operation: &str, req: &WireRequest) -> Option<WireResponse> {
    if operation != START_OPERATION {
        return None;
    }
    let body: ::serde_json::Value = ::serde_json::from_slice(req.body().bytes()?).ok()?;
    let members = body.as_object()?;
    let names_a_role = members
        .get(ROLE_ARN_MEMBER)
        .and_then(::serde_json::Value::as_str)
        .is_some_and(names_an_iam_role);
    (!names_a_role).then(refusal_response)
}

/// Whether `value` is a well-formed IAM ROLE ARN, read through the ONE such reading the
/// services share ([`::service_common::iam_role::is_role_arn`]): the six-field form, the
/// `iam` vendor, the empty Region field an IAM ARN carries, and a `role/<name>` resource with
/// a name in it.
///
/// The FORM alone: which ACCOUNT the role belongs to, and whether IAM holds it at all, is the
/// handler's question — a role of another account is well formed and reaches it.
fn names_an_iam_role(value: &str) -> bool {
    ::service_common::iam_role::is_role_arn(value)
}

/// The wire answer to a `roleArn` that names no IAM role: HTTP 400 with the invalid-request
/// shape in the body's discriminator and this decision's fixed sentence under the `message`
/// member the model declares — rendered through the ONE refusal envelope the gates in front of
/// this service share ([`super::json_refusal`]), so the layer that answered it is not
/// something a client can tell. The shape name in [`super::ERROR_TYPE_HEADER`] is qualified
/// with the service's API doc namespace on the way out
/// ([`super::ShapeNamespacedErrorType`]), exactly as it is for a refusal a handler answers.
fn refusal_response() -> WireResponse {
    super::json_refusal(
        INVALID_REQUEST_STATUS,
        super::INVALID_REQUEST_EXCEPTION,
        MESSAGE_MEMBER,
        INVALID_ROLE_ARN_MESSAGE,
    )
}

/// The HTTP status the modelled `InvalidRequestException` carries
/// (`smithy_query(query="operation",operation="StartThingRegistrationTask")`: `@httpError
/// 400`).
const INVALID_REQUEST_STATUS: u16 = 400;

/// The member `InvalidRequestException` declares its message at, as the model spells it.
const MESSAGE_MEMBER: &str = "message";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `roleArn` names an IAM role when it is the six-field ARN form, with the `iam`
    /// vendor, no Region field and a non-empty `role/<name>` resource — whatever account or
    /// path it carries — and nothing else does.
    #[test]
    fn only_a_well_formed_iam_role_arn_names_a_role() {
        // The rows differ along the FIELD that makes a value no role ARN: the account (this
        // one, another, none), the path, the vendor, the Region field an IAM ARN never
        // carries, the resource type, an empty role name,
        // a value that is no ARN at all, and the empty string.
        let rows = [
            ("a role of this account", "arn:aws:iam::000000000000:role/bulk", true),
            (
                "a role of another account",
                "arn:aws:iam::123456789012:role/bulk",
                true,
            ),
            (
                "a role under an IAM path",
                "arn:aws:iam::000000000000:role/service-role/bulk",
                true,
            ),
            (
                "a role in another partition",
                "arn:aws-us-gov:iam::000000000000:role/bulk",
                true,
            ),
            (
                "an ARN with no account field",
                "arn:aws:iam:::role/bulk",
                true,
            ),
            (
                "another vendor's resource",
                "arn:aws:iot:us-east-1:000000000000:role/bulk",
                false,
            ),
            (
                "an IAM ARN carrying a Region",
                "arn:aws:iam:us-east-1:000000000000:role/bulk",
                false,
            ),
            (
                "another IAM resource type",
                "arn:aws:iam::000000000000:user/bulk",
                false,
            ),
            ("a role with no name", "arn:aws:iam::000000000000:role/", false),
            ("a value that is no ARN", "bulk-reader", false),
            ("too few fields", "arn:aws:iam::role/bulk", false),
            ("the empty string", "", false),
        ];

        for (case, value, expected) in rows {
            assert_eq!(
                names_an_iam_role(value),
                expected,
                "case {case:?}: expected names_an_iam_role({value:?}) to be {expected}, got {}",
                names_an_iam_role(value)
            );
        }
    }

    /// RULE: the refusal this decision answers with is the invalid-request one, at 400, with
    /// the shape in the header and in the body's discriminator and the fixed sentence under
    /// the `message` member.
    #[test]
    fn the_refusal_is_the_invalid_request_answer() {
        let response = refusal_response();
        assert_eq!(
            response.status().as_u16(),
            400,
            "the role refusal is answered at 400"
        );
        assert_eq!(
            response.headers().get(super::super::ERROR_TYPE_HEADER),
            Some(super::super::INVALID_REQUEST_EXCEPTION),
            "a restJson1 client resolves the shape from this header"
        );
        let body: ::serde_json::Value = ::serde_json::from_slice(
            response.body().bytes().expect("the body is built in memory"),
        )
        .expect("the body is JSON");
        assert_eq!(
            (
                body.get("__type").and_then(::serde_json::Value::as_str),
                body.get("message").and_then(::serde_json::Value::as_str),
            ),
            (
                Some(super::super::INVALID_REQUEST_EXCEPTION),
                Some(INVALID_ROLE_ARN_MESSAGE),
            ),
            "expected the invalid-request shape and its message, got {body:?}"
        );
    }
}
