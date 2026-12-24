# servo-layout 0.9.0, patched for Hubio

A copy of the published crate `servo-layout` 0.9.0 (crates.io), with a few
changes, plugged in by `[patch.crates-io]` in the repository's `Cargo.toml`:

- `text-overflow` is painted. Servo's styles know the property but keep it
  behind a preference, because its layout does nothing with it: a text too
  long for its box was cut in the middle of a letter, in Hubio and on the Web.
  - `layout_impl.rs`: the preference is on, before any sheet is read.
  - `flow/inline/line.rs`: when a line is longer than its box, the text that
    crosses the edge gets a `TextCut`: how much of it is painted, and the
    ellipsis (or the string the page gives) that follows. The text after it on
    the line is not painted.
  - `display_list/mod.rs` (`collect_glyphs`): paints it so.

  Nothing else moves: the size of the fragments, `scrollWidth`, the selection
  and the clicks are those of the whole text.

- `stylesheets/servo.css` (its end): how the fields and buttons of a page that
  styles nothing look, in the light and in the dark, and where the keyboard
  is. The arrow of a `<select>` was black on any page: it takes the colour of
  the text. It can't be done from outside: a sheet of the user does not reach
  the engine's own shadow trees.

- The ink of an inline `<svg>` (`svg_ink.rs`, called by `replaced.rs`). Servo
  gives its source alone to the drawer of images: `currentColor`, that most
  icons of the Web use, was black. An icon of one ink is now drawn white and
  tinted with the colour of the text when painted (`ImageFragment.tinted`), so
  that a hover or a transition redraws nothing; with several colours, the
  colour of the text is written in the source. What the sheets of the page say
  of the shapes (`fill`, `stroke`, `stroke-width`, `opacity`, `display`) is
  written on them too: `stylesheets/servo.css` no longer hides the children of
  an `<svg>`, so that they get a style, and `traversal.rs` has the drawing made
  again when one changes. An icon of one colour is white and tinted there too:
  a transition of `fill` paints one drawing. An `<svg>` without a
  size of its own (a `<use>` of a sprite) is drawn at the size of its box, and
  one that was cloned keeps the proportions of its `viewBox`.

- Backgrounds seen through something (`display_list/through.rs`; the styles
  are behind a preference too, see `layout_impl.rs`).
  - Through a mask (`mask-image`), the way many sites draw their icons: the
    colour of the background was a full square. The shape is painted in this
    colour (the image cache gives it in white, see `../servo-net/HUBIO.md`).
    Only the colour of the background is masked, not the rest of the element.
  - Through the text (`background-clip: text`), the titles in a gradient: the
    gradient was a block over the text. Each letter is painted in the colour
    of the gradient at its place; a gradient that is not linear gives one
    colour to the whole text.

- Counters (`counters.rs`): lists were numbered "0." all along, and so were
  the lines of a piece of code. `counter-reset`, `-increment`, `-set`,
  `counter()`, `counters()`, the `start`, `value` and `reversed` of lists.
  They are counted in one walk between the styles and the boxes
  (`layout_impl.rs`), only on a page that has some (`traversal.rs` says so).
  Not done: `@counter-style`, the Chinese, Japanese and Korean systems other
  than `cjk-decimal` (written in decimal), a `value` changed by a script
  without anything else being restyled.

- `:has()` (`relations.rs`): Stylo matches it, but Servo left it off because
  nothing says when an answer changes, and a rule with one it does not know is
  dropped as a whole (GitLab was covered by an empty panel). The answers are
  remembered and asked again when something these selectors name changes, or
  when an element gains or loses a child. Asking costs 5 to 10 ms on GitLab
  (87 selectors), and nothing when only the pointer moves. Past
  200,000 answers (`MOST_ASKED`), the page is styled again as a whole instead.
  Not done: the sheets of shadow trees match, but are not asked again.

- Icons of another file (`<use href="icons.svg#one">`, `svg_ink.rs`,
  `ImageResolver::sprite`): Servo only looks for them in the page, so all the
  icons of GitLab were missing. The file is loaded as an image under the
  fragment `#hubio-sprite`, of which `servo-net` keeps the text, and the part
  is put in the source of the drawing. Same site only, as in other browsers;
  the address is relative to the page, not to its `<base>`. A file past 1 MiB
  is not used.

- The hint of an empty field is never painted as selected (`is_hint` in
  `flow/inline/`): a page that selects its search field on arrival showed it in
  blue.

What the first does not do: lines from right to left or vertical, the first side of
the two-value form, boxes scrolled sideways (the ellipsis scrolls with the
text), an image or an inline block that crosses the edge (cut as before).

The crate's tests (`tests/`) are not in the copy. To be proposed to Servo, and
removed once a published version paints `text-overflow`.

Licence: MPL-2.0, Servo's (header of each source file).
