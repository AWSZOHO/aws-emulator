// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for what an account holding NO HyperPod cluster is answered when a
//! request addresses a cluster: the same sentences an account holding one is answered, and no
//! exception class in any of them.
//!
//! RULE: the class a refusal was raised under travels in the response's error-code field
//! alone, so the MESSAGE of a cluster lookup that resolved nothing is the condition's own
//! sentence and nothing else — the fixed `Specified cluster not found` for a cluster addressed
//! by ARN, whatever the account's cluster directory happens to hold, and the sentence naming
//! the identifier the request carried for one addressed by NAME. The directory's state is not
//! part of any of these sentences: an account that never created a cluster is answered exactly
//! what an account holding clusters is, which is the `cluster_lookup_refusal_sentence` suite's
//! table and whose helpers these rows reuse.
//!
//! Why it matters on the wire: SageMaker reuses the one code `ResourceNotFound` for every
//! missing subject, so a client tells "no such cluster" from "no such node" by the MESSAGE. A
//! sentence carrying a class name in front of it matches neither an equality nor a prefix test
//! against the service's sentence, so such a client falls through to generic error handling;
//! worse, a leaked class name is a shape AWS documents nowhere, so an operator reading the log
//! chases an error that does not exist.
//!
//! The rows span what the rule generalises over: the operation resolving the reference, the
//! identifier's FORM, and — within the ARN form — the partition, the Region, the account and
//! the shape of the 12-character cluster id, none of which the wording may vary with.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! on the harness the `inference_deployment_lifecycle` suite stands up, against an emulator
//! nothing was created in.

use serde_json::json;

use crate::cluster_lookup_refusal_sentence::{
    assert_refused, cluster_operations, CLUSTER_NODE_NOT_FOUND, CLUSTER_NOT_FOUND,
};
use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};

/// The region every call below signs for.
const REGION: &str = "us-east-1";

/// A well-formed `NodeId` (pattern `^i-[a-f0-9]{8}(?:[a-f0-9]{9})?$`), so the node half of a
/// reference is well formed and only the cluster half can be at fault.
const NODE: &str = "i-0123456789abcdef0";

/// THE RULE for the ARN form: an account whose directory holds no cluster at all answers the
/// condition's fixed sentence ALONE — no class in front of it — whatever partition, Region,
/// account or cluster id the ARN carries and whichever operation resolves it.
#[tokio::test]
async fn an_empty_directory_answers_an_arn_the_condition_alone() {
    let emulator = Emulator::new();

    // Rows differ along every part of the ARN the pattern leaves free
    // (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/[a-z0-9]{12}$`, smithy_query
    // query="operation" operation="AttachClusterNodeVolume"): the partition, the Region, the
    // account and the 12-character cluster id.
    let rows: Vec<(&str, String)> = vec![
        (
            "an id nothing holds",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:cluster/0a1b2c3d4e5f"),
        ),
        (
            "an all-digit id",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:cluster/000000000000"),
        ),
        (
            "an ARN of another Region",
            format!("arn:aws:sagemaker:eu-west-1:{ACCOUNT}:cluster/abcdef012345"),
        ),
        (
            "an ARN of another account",
            format!("arn:aws:sagemaker:{REGION}:210987654321:cluster/9f8e7d6c5b4a"),
        ),
        (
            "an ARN of another partition",
            format!("arn:aws-us-gov:sagemaker:us-gov-west-1:{ACCOUNT}:cluster/beefbeefbeef"),
        ),
    ];

    for (case, identifier) in rows {
        for (operation, body) in cluster_operations(&identifier) {
            assert_refused(&emulator, case, operation, &body, CLUSTER_NOT_FOUND).await;
        }
    }
}

/// THE RULE's other forms, against the same empty directory: the NAME form still names the
/// identifier the request carried, a node reference still states the node lookup's own
/// sentence, and a cluster that is merely a request PARAMETER is still refused the condition
/// alone — none of them framed by a class either.
#[tokio::test]
async fn an_empty_directory_changes_no_other_sentence_of_the_cluster_plane() {
    let emulator = Emulator::new();
    let absent_arn = format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:cluster/0a1b2c3d4e5f");

    // `ClusterName` is `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$` (smithy_query query="operation"
    // operation="DescribeCluster"), so the shortest name, the longest one, a digit-leading one
    // and a mixed-case one stand for its shape.
    let longest = format!("c{}", "a".repeat(62));
    let names: Vec<(&str, String)> = vec![
        ("the shortest name", "c".to_string()),
        ("the longest name", longest),
        ("a digit-leading name", "9thcluster".to_string()),
        ("a mixed-case name", "Absent-Cluster-9".to_string()),
    ];
    for (case, identifier) in names {
        let expected = format!("Cluster with name {identifier} not found");
        for (operation, body) in cluster_operations(&identifier) {
            assert_refused(&emulator, case, operation, &body, &expected).await;
        }
    }

    // A node REFERENCE whose cluster half resolves to nothing: the node reader resolves the
    // whole reference, so what it could not find is a node, under the node lookup's own
    // sentence — whichever half was wrong and however empty the directory is.
    for (case, body) in [
        (
            "the reader, a cluster ARN nothing resolves",
            json!({ "ClusterName": &absent_arn, "NodeId": NODE }),
        ),
        (
            "the reader, a cluster name nothing resolves",
            json!({ "ClusterName": "no-such-cluster", "NodeId": NODE }),
        ),
        (
            "the reader, a logical id of a cluster nothing resolves",
            json!({ "ClusterName": &absent_arn, "NodeLogicalId": "no-such-node" }),
        ),
    ] {
        assert_refused(
            &emulator,
            case,
            "DescribeClusterNode",
            &body,
            CLUSTER_NODE_NOT_FOUND,
        )
        .await;
    }

    // The cluster as a request PARAMETER of an operation whose subject hangs off it: the
    // scheduling policy's create models no not-found of its own, so an unresolvable cluster
    // fails its documented precondition — the condition's sentence alone, under
    // `ValidationException`, with no class framing it either.
    let (status, refused) = emulator
        .call(
            "CreateClusterSchedulerConfig",
            &json!({ "Name": "orphan", "ClusterArn": &absent_arn, "SchedulerConfig": {} }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case the cluster as a parameter: expected 400 ValidationException, got {status} with \
         {refused}"
    );
    let reported = message(&refused);
    assert_eq!(
        reported, CLUSTER_NOT_FOUND,
        "case the cluster as a parameter: expected {CLUSTER_NOT_FOUND:?}, got {reported:?}"
    );
}
