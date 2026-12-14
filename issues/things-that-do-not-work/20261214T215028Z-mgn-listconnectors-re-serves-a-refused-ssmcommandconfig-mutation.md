Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-connector-name-and-settings-refusals
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-connector-name-and-settings-refusals
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-a71d3800859c0a3e0"].ssmCommandConfig.s3OutputEnabled
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: bf678b0057790634eba303d1376a1e3a1cc408fe

# mgn ListConnectors re-serves a refused ssmCommandConfig mutation

> _Note: this issue was identified against the code base at commit `bf678b0057790634eba303d1376a1e3a1cc408fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConnectors

## Description
ListConnectors on the mgn emulator reports a connector's ssmCommandConfig.s3OutputEnabled as true after an UpdateConnector call that AWS refuses, i.e. the listing serves a configuration that was never accepted. This is ONE cause.

Cause 1 of 1: ListConnectors re-serves the connector configuration from a mutation AWS refused.

AWS: Smithy: ListConnectors -> @http POST /ListConnectors code 200, output member items targets ConnectorsList whose element is the Connector structure; Connector.ssmCommandConfig targets ConnectorSsmCommandConfig {s3OutputEnabled @required Boolean, cloudWatchOutputEnabled @required Boolean, outputS3BucketName (pattern ^[a-zA-Z0-9.\-_]{1,255}$), cloudWatchLogGroupName}. The cross-member rule that bans s3OutputEnabled=true without outputS3BucketName is not in the model, so for that part this is recorded behavior only: AWS refuses such an UpdateConnector with HTTP 400 / x-amzn-errortype ValidationException, so the connector's stored configuration is unchanged and a subsequent ListConnectors still reports that connector with ssmCommandConfig.s3OutputEnabled false. The requirement is the invariant, not the recorded id: for every connector in items, the s3OutputEnabled the listing projects is the one AWS accepted and stored; the connectorID/arn used to match the element is a per-run value.

Emulator: the connector element in items (matched by its arn) reports ssmCommandConfig.s3OutputEnabled true. Status is 200 as expected and the rest of the element matches; only the flag diverges, because the emulator accepted and persisted the UpdateConnector it should have refused with ValidationException.

Why: a client that reads ListConnectors to audit or reconcile connector settings — which connectors deliver SSM command output to S3 — sees a configuration AWS never accepted, so its inventory disagrees with the real service. Worse, the flag reads enabled while no outputS3BucketName was ever recorded, so the client believes output is being delivered to a bucket that does not exist in the connector's configuration at all.

Fix: the UpdateConnector connector-state mutation in the mgn service crate (the state write, not the ListConnectors serializer): the mutation must not be applied when the ssmCommandConfig fails validation, so the listing projects only accepted state. ListConnectors itself projects state faithfully.

Traces: mgn-connector-name-and-settings-refusals#task#5.

Relation to existing open issues: open issue 20261214T141406Z-mgn-updateconnector-performs-no-validation-or-name-conflict.md describes the same family of faults and names a ListConnectors step among its causes, but its replay key for that cause is pinned to a different connector ARN (connector-51926441dc22c8900) and the replay report does NOT mark this cluster as owned by it, so this cluster is not covered and is filed net-new here. Also related but non-covering: 20261209T172621Z-mgn-connector-responses-omit-the-defaulted-ssmcommandconfig-structure.md (ssmCommandConfig absent, not wrong) and 20261210T193107Z-mgn-application-and-connector-list-serializers-skip-default.md.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, score 74.3%, 343 steps (255 passed, 78 mismatched, 10 blocked), 15 divergence clusters. This cluster: service mgn, operation ListConnectors, verdict mismatch, fixture mgn-connector-name-and-settings-refusals, step task#5, expected_status 200, actual_status 200, affected_count 1, stub_path empty, owned_by empty.

Detail as reported:
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-a71d3800859c0a3e0"].ssmCommandConfig.s3OutputEnabled: value_mismatch (expected False, got True)

The arn in the JSON path is a per-run generated value and is not part of the requirement; the requirement is that the listed connector still reports s3OutputEnabled false because the preceding UpdateConnector (same fixture, step task#4 — ssmCommandConfig {"s3OutputEnabled": true, "cloudWatchOutputEnabled": false} with no outputS3BucketName) is refused with HTTP 400, header x-amzn-errortype: ValidationException, body {"message": "Connector SSM command configuration is missing outputS3BucketName", "reason": "OTHER", "__type": "com.amazon.mgn#ValidationException"} — fixed text for that error class, the only name in it being the model member name outputS3BucketName. The emulator answered that step 200 and wrote the config to state.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Fixture mgn-connector-name-and-settings-refusals, step task#4: POST /UpdateConnector for an existing connector with ssmCommandConfig {"s3OutputEnabled": true, "cloudWatchOutputEnabled": false} and NO outputS3BucketName. AWS refuses with 400 ValidationException; the emulator answers 200 and persists the config.
4. Same fixture, step task#5 (the step this issue is filed on): POST /ListConnectors. Read the element whose arn is that connector: on AWS ssmCommandConfig.s3OutputEnabled is false (the update was refused, state unchanged); the emulator reports true.
5. Re-replay mgn-connector-name-and-settings-refusals#task#5 to confirm the fix: the listed connector must report s3OutputEnabled false.
