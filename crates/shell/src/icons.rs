//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image, vault, wins};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Are they seen on a light ground? Some apps have another picture for it.
pub static LIGHT: AtomicBool = AtomicBool::new(false);

/// Do full squares get round corners?
pub static ROUND: AtomicBool = AtomicBool::new(false);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

/// Slow; runs on a worker thread. `window` is one of the app's, if it has any.
pub fn load(key: &str, window: Option<isize>) -> Option<Pixels> {
    if key.starts_with("agent:") {
        let bytes: &[u8] = match key {
            "agent:dark/claude" => include_bytes!("../res/agents/dark/claude-color.png"),
            "agent:dark/codex" => include_bytes!("../res/agents/dark/codex.png"),
            "agent:dark/gemini" => include_bytes!("../res/agents/dark/gemini-color.png"),
            "agent:dark/deepseek" => include_bytes!("../res/agents/dark/deepseek-color.png"),
            "agent:dark/qwen" => include_bytes!("../res/agents/dark/qwen-color.png"),
            "agent:dark/antigravity" => include_bytes!("../res/agents/dark/antigravity-color.png"),
            "agent:dark/kimi" => include_bytes!("../res/agents/dark/kimi-color.png"),
            "agent:dark/cursor" => include_bytes!("../res/agents/dark/cursor.png"),
            "agent:light/cursor" => include_bytes!("../res/agents/light/cursor.png"),
            "agent:dark/githubcopilot" => include_bytes!("../res/agents/dark/githubcopilot.png"),
            "agent:light/githubcopilot" => include_bytes!("../res/agents/light/githubcopilot.png"),
            "agent:dark/grok" => include_bytes!("../res/agents/dark/grok.png"),
            "agent:light/grok" => include_bytes!("../res/agents/light/grok.png"),
            "agent:dark/openai" => include_bytes!("../res/agents/dark/openai.png"),
            "agent:light/openai" => include_bytes!("../res/agents/light/openai.png"),
            "agent:dark/opencode" => include_bytes!("../res/agents/dark/opencode.png"),
            "agent:light/opencode" => include_bytes!("../res/agents/light/opencode.png"),
            "agent:dark/windsurf" => include_bytes!("../res/agents/dark/windsurf.png"),
            "agent:light/windsurf" => include_bytes!("../res/agents/light/windsurf.png"),
            _ => return None,
        };
        let mut pixels = image::trim(image::decode(bytes, 64).ok()?);
        if key == "agent:dark/codex" {
            // Paint the silhouette in premultiplied BGRA. The terminal cutouts keep their alpha.
            for (y, row) in pixels.bgra.chunks_exact_mut(pixels.w as usize * 4).enumerate() {
                let t = y as f32 / pixels.h.saturating_sub(1).max(1) as f32;
                let color = [255.0, 167.0 - 107.0 * t, 176.0 - 119.0 * t];
                for px in row.as_chunks_mut::<4>().0 {
                    for i in 0..3 {
                        px[i] = (color[i] * px[3] as f32 / 255.0).round() as u8;
                    }
                }
            }
        }
        return Some(pixels);
    }
    // Windows cannot look into the pictures that were copied.
    let ours = |p, max| vault::ours(p).then(|| image::decode(&vault::read(p).ok()?, max).ok()).flatten();
    if let Some(p) = key.strip_prefix("preview:") {
        return ours(p, 256).or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix(BIG) {
        let big = crate::jobs::BIG;
        return ours(p, big).or_else(|| image::load(p, big).ok()).or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix("wall:") {
        return image::load(p, 280).ok();
    }
    if let Some(p) = key.strip_prefix(FACE) {
        return image::load(p, 128).ok();
    }
    if key.starts_with("tray:") || key.is_empty() {
        return None;
    }
    let round = |p| if ROUND.load(Relaxed) { image::round_off(p) } else { p };
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, SIZE.load(Relaxed).max(96) as u32).ok().map(round);
    }
    // Without an icon in the program Windows would only give a blank one.
    let own = window.filter(|_| matches!(ext.as_str(), "exe" | "lnk") && !apps::has_icon(key)).and_then(wins::icon);
    let app = || apps::icon(key, SIZE.load(Relaxed), LIGHT.load(Relaxed));
    own.or_else(app).or_else(|| apps::sender_icon(key)).or_else(|| window.and_then(wins::icon)).map(round)
}

#[test]
fn embedded_marks_decode_on_both_themes() {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    for name in ["claude", "codex", "cursor", "opencode", "openai", "githubcopilot", "grok", "windsurf", "gemini", "deepseek", "qwen", "kimi", "antigravity"] {
        for dark in [false, true] {
            let key = smooth_core::usage::logo_key(name, dark).unwrap();
            let b = load(&key, None).unwrap_or_else(|| panic!("{key}"));
            assert!(b.w > 0 && b.h > 0);
            assert!(b.bgra.as_chunks::<4>().0.iter().any(|c| c[3] > 128), "{key}");
        }
    }
    unsafe {
        CoUninitialize();
    }
}
