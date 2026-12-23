use gpui::{
    AlignItems, AlignSelf, AnyElement, App, Bounds, Display, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Style, Window, point, px, relative,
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
        let middle = f32::midpoint(self.row_top, self.row_bottom);
        let wanted = (self.capitals.round() / 2.0 + middle + 0.5).floor();
        let painted = (self.baseline - 0.5).ceil();

        wanted - painted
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
}
