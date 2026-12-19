Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__mediaconnect.deploy-mediaconnect-flow-output-attaches-then-child-and-stack-delete cloudformation__mediaconnect.deploy-mediaconnect-flow-reads-back-then-not-found-after-delete cloudformation__mediaconnect.deploy-mediaconnect-flow-source-joins-failover-flow-then-child-and-stack-delete cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-added-then-dropped-from-same-flow cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-outside-flow-zone-rejected cloudformation__mediaconnect.deploy-mediaconnect-gateway-reads-back-networks-then-deleted-with-stack cloudformation__mediaconnect.deploy-mediaconnect-flow-source-on-flow-without-failover-rejected
Issue-Key: cloudformation__mediaconnect.deploy-mediaconnect-flow-output-attaches-then-child-and-stack-delete|stack_outputs#9|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__mediaconnect.deploy-mediaconnect-flow-reads-back-then-not-found-after-delete|stack_outputs#8|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__mediaconnect.deploy-mediaconnect-flow-source-joins-failover-flow-then-child-and-stack-delete|stack_outputs#9|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-added-then-dropped-from-same-flow|stack_outputs#9|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-outside-flow-zone-rejected|stack_outputs#9|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__mediaconnect.deploy-mediaconnect-gateway-reads-back-networks-then-deleted-with-stack|stack_outputs#8|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__mediaconnect|DescribeFlow|NotFoundException
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.mediaconnect#MediaConnect
Issue-Commit: 2d9edd99488b9b61d45969787add6af80f49d799

# cloudformation__mediaconnect: a settled MediaConnect stack serves Outputs rows without OutputValue, and a flow the stack created is not readable through DescribeFlow (404 with the message 'Not found: 404 Not Found')

> _Note: this issue was identified against the code base at commit `2d9edd99488b9b61d45969787add6af80f49d799`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
2 net-new root causes, filed for the service heading `cloudformation__mediaconnect`. These seven checks are NOT the ones the open issue 20261209T084031Z-cloudformation-mediaconnect-no-aws-mediaconnect-resource-type-is.md covers: that issue is about CreateStack refusing MediaConnect templates with `Template format error: Unrecognized resource types`, and these seven now get past CreateStack and fail further downstream. (The five MediaConnect checks still refused at CreateStack — the Router*/SourceEndpoint/FlowMediaStream types — remain that issue's.) Cause 1 is also adjacent to, but not the same as, the open issue 20261202T020054Z-cloudformation-describestacks-omits-the-stack-outputs-member-entirely-for.md: there the whole `Outputs` member is absent, here the member and its rows are present but each row is missing `OutputValue`.

=== Cause 1 of 2: DescribeStacks returns Outputs rows that carry OutputKey but no OutputValue, so no stack output of a MediaConnect stack can be read (6 checks) ===
AWS: Smithy cloudformation#Output has members OutputKey ("The key associated with the output"), OutputValue ("The value associated with the output"), Description and ExportName, and cloudformation#Stack.Outputs is "A list of output structures". For a stack that has reached a settled status, every declared Output is RESOLVED before it is published: `{"Ref": "Flow"}` resolves to the resource's physical id and `{"Fn::GetAtt": ["Egress", "OutputArn"]}` to that attribute's value, and DescribeStacks publishes the pair — the row always carries both OutputKey and a non-empty OutputValue string. An Output whose value cannot be resolved does not become a valueless row: AWS fails the stack operation instead.
Emulator: DescribeStacks on a settled stack built from AWS::MediaConnect::Flow (plus ::FlowOutput, ::FlowSource, ::FlowVpcInterface, ::Gateway) returns Outputs rows whose `OutputValue` member is absent, so reading the published outputs as `{o["OutputKey"]: o["OutputValue"]}` raises `KeyError: 'OutputValue'`. The key is there; the resolved value is not.
Why: every client that reads a stack's outputs breaks on the first row. Outputs are the documented hand-off from a stack to its consumers — nested-stack wiring, CDK/SAM/Serverless post-deploy steps, CI scripts that `describe-stacks --query Stacks[0].Outputs` and anything that resolves a provisioned MediaConnect ARN from its stack — so a stack whose outputs have no values is unusable even though it reports a success status, and the failure is a malformed response rather than an error a client can handle.
Fix: the Output serialization/resolution path of DescribeStacks in the cloudformation service crate — the step that resolves each template Output's `Value` intrinsic against the settled stack's resources and populates cloudformation#Output.OutputValue. A MediaConnect resource whose Ref/Fn::GetAtt cannot be resolved must fail the stack operation, never yield an Outputs row with no OutputValue.
Traces: cloudformation__mediaconnect.deploy-mediaconnect-flow-output-attaches-then-child-and-stack-delete, cloudformation__mediaconnect.deploy-mediaconnect-flow-reads-back-then-not-found-after-delete, cloudformation__mediaconnect.deploy-mediaconnect-flow-source-joins-failover-flow-then-child-and-stack-delete, cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-added-then-dropped-from-same-flow, cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-outside-flow-zone-rejected, cloudformation__mediaconnect.deploy-mediaconnect-gateway-reads-back-networks-then-deleted-with-stack.

=== Cause 2 of 2: DescribeFlow refuses a flow a stack provisioned with 404 NotFoundException whose message is the HTTP status line, 'Not found: 404 Not Found' (1 check) ===
AWS: Smithy mediaconnect#DescribeFlow is `GET /v1/flows/{FlowArn}` (FlowArn is an httpLabel, required, pattern `^arn:.+:mediaconnect.+:flow:.+$`), answers 200 with `Flow` (+ optional `Messages`), and models NotFoundException at httpError 404 among BadRequestException/ForbiddenException/InternalServerErrorException/ServiceUnavailableException/TooManyRequestsException. A flow that a CloudFormation stack has provisioned is a live flow: DescribeFlow on its ARN answers 200 with the flow, and a 404 NotFoundException is reserved for an ARN no flow exists for. AWS words that refusal as `Not found: <arn>` — fixed text `Not found: ` followed by the flow ARN from the request.
Emulator: DescribeFlow on the ARN of a flow whose stack was accepted is refused `NotFoundException` with the message `Not found: 404 Not Found` — the variable part is the HTTP status line of the emulator's own 404 response rather than the requested flow ARN, and the flow is not readable at all.
Why: the flow a stack reports as provisioned cannot be read back through the MediaConnect API, so no caller can verify or operate on it; and when a caller does hit a genuinely missing flow, the message names no ARN, so a client cannot tell WHICH flow was not found — the one piece of information that refusal exists to carry.
Fix: the mediaconnect DescribeFlow handler and its flow lookup/state in the mediaconnect service crate, plus the CloudFormation AWS::MediaConnect::Flow provider that is expected to have registered the flow in that state; and the error serializer that fills NotFoundException's message, which must render `Not found: <the FlowArn from the request>` instead of the response's status line.
Traces: cloudformation__mediaconnect.deploy-mediaconnect-flow-source-on-flow-without-failover-rejected.

## Evidence
Replay report, service heading `cloudformation__mediaconnect` (7 failures not marked OWNED/ALREADY FILED):

Cause 1 — all six fail identically in shape, inside the check's `stack_outputs()` helper:
  File "check_cloudformation__mediaconnect_deploy_mediaconnect_*.py", in stack_outputs
    return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
  KeyError: 'OutputValue'
where `stack = cf.describe_stacks(StackName=stack_id)["Stacks"][0]`.
The templates declare outputs such as `{"OutputRef": {"Value": {"Ref": "Egress"}}, "OutputArn": {"Value": {"Fn::GetAtt": ["Egress", "OutputArn"]}}}`.
expected (AWS): each Outputs row is `{"OutputKey": "OutputArn", "OutputValue": "<resolved MediaConnect ARN>"}`.
actual (emulator): the row has OutputKey but no OutputValue member at all.

Cause 2:
  #### [error] cloudformation__mediaconnect.deploy-mediaconnect-flow-source-on-flow-without-failover-rejected
  botocore.errorfactory.NotFoundException: An error occurred (NotFoundException) when calling the DescribeFlow operation: Not found: 404 Not Found
expected (AWS): 200 with the provisioned flow; a genuine miss is 404 NotFoundException with message `Not found: <arn>`.
actual (emulator): 404 NotFoundException with message `Not found: 404 Not Found` for a flow the accepted stack provisioned.

## Steps to Reproduce
Boot the emulator and run the behavioral suite (run_behavioral_suite), or reproduce directly with botocore clients pointed at the emulator endpoint:

Cause 1:
1. cf.create_stack(StackName='mc-out', TemplateBody=json.dumps({'Resources': {'Flow': {'Type': 'AWS::MediaConnect::Flow', 'Properties': {'Name': 'flow1', 'Source': {'Name': 'source1', 'Protocol': 'rtp', 'WhitelistCidr': '0.0.0.0/0'}}}}, 'Outputs': {'FlowArn': {'Value': {'Fn::GetAtt': ['Flow', 'FlowArn']}}, 'FlowRef': {'Value': {'Ref': 'Flow'}}}}))
2. Poll cf.describe_stacks(StackName='mc-out') until the stack settles.
3. Read Stacks[0]['Outputs'] — each row has 'OutputKey' but no 'OutputValue'; `{o['OutputKey']: o['OutputValue'] for o in ...}` raises KeyError: 'OutputValue'.

Cause 2:
4. Take the flow ARN the stack recorded (DescribeStackResources PhysicalResourceId) and call mediaconnect.describe_flow(FlowArn=<that arn>).
Observe 404 NotFoundException with Message 'Not found: 404 Not Found' instead of a 200 carrying the flow (and, for an ARN that really has no flow, a message of the form 'Not found: <arn>').
