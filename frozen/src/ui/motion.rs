//! Less motion for who asks their desktop for it, as a web page does by `prefers-reduced-motion`:
//! what moves then arrives at once.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use eframe::egui::Context;

/// How long something that moves for `seconds` takes: no time where less motion was asked.
pub(crate) fn time(ctx: &Context, seconds: f32) -> f32 {
    let still = ctx.global_style().animation_time <= 0.0;
    if still { 0.0 } else { seconds }
}

/// Asks the desktop once, off the interface's thread. Its animations turned off, those of the
/// client go too.
pub fn follow_desktop(ctx: &Context, config_home: Option<PathBuf>) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        if desktop_is_still(config_home.as_deref()) {
            ctx.all_styles_mut(|style| style.animation_time = 0.0);
            ctx.request_repaint();
        }
    });
}

/// GTK's setting, which the browsers follow too: GNOME's, or the one of a file elsewhere.
fn desktop_is_still(config_home: Option<&Path>) -> bool {
    let gnome = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .stderr(Stdio::null())
        .output();
    if gnome.is_ok_and(|said| said.stdout.trim_ascii() == b"false") {
        return true;
    }
    let read = |version| {
        let file = config_home?.join(version).join("settings.ini");
        std::fs::read_to_string(file).ok()
    };
    let mut files = ["gtk-4.0", "gtk-3.0"].into_iter().filter_map(read);
    files.any(|settings| file_is_still(&settings))
}

fn file_is_still(settings: &str) -> bool {
    settings.lines().any(|line| {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        let value = value.trim().to_ascii_lowercase();
        key.trim() == "gtk-enable-animations" && ["0", "false"].contains(&value.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_without_animations_has_less_motion() {
        assert!(file_is_still("[Settings]\ngtk-enable-animations=0\n"));
        assert!(file_is_still(
            "[Settings]\r\ngtk-enable-animations = False\r\n"
        ));
        for other in [
            "gtk-enable-animations=1",
            "gtk-enable-animations",
            "",
            "x=0",
        ] {
            assert!(!file_is_still(other), "{other}");
        }
        let ctx = Context::default();
        assert_eq!(time(&ctx, 0.2), 0.2);
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        assert_eq!(time(&ctx, 0.2), 0.0);
    }
}
