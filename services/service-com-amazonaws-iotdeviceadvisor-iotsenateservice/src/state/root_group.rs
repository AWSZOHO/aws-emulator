// SPDX-License-Identifier: CC0-1.0

//! The FORM a suite definition's root group is stored and read back in.
//!
//! `SuiteDefinitionConfiguration$rootGroup` is modelled as an opaque string
//! (`smithy_query(query="shape",shape="SuiteDefinitionConfiguration")`: a `RootGroup`,
//! `len 0..2048`, "gets the test suite root group"), so the JSON DOCUMENT inside it — the
//! tree of groups whose leaves each name the catalog test they run, which
//! [`super::suite_execution`] reads the suite's test cases out of — is not modelled there and
//! is read and written here.
//!
//! The service does not keep the document as an opaque blob of the caller's text: it keeps the
//! document, so every `test` block of a stored root group carries that block's whole member set
//! — the catalog test's `id`, the `testCase` it runs and the `version` of it — and a member the
//! caller did not name is answered as an explicit `null` rather than being absent: a client
//! that reads the member (rather than looking the key up first) finds it on every block of
//! every suite it declared, which is exactly what makes a declared-against-reported comparison
//! of the document terminate.
//!
//! FILLING THOSE MEMBERS IN IS THE ONLY CHANGE, deliberately: a document that already carries
//! every member of every block, and a value that is no document at all (the member is an opaque
//! string, so a caller may store anything inside its length bound), are kept exactly as the
//! caller wrote them — character for character, with their own key order and spacing. So what
//! this reading can do to a caller's value is bounded to the members the service's own form
//! always carries, and a document this service has nothing to add to is never rewritten.

use ::serde_json::Value;

/// The member one level of a root-group document carries its nested groups and cases under,
/// and the one a case carries the catalog test it runs under — the two keys the document's
/// own shape is written in (`{"tests":[{"name":…,"test":{"id":…}}]}`), which
/// [`super::suite_execution`] reads the suite's plan through.
const TESTS_MEMBER: &str = "tests";
const TEST_MEMBER: &str = "test";

/// The members one `test` block of a root-group document carries, which a stored document
/// carries whether or not the caller named them.
///
/// Source: the block Device Advisor's test suite definition document writes a test case's
/// catalog test as — the test's `id`, the `testCase` of it that is run, and its `version`
/// (`{"test":{"id":"MQTT_Connect","testCase":null,"version":"0.0.0"}}`). Sorted, as a
/// serialized object's members are.
pub const TEST_BLOCK_MEMBERS: &[&str] = &["id", "testCase", "version"];

/// The longest root group a read may answer: `RootGroup`'s own modelled bound
/// (`len 0..2048`).
///
/// Filling a block's absent members makes the document LONGER, and what a read answers has to
/// stay a value of the member it is answered in — so a document the filling would push past
/// the bound is answered as the caller wrote it instead.
const MAX_ROOT_GROUP_LENGTH: usize = 2048;

/// `root_group` as this service stores it: the same document with every `test` block filled
/// out to its whole member set ([`TEST_BLOCK_MEMBERS`]).
///
/// Idempotent, and it never changes a value the caller named: a member already there keeps
/// its value, and a root group that is no document, one holding no `test` block, and one
/// whose blocks are already complete are answered unchanged.
pub fn normalized_root_group(root_group: &str) -> String {
    let Ok(mut document) = ::serde_json::from_str::<Value>(root_group) else {
        return root_group.to_string();
    };
    if !fill_test_blocks(&mut document, super::suite_execution::MAX_GROUP_DEPTH) {
        return root_group.to_string();
    }
    let normalized = document.to_string();
    if normalized.chars().count() > MAX_ROOT_GROUP_LENGTH {
        return root_group.to_string();
    }
    normalized
}

/// Fill out the `test` block of `node` and of every group nested under it, `depth` levels
/// deep; `true` when any member was filled in, which is what says the document changed at all.
///
/// The walk mirrors the one that reads the suite's plan out of the same document
/// ([`super::suite_execution`]): one level holds either cases (an entry carrying a `test`) or
/// further groups (an entry carrying its own `tests`), a real document nests the two, and the
/// depth the caller's document nests to is BOUNDED rather than followed to wherever the value
/// happens to end.
fn fill_test_blocks(node: &mut Value, depth: usize) -> bool {
    let Some(object) = node.as_object_mut() else {
        return false;
    };
    let mut filled = false;
    if let Some(test) = object.get_mut(TEST_MEMBER).and_then(Value::as_object_mut) {
        for member in TEST_BLOCK_MEMBERS {
            if !test.contains_key(*member) {
                test.insert((*member).to_string(), Value::Null);
                filled = true;
            }
        }
    }
    if let Some(remaining) = depth.checked_sub(1) {
        for nested in object
            .get_mut(TESTS_MEMBER)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            filled |= fill_test_blocks(nested, remaining);
        }
    }
    filled
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// Every `test` block the document `root_group` spells, in document order, as parsed JSON.
    fn test_blocks(root_group: &str) -> Vec<Value> {
        fn collect(node: &Value, into: &mut Vec<Value>) {
            if let Some(test) = node.get(TEST_MEMBER) {
                into.push(test.clone());
            }
            for nested in node
                .get(TESTS_MEMBER)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                collect(nested, into);
            }
        }
        let document: Value =
            ::serde_json::from_str(root_group).expect("a stored root group is still a document");
        let mut blocks = Vec::new();
        collect(&document, &mut blocks);
        blocks
    }

    /// RULE: a stored root group's every `test` block carries the block's whole member set,
    /// a member the caller did not name being an explicit null — over documents differing in
    /// which members a block names, how many blocks there are and how deeply they nest.
    #[test]
    fn every_stored_test_block_carries_its_whole_member_set() {
        // (case, the document as submitted, the blocks it must read back as)
        let rows: Vec<(&str, String, Vec<Value>)> = vec![
            (
                "a block naming the test and its version",
                r#"{"configuration":{},"tests":[{"name":"group","configuration":{},
                   "tests":[{"name":"case","configuration":{},
                   "test":{"id":"MQTT_Connect","version":"0.0.0"}}]}]}"#
                    .to_string(),
                vec![json!({"id": "MQTT_Connect", "testCase": null, "version": "0.0.0"})],
            ),
            (
                "a block naming only the test",
                r#"{"tests":[{"name":"case","test":{"id":"MQTT_Publish"}}]}"#.to_string(),
                vec![json!({"id": "MQTT_Publish", "testCase": null, "version": null})],
            ),
            (
                "a block that already names every member",
                r#"{"tests":[{"name":"case","test":{"id":"MQTT_Subscribe","testCase":"tc-1",
                   "version":"1.2.3"}}]}"#
                    .to_string(),
                vec![json!({"id": "MQTT_Subscribe", "testCase": "tc-1", "version": "1.2.3"})],
            ),
            (
                "several blocks across two groups",
                r#"{"tests":[{"name":"first","tests":[
                   {"name":"a","test":{"id":"MQTT_Connect","version":"0.0.0"}},
                   {"name":"b","test":{"id":"MQTT_Publish","testCase":"tc-2"}}]},
                   {"name":"second","tests":[{"name":"c","test":{"id":"MQTT_Subscribe"}}]}]}"#
                    .to_string(),
                vec![
                    json!({"id": "MQTT_Connect", "testCase": null, "version": "0.0.0"}),
                    json!({"id": "MQTT_Publish", "testCase": "tc-2", "version": null}),
                    json!({"id": "MQTT_Subscribe", "testCase": null, "version": null}),
                ],
            ),
            (
                "a case written directly under the root",
                r#"{"name":"root","test":{"id":"MQTT_Connect"}}"#.to_string(),
                vec![json!({"id": "MQTT_Connect", "testCase": null, "version": null})],
            ),
            (
                "a block nested as deep as the walk follows",
                nested(super::super::suite_execution::MAX_GROUP_DEPTH - 1),
                vec![json!({"id": "MQTT_Connect", "testCase": null, "version": null})],
            ),
        ];

        for (case, submitted, expected) in rows {
            let stored = normalized_root_group(&submitted);
            let blocks = test_blocks(&stored);
            assert_eq!(
                blocks, expected,
                "case {case:?}: expected the filled-out blocks {expected:?}, got {blocks:?} in \
                 {stored:?}"
            );
            assert_eq!(
                test_blocks(&normalized_root_group(&stored)),
                blocks,
                "case {case:?}: storing an already stored document changes nothing"
            );
        }
    }

    /// One `MQTT_Connect` case naming no test case, reached through `levels` nested groups.
    fn nested(levels: usize) -> String {
        let mut document = r#"{"name":"deep","test":{"id":"MQTT_Connect"}}"#.to_string();
        for _ in 0..levels {
            document = format!(r#"{{"name":"g","tests":[{document}]}}"#);
        }
        document
    }

    /// RULE: a root group with nothing to fill out is stored as the caller wrote it,
    /// character for character — a value that is no document at all included.
    #[test]
    fn a_root_group_with_nothing_to_fill_out_is_stored_unchanged() {
        let rows: Vec<(&str, String)> = vec![
            ("no document at all", "g".to_string()),
            ("an empty string", String::new()),
            ("a root group of separators", "root/group/of/its/own".to_string()),
            ("an empty document", "{}".to_string()),
            ("a document holding no test block", r#"{"configuration":{},"tests":[{"name":"g","configuration":{}}]}"#.to_string()),
            (
                "a complete block, written in the caller's own key order",
                r#"{"tests":[{"test":{"version":"0.0.0","testCase":null,"id":"MQTT_Connect"},"name":"c"}]}"#
                    .to_string(),
            ),
            (
                "a test block that is not an object",
                r#"{"tests":[{"name":"c","test":"MQTT_Connect"}]}"#.to_string(),
            ),
            (
                "a block nested past the depth the walk follows",
                nested(super::super::suite_execution::MAX_GROUP_DEPTH + 2),
            ),
            (
                "a document the filling would push past the modelled maximum",
                at_the_modelled_maximum(),
            ),
        ];

        for (case, submitted) in rows {
            let stored = normalized_root_group(&submitted);
            assert_eq!(
                stored, submitted,
                "case {case:?}: expected the caller's own text, got {stored:?}"
            );
        }
    }

    /// A document whose `test` block names no `testCase`, padded with a group name until it
    /// is exactly as long as the member admits — so filling the block out would answer a
    /// value longer than `RootGroup`.
    fn at_the_modelled_maximum() -> String {
        let skeleton = r#"{"tests":[{"name":"","test":{"id":"MQTT_Connect","version":"0.0.0"}}]}"#;
        let padding = MAX_ROOT_GROUP_LENGTH - skeleton.chars().count();
        let document = skeleton.replace(r#""name":"""#, &format!(r#""name":"{}""#, "g".repeat(padding)));
        assert_eq!(
            document.chars().count(),
            MAX_ROOT_GROUP_LENGTH,
            "the padded document is exactly as long as the member admits"
        );
        document
    }
}
