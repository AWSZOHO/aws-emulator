Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected|run#7|AssertionError|assert c_malformed_body == "EntityNotFound", c_malformed_body
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e3ebc869cf0a5a653b5b0e7be9047d619671a09c

# REOPENS: UpdateAnycastIpList still refuses a never-issued Anycast-IP-list Id with 400 InvalidIfMatchVersion instead of 404 EntityNotFound

> _Note: this issue was identified against the code base at commit `e3ebc869cf0a5a653b5b0e7be9047d619671a09c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAnycastIpList

## Description
REOPENS 20261213T025442Z-cloudfront-reopens-updateanycastiplist-still-refuses-a-well-formed-but--r2.md: its fix left the call refused. That issue (itself a reopen of 20261125T213329Z- and 20261114T135924Z-) reported this exact call being refused 400 InvalidIfMatchVersion where AWS answers 404 EntityNotFound, and it is marked fixed; replaying the same check against this checkout still produces 400 InvalidIfMatchVersion on the same input, so the modelled EntityNotFound branch of UpdateAnycastIpList is still unreachable for an Id that was never issued. This is one cause (Cause 1 of 1).

Cause 1 of 1: UpdateAnycastIpList evaluates the If-Match precondition ahead of resolving its {Id} target, so a never-issued Id accompanied by a well-formed version token is refused 400 InvalidIfMatchVersion instead of 404 EntityNotFound.
Failing check: cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected

AWS:      Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json): UpdateAnycastIpList = PUT /2020-05-31/anycast-ip-list/{Id}, success code 200. Input: Id target `string`, @httpLabel @required, with NO @pattern and NO @length; IfMatch target `string`, @httpHeader("If-Match") @required; IpAddressType (IpAddressType enum); IpamCidrConfigs (IpamCidrConfigList). Modelled errors: AccessDenied (client, 403), EntityNotFound (client, 404, doc "The entity was not found."), InvalidArgument (client, 400), InvalidIfMatchVersion (client, 400, doc "The If-Match version is missing or not valid."), PreconditionFailed (client, 412), UnsupportedOperation (client, 400). Because Id carries no constraint, no width, alphabet or namespace label is a thing the service may refuse a value on: an identifier that is merely unknown IS the absent list. Recorded behavior: with the required If-Match header PRESENT and in the shape of a version token, UpdateAnycastIpList resolves its target and refuses a never-issued Id with error code EntityNotFound, HTTP 404 — and does so identically whether the body carries an IpamCidrConfigs entry with an unparseable Cidr or a well-formed IpAddressType, which is what pins the ordering (target resolution precedes the body read, and precedes judging the token's VALUE against the resource's current version). The requirement is the HTTP status, the error code and that ordering; the message is CloudFront's fixed not-found sentence for the Anycast-IP-list resource kind — whole-sentence fixed text that interpolates no value from the request or state (this emulator already owns it as crate::state::anycast_ip_list_not_found()). This does NOT contradict open issue 20261215T084917Z-cloudfront-updateanycastiplist-checks-the-id-before-if-match.md: that one records a MISSING or malformed If-Match header being answered 400 InvalidIfMatchVersion "The If-Match version is missing or not valid for the resource." The two together fix the full order — reject a missing/malformed If-Match header first (400 InvalidIfMatchVersion), then resolve the Id (404 EntityNotFound), then compare the token to the stored version (412 PreconditionFailed), then read the body (400 InvalidArgument).
Emulator: the same request is refused with error code InvalidIfMatchVersion, HTTP 400. A well-formed version token is being judged against a resource the emulator has never looked up, so a request whose only fault is that the resource does not exist is reported as a header fault. The Id and If-Match literals in the check are probe values filling the template; the divergence is the class of refusal, not those literals.
Why:      a client cannot distinguish "this Anycast static IP list does not exist" (404 EntityNotFound — stop polling, recreate, or fail the workflow) from "your version token is unusable" (400 InvalidIfMatchVersion — re-read the ETag and resend, or report a request-construction defect). Against the emulator ordinary id drift is reported as an If-Match fault, so a caller re-reads an ETag for a resource that is gone and loops or gives up, generic HTTP middleware classifies the failure as bad-request rather than not-found, and a generated SDK's typed EntityNotFound handler for this operation stays dead code. The earlier fix changed only WHICH wrong refusal is returned, so automation keyed on the modelled 404 is still broken.
Fix:      the ordering inside UpdateAnycastIpList's handler/validation in the CloudFront service crate's handler for PUT /2020-05-31/anycast-ip-list/{Id} — after the required-header presence/shape gate, resolve the Id against the store BEFORE comparing the If-Match token to any stored version, and answer 404 EntityNotFound with this resource's fixed not-found sentence when it does not resolve; only for a list that exists may the token be compared (412 PreconditionFailed for a stale one) and the body be read (400 InvalidArgument for an unparseable Cidr or an out-of-enum IpAddressType). The sibling Anycast-IP-list writes that take If-Match, and the read path, must agree about that ordering.
Traces:   cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 687/722 passed (95.2%); 31 mismatched, 4 errored, 0 skipped, 0 unloadable; bootstrap_signal false. Under '### cloudfront': 466/482 (97%), 16 failed — 15 of those carry an OWNED-by marker and none carries ALREADY FILED; this check carries neither marker, so no open issue holds its replay key.

[mismatch] cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected
  File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_cloudfront_update_anycast_ip_list_malformed_ip_invalid_argument_rejected.py", line 36, in run
    assert c_malformed_body == "EntityNotFound", c_malformed_body
  AssertionError: InvalidIfMatchVersion

Positive control in the same check PASSES: ListAnycastIpLists returns AnycastIpLists.Items, so the surface is reachable and this is not a blanket refusal of the feature.

Request that diverges: UpdateAnycastIpList with Id='IAL1A2B3C4D5E6' (never issued), IfMatch='ETVPDKIKX0DER' (present and in version-token shape), IpamCidrConfigs=[{'Cidr': '300.1.1.0/24' — an unparseable CIDR, invalid octet; 'IpamPoolArn': 'arn:aws:ec2:us-east-1:123456789012:ipam-pool/ipam-pool-0123456789abcdef0'}].
  Expected (AWS): HTTP 404, Error.Code 'EntityNotFound', message = CloudFront's fixed Anycast-IP-list not-found sentence (entirely fixed text; no request value interpolated). The check then repeats with the same Id and a well-formed body (IpAddressType='ipv4') and expects the identical EntityNotFound — that repetition is what pins target resolution ahead of the body.
  Actual (emulator): HTTP 400, Error.Code 'InvalidIfMatchVersion'.

Fixed-issue history on this same replay key: 20261114T135924Z-cloudfront-2-net-new-causes-a-response-headers.md, 20261125T213329Z-cloudfront-reopens-updateanycastiplist-still-refuses-a-well-formed-but.md and 20261213T025442Z-...-r2.md are all marked fixed; the last of them reported precisely '400 InvalidIfMatchVersion instead of 404 EntityNotFound' and the emulator still answers 400 InvalidIfMatchVersion, so the call is still refused. The assertion text, the check id and the replay key are unchanged.

Model facts used (smithy_query on services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json): UpdateAnycastIpList http {method PUT, uri /2020-05-31/anycast-ip-list/{Id}, code 200}; input {Id @required @httpLabel unconstrained string, IfMatch @required httpHeader 'If-Match', IpAddressType enum, IpamCidrConfigs list}; errors AccessDenied 403, EntityNotFound 404, InvalidArgument 400, InvalidIfMatchVersion 400, PreconditionFailed 412, UnsupportedOperation 400. Shape docs: EntityNotFound "The entity was not found.", InvalidIfMatchVersion "The If-Match version is missing or not valid."

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and replay simparity-behavioral-aws-v1 (or just the check below) with a botocore/boto3 'cloudfront' client.
2. Call ListAnycastIpLists — positive control; it succeeds and returns AnycastIpLists.Items.
3. Call UpdateAnycastIpList with a never-issued Id (e.g. 'IAL1A2B3C4D5E6'), an If-Match header that is PRESENT and in version-token shape (e.g. 'ETVPDKIKX0DER'), and IpamCidrConfigs carrying an unparseable CIDR (e.g. Cidr='300.1.1.0/24'). Observed: 400 InvalidIfMatchVersion. Expected: 404 EntityNotFound with CloudFront's fixed Anycast-IP-list not-found sentence.
4. Repeat with the same Id and a well-formed body (IpAddressType='ipv4'): AWS answers the identical EntityNotFound, because the refusal comes from target resolution, not from the header's value or the body.
5. Check the neighbouring branches so the fix does not simply swap the two wrong answers (see open issue 20261215T084917Z-...): If-Match OMITTED or not a version identifier must still give 400 InvalidIfMatchVersion 'The If-Match version is missing or not valid for the resource.'; a well-formed token against an EXISTING list whose version it is not must give 412 PreconditionFailed; an IpAddressType outside ipv4|ipv6|dualstack on an existing list must give 400 InvalidArgument; a valid conditional update must give 200 with the AnycastIpList payload and a new ETag.
6. Re-replay cloudfront.update-anycast-ip-list-malformed-ip-invalid-argument-rejected to confirm the fix.
