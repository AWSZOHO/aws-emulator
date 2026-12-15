// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the INTEGRATION reads of a domain: what `GetIntegration` reports
//! beside the stored record, and which absent resource the read and the delete blame.
//!
//! The rules under test:
//!
//! 1. A `GetIntegration` 200 reports a top-level `Stats` object carrying
//!    `PendingIngestionObjectCount` — the objects the domain this integration ingests into
//!    has been handed to ingest and has not ingested yet — on every read, as a number, 0
//!    when nothing is waiting. The counter is the domain's own ingestion backlog, so a read
//!    of an integration and a read of its domain agree about how much is waiting, and it
//!    follows that backlog rather than standing still.
//! 2. An operation addressing one integration of a domain resolves the DOMAIN first: a
//!    request naming a domain that was never created is refused 404
//!    `ResourceNotFoundException` for that domain, and the refusal that names the source
//!    belongs only to the case where the domain resolved — worded by the read as the `Uri`
//!    and `DomainName` it was given, and by the delete as its own fixed sentence.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`, the upload-job helpers the ones in
//! `tests/all/upload_job_processing.rs`, and the domain-level `Stats` reader the one in
//! `tests/all/domain_stats.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::domain_stats::stats;
use crate::upload_job_processing::{create_job, field, start_job, upload_file};

/// `DefaultExpirationDays` for the domains these cases create: inside the modelled 1..1098
/// range and neither bound, which the domain's own suites cover.
const EXPIRATION_DAYS: u32 = 90;

/// The error the service refuses an absent domain or integration with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// `PutIntegration`, asserting it attached the source.
async fn put_integration(emulator: &Emulator, domain: &str, uri: &str, object_type: &str) {
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/integrations"),
            Some(json!({ "Uri": uri, "ObjectTypeName": object_type })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {uri:?}: expected PutIntegration 200, got {status} {body:?}"
    );
}

/// `GetIntegration`: `POST /domains/{DomainName}/integrations`.
async fn get_integration(emulator: &Emulator, domain: &str, uri: &str) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/integrations"),
            json!({ "Uri": uri }),
        )
        .await
}

/// `DeleteIntegration`: `POST /domains/{DomainName}/integrations/delete`.
async fn delete_integration(emulator: &Emulator, domain: &str, uri: &str) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/integrations/delete"),
            json!({ "Uri": uri }),
        )
        .await
}

/// `Stats.PendingIngestionObjectCount` as a read of one integration reports it, asserting
/// the read succeeded and that the counter is reported as a number.
async fn reported_backlog(emulator: &Emulator, case: &str, domain: &str, uri: &str) -> i64 {
    let (status, body) = get_integration(emulator, domain, uri).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetIntegration 200, got {status} {body:?}"
    );
    body.pointer("/Stats/PendingIngestionObjectCount")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected Stats.PendingIngestionObjectCount, got {body:?}")
        })
}

/// One upload job of this domain, mapping a single column — the way profile data is handed
/// to a domain to be ingested.
async fn job(emulator: &Emulator, domain: &str, display_name: &str) -> String {
    create_job(
        emulator,
        domain,
        json!({
            "DisplayName": display_name,
            "Fields": { "email": field("email", "EMAIL_ADDRESS", "_profile.EmailAddress") },
            "UniqueKey": "email",
        }),
    )
    .await
}

/// A CSV holding `records` data rows past its header.
fn file(records: usize) -> String {
    let mut file = String::from("email\n");
    for index in 0..records {
        file.push_str(&format!("person-{index}@example.com\n"));
    }
    file
}

/// RULE 1: every read of an integration reports the ingestion backlog of the domain it
/// ingests into, and that counter follows what is waiting.
///
/// The rows differ along what the rule generalises over: how many records wait, how many
/// jobs hold them, a file holding no record at all, and the two sides of a start.
#[tokio::test]
async fn a_read_reports_the_ingestion_backlog_of_its_domain() {
    let emulator = Emulator::new();
    emulator.create_domain("backlogdom", EXPIRATION_DAYS).await;

    // Two integrations of the one domain, named by sources of different forms, so what is
    // asserted is not one source's answer.
    let sources = [
        ("s3://backlog-inbound/contacts/", "CTR"),
        ("https://segment.example.invalid/webhook", "Segment_Identify"),
    ];
    for (uri, object_type) in sources {
        put_integration(&emulator, "backlogdom", uri, object_type).await;
    }

    // Nothing has been handed to the domain, so every read reports the counter at 0 — the
    // number a client polling for a drained backlog reads.
    for (uri, _) in sources {
        assert_eq!(
            reported_backlog(&emulator, "a fresh integration", "backlogdom", uri).await,
            0,
            "case \"a fresh integration\": expected no object waiting for {uri:?}"
        );
    }

    let first = job(&emulator, "backlogdom", "first.csv").await;
    let second = job(&emulator, "backlogdom", "second.csv").await;

    // (case, the records written to the first job, the records written to the second, what
    // then waits).
    let rows: [(&str, usize, usize, i64); 5] = [
        ("one record waiting", 1, 0, 1),
        ("records waiting in two jobs", 1, 4, 5),
        ("a file holding only its header row", 0, 4, 4),
        ("the file re-written with more records", 7, 4, 11),
        ("the file re-written with fewer records", 2, 4, 6),
    ];
    for (case, to_first, to_second, expected) in rows {
        upload_file(&emulator, "backlogdom", &first, &file(to_first)).await;
        upload_file(&emulator, "backlogdom", &second, &file(to_second)).await;
        for (uri, _) in sources {
            assert_eq!(
                reported_backlog(&emulator, case, "backlogdom", uri).await,
                expected,
                "case {case:?}: expected {expected} object(s) waiting for {uri:?}"
            );
        }
        // The integration reports the domain's own backlog, so the two reads agree.
        assert_eq!(
            stats(&emulator, case, "backlogdom")
                .await
                .pending_ingestion_object_count,
            expected,
            "case {case:?}: expected GetDomain to report the same backlog"
        );
    }

    // Starting a job ingests its records, so they stop waiting — and the read follows.
    let (status, answer) = start_job(&emulator, "backlogdom", &second).await;
    assert_eq!(
        status, 200,
        "case \"the start\": expected StartUploadJob 200, got {status} {answer:?}"
    );
    assert_eq!(
        reported_backlog(&emulator, "after the start", "backlogdom", sources[0].0).await,
        2,
        "case \"after the start\": expected only the un-started job's records to wait"
    );

    // One domain's waiting records are not another's: a second domain's integration reports
    // its own backlog.
    emulator.create_domain("otherbacklog", EXPIRATION_DAYS).await;
    put_integration(&emulator, "otherbacklog", "s3://other-inbound/", "CTR").await;
    assert_eq!(
        reported_backlog(&emulator, "another domain", "otherbacklog", "s3://other-inbound/").await,
        0,
        "case \"another domain\": expected only its own records to be counted"
    );

    // A read reports, so a second read of an unchanged domain answers exactly the same.
    let (status, once) = get_integration(&emulator, "backlogdom", sources[0].0).await;
    let (status_again, again) = get_integration(&emulator, "backlogdom", sources[0].0).await;
    assert_eq!(
        (status, &once),
        (status_again, &again),
        "case \"read twice\": a read must not change what a later caller sees"
    );
}

/// What one refusal row asks for and what the service must answer.
struct Refusal {
    /// The case name every assertion of this row reports.
    name: &'static str,
    /// The operation the row calls, by the method and path suffix it is bound under.
    delete: bool,
    /// The domain the request addresses.
    domain: &'static str,
    /// Whether that domain was created.
    domain_exists: bool,
    /// The `Uri` the request names, which no integration of the domain is stored under.
    uri: &'static str,
}

/// RULE 2: the domain is resolved first, and each refusal names the resource that is
/// actually absent.
///
/// The rows differ along which resource is missing, which operation asked, and the form of
/// the values they carry — a domain name with digits and separators, and sources named as an
/// S3 prefix, an ARN and an HTTPS endpoint.
#[tokio::test]
async fn an_absent_domain_is_refused_before_the_integration_in_it() {
    let emulator = Emulator::new();

    let rows = [
        Refusal {
            name: "a read of a domain that was never created",
            delete: false,
            domain: "absent-read-domain_1",
            domain_exists: false,
            uri: "arn:aws:connect:us-east-1:000000000000:instance/6e2d8f30-7a1c-4b9e-8d35-2c6f0e9b4a18",
        },
        Refusal {
            name: "a delete against a domain that was never created",
            delete: true,
            domain: "absent-delete-domain_2",
            domain_exists: false,
            uri: "s3://never-registered/inbound/",
        },
        Refusal {
            name: "a read of a source the domain does not hold",
            delete: false,
            domain: "heldreaddomain",
            domain_exists: true,
            uri: "https://segment.example.invalid/webhook",
        },
        Refusal {
            name: "a delete of a source the domain does not hold",
            delete: true,
            domain: "helddeletedomain",
            domain_exists: true,
            uri: "arn:aws:appflow:us-east-1:000000000000:flow/never-created",
        },
    ];

    for row in &rows {
        let name = row.name;
        if row.domain_exists {
            emulator.create_domain(row.domain, EXPIRATION_DAYS).await;
            // A stored integration beside the one the row asks for, so the refusal is about
            // the source named rather than about a domain holding nothing.
            put_integration(&emulator, row.domain, "s3://held-source/", "CTR").await;
        }

        let (status, refused) = if row.delete {
            delete_integration(&emulator, row.domain, row.uri).await
        } else {
            get_integration(&emulator, row.domain, row.uri).await
        };
        assert_eq!(
            status, 404,
            "case {name:?}: expected 404, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            NOT_FOUND,
            "case {name:?}: expected {NOT_FOUND}, got {refused:?}"
        );

        // The absent domain is reported as such, naming the domain the request carried and
        // never the source; the source is named only once the domain resolved, and the
        // delete words that absence without echoing anything.
        let expected = match (row.domain_exists, row.delete) {
            (false, _) => format!("Domain with name {} could not be found.", row.domain),
            (true, false) => format!(
                "Integration URI ({}) not found for DomainName ({})",
                row.uri, row.domain
            ),
            (true, true) => "Integration not found".to_string(),
        };
        assert_eq!(
            error_message(&refused),
            expected,
            "case {name:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );

        // The refusal changed nothing: the integration the domain does hold still reads.
        if row.domain_exists {
            let (status, held) = get_integration(&emulator, row.domain, "s3://held-source/").await;
            assert_eq!(
                status, 200,
                "case {name:?}: expected the stored integration untouched, got {status} {held:?}"
            );
        }
    }
}

/// RULE 2, through the lifecycle a client meets it in: an integration that has been deleted
/// is gone, so a second delete of the same source is refused with the fixed sentence while
/// the read of it still names the source it was asked for.
#[tokio::test]
async fn a_deleted_integration_is_refused_by_each_operations_own_sentence() {
    let emulator = Emulator::new();
    emulator.create_domain("deletedtwice", EXPIRATION_DAYS).await;
    let uri = "s3://deleted-twice/inbound/";
    put_integration(&emulator, "deletedtwice", uri, "CTR").await;

    let (status, deleted) = delete_integration(&emulator, "deletedtwice", uri).await;
    assert_eq!(
        status, 200,
        "case \"the delete\": expected DeleteIntegration 200, got {status} {deleted:?}"
    );

    let (status, refused) = delete_integration(&emulator, "deletedtwice", uri).await;
    assert_eq!(
        (status, error_code(&refused), error_message(&refused)),
        (404, NOT_FOUND, "Integration not found"),
        "case \"a second delete\": expected the fixed sentence, got {status} {refused:?}"
    );

    let (status, read) = get_integration(&emulator, "deletedtwice", uri).await;
    let expected = format!("Integration URI ({uri}) not found for DomainName (deletedtwice)");
    assert_eq!(
        (status, error_code(&read), error_message(&read)),
        (404, NOT_FOUND, expected.as_str()),
        "case \"a read of the deleted source\": expected {expected:?}, got {status} {read:?}"
    );
}
