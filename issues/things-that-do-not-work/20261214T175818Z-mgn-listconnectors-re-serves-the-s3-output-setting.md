Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-connector-name-and-settings-refusals
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-connector-name-and-settings-refusals
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-4a460ffdeefe01590"].ssmCommandConfig.s3OutputEnabled
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 435a6df7c980f0f896adba0199877f615a513b37

# mgn ListConnectors re-serves the S3-output setting of a configuration UpdateConnector should have refused

> _Note: this issue was identified against the code base at commit `435a6df7c980f0f896adba0199877f615a513b37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConnectors

## Description
mgn's connector state accepts an ssmCommandConfig that AWS refuses, and ListConnectors then projects that refused configuration as the connector's real setting. This issue is grounded in the ListConnectors read-back step, whose replay key is NOT covered by any open issue's pointer (the replay report lists it with an empty owned_by).

Cause 1 of 1 - ListConnectors reports ssmCommandConfig.s3OutputEnabled true for a connector whose S3 output was never validly enabled.
AWS: Smithy: ListConnectors -> output items targets ConnectorsList (element Connector), @http POST /ListConnectors code 200, modeled errors UninitializedAccountException (@httpError 400) and ValidationException (400); the listed Connector carries ssmCommandConfig targeting ConnectorSsmCommandConfig (s3OutputEnabled, cloudWatchOutputEnabled, outputS3BucketName, cloudWatchLogGroupName). Smithy: UpdateConnector -> input ssmCommandConfig targets the same ConnectorSsmCommandConfig, output shape Connector, modeled errors ValidationException (400), ResourceNotFoundException (404), UninitializedAccountException (400). The model does not state the cross-member rule that turning on S3 output requires a bucket name, so for the rule itself this is recorded behavior only: an UpdateConnector whose ssmCommandConfig sets s3OutputEnabled true while omitting outputS3BucketName is refused with HTTP 400, header x-amzn-errortype: ValidationException and body {"message": "Connector SSM command configuration is missing outputS3BucketName", "reason": "OTHER", "__type": "com.amazon.mgn#ValidationException"} - the whole message is fixed text for this error class (its only name, outputS3BucketName, is the model's member name, not a request value). Because the update is refused, connector state is unchanged, so every later ListConnectors continues to report that connector's ssmCommandConfig.s3OutputEnabled as false.
Emulator: the connector in the ListConnectors 200 body (matched by its arn) reports ssmCommandConfig.s3OutputEnabled true - the refused update was written into connector state and is now re-served by the read path.
Why: a client that reads the connector listing to audit or reconcile which connectors deliver SSM command output to S3 is told S3 delivery is on for a connector AWS never accepted that setting for, with no bucket recorded anywhere. Reconciliation and drift-detection logic keyed on the listing therefore converges on a configuration that cannot exist on AWS, and the client never sees the ValidationException (reason OTHER) that should have stopped it.
Fix: mgn's connector state plus the UpdateConnector handler that mutates it - the ssmCommandConfig mutation must not be applied when the config fails validation, so the ListConnectors projection serves the stored (unchanged) config. This is a state-mutation/read-back defect, not the serializer omission described in open issue 20261209T172621Z-mgn-connector-responses-omit-the-defaulted-ssmcommandconfig-structure.md (ssmCommandConfig absent) nor the default-valued-member omission in 20261210T193107Z-mgn-application-and-connector-list-serializers-skip-default.md (member skipped), and it is not covered by either: here the structure is present and wrong.
Traces: mgn-connector-name-and-settings-refusals#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, score 74.3%, 18 diverged steps, 78 mismatched steps).

Divergence cluster (fixture mgn-connector-name-and-settings-refusals, step task#5, service mgn, operation ListConnectors, verdict mismatch, expected status 200, actual status 200, affected_count 1, stub_path empty, owned_by EMPTY):
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-4a460ffdeefe01590"].ssmCommandConfig.s3OutputEnabled: value_mismatch (expected False, got True)

The connector id/ARN in that path is a per-run value and is not part of the requirement; the requirement is that the listed connector's ssmCommandConfig.s3OutputEnabled still reads false, because the UpdateConnector that tried to set it true (same fixture, step task#4) is refused with 400 ValidationException and never reaches state.

Related but non-covering open issue: 20261214T141406Z-mgn-updateconnector-performs-no-validation-or-name-conflict.md describes the same root cause from the UpdateConnector side, but its Issue-Trace-Ids names only the bare fixture id with no #step, so the replay report does not bind this ListConnectors step to it (owned_by is empty) and a fixer replaying that issue's pointer would not re-run this read-back step.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Fixture mgn-connector-name-and-settings-refusals, step task#4 - POST /UpdateConnector for an existing connector with ssmCommandConfig {"s3OutputEnabled": true, "cloudWatchOutputEnabled": false} and no outputS3BucketName. AWS refuses this with HTTP 400, x-amzn-errortype: ValidationException and body {"message": "Connector SSM command configuration is missing outputS3BucketName", "reason": "OTHER", "__type": "com.amazon.mgn#ValidationException"}, leaving state untouched.
4. Representative step: same fixture, step task#5 - POST /ListConnectors and locate the connector by its arn. Expected ssmCommandConfig.s3OutputEnabled false (the refused update was never applied); the emulator reports true.
5. Re-replay mgn-connector-name-and-settings-refusals#task#5 to confirm the listing reports the stored, unmodified config.
