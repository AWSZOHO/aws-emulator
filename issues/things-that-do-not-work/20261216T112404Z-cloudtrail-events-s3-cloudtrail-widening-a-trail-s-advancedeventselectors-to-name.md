Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Issue-Key: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names|poll#49|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2

# cloudtrail: widening a trail's AdvancedEventSelectors to name a second event bus delivers no PutEvents data event for the newly named bus

> _Note: this issue was identified against the code base at commit `f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
This issue carries 1 net-new root cause of the cloudtrail__events__s3 group. The failing check below is marked neither ALREADY FILED nor OWNED by an open issue in this replay, so the cause is not covered.

Cause 1 of 1: after PutEventSelectors is called a second time to WIDEN a trail's AdvancedEventSelectors from one event bus to two, no PutEvents data event for the newly named bus is ever delivered to the trail's S3 bucket, even though PutEvents keeps being called on it and the first (originally selected) bus's data event was delivered. Failing check: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.
AWS: Smithy: com.amazonaws.cloudtrail#PutEventSelectors (input TrailName required, AdvancedEventSelectors; output TrailARN + the stored AdvancedEventSelectors; idempotent; errors include InvalidEventSelectorsException 400 / TrailNotFoundException 404) and GetEventSelectors, which must read back what was last put. The DELIVERY is recorded behavior only: with an AWS::Events::EventBus data-event selector naming resources.ARN == the bus ARN, every PutEvents to a named bus lands in the trail bucket as a record with eventName 'PutEvents', eventSource 'events.amazonaws.com', eventCategory 'Data', managementEvent false, a resources entry of type 'AWS::Events::EventBus' naming that bus, and recipientAccountId equal to the calling account; a bus the selector does NOT name produces no record. A selector change takes effect for calls made after it is applied — once GetEventSelectors reads back both bus ARNs, subsequent PutEvents to the second bus are logged like the first. The bus ARNs, the account and the timestamps are values from the request and the account's state.
Emulator: the first leg passes — a PutEvents data event for the originally selected bus reaches the trail bucket and carries the right eventSource/eventCategory/managementEvent/resources/recipientAccountId. GetEventSelectors then correctly reads back BOTH bus ARNs after the widening PutEventSelectors. But the poll for a record naming the second bus, with PutEvents resent to it every 60 s, never sees one: 'AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen' — the only PutEvents record in every log file read is the one for the first bus. Note for the fixer: the budget shown is negative, i.e. the time the first leg consumed had already exhausted this check's remaining runner budget, so the second poll raised on its first iteration; what is grounded is that the widened selector produced no record in any log file delivered up to that point, while the narrow selector's record had arrived.
Why: a client that widens a trail's data-event coverage and then audits the newly covered resource sees a trail that reports (via GetEventSelectors) that the resource is selected while never logging a single event for it. Compliance and incident workflows that add a selector and then assert the resource is now audited silently pass with an empty audit trail, and no error anywhere tells the client the selector is inert.
Fix: the cloudtrail crate's PutEventSelectors handler and the data-event matching it feeds — a selector put after the trail is already logging must be applied to subsequent events, so a resources.ARN value added by a later PutEventSelectors starts matching; and the eventbridge PutEvents data-event emission must be evaluated against the trail's CURRENT selector set rather than the one captured when logging started.
Traces: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

## Evidence
Replay detail (verdict [mismatch]):

  [mismatch] cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
  File "check_cloudtrail__events__s3_put_events_is_logged_as_a_data_event_only_for_the_bus_a_selector_names.py", line 272, in run
    records = poll(
  File "...", line 226, in poll
    raise AssertionError(
  AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen

What had already passed in the same run:
  - CreateTrail + PutEventSelectors naming only bus A, StartLogging, GetTrailStatus IsLogging == True.
  - A PutEvents data event for bus A reached the trail bucket and satisfied: eventName 'PutEvents', eventSource 'events.amazonaws.com', eventCategory 'Data', managementEvent False, a resources entry of type 'AWS::Events::EventBus', recipientAccountId == the calling account.
  - The widening PutEventSelectors(TrailName, AdvancedEventSelectors naming [bus A ARN, bus B ARN]) and GetEventSelectors reading both ARNs back under FieldSelectors[Field == 'resources.ARN'].Equals.

Expected: PutEvents calls made to bus B after GetEventSelectors shows its ARN in the selector are delivered to the trail bucket as PutEvents data-event records naming bus B (same record shape as bus A's), while no record exists for bus B with an eventTime from before the widening.
Actual: across every log file the check read, exactly one PutEvents record exists — the one for bus A. No record naming bus B is ever delivered.

(The '-60s' in the message is this run's remaining budget, a per-run value: the first leg had consumed the check's time, so the second poll raised at its first iteration. The graded fact is the record count: 1 PutEvents record, none for the newly selected bus.)

## Steps to Reproduce
1. Create an S3 bucket with the CloudTrail delivery bucket policy, and two EventBridge event buses A and B.
2. CreateTrail(Name, S3BucketName=<bucket>, IsMultiRegionTrail=false, IncludeGlobalServiceEvents=false), then PutEventSelectors(TrailName, AdvancedEventSelectors=[a Data/AWS::Events::EventBus selector whose FieldSelectors include {Field: 'resources.ARN', Equals: [<bus A ARN>]}]), then StartLogging. GetTrailStatus shows IsLogging true.
3. PutEvents to bus A and to bus B, repeating every 60 s, and read the trail bucket's log files until a PutEvents record naming bus A appears. Expected and observed: a record for A with eventSource 'events.amazonaws.com', eventCategory 'Data', managementEvent false, resources type 'AWS::Events::EventBus', recipientAccountId == the account; and none for B.
4. PutEventSelectors again with the SAME selector widened to Equals: [<bus A ARN>, <bus B ARN>]; GetEventSelectors to confirm both ARNs are stored (passes).
5. Keep calling PutEvents on bus B and keep reading new log files. Expected: a PutEvents data event naming bus B, with an eventTime after the widening. Observed: no such record ever appears — the trail bucket still holds exactly one PutEvents record, the one for bus A.
