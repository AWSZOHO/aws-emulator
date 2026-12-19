// SPDX-License-Identifier: CC0-1.0

//! The projected-metrics WINDOW rule, stated once.
//!
//! Every projected-metrics reader of this service — the Amazon EC2 instance, Amazon ECS
//! service and Amazon Aurora or RDS database ones — reports its series over a window the
//! request names with the same three members: `period`, "the granularity, in seconds, of the
//! projected metrics data points", and `startTime` and `endTime`, the first and the last data
//! point to return. Turning those three into the data points of a series is therefore ONE
//! question, so it is answered in ONE place: [`projected_metric_series`] hands back either the
//! timestamps of the series or the reason the three members name no series at all, and each
//! reader lifts that reason into its own `InvalidParameterValueException` channel. No two of
//! them can admit a window the others refuse, size a series differently, or word the same
//! refusal differently.
//!
//! Part of [`super`]'s one state module, in its own file so one concern lives in one place.

use super::*;

/// The most data points one projected-metrics response carries, whatever window and
/// granularity a request names: a ceiling applied by [`projected_metric_series`], so no number
/// a request carries can size a response or the allocation that builds it — the same rule
/// [`MAX_PAGE_SIZE`] states for a paged reader. A request that would cross it is refused
/// with the parameter named, because a coarser period or a shorter window asks for a
/// response this service can build.
pub const MAX_PROJECTED_METRIC_DATA_POINTS: usize = 1_440;

/// The timestamps of the projected metric data points of the window `[start_time, end_time)` at
/// a granularity of `period` seconds — one data point per period that BEGINS inside the window,
/// the first at `start_time` — or the reason those three members name no series this service
/// can report, worded as every projected-metrics reader words it:
///
/// * `period` is a span of time, so a granularity that is not a positive number of seconds —
///   including the member's modelled default `0`, which a request omitting it carries — divides
///   the window into no data points at all;
/// * `startTime` is "the first projected metrics data point to return" and `endTime` "the last",
///   so the window runs forwards and holds at least one data point;
/// * the series is never longer than [`MAX_PROJECTED_METRIC_DATA_POINTS`] data points, so no
///   window and granularity a request carries can size a response or the allocation that builds
///   it.
///
/// The window is read off the request's own timestamps and the granularity off its own `period`,
/// so the comparison that refuses a granularity and the one that steps the series are made on
/// the same value: a positive `period` widened to the seconds the window is measured in. That
/// ceiling also bounds the walk itself, so a window so wide that a step of its granularity does
/// not advance it is refused rather than walked forever.
pub fn projected_metric_series(
    start_time: &DateTime,
    end_time: &DateTime,
    period: i32,
) -> Result<Vec<DateTime>, String> {
    if period <= 0 {
        return Err(format!(
            "The value supplied for parameter period is not valid: the granularity of the \
             projected metrics data points must be a positive number of seconds, not {period}."
        ));
    }
    let start = start_time.as_secs_f64();
    let end = end_time.as_secs_f64();
    if end <= start {
        return Err("The value supplied for parameter startTime is not valid: it must be \
                    earlier than endTime."
            .to_string());
    }
    let granularity = f64::from(period);
    let mut timestamps = Vec::new();
    let mut at = start;
    while at < end {
        if timestamps.len() >= MAX_PROJECTED_METRIC_DATA_POINTS {
            return Err(format!(
                "The value supplied for parameter period is not valid: a window of {} seconds \
                 at a granularity of {period} seconds covers more than {} projected metrics \
                 data points; ask for a coarser period or a shorter window.",
                end - start,
                MAX_PROJECTED_METRIC_DATA_POINTS
            ));
        }
        timestamps.push(DateTime::from_secs_f64(at));
        at += granularity;
    }
    Ok(timestamps)
}
