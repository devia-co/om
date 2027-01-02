//! Playing a video inside an app: the page an app shows in a web view, what
//! the page says back, and what the app asks of it. The apps hold no
//! JavaScript and read none (ADR 0065).

use serde::Deserialize;

use crate::entry::Video;

const PAGE: &str = include_str!("player.html");
const YOUTUBE: &str = include_str!("player_youtube.js");
const STAND_IN: &str = include_str!("player_stand_in.js");

/// What the page of a player says to the app that shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, uniffi::Enum)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlayerSaid {
    /// The video can be played, and this is how long it is.
    Ready { length_ms: u32 },
    /// Where it is now, said four times a second.
    At { at_ms: u32, playing: bool },
    /// It will not play here: its maker turned that off, it is gone, or
    /// there is no network. `code` is the player's own number for why.
    Refused { code: i32 },
}

/// What an app asks of the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlayerAsk {
    Play,
    Pause,
    Seek {
        to_ms: u32,
    },
    /// Go back (less than nothing) or on by so much from where it is
    /// (issue 161). The player stops at the start and at the end.
    Skip {
        by_ms: i32,
    },
    /// Show the video's captions, or stop showing them. They are not
    /// shown until asked for (issue 133).
    Captions {
        shown: bool,
    },
}

/// The address the page is shown as coming from. YouTube's player wants to
/// know which app is showing it, and takes that from here.
#[uniffi::export]
pub fn player_origin() -> String {
    "https://co.devia.om".to_string()
}

/// The page that plays a YouTube video, for a web view. It is shown as
/// coming from [`player_origin`].
#[uniffi::export]
pub fn player_page(video: Video) -> String {
    let player = YOUTUBE
        .replace("/*VIDEO*/", &video.id)
        .replace("/*START*/", &(video.start_ms / 1000).to_string());
    // The picture YouTube keeps of each video, under the video's name.
    let poster = format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", video.id);
    PAGE.replace("/*POSTER*/", &poster)
        .replace("/*PLAYER*/", &player)
}

/// A page that behaves as [`player_page`] does and plays nothing, for the
/// apps' own tests: `length_ms` of a clock that runs while it is playing.
#[uniffi::export]
pub fn stand_in_player_page(video: Video, length_ms: u32) -> String {
    let player = STAND_IN
        .replace("/*LENGTH*/", &length_ms.to_string())
        .replace("/*START*/", &(video.start_ms / 1000).to_string());
    // Nothing to show before it plays but the cover itself.
    PAGE.replace("/*POSTER*/", "")
        .replace("/*PLAYER*/", &player)
}

/// What the page said, if it is something a player says.
#[uniffi::export]
pub fn player_said(message: String) -> Option<PlayerSaid> {
    serde_json::from_str(&message).ok()
}

/// The words to hand the page, for the web view to run, to ask something
/// of the player.
#[uniffi::export]
pub fn player_ask(ask: PlayerAsk) -> String {
    match ask {
        PlayerAsk::Play => "om.play()".to_string(),
        PlayerAsk::Pause => "om.pause()".to_string(),
        PlayerAsk::Seek { to_ms } => format!("om.seek({to_ms})"),
        PlayerAsk::Skip { by_ms } => format!("om.skip({by_ms})"),
        PlayerAsk::Captions { shown } => format!("om.captions({shown})"),
    }
}

/// A moment of a video as people write it: `1:05`, or `1:02:03` from an
/// hour on.
#[uniffi::export]
pub fn clock(ms: u32) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}
