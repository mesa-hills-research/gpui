//! Tests of an application can read what a screen reader gets and act as one.
#![cfg(target_os = "linux")]

use gpui::{
    AnyElement, AnyView, AnyWindowHandle, AppContext as _, Context, Entity,
    InteractiveElement as _, IntoElement, ListAlignment, ListState, ParentElement as _, Render,
    Role, ScrollStrategy, StatefulInteractiveElement as _, StyleRefinement, Styled as _,
    StyledText, TestAppContext, UniformListScrollHandle, Window, accesskit, deferred, div, list,
    px, uniform_list,
};

#[derive(Default)]
struct Counter {
    clicks: usize,
    increments: usize,
}

impl Render for Counter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        div().size_full().child(
            div()
                .id("add")
                .size_8()
                .role(Role::Button)
                .aria_label(format!("Clicked {} times", self.clicks))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clicks += 1;
                    cx.notify();
                }))
                .on_a11y_action(accesskit::Action::Increment, move |_, _, cx| {
                    this.update(cx, |this, _| this.increments += 1)
                }),
        )
    }
}

/// Returns the ID and the label of the only button in `tree`.
fn button(tree: &accesskit::TreeUpdate) -> (accesskit::NodeId, String) {
    let buttons = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .collect::<Vec<_>>();
    let [(id, node)] = buttons[..] else {
        panic!("{} buttons", buttons.len());
    };
    (*id, node.label().unwrap_or_default().to_string())
}

#[gpui::test]
fn a_test_can_act_as_a_screen_reader(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, _| Counter::default());
    cx.run_until_parked();
    let tree = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        window
            .update(cx, |_, window, _| window.a11y_tree())
            .unwrap()
    };
    assert_eq!(tree(cx), None);

    window
        .update(cx, |_, window, _| window.simulate_a11y_activation())
        .unwrap();
    let (add, label) = button(&tree(cx).unwrap());
    assert_eq!(label, "Clicked 0 times");

    for action in [accesskit::Action::Click, accesskit::Action::Increment] {
        cx.update_window(window.into(), |_, window, cx| {
            window.simulate_a11y_action(
                accesskit::ActionRequest {
                    action,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: add,
                    data: None,
                },
                cx,
            )
        })
        .unwrap();
    }
    assert_eq!(button(&tree(cx).unwrap()), (add, "Clicked 1 times".into()));
    window
        .update(cx, |counter, _, _| assert_eq!(counter.increments, 1))
        .unwrap();
}

/// Returns the nodes of the last frame in reading order, each with its role, its ID, and its name
/// or text.
fn read(
    window: impl Into<AnyWindowHandle>,
    cx: &mut TestAppContext,
) -> Vec<(Role, accesskit::NodeId, String)> {
    cx.run_until_parked();
    let tree = cx
        .update_window(window.into(), |_, window, _| window.a11y_tree())
        .unwrap()
        .expect("accessibility is on");
    let node = |id| &tree.nodes.iter().find(|(node, _)| *node == id).unwrap().1;
    let mut nodes = Vec::new();
    let mut next = vec![tree.tree.as_ref().unwrap().root];
    while let Some(id) = next.pop() {
        let node = node(id);
        next.extend(node.children().iter().rev());
        let text = node.value().or(node.label()).unwrap_or_default();
        nodes.push((node.role(), id, text.to_string()));
    }
    nodes.remove(0);
    nodes
}

fn texts(nodes: &[(Role, accesskit::NodeId, String)]) -> Vec<(Role, &str)> {
    nodes
        .iter()
        .map(|(role, _, text)| (*role, text.as_str()))
        .collect()
}

#[derive(Default)]
struct Page {
    silent: bool,
    status: Option<&'static str>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let button = || div().id("undo").role(Role::Button);
        div()
            .aria_reads_text(!self.silent)
            .child(self.status.unwrap_or("Saved"))
            .child(StyledText::new("Two files changed"))
            .child(" ")
            .child(button().aria_label("Undo").child(div().child("Undo")))
            .child(
                div()
                    .id("dialog")
                    .role(Role::Dialog)
                    .aria_label("Delete")
                    .child("This can't be undone.")
                    .child(button().child("Cancel")),
            )
            .child(div().aria_reads_text(false).child("Described elsewhere"))
            .child(deferred(div().child("A popover")))
    }
}

#[gpui::test]
fn plain_text_is_read_where_an_element_asks_for_it(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, _| Page::default());
    window
        .update(cx, |_, window, _| window.simulate_a11y_activation())
        .unwrap();
    let before = read(window, cx);
    assert_eq!(
        texts(&before),
        [
            (Role::Label, "Saved"),
            (Role::Label, "Two files changed"),
            (Role::Button, "Undo"),
            (Role::Dialog, "Delete"),
            (Role::Label, "This can't be undone."),
            (Role::Button, ""),
            (Role::Label, "Cancel"),
            (Role::Label, "A popover"),
        ]
    );

    // Another text in the same place is the same node.
    window
        .update(cx, |page, _, cx| {
            page.status = Some("Saving");
            cx.notify();
        })
        .unwrap();
    let after = read(window, cx);
    assert_eq!(texts(&after)[0], (Role::Label, "Saving"));
    let ids = |nodes: &[(Role, accesskit::NodeId, String)]| {
        nodes.iter().map(|(_, id, _)| *id).collect::<Vec<_>>()
    };
    assert_eq!(ids(&before), ids(&after));

    window
        .update(cx, |page, _, cx| {
            page.silent = true;
            cx.notify();
        })
        .unwrap();
    assert_eq!(
        texts(&read(window, cx)),
        [
            (Role::Button, "Undo"),
            (Role::Dialog, "Delete"),
            (Role::Button, ""),
        ]
    );
}

struct Lines(Vec<&'static str>);

impl Render for Lines {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.0.iter().copied())
    }
}

struct Columns {
    reads_text: bool,
    views: Vec<Entity<Lines>>,
}

impl Render for Columns {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .aria_reads_text(self.reads_text)
            .child("Columns")
            .children(self.views.iter().map(|view| {
                AnyView::from(view.clone()).cached(StyleRefinement::default().h_8().w_full())
            }))
    }
}

/// A cached view that isn't drawn again keeps its text, whatever changes beside it.
#[gpui::test]
fn plain_text_in_cached_views_is_read(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, cx| Columns {
        reads_text: true,
        views: [vec!["a", "b"], vec!["c"]]
            .into_iter()
            .map(|lines| cx.new(|_| Lines(lines)))
            .collect(),
    });
    window
        .update(cx, |_, window, _| window.simulate_a11y_activation())
        .unwrap();
    let read_texts = |cx: &mut TestAppContext| {
        read(window, cx)
            .into_iter()
            .map(|(_, _, text)| text)
            .collect::<Vec<_>>()
    };
    assert_eq!(read_texts(cx), ["Columns", "a", "b", "c"]);

    let first = window
        .update(cx, |columns, _, _| columns.views[0].clone())
        .unwrap();
    first.update(cx, |lines, cx| {
        lines.0 = vec!["a", "b", "and one more"];
        cx.notify();
    });
    assert_eq!(read_texts(cx), ["Columns", "a", "b", "and one more", "c"]);

    // The views themselves don't change, but what's asked of them does.
    for reads_text in [false, true] {
        window
            .update(cx, |columns, _, cx| {
                columns.reads_text = reads_text;
                cx.notify();
            })
            .unwrap();
        let expected = if reads_text { 5 } else { 0 };
        assert_eq!(read_texts(cx).len(), expected);
    }
}

struct Disabled;

impl Render for Disabled {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children([true, false].map(|disabled| {
            div()
                .id(("button", disabled as usize))
                .role(Role::Button)
                .aria_disabled(disabled)
        }))
    }
}

#[gpui::test]
fn a_disabled_element_says_so(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, _| Disabled);
    window
        .update(cx, |_, window, _| window.simulate_a11y_activation())
        .unwrap();
    cx.run_until_parked();
    let tree = window
        .update(cx, |_, window, _| window.a11y_tree())
        .unwrap()
        .unwrap();
    let disabled = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .map(|(_, node)| node.is_disabled());
    assert_eq!(disabled.collect::<Vec<_>>(), [true, false]);
}

/// A list that shows rows of 20 px and scrolls to the one that a screen reader goes to.
struct Rows {
    kind: ListKind,
    state: ListState,
    handle: UniformListScrollHandle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ListKind {
    List,
    ListWithMoves,
    UniformList,
}

const ROWS: usize = 30;

impl Rows {
    fn new(kind: ListKind) -> Self {
        let state = ListState::new(ROWS, ListAlignment::Top, px(0.));
        Self {
            kind,
            state: match kind {
                ListKind::ListWithMoves => state.with_queued_moves(),
                _ => state,
            },
            handle: UniformListScrollHandle::new(),
        }
    }

    fn row(index: usize, view: Entity<Self>) -> AnyElement {
        div()
            .id(index)
            .h(px(20.))
            .w_full()
            .role(Role::ListItem)
            .aria_label(format!("Row {index}"))
            .on_a11y_action(accesskit::Action::ScrollIntoView, move |_, _, cx| {
                view.update(cx, |this, cx| {
                    this.state.scroll_to_reveal_item(index);
                    let strategy = ScrollStrategy::Nearest;
                    this.handle.scroll_to_item(index, strategy);
                    cx.notify();
                })
            })
            .into_any_element()
    }
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let rows = match self.kind {
            ListKind::List | ListKind::ListWithMoves => {
                list(self.state.clone(), move |index, _, _| {
                    Self::row(index, view.clone())
                })
                .size_full()
                .into_any_element()
            }
            ListKind::UniformList => uniform_list("rows", ROWS, move |range, _, _| {
                range.map(|index| Self::row(index, view.clone())).collect()
            })
            .track_scroll(&self.handle)
            .size_full()
            .into_any_element(),
        };
        div()
            .size_full()
            .child(div().h(px(100.)).w_full().child(rows))
    }
}

/// The view shows 5 of 30 rows.
#[gpui::test]
fn a_screen_reader_can_go_through_a_list(cx: &mut TestAppContext) {
    for kind in [
        ListKind::List,
        ListKind::ListWithMoves,
        ListKind::UniformList,
    ] {
        let window = cx.add_window(|_, _| Rows::new(kind));
        cx.run_until_parked();
        window
            .update(cx, |_, window, _| window.simulate_a11y_activation())
            .unwrap();
        let down = 0..ROWS;
        for index in down.clone().chain(down.rev()) {
            let nodes = read(window, cx);
            let rows = nodes.iter().filter(|(role, ..)| *role == Role::ListItem);
            let rows = rows.map(|(_, id, name)| (name, *id)).collect::<Vec<_>>();
            assert!(rows.len() <= 8, "{kind:?} draws {} rows", rows.len());
            let first = rows[0].0.strip_prefix("Row ").unwrap().parse::<usize>();
            for (row, index) in rows.iter().zip(first.unwrap()..) {
                assert_eq!(*row.0, format!("Row {index}"), "{kind:?}");
            }

            let name = format!("Row {index}");
            let (_, id) = rows
                .iter()
                .find(|(row, _)| **row == name)
                .unwrap_or_else(|| panic!("{kind:?} doesn't draw row {index}"));
            let request = accesskit::ActionRequest {
                action: accesskit::Action::ScrollIntoView,
                target_tree: accesskit::TreeId::ROOT,
                target_node: *id,
                data: None,
            };
            cx.update_window(window.into(), |_, window, cx| {
                window.simulate_a11y_action(request, cx)
            })
            .unwrap();
        }
    }
}
