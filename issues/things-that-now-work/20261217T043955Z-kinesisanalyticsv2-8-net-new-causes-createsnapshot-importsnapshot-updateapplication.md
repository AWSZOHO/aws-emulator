Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesisanalyticsv2.add-cloudwatch-logging-option-without-version-or-conditional-token-rejected kinesisanalyticsv2.checkpointing-turned-off-while-snapshots-stay-enabled-rejected kinesisanalyticsv2.create-snapshot-reserved-prefix-in-any-letter-case-rejected kinesisanalyticsv2.enhanced-snapshot-of-an-application-not-yet-running-rejected kinesisanalyticsv2.custom-metrics-level-under-default-monitoring-configuration-type-rejected kinesisanalyticsv2.log-level-update-with-the-default-configuration-type-rejected kinesisanalyticsv2.enhanced-snapshot-exported-savepoint-imports-as-a-new-snapshot kinesisanalyticsv2.import-snapshot-under-a-name-a-ready-snapshot-holds-rejected kinesisanalyticsv2.enhanced-snapshot-name-held-by-a-ready-snapshot-refuses-a-second-create kinesisanalyticsv2.import-snapshot-from-a-prefix-without-savepoint-metadata-rejected kinesisanalyticsv2.import-snapshot-reserved-prefix-in-any-letter-case-rejected kinesisanalyticsv2.update-application-object-version-picks-which-upload-of-one-code-key-runs
Issue-Shape-Id: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Key: kinesisanalyticsv2.add-cloudwatch-logging-option-without-version-or-conditional-token-rejected|run#30|AssertionError|assert got == ("InvalidArgumentException",
Issue-Key: kinesisanalyticsv2.checkpointing-turned-off-while-snapshots-stay-enabled-rejected|_refusal#26|AssertionError|raise AssertionError(f"the update was accepted: {answer!r}")
Issue-Key: kinesisanalyticsv2.create-snapshot-reserved-prefix-in-any-letter-case-rejected|run#14|AssertionError|assert got == (
Issue-Key: kinesisanalyticsv2.enhanced-snapshot-of-an-application-not-yet-running-rejected|run#22|AssertionError|assert refused["Code"] == "InvalidApplicationConfigurationException", (
Issue-Key: kinesisanalyticsv2.custom-metrics-level-under-default-monitoring-configuration-type-rejected|_denied#24|AssertionError|raise AssertionError(f"the update was accepted: {resp.get('ApplicationDetail', resp)!r}")
Issue-Key: kinesisanalyticsv2.log-level-update-with-the-default-configuration-type-rejected|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: kinesisanalyticsv2.enhanced-snapshot-exported-savepoint-imports-as-a-new-snapshot|run#52|AssertionError|assert exported_prefix == f"{_EXPORT_PREFIX}{export_op}/data/", (
Issue-Key: kinesisanalyticsv2.import-snapshot-under-a-name-a-ready-snapshot-holds-rejected|run#39|AssertionError|assert prefix == f"{_SAVEPOINTS}{export_op}/data/", (
Issue-Key: kinesisanalyticsv2.enhanced-snapshot-name-held-by-a-ready-snapshot-refuses-a-second-create|run#33|AssertionError|assert again == ("ResourceInUseException", (
Issue-Key: kinesisanalyticsv2.import-snapshot-from-a-prefix-without-savepoint-metadata-rejected|_error#24|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: kinesisanalyticsv2.import-snapshot-reserved-prefix-in-any-letter-case-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {answer!r}")
Issue-Key: kinesisanalyticsv2.update-application-object-version-picks-which-upload-of-one-code-key-runs|_refusal#32|AssertionError|raise AssertionError(f"the request was accepted: {got.get('ApplicationDetail', got)!r}")
Issue-Finder-Service: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Trace-Services: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: 30130524703634cb56c1992e655db1ce8d01cd00

# kinesisanalyticsv2: 8 net-new causes — CreateSnapshot/ImportSnapshot/UpdateApplication validations are skipped or answered with emulator-authored codes and messages, and ExportedPrefix is composed wrongly

> _Note: this issue was identified against the code base at commit `30130524703634cb56c1992e655db1ce8d01cd00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApplication

## Description
Eight distinct root causes in the kinesisanalyticsv2 (Managed Service for Apache Flink, API version 2018-05-23) control plane, all grounded in failing behavioral checks of this suite. Each cause must be closed before submitting.

Cause 1 of 8: AddApplicationCloudWatchLoggingOption's "neither version id nor conditional token" refusal uses an emulator-authored sentence.
AWS: Smithy AddApplicationCloudWatchLoggingOption.CurrentApplicationVersionId and .ConditionalToken are both optional members and the operation declares InvalidArgumentException (client, HTTP 400). A call that sends neither is refused HTTP 400 InvalidArgumentException with the message 'CurrentApplicationVersionId or ConditionalToken parameter should be provided for application with RuntimeEnvironment: <RuntimeEnvironment>'. Fixed text: 'CurrentApplicationVersionId or ConditionalToken parameter should be provided for application with RuntimeEnvironment: '; the variable part is the target application's RuntimeEnvironment read from state (FLINK-1_20 in the recording).
Emulator: the code is right but the message reads 'You must provide the CurrentApplicationVersionId or the ConditionalToken.' — it is neither AWS's wording nor does it name the application's runtime.
Why: a client that matches on the refusal text (or surfaces it to an operator) sees a sentence AWS never emits and cannot tell which runtime drove the requirement.
Fix: the AddApplicationCloudWatchLoggingOption handler's validation (the message template it builds for the missing-version/token refusal).
Traces: kinesisanalyticsv2.add-cloudwatch-logging-option-without-version-or-conditional-token-rejected.

Cause 2 of 8: UpdateApplication accepts turning checkpointing off while snapshots stay enabled.
AWS: Smithy UpdateApplication declares InvalidArgumentException (client, 400). An update whose FlinkApplicationConfigurationUpdate.CheckpointConfigurationUpdate sets ConfigurationTypeUpdate=CUSTOM with CheckpointingEnabledUpdate=false while ApplicationSnapshotConfiguration.SnapshotsEnabled is true is refused HTTP 400 InvalidArgumentException with the message 'Checkpoints must be enabled if snapshots are enabled (starting from Flink 1.15)' (fixed text, no variable parts), and the application keeps its version and its checkpoint configuration.
Emulator: the update is accepted — it answers 200 with ApplicationVersionId 2 and CheckpointConfigurationDescription {ConfigurationType: CUSTOM, CheckpointingEnabled: false} while ApplicationSnapshotConfigurationDescription still reads SnapshotsEnabled true.
Why: a client can drive an application into a state AWS forbids (snapshots on, checkpointing off), and the version counter advances on an update AWS rejects.
Fix: UpdateApplication's configuration validation (the cross-check between CheckpointConfiguration and ApplicationSnapshotConfiguration).
Traces: kinesisanalyticsv2.checkpointing-turned-off-while-snapshots-stay-enabled-rejected.

Cause 3 of 8: CreateSnapshot against an application that is not RUNNING is refused with the wrong error class and an emulator-authored message.
AWS: Smithy CreateSnapshot declares InvalidApplicationConfigurationException (client, 400) alongside ResourceInUseException. Taking a snapshot of an application in READY (not RUNNING) is refused HTTP 400 InvalidApplicationConfigurationException with the message 'Application is not in Running state. Please retry when the application is running.' — all fixed text, no values interpolated.
Emulator: answers ResourceInUseException with 'Application <application name> is in READY status. Snapshot creation is only allowed when application is in RUNNING status' — wrong error code and a message built from the application name and status that AWS does not emit.
Why: ResourceInUseException and InvalidApplicationConfigurationException are different modeled error shapes, so a client that catches the modeled not-running error (or retries only on it) does not match the emulator's refusal at all.
Fix: the CreateSnapshot handler's application-state precondition (the error shape it raises and the message it builds).
Traces: kinesisanalyticsv2.create-snapshot-reserved-prefix-in-any-letter-case-rejected, kinesisanalyticsv2.enhanced-snapshot-of-an-application-not-yet-running-rejected.

Cause 4 of 8: UpdateApplication accepts custom monitoring values under ConfigurationTypeUpdate=DEFAULT.
AWS: Smithy UpdateApplication declares InvalidArgumentException (client, 400). An update whose MonitoringConfigurationUpdate sends ConfigurationTypeUpdate=DEFAULT together with MetricsLevelUpdate or LogLevelUpdate is refused HTTP 400 InvalidArgumentException with 'You are trying to provide custom values for the monitoring configuration. Please update using ConfigurationTypeUpdate as CUSTOM if you intend to use custom values for monitoring configuration.' (all fixed text), and the application's version and monitoring configuration are unchanged.
Emulator: both variants are accepted — the MetricsLevelUpdate=TASK/DEFAULT update and the LogLevelUpdate=DEBUG/DEFAULT update each return 200 and bump ApplicationVersionId to 2.
Why: a client gets no signal that its custom monitoring values were silently dropped or applied under a DEFAULT configuration type, and the application version advances on a request AWS refuses.
Fix: UpdateApplication's MonitoringConfigurationUpdate validation (DEFAULT must forbid any custom member).
Traces: kinesisanalyticsv2.custom-metrics-level-under-default-monitoring-configuration-type-rejected, kinesisanalyticsv2.log-level-update-with-the-default-configuration-type-rejected.

Cause 5 of 8: the exported savepoint prefix an ExportSnapshot operation reports is composed wrongly.
AWS: Smithy SnapshotOperationS3PrefixLocation.ExportedPrefix is documented as 'The full key prefix that the exported snapshot data was written to. This value includes the unique prefix that Managed Service for Apache Flink appends to KeyPrefix', and the recorded behavior shows that prefix is '<KeyPrefix><SnapshotOperationId>/data/' — the request's KeyPrefix (which already ends in '/'), then the operation id, then the literal 'data/' — and the export writes '<ExportedPrefix>_metadata' into the bucket.
Emulator: ExportedPrefix reads '<KeyPrefix>/<SnapshotOperationId>' — an extra separator is inserted after a KeyPrefix that already ends in '/' and the trailing '/data/' segment is missing (observed 'exports//<operation id>' for KeyPrefix 'exports/', and 'savepoints//<operation id>' for KeyPrefix 'savepoints/').
Why: a client that lists or re-imports the exported savepoint under the prefix the service reports addresses a key prefix that does not match where the data was written, so the export cannot be consumed.
Fix: the ExportSnapshot handler / snapshot-operation state that composes ExportedPrefix for the operation's SnapshotOperationLocationDescription.
Traces: kinesisanalyticsv2.enhanced-snapshot-exported-savepoint-imports-as-a-new-snapshot, kinesisanalyticsv2.import-snapshot-under-a-name-a-ready-snapshot-holds-rejected.

Cause 6 of 8: CreateSnapshot's duplicate-name refusal message does not match AWS's wording.
AWS: Smithy CreateSnapshot declares ResourceInUseException (client, 400). Creating a snapshot whose name is already held by a READY snapshot is refused HTTP 400 ResourceInUseException with 'Snapshot with name <snapshot name> already exists under account <account id>. Delete the existing snapshot before reusing the name.' The fixed text is 'Snapshot with name ', ' already exists under account ', '. Delete the existing snapshot before reusing the name.'; the variable parts are the requested snapshot name and the caller's account id, both unquoted.
Emulator: the code is right but the message reads "Snapshot '<snapshot name>' already exists under account '<account id>'." — the values are quoted and the closing 'Delete the existing snapshot before reusing the name.' sentence is missing.
Why: the refusal no longer tells a client what to do about the collision and does not match AWS's text.
Fix: the CreateSnapshot handler's name-collision refusal message.
Traces: kinesisanalyticsv2.enhanced-snapshot-name-held-by-a-ready-snapshot-refuses-a-second-create.

Cause 7 of 8: ImportSnapshot accepts a source prefix that holds no valid Flink savepoint.
AWS: Smithy ImportSnapshot declares InvalidArgumentException (client, 400). An import whose ImportSourceConfiguration.SourceS3PrefixLocation points at a prefix with no savepoint metadata (_metadata) is refused HTTP 400 InvalidArgumentException with 'The specified S3 path does not contain a valid flink savepoint. Please provide the S3 path to a valid flink savepoint directory' (all fixed text), no snapshot is created, and DescribeSnapshot/ListSnapshotOperations for that name answer ResourceNotFoundException.
Emulator: the import is accepted — it answers 200 with SnapshotStatus CREATING, SnapshotOperationStatus IN_PROGRESS and a minted SnapshotArn, so a snapshot that AWS never creates exists.
Why: a client receives a snapshot handle for data that is not a savepoint, and the later restore fails far from the call that caused it; it also masks the reserved-name validation that follows this check in the same scenario.
Fix: ImportSnapshot's source validation (verify the source prefix holds a Flink savepoint before accepting the operation).
Traces: kinesisanalyticsv2.import-snapshot-from-a-prefix-without-savepoint-metadata-rejected, kinesisanalyticsv2.import-snapshot-reserved-prefix-in-any-letter-case-rejected.

Cause 8 of 8: UpdateApplication accepts an S3 ObjectVersionUpdate that the code key never had.
AWS: Smithy UpdateApplication declares InvalidArgumentException (client, 400). An update whose ApplicationCodeConfigurationUpdate.CodeContentUpdate.S3ContentLocationUpdate names an ObjectVersionUpdate that does not exist for that bucket/key is refused HTTP 400 InvalidArgumentException with 'Please check the role provided or validity of S3 location you provided. We are unable to get the specified fileKey: <file key> in the specified bucket: <bucket name> with version id: <object version id>'. Fixed text: 'Please check the role provided or validity of S3 location you provided. We are unable to get the specified fileKey: ', ' in the specified bucket: ', ' with version id: '; the variable parts are the FileKeyUpdate, the bucket named by BucketARNUpdate and the requested ObjectVersionUpdate. The application keeps its version and the object version it was created with.
Emulator: the update is accepted — 200 with ApplicationVersionId 2 and S3ApplicationCodeLocationDescription.ObjectVersion set to the non-existent version id.
Why: the application is left pointing at code that cannot be fetched, and a client gets no error at the call that introduced the bad reference.
Fix: UpdateApplication's code-location validation (resolve bucket/key/object version against S3 before accepting the update).
Traces: kinesisanalyticsv2.update-application-object-version-picks-which-upload-of-one-code-key-runs.

## Evidence
Cause 1 — expected ('InvalidArgumentException', 'CurrentApplicationVersionId or ConditionalToken parameter should be provided for application with RuntimeEnvironment: FLINK-1_20'); actual ('InvalidArgumentException', 'You must provide the CurrentApplicationVersionId or the ConditionalToken.').
Cause 2 — expected ('InvalidArgumentException', 'Checkpoints must be enabled if snapshots are enabled (starting from Flink 1.15)'); actual: 200, 'the update was accepted' with ApplicationVersionId 2 and CheckpointConfigurationDescription {'ConfigurationType': 'CUSTOM', 'CheckpointingEnabled': False} while ApplicationSnapshotConfigurationDescription keeps SnapshotsEnabled true.
Cause 3 — expected ('InvalidApplicationConfigurationException', 'Application is not in Running state. Please retry when the application is running.'); actual ('ResourceInUseException', 'Application <app> is in READY status. Snapshot creation is only allowed when application is in RUNNING status'); the second check reports "CreateSnapshot on a READY application answered 'ResourceInUseException'".
Cause 4 — expected ('InvalidArgumentException', 'You are trying to provide custom values for the monitoring configuration. Please update using ConfigurationTypeUpdate as CUSTOM if you intend to use custom values for monitoring configuration.'); actual: both updates accepted (AssertionError 'the update was accepted' / 'the call was expected to be refused but returned ...', ApplicationVersionId 2).
Cause 5 — expected ExportedPrefix '<KeyPrefix><SnapshotOperationId>/data/'; actual 'exports//c5afc171-3772-9237-553a-bc7e10a67918' (KeyPrefix 'exports/') and 'savepoints//3a00c1bb-28ea-d2e7-5d5e-783b66c0c464' (KeyPrefix 'savepoints/') — an inserted separator and no 'data/' segment.
Cause 6 — expected ('ResourceInUseException', 'Snapshot with name <name> already exists under account <account>. Delete the existing snapshot before reusing the name.'); actual ('ResourceInUseException', "Snapshot '<name>' already exists under account '<account>'.").
Cause 7 — expected ('InvalidArgumentException', 'The specified S3 path does not contain a valid flink savepoint. Please provide the S3 path to a valid flink savepoint directory'); actual: HTTP 200 {'SnapshotArn': 'arn:aws:kinesisanalytics:<region>:<account>:snapshot/<name>', 'SnapshotStatus': 'CREATING', 'SnapshotOperationId': '<id>', 'SnapshotOperationStatus': 'IN_PROGRESS'}.
Cause 8 — expected ('InvalidArgumentException', 'Please check the role provided or validity of S3 location you provided. We are unable to get the specified fileKey: <key> in the specified bucket: <bucket> with version id: <version>'); actual: 200 with ApplicationVersionId 2 and ObjectVersion '00000000000000000000000000000000'.

## Steps to Reproduce
Replay the listed kinesisanalyticsv2 behavioral checks against the emulator. In outline: (1) AddApplicationCloudWatchLoggingOption on a FLINK-1_20 application with neither CurrentApplicationVersionId nor ConditionalToken; (2) UpdateApplication with CheckpointConfigurationUpdate {ConfigurationTypeUpdate: CUSTOM, CheckpointingEnabledUpdate: false} on an app whose ApplicationSnapshotConfiguration.SnapshotsEnabled is true; (3) CreateSnapshot on an application in READY; (4) UpdateApplication with MonitoringConfigurationUpdate {ConfigurationTypeUpdate: DEFAULT, MetricsLevelUpdate: TASK} and again with {ConfigurationTypeUpdate: DEFAULT, LogLevelUpdate: DEBUG}; (5) CreateSnapshot of a running app, ExportSnapshot to an S3 KeyPrefix, then read SnapshotDestinationLocationDescription.S3PrefixLocation.ExportedPrefix from the operation detail and list the bucket under it; (6) CreateSnapshot twice with the same name while the first snapshot is READY; (7) ImportSnapshot from a prefix containing no _metadata; (8) UpdateApplication with S3ContentLocationUpdate.ObjectVersionUpdate set to a 32-zero version id the key never had.
