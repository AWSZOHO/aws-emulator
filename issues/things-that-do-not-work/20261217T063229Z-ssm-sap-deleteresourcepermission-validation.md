Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: a83e9cd94811d590299f9cf413c4496f08be31a6

# The "every @pattern this service's model declares" census in service.rs omits four of them, including InstanceId — the one distinct expression no listed row covers

_Filed: 2026-12-17T06:32:29Z_
_Operation: DeleteResourcePermission | Class: validation_

> _Note: this issue was identified against the code base at commit `a83e9cd94811d590299f9cf413c4496f08be31a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service.rs` reports a `@pattern` violation with the model's OUTER anchors stripped (`unanchored`), and pins that rendering with a table, `MODELLED_PATTERNS`, whose doc declares it to be "Every `@pattern` this service's model declares" and even names the `smithy_query` that produced it.

The model declares patterns on four further shapes the table and that `smithy_query` list both omit: `Arn` (which `DeleteResourcePermission$ResourceArn`, `PutResourcePermission$ResourceArn`/`$SourceResourceArn`, `GetResourcePermission$ResourceArn` and `Operation$ResourceArn` target), `SubCheckResultId` (`ListSubCheckRuleResults$SubCheckResultId`), `RuleResultId`, and `InstanceId` (`RegisterApplication$Instances` and `ComponentInfo$Ec2InstanceId`).

Three of the four spell an expression a listed row already covers, but `InstanceId` does not: `^i-[\w\d]{8}$|^i-[\w\d]{17}$` is a DISTINCT expression, and it is distinct in exactly the way the table singles out for comment — an inner `$|^` that belongs to the alternation's branches and must survive the strip, which the `SsmSapArn` row carries a dedicated note about. So the service's reported requirement for the two members an SAP registration most often gets wrong (`Instances`, `ComponentsInfo[].Ec2InstanceId`) is asserted by nothing, under a sentence that claims it is. Either the sentence has to be narrowed or the four rows added.

## Evidence

The completeness claim and the rows under it, `services/service-com-amazonaws-ssmsap-ssmsap/src/service.rs:673-705`:
```rust
    /// Every `@pattern` this service's model declares, paired with the expression a
    /// requirement must name: the modelled spelling with its OUTER anchors removed.
    /// Source: `smithy_query(query="shape", shape="AppRegistryArn,ApplicationId,\
    /// ComponentId,DatabaseId,NextToken,OperationId,SAPInstanceNumber,SID,SsmSapArn,\
    /// TagKey", model_path="services/service-com-amazonaws-ssmsap-ssmsap/smithy-model/\
    /// com-amazonaws-ssmsap-ssmsap.json")`.
    const MODELLED_PATTERNS: &[(&str, &str, &str)] = &[
        ("ApplicationId", r"^[\w\d\.-]+$", r"[\w\d\.-]+"),
        ...
        // Only the OUTER anchors go: the `$` and `^` either side of `SsmSapArn`'s
        // alternation belong to its branches, so they are part of the expression.
        (
            "SsmSapArn",
            r"^arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+$",
            r"arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+",
        ),
    ];
```
and the test that consumes it, `src/service.rs:707-717` (`every_modelled_pattern_is_reported_without_its_outer_anchors`).

The patterns the model declares that the ten rows omit — `smithy_query(query="shape", shape="Arn,SubCheckResultId,RuleResultId,InstanceId")`:
```
"Arn":              pattern "^arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\\/.+$"
"SubCheckResultId": pattern "^[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?$"
"RuleResultId":     pattern "^[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?$"
"InstanceId":       pattern "^i-[\\w\\d]{8}$|^i-[\\w\\d]{17}$"
```
Those shapes are reachable on the wire: `DeleteResourcePermission` input is `ResourceArn` (Arn, `@required`, `@pattern`) per `OPERATIONS.md:29`; `ListSubCheckRuleResults` input is `SubCheckResultId` (`@required`, `@pattern`) per `OPERATIONS.md:155`; and `InstanceList`/`ComponentInfo$Ec2InstanceId` both target `InstanceId` — `smithy_query(query="shape", shape="ComponentInfo")` gives `"Ec2InstanceId": {"target": "InstanceId", "required": true, "pattern": "^i-[\\w\\d]{8}$|^i-[\\w\\d]{17}$"}`.

`InstanceId` is the only omission whose expression no listed row duplicates, and it needs the same inner-anchor handling the `SsmSapArn` row carries its comment about, so the rendering the service really answers `RegisterApplication` with for a bad `Instances` entry is pinned by nothing.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/service.rs:673-678`: the doc declares `MODELLED_PATTERNS` to be "Every `@pattern` this service's model declares" and lists the ten shapes it was read from.
2. Run `smithy_query(query="shape", shape="Arn,SubCheckResultId,RuleResultId,InstanceId", model_path="services/service-com-amazonaws-ssmsap-ssmsap/smithy-model/com-amazonaws-ssmsap-ssmsap.json")`: all four carry a `pattern`, and none of the four is in the table.
3. Note that `InstanceId`'s `^i-[\w\d]{8}$|^i-[\w\d]{17}$` equals no expression any listed row carries, and contains the inner `$|^` alternation the `SsmSapArn` row at `src/service.rs:698-704` carries a dedicated comment about.
4. Note that `InstanceId` is reached by `RegisterApplication$Instances` (`InstanceList`) and `ComponentInfo$Ec2InstanceId`, both `@required`, so a client sending a malformed instance id reads a requirement sentence no row in the census asserts.
