/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Hubio (see HUBIO.md): backgrounds seen through something.
//!
//! - Through a mask (`mask-image`): how many sites draw their icons, a colour
//!   behind the shape of an image. Servo painted the whole square. The shape is
//!   painted in the colour instead; nothing else of the element is masked.
//! - Through the text (`background-clip: text`): the titles in a gradient.
//!   Servo painted the gradient as a block. Each letter is painted in the
//!   colour of the gradient at its place.

use std::rc::Rc;

use style::color::AbsoluteColor;
use style::computed_values::background_clip::single_value::T as Clip;
use style::properties::ComputedValues;
use style::values::computed::Image;
use style::values::computed::image::Gradient;
use webrender_api::units::{LayoutPoint, LayoutRect, LayoutVector2D};
use webrender_api::{self as wr, ColorF};

use super::background::{BackgroundPainter, Tiles, get_cyclic, layout_tiles};
use super::conversions::ToWebRender as _;
use super::gradient::{self, WebRenderGradient};
use super::{BuilderForBoxFragment, DisplayListBuilder, TraversalState, rgba};
use crate::replaced::NaturalSizes;

/// The background that shows through a text.
#[derive(Clone, Debug)]
pub(crate) enum TextInk {
    Flat(ColorF),
    Linear {
        start: LayoutPoint,
        /// From the start to the end.
        line: LayoutVector2D,
        stops: Vec<wr::GradientStop>,
        repeats: bool,
    },
}

fn mix(a: ColorF, b: ColorF, t: f32) -> ColorF {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    ColorF::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
}

fn color_at(stops: &[wr::GradientStop], at: f32) -> ColorF {
    let after = stops.iter().position(|stop| stop.offset >= at);
    match after {
        Some(0) => stops[0].color,
        Some(i) => {
            let (from, to) = (stops[i - 1], stops[i]);
            let length = to.offset - from.offset;
            let t = if length > 0. { (at - from.offset) / length } else { 1. };
            mix(from.color, to.color, t)
        },
        None => stops.last().map_or(ColorF::TRANSPARENT, |stop| stop.color),
    }
}

impl TextInk {
    pub(crate) fn of(style: &ComputedValues, border_box: LayoutRect) -> Option<Rc<Self>> {
        let background = style.get_background();
        let through_text =
            |layer: &usize| *get_cyclic(&background.background_clip.0, *layer) == Clip::Text;
        let images = &background.background_image.0;
        if !(0..images.len()).any(|layer| through_text(&layer)) {
            return None;
        }
        let gradient = (0..images.len())
            .filter(through_text)
            .find_map(|layer| match &images[layer] {
                Image::Gradient(gradient) => Some(&**gradient),
                _ => None,
            });
        Some(Rc::new(match gradient {
            Some(Gradient::Linear {
                items,
                direction,
                color_interpolation_method,
                flags,
                ..
            }) => {
                let (start, end, stops, extend) = gradient::linear(
                    style,
                    items,
                    direction,
                    color_interpolation_method,
                    *flags,
                    border_box.size(),
                );
                Self::Linear {
                    start: border_box.min + start.to_vector(),
                    line: end - start,
                    stops,
                    repeats: extend == wr::ExtendMode::Repeat,
                }
            },
            // Close enough: these are rare behind a text.
            Some(other) => Self::Flat(gradient::middle_color(style, other)),
            None => {
                let color = style.resolve_color(&background.background_color);
                // An image: the text is at least there.
                let color = if color.alpha > 0. {
                    color
                } else {
                    let text = style.get_inherited_text().color;
                    AbsoluteColor { alpha: 1., ..text }
                };
                Self::Flat(rgba(color))
            },
        }))
    }

    fn at(&self, point: LayoutPoint) -> ColorF {
        match self {
            Self::Flat(color) => *color,
            Self::Linear {
                start,
                line,
                stops,
                repeats,
            } => {
                let length = line.square_length();
                let mut at = if length > 0. {
                    (point - *start).dot(*line) / length
                } else {
                    1.
                };
                if *repeats && let (Some(first), Some(last)) = (stops.first(), stops.last()) {
                    let period = last.offset - first.offset;
                    if period > 0. {
                        at = first.offset + (at - first.offset).rem_euclid(period);
                    }
                }
                color_at(stops, at)
            },
        }
    }

    /// The runs of glyphs of a same colour. `middle`: from the origin of a
    /// glyph on its baseline to about its middle.
    pub(crate) fn runs(
        &self,
        glyphs: &[wr::GlyphInstance],
        middle: LayoutVector2D,
    ) -> Vec<(std::ops::Range<usize>, ColorF)> {
        // Colours the eye doesn't tell apart make one run.
        let same = |a: ColorF, b: ColorF| {
            [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a]
                .iter()
                .all(|d| d.abs() < 1. / 128.)
        };
        let mut runs: Vec<(std::ops::Range<usize>, ColorF)> = Vec::new();
        for (index, glyph) in glyphs.iter().enumerate() {
            let color = self.at(glyph.point + middle);
            match runs.last_mut() {
                Some((run, current)) if same(*current, color) => run.end = index + 1,
                _ => runs.push((index..index + 1, color)),
            }
        }
        runs
    }
}

/// Whether this layer of the background only shows through the text.
pub(super) fn is_through_text(style: &ComputedValues, layer_index: usize) -> bool {
    *get_cyclic(&style.get_background().background_clip.0, layer_index) == Clip::Text
}

impl BuilderForBoxFragment<'_> {
    /// Paints the colour of the background through the masks of the element.
    /// `false` when it has none.
    pub(super) fn paint_color_through_masks(
        &self,
        builder: &mut DisplayListBuilder,
        state: &TraversalState,
        painter: &BackgroundPainter,
        color: AbsoluteColor,
    ) -> bool {
        let svg = painter.style.get_svg();
        let masks = &svg.mask_image.0;
        if painter.has_override() || masks.iter().all(|mask| matches!(mask, Image::None)) {
            return false;
        }
        let node = self.fragment.base.tag.map(|tag| tag.node);
        let color = rgba(color);
        for (index, mask) in masks.iter().enumerate() {
            let area = self.border_rect;
            let mut common = builder.common_properties(state, area, painter.style);
            if let Some(clip) = self.border_edge_clip(builder, state, false) {
                common.clip_chain_id = clip;
            }
            let tiles = Tiles {
                size: get_cyclic(&svg.mask_size.0, index),
                repeat: get_cyclic(&svg.mask_repeat.0, index),
                x: get_cyclic(&svg.mask_position_x.0, index),
                y: get_cyclic(&svg.mask_position_y.0, index),
            };
            if let Image::Gradient(gradient) = mask {
                let Some(tiled) = layout_tiles(area, area, tiles, NaturalSizes::empty()) else {
                    continue;
                };
                let tint = |stops: &mut Vec<wr::GradientStop>| {
                    for stop in stops {
                        stop.color = ColorF {
                            a: color.a * stop.color.a,
                            ..color
                        };
                    }
                };
                match gradient::build_with(painter.style, gradient, tiled.size, builder, &tint) {
                    WebRenderGradient::Linear(gradient) => builder.wr().push_gradient(
                        &common,
                        tiled.bounds,
                        gradient,
                        tiled.size,
                        tiled.spacing,
                    ),
                    WebRenderGradient::Radial(gradient) => builder.wr().push_radial_gradient(
                        &common,
                        tiled.bounds,
                        gradient,
                        tiled.size,
                        tiled.spacing,
                    ),
                    WebRenderGradient::Conic(gradient) => builder.wr().push_conic_gradient(
                        &common,
                        tiled.bounds,
                        gradient,
                        tiled.size,
                        tiled.spacing,
                    ),
                }
                continue;
            }
            // Not there yet, or broken: nothing shows through.
            let Some((image, size)) =
                node.and_then(|node| builder.image_resolver.resolve_silhouette(node, mask))
            else {
                continue;
            };
            let natural = NaturalSizes::from_width_and_height(size.width, size.height);
            let Some(tiled) = layout_tiles(area, area, tiles, natural) else {
                continue;
            };
            let scale = builder.device_pixel_ratio.get();
            let device_size = euclid::Size2D::new(
                tiled.size.width * scale,
                tiled.size.height * scale,
            )
            .to_i32();
            let Some(key) =
                builder
                    .image_resolver
                    .image_key_from_cached_image(&image, device_size, node)
            else {
                continue;
            };
            builder.wr().push_repeating_image(
                &common,
                tiled.bounds,
                tiled.size,
                tiled.spacing,
                painter.style.get_image_rendering().to_webrender(),
                wr::AlphaType::PremultipliedAlpha,
                key,
                color,
            );
        }
        builder.mark_is_paintable();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_between_two_stops() {
        let stop = |offset, color| wr::GradientStop { offset, color };
        let stops = [stop(0., ColorF::BLACK), stop(1., ColorF::WHITE)];
        assert_eq!(color_at(&stops, 0.5).r, 0.5);
        assert_eq!(color_at(&stops, -1.), ColorF::BLACK);
        assert_eq!(color_at(&stops, 2.), ColorF::WHITE);
    }
}
