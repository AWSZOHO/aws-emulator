// SPDX-License-Identifier: CC0-1.0

//! The `tags` map's declared bound on the creates of Batch's own control plane that no other
//! suite weighs — driven end to end over the restJson1 wire this service speaks.
//!
//! The RULE asserted here: **every `tags` member of this service targets the one
//! `TagrisTagsMap`, declared `@length(min: 1, max: 50)`, and every operation of Batch's own
//! plane declares exactly `ClientException` (HTTP 400) and `ServerException` (HTTP 500)
//! (`smithy_query(query="operation",operation="CreateJobQueue,RegisterJobDefinition,
//! CreateSchedulingPolicy,CreateServiceEnvironment")`), so a map past that maximum is refused by
//! EVERY create whose map Batch's own frontend weighs — not only the one a refusal was recorded
//! for — as the modelled `ClientException`, stating the count rule inside that frontend's
//! envelope over the id that same response reports, with nothing created; a map AT the maximum
//! is accepted, stored whole, and reported by both the resource kind's own reader and
//! `ListTagsForResource`.**
//!
//! Why it matters: a client branches on the error code, and an SDK built from this model cannot
//! match a shape the operation's error set does not declare — a refusal under any other code
//! reaches it as an unmodelled failure rather than as the client fault it is, so tag-limit
//! handling never runs, and the envelope's sentence is the only place the violated constraint is
//! named.
//!
//! The rows are the creates the rule reaches that nothing else asserts: `CreateJobQueue`,
//! `RegisterJobDefinition`, `CreateSchedulingPolicy` and `CreateServiceEnvironment`, each
//! carrying the map one, two and fifty entries past the maximum. The creates this rule reaches
//! that ARE already asserted are deliberately not repeated here: `CreateComputeEnvironment` is
//! `control_plane_input_contracts`'s, and the consumable-resource plane's create — whose map the
//! TAGGING layer weighs instead, under its own code and its own sentence about the resultant set
//! (`src/service.rs`'s `TAG_LAYER_JUDGED_OPERATIONS`) — is `tag_ceiling_refusal_layer`'s, beside
//! the tagging endpoint's own write.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state::{self, limits};

use crate::job_lifecycle::{
    arn, compute_environment, container_properties, error_code, error_message, Batch,
};
use crate::refusal_contract::enveloped;
use crate::resource_tags::{listed, tags_body};

/// The modelled client fault every operation of Batch's own plane declares, written out as the
/// literal a client branches on rather than taken from the crate's constant.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The header AWS reports a response's own request id in, which is the id an enveloped refusal
/// of this frontend states in its message as well.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The only `ServiceEnvironmentType` the model declares
/// (`smithy_query(query="shape", shape="ServiceEnvironmentType")`).
const ENVIRONMENT_TYPE: &str = "SAGEMAKER_TRAINING";

/// `count` distinct tags, as the `tags` member of a request — built through the one map builder
/// this target shares (`resource_tags::tags_body`).
fn many_tags(count: usize) -> Value {
    tags_body(
        &(0..count)
            .map(|index| (format!("key-{index}"), format!("value-{index}")))
            .collect::<Vec<(String, String)>>(),
    )
}

/// Builds one row's create request for a resource called `name`, carrying `tags`.
type TaggedCreateBody = Box<dyn Fn(&str, Value) -> Value>;

/// Builds one row's describe request for a resource called `name`.
type DescribeBody = Box<dyn Fn(&str) -> Value>;

/// One create of Batch's own control plane that takes a `tags` map: how to call it, how its
/// answer names the resource it minted, and how to read that resource back.
struct TaggedCreate {
    /// What the row varies; named in every assertion.
    label: &'static str,
    uri: &'static str,
    body: TaggedCreateBody,
    /// The output member the minted ARN arrives on.
    arn_member: &'static str,
    /// The reader of this resource kind: its route, its request for `name`, and the path into
    /// its answer at which that kind's record lives.
    describe_route: &'static str,
    describe: DescribeBody,
    record_at: &'static [&'static str],
}

/// The value at `path` in `body`, where a numeric step indexes a list.
fn value_at(body: &Value, path: &[&str]) -> Value {
    let mut at = body;
    for step in path {
        at = match step.parse::<usize>() {
            Ok(index) => &at[index],
            Err(_) => &at[*step],
        };
    }
    at.clone()
}

/// The creates this suite owns, with the compute environment the job-queue row orders over
/// created first.
async fn tagged_creates(batch: &Batch) -> Vec<TaggedCreate> {
    let environment = compute_environment(batch, "tag-bound-ordered-env").await;
    vec![
        TaggedCreate {
            label: "CreateJobQueue",
            uri: "/v1/createjobqueue",
            body: Box::new(move |name, tags| {
                json!({
                    "jobQueueName": name,
                    "priority": 1,
                    "computeEnvironmentOrder": [
                        {"order": 1, "computeEnvironment": environment.clone()},
                    ],
                    "tags": tags,
                })
            }),
            arn_member: "jobQueueArn",
            describe_route: "/v1/describejobqueues",
            describe: Box::new(|name| json!({"jobQueues": [name]})),
            record_at: &["jobQueues", "0"],
        },
        TaggedCreate {
            label: "RegisterJobDefinition",
            uri: "/v1/registerjobdefinition",
            body: Box::new(|name, tags| {
                json!({
                    "jobDefinitionName": name,
                    "type": "container",
                    "containerProperties": container_properties(),
                    "tags": tags,
                })
            }),
            arn_member: "jobDefinitionArn",
            describe_route: "/v1/describejobdefinitions",
            describe: Box::new(|name| json!({"jobDefinitionName": name})),
            record_at: &["jobDefinitions", "0"],
        },
        TaggedCreate {
            label: "CreateSchedulingPolicy",
            uri: "/v1/createschedulingpolicy",
            body: Box::new(|name, tags| json!({"name": name, "tags": tags})),
            arn_member: "arn",
            describe_route: "/v1/describeschedulingpolicies",
            // This reader resolves ARNs rather than names, and the ARN a policy of this
            // account and region is minted under is built from its name.
            describe: Box::new(|name| json!({"arns": [arn(&format!("scheduling-policy/{name}"))]})),
            record_at: &["schedulingPolicies", "0"],
        },
        TaggedCreate {
            label: "CreateServiceEnvironment",
            uri: "/v1/createserviceenvironment",
            body: Box::new(|name, tags| {
                json!({
                    "serviceEnvironmentName": name,
                    "serviceEnvironmentType": ENVIRONMENT_TYPE,
                    "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "NUM_INSTANCES"}],
                    "tags": tags,
                })
            }),
            arn_member: "serviceEnvironmentArn",
            describe_route: "/v1/describeserviceenvironments",
            describe: Box::new(|name| json!({"serviceEnvironments": [name]})),
            record_at: &["serviceEnvironments", "0"],
        },
    ]
}

/// RULE: a `tags` map past the declared maximum is refused by every one of these creates with
/// the modelled `ClientException`, stating the count rule inside Batch's frontend envelope over
/// the id that same response reports, and the refused call creates nothing.
#[tokio::test]
async fn a_tag_map_past_the_maximum_is_the_modelled_client_fault_on_every_create_batch_weighs() {
    let batch = Batch::new();
    let sentence = state::tag_count_message();

    for create in tagged_creates(&batch).await {
        let kind = create.label.to_lowercase();
        // How far past the maximum the map goes: one over, two over, and twice the maximum.
        for count in [
            limits::MAX_TAGS_PER_RESOURCE + 1,
            limits::MAX_TAGS_PER_RESOURCE + 2,
            limits::MAX_TAGS_PER_RESOURCE * 2,
        ] {
            let case = format!("{} carrying {count} tags", create.label);
            let name = format!("tag-bound-{kind}-{count}");
            let (status, headers, refused) = batch
                .send_reported(
                    "POST",
                    create.uri,
                    Some((create.body)(&name, many_tags(count))),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                CLIENT_EXCEPTION,
                "case {case:?}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
            );
            let stated = error_message(&refused);
            let (detail, request_id) = enveloped(&case, &stated);
            assert_eq!(
                detail, sentence,
                "case {case:?}: expected the envelope to state {sentence:?}, got {stated:?}"
            );
            // The envelope names the call it is answering, which is the call this very
            // response reports: one id for one request, not two.
            let reported = headers
                .get(REQUEST_ID_HEADER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            assert_eq!(
                request_id, reported,
                "case {case:?}: expected the envelope to name the request this response \
                 reports, got {request_id:?} in the message and {reported:?} in the header"
            );
            // The refusal creates nothing: the kind's own reader either reports no such
            // record, or refuses the lookup outright.
            let (status, described) = batch
                .call(create.describe_route, (create.describe)(&name))
                .await;
            assert!(
                status != 200 || value_at(&described, create.record_at).is_null(),
                "case {case:?}: a refused create must store nothing, got {status} {described}"
            );
        }
    }
}

/// RULE (the other side of the same bound): a `tags` map AT the declared maximum is accepted by
/// every one of these creates, stored whole, and reported by both the kind's own reader and
/// `ListTagsForResource` — so what is refused above is the bound and not the member.
#[tokio::test]
async fn a_tag_map_at_the_maximum_is_stored_and_reported_by_every_reader() {
    let batch = Batch::new();

    for create in tagged_creates(&batch).await {
        let kind = create.label.to_lowercase();
        let case = format!(
            "{} carrying {} tags",
            create.label,
            limits::MAX_TAGS_PER_RESOURCE
        );
        let name = format!("tag-bound-{kind}-at-maximum");
        let at_maximum = many_tags(limits::MAX_TAGS_PER_RESOURCE);
        let created = batch
            .ok(create.uri, (create.body)(&name, at_maximum.clone()))
            .await;
        let resource_arn = created[create.arn_member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the minted {:?}, got {created}",
                    create.arn_member
                )
            })
            .to_string();

        let stored = listed(&batch, &case, &resource_arn).await;
        assert_eq!(
            stored.len(),
            limits::MAX_TAGS_PER_RESOURCE,
            "case {case:?}: expected {} stored tags, got {stored:?}",
            limits::MAX_TAGS_PER_RESOURCE
        );

        let described = batch
            .ok(create.describe_route, (create.describe)(&name))
            .await;
        let mut tags_at = create.record_at.to_vec();
        tags_at.push("tags");
        assert_eq!(
            value_at(&described, &tags_at),
            at_maximum,
            "case {case:?}: expected the kind's own reader to report the submitted tags, got \
             {described}"
        );
    }
}
