Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__kafka.msk-configuration-create-and-delete-land-in-event-history cloudtrail__kafka.msk-duplicate-configuration-name-refused-and-recorded-with-its-error
Issue-Key: cloudtrail__kafka.msk-configuration-create-and-delete-land-in-event-history|run#18|AssertionError|assert len(create_events) == 1, (
Issue-Key: cloudtrail__kafka.msk-duplicate-configuration-name-refused-and-recorded-with-its-error|run#27|AssertionError|assert outcomes == [("", True), ("ConflictException", False)], (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.kafka#Kafka
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# MSK (kafka) configuration calls never reach CloudTrail event history

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Cause 1 of 1: no kafka CreateConfiguration or DeleteConfiguration event is recorded in CloudTrail event history, served or refused.

AWS: MSK is CloudTrail-supported; CreateConfiguration and DeleteConfiguration appear in event history with eventSource kafka.amazonaws.com, the configuration name/ARN in requestParameters/responseElements, and on a duplicate-name create an errorCode ConflictException with the message "A resource with this name already exists." (fixed text). Recorded behavior only.

Emulator: event history holds 0 CreateConfiguration records for the configuration name in both checks — the accepted create, the delete and the refused duplicate are all absent (the refusal pair list reads []).

Why: a client cannot audit MSK configuration lifecycle or see the conflict refusal in the trail, and a poll for either record never completes.

Fix: the CloudTrail event-history recorder/state — kafka operations must emit management events (served and refused) naming the configuration.

Traces: the two cloudtrail__kafka checks in trace_ids.

## Evidence
Expected: exactly one CreateConfiguration record naming the configuration (plus its DeleteConfiguration), and for the duplicate case one accepted record and one refused with ConflictException.
Actual: "event history held 0 CreateConfiguration records naming '<name>' after 1 reads, expected exactly 1"; "event history held 0 CreateConfiguration records for '<name>' after 1 reads, as (errorCode, names the first ARN) pairs: []".

## Steps to Reproduce
1. kafka CreateConfiguration, then CreateConfiguration again with the same name (refused ConflictException), then DeleteConfiguration.
2. Poll cloudtrail LookupEvents for EventName=CreateConfiguration / DeleteConfiguration.
3. Observe no records.
