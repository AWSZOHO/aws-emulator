Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: a21b051c1de14de3855045ef93d9836f72d1a3fc

# NetworkType refusal lists the declared values in the wrong order, contradicting its own doc and the crate's other NetworkType refusal

_Filed: 2026-12-19T15:41:56Z_
_Operation: UpdateCluster | Class: error-response_

> _Note: this issue was identified against the code base at commit `a21b051c1de14de3855045ef93d9836f72d1a3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::network_type_refusal` is the single place this crate words the refusal of a `NetworkType` outside the modelled set — shared by `UpdateCluster` and `CreateCluster`. Its doc comment states that the sentence lists "every value it admits in the order the model declares them", but it renders the set from `crate::ops::types::NETWORK_TYPE_VALUES`, which is ALPHABETICALLY sorted (`["DUALSTACK", "IPV4"]`), not in the model's declared order (`IPV4`, then `DUALSTACK`).

The result is that the same crate publishes the same enumerated set in two opposite orders for the same member, each claiming to be the model's declared order:

* the front door's body-validator clause lists `"IPV4","DUALSTACK"` (pinned by this crate's own test, which documents that order as the model's); and
* the handlers' own backstop sentence lists `DUALSTACK, IPV4`.

That the sibling constants in the same generated block are alphabetised too (`RULE_TYPE_VALUES = ["AND", "ATLEAST", "OR"]` against the model's `ATLEAST, AND, OR`; `STATUS_VALUES = ["DEPLOYED", "PENDING", "PENDING_DELETION"]` against the model's `PENDING, DEPLOYED, PENDING_DELETION`) confirms the constant is sorted, not model-ordered — so the doc's claim cannot hold for any of them. The crate's unit test pins the wrong order with a comment asserting it is the model's, so the mistake is currently locked in on both sides.

## Evidence

Model (`smithy_query(query="shape", shape="NetworkType")`):
```
"NetworkType": {"shape_id": "com.amazonaws.route53recoverycontrolconfig#NetworkType", "type": "enum", "values": ["IPV4", "DUALSTACK"], ...}
```

The doc that states the rule — `src/state.rs:1627-1629`:
```
/// The sentence names the member, then every value it admits in the order the model
/// declares them, then the value the request sent, quoted so an empty or space-carrying
/// value is still visible in the refusal.
```

The code under it — `src/state.rs:1635-1641`:
```
pub fn network_type_refusal(network_type: &str) -> Option<String> {
    (!NETWORK_TYPE_VALUES.contains(&network_type)).then(|| {
        format!(
            "NetworkType must be one of {}, got \"{network_type}\"",
            NETWORK_TYPE_VALUES.join(", ")
        )
    })
}
```

The set it joins — `src/ops/types/shared_types.rs:748-749`:
```
/// The values `NetworkType` accepts on the wire.
pub const NETWORK_TYPE_VALUES: &[&str] = &["DUALSTACK", "IPV4"];
```
and, in the same block, `shared_types.rs:752-757`, which proves the constants are alphabetised rather than model-ordered:
```
/// The values `RuleType` accepts on the wire.
pub const RULE_TYPE_VALUES: &[&str] = &["AND", "ATLEAST", "OR"];

/// The values `Status` accepts on the wire.
pub const STATUS_VALUES: &[&str] = &["DEPLOYED", "PENDING", "PENDING_DELETION"];
```
(model order: `RuleType` = `ATLEAST, AND, OR`; `Status` = `PENDING, DEPLOYED, PENDING_DELETION`.)

The OTHER side of the crate, which gets the order right — `tests/all/body_enum_refusals.rs:27-29`:
```
/// The values `NetworkType` declares, in the order the model declares them
/// (`smithy_query(query="shape",shape="NetworkType")`).
pub(crate) const NETWORK_TYPE_VALUES: &[&str] = &["IPV4", "DUALSTACK"];
```
used by `a_body_value_outside_its_enumerated_set_is_refused_by_the_body_validator` (`tests/all/body_enum_refusals.rs:84-179`) to assert the live front-door message, whose module doc (`lines 8-10`) states the clause lists "every value the model declares for the type, in the order it declares them".

Test coverage that locks the wrong order in — `src/state.rs:1924-1951`, `the_network_type_gate_admits_the_declared_set_and_states_one_refusal`:
```
        // Rows: every value `NetworkType` declares
        // (`smithy_query(query="shape",shape="NetworkType")` -> DUALSTACK | IPV4), then
...
            let expected =
                Some(format!("NetworkType must be one of DUALSTACK, IPV4, got \"{value}\""));
```
The comment's parenthetical (`-> DUALSTACK | IPV4`) is contradicted by the model query above and by `tests/all/body_enum_refusals.rs:27-29`.

## Steps to Reproduce

1. Run `smithy_query(query="shape", shape="NetworkType")` against `services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/smithy-model/com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig.json` and note the declared order: `["IPV4", "DUALSTACK"]`.
2. Read `src/state.rs:1627-1629`, which says the handlers' refusal lists the values "in the order the model declares them".
3. Read `src/ops/types/shared_types.rs:749`: the set the sentence is joined from is `["DUALSTACK", "IPV4"]` — the alphabetical order, not the model's (confirmed by the sibling `RULE_TYPE_VALUES`/`STATUS_VALUES` constants on lines 753 and 757, which are also alphabetised against their models' orders).
4. Compare with `tests/all/body_enum_refusals.rs:27-29`, which declares the same set as `["IPV4", "DUALSTACK"]` with the same "in the order the model declares them" justification and asserts it against the live front-door clause: the one crate now states the same declared set in two opposite orders.
5. Reach `network_type_refusal` (e.g. by calling the handler gate directly, or via the unit test at `src/state.rs:1924`) and observe `NetworkType must be one of DUALSTACK, IPV4, got "..."` instead of `... one of IPV4, DUALSTACK, ...`.
