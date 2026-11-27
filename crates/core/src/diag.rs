//! "Record what a game does to its window": logs every change to the
//! windows of the target's process (style, size, position, title, ...).
//! This is the BorderlessDiag script from the investigation, built in.

use std::collections::BTreeMap;

use crate::platform::{ShowState, WindowApi, WindowId};

pub struct Recorder {
    target: WindowId,
    started_ms: u64,
    duration_ms: u64,
    last: BTreeMap<WindowId, String>,
    lines: Vec<String>,
}

pub fn describe(api: &impl WindowApi, w: WindowId) -> Option<String> {
    let r = api.window_rect(w).ok()?;
    let c = api.client_rect(w).ok()?;
    let show = match api.show_state(w) {
        ShowState::Normal => "normal",
        ShowState::Minimized => "minimized",
        ShowState::Maximized => "maximized",
    };
    Some(format!(
        "{w} class={} show={show} topmost={} style={:#010x} ex={:#010x} window={},{} {}x{} client={},{} {}x{} title=\"{}\"",
        api.class_name(w).unwrap_or_default(),
        api.is_topmost(w),
        api.style(w).ok()?,
        api.ex_style(w).ok()?,
        r.x,
        r.y,
        r.w,
        r.h,
        c.x,
        c.y,
        c.w,
        c.h,
        api.title(w).unwrap_or_default(),
    ))
}

impl Recorder {
    pub fn start(api: &impl WindowApi, target: WindowId, now_ms: u64, duration_ms: u64) -> Self {
        let mut rec =
            Self { target, started_ms: now_ms, duration_ms, last: BTreeMap::new(), lines: Vec::new() };
        rec.lines.push(format!(
            "=== Borderless window recording: {} ({target}) for {} s ===",
            api.process_name(target).unwrap_or_else(|| "unknown".into()),
            duration_ms / 1000
        ));
        rec.poll(api, now_ms);
        rec
    }

    /// Record changes since the last poll. Returns false once the recording is over.
    pub fn poll(&mut self, api: &impl WindowApi, now_ms: u64) -> bool {
        let t = now_ms.saturating_sub(self.started_ms);
        let mut seen = Vec::new();
        for w in api.windows_of_process(self.target) {
            let Some(desc) = describe(api, w) else {
                continue;
            };
            seen.push(w);
            match self.last.get(&w) {
                None => self.lines.push(format!("{t:>7}ms NEW    {desc}")),
                Some(old) if *old != desc => self.lines.push(format!("{t:>7}ms CHANGE {desc}")),
                Some(_) => continue,
            }
            self.last.insert(w, desc);
        }
        let gone: Vec<_> = self.last.keys().copied().filter(|w| !seen.contains(w)).collect();
        for w in gone {
            self.lines.push(format!("{t:>7}ms GONE   {w}"));
            self.last.remove(&w);
        }
        t < self.duration_ms
    }

    pub fn finish(mut self) -> String {
        self.lines.push("=== end ===".into());
        self.lines.join("\n") + "\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Rect;
    use crate::platform::fake::{FakeApi, FakeWindow};

    #[test]
    fn records_new_changed_and_gone_windows_of_the_process_only() {
        let api = FakeApi::new();
        let game = api.add(FakeWindow::captioned("game.exe", Rect::new(100, 100, 800, 600)));
        let mut helper = FakeWindow::captioned("game.exe", Rect::new(0, 0, 10, 10));
        helper.visible = false;
        let helper = api.add(helper);
        let mut other = FakeWindow::captioned("other.exe", Rect::new(0, 0, 10, 10));
        other.pid = 200;
        api.add(other);

        let mut rec = Recorder::start(&api, game, 1000, 10_000);
        assert!(rec.poll(&api, 1010), "nothing changed, still recording");
        api.with(game, |g| g.style = 0x9400_0000);
        api.close(helper);
        assert!(rec.poll(&api, 1500));
        assert!(!rec.poll(&api, 11_000), "finished after its duration");
        let text = rec.finish();
        let lines: Vec<&str> = text.lines().collect();

        assert!(lines[0].contains("game.exe") && lines[0].contains("10 s"));
        assert_eq!(lines.iter().filter(|l| l.contains("NEW")).count(), 2, "{text}");
        assert!(!text.contains("other.exe") && !text.contains("title=\"other\""));
        let change = lines.iter().find(|l| l.contains("CHANGE")).expect(&text);
        assert!(change.starts_with("    500ms") && change.contains("style=0x94000000"), "{change}");
        assert!(lines.iter().any(|l| l.contains("GONE") && l.contains(&helper.to_string())));
        assert_eq!(*lines.last().unwrap(), "=== end ===");
    }

    #[test]
    fn describe_includes_the_details() {
        let api = FakeApi::new();
        let w = api.add(FakeWindow::captioned("game.exe", Rect::new(100, 100, 800, 600)));
        let d = describe(&api, w).unwrap();
        for part in [
            "class=GameWindowClass",
            "show=normal",
            "topmost=false",
            "style=0x14cf0000",
            "ex=0x00000100",
            "window=92,69 816x639",
            "client=100,100 800x600",
            "title=\"game\"",
        ] {
            assert!(d.contains(part), "{part} missing from {d}");
        }
        api.with(w, |g| g.show = ShowState::Maximized);
        assert!(describe(&api, w).unwrap().contains("show=maximized"));
        api.with(w, |g| g.show = ShowState::Minimized);
        assert!(describe(&api, w).unwrap().contains("show=minimized"));
        api.close(w);
        assert_eq!(describe(&api, w), None);
    }
}
