Issue-Severity: HIGH
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: 8cf99c582749c8417abd334e25efb2b1e35db66e

# rolesanywhere CreateSession ignores the query-string form of profileArn/roleArn/trustAnchorArn, refusing POST /sessions with 400 ValidationException "Member must not be null"

> _Note: this issue was identified against the code base at commit `8cf99c582749c8417abd334e25efb2b1e35db66e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSession

## Description
Cause 1 of 1: the RolesAnywhere X.509 data-plane endpoint (POST /sessions on rolesanywhere.<region>.amazonaws.com) only reads its parameters from the JSON request body. A request that carries profileArn, roleArn and trustAnchorArn as URI query-string parameters with an empty JSON body ({}) is refused outright, so the documented query-string form of CreateSession is unusable.

Failing check ids: rolesanywhere.create-session-query-string-role-outside-profile-rejected

AWS: recorded behavior only — CreateSession is NOT in the service's on-disk Smithy model (services/service-com-amazonaws-rolesanywhere-rolesanywhere/smithy-model/com-amazonaws-rolesanywhere-rolesanywhere.json binds 30 operations, none of them CreateSession; smithy_query returns "operation 'CreateSession' not found", did_you_mean CreateProfile/CreateTrustAnchor). CreateSession is the separately-documented X.509-signed credential endpoint (AWS4-X509-RSA-SHA256 over POST /sessions), and AWS accepts profileArn, roleArn, trustAnchorArn, sessionName and durationSeconds EITHER as URI query-string parameters OR as members of the JSON body — neither form is required on its own, and supplying them in the query string with a `{}` body is a complete, accepted request. Reference cited by the check: https://docs.aws.amazon.com/rolesanywhere/latest/userguide/authentication-create-session.html. In the recording, the query-string request for a role the profile lists is answered HTTP 201 with a credentialSet carrying one entry whose credentials assume that role (STS GetCallerIdentity on them returns arn:aws:sts::<account>:assumed-role/<role-name>/<session-name>).

Emulator: the identical query-string request is answered HTTP 400 with body {"__type": "ValidationException", "message": "1 validation error detected: Value at 'profileArn' failed to satisfy constraint: Member must not be null"}. The emulator parsed only the `{}` body, found no profileArn member there, and reported it as null — it never looked at the URI query string, where profileArn, roleArn and trustAnchorArn were all supplied. In that message the fixed text is "<N> validation error[s] detected: Value at '<member>' failed to satisfy constraint: Member must not be null" and the variable parts are the count and the member name taken from the request; here the whole refusal is spurious because the member WAS supplied, so no ValidationException of any wording belongs on this request.

Why: a client that builds CreateSession in the documented query-string form — which is what the request canonicalization in the AWS X.509 signing flow signs, since the parameters are part of the canonical query string covered by the signature — can never obtain credentials from the emulator. Every such call dies at the first request with a validation error about a parameter it did in fact send, so the entire IAM Roles Anywhere credential-vending path is unreachable for that client. Because this refusal lands on the check's positive control (the first call), the downstream behavior of the same endpoint is left unverified by this run: whether a query-string roleArn the profile does not list is refused 403 AccessDeniedException with "Requested Role isn't one of those listed in the Profile." and no credentialSet, and whether UpdateProfile adding the role makes the identical request vend credentials, are all still unknown and should be re-checked once the binding is fixed.

Fix: the request binding/deserializer of the rolesanywhere data-plane POST /sessions handler. The parameter extraction must resolve profileArn, roleArn, trustAnchorArn (and sessionName/durationSeconds) from the URI query string as well as from the JSON body before the not-null validation runs, rather than reading the body alone; the null-member validation must only fire when a parameter is absent from BOTH sources.

Traces: rolesanywhere.create-session-query-string-role-outside-profile-rejected (mismatch) — assertion at check_rolesanywhere_create_session_query_string_role_outside_profile_rejected.py:243, "listed role: expected HTTP 201, got 400".

## Evidence
Check: rolesanywhere.create-session-query-string-role-outside-profile-rejected [mismatch]

Request (as the check issues it, _session() helper): POST /sessions?profileArn=<profile-arn>&roleArn=<role-arn>&trustAnchorArn=<anchor-arn>
  Content-Type: application/json
  X-Amz-Date: <timestamp>
  X-Amz-X509: <base64 DER leaf certificate>
  Authorization: AWS4-X509-RSA-SHA256 Credential=<cert-serial>/<date>/<region>/rolesanywhere/aws4_request, SignedHeaders=content-type;host;x-amz-date;x-amz-x509, Signature=<rsa-sig>
  body: {}
The roleArn used here is the role the profile DOES list (the check's positive control), created via CreateProfile(roleArns=[<listed role arn>]).

Expected (AWS): HTTP 201 with a single-entry credentialSet whose credentials assume the listed role; the check then asserts STS GetCallerIdentity on those credentials names that role.

Actual (emulator): HTTP 400
  {"__type": "ValidationException",
   "message": "1 validation error detected: Value at 'profileArn' failed to satisfy constraint: Member must not be null"}

Harness output:
  File "check_rolesanywhere_create_session_query_string_role_outside_profile_rejected.py", line 243, in run
    assert status == 201, f"listed role: expected HTTP 201, got {status} with {answer!r}"
  AssertionError: listed role: expected HTTP 201, got 400 with {'__type': 'ValidationException', 'message': "1 validation error detected: Value at 'profileArn' failed to satisfy constraint: Member must not be null"}

Note: profileArn was supplied — it is the first parameter of the signed query string. The control-plane calls in the same check (CreateTrustAnchor, CreateProfile, GetProfile, UpdateProfile) all succeeded and returned well-shaped ARNs, so the trust anchor and profile exist; only the data-plane parameter binding diverges.

## Steps to Reproduce
1. Create an IAM role whose trust policy allows rolesanywhere.amazonaws.com to sts:AssumeRole/sts:SetSourceIdentity/sts:TagSession with aws:SourceAccount equal to the account.
2. Generate a self-signed RSA CA certificate and an RSA leaf certificate signed by it.
3. CreateTrustAnchor with source {sourceType: CERTIFICATE_BUNDLE, sourceData: {x509CertificateData: <CA PEM>}}, enabled=true.
4. CreateProfile with roleArns=[<the role arn from step 1>], enabled=true.
5. Send POST /sessions to the rolesanywhere endpoint with profileArn, roleArn and trustAnchorArn supplied ONLY as URI query-string parameters and the body set to the two bytes `{}`. Sign it with AWS4-X509-RSA-SHA256 using the leaf key, with the leaf certificate in X-Amz-X509 and the certificate serial number as the Credential key id.
6. Observe HTTP 400 ValidationException "1 validation error detected: Value at 'profileArn' failed to satisfy constraint: Member must not be null" instead of HTTP 201 with a credentialSet.
7. Re-replay rolesanywhere.create-session-query-string-role-outside-profile-rejected to confirm the fix; it also then exercises the unlisted-role 403 AccessDeniedException path and the UpdateProfile restore, which this defect currently masks.
