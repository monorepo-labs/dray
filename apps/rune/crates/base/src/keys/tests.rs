use super::*;

const FOLD: &str = "\u{2009}";

fn format_chords(chords: &[Chord]) -> ui_kit::Caps {
    ui_kit::fold(&chords.iter().map(Chord::caps).collect::<Vec<_>>())
}
use crate::Prefs;

const META: &str = if MAC { "⌘" } else { "Ctrl" };

fn press(key: &str, code: &'static str) -> Press {
    Press {
        key: key.into(),
        code: Some(code),
        ..Press::default()
    }
}

fn owned(c: Chord) -> Chord {
    Chord::read(&c.write()).expect("a chord reads back")
}

mod registry {
    use super::*;

    #[test]
    fn gives_no_two_ids_one_default_chord_bar_the_documented_pair() {
        for a in Shortcut::ALL {
            for b in Shortcut::ALL {
                let clash = a != b && a.default_chord().same(&b.default_chord()) && !a.may_share(*b);
                assert!(!clash, "{} and {} share a chord", a.id(), b.id());
            }
        }
    }

    #[test]
    fn shares_a_chord_only_where_the_exception_says_so() {
        for (a, b) in SHARED_CHORDS {
            assert!(
                a.default_chord().same(&b.default_chord()),
                "{}/{} no longer share",
                a.id(),
                b.id()
            );
        }
    }

    #[test]
    fn ships_no_default_the_settings_tab_would_refuse() {
        for s in Shortcut::ALL {
            assert!(!s.offered() || !s.default_chord().reserved(), "{} is reserved", s.id());
        }
    }

    #[test]
    fn no_two_share_an_id() {
        let ids: std::collections::HashSet<_> = Shortcut::ALL.iter().map(|s| s.id()).collect();
        assert_eq!(ids.len(), Shortcut::ALL.len());
    }

    #[test]
    fn keeps_quit_and_the_editing_set_and_nothing_wider() {
        // A row of its own on Linux, whose key can be moved.
        assert_eq!(k("q").reserved(), !Shortcut::Quit.offered());
        assert_eq!(Shortcut::Quit.offered(), cfg!(target_os = "linux"));
        assert!(k("c").reserved());
        assert!(k("z").shift().reserved());
        assert!(!k("w").alt().reserved());
        assert!(!k("w").reserved());
        assert!(!k("c").shift().reserved());
    }
}

mod from_press {
    use super::*;

    #[test]
    fn refuses_a_bare_printable_shifted_or_not() {
        assert_eq!(Chord::from_press(&press("a", "KeyA")), None);
        let shifted = Press {
            shift: true,
            ..press("A", "KeyA")
        };
        assert_eq!(Chord::from_press(&shifted), None);
    }

    #[test]
    fn takes_a_non_character_key_under_shift_never_bare() {
        let shifted = Press {
            shift: true,
            ..press("Tab", "Tab")
        };
        assert_eq!(Chord::from_press(&shifted), Some(k("Tab").bare().shift()));
        assert_eq!(Chord::from_press(&press("Tab", "Tab")), None);
        assert_eq!(Chord::from_press(&press("ArrowDown", "ArrowDown")), None);
    }

    #[test]
    fn reads_the_letter_off_the_physical_key_under_option() {
        let e = Press {
            alt: true,
            meta: true,
            ..press("ø", "KeyO")
        };
        assert_eq!(Chord::from_press(&e), Some(k("o").alt().code("KeyO")));
    }

    #[test]
    fn keeps_the_physical_key_beside_shifted_punctuation() {
        let e = Press {
            shift: true,
            meta: true,
            ..press("{", "BracketLeft")
        };
        assert_eq!(Chord::from_press(&e), Some(k("{").shift().code("BracketLeft")));
    }

    #[test]
    fn ignores_a_modifier_pressed_alone_and_escape() {
        let e = Press {
            meta: true,
            ..press("Meta", "MetaLeft")
        };
        assert_eq!(Chord::from_press(&e), None);
        assert_eq!(Chord::from_press(&press("Escape", "Escape")), None);
    }
}

mod matches {
    use super::*;

    #[test]
    fn takes_either_accelerator_but_a_text_fields_own() {
        let ctrl = Press {
            ctrl: true,
            ..press("d", "KeyD")
        };
        let meta = Press {
            meta: true,
            ..press("d", "KeyD")
        };
        assert!(k("d").matches(&ctrl, false) && k("d").matches(&meta, false));
        assert_eq!(k("d").matches(&meta, true), MAC);
        assert_eq!(k("d").matches(&ctrl, true), !MAC);
    }

    #[test]
    fn every_modifier_must_agree() {
        let e = Press {
            ctrl: true,
            shift: true,
            ..press("N", "KeyN")
        };
        assert!(k("n").shift().matches(&e, false));
        assert!(!k("n").matches(&e, false));
        assert!(!k("n").shift().alt().matches(&e, false));
        assert!(!k("n").bare().shift().matches(&e, false));
    }

    #[test]
    fn finds_a_letter_and_a_bracket_by_the_physical_key() {
        let option = Press {
            alt: true,
            meta: true,
            ..press("†", "KeyT")
        };
        assert!(k("t").alt().matches(&option, false));
        let bracket = Press {
            alt: true,
            meta: true,
            ..press("“", "BracketLeft")
        };
        assert!(Shortcut::PanelTabPrev.default_chord().matches(&bracket, false));
    }
}

mod caps {
    use super::*;

    #[test]
    fn folds_keys_under_shared_modifiers_into_one_cap() {
        let chords = [k("ArrowUp").shift(), k("ArrowDown").shift()];
        assert_eq!(format_chords(&chords), [[META, "Shift", "↑\u{2009}↓"]]);
    }

    #[test]
    fn keeps_folded_brackets_apart_so_the_cap_can_split_them() {
        let chords = [Shortcut::TabPrev, Shortcut::TabNext].map(Shortcut::default_chord);
        let caps = format_chords(&chords);
        let keys: Vec<_> = caps[0].last().unwrap().split(FOLD).collect();
        assert_eq!(keys, ["[", "]"]);
    }

    #[test]
    fn draws_a_bracket_chord_by_its_physical_key() {
        assert_eq!(
            format_chords(&[Shortcut::TabPrev.default_chord()]),
            [[META, "Shift", "["]]
        );
    }

    #[test]
    fn draws_each_whole_where_the_modifiers_differ() {
        assert_eq!(
            format_chords(&[k("b"), k("Enter").alt()]),
            [
                vec![META.to_string(), "B".into()],
                vec![META.into(), if MAC { "⌥" } else { "Alt" }.into(), "⏎".into()]
            ]
        );
    }

    #[test]
    fn read_as_the_app_draws_them() {
        let mut app = App::bare();
        assert_eq!(keycaps(&app, Shortcut::SessionNew), [META, "N"]);
        assert_eq!(keycaps(&app, Shortcut::Settings), [META, ","]);
        app.clear_chord(Shortcut::Settings);
        assert!(keycaps(&app, Shortcut::Settings).is_empty());
    }
}

mod rebinding {
    use super::*;
    use Shortcut::*;

    /// The app after a restart: whatever was saved, read again.
    fn restarted(app: &App) -> App {
        let mut prefs = Prefs::default();
        prefs.set(STORED, app.prefs.get(STORED).cloned().unwrap_or(Value::Null));
        App::saved(&[], prefs)
    }

    #[test]
    fn a_cleared_action_has_no_chord() {
        let mut app = App::bare();
        assert!(chord(&app, Search).is_some());
        app.clear_chord(Search);
        assert_eq!(chord(&app, Search), None);
        assert!(app.rebound(Search));
    }

    #[test]
    fn a_cleared_one_survives_a_restart_rather_than_falling_back_to_the_default() {
        let mut app = App::bare();
        app.clear_chord(Search);
        let app = restarted(&app);
        assert_eq!(chord(&app, Search), None);
        assert_eq!(chord(&app, SessionNew), Some(SessionNew.default_chord()));
    }

    #[test]
    fn clearing_frees_the_chord_for_another_action() {
        let mut app = App::bare();
        assert_eq!(app.holder_of(&Search.default_chord(), None), Some(Search));
        app.clear_chord(Search);
        assert_eq!(app.holder_of(&Search.default_chord(), None), None);
    }

    #[test]
    fn a_reset_undoes_a_clear() {
        let mut app = App::bare();
        app.clear_chord(Search);
        assert_eq!(app.reset_chord(Search), None);
        assert_eq!(chord(&app, Search), Some(Search.default_chord()));
    }

    #[test]
    fn a_row_resets_onto_a_chord_its_shared_partner_holds() {
        let mut app = App::bare();
        app.clear_chord(WorktreeToggle);
        assert_eq!(app.reset_chord(WorktreeToggle), None);
        assert_eq!(chord(&app, WorktreeToggle), Some(WorktreeToggle.default_chord()));
    }

    #[test]
    fn a_reset_onto_a_taken_chord_changes_nothing_and_names_the_holder() {
        let mut app = App::bare();
        app.clear_chord(Search);
        app.set_chord(SidebarToggle, k("f"));
        assert_eq!(app.reset_chord(Search), Some(SidebarToggle));
        assert_eq!(chord(&app, Search), None);
    }

    #[test]
    fn recording_the_default_again_undoes_a_clear() {
        let mut app = App::bare();
        app.clear_chord(Search);
        app.set_chord(Search, Search.default_chord());
        assert_eq!(chord(&app, Search), Some(Search.default_chord()));
        assert!(!app.rebound(Search));
    }

    #[test]
    fn a_rebinding_is_saved_as_react_saves_it() {
        let mut app = App::bare();
        app.set_chord(Search, k("!").shift().code("Digit1"));
        assert_eq!(
            app.prefs.get(STORED),
            Some(&json!({ "search": { "key": "!", "meta": true, "shift": true, "alt": false, "code": "Digit1" } }))
        );
        assert_eq!(
            chord(&restarted(&app), Search),
            Some(owned(k("!").shift().code("Digit1")))
        );
    }

    #[test]
    fn a_row_that_will_not_read_is_dropped_alone() {
        let raw = json!({ "search": { "key": 4 }, "gone.id": null, "dictate": null, "settings": { "key": "j", "meta": true } });
        let held = coerce(Some(&raw));
        assert_eq!(
            held,
            Overrides::from([(Dictate, None), (Settings, Some(owned(k("j"))))])
        );
    }
}

mod moved_defaults {
    use super::*;
    use Shortcut::*;

    fn yield_moved_defaults(held: &Overrides) -> Overrides {
        super::yield_moved_defaults(held, false)
    }

    /// ⌘⌥[, or ⌘⇧[.
    fn bracket(alt: bool) -> Chord {
        if alt { PanelTabPrev } else { TabPrev }.default_chord()
    }

    #[test]
    fn leave_a_store_with_nothing_in_the_way_untouched() {
        let held = Overrides::from([(Search, Some(k("j")))]);
        assert_eq!(yield_moved_defaults(&held), held);
    }

    #[test]
    fn unbind_a_moved_row_whose_old_chord_is_taken_now() {
        let out = yield_moved_defaults(&Overrides::from([(Search, Some(bracket(true)))]));
        assert_eq!(out[&Search], Some(bracket(true)));
        assert_eq!(out[&PanelTabPrev], None);
    }

    #[test]
    fn put_a_moved_row_back_on_its_old_chord_where_that_is_free() {
        let held = Overrides::from([(Search, Some(bracket(true))), (TabPrev, Some(k("j")))]);
        assert_eq!(yield_moved_defaults(&held)[&PanelTabPrev], Some(bracket(false)));
    }

    #[test]
    fn unbind_a_new_row_whose_default_the_reader_already_holds() {
        let out = yield_moved_defaults(&Overrides::from([(Search, Some(k("l").alt()))]));
        assert_eq!(out[&Search], Some(k("l").alt()));
        assert_eq!(out[&ModeToggle], None);
        assert!(!out.contains_key(&ThemeNext));
    }

    #[test]
    fn write_the_fix_back_on_the_first_read() {
        let mut prefs = Prefs::default();
        prefs.set(STORED, json!({ "search": k("l").alt().write() }));
        let bound = Bound::load(&mut prefs);
        assert_eq!(bound.chord(ModeToggle), None);
        assert_eq!(bound.chord(Search), Some(owned(k("l").alt())));
        let saved = prefs.get(STORED).and_then(Value::as_object).unwrap();
        assert_eq!(saved.get("mode.toggle"), Some(&Value::Null));
    }
}

#[test]
fn a_mac_accent_records_as_its_letter() {
    use rune::{PhysicalInput, PhysicalKeyCode as Code};
    let down = |key, mods: rune::Mods, text: Option<&str>| PhysicalInput::Key {
        key,
        mods,
        pressed: true,
        repeat: false,
        text: text.map(String::from),
        consumed_mods: rune::Mods::default(),
    };
    let alt = rune::Mods {
        alt: true,
        ..rune::Mods::default()
    };
    let n = started_accent(&down(Code::KeyN, alt, None)).unwrap();
    let chord = Chord::from_press(&n).unwrap();
    assert_eq!(
        (&*chord.key, chord.alt, chord.code.as_deref()),
        ("n", true, Some("KeyN"))
    );
    // One that types something comes as an ordinary key, and ⌘⌥N is a command.
    assert_eq!(started_accent(&down(Code::KeyO, alt, Some("ø"))), None);
    let cmd = rune::Mods { cmd: true, ..alt };
    assert_eq!(started_accent(&down(Code::KeyN, cmd, None)), None);
    assert_eq!(started_accent(&down(Code::ArrowUp, alt, None)), None);
    assert_eq!(Press::accent(&down(Code::KeyN, alt, None)).is_some(), MAC);
}
