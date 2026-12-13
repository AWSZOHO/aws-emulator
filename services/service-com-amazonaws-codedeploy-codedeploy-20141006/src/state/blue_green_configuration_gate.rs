// SPDX-License-Identifier: CC0-1.0

//! The BLUE/GREEN CONFIGURATION a deployment group carries: the one place
//! `blueGreenDeploymentConfiguration` is asked whether the compute platform the
//! group belongs to has a replacement environment for it to configure — and the
//! precondition it does NOT carry, which is its own deployment style.
//!
//! `blueGreenDeploymentConfiguration` is "information about blue/green deployment
//! options for a deployment group"
//! (`smithy_query(query="shape",shape="BlueGreenDeploymentConfiguration")`) and
//! every option it holds reads as an option of a BLUE/GREEN deployment: when newly
//! provisioned instances start receiving traffic (`deploymentReadyOption`), how the
//! replacement environment is provisioned (`greenFleetProvisioningOption`), and what
//! becomes of the original environment once the deployment succeeds
//! (`terminateBlueInstancesOnDeploymentSuccess`). Whether a group runs blue/green
//! deployments is what the OTHER member says — `deploymentStyle`, over
//! `DeploymentType` (IN_PLACE | BLUE_GREEN) and `DeploymentOption`
//! (WITH_TRAFFIC_CONTROL | WITHOUT_TRAFFIC_CONTROL) — so the two members can plainly
//! disagree, and it is tempting to read that disagreement as a request CodeDeploy
//! would refuse with the modelled
//! `InvalidBlueGreenDeploymentConfigurationException` it holds for a blue/green
//! configuration "provided in an invalid format".
//!
//! MEASURED BEHAVIOUR SAYS OTHERWISE. A `CreateDeploymentGroup` is served, and the
//! group created, when it carries a blue/green configuration beside a deployment
//! type of IN_PLACE, beside a deployment option of WITHOUT_TRAFFIC_CONTROL, and when
//! a blue/green group carries no such configuration at all. The two members carry no
//! cross-precondition: the configuration is stored as given and read back as given,
//! and the deployment style decides which of those options a deployment of the group
//! acts on. What a group's style IS still judged against is its compute platform and
//! its own pair ([`super::deployment_style_gate`]), and its load balancer against
//! what that style requires ([`super::load_balancer_gate`]).
//!
//! # The precondition the configuration DOES carry: its compute platform
//!
//! Every option the struct holds configures a FLEET OF INSTANCES — the original
//! environment's instances are terminated or kept alive, the replacement
//! environment's are discovered or provisioned, and traffic is routed to them once
//! they are ready. A compute platform that has no such fleet to configure therefore
//! has nothing the struct can describe, and `blueGreenDeploymentConfiguration` is
//! scoped BY COMPUTE PLATFORM rather than by deployment style: on the Lambda
//! platform, whose deployments shift an alias's traffic between two function
//! versions, a deployment group that carries the struct AT ALL is refused —
//! `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400),
//! [`LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED`] — under every deployment style,
//! including the blue/green, traffic-controlled pair a Lambda group may otherwise
//! run. The instance platforms keep it: a Server group stores and reads it back
//! whatever its style, and an Amazon ECS group's replacement task set is exactly
//! what the options describe.
//!
//! # The precondition the configuration carries about ITSELF: its ready option
//!
//! A configuration that IS carried has to say when the replacement environment
//! starts taking traffic: `deploymentReadyOption` is "information about the action
//! to take when newly provisioned instances are ready to receive traffic"
//! (`smithy_query(query="shape",shape="BlueGreenDeploymentConfiguration")`), and
//! without it the configuration describes a blue/green deployment that could never
//! be rerouted. Such a configuration is refused with the same modelled
//! `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400),
//! [`DEPLOYMENT_READY_OPTION_REQUIRED`] — the member is absent, so the refusal is
//! earned whatever deployment style the group runs by, exactly as the platform scope
//! above is. The platform verdict comes FIRST: a group that may not carry the struct
//! at all is refused for that rather than for what the struct is missing.
//!
//! And the option it states has to be one that can happen. `waitTimeInMinutes` is
//! "the number of minutes to wait before the status of a blue/green deployment is
//! changed to Stopped if rerouting is not started manually", and it "applies only to
//! the STOP_DEPLOYMENT option for actionOnTimeout"
//! (`smithy_query(query="shape",shape="DeploymentReadyOption")`): an option that
//! stops the deployment after NO wait would stop it the instant it was ready to
//! reroute, leaving nobody any time to start that rerouting, so a STOP_DEPLOYMENT
//! action with a wait of zero minutes — the member's modelled default, so an
//! unstated wait is a wait of none — is refused with
//! [`STOP_DEPLOYMENT_NEEDS_A_WAIT`].
//!
//! Judged by [`blue_green_configuration_refusal`] from every operation that WRITES a
//! deployment group, BEFORE anything is stored, so no group of a platform without a
//! fleet ever holds the struct, no stored group holds one that states no ready
//! option, and no read of this service's state can report either.
//!
//! The behaviour this module records is pinned, over the wire, by
//! `tests/all/blue_green_configuration_precondition.rs`, so a later change cannot
//! reintroduce a refusal CodeDeploy does not give.

use crate::ops::types::BlueGreenDeploymentConfiguration;

use super::appspec::COMPUTE_PLATFORM_LAMBDA;

/// `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400): the sentence a
/// deployment group on the Lambda compute platform that carries a
/// `blueGreenDeploymentConfiguration` is refused with.
///
/// Entirely fixed text: it names the PLATFORM CLASS and the member the request may
/// not carry, so neither the group, the application, the style nor any other name,
/// id or value of the request stands in it.
pub const LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED: &str =
    "For Lambda deployment group, blueGreenDeploymentConfiguration can not be specified";

/// `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400): the sentence a
/// blue/green configuration that states no `deploymentReadyOption` is refused with.
///
/// Entirely fixed text: it names the member the configuration is missing and the
/// kind of deployment it configures, so nothing of the request stands in it.
pub const DEPLOYMENT_READY_OPTION_REQUIRED: &str =
    "Deployment ready option cannot be null for blue green deployment";

/// `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400): the sentence a
/// ready option that stops the deployment after no wait at all is refused with.
///
/// Entirely fixed text: it names the action and the wait that cannot stand
/// together, and that wait is the only value the rule is about, so nothing of the
/// request stands in it.
pub const STOP_DEPLOYMENT_NEEDS_A_WAIT: &str =
    "Deployment ready action cannot be set to STOP_DEPLOYMENT when timeout is set to 0 minutes.";

/// The `DeploymentReadyAction` value that STOPS a deployment whose rerouting was
/// not started manually in time
/// (`smithy_query(query="shape",shape="DeploymentReadyAction")`:
/// CONTINUE_DEPLOYMENT | STOP_DEPLOYMENT).
const STOP_DEPLOYMENT: &str = "STOP_DEPLOYMENT";

/// The refusal a deployment group that carries this configuration earns, or `None`
/// when its compute platform has a fleet the configuration's options describe and
/// the configuration says, in a way that can happen, when that fleet starts taking
/// traffic.
///
/// `compute_platform` is the platform of the application the group belongs to and
/// `blue_green_deployment_configuration` the configuration the group would CARRY.
/// Neither verdict consults the group's deployment style: the platform scope is the
/// platform's, so a Lambda group is refused under every style and an instance
/// platform keeps the struct under every style, and a configuration stating no
/// ready option states none under every style.
///
/// Call it from every operation that writes a deployment group, BEFORE anything is
/// stored.
#[must_use]
pub fn blue_green_configuration_refusal(
    compute_platform: &str,
    blue_green_deployment_configuration: Option<&BlueGreenDeploymentConfiguration>,
) -> Option<&'static str> {
    let configuration = blue_green_deployment_configuration?;
    if compute_platform == COMPUTE_PLATFORM_LAMBDA {
        return Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED);
    }
    let Some(ready) = configuration.deployment_ready_option.as_ref() else {
        return Some(DEPLOYMENT_READY_OPTION_REQUIRED);
    };
    if ready.action_on_timeout.as_deref() == Some(STOP_DEPLOYMENT)
        && ready.wait_time_in_minutes <= 0
    {
        return Some(STOP_DEPLOYMENT_NEEDS_A_WAIT);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{
        blue_green_configuration_refusal, DEPLOYMENT_READY_OPTION_REQUIRED,
        LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED, STOP_DEPLOYMENT_NEEDS_A_WAIT,
    };
    use crate::ops::types::{
        BlueGreenDeploymentConfiguration, BlueInstanceTerminationOption, DeploymentReadyOption,
        GreenFleetProvisioningOption,
    };

    /// A configuration naming what becomes of the original environment and nothing
    /// else — so it states no ready option.
    fn terminating() -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration {
            terminate_blue_instances_on_deployment_success: Some(BlueInstanceTerminationOption {
                action: Some("TERMINATE".to_string()),
                termination_wait_time_in_minutes: 5,
            }),
            ..empty()
        }
    }

    /// A configuration naming when the replacement environment takes traffic and how
    /// it is provisioned.
    fn provisioning() -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration {
            deployment_ready_option: Some(ready_option()),
            green_fleet_provisioning_option: Some(GreenFleetProvisioningOption {
                action: Some("DISCOVER_EXISTING".to_string()),
            }),
            ..empty()
        }
    }

    /// A configuration stating every option the struct holds.
    fn complete() -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration {
            deployment_ready_option: Some(ready_option()),
            ..terminating()
        }
    }

    /// When the replacement environment starts taking traffic.
    fn ready_option() -> DeploymentReadyOption {
        DeploymentReadyOption {
            action_on_timeout: Some("CONTINUE_DEPLOYMENT".to_string()),
            wait_time_in_minutes: 0,
        }
    }

    /// A configuration whose ready option takes `action` after `minutes` of
    /// waiting.
    fn ready_after(action: &str, minutes: i32) -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration {
            deployment_ready_option: Some(DeploymentReadyOption {
                action_on_timeout: Some(action.to_string()),
                wait_time_in_minutes: minutes,
            }),
            ..empty()
        }
    }

    /// The struct with none of its three options filled in: present, all the same.
    fn empty() -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration::default()
    }

    /// RULE: `blueGreenDeploymentConfiguration` is scoped by COMPUTE PLATFORM — the
    /// Lambda platform has no fleet its options can describe, so a Lambda group
    /// carrying the struct is refused however much of it is filled in — and a
    /// configuration an instance platform DOES keep has to state a
    /// `deploymentReadyOption` that can happen: present, and not one that stops the
    /// deployment after no wait at all.
    ///
    /// The platforms are `ComputePlatform`'s own values
    /// (`smithy_query(query="shape",shape="ComputePlatform")`: Server | Lambda |
    /// ECS) and the configurations each group of members
    /// `BlueGreenDeploymentConfiguration` declares
    /// (`terminateBlueInstancesOnDeploymentSuccess`, `deploymentReadyOption`,
    /// `greenFleetProvisioningOption`), plus the complete struct, the all-empty one
    /// and no struct at all.
    #[test]
    fn only_a_platform_with_a_fleet_may_carry_a_blue_green_configuration() {
        // (case, compute platform, the configuration the group would carry, the
        // sentence it is refused with)
        let rows: Vec<(
            &str,
            &str,
            Option<BlueGreenDeploymentConfiguration>,
            Option<&str>,
        )> = vec![
            (
                "a Lambda group carrying the termination option",
                "Lambda",
                Some(terminating()),
                Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED),
            ),
            (
                "a Lambda group carrying the provisioning options",
                "Lambda",
                Some(provisioning()),
                Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED),
            ),
            (
                // The platform is answered first, so a Lambda group is refused
                // for the member rather than for what the member is missing.
                "a Lambda group carrying an all-empty configuration",
                "Lambda",
                Some(empty()),
                Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED),
            ),
            ("a Lambda group carrying none", "Lambda", None, None),
            (
                "a Server group carrying the termination option alone",
                "Server",
                Some(terminating()),
                Some(DEPLOYMENT_READY_OPTION_REQUIRED),
            ),
            (
                "a Server group carrying an all-empty configuration",
                "Server",
                Some(empty()),
                Some(DEPLOYMENT_READY_OPTION_REQUIRED),
            ),
            (
                "a Server group carrying the provisioning options",
                "Server",
                Some(provisioning()),
                None,
            ),
            (
                "a Server group carrying every option",
                "Server",
                Some(complete()),
                None,
            ),
            ("a Server group carrying none", "Server", None, None),
            (
                "an ECS group carrying the termination option alone",
                "ECS",
                Some(terminating()),
                Some(DEPLOYMENT_READY_OPTION_REQUIRED),
            ),
            (
                "an ECS group carrying the provisioning options",
                "ECS",
                Some(provisioning()),
                None,
            ),
            (
                "an ECS group carrying every option",
                "ECS",
                Some(complete()),
                None,
            ),
            ("an ECS group carrying none", "ECS", None, None),
            (
                "a ready option stopping the deployment after no wait",
                "Server",
                Some(ready_after("STOP_DEPLOYMENT", 0)),
                Some(STOP_DEPLOYMENT_NEEDS_A_WAIT),
            ),
            (
                "a ready option stopping the deployment after a negative wait",
                "Server",
                Some(ready_after("STOP_DEPLOYMENT", -5)),
                Some(STOP_DEPLOYMENT_NEEDS_A_WAIT),
            ),
            (
                "a ready option stopping the deployment after one minute",
                "Server",
                Some(ready_after("STOP_DEPLOYMENT", 1)),
                None,
            ),
            (
                "a ready option stopping the deployment after two days",
                "ECS",
                Some(ready_after("STOP_DEPLOYMENT", 2_880)),
                None,
            ),
            (
                // The wait bounds the STOP_DEPLOYMENT action alone, so
                // continuing after no wait is what rerouting straight away IS.
                "a ready option continuing the deployment after no wait",
                "Server",
                Some(ready_after("CONTINUE_DEPLOYMENT", 0)),
                None,
            ),
            (
                "a Lambda group carrying a ready option that could not happen",
                "Lambda",
                Some(ready_after("STOP_DEPLOYMENT", 0)),
                Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED),
            ),
        ];

        for (case, compute_platform, configuration, expected) in rows {
            let answered =
                blue_green_configuration_refusal(compute_platform, configuration.as_ref());
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
