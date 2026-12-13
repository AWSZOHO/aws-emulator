// SPDX-License-Identifier: CC0-1.0

//! The member path a boundary refusal of this service NAMES: the model's own traversal
//! from the operation's input to the offending member.
//!
//! THE RULE and its whole implementation are the tree's one statement of it,
//! [`service_common::member_path`] — every service whose model nests a `@required` member
//! under a union states the same rule, and the reading of a reported path back against the
//! shape graph belongs with that rule rather than beside it. What stays here is this
//! service's own model being the graph the paths of ITS operations are read against
//! ([`super::MODELLED_PATHS`]), and the test below, which pins the rule against that model.

pub use service_common::member_path::ModelledPaths;

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's own model: the graph the paths below are read against.
    fn modelled_paths() -> ModelledPaths {
        ModelledPaths::from_model(super::super::MODEL_JSON.as_str())
    }

    /// RULE: a path that crossed a union is read back as the model traverses it — the
    /// variant's own member name among the segments — while a path that already names every
    /// member of its traversal is left exactly as it is.
    ///
    /// Sources: `smithy_query(query="closure",
    /// operation="InvokeDataAutomationLibraryIngestionJob")` for the union chain
    /// (`InputConfiguration.inlinePayload` -> `InlinePayload` = union{`upsertEntitiesInfo`
    /// -> list of `UpsertEntityInfo` = union{`vocabulary` -> `VocabularyEntityInfo`},
    /// `deleteEntitiesInfo` -> `DeleteEntitiesInfo`}), and
    /// `smithy_query(query="operation", operation="CreateDataAutomationLibrary")` for the
    /// paths that cross none.
    #[test]
    fn a_path_is_read_as_the_model_traverses_it() {
        let paths = modelled_paths();
        // (case, the path the read reports, the path the model traverses)
        let rows: [(&str, &str, &str); 10] = [
            (
                "a member under a union, a list and a second union",
                "inputConfiguration.inlinePayload.1.member.phrases",
                "inputConfiguration.inlinePayload.upsertEntitiesInfo.1.member.vocabulary.phrases",
            ),
            (
                "another element of the same list",
                "inputConfiguration.inlinePayload.7.member.language",
                "inputConfiguration.inlinePayload.upsertEntitiesInfo.7.member.vocabulary.language",
            ),
            (
                "a member of a list nested under the variant",
                "inputConfiguration.inlinePayload.2.member.phrases.3.member.text",
                "inputConfiguration.inlinePayload.upsertEntitiesInfo.2.member.vocabulary.phrases.\
                 3.member.text",
            ),
            (
                "the other variant of the same union, which targets a structure",
                "inputConfiguration.inlinePayload.entityIds",
                "inputConfiguration.inlinePayload.deleteEntitiesInfo.entityIds",
            ),
            (
                "a path that already names its variants is unchanged",
                "inputConfiguration.inlinePayload.upsertEntitiesInfo.1.member.vocabulary.phrases",
                "inputConfiguration.inlinePayload.upsertEntitiesInfo.1.member.vocabulary.phrases",
            ),
            (
                "a path crossing no union: a nested structure member",
                "outputConfiguration.s3Uri",
                "outputConfiguration.s3Uri",
            ),
            (
                "a path crossing no union: two levels of structure",
                "notificationConfiguration.eventBridgeConfiguration.eventBridgeEnabled",
                "notificationConfiguration.eventBridgeConfiguration.eventBridgeEnabled",
            ),
            (
                "a path crossing no union: a member of a list element",
                "tags.2.member.value",
                "tags.2.member.value",
            ),
            ("a top-level member", "libraryName", "libraryName"),
            (
                "a member no shape of this model declares",
                "somethingElse.notAMember",
                "somethingElse.notAMember",
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = paths.modelled(reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
