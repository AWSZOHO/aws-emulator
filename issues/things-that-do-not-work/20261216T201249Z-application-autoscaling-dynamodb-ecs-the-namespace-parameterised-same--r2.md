Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__dynamodb__ecs.same-bounds-change-is-parameterised-by-namespace-not-special-cased
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 658e182e3126e10a1e0cbbf9630ec7cc642d4d0d

# application-autoscaling__dynamodb__ecs: the namespace-parameterised same-bounds RegisterScalableTarget scenario reaches no verdict — the dynamodb and ecs arms never settle inside the budget

> _Note: this issue was identified against the code base at commit `658e182e3126e10a1e0cbbf9630ec7cc642d4d0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterScalableTarget

## Description
1 net-new root cause in the namespace parameterisation of Application Auto Scaling: the two-arm scenario (a dynamodb:table:ReadCapacityUnits target and an ecs:service:DesiredCount target driven by the identical engine-level cause) never settles, and is killed at its 60 s budget with nothing graded.

Cause 1 of 1: raising MinCapacity on both arms with RegisterScalableTarget must record exactly one terminal scaling activity per arm and must drive both target services; against the emulator the scenario never reaches any of its assertions inside its budget.
  AWS:      Smithy (com.amazonaws.applicationautoscaling#RegisterScalableTarget / DescribeScalableTargets / DescribeScalingPolicies / DescribeScalingActivities): ServiceNamespace and ScalableDimension are enums, and every ScalingActivity carries ServiceNamespace, ResourceId, ScalableDimension, StatusCode, StartTime, EndTime, Cause, Description and StatusMessage. The engine-level fields are namespace-INDEPENDENT (raising the floor reads Cause "minimum capacity was set to <MinCapacity>" on both arms) while the per-namespace fields differ in exactly the documented way: Description "Setting read capacity units to <N>." vs "Setting desired count to <N>.", StatusMessage "Successfully set <noun> to <N>. Change successfully fulfilled by <namespace>.", and DescribeScalableTargets reports a per-namespace service-linked role (arn:<partition>:iam::<account>:role/aws-service-role/dynamodb.application-autoscaling.amazonaws.com/AWSServiceRoleForApplicationAutoScaling_DynamoDBTable vs ecs.application-autoscaling.amazonaws.com/AWSServiceRoleForApplicationAutoScaling_ECSService). The fixed parts of those messages are the sentence templates; the capacity number, the resource id and the account/partition come from the request and the emulator's state. Recorded behavior: on real AWS both arms record their terminal activity and both consumers (DescribeTable ProvisionedThroughput.ReadCapacityUnits, DescribeServices desiredCount) show the new floor well inside the check's budget.
  Emulator: the check process outlives its 60 s budget and is killed ("the check timed out: its process outlived its 60s budget and was killed"), so none of the per-namespace assertions above is ever reached — one of its bounded polls (the ECS/DynamoDB estate settling, or each arm recording exactly one TERMINAL activity after the floor raise) ran to its own deadline.
  Why:      a client driving scaling in two namespaces from one control plane cannot tell whether the engine honoured the floor at all; the whole "one engine, parameterised by namespace" contract — including which service-linked role a target reports and which capacity noun its activity uses — is unobservable, and capacity may silently never be applied to either consumer.
  Fix:      the capacity-change engine in this service's state that turns a RegisterScalableTarget bounds change into a terminal ScalingActivity and pushes the new capacity to the target service, and its per-namespace parameterisation (role, noun, fulfilling-service wording) — not the describe handlers.
  Related: a previously resolved issue claimed this same scenario (20261125T221450Z-application-autoscaling-dynamodb-ecs-the-namespace-parameterised-same.md); it is marked fixed and does not cover this recurrence, and this failure is a non-terminating scenario rather than a refusal.
  Traces:   failing check application-autoscaling__dynamodb__ecs.same-bounds-change-is-parameterised-by-namespace-not-special-cased.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 138/150 passed, 12 mismatched, 0 errored, 0 skipped, bootstrap_signal false.

Service heading `### application-autoscaling__dynamodb__ecs`: 0/1 (0%), 1 failed.

[mismatch] application-autoscaling__dynamodb__ecs.same-bounds-change-is-parameterised-by-namespace-not-special-cased
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): the scenario completes with a verdict, having observed per arm (a) DescribeScalableTargets reporting the namespace's own service-linked-role ARN and the two arms reporting DIFFERENT roles, (b) DescribeScalingPolicies echoing the cooldowns literally as sent, (c) exactly one TERMINAL activity per arm after MinCapacity is raised, with Cause "minimum capacity was set to <floor>" on both, StatusCode Successful, EndTime strictly after StartTime, and per-namespace Description/StatusMessage using the namespace's capacity noun and fulfilling-service name, and (d) DescribeTable and DescribeServices both reporting the new floor.
Actual: the process is killed at the 60 s budget before any assertion fires; nothing about the namespace parameterisation is graded.

The table, cluster and service names, the account id and the concrete floor value are per-run values; the requirement is the shape of the activity pair and that both consumers reflect the raised floor.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a provisioned DynamoDB table (ReadCapacityUnits=1) and an ECS Fargate service with desiredCount=1.
3. RegisterScalableTarget for both arms: ServiceNamespace=dynamodb / ScalableDimension=dynamodb:table:ReadCapacityUnits on table/<name>, and ServiceNamespace=ecs / ScalableDimension=ecs:service:DesiredCount on service/<cluster>/<service>, both MinCapacity=1 MaxCapacity=20.
4. PutScalingPolicy TargetTracking on each arm with the namespace's predefined metric (DynamoDBReadCapacityUtilization / ECSServiceAverageCPUUtilization) and no cooldowns specified.
5. DescribeScalableTargets on each arm and check RoleARN is the namespace's own service-linked role; DescribeScalingPolicies and check the cooldowns echo literally as sent.
6. RegisterScalableTarget again on BOTH arms with MinCapacity=5 (same bounds change, same cause).
7. Poll DescribeScalingActivities (IncludeNotScaledActivities=true) per arm until exactly one TERMINAL activity exists. Expected (AWS): it appears promptly with Cause "minimum capacity was set to 5", StatusCode Successful, EndTime > StartTime, and the namespace's capacity noun in Description/StatusMessage. Observed: the scenario never settles and is killed at its 60 s budget with nothing graded.
8. (Unreached) DescribeTable must report 5 read capacity units and DescribeServices must report desiredCount 5.
