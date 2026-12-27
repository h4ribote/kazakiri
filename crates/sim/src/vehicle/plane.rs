//! Values for the cells of a grid without borders.

use super::way::{Cell, Table};

/// Cells along the side of a tile.
const TILE: i32 = 32;

/// Table that keeps neighboring cells together in tiles. It grows tile by tile, without a moment at which everything in it moves.
pub(super) struct Plane<T> {
    index: Table<u32>,
    tiles: Vec<Box<[T]>>,
    /// Tile that was changed last, because the next cell mostly lies in it as well.
    last: Option<(Cell, u32)>,
}

impl<T> Default for Plane<T> {
    fn default() -> Plane<T> {
        Plane { index: Table::default(), tiles: vec![], last: None }
    }
}

impl<T: Copy + Default> Plane<T> {
    fn place((x, y): Cell) -> (Cell, usize) {
        ((x.div_euclid(TILE), y.div_euclid(TILE)), (y.rem_euclid(TILE) * TILE + x.rem_euclid(TILE)) as usize)
    }

    /// Value of a cell, which is the default one until it is set.
    pub fn get(&self, cell: Cell) -> T {
        let (tile, i) = Self::place(cell);
        self.index.get(&tile).map_or_else(T::default, |t| self.tiles[*t as usize][i])
    }

    pub fn slot(&mut self, cell: Cell) -> &mut T {
        let (tile, i) = Self::place(cell);
        let n = match self.last {
            Some((last, n)) if last == tile => n,
            _ => *self.index.entry(tile).or_insert_with(|| {
                self.tiles.push(vec![T::default(); (TILE * TILE) as usize].into());
                self.tiles.len() as u32 - 1
            }),
        };
        self.last = Some((tile, n));
        &mut self.tiles[n as usize][i]
    }

    /// Number of cells for which there is room.
    pub fn len(&self) -> usize {
        self.tiles.len() * (TILE * TILE) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_keep_their_values_on_both_sides_of_the_origin() {
        let mut plane: Plane<i32> = Plane::default();
        let cells: Vec<Cell> = (-70..70).step_by(7).flat_map(|x| (-70..70).step_by(9).map(move |y| (x, y))).collect();
        cells.iter().for_each(|c| *plane.slot(*c) = c.0 * 1000 + c.1);
        assert!(cells.iter().all(|c| plane.get(*c) == c.0 * 1000 + c.1));
        assert!(plane.get((1, 1)) == 0 && plane.get((9999, -9999)) == 0 && plane.len() == 5 * 6 * 1024);
    }
}
