//! What the app hears of the marks in its texts, see [`View::on_mark`].
//!
//! The pointer and the focus can each be on a mark, and the app hears of one. So both only say where they are,
//! and [`Scene::touch`] compares that with what the app has heard last. It is called after all that can move
//! one of them: also a new window, as a text can go or move while the pointer stays.
use super::*;
use sumi_ui::TextMark;

/// A mark that the app takes for touched. The handler is kept, as the text can be gone when that ends.
pub(crate) struct Touched {
    text: Id,
    mark: TextMark,
    handler: Rc<dyn Fn(u16, Touch)>,
}
impl Scene {
    /// Tell the app which mark the pointer or the focus is on now, if that is another one than before.
    /// Returns whether it was told.
    pub(crate) fn touch(&mut self) -> bool {
        let on = self.on_mark();
        let handler = |id: &Id| self.controls.views.get(id)?.mark_handler.clone();
        let now = on.and_then(|(text, mark)| {
            Some(Touched {
                handler: handler(&text)?,
                text,
                mark,
            })
        });
        let same = match (&now, &self.touched) {
            (Some(now), Some(old)) => now.text == old.text && now.mark == old.mark,
            (None, None) => true,
            _ => false,
        };
        let old = std::mem::replace(&mut self.touched, now);
        if same {
            return false;
        }
        if let Some(old) = old {
            (old.handler)(old.mark.number, Touch::Out)
        }
        if let Some(now) = &self.touched {
            (now.handler)(now.mark.number, Touch::Over)
        }
        true
    }
    fn on_mark(&self) -> Option<(Id, TextMark)> {
        if self.closed {
            return None;
        }
        // What an open menu covers cannot be seen.
        let pointer = self.pointer.filter(|_| self.popup.is_none());
        let under = pointer.and_then(|(x, y)| self.tree.mark_under(x, y));
        under.or_else(|| Some((self.focused()?, self.tree.focused_mark()?.clone())))
    }
    /// A mark was clicked or pressed with a key.
    pub(crate) fn press_mark(&mut self, id: Id, mark: &TextMark) {
        if !self.tree.has_text_mark(id, mark) {
            return;
        }
        let handler = self.controls.views.get(&id);
        if let Some(handler) = handler.and_then(|v| v.mark_handler.clone()) {
            handler(mark.number, Touch::Press)
        }
    }
    /// A key for the mark that has the focus. Returns whether it presses that.
    pub(crate) fn mark_key(&mut self, code: u16, modifiers: u16, repeat: bool) -> bool {
        if modifiers != 0 || !matches!(code, keys::RETURN | keys::SPACE) {
            return false;
        }
        let Some((id, mark)) = self.focused().zip(self.tree.focused_mark().cloned()) else {
            return false;
        };
        if !repeat {
            self.press_mark(id, &mark)
        }
        true
    }
}
