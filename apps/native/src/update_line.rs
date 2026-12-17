//! What the panel says about an update: where it stands ([`Status`]) and
//! the words for it ([`line`]). Kept apart from `update.rs`, which holds the
//! mechanism (the feed, the download, the signature), so the web demo
//! (`apps/pulse-web-demo`) shows the same Settings row from the same words
//! without the network and signature crates.

/// Where an update stands, as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    /// No row: this copy does not update itself (a development build, a
    /// test run without a feed of its own).
    #[default]
    None,
    /// Nothing known yet; Check now looks. `off`: "Updates" is Off.
    Idle { off: bool },
    /// A click on Check now is reading the feed.
    Checking,
    /// The last check found nothing newer than `version`, this one.
    UpToDate { version: String },
    /// A click on Check now could not read the feed.
    CheckFailed,
    /// A newer version is published; a click installs it.
    Available { version: String },
    /// "Install automatically": a newer version is being downloaded and
    /// checked in the background, for the next start.
    Staging { version: String },
    /// "Install automatically": a newer version is kept and checked; it
    /// installs the next time Pulse starts, or now on a click.
    Staged { version: String },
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
/// busy, 3 failed, 4 nothing new (the button checks), 5 ready for the next
/// start; a title, a note and the button for the Settings row; and one short
/// line for the compact view. The gear has a dot for 1 and 5.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Line {
    pub state: i32,
    pub title: String,
    pub note: String,
    pub button: String,
    pub short: String,
}

/// The note under "Updates" in Settings for each choice (Install
/// automatically, Ask me, Off), in plain words.
pub const MODE_NOTES: [&str; 3] = [
    "Installs the next time Pulse starts, never while it runs.",
    "Shows a new version here. Installs only when you click.",
    "Never checks by itself. Check now still looks once.",
];

/// The words of the notice when an update is kept for the next start.
pub fn ready_notice(version: &str) -> String {
    format!("Pulse {version} is ready. It installs the next time Pulse starts.")
}

/// The words of the notice on the first start of a newer version.
pub fn updated_notice(version: &str) -> String {
    format!("Pulse updated to {version}.")
}

/// Why the row says "not installed" after an install at start failed.
pub fn failed_at_start(version: &str) -> String {
    format!(
        "Pulse {version} could not be installed when Pulse started. It will not try again by itself."
    )
}

/// The panel's words for `status`.
pub fn line(status: &Status) -> Line {
    let check = |title: String, note: &str, state: i32| Line {
        state,
        short: title.clone(),
        title,
        note: note.into(),
        button: "Check now".into(),
    };
    match status {
        Status::None => Line::default(),
        Status::Idle { off: false } => check(
            "Check for updates".into(),
            "Pulse also looks once a day.",
            4,
        ),
        Status::Idle { off: true } => check(
            "Check for updates".into(),
            "Updates are off. Check now looks once.",
            4,
        ),
        Status::UpToDate { version } => Line {
            note: format!("Pulse {version} is the newest version."),
            ..check("Pulse is up to date".into(), "", 4)
        },
        Status::CheckFailed => check(
            "Couldn't check for updates".into(),
            "Check the connection and try again.",
            3,
        ),
        Status::Checking => Line {
            state: 2,
            title: "Checking for updates...".into(),
            note: String::new(),
            button: String::new(),
            short: "Checking for updates...".into(),
        },
        Status::Available { version } => Line {
            state: 1,
            title: format!("Pulse {version} is available"),
            note: "Pulse closes, installs it and starts again.".into(),
            button: "Install".into(),
            short: format!("Pulse {version} is available"),
        },
        Status::Staging { version } => Line {
            state: 2,
            title: format!("Getting Pulse {version} ready"),
            note: "Downloading in the background. It installs the next time Pulse starts.".into(),
            button: String::new(),
            short: format!("Getting {version} ready..."),
        },
        Status::Staged { version } => Line {
            state: 5,
            title: format!("Pulse {version} is ready"),
            note:
                "It installs the next time Pulse starts. Install now closes Pulse and installs it."
                    .into(),
            button: "Install now".into(),
            short: format!("Pulse {version} is ready"),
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

    /// Check now whenever nothing newer is known; Install now once an update
    /// is kept for the next start.
    #[test]
    fn check_now_until_an_update_is_known_then_install_now() {
        for status in [
            Status::Idle { off: false },
            Status::Idle { off: true },
            Status::UpToDate {
                version: "0.10.0".into(),
            },
            Status::CheckFailed,
        ] {
            assert_eq!(line(&status).button, "Check now", "{status:?}");
        }
        assert_eq!(line(&Status::Idle { off: true }).state, 4);
        assert_eq!(line(&Status::CheckFailed).state, 3);
        let staged = line(&Status::Staged {
            version: "0.11.0".into(),
        });
        assert_eq!(staged.state, 5);
        assert_eq!(staged.title, "Pulse 0.11.0 is ready");
        assert_eq!(staged.button, "Install now");
        assert_eq!(staged.short, "Pulse 0.11.0 is ready");
        for busy in [
            Status::Checking,
            Status::Staging {
                version: "0.11.0".into(),
            },
        ] {
            let l = line(&busy);
            assert_eq!((l.state, l.button.as_str()), (2, ""), "{busy:?}");
        }
        assert_eq!(
            ready_notice("0.11.0"),
            "Pulse 0.11.0 is ready. It installs the next time Pulse starts."
        );
        assert_eq!(updated_notice("0.11.0"), "Pulse updated to 0.11.0.");
        for text in MODE_NOTES
            .iter()
            .map(|s| (*s).to_owned())
            .chain([failed_at_start("0.11.0")])
        {
            assert!(!text.contains('\u{2014}'), "{text}");
            assert!(text.ends_with('.'), "{text}");
        }
    }
}
