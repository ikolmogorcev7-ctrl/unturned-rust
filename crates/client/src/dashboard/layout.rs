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
    pub limit: [f32; 2],
    pub split: bool,
}
impl Layout {
    pub fn new(size: [u32; 2], scale: f32, inv: &Inventory) -> Self {
        let [w, h] = size.map(|x| x.max(1) as f32);
        let widest = inv
            .storage_grids()
            .map(|g| g.size[0])
            .chain([inv.hands().size[0], inv.nearby().size[0]])
            .max()
            .unwrap();
        let grid = widest as f32 * 50.;
        let scale = scale.min(w / (490. + grid)).min(h / 540.);
        let split = w >= 1350. && w / scale >= 490. + 2. * grid;
        let mut layout = Self {
            scale,
            size: [w, h],
            cell: 50. * scale,
            split,
            ..Self::default()
        };
        layout.rebuild(inv);
        layout
    }
    pub fn visible(&self, r: Rect) -> bool {
        r.y >= self.top() - 0.1 && r.y + r.height <= self.bottom() + 0.1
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
            .find(|bar| bar.track.contains(c))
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
        self.rebuild_with_margin(inv, 0);
    }
    // PlayerDashboardInventoryUI preserves the grid and scroll position
    // while taking items. Only reopening Nearby resets the spare rows.
    pub fn refresh_open(&mut self, inv: &Inventory) {
        let rows = self.sections.last().map_or(0, |s| s.grid.size[1]);
        self.rebuild_with_margin(inv, rows);
    }
    fn rebuild_with_margin(&mut self, inv: &Inventory, previous: u32) {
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
        let used = inv
            .items()
            .iter()
            .filter_map(|item| {
                let p = item.place.filter(|p| p.page == nearby.page)?;
                Some(p.cell[1] + inv.definition(item.kind)?.footprint(p.turn)[1])
            })
            .max()
            .unwrap_or(0);
        nearby.size[1] = nearby.size[1].min(used.saturating_add(3).max(previous));
        push(nearby, None, usize::from(self.split));
        self.limit = cursor.map(|y| (y - self.bottom() - 30. * s).max(0.));
        for n in 0..2 {
            self.scroll[n] = self.scroll[n].min(self.limit[n]);
        }
        for sec in &mut self.sections {
            if self.limit[sec.column] > 0. {
                sec.header.width -= 30. * s;
            }
            sec.header.y -= self.scroll[sec.column];
            sec.body.y -= self.scroll[sec.column];
        }
    }
    pub fn wheel(&mut self, x: f32, lines: f32) {
        let col = usize::from(self.split && x >= (self.size[0] + 410. * self.scale) * 0.5);
        self.scroll_to(col, self.scroll[col] - lines * self.cell);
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
    fn scroll_to(&mut self, col: usize, value: f32) {
        let old = self.scroll[col];
        self.scroll[col] = value.clamp(0., self.limit[col]);
        for sec in self.sections.iter_mut().filter(|s| s.column == col) {
            sec.body.y += old - self.scroll[col];
            sec.header.y += old - self.scroll[col];
        }
    }
    pub fn area(&self, p: Place, span: Size) -> Option<Rect> {
        if let Some(r) = self.slots().get(usize::from(p.page)) {
            let [w, h] = span.map(|s| s as f32);
            let scale = self.cell.min(r.width / w).min(r.height / h);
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
        let mut cell = [0; 2];
        for a in 0..2 {
            let last = s.grid.size[a].checked_sub(span[a])?;
            let origin = [s.body.x, s.body.y][a];
            // SleekItems supplies an integer cell. PlayerDashboardInventoryUI
            // truncates the signed pivot separately before clamping the origin.
            let over = ((cursor[a] - origin) / self.cell).floor();
            cell[a] = (over - grab[a].trunc()).clamp(0., last as f32) as u32;
        }
        let place = Place {
            page: s.grid.page,
            cell,
            turn,
        };
        self.visible(self.area(place, span)?).then_some(place)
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
