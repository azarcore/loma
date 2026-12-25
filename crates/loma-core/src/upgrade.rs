//! Version 3 → 4: a house wall was a chain of pieces and an opening named a
//! piece by number; now every wall is one straight piece and openings name
//! the wall they're on.

use std::collections::HashMap;

use serde_json::{Value, json};
use uuid::Uuid;

use crate::geometry::{Point, Shape};
use crate::io::LoadError;

/// Pieces shorter than this (mm) are dropped.
const MIN_PIECE: f64 = 1.0;

/// Where an opening on an old piece goes.
#[derive(Clone, Copy)]
enum Move {
    /// The same distance along this wall.
    Same(Uuid),
    /// The piece is gone: this distance along a neighbour.
    To(Uuid, f64),
}

/// The id of a chain's `n`th piece (from 1). The first keeps the chain's own;
/// the others are worked out from it, so a file upgrades the same everywhere.
fn piece_id(chain: Uuid, n: usize) -> Uuid {
    match n {
        1 => chain,
        n => Uuid::new_v5(&chain, format!("wall-piece-{n}").as_bytes()),
    }
}

/// A chain's kept pieces, and where each old piece's openings go.
fn split(chain: Uuid, shape: &Shape) -> (Vec<(Uuid, Point, Point)>, Vec<Move>) {
    let ends: Vec<_> = (0..shape.edge_count())
        .filter_map(|i| shape.edge_ends(i))
        .collect();
    let keep: Vec<usize> = (0..ends.len())
        .filter(|&i| ends[i].0.distance(ends[i].1) >= MIN_PIECE)
        .collect();
    // the first kept piece carries on as the wall itself
    let id = |i: usize| match keep.first() {
        Some(&first) if first == i => chain,
        _ => piece_id(chain, i + 1),
    };
    let pieces = keep
        .iter()
        .map(|&i| (id(i), ends[i].0, ends[i].1))
        .collect();
    let moves = (0..ends.len())
        .filter_map(|i| {
            if keep.contains(&i) {
                return Some(Move::Same(id(i)));
            }
            if let Some(&next) = keep.iter().find(|&&k| k > i) {
                return Some(Move::To(id(next), 0.0));
            }
            let &last = keep.last()?;
            Some(Move::To(id(last), ends[last].0.distance(ends[last].1)))
        })
        .collect();
    (pieces, moves)
}

fn bad(what: &str) -> LoadError {
    LoadError::Migration(format!("a house {what} couldn't be read"))
}

fn uuid(v: &Value) -> Option<Uuid> {
    v.as_str().and_then(|s| Uuid::parse_str(s).ok())
}

pub(crate) fn walls_to_pieces(mut file: Value) -> Result<Value, LoadError> {
    let Some(objects) = file.get_mut("objects").and_then(Value::as_array_mut) else {
        return Ok(file);
    };
    let mut moves: HashMap<Uuid, Vec<Move>> = HashMap::new();
    let mut out = Vec::with_capacity(objects.len());
    for object in std::mem::take(objects) {
        if object["kind"]["type"] != "wall" {
            out.push(object);
            continue;
        }
        let chain = uuid(&object["id"]).ok_or_else(|| bad("wall"))?;
        let shape: Shape =
            serde_json::from_value(object["kind"]["shape"].clone()).map_err(|_| bad("wall"))?;
        let (pieces, to) = split(chain, &shape);
        for (id, start, end) in pieces {
            let mut piece = object.clone();
            piece["id"] = json!(id);
            piece["kind"] = json!({
                "type": "wall", "start": start, "end": end,
                "thickness": object["kind"]["thickness"], "height": object["kind"]["height"],
            });
            out.push(piece);
        }
        moves.insert(chain, to);
    }
    // openings whose wall or piece doesn't exist are dropped, as they always were
    out.retain_mut(|object| {
        if object["kind"]["type"] != "opening" {
            return true;
        }
        let kind = &object["kind"];
        let to = uuid(&kind["wall"])
            .and_then(|w| moves.get(&w))
            .zip(kind["segment"].as_u64())
            .and_then(|(to, segment)| to.get(segment as usize));
        let on = match to {
            Some(Move::Same(wall)) => json!({"wall": wall, "at": kind["at"]}),
            Some(Move::To(wall, at)) => json!({"wall": wall, "at": at}),
            None => return false,
        };
        object["kind"] = json!({
            "type": "opening", "on": on, "width": kind["width"], "kind": kind["kind"],
        });
        true
    });
    *objects = out;
    Ok(file)
}
