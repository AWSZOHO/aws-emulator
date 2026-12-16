Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rolesanywhere.create-session-query-string-role-outside-profile-rejected
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere.create-session-query-string-role-outside-profile-rejected|run#18|AssertionError|assert status == 201, f"listed role: expected HTTP 201, got {status} with {answer!r}"
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: 3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d

# rolesanywhere CreateSession ignores query-string profileArn/roleArn/trustAnchorArn and refuses POST /sessions with 400 ValidationException

> _Note: this issue was identified against the code base at commit `3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSession

## Description
Cause 1 of 1: the RolesAnywhere X.509 data-plane endpoint (POST /sessions on rolesanywhere.<region>.amazonaws.com) resolves its parameters only from the JSON request body. A request that supplies profileArn, roleArn and trustAnchorArn as URI query-string parameters with an empty JSON body (`{}`) is refused outright, so the documented query-string form of CreateSession cannot vend credentials at all.

Failing check ids: rolesanywhere.create-session-query-string-role-outside-profile-rejected

NOTE: the open issue 20261216T221352Z-rolesanywhere-createsession-ignores-the-query-string-form-of.md describes the same endpoint and the same refusal; the replay report did NOT mark this check as owned by it, so this finding is filed from the failing check and that issue is named here rather than assumed to cover it. If a fixer closes one, it should re-replay the check id above to confirm both.

AWS: recorded behavior only — CreateSession is NOT in the service's on-disk Smithy model (services/service-com-amazonaws-rolesanywhere-rolesanywhere/smithy-model/com-amazonaws-rolesanywhere-rolesanywhere.json; smithy_query query="operation" for CreateSession returns "operation 'CreateSession' not found", did_you_mean CreateProfile/CreateTrustAnchor). CreateSession is the separately documented X.509-signed credential endpoint (AWS4-X509-RSA-SHA256 over POST /sessions, reference cited by the check: https://docs.aws.amazon.com/rolesanywhere/latest/userguide/authentication-create-session.html). AWS accepts profileArn, roleArn, trustAnchorArn (and sessionName/durationSeconds) EITHER as URI query-string parameters OR as JSON body members; the query-string form with a `{}` body is a complete, accepted request. The recording shows such a request, for a role the profile lists, answered HTTP 201 with a credentialSet of exactly one entry whose credentials assume that role (STS GetCallerIdentity on them returns arn:aws:sts::<account>:assumed-role/<role-name>/<session-name>).

Emulator: the identical request is answered HTTP 400 with body {"__type": "ValidationException", "message": "1 validation error detected: Value at 'profileArn' failed to satisfy constraint: Member must not be null"}. In that message the fixed text is "<N> validation error[s] detected: Value at '<member>' failed to satisfy constraint: Member must not be null", and the variable parts are the count and the member name taken from the request — but here the whole refusal is spurious, because profileArn WAS supplied (it is the first parameter of the signed canonical query string), so no ValidationException of any wording belongs on this request.

Why: a client that builds CreateSession in the documented query-string form — the form whose parameters the AWS X.509 signing flow covers in the canonical query string — can never obtain credentials from the emulator. Every call dies at the first request with a validation error about a parameter it did send, making the entire IAM Roles Anywhere credential-vending path unreachable. Because the refusal lands on the check's positive control, the rest of the endpoint's behavior is left unverified by this run: whether a query-string roleArn the profile does not list is refused HTTP 403 AccessDeniedException with the message "Requested Role isn't one of those listed in the Profile." and with no credentialSet member at all, and whether UpdateProfile adding that role makes the identical request vend its credentials, are both still unknown and must be re-checked once the binding is fixed.

Fix: the request binding/deserializer of the rolesanywhere data-plane POST /sessions handler. Parameter extraction must resolve profileArn, roleArn, trustAnchorArn (and sessionName/durationSeconds) from the URI query string as well as from the JSON body before the not-null validation runs; the null-member validation must fire only when a parameter is absent from BOTH sources.

Traces: rolesanywhere.create-session-query-string-role-outside-profile-rejected (mismatch) — assertion at check_rolesanywhere_create_session_query_string_role_outside_profile_rejected.py:243, "listed role: expected HTTP 201, got 400".

## Evidence
Check: rolesanywhere.create-session-query-string-role-outside-profile-rejected [mismatch]

Request (the check's _session() helper): POST /sessions?profileArn=<profile-arn>&roleArn=<role-arn>&trustAnchorArn=<anchor-arn>
  Content-Type: application/json
  X-Amz-Date: <timestamp>
  X-Amz-X509: <base64 DER leaf certificate>
  Authorization: AWS4-X509-RSA-SHA256 Credential=<cert-serial>/<date>/<region>/rolesanywhere/aws4_request, SignedHeaders=content-type;host;x-amz-date;x-amz-x509, Signature=<rsa-signature>
  body: {}
The roleArn is the role the profile DOES list (positive control), created via CreateProfile(roleArns=[<listed role arn>]).

Expected (AWS): HTTP 201 with a single-entry credentialSet whose credentials assume the listed role; the check then asserts STS GetCallerIdentity on those credentials names that role.

Actual (emulator): HTTP 400
  {"__type": "ValidationException",
   "message": "1 validation error detected: Value at 'profileArn' failed to satisfy constraint: Member must not be null"}

Harness output:
  File "check_rolesanywhere_create_session_query_string_role_outside_profile_rejected.py", line 243, in run
    assert status == 201, f"listed role: expected HTTP 201, got {status} with {answer!r}"
  AssertionError: listed role: expected HTTP 201, got 400 with {'__type': 'ValidationException', 'message': "1 validation error detected: Value at 'profileArn' failed to satisfy constraint: Member must not be null"}

The control-plane calls in the same check (CreateTrustAnchor, CreateProfile) succeeded and returned well-shaped trustAnchorArn/profileArn values, so the trust anchor and profile exist; only the data-plane parameter binding diverges.

## Steps to Reproduce
1. Create an IAM role whose trust policy allows rolesanywhere.amazonaws.com to sts:AssumeRole, sts:SetSourceIdentity and sts:TagSession with aws:SourceAccount equal to the account.
2. Generate a self-signed RSA CA certificate and an RSA leaf certificate signed by it.
3. CreateTrustAnchor with source {sourceType: CERTIFICATE_BUNDLE, sourceData: {x509CertificateData: <CA PEM>}}, enabled=true.
4. CreateProfile with roleArns=[<the role ARN from step 1>], enabled=true.
5. POST /sessions to the rolesanywhere endpoint with profileArn, roleArn and trustAnchorArn supplied ONLY as URI query-string parameters and the body set to the two bytes `{}`, signed AWS4-X509-RSA-SHA256 with the leaf key, the leaf certificate in X-Amz-X509 and the certificate serial number as the Credential key id.
6. Observe HTTP 400 ValidationException "1 validation error detected: Value at 'profileArn' failed to satisfy constraint: Member must not be null" instead of HTTP 201 with a credentialSet.
7. Re-replay rolesanywhere.create-session-query-string-role-outside-profile-rejected to confirm the fix; it then also exercises the unlisted-role 403 AccessDeniedException path and the UpdateProfile restore that this defect currently masks.
