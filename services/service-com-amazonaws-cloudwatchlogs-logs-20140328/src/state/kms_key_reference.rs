// SPDX-License-Identifier: CC0-1.0

//! Whether the KMS key a request names is a key CloudWatch Logs could encrypt a resource's
//! data with at all: the FORM of the identifier, and what KMS answers about the key it names.
//!
//! `AssociateKmsKey` states the gate and the error class it answers with: "If you attempt to
//! associate a KMS key with a log group but the KMS key does not exist or the KMS key is
//! disabled, you receive an InvalidParameterException error", and `CreateLogGroup` states the
//! same for the key a group is created under. It also states what the member may carry — "The
//! Amazon Resource Name (ARN) of the KMS key to use when encrypting log data" — so the
//! identifier is an ARN that ADDRESSES a key: the key's own ARN, or the ARN of an ALIAS of it,
//! which is a name KMS resolves to one key ([`names_a_key`]). A value that is no such ARN —
//! a bare key id, a bare `alias/<name>` path, another vendor's ARN — names no key this member
//! takes, and the two conditions the gate refuses beyond that are the two that sentence names:
//! there is no such key ([`KEY_NOT_FOUND_MESSAGE`]), or KMS reports it in a state it cannot be
//! used in ([`KEY_DISABLED_MESSAGE`]).
//!
//! Which key an ALIAS ARN addresses is KMS's answer rather than a reading taken here, so it is
//! resolved through KMS before the key is judged, and the identifier the request supplied is
//! what the association records — an alias is the stable handle a caller chose, and re-pointing
//! it is what makes the key behind it change.
//!
//! WHICH cryptography the key performs is a third condition, and it is the key's own kind
//! rather than its state: "CloudWatch Logs supports only symmetric KMS keys. Do not associate
//! an asymmetric KMS key with your log group or query results" (`AssociateKmsKey`), because
//! log data is sealed under a data key the service asks the CMK to wrap, which only a symmetric
//! encryption key does. A key KMS reports as performing anything else is refused with
//! [`INVALID_KEY_USAGE_MESSAGE`].
//!
//! Some operations do not READ that question off the key's metadata but PUT it to KMS as the
//! very call the encryption needs — asking for the data key the resource's content would be
//! sealed under — and answer what KMS refuses that call with
//! ([`data_key_refusal_for`]): the key's kind, its state and an identifier KMS holds no key for
//! are then one answer, stated by KMS, and it is relayed inside this service's own clause
//! ([`failed_to_validate_message`]) rather than reworded here. An answer that is not KMS judging
//! the key — no KMS to call, a call it does not serve, an authorization refusal, which is the
//! separate question below — relays nothing.
//!
//! A key is resolved through the endpoint the request reached, and a KMS key ARN addresses one
//! key in one Region, so a key ARN naming another Region names no key findable here
//! ([`names_another_region`]) — it is the first condition, decided from the identifier alone,
//! before anything is asked of KMS.
//!
//! This is a different question from the one [`super::kms_key_grant`] asks: that one is about
//! the key's own key POLICY — whether the key may be used for THIS resource — and it can only
//! be asked of a key KMS reports. This module asks whether there is such a key.
//!
//! KMS is reached the way the framework documents a handler reaching another emulated service
//! ([`smithy_server_runtime::OperationContext::callback`]): an AWS SDK client over the
//! in-process callback's HTTP client and credentials, so nothing here opens a socket or leaves
//! the host, and the only caller-supplied value that reaches the client's authority is the
//! signing Region, narrowed first ([`service_common::arn::region_label`]).
//!
//! An answer that is not KMS reporting on the key — an emulator with no KMS mounted beside
//! this service, a fault on KMS's side — establishes NOTHING about it, so it refuses nothing:
//! a refusal has to be grounded in what KMS answered.

use super::callback_client::callback_client;

/// The ARN vendor of a KMS key.
const KMS_VENDOR: &str = "kms";

/// The ARN resource type of a KEY, which is what tells a key's ARN from an ALIAS's.
const KEY_RESOURCE_TYPE: &str = "key/";

/// The ARN resource type of an ALIAS: a re-targetable name KMS resolves to one key, so an ARN
/// carrying it addresses whichever key the alias targets at the time it is read.
const ALIAS_RESOURCE_TYPE: &str = "alias/";

/// The error codes KMS answers for an identifier it reports no key for: one it holds no key
/// under, and one it cannot read as a key identifier at all. Either is KMS stating that there
/// is no such key, which is the condition this gate refuses.
const NO_SUCH_KEY_CODES: [&str; 2] = ["NotFoundException", "InvalidArnException"];

/// Whether the key ARN `value` names a Region OTHER than `region`, the Region the key is being
/// resolved in.
///
/// A KMS key is a regional resource — its ARN "addresses one key in one Region" — and a
/// `kmsKeyId` is resolved through the endpoint this request reached, so a key ARN carrying
/// another Region's label names no key that can be found here, whatever KMS holds in that
/// other Region.
///
/// Only a Region LABEL is read as naming a Region ([`::service_common::arn::region_of`]): an
/// ARN whose Region field is empty or is not a label names no Region to compare, so it is left
/// to KMS to report on rather than refused here.
#[must_use]
pub fn names_another_region(value: &str, region: &str) -> bool {
    let resolved_in = ::service_common::arn::region_label(region).unwrap_or(super::DEFAULT_REGION);
    ::service_common::arn::region_of(value, KMS_VENDOR)
        .is_some_and(|named| named != resolved_in)
}

/// Whether `value` is the ARN of a KMS KEY, the one ARN that addresses a key directly rather
/// than through a name for it.
#[must_use]
pub fn is_key_arn(value: &str) -> bool {
    names_kms_resource(value, KEY_RESOURCE_TYPE)
}

/// Whether `value` is the ARN of a KMS ALIAS — an ARN that addresses the key the alias targets.
///
/// Which key that is, is KMS's answer ([`resolved_key_identifier`]) rather than a reading taken
/// here, so only the form is judged.
#[must_use]
pub fn is_alias_arn(value: &str) -> bool {
    names_kms_resource(value, ALIAS_RESOURCE_TYPE)
}

/// Whether `value` is an ARN that ADDRESSES a KMS key — the key's own ARN, or the ARN of an
/// alias of it — which is the form `kmsKeyId` documents ("The Amazon Resource Name (ARN) of the
/// KMS key to use when encrypting log data").
#[must_use]
pub fn names_a_key(value: &str) -> bool {
    is_key_arn(value) || is_alias_arn(value)
}

/// Whether `value` is a KMS ARN whose resource is `resource_type` followed by a non-empty id:
/// an ARN carrying the type and nothing after it names no resource of that type.
///
/// The partition, Region and account are not matched: a key's ARN is one whichever of those it
/// names, and which key it is, is KMS's answer rather than a reading taken here.
fn names_kms_resource(value: &str, resource_type: &str) -> bool {
    super::arn_service_and_resource(value).is_some_and(|(service, resource)| {
        service == KMS_VENDOR
            && resource
                .strip_prefix(resource_type)
                .is_some_and(|id| !id.is_empty())
    })
}

/// The identifier KMS reads as naming the KEY itself: an ALIAS ARN resolved to the ARN of the
/// key KMS targets it at, and every other identifier unchanged.
///
/// An alias KMS resolves to no key is left as it was, because it names no key either way — the
/// answer about the key is then the one KMS gives for the identifier as supplied
/// ([`usability`]). This is what lets a gate that can only be asked about a KEY — the key's own
/// key policy ([`super::kms_key_grant`]) — be asked about the key an alias stands for.
pub async fn resolved_key_identifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_id: &str,
) -> String {
    if !is_alias_arn(kms_key_id) {
        return kms_key_id.to_string();
    }
    described_key(ctx, region, kms_key_id)
        .await
        .and_then(|metadata| metadata.arn().map(str::to_string))
        .unwrap_or_else(|| kms_key_id.to_string())
}

/// The refusal CloudWatch Logs answers for a `kmsKeyId` that names no key it can find: a value
/// that is no ARN addressing a key at all ([`names_a_key`]), a KMS ARN of another Region
/// ([`names_another_region`]), and a well-formed key or alias ARN of this Region KMS resolves to
/// no key. Fixed text for the class, carrying nothing of the request.
pub const KEY_NOT_FOUND_MESSAGE: &str = "The specified KMS Key Id could not be found.";

/// The refusal it answers for a key KMS does report, in a state it cannot encrypt with: "if you
/// attempt to associate a KMS key with a log group but [...] the KMS key is disabled, you
/// receive an InvalidParameterException error". A key is in that state exactly when KMS reports
/// it as not enabled — "specifies whether the KMS key is enabled. When KeyState is Enabled this
/// value is true, otherwise it is false" (`KeyMetadata$Enabled`).
pub const KEY_DISABLED_MESSAGE: &str = "The specified KMS key is marked as disabled.";

/// The refusal it answers for a key KMS reports that is not a symmetric ENCRYPTION key — one
/// whose key usage is anything but encryption and decryption, and one whose key spec is a key
/// pair or a MAC key rather than a symmetric encryption key. Fixed text for the class, carrying
/// nothing of the request: it states the one usage CloudWatch Logs can seal log data under.
pub const INVALID_KEY_USAGE_MESSAGE: &str =
    "Invalid key usage specified, only encrypt/decrypt are supported.";

/// What KMS answers about the key a `kmsKeyId` names, as the two conditions
/// `AssociateKmsKey` states are told apart from each other and from the FORM of the
/// identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyUsability {
    /// The value is no ARN addressing a key, so it names no key this member takes: nothing was
    /// asked of KMS, because there is nothing to ask about.
    NotAKeyReference,
    /// The value is a KMS ARN naming another Region than the one the key is resolved in, so
    /// no key it could name is findable here ([`names_another_region`]): nothing was asked of
    /// KMS, because this endpoint serves no key of that Region.
    OutOfRegion,
    /// KMS reports no key under the ARN: it holds none, or it cannot read the ARN as a key's.
    NoSuchKey,
    /// KMS reports the key in a state it cannot encrypt in.
    Disabled,
    /// KMS reports the key as performing some other cryptography than symmetric encryption, so
    /// it can never wrap a data key for this service's log data.
    NotEncryptDecrypt,
    /// KMS reports the key as usable — or did not report on it at all, which establishes
    /// nothing (see the module docs).
    NotRefused,
}

/// What KMS answers about the key `kms_key_id` names.
///
/// The caller decides how each answer is refused, because the operations differ: a key
/// CloudWatch Logs cannot use for the resource it was asked to encrypt is an authorization
/// refusal naming that resource on the association path, while the identifier's own form is a
/// bad parameter wherever it is named.
pub async fn usability(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_id: &str,
) -> KeyUsability {
    // Only an ARN that addresses a key names a key here, so no other identifier form is even
    // taken to KMS: it names no key this member accepts.
    if !names_a_key(kms_key_id) {
        return KeyUsability::NotAKeyReference;
    }
    // A key of another Region is not a key this endpoint can resolve at all, so it is told apart
    // from what KMS answers about the keys it does serve.
    if names_another_region(kms_key_id, region) {
        return KeyUsability::OutOfRegion;
    }
    match key_report(ctx, region, kms_key_id).await {
        KeyReport::Metadata(metadata) => {
            if !is_enabled(&metadata) {
                return KeyUsability::Disabled;
            }
            if states_another_cryptography(&metadata) {
                return KeyUsability::NotEncryptDecrypt;
            }
            KeyUsability::NotRefused
        }
        KeyReport::NoSuchKey => KeyUsability::NoSuchKey,
        KeyReport::Unstated => KeyUsability::NotRefused,
    }
}

/// What KMS answered when asked about the key an identifier addresses.
enum KeyReport {
    /// KMS reported the key, with the metadata it holds for it. Boxed: the metadata dwarfs
    /// every other answer, which carries nothing at all.
    Metadata(Box<::aws_sdk_kms::types::KeyMetadata>),
    /// KMS reported no key for the identifier: it holds none, or it cannot read the identifier
    /// as naming one.
    NoSuchKey,
    /// KMS reported nothing about the key, which establishes NOTHING (see the module docs).
    Unstated,
}

/// The metadata KMS holds for the key `kms_key_id` addresses, or `None` for every answer that
/// is not KMS reporting a key — which establishes nothing about it.
async fn described_key(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_id: &str,
) -> Option<::aws_sdk_kms::types::KeyMetadata> {
    match key_report(ctx, region, kms_key_id).await {
        KeyReport::Metadata(metadata) => Some(*metadata),
        KeyReport::NoSuchKey | KeyReport::Unstated => None,
    }
}

/// What KMS answers when asked about the key `kms_key_id` addresses, asked once for every gate
/// that needs it so the identifier is read the one way.
async fn key_report(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_id: &str,
) -> KeyReport {
    let narrowed = ::service_common::arn::region_label(region).unwrap_or(super::DEFAULT_REGION);
    let client = callback_client!(aws_sdk_kms, ctx.callback(), "kms", narrowed);
    match client.describe_key().key_id(kms_key_id).send().await {
        // An answer carrying no metadata states nothing about the key.
        Ok(answer) => answer.key_metadata().cloned().map_or(
            KeyReport::Unstated,
            |metadata| KeyReport::Metadata(Box::new(metadata)),
        ),
        Err(error) => {
            let code = ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error);
            if code.is_some_and(|code| NO_SUCH_KEY_CODES.contains(&code)) {
                return KeyReport::NoSuchKey;
            }
            // Not KMS reporting on the key, so nothing is established about it and nothing is
            // refused. Worth a debug line, because a deployment with no KMS to ask is one
            // where this gate does not run; the caller's own value is rendered in its escaped
            // `Debug` form, so a key identifier carrying a newline cannot forge a log line.
            ::tracing::debug!(
                kms_key = ?kms_key_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "KMS did not report on the key this request names, so the key is not judged"
            );
            KeyReport::Unstated
        }
    }
}

/// `Some(message)` when the `kmsKeyId` a request names is not a key this service could encrypt
/// with — it names no key KMS can find ([`KEY_NOT_FOUND_MESSAGE`]), or KMS reports the key in a
/// state it cannot be used in ([`KEY_DISABLED_MESSAGE`]) — and `None` when it is usable, or when
/// KMS did not report on it at all, which establishes nothing (see the module docs).
///
/// This is the answer for an operation that states ONE error class for both conditions: "If you
/// attempt to associate a KMS key with the log group but the KMS key does not exist or the KMS
/// key is disabled, you receive an InvalidParameterException error" (`CreateLogGroup`).
pub async fn refusal_for(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_id: &str,
) -> Option<String> {
    match usability(ctx, region, kms_key_id).await {
        KeyUsability::NotAKeyReference | KeyUsability::OutOfRegion | KeyUsability::NoSuchKey => {
            Some(KEY_NOT_FOUND_MESSAGE.to_string())
        }
        KeyUsability::Disabled => Some(KEY_DISABLED_MESSAGE.to_string()),
        KeyUsability::NotEncryptDecrypt => Some(INVALID_KEY_USAGE_MESSAGE.to_string()),
        KeyUsability::NotRefused => None,
    }
}

/// The clause a relayed KMS validation failure is introduced by: what CloudWatch Logs could
/// not do — validate the key the request named — and the key it names, so the caller sees which
/// identifier the rest of the sentence is about.
const FAILED_TO_VALIDATE_PREFIX: &str = "Failed to validate KMS key";

/// The codes that are the in-process TRANSPORT's own refusal rather than an answer from KMS:
/// this emulator holds no KMS at the endpoint that was called, or more than one of its services
/// claims it. Either way the call reached no KMS, so it says nothing about the key.
const TRANSPORT_REFUSALS: [&str; 2] = ["UnknownService", "AmbiguousService"];

/// The codes an answer that is not KMS judging the KEY carries: a data-key call no KMS of this
/// emulator serves, and the two authorization classes — whether the caller may USE the key is
/// the question [`super::kms_key_grant`] asks, and the operations answer it in their own words,
/// so an authorization refusal of this call is not relayed as something wrong with the key.
const UNSTATED_CODES: [&str; 3] = [
    "NotImplemented",
    "AccessDeniedException",
    "NotAuthorizedException",
];

/// The length of the data key asked for, the one every AWS service seals data under: a 256-bit
/// AES key (`smithy_query(query="shape",shape="DataKeySpec")`). Which length is asked for does
/// not change whether the key can wrap one, which is the question being put.
const VALIDATION_DATA_KEY_SPEC: ::aws_sdk_kms::types::DataKeySpec =
    ::aws_sdk_kms::types::DataKeySpec::Aes256;

/// `Some(message)` when KMS refuses to generate a data key under the key `kms_key_id` names, as
/// the refusal to answer the caller with; `None` when it generates one, and for every answer
/// that is not KMS judging the key ([`UNSTATED_CODES`], [`TRANSPORT_REFUSALS`], a fault that
/// reached no answer), which establishes nothing (see the module docs).
///
/// This is how a resource whose data is sealed under a data key the named CMK wraps validates
/// that key: the question is not read off the key's metadata but PUT to KMS as the very
/// operation the encryption needs, so whatever KMS refuses it for — the key's kind, its state,
/// an identifier it holds no key for — is one answer, and the sentence KMS stated is relayed
/// inside this service's own clause ([`failed_to_validate_message`]) rather than reworded here.
pub async fn data_key_refusal_for(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_id: &str,
) -> Option<String> {
    let narrowed = ::service_common::arn::region_label(region).unwrap_or(super::DEFAULT_REGION);
    let client = callback_client!(aws_sdk_kms, ctx.callback(), "kms", narrowed);
    let error = client
        .generate_data_key()
        .key_id(kms_key_id)
        .key_spec(VALIDATION_DATA_KEY_SPEC)
        .send()
        .await
        .err()?;
    let stated = stated_refusal(&error)?;
    Some(failed_to_validate_message(kms_key_id, &stated))
}

/// The sentence a relayed KMS validation failure is answered as: the clause naming what could
/// not be validated and the key it is about, then the refusal KMS itself stated.
///
/// AWS's own relay ends in the identifier of the KMS answer it wraps, which belongs to that one
/// call rather than to the class of failure, so nothing of the kind is appended here.
#[must_use]
pub fn failed_to_validate_message(kms_key_id: &str, stated: &str) -> String {
    format!("{FAILED_TO_VALIDATE_PREFIX} '{kms_key_id}': {stated}")
}

/// The sentence KMS stated about the key in refusing the data-key call, or `None` when the
/// answer is not KMS judging the key at all — so a refusal is only ever relayed on an answer
/// KMS gave about it.
fn stated_refusal(
    error: &::aws_smithy_runtime_api::client::result::SdkError<
        ::aws_sdk_kms::operation::generate_data_key::GenerateDataKeyError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> Option<String> {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let code = ProvideErrorMetadata::code(error)?;
    if TRANSPORT_REFUSALS.contains(&code) || UNSTATED_CODES.contains(&code) {
        ::tracing::debug!(
            code,
            "the KMS data-key call said nothing about the key this request names, so the key is \
             not judged"
        );
        return None;
    }
    ProvideErrorMetadata::message(error)
        .filter(|message| !message.is_empty())
        .map(str::to_string)
}

/// Whether the key KMS reported is ENABLED, the one state its data keys can be used in: every
/// other state — disabled, pending deletion, pending import — is a key that cannot encrypt
/// (`KeyMetadata$Enabled`, quoted on [`KEY_DISABLED_MESSAGE`]).
fn is_enabled(metadata: &::aws_sdk_kms::types::KeyMetadata) -> bool {
    matches!(
        metadata.key_state(),
        Some(::aws_sdk_kms::types::KeyState::Enabled)
    )
}

/// Whether the key KMS reported performs some OTHER cryptography than symmetric encryption:
/// a usage other than encryption and decryption, or a key spec other than the symmetric
/// encryption one — an asymmetric key pair (whose public half encrypts outside KMS) or a MAC
/// key. Only such a key is refused ([`INVALID_KEY_USAGE_MESSAGE`]); a document that states
/// neither member states nothing about the key, so it refuses nothing.
fn states_another_cryptography(metadata: &::aws_sdk_kms::types::KeyMetadata) -> bool {
    metadata
        .key_usage()
        .is_some_and(|usage| usage != &::aws_sdk_kms::types::KeyUsageType::EncryptDecrypt)
        || metadata
            .key_spec()
            .is_some_and(|spec| spec != &::aws_sdk_kms::types::KeySpec::SymmetricDefault)
}

#[cfg(test)]
mod tests {
    use super::{is_alias_arn, is_key_arn, names_a_key, names_another_region};

    /// RULE: a key ARN resolves only in the Region it names, so one naming another Region than
    /// the request's names no key findable there; an ARN that names no Region label at all
    /// names no Region to disagree with.
    #[test]
    fn a_key_arn_resolves_only_in_the_region_it_names() {
        const REGION: &str = "eu-west-2";
        for (case, value, expected) in [
            (
                "a key ARN of the request's own Region",
                "arn:aws:kms:eu-west-2:000000000000:key/4b2f1a60",
                false,
            ),
            (
                "a key ARN of another Region",
                "arn:aws:kms:us-east-1:000000000000:key/4b2f1a60",
                true,
            ),
            (
                "a key ARN of another Region of another partition",
                "arn:aws-us-gov:kms:us-gov-west-1:000000000000:key/4b2f1a60",
                true,
            ),
            (
                "an alias ARN of the request's own Region",
                "arn:aws:kms:eu-west-2:000000000000:alias/log-data",
                false,
            ),
            (
                "an alias ARN of another Region",
                "arn:aws:kms:us-east-1:000000000000:alias/log-data",
                true,
            ),
            (
                "a key ARN whose Region field is empty",
                "arn:aws:kms::000000000000:key/4b2f1a60",
                false,
            ),
            (
                "a key ARN whose Region field is no Region label",
                "arn:aws:kms:EU-WEST-2:000000000000:key/4b2f1a60",
                false,
            ),
            (
                "an ARN of another vendor in another Region",
                "arn:aws:logs:us-east-1:000000000000:log-group:g",
                false,
            ),
            ("a value that is no ARN", "not-an-arn", false),
        ] {
            let actual = names_another_region(value, REGION);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected names_another_region({value:?}, {REGION:?}) == \
                 {expected}, got {actual}"
            );
        }
    }

    /// RULE: `kmsKeyId` takes an ARN that ADDRESSES a KMS key — the key's own ARN, or the ARN
    /// of an alias of it — and nothing else: not a bare identifier, not a bare `alias/<name>`
    /// path, not another vendor's ARN, not an ARN naming no resource.
    ///
    /// The columns are the three readings taken of the form: whether it is a key's own ARN,
    /// whether it is an alias's, and whether it addresses a key at all.
    #[test]
    fn an_arn_addressing_a_key_names_a_key() {
        for (case, value, expected_key_arn, expected_alias_arn) in [
            (
                "a key ARN",
                "arn:aws:kms:eu-west-2:000000000000:key/4b2f1a60-1f2a-4f26-8a3a-1f4d9f0b61c2",
                true,
                false,
            ),
            (
                "a key ARN in another partition",
                "arn:aws-us-gov:kms:us-gov-west-1:000000000000:key/abc",
                true,
                false,
            ),
            (
                "an alias ARN",
                "arn:aws:kms:eu-west-2:000000000000:alias/log-data",
                false,
                true,
            ),
            (
                "an alias ARN in another partition",
                "arn:aws-us-gov:kms:us-gov-west-1:000000000000:alias/log-data",
                false,
                true,
            ),
            (
                "an alias ARN whose name carries slashes",
                "arn:aws:kms:eu-west-2:000000000000:alias/team/log-data",
                false,
                true,
            ),
            ("an alias name", "alias/log-data", false, false),
            (
                "a bare key id",
                "4b2f1a60-1f2a-4f26-8a3a-1f4d9f0b61c2",
                false,
                false,
            ),
            ("a value that is no ARN", "not-an-arn", false, false),
            (
                "another vendor's ARN",
                "arn:aws:logs:eu-west-2:000000000000:log-group:g",
                false,
                false,
            ),
            (
                "a key ARN naming no key",
                "arn:aws:kms:eu-west-2:000000000000:key/",
                false,
                false,
            ),
            (
                "an alias ARN naming no alias",
                "arn:aws:kms:eu-west-2:000000000000:alias/",
                false,
                false,
            ),
            ("the empty value", "", false, false),
        ] {
            let actual = is_key_arn(value);
            assert_eq!(
                actual, expected_key_arn,
                "case {case:?}: expected is_key_arn({value:?}) == {expected_key_arn}, got \
                 {actual}"
            );
            let actual = is_alias_arn(value);
            assert_eq!(
                actual, expected_alias_arn,
                "case {case:?}: expected is_alias_arn({value:?}) == {expected_alias_arn}, got \
                 {actual}"
            );
            let expected = expected_key_arn || expected_alias_arn;
            let actual = names_a_key(value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected names_a_key({value:?}) == {expected}, got {actual}"
            );
        }
    }
}
