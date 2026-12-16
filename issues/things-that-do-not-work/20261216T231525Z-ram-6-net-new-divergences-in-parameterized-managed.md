Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ram.create-permission-template-parameter-type-outside-enum-rejected ram.permission-versions-keep-their-own-template-parameter-declarations ram.get-permission-incomplete-template-values-rejected ram.get-permission-preview-leaves-stored-template-unchanged ram.empty-template-parameter-value-rejected ram.string-template-parameter-given-two-values-rejected ram.share-after-new-permission-version-binds-the-new-default ram.replaced-template-values-show-in-share-permission-listings ram.associate-second-permission-for-resource-type-without-replace-rejected ram.delete-default-or-only-permission-version-rejected
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram.create-permission-template-parameter-type-outside-enum-rejected|run#2|AssertionError|assert declared == [("team", allowed)], (
Issue-Key: ram.permission-versions-keep-their-own-template-parameter-declarations|run#5|AssertionError|assert _declared(first) == _triples(_V1_DECL), (
Issue-Key: ram.get-permission-incomplete-template-values-rejected|run#6|AssertionError|assert ok["Condition"] == {"StringEquals": {"aws:PrincipalTag/squad": "blue",
Issue-Key: ram.get-permission-preview-leaves-stored-template-unchanged|run#5|AssertionError|assert first == {"aws:PrincipalTag/unit": ["amber", "birch"]}, (
Issue-Key: ram.empty-template-parameter-value-rejected|_refused#9|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded and returned {got!r}")
Issue-Key: ram.string-template-parameter-given-two-values-rejected|_refused#9|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded and returned {got!r}")
Issue-Key: ram.share-after-new-permission-version-binds-the-new-default|run#12|AssertionError|assert before == ("1", True, {"division": ["north"]}), (
Issue-Key: ram.replaced-template-values-show-in-share-permission-listings|_until#12|Timeout|time.sleep(2)
Issue-Key: ram.associate-second-permission-for-resource-type-without-replace-rejected|run#9|AssertionError|assert (code, message) == ("InvalidParameterException", expected), (
Issue-Key: ram.delete-default-or-only-permission-version-rejected|run#5|AssertionError|assert only == ("OperationNotPermittedException", _IS_DEFAULT), (
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# ram: 6 net-new divergences in parameterized managed permissions — declarations dropped, previews unrendered, share template values unvalidated and unreported, and two refusal messages reworded

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePermission

## Description
Six distinct root causes in the RAM crate's customer-managed-permission surface. All six are grounded in failing behavioral checks listed under the `ram` service heading. Note: the open issue 20261216T215252Z-ram-ssm-2-net-new-divergences-createpermission-drops.md describes a related drop of permissionTemplateParameters, but its replay keys cover only the two ram__ssm checks; it does not carry any of the check ids below, so these are filed here.

Cause 1 of 6: CreatePermission does not persist permissionTemplateParameters, so no read reports the declarations.
AWS: Smithy: CreatePermission.permissionTemplateParameters targets PermissionTemplateParameterDeclarationList with @length min 0 max 100; GetPermission returns ResourceSharePermissionDetail and ListPermissionVersions returns the per-version summaries. Recorded behavior: a permission created declaring a parameter (name/type/description, type STRING or STRING_LIST) is read back from GetPermission with that declaration present under permissionTemplateParameters, and each permission VERSION keeps the declarations it was created with.
Emulator: GetPermission reports permissionTemplateParameters as an empty list for a permission created with type 'STRING' (and 'STRING_LIST'); ListPermissionVersions reports version 1 declaring nothing.
Why: a consumer cannot discover which values a parameterized permission requires, and every downstream rendering and validation path (causes 2, 3 and 4 below) has nothing to work from.
Fix: the CreatePermission handler and the permission/permission-version state that GetPermission and ListPermissionVersions read.
Traces: ram.create-permission-template-parameter-type-outside-enum-rejected, ram.permission-versions-keep-their-own-template-parameter-declarations.

Cause 2 of 6: GetPermission with permissionTemplateParameters does not render the policy template's placeholders.
AWS: Smithy: GetPermission.permissionTemplateParameters targets PermissionTemplateParameterInputList; errors include InvalidParameterException (400). Recorded behavior: supplying a value for every declared parameter returns the permission policy with each @{name} occurrence substituted — a STRING parameter renders as the single scalar value, a STRING_LIST as the list of values, and placeholders in a condition KEY are substituted as well — while the STORED template keeps its @{...} form. A preview that omits a declared name or names an undeclared one is refused 400 InvalidParameterException with the message "The specified managed permission template parameter names do not match for <permissionArn>" (fixed text plus the permissionArn from the request); giving a STRING parameter more than one value is refused 400 InvalidParameterException "Parameter '<name>' is declared as STRING and must contain exactly one value, but <n> values were provided." (fixed text; <name> is the parameter name from the request and <n> the count of values supplied).
Emulator: the preview returns the raw stored template: the complete value set renders Condition {'StringEquals': {'aws:PrincipalTag/squad': '@{squads}', 'aws:PrincipalTag/tier': '@{tier}'}}, and a key-placeholder template renders {'aws:PrincipalTag/@{tagkey}': ['@{teams}']} — the supplied values are ignored rather than substituted.
Why: a caller previewing the policy a share will grant is handed an unresolvable @{...} condition, so it cannot verify what access it is about to grant, and the refusal paths that guard an incomplete or wrong value set never fire.
Fix: the GetPermission handler's template-rendering step and its validation of the supplied value set against the permission's declarations.
Traces: ram.get-permission-incomplete-template-values-rejected, ram.get-permission-preview-leaves-stored-template-unchanged.

Cause 3 of 6: CreateResourceShare does not validate the VALUES supplied for a permission's declared template parameters.
AWS: Smithy: CreateResourceShare.permissionTemplateParameters targets PermissionArnAndTemplateParametersList; InvalidParameterException (400) is modeled. Recorded behavior: an empty-string value for a declared parameter is refused HTTP 400 InvalidParameterException with "Empty or null value is not allowed for template parameter: <name>. All values must be non-empty strings." (fixed text; <name> is the declared parameter name from the request), and more than one value for a parameter declared STRING is refused 400 InvalidParameterException "Parameter '<name>' is declared as STRING and must contain exactly one value, but <n> values were provided." (fixed text; <name> and <n> come from the request). In both cases no share is created and no share exists under the requested name; the same request with a well-formed value set is accepted.
Emulator: both requests succeed with HTTP 200 and return a resourceShareArn, leaving a live share.
Why: shares are created whose managed permission binds an empty or multi-valued condition value, granting access on a condition that cannot match as intended — and the caller is never told its value set was invalid.
Fix: the CreateResourceShare handler's validation of permissionTemplateParameters against the referenced permission's declarations (emptiness and per-type arity).
Traces: ram.empty-template-parameter-value-rejected, ram.string-template-parameter-given-two-values-rejected.

Cause 4 of 6: share-scoped listings never report the template values bound to a share's permission.
AWS: Smithy: ListResourceSharePermissions returns ResourceSharePermissionList; the share-attachment record carries the permission's bound template values. Recorded behavior: after a share is created (or its permission replaced) with permissionTemplateParameters, both ListResourceSharePermissions and ListPermissionAssociations report, for that permission on that share, the parameter names with the values the share bound, and a replace changes what both listings report.
Emulator: both listings report the permission with no template values at all — the first share binds (version '1', default True, values {}) where the bound value set was expected, and the poll waiting for the share's listed values never settles, so the check is cut off by its 60s budget at its first read.
Why: a consumer cannot see which values a share actually bound, so it cannot tell which principals the share grants, and a replace of those values is unobservable.
Fix: the ListResourceSharePermissions and ListPermissionAssociations serializers and the share-permission state that records the bound values.
Traces: ram.share-after-new-permission-version-binds-the-new-default, ram.replaced-template-values-show-in-share-permission-listings.

Cause 5 of 6: the AssociateResourceSharePermission refusal for a second permission on the same resource type is worded by the emulator, not by AWS.
AWS: Smithy: AssociateResourceSharePermission errors include InvalidParameterException (400). Recorded behavior: associating a second managed permission for a resource type the share already has one for, without replace, is refused HTTP 400 InvalidParameterException with "The permission <alreadyAssociatedPermissionArn> is associated. Multiple permissions per resource type is not supported yet." — fixed text, with the ARN of the permission already on the share taken from state.
Emulator: the code is right but the message is "Resource share <shareArn> already has permission <permissionArn> associated for resource type <resourceType>. Set replace to true to replace it." — different fixed text, and it names the share ARN and resource type AWS does not mention while omitting AWS's "Multiple permissions per resource type is not supported yet." sentence.
Why: clients and tests that match on RAM's refusal text (or surface it to operators) see a message AWS never emits.
Fix: the AssociateResourceSharePermission handler's conflict-refusal message.
Traces: ram.associate-second-permission-for-resource-type-without-replace-rejected.

Cause 6 of 6: the DeletePermissionVersion default-version refusal is worded by the emulator, not by AWS.
AWS: Smithy: DeletePermissionVersion errors include OperationNotPermittedException (400). Recorded behavior: deleting the only version, or the current default version, of a customer managed permission is refused HTTP 400 OperationNotPermittedException with the fixed text "The specified permission version is currently the default version. Set another version of this permission as default version and try again. If deleting all versions of a permission, use DeletePermission." — the message has no variable parts.
Emulator: the code is right but the message is "Version <n> is the default version of permission <permissionArn>. You can't delete the default version for a customer managed permission. Use SetDefaultPermissionVersion to set a different version as the default first." — emulator-authored text that interpolates the version number and permission ARN AWS's message does not carry.
Why: a client keying on RAM's documented refusal sentence does not recognise the answer, and the remedy it names (SetDefaultPermissionVersion only) omits AWS's DeletePermission guidance.
Fix: the DeletePermissionVersion handler's default-version guard message.
Traces: ram.delete-default-or-only-permission-version-rejected.

## Evidence
Cause 1 — AssertionError: GetPermission declares [] for a permission created with type 'STRING'; AssertionError: version 1 declares [], expected [('owners', 'STRING_LIST', 'owner tag values granted read')].
Cause 2 — AssertionError: the complete value set rendered {'StringEquals': {'aws:PrincipalTag/squad': '@{squads}', 'aws:PrincipalTag/tier': '@{tier}'}} (expected squad=blue, tier=gold); AssertionError: the first preview rendered {'aws:PrincipalTag/@{tagkey}': ['@{teams}']} (expected {'aws:PrincipalTag/unit': ['amber', 'birch']}).
Cause 3 — AssertionError: expected a refusal, the call succeeded and returned 'arn:aws:ram:<region>:<account>:resource-share/<uuid>' for an empty value, expected ('InvalidParameterException', "Empty or null value is not allowed for template parameter: costcenter. All values must be non-empty strings."); same success for two values on a STRING parameter, expected ('InvalidParameterException', "Parameter 'owner' is declared as STRING and must contain exactly one value, but 2 values were provided.").
Cause 4 — AssertionError: the first share binds ('1', True, {}), expected version 1 as default with the bound values; and "Check timed out after 60.0s" while polling ListResourceSharePermissions for the share's listed template values.
Cause 5 — AssertionError: associating a second ssm:Parameter permission without replace gave 'InvalidParameterException': 'Resource share <shareArn> already has permission <permArn> associated for resource type ssm:Parameter. Set replace to true to replace it.'; expected 'The permission <permArn> is associated. Multiple permissions per resource type is not supported yet.'
Cause 6 — AssertionError: deleting the only version gave ('OperationNotPermittedException', "Version 1 is the default version of permission <permArn>. You can't delete the default version for a customer managed permission. Use SetDefaultPermissionVersion to set a different version as the default first."); expected the fixed sentence "The specified permission version is currently the default version. Set another version of this permission as default version and try again. If deleting all versions of a permission, use DeletePermission."

## Steps to Reproduce
1. Cause 1: ram.create_permission(name=<n>, resourceType='ssm:Parameter', policyTemplate=<policy with an @{team} condition>, permissionTemplateParameters=[{'name':'team','type':'STRING','description':<d>}]) then ram.get_permission(permissionArn=<arn>) and read permission.permissionTemplateParameters; also ram.list_permission_versions(permissionArn=<arn>).
2. Cause 2: for a permission declaring squads (STRING_LIST) and tier (STRING), ram.get_permission(permissionArn=<arn>, permissionTemplateParameters=[{'name':'squads','values':['blue']},{'name':'tier','values':['gold']}]) and inspect the returned policy's Condition; then repeat omitting 'tier', and with an undeclared name.
3. Cause 3: ram.create_resource_share(name=<n>, permissionArns=[<arn>], permissionTemplateParameters=[{'permissionArn':<arn>,'permissionTemplateParameters':[{'name':'costcenter','values':['']}]}]); and the same with two values for a parameter declared STRING.
4. Cause 4: create a share supplying permissionTemplateParameters, then ram.list_resource_share_permissions(resourceShareArn=<share>) and ram.list_permission_associations and read each permission's permissionTemplateParameters; replace with ram.associate_resource_share_permission(..., replace=True, permissionTemplateParameters=[...]) and re-read.
5. Cause 5: create a share with permission A for ssm:Parameter, then ram.associate_resource_share_permission(resourceShareArn=<share>, permissionArn=<B>) with no replace.
6. Cause 6: ram.create_permission(...) then ram.delete_permission_version(permissionArn=<arn>, permissionVersion=1).
Re-replay every check id in trace_ids.
