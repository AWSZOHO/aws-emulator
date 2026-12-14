Issue-Source: trace-sweep-divergence
Issue-Trace: http-api-created-date-utc-iso8601-millis
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: http-api-created-date-utc-iso8601-millis
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|GetApis|2xx->2xx|$.items[name="sim2real-probe-apigwv2-ts-8d6e4772"].createdDate
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 5cc2b96be36e2813662654aef47b346f6b78a3c2

# apigateway GetApis items createdDate carries microsecond precision instead of millisecond ISO-8601

> _Note: this issue was identified against the code base at commit `5cc2b96be36e2813662654aef47b346f6b78a3c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApis

## Description
ONE root cause, in the apigatewayv2 (service token `apigateway`) response timestamp serializer as it is reached through the GetApis list path: the `createdDate` member of each entry in `$.items[]` is rendered with six fractional-second digits instead of AWS's three.

Cause 1 of 1: GetApis renders `$.items[*].createdDate` with sub-millisecond (microsecond) precision.

AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2): GetApis -> GET /v2/apis, code 200, output GetApisResponse$Items (jsonName `items`) targeting __listOfApi; Api$CreatedDate (jsonName `createdDate`) targets com.amazonaws.apigatewayv2#__timestampIso8601, which carries @timestampFormat("date-time"). On the wire AWS emits that member as an RFC3339/ISO-8601 UTC instant with a fixed THREE-digit fractional-second field and a literal 'Z' offset, i.e. the template YYYY-MM-DDTHH:MM:SS.mmmZ. The fixed part of the requirement is the format itself (date, 'T', time, exactly three fractional digits, trailing 'Z'); the variable part is the instant, which comes from when the API was created and differs on every run. The corpus asserts the SHAPE of this member ('<shaped-not-asserted>', i.e. the recorded wire form = millisecond ISO-8601 UTC), never a particular instant.

Emulator: serializes the same instant with SIX fractional digits in the GetApis list response — the replayed step returned $.items[name="..."].createdDate of the form '<date>T<time>.######Z' (this run: '2026-12-13T01:44:41.497008Z'; the digits are a per-run host-clock value and are NOT the requirement, the three EXTRA fractional digits are). Status is correct (200); only the serialized form of the timestamp diverges.

Why: a client that parses this field with AWS's documented date-time format — strict RFC3339-millis parsers and SDK/shape validators that pin the fractional-second width do — rejects or mis-parses the value, so enumerating APIs with GetApis fails where a per-API GetApi call would be expected to behave identically. Any consumer comparing a createdDate string captured from real AWS against the emulator's gets an inequality that is purely formatting.

Fix: the shared response serializer for __timestampIso8601 / date-time members used by the apigatewayv2 handlers' output encoding (not the GetApis handler's business logic) — truncate or round the fractional second to exactly 3 digits and always keep the trailing 'Z'. Note: open issue 20261211T172804Z-apigateway-http-api-date-members-are-serialized-with.md describes the same serializer defect and lists a GetApis Issue-Key, but that key embeds a per-run API name (`sim2real-probe-apigwv2-ts-680ce396`) so it does not match this run's GetApis cluster and the replay reported this step as unowned (owned_by: []). Fixing the shared serializer should close both; this issue exists so the GetApis list path carries a replay key that actually resolves.

Traces: http-api-created-date-utc-iso8601-millis#task#3 (GetApis).

## Evidence
Replay cluster divergence_key=`service=apigateway|GetApis|status=200->200|keys=$.items[name="sim2real-probe-apigwv2-ts-8d6e4772"].createdDate`, verdict=mismatch, affected_count=1, stub_path empty, owned_by empty.

Expected (recorded AWS wire shape): `$.items[*].createdDate` = ISO-8601 UTC instant with exactly three fractional-second digits and a trailing 'Z' (template YYYY-MM-DDTHH:MM:SS.mmmZ, e.g. 2026-12-13T01:44:41.497Z).
Actual (emulator): `$.items[name="sim2real-probe-apigwv2-ts-8d6e4772"].createdDate: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-13T01:44:41.497008Z')` — six fractional digits.

Expected status 200, actual status 200: the divergence is confined to the timestamp's serialized form. The instant itself ('2026-12-13T01:44:41...') is a per-run host-clock value and is not part of the requirement; the extra three fractional digits are.

Model citation: Api$CreatedDate -> com.amazonaws.apigatewayv2#__timestampIso8601, @timestampFormat("date-time"); GetApis output member Items (jsonName `items`) -> __listOfApi.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay wire fixture `http-api-created-date-utc-iso8601-millis`.
2. Step task#1 CreateApi creates an HTTP API (name of the form sim2real-probe-apigwv2-ts-<suffix>).
3. Step task#3 issues GetApis (GET /v2/apis) and asserts the wire shape of `$.items[<that api>].createdDate`.
4. Observe the returned createdDate has six fractional-second digits (e.g. '...:41.497008Z') where AWS emits exactly three ('...:41.497Z'); the step is reported as a mismatch at key `$.items[name="..."].createdDate` while the status stays 200.
