/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Hubio (see HUBIO.md): counters, <https://drafts.csswg.org/css-lists/#auto-numbering>.
//!
//! Servo counted nothing: every line of a numbered list was "0.".
//!
//! The boxes are built in parallel, and only again where something changed, but
//! a counter depends on all that comes before it. So all of them are counted in
//! one walk between the styles and the boxes, and an element whose numbers
//! changed is marked to be built again. A page that numbers nothing pays
//! nothing: styling an element says whether the walk is needed.

use std::sync::Arc;

use layout_api::{LayoutElement, LayoutNode};
use rustc_hash::FxHashMap;
use script::layout_dom::ServoLayoutNode;
use style::context::SharedStyleContext;
use style::counter_style::{CounterStyle, Symbol, SymbolsType};
use style::data::ElementStyles;
use style::dom::{OpaqueNode, TElement as _};
use style::properties::ComputedValues;
use style::selector_parser::{PseudoElement, RestyleDamage};
use style::values::generics::counters::{Content, ContentItem};
use stylo_atoms::Atom;
use web_atoms::{LocalName, local_name, ns};

use crate::lists::generate_counter_representation;

/// What one box says with counters.
#[derive(Clone, Debug, Default, PartialEq)]
struct Numbers {
    /// The one of its `::marker`.
    item: i32,
    /// Those of its `content`, in order.
    texts: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Part {
    Marker,
    Before,
    After,
}

impl Part {
    fn of(pseudo: Option<PseudoElement>) -> Option<Self> {
        match pseudo? {
            PseudoElement::Marker => Some(Self::Marker),
            PseudoElement::Before => Some(Self::Before),
            PseudoElement::After => Some(Self::After),
            _ => None,
        }
    }
}

/// The numbers of a page.
#[derive(Default)]
pub(crate) struct Counters(FxHashMap<(OpaqueNode, Part), Numbers>);

impl Counters {
    /// The number of a list item.
    pub(crate) fn item(&self, node: OpaqueNode) -> i32 {
        self.0
            .get(&(node, Part::Marker))
            .map_or(0, |numbers| numbers.item)
    }

    /// The text of the `index`th counter in the `content` of a pseudo-element.
    pub(crate) fn text(
        &self,
        node: OpaqueNode,
        pseudo: Option<PseudoElement>,
        index: usize,
    ) -> Option<&str> {
        let numbers = self.0.get(&(node, Part::of(pseudo)?))?;
        numbers.texts.get(index).map(String::as_str)
    }
}

/// A bullet is the same whatever its number.
fn is_numbered(style: &ComputedValues) -> bool {
    match &style.get_list().list_style_type.0 {
        CounterStyle::None | CounterStyle::String(_) => false,
        style => !style.is_bullet(),
    }
}

fn says_counters(style: &ComputedValues) -> bool {
    match &style.get_counters().content {
        Content::Items(items) => items
            .items
            .iter()
            .any(|item| matches!(item, ContentItem::Counter(..) | ContentItem::Counters(..))),
        _ => false,
    }
}

/// Whether a page with this element needs its counters.
pub(crate) fn needs_counters(styles: &ElementStyles) -> bool {
    styles.primary.as_ref().is_some_and(|style| {
        style.get_box().display.is_list_item() && is_numbered(style)
    }) || styles
        .pseudos
        .as_optional_array()
        .into_iter()
        .flatten()
        .flatten()
        .any(|style| says_counters(style))
}

struct Counter {
    /// The depth of the elements among which it was made: it ends with them.
    depth: usize,
    value: i32,
}

#[derive(Default)]
struct Scopes {
    counters: FxHashMap<Atom, Vec<Counter>>,
    /// Those made, from the outermost depth to the innermost.
    made: Vec<(usize, Atom)>,
}

impl Scopes {
    fn reset(&mut self, name: &Atom, depth: usize, value: i32) {
        let counters = self.counters.entry(name.clone()).or_default();
        // That of a sibling before is replaced; that of an ancestor is not.
        while counters.last().is_some_and(|last| last.depth >= depth) {
            counters.pop();
        }
        counters.push(Counter { depth, value });
        self.made.push((depth, name.clone()));
    }

    fn change(&mut self, name: &Atom, depth: usize, change: impl FnOnce(i32) -> i32) {
        if self.counters.get(name).is_none_or(Vec::is_empty) {
            self.reset(name, depth, 0);
        }
        if let Some(last) = self.counters.get_mut(name).and_then(|counters| counters.last_mut()) {
            last.value = change(last.value);
        }
    }

    fn value(&self, name: &Atom) -> i32 {
        self.counters
            .get(name)
            .and_then(|counters| counters.last())
            .map_or(0, |last| last.value)
    }

    fn values(&self, name: &Atom) -> Vec<i32> {
        match self.counters.get(name) {
            Some(counters) if !counters.is_empty() => {
                counters.iter().map(|counter| counter.value).collect()
            },
            _ => vec![0],
        }
    }

    /// Ends those made at this depth or below.
    fn leave(&mut self, depth: usize) {
        while let Some((_, name)) = self.made.pop_if(|(made, _)| *made >= depth) {
            if let Some(counters) = self.counters.get_mut(&name) {
                while counters.last().is_some_and(|last| last.depth >= depth) {
                    counters.pop();
                }
            }
        }
    }
}

/// Past this depth, nothing is counted.
const DEEPEST: usize = 1024;

struct Walk<'a, 'dom> {
    context: &'a SharedStyleContext<'a>,
    before: &'a Counters,
    scopes: Scopes,
    counters: Counters,
    /// The counter of the lists.
    list_item: Atom,
    changed: Vec<ServoLayoutNode<'dom>>,
}

/// Counts everything under `root`, and marks the elements whose numbers are no
/// longer those of `before`. Says whether there are.
pub(crate) fn count<'dom>(
    root: ServoLayoutNode<'dom>,
    context: &SharedStyleContext<'_>,
    before: &Counters,
) -> (Arc<Counters>, bool) {
    let mut walk = Walk {
        context,
        before,
        scopes: Default::default(),
        counters: Default::default(),
        list_item: Atom::from("list-item"),
        changed: Vec::new(),
    };
    walk.element(root, 0, false);
    for node in &walk.changed {
        mark(*node);
    }
    (Arc::new(walk.counters), !walk.changed.is_empty())
}

#[expect(unsafe_code)]
fn mark(node: ServoLayoutNode<'_>) {
    let Some(element) = node.as_element() else {
        return;
    };
    element
        .element_data_mut()
        .damage
        .insert(RestyleDamage::reconstruct());
    // SAFETY: the styles are done and the boxes not started: this is the only
    // thread that looks at the page.
    let mut parent = unsafe { element.dangerous_style_element() }.traversal_parent();
    while let Some(element) = parent {
        unsafe { element.set_dirty_descendants() };
        parent = element.traversal_parent();
    }
}

impl<'dom> Walk<'_, 'dom> {
    /// `reversed`: it is in a list that counts down.
    fn element(&mut self, node: ServoLayoutNode<'dom>, depth: usize, reversed: bool) {
        let Some(element) = node.as_element().filter(|_| depth < DEEPEST) else {
            return;
        };
        if element
            .style_data()
            .is_none_or(|data| !data.element_data.borrow().has_styles())
        {
            return;
        }
        let style = element.style(self.context);
        if style.get_box().display.is_none() {
            return;
        }

        let number = |name: LocalName| -> Option<i32> {
            element.attribute_as_str(&ns!(), &name)?.trim().parse().ok()
        };
        let is_html = element.is_html_element_in_html_document();
        let name = element.local_name();
        let mut counts_down = false;
        if is_html && matches!(*name, local_name!("ol") | local_name!("ul") | local_name!("menu")) {
            // A list, and which way it counts: its items look for it.
            counts_down = *name == local_name!("ol") &&
                element.attribute(&ns!(), &local_name!("reversed")).is_some();
            let start = if counts_down {
                number(local_name!("start")).unwrap_or_else(|| items_of(node)).saturating_add(1)
            } else if *name == local_name!("ol") {
                number(local_name!("start")).unwrap_or(1).saturating_sub(1)
            } else {
                0
            };
            self.scopes.reset(&self.list_item, depth, start);
        }
        let step = if reversed { -1 } else { 1 };
        let is_item = style.get_box().display.is_list_item();
        self.apply(&style, depth, is_item.then_some(step));
        if is_item {
            if is_html &&
                *name == local_name!("li") &&
                let Some(value) = number(local_name!("value"))
            {
                self.scopes
                    .change(&self.list_item, depth, |_| value);
            }
            self.part(node, PseudoElement::Marker, Part::Marker, depth);
        }

        self.part(node, PseudoElement::Before, Part::Before, depth + 1);
        for child in node.flat_tree_children() {
            self.element(child, depth + 1, counts_down);
        }
        self.part(node, PseudoElement::After, Part::After, depth + 1);
        self.scopes.leave(depth + 1);
    }

    /// `counter-reset`, `counter-increment` and `counter-set`. `item`: the step
    /// of a list item.
    fn apply(&mut self, style: &ComputedValues, depth: usize, item: Option<i32>) {
        let counters = style.get_counters();
        for pair in counters.counter_reset.iter() {
            // `reversed(name)` alone counts its items first: rare, from 0 here.
            let value = if pair.value == i32::MIN { 0 } else { pair.value };
            self.scopes.reset(&pair.name.0, depth, value);
        }
        let list_item = self.list_item.clone();
        let mut counted = false;
        for pair in counters.counter_increment.iter() {
            counted |= pair.name.0 == list_item;
            self.scopes
                .change(&pair.name.0, depth, |value| value.saturating_add(pair.value));
        }
        if let Some(step) = item &&
            !counted
        {
            self.scopes
                .change(&list_item, depth, |value| value.saturating_add(step));
        }
        for pair in counters.counter_set.iter() {
            self.scopes.change(&pair.name.0, depth, |_| pair.value);
        }
    }

    fn part(&mut self, node: ServoLayoutNode<'dom>, pseudo: PseudoElement, part: Part, depth: usize) {
        let Some(style) = node
            .as_element()
            .and_then(|element| element.with_pseudo(pseudo))
            .map(|element| element.style(self.context))
        else {
            return;
        };
        if part != Part::Marker {
            if style.get_box().display.is_none() {
                return;
            }
            self.apply(&style, depth, None);
        }
        let mut numbers = Numbers::default();
        if says_counters(&style) {
            if let Content::Items(items) = &style.get_counters().content {
                for item in items.items.iter() {
                    match item {
                        ContentItem::Counter(name, style) => numbers
                            .texts
                            .push(generate_counter_representation(style, self.scopes.value(&name.0))),
                        ContentItem::Counters(name, between, style) => numbers.texts.push(
                            self.scopes
                                .values(&name.0)
                                .into_iter()
                                .map(|value| generate_counter_representation(style, value))
                                .collect::<Vec<_>>()
                                .join(between),
                        ),
                        _ => {},
                    }
                }
            }
        } else if part == Part::Marker && is_numbered(&style) {
            numbers.item = self.scopes.value(&self.list_item);
        } else {
            return;
        }
        let key = (node.opaque(), part);
        // One that said nothing before is new, or has a new style: its box is
        // to be made in any case.
        if self
            .before
            .0
            .get(&key)
            .is_some_and(|before| *before != numbers)
        {
            self.changed.push(node);
        }
        self.counters.0.insert(key, numbers);
    }
}

fn items_of(list: ServoLayoutNode<'_>) -> i32 {
    list.dom_children()
        .filter_map(|child| child.as_element())
        .filter(|element| *element.local_name() == local_name!("li"))
        .count() as i32
}

/// The letters of a number: `a`…`z`, `aa`…
fn alphabetic(value: i32, letters: &[&str]) -> Option<String> {
    let mut value = usize::try_from(value).ok().filter(|value| *value > 0)?;
    if letters.len() < 2 {
        return None;
    }
    let mut parts = Vec::new();
    while value > 0 {
        value -= 1;
        parts.push(letters[value % letters.len()]);
        value /= letters.len();
    }
    parts.reverse();
    Some(parts.concat())
}

fn numeric(value: i32, digits: &[&str]) -> Option<String> {
    if digits.len() < 2 {
        return None;
    }
    let mut left = value.unsigned_abs() as usize;
    let mut parts = Vec::new();
    loop {
        parts.push(digits[left % digits.len()]);
        left /= digits.len();
        if left == 0 {
            break;
        }
    }
    if value < 0 {
        parts.push("-");
    }
    parts.reverse();
    Some(parts.concat())
}

fn from_letters(value: i32, first: char, count: u32) -> Option<String> {
    let letters: Vec<String> = (0..count)
        .filter_map(|i| char::from_u32(first as u32 + i))
        // There is no letter at the final sigma's place in an alphabet.
        .filter(|letter| *letter != 'ς')
        .map(String::from)
        .collect();
    alphabetic(value, &letters.iter().map(String::as_str).collect::<Vec<_>>())
}

fn roman(value: i32) -> Option<String> {
    if !(1..=3999).contains(&value) {
        return None;
    }
    let mut left = value;
    let mut text = String::new();
    for (worth, letters) in [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ] {
        while left >= worth {
            text.push_str(letters);
            left -= worth;
        }
    }
    Some(text)
}

/// The number in a system that is not one symbol, if we know it.
pub(crate) fn written(style: &CounterStyle, value: i32) -> Option<String> {
    let CounterStyle::Name(name) = style else {
        let CounterStyle::Symbols { ty, symbols } = style else {
            return None;
        };
        let symbols: Vec<&str> = symbols
            .0
            .iter()
            .map(|symbol| match symbol {
                Symbol::String(string) => &**string,
                Symbol::Ident(ident) => &*ident.0,
            })
            .collect();
        let count = symbols.len() as i32;
        return match ty {
            SymbolsType::Numeric => numeric(value, &symbols),
            SymbolsType::Alphabetic => alphabetic(value, &symbols),
            SymbolsType::Cyclic => symbols
                .get(value.checked_sub(1)?.checked_rem_euclid(count)? as usize)
                .map(|symbol| symbol.to_string()),
            SymbolsType::Fixed => symbols
                .get(usize::try_from(value).ok()?.checked_sub(1)?)
                .map(|symbol| symbol.to_string()),
            SymbolsType::Symbolic => {
                let index = value.checked_sub(1).filter(|index| *index >= 0)?;
                let times = index / count + 1;
                // As in `symbolic()` of the specification: too long to be read.
                if times > 60 {
                    return None;
                }
                Some(symbols[(index % count) as usize].repeat(times as usize))
            },
        };
    };
    let digits = |zero: char| {
        let digits: Vec<String> = (0..10)
            .filter_map(|i| char::from_u32(zero as u32 + i))
            .map(String::from)
            .collect();
        numeric(value, &digits.iter().map(String::as_str).collect::<Vec<_>>())
    };
    match &*name.0 {
        "lower-alpha" | "lower-latin" => from_letters(value, 'a', 26),
        "upper-alpha" | "upper-latin" => from_letters(value, 'A', 26),
        "lower-greek" => from_letters(value, 'α', 25),
        "lower-roman" => roman(value),
        "upper-roman" => roman(value).map(|text| text.to_uppercase()),
        "decimal-leading-zero" if value.unsigned_abs() < 10 => Some(if value < 0 {
            format!("-0{}", value.unsigned_abs())
        } else {
            format!("0{value}")
        }),
        "arabic-indic" => digits('\u{660}'),
        "bengali" => digits('\u{9E6}'),
        "cambodian" | "khmer" => digits('\u{17E0}'),
        "devanagari" => digits('\u{966}'),
        "gujarati" => digits('\u{AE6}'),
        "gurmukhi" => digits('\u{A66}'),
        "kannada" => digits('\u{CE6}'),
        "lao" => digits('\u{ED0}'),
        "malayalam" => digits('\u{D66}'),
        "mongolian" => digits('\u{1810}'),
        "myanmar" => digits('\u{1040}'),
        "oriya" => digits('\u{B66}'),
        "persian" => digits('\u{6F0}'),
        "tamil" => digits('\u{BE6}'),
        "telugu" => digits('\u{C66}'),
        "thai" => digits('\u{E50}'),
        "tibetan" => digits('\u{F20}'),
        "cjk-decimal" => numeric(
            value,
            &["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"],
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written() {
        assert_eq!(from_letters(1, 'a', 26).as_deref(), Some("a"));
        assert_eq!(from_letters(28, 'a', 26).as_deref(), Some("ab"));
        assert_eq!(from_letters(0, 'a', 26), None);
        assert_eq!(from_letters(18, 'α', 25).as_deref(), Some("σ"));
        assert_eq!(roman(1994).as_deref(), Some("mcmxciv"));
        assert_eq!(numeric(-12, &["0", "1", "2"]).as_deref(), Some("-110"));
    }

    #[test]
    fn a_counter_ends_with_its_siblings() {
        let mut scopes = Scopes::default();
        let name = Atom::from("section");
        scopes.reset(&name, 1, 0);
        scopes.change(&name, 2, |value| value + 1);
        scopes.reset(&name, 2, 5);
        assert_eq!(scopes.values(&name), [1, 5]);
        scopes.leave(2);
        assert_eq!(scopes.values(&name), [1]);
        scopes.reset(&name, 1, 0);
        assert_eq!(scopes.values(&name), [0]);
    }
}
