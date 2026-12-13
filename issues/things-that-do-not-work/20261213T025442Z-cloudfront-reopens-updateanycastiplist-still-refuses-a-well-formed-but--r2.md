Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected|run#7|AssertionError|assert c_malformed_body == "EntityNotFound", c_malformed_body
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 7f976a4c400caa82c329faef66863aa4925a3445

# REOPENS: UpdateAnycastIpList still refuses a well-formed-but-absent Anycast-IP-list Id — now 400 InvalidIfMatchVersion instead of 404 EntityNotFound

> _Note: this issue was identified against the code base at commit `7f976a4c400caa82c329faef66863aa4925a3445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAnycastIpList

## Description
REOPENS 20261125T213329Z-cloudfront-reopens-updateanycastiplist-still-refuses-a-well-formed-but.md: its fix left the call refused.

That issue (itself a reopen of 20261114T135924Z-cloudfront-2-net-new-causes-a-response-headers.md) claimed that an Anycast-IP-list Id written in the alphabet CloudFront mints an entity identifier in would reach the store lookup and be answered 404 EntityNotFound BEFORE the If-Match precondition and before IpamCidrConfigs/IpAddressType are read. The pre-lookup id-format gate it named no longer fires (the refusal is no longer InvalidArgument "Id format is invalid"), but the call is still REFUSED on the same input: the If-Match precondition is now evaluated ahead of target resolution, so the modelled EntityNotFound branch of this operation is still unreachable for a never-issued Id. This is one cause (Cause 1 of 1).

Cause 1 of 1: UpdateAnycastIpList validates the If-Match header before resolving its target, so a never-issued Id is refused 400 InvalidIfMatchVersion instead of 404 EntityNotFound.
Failing check: cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected

AWS:      Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json): UpdateAnycastIpList = PUT /2020-05-31/anycast-ip-list/{Id}, success 200; Id is a plain `string` @httpLabel @required with NO @pattern and NO @length; IfMatch is a `string` @httpHeader("If-Match") @required; IpAddressType is the IpAddressType enum and IpamCidrConfigs an IpamCidrConfigList. Modelled errors: AccessDenied (client, 403), EntityNotFound (client, 404, doc "The entity was not found."), InvalidArgument (client, 400), InvalidIfMatchVersion (client, 400, doc "The If-Match version is missing or not valid."), PreconditionFailed (client, 412), UnsupportedOperation (client, 400). Because Id carries no constraint, neither its width, alphabet nor namespace label is something the service may refuse a value on: an identifier that is merely unknown IS the absent list. Recorded behavior: UpdateAnycastIpList resolves its TARGET first — an Id that was never issued is refused with error code EntityNotFound, HTTP 404, whatever the If-Match token is and whatever the body carries (an IpamCidrConfigs entry with an unparseable Cidr, or a well-formed IpAddressType). The requirement is the status and code plus that ordering; the message is AWS's fixed not-found sentence for this resource kind (whole sentence fixed text, taking no value from the request), which this emulator already owns as crate::state::anycast_ip_list_not_found().
Emulator: the same call is refused with error code InvalidIfMatchVersion, HTTP 400 — i.e. the If-Match precondition is judged against a resource the emulator has not looked up yet, and the refusal reports a header fault for a request whose only fault is that the resource does not exist. The Id and IfMatch values in the check are its probe values filling the template; the divergence is the class of refusal, not those literals.
Why:      a client still cannot distinguish "this Anycast static IP list does not exist" (404 — reconcile: recreate it, stop polling) from "your version token is unusable" (400 — re-read the ETag and retry, or report a programming error). Against the emulator an ordinary id drift is now reported as an If-Match fault, so a caller re-reads an ETag for a resource that is gone and loops or gives up, and a generated SDK's typed EntityNotFound handling for this operation remains dead code. The previous fix changed only WHICH wrong code is returned, so any automation keyed on the modelled 404 is still broken.
Fix:      the ordering in UpdateAnycastIpList's handler/validation (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/ops/update_anycast_ip_list.rs): resolve the Id against the store FIRST and answer 404 EntityNotFound with this resource's fixed not-found sentence; only for a list that exists may the If-Match token be judged (InvalidIfMatchVersion for a token the list never held, PreconditionFailed for a held-but-superseded one) and the body read. The read path (src/ops/get_anycast_ip_list.rs) must agree about that ordering, as the earlier issue already noted.
Traces:   cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 682/722 passed (94.5%); 36 mismatched, 4 errored, 0 skipped, 0 unloadable in the summary; bootstrap_signal false. Under '### cloudfront': 462/482 (96%), 20 failed — 18 of those carry an OWNED-by marker, none carries ALREADY FILED; this check carries neither.

[mismatch] cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected
  File "check_cloudfront_update_anycast_ip_list_malformed_ip_invalid_argument_rejected.py", line 36, in run
    assert c_malformed_body == "EntityNotFound", c_malformed_body
  AssertionError: InvalidIfMatchVersion

Positive control in the same check PASSES: ListAnycastIpLists returns AnycastIpLists.Items, so the surface is reachable and this is not a blanket refusal.

Request that diverges: UpdateAnycastIpList with Id='IAL1A2B3C4D5E6' (never issued; decimal digits + uppercase ASCII, no separator), IfMatch='ETVPDKIKX0DER', IpamCidrConfigs=[{'Cidr': '300.1.1.0/24' (an unparseable CIDR — invalid octet), 'IpamPoolArn': 'arn:aws:ec2:us-east-1:123456789012:ipam-pool/ipam-pool-0123456789abcdef0'}].
  Expected (AWS): error code EntityNotFound, HTTP 404, with CloudFront's fixed not-found sentence for an Anycast IP list (entirely fixed text; no request value interpolated). The check then repeats with a well-formed body (IpAddressType='ipv4') and the same Id and expects the identical EntityNotFound, which is what pins the ordering (target resolved before the If-Match header and before the body).
  Actual (emulator): error code InvalidIfMatchVersion, HTTP 400.

Change since the reopened issue: that issue recorded 400 InvalidArgument 'Id format is invalid' from the pre-lookup id-format gate. That gate no longer produces the refusal — the code is now InvalidIfMatchVersion — so the id form is now carried through, but the If-Match precondition is evaluated before the store lookup and the call remains refused with a non-404 code. The assertion, the check id and the replay key are unchanged from the reopened issue.

Model facts used: Smithy com-amazonaws-cloudfront-cloudfront2020-05-31 — UpdateAnycastIpList (PUT /2020-05-31/anycast-ip-list/{Id}, 200; Id @httpLabel @required unconstrained string; IfMatch @httpHeader('If-Match') @required; errors AccessDenied 403, EntityNotFound 404, InvalidArgument 400, InvalidIfMatchVersion 400, PreconditionFailed 412, UnsupportedOperation 400); shape docs EntityNotFound "The entity was not found.", InvalidIfMatchVersion "The If-Match version is missing or not valid."

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and replay simparity-behavioral-aws-v1 (or just the check named below) with a botocore/boto3 'cloudfront' client.
2. Call ListAnycastIpLists (positive control; it succeeds and returns AnycastIpLists.Items).
3. Call UpdateAnycastIpList with a never-issued Id written in the entity-id alphabet (digits + uppercase ASCII, no separator, e.g. 'IAL1A2B3C4D5E6'), any If-Match token (e.g. 'ETVPDKIKX0DER'), and IpamCidrConfigs carrying an unparseable CIDR (e.g. Cidr='300.1.1.0/24'). Observed: 400 InvalidIfMatchVersion. Expected: 404 EntityNotFound with CloudFront's Anycast-IP-list not-found sentence.
4. Repeat with the same Id and a well-formed body (IpAddressType='ipv4'): AWS answers the identical EntityNotFound, because the refusal comes from target resolution, not from the header or the body.
5. Contrast: call UpdateAnycastIpList with a namespaced-but-absent Id (e.g. 'aip_1A2B3C4D5E6F7G8H9J0K1L') and the same bogus If-Match — if that path answers EntityNotFound while step 3 answers InvalidIfMatchVersion, the id form is still steering the refusal; if both answer InvalidIfMatchVersion, the If-Match check is simply running before the lookup.
6. Re-replay cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected to confirm the fix.
