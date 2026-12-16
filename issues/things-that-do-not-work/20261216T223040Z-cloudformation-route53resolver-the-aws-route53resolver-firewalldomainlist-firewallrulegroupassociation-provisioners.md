Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__route53resolver.deploy-firewall-domain-list-name-over-64-characters-rejected cloudformation__route53resolver.deploy-firewall-domain-list-template-arn-past-max-length-rejected cloudformation__route53resolver.deploy-firewall-domain-list-without-name-gets-stack-derived-name cloudformation__route53resolver.deploy-firewall-rule-group-association-rule-group-change-replaces-association cloudformation__route53resolver.deploy-firewall-rule-group-association-group-change-at-same-priority-rejected
Issue-Key: cloudformation__route53resolver.deploy-firewall-domain-list-name-over-64-characters-rejected|run#16|AssertionError|assert rows == want, f"validation rows {rows!r}, expected {want!r}"
Issue-Key: cloudformation__route53resolver.deploy-firewall-domain-list-template-arn-past-max-length-rejected|run#9|AssertionError|assert status == "ROLLBACK_COMPLETE", f"over-long Arn stack ended {status!r}"
Issue-Key: cloudformation__route53resolver.deploy-firewall-domain-list-without-name-gets-stack-derived-name|run#6|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__route53resolver.deploy-firewall-rule-group-association-rule-group-change-replaces-association|run#21|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Key: cloudformation__route53resolver.deploy-firewall-rule-group-association-group-change-at-same-priority-rejected|run#22|AssertionError|assert is_subsequence(refused, rows), f"Association events {rows!r} lack {refused!r}"
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# cloudformation__route53resolver: the AWS::Route53Resolver::FirewallDomainList / FirewallRuleGroupAssociation provisioners skip property-schema validation, cannot generate a resource name, and fail every immutable-property replacement

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Four net-new root causes in CloudFormation's AWS::Route53Resolver::* resource provisioners. All four are reached only because CreateStack now accepts these templates; they are distinct from the open issue 20261109T161636Z-cloudformation-route53resolver-no-aws-route53resolver-resource-type-is.md (unregistered resource types) and from 20261215T181521Z-cloudformation-route53resolver-resolver-resources-deployed-by-cloudformation-never.md (transient Resolver status), neither of which carries these checks.

Cause 1 of 4: no per-resource property-schema validation, so no VALIDATION_ERROR operation events are produced and an out-of-range property is provisioned anyway. Failing check ids: cloudformation__route53resolver.deploy-firewall-domain-list-name-over-64-characters-rejected, cloudformation__route53resolver.deploy-firewall-domain-list-template-arn-past-max-length-rejected.
AWS: the resource-type schema for AWS::Route53Resolver::FirewallDomainList bounds Name at maxLength 64 and the read-only Arn at maxLength 600 (Smithy (route53resolver): CreateFirewallDomainList.Name targets Name @length max 64; FirewallDomainList.Arn targets Arn — the CloudFormation resource schema itself is not in the Smithy model, so for the event rows this is recorded behavior only). A template whose property violates the schema is refused BEFORE the resource handler runs: the stack ends ROLLBACK_COMPLETE, the resource emits no resource events at all, and DescribeEvents returns one OperationEvents row with EventType VALIDATION_ERROR carrying ValidationName PROPERTY_VALIDATION, ValidationStatus FAILED, ValidationFailureMode FAIL, ValidationStatusReason "#/<Property>: expected maxLength: <max>, actual: <actual>" and ValidationPath "/Resources/<LogicalId>/Properties/<Property>". Fixed text: "#/", ": expected maxLength: ", ", actual: " and the path prefix "/Resources/"; the variable parts are the logical id, the property name, the schema maximum and the submitted length, all taken from the template.
Emulator: DescribeEvents returns no VALIDATION_ERROR rows at all (validation rows []). For the 65-character Name the stack does reach ROLLBACK_COMPLETE, but only because the Resolver handler refused the create after it ran — so the resource emits CREATE_FAILED/DELETE_COMPLETE events AWS does not, and no PROPERTY_VALIDATION row. For the 601-character read-only Arn the property is ignored entirely and the stack reaches CREATE_COMPLETE, creating the domain list AWS never creates.
Why: a client that reads DescribeEvents to learn WHY a deploy failed gets an empty validation report and must guess from resource events; a template with an out-of-bounds or read-only property silently deploys instead of failing, so a CDK/IaC pipeline believes an invalid stack is good.
Fix: the CloudFormation stack-operation pipeline — the pre-provisioning property validator for registered resource types and the OperationEvents projection that reports its VALIDATION_ERROR rows.
Traces: see this cause's two check ids above.

Cause 2 of 4: a FirewallDomainList declared with no Name is not given a CloudFormation-generated name, so the resource fails to create. Failing check id: cloudformation__route53resolver.deploy-firewall-domain-list-without-name-gets-stack-derived-name.
AWS: Name is not required by the resource schema; when it is absent CloudFormation generates the physical name "<stack name>-<logical id>-<12 alphanumerics>" (fixed text: the two hyphen separators; variable parts: the stack name, the logical id and a 12-character random suffix), the stack reaches CREATE_COMPLETE, Ref and Fn::GetAtt Id return the rslvr-fdl-<16 hex> id, Fn::GetAtt Arn returns arn:<partition>:route53resolver:<region>:<account>:firewall-domain-list/<id>, and Resolver lists the list under the generated name (recorded behavior only for the name template; Smithy (route53resolver) only states CreateFirewallDomainList.Name is required at the API, which is why CloudFormation must supply one).
Emulator: the Blocklist resource goes CREATE_FAILED then DELETE_COMPLETE and the stack ends ROLLBACK_COMPLETE, so nothing is created, no Outputs resolve and no name is generated.
Why: every template that omits an optional name — the normal CDK idiom — fails to deploy.
Fix: the AWS::Route53Resolver::FirewallDomainList create handler and the stack's physical-name generator.
Traces: cloudformation__route53resolver.deploy-firewall-domain-list-without-name-gets-stack-derived-name.

Cause 3 of 4: changing a FirewallRuleGroupAssociation's FirewallRuleGroupId is not performed as a replacement, so the update fails instead of completing. Failing check id: cloudformation__route53resolver.deploy-firewall-rule-group-association-rule-group-change-replaces-association.
AWS: FirewallRuleGroupId is a create-only property of AWS::Route53Resolver::FirewallRuleGroupAssociation, so an update that changes it is a REPLACEMENT: CloudFormation creates the new association first (at the free priority the template asks for), then reports the logical resource UPDATE_COMPLETE and deletes the old one — the Association logical id shows CREATE_COMPLETE, UPDATE_COMPLETE and DELETE_COMPLETE in that order and the stack ends UPDATE_COMPLETE with a new Ref; the VPC then holds exactly one association, on the new group, and the old association id answers ResourceNotFoundException "[RSLVR-02025] Can’t find the resource with ID \"<id>\"." (recorded behavior only; the replacement policy is not in the Smithy model).
Emulator: the Association resource goes UPDATE_FAILED and the stack ends UPDATE_ROLLBACK_COMPLETE, so the group change never lands.
Why: moving a VPC's DNS Firewall association to another rule group — the ordinary way to roll out a new rule group — can never be done through CloudFormation.
Fix: the AWS::Route53Resolver::FirewallRuleGroupAssociation update handler and the stack engine's create-before-delete replacement path for its create-only properties.
Traces: cloudformation__route53resolver.deploy-firewall-rule-group-association-rule-group-change-replaces-association.

Cause 4 of 4: when a FirewallRuleGroupAssociation replacement is refused by Resolver, the UPDATE_ROLLBACK does not report the restored resource. Failing check id: cloudformation__route53resolver.deploy-firewall-rule-group-association-group-change-at-same-priority-rejected.
AWS: when the replacement association is refused (here because the requested priority is still held by the old association — Resolver answers ValidationException "[RSLVR-02303] This priority is the same with another association: \"<association id>\" . Try again with another priority number." plus the trailing Trace Id clause), CloudFormation records the logical resource UPDATE_FAILED and then, during the rollback that restores the original association, a further UPDATE_COMPLETE row for that same logical id before the stack reaches UPDATE_ROLLBACK_COMPLETE.
Emulator: the Association logical id shows only CREATE_COMPLETE then UPDATE_FAILED — the rollback emits no UPDATE_COMPLETE for the restored resource, even though the stack does reach UPDATE_ROLLBACK_COMPLETE.
Why: a client that watches stack events to learn whether a rollback actually restored a resource sees no completion row and cannot distinguish a restored resource from an abandoned one.
Fix: the stack engine's update-rollback event emission for resources whose replacement failed.
Traces: cloudformation__route53resolver.deploy-firewall-rule-group-association-group-change-at-same-priority-rejected.

## Evidence
cloudformation__route53resolver.deploy-firewall-domain-list-name-over-64-characters-rejected:
  expected DescribeEvents VALIDATION_ERROR rows [('Blocklist', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '#/Name: expected maxLength: 64, actual: 65', '/Resources/Blocklist/Properties/Name')] and NO resource events for Blocklist
  actual: AssertionError: validation rows [], expected [('Blocklist', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '#/Name: expected maxLength: 64, actual: 65', '/Resources/Blocklist/Properties/Name')]

cloudformation__route53resolver.deploy-firewall-domain-list-template-arn-past-max-length-rejected:
  expected stack status ROLLBACK_COMPLETE with row ('Denylist', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '#/Arn: expected maxLength: 600, actual: 601', '/Resources/Denylist/Properties/Arn') and no domain list created
  actual: AssertionError: over-long Arn stack ended 'CREATE_COMPLETE'

cloudformation__route53resolver.deploy-firewall-domain-list-without-name-gets-stack-derived-name:
  expected CREATE_COMPLETE, physical name matching ^<stack>-Blocklist-[A-Za-z0-9]{12}$
  actual: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Blocklist', 'CREATE_FAILED'), ('Blocklist', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')]

cloudformation__route53resolver.deploy-firewall-rule-group-association-rule-group-change-replaces-association:
  expected UPDATE_COMPLETE with Association events CREATE_COMPLETE, UPDATE_COMPLETE, DELETE_COMPLETE
  actual: AssertionError: group change ended 'UPDATE_ROLLBACK_COMPLETE': [... ('Association', 'UPDATE_FAILED'), ('<stack>', 'UPDATE_ROLLBACK_COMPLETE')]

cloudformation__route53resolver.deploy-firewall-rule-group-association-group-change-at-same-priority-rejected:
  expected Association events to contain the subsequence [('Association','UPDATE_FAILED'), ('Association','UPDATE_COMPLETE')]
  actual: AssertionError: Association events [('Association', 'CREATE_COMPLETE'), ('Association', 'UPDATE_FAILED')] lack [('Association', 'UPDATE_FAILED'), ('Association', 'UPDATE_COMPLETE')]

## Steps to Reproduce
1. CreateStack with a template declaring one AWS::Route53Resolver::FirewallDomainList with Properties {Name: <65 characters>, Domains: ["example.com"]}. Wait for a terminal status, then DescribeEvents(StackName=<stack id>) and filter EventType == VALIDATION_ERROR: no row is returned (AWS returns one PROPERTY_VALIDATION/FAILED row naming /Resources/<LogicalId>/Properties/Name) and the Blocklist resource carries CREATE_FAILED/DELETE_COMPLETE events AWS does not emit.
2. CreateStack with the same resource type and Properties {Name: <name>, Arn: <601-character well-formed ARN>, Domains: [...]}: the stack reaches CREATE_COMPLETE and the domain list exists, where AWS reaches ROLLBACK_COMPLETE with a PROPERTY_VALIDATION row on /Resources/<LogicalId>/Properties/Arn and creates nothing.
3. CreateStack with the same resource type and Properties {Domains: ["example.com"]} only (no Name), with Outputs Ref/GetAtt Id/GetAtt Arn: the resource goes CREATE_FAILED and the stack rolls back, where AWS creates the list under the generated name <stack>-<logical id>-<12 alphanumerics>.
4. CreateStack with two AWS::Route53Resolver::FirewallRuleGroup resources and one AWS::Route53Resolver::FirewallRuleGroupAssociation bound to the first group at Priority 200 in a VPC; wait for CREATE_COMPLETE. UpdateStack with the same template pointing the association at the second group at Priority 300: the Association goes UPDATE_FAILED and the stack ends UPDATE_ROLLBACK_COMPLETE, where AWS replaces the association and ends UPDATE_COMPLETE.
5. Repeat step 4 but change the group while keeping Priority 200 (the priority the old association still holds): the stack correctly ends UPDATE_ROLLBACK_COMPLETE, but the Association logical id never receives the rollback UPDATE_COMPLETE event AWS emits after its UPDATE_FAILED.
6. Replay: run_behavioral_suite and re-run the five checks in trace_ids.
