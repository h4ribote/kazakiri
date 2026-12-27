//! Finds things by their place.

use glam::DVec2;

/// Cells along the side of a block.
const BLOCK: usize = 32;
/// Stands for a block without items.
const NONE: u32 = u32::MAX;

/// Square cells over the area that contains all items, each with the items that reach into it. Only blocks of cells with items take memory.
#[derive(Clone, Default)]
pub(crate) struct Grid {
    side: f64,
    low: DVec2,
    columns: usize,
    rows: usize,
    /// Items reach beyond the limit of the grid, and are found in the cells at its edge.
    cut: bool,
    /// Number of every block among those with items.
    blocks: Vec<u32>,
    /// Where the items of every cell of these blocks begin in `items`, and at the end the number of all of them.
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl Grid {
    /// Takes the lowest and the highest corner of every item in the order of their numbers. The cells lie within a limit from the center of the map to every side.
    pub fn new(side: f64, limit: f64, boxes: &[(DVec2, DVec2)]) -> Grid {
        if boxes.is_empty() {
            return Grid::default();
        }
        let low = boxes.iter().fold(DVec2::INFINITY, |low, b| low.min(b.0));
        let high = boxes.iter().fold(DVec2::NEG_INFINITY, |high, b| high.max(b.1));
        let within = |p: DVec2| p.clamp(DVec2::splat(-limit), DVec2::splat(limit));
        let size = ((within(high) - within(low)) / side).floor().as_usizevec2() + 1;
        let mut grid = Grid { side, low: within(low), columns: size.x, rows: size.y, cut: low != within(low) || high != within(high), ..Grid::default() };
        grid.blocks = vec![NONE; size.x.div_ceil(BLOCK) * size.y.div_ceil(BLOCK)];
        let mut count = 0;
        for (low, high) in boxes {
            for (x, y) in grid.cells(*low, *high) {
                let block = &mut grid.blocks[y / BLOCK * size.x.div_ceil(BLOCK) + x / BLOCK];
                if *block == NONE {
                    *block = count;
                    count += 1;
                }
            }
        }
        grid.starts = vec![0; count as usize * BLOCK * BLOCK + 1];
        for (low, high) in boxes {
            for cell in grid.cells(*low, *high) {
                let start = grid.start(cell).expect("the blocks of all items exist");
                grid.starts[start + 1] += 1;
            }
        }
        for i in 1..grid.starts.len() {
            grid.starts[i] += grid.starts[i - 1];
        }
        let mut next = grid.starts.clone();
        grid.items = vec![0; grid.starts[grid.starts.len() - 1] as usize];
        for (item, (low, high)) in boxes.iter().enumerate() {
            for cell in grid.cells(*low, *high) {
                let start = grid.start(cell).expect("the blocks of all items exist");
                grid.items[next[start] as usize] = item as u32;
                next[start] += 1;
            }
        }
        grid
    }

    /// Cells that a rectangle touches, by column and row.
    fn cells(&self, low: DVec2, high: DVec2) -> impl Iterator<Item = (usize, usize)> + use<> {
        let last = DVec2::new(self.columns as f64, self.rows as f64) - 1.0;
        let (mut from, mut to) = (((low - self.low) / self.side).floor().max(DVec2::ZERO), ((high - self.low) / self.side).floor().min(last));
        if self.cut {
            (from, to) = (from.min(last), to.max(DVec2::ZERO));
        }
        // An empty grid has no cells, and rectangles beside a grid touch none.
        let columns = if self.columns == 0 || to.x < from.x || to.y < from.y { 0..0 } else { from.x as usize..to.x as usize + 1 };
        let rows = from.y as usize..to.y.max(0.0) as usize + 1;
        columns.flat_map(move |x| rows.clone().map(move |y| (x, y)))
    }

    /// Index in `starts` of a cell, or `None` if its block has no items.
    fn start(&self, (x, y): (usize, usize)) -> Option<usize> {
        let block = self.blocks[y / BLOCK * self.columns.div_ceil(BLOCK) + x / BLOCK];
        (block != NONE).then(|| block as usize * BLOCK * BLOCK + y % BLOCK * BLOCK + x % BLOCK)
    }

    fn of(&self, cell: (usize, usize)) -> &[u32] {
        self.start(cell).map_or(&[], |start| &self.items[self.starts[start] as usize..self.starts[start + 1] as usize])
    }

    /// Items that may reach a place, in the order of their numbers.
    pub fn at(&self, p: DVec2) -> &[u32] {
        self.cells(p, p).next().map_or(&[], |cell| self.of(cell))
    }

    /// Items that may reach into a rectangle, each once and in the order of their numbers.
    pub fn within(&self, low: DVec2, high: DVec2) -> Vec<u32> {
        let mut found: Vec<u32> = self.cells(low, high).flat_map(|cell| self.of(cell)).copied().collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// Items that may touch a line, each once and in the order of their numbers. Beyond the limit of the grid, lines find nothing.
    pub fn along(&self, a: DVec2, b: DVec2) -> Vec<u32> {
        // Every column of cells that the line passes contributes the rows that it passes there.
        let mut found = vec![];
        let (a, b) = if a.x <= b.x { (a, b) } else { (b, a) };
        let column = |x: f64| ((x - self.low.x) / self.side).floor();
        let (first, last) = (column(a.x).max(0.0), column(b.x).min(self.columns as f64 - 1.0));
        let row = |x: f64| if b.x - a.x < 1e-9 { None } else { Some(a.y + (b.y - a.y) * ((x - a.x) / (b.x - a.x)).clamp(0.0, 1.0)) };
        let mut c = first;
        while c <= last {
            let west = self.low.x + c * self.side;
            let (from, to) = (row(west).unwrap_or(a.y), row(west + self.side).unwrap_or(b.y));
            let x = west + self.side / 2.0;
            // A margin keeps lines along the edge of a cell from missing it.
            found.extend(self.cells(DVec2::new(x, from.min(to) - 1e-6), DVec2::new(x, from.max(to) + 1e-6)).flat_map(|cell| self.of(cell)).copied());
            c += 1.0;
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::Dice;

    #[test]
    fn items_are_found_wherever_they_reach() {
        let mut dice = Dice::new(4);
        let mut place = |reach: f32| DVec2::new(dice.between(-reach, reach) as f64, dice.between(-reach, reach) as f64);
        let boxes: Vec<(DVec2, DVec2)> = (0..400).map(|_| (place(900.0), place(30.0).abs())).map(|(p, half)| (p - half, p + half)).collect();
        let grid = Grid::new(32.0, 5000.0, &boxes);
        for _ in 0..500 {
            let (a, b) = (place(1100.0), place(1100.0));
            let (low, high) = (a.min(b), a.max(b));
            let touching = |low: DVec2, high: DVec2| (0..400u32).filter(|i| boxes[*i as usize].0.cmple(high).all() && boxes[*i as usize].1.cmpge(low).all()).collect::<Vec<_>>();
            let found = grid.within(low, high);
            assert!(found.is_sorted() && touching(low, high).iter().all(|i| found.contains(i)));
            assert!(touching(a, a).iter().all(|i| grid.at(a).contains(i)));
            // Along the line, every item that contains one of its points is found, and far fewer than in the whole rectangle.
            let along = grid.along(a, b);
            for s in 0..=2000 {
                let p = a.lerp(b, s as f64 / 2000.0);
                assert!(touching(p, p).iter().all(|i| along.contains(i)), "at {p}");
            }
            assert!(along.len() <= found.len());
        }
        assert!(Grid::default().at(DVec2::ZERO).is_empty() && Grid::default().within(DVec2::ZERO, DVec2::ONE).is_empty() && Grid::default().along(DVec2::ZERO, DVec2::ONE).is_empty());
    }

    #[test]
    fn far_items_are_found_without_cells_for_the_way_to_them() {
        let around = |x: f64, y: f64| (DVec2::new(x, y) - 5.0, DVec2::new(x, y) + 5.0);
        // Two items at the corners of a large map, one far beyond it and one that is wider than everything.
        let boxes = [around(-250e3, -250e3), around(250e3, 250e3), around(4e14, -3e11), (DVec2::new(-1e12, 0.0), DVec2::new(1e12, 10.0))];
        let grid = Grid::new(32.0, 260e3, &boxes);
        assert!(grid.starts.len() < 2_000_000 && grid.blocks.len() < 400_000, "{} cells in {} blocks", grid.starts.len(), grid.blocks.len());
        for (i, (low, high)) in boxes.iter().enumerate() {
            assert!(grid.within(*low, *high).contains(&(i as u32)) && grid.at((*low + *high) / 2.0).contains(&(i as u32)), "{i}");
        }
        assert!(grid.within(DVec2::splat(-1000.0), DVec2::splat(-900.0)).is_empty());
    }
}
