// SPDX-License-Identifier: CC0-1.0

//! The containers an S3 Control answer about a Batch Operations job CARRIES
//! whether or not the job holds anything in them, driven end to end over HTTP.
//!
//! The rule under test: an answer about a job reports the modelled containers of
//! the job's own record as PRESENT elements holding their empty or zero value
//! rather than leaving them out. The task accounting is always there — a
//! `ProgressSummary` whose `TotalNumberOfTasks`, `NumberOfTasksSucceeded` and
//! `NumberOfTasksFailed` are zero for a job that has started none, with a
//! `Timers` reporting the zero seconds it has been active — `FailureReasons` is
//! the empty list for a job that failed for no reason, and the containers of the
//! configuration the job was created with are echoed: a copy action's
//! `AccessControlGrants` and a manifest generator's `Filter`. A client that
//! reads `job['ProgressSummary']['TotalNumberOfTasks']` to show progress, or
//! iterates `job['FailureReasons']`, otherwise meets a missing key in exactly
//! the case where nothing has happened yet.
//!
//! Each row differs along something the rule generalises over: which action the
//! job runs, whether its object list comes from a manifest or from a generator,
//! whether the create named the container at all (and with how many entries in
//! it), whether a completion report was asked for, and which reader is asked —
//! the per-job read or the listing.
//!
//! Every assertion goes through the same front door a client uses: a buffered
//! `http::Request` dispatched by the multi-service router, so a passing row is a
//! claim about the wire. The router, the request builder and the XML readers are
//! the sibling suites', reused rather than copied.

use crate::access_point_lifecycle::{Emulator, Reply, ACCOUNT, REGION, XMLNS};
use crate::batch_job_execution::{csv_manifest, describe};
use crate::batch_job_lifecycle::{create_job, describe_job, JobCase, MANIFEST_CSV};
use crate::object_store::ObjectStore;

/// A copy action naming no access-control grant at all — the plainest copy a
/// create can ask for, and the shape of the recorded answer this rule was filed
/// from.
const COPY_WITHOUT_GRANTS: &str =
    "<S3PutObjectCopy><TargetResource>arn:aws:s3:::destination-bucket</TargetResource>\
     <StorageClass>STANDARD_IA</StorageClass></S3PutObjectCopy>";

/// The same action carrying the grant member EMPTY, which is a different
/// request from one that leaves it out.
const COPY_WITH_EMPTY_GRANTS: &str =
    "<S3PutObjectCopy><TargetResource>arn:aws:s3:::destination-bucket</TargetResource>\
     <AccessControlGrants></AccessControlGrants></S3PutObjectCopy>";

/// The same action carrying one grant, so the container is shown to report what
/// the create named rather than always nothing. The `Permission` and the
/// `TypeIdentifier` are values the modelled `S3Permission` and `S3GranteeTypeIdentifier`
/// enums carry.
const COPY_WITH_ONE_GRANT: &str =
    "<S3PutObjectCopy><TargetResource>arn:aws:s3:::destination-bucket</TargetResource>\
     <AccessControlGrants><member><Grantee><TypeIdentifier>id</TypeIdentifier>\
     <Identifier>canonical-user-id</Identifier></Grantee><Permission>READ</Permission>\
     </member></AccessControlGrants></S3PutObjectCopy>";

/// The same action carrying two grants, so the container is shown to report each
/// entry rather than one.
const COPY_WITH_TWO_GRANTS: &str =
    "<S3PutObjectCopy><TargetResource>arn:aws:s3:::destination-bucket</TargetResource>\
     <AccessControlGrants><member><Grantee><TypeIdentifier>id</TypeIdentifier>\
     <Identifier>canonical-user-id</Identifier></Grantee><Permission>READ</Permission></member>\
     <member><Grantee><TypeIdentifier>id</TypeIdentifier><Identifier>other-user-id</Identifier>\
     </Grantee><Permission>FULL_CONTROL</Permission></member></AccessControlGrants>\
     </S3PutObjectCopy>";

/// A tagging action, which declares no grant list of its own: a job running it
/// gains no such container.
const TAGGING: &str =
    "<S3PutObjectTagging><TagSet><member><Key>stage</Key><Value>archived</Value></member>\
     </TagSet></S3PutObjectTagging>";

/// A manifest generator naming no filter at all.
const GENERATOR_WITHOUT_FILTER: &str =
    "<ManifestGenerator><S3JobManifestGenerator>\
     <SourceBucket>arn:aws:s3:::source-bucket</SourceBucket>\
     <EnableManifestOutput>false</EnableManifestOutput></S3JobManifestGenerator>\
     </ManifestGenerator>";

/// A manifest generator whose filter constrains one thing, so the container is
/// shown to report what the create named.
const GENERATOR_WITH_FILTER: &str =
    "<ManifestGenerator><S3JobManifestGenerator>\
     <SourceBucket>arn:aws:s3:::source-bucket</SourceBucket>\
     <EnableManifestOutput>false</EnableManifestOutput>\
     <Filter><ObjectSizeGreaterThanBytes>1024</ObjectSizeGreaterThanBytes></Filter>\
     </S3JobManifestGenerator></ManifestGenerator>";

/// The three task counters and the active-seconds timer an answer about a job
/// reports, in the order `JobProgressSummary` and `JobTimers` declare them.
const ACCOUNTING: [&str; 4] = [
    "TotalNumberOfTasks",
    "NumberOfTasksSucceeded",
    "NumberOfTasksFailed",
    "ElapsedTimeInActiveSeconds",
];

/// How many `<member>` entries the `<element>` container of `body` holds.
///
/// The emulator writes a flat document with no layout whitespace, so a
/// container's content is exactly the run between its tags; a container with no
/// entry holds the empty run, which is what an empty list looks like on the
/// wire.
fn entries(body: &str, element: &str) -> Option<usize> {
    let open = format!("<{element}>");
    let close = format!("</{element}>");
    let after_open = body.split_once(&open)?.1;
    let content = after_open.split_once(&close)?.0;
    Some(content.matches("<member>").count())
}

/// Assert `described` reports the task accounting of a job that has started no
/// task: every counter and the timer at zero.
fn assert_accounts_for_nothing(case: &str, described: &Reply) {
    for element in ACCOUNTING {
        assert_eq!(
            described.text(element).as_deref(),
            Some("0"),
            "case {case:?}: expected {element} to account for the nothing the job has started, \
             got body {}",
            described.body
        );
    }
}

/// One create this suite drives: the action, the source of the object list, and
/// how many entries the grant container must report back.
struct Row {
    case: &'static str,
    operation: &'static str,
    source: &'static str,
    /// `None` for an action that declares no grant list at all.
    grants: Option<usize>,
    /// Whether the answer must report a `<Filter>` inside the generator.
    filter: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a copy naming no grant, from a CSV manifest",
            operation: COPY_WITHOUT_GRANTS,
            source: MANIFEST_CSV,
            grants: Some(0),
            filter: false,
        },
        Row {
            case: "a copy carrying the grant member empty",
            operation: COPY_WITH_EMPTY_GRANTS,
            source: MANIFEST_CSV,
            grants: Some(0),
            filter: false,
        },
        Row {
            case: "a copy carrying one grant",
            operation: COPY_WITH_ONE_GRANT,
            source: MANIFEST_CSV,
            grants: Some(1),
            filter: false,
        },
        Row {
            case: "a copy carrying two grants",
            operation: COPY_WITH_TWO_GRANTS,
            source: MANIFEST_CSV,
            grants: Some(2),
            filter: false,
        },
        Row {
            case: "a copy naming no grant, from a generator with no filter",
            operation: COPY_WITHOUT_GRANTS,
            source: GENERATOR_WITHOUT_FILTER,
            grants: Some(0),
            filter: true,
        },
        Row {
            case: "a tagging action, from a generator with a filter",
            operation: TAGGING,
            source: GENERATOR_WITH_FILTER,
            grants: None,
            filter: true,
        },
        Row {
            case: "a tagging action, from a CSV manifest",
            operation: TAGGING,
            source: MANIFEST_CSV,
            grants: None,
            filter: false,
        },
    ]
}

#[tokio::test]
async fn a_job_answer_carries_the_containers_it_holds_nothing_in() {
    let emulator = Emulator::start();

    for (at, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let create = JobCase::new(case, row.operation, row.source);
        let created = create_job(&emulator, ACCOUNT, &create, &format!("containers-{at}")).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateJob to answer 200, got {} with body {}",
            created.status, created.body
        );
        let job_id = created
            .text("JobId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateJob answers a JobId"));

        let described = describe_job(&emulator, ACCOUNT, &job_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected DescribeJob to answer 200, got {} with body {}",
            described.status, described.body
        );

        // The task accounting of a job whose tasks nothing has started: the
        // containers are there, and every counter reads zero.
        assert_accounts_for_nothing(case, &described);
        // The failure list is there and empty: the job failed for no reason.
        assert_eq!(
            entries(&described.body, "FailureReasons"),
            Some(0),
            "case {case:?}: expected an empty FailureReasons container, got body {}",
            described.body
        );

        // The containers of the configuration the create submitted.
        assert_eq!(
            entries(&described.body, "AccessControlGrants"),
            row.grants,
            "case {case:?}: expected the grant container to report {:?} entries, got body {}",
            row.grants,
            described.body
        );
        assert_eq!(
            described.body.contains("<Filter>"),
            row.filter,
            "case {case:?}: expected the generator's filter to be reported {}, got body {}",
            row.filter,
            described.body
        );
    }
}

#[tokio::test]
async fn a_job_listing_carries_the_same_accounting_the_per_job_read_does() {
    let emulator = Emulator::start();

    // Two jobs, differing in the action and in where their object list comes
    // from, so the listing reports more than one summary.
    let created: Vec<String> = {
        let mut ids = Vec::new();
        for (at, (case, operation, source)) in [
            ("a copy from a manifest", COPY_WITHOUT_GRANTS, MANIFEST_CSV),
            (
                "a tagging action from a generator",
                TAGGING,
                GENERATOR_WITH_FILTER,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let create = JobCase::new(case, operation, source);
            ids.push(
                create_job(&emulator, ACCOUNT, &create, &format!("listed-{at}"))
                    .await
                    .text("JobId")
                    .unwrap_or_else(|| panic!("case {case:?}: CreateJob answers a JobId")),
            );
        }
        ids
    };

    let listed = emulator.call("GET", "/v20180820/jobs", ACCOUNT, "").await;
    assert_eq!(
        listed.status, 200,
        "expected the listing to answer 200, got {} with body {}",
        listed.status, listed.body
    );
    // One record, two readers: the summary accounts for the same nothing the
    // per-job read does, once per job.
    for element in ["TotalNumberOfTasks", "NumberOfTasksSucceeded", "NumberOfTasksFailed"] {
        assert_eq!(
            listed.texts(element),
            vec!["0".to_string(); created.len()],
            "expected the listing to report {element} once per job, at zero, got body {}",
            listed.body
        );
    }
    for job_id in &created {
        let described = describe_job(&emulator, ACCOUNT, job_id).await;
        assert_accounts_for_nothing("the listed job", &described);
    }
}

/// The IAM role the job below runs its action with, in the form the modelled
/// `IAMRoleArn` pattern states (`^arn:[^:]+:iam::\d{12}:role/`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/S3BatchOperations";

/// A `<ManifestGenerator>` over `bucket`, selecting the objects larger than
/// `bytes` — a filter member this emulator applies, so the selection is the
/// generator's own.
fn generator_over(bucket: &str, bytes: i64) -> String {
    format!(
        "<ManifestGenerator><S3JobManifestGenerator>\
         <SourceBucket>arn:aws:s3:::{bucket}</SourceBucket>\
         <EnableManifestOutput>false</EnableManifestOutput>\
         <Filter><ObjectSizeGreaterThanBytes>{bytes}</ObjectSizeGreaterThanBytes></Filter>\
         </S3JobManifestGenerator></ManifestGenerator>"
    )
}

#[tokio::test]
async fn the_task_count_a_job_accounts_against_is_its_manifest_s_own_length() {
    let store = ObjectStore::start();
    let bucket = "containers-manifest";
    store.create_bucket("fixture", REGION, bucket).await;

    // The rows differ in how many objects the manifest the create names lists,
    // so the count reported is shown to be the list's own length rather than a
    // constant.
    for (at, objects) in [1_usize, 2, 5].into_iter().enumerate() {
        let case = format!("a manifest naming {objects} object(s)");
        let keys: Vec<String> = (0..objects).map(|n| format!("object-{at}-{n}")).collect();
        for key in &keys {
            store
                .put_object(&case, REGION, bucket, key, b"object-bytes")
                .await;
        }
        let manifest_key = format!("manifest-{at}.csv");
        let rows: String = keys.iter().map(|key| format!("{bucket},{key}\n")).collect();
        let e_tag = store
            .put_object(&case, REGION, bucket, &manifest_key, rows.as_bytes())
            .await;

        let body = format!(
            "<CreateJobRequest xmlns=\"{XMLNS}\">\
             <ClientRequestToken>accounting-{at}</ClientRequestToken>\
             <Operation>{COPY_WITHOUT_GRANTS}</Operation>\
             <Report><Enabled>false</Enabled></Report>{}\
             <Priority>10</Priority><RoleArn>{ROLE_ARN}</RoleArn></CreateJobRequest>",
            csv_manifest(bucket, &manifest_key, &e_tag)
        );
        assert_accounts_for(&store, &case, &body, objects).await;
    }
}

#[tokio::test]
async fn the_task_count_of_a_generated_list_is_what_the_generator_selects() {
    let store = ObjectStore::start();

    // The rows differ in how many of the source bucket's objects the
    // generator's filter selects: all of them, some, and none at all.
    let rows: [(&str, i64, usize); 3] = [
        ("every object of the bucket", 0, 3),
        ("the objects past a size", 8, 2),
        ("no object at all", 4096, 0),
    ];

    for (at, (case, bytes, selected)) in rows.into_iter().enumerate() {
        let bucket = format!("containers-generated-{at}");
        store.create_bucket(case, REGION, &bucket).await;
        // Three objects of different sizes, so a size filter selects a proper
        // subset of them.
        for (key, size) in [("small", 4_usize), ("middling", 16), ("large", 64)] {
            store
                .put_object(case, REGION, &bucket, key, &vec![b'x'; size])
                .await;
        }

        let body = format!(
            "<CreateJobRequest xmlns=\"{XMLNS}\">\
             <ClientRequestToken>generated-{at}</ClientRequestToken>\
             <Operation>{COPY_WITHOUT_GRANTS}</Operation>\
             <Report><Enabled>false</Enabled></Report>{}\
             <Priority>10</Priority><RoleArn>{ROLE_ARN}</RoleArn></CreateJobRequest>",
            generator_over(&bucket, bytes)
        );
        assert_accounts_for(&store, case, &body, selected).await;
    }
}

/// Create the job `body` asks for and assert the answer about it accounts
/// against an object list of `objects` tasks, none of them carried out.
async fn assert_accounts_for(store: &ObjectStore, case: &str, body: &str, objects: usize) {
    let created = store
        .s3control(REGION, "POST", "/v20180820/jobs", body)
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected CreateJob to answer 200, got {} with body {}",
        created.status, created.body
    );
    let job_id = created
        .text("JobId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateJob answers a JobId"));

    // Read straight after the create, before anything has run: the job accounts
    // against the object list it was created over, and has carried out none of
    // it.
    let described = describe(store, &job_id).await;
    assert_eq!(
        described.text("TotalNumberOfTasks").as_deref(),
        Some(objects.to_string().as_str()),
        "case {case:?}: expected the object list's own length to be accounted for, got body {}",
        described.body
    );
    for element in [
        "NumberOfTasksSucceeded",
        "NumberOfTasksFailed",
        "ElapsedTimeInActiveSeconds",
    ] {
        assert_eq!(
            described.text(element).as_deref(),
            Some("0"),
            "case {case:?}: expected {element} to account for the nothing the job has started, \
             got body {}",
            described.body
        );
    }
    assert_eq!(
        entries(&described.body, "FailureReasons"),
        Some(0),
        "case {case:?}: expected an empty FailureReasons container, got body {}",
        described.body
    );
}

#[tokio::test]
async fn the_containers_are_the_record_s_and_not_a_shape_the_request_left() {
    let emulator = Emulator::start();

    // A create whose grant container carries one entry: the answer reports that
    // entry's own members, so the container is the stored configuration rather
    // than an empty one written over it.
    let create = JobCase::new("a copy carrying one grant", COPY_WITH_ONE_GRANT, MANIFEST_CSV);
    let job_id = create_job(&emulator, ACCOUNT, &create, "containers-stored")
        .await
        .text("JobId")
        .expect("CreateJob answers a JobId");
    let described = describe_job(&emulator, ACCOUNT, &job_id).await;
    assert!(
        described.body.contains(
            "<AccessControlGrants><member><Grantee><TypeIdentifier>id</TypeIdentifier>\
             <Identifier>canonical-user-id</Identifier></Grantee><Permission>READ</Permission>\
             </member></AccessControlGrants>"
        ),
        "expected the submitted grant to be reported as submitted, got body {}",
        described.body
    );
    // And the action's own other members are untouched by the container being
    // filled in.
    assert_eq!(
        described.text("TargetResource").as_deref(),
        Some("arn:aws:s3:::destination-bucket"),
        "expected the submitted target resource to be reported, got body {}",
        described.body
    );
    // The request this job was created with named no `NewObjectTagging`, and the
    // answer names none either: what is filled in is the container S3 Control
    // reports, not every list the action declares.
    assert!(
        !described.body.contains("<NewObjectTagging>"),
        "expected no NewObjectTagging on a copy created without one, got body {}",
        described.body
    );
}
