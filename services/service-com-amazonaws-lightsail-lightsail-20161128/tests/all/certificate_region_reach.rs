// SPDX-License-Identifier: CC0-1.0

//! Which Region's endpoint serves the Lightsail SSL/TLS certificate surface,
//! driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed. The harness is `instance_lifecycle`'s and the issuance wait is
//! `distribution_certificate_attachment`'s, so this file stands up no second
//! emulator and keeps no second copy of either; its `Authorization` header
//! carries only the credential SCOPE, which is what names the Region a request is
//! made in.
//!
//! The rule under test: EVERY Region's endpoint serves the certificate
//! operations — the modelled `CreateCertificate` documentation restricts the
//! Region only for ATTACHING a certificate to a distribution ("Only certificates
//! created in the us-east-1 Amazon Web Services Region can be attached to
//! Lightsail distributions") — so the create, the read and the delete are served
//! wherever the client is, the certificate they act on belongs to the Region it
//! was requested in, and the refusals those calls answer are the ones about the
//! request rather than about the endpoint: the service limit on how many domain
//! names one certificate may cover, and the not-found of a certificate name that
//! addresses nothing. Only the attach keeps the Region restriction.
//!
//! So every case is a TABLE over the Region a call is made in: the Region a
//! request carrying no credential scope is served in, that same Region named by a
//! scope, Regions on three continents, and one the modelled `RegionName` enum
//! does not list at all.

use serde_json::{json, Value};

use crate::disk_attachment::create_running_instance;
use crate::distribution_certificate_attachment::{
    hold_validation_zones, wait_for_issued_certificate_in,
};
use crate::instance_lifecycle::{error_code, Emulator};

/// The Region a request that carries no credential scope — or one naming a
/// Region the modelled `RegionName` enum does not list — is served in
/// (`crate::state::DEFAULT_REGION`), and the Region every Lightsail distribution
/// lives in, so the only Region a certificate can be attached to one from.
const DEFAULT_REGION: &str = "us-east-1";

/// A Region the modelled `RegionName` enum does NOT list, so a row can sit
/// outside the catalog: `ResourceLocation$regionName` targets that enum, so a
/// record a scope naming it created is located in [`DEFAULT_REGION`].
const OFF_ENUM_REGION: &str = "il-central-1";

/// Every Region a certificate call is made in here, as `(case, the credential
/// scope, the Region the record it acts on belongs to)`.
const REGIONS: &[(&str, Option<&str>, &str)] = &[
    ("no credential scope at all", None, DEFAULT_REGION),
    (
        "the default Region named by a scope",
        Some(DEFAULT_REGION),
        DEFAULT_REGION,
    ),
    ("another US Region", Some("us-west-2"), "us-west-2"),
    ("a Region in Europe", Some("eu-west-1"), "eu-west-1"),
    (
        "a Region in Asia Pacific",
        Some("ap-northeast-1"),
        "ap-northeast-1",
    ),
    (
        "a Region outside the modelled catalog",
        Some(OFF_ENUM_REGION),
        DEFAULT_REGION,
    ),
];

/// The wire error (awsJson `__type`) of a refusal of a request the model admits
/// and the service does not serve, and of a name that addresses nothing.
const INVALID_INPUT: &str = "InvalidInputException";
/// See [`INVALID_INPUT`].
const NOT_FOUND: &str = "NotFoundException";

/// The `CertificateStatus` a freshly requested certificate is in, and the
/// `CertificateDomainValidationStatus` of each of its domains, from the modelled
/// enums.
const PENDING_VALIDATION: &str = "PENDING_VALIDATION";

/// What a certificate the authority has not issued reports of its issuance: the
/// authority the request went to (`Certificate$issuerCA`), the algorithm of the
/// key pair (`Certificate$keyAlgorithm`) and the renewal eligibility
/// (`Certificate$eligibleToRenew`).
const ISSUER_CA: &str = "Amazon";
/// See [`ISSUER_CA`].
const KEY_ALGORITHM: &str = "RSA-2048";
/// See [`ISSUER_CA`].
const INELIGIBLE_TO_RENEW: &str = "INELIGIBLE";

/// The `operationType` of each half of a certificate's life, from the modelled
/// `OperationType` enum, and the `resourceType` its entries name, from the
/// modelled `ResourceType` enum.
const CREATE: &str = "CreateCertificate";
/// See [`CREATE`].
const DELETE: &str = "DeleteCertificate";
/// See [`CREATE`].
const RESOURCE_TYPE: &str = "Certificate";

/// The `Operation$status` of work the clock still owes a terminal status, and of
/// work that was done when the call returned, from the modelled `OperationStatus`
/// enum.
const STARTED: &str = "Started";
/// See [`STARTED`].
const SUCCEEDED: &str = "Succeeded";

/// The `availabilityZone` an entry about a resource the whole Region holds names:
/// every zone of it, collectively, as the certificate calls are recorded spelling
/// that token (`crate::state::CERTIFICATE_AVAILABILITY_ZONE_ALL`).
const ZONE_ALL: &str = "ALL";

/// The most alternate domains one certificate may carry, from the modelled
/// `CreateCertificate$subjectAlternativeNames` documentation ("You can specify a
/// maximum of nine alternate domains (in addition to the primary domain name)"),
/// and the most domain names it may cover altogether — that maximum plus the
/// primary domain.
const MAX_ALTERNATE_DOMAINS: usize = 9;
/// See [`MAX_ALTERNATE_DOMAINS`].
const MAX_DOMAIN_NAMES: usize = MAX_ALTERNATE_DOMAINS + 1;

/// The sentence Lightsail refuses a request covering more domain names than
/// [`MAX_DOMAIN_NAMES`] with: fixed text stating the service limit.
const DOMAIN_NAME_LIMIT_MESSAGE: &str = "A maximum of 10 domain names are allowed per certificate.";

/// The sentence `DeleteCertificate` refuses a name that addresses no certificate
/// with: fixed text around the identifier the request carried, braced.
fn requested_resource_not_found_message(name: &str) -> String {
    format!("Requested resource not found: {{{name}}}")
}

/// Ten alternate domains of `domain` — one past [`MAX_ALTERNATE_DOMAINS`], so
/// the certificate would cover eleven domain names.
fn ten_alternate_domains(domain: &str) -> Vec<String> {
    (1..=10).map(|index| format!("a{index}.{domain}")).collect()
}

/// Require that `answered` carries exactly one operation-log entry about the
/// certificate `name`, of `operation_type`, in `status`, terminal or not, located
/// in `region`.
fn assert_entry(
    case: &str,
    answered: &Value,
    name: &str,
    operation_type: &str,
    status: &str,
    terminal: bool,
    region: &str,
) {
    let entries = answered["operations"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "case {case}: expected one entry for the one certificate acted on, got {answered:?}"
    );
    let entry = &entries[0];
    for (member, want) in [
        ("operationType", operation_type),
        ("resourceType", RESOURCE_TYPE),
        ("resourceName", name),
        ("status", status),
        ("operationDetails", name),
    ] {
        assert_eq!(
            entry[member].as_str(),
            Some(want),
            "case {case}: expected {member} to be {want}, got {entry:?}"
        );
    }
    assert_eq!(
        entry["isTerminal"].as_bool(),
        Some(terminal),
        "case {case}: expected isTerminal {terminal}, got {entry:?}"
    );
    assert_eq!(
        entry["location"]["availabilityZone"].as_str(),
        Some(ZONE_ALL),
        "case {case}: expected a Region-wide entry, got {entry:?}"
    );
    assert_eq!(
        entry["location"]["regionName"].as_str(),
        Some(region),
        "case {case}: expected the entry located where the certificate is, got {entry:?}"
    );
}

// ---------------------------------------------------------------------------
// The whole surface, in every Region
// ---------------------------------------------------------------------------

/// RULE: every Region's endpoint serves the certificate surface — the listing of
/// an account holding none there, the create, the read of what the create stored
/// and the delete — and the records it acts on belong to the Region the request
/// was made in.
#[tokio::test]
async fn the_certificate_surface_is_served_in_every_region() {
    let emulator = Emulator::new();

    for (case, scope, region) in REGIONS {
        let name = format!("reach-{}", scope.unwrap_or("unsigned"));
        let domain = format!("{name}.example.com");
        let alternates = vec![format!("www.{domain}"), format!("api.{domain}")];

        // An account holding no certificate in this Region reports an empty
        // list, not a refusal.
        let (status, listed) = emulator
            .call_in(*scope, "GetCertificates", json!({}))
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the listing to be served, got {status} {listed:?}"
        );
        assert_eq!(
            listed["certificates"].as_array().map(Vec::len),
            Some(0),
            "case {case}: expected no certificate of this Region yet, got {listed:?}"
        );

        // The create.
        let (status, created) = emulator
            .call_in(
                *scope,
                CREATE,
                json!({
                    "certificateName": &name,
                    "domainName": &domain,
                    "subjectAlternativeNames": &alternates,
                    "tags": [{"key": "suite", "value": "reach"}],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected {CREATE} to be served, got {status} {created:?}"
        );
        let summary = created["certificate"].clone();
        assert_eq!(
            summary["certificateName"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the requested certificate, got {summary:?}"
        );
        assert_eq!(
            summary["domainName"].as_str(),
            Some(domain.as_str()),
            "case {case}: expected the requested domain, got {summary:?}"
        );
        assert!(
            summary["certificateArn"]
                .as_str()
                .is_some_and(|arn| arn.contains(&format!(":lightsail:{region}:"))),
            "case {case}: expected the ARN to carry the Region the certificate belongs to, got \
             {summary:?}"
        );
        assert_eq!(
            summary["tags"][0]["key"].as_str(),
            Some("suite"),
            "case {case}: expected the tags the request named, got {summary:?}"
        );
        assert_entry(
            case,
            &created,
            &name,
            CREATE,
            STARTED,
            false,
            region,
        );

        // The read of what the create stored: one validation record per domain
        // the certificate covers, and the members a certificate still being
        // validated reports.
        let (status, read) = emulator
            .call_in(
                *scope,
                "GetCertificates",
                json!({"certificateName": &name, "includeCertificateDetails": true}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the read to be served, got {status} {read:?}"
        );
        let detail = read["certificates"][0]["certificateDetail"].clone();
        assert_eq!(
            detail["name"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the detail of the certificate read, got {detail:?}"
        );
        assert_eq!(
            detail["status"].as_str(),
            Some(PENDING_VALIDATION),
            "case {case}: expected a freshly requested certificate to be {PENDING_VALIDATION}, \
             got {detail:?}"
        );
        assert_eq!(
            detail["issuerCA"].as_str(),
            Some(ISSUER_CA),
            "case {case}: expected the authority the request went to, got {detail:?}"
        );
        assert_eq!(
            detail["keyAlgorithm"].as_str(),
            Some(KEY_ALGORITHM),
            "case {case}: expected the {KEY_ALGORITHM} key pair, got {detail:?}"
        );
        assert_eq!(
            detail["eligibleToRenew"].as_str(),
            Some(INELIGIBLE_TO_RENEW),
            "case {case}: expected a certificate with no renewal due to be \
             {INELIGIBLE_TO_RENEW}, got {detail:?}"
        );
        assert_eq!(
            detail["inUseResourceCount"].as_i64(),
            Some(0),
            "case {case}: expected a certificate attached to nothing to be in use by 0 \
             resources, got {detail:?}"
        );
        assert!(
            detail["createdAt"].as_f64().is_some(),
            "case {case}: expected the instant the certificate was requested, got {detail:?}"
        );
        let records = detail["domainValidationRecords"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let covered: Vec<String> = std::iter::once(domain.clone())
            .chain(alternates.iter().cloned())
            .collect();
        assert_eq!(
            records.len(),
            covered.len(),
            "case {case}: expected one validation record per domain covered ({covered:?}), got \
             {records:?}"
        );
        for (record, want) in records.iter().zip(&covered) {
            assert_eq!(
                record["domainName"].as_str(),
                Some(want.as_str()),
                "case {case}: expected a validation record for {want}, got {record:?}"
            );
            assert_eq!(
                record["validationStatus"].as_str(),
                Some(PENDING_VALIDATION),
                "case {case}: expected the validation of {want} to still be outstanding, got \
                 {record:?}"
            );
            assert!(
                record["dnsRecordCreationState"].is_object(),
                "case {case}: expected the creation state of the validation record of {want}, \
                 got {record:?}"
            );
        }

        // The delete, in the same Region, and what it leaves behind.
        let (status, deleted) = emulator
            .call_in(*scope, DELETE, json!({"certificateName": &name}))
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected {DELETE} to be served, got {status} {deleted:?}"
        );
        assert_entry(
            case,
            &deleted,
            &name,
            DELETE,
            SUCCEEDED,
            true,
            region,
        );
        let (status, listed) = emulator
            .call_in(*scope, "GetCertificates", json!({}))
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the listing to be served after the delete, got {status} \
             {listed:?}"
        );
        assert_eq!(
            listed["certificates"].as_array().map(Vec::len),
            Some(0),
            "case {case}: expected the deleted certificate to be gone, got {listed:?}"
        );
    }
}

/// RULE: a name this account holds no certificate under is refused by the delete
/// with the not-found envelope stating that the identifier it was handed resolves
/// to nothing — in every Region, because the Region is not what is wrong with the
/// request.
#[tokio::test]
async fn deleting_an_unknown_certificate_is_refused_as_not_found_in_every_region() {
    let emulator = Emulator::new();

    for (case, scope, _) in REGIONS {
        // Names that address no certificate, differing along what the rule
        // generalises over: one nothing ever held, one differing from a held
        // name in case alone, and one carrying digits and separators.
        emulator
            .ok_at(
                None,
                *scope,
                CREATE,
                json!({"certificateName": "held-cert", "domainName": "held.example.com"}),
            )
            .await;
        for name in ["never-held-cert", "HELD-CERT", "probe_9f2c-242d"] {
            let case = format!("{case}: the name {name:?}");
            let (status, body) = emulator
                .call_in(*scope, DELETE, json!({"certificateName": name}))
                .await;
            assert_eq!(
                status, 400,
                "case {case}: expected HTTP 400, got {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                NOT_FOUND,
                "case {case}: expected the wire error {NOT_FOUND}, got {body:?}"
            );
            assert_eq!(
                body["code"].as_str(),
                Some(NOT_FOUND),
                "case {case}: expected the body code {NOT_FOUND}, got {body:?}"
            );
            assert_eq!(
                body["message"].as_str(),
                Some(requested_resource_not_found_message(name).as_str()),
                "case {case}: expected the requested-resource sentence, got {body:?}"
            );
        }
        emulator
            .ok_at(None, *scope, DELETE, json!({"certificateName": "held-cert"}))
            .await;
    }
}

/// RULE: a certificate may cover at most [`MAX_DOMAIN_NAMES`] domain names — its
/// primary domain plus the nine alternate domains the model documents — so a
/// request past that limit is refused with the sentence stating the limit, in
/// every Region, and stores nothing; a request AT the limit is served.
#[tokio::test]
async fn the_domain_name_limit_is_what_refuses_a_long_name_list_in_every_region() {
    let emulator = Emulator::new();

    for (case, scope, _) in REGIONS {
        let name = format!("limit-{}", scope.unwrap_or("unsigned"));
        let domain = format!("{name}.example.com");
        let alternates = ten_alternate_domains(&domain);
        assert_eq!(
            alternates.len() + 1,
            MAX_DOMAIN_NAMES + 1,
            "case {case}: the row must name one domain more than the limit, got {alternates:?}"
        );

        let (status, body) = emulator
            .call_in(
                *scope,
                CREATE,
                json!({
                    "certificateName": &name,
                    "domainName": &domain,
                    "subjectAlternativeNames": &alternates,
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_INPUT,
            "case {case}: expected the wire error {INVALID_INPUT}, got {body:?}"
        );
        assert_eq!(
            body["code"].as_str(),
            Some(INVALID_INPUT),
            "case {case}: expected the limit refusal to carry the exception's own name as its \
             class, got {body:?}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(DOMAIN_NAME_LIMIT_MESSAGE),
            "case {case}: expected the service limit sentence, got {body:?}"
        );

        // The refusal stored nothing: the read is served and reports no
        // certificate under that name.
        let (status, read) = emulator
            .call_in(*scope, "GetCertificates", json!({"certificateName": &name}))
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the read to be served, got {status} {read:?}"
        );
        assert_eq!(
            read["certificates"].as_array().map(Vec::len),
            Some(0),
            "case {case}: expected the refused create to store nothing, got {read:?}"
        );

        // The limit is where the refusal starts, not one short of it: the same
        // request carrying the documented maximum of alternate domains is served.
        let (status, served) = emulator
            .call_in(
                *scope,
                CREATE,
                json!({
                    "certificateName": &name,
                    "domainName": &domain,
                    "subjectAlternativeNames": &alternates[..MAX_ALTERNATE_DOMAINS],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected {MAX_DOMAIN_NAMES} domain names to be served, got {status} \
             {served:?}"
        );
        let covered = served["certificate"]["certificateDetail"]["subjectAlternativeNames"]
            .as_array()
            .map(Vec::len);
        assert_eq!(
            covered,
            Some(MAX_DOMAIN_NAMES),
            "case {case}: expected the certificate to cover the documented maximum of domain \
             names, got {served:?}"
        );
        emulator
            .ok_at(None, *scope, DELETE, json!({"certificateName": &name}))
            .await;
    }
}

// ---------------------------------------------------------------------------
// The one Region restriction that remains
// ---------------------------------------------------------------------------

/// RULE: the Region restriction belongs to the ATTACH — "Only certificates
/// created in the us-east-1 Amazon Web Services Region can be attached to
/// Lightsail distributions" — so a certificate requested through another Region's
/// endpoint is refused there, naming the Region it was created in, while one
/// requested in the distribution Region is attached.
#[tokio::test]
async fn only_a_certificate_of_the_distribution_region_can_be_attached_to_one() {
    let emulator = Emulator::new();
    create_running_instance(&emulator, "reach-origin", "us-east-1a").await;
    emulator
        .ok_at(
            None,
            Some(DEFAULT_REGION),
            "CreateDistribution",
            json!({
                "distributionName": "reach-distribution",
                "origin": {"name": "reach-origin"},
                "defaultCacheBehavior": {"behavior": "cache"},
                "bundleId": "small_1_0",
            }),
        )
        .await;

    // One certificate per Region the rule distinguishes: the distribution Region,
    // and two others.
    for region in [DEFAULT_REGION, "us-west-2", "eu-west-1"] {
        let name = format!("attach-{region}");
        let domain = format!("{name}.example.com");
        // The DNS zone of that domain, so the validation Lightsail owes the
        // certificate succeeds wherever it was requested. The zone itself lives
        // in the one Region the domain API is served from.
        hold_validation_zones(&emulator, &[domain.as_str()]).await;
        emulator
            .ok_at(
                None,
                Some(region),
                CREATE,
                json!({"certificateName": &name, "domainName": &domain}),
            )
            .await;
        // Nothing is attachable before the authority issues the certificate, so
        // the wait is what makes the Region the only thing left to refuse. The
        // read is made where the certificate was requested, because a certificate
        // belongs to that Region.
        wait_for_issued_certificate_in(&emulator, Some(region), &name).await;

        let (status, body) = emulator
            .call_in(
                Some(DEFAULT_REGION),
                "AttachCertificateToDistribution",
                json!({"distributionName": "reach-distribution", "certificateName": &name}),
            )
            .await;
        if region == DEFAULT_REGION {
            assert_eq!(
                status, 200,
                "case {region}: a certificate of the distribution Region must attach, got \
                 {status} {body:?}"
            );
            assert_eq!(
                body["operation"]["operationDetails"].as_str(),
                Some(name.as_str()),
                "case {region}: expected the entry to detail the certificate attached, got \
                 {body:?}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {region}: a certificate of another Region must be refused, got {status} \
             {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "OperationFailureException",
            "case {region}: expected the state refusal, got {body:?}"
        );
        let message = body["message"].as_str().unwrap_or("<no message>");
        assert!(
            message.contains(region) && message.contains(DEFAULT_REGION),
            "case {region}: expected the refusal to name the Region the certificate was created \
             in and the one a distribution's certificate must come from, got {message:?}"
        );
    }

    // And the distribution still serves the one certificate that could attach.
    let reported = emulator
        .ok_at(
            None,
            Some(DEFAULT_REGION),
            "GetDistributions",
            json!({"distributionName": "reach-distribution"}),
        )
        .await["distributions"][0]
        .clone();
    assert_eq!(
        reported["certificateName"].as_str(),
        Some(format!("attach-{DEFAULT_REGION}").as_str()),
        "case the distribution: expected only the certificate of its own Region, got {reported:?}"
    );
}
