Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-license-endpoint-get-and-delete
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-license-endpoint-get-and-delete deadline-license-endpoint-lifecycle
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|CreateLicenseEndpoint|2xx->2xx|$.arn
Issue-Key: deadline|GetLicenseEndpoint|2xx->2xx|$.arn
Issue-Key: deadline|GetLicenseEndpoint|2xx->2xx|$.dnsName
Issue-Key: deadline|GetLicenseEndpoint|2xx->2xx|$.statusMessage
Issue-Key: deadline|ListLicenseEndpoints|2xx->2xx|$.licenseEndpoints[vpcId="vpc-00000000000000089"].arn
Issue-Key: deadline|ListLicenseEndpoints|2xx->2xx|$.licenseEndpoints[vpcId="vpc-00000000000000089"].statusMessage
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 2ac82e7465bc8fbbc0ddeb2eb84477f1ea171358

# deadline license-endpoint replies omit arn, author their own statusMessage, and announce a foreign dnsName (3 causes)

> _Note: this issue was identified against the code base at commit `2ac82e7465bc8fbbc0ddeb2eb84477f1ea171358`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLicenseEndpoint

## Description
Every deadline license-endpoint reply path diverges from AWS: the resource ARN member is never serialized, the endpoint's status message is emulator-authored prose instead of AWS's fixed text, and the endpoint's DNS name is an address the emulator does not serve. Three causes, all in the license-endpoint handlers/serializers of the deadline crate.

Cause 1 of 3 — CreateLicenseEndpoint omits `arn` (fixture deadline-license-endpoint-get-and-delete, step task#4).
AWS: recorded behavior only — the on-disk Smithy model's CreateLicenseEndpointResponse declares only `licenseEndpointId` (Smithy: CreateLicenseEndpoint POST /2023-10-12/license-endpoints, output {licenseEndpointId @required ^le-[0-9a-f]{32}$}), but the recorded 200 response additionally carries an `arn` member holding the license endpoint's ARN, shaped arn:aws:deadline:<region>:<account>:license-endpoint/<licenseEndpointId>. The region, account id and license-endpoint id are values taken from the request context and the created resource; only the `arn:aws:deadline:` prefix and the `license-endpoint/` segment are fixed text.
Emulator: returns 200 with the body's `arn` absent entirely (replay: "$.arn: missing (expected '<shaped-not-asserted>', got None)").
Why: a client that records the ARN returned by the create call — to tag the endpoint, to reference it from a policy, or to correlate it in CloudTrail/Config — gets null and cannot construct the reference itself without re-deriving the ARN format.
Fix: the CreateLicenseEndpoint handler's response serializer in the deadline service crate must populate `arn` from the stored resource identity.

Cause 2 of 3 — GetLicenseEndpoint omits `arn`, invents the status message, and returns a dnsName pointing off-box (fixture deadline-license-endpoint-get-and-delete, step task#5).
AWS: recorded behavior only for `arn` (same ARN shape as Cause 1, here arn:aws:deadline:<region>:<account>:license-endpoint/<licenseEndpointId>). For `statusMessage` the Smithy model declares GetLicenseEndpoint.statusMessage @required, target StatusMessage @length(min 0, max 1024); the recording shows AWS serving the fixed sentence "No status message provided." for an endpoint with no condition to report — that whole sentence is fixed text with no variable part. For `dnsName` (Smithy: GetLicenseEndpoint.dnsName, target DnsName) AWS returns the VPC-endpoint hostname that actually resolves to the endpoint.
Emulator: returns 200 with `arn` missing, `statusMessage` = "License endpoint is ready" (wording the emulator authored; AWS never emits it for this state), and a `dnsName` the replay flags host_not_own — a vpce-<id>.vpce-svc-<id>.<region>.vpce.amazonaws.com name that is not an address this emulator serves.
Why: a client that asserts on the status message sees text no AWS reply contains, so a readiness poll keyed on AWS's wording never settles; a licensing client that takes `dnsName` and connects to it is sent to a hostname the emulator does not answer on (and that resolves, if at all, outside the emulator), so the license checkout silently leaves the emulated environment instead of reaching it.
Fix: the GetLicenseEndpoint handler/serializer — emit `arn`, emit AWS's fixed statusMessage text for the no-message state, and derive `dnsName` from the host/endpoint the emulator is actually reached on rather than a synthesized AWS vpce hostname.

Cause 3 of 3 — ListLicenseEndpoints summaries omit `arn` and carry the same invented status message (fixture deadline-license-endpoint-lifecycle, step task#9).
AWS: recorded behavior only for `arn` — the model's LicenseEndpointSummary declares licenseEndpointId/status/statusMessage/vpcId, yet the recorded list reply carries `arn` per summary, same shape as Cause 1. statusMessage in the summary is AWS's fixed "No status message provided." (Smithy: LicenseEndpointSummary.statusMessage, StatusMessage @length 0..1024).
Emulator: each element of `$.licenseEndpoints` omits `arn` and reports statusMessage "License endpoint is ready".
Why: the list view — the path a client uses to discover endpoints it did not create — exposes neither the ARN nor AWS's status wording, so discovery-then-reference and readiness filtering both break, and the list and get views disagree with AWS identically.
Fix: the ListLicenseEndpoints summary serializer, sharing the same ARN derivation and status-message source as the single-resource read.

Related but NOT covering these: the open issues 20261209T202154Z-deadline-resource-responses-omit-the-arn-member-entirely.md and 20261211T084855Z-deadline-getfleet-and-getqueue-read-replies-omit-the.md own the arn omission on farms/fleets/queues/budgets/jobs; none of them carries a license-endpoint replay key, and no open issue covers the statusMessage or dnsName divergences here.

## Evidence
Cause 1 — CreateLicenseEndpoint, deadline-license-endpoint-get-and-delete#task#4 (also deadline-license-endpoint-lifecycle#task#7), status 200 vs 200:
  $.arn: missing (expected '<shaped-not-asserted>' — an arn:aws:deadline:<region>:<account>:license-endpoint/<le-id> value, got None)

Cause 2 — GetLicenseEndpoint, deadline-license-endpoint-get-and-delete#task#5 (also deadline-license-endpoint-lifecycle#task#8), status 200 vs 200:
  $.arn: missing (expected an arn:aws:deadline:<region>:<account>:license-endpoint/<le-id> value, got None)
  $.statusMessage: value_mismatch (expected 'No status message provided.', got 'License endpoint is ready')
  $.dnsName: host_not_own (emulator announced a vpce-<id>.vpce-svc-<id>.<region>.vpce.amazonaws.com hostname it does not serve)

Cause 3 — ListLicenseEndpoints, deadline-license-endpoint-lifecycle#task#9, status 200 vs 200:
  $.licenseEndpoints[vpcId="vpc-..."].arn: missing (expected an arn:aws:deadline:<region>:<account>:license-endpoint/<le-id> value, got None)
  $.licenseEndpoints[vpcId="vpc-..."].statusMessage: value_mismatch (expected 'No status message provided.', got 'License endpoint is ready')

Model cited: Smithy deadline (services/service-com-amazonaws-deadline-deadline/smithy-model/com-amazonaws-deadline-deadline.json) — GetLicenseEndpoint output {licenseEndpointId @required, status @required, statusMessage @required (StatusMessage @length 0..1024), vpcId, dnsName (DnsName), subnetIds, securityGroupIds}; LicenseEndpointSummary {licenseEndpointId, status, statusMessage, vpcId}; neither declares `arn`, so the ARN requirement is recorded behavior only.

## Steps to Reproduce
1. Replay fixture deadline-license-endpoint-get-and-delete against the emulator.
   - step task#4 (CreateLicenseEndpoint): response body has no `arn`.
   - step task#5 (GetLicenseEndpoint): response has no `arn`, statusMessage is 'License endpoint is ready' rather than 'No status message provided.', and dnsName is a vpce.amazonaws.com hostname the emulator does not serve.
2. Replay fixture deadline-license-endpoint-lifecycle.
   - step task#9 (ListLicenseEndpoints): each summary omits `arn` and repeats the non-AWS statusMessage.
3. Compare each response body against the recorded AWS response for the same step.
