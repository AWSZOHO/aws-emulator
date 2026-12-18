Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-connector-name-and-settings-refusals
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-connector-name-and-settings-refusals
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|UpdateConnector|4xx->2xx|$.__type
Issue-Key: mgn|UpdateConnector|4xx->2xx|$.message
Issue-Key: mgn|UpdateConnector|4xx->2xx|$.reason
Issue-Key: mgn|UpdateConnector|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mgn|UpdateConnector|4xx->2xx|status
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-51926441dc22c8900"].ssmCommandConfig.s3OutputEnabled
Issue-Key: mgn|UpdateConnector|4xx->2xx|$.code
Issue-Key: mgn|UpdateConnector|2xx->2xx|$.ssmCommandConfig.s3OutputEnabled
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 568d8b0ef672b3ee7f9e113d68e1740e76c4db72

# mgn UpdateConnector performs no validation or name-conflict check, and persists the configuration it should refuse

> _Note: this issue was identified against the code base at commit `568d8b0ef672b3ee7f9e113d68e1740e76c4db72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnector

## Description
mgn's UpdateConnector handler applies whatever the request carries: it neither validates the ssmCommandConfig structure nor checks the new name against the connectors that already exist, so two updates AWS refuses are accepted with 200 and the refused settings are written into connector state and then re-served by ListConnectors and by later UpdateConnector responses. This is ONE bundle of 4 causes; ALL FOUR must be closed before this issue is submitted.

Cause 1 of 4 — UpdateConnector accepts an ssmCommandConfig that enables S3 output without naming a bucket.
AWS: Smithy: UpdateConnector -> input member ssmCommandConfig targets ConnectorSsmCommandConfig {s3OutputEnabled @required, cloudWatchOutputEnabled @required, outputS3BucketName (pattern ^[a-zA-Z0-9.\-_]{1,255}$), cloudWatchLogGroupName}; modeled errors ValidationException (@httpError 400), ResourceNotFoundException (404), UninitializedAccountException (400). The model does not state the cross-member rule, so for the rule itself this is recorded behavior only: a request whose ssmCommandConfig sets s3OutputEnabled true while omitting outputS3BucketName is refused with HTTP 400, header x-amzn-errortype: ValidationException, and body {"message": "Connector SSM command configuration is missing outputS3BucketName", "reason": "OTHER", "__type": "com.amazon.mgn#ValidationException"}. The whole message is fixed text for this error class — the only name in it, outputS3BucketName, is the model member name, not a value from the request — so it must be reproduced verbatim, with reason OTHER and the __type above.
Emulator: answers HTTP 200 with a normal Connector body; no message, no reason, no __type, no x-amzn-errortype header.
Why: a client that enables S3 output but forgets the bucket is told the connector is configured, and goes on believing SSM command output is being delivered to S3 when no bucket was ever recorded; error-handling paths keyed on ValidationException/reason OTHER never run.
Fix: UpdateConnector's input validation in the mgn service crate — reject the config before it reaches state, raising the modeled ValidationException.
Traces: mgn-connector-name-and-settings-refusals#task#4.

Cause 2 of 4 — the refused configuration is persisted and re-served by ListConnectors.
AWS: Smithy: ListConnectors -> items of ConnectorsList (element shape Connector), @http POST /ListConnectors code 200. Recorded behavior: because the update in cause 1 is refused, connector state is unchanged, so the listed connector still reports ssmCommandConfig.s3OutputEnabled false.
Emulator: the listed connector (matched by its arn) reports ssmCommandConfig.s3OutputEnabled true — the refused update was written to state anyway.
Why: the emulator's inventory of connectors disagrees with AWS's about which connectors deliver SSM output to S3, so a client reading the listing to audit or reconcile connector settings sees a configuration AWS never accepted. This is a state-mutation defect, distinct from the serializer defect in open issue 20261209T172621Z-mgn-connector-responses-omit-the-defaulted-ssmcommandconfig-structure.md (which is about ssmCommandConfig being absent, not wrong), and it is not covered by it.
Fix: UpdateConnector's connector-state update — the mutation must not be applied when validation fails.
Traces: mgn-connector-name-and-settings-refusals#task#5.

Cause 3 of 4 — UpdateConnector does not enforce connector-name uniqueness.
AWS: Smithy: UpdateConnector -> input name targets ConnectorName (length 1..256, pattern ^[A-Za-z0-9_-]+$); the model binds no conflict error to this operation, so this is recorded behavior only: renaming a connector to a name another connector already holds is refused with HTTP 409 and body {"message": "Connector with the same name already exists.", "code": "ConnectorNameAlreadyExists", "__type": "com.amazon.mgn#ConflictException"}, plus an x-amzn-errortype header. The message is entirely fixed text for this error class (it names neither the connector nor the colliding name); code and __type are as quoted.
Emulator: answers HTTP 200 and applies the duplicate name, so two connectors end up sharing one name.
Why: a client relying on the connector name as a unique handle (the mgn console and scripts select connectors by name) silently creates an ambiguous inventory, and its conflict-handling branch — retry with a suffix, surface the collision to the user — never executes.
Fix: UpdateConnector's handler/validation — check the requested name against existing connectors and raise the ConflictException before mutating state.
Traces: mgn-connector-name-and-settings-refusals#task#6.

Cause 4 of 4 — a later UpdateConnector response echoes the refused s3OutputEnabled instead of the connector's true setting.
AWS: Smithy: UpdateConnector -> output shape Connector, @http POST /UpdateConnector code 200, carrying ssmCommandConfig. Recorded behavior: after the refusals above left the connector untouched, a subsequent accepted update returns ssmCommandConfig.s3OutputEnabled false, matching stored state.
Emulator: returns ssmCommandConfig.s3OutputEnabled true.
Why: the operation's own response is the authoritative read-back of what was stored, so a client that re-reads the connector from its update response is confirmed in a setting AWS never accepted — the divergence outlives the single bad request.
Fix: the same UpdateConnector handler/state pair; once the invalid update is refused (causes 1-2), the output serializer must project the stored config.
Traces: mgn-connector-name-and-settings-refusals#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 74.3%, 18 diverged steps). All four causes are mismatch clusters of fixture mgn-connector-name-and-settings-refusals, service mgn.

Cause 1 (mgn-connector-name-and-settings-refusals#task#4, UpdateConnector, expected 400, got 200):
  status: expected 400, got 200
  $.message: missing (expected 'Connector SSM command configuration is missing outputS3BucketName', got None)
  $.reason: missing (expected 'OTHER', got None)
  $.__type: missing (expected 'com.amazon.mgn#ValidationException', got None)
  $headers.x-amzn-errortype: missing (expected ValidationException, got None)

Cause 2 (mgn-connector-name-and-settings-refusals#task#5, ListConnectors, 200 vs 200):
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-51926441dc22c8900"].ssmCommandConfig.s3OutputEnabled: value_mismatch (expected False, got True)
  (the connector id/ARN is a per-run value; the requirement is that the flag still reads false because the update was refused)

Cause 3 (mgn-connector-name-and-settings-refusals#task#6, UpdateConnector, expected 409, got 200):
  status: expected 409, got 200
  $.message: missing (expected 'Connector with the same name already exists.', got None)
  $.code: missing (expected 'ConnectorNameAlreadyExists', got None)
  $.__type: missing (expected 'com.amazon.mgn#ConflictException', got None)
  $headers.x-amzn-errortype: missing

Cause 4 (mgn-connector-name-and-settings-refusals#task#7, UpdateConnector, 200 vs 200):
  $.ssmCommandConfig.s3OutputEnabled: value_mismatch (expected False, got True)

No divergence in this bundle is marked stub_path or owned_by in the replay report. Related but non-covering open issues: 20261209T172621Z-mgn-connector-responses-omit-the-defaulted-ssmcommandconfig-structure.md, 20261210T193107Z-mgn-application-and-connector-list-serializers-skip-default.md, 20261213T142403Z-mgn-createconnector-refuses-a-valid-create-with-409.md.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-connector-name-and-settings-refusals, step task#4 — POST /UpdateConnector for an existing connector with ssmCommandConfig {"s3OutputEnabled": true, "cloudWatchOutputEnabled": false} and NO outputS3BucketName. Expect 400 ValidationException ('Connector SSM command configuration is missing outputS3BucketName', reason OTHER); the emulator answers 200 and applies the config.
4. Same fixture, step task#5 — POST /ListConnectors: the connector's ssmCommandConfig.s3OutputEnabled reads true on the emulator, false on AWS.
5. Same fixture, step task#6 — POST /UpdateConnector renaming the connector to a name another connector already holds. Expect 409 ConflictException with code ConnectorNameAlreadyExists and message 'Connector with the same name already exists.'; the emulator answers 200 and applies the duplicate name.
6. Same fixture, step task#7 — POST /UpdateConnector with a valid change: the 200 body reports ssmCommandConfig.s3OutputEnabled true instead of false.
7. Re-replay every fixture#step listed in Traces/trace_ids to confirm all four causes are closed.
