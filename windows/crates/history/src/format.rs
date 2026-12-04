//! The words Stats shows, in English with the day before the month, as the
//! Mac's pictures of the page show them ("Wed, 2 Dec", "9 Nov").

use crate::calendar::{Calendar, civil, weekday};
use crate::stats::Step;

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const FULL_MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// "3 hr 12 min", "48 min", and seconds under a minute so a first song isn't "0 min".
pub fn duration(seconds: i64) -> String {
    if seconds >= 3600 {
        format!("{} hr {} min", seconds / 3600, seconds % 3600 / 60)
    } else if seconds >= 60 || seconds == 0 {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} s")
    }
}

/// A bar's name: `full` for its tooltip and the chart's "Most:" line, short
/// under the bar. A week's short names are weekdays, a month's day numbers.
pub fn bar_label(start: f64, step: Step, full: bool, bars: usize, calendar: &Calendar) -> String {
    let day = calendar.day(start);
    let (year, month, date) = civil(day);
    let month = (month - 1) as usize;
    match step {
        Step::Hour => {
            let hour = calendar.hour(start);
            let twelve = if hour.is_multiple_of(12) { 12 } else { hour % 12 };
            format!("{twelve} {}", if hour < 12 { "AM" } else { "PM" })
        }
        Step::Day if full => format!("{}, {date} {}", WEEKDAYS[weekday(day) as usize], MONTHS[month]),
        Step::Day if bars <= 7 => WEEKDAYS[weekday(day) as usize].to_owned(),
        Step::Day => date.to_string(),
        Step::Week => format!("{date} {}", MONTHS[month]),
        Step::Month if full => format!("{} {year}", FULL_MONTHS[month]),
        Step::Month => MONTHS[month].to_owned(),
    }
}

/// Whether the bar at `index` is named under the chart: every sixth hour from
/// midnight, or about eight names counted back from the newest bar, so "now"
/// is always named.
pub fn labelled(index: usize, bars: usize, step: Step) -> bool {
    if step == Step::Hour {
        return index.is_multiple_of(6);
    }
    let every = bars.div_ceil(8).max(1);
    (bars - 1 - index).is_multiple_of(every)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::{FixedZone, days_from_civil};

    #[test]
    fn words() {
        assert_eq!(duration(0), "0 min");
        assert_eq!(duration(45), "45 s");
        assert_eq!(duration(60 * 48), "48 min");
        assert_eq!(duration(3600 * 3 + 60 * 12 + 5), "3 hr 12 min");
        let calendar = Calendar::new(FixedZone(7200), 0);
        let friday = calendar.midnight(days_from_civil(2026, 11, 20));
        assert_eq!(bar_label(friday, Step::Day, true, 7, &calendar), "Fri, 20 Nov");
        assert_eq!(bar_label(friday, Step::Day, false, 7, &calendar), "Fri");
        assert_eq!(bar_label(friday, Step::Day, false, 30, &calendar), "20");
        assert_eq!(bar_label(friday, Step::Hour, false, 24, &calendar), "12 AM");
        assert_eq!(bar_label(friday + 13.0 * 3600.0, Step::Hour, false, 24, &calendar), "1 PM");
        assert_eq!(bar_label(friday, Step::Month, true, 14, &calendar), "November 2026");
        assert_eq!(bar_label(friday, Step::Week, false, 9, &calendar), "20 Nov");
        assert!(labelled(29, 30, Step::Day) && labelled(25, 30, Step::Day) && !labelled(26, 30, Step::Day));
        assert!(labelled(6, 7, Step::Day) && labelled(0, 7, Step::Day));
    }
}
