Issue-Source: trace-sweep-divergence
Issue-Trace: acm-pca-list-permissions-page-size-and-token-length-edges
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-pca-list-permissions-page-size-and-token-length-edges acm-pca-list-tags-page-parameter-bounds acm-pca-create-permission-principal-length-limit
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca|ListPermissions|4xx->4xx|$.__type
Issue-Key: acm-pca|ListPermissions|4xx->4xx|$.message
Issue-Key: acm-pca|ListTags|4xx->4xx|$.__type
Issue-Key: acm-pca|ListTags|4xx->4xx|$.message
Issue-Key: acm-pca|CreatePermission|4xx->4xx|$.__type
Issue-Key: acm-pca|CreatePermission|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 5547f002e6ee2301eb3550b16cce41ea9ce5b220

# AWS Private CA: CA-existence check is pre-empted by later parameter validation

> _Note: this issue was identified against the code base at commit `5547f002e6ee2301eb3550b16cce41ea9ce5b220`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPermissions

## Description
Three acm-pca operations validate secondary request parameters (pagination token, principal) before they check that the referenced certificate authority exists. AWS resolves the CA first: when CertificateAuthorityArn is well-formed but names no CA in the account, the request fails with ResourceNotFoundException regardless of what else in the request is also wrong. The emulator reports the secondary problem instead, so the absent CA is never surfaced. All three causes are the same ordering defect: the CA lookup must run ahead of the remaining parameter checks.

Cause 1 of 3 — ListPermissions (fixture acm-pca-list-permissions-page-size-and-token-length-edges, step task#4).
AWS: Smithy: ListPermissions.CertificateAuthorityArn targets Arn, @required; NextToken @length min 1 max 43739; errors InvalidArnException, InvalidNextTokenException, InvalidStateException, RequestFailedException, ResourceNotFoundException. Recorded response for a well-formed ARN naming no CA, sent together with an unusable NextToken: HTTP 400, __type 'ResourceNotFoundException', message 'Could not find specified CA' — fixed text, no request values interpolated.
Emulator: HTTP 400, __type 'InvalidNextTokenException', message 'The NextToken you provided is invalid. Use a token returned by ListPermissions.'
Why: a paginating client sees a token error and discards/restarts its pagination state when the real condition is that the CA does not exist; the loop restarts, fails identically, and never reports the missing resource to the caller.
Fix: ListPermissions' handler — resolve CertificateAuthorityArn in state and raise ResourceNotFoundException before decoding/validating NextToken.

Cause 2 of 3 — ListTags (fixture acm-pca-list-tags-page-parameter-bounds, step task#4).
AWS: Smithy: ListTags.CertificateAuthorityArn targets Arn, @required; NextToken @length min 1 max 43739; errors InvalidArnException, InvalidStateException, RequestFailedException, ResourceNotFoundException — note ListTags does not even model InvalidNextTokenException. Recorded: 400, 'ResourceNotFoundException', 'Could not find specified CA'.
Emulator: 400, 'InvalidNextTokenException', 'The NextToken you provided is invalid. Use a token returned by ListTags.'
Why: as cause 1, and worse — the emulator returns an error code that is not in ListTags' modeled error set at all, so a generated SDK client cannot deserialize it into a typed error.
Fix: ListTags' handler — same ordering, and confine InvalidNextTokenException to operations that model it.

Cause 3 of 3 — CreatePermission (fixture acm-pca-create-permission-principal-length-limit, step task#2).
AWS: Smithy: CreatePermission.CertificateAuthorityArn targets Arn, @required; Principal targets Principal, @required, @length min 0 max 128, @pattern ^[^*]+$; errors include InvalidArnException, InvalidRequestException, ResourceNotFoundException. Recorded: 400, 'ResourceNotFoundException', 'Could not find specified CA'.
Emulator: 400, 'ValidationException', 'The principal specified is not supported.'
Why: the caller is told to fix its Principal when the request would fail anyway because the CA is absent; also 'ValidationException' is not among CreatePermission's modeled errors, so typed error handling misses it.
Fix: CreatePermission's handler — resolve the CA before validating Principal, and raise a modeled error type for an unsupported principal.

Together with the companion bundle on malformed ARNs, the emulator has the precedence inverted in both directions: a malformed ARN yields 'not found', and a well-formed-but-absent CA yields a parameter error.

## Evidence
Replay of simparity-wire-aws-v1, 3 mismatch clusters, all status 400 -> 400 with diverging $.__type and $.message.
ListPermissions (acm-pca-list-permissions-page-size-and-token-length-edges#task#4): expected {"__type": "ResourceNotFoundException", "message": "Could not find specified CA"}, actual {"__type": "InvalidNextTokenException", "message": "The NextToken you provided is invalid. Use a token returned by ListPermissions."}.
ListTags (acm-pca-list-tags-page-parameter-bounds#task#4): expected {"__type": "ResourceNotFoundException", "message": "Could not find specified CA"}, actual {"__type": "InvalidNextTokenException", "message": "The NextToken you provided is invalid. Use a token returned by ListTags."}.
CreatePermission (acm-pca-create-permission-principal-length-limit#task#2): expected {"__type": "ResourceNotFoundException", "message": "Could not find specified CA"}, actual {"__type": "ValidationException", "message": "The principal specified is not supported."}.
Message anatomy: 'Could not find specified CA' is entirely fixed text — AWS interpolates neither the ARN nor any state value into it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the acm-pca wire fixtures (replay_wire_corpus).
2. Call ListPermissions (or ListTags) with a well-formed acm-pca CA ARN that names no existing CA, plus a NextToken value the emulator cannot resolve.
3. Observe __type 'InvalidNextTokenException'; expected __type 'ResourceNotFoundException' with message 'Could not find specified CA'.
4. Call CreatePermission with the same non-existent CA ARN and a Principal the emulator rejects as unsupported.
5. Observe __type 'ValidationException' / 'The principal specified is not supported.'; expected __type 'ResourceNotFoundException' with message 'Could not find specified CA'.
