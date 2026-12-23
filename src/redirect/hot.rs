use std::hash::{BuildHasher, RandomState};

use crate::storage::RedirectTarget;

/// Slots per core; a power of two.
const SLOTS: usize = 1 << 16;

struct Slot {
    epoch: u64,
    target: Option<RedirectTarget>,
    clicks: u64,
}

/// Direct-mapped table of links one core has served. A colliding link takes
/// the slot; the shared cache keeps the rest.
pub struct HotLinks {
    slots: Box<[Slot]>,
    touched: Vec<u32>,
    hasher: RandomState,
}

impl Default for HotLinks {
    fn default() -> Self {
        Self::with_slots(SLOTS)
    }
}

impl HotLinks {
    fn with_slots(slots: usize) -> Self {
        Self {
            slots: (0..slots)
                .map(|_| Slot {
                    epoch: 0,
                    target: None,
                    clicks: 0,
                })
                .collect(),
            touched: Vec::new(),
            hasher: RandomState::new(),
        }
    }

    fn index(&self, code: &str) -> usize {
        self.hasher.hash_one(code) as usize & (self.slots.len() - 1)
    }

    /// The link for `code` if this core holds it and it was read under `epoch`.
    pub fn get(&self, code: &str, epoch: u64) -> Option<(u32, &RedirectTarget)> {
        let index = self.index(code);
        let slot = &self.slots[index];
        match &slot.target {
            Some(target) if slot.epoch == epoch && target.short_code() == code => {
                Some((index as u32, target))
            }
            _ => None,
        }
    }

    pub fn click(&mut self, index: u32) {
        let slot = &mut self.slots[index as usize];
        if slot.clicks == 0 {
            self.touched.push(index);
        }
        slot.clicks += 1;
    }

    /// Stores a link read under `epoch` and returns its slot, plus the link
    /// it displaced if that one still had clicks to hand over.
    pub fn put(
        &mut self,
        target: RedirectTarget,
        epoch: u64,
    ) -> (u32, Option<(RedirectTarget, u64)>) {
        let index = self.index(target.short_code());
        let slot = &mut self.slots[index];
        let same = slot
            .target
            .as_ref()
            .is_some_and(|held| held.short_code() == target.short_code());
        let displaced = match slot.target.replace(target) {
            Some(held) if !same && slot.clicks > 0 => {
                Some((held, std::mem::take(&mut slot.clicks)))
            }
            _ => None,
        };
        slot.epoch = epoch;
        (index as u32, displaced)
    }

    /// Takes every pending click count.
    pub fn drain(&mut self, mut each: impl FnMut(&RedirectTarget, u64)) {
        for index in self.touched.drain(..) {
            let slot = &mut self.slots[index as usize];
            let clicks = std::mem::take(&mut slot.clicks);
            if let (Some(target), true) = (&slot.target, clicks > 0) {
                each(target, clicks);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ShortenedUrl;

    fn link(code: &str) -> RedirectTarget {
        RedirectTarget::from(ShortenedUrl {
            id: 0,
            short_code: code.to_owned(),
            original_url: format!("https://example.com/{code}"),
            created_at: 0,
            created_by: None,
            clicks: 0,
            is_active: true,
        })
    }

    fn pending(hot: &mut HotLinks) -> Vec<(String, u64)> {
        let mut seen = Vec::new();
        hot.drain(|target, clicks| seen.push((target.short_code().to_owned(), clicks)));
        seen
    }

    #[test]
    fn a_link_is_held_only_under_the_epoch_it_was_read_in() {
        let mut hot = HotLinks::with_slots(1);
        hot.put(link("a"), 7);
        assert!(hot.get("a", 7).is_some());
        assert!(hot.get("a", 8).is_none());
        assert!(hot.get("b", 7).is_none());
    }

    #[test]
    fn a_displaced_link_gives_up_its_clicks() {
        let mut hot = HotLinks::with_slots(1);
        let (index, _) = hot.put(link("a"), 0);
        hot.click(index);
        hot.click(index);
        let (index, displaced) = hot.put(link("b"), 0);
        let (target, clicks) = displaced.expect("a had clicks");
        assert_eq!((target.short_code(), clicks), ("a", 2));
        hot.click(index);
        assert_eq!(pending(&mut hot), [("b".to_owned(), 1)]);
        assert!(pending(&mut hot).is_empty());
    }

    #[test]
    fn a_refreshed_link_keeps_its_clicks() {
        let mut hot = HotLinks::with_slots(1);
        let (index, _) = hot.put(link("a"), 0);
        hot.click(index);
        let (index, displaced) = hot.put(link("a"), 1);
        assert!(displaced.is_none());
        hot.click(index);
        assert_eq!(pending(&mut hot), [("a".to_owned(), 2)]);
    }
}
