Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elb.deploy-classic-load-balancer-scheme-change-replaces-it-under-a-new-name cloudformation__elb.deploy-custom-named-classic-load-balancer-replacement-rejected-until-renamed
Issue-Key: cloudformation__elb.deploy-classic-load-balancer-scheme-change-replaces-it-under-a-new-name|stack_outputs#12|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__elb.deploy-custom-named-classic-load-balancer-replacement-rejected-until-renamed|until#11|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# cloudformation__elb: a settled stack's Outputs entries carry no OutputValue, and the custom-named Classic load balancer replacement scenario reaches no verdict (2 causes)

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
2 net-new causes in the CloudFormation emulator, both observed while deploying AWS::ElasticLoadBalancing::LoadBalancer stacks. Neither failing check is marked ALREADY FILED or OWNED in this replay report. Open issues reporting the same OutputValue fault from OTHER recorded keys (other stacks, other service headings) are named in Cause 1; they do not carry these checks' replay keys.

Cause 1 of 2: DescribeStacks serializes a CREATE_COMPLETE stack's Outputs entries without an OutputValue member, so every Ref/Fn::GetAtt output of the stack is unreadable. Failing check: cloudformation__elb.deploy-classic-load-balancer-scheme-change-replaces-it-under-a-new-name.
AWS: Smithy (com.amazonaws.cloudformation#CloudFormation): DescribeStacks -> Stacks: list<Stack>; Stack.Outputs: list<Output> with Output {OutputKey, OutputValue, Description, ExportName}. For a stack that reached CREATE_COMPLETE every declared output is present with BOTH OutputKey and the resolved OutputValue: {"Ref": "<AWS::ElasticLoadBalancing::LoadBalancer logical id>"} resolves to the load balancer's name, {"Fn::GetAtt": ["<logical id>", "DNSName"]} to that balancer's published DNS name, and {"Ref": "<AWS::EC2::SecurityGroup logical id>"} to the sg- id. The key names come from the template; the values come from the provisioned resources — both members are always serialized for a settled stack.
Emulator: reading the outputs of the CREATE_COMPLETE stack raises KeyError: 'OutputValue' inside the check's `{o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}`, i.e. DescribeStacks returned Output entries that have an OutputKey but no OutputValue at all.
Why: a client cannot read anything a stack publishes. Every consumer of stack outputs — a deploy script that reads the load balancer name or DNS name it just created, a cross-stack Fn::ImportValue, a CDK/pipeline step keyed on outputs — fails on a missing member of a successful response rather than getting the value, and the stack appears to have produced nothing even though its resources were created.
Fix: the Output serializer / output-resolution step of the CloudFormation stack read path (DescribeStacks' projection of a stack's resolved Outputs, including the Ref and Fn::GetAtt resolvers for AWS::ElasticLoadBalancing::LoadBalancer).
Traces: check cloudformation__elb.deploy-classic-load-balancer-scheme-change-replaces-it-under-a-new-name (fails at stack_outputs() immediately after wait_stack() returned CREATE_COMPLETE). Open issues reporting the same missing-OutputValue fault from different recorded keys, which do NOT own this check: 20261122T232606Z-cloudformation-docdb-dynamodb-ecs-elbv2-firehose-lambda-rds-f1eb40.md, 20261111T111216Z-cloudformation-cloudwatch-ecr-ecs-elbv2-nested-stack-microservice-deploy-fails-because-stack-outputs.md, 20261023T205437Z-cloudformation-reports-create-complete-for-resources-it-never.md.

Cause 2 of 2: the stack whose AWS::ElasticLoadBalancing::LoadBalancer carries an explicit LoadBalancerName never becomes observable — the scenario is killed at the 60 s replay budget with nothing graded. Failing check: cloudformation__elb.deploy-custom-named-classic-load-balancer-replacement-rejected-until-renamed.
AWS: recorded behavior only for the timing; the modeled contract is that after CreateStack on a template holding one AWS::ElasticLoadBalancing::LoadBalancer with LoadBalancerName=<name> and Scheme=internal, DescribeStacks reports CREATE_COMPLETE, ELB DescribeLoadBalancers lists exactly that <name> with Scheme='internal', and the stack's Outputs report {"NamedRef": <name>} (Ref of the resource is the load balancer name). An UpdateStack that changes the create-only Scheme property on a FIXED custom name then cannot create the replacement: the stack ends UPDATE_ROLLBACK_COMPLETE with event rows ('Named','UPDATE_FAILED') then ('Named','UPDATE_COMPLETE'), and the load balancer keeps its name, scheme, DNS name and CreatedTime.
Emulator: the check reports only 'Check timed out after 60.0s' — no assertion value was produced, so it was still inside one of its bounded polls (wait_stack's 300 s DescribeStacks poll, or the until() over DescribeLoadBalancers for the custom name) when the wrapper ended it. Hypothesis: the first leg past CreateStack is the account-wide paginated DescribeLoadBalancers lookup of the custom name, so either the stack never reaches a terminal status or the CFN-provisioned Classic load balancer never appears in ELB under the name the template fixed.
Why: a client that deploys a Classic load balancer under a name it chose cannot observe the stack settle at all, so neither the refusal of a create-only property change nor the rollback that preserves the existing balancer is reachable; a deploy pipeline blocks on its own timeout.
Fix: the CloudFormation provisioner for AWS::ElasticLoadBalancing::LoadBalancer (creation under an explicit LoadBalancerName and its registration in the ELB state read by DescribeLoadBalancers) and the stack-status progression that must reach a terminal status.
Traces: check cloudformation__elb.deploy-custom-named-classic-load-balancer-replacement-rejected-until-renamed.

## Evidence
Per-service pass rate this replay: cloudformation__elb 0/2 (0%), 2 failed. Both failures quoted from the report:

  #### [error] cloudformation__elb.deploy-classic-load-balancer-scheme-change-replaces-it-under-a-new-name
  Error: File "check_cloudformation__elb_deploy_classic_load_balancer_scheme_change_replaces_it_under_a_new_name.py", line 249, in run
  out = stack_outputs(cf, stack_id)
  File "...", line 141, in stack_outputs
  return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
  KeyError: 'OutputValue'

  #### [mismatch] cloudformation__elb.deploy-custom-named-classic-load-balancer-replacement-rejected-until-renamed
  Error: Check timed out after 60.0s

Cause 1 expected (AWS): DescribeStacks(StackName=<stack id>) on the CREATE_COMPLETE stack returns Outputs = [{OutputKey: 'EdgeName', OutputValue: <load balancer name>}, {OutputKey: 'EdgeDns', OutputValue: <that balancer's DNSName>}, {OutputKey: 'GroupId', OutputValue: 'sg-...'}] — each entry carrying both members. Cause 1 actual: the entries have no OutputValue member, so reading them raises KeyError: 'OutputValue'. The template's outputs are {"EdgeName": {"Value": {"Ref": "Edge"}}, "EdgeDns": {"Value": {"Fn::GetAtt": ["Edge", "DNSName"]}}, "GroupId": {"Value": {"Ref": "EdgeGroup"}}} where Edge is an AWS::ElasticLoadBalancing::LoadBalancer and EdgeGroup an AWS::EC2::SecurityGroup. Note the stack itself did reach CREATE_COMPLETE (wait_stack returned before this line), so this is a serialization/resolution fault of a successful read, not a failed deploy.

Cause 2 expected (AWS): CreateStack with LoadBalancerName=<kept> settles CREATE_COMPLETE, DescribeLoadBalancers lists <kept> with Scheme='internal', Outputs = {'NamedRef': <kept>}; the Scheme-changing UpdateStack ends UPDATE_ROLLBACK_COMPLETE with rows [('Named','UPDATE_FAILED'), ('Named','UPDATE_COMPLETE')] and the balancer's (name, scheme, DNSName, CreatedTime) is unchanged; the same change under a new name replaces it and the old name answers LoadBalancerNotFound "There is no ACTIVE Load Balancer named '<kept>'". Cause 2 actual: no leg produced a value within the 60 s cap, while the check's own polls allow 300 s.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), cloudformation__elb checks.
2. Cause 1: CreateStack from a template whose Resources hold an AWS::ElasticLoadBalancing::LoadBalancer (Scheme=internet-facing, one TCP:80 listener, Subnets=[<subnet>], SecurityGroups=[<sg>]) and an AWS::EC2::SecurityGroup, and whose Outputs are {"EdgeName": {"Value": {"Ref": "Edge"}}, "EdgeDns": {"Value": {"Fn::GetAtt": ["Edge", "DNSName"]}}, "GroupId": {"Value": {"Ref": "EdgeGroup"}}}.
3. Wait for CREATE_COMPLETE, then call DescribeStacks(StackName=<stack id>) and read Stacks[0].Outputs: observe each entry has OutputKey but no OutputValue.
4. Expected after a fix: every Output entry carries OutputValue — the load balancer's name for Ref, its published DNS name for Fn::GetAtt DNSName, and the sg- id for the security group Ref.
5. Cause 2: CreateStack from the same shape of template but with an explicit LoadBalancerName=<kept> and Scheme=internal, then poll DescribeStacks for a terminal status and DescribeLoadBalancers (account-wide, paginated) for <kept>.
6. Observe the scenario produces no graded value inside the replay budget; check whether the stack reaches a terminal status and whether ELB ever lists the custom-named load balancer.
7. Expected after a fix: CREATE_COMPLETE with ELB listing <kept> (Scheme 'internal'), Outputs {'NamedRef': <kept>}; the create-only Scheme change under the same name ends UPDATE_ROLLBACK_COMPLETE leaving the balancer untouched, and the same change under a new name replaces it.
