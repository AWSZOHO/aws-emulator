Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__events.maintain-fleet-lifecycle-emits-fleet-state-change-per-transition ec2__events.modify-request-fleet-rejected-emits-no-modify-state-change
Issue-Key: ec2__events.maintain-fleet-lifecycle-emits-fleet-state-change-per-transition|_await_subtypes#32|AssertionError|raise AssertionError(f"{what}: the rule's queue holds fleet sub-types {sorted(subs)!r}, "
Issue-Key: ec2__events|CreateFleet|InvalidParameterCombination
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# ec2__events: EC2 Fleet State Change events are never published, and CreateFleet refuses ExcessCapacityTerminationPolicy on a request-type fleet (2 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFleet

## Description
Cause 1 of 2: an EC2 fleet publishes no 'EC2 Fleet State Change' event for any transition.
AWS: recorded behavior only. A maintain-type fleet publishes one EC2 Fleet State Change event per transition — sub-type 'submitted' then 'active' after CreateFleet, and the modify sub-types after ModifyFleet — with the fleet ARN in the event's resources.
Emulator: the rule's queue holds no fleet sub-types at all after CreateFleet ('the rule's queue holds fleet sub-types [], missing ["active", "submitted"]').
Why: automation that watches fleet lifecycle (capacity reached, fleet modified, fleet error) receives nothing, and a client cannot observe the fleet's progression through events.
Failing check: ec2__events.maintain-fleet-lifecycle-emits-fleet-state-change-per-transition

Cause 2 of 2: CreateFleet refuses a request-type fleet that carries ExcessCapacityTerminationPolicy.
AWS: recorded behavior only. The recordings create both a maintain-type and a request-type fleet with ExcessCapacityTerminationPolicy='termination' in the same call shape; AWS accepts both (the policy is simply inert for a request fleet) and the request fleet reaches state 'active' with its instance. It is ModifyFleet, not CreateFleet, that refuses a request fleet — with FleetNotInModifiableState and the fixed text 'Fleet Request: ' + the FleetId + ' is not a modifiable fleet request type.'
Emulator: CreateFleet refuses with InvalidParameterCombination 'excessCapacityTerminationPolicy is supported only for fleets of type maintain', so the request fleet is never created and the ModifyFleet refusal under test is unreachable.
Why: a caller that passes one fleet template for both fleet types — which AWS accepts — has its request fleet rejected outright, and the error it gets names a parameter combination AWS allows.
Failing check: ec2__events.modify-request-fleet-rejected-emits-no-modify-state-change

Fix: cause 1 in the EC2 fleet state machine's EventBridge publisher; cause 2 in the CreateFleet handler's parameter validation (do not refuse ExcessCapacityTerminationPolicy for Type='request'), with the modifiable-state refusal belonging to ModifyFleet.

Traces: the two failing checks named above.

## Evidence
Cause 1 — Expected sub-types {'submitted','active'} on the rule's queue for the fleet ARN after CreateFleet. Actual: AssertionError: after CreateFleet: the rule's queue holds fleet sub-types [], missing ['active', 'submitted'].
Cause 2 — Expected CreateFleet(Type='request', ExcessCapacityTerminationPolicy='termination') to succeed and ModifyFleet on it to be refused ('FleetNotInModifiableState', 'Fleet Request: <fleet-id> is not a modifiable fleet request type.'). Actual: botocore ClientError (InvalidParameterCombination) when calling the CreateFleet operation: excessCapacityTerminationPolicy is supported only for fleets of type maintain.

## Steps to Reproduce
1. Create a launch template and a rule for the EC2 Fleet State Change detail-type with an SQS target.
2. CreateFleet Type='maintain' with ExcessCapacityTerminationPolicy='termination' — the queue receives no 'submitted'/'active' event.
3. CreateFleet Type='request' with the same ExcessCapacityTerminationPolicy — the call is refused InvalidParameterCombination instead of creating the fleet.
