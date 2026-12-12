// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant an S3 Control answer reports is rendered at,
//! driven end to end over HTTP.
//!
//! The rule under test: every instant a document of this service reports is a
//! UTC ISO-8601 date-time ending in `Z` at one-second resolution — the
//! fixed-width `YYYY-MM-DDTHH:MM:SSZ` — whatever resolution the value behind it
//! was taken at. The width belongs to the document S3 Control writes rather
//! than to one member, so an access point's `CreationDate`, an Access Grants
//! record's `CreatedAt`, a job's `CreationTime`, `SuspendedDate` and
//! `TerminationDate` and an instant the CALLER sent and the service echoes are
//! all reported the one way. A client that parses the value with a fixed format
//! — or compares it by shape, as the recorded wire answer this suite's rule was
//! filed from does — rejects any other width.
//!
//! Each row differs along something the rule generalises over: which element
//! reports the instant, which resource family it belongs to (access points,
//! Access Grants, Batch Operations jobs), whether the reader is a single-record
//! read or a listing, whether the instant was minted by this service or sent by
//! the caller and echoed back, and the resolution the value carried on the way
//! in.
//!
//! Every assertion goes through the same front door a client uses: a buffered
//! `http::Request` dispatched by the multi-service router, so a passing row is a
//! claim about the wire. The router, the request builder and the XML readers are
//! the sibling suites', reused rather than copied.

use crate::access_grants_data_plane::{create_grant, create_instance, create_location, get_grant};
use crate::access_point_lifecycle::{Emulator, Reply, ACCOUNT, REGION, XMLNS};
use crate::batch_job_lifecycle::{create_job, describe_job, JobCase, MANIFEST_CSV};

use service_com_amazonaws_s3control_awss3controlservicev20180820::state::reported_instants::DOCUMENT_INSTANT_ELEMENTS;
use service_com_amazonaws_s3control_awss3controlservicev20180820::state::PERMISSION_READ;

/// The one form this service reports an instant in, as a mask over the
/// characters: `#` is a digit and every other character is itself.
const INSTANT_FORM: &str = "####-##-##T##:##:##Z";

/// Whether `reported` is an instant in [`INSTANT_FORM`] — fixed width, no
/// sub-second fraction, and the UTC designator a date-time ends in.
fn reported_as_a_utc_second(reported: &str) -> bool {
    reported.len() == INSTANT_FORM.len()
        && reported
            .chars()
            .zip(INSTANT_FORM.chars())
            .all(|(character, expected)| match expected {
                '#' => character.is_ascii_digit(),
                _ => character == expected,
            })
}

/// Every instant `reply` reports, as (element, value) pairs: the elements this
/// service reports an instant in are the crate's own catalog, so a document
/// reporting one this suite did not think of is read too.
fn reported_instants(reply: &Reply) -> Vec<(&'static str, String)> {
    DOCUMENT_INSTANT_ELEMENTS
        .iter()
        .flat_map(|element| {
            reply
                .texts(element)
                .into_iter()
                .map(move |reported| (*element, reported))
        })
        .collect()
}

/// Assert every instant `reply` reports is in [`INSTANT_FORM`], and that it
/// reports at least the elements `expected` names.
fn assert_instants(case: &str, reply: &Reply, expected: &[&str]) {
    let reported = reported_instants(reply);
    for element in expected {
        assert!(
            reported.iter().any(|(reported, _)| reported == element),
            "case {case:?}: expected the answer to report {element}, got body {}",
            reply.body
        );
    }
    assert!(
        !reported.is_empty(),
        "case {case:?}: expected the answer to report an instant, got body {}",
        reply.body
    );
    for (element, value) in reported {
        assert!(
            reported_as_a_utc_second(&value),
            "case {case:?}: expected {element} as a UTC second in the form {INSTANT_FORM}, \
             got {value:?} in body {}",
            reply.body
        );
    }
}

/// The access point names the rows below create, differing in length and
/// alphabet rather than being renames of one another.
const ACCESS_POINTS: [&str; 2] = ["abc", "reports-ap-0123456789"];

#[tokio::test]
async fn the_access_point_surface_reports_its_creation_instant_as_a_utc_second() {
    let emulator = Emulator::start();

    for name in ACCESS_POINTS {
        emulator.provision_bucket(name, "reports");
        let created = emulator
            .call(
                "PUT",
                &format!("/v20180820/accesspoint/{name}"),
                ACCOUNT,
                &format!(
                    "<CreateAccessPointRequest xmlns=\"{XMLNS}\"><Bucket>reports</Bucket>\
                     </CreateAccessPointRequest>"
                ),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: expected CreateAccessPoint to answer 200, got {} with body {}",
            created.status, created.body
        );

        let read = emulator
            .call(
                "GET",
                &format!("/v20180820/accesspoint/{name}"),
                ACCOUNT,
                "",
            )
            .await;
        assert_instants(&format!("GetAccessPoint {name:?}"), &read, &["CreationDate"]);

        // The instant is the record's, not one computed per read: a second read
        // reports exactly the same text.
        let again = emulator
            .call(
                "GET",
                &format!("/v20180820/accesspoint/{name}"),
                ACCOUNT,
                "",
            )
            .await;
        assert_eq!(
            again.text("CreationDate"),
            read.text("CreationDate"),
            "case {name:?}: expected the stored creation instant to be reported the same way by \
             every read, got {:?} then {:?}",
            read.text("CreationDate"),
            again.text("CreationDate")
        );
    }
}

#[tokio::test]
async fn the_access_grants_surface_reports_its_creation_instants_as_utc_seconds() {
    let emulator = Emulator::start();

    let instance = create_instance(&emulator, ACCOUNT, REGION).await;
    assert_instants("CreateAccessGrantsInstance", &instance, &["CreatedAt"]);

    // Two locations, differing in the scope registered, and a grant on each —
    // so the rows span a create, a single-record read and the two listings.
    let mut grant_ids = Vec::new();
    for (case, scope, sub_prefix) in [
        ("a whole bucket", "s3://reports-bucket/", None),
        (
            "a prefix",
            "s3://finance-bucket/quarter/",
            Some("team-a/*"),
        ),
    ] {
        let location = create_location(&emulator, ACCOUNT, REGION, scope).await;
        assert_instants(
            &format!("CreateAccessGrantsLocation, {case}"),
            &location,
            &["CreatedAt"],
        );
        let location_id = location
            .text("AccessGrantsLocationId")
            .unwrap_or_default();

        let grant = create_grant(
            &emulator,
            ACCOUNT,
            REGION,
            &location_id,
            sub_prefix,
            PERMISSION_READ,
        )
        .await;
        assert_instants(&format!("CreateAccessGrant, {case}"), &grant, &["CreatedAt"]);
        let grant_id = grant.text("AccessGrantId").unwrap_or_default();

        let read = get_grant(&emulator, ACCOUNT, REGION, &grant_id).await;
        assert_instants(&format!("GetAccessGrant, {case}"), &read, &["CreatedAt"]);
        assert_eq!(
            read.text("CreatedAt"),
            grant.text("CreatedAt"),
            "case {case:?}: expected the create and the read to report the one stored instant, \
             got {:?} then {:?}",
            grant.text("CreatedAt"),
            read.text("CreatedAt")
        );
        grant_ids.push(grant_id);
    }

    // The two Access Grants listings this emulator serves (the instance listing
    // beside them is still a scaffold, with its own gap issue).
    for (case, uri) in [
        ("ListAccessGrants", "/v20180820/accessgrantsinstance/grants"),
        (
            "ListAccessGrantsLocations",
            "/v20180820/accessgrantsinstance/locations",
        ),
    ] {
        let listed = emulator.call("GET", uri, ACCOUNT, "").await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected the listing to answer 200, got {} with body {}",
            listed.status, listed.body
        );
        assert_instants(case, &listed, &["CreatedAt"]);
    }
}

#[tokio::test]
async fn the_job_surface_reports_every_instant_it_carries_as_a_utc_second() {
    let emulator = Emulator::start();

    // A plain job, one awaiting confirmation (which carries a `SuspendedDate`
    // beside its creation instant), and one cancelled through the status
    // sub-resource (which carries a `TerminationDate`).
    let plain = JobCase::new("a job the clock prepares", ACTION_COPY, MANIFEST_CSV);
    let suspended = JobCase::new("a job awaiting confirmation", ACTION_COPY, MANIFEST_CSV)
        .awaiting_confirmation();

    let plain_id = create_job(&emulator, ACCOUNT, &plain, "instants-plain")
        .await
        .text("JobId")
        .expect("CreateJob answers a JobId");
    let suspended_id = create_job(&emulator, ACCOUNT, &suspended, "instants-suspended")
        .await
        .text("JobId")
        .expect("CreateJob answers a JobId");

    let described = describe_job(&emulator, ACCOUNT, &plain_id).await;
    assert_instants("DescribeJob, a created job", &described, &["CreationTime"]);

    let awaiting = describe_job(&emulator, ACCOUNT, &suspended_id).await;
    assert_instants(
        "DescribeJob, a job awaiting confirmation",
        &awaiting,
        &["CreationTime", "SuspendedDate"],
    );

    // Cancelling the suspended job ends it, which is what gives the answer a
    // termination instant without waiting for a run.
    let cancelled = emulator
        .call(
            "POST",
            &format!("/v20180820/jobs/{suspended_id}/status?requestedJobStatus=Cancelled"),
            ACCOUNT,
            "",
        )
        .await;
    assert_eq!(
        cancelled.status, 200,
        "expected the status update to answer 200, got {} with body {}",
        cancelled.status, cancelled.body
    );
    let ended = describe_job(&emulator, ACCOUNT, &suspended_id).await;
    assert_instants(
        "DescribeJob, a cancelled job",
        &ended,
        &["CreationTime", "SuspendedDate", "TerminationDate"],
    );

    // The listing reports the same instants the per-job read does: one record,
    // two readers.
    let listed = emulator.call("GET", "/v20180820/jobs", ACCOUNT, "").await;
    assert_instants("ListJobs", &listed, &["CreationTime", "TerminationDate"]);
    assert!(
        listed
            .texts("CreationTime")
            .contains(&described.text("CreationTime").unwrap_or_default()),
        "expected the listing to report the creation instant DescribeJob reports, got body {}",
        listed.body
    );
}

/// A copy action whose request carries an instant of its own, at the microsecond
/// resolution a client's clock gives it: `S3CopyObjectOperation$
/// ModifiedSinceConstraint` is a modelled `timestamp`, so the answer that echoes
/// it is a document of this service and reports it the one way.
const ACTION_COPY_SINCE: &str =
    "<S3PutObjectCopy><TargetResource>arn:aws:s3:::destination-bucket</TargetResource>\
     <ModifiedSinceConstraint>2026-01-02T03:04:05.678901Z</ModifiedSinceConstraint>\
     </S3PutObjectCopy>";

/// The same action with no instant of its own, for the rows that need a copy
/// job and nothing else.
const ACTION_COPY: &str =
    "<S3PutObjectCopy><TargetResource>arn:aws:s3:::destination-bucket</TargetResource>\
     </S3PutObjectCopy>";

#[tokio::test]
async fn an_instant_the_caller_sent_is_echoed_at_this_service_s_resolution() {
    let emulator = Emulator::start();

    let case = JobCase::new("a copy constrained by an instant", ACTION_COPY_SINCE, MANIFEST_CSV);
    let job_id = create_job(&emulator, ACCOUNT, &case, "instants-echoed")
        .await
        .text("JobId")
        .expect("CreateJob answers a JobId");

    let described = describe_job(&emulator, ACCOUNT, &job_id).await;
    assert_instants(
        "DescribeJob, a copy constrained by an instant",
        &described,
        &["CreationTime", "ModifiedSinceConstraint"],
    );
    // The same second the request named: the fraction is resolution the document
    // does not carry, and nothing else about the value moved.
    assert_eq!(
        described.text("ModifiedSinceConstraint").as_deref(),
        Some("2026-01-02T03:04:05Z"),
        "expected the submitted instant echoed at this service's resolution, got body {}",
        described.body
    );
}
