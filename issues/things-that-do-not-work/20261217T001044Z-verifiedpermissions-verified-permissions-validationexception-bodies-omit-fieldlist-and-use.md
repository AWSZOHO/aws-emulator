Issue-Source: trace-sweep-divergence
Issue-Trace: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds verifiedpermissions-cognito-identity-source-update-client-id-length-bounds verifiedpermissions-entity-type-length-limit-200 verifiedpermissions-static-policy-description-length-bound verifiedpermissions-policy-store-alias-name-pattern-dot-refused-underscore-accepted verifiedpermissions-policy-store-id-length-bound
Issue-Shape-Id: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Key: verifiedpermissions|CreateIdentitySource|4xx->4xx|$.fieldList
Issue-Key: verifiedpermissions|CreateIdentitySource|4xx->4xx|$.message
Issue-Key: verifiedpermissions|UpdateIdentitySource|4xx->4xx|$.fieldList
Issue-Key: verifiedpermissions|UpdateIdentitySource|4xx->4xx|$.message
Issue-Key: verifiedpermissions|IsAuthorized|4xx->4xx|$.fieldList
Issue-Key: verifiedpermissions|IsAuthorized|4xx->4xx|$.message
Issue-Key: verifiedpermissions|CreatePolicy|4xx->4xx|$.fieldList
Issue-Key: verifiedpermissions|CreatePolicy|4xx->4xx|$.message
Issue-Key: verifiedpermissions|CreatePolicyStoreAlias|4xx->4xx|$.fieldList
Issue-Key: verifiedpermissions|CreatePolicyStoreAlias|4xx->4xx|$.message
Issue-Key: verifiedpermissions|GetPolicyStore|4xx->4xx|$.fieldList
Issue-Key: verifiedpermissions|GetPolicyStore|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Trace-Services: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Commit: 5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c

# Verified Permissions ValidationException bodies omit fieldList and use wrong message wording

> _Note: this issue was identified against the code base at commit `5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIdentitySource

## Description
SHARED FAULT (6 causes): every Verified Permissions constraint rejection is built by one hand-rolled formatter that (a) emits its own "Member must have length less than or equal to N" / "Member must satisfy regular expression pattern: ..." sentence instead of the message AWS words for that error class, and (b) never populates the modelled `fieldList` member of ValidationException. The HTTP status (400) and `__type` (smithy.framework#ValidationException) are already right in all six; only the body's message text and the absence of fieldList diverge. Smithy: ValidationException has members `message` (required) and `fieldList: ValidationExceptionFieldList`, whose entries are ValidationExceptionField{path (required), message (required)}. There are TWO distinct AWS message templates in play and the emulator produces neither: the per-member constraint form (causes 1-4) and the generic identifier form (causes 5-6). All six causes must be closed before submitting.

Cause 1 of 6 — CreateIdentitySource, Cognito clientIds member below/above the modelled length.
AWS: Smithy: CognitoUserPoolConfiguration.clientIds -> ClientIds member -> ClientId @length min 1 max 255; error ValidationException httpError 400. AWS answers 400 `smithy.framework#ValidationException` with message "1 validation error detected. Value with length <len> at '<pointer>' failed to satisfy constraint: Member must have length between <min> and <max>, inclusive" and a fieldList of one entry {path: "<pointer>", message: "<same sentence>"}. Fixed text: "1 validation error detected. Value with length ", " at '", "' failed to satisfy constraint: Member must have length between ", " and ", ", inclusive". Variable parts, all taken from the request and the model: <len> is the actual length of the submitted value, <pointer> is the JSON pointer to the offending member (here the clientIds element under /configuration/cognitoUserPoolConfiguration/clientIds/<i>), <min>/<max> are the member's modelled bounds (1 and 255).
Emulator: 400 but message "1 validation error detected. Value at '/configuration/cognitoUserPoolConfiguration/clientIds/0' failed to satisfy constraint: Member must have length less than or equal to 255" — the "Value with length <len>" clause is replaced by bare "Value", the "between <min> and <max>, inclusive" clause by "less than or equal to <max>" (so the min bound is never reported) — and `fieldList` is absent entirely.
Why: a client that reads ValidationException.fieldList to map the failure back to a form field or request member (the documented purpose of the member) sees nothing to map, and a client that matches on AWS's message text or parses the offending length out of it does not match.
Fix: the service's shared constraint-violation formatter and the ValidationException serializer — emit the length-range sentence and populate fieldList for every constraint rejection.
Traces: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds#task#4 (cluster also covers #task#5).

Cause 2 of 6 — UpdateIdentitySource, same clientIds bound on the update path.
AWS: Smithy: UpdateCognitoUserPoolConfiguration.clientIds -> ClientId @length min 1 max 255; ValidationException httpError 400. Same template as cause 1, with the pointer rooted at the update member: "1 validation error detected. Value with length <len> at '/updateConfiguration/cognitoUserPoolConfiguration/clientIds/<i>' failed to satisfy constraint: Member must have length between 1 and 255, inclusive", plus the matching fieldList entry.
Emulator: 400 with "1 validation error detected. Value at '/updateConfiguration/cognitoUserPoolConfiguration/clientIds/0' failed to satisfy constraint: Member must have length less than or equal to 255" and no fieldList — i.e. the update path shares the same defective formatter as the create path.
Why: as cause 1, on the update path.
Fix: same formatter, reached from the UpdateIdentitySource input validation.
Traces: verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#6 (cluster also covers #task#7).

Cause 3 of 6 — IsAuthorized, principal.entityType over the modelled length.
AWS: Smithy: EntityIdentifier.entityType -> EntityType @length min 1 max 200; IsAuthorized errors include ValidationException httpError 400. AWS answers 400 with "1 validation error detected. Value with length <len> at '/principal/entityType' failed to satisfy constraint: Member must have length between 1 and 200, inclusive" and the matching one-entry fieldList (path "/principal/entityType").
Emulator: 400 with "1 validation error detected. Value at '/principal/entityType' failed to satisfy constraint: Member must have length less than or equal to 200" and no fieldList.
Why: as cause 1, on an authorization request — the caller cannot tell from the body which entity element was too long beyond the pointer, and gets no length.
Fix: same formatter, reached from IsAuthorized input validation.
Traces: verifiedpermissions-entity-type-length-limit-200#task#5.

Cause 4 of 6 — CreatePolicy, static policy description over the modelled length.
AWS: Smithy: StaticPolicyDefinition.description -> StaticPolicyDescription @length min 0 max 150; CreatePolicy errors include ValidationException httpError 400. AWS answers 400 with "1 validation error detected. Value with length <len> at '/definition/static/description' failed to satisfy constraint: Member must have length between 0 and 150, inclusive" plus the matching fieldList entry. Note the min reported is the member's modelled min (0), not 1.
Emulator: 400 with "1 validation error detected. Value at '/definition/static/description' failed to satisfy constraint: Member must have length less than or equal to 150" and no fieldList.
Why: as cause 1; additionally the emulator's wording can never express a 0-min member, so no client can learn the real accepted range from the error.
Fix: same formatter, reached from CreatePolicy input validation.
Traces: verifiedpermissions-static-policy-description-length-bound#task#4.

Cause 5 of 6 — CreatePolicyStoreAlias, aliasName violating the member pattern: AWS uses the GENERIC identifier form, not the constraint sentence.
AWS: Smithy: CreatePolicyStoreAliasInput.aliasName -> Alias @length 0..150 @pattern ^[a-zA-Z0-9-/_]*$; ValidationException httpError 400. For this input AWS answers 400 with message exactly "Invalid input" (entirely fixed text, no interpolation) and a fieldList of one entry {path: "aliasName", message: "Invalid format."} — path is the bare member name, not a JSON pointer, and the entry message is the fixed string "Invalid format.".
Emulator: 400 with the per-member constraint sentence "1 validation error detected. Value at '/aliasName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9-/_]*$" and no fieldList — the wrong template for this error class, and it leaks the regex AWS does not disclose here.
Why: a client matching AWS's "Invalid input" message, or reading fieldList[].path == "aliasName", sees neither; the same rejection presents as a different error class than on AWS.
Fix: the CreatePolicyStoreAlias input validation must raise the generic identifier-format rejection (message "Invalid input" + fieldList path/"Invalid format.") rather than the shared constraint formatter.
Traces: verifiedpermissions-policy-store-alias-name-pattern-dot-refused-underscore-accepted#task#2.

Cause 6 of 6 — GetPolicyStore, policyStoreId over the modelled length: same generic identifier form.
AWS: Smithy: GetPolicyStoreInput.policyStoreId -> PolicyStoreId @length min 1 max 200 @pattern ^[a-zA-Z0-9-/_]*$; ValidationException httpError 400. AWS answers 400 with message exactly "Invalid input" and fieldList [{path: "policyStoreId", message: "Invalid format."}] — again bare member name and the fixed "Invalid format." text, for an identifier that fails its own constraints.
Emulator: 400 with "1 validation error detected. Value at '/policyStoreId' failed to satisfy constraint: Member must have length less than or equal to 200" and no fieldList.
Why: as cause 5 — a malformed store identifier is reported in the wrong error vocabulary, so client error handling keyed on AWS's text or on fieldList diverges.
Fix: the GetPolicyStore identifier validation must use the generic identifier-format rejection; the distinction between the two templates belongs in one place so every operation taking a policy-store identifier agrees.
Traces: verifiedpermissions-policy-store-id-length-bound#task#6.

No open issue covers these; the three open verifiedpermissions issues concern UpdatePolicy scope replacement, an apigateway authorizer timeout, and Cedar-text budget duplication.

## Evidence
Cause 1 — CreateIdentitySource (verifiedpermissions-cognito-identity-source-create-client-id-length-bounds#task#4): status expected 400, got 400. $.message expected "1 validation error detected. Value with length 256 at '/configuration/cognitoUserPoolConfiguration/clientIds/0' failed to satisfy constraint: Member must have length between 1 and 255, inclusive", got "1 validation error detected. Value at '/configuration/cognitoUserPoolConfiguration/clientIds/0' failed to satisfy constraint: Member must have length less than or equal to 255". $.fieldList expected one entry {path: '/configuration/cognitoUserPoolConfiguration/clientIds/0', message: <same sentence>}, got None.
Cause 2 — UpdateIdentitySource (...-update-client-id-length-bounds#task#6): $.message expected "...Value with length 256 at '/updateConfiguration/cognitoUserPoolConfiguration/clientIds/0' ... between 1 and 255, inclusive", got "...Value at '/updateConfiguration/cognitoUserPoolConfiguration/clientIds/0' ... less than or equal to 255"; $.fieldList missing.
Cause 3 — IsAuthorized (verifiedpermissions-entity-type-length-limit-200#task#5): $.message expected "...Value with length 201 at '/principal/entityType' ... between 1 and 200, inclusive", got "...Value at '/principal/entityType' ... less than or equal to 200"; $.fieldList expected [{path: '/principal/entityType', message: <same>}], got None.
Cause 4 — CreatePolicy (verifiedpermissions-static-policy-description-length-bound#task#4): $.message expected "...Value with length 151 at '/definition/static/description' ... between 0 and 150, inclusive", got "...Value at '/definition/static/description' ... less than or equal to 150"; $.fieldList missing.
Cause 5 — CreatePolicyStoreAlias (verifiedpermissions-policy-store-alias-name-pattern-dot-refused-underscore-accepted#task#2): $.message expected 'Invalid input', got "1 validation error detected. Value at '/aliasName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9-/_]*$"; $.fieldList expected [{path: 'aliasName', message: 'Invalid format.'}], got None.
Cause 6 — GetPolicyStore (verifiedpermissions-policy-store-id-length-bound#task#6): $.message expected 'Invalid input', got "1 validation error detected. Value at '/policyStoreId' failed to satisfy constraint: Member must have length less than or equal to 200"; $.fieldList expected [{path: 'policyStoreId', message: 'Invalid format.'}], got None.
Model cited: ValidationException{message required, fieldList: list<ValidationExceptionField{path,message}>}; ClientId @length 1..255; EntityType @length 1..200; StaticPolicyDescription @length 0..150; Alias @length 0..150 @pattern ^[a-zA-Z0-9-/_]*$; PolicyStoreId @length 1..200.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: CreatePolicyStore, then CreateIdentitySource with configuration.cognitoUserPoolConfiguration.clientIds = [a 256-character client id] — fixture verifiedpermissions-cognito-identity-source-create-client-id-length-bounds, step task#4.
3. Cause 2: create an identity source, then UpdateIdentitySource with updateConfiguration.cognitoUserPoolConfiguration.clientIds = [a 256-character client id] — fixture verifiedpermissions-cognito-identity-source-update-client-id-length-bounds, step task#6.
4. Cause 3: IsAuthorized with principal.entityType of 201 characters — fixture verifiedpermissions-entity-type-length-limit-200, step task#5.
5. Cause 4: CreatePolicy with definition.static.description of 151 characters — fixture verifiedpermissions-static-policy-description-length-bound, step task#4.
6. Cause 5: CreatePolicyStoreAlias with an aliasName containing a '.' — fixture verifiedpermissions-policy-store-alias-name-pattern-dot-refused-underscore-accepted, step task#2.
7. Cause 6: GetPolicyStore with a policyStoreId longer than 200 characters — fixture verifiedpermissions-policy-store-id-length-bound, step task#6.
In each case compare the 400 body's `message` against AWS's template for that error class and assert `fieldList` is present with the expected path/message.
