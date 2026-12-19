Issue-Source: trace-sweep-divergence
Issue-Trace: feature-metadata-parameters-round-trip
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: feature-metadata-parameters-round-trip sagemaker-feature-group-update-additions-and-online-ttl sagemaker-feature-metadata-description-and-parameters
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeFeatureMetadata|2xx->2xx|$.Parameters
Issue-Key: sagemaker|DescribeFeatureMetadata|2xx->2xx|$.Description
Issue-Key: sagemaker|DescribeFeatureMetadata|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: d0d0b6231289d0ce60478d60b70bb54fe3494b8d

# SageMaker feature metadata describes drop Description and Parameters

> _Note: this issue was identified against the code base at commit `d0d0b6231289d0ce60478d60b70bb54fe3494b8d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFeatureMetadata

## Description
3 net-new causes under the `sagemaker` service heading, all in the FeatureStore feature-metadata path: DescribeFeatureMetadata never serializes the Description/Parameters members it models, and its not-found refusal text diverges from AWS's.

Cause 1 of 3 — DescribeFeatureMetadata omits Parameters when a feature has no parameters (fixture feature-metadata-parameters-round-trip, step task#3).
AWS:      Smithy: DescribeFeatureMetadata output models `Parameters` (target FeatureParameters, a list of FeatureParameter{Key,Value}, @length 0..25). AWS serializes that member as an EMPTY LIST for a feature that has never had parameters set, so a client can read the member unconditionally; the recorded 200 response carries `Parameters: []`.
Emulator: the 200 body omits the member entirely (expected [], got None).
Why:      a client that reads back feature metadata right after CreateFeatureGroup sees null where AWS gives an empty collection; typed SDKs and code that iterates the list without a null guard break, and an `Parameters`-keyed diff between "no parameters" and "member absent" is impossible.
Fix:      the DescribeFeatureMetadata serializer in the sagemaker feature-group handler — Parameters must always be emitted, defaulting to the empty list.
Traces:   feature-metadata-parameters-round-trip#task#3, sagemaker-feature-group-update-additions-and-online-ttl#task#5, sagemaker-feature-metadata-description-and-parameters#task#3 and #task#8.

Cause 2 of 3 — DescribeFeatureMetadata omits both Description and Parameters after UpdateFeatureMetadata has set them (fixture feature-metadata-parameters-round-trip, step task#5).
AWS:      Smithy: DescribeFeatureMetadata output models `Description` (FeatureDescription, @length 0..255) and `Parameters` (FeatureParameters, list of FeatureParameter{Key,Value}). AWS persists what UpdateFeatureMetadata supplied and echoes it on the next describe: the recorded response returns the description string and the parameter key/value pairs exactly as written, in the order written.
Emulator: the 200 body carries neither member (Description missing, Parameters missing) — the update is accepted but nothing it wrote is readable.
Why:      feature metadata exists to be read: catalogue/lineage tooling writes a description and unit/source parameters and then reads them back to confirm the write. With both members dropped, every write is silently lost and no read-after-write check can succeed.
Fix:      the sagemaker feature-metadata state (UpdateFeatureMetadata must store Description and the parameter list against the feature) and the DescribeFeatureMetadata serializer that reads it back.
Traces:   feature-metadata-parameters-round-trip#task#5 and #task#7, sagemaker-feature-metadata-description-and-parameters#task#5 and #task#7.

Cause 3 of 3 — the unknown-feature refusal message is missing AWS's terminating period (fixture feature-metadata-parameters-round-trip, step task#8).
AWS:      Smithy: DescribeFeatureMetadata declares error ResourceNotFound (client error, HTTP 400). Recorded behavior for the message: the fixed text "Resource Not Found: Amazon SageMaker can't find a Feature with name {FeatureName} in FeatureGroup {FeatureGroupName}." — fixed up to and including the final period, with {FeatureName} and {FeatureGroupName} taken from the request.
Emulator: HTTP 400 with the same error type but the message "Resource Not Found: Amazon SageMaker can't find a Feature with name humidity in FeatureGroup sim2real-probe-fg-6371a8a1" — identical text with the trailing "." dropped.
Why:      clients and test suites that match the refusal text exactly (log scrapers, retry classifiers, assertion fixtures) do not match, so a correctly-refused request looks like an unknown failure.
Fix:      the not-found message template in the sagemaker DescribeFeatureMetadata handler's validation path.
Traces:   feature-metadata-parameters-round-trip#task#8, sagemaker-feature-metadata-description-and-parameters#task#9.

No open issue owns these clusters (the replay reports stub_path and owned_by empty for all three); the nearest open issues, 20261210T034307Z-sagemaker-describes-addressed-by-version-id-or-alias.md and 20261211T201138Z-sagemaker-describe-responses-carry-a-wrong-built-in.md, cover other operations and do not carry these replay keys.

## Evidence
Cause 1 — feature-metadata-parameters-round-trip#task#3, DescribeFeatureMetadata (both sides 200): $.Parameters missing (expected [], got None). Same cluster: sagemaker-feature-group-update-additions-and-online-ttl#task#5, sagemaker-feature-metadata-description-and-parameters#task#3, #task#8.
Cause 2 — feature-metadata-parameters-round-trip#task#5, DescribeFeatureMetadata (both sides 200): $.Description missing (expected 'sensor reading in degrees', got None); $.Parameters missing (expected [{'Key': 'unit', 'Value': 'celsius'}, {'Key': 'source', 'Value': 'probe-a'}], got None). Same cluster: #task#7, sagemaker-feature-metadata-description-and-parameters#task#5, #task#7.
Cause 3 — feature-metadata-parameters-round-trip#task#8, DescribeFeatureMetadata (both sides 400): $.Message value_mismatch — expected "Resource Not Found: Amazon SageMaker can't find a Feature with name humidity in FeatureGroup sim2real-probe-fg-6371a8a1.", got the same string without the trailing period. Same cluster: sagemaker-feature-metadata-description-and-parameters#task#9.

## Steps to Reproduce
Cause 1:
1. CreateFeatureGroup with a record-identifier and event-time feature plus one more feature.
2. DescribeFeatureMetadata(FeatureGroupName=<group>, FeatureName=<feature>) — expect HTTP 200 with Parameters present as []. Observed: the member is absent from the body.

Cause 2:
1. On the same feature, UpdateFeatureMetadata(Description='sensor reading in degrees', ParameterAdditions=[{Key:'unit',Value:'celsius'},{Key:'source',Value:'probe-a'}]).
2. DescribeFeatureMetadata on that feature — expect HTTP 200 echoing Description and both parameters. Observed: neither member is serialized.

Cause 3:
1. DescribeFeatureMetadata(FeatureGroupName=<existing group>, FeatureName=<name not in the group>).
2. Expect HTTP 400 ResourceNotFound with message "Resource Not Found: Amazon SageMaker can't find a Feature with name <FeatureName> in FeatureGroup <FeatureGroupName>." Observed: the same message without the final period.
