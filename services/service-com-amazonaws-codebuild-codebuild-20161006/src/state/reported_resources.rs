// SPDX-License-Identifier: CC0-1.0

//! What a READ of a taggable CodeBuild resource reports, as against what is stored.
//!
//! # The rule this module implements
//!
//! A projection the service builds by READING a stored resource states the resource's
//! tag set: a resource holding no tag reports `tags` as an EMPTY list rather than
//! leaving the member out, so a client never has to tell "holds no tag" from "tags not
//! reported". Both tag lists this service declares are bounded `@length(min: 0, max:
//! 50)`, so the empty list is a tag set a resource may hold. The calls that WRITE a
//! resource for the first time echo the record they just stored and nothing more, which
//! is why the member is materialised on the read rather than when the record is
//! persisted.

use super::*;

/// One project as a READ reports it: the stored record with its webhook's `secret`
/// withheld.
///
/// `Webhook$secret` is "the secret token of the associated repository" — the value the
/// repository provider signs its payloads with. AWS hands it to the call that MINTED it
/// and to no other: the webhook-creating call (documented under `manualCreation` as
/// returning "payloadUrl and secret values for the webhook"), and an update that rotated
/// it. Every other projection of a project is a REPORT of the resource, and a report does
/// not carry a secret, so a principal holding only a reporting permission is never handed
/// the hook's signing secret. The stored record keeps the secret, so the webhook goes on
/// being the one the provider signs for; only what is reported drops it.
pub fn project_without_webhook_secret(mut project: Project) -> Project {
    if let Some(webhook) = project.webhook.as_mut() {
        webhook.secret = None;
    }
    project
}

/// One project as a READ of the stored record REPORTS it: the stored record with its webhook's
/// `secret` withheld ([`project_without_webhook_secret`]) and its tag set stated.
///
/// `Project$tags` is a `TagList` the model bounds at `@length(min: 0, max: 50)`, so the
/// empty list is a tag set a project may hold, and the report of a resource states the
/// set it holds rather than leaving a client to tell "no tags" from "tags not reported":
/// a project created with no tags reads back with `tags` present and EMPTY. It covers every
/// projection built by reading the stored record — the batch read, and the report an update
/// gives of the record it changed — while the call that CREATES the project echoes what it
/// stored.
pub fn reported_project(project: Project) -> Project {
    let mut project = project_without_webhook_secret(project);
    project.tags = Some(project.tags.unwrap_or_default());
    project
}

/// One report group as a READ of the stored record reports it: its tag set stated.
///
/// `ReportGroup$tags` is the same `TagList` the model bounds at `@length(min: 0, max:
/// 50)`, so this is [`reported_project`]'s rule on the other resource this service tags:
/// a report group created with no tag reads back with `tags` present and EMPTY. It
/// covers every projection built by reading the stored record — the batch read, and the
/// report an update gives of the record it changed — while the call that CREATES the
/// group echoes what it stored.
pub fn reported_report_group(mut report_group: ReportGroup) -> ReportGroup {
    report_group.tags = Some(report_group.tags.unwrap_or_default());
    report_group
}
