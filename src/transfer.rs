//! The file choosers of import and export, and the reading and writing behind them.

use ashpd::desktop::ResponseError;
use cosmic::dialog::file_chooser::{self, FileFilter};
use shorthand_core::Library;
use shorthand_core::store::{self, Problem};

use crate::fl;

fn json() -> FileFilter {
    FileFilter::new("JSON").glob("*.json")
}

/// Asks where the file goes and writes it: whether that worked. None: canceled.
pub async fn export(suggested: String, library: Library) -> Option<bool> {
    let asked = file_chooser::save::Dialog::new()
        .title(fl!("export-title"))
        .file_name(suggested)
        .filter(json())
        .save_file()
        .await;
    let path = match asked {
        Ok(r) => r.url().and_then(|u| u.to_file_path().ok()),
        // What a canceled save comes back as.
        Err(file_chooser::Error::Save(ashpd::Error::Response(ResponseError::Cancelled))) => {
            return None;
        }
        Err(_) => {
            cosmic_ext_log::error!("file-chooser-failed", "No file chooser could be opened");
            None
        }
    };
    let Some(path) = path else {
        return Some(false);
    };
    let written = tokio::task::spawn_blocking(move || {
        store::save(&path, &library).inspect_err(|e| {
            cosmic_ext_log::error!(
                "export-failed",
                "The export could not be saved: {:?}",
                e.kind()
            );
        })
    });
    Some(matches!(written.await, Ok(Ok(()))))
}

/// Asks for a file and reads it. None: canceled.
pub async fn import() -> Option<Result<Library, Problem>> {
    let unreadable = Problem::Io(std::io::ErrorKind::Other);
    let asked = file_chooser::open::Dialog::new()
        .title(fl!("import-title"))
        .filter(json())
        .open_file()
        .await;
    let path = match asked {
        Ok(r) => r.url().to_file_path().ok(),
        Err(file_chooser::Error::Cancelled) => return None,
        Err(_) => {
            cosmic_ext_log::error!("file-chooser-failed", "No file chooser could be opened");
            None
        }
    };
    let Some(path) = path else {
        return Some(Err(unreadable));
    };
    let read = tokio::task::spawn_blocking(move || shorthand_core::transfer::read(&path));
    Some(read.await.unwrap_or(Err(unreadable)))
}
