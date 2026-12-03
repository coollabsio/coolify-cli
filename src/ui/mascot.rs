//! The mascot: the only place with personality and color. It puts on
//! sunglasses when something works, because Coolify is cool (see
//! [`success_frames`]).

use super::theme::{self, Tone};
use std::{env, time::Duration};
use unicode_width::UnicodeWidthStr;

/// Messages start at this column; faces are padded to it. It matches the
/// label column plus one space, so faces and step labels line up.
pub const COLUMN: usize = 10;
/// One frame of the checking glance.
pub const CHECK_FRAME: Duration = Duration::from_millis(400);
/// One frame of putting on sunglasses.
pub const SUCCESS_FRAME: Duration = Duration::from_millis(550);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    /// Greeting and waiting.
    Idle,
    /// The other frame of the checking glance.
    Glance,
    /// Found the instance.
    Found,
    /// Something worked along the way.
    Happy,
    /// Something needs fixing.
    Problem,
    /// The user stopped.
    Cancelled,
}

/// The checking animation loops over these faces.
pub const CHECKING: [Face; 2] = [Face::Idle, Face::Glance];

impl Face {
    pub fn text(self, unicode: bool) -> &'static str {
        match (self, unicode) {
            (Face::Idle, true) => "( •_•)",
            (Face::Glance, true) => "(•_• )",
            (Face::Found, true) => "( •o•)",
            (Face::Happy, true) => "( •‿•)",
            (Face::Problem, true) => "(•_• ;)",
            (Face::Cancelled, _) => "( -_-)",
            (Face::Idle | Face::Found | Face::Happy, false) => "( o_o)",
            (Face::Glance, false) => "(o_o )",
            (Face::Problem, false) => "(o_o ;)",
        }
    }

    pub fn tone(self) -> Tone {
        match self {
            Face::Problem => Tone::Rose,
            Face::Cancelled => Tone::Dim,
            _ => Tone::Purple,
        }
    }

    /// The colored face, padded so the message starts at [`COLUMN`].
    pub fn render(self, unicode: bool) -> String {
        frame(self.text(unicode), self.tone())
    }
}

/// Putting on sunglasses, played once and held on the last frame.
pub fn success_frames(unicode: bool) -> [&'static str; 3] {
    if unicode {
        ["( •_•)", "( •_•)>⌐■-■", "(⌐■_■)"]
    } else {
        ["( o_o)", "( o_o)>B-", "(B-)"]
    }
}

/// A colored frame, padded to [`COLUMN`].
pub fn frame(text: &str, tone: Tone) -> String {
    let pad = COLUMN.saturating_sub(text.width()).max(1);
    format!("{}{}", theme::paint(text, tone), " ".repeat(pad))
}

/// Unicode faces need a UTF-8 terminal. Windows consoles take Unicode
/// through the wide-character API that Rust uses, so they always get it.
pub fn unicode() -> bool {
    if cfg!(windows) {
        return true;
    }
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|name| env::var(name).ok())
        .find(|value| !value.is_empty())
        .is_some_and(|value| {
            let value = value.to_ascii_lowercase();
            value.contains("utf-8") || value.contains("utf8")
        })
}

#[cfg(test)]
mod tests {
    use super::{COLUMN, Face, success_frames};
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn every_face_fits_the_column() {
        let faces = [
            Face::Idle,
            Face::Glance,
            Face::Found,
            Face::Happy,
            Face::Problem,
            Face::Cancelled,
        ];
        for unicode in [true, false] {
            for face in faces {
                assert!(face.text(unicode).width() < COLUMN, "{face:?}");
                assert_eq!(super::super::theme::width(&face.render(unicode)), COLUMN);
            }
            // The sunglasses frames play inside the banner box, not the column.
            for frame in success_frames(unicode) {
                assert!(frame.width() <= 11, "{frame}");
            }
        }
    }

    #[test]
    fn ascii_fallback_has_no_unicode() {
        assert_eq!(super::success_frames(false)[2], "(B-)");
        assert_eq!(Face::Problem.text(false), "(o_o ;)");
        assert!(success_frames(false).iter().all(|f| f.is_ascii()));
    }
}
