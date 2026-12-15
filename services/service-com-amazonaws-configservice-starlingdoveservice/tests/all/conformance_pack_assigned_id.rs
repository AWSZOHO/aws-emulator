// SPDX-License-Identifier: CC0-1.0

//! The identifier Config assigns a conformance pack, and the ARN that identifier is the
//! last segment of.
//!
//! The rule pinned here: a conformance pack Config deploys is assigned an id written as
//! the fixed text `conformance-pack-` followed by NINE base-36 characters (the digits
//! and the lowercase letters), DRAWN per pack rather than derived from anything the
//! request carries; `ConformancePackArn` is that id placed in
//! `arn:<partition>:config:<region>:<account>:conformance-pack/<ConformancePackName>/<id>`,
//! with the caller's Region and account and the pack's name verbatim; and because the id
//! is the pack's one externally visible handle, every read of the pack echoes it and a
//! redeploy of the same pack keeps it rather than minting another.
//!
//! `ConformancePackId` carries NO `@pattern` in the model — a plain string of 1..1024
//! characters (`smithy_query(query="shape", shape="ConformancePackId")`), as is the
//! 1..2048 `ConformancePackArn` — so the id's spelling is RECORDED BEHAVIOUR, which is
//! why the prefix and the width are written out here rather than read from the service's
//! own constants: this suite PINS them.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /`
//! through the same `MultiServiceRouter` the production router builds, using the
//! `Emulator` harness `config_setup_and_rule_loop` defines — over a TABLE of deployments
//! rather than one recorded call. The rows differ along the template deployed, the form
//! and the length of the pack's own name, and the Region the request is signed for.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::config_setup_and_rule_loop::Emulator;
use crate::conformance_pack_type_and_stack_identity::settled;
use crate::conformance_packs::{pack_from_body, rule_template, rules_template};

/// The fixed text a conformance pack's assigned id opens with, which is also the fixed
/// text the last segment of the pack's ARN opens with.
const ID_PREFIX: &str = "conformance-pack-";

/// How many drawn characters follow [`ID_PREFIX`]: NINE, the width the recorded wire
/// writes a conformance pack id at.
const ID_DRAWN_CHARS: usize = 9;

/// The published ceiling on a pack's own name: `ConformancePackName` is
/// `@length(1, 256)` with `@pattern ^[a-zA-Z][-a-zA-Z0-9]*$`
/// (`smithy_query(query="shape", shape="ConformancePackName")`).
const PACK_NAME_MAX_LENGTH: usize = 256;

/// Whether `value` is written the way Config writes the id it assigns a conformance
/// pack: the fixed prefix, then exactly [`ID_DRAWN_CHARS`] base-36 characters.
fn is_pack_id(value: &str) -> bool {
    value.strip_prefix(ID_PREFIX).is_some_and(|drawn| {
        drawn.chars().count() == ID_DRAWN_CHARS
            && drawn
                .chars()
                .all(|digit| digit.is_ascii_digit() || digit.is_ascii_lowercase())
    })
}

/// A conformance pack template written in JSON rather than YAML, declaring one Config
/// rule named `rule_name`.
fn json_template(rule_name: &str) -> String {
    json!({
        "Resources": {
            "OnlyRule": {
                "Type": "AWS::Config::ConfigRule",
                "Properties": {
                    "ConfigRuleName": rule_name,
                    "Source": {
                        "Owner": "AWS",
                        "SourceIdentifier": "S3_BUCKET_VERSIONING_ENABLED",
                    },
                },
            },
        },
    })
    .to_string()
}

/// Deploy the pack `name` from `template_body` and answer the `ConformancePackArn` the
/// deployment answered with.
async fn deployed_arn(case: &str, emulator: &Emulator, name: &str, template_body: &str) -> String {
    let created = emulator
        .ok("PutConformancePack", &pack_from_body(name, template_body))
        .await;
    assert_eq!(
        created.as_object().map(|members| members.len()),
        Some(1),
        "case {case:?}: the deployment answers the pack's ARN and nothing else, got {created}"
    );
    created["ConformancePackArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ConformancePackArn, got {created}"))
        .to_string()
}

/// Assert `arn` is the conformance pack ARN of the pack `name` in `region`, and answer
/// the id it ends in — which is the whole last segment, the id VERBATIM.
fn pack_id_of(case: &str, region: &str, name: &str, arn: &str) -> String {
    let prefix = emulator_server::emulator_arn(
        "config",
        region,
        &format!("conformance-pack/{name}/"),
    );
    let id = arn
        .strip_prefix(prefix.as_str())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an ARN opening with {prefix:?}, got {arn:?}")
        })
        .to_string();
    assert!(
        is_pack_id(&id),
        "case {case:?}: expected the ARN to end in {ID_PREFIX:?} and {ID_DRAWN_CHARS} \
         base-36 characters, got the id {id:?} in {arn:?}"
    );
    id
}

/// The one `DescribeConformancePacks` detail of the pack `name`.
async fn described(case: &str, emulator: &Emulator, name: &str) -> Value {
    let body = emulator
        .ok(
            "DescribeConformancePacks",
            &json!({ "ConformancePackNames": [name] }),
        )
        .await;
    let details = body["ConformancePackDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected ConformancePackDetails, got {body}"));
    let [detail] = details.as_slice() else {
        panic!("case {case:?}: expected exactly one pack named {name:?}, got {body}");
    };
    detail.clone()
}

/// One row of the table: the case, the Region the request is signed for, the pack's name
/// and the template it is deployed from.
type Row = (&'static str, &'static str, String, String);

/// The deployments this suite reads the assigned id of. The rows differ along the
/// template (one rule, several rules, a template written in JSON), the form and length of
/// the pack's name — the shortest a name may be, a mixed-case name carrying digits, and
/// one at the published ceiling — and the Region the ARN is minted in.
fn rows() -> Vec<Row> {
    vec![
        (
            "one Config rule, in the Region the request is signed for",
            "us-east-1",
            "alpha".to_string(),
            rule_template("only-rule"),
        ),
        (
            "a mixed-case name carrying digits, in another Region",
            "us-west-2",
            "Pack9-Mixed-Case".to_string(),
            rule_template("mixed-case-rule"),
        ),
        (
            "several Config rules in one template",
            "eu-west-1",
            "many-rule-pack".to_string(),
            rules_template(3),
        ),
        (
            "a template written in JSON",
            "ap-southeast-2",
            "json-pack".to_string(),
            json_template("json-rule"),
        ),
        (
            "the shortest name a pack may carry",
            "eu-central-1",
            "a".to_string(),
            rule_template("single-letter-pack-rule"),
        ),
        (
            "a name at the published ceiling",
            "us-east-1",
            format!("z{}", "y".repeat(PACK_NAME_MAX_LENGTH - 1)),
            rule_template("long-name-pack-rule"),
        ),
    ]
}

#[tokio::test]
async fn a_deployed_pack_is_assigned_an_id_of_the_recorded_shape_inside_its_arn() {
    for (case, region, name, template_body) in rows() {
        let emulator = Emulator::in_region(region);
        let arn = deployed_arn(case, &emulator, &name, &template_body).await;
        // The ARN is the pack's name verbatim and the assigned id, under the caller's
        // partition, Region and account; the id itself is of the shape Config writes one.
        let id = pack_id_of(case, region, &name, &arn);

        // The id is the pack's handle, so the reads echo it and the ARN character for
        // character — the configuration read and the status read alike.
        let detail = described(case, &emulator, &name).await;
        assert_eq!(
            (
                detail["ConformancePackId"].as_str(),
                detail["ConformancePackArn"].as_str(),
                detail["ConformancePackName"].as_str(),
            ),
            (Some(id.as_str()), Some(arn.as_str()), Some(name.as_str())),
            "case {case:?}: the pack is reported under the id and ARN it was assigned, got \
             {detail}"
        );
        let status = settled(case, &emulator, &name).await;
        assert_eq!(
            (
                status["ConformancePackId"].as_str(),
                status["ConformancePackArn"].as_str(),
            ),
            (Some(id.as_str()), Some(arn.as_str())),
            "case {case:?}: the status read echoes the same id and ARN, got {status}"
        );
    }
}

#[tokio::test]
async fn every_pack_is_assigned_its_own_drawn_id() {
    // One account holding several packs: each id is of the recorded shape and no two
    // packs share one, which is what an id DRAWN per pack rather than derived from the
    // request means. The rows differ only in the pack's name, so an id derived from the
    // name — or a counter — would show here.
    let emulator = Emulator::new();
    let mut ids = BTreeSet::new();
    let names: Vec<String> = (0..8).map(|index| format!("drawn-pack-{index}")).collect();
    for name in &names {
        let case = "every pack its own id";
        let arn = deployed_arn(case, &emulator, name, &rule_template("drawn-rule")).await;
        let id = pack_id_of(case, &emulator.region, name, &arn);
        assert!(
            ids.insert(id.clone()),
            "case {case:?}: the pack {name:?} was assigned the id {id:?} another pack already \
             holds, got {ids:?}"
        );
    }
    assert_eq!(
        ids.len(),
        names.len(),
        "expected one id per pack, got {ids:?}"
    );
}

#[tokio::test]
async fn a_redeploy_keeps_the_id_the_pack_was_assigned() {
    // `PutConformancePack` "is an idempotent API. Subsequent requests won't create a
    // duplicate resource if one was already created" (the operation's own model doc), so
    // a second call for a name this account already holds a pack for answers that pack's
    // ARN — the id is not re-minted. The rows differ along the template the redeploy
    // carries: the same one, and a different one.
    for (case, name, redeployed_with) in [
        (
            "a redeploy from the same template",
            "kept-id-pack",
            rule_template("drawn-rule"),
        ),
        (
            "a redeploy from a different template",
            "replaced-template-pack",
            rules_template(2),
        ),
    ] {
        let emulator = Emulator::new();
        let arn = deployed_arn(case, &emulator, name, &rule_template("drawn-rule")).await;
        let id = pack_id_of(case, &emulator.region, name, &arn);
        // The pack is in use until its deployment has settled, which is a CONDITION the
        // shared helper polls for rather than a span this case waits out.
        settled(case, &emulator, name).await;

        let redeployed = deployed_arn(case, &emulator, name, &redeployed_with).await;
        assert_eq!(
            redeployed, arn,
            "case {case:?}: a redeploy keeps the ARN and the id {id:?} the pack was assigned, \
             got {redeployed:?}"
        );
        let detail = described(case, &emulator, name).await;
        assert_eq!(
            detail["ConformancePackId"].as_str(),
            Some(id.as_str()),
            "case {case:?}: the redeployed pack is still read back under its own id, got {detail}"
        );
    }
}
