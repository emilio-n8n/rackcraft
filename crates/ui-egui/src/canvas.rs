//! Vector canvas rendering and view transform.

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2,
    vec2,
};
use rackcraft_engine::{
    Arrow, Canvas, Color, ConnectorEnd, ConnectorId, Document, DrawPath, Item, LineStyle,
    PathCommand, Point, Rect as DocRect, ResizeHandle, Routing, Size, SnapKind, SnapResult,
};
use rackcraft_io::Master;

use crate::theme;

/// Zoom and pan state for the central canvas.
#[derive(Debug, Clone)]
pub struct View {
    /// Pixels per millimetre.
    pub zoom: f32,
    /// Pan offset from the canvas area's top-left, in pixels.
    pub pan: Vec2,
    /// Whether the view has been fitted once.
    pub initialized: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            zoom: 0.55,
            pan: Vec2::new(32.0, 32.0),
            initialized: false,
        }
    }
}

impl View {
    /// Fit a document canvas inside a screen area with a margin.
    #[cfg(test)]
    pub fn fit(&mut self, area: Rect, canvas: &Canvas) {
        let bounds = DocRect::new(
            0.0,
            0.0,
            canvas.width_mm.max(1.0),
            canvas.height_mm.max(1.0),
        );
        self.fit_bounds(area, bounds, 36.0);
    }

    /// Fit an arbitrary document-space rectangle inside a screen area.
    ///
    /// The workspace is infinite: fitting uses the content bounds, not the
    /// saved page size, so a large map or a 42U rack fills the view.
    pub fn fit_bounds(&mut self, area: Rect, bounds: DocRect, margin: f32) {
        let width = bounds.width.max(1.0) as f32;
        let height = bounds.height.max(1.0) as f32;
        let margin = margin.max(0.0);
        let available_w = (area.width() - margin * 2.0).max(60.0);
        let available_h = (area.height() - margin * 2.0).max(60.0);
        self.zoom = (available_w / width)
            .min(available_h / height)
            .clamp(0.04, 8.0);
        self.pan = Vec2::new(
            area.width() * 0.5 - (bounds.x as f32 + width * 0.5) * self.zoom,
            area.height() * 0.5 - (bounds.y as f32 + height * 0.5) * self.zoom,
        );
        self.initialized = true;
    }

    /// Fit content with padding when the view has never been initialized.
    pub fn ensure_fit_bounds(&mut self, area: Rect, bounds: DocRect, margin: f32) {
        if !self.initialized || !area.width().is_finite() || area.width() < 10.0 {
            self.fit_bounds(area, bounds, margin);
        }
    }

    /// Reset to the default infinite workspace view (no content to fit).
    pub fn reset_default(&mut self) {
        *self = Self::default();
        self.initialized = true;
    }

    /// Convert a document point (mm) to screen coordinates.
    #[must_use]
    pub fn doc_to_screen(&self, origin: Pos2, point: Point) -> Pos2 {
        pos2(
            origin.x + self.pan.x + point.x as f32 * self.zoom,
            origin.y + self.pan.y + point.y as f32 * self.zoom,
        )
    }

    /// Convert a screen position to document millimetres.
    #[must_use]
    pub fn screen_to_doc(&self, origin: Pos2, screen: Pos2) -> Point {
        let zoom = self.zoom.max(1e-6);
        Point::new(
            f64::from((screen.x - origin.x - self.pan.x) / zoom),
            f64::from((screen.y - origin.y - self.pan.y) / zoom),
        )
    }

    /// Rectangle of the document canvas in screen coordinates.
    #[cfg(test)]
    #[must_use]
    pub fn canvas_rect(&self, origin: Pos2, canvas: &Canvas) -> Rect {
        Rect::from_min_size(
            pos2(origin.x + self.pan.x, origin.y + self.pan.y),
            vec2(
                canvas.width_mm as f32 * self.zoom,
                canvas.height_mm as f32 * self.zoom,
            ),
        )
    }

    /// Zoom around a screen point, keeping the point under the cursor stable.
    pub fn zoom_around(&mut self, area: Rect, screen: Pos2, factor: f32) {
        let before = self.screen_to_doc(area.min, screen);
        self.zoom = (self.zoom * factor).clamp(0.06, 24.0);
        self.pan = Vec2::new(
            screen.x - area.min.x - before.x as f32 * self.zoom,
            screen.y - area.min.y - before.y as f32 * self.zoom,
        );
    }

    /// Zoom around the centre of `area`.
    pub fn zoom_at_center(&mut self, area: Rect, factor: f32) {
        self.zoom_around(area, area.center(), factor);
    }

    /// Reset the zoom to 100% while keeping the view centre stable.
    pub fn reset_zoom(&mut self, area: Rect) {
        let center = area.center();
        let anchor = self.screen_to_doc(area.min, center);
        self.zoom = 1.0;
        self.pan = Vec2::new(
            center.x - area.min.x - anchor.x as f32,
            center.y - area.min.y - anchor.y as f32,
        );
        self.initialized = true;
    }

    /// Zoom relative to the current zoom (percent readout).
    #[must_use]
    pub fn zoom_percent(&self) -> u32 {
        (self.zoom * 100.0).round().max(1.0) as u32
    }
}

/// Screen rectangle of a placed item (or a resize preview).
#[must_use]
pub fn item_screen_rect(area: Rect, view: &View, position: Point, size: Size) -> Rect {
    Rect::from_min_size(
        view.doc_to_screen(area.min, position),
        vec2(
            size.width as f32 * view.zoom,
            size.height as f32 * view.zoom,
        ),
    )
}

/// Screen positions of the eight resize handles around `bounds`.
#[must_use]
pub fn handle_positions(bounds: Rect) -> [(ResizeHandle, Pos2); 8] {
    [
        (ResizeHandle::TopLeft, bounds.left_top()),
        (ResizeHandle::Top, bounds.center_top()),
        (ResizeHandle::TopRight, bounds.right_top()),
        (ResizeHandle::Right, bounds.right_center()),
        (ResizeHandle::BottomRight, bounds.right_bottom()),
        (ResizeHandle::Bottom, bounds.center_bottom()),
        (ResizeHandle::BottomLeft, bounds.left_bottom()),
        (ResizeHandle::Left, bounds.left_center()),
    ]
}

/// Find the resize handle under `pointer`, if any.
#[must_use]
pub fn hit_test_handle(bounds: Rect, pointer: Pos2, radius: f32) -> Option<ResizeHandle> {
    let radius = radius.max(1.0);
    handle_positions(bounds)
        .into_iter()
        .filter_map(|(handle, position)| {
            let distance = pointer.distance(position);
            (distance <= radius).then_some((dispatch_distance(handle), distance, handle))
        })
        .min_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        })
        .map(|(_, _, handle)| handle)
}

fn dispatch_distance(handle: ResizeHandle) -> u8 {
    if handle.is_corner() { 0 } else { 1 }
}

/// Cursor icon matching a resize handle's direction.
#[must_use]
pub const fn cursor_for_handle(handle: ResizeHandle) -> CursorIcon {
    match handle {
        ResizeHandle::TopLeft | ResizeHandle::BottomRight => CursorIcon::ResizeNwSe,
        ResizeHandle::TopRight | ResizeHandle::BottomLeft => CursorIcon::ResizeNeSw,
        ResizeHandle::Left | ResizeHandle::Right => CursorIcon::ResizeHorizontal,
        ResizeHandle::Top | ResizeHandle::Bottom => CursorIcon::ResizeVertical,
    }
}

/// Paint the infinite workspace background and engineering grid.
///
/// The saved page size is only used for PDF/print; in the UI the grid covers
/// the whole canvas area so large network maps and tall racks never sit on a
/// small floating sheet.
pub fn paint_background(painter: &egui::Painter, area: Rect, view: &View, canvas: &Canvas) {
    painter.rect_filled(area, CornerRadius::ZERO, color_to_egui(canvas.background));
    if !canvas.show_grid || canvas.grid_mm <= 0.0 {
        return;
    }
    let mut spacing = canvas.grid_mm as f32 * view.zoom;
    while spacing > 0.0 && spacing < 6.0 {
        spacing *= 5.0;
    }
    if spacing < 6.0 {
        return;
    }
    let origin = pos2(area.min.x + view.pan.x, area.min.y + view.pan.y);
    let start_x = area.left() + (origin.x - area.left()).rem_euclid(spacing);
    let start_y = area.top() + (origin.y - area.top()).rem_euclid(spacing);

    let mut x = start_x;
    while x <= area.right() {
        let index = ((x - origin.x) / spacing).round() as i64;
        let colour = if index.rem_euclid(5) == 0 {
            Color32::from_rgba_unmultiplied(96, 108, 128, 35)
        } else {
            Color32::from_rgba_unmultiplied(82, 92, 110, 18)
        };
        painter.line_segment(
            [pos2(x, area.top()), pos2(x, area.bottom())],
            Stroke::new(1.0, colour),
        );
        x += spacing;
    }

    let mut y = start_y;
    while y <= area.bottom() {
        let index = ((y - origin.y) / spacing).round() as i64;
        let colour = if index.rem_euclid(5) == 0 {
            Color32::from_rgba_unmultiplied(96, 108, 128, 35)
        } else {
            Color32::from_rgba_unmultiplied(82, 92, 110, 18)
        };
        painter.line_segment(
            [pos2(area.left(), y), pos2(area.right(), y)],
            Stroke::new(1.0, colour),
        );
        y += spacing;
    }
}

/// Selection and display options for painting a document.
#[derive(Debug, Clone, Copy)]
pub struct PaintOptions {
    /// Selected item id.
    pub selected: Option<u64>,
    /// Hovered item id.
    pub hovered: Option<u64>,
    /// Optional drag/resize preview `(id, position, size)`.
    pub preview: Option<(u64, Point, Size)>,
    /// Show labels for every item, not just selected/hovered/racks.
    pub show_labels: bool,
}

/// Paint every item in painter order, including selection, ports and labels.
pub fn paint_document(
    painter: &egui::Painter,
    area: Rect,
    view: &View,
    document: &Document,
    options: PaintOptions,
) {
    if document.items.is_empty() {
        let center = area.center() + vec2(0.0, -18.0);
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            "Drop a stencil here",
            FontId::proportional(19.0),
            theme::MUTED,
        );
        painter.text(
            center + vec2(0.0, 27.0),
            egui::Align2::CENTER_CENTER,
            "Drag from the stencil browser, or press Load sample",
            FontId::proportional(12.0),
            theme::FAINT,
        );
    }

    let mut items: Vec<&Item> = document.items.iter().collect();
    items.sort_by_key(|item| (item.z_index, item.id));
    for item in items {
        let (position, size) = options
            .preview
            .filter(|(id, ..)| *id == item.id)
            .map_or((item.position, item.size), |(_, position, size)| {
                (position, size)
            });
        paint_item(
            painter,
            area,
            view,
            &ItemPaint {
                item,
                position,
                size,
                selected: options.selected == Some(item.id),
                hovered: options.hovered == Some(item.id),
                show_labels: options.show_labels,
            },
        );
    }
}

struct ItemPaint<'a> {
    item: &'a Item,
    position: Point,
    size: Size,
    selected: bool,
    hovered: bool,
    show_labels: bool,
}

fn paint_item(painter: &egui::Painter, area: Rect, view: &View, paint: &ItemPaint<'_>) {
    let ItemPaint {
        item,
        position,
        size,
        selected,
        hovered,
        show_labels,
    } = *paint;
    let origin = area.min;
    let bounds = item_screen_rect(area, view, position, size);
    if !bounds.expand(40.0).intersects(area) {
        return;
    }

    paint_art(painter, origin, view, item, position, size, None);

    if selected || hovered {
        let colour = if selected {
            if item.locked {
                theme::WARNING
            } else {
                theme::ACCENT
            }
        } else {
            theme::BORDER_STRONG
        };
        painter.rect_stroke(
            bounds.expand(2.0),
            CornerRadius::same(2),
            Stroke::new(if selected { 1.6 } else { 1.0 }, colour),
            StrokeKind::Outside,
        );
    }

    if selected && !item.locked {
        for (handle, corner) in handle_positions(bounds) {
            let handle_rect = Rect::from_center_size(
                corner,
                if handle.is_corner() {
                    vec2(6.0, 6.0)
                } else {
                    vec2(5.0, 5.0)
                },
            );
            painter.rect(
                handle_rect,
                CornerRadius::same(1),
                if handle.is_corner() {
                    theme::ACCENT
                } else {
                    theme::ACCENT_LIGHT
                },
                Stroke::new(1.0, theme::PANEL),
                StrokeKind::Inside,
            );
        }
    }

    if selected {
        // Connection points are the heart of the snapping workflow.
        if item.connection_points.len() <= 128 {
            for connection in &item.connection_points {
                let point = view.doc_to_screen(
                    origin,
                    Point::new(
                        position.x + connection.x * size.width,
                        position.y + connection.y * size.height,
                    ),
                );
                if area.contains(point) {
                    painter.circle_filled(point, 2.4, theme::SNAP);
                    painter.circle_stroke(
                        point,
                        3.6,
                        Stroke::new(1.0, Color32::from_black_alpha(120)),
                    );
                }
            }
        }
    }

    if selected || hovered || item.is_rack() || show_labels {
        let display_name = if item.locked && (selected || hovered) {
            format!("{} · locked", item.name)
        } else {
            item.name.clone()
        };
        let label = if display_name.chars().count() > 34 {
            format!("{}…", display_name.chars().take(33).collect::<String>())
        } else {
            display_name
        };
        let y = if item.is_rack() {
            bounds.top() + 7.0
        } else {
            bounds.bottom() + 3.0
        };
        painter.text(
            pos2(bounds.left(), y),
            egui::Align2::LEFT_TOP,
            label,
            FontId::proportional(if item.is_rack() { 11.5 } else { 9.5 }),
            if selected {
                if item.locked {
                    theme::WARNING
                } else {
                    theme::ACCENT_LIGHT
                }
            } else {
                theme::MUTED
            },
        );
    }
}

/// Paint a master as a placement ghost.
pub fn paint_ghost(painter: &egui::Painter, area: Rect, view: &View, item: &Item, position: Point) {
    let origin = area.min;
    let top_left = view.doc_to_screen(origin, position);
    let bounds = Rect::from_min_size(
        top_left,
        vec2(
            item.size.width as f32 * view.zoom,
            item.size.height as f32 * view.zoom,
        ),
    );
    paint_art(
        painter,
        origin,
        view,
        item,
        position,
        item.size,
        Some((theme::ACCENT, 0.42)),
    );
    painter.rect_stroke(
        bounds.expand(1.0),
        CornerRadius::same(2),
        Stroke::new(1.2, theme::ACCENT_LIGHT),
        StrokeKind::Outside,
    );
    let label = format!("{} · drop to place", item.name);
    let pos = pos2(bounds.left(), bounds.top() - 18.0);
    painter.text(
        pos,
        egui::Align2::LEFT_TOP,
        label,
        FontId::proportional(10.5),
        theme::ACCENT_LIGHT,
    );
}

/// Paint the green magnetic snap indicator.
pub fn paint_snap(painter: &egui::Painter, area: Rect, view: &View, snap: &SnapResult) {
    let Some(indicator) = snap.indicator else {
        return;
    };
    let point = view.doc_to_screen(area.min, indicator);
    if !area.expand(10.0).contains(point) {
        return;
    }
    if snap.kind == Some(SnapKind::RackUnit) {
        painter.line_segment(
            [point - vec2(150.0, 0.0), point + vec2(150.0, 0.0)],
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(84, 209, 132, 150)),
        );
    }
    painter.circle_filled(
        point,
        9.0,
        Color32::from_rgba_unmultiplied(84, 209, 132, 35),
    );
    painter.circle_filled(point, 4.2, theme::SNAP);
    painter.circle_stroke(point, 8.0, Stroke::new(1.2, theme::SNAP));
    painter.line_segment(
        [point - vec2(14.0, 0.0), point + vec2(14.0, 0.0)],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(84, 209, 132, 160)),
    );
    painter.line_segment(
        [point - vec2(0.0, 14.0), point + vec2(0.0, 14.0)],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(84, 209, 132, 160)),
    );

    let label = match snap.kind {
        Some(SnapKind::RackUnit) => "U SNAP",
        Some(SnapKind::ConnectionPoint) => "PORT SNAP",
        Some(SnapKind::Grid) => "GRID",
        None => return,
    };
    let bubble = Rect::from_min_size(point + vec2(14.0, -26.0), vec2(76.0, 18.0));
    painter.rect_filled(bubble, CornerRadius::same(4), Color32::from_rgb(24, 35, 28));
    painter.rect_stroke(
        bubble,
        CornerRadius::same(4),
        Stroke::new(1.0, theme::SNAP.gamma_multiply(0.5)),
        StrokeKind::Inside,
    );
    painter.text(
        bubble.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::monospace(9.5),
        theme::SNAP,
    );
}

/// Paint all connectors under/over the equipment layer.
pub fn paint_connectors(
    painter: &egui::Painter,
    area: Rect,
    view: &View,
    document: &Document,
    selected: Option<ConnectorId>,
    hovered: Option<ConnectorId>,
) {
    for connector in &document.connectors {
        let Some(path) = document.connector_path(connector) else {
            continue;
        };
        let points: Vec<Pos2> = path
            .iter()
            .map(|point| view.doc_to_screen(area.min, *point))
            .collect();
        if points.len() < 2 {
            continue;
        }
        let is_selected = selected == Some(connector.id);
        let is_hovered = hovered == Some(connector.id);
        let colour = color_to_egui(connector.color);
        let width = if is_selected {
            2.8
        } else if is_hovered {
            2.2
        } else {
            1.6
        };
        if is_selected {
            painter.add(egui::Shape::line(
                points.clone(),
                Stroke::new(
                    width + 3.0,
                    Color32::from_rgba_unmultiplied(232, 87, 63, 55),
                ),
            ));
        }
        let stroke = Stroke::new(width, colour);
        if connector.line_style == LineStyle::Dashed {
            painter.extend(egui::Shape::dashed_line(&points, stroke, 7.0, 4.5));
        } else {
            painter.add(egui::Shape::line(points.clone(), stroke));
        }
        if connector.arrow != Arrow::None {
            draw_connector_arrow(
                painter,
                points[points.len() - 2],
                points[points.len() - 1],
                colour,
            );
        }
        if connector.arrow == Arrow::Double {
            draw_connector_arrow(painter, points[1], points[0], colour);
        }
        if is_selected {
            for point in [points[0], *points.last().unwrap()] {
                painter.circle_filled(point, 4.0, theme::PANEL);
                painter.circle_stroke(point, 4.0, Stroke::new(1.5, theme::ACCENT_LIGHT));
            }
        }
        if !connector.label.is_empty() {
            let t = 0.28 + 0.14 * (connector.id % 4) as f32;
            let midpoint = polyline_point_at(&points, t);
            let text = connector.label.clone();
            let width = text.chars().count() as f32 * 5.2 + 8.0;
            let rect = Rect::from_center_size(midpoint, vec2(width, 15.0));
            painter.rect(
                rect,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(20, 23, 29, 220),
                Stroke::new(1.0, colour.gamma_multiply(0.55)),
                StrokeKind::Inside,
            );
            painter.text(
                midpoint,
                egui::Align2::CENTER_CENTER,
                text,
                FontId::proportional(8.5),
                colour,
            );
        }
    }
}

/// Draw every connection point in connector mode and highlight the nearest one.
pub fn paint_connector_ports(
    painter: &egui::Painter,
    area: Rect,
    view: &View,
    document: &Document,
    hovered: Option<(u64, usize)>,
    pending_start: Option<&ConnectorEnd>,
) {
    let mut drawn = 0;
    for item in &document.items {
        if item.connection_points.len() > 96 {
            continue;
        }
        for (index, connection) in item.connection_points.iter().enumerate() {
            let point = view.doc_to_screen(
                area.min,
                Point::new(
                    item.position.x + connection.x * item.size.width,
                    item.position.y + connection.y * item.size.height,
                ),
            );
            if !area.expand(8.0).contains(point) {
                continue;
            }
            drawn += 1;
            if drawn > 600 {
                return;
            }
            let is_hovered = hovered == Some((item.id, index));
            let is_start = pending_start.is_some_and(|end| {
                matches!(
                    end,
                    ConnectorEnd::ConnectionPoint {
                        item_id,
                        connection_point
                    } if *item_id == item.id && *connection_point == index
                )
            });
            let colour = if is_hovered || is_start {
                theme::SNAP
            } else {
                Color32::from_rgba_unmultiplied(84, 209, 132, 110)
            };
            if is_hovered || is_start {
                painter.circle_filled(
                    point,
                    8.0,
                    Color32::from_rgba_unmultiplied(84, 209, 132, 35),
                );
                painter.circle_stroke(point, 8.0, Stroke::new(1.3, theme::SNAP));
            }
            painter.circle_filled(point, if is_hovered { 4.0 } else { 2.0 }, colour);
            if is_hovered {
                let label = connection
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("Port {}", index + 1));
                let label_rect = Rect::from_min_size(
                    point + vec2(11.0, -23.0),
                    vec2(label.chars().count() as f32 * 5.4 + 8.0, 16.0),
                );
                painter.rect_filled(label_rect, CornerRadius::same(4), theme::PANEL);
                painter.text(
                    label_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(8.5),
                    theme::SNAP,
                );
            }
        }
    }
}

/// Dashed preview for a connector being created.
pub fn paint_connector_preview(
    painter: &egui::Painter,
    area: Rect,
    view: &View,
    start: Point,
    end: Point,
    end_is_connection: bool,
    routing: Routing,
) {
    let start = view.doc_to_screen(area.min, start);
    let end = view.doc_to_screen(area.min, end);
    let points = match routing {
        Routing::Straight => vec![start, end],
        Routing::Orthogonal => {
            let mid_x = (start.x + end.x) * 0.5;
            vec![start, pos2(mid_x, start.y), pos2(mid_x, end.y), end]
        }
    };
    painter.extend(egui::Shape::dashed_line(
        &points,
        Stroke::new(2.0, theme::ACCENT_LIGHT),
        9.0,
        5.0,
    ));
    painter.circle_filled(start, 4.5, theme::SNAP);
    painter.circle_stroke(start, 7.0, Stroke::new(1.2, theme::SNAP));
    let end_colour = if end_is_connection {
        theme::SNAP
    } else {
        theme::ACCENT_LIGHT
    };
    painter.circle_filled(end, 4.0, end_colour);
    painter.circle_stroke(end, 6.5, Stroke::new(1.2, end_colour));
}

/// Find the nearest item connection point in document space.
#[must_use]
pub fn nearest_connection(
    document: &Document,
    point: Point,
    tolerance_mm: f64,
) -> Option<(u64, usize, Point)> {
    let mut best: Option<(f64, u64, usize, Point)> = None;
    for item in &document.items {
        for (index, connection) in item.connection_points.iter().enumerate() {
            let absolute = Point::new(
                item.position.x + connection.x * item.size.width,
                item.position.y + connection.y * item.size.height,
            );
            let distance = point.distance(absolute);
            if distance <= tolerance_mm
                && best.is_none_or(|(best_distance, ..)| distance < best_distance)
            {
                best = Some((distance, item.id, index, absolute));
            }
        }
    }
    best.map(|(_, item_id, index, point)| (item_id, index, point))
}

fn draw_connector_arrow(painter: &egui::Painter, from: Pos2, tip: Pos2, colour: Color32) {
    let dir = tip - from;
    let length = dir.length().max(0.001);
    let unit = dir / length;
    let normal = vec2(-unit.y, unit.x);
    let size = 7.0;
    let wing = 3.4;
    let points = vec![
        tip,
        tip - unit * size + normal * wing,
        tip - unit * size - normal * wing,
    ];
    painter.add(egui::Shape::convex_polygon(points, colour, Stroke::NONE));
}

fn polyline_point_at(points: &[Pos2], fraction: f32) -> Pos2 {
    let total: f32 = points
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .sum();
    if total <= 0.0 {
        return points[0];
    }
    let mut remaining = total * fraction.clamp(0.0, 1.0);
    for pair in points.windows(2) {
        let length = pair[0].distance(pair[1]);
        if remaining <= length {
            let t = (remaining / length).clamp(0.0, 1.0);
            return pair[0] + (pair[1] - pair[0]) * t;
        }
        remaining -= length;
    }
    *points.last().unwrap_or(&points[0])
}

/// Paint the zoom / hint HUD without intercepting input.
pub fn paint_hud(painter: &egui::Painter, area: Rect, view: &View, document: &Document) {
    let title = format!("{}  ·  {} items", document.name, document.items.len());
    let title_pos = area.left_top() + vec2(14.0, 12.0);
    let title_rect = Rect::from_min_size(title_pos - vec2(8.0, 5.0), vec2(260.0, 22.0));
    painter.rect_filled(
        title_rect,
        CornerRadius::same(5),
        Color32::from_rgba_unmultiplied(18, 20, 26, 215),
    );
    painter.text(
        title_pos,
        egui::Align2::LEFT_TOP,
        title,
        FontId::proportional(11.0),
        theme::MUTED,
    );

    let hints = "V: select · C: connect · Drag handles to resize · Arrows nudge · Wheel zoom · Space-drag pan";
    painter.text(
        area.left_bottom() + vec2(14.0, -26.0),
        egui::Align2::LEFT_TOP,
        hints,
        FontId::proportional(10.0),
        theme::FAINT,
    );

    let zoom_text = format!("{}%", view.zoom_percent());
    let measure = Rect::from_min_size(area.right_bottom() - vec2(82.0, 32.0), vec2(68.0, 22.0));
    painter.rect_filled(
        measure,
        CornerRadius::same(5),
        Color32::from_rgba_unmultiplied(18, 20, 26, 225),
    );
    painter.rect_stroke(
        measure,
        CornerRadius::same(5),
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );
    painter.text(
        measure.center(),
        egui::Align2::CENTER_CENTER,
        zoom_text,
        FontId::monospace(10.5),
        theme::MUTED,
    );
}

/// Draw a stencil preview from the normalized artwork (no textures).
pub fn paint_master_thumbnail(painter: &egui::Painter, rect: Rect, master: &Master) {
    painter.rect_filled(rect, CornerRadius::same(4), theme::SUNKEN);
    let ratio = if master.height_mm > 0.0 {
        (master.width_mm / master.height_mm) as f32
    } else {
        1.0
    };
    let padding = 5.0;
    let available = rect.shrink(padding);
    let mut width = available.width();
    let mut height = width / ratio.max(0.01);
    if height > available.height() {
        height = available.height();
        width = height * ratio;
    }
    if width < 2.0 || height < 2.0 {
        return;
    }
    let box_rect = Rect::from_center_size(available.center(), vec2(width, height));

    for path in &master.graphics {
        let subpaths = flatten_path(path, |point| {
            pos2(
                box_rect.left() + point.x as f32 * box_rect.width(),
                box_rect.top() + point.y as f32 * box_rect.height(),
            )
        });
        for subpath in subpaths {
            if subpath.points.len() < 2 {
                continue;
            }
            let fill = path.fill.map(color_to_egui);
            let stroke = path
                .stroke
                .map(|colour| Stroke::new(0.7, color_to_egui(colour)));
            paint_subpath(painter, &subpath, fill, stroke);
        }
    }
}

fn paint_art(
    painter: &egui::Painter,
    origin: Pos2,
    view: &View,
    item: &Item,
    position: Point,
    size: Size,
    tint: Option<(Color32, f32)>,
) {
    for path in &item.graphics {
        let subpaths = flatten_path(path, |point| {
            view.doc_to_screen(
                origin,
                Point::new(
                    position.x + point.x * size.width,
                    position.y + point.y * size.height,
                ),
            )
        });
        let stroke_width = (path.stroke_width_mm as f32 * view.zoom).clamp(0.7, 5.0);
        for subpath in subpaths {
            if subpath.points.len() < 2 {
                continue;
            }
            if let Some((colour, alpha)) = tint {
                let fill = Some(colour.gamma_multiply(alpha));
                let stroke = Some(Stroke::new(1.1, colour));
                paint_subpath(painter, &subpath, fill, stroke);
            } else {
                let fill = path.fill.map(color_to_egui);
                let stroke = path
                    .stroke
                    .map(|colour| Stroke::new(stroke_width, color_to_egui(colour)));
                paint_subpath(painter, &subpath, fill, stroke);
            }
        }
    }
}

#[derive(Debug)]
struct Subpath {
    points: Vec<Pos2>,
    closed: bool,
}

fn flatten_path(path: &DrawPath, map: impl Fn(Point) -> Pos2) -> Vec<Subpath> {
    let mut subpaths = Vec::new();
    let mut points: Vec<Pos2> = Vec::new();
    let mut closed = false;

    let mut flush = |points: &mut Vec<Pos2>, closed: &mut bool| {
        if points.len() >= 2 {
            subpaths.push(Subpath {
                points: std::mem::take(points),
                closed: *closed,
            });
        } else {
            points.clear();
        }
        *closed = false;
    };

    for command in &path.commands {
        match *command {
            PathCommand::MoveTo { to } => {
                flush(&mut points, &mut closed);
                points.push(map(to));
            }
            PathCommand::LineTo { to } => points.push(map(to)),
            PathCommand::QuadTo { ctrl, to } => {
                let Some(&start) = points.last() else {
                    points.push(map(to));
                    continue;
                };
                let ctrl = map(ctrl);
                let end = map(to);
                for step in 1..=12 {
                    let t = step as f32 / 12.0;
                    points.push(quad_point(start, ctrl, end, t));
                }
            }
            PathCommand::CubicTo { c1, c2, to } => {
                let Some(&start) = points.last() else {
                    points.push(map(to));
                    continue;
                };
                let c1 = map(c1);
                let c2 = map(c2);
                let end = map(to);
                for step in 1..=16 {
                    let t = step as f32 / 16.0;
                    points.push(cubic_point(start, c1, c2, end, t));
                }
            }
            PathCommand::Close => {
                if !points.is_empty() {
                    let first = points[0];
                    points.push(first);
                    closed = true;
                }
                flush(&mut points, &mut closed);
            }
        }
    }
    flush(&mut points, &mut closed);
    subpaths
}

fn quad_point(p0: Pos2, p1: Pos2, p2: Pos2, t: f32) -> Pos2 {
    let mt = 1.0 - t;
    pos2(
        mt * mt * p0.x + 2.0 * mt * t * p1.x + t * t * p2.x,
        mt * mt * p0.y + 2.0 * mt * t * p1.y + t * t * p2.y,
    )
}

fn cubic_point(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    let t2 = t * t;
    pos2(
        mt2 * mt * p0.x + 3.0 * mt2 * t * p1.x + 3.0 * mt * t2 * p2.x + t2 * t * p3.x,
        mt2 * mt * p0.y + 3.0 * mt2 * t * p1.y + 3.0 * mt * t2 * p2.y + t2 * t * p3.y,
    )
}

fn paint_subpath(
    painter: &egui::Painter,
    subpath: &Subpath,
    fill: Option<Color32>,
    stroke: Option<Stroke>,
) {
    if subpath.points.len() < 2 {
        return;
    }
    let stroke = stroke.unwrap_or(Stroke::NONE);
    if let Some(fill) = fill.filter(|fill| fill.a() > 0) {
        let points = if subpath.closed || subpath.points.len() >= 3 {
            let mut points = subpath.points.clone();
            if points.first() != points.last()
                && let Some(first) = points.first().copied()
            {
                points.push(first);
            }
            points
        } else {
            subpath.points.clone()
        };
        painter.add(egui::Shape::convex_polygon(points, fill, stroke));
    } else if stroke != Stroke::NONE {
        if subpath.closed {
            painter.add(egui::Shape::closed_line(subpath.points.clone(), stroke));
        } else {
            painter.add(egui::Shape::line(subpath.points.clone(), stroke));
        }
    }
}

/// Convert an engine colour to egui.
#[must_use]
pub fn color_to_egui(color: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(pos2(20.0, 30.0), vec2(800.0, 600.0))
    }

    #[test]
    fn screen_document_round_trip() {
        let view = View {
            zoom: 1.4,
            pan: vec2(17.0, 9.0),
            initialized: true,
        };
        let doc = Point::new(123.0, 456.0);
        let screen = view.doc_to_screen(area().min, doc);
        let back = view.screen_to_doc(area().min, screen);
        assert!((back.x - doc.x).abs() < 1e-3);
        assert!((back.y - doc.y).abs() < 1e-3);
    }

    #[test]
    fn zoom_keeps_pointer_anchor() {
        let mut view = View::default();
        let anchor = pos2(420.0, 260.0);
        let before = view.screen_to_doc(area().min, anchor);
        view.zoom_around(area(), anchor, 1.8);
        let after = view.screen_to_doc(area().min, anchor);
        assert!((before.x - after.x).abs() < 1e-6);
        assert!((before.y - after.y).abs() < 1e-6);
    }

    #[test]
    fn fit_places_canvas_inside_area() {
        let mut view = View::default();
        let canvas = Canvas::default();
        view.fit(area(), &canvas);
        let rect = view.canvas_rect(area().min, &canvas);
        assert!(rect.width() <= area().width());
        assert!(rect.height() <= area().height());
        assert!(view.initialized);
    }

    #[test]
    fn zoom_controls_keep_center_stable() {
        let mut view = View::default();
        let anchor = area().center();
        let before = view.screen_to_doc(area().min, anchor);
        view.zoom_at_center(area(), 1.5);
        let after = view.screen_to_doc(area().min, anchor);
        assert!((before.x - after.x).abs() < 1e-4);
        assert!((before.y - after.y).abs() < 1e-4);
        assert!((view.zoom - View::default().zoom * 1.5).abs() < 1e-6);

        view.reset_zoom(area());
        assert_eq!(view.zoom, 1.0);
        let centered = view.screen_to_doc(area().min, anchor);
        assert!((centered.x - after.x).abs() < 1e-4);
        assert!((centered.y - after.y).abs() < 1e-4);
    }

    #[test]
    fn resize_handles_are_found_around_selection_bounds() {
        let bounds = Rect::from_min_size(pos2(100.0, 80.0), vec2(200.0, 100.0));
        let handles = handle_positions(bounds);
        assert_eq!(handles.len(), 8);
        assert_eq!(handles[0].0, ResizeHandle::TopLeft);
        assert!(handles[0].1.distance(bounds.left_top()) < 1e-4);
        assert_eq!(handles[4].0, ResizeHandle::BottomRight);

        assert_eq!(
            hit_test_handle(bounds, bounds.right_bottom() + vec2(2.0, -1.0), 10.0),
            Some(ResizeHandle::BottomRight)
        );
        assert_eq!(
            hit_test_handle(bounds, bounds.center_top(), 10.0),
            Some(ResizeHandle::Top)
        );
        assert_eq!(hit_test_handle(bounds, bounds.center(), 10.0), None);
    }

    #[test]
    fn fit_bounds_frames_a_42u_rack() {
        let mut view = View::default();
        let bounds = DocRect::new(0.0, 0.0, 600.0, 42.0 * 44.45);
        view.fit_bounds(area(), bounds, 36.0);
        let top_left = view.doc_to_screen(area().min, Point::new(bounds.x, bounds.y));
        let bottom_right =
            view.doc_to_screen(area().min, Point::new(bounds.right(), bounds.bottom()));
        assert!(top_left.y >= area().top() - 0.5);
        assert!(bottom_right.y <= area().bottom() + 0.5);
        assert!(view.zoom > 0.2);
        assert!(view.initialized);
    }
}
