// SPDX-License-Identifier: CC0-1.0

//! The data key a resource's document is encrypted under, and the cryptographic calls this
//! service makes on the customer managed key a request named while serving its caller.
//!
//! # The rule
//!
//! `kmsKeyId` is "the Amazon Resource Name (ARN) that uniquely identifies the KMS key used to
//! encrypt this workflow resource"
//! (`smithy_query(query="doc",shape="CreateWorkflowRequest",member="kmsKeyId",\
//! model_path="services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json")`),
//! and the same member on a stored resource is "the KMS key identifier used to encrypt the
//! workflow resource" (`Workflow$kmsKeyId`). So naming a key is not metadata: the document is
//! held ENCRYPTED under a data key that key generates, which means
//!
//! * the create that stores the document draws that data key from the named key
//!   ([`DATA_KEY_OPERATION`]), and
//! * the read that SERVES the document opens that data key again
//!   ([`DOCUMENT_KEY_OPERATION`]),
//!
//! each a cryptographic operation on the key, and so each decided by the authority in force
//! over that key — the key policy, the caller's identity-based policies and the grants on the
//! key — under the encryption context the call is made in. A request the key refuses is
//! therefore a request this service cannot serve, whatever the member's `@length` says about
//! the value.
//!
//! The encryption context is what confines a key to ONE resource: every call carries the ARN
//! of the resource being encrypted, under [`ENCRYPTION_CONTEXT_NAME`], so a key policy
//! conditioned on that entry admits the build version it names and refuses the next one.
//!
//! # Whose call it is
//!
//! Neither call is one the client made itself: each is made BY this service FOR the caller it
//! is serving, so it arrives at the key service in a FORWARD ACCESS SESSION
//! ([`::service_common::forward_access_sessions`]) naming this service's own path to the key
//! — the caller's principal decides it, and `kms:ViaService` answers this service's regional
//! endpoint, so a key confined to Image Builder's use of it serves these calls while refusing
//! the caller's own direct ones.
//!
//! The key service is reached the way this crate reaches every other emulated service: the
//! AWS SDK driven over the operation callback ([`::service_common::kms_key`] builds that one
//! client), so no socket is opened and nothing outside this process is reachable from it.
//!
//! # What is kept
//!
//! The data key a create draws is kept only in its WRAPPED form ([`SealedDocumentKey`]),
//! which only the key that wrapped it opens; the plaintext copy is dropped with the call it
//! was drawn for and is never stored. Serving the document takes opening that wrapped copy
//! again, so a read is served only while the key still decrypts it and the caller's authority
//! still reaches that decrypt.
//!
//! An emulator assembled WITHOUT the key service reached no key at all, so it establishes
//! nothing and refuses nothing: the resource records the key it named and keeps no wrapped
//! copy, and the read that would open one opens nothing.

use std::collections::HashMap;

use ::service_com_amazonaws_kms_trentservice::state as kms_store;

/// The member a key identifier arrives in, as the API addresses it — the parameter a refusal
/// of such a value names.
pub const KMS_KEY_ID_MEMBER: &str = "kmsKeyId";

/// This service's own ARN namespace, which is also the first node of the `kms:ViaService`
/// endpoint every call here is made through.
const SERVICE_NAMESPACE: &str = "imagebuilder";

/// The KMS operation that ENCRYPTING a resource's document performs on the key the request
/// named: the document is held under a data key that key generates.
pub const DATA_KEY_OPERATION: &str = "GenerateDataKey";

/// The KMS operation that SERVING an encrypted document performs on the key that encrypted
/// it: the wrapped data key is one only that key opens.
pub const DOCUMENT_KEY_OPERATION: &str = "Decrypt";

/// The encryption-context entry every call on a resource's key is made under: that
/// resource's own ARN, which binds the data key to the one build version it was drawn for
/// and is what a key policy conditioned on the context confines the key to.
pub const ENCRYPTION_CONTEXT_NAME: &str = "aws:imagebuilder:arn";

/// The two halves of the requirement a key that could not produce a data key failed to
/// satisfy, as the refusal's clause states it, with the key the request named between them.
///
/// RECORDED BEHAVIOUR: the operation's modelled errors do not name this refusal, and its
/// wording is the one the create of a resource under a key that refuses
/// [`DATA_KEY_OPERATION`] is answered in. Fixed text apart from the key, which is the value
/// the request's own `kmsKeyId` carried.
const UNABLE_TO_GENERATE_OPENING: &str = "Master Key ";
const UNABLE_TO_GENERATE_CLOSING: &str = " unable to generate data key";

/// The requirement a key that could not open a stored data key failed to satisfy — wholly
/// fixed text, naming neither the key nor the resource.
const UNABLE_TO_DECRYPT_REQUIREMENT: &str = "Unable to decrypt any data key";

/// Why a create naming the key `identifier` is refused when that key would not produce the
/// data key the document is encrypted under.
///
/// Stated in the SENTENCE rendering this service refuses a parameter's value in, `The value
/// supplied for parameter '<member>' is not valid. <requirement>`
/// (`::service_common::validation_message::parameter_value_mismatch`), the rendering every
/// refused value of a create of this service is stated in.
#[must_use]
pub fn unable_to_generate_data_key_message(identifier: &str) -> String {
    ::service_common::validation_message::parameter_value_mismatch(
        KMS_KEY_ID_MEMBER,
        &format!("{UNABLE_TO_GENERATE_OPENING}{identifier}{UNABLE_TO_GENERATE_CLOSING}"),
    )
}

/// Why a read that would serve an encrypted document is refused when the key that encrypted
/// it will not open the data key again.
#[must_use]
pub fn unable_to_decrypt_message() -> String {
    ::service_common::validation_message::parameter_value_mismatch(
        KMS_KEY_ID_MEMBER,
        UNABLE_TO_DECRYPT_REQUIREMENT,
    )
}

/// The customer managed key a request or a record names, or `None` where it names none at
/// all — an absent member, and a value of blanks — which is a document this service encrypts
/// with a key it owns ("If you don't specify a key, Image Builder encrypts the workflow
/// document with a KMS key that Image Builder owns") and has no cryptographic call to make
/// for.
#[must_use]
pub fn named_key(identifier: Option<&str>) -> Option<&str> {
    identifier
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// The data key ONE resource's document is encrypted under, as the record of that resource
/// keeps it: the key it was drawn from, the resource it was drawn for, and the WRAPPED copy
/// only that key opens.
#[derive(Clone)]
pub struct SealedDocumentKey {
    /// The identifier the resource named the key by, kept as given so the open resolves the
    /// same key the draw did.
    identifier: String,
    /// The ARN of the resource the data key was drawn for, which the encryption context of
    /// both legs carries.
    resource_arn: String,
    /// The Region the key lives in, which is where both legs are made.
    region: String,
    /// The data key as only its own key can open it; empty where no key service answered the
    /// create at all, which leaves nothing for a read to open.
    wrapped_data_key: Vec<u8>,
}

/// Names the key and the resource it was drawn for, never the wrapped copy: a record that is
/// printed must not print key material, however sealed.
impl std::fmt::Debug for SealedDocumentKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SealedDocumentKey")
            .field("identifier", &self.identifier)
            .field("resource_arn", &self.resource_arn)
            .finish_non_exhaustive()
    }
}

/// That the key would not perform the operation the call needed.
///
/// It carries no sentence: WHICH sentence a caller is refused with is the asking operation's
/// own ([`unable_to_generate_data_key_message`], [`unable_to_decrypt_message`]) — this
/// service states its own wording for a `kmsKeyId` it could not use rather than relaying the
/// key service's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyRefused;

/// Draw the data key the resource `resource_arn` has its document encrypted under from the
/// key `identifier` names, as the record of that resource keeps it.
///
/// `request_region` is the Region the caller's own request was signed for; a key named by an
/// ARN lives in the Region THAT ARN names, which is where both legs are made.
///
/// `Err` where the key service says the operation cannot be performed — the caller's
/// authority does not reach it, the key is in a state that performs no cryptographic
/// operation, the identifier resolves to no key — so nothing is stored for a resource whose
/// document could not be encrypted.
pub async fn seal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    identifier: &str,
    resource_arn: &str,
) -> Result<SealedDocumentKey, KeyRefused> {
    let identifier = identifier.trim();
    let region = key_region(request_region, identifier).to_string();
    let context = encryption_context(resource_arn);
    let drawn_for = SealedDocumentKey {
        identifier: identifier.to_string(),
        resource_arn: resource_arn.to_string(),
        region: region.clone(),
        wrapped_data_key: Vec::new(),
    };

    // The data key is one the caller's own authority on the key has to reach, so the key is
    // asked about THIS caller before anything is drawn under it.
    if use_is_refused(
        engine,
        ctx,
        &region,
        identifier,
        DATA_KEY_OPERATION,
        &context,
    ) {
        return Err(KeyRefused);
    }

    // Made FOR the caller, so it arrives through this service's own path to the key rather
    // than as a call of the caller's own.
    let session = forward_access_session(engine, ctx, &region);
    let Some(client) = ::service_common::kms_key::kms_client_in_session(ctx, &region, session.as_ref())
    else {
        // The key lives in no Region this emulator can address, so no call was made and
        // nothing was said about the key.
        return Ok(drawn_for);
    };
    let answer = client
        .generate_data_key()
        .key_id(identifier)
        .key_spec(::aws_sdk_kms::types::DataKeySpec::Aes256)
        .set_encryption_context(Some(context))
        .send()
        .await;
    let drawn = match answer {
        Ok(drawn) => drawn,
        Err(error) => {
            return match call_failure(&error, "a data key could not be drawn for a document") {
                // No key service answered, so nothing was said about the key: the resource
                // records the key it named and keeps no wrapped copy (see the module docs).
                CallFailure::NoKms => Ok(drawn_for),
                CallFailure::Failed => Err(KeyRefused),
            };
        }
    };
    // Only the wrapped copy is kept; the plaintext data key is dropped with this call.
    let Some(wrapped) = drawn.ciphertext_blob() else {
        return Err(KeyRefused);
    };
    Ok(SealedDocumentKey {
        wrapped_data_key: wrapped.as_ref().to_vec(),
        ..drawn_for
    })
}

/// Open the data key `sealed` keeps, which is what serving the resource's document takes.
///
/// `Err` where the key service says that decrypt cannot be performed, so the document is not
/// served: the caller's authority does not reach it, the key no longer performs a
/// cryptographic operation, or the wrapped copy is not one this key opens. A record holding
/// no wrapped copy has nothing to open (see the module docs).
///
/// A READ: it asks the key to open key material and changes nothing either service holds.
pub async fn open<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    sealed: &SealedDocumentKey,
) -> Result<(), KeyRefused> {
    if sealed.wrapped_data_key.is_empty() {
        return Ok(());
    }
    let context = encryption_context(&sealed.resource_arn);
    if use_is_refused(
        engine,
        ctx,
        &sealed.region,
        &sealed.identifier,
        DOCUMENT_KEY_OPERATION,
        &context,
    ) {
        return Err(KeyRefused);
    }
    let session = forward_access_session(engine, ctx, &sealed.region);
    let Some(client) =
        ::service_common::kms_key::kms_client_in_session(ctx, &sealed.region, session.as_ref())
    else {
        // No call was made, which says nothing about the key (see [`seal`]).
        return Ok(());
    };
    let answer = client
        .decrypt()
        .ciphertext_blob(::aws_smithy_types::Blob::new(
            sealed.wrapped_data_key.clone(),
        ))
        .set_encryption_context(Some(context))
        .send()
        .await;
    match answer {
        Ok(_) => Ok(()),
        Err(error) => match call_failure(&error, "a document's data key could not be opened") {
            // The call reached no key service, which says nothing about the key.
            CallFailure::NoKms => Ok(()),
            CallFailure::Failed => Err(KeyRefused),
        },
    }
}

/// The encryption context one call on a resource's key is made under: the one entry naming
/// the resource whose document the data key belongs to.
fn encryption_context(resource_arn: &str) -> HashMap<String, String> {
    HashMap::from([(
        ENCRYPTION_CONTEXT_NAME.to_string(),
        resource_arn.to_string(),
    )])
}

/// The Region the key `identifier` names lives in: the Region its own ARN names, because that
/// is the endpoint holding it, and the Region the request was signed for for an identifier
/// that carries none — a key id, an alias name.
fn key_region<'value>(request_region: &'value str, identifier: &'value str) -> &'value str {
    match ::service_common::arn::parse(identifier) {
        Some(arn) if !arn.region.is_empty() => arn.region,
        _ => request_region,
    }
}

/// Whether the key `identifier` names does NOT let this caller have Image Builder perform
/// `operation` on it under `context`.
///
/// The judgement is the key service's own ([`kms_store::authorization::authorize_use`]), made
/// against the key policy, the caller's identity-based policies and the grants on the key,
/// with `kms:ViaService` naming this service's path to it — so a policy that grants one
/// cryptographic action and not another decides the create of a resource and the read of its
/// document on its own.
///
/// `false`, so nothing is refused on evidence that is not there, for: an engine carrying no
/// key service; an identifier that endpoint holds no key for, which the call itself then
/// answers for; and a key AWS MANAGES, whose policy AWS manages for the service that owns it.
///
/// Taken BESIDE the call itself, which the key service authorizes again for the caller whose
/// forward access session it arrives in: this is the decision that is always made for the
/// CALLER, because a call for which no session could be opened is decided by the key service
/// as a direct call of the emulator's own credentials — the one case where the call's own
/// answer would be wider than the caller's authority.
fn use_is_refused<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
    operation: &str,
    context: &HashMap<String, String>,
) -> bool {
    let Some(keys) = kms_store::service_state(engine) else {
        return false;
    };
    // The caller is resolved before the key store is locked, because resolving it reads the
    // STS and IAM stores.
    let caller = kms_store::authorization::caller(engine, ctx);
    let store = keys.lock();
    let key = match store.resolve(region, identifier) {
        kms_store::KeyRef::Found(key) => key,
        // An identifier whose account segment names no account is refused for want of
        // permission before any key is looked up.
        kms_store::KeyRef::UnauthorizedAccount => return true,
        kms_store::KeyRef::NotFound | kms_store::KeyRef::MalformedArn => return false,
    };
    if key.key_manager != kms_store::KEY_MANAGER_CUSTOMER {
        return false;
    }
    kms_store::authorization::authorize_use(
        &caller,
        &store,
        region,
        key,
        kms_store::authorization::RequestedUse::through_service(operation, &via_service(region)),
        Some(context),
        None,
    )
    .is_err()
}

/// The value of the `kms:ViaService` condition key for a cryptographic operation Image
/// Builder performs on a caller's behalf: this service's regional endpoint name, which is what
/// a key policy confining a key to Image Builder's use of it names.
fn via_service(region: &str) -> String {
    format!("{SERVICE_NAMESPACE}.{region}.amazonaws.com")
}

/// Open the FORWARD ACCESS SESSION one cryptographic call this service makes on the caller's
/// behalf arrives in, naming this service's own path to the key ([`via_service`]).
///
/// `None` where no session could be opened (see that module), in which case the call is made
/// with the callback's own credentials and the key service decides it as a direct one — the
/// narrower answer, and the one every key that is not confined to a service's path already
/// gives.
fn forward_access_session<'ctx, Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &'ctx ::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::service_common::forward_access_sessions::InFlightSession<'ctx>> {
    ::service_common::forward_access_sessions::open(engine, ctx, &via_service(region))
}

/// Why a call on the key did not produce a result.
enum CallFailure {
    /// The request reached no key service at all: this emulator was assembled without one, so
    /// the in-process TRANSPORT refused it and nothing was said about the key.
    NoKms,
    /// The call did not do its work: the key service answered that the operation cannot be
    /// performed, or nothing could be read from its answer.
    Failed,
}

/// Which of the two [`CallFailure`]s an SDK error is.
fn call_failure<E: ::aws_sdk_kms::error::ProvideErrorMetadata + ::std::error::Error + 'static>(
    error: &::aws_sdk_kms::error::SdkError<
        E,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
    what: &'static str,
) -> CallFailure {
    let code = error.as_service_error().and_then(
        ::aws_sdk_kms::error::ProvideErrorMetadata::code,
    );
    if code.is_some_and(|code| {
        code == ::service_common::in_process_refusal::UNKNOWN_SERVICE
            || code == ::service_common::in_process_refusal::AMBIGUOUS_SERVICE
    }) {
        ::tracing::debug!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
            "no Key Management Service answered a cryptographic call on a resource's key"
        );
        return CallFailure::NoKms;
    }
    ::tracing::debug!(
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        what
    );
    CallFailure::Failed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a request that names no customer managed key has no key to call — an absent
    /// member and a value of blanks alike, since such a document is encrypted with a key this
    /// service owns.
    #[test]
    fn a_resource_naming_no_key_names_nothing_to_call() {
        for (case, value, expected) in [
            ("an absent member", None, None),
            ("the empty value", Some(""), None),
            ("a value of blanks", Some("   "), None),
            ("a key id", Some("3f2b8c1d-1111-2222-3333-444455556666"), Some("3f2b8c1d-1111-2222-3333-444455556666")),
            ("a padded identifier", Some(" alias/one "), Some("alias/one")),
        ] {
            let named = named_key(value);
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: the key lives in the Region its own ARN names, and in the Region the request was
    /// signed for when the identifier carries none. The rows differ along which form the
    /// identifier takes and which Region it carries — the forms `kmsKeyId` admits, "either the
    /// Key ARN or the Alias ARN"
    /// (`smithy_query(query="doc",shape="CreateWorkflowRequest",member="kmsKeyId")`), plus the
    /// bare id and alias name KMS resolves as well.
    #[test]
    fn a_key_is_used_in_the_region_its_own_arn_names() {
        let account = ::engine::emulator_account_id();
        let id = "3f2b8c1d-1111-2222-3333-444455556666";
        let rows: Vec<(&str, String, &str)> = vec![
            ("a bare key id", id.to_string(), "us-west-2"),
            ("an alias name", "alias/aws/imagebuilder".to_string(), "us-west-2"),
            (
                "a key ARN of the request's Region",
                format!("arn:aws:kms:us-west-2:{account}:key/{id}"),
                "us-west-2",
            ),
            (
                "a key ARN of another Region",
                format!("arn:aws:kms:ap-south-1:{account}:key/{id}"),
                "ap-south-1",
            ),
            (
                "an alias ARN of another Region",
                format!("arn:aws:kms:eu-west-1:{account}:alias/workflows"),
                "eu-west-1",
            ),
        ];
        for (case, identifier, expected) in rows {
            let region = key_region("us-west-2", &identifier);
            assert_eq!(
                region, expected,
                "case {case:?}: expected {expected:?}, got {region:?}"
            );
        }
    }

    /// RULE: every call on a resource's key is made under the one encryption-context entry
    /// naming that resource, which is what a key policy conditioned on the context confines
    /// the key to.
    #[test]
    fn each_call_names_the_resource_whose_document_it_encrypts() {
        let rows = [
            (
                "a workflow build version",
                "arn:aws:imagebuilder:us-west-2:000000000000:workflow/test/sealed/1.0.0/1",
            ),
            (
                "another build version of the same workflow",
                "arn:aws:imagebuilder:us-west-2:000000000000:workflow/test/sealed/1.0.0/2",
            ),
        ];
        for (case, resource_arn) in rows {
            let context = encryption_context(resource_arn);
            let carried = context.get(ENCRYPTION_CONTEXT_NAME).map(String::as_str);
            assert_eq!(
                carried,
                Some(resource_arn),
                "case {case:?}: expected the context entry {ENCRYPTION_CONTEXT_NAME:?} to carry \
                 {resource_arn:?}, got {carried:?}"
            );
            assert_eq!(
                context.len(),
                1,
                "case {case:?}: expected exactly one context entry, got {context:?}"
            );
        }
    }

    /// RULE: a key that could not perform the call is refused in the sentence rendering this
    /// service states a refused parameter value in, naming `kmsKeyId`; the draw states the key
    /// the request named and the open states wholly fixed text.
    #[test]
    fn the_refusals_name_the_member_whose_value_could_not_be_used() {
        let rows: Vec<(&str, String, String)> = vec![
            (
                "a key ARN",
                "arn:aws:kms:us-west-2:000000000000:key/3f2b8c1d-1111-2222-3333-444455556666"
                    .to_string(),
                "Master Key arn:aws:kms:us-west-2:000000000000:key/\
                 3f2b8c1d-1111-2222-3333-444455556666 unable to generate data key"
                    .to_string(),
            ),
            (
                "an alias ARN",
                "arn:aws:kms:us-west-2:000000000000:alias/workflows".to_string(),
                "Master Key arn:aws:kms:us-west-2:000000000000:alias/workflows unable to \
                 generate data key"
                    .to_string(),
            ),
            (
                "a bare key id",
                "3f2b8c1d-1111-2222-3333-444455556666".to_string(),
                "Master Key 3f2b8c1d-1111-2222-3333-444455556666 unable to generate data key"
                    .to_string(),
            ),
        ];
        for (case, identifier, requirement) in rows {
            let stated = unable_to_generate_data_key_message(&identifier);
            let expected =
                format!("The value supplied for parameter 'kmsKeyId' is not valid. {requirement}");
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
        let opened = unable_to_decrypt_message();
        let expected = "The value supplied for parameter 'kmsKeyId' is not valid. Unable to \
                        decrypt any data key";
        assert_eq!(
            opened, expected,
            "case \"the open\": expected {expected:?}, got {opened:?}"
        );
    }
}
