use mojito_core::config::{Config, PinnedApp};
use mojito_core::key::ESC;
use mojito_core::labels::{LABEL_PRIORITY, RESERVED};
use mojito_core::{PhysicalKey, SwitcherTrigger};

pub const TAP_MIN_MS: u16 = 80;
pub const TAP_MAX_MS: u16 = 600;
pub const TAP_STEP_MS: u16 = 20;

#[derive(Clone, Debug)]
pub struct PinnedDraft {
    pub name: String,
    pub bundle_id: String,
    pub key: Option<PhysicalKey>,
}

#[derive(Clone, Debug)]
pub struct Draft {
    pub rows: Vec<PinnedDraft>,
    pub capturing: Option<usize>,
    pub tap_max: u16,
    pub hint_layout: Option<String>,
    pub trigger: SwitcherTrigger,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Press {
    NotCapturing,
    Ignored,
    Cancelled,
    Assigned,
    Reserved,
    Unmappable,
}

impl Draft {
    pub fn from_config(config: &Config) -> Self {
        Self {
            rows: config
                .pinned
                .iter()
                .map(|p| PinnedDraft {
                    name: p.name.clone(),
                    bundle_id: p.bundle_id.clone(),
                    key: Some(p.key),
                })
                .collect(),
            capturing: None,
            tap_max: config.tap_max_ms,
            hint_layout: config.hint_layout.clone(),
            trigger: config.switcher_trigger,
        }
    }

    pub fn press(&mut self, key: Option<PhysicalKey>, with_modifiers: bool) -> Press {
        let Some(row) = self.capturing else {
            return Press::NotCapturing;
        };
        if with_modifiers {
            return Press::Ignored;
        }
        match key {
            Some(ESC) => {
                self.capturing = None;
                Press::Cancelled
            }
            Some(key) if RESERVED.contains(&key) => Press::Reserved,
            Some(key) => {
                self.assign(row, key);
                Press::Assigned
            }
            None => Press::Unmappable,
        }
    }

    fn assign(&mut self, row: usize, key: PhysicalKey) {
        for r in &mut self.rows {
            if r.key == Some(key) {
                r.key = None;
            }
        }
        self.rows[row].key = Some(key);
        self.capturing = None;
    }

    pub fn remove(&mut self, row: usize) {
        self.rows.remove(row);
        self.capturing = match self.capturing {
            Some(i) if i == row => None,
            Some(i) if i > row => Some(i - 1),
            other => other,
        };
    }

    pub fn is_pinned(&self, bundle_id: &str) -> bool {
        self.rows.iter().any(|r| r.bundle_id == bundle_id)
    }

    pub fn pin(&mut self, name: &str, bundle_id: &str) {
        let used: Vec<PhysicalKey> = self.rows.iter().filter_map(|r| r.key).collect();
        let key = LABEL_PRIORITY.iter().copied().find(|k| !used.contains(k));
        self.rows.push(PinnedDraft {
            name: name.to_string(),
            bundle_id: bundle_id.to_string(),
            key,
        });
    }

    pub fn step_tap(&mut self, up: bool) {
        self.tap_max = if up {
            self.tap_max.saturating_add(TAP_STEP_MS).min(TAP_MAX_MS)
        } else {
            self.tap_max.saturating_sub(TAP_STEP_MS).max(TAP_MIN_MS)
        };
    }

    pub fn unkeyed(&self) -> usize {
        self.rows.iter().filter(|r| r.key.is_none()).count()
    }

    pub fn apply_to(&self, base: &Config) -> Config {
        let mut next = base.clone();
        next.pinned = self
            .rows
            .iter()
            .filter_map(|r| {
                r.key.map(|key| PinnedApp {
                    name: r.name.clone(),
                    bundle_id: r.bundle_id.clone(),
                    key,
                })
            })
            .collect();
        next.tap_max_ms = self.tap_max;
        next.hint_layout = self.hint_layout.clone();
        next.switcher_trigger = self.trigger;
        next.version += 1;
        next
    }
}
