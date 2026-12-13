//! What the panel says about an update: where it stands ([`Status`]) and
//! the words for it ([`line`]). Kept apart from `update.rs`, which holds the
//! mechanism (the feed, the download, the signature), so the web demo
//! (`apps/pulse-web-demo`) shows the same Settings row from the same words
//! without the network and signature crates.

/// Where an update stands, as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    /// Nothing to show: up to date, not checked yet, or updates are off.
    #[default]
    None,
    /// A newer version is published; a click installs it.
    Available { version: String },
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    /// The setup is verified and about to start.
    Installing { version: String },
    /// The setup runs; Pulse closes now so it can be replaced.
    Restarting { version: String },
    /// Nothing was installed; a click tries again.
    Failed { why: String },
}

/// What the panel shows for a [`Status`]: `state` 0 nothing, 1 available, 2
/// busy, 3 failed; a title, a note and the button for the Settings row; and
/// one short line for the compact view.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Line {
    pub state: i32,
    pub title: String,
    pub note: String,
    pub button: String,
    pub short: String,
}

/// The panel's words for `status`.
pub fn line(status: &Status) -> Line {
    match status {
        Status::None => Line::default(),
        Status::Available { version } => Line {
            state: 1,
            title: format!("Pulse {version} is available"),
            note: "Pulse closes, installs it and starts again.".into(),
            button: "Install".into(),
            short: format!("Pulse {version} is available"),
        },
        Status::Downloading { version, percent } => {
            let done = percent.map(|p| format!(" {p}%")).unwrap_or_default();
            Line {
                state: 2,
                title: format!("Updating to Pulse {version}"),
                note: format!("Downloading...{done}"),
                button: String::new(),
                short: format!("Downloading {version}...{done}"),
            }
        }
        Status::Installing { version } | Status::Restarting { version } => Line {
            state: 2,
            title: format!("Updating to Pulse {version}"),
            note: "Installing. Pulse starts again in a moment.".into(),
            button: String::new(),
            short: format!("Installing {version}..."),
        },
        Status::Failed { why } => Line {
            state: 3,
            title: "The update was not installed".into(),
            note: why.clone(),
            button: "Try again".into(),
            short: "The update was not installed".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_says_where_the_update_stands() {
        assert_eq!(line(&Status::None).state, 0);
        let available = line(&Status::Available {
            version: "0.8.0".into(),
        });
        assert_eq!(available.state, 1);
        assert_eq!(available.title, "Pulse 0.8.0 is available");
        assert_eq!(available.button, "Install");
        let downloading = line(&Status::Downloading {
            version: "0.8.0".into(),
            percent: Some(45),
        });
        assert_eq!(downloading.state, 2);
        assert_eq!(downloading.note, "Downloading... 45%");
        assert_eq!(downloading.short, "Downloading 0.8.0... 45%");
        assert_eq!(
            line(&Status::Downloading {
                version: "0.8.0".into(),
                percent: None
            })
            .note,
            "Downloading..."
        );
        let failed = line(&Status::Failed { why: "Why.".into() });
        assert_eq!((failed.state, failed.note.as_str()), (3, "Why."));
        assert_eq!(failed.button, "Try again");
        // No em dash anywhere the panel can show.
        for status in [
            Status::Available {
                version: "1.0.0".into(),
            },
            Status::Installing {
                version: "1.0.0".into(),
            },
            Status::Restarting {
                version: "1.0.0".into(),
            },
        ] {
            let l = line(&status);
            assert!(!format!("{l:?}").contains('\u{2014}'));
        }
    }
}
