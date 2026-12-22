// SPDX-License-Identifier: CC0-1.0

//! An Amazon EC2 ARN whose resource that service no longer holds is a PER-RESOURCE failure
//! of the Resource Groups Tagging API, not a silent success.
//!
//! The rule under test: **for an ARN in a namespace whose owning service this emulator
//! resolves, a resource that service holds nothing under is reported in
//! `FailedResourcesMap` with THAT service's own error for an ARN it cannot resolve — its
//! code, its HTTP status and its own sentence — while the live ARNs of the same batch are
//! tagged.** `FailureInfo` carries "any valid error code returned by the Amazon Web Services
//! service that hosts the resource that the ARN key represents" beside "the HTTP status code
//! of the common error" and "the error message that accompanies the failure"
//! (`smithy_query(query="shape",shape="FailureInfo")`), and `TagResources` /
//! `UntagResources` answer HTTP 200 with that map, so a batch mixing a live and an absent
//! resource is a partial success rather than a whole-batch error.
//!
//! What EC2 answers there is its tag plane's ONE refusal for a resource it holds nothing
//! under, `InvalidID`, whatever kind the ARN names: this API hands that plane an opaque
//! resource, not the typed id member (`VpcId`, `SubnetId`) a request of EC2's own tagging
//! calls carries, so the kind's `Invalid<Kind>ID.NotFound` — the refusal its own `CreateTags`
//! answers for the very same id — is not the one reported here. The second test below pins
//! both halves of that against each other.
//!
//! Two consequences nothing else pins follow from it, and both are asserted here: the live
//! resource of the same batch really is tagged — EC2's own `DescribeTags` reports the pairs —
//! and the absent ARN never enters this API's index, so no later `GetResources` reports it.
//!
//! `ec2_native_tags_meet_the_tagging_api.rs` pins the write onto a resource that EXISTS. Two
//! crates have to agree for any of it to hold, so the suite mounts BOTH services on one
//! engine (`crate::ec2_tagging_wire`), the way the emulator runs them. It lives in this crate,
//! which links the owning service as a dependency of its own resolution, rather than in the
//! router's test target, which links every service crate and has to stay inside the link
//! budget.
//!
//! The rows span the resource kinds EC2 holds a tag set for — five kinds whose ids EC2 mints
//! in different prefixes and whose not-found refusals it words differently — and the second
//! test widens them with a value that is no id of any taggable kind at all.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_tagging_wire::{
    arn, described_tags, ec2_call, ec2_ok, elements, emulator, expected, p, selected, tag_map,
    tagging_ok, REGION,
};
use crate::elb_tagged_resource_index::require;

/// One EC2 resource kind: how a resource of it is created and deleted, and the refusal that
/// service answers once its id names nothing.
struct Row {
    case: &'static str,
    /// The `ResourceType` an EC2 ARN of this kind carries, as that service's own tag report
    /// spells it.
    kind: &'static str,
    /// The operation EC2 deletes a resource of this kind with, and the member it names it by.
    delete: (&'static str, &'static str),
    /// The error code EC2's OWN tagging call answers for an id of this kind it holds no
    /// resource for, where the request names the typed id itself. Source: that service's
    /// refusal for the id, which its `CreateTags` and `DeleteTags` answer — the second test
    /// below reads it back off that operation rather than trusting this column.
    code: &'static str,
    /// How that service names the resource inside the sentence it words that refusal with,
    /// `The <named> '<id>' does not exist`.
    named: &'static str,
}

/// The rows: five kinds EC2 holds a tag set for, each created and then deleted through that
/// service's own operations, so the ARN is well formed and names nothing.
const ROWS: &[Row] = &[
    Row {
        case: "a VPC created and then deleted",
        kind: "vpc",
        delete: ("DeleteVpc", "VpcId"),
        code: "InvalidVpcID.NotFound",
        named: "vpc ID",
    },
    Row {
        case: "an internet gateway created and then deleted",
        kind: "internet-gateway",
        delete: ("DeleteInternetGateway", "InternetGatewayId"),
        code: "InvalidInternetGatewayID.NotFound",
        named: "internetGateway ID",
    },
    Row {
        case: "a subnet created and then deleted",
        kind: "subnet",
        delete: ("DeleteSubnet", "SubnetId"),
        code: "InvalidSubnetID.NotFound",
        named: "subnet ID",
    },
    Row {
        case: "a security group created and then deleted",
        kind: "security-group",
        delete: ("DeleteSecurityGroup", "GroupId"),
        code: "InvalidGroup.NotFound",
        named: "security group",
    },
    Row {
        case: "a route table created and then deleted",
        kind: "route-table",
        delete: ("DeleteRouteTable", "RouteTableId"),
        code: "InvalidRouteTableID.NotFound",
        named: "routeTable ID",
    },
];

/// The code EC2's TAG PLANE answers for a resource it holds nothing under, whichever kind
/// the ARN names — the one this API reports, because an ARN reaches that plane as an opaque
/// resource. Source: that service's own refusal for an ARN it cannot resolve
/// (`ec2::state::unresolvable_tagged_arn`).
const TAG_PLANE_CODE: &str = "InvalidID";

/// The sentence that refusal carries, whose only variable part is the resource the ARN named.
fn tag_plane_sentence(resource_id: &str) -> String {
    format!("The ID '{resource_id}' is not valid")
}

/// One row's two resources: the one EC2 still holds, and the one it no longer does.
struct Pair {
    live_id: String,
    live_arn: String,
    absent_id: String,
    absent_arn: String,
}

/// The estate: for every [`ROWS`] kind, one resource EC2 holds and one it has deleted.
struct Estate {
    router: MultiServiceRouter,
    pairs: Vec<Pair>,
}

impl Estate {
    /// Create two resources of each kind and delete the second through EC2's own operation.
    async fn create(case: &str) -> Self {
        let router = emulator();
        // The VPC the subnets, groups and route tables below live in; it is never deleted, so
        // every live resource of the estate stays resolvable.
        let host = require(
            &ec2_ok(&router, case, "CreateVpc", &[p("CidrBlock", "10.90.0.0/16")]).await,
            "vpcId",
        );

        let mut pairs: Vec<Pair> = Vec::with_capacity(ROWS.len());
        for row in ROWS {
            let live_id = create_one(&router, case, row.kind, &host, 0).await;
            let absent_id = create_one(&router, case, row.kind, &host, 1).await;
            let (action, member) = row.delete;
            ec2_ok(&router, row.case, action, &[p(member, &absent_id)]).await;
            pairs.push(Pair {
                live_arn: arn(row.kind, &live_id),
                absent_arn: arn(row.kind, &absent_id),
                live_id,
                absent_id,
            });
        }
        Self { router, pairs }
    }
}

/// One resource of `kind`, created through EC2's OWN operation for it and its id read out of
/// that operation's answer rather than guessed. `nth` separates the two resources of a kind
/// along the members EC2 requires to differ.
async fn create_one(
    router: &MultiServiceRouter,
    case: &str,
    kind: &str,
    host_vpc: &str,
    nth: u8,
) -> String {
    match kind {
        "vpc" => require(
            &ec2_ok(
                router,
                case,
                "CreateVpc",
                &[p("CidrBlock", &format!("10.{}.0.0/16", 91 + u16::from(nth)))],
            )
            .await,
            "vpcId",
        ),
        "internet-gateway" => require(
            &ec2_ok(router, case, "CreateInternetGateway", &[]).await,
            "internetGatewayId",
        ),
        "subnet" => require(
            &ec2_ok(
                router,
                case,
                "CreateSubnet",
                &[
                    p("VpcId", host_vpc),
                    p("CidrBlock", &format!("10.90.{}.0/24", 1 + nth)),
                    p("AvailabilityZone", &format!("{REGION}a")),
                ],
            )
            .await,
            "subnetId",
        ),
        "security-group" => require(
            &ec2_ok(
                router,
                case,
                "CreateSecurityGroup",
                &[
                    p("VpcId", host_vpc),
                    p("GroupName", &format!("absent-arn-probe-{nth}")),
                    p("GroupDescription", "a group this suite tags or deletes"),
                ],
            )
            .await,
            "groupId",
        ),
        "route-table" => require(
            &ec2_ok(router, case, "CreateRouteTable", &[p("VpcId", host_vpc)]).await,
            "routeTableId",
        ),
        other => panic!("case {case:?}: the suite creates no {other}"),
    }
}

/// The sentence EC2 words its not-found refusal for one id of `row`'s kind with.
fn sentence(row: &Row, resource_id: &str) -> String {
    format!("The {} '{resource_id}' does not exist", row.named)
}

/// One `FailedResourcesMap` as `ARN -> (StatusCode, ErrorCode, ErrorMessage)`.
fn failures(case: &str, answered: &Value) -> BTreeMap<String, (i64, String, String)> {
    answered["FailedResourcesMap"]
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: no FailedResourcesMap in {answered}"))
        .iter()
        .map(|(failed_arn, info)| {
            (
                failed_arn.clone(),
                (
                    info["StatusCode"]
                        .as_i64()
                        .unwrap_or_else(|| panic!("case {case:?}: no StatusCode in {info}")),
                    info["ErrorCode"].as_str().unwrap_or_default().to_string(),
                    info["ErrorMessage"].as_str().unwrap_or_default().to_string(),
                ),
            )
        })
        .collect()
}

/// THE RULE: the absent ARN of a batch is its own `FailedResourcesMap` entry carrying the
/// refusal EC2's tag plane answers for an ARN it cannot resolve — its code, its status and its
/// sentence — the live ARN beside it is tagged on EC2's own tag set, and the absent one never
/// enters this API's index.
#[tokio::test]
async fn an_absent_ec2_arn_fails_per_resource_while_the_live_one_is_tagged() {
    let estate = Estate::create("the EC2 estate half of which is deleted").await;

    for (row, pair) in ROWS.iter().zip(&estate.pairs) {
        let written = [("Batch", "partial"), ("Owner", "")];
        for operation in ["TagResources", "UntagResources"] {
            let request = if operation == "TagResources" {
                json!({
                    "ResourceARNList": [&pair.live_arn, &pair.absent_arn],
                    "Tags": tag_map(&written),
                })
            } else {
                json!({
                    "ResourceARNList": [&pair.live_arn, &pair.absent_arn],
                    "TagKeys": ["Batch"],
                })
            };
            let answered = tagging_ok(&estate.router, row.case, operation, request).await;
            let got = failures(row.case, &answered);
            let want: BTreeMap<String, (i64, String, String)> = [(
                pair.absent_arn.clone(),
                (
                    400,
                    TAG_PLANE_CODE.to_string(),
                    tag_plane_sentence(&pair.absent_id),
                ),
            )]
            .into_iter()
            .collect();
            assert_eq!(
                got, want,
                "case {:?} over {operation}: expected the absent resource alone to fail with \
                 {want:?}, got {got:?}",
                row.case
            );

            // The live resource of the same batch really was written: EC2's own tag report is
            // where the one tag set lives, so that is what is read back.
            let left: &[(&str, &str)] = if operation == "TagResources" {
                &[("Batch", "partial"), ("Owner", "")]
            } else {
                &[("Owner", "")]
            };
            let reported = described_tags(&estate.router, row.case, &pair.live_id).await;
            assert_eq!(
                reported,
                expected(left),
                "case {:?} over {operation}: expected EC2 to report {:?} for the live {}, got \
                 {reported:?}",
                row.case,
                expected(left),
                pair.live_arn
            );

            // And the absent ARN is in no answer of this API: a failed ARN is never indexed.
            let page = tagging_ok(
                &estate.router,
                row.case,
                "GetResources",
                json!({ "ResourceARNList": [&pair.absent_arn] }),
            )
            .await;
            let found = selected(row.case, &page);
            assert!(
                found.is_empty(),
                "case {:?} over {operation}: expected GetResources to report nothing for the \
                 absent {}, got {found:?}",
                row.case,
                pair.absent_arn
            );
        }
    }
}

/// THE RULE names the refusal EC2's TAG PLANE answers for an ARN it cannot resolve, which is
/// told apart here from the refusal that service's own `CreateTags` answers for the very same
/// id: the entry carries `InvalidID` for every unresolvable resource, while the typed call
/// states the kind's own `Invalid<Kind>ID.NotFound` for an id of a kind EC2 publishes and the
/// same `InvalidID` for a value that is no issued id at all.
#[tokio::test]
async fn the_entry_states_the_tag_planes_refusal_not_the_typed_calls() {
    let case = "the refusal each surface words";
    let estate = Estate::create(case).await;

    // Every absent id of the estate, with the code EC2's own typed call answers for it, plus
    // two values EC2 mints no resource of any kind under: one that is no id at all, and one in
    // a long form above the one EC2 issues ids in (that form carries a leading `0`, so a
    // 17-digit value above it is hand-written). Those two are no kind's id, so the typed call
    // words them the same way the tag plane words every unresolvable resource.
    let mut probes: Vec<(String, String, &'static str, String)> = estate
        .pairs
        .iter()
        .zip(ROWS)
        .map(|(pair, row)| {
            (
                pair.absent_id.clone(),
                arn(row.kind, &pair.absent_id),
                row.code,
                sentence(row, &pair.absent_id),
            )
        })
        .collect();
    probes.push((
        "not-a-resource-id".to_string(),
        arn("instance", "not-a-resource-id"),
        TAG_PLANE_CODE,
        tag_plane_sentence("not-a-resource-id"),
    ));
    probes.push((
        "vpc-b1c2d3e4f5a697889".to_string(),
        arn("vpc", "vpc-b1c2d3e4f5a697889"),
        TAG_PLANE_CODE,
        tag_plane_sentence("vpc-b1c2d3e4f5a697889"),
    ));

    for (resource_id, probe_arn, typed_code, typed_sentence) in probes {
        // What EC2's own TYPED tagging call answers for the id, as the HTTP status and the
        // `<Code>` / `<Message>` of its error document.
        let (status, refused) = ec2_call(
            &estate.router,
            "CreateTags",
            &[
                p("ResourceId.1", &resource_id),
                p("Tag.1.Key", "Batch"),
                p("Tag.1.Value", "partial"),
            ],
        )
        .await;
        // Read through the list reader, which decodes the entities an XML serializer escapes,
        // so the sentence is compared as the service wrote it rather than as the document
        // spells it.
        let owners_code = elements(&refused, "Code")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {resource_id:?}: no <Code> in {refused}"));
        let owners_message = elements(&refused, "Message")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {resource_id:?}: no <Message> in {refused}"));
        assert_eq!(
            (status, owners_code.as_str(), owners_message.as_str()),
            (400, typed_code, typed_sentence.as_str()),
            "case {resource_id:?}: expected the typed call to answer {typed_code} with \
             {typed_sentence:?}, got {refused}"
        );

        let answered = tagging_ok(
            &estate.router,
            &resource_id,
            "TagResources",
            json!({
                "ResourceARNList": [&probe_arn],
                "Tags": tag_map(&[("Batch", "partial")]),
            }),
        )
        .await;
        let got = failures(&resource_id, &answered);
        let want: BTreeMap<String, (i64, String, String)> = [(
            probe_arn.clone(),
            (
                400,
                TAG_PLANE_CODE.to_string(),
                tag_plane_sentence(&resource_id),
            ),
        )]
        .into_iter()
        .collect();
        assert_eq!(
            got, want,
            "case {resource_id:?}: expected the per-resource failure to carry the refusal EC2's \
             tag plane answers for an ARN it cannot resolve, {want:?}, got {got:?}"
        );
    }
}

/// THE RULE holds per RESOURCE, so one batch naming every live and every absent ARN of the
/// estate fails exactly the absent ones and tags every live one.
#[tokio::test]
async fn one_batch_fails_only_the_absent_arns_of_every_kind() {
    let case = "one batch over every kind";
    let estate = Estate::create(case).await;

    let mut addressed: Vec<String> = Vec::with_capacity(estate.pairs.len() * 2);
    for pair in &estate.pairs {
        addressed.push(pair.live_arn.clone());
        addressed.push(pair.absent_arn.clone());
    }

    let answered = tagging_ok(
        &estate.router,
        case,
        "TagResources",
        json!({ "ResourceARNList": &addressed, "Tags": tag_map(&[("Batch", "whole")]) }),
    )
    .await;
    let failed: Vec<String> = failures(case, &answered).into_keys().collect();
    let mut want: Vec<String> = estate
        .pairs
        .iter()
        .map(|pair| pair.absent_arn.clone())
        .collect();
    want.sort();
    assert_eq!(
        failed, want,
        "case {case:?}: expected exactly the absent ARNs to fail, got {failed:?}"
    );

    // Every live resource of the batch carries the tag, and this API reports exactly those.
    for (row, pair) in ROWS.iter().zip(&estate.pairs) {
        let reported = described_tags(&estate.router, row.case, &pair.live_id).await;
        assert_eq!(
            reported,
            expected(&[("Batch", "whole")]),
            "case {:?}: expected the live {} to carry the batch's tag, got {reported:?}",
            row.case,
            pair.live_arn
        );
    }
    let page = tagging_ok(
        &estate.router,
        case,
        "GetResources",
        json!({ "TagFilters": [{ "Key": "Batch", "Values": ["whole"] }] }),
    )
    .await;
    let found = selected(case, &page);
    let mut live: Vec<String> = estate
        .pairs
        .iter()
        .map(|pair| pair.live_arn.clone())
        .collect();
    live.sort();
    assert_eq!(
        found, live,
        "case {case:?}: expected the tag query to discover the live resources alone, got \
         {found:?}"
    );
}
