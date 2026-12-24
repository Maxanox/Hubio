/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Hubio (see HUBIO.md): `:has()`, <https://drafts.csswg.org/selectors-4/#relational>.
//!
//! Stylo knows how to match it, but in Servo nobody told it when the answer
//! changes: what is added deep in a page can change how its first element
//! looks. A rule with one `:has()` it did not know was dropped as a whole, and
//! many sites hide or place things with those.
//!
//! So the answers are remembered. Before each styling, the elements that such a
//! selector looked at (Stylo flags them) are asked again, and where an answer
//! changed, what the selector styles is styled again. Nothing is styled for an
//! answer that stays the same, and nothing is asked when what changed is not in
//! any of these selectors (a `:hover` most of the time, an animation). A page
//! without `:has()` pays nothing.
//!
//! Not done: the sheets of shadow trees. Their `:has()` match, but only when
//! something else has the element styled.

use layout_api::{LayoutElement, LayoutNode, PendingRestyle};
use rustc_hash::{FxHashMap, FxHashSet};
use script::layout_dom::{ServoDangerousStyleElement, ServoLayoutNode};
use selectors::Element as _;
use selectors::attr::CaseSensitivity;
use selectors::matching::{
    ElementSelectorFlags, MatchingContext, MatchingForInvalidation, MatchingMode,
    NeedsSelectorFlags, SelectorCaches, matches_selector,
};
use selectors::parser::{Component, Selector};
use style::LocalName;
use style::dom::{OpaqueNode, TElement};
use style::invalidation::element::element_wrapper::ElementSnapshot as _;
use style::invalidation::element::invalidation_map::{
    Dependency, DependencyInvalidationKind, NormalDependencyInvalidationKind,
};
use style::invalidation::element::restyle_hints::RestyleHint;
use style::selector_map::SelectorMap;
use style::selector_parser::SelectorImpl;
use style::stylist::Stylist;
use style::values::AtomIdent;
use stylo_dom::ElementState;

/// Which elements a selector with a `:has()` styles, seen from the one that has it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reach {
    Itself,
    Inside,
    After,
    /// Anything around: it was not worth finding out.
    Around,
}

/// One `x:has(y)`, with all that is to its left.
struct Question {
    /// Kept, so that its address stays its own.
    selector: Selector<SelectorImpl>,
    offset: usize,
    reach: Reach,
}

type Key = (usize, usize);

/// The answers of one element: the questions it says yes to, in order.
type Yes = Vec<Key>;

/// What was asked of a page, and what was answered.
#[derive(Default)]
pub(crate) struct Relations {
    questions: FxHashMap<Key, Question>,
    answers: FxHashMap<OpaqueNode, Yes>,
    words: Words,
    /// The sheets that `questions` and `words` come from.
    sheets: Option<usize>,
    /// There is too much to ask: the whole page is styled again instead.
    too_many: bool,
}

/// How many answers are worth asking for each time.
const MOST_ASKED: usize = 200_000;

/// What the answers can depend on, besides which elements there are.
struct Words {
    classes: FxHashSet<AtomIdent>,
    ids: bool,
    attributes: FxHashSet<LocalName>,
    states: ElementState,
    /// On anything: a language, a state of the page's own.
    others: bool,
}

impl Relations {
    /// Whether a change in an element without a style can change an answer: one
    /// that was hidden and is shown again may still have its old answers.
    pub(crate) fn has_questions(&self) -> bool {
        !self.questions.is_empty()
    }

    /// Whether what is about to change in an element can change an answer.
    /// The sheets are those of the last styling: new ones have it all asked.
    pub(crate) fn may_change(
        &self,
        element: ServoDangerousStyleElement<'_>,
        restyle: &PendingRestyle,
    ) -> bool {
        if self.questions.is_empty() {
            return false;
        }
        // Something was added to it, or removed.
        if !restyle.damage.is_empty() {
            return true;
        }
        let Some(before) = restyle.snapshot.as_ref() else {
            return false;
        };
        let words = &self.words;
        if words.others {
            return true;
        }
        let case = CaseSensitivity::AsciiCaseInsensitive;
        before
            .state
            .is_some_and(|state| (state ^ element.state()).intersects(words.states))
            || before.id_changed && words.ids
            || before
                .changed_attrs
                .iter()
                .any(|name| words.attributes.contains(name))
            || before.class_changed
                && words
                    .classes
                    .iter()
                    .any(|class| before.has_class(class, case) != element.has_class(class, case))
    }

    /// Asks again, if something `may_change` or the sheets did. True if something
    /// has to be styled for it.
    #[expect(unsafe_code)]
    pub(crate) fn ask_again(
        &mut self,
        root: ServoLayoutNode<'_>,
        stylist: &Stylist,
        may_change: bool,
    ) -> bool {
        let sheets = Some(stylist.num_rebuilds());
        let new_sheets = self.sheets != sheets;
        if !new_sheets && !may_change {
            return false;
        }
        let mut before = None;
        if new_sheets {
            self.sheets = sheets;
            before = Some(std::mem::replace(&mut self.questions, questions(stylist)));
            self.words = Words::default();
            for question in self.questions.values() {
                self.words.add(&question.selector, question.offset);
            }
        }
        let answers = std::mem::take(&mut self.answers);
        if new_sheets {
            self.too_many = false;
        }
        if self.questions.is_empty() || answers.is_empty() && !self.too_many {
            return false;
        }
        if self.too_many || answers.len() * self.questions.len() > MOST_ASKED {
            self.too_many = true;
            return root
                .as_element()
                // SAFETY: as in `each_asked`.
                .map(|element| unsafe { element.dangerous_style_element() })
                .is_some_and(|element| note(element, RestyleHint::restyle_subtree()));
        }
        let mut caches = SelectorCaches::default();
        let mut changed = false;
        each_asked(root, &mut |node, element| {
            let id = node.opaque();
            let Some(old) = answers.get(&id) else {
                return;
            };
            let new = self.ask(element, stylist, &mut caches);
            let differs = |key: &Key, other: &Yes| {
                // A sheet that comes or goes has its elements styled already.
                before
                    .as_ref()
                    .is_none_or(|before| before.contains_key(key))
                    && !other.contains(key)
            };
            let gained = new.iter().filter(|key| differs(key, old));
            let lost = old.iter().filter(|key| differs(key, &new));
            for key in gained.chain(lost) {
                if let Some(question) = self.questions.get(key) {
                    changed |= style_again(element, question.reach);
                }
            }
            self.answers.insert(id, new);
        });
        changed
    }

    /// Once the page is styled: the elements that were asked for the first time.
    pub(crate) fn remember(&mut self, root: ServoLayoutNode<'_>, stylist: &Stylist) {
        if self.questions.is_empty() || self.too_many {
            return;
        }
        let most = MOST_ASKED / self.questions.len();
        let mut caches = SelectorCaches::default();
        let mut news = Vec::new();
        each_asked(root, &mut |node, element| {
            let id = node.opaque();
            if !self.answers.contains_key(&id) && self.answers.len() + news.len() <= most {
                news.push((id, self.ask(element, stylist, &mut caches)));
            }
        });
        self.answers.extend(news);
        if self.answers.len() > most {
            self.too_many = true;
            self.answers.clear();
        }
    }

    fn ask(
        &self,
        element: ServoDangerousStyleElement<'_>,
        stylist: &Stylist,
        caches: &mut SelectorCaches,
    ) -> Yes {
        let mut context = MatchingContext::new(
            MatchingMode::Normal,
            None,
            caches,
            stylist.quirks_mode(),
            NeedsSelectorFlags::No,
            MatchingForInvalidation::No,
        );
        self.questions
            .iter()
            .filter(|(_, question)| {
                matches_selector(
                    &question.selector,
                    question.offset,
                    None,
                    element,
                    &mut context,
                )
            })
            .map(|(key, _)| *key)
            .collect()
    }
}

impl Default for Words {
    fn default() -> Self {
        Self {
            classes: Default::default(),
            ids: false,
            attributes: Default::default(),
            states: ElementState::empty(),
            others: false,
        }
    }
}

impl Words {
    fn add(&mut self, selector: &Selector<SelectorImpl>, offset: usize) {
        for component in selector.iter_raw_match_order().skip(offset) {
            let mut attribute = |name: &LocalName| {
                self.attributes.insert(name.clone());
            };
            match component {
                Component::Class(class) => {
                    self.classes.insert(class.clone());
                }
                Component::ID(_) => self.ids = true,
                Component::AttributeInNoNamespaceExists {
                    local_name,
                    local_name_lower,
                } => {
                    attribute(local_name);
                    attribute(local_name_lower);
                }
                Component::AttributeInNoNamespace { local_name, .. } => attribute(local_name),
                Component::AttributeOther(other) => {
                    attribute(&other.local_name);
                    attribute(&other.local_name_lower);
                }
                Component::NonTSPseudoClass(state) => {
                    let state = state.state_flag();
                    self.states |= state;
                    self.others |= state.is_empty();
                }
                Component::Is(list) | Component::Where(list) | Component::Negation(list) => {
                    list.slice().iter().for_each(|inner| self.add(inner, 0))
                }
                Component::NthOf(nth) => {
                    nth.selectors().iter().for_each(|inner| self.add(inner, 0))
                }
                Component::Has(list) => list.iter().for_each(|inner| self.add(&inner.selector, 0)),
                _ => {}
            }
        }
    }
}

/// Every element with styles that a `:has()` was asked of.
#[expect(unsafe_code)]
fn each_asked<'dom>(
    node: ServoLayoutNode<'dom>,
    then: &mut impl FnMut(ServoLayoutNode<'dom>, ServoDangerousStyleElement<'dom>),
) {
    let mut left = vec![node];
    while let Some(node) = left.pop() {
        let Some(element) = node.as_element() else {
            continue;
        };
        // What has no style yet is about to get one, with all that is in it.
        if element
            .style_data()
            .is_none_or(|data| !data.element_data.borrow().has_styles())
        {
            continue;
        }
        // SAFETY: called before and after the styling, never during: this is the
        // only thread that looks at the page.
        let element = unsafe { element.dangerous_style_element() };
        if element.has_selector_flags(ElementSelectorFlags::ANCHORS_RELATIVE_SELECTOR)
            || element
                .has_selector_flags(ElementSelectorFlags::ANCHORS_RELATIVE_SELECTOR_NON_SUBJECT)
        {
            then(node, element);
        }
        left.extend(node.flat_tree_children());
    }
}

fn style_again(element: ServoDangerousStyleElement<'_>, reach: Reach) -> bool {
    match reach {
        Reach::Itself => note(
            element,
            RestyleHint::RESTYLE_SELF | RestyleHint::RESTYLE_PSEUDOS,
        ),
        Reach::Inside => note(element, RestyleHint::RESTYLE_DESCENDANTS),
        Reach::After => {
            let mut changed = false;
            let mut next = element.next_sibling_element();
            while let Some(sibling) = next {
                changed |= note(sibling, RestyleHint::restyle_subtree());
                next = sibling.next_sibling_element();
            }
            changed
        }
        Reach::Around => {
            let from = element.traversal_parent().unwrap_or(element);
            note(from, RestyleHint::restyle_subtree())
        }
    }
}

#[expect(unsafe_code)]
fn note(element: ServoDangerousStyleElement<'_>, hint: RestyleHint) -> bool {
    let Some(mut data) = element.mutate_data() else {
        return false;
    };
    data.hint.insert(hint);
    drop(data);
    let mut parent = element.traversal_parent();
    while let Some(element) = parent {
        // SAFETY: as above.
        unsafe { element.set_dirty_descendants() };
        parent = element.traversal_parent();
    }
    true
}

fn questions(stylist: &Stylist) -> FxHashMap<Key, Question> {
    let mut found = FxHashMap::default();
    for (data, _) in stylist.iter_origins() {
        let more = data.relative_invalidation_map_attributes();
        if !more.used {
            continue;
        }
        let map = data.relative_selector_invalidation_map();
        let mut add = |dependency: &Dependency| add_question(&mut found, dependency);
        map.class_to_selector
            .iter()
            .chain(map.id_to_selector.iter())
            .for_each(|(_, list)| list.iter().for_each(&mut add));
        map.other_attribute_affecting_selectors
            .values()
            .chain(more.type_to_selector.values())
            .for_each(|list| list.iter().for_each(&mut add));
        map.custom_state_affecting_selectors
            .values()
            .for_each(|list| list.iter().for_each(&mut add));
        more.any_to_selector.iter().for_each(&mut add);
        each_in(&map.state_affecting_selectors, &mut |it| add(&it.dep));
        each_in(&more.ts_state_to_selector, &mut |it| add(&it.dep));
    }
    found
}

fn each_in<T>(map: &SelectorMap<T>, then: &mut impl FnMut(&T)) {
    map.root
        .iter()
        .chain(&map.rare_pseudo_classes)
        .chain(&map.other)
        .chain(map.id_hash.iter().flat_map(|(_, list)| list))
        .chain(map.class_hash.iter().flat_map(|(_, list)| list))
        .chain(map.local_name_hash.values().flatten())
        .chain(map.attribute_hash.values().flatten())
        .chain(map.namespace_hash.values().flatten())
        .for_each(then);
}

/// A dependency starts inside of a `:has()`: the one after the relative one is
/// the element that has it.
fn add_question(found: &mut FxHashMap<Key, Question>, dependency: &Dependency) {
    let next = |dependency: &Dependency| -> Vec<Dependency> {
        dependency
            .next
            .as_ref()
            .map(|next| next.slice().to_vec())
            .unwrap_or_default()
    };
    if !matches!(
        dependency.invalidation_kind(),
        DependencyInvalidationKind::Relative(_)
    ) {
        for dependency in next(dependency) {
            add_question(found, &dependency);
        }
        return;
    }
    for outer in next(dependency) {
        let key = (
            outer.selector.thin_arc_heap_ptr() as usize,
            outer.selector_offset,
        );
        found.entry(key).or_insert_with(|| Question {
            reach: reach(&outer),
            offset: outer.selector_offset,
            selector: outer.selector.clone(),
        });
    }
}

fn reach(outer: &Dependency) -> Reach {
    // Within an `:is()` or a `@scope`: it can be about any of its relatives.
    if outer.next.is_some() {
        return Reach::Around;
    }
    match outer.invalidation_kind() {
        DependencyInvalidationKind::Normal(kind) => match kind {
            NormalDependencyInvalidationKind::Element
            | NormalDependencyInvalidationKind::ElementAndDescendants => Reach::Itself,
            NormalDependencyInvalidationKind::Descendants => Reach::Inside,
            NormalDependencyInvalidationKind::Siblings => Reach::After,
            NormalDependencyInvalidationKind::SlottedElements
            | NormalDependencyInvalidationKind::Parts => Reach::Around,
        },
        _ => Reach::Around,
    }
}
