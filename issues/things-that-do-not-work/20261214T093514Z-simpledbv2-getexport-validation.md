Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 83360a8a7ae0acbd9365e51208e0243112660f76

# The 2009-04-15 GetAttributes path never bounds AttributeName.N, although the same handler bounds ItemName and the write paths bound every attribute name

_Filed: 2026-12-14T09:35:14Z_
_Operation: GetExport | Class: validation_

> _Note: this issue was identified against the code base at commit `83360a8a7ae0acbd9365e51208e0243112660f76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Filed under `GetExport` because the defect is in this service crate's second surface — the Amazon SimpleDB 2009-04-15 query API this same `sdb` service serves beside the modelled `/v2/*` operations (`src/service.rs:141-179` routes it through `override_operation`), whose actions are not modelled operations; the fix changes `src/service/sdb_query_api/items.rs`, the read path of that surface, which answers from the same store `GetExport` reads.

That API has ONE reader for the byte bound every text parameter of it has to satisfy: `within_text_bound`, whose own doc says it refuses a value "longer than the bytes this API admits for an item name, an attribute name or an attribute value".

Every sibling path that takes an attribute NAME runs it: `PutAttributes` and `DeleteAttributes` read each `Attribute.N.Name` through `items::member`, which calls `within_text_bound` on it, and all three item actions read `ItemName` through `required_item_name`, which calls it too.

`GetAttributes` is the one path that reads attribute names and skips the helper: it pulls `AttributeName.N` straight out of the form with `parameters.indexed_values(ATTRIBUTE_NAME_GROUP)` and judges only HOW MANY were asked for (`requested.len() > MAX_SUBMITTED_ATTRIBUTES`), never how long any of them is. An `AttributeName.0` of 1025 bytes is therefore served HTTP 200 with a `<GetAttributesResponse>` and an empty result, while the very same text in the very same call's `ItemName` — and the same name sent to `PutAttributes` as `Attribute.0.Name` — is refused 400 `InvalidParameterValue`. The crate's own test suite pins the `ItemName` half of that rule on a `GetAttributes` request, so the two halves of one handler's input are judged by two different rules.

This is a check the crate already has and this one path does not call — not new behaviour: the fix is to pass each requested name through the existing `within_text_bound` with the parameter name the request sent (`AttributeName.<N>`), exactly as `items::member` does for `Attribute.<N>.Name`.

## Evidence

The single bound reader, and what it says it covers — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs:330-347:
```
/// Refuse `value` for `parameter` when it is longer than the bytes this API admits for an
/// item name, an attribute name or an attribute value.
///
/// Amazon SimpleDB documents 1024 bytes for each of the three, and states the refusal
/// against the maximum the value exceeded.
pub fn within_text_bound(parameter: &str, value: &str) -> Result<(), QueryApiError> {
    if value.len() > crate::state::simpledb_domains::MAX_TEXT_BYTES {
        return Err(envelope::invalid_parameter_value(
```

The path that skips it — src/service/sdb_query_api/items.rs:101-106 (`get_attributes`), where only the COUNT of requested names is judged:
```
        let domain_name = required_domain_name(parameters)?;
        let item_name = required_item_name(parameters)?;
        let requested: Vec<&str> = parameters.indexed_values(ATTRIBUTE_NAME_GROUP);
        if requested.len() > MAX_SUBMITTED_ATTRIBUTES {
            return Err(envelope::too_many_requested_attributes());
        }
```

The sibling attribute-name reader that DOES run it — src/service/sdb_query_api/items.rs:231-237:
```
    let parameter = format!("{ATTRIBUTE_GROUP}.{index}.{member}");
    let value = group
        .get(member)
        .copied()
        .ok_or_else(|| envelope::missing_parameter(&parameter))?;
    within_text_bound(&parameter, value)?;
```

The other parameter of the SAME handler, which runs it — src/service/sdb_query_api.rs:322-328:
```
pub fn required_item_name(parameters: &QueryParameters) -> Result<&str, QueryApiError> {
    let value = parameters
        .value(ITEM_NAME_PARAMETER)
        .ok_or_else(|| envelope::missing_parameter(ITEM_NAME_PARAMETER))?;
    within_text_bound(ITEM_NAME_PARAMETER, value)?;
```

Test coverage pinning the rule for the OTHER half of a GetAttributes request — tests/all/simpledb_query_api.rs:1129-1143:
```
        RefusalCase {
            case: "an item name past the published maximum length",
            ...
                ("Action", "GetAttributes"),
                ("DomainName", "held"),
                ("ItemName", too_long_item.as_str()),
            status: 400,
            code: "InvalidParameterValue",
            message: format!(
                "Value (\"{too_long_item}\") for parameter ItemName is invalid. Value exceeds \
                 maximum length of {MAX_TEXT_BYTES}."
            ),
```
No test covers an over-long `AttributeName.N`, and no comment in the crate states a reason for excluding it from the bound the helper's own doc says covers "an attribute name".

## Steps to Reproduce

1. Boot the emulator and create a domain on the 2009-04-15 wire this service also serves: POST "/" with Action=CreateDomain&DomainName=held&Version=2009-04-15.
2. Send POST "/" with Action=GetAttributes&DomainName=held&ItemName=item-1&AttributeName.0=<1025 'a' characters>.
3. Observe HTTP 200 with a <GetAttributesResponse> and an empty result, instead of the 400 InvalidParameterValue "Value (...) for parameter AttributeName.0 is invalid. Value exceeds maximum length of 1024." that src/service/sdb_query_api.rs:330-347 states for an attribute name past the bound.
4. Compare the same 1025-character name on a write: POST "/" with Action=PutAttributes&DomainName=held&ItemName=item-1&Attribute.0.Name=<1025 'a' characters>&Attribute.0.Value=v — refused 400 InvalidParameterValue by items.rs:236.
5. Compare the same request's other parameter: POST "/" with Action=GetAttributes&DomainName=held&ItemName=<1025 characters> — refused 400 InvalidParameterValue, as tests/all/simpledb_query_api.rs:1129-1143 pins.
