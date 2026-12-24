//! Which file paths an agent's message draws as a picture or a video (`lib/mediaPath.ts`).
//!
//! [`crate::media_kind`] is `ui-text`'s, which marks paths by it.

/// Whether `path` is where `dray browser record` and `dray video add` write.
pub fn is_recording(path: &str) -> bool {
    filed_as(path, &["mp4"])
}

/// Whether `path` is a screenshot `dray image add` filed there, or a picture a
/// remote task's report named, copied there.
pub fn is_screenshot(path: &str) -> bool {
    filed_as(path, &["png", "jpg", "gif", "webp"])
}

/// `…/browser(-dev)/recordings/<session>/<name>.<extension>`, on any home,
/// since `DRAY_HOME` moves it.
fn filed_as(path: &str, extensions: &[&str]) -> bool {
    let mut parts = path.rsplit('/');
    let (Some(name), Some(session), Some("recordings"), Some("browser" | "browser-dev"), Some(_)) =
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let filed = name.rsplit_once('.');
    !session.is_empty() && filed.is_some_and(|(stem, ext)| !stem.is_empty() && extensions.contains(&ext))
}

/// The last part of a path (`format.ts`'s `basename`).
pub(crate) fn basename(path: &str) -> &str {
    match path.trim_end_matches('/').rsplit('/').next() {
        Some(name) if !name.is_empty() => name,
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_folder_recordings_and_screenshots_are_filed_in() {
        assert!(is_recording("/home/ada/.dray/browser/recordings/s1/a.mp4"));
        assert!(is_recording("/x/browser-dev/recordings/s1/a.mp4"));
        assert!(!is_recording("/x/browser/recordings/a.mp4"));
        assert!(!is_recording("/x/browser/recordings/s1/deep/a.mp4"));
        assert!(!is_recording("/x/browser/recordings/s1/a.png"));
        assert!(is_screenshot("/x/browser/recordings/s1/a.png"));
        assert!(!is_screenshot("/x/browser/recordings/s1/a.mp4"));
        assert!(!is_screenshot("/tmp/shot.png"));
    }

    #[test]
    fn a_name_is_the_last_part_of_a_path() {
        assert_eq!(basename("/a/b.png"), "b.png");
        assert_eq!(basename("/a/b/"), "b");
        assert_eq!(basename("/"), "/");
    }
}
