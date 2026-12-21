Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-cfode-distribution-lookup-identifier-mistakes
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-cfode-distribution-lookup-identifier-mistakes cloudfront-icc-distribution-identifier-mistakes cloudfront-traffic-policy-weight-to-header-round-trip
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|GetDistributionConfig|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|GetDistributionConfig|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|CreateInvalidation|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|CreateInvalidation|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|CopyDistribution|2xx->2xx|$.Distribution.DomainName
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 7b9878f34d76babd97c9dd8ed09fa796f1eee492

# CloudFront malformed resource-id paths answer InvalidAction with no message, and CopyDistribution publishes a host:port DomainName

> _Note: this issue was identified against the code base at commit `7b9878f34d76babd97c9dd8ed09fa796f1eee492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistributionConfig

## Description
Three causes in the CloudFront emulator, filed as one bundle for one service. Causes 1 and 2 share a single fault: a request whose distribution-id PATH LABEL is not in CloudFront's distribution-id form is not dispatched to the operation's handler at all, so instead of the operation's modeled NoSuchDistribution error it falls into a generic unknown-action fallback that emits Error.Code 'InvalidAction' and NO Error.Message. Cause 3 is the distribution DomainName form on the copy route.

Cause 1 of 3: GetDistributionConfig with a malformed Id answers InvalidAction instead of NoSuchDistribution.
AWS: 404 with an ErrorResponse whose Error.Code is 'NoSuchDistribution' (Smithy: GetDistributionConfig errors include NoSuchDistribution, errorKind client, httpError 404, doc 'The specified distribution does not exist.'; input member Id is @required and httpLabel-bound; http {method GET, uri /2020-05-31/distribution/{Id}/config}) and whose Error.Message is the fixed sentence 'Id format is invalid' (recorded behavior: AWS classifies an unparseable distribution id under the operation's not-found error rather than a routing/action error, and words the message after the INPUT MEMBER that carried it). The message has no variable parts here: the fixed text is the whole sentence and the member name 'Id' is taken from the operation's input member bound to the path label, not from the request's value.
Emulator: answers 404 but with $.ErrorResponse.Error.Code = 'InvalidAction' and $.ErrorResponse.Error.Message absent entirely (replay detail: Code value_mismatch expected 'NoSuchDistribution' got 'InvalidAction'; Message missing, expected 'Id format is invalid', got None).
Why: an SDK unmarshals the error by its Code, so a client that catches NoSuchDistribution (the documented, modeled error for a distribution that cannot be resolved) sees an unmodeled InvalidAction instead and either throws a generic/unknown service exception or treats the call as a protocol/signing fault; with no Message at all there is nothing for a log or an operator to read either. Code that branches 'does this distribution exist?' therefore cannot distinguish a bad id from a broken client.
Fix: the request-routing/path-label layer for the distribution resource plus GetDistributionConfig's handler validation — an id that fails the id-format check must be rejected INSIDE the operation as NoSuchDistribution with the 'Id format is invalid' message, not short-circuited to the unknown-action fallback.
Traces: cloudfront-cfode-distribution-lookup-identifier-mistakes#task#4.

Cause 2 of 3: CreateInvalidation with a malformed DistributionId does the same, and must word the message after ITS label.
AWS: 404 ErrorResponse with Error.Code 'NoSuchDistribution' (Smithy: CreateInvalidation errors include NoSuchDistribution, httpError 404; input member DistributionId is @required and httpLabel-bound; http {method POST, uri /2020-05-31/distribution/{DistributionId}/invalidation, code 201}) and Error.Message 'DistributionId format is invalid'. Note the message is NOT a constant shared with cause 1: its fixed text is '<member> format is invalid' and the variable part is the name of the operation's own path-label input member — 'Id' for GetDistributionConfig, 'DistributionId' for CreateInvalidation. Nothing in it comes from the request's value.
Emulator: 404 with Error.Code 'InvalidAction' and no Error.Message (replay detail: Code value_mismatch expected 'NoSuchDistribution' got 'InvalidAction'; Message missing, expected 'DistributionId format is invalid', got None).
Why: as cause 1, and additionally the invalidation workflow is where clients most often feed a user-supplied id — they get an error they cannot map to 'bad distribution' and cannot surface a useful message from. This cause is listed separately because fixing only the GetDistributionConfig path, or hard-coding one message string for both, still leaves this step wrong: the member name in the sentence differs.
Fix: the same path-label/dispatch layer plus CreateInvalidation's handler validation, deriving the member name in the message from the operation's own httpLabel member.
Traces: cloudfront-icc-distribution-identifier-mistakes#task#2.

Cause 3 of 3: CopyDistribution publishes a host:port URL where AWS publishes a CloudFront domain name.
AWS: 201 whose Distribution.DomainName is the new distribution's CloudFront DNS domain name, of the documented form '<distribution id>.cloudfront.net' (Smithy: CopyDistribution output member Distribution is the httpPayload, http {method POST, uri /2020-05-31/distribution/{PrimaryDistributionId}/copy, code 201}; Distribution.DomainName is required, "The distribution's CloudFront domain name. For example: d111111abcdef8.cloudfront.net"). The fixture asserts that FORM, not a literal string (expected is recorded as '<shaped-not-asserted>').
Emulator: returns '<ip>:<port>/_aws/cloudfront/<distribution id>' in DomainName — an IP literal with a port and a URL PATH appended, which is not a DNS name at all: it has no domain-label structure, it embeds a port and a path inside a domain-name member, and the authority is not even the port the emulator's data listener answers on.
Why: DomainName is what a client puts in a Host header, a CNAME or Route53 alias target, or a TLS SNI name, and what a client validates against the *.cloudfront.net form; none of those accepts an address:port/path triple, so copy-then-address-the-copied-distribution breaks outright and strict clients reject the response payload.
Fix: the shared distribution domain-name derivation in cloudfront state plus CopyDistribution's response construction — mint an '<id>.cloudfront.net'-form name (and serve it), as the copy route currently bypasses whatever the create routes use. The open issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md records this same fault for CreateDistribution, CreateDistributionWithTags and GetDistribution and carries their replay keys, but it does NOT carry CopyDistribution's, so this cluster is unowned and does not close with it; a fix should cover the copy route too.
Traces: cloudfront-traffic-policy-weight-to-header-round-trip#setup#3.

The hosts, ports, generated distribution ids and request ids quoted below are per-run values and are not requirements; the requirements are the status, the error Code, the message template, and the DNS form of DomainName.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200; 1829 steps, 1721 passed, score 94.1%). Three mismatch clusters with EMPTY owned_by and EMPTY stub_path:

1. GetDistributionConfig 404->404, fixture cloudfront-cfode-distribution-lookup-identifier-mistakes step task#4. Expected $.ErrorResponse.Error.Code 'NoSuchDistribution', got 'InvalidAction'. Expected $.ErrorResponse.Error.Message 'Id format is invalid', got None (member absent). divergence_key service=cloudfront|GetDistributionConfig|status=404->404|keys=$.ErrorResponse.Error.Code,$.ErrorResponse.Error.Message.

2. CreateInvalidation 404->404, fixture cloudfront-icc-distribution-identifier-mistakes step task#2. Expected $.ErrorResponse.Error.Code 'NoSuchDistribution', got 'InvalidAction'. Expected $.ErrorResponse.Error.Message 'DistributionId format is invalid', got None. divergence_key service=cloudfront|CreateInvalidation|status=404->404|keys=$.ErrorResponse.Error.Code,$.ErrorResponse.Error.Message. The two expected messages differ only in the member name, which is why they are two causes and not one string.

3. CopyDistribution 201->201, fixture cloudfront-traffic-policy-weight-to-header-round-trip step setup#3. $.Distribution.DomainName value_mismatch: expected '<shaped-not-asserted>' (the shape IS the assertion), got '127.0.0.1:36813/_aws/cloudfront/EJZ50Z92T9DP30'. divergence_key service=cloudfront|CopyDistribution|status=201->201|keys=$.Distribution.DomainName.

Status codes are already correct in all three clusters (404/404 and 201/201); what diverges is the error Code, the presence/wording of the error Message, and the form of a required domain-name member.

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout, then replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1 — fixture cloudfront-cfode-distribution-lookup-identifier-mistakes, step task#4: GET /2020-05-31/distribution/<malformed id>/config. Observe 404 with ErrorResponse.Error.Code 'InvalidAction' and no Error.Message; AWS returns Code 'NoSuchDistribution' with Message 'Id format is invalid'.
3. Cause 2 — fixture cloudfront-icc-distribution-identifier-mistakes, step task#2: POST /2020-05-31/distribution/<malformed id>/invalidation with an InvalidationBatch body. Observe the same 404 'InvalidAction' with no Message; AWS returns 'NoSuchDistribution' with Message 'DistributionId format is invalid' (member name taken from that operation's path label).
4. Cause 3 — fixture cloudfront-traffic-policy-weight-to-header-round-trip, step setup#3: POST /2020-05-31/distribution/{PrimaryDistributionId}/copy and read Distribution.DomainName in the 201 payload. It is '<ip>:<port>/_aws/cloudfront/<id>' rather than an '<id>.cloudfront.net'-form DNS name; compare the value's FORM, not the recorded string.

## Resolution

All three causes answer correctly in this checkout — the tree drifted past the commit this
issue was filed against — so what this change adds is the COVERAGE the rule was missing on
the half of the family nobody had driven, plus the evidence for each cause.

- Causes 1 and 2 FIXED. A request whose distribution-identifier path label is written outside
  the alphabet CloudFront writes an entity identifier in reaches the operation the route binds
  and is answered by that operation's own modelled not-found class, under the sentence naming
  the MODEL's own label member (`state::unresolved_distribution_id`, whose `member` argument
  each handler passes from its own `@httpLabel`: `Id`, `DistributionId`,
  `PrimaryDistributionId`). Replay reports both GetDistributionConfig keys `fixed` and both
  CreateInvalidation keys no longer failing on the refusal.
- Cause 3 FIXED. `CopyDistribution` mints the copy through the one create path every other
  distribution create uses (`store::create_distribution` over `opened_edge_endpoint`), so the
  copy publishes the same kind of `DomainName` value every create and read of a distribution
  publishes rather than a URI with a path in it; replay reports the key `fixed` and
  `tests/all/assigned_cloudfront_domain_name_form.rs` already drives the copy route beside the
  two other mints.
- New coverage: `tests/all/distribution_identifier_on_the_mutating_routes.rs` drives both of
  the crate's identifier tables through every MUTATING route addressed by a distribution
  identifier (`UpdateDistribution`, `CopyDistribution`,
  `UpdateDistributionWithStagingConfig`, `CreateMonitoringSubscription`,
  `DeleteMonitoringSubscription`) and asserts the status, the code, the member-named sentence,
  that nothing of the submitted value is echoed back, and that each refusal leaves the store
  untouched. The reading routes were already pinned by
  `distribution_identifier_reads_its_alphabet` / `_reads_no_form`; these five bind three
  DIFFERENT label members, which is the half of cause 2's rule one hard-coded sentence cannot
  serve.
- Residual on cause 2's unit, DECLINED: the fixture's later `CreateInvalidation` 201 step
  still differs at `$headers.location`, a cause this issue does not carry (it is
  `cloudfront|CreateInvalidation|2xx->2xx|$headers.location`). The only difference left in
  that header is the minted invalidation id and the announced authority, both per-run,
  server-generated values of the right form — the same residual the resolved
  20261212T164641Z-cloudfront-location-headers-name-an-identifier-that-identifies.md and
  20261119T145348Z-cloudfront-location-uris-on-create-do-not-identify.md already declined,
  with the header built from the id the create stored and reports as `Invalidation$Id`.
