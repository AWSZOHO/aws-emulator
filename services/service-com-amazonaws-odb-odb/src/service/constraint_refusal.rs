// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request its modelled constraints refused.
//!
//! The framework hands a service that refusal STRUCTURALLY — one
//! [`Violation`] per constraint the request broke — and lets the service choose the words,
//! because no model records them (`Service::override_refusal`). This module is the ONE
//! renderer behind every operation of this service, so no two operations can word the same
//! refusal differently.
//!
//! What this service's refusals state, and what the framework's default rendering states
//! instead:
//!
//! * the counted preamble is FIXED TEXT with the parenthesised plural written out
//!   ([`PREAMBLE`]) — only the leading count varies — where the framework inflects the noun
//!   itself (`error` for one clause, `errors` for several);
//! * several clauses are joined by [`CLAUSE_JOINER`], a bare comma, where the framework
//!   joins with `"; "`, and they are stated in MEMBER PATH order
//!   (`service_common::validation_message::in_member_path_order`) — a request breaking two
//!   members' constraints is stated the same way whichever order the input shape declares
//!   those members in, where the framework states them in the order its walk reached them;
//! * a clause names only the member and the requirement: the value the caller submitted is
//!   NOT quoted back ([`SUBMITTED_SUBJECT`]), and the `null` half stays only for a member the
//!   request did not carry at all ([`ABSENT_SUBJECT`]), because absence IS what that clause
//!   states — where the framework interpolates the rejected value into every clause;
//! * a value outside an enumerated type's value set is the one class stated by NAMING the
//!   member instead of quoting its path behind the constraint marker
//!   (`service_common::validation_message::member_named_clause`), with the admissible values
//!   listed in the order the layer in front of this service walks the table it holds them in
//!   (`service_common::validation_message::in_tabled_enum_order`) — where the framework wraps
//!   that requirement in the same generic clause as every other and lists the values as the
//!   model declares them;
//! * a `@pattern` requirement quotes the expression WITHOUT the anchors a whole-value
//!   pattern is written with (`service_common::validation::unanchored`): the `^` and `$` are
//!   how Smithy turns a find into a whole-string match, not part of the expression a value
//!   has to satisfy, so a client that lifts the expression out of the message and
//!   re-validates locally gets the one the service advertises. The CHECK still runs the
//!   model's pattern as written; only this rendering drops the pair.
//!
//! Everything else is the framework's and is reached rather than respelled: the member
//! paths, the clause marker and every requirement sentence
//! (`service_common::validation_message::requirement`), so a constraint class the framework
//! learns to check is stated here without this module being touched.
//!
//! The same two renderings serve a `@pattern` the boundary validator cannot check itself —
//! one written with look-around, which the validator's regex engine does not compile — so a
//! handler enforcing such a pattern states its refusal in the same words
//! ([`pattern_clause`] over [`stated_message`]) rather than in a sentence of its own.

use ::aws_smithy_schema_server::{Violation, ViolationKind};
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    in_member_path_order, in_tabled_enum_order, member_named_clause,
    requirement as stated_requirement,
};
use ::smithy_server_runtime::{Refusal, Refused};

/// The error code this service answers a constraint refusal with, and the one the
/// framework's own default picks on this protocol — named here so a chosen message always
/// travels with its matching code.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The counted preamble a refusal opens with, after the number of clauses that follow.
///
/// FIXED text: the parenthesised plural is written out whatever the count, so the only
/// variable part of the preamble is the leading number.
const PREAMBLE: &str = " validation error(s) detected: ";

/// What this service joins several clauses with: a bare comma, no space.
const CLAUSE_JOINER: &str = ",";

/// The fixed text between a clause's member half and the requirement it failed.
const CONSTRAINT_MARKER: &str = " failed to satisfy constraint: ";

/// The subject half of a clause about a member the request CARRIED: the member is named and
/// the value it held is not quoted back.
const SUBMITTED_SUBJECT: &str = "Value at";

/// The subject half of a clause about a member the request did NOT carry: absence is the
/// fact the clause states, so the `null` stays.
const ABSENT_SUBJECT: &str = "Value null at";

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording.
///
/// This is the whole `Service::override_refusal` body: a constraint refusal — a `@required`
/// member absent, or a value outside a declared `@length`, `@range`, `@pattern` or
/// enumerated set — becomes the counted envelope over one clause per violation, stated in
/// member-path order. `None` for anything that is not a constraint refusal (an
/// unauthenticated caller keeps the framework's 403 code and wording) and for a refusal with
/// nothing to state.
#[must_use]
pub fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    if violations.is_empty() {
        return None;
    }
    let clauses: Vec<String> = in_member_path_order(violations)
        .into_iter()
        .map(clause)
        .collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: stated_message(&clauses),
    })
}

/// The whole message this service states over `clauses`: how many there are, the fixed
/// preamble, then the clauses joined by [`CLAUSE_JOINER`].
#[must_use]
pub fn stated_message(clauses: &[String]) -> String {
    format!(
        "{count}{PREAMBLE}{joined}",
        count = clauses.len(),
        joined = clauses.join(CLAUSE_JOINER)
    )
}

/// The clause this service states for a value of `member` that did not satisfy the
/// `@pattern` the model declares on it.
///
/// `pattern` is the MODEL's text; the rendering drops the anchors it wraps a whole-value
/// expression in. `pub` because the constraints written with look-around are checked by the
/// handler rather than by the boundary validator, and the two must not word one refusal two
/// ways.
#[must_use]
pub fn pattern_clause(member: &str, pattern: &str) -> String {
    format!(
        "{SUBMITTED_SUBJECT} '{member}'{CONSTRAINT_MARKER}{}",
        pattern_requirement(pattern)
    )
}

/// One violation as this service states it.
fn clause(violation: &Violation) -> String {
    // A value outside an enumerated type's value set is stated by NAMING the member, which
    // leaves no place for the constraint marker or for the value the caller sent — over the
    // set in the order this service's front door walks the table it holds those values in.
    // Both are the tree's own readings of those two facts, so neither the clause form nor
    // the order is spelled here.
    if matches!(violation.kind, ViolationKind::EnumValue(_)) {
        let listed = in_tabled_enum_order(violation);
        return member_named_clause(&listed.path, &stated_requirement(listed.kind));
    }
    let requirement = match &violation.kind {
        ViolationKind::Pattern(pattern) => pattern_requirement(pattern),
        kind => stated_requirement(kind.clone()),
    };
    // A member that was CARRIED states no value — including one the walk withheld, which
    // was still sent; only a member the request left out keeps the `null` half.
    let subject = if violation.value.is_some() || violation.sensitive {
        SUBMITTED_SUBJECT
    } else {
        ABSENT_SUBJECT
    };
    format!(
        "{subject} '{path}'{CONSTRAINT_MARKER}{requirement}",
        path = violation.path
    )
}

/// The requirement half of a `@pattern` clause: the framework's own sentence, over the
/// expression requoted without its whole-value anchors.
fn pattern_requirement(pattern: &str) -> String {
    stated_requirement(ViolationKind::Pattern(unanchored(pattern)))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use ::serde_json::{json, Value};
    use ::smithy_server_runtime::MultiServiceRouter;

    /// The `ResourceIdOrArn` `@pattern`, as the model declares it — the target of every
    /// resource identifier these cases send
    /// (`smithy_query(query="shape", shape="ResourceIdOrArn",
    /// model_path="services/service-com-amazonaws-odb-odb/smithy-model/com-amazonaws-odb-odb.json")`).
    const RESOURCE_ID_OR_ARN_PATTERN: &str = "^(arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]+/[a-zA-Z0-9_~.-]{6,64}|[a-zA-Z0-9_~.-]{6,64})$";

    /// The same expression as the refusal has to QUOTE it: the leading `^` and trailing `$`
    /// gone, everything between them byte for byte. Written out rather than derived, so a
    /// case fails if the renderer changes its mind about either end.
    const RESOURCE_ID_OR_ARN_QUOTED: &str = "(arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]+/[a-zA-Z0-9_~.-]{6,64}|[a-zA-Z0-9_~.-]{6,64})";

    /// The `RoleArn` `@pattern` as the model declares it, and as a refusal quotes it
    /// (`smithy_query(query="shape", shape="RoleArn")`).
    const ROLE_ARN_QUOTED: &str =
        "arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):iam::[0-9]{12}:role/.+";

    /// The `Arn` `@pattern` of an associable resource, as a refusal quotes it
    /// (`smithy_query(query="shape", shape="Arn")`: `@length {min:20,max:2048}` beside it).
    const RESOURCE_ARN_QUOTED: &str = "arn:(?:aws|aws-cn|aws-us-gov|aws-iso-[a-z]?|aws-iso):odb:[a-z0-9-]+:\\d{12}:(?:cloud-vm-cluster|cloud-autonomous-vm-cluster|exadb-vm-cluster)/[a-z0-9-_]+";

    /// The `ResourceId` `@pattern` as a refusal quotes it
    /// (`smithy_query(query="shape", shape="ResourceId")`: `^[a-zA-Z0-9_~.-]+$`, length
    /// 6..64).
    const RESOURCE_ID_QUOTED: &str = "[a-zA-Z0-9_~.-]+";

    /// One violation of `kind` at `path`, holding `value` — a framework refusal as the
    /// validating walk reports one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: a clause states the member and the requirement it failed, and quotes the value
    /// the caller sent only where there was none to send — so every constraint class but an
    /// absent member is stated value-free, a `@pattern` quotes the modelled expression
    /// with the anchors that make it a whole-value match removed, and an enumerated type's
    /// value set NAMES the member rather than quoting its path behind the marker.
    #[test]
    fn a_clause_states_the_requirement_and_withholds_the_submitted_value() {
        // (case, the violation the walk reports, the clause this service states)
        let rows: Vec<(&str, Violation, String)> = vec![
            (
                "a pattern the value missed",
                violation(
                    "autonomousDatabaseId",
                    ViolationKind::Pattern(RESOURCE_ID_OR_ARN_PATTERN.to_string()),
                    Some("adb:db:01"),
                ),
                format!(
                    "Value at 'autonomousDatabaseId' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                ),
            ),
            (
                "a length floor",
                violation("odbNetworkId", ViolationKind::MinLength(6), Some("abcde")),
                "Value at 'odbNetworkId' failed to satisfy constraint: Member must have length \
                 greater than or equal to 6"
                    .to_string(),
            ),
            (
                "a length ceiling",
                violation("dbServerId", ViolationKind::MaxLength(64), Some("ssssss")),
                "Value at 'dbServerId' failed to satisfy constraint: Member must have length less \
                 than or equal to 64"
                    .to_string(),
            ),
            (
                "a range floor",
                violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_string()),
                    Some("0"),
                ),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                 greater than or equal to 1"
                    .to_string(),
            ),
            (
                "a range ceiling",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("1000".to_string()),
                    Some("1001"),
                ),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value less \
                 than or equal to 1000"
                    .to_string(),
            ),
            (
                // The one class stated by naming the member: no marker, no value.
                "a value outside an enumerated set",
                violation(
                    "status",
                    ViolationKind::EnumValue(vec!["ACTIVE".to_string(), "FAILED".to_string()]),
                    Some("AVAILABLE"),
                ),
                "Member status must satisfy enum value set: [ACTIVE, FAILED]".to_string(),
            ),
            (
                "a repeated element",
                violation("dbServers", ViolationKind::UniqueItems, Some("2 items")),
                "Value at 'dbServers' failed to satisfy constraint: Member must have unique values"
                    .to_string(),
            ),
            (
                "a member the request did not carry",
                violation("dbNodeId", ViolationKind::MissingRequiredMember, None),
                "Value null at 'dbNodeId' failed to satisfy constraint: Member must not be null"
                    .to_string(),
            ),
        ];

        for (case, reported, expected) in rows {
            let stated = constraint_refusal(&Refusal::Invalid(vec![reported]))
                .expect("a constraint refusal is stated");
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?}: expected the modelled client-input error code, got {:?}",
                stated.code
            );
            assert_eq!(
                stated.message,
                format!("1 validation error(s) detected: {expected}"),
                "case {case:?}: expected the counted envelope over the value-free clause, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a member modelled `@sensitive` is one the refusal never discloses, and it is
    /// stated as a member the request CARRIED — the `null` half belongs to absence alone.
    #[test]
    fn a_withheld_value_is_still_a_value_the_request_carried() {
        let withheld = Violation {
            path: "kmsPolicyDocument".to_string(),
            kind: ViolationKind::MinLength(3),
            value: None,
            sensitive: true,
        };
        let stated =
            constraint_refusal(&Refusal::Invalid(vec![withheld])).expect("a refusal is stated");
        assert_eq!(
            stated.message,
            "1 validation error(s) detected: Value at 'kmsPolicyDocument' failed to satisfy \
             constraint: Member must have length greater than or equal to 3",
            "expected a withheld value to be stated as one the request carried, got {:?}",
            stated.message
        );
    }

    /// RULE: the anchors are dropped POSITIONALLY and only as a PAIR — an expression
    /// anchored at one end only, or whose trailing `$` is escaped into a literal dollar, is
    /// a different expression and is quoted as the model wrote it.
    #[test]
    fn only_a_pair_of_whole_value_anchors_is_dropped() {
        // (case, the model's pattern, the expression the clause quotes)
        let rows: [(&str, &str, &str); 6] = [
            ("both ends anchored", "^[a-z]+$", "[a-z]+"),
            ("no anchor at all", "[a-z]+", "[a-z]+"),
            ("anchored at the open only", "^[a-z]+", "^[a-z]+"),
            ("anchored at the close only", "[a-z]+$", "[a-z]+$"),
            (
                "a trailing literal dollar",
                r"^[a-z]+\$",
                r"^[a-z]+\$",
            ),
            (
                "an escaped backslash before the anchor",
                r"^[a-z]+\\$",
                r"[a-z]+\\",
            ),
        ];

        for (case, declared, quoted) in rows {
            let stated = constraint_refusal(&Refusal::Invalid(vec![violation(
                "displayName",
                ViolationKind::Pattern(declared.to_string()),
                Some("a value"),
            )]))
            .expect("a constraint refusal is stated");
            assert_eq!(
                stated.message,
                format!(
                    "1 validation error(s) detected: Value at 'displayName' failed to satisfy \
                     constraint: Member must satisfy regular expression pattern: {quoted}"
                ),
                "case {case:?}: expected the clause to quote {quoted:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a request breaking several constraints is stated as one clause per violation,
    /// counted in the preamble and joined by a bare comma, in the order the walk found them.
    #[test]
    fn several_clauses_are_counted_and_joined_with_a_comma() {
        let refusal = Refusal::Invalid(vec![
            violation("iamRoleArn", ViolationKind::MinLength(20), Some("arn:aws")),
            violation(
                "iamRoleArn",
                ViolationKind::Pattern(
                    "^arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):iam::[0-9]{12}:role/.+$"
                        .to_string(),
                ),
                Some("arn:aws"),
            ),
        ]);
        let stated = constraint_refusal(&refusal).expect("a constraint refusal is stated");
        assert_eq!(
            stated.message,
            format!(
                "2 validation error(s) detected: Value at 'iamRoleArn' failed to satisfy \
                 constraint: Member must have length greater than or equal to 20,Value at \
                 'iamRoleArn' failed to satisfy constraint: Member must satisfy regular \
                 expression pattern: {ROLE_ARN_QUOTED}"
            ),
            "expected two clauses joined by a bare comma, got {:?}",
            stated.message
        );
    }

    /// Nothing to state: an authentication refusal keeps the framework's own code and
    /// wording, and so does a refusal holding no violation at all.
    #[test]
    fn a_refusal_this_renderer_does_not_own_is_left_alone() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "expected an authentication refusal to keep the framework's wording"
        );
        assert!(
            constraint_refusal(&Refusal::Invalid(Vec::new())).is_none(),
            "expected a refusal with no violation to keep the framework's wording"
        );
    }

    /// One emulator, one shared store — what the production router builds.
    fn emulator() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not the subject of these cases; the routing key still comes from
        // the `Authorization` header below.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire and return `(status, parsed body)`.
    async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("https://odb.us-west-2.amazonaws.com/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("Odb.{operation}"))
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/odb/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0123456789abcdef",
            )
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(bytes).unwrap_or_else(|e| {
                panic!(
                    "{operation}: response body is not JSON ({e}): {}",
                    String::from_utf8_lossy(bytes)
                )
            })
        };
        (status, parsed)
    }

    /// RULE, end to end: a request outside a modelled constraint is refused HTTP 400
    /// `ValidationException` whose message is this service's counted envelope over one
    /// value-free clause per violation — on every operation, for every constraint class.
    #[tokio::test]
    async fn the_wire_refusal_states_this_service_s_envelope() {
        let long_id = "s".repeat(65);
        // (case, operation, request, the clauses the refusal states)
        let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
            (
                "an identifier a colon keeps out of ResourceIdOrArn",
                "GetAutonomousDatabase",
                json!({"autonomousDatabaseId": "adb:db:01"}),
                vec![format!(
                    "Value at 'autonomousDatabaseId' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "an identifier a space keeps out of ResourceIdOrArn",
                "GetExadbVmCluster",
                json!({"exadbVmClusterId": "exadb vm"}),
                vec![format!(
                    "Value at 'exadbVmClusterId' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "an identifier a slash keeps out of the bare-id branch",
                "GetExascaleDbStorageVault",
                json!({"exascaleDbStorageVaultId": "vault/01"}),
                vec![format!(
                    "Value at 'exascaleDbStorageVaultId' failed to satisfy constraint: Member \
                     must satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "an identifier a dollar keeps out of ResourceIdOrArn",
                "GetOdbPeeringConnection",
                json!({"odbPeeringConnectionId": "peer$conn"}),
                vec![format!(
                    "Value at 'odbPeeringConnectionId' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "a delete whose identifier fails the pattern",
                "DeleteCloudExadataInfrastructure",
                json!({"cloudExadataInfrastructureId": "exa infra"}),
                vec![format!(
                    "Value at 'cloudExadataInfrastructureId' failed to satisfy constraint: Member \
                     must satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "a sub-resource read whose parent identifier fails the pattern",
                "GetCloudExadataInfrastructureUnallocatedResources",
                json!({"cloudExadataInfrastructureId": "exa:infra:1"}),
                vec![format!(
                    "Value at 'cloudExadataInfrastructureId' failed to satisfy constraint: Member \
                     must satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "an identifier under the length floor, which its pattern also refuses",
                "GetExascaleDbStorageVault",
                json!({"exascaleDbStorageVaultId": "abcde"}),
                vec![
                    "Value at 'exascaleDbStorageVaultId' failed to satisfy constraint: Member \
                     must have length greater than or equal to 6"
                        .to_string(),
                    format!(
                        "Value at 'exascaleDbStorageVaultId' failed to satisfy constraint: \
                         Member must satisfy regular expression pattern: \
                         {RESOURCE_ID_OR_ARN_QUOTED}"
                    ),
                ],
            ),
            (
                "an identifier over the length ceiling",
                "GetDbServer",
                json!({"cloudExadataInfrastructureId": "exainfra001", "dbServerId": long_id}),
                vec![
                    "Value at 'dbServerId' failed to satisfy constraint: Member must have length \
                     less than or equal to 64"
                        .to_string(),
                ],
            ),
            (
                "a page size over the range ceiling",
                "ListAutonomousDatabaseVersions",
                json!({"maxResults": 1001}),
                vec![
                    "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                     less than or equal to 1000"
                        .to_string(),
                ],
            ),
            (
                "a page size under the range floor",
                "ListAutonomousDatabaseVersions",
                json!({"maxResults": 0}),
                vec![
                    "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                     greater than or equal to 1"
                        .to_string(),
                ],
            ),
            (
                "a required member the request left out",
                "StopDbNode",
                json!({}),
                vec![
                    "Value null at 'dbNodeId' failed to satisfy constraint: Member must not be \
                     null"
                        .to_string(),
                ],
            ),
            (
                "a role ARN under its length floor, which its pattern also refuses",
                "AssociateIamRoleToResource",
                json!({
                    "iamRoleArn": "arn:aws:iam::1:role",
                    "awsIntegration": "KmsTde",
                    "resourceArn": "arn:aws:odb:us-west-2:000000000000:cloud-vm-cluster/vmc-001",
                }),
                vec![
                    "Value at 'iamRoleArn' failed to satisfy constraint: Member must have length \
                     greater than or equal to 20"
                        .to_string(),
                    format!(
                        "Value at 'iamRoleArn' failed to satisfy constraint: Member must satisfy \
                         regular expression pattern: {ROLE_ARN_QUOTED}"
                    ),
                ],
            ),
            (
                "a node identifier the ResourceId pattern refuses",
                "StopDbNode",
                json!({"dbNodeId": "db node 1"}),
                vec![format!(
                    "Value at 'dbNodeId' failed to satisfy constraint: Member must satisfy \
                     regular expression pattern: {RESOURCE_ID_QUOTED}"
                )],
            ),
        ];

        for (case, operation, request, clauses) in rows {
            let router = emulator();
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to be refused HTTP 400, got {status} and \
                 {body}"
            );
            let code = body.get("__type").and_then(Value::as_str).unwrap_or_default();
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected the modelled ValidationException, got {body}"
            );
            assert_eq!(
                body.get("message").and_then(Value::as_str).unwrap_or_default(),
                stated_message(&clauses),
                "case {case:?}: expected this service's envelope over {} clause(s), got {body}",
                clauses.len()
            );
        }
    }

    /// An identifier inside every bound `ResourceId` declares, used to fill the OTHER
    /// members of a request whose subject is one member's bound — so each case below
    /// states exactly one clause.
    ///
    /// `smithy_query(query="shape", shape="ResourceId")`: `@length {min:6,max:64}`,
    /// `@pattern "^[a-zA-Z0-9_~.-]+$"`.
    const IN_BOUND_ID: &str = "odbres001";

    /// RULE: a numeric member outside its modelled `@range`, or a string member outside
    /// its modelled `@length`, is refused HTTP 400 `ValidationException` whose message
    /// states the clause count, the member name and the MODELLED bound — and never the
    /// value the caller submitted, whatever its size or form.
    ///
    /// The bounds written out below are the model's, not one run's
    /// (`smithy_query(query="operation", operation="...")`): every paging member targets
    /// `Integer` with `@range {min:1,max:1000}`, every resource identifier `ResourceId`
    /// with `@length {min:6,max:64}`, and `nextToken`/`availabilityZone` are strings with
    /// a `@length` floor of 1. Rows span both constraint classes, both ends of each bound,
    /// and operations beyond the ones that were reported.
    #[tokio::test]
    async fn a_member_outside_its_modelled_bound_is_refused_without_its_value() {
        let over_length = "s".repeat(65);
        let under_length = "abcde";
        // (case, operation, request, the whole message the refusal states)
        let rows: Vec<(&str, &str, Value, String)> = vec![
            (
                "a page size over the range ceiling",
                "ListAutonomousDatabaseVersions",
                json!({"maxResults": 1001}),
                range_message("maxResults", "less", 1000),
            ),
            (
                "a page size under the range floor, on a sub-resource listing",
                "ListAutonomousVirtualMachines",
                json!({"cloudAutonomousVmClusterId": IN_BOUND_ID, "maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a page size under the range floor, on a listing of servers",
                "ListDbServers",
                json!({"cloudExadataInfrastructureId": IN_BOUND_ID, "maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a page size under the range floor, on a catalog listing",
                "ListDbSystemShapes",
                json!({"maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a page size over the range ceiling, on a listing of clones",
                "ListAutonomousDatabaseClones",
                json!({"autonomousDatabaseId": IN_BOUND_ID, "maxResults": 1001}),
                range_message("maxResults", "less", 1000),
            ),
            (
                "a page size over the range ceiling, on an operation that is implemented",
                "ListOdbNetworks",
                json!({"maxResults": 1001}),
                range_message("maxResults", "less", 1000),
            ),
            (
                "a page size under the range floor, on an operation nobody reported",
                "ListCloudVmClusters",
                json!({"maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a page size far over the range ceiling",
                "ListExadbVmClusters",
                json!({"maxResults": 123_456}),
                range_message("maxResults", "less", 1000),
            ),
            (
                "a page size at the far end of the integer line",
                "ListDbSystemShapes",
                json!({"maxResults": i32::MIN}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "an identifier under the length floor",
                "GetCloudAutonomousVmCluster",
                json!({"cloudAutonomousVmClusterId": under_length}),
                length_message("cloudAutonomousVmClusterId", "greater", 6),
            ),
            (
                "a parent identifier under the length floor",
                "GetDbNode",
                json!({"dbNodeId": IN_BOUND_ID, "cloudVmClusterId": under_length}),
                length_message("cloudVmClusterId", "greater", 6),
            ),
            (
                "an identifier under the length floor, on a cluster read",
                "GetCloudVmCluster",
                json!({"cloudVmClusterId": under_length}),
                length_message("cloudVmClusterId", "greater", 6),
            ),
            (
                "an identifier over the length ceiling",
                "GetDbServer",
                json!({
                    "cloudExadataInfrastructureId": IN_BOUND_ID,
                    "dbServerId": over_length,
                }),
                length_message("dbServerId", "less", 64),
            ),
            (
                "a backup identifier over the length ceiling",
                "GetAutonomousDatabaseBackup",
                json!({"autonomousDatabaseBackupId": over_length}),
                length_message("autonomousDatabaseBackupId", "less", 64),
            ),
            (
                "the other end of the same identifier's length bound",
                "GetAutonomousDatabaseBackup",
                json!({"autonomousDatabaseBackupId": under_length}),
                length_message("autonomousDatabaseBackupId", "greater", 6),
            ),
            (
                "an identifier one character under the length floor",
                "GetDbServer",
                json!({"cloudExadataInfrastructureId": IN_BOUND_ID, "dbServerId": "abcde"}),
                length_message("dbServerId", "greater", 6),
            ),
            (
                "an empty paging token",
                "ListAutonomousDatabaseVersions",
                json!({"nextToken": ""}),
                length_message("nextToken", "greater", 1),
            ),
            (
                "an empty availability zone, a member no report cited",
                "ListDbSystemShapes",
                json!({"availabilityZone": ""}),
                length_message("availabilityZone", "greater", 1),
            ),
        ];

        let router = emulator();
        for (case, operation, request, expected) in rows {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to be refused HTTP 400, got {status} and \
                 {body}"
            );
            let code = body.get("__type").and_then(Value::as_str).unwrap_or_default();
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected the modelled ValidationException, got {body}"
            );
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected the value-free clause {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE, the other side of the same bound: a value AT either published bound satisfies
    /// the constraint, so no clause is stated about it — whatever the operation then
    /// answers.
    #[tokio::test]
    async fn a_value_at_a_published_bound_is_no_constraint_refusal() {
        let at_ceiling = "s".repeat(64);
        // (case, operation, request)
        let rows: Vec<(&str, &str, Value)> = vec![
            (
                "a page size at the range floor",
                "ListAutonomousDatabaseVersions",
                json!({"maxResults": 1}),
            ),
            (
                "a page size at the range ceiling",
                "ListAutonomousDatabaseVersions",
                json!({"maxResults": 1000}),
            ),
            (
                "a page size at the range ceiling, on an operation that is implemented",
                "ListOdbNetworks",
                json!({"maxResults": 1000}),
            ),
            (
                "an identifier at the length floor",
                "GetCloudVmCluster",
                json!({"cloudVmClusterId": "vmc001"}),
            ),
            (
                "an identifier at the length ceiling",
                "GetAutonomousDatabaseBackup",
                json!({"autonomousDatabaseBackupId": at_ceiling}),
            ),
            (
                "a paging token one character long",
                "ListDbSystemShapes",
                json!({"nextToken": "t"}),
            ),
        ];

        let router = emulator();
        for (case, operation, request) in rows {
            let (status, body) = call(&router, operation, &request).await;
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            assert!(
                !(status == 400 && message.contains(CONSTRAINT_MARKER.trim_end())),
                "case {case:?}: expected {operation} to state no constraint clause about a value \
                 at its published bound, got {status} and {body}"
            );
        }
    }

    /// The counted preamble a refusal opens with, as AWS words it: the clause count, then
    /// FIXED text whose parenthesised plural is written out whatever that count is.
    ///
    /// Spelled out here rather than reached through [`PREAMBLE`], so inflecting the noun
    /// again — for one clause or for several — fails these cases instead of moving with
    /// them.
    fn counted_preamble(count: usize) -> String {
        format!("{count} validation error(s) detected: ")
    }

    /// The clause stated about a `@required` member the request did not carry: absence is
    /// the fact, so the subject keeps its `null` half.
    fn absent_member_clause(member: &str) -> String {
        format!("Value null at '{member}' failed to satisfy constraint: Member must not be null")
    }

    /// RULE, end to end: a request that omits a `@required` member is refused HTTP 400
    /// `ValidationException` whose message is the clause count followed by the FIXED
    /// preamble — the noun is never inflected to the count — over one absence clause per
    /// member the request left out.
    ///
    /// The members below are the ones the model marks `@required` on each operation
    /// (`smithy_query(query="operation", operation="StopDbNode,DeleteOdbNetwork,...",
    /// model_path="services/service-com-amazonaws-odb-odb/smithy-model/com-amazonaws-odb-odb.json")`),
    /// so what each row leaves out is the model's requirement, not one run's. Rows span
    /// members targeting a string, a boolean and an enum, a member left out beside sibling
    /// members the request DID carry, operations that are implemented and operations that
    /// are still scaffolded, and operations no report cited.
    #[tokio::test]
    async fn an_absent_required_member_is_counted_under_the_fixed_preamble() {
        // (case, operation, request, the `@required` members it leaves out)
        let rows: Vec<(&str, &str, Value, Vec<&str>)> = vec![
            (
                "a node stop with no node named",
                "StopDbNode",
                json!({}),
                vec!["dbNodeId"],
            ),
            (
                "an Exascale cluster delete with no cluster named",
                "DeleteExadbVmCluster",
                json!({}),
                vec!["exadbVmClusterId"],
            ),
            (
                "a backup delete with no backup named",
                "DeleteAutonomousDatabaseBackup",
                json!({}),
                vec!["autonomousDatabaseBackupId"],
            ),
            (
                "a VM cluster delete with no cluster named",
                "DeleteCloudVmCluster",
                json!({}),
                vec!["cloudVmClusterId"],
            ),
            (
                "a minor-version listing with no version named",
                "ListGiMinorVersions",
                json!({}),
                vec!["giVersion"],
            ),
            (
                "a network delete carrying its identifier but not the boolean beside it",
                "DeleteOdbNetwork",
                json!({"odbNetworkId": IN_BOUND_ID}),
                vec!["deleteAssociatedResources"],
            ),
            (
                "a peering-connection delete with no connection named",
                "DeleteOdbPeeringConnection",
                json!({}),
                vec!["odbPeeringConnectionId"],
            ),
            (
                "an autonomous database stop with no database named",
                "StopAutonomousDatabase",
                json!({}),
                vec!["autonomousDatabaseId"],
            ),
            (
                "the same member absent from the start of a node, which no report cited",
                "StartDbNode",
                json!({}),
                vec!["dbNodeId"],
            ),
            (
                "a reboot with no node named, which no report cited",
                "RebootDbNode",
                json!({}),
                vec!["dbNodeId"],
            ),
            (
                "a network read with no network named, on an implemented operation",
                "GetOdbNetwork",
                json!({}),
                vec!["odbNetworkId"],
            ),
            (
                "a peering create carrying the peer network but not its own",
                "CreateOdbPeeringConnection",
                json!({"peerNetworkId": IN_BOUND_ID}),
                vec!["odbNetworkId"],
            ),
            (
                "an implemented create missing the subnet beside a well-formed name",
                "CreateOdbNetwork",
                json!({"displayName": "odb_network_1"}),
                vec!["clientSubnetCidr"],
            ),
            (
                "an enum-targeted required member left out",
                "AssociateIamRoleToResource",
                json!({
                    "iamRoleArn": "arn:aws:iam::000000000000:role/odb-access",
                    "resourceArn": "arn:aws:odb:us-west-2:000000000000:cloud-vm-cluster/vmc-001",
                }),
                vec!["awsIntegration"],
            ),
        ];

        let router = emulator();
        for (case, operation, request, absent) in rows {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to be refused HTTP 400, got {status} and \
                 {body}"
            );
            let code = body.get("__type").and_then(Value::as_str).unwrap_or_default();
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected the modelled ValidationException, got {body}"
            );
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            let preamble = counted_preamble(absent.len());
            assert!(
                message.starts_with(&preamble),
                "case {case:?}: expected the refusal to open with {preamble:?}, got {message:?}"
            );
            for member in &absent {
                let clause = absent_member_clause(member);
                assert!(
                    message.contains(&clause),
                    "case {case:?}: expected the refusal to state {clause:?}, got {message:?}"
                );
            }
            // Those clauses and nothing else: one requirement is stated per absent member,
            // so the count in the preamble is the number of clauses that follow it.
            assert_eq!(
                message.matches(CONSTRAINT_MARKER).count(),
                absent.len(),
                "case {case:?}: expected exactly {} clause(s) under the preamble, got {message:?}",
                absent.len()
            );
        }
    }

    /// A role ARN inside every bound `RoleArn` declares, and a resource ARN inside every
    /// bound `Arn` declares, used to fill the OTHER members of a request whose subject is
    /// one member's enumerated type — so each case below states exactly one clause.
    ///
    /// `smithy_query(query="operation", operation="DisassociateIamRoleFromResource")`:
    /// `iamRoleArn` targets `RoleArn` (`@length {min:20,max:2048}`, an IAM role ARN
    /// `@pattern`) and `resourceArn` targets `Arn` (an ODB cluster ARN `@pattern`).
    const IN_BOUND_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/odb-integration";
    const IN_BOUND_RESOURCE_ARN: &str =
        "arn:aws:odb:us-west-2:000000000000:cloud-vm-cluster/vmc-001";

    /// One case of the enum refusal below: a request that carries `sent` in `member`, and
    /// the values the refusal has to list for the type that member targets.
    struct EnumCase {
        case: &'static str,
        operation: &'static str,
        request: Value,
        member: &'static str,
        sent: &'static str,
        listed: &'static [&'static str],
    }

    /// RULE, end to end: a member carrying a value outside the enumerated type it targets
    /// is refused HTTP 400 `ValidationException` whose message NAMES that member — no
    /// `failed to satisfy constraint` wrapper and none of the value the caller sent — and
    /// lists the values that type admits in the order this service walks them.
    ///
    /// The rows span every input member of this API that targets an enumerated type: both
    /// operations carrying the one-value integration set, both filters of a backup listing,
    /// and a version listing's workload — one value set of one, one of four, one of five
    /// and one of six. The listed sets are written out rather than derived, so a case fails
    /// if the walk changes; the values themselves are the model's
    /// (`smithy_query(query="shape", shape="SupportedAwsIntegration,
    /// AutonomousDatabaseBackupStatus,AutonomousDatabaseBackupType,DbWorkload")`).
    #[tokio::test]
    async fn an_enum_refusal_names_the_member_and_lists_the_permitted_values() {
        let rows: Vec<EnumCase> = vec![
            EnumCase {
                case: "the integration a role is held for, on the disassociation",
                operation: "DisassociateIamRoleFromResource",
                request: json!({
                    "iamRoleArn": IN_BOUND_ROLE_ARN,
                    "awsIntegration": "KmsTDE",
                    "resourceArn": IN_BOUND_RESOURCE_ARN,
                }),
                member: "awsIntegration",
                sent: "KmsTDE",
                listed: &["KmsTde"],
            },
            EnumCase {
                case: "the same integration member on the association",
                operation: "AssociateIamRoleToResource",
                request: json!({
                    "iamRoleArn": IN_BOUND_ROLE_ARN,
                    "awsIntegration": "kmstde",
                    "resourceArn": IN_BOUND_RESOURCE_ARN,
                }),
                member: "awsIntegration",
                sent: "kmstde",
                listed: &["KmsTde"],
            },
            EnumCase {
                case: "a backup listing's status filter",
                operation: "ListAutonomousDatabaseBackups",
                request: json!({"autonomousDatabaseId": IN_BOUND_ID, "status": "AVAILABLE"}),
                member: "status",
                sent: "AVAILABLE",
                listed: &["ACTIVE", "FAILED", "DELETING", "UPDATING", "CREATING"],
            },
            EnumCase {
                case: "the other filter of the same listing",
                operation: "ListAutonomousDatabaseBackups",
                request: json!({"autonomousDatabaseId": IN_BOUND_ID, "type": "HOURLY"}),
                member: "type",
                sent: "HOURLY",
                listed: &[
                    "CUMULATIVE_INCREMENTAL",
                    "LONGTERM",
                    "VIRTUAL_FULL",
                    "ROLL_FORWARD_IMAGE_COPY",
                    "FULL",
                    "INCREMENTAL",
                ],
            },
            EnumCase {
                case: "a version listing's workload filter",
                operation: "ListAutonomousDatabaseVersions",
                request: json!({"dbWorkload": "OLAP"}),
                member: "dbWorkload",
                sent: "OLAP",
                listed: &["AJD", "OLTP", "APEX", "LH"],
            },
        ];

        let router = emulator();
        for EnumCase {
            case,
            operation,
            request,
            member,
            sent,
            listed,
        } in rows
        {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to be refused HTTP 400, got {status} and \
                 {body}"
            );
            let code = body.get("__type").and_then(Value::as_str).unwrap_or_default();
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected the modelled ValidationException, got {body}"
            );
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            assert_eq!(
                message,
                format!(
                    "1 validation error(s) detected: Member {member} must satisfy enum value \
                     set: [{}]",
                    listed.join(", ")
                ),
                "case {case:?}: expected the member-named enum clause, got {message:?}"
            );
            assert!(
                !message.contains(CONSTRAINT_MARKER.trim_end()) && !message.contains(sent),
                "case {case:?}: expected no constraint wrapper and no rejected value, got \
                 {message:?}"
            );
        }
    }

    /// RULE, over the clause count: the preamble's only variable part is the leading
    /// number — the text after it is fixed, so the noun is not inflected for one clause and
    /// not for several.
    ///
    /// Rows reach counts of one, two and three by breaking one requirement, two
    /// requirements of one member, and one requirement of each of three members, on
    /// constraint classes the model declares (`@required`, `@length`, `@range`,
    /// `@pattern`). Only the preamble and the number of clauses are asserted here: which
    /// clauses are stated is the subject of the cases above.
    #[tokio::test]
    async fn the_preamble_is_fixed_text_whatever_the_clause_count() {
        // (case, operation, request, how many clauses the model's constraints make of it)
        let rows: Vec<(&str, &str, Value, usize)> = vec![
            (
                "one absent required member",
                "StopDbNode",
                json!({}),
                1,
            ),
            (
                "one member outside one bound",
                "ListOdbNetworks",
                json!({"maxResults": 1001}),
                1,
            ),
            (
                "one member breaking both its length floor and its pattern",
                "GetOdbNetwork",
                json!({"odbNetworkId": "abcde"}),
                2,
            ),
            (
                "a role ARN breaking both its length floor and its pattern",
                "AssociateIamRoleToResource",
                json!({
                    "iamRoleArn": "arn:aws:iam::1:role",
                    "awsIntegration": "KmsTde",
                    "resourceArn": "arn:aws:odb:us-west-2:000000000000:cloud-vm-cluster/vmc-001",
                }),
                2,
            ),
            (
                "three members each breaking one requirement",
                "ListDbSystemShapes",
                json!({"maxResults": 0, "nextToken": "", "availabilityZone": ""}),
                3,
            ),
            (
                "a required member present but empty, beside two members out of bound",
                "ListGiMinorVersions",
                json!({"giVersion": "", "maxResults": 0, "nextToken": ""}),
                3,
            ),
        ];

        let router = emulator();
        for (case, operation, request, clauses) in rows {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to be refused HTTP 400, got {status} and \
                 {body}"
            );
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            let preamble = counted_preamble(clauses);
            assert!(
                message.starts_with(&preamble),
                "case {case:?}: expected the refusal to open with {preamble:?}, got {message:?}"
            );
            assert_eq!(
                message.matches(CONSTRAINT_MARKER).count(),
                clauses,
                "case {case:?}: expected {clauses} clause(s) under the preamble, got {message:?}"
            );
        }
    }

    /// RULE: the member-named enum clause is one clause among the others — a request
    /// breaking an enumerated type AND another constraint is counted and joined exactly as
    /// any other refusal, with each class stated in its own form.
    #[tokio::test]
    async fn an_enum_clause_sits_beside_the_clauses_of_other_classes() {
        let router = emulator();
        let (status, body) = call(
            &router,
            "DisassociateIamRoleFromResource",
            &json!({
                "iamRoleArn": "arn:aws",
                "awsIntegration": "kmstde",
                "resourceArn": IN_BOUND_RESOURCE_ARN,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "expected the request to be refused HTTP 400, got {status} and {body}"
        );
        let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
        assert!(
            message.starts_with("3 validation error(s) detected: "),
            "expected the three broken constraints counted in the preamble, got {message:?}"
        );
        for clause in [
            "Member awsIntegration must satisfy enum value set: [KmsTde]",
            "Value at 'iamRoleArn' failed to satisfy constraint: Member must have length greater \
             than or equal to 20",
        ] {
            assert!(
                message.contains(clause),
                "expected the envelope to state {clause:?}, got {message:?}"
            );
        }
        assert!(
            !message.contains("kmstde") && !message.contains("arn:aws:"),
            "expected no rejected value in the envelope, got {message:?}"
        );
    }

    /// RULE, end to end: a request that omits several `@required` members is refused with
    /// ONE CLAUSE PER omitted member, counted in the preamble and stated in member-path
    /// order — where a read that stops at the first absence can state only that one.
    ///
    /// The rows span operations requiring two members and three, a request that omits all
    /// of them and one that omits some, and the single-absence case the read reports on its
    /// own. The members each operation requires are the model's
    /// (`smithy_query(query="operation", operation="...")`): `DisassociateIamRoleFromResource`
    /// declares `iamRoleArn` BEFORE `awsIntegration`, so the stated order is not the order
    /// the input shape declares them in.
    #[tokio::test]
    async fn every_absent_required_member_is_stated() {
        // (case, operation, request, the omitted members in the order stated)
        let rows: Vec<(&str, &str, Value, Vec<&str>)> = vec![
            (
                "a disassociation that states nothing at all",
                "DisassociateIamRoleFromResource",
                json!({}),
                vec!["awsIntegration", "iamRoleArn", "resourceArn"],
            ),
            (
                "the association, which requires the same three",
                "AssociateIamRoleToResource",
                json!({}),
                vec!["awsIntegration", "iamRoleArn", "resourceArn"],
            ),
            (
                "a tagging that states neither the resource nor the tags",
                "TagResource",
                json!({}),
                vec!["resourceArn", "tags"],
            ),
            (
                "an untagging that states neither the resource nor the keys",
                "UntagResource",
                json!({}),
                vec!["resourceArn", "tagKeys"],
            ),
            (
                "an association of virtual machines that states neither member",
                "AssociateVirtualMachinesToCloudVmCluster",
                json!({}),
                vec!["cloudVmClusterId", "dbServers"],
            ),
            (
                "a tagging that states the tags and not the resource",
                "TagResource",
                json!({"tags": {"owner": "odb"}}),
                vec!["resourceArn"],
            ),
            (
                "an operation requiring one member, which states that one",
                "StopDbNode",
                json!({}),
                vec!["dbNodeId"],
            ),
        ];

        let router = emulator();
        for (case, operation, request, omitted) in rows {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to be refused HTTP 400, got {status} and \
                 {body}"
            );
            let code = body.get("__type").and_then(Value::as_str).unwrap_or_default();
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected the modelled ValidationException, got {body}"
            );
            let clauses: Vec<String> = omitted
                .iter()
                .map(|member| {
                    format!(
                        "Value null at '{member}' failed to satisfy constraint: Member must not \
                         be null"
                    )
                })
                .collect();
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            assert_eq!(
                message,
                stated_message(&clauses),
                "case {case:?}: expected a clause for each of {omitted:?}, got {message:?}"
            );
        }
    }

    /// RULE: a request the model ACCEPTS is served by the operation itself — the wrapper in
    /// front of every operation that states each absent required member
    /// (`crate::service::stated_absences`) refuses nothing else, so an accepted request
    /// reaches its handler and answers that handler's own output.
    #[tokio::test]
    async fn a_request_the_model_accepts_is_served_by_the_operation() {
        let router = emulator();
        // A create and a read of this service's one implemented resource, both stating
        // every member the model requires.
        let (created_status, created) = call(
            &router,
            "CreateOdbNetwork",
            &json!({
                "displayName": "odb_net_one",
                "availabilityZone": "us-west-2a",
                "clientSubnetCidr": "10.0.1.0/24",
                "backupSubnetCidr": "10.0.2.0/24",
            }),
        )
        .await;
        assert_eq!(
            created_status, 200,
            "expected the create the model accepts to be served, got {created_status} and \
             {created}"
        );
        let minted = created
            .get("odbNetworkId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            !minted.is_empty(),
            "expected the create to answer the id it minted, got {created}"
        );

        let (listed_status, listed) = call(&router, "ListOdbNetworks", &json!({})).await;
        assert_eq!(
            listed_status, 200,
            "expected the listing the model accepts to be served, got {listed_status} and \
             {listed}"
        );
        let networks = listed
            .get("odbNetworks")
            .and_then(Value::as_array)
            .map(|held| {
                held.iter()
                    .filter_map(|network| network.get("odbNetworkId").and_then(Value::as_str))
                    .any(|id| id == minted)
            })
            .unwrap_or_default();
        assert!(
            networks,
            "expected the listing to report the network the create minted ({minted:?}), got \
             {listed}"
        );
    }

    /// The whole message a single `@range` violation of `member` is stated in, with `bound`
    /// taken from the model and `direction` naming which end it is.
    fn range_message(member: &str, direction: &str, bound: i64) -> String {
        format!(
            "1 validation error(s) detected: Value at '{member}' failed to satisfy constraint: \
             Member must have value {direction} than or equal to {bound}"
        )
    }

    /// The whole message a single `@length` violation of `member` is stated in.
    fn length_message(member: &str, direction: &str, bound: i64) -> String {
        format!(
            "1 validation error(s) detected: Value at '{member}' failed to satisfy constraint: \
             Member must have length {direction} than or equal to {bound}"
        )
    }

    /// RULE, over the PAGINATED surface as a whole: a page size outside the `@range` the
    /// model declares on it, or a filter outside its `@length`, is refused HTTP 400
    /// `ValidationException` stating the clause count under the fixed preamble, the member
    /// name and the MODELLED bound — never the value the caller submitted, on any listing
    /// and at either end of any bound.
    ///
    /// The bounds below are each operation's own, read from the model rather than from one
    /// run (`smithy_query(query="operation",
    /// operation="ListAutonomousDatabasePeers,ListAutonomousDatabases,ListCloudExadataInfrastructures,ListDbNodes,ListExadbVmClusters,ListExascaleDbStorageVaults,ListFlexComponents,ListGiVersions,ListOdbNetworks")`):
    /// every `maxResults` targets `Integer` with `@range {min:1,max:1000}`, every
    /// `nextToken` a `String` with `@length {min:1,max:8192}`, and the `shape` filter a
    /// `String` whose ceiling DIFFERS between the two listings that take one — 255 for grid
    /// infrastructure versions, 256 for flex components — which is why a row carries its
    /// own bound instead of one shared constant. Rows span listings with no other member,
    /// listings with a required parent, listings with an optional parent, both ends of the
    /// range, both classes of bound, and listings no report cited.
    #[tokio::test]
    async fn a_paging_or_filter_bound_is_stated_without_the_value_on_every_listing() {
        // `@length max 255` on one listing's filter, 256 on the other: one character past
        // each ceiling, so each row states exactly that listing's bound.
        let over_255 = "s".repeat(256);
        let over_256 = "s".repeat(257);
        // (case, operation, request, the whole message the refusal states)
        let rows: Vec<(&str, &str, Value, String)> = vec![
            (
                "a page size over the ceiling, on a listing of peers under a required parent",
                "ListAutonomousDatabasePeers",
                json!({"autonomousDatabaseId": IN_BOUND_ID, "maxResults": 1001}),
                range_message("maxResults", "less", 1000),
            ),
            (
                "a page size under the floor, on a listing with no other member",
                "ListAutonomousDatabases",
                json!({"maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a page size under the floor, on a listing of nodes under a parent cluster",
                "ListDbNodes",
                json!({"cloudVmClusterId": IN_BOUND_ID, "maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a page size under the floor, on a listing with an optional parent",
                "ListExadbVmClusters",
                json!({"maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a page size over the ceiling, on a listing of storage vaults",
                "ListExascaleDbStorageVaults",
                json!({"maxResults": 1001}),
                range_message("maxResults", "less", 1000),
            ),
            (
                "a page size at the top of the integer line",
                "ListExascaleDbStorageVaults",
                json!({"maxResults": i32::MAX}),
                range_message("maxResults", "less", 1000),
            ),
            (
                "a page size under the floor, on a catalog of flex components",
                "ListFlexComponents",
                json!({"maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a page size under the floor, on a listing of infrastructures",
                "ListCloudExadataInfrastructures",
                json!({"maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a page size under the floor, on the one listing that is implemented",
                "ListOdbNetworks",
                json!({"maxResults": 0}),
                range_message("maxResults", "greater", 1),
            ),
            (
                "a shape filter one character over its ceiling",
                "ListGiVersions",
                json!({"shape": over_255}),
                length_message("shape", "less", 255),
            ),
            (
                "the other listing's shape filter, one character over ITS higher ceiling",
                "ListFlexComponents",
                json!({"shape": over_256}),
                length_message("shape", "less", 256),
            ),
            (
                "a shape filter under its length floor",
                "ListGiVersions",
                json!({"shape": ""}),
                length_message("shape", "greater", 1),
            ),
            (
                "an empty paging token, a member no report cited",
                "ListFlexComponents",
                json!({"nextToken": ""}),
                length_message("nextToken", "greater", 1),
            ),
        ];

        let router = emulator();
        for (case, operation, request, expected) in rows {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to be refused HTTP 400, got {status} and \
                 {body}"
            );
            let code = body.get("__type").and_then(Value::as_str).unwrap_or_default();
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected the modelled ValidationException, got {body}"
            );
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected the value-free clause {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE, the other side of those same bounds: a page size or a filter AT a published
    /// bound satisfies the constraint, so no clause is stated about it — including the
    /// filter whose ceiling is the higher of the two.
    #[tokio::test]
    async fn a_page_size_or_filter_at_its_published_bound_states_no_clause() {
        let at_255 = "s".repeat(255);
        let at_256 = "s".repeat(256);
        // (case, operation, request)
        let rows: Vec<(&str, &str, Value)> = vec![
            (
                "a page size at the range ceiling, on a listing of peers",
                "ListAutonomousDatabasePeers",
                json!({"autonomousDatabaseId": IN_BOUND_ID, "maxResults": 1000}),
            ),
            (
                "a page size at the range floor, on a catalog of flex components",
                "ListFlexComponents",
                json!({"maxResults": 1}),
            ),
            (
                "a page size at the range floor, on a listing of storage vaults",
                "ListExascaleDbStorageVaults",
                json!({"maxResults": 1}),
            ),
            (
                "a shape filter at its length ceiling",
                "ListGiVersions",
                json!({"shape": at_255}),
            ),
            (
                "the other listing's shape filter at ITS higher ceiling",
                "ListFlexComponents",
                json!({"shape": at_256}),
            ),
        ];

        let router = emulator();
        for (case, operation, request) in rows {
            let (status, body) = call(&router, operation, &request).await;
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            assert!(
                !(status == 400 && message.contains(CONSTRAINT_MARKER.trim_end())),
                "case {case:?}: expected {operation} to state no constraint clause about a value \
                 at its published bound, got {status} and {body}"
            );
        }
    }

    /// The whole message a refusal over `clauses` states, written out from the fixed text
    /// and the ONE character the clauses are separated by rather than reached through
    /// [`stated_message`] — so a renderer that joins them any other way fails the cases
    /// below instead of moving with them.
    fn expected_envelope(clauses: &[String]) -> String {
        format!(
            "{count} validation error(s) detected: {joined}",
            count = clauses.len(),
            joined = clauses.join(",")
        )
    }

    /// The clause stated about a value shorter than the `@length` floor `min` the model
    /// declares on `member`.
    fn floor_clause(member: &str, min: u32) -> String {
        format!(
            "Value at '{member}' failed to satisfy constraint: Member must have length greater \
             than or equal to {min}"
        )
    }

    /// The clause stated about a value longer than the `@length` ceiling `max`.
    fn ceiling_clause(member: &str, max: u32) -> String {
        format!(
            "Value at '{member}' failed to satisfy constraint: Member must have length less than \
             or equal to {max}"
        )
    }

    /// The clause stated about a value outside the `@pattern` on `member`, quoting
    /// `expression` as a refusal quotes it — without the anchors that make it a whole-value
    /// match.
    fn expression_clause(member: &str, expression: &str) -> String {
        format!(
            "Value at '{member}' failed to satisfy constraint: Member must satisfy regular \
             expression pattern: {expression}"
        )
    }

    /// RULE, end to end and over the whole identifier surface: when ONE member breaks
    /// SEVERAL of the requirements the model declares on it, the refusal states one clause
    /// per requirement and separates the clauses with a bare comma — never a semicolon, and
    /// never any other punctuation — under the same counted, uninflected preamble a
    /// single-clause refusal carries, with the submitted value stated in none of them.
    ///
    /// Every bound and expression below is the model's, read from it rather than from one
    /// run (`smithy_query(query="operation",
    /// operation="AssociateIamRoleToResource,DeleteAutonomousDatabase,DeleteExascaleDbStorageVault,GetCloudExadataInfrastructure,ListCloudAutonomousVmClusters,GetOdbNetwork,GetCloudVmCluster,ListAutonomousDatabaseBackups",
    /// model_path="services/service-com-amazonaws-odb-odb/smithy-model/com-amazonaws-odb-odb.json")`):
    /// `ResourceIdOrArn` carries `@length {min:6,max:2048}`, `ResourceId`
    /// `@length {min:6,max:64}` and `RoleArn` `@length {min:20,max:2048}`, each beside its
    /// own `@pattern`. Rows span the three shapes an identifier targets, a required member
    /// and an optional one, a reader, a writer and a listing, both ends of a length bound,
    /// a zero-length value, operations no report cited, and clause counts of one, two and
    /// three — so the separator is asserted wherever there is more than one clause and the
    /// absence of a separator wherever there is one.
    #[tokio::test]
    async fn several_clauses_of_one_member_are_separated_by_a_bare_comma() {
        // One character past the `ResourceId` ceiling, and outside its expression too.
        let over_ceiling = format!("{} ", "s".repeat(64));
        // (case, operation, request, the value the request sent, the clauses stated)
        let rows: Vec<(&str, &str, Value, &str, Vec<String>)> = vec![
            (
                "a role ARN under its floor and outside its expression",
                "AssociateIamRoleToResource",
                json!({
                    "iamRoleArn": "arn:aws:iam::1:role",
                    "awsIntegration": "KmsTde",
                    "resourceArn": "arn:aws:odb:us-west-2:000000000000:cloud-vm-cluster/vmc-001",
                }),
                "arn:aws:iam::1:role",
                vec![
                    floor_clause("iamRoleArn", 20),
                    expression_clause("iamRoleArn", ROLE_ARN_QUOTED),
                ],
            ),
            (
                "a delete whose identifier is under the floor its expression also refuses",
                "DeleteAutonomousDatabase",
                json!({"autonomousDatabaseId": "adb01"}),
                "adb01",
                vec![
                    floor_clause("autonomousDatabaseId", 6),
                    expression_clause("autonomousDatabaseId", RESOURCE_ID_OR_ARN_QUOTED),
                ],
            ),
            (
                "a vault delete whose identifier is one character short",
                "DeleteExascaleDbStorageVault",
                json!({"exascaleDbStorageVaultId": "vlt~1"}),
                "vlt~1",
                vec![
                    floor_clause("exascaleDbStorageVaultId", 6),
                    expression_clause("exascaleDbStorageVaultId", RESOURCE_ID_OR_ARN_QUOTED),
                ],
            ),
            (
                "a read whose infrastructure identifier is one character short",
                "GetCloudExadataInfrastructure",
                json!({"cloudExadataInfrastructureId": "exa.1"}),
                "exa.1",
                vec![
                    floor_clause("cloudExadataInfrastructureId", 6),
                    expression_clause("cloudExadataInfrastructureId", RESOURCE_ID_OR_ARN_QUOTED),
                ],
            ),
            (
                "a listing whose OPTIONAL parent identifier is one character short",
                "ListCloudAutonomousVmClusters",
                json!({"cloudExadataInfrastructureId": "x-y.z"}),
                "x-y.z",
                vec![
                    floor_clause("cloudExadataInfrastructureId", 6),
                    expression_clause("cloudExadataInfrastructureId", RESOURCE_ID_OR_ARN_QUOTED),
                ],
            ),
            (
                "a network read whose identifier is one character short",
                "GetOdbNetwork",
                json!({"odbNetworkId": "net-1"}),
                "net-1",
                vec![
                    floor_clause("odbNetworkId", 6),
                    expression_clause("odbNetworkId", RESOURCE_ID_OR_ARN_QUOTED),
                ],
            ),
            (
                "a network read whose identifier carries nothing at all",
                "GetOdbNetwork",
                json!({"odbNetworkId": ""}),
                "",
                vec![
                    floor_clause("odbNetworkId", 6),
                    expression_clause("odbNetworkId", RESOURCE_ID_OR_ARN_QUOTED),
                ],
            ),
            (
                // A shape and an operation no report cited, on the other identifier type.
                "a cluster read whose identifier is short AND holds a space",
                "GetCloudVmCluster",
                json!({"cloudVmClusterId": "vmc 1"}),
                "vmc 1",
                vec![
                    floor_clause("cloudVmClusterId", 6),
                    expression_clause("cloudVmClusterId", RESOURCE_ID_QUOTED),
                ],
            ),
            (
                "a listing whose parent identifier is over its ceiling AND holds a space",
                "ListAutonomousDatabaseBackups",
                json!({"autonomousDatabaseId": over_ceiling}),
                over_ceiling.as_str(),
                vec![
                    ceiling_clause("autonomousDatabaseId", 64),
                    expression_clause("autonomousDatabaseId", RESOURCE_ID_QUOTED),
                ],
            ),
            (
                // Three clauses, two members: the ARN's two behind the resource ARN's one,
                // in member-path order.
                "a role association whose target ARN is outside its expression as well",
                "AssociateIamRoleToResource",
                json!({
                    "iamRoleArn": "arn:aws:iam::1:role",
                    "awsIntegration": "KmsTde",
                    "resourceArn": "arn:aws:s3:::an-unassociable-bucket",
                }),
                "arn:aws:iam::1:role",
                vec![
                    floor_clause("iamRoleArn", 20),
                    expression_clause("iamRoleArn", ROLE_ARN_QUOTED),
                    expression_clause("resourceArn", RESOURCE_ARN_QUOTED),
                ],
            ),
            (
                // One clause: long enough for the floor, outside the expression — nothing to
                // separate, so the message carries no separator at all.
                "an identifier long enough for the floor but outside its expression",
                "GetOdbNetwork",
                json!({"odbNetworkId": "odb:net:1"}),
                "odb:net:1",
                vec![expression_clause("odbNetworkId", RESOURCE_ID_OR_ARN_QUOTED)],
            ),
        ];

        let router = emulator();
        for (case, operation, request, sent, clauses) in rows {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to be refused HTTP 400, got {status} and \
                 {body}"
            );
            let code = body.get("__type").and_then(Value::as_str).unwrap_or_default();
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected the modelled ValidationException, got {body}"
            );
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            let expected = expected_envelope(&clauses);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(';'),
                "case {case:?}: expected the clauses to be separated by a bare comma, got \
                 {message:?}"
            );
            assert!(
                sent.is_empty() || !message.contains(sent),
                "case {case:?}: expected the submitted value {sent:?} to be stated in no clause, \
                 got {message:?}"
            );
        }
    }
}
