Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__servicecatalog.deploy-servicecatalog-product-portfolio-constraints-round-trip
Issue-Key: cloudformation__servicecatalog.deploy-servicecatalog-product-portfolio-constraints-round-trip|run#48|AssertionError|assert json.loads(tmpl_constraint["ConstraintParameters"]) == {"Rules": _RULES}, (
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 0250dbcb623b526d4f4cd1e4f3984673e3a15477

# cloudformation__s3__servicecatalog: an AWS::ServiceCatalog::LaunchTemplateConstraint stores its Rules JSON unwrapped, so DescribeConstraint returns ConstraintParameters without the required top-level "Rules" property

> _Note: this issue was identified against the code base at commit `0250dbcb623b526d4f4cd1e4f3984673e3a15477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause.

Cause 1 of 1: when CloudFormation creates an AWS::ServiceCatalog::LaunchTemplateConstraint, it passes the resource's Rules property through to the Service Catalog constraint verbatim instead of wrapping it in the TEMPLATE constraint's `Rules` envelope, so servicecatalog DescribeConstraint answers a ConstraintParameters document that is the bare rules object with no top-level "Rules" key. Failing check id: cloudformation__servicecatalog.deploy-servicecatalog-product-portfolio-constraints-round-trip

AWS: a TEMPLATE constraint's parameters are a JSON document whose single top-level property is `Rules`. Smithy (servicecatalog, aws242servicecatalogservice): CreateConstraint input member Parameters — "The constraint parameters, in JSON format. The syntax depends on the constraint type as follows: ... TEMPLATE: Specify the `Rules` property. For more information, see Template Constraint Rules." DescribeConstraint output member ConstraintParameters returns that same document, so for a constraint whose rule set is R the document read back is `{"Rules": R}` — the fixed text is the member name "Rules"; the value R is whatever rule object the request supplied. The CloudFormation resource AWS::ServiceCatalog::LaunchTemplateConstraint takes that rule object as its `Rules` property (a JSON string containing just the rule map, e.g. {"<RuleName>": {"Assertions": [{"Assert": ..., "AssertDescription": ...}]}}) and CloudFormation is the party that builds the `{"Rules": ...}` envelope when it calls CreateConstraint. The sibling constraint types in the same template read back correctly in this run, which is the control: DescribeConstraint for the LAUNCH constraint returns {"RoleArn": "<role arn>"} and for the NOTIFICATION constraint {"NotificationArns": ["<topic arn>"]}, both of whose CloudFormation properties are passed through unwrapped — only TEMPLATE needs the envelope, and only TEMPLATE is wrong.

Emulator: DescribeConstraint for the constraint created from AWS::ServiceCatalog::LaunchTemplateConstraint returns ConstraintParameters equal to the rules object itself, with the rule names at the top level and no "Rules" member — i.e. the string the template's Rules property contained, stored and echoed unchanged. The replay shows `ConstraintParameters` parsing to {"<RuleName>": {"Assertions": [...]}} where AWS returns {"Rules": {"<RuleName>": {"Assertions": [...]}}}. ConstraintDetail.Type is 'TEMPLATE' and ListConstraintsForPortfolio classifies it correctly, so only the parameter document diverges.

Why: a client that reads a template constraint back — to audit which rules a portfolio enforces, to diff deployed rules against source, or to re-submit the document to CreateConstraint/UpdateConstraint — gets a document of the wrong shape. Code that does params["Rules"] raises KeyError against the emulator, and code that round-trips the document back into Service Catalog would send parameters AWS rejects as a TEMPLATE constraint. It also means any emulator evaluation of template constraints keyed on the `Rules` envelope cannot find the rules it is meant to apply.

Fix: the CloudFormation side — the AWS::ServiceCatalog::LaunchTemplateConstraint resource provider in the resource-type registry, which must wrap the resource's Rules property into the `{"Rules": <rules>}` parameter document before calling Service Catalog CreateConstraint (and unwrap symmetrically on update), rather than the servicecatalog DescribeConstraint serializer, which is faithfully echoing what was stored. Adjacent open issues do NOT cover this one and must not be closed for it: 20261207T165920Z-cloudformation-s3-servicecatalog-an-aws-servicecatalog-launchroleconstraint-that.md (unenforced RoleArn/LocalRoleName exclusivity on the LAUNCH constraint resource) and 20261109T223435Z-cloudformation-servicecatalog-cloudformation-does-not-register-ten-aws.md (unregistered Service Catalog resource types) are different causes.

Traces: cloudformation__servicecatalog.deploy-servicecatalog-product-portfolio-constraints-round-trip (listed under the suite's cloudformation__s3__servicecatalog heading). Because this assertion fails mid-check, the remainder of that check is never exercised: the RESOURCE_UPDATE constraint parameters, the service-action definition read-back, the child-dropping stack update that must remove all four constraints and both associations, and the post-delete ResourceNotFoundException refusals are all unverified in this run and may hide further divergences.

## Evidence
Expected (AWS): after CreateStack of a template containing AWS::ServiceCatalog::Portfolio, AWS::ServiceCatalog::CloudFormationProduct, their PortfolioProductAssociation and an AWS::ServiceCatalog::LaunchTemplateConstraint whose Rules property is the JSON string of rule map R, servicecatalog DescribeConstraint(Id=<Ref of the LaunchTemplateConstraint>) returns ConstraintDetail.Type == 'TEMPLATE' and ConstraintParameters that parses to {"Rules": R} — one top-level member named "Rules" (fixed text) whose value is the rule map taken from the request.

Actual (emulator): ConstraintParameters parses to R itself. Replay failure:
  check for deploy-servicecatalog-product-portfolio-constraints-round-trip, in run
  assert json.loads(tmpl_constraint["ConstraintParameters"]) == {"Rules": _RULES}
  AssertionError: LaunchTemplateConstraint params '{"Rule1": {"Assertions": [{"Assert": {"Fn::Not": [{"Fn::Equals": [{"Ref": "AWS::Region"}, "none"]}]}, "AssertDescription": "the region is never the literal string none"}]}}' != Rules {'Rule1': {'Assertions': [{'Assert': {'Fn::Not': [{'Fn::Equals': [{'Ref': 'AWS::Region'}, 'none']}]}, 'AssertDescription': 'the region is never the literal string none'}]}}
(The rule name and assertion text above are this run's values filling the template; the requirement is the "Rules" envelope, not those values.) The LAUNCH and NOTIFICATION constraints of the same stack read back correctly, and ConstraintDetail.Type is 'TEMPLATE', so the divergence is confined to the TEMPLATE parameter document.

Model citation: Smithy servicecatalog (aws242servicecatalogservice) CreateConstraint.Parameters docs, TEMPLATE: "Specify the Rules property."; DescribeConstraint output member ConstraintParameters.

## Steps to Reproduce
1. Create an S3 bucket and put a trivial CloudFormation template (one AWS::SSM::Parameter) at key product.json; note its https URL.
2. CreateStack with Capabilities=['CAPABILITY_NAMED_IAM'] and a template containing:
   - AWS::ServiceCatalog::Portfolio (DisplayName, ProviderName)
   - AWS::ServiceCatalog::CloudFormationProduct (Name, Owner, ProvisioningArtifactParameters with Info.LoadTemplateFromURL = the URL from step 1)
   - AWS::ServiceCatalog::PortfolioProductAssociation (Ref Portfolio / Ref Product)
   - AWS::ServiceCatalog::LaunchTemplateConstraint (DependsOn the association) with PortfolioId {Ref Portfolio}, ProductId {Ref Product} and Rules set to json.dumps({"Rule1": {"Assertions": [{"Assert": {"Fn::Not": [{"Fn::Equals": [{"Ref": "AWS::Region"}, "none"]}]}, "AssertDescription": "the region is never the literal string none"}]}})
   - an Output exposing {"Ref": "TemplateConstraint"}
3. Wait for CREATE_COMPLETE and read the constraint id from the stack outputs.
4. Call servicecatalog DescribeConstraint(Id=<that constraint id>) and json.loads the ConstraintParameters field.
   Expected: {"Rules": {"Rule1": {...}}} — the rule map nested under a top-level "Rules" member.
   Observed: {"Rule1": {...}} — the rule map at the top level, no "Rules" member.
5. Compare with the sibling constraints in the same stack: DescribeConstraint on the LaunchRoleConstraint returns {"RoleArn": "<arn>"} and on the LaunchNotificationConstraint {"NotificationArns": ["<arn>"]}, both correct — only the TEMPLATE document is missing its envelope.
