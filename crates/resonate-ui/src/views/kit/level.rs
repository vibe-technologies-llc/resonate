use gpui::{
    AlignItems, AlignSelf, AnyElement, App, Bounds, Display, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Style, Styled, Svg, Window, point, px,
    relative,
};

pub(crate) fn level(label: impl IntoElement) -> Level {
    Level {
        label: label.into_any_element(),
        fills: false,
    }
}

pub(crate) struct Level {
    label: AnyElement,
    fills: bool,
}

impl Level {
    pub(crate) fn filling_the_row(self) -> Self {
        Self {
            fills: true,
            ..self
        }
    }
}

pub(crate) fn level_mark(mark: Svg, size: f32) -> LevelMark {
    LevelMark {
        mark: Some(mark),
        size,
    }
}

pub(crate) struct LevelMark {
    mark: Option<Svg>,
    size: f32,
}

pub(crate) struct Marked {
    mark: AnyElement,
    laid: LayoutId,
    capitals: f32,
    size: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct Written {
    label: LayoutId,
    baseline: Pixels,
    capitals: Pixels,
}

struct InDevicePixels {
    row_top: f32,
    row_bottom: f32,
    baseline: f32,
    capitals: f32,
}

impl InDevicePixels {
    fn drop_to_the_middle(&self) -> f32 {
        let wanted = baseline_about_the_middle(self.row_top, self.row_bottom, self.capitals);
        let painted = (self.baseline - 0.5).ceil();

        wanted - painted
    }
}

fn baseline_about_the_middle(row_top: f32, row_bottom: f32, capitals: f32) -> f32 {
    let middle = f32::midpoint(row_top, row_bottom);

    (capitals.round() / 2.0 + middle + 0.5).floor()
}

fn sharing_a_middle_with_the_capitals(size: f32, capitals: f32) -> f32 {
    let whole = size.round();

    if (whole - capitals.round()) % 2.0 == 0.0 {
        whole
    } else if size < whole {
        whole - 1.0
    } else {
        whole + 1.0
    }
}

fn mark_top(row_top: f32, row_bottom: f32, capitals: f32, size: f32) -> f32 {
    baseline_about_the_middle(row_top, row_bottom, capitals) - f32::midpoint(capitals.round(), size)
}

impl Element for LevelMark {
    type RequestLayoutState = Option<Marked>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let scale = window.scale_factor();
        let text = window.text_style();
        let text_size = text.font_size.to_pixels(window.rem_size());

        let fonts = window.text_system();
        let font = fonts.resolve_font(&text.font());

        let capitals = f32::from(fonts.cap_height(font, text_size)) * scale;
        let size = sharing_a_middle_with_the_capitals(self.size * scale, capitals);

        let marked = self.mark.take().map(|mark| {
            let mut mark = mark.size(px(size / scale)).into_any_element();

            let laid = mark.request_layout(window, cx);

            Marked {
                mark,
                laid,
                capitals,
                size,
            }
        });
        let style = Style {
            display: Display::Flex,
            align_items: Some(AlignItems::Center),
            align_self: Some(AlignSelf::Stretch),
            flex_shrink: 0.0,
            ..Style::default()
        };
        let laid = window.request_layout(style, marked.as_ref().map(|marked| marked.laid), cx);

        (laid, marked)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        row: Bounds<Pixels>,
        marked: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(marked) = marked else {
            return;
        };

        let scale = window.scale_factor();
        let laid_top = window.layout_bounds(marked.laid).top();

        let top = f32::from(window.pixel_snap(laid_top)) * scale;

        let wanted = mark_top(
            f32::from(row.top()) * scale,
            f32::from(row.bottom()) * scale,
            marked.capitals,
            marked.size,
        );
        let drop = (wanted - top).round();

        window.with_element_offset(point(px(0.0), px(drop / scale)), |window| {
            marked.mark.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        marked: &mut Self::RequestLayoutState,
        (): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(marked) = marked {
            marked.mark.paint(window, cx);
        }
    }
}

impl Element for Level {
    type RequestLayoutState = Written;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let text = window.text_style();
        let size = text.font_size.to_pixels(window.rem_size());

        let line = window.pixel_snap(text.line_height.to_pixels(size.into(), window.rem_size()));
        let fonts = window.text_system();
        let font = fonts.resolve_font(&text.font());

        let above = fonts.ascent(font, size);
        let below = fonts.descent(font, size).abs();

        let baseline = (line - above - below) / 2.0 + above;
        let capitals = fonts.cap_height(font, size);

        let label = self.label.request_layout(window, cx);
        let mut style = Style {
            display: Display::Flex,
            align_items: Some(AlignItems::Center),
            align_self: Some(AlignSelf::Stretch),
            ..Style::default()
        };

        if self.fills {
            style.flex_grow = 1.0;
            style.flex_basis = relative(0.0).into();
            style.min_size.width = px(0.0).into();
        }

        let laid = window.request_layout(style, [label], cx);
        let written = Written {
            label,
            baseline,
            capitals,
        };

        (laid, written)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        row: Bounds<Pixels>,
        written: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale = window.scale_factor();
        let line_top = window.layout_bounds(written.label).top();

        let drop = InDevicePixels {
            row_top: f32::from(row.top()) * scale,
            row_bottom: f32::from(row.bottom()) * scale,
            baseline: f32::from(line_top + written.baseline) * scale,
            capitals: f32::from(written.capitals) * scale,
        }
        .drop_to_the_middle();

        window.with_element_offset(point(px(0.0), px(drop / scale)), |window| {
            self.label.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        (): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.label.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_already_in_the_middle_is_left_where_it_is() {
        let at_one_and_a_half = InDevicePixels {
            row_top: 15.0,
            row_bottom: 63.0,
            baseline: 46.1,
            capitals: 14.19,
        };

        assert_eq!(at_one_and_a_half.drop_to_the_middle(), 0.0);
    }

    #[test]
    fn a_label_rounded_up_is_brought_down_by_whole_device_pixels() {
        let at_one = InDevicePixels {
            row_top: 15.0,
            row_bottom: 46.0,
            baseline: 35.4,
            capitals: 9.82,
        };

        assert_eq!(at_one.drop_to_the_middle(), 1.0);
    }

    #[test]
    fn a_mark_shares_its_middle_with_the_capitals_at_every_common_scale() {
        const MARK: f32 = 18.0;
        const CAPITALS: f32 = 9.82;
        const ROW: f32 = 35.0;

        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for row_top in [10.0, 15.0, 15.5] {
                let row_bottom = row_top + ROW * scale;
                let capitals = CAPITALS * scale;

                let size = sharing_a_middle_with_the_capitals(MARK * scale, capitals);
                let top = mark_top(row_top, row_bottom, capitals, size);
                let baseline = baseline_about_the_middle(row_top, row_bottom, capitals);

                assert_eq!(top.fract(), 0.0, "off the device pixels at {scale}");
                assert!((size - MARK * scale).abs() <= 1.0);
                assert_eq!(
                    top + size / 2.0,
                    baseline - capitals.round() / 2.0,
                    "the mark and the capitals part at {scale}"
                );
            }
        }
    }
}
