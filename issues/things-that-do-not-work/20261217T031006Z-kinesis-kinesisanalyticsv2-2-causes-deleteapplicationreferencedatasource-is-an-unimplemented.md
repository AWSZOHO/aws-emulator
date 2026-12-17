Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__kinesisanalyticsv2.delete-reference-data-source-missing-version-or-reference-id-rejected kinesis__kinesisanalyticsv2.update-application-without-version-or-conditional-token-rejected
Issue-Key: kinesis__kinesisanalyticsv2.delete-reference-data-source-missing-version-or-reference-id-rejected|run#26|AssertionError|assert got == (
Issue-Key: kinesis__kinesisanalyticsv2.update-application-without-version-or-conditional-token-rejected|run#22|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kinesis__kinesisanalyticsv2: 2 causes — DeleteApplicationReferenceDataSource is an unimplemented scaffold stub, and UpdateApplication's missing-version/token refusal does not name the runtime environment

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplicationReferenceDataSource

## Description
Two net-new root causes on Kinesis Analytics V2, both reached through the kinesis__kinesisanalyticsv2 behavioral checks. Note the separate ALREADY-FILED scaffold issue in this suite covers DescribeApplicationOperation only; DeleteApplicationReferenceDataSource is a different operation and file, and the open issue 20261022T071206Z-kinesis-analytics-v2-is-entirely-unreachable-router-refuses.md no longer describes what is observed (the service now answers; only these operations diverge).

Cause 1 of 2: DeleteApplicationReferenceDataSource is not implemented.
AWS: Smithy kinesisanalyticsv2#DeleteApplicationReferenceDataSource takes ApplicationName, CurrentApplicationVersionId and ReferenceId (all required) and declares InvalidArgumentException, InvalidRequestException, ResourceNotFoundException, ResourceInUseException and ConcurrentModificationException; on success it answers ApplicationARN and the new ApplicationVersionId. A fully-formed request against an application that has no reference data source is refused InvalidArgumentException with the fixed message "There are no References Associated with the Application that you would like to Delete.", and the application stays at its current version with its property groups untouched.
Emulator: the handler is a scaffold stub — the call answers error code "NotImplemented" with "operation DeleteApplicationReferenceDataSource is scaffolded but not implemented in this emulator". (Its request-level constraint checks do run: the two malformed variants, with no CurrentApplicationVersionId and with no ReferenceId, are still refused ValidationException as AWS does — only the handler behind them is missing.)
Why: the operation is unusable, and the error code NotImplemented is not in the operation's modeled error set at all, so an SDK client sees an unmodeled failure rather than one it can branch on.
Fix: implement the operation's handler (services/service-com-amazonaws-kinesisanalyticsv2-kinesisanalytics-20180523/src/ops/delete_application_reference_data_source.rs) over the application's reference-data state.
Traces: kinesis__kinesisanalyticsv2.delete-reference-data-source-missing-version-or-reference-id-rejected.

Cause 2 of 2: UpdateApplication's missing-version-and-token refusal is re-worded and drops the runtime environment.
AWS: Smithy UpdateApplication has both CurrentApplicationVersionId and ConditionalToken optional and declares InvalidArgumentException; exactly one of the two must be supplied. Sending neither is refused InvalidArgumentException with "CurrentApplicationVersionId or ConditionalToken parameter should be provided for application with RuntimeEnvironment: <runtime>", where the fixed text is everything up to the colon and <runtime> is the application's own RuntimeEnvironment (e.g. FLINK-1_20) read from state. The refused update must not advance the version or apply any configuration.
Emulator: InvalidArgumentException with the emulator-authored "You must provide the CurrentApplicationVersionId or the ConditionalToken." — different wording and no RuntimeEnvironment, so a caller cannot see which runtime's rule it tripped.
Fix: UpdateApplication's input validation / refusal message.
Traces: kinesis__kinesisanalyticsv2.update-application-without-version-or-conditional-token-rejected.

## Evidence
Cause 1 — DeleteApplicationReferenceDataSource(ApplicationName=<app>, CurrentApplicationVersionId=1, ReferenceId='1.1') on an application with no reference data answered ('NotImplemented', 'operation DeleteApplicationReferenceDataSource is scaffolded but not implemented in this emulator'); expected ('InvalidArgumentException', 'There are no References Associated with the Application that you would like to Delete.') with DescribeApplication still reporting ApplicationVersionId 1 and the original property groups.
Cause 2 — UpdateApplication(ApplicationName=<app>, ApplicationConfigurationUpdate={'EnvironmentPropertyUpdates': …}) with neither CurrentApplicationVersionId nor ConditionalToken answered ('InvalidArgumentException', 'You must provide the CurrentApplicationVersionId or the ConditionalToken.'); expected ('InvalidArgumentException', 'CurrentApplicationVersionId or ConditionalToken parameter should be provided for application with RuntimeEnvironment: FLINK-1_20') — fixed text with the application's own RuntimeEnvironment appended.

## Steps to Reproduce
1. Create a Kinesis stream and an IAM role trusted by kinesisanalytics.amazonaws.com.
2. CreateApplication with RuntimeEnvironment FLINK-1_20, that service execution role, and an ApplicationConfiguration carrying one EnvironmentProperties property group; confirm ApplicationVersionId is 1.
3. Cause 1: call DeleteApplicationReferenceDataSource(ApplicationName=<app>, CurrentApplicationVersionId=1, ReferenceId='1.1'). Expect InvalidArgumentException 'There are no References Associated with the Application that you would like to Delete.'; observed NotImplemented. (The two constraint variants — omitting CurrentApplicationVersionId, and omitting ReferenceId, with client-side parameter validation disabled — already answer ValidationException correctly.)
4. Cause 2: call UpdateApplication(ApplicationName=<app>, ApplicationConfigurationUpdate={'EnvironmentPropertyUpdates': {'PropertyGroups': [...]}}) with no CurrentApplicationVersionId and no ConditionalToken, and read Error.Message; then confirm DescribeApplication still reports version 1 and no property groups from the refused update.
