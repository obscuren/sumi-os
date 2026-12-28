//! A menu's right column shows the same keys that the command table accepts.
use super::{Item, MenuRow, Result, Shortcut};
use sumi_gfx::text::{Face, Line, layout};

const GAP: u32 = 12;

fn line(text: &str, size: u8, scale: u8) -> Result<Line> {
    Ok(layout(text, Face::Ui, size, scale).map_err(|_| sumi_ui::Error::Text)?)
}

/// Measure once per level, before hit testing. Reserve the navigation strip
/// even if this level happens to fit without it.
pub(super) fn width(items: &[Item], size: u8, scale: u8) -> u32 {
    let mut width = 230;
    for row in items.iter().map(|item| &item.row) {
        if row.shortcuts.is_empty() {
            continue;
        }
        let text = format!("{}{}", row.title(), row.legend());
        if let Ok(both) = line(&text, size, scale) {
            let columns = both.width().div_ceil(u32::from(scale));
            width = width.max(10 + super::RAIL + GAP + columns);
        }
    }
    width.min(480)
}

impl MenuRow {
    fn title(&self) -> String {
        let tick = if self.checked { "* " } else { "  " };
        let more = if self.submenu { "  >" } else { "" };
        format!("{tick}{}{more}", self.label)
    }

    fn legend(&self) -> String {
        self.shortcuts
            .iter()
            .map(Shortcut::text)
            .collect::<Vec<_>>()
            .join("  ")
    }

    /// Bounds and metrics are physical pixels. Keep complete key names
    /// and give the title priority when the window is unusually narrow.
    pub(super) fn lines(
        &self,
        available: u32,
        size: u8,
        scale: u8,
    ) -> Result<(Line, Option<Line>)> {
        let mut title = self.title();
        let mut label = line(&title, size, scale)?;
        let mut room = available;
        let mut legend = None;
        if !self.shortcuts.is_empty() {
            let gap = GAP * u32::from(scale);
            let reserved = label.width().min(72 * u32::from(scale));
            let mut keys = self.legend();
            loop {
                let part = line(&keys, size, scale)?;
                if part.width() + gap + reserved <= available {
                    room -= part.width() + gap;
                    legend = Some(part);
                    break;
                }
                let Some(end) = keys.rfind("  ") else { break };
                keys.truncate(end);
                keys.push('…');
            }
        }
        if label.width() > room {
            let suffix = if self.submenu { "...  >" } else { "..." };
            title.truncate(label.prefix(room.saturating_sub(line(suffix, size, scale)?.width())));
            title.push_str(suffix);
            label = line(&title, size, scale)?;
        }
        Ok((label, legend))
    }
}
