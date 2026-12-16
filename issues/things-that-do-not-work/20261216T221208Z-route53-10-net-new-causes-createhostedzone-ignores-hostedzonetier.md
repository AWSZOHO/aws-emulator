Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.alias-target-guardrail-deleting-a-pointed-to-record-rejected route53.alias-target-guardrail-rejects-deleting-a-record-an-alias-still-names route53.alias-target-guardrail-rejects-deleting-a-target-its-alias-still-points-to route53.alias-target-guardrail-rejects-deleting-an-aliased-record route53.change-batch-read-returns-every-change-as-the-zone-lists-it route53.change-batch-read-through-another-zone-rejected route53.change-batch-read-under-another-zone-rejected-with-no-such-change route53.change-batch-read-with-the-change-prefix-matches-the-short-id-read route53.change-batch-shows-lowercased-names-and-only-upserted-values route53.change-batches-filtered-by-submitted-after-and-before route53.change-batches-list-newest-first-without-sort-order route53.change-batches-resume-after-another-zones-change-rejected route53.change-batches-resume-after-change-lost-to-a-tier-downgrade-rejected route53.change-history-lists-each-weighted-set-of-one-name-as-its-own-entry route53.change-history-records-each-record-change-in-submission-order route53.change-history-records-match-list-resource-record-sets-form route53.change-history-window-before-retention-start-rejected route53.hosted-zone-creation-change-accepted-pending-and-recorded-empty route53.change-history-rejected-until-zone-moves-to-advanced-tier route53.change-batch-summary-names-the-submitting-request route53.change-batch-over-32000-value-characters-rejected route53.change-batch-upsert-value-characters-count-twice-over-the-limit-rejected route53.always-on-ns-guardrails-refuse-disable-and-keep-rejecting-malformed-ns route53.delegation-authority-guardrail-rejects-ns-to-route53-servers-not-hosting-the-subdomain route53.ns-occlusion-guardrail-rejects-a-record-below-a-delegation-but-admits-its-ds-and-glue route53.occlusion-guardrail-record-under-existing-delegation-rejected route53.occlusion-guardrail-rejects-records-at-or-under-an-existing-delegation route53.downgrade-to-standard-tier-rejected-while-an-advanced-only-guardrail-is-on route53.public-dns-fallback-status-follows-enable-and-disable-on-an-advanced-private-zone route53.failover-record-sent-at-api-version-2012-02-29-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route-53|CreateHostedZone|InvalidInput
Issue-Key: route-53|GetHostedZoneChangeBatch|FeatureNotEnabled
Issue-Key: route-53|ListHostedZoneChangeBatches|FeatureNotEnabled
Issue-Key: route53.change-history-lists-each-weighted-set-of-one-name-as-its-own-entry|run#9|AssertionError|assert tier == "ADVANCED", f"zone created at tier {tier!r}"
Issue-Key: route53.change-history-records-each-record-change-in-submission-order|run#11|AssertionError|assert zone["Config"].get("HostedZoneTier") == "ADVANCED", f"zone config {zone['Config']!r}"
Issue-Key: route53.change-history-window-before-retention-start-rejected|run#11|AssertionError|assert history.get("Status") == "ENABLED", f"ChangeHistory on an ADVANCED zone {history!r}"
Issue-Key: route53.change-history-rejected-until-zone-moves-to-advanced-tier|run#14|AssertionError|assert msg == _NOT_ENABLED, f"FeatureNotEnabled message {msg!r}"
Issue-Key: route53.change-batch-summary-names-the-submitting-request|run#13|KeyError|request_id = answer["ResponseMetadata"]["RequestId"]
Issue-Key: route53.change-batch-over-32000-value-characters-rejected|_refused#11|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: route53.change-batch-upsert-value-characters-count-twice-over-the-limit-rejected|_refused#14|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {answer!r}")
Issue-Key: route53.always-on-ns-guardrails-refuse-disable-and-keep-rejecting-malformed-ns|_refusal#16|AssertionError|raise AssertionError(f"Route 53 accepted a request it should refuse: {answer!r}")
Issue-Key: route53.delegation-authority-guardrail-rejects-ns-to-route53-servers-not-hosting-the-subdomain|_refused_with#8|AssertionError|raise AssertionError(f"Route 53 applied a change it should have refused: {reply!r}")
Issue-Key: route-53|ChangeResourceRecordSets|InvalidChangeBatch
Issue-Key: route53.occlusion-guardrail-rejects-records-at-or-under-an-existing-delegation|_refused#20|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {answer!r}")
Issue-Key: route53.downgrade-to-standard-tier-rejected-while-an-advanced-only-guardrail-is-on|_expect_refusal#20|AssertionError|raise AssertionError(f"expected a refusal, Route 53 answered {result!r}")
Issue-Key: route53.public-dns-fallback-status-follows-enable-and-disable-on-an-advanced-private-zone|_refusal_of#14|AssertionError|raise AssertionError(f"Route 53 accepted what it should refuse: {reply!r}")
Issue-Key: route-53|ChangeResourceRecordSets|NotImplemented
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# route53: 10 net-new causes — CreateHostedZone ignores HostedZoneTier=ADVANCED (so every guardrail/change-history scenario is refused), FeatureNotEnabled wording, missing request id, and five unenforced change guardrails/limits

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
Ten net-new root causes in service route53, all on the hosted-zone tier / change-history / change-guardrail surface. Each cause is numbered with its own failing check ids; all ten must be closed before submitting.

Cause 1 of 10: CreateHostedZone ignores HostedZoneConfig.HostedZoneTier, so an ADVANCED zone is created STANDARD and every tier-gated feature is then unavailable.
REOPENS 20261213T030807Z-route53-createhostedzone-ignores-request-changeguardrails-and-serves-a.md: its fix left the call refused.
AWS: Smithy: CreateHostedZone POST /2013-04-01/hostedzone, success 201, input {Name @required, CallerReference @required, HostedZoneConfig, EnablePublicDNSFallback, ChangeGuardrails @length min 1}. HostedZoneConfig.HostedZoneTier -> HostedZoneTier enum, documented "The tier of the hosted zone. The tier controls which features you get and which optional features you can turn on ... ADVANCED is a tier that includes Change History and offers more optional features ... If you don't specify a tier when you create a hosted zone, Route 53 uses STANDARD. Route 53 always returns this value." A CreateHostedZone that names HostedZoneTier=ADVANCED therefore returns 201 with Config.HostedZoneTier=ADVANCED, Features.ChangeHistory.Status=ENABLED with a RetentionStartsAt, and accepts a ChangeGuardrails list selecting ADVANCED-tier guardrails such as ALIAS_TARGET_CHECK.
Emulator: the request is either accepted and downgraded or refused outright. With ChangeGuardrails present the 201 becomes 400 InvalidInput "Feature ALIAS_TARGET_CHECK is not available for tier STANDARD" — the tier the caller asked for is not the tier the zone is created at. Without ChangeGuardrails the call returns 201 but GetHostedZone reports Config.HostedZoneTier='STANDARD' (checks report "zone created at tier 'STANDARD'" and "zone config {'Comment': 'record history', 'PrivateZone': False, 'HostedZoneTier': 'STANDARD'}") and Features.ChangeHistory reads {'Status': 'DISABLED'} on a zone created ADVANCED; every change-history read on that zone is then refused 403 FeatureNotEnabled "Change History is not turned on for hosted zone <id>: move the hosted zone to a tier that includes it".
Why: a client that creates an ADVANCED zone cannot use anything the tier pays for: GetHostedZoneChangeBatch, ListHostedZoneChangeBatches, ListResourceRecordSetChanges and every ADVANCED-only guardrail are permanently unavailable on a zone AWS would have created with them. 18 of this service's checks never get past zone creation.
Fix: the CreateHostedZone handler's state construction and the hosted-zone feature state it seeds — the requested HostedZoneTier must be stored on the zone, the tier-derived feature set (ChangeHistory, the guardrail set selectable at that tier) materialised from it, and the request's ChangeGuardrails validated against the stored tier rather than against a hard-wired STANDARD.
Traces: route53.alias-target-guardrail-deleting-a-pointed-to-record-rejected, route53.alias-target-guardrail-rejects-deleting-a-record-an-alias-still-names, route53.alias-target-guardrail-rejects-deleting-a-target-its-alias-still-points-to, route53.alias-target-guardrail-rejects-deleting-an-aliased-record, route53.change-batch-read-returns-every-change-as-the-zone-lists-it, route53.change-batch-read-through-another-zone-rejected, route53.change-batch-read-under-another-zone-rejected-with-no-such-change, route53.change-batch-read-with-the-change-prefix-matches-the-short-id-read, route53.change-batch-shows-lowercased-names-and-only-upserted-values, route53.change-batches-filtered-by-submitted-after-and-before, route53.change-batches-list-newest-first-without-sort-order, route53.change-batches-resume-after-another-zones-change-rejected, route53.change-batches-resume-after-change-lost-to-a-tier-downgrade-rejected, route53.change-history-lists-each-weighted-set-of-one-name-as-its-own-entry, route53.change-history-records-each-record-change-in-submission-order, route53.change-history-records-match-list-resource-record-sets-form, route53.change-history-window-before-retention-start-rejected, route53.hosted-zone-creation-change-accepted-pending-and-recorded-empty.

Cause 2 of 10: the FeatureNotEnabled message is emulator-authored instead of AWS's fixed sentence.
AWS: Smithy: FeatureNotEnabled is a client error with httpError 403 and one member, message. On a STANDARD zone, ListHostedZoneChangeBatches / ListResourceRecordSetChanges / GetHostedZoneChangeBatch are refused 403 FeatureNotEnabled with the fixed text "Change History is not enabled for the specified hosted zone." — the whole message is fixed text; it carries no zone id and no remediation clause.
Emulator: the same refusal carries "Change History is not turned on for hosted zone <zone id>: move the hosted zone to a tier that includes it" (recorded on a STANDARD zone whose refusal was otherwise correct). The fixed text diverges and a per-request value (the zone id) is interpolated where AWS interpolates nothing.
Why: clients and test suites match this message to distinguish "the feature is off" from other 403s; a different sentence is a different contract, and the extra zone id leaks state into a message AWS keeps constant.
Fix: the change-history read handlers' FeatureNotEnabled refusal construction (shared, since all three operations raise it).
Traces: route53.change-history-rejected-until-zone-moves-to-advanced-tier.

Cause 3 of 10: ChangeResourceRecordSets responses carry no request id, so ResponseMetadata.RequestId is absent.
AWS: every Route 53 response carries the x-amzn-RequestId header, which botocore surfaces as ResponseMetadata.RequestId; ChangeBatchSummary.RequestId is modelled as "The request ID of the call that submitted the change batch. CloudTrail records the same value in requestID", so the id the change response returns is the join key between a change batch, its history summary and its CloudTrail event.
Emulator: the ChangeResourceRecordSets 200 reply has no request id at all — reading answer["ResponseMetadata"]["RequestId"] raises KeyError: 'RequestId'. (The value itself is per-run; its presence is not.)
Why: a caller cannot correlate a change with its audit record or quote a request id in a support path, and any SDK retry/logging layer that records the request id of a mutating call records nothing.
Fix: the service's response envelope — the request id header must be emitted on every Route 53 response, and the same id recorded on the change batch for ChangeBatchSummary.RequestId.
Traces: route53.change-batch-summary-names-the-submitting-request.

Cause 4 of 10: the 32,000 value-character cap on a change batch is not enforced, in either its CREATE or its double-counted UPSERT form.
AWS: documented Route 53 limit (DNSLimitations): the sum of the Value element characters in one ChangeResourceRecordSets batch is capped at 32,000, and an UPSERT counts each character twice (once for the delete, once for the create). 32,000 created or 16,000 upserted apply; 32,001 created or 16,001 upserted are refused 400 InvalidChangeBatch, and nothing in the batch is written.
Emulator: both over-limit batches are accepted with 200 and a PENDING ChangeInfo ("the request was expected to be refused but was accepted: {... 'ChangeInfo': {'Id': '/change/...', 'Status': 'PENDING'}}").
Why: a client that relies on the service to bound batch size writes a zone state real Route 53 would never hold, and the refusal path it tests against never fires.
Fix: the ChangeResourceRecordSets validation stage — the per-batch value-character accounting, with UPSERT weighted twice.
Traces: route53.change-batch-over-32000-value-characters-rejected, route53.change-batch-upsert-value-characters-count-twice-over-the-limit-rejected.

Cause 5 of 10: the always-on guardrails NS_FORMAT_CHECK and NS_DELEGATION_AUTHORITY_CHECK can be turned off.
AWS: Smithy: UpdateHostedZoneFeatures POST /2013-04-01/hostedzone/{HostedZoneId}/features, errors {InvalidInput 400, LimitsExceeded 400, NoSuchHostedZone 404, PriorRequestNotComplete 400}. Per the change-guardrails documentation NS_FORMAT_CHECK and NS_DELEGATION_AUTHORITY_CHECK are always on: a request that sets either to DISABLED is refused whole with InvalidInput, every guardrail is left as it was, and a malformed NS value is still refused afterwards.
Emulator: UpdateHostedZoneFeatures with {"Name": "NS_FORMAT_CHECK", "Status": "DISABLED"} answers 200 with an empty body ("Route 53 accepted a request it should refuse").
Why: a caller is told a safety check it cannot in fact disable is now off, and tooling that reads the guardrail posture back believes an unprotected zone where AWS keeps the protection armed.
Fix: UpdateHostedZoneFeatures' validation of the ChangeGuardrails list — the two always-on names must be rejected before any state change.
Traces: route53.always-on-ns-guardrails-refuse-disable-and-keep-rejecting-malformed-ns.

Cause 6 of 10: NS_DELEGATION_AUTHORITY_CHECK does not refuse an NS record naming Route 53 name servers that host no zone for that subdomain.
AWS: per the change-guardrails documentation, a public zone refuses an NS record whose values are Route 53 name servers that host no hosted zone for the delegated name (400 InvalidChangeBatch, nothing written), while the same servers are accepted at the subdomain whose zone they do host.
Emulator: the unauthorised delegation is applied — 200 with a PENDING ChangeInfo ("Route 53 applied a change it should have refused").
Why: the guardrail exists to stop a delegation that would resolve nowhere; a client creating a lame delegation gets no error and discovers it only as an outage.
Fix: the ChangeResourceRecordSets guardrail stage — the NS delegation-authority predicate, which must consult the zones the named Route 53 name servers actually serve.
Traces: route53.delegation-authority-guardrail-rejects-ns-to-route53-servers-not-hosting-the-subdomain.

Cause 7 of 10: the NS_OCCLUSION_CHECK predicate covers the wrong set of names — it refuses glue and DS records AWS admits, and admits records at the delegated name AWS refuses.
AWS: per the change-guardrails documentation, with NS_OCCLUSION_CHECK on, a record strictly below a delegated subdomain is refused 400 InvalidChangeBatch, but the DS record at the delegated name and a glue A record for one of the delegation's OWN name servers are accepted; a record at or under the delegated name that is neither is refused and the batch applies nothing.
Emulator: the glue A record for the delegation's own name server is refused — InvalidChangeBatch "[RRSet with DNS name ns1.lab.<apex>, type A. NS_OCCLUSION_CHECK: The A record 'ns1.lab.<apex>' cannot be created because it would be occluded by the NS delegation at 'lab.<apex>'. ...]" — while a batch that AWS refuses at/under the delegation is accepted with 200 and a PENDING ChangeInfo.
Why: the exception that makes delegation possible at all (glue for in-bailiwick name servers, plus DS for a signed child) is blocked, so a legitimate delegation cannot be published; at the same time the records the guardrail exists to block get written.
Fix: the ChangeResourceRecordSets guardrail stage — the occlusion predicate's name comparison and its glue/DS exemptions.
Traces: route53.ns-occlusion-guardrail-rejects-a-record-below-a-delegation-but-admits-its-ds-and-glue, route53.occlusion-guardrail-record-under-existing-delegation-rejected, route53.occlusion-guardrail-rejects-records-at-or-under-an-existing-delegation.

Cause 8 of 10: UpdateHostedZoneTier moves a zone back to STANDARD while an ADVANCED-only guardrail is still enabled.
AWS: Smithy: UpdateHostedZoneTier POST /2013-04-01/hostedzone/{HostedZoneId}/tier, errors {InvalidInput 400, NoSuchHostedZone 404, PriorRequestNotComplete 400}; the tier documentation states the tier decides which guardrails a zone can have. With ACTIVE_DELEGATION_CHECK enabled, the move to STANDARD is refused with InvalidInput naming the guardrail that is still enabled and telling the caller to disable it before changing the tier, and the zone is unchanged; once the guardrail is off the move succeeds and the always-on guardrails stay on.
Emulator: the move is accepted — 200 with an empty body ("expected a refusal, Route 53 answered {... 'HTTPStatusCode': 200 ...}").
Why: the zone silently ends up on a tier that cannot support a guardrail it still reports, so the posture a client reads back is unachievable and the downgrade path is untested.
Fix: UpdateHostedZoneTier's validation — the downgrade must be gated on the zone's currently enabled, tier-restricted guardrails.
Traces: route53.downgrade-to-standard-tier-rejected-while-an-advanced-only-guardrail-is-on.

Cause 9 of 10: UpdateHostedZoneFeatures accepts EnablePublicDNSFallback on a zone that is not on a tier offering it.
AWS: Smithy: UpdateHostedZoneFeatures input carries EnablePublicDNSFallback; HostedZoneFeatures.PublicDNSFallbackStatus enumerates ENABLED/DISABLED/ENABLING/DISABLING. A private zone reports PublicDNSFallbackStatus DISABLED, refuses the enable while it is on STANDARD (InvalidInput), reaches ENABLED only once the zone is ADVANCED, blocks the move back to STANDARD while fallback is on, and returns to DISABLED when disabled.
Emulator: UpdateHostedZoneFeatures(EnablePublicDNSFallback=True) on the STANDARD private zone answers 200 with an empty body ("Route 53 accepted what it should refuse").
Why: a caller is told private-zone public DNS fallback is enabled on a zone where AWS would not enable it, so resolution behaviour the client plans for never materialises and the tier gate it tests is absent.
Fix: UpdateHostedZoneFeatures' validation of EnablePublicDNSFallback against the zone's stored tier (shares the tier state of cause 1).
Traces: route53.public-dns-fallback-status-follows-enable-and-disable-on-an-advanced-private-zone.

Cause 10 of 10: ChangeResourceRecordSets sent at the older API version 2012-02-29 is not served at all.
AWS: ChangeResourceRecordSets is reachable at the earlier API version path POST /2012-02-29/hostedzone/{Id}/rrset/. At that version a change batch cannot create a failover record — it is refused with Route 53's InvalidChangeBatch for the unsupported routing type — while a plain record sent at the same version is applied.
Emulator: any request on that path answers NotImplemented: "operation POST /2012-02-29/hostedzone/<zone>/rrset/ is not implemented in this emulator", so neither the refusal nor the accepted plain record happens.
Why: a client pinned to the older API version (old SDKs and hand-rolled signers still send it) gets a non-AWS error class for every record change, and the version-specific refusal of failover records cannot be observed.
Fix: the service's request routing for the 2012-02-29 path prefix, plus the version-conditioned routing-policy validation in the ChangeResourceRecordSets handler.
Traces: route53.failover-record-sent-at-api-version-2012-02-29-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 242/352 passed, 80 mismatched, 30 errored, bootstrap_signal=false. Service route53: 203/256 (79%), 53 failing checks, of which 4 are OWNED by open issues and 49 are net-new; the 30 checks above are clustered into the ten causes.

Cause 1 — observed two ways:
- CreateHostedZone(..., HostedZoneConfig={'HostedZoneTier': 'ADVANCED'}, ChangeGuardrails=[{'Name': 'ALIAS_TARGET_CHECK', 'Status': 'ENABLED'}]) -> botocore.errorfactory.InvalidInput: An error occurred (InvalidInput) when calling the CreateHostedZone operation: Feature ALIAS_TARGET_CHECK is not available for tier STANDARD (all four alias-target-guardrail checks die on the create).
- CreateHostedZone(..., HostedZoneConfig={'Comment': 'record history', 'HostedZoneTier': 'ADVANCED'}) -> 201, then GetHostedZone reports "zone config {'Comment': 'record history', 'PrivateZone': False, 'HostedZoneTier': 'STANDARD'}" and "ChangeHistory on an ADVANCED zone {'Status': 'DISABLED'}"; the 14 change-history checks then fail with FeatureNotEnabled, e.g. "An error occurred (FeatureNotEnabled) when calling the GetHostedZoneChangeBatch operation: Change History is not turned on for hosted zone ZOFP1LG4SDGX5V0: move the hosted zone to a tier that includes it".
Cause 2 — expected message "Change History is not enabled for the specified hosted zone.", got 'Change History is not turned on for hosted zone Z9VID64UL6ZUO1D: move the hosted zone to a tier that includes it' (403 FeatureNotEnabled, correct class and status).
Cause 3 — `request_id = answer["ResponseMetadata"]["RequestId"]` on the ChangeResourceRecordSets reply raises KeyError: 'RequestId'.
Cause 4 — "the request was expected to be refused but was accepted: {'ResponseMetadata': {'HTTPStatusCode': 200 ...}, 'ChangeInfo': {'Id': '/change/CEUYKN2KNUNA2NX', 'Status': 'PENDING' ...}}" for the 32,001-character CREATE and "the request was expected to be refused but succeeded: {... 'Status': 'PENDING' ...}" for the 16,001-character UPSERT.
Cause 5 — UpdateHostedZoneFeatures disabling NS_FORMAT_CHECK: "Route 53 accepted a request it should refuse: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '123'...}}}".
Cause 6 — "Route 53 applied a change it should have refused: {... 'ChangeInfo': {'Id': '/change/CFEZF1ZJJQVFIE0', 'Status': 'PENDING' ...}}".
Cause 7 — refusal where acceptance is due: "An error occurred (InvalidChangeBatch) when calling the ChangeResourceRecordSets operation: [RRSet with DNS name ns1.lab.<apex>., type A. NS_OCCLUSION_CHECK: The A record 'ns1.lab.<apex>.' cannot be created because it would be occluded by the NS delegation at 'lab.<apex>.'. Records below an NS delegation are served by the delegated nameservers, not this hosted zone. ...]"; acceptance where refusal is due: "the request was expected to be refused but succeeded: {... 'Status': 'PENDING' ...}".
Cause 8 — "expected a refusal, Route 53 answered {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-length': '115'...}}}".
Cause 9 — "Route 53 accepted what it should refuse: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-length': '123'...}}}".
Cause 10 — "botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ChangeResourceRecordSets operation: operation POST /2012-02-29/hostedzone/Z30SAYGJ2R29UCC/rrset/ is not implemented in this emulator".

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateHostedZone POST /2013-04-01/hostedzone code 201, input ChangeGuardrails @length min 1, HostedZoneConfig{Comment, PrivateZone, HostedZoneTier}; HostedZoneTier doc "ADVANCED is a tier that includes Change History and offers more optional features ... Route 53 always returns this value"; HostedZoneFeatures{AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails}; FeatureNotEnabled client error httpError 403 with a single message member; UpdateHostedZoneFeatures POST /hostedzone/{HostedZoneId}/features errors {InvalidInput, LimitsExceeded, NoSuchHostedZone, PriorRequestNotComplete}; UpdateHostedZoneTier POST /hostedzone/{HostedZoneId}/tier errors {InvalidInput, NoSuchHostedZone, PriorRequestNotComplete}; GetHostedZoneChangeBatch errors {FeatureNotEnabled 403, InvalidInput, NoSuchChange 404, NoSuchHostedZone 404}; ChangeBatchSummary.RequestId doc "The request ID of the call that submitted the change batch. CloudTrail records the same value in requestID".

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite) and look under '### route53'.
3. Cause 1: CreateHostedZone with HostedZoneConfig={'HostedZoneTier':'ADVANCED'} and ChangeGuardrails=[{'Name':'ALIAS_TARGET_CHECK','Status':'ENABLED'}] — expect 201 with Config.HostedZoneTier=ADVANCED and that guardrail ENABLED; the emulator answers 400 InvalidInput. Repeat without ChangeGuardrails and GetHostedZone: Config.HostedZoneTier comes back STANDARD and Features.ChangeHistory.Status DISABLED, after which GetHostedZoneChangeBatch/ListHostedZoneChangeBatches/ListResourceRecordSetChanges are 403 FeatureNotEnabled.
4. Cause 2: on a STANDARD zone call ListHostedZoneChangeBatches and compare the FeatureNotEnabled message with "Change History is not enabled for the specified hosted zone."
5. Cause 3: ChangeResourceRecordSets on any zone and read ResponseMetadata.RequestId from the reply.
6. Cause 4: submit a CREATE batch whose Value characters total 32,001, and an UPSERT batch totalling 16,001; both must be 400 InvalidChangeBatch with nothing written.
7. Cause 5: UpdateHostedZoneFeatures(ChangeGuardrails=[{'Name':'NS_FORMAT_CHECK','Status':'DISABLED'}]) must be refused InvalidInput.
8. Cause 6: CREATE an NS record naming Route 53 name servers that host no zone for that subdomain; must be InvalidChangeBatch.
9. Cause 7: with NS_OCCLUSION_CHECK on, CREATE (a) a glue A record for one of the delegation's own name servers and the DS record at the delegated name — both must be accepted — and (b) an unrelated record at/under the delegated name — must be InvalidChangeBatch with nothing applied.
10. Cause 8: with ACTIVE_DELEGATION_CHECK enabled, UpdateHostedZoneTier(HostedZoneTier='STANDARD') must be refused InvalidInput and change nothing.
11. Cause 9: on a STANDARD private zone, UpdateHostedZoneFeatures(EnablePublicDNSFallback=True) must be refused InvalidInput.
12. Cause 10: POST a change batch to /2012-02-29/hostedzone/{Id}/rrset/ — a plain record must apply, a failover record must be refused InvalidChangeBatch; the emulator answers NotImplemented to both.
