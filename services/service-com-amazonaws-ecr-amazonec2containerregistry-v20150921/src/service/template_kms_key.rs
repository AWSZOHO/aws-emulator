// SPDX-License-Identifier: CC0-1.0

//! The KMS key a repository creation template names, refused the way ECR refuses it.
//!
//! A template's `encryptionConfiguration.kmsKey` is the one member of this service that
//! has to be a FULL key ARN: its documentation says "The full ARN of the KMS key must be
//! specified", and its `@pattern` admits that form and the empty string and nothing else
//! (`smithy_query(query="shape", shape="KmsKeyForRepositoryCreationTemplate")`). ECR reads
//! that value as an ARN in its OWN code, so every value that is not one — a key id, an
//! alias, an ARN of another service or resource, a value past the member's own maximum
//! length — is refused with the one constraint it states about ARN syntax
//! ([`ARN_SYNTAX_CONSTRAINT`]), rather than with the modelled bound the value happens to
//! break first. A caller reading that clause is told what the member has to BE, which is a
//! different remediation from "this value is too long".
//!
//! The model-driven walk cannot word it: the seam it is worded through
//! ([`Service::override_refusal`]) is per SERVICE and is handed the violations without the
//! operation, so it cannot tell this member from the repository's own `kmsKey`
//! (`EncryptionConfiguration$kmsKey`, the same path on `CreateRepository`), which takes
//! "the alias, key ID, or full ARN" and is therefore no ARN-only class at all.
//!
//! So the requirement is stated where the operation is still known and the walk has not
//! run: [`Service::override_operation`], through the one pre-dispatch layer this service's
//! own refusals share (`super::pre_dispatch_refusal`), exactly as the non-empty requirement
//! of a batch read's list is (`super::empty_batch_list`). Nothing else about the request is
//! read: a configuration naming no key, one naming a well-formed key ARN, a body that is
//! not a JSON structure and every other member reach the operation exactly as before.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::{Schema, ShapeId, ShapeType};
use serde_json::Value;
use smithy_server_runtime::ErasedServiceDefinition;

use super::pre_dispatch_refusal::PreDispatchRefusal;

/// The operations carrying `EncryptionConfigurationForRepositoryCreationTemplate` — the
/// structure whose `kmsKey` is the ARN-only class. Keyed by operation because the class is
/// the TEMPLATE's: the repository's own encryption configuration spells the member the same
/// way on the wire and is not this layer's to refuse.
const OPERATIONS_WITH_A_TEMPLATE_KEY: [&str; 2] = [
    "CreateRepositoryCreationTemplate",
    "UpdateRepositoryCreationTemplate",
];

/// The parameter such a refusal names: the path the validating walk descends to a member of
/// a structure NESTED in the request, which is how this service names every member the API
/// gives no label of its own (see [`crate::service`]).
const TEMPLATE_KEY_PARAMETER: &str = "encryptionConfiguration.kmsKey";

/// What a value that is not a full key ARN failed. Fixed text, carrying nothing of the
/// request: ECR states the syntax requirement, not the value it was handed.
const ARN_SYNTAX_CONSTRAINT: &str = "ARN syntax must be valid";

/// The form the member admits, as THE MODEL spells it
/// (`smithy_query(query="shape", shape="KmsKeyForRepositoryCreationTemplate")` gives
/// `^$|arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:[0-9]{12}:key\/[a-z0-9-]+$` with `@length(0..2048)`):
/// the empty string, which names no key at all, or a full KMS key ARN.
const TEMPLATE_KEY_FORM: &str = r"^$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:[0-9]{12}:key/[a-z0-9-]+$";

/// The member's own maximum length, from that same shape: a value past it is no key ARN of
/// this class either, so it is refused as the syntax it failed rather than as the bound.
const MAX_TEMPLATE_KEY_LENGTH: usize = 2048;

/// The error code this refusal carries: the client-input error nearly every operation of
/// this service declares, which is also what the model-driven walk's refusal answers with
/// (see [`crate::service::EmulatedService::override_refusal`]) — the request was read and a
/// value in it was refused, so the caller branches on the same code either way.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The status it carries: 400, `InvalidParameterException`'s modelled status on this
/// protocol.
const INVALID_PARAMETER_STATUS: u16 = 400;

/// Whether this layer refuses `req`: it addresses one of the template operations, and the
/// encryption configuration it carries names a key that is not a full key ARN.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    sentence(definition, req).is_some()
}

/// The clause refusing `req`, when the template operation it addresses carries a `kmsKey`
/// that is not of the member's own form.
///
/// `None` is "nothing for THIS layer to refuse": the request names another operation, or one
/// of these two with no `kmsKey`, with the empty string the member admits, or with a
/// well-formed key ARN inside the member's length.
fn sentence(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<String> {
    // On this service's protocol the routing key IS the operation name, and it is read
    // through the definition's own protocol so this layer cannot disagree with the router
    // about which operation a request addressed.
    let operation = definition.protocol().routing_key(req).ok()?;
    definition.routing_table().get(operation)?;
    if !OPERATIONS_WITH_A_TEMPLATE_KEY.contains(&operation) {
        return None;
    }
    let key = named_key(req.body().bytes().unwrap_or_default())?;
    (!is_template_key(&key)).then(|| {
        crate::state::parameter_constraint(TEMPLATE_KEY_PARAMETER, ARN_SYNTAX_CONSTRAINT)
    })
}

/// The `kmsKey` the encryption configuration in `body` names, as the request spells it.
///
/// `None` when there is no such value to judge: a body that is not a JSON object, a request
/// carrying no encryption configuration or one that is not an object, a configuration naming
/// no key, and a key that is not a string — the last of which is the codec's to refuse.
fn named_key(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<Value>(body)
        .ok()?
        .get("encryptionConfiguration")?
        .get("kmsKey")?
        .as_str()
        .map(ToString::to_string)
}

/// Whether `key` is a value this member admits: the empty string, which names no key, or a
/// full KMS key ARN within the member's own maximum length.
fn is_template_key(key: &str) -> bool {
    static FORM: ::std::sync::LazyLock<::regex::Regex> = ::std::sync::LazyLock::new(|| {
        ::regex::Regex::new(TEMPLATE_KEY_FORM).expect("the member's own form is a valid expression")
    });
    key.len() <= MAX_TEMPLATE_KEY_LENGTH && FORM.is_match(key)
}

/// The `message` member of the shape this refusal renders in.
///
/// Lowercase `message`, as this service's own modelled error shapes spell it: the refusal
/// IS this service's `InvalidParameterException`, so it carries its sentence under the
/// member a client reads that error's sentence from.
static INVALID_PARAMETER_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#InvalidParameterException$message",
        "smithy.framework",
        "message",
    ),
    ShapeType::String,
    "message",
    0,
)
.with_xml_name("Message");

/// Schema for the shape this refusal renders in.
///
/// In the `smithy.framework` namespace for the same reason as this service's other
/// pre-dispatch refusals (`super::empty_batch_list`, `super::unreadable_body`): this layer
/// runs ahead of dispatch, where no operation's generated error channel exists to carry a
/// modelled shape. The wire `__type` is [`INVALID_PARAMETER_EXCEPTION`], passed to the
/// protocol's own error serializer rather than taken from this id, so the caller still sees
/// the modelled code.
static INVALID_PARAMETER_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#InvalidParameterException",
        "smithy.framework",
        "InvalidParameterException",
    ),
    ShapeType::Structure,
    &[&INVALID_PARAMETER_MESSAGE],
);

/// The refusal this service serves for a template whose named key is not a key ARN: the
/// clause above in this service's own client-input error.
pub(super) static TEMPLATE_KMS_KEY: PreDispatchRefusal = PreDispatchRefusal {
    code: INVALID_PARAMETER_EXCEPTION,
    status: INVALID_PARAMETER_STATUS,
    schema: &INVALID_PARAMETER_SCHEMA,
    member: &INVALID_PARAMETER_MESSAGE,
    sentence,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the member admits the empty string and a full KMS key ARN within its own
    /// maximum length, and nothing else — so every other value this layer refuses.
    #[test]
    fn only_the_empty_string_and_a_full_key_arn_are_admitted() {
        let longest = format!(
            "arn:aws:kms:eu-west-1:000000000000:key/{}",
            "a".repeat(MAX_TEMPLATE_KEY_LENGTH)
        );
        // (the value, whether the member admits it)
        let rows: [(&str, bool); 14] = [
            ("", true),
            ("arn:aws:kms:eu-west-1:000000000000:key/abc-123", true),
            ("arn:aws-cn:kms:cn-north-1:000000000000:key/a", true),
            ("arn:aws-us-gov:kms:us-gov-west-1:000000000000:key/1", true),
            // A key named by its id or its alias rather than by its ARN.
            ("abc-123", false),
            ("alias/my-key", false),
            // An ARN of another service, of another resource, or of none.
            ("arn:aws:s3:::bucket/key", false),
            ("arn:aws:kms:eu-west-1:000000000000:alias/my-key", false),
            ("arn:aws:kms:eu-west-1:000000000000:key/", false),
            ("arn:aws:kms:eu-west-1:00000000000:key/abc", false),
            ("arn:aws:kms:eu-west-1:000000000000:key/ABC", false),
            ("arn:aws:kms::000000000000:key/abc", false),
            ("arn:aws:kms:eu-west-1:000000000000:key/abc extra", false),
            // Past the member's own maximum length, which is no ARN of this class either.
            (longest.as_str(), false),
        ];
        for (value, admitted) in rows {
            assert_eq!(
                is_template_key(value),
                admitted,
                "case {value:?}: expected admitted={admitted:?}, got {:?}",
                is_template_key(value)
            );
        }
    }

    /// RULE: only a `kmsKey` the encryption configuration NAMES is this layer's to judge.
    #[test]
    fn only_a_named_key_is_read_out_of_the_body() {
        // (the body, the key it names)
        let rows: [(&str, Option<&str>); 7] = [
            (r#"{"encryptionConfiguration":{"kmsKey":"abc"}}"#, Some("abc")),
            (r#"{"encryptionConfiguration":{"kmsKey":""}}"#, Some("")),
            (r#"{"encryptionConfiguration":{"encryptionType":"KMS"}}"#, None),
            (r#"{"encryptionConfiguration":null}"#, None),
            (r#"{"kmsKey":"abc"}"#, None),
            ("{}", None),
            ("[]", None),
        ];
        for (body, expected) in rows {
            let named = named_key(body.as_bytes());
            assert_eq!(
                named.as_deref(),
                expected,
                "case {body:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: the clause names the nested path of the member and states the ARN-syntax
    /// requirement, with no bound and nothing of the value in it.
    #[test]
    fn the_clause_states_the_arn_syntax_requirement() {
        let clause =
            crate::state::parameter_constraint(TEMPLATE_KEY_PARAMETER, ARN_SYNTAX_CONSTRAINT);
        assert_eq!(
            clause,
            "Invalid parameter at 'encryptionConfiguration.kmsKey' failed to satisfy \
             constraint: 'ARN syntax must be valid'",
            "the clause must state the ARN-syntax requirement, got {clause:?}"
        );
        assert!(
            !clause.contains(&MAX_TEMPLATE_KEY_LENGTH.to_string()),
            "the clause must state no bound, got {clause:?}"
        );
    }
}
