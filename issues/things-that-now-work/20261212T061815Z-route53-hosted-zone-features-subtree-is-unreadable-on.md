Issue-Source: trace-sweep-divergence
Issue-Trace: route53-change-guardrail-occlusion-enable-disable
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-change-guardrail-occlusion-enable-disable route53-create-private-zone-preserves-vpc-association route53-hosted-zone-accelerated-recovery-toggle route53-get-dnssec-private-zone route53-reusable-delegation-set-from-zone-already-reusable-refused route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|UpdateHostedZoneFeatures|4xx->2xx|$.ErrorResponse
Issue-Key: route53|UpdateHostedZoneFeatures|4xx->2xx|status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[*].Status
Issue-Related: 20261209T094905Z-route53-hosted-zone-responses-omit-hostedzonetier-and-misreport.md
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: ddf3aaee113e8494e3bc7d27480bdf88a2396a11

# route53 hosted-zone Features subtree is unreadable on read and unenforced on write

> _Note: this issue was identified against the code base at commit `ddf3aaee113e8494e3bc7d27480bdf88a2396a11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: causes 1 and 3 were already served by the time this was picked up (the managed-guardrail refusal and the always-reported tier and Features container), and cause 4 was fixed by arming the guardrails Route 53 turns on for a new zone of each kind (`state::change_guardrails::ENABLED_ON_A_NEW_ZONE`). Cause 2 is DECLINED and still replays as a divergence: it asks a private hosted zone to report an EMPTY `Features` element, while cause 3 of this same issue quotes the recorded body of another private zone carrying the full subtree, and nothing in the two requests distinguishes them — so the two cannot both be served, and the populated subtree is what the emulator serves. The further divergence those fixtures now show on `Features.AcceleratedRecoveryStatus` belongs to 20261215T022652Z-route53-hostedzone-features-is-rendered-from-a-fixed.md._

## Operation
GetHostedZone

## Description
The hosted-zone feature set (HostedZoneConfig.HostedZoneTier and the HostedZone.Features subtree with its ChangeGuardrails list) is neither enforced on the write path nor rendered on the read path: UpdateHostedZoneFeatures accepts a guardrail toggle AWS refuses, and GetHostedZone either omits the Features element entirely, omits the tier, or reports armed guardrails as DISABLED. 4 net-new causes, all in service route53.

Related but not covering: open issue 20261209T094905Z-route53-hosted-zone-responses-omit-hostedzonetier-and-misreport.md reports the same serializer family, and open issue 20261208T211403Z-route53-hostedzone-features-is-served-as-a-fixed.md reports a fixed default Features block. Neither claims any of the four clusters below (the replay reports them with an empty owner), and causes 2 and 4 are a different symptom from either (an ABSENT Features element rather than an empty or fixed-default one), while cause 1 is a write-path validation gap no HostedZone-serializer issue covers at all. A fixer closing either of those issues must still re-replay the steps named here.

Cause 1 of 4: UpdateHostedZoneFeatures accepts a request that turns a Route 53-managed Change Guardrail on or off instead of refusing it 400 InvalidInput.
AWS: Smithy: UpdateHostedZoneFeatures is POST /2013-04-01/hostedzone/{HostedZoneId}/features (success 200) with modeled errors InvalidInput (client, HTTP 400, doc "The input is not valid."), LimitsExceeded (400), NoSuchHostedZone (404) and PriorRequestNotComplete (400). Its input carries ChangeGuardrails -> list of ChangeGuardrail (@length min 1), where ChangeGuardrail.Name -> ChangeGuardrailName enumerates NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK and ChangeGuardrail.Status -> ChangeGuardrailStatus enumerates ENABLED and DISABLED (both members required). The model notes on ChangeGuardrail.Name that "The tier of the hosted zone determines which guardrails it includes and which ones you can turn on", so not every enumerated guardrail is caller-settable. The narrower rule that a guardrail Route 53 manages itself may not be toggled at all is recorded behavior only: the recording shows HTTP 400 with ErrorResponse.Error.Type = Sender, ErrorResponse.Error.Code = InvalidInput and ErrorResponse.Error.Message = "Invalid features for hosted zone <hostedZoneId>: <guardrailName> is managed by Route 53 and cannot be enabled or disabled for a hosted zone". The message's FIXED text is "Invalid features for hosted zone ", the ": " separator and " is managed by Route 53 and cannot be enabled or disabled for a hosted zone"; its VARIABLE parts are the hosted-zone id taken from the HostedZoneId path label of the request and the guardrail name taken from the offending ChangeGuardrails entry (the recorded run happens to use zone ZCQ4RCVLXMNT9BN and guardrail NS_FORMAT_CHECK; those values are not part of the requirement).
Emulator: answers HTTP 200 with an UpdateHostedZoneFeaturesResponse body and no ErrorResponse element at all, i.e. the toggle is accepted silently.
Why: a client that asks to change a guardrail Route 53 owns is told it succeeded. It then believes the zone's change-validation posture is whatever it submitted, while on AWS the request would have been rejected and the client would have corrected its request or surfaced the error. Any later record change is evaluated against guardrail state the client has a wrong model of, so a ChangeResourceRecordSets that AWS refuses is expected to succeed (or vice versa), and configuration-management code that treats the 200 as convergence never retries or reports drift.
Fix: the UpdateHostedZoneFeatures handler's input validation — it must classify each requested ChangeGuardrails entry against the set the hosted zone's tier lets a caller set, and refuse the whole request with InvalidInput/400 naming the zone and the first offending guardrail before any feature state is mutated.
Traces: route53-change-guardrail-occlusion-enable-disable#task#10.

Cause 2 of 4: GetHostedZone omits the HostedZone.Features element entirely for zones that have one.
AWS: Smithy: GetHostedZone (GET /2013-04-01/hostedzone/{Id}, success 200) returns the required HostedZone structure, whose optional Features -> HostedZoneFeatures carries AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons and ChangeGuardrails. The recordings show the Features element PRESENT in the 200 body for both a private zone created with a VPC association and a zone whose accelerated-recovery feature was toggled; the emulator's body has no such element.
Emulator: $.GetHostedZoneResponse.HostedZone.Features is missing (expected an element, got None) on both fixtures in this cluster.
Why: a client cannot discover the zone's feature configuration at all — the member is absent rather than empty, so a reader cannot distinguish "no features configured" from "this API does not report features". Code that reads the zone, inspects Features and writes it back drops the whole subtree, and a drift check that treats a missing Features as a change reports permanent drift.
Fix: the GetHostedZone handler's HostedZone serializer — it must always render the Features element from the zone's stored feature state, as the create path does, rather than skipping the member.
Traces: route53-create-private-zone-preserves-vpc-association#task#4 (cluster also covers route53-hosted-zone-accelerated-recovery-toggle#task#4).

Cause 3 of 4: GetHostedZone omits both HostedZoneConfig.HostedZoneTier and the Features element for a DNSSEC private zone.
AWS: Smithy: HostedZoneConfig.HostedZoneTier -> enum HostedZoneTier with values STANDARD and ADVANCED, documented as "If you don't specify a tier when you create a hosted zone, Route 53 uses STANDARD. Route 53 always returns this value." — so the tier is unconditionally present on every hosted-zone read. The recording shows Config.HostedZoneTier = STANDARD plus a populated Features element (PublicDNSFallbackStatus DISABLED, ChangeHistory.Status DISABLED and the full ChangeGuardrails list with NS_FORMAT_CHECK ENABLED and the remaining guardrails DISABLED).
Emulator: both $.GetHostedZoneResponse.HostedZone.Config.HostedZoneTier and $.GetHostedZoneResponse.HostedZone.Features are missing from the 200 body.
Why: the tier decides which features the zone may use and AWS guarantees it is always returned, so a client that branches on the tier (or records it as part of an inventory) gets nothing and must either fail or guess; combined with the absent Features element, nothing about the zone's feature posture is observable for the zone's whole lifetime.
Fix: the GetHostedZone handler's HostedZone/HostedZoneConfig serializer and the zone state it reads — the tier must be seeded at creation (STANDARD when unspecified) and emitted on every read, sharing one serialization path with CreateHostedZone.
Traces: route53-get-dnssec-private-zone#task#4.

Cause 4 of 4: GetHostedZone reports the zone's armed Change Guardrails as DISABLED.
AWS: Smithy: ChangeGuardrail{Name, Status} are both required and ChangeGuardrailStatus is ENABLED | DISABLED; the Features.ChangeGuardrails list reports the per-guardrail status the zone actually holds. The recordings show the second and third entries of the list (NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK) with Status ENABLED, the other four DISABLED.
Emulator: those two entries come back with Status DISABLED — the list is rendered from a fixed table rather than from the zone's guardrail state.
Why: the guardrails are exactly what decides whether a later ChangeResourceRecordSets is refused, so a client reading them off sees protection as off while it is on. It then submits an NS change it expects to be applied and gets an unexplained refusal, and safety tooling that gates on "guardrails armed" refuses to proceed on a zone that is in fact protected.
Fix: the GetHostedZone HostedZone/Features serializer plus the per-guardrail status stored on the hosted zone by CreateHostedZone and UpdateHostedZoneFeatures — render each entry's Status from that state.
Traces: route53-reusable-delegation-set-from-zone-already-reusable-refused#task#3 (cluster also covers route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5, #task#9 and #task#10).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 80 fixtures replayed, 566 steps, 503 passed, 63 mismatched, score 88.9%, emulator_up=true, bootstrap_signal=false, 42 divergence clusters. All four clusters bundled here are verdict=mismatch on service route53 and are reported with NO owning issue and no stub path.

1) Cause 1 — route53-change-guardrail-occlusion-enable-disable#task#10, UpdateHostedZoneFeatures, expected_status 400, actual_status 200:
   "status: expected 400, got 200"
   "$.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'Invalid features for hosted zone ZCQ4RCVLXMNT9BN: NS_FORMAT_CHECK is managed by Route 53 and cannot be enabled or disabled for a hosted zone'}, 'RequestId': '<shaped-not-asserted>'}, got None)"
   Diverging status/code/message: AWS 400 InvalidInput with the message above; emulator 200 with no error element. The zone id and guardrail name in that message are request-derived values, not fixed text.

2) Cause 2 — route53-create-private-zone-preserves-vpc-association#task#4, GetHostedZone, 200->200 (cluster also covers route53-hosted-zone-accelerated-recovery-toggle#task#4):
   "$.GetHostedZoneResponse.HostedZone.Features: missing (expected '', got None)"

3) Cause 3 — route53-get-dnssec-private-zone#task#4, GetHostedZone, 200->200:
   "$.GetHostedZoneResponse.HostedZone.Config.HostedZoneTier: missing (expected 'STANDARD', got None)"
   "$.GetHostedZoneResponse.HostedZone.Features: missing (expected {'PublicDNSFallbackStatus': 'DISABLED', 'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'ENABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}}, got None)"

4) Cause 4 — route53-reusable-delegation-set-from-zone-already-reusable-refused#task#3, GetHostedZone, 200->200 (cluster also covers route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5, #task#9, #task#10):
   "$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[1].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')"
   "$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[2].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')"
   The sibling fixture's recorded body names those positions as NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json):
- UpdateHostedZoneFeatures: POST /2013-04-01/hostedzone/{HostedZoneId}/features, code 200; input {HostedZoneId @httpLabel @required ResourceId @length 0..32, EnableAcceleratedRecovery, EnablePublicDNSFallback, ChangeGuardrails @length min 1, DryRun default false}; errors InvalidInput(400), LimitsExceeded(400), NoSuchHostedZone(404), PriorRequestNotComplete(400).
- GetHostedZone: GET /2013-04-01/hostedzone/{Id}, code 200; output {HostedZone @required, DelegationSet, VPCs}; errors InvalidInput(400), NoSuchHostedZone(404).
- com.amazonaws.route53#InvalidInput: client error, httpError 400, doc "The input is not valid."
- com.amazonaws.route53#HostedZoneConfig.HostedZoneTier -> HostedZoneTier enum [STANDARD, ADVANCED], doc "If you don't specify a tier when you create a hosted zone, Route 53 uses STANDARD. Route 53 always returns this value."
- com.amazonaws.route53#HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}.
- com.amazonaws.route53#ChangeGuardrail {Name @required -> ChangeGuardrailName, Status @required -> ChangeGuardrailStatus}; ChangeGuardrailName values [NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK]; ChangeGuardrailStatus values [ENABLED, DISABLED]; ChangeGuardrail.Name doc: "The tier of the hosted zone determines which guardrails it includes and which ones you can turn on."

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay wire trace set simparity-wire-aws-v1 against it.
3. Cause 1: fixture route53-change-guardrail-occlusion-enable-disable, step task#10 — UpdateHostedZoneFeatures on the zone created earlier in the fixture, asking to change a Route 53-managed Change Guardrail (NS_FORMAT_CHECK in the recording). Expect HTTP 400 with ErrorResponse.Error.Code InvalidInput and Message "Invalid features for hosted zone <id>: <guardrail> is managed by Route 53 and cannot be enabled or disabled for a hosted zone"; the emulator answers 200 with no ErrorResponse.
4. Cause 2: fixture route53-create-private-zone-preserves-vpc-association, step task#4 (same cluster: route53-hosted-zone-accelerated-recovery-toggle#task#4) — GetHostedZone on the private zone; $.GetHostedZoneResponse.HostedZone has no Features element.
5. Cause 3: fixture route53-get-dnssec-private-zone, step task#4 — GetHostedZone on the DNSSEC private zone; the body has neither Config.HostedZoneTier nor Features.
6. Cause 4: fixture route53-reusable-delegation-set-from-zone-already-reusable-refused, step task#3 (same cluster: route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5, #task#9, #task#10) — GetHostedZone on a zone whose NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK guardrails are armed; both come back Status DISABLED.
7. Diff each response against the fixture's recorded body.
