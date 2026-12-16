Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 3722f48851f53b16a9bf8ace1a3de0c9bba9bb22

# ChangeSetName predicate reads `\s` as Unicode while its own doc declares the published pattern's classes ASCII

_Filed: 2026-12-16T19:48:48Z_
_Operation: StartChangeSet | Class: validation_

> _Note: this issue was identified against the code base at commit `3722f48851f53b16a9bf8ace1a3de0c9bba9bb22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartChangeSet` takes `ChangeSetName` off the boundary walk (`skip_validation = ["Catalog", "ChangeSetName", "ClientRequestToken"]`) and judges it with `crate::state::is_change_set_name`, which the crate documents as the published pattern `^[\w\s+=.:@-]{1,100}$` "as a predicate" and explicitly declares is read with ASCII character classes so that no name is "quietly accepted against a wider class than the pattern the caller was told to satisfy".

The predicate breaks that rule for half of the very character set it implements: `\w` is spelled out with `is_ascii_alphanumeric()` + `'_'` (ASCII, as the doc says), but `\s` is spelled out with Rust's `char::is_whitespace()`, which is the Unicode `White_Space` property. So a name containing U+00A0 (no-break space), U+3000 (ideographic space), U+2028 (line separator) or U+2029 (paragraph separator) is accepted, stored on the change-set record, and then reported back by `DescribeChangeSet` / `ListChangeSets` in `ChangeSetName` — whose shape carries `@pattern("^[\w\s+=.:@-]+$")`, the very pattern the refusal sentence quotes at the caller. The same predicate is also the `ChangeSetName` filter-value form (`crate::state::filter_value_form`), so the same wider class is accepted there.

U+2028/U+2029 make the contradiction internal and concrete: this crate's own `is_line_break` lists both as line terminators, and its `DetailSyntax::OneLine` form rejects a details value carrying one, while `is_change_set_name` admits one in a change set name.

A secondary symptom of the same confusion sits in `DetailSyntax::NonBlankStart`, which implements the modelled `^\S+[\S\s]*$` of `EntityNameString` with `!c.is_whitespace()` — Unicode again, this time STRICTER than the pattern it claims to be, so a change whose `ProductTitle` begins with U+00A0 is failed by `details_defects` against a form the quoted pattern admits. Both sides of the pattern should be read the one way the crate says it reads them.

## Evidence

The rule the code is under, `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:4055-4062`:

```
/// Whether `value` is a `ChangeSetName`: [`CHANGE_SET_NAME_PATTERN`] as a
/// predicate — one to [`CHANGE_SET_NAME_MAX`] characters of `\w` (an ASCII word
/// character), `\s` (whitespace) or `+=.:@-`.
///
/// `\w` is read as ASCII, not Unicode: the pattern is the one the service
/// publishes and its `\w` is the ASCII class, so a name of letters outside ASCII
/// is refused rather than quietly accepted against a wider class than the
/// pattern the caller was told to satisfy.
```

The code that breaks it, `src/state.rs:4063-4071` — ASCII for `\w`, Unicode for `\s`:

```
pub fn is_change_set_name(value: &str) -> bool {
    (1..=CHANGE_SET_NAME_MAX).contains(&value.chars().count())
        && value.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || c.is_whitespace()
                || c == '_'
                || matches!(c, '+' | '=' | '.' | ':' | '@' | '-')
        })
}
```

The pattern the refusal quotes back, `src/state.rs:4050`:
`pub const CHANGE_SET_NAME_PATTERN: &str = r"^[\w\s+=.:@-]{1,100}$";`

The member the accepted value is then reported in (smithy_query shape=ChangeSetName):
`{"ChangeSetName": {"type": "string", "length": {"min": 1, "max": 100}, "pattern": "^[\\w\\s+=.:@-]+$"}}` — targeted by `DescribeChangeSetResponse$ChangeSetName` and `ChangeSetSummaryListItem$ChangeSetName` (`OPERATIONS.md:59`, `OPERATIONS.md:89`).

The handler that relies on the predicate, `src/ops/start_change_set.rs:197-204`:

```
        if let Some(name) = input.change_set_name.as_deref() {
            if !crate::state::is_change_set_name(name) {
                return Err(StartChangeSetErrorModeled::ValidationException(
                    crate::state::invalid_change_set_name(name),
                )
```

The same crate treating U+2028/U+2029 as line terminators it excludes elsewhere, `src/state/detail_contracts.rs:98-102`:

```
/// Whether `c` is a line terminator — a character `.` does not match, which is
/// what makes `^(.)+$` a single-line value.
pub(super) fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
```

The secondary symptom, `src/state/detail_contracts.rs:21-23` and `:52`:

```
    /// `EntityNameString`'s `^\S+[\S\s]*$`: a value whose first character is
    /// not whitespace.
    NonBlankStart,
...
            Self::NonBlankStart => value.chars().next().is_some_and(|c| !c.is_whitespace()),
```

The sibling predicate that does read its class as ASCII, `src/state/detail_contracts.rs:31-34` / `:55-60`: "`ResourceId`'s `^[\w\-]+$`: one or more word characters (an ASCII letter, digit or underscore, as `\w` stands for in the regular expressions a `@pattern` is)" implemented with `c.is_ascii_alphanumeric() || matches!(c, '_' | '-')`.

Test coverage: the suite already reasons about exactly these code points but never sends one as a `ChangeSetName` — `tests/all/reserved_tag_key_single_line_refusal.rs:75-91` enumerates `('\u{2028}', Zl)`, `('\u{2029}', Zp)` and `('\u{a0}', Zs)`, `('\u{3000}', Zs)` for TAG KEYS only, and `tests/all/single_line_refusal_messages.rs:58-60` for message escaping. No test in `tests/all/` pins a change set name containing a non-ASCII whitespace character, so nothing fixes the current reading in place.

## Steps to Reproduce

1. POST /StartChangeSet with Catalog=AWSMarketplace, ChangeSetName="a\u{2028}b" (a line separator between two letters) and ChangeSet=[{ChangeType:"CreateProduct", Entity:{Type:"AmiProduct@1.0"}, Details:"{}"}].
2. Observe 200: `is_change_set_name` accepted the name because `c.is_whitespace()` is true for U+2028, even though the pattern the service quotes back for this member (`^[\w\s+=.:@-]{1,100}$`) is documented at src/state.rs:4059-4062 as being read with ASCII classes, and the crate's own `is_line_break` (src/state/detail_contracts.rs:101) lists U+2028 as a line terminator.
3. GET /DescribeChangeSet?catalog=AWSMarketplace&changeSetId=<id> and read `ChangeSetName`: the stored value carrying U+2028 is reported in a member whose shape declares `@pattern("^[\w\s+=.:@-]+$")`.
4. Repeat with ChangeSetName="a\u{a0}b" (U+00A0) and with ChangeSetName="a\u{3000}b" (U+3000) — both accepted and stored the same way.
5. For the secondary symptom: POST /StartChangeSet with Intent=APPLY and Details={"ProductTitle":"\u{a0}title"}; once the change set settles, DescribeChangeSet reports the change with an `ErrorDetailList` entry from `details_defects`, because `NonBlankStart` (src/state/detail_contracts.rs:52) reads `\S` as Unicode and refuses a leading U+00A0 that the quoted `^\S+[\S\s]*$` admits.
