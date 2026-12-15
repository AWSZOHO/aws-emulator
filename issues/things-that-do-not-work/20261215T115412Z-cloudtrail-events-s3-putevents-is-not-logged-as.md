Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Issue-Key: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names|poll#49|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: b19f83f365394b0707732ccb779dab0a1cd4fcd2

# cloudtrail__events__s3: PutEvents is not logged as an AWS::Events::EventBus data event for a bus a widened advanced event selector names, so no data-event log file ever reaches the trail bucket for it

> _Note: this issue was identified against the code base at commit `b19f83f365394b0707732ccb779dab0a1cd4fcd2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
Cause 1 of 1: after PutEventSelectors widens a logging trail's AdvancedEventSelectors to also name a second event bus, CloudTrail never writes a PutEvents data-event record for that bus to the trail's S3 bucket.
Failing check id: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names

AWS: recorded behavior only for the record contents — the Smithy model defines PutEventSelectors/GetEventSelectors and the AdvancedEventSelector shape but not what gets logged. The recording shows: a trail whose AdvancedEventSelectors carry eventCategory=Data with resources.type=AWS::Events::EventBus and resources.ARN Equals [<bus ARNs>] logs each PutEvents call to a named bus into the trail's S3 bucket under AWSLogs/ as a gzipped record with eventSource="events.amazonaws.com", eventCategory="Data", managementEvent=false, recipientAccountId=<the caller's account>, and a resources entry of type "AWS::Events::EventBus" naming that bus. PutEvents calls to a bus the selector omits are NOT logged. When PutEventSelectors is then called with both bus ARNs (GetEventSelectors confirms resources.ARN Equals names both), subsequent PutEvents calls to the newly named bus ARE logged in the same form, and no record is back-dated for the period in which the selector omitted it.

Emulator: the check fails with `AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen`. Over the whole run only ONE PutEvents data-event record was produced, and none at all for the bus added by the widened selector, although GetEventSelectors reported both ARNs. The negative budget (-60s) shows the per-check time budget had already been consumed by the preceding legs, so the widened-selector poll got a single pass — the emulator produced no record for the newly named bus in that pass and none in any log file read up to that point.

Why: a client that audits data-plane PutEvents by scoping a trail's advanced event selector to specific buses gets an audit trail that silently stops at whatever buses were named when logging started. Widening the selector appears to take effect (GetEventSelectors echoes the new ARNs) but produces no new audit coverage, so compliance tooling reads "configured and logging" while the records for the added bus never exist.

Fix: the CloudTrail data-event capture path — the selector evaluation must be re-read for each logged call rather than frozen at StartLogging/first PutEventSelectors, and the events crate's PutEvents handler must emit an AWS::Events::EventBus data-event record (eventSource events.amazonaws.com, eventCategory Data, managementEvent false, recipientAccountId, resources naming the bus) for every call to a bus any current selector names, for delivery into the trail's S3 bucket. Related open issue 20261211T122626Z-cloudtrail-s3-a-logging-trail-with-an-aws--r4.md covers the AWS::S3::Object selector and does NOT carry this check's replay key.

## Evidence
Suite report, service heading `### cloudtrail__events__s3`:

#### [mismatch] cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Error: File "check_cloudtrail__events__s3_put_events_is_logged_as_a_data_event_only_for_the_bus_a_selector_names.py", line 272, in run
  records = poll(
File "...", line 226, in poll
  raise AssertionError(
AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen

Expected: after PutEventSelectors is re-issued with AdvancedEventSelectors naming both bus ARNs (GetEventSelectors echoing resources.ARN Equals = both), PutEvents to the newly named bus is logged to the trail bucket with eventSource="events.amazonaws.com", eventCategory="Data", managementEvent=false, recipientAccountId=<account>, resources containing type "AWS::Events::EventBus" for that bus — and no record for that bus bearing an eventTime from the period the selector omitted it.
Actual: zero records naming the newly selected bus; only 1 PutEvents record in total across all log files read, and the poll had no budget left ("within -60s") because the earlier legs consumed it.

## Steps to Reproduce
Create an S3 bucket with a CloudTrail-writable bucket policy and two EventBridge event buses A and B. CreateTrail (IncludeGlobalServiceEvents=false) writing to that bucket; PutEventSelectors with AdvancedEventSelectors = [{Name:"named buses only", FieldSelectors:[eventCategory Equals Data, resources.type Equals AWS::Events::EventBus, resources.ARN Equals [<A arn>]]}]; StartLogging and confirm GetTrailStatus IsLogging=true. Repeatedly PutEvents to A and to B. Read AWSLogs/*.json.gz from the bucket: expect records naming A (eventSource events.amazonaws.com, eventCategory Data, managementEvent false, resources type AWS::Events::EventBus) and none naming B. Then PutEventSelectors again with resources.ARN Equals [<A arn>, <B arn>], confirm with GetEventSelectors, and PutEvents to B: expect records naming B with eventTime after the widening, and no back-dated record for B.
