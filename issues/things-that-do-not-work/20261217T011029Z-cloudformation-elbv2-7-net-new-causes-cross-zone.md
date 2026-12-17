Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2.cfn-ip-target-in-all-zones-blocks-cross-zone-off-rejected cloudformation__elbv2.deploy-target-group-cross-zone-off-with-all-zone-target-rejected cloudformation__elbv2.deploy-elbv2-custom-named-load-balancer-scheme-change-rejected-type-change-kept-name cloudformation__elbv2.deploy-elbv2-load-balancer-type-change-replaces-and-deletes-original cloudformation__elbv2.deploy-listener-certificate-getatt-id-rejected cloudformation__elbv2.deploy-listener-certificate-listener-arn-change-moves-certificate-to-new-listener cloudformation__elbv2.deploy-listener-rule-template-rule-arn-ignored-service-mints-arn cloudformation__elbv2.deploy-listener-template-listener-arn-rejected
Issue-Key: cloudformation__elbv2.cfn-ip-target-in-all-zones-blocks-cross-zone-off-rejected|expect_error#18|AssertionError|raise AssertionError(f"expected {code} but the call succeeded: {result!r}")
Issue-Key: cloudformation__elbv2.deploy-target-group-cross-zone-off-with-all-zone-target-rejected|expect_error#16|AssertionError|raise AssertionError(f"expected {code} but the call succeeded: {result!r}")
Issue-Key: cloudformation__elbv2.deploy-elbv2-custom-named-load-balancer-scheme-change-rejected-type-change-kept-name|run#20|AssertionError|assert status == "UPDATE_COMPLETE", f"a Type change under the same Name ended {status!r}: {rows!r}"
Issue-Key: cloudformation__elbv2.deploy-elbv2-load-balancer-type-change-replaces-and-deletes-original|until#17|Timeout|time.sleep(2)
Issue-Key: cloudformation__elbv2.deploy-listener-certificate-getatt-id-rejected|expect_error#8|AssertionError|raise AssertionError(f"expected {code} but the call succeeded: {result!r}")
Issue-Key: cloudformation__elbv2.deploy-listener-certificate-listener-arn-change-moves-certificate-to-new-listener|run#20|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Key: cloudformation__elbv2.deploy-listener-rule-template-rule-arn-ignored-service-mints-arn|run#15|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Key: cloudformation__elbv2.deploy-listener-template-listener-arn-rejected|run#19|AssertionError|assert got == _REFUSED, f"handler reason {got!r}, expected {_REFUSED!r}"
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# cloudformation__elbv2: 7 net-new causes — cross-zone/all-zone target validation missing, load balancer Type/Name replacement fails, ListenerCertificate and ListenerRule template handling wrong

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Seven independent root causes where CloudFormation drives ELBv2 resources.

Cause 1 of 7: cross-zone load balancing cannot be turned off while an all-zone / IP target exists, but the emulator accepts it.
  AWS:      Smithy: ModifyTargetGroupAttributes models InvalidConfigurationRequestException (awsQueryError InvalidConfigurationRequest, HTTP 400). Setting 'load_balancing.cross_zone.enabled' = 'false' on a target group holding an IP target registered in all zones is refused with that error; the attribute keeps its previous value.
  Emulator: returns HTTP 200 and echoes the full attribute list with 'load_balancing.cross_zone.enabled' = 'false'.
  Why:      a target group is left in a configuration AWS rejects; traffic distribution silently differs from what the template asked for, and the stack reports success where AWS fails it.
  Fix:      ModifyTargetGroupAttributes validation — cross-reference registered targets' zones before accepting cross_zone.enabled=false.
  Traces:   cloudformation__elbv2.cfn-ip-target-in-all-zones-blocks-cross-zone-off-rejected, cloudformation__elbv2.deploy-target-group-cross-zone-off-with-all-zone-target-rejected

Cause 2 of 7: changing a custom-named load balancer's Type fails the update instead of replacing it.
  AWS:      recorded behavior only. AWS::ElasticLoadBalancingV2::LoadBalancer's Type is a replacement property: changing it under the same Name replaces the resource (keeping the name) and the stack reaches UPDATE_COMPLETE, while a Scheme change is rejected.
  Emulator: the Type change ends UPDATE_ROLLBACK_COMPLETE with the Balancer resource UPDATE_FAILED.
  Why:      a legitimate template change is unusable; the stack rolls back and the caller cannot migrate an ALB to an NLB.
  Fix:      the CloudFormation resource handler for AWS::ElasticLoadBalancingV2::LoadBalancer — replacement semantics for Type, including releasing the old name before creating the replacement.
  Traces:   cloudformation__elbv2.deploy-elbv2-custom-named-load-balancer-scheme-change-rejected-type-change-kept-name

Cause 3 of 7: a load balancer Type change that should replace and delete the original never settles.
  AWS:      recorded behavior only. The recorded run completes the replacement and deletes the original balancer within budget.
  Emulator: the check exhausts its 60 s budget and is killed — the stack never reaches a terminal state.
  Why:      the caller's update hangs rather than failing or succeeding, which no retry strategy can resolve.
  Fix:      the same LoadBalancer resource handler's replace-and-delete path and its stack state transitions.
  Traces:   cloudformation__elbv2.deploy-elbv2-load-balancer-type-change-replaces-and-deletes-original

Cause 4 of 7: a Fn::GetAtt of an unsupported attribute on AWS::ElasticLoadBalancingV2::ListenerCertificate is accepted.
  AWS:      recorded behavior only. AWS::ElasticLoadBalancingV2::ListenerCertificate exposes no readable 'Id' attribute, so CreateChangeSet on a template whose Fn::GetAtt names it is refused with code ValidationError.
  Emulator: CreateChangeSet returns HTTP 200 with Status CREATE_COMPLETE and ExecutionStatus AVAILABLE, listing Add changes for the Attach and Tls resources.
  Why:      an invalid template is accepted; the error surfaces (if at all) at execute time rather than at change-set creation, where AWS catches it.
  Fix:      the CloudFormation template validator's resource-attribute table for AWS::ElasticLoadBalancingV2::ListenerCertificate.
  Traces:   cloudformation__elbv2.deploy-listener-certificate-getatt-id-rejected

Cause 5 of 7: changing a ListenerCertificate's ListenerArn fails instead of moving the certificate.
  AWS:      recorded behavior only. Updating AWS::ElasticLoadBalancingV2::ListenerCertificate's ListenerArn moves the certificate to the new listener and the stack reaches UPDATE_COMPLETE.
  Emulator: the update ends UPDATE_ROLLBACK_COMPLETE with the 'Extra' certificate resource UPDATE_FAILED.
  Why:      certificates cannot be re-pointed through CloudFormation; the stack rolls back and the caller is stuck.
  Fix:      the ListenerCertificate resource handler's update (replacement) path.
  Traces:   cloudformation__elbv2.deploy-listener-certificate-listener-arn-change-moves-certificate-to-new-listener

Cause 6 of 7: a template that carries RuleArn on AWS::ElasticLoadBalancingV2::ListenerRule fails the create instead of ignoring it.
  AWS:      recorded behavior only. RuleArn is a read-only attribute: a template that sets it is accepted and the service mints its own rule ARN, so the added rule resource reaches CREATE_COMPLETE.
  Emulator: the update adding that rule ends UPDATE_ROLLBACK_COMPLETE with the 'Second' resource CREATE_FAILED.
  Why:      templates generated by tools that echo read-only attributes are rejected where AWS accepts them.
  Fix:      the ListenerRule resource handler — drop read-only properties instead of failing on them.
  Traces:   cloudformation__elbv2.deploy-listener-rule-template-rule-arn-ignored-service-mints-arn

Cause 7 of 7: the refusal for a Listener template carrying ListenerArn has emulator-internal wording.
  AWS:      recorded behavior only. A template that sets AWS::ElasticLoadBalancingV2::Listener's read-only ListenerArn is refused with status reason "Error: resource template can't contain listener ARN." and code 'InvalidRequest' (entirely fixed text).
  Emulator: refuses with the same code but the reason "this emulator does not send AWS::ElasticLoadBalancingV2::Listener's ListenerArn property to the service that owns the type, so the resource was not created" — a message about the emulator, not the AWS error.
  Why:      the message is a requirement and it also advertises the emulator to the caller; anyone matching or reading the stack-event reason sees text AWS never produces.
  Fix:      the Listener resource handler's refusal message for read-only properties.
  Traces:   cloudformation__elbv2.deploy-listener-template-listener-arn-rejected

## Evidence
Cause 1: 'AssertionError: expected InvalidConfigurationRequest but the call succeeded: {Attributes: [... {Key: load_balancing.cross_zone.enabled, Value: false} ...], HTTPStatusCode: 200}' (both checks).
Cause 2: 'AssertionError: a Type change under the same Name ended \'UPDATE_ROLLBACK_COMPLETE\': [(\'Balancer\', \'UPDATE_FAILED\')]'.
Cause 3: 'Check timed out after 60.0s'.
Cause 4: 'AssertionError: expected ValidationError but the call succeeded: {ChangeSetName: sim2real-attach, ..., ExecutionStatus: AVAILABLE, Status: CREATE_COMPLETE, Changes: [Add Attach (ListenerCertificate), Add Tls (Listener)]}'.
Cause 5: 'AssertionError: ListenerArn update ended \'UPDATE_ROLLBACK_COMPLETE\': [..., (\'Extra\', \'UPDATE_FAILED\'), (..., \'UPDATE_ROLLBACK_COMPLETE\')]'.
Cause 6: 'AssertionError: update adding a rule with RuleArn ended \'UPDATE_ROLLBACK_COMPLETE\': [(\'Second\', \'CREATE_FAILED\')]'.
Cause 7: 'AssertionError: handler reason ("this emulator does not send AWS::ElasticLoadBalancingV2::Listener\'s ListenerArn property to the service that owns the type, so the resource was not created", \'InvalidRequest\'), expected ("Error: resource template can\'t contain listener ARN.", \'InvalidRequest\')'.

## Steps to Reproduce
Replay the cloudformation__elbv2 checks in trace_ids. Minimal repros: (1) register an IP target in all enabled zones, then ModifyTargetGroupAttributes with load_balancing.cross_zone.enabled=false (directly and via a stack); (2) deploy a LoadBalancer with an explicit Name, then update its Type; (3) the same update expecting replace-and-delete of the original; (4) CreateChangeSet on a template with Fn::GetAtt [ListenerCertificate, Id]; (5) update a ListenerCertificate's ListenerArn to a second listener; (6) update a stack adding a ListenerRule whose template sets RuleArn; (7) create a stack whose Listener resource sets ListenerArn and read the failure reason.
