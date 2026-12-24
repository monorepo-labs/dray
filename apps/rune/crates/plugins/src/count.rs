use rune::{El, icon, row, text};
use ui_base::icons::dray;
use ui_base::theme::Theme;
use ui_base::type_;

/// "12", "1.2K"; `None` for none, so a new plugin never shows a 0. As
/// `Intl.NumberFormat("en", { notation: "compact" })` writes it.
pub fn install_count(count: Option<u64>) -> Option<String> {
    let n = count.filter(|n| *n > 0)?;
    let mut unit = 1u64;
    for (i, suffix) in ["", "K", "M", "B", "T"].into_iter().enumerate() {
        // Below ten of a unit, one decimal; from ten up, none.
        let tenths = (n as u128 * 10 + unit as u128 / 2) / unit as u128;
        let whole = (n as u128 + unit as u128 / 2) / unit as u128;
        // 999,950 rounds up into the next unit, as 1M.
        if whole >= 1000 && i < 4 {
            unit *= 1000;
            continue;
        }
        return Some(match (i, tenths) {
            (0, _) => n.to_string(),
            (_, 0..100) if !tenths.is_multiple_of(10) => format!("{}.{}{suffix}", tenths / 10, tenths % 10),
            (_, 0..100) => format!("{}{suffix}", tenths / 10),
            _ => format!("{whole}{suffix}"),
        });
    }
    None
}

/// `InstallCount.tsx`: how often a plugin was installed, beside a download
/// mark, in the 12px muted line it sits on. Nothing for none.
pub fn count_label(look: &Theme, count: Option<u64>) -> Option<El> {
    let shown = install_count(count)?;
    let n = count?;
    let ink = look.c.muted_foreground;
    Some(
        row()
            .items_center()
            .gap(4.0)
            .label(format!("{n} {}", if n == 1 { "install" } else { "installs" }))
            .child(icon(&dray::DOWNLOAD, 14.0).color(ink))
            .child(text(shown).font(type_::XS).color(ink)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_nothing_for_none_or_for_a_count_nobody_read() {
        assert_eq!([Some(0), None].map(install_count), [None, None]);
    }

    #[test]
    fn shortens_a_long_one() {
        assert_eq!(
            [1, 640, 1240].map(|n| install_count(Some(n)).unwrap()),
            ["1", "640", "1.2K"]
        );
    }

    /// Read off Node's own `Intl.NumberFormat`.
    #[test]
    fn rounds_as_the_browser_does() {
        for (n, shown) in [
            (999, "999"),
            (1000, "1K"),
            (1049, "1K"),
            (1050, "1.1K"),
            (1250, "1.3K"),
            (9949, "9.9K"),
            (9950, "10K"),
            (12_345, "12K"),
            (99_500, "100K"),
            (999_499, "999K"),
            (999_500, "1M"),
            (1_500_000, "1.5M"),
            (2_000_000_000, "2B"),
        ] {
            assert_eq!(install_count(Some(n)).as_deref(), Some(shown), "{n}");
        }
    }
}
