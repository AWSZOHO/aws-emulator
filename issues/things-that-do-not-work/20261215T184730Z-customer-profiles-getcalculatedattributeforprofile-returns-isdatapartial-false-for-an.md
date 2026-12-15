Issue-Source: trace-sweep-divergence
Issue-Trace: calculated-attributes-for-a-profile-without-objects
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: calculated-attributes-for-a-profile-without-objects
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|GetCalculatedAttributeForProfile|2xx->2xx|$.IsDataPartial
Issue-Key: customer-profiles|GetCalculatedAttributeForProfile|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: d4d34e9f8564a31696f0ae20c8228b3cea17c269

# customer-profiles GetCalculatedAttributeForProfile returns IsDataPartial false for an objectless profile and rewords ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `d4d34e9f8564a31696f0ae20c8228b3cea17c269`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCalculatedAttributeForProfile

## Description
GetCalculatedAttributeForProfile diverges from AWS in two independent ways on the same read path: the partial-data flag it computes for a profile that has no contributing profile objects, and the message it words into ResourceNotFoundException when the profile id does not exist. There are 2 causes in this issue and BOTH must be closed.

Cause 1 of 2: IsDataPartial is reported as 'false' when the profile has no contributing objects.
  AWS: Smithy: GetCalculatedAttributeForProfile (GET /domains/{DomainName}/profile/{ProfileId}/calculated-attributes/{CalculatedAttributeName}, success 200), output member IsDataPartial targets string1To255 (@length 1..255) and is documented "Indicates whether the calculated attribute's value is based on partial data. If data is partial, it is set to true." The recording asks for a calculated attribute on a profile for which no profile objects of the attribute's object type have been ingested, so the attribute's value cannot be backed by the full configured time range and AWS returns the string "true".
  Emulator: HTTP 200 with $.IsDataPartial = "false" ($.IsDataPartial: value_mismatch, expected 'true', got 'false'). The emulator appears to hardcode/derive the flag as not-partial regardless of whether any objects underpin the attribute.
  Why: a client uses IsDataPartial to decide whether a calculated attribute may be trusted or must be recomputed/backfilled; being told "false" when the value rests on no data at all makes the client treat an empty/zero aggregate as a complete, authoritative answer and skip the backfill or the warning it would otherwise surface.
  Fix: the GetCalculatedAttributeForProfile handler's calculated-attribute evaluation — IsDataPartial must be derived from whether the profile's contributing objects cover the definition's configured range (true when there are no contributing objects, i.e. when the value is not backed by complete data), not emitted as a constant.
  Traces: calculated-attributes-for-a-profile-without-objects#task#5.

Cause 2 of 2: ResourceNotFoundException for an unknown profile id carries the wrong message text.
  AWS: Smithy: GetCalculatedAttributeForProfile errors include ResourceNotFoundException (client, httpError 404); ProfileId is an @required httpLabel matching ^[a-f0-9]{32}$. For a syntactically valid but nonexistent profile id, the recorded response is HTTP 404 with Message "Profile <ProfileId> is not found" — fixed text "Profile " ... " is not found" with the single variable part being the ProfileId taken verbatim from the request URI. Recorded behavior only for the exact wording (the model does not document the message).
  Emulator: HTTP 404 (status itself correct) with $.Message = "Profile with profileId <ProfileId> is not found in the domain" — it inserts the literal "with profileId" before the id and appends " in the domain", so neither the prefix nor the suffix matches AWS's fixed text.
  Why: the error message is part of the contract. Clients, test assertions and log scrapers that match on AWS's "Profile ... is not found" string do not match this text, so a genuine missing-profile condition is misclassified or reported as an unrecognized server error even though the status and error code are right.
  Fix: the ResourceNotFoundException construction in the GetCalculatedAttributeForProfile handler (profile lookup) — emit AWS's fixed text with the request's ProfileId interpolated, not the emulator's own phrasing.
  Traces: calculated-attributes-for-a-profile-without-objects#task#7.

Neither cause is covered by an existing open issue: the open customer-profiles issues in this area (20261214T081930Z-customer-profiles-listcalculatedattributedefinitions-serves-an-incomplete-catalog-of.md, 20261209T104327Z-customer-profiles-responses-omit-modeled-output-members-aws.md, 20261209T104327Z-customer-profiles-accepts-invalid-and-absent-resources-instead.md) own the ListCalculatedAttributeDefinitions catalog, omitted output members, and absent-resource acceptance respectively; these two steps are reported with no owner.

## Evidence
Cause 1 — fixture calculated-attributes-for-a-profile-without-objects, step task#5, GetCalculatedAttributeForProfile:
  expected: HTTP 200, $.IsDataPartial = "true"
  actual:   HTTP 200, $.IsDataPartial = "false"
  replay detail: "$.IsDataPartial: value_mismatch (expected 'true', got 'false')"

Cause 2 — fixture calculated-attributes-for-a-profile-without-objects, step task#7, GetCalculatedAttributeForProfile:
  expected: HTTP 404, x-amzn-errortype ResourceNotFoundException, $.Message = "Profile <ProfileId> is not found"
  actual:   HTTP 404, x-amzn-errortype ResourceNotFoundException, $.Message = "Profile with profileId <ProfileId> is not found in the domain"
  replay detail: "$.Message: value_mismatch (expected 'Profile 0123456789abcdef0123456789abcdef is not found', got 'Profile with profileId 0123456789abcdef0123456789abcdef is not found in the domain')"
  (the 32-hex id is the request's ProfileId, a per-run value filling the template; only the fixed text around it is the requirement)

## Steps to Reproduce
1. Replay fixture calculated-attributes-for-a-profile-without-objects against the emulator (replay_wire_corpus).
2. Cause 1, step task#5: create a domain, create a calculated attribute definition, create a profile, and ingest NO profile objects of the definition's object type; then GET /domains/{DomainName}/profile/{ProfileId}/calculated-attributes/{CalculatedAttributeName}. Observe the 200 body reports IsDataPartial "false" where AWS reports "true".
3. Cause 2, step task#7: GET the same calculated-attributes path with a well-formed but nonexistent ProfileId (32 lowercase hex chars). Observe HTTP 404 ResourceNotFoundException whose Message reads "Profile with profileId <id> is not found in the domain" instead of AWS's "Profile <id> is not found".
