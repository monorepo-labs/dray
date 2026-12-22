//! Linux's file and folder chooser, GTK's own rather than the dialog plugin's.
//! The plugin there runs on its xdg-portal backend (see Cargo.toml), which
//! falls back to `zenity` and, with neither on the machine (a bare XFCE or i3
//! desktop), answers as if the reader had cancelled: the button did nothing.
//! `FileChooserNative` needs neither, and still goes through the portal where
//! GTK would (Flatpak, Snap, `GTK_USE_PORTAL=1`).

/// Asks the reader for files, or a folder with `directory`, and answers the
/// paths chosen, empty on cancel. Linux alone; elsewhere `filePicker.ts` calls
/// the dialog plugin.
#[tauri::command]
pub async fn pick_paths(
    app: tauri::AppHandle,
    directory: bool,
    multiple: bool,
    title: Option<String>,
) -> Result<Vec<String>, String> {
    imp::pick(app, directory, multiple, title).await
}

#[cfg(target_os = "linux")]
mod imp {
    use gtk::prelude::*;
    use std::cell::RefCell;
    use tauri::Manager;

    pub(super) async fn pick(
        app: tauri::AppHandle,
        directory: bool,
        multiple: bool,
        title: Option<String>,
    ) -> Result<Vec<String>, String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let handle = app.clone();
        app.run_on_main_thread(move || {
            let parent = handle.get_webview_window("main").and_then(|w| w.gtk_window().ok());
            let action = if directory {
                gtk::FileChooserAction::SelectFolder
            } else {
                gtk::FileChooserAction::Open
            };
            let chooser =
                gtk::FileChooserNative::new(title.as_deref(), parent.as_ref(), action, None, None);
            chooser.set_select_multiple(multiple);
            chooser.set_modal(true);
            // GTK keeps no reference to a native dialog, so the handler holds
            // one until it answers; the emission holds its own meanwhile.
            let pending = RefCell::new(Some((tx, chooser.clone())));
            chooser.connect_response(move |chooser, response| {
                let paths = match response {
                    gtk::ResponseType::Accept => chooser.filenames(),
                    _ => Vec::new(),
                };
                if let Some((tx, _keep)) = pending.borrow_mut().take() {
                    let _ = tx.send(paths);
                }
            });
            chooser.show();
        })
        .map_err(|e| e.to_string())?;
        let paths = rx.await.map_err(|_| "the file chooser closed without answering".to_string())?;
        // A path that is not UTF-8 cannot travel as a string intact; dropped
        // rather than handed on mangled.
        Ok(paths.into_iter().filter_map(|p| p.into_os_string().into_string().ok()).collect())
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    pub(super) async fn pick(
        _app: tauri::AppHandle,
        _directory: bool,
        _multiple: bool,
        _title: Option<String>,
    ) -> Result<Vec<String>, String> {
        Err("pick_paths is Linux's; this platform uses the dialog plugin".into())
    }
}
