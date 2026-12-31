//! What the writer has chosen, for the whole app and for the next start.

use crate::theme::Appearance;
use gpui::{App, BorrowAppContext as _, Global};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tempfile::NamedTempFile;

gpui::actions!(
    ovid,
    [
        MatchMac,
        Light,
        Dark,
        Bigger,
        Smaller,
        FoldersAndTags,
        Focus
    ]
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Where the writer keeps their pieces, once they have said so.
    pub folder: Option<PathBuf>,
    /// The piece in it that was on the page last.
    pub last: Option<PathBuf>,
    /// Whether the folders and tags are beside the list.
    pub shelves: bool,
    /// Whether there is only the page, without the list.
    pub focus: bool,
    /// Whether the paragraphs that the writer isn't in are faint then.
    pub dim: bool,
    pub appearance: Appearance,
    pub text_size: f32,
    /// Where they are kept. Without it, only until Ovid ends.
    #[serde(skip)]
    file: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            folder: None,
            last: None,
            shelves: false,
            focus: false,
            dim: true,
            appearance: Appearance::default(),
            text_size: 18.0,
            file: None,
        }
    }
}

impl Global for Settings {}

impl Settings {
    /// What `file` says, or the usual ones if there is none.
    pub fn read(file: PathBuf) -> Self {
        let kept = fs::read(&file).ok();
        let kept: Option<Self> = kept.and_then(|kept| serde_json::from_slice(&kept).ok());
        Self {
            file: Some(file),
            ..kept.unwrap_or_default()
        }
    }

    fn resize_text(&mut self, by: f32) {
        self.text_size = (self.text_size + by).clamp(15.0, 22.0);
    }

    fn write(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let folder = file.parent().unwrap_or(file);
        fs::create_dir_all(folder)?;
        // If the disk is full, the old ones stay.
        let new = NamedTempFile::new_in(folder)?;
        serde_json::to_writer_pretty(&new, self)?;
        new.persist(file)?;
        Ok(())
    }
}

/// Change the settings, in every window and for the next start.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    cx.default_global::<Settings>();
    cx.update_global(|settings: &mut Settings, _| {
        change(settings);
        if let Err(e) = settings.write() {
            eprintln!("ovid: couldn’t keep the settings: {e}");
        }
    });
}

/// What the menu can change, whichever window is in front.
pub fn handle_changes(cx: &mut App) {
    cx.on_action(|_: &MatchMac, cx| change(cx, |s| s.appearance = Appearance::MatchMac));
    cx.on_action(|_: &Light, cx| change(cx, |s| s.appearance = Appearance::Light));
    cx.on_action(|_: &Dark, cx| change(cx, |s| s.appearance = Appearance::Dark));
    cx.on_action(|_: &Bigger, cx| change(cx, |s| s.resize_text(1.0)));
    cx.on_action(|_: &Smaller, cx| change(cx, |s| s.resize_text(-1.0)));
    cx.on_action(|_: &FoldersAndTags, cx| {
        change(cx, |s| {
            // They are beside the list, which Focus has put away.
            s.shelves = s.focus || !s.shelves;
            s.focus = false;
        });
    });
    cx.on_action(|_: &Focus, cx| change(cx, |s| s.focus = !s.focus));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_chosen_is_there_again() {
        let folder = tempfile::TempDir::new().unwrap();
        let file = folder.path().join("Ovid/settings.json");
        let mut settings = Settings::read(file.clone());
        assert_eq!(settings.text_size, 18.0);
        settings.appearance = Appearance::Dark;
        settings.text_size = 20.0;
        settings.write().unwrap();
        assert_eq!(Settings::read(file.clone()), settings);
        // From an Ovid that knew other ones.
        fs::write(&file, r#"{"text_size": 16.0, "old": 1}"#).unwrap();
        let settings = Settings::read(file.clone());
        assert_eq!(settings.text_size, 16.0);
        assert_eq!(settings.appearance, Appearance::MatchMac);
        fs::write(&file, "{").unwrap();
        assert_eq!(Settings::read(file).text_size, 18.0);
    }
}
