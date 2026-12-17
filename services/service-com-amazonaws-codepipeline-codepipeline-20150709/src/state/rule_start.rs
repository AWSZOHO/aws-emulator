// SPDX-License-Identifier: CC0-1.0

//! WHICH EventBridge rule started an execution — the one fact that makes an execution a
//! rule-started one rather than a client's own `StartPipelineExecution`.
//!
//! `ExecutionTrigger$triggerType` is "the type of change-detection method, command, or user
//! interaction that started a pipeline execution", and `CloudWatchEvent` is its value for an
//! execution an Amazon EventBridge rule started; `ExecutionTrigger$triggerDetail` is "detail
//! related to the event that started a pipeline execution", which for a rule-started
//! execution is the rule that started it. Neither is a member of any request: both are read
//! off WHO made the call.
//!
//! WHICH credential the call presents is what says so, exactly as it does for every other
//! cross-service call an emulated service makes as its own service principal
//! ([`::service_common::service_principal_calls`], the one directory in the shared engine
//! both sides read): EventBridge mints a credential for the one call it makes delivering a
//! matched event to a pipeline target, records under that credential's access key id the
//! principal it is calling as and the ARN of the RULE it is calling for, and this reads the
//! record back for the access key id the request PRESENTS — the one thing about a request a
//! client cannot choose for itself, resolved by the emulator's own verifier. A request whose
//! credential the directory holds no live record for is a client's own call, so no client can
//! pass its start off as a rule's.
//!
//! The record has to name BOTH halves to answer: the Amazon EventBridge service principal,
//! and a resource that is one of that service's rules. A call another service makes as its
//! own principal says nothing about an EventBridge rule, and neither does one made for a
//! resource of EventBridge that is not a rule.

use ::std::time::SystemTime;

/// The service principal Amazon EventBridge invokes a rule's targets as, which is the
/// principal a grant for such an invocation names.
const EVENTS_SERVICE_PRINCIPAL: &str = "events.amazonaws.com";

/// The ARN namespace of Amazon EventBridge, and the resource type a RULE of it carries
/// (`arn:<partition>:events:<region>:<account>:rule/<name>`).
const EVENTS_ARN_NAMESPACE: &str = "events";
const RULE_RESOURCE_TYPE: &str = "rule";

/// The ARN of the EventBridge rule whose target invocation is making this call, or `None`
/// for a call that is not one.
///
/// `None` for every client request, for an engine carrying no such directory, for a
/// credential whose record the clock has already passed, and for a service call that is not
/// an EventBridge rule's — each of which is a start nobody made on a rule's behalf.
///
/// LOCKING: this takes the directory's lock and no other, so a handler may ask it while
/// holding this service's own store guard.
#[must_use]
pub fn starting_rule_arn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Option<String> {
    let directory = in_flight_service_principal_calls(engine)?;
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let held = directory.lock();
    let call = held.call(
        &access_key_id,
        ::engine::emulator_account_id(),
        SystemTime::now(),
    )?;
    if call.principal != EVENTS_SERVICE_PRINCIPAL {
        return None;
    }
    let parsed = ::service_common::arn::parse(&call.source_arn)?;
    (parsed.vendor == EVENTS_ARN_NAMESPACE && parsed.resource_type() == RULE_RESOURCE_TYPE)
        .then(|| call.source_arn.clone())
}

/// The trigger an execution started by the rule `rule_arn` names carries: the type AWS
/// records for a rule-started execution, with the rule itself as the detail.
///
/// `ExecutionTrigger$triggerDetail` is modelled at `@length` 0..1024, which a rule ARN is
/// well inside, so the detail is the ARN as the rule holds it.
#[must_use]
pub fn rule_trigger(rule_arn: String) -> crate::ops::types::ExecutionTrigger {
    crate::ops::types::ExecutionTrigger {
        trigger_type: Some(super::TRIGGER_TYPE_CLOUD_WATCH_EVENT.to_string()),
        trigger_detail: Some(rule_arn),
    }
}

/// The shared directory of the cross-service calls another service is making as its own
/// service principal, in the one shared engine: written by that service, read here.
fn in_flight_service_principal_calls<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<::service_common::service_principal_calls::ServicePrincipalCalls>,
> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::service_principal_calls::ServicePrincipalCalls,
            >,
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::service_common::service_principal_calls::{ServicePrincipalCall, ServicePrincipalCalls};
    use ::std::time::Duration;

    /// The account every record below is a call of.
    const ACCOUNT: &str = "000000000000";

    /// One record of a call made by `principal` on behalf of `source_arn`.
    fn record(principal: &str, source_arn: &str, now: SystemTime) -> ServicePrincipalCall {
        ServicePrincipalCall {
            principal: principal.to_string(),
            source_arn: source_arn.to_string(),
            source_account: ACCOUNT.to_string(),
            expires_at: now + Duration::from_secs(60),
        }
    }

    /// Only a live record of an EventBridge rule's own invocation names a starting rule: the
    /// rows differ along the principal that made the call, the kind of resource it was made
    /// for, and whether the clock has passed the record.
    #[test]
    fn only_a_rules_own_invocation_names_the_rule_that_started_an_execution() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let rule = "arn:aws:events:us-east-1:000000000000:rule/deploy-on-write";
        let bus = "arn:aws:events:us-east-1:000000000000:event-bus/default";
        let rows: [(&str, &str, &str, Option<&str>); 5] = [
            (
                "a rule's own target invocation",
                EVENTS_SERVICE_PRINCIPAL,
                rule,
                Some(rule),
            ),
            (
                "a rule of a bus other than the default one",
                EVENTS_SERVICE_PRINCIPAL,
                "arn:aws:events:eu-west-1:000000000000:rule/orders/on-ecr-push",
                Some("arn:aws:events:eu-west-1:000000000000:rule/orders/on-ecr-push"),
            ),
            (
                "another service's own call for a rule-shaped resource",
                "codestar-notifications.amazonaws.com",
                rule,
                None,
            ),
            (
                "this service's call for a resource of EventBridge that is not a rule",
                EVENTS_SERVICE_PRINCIPAL,
                bus,
                None,
            ),
            (
                "this service's call for a resource of another service",
                EVENTS_SERVICE_PRINCIPAL,
                "arn:aws:s3:::deploy-bundles",
                None,
            ),
        ];
        for (case, principal, source_arn, expected) in rows {
            let mut directory = ServicePrincipalCalls::default();
            directory.remember("EMULATORAKRULE", record(principal, source_arn, now), now);
            let found = directory
                .call("EMULATORAKRULE", ACCOUNT, now)
                .filter(|call| call.principal == EVENTS_SERVICE_PRINCIPAL)
                .and_then(|call| {
                    let parsed = ::service_common::arn::parse(&call.source_arn)?;
                    (parsed.vendor == EVENTS_ARN_NAMESPACE
                        && parsed.resource_type() == RULE_RESOURCE_TYPE)
                        .then(|| call.source_arn.clone())
                });
            assert_eq!(
                found.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// The trigger a rule-started execution carries names the rule, under the type AWS
    /// records for one: the rows differ along the rule the start was made for.
    #[test]
    fn a_rule_started_execution_reports_the_rule_under_the_cloudwatch_event_type() {
        for case in [
            "arn:aws:events:us-east-1:000000000000:rule/deploy-on-write",
            "arn:aws:events:eu-west-1:000000000000:rule/orders/on-ecr-push",
        ] {
            let trigger = rule_trigger(case.to_string());
            assert_eq!(
                trigger.trigger_type.as_deref(),
                Some(super::super::TRIGGER_TYPE_CLOUD_WATCH_EVENT),
                "case {case:?}: expected the rule-started trigger type, got {trigger:?}"
            );
            assert_eq!(
                trigger.trigger_detail.as_deref(),
                Some(case),
                "case {case:?}: expected the rule to be named as the detail, got {trigger:?}"
            );
        }
    }
}
