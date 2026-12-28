//! What is in a window, as the result of a look.
//!
//! Tables, what is selected in them and the commands have a form of their own here, which was tried with a
//! real model. All else is what `sumi_exchange::semantics` writes. Every text of the app is in quotes and on
//! one line, so none can look like a line of ours.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sumi_exchange::semantics::{
    self, Item, Node, Role, Snapshot, Spot, Subject, Thing, Worth, quoted, state,
};
use sumi_exchange::wire::ReadError;
use sumi_proto::llm::seen;

use crate::context::{BEGIN, END, short};
use crate::looking::{CUT, RESULT, cut};
use crate::names::Binding;
use crate::{AppSkill, Code, Names, Outcome, Skills, Target};

/// So many rows of a table are told.
const ROWS: usize = 20;
const PRIVATE: &str = "(private part)";
const COMMANDS: &str = "This app has commands. You cannot use them yet.\n";

/// What is in a window, as the result of [`Request::Look`](crate::Request::Look). Each table gets a name, or
/// keeps the one that it has. `window` is its [`Target::window`]. The names are those of
/// [`Names::begin`].
///
/// It has at most 16 KiB. What is out of sight goes first, then the last lines. A window that was read after
/// the code was drawn can hold it. [`Looking`](crate::Looking) takes it out of the result.
///
/// ```
/// use sumi_ai::{Code, Names, look};
/// use sumi_exchange::semantics::{Node, Role, Snapshot, Surface};
///
/// let mut window = Snapshot::new(Surface { session: 1, generation: 1, window: 1 }, 1);
/// window.nodes = vec![Node { label: "Save".into(), ..Node::new(1, None, Role::Button) }];
/// let code = Code::kept("K7QD").unwrap();
/// // In a program these three bytes are random.
/// let mut names = Names::begin(&["What is in it?"], &mut || [7, 8, 9]).unwrap();
/// assert_eq!(
///     look("Edit", "notes.txt", 0, &window, &mut names, &code),
///     "From outside K7QD:\nwindow \"notes.txt\" of app \"Edit\"\nselected: nothing\n\
///      button \"Save\", out of sight\nEnd of this part K7QD."
/// );
/// ```
#[must_use]
pub fn look(
    app: &str,
    title: &str,
    window: usize,
    what: &Snapshot,
    names: &mut Names,
    code: &Code,
) -> String {
    look_with_skills(app, title, window, what, names, code, &[])
}

/// A [look] with quoted app recipe names and summaries for this window.
/// Generate unique IDs per question, counting them with the trusted
/// catalogue towards [Skills::MAX]. Check [AppSkill::was_listed] on the
/// final result before accepting a request for an ID.
#[must_use]
pub fn look_with_skills(
    app: &str,
    title: &str,
    window: usize,
    what: &Snapshot,
    names: &mut Names,
    code: &Code,
    entries: &[(&str, &AppSkill)],
) -> String {
    names.direct().look(app, title, window, what, code, entries)
}

impl Names {
    /// Remember ambiguous row keys from a refresh without a tool result,
    /// for instance after a refused search. Use the same window and
    /// snapshot as [crate::Tables::seen]. [crate::ResultNames::look],
    /// [crate::ResultNames::look_with_rows] and [crate::ResultNames::look_with_targets]
    /// do this for the windows they describe.
    pub fn observe_rows(&mut self, window: usize, what: &Snapshot) {
        self.direct().row_items(window, what);
    }

    /// What [crate::Listed] may say of the selection. Call before dropping
    /// the description, while it still has the headers and all the keys.
    /// This also [observes](Self::observe_rows) the original description.
    /// An invalid window gives no information about its selection.
    #[must_use]
    pub fn selection_for_list(&mut self, window: usize, what: &Snapshot) -> Option<Subject> {
        what.check().ok()?;
        self.observe_rows(window, what);
        let mut selected = what.subject.clone();
        if what.nodes.iter().any(private_header) {
            mask_selection(what, &tables(what), &mut selected, true);
        }
        Some(selected)
    }
}

impl crate::ResultNames<'_> {
    /// Like [crate::look_with_skills], but reserve names until the model is sent the
    /// result of this call. Use an empty slice when no app recipes are offered.
    #[must_use]
    pub fn look(
        mut self,
        app: &str,
        title: &str,
        window: usize,
        what: &Snapshot,
        code: &Code,
        entries: &[(&str, &AppSkill)],
    ) -> String {
        // A description can reveal a conflict with an earlier search
        // even when this particular call only names the tables.
        self.row_items(window, what);
        Look {
            window,
            names: self,
            items: None,
            controls: false,
        }
        .write(app, title, what, code, entries)
    }

    /// Like [Self::look], also naming simple rows in view or selected
    /// in a table with a public column. A row needs a unique key in that
    /// table and a visible label on its line. The key stays local, and
    /// the name counts only after [Names::sent].
    #[must_use]
    pub fn look_with_rows(
        mut self,
        app: &str,
        title: &str,
        window: usize,
        what: &Snapshot,
        code: &Code,
        entries: &[(&str, &AppSkill)],
    ) -> String {
        // A duplicate out of sight may disappear on the second pass.
        let items = self.row_items(window, what);
        Look {
            window,
            names: self,
            items: Some(items),
            controls: false,
        }
        .write(app, title, what, code, entries)
    }

    /// Like [Self::look_with_rows], also naming the controls, list items
    /// and other things for which [semantics::named_text] gives a spot.
    /// A name tells where to ask for a mark. A live window can still
    /// refuse it, for instance if the control is no longer there.
    #[must_use]
    pub fn look_with_targets(
        mut self,
        app: &str,
        title: &str,
        window: usize,
        what: &Snapshot,
        code: &Code,
        entries: &[(&str, &AppSkill)],
    ) -> String {
        let items = self.row_items(window, what);
        Look {
            window,
            names: self,
            items: Some(items),
            controls: true,
        }
        .write(app, title, what, code, entries)
    }

    fn row_items(&mut self, window: usize, what: &Snapshot) -> BTreeSet<Spot> {
        if !self.can_give() || what.check().is_err() {
            return BTreeSet::new();
        }
        // A selection can still tell us a key is ambiguous when the
        // window description no longer has room for its table.
        let (items, conflicts) = Spot::items_with_conflicts(what);
        for spot in conflicts {
            self.exclude(window, spot);
        }
        for (node, table) in tables(what) {
            for key in table.excluded_keys(what, &items) {
                self.exclude(
                    window,
                    Spot {
                        node,
                        key: Some(key),
                    },
                );
            }
        }
        items
    }
}

struct Look<'a> {
    window: usize,
    names: crate::ResultNames<'a>,
    items: Option<BTreeSet<Spot>>,
    controls: bool,
}

impl Look<'_> {
    fn write(
        mut self,
        app: &str,
        title: &str,
        what: &Snapshot,
        code: &Code,
        entries: &[(&str, &AppSkill)],
    ) -> String {
        let (app, title) = (short(app).0, short(title).0);
        let begin = code.write(BEGIN);
        let end = code.write(END);
        let end = end.trim_end();
        let room = RESULT - begin.len() - end.len();
        let masked = mask_private_columns(what, self.items.as_mut(), self.names.is_call());
        let what = masked.as_ref().unwrap_or(what);
        let mut body = inside(&app, &title, what, &mut self);
        if body.len() > room && what.check().is_ok() {
            self.names.restart();
            body = inside(&app, &title, &in_view(what), &mut self);
        }
        // Fit the window first and reserve the line that says the recipe
        // list was cut. Looking can still shorten the whole result to fit
        // the remaining budget for the question.
        if !entries.is_empty()
            && entries.len() <= Skills::MAX
            && body.len() + CUT.len() < room
            && what.check().is_ok()
        {
            for (alias, skill) in entries {
                if let Some(line) = skill.listing(alias, code) {
                    body.push_str(&line);
                    if body.len() > room {
                        break;
                    }
                }
            }
        }
        let full = [&begin, &body, end].concat();
        let result = cut(&full, RESULT);
        self.names.finish(begin.len(), &full, &result, code);
        result
    }

    fn end_row(
        &mut self,
        out: &mut String,
        at: usize,
        table: &Table<'_>,
        key: Option<u64>,
        labels: &[&str],
    ) {
        let spot = Spot {
            node: table.node.id,
            key,
        };
        if self
            .items
            .as_ref()
            .is_some_and(|items| items.contains(&spot))
            && self.names.allows(self.window, spot)
            && labels.iter().any(|label| crate::names::has_words(label))
        {
            let target = Target {
                window: self.window,
                spot,
            };
            let (name, binding) = self.names.reserve(target, labels);
            self.names.record(at, binding);
            out.extend([" ", &name]);
        }
        out.push('\n');
    }
}

/// Why there is nothing to tell of a window, as the outcome of a look. None of it is the model's mistake: it
/// asked for a window that it was told of.
#[must_use]
pub fn why(error: ReadError) -> Outcome {
    let silent = |says: &str| Outcome::Silent(says.into());
    let says = match error {
        ReadError::NoAnswer => {
            return silent(
                "Sumi: The app did not answer in time. You may try the same call once more. Do not look into \
                 other windows for it. If it cannot be read, tell the user that.",
            );
        }
        ReadError::Busy => {
            return silent(
                "Sumi: Another window is being read, or too many were read in the last seconds. You may try the \
                 same call once more. If it cannot be read, tell the user that.",
            );
        }
        ReadError::NotNow => {
            return silent(
                "Sumi: This window cannot be read just now. You may try the same call once more. If it cannot be \
                 read, tell the user that.",
            );
        }
        // An app writes a new description each time, so a later one can be right.
        ReadError::Bad => {
            return silent(
                "Sumi: What the app said about its window makes no sense. Tell the user that.",
            );
        }
        ReadError::Gone => {
            "Sumi: That window has been closed, so it cannot be read. Tell the user that. Do not look into other \
             windows for it."
        }
        ReadError::NotDescribed => "Sumi: This app does not tell what is in its window.",
        ReadError::Denied => "Sumi: Windows may not be read.",
    };
    Outcome::Good(says.into())
}

// A selected item can occur twice with different words. Keep both
// occurrences in the order named_text asks for them.
#[derive(Default)]
struct Controls(VecDeque<(String, Binding)>);

impl Controls {
    fn name(&mut self, look: &mut Look<'_>, spot: Spot, labels: &[&str]) -> String {
        if !look.controls || !look.names.can_give() || !look.names.allows(look.window, spot) {
            return String::new();
        }
        if spot.key.is_some()
            && !look
                .items
                .as_ref()
                .is_some_and(|items| items.contains(&spot))
        {
            return String::new();
        }
        let target = Target {
            window: look.window,
            spot,
        };
        let (name, binding) = look.names.reserve(target, labels);
        self.0.push_back((name.clone(), binding));
        name
    }

    fn write(&mut self, out: &mut String, line: &str, look: &mut Look<'_>) {
        // Only the writer's last word outside the quotes can be a name.
        if let Some((_, last)) = line.rsplit_once(' ')
            && let Some((_, binding)) = self.0.pop_front_if(|(name, _)| name == last)
        {
            look.names.record(out.len(), binding);
        }
        out.extend([line, "\n"]);
    }
}

fn inside(app: &str, title: &str, what: &Snapshot, look: &mut Look<'_>) -> String {
    if what.check().is_err() {
        return semantics::text(app, title, what).to_string();
    }
    // Without names nothing would tell where a table stands, so its rows stay as they are.
    let tables = match look.names.can_give() {
        true => tables(what),
        false => BTreeMap::new(),
    };
    let mut rest = what.clone();
    let has_commands = !rest.commands.is_empty() || rest.more_commands > 0;
    rest.commands.clear();
    rest.more_commands = 0;
    let parts = tables
        .values()
        .flat_map(|t| t.columns.iter().chain(&t.rows));
    let parts: BTreeSet<_> = parts.map(|n| n.id).collect();
    let picked = match &what.subject {
        Subject::Items { node, total, items } if tables.contains_key(node) => {
            rest.subject = Subject::Nothing;
            Some(Picked {
                table: *node,
                total: *total,
                items,
            })
        }
        _ => None,
    };
    let mut plain_head = None;
    if let Subject::Items { node, .. } | Subject::Text { node, .. } = &mut rest.subject
        && parts.contains(node)
    {
        if look.controls {
            // Write the masked selection while its row or header still exists.
            // Moving it to the root would make its keys count against an outer list.
            plain_head = Some(semantics::text(app, title, &rest).head);
            rest.subject = Subject::Nothing;
        } else if let Some(root) = rest.nodes.first() {
            // The older formats use the root's count for this selection.
            *node = root.id;
        }
    }
    rest.nodes.retain(|n| !parts.contains(&n.id));

    // Narrow the original set on each pass. Dropping a child out of
    // sight can make a header or row look simple on the second pass.
    if let Some(items) = &mut look.items {
        keep_simple_rows(items, &tables);
    }

    let mut named = BTreeMap::new();
    let mut controls = Controls::default();
    let text = semantics::named_text(app, title, &rest, &mut |spot, labels| {
        let Some(table) = tables.get(&spot.node) else {
            return controls.name(look, spot, labels);
        };
        // Only the compact table writer may name a table row.
        if spot.key.is_some() {
            return String::new();
        }
        let target = Target {
            window: look.window,
            spot,
        };
        // Our table line omits any cells on the table node itself.
        let n = table.node;
        let thing = n.thing.as_ref().map_or("", |t| t.name.as_str());
        let (name, binding) = look.names.reserve(target, &[&n.label, thing]);
        named.insert(name.clone(), (table, binding));
        name
    });
    let mut out = String::new();
    let head = plain_head.unwrap_or(text.head);
    for line in head.lines().filter(|line| *line != "commands: none") {
        controls.write(&mut out, line, look);
    }
    if let Some(picked) = &picked {
        out.truncate(out.len() - "selected: nothing\n".len());
        // With one table the short words are enough.
        let name = named
            .iter()
            .find(|(_, (table, _))| table.node.id == picked.table);
        let name = name
            .filter(|_| tables.len() > 1)
            .map(|(name, (_, binding))| {
                // The selection says which table, but does not give its labels.
                look.names.record(out.len(), binding.without_labels());
                name.as_str()
            });
        picked.write(&mut out, &tables[&picked.table], name, look);
    }
    if has_commands {
        out.push_str(COMMANDS);
    }
    for line in text.contents.lines().skip(1) {
        // The first level needs no spaces, as nothing stands over it.
        let line = line.strip_prefix("  ").unwrap_or(line);
        let last = line.rsplit(' ').next().unwrap_or_default();
        match named.get(last) {
            Some((table, binding)) => {
                look.names.record(out.len(), binding.clone());
                let spaces = &line[..line.len() - line.trim_start_matches(' ').len()];
                let above = picked.as_ref().filter(|p| p.table == table.node.id);
                table.write(&mut out, spaces, last, above, look);
            }
            None => controls.write(&mut out, line, look),
        }
    }
    out
}

/// A table, with what stands directly in it.
pub(crate) struct Table<'a> {
    pub(crate) node: &'a Node,
    /// In the order of the cells.
    pub(crate) columns: Vec<&'a Node>,
    /// A header with a child or in a group stays outside the compact table.
    has_other_headers: bool,
    /// Includes those outside the compact table.
    has_private_header: bool,
    /// The selection belongs to this table or one of its rows or wrappers.
    has_selection: bool,
    rows: Vec<&'a Node>,
    /// Includes rows in groups and rows with children, but none in another holder.
    row_ids: Vec<u64>,
    /// A selected key can be absent, but it cannot belong to a nested
    /// item or a row with children, even if a simple row claims it too.
    other_keys: Vec<u64>,
    /// There are others in view: those with something in them, those in a part of the table, and private ones.
    has_more_rows: bool,
    /// Of the row in view that has the most.
    cells: usize,
    /// Of the window. In one that is whole the app gives no more columns than these.
    is_cut_short: bool,
}

/// The tables by their numbers. A row that has other things in it stays where it is, and so does a private one.
pub(crate) fn tables(what: &Snapshot) -> BTreeMap<u64, Table<'_>> {
    let parents: BTreeSet<_> = what.nodes.iter().filter_map(|n| n.parent).collect();
    let mut tables = BTreeMap::new();
    // Keep the surrounding table for display, and the nearest owner of
    // item keys. A scroll area or other wrapper does not own keys.
    let mut owners = BTreeMap::new();
    for node in &what.nodes {
        if node.role == Role::Table {
            let table = Table {
                node,
                columns: Vec::new(),
                has_other_headers: false,
                has_private_header: false,
                has_selection: false,
                rows: Vec::new(),
                row_ids: Vec::new(),
                other_keys: Vec::new(),
                has_more_rows: false,
                cells: 0,
                is_cut_short: what.cut_short,
            };
            tables.insert(node.id, table);
        }
        let owner = node.parent.and_then(|parent| owners.get(&parent)).copied();
        let inside = match node.role {
            Role::Table => Some((node.id, node.id)),
            Role::List | Role::Tree | Role::Canvas => owner.map(|(table, _)| (table, node.id)),
            _ => owner,
        };
        if let Some((table, holder)) = inside {
            owners.insert(node.id, (table, holder));
            if matches!(what.subject, Subject::Items { node: id, .. } if id == node.id)
                && let Some(table) = tables.get_mut(&holder)
            {
                table.has_selection = true;
            }
        }
        let Some((id, holder)) = owner else {
            continue;
        };
        let Some(table) = tables.get_mut(&id) else {
            continue;
        };
        let is_direct = node.parent == Some(table.node.id);
        if is_direct && node.bounds.is_some() {
            table.cells = table.cells.max(node.cells.len());
        }
        let is_simple = is_direct && !parents.contains(&node.id);
        if holder == id && matches!(node.role, Role::Row | Role::Item | Role::TreeRow) {
            table.row_ids.push(node.id);
        }
        match node.role {
            Role::Header if holder == id => {
                table.has_private_header |= is_private(node);
                if is_simple {
                    table.columns.push(node);
                } else {
                    table.has_other_headers = true;
                }
            }
            Role::Row if is_simple && !is_private(node) => table.rows.push(node),
            Role::Row | Role::Item | Role::TreeRow => {
                if node.role == Role::Row {
                    table.has_more_rows |= node.bounds.is_some() || is_private(node);
                }
                if holder == id {
                    table.other_keys.extend(node.key);
                }
            }
            _ => {}
        }
    }
    for table in tables.values_mut() {
        semantics::columns_first(&mut table.columns);
    }
    tables
}

pub(crate) fn is_private(n: &Node) -> bool {
    n.states & state::PRIVATE != 0
}

impl Table<'_> {
    /// `above` is what the lines above tell of its selected rows.
    fn write(
        &self,
        out: &mut String,
        spaces: &str,
        name: &str,
        above: Option<&Picked<'_>>,
        look: &mut Look<'_>,
    ) {
        out.extend([spaces, "table ", name]);
        let n = self.node;
        if !n.label.is_empty() {
            out.extend([" ", &said(&n.label)]);
        }
        let mut says = Vec::new();
        let value = n.value.iter().filter(|value| !value.is_empty());
        says.extend(value.map(|value| said(value)));
        says.extend(n.thing.as_ref().map(thing));
        // Before the count: a table that still loads has no rows yet.
        says.extend(states(n));
        says.extend(n.rows.map(|rows| number_of(rows, "row")));
        if !self.columns.is_empty() {
            let columns: Vec<_> = self.columns.iter().map(|n| column(n)).collect();
            says.push(["columns ", &columns.join(", ")].concat());
        }
        if !says.is_empty() {
            out.extend([": ", &says.join(", ")]);
        }
        if !n.description.is_empty() {
            out.extend([". ", &said(&n.description)]);
        }
        let rows: Vec<_> = self.rows.iter().filter(|n| n.bounds.is_some()).collect();
        if self.lacks_columns() {
            out.push_str(". Not all columns are given, so nobody knows which cell is in which");
        }
        out.push_str(match (rows.is_empty(), self.has_more_rows) {
            (false, _) => ". In view:\n",
            (true, false) => ". No row is in view.\n",
            (true, true) => ".\n",
        });
        // The selected ones are told in any case, all in the order of the table.
        let is_selected = |n: &Node| n.states & state::SELECTED != 0;
        let selected = rows.iter().filter(|n| is_selected(n)).count();
        let mut others = ROWS.saturating_sub(selected);
        let mut given = 0;
        for n in &rows {
            if given == ROWS {
                break;
            }
            if !is_selected(n) {
                if others == 0 {
                    continue;
                }
                others -= 1;
            }
            given += 1;
            let name = n.thing.as_ref().map(|thing| thing.name.as_str());
            let (row, labels) = self.row(n.cells.iter(), name.unwrap_or(&n.label));
            let at = out.len();
            out.extend([spaces, "  ", &row]);
            for says in states(n) {
                out.extend([", ", &says]);
            }
            if is_selected(n) && above.is_none_or(|above| !above.tells(n)) {
                out.push_str(", selected");
            }
            look.end_row(out, at, self, n.key, &labels);
        }
        not_given(out, spaces, (rows.len() - given) as u64);
    }

    /// Whether there are more cells than columns. Then a cell can be of another column than the one at its place.
    /// The end of a very long window is cut, and there stand the columns that are out of sight.
    fn lacks_columns(&self) -> bool {
        self.is_cut_short && !self.columns.is_empty() && self.cells > self.columns.len()
    }

    // A snapshot can lose the first header and the last cell at the
    // same time. Equal counts cannot prove that the positions align.
    fn uncertain_columns(&self) -> bool {
        self.is_cut_short || self.has_other_headers
    }

    /// Kami can mark a row only with a public column. If headers are
    /// missing we cannot tell which cells a private header covers.
    pub(crate) fn can_name_rows(&self) -> bool {
        self.columns.iter().any(|n| !is_private(n))
            && !(self.uncertain_columns() && self.has_private_header)
    }

    /// What a later search must still leave unnamed. A filtered page
    /// can omit one of two rows with the same key. Rows outside the
    /// description are still candidates for a name on a live page.
    pub(crate) fn excluded_keys(
        &self,
        what: &Snapshot,
        eligible: &BTreeSet<Spot>,
    ) -> BTreeSet<u64> {
        let node = self.node.id;
        let mut excluded = BTreeSet::from_iter(self.other_keys.iter().copied());
        let known = self.rows.iter().filter_map(|row| row.key);
        excluded.extend(known.filter(|&key| {
            !eligible.contains(&Spot {
                node,
                key: Some(key),
            })
        }));
        if let Subject::Items { items, .. } = &what.subject
            && self.has_selection
        {
            let mut selected = BTreeSet::new();
            for item in items {
                if !selected.insert(item.key) {
                    excluded.insert(item.key);
                }
            }
        }
        excluded
    }

    /// The line and the words it calls the row, leaving out private cells in both.
    fn row<'a>(
        &self,
        cells: impl Iterator<Item = &'a String>,
        name: &'a str,
    ) -> (String, Vec<&'a str>) {
        let is_known = !self.lacks_columns();
        let columns = self.columns.iter().map(|n| is_known && is_private(n));
        let columns = columns.chain(std::iter::repeat(false));
        let mut labels = Vec::new();
        let cell = |(cell, is_private): (&'a String, bool)| match is_private {
            true => PRIVATE.into(),
            false => {
                labels.push(cell.as_str());
                said(cell)
            }
        };
        let cells: Vec<_> = cells.zip(columns).map(cell).collect();
        if cells.is_empty() {
            return (said(name), vec![name]);
        }
        (cells.join(" "), labels)
    }
}

/// The rows of a table that are selected.
struct Picked<'a> {
    /// Its number.
    table: u64,
    total: u64,
    items: &'a [Item],
}

impl Picked<'_> {
    /// One that says nothing counts as not given.
    fn given(&self) -> impl Iterator<Item = &Item> {
        let says = |item: &&Item| item.thing.is_some() || !item.cells.is_empty();
        self.items.iter().filter(says)
    }

    /// Whether these lines leave no doubt that this row is selected.
    fn tells(&self, row: &Node) -> bool {
        self.given().count() as u64 == self.total
            || self.given().any(|item| Some(item.key) == row.key)
    }

    /// `name` is that of the table, if there is more than one.
    fn write(&self, out: &mut String, table: &Table<'_>, name: Option<&str>, look: &mut Look<'_>) {
        out.extend(["selected: ", &number_of(self.total, "row"), " of the table"]);
        if let Some(name) = name {
            out.extend([" ", name]);
        }
        out.push('\n');
        for item in self.given() {
            let at = out.len();
            let (row, labels) = table.item(item);
            out.extend(["  ", &row]);
            look.end_row(out, at, table, Some(item.key), &labels);
        }
        not_given(out, "", self.total - self.given().count() as u64);
    }
}

impl Table<'_> {
    /// A selected row. The app says for itself what is in it, so the short form of the other rows is only for
    /// one with just the columns of the table.
    fn item<'a>(&self, item: &'a Item) -> (String, Vec<&'a str>) {
        let titles = self.columns.iter().map(|n| &n.label);
        if !item.cells.is_empty() && item.cells.iter().map(|(title, _)| title).eq(titles) {
            return self.row(item.cells.iter().map(|(_, cell)| cell), "");
        }
        let mut says: Vec<_> = item.thing.iter().map(thing).collect();
        let cell = |(title, cell): &(String, String)| [&said(title), " ", &said(cell)].concat();
        let cells: Vec<_> = item.cells.iter().map(cell).collect();
        if !cells.is_empty() {
            says.push(["cells ", &cells.join(", ")].concat());
        }
        let names = item.thing.iter().map(|t| t.name.as_str());
        let labels = names.chain(item.cells.iter().map(|(_, value)| value.as_str()));
        (says.join(", "), labels.collect())
    }
}

/// What a thing is, as `sumi_exchange::semantics` writes it.
fn thing(thing: &Thing) -> String {
    let says = [&said(&thing.kind), " ", &said(&thing.name)].concat();
    match thing.media.is_empty() {
        true => says,
        false => [&says, ", type ", &said(&thing.media)].concat(),
    }
}

/// The states of a table or a row in the words of `sumi_exchange::semantics`, but `selected` and the order.
fn states(n: &Node) -> Vec<String> {
    let has = |state| n.states & state != 0;
    let words = [
        (has(state::CHECKED), "on"),
        (has(state::EXPANDED) && !has(state::COLLAPSED), "expanded"),
        (has(state::COLLAPSED) && !has(state::EXPANDED), "collapsed"),
        (has(state::BUSY), "busy"),
        (has(state::REQUIRED), "required"),
        (has(state::READ_ONLY), "read only"),
        (!n.enabled, "disabled"),
        (n.focused, "focused"),
    ];
    let words = words.into_iter().filter(|(applies, _)| *applies);
    let mut says: Vec<_> = words.map(|(_, word)| word.to_owned()).collect();
    if n.more > 0 {
        says.push(number_of(n.more, "byte") + " more");
    }
    says
}

fn column(n: &Node) -> String {
    if is_private(n) {
        return PRIVATE.into();
    }
    let sorted = match n.states & (state::SORTED_UP | state::SORTED_DOWN) {
        state::SORTED_UP => Some("sorted up"),
        state::SORTED_DOWN => Some("sorted down"),
        _ => None,
    };
    said_column(&n.label, n.worth.as_ref(), sorted)
}

/// A column with what its cells are worth, such as `"Total" (amount in EUR)`. `more` stands behind that.
pub(crate) fn said_column(title: &str, worth: Option<&Worth>, more: Option<&str>) -> String {
    let what = match worth {
        None => "text".into(),
        Some(worth) if worth.unit.is_empty() => "number".into(),
        Some(worth) => {
            // Letters of other scripts can look like a space, or like nothing.
            let is_plain = worth.unit.bytes().all(|b| b.is_ascii_alphabetic());
            let unit = if is_plain {
                worth.unit.clone()
            } else {
                said(&worth.unit)
            };
            ["amount in ", &unit].concat()
        }
    };
    let more = more.map(|more| [", ", more].concat()).unwrap_or_default();
    [&said(title), " (", &what, &more, ")"].concat()
}

fn not_given(out: &mut String, spaces: &str, n: u64) {
    if n > 0 {
        out.extend([spaces, "  (", &grouped(n), " more not given)\n"]);
    }
}

fn keep_simple_rows(items: &mut BTreeSet<Spot>, tables: &BTreeMap<u64, Table<'_>>) {
    let mut public = BTreeSet::new();
    for (&node, table) in tables {
        if table.can_name_rows() {
            public.insert(node);
            for &key in &table.other_keys {
                items.remove(&Spot {
                    node,
                    key: Some(key),
                });
            }
        }
    }
    items.retain(|spot| !tables.contains_key(&spot.node) || public.contains(&spot.node));
}

/// A copy only if a custom description includes a private header.
pub(crate) fn for_model(what: &Snapshot) -> Option<Snapshot> {
    mask_private_columns(what, None, true)
}

fn private_header(n: &Node) -> bool {
    n.role == Role::Header && is_private(n)
}

/// Kami omits private columns altogether. An app that sends a private
/// header instead can leave cells in the corresponding positions. Clear
/// those before either pass, while the original headers are still here.
/// A selection can outlive the entire table in the shorter description.
fn mask_private_columns(
    what: &Snapshot,
    items: Option<&mut BTreeSet<Spot>>,
    for_model: bool,
) -> Option<Snapshot> {
    if !what.nodes.iter().any(private_header) || what.check().is_err() {
        return None;
    }
    let tables = tables(what);
    // Retain the original exclusions even if a private header is
    // dropped with an offscreen group in the second pass.
    if let Some(items) = items {
        keep_simple_rows(items, &tables);
    }
    let mut masked = what.clone();
    mask_selection(what, &tables, &mut masked.subject, false);
    let mut rows = BTreeMap::new();
    for table in tables.values().filter(|t| t.has_private_header) {
        // The ordinary description reports unplaced cells when the
        // original snapshot ended partway through its public headers.
        // Model requests withhold uncertain cells too.
        let unplaced = table.lacks_columns()
            && !table.has_other_headers
            && table.columns.iter().any(|n| !is_private(n));
        if for_model || !unplaced {
            for id in &table.row_ids {
                rows.insert(*id, table);
            }
        }
    }
    for row in &mut masked.nodes {
        if let Some(table) = rows.get(&row.id) {
            table.mask(row.cells.iter_mut());
        }
    }
    Some(masked)
}

fn mask_selection(
    what: &Snapshot,
    tables: &BTreeMap<u64, Table<'_>>,
    selected: &mut Subject,
    for_list: bool,
) {
    let Subject::Items { node, items, .. } = selected else {
        return;
    };
    let Some(table) = tables
        .values()
        .find(|t| t.has_selection && t.has_private_header)
    else {
        // The selection goes in the head, before the nodes. If the owner
        // did not fit we cannot tell which private columns apply to it.
        if !what.nodes.iter().any(|n| n.id == *node) {
            for item in items {
                item.cells.clear();
            }
        }
        return;
    };
    // Selection cells can arrive in a different order. A public
    // header without a title looks just like a private one.
    let unnamed = table
        .columns
        .iter()
        .any(|n| !is_private(n) && n.label.is_empty());
    for item in items {
        if table.uncertain_columns() {
            item.cells.clear();
            continue;
        }
        let titles = table.columns.iter().map(|n| &n.label);
        if !for_list && !unnamed && item.cells.iter().map(|(title, _)| title).eq(titles) {
            table.mask(item.cells.iter_mut().map(|(_, value)| value));
        } else {
            if for_list {
                // Only the original first cell can stand for an item.
                // Drop it by title even when its private value is empty.
                item.cells.truncate(1);
            }
            // Only keep cells explicitly named by a public column.
            // A private header has no title.
            item.cells.retain(|(title, _)| {
                !title.is_empty()
                    && table
                        .columns
                        .iter()
                        .any(|n| !is_private(n) && n.label == *title)
            });
        }
    }
}

impl Table<'_> {
    fn mask<'a>(&self, cells: impl Iterator<Item = &'a mut String>) {
        let uncertain = self.uncertain_columns();
        for (i, cell) in cells.enumerate() {
            if uncertain || self.columns.get(i).is_some_and(|n| is_private(n)) {
                cell.clear();
            }
        }
    }
}

/// The window without what is out of sight.
fn in_view(what: &Snapshot) -> Snapshot {
    let mut seen = what.clone();
    seen.cut_short = true;
    // All columns of a table in view too, as the cells need their names.
    let tables = tables(what);
    let columns: BTreeSet<_> = tables
        .values()
        .filter(|t| t.node.bounds.is_some())
        .flat_map(|t| &t.columns)
        .map(|n| n.id)
        .collect();
    let stays = |n: &Node| n.bounds.is_some() || is_private(n) || columns.contains(&n.id);
    seen.nodes.retain(stays);
    // Takes away the private parts that are now in nothing.
    seen.fit();
    seen
}

/// A text from an app. What a person cannot see is left out.
pub(crate) fn said(text: &str) -> String {
    quoted(&seen(text).collect::<String>())
}

/// Such as `1 row` and `5,000 rows`.
pub(crate) fn number_of(n: u64, what: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    [&grouped(n), " ", what, s].concat()
}

/// With a comma for each thousand.
pub(crate) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let parts = digits.as_bytes().rchunks(3).rev();
    let parts: Vec<_> = parts.map(String::from_utf8_lossy).collect();
    parts.join(",")
}

#[cfg(test)]
pub(crate) mod tests;
