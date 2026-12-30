//! Map Builder, the layout: where each card goes, as a radial tree around the router or a focused switch.
//!
//! A plain function of the merged map, with no drawing in it. It does not look at status or filters,
//! so a ping or a search never moves a card. Same input, same places.

use super::{Entry, Kind, Merged, NodeId};
use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

pub const CARD_W: f32 = 184.0;
pub const LINE_H: f32 = 15.0;
const MIN_H: f32 = 46.0;
const CARD_PAD: f32 = 12.0;
/// Free space between two cards, at least.
const GAP: f32 = 18.0;
/// A tree deeper than this is cut off; nothing a person builds goes near it.
const MOST_DEPTH: u32 = 64;

/// How big a card is that shows this many lines.
pub fn card_size(lines: usize) -> [f32; 2] {
    // Never lower than the badge on its left.
    [CARD_W, (lines.max(1) as f32 * LINE_H + CARD_PAD).max(MIN_H)]
}

/// How the cards are arranged.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    /// Rings around the middle.
    #[default]
    Radial,
    /// From the top down: the router, what hangs from it, and so on, in rows.
    Tree,
    /// The same, from left to right.
    Across,
}

pub struct Options {
    pub mode: Mode,
    /// The router, or the switch that is in focus: it goes in the middle, and only what hangs below it is drawn.
    pub root: NodeId,
    /// Devices that are not on the network now stay on the map.
    pub show_unseen: bool,
    /// Devices not sorted yet are drawn on a ring around the outside (only around the router).
    pub show_unsorted: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Placed {
    pub id: NodeId,
    /// The middle of the card.
    pub pos: [f32; 2],
    pub size: [f32; 2],
    /// 0 for the root.
    pub depth: u32,
    /// On the outer ring because it is not sorted yet.
    pub unsorted: bool,
    /// How many devices a collapsed switch hides.
    pub hidden: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Link {
    pub from: NodeId,
    pub to: NodeId,
    /// The link of a device that is not sorted yet.
    pub faint: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Layout {
    pub cards: Vec<Placed>,
    pub links: Vec<Link>,
    /// Left, top, right and bottom of everything.
    pub bounds: [f32; 4],
    /// Drawn from the top down, so links leave from below a card and enter from above.
    pub tree: bool,
    /// The levels go from left to right, so links leave from the right of a card.
    pub across: bool,
}

impl Layout {
    #[cfg(test)]
    pub fn card(&self, id: &NodeId) -> Option<&Placed> {
        self.cards.iter().find(|c| c.id == *id)
    }
}

/// Where a card sits before a dragged place is looked at.
struct Slot<'a> {
    entry: &'a Entry,
    angle: f32,
    depth: u32,
    hidden: usize,
}

struct Tree<'a> {
    /// The card in the middle: it shows its branch even when that is collapsed.
    root: &'a NodeId,
    kids: HashMap<&'a NodeId, Vec<&'a Entry>>,
    weight: HashMap<&'a NodeId, f32>,
    below: HashMap<&'a NodeId, usize>,
}

impl<'a> Tree<'a> {
    fn new(merged: &'a Merged, root: &'a NodeId, show_unseen: bool) -> Self {
        let mut kids: HashMap<&NodeId, Vec<&Entry>> = HashMap::new();
        for e in merged.entries.iter().filter(|e| show_unseen || e.seen) {
            if let Some(p) = &e.parent {
                kids.entry(p).or_default().push(e);
            }
        }
        for list in kids.values_mut() {
            list.sort_by_key(|e| order(e));
        }
        Self {
            root,
            kids,
            weight: HashMap::new(),
            below: HashMap::new(),
        }
    }

    fn children(&self, e: &Entry) -> &[&'a Entry] {
        if self.is_folded(e) {
            return &[];
        }
        self.kids.get(&e.id).map_or(&[], Vec::as_slice)
    }

    fn is_folded(&self, e: &Entry) -> bool {
        e.collapsed && e.id != *self.root
    }

    /// How much room a card and what hangs below it want: a switch is as wide as its devices.
    fn weigh(&mut self, e: &'a Entry, seen: &mut HashSet<&'a NodeId>, depth: u32) -> f32 {
        if depth > MOST_DEPTH || !seen.insert(&e.id) {
            return 1.0;
        }
        let kids: Vec<&'a Entry> = self.children(e).to_vec();
        let mut w = 0.0;
        for k in kids {
            w += self.weigh(k, seen, depth + 1);
        }
        let w = w.max(1.0);
        self.weight.insert(&e.id, w);
        w
    }

    /// Every card below, hidden or not.
    fn count_below(&mut self, e: &'a Entry, seen: &mut HashSet<&'a NodeId>) -> usize {
        if !seen.insert(&e.id) {
            return 0;
        }
        let kids: Vec<&'a Entry> = self.kids.get(&e.id).cloned().unwrap_or_default();
        let n = kids.iter().map(|k| 1 + self.count_below(k, seen)).sum();
        self.below.insert(&e.id, n);
        n
    }

    /// Hands out the angles: a switch's devices share the slice the switch has.
    fn walk(
        &self,
        e: &'a Entry,
        from: f32,
        to: f32,
        depth: u32,
        out: &mut Vec<Slot<'a>>,
        seen: &mut HashSet<&'a NodeId>,
    ) {
        if depth > MOST_DEPTH || !seen.insert(&e.id) {
            return;
        }
        out.push(Slot {
            entry: e,
            angle: (from + to) / 2.0,
            depth,
            hidden: if self.is_folded(e) {
                self.below.get(&e.id).copied().unwrap_or(0)
            } else {
                0
            },
        });
        let kids = self.children(e);
        let total: f32 = kids
            .iter()
            .map(|k| self.weight.get(&k.id).copied().unwrap_or(1.0))
            .sum();
        let mut at = from;
        for k in kids {
            let w = self.weight.get(&k.id).copied().unwrap_or(1.0);
            let slice = (to - from) * w / total.max(1.0);
            self.walk(k, at, at + slice, depth + 1, out, seen);
            at += slice;
        }
    }
}

/// Switches first by name, then devices by address. Nothing the scan changes (a hostname that
/// comes and goes, a device that is away) may reorder the cards.
fn order(e: &Entry) -> (bool, String, NodeId) {
    let device = e.kind == Kind::Device;
    let name = if device {
        String::new()
    } else {
        e.name.to_lowercase()
    };
    (device, name, e.id.clone())
}

/// Smallest angle between two neighbours on a ring, going all the way round.
fn tightest(angles: &mut [f32]) -> f32 {
    if angles.len() < 2 {
        return TAU;
    }
    angles.sort_by(f32::total_cmp);
    let mut least = TAU - (angles[angles.len() - 1] - angles[0]);
    for w in angles.windows(2) {
        least = least.min(w[1] - w[0]);
    }
    least
}

/// How far from the middle a ring must be so that neighbours `step` apart do not touch.
fn ring_for(gap_angle: f32, apart: f32) -> f32 {
    let half = (gap_angle / 2.0).min(PI / 2.0);
    if half <= f32::EPSILON {
        return f32::MAX / 4.0;
    }
    apart / (2.0 * half.sin())
}

/// The smallest share of their height the rings can keep with no two cards touching.
fn flattest(cards: &[([f32; 2], [f32; 2])]) -> f32 {
    const STEPS: [f32; 5] = [0.5, 0.6, 0.7, 0.8, 0.9];
    let clear = |flat: f32| {
        cards.iter().enumerate().all(|(i, (a, sa))| {
            cards[i + 1..].iter().all(|(b, sb)| {
                (a[0] - b[0]).abs() >= (sa[0] + sb[0]) / 2.0 + GAP
                    || ((a[1] - b[1]) * flat).abs() >= (sa[1] + sb[1]) / 2.0 + GAP
            })
        })
    };
    STEPS.into_iter().find(|f| clear(*f)).unwrap_or(1.0)
}

/// Room kept between two cards side by side, and between two rows.
const SIDE_GAP: f32 = 22.0;
const ROW_GAP: f32 = 44.0;
/// Rows of the devices under one switch are closer than the rows of the tree.
const GRID_GAP: f32 = 14.0;
/// Most devices of a switch side by side before a new row starts.
const MOST_COLUMNS: usize = 6;

/// Places things on a grid of columns and rows.
struct Rows<'a> {
    tree: &'a Tree<'a>,
    cell_w: f32,
    row_h: f32,
    grid_h: f32,
    at: HashMap<&'a NodeId, [f32; 2]>,
}

impl<'a> Rows<'a> {
    /// The devices of a switch that has only devices under it go in a block of rows.
    fn block(&self, e: &Entry) -> Option<usize> {
        let kids = self.tree.children(e);
        let flat = kids.len() > 1 && kids.iter().all(|k| self.tree.children(k).is_empty());
        flat.then(|| ((kids.len() as f32 * 1.6).sqrt().ceil() as usize).clamp(2, MOST_COLUMNS))
            .map(|cols| cols.min(kids.len()))
    }

    /// How wide what hangs from a card is.
    fn span(&self, e: &Entry, depth: u32) -> f32 {
        let kids = self.tree.children(e);
        if kids.is_empty() || depth > MOST_DEPTH {
            return self.cell_w;
        }
        let w = match self.block(e) {
            Some(cols) => cols as f32 * self.cell_w,
            None => kids.iter().map(|k| self.span(k, depth + 1)).sum(),
        };
        w.max(self.cell_w)
    }

    fn put(&mut self, e: &'a Entry, left: f32, depth: u32) {
        let width = self.span(e, depth);
        self.at
            .insert(&e.id, [left + width / 2.0, depth as f32 * self.row_h]);
        let kids = self.tree.children(e);
        if depth > MOST_DEPTH {
            return;
        }
        if let Some(cols) = self.block(e) {
            let start = left + (width - cols as f32 * self.cell_w) / 2.0;
            for (i, k) in kids.iter().enumerate() {
                let x = start + ((i % cols) as f32 + 0.5) * self.cell_w;
                let y = (depth + 1) as f32 * self.row_h + (i / cols) as f32 * self.grid_h;
                self.at.insert(&k.id, [x, y]);
            }
            return;
        }
        let mut cursor = left;
        for k in kids {
            let w = self.span(k, depth + 1);
            self.put(k, cursor, depth + 1);
            cursor += w;
        }
    }
}

/// The tree from the top: the root in the middle of the first row, each row what hangs below.
fn from_the_top<'a>(
    root: &'a Entry,
    tree: &'a Tree<'a>,
    size: &impl Fn(&Entry) -> [f32; 2],
    across: bool,
) -> Layout {
    let mut slots = Vec::new();
    tree.walk(root, 0.0, TAU, 0, &mut slots, &mut HashSet::new());
    let (w, h) = slots
        .iter()
        .map(|s| size(s.entry))
        .fold((0.0f32, 0.0f32), |m, s| (m.0.max(s[0]), m.1.max(s[1])));
    let mut rows = Rows {
        tree,
        // Along the breadth cards are as tall as they are, along the levels as wide.
        cell_w: if across { h + SIDE_GAP } else { w + SIDE_GAP },
        row_h: if across { w + ROW_GAP } else { h + ROW_GAP },
        grid_h: if across { w + GRID_GAP } else { h + GRID_GAP },
        at: HashMap::new(),
    };
    rows.put(root, 0.0, 0);
    let mut cards = Vec::new();
    let mut links = Vec::new();
    for s in &slots {
        let pos = s
            .entry
            .pos
            .or_else(|| {
                rows.at
                    .get(&s.entry.id)
                    .map(|&[b, d]| if across { [d, b] } else { [b, d] })
            })
            .unwrap_or_default();
        if let Some(parent) = s.entry.parent.as_ref().filter(|_| s.depth > 0) {
            links.push(Link {
                from: parent.clone(),
                to: s.entry.id.clone(),
                faint: false,
            });
        }
        cards.push(Placed {
            id: s.entry.id.clone(),
            pos,
            size: size(s.entry),
            depth: s.depth,
            unsorted: false,
            hidden: s.hidden,
        });
    }
    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for c in &cards {
        bounds[0] = bounds[0].min(c.pos[0] - c.size[0] / 2.0);
        bounds[1] = bounds[1].min(c.pos[1] - c.size[1] / 2.0);
        bounds[2] = bounds[2].max(c.pos[0] + c.size[0] / 2.0);
        bounds[3] = bounds[3].max(c.pos[1] + c.size[1] / 2.0);
    }
    Layout {
        cards,
        links,
        bounds,
        tree: true,
        across,
    }
}

pub fn layout(merged: &Merged, opts: &Options, size: impl Fn(&Entry) -> [f32; 2]) -> Layout {
    let Some(root) = merged.entries.iter().find(|e| e.id == opts.root) else {
        return Layout::default();
    };
    let mut tree = Tree::new(merged, &root.id, opts.show_unseen);
    tree.weigh(root, &mut HashSet::new(), 0);
    tree.count_below(root, &mut HashSet::new());
    if opts.mode != Mode::Radial {
        return from_the_top(root, &tree, &size, opts.mode == Mode::Across);
    }
    let mut slots = Vec::new();
    let start = -PI / 2.0;
    tree.walk(root, start, start + TAU, 0, &mut slots, &mut HashSet::new());

    let around = opts.show_unsorted && root.kind == Kind::Router;
    let mut loose: Vec<&Entry> = if around {
        merged
            .entries
            .iter()
            .filter(|e| e.kind == Kind::Device && e.parent.is_none())
            .filter(|e| opts.show_unseen || e.seen)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };

    loose.sort_by_key(|e| order(e));

    // One distance that keeps any two cards apart, whatever their shape.
    let sizes: HashMap<&NodeId, [f32; 2]> = slots
        .iter()
        .map(|s| s.entry)
        .chain(loose.iter().copied())
        .map(|e| (&e.id, size(e)))
        .collect();
    let (w, h) = sizes
        .values()
        .fold((0.0f32, 0.0f32), |m, s| (m.0.max(s[0]), m.1.max(s[1])));
    let apart = w.hypot(h) + GAP;

    // Ring by ring, as close to the middle as the neighbours allow.
    let deepest = slots.iter().map(|s| s.depth).max().unwrap_or(0);
    let mut radius = vec![0.0f32; deepest as usize + 1];
    for d in 1..=deepest {
        let mut angles: Vec<f32> = slots
            .iter()
            .filter(|s| s.depth == d)
            .map(|s| s.angle)
            .collect();
        let needed = ring_for(tightest(&mut angles), apart);
        radius[d as usize] = needed.max(radius[d as usize - 1] + apart);
    }

    // Windows are wider than tall: press the rings flat as far as the cards allow.
    let ring: Vec<([f32; 2], [f32; 2])> = slots
        .iter()
        .map(|s| {
            let r = radius[s.depth as usize];
            ([r * s.angle.cos(), r * s.angle.sin()], sizes[&s.entry.id])
        })
        .collect();
    let flat = if around { 1.0 } else { flattest(&ring) };

    let mut cards = Vec::new();
    let mut links = Vec::new();
    for (s, (spot, _)) in slots.iter().zip(&ring) {
        let mut pos = [spot[0], spot[1] * flat];
        if let Some(p) = s.entry.pos {
            pos = p;
        }
        if let Some(parent) = s.entry.parent.as_ref().filter(|_| s.depth > 0) {
            links.push(Link {
                from: parent.clone(),
                to: s.entry.id.clone(),
                faint: false,
            });
        }
        cards.push(Placed {
            id: s.entry.id.clone(),
            pos,
            size: sizes[&s.entry.id],
            depth: s.depth,
            unsorted: false,
            hidden: s.hidden,
        });
    }
    if !loose.is_empty() {
        let n = loose.len() as f32;
        let wanted = if loose.len() > 1 {
            ring_for(TAU / n, apart)
        } else {
            0.0
        };
        let r = wanted.max(radius[deepest as usize] + apart);
        for (i, e) in loose.iter().enumerate() {
            let a = start + TAU * i as f32 / n;
            links.push(Link {
                from: root.id.clone(),
                to: e.id.clone(),
                faint: true,
            });
            cards.push(Placed {
                id: e.id.clone(),
                pos: e.pos.unwrap_or([r * a.cos(), r * a.sin()]),
                size: sizes[&e.id],
                depth: deepest + 1,
                unsorted: true,
                hidden: 0,
            });
        }
    }
    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for c in &cards {
        bounds[0] = bounds[0].min(c.pos[0] - c.size[0] / 2.0);
        bounds[1] = bounds[1].min(c.pos[1] - c.size[1] / 2.0);
        bounds[2] = bounds[2].max(c.pos[0] + c.size[0] / 2.0);
        bounds[3] = bounds[3].max(c.pos[1] + c.size[1] / 2.0);
    }
    Layout {
        cards,
        links,
        bounds,
        tree: false,
        across: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Edit, Seen, Site, merge};

    fn mac(n: u16) -> NodeId {
        NodeId::mac(&format!("02:00:00:00:{:02x}:{:02x}", n / 256, n % 256)).unwrap()
    }

    fn add_hub(site: &mut Site, name: &str, parent: &NodeId) -> NodeId {
        let edit = Edit::AddHub {
            name: name.into(),
            kind: Kind::Switch,
            parent: Some(parent.clone()),
        };
        site.apply(edit).unwrap().unwrap()
    }

    fn put(site: &mut Site, n: u16, parent: &NodeId) -> NodeId {
        let id = mac(n);
        site.apply(Edit::Place {
            id: id.clone(),
            parent: Some(parent.clone()),
            label: None,
        })
        .unwrap();
        id
    }

    fn found(n: u16) -> Seen {
        Seen {
            id: mac(n),
            ip: None,
            name: format!("d{n}"),
            friendly: String::new(),
            fresh: false,
            online: true,
            router: false,
        }
    }

    fn opts(root: &NodeId) -> Options {
        Options {
            mode: Mode::Radial,
            root: root.clone(),
            show_unseen: true,
            show_unsorted: true,
        }
    }

    fn size(_: &Entry) -> [f32; 2] {
        card_size(3)
    }

    /// A router with three switches of different size, one below another, and loose devices.
    fn busy() -> (Site, Vec<Seen>, NodeId) {
        let mut site = Site::default();
        let r = NodeId::router();
        let a = add_hub(&mut site, "A", &r);
        let b = add_hub(&mut site, "B", &r);
        let c = add_hub(&mut site, "C", &a);
        let mut n = 0;
        for (hub, count) in [(&a, 7), (&b, 2), (&c, 12), (&r, 3)] {
            for _ in 0..count {
                n += 1;
                put(&mut site, n, hub);
            }
        }
        let seen: Vec<Seen> = (1..=n + 9).map(found).collect();
        (site, seen, a)
    }

    fn overlap(a: &Placed, b: &Placed) -> bool {
        (a.pos[0] - b.pos[0]).abs() < (a.size[0] + b.size[0]) / 2.0
            && (a.pos[1] - b.pos[1]).abs() < (a.size[1] + b.size[1]) / 2.0
    }

    fn tree_opts() -> Options {
        Options {
            mode: Mode::Tree,
            show_unsorted: false,
            ..opts(&NodeId::router())
        }
    }

    #[test]
    fn in_the_hierarchy_each_row_is_below_the_one_it_hangs_from() {
        let (site, seen, _) = busy();
        let l = layout(&merge(&site, &seen), &tree_opts(), size);
        assert!(l.tree && !l.across);
        assert_eq!(l.card(&NodeId::router()).unwrap().pos[1], 0.0);
        for k in &l.links {
            let (from, to) = (l.card(&k.from).unwrap(), l.card(&k.to).unwrap());
            assert!(
                to.pos[1] > from.pos[1],
                "{:?} is not below {:?}",
                k.to,
                k.from
            );
        }
    }

    #[test]
    fn across_the_levels_go_to_the_right_and_nothing_touches() {
        let (site, seen, _) = busy();
        let o = Options {
            mode: Mode::Across,
            ..tree_opts()
        };
        let l = layout(&merge(&site, &seen), &o, size);
        assert!(l.tree && l.across);
        for k in &l.links {
            let (from, to) = (l.card(&k.from).unwrap(), l.card(&k.to).unwrap());
            assert!(
                to.pos[0] > from.pos[0],
                "{:?} is not right of {:?}",
                k.to,
                k.from
            );
        }
        for (i, x) in l.cards.iter().enumerate() {
            for y in &l.cards[i + 1..] {
                assert!(!overlap(x, y), "{:?} and {:?}", x.id, y.id);
            }
        }
    }

    #[test]
    fn in_the_hierarchy_no_two_cards_touch_and_a_parent_is_over_its_children() {
        let (site, seen, a) = busy();
        let l = layout(&merge(&site, &seen), &tree_opts(), size);
        for (i, x) in l.cards.iter().enumerate() {
            for y in &l.cards[i + 1..] {
                assert!(!overlap(x, y), "{:?} and {:?}", x.id, y.id);
            }
        }
        let kids: Vec<f32> = l
            .links
            .iter()
            .filter(|k| k.from == a)
            .map(|k| l.card(&k.to).unwrap().pos[0])
            .collect();
        let at = l.card(&a).unwrap().pos[0];
        assert!(kids.iter().cloned().fold(f32::MAX, f32::min) <= at);
        assert!(kids.iter().cloned().fold(f32::MIN, f32::max) >= at);
    }

    #[test]
    fn many_devices_under_one_switch_wrap_into_rows() {
        let mut site = Site::default();
        let r = NodeId::router();
        let hub = add_hub(&mut site, "Big", &r);
        for n in 1..=30 {
            put(&mut site, n, &hub);
        }
        let seen: Vec<Seen> = (1..=30).map(found).collect();
        let l = layout(&merge(&site, &seen), &tree_opts(), size);
        let width = l.bounds[2] - l.bounds[0];
        let rows = l
            .cards
            .iter()
            .map(|c| c.pos[1] as i32)
            .collect::<HashSet<_>>()
            .len();
        assert!(width < 8.0 * (CARD_W + SIDE_GAP), "{width}");
        assert!(rows > 3);
    }

    #[test]
    fn the_router_is_in_the_middle_and_alone_on_an_empty_map() {
        let site = Site::default();
        let l = layout(&merge(&site, &[]), &opts(&NodeId::router()), size);
        assert_eq!(l.cards.len(), 1);
        assert_eq!(l.cards[0].pos, [0.0, 0.0]);
        assert!(l.links.is_empty());
        assert!(
            layout(&merge(&site, &[]), &opts(&mac(1)), size)
                .cards
                .is_empty()
        );
    }

    #[test]
    fn the_same_input_gives_the_same_layout() {
        let (site, seen, _) = busy();
        let merged = merge(&site, &seen);
        let o = opts(&NodeId::router());
        assert_eq!(layout(&merged, &o, size), layout(&merged, &o, size));
    }

    #[test]
    fn no_two_cards_touch() {
        let (site, seen, _) = busy();
        let l = layout(&merge(&site, &seen), &opts(&NodeId::router()), size);
        assert!(l.cards.len() > 30);
        for (i, a) in l.cards.iter().enumerate() {
            for b in &l.cards[i + 1..] {
                assert!(!overlap(a, b), "{:?} and {:?}", a.id, b.id);
            }
        }
    }

    #[test]
    fn no_two_cards_touch_when_cards_differ_in_height() {
        let (site, seen, _) = busy();
        let merged = merge(&site, &seen);
        let tall = |e: &Entry| card_size(if e.kind == Kind::Device { 6 } else { 2 });
        let l = layout(&merged, &opts(&NodeId::router()), tall);
        for (i, a) in l.cards.iter().enumerate() {
            for b in &l.cards[i + 1..] {
                assert!(!overlap(a, b), "{:?} and {:?}", a.id, b.id);
            }
        }
    }

    #[test]
    fn status_changes_do_not_move_cards() {
        let (site, seen, _) = busy();
        let o = opts(&NodeId::router());
        let tree = |l: &Layout| {
            l.cards
                .iter()
                .filter(|c| !c.unsorted)
                .cloned()
                .collect::<Vec<_>>()
        };
        let all = layout(&merge(&site, &seen), &o, size);
        // The same map with half of the devices gone from the network.
        let half: Vec<Seen> = seen.iter().step_by(2).cloned().collect();
        assert_eq!(tree(&all), tree(&layout(&merge(&site, &half), &o, size)));
    }

    #[test]
    fn a_collapsed_switch_still_shows_its_branch_when_in_focus() {
        let mut site = Site::default();
        let hub = add_hub(&mut site, "Desk", &NodeId::router());
        let device = put(&mut site, 1, &hub);
        site.apply(Edit::SetCollapsed {
            id: hub.clone(),
            collapsed: true,
        })
        .unwrap();
        let options = Options {
            mode: Mode::Radial,
            root: hub,
            show_unseen: true,
            show_unsorted: false,
        };
        let placed = layout(&merge(&site, &[]), &options, |_| card_size(2));
        assert!(placed.card(&device).is_some());
    }

    #[test]
    fn a_collapsed_switch_hides_its_devices_and_counts_them() {
        let (mut site, seen, a) = busy();
        let o = opts(&NodeId::router());
        let open = layout(&merge(&site, &seen), &o, size);
        site.apply(Edit::SetCollapsed {
            id: a.clone(),
            collapsed: true,
        })
        .unwrap();
        let shut = layout(&merge(&site, &seen), &o, size);
        // A has 7 devices, and below it C with 12: 7 + 1 + 12 cards go.
        assert_eq!(open.cards.len() - shut.cards.len(), 20);
        assert_eq!(shut.card(&a).unwrap().hidden, 20);
        assert_eq!(open.card(&a).unwrap().hidden, 0);
        assert!(shut.links.iter().all(|l| l.from != a));
    }

    #[test]
    fn focus_shows_only_what_hangs_below_the_switch() {
        let (site, seen, a) = busy();
        let l = layout(&merge(&site, &seen), &opts(&a), size);
        assert_eq!(l.card(&a).unwrap().pos, [0.0, 0.0]);
        assert_eq!(l.cards.len(), 1 + 7 + 1 + 12);
        assert!(l.cards.iter().all(|c| !c.unsorted));
        assert!(l.card(&NodeId::router()).is_none());
    }

    #[test]
    fn devices_not_sorted_yet_ring_the_outside() {
        let (site, seen, _) = busy();
        let l = layout(&merge(&site, &seen), &opts(&NodeId::router()), size);
        let loose: Vec<&Placed> = l.cards.iter().filter(|c| c.unsorted).collect();
        assert_eq!(loose.len(), 9);
        let far = |c: &Placed| c.pos[0].hypot(c.pos[1]);
        let inner = l
            .cards
            .iter()
            .filter(|c| !c.unsorted)
            .map(far)
            .fold(0.0, f32::max);
        assert!(loose.iter().all(|c| far(c) > inner));
        assert_eq!(l.links.iter().filter(|k| k.faint).count(), 9);
        let o = Options {
            show_unsorted: false,
            ..opts(&NodeId::router())
        };
        assert!(
            layout(&merge(&site, &seen), &o, size)
                .cards
                .iter()
                .all(|c| !c.unsorted)
        );
    }

    #[test]
    fn the_first_open_is_a_ring_of_devices_around_the_router() {
        let site = Site::default();
        let seen: Vec<Seen> = (1..=10).map(found).collect();
        let l = layout(&merge(&site, &seen), &opts(&NodeId::router()), size);
        assert_eq!(l.cards.len(), 11);
        let radii: Vec<f32> = l
            .cards
            .iter()
            .filter(|c| c.unsorted)
            .map(|c| c.pos[0].hypot(c.pos[1]))
            .collect();
        assert!(radii.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01));
        assert!(radii[0] > 0.0);
    }

    #[test]
    fn unseen_devices_can_be_left_out() {
        let (site, seen, _) = busy();
        let few: Vec<Seen> = seen.iter().take(5).cloned().collect();
        let merged = merge(&site, &few);
        let o = Options {
            show_unseen: false,
            ..opts(&NodeId::router())
        };
        let l = layout(&merged, &o, size);
        let kept = merged.entries.iter().filter(|e| e.seen).count();
        assert_eq!(l.cards.len(), kept);
        assert!(l.cards.iter().all(|c| c.id == NodeId::router()
            || c.id.kind() != crate::map::IdKind::Mac
            || few.iter().any(|s| s.id == c.id)));
    }

    #[test]
    fn a_dragged_card_keeps_its_place_and_the_others_stay() {
        let (mut site, seen, a) = busy();
        let o = opts(&NodeId::router());
        let before = layout(&merge(&site, &seen), &o, size);
        site.apply(Edit::SetPos {
            id: a.clone(),
            pos: Some([500.0, -300.0]),
        })
        .unwrap();
        let after = layout(&merge(&site, &seen), &o, size);
        assert_eq!(after.card(&a).unwrap().pos, [500.0, -300.0]);
        for c in before.cards.iter().filter(|c| c.id != a) {
            assert_eq!(after.card(&c.id).unwrap().pos, c.pos);
        }
    }

    #[test]
    fn a_switch_with_more_devices_gets_more_of_the_circle() {
        let mut site = Site::default();
        let r = NodeId::router();
        let (big, small) = (
            add_hub(&mut site, "Big", &r),
            add_hub(&mut site, "Small", &r),
        );
        for n in 1..=9 {
            put(&mut site, n, &big);
        }
        put(&mut site, 10, &small);
        let seen: Vec<Seen> = (1..=10).map(found).collect();
        let l = layout(&merge(&site, &seen), &opts(&r), size);
        let spread = |hub: &NodeId| {
            let a: Vec<f32> = l
                .links
                .iter()
                .filter(|k| k.from == *hub)
                .map(|k| l.card(&k.to).unwrap().pos)
                .map(|p| p[1].atan2(p[0]))
                .collect();
            a.iter().cloned().fold(f32::MIN, f32::max) - a.iter().cloned().fold(f32::MAX, f32::min)
        };
        assert!(spread(&big) > spread(&small));
    }

    #[test]
    fn every_card_but_the_root_has_one_link_and_the_bounds_hold_them_all() {
        let (site, seen, _) = busy();
        let l = layout(&merge(&site, &seen), &opts(&NodeId::router()), size);
        for c in l.cards.iter().filter(|c| c.depth > 0) {
            assert_eq!(
                l.links.iter().filter(|k| k.to == c.id).count(),
                1,
                "{:?}",
                c.id
            );
            assert!(
                c.pos[0] - c.size[0] / 2.0 >= l.bounds[0]
                    && c.pos[1] + c.size[1] / 2.0 <= l.bounds[3]
            );
        }
        assert_eq!(l.links.len(), l.cards.len() - 1);
    }

    #[test]
    fn a_bigger_card_pushes_the_rings_out() {
        let (site, seen, _) = busy();
        let merged = merge(&site, &seen);
        let o = opts(&NodeId::router());
        let near = layout(&merged, &o, |_| card_size(2));
        let far = layout(&merged, &o, |_| card_size(8));
        assert!(far.bounds[2] - far.bounds[0] > near.bounds[2] - near.bounds[0]);
    }
}
