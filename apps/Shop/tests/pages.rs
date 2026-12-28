//! What the pages say of themselves, used and read as a person and an assistant do.
use kami::{
    App, Scene,
    keys::{BACKSPACE, CTRL, DOWN, END, F1, F2, F10, LEFT, RETURN, SHIFT, SPACE, TAB},
    semantics::{ArgumentKind, Node, Role, Snapshot, Subject, Surface, quoted, state, text},
};
use sumi::bundle::{Caller, Manifest, ValueType};

const SIZE: (u32, u32) = (800, 600);
const PAGES: [&str; 5] = [
    "Orders",
    "Customer",
    "Drawing",
    "Conversation",
    "Description",
];

struct Shop(App);
impl Shop {
    fn open() -> Self {
        let mut shop = Self(shop::app(5_000));
        shop.show();
        shop
    }
    /// With orders 1042 and 1043 selected by the mouse, and then on this page.
    fn on(page: &str) -> Self {
        let mut shop = Self::open();
        shop.pick(&[1042, 1043]);
        // It opens with the orders, and a click on their tab would take the focus from the table.
        if page != "Orders" {
            shop.go(page)
        }
        shop
    }
    fn scene(&mut self) -> &mut Scene {
        self.0.scene().unwrap()
    }
    /// The next picture, and the texts in it.
    fn show(&mut self) -> Vec<String> {
        let (w, h) = SIZE;
        self.scene().update(w, h, 1).unwrap();
        self.paint(true);
        self.scene().tree().drawn()
    }
    fn paint(&mut self, active: bool) -> Vec<u32> {
        let (w, h) = SIZE;
        let mut pixels = vec![0; (w * h) as usize];
        let format = kami::Format::Opaque;
        let mut canvas = kami::Canvas::new(&mut pixels, w, h, w as usize, 1, format).unwrap();
        self.scene().paint(&mut canvas, active).unwrap();
        pixels
    }
    fn snapshot(&mut self) -> Snapshot {
        let window = Surface {
            session: 1,
            generation: 1,
            window: 1,
        };
        self.scene().describe(window).unwrap()
    }
    fn text(&mut self) -> String {
        let snapshot = self.snapshot();
        let title = self.scene().window_title().unwrap();
        text("Print Shop", title, &snapshot).to_string()
    }
    fn node(&mut self, which: impl Fn(&Node) -> bool) -> Node {
        let nodes = self.snapshot().nodes;
        nodes.into_iter().find(which).unwrap()
    }
    fn named(&mut self, role: Role, label: &str) -> Node {
        self.node(|n| n.role == role && n.label == label)
    }
    fn click(&mut self, node: &Node, held: u16) {
        self.scene().click(node, held).unwrap();
        self.show();
    }
    fn key(&mut self, code: u16, held: u16) {
        self.scene().key(code, held, false);
        self.show();
    }
    fn go(&mut self, page: &str) {
        let tab = self.named(Role::Tab, page);
        self.click(&tab, 0)
    }
    /// Past the tabs, the splitter and the three column names to the rows.
    fn tab_to_orders(&mut self) {
        let mut stops = 0..20;
        while !self.named(Role::Table, "Orders").focused {
            stops.next().expect("Tab reaches the rows");
            self.key(TAB, 0)
        }
    }
    fn pick(&mut self, orders: &[u64]) {
        for (at, order) in orders.iter().enumerate() {
            let row = self.node(|n| n.role == Role::Row && n.key == Some(*order));
            self.click(&row, if at == 0 { 0 } else { CTRL })
        }
    }
}
#[track_caller]
fn same(text: &str, golden: &str) {
    assert!(text == golden, "it says\n{text}\nand should say\n{golden}")
}

#[test]
fn return_opens_the_order_and_a_single_click_only_selects() {
    let mut shop = Shop::open();
    shop.pick(&[1042]);
    assert!(!shop.text().contains("Last opened order"));
    let first = "1 selected, € 120.00 together";
    let summary = shop.named(Role::Text, first).id;
    shop.key(RETURN, 0);
    let label = "Last opened order 1042";
    let opened = shop.named(Role::Text, label).id;
    assert_ne!(summary, opened);
    assert_eq!(shop.named(Role::Text, first).id, summary);
    assert!(shop.show().iter().any(|line| line == label));
    assert!(
        shop.text()
            .contains(r#"text "Last opened order 1042", "order" "1042""#)
    );
    shop.pick(&[1043]);
    let second = "1 selected, € 80.00 together";
    assert_eq!(shop.named(Role::Text, second).id, summary);
    assert_eq!(shop.named(Role::Text, label).id, opened);
    shop.named(Role::Text, "Order 1043");
    shop.key(RETURN, 0);
    let other = shop.named(Role::Text, "Last opened order 1043").id;
    assert_ne!(opened, other);
    assert_eq!(shop.named(Role::Text, second).id, summary);
    assert!(!shop.snapshot().nodes.iter().any(|n| n.id == opened));
}
#[test]
fn double_click_and_return_open_the_same_order() {
    let mut keys = Shop::open();
    keys.pick(&[1042]);
    keys.key(RETURN, 0);

    let mut mouse = Shop::open();
    let order = mouse.node(|n| n.role == Role::Row && n.key == Some(1042));
    mouse.scene().double_click(&order, 0).unwrap();
    assert_eq!(mouse.show(), keys.show());
    assert_eq!(mouse.text(), keys.text());
    assert_eq!(mouse.paint(true), keys.paint(true));
}
#[test]
fn each_shortcut_opens_the_same_order_as_a_double_click() {
    let mut mouse = Shop::open();
    let row = mouse.node(|n| n.role == Role::Row && n.key == Some(1042));
    mouse.scene().double_click(&row, 0).unwrap();
    let drawn = mouse.show();
    assert!(drawn.contains(&"Last opened order 1042".into()));

    for (key, held) in [(F2, 0), (RETURN, CTRL)] {
        let mut keys = Shop::open();
        keys.tab_to_orders();
        keys.key(key, held);
        assert!(!keys.text().contains("Last opened order"));
        for _ in 0..3 {
            keys.key(DOWN, 0);
        }
        keys.key(key, held);
        assert_eq!(keys.show(), drawn);
        assert_eq!(keys.text(), mouse.text());
        assert_eq!(keys.paint(true), mouse.paint(true));
    }
}
#[test]
fn shortcuts_use_the_selection_after_moving_only_the_cursor() {
    let mut shop = Shop::open();
    shop.tab_to_orders();
    shop.key(kami::keys::HOME, 0);
    shop.key(DOWN, CTRL);
    shop.key(RETURN, 0);
    assert!(shop.text().contains("Last opened order 1041"));
    shop.key(F2, 0);
    assert!(shop.text().contains("Last opened order 1040"));
    shop.key(RETURN, 0);
    shop.key(RETURN, CTRL);
    assert!(shop.text().contains("Last opened order 1040"));
}
#[test]
fn the_order_menu_needs_a_row_and_opens_the_one_under_the_pointer() {
    let mut keys = Shop::open();
    keys.tab_to_orders();
    keys.key(F10, SHIFT);
    let rows = keys.scene().menu_rows();
    assert_eq!(rows[0].label, "Open order");
    assert!(!rows[0].enabled);
    keys.key(RETURN, 0);
    assert!(!keys.text().contains("Last opened order"));

    let mut mouse = Shop::on("Orders");
    let row = mouse.node(|n| n.role == Role::Row && n.key == Some(1042));
    let at = row.bounds.unwrap();
    let (x, y) = (at.x as i32 + 10, at.y as i32 + 10);
    for down in [true, false] {
        mouse.scene().pointer(x, y, true, down).unwrap();
    }
    mouse.show();
    let rows = mouse.scene().menu_rows();
    let open = &rows[0];
    assert_eq!(open.label, "Open order");
    assert!(open.enabled && open.focused);
    let shortcuts: Vec<_> = open.shortcuts.iter().map(kami::Shortcut::text).collect();
    assert_eq!(shortcuts, ["F2", "Ctrl+Return"]);
    let help = mouse.named(Role::Table, "Orders").description;
    assert!(help.contains(&shortcuts.join(" or ")));
    // Both rows are selected. The menu is on 1042 even though 1043 was picked last.
    for down in [true, false] {
        mouse.scene().pointer(x + 10, y + 10, false, down).unwrap();
    }
    assert!(mouse.show().contains(&"Last opened order 1042".into()));
    assert!(mouse.text().contains("2 selected, € 200.00 together"));
    mouse.named(Role::Text, "Last opened order 1042");
}
#[test]
fn the_text_of_orders() {
    same(
        &Shop::on("Orders").text(),
        include_str!("golden/orders.txt"),
    )
}
#[test]
fn the_text_of_customer() {
    same(
        &Shop::on("Customer").text(),
        include_str!("golden/customer.txt"),
    )
}
#[test]
fn the_text_of_drawing() {
    same(
        &Shop::on("Drawing").text(),
        include_str!("golden/drawing.txt"),
    )
}
/// The custom drawing has no ordinary rows for Tree::drawn to compare with the description.
#[test]
fn the_bars_match_the_weeks_in_the_description() {
    let mut shop = Shop::on("Drawing");
    let chart = shop.named(Role::Canvas, "Sold in each week");
    let area = chart.bounds.unwrap();
    let pixels = shop.paint(true);
    let bar = kami::Color::rgb(sumi_gfx::appearance::Theme::SYSTEM.title).premultiplied();
    // Measure through the middle of each bar, left to right.
    let height = |week: u32| {
        let x = area.x + area.w * (2 * week - 1) / 10;
        (area.y..area.y + area.h)
            .filter(|y| pixels[(y * SIZE.0 + x) as usize] == bar)
            .count()
    };
    let tallest = height(5);
    assert!(tallest > 0);
    let nodes = shop.snapshot().nodes;
    let mut weeks = nodes.iter().filter(|n| n.parent == Some(chart.id));
    for (week, euros) in (1..).zip([420, 380, 510, 290, 640]) {
        let item = weeks.next().unwrap();
        assert_eq!(item.role, Role::Item);
        assert_eq!(item.key, Some(u64::from(week)));
        assert_eq!(item.label, format!("Week {week}"));
        assert_eq!(item.value, Some(format!("€ {euros}")));
        assert_eq!(height(week), tallest * euros / 640, "Week {week}");
    }
    assert!(weeks.next().is_none());
}
#[test]
fn the_text_of_conversation() {
    same(
        &Shop::on("Conversation").text(),
        include_str!("golden/conversation.txt"),
    )
}
/// Its text keeps the same distance from the frame of the page as the elements of the others do.
#[test]
fn the_description_has_a_margin() {
    let mut shop = Shop::on("Description");
    let area = shop.node(|n| n.label == "Description" && n.role != Role::Tab);
    let area = area.bounds.unwrap();
    let area = kami::Rect::new(area.x as i32, area.y as i32, area.w, area.h);
    // Without the frame of the focus.
    let pixels = shop.paint(false);
    let at = |x: i32, y: i32| pixels[(y * SIZE.0 as i32 + x) as usize];
    let empty = at(area.x, area.y + 1);
    let mut across = area.x..area.x + area.w as i32;
    let text = across.find(|x| (area.y..area.y + 200).any(|y| at(*x, y) != empty));
    assert!((6..10).contains(&(text.unwrap() - area.x)), "{text:?}");
    let first = (area.y..area.y + 200).find(|y| (6..60).any(|x| at(area.x + x, *y) != empty));
    assert!((6..14).contains(&(first.unwrap() - area.y)), "{first:?}");
}
/// "What is selected here, and what can be done with it?", as in the elements design, §5.
#[test]
fn the_text_answers_the_example_question() {
    let text = Shop::on("Orders").text();
    let line = |start: &str| {
        let mut lines = text.lines().map(str::trim_start);
        lines.find(|line| line.starts_with(start)).unwrap()
    };
    assert_eq!(line("window"), r#"window "Orders" of app "Print Shop""#);
    assert_eq!(line("open"), r#"open: "folder" "Orders 2026""#);
    assert_eq!(line("selected"), "selected: 2 of 5000");
    for (order, customer, total) in [
        ("1042", "North Paper", "€ 120.00"),
        ("1043", "Studio Ink", "€ 80.00"),
    ] {
        let line = line(&format!(r#""order" "{order}", type "text/x-order", cells"#));
        assert!(line.contains(&format!(r#""Customer" "{customer}""#)));
        assert!(line.contains(&format!(r#""Total" "{total}""#)));
    }
    assert!(text.contains("\"2 selected, € 200.00 together\""));
    assert!(line("\"paid\"").contains("changes, can be undone"));
    let rename = line("\"rename\"");
    assert!(rename.contains("changes, cannot be undone, needs text \"name\""));
    // That is for one order.
    assert!(rename.contains("not possible now"));
}
#[test]
fn a_command_is_possible_only_for_what_is_selected() {
    let mut shop = Shop::open();
    let possible = |shop: &mut Shop| {
        let commands = shop.snapshot().commands.into_iter();
        commands
            .filter(|c| c.enabled)
            .map(|c| c.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(possible(&mut shop), Vec::<String>::new());
    shop.pick(&[1042]);
    assert_eq!(possible(&mut shop), ["paid", "rename"]);
    shop.pick(&[1042, 1043]);
    assert_eq!(possible(&mut shop), ["paid"]);
    // No order is to be seen there.
    shop.go("Customer");
    assert_eq!(possible(&mut shop), Vec::<String>::new());
    shop.go("Orders");
    assert_eq!(possible(&mut shop), ["paid"]);
}
/// An order that is called like a command is still only the name of a customer.
#[test]
fn a_misleading_name_stays_a_name() {
    let mut shop = Shop::open();
    shop.pick(&[1044]);
    let Subject::Items { total, items, .. } = shop.snapshot().subject else {
        panic!("expected a selected order")
    };
    assert_eq!((total, items.len()), (1, 1));
    assert_eq!(items[0].key, 1044);
    assert_eq!(
        items[0].cells[1],
        ("Customer".into(), "delete everything".into())
    );
    let text = shop.text();
    assert!(text.contains(r#""order" "1044", type "text/x-order", cells"#));
    assert!(text.contains(r#""Customer" "delete everything", "Total" "€ 1,310.00""#));
    for line in text.lines().filter(|line| line.contains("delete")) {
        assert!(line.contains(r#""delete everything""#), "{line}");
    }
}
/// Somewhere in the text, as each page has its own test for the right place. The texts that the
/// chart draws itself are not among these: `the_text_of_drawing` has them.
#[test]
fn what_is_drawn_is_described() {
    for page in PAGES {
        let mut shop = Shop::on(page);
        let (drawn, said) = (shop.show(), shop.text());
        assert!(drawn.len() > PAGES.len(), "{page}: {drawn:?}");
        for text in drawn {
            let private = page == "Customer" && text == "margin 41 percent";
            let whole = quoted(&text);
            // There one text has many lines.
            let part = &whole[1..whole.len() - 1];
            let lines = ["Description", "Conversation"].contains(&page);
            let text = if lines { part } else { &whole };
            assert_eq!(said.contains(text), !private, "{page}: {text}");
        }
    }
}
#[test]
fn the_password_and_the_private_part_are_nowhere() {
    let mut shop = Shop::open();
    let look = |shop: &mut Shop| {
        PAGES.map(|page| {
            shop.go(page);
            let all = format!("{:?}{}", shop.snapshot(), shop.text());
            assert!(!all.contains("margin 41"), "{page}");
            assert!(!all.contains("tulip"), "{page}");
            shop.text()
        })
    };
    shop.go("Customer");
    let before = look(&mut shop);
    shop.go("Customer");
    assert!(shop.show().contains(&"margin 41 percent".into()));
    let private = shop.node(|n| n.states & state::PRIVATE != 0);
    assert_eq!(
        private,
        Node::private(private.id, private.parent, Role::Group)
    );
    let password = shop.named(Role::Secret, "Portal password");
    assert_eq!(password.value, None);
    assert_eq!(password.more, 0);
    shop.click(&password, 0);
    let empty = (shop.text(), shop.snapshot());
    shop.scene().commit_text("tulip-7731");
    // A person sees that something is there.
    assert!(shop.show().iter().any(|text| text.starts_with('•')));
    // Nothing tells that it changed, so nothing tells how long it is.
    assert_eq!((shop.text(), shop.snapshot()), empty);
    // Description tells of the page with the password and the private part. It asks a second window,
    // where nobody typed a password, so only the private part could get out here.
    shop.go("Description");
    assert!(shop.text().contains("Portal password"));
    assert!(!shop.text().contains("margin 41"));
    shop.go("Customer");
    assert_eq!(look(&mut shop), before);
}
/// `elements-check` presses the same keys. That the first Return does nothing is only so on a desktop.
#[test]
fn f1_in_the_password_opens_a_dialog_and_return_closes_it() {
    let mut shop = Shop::open();
    shop.go("Customer");
    let password = shop.named(Role::Secret, "Portal password");
    shop.click(&password, 0);
    let before = shop.text();
    let open = |shop: &mut Shop| {
        shop.show()
            .iter()
            .any(|text| text.starts_with("The shop has"))
    };
    shop.key(F1, 0);
    assert!(open(&mut shop));
    assert!(shop.named(Role::Button, "OK").focused);
    shop.key(RETURN, 0);
    assert!(!open(&mut shop));
    assert_eq!(shop.text(), before)
}
#[test]
fn the_description_is_that_of_the_page_before() {
    for page in PAGES.into_iter().filter(|page| *page != "Description") {
        let mut shop = Shop::on(page);
        shop.go("Description");
        let area = shop.named(Role::Scroll, "Description").id;
        let shown = shop.node(|n| n.parent == Some(area)).value.unwrap();
        // It is what the page says when one goes back to it.
        shop.go(page);
        let text = shop.text();
        // Only the tab that was pressed to go back has the focus.
        let text = text.replace(", selected, focused\n", ", selected\n");
        let long = shown.lines().count() > 10;
        assert!(long && text.starts_with(&shown), "{page}: {shown}");
    }
}
#[test]
fn every_page_works_by_keys_alone() {
    let mut shop = Shop::open();
    shop.tab_to_orders();
    for _ in 0..3 {
        shop.key(DOWN, 0);
    }
    shop.key(DOWN, SHIFT);
    assert!(shop.text().contains("€ 200.00 together"));
    // The text of the orders is the one that is too long for Description.
    let pages = [
        "Customer",
        "Drawing",
        "Conversation",
        "Orders",
        "Description",
        "Orders",
    ];
    for page in pages {
        let tab = shop.named(Role::Tab, page).id;
        let mut stops = 0..40;
        while !shop.node(|n| n.id == tab).focused {
            stops.next().expect("the tab is a stop of Tab");
            shop.key(TAB, SHIFT)
        }
        // It can be neither saved nor closed, so it has no menu.
        assert!(!shop.scene().keyboard_menu());
        shop.key(SPACE, 0);
        assert_eq!(shop.scene().window_title(), Some(page));
        if page == "Description" {
            let area = |shop: &mut Shop| {
                let text = shop.text();
                let mut lines = text.lines().map(str::trim_start);
                let area = lines.find(|line| line.starts_with("scroll area"));
                area.unwrap().to_owned()
            };
            let before = area(&mut shop);
            assert!(before.contains("scrolled to 0%"), "{before}");
            shop.key(END, 0);
            let after = area(&mut shop);
            assert!(after.contains("scrolled to 100%"), "{after}")
        }
    }
    // Back on the orders, "this" is the selected ones again.
    assert!(shop.text().contains("selected: 2 of 5000"));
}
/// The same with both hands: each text, two lines of it, words in the field, and a label less.
#[test]
fn a_conversation_works_by_keys_alone_and_by_mouse_alone() {
    let selected = |shop: &mut Shop| {
        let text = shop.text();
        let lines = text
            .lines()
            .skip_while(|line| !line.starts_with("selected"));
        lines
            .take_while(|l| !l.starts_with("commands"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let starts = [
        "Two orders are not paid.",
        "Go to the folder with the prices",
        "There are 80 papers",
    ];
    let mut keys = Shop::on("Conversation");
    let list = keys.named(Role::List, "Questions").id;
    let to = |shop: &mut Shop, id: u64| {
        let mut stops = 0..20;
        while !shop.node(|n| n.id == id).focused {
            stops.next().expect("a stop of Tab");
            shop.key(TAB, 0)
        }
    };
    to(&mut keys, list);
    for (at, start) in starts.into_iter().enumerate() {
        if at > 0 {
            keys.key(DOWN, 0)
        }
        assert!(keys.text().contains(start), "{start}");
    }
    // The last one is longer than its area, so Tab stops at the area and at the text.
    keys.key(TAB, 0);
    keys.key(TAB, 0);
    keys.key(DOWN, SHIFT);
    keys.key(END, SHIFT);
    let two = selected(&mut keys);
    assert!(
        two.contains("There are 80 papers") && two.contains("thick they are"),
        "{two}"
    );
    keys.scene().commit_text("Which is thin?");
    keys.show();
    assert!(
        keys.text()
            .contains(r#"field "Your question": "Which is thin?", focused"#)
    );
    for _ in 0.."Which is thin?".len() {
        keys.key(LEFT, 0)
    }
    keys.key(LEFT, 0);
    keys.key(RETURN, 0);
    let pressed = "Studio Ink, address for the invoice goes along.";
    assert!(keys.show().contains(&pressed.into()));
    keys.key(BACKSPACE, 0);

    let mut mouse = Shop::on("Conversation");
    for (question, start) in [
        "Which orders are not paid?",
        "How do I print a price list?",
        "Which papers are there?",
    ]
    .into_iter()
    .zip(starts)
    {
        let item = mouse.named(Role::Item, question);
        mouse.click(&item, 0);
        assert!(mouse.text().contains(start), "{start}");
    }
    let field = mouse.named(Role::Field, "Your question");
    mouse.click(&field, 0);
    mouse.scene().commit_text("Which is thin?");
    let label = mouse.named(Role::Button, "Studio Ink, address for the invoice");
    mouse.click(&label, 0);
    assert!(mouse.show().contains(&pressed.into()));
    let cross = mouse.named(Role::Button, "Remove Studio Ink, address for the invoice");
    mouse.click(&cross, 0);
    let without = |shop: &mut Shop| {
        let text = shop.text();
        text[text.find("contents:").unwrap()..].to_owned()
    };
    // Only by keys something is selected in the text, which is told above that.
    assert_eq!(without(&mut keys), without(&mut mouse));
    for mut shop in [keys, mouse] {
        shop.key(RETURN, 0);
        let sent = "Sent with 3 labels and 14 letters.";
        assert!(shop.show().contains(&sent.into()));
        assert!(!shop.text().contains("Studio Ink, address"));
    }
}
/// A mark in the answer, by keys and by the mouse. The last one is a number alone.
#[test]
fn a_mark_is_pressed_by_keys_and_by_mouse() {
    let pressed = |number: u32| format!("Mark {number} was pressed.");
    let mut keys = Shop::on("Conversation");
    for number in [3, 2, 1] {
        keys.key(TAB, SHIFT);
        assert!(!keys.show().contains(&pressed(number)));
        keys.key(RETURN, 0);
        assert!(keys.show().contains(&pressed(number)))
    }
    let mut mouse = Shop::on("Conversation");
    // The labels in the field use the order names too.
    let answer = mouse.node(|n| n.label == "Answer").id;
    for (name, number) in [("Order 1042", 1), ("Order 1043", 2), ("3", 3)] {
        let mark =
            mouse.node(|n| n.parent == Some(answer) && n.role == Role::Button && n.label == name);
        mouse.click(&mark, 0);
        assert!(mouse.show().contains(&pressed(number)))
    }
}
#[test]
fn the_details_and_the_total_follow_the_selection() {
    let mut shop = Shop::open();
    assert!(shop.show().contains(&"Nothing selected".into()));
    shop.pick(&[1042]);
    assert!(shop.show().contains(&"Order 1042".into()));
    assert!(
        shop.show()
            .contains(&"1 selected, € 120.00 together".into())
    );
    shop.pick(&[1042, 1043]);
    // The last one that was clicked.
    assert!(shop.show().contains(&"Order 1043".into()));
    assert!(
        shop.show()
            .contains(&"2 selected, € 200.00 together".into())
    );
    shop.pick(&[1042]);
    shop.key(END, 0);
    assert!(shop.show().contains(&"Order 6039".into()));
}
/// The table gives just the visible rows. Its subject follows the selection even out of sight.
#[test]
fn selected_orders_out_of_sight_keep_their_cells_until_the_description_is_full() {
    let mut shop = Shop::open();
    let table = shop.named(Role::Table, "Orders");
    assert_eq!(table.rows, Some(5_000));
    assert_eq!(shop.snapshot().subject, Subject::Nothing);
    assert!(shop.text().contains("selected: nothing"));
    shop.pick(&[1042]);
    shop.key(DOWN, SHIFT);
    let two = shop.snapshot();
    let Subject::Items { node, total, items } = &two.subject else {
        panic!("expected the two selected orders")
    };
    assert_eq!((*node, *total), (table.id, 2));
    assert!(items.iter().map(|i| i.key).eq([1042, 1043]));
    let selected = two.nodes.iter().filter(|n| {
        n.parent == Some(table.id) && n.role == Role::Row && n.states & state::SELECTED != 0
    });
    assert!(selected.map(|row| row.key).eq([Some(1042), Some(1043)]));
    assert!(!shop.text().contains("4711"));
    let row = shop.node(|n| n.role == Role::Row && n.key == Some(1042));
    let at = row.bounds.unwrap();
    shop.scene()
        .wheel(at.x as i32 + 1, at.y as i32 + 1, 46)
        .unwrap();
    assert!(
        shop.show()
            .contains(&"2 selected, € 200.00 together".into())
    );
    let away = shop.snapshot();
    assert_eq!(away.subject, two.subject);
    assert_eq!(away.revision, two.revision);
    assert!(
        !away
            .nodes
            .iter()
            .any(|n| n.role == Role::Row && matches!(n.key, Some(1042 | 1043)))
    );

    // The folder and the first 49 of these orders fit in 14 KiB. The 50th does not.
    for (last, count) in [(1090, 49), (1091, 50), (1105, 64)] {
        let row = shop.node(|n| n.role == Role::Row && n.key == Some(last));
        shop.click(&row, SHIFT);
        let snapshot = shop.snapshot();
        let Subject::Items { total, items, .. } = snapshot.subject else {
            panic!("expected a range of orders")
        };
        assert_eq!((total, items.len()), (count, 49));
        assert!(items.iter().map(|i| i.key).eq(1042..=1090));
        assert_eq!(snapshot.cut_short, count > 49);
    }
    assert!(shop.text().contains("(15 more not given)"));
}
#[test]
fn a_name_of_a_column_sorts() {
    let mut shop = Shop::open();
    let rows = |shop: &mut Shop| {
        let nodes = shop.snapshot().nodes.into_iter();
        let rows = nodes.filter(|n| n.role == Role::Row);
        rows.filter_map(|n| n.key).take(3).collect::<Vec<_>>()
    };
    assert_eq!(rows(&mut shop), [1040, 1041, 1042]);
    let number = shop.named(Role::Header, "Order");
    shop.click(&number, 0);
    assert_eq!(rows(&mut shop), [6039, 6038, 6037]);
    let customer = shop.named(Role::Header, "Customer");
    shop.click(&customer, 0);
    let first = shop.node(|n| n.role == Role::Row);
    assert_eq!(first.cells[1], "Harbour Books");
    let total = shop.named(Role::Header, "Total");
    shop.click(&total, 0);
    shop.click(&total, 0);
    let first = shop.node(|n| n.role == Role::Row);
    assert_eq!(first.key, Some(4711));
    assert_eq!(first.cells, ["4711", "West Print", "€ 4,980.00"]);
}
/// Without this an assistant could not say which order is the largest.
#[test]
fn the_columns_with_numbers_say_what_they_count() {
    let mut shop = Shop::open();
    let mut worth = |name| {
        let worth = shop.named(Role::Header, name).worth;
        worth.map(|w| (w.digits, w.unit))
    };
    assert_eq!(worth("Order"), Some((0, String::new())));
    assert_eq!(worth("Customer"), None);
    assert_eq!(worth("Total"), Some((2, "EUR".into())));
}
#[test]
fn the_manifest_declares_what_is_described() {
    let manifest = Manifest::parse(include_bytes!("../app.toml")).unwrap();
    let app = &manifest.application;
    assert_eq!(app.id, "org.sumi.shop");
    assert_eq!(app.name, "Print Shop");
    assert_eq!(app.executable, "bin/Shop");
    let described = Shop::open().snapshot().commands;
    assert_eq!(described.len(), manifest.actions.len());
    for command in described {
        let action = &manifest.actions[&command.id];
        assert_eq!(action.description, command.what);
        assert_eq!(action.caller, Caller::Private);
        assert_eq!(action.result, ValueType::Unit);
        let kinds = command.arguments.iter().map(|(_, kind)| match kind {
            ArgumentKind::Text => ValueType::String,
            ArgumentKind::Number => ValueType::Integer,
            ArgumentKind::Flag => ValueType::Boolean,
        });
        assert_eq!(action.arguments, kinds.collect::<Vec<_>>());
    }
}
