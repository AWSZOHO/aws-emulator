Issue-Source: trace-sweep-divergence
Issue-Trace: http-api-created-date-utc-iso8601-millis
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: http-api-created-date-utc-iso8601-millis
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|GetApis|2xx->2xx|$.items[name="sim2real-probe-apigwv2-ts-e60207f3"].createdDate
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 954c0148d8240d9885f2f4936934670c803fcd2c

# apigateway GetApis items[].createdDate rendered with microsecond fractional seconds

> _Note: this issue was identified against the code base at commit `954c0148d8240d9885f2f4936934670c803fcd2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApis

## Description
The ApiGatewayV2 (service token `apigateway`) list-APIs response renders each list member's `createdDate` with six fractional-second digits instead of AWS's three.

Cause 1 of 1: GetApis serializes `items[].createdDate` with sub-millisecond (microsecond) precision.

AWS: Smithy: GetApis -> GetApisResponse$Items (jsonName `items`) targets `__listOfApi`; `com.amazonaws.apigatewayv2#Api$CreatedDate` (jsonName `createdDate`) targets `com.amazonaws.apigatewayv2#__timestampIso8601`, which carries @timestampFormat("date-time"). On the wire that is an RFC3339/ISO-8601 UTC instant with a fixed THREE-digit fractional-second field and a trailing 'Z': YYYY-MM-DDTHH:MM:SS.mmmZ. The corpus asserts the SHAPE of this member (expected '<shaped-not-asserted>' = the recorded wire shape, millisecond ISO-8601 UTC), never a particular instant. HTTP status is 200 on both sides; only the serialized form of the timestamp diverges, so there is no error code or error message involved.

Emulator: GetApis returns 200 but writes the timestamp with SIX fractional digits, of the form `<date>T<time>.ssssssZ`. In this replay the step came back as `$.items[name="sim2real-probe-apigwv2-ts-e60207f3"].createdDate: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-12T21:22:04.965937Z')`. The digits and the API name in that path are per-run host-clock and generated-name values and are NOT the requirement; the requirement is the three-digit fractional-second field.

Why: a client that parses this member with AWS's documented date-time format (SDK shape validators and strict RFC3339-millisecond parsers) rejects or mis-parses the value, and any consumer that compares a `createdDate` captured from real AWS against the emulator's gets an inequality that is purely formatting. `GetApis` is the primary discovery call for HTTP/WebSocket APIs, so the defect is on the first response most clients see.

Fix: the apigatewayv2 response serializer for `__timestampIso8601` / date-time members as it is applied on the GetApis list path (the shared timestamp formatting helper used when encoding `Api` summaries inside `items`), not the GetApis handler's state lookup — truncate/round the fractional second to exactly 3 digits and keep the trailing 'Z'.

Related open issue: `20261211T172804Z-apigateway-http-api-date-members-are-serialized-with.md` describes the same root cause for CreateApi/GetApi/CreateStage/GetStage/GetStages/CreateDeployment/GetDeployments. Its replay key for GetApis is pinned to a per-run generated API name (`$.items[name="sim2real-probe-apigwv2-ts-680ce396"].createdDate`), so this replay's GetApis cluster is NOT carried by it and comes back unowned; it is filed here so the GetApis step is actually re-replayed when the serializer is fixed.

Traces: http-api-created-date-utc-iso8601-millis#task#3 (GetApis).

## Evidence
Replay cluster `service=apigateway|GetApis|status=200->200|keys=$.items[name="sim2real-probe-apigwv2-ts-e60207f3"].createdDate`, fixture http-api-created-date-utc-iso8601-millis step task#3, verdict mismatch.

Expected (AWS / recorded wire shape): HTTP 200, `items[].createdDate` an ISO-8601 UTC instant with exactly three fractional-second digits and a 'Z' offset, e.g. `2026-12-12T21:22:04.965Z`.

Actual (emulator): HTTP 200, `items[].createdDate` = `2026-12-12T21:22:04.965937Z` — six fractional-second digits. Detail line: `$.items[name="sim2real-probe-apigwv2-ts-e60207f3"].createdDate: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-12T21:22:04.965937Z')`. Status, error type and all other members match; the only divergence is the extra three fractional digits.

## Steps to Reproduce
1. Replay fixture `http-api-created-date-utc-iso8601-millis` against the emulator.
2. task#1 CreateApi creates an HTTP API.
3. task#3 calls GetApis (GET /v2/apis) and inspects `items[].createdDate` for the created API.
4. The emulator returns 200 with a createdDate carrying 6 fractional-second digits (e.g. `...T21:22:04.965937Z`); AWS returns the same instant with exactly 3 (`...T21:22:04.965Z`), so the shape assertion fails.
