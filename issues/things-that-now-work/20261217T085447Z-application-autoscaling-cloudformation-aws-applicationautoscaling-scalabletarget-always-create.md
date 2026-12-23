Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudformation.deploy-scalable-target-tags-reach-the-target-and-a-tag-value-update-retags-it-in-place
Issue-Key: application-autoscaling__cloudformation.deploy-scalable-target-tags-reach-the-target-and-a-tag-value-update-retags-it-in-place|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 50218623e084385433f40d48de6381455cdfd46b

# application-autoscaling__cloudformation: AWS::ApplicationAutoScaling::ScalableTarget always CREATE_FAILED, rolling the whole stack back to ROLLBACK_COMPLETE

> _Note: this issue was identified against the code base at commit `50218623e084385433f40d48de6381455cdfd46b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack containing an AWS::ApplicationAutoScaling::ScalableTarget resource never reaches CREATE_COMPLETE — the ScalableTarget resource goes CREATE_FAILED and the stack rolls back, so the scalable target is never registered and its template Tags never reach Application Auto Scaling.

AWS:      CloudFormation provisions AWS::ApplicationAutoScaling::ScalableTarget by calling Application Auto Scaling RegisterScalableTarget with the template's ServiceNamespace, ResourceId, ScalableDimension, MinCapacity, MaxCapacity and Tags. Smithy (com.amazonaws.applicationautoscaling#AnyScaleFrontendService): RegisterScalableTarget input takes ServiceNamespace (@required enum), ResourceId (@required, length 1..1600), ScalableDimension (@required enum), MinCapacity/MaxCapacity (ResourceCapacity integer) and Tags (TagMap) — so a template carrying exactly those properties is a well-formed call, and the Tags member is the documented way template tags reach the service. RegisterScalableTarget returns ScalableTargetARN (XmlString), and ListTagsForResource(ResourceARN) with ResourceARN matching ^arn:.+:application-autoscaling:.+:[0-9]+:scalable-target\/[a-zA-Z0-9-]+$ returns that target's TagMap. The correct outcome is: the Target resource reaches CREATE_STATUS CREATE_COMPLETE, the stack reaches CREATE_COMPLETE, DescribeScalableTargets reports one target at the template's MinCapacity/MaxCapacity with a scalable-target ARN, and ListTagsForResource on that ARN lists the template's own tags plus the stack-level tags CloudFormation propagates. Recorded behavior only for the propagation and the lifecycle event sequence (the Smithy model does not describe CloudFormation resource providers).

Emulator: CreateStack is accepted and the stack begins provisioning, but the ScalableTarget resource fails. The decisive stack-event sequence observed is [('Table', 'CREATE_COMPLETE'), ('Target', 'CREATE_FAILED'), ('Target', 'DELETE_COMPLETE'), ('Table', 'DELETE_COMPLETE'), ('<stack name>', 'ROLLBACK_COMPLETE')] — the sibling AWS::DynamoDB::Table resource in the same template creates fine, only the AWS::ApplicationAutoScaling::ScalableTarget resource fails, and the automatic rollback then tears the whole stack down. DescribeStacks therefore reports StackStatus 'ROLLBACK_COMPLETE' where AWS reports 'CREATE_COMPLETE'. Because the stack never completes, nothing downstream is reachable: no scalable target is registered for the table, no ScalableTargetARN is minted, the template's Tags never arrive, and the tag-only UpdateStack / retag-in-place half of the behavior is never exercised at all.

Why:      every infrastructure-as-code path that provisions Application Auto Scaling — the normal way DynamoDB table autoscaling, ECS service autoscaling and Aurora replica autoscaling are deployed — is unusable against the emulator. A client gets a stack that rolls itself back, taking every co-provisioned resource in the template (here the DynamoDB table) with it, and no scalable target at all; a CDK/CFN-driven test or deployment cannot stand up its scaling configuration, and the failure presents as a rollback of unrelated resources rather than as an unsupported resource type.

Fix:      the CloudFormation service's resource-provisioning path — the resource provider/handler registry entry for type AWS::ApplicationAutoScaling::ScalableTarget. Its CREATE action must translate the template Properties (ServiceNamespace, ScalableDimension, ResourceId after Fn::Sub resolution, MinCapacity, MaxCapacity, Tags) into a RegisterScalableTarget call against the Application Auto Scaling service state, return the registered target's ScalableTargetARN as the resource's physical id (so Ref/Outputs resolve), propagate the stack-level tags alongside the resource's own Tags, implement UPDATE as an in-place re-register/retag that keeps the same ScalableTargetARN, and implement DELETE as DeregisterScalableTarget. If the resource type is simply unregistered, registering it is the fix; if it is registered but its create action errors, the handler's property translation is the component at fault. Note that the resource's CREATE_FAILED stack event also carried no ResourceStatusReason the check could quote, so the provider should additionally surface a reason on failure.

Traces:   failing check application-autoscaling__cloudformation.deploy-scalable-target-tags-reach-the-target-and-a-tag-value-update-retags-it-in-place. Note: no existing open issue covers CloudFormation provisioning of this resource type — the open application-autoscaling issues all concern the service's own API surface (activity wording, pagination, validation), not the CloudFormation resource provider.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 149/168 passed, 17 mismatched, 2 errored, 0 skipped, bootstrap_signal false (the emulator is up and serving — application-autoscaling alone passes 123/133). Service heading `### application-autoscaling__cloudformation`: 1/2 (50%), 1 failed, and that failure is NOT marked ALREADY FILED and NOT marked OWNED by.

[mismatch] application-autoscaling__cloudformation.deploy-scalable-target-tags-reach-the-target-and-a-tag-value-update-retags-it-in-place
  Template: Resources = { Table: AWS::DynamoDB::Table (ProvisionedThroughput ReadCapacityUnits 5 / WriteCapacityUnits 1), Target: AWS::ApplicationAutoScaling::ScalableTarget (ServiceNamespace 'dynamodb', ScalableDimension 'dynamodb:table:ReadCapacityUnits', ResourceId {"Fn::Sub": "table/${Table}"}, MinCapacity 5, MaxCapacity 10, Tags [{Key: Environment, Value: test}]) }, Outputs = { TargetRef: {Ref: Target} }.
  Expected (AWS): DescribeStacks reports StackStatus == 'CREATE_COMPLETE'.
  Actual: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Table', 'CREATE_COMPLETE'), ('Target', 'CREATE_FAILED'), ('Target', 'DELETE_COMPLETE'), ('Table', 'DELETE_COMPLETE'), ('<stack name>', 'ROLLBACK_COMPLETE')]
  The failing status value is 'ROLLBACK_COMPLETE' where 'CREATE_COMPLETE' is required; the per-resource divergence is 'Target' => 'CREATE_FAILED' where 'CREATE_COMPLETE' is required. The DescribeStackEvents row for the CREATE_FAILED carried no ResourceStatusReason naming why.
  Because the stack never completed, these later requirements of the same check were never reached and remain unverified: DescribeScalableTargets returning exactly one target ('table/<table>', 5, 10, <arn>); the ScalableTargetARN matching arn:<partition>:application-autoscaling:<region>:<account>:scalable-target/[0-9a-z]+; ListTagsForResource(ResourceARN=<arn>) returning the user tags {Environment: test, sim2real: <stack>}; a tag-only UpdateStack reaching UPDATE_COMPLETE and retagging the SAME ARN to {Environment: staging, ...} without replacing the target; and DeleteStack leaving ListTagsForResource refusing with ResourceNotFoundException / 'Scalable Target not found' and DescribeScalableTargets empty.

Fixed-text vs variable-part note: the stack name 'sim2real-aastag-stack-3b88f2e33a42', the table name, the region, the account id and the minted ARN are per-run generated values and are not part of the requirement; the required values are the resource status 'CREATE_COMPLETE', the stack status 'CREATE_COMPLETE', and the ARN's documented form.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack with a TemplateBody whose Resources contain an AWS::DynamoDB::Table (any provisioned-throughput table) and an AWS::ApplicationAutoScaling::ScalableTarget with Properties ServiceNamespace='dynamodb', ScalableDimension='dynamodb:table:ReadCapacityUnits', ResourceId={"Fn::Sub": "table/${Table}"}, MinCapacity=5, MaxCapacity=10, Tags=[{Key: Environment, Value: test}], plus stack-level Tags=[{Key: sim2real, Value: <stack name>}].
3. Poll DescribeStacks(StackName=<StackId>) every 2 s until StackStatus is terminal.
   Observed: StackStatus 'ROLLBACK_COMPLETE'.
   Expected (AWS): StackStatus 'CREATE_COMPLETE'.
4. Call DescribeStackEvents(StackName=<StackId>) and list the non-*_IN_PROGRESS rows oldest first.
   Observed: ('Table','CREATE_COMPLETE'), ('Target','CREATE_FAILED'), ('Target','DELETE_COMPLETE'), ('Table','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE') — only the ScalableTarget resource fails, and no ResourceStatusReason is attached to the CREATE_FAILED row.
   Expected (AWS): ('Table','CREATE_COMPLETE'), ('Target','CREATE_COMPLETE'), (<stack>,'CREATE_COMPLETE').
5. Then verify the rest, which the rollback currently makes unreachable: DescribeScalableTargets(ServiceNamespace='dynamodb', ResourceIds=['table/<table>'], ScalableDimension='dynamodb:table:ReadCapacityUnits') should return one target at Min 5 / Max 10 with a scalable-target ARN; ListTagsForResource(ResourceARN=<that ARN>) should list the template tag Environment=test plus the propagated stack tag.
6. UpdateStack with the same template but Environment='staging' — it should reach UPDATE_COMPLETE, ListTagsForResource on the SAME ARN should read Environment=staging, and DescribeScalableTargets should still report the same ARN (no replacement).
7. DeleteStack — ListTagsForResource on the ARN should then refuse with ResourceNotFoundException / 'Scalable Target not found' and DescribeScalableTargets should be empty.
