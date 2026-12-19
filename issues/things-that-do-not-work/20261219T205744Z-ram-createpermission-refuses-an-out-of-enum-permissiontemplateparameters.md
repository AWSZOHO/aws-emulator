Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ram.create-permission-template-parameter-type-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram.create-permission-template-parameter-type-outside-enum-rejected|run#3|AssertionError|assert msg in allowed_msgs, f"type {bad!r} was refused with message {msg!r}"
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 1800ed93454f9c6b96fd3db74bb18b9d3bc64cef

# ram CreatePermission refuses an out-of-enum permissionTemplateParameters type with the generic framework constraint sentence instead of AWS's "Parameter '<name>' has invalid type '<type>'. Allowed types: [STRING, STRING_LIST]"

> _Note: this issue was identified against the code base at commit `1800ed93454f9c6b96fd3db74bb18b9d3bc64cef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePermission

## Description
RAM's CreatePermission does refuse a template-parameter declaration typed outside the modeled enum with the right error code, but the message it carries is the emulator framework's generic shape-constraint sentence (complete with an internal member path) rather than the per-parameter sentence AWS words for this refusal. 1 cause.

Cause 1 of 1: CreatePermission permissionTemplateParameters[].type outside STRING / STRING_LIST (failing check ram.create-permission-template-parameter-type-outside-enum-rejected).
AWS: Smithy CreatePermission.permissionTemplateParameters targets PermissionTemplateParameterDeclarationList (@length min 0 max 100); each PermissionTemplateParameterDeclaration has members name, type (target PermissionTemplateParameterType, an enum whose only values are STRING and STRING_LIST) and description. CreatePermission models InvalidParameterException (awsQueryError InvalidParameter, httpError 400, "The operation failed because a parameter you specified isn't valid") and models no ValidationException at all. Recorded behavior: a declaration whose type is outside that set — including a case variant of an accepted value such as 'string' — is refused 400 InvalidParameterException with the message "Parameter '<parameterName>' has invalid type '<type>'. Allowed types: [STRING, STRING_LIST]". Fixed text of that template: "Parameter '", "' has invalid type '", "'. Allowed types: [" and "]"; the variable parts are the declaration's own name member and its rejected type value, both taken verbatim from the request, plus the accepted-value list taken from the enum (the recording accepts either order of STRING / STRING_LIST, so the set's order is not fixed). Nothing else in the message comes from a single run.
Emulator: the error code is RAM's InvalidParameterException (that part matches), but the message is the framework template "1 validation error detected: Value '<type>' at 'permissionTemplateParameters.<n>.member.type' failed to satisfy constraint: Member must satisfy enum value set: [STRING, STRING_LIST]" — e.g. for type 'NUMBER' it answered "1 validation error detected: Value 'NUMBER' at 'permissionTemplateParameters.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [STRING, STRING_LIST]". It names neither the declaration's name ('team' in the check) nor AWS's rule, and it leaks a synthetic member path ('permissionTemplateParameters.1.member.type') that AWS never emits — note the index is 1-based and carries an extra '.member' segment, so it does not even address the offending list element the way a client could act on.
Why: the refusal is correct in class, so a client that only switches on the code is unaffected; but anything that surfaces or parses RAM's guidance — a console/CLI operator reading why the create failed, or a caller extracting which declared parameter is at fault so it can fix that one entry in a multi-parameter list — gets no parameter name and an invented member path instead of the rule AWS states. In a request declaring several parameters the caller cannot tell from the message which declaration AWS objected to.
Fix: CreatePermission's input validation in the ram crate's permission handler — validate each permissionTemplateParameters entry's type before the generic shape-constraint layer runs, and raise InvalidParameterException with the per-parameter sentence above, interpolating that declaration's name and the rejected type value.

Not covered by an open issue: '20261218T020231Z-ram-refusal-error-codes-and-messages-diverge-from.md' covers RAM refusal codes/messages on other members (CreatePermission's *name* grammar and length, GetResourceShares/ListPermissions enum filters, GetPermission not-found text) and does not carry this member or this check; '20261216T215252Z-ram-ssm-2-net-new-divergences-createpermission-drops.md' covers CreatePermission dropping permissionTemplateParameters from the stored/returned permission, which is a different defect (here the declarations are accepted and read back correctly for STRING and STRING_LIST — the check passed those steps).

Traces: ram.create-permission-template-parameter-type-outside-enum-rejected.

## Evidence
Failing check ram.create-permission-template-parameter-type-outside-enum-rejected [mismatch]:
AssertionError: type 'NUMBER' was refused with message "1 validation error detected: Value 'NUMBER' at 'permissionTemplateParameters.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [STRING, STRING_LIST]"

CreatePermission(name=<unique>, resourceType='ssm:Parameter', policyTemplate=<@{team} condition template>, permissionTemplateParameters=[{name:'team', type:'NUMBER', description:'Team tag value of the principals allowed to read'}]):
  expected: 400, Error.Code 'InvalidParameterException', Error.Message "Parameter 'team' has invalid type 'NUMBER'. Allowed types: [STRING, STRING_LIST]" (or the same sentence with the two allowed types in the other order).
  actual:   400, Error.Code 'InvalidParameterException' (matches), Error.Message "1 validation error detected: Value 'NUMBER' at 'permissionTemplateParameters.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [STRING, STRING_LIST]".
The check's earlier steps passed: creates with type STRING and STRING_LIST are accepted, GetPermission reads back [('team', <type>)] and status ATTACHABLE. The check stopped at the first bad type, so the second bad value ('string', a case variant) and the subsequent GetPermission-of-a-refused-ARN assertion were never reached.

## Steps to Reproduce
1. ram CreatePermission with name=<any valid name>, resourceType='ssm:Parameter', a policyTemplate referencing the placeholder @{team}, and permissionTemplateParameters=[{"name":"team","type":"NUMBER","description":"Team tag value of the principals allowed to read"}].
2. Observe the 400 refusal: the code is InvalidParameterException as AWS answers, but the message is "1 validation error detected: Value 'NUMBER' at 'permissionTemplateParameters.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [STRING, STRING_LIST]" instead of "Parameter 'team' has invalid type 'NUMBER'. Allowed types: [STRING, STRING_LIST]".
3. Repeat with type='string' (a case variant of an accepted value) — the same generic sentence is produced where AWS names the parameter and the allowed types.
4. For contrast, the same declaration typed STRING or STRING_LIST is accepted and read back by GetPermission.
