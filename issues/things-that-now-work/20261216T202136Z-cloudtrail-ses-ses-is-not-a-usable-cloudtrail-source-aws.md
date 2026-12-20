Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__ses.basic-selector-naming-an-ses-configuration-set-rejected cloudtrail__ses.excluding-ses-as-a-management-event-source-rejected
Issue-Key: cloudtrail|PutEventSelectors|InvalidEventSelectorsException
Issue-Key: cloudtrail__ses.excluding-ses-as-a-management-event-source-rejected|run#42|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ses#SimpleEmailService
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# SES is not a usable CloudTrail source: AWS::SES::ConfigurationSet is refused in advanced selectors and SES management events are never delivered (2 causes)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
Two net-new root causes in cloudtrail__ses. Each must be closed before submitting.

Cause 1 of 2: an ADVANCED event selector naming resources.type AWS::SES::ConfigurationSet is refused.
AWS: the resource type AWS::SES::ConfigurationSet is invalid in a BASIC event selector — that request is refused with InvalidEventSelectorsException and the message "Value AWS::SES::ConfigurationSet for DataResources.Type is invalid." (fixed text with the type echoed from the request) — but it IS valid in an advanced event selector: PutEventSelectors with FieldSelectors eventCategory=Data, resources.type=AWS::SES::ConfigurationSet, resources.ARN=<configuration-set ARN> is accepted, replaces the basic selectors, and reads back as sent. Smithy: PutEventSelectors models InvalidEventSelectorsException (client, HTTP 400) for the refusal; which values are valid is recorded behavior.
Emulator: the basic-selector refusal matches, but the advanced put is REFUSED with InvalidEventSelectorsException "The resources.type field value is not valid." — the only path AWS allows is closed, and the error surfaces as an uncaught failure.
Why: a client cannot configure SES configuration-set data events at all; the operation fails where AWS succeeds.
Fix: the PutEventSelectors advanced-selector validation — add AWS::SES::ConfigurationSet to the accepted resources.type values.
Traces: cloudtrail__ses.basic-selector-naming-an-ses-configuration-set-rejected.

Cause 2 of 2: SES management events are never delivered to a trail that logs them.
AWS: with a trail logging management events, an SES CreateTemplate call is delivered to the trail's S3 bucket (eventSource ses.amazonaws.com) alongside the other management events. Recorded behavior only.
Emulator: of the SES CreateTemplate call made, none reached the trail, while 4 records from other sources were delivered in the same window — so delivery works but the SES source is dropped.
Why: a client cannot audit SES, and an exclusion/inclusion test on the SES event source has no observable positive case.
Fix: the trail's management-event delivery path for eventSource ses.amazonaws.com.
Traces: cloudtrail__ses.excluding-ses-as-a-management-event-source-rejected.

## Evidence
Cause 1 — expected PutEventSelectors with AdvancedEventSelectors naming resources.type AWS::SES::ConfigurationSet to be accepted and read back as sent; actual botocore.errorfactory.InvalidEventSelectorsException: An error occurred (InvalidEventSelectorsException) when calling the PutEventSelectors operation: The resources.type field value is not valid.
Cause 2 — expected the SES CreateTemplate call to appear in the trail's delivered log files; actual "none of 1 SES CreateTemplate calls reached the trail within 5s; 4 records delivered".

## Steps to Reproduce
Cause 1: create an SES configuration set and a trail; PutEventSelectors with a basic selector naming AWS::SES::ConfigurationSet (refused, as expected), then with an AdvancedEventSelector naming eventCategory=Data, resources.type=AWS::SES::ConfigurationSet, resources.ARN=<configuration-set ARN>.
Cause 2: with a logging trail that includes management events, call ses CreateTemplate and read the trail's delivered log files.
