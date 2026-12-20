Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__events.eventbridge-extension-publishes-deployment-start-and-complete-to-the-default-bus appconfig__events.environment-scoped-eventbridge-extension-sends-nothing-for-a-sibling-environment
Issue-Key: appconfig__events.eventbridge-extension-publishes-deployment-start-and-complete-to-the-default-bus|_settle_deployment#50|AssertionError|raise AssertionError(f"deployment {number} still {state!r} after {budget_s}s")
Issue-Key: appconfig__events.environment-scoped-eventbridge-extension-sends-nothing-for-a-sibling-environment|_finish#44|AssertionError|raise AssertionError(f"deployment {number} in {env_id!r} still {state!r}")
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__events: a deployment in an environment carrying an EventBridge-notification extension association never leaves DEPLOYING (1 cause)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment

## Description
One net-new root cause under `### appconfig__events` (0/2 passing).

Cause 1 of 1: a deployment under a one-minute, GrowthFactor 100, FinalBakeTimeInMinutes 0 strategy never reaches a terminal state once the application or environment carries the AWS-authored "deployment events to Amazon EventBridge" extension association.
AWS: recorded behavior only — both recordings create the extension association, StartDeployment under a strategy with DeploymentDurationInMinutes=1 / GrowthFactor=100 / FinalBakeTimeInMinutes=0, and observe GetDeployment reach 'COMPLETE', after which the On Deployment Start / On Deployment Complete events are graded on the default bus. The checks deliberately use a one-minute (not zero) duration because a zero-duration deployment may skip its action points.
Emulator: GetDeployment keeps reporting 'DEPLOYING' for the whole polling budget — "deployment 1 still 'DEPLOYING' after 30.0s" in one check and "deployment 1 in '<env id>' still 'DEPLOYING'" in the other — so neither check ever reaches the event assertions. Deployments WITHOUT an extension association complete instantly elsewhere in the suite, and the appconfig__cloudwatch checks show growth steps firing about 10 s in, so the rollout clock is not merely slow: the deployment does not terminate.
Hypothesis: the extension action-point dispatch on the association blocks the deployment's progression to a terminal state.
Why: a client that associates the AWS-authored EventBridge notification extension — the documented way to observe AppConfig deployment lifecycle — makes every subsequent deployment in that application/environment hang, and no On Deployment Start/Complete notification is ever emitted.
Fix: the deployment state machine's extension action-point dispatch (the path that applies an ExtensionAssociation during a rollout) must not hold the deployment in DEPLOYING; the deployment must reach COMPLETE within its declared duration and its lifecycle events must be published.
Traces: appconfig__events.eventbridge-extension-publishes-deployment-start-and-complete-to-the-default-bus, appconfig__events.environment-scoped-eventbridge-extension-sends-nothing-for-a-sibling-environment.

## Evidence
"AssertionError: deployment 1 still 'DEPLOYING' after 30.0s" (raised from _settle_deployment polling GetDeployment every 2 s), and "AssertionError: deployment 1 in '<environment id>' still 'DEPLOYING'" (raised from _finish polling the same way). Both checks build the strategy with DeploymentDurationInMinutes=1, FinalBakeTimeInMinutes=0, GrowthFactor=100, ReplicateTo='NONE' and create an ExtensionAssociation to the AWS-authored EventBridge extension on the application ARN / on '<application ARN>/environment/<env id>' before deploying. Neither check reaches its graded event assertions.

Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): StartDeployment output Deployment$State (DeploymentState enum) and AppliedExtensions; DeploymentDurationInMinutes/FinalBakeTimeInMinutes @range 0..1440.

## Steps to Reproduce
1. Create an application, environment and hosted configuration profile with a version.
2. CreateExtensionAssociation for the AWS-authored EventBridge deployment-events extension on the application ARN (or on '<app ARN>/environment/<env id>').
3. CreateDeploymentStrategy with DeploymentDurationInMinutes=1, FinalBakeTimeInMinutes=0, GrowthFactor=100, ReplicateTo='NONE'.
4. StartDeployment and poll GetDeployment — State stays 'DEPLOYING' well past the strategy's one-minute duration instead of reaching 'COMPLETE', and no AppConfig lifecycle event reaches the default bus.
