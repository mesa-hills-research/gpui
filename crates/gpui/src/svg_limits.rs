//! Keeps the memory, the stack, and the time that an SVG takes within limits.
//!
//! usvg limits the elements of a document, and resvg the size of a layer. An element that others
//! refer to is converted and drawn once for each of them, and layers can be inside each other. This
//! adds them up. The document is measured before usvg converts it, and the result again before resvg
//! draws it.

use std::borrow::Cow;
use std::io::Read as _;
use std::sync::atomic::{AtomicU64, Ordering};

use collections::{FxHashMap, FxHashSet};
use smallvec::SmallVec;
use usvg::roxmltree;

/// What usvg returns for a document with too many elements.
pub(crate) const TOO_LARGE: usvg::Error = usvg::Error::ElementsLimitReached;

/// The most elements to convert, as in usvg itself. It counts those of a document, and this counts
/// them again each time something refers to them. Long texts and attributes count as several.
const MAX_ELEMENTS: u64 = 1_000_000;

/// The most elements to go through after the conversion. usvg goes through all of them four times, and
/// through a pattern at each shape that has it.
const MAX_VISITS: f64 = 2e7;

/// The most levels of elements inside each other, references included. Real drawings have a few
/// dozen at most. A web page can't have a larger stack than it starts with.
pub(crate) const MAX_LEVELS: usize = if cfg!(target_family = "wasm") {
    64
} else {
    256
};

/// The most attributes of one element. The parser compares each with all the others.
const MAX_ATTRIBUTES: usize = 1024;

/// The most comparisons of an element with the selector of a CSS rule.
const MAX_SELECTOR_TESTS: f64 = 1e8;

/// The most work to draw a picture, in filled pixels. That's a few seconds.
const MAX_WORK: f64 = 8e9;

/// What a document and the SVGs in it may still take.
pub(crate) struct Budget {
    pub(crate) max_bytes: usize,
    text: AtomicU64,
    elements: AtomicU64,
}

impl Budget {
    pub(crate) fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            text: AtomicU64::new(max_bytes as u64),
            elements: AtomicU64::new(MAX_ELEMENTS),
        }
    }
}

fn take(from: &AtomicU64, amount: u64) -> Result<(), usvg::Error> {
    // Newer Rust renames `fetch_update` to `try_update`. The old name still builds on the older compilers
    // that this crate supports.
    #[allow(deprecated)]
    let taken = from.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
        left.checked_sub(amount)
    });
    taken.map(drop).map_err(|_| TOO_LARGE)
}

/// Returns the text of an SVG, unpacked if it's compressed.
pub(crate) fn read<'a>(bytes: &'a [u8], budget: &Budget) -> Result<Cow<'a, str>, usvg::Error> {
    let mut unpacked = Vec::new();
    let is_packed = bytes.starts_with(&[0x1f, 0x8b]);
    if is_packed {
        let left = budget.text.load(Ordering::Relaxed);
        flate2::read::GzDecoder::new(bytes)
            .take(left.saturating_add(1))
            .read_to_end(&mut unpacked)
            .map_err(|_| usvg::Error::MalformedGZip)?;
    }
    let length = if is_packed {
        unpacked.len()
    } else {
        bytes.len()
    };
    take(&budget.text, length as u64)?;
    if is_packed {
        String::from_utf8(unpacked).ok().map(Cow::Owned)
    } else {
        std::str::from_utf8(bytes).ok().map(Cow::Borrowed)
    }
    .ok_or(usvg::Error::NotAnUtf8Str)
}

/// What an XML document adds up to, read without parsing it.
#[derive(Debug, Default, PartialEq)]
struct Outline {
    elements: usize,
    levels: usize,
    attributes: usize,
    /// The most attributes of one element.
    element_attributes: usize,
    /// References to entities that the document defines, outside of the definitions.
    references: usize,
    /// The part of the document that defines entities.
    definitions: std::ops::Range<usize>,
}

/// Returns the outline of `text`. It's right for well-formed documents, and others fail to parse.
fn outline(text: &str) -> Outline {
    let bytes = text.as_bytes();
    let mut outline = Outline::default();
    let mut levels = 0usize;
    let mut position = 0;
    // Returns where the part that starts with `open` at `start` ends.
    let after = |start: usize, open: &str, close: &str| {
        let start = start + open.len();
        let end = text[start..].find(close);
        end.map_or(text.len(), |at| start + at + close.len())
    };
    while let Some(at) = bytes[position..]
        .iter()
        .position(|byte| matches!(byte, b'<' | b'&'))
    {
        let start = position + at;
        let rest = &bytes[start..];
        position = if rest[0] == b'&' {
            outline.references += is_entity_reference(rest) as usize;
            start + 1
        } else if rest.starts_with(b"<!--") {
            after(start, "<!--", "-->")
        } else if rest.starts_with(b"<![CDATA[") {
            after(start, "<![CDATA[", "]]>")
        } else if rest.starts_with(b"<?") {
            after(start, "<?", "?>")
        } else if rest.starts_with(b"<!") {
            let end = definitions_end(rest).map_or(text.len(), |end| start + end);
            // There's only one in a well-formed document. Whatever is between two counts as part of
            // them, so nothing is missed.
            if outline.definitions.is_empty() {
                outline.definitions = start..end;
            }
            outline.definitions.end = end;
            end
        } else if rest.starts_with(b"</") {
            levels = levels.saturating_sub(1);
            after(start, "</", ">")
        } else {
            let mut quote = None;
            let mut attributes = 0;
            let mut end = start + 1;
            while let Some(byte) = bytes.get(end) {
                match (quote, byte) {
                    (Some(open), byte) if open == byte => quote = None,
                    (Some(_), b'&') => {
                        outline.references += is_entity_reference(&bytes[end..]) as usize;
                    }
                    (Some(_), _) => {}
                    (None, b'"' | b'\'') => {
                        quote = Some(byte);
                        attributes += 1;
                    }
                    (None, b'>') => break,
                    (None, _) => {}
                }
                end += 1;
            }
            outline.elements += 1;
            outline.attributes += attributes;
            outline.element_attributes = outline.element_attributes.max(attributes);
            outline.levels = outline.levels.max(levels + 1);
            if bytes[end - 1] != b'/' {
                levels += 1;
            }
            end
        };
    }
    outline
}

/// Returns whether `text` starts with a reference to an entity that a document has to define.
fn is_entity_reference(text: &[u8]) -> bool {
    text.starts_with(b"&")
        && ![&b"&#"[..], b"&amp;", b"&lt;", b"&gt;", b"&quot;", b"&apos;"]
            .iter()
            .any(|known| text.starts_with(known))
}

/// Returns the length of the `<!DOCTYPE …>` at the start of `text`.
fn definitions_end(text: &[u8]) -> Option<usize> {
    let mut quote = None;
    let mut is_inside = false;
    let mut comment_end = 0;
    for (at, byte) in text.iter().enumerate() {
        if at < comment_end {
            continue;
        }
        if quote.is_none() && text[at..].starts_with(b"<!--") {
            let end = text[at + 4..].windows(3).position(|end| end == b"-->")?;
            comment_end = at + 4 + end + 3;
            continue;
        }
        match (quote, byte) {
            (Some(open), byte) if open == *byte => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(*byte),
            (None, b'[') => is_inside = true,
            (None, b']') => is_inside = false,
            (None, b'>') if !is_inside => return Some(at + 1),
            (None, _) => {}
        }
    }
    None
}

/// Refuses a document that takes too much memory or stack to parse as XML. Returns the number of
/// levels of elements in it.
pub(crate) fn check_text(text: &str, budget: &Budget) -> Result<usize, usvg::Error> {
    let outline = outline(text);
    let definitions = &text[outline.definitions.clone()];
    // An entity in the text can refer to others 255 times. Each of those is at most as long as all
    // the definitions together.
    let repeats = if definitions.contains('&') { 255 } else { 1 };
    let expansions = outline.references as u64 * repeats;
    let defined_elements = definitions.matches('<').count() - definitions.matches("<!").count();
    let elements = outline.elements as u64 + expansions * defined_elements as u64;
    let defined_attributes = definitions.matches('=').count();
    let attributes = outline.attributes as u64 + expansions * defined_attributes as u64;
    // An entity can also be 10 levels deep.
    let levels = outline.levels + 10 * defined_elements;

    let parsed = (text.len() as u64)
        .saturating_add(expansions.saturating_mul(definitions.len() as u64))
        .saturating_add(elements.saturating_mul(200))
        .saturating_add(attributes.saturating_mul(80));
    if elements > MAX_ELEMENTS
        || outline.element_attributes.max(defined_attributes) > MAX_ATTRIBUTES
        || levels > MAX_LEVELS
        || parsed > (budget.max_bytes as u64).saturating_mul(2)
    {
        return Err(TOO_LARGE);
    }
    Ok(levels)
}

/// How one element makes usvg convert another.
#[derive(Clone, Copy, PartialEq)]
enum Reference {
    /// It's converted once more.
    Copy,
    /// It's converted once more for each point of a shape.
    Marker,
    /// usvg keeps the result. A shape gets a copy of it, but not of the results in it.
    Kept,
}

#[derive(Default)]
struct Element {
    /// The elements in it and those it refers to.
    edges: SmallVec<[(usize, Reference); 4]>,
    /// How many elements it counts as.
    weight: u64,
    /// The number of points of the shape, for the markers.
    points: u64,
    is_shape: bool,
    /// Whether it's a `<use>`. What it refers to inherits its paints and markers.
    is_use: bool,
}

/// The element of simplecss for a `roxmltree` node. usvg has the same.
struct CssElement<'a, 'input>(roxmltree::Node<'a, 'input>);

impl simplecss::Element for CssElement<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.0.parent_element().map(CssElement)
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.0.prev_sibling_element().map(CssElement)
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.0.tag_name().name() == name
    }

    fn attribute_matches(&self, name: &str, operator: simplecss::AttributeOperator) -> bool {
        self.0
            .attribute(name)
            .is_some_and(|value| operator.matches(value))
    }

    fn pseudo_class_matches(&self, class: simplecss::PseudoClass) -> bool {
        matches!(class, simplecss::PseudoClass::FirstChild) && self.prev_sibling_element().is_none()
    }
}

/// Returns the IDs that a value such as `url(#a) blur(2px)` refers to.
fn ids_in(value: &str) -> impl Iterator<Item = &str> {
    value.split("url(").skip(1).filter_map(|rest| {
        let id = rest.split(')').next()?;
        id.trim_matches([' ', '\t', '\r', '\n', '"', '\''])
            .strip_prefix('#')
    })
}

/// The properties that refer to another element and are inherited. usvg looks them up from a shape or
/// a text.
const INHERITED: [&str; 5] = ["fill", "stroke", "marker-start", "marker-mid", "marker-end"];

/// What an element refers to with each of the [`INHERITED`] properties.
type Paints = [SmallVec<[usize; 1]>; INHERITED.len()];

/// Returns at least the number of points in the geometry of a shape. Markers are drawn on them.
fn point_count(node: roxmltree::Node) -> u64 {
    let numbers = |attribute| {
        let mut count = 0;
        let mut in_number = false;
        for byte in node.attribute(attribute).unwrap_or_default().bytes() {
            let is_number = byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E');
            count += (is_number && !in_number) as u64;
            in_number = is_number;
        }
        count
    };
    match node.tag_name().name() {
        "path" => numbers("d") + 1,
        "polyline" | "polygon" => numbers("points") / 2 + 1,
        "line" | "rect" | "circle" | "ellipse" => 10,
        _ => 0,
    }
}

/// Returns how many elements `node` counts as. usvg parses the attributes and lays out the text each
/// time it converts the element. It keeps a few hundred bytes for an element and for a character.
fn weight(node: roxmltree::Node) -> u64 {
    let attributes = node.attributes().map(|attribute| attribute.value().len());
    let mut weight = 1 + attributes.sum::<usize>() / 256;
    weight += node.attribute("style").map_or(0, css_weight) as usize;
    if matches!(node.tag_name().name(), "text" | "tspan" | "textPath" | "a") {
        let texts = node.children().filter_map(|child| child.text());
        let characters = texts.flat_map(str::chars).filter(|c| !c.is_whitespace());
        weight += characters.count() / 2;
    }
    weight as u64
}

/// Returns how many elements it counts as to parse `css`. simplecss goes through the text up to a
/// declaration again to say where it ends, and keeps the declarations of a rule once for each of its
/// selectors.
fn css_weight(css: &str) -> u64 {
    let count = |characters: &[u8]| {
        let found = css.bytes().filter(|byte| characters.contains(byte));
        found.count() as u64
    };
    let declarations = count(b";}") + 1;
    declarations * css.len() as u64 / 4096 + declarations * count(b",") / 10
}

/// Refuses a document that converts to too much. An element counts once for each one that refers to
/// it. `levels` is what [`check_text`] returned. Returns the number of levels with what
/// elements refer to.
pub(crate) fn check_references(
    document: &roxmltree::Document,
    levels: usize,
    budget: &Budget,
) -> Result<usize, usvg::Error> {
    let nodes = document
        .descendants()
        .filter(|node| node.is_element())
        .collect::<Vec<_>>();
    let mut ids = FxHashMap::default();
    let mut css = String::new();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(id) = node.attribute("id") {
            ids.entry(id).or_insert(index);
        }
        if node.tag_name().name() == "style" {
            css.extend(node.children().filter_map(|child| child.text()));
            css.push('\n');
        }
    }
    take(&budget.elements, css_weight(&css))?;
    let css = simplecss::StyleSheet::parse(&css);
    check_selectors(&css, nodes.len(), levels)?;
    let css = css
        .rules
        .iter()
        .filter(|rule| rule.declarations.iter().any(|d| d.value.contains("url(")))
        .collect::<Vec<_>>();

    let mut elements = Vec::with_capacity(nodes.len());
    // The elements around the current one, each with its paints.
    let mut around: Vec<(roxmltree::NodeId, usize, Paints)> = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let name = node.tag_name().name();
        let parent = node.parent_element().map(|parent| parent.id());
        while around.last().is_some_and(|(id, ..)| Some(*id) != parent) {
            around.pop();
        }
        let points = point_count(*node);
        let is_text = matches!(name, "text" | "tspan" | "textPath");
        let mut element = Element {
            weight: weight(*node),
            points,
            is_shape: points > 0 || is_text,
            is_use: name == "use",
            ..Default::default()
        };
        let mut paints = Paints::default();
        // A property that's set to anything else hides the one around it.
        let mut is_set = [false; INHERITED.len()];
        let mut set = |property: &str, value: &str| {
            let targets = ids_in(value).map(|id| ids.get(id).copied());
            if matches!(property, "clip-path" | "mask" | "filter") {
                let copies = targets.flatten().map(|target| (target, Reference::Copy));
                element.edges.extend(copies);
                return;
            }
            let targets = targets.collect::<SmallVec<[_; 1]>>();
            for (slot, inherited) in INHERITED.iter().enumerate() {
                if property == *inherited || (property == "marker" && slot >= 2) {
                    is_set[slot] |= value.trim() != "inherit" && !targets.contains(&None);
                    paints[slot].extend(targets.iter().copied().flatten());
                }
            }
        };
        for attribute in node.attributes() {
            if attribute.name() == "style" {
                take(&budget.elements, css_weight(attribute.value()))?;
                for declaration in simplecss::DeclarationTokenizer::from(attribute.value()) {
                    set(declaration.name, declaration.value);
                }
            } else {
                set(attribute.name(), attribute.value());
            }
        }
        for rule in &css {
            if rule.selector.matches(&CssElement(*node)) {
                for declaration in &rule.declarations {
                    set(declaration.name, declaration.value);
                }
            }
        }
        if let Some((_, parent, inherited)) = around.last() {
            for slot in 0..INHERITED.len() {
                if !is_set[slot] {
                    paints[slot].extend(inherited[slot].iter().copied());
                }
            }
            let parent: &mut Element = &mut elements[*parent];
            parent.edges.push((index, Reference::Copy));
        }

        if element.is_shape || element.is_use {
            for (slot, targets) in paints.iter().enumerate() {
                let reference = if slot >= 2 {
                    Reference::Marker
                } else {
                    Reference::Kept
                };
                let edges = targets.iter().map(|target| (*target, reference));
                element.edges.extend(edges);
            }
        }
        if matches!(name, "use" | "feImage" | "pattern" | "filter" | "textPath") {
            let targets = node
                .attributes()
                .filter(|attribute| attribute.name() == "href")
                .filter_map(|attribute| ids.get(attribute.value().trim().strip_prefix('#')?));
            let copies = targets.map(|target| (*target, Reference::Copy));
            element.edges.extend(copies);
        }
        elements.push(element);
        around.push((node.id(), index, paints));
    }

    let totals = add_up(&elements);
    // A conversion from an infinite number gives the largest there is.
    take(&budget.elements, totals.copies as u64)?;
    if totals.visits > MAX_VISITS || totals.levels > MAX_LEVELS {
        return Err(TOO_LARGE);
    }
    Ok(totals.levels)
}

/// Refuses style sheets that take too long to apply. usvg tests every rule on every element, and each
/// part of a selector such as `a b c` on the elements around it.
fn check_selectors(
    css: &simplecss::StyleSheet,
    elements: usize,
    levels: usize,
) -> Result<(), usvg::Error> {
    let tests = css.rules.iter().map(|rule| {
        let selector = rule.selector.to_string();
        let ancestors = selector.split_whitespace().count().saturating_sub(1);
        (levels.max(2) as f64).powi(ancestors.min(100) as i32)
    });
    if tests.sum::<f64>() * elements as f64 > MAX_SELECTOR_TESTS {
        return Err(TOO_LARGE);
    }
    Ok(())
}

struct Totals {
    /// How many elements usvg converts, at most.
    copies: f64,
    visits: f64,
    levels: usize,
}

/// Adds up the elements that usvg converts for the whole document.
///
/// Elements that refer to each other in a circle are taken as one group. usvg ignores one of the
/// references, and which one doesn't matter here. The group is as deep as it has elements, and it's
/// converted at most as often as all of its references together allow.
fn add_up(elements: &[Element]) -> Totals {
    #[derive(Clone, Copy, Default)]
    struct Sum {
        copies: f64,
        /// The same without the results that usvg keeps.
        own: f64,
        visits: f64,
        shapes: f64,
        points: f64,
        levels: usize,
    }
    let groups = circles(elements);
    let mut sums = vec![Sum::default(); elements.len()];
    for group in &groups {
        let members = group.iter().copied().collect::<FxHashSet<_>>();
        let mut sum = Sum::default();
        let mut inside = 1.;
        for index in group {
            let element = &elements[*index];
            let mut points = element.points as f64;
            let mut shapes = element.is_shape as u8 as f64;
            for (target, reference) in &element.edges {
                if *reference == Reference::Copy {
                    points += sums[*target].points;
                    shapes += sums[*target].shapes;
                }
            }
            let weight = element.weight as f64;
            let (mut copies, mut own, mut visits) = (weight, weight, 1.);
            let mut references = 1.;
            let (mut contents, mut paints) = (0, 0);
            for (target, reference) in &element.edges {
                let target_sum = sums[*target];
                let is_kept = *reference == Reference::Kept;
                let times = match reference {
                    Reference::Copy => 1.,
                    Reference::Marker => points,
                    Reference::Kept => shapes,
                };
                let deepest = match reference {
                    Reference::Copy => &mut contents,
                    _ => &mut paints,
                };
                *deepest = target_sum.levels.max(*deepest);
                if members.contains(target) {
                    references += times;
                    continue;
                }
                visits += times * target_sum.visits;
                if is_kept {
                    copies += times * target_sum.own;
                } else {
                    copies += times * target_sum.copies;
                    own += times * target_sum.own;
                }
            }
            sum.copies += copies;
            sum.own += own;
            sum.visits += visits;
            sum.shapes += shapes;
            sum.points += points;
            inside *= references;
            // The paints of a `<use>` are converted for the shapes at the bottom of what it draws.
            sum.levels = sum.levels.max(if element.is_use {
                contents + paints
            } else {
                contents.max(paints)
            });
        }
        if group.len() > 1 {
            sum.copies *= inside;
            sum.own *= inside;
            sum.visits *= inside;
            sum.shapes *= inside;
            sum.points *= inside;
        }
        sum.levels += group.len();
        for index in group {
            sums[*index] = sum;
        }
    }
    let root = sums.first().copied().unwrap_or_default();
    Totals {
        copies: root.copies,
        visits: root.visits,
        levels: sums.iter().map(|sum| sum.levels).max().unwrap_or_default(),
    }
}

/// Returns the groups of elements that refer to each other in a circle, and every other element as
/// a group of its own. Each group comes after those it refers to. This is Tarjan's algorithm,
/// without recursion.
fn circles(elements: &[Element]) -> Vec<Vec<usize>> {
    const UNSEEN: usize = usize::MAX;
    let mut order = vec![UNSEEN; elements.len()];
    let mut lowest = vec![0; elements.len()];
    let mut is_open = vec![false; elements.len()];
    let mut open = Vec::new();
    let mut groups = Vec::new();
    let mut seen = 0;
    let mut path: Vec<(usize, usize)> = Vec::new();
    for start in 0..elements.len() {
        if order[start] != UNSEEN {
            continue;
        }
        path.push((start, 0));
        while let Some((index, edge)) = path.last_mut() {
            let index = *index;
            if *edge == 0 {
                order[index] = seen;
                lowest[index] = seen;
                seen += 1;
                open.push(index);
                is_open[index] = true;
            }
            if let Some((target, _)) = elements[index].edges.get(*edge) {
                *edge += 1;
                if order[*target] == UNSEEN {
                    path.push((*target, 0));
                } else if is_open[*target] {
                    lowest[index] = lowest[index].min(order[*target]);
                }
                continue;
            }
            path.pop();
            if let Some((parent, _)) = path.last() {
                lowest[*parent] = lowest[*parent].min(lowest[index]);
            }
            if lowest[index] == order[index] {
                let mut group = Vec::new();
                while let Some(member) = open.pop() {
                    is_open[member] = false;
                    group.push(member);
                    if member == index {
                        break;
                    }
                }
                groups.push(group);
            }
        }
    }
    groups
}

/// Returns the size in the header of a picture in an SVG, or `None` if there's none.
pub(crate) fn raster_size(picture: &usvg::ImageKind) -> Option<(u32, u32)> {
    let (bytes, format) = match picture {
        usvg::ImageKind::JPEG(bytes) => (bytes, image::ImageFormat::Jpeg),
        usvg::ImageKind::PNG(bytes) => (bytes, image::ImageFormat::Png),
        usvg::ImageKind::GIF(bytes) => (bytes, image::ImageFormat::Gif),
        usvg::ImageKind::WEBP(bytes) => (bytes, image::ImageFormat::WebP),
        usvg::ImageKind::SVG(_) => return None,
    };
    image::ImageReader::with_format(std::io::Cursor::new(bytes.as_slice()), format)
        .into_dimensions()
        .ok()
}

/// Why an SVG isn't drawn at a size.
#[derive(Debug, PartialEq)]
pub(crate) enum Excess {
    Memory,
    Work,
}

/// Refuses to draw `tree` if its layers, masks, patterns, and pictures take more than `max_bytes`
/// at a time, or if drawing takes too long. It goes through the tree as resvg does.
pub(crate) fn check_drawing(
    tree: &usvg::Tree,
    width: f32,
    height: f32,
    max_bytes: usize,
) -> Result<(), Excess> {
    let pixels = width as f64 * height as f64;
    let mut drawing = Drawing {
        work: 0.,
        max_pixels: max_bytes as f64 / 4.,
        max_filter: 25. * pixels,
    };
    let scale = Scale {
        x: (width / tree.size().width()) as f64,
        y: (height / tree.size().height()) as f64,
    };
    drawing.group(tree.root(), scale, pixels, 0.)
}

#[derive(Clone, Copy)]
struct Scale {
    x: f64,
    y: f64,
}

impl Scale {
    fn then(self, transform: usvg::Transform) -> Self {
        let (x, y) = transform.get_scale();
        // A turned element can take the larger of both scales on either axis.
        let is_turned = transform.kx != 0. || transform.ky != 0.;
        let larger = self.x.max(self.y);
        let (own_x, own_y) = if is_turned {
            (larger, larger)
        } else {
            (self.x, self.y)
        };
        Self {
            x: own_x * x as f64,
            y: own_y * y as f64,
        }
    }

    fn area(self, width: f32, height: f32) -> f64 {
        (width as f64 * self.x).ceil().max(1.) * (height as f64 * self.y).ceil().max(1.)
    }
}

struct Drawing {
    work: f64,
    /// The most pixels that all layers at one time may have.
    max_pixels: f64,
    /// The most pixels of a layer with a filter. resvg cuts it to 5 times the picture each way.
    max_filter: f64,
}

/// A layer without filters has 2 more pixels on each side of what's drawn on it.
const LAYER_MARGIN: f32 = 4.;

impl Drawing {
    fn add(&mut self, work: f64) -> Result<(), Excess> {
        self.work += work;
        if self.work > MAX_WORK || self.work.is_nan() {
            return Err(Excess::Work);
        }
        Ok(())
    }

    /// Returns `held` with `pixels` more, if that's not too much to hold at a time.
    fn hold(&self, held: f64, pixels: f64) -> Result<f64, Excess> {
        let held = held + pixels;
        if held > self.max_pixels || held.is_nan() {
            return Err(Excess::Memory);
        }
        Ok(held)
    }

    /// Draws a group on a layer of `space` pixels. `held` pixels are in use around it.
    fn group(
        &mut self,
        group: &usvg::Group,
        scale: Scale,
        space: f64,
        held: f64,
    ) -> Result<(), Excess> {
        let scale = scale.then(group.transform());
        if !group.should_isolate() {
            return self.children(group, scale, space, held);
        }
        let Some(bounds) = group.layer_bounding_box() else {
            return self.add(1.);
        };
        let has_filter = !group.filters().is_empty();
        let margin = if has_filter { 0. } else { LAYER_MARGIN };
        let layer = scale.area(
            bounds.width() + margin / scale.x.max(1e-6) as f32,
            bounds.height() + margin / scale.y.max(1e-6) as f32,
        );
        // Any other layer is cut to the one around it.
        let layer = layer.min(if has_filter { self.max_filter } else { space });
        let held = self.hold(held, layer)?;
        self.add(2. * layer)?;
        self.children(group, scale, layer, held)?;
        for filter in group.filters() {
            self.filter(filter, scale, layer, held)?;
        }
        if let Some(clip) = group.clip_path() {
            self.clip(clip, scale, layer, held)?;
        }
        if let Some(mask) = group.mask() {
            self.mask(mask, scale, layer, held)?;
        }
        Ok(())
    }

    fn children(
        &mut self,
        group: &usvg::Group,
        scale: Scale,
        space: f64,
        held: f64,
    ) -> Result<(), Excess> {
        for node in group.children() {
            self.add(100.)?;
            match node {
                usvg::Node::Group(group) => self.group(group, scale, space, held)?,
                usvg::Node::Path(path) => self.path(path, scale, space, held)?,
                usvg::Node::Image(image) => self.image(image, scale, space, held)?,
                usvg::Node::Text(text) => self.group(text.flattened(), scale, space, held)?,
            }
        }
        Ok(())
    }

    fn path(
        &mut self,
        path: &usvg::Path,
        scale: Scale,
        space: f64,
        held: f64,
    ) -> Result<(), Excess> {
        if !path.is_visible() {
            return Ok(());
        }
        // A segment takes some time of its own and some for each row of pixels that it crosses.
        let mut length = 0.;
        let mut outline = 0.;
        let points = path.data().points();
        for (from, to) in points.iter().zip(points.iter().skip(1)) {
            let x = (from.x as f64 - to.x as f64).abs();
            let y = (from.y as f64 - to.y as f64).abs();
            length += x + y;
            outline += 100. + 4. * (x * scale.x + y * scale.y).min(8192.);
        }
        if path.fill().is_some() {
            self.add(outline)?;
        }
        if let Some(stroke) = path.stroke() {
            self.add(3. * outline)?;
            if let Some(dashes) = stroke.dasharray() {
                let pattern = dashes.iter().map(|dash| *dash as f64).sum::<f64>();
                // tiny-skia gives up on more than a million.
                self.add(1000. * (length / pattern * dashes.len() as f64).min(1e6))?;
            }
        }
        let area = path
            .stroke_bounding_box()
            .map_or(0., |bounds| scale.area(bounds.width(), bounds.height()))
            .min(space);
        let paints = [
            path.fill().map(|fill| fill.paint()),
            path.stroke().map(|stroke| stroke.paint()),
        ];
        for paint in paints.into_iter().flatten() {
            match paint {
                usvg::Paint::Color(_) => self.add(area)?,
                usvg::Paint::LinearGradient(_) | usvg::Paint::RadialGradient(_) => {
                    self.add(4. * area)?
                }
                usvg::Paint::Pattern(pattern) => {
                    let scale = scale.then(pattern.transform());
                    let tile = scale.area(pattern.rect().width(), pattern.rect().height());
                    let held = self.hold(held, tile)?;
                    self.add(tile + 20. * area)?;
                    self.group(pattern.root(), scale, tile, held)?;
                }
            }
        }
        Ok(())
    }

    fn image(
        &mut self,
        image: &usvg::Image,
        scale: Scale,
        space: f64,
        held: f64,
    ) -> Result<(), Excess> {
        if !image.is_visible() {
            return self.add(1.);
        }
        if let usvg::ImageKind::SVG(tree) = image.kind() {
            // It's drawn on a layer as large as the one around it.
            let held = self.hold(held, space)?;
            self.add(2. * space)?;
            return self.group(tree.root(), scale, space, held);
        }
        // resvg decodes a picture each time it draws it, at first in the format of the file.
        let Some((width, height)) = raster_size(image.kind()) else {
            return self.add(1.);
        };
        let decoded = width as f64 * height as f64;
        self.hold(held, 2. * decoded)?;
        let size = image.size();
        self.add(8. * decoded + 20. * scale.area(size.width(), size.height()).min(space))
    }

    fn clip(
        &mut self,
        clip: &usvg::ClipPath,
        scale: Scale,
        layer: f64,
        held: f64,
    ) -> Result<(), Excess> {
        let inner = scale.then(clip.transform());
        let held_inside = self.hold(held, 1.25 * layer)?;
        self.add(4. * layer)?;
        self.clip_children(clip.root(), inner, layer, held_inside)?;
        match clip.clip_path() {
            Some(clip) => self.clip(clip, scale, layer, held_inside),
            None => Ok(()),
        }
    }

    fn clip_children(
        &mut self,
        group: &usvg::Group,
        scale: Scale,
        layer: f64,
        held: f64,
    ) -> Result<(), Excess> {
        for node in group.children() {
            self.add(100.)?;
            match node {
                usvg::Node::Path(path) => self.path(path, scale, layer, held)?,
                usvg::Node::Text(text) => {
                    self.clip_children(text.flattened(), scale, layer, held)?
                }
                usvg::Node::Group(group) => {
                    let inner = scale.then(group.transform());
                    let mut held = held;
                    if let Some(clip) = group.clip_path() {
                        held = self.hold(held, layer)?;
                        self.add(2. * layer)?;
                        self.clip(clip, inner, layer, held)?;
                    }
                    self.clip_children(group, inner, layer, held)?;
                }
                usvg::Node::Image(_) => {}
            }
        }
        Ok(())
    }

    fn mask(
        &mut self,
        mask: &usvg::Mask,
        scale: Scale,
        layer: f64,
        held: f64,
    ) -> Result<(), Excess> {
        let held = self.hold(held, 1.5 * layer)?;
        self.add(6. * layer)?;
        self.group(mask.root(), scale, layer, held)?;
        match mask.mask() {
            Some(mask) => self.mask(mask, scale, layer, held),
            None => Ok(()),
        }
    }

    fn filter(
        &mut self,
        filter: &usvg::filter::Filter,
        scale: Scale,
        layer: f64,
        held: f64,
    ) -> Result<(), Excess> {
        use usvg::filtra_types::{Input, Primitive};

        // A result that only the next step reads is gone after that. Others are held.
        let mut kept = FxHashSet::default();
        for (index, node) in filter.nodes().iter().enumerate() {
            for input in &node.inputs {
                if let Input::Result(source) = input
                    && source + 1 != index
                {
                    kept.insert(*source);
                }
            }
        }
        let held = self.hold(held, (kept.len() as f64 + 3.) * layer)?;
        for node in filter.nodes() {
            let steps = match &node.primitive {
                Primitive::ConvolveMatrix(matrix) => matrix.order_x as f64 * matrix.order_y as f64,
                Primitive::Turbulence(turbulence) => {
                    20. * turbulence.num_octaves.clamp(1, 24) as f64
                }
                Primitive::Image(root) => {
                    self.group(root, scale, layer, held)?;
                    2.
                }
                Primitive::Merge(_) => 2. * node.inputs.len() as f64,
                _ => 10.,
            };
            self.add(steps * layer)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DevicePixels, SvgRenderer, SvgSize, size};
    use std::{io::Write as _, sync::Arc};

    const RED: [u8; 4] = [0, 0, 255, 255];
    const NOTHING: [u8; 4] = [0; 4];

    fn renderer() -> SvgRenderer {
        SvgRenderer::new(Arc::new(()))
    }

    fn document(content: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">{content}</svg>"#
        )
    }

    fn data_url(mime: &str, data: impl AsRef<[u8]>) -> String {
        let bytes = data.as_ref().iter().map(|byte| format!("%{byte:02x}"));
        format!("data:{mime},{}", bytes.collect::<String>())
    }

    fn image(url: &str) -> String {
        format!(r#"<image width="100" height="100" href="{url}"/>"#)
    }

    /// Returns the color that `svg` has in the middle. It's drawn on a thread with a small stack,
    /// as a background thread has on macOS.
    fn draw(svg: impl AsRef<[u8]> + Sync) -> Result<[u8; 4], usvg::Error> {
        std::thread::scope(|scope| {
            let thread = std::thread::Builder::new().stack_size(512 * 1024);
            let draw = || {
                let renderer = renderer();
                let svg = renderer.parse_svg(svg.as_ref())?;
                let pixels = size(DevicePixels(100), DevicePixels(100));
                let picture = renderer.render_parsed(&svg, SvgSize::ExactSize(pixels))?;
                let middle = picture.as_bytes(0).unwrap()[4 * (100 * 50 + 50)..][..4].to_vec();
                Ok(middle.try_into().unwrap())
            };
            thread.spawn_scoped(scope, draw).unwrap().join().unwrap()
        })
    }

    /// Returns `count` elements that `element` makes from the ID of each and that of the one before
    /// it. The first one refers to nothing.
    fn chain(count: usize, element: impl Fn(String, String) -> String) -> String {
        (0..count)
            .map(|i| element(format!("e{}", i + 1), format!("e{i}")))
            .collect()
    }

    #[test]
    fn drawings_within_the_limits_are_drawn() {
        const RECT: &str = r#"<rect width="100" height="100" fill="red"/>"#;
        let rect =
            |attribute: &str| format!(r#"<rect width="100" height="100" fill="red" {attribute}/>"#);
        let nested = |levels: usize| {
            format!(
                "{}{RECT}{}",
                r#"<g opacity="1">"#.repeat(levels),
                "</g>".repeat(levels)
            )
        };
        let mut packed = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        packed.write_all(document(RECT).as_bytes()).unwrap();
        assert_eq!(draw(packed.finish().unwrap()).unwrap(), RED);

        let entities = r#"<!DOCTYPE svg [<!-- the maker's --> <!ENTITY ns "http://example.com/">
            <!ENTITY color "red"> <!ENTITY rect "<rect width='100' height='100' fill='&color;'/>">]>"#;
        let entities = entities.to_string() + &document(r#"<g x="&ns;">&rect;</g>"#);
        assert_eq!(draw(entities).unwrap(), RED);

        for content in [
            nested(10),
            nested(200),
            r#"<style>svg > g .a:first-child { fill: red }</style><g><rect class="a" width="100" height="100"/></g>"#.into(),
            r##"<pattern id="a" width="1" height="1"><rect width="100" height="100" fill="red"/></pattern><rect width="100" height="100" fill="url(#a)"/>"##.into(),
            r##"<marker id="a" markerWidth="100" markerHeight="100" markerUnits="userSpaceOnUse"><rect width="100" height="100" fill="red"/></marker><path d="M0 0H9" marker-start="url(#a)"/>"##.into(),
            r##"<clipPath id="a"><rect width="100" height="100"/></clipPath>"##.to_string()
                + &rect(r#"clip-path="url(#a)""#),
            r##"<mask id="a"><rect width="100" height="100" fill="white"/></mask>"##.to_string()
                + &rect(r#"mask="url(#a)""#),
            r##"<filter id="a"><feGaussianBlur stdDeviation="1"/></filter>"##.to_string()
                + &rect(r#"filter="url(#a)""#),
            format!(r##"<defs><g id="e0">{RECT}</g>"##)
                + &chain(4, |id, last| {
                    let copies = format!(r##"<use href="#{last}"/>"##).repeat(4);
                    format!(r#"<g id="{id}">{copies}</g>"#)
                })
                + r##"</defs><use href="#e4"/>"##,
            image(&data_url("image/svg+xml", document(RECT))).repeat(200),
            image(&data_url(
                "image/svg+xml",
                &document(&image(&data_url("image/svg+xml", document(&nested(20))))),
            )),
        ] {
            let svg = document(&content);
            let start = &svg[..svg.len().min(400)];
            assert_eq!(draw(&svg).unwrap_or(NOTHING), RED, "{start}");
        }
    }

    #[test]
    fn a_document_over_a_limit_is_an_error() {
        let twice = |element: &str| element.repeat(2);
        let cases = [
            (
                "nested groups",
                "<g>".repeat(20_000) + &"</g>".repeat(20_000),
            ),
            (
                "a chain of masks",
                chain(20_000, |id, last| {
                    format!(r##"<mask id="{id}" mask="url(#{last})"/>"##)
                }) + r##"<rect width="9" height="9" mask="url(#e20000)"/>"##,
            ),
            (
                "masks in masks",
                chain(40, |id, last| {
                    let rect = format!(r##"<rect width="9" height="9" mask="url(#{last})"/>"##);
                    format!(r#"<mask id="{id}">{}</mask>"#, twice(&rect))
                }) + r##"<rect width="9" height="9" mask="url(#e40)"/>"##,
            ),
            (
                "masks in masks by a style sheet",
                r##"<style>.a { mask: url(#a) } .b { mask: url(#b) } .c { mask: url(#c) }</style>"##
                    .to_string()
                    + &chain(40, |id, last| {
                        let rect = format!(r##"<rect width="9" style="mask: url(#{last})"/>"##);
                        format!(r#"<mask id="{id}">{}</mask>"#, twice(&rect))
                    })
                    + r##"<mask id="a"><rect width="9" height="9" mask="url(#e40)"/></mask><rect class="a" width="9" height="9"/>"##,
            ),
            (
                "patterns in patterns",
                chain(12, |id, last| {
                    let rect = format!(r##"<rect width="9" height="9" fill="url(#{last})"/>"##);
                    format!(
                        r#"<pattern id="{id}" width="9" height="9" patternUnits="userSpaceOnUse">{}</pattern>"#,
                        rect.repeat(10)
                    )
                }) + r##"<rect width="9" height="9" fill="url(#e12)"/>"##,
            ),
            (
                "patterns for copies in patterns",
                r##"<g id="a"><path d="M0 0H9"/><path d="M0 0H9"/><path d="M0 0H9"/></g>"##
                    .to_string()
                    + &chain(40, |id, last| {
                        format!(
                            r##"<pattern id="{id}" width="9" height="9"><use href="#a" fill="url(#{last})"/></pattern>"##
                        )
                    })
                    + r##"<rect width="9" height="9" fill="url(#e40)"/>"##,
            ),
            (
                "markers on markers",
                chain(4, |id, last| {
                    let points = "1 ".repeat(2000);
                    format!(
                        r##"<marker id="{id}"><path d="M{points}" marker-mid="url(#{last})"/></marker>"##
                    )
                }) + r##"<path d="M1 1 2 2 3 3" marker="url(#e4)"/>"##,
            ),
            (
                "copies of copies",
                chain(10, |id, last| {
                    let copies = format!(r##"<use href="#{last}"/>"##).repeat(10);
                    format!(r#"<g id="{id}"><path d="M0 0H9V9"/>{copies}</g>"#)
                }) + r##"<use href="#e10"/>"##,
            ),
            (
                "many copies of a long text",
                format!(r#"<text id="a">{}</text>"#, "text ".repeat(20_000))
                    + &r##"<use href="#a"/>"##.repeat(100),
            ),
            (
                "a large tile",
                r##"<pattern id="a" width="2000000" height="2000000" patternUnits="userSpaceOnUse"><path d="M0 0H9V9"/></pattern><rect width="100" height="100" fill="url(#a)"/>"##.into(),
            ),
            (
                "attributes",
                format!(
                    "<g {}/>",
                    (0..50_000)
                        .map(|i| format!(r#"a{i}="" "#))
                        .collect::<String>()
                ),
            ),
            (
                "rules",
                format!("<style>{}</style>", "a { color: red }".repeat(20_000)),
            ),
            (
                "selectors of a rule",
                format!(
                    "<style>a{} {{ {} }}</style>",
                    ", a".repeat(20_000),
                    "color: red; ".repeat(1000)
                ),
            ),
            (
                "declarations",
                format!(r#"<g style="{}"/>"#, "color: red; ".repeat(50_000)),
            ),
            (
                "selectors",
                format!(
                    "<style>{}</style>{}{}",
                    "g g g g g g a { fill: red } ".repeat(1000),
                    "<g>".repeat(60),
                    "</g>".repeat(60)
                ),
            ),
        ];
        for (name, content) in cases {
            let start = std::time::Instant::now();
            let drawn = draw(document(&content));
            assert!(
                matches!(drawn, Err(usvg::Error::ElementsLimitReached)),
                "{name}: {drawn:?}"
            );
            assert!(start.elapsed().as_secs() < 20, "{name} took too long");
        }
    }

    #[test]
    fn the_svgs_in_an_svg_share_its_limits() {
        let budget = Budget {
            elements: AtomicU64::new(10),
            ..Budget::new(1000)
        };
        let text = document(&"<g/>".repeat(6));
        let document = roxmltree::Document::parse(&text).unwrap();
        assert!(check_references(&document, 2, &budget).is_ok());
        assert!(check_references(&document, 2, &budget).is_err());
        let half = [b' '; 600];
        assert!(read(&half, &budget).is_ok());
        assert!(read(&half, &budget).is_err());
    }

    #[test]
    fn a_document_grows_to_the_limit_at_most() {
        let limited = renderer().with_max_image_bytes(1_000_000);
        let is_refused = |svg: &[u8]| {
            matches!(
                limited.parse_svg(svg),
                Err(usvg::Error::ElementsLimitReached)
            )
        };

        let mut packed = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        packed.write_all(document("").as_bytes()).unwrap();
        packed.write_all(&[b' '; 2_000_000]).unwrap();
        let packed = packed.finish().unwrap();
        assert!(is_refused(&packed));
        assert!(renderer().parse_svg(&packed).is_ok());

        let long = "a".repeat(10_000);
        let entities = format!(r#"<!DOCTYPE svg [<!ENTITY a "{long}"><!ENTITY b "&a;&a;">]>"#);
        assert!(is_refused(
            format!("{entities}{}", document(&"&b;".repeat(200))).as_bytes()
        ));
        // Elements count wherever quotes and comments are.
        for start in [
            "<!--><a \"-->",
            "<!DOCTYPE svg [<!ELEMENT a \">]>",
            "<!DOCTYPE svg [<!-- \" -->]>",
        ] {
            let groups = "<g>".repeat(20_000) + "\"<!x>";
            assert!(check_text(&(start.to_string() + &groups), &Budget::new(1 << 30)).is_err());
        }
    }

    #[test]
    fn an_svg_is_drawn_smaller_to_stay_within_the_limit() {
        let renderer = renderer().with_max_image_bytes(40_000);
        let draw = |content: &str| {
            let svg = renderer.parse_svg(document(content).as_bytes()).unwrap();
            renderer.render_parsed(&svg, 2.).unwrap().size(0)
        };
        let whole = draw(r#"<rect width="100" height="100" fill="red"/>"#);
        assert_eq!(whole, size(DevicePixels(100), DevicePixels(100)));
        // Each group with an opacity is drawn on a layer of its own.
        let groups = r#"<g opacity=".5"><rect width="100" height="100"/>"#.repeat(5);
        let layers = draw(&(groups + &"</g>".repeat(5)));
        assert!(layers.width < DevicePixels(80) && layers.width > DevicePixels(40));
    }

    #[test]
    fn a_picture_in_an_svg_has_the_same_limit() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = image(&data_url("image/png", png.into_inner()));
        assert_eq!(draw(document(&png)).unwrap(), RED);

        // A header is all it takes to ask for the memory.
        let [low, high] = 60_000u16.to_le_bytes();
        let mut gif = b"GIF89a".to_vec();
        gif.extend([low, high, low, high, 0x80, 0, 0, 255, 0, 0, 0, 0, 0]);
        gif.extend([
            0x2c, 0, 0, 0, 0, low, high, low, high, 0, 2, 2, 0x44, 1, 0, 0x3b,
        ]);
        let picture = usvg::ImageKind::GIF(Arc::new(gif.clone()));
        assert_eq!(raster_size(&picture), Some((60_000, 60_000)));
        let gif = image(&data_url("image/gif", gif));
        assert_eq!(draw(document(&(png + &gif))).unwrap(), RED);
    }
}
