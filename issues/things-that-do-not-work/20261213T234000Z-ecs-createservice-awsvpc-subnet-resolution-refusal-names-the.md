Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-service-awsvpc-subnet-count-limit
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-service-awsvpc-subnet-count-limit
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|CreateService|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4868b925efb4e0f59f262398da043d2618017df2

# ecs CreateService awsvpc subnet-resolution refusal names the first requested subnet instead of the one that does not exist

> _Note: this issue was identified against the code base at commit `4868b925efb4e0f59f262398da043d2618017df2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: ecs CreateService, awsvpc network configuration whose subnets list mixes existing and non-existing subnet IDs (fixture ecs-service-awsvpc-subnet-count-limit, step task#4).

AWS: CreateService with networkConfiguration.awsvpcConfiguration resolves every requested subnet against EC2 before the service is created, and when one of them is absent it refuses with HTTP 400 InvalidParameterException (Smithy: CreateService errors include InvalidParameterException, errorKind client, httpError 400; the message text itself is recorded behavior only - the ECS model does not document it). The recorded message is a template whose FIXED text is `Error retrieving subnet information for [`, `]: The subnet ID '`, and `' does not exist (ErrorCode: InvalidSubnetID.NotFound)`. Its VARIABLE parts are (a) the full list of subnet IDs exactly as the request supplied them, in request order, comma-and-space separated, and (b) the single subnet ID that AWS could not resolve - i.e. the FIRST id in the requested list that does not exist in the caller's EC2 state. The identifying requirement is (b): the quoted id is the one that is actually missing, not an arbitrary member of the list.

Emulator: the status (400), the error code (InvalidParameterException) and the bracketed subnet list are all correct, but the quoted id is always the FIRST element of the requested subnets list, whether or not that subnet exists. In the replayed step the request's leading subnets do exist and the first unresolvable one is the ninth; AWS names the ninth, the emulator names the first. Hypothesis: the handler detects that some subnet in the list is unresolvable but formats the message from subnets[0] rather than from the entry whose lookup against the EC2 subnet store actually failed.

Why: a client that parses this refusal to find out WHICH subnet to fix - the normal use of this message, since the list is just an echo of what the client already sent - is pointed at a subnet that is present and healthy. Automation that drops or recreates the named subnet removes a good one and leaves the real gap, so the retry fails identically and the loop never converges. It also masks the bug class entirely in single-subnet requests, where head-of-list and actually-missing coincide, so the defect only shows up on multi-subnet services.

Fix: the CreateService handler's awsvpc network-configuration validation - the subnet-resolution step must carry the identity of the failing subnet from the EC2 lookup through to the InvalidParameterException message instead of re-reading the head of the request list when it formats the text. The bracketed echo of all requested ids is already correct and must be kept.

Traces: ecs-service-awsvpc-subnet-count-limit#task#4.

## Evidence
Fixture ecs-service-awsvpc-subnet-count-limit, step task#4, operation CreateService (service ecs). Status matched (expected 400, got 400) and the error code matched; only $.message diverged.

Expected (recorded AWS): "Error retrieving subnet information for [subnet-00000000000000001, subnet-00000000000000002, subnet-00000000000000003, subnet-00000000000000004, subnet-00000000000000005, subnet-00000000000000006, subnet-00000000000000007, subnet-00000000000000008, subnet-00000000000000009, subnet-0000000000000000a, subnet-0000000000000000b, subnet-0000000000000000c, subnet-0000000000000000d, subnet-0000000000000000e, subnet-0000000000000000f, subnet-00000000000000010]: The subnet ID 'subnet-00000000000000009' does not exist (ErrorCode: InvalidSubnetID.NotFound)"

Actual (emulator): identical except the quoted id, which is "subnet-00000000000000001" - the first entry of the requested list - instead of the first entry that does not resolve.

The literal subnet ids above are this recording's values filling the template; the requirement is that the quoted id be whichever requested subnet is actually absent from the account's EC2 state, with the rest of the sentence fixed text and the bracketed list echoing the request verbatim in order.

## Steps to Reproduce
1. Replay the wire corpus against the emulator (replay_wire_corpus) and look at fixture ecs-service-awsvpc-subnet-count-limit, step task#4.
2. Equivalently, by hand: create an ECS cluster and a VPC with several real subnets, then call CreateService with launchType FARGATE and networkConfiguration.awsvpcConfiguration.subnets listing those real subnets FIRST followed by one or more subnet IDs that were never created.
3. Observe the 400 InvalidParameterException. The message quotes the first subnet in the list (an existing one) rather than the first unresolvable one.
4. Repeat with the non-existent subnet placed first in the list: the message then happens to be correct, confirming the id is taken from the head of the request rather than from the failed lookup.
