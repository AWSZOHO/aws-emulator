// SPDX-License-Identifier: CC0-1.0

//! The registry record of a HOOK a stack activated.
//!
//! The rule under test: **a Hook is a record of the account and Region, so a stack that
//! activates one puts that Hook in the CloudFormation extension registry under the type-name
//! alias the declaration states — a registry read resolves it for as long as the stack holding
//! it lives, and the registry's `TypeNotFoundException` (404, `The type '<TypeName>' cannot be
//! found.`) is reserved for a name no record stands behind.**
//!
//! Every row drives the emulator through its own wire: `CreateStack` to activate the Hook,
//! `DescribeType` and `ListTypes` to read the registry back, and `DeleteStack` to take the
//! Hook away again — so what is asserted is what a client verifying its Hook is active sees.
//!
//! The rows differ along what the rule generalises over: which of the two Hook types the
//! template declares (so which public Hook extension the activation is OF), the form of the
//! `Alias` the Hook's type name is, and whether the Hook is `ENABLED` or `DISABLED`
//! — `HookStatus` decides whether the Hook is INVOKED, not whether the registry holds it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{
    call, create_stack, member, refusal, router, settled_stack_status, xml_text, xml_texts,
    REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};

/// The modelled 404 of the registry, and the message it carries: `The type '<TypeName>' cannot
/// be found.` — fixed text with the requested type name as its only variable part.
const NOT_FOUND_CODE: &str = "TypeNotFoundException";

fn not_found_message(type_name: &str) -> String {
    format!("The type '{type_name}' cannot be found.")
}

/// One row: the Hook type a template declares, the alias it states, and whether the Hook is
/// enabled.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    resource_type: &'static str,
    /// The public Hook extension a resource of that type activates — what the activation's
    /// `OriginalTypeName` is.
    original_type_name: &'static str,
    alias: &'static str,
    hook_status: &'static str,
}

/// Source for `original_type_name`: the two Hook extensions Amazon Web Services publishes,
/// which the registry reports as public extensions of every account and Region
/// (`DescribeType(Type='HOOK', TypeName='AWS::Hooks::LambdaHook')`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Lambda Hook declaring its alias",
            stack_name: "registry-hook-lambda",
            resource_type: "AWS::CloudFormation::LambdaHook",
            original_type_name: "AWS::Hooks::LambdaHook",
            alias: "Private::Lambda::QueueGate",
            hook_status: "ENABLED",
        },
        Row {
            case: "a Guard Hook whose alias carries digits",
            stack_name: "registry-hook-guard",
            resource_type: "AWS::CloudFormation::GuardHook",
            original_type_name: "AWS::Hooks::GuardHook",
            alias: "Example::Ccgate::H0a1b2c3d4e",
            hook_status: "ENABLED",
        },
        Row {
            case: "a DISABLED Lambda Hook, which the registry holds all the same",
            stack_name: "registry-hook-disabled",
            resource_type: "AWS::CloudFormation::LambdaHook",
            original_type_name: "AWS::Hooks::LambdaHook",
            alias: "Private::Lambda::Dormant",
            hook_status: "DISABLED",
        },
    ]
}

/// The template one row deploys: the Hook, and the output publishing the registry ARN its type
/// documents (`Fn::GetAtt: HookArn`), which is the handle a client reads the Hook back by.
fn template(row: &Row) -> String {
    let mut properties = serde_json::Map::new();
    properties.insert("Alias".to_string(), Value::String(row.alias.to_string()));
    properties.insert(
        "ExecutionRole".to_string(),
        Value::String(EXECUTION_ROLE.to_string()),
    );
    properties.insert("FailureMode".to_string(), Value::String("FAIL".to_string()));
    properties.insert(
        "HookStatus".to_string(),
        Value::String(row.hook_status.to_string()),
    );
    properties.insert("TargetOperations".to_string(), json!(["RESOURCE"]));
    json!({
        "Resources": {
            "Hook": {
                "Type": row.resource_type,
                "Properties": Value::Object(properties),
            },
        },
        "Outputs": {
            "HookArn": {"Value": {"Fn::GetAtt": ["Hook", "HookArn"]}},
        },
    })
    .to_string()
}

/// The role every row states for its Hook's handler, which the activation records as the
/// version's `ExecutionRoleArn`.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/hook-execution";

async fn describe_type(
    router: &MultiServiceRouter,
    members: &[(String, String)],
) -> (u16, String) {
    call(router, "DescribeType", members).await
}

/// The ARN the registry publishes for an extension of this account and Region, spelled from
/// the published form rather than read from the crate.
fn hook_arn(type_name: &str) -> String {
    format!(
        "arn:aws:cloudformation:{REGION}:000000000000:type/hook/{name}",
        name = type_name.replace("::", "-"),
    )
}

/// A Hook a stack activated is in the registry under its own type name while the stack lives,
/// and gone from it once the stack is deleted.
#[tokio::test]
async fn a_hook_a_stack_activated_resolves_in_the_type_registry() {
    let router = router();
    for row in rows() {
        let case = row.case;

        // Before the stack: the registry holds no such Hook, which is the 404 this rule
        // reserves for a name nothing stands behind.
        let (status, body) = describe_type(
            &router,
            &[member("Type", "HOOK"), member("TypeName", row.alias)],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 before the Hook's stack exists, got {status} \
             with {body:?}"
        );
        assert_eq!(
            refusal(&body),
            (NOT_FOUND_CODE.to_string(), not_found_message(row.alias)),
            "case {case:?}: expected the registry's own 404 naming the type, got {body:?}"
        );

        let body = template(&row);
        let (status, created) = create_stack(&router, row.stack_name, &body, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStack to be accepted, got {status} with {created}"
        );
        let settled = settled_stack_status(case, &router, REGION, row.stack_name).await;
        assert_eq!(
            settled, "CREATE_COMPLETE",
            "case {case:?}: expected the Hook's stack to complete, got {settled:?}"
        );
        let (status, described) =
            call(&router, "DescribeStacks", &[member("StackName", row.stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeStacks to answer, got {status} with {described}"
        );
        let published = xml_texts(&described, "OutputValue")
            .into_iter()
            .next()
            .unwrap_or_default();
        let type_name = row.alias.to_string();
        assert_eq!(
            published,
            hook_arn(&type_name),
            "case {case:?}: expected the stack to publish the Hook's registry ARN, got \
             {published:?}"
        );

        // The registry resolves the Hook by its type name...
        let (status, read) = describe_type(
            &router,
            &[member("Type", "HOOK"), member("TypeName", &type_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the activated Hook to resolve, got {status} with {read:?}"
        );
        // ...as this account and Region's activation of the public Hook the declaration's type
        // activates: the local name is the alias, the public Hook is behind it, the activation
        // is in force, and the scope is this account's own.
        for (tag, expected) in [
            ("Type", Some("HOOK".to_string())),
            ("TypeName", Some(type_name.clone())),
            ("Visibility", Some("PRIVATE".to_string())),
            ("DeprecatedStatus", Some("LIVE".to_string())),
            (
                "OriginalTypeName",
                Some(row.original_type_name.to_string()),
            ),
            ("IsActivated", Some("true".to_string())),
        ] {
            let actual = xml_text(&read, tag);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected <{tag}> to be {expected:?}, got {actual:?} from {read:?}"
            );
        }
        // The ARN reported for what was described is the Hook's OWN registry ARN — the handle
        // the stack published for it — so a client hands the one it read off the stack straight
        // back to the registry.
        assert_eq!(
            xml_text(&read, "Arn").as_deref(),
            Some(hook_arn(&type_name).as_str()),
            "case {case:?}: expected the Hook's own registry ARN, got {read:?}"
        );
        // The publisher the activation names is the one the public Hook behind it is published
        // by: the two records cannot disagree about who published the extension.
        let (status, public_read) = describe_type(
            &router,
            &[
                member("Type", "HOOK"),
                member("TypeName", row.original_type_name),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the public Hook to resolve, got {status} with {public_read:?}"
        );
        assert_eq!(
            xml_text(&read, "PublisherId"),
            xml_text(&public_read, "PublisherId"),
            "case {case:?}: expected the activation to name the public Hook's publisher, got \
             {read:?}"
        );
        assert_eq!(
            xml_text(&read, "ConfigurationSchema"),
            xml_text(&public_read, "ConfigurationSchema"),
            "case {case:?}: expected the activation to report the public Hook's configuration \
             schema, got {read:?}"
        );

        // The same record is addressable by the ARN the stack published for the Hook.
        let (status, by_arn) = describe_type(&router, &[member("Arn", &published)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the Hook's own ARN to resolve, got {status} with {by_arn:?}"
        );
        assert_eq!(
            xml_text(&by_arn, "TypeName"),
            Some(type_name.clone()),
            "case {case:?}: expected the ARN to name the same Hook, got {by_arn:?}"
        );

        // A listing of what this account and Region's registry holds reports it too, so the
        // listing and the single read cannot disagree about which extensions exist.
        let (status, listed) = call(
            &router,
            "ListTypes",
            &[
                member("Visibility", "PRIVATE"),
                member("Type", "HOOK"),
                member("MaxResults", "100"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTypes to answer, got {status} with {listed:?}"
        );
        assert!(
            xml_texts(&listed, "TypeName").contains(&type_name),
            "case {case:?}: expected the listing to carry {type_name:?}, got {listed:?}"
        );

        // The version the activation installed is a version this registry holds.
        let (status, versions) = call(
            &router,
            "ListTypeVersions",
            &[member("Type", "HOOK"), member("TypeName", &type_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTypeVersions to answer, got {status} with {versions:?}"
        );
        assert_eq!(
            xml_texts(&versions, "Arn").len(),
            1,
            "case {case:?}: expected the one version the activation installed, got {versions:?}"
        );

        // The Hook exists because the stack created it, so deleting the stack takes it out of
        // the registry — the one case the recorded 404 is due in.
        let (status, deleted) = call(
            &router,
            "DeleteStack",
            &[member("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteStack to be accepted, got {status} with {deleted:?}"
        );
        wait_until_deleted(case, &router, row.stack_name).await;
        let (status, after) = describe_type(
            &router,
            &[member("Type", "HOOK"), member("TypeName", &type_name)],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 once the Hook's stack is deleted, got {status} \
             with {after:?}"
        );
        assert_eq!(
            refusal(&after),
            (NOT_FOUND_CODE.to_string(), not_found_message(&type_name)),
            "case {case:?}: expected the registry's own 404 naming the type, got {after:?}"
        );
    }
}

/// Wait until `stack` is DELETED: a deletion is due at an instant this service records, and a
/// stack it has finished deleting is one `DescribeStacks` either reports `DELETE_COMPLETE` for
/// or no longer reports by name at all. The CONDITION is what is waited for, under the
/// harness's own generous deadline.
async fn wait_until_deleted(case: &str, router: &MultiServiceRouter, stack: &str) {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if status != 200 || reported == "DELETE_COMPLETE" {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected {stack} to be deleted, last saw {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// A name no Hook of this account and Region is held under is still the registry's 404,
/// whichever way a request names it: the derived records resolve the Hooks a stack really
/// activated and nothing else.
#[tokio::test]
async fn a_hook_no_stack_activated_is_not_in_the_registry() {
    let router = router();
    let absent = "Private::Lambda::NeverDeclared";
    for (case, members) in [
        (
            "by type and type name",
            vec![member("Type", "HOOK"), member("TypeName", absent)],
        ),
        ("by the ARN such a Hook would carry", vec![member("Arn", &hook_arn(absent))]),
    ] {
        let (status, body) = describe_type(&router, &members).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} with {body:?}"
        );
        assert_eq!(
            xml_text(&body, "Code").as_deref(),
            Some(NOT_FOUND_CODE),
            "case {case:?}: expected the registry's own 404, got {body:?}"
        );
    }
}
