Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: d0db5af99de2d11fba2310abe28cfc001ee0ed7b

# Empty SignatureVersion/SignatureMethod credential fields bypass the module's own "an empty credential field presents nothing" reader

_Filed: 2026-12-16T15:05:57Z_
_Operation: ListExports | Class: error-response_

> _Note: this issue was identified against the code base at commit `d0db5af99de2d11fba2310abe28cfc001ee0ed7b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`signature_version_2.rs` states one rule for reading a credential field of the Amazon SimpleDB 2009-04-15 wire: its `named()` helper answers `None` when the request "carries no such parameter or carries it empty — an empty credential field presents nothing". Three of the five credential parameters are read through that helper (`AWSAccessKeyId`, `Signature`, and `SignatureVersion` inside `presents_its_own_credential`). The two remaining readings inside `refusal_for` skip it and call `QueryParameters::value` directly, so an EMPTY field is read as a stated value instead of as nothing stated:

* `SignatureVersion=` (present, empty) is compared against `"2"` and refused `InvalidParameterValue` (`Value ("") for parameter SignatureVersion is invalid. SignatureVersion must be 2.`), although the same parameter read one function earlier (`presents_its_own_credential`) treats an empty value as not presenting a credential at all — so the request reaches this surface as a credential-LESS request and is then faulted on a credential parameter it never stated. The refusal the module documents for a request presenting no credential is `MissingAuthenticationToken` (`envelope::missing_authentication_token`), which this branch pre-empts.
* `SignatureMethod=` (present, empty) is read as the literal `""`, which is not in `SIGNATURE_METHODS`, and is refused `InvalidParameterValue` — although the constant's own documentation says `HmacSHA256` "is the hash a request naming none is read as having asked for", and by the module's own rule an empty field names none.

One reader of a repeated/empty parameter per module is the rule the crate states; these two readings are the copies that break it. The fix is to route both through the existing `named()` helper, which the file already holds.

## Evidence

The documented rule and the helper that implements it — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/signature_version_2.rs:256-263:
```
/// The value of `name`, trimmed, or `None` when the request carries no such parameter or
/// carries it empty — an empty credential field presents nothing.
fn named<'p>(parameters: &'p QueryParameters, name: &str) -> Option<&'p str> {
    parameters
        .value(name)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}
```
The sibling reading of the SAME parameter that DOES use it — signature_version_2.rs:136-143:
```
pub fn presents_its_own_credential(req: &RtRequest) -> bool {
    let parameters = QueryParameters::of(req);
    if named(&parameters, SIGNATURE_VERSION_PARAMETER).is_some() {
        return true;
    }
    named(&parameters, ACCESS_KEY_ID_PARAMETER).is_some()
        && named(&parameters, SIGNATURE_PARAMETER).is_some()
}
```
The two readings that skip it — signature_version_2.rs:217-239:
```
    if let Some(version) = parameters.value(SIGNATURE_VERSION_PARAMETER).map(str::trim) {
        if version != SIGNATURE_VERSION {
            return Some(envelope::invalid_parameter_value(
                SIGNATURE_VERSION_PARAMETER,
                version,
                &format!("{SIGNATURE_VERSION_PARAMETER} must be {SIGNATURE_VERSION}."),
            ));
        }
    }
    let method = parameters
        .value(SIGNATURE_METHOD_PARAMETER)
        .map(str::trim)
        .unwrap_or(HMAC_SHA256);
    if !SIGNATURE_METHODS.contains(&method) {
```
while the three fields beneath them in the same function do use it — signature_version_2.rs:240-245:
```
    let Some(key_id) = named(&parameters, ACCESS_KEY_ID_PARAMETER) else {
        return Some(envelope::missing_authentication_token());
    };
    let Some(presented) = named(&parameters, SIGNATURE_PARAMETER) else {
        return Some(envelope::incomplete_signature());
    };
```
The default the empty `SignatureMethod` contradicts — signature_version_2.rs:78-80:
```
/// See [`HMAC_SHA1`]. It is the hash a request naming none is read as having asked for,
/// which is the one every current client signs with.
const HMAC_SHA256: &str = "HmacSHA256";
```
Test coverage: `tests/all/simpledb_query_api.rs:1636` ("RULE: the credential a request of this API presents is judged parameter by parameter") and `tests/all/sdb_unauthenticated_query_request.rs` cover ABSENT credential fields and non-empty wrong values; no row sends a credential parameter that is present and empty, so neither reading is pinned.

## Steps to Reproduce

1. Build the assembled router with request authentication ON (the crate's `simpledb_query_api::authenticating_emulator`), so `refusal_for` does not return early on an empty credential list.
2. POST `/` with `content-type: application/x-www-form-urlencoded`, no `Authorization` header and body `Action=CreateDomain&Version=2009-04-15&DomainName=a-domain&SignatureVersion=` (the field present and empty).
3. `presents_its_own_credential` reads `SignatureVersion` through `named` and answers false; with no `Authorization` header `owns_authentication_of` is still true, so the request reaches `SignatureVersion2Surface` as a request presenting NO credential.
4. Observe HTTP 400 `<Code>InvalidParameterValue</Code>` with `Value ("") for parameter SignatureVersion is invalid.` instead of the 403 `<Code>MissingAuthenticationToken</Code>` the module documents for a request presenting no credential.
5. Repeat with `...&AWSAccessKeyId=<key>&Signature=<sig>&SignatureMethod=` (empty): observe `InvalidParameterValue` naming `SignatureMethod` although `HMAC_SHA256` is documented as "the hash a request naming none is read as having asked for".
