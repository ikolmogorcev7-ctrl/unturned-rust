//! SDK c8f74c43 PlayerDashboardInventoryUI:129-175,1814-1910,2556-2754.
//! Pixel geometry shared by picking and painting.
use super::*;

pub(super) fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Section {
    pub grid: Grid,
    pub owner: Option<ItemId>,
    pub header: Rect,
    pub body: Rect,
    column: usize,
    unscrolled_y: [f32; 2],
}

impl Section {
    // Repeatedly adjusting the previous Y positions can move a grab on
    // an exact cell boundary into the other row after fractional scrolling.
    fn apply_scroll(&mut self, offset: f32) {
        self.header.y = self.unscrolled_y[0] - offset;
        self.body.y = self.unscrolled_y[1] - offset;
    }
}

/// GlazierScrollView_uGUI:403-456. The handle occupies a fraction of
/// the padded track and extends ten logical pixels past each end.
pub(super) struct Scrollbar {
    pub column: usize,
    pub track: Rect,
    pub thumb: Rect,
}

#[derive(Default)]
pub(super) struct Layout {
    pub scale: f32,
    pub cell: f32,
    pub size: [f32; 2],
    pub sections: Vec<Section>,
    pub scroll: [f32; 2],
    // Rescaling an already rounded pixel offset can move a grab across a
    // cell boundary. Only scrolling or reaching a new limit changes this.
    logical_scroll: [f64; 2],
    pub limit: [f32; 2],
    pub split: bool,
}
impl Scrollbar {
    /// GlazierScrollView_uGUI:403-450. Only the handle and the padded
    /// six-unit rail have raycastable images.
    pub fn rail(&self, scale: f32) -> Rect {
        let r = self.track;
        rect(
            r.x + 7. * scale,
            r.y + 10. * scale,
            6. * scale,
            r.height - 20. * scale,
        )
    }
}

impl Layout {
    #[cfg(test)]
    pub fn new(size: [u32; 2], scale: f32, inv: &Inventory) -> Self {
        let mut layout = Self::dimensions(size, scale, inv);
        layout.rebuild(inv);
        layout
    }

    fn dimensions(size: [u32; 2], scale: f32, inv: &Inventory) -> Self {
        let [w, h] = size.map(|x| x.max(1) as f32);
        let widest = inv
            .storage_grids()
            .map(|g| g.size[0])
            .fold(inv.hands().size[0].max(inv.nearby().size[0]), u32::max);
        let grid = widest as f32 * 50.;
        let scale = scale.min(w / (490. + grid)).min(h / 540.);
        // Unlike the original nested horizontal view, these grids show
        // every column at once. Allow both vertical bars and their gaps
        // even before a pickup or a new garment makes a bar necessary.
        let split = w >= 1350. && w >= (470. + 2. * (grid + 30.)) * scale;
        Self {
            scale,
            size: [w, h],
            cell: 50. * scale,
            split,
            ..Self::default()
        }
    }

    // Recreating the GPU surface alone does not reopen the dashboard.
    // Preserve logical scroll units if both layouts use the same tracks.
    pub fn resize(
        &mut self,
        size: [u32; 2],
        scale: f32,
        inv: &Inventory,
        open: bool,
        waiting: bool,
    ) -> bool {
        let mut next = Self::dimensions(size, scale, inv);
        if self.size == next.size && self.scale == next.scale && self.split == next.split {
            return false;
        }
        next.sections = std::mem::take(&mut self.sections);
        if open {
            if next.split == self.split && self.scale > 0. {
                next.logical_scroll = self.logical_scroll;
                next.scroll = next
                    .logical_scroll
                    .map(|s| (s * f64::from(next.scale)) as f32);
            }
            if waiting {
                next.start_nearby(inv);
            } else {
                next.refresh_open(inv);
            }
        } else {
            next.rebuild(inv);
        }
        *self = next;
        true
    }
    pub fn visible(&self, r: Rect) -> bool {
        // Keep the original rectangle for UVs, rotation and the grab
        // offset. Only the scissor and cursor constrain the visible pixels.
        r.y < self.bottom() && r.y + r.height > self.top()
    }
    // GlazierScrollView_uGUI has a transparent raycast target on its content.
    // The projected square can overlap the left column. Empty space below
    // short content remains clickable, even inside the viewport.
    pub(super) fn covers_image(&self, [x, y]: [f32; 2]) -> bool {
        x >= 440. * self.scale
            && (self.top()..self.bottom()).contains(&y)
            && self
                .sections
                .iter()
                .rfind(|s| s.column == 0)
                .is_some_and(|s| y < s.body.y + s.body.height + 30. * self.scale)
    }
    pub(super) fn scroll_track(&self, c: [f32; 2]) -> Option<Scrollbar> {
        (0..self.limit.len())
            .filter_map(|column| self.scrollbar(column))
            .find(|bar| bar.thumb.contains(c) || bar.rail(self.scale).contains(c))
    }
    // PlayerDashboardInventoryUI:2576, 2716. The backdrop and each
    // scroll view own separate outside-click handlers.
    pub(super) fn drag_background(&self, [x, y]: [f32; 2]) -> Option<Option<usize>> {
        let s = self.scale;
        if !(10. * s..self.size[0] - 10. * s).contains(&x)
            || !(70. * s..self.size[1] - 10. * s).contains(&y)
        {
            return None;
        }
        let col = self
            .sections
            .iter()
            .rev()
            .find(|sec| {
                (sec.header.x..sec.header.x + sec.header.width).contains(&x)
                    && (self.top()..self.bottom()).contains(&y)
                    && y < sec.body.y + sec.body.height + 30. * s
            })
            .map(|sec| sec.column);
        Some(col)
    }
    pub fn portrait(&self) -> Rect {
        let s = self.scale;
        rect(20. * s, 140. * s, 410. * s, self.size[1] - 360. * s)
    }
    pub fn slots(&self) -> [Rect; 2] {
        let s = self.scale;
        let y = self.size[1] - 170. * s;
        [
            rect(20. * s, y, 250. * s, 150. * s),
            rect(280. * s, y, 150. * s, 150. * s),
        ]
    }
    pub fn accessory(&self, i: usize) -> Rect {
        let s = self.scale;
        rect(
            (20. + 40. * i as f32) * s,
            self.size[1] - 210. * s,
            30. * s,
            30. * s,
        )
    }
    pub fn slider(&self) -> Rect {
        let s = self.scale;
        rect(140. * s, self.size[1] - 205. * s, 290. * s, 20. * s)
    }
    pub fn top(&self) -> f32 {
        80. * self.scale
    }
    pub fn bottom(&self) -> f32 {
        self.size[1] - 20. * self.scale
    }
    pub fn rebuild(&mut self, inv: &Inventory) {
        self.rebuild_with_margin(inv, Some(0));
    }
    /// An opening starts with three rows, before any body is listed.
    pub fn start_nearby(&mut self, inv: &Inventory) {
        self.rebuild_with_margin(inv, None);
    }
    // PlayerDashboardInventoryUI preserves the grid and scroll position
    // while taking items. Only reopening Nearby resets the spare rows.
    pub fn refresh_open(&mut self, inv: &Inventory) {
        let rows = self.sections.last().map_or(0, |s| s.grid.size[1]);
        self.rebuild_with_margin(inv, Some(rows));
    }
    fn rebuild_with_margin(&mut self, inv: &Inventory, previous: Option<u32>) {
        self.sections.clear();
        let s = self.scale;
        let width = if self.split {
            (self.size[0] - 470. * s) * 0.5
        } else {
            self.size[0] - 460. * s
        };
        let mut cursor = [self.top(); 2];
        let mut push = |grid: Grid, owner, column: usize| {
            let x = 440. * s + column as f32 * (width + 10. * s);
            let y = cursor[column];
            let [w, h] = grid.size.map(|n| n as f32 * self.cell);
            let header = rect(x, y, width, 60. * s);
            let body = rect(x, y + 70. * s, w, h);
            self.sections.push(Section {
                grid,
                owner,
                header,
                body,
                column,
                unscrolled_y: [header.y, body.y],
            });
            // Original grids allocate an additional 30 px below the cells.
            cursor[column] = body.y + h + 40. * s;
        };
        push(inv.hands(), None, 0);
        let mut worn: Vec<_> = inv.worn().collect();
        worn.sort_unstable_by_key(|(_, g)| g.page);
        for (i, g) in worn {
            push(g, Some(i.id), 0);
        }
        // PlayerDashboardInventoryUI.cs:2444-2475 leaves three free rows
        // below nearby drops. Only occupied rows plus this margin are shown.
        let mut nearby = inv.nearby();
        let rows = previous.map_or(3, |minimum| {
            let used = inv
                .items()
                .iter()
                .filter_map(|item| {
                    let p = item.place.filter(|p| p.page == nearby.page)?;
                    Some(p.cell[1] + inv.definition(item.kind)?.footprint(p.turn)[1])
                })
                .max()
                .unwrap_or(0);
            used.saturating_add(3).max(minimum)
        });
        nearby.size[1] = nearby.size[1].min(rows);
        push(nearby, None, usize::from(self.split));
        // PlayerDashboardInventoryUI:1909-1910 removes only the final
        // ten-unit section gap. Keep the 30 units allocated by SleekItems.
        self.limit = cursor.map(|y| (y - self.bottom() - 10. * s).max(0.));
        for n in 0..2 {
            if self.scroll[n] > self.limit[n] {
                self.set_offset(n, self.limit[n]);
            }
        }
        for sec in &mut self.sections {
            if self.limit[sec.column] > 0. {
                sec.header.width -= 30. * s;
            }
            sec.apply_scroll(self.scroll[sec.column]);
        }
    }
    /// Content, handle and rail own their wheel events. Neighbouring
    /// columns, tabs and transparent gaps do not inherit unused movement.
    pub(super) fn wheel(&mut self, cursor: [f32; 2], pixels: f32) -> bool {
        let [x, y] = cursor;
        if !(self.top()..self.bottom()).contains(&y) {
            return false;
        }
        let column = self
            .sections
            .iter()
            .find(|sec| {
                self.limit[sec.column] > 0.
                    && (sec.header.x..sec.header.x + sec.header.width).contains(&x)
            })
            .map(|sec| sec.column)
            .or_else(|| self.scroll_track(cursor).map(|bar| bar.column));
        let Some(column) = column else {
            return false;
        };
        self.scroll_to(column, self.scroll[column] - pixels);
        true
    }
    pub fn scrollbar(&self, column: usize) -> Option<Scrollbar> {
        let limit = *self.limit.get(column)?;
        if limit <= 0. {
            return None;
        }
        let header = self
            .sections
            .iter()
            .find(|sec| sec.column == column)?
            .header;
        let width = 20. * self.scale;
        let height = self.bottom() - self.top();
        let track = rect(
            header.x + header.width + 10. * self.scale,
            self.top(),
            width,
            height,
        );
        let travel = (height - width) * (limit / (height + limit));
        let thumb = rect(
            track.x,
            track.y + travel * (self.scroll[column] / limit),
            width,
            height - travel,
        );
        Some(Scrollbar {
            column,
            track,
            thumb,
        })
    }
    pub fn drag_scroll(&mut self, column: usize, y: f32, offset: f32) {
        if let Some(b) = self.scrollbar(column) {
            let travel = b.track.height - b.thumb.height;
            if travel > 0. {
                let fraction = ((y - b.track.y - offset) / travel).clamp(0., 1.);
                self.scroll_to(column, fraction * self.limit[column]);
            }
        }
    }
    fn set_offset(&mut self, col: usize, value: f32) {
        self.scroll[col] = value;
        self.logical_scroll[col] = f64::from(value) / f64::from(self.scale);
    }
    fn scroll_to(&mut self, col: usize, value: f32) {
        self.set_offset(col, value.clamp(0., self.limit[col]));
        for sec in self.sections.iter_mut().filter(|s| s.column == col) {
            sec.apply_scroll(self.scroll[col]);
        }
    }
    // A tall weapon scales to fit. Its displayed centre is also the
    // pivot of the unscaled item, even on a fractional UI scale.
    fn slot_geometry(&self, p: Place, span: Size) -> Option<(Rect, f32)> {
        let r = *self.slots().get(usize::from(p.page))?;
        let [w, h] = span.map(|s| s as f32);
        Some((r, self.cell.min(r.width / w).min(r.height / h)))
    }
    // Use the very same grid coordinates when picking up and placing.
    // Subtracting the inset button origin introduces rounding at seams.
    fn grid_coordinates(&self, s: &Section, cursor: [f32; 2]) -> [f32; 2] {
        [
            (cursor[0] - s.body.x) / self.cell,
            (cursor[1] - s.body.y) / self.cell,
        ]
    }
    pub fn grab(&self, p: Place, span: Size, cursor: [f32; 2]) -> Option<[f32; 2]> {
        if let Some((r, cell)) = self.slot_geometry(p, span) {
            let centre = [r.x + r.width * 0.5, r.y + r.height * 0.5];
            return Some(std::array::from_fn(|i| {
                span[i] as f32 * 0.5 + (cursor[i] - centre[i]) / cell
            }));
        }
        let s = self.sections.iter().find(|s| s.grid.page == p.page)?;
        let over = self.grid_coordinates(s, cursor);
        Some(std::array::from_fn(|a| over[a] - p.cell[a] as f32))
    }
    pub fn area(&self, p: Place, span: Size) -> Option<Rect> {
        if let Some((r, scale)) = self.slot_geometry(p, span) {
            let [w, h] = span.map(|s| s as f32);
            return Some(rect(
                r.x + (r.width - w * scale) * 0.5 + self.scale,
                r.y + (r.height - h * scale) * 0.5 + self.scale,
                w * scale - 2. * self.scale,
                h * scale - 2. * self.scale,
            ));
        }
        let r = self.sections.iter().find(|s| s.grid.page == p.page)?.body;
        let [x, y] = p.cell.map(|n| n as f32 * self.cell);
        let [w, h] = span.map(|n| n as f32 * self.cell);
        let gap = self.scale;
        Some(rect(
            r.x + x + gap,
            r.y + y + gap,
            w - gap * 2.,
            h - gap * 2.,
        ))
    }
    pub fn item(&self, i: Item, catalog: &Catalog) -> Option<Rect> {
        let p = i.place?;
        self.area(p, catalog[&i.kind].definition.footprint(p.turn))
    }
    pub fn placement(
        &self,
        cursor: [f32; 2],
        span: Size,
        grab: [f32; 2],
        turn: u8,
    ) -> Option<Place> {
        if cursor[1] < self.top() || cursor[1] >= self.bottom() {
            return None;
        }
        let s = self.sections.iter().find(|s| s.body.contains(cursor))?;
        let pointer = self.grid_coordinates(s, cursor);
        let mut cell = [0; 2];
        for a in 0..2 {
            let last = s.grid.size[a].checked_sub(span[a])?;
            // SleekItems supplies an integer cell. PlayerDashboardInventoryUI
            // truncates the signed pivot separately before clamping the origin.
            let over = pointer[a].floor();
            cell[a] = (over - grab[a].trunc()).clamp(0., last as f32) as u32;
        }
        // The entire grid cell handles a drop, including the margin around
        // its button. The pointer already passed both the body and the mask.
        Some(Place {
            page: s.grid.page,
            cell,
            turn,
        })
    }
    pub fn message(&self) -> Rect {
        let s = self.scale;
        rect(
            self.size[0] * 0.5 - 200. * s,
            self.size[1] - 130. * s,
            400. * s,
            50. * s,
        )
    }
    pub fn chat(&self) -> [Rect; 3] {
        let s = self.scale;
        [
            rect(10. * s, 220. * s, 100. * s, 30. * s),
            rect(110. * s, 220. * s, 500. * s, 30. * s),
            rect(610. * s, 220. * s, 30. * s, 30. * s),
        ]
    }
}
