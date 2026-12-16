// SPDX-License-Identifier: CC0-1.0

//! The published audit-report interval, as it decides requests that are IN FLIGHT TOGETHER.
//!
//! THE RULE: "You can generate a maximum of one report every 30 minutes."
//! (`CreateCertificateAuthorityAuditReport` docs.) A CA's interval is closed from the instant
//! one of its requests is ACCEPTED, not from the instant that request is answered, so of any
//! number of requests for one CA that overlap, exactly one is served and every other is
//! refused `RequestInProgressException` — the acceptance that bars them is recorded by the
//! same reader of this service's state that judged the interval, so nothing is judged against
//! a CA that has not recorded the report it just accepted.
//!
//! The operation deposits the report into object storage between accepting the request and
//! answering it, and that deposit holds no lock, so a request that arrives inside it is
//! exactly the overlap this suite drives: the in-process transport yields to the runtime on
//! every call into another service, so requests driven together here really do interleave
//! across it.
//!
//! The suite drives the private CA AND the object storage its reports go to over one engine,
//! so what each row counts is the objects the emulator's own S3 holds.

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    AUDIT_REPORT_IN_PROGRESS_MESSAGE, BUCKET_ABSENT_MESSAGE,
};

use crate::certificate_authority_audit_reports::{
    audited_ca, certificate_authority_id, objects_under, report_request_to, BUCKET, OTHER_BUCKET,
};
use crate::crl_bucket_resolution::Emulator;
use crate::crl_publication::active_ca;
use crate::private_ca_lifecycle::string;
use crate::resource_policy::error_message;

/// A bucket no account of this emulator holds, so the request that claims the interval for it
/// is refused after it has already claimed.
const ABSENT_BUCKET: &str = "no-such-audit-report-bucket";

/// The operation every request in this suite makes.
const CREATE_REPORT: &str = "CreateCertificateAuthorityAuditReport";

/// The folder a CA's reports are written under, which is the only place a report OF it
/// appears.
fn report_folder(arn: &str) -> String {
    format!("audit-report/{}/", certificate_authority_id(arn))
}

/// What one request in a group was answered: its HTTP status, the modelled code it carried,
/// and the `AuditReportId` it answered when it was served.
#[derive(Debug, Clone)]
struct Answer {
    status: u16,
    code: String,
    report_id: Option<String>,
    message: String,
}

/// Read one call's answer as the row judges it.
fn answer_of(case: &str, (status, body): (u16, Value)) -> Answer {
    let code = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let report_id = body
        .get("AuditReportId")
        .and_then(Value::as_str)
        .map(str::to_string);
    let message = if status == 200 {
        String::new()
    } else {
        error_message(&body, case)
    };
    Answer {
        status,
        code,
        report_id,
        message,
    }
}

/// Ask `arn` for three reports AT ONCE, each as the `(bucket, format)` its row names, and
/// answer what each was answered.
///
/// The three futures are driven together, so each one reaches this service while the others
/// are still inside it: the first to be polled is still depositing its report when the next
/// is judged.
async fn asked_together(
    emulator: &Emulator,
    case: &str,
    requests: [(&str, &str, &str); 3],
) -> Vec<Answer> {
    let [(first_arn, first_bucket, first_format), (second_arn, second_bucket, second_format), (third_arn, third_bucket, third_format)] =
        requests;
    let first_body = report_request_to(first_arn, first_bucket, first_format);
    let second_body = report_request_to(second_arn, second_bucket, second_format);
    let third_body = report_request_to(third_arn, third_bucket, third_format);
    let (first, second, third) = tokio::join!(
        emulator.call(CREATE_REPORT, &first_body),
        emulator.call(CREATE_REPORT, &second_body),
        emulator.call(CREATE_REPORT, &third_body),
    );
    vec![
        answer_of(case, first),
        answer_of(case, second),
        answer_of(case, third),
    ]
}

/// What one row asks for: the three `(bucket, format)` pairs its overlapping requests name.
type Asks = [(&'static str, &'static str); 3];

/// Three requests for ONE CA that overlap: one is served and the other two are refused the
/// in-progress sentence, whatever each of them asks for.
#[tokio::test]
async fn only_one_of_the_requests_in_flight_for_one_ca_is_served() {
    let emulator = Emulator::new();
    for bucket in [BUCKET, OTHER_BUCKET] {
        assert_eq!(
            emulator.create_bucket(bucket).await,
            200,
            "bucket {bucket:?}: the buckets the reports are deposited in are created through S3"
        );
    }

    // Rows: what the three overlapping requests ask for, which is what the rule generalises
    // over — the same request three times, the two `AuditReportResponseFormat` members, and
    // either bucket the account holds. The CA each row asks is its own, so each row's
    // interval starts closed to nobody.
    // (the case, whether the CA has issued certificates to report on, the three requests as
    // (bucket, format) pairs)
    let rows: &[(&str, bool, Asks)] = &[
        (
            "the same request three times",
            false,
            [(BUCKET, "JSON"), (BUCKET, "JSON"), (BUCKET, "JSON")],
        ),
        (
            "both report formats",
            false,
            [(BUCKET, "JSON"), (BUCKET, "CSV"), (BUCKET, "JSON")],
        ),
        (
            "both buckets the account holds",
            false,
            [(BUCKET, "JSON"), (OTHER_BUCKET, "JSON"), (OTHER_BUCKET, "CSV")],
        ),
        (
            "a CA with certificates to report on, in both formats and both buckets",
            true,
            [(OTHER_BUCKET, "CSV"), (BUCKET, "JSON"), (OTHER_BUCKET, "JSON")],
        ),
    ];

    for (index, (case, has_issued, requests)) in rows.iter().enumerate() {
        let label = format!("overlap-{index}");
        let arn = if *has_issued {
            audited_ca(&emulator, case, &label).await.0
        } else {
            active_ca(&emulator, case, &label, None).await.0
        };
        let folder = report_folder(&arn);
        let asked = [
            (arn.as_str(), requests[0].0, requests[0].1),
            (arn.as_str(), requests[1].0, requests[1].1),
            (arn.as_str(), requests[2].0, requests[2].1),
        ];

        let answers = asked_together(&emulator, case, asked).await;
        let served: Vec<&Answer> = answers.iter().filter(|answer| answer.status == 200).collect();
        assert_eq!(
            served.len(),
            1,
            "case {case:?}: exactly one of the overlapping requests is served, got {answers:?}"
        );
        for answer in answers.iter().filter(|answer| answer.status != 200) {
            assert_eq!(
                answer.status, 400,
                "case {case:?}: a request inside the interval is refused 400, got {answer:?}"
            );
            assert!(
                answer.code.contains("RequestInProgressException"),
                "case {case:?}: expected RequestInProgressException, got {answer:?}"
            );
            assert_eq!(
                answer.message, AUDIT_REPORT_IN_PROGRESS_MESSAGE,
                "case {case:?}: expected the in-progress sentence, got {answer:?}"
            );
            assert!(
                answer.report_id.is_none(),
                "case {case:?}: a refused request answers no report id, got {answer:?}"
            );
        }

        // The one report that WAS produced is the one the CA holds: it describes the id it
        // answered, and exactly one object was deposited for the CA across both buckets.
        let report_id = served[0]
            .report_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the served request answers an id"));
        let described = emulator
            .ok(
                case,
                "DescribeCertificateAuthorityAuditReport",
                &json!({"CertificateAuthorityArn": arn, "AuditReportId": report_id}),
            )
            .await;
        // The key it is described at is the one of the served request: the CA's own folder,
        // the id it answered, and the extension of a format one of these requests asked for.
        let key = string(&described, "S3Key", case);
        let served_format: Vec<String> = requests
            .iter()
            .map(|(_, format)| format!("{folder}{report_id}.{}", format.to_lowercase()))
            .collect();
        assert!(
            served_format.contains(&key),
            "case {case:?}: expected the report at one of {served_format:?}, got {key:?}"
        );
        let mut deposited = 0;
        for bucket in [BUCKET, OTHER_BUCKET] {
            deposited += objects_under(&emulator, case, bucket, &folder).await;
        }
        assert_eq!(
            deposited, 1,
            "case {case:?}: exactly one report is deposited under {folder:?}, got {deposited}"
        );
    }
}

/// The interval belongs to the CA: requests for DIFFERENT CAs that overlap are each served,
/// since no CA's acceptance bars another's.
#[tokio::test]
async fn requests_in_flight_for_different_cas_are_each_served() {
    let emulator = Emulator::new();
    assert_eq!(
        emulator.create_bucket(BUCKET).await,
        200,
        "the bucket the reports are deposited in is created through S3"
    );

    let case = "three CAs asked at once";
    let first = active_ca(&emulator, case, "overlap-neighbour-one", None).await.0;
    let second = audited_ca(&emulator, case, "overlap-neighbour-two").await.0;
    let third = active_ca(&emulator, case, "overlap-neighbour-three", None).await.0;

    let answers = asked_together(
        &emulator,
        case,
        [
            (first.as_str(), BUCKET, "JSON"),
            (second.as_str(), BUCKET, "CSV"),
            (third.as_str(), BUCKET, "JSON"),
        ],
    )
    .await;
    for (arn, answer) in [&first, &second, &third].into_iter().zip(answers.iter()) {
        assert_eq!(
            answer.status, 200,
            "case {case:?}: {arn} produces its own report, got {answer:?}"
        );
        let report_id = answer
            .report_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: {arn} answers a report id"));
        let described = emulator
            .ok(
                case,
                "DescribeCertificateAuthorityAuditReport",
                &json!({"CertificateAuthorityArn": arn, "AuditReportId": report_id}),
            )
            .await;
        assert_eq!(
            string(&described, "S3BucketName", case),
            BUCKET,
            "case {case:?}: {arn} describes the report it answered, got {described:?}"
        );
        let folder = report_folder(arn);
        let deposited = objects_under(&emulator, case, BUCKET, &folder).await;
        assert_eq!(
            deposited, 1,
            "case {case:?}: {arn} deposited one report under {folder:?}, got {deposited}"
        );
    }
}

/// A request that is REFUSED after it has claimed the interval withdraws that claim: the CA
/// produced no report, so the next request for it is served rather than told a report is
/// already in progress.
#[tokio::test]
async fn a_refused_request_leaves_the_interval_open_for_the_next_one() {
    let emulator = Emulator::new();
    assert_eq!(
        emulator.create_bucket(BUCKET).await,
        200,
        "the bucket the served report is deposited in is created through S3"
    );

    // Rows: how the refused requests are made — one on its own, and three overlapping, where
    // the one that claims the interval is refused while the others are already judged
    // against its claim. Either way the CA has produced nothing when they are done.
    // (the case, how many requests name the absent bucket)
    let rows: [(&str, usize); 2] = [
        ("one request naming a bucket the account does not hold", 1),
        ("three such requests in flight together", 3),
    ];

    for (index, (case, requests)) in rows.iter().enumerate() {
        let arn = active_ca(&emulator, case, &format!("withdrawn-{index}"), None)
            .await
            .0;
        let folder = report_folder(&arn);

        let answers = if *requests == 1 {
            vec![answer_of(
                case,
                emulator
                    .call(CREATE_REPORT, &report_request_to(&arn, ABSENT_BUCKET, "JSON"))
                    .await,
            )]
        } else {
            asked_together(
                &emulator,
                case,
                [
                    (arn.as_str(), ABSENT_BUCKET, "JSON"),
                    (arn.as_str(), ABSENT_BUCKET, "CSV"),
                    (arn.as_str(), ABSENT_BUCKET, "JSON"),
                ],
            )
            .await
        };

        // None of them produced a report, and the one whose bucket was resolved is answered
        // about that bucket; any other is answered about the request it overlapped.
        for answer in &answers {
            assert_eq!(
                answer.status, 400,
                "case {case:?}: a report has nowhere to go, so the request is refused, got \
                 {answer:?}"
            );
            assert!(
                answer.report_id.is_none(),
                "case {case:?}: a refused request answers no report id, got {answer:?}"
            );
            assert!(
                (answer.code.contains("ResourceNotFoundException")
                    && answer.message == BUCKET_ABSENT_MESSAGE)
                    || (answer.code.contains("RequestInProgressException")
                        && answer.message == AUDIT_REPORT_IN_PROGRESS_MESSAGE),
                "case {case:?}: expected the absent bucket or the request it overlapped, got \
                 {answer:?}"
            );
        }
        assert!(
            answers
                .iter()
                .any(|answer| answer.code.contains("ResourceNotFoundException")),
            "case {case:?}: the request that resolved the bucket is answered about it, got \
             {answers:?}"
        );

        // And the interval those refusals opened is none: the very next request, in the same
        // instant, produces the CA's first report.
        let served = emulator
            .ok(
                case,
                CREATE_REPORT,
                &report_request_to(&arn, BUCKET, "JSON"),
            )
            .await;
        let report_id = string(&served, "AuditReportId", case);
        let described = emulator
            .ok(
                case,
                "DescribeCertificateAuthorityAuditReport",
                &json!({"CertificateAuthorityArn": arn, "AuditReportId": report_id}),
            )
            .await;
        assert_eq!(
            string(&described, "S3BucketName", case),
            BUCKET,
            "case {case:?}: the served report is the one the CA describes, got {described:?}"
        );
        let deposited = objects_under(&emulator, case, BUCKET, &folder).await;
        assert_eq!(
            deposited, 1,
            "case {case:?}: the refusals deposited nothing and the served report one object, \
             got {deposited}"
        );
    }
}
