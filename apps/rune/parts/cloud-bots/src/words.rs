//! Money, hours and dates as this page writes them.

use ui_base::store::time;

/// `$12`, or `$12.50` where there are cents.
pub fn usd(cents: f64) -> String {
    match cents % 100.0 == 0.0 {
        true => format!("${}", cents / 100.0),
        false => format!("${:.2}", cents / 100.0),
    }
}

/// `1,204 h`: whole hours, rounded down.
pub fn hours_of(n: f64) -> String {
    let n = n.floor();
    let digits = format!("{:.0}", n.abs());
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    format!("{}{out} h", if n < 0.0 { "-" } else { "" })
}

/// `Jan 9`, on the reader's own calendar.
pub fn short_date(iso: &str) -> String {
    let at = chrono::DateTime::from_timestamp_millis(time::millis(iso)).unwrap_or_default();
    at.with_timezone(&chrono::Local).format("%b %-d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_shows_cents_only_where_there_are_some() {
        assert_eq!(usd(1200.0), "$12");
        assert_eq!(usd(1250.0), "$12.50");
        assert_eq!(usd(1205.0), "$12.05");
        assert_eq!(usd(0.0), "$0");
    }

    #[test]
    fn hours_round_down_and_take_commas() {
        assert_eq!(hours_of(42.9), "42 h");
        assert_eq!(hours_of(0.0), "0 h");
        assert_eq!(hours_of(1000.0), "1,000 h");
        assert_eq!(hours_of(1_234_567.8), "1,234,567 h");
        assert_eq!(hours_of(-0.5), "-1 h");
    }

    #[test]
    fn a_date_is_its_month_and_day() {
        assert_eq!(short_date("2026-01-09T12:00:00Z"), "Jan 9");
    }
}
