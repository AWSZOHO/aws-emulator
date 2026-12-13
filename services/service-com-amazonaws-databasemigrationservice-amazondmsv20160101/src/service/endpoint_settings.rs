// SPDX-License-Identifier: CC0-1.0

//! How DMS states a value an endpoint's engine-specific SETTINGS block does not admit, and
//! the operation wrapper that lets it.
//!
//! # The rule
//!
//! An endpoint carries its engine's own settings in a block of its own
//! (`PostgreSQLSettings`, `MySQLSettings`, `S3Settings`, … — one member per engine on
//! `CreateEndpoint` and `ModifyEndpoint`), and DMS validates that block as the endpoint
//! settings of the engine and the ROLE the request declared, rather than as a member of the
//! request like any other: a value a settings field does not admit comes back in the
//! endpoint-settings layer's own sentence ([`message`]), naming the settings block, the role
//! and the field, and not in the constraint envelope that would name the member path and the
//! value set.
//!
//! # Why the sentence cannot be worded at the refusal seam
//!
//! The sentence names the role the endpoint was declared in (`EndpointType`, "source" or
//! "target"), which is a value the REQUEST carries and no violation does — and
//! `Service::override_refusal` is handed the violations alone. So the two halves are split:
//! the refusal seam recognises the refused settings field and NOTES it
//! ([`refused_settings_member`], noted through
//! [`::service_common::restated_refusal::note_refusal`]), and [`restate`] — which the shared
//! operation wrapper hands the request and the rendered response — writes the sentence into
//! the answer. Nothing else about the response moves: the status, the error code and every
//! other body member stay as the renderer wrote them.
//!
//! The wrapper is also what puts the operation being served in scope, which the rest of this
//! service's refusal wording reads back ([`super::refusals`]).

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{Violation, ViolationKind};

/// The suffix the model names every engine-settings member of an endpoint request with
/// (`PostgreSQLSettings`, `MySQLSettings`, `DmsTransferSettings`, … —
/// `smithy_query(query="operation",operation="CreateEndpoint")`), which is how a refusal
/// recognises one without a row per engine: a block the model adds later is recognised the
/// same way.
const SETTINGS_SUFFIX: &str = "Settings";

/// The operations that carry an endpoint's settings blocks, and so the only ones whose
/// refusals this layer words: the create and the modify
/// (`smithy_query(query="operation",operation="CreateEndpoint,ModifyEndpoint")`, whose inputs
/// are the two that declare them).
const ENDPOINT_SETTINGS_OPERATIONS: [&str; 2] = ["CreateEndpoint", "ModifyEndpoint"];

/// The member every endpoint request declares the endpoint's ROLE in, as the wire carries it
/// — "The type of endpoint. Valid values are source and target"
/// (`CreateEndpoint$EndpointType`). An `awsJson1_1` body names a member as the model spells
/// it, which is why this is the model's own spelling rather than the lowerCamel a violation
/// path carries.
const ENDPOINT_TYPE_MEMBER: &str = "EndpointType";

/// The error code the answer this layer rewords carries, which is the one body it owns: the
/// refusal DMS states for a rejected argument ([`super::INVALID_PARAMETER_VALUE_EXCEPTION`]).
const REWORDED_CODE: [&str; 1] = [super::INVALID_PARAMETER_VALUE_EXCEPTION];

/// The body member the refusal's text travels in, which the framework's pre-handler renderer
/// writes under its synthetic shape's lowercase name.
const DETAIL_MEMBER: &str = "message";

/// What DMS answers a value an endpoint settings field does not admit.
///
/// Fixed text — "Invalid value provided for ", " " and " field " — around three variable
/// parts, each of which comes from the request: the settings block the value was carried in
/// as the model spells that shape, the role the endpoint was declared in, and the field
/// inside the block as DMS spells it (the lowerCamel the wire reads it under).
#[must_use]
pub(crate) fn message(settings: &str, role: &str, field: &str) -> String {
    format!("Invalid value provided for {settings} {role} field {field}")
}

/// The settings field a refusal is about — `<settings block>.<field>`, as the boundary reads
/// the path — or `None` for a refusal this layer does not word.
///
/// Four things have to hold, and each is what makes the sentence the right one:
///
/// * the operation is one that carries an endpoint's settings blocks
///   ([`ENDPOINT_SETTINGS_OPERATIONS`]), since another operation's two-segment member path is
///   not an endpoint setting;
/// * the refusal is about ONE thing: the sentence names one field, so a request that broke
///   more than one rule is stated in the envelope, which carries a clause for each;
/// * the path names a field of a settings BLOCK — two segments, the first of which is a
///   settings member ([`SETTINGS_SUFFIX`]);
/// * the rule broken is about the VALUE the field carried, which is every rule but the
///   absence of a member: "invalid value provided" says nothing about a member the request
///   left out.
#[must_use]
pub(crate) fn refused_settings_member(
    operation: Option<&str>,
    violations: &[Violation],
) -> Option<String> {
    if !operation.is_some_and(|served| ENDPOINT_SETTINGS_OPERATIONS.contains(&served)) {
        return None;
    }
    let [only] = violations else {
        return None;
    };
    if matches!(only.kind, ViolationKind::MissingRequiredMember) {
        return None;
    }
    let (block, field) = only.path.split_once('.')?;
    if !block.ends_with(SETTINGS_SUFFIX) || field.contains('.') {
        return None;
    }
    Some(only.path.clone())
}

/// The wrapper this service hands back from `Service::override_operation`: the workspace's
/// shared one ([`::service_common::restated_refusal::RestatedRefusalOperation`]), which
/// serves the modelled operation the routing table names — so the framework keeps the whole
/// deserialize -> validate -> handle -> serialize walk and every status, code and message it
/// answers with — and then hands what it answered to [`restate`].
pub(crate) const REFUSAL_OPERATION: ::service_common::restated_refusal::RestatedRefusalOperation =
    ::service_common::restated_refusal::RestatedRefusalOperation::new(restate);

/// State the endpoint-settings sentence on the answer the framework rendered, where the
/// refusal seam noted a refused settings field ([`refused_settings_member`]).
///
/// Everything else is left exactly as it was rendered, byte for byte: a response for which
/// nothing was noted, one whose body is not the refusal this layer owns, and a request that
/// declares no role — the sentence names one, so there is nothing to state without it, and
/// the envelope the framework rendered already locates the field exactly.
fn restate(req: &RtRequest, resp: RtResponse, noted: Option<String>) -> RtResponse {
    let Some(path) = noted else {
        return resp;
    };
    let Some((block, field)) = path.split_once('.') else {
        return resp;
    };
    let Some(role) = declared_role(req) else {
        return resp;
    };
    let stated = message(&super::refusals::as_the_model_spells_it(block), &role, field);
    ::service_common::error_detail_member::with_restated_detail_member(
        resp,
        &REWORDED_CODE,
        DETAIL_MEMBER,
        DETAIL_MEMBER,
        &stated,
    )
}

/// The role `req` declared the endpoint in, as it carried it, or `None` for a request that
/// declares none or whose body is not a JSON object at all.
///
/// Read off the request's own body rather than off the built input: the input the framework
/// deserialized was refused, so it reached no handler, and this is the only place the value
/// the caller sent is still in reach.
fn declared_role(req: &RtRequest) -> Option<String> {
    let body = req.body().bytes()?;
    let document: ::serde_json::Value = ::serde_json::from_slice(body).ok()?;
    document
        .as_object()?
        .get(ENDPOINT_TYPE_MEMBER)?
        .as_str()
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` on `path`.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("wal2json".to_string()),
            sensitive: false,
        }
    }

    /// A value outside what a settings field admits is recognised at every settings block,
    /// for either operation that carries one and for every rule a VALUE can break.
    #[test]
    fn a_refused_settings_value_is_recognised_by_its_block_and_its_field() {
        let admitted = vec!["no-preference".to_string(), "pglogical".to_string()];
        for (case, operation, path, kind) in [
            (
                "a PostgreSQL plugin outside the set its field admits",
                "CreateEndpoint",
                "postgreSQLSettings.pluginName",
                ViolationKind::EnumValue(admitted.clone()),
            ),
            (
                "the same field on the modify",
                "ModifyEndpoint",
                "postgreSQLSettings.pluginName",
                ViolationKind::EnumValue(admitted.clone()),
            ),
            (
                "another engine's block",
                "CreateEndpoint",
                "mySQLSettings.targetDbType",
                ViolationKind::EnumValue(admitted.clone()),
            ),
            (
                "a field past a bound rather than outside a set",
                "CreateEndpoint",
                "s3Settings.bucketName",
                ViolationKind::MaxLength(8),
            ),
        ] {
            let found = refused_settings_member(Some(operation), &[violation(path, kind)]);
            assert_eq!(
                found.as_deref(),
                Some(path),
                "case {case:?}: expected {path:?}, got {found:?}"
            );
        }
    }

    /// Every refusal this layer does NOT word, so the envelope states those.
    #[test]
    fn a_refusal_outside_the_settings_blocks_is_left_to_the_envelope() {
        let admitted = vec!["source".to_string(), "target".to_string()];
        let rows: Vec<(&str, Option<&str>, Vec<Violation>)> = vec![
            (
                "an argument of the request itself",
                Some("CreateEndpoint"),
                vec![violation(
                    "endpointType",
                    ViolationKind::EnumValue(admitted.clone()),
                )],
            ),
            (
                "a two-segment path that is no settings block",
                Some("CreateMigrationProject"),
                vec![violation(
                    "schemaConversionApplicationAttributes.s3BucketPath",
                    ViolationKind::MaxLength(4),
                )],
            ),
            (
                "an operation that carries no settings block",
                Some("CreateReplicationConfig"),
                vec![violation(
                    "computeConfig.availabilityZone",
                    ViolationKind::MaxLength(4),
                )],
            ),
            (
                "a settings member the request left out",
                Some("CreateEndpoint"),
                vec![violation(
                    "postgreSQLSettings.pluginName",
                    ViolationKind::MissingRequiredMember,
                )],
            ),
            (
                "two broken rules at once",
                Some("CreateEndpoint"),
                vec![
                    violation(
                        "postgreSQLSettings.pluginName",
                        ViolationKind::EnumValue(admitted.clone()),
                    ),
                    violation("endpointIdentifier", ViolationKind::MissingRequiredMember),
                ],
            ),
            (
                "a member nested deeper than a settings field",
                Some("CreateEndpoint"),
                vec![violation(
                    "postgreSQLSettings.babelfishDatabaseName.inner",
                    ViolationKind::MaxLength(4),
                )],
            ),
            (
                "no operation in scope at all",
                None,
                vec![violation(
                    "postgreSQLSettings.pluginName",
                    ViolationKind::EnumValue(admitted),
                )],
            ),
        ];
        for (case, operation, violations) in rows {
            let found = refused_settings_member(operation, &violations);
            assert_eq!(
                found, None,
                "case {case:?}: expected nothing noted, got {found:?}"
            );
        }
    }

    /// The sentence itself, over the three parts the request supplies.
    #[test]
    fn the_sentence_names_the_block_the_role_and_the_field() {
        for (case, settings, role, field, expected) in [
            (
                "a source endpoint's PostgreSQL plugin",
                "PostgreSQLSettings",
                "source",
                "pluginName",
                "Invalid value provided for PostgreSQLSettings source field pluginName",
            ),
            (
                "a target endpoint's MySQL target database type",
                "MySQLSettings",
                "target",
                "targetDbType",
                "Invalid value provided for MySQLSettings target field targetDbType",
            ),
        ] {
            let stated = message(settings, role, field);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
