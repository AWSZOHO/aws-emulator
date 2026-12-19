// SPDX-License-Identifier: CC0-1.0

//! @op ImportCertificate
//!
//! Uploads one SSL certificate into the account: the record every later reading of it goes
//! through ([`crate::state::CertificateRecord`]) is persisted here, and the members the
//! response carries beyond the request's own are read off the MATERIAL
//! ([`crate::state::certificate_material`]) rather than chosen.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ImportCertificate`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json")
//! ```
//!
//! Uploads the specified certificate.
//!
//! ## Input
//!
//! * `CertificateIdentifier` (String) **required** — A customer-assigned name for the
//!   certificate. Identifiers must begin with a letter and must contain only ASCII letters,
//!   digits, and hyphens. They can't end with a hyphen or contain two consecutive hyphens.
//! * `CertificatePem` (SecretString) — The contents of a .pem file, which contains an X.509
//!   certificate.
//! * `CertificateWallet` (CertificateWallet) — The location of an imported Oracle Wallet
//!   certificate for use with SSL. Provide the name of a .sso file using the fileb:// prefix.
//!   You can't provide the certificate inline. Example:
//!   filebase64("${path.root}/rds-ca-2019-root.sso")
//! * `KmsKeyId` (String) — An KMS key identifier that is used to encrypt the certificate. If
//!   you don't specify a value for the KmsKeyId parameter, then DMS uses your default
//!   encryption key. KMS creates the default encryption key for your Amazon Web Services
//!   account. Your Amazon Web Services account has a different default encryption key for
//!   each Amazon Web Services Region.
//! * `Tags` (TagList) — The tags associated with the certificate.
//!
//! ## Output
//!
//! * `Certificate` (Certificate) — The certificate to be uploaded.
//!
//! ## Errors
//!
//! * `InvalidCertificateFault` (HTTP 400) — The certificate was not valid.
//! * `KMSKeyNotAccessibleFault` (HTTP 400) — DMS cannot access the KMS key.
//! * `ResourceAlreadyExistsFault` (HTTP 400) — The resource you are attempting to create
//!   already exists.
//! * `ResourceQuotaExceededFault` (HTTP 400) — The quota for this resource quota has been
//!   exceeded.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ImportCertificateError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ImportCertificateError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.databasemigrationservice#ImportCertificate")]
#[derive(Debug)]
pub enum ImportCertificateErrorModeled {
    InvalidCertificateFault(InvalidCertificateFault),
    KMSKeyNotAccessibleFault(KMSKeyNotAccessibleFault),
    ResourceAlreadyExistsFault(ResourceAlreadyExistsFault),
    ResourceQuotaExceededFault(ResourceQuotaExceededFault),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::import_certificate::ImportCertificateError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ImportCertificateError = crate::scaffolded::Scaffolded<ImportCertificateErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ImportCertificateErrorModeled> for ImportCertificateError {
    fn from(modeled: ImportCertificateErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ImportCertificate` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ImportCertificate<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ImportCertificate<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ImportCertificate<Eng>
{
    type Input = ImportCertificateInput;
    type Output = ImportCertificateOutput;
    type Error = ImportCertificateError;

    const NAME: &'static str = "ImportCertificate";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::IMPORT_CERTIFICATE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::IMPORT_CERTIFICATE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(store_unavailable());
        };

        // "Identifiers must begin with a letter and must contain only ASCII letters,
        // digits, and hyphens. They can't end with a hyphen or contain two consecutive
        // hyphens" (`ImportCertificate$CertificateIdentifier`) — the grammar this service
        // holds every identifier to, in the one place it is read.
        if let Some(refusal) = crate::state::identifier_refusal(
            "CertificateIdentifier",
            &input.certificate_identifier,
            None,
        ) {
            return Err(crate::scaffolded::Scaffolded::validation(refusal));
        }

        // The operation uploads ONE certificate, and the two members that can carry one
        // encode it differently: a PEM body or an Oracle Wallet. A member holding nothing
        // supplies no material, so each is read only as far as it carries any
        // (`crate::state::supplied_certificate_pem`), and the request supplies as many forms
        // of the material as the members that carry one. A request supplying neither asks
        // DMS to import nothing, and one supplying both asks it to import two certificates
        // under one identifier.
        let supplied_pem = crate::state::supplied_certificate_pem(input.certificate_pem);
        let supplied_wallet = crate::state::supplied_certificate_wallet(input.certificate_wallet);
        let material_forms =
            usize::from(supplied_pem.is_some()) + usize::from(supplied_wallet.is_some());
        // Which form was supplied is read BEFORE anything decodes it: a request that supplied
        // no material at all is a parameter the caller left out, not a certificate DMS could
        // not read.
        if material_forms == 0 {
            return Err(crate::scaffolded::Scaffolded::invalid_parameter_value(
                crate::state::CERTIFICATE_MATERIAL_REQUIRED_MESSAGE,
            ));
        }
        if material_forms > 1 {
            return Err(crate::scaffolded::Scaffolded::invalid_parameter_combination(
                crate::state::CERTIFICATE_MATERIAL_AMBIGUOUS_MESSAGE,
            ));
        }

        // What the certificate says about ITSELF: the window it is valid in, the algorithm
        // it was signed with and the length of its key, all read off the encoded material.
        // A `CertificatePem` that is not an X.509 certificate at all is the certificate
        // this operation models as not valid. A wallet is a key store rather than a single
        // X.509 certificate, so it answers for none of those members and the certificate
        // reports them as absent.
        let material = match &supplied_pem {
            Some(pem) => crate::state::certificate_material(pem).ok_or_else(invalid_certificate)?,
            None => crate::state::CertificateMaterial::default(),
        };

        let region = crate::state::request_region(ctx);
        let now = ::std::time::SystemTime::now();

        let mut store = state.lock();
        store.settle(now);

        // A `CertificateIdentifier` is "a customer-assigned name for the certificate" and
        // the handle `DescribeCertificates`' `certificate-id` filter selects on, so it
        // names ONE certificate of the account: a second import under an identifier the
        // account already holds is the resource conflict this operation models.
        if let Some(existing) = store
            .certificates
            .values()
            .find(|record| record.identifier == input.certificate_identifier)
        {
            return Err(ImportCertificateErrorModeled::ResourceAlreadyExistsFault(
                ResourceAlreadyExistsFault {
                    // The sentence names the identifier the CALLER sent; the ARN of the
                    // certificate already holding it travels in the modelled `resourceArn`
                    // member instead, as it does for every other resource of this service
                    // whose identifier is already taken.
                    message: Some(crate::state::certificate_identifier_in_use_message(
                        &input.certificate_identifier,
                    )),
                    resource_arn: Some(existing.arn.clone()),
                },
            )
            .into());
        }

        // The emulator keeps every certificate in memory for the life of the process and
        // this is the only operation that adds one, so the store keeps a ceiling on itself.
        if store.certificates.len() >= crate::state::MAX_CERTIFICATES {
            return Err(ImportCertificateErrorModeled::ResourceQuotaExceededFault(
                ResourceQuotaExceededFault {
                    message: Some(format!(
                        "this emulator already holds the maximum of {} certificates",
                        crate::state::MAX_CERTIFICATES
                    )),
                },
            )
            .into());
        }

        let resource_id = store.mint_resource_id(crate::state::CERTIFICATE_RESOURCE_TYPE);
        let arn = crate::state::dms_arn(
            &region,
            crate::state::CERTIFICATE_RESOURCE_TYPE,
            &resource_id,
        );
        let sequence = store.next_sequence();

        let record = crate::state::CertificateRecord {
            arn: arn.clone(),
            identifier: input.certificate_identifier,
            // The material the client brought is the material DMS serves back — the member
            // that SUPPLIED it, so a blank one is not stored as material the account holds.
            pem: supplied_pem,
            wallet: supplied_wallet,
            // "The owner of the certificate": the account this emulator mints every ARN
            // under, which is the account the import was made in.
            owner: emulator_server::emulator_account_id().to_string(),
            create_time: now,
            material,
            // "If you don't specify a value for the KmsKeyId parameter, then DMS uses your
            // default encryption key", which has "a different default encryption key for
            // each Amazon Web Services Region" — the same resolution an endpoint's key goes
            // through.
            kms_key_id: input
                .kms_key_id
                .unwrap_or_else(|| crate::state::default_kms_key_arn(&region)),
            tags: crate::state::attached_tags(input.tags),
            sequence,
        };

        // A certificate provisions nothing — the modelled shape declares no status member —
        // so it is complete from this call: there is no transient status the clock owes a
        // transition out of.
        let certificate = record.to_shape();
        store.certificates.insert(arn, record);

        Ok(ImportCertificateOutput {
            certificate: Some(certificate),
        })
    }
}

/// The certificate the operation models as not valid: a `CertificatePem` that is not a
/// PEM-encoded X.509 certificate at all, which is material DMS cannot read a certificate
/// out of.
fn invalid_certificate() -> ImportCertificateError {
    ImportCertificateErrorModeled::InvalidCertificateFault(InvalidCertificateFault {
        message: Some(crate::state::INVALID_CERTIFICATE_PEM_MESSAGE.to_string()),
    })
    .into()
}

/// This operation models no server-side or resource-state fault, and this emulator always
/// mounts the in-memory engine, so the unreachable "no store" branch travels the service's
/// generic refusal channel rather than a 501, which would claim the operation is
/// unimplemented. Every other handler of this crate answers that branch with the fault
/// closest to it that the operation DOES model (a `FailedDependencyFault` or an
/// `InvalidResourceStateFault`); this operation models neither, so the generic channel is
/// what is left.
fn store_unavailable() -> ImportCertificateError {
    crate::scaffolded::Scaffolded::validation(
        "the dms emulator is mounted on an engine that holds no state for it",
    )
}
