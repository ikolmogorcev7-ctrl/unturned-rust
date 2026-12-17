//! First-fit cursor for identical ground drops. One bit per column, with
//! rows allocated only through the lowest occupied cell.
use super::*;

const _: () = assert!(MAX_SIDE <= u16::BITS as u16);

pub(super) struct GroundSlots {
    grid: Grid,
    def: Definition,
    rows: Vec<u16>,
    turn: u8,
    row: u16,
}

fn mask(x: u16, width: u16) -> u16 {
    (u16::MAX >> (u16::BITS as u16 - width)) << x
}

impl GroundSlots {
    pub(super) fn new(inv: &Inventory, kind: DefinitionId) -> Self {
        let mut slots = Self {
            grid: inv.nearby,
            def: inv.definitions[&kind],
            rows: Vec::new(),
            turn: 0,
            row: 0,
        };
        for item in &inv.items {
            if let Some(p) = item.place
                && p.page == slots.grid.page
            {
                let [w, h] = inv.definitions[&item.kind].footprint(p.turn);
                slots.occupy(p.cell[1], h, mask(p.cell[0], w));
            }
        }
        slots
    }

    fn occupy(&mut self, y: u16, h: u16, bits: u16) {
        let end = usize::from(y + h);
        if self.rows.len() < end {
            self.rows.resize(end, 0);
        }
        for row in &mut self.rows[usize::from(y)..end] {
            *row |= bits;
        }
    }

    pub(super) fn take(&mut self) -> Result<Place, Reject> {
        let [cols, height] = self.grid.size;
        while self.turn <= u8::from(self.def.size[0] != self.def.size[1]) {
            let [w, h] = self.def.footprint(self.turn);
            if w <= cols && h <= height {
                while self.row <= height - h {
                    let y = self.row;
                    let occupied = self
                        .rows
                        .iter()
                        .skip(usize::from(y))
                        .take(usize::from(h))
                        .fold(0u16, |bits, row| bits | row);
                    for x in 0..=cols - w {
                        let bits = mask(x, w);
                        if occupied & bits == 0 {
                            self.occupy(y, h, bits);
                            return Ok(Place {
                                page: self.grid.page,
                                cell: [x, y],
                                turn: self.turn,
                            });
                        }
                    }
                    // No removals during a batch, so rejected rows stay full.
                    self.row += 1;
                }
            }
            self.row = 0;
            self.turn += 1;
        }
        Err(Reject::Full)
    }
}
