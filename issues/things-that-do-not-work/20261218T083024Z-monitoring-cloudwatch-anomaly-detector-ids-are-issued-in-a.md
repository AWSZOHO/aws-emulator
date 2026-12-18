Issue-Source: trace-sweep-divergence
Issue-Trace: cw-anomaly-detector-adaptation-speed-out-of-enum-refused
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cw-anomaly-detector-adaptation-speed-out-of-enum-refused cwp-delete-anomaly-detector-describe-empty cwa-range-operator-threshold-metric-id
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|PutAnomalyDetector|2xx->2xx|$.AnomalyDetectorId
Issue-Key: monitoring|DescribeAnomalyDetectors|2xx->2xx|$.AnomalyDetectors[*].AnomalyDetectorId
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 712a3f38ae99d556d40c071c6e89224a5f30d287

# CloudWatch anomaly detector ids are issued in a non-AWS form

> _Note: this issue was identified against the code base at commit `712a3f38ae99d556d40c071c6e89224a5f30d287`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAnomalyDetector

## Description
2 causes, one shared fault: the identifier the emulator mints for an anomaly detector has a different FORM from the one AWS issues, so it is rejected by the replay's shape comparison on both the write path that returns it and the read path that echoes it. The literal id value is explicitly not the requirement (it is generated per run and the fixture does not assert it); its form is.

Cause 1 of 2: PutAnomalyDetector's returned AnomalyDetectorId. AWS: recorded behavior only — the fixture carries AnomalyDetectorId present with its value unasserted, and the replay's shape comparison rejects the emulator's value, so AWS's identifier does not have the emulator's form. Smithy: PutAnomalyDetectorOutput.AnomalyDetectorId @length(min 1, max 128) @pattern ^[A-Za-z0-9_./:%()+-]+$ — a character set admitting ':', '/', '.' and '%', i.e. a structured identifier, documented only as 'The unique identifier of the anomaly detector.' Emulator: returns a bare RFC-4122 version-4 UUID (e.g. '76866174-e080-4698-9d5e-01a1947973ad'). Why: a client that parses the identifier (or that round-trips it through DescribeAnomalyDetectors' AnomalyDetectorIds filter expecting AWS's form) sees an id shaped unlike anything AWS issues; fixtures and golden comparisons that assert the id's form fail. Fix: the anomaly-detector id minting in the CloudWatch anomaly-detector state component, shared by the put and describe paths. Traces: cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1 (+1 more, cwp-delete-anomaly-detector-describe-empty#task#1).

Cause 2 of 2: DescribeAnomalyDetectors echoes the same identifier. AWS: recorded behavior only — $.AnomalyDetectors[0].AnomalyDetectorId present, value unasserted, shape rejected. Smithy: AnomalyDetector.AnomalyDetectorId carries the same length/pattern constraints. Emulator: echoes the stored bare UUID (e.g. '51a2215b-a13f-46be-be38-6488088bf6ae'). Why: identical to cause 1, on the read path — a caller that discovers detectors and then addresses them by id carries the non-AWS form through. Fix: same minting component; the describe path only echoes what was stored, so fixing cause 1 fixes this. Traces: cwa-range-operator-threshold-metric-id#task#7 (+1 more, cwp-delete-anomaly-detector-describe-empty#task#2).

## Evidence
Replay (simparity-wire-aws-v1), 2 clusters, both status 200 -> 200.
1. PutAnomalyDetector, cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1: $.AnomalyDetectorId value_mismatch — expected <shaped-not-asserted>, got '76866174-e080-4698-9d5e-01a1947973ad'. affected_count 2.
2. DescribeAnomalyDetectors, cwa-range-operator-threshold-metric-id#task#7: $.AnomalyDetectors[0].AnomalyDetectorId value_mismatch — expected <shaped-not-asserted>, got '51a2215b-a13f-46be-be38-6488088bf6ae'. affected_count 2.
The two UUIDs are this run's values and are not themselves the defect; the divergence the replay reports is that a bare UUID does not match the form of the identifier the recording carries.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. PutAnomalyDetector for a single-metric detector (cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1) and inspect $.AnomalyDetectorId — observe a bare v4 UUID.
3. DescribeAnomalyDetectors (cwa-range-operator-threshold-metric-id#task#7) and inspect $.AnomalyDetectors[0].AnomalyDetectorId — observe the same form echoed back.
