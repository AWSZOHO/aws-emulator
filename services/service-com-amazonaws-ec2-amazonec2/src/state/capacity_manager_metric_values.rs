// SPDX-License-Identifier: CC0-1.0

//! What EC2 Capacity Manager MEASURES over a window: the capacity one resource of the
//! account holds, and the metric values a set of such resources adds up to.
//!
//! "Returns time-series data for metrics like unused capacity, utilization rates, and costs
//! across On-Demand, Spot, and Capacity Reservations" (`GetCapacityManagerMetricData`), so a
//! metric value is a measurement of the capacity resources the account HOLDS over a period,
//! not a number anybody stored: the resources are read through the one place this crate holds
//! them ([`ComAmazonawsEc2Amazonec2State::capacity_manager_capacity_resources`]) and are the
//! same ones the report of the available dimensions answers from, so what has data and what
//! that data says cannot disagree.
//!
//! Two things live here:
//!
//! * [`CapacityManagerCapacityResource`], ONE capacity resource as a metric read sees it: the
//!   dimension values it carries, the window its capacity spans, how many instances of
//!   capacity it holds, how many of those are in use, the vCPUs one of them runs on and what
//!   one of its hours costs;
//! * [`CapacityMeasurement`], the capacity of ALL the resources of one subject that fall in
//!   one period of one dimension combination, and [`CapacityMeasurement::metric_value`], the
//!   value one named metric of the modelled `Metric` catalog reads off it.
//!
//! WHAT IS NOT MEASURED, and why: a metric whose quantity nothing in this store holds is
//! reported by NO value rather than by a zero that would claim a measurement — the capacity a
//! fleet REQUESTED and how much of it was fulfilled, a reservation's committed or future term,
//! and the run time before an interruption, which nothing in this emulator performs. A reader
//! reports the values it has ([`CapacityMeasurement::metric_value`] answering `None` for the
//! rest), so adding one of those capabilities is what makes its metric appear, rather than
//! this file being edited to stop faking it.

use super::*;

use crate::ops::types::CapacityManagerDimension;

/// One capacity resource of the account as a metric read sees it: what it is (its dimension
/// values), when it holds capacity, and how much capacity that is.
///
/// Derived from a stored resource and the clock — a Capacity Reservation or an instance — so
/// nothing here is a number this crate recorded for Capacity Manager's sake.
#[derive(Debug, Clone)]
pub struct CapacityManagerCapacityResource {
    /// The dimension values the resource carries, which is also what the report of the
    /// available dimensions answers from.
    pub dimensions: CapacityManagerDimension,
    /// When the resource's capacity starts, and `None` for capacity whose start this store
    /// does not date: an open start, which every window that ends at all overlaps.
    pub starts: Option<::aws_smithy_types::DateTime>,
    /// When the resource's capacity ends, and `None` for capacity with no end date — an open
    /// window, which every window that starts at all overlaps.
    pub ends: Option<::aws_smithy_types::DateTime>,
    /// How many instances of capacity the resource holds while that window lasts.
    pub capacity_instances: i64,
    /// How many of those instances are in USE, which for capacity that is an instance is the
    /// instance itself and for a reservation is the part of it no longer available.
    pub used_instances: i64,
    /// The vCPUs one instance of that capacity runs on, which is what turns an
    /// instance-counted metric into its `-vcpu` counterpart.
    pub vcpus_per_instance: i64,
    /// What one hour of ONE instance of that capacity costs, in micro-dollars: the crate's
    /// one priced hour ([`on_demand_hour_micros`] and the Spot share of it), so a cost metric
    /// and the price the rest of this service publishes are the same rate.
    pub hourly_rate_micros: u64,
}

/// The seconds in the hour every `…-hrs-…` metric is counted in.
pub const SECONDS_PER_METRIC_HOUR: f64 = 3_600.0;

/// A utilization is reported as a PERCENTAGE of the capacity held — "utilization rates"
/// (`GetCapacityManagerMetricData`) — the reading every utilization AWS publishes carries, so
/// a reservation with every instance in use reads 100 and an untouched one reads 0.
pub const UTILIZATION_PERCENT_SCALE: f64 = 100.0;

/// The vCPUs one instance of `instance_type` runs on, and 0 for a type this emulator
/// publishes no facts for — which then measures no vCPU of capacity rather than a guessed
/// one.
pub fn default_vcpus_of(instance_type: &str) -> i64 {
    instance_type_record(instance_type)
        .map(|record| i64::from(record.default_vcpus))
        .unwrap_or_default()
        .max(0)
}

/// What one On-Demand hour of `instance_type` on `platform` costs, in micro-dollars: the
/// crate's one On-Demand hour, told by the platform whether it carries a licence premium
/// ([`on_demand_micros`]). A type this emulator publishes no facts for costs nothing, which
/// is the same answer as measuring no capacity of it.
pub fn on_demand_rate_micros(instance_type: &str, platform: &str) -> u64 {
    instance_type_record(instance_type)
        .map(|record| on_demand_micros(&record, platform))
        .unwrap_or_default()
}

impl CapacityManagerCapacityResource {
    /// The seconds of this resource's capacity that fall inside the period
    /// `[period_start, period_end)`, both read as whole seconds since the epoch.
    ///
    /// An OVERLAP rather than a containment: capacity that started before the period and ran
    /// past it was held throughout it, and capacity that started inside it was held for the
    /// rest of it. An open start or end is capacity the period holds from its own edge, so a
    /// resource whose window this store does not close counts for the whole period.
    pub fn seconds_in_period(&self, period_start: i64, period_end: i64) -> i64 {
        let starts = self
            .starts
            .map(|at| date_time_key(at).0)
            .unwrap_or(period_start);
        let ends = self.ends.map(|at| date_time_key(at).0).unwrap_or(period_end);
        let from = starts.max(period_start);
        let to = ends.min(period_end);
        (to - from).max(0)
    }
}

/// The capacity of every resource of ONE metric subject that fell in one period of one
/// dimension combination: the sums, the extremes and the utilizations the metrics of that
/// subject are read off.
///
/// Accumulated resource by resource ([`Self::add`]), so a metric value is a function of the
/// resources that had capacity in the period and of nothing else.
#[derive(Debug, Clone, Default)]
pub struct CapacityMeasurement {
    /// How many resources had capacity in the period.
    resources: u64,
    /// The instances of capacity those resources held, and their vCPUs: a COUNT at the
    /// period, not weighted by how long each was held.
    capacity_instances: i64,
    capacity_vcpus: i64,
    /// Instance-hours and vCPU-hours of capacity HELD in the period: each resource's capacity
    /// weighted by the hours of the period it held it for.
    capacity_instance_hours: f64,
    capacity_vcpu_hours: f64,
    /// The same, for the part of that capacity in USE.
    used_instance_hours: f64,
    used_vcpu_hours: f64,
    /// What the capacity held, and the part of it in use, cost over those hours.
    capacity_cost: f64,
    used_cost: f64,
    /// The largest and smallest capacity ONE resource held in the period, in instances and in
    /// vCPUs, and the same for the part of it nobody was using.
    max_capacity_instances: Option<i64>,
    min_capacity_instances: Option<i64>,
    max_capacity_vcpus: Option<i64>,
    min_capacity_vcpus: Option<i64>,
    max_unused_instances: Option<i64>,
    min_unused_instances: Option<i64>,
    max_unused_vcpus: Option<i64>,
    min_unused_vcpus: Option<i64>,
    /// The highest and lowest share of ONE resource's capacity that was in use, as a
    /// percentage ([`UTILIZATION_PERCENT_SCALE`]).
    max_utilization: Option<f64>,
    min_utilization: Option<f64>,
}

/// `value` where it is larger than what `slot` holds — the running maximum.
fn keep_max<T: PartialOrd>(slot: &mut Option<T>, value: T) {
    if slot.as_ref().is_none_or(|held| value > *held) {
        *slot = Some(value);
    }
}

/// `value` where it is smaller than what `slot` holds — the running minimum.
fn keep_min<T: PartialOrd>(slot: &mut Option<T>, value: T) {
    if slot.as_ref().is_none_or(|held| value < *held) {
        *slot = Some(value);
    }
}

impl CapacityMeasurement {
    /// Add `resource`'s capacity over the `seconds` of the period it held it for.
    ///
    /// The hours a metric counts are those seconds as a share of an hour, so capacity held
    /// for part of a period counts for that part of it rather than for the whole period or
    /// for nothing.
    pub fn add(&mut self, resource: &CapacityManagerCapacityResource, seconds: i64) {
        let hours = seconds as f64 / SECONDS_PER_METRIC_HOUR;
        let total = resource.capacity_instances.max(0);
        let used = resource.used_instances.clamp(0, total);
        let unused = total - used;
        let vcpus = resource.vcpus_per_instance.max(0);
        let rate = resource.hourly_rate_micros as f64 / MICROS_PER_DOLLAR as f64;

        self.resources += 1;
        self.capacity_instances += total;
        self.capacity_vcpus += total * vcpus;
        self.capacity_instance_hours += total as f64 * hours;
        self.capacity_vcpu_hours += (total * vcpus) as f64 * hours;
        self.used_instance_hours += used as f64 * hours;
        self.used_vcpu_hours += (used * vcpus) as f64 * hours;
        self.capacity_cost += total as f64 * hours * rate;
        self.used_cost += used as f64 * hours * rate;

        keep_max(&mut self.max_capacity_instances, total);
        keep_min(&mut self.min_capacity_instances, total);
        keep_max(&mut self.max_capacity_vcpus, total * vcpus);
        keep_min(&mut self.min_capacity_vcpus, total * vcpus);
        keep_max(&mut self.max_unused_instances, unused);
        keep_min(&mut self.min_unused_instances, unused);
        keep_max(&mut self.max_unused_vcpus, unused * vcpus);
        keep_min(&mut self.min_unused_vcpus, unused * vcpus);
        // Capacity nobody holds has no share of itself in use, so a resource holding none
        // contributes no utilization rather than one of zero.
        if total > 0 {
            let utilization = used as f64 / total as f64 * UTILIZATION_PERCENT_SCALE;
            keep_max(&mut self.max_utilization, utilization);
            keep_min(&mut self.min_utilization, utilization);
        }
    }

    /// Whether any resource contributed to this measurement at all.
    pub fn is_empty(&self) -> bool {
        self.resources == 0
    }

    /// The value the metric `metric` of the modelled `Metric` catalog
    /// (`smithy_query(query="shape",shape="Metric")`) reads off this measurement, or `None`
    /// when this store holds nothing to measure it with (see the module docs).
    ///
    /// Only ever asked for a metric of this measurement's OWN subject
    /// ([`capacity_metric_subject`]), so the `reservation-…` readings below are of reserved
    /// capacity and the `spot-…` and `unreserved-…` ones of the instances using capacity.
    pub fn metric_value(&self, metric: &str) -> Option<f64> {
        let count = |value: Option<i64>| value.map(|value| value as f64);
        match metric {
            // The capacity the account's reservations HELD, whether or not anything used it.
            "reservation-total-capacity-hrs-inst" => Some(self.capacity_instance_hours),
            "reservation-total-capacity-hrs-vcpu" => Some(self.capacity_vcpu_hours),
            // The part of it that nothing used: what the account reserved less what it used.
            "reservation-unused-total-capacity-hrs-inst" => {
                Some(self.capacity_instance_hours - self.used_instance_hours)
            }
            "reservation-unused-total-capacity-hrs-vcpu" => {
                Some(self.capacity_vcpu_hours - self.used_vcpu_hours)
            }
            // The largest and smallest ONE reservation of the period.
            "reservation-max-size-inst" => count(self.max_capacity_instances),
            "reservation-max-size-vcpu" => count(self.max_capacity_vcpus),
            "reservation-min-size-inst" => count(self.min_capacity_instances),
            "reservation-min-size-vcpu" => count(self.min_capacity_vcpus),
            "reservation-max-unused-size-inst" => count(self.max_unused_instances),
            "reservation-max-unused-size-vcpu" => count(self.max_unused_vcpus),
            "reservation-min-unused-size-inst" => count(self.min_unused_instances),
            "reservation-min-unused-size-vcpu" => count(self.min_unused_vcpus),
            // How much of the reserved capacity was in use: the extremes one reservation
            // reached, and the average over the capacity-hours the period held.
            "reservation-max-utilization" => self.max_utilization,
            "reservation-min-utilization" => self.min_utilization,
            "reservation-avg-utilization-inst" => {
                share(self.used_instance_hours, self.capacity_instance_hours)
            }
            "reservation-avg-utilization-vcpu" => {
                share(self.used_vcpu_hours, self.capacity_vcpu_hours)
            }
            // How many reservations held capacity in the period.
            "reservation-total-count" => Some(self.resources as f64),
            // What the reserved capacity cost, and what the unused part of it cost: reserved
            // capacity is paid for whether or not it is used.
            "reservation-total-estimated-cost" => Some(self.capacity_cost),
            "reservation-unused-total-estimated-cost" => {
                Some(self.capacity_cost - self.used_cost)
            }
            // The usage that reserved capacity covered, and what it cost.
            "reserved-total-usage-hrs-inst" => Some(self.used_instance_hours),
            "reserved-total-usage-hrs-vcpu" => Some(self.used_vcpu_hours),
            "reserved-total-estimated-cost" => Some(self.used_cost),
            // The usage no reservation covered, and what it cost at the On-Demand rate.
            "unreserved-total-usage-hrs-inst" => Some(self.used_instance_hours),
            "unreserved-total-usage-hrs-vcpu" => Some(self.used_vcpu_hours),
            "unreserved-total-estimated-cost" => Some(self.used_cost),
            // Spot usage, what it cost at the Spot price, and how much Spot capacity the
            // account was running.
            "spot-total-usage-hrs-inst" => Some(self.used_instance_hours),
            "spot-total-usage-hrs-vcpu" => Some(self.used_vcpu_hours),
            "spot-total-estimated-cost" => Some(self.used_cost),
            "spot-total-count-inst" => Some(self.capacity_instances as f64),
            "spot-total-count-vcpu" => Some(self.capacity_vcpus as f64),
            // Everything else the catalog names measures a quantity this store does not hold
            // (see the module docs), so it has no value here.
            _ => None,
        }
    }
}

/// `part` as a percentage of `whole`, and `None` when there is no whole to be a share of —
/// which is a period whose resources held no capacity at all, not a share of zero.
fn share(part: f64, whole: f64) -> Option<f64> {
    if whole <= 0.0 {
        return None;
    }
    Some(part / whole * UTILIZATION_PERCENT_SCALE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A resource holding `total` instances of capacity with `used` of them in use, each
    /// instance running `vcpus` vCPUs at `rate` micro-dollars an hour, with an open window.
    fn resource(total: i64, used: i64, vcpus: i64, rate: u64) -> CapacityManagerCapacityResource {
        CapacityManagerCapacityResource {
            dimensions: CapacityManagerDimension::default(),
            starts: None,
            ends: None,
            capacity_instances: total,
            used_instances: used,
            vcpus_per_instance: vcpus,
            hourly_rate_micros: rate,
        }
    }

    /// Capacity held for part of a period counts for that part of it: the hours a metric
    /// counts are the seconds of the period the resource held capacity for.
    #[test]
    fn capacity_hours_are_the_seconds_of_the_period_the_capacity_was_held() {
        // (case, seconds of the period, the instance-hours 2 instances add up to)
        let rows: [(&str, i64, f64); 4] = [
            ("no second of the period", 0, 0.0),
            ("a quarter of an hour", 900, 0.5),
            ("a whole hour", 3_600, 2.0),
            ("a whole day", 86_400, 48.0),
        ];
        for (case, seconds, expected) in rows {
            let mut measurement = CapacityMeasurement::default();
            measurement.add(&resource(2, 1, 4, 0), seconds);
            let actual = measurement.metric_value("reservation-total-capacity-hrs-inst");
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: expected {expected} instance-hours, got {actual:?}"
            );
            let vcpu = measurement.metric_value("reservation-total-capacity-hrs-vcpu");
            assert_eq!(
                vcpu,
                Some(expected * 4.0),
                "case {case:?}: expected the vCPU-hours to be the instance-hours of a \
                 4-vCPU type, got {vcpu:?}"
            );
        }
    }

    /// The used part, the unused part and the utilization of one period's capacity are read
    /// off the capacity the resources held and the part of it in use — over every split of a
    /// reservation, including the whole of it and none of it.
    #[test]
    fn utilization_is_the_share_of_the_held_capacity_that_is_in_use() {
        // (case, instances held, instances in use, the utilization percentage)
        let rows: [(&str, i64, i64, f64); 5] = [
            ("nothing using the capacity", 4, 0, 0.0),
            ("a quarter of it in use", 4, 1, 25.0),
            ("half of it in use", 4, 2, 50.0),
            ("all of it in use", 4, 4, 100.0),
            // An available count above the total cannot leave negative usage.
            ("more in use than the reservation holds", 2, 5, 100.0),
        ];
        for (case, total, used, expected) in rows {
            let mut measurement = CapacityMeasurement::default();
            measurement.add(&resource(total, used, 2, 0), 3_600);
            for metric in [
                "reservation-max-utilization",
                "reservation-min-utilization",
                "reservation-avg-utilization-inst",
                "reservation-avg-utilization-vcpu",
            ] {
                let actual = measurement.metric_value(metric);
                assert_eq!(
                    actual,
                    Some(expected),
                    "case {case:?}: expected {metric} at {expected}, got {actual:?}"
                );
            }
            let unused = measurement.metric_value("reservation-unused-total-capacity-hrs-inst");
            let in_use = used.clamp(0, total);
            assert_eq!(
                unused,
                Some((total - in_use) as f64),
                "case {case:?}: expected the unused hours of the period, got {unused:?}"
            );
        }
    }

    /// A cost is the capacity's hours at the rate the resource's hour is priced at, and the
    /// unused part costs what the capacity cost less what the usage did.
    #[test]
    fn a_cost_is_the_capacity_hours_at_the_resource_s_own_rate() {
        let mut measurement = CapacityMeasurement::default();
        // Two instances of capacity, one of them in use, for one hour at $0.25 an hour.
        measurement.add(&resource(2, 1, 1, 250_000), 3_600);
        for (metric, expected) in [
            ("reservation-total-estimated-cost", 0.5),
            ("reserved-total-estimated-cost", 0.25),
            ("reservation-unused-total-estimated-cost", 0.25),
        ] {
            let actual = measurement.metric_value(metric);
            assert_eq!(
                actual,
                Some(expected),
                "case {metric:?}: expected {expected} dollars, got {actual:?}"
            );
        }
    }

    /// The extremes are of ONE resource of the period, and the count is of the resources that
    /// had capacity in it — so two reservations of different sizes report both ends.
    #[test]
    fn the_extremes_and_the_count_are_of_the_resources_of_the_period() {
        let mut measurement = CapacityMeasurement::default();
        measurement.add(&resource(2, 2, 2, 0), 3_600);
        measurement.add(&resource(5, 1, 2, 0), 3_600);
        // (metric, the value the two reservations above add up to)
        let rows: [(&str, f64); 7] = [
            ("reservation-total-count", 2.0),
            ("reservation-max-size-inst", 5.0),
            ("reservation-min-size-inst", 2.0),
            ("reservation-max-size-vcpu", 10.0),
            ("reservation-min-size-vcpu", 4.0),
            ("reservation-max-unused-size-inst", 4.0),
            ("reservation-min-unused-size-inst", 0.0),
        ];
        for (metric, expected) in rows {
            let actual = measurement.metric_value(metric);
            assert_eq!(
                actual,
                Some(expected),
                "case {metric:?}: expected {expected}, got {actual:?}"
            );
        }
    }

    /// A metric whose quantity this store holds nothing to measure reports NO value, however
    /// much capacity the period held — rather than a zero claiming it was measured.
    #[test]
    fn a_metric_this_store_cannot_measure_reports_no_value() {
        let mut measurement = CapacityMeasurement::default();
        measurement.add(&resource(3, 3, 2, 100_000), 3_600);
        // Each row names a quantity nothing in this store holds: the capacity a fleet asked
        // for and how much of it was fulfilled, a reservation's committed or future term, and
        // the interruptions of a Spot instance (`smithy_query(query="shape",shape="Metric")`
        // names them all).
        for metric in [
            "capacity-total-requested-vcpu",
            "capacity-total-fulfilled-vcpu",
            "capacity-request-fulfillment-rate",
            "spot-capacity-total-requested-vcpu",
            "spot-interruption-rate-inst",
            "spot-total-interruptions-inst",
            "spot-avg-run-time-before-interruption-inst",
            "reservation-avg-future-size-inst",
            "reservation-avg-committed-size-vcpu",
            "inst-az-fulfillment-rate",
            "not-a-modelled-metric",
        ] {
            let actual = measurement.metric_value(metric);
            assert_eq!(
                actual, None,
                "case {metric:?}: expected no value for a metric this store cannot measure, \
                 got {actual:?}"
            );
        }
    }

    /// A period a resource's capacity does not reach counts no second of it, and one it
    /// spans counts every second — read off the resource's own window.
    #[test]
    fn the_seconds_of_a_period_are_the_overlap_with_the_resource_s_window() {
        let at = |secs: i64| Some(::aws_smithy_types::DateTime::from_secs(secs));
        // (case, when the capacity starts, when it ends, the seconds of [1000, 2000) it held)
        let rows: [(&str, Option<::aws_smithy_types::DateTime>, Option<::aws_smithy_types::DateTime>, i64); 6] = [
            ("capacity spanning the whole period", at(0), at(5_000), 1_000),
            ("capacity starting inside it", at(1_600), at(5_000), 400),
            ("capacity ending inside it", at(0), at(1_250), 250),
            ("capacity entirely before it", at(0), at(500), 0),
            ("capacity entirely after it", at(3_000), at(4_000), 0),
            ("capacity with no end", at(1_500), None, 500),
        ];
        for (case, starts, ends, expected) in rows {
            let mut resource = resource(1, 1, 1, 0);
            resource.starts = starts;
            resource.ends = ends;
            let actual = resource.seconds_in_period(1_000, 2_000);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected} seconds of the period, got {actual}"
            );
        }
    }
}
