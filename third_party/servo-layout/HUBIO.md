# servo-layout 0.9.0, patched for Hubio

A copy of the published crate `servo-layout` 0.9.0 (crates.io), with two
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

What the first does not do: lines from right to left or vertical, the first side of
the two-value form, boxes scrolled sideways (the ellipsis scrolls with the
text), an image or an inline block that crosses the edge (cut as before).

The crate's tests (`tests/`) are not in the copy. To be proposed to Servo, and
removed once a published version paints `text-overflow`.

Licence: MPL-2.0, Servo's (header of each source file).
