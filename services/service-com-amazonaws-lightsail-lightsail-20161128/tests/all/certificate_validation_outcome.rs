// SPDX-License-Identifier: CC0-1.0

//! How the validation of a requested Lightsail SSL/TLS certificate settles, and
//! what a reported certificate carries, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed.
//!
//! The rules under test:
//!
//! * Validating a certificate means putting a validation record in the DNS of
//!   every domain it covers, and Lightsail "can automatically add the CNAME
//!   records to the DNS of the domain if the DNS zone for the domain exists
//!   within your Lightsail account" (the modelled `DnsRecordCreationState`
//!   documentation). So a requested certificate settles at the outcome that
//!   walk reaches: `ISSUED`, with every validation record `SUCCESS` and no
//!   `requestFailureReason`, when this account holds the zone of every covered
//!   domain; and the TERMINAL `FAILED`, with `requestFailureReason`
//!   `ADDITIONAL_VERIFICATION_REQUIRED`, when it does not — the first covered
//!   domain whose ownership Lightsail could not establish reporting `FAILED`
//!   and the domains the walk never reached left `PENDING_VALIDATION`. Nothing
//!   of the issuance (`issuedAt`, `notBefore`, `notAfter`) is reported for a
//!   certificate no authority issued.
//! * A reported certificate carries its full `certificateDetail`, in every form
//!   `GetCertificates` is asked in.
//!
//! So the first case is a TABLE over what that walk generalises over: how many
//! domains the certificate covers, which of them the account holds the zone of
//! (all of them, the first, the last, one in the middle, none), where the
//! covered name sits relative to its zone (the zone itself, a subdomain, a
//! deeper subdomain, a leftmost `*` wildcard of either), and how many labels the
//! public suffix the zone is registered under carries.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

// The harness this test target already exposes: a sibling suite drives the
// service through the same front door rather than standing up a second one.
use crate::instance_lifecycle::Emulator;

/// The one Region the Lightsail domain API is served from, so the Region every
/// DNS zone of this suite is created through ("Domain and distribution APIs are
/// only available in the N. Virginia (us-east-1) Amazon Web Services Region").
const DOMAIN_REGION: &str = "us-east-1";

/// The `CertificateStatus` values this suite reads, from the modelled enum
/// (`smithy_query(query="shape",shape="CertificateStatus")`).
const PENDING_VALIDATION: &str = "PENDING_VALIDATION";
/// See [`PENDING_VALIDATION`].
const ISSUED: &str = "ISSUED";
/// See [`PENDING_VALIDATION`].
const FAILED: &str = "FAILED";

/// The `CertificateDomainValidationStatus` values this suite reads, from the
/// modelled enum
/// (`smithy_query(query="shape",shape="CertificateDomainValidationStatus")`).
const DOMAIN_PENDING: &str = "PENDING_VALIDATION";
/// See [`DOMAIN_PENDING`].
const DOMAIN_SUCCESS: &str = "SUCCESS";
/// See [`DOMAIN_PENDING`].
const DOMAIN_FAILED: &str = "FAILED";

/// The `RequestFailureReason` of a certificate request Lightsail could not
/// establish the ownership of the domains of: "Lightsail requires additional
/// information to process this certificate request. This can happen as a
/// fraud-protection measure" (the modelled `Certificate$requestFailureReason`
/// documentation).
const ADDITIONAL_VERIFICATION_REQUIRED: &str = "ADDITIONAL_VERIFICATION_REQUIRED";

/// How long a case waits for the validation the clock owes a certificate.
///
/// Generous on purpose: the wait is for the CONDITION — a settled status — and
/// the deadline only keeps a stuck case from hanging for ever.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long a case waits between two reads of a certificate whose validation is
/// still outstanding.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

// ---------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------

/// One certificate request, the DNS zones this account holds when it is made,
/// and the validation outcome it settles at.
struct Row {
    case: &'static str,
    /// The DNS zones of this account, each a registered domain name, created
    /// before the certificate is requested.
    zones: &'static [&'static str],
    certificate_name: &'static str,
    domain_name: &'static str,
    alternatives: &'static [&'static str],
    /// The `CertificateStatus` the validation settles at.
    status: &'static str,
    /// The `requestFailureReason` the settled certificate reports, and `None`
    /// when it reports none.
    failure_reason: Option<&'static str>,
    /// The `CertificateDomainValidationStatus` of each domain the certificate
    /// covers, in the order it covers them: its primary domain, then its
    /// alternate domains.
    validation: &'static [&'static str],
}

impl Row {
    /// Every domain this certificate covers, its primary domain first.
    fn covered_domains(&self) -> Vec<&'static str> {
        let mut covered = vec![self.domain_name];
        covered.extend_from_slice(self.alternatives);
        covered
    }
}

const ROWS: &[Row] = &[
    Row {
        case: "every covered domain sits in the one zone the account holds",
        zones: &["shop-zone.com"],
        certificate_name: "held-zone-cert",
        domain_name: "shop-zone.com",
        alternatives: &["www.shop-zone.com", "cdn.assets.shop-zone.com"],
        status: ISSUED,
        failure_reason: None,
        validation: &[DOMAIN_SUCCESS, DOMAIN_SUCCESS, DOMAIN_SUCCESS],
    },
    Row {
        case: "a wildcard beside the zone itself, under a two-label public suffix",
        zones: &["wild-zone.co.uk"],
        certificate_name: "wildcard-held-cert",
        domain_name: "wild-zone.co.uk",
        alternatives: &["*.wild-zone.co.uk", "*.deep.wild-zone.co.uk"],
        status: ISSUED,
        failure_reason: None,
        validation: &[DOMAIN_SUCCESS, DOMAIN_SUCCESS, DOMAIN_SUCCESS],
    },
    Row {
        case: "the account holds no zone at all",
        zones: &[],
        certificate_name: "no-zone-cert",
        domain_name: "orphan.example.net",
        alternatives: &[],
        status: FAILED,
        failure_reason: Some(ADDITIONAL_VERIFICATION_REQUIRED),
        validation: &[DOMAIN_FAILED],
    },
    Row {
        case: "the zone of the primary domain is the missing one",
        zones: &["second-zone.com"],
        certificate_name: "primary-unheld-cert",
        domain_name: "first-zone.com",
        alternatives: &["www.second-zone.com"],
        status: FAILED,
        failure_reason: Some(ADDITIONAL_VERIFICATION_REQUIRED),
        validation: &[DOMAIN_FAILED, DOMAIN_PENDING],
    },
    Row {
        case: "the zone of the last alternate domain is the missing one",
        zones: &["kept-zone.org"],
        certificate_name: "last-unheld-cert",
        domain_name: "kept-zone.org",
        alternatives: &["blog.kept-zone.org", "gone-zone.io"],
        status: FAILED,
        failure_reason: Some(ADDITIONAL_VERIFICATION_REQUIRED),
        validation: &[DOMAIN_SUCCESS, DOMAIN_SUCCESS, DOMAIN_FAILED],
    },
    Row {
        case: "the missing zone sits in the middle of the domains covered",
        zones: &["mid-zone.org"],
        certificate_name: "middle-unheld-cert",
        domain_name: "mid-zone.org",
        alternatives: &["a.mid-zone.org", "b.absent-zone.org", "c.mid-zone.org"],
        status: FAILED,
        failure_reason: Some(ADDITIONAL_VERIFICATION_REQUIRED),
        validation: &[
            DOMAIN_SUCCESS,
            DOMAIN_SUCCESS,
            DOMAIN_FAILED,
            DOMAIN_PENDING,
        ],
    },
    Row {
        case: "a wildcard of a held zone beside a name of an unheld one",
        zones: &["wildcard-zone.net"],
        certificate_name: "wildcard-mixed-cert",
        domain_name: "*.deep.wildcard-zone.net",
        alternatives: &["other.elsewhere-zone.net"],
        status: FAILED,
        failure_reason: Some(ADDITIONAL_VERIFICATION_REQUIRED),
        validation: &[DOMAIN_SUCCESS, DOMAIN_FAILED],
    },
];

// ---------------------------------------------------------------------------
// Driving the service
// ---------------------------------------------------------------------------

/// Create the DNS zone `name` for this account.
async fn create_zone(emulator: &Emulator, case: &str, name: &str) {
    let (status, body) = emulator
        .call_in(
            Some(DOMAIN_REGION),
            "CreateDomain",
            json!({"domainName": name}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected the DNS zone {name} to be created, got {status} {body:?}"
    );
}

/// Request the certificate of `row`, answering the `certificate` the create
/// reports.
async fn request_certificate(emulator: &Emulator, row: &Row) -> Value {
    let mut body = json!({
        "certificateName": row.certificate_name,
        "domainName": row.domain_name,
    });
    if !row.alternatives.is_empty() {
        body["subjectAlternativeNames"] = json!(row.alternatives);
    }
    let (status, answer) = emulator.call("CreateCertificate", body).await;
    assert_eq!(
        status, 200,
        "case {}: expected the certificate to be requested, got {status} {answer:?}",
        row.case
    );
    answer["certificate"].clone()
}

/// The certificate `name`, as `GetCertificates` reports it for the request
/// `body` names, or `Value::Null` when the answer reports no certificate.
async fn reported_certificate(emulator: &Emulator, case: &str, body: Value) -> Value {
    let (status, answer) = emulator.call("GetCertificates", body).await;
    assert_eq!(
        status, 200,
        "case {case}: expected the read to be served, got {status} {answer:?}"
    );
    answer["certificates"]
        .as_array()
        .and_then(|certificates| certificates.first())
        .cloned()
        .unwrap_or(Value::Null)
}

/// Read the certificate `name` until the validation the clock owes it has
/// settled — any status but `PENDING_VALIDATION` — answering its full detail.
///
/// The outcome is owed by the clock, not by the poll: it arrives without anyone
/// asking more than once, so the loop waits for the CONDITION rather than for a
/// span of time.
async fn wait_for_settled_validation(emulator: &Emulator, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = reported_certificate(
            emulator,
            case,
            json!({"certificateName": name, "includeCertificateDetails": true}),
        )
        .await;
        let detail = reported["certificateDetail"].clone();
        if detail["status"].as_str().is_some_and(|status| status != PENDING_VALIDATION) {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: expected the validation of {name} to settle, got {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

// ---------------------------------------------------------------------------
// The cases
// ---------------------------------------------------------------------------

/// RULE: a requested certificate settles at the outcome of validating the
/// domains it covers — issued when Lightsail can put the validation record in
/// the DNS of every one of them, which it can do for a domain whose zone this
/// account holds, and the terminal FAILED with
/// `ADDITIONAL_VERIFICATION_REQUIRED` at the first domain whose ownership it
/// cannot establish, leaving the domains it never reached outstanding.
#[tokio::test]
async fn a_certificate_settles_at_the_outcome_of_validating_the_domains_it_covers() {
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        for zone in row.zones {
            create_zone(&emulator, case, zone).await;
        }

        // The create's own answer, before any clock has run: nothing is
        // validated yet, so every covered domain is outstanding and no failure
        // is reported.
        let created = request_certificate(&emulator, row).await;
        let requested = created["certificateDetail"].clone();
        assert_eq!(
            requested["status"].as_str(),
            Some(PENDING_VALIDATION),
            "case {case}: expected a freshly requested certificate to be {PENDING_VALIDATION}, \
             got {requested:?}"
        );
        assert!(
            requested["requestFailureReason"].is_null(),
            "case {case}: expected no failure reason while nothing has failed, got {requested:?}"
        );
        assert_validation_records(
            case,
            "requested",
            &requested,
            &row.covered_domains(),
            &vec![DOMAIN_PENDING; row.covered_domains().len()],
        );

        // The outcome the clock owes it.
        let settled = wait_for_settled_validation(&emulator, case, row.certificate_name).await;
        assert_eq!(
            settled["status"].as_str(),
            Some(row.status),
            "case {case}: expected the validation to settle at {}, got {settled:?}",
            row.status
        );
        assert_eq!(
            settled["requestFailureReason"].as_str(),
            row.failure_reason,
            "case {case}: expected the failure reason {:?}, got {settled:?}",
            row.failure_reason
        );
        assert_validation_records(
            case,
            "settled",
            &settled,
            &row.covered_domains(),
            row.validation,
        );

        // Nothing of the issuance is reported for a certificate no authority
        // issued, and all of it for one it did.
        for member in ["issuedAt", "notBefore", "notAfter"] {
            assert_eq!(
                settled[member].as_f64().is_some(),
                row.status == ISSUED,
                "case {case}: expected {member} to be reported only by an {ISSUED} certificate, \
                 got {settled:?}"
            );
        }
    }
}

/// Every validation record of `detail` reports the domain and the status
/// `domains` and `statuses` pair up, in that order.
fn assert_validation_records(
    case: &str,
    phase: &str,
    detail: &Value,
    domains: &[&str],
    statuses: &[&str],
) {
    let records = detail["domainValidationRecords"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        records.len(),
        domains.len(),
        "case {case} ({phase}): expected one validation record per covered domain ({domains:?}), \
         got {records:?}"
    );
    for ((record, domain), status) in records.iter().zip(domains).zip(statuses) {
        assert_eq!(
            record["domainName"].as_str(),
            Some(*domain),
            "case {case} ({phase}): expected a validation record for {domain}, got {record:?}"
        );
        assert_eq!(
            record["validationStatus"].as_str(),
            Some(*status),
            "case {case} ({phase}): expected the validation of {domain} to be {status}, got \
             {record:?}"
        );
    }
}

/// RULE: a certificate `GetCertificates` reports carries its full
/// `certificateDetail`, in every form the request is made in.
#[tokio::test]
async fn a_reported_certificate_carries_its_detail_in_every_request_form() {
    let emulator = Emulator::new();
    let case = "the detail of a reported certificate";
    create_zone(&emulator, case, "detail-zone.com").await;
    let row = Row {
        case,
        zones: &[],
        certificate_name: "detail-cert",
        domain_name: "detail-zone.com",
        alternatives: &["www.detail-zone.com"],
        status: ISSUED,
        failure_reason: None,
        validation: &[DOMAIN_SUCCESS, DOMAIN_SUCCESS],
    };
    let created = request_certificate(&emulator, &row).await;
    assert!(
        created["certificateDetail"].is_object(),
        "case {case}: expected the create to answer the certificate in full, got {created:?}"
    );
    let settled = wait_for_settled_validation(&emulator, case, row.certificate_name).await;

    // Every form a client asks the listing in: the member that asks for the
    // detail set and left at its modelled default, the certificate named and
    // left unnamed, and the listing narrowed to the status the certificate
    // settled at.
    let forms: &[(&str, Value)] = &[
        ("named, details asked for", json!({"certificateName": "detail-cert", "includeCertificateDetails": true})),
        ("named, details not asked for", json!({"certificateName": "detail-cert"})),
        ("the whole listing", json!({})),
        ("the whole listing, details asked for", json!({"includeCertificateDetails": true})),
        (
            "narrowed to the settled status",
            json!({"certificateStatuses": [ISSUED], "includeCertificateDetails": true}),
        ),
        (
            "narrowed to the settled status, details not asked for",
            json!({"certificateStatuses": [ISSUED]}),
        ),
    ];

    for (form, body) in forms {
        let reported = reported_certificate(&emulator, form, body.clone()).await;
        assert_eq!(
            reported["certificateName"].as_str(),
            Some(row.certificate_name),
            "case {case} ({form}): expected the certificate to be reported, got {reported:?}"
        );
        assert_eq!(
            reported["certificateDetail"], settled,
            "case {case} ({form}): expected the same full detail the named read reports \
             ({settled:?}), got {reported:?}"
        );
    }
}
