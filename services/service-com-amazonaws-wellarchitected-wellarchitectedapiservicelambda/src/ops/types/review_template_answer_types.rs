// SPDX-License-Identifier: CC0-1.0

//! `ReviewTemplateAnswer`: the projection of one question of one lens review of a review
//! template that `GetReviewTemplateAnswer` and `UpdateReviewTemplateAnswer` both answer
//! with.
//!
//! This is the ONE review-template answer projection of that shape this crate has, so what
//! it declares is what every read and every write of such an answer reports.
//!
//! It is declared here rather than beside the other modelled shapes because AWS answers
//! those calls with one member the upstream model does not declare, and that model is kept
//! exactly as the update wrote it (see `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `Status` — the acknowledgement state of the lens upgrade the answer is waiting on,
//!   carried once the template's lens review has been moved to a later version of its lens
//!   and absent for a review no upgrade has moved
//!   ([`crate::state::review_template_answer`] decides the value). The model declares
//!   neither the member nor a shape of that name.
//!
//! So the type is generated, like every other modelled shape, from a model file — the
//! small overlay `smithy-model/local-additions.json`, which restates the members the model
//! declares, with their own targets so every length, pattern and enum constraint is
//! captured exactly as the model spells it, and adds the one it lacks. Nothing about the
//! wire is hand-written: the member names, the shape ids and the constraints all come from
//! that file.
//!
//! `types/mod.rs` re-exports this `ReviewTemplateAnswer` EXPLICITLY, so it is the one every
//! `use super::types::*` resolves: the generated `shared_types` declares the modelled shape
//! of the same name, and an explicit re-export takes precedence over the glob that would
//! otherwise make the name ambiguous.
//!
//! `tests/all/answer_lens_content_members.rs` pins the member on the wire.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

#[smithy_macros::smithy(shape = "com.amazonaws.wellarchitected#ReviewTemplateAnswer")]
#[derive(Debug, Clone, Default)]
pub struct ReviewTemplateAnswer {
    /// The member the upstream model does not declare: the acknowledgement state of the
    /// lens upgrade this answer is waiting on. Reported only once the answer's lens review
    /// has been upgraded, because an answer of a review nothing has upgraded is waiting on
    /// no upgrade at all.
    pub status: Option<String>,
    pub question_id: Option<String>,
    pub pillar_id: Option<String>,
    pub question_title: Option<String>,
    pub question_description: Option<String>,
    pub improvement_plan_url: Option<String>,
    pub helpful_resource_url: Option<String>,
    pub helpful_resource_display_text: Option<String>,
    pub choices: Option<Vec<Choice>>,
    pub selected_choices: Option<Vec<String>>,
    pub choice_answers: Option<Vec<ChoiceAnswer>>,
    pub is_applicable: Option<bool>,
    pub answer_status: Option<String>,
    pub notes: Option<String>,
    pub reason: Option<String>,
}
