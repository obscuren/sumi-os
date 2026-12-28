//! What a press is for. Input comes in batches, and a key or a click in one can change the window
//! before the next picture. **Fast input gives the same result as slow input.** So each input works
//! on the window as the input before it left it, and handlers, commands and menus are always those of
//! that window.
//!
//! A person presses what the last picture shows. So what is at the point of each press is looked up
//! before the first input of a batch, and the press then works on the same element in the window of
//! now. If that is not there any more, nothing happens. Keys have no point. They are for what has
//! the focus now.
//!
//! A batch can also have to wait, for a text from the clipboard. Then it is as if it had come in
//! one batch with the keys that asked for the text: [`Look`] is made when it comes.
use super::{state::same, *};
use std::time::Duration;
pub(crate) use sumi_ui::table::Spot as InTable;

/// What tells an element from another one that has its id later.
#[derive(Clone)]
pub(crate) struct Element {
    pub id: Id,
    /// Only without a key. Then the id is just a place among others, where something else can be by
    /// now.
    pub label: Option<String>,
    command: Option<Command>,
    /// Where the app keeps whether a box is ticked, which choice or tab is the one, the selection of a
    /// list or table, how a table is sorted and how a split is divided. A field with another text
    /// gets another id. Keep the states alive so a new one cannot take a former one's address
    /// and pass for the same.
    ticked: Option<Binding<bool>>,
    choice: Option<Binding<Id>>,
    selected: Option<Binding<Vec<Id>>>,
    picked: Option<Binding<Picked>>,
    by: Option<Binding<Option<Sort>>>,
    share: Option<Binding<u16>>,
}
impl Element {
    fn new(id: Id, v: &View) -> Self {
        Self {
            id,
            label: v.key.is_none().then(|| v.label.clone()),
            command: v.toolbar.clone(),
            ticked: v.ticked.clone(),
            choice: v.choice.clone(),
            selected: v.selected.clone(),
            picked: v.picked().cloned(),
            by: v.table.as_ref().and_then(|table| table.by.clone()),
            share: v.share.clone(),
        }
    }
    /// The same one, whatever its name is now. What the app does in answer to an input can change
    /// the name, as of a drawing that says what is selected.
    pub fn unnamed(self) -> Self {
        Self {
            label: None,
            ..self
        }
    }
    fn is(&self, v: &View) -> bool {
        self.label.as_ref().is_none_or(|label| *label == v.label)
            && self.command == v.toolbar
            && same(&self.ticked, &v.ticked)
            && same(&self.choice, &v.choice)
            && same(&self.selected, &v.selected)
            && same(&self.picked, &v.picked().cloned())
            && same(
                &self.by,
                &v.table.as_ref().and_then(|table| table.by.clone()),
            )
            && same(&self.share, &v.share)
    }
}
/// What a person saw at the point where a mouse button went down or up.
pub(crate) struct Seen {
    pub at: (i32, i32),
    /// A warning covered this point when the press arrived.
    #[cfg(any(test, target_os = "sumi"))]
    pub strip: bool,
    dialog: Option<Id>,
    pub menu: Option<menu::Spot>,
    menu_owners: Vec<Element>,
    pub on: Option<Element>,
    /// Where the point is in that element.
    pub within: (i32, i32),
    /// In a list, the row there. In a table the row is part of `spot`.
    row: Option<Id>,
    /// In a table, the row or the column there.
    pub spot: Option<InTable>,
    /// In a paragraph, the letter there.
    pub letter: Option<sumi_ui::Letter>,
    /// In a paragraph, the mark there.
    pub mark: Option<sumi_ui::TextMark>,
    /// Where the button, the choice or the name of a column is that the point is on.
    place: Option<Rect>,
    /// Whose scroll bar or divider is there. A press is for that, then.
    pub bar: Option<Element>,
}
impl Seen {
    /// Something of Kami's own was there, over whatever the window has at that point.
    #[cfg(any(test, target_os = "sumi"))]
    pub fn nothing(at: (i32, i32)) -> Self {
        Self {
            at,
            strip: true,
            dialog: None,
            row: None,
            menu: None,
            menu_owners: Vec::new(),
            on: None,
            within: (0, 0),
            spot: None,
            letter: None,
            mark: None,
            place: None,
            bar: None,
        }
    }
    pub fn overlays_are_current(&self, scene: &Scene) -> bool {
        self.dialog == scene.controls.dialog
            && self.menu == scene.spot(self.at.0, self.at.1)
            && (self.menu.is_none()
                || !self.menu_owners.is_empty()
                    && self.menu_owners.iter().all(|owner| scene.there(owner)))
    }
    /// Two presses from one batch saw the same picture. Check the particular
    /// target again before giving the second press to its enclosing element.
    /// row_at uses that picture and checks that the key still exists.
    fn part_is_current(&self, scene: &Scene, id: Id) -> bool {
        let row = || scene.tree.row_at(id, self.at.0, self.at.1);
        if self.row.is_some() && self.row != row() {
            return false;
        }
        match self.spot {
            Some(InTable::Row(key)) => row() == Some(key),
            Some(InTable::Column(key)) => scene.tree.name_place(id, key).is_some(),
            None => self
                .mark
                .as_ref()
                .is_none_or(|mark| scene.tree.has_text_mark(id, mark)),
        }
    }
    pub fn is_on(&self, element: &Element) -> bool {
        self.on.as_ref().is_some_and(|on| on.id == element.id)
    }
    /// Either release of a double click must stay on the pressed row.
    /// A stationary pointer can see another row move underneath it.
    pub(crate) fn released_on_row(&self, held: &Down) -> bool {
        self.at == held.at || self.spot == held.spot
    }
    /// Put the caret at this point of a field. The field can be elsewhere by now.
    pub fn caret(&self, tree: &mut Tree, id: Id, keep: bool, env: &Environment) -> Result<()> {
        if let Some((now, _)) = tree.local_point(id, self.at.0, self.at.1) {
            let x = self.at.0.saturating_sub(now).saturating_add(self.within.0);
            tree.place_caret(id, x, keep, env)?
        }
        Ok(())
    }
}
/// The first press of a possible pair. Keep the identity from before the batch, not a
/// coordinate to look up after the first click has changed the window.
pub(crate) struct First {
    at: (i32, i32),
    time: u64,
    secondary: bool,
    released: bool,
    /// Motion cancels a row open or word selection, but a button can still act.
    pub(crate) dragged: bool,
    cross: bool,
    dialog: Option<Id>,
    popup: bool,
    menu: Option<menu::Spot>,
    menu_owners: Vec<Element>,
    bar: bool,
    on: Option<Element>,
    row: Option<Id>,
    spot: Option<InTable>,
    mark: Option<sumi_ui::TextMark>,
}
impl First {
    /// Called only after the release still matches the press, including
    /// the element's bindings. A row can move away, but it must still exist.
    pub(crate) fn released(&mut self, held: &Down, seen: &Seen, tree: &Tree) {
        self.released = !self.secondary
            && seen.is_on(&held.on)
            && held.spot == self.spot
            && seen.released_on_row(held)
            && match held.spot {
                Some(InTable::Row(row)) => tree.has_row(held.on.id, row),
                _ => true,
            };
    }
    /// A new document can reuse every key, and a new menu can cover the
    /// same place. Keep the time and place but forget the old target.
    pub(crate) fn forget(&mut self) {
        self.on = None;
        self.menu = None;
        self.menu_owners.clear()
    }
}
pub(crate) enum Click {
    Single,
    Double,
    Ignore,
}

impl Scene {
    /// Count presses by the desktop's clock, even when input has had to wait. After a
    /// pair, also one whose second press is ignored, the next press starts a new pair.
    pub(crate) fn count_click(
        &mut self,
        seen: &Seen,
        secondary: bool,
        down: bool,
        mods: u16,
        time: Option<u64>,
    ) -> Click {
        if !down {
            return Click::Single;
        }
        let last = self.first.take();
        let Some(time) = time else {
            return Click::Single;
        };
        // Only a primary press grabs a divider. Its reach can overlap a child
        // whose context menu is the target of the secondary button.
        let bar = seen.bar.as_ref().filter(|_| !secondary);
        // A popup owns outside presses too, even a press left out after
        // a lost paste. Never remember the control behind it as the target.
        // Escape earlier in this batch can already have closed the popup.
        // Outside its rows, that press reaches the original control.
        let popup = self.popup.is_some();
        let on = bar
            .or(seen.on.as_ref())
            .filter(|_| !popup && seen.menu.is_none());
        if let Some(first) = last
            && first.secondary == secondary
            && first.at.0.abs_diff(seen.at.0) <= 4
            && first.at.1.abs_diff(seen.at.1) <= 4
            && let Some(since) = time.checked_sub(first.time)
        {
            // Keep the older, longer protection against taking the next label too.
            if first.cross && since <= 500_000_000 {
                return Click::Ignore;
            }
            if mods == 0 && since <= DOUBLE_CLICK_NS {
                let target = if first.menu.is_some() {
                    // The view behind a popup need not be the one that opened it.
                    !first.menu_owners.is_empty()
                        && first.menu_owners.iter().all(|owner| self.there(owner))
                        && seen.overlays_are_current(self)
                } else {
                    first.bar == bar.is_some()
                        && first.on.as_ref().zip(on).is_some_and(|(a, b)| {
                            if a.id != b.id || !self.there(a) || !self.there(b) {
                                return false;
                            }
                            // A primary grab is for the divider itself. A
                            // neighbouring list row can change within its reach.
                            if first.bar {
                                return self.tree.bar_at(seen.at.0, seen.at.1) == Some(b.id);
                            }
                            first.row == seen.row
                                && first.spot == seen.spot
                                && first.mark == seen.mark
                                && seen.part_is_current(self, b.id)
                        })
                };
                let same = target
                    && first.dialog == seen.dialog
                    && first.dialog == self.controls.dialog
                    && first.popup == popup
                    && first.menu == seen.menu;
                return match (same, first.released && !first.dragged) {
                    (false, _) => Click::Ignore,
                    (true, false) => Click::Single,
                    (true, true) => Click::Double,
                };
            }
        }
        let cross = !secondary
            && on.is_some_and(|on| {
                self.controls
                    .views
                    .get(&on.id)
                    .is_some_and(|v| v.kind == Kind::Remove)
            });
        if mods == 0 || cross {
            self.first = Some(Box::new(First {
                at: seen.at,
                time,
                secondary,
                released: false,
                dragged: false,
                cross,
                dialog: seen.dialog,
                popup,
                menu: seen.menu.clone(),
                menu_owners: seen.menu_owners.clone(),
                bar: bar.is_some(),
                on: on.cloned(),
                row: seen.row,
                spot: seen.spot,
                mark: seen.mark.clone(),
            }))
        }
        Click::Single
    }
}
/// What a person saw when a batch of input came. The window can be another one when it is its turn.
#[cfg_attr(not(any(test, target_os = "sumi")), allow(dead_code))]
pub(crate) struct Look {
    /// For each press and release of a mouse button.
    pub seen: Vec<Option<Seen>>,
    pub rows: sumi_ui::OnScreen,
    /// If the batch has to wait: the last element that there was. A dialog with a higher number has
    /// opened since. Nobody has seen it when they pressed, so nothing here is an answer to it.
    pub last: Option<Id>,
    /// The window asks the desktop for pastes, by the proof of the last press in the batch. So a paste
    /// before that one gets no text. In the other windows of an app no paste does.
    pub pastes: bool,
}
/// What a mouse button went down on, until it goes up.
///
/// The tree has a `Press` with a place and an on or off too, for how it looks and for whoever uses it
/// without Kami. But the tree knows no commands, menus, columns or states of the app, and a `Press` is
/// over as soon as the person moves the focus, as by Tab. This one goes on then, and the release finds
/// nothing in the tree to press.
pub(crate) struct Down {
    pub on: Element,
    pub at: (i32, i32),
    /// In a list, the row there.
    pub row: Option<Id>,
    /// In a table, the row or the column that the person saw there.
    pub spot: Option<InTable>,
    /// In a text, the mark that the person saw there.
    pub mark: Option<sumi_ui::TextMark>,
    /// Of a button, a choice or the name of a column, where the person saw it. A click on these acts at
    /// the release, also if the window has changed since, see [`Scene::holds`]. The others go by rules
    /// of their own.
    pub place: Option<Rect>,
    /// The row is selected with others. They stay until the button goes up, as all of them could be
    /// dragged. If the pointer moves away first, they stay altogether.
    pub one: bool,
    /// This is the second press on a row. A drag calls off the open.
    pub open: bool,
    /// What had the focus. A command is for that.
    pub responder: Option<Id>,
    /// Whether it was on at the press, see [`Scene::is_on`].
    on_then: Option<bool>,
    /// The version of it that the person saw at the press, see [`View::only_as_shown`].
    saw: Option<u64>,
    /// Whether the person saw what has to be in view, and for long enough, see
    /// [`View::only_with_in_view`] and [`View::only_after_seeing`].
    saw_all: bool,
}
impl Scene {
    /// Whether a press on this element counts for what it is by now, if the person `saw` this version
    /// of it. One without a version always counts.
    pub(crate) fn as_shown(&self, id: Id, saw: Option<u64>) -> bool {
        let now = self.tree.version(id);
        now.is_none() || now == saw
    }
    /// After Tab or a press of the mouse button. The person goes by the picture. If that did not show
    /// what has the focus by now as it is, they wanted to get to something else.
    pub(crate) fn focus_unseen(&self, from: Option<Id>) {
        if self
            .focused()
            .is_some_and(|id| !self.as_shown(id, self.tree.saw(id)))
        {
            self.focus_unasked(Unasked {
                from,
                clicked: false,
            });
        }
    }
    /// The same for a key that comes now.
    pub(crate) fn key_as_shown(&self) -> bool {
        self.focused().is_none_or(|id| self.element_as_shown(id))
    }
    pub(crate) fn element_as_shown(&self, id: Id) -> bool {
        self.as_shown(id, self.tree.saw(id)) && self.saw_all(id) && self.saw_long(id)
    }
    /// A picture is on the screen `at` this time, or for `None` nobody knows whether it is.
    pub(crate) fn seen_at(&mut self, at: Option<u64>) {
        let old = std::mem::take(&mut self.since);
        let ids = self
            .controls
            .views
            .iter()
            .filter(|(_, v)| v.version.is_some());
        let since = ids.filter_map(|(id, _)| {
            // Nobody has read what is cut off.
            let version = self.tree.saw(*id).filter(|_| self.tree.saw_whole(*id))?;
            let before = old.get(id).filter(|its| its.0 == version);
            Some((*id, (version, before.map(|its| its.1).or(at)?)))
        });
        self.since = since.collect()
    }
    /// Whether what this element waits for was on the screen long enough when the input came that is
    /// handled now.
    fn saw_long(&self, id: Id) -> bool {
        let views = &self.controls.views;
        let Some(after) = views.get(&id).map(|v| &v.after) else {
            return true;
        };
        let now = self.pressed.or(self.time);
        let long = |id: &Id, time: Duration| {
            let Some(now) = now else {
                return false;
            };
            let its = self
                .tree
                .version(*id)
                .filter(|its| self.tree.saw(*id) == Some(*its));
            self.since.get(id).is_some_and(|(version, since)| {
                let seen = now.checked_sub(*since);
                its == Some(*version) && seen.is_some_and(|its| u128::from(its) >= time.as_nanos())
            })
        };
        after.iter().all(|(key, time)| {
            let mut its = views.iter().filter(|(_, v)| v.key == Some(*key)).peekable();
            its.peek().is_some() && its.all(|(id, _)| long(id, *time))
        })
    }
    /// Whether the person sees all that has to be in view for a press on this element. If two have
    /// the same key, both have to be.
    fn saw_all(&self, id: Id) -> bool {
        let views = &self.controls.views;
        let Some(with) = views.get(&id).map(|v| &v.with) else {
            return true;
        };
        with.iter().all(|key| {
            let mut its = views.iter().filter(|(_, v)| v.key == Some(*key)).peekable();
            its.peek().is_some() && its.all(|(id, _)| self.tree.saw_whole(*id))
        })
    }
    pub(crate) fn look(&self, x: i32, y: i32) -> Seen {
        let element = |id| self.element(id);
        let on = self.tree.hit(x, y);
        let menu = self.spot(x, y);
        Seen {
            at: (x, y),
            #[cfg(any(test, target_os = "sumi"))]
            strip: false,
            dialog: self.controls.dialog,
            row: on
                .filter(|id| {
                    self.controls
                        .views
                        .get(id)
                        .is_some_and(|v| v.selected.is_some())
                })
                .and_then(|id| self.tree.row_at(id, x, y)),
            menu_owners: menu.as_ref().map(|m| m.owners(self)).unwrap_or_default(),
            menu,
            place: on.and_then(|id| self.click_place(id, x, y)),
            within: on
                .and_then(|id| self.tree.local_point(id, x, y))
                .unwrap_or_default(),
            spot: on.and_then(|id| self.tree.table_at(id, x, y)),
            letter: on.and_then(|id| self.tree.text_at(id, x, y)),
            mark: on.and_then(|id| self.tree.mark_at(id, x, y)),
            on: on.and_then(element),
            bar: self.tree.bar_at(x, y).and_then(element),
        }
    }
    pub(crate) fn element(&self, id: Id) -> Option<Element> {
        Some(Element::new(id, self.controls.views.get(&id)?))
    }
    /// Whether an element is still there, and not behind a dialog that has opened since.
    pub(crate) fn there(&self, element: &Element) -> bool {
        let v = self.controls.views.get(&element.id);
        v.is_some_and(|v| element.is(v)) && self.tree.active(element.id)
    }
    fn click_place(&self, id: Id, x: i32, y: i32) -> Option<Rect> {
        let v = self.controls.views.get(&id)?;
        match (v.kind, self.tree.table_at(id, x, y)) {
            (Kind::Button | Kind::Checkbox | Kind::Radio | Kind::Chip | Kind::Remove, _) => {
                self.tree.bounds(id)
            }
            (_, Some(InTable::Column(column))) => self.tree.name_place(id, column),
            _ => None,
        }
    }
    /// Whether the mouse button goes up where a click needs that, see [`Tree::ends_click`].
    pub(crate) fn ends(&self, held: &Down, seen: &Seen) -> bool {
        let Some(place) = held.place else {
            return seen.is_on(&held.on);
        };
        let (id, (x, y)) = (held.on.id, seen.at);
        let on = seen.on.as_ref().map(|on| on.id);
        if let Some(InTable::Column(column)) = held.spot {
            // The name of another column is another thing to press. And this one can be out of view
            // while a row of its table is not.
            let on_name = on == Some(id) && seen.spot == held.spot;
            let in_view = self.tree.name_place(id, column).is_some();
            return on_name || in_view && self.tree.ends_click(id, None, place, x, y);
        }
        self.tree.ends_click(id, on, place, x, y)
    }
    /// What a click on this turns over, if it does that: whether a box or a button is on, or whether
    /// the rows go down by this column. A button with a menu only opens that.
    fn is_on(&self, id: Id, spot: Option<InTable>) -> Option<bool> {
        let v = self.controls.views.get(&id)?;
        match spot {
            Some(InTable::Column(column)) => {
                let by = v.table.as_ref()?.sort?;
                (by.column == column).then_some(by.down)
            }
            _ if v.bar => None,
            _ => self.tree.is_on(id),
        }
    }
    /// Whether the release can still do what the person meant with the press.
    pub(crate) fn holds(&self, held: &Down) -> bool {
        let id = held.on.id;
        if !self.there(&held.on) {
            return false;
        }
        let v = &self.controls.views[&id];
        if (v.bar || v.toolbar.is_some()) && held.responder != self.focused() {
            return false;
        }
        let sorts = match held.spot {
            Some(InTable::Column(column)) => self.tree.sorts(id, column),
            _ => true,
        };
        // If somebody else has turned it over, a click would undo that.
        held.place.is_none()
            || sorts && held.on_then == self.is_on(id, held.spot) && self.pressed_as_shown(held)
    }
    /// Whether the person saw at the press what this stands for now, and all that has to be in view for it.
    pub(crate) fn pressed_as_shown(&self, held: &Down) -> bool {
        let id = held.on.id;
        self.as_shown(id, held.saw) && held.saw_all && self.saw_all(id)
    }
    /// A change can cancel a click on a mark while the drag that selects text continues.
    fn keep_mark(&self, held: &mut Down) {
        if let Some(mark) = &held.mark
            && (!self.there(&held.on)
                || !self.pressed_as_shown(held)
                || !self.tree.has_text_mark(held.on.id, mark))
        {
            held.mark = None
        }
    }
    /// After the window was made anew: end a click that can not act any more. What was pressed then
    /// does not look so, and the release is for nothing, also if the same is there again by then.
    pub(crate) fn end_lost_click(&mut self) {
        if let Some(mut held) = self.held.take() {
            if held.place.is_some() && !self.holds(&held) {
                self.tree.unpress()
            } else {
                self.keep_mark(&mut held);
                self.held = Some(held)
            }
        }
    }
    pub(crate) fn hold(&self, on: &Option<Element>, seen: &Seen) -> Option<Down> {
        let (on, (x, y)) = (on.clone()?, seen.at);
        let row = self.tree.row_at(on.id, x, y);
        // What is gone at the press can be there again at the release.
        let still = |spot: &InTable| match *spot {
            InTable::Column(key) => self.tree.sorts(on.id, key),
            InTable::Row(key) => row == Some(key),
        };
        let spot = seen.spot.filter(still);
        let mut held = Down {
            on_then: self.is_on(on.id, spot),
            saw: self.tree.saw(on.id),
            saw_all: self.saw_all(on.id) && self.saw_long(on.id),
            row,
            spot,
            mark: seen.mark.clone(),
            place: seen.place,
            one: false,
            open: false,
            on,
            at: seen.at,
            responder: self.focused(),
        };
        self.keep_mark(&mut held);
        Some(held)
    }
}
