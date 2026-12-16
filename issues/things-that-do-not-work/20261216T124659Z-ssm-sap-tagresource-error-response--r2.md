Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: fe8404e253aa5401581963e093ebb16e5cd8ced0

# A Tags entry whose key is spelled `<digits>.member` is refused as a LIST-element violation: the clause names `tags`, nests the requirement and brackets the value, and two such entries collapse into one error

_Filed: 2026-12-16T12:46:59Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `fe8404e253aa5401581963e093ebb16e5cd8ced0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate words every refused request through its own `constraint_message`, which collapses a violation path with `collapsed()` and, for any path that looks like a list element, restates the clause at the LIST member with the element's requirement nested in `Member must satisfy constraint: [...]` and the whole list echoed in brackets.

`collapsed()` decides "looks like a list element" with `service_common::validation::list_of_element`, which accepts ANY path ending `.<digits>.member`. The validating walk spells a step INTO a map entry as `<key>.member` (the key being a value the caller chose), so a `TagMap` key spelled `<digits>.member` — e.g. `1.member` — produces the path `tags.1.member`, which `collapsed()` reads as "element 1 of the list `tags`".

`1.member` is a key this service accepts: the model's `TagKey` pattern `^[a-zA-Z+-=._:/]+$` admits ASCII digits (via the `+`-to-`=` range), `.` and letters, and the crate's own reader of that expression (`tag_key_within_modelled_form`) admits exactly the same set. So a legal `TagResource` request whose `tags` map carries such a key and a `TagValue` outside its modelled `@length(1..256)` is refused with a clause that:

  * names the member `tags` instead of the entry `tags.1.member`,
  * nests the requirement inside `ELEMENT_CONSTRAINT_OPEN` as though an element of a list broke it, and
  * echoes the single tag value wrapped in brackets as though it were a whole list.

Worse, the clause set is deduplicated by `(path, requirement)`, so TWO such entries that break the same rule collapse into ONE clause and the envelope reports `1 validation error detected` for two bad entries — one of them is never reported at all.

The crate's own comment on `MAX_ELEMENT_DEPTH` names this exact ambiguity, but the mitigation it applies is only a ceiling on how DEEP the nesting can go; nothing distinguishes a map entry's caller-chosen key from a list position, so the misattribution itself stands. The same comment also claims every input list of this service holds scalars and names three of them, which the model contradicts — `FilterList`, `ApplicationCredentialList` and `ComponentInfoList` are input lists of STRUCTURES — so the reasoning the ceiling rests on does not describe this service's inputs.

The same path serves `RegisterApplication$Tags`, which carries the same `TagMap`.

## Evidence

The crate's own contract for when a clause is restated at the list member — services/service-com-amazonaws-ssmsap-ssmsap/src/service.rs:270-276:
```
/// A constraint broken by an ELEMENT of a list is stated at the LIST member, with no
/// position and no `member` step: the value echoed is the whole list the member held
/// ([`list_value`]) and the element's requirement is nested inside
/// [`ELEMENT_CONSTRAINT_OPEN`]. Two elements of one list that broke the same rule are
/// therefore ONE clause, while a member that broke two rules still states both.
```

The crate ADMITS a map entry is indistinguishable from a list position, and mitigates only the depth — services/service-com-amazonaws-ssmsap-ssmsap/src/service.rs:155-162:
```
/// A step out of a collection is spelled `<position>.member`, and the step a MAP entry
/// carries is the key the CALLER chose, so a key spelled `<digits>.member` is
/// indistinguishable from a list position by the path alone: without a ceiling, the nesting
/// a request could ask for would grow with the length of such a key. Every list this
/// service's inputs declare holds SCALARS (`ConfigurationCheckTypeList`, `TagKeyList`,
/// `InstanceList`), so one step is all they can produce; the ceiling is one past that,
/// enough to state a list of lists were the model to grow one.
const MAX_ELEMENT_DEPTH: usize = 2;
```

The collapse is applied to EVERY violation path, with no map/list distinction — services/service-com-amazonaws-ssmsap-ssmsap/src/service.rs:208-221:
```
fn collapsed(path: &str) -> (&str, usize) {
    let mut at = path;
    let mut depth = 0;
    while depth < MAX_ELEMENT_DEPTH {
        match list_of_element(at) {
            Some(collection) => {
                at = collection;
                depth += 1;
            }
            None => break,
        }
    }
    (at, depth)
}
```

What `list_of_element` accepts — services/common/src/validation.rs:3406-3411:
```
pub fn list_of_element(leaf_path: &str) -> Option<&str> {
    let head = leaf_path.strip_suffix(".member")?;
    let (list, position) = head.rsplit_once('.')?;
    let is_position = !position.is_empty() && position.bytes().all(|byte| byte.is_ascii_digit());
    (is_position && !list.is_empty()).then_some(list)
}
```

The walk spells a map-entry step as `<key>.member` — vendor/smithy-schema-server/src/constraints.rs:91-96:
```
    /// A map entry names its key, then the collection step. The key is a value
    /// the CALLER chose, so it is echoed exactly as sent — never re-cased the
    /// way a model name is.
    pub fn entry(key: &str) -> String {
        format!("{key}.{COLLECTION_STEP}")
    }
```
with `const COLLECTION_STEP: &str = "member";` (constraints.rs:104) — the same spelling `path::element` produces for a list position (constraints.rs:87-89).

`1.member` is a key this service accepts. The model: `smithy_query(query="shape", shape="TagKey")` gives `"pattern": "^[a-zA-Z+-=._:/]+$"`. The crate's reader of it — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:583-591:
```
/// The expression read as it is written: at least one character, and every one of them
/// inside its character class — the ASCII letters, `_`, and the `+`-to-`=` range its
/// `+-=` spells, which covers `+ , - . / 0-9 : ; < =`.
pub fn tag_key_within_modelled_form(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|character| matches!(character, 'a'..='z' | 'A'..='Z' | '_' | '+'..='='))
}
```

The under-count: clauses are deduplicated by `(path, requirement)` — services/service-com-amazonaws-ssmsap-ssmsap/src/service.rs:285-295:
```
    let mut stated: HashSet<(String, String)> = HashSet::new();
    let mut clauses: Vec<String> = Vec::new();
    for violation in violations {
        let (path, depth) = collapsed(&violation.path);
        let mut requirement = requirement(&violation.kind)?;
        for _ in 0..depth {
            requirement = format!("{ELEMENT_CONSTRAINT_OPEN}{requirement}]");
        }
        if !stated.insert((path.to_string(), requirement.clone())) {
            continue;
        }
```
so `{"1.member": <too long>, "2.member": <too long>}` both collapse to `("tags", "Member must satisfy constraint: [Member must have length less than or equal to 256]")` and only one clause is emitted.

The comment's factual claim is refuted by the model: `ApplicationCredentialList` (list of the structure `ApplicationCredential`), `ComponentInfoList` (list of `ComponentInfo`) and `FilterList` (list of `Filter`) are all INPUT lists of this service — services/service-com-amazonaws-ssmsap-ssmsap/OPERATIONS.md:177 (`Credentials` / `ComponentsInfo` on RegisterApplication), :227 (`CredentialsToAddOrUpdate` / `CredentialsToRemove` on UpdateApplicationSettings) and :91/:115/:131/:139 (`Filters` on ListApplications / ListConfigurationCheckOperations / ListOperationEvents / ListOperations).

Test coverage: tests/all/tag_key_form.rs pins the map-KEY pattern refusal (`"1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys ..."`, tag_key_form.rs:60) and tests/all/list_element_validation_messages.rs pins genuine list-element clauses; no test exercises a `Tags` VALUE violation under a key spelled `<digits>.member`, so nothing pins the current output.

## Steps to Reproduce

1. Start the emulator and POST `/tags/<any ssm-sap resource ARN>` (TagResource) with body `{"tags": {"1.member": "<257 'a' characters>"}}`. The key satisfies the model's `TagKey` pattern `^[a-zA-Z+-=._:/]+$`; the value breaks `TagValue`'s `@length(1..256)`.
2. Read the `ValidationException` message. Expected (the framework's own clause for a map entry, which the walk reports at `tags.1.member`): `1 validation error detected: Value '<aaa...>' at 'tags.1.member' failed to satisfy constraint: Member must have length less than or equal to 256`.
3. Actual: `collapsed()` (src/service.rs:208-221) strips `.1.member` via `list_of_element`, so the clause is `1 validation error detected: Value '[<aaa...>]' at 'tags' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256]` — the member is the map, the requirement is nested as a list-element requirement, and the single value is bracketed as a list.
4. Repeat with `{"tags": {"1.member": "<257 a's>", "2.member": "<257 a's>"}}`. Both violations collapse to the same `(path, requirement)` pair at src/service.rs:293, so the envelope still reports `1 validation error detected` and only one of the two bad entries is named.
5. Send the same body to `/register-application` as `RegisterApplication$Tags` (the same `TagMap`) and observe the same clause, since every operation is served through `StatedPerOperation` -> `constraint_message` (src/service.rs:532-546, 597-608).
