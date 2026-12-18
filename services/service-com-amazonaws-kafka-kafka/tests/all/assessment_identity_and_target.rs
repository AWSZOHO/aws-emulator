// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY an assessment is minted with, and the TARGET BROKER TYPE a scan can
//! be asked for.
//!
//! RULE 1: an assessment's ARN identifies it by the RESOURCE ID of the cluster it
//! was run against and by its own id —
//! `arn:<partition>:kafka:<region>:<account>:assessment/<cluster-id>/<assessment-id>`,
//! exactly two segments after `assessment/` — so the cluster's NAME appears nowhere
//! in it, and a client that parses the ARN to recover the assessment or the owning
//! cluster reads the component it means to. Every reader echoes that same ARN.
//!
//! RULE 2: the one assessment type this API models reports how ready a cluster is to
//! have its brokers moved to the EXPRESS category
//! (`AssessmentParameters$TargetInstanceType` is documented "the target instance
//! type to assess against (for example, express.m7g.large)"), so a target outside the
//! Express broker types the service offers is refused with the modelled
//! `BadRequestException` and the fixed sentence `The targetInstanceType value is not
//! valid.`, before any record is written — the cluster's own assessments stay
//! exactly as they were.
//!
//! The rows differ along what the rules generalise over: the broker type and size
//! the cluster itself runs, which Express type the scan is asked for (including one
//! the issue behind this suite never cited), and the kind of target a refusal is
//! about — a Standard broker type of either family, the burstable size, an Express
//! SIZE the service does not offer, a legal Express type in the wrong case, and a
//! value that names no broker type at all.
//!
//! The router, the `Reply` wrapper, the percent-encoder and the `CreateCluster`
//! request builder come from [`crate::kafka_harness`]; the catalog the rows are
//! drawn from is this crate's own `BROKER_INSTANCE_TYPE_CATALOG`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::{
    is_express_instance_type, BROKER_INSTANCE_TYPE_CATALOG, INVALID_TARGET_INSTANCE_TYPE_MESSAGE,
};

use crate::kafka_harness::{pct, poll_until_active, ClusterRequest, Emulator, Reply, ACCOUNT, REGION};

/// How long this suite waits for the status the clock owes a scan before it calls
/// the emulator broken: far longer than the span the service owes that transition,
/// so the deadline says nothing about how fast the host runs.
const ASSESSMENT_DEADLINE: Duration = Duration::from_secs(60);

/// The cadence an unsettled assessment is re-read at — a probing interval, not a
/// bound on the transition.
const ASSESSMENT_POLL_INTERVAL: Duration = Duration::from_millis(50);

async fn create_assessment(emulator: &Emulator, cluster_arn: &str, body: Value) -> Reply {
    emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/assessments", pct(cluster_arn)),
            Some(body),
        )
        .await
}

async fn describe_assessment(emulator: &Emulator, cluster_arn: &str, assessment_arn: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!(
                "/v1/clusters/{}/assessments/{}",
                pct(cluster_arn),
                pct(assessment_arn)
            ),
            None,
        )
        .await
}

/// Every assessment ARN the cluster `cluster_arn` holds.
async fn listed_arns(emulator: &Emulator, cluster_arn: &str) -> Vec<String> {
    emulator
        .call(
            "GET",
            &format!("/v1/clusters/{}/assessments", pct(cluster_arn)),
            None,
        )
        .await
        .at("/assessments")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.get("assessmentArn").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// RULE 1: the ARN a create mints names the cluster's resource id and the
/// assessment's own id, and the readers echo it.
#[tokio::test]
async fn an_assessment_arn_names_the_clusters_id_and_its_own() {
    let emulator = Emulator::new();

    // The rows: the broker type the cluster runs and the Express type the scan is
    // asked for — including the omitted parameter, where the scan recommends one
    // itself.
    let rows: [(&str, &str, Option<&str>); 4] = [
        ("arn-standard-m5", "kafka.m5.large", Some("express.m7g.large")),
        (
            "arn-standard-m7g",
            "kafka.m7g.xlarge",
            Some("express.m7g.xlarge"),
        ),
        (
            "arn-express-largest",
            "express.m7g.large",
            // A size the issue behind this suite never cited.
            Some("express.m7g.16xlarge"),
        ),
        ("arn-no-target", "kafka.m5.large", None),
    ];

    for (name, instance_type, target) in rows {
        let case = format!("{name}/{target:?}");
        let mut request = ClusterRequest::named(name);
        request.instance_type = instance_type;
        let cluster_arn = emulator.create_ok(&request).await;
        poll_until_active(&emulator, &cluster_arn, &case).await;

        let mut body = json!({ "assessmentType": "UPDATE_BROKER_TYPE" });
        if let Some(target) = target {
            body["assessmentParameters"] = json!({ "targetInstanceType": target });
        }
        let created = create_assessment(&emulator, &cluster_arn, body).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected CreateAssessment to answer 200, got {} {}",
            created.status, created.body
        );
        let assessment_arn = created
            .at("/assessmentArn")
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: CreateAssessment returned no ARN: {}", created.body))
            .to_string();

        // The cluster's own resource id: the segment after its name in its ARN.
        let cluster_id = cluster_arn
            .rsplit('/')
            .next()
            .unwrap_or_else(|| panic!("case {case}: {cluster_arn} carries no resource id"));
        let prefix = format!("arn:aws:kafka:{REGION}:{ACCOUNT}:assessment/");
        let identity = assessment_arn
            .strip_prefix(&prefix)
            .unwrap_or_else(|| panic!("case {case}: {assessment_arn} is not {prefix}…"));
        let segments: Vec<&str> = identity.split('/').collect();
        assert_eq!(
            segments.len(),
            2,
            "case {case}: an assessment ARN carries exactly two segments after assessment/, got \
             {assessment_arn}"
        );
        assert_eq!(
            segments[0], cluster_id,
            "case {case}: the first segment is the cluster's resource id, got {assessment_arn}"
        );
        assert!(
            !segments[1].is_empty(),
            "case {case}: the assessment's own id must not be empty, got {assessment_arn}"
        );
        assert!(
            !assessment_arn.contains(&format!("/{name}/")),
            "case {case}: the cluster's name must not appear in {assessment_arn}"
        );

        // Both readers echo exactly that ARN — the record is resolvable under it.
        let described = describe_assessment(&emulator, &cluster_arn, &assessment_arn).await;
        assert_eq!(
            (described.status, described.at("/assessmentArn").as_str()),
            (200, Some(assessment_arn.as_str())),
            "case {case}: DescribeAssessment must answer the ARN the create minted, got {} {}",
            described.status,
            described.body
        );
        assert_eq!(
            listed_arns(&emulator, &cluster_arn).await,
            vec![assessment_arn.clone()],
            "case {case}: ListAssessments must report the ARN the create minted"
        );
    }
}

/// RULE 2: only an Express broker type the service offers can be assessed against,
/// and a refused request leaves no assessment behind.
#[tokio::test]
async fn only_an_express_target_the_service_offers_is_assessable() {
    let emulator = Emulator::new();
    let case = "target-instance-type";
    let mut request = ClusterRequest::named("assess-target");
    // A STANDARD cluster, which is the cluster an upgrade assessment is run for.
    request.instance_type = "kafka.m7g.large";
    let cluster_arn = emulator.create_ok(&request).await;
    poll_until_active(&emulator, &cluster_arn, case).await;

    // The refused class: a Standard broker type of either family, the burstable
    // size, an Express SIZE the catalog does not offer, a legal Express type in the
    // wrong case, and a value that names no broker type at all.
    let refused = [
        "kafka.m7g.large",
        "kafka.m5.24xlarge",
        "kafka.t3.small",
        "express.m7g.32xlarge",
        "EXPRESS.M7G.LARGE",
        "not-a-broker-type",
    ];
    for target in refused {
        let reply = create_assessment(
            &emulator,
            &cluster_arn,
            json!({
                "assessmentType": "UPDATE_BROKER_TYPE",
                "assessmentParameters": { "targetInstanceType": target },
            }),
        )
        .await;
        assert_eq!(
            (
                reply.status,
                reply.error_code(),
                reply.error_message().to_string()
            ),
            (
                400,
                "BadRequestException",
                INVALID_TARGET_INSTANCE_TYPE_MESSAGE.to_string()
            ),
            "case {case}/{target}: expected the fixed refusal, got {} {}",
            reply.status,
            reply.body
        );
        assert_eq!(
            reply.at("/invalidParameter").as_str(),
            Some("targetInstanceType"),
            "case {case}/{target}: the refusal names the member at fault, got {}",
            reply.body
        );
        assert!(
            listed_arns(&emulator, &cluster_arn).await.is_empty(),
            "case {case}/{target}: a refused create must leave no assessment behind"
        );
    }

    // Every Express broker type the catalog offers IS assessable, one after
    // another: each scan is waited to `COMPLETE` before the next create, since one
    // cluster runs one scan at a time.
    let express: Vec<&&str> = BROKER_INSTANCE_TYPE_CATALOG
        .iter()
        .filter(|candidate| is_express_instance_type(candidate))
        .collect();
    assert!(
        express.len() > 1,
        "the catalog must offer more than one Express broker type, got {express:?}"
    );
    let mut held: Vec<String> = Vec::new();
    for target in express {
        let accepted = create_assessment(
            &emulator,
            &cluster_arn,
            json!({
                "assessmentType": "UPDATE_BROKER_TYPE",
                "assessmentParameters": { "targetInstanceType": target },
            }),
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "case {case}/{target}: an Express target the service offers is assessable, got {} {}",
            accepted.status, accepted.body
        );
        let assessment_arn = accepted
            .at("/assessmentArn")
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case}/{target}: CreateAssessment returned no ARN: {}", accepted.body)
            })
            .to_string();
        assert_eq!(
            described_target(&emulator, &cluster_arn, &assessment_arn).await,
            Some((*target).to_string()),
            "case {case}/{target}: the reader must report the target the scan ran with"
        );
        held.push(assessment_arn);
    }
    let mut listed = listed_arns(&emulator, &cluster_arn).await;
    listed.sort();
    let mut expected = held.clone();
    expected.sort();
    assert_eq!(
        listed, expected,
        "case {case}: the cluster must hold exactly the assessments its accepted creates minted"
    );
}

/// The target the assessment `assessment_arn` reports it ran with, once its scan has
/// finished.
///
/// Waits for the CONDITION rather than for a span — the completion is one the clock
/// owes the record — because one cluster runs one scan at a time, so the next create
/// is only accepted once this one is `COMPLETE`.
async fn described_target(
    emulator: &Emulator,
    cluster_arn: &str,
    assessment_arn: &str,
) -> Option<String> {
    let deadline = Instant::now() + ASSESSMENT_DEADLINE;
    loop {
        let described = describe_assessment(emulator, cluster_arn, assessment_arn).await;
        if described.at("/status").as_str() == Some("COMPLETE") {
            return described
                .at("/assessmentParameters/targetInstanceType")
                .as_str()
                .map(str::to_string);
        }
        assert!(
            Instant::now() < deadline,
            "the assessment {assessment_arn} never reported COMPLETE, last read {} {}",
            described.status,
            described.body
        );
        std::thread::sleep(ASSESSMENT_POLL_INTERVAL);
    }
}
