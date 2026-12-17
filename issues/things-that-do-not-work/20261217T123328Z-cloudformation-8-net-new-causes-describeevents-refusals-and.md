Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.describe-events-bare-change-set-name-without-stack-rejected cloudformation.describe-events-deleted-stack-name-rejected-while-id-answers cloudformation.describe-events-operation-id-of-another-stack-rejected cloudformation.deactivate-enabled-hook-deprecates-it-and-drops-its-configuration cloudformation.control-hook-warn-finding-is-a-hook-row-not-a-validation-event cloudformation.register-type-module-keeps-schema-but-drops-role-and-logging-settings cloudformation.list-generated-templates-summary-agrees-with-describe cloudformation.changeset-resource-renamed-change-set-name-replaces-the-change-set
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation.describe-events-bare-change-set-name-without-stack-rejected|run#12|AssertionError|assert message == "StackName must be specified if ChangeSetName is not specified as an ARN.", (
Issue-Key: cloudformation.describe-events-deleted-stack-name-rejected-while-id-answers|run#12|AssertionError|assert message.startswith("Stack: ") and message.endswith(" does not exist"), (
Issue-Key: cloudformation.describe-events-operation-id-of-another-stack-rejected|_refusal#8|AssertionError|raise AssertionError(f"expected a refusal, but the call answered {answer!r}")
Issue-Key: cloudformation.deactivate-enabled-hook-deprecates-it-and-drops-its-configuration|_refusal#22|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: cloudformation.control-hook-warn-finding-is-a-hook-row-not-a-validation-event|run#27|AssertionError|assert shape == {"PlainQueue": ("HOOK_COMPLETE_FAILED", "WARN"),
Issue-Key: cloudformation.register-type-module-keeps-schema-but-drops-role-and-logging-settings|run#37|AssertionError|assert "ExecutionRoleArn" not in described, "DescribeType reports an ExecutionRoleArn for a module"
Issue-Key: cloudformation.list-generated-templates-summary-agrees-with-describe|run#6|AssertionError|assert re.fullmatch(shape, template_id), (
Issue-Key: cloudformation.changeset-resource-renamed-change-set-name-replaces-the-change-set|_until#5|AssertionError|raise AssertionError(f"{what} still {value!r} at the deadline")
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# CloudFormation: 8 net-new causes — DescribeEvents refusals and wording, deactivated-hook configuration, hook findings, module DescribeType, generated-template id and a change-set-resource stack that never settles

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEvents

## Description
Eight further net-new root causes in CloudFormation, each grounded in a failing behavioral check of this suite and independent of the others. All eight must be closed before submitting.

Cause 1 of 8: DescribeEvents with a bare ChangeSetName and no StackName is refused with the wrong message.
AWS: ValidationError (HTTP 400, Sender) with the message exactly `StackName must be specified if ChangeSetName is not specified as an ARN.` — fixed text, no variable part.
Emulator: the code is right but the message appends the name — `StackName must be specified if ChangeSetName is not specified as an ARN: [<change-set-name>]`.
Why: a client matching AWS's refusal text (or a test asserting it) does not recognise the error.
Fix: the DescribeEvents handler's input validation message.
Traces: cloudformation.describe-events-bare-change-set-name-without-stack-rejected

Cause 2 of 8: DescribeEvents refuses a deleted stack's NAME with the id-form message.
AWS: ValidationError whose message is `Stack: <name> does not exist` when a deleted stack is addressed by name (its StackId still answers). The fixed text is "Stack: " + the requested name + " does not exist".
Emulator: `Stack with id <name> does not exist` — the wording used for id lookups.
Why: clients distinguish "deleted but addressable by id" from "never existed" by this wording.
Fix: the not-found path of the DescribeEvents/stack-resolution handler — pick the message form from how the stack was addressed.
Traces: cloudformation.describe-events-deleted-stack-name-rejected-while-id-answers

Cause 3 of 8: DescribeEvents accepts another stack's OperationId and answers an empty list.
AWS: an OperationId that does not belong to the named stack is refused (ValidationError, HTTP 400); an empty OperationEvents list is never a stand-in for "not yours".
Emulator: the call succeeds with `{'OperationEvents': []}` (HTTP 200).
Why: a client polling the wrong stack's operation sees "no events" and concludes the operation finished with nothing to report.
Fix: operation-id ownership validation in the DescribeEvents handler.
Traces: cloudformation.describe-events-operation-id-of-another-stack-rejected

Cause 4 of 8: SetTypeConfiguration still succeeds for a hook that DeactivateType deprecated.
AWS: deactivating an activated hook deprecates the type and drops its configuration; a later SetTypeConfiguration for it is refused (TypeNotFoundException).
Emulator: the call returns a ConfigurationArn (HTTP 200) — `{'ConfigurationArn': 'arn:aws:cloudformation:<region>:<account>:type-configuration/hook/<hook>/default'}`.
Why: a deactivated hook keeps accepting configuration, so a client cannot tell an active hook from a deactivated one.
Fix: DeactivateType state handling plus the type-exists check in the SetTypeConfiguration handler.
Traces: cloudformation.deactivate-enabled-hook-deprecates-it-and-drops-its-configuration

Cause 5 of 8: a hook WARN finding is not recorded as a hook invocation row.
AWS: a hook that returns a WARN finding produces a hook row in the stack's event/hook results (not a validation event), so the invocation is visible per target.
Emulator: no hook rows at all — the per-target mapping is empty (`hook rows per queue: {}`).
Why: a client cannot audit which hooks ran or what they reported; warnings vanish.
Fix: hook invocation recording in the provisioning path (hook results surfaced by DescribeStackEvents/hook result APIs).
Traces: cloudformation.control-hook-warn-finding-is-a-hook-row-not-a-validation-event

Cause 6 of 8: DescribeType reports an ExecutionRoleArn for a MODULE.
AWS: RegisterType for a module keeps the schema but drops execution-role and logging settings; DescribeType for a module returns no ExecutionRoleArn and no LoggingConfig.
Emulator: DescribeType reports an ExecutionRoleArn for the registered module.
Why: a client reading the registry believes a module runs under a role it does not have, and round-tripping the description re-submits a field AWS refuses for modules.
Fix: the RegisterType/DescribeType handlers for the MODULE type kind.
Traces: cloudformation.register-type-module-keeps-schema-but-drops-role-and-logging-settings

Cause 7 of 8: ListGeneratedTemplates' GeneratedTemplateId is not the generated-template ARN.
AWS: the summaries returned by ListGeneratedTemplates carry the same GeneratedTemplateId ARN that DescribeGeneratedTemplate accepts and returns (arn:<partition>:cloudformation:<region>:<account>:generatedtemplate/<uuid>).
Emulator: the id in the listing is not that ARN, so the listing and the describe disagree.
Why: a client that lists then describes cannot resolve its own templates.
Fix: the ListGeneratedTemplates serializer / generated-template identifier minting.
Traces: cloudformation.list-generated-templates-summary-agrees-with-describe

Cause 8 of 8: a stack whose change-set resource is renamed never reaches a terminal status.
AWS: renaming the ChangeSetName of a change-set resource replaces the change set and the stack settles (CREATE_COMPLETE / UPDATE_COMPLETE).
Emulator: the stack is still `CREATE_IN_PROGRESS` when the check's deadline expires — it never settles.
Why: any client waiting on the stack hangs, and the replacement semantics cannot be observed at all.
Fix: the AWS::CloudFormation::ChangeSet provisioner / stack settling path.
Traces: cloudformation.changeset-resource-renamed-change-set-name-replaces-the-change-set

## Evidence
Failing checks under the suite's `### cloudformation` heading, none marked ALREADY FILED or OWNED:
1. `AssertionError: unexpected message for a bare change set name: 'StackName must be specified if ChangeSetName is not specified as an ARN: [<change-set-name>]'` — the check asserts the message equals `StackName must be specified if ChangeSetName is not specified as an ARN.`
2. `AssertionError: a deleted stack's name must be refused as 'Stack: <name> does not exist'; got 'Stack with id <name> does not exist'`.
3. `AssertionError: expected a refusal, but the call answered {'OperationEvents': []}`.
4. `AssertionError: the call was expected to be refused but returned {'ConfigurationArn': 'arn:aws:cloudformation:<region>:<account>:type-configuration/hook/<hook>/default', 'HTTPStatusCode': 200 ...}`.
5. `AssertionError: hook rows per queue: {}`.
6. `AssertionError: DescribeType reports an ExecutionRoleArn for a module`.
7. `AssertionError: GeneratedTemplateId is not a generatedTemplate ARN: '<masked id>'`.
8. `AssertionError: stack <name> still 'CREATE_IN_PROGRESS' at the deadline`.
Names, ids, regions and accounts above are per-run values; the fixed text of each message is the requirement.

## Steps to Reproduce
Boot the emulator and replay the suite. Individually:
1. cloudformation describe-events --change-set-name <bare name> (no --stack-name) -> expect ValidationError 'StackName must be specified if ChangeSetName is not specified as an ARN.'
2. Create a stack, delete it, then describe-events by NAME -> expect 'Stack: <name> does not exist' while the StackId still answers.
3. describe-events --stack-name A --operation-id <operation of stack B> -> expect a ValidationError, not an empty OperationEvents list.
4. ActivateType a hook, SetTypeConfiguration, DeactivateType, then SetTypeConfiguration again -> expect TypeNotFoundException.
5. Deploy a stack guarded by a hook that returns a WARN finding -> expect a hook row per target.
6. RegisterType a MODULE with an execution role and logging config, then DescribeType -> expect no ExecutionRoleArn/LoggingConfig.
7. CreateGeneratedTemplate, then ListGeneratedTemplates and DescribeGeneratedTemplate -> expect the same ARN-form id.
8. Deploy a stack containing an AWS::CloudFormation::ChangeSet resource and rename its ChangeSetName -> expect the stack to settle.
