Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected|run#14|AssertionError|assert got == expected, f"a {length}-character key was refused with {got!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: aa98718aae591650e7cf7b19ce9a453cffde4d73

# SetIdentityPoolRoles bounds RoleMappings keys at 128 instead of 2048, and its ValidationException names the wrong value type

> _Note: this issue was identified against the code base at commit `aa98718aae591650e7cf7b19ce9a453cffde4d73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetIdentityPoolRoles

## Description
Two net-new root causes in the cognito-identity SetIdentityPoolRoles input validation, both grounded in the failing check cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected.

Cause 1 of 2: the RoleMappings map-key length bound is enforced at 128 characters instead of 2048.
AWS: the Smithy model declares SetIdentityPoolRoles.RoleMappings -> RoleMappingMap with key target IdentityProviderName @length(min 1, max 128), but recorded behavior shows the service does NOT enforce 128 on the map key: a 129-character key and a 2048-character key both pass the length rule and are then refused, because they name no provider configured on the pool, with HTTP 400 InvalidParameterException and the message "(<key>) is not a valid RoleMapping ProviderName or is not a configured provider." — fixed text "( " ... ") is not a valid RoleMapping ProviderName or is not a configured provider.", with <key> being the verbatim map key taken from the request. Only a key longer than 2048, or an empty key, is refused by the length rule itself. Recorded behavior is authoritative here over the model's 128.
Emulator: a 129-character key ("example.com/" + 117 'k's) is refused with ValidationException and "1 validation error detected: Value '{<key>=com.amazonaws.cognitoidentity.RoleMapping@<hash>}' at 'roleMappings' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" — i.e. it applies the modelled 128 bound and never reaches the provider-configuration check.
Why: a client that configures a role mapping under a long provider key (user-pool and OIDC provider keys of the form "cognito-idp.<region>.amazonaws.com/<pool-id>:<client-id>" are routinely well over 128 characters once a client id is appended) gets a ValidationException from the emulator where AWS either accepts the key or tells it the provider is not configured. The error code also differs (ValidationException vs InvalidParameterException), so retry/branch logic keyed on the code takes the wrong path.
Fix: the SetIdentityPoolRoles handler's request validation in the cognito-identity service crate — raise the RoleMappings key length bound to 2048 (min 1) and, for keys within that bound that do not match a provider configured on the pool, refuse with InvalidParameterException and the message above instead of a constraint violation.
Traces: cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected.

Cause 2 of 2: the ValidationException message renders the RoleMapping value with the wrong type name (and the wrong limit).
AWS: recorded behavior only — for a key that genuinely violates the length rule (over 2048 characters, or empty) the refusal message is "1 validation error detected: Value '{<key>=com.amazonaws.cognito.identity.model.RoleMapping@<hash>}' at 'roleMappings' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 2048, Member must have length greater than or equal to 1]". Fixed text: everything except <key> (the map key from the request) and <hash> (a per-request object hash, which the check normalizes and which is NOT a requirement). The value's Java type name is spelled "com.amazonaws.cognito.identity.model.RoleMapping" and the quoted upper bound is 2048.
Emulator: the same message is emitted as "...=com.amazonaws.cognitoidentity.RoleMapping@<hash>}..." with upper bound 128 — the type name is collapsed to "com.amazonaws.cognitoidentity.RoleMapping" and the limit disagrees with cause 1's bound.
Why: the error message is part of the contract; a client or test asserting on the rendered constraint text sees a different type name and a different limit than AWS reports, so the message is unusable for diagnosing which bound was hit.
Fix: the cognito-identity error serializer that renders map-key constraint violations for SetIdentityPoolRoles — emit the value type as "com.amazonaws.cognito.identity.model.RoleMapping" and the bound as 2048.
Traces: cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected (the 129-character refusal message shows the type-name spelling and the 128 bound).

No open issue listed in the replay report owns this check's replay key.

## Evidence
Check: cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected [mismatch]

AssertionError at check_cognito_identity_set_identity_pool_roles_role_mapping_key_length_bound_rejected.py line 93:
  assert got == expected, f"a {length}-character key was refused with {got!r}"
  AssertionError: a 129-character key was refused with ('ValidationException', "1 validation error detected: Value '{example.com/kkkk...kkk=com.amazonaws.cognitoidentity.RoleMapping@f56e02fe}' at 'roleMappings' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]")

Expected (AWS), for a 129-character and a 2048-character key:
  HTTP 400, Error.Code = "InvalidParameterException"
  Error.Message = "(<key>) is not a valid RoleMapping ProviderName or is not a configured provider."

Actual (emulator), for the same keys:
  Error.Code = "ValidationException"
  Error.Message = "1 validation error detected: Value '{<key>=com.amazonaws.cognitoidentity.RoleMapping@<hash>}' at 'roleMappings' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"

Expected (AWS), for a 2049-character key and for an empty key:
  Error.Code = "ValidationException"
  Error.Message = "1 validation error detected: Value '{<key>=com.amazonaws.cognito.identity.model.RoleMapping@<hash>}' at 'roleMappings' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 2048, Member must have length greater than or equal to 1]"
  (the emulator's rendering differs in the type name and in the quoted limit; the @<hash> suffix is a per-request value and is normalized by the check)

Smithy (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice): SetIdentityPoolRoles input RoleMappings -> RoleMappingMap @length(0..10), key -> IdentityProviderName @length(1..128); errors include InvalidParameterException (client, HTTP 400). The recorded behavior shows the effective key bound is 2048, not the modelled 128.

After the refusals the pool must still read back only its configured provider's mapping (GetIdentityPoolRoles.RoleMappings == {"<provider>:<client-id>": {"Type": "Token", "AmbiguousRoleResolution": "Deny"}}); the check never reached that assertion.

## Steps to Reproduce
1. cognito-idp: CreateUserPool, then CreateUserPoolClient (GenerateSecret=false) -> <client-id>.
2. cognito-identity: CreateIdentityPool with AllowUnauthenticatedIdentities=false and CognitoIdentityProviders=[{ProviderName: "cognito-idp.<region>.amazonaws.com/<user-pool-id>", ClientId: <client-id>, ServerSideTokenCheck: false}] -> <pool-id>.
3. SetIdentityPoolRoles(IdentityPoolId=<pool-id>, Roles={}, RoleMappings={"<provider>:<client-id>": {Type: "Token", AmbiguousRoleResolution: "Deny"}}) and confirm GetIdentityPoolRoles reads it back.
4. Call SetIdentityPoolRoles with RoleMappings keyed by a 129-character provider-shaped key ("example.com/" + 'k' * 117) and the same mapping value.
   Expected: InvalidParameterException "(<key>) is not a valid RoleMapping ProviderName or is not a configured provider."
   Actual: ValidationException quoting a 128-character map-key bound.
5. Repeat with a 2048-character key — same expectation.
6. Repeat with a 2049-character key and with an empty key (botocore Config(parameter_validation=False) is required so the SDK forwards the empty key).
   Expected: ValidationException whose message names "com.amazonaws.cognito.identity.model.RoleMapping" and the bound 2048.
   Actual: message names "com.amazonaws.cognitoidentity.RoleMapping" and the bound 128.
7. GetIdentityPoolRoles(IdentityPoolId=<pool-id>) must still return only the configured provider's mapping.
