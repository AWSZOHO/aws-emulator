Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-controls-aws-config-configrule
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-controls-aws-config-configrule controlcatalog-catalog-list-controls-aws-securityhub-securitycontrol
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[*]
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/1e98pqwnhavm1drjqn1sc8mnr"]
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/39c585502c7cafe389e19d05f"]
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 32653f32018c4db3fde7df0bb95b251e08b6744c

# controlcatalog ListControls serves a synthesized AWS Config control catalog: empty pages and minted-ARN substitutes

> _Note: this issue was identified against the code base at commit `32653f32018c4db3fde7df0bb95b251e08b6744c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListControls

## Description
ListControls does not serve AWS's published control catalog for AWS Config managed-rule controls. Two distinct causes, both in the controlcatalog ListControls read path, were replayed as net-new divergences by this sweep. This issue bundles BOTH; both must be closed before it is submitted.

Cause 1 of 2: a Config-rule-filtered ListControls page is served with no Controls at all.
AWS: ListControls (Smithy: POST /list-controls, @paginated inputToken=NextToken outputToken=NextToken pageSize=MaxResults items=Controls; output member Controls is @required) returns the catalog's control summaries for the requested filter. For an Implementation-type walk over AWS::Config::ConfigRule controls, each page carries ControlSummary elements; the recorded response's first element is the Application Load Balancer listener tagging control, with Arn arn:aws:controlcatalog:::control/7w3d6udxnacn9hdgrhxu770i, Aliases ["CONFIG.ELASTICLOADBALANCING.DT.4"], Behavior DETECTIVE, Severity LOW, ParameterRequirementSummary OPTIONAL, Implementation {Type AWS::Config::ConfigRule, Identifier ALB_LISTENER_TAGGED}, GovernedResources ["AWS::ElasticLoadBalancingV2::Listener"], GovernedProviders ["AWS"] and the published CreateTime. Smithy: ControlSummary.Arn @required, @length 34..2048, @pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/[0-9a-zA-Z_\-]+$; Name/Description @required; Aliases documented as the control's human-readable designators such as SH.S3.1.
Emulator: answers HTTP 200 with a body whose Controls list has no element at $.Controls[0] — i.e. the page for this filter is empty, so no published Config-rule control is served at all. The cluster covers 1183 replayed steps of the same walk.
Why: a client enumerating governable AWS Config controls (to build a control picker, to resolve an alias to a control ARN, or to drive ControlTower enablement) sees an empty catalog and concludes AWS publishes no Config-rule controls. Because Controls is @required and non-null, no client-side error surfaces: the walk simply ends with nothing.
Fix: the ListControls handler's catalog projection and the control catalog state it reads (the Implementation-type/Filter narrowing must select the published Config-rule rows rather than yielding an empty page).
Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#10 (representative; 1183 affected steps in the cluster).

Cause 2 of 2: a published control row is replaced by an emulator-minted substitute with a generated hex ARN, emptied Aliases and rewritten text.
AWS: the catalog publishes the ELB/ACM certificate control under the catalog-assigned identifier arn:aws:controlcatalog:::control/1e98pqwnhavm1drjqn1sc8mnr, with Aliases ["CONFIG.ELASTICLOADBALANCING.DT.10"], Behavior DETECTIVE, Severity MEDIUM, ParameterRequirementSummary NONE, Implementation {Type AWS::Config::ConfigRule, Identifier ELB_ACM_CERTIFICATE_REQUIRED}, GovernedResources ["AWS::ElasticLoadBalancing::LoadBalancer"], GovernedProviders ["AWS"], the published CreateTime (recorded 1515110400), and the published Name/Description text ("This rule checks whether the Elastic Load Balancer(s) uses SSL certificates provided by AWS Certificate Manager. You must use an SSL or HTTPS listener with your Elastic Load Balancer to use this rule."). The identifier segment of a catalog control ARN is assigned by the catalog and is a stable, published value, not a locally derived one (Smithy: ControlSummary.Arn @required with the @pattern above; recorded behavior supplies the published identifiers, aliases and text).
Emulator: that published row is absent from the page, and an extra row is served in its place carrying the same Implementation.Identifier ELB_ACM_CERTIFICATE_REQUIRED but a locally generated 25-hex-character identifier (recorded run: arn:aws:controlcatalog:::control/39c585502c7cafe389e19d05f), Aliases [] instead of the published alias, a rewritten Name/Description ("Checks if the Classic Load Balancers use SSL certificates provided by AWS Certificate Manager...") and a different CreateTime (recorded run: 1660694400 rather than 1515110400). The specific hex identifier and timestamp differ per environment; the defect is that the ARN identifier, Aliases, text and CreateTime are synthesized at all instead of taken from the published catalog.
Why: the control the client resolved from the catalog cannot be addressed afterwards — GetControl, ControlTower enablement and any alias-based lookup (CONFIG.ELASTICLOADBALANCING.DT.10) all take a control ARN, and the ARN this listing hands back is one AWS never issued. Severity/Description-driven UI and compliance mapping also report text AWS does not publish.
Fix: the ListControls serializer/catalog state for AWS::Config::ConfigRule rows — publish the catalog-assigned ARN identifier, Aliases, Name, Description and CreateTime verbatim rather than minting an identifier and paraphrasing text.
Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#350.

Neither cause is covered by an open issue: the replay marks both clusters unowned. The nearest open controlcatalog issues concern other operations or other rows — 20261207T221054Z-controlcatalog-listcontrols-serves-unpublished-control-name-createtime-and.md, 20261208T103528Z-controlcatalog-listcontrols-publishes-wrong-createtime-and-reworded-description.md and 20261203T230854Z-controlcatalog-listcontrols-reports-wrong-severity-and-synthetic-arns.md — and none carries these two replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 — fixture controlcatalog-catalog-list-controls-aws-config-configrule, step task#10 (verdict mismatch, expected_status 200, actual_status 200, affected_count 1183):
  $.Controls[0]: missing (expected {'Aliases': ['CONFIG.ELASTICLOADBALANCING.DT.4'], 'Arn': 'arn:aws:controlcatalog:::control/7w3d6udxnacn9hdgrhxu770i', 'Behavior': 'DETECTIVE', 'CreateTime': 1741132800.0, 'Description': "Checks if Application Load Balancer listeners have tags...", 'GovernedProviders': ['AWS'], 'GovernedResources': ['AWS::ElasticLoadBalancingV2::Listener'], 'Implementation': {'Identifier': 'ALB_LISTENER_TAGGED', 'Type': 'AWS::Config::ConfigRule'}, 'Name': 'Checks if Application Load Balancer listeners have tags', 'ParameterRequirementSummary': 'OPTIONAL', 'Severity': 'LOW'}, got None)
  Other affected steps of the same cluster include task#11, task#13..task#33, task#36, task#38.

Cause 2 — fixture controlcatalog-catalog-list-controls-aws-config-configrule, step task#350 (verdict mismatch, expected_status 200, actual_status 200, affected_count 1):
  $.Controls[Arn="arn:aws:controlcatalog:::control/1e98pqwnhavm1drjqn1sc8mnr"]: missing (expected the published ELB_ACM_CERTIFICATE_REQUIRED row with Aliases ['CONFIG.ELASTICLOADBALANCING.DT.10'], CreateTime 1515110400.0, Severity MEDIUM, ParameterRequirementSummary NONE, GovernedResources ['AWS::ElasticLoadBalancing::LoadBalancer'], got None)
  $.Controls[Arn="arn:aws:controlcatalog:::control/39c585502c7cafe389e19d05f"]: extra (expected None, got the same ELB_ACM_CERTIFICATE_REQUIRED implementation served under a generated hex identifier with 'Aliases': [], rewritten Name/Description and 'CreateTime': 1660694400)

No status or error-code divergence in either cause: both responses are HTTP 200. The divergence is body content only.

Model references used: smithy_query(operation=ListControls) on services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json — Controls @required, @paginated items=Controls; smithy_query(shape=ControlSummary) — Arn @required @length 34..2048 @pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/[0-9a-zA-Z_\-]+$, Name/Description @required, Aliases = alternative human-readable control identifiers.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus()).
3. Cause 1: replay fixture controlcatalog-catalog-list-controls-aws-config-configrule step task#10 — a ListControls POST /list-controls whose Filter narrows to Implementation type AWS::Config::ConfigRule. Observe HTTP 200 with an empty Controls list where the recording carries the published Config-rule control summaries (first element: Implementation.Identifier ALB_LISTENER_TAGGED, Arn arn:aws:controlcatalog:::control/7w3d6udxnacn9hdgrhxu770i, Aliases ['CONFIG.ELASTICLOADBALANCING.DT.4']).
4. Cause 2: replay the same fixture's step task#350 and compare the Controls list by Arn. The published row arn:aws:controlcatalog:::control/1e98pqwnhavm1drjqn1sc8mnr (ELB_ACM_CERTIFICATE_REQUIRED, alias CONFIG.ELASTICLOADBALANCING.DT.10) is absent; an extra row with a generated hex control identifier, Aliases [], reworded Name/Description and a different CreateTime is served instead.
5. Both steps must pass (published ARN identifier, Aliases, Name, Description, CreateTime served verbatim, and the filtered page non-empty) before this issue is closed.
