Issue-Source: trace-sweep-divergence
Issue-Trace: mediaconnect-destination-endpoint-registry-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediaconnect-destination-endpoint-registry-lifecycle mediaconnect-router-input-name-filtered-listing mediaconnect-source-endpoint-registry-lifecycle
Issue-Shape-Id: com.amazonaws.mediaconnect#MediaConnect
Issue-Key: mediaconnect|RegisterDestinationEndpoint|2xx->2xx|$.destinationEndpoint.createdAt
Issue-Key: mediaconnect|RegisterDestinationEndpoint|2xx->2xx|$.destinationEndpoint.updatedAt
Issue-Key: mediaconnect|GetDestinationEndpoint|2xx->2xx|$.destinationEndpoint.createdAt
Issue-Key: mediaconnect|GetDestinationEndpoint|2xx->2xx|$.destinationEndpoint.updatedAt
Issue-Key: mediaconnect|ListDestinationEndpoints|2xx->2xx|$.destinationEndpoints[*].createdAt
Issue-Key: mediaconnect|ListDestinationEndpoints|2xx->2xx|$.destinationEndpoints[*].updatedAt
Issue-Key: mediaconnect|ListRouterInputs|2xx->2xx|$.routerInputs[*].createdAt
Issue-Key: mediaconnect|ListRouterInputs|2xx->2xx|$.routerInputs[*].updatedAt
Issue-Key: mediaconnect|GetSourceEndpoint|2xx->2xx|$.sourceEndpoint.createdAt
Issue-Key: mediaconnect|GetSourceEndpoint|2xx->2xx|$.sourceEndpoint.updatedAt
Issue-Key: mediaconnect|ListSourceEndpoints|2xx->2xx|$.sourceEndpoints[*].createdAt
Issue-Key: mediaconnect|ListSourceEndpoints|2xx->2xx|$.sourceEndpoints[*].updatedAt
Issue-Finder-Service: com.amazonaws.mediaconnect#MediaConnect
Issue-Trace-Services: com.amazonaws.mediaconnect#MediaConnect
Issue-Commit: c4902906fab6c184bef3dcc28153e11bd2a8533d

# mediaconnect: timestamp members serialized as epoch numbers instead of date-time strings

> _Note: this issue was identified against the code base at commit `c4902906fab6c184bef3dcc28153e11bd2a8533d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterDestinationEndpoint

## Description
6 causes. Every MediaConnect resource that carries createdAt/updatedAt serializes those members as a bare epoch-seconds number instead of the RFC3339 date-time string the model pins. The defect is one serializer rule, but it reaches six distinct operations and both the singular and the list/array projections of each resource, so each operation is listed as its own cause and each must be re-replayed.

Shared statement of the fault --
AWS: the Smithy model pins the format explicitly. SourceEndpoint.CreatedAt / SourceEndpoint.UpdatedAt, DestinationEndpoint.CreatedAt / DestinationEndpoint.UpdatedAt and RouterInput.CreatedAt / RouterInput.UpdatedAt all target `Timestamp` and all carry `timestampFormat: date-time` (Smithy: com.amazonaws.mediaconnect#SourceEndpoint$CreatedAt/$UpdatedAt, #DestinationEndpoint$CreatedAt/$UpdatedAt, #RouterInput$CreatedAt/$UpdatedAt, each `@timestampFormat("date-time")`, each `@required`). `date-time` means the member is serialized as an RFC3339/ISO-8601 string (e.g. a `YYYY-MM-DDThh:mm:ss(.sss)Z` instant), NOT as the restJson1 default epoch-seconds number. The recorded responses agree: the fixture asserts a shaped date-time value at each of these paths.
Emulator: the member is emitted as a JSON number of epoch seconds with fractional precision (the replay shows values of the form `1797209590.344171` at each `createdAt`/`updatedAt` path), so the shaped date-time assertion fails with `value_mismatch` on every one of them. The HTTP status is correct in all six cases; only the timestamp encoding diverges.
Why: a generated AWS SDK deserializes a `@timestampFormat("date-time")` member by parsing a string. Handed a number, the client either throws a deserialization error for the whole response or yields a null/epoch-zero instant, so a caller cannot read createdAt/updatedAt at all — and since both members are `@required`, the failure takes down the entire RegisterSourceEndpoint / RegisterDestinationEndpoint / Get* / List* response, not just the one field. Any client that sorts, ages out, or displays resources by creation time is broken.
Fix: the mediaconnect response serializer for the SourceEndpoint, DestinationEndpoint and RouterInput shapes — the timestamp member writer must honour the `date-time` timestampFormat trait rather than falling through to the protocol-default epoch-seconds encoding. Fixing it once in the shared timestamp writer should close all six causes; apply it to the list projections too, since those serialize through the same shapes.

Cause 1 of 6: RegisterDestinationEndpoint — `$.destinationEndpoint.createdAt` and `$.destinationEndpoint.updatedAt` are epoch numbers on the 201 create response. Fixture mediaconnect-destination-endpoint-registry-lifecycle, step task#1.
Cause 2 of 6: GetDestinationEndpoint — same two paths on the 200 read-back. Fixture mediaconnect-destination-endpoint-registry-lifecycle, step task#2.
Cause 3 of 6: ListDestinationEndpoints — `$.destinationEndpoints[0].createdAt` / `.updatedAt`; the list projection has the same bug. Fixture mediaconnect-destination-endpoint-registry-lifecycle, step task#3.
Cause 4 of 6: ListRouterInputs — `$.routerInputs[0].createdAt` / `.updatedAt`. Fixture mediaconnect-router-input-name-filtered-listing, step task#5.
Cause 5 of 6: GetSourceEndpoint — `$.sourceEndpoint.createdAt` / `.updatedAt`. Fixture mediaconnect-source-endpoint-registry-lifecycle, step task#2.
Cause 6 of 6: ListSourceEndpoints — `$.sourceEndpoints[0].createdAt` / `.updatedAt`. Fixture mediaconnect-source-endpoint-registry-lifecycle, step task#3.

Note: the same epoch-number encoding also shows up inside the divergences filed separately for the router configuration defaults and for the endpoint registration state; closing this serializer bug is a prerequisite for those two to replay clean, but they carry independent causes of their own. No existing open mediaconnect issue covers timestamp encoding (the open issues concern the router-interface union payload, PurchaseOffering, Source.IngestIp addressing, the union-typed Configuration input and RIST port validation).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 6 clusters, all verdict=mismatch, expected_status == actual_status in every one (the body diverges, not the status):

- RegisterDestinationEndpoint, mediaconnect-destination-endpoint-registry-lifecycle#task#1, 201->201: `$.destinationEndpoint.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1797209590.344171)`; `$.destinationEndpoint.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1797209590.344171)`
- GetDestinationEndpoint, mediaconnect-destination-endpoint-registry-lifecycle#task#2, 200->200: same two paths, same epoch value
- ListDestinationEndpoints, mediaconnect-destination-endpoint-registry-lifecycle#task#3, 200->200: `$.destinationEndpoints[0].createdAt` / `$.destinationEndpoints[0].updatedAt`, epoch numbers
- ListRouterInputs, mediaconnect-router-input-name-filtered-listing#task#5, 200->200: `$.routerInputs[0].createdAt` / `.updatedAt`, got 1797209600.2957048
- GetSourceEndpoint, mediaconnect-source-endpoint-registry-lifecycle#task#2, 200->200: `$.sourceEndpoint.createdAt` / `.updatedAt`, got 1797209635.5483642
- ListSourceEndpoints, mediaconnect-source-endpoint-registry-lifecycle#task#3, 200->200: `$.sourceEndpoints[0].createdAt` / `.updatedAt`, got 1797209635.5483642

Expected: each of these members is a date-time STRING (RFC3339 instant). The specific instants above are per-run clock values and are not themselves a requirement — the requirement is the encoding (string, not number) mandated by `@timestampFormat("date-time")` on SourceEndpoint/DestinationEndpoint/RouterInput CreatedAt and UpdatedAt.
Actual: a JSON number of epoch seconds with fractional part, at every one of those paths.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture mediaconnect-destination-endpoint-registry-lifecycle step task#1 (RegisterDestinationEndpoint) and read `$.destinationEndpoint.createdAt` in the 201 body: it is a number such as 1797209590.344171 rather than a date-time string.
4. Repeat for steps task#2 (GetDestinationEndpoint) and task#3 (ListDestinationEndpoints) of the same fixture, for mediaconnect-router-input-name-filtered-listing step task#5 (ListRouterInputs), and for mediaconnect-source-endpoint-registry-lifecycle steps task#2 (GetSourceEndpoint) and task#3 (ListSourceEndpoints) — each shows the same epoch-number encoding at its createdAt/updatedAt paths.
5. Equivalently, call the operations with a generated AWS SDK: deserialization of the @required date-time members fails.
