Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.create-sampling-rule-attributes-exceed-max-rejected
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|CreateSamplingRule|ValidationException
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 2de4b11d091ece4a1ed6a5efc462f62567a4b1e4

# CreateSamplingRule's attributes-length ValidationException renders the Attributes map in request order, not AWS's own fixed order

> _Note: this issue was identified against the code base at commit `2de4b11d091ece4a1ed6a5efc462f62567a4b1e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSamplingRule

## Description
One root cause.

Cause 1 of 1: the attributes over-max rejection message renders the map in the wrong order.
Failing check ids: xray.create-sampling-rule-attributes-exceed-max-rejected

AWS:      Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json): SamplingRule$Attributes targets AttributeMap, a map with @length min 0 max 5 (AttributeKey/AttributeValue each @length 1..32). CreateSamplingRule models InvalidRequestException (400), RuleLimitExceededException (400) and ThrottledException (429); the constraint refusal itself is the service-common constraint-validation error, recorded as HTTP 400 with Code `ValidationException`. Recorded behavior for a SamplingRule carrying 6 attributes is a 400 `ValidationException` whose Message has the fixed form `1 validation error detected: Value '{<rendered map>}' at 'samplingRule.attributes' failed to satisfy constraint: Member must have length less than or equal to 5`. Fixed text: everything outside `{<rendered map>}` — including the member path `samplingRule.attributes` and the limit `5`, which comes from the model's @length max. Variable part: `<rendered map>`, the submitted map's `<key>=<value>` entries joined by `, `, taken from the request. The recording shows AWS renders those entries in the SERVICE's own fixed iteration order, which is not the order the request listed them in: the recorded request supplied the keys in ascending order and AWS echoed them in the reverse (descending) order. Hypothesis: that order is the server-side hash-map iteration order of the deserialized map, not a sort and not insertion order.

Emulator: same HTTP 400, same Code `ValidationException`, and the fixed text matches exactly, but the `<rendered map>` clause is emitted in the order the request supplied the entries (equivalently, ascending key order) instead of AWS's fixed order. Replay output for the 6-attribute request: Message = "1 validation error detected: Value '{probe_key_0=probe_value_0, probe_key_1=probe_value_1, probe_key_2=probe_value_2, probe_key_3=probe_value_3, probe_key_4=probe_value_4, probe_key_5=probe_value_5}' at 'samplingRule.attributes' failed to satisfy constraint: Member must have length less than or equal to 5", where AWS renders the same six entries starting at the last-supplied key and ending at the first. Everything else about the refusal is right: status 400, code ValidationException, no rule created, and the legal 5-attribute control rule round-trips unchanged.

Why:      a client that compares the validation message against AWS's — message-equality assertions, golden/recorded-response diffing, log scrapers that parse the `Value '{...}'` clause to report which attributes were submitted — sees a different message for an identical request, so a refusal that is otherwise faithful still fails the comparison. The order is deterministic on both sides, so it is a stable, reproducible wording difference rather than per-run noise.

Fix:      the shared constraint-validation message renderer in the centralized validate step — the code that formats the `Value '{...}' at '<path>'` clause for a map-typed member must emit the entries in AWS's fixed order rather than in deserialization/insertion order. Not the operation handler: this request never reaches CreateSamplingRule::handle (the handler's own refusals are InvalidRequestException, not ValidationException).

Traces:   xray.create-sampling-rule-attributes-exceed-max-rejected. Handler that is NOT at fault, for orientation: services/service-com-amazonaws-xray-awsxray/src/ops/create_sampling_rule.rs lines 184-293 (handle) and 328-333 (its InvalidRequestException helper).

## Evidence
Check: xray.create-sampling-rule-attributes-exceed-max-rejected (mismatch).

Request: CreateSamplingRule with SamplingRule.Attributes = 6 entries (one over the modelled max of 5), keys supplied in ascending order.

Expected (AWS, per the recording): HTTP 400, Code `ValidationException`, Message =
  "1 validation error detected: Value '{probe_key_5=probe_value_5, probe_key_4=probe_value_4, probe_key_3=probe_value_3, probe_key_2=probe_value_2, probe_key_1=probe_value_1, probe_key_0=probe_value_0}' at 'samplingRule.attributes' failed to satisfy constraint: Member must have length less than or equal to 5"
(the key/value tokens are the request's; the ORDER is the service's fixed order — last-supplied entry first.)

Actual (emulator): HTTP 400, Code `ValidationException`, Message =
  "1 validation error detected: Value '{probe_key_0=probe_value_0, probe_key_1=probe_value_1, probe_key_2=probe_value_2, probe_key_3=probe_value_3, probe_key_4=probe_value_4, probe_key_5=probe_value_5}' at 'samplingRule.attributes' failed to satisfy constraint: Member must have length less than or equal to 5"

Assertion raised: AssertionError: the rejection must name the attributes length constraint, got {'Message': "1 validation error detected: Value '{probe_key_0=probe_value_0, ...}' at 'samplingRule.attributes' failed to satisfy constraint: Member must have length less than or equal to 5", 'Code': 'ValidationException'}

Correct in the emulator already: status 400, error code, all fixed text, the member path, the limit, no rule created for the refused request, and the 5-attribute control rule round-tripping its Attributes unchanged.

## Steps to Reproduce
1. CreateSamplingRule with a valid rule (ResourceARN "*", Priority 1..9999, FixedRate 0.05, ReservoirSize 1, ServiceName/ServiceType/Host/HTTPMethod/URLPath "*", Version 1) and Attributes = exactly 5 entries; confirm it is accepted and Attributes round-trip.
2. CreateSamplingRule with a second, differently named rule whose Attributes map has 6 entries, supplying the keys in ascending order (e.g. probe_key_0..probe_key_5).
3. Inspect the ClientError: HTTPStatusCode 400 and Code `ValidationException` are correct; compare Error.Message against AWS's — the `Value '{...}'` clause lists the six `key=value` entries in the order the request supplied them, whereas AWS lists the same entries in its own fixed order (last-supplied first).
4. GetSamplingRules: the refused rule is correctly absent and the 5-attribute control rule is correctly intact, so the message rendering is the only divergence.
