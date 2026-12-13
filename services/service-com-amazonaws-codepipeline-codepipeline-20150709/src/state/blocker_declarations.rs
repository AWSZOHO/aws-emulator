// SPDX-License-Identifier: CC0-1.0

//! The blocker declarations a stage carries, and the one law stated over them.
//!
//! `StageDeclaration$blockers` is a LIST of `BlockerDeclaration { name, type }`, and a
//! blocker is addressed within its stage by its name, so one stage cannot declare two
//! blockers under one name. `CreatePipeline` and `UpdatePipeline` both model
//! `InvalidBlockerDeclarationException` for exactly that defect, so the law is stated
//! here once and both operations refuse a declaration that breaks it with the error shape
//! modelling it.

use super::*;

/// The message `InvalidBlockerDeclarationException` carries when one stage declares two
/// blockers under one name.
///
/// Built from the request: the repeated blocker name and the stage whose declaration
/// repeats it, in the same template the sibling per-stage name laws are worded with
/// ([`super::duplicate_action_name_message`]).
pub fn duplicate_blocker_name_message(blocker_name: &str, stage_name: &str) -> String {
    format!("Blocker name '{blocker_name}' is used more than once in pipeline stage '{stage_name}'")
}

/// Refuse a declaration whose stage repeats a blocker name.
///
/// A SET per stage, so the walk stays linear in the declared blocker count.
pub fn validate_blockers(declaration: &PipelineDeclaration) -> Result<(), DeclarationProblem> {
    for stage in &declaration.stages {
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for blocker in stage.blockers.iter().flatten() {
            if !names.insert(blocker.name.as_str()) {
                return Err(DeclarationProblem::Blocker(duplicate_blocker_name_message(
                    &blocker.name,
                    &stage.name,
                )));
            }
        }
    }
    Ok(())
}
