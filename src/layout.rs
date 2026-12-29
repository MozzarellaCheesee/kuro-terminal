use std::collections::HashMap;
use crate::terminal::TerminalPane;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDir {
    Horizontal, // Left | Right
    Vertical,   // Top / Bottom
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

#[derive(Debug, Clone)]
pub enum PaneNode {
    Leaf(u64),
    Split {
        dir: SplitDir,
        ratio: f32,
        first: Box<PaneNode>,
        second: Box<PaneNode>,
    },
}

impl PaneNode {
    pub fn layout(&self, area: RectF, gap: f32, out: &mut Vec<(u64, RectF)>) {
        match self {
            PaneNode::Leaf(id) => out.push((*id, area)),
            PaneNode::Split { dir, ratio, first, second } => match dir {
                SplitDir::Horizontal => {
                    let w1 = ((area.w - gap) * *ratio).max(40.0);
                    let w2 = (area.w - gap - w1).max(40.0);
                    first.layout(RectF { x: area.x, y: area.y, w: w1, h: area.h }, gap, out);
                    second.layout(RectF { x: area.x + w1 + gap, y: area.y, w: w2, h: area.h }, gap, out);
                }
                SplitDir::Vertical => {
                    let h1 = ((area.h - gap) * *ratio).max(40.0);
                    let h2 = (area.h - gap - h1).max(40.0);
                    first.layout(RectF { x: area.x, y: area.y, w: area.w, h: h1 }, gap, out);
                    second.layout(RectF { x: area.x, y: area.y + h1 + gap, w: area.w, h: h2 }, gap, out);
                }
            },
        }
    }

    pub fn split_leaf(&mut self, target_id: u64, new_id: u64, dir: SplitDir) -> bool {
        match self {
            PaneNode::Leaf(id) if *id == target_id => {
                let old = *id;
                *self = PaneNode::Split {
                    dir,
                    ratio: 0.5,
                    first: Box::new(PaneNode::Leaf(old)),
                    second: Box::new(PaneNode::Leaf(new_id)),
                };
                true
            }
            PaneNode::Leaf(_) => false,
            PaneNode::Split { first, second, .. } => {
                first.split_leaf(target_id, new_id, dir) || second.split_leaf(target_id, new_id, dir)
            }
        }
    }

    /// Removes `target_id`. Returns `Some(remaining_node)` or `None` if this entire subtree became empty.
    pub fn remove_leaf(self, target_id: u64) -> Option<PaneNode> {
        match self {
            PaneNode::Leaf(id) => {
                if id == target_id {
                    None
                } else {
                    Some(PaneNode::Leaf(id))
                }
            }
            PaneNode::Split { dir, ratio, first, second } => {
                let f = first.remove_leaf(target_id);
                let s = second.remove_leaf(target_id);
                match (f, s) {
                    (Some(a), Some(b)) => Some(PaneNode::Split {
                        dir,
                        ratio,
                        first: Box::new(a),
                        second: Box::new(b),
                    }),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                }
            }
        }
    }

    pub fn first_leaf(&self) -> u64 {
        match self {
            PaneNode::Leaf(id) => *id,
            PaneNode::Split { first, .. } => first.first_leaf(),
        }
    }

    pub fn collect_ids(&self, out: &mut Vec<u64>) {
        match self {
            PaneNode::Leaf(id) => out.push(*id),
            PaneNode::Split { first, second, .. } => {
                first.collect_ids(out);
                second.collect_ids(out);
            }
        }
    }
}

pub struct Tab {
    pub root: PaneNode,
    pub active_pane: u64,
    pub custom_title: Option<String>,
}

pub struct TabManager {
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    pub panes: HashMap<u64, TerminalPane>,
    next_id: u64,
}

impl TabManager {
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active_tab: 0,
            panes: HashMap::new(),
            next_id: 1,
        }
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn add_tab(&mut self, pane: TerminalPane) {
        let id = pane.id;
        self.panes.insert(id, pane);
        self.tabs.push(Tab {
            root: PaneNode::Leaf(id),
            active_pane: id,
            custom_title: None,
        });
        self.active_tab = self.tabs.len() - 1;
    }

    pub fn split_active(&mut self, new_pane: TerminalPane, dir: SplitDir) {
        if self.tabs.is_empty() {
            self.add_tab(new_pane);
            return;
        }
        let new_id = new_pane.id;
        self.panes.insert(new_id, new_pane);
        let tab = &mut self.tabs[self.active_tab];
        if tab.root.split_leaf(tab.active_pane, new_id, dir) {
            tab.active_pane = new_id;
        }
    }

    pub fn active_pane_id(&self) -> Option<u64> {
        self.tabs.get(self.active_tab).map(|t| t.active_pane)
    }

    pub fn active_pane(&self) -> Option<&TerminalPane> {
        self.active_pane_id().and_then(|id| self.panes.get(&id))
    }

    pub fn close_pane(&mut self, pane_id: u64) -> bool {
        self.panes.remove(&pane_id);
        let mut remove_tab_idx = None;
        for (idx, tab) in self.tabs.iter_mut().enumerate() {
            let mut ids = Vec::new();
            tab.root.collect_ids(&mut ids);
            if ids.contains(&pane_id) {
                let old_root = std::mem::replace(&mut tab.root, PaneNode::Leaf(0));
                match old_root.remove_leaf(pane_id) {
                    Some(new_root) => {
                        if tab.active_pane == pane_id {
                            tab.active_pane = new_root.first_leaf();
                        }
                        tab.root = new_root;
                    }
                    None => {
                        remove_tab_idx = Some(idx);
                    }
                }
                break;
            }
        }
        if let Some(idx) = remove_tab_idx {
            self.tabs.remove(idx);
            if self.active_tab >= self.tabs.len() && !self.tabs.is_empty() {
                self.active_tab = self.tabs.len() - 1;
            }
        }
        !self.tabs.is_empty()
    }

    pub fn close_tab(&mut self, tab_idx: usize) -> bool {
        if tab_idx >= self.tabs.len() {
            return !self.tabs.is_empty();
        }
        let tab = self.tabs.remove(tab_idx);
        let mut ids = Vec::new();
        tab.root.collect_ids(&mut ids);
        for id in ids {
            self.panes.remove(&id);
        }
        if self.active_tab >= self.tabs.len() && !self.tabs.is_empty() {
            self.active_tab = self.tabs.len() - 1;
        }
        !self.tabs.is_empty()
    }

    /// Returns `(any_tab_alive, any_pane_removed)`.
    pub fn prune_dead_panes(&mut self) -> (bool, bool) {
        let dead: Vec<u64> = self
            .panes
            .iter()
            .filter(|(_, p)| !p.is_alive())
            .map(|(id, _)| *id)
            .collect();
        let removed = !dead.is_empty();
        for id in dead {
            self.close_pane(id);
        }
        (!self.tabs.is_empty(), removed)
    }

    pub fn active_layout(&self, area: RectF) -> Vec<(u64, RectF)> {
        let mut out = Vec::new();
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.root.layout(area, 2.0, &mut out);
        }
        out
    }

    pub fn all_layouts(&self, area: RectF) -> Vec<(u64, RectF)> {
        let mut out = Vec::new();
        for tab in &self.tabs {
            tab.root.layout(area, 2.0, &mut out);
        }
        out
    }

    pub fn focus_neighbor(&mut self, area: RectF, dx: i32, dy: i32) -> bool {
        let Some(active) = self.active_pane_id() else { return false };
        let rects = self.active_layout(area);
        if let Some(next_id) = find_neighbor_pane(&rects, active, dx, dy) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.active_pane = next_id;
                return true;
            }
        }
        false
    }

    pub fn set_tab_custom_title(&mut self, idx: usize, title: String) {
        if let Some(tab) = self.tabs.get_mut(idx) {
            let trimmed = title.trim();
            tab.custom_title = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
        }
    }

    pub fn tab_title(&self, idx: usize) -> String {
        if let Some(tab) = self.tabs.get(idx) {
            if let Some(ref custom) = tab.custom_title {
                if !custom.is_empty() {
                    return custom.clone();
                }
            }
            if let Some(pane) = self.panes.get(&tab.active_pane) {
                let t = pane.title();
                let trimmed = t.trim();
                // Replace raw ConPTY exe paths like "C:\Program Files\Git\bin\bash.exe" with clean profile name
                let is_raw_exe = trimmed.is_empty()
                    || trimmed.to_ascii_lowercase().ends_with(".exe")
                    || trimmed.starts_with("C:\\Program Files")
                    || trimmed.starts_with("C:\\Windows\\System32")
                    || trimmed.starts_with("MINGW64:");
                if !is_raw_exe {
                    return trimmed.to_string();
                }
                return pane.profile_name.clone();
            }
        }
        format!("bash {}", idx + 1)
    }
}

pub fn find_neighbor_pane(rects: &[(u64, RectF)], active_id: u64, dx: i32, dy: i32) -> Option<u64> {
    let (_, cur) = rects.iter().find(|(id, _)| *id == active_id)?;
    let cx = cur.x + cur.w * 0.5;
    let cy = cur.y + cur.h * 0.5;
    let mut best: Option<(f32, u64)> = None;
    for &(id, r) in rects {
        if id == active_id {
            continue;
        }
        let rx = r.x + r.w * 0.5;
        let ry = r.y + r.h * 0.5;
        let vx = rx - cx;
        let vy = ry - cy;
        let in_dir = (dx < 0 && vx < -1.0)
            || (dx > 0 && vx > 1.0)
            || (dy < 0 && vy < -1.0)
            || (dy > 0 && vy > 1.0);
        if !in_dir {
            continue;
        }
        let primary = if dx != 0 { vx.abs() } else { vy.abs() };
        let cross = if dx != 0 { vy.abs() } else { vx.abs() };
        let score = primary + cross * 2.5;
        if best.map_or(true, |(b, _)| score < b) {
            best = Some((score, id));
        }
    }
    best.map(|(_, id)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_split_and_remove_preserves_remaining_leaf() {
        let mut root = PaneNode::Leaf(1);
        assert!(root.split_leaf(1, 2, SplitDir::Horizontal));
        let mut rects = Vec::new();
        root.layout(RectF { x: 0.0, y: 0.0, w: 202.0, h: 100.0 }, 2.0, &mut rects);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].0, 1);
        assert_eq!(rects[1].0, 2);
        assert_eq!(find_neighbor_pane(&rects, 1, 1, 0), Some(2));
        assert_eq!(find_neighbor_pane(&rects, 2, -1, 0), Some(1));
        assert_eq!(find_neighbor_pane(&rects, 1, -1, 0), None);
        let remaining = root.remove_leaf(1).unwrap();
        assert_eq!(remaining.first_leaf(), 2);
    }
}

