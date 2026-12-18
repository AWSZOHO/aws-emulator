Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 0614b3d619b709f818fdff38a4dad06cd8227637

# The indexed-parameter-group rule is implemented twice in QueryParameters, so the two copies can drift

_Filed: 2026-12-18T09:20:54Z_
_Operation: GetExport | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0614b3d619b709f818fdff38a4dad06cd8227637`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`QueryParameters` states ONE rule for reading an indexed parameter group of this endpoint's 2009-04-15 wire (module doc: the group is matched by its prefix, the index is read as a NUMBER whatever the numbers are, the group is returned in index order, a first occurrence wins, and a field whose shape does not fit the group is skipped). That one rule is then written out twice, once in `indexed_members` and once in `indexed_values`; the two bodies differ only in whether a third `<Member>` segment is expected. Every clause is duplicated: the `field.split('.')` destructuring, the `index.parse::<u32>()` skip, the `if name != prefix { continue }` membership test, the `or_insert` first-occurrence-wins rule, and the `BTreeMap<u32, _>` that supplies the numeric ordering. A change to any one clause — what counts as a group member, which occurrence wins, how a non-numeric index is treated — has to be made in both places or the two readers stop agreeing, although the module documents them as one rule and the readers feed the same actions (`requested_names` reads `AttributeName.N` through `indexed_values`, while `submitted_writes`, `submitted_targets` and `submitted_conditions` read `Attribute.N` / `Expected.N` through `indexed_members`). Extracting the shared prefix/index/first-occurrence splitter leaves every response byte-identical and every existing test untouched.

## Evidence

The single rule the module states — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/parameters.rs:13-17:
```
//! A LIST parameter is indexed — `Attribute.0.Name`, `Attribute.1.Value`,
//! `AttributeName.2` — and the API documents the index as "N", with no requirement that
//! the indexes be contiguous or start anywhere in particular. So an indexed group is read
//! by its index whatever the numbers are, in index order, and a parameter whose shape
//! does not fit the group is simply not part of it.
```
Copy 1 — parameters.rs:83-104:
```
    pub fn indexed_members(&self, prefix: &str) -> Vec<(u32, BTreeMap<&str, &str>)> {
        let mut groups: BTreeMap<u32, BTreeMap<&str, &str>> = BTreeMap::new();
        for (field, value) in &self.fields {
            let mut parts = field.split('.');
            let (Some(name), Some(index), Some(member), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Ok(index) = index.parse::<u32>() else {
                continue;
            };
            if name != prefix {
                continue;
            }
            groups
                .entry(index)
                .or_default()
                .entry(member)
                .or_insert(value.as_str());
        }
        groups.into_iter().collect()
    }
```
Copy 2 — parameters.rs:111-127, the same five clauses again:
```
    pub fn indexed_values(&self, prefix: &str) -> Vec<(u32, &str)> {
        let mut values: BTreeMap<u32, &str> = BTreeMap::new();
        for (field, value) in &self.fields {
            let mut parts = field.split('.');
            let (Some(name), Some(index), None) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let Ok(index) = index.parse::<u32>() else {
                continue;
            };
            if name != prefix {
                continue;
            }
            values.entry(index).or_insert(value.as_str());
        }
        values.into_iter().collect()
    }
```
The doc of copy 2 even points at copy 1 as the authority for the shared clause — parameters.rs:107-110: "each paired with its own index so a refusal can name the parameter the request actually sent — exactly as [`Self::indexed_members`] pairs a group with its index."
Existing tests that cover both copies and must stay unchanged: parameters.rs:185-207 `indexed_members_are_grouped_by_their_index_in_numeric_order` (asserts numeric ordering of indexes 2 and 10 and that `Nonsense.x.Name` is skipped) and parameters.rs:209-220 `indexed_values_read_a_list_whose_members_are_the_values` (asserts index order for `AttributeName.0`/`.1` and that `AttributeName.bad` is skipped).

## Steps to Reproduce

1. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/parameters.rs and read the module doc at lines 13-17, which states ONE rule for reading an indexed parameter group.
2. Read `indexed_members` (lines 83-105) and `indexed_values` (lines 111-127) side by side: the prefix-match, `index.parse::<u32>()` skip, first-occurrence `or_insert` and `BTreeMap<u32, _>` ordering clauses appear in both.
3. Change one clause in one copy only — e.g. make a non-numeric index a refusal instead of a skip, or make the LAST occurrence win — and observe that the other reader keeps the old rule, so `AttributeName.N` (GetAttributes) and `Attribute.N` / `Expected.N` (PutAttributes, DeleteAttributes) would no longer read an indexed group the same way.
4. Confirm the two existing tests at parameters.rs:185-207 and 209-220 each exercise only one copy, so a drift between them is not caught.
