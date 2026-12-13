Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: aa09159304a73eb97581b75e62ba41e7914191f1

# The element-position census claims one numbering "whichever member the refusal is about" while its tables cover two of the crate's three position-naming list members (VmwareToAwsTagMappings omitted)

_Filed: 2026-12-13T00:40:31Z_
_Operation: PutBandwidthRateLimitSchedule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `aa09159304a73eb97581b75e62ba41e7914191f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/element_position_counts_from_one.rs` is this crate's census of how a refusal numbers a LIST ELEMENT. Its rule sentence claims the numbering is one for the whole service "whichever member the refusal is about", and its cross-member test is introduced as pinning that "for the SAME ordinal element of a list member, the number a prose refusal of `BandwidthRateLimitIntervals` states is the number the validation path of a `Tags` refusal carries".

This crate has THREE list members whose refusals name an element position, all three built through the one position helper `crate::service::element_member_path` or the same `index + 1` convention:

* `BandwidthRateLimitIntervals` — prose positions, `crate::state::bandwidth_rate_limit_schedule_violation`;
* `Tags` — validation paths, `crate::state::validate_tags`;
* `VmwareToAwsTagMappings` — validation paths, `crate::state::validate_tag_mappings`.

The suite covers the first two and never names the third: `VmwareToAwsTagMappings`, `PutHypervisorPropertyMappings` and the word `mapping` appear nowhere in the file. So the census that claims a single numbering across members pins two of the three members that have one, and the member whose refusal is produced by the very helper the other two are compared through is the one left out.

The numbering itself is right today, and the mapping member's one-based position is asserted in a different suite — what is wrong is the completeness claim in the file that exists to be the numbering's census. A maintainer who changes `element_member_path`, or who adds a fourth position-naming member, is told by this file that the class is already spanned.

## Evidence

The claim — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/element_position_counts_from_one.rs:9-14`:
```
//! The rule under test: a refusal that names WHICH element of a list member it is about
//! numbers that element by its one-based place in the list as the request sent it — the
//! first element is `1` and the last is the list's length — so one service answers "which
//! element did you refuse?" in a single numbering, whichever member the refusal is about and
//! whether the element is named by a validation path (`tags.2.member.value`) or by a
//! sentence that states a rule the model carries only in prose.
```
and what the tables really span — `tests/all/element_position_counts_from_one.rs:16-24`:
```
//! The tables below span that class rather than one request: every way a bandwidth rate
//! limit schedule can be refused for an element of `BandwidthRateLimitIntervals` (an
//! interval that ends before it starts, an interval naming a day of the week twice, and a
//! pair of intervals that overlap, which names TWO elements), with the offending element at
//! the front, in the middle and at the back of lists of one, two, three and twenty ...
//! The last test is the
//! cross-member row: for the same ordinal element, the number the prose refusal states and
//! the number the validation path of a `Tags` refusal carries are the same number.
```
The cross-member test, which crosses exactly two members — `tests/all/element_position_counts_from_one.rs:276-281`:
```
/// One numbering for the whole service: for the SAME ordinal element of a list member, the
/// number a prose refusal of `BandwidthRateLimitIntervals` states is the number the
/// validation path of a `Tags` refusal carries — and both are the element's place counted
/// from 1.
#[tokio::test]
async fn the_prose_refusal_and_a_validation_path_number_one_element_alike() {
```
The third member whose refusal names a position, absent from that file — `src/state.rs:3367-3379`:
```
pub fn validate_tag_mappings(mappings: &[VmwareToAwsTagMapping]) -> Result<(), String> {
    for (index, mapping) in mappings.iter().enumerate() {
        // The element's place in the list, counted as a validation path counts it, so a
        // request carrying several mappings is told WHICH one was refused.
        let position = index + 1;
        validate_tag_pair(
            &mapping.aws_tag_key,
            &mapping.aws_tag_value,
            &crate::service::element_member_path(TAG_MAPPINGS_MEMBER, position, "AwsTagKey"),
            &crate::service::element_member_path(TAG_MAPPINGS_MEMBER, position, "AwsTagValue"),
        )?;
    }
```
reached by the handler at `src/ops/put_hypervisor_property_mappings.rs:226-235` (`crate::state::validate_tag_mappings(&input.vmware_to_aws_tag_mappings)`), and numbered by the SAME helper the `Tags` side uses — `src/state.rs:3400-3405`:
```
        validate_tag_pair(
            &tag.key,
            &tag.value,
            &crate::service::element_member_path(TAGS_MEMBER, position, "Key"),
            &crate::service::element_member_path(TAGS_MEMBER, position, "Value"),
        )?;
```
That it is nowhere in the census file: `grep -n 'VmwareToAwsTagMappings\|vmwareToAwsTagMappings\|PutHypervisorPropertyMappings\|mapping' tests/all/element_position_counts_from_one.rs` returns no match.

Where the omitted member's numbering IS pinned, so the behaviour is covered and only the claim is not — `tests/all/aws_tag_rules_span_every_tag_pair.rs:118-135`:
```
fn assert_mapping_refused(case: &str, position: usize, offending: &str, reply: &Reply) {
...
    let at = format!("at 'vmwareToAwsTagMappings.{position}.member.awsTag");
```

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/element_position_counts_from_one.rs:9-14` and read the rule: one numbering "whichever member the refusal is about".
2. Read `:16-24` and `:276-281`: the tables cover `BandwidthRateLimitIntervals` and `Tags`, and the cross-member test crosses those two members only.
3. Run `grep -n 'VmwareToAwsTagMappings\|vmwareToAwsTagMappings\|PutHypervisorPropertyMappings\|mapping' tests/all/element_position_counts_from_one.rs` — no match.
4. Confirm `VmwareToAwsTagMappings` is a third list member whose refusal names an element position, built with the same one-based convention and the same helper: `src/state.rs:3367-3379` (`let position = index + 1;` + `crate::service::element_member_path(TAG_MAPPINGS_MEMBER, position, "AwsTagKey")`), reached from `src/ops/put_hypervisor_property_mappings.rs:226-235`.
5. Compare with the `Tags` side at `src/state.rs:3400-3405`, which the census does cross — the same helper, so the omitted member is in the very class the sentence claims to span.
