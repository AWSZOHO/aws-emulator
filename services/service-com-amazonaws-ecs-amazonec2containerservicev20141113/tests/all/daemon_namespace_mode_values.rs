// SPDX-License-Identifier: CC0-1.0

//! How a daemon task definition's NAMESPACE MODES refuse a value they cannot carry — driven end
//! to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! # The rule under test
//!
//! > `RegisterDaemonTaskDefinition$pidMode` and `$ipcMode` target `DaemonPidMode` and
//! > `DaemonIpcMode` (`smithy_query(query="shape",shape="DaemonPidMode,DaemonIpcMode")`: `none`
//! > and `shared` for both), and both members are documented in the same words — "The valid
//! > values are none and shared. The default is none." A value outside that set is refused HTTP
//! > 400 `InvalidParameterException` with `<value> is not a valid value for <member> on a daemon
//! > task definition. The value must be one of [shared,none]`: the leading token is the value the
//! > request carried, the rest is fixed text naming the member and the kind of definition the
//! > rule is about.
//!
//! The PLAIN task definition's members of those names are a different rule: their own enums
//! publish other values (`PidMode`: host, task), so a value outside one of those keeps the
//! sentence this service states for a value outside an enum, which names the member in Amazon
//! ECS's words and the values it accepts.
//!
//! # What the rows span
//!
//! Both members, crossed with the forms a value outside their set takes: a published value in
//! the wrong case, a value the PLAIN definition's own member publishes (the recorded instance),
//! another mode name of that sibling set, a value that is no mode at all, and a value that spells
//! nothing — each echoed back by the refusal exactly as it was sent. The published values are
//! driven too, so the refusal is shown to be about the VALUE and not about the member.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct and a response that is not computed from persisted state cannot pass.

use serde_json::{json, Value};

use crate::ecs_wire::{ok, refusal, service, string};

/// The modelled error a parameter this registration will not take earns.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The two members the rule covers, and the two values each publishes.
const MODE_MEMBERS: [&str; 2] = ["pidMode", "ipcMode"];
const PUBLISHED: [&str; 2] = ["none", "shared"];

/// The image every container here starts from; irrelevant to the rule, so one value.
const IMAGE: &str = "public.ecr.aws/aws-observability/aws-otel-collector:latest";

/// The sentence a value outside a daemon mode's set earns, as Amazon ECS words it: the value, then
/// fixed text ending in the values the member takes. Spelled out here rather than imported, so a
/// wrong wording in the implementation cannot make this suite pass.
fn mode_sentence(value: &str, member: &str) -> String {
    format!(
        "{value} is not a valid value for {member} on a daemon task definition. The value must \
         be one of [shared,none]"
    )
}

/// A registration of `family` carrying `member` set to `value`.
fn registration(family: &str, member: &str, value: &str) -> Value {
    let mut request = json!({
        "family": family,
        "containerDefinitions": [{ "name": "agent", "image": IMAGE, "memory": 128 }],
    });
    request[member] = json!(value);
    request
}

#[tokio::test]
async fn a_daemon_namespace_mode_outside_its_set_is_refused_naming_the_value_and_the_member() {
    let router = service();

    for member in MODE_MEMBERS {
        // The published values are taken: the rule is about the VALUE, so each member still
        // registers a revision for the modes a daemon runs in.
        for (index, value) in PUBLISHED.iter().enumerate() {
            let row = format!("{member} {value:?}");
            let family = format!("daemonmodeset{member}{index}").to_ascii_lowercase();
            let body = ok(
                &router,
                "RegisterDaemonTaskDefinition",
                registration(&family, member, value),
                &row,
            )
            .await;
            let arn = string(&body, "daemonTaskDefinitionArn", &row);
            assert!(
                arn.ends_with(&format!("{family}:1")),
                "case {row:?}: expected the first revision of {family} to be registered, got \
                 {arn:?}"
            );
        }

        // And every value outside that set is refused, with the value the request carried at the
        // head of the sentence.
        for (shape, value) in [
            ("a published value in the wrong case", "SHARED"),
            ("a mode the plain definition's member publishes", "host"),
            ("another mode of that sibling set", "task"),
            ("a value that is no namespace mode", "isolated"),
            ("a value that spells nothing", ""),
        ] {
            let row = format!("{member}: {shape}");
            let family = format!("daemonmoderefused{member}").to_ascii_lowercase();
            let (code, message) = refusal(
                &router,
                "RegisterDaemonTaskDefinition",
                registration(&family, member, value),
                &row,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, mode_sentence(value, member).as_str()),
                "case {row:?}: expected the refusal of {value:?}, got {code} with {message:?}"
            );
        }
    }
}
