// Modified by Mesa Hills Research, as docs/upstream.md in mesa-hills-research/gpui describes.
//! Accessibility support, provided by [AccessKit][accesskit].
//!
//! There are user-facing guide-level docs [here](crate::_accessibility).
//!
//! ## Architecture
//!
//! ```text
//!                              ┌────────────────────────────────┐   ┌─────────────────────┐
//!                           ┌─▶│ AccessKit Adapter (MacOS)      │◀─▶│ MacOS System APIs   │
//!                           │  └────────────────────────────────┘   └─────────────────────┘
//!                           │
//! ┌──────┐   ┌───────────┐  │  ┌────────────────────────────────┐   ┌─────────────────────┐
//! │ GPUI │◀─▶│ AccessKit │◀─┼─▶│ AccessKit Adapter (Windows)    │◀─▶│ Windows System APIs │
//! └──────┘   └───────────┘  │  └────────────────────────────────┘   └─────────────────────┘
//!                           │
//!                           │  ┌────────────────────────────────┐   ┌─────────────────────┐
//!                           └─▶│ AccessKit Adapter (Linux)      │◀─▶│ dbus                │
//!                              └────────────────────────────────┘   └─────────────────────┘
//! ```
//!
//! In order for GPUI apps to be usable for people using assistive technology,
//! we must do a few things:
//! - Inform the system when the UI changes meaningfully. This includes:
//!   - Reporting new/removed/changed UI elements
//!   - *Not* reporting irrelevant UI changes, e.g. an invisible `div()` being
//!     added.
//!   - Reporting the appearance and capabilities of each UI element. For example:
//!     - What does this piece of text say?
//!     - How far along is this progress bar?
//!     - Can this node be focused?
//!     - Can this node have a value directly assigned? (e.g. a slider)
//! - Allowing the system to interact with the UI by dispatching actions to
//!   nodes. Note that AccessKit has its own [`Action`] type, which is not the
//!   [`crate::Action`] trait.
//! - Activate and deactivate accessibility features when requested by the
//!   system.
//!
//! Activating and deactivating at the right time is trivial, so I won't go into
//! detail here. The other two are almost orthogonal in implementation.
//!
//! The state for both lives in the [`A11y`] struct in this module.
//!
//! ### Reporting UI changes
//!
//! Every frame, we build a [`TreeUpdate`] and send it to the platform-specific
//! adapter. A [`TreeUpdate`] is a representation of a subset of the UI tree.
//! When the adapter receives the update, it diffs it against the previous
//! update, and calls platform-specific APIs to inform screen readers about the
//! changes. Nodes may have been created, destroyed, or updated.
//!
//! Each node has an ID, and this ID *should* be stable across frames. If a
//! node's ID changes, then, from AccessKit's point of view, it is a different
//! node.
//!
//! We derive the node ID from the [`GlobalElementId`] in
//! [`GlobalElementId::accesskit_node_id`]. Nodes without [`GlobalElementId`]s
//! cannot produce an AccessKit [`NodeId`], and so are not included in the
//! accessibility tree. We try to warn when using accessibility APIs on
//! [`div()`] without setting an ID.
//!
//! This all happens in [`Drawable::prepaint`]. The [`A11y`] struct maintains a
//! stack of nodes during prepainting, which we can use to calculate the
//! [`NodeId`]s, and record parent-child relationships. Once all [`Element`]s in
//! a frame have been prepainted, we send the resulting [`TreeUpdate`] object to
//! the adapter and the screen reader can announce the changes.
//!
//! #### Synthetic children
//!
//! Additionally, some nodes can register "synthetic children" using
//! [`Element::a11y_synthetic_children`]. Normally, one accesskit node is pushed
//! for every [`Element`] with a role and id. However, sometimes a single
//! element may want to produce many accesskit nodes. These extra nodes are
//! referred to as "synthetic children" of the element providing a non-default
//! [`Element::a11y_synthetic_children`] implementation.
//!
//! The user is provided a builder-style API using [`A11ySubtreeBuilder`], which
//! allows them to create push nodes that are children of the current node, as
//! well as modify the current node itself.
//!
//! GPUI calls this callback *after* prepainting (and just before popping the
//! corresponding element), since this step may need prepaint information to be
//! available. In the future, we may want to add prepaint information more
//! generally to [`Element::write_a11y_info`], but for now that's not necessary.
//!
//! #### Cached views
//!
//! Reusing a [cached view] skips prepaint and paint, so the view can't add
//! its accessibility nodes again. The builder keeps a record of the previous
//! frame with indices like those in the prepaint and paint records of
//! [`Window`]. Each view remembers the range of its nodes.
//!
//! On reuse, the builder copies the subtree in that range under the node
//! being built. It also copies the bounds, focus handles, and action
//! listeners. If accessibility was off in the previous frame, there are no
//! nodes to copy. Cached views must redraw (see [`A11y::can_reuse_views`]).
//!
//! [cached view]: crate::Entity::cached
//!
//! ### Responding to actions
//!
//! On adapter creation, we provide a callback to the adapter, which can be used
//! to dispatch actions. This callback forwards to [`A11y::action_listeners`], a
//! mapping from [`NodeId`]s to action handlers (basically just `Box<dyn
//! Fn()>`).
//!
//! This is populated in:
//! - [`Window::on_a11y_action`], which is called by:
//! - [`Interactivity::paint`], which is called by:
//! - [`StatefulInteractiveElement::on_a11y_action`], which is a public-facing API
//!
//! These are cleared at the start of a frame, and re-populated during painting.
//! A reused cached view moves its listeners over from the previous frame.
//!
//! [`NodeId`]: accesskit::NodeId

use crate::*;

pub(crate) mod debug;

use crate::{App, Bounds, FocusId, Pixels, SharedString, Window};
use accesskit::{Action, NodeId, TreeUpdate};
use collections::{FxHashMap, FxHashSet};
use smallvec::SmallVec;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The fixed AccessKit node ID used for the root of every window's a11y tree.
pub(crate) const ROOT_NODE_ID: NodeId = NodeId(0);

/// A listener for an accessibility action on a specific node.
pub(crate) type A11yActionListener =
    Box<dyn FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + 'static>;

/// An action listener registered for a node during paint.
pub(crate) struct A11yListener {
    node_id: NodeId,
    action: Action,
    /// Empty while the listener runs or when a cached view moves it to the
    /// next frame.
    listener: Option<A11yActionListener>,
}

/// Accessibility state from the last frame. Reused views copy their parts
/// into the next frame.
#[derive(Default)]
struct PreviousFrame {
    frame_number: Option<u64>,
    /// Nodes in completion order, as in [`A11yNodeBuilder`].
    nodes: Vec<(NodeId, accesskit::Node)>,
    /// Number of ancestors of each node in `nodes`. The window is the root.
    depths: Vec<usize>,
    focus: Option<NodeId>,
    active_descendant: Option<NodeId>,
    focus_ids: FxHashMap<NodeId, FocusId>,
    node_bounds: FxHashMap<NodeId, Bounds<Pixels>>,
    action_listeners: Vec<A11yListener>,
    texts: Vec<PlainText>,
    #[cfg(debug_assertions)]
    node_info: FxHashMap<NodeId, debug::NodeDebugInfo>,
}

/// A string that was given a node by [`A11y::push_text`].
#[derive(Clone, Copy)]
struct PlainText {
    /// The index of its node in [`A11yNodeBuilder::all_nodes`].
    index: usize,
    /// The node it's in and the view that drew it. Their texts are numbered together.
    place: (NodeId, EntityId),
}

/// Per-window accessibility state.
///
/// Manages the AccessKit tree that is built each frame and the mappings
/// needed to dispatch incoming action requests back to the right elements.
pub(crate) struct A11y {
    /// Whether accessibility has been [forcibly disabled] for this window.
    ///
    /// [forcibly disabled]: crate::Application::new_inaccessible
    force_disabled: bool,
    /// Whether a11y features have been requested by the system.
    ///
    /// Updated by AccessKit using callbacks provided to the adapter. Can change
    /// halfway through a frame.
    active_flag: Arc<AtomicBool>,
    /// Whether a11y features are active for *this specific frame*.
    ///
    /// At the start of each frame, we load [`Self::active_flag`] (using
    /// [`Self::sync_active_flag`]) and use this to determine whether we
    /// should construct a [`TreeUpdate`] for this frame. It's important that
    /// this value is stable within a frame, because the builder API exposed by
    /// this type maintains a stack of nodes and each must be pushed and popped
    /// exactly once.
    ///
    /// At the end of the frame, we re-call [`Self::sync_active_flag`] to
    /// determine whether we should actually send the finished [`TreeUpdate`].
    active_this_frame: bool,
    pub(crate) nodes: A11yNodeBuilder,
    pub(crate) focus_ids: FxHashMap<NodeId, FocusId>,
    pub(crate) node_bounds: FxHashMap<NodeId, Bounds<Pixels>>,
    /// Listeners in registration order during paint. [`Window::paint_index`]
    /// records a position in this list.
    pub(crate) action_listeners: Vec<A11yListener>,
    /// Whether the strings of the elements being prepainted get a node. See
    /// [`InteractiveElement::aria_reads_text`].
    reads_text: bool,
    /// The strings that got a node in this frame, in order.
    texts: Vec<PlainText>,
    /// The number of strings with a node in each place.
    text_counts: FxHashMap<(NodeId, EntityId), usize>,
    /// The frame number for this state if accessibility was active.
    recorded_frame: Option<u64>,
    /// Accessibility state for cached views to reuse from the previous frame.
    previous: PreviousFrame,
    /// The window's title, used to label the root node so assistive
    /// technology can tell windows apart.
    window_title: Option<SharedString>,
    /// The focus id we most recently reported as having no accessibility node,
    /// used to log at most once per focus change rather than every frame.
    last_focus_without_node: Option<FocusId>,
    /// Retains the last tree update (and, in debug builds, per-node provenance)
    /// so it can be dumped via [`crate::Window::debug_a11y_tree_json`].
    debug: debug::A11yDebug,
    /// Maps a view's [`EntityId`] to its `Render` type name
    #[cfg(debug_assertions)]
    pub(crate) view_type_names: FxHashMap<EntityId, &'static str>,
}

impl A11y {
    pub(crate) fn new(
        active_flag: Arc<AtomicBool>,
        force_disabled: bool,
        window_title: Option<SharedString>,
    ) -> Self {
        Self {
            force_disabled,
            active_flag,
            active_this_frame: false,
            nodes: A11yNodeBuilder::new(),
            focus_ids: FxHashMap::default(),
            node_bounds: FxHashMap::default(),
            action_listeners: Vec::new(),
            reads_text: false,
            texts: Vec::new(),
            text_counts: FxHashMap::default(),
            recorded_frame: None,
            previous: PreviousFrame::default(),
            window_title,
            last_focus_without_node: None,
            debug: debug::A11yDebug::default(),
            #[cfg(debug_assertions)]
            view_type_names: FxHashMap::default(),
        }
    }

    /// Logs (once per focus change) that the focused element is not exposed to
    /// assistive technology because it has no accessibility node. When this
    /// happens, screen readers fall back to announcing the whole window instead
    /// of the focused element. The fix is to give the element both an
    /// `.id(...)` and a `.role(...)`.
    pub(crate) fn note_focus_without_node(&mut self, focus_id: FocusId, reason: &str) {
        if self.last_focus_without_node != Some(focus_id) {
            self.last_focus_without_node = Some(focus_id);
            log::info!(
                "a11y: focused element ({focus_id:?}) has no accessibility node \
                 ({reason}); assistive technology will announce the whole window \
                 instead. Give it both an `.id(...)` and a `.role(...)` to expose it."
            );
        }
    }

    pub(crate) fn set_window_title(&mut self, title: impl Into<SharedString>) {
        self.window_title = Some(title.into());
    }

    /// Ensures that [`Self::is_active`] returns up to date information.
    ///
    /// See the docs for [`Self::active_flag`] and [`Self::active_this_frame`]
    /// for more commentary.
    pub(crate) fn sync_active_flag(&mut self) {
        self.active_this_frame = self.is_enabled() && self.active_flag.load(Ordering::SeqCst);
    }

    pub(crate) fn is_enabled(&self) -> bool {
        !self.force_disabled
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active_this_frame
    }

    pub(crate) fn set_focusable(&mut self, node_id: NodeId, focus_id: FocusId) {
        self.focus_ids.insert(node_id, focus_id);
    }

    /// Report `node_id` as the currently-focused node, if it is present in the
    /// tree.
    ///
    /// Must only be called once per frame.
    pub(crate) fn set_focus(&mut self, node_id: NodeId) {
        // A focused node must have been registered as focusable this frame.
        if !self.focus_ids.contains_key(&node_id) {
            if cfg!(debug_assertions) {
                panic!("set_focus called for a node that was not registered with set_focusable");
            } else {
                log::warn!(
                    "a11y: set_focus called for a node that was not registered with \
                     set_focusable ({node_id:?})"
                );
            }
        }
        if self.nodes.has_node(node_id) {
            // The focused element is properly exposed; reset the dedup so a
            // later focus on a node-less element logs again.
            self.last_focus_without_node = None;
            self.nodes.set_focus(node_id);
        } else {
            // The element registered a focus handle and an id, but never got a
            // node because it has no role.
            if let Some(focus_id) = self.focus_ids.get(&node_id).copied() {
                self.note_focus_without_node(focus_id, "it has an id but no role");
            }
        }
    }

    pub(crate) fn set_active_descendant(&mut self, node_id: NodeId) {
        // The active descendant must be a descendant of the focused container,
        // not the focused node itself.
        if self.nodes.node_is_focused(node_id) {
            if cfg!(debug_assertions) {
                panic!("set_active_descendant called on the focused node");
            } else {
                log::warn!("a11y: set_active_descendant called on the focused node ({node_id:?})");
            }
            return;
        }
        if self.nodes.has_node(node_id) && self.nodes.focus_is_ancestor_of_current() {
            self.nodes.set_active_descendant(node_id);
        }
    }

    /// Starts frame `frame_number`. Saves the previous frame for cached views
    /// to reuse, clears per-frame state, and pushes the root node.
    pub(crate) fn begin_frame(&mut self, frame_number: u64) {
        self.previous = PreviousFrame {
            frame_number: self.recorded_frame.replace(frame_number),
            nodes: std::mem::take(&mut self.nodes.all_nodes),
            depths: std::mem::take(&mut self.nodes.depths),
            focus: self.nodes.focus,
            active_descendant: self.nodes.active_descendant,
            focus_ids: std::mem::take(&mut self.focus_ids),
            node_bounds: std::mem::take(&mut self.node_bounds),
            action_listeners: std::mem::take(&mut self.action_listeners),
            texts: std::mem::take(&mut self.texts),
            #[cfg(debug_assertions)]
            node_info: std::mem::take(&mut self.nodes.node_info),
        };
        self.nodes.begin_frame(self.window_title.as_ref());
        self.reads_text = false;
        self.text_counts.clear();
    }

    /// Sets whether strings get a node from here on, unless `reads_text` is `None`. Returns the
    /// setting before, to go back to once the element's children are prepainted.
    pub(crate) fn replace_reads_text(&mut self, reads_text: Option<bool>) -> bool {
        let before = self.reads_text;
        self.reads_text = reads_text.unwrap_or(before);
        before
    }

    /// Returns whether a string prepainted now gets a node.
    pub(crate) fn reads_text(&self) -> bool {
        self.is_active() && self.reads_text && self.nodes.named_depth.is_none()
    }

    /// Adds a node for a string that `view` draws inside the node being built. Its ID comes from
    /// its number among those, so it stays the same when the text changes.
    pub(crate) fn push_text(&mut self, view: EntityId, text: &str, bounds: accesskit::Rect) {
        let Some(parent) = self.nodes.ids_stack.last().copied() else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        let place = (parent, view);
        let number = self.text_counts.entry(place).or_default();
        let mut hasher = std::hash::DefaultHasher::default();
        ("plain text", parent.0, view, *number).hash(&mut hasher);
        *number += 1;

        let mut node = accesskit::Node::new(accesskit::Role::Label);
        node.set_value(text);
        node.set_bounds(bounds);
        let index = self.nodes.all_nodes.len();
        if self.nodes.push_leaf(NodeId(hasher.finish()), node) {
            self.texts.push(PlainText { index, place });
        }
    }

    /// Returns whether frame `frame_number` can reuse cached views from the
    /// previous frame. Their nodes are available to copy only if
    /// accessibility was active then.
    pub(crate) fn can_reuse_views(&self, frame_number: u64) -> bool {
        !self.is_active() || self.previous.frame_number == frame_number.checked_sub(1)
    }

    /// Registers a listener for `action` on `node_id`.
    pub(crate) fn push_action_listener(
        &mut self,
        node_id: NodeId,
        action: Action,
        listener: A11yActionListener,
    ) {
        self.action_listeners.push(A11yListener {
            node_id,
            action,
            listener: Some(listener),
        });
    }

    /// Returns the number of nodes built so far. Cached views use this index
    /// to mark the start and end of their nodes.
    pub(crate) fn node_index(&self) -> usize {
        self.nodes.all_nodes.len()
    }

    /// The position in the listeners registered so far.
    pub(crate) fn listener_index(&self) -> usize {
        self.action_listeners.len()
    }

    /// Copies the nodes completed in `range` in the previous frame for a
    /// reused view. The view's top-level nodes become children of the node
    /// being built. The rest of the subtree keeps its structure.
    pub(crate) fn reuse_nodes(&mut self, range: Range<usize>) {
        if !self.is_active() || range.is_empty() {
            return;
        }
        let previous = &self.previous;
        let (Some(nodes), Some(depths)) = (
            previous.nodes.get(range.clone()),
            previous.depths.get(range.clone()),
        ) else {
            log::error!(
                "a11y: a reused view's nodes {range:?} are missing from the previous frame"
            );
            return;
        };
        // Its strings keep their numbers, so later ones in the same place go on after them.
        let first_text = previous
            .texts
            .partition_point(|text| text.index < range.start);
        for text in &previous.texts[first_text..] {
            if text.index >= range.end {
                break;
            }
            *self.text_counts.entry(text.place).or_default() += 1;
            self.texts.push(PlainText {
                index: text.index - range.start + self.nodes.all_nodes.len(),
                place: text.place,
            });
        }
        // A view draws whole subtrees, so its top nodes are its shallowest.
        let top = depths.iter().copied().min().unwrap_or_default();
        let new_top = self.nodes.ids_stack.len();
        let mut focus_reused = false;
        let mut active_descendant_reused = false;
        for ((id, node), depth) in nodes.iter().zip(depths) {
            if !self.nodes.can_push(*id) {
                continue;
            }
            if let Some(parent) = self.nodes.nodes_stack.last_mut()
                && *depth == top
            {
                parent.push_child(*id);
            }
            self.nodes.all_nodes.push((*id, node.clone()));
            self.nodes.depths.push(depth - top + new_top);
            if let Some(bounds) = previous.node_bounds.get(id) {
                self.node_bounds.insert(*id, *bounds);
            }
            if let Some(focus_id) = previous.focus_ids.get(id) {
                self.focus_ids.insert(*id, *focus_id);
            }
            #[cfg(debug_assertions)]
            if let Some(info) = previous.node_info.get(id) {
                self.nodes.node_info.insert(*id, info.clone());
            }
            focus_reused |= previous.focus == Some(*id);
            active_descendant_reused |= previous.active_descendant == Some(*id);
        }
        // The view keeps its focus or active descendant. A focus change would
        // have redrawn every view.
        if focus_reused && self.nodes.focus.is_none() {
            self.nodes.set_focus(previous.focus.unwrap());
        }
        if active_descendant_reused && self.nodes.active_descendant.is_none() {
            self.nodes
                .set_active_descendant(previous.active_descendant.unwrap());
        }
    }

    /// Rolls back nodes completed since `index` and their registrations
    /// before repeating prepaint. Otherwise a second pass would add them
    /// again, leaving stale nodes in the tree or triggering a debug panic.
    pub(crate) fn truncate_nodes(&mut self, index: usize) {
        if !self.is_active() || index >= self.nodes.all_nodes.len() {
            return;
        }
        // The top-level nodes being removed are children of the current node.
        let top = self.nodes.depths[index..]
            .iter()
            .copied()
            .min()
            .unwrap_or_default();
        let mut tops = FxHashSet::default();
        for ((id, _), depth) in self.nodes.all_nodes[index..]
            .iter()
            .zip(&self.nodes.depths[index..])
        {
            self.nodes.seen_ids.remove(id);
            self.focus_ids.remove(id);
            self.node_bounds.remove(id);
            #[cfg(debug_assertions)]
            self.nodes.node_info.remove(id);
            if self.nodes.focus == Some(*id) {
                self.nodes.focus = None;
            }
            if self.nodes.active_descendant == Some(*id) {
                self.nodes.active_descendant = None;
            }
            if *depth == top {
                tops.insert(*id);
            }
        }
        if let Some(parent) = self.nodes.nodes_stack.last_mut() {
            let children = parent
                .children()
                .iter()
                .copied()
                .filter(|child| !tops.contains(child))
                .collect::<Vec<_>>();
            parent.set_children(children);
        }
        self.nodes.all_nodes.truncate(index);
        self.nodes.depths.truncate(index);
        while let Some(text) = self.texts.pop_if(|text| text.index >= index) {
            if let Some(number) = self.text_counts.get_mut(&text.place) {
                *number -= 1;
            }
        }
    }

    /// Moves the listeners in `range` from the previous frame into this one
    /// when reusing a cached view.
    pub(crate) fn reuse_listeners(&mut self, range: Range<usize>) {
        if !self.is_active() || range.is_empty() {
            return;
        }
        let Some(listeners) = self.previous.action_listeners.get_mut(range.clone()) else {
            log::error!(
                "a11y: a reused view's listeners {range:?} are missing from the previous frame"
            );
            return;
        };
        // Keep empty slots so positions still match the frame's indices.
        self.action_listeners
            .extend(listeners.iter_mut().map(|listener| A11yListener {
                node_id: listener.node_id,
                action: listener.action,
                listener: listener.listener.take(),
            }));
    }

    /// Removes the listeners for `action` on `node_id` and returns them with
    /// their original positions.
    pub(crate) fn take_action_listeners(
        &mut self,
        node_id: NodeId,
        action: Action,
    ) -> Vec<(usize, A11yActionListener)> {
        self.action_listeners
            .iter_mut()
            .enumerate()
            .filter(|(_, entry)| entry.node_id == node_id && entry.action == action)
            .filter_map(|(ix, entry)| Some((ix, entry.listener.take()?)))
            .collect()
    }

    /// Puts back listeners taken out by [`Self::take_action_listeners`].
    pub(crate) fn restore_action_listeners(&mut self, listeners: Vec<(usize, A11yActionListener)>) {
        for (ix, listener) in listeners {
            if let Some(entry) = self.action_listeners.get_mut(ix) {
                entry.listener = Some(listener);
            }
        }
    }

    /// Finalize the tree and produce a [`TreeUpdate`] for the platform adapter.
    pub(crate) fn end_frame(&mut self, frame: debug::FrameDebugInfo) -> TreeUpdate {
        let update = self.nodes.finalize();
        self.debug.capture(
            &update,
            self.nodes.focus,
            self.nodes.active_descendant,
            self.window_title.as_ref(),
            frame,
        );
        #[cfg(debug_assertions)]
        self.debug.capture_node_info(&self.nodes.node_info);
        update
    }

    pub(crate) fn debug_tree_json(&self) -> Option<String> {
        self.debug.to_json()
    }

    /// Requests accessibility as the platform's activation callback would.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn activate_for_test(&self) {
        self.active_flag.store(true, Ordering::SeqCst);
    }

    /// The tree the last frame sent to the platform adapter.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn last_tree_for_test(&self) -> Option<&TreeUpdate> {
        self.debug.last_tree_update().filter(|_| self.is_active())
    }
}

/// Builder API for synthetic children. See the docs for
/// [`Element::a11y_synthetic_children`].
pub struct A11ySubtreeBuilder<'a> {
    parent_id: NodeId,
    nodes: &'a mut A11yNodeBuilder,
    /// Provenance of the real element whose `a11y_synthetic_children` is
    /// running.
    #[cfg(debug_assertions)]
    creator: debug::NodeCreator,
}

impl<'a> A11ySubtreeBuilder<'a> {
    pub(crate) fn new(parent_id: NodeId, nodes: &'a mut A11yNodeBuilder) -> Self {
        Self {
            parent_id,
            nodes,
            #[cfg(debug_assertions)]
            creator: debug::NodeCreator::default(),
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn with_creator(mut self, creator: debug::NodeCreator) -> Self {
        self.creator = creator;
        self
    }

    /// Derive a [`NodeId`] for a synthetic child.
    ///
    /// The generated ID is based on the hash of `key`, as well as the parent's
    /// ID. This means that `key`s must be unique within the same
    /// [`Element::a11y_synthetic_children`] call, but may be duplicated across
    /// different calls.
    pub fn synthetic_node_id(&self, key: impl Hash) -> NodeId {
        let mut hasher = std::hash::DefaultHasher::default();
        self.parent_id.0.hash(&mut hasher);
        key.hash(&mut hasher);
        NodeId(hasher.finish())
    }

    /// Append a synthetic leaf node as a child of this element's node.
    ///
    /// Returns `false` if a node with this id is already present in the tree,
    /// in which case the node is discarded.
    pub fn push_child(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        let pushed = self.nodes.push_leaf(id, node);
        #[cfg(debug_assertions)]
        if pushed {
            self.nodes.record_node_info(
                id,
                debug::NodeDebugInfo {
                    synthetic: true,
                    view: self.creator.view,
                    element_id: self.creator.element_id.clone(),
                    source_location: self.creator.source_location,
                },
            );
        }
        pushed
    }

    /// A mutable reference to the parent node.
    pub fn parent_node(&mut self) -> &mut accesskit::Node {
        self.nodes
            .current_node_mut()
            .expect("A11ySubtreeBuilder exists only while its element's node is on the stack")
    }
}

/// Returns whether a screen reader reads the name or value of a node with this role instead of
/// what's inside it. A dialog or a list has a name too, and its contents are read as well.
fn replaces_its_contents(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::Cell
            | Role::CheckBox
            | Role::ColorWell
            | Role::ColumnHeader
            | Role::ComboBox
            | Role::DateInput
            | Role::DateTimeInput
            | Role::DefaultButton
            | Role::DisclosureTriangle
            | Role::EditableComboBox
            | Role::EmailInput
            | Role::GridCell
            | Role::Heading
            | Role::Image
            | Role::Label
            | Role::Link
            | Role::ListBoxOption
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::MenuListOption
            | Role::Meter
            | Role::MonthInput
            | Role::MultilineTextInput
            | Role::NumberInput
            | Role::Paragraph
            | Role::PasswordInput
            | Role::PhoneNumberInput
            | Role::ProgressIndicator
            | Role::RadioButton
            | Role::RowHeader
            | Role::SearchInput
            | Role::Slider
            | Role::SpinButton
            | Role::Switch
            | Role::Tab
            | Role::TextInput
            | Role::TextRun
            | Role::TimeInput
            | Role::Tooltip
            | Role::TreeItem
            | Role::UrlInput
            | Role::WeekInput
    )
}

pub(crate) struct A11yNodeBuilder {
    ids_stack: SmallVec<[NodeId; 16]>,
    nodes_stack: SmallVec<[accesskit::Node; 16]>,
    /// This is the exact type required by accesskit, so we can't just make it a
    /// `HashMap<NodeId, Node>` to remove the need for `seen_ids`
    all_nodes: Vec<(NodeId, accesskit::Node)>,
    /// Number of ancestors of each node in `all_nodes`. The window is the
    /// root.
    depths: Vec<usize>,
    seen_ids: FxHashSet<NodeId>,
    /// The number of nodes around the outermost one being built whose name or value stands for
    /// what's inside it.
    named_depth: Option<usize>,
    /// The node that GPUI considers focused. Note that this may be different to
    /// what is reported to accesskit - see [`Self::active_descendant`]
    focus: Option<NodeId>,
    /// If a node calls `.aria_active_descendant()`, AND an ancestor is focused,
    /// override it as the focused node. This supports the "active descendant"
    /// pattern, which allows a focused container to act as if a descendant is
    /// focused.
    active_descendant: Option<NodeId>,
    #[cfg(debug_assertions)]
    node_info: FxHashMap<NodeId, debug::NodeDebugInfo>,
}

impl A11yNodeBuilder {
    fn new() -> Self {
        Self {
            ids_stack: SmallVec::new(),
            nodes_stack: SmallVec::new(),
            all_nodes: Vec::new(),
            depths: Vec::new(),
            seen_ids: FxHashSet::default(),
            named_depth: None,
            focus: None,
            active_descendant: None,
            #[cfg(debug_assertions)]
            node_info: FxHashMap::default(),
        }
    }

    /// Records provenance for a node already pushed this frame. Debug builds only.
    #[cfg(debug_assertions)]
    pub(crate) fn record_node_info(&mut self, id: NodeId, info: debug::NodeDebugInfo) {
        self.node_info.insert(id, info);
    }

    #[must_use]
    fn can_push(&mut self, id: NodeId) -> bool {
        debug_assert!(!self.ids_stack.is_empty(), "node pushed before push_root");

        if !self.seen_ids.insert(id) {
            debug_assert!(
                false,
                "Duplicate a11y node id: {id:?}. In a release build, this node would be silently discarded from the a11y tree."
            );
            return false;
        }

        true
    }

    /// Push a new node onto the stack. It becomes a child of the current
    /// top-of-stack node.
    ///
    /// Returns `true` if the node was successfully pushed.
    pub(crate) fn push(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        if !self.can_push(id) {
            return false;
        }

        if let Some(parent) = self.nodes_stack.last_mut() {
            parent.push_child(id);
        }
        if self.named_depth.is_none()
            && replaces_its_contents(node.role())
            && (node.label().is_some() || node.value().is_some())
        {
            self.named_depth = Some(self.ids_stack.len());
        }
        self.ids_stack.push(id);
        self.nodes_stack.push(node);
        true
    }

    /// Add a leaf node as a child of the current top-of-stack node, without
    /// pushing it onto the stack. Semantically equivalent to a [`Self::push`]
    /// followed by a [`Self::pop`].
    ///
    /// Returns `true` if the node was successfully pushed.
    pub(crate) fn push_leaf(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        if !self.can_push(id) {
            return false;
        }

        if let Some(parent) = self.nodes_stack.last_mut() {
            parent.push_child(id);
        }
        self.depths.push(self.ids_stack.len());
        self.all_nodes.push((id, node));
        true
    }

    pub(crate) fn current_node_mut(&mut self) -> Option<&mut accesskit::Node> {
        self.nodes_stack.last_mut()
    }

    /// Pop the current node off the stack and finalize it into the all_nodes
    /// list.
    pub(crate) fn pop(&mut self) {
        debug_assert!(self.ids_stack.len() > 1, "pop would remove the root node");

        if let (Some(id), Some(node)) = (self.ids_stack.pop(), self.nodes_stack.pop()) {
            self.depths.push(self.ids_stack.len());
            self.all_nodes.push((id, node));
        }
        if self.named_depth == Some(self.ids_stack.len()) {
            self.named_depth = None;
        }
    }

    /// Push the root node to start a new frame.
    fn begin_frame(&mut self, window_title: Option<&SharedString>) {
        self.all_nodes.clear();
        self.depths.clear();
        self.ids_stack.clear();
        self.nodes_stack.clear();
        self.seen_ids.clear();
        self.named_depth = None;
        #[cfg(debug_assertions)]
        self.node_info.clear();
        let mut root_node = accesskit::Node::new(accesskit::Role::Window);
        if let Some(title) = window_title {
            root_node.set_label(title.to_string());
        }

        self.ids_stack.push(ROOT_NODE_ID);
        self.nodes_stack.push(root_node);
        self.focus = None;
        self.active_descendant = None;
    }

    /// Returns whether a node with the given ID has been pushed in this frame.
    pub(crate) fn has_node(&self, id: NodeId) -> bool {
        id == ROOT_NODE_ID || self.seen_ids.contains(&id)
    }

    /// Returns whether `id` is the node currently reported as focused.
    pub(crate) fn node_is_focused(&self, id: NodeId) -> bool {
        self.focus == Some(id)
    }

    pub(crate) fn focus_is_ancestor_of_current(&self) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };

        // The current node is on top of the stack; everything below it is an
        // ancestor.
        let ancestor_count = self.ids_stack.len().saturating_sub(1);
        self.ids_stack[..ancestor_count].contains(&focus)
    }

    pub(crate) fn set_active_descendant(&mut self, id: NodeId) {
        if self
            .active_descendant
            .is_some_and(|existing| existing != id)
        {
            if cfg!(debug_assertions) {
                panic!("active descendant claimed by multiple nodes in one frame");
            } else {
                log::warn!(
                    "a11y: multiple nodes claimed the active descendant this frame; \
                     using last-wins ({id:?})"
                );
            }
        }
        self.active_descendant = Some(id);
    }

    pub(crate) fn set_focus(&mut self, id: NodeId) {
        if self.focus.is_some() {
            if cfg!(debug_assertions) {
                panic!("set_focus called more than once in a single frame");
            } else {
                log::warn!(
                    "a11y: set_focus called more than once in a single frame; \
                     using last-wins ({id:?})"
                );
            }
        }
        self.focus = Some(id);
    }

    fn finalize(&mut self) -> TreeUpdate {
        // Stack should contain only the root node
        debug_assert_eq!(self.ids_stack.len(), 1);
        debug_assert_eq!(self.ids_stack[0], ROOT_NODE_ID);

        if self.ids_stack.len() != 1 {
            log::error!(
                "a11y: Stack imbalance at end of frame: expected 1 (root), got {}. \
                 Some elements may have pushed without popping.",
                self.ids_stack.len()
            );
        }

        // Pop remaining nodes (should just be the root).
        while !self.ids_stack.is_empty() {
            if let (Some(id), Some(node)) = (self.ids_stack.pop(), self.nodes_stack.pop()) {
                self.depths.push(self.ids_stack.len());
                self.all_nodes.push((id, node));
            }
        }

        let focus = match self.active_descendant {
            Some(id) if self.has_node(id) => id,
            Some(id) => {
                if cfg!(debug_assertions) {
                    panic!("active_descendant set to {id:?}, which is not in the tree");
                } else {
                    log::warn!("active_descendant set to {id:?}, which is not in the tree");
                    self.focus.unwrap_or(ROOT_NODE_ID)
                }
            }

            _ => self.focus.unwrap_or(ROOT_NODE_ID),
        };

        // The nodes stay for the cached views that the next frame reuses.
        let nodes = self.all_nodes.clone();
        let update = TreeUpdate {
            nodes,
            tree: Some(accesskit::Tree::new(ROOT_NODE_ID)),
            tree_id: accesskit::TreeId::ROOT,
            focus,
        };

        Self::repair_tree_update(update)
    }

    /// Accesskit panics on invalid [`TreeUpdate`]s. This function defensively
    /// checks invariants that accesskit panics on, and tries to fix them.
    fn repair_tree_update(mut update: TreeUpdate) -> TreeUpdate {
        let node_ids: FxHashSet<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();

        // Focus must point to a node in the tree.
        if !node_ids.contains(&update.focus) {
            log::error!(
                "a11y: Focused node {:?} is not in the tree ({} nodes). \
                 Falling back to root. This is a bug in the a11y tree builder.",
                update.focus,
                update.nodes.len()
            );
            update.focus = ROOT_NODE_ID;
        }

        // Every child reference must point to a node in the update.
        for (id, node) in &mut update.nodes {
            let has_invalid_child = node
                .children()
                .iter()
                .any(|child_id| !node_ids.contains(child_id));
            if has_invalid_child {
                let children = node.children();
                let invalid_count = children
                    .iter()
                    .filter(|child_id| !node_ids.contains(child_id))
                    .count();
                log::error!(
                    "a11y: Node {:?} references {} children not present in the tree. \
                     Stripping invalid child references.",
                    id,
                    invalid_count
                );
                let valid: Vec<NodeId> = children
                    .iter()
                    .copied()
                    .filter(|child_id| node_ids.contains(child_id))
                    .collect();
                node.set_children(valid);
            }
        }

        update
    }
}

#[cfg(test)]
mod tests {
    // Import specific items rather than glob-importing `super`, which would pull
    // in gpui's own `test` attribute macro and shadow the standard one.
    use super::{A11y, A11yNodeBuilder, ROOT_NODE_ID};
    use crate::FocusId;
    use accesskit::{NodeId, Role};
    use std::sync::{Arc, atomic::AtomicBool};

    fn test_node() -> accesskit::Node {
        accesskit::Node::new(Role::GenericContainer)
    }

    fn new_builder() -> A11yNodeBuilder {
        let mut builder = A11yNodeBuilder::new();
        builder.begin_frame(None);
        builder
    }

    fn new_a11y() -> A11y {
        let mut a11y = A11y::new(Arc::new(AtomicBool::new(true)), false, None);
        a11y.begin_frame(1);
        a11y
    }

    #[test]
    fn accessibility_enabled_is_independent_of_activation() {
        for force_disabled in [false, true] {
            for active in [false, true] {
                let mut a11y = A11y::new(Arc::new(AtomicBool::new(active)), force_disabled, None);
                a11y.sync_active_flag();

                assert_eq!(a11y.is_enabled(), !force_disabled);
                assert_eq!(a11y.is_active(), !force_disabled && active);
            }
        }
    }

    #[test]
    fn active_descendant_honored_when_container_focused() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let item = NodeId(2);

        assert!(builder.push(container, test_node()));
        builder.set_focus(container);
        assert!(builder.push(item, test_node()));

        // The item is on top of the stack; the focused container is its
        // ancestor, so the claim is honored.
        assert!(builder.focus_is_ancestor_of_current());
        builder.set_active_descendant(item);

        builder.pop(); // item
        builder.pop(); // container
        let update = builder.finalize();
        assert_eq!(update.focus, item);
    }

    #[test]
    fn active_descendant_honored_for_deep_descendant() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let group = NodeId(2);
        let item = NodeId(3);

        assert!(builder.push(container, test_node()));
        builder.set_focus(container);
        assert!(builder.push(group, test_node()));
        assert!(builder.push(item, test_node()));

        // The item is a grandchild of the focused container; depth doesn't
        // matter, the focused ancestor is still on the stack.
        assert!(builder.focus_is_ancestor_of_current());
        builder.set_active_descendant(item);

        builder.pop(); // item
        builder.pop(); // group
        builder.pop(); // container
        let update = builder.finalize();
        assert_eq!(update.focus, item);
    }

    #[test]
    fn active_descendant_ignored_when_focus_in_other_subtree() {
        let mut builder = new_builder();
        let focused_container = NodeId(1);
        let focused_leaf = NodeId(2);
        let other_container = NodeId(3);
        let other_item = NodeId(4);

        // First subtree holds real focus.
        assert!(builder.push(focused_container, test_node()));
        assert!(builder.push(focused_leaf, test_node()));
        builder.set_focus(focused_leaf);
        builder.pop(); // focused_leaf
        builder.pop(); // focused_container

        // Second subtree: its item would claim the active descendant, but the
        // focus is not on any of its ancestors, so the gate rejects it.
        assert!(builder.push(other_container, test_node()));
        assert!(builder.push(other_item, test_node()));
        assert!(!builder.focus_is_ancestor_of_current());
        builder.pop(); // other_item
        builder.pop(); // other_container

        let update = builder.finalize();
        assert_eq!(update.focus, focused_leaf);
    }

    #[test]
    fn active_descendant_ignored_when_nothing_focused() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let item = NodeId(2);

        assert!(builder.push(container, test_node()));
        assert!(builder.push(item, test_node()));

        // Nothing is focused (focus defaults to the root window node), so the
        // gate rejects the claim.
        assert!(!builder.focus_is_ancestor_of_current());
        builder.pop();
        builder.pop();

        let update = builder.finalize();
        assert_eq!(update.focus, ROOT_NODE_ID);
    }

    #[test]
    fn regular_focus_used_when_no_active_descendant() {
        let mut builder = new_builder();
        let focused = NodeId(1);

        assert!(builder.push(focused, test_node()));
        builder.set_focus(focused);
        builder.pop();

        let update = builder.finalize();
        assert_eq!(update.focus, focused);
    }

    #[test]
    fn focus_is_ancestor_excludes_self_and_non_ancestors() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let item = NodeId(2);

        assert!(builder.push(container, test_node()));
        builder.set_focus(container);

        // With the focused container itself on top, it is not its own (strict)
        // ancestor, so the gate is false.
        assert!(!builder.focus_is_ancestor_of_current());

        assert!(builder.push(item, test_node()));
        // Now the focused container is a strict ancestor of the item on top.
        assert!(builder.focus_is_ancestor_of_current());

        builder.pop();
        builder.pop();
    }

    // The double-claim guard panics only in debug builds; in release it falls
    // back to last-wins with a warning.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "active descendant claimed by multiple nodes")
    )]
    fn multiple_active_descendant_claims_panic_in_debug() {
        let mut builder = new_builder();
        builder.set_active_descendant(NodeId(1));
        builder.set_active_descendant(NodeId(2));
    }

    // Setting focus twice in one frame means two elements both claimed window
    // focus; that panics in debug and falls back to last-wins in release.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "set_focus called more than once")
    )]
    fn setting_focus_twice_panics_in_debug() {
        let mut builder = new_builder();
        builder.set_focus(NodeId(1));
        builder.set_focus(NodeId(2));
    }

    // Focusing a node that was never registered as focusable is a bug: panic in
    // debug, warn in release.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "was not registered with set_focusable")
    )]
    fn set_focus_without_set_focusable() {
        let mut a11y = new_a11y();
        let node = NodeId(1);
        assert!(a11y.nodes.push(node, test_node()));
        // set_focusable was never called for `node`.
        a11y.set_focus(node);
    }

    // The focused node cannot also be its own active descendant: panic in
    // debug, warn in release.
    #[test]
    #[cfg_attr(debug_assertions, should_panic(expected = "on the focused node"))]
    fn set_active_descendant_on_focused_node() {
        let mut a11y = new_a11y();
        let node = NodeId(1);
        assert!(a11y.nodes.push(node, test_node()));
        a11y.set_focusable(node, FocusId::default());
        a11y.set_focus(node);
        a11y.set_active_descendant(node);
    }

    // Two sibling children of a focused container both claim the active
    // descendant (both pass the focus gate). The second claim is a bug: panic
    // in debug, last-wins + warn in release.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "active descendant claimed by multiple nodes")
    )]
    fn two_siblings_claiming_active_descendant() {
        let mut a11y = new_a11y();
        let container = NodeId(1);
        let first = NodeId(2);
        let second = NodeId(3);

        assert!(a11y.nodes.push(container, test_node()));
        a11y.set_focusable(container, FocusId::default());
        a11y.set_focus(container);

        assert!(a11y.nodes.push(first, test_node()));
        a11y.set_active_descendant(first);
        a11y.nodes.pop(); // first

        assert!(a11y.nodes.push(second, test_node()));
        a11y.set_active_descendant(second);
        a11y.nodes.pop(); // second

        a11y.nodes.pop(); // container
    }

    /// The ids of a node's children, in order.
    fn children_of(update: &accesskit::TreeUpdate, id: NodeId) -> Vec<NodeId> {
        let (_, node) = update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .unwrap();
        node.children().to_vec()
    }

    // Checks that a reused view's nodes go under the current node and that
    // the copy can be reused too.
    #[test]
    fn reused_nodes_land_under_the_node_being_built() {
        let mut a11y = new_a11y();
        a11y.sync_active_flag();
        let (outer, view, child, leaf, sibling) =
            (NodeId(1), NodeId(2), NodeId(3), NodeId(4), NodeId(5));

        // Frame 1 draws the view and its sibling directly under the window.
        // The view contains a child and a leaf.
        a11y.begin_frame(1);
        let start = a11y.node_index();
        assert!(a11y.nodes.push(view, test_node()));
        assert!(a11y.nodes.push(child, test_node()));
        a11y.nodes.pop();
        assert!(a11y.nodes.push_leaf(leaf, test_node()));
        a11y.nodes.pop();
        let range = start..a11y.node_index();
        assert!(a11y.nodes.push_leaf(sibling, test_node()));
        a11y.end_frame(Default::default());

        // Frame 2 reuses the view one level deeper under another node.
        a11y.begin_frame(2);
        assert!(a11y.can_reuse_views(2));
        assert!(a11y.nodes.push(outer, test_node()));
        let start = a11y.node_index();
        a11y.reuse_nodes(range);
        let range = start..a11y.node_index();
        a11y.nodes.pop();
        let update = a11y.end_frame(Default::default());
        assert_eq!(children_of(&update, ROOT_NODE_ID), [outer]);
        assert_eq!(children_of(&update, outer), [view]);
        assert_eq!(children_of(&update, view), [child, leaf]);
        let ids: Vec<_> = update.nodes.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, [child, leaf, view, outer, ROOT_NODE_ID]);

        // Frame 3 reuses just the copied range directly under the window.
        a11y.begin_frame(3);
        a11y.reuse_nodes(range);
        let update = a11y.end_frame(Default::default());
        assert_eq!(children_of(&update, ROOT_NODE_ID), [view]);
        assert_eq!(children_of(&update, view), [child, leaf]);
        assert!(!update.nodes.iter().any(|(id, _)| *id == outer));

        // A frame that skipped building the tree has nothing to reuse.
        assert!(!a11y.can_reuse_views(5));
    }

    // Node A is focused; node C (a child of the unfocused node B) claims the
    // active descendant. The final tree must still report A as focused.
    #[test]
    fn active_descendant_in_unfocused_subtree_keeps_real_focus() {
        let mut a11y = new_a11y();
        let a = NodeId(1);
        let b = NodeId(2);
        let c = NodeId(3);

        assert!(a11y.nodes.push(a, test_node()));
        a11y.set_focusable(a, FocusId::default());
        a11y.set_focus(a);
        a11y.nodes.pop(); // a

        assert!(a11y.nodes.push(b, test_node()));
        assert!(a11y.nodes.push(c, test_node()));
        a11y.set_active_descendant(c);
        a11y.nodes.pop(); // c
        a11y.nodes.pop(); // b

        let update = a11y.end_frame(Default::default());
        assert_eq!(update.focus, a);
    }
}
