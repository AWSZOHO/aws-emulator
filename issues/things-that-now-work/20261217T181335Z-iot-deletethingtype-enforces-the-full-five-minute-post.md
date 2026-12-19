Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.create-thing-conflicting-type-fails iot.create-thing-unknown-billing-group-rejected-known-group-read-back iot.list-thing-types-item-agrees-with-describe-through-deprecation iot.list-things-item-agrees-with-describe-thing iot.thing-type-create-properties-read-back-member-by-member iot.thing-type-create-response-identifies-the-type iot.thing-type-mqtt5-configuration-update-preserves-other-properties iot.update-thing-type-unknown-name-rejected
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 1bea6cbba1ddfb2a558134576c80b502acee0c88

# iot: DeleteThingType enforces the full five-minute post-deprecation wait as a wall-clock block, so a deprecated thing type with no things attached cannot be deleted and the thing-type lifecycle check never reaches a verdict

> _Note: this issue was identified against the code base at commit `1bea6cbba1ddfb2a558134576c80b502acee0c88`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteThingType

## Description
One cause (Cause 1 of 1), grounded in failing check iot.create-thing-conflicting-type-fails, which is killed at its 60s process budget without ever reporting a verdict.

AWS: Smithy: DeleteThingType (input thingTypeName, ThingTypeName len 1..128, pattern ^[a-zA-Z0-9:_-]+$) documents the delete procedure — "To delete a thing type, first mark it as deprecated by calling DeprecateThingType, then remove any associated things by calling UpdateThing to change the thing type on any associated thing, and finally use DeleteThingType to delete the thing type" — and models InvalidRequestException (HTTP 400, "The request is not valid") for a delete that may not happen yet. The model says nothing about how long after a deprecation the delete has to be refused: recorded behavior only. What the recording shows is the complete scenario — CreateThingType, CreateThing, the conflicting CreateThing refusal, DescribeThing, then the teardown that calls DeprecateThingType and retries DeleteThingType on InvalidRequestException — finishing inside the check's budget, i.e. a deprecated thing type that has no things associated with it becomes deletable promptly rather than only after a full five minutes of wall clock have elapsed.

Emulator: DeleteThingType refuses for a hard-coded 300s measured on the wall clock from the recorded deprecation instant. crate::state::thing_type_deletion defines DEPRECATION_DELETION_WAIT = Duration::from_secs(5 * 60) and delete_thing_type() answers ThingTypeDeletionRefusal::WithinDeprecationWait whenever now.duration_since(deprecation_date) < that wait, which ops/delete_thing_type.rs maps to 400 InvalidRequestException with the message "Cannot delete thing type : <thingTypeName>. Please wait for 5 minutes after deprecation and then retry" (fixed text: "Cannot delete thing type : " ... ". Please wait for 5 minutes after deprecation and then retry"; variable part: the thingTypeName the request named, with the minute count derived from the constant). The refusal is ordered BEFORE the associated-things precondition, so it is answered even for a type nothing is associated with, and no call a client can make clears it — only the passage of five minutes of real time does. The check's teardown deprecates the type and then retries DeleteThingType every 20s while the refusal is InvalidRequestException, so it can never succeed inside the suite's 60s per-check budget; the process is killed and the check's own assertions (the conflicting CreateThing must answer ResourceAlreadyExistsException with "Thing <thingName> already exists in account with different attributes", and the rejected create must leave DescribeThing with no thingTypeName) never produce a verdict.

Why: a client that follows AWS's documented procedure to the letter — deprecate, detach things, delete — is refused for five minutes of wall clock by an emulator whose whole point is that a sequence of API calls settles promptly. Any provisioning teardown, integration test or CloudFormation delete that creates and then removes a thing type blocks or fails against the emulator where it succeeds against AWS, and because the refusal is time-based rather than state-based no retry or extra call can get past it.

Fix: the DeleteThingType precondition in services/service-com-amazonaws-iot-awsiotservice/src/state/thing_type_deletion.rs (the WithinDeprecationWait branch of ComAmazonawsIotAwsiotserviceState::delete_thing_type and the DEPRECATION_DELETION_WAIT constant it reads) and its handler services/service-com-amazonaws-iot-awsiotservice/src/ops/delete_thing_type.rs. Hypothesis: the wait should not be a wall-clock block that nothing can clear — either it must not gate a type with no associated things, or it must be settled on the emulator's own terms rather than by elapsed real time, so the documented deprecate-then-delete sequence completes.

Traces: iot.create-thing-conflicting-type-fails (verdict mismatch; "the check timed out: its process outlived its 60s budget and was killed").

## Evidence
Expected (AWS, from the recording): the deprecate-then-delete teardown of a thing type with no things associated completes, and the check reports a verdict on its assertions — CreateThing for an existing thingName with a different thingTypeName is refused ResourceAlreadyExistsException "Thing <thingName> already exists in account with different attributes", and DescribeThing afterwards reports no thingTypeName.

Actual (emulator): the check never terminates. DeleteThingType answers 400 InvalidRequestException "Cannot delete thing type : <thingTypeName>. Please wait for 5 minutes after deprecation and then retry" on every attempt for 300s after DeprecateThingType, because state/thing_type_deletion.rs holds DEPRECATION_DELETION_WAIT = Duration::from_secs(5 * 60) and delete_thing_type() compares it against SystemTime::now() read in ops/delete_thing_type.rs, returning WithinDeprecationWait before it even looks at whether any thing is still associated. The suite reports: "[mismatch] iot.create-thing-conflicting-type-fails — Error: the check timed out: its process outlived its 60s budget and was killed". The 20s-interval retry loop the check uses for the delete cannot clear a 300s wall-clock wait inside a 60s budget, so the conflicting-create assertions are never evaluated.

## Steps to Reproduce
1. iot.create_thing_type(thingTypeName="sim2real-behav-thingtype-<suffix>") — succeeds.
2. iot.create_thing(thingName="sim2real-behav-thing-conflict-<suffix>") — succeeds.
3. iot.create_thing(thingName=<same name>, thingTypeName=<the type from step 1>) — expected ResourceAlreadyExistsException.
4. iot.describe_thing(thingName=<same name>) — expected no thingTypeName.
5. iot.delete_thing(thingName=<same name>), then iot.deprecate_thing_type(thingTypeName=<the type>).
6. iot.delete_thing_type(thingTypeName=<the type>) — the emulator answers 400 InvalidRequestException "Cannot delete thing type : <name>. Please wait for 5 minutes after deprecation and then retry", and keeps answering it on every retry for five minutes of wall clock even though no thing is associated with the type any more, so the check's bounded retry loop outlives its 60s budget and is killed.

Replay: iot.create-thing-conflicting-type-fails.
