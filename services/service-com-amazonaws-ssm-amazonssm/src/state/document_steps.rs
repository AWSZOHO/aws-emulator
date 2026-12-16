// SPDX-License-Identifier: CC0-1.0

//! The agreement between the TWO readers of the steps a document declares.
//!
//! A `mainSteps` body is read twice by this service: once when a write supplies it, to hold
//! each step to the members a step is read by ([`super::documents::step_details`]), and again
//! when an Automation execution WALKS those steps
//! ([`super::automation::runbook::steps_of`]). Two readers of one declaration can drift —
//! a body the write accepts and the walk cannot read is a document the service registers and
//! then cannot run, and a body the write refuses that the walk would have read is a document
//! a caller is refused for nothing — so the agreement between them is pinned here, beside
//! neither of them.
//!
//! The module carries no code of its own: the rules live with the readers that apply them,
//! and what is asserted here is that they say the same thing about the same body — so it is
//! compiled for the tests alone.

#[cfg(test)]
mod tests {
    use crate::state::automation::runbook;
    use crate::state::step_detail_rejection;

    /// RULE: a step declaration is read by the members a step is addressed and run by, and
    /// BOTH readers of a body agree on it — the write's own check and the walk that runs the
    /// steps refuse exactly the declarations that are missing one of those members.
    ///
    /// The rows differ along which member a step omits, which step of the body carries the
    /// fault, and how the body is written.
    #[test]
    fn both_readers_of_a_step_agree_on_what_a_step_declares() {
        // (case, the body, whether a step of it is readable at all)
        let rows: Vec<(&str, &str, bool)> = vec![
            (
                "a step declaring both members",
                r#"{"schemaVersion":"0.3","mainSteps":[{"name":"a","action":"aws:sleep","inputs":{"Duration":"PT0S"}}]}"#,
                true,
            ),
            (
                "a step declaring no action",
                r#"{"schemaVersion":"0.3","mainSteps":[{"name":"a","inputs":{}}]}"#,
                false,
            ),
            (
                "a step declaring no name",
                r#"{"schemaVersion":"0.3","mainSteps":[{"action":"aws:sleep","inputs":{"Duration":"PT0S"}}]}"#,
                false,
            ),
            (
                "a later step declaring no action",
                r#"{"schemaVersion":"0.3","mainSteps":[{"name":"a","action":"aws:sleep","inputs":{"Duration":"PT0S"}},{"name":"b"}]}"#,
                false,
            ),
            (
                "a YAML body whose step declares both members",
                "schemaVersion: '0.3'\nmainSteps:\n  - name: a\n    action: 'aws:sleep'\n    inputs:\n      Duration: PT0S\n",
                true,
            ),
            (
                "a YAML body whose step declares no action",
                "schemaVersion: '0.3'\nmainSteps:\n  - name: a\n    inputs: {}\n",
                false,
            ),
        ];

        for (case, content, readable) in rows {
            let refused_by_the_write = step_detail_rejection(content);
            assert_eq!(
                refused_by_the_write.is_none(),
                readable,
                "case {case:?}: the write's own reading must {} the body, got \
                 {refused_by_the_write:?}",
                if readable { "accept" } else { "refuse" }
            );
            let read_by_the_walk = runbook::steps_of(content);
            assert_eq!(
                read_by_the_walk.is_ok(),
                readable,
                "case {case:?}: the walk that runs the steps must {} the same body, got \
                 {read_by_the_walk:?}",
                if readable { "read" } else { "refuse" }
            );
        }
    }
}
