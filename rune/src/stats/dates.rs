//! The dates Stats writes, in the window's language. English is `tint-history`'s,
//! the day before the month as the Mac's page has it. Ukrainian bends a month's
//! name after a number, shortens it with a full stop and counts hours to 24.

use crate::words::ukrainian;
use tint_history::{Calendar, Step, bar_label, civil};

const WEEKDAYS: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "нд"];
/// "2 груд."
const SHORT: [&str; 12] = ["січ.", "лют.", "бер.", "квіт.", "трав.", "черв.", "лип.", "серп.", "вер.", "жовт.", "лист.", "груд."];
/// "2 грудня"
const OF_MONTH: [&str; 12] =
    ["січня", "лютого", "березня", "квітня", "травня", "червня", "липня", "серпня", "вересня", "жовтня", "листопада", "грудня"];
/// By itself, over a whole month.
const MONTH: [&str; 12] =
    ["січень", "лютий", "березень", "квітень", "травень", "червень", "липень", "серпень", "вересень", "жовтень", "листопад", "грудень"];
const SHORT_MONTH: [&str; 12] = ["січ", "лют", "бер", "кві", "тра", "чер", "лип", "сер", "вер", "жов", "лис", "гру"];

const ENGLISH: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// "2 December 2026".
pub fn day(at: f64, calendar: &Calendar) -> String {
    let (year, month, date) = civil(calendar.day(at));
    let names = if ukrainian() { OF_MONTH } else { ENGLISH };
    format!("{date} {} {year}", names[month as usize - 1])
}

/// "2 December 2026, 1:05 PM".
pub fn moment(at: f64, calendar: &Calendar) -> String {
    let (day, hour) = (day(at, calendar), calendar.hour(at));
    let minute = (at - calendar.start_of_day(at)) as u32 / 60 % 60;
    if ukrainian() {
        return format!("{day}, {hour}:{minute:02}");
    }
    format!("{day}, {}:{minute:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" })
}

/// The name of the bar that begins at `start`, of `bars`: in `full` where it
/// stands alone, short under the chart.
pub fn bar(start: f64, step: Step, full: bool, bars: usize, calendar: &Calendar) -> String {
    if !ukrainian() {
        return bar_label(start, step, full, bars, calendar);
    }
    let day = calendar.day(start);
    let (year, month, date) = civil(day);
    let month = month as usize - 1;
    // 1970-01-01, day 0, was a Thursday.
    let weekday = WEEKDAYS[(day + 3).rem_euclid(7) as usize];
    match step {
        Step::Hour => format!("{}:00", calendar.hour(start)),
        Step::Day if full => format!("{weekday}, {date} {}", SHORT[month]),
        Step::Day if bars <= 7 => weekday.to_owned(),
        Step::Day => date.to_string(),
        Step::Week => format!("{date} {}", SHORT[month]),
        Step::Month if full => format!("{} {year}", MONTH[month]),
        Step::Month => SHORT_MONTH[month].to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Language;
    use crate::words::speak;
    use tint_history::FixedZone;

    #[test]
    fn a_date_is_written_as_its_language_writes_it() {
        let calendar = Calendar::new(FixedZone(7200), 0);
        // Wednesday, 2 December 2026, one in the afternoon.
        let at = 1_796_209_200.0;
        let names = || {
            [
                day(at, &calendar),
                bar(at, Step::Hour, true, 24, &calendar),
                bar(at, Step::Day, true, 7, &calendar),
                bar(at, Step::Day, false, 7, &calendar),
                bar(at, Step::Day, false, 30, &calendar),
                bar(at, Step::Week, true, 20, &calendar),
                bar(at, Step::Month, true, 14, &calendar),
                bar(at, Step::Month, false, 14, &calendar),
            ]
        };
        assert_eq!(names(), ["2 December 2026", "1 PM", "Wed, 2 Dec", "Wed", "2", "2 Dec", "December 2026", "Dec"]);
        speak(Language::Ukrainian, &[]);
        let said = names();
        speak(Language::English, &[]);
        assert_eq!(said, ["2 грудня 2026", "13:00", "ср, 2 груд.", "ср", "2", "2 груд.", "грудень 2026", "гру"]);
    }

    #[test]
    fn a_moment_is_told_on_the_clock_its_language_reads() {
        // Half an hour off the whole hour, as India's clocks are.
        let calendar = Calendar::new(FixedZone(19_800), 0);
        let midnight = calendar.start_of_day(1_796_209_200.0);
        let at = |hour: f64, minute: f64| moment(midnight + hour * 3600.0 + minute * 60.0 + 59.0, &calendar);
        assert_eq!([at(0.0, 5.0), at(9.0, 40.0), at(12.0, 0.0), at(23.0, 59.0)], [
            "2 December 2026, 12:05 AM",
            "2 December 2026, 9:40 AM",
            "2 December 2026, 12:00 PM",
            "2 December 2026, 11:59 PM",
        ]);
        speak(Language::Ukrainian, &[]);
        let said = [at(0.0, 5.0), at(13.0, 40.0)];
        speak(Language::English, &[]);
        assert_eq!(said, ["2 грудня 2026, 0:05", "2 грудня 2026, 13:40"]);
    }
}
