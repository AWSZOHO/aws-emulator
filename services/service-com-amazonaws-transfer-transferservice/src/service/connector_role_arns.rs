// SPDX-License-Identifier: CC0-1.0

//! How this service refuses the members of a CONNECTOR write that name an IAM role.
//!
//! # The rule
//!
//! A connector write (`CreateConnector`, `UpdateConnector`) carries two members documented as
//! the ARN of an IAM role — the role its transfers assume and the role it logs under — and a
//! value that is not such an ARN is refused in one of TWO classes, which a client tells apart
//! by the code it catches:
//!
//! * a value outside the expression the request validator in front of those operations holds
//!   the member to is a PARAMETER violation: it never reached the service at all, so it is the
//!   counted constraint envelope [`super::constraint_refusal`] words, naming the member path
//!   and quoting that expression;
//! * a value that expression admits but that this service cannot hold as a role ARN — one
//!   outside the member's own declared bounds or expression, or one naming a role IAM could
//!   not hold — is the SERVICE's own judgement of the request, and travels as the modelled
//!   `InvalidRequestException` (`@error("client")`, `@httpError(400)`) both operations declare,
//!   worded as [`super`] words an ARN refusal: `Invalid <Member> ARN`.
//!
//! The expression that validator applies is NARROWER than the one this model publishes for
//! those members (`Role`: `^arn:.*role/\S+$`, which any `…role/…` text satisfies): it is the
//! IAM role ARN form — a partition, the `iam` namespace, no Region, an account id, and a role
//! named after `role` — so a value the published expression admits can still be outside it.
//! The model publishing the wider expression is why the requirement has to be stated here: the
//! framework's boundary applies what the model declares, so the narrower class reaches no
//! request on its own, and a value AWS refuses as invalid input would otherwise be stored on a
//! connector as the role it assumes.
//!
//! WHICH operations are validated that way is not derivable from the model — the same `Role`
//! shape is reached by members of the server, user and access writes, whose recorded refusals
//! are this service's own `Invalid <Member> ARN` for a value outside the PUBLISHED expression
//! (see `tests/all/identity_and_authorization.rs`) — so the operations are recorded here
//! ([`VALIDATED_INPUTS`]), and within them the members are read off the input's own schema:
//! every member whose declared expression demands an ARN is covered, and no other member is.
//!
//! # Why this layer, and not the refusal seam alone
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations the
//! framework's walk FOUND. That walk applies the member's PUBLISHED expression, so it finds
//! nothing for a value only the narrower class excludes, and the refusal it hands over for a
//! value past the member's length ceiling carries the framework's synthetic
//! `ValidationException` rather than the service's own error shape. Neither class can be
//! stated from there, so both are decided where the request is still in hand — a layer handed
//! back from [`crate::service::EmulatedService::override_operation`], the same seam
//! [`super::unreadable_values`], [`super::resource_arn`] and [`super::unapplied_patterns`] are
//! served from.
//!
//! Like those three, only the body's own TOP level is read, as the codec reads it: every
//! position this model declares such a member at is a top-level member of an operation's
//! input, which the suite below pins. And because this seam has no BUILT input, the walk that
//! states the other clauses of a request cannot be run from here: a request whose role ARNs are
//! refused here is stated over this layer's clauses alone, which is the same statement the
//! framework's own walk makes of a body past its collecting ceiling (`MAX_VIOLATIONS` in
//! `vendor/smithy-schema-server/src/constraints.rs`).

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use serde_json::Value;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

use crate::ops::types::InvalidRequestException;

/// The inputs whose role-ARN members the request validator in front of this service holds to
/// the IAM role ARN class: the writes of a CONNECTOR.
///
/// Recorded per OPERATION because no key derivable from the model separates them — the members
/// of these two inputs and the role members of the server, user and access writes target the
/// same shapes with the same expressions, and only what each operation's refusals are observed
/// stating tells them apart. The members themselves are not listed: they are read off each
/// input's own schema below, so a member the model adds to one of these operations is covered
/// by a rebuild.
const VALIDATED_INPUTS: &[&Schema] = {
    use crate::ops::types;

    &[
        types::CREATE_CONNECTOR_INPUT_SCHEMA,
        types::UPDATE_CONNECTOR_INPUT_SCHEMA,
    ]
};

/// The expression that validator holds such a member to: the IAM role ARN form, which the
/// published expression generalises.
///
/// Anchored as a model writes an expression, so the clause quoting it states it the way every
/// other expression clause of this service does ([`super::unanchored`]) and the evaluation is
/// the one every `@pattern` of this tree is read by.
const APPLIED_ROLE_ARN_PATTERN: &str = r"^arn:[a-z-]+:iam::[0-9]{12}:role[:/]\S+$";

/// The most characters an IAM role NAME may carry: IAM's own bound on one ("RoleName" of
/// `iam:CreateRole` is documented with a maximum length of 64), so an ARN naming a longer one
/// names no role IAM could hold.
const ROLE_NAME_MAX: usize = 64;

/// The most characters an IAM role's PATH may carry, counted with the separator that closes it:
/// IAM's own bound on one ("Path" of `iam:CreateRole` is documented with a maximum length of
/// 512).
const ROLE_PATH_MAX: usize = 512;

/// The status `InvalidRequestException` declares
/// (`smithy_query(query="shape",shape="com.amazonaws.transfer#InvalidRequestException")`).
const INVALID_REQUEST_STATUS: u16 = 400;

/// Which of the two classes a request's role ARNs are refused in.
enum RoleArnRefusal {
    /// Values outside the expression the validator applies: the counted constraint envelope,
    /// over one clause per member it refused.
    Parameter(Vec<Violation>),
    /// A value that expression admits which this service cannot hold as a role ARN: its own
    /// modelled client error, in the sentence [`super`] words an ARN refusal with.
    NotARoleArn(String),
}

/// Whether `input` is one of the inputs whose role ARNs that validator judges.
///
/// Compared by the shape NAME the schema carries, the way this service's other request layers
/// resolve an input ([`super::unreadable_values::input_schema`]).
fn is_validated(input: &Schema) -> bool {
    VALIDATED_INPUTS
        .iter()
        .any(|validated| validated.shape_id().shape_name() == input.shape_id().shape_name())
}

/// The members of `input` this rule covers: every member whose declared expression demands an
/// ARN, in the order the input declares them, so a refusal states its clauses in that order.
///
/// Empty for an operation the validator does not judge this way.
fn covered(input: &'static Schema) -> Vec<&'static Schema> {
    if !is_validated(input) {
        return Vec::new();
    }
    input
        .members()
        .iter()
        .copied()
        .filter(|member| {
            super::resource_arn::declared_pattern(member).is_some_and(super::is_arn_pattern)
        })
        .collect()
}

/// Whether `value` names a role IAM could hold: a role name and a path within IAM's own bounds
/// on them.
///
/// Read off the ARN's resource field, which an IAM role ARN writes as `role/<path…><name>` (or
/// `role:<name>`), through the one parse of a caller-supplied ARN this tree has
/// (`service_common::arn`). A value that is no ARN at all names no role either.
fn names_a_role_iam_can_hold(value: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse(value) else {
        return false;
    };
    let Some(named) = arn
        .resource
        .strip_prefix("role")
        .and_then(|rest| rest.strip_prefix('/').or_else(|| rest.strip_prefix(':')))
    else {
        return false;
    };
    let name = named.rsplit('/').next().unwrap_or(named);
    let name_length = name.chars().count();
    // Everything the name is not is the path, counted with the `/` that closes it.
    let path_length = named.chars().count() - name_length;
    name_length > 0 && name_length <= ROLE_NAME_MAX && path_length <= ROLE_PATH_MAX
}

/// Whether `value` is one this service can hold as the role ARN `member` names.
///
/// Every condition is the model's or the workspace's: the member's own declared bounds and
/// expression, evaluated as every request of this tree is held to them, the one reading of "the
/// ARN of an IAM role" (`service_common::arn::IAM_ROLE`), and IAM's own bounds on the role that
/// ARN names.
fn reads_as_a_role_arn(member: &Schema, value: &str) -> bool {
    super::resource_arn::within_the_declared_constraints(member, value)
        && ::service_common::arn::IAM_ROLE.admits(value)
        && names_a_role_iam_can_hold(value)
}

/// How this layer refuses `req`, when a role ARN its body carries is not one.
///
/// `None` is "nothing for THIS layer to refuse": every covered value is a role ARN the
/// validator admits; the operation is not one whose role ARNs that validator judges; the body
/// carries no value for any covered member, or carries one that is not a JSON string (an absent
/// `@required` member and a value the member cannot be read from are other layers' refusals);
/// or the request names no operation this service serves.
fn refusal(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<RoleArnRefusal> {
    let key = definition
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .ok()?;
    let input = super::unreadable_values::input_schema(key)?;
    // The SCHEMA is read first, and for most requests that is the whole of this layer's work:
    // an operation this rule does not cover is handed straight on, without the body being read
    // a second time.
    let covered = covered(input);
    if covered.is_empty() {
        return None;
    }
    let Ok(Value::Object(members)) = serde_json::from_slice::<Value>(req.body().bytes()?) else {
        return None;
    };
    let carried: Vec<(&'static Schema, &str)> = covered
        .into_iter()
        .filter_map(|member| {
            let value = members.get(super::resource_arn::wire_name(member))?.as_str()?;
            Some((member, value))
        })
        .collect();
    // The validator in front of these operations judges FIRST, so every value outside the class
    // it applies is a parameter violation whatever else those values are.
    let outside: Vec<Violation> = carried
        .iter()
        .filter(|(_, value)| {
            !::service_common::unapplied_patterns::modelled_pattern_admits(
                APPLIED_ROLE_ARN_PATTERN,
                value,
            )
        })
        .map(|(member, _)| Violation {
            path: path::member(member.member_name().unwrap_or_default()),
            kind: ViolationKind::Pattern(APPLIED_ROLE_ARN_PATTERN.to_string()),
            // No clause of this service's refusals states the value that broke a constraint
            // ([`super::constraint_refusal`]), so the violation carries none to state.
            value: None,
            sensitive: false,
        })
        .collect();
    if !outside.is_empty() {
        return Some(RoleArnRefusal::Parameter(outside));
    }
    // Then the service's own reading of the values that class admitted. It states ONE member:
    // this refusal is a sentence about the member it names, so the first the input declares is
    // the one it is about.
    carried
        .into_iter()
        .find(|(member, value)| !reads_as_a_role_arn(member, value))
        .map(|(member, _)| {
            RoleArnRefusal::NotARoleArn(super::invalid_member_arn(
                member.member_name().unwrap_or_default(),
            ))
        })
}

/// Whether this layer refuses `req`: its body carries a role ARN that is not one.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    refusal(definition, req).is_some()
}

/// The operation this service serves for such a request.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`,
/// because that seam hands the router a BORROWED operation. It holds no state: the refusal is
/// re-derived from the same request the router passes back into [`ErasedOperation::run`], so
/// one value serves every such request.
pub(super) struct InvalidRoleArns;

/// The one value of [`InvalidRoleArns`] this service hands back.
pub(super) static INVALID_ROLE_ARNS: InvalidRoleArns = InvalidRoleArns;

impl ErasedOperation for InvalidRoleArns {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let definition = svc.definition();
        // The same decision `Service::override_operation` made, re-derived from the same
        // request: this operation is reached only when it answered `Some`, so the refusal is
        // found again. Were it somehow not, the request is served exactly as the generated
        // routing table would serve it rather than refused in words nothing decided.
        let Some(refusal) = refusal(definition, req) else {
            return match definition
                .wire_protocol(req)
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| definition.routing_table().get(key))
            {
                Some(op) => op.run(svc, req, ctx),
                None => Box::pin(std::future::ready(definition.routing_error_response(req))),
            };
        };
        let answer = match refusal {
            // The words, the code and the envelope every constraint refusal of this service is
            // stated in: the clauses go through the one renderer `override_refusal` states the
            // walk's own violations through, and the status and the envelope stay the
            // framework's.
            RoleArnRefusal::Parameter(violations) => {
                let chosen = super::constraint_refusal(&violations);
                definition.refusal_response(
                    ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
                    chosen,
                    req,
                )
            }
            // This service's own modelled client error, serialized from the model's own shape
            // so its text reaches the caller in the `Message` member that shape declares.
            RoleArnRefusal::NotARoleArn(message) => definition
                .wire_protocol(req)
                .protocol()
                .serialize_error(
                    &InvalidRequestException {
                        message: message.clone(),
                    },
                    &crate::ops::types::SCHEMA_INVALID_REQUEST_EXCEPTION,
                    super::INVALID_REQUEST_EXCEPTION,
                    INVALID_REQUEST_STATUS,
                )
                // The protocol writes one string member into its own envelope, so this cannot
                // fail; a codec that somehow could not is answered in the envelope the
                // framework renders a malformed request in, at the same status.
                .unwrap_or_else(|_| {
                    definition.framework_error_response(
                        ::aws_smithy_schema_server::ProtocolError::Malformed(message),
                        req,
                    )
                }),
        };
        Box::pin(std::future::ready(answer))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is still authenticated exactly as the operation it addressed is: a role
        // ARN that is no role ARN is no reason to answer an unsigned caller.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types as t;

    /// The member paths this rule covers on one operation's input.
    fn covered_paths(input: &'static Schema) -> Vec<String> {
        covered(input)
            .into_iter()
            .map(|member| path::member(member.member_name().unwrap_or_default()))
            .collect()
    }

    /// RULE: within the operations whose role ARNs that validator judges, the covered members
    /// are read off the input's own schema — every member whose declared expression demands an
    /// ARN — and no member of any other operation is covered, however the model targets it.
    ///
    /// The rows span the two connector writes, the writes that reach the SAME role shapes
    /// through members of their own (the user, access, agreement and server writes, whose
    /// recorded refusals are this service's own class), and an operation taking no ARN at all.
    #[test]
    fn only_the_role_members_of_a_connector_write_are_covered() {
        // (case, the input schema, the member paths covered)
        let rows: &[(&str, &Schema, &[&str])] = &[
            (
                "the connector create, whose access and logging roles are both ARNs",
                t::CREATE_CONNECTOR_INPUT_SCHEMA,
                &["accessRole", "loggingRole"],
            ),
            (
                "the connector update, which carries the same two members",
                t::UPDATE_CONNECTOR_INPUT_SCHEMA,
                &["accessRole", "loggingRole"],
            ),
            (
                "the agreement create, whose access role this validator does not judge",
                t::CREATE_AGREEMENT_INPUT_SCHEMA,
                &[],
            ),
            ("the agreement update", t::UPDATE_AGREEMENT_INPUT_SCHEMA, &[]),
            (
                "the user create, whose Role is a role ARN",
                t::CREATE_USER_INPUT_SCHEMA,
                &[],
            ),
            (
                "the server update, whose LoggingRole is a role ARN",
                t::UPDATE_SERVER_INPUT_SCHEMA,
                &[],
            ),
            (
                "the tag listing, whose member is the resource's own ARN",
                t::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
                &[],
            ),
            (
                "an operation taking no ARN at all",
                t::DESCRIBE_SERVER_INPUT_SCHEMA,
                &[],
            ),
        ];
        for (case, input, expected) in rows {
            let actual = covered_paths(input);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the covered members {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the expression that validator applies admits the IAM role ARN form and nothing
    /// else, and the member's published expression generalises it — so a value is judged by the
    /// narrower class, whichever side of the published one it falls.
    ///
    /// The rows differ along WHICH part of the form a value breaks: the prefix, the namespace,
    /// the Region field an identity ARN leaves empty, the account id's digits, the resource
    /// type, the separator (both the form admits), whitespace, and a role named under a path.
    #[test]
    fn the_applied_class_is_the_iam_role_arn_form() {
        // (case, the value, whether the applied class admits it)
        let rows: &[(&str, &str, bool)] = &[
            (
                "a role ARN as IAM writes one",
                "arn:aws:iam::000000000000:role/transfer",
                true,
            ),
            (
                "a role under a path, as a service-linked role is written",
                "arn:aws:iam::000000000000:role/service-role/transfer",
                true,
            ),
            (
                "the colon separator the form also admits",
                "arn:aws:iam::000000000000:role:transfer",
                true,
            ),
            (
                "another partition",
                "arn:aws-us-gov:iam::000000000000:role/transfer",
                true,
            ),
            ("no ARN prefix at all", "transfer-s3", false),
            (
                "an ARN of another namespace",
                "arn:aws:transfer:us-east-1:000000000000:role/transfer",
                false,
            ),
            (
                "an IAM user, which names no role",
                "arn:aws:iam::000000000000:user/transfer",
                false,
            ),
            (
                "a Region field, which an identity ARN does not carry",
                "arn:aws:iam:us-east-1:000000000000:role/transfer",
                false,
            ),
            (
                "an account id of fewer digits",
                "arn:aws:iam::1:role/transfer",
                false,
            ),
            (
                "an account that is no id at all",
                "arn:aws:iam::my-account:role/transfer",
                false,
            ),
            ("a role with no name", "arn:aws:iam::000000000000:role/", false),
            (
                "whitespace in the role name",
                "arn:aws:iam::000000000000:role/transfer s3",
                false,
            ),
            (
                "a value only a tail of which is a role ARN",
                "role=arn:aws:iam::000000000000:role/transfer",
                false,
            ),
        ];
        for (case, value, expected) in rows {
            let admits = ::service_common::unapplied_patterns::modelled_pattern_admits(
                APPLIED_ROLE_ARN_PATTERN,
                value,
            );
            assert_eq!(
                admits, *expected,
                "case {case:?}: expected the applied class to admit = {expected}, got {admits}"
            );
        }
    }

    /// RULE: a value the applied class admits is still refused — as the service's own error —
    /// when this service cannot hold it as a role ARN: one outside the member's declared bounds
    /// or expression, or one naming a role IAM could not hold.
    ///
    /// The rows span each side of IAM's own bounds on a role's name and path, each side of the
    /// member's declared length ceiling (read off the member's own schema rather than written
    /// down), and the separator the published expression does not admit.
    #[test]
    fn a_value_reads_as_a_role_arn_only_when_a_role_could_carry_it() {
        let member = covered(t::CREATE_CONNECTOR_INPUT_SCHEMA)
            .into_iter()
            .next()
            .expect("the connector create carries a role ARN");
        let ceiling = crate::service::resource_arn::declared_length(member)
            .and_then(|length| length.max)
            .expect("the member declares a length ceiling") as usize;
        // A role ARN whose NAME is `characters` characters long.
        let named =
            |characters: usize| format!("arn:aws:iam::000000000000:role/{}", "r".repeat(characters));
        // A role ARN whose PATH is `characters` characters long, as the rule counts one.
        let under_a_path = |characters: usize| {
            format!(
                "arn:aws:iam::000000000000:role/{}/transfer",
                "p".repeat(characters.saturating_sub(1))
            )
        };
        // (case, the value, whether this service can hold it as a role ARN)
        let rows: Vec<(&str, String, bool)> = vec![
            (
                "a role ARN as IAM writes one",
                "arn:aws:iam::000000000000:role/transfer".to_string(),
                true,
            ),
            ("a role name at IAM's own bound", named(ROLE_NAME_MAX), true),
            (
                "a role name one character past it",
                named(ROLE_NAME_MAX + 1),
                false,
            ),
            ("a path at IAM's own bound", under_a_path(ROLE_PATH_MAX), true),
            (
                "a path one character past it",
                under_a_path(ROLE_PATH_MAX + 1),
                false,
            ),
            (
                "a value at the member's declared length ceiling, naming no role that long",
                named(ceiling - "arn:aws:iam::000000000000:role/".len()),
                false,
            ),
            (
                "a value past the member's declared length ceiling",
                named(ceiling + 1),
                false,
            ),
            (
                "the colon separator, which the published expression does not admit",
                "arn:aws:iam::000000000000:role:transfer".to_string(),
                false,
            ),
        ];
        for (case, value, expected) in rows {
            let reads = reads_as_a_role_arn(member, &value);
            assert_eq!(
                reads, expected,
                "case {case:?}: expected reads = {expected}, got {reads} for a value of {} \
                 characters",
                value.chars().count()
            );
        }
    }
}
