use super::*;

/// `filePath.test.ts`, "mediaKind".
#[test]
fn tells_pictures_and_videos_from_other_files_by_extension() {
    use MediaKind::*;
    let kinds = [
        ("/a/b.PNG", Some(Image)),
        ("x.jpeg", Some(Image)),
        ("y.webp", Some(Image)),
        ("/a/b.mp4", Some(Video)),
        ("c.mov", Some(Video)),
        ("d.webm", Some(Video)),
        ("d.mkv", Some(Video)),
        ("d.AVI", Some(Video)),
        ("d.m4a", Some(Video)),
        ("e.ts", None),
        ("/a/.png", None),
        ("f.mp4.bak", None),
    ];
    for (path, kind) in kinds {
        assert_eq!(media_kind(path), kind, "{path}");
    }
}

#[test]
fn reads_an_identifier_as_the_server_spells_it() {
    let read = |text: &str| parse_identifier(text, &|id| id == "jira");
    let read = |text: &str| read(text).unwrap_or_default();
    assert_eq!(read("dra-53, then"), "DRA-53");
    // A colon is the sentence's unless a tracker's id opens it.
    assert_eq!(read("DRA-53:"), "DRA-53");
    assert_eq!(read("note:DRA-53"), "");
    assert_eq!(read("Owner/Repo#12)"), "Owner/Repo#12");
    assert_eq!(read("Git.Corp:8443/G/p#5"), "git.corp:8443/G/p#5");
    assert_eq!(read("Git.Corp/p#5"), "Git.Corp/p#5");
    assert_eq!(read("Jira:WEB-12."), "jira:WEB-12");
    assert_eq!(read("jira:WEB-12#x"), "");
    assert_eq!(read("trello:WEB-12"), "");
    assert_eq!(read("fff"), "");
}

#[test]
fn reads_a_leading_command_and_its_arguments() {
    assert_eq!(
        parse_slash_command("/review  two\nlines "),
        Some(("review", "two\nlines"))
    );
    assert_eq!(parse_slash_command("/usr/bin"), Some(("usr/bin", "")));
    for prose in ["", "/", "/ x", "//x", " /x", "x"] {
        assert_eq!(parse_slash_command(prose), None, "{prose}");
    }
}

#[test]
fn names_a_pull_requests_repo() {
    let slug = |url: &str| pr_repo_slug(url).unwrap_or_default();
    assert_eq!(slug("https://github.com/a/b/pull/1"), "a/b");
    assert_eq!(slug("https://git.corp/a/b/pull/1/files"), "git.corp/a/b");
    assert_eq!(
        slug("https://GitLab.com/a/b/c/-/merge_requests/5"),
        "gitlab:gitlab.com/a/b/c"
    );
    assert_eq!(slug("https://github.com/a/b/issues/1"), "");
}
