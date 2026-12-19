// SPDX-License-Identifier: CC0-1.0

//! The container-definition members the TASK's own network namespace owns, driven end to end
//! over HTTP through `RegisterTaskDefinition` and the read of the revision it mints.
//!
//! Two rules, both about what a container may ask for of the namespace its task runs in:
//!
//! 1. under `awsvpc` "the task is allocated an elastic network interface"
//!    (`RegisterTaskDefinition$networkMode`), so the `/etc/hosts` entries, the resolvers and the
//!    hostname written into that namespace belong to the TASK and no container may state its own
//!    — `ContainerDefinition$extraHosts` "isn't supported for Windows containers or tasks that
//!    use the `awsvpc` network mode" and the `hostname` parameter "is not supported if you're
//!    using the `awsvpc` network mode"
//!    (`smithy_query(query="doc", shape="ContainerDefinition", member="extraHosts"|"hostname")`).
//!    Amazon ECS answers such a registration HTTP 400 `ClientException`, and a registration it
//!    refuses mints NO revision, so the family's next accepted registration is revision 1;
//! 2. a container that IS given a hostname of its own, under a mode that gives it a namespace of
//!    its own, needs a container instance whose runtime API carries that option, which is what
//!    `TaskDefinition$requiresAttributes` ("The container instance attributes required by your
//!    task") reports as `com.amazonaws.ecs.capability.docker-remote-api.1.17`.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so a response that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{count, list, ok, refusal, service, string};

/// The error class Amazon ECS reports a container-definition refusal of this operation under.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The capability a container instance publishes when its runtime API carries a container's own
/// hostname, as `requiresAttributes` names it.
const DOCKER_REMOTE_API_1_17: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.17";

/// The network mode that allocates the task its own elastic network interface — the one mode
/// these members are refused under.
const AWSVPC: &str = "awsvpc";

/// The modes that give each container a namespace it can configure itself: the virtualized
/// bridge network, the host's own namespace, and no connectivity at all.
const CONTAINER_NAMESPACE_MODES: [&str; 3] = ["bridge", "host", "none"];

/// ONE member the task's interface owns: the member as a request spells it, a value for it, and
/// the sentence Amazon ECS refuses it with under `awsvpc`.
struct NamespaceMember {
    member: &'static str,
    value: Value,
    sentence: &'static str,
}

/// The members, each with the sentence its refusal states. The subjects are Amazon ECS's own
/// wording for them.
fn namespace_members() -> Vec<NamespaceMember> {
    vec![
        NamespaceMember {
            member: "extraHosts",
            value: json!([{ "hostname": "db.internal", "ipAddress": "10.0.0.8" }]),
            sentence: "Extra hosts are not supported on container when networkMode=awsvpc.",
        },
        NamespaceMember {
            member: "dnsServers",
            value: json!(["10.0.0.2"]),
            sentence: "DNS servers are not supported on container when networkMode=awsvpc.",
        },
        NamespaceMember {
            member: "dnsSearchDomains",
            value: json!(["internal"]),
            sentence: "DNS search domains are not supported on container when networkMode=awsvpc.",
        },
        NamespaceMember {
            member: "hostname",
            value: json!("web"),
            sentence: "hostname is not supported on container when networkMode=awsvpc.",
        },
    ]
}

/// One container stating `member` at `value`, and nothing else beyond what every container needs.
fn container_stating(member: &str, value: &Value) -> Value {
    let mut container = crate::task_lifecycle::container("web", "public.ecr.aws/nginx/nginx:latest");
    container[member] = value.clone();
    container
}

/// The request that registers `family` under `network_mode` with that one container.
fn registration(family: &str, network_mode: &str, container: Value) -> Value {
    json!({
        "family": family,
        "networkMode": network_mode,
        "containerDefinitions": [container],
    })
}

/// The `requiresAttributes` names a reported revision carries, in the order it reports them.
fn required_attributes(revision: &Value, case: &str) -> Vec<String> {
    list(revision, "requiresAttributes", case)
        .iter()
        .map(|attribute| string(attribute, "name", case))
        .collect()
}

#[tokio::test]
async fn a_container_cannot_ask_for_its_own_namespace_under_awsvpc() {
    let case = "the container members the task's own interface owns";
    let router = service();

    for member in namespace_members() {
        // Under the mode that allocates the task its interface, the member is refused — and the
        // sentence names what was asked for and the mode it was asked for under.
        let (code, message) = refusal(
            &router,
            "RegisterTaskDefinition",
            registration(
                &format!("namespace-{}", member.member),
                AWSVPC,
                container_stating(member.member, &member.value),
            ),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, member.sentence),
            "case {case:?}: expected {} under {AWSVPC} to be refused as the task's own, got \
             {code}/{message}",
            member.member
        );

        // And under every mode that gives a container a namespace of its own it is the
        // container's to state: the rows span the virtualized network, the host's own namespace
        // and no connectivity at all.
        for mode in CONTAINER_NAMESPACE_MODES {
            let answered = ok(
                &router,
                "RegisterTaskDefinition",
                registration(
                    &format!("namespace-{}-{mode}", member.member),
                    mode,
                    container_stating(member.member, &member.value),
                ),
                case,
            )
            .await;
            assert_eq!(
                string(&answered["taskDefinition"], "networkMode", case),
                mode,
                "case {case:?}: expected {} to be accepted under networkMode={mode}, got \
                 {answered}",
                member.member
            );
        }
    }
}

#[tokio::test]
async fn a_refused_registration_consumes_no_revision_of_the_family() {
    let case = "the revision a refused registration consumes";
    let router = service();
    let family = "namespace-revision-counter";

    // Every refusal of the family, one per member: AWS mints no revision for a registration it
    // answers 400, so none of these may advance the family's counter.
    for member in namespace_members() {
        let (code, _message) = refusal(
            &router,
            "RegisterTaskDefinition",
            registration(
                family,
                AWSVPC,
                container_stating(member.member, &member.value),
            ),
            case,
        )
        .await;
        assert_eq!(
            code, CLIENT_EXCEPTION,
            "case {case:?}: expected the registration stating {} to be refused",
            member.member
        );
    }

    // The first registration the family really takes is therefore revision 1, and its ARN ends
    // in that revision; the next accepted one is revision 2.
    for expected in [1, 2] {
        let answered = ok(
            &router,
            "RegisterTaskDefinition",
            registration(
                family,
                AWSVPC,
                crate::task_lifecycle::container("web", "public.ecr.aws/nginx/nginx:latest"),
            ),
            case,
        )
        .await;
        let reported = &answered["taskDefinition"];
        assert_eq!(
            count(reported, "revision", case),
            expected,
            "case {case:?}: expected the next accepted registration of the family to be revision \
             {expected}, got {answered}"
        );
        let arn = string(reported, "taskDefinitionArn", case);
        assert!(
            arn.ends_with(&format!("/{family}:{expected}")),
            "case {case:?}: expected the ARN to end in revision {expected}, got {arn}"
        );
    }
}

/// What a read of the revision `arn` names reports.
async fn describe(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": arn }),
        case,
    )
    .await
}

#[tokio::test]
async fn a_container_hostname_requires_the_runtime_api_version_that_carries_it() {
    let case = "the capability a container's own hostname requires";
    let router = service();

    // The rows differ along what the rule turns on: whether a container names a hostname at all,
    // and — for the mode's sake — which namespace mode it does it under. A name that is only
    // whitespace names no hostname, so it requires nothing.
    for (hostname, mode, required) in [
        (Some("web"), "bridge", true),
        (Some("api.internal"), "host", true),
        (Some("   "), "bridge", false),
        (None, "bridge", false),
        (None, "host", false),
    ] {
        let family = format!(
            "hostname-capability-{mode}-{}",
            hostname.unwrap_or("none").trim().replace('.', "-")
        );
        let mut container =
            crate::task_lifecycle::container("web", "public.ecr.aws/nginx/nginx:latest");
        if let Some(hostname) = hostname {
            container["hostname"] = json!(hostname);
        }
        let answered = ok(
            &router,
            "RegisterTaskDefinition",
            registration(&family, mode, container),
            case,
        )
        .await;
        let reported = &answered["taskDefinition"];
        let names = required_attributes(reported, case);
        assert_eq!(
            names.contains(&DOCKER_REMOTE_API_1_17.to_string()),
            required,
            "case {case:?} (hostname {hostname:?} under networkMode={mode}): expected the \
             revision to require {DOCKER_REMOTE_API_1_17} = {required}, got {names:?}"
        );

        // And the READ of the revision reports the list the registration derived, so a client
        // that checks an instance before placing the task reads the same requirement back.
        let arn = string(reported, "taskDefinitionArn", case);
        let read = describe(&router, &arn, case).await;
        assert_eq!(
            required_attributes(&read["taskDefinition"], case),
            names,
            "case {case:?}: expected the read of {arn} to report the derived attributes, got \
             {read}"
        );
    }
}
