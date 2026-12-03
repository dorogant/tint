//! The little of a calendar Stats needs: where the listener's days, weeks and
//! months begin, as instants. Days are counted from 1970-01-01 on the
//! listener's own clock; instants are seconds since 1970.

use std::sync::Arc;

/// A time zone: how far ahead of UTC the listener's clock is at an instant.
pub trait Zone: Send + Sync {
    /// Seconds east of UTC at `utc` (seconds since 1970).
    fn offset(&self, utc: i64) -> i64;
}

/// The system's own zone, with its clock changes.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalZone;

impl Zone for LocalZone {
    fn offset(&self, utc: i64) -> i64 {
        use chrono::{Offset, TimeZone};
        chrono::DateTime::from_timestamp(utc, 0)
            .map_or(0, |at| i64::from(chrono::Local.offset_from_utc_datetime(&at.naive_utc()).fix().local_minus_utc()))
    }
}

/// A zone that never changes its clocks; tests and previews.
#[derive(Clone, Copy, Debug, Default)]
pub struct FixedZone(pub i64);

impl Zone for FixedZone {
    fn offset(&self, _utc: i64) -> i64 {
        self.0
    }
}

#[derive(Clone)]
pub struct Calendar {
    zone: Arc<dyn Zone>,
    /// The weekday a week begins on: 0 Monday … 6 Sunday.
    week_start: i64,
}

const DAY: i64 = 86_400;

impl Calendar {
    pub fn new(zone: impl Zone + 'static, week_start: u8) -> Calendar {
        Calendar { zone: Arc::new(zone), week_start: i64::from(week_start % 7) }
    }

    /// The system's zone, weeks from Monday.
    pub fn local() -> Calendar {
        Calendar::new(LocalZone, 0)
    }

    /// The day `at` falls on, on the listener's clock.
    pub fn day(&self, at: f64) -> i64 {
        let utc = at.floor() as i64;
        (utc + self.zone.offset(utc)).div_euclid(DAY)
    }

    /// When `day` began: its midnight, or its first moment where the clocks
    /// jumped over midnight.
    pub fn midnight(&self, day: i64) -> f64 {
        let local = day * DAY;
        // The offsets a day either side cover a clock change on this day.
        let before = local - self.zone.offset(local - DAY);
        let after = local - self.zone.offset(local + DAY);
        let fits = |utc: i64| utc + self.zone.offset(utc) == local;
        let utc = match (fits(after), fits(before)) {
            // Midnight came twice (the clocks went back over it): the first.
            (true, true) => after.min(before),
            (true, false) => after,
            (false, true) => before,
            // Midnight never came: the day began when the clocks jumped.
            (false, false) => before.max(after),
        };
        utc as f64
    }

    pub fn start_of_day(&self, at: f64) -> f64 {
        self.midnight(self.day(at))
    }

    /// The first day of the week `day` is in.
    pub fn week_of(&self, day: i64) -> i64 {
        // 1970-01-01 was a Thursday, weekday 3 counted from Monday.
        day - (day + 3 - self.week_start).rem_euclid(7)
    }

    /// The first day of the month `day` is in.
    pub fn month_of(day: i64) -> i64 {
        let (year, month, _) = civil(day);
        days_from_civil(year, month, 1)
    }

    /// The first day of the month after the one `day` is in.
    pub fn next_month(day: i64) -> i64 {
        let (year, month, _) = civil(day);
        if month == 12 { days_from_civil(year + 1, 1, 1) } else { days_from_civil(year, month + 1, 1) }
    }

    /// The hour on the listener's clock at `at`, 0…23.
    pub fn hour(&self, at: f64) -> u32 {
        let utc = at.floor() as i64;
        ((utc + self.zone.offset(utc)).rem_euclid(DAY) / 3600) as u32
    }
}

/// Year, month (1…12) and day (1…31) of a day counted from 1970-01-01.
/// Howard Hinnant's `civil_from_days`.
pub fn civil(day: i64) -> (i64, u32, u32) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The day counted from 1970-01-01 of a date. Howard Hinnant's `days_from_civil`.
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// 0 Monday … 6 Sunday.
pub fn weekday(day: i64) -> u32 {
    (day + 3).rem_euclid(7) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for day in -800_000..800_000 {
            let (y, m, d) = civil(day);
            assert_eq!(days_from_civil(y, m, d), day);
        }
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(days_from_civil(2026, 11, 20), 20_777);
        assert_eq!(weekday(days_from_civil(2026, 11, 20)), 4, "a Friday");
    }

    #[test]
    fn weeks_and_months() {
        let calendar = Calendar::new(FixedZone(0), 0);
        let friday = days_from_civil(2026, 11, 20);
        assert_eq!(calendar.week_of(friday), days_from_civil(2026, 11, 16));
        assert_eq!(Calendar::new(FixedZone(0), 6).week_of(friday), days_from_civil(2026, 11, 15), "weeks from Sunday");
        assert_eq!(Calendar::month_of(friday), days_from_civil(2026, 11, 1));
        assert_eq!(Calendar::next_month(days_from_civil(2026, 12, 31)), days_from_civil(2027, 1, 1));
    }
}
