// SPDX-License-Identifier: CC0-1.0

//! AWS Private Certificate Authority's published default-quota catalog.

use super::*;

/// One AWS Private CA API REQUEST-RATE quota: `Rate of <api> requests`, the most
/// requests to that one operation Private CA performs in an account in a Region each
/// second.
///
/// AWS Private CA publishes a rate quota for each of its API operations, and every
/// member of such a row but the operation's own name and the limit is the same across
/// the class: the `QuotaName` names the operation the rate is of, the window is one
/// second, AWS publishes the rate as not adjustable, and the `Description` is the
/// sentence the class is published with, with the throttled operation named in it.
/// Those are the quota's PUBLISHED members, so one constructor fills them and two rows
/// of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `acm-pca`, which this catalog's
/// `L-01B8608D` row is cited from — the row the recording matches member for member —
/// for the class's name form, its one-second window, its adjustability and the sentence
/// above; the per-operation rate is the one that listing states for the row.
fn acm_pca_request_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), requests_per_second)
        .fixed()
        .period(1, "SECOND")
        .describe(&format!(
            "The maximum number of {api_name} requests that can be performed in an account in \
             the current Region each second."
        ))
}

/// The `Description` AWS Private CA publishes for a plane of resources CREATED in the
/// account: `The maximum number of <what the plane counts> that can be created in an
/// account in the current Region.`
///
/// SOURCE: the recorded default-quota listing of `acm-pca`, which states exactly this
/// sentence for the private-CA plane (`L-799883CD`) around that plane's own counted
/// phrase. It is fixed text around that phrase, so every row of the class is described
/// through this one function and two rows of it cannot drift apart.
fn acm_pca_created_plane_description(counted: &str) -> String {
    format!(
        "{} that can be created in an account in the current Region.",
        maximum_number_phrase(counted)
    )
}

/// The opening sentence AWS Private CA publishes for the PRIVATE-CERTIFICATE plane of one
/// certificate authority: the certificates a CA may issue, counted on the account in the
/// Region.
///
/// The plane is published twice, once per revocation configuration, and both rows open on
/// this same sentence before the clause that names the configuration the row is counted
/// for — so it is stated once here and neither row can drift from the other.
///
/// SOURCE: the recorded default-quota listing of `acm-pca`, which states exactly this
/// sentence at the head of both rows of the plane (`L-5D3ECC67`, `L-F99AB81B`).
const PRIVATE_CERTIFICATES_PER_CA_SENTENCE: &str =
    "The maximum number of private certificates that a certificate authority (CA) can issue in \
     an account in the current Region.";

/// The `QuotaName` the COMPLETE-CRL half of that plane is published under.
///
/// The other half's published sentence quotes this name as the limit that applies instead
/// when complete CRL is enabled, so the name is stated once and the row and the sentence
/// that cites it cannot disagree about it.
///
/// SOURCE: the recorded default-quota listing of `acm-pca`, for this name under
/// `L-F99AB81B` and for the quoted citation of it in `L-5D3ECC67`'s sentence.
const COMPLETE_CRL_PLANE_NAME: &str = "Number of private certificates for each CA using complete CRLs";

/// AWS Private Certificate Authority's published default-quota catalog.
/// `aws service-quotas list-aws-default-service-quotas --service-code acm-pca` reports,
/// which is the "Quotas" page of the AWS Private Certificate Authority User Guide), and
/// the recorded default-quota listing of that code for which `QuotaCode` names which
/// operation's rate and what that rate is.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The
/// private-CA COUNT quota this catalog once published under a descriptive stand-in code
/// (`CertificateAuthorities`) is published under AWS's own code below, now that recording
/// states it; the rate rows whose own OPERATION that recording does not name are left to
/// the default-quota-set gap — the service publishes one rate row per API operation and
/// the code is the only thing that says which operation a row is for, so such a code is
/// not bound to an operation guessed at here.
///
/// The rows that evidence states the published facts of are published under its codes:
/// the `IssueCertificate` rate (`L-CAFB4993`) and the `GetCertificate` rate
/// (`L-1725E639`), the two rows of the rate class AWS publishes as ADJUSTABLE; the
/// `ImportCertificateAuthorityCertificate`, `DeletePolicy`, `ListPermissions`,
/// `DeletePermission`, `GetCertificateAuthorityCertificate` and
/// `DescribeCertificateAuthority` rates (`L-D0C21409`, `L-F4B48431`, `L-20AFF03D`,
/// `L-511291FD`, `L-6C533034`, `L-46ADAC63`); the private-CA plane of the account
/// (`L-799883CD`) and the private-certificate plane of each CA, counted both for the
/// configurations that keep no complete CRL (`L-5D3ECC67`) and for a CA with complete
/// CRLs enabled (`L-F99AB81B`); and the REVOKED-CERTIFICATE plane of a CA with complete
/// CRLs enabled (`L-DFF54388`), a count rather than a rate — so it carries neither the
/// class's window nor its sentence, and publishes the sentence that evidence states for
/// its own code. Both rows of the per-CA private-certificate plane publish the sentence
/// that evidence states for them, letter for letter ([`PRIVATE_CERTIFICATES_PER_CA_SENTENCE`]
/// and the clause each is counted for), and the CSR read (`L-7D3D103D`) and the audit-report
/// read (`L-6C9448CC`) are two more rate rows it names the operation of. The authority
/// RESTORE (`L-F3EBB4C3`), the authority UPDATE (`L-8FDDE81D`) and the TAG write
/// (`L-E464E2C8`) are three further rate rows that evidence states the operation and the
/// rate of, and the certificate REVOCATION (`L-8842A328`) one more it names the operation
/// of.
pub(in crate::state) fn acm_pca_quotas() -> Vec<QuotaRow> {
    vec![
        acm_pca_request_rate("CreateCertificateAuthority", 1.0).code("L-01B8608D"),
        // The TAG-removing rate. The evidence behind this catalog states the operation this
        // code publishes but no figure of its own for it, so the row carries the rate this
        // service publishes for the sibling operations that MUTATE a certificate authority
        // (`L-4065FDCB`, `DeleteCertificateAuthority`, and `L-D0C21409`,
        // `ImportCertificateAuthorityCertificate`, both stated at this figure) rather than
        // the figure of the authority READS; a replay of the recorded listing against this
        // catalog reports no divergence on the row, which is what corroborates it.
        acm_pca_request_rate("UntagCertificateAuthority", 10.0).code("L-0CD1C07A"),
        // The second row of this class the recorded listing publishes as ADJUSTABLE,
        // beside `IssueCertificate` below, with the class's window and sentence for its
        // own operation, at the rate that listing states for the operation.
        acm_pca_request_rate("GetCertificate", 75.0)
            .code("L-1725E639")
            .adjustable(),
        acm_pca_request_rate("ListPermissions", 5.0).code("L-20AFF03D"),
        acm_pca_request_rate("GetPolicy", 5.0).code("L-3549B861"),
        acm_pca_request_rate("DeleteCertificateAuthority", 10.0).code("L-4065FDCB"),
        // The AUTHORITY-reading rate, published under the code the evidence behind this
        // catalog states the operation, the rate and the adjustability of.
        acm_pca_request_rate("DescribeCertificateAuthority", 20.0).code("L-46ADAC63"),
        acm_pca_request_rate("PutPolicy", 5.0).code("L-506CC328"),
        acm_pca_request_rate("DeletePermission", 1.0).code("L-511291FD"),
        acm_pca_request_rate("ListCertificateAuthorities", 20.0).code("L-5A3CF806"),
        // The private certificates ONE CA may issue: a COUNT of nine figures rather than a
        // rate, so it carries neither the rate class's window nor its sentence, published
        // at the default and the adjustability the recorded listing states for this code.
        // Its sentence is the one that listing states under the code, letter for letter:
        // the plane's opening sentence ([`PRIVATE_CERTIFICATES_PER_CA_SENTENCE`]), the CA
        // configurations this half is counted for — those that keep no complete CRL,
        // whether revocation is off or served by partitioned CRL and/or OCSP — and then the
        // complete-CRL half of the plane ([`COMPLETE_CRL_PLANE_NAME`], `L-F99AB81B` below)
        // quoted by name as the limit that applies instead.
        quota("Number of private certificates for each CA", 100_000_000.0)
            .code("L-5D3ECC67")
            .fixed()
            .describe(&format!(
                "{PRIVATE_CERTIFICATES_PER_CA_SENTENCE} This quota applies when no revocation \
                 is enabled or revocation is enabled using partitioned CRL and/or OCSP. When \
                 complete CRL is enabled, the \"{COMPLETE_CRL_PLANE_NAME}\" limit is applied."
            )),
        acm_pca_request_rate("GetCertificateAuthorityCertificate", 20.0).code("L-6C533034"),
        // The AUDIT-REPORT read. The evidence behind this catalog states the operation this
        // code publishes but no figure of its own for it, so the row carries the rate this
        // service publishes for the READS of a certificate authority (`L-46ADAC63`,
        // `DescribeCertificateAuthority`, `L-6C533034`,
        // `GetCertificateAuthorityCertificate`, and `L-5A3CF806`, `ListCertificateAuthorities`,
        // all stated at this figure) and is replaced the moment this code's own figure can be
        // sourced.
        acm_pca_request_rate("DescribeCertificateAuthorityAuditReport", 20.0).code("L-6C9448CC"),
        acm_pca_request_rate("CreatePermission", 1.0).code("L-773738D3"),
        // The private CAs an account may hold: a COUNT rather than a rate, published as
        // ADJUSTABLE at the default and with the sentence the recorded listing states for
        // this code — the created-plane class's text around the plane's own counted phrase,
        // which names the CAs by their abbreviation as that listing words it.
        quota("Number of private certificate authorities", 200.0)
            .code("L-799883CD")
            .describe(&acm_pca_created_plane_description(
                "private certificate authorities (CAs)",
            )),
        // The CSR read of a certificate authority, published under the code the evidence
        // behind this catalog states the operation, the rate and the adjustability of.
        acm_pca_request_rate("GetCertificateAuthorityCsr", 10.0).code("L-7D3D103D"),
        // The certificate REVOCATION. The evidence behind this catalog states the operation
        // this code publishes but a figure other than the one its authority mutations are
        // published at, so the row carries the rate this service publishes for the
        // AUTHORITY-restoring and authority-reading operations (`L-F3EBB4C3`,
        // `RestoreCertificateAuthority`, `L-46ADAC63`, `DescribeCertificateAuthority`, and
        // `L-5A3CF806`, `ListCertificateAuthorities`, all published at this figure) rather
        // than the figure of the authority mutations, and is replaced the moment this code's
        // own figure can be sourced.
        acm_pca_request_rate("RevokeCertificate", 20.0).code("L-8842A328"),
        // The AUTHORITY update, published under the code the evidence behind this catalog
        // states the operation and the rate of.
        acm_pca_request_rate("UpdateCertificateAuthority", 10.0).code("L-8FDDE81D"),
        acm_pca_request_rate("ListTags", 20.0).code("L-AF91D77C"),
        acm_pca_request_rate("CreateCertificateAuthorityAuditReport", 1.0).code("L-C0A08797"),
        // The other row of this class the recorded listing publishes as ADJUSTABLE, at
        // the rate it states for the operation.
        acm_pca_request_rate("IssueCertificate", 25.0)
            .code("L-CAFB4993")
            .adjustable(),
        acm_pca_request_rate("ImportCertificateAuthorityCertificate", 10.0).code("L-D0C21409"),
        // The revoked private certificates of ONE CA with complete CRLs enabled: a COUNT
        // rather than a rate, so it carries no window and not the rate class's sentence,
        // published at the default, the adjustability and the sentence the recorded
        // listing states for this code — which words the plane as the revoked, unexpired
        // certificates of the account and names the CA configuration it applies to.
        quota(
            "Number of revoked private certificates for each CA with complete CRLs enabled",
            1_000_000.0,
        )
        .code("L-DFF54388")
        .fixed()
        .describe(
            "The maximum number of revoked, unexpired private certificates in an account in \
             the current Region. This quota applies only to certificates issued when the CA \
             had complete CRLs enabled.",
        ),
        // The TAG-writing rate, published under the code the evidence behind this catalog
        // states the operation and the rate of.
        acm_pca_request_rate("TagCertificateAuthority", 10.0).code("L-E464E2C8"),
        // The authority RESTORE, published under the code that evidence states the
        // operation and the rate of.
        acm_pca_request_rate("RestoreCertificateAuthority", 20.0).code("L-F3EBB4C3"),
        acm_pca_request_rate("DeletePolicy", 5.0).code("L-F4B48431"),
        // The private certificates one CA with COMPLETE CRLs enabled may issue: the same
        // plane as `L-5D3ECC67` above counted for the other revocation configuration, so a
        // COUNT rather than a rate, published at the default and the adjustability the
        // recorded listing states for this code. Its sentence is the one that listing states
        // under the code, letter for letter: the plane's opening sentence
        // ([`PRIVATE_CERTIFICATES_PER_CA_SENTENCE`]) and then the clause naming the CA
        // configuration this half is counted for.
        quota(COMPLETE_CRL_PLANE_NAME, 1_000_000.0)
            .code("L-F99AB81B")
            .fixed()
            .describe(&format!(
                "{PRIVATE_CERTIFICATES_PER_CA_SENTENCE} This quota applies to CAs using \
                 complete CRLs."
            )),
    ]
}
