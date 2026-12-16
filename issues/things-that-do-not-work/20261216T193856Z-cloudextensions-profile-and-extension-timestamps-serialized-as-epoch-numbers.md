Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-create-read-list-delete
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-create-read-list-delete cloudextensions-profile-update-and-pinned-extension-release
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|CreateProfile|2xx->2xx|$.createdAt
Issue-Key: cloudextensions|CreateProfile|2xx->2xx|$.updatedAt
Issue-Key: cloudextensions|GetProfile|2xx->2xx|$.createdAt
Issue-Key: cloudextensions|GetProfile|2xx->2xx|$.updatedAt
Issue-Key: cloudextensions|ListProfiles|2xx->2xx|$.items[*].createdAt
Issue-Key: cloudextensions|ListProfiles|2xx->2xx|$.items[*].updatedAt
Issue-Key: cloudextensions|ListExtensions|2xx->2xx|$.items[*].arn
Issue-Key: cloudextensions|ListExtensions|2xx->2xx|$.items[*].documentationLink
Issue-Key: cloudextensions|ListExtensions|2xx->2xx|$.items[*].releasedAt
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# Profile and extension timestamps serialized as epoch numbers, not ISO-8601

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfile

## Description
Every timestamp this service returns is emitted as a bare JSON number (epoch seconds with a fractional part) instead of the ISO-8601 date-time string the model binds, so no modelled timestamp member in the service deserializes. Four causes, all on cloudextensions.

Cause 1 of 4: CreateProfile response timestamps.
AWS: Smithy CreateProfileOutput.createdAt / .updatedAt target IsoTimestamp, @required, @timestampFormat("date-time"); the service's only protocol is restJson1, so a date-time member is serialized as an RFC3339/ISO-8601 STRING (e.g. "2026-10-07T12:34:56.789Z"), never as a number.
Emulator: returns the members as JSON numbers - replay shows $.createdAt and $.updatedAt as 1797449518.66 against a recorded value of date-time shape (reported as '<shaped-not-asserted>' vs the number).
Why: an SDK that parses a date-time member fails to deserialize the response, or (in a lenient client) hands the caller a wrong instant; a client cannot tell creation time from the body at all.
Fix: the restJson1 response serializer for this service's IsoTimestamp members - the stored instant is built as an aws_smithy_types::DateTime (crate state helper `timestamp(millis)`), but it is written with the protocol's default epoch-seconds form instead of the member's @timestampFormat("date-time").
Traces: cloudextensions-profile-create-read-list-delete#task#1.

Cause 2 of 4: GetProfile response timestamps.
AWS: Smithy GetProfileOutput.createdAt / .updatedAt - IsoTimestamp, @required, @timestampFormat("date-time"); updatedAt "Equal to createdAt until the first update".
Emulator: same numeric epoch form ($.createdAt, $.updatedAt = 1797449518.66).
Why: the primary read of a profile cannot be deserialized by a generated client.
Fix: same serializer path as cause 1; GetProfile shares the profile projection.
Traces: cloudextensions-profile-create-read-list-delete#task#2.

Cause 3 of 4: ListProfiles items carry the same numeric timestamps.
AWS: Smithy ListProfiles output items are profile summaries whose createdAt/updatedAt are IsoTimestamp @timestampFormat("date-time").
Emulator: $.items[0].createdAt and $.items[0].updatedAt are numbers (1797449518.66).
Why: listing a page of profiles fails the same way as the single read, so neither path is usable.
Fix: same serializer path, exercised through the listing projection.
Traces: cloudextensions-profile-create-read-list-delete#task#3.

Cause 4 of 4: ListExtensions items diverge in releasedAt, arn and documentationLink.
AWS: Smithy ExtensionSummary.releasedAt is IsoTimestamp @required @timestampFormat("date-time"); .arn is Arn with pattern ^arn:[a-z0-9-]+:cloudextensions:[a-z0-9-]*:([0-9]{0,12}|aws):[a-z]+/[a-zA-Z0-9/_:-]+$ - the account segment explicitly admits the literal `aws`, which is what a service-published, partition-wide catalog resource uses; .documentationLink is a Url the service announces.
Emulator: $.items[0].releasedAt is the number 1791936000 rather than a date-time string; $.items[0].arn is minted with an EMPTY region segment combined with the caller's 12-digit account id ('arn:aws:cloudextensions::000000000000:extensions/aws:parameterstore'), which is not the shape the recorded catalog ARN has; $.items[0].documentationLink announces 'https://docs.aws.amazon.com/cloudextensions/parameterstore', a host the emulator does not serve (flagged host_not_own) - it must announce an address on the host it is reached on.
Why: a client reading the extension catalog cannot parse the release instant, is handed an ARN whose account/region pair does not identify a service-owned catalog resource, and is sent to an address the emulator does not answer on.
Hypothesis: the catalog ARN helper passes the request's account id for a resource the model annotates as region-less, where the published catalog should carry the `aws` account token.
Fix: the ListExtensions projection and the extension ARN helper in the service's state module, plus the same date-time serializer as the other three causes.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 (4 divergence clusters, verdict=mismatch, status matched in all four):
- cloudextensions-profile-create-read-list-delete#task#1 CreateProfile 201: $.createdAt value_mismatch (expected date-time shape, got 1797449518.66); $.updatedAt likewise.
- cloudextensions-profile-create-read-list-delete#task#2 GetProfile 200: $.createdAt / $.updatedAt = 1797449518.66.
- cloudextensions-profile-create-read-list-delete#task#3 ListProfiles 200: $.items[0].createdAt / $.items[0].updatedAt = 1797449518.66.
- cloudextensions-profile-update-and-pinned-extension-release#task#9 ListExtensions 200: $.items[0].releasedAt = 1791936000; $.items[0].arn = 'arn:aws:cloudextensions::000000000000:extensions/aws:parameterstore'; $.items[0].documentationLink = 'https://docs.aws.amazon.com/cloudextensions/parameterstore' (host_not_own).
Expected per Smithy model services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json: IsoTimestamp members carry @timestampFormat("date-time") on GetProfileOutput.createdAt/updatedAt and ExtensionSummary.releasedAt.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /profiles with a valid name (CreateProfile) and read $.createdAt in the 201 body - it is a JSON number, not an ISO-8601 string.
3. GET /profiles/{identifier} and GET /profiles - same numeric timestamps in the single read and in items[0].
4. GET /extensions - items[0].releasedAt is numeric, items[0].arn has an empty region segment with a concrete account id, and items[0].documentationLink names docs.aws.amazon.com rather than the emulator's own host.
