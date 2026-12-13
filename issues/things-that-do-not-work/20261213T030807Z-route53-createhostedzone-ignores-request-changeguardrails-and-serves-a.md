Issue-Source: trace-sweep-divergence
Issue-Trace: route53-get-dnssec-private-zone
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-get-dnssec-private-zone route53-hosted-zone-comment-tags-and-not-found
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Key: route53|UpdateHostedZoneComment|2xx->2xx|$.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|UpdateHostedZoneComment|2xx->2xx|$.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: e142064caa4fc08d51bc43ecac95e969270f8086

# route53 CreateHostedZone ignores request ChangeGuardrails and serves a fixed Features table

> _Note: this issue was identified against the code base at commit `e142064caa4fc08d51bc43ecac95e969270f8086`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
The hosted-zone Features subtree is not derived from the zone's own feature state on ANY hosted-zone write or read-back: CreateHostedZone either renders Features as an empty element or fills its ChangeGuardrails list from a fixed built-in table instead of from the request, and the same fixed table is then echoed by GetHostedZone and UpdateHostedZoneComment. 4 net-new causes, all in service route53.

Related but not covering: open issue 20261212T061815Z-route53-hosted-zone-features-subtree-is-unreadable-on.md reports the same serializer family but claims only the clusters where Features (or Config.HostedZoneTier) is ABSENT on GetHostedZone and the clusters where an armed guardrail is reported DISABLED; open issue 20261212T174729Z-route53-gethostedzone-reports-features-acceleratedrecoverystatus-disabled-on-a--r3.md claims only AcceleratedRecoveryStatus. The replay reports every cluster below with an EMPTY owner, and they are the opposite symptom from those issues: here the element is PRESENT but EMPTY on the CREATE path, and guardrails the recording reports DISABLED come back ENABLED (the owned issue reports armed guardrails coming back DISABLED). A fixer closing either of those issues must still re-replay the steps named here.

Cause 1 of 4: CreateHostedZone returns a Features element with no children, so a freshly created zone reports no feature posture at all.
AWS: Smithy: CreateHostedZone is POST /2013-04-01/hostedzone with success code 201 and output {HostedZone @required, ChangeInfo @required, DelegationSet @required, VPC, Location @httpHeader "Location" @required}. HostedZone.Features -> HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}; ChangeGuardrail {Name @required -> ChangeGuardrailName enumerating NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK; Status @required -> ChangeGuardrailStatus enumerating ENABLED, DISABLED}. The recording shows the 201 body carrying a POPULATED Features element: PublicDNSFallbackStatus, a ChangeHistory.Status and the full ChangeGuardrails list with one guardrail armed and the rest DISABLED.
Emulator: the Features element is emitted but empty — the replay reports $.CreateHostedZoneResponse.HostedZone.Features as type_mismatch, expected the structure above, got ''.
Why: a client that creates a zone and reads its feature posture straight off the create response (the normal create-then-configure flow, since the response is authoritative for the new zone) gets an element with no members. It cannot tell "no features" from "features not reported", so it either treats every guardrail as off — and submits NS/alias changes AWS would refuse — or re-reads the zone and finds the same gap. Code that round-trips the zone (read Features, modify one member, write it back) drops the whole subtree.
Fix: the CreateHostedZone handler's HostedZone/HostedZoneFeatures serializer together with the feature state seeded for the new zone — the zone's stored feature set must be materialised at creation and rendered through one shared HostedZone serializer, the same one the read paths use.
Traces: route53-get-dnssec-private-zone#setup#2.

Cause 2 of 4: CreateHostedZone reports guardrail statuses from a fixed table instead of from the created zone, so guardrails the request leaves off come back armed.
AWS: Smithy: CreateHostedZoneRequest carries ChangeGuardrails -> ChangeGuardrails (@length min 1), i.e. the caller selects which Change Guardrails the new zone gets, and ChangeGuardrail.Name's documentation notes that "The tier of the hosted zone determines which guardrails it includes and which ones you can turn on". The response's HostedZone.Features.ChangeGuardrails therefore reports the per-guardrail Status the zone actually ended up with. In this recording NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK are both reported with Status DISABLED; in the recording for cause 1 (a different request) NS_FORMAT_CHECK is ENABLED — the status is per-zone, not a constant.
Emulator: both entries come back Status ENABLED: $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status value_mismatch (expected 'DISABLED', got 'ENABLED') and the same for [Name="NS_FORMAT_CHECK"].
Why: Change Guardrails are exactly what decides whether a later ChangeResourceRecordSets is accepted or refused. A client told a guardrail is ENABLED on a zone where it is off expects AWS to block an unsafe NS or alias change, so it skips its own validation and submits a change that is in fact applied unchecked; conversely safety tooling that gates on the reported posture proceeds against a zone it has misread. Because the statuses never follow the request, the create response can never be trusted.
Fix: the CreateHostedZone handler's state construction — the request's ChangeGuardrails selection (and the tier-derived default set for guardrails it does not name) must be stored on the hosted zone and the response rendered from that stored state, not from a built-in constant list.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#1.

Cause 3 of 4: GetHostedZone echoes the same fixed guardrail table on read-back.
AWS: Smithy: GetHostedZone is GET /2013-04-01/hostedzone/{Id} with success 200 and output {HostedZone @required, DelegationSet, VPCs}; HostedZone.Features.ChangeGuardrails reports each guardrail's stored Status, with ChangeGuardrail.Name and .Status both @required. The recording's 200 body reports NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK with Status DISABLED for this zone, both immediately after creation and again later in the fixture's lifecycle.
Emulator: both come back Status ENABLED — $.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status and [Name="NS_FORMAT_CHECK"].Status, expected 'DISABLED', got 'ENABLED' — on both the early and the late read of the same zone.
Why: the read path is where configuration-management and drift-detection code learns the zone's change-validation posture. Reporting guardrails as armed when they are not makes a drift check see a change that was never made (and keep seeing it, since no write can move the reported value), and makes a client relying on guardrail enforcement skip the validation AWS would have performed.
Fix: the GetHostedZone handler's HostedZone/Features serializer and the per-zone guardrail state it reads — it must share the stored-state-driven serializer from cause 2 rather than re-emitting a default table.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#3 (the cluster also covers route53-hosted-zone-comment-tags-and-not-found#task#13).

Cause 4 of 4: UpdateHostedZoneComment's response carries the same fixed guardrail table.
AWS: Smithy: UpdateHostedZoneComment returns the updated HostedZone structure, so its Features.ChangeGuardrails list is subject to the same per-zone Status rule as the create and get paths (ChangeGuardrail.Name/.Status @required, ChangeGuardrailStatus = ENABLED | DISABLED). The recording's 200 body reports NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK with Status DISABLED — updating the comment does not change the zone's guardrails.
Emulator: $.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status and [Name="NS_FORMAT_CHECK"].Status both come back 'ENABLED' where 'DISABLED' is expected.
Why: a client that updates a comment and keeps the returned HostedZone as its current view of the zone (the point of returning the full structure) silently adopts a wrong guardrail posture, with the same consequences as cause 3 — and it adopts it from an operation that touched nothing but the comment, so the response looks like confirmation that the rest of the zone is unchanged.
Fix: the UpdateHostedZoneComment handler's response serializer — it must render the stored HostedZone through the same Features serializer as the create and get paths instead of rebuilding a default Features block.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#12.

## Evidence
Replay of wire trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 80 fixtures replayed, 566 steps, 528 passed, 38 mismatched, score 93.3%, 28 divergence clusters. All four clusters bundled here are verdict=mismatch on service route53 and are reported with NO owning issue (owned_by=[]) and no stub_path.

1) Cause 1 — route53-get-dnssec-private-zone#setup#2, CreateHostedZone, expected_status 201, actual_status 201:
   "$.CreateHostedZoneResponse.HostedZone.Features: type_mismatch (expected {'PublicDNSFallbackStatus': 'DISABLED', 'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'ENABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}}, got '')"
   Status and error class do not diverge (201 both sides); the divergence is the empty Features element.

2) Cause 2 — route53-hosted-zone-comment-tags-and-not-found#task#1, CreateHostedZone, 201->201:
   "$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_DELEGATION_AUTHORITY_CHECK\"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')"
   "$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_FORMAT_CHECK\"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')"

3) Cause 3 — route53-hosted-zone-comment-tags-and-not-found#task#3, GetHostedZone, 200->200 (cluster also covers route53-hosted-zone-comment-tags-and-not-found#task#13):
   "$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_DELEGATION_AUTHORITY_CHECK\"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')"
   "$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_FORMAT_CHECK\"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')"

4) Cause 4 — route53-hosted-zone-comment-tags-and-not-found#task#12, UpdateHostedZoneComment, 200->200:
   "$.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_DELEGATION_AUTHORITY_CHECK\"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')"
   "$.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_FORMAT_CHECK\"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')"

Cross-fixture evidence that the guardrail list is a constant and not per-zone state: the two fixtures disagree on what the recorded list contains (route53-get-dnssec-private-zone records five entries with NS_FORMAT_CHECK ENABLED and no NS_DELEGATION_AUTHORITY_CHECK entry; route53-hosted-zone-comment-tags-and-not-found records NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK both DISABLED), while the emulator serves the same armed pair in all three operations.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json):
- CreateHostedZone: POST /2013-04-01/hostedzone, code 201; input {Name @required DNSName @length 0..1024, VPC, CallerReference @required Nonce @length 1..128, HostedZoneConfig, DelegationSetId ResourceId @length 0..32, EnablePublicDNSFallback, ChangeGuardrails @length min 1}; output {HostedZone @required, ChangeInfo @required, DelegationSet @required, VPC, Location @httpHeader Location @required ResourceURI @length 0..1024}; errors include InvalidInput (client, 400) and InvalidDomainName (400).
- GetHostedZone: GET /2013-04-01/hostedzone/{Id}, code 200; output {HostedZone @required, DelegationSet, VPCs}.
- com.amazonaws.route53#HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}.
- com.amazonaws.route53#ChangeGuardrail {Name @required -> ChangeGuardrailName, Status @required -> ChangeGuardrailStatus}; ChangeGuardrailName values [NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK]; ChangeGuardrailStatus values [ENABLED, DISABLED]; ChangeGuardrail.Name doc: "The tier of the hosted zone determines which guardrails it includes and which ones you can turn on."

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay wire trace set simparity-wire-aws-v1 against it (replay_wire_corpus).
3. Cause 1: fixture route53-get-dnssec-private-zone, step setup#2 — CreateHostedZone for the private DNSSEC zone. Expect a 201 whose HostedZone.Features carries PublicDNSFallbackStatus, ChangeHistory.Status and a five-entry ChangeGuardrails list; the emulator emits an empty Features element.
4. Cause 2: fixture route53-hosted-zone-comment-tags-and-not-found, step task#1 — CreateHostedZone. Read HostedZone.Features.ChangeGuardrails: the entries named NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK must have Status DISABLED for this zone; the emulator reports both ENABLED.
5. Cause 3: same fixture, step task#3 (and task#13 in the same cluster) — GetHostedZone on that zone; the same two guardrails come back ENABLED instead of DISABLED, both right after creation and later in the fixture.
6. Cause 4: same fixture, step task#12 — UpdateHostedZoneComment on that zone; the returned HostedZone repeats the same two ENABLED guardrails.
7. Diff each response body against the fixture's recorded body; the guardrail list the emulator serves is identical across all three operations and across fixtures whose recordings differ.
