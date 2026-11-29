//! `dray transcription`: the speech-to-text models on this machine's server,
//! for a server reached over SSH with no Settings page to manage them (#1731).
//! Phones and desktops dictating to the server use the selected one.

use std::io::{IsTerminal, Write};
use std::time::Duration;

use clap::{Args, Subcommand};
use dray_proto::{Request, Response, TranscriptionModelRef, TranscriptionModelSummary};

use crate::{send, unexpected};

#[derive(Subcommand)]
pub enum TranscriptionCommand {
    /// List the models: which are downloaded, and which one is in use.
    Ls,
    /// Download a model, showing its progress. The download runs on the server,
    /// so stopping this command leaves it going; `cancel` calls it off. The
    /// first model downloaded is put in use.
    #[command(after_help = "dray transcription download parakeet-unified-en-0.6b")]
    Download(ModelArg),
    /// Call off a running download.
    Cancel(ModelArg),
    /// Put a downloaded model in use.
    Use(ModelArg),
    /// Delete a downloaded model.
    Rm(ModelArg),
}

#[derive(Args)]
pub struct ModelArg {
    /// A model id, as `dray transcription ls` lists it.
    model: String,
}

/// `dray transcription ls|download|cancel|use|rm`.
pub fn run(command: TranscriptionCommand) -> Result<(), String> {
    let model = |m: ModelArg| TranscriptionModelRef { model: m.model };
    match command {
        TranscriptionCommand::Ls => print_list(&list(Request::ListTranscription)?.0),
        TranscriptionCommand::Download(m) => download(m.model),
        TranscriptionCommand::Cancel(m) => {
            let id = m.model.clone();
            let (models, _) = list(Request::CancelTranscriptionDownload(model(m)))?;
            match find(&models, &id)? {
                m if m.downloading.is_some() => eprintln!("Calling off {}.", m.name),
                m => eprintln!("{} is not downloading.", m.name),
            }
            Ok(())
        }
        TranscriptionCommand::Use(m) => {
            let id = m.model.clone();
            let (models, _) = list(Request::SelectTranscription(model(m)))?;
            eprintln!("Dictation sent to this machine now uses {}.", find(&models, &id)?.name);
            Ok(())
        }
        TranscriptionCommand::Rm(m) => {
            let id = m.model.clone();
            let (models, _) = list(Request::DeleteTranscription(model(m)))?;
            let gone = find(&models, &id)?;
            eprintln!("Deleted {}.", gone.name);
            if !models.iter().any(|m| m.selected) && models.iter().any(|m| m.installed) {
                eprintln!("No model is in use now. Pick one with `dray transcription use <model>`.");
            }
            Ok(())
        }
    }
}

/// Sends `request` and answers the list the server sent back.
fn list(request: Request) -> Result<(Vec<TranscriptionModelSummary>, Option<String>), String> {
    match send(request)? {
        Response::Transcription { models, unsupported } => Ok((models, unsupported)),
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

fn find<'a>(models: &'a [TranscriptionModelSummary], id: &str) -> Result<&'a TranscriptionModelSummary, String> {
    models.iter().find(|m| m.id == id).ok_or_else(|| format!("no model {id}. `dray transcription ls` lists them."))
}

fn print_list(models: &[TranscriptionModelSummary]) -> Result<(), String> {
    let width = models.iter().map(|m| m.id.len()).max().unwrap_or(0);
    let languages = models.iter().map(|m| m.languages.chars().count()).max().unwrap_or(0);
    for m in models {
        let mark = if m.selected { "*" } else { " " };
        let state = match (m.installed, m.downloading, &m.failed) {
            (_, Some(received), _) => format!("downloading {}%", percent(received, m.size_bytes)),
            (true, ..) if m.selected => "in use".to_string(),
            (true, ..) => "downloaded".to_string(),
            (false, None, Some(why)) => format!("failed: {why}"),
            (false, None, None) => String::new(),
        };
        let recommended = if m.recommended { "recommended" } else { "" };
        let line = format!("{mark} {:width$}  {:>7}  {:languages$}  {state:15}  {recommended}", m.id, size(m.size_bytes), m.languages);
        println!("{}", line.trim_end());
    }
    Ok(())
}

/// Starts a download and follows it until it lands, fails or is called off.
fn download(id: String) -> Result<(), String> {
    let (models, unsupported) = list(Request::DownloadTranscription(TranscriptionModelRef { model: id.clone() }))?;
    if let Some(why) = unsupported {
        return Err(why);
    }
    let start = find(&models, &id)?;
    if start.installed {
        eprintln!("{} is already downloaded.", start.name);
        return Ok(());
    }
    let name = start.name.clone();
    let total = start.size_bytes;
    let tty = std::io::stderr().is_terminal();
    let mut shown = None;
    loop {
        let (models, _) = list(Request::ListTranscription)?;
        let now = find(&models, &id)?;
        match (now.installed, now.downloading, &now.failed) {
            (true, ..) => {
                if tty {
                    eprintln!();
                }
                let used = if now.selected { " and in use" } else { "" };
                eprintln!("Downloaded {name}{used}.");
                return Ok(());
            }
            (_, Some(received), _) => {
                let pct = percent(received, total);
                if tty {
                    eprint!("\rDownloading {name}: {pct}% of {}", size(total));
                    let _ = std::io::stderr().flush();
                } else if shown.is_none_or(|s: u64| pct >= s + 10) {
                    eprintln!("Downloading {name}: {pct}%");
                    shown = Some(pct);
                }
            }
            (false, None, Some(why)) => {
                if tty {
                    eprintln!();
                }
                return Err(format!("could not download {name}: {why}"));
            }
            (false, None, None) => {
                if tty {
                    eprintln!();
                }
                return Err(format!("the download of {name} was called off"));
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn percent(received: u64, total: u64) -> u64 {
    (received * 100).checked_div(total).unwrap_or(0).min(100)
}

/// Megabytes under a gigabyte, as Settings writes them.
fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{} MB", mb.round())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_settings_writes_them() {
        assert_eq!(size(218_000_000), "218 MB");
        assert_eq!(size(1_187_000_000), "1.2 GB");
    }

    #[test]
    fn percent_never_divides_by_zero_or_passes_a_hundred() {
        assert_eq!(percent(5, 0), 0);
        assert_eq!(percent(50, 200), 25);
        assert_eq!(percent(300, 200), 100);
    }
}
