//! Segmentlar jadvali — dinamik segmentatsiyaning sof mantiqi (IO yo'q).
//!
//! ## Yozish protokoli (worker uchun)
//! 1. `assign()` — worker segment oladi (bo'sh segment yoki eng kattasini bo'lib).
//! 2. Har bir bo'lak (≤ `MAX_WRITE`) uchun: `reserve()` → diskka yozish → `advance()`.
//! 3. `reserve()` 0 yoki bo'lakdan kam qaytarsa — segment oxiri qisqargan
//!    (boshqa worker bo'lib olgan), so'rovni to'xtatib `release()` qilinadi.

use serde::{Deserialize, Serialize};

use crate::config::MAX_WRITE;

/// Bitta segment: `[start, end]` oralig'i (ikkala chegara ham kiradi).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Segment {
    pub id: usize,
    pub start: u64,
    /// Oxirgi bayt (inclusive).
    pub end: u64,
    /// Keyingi yoziladigan bayt. `cursor > end` bo'lsa — segment tugagan.
    pub cursor: u64,
    /// Hozir qaysi worker ishlayapti (diskka saqlanmaydi).
    #[serde(skip)]
    pub owner: Option<usize>,
}

impl Segment {
    /// Qolgan baytlar soni.
    pub fn remaining(&self) -> u64 {
        if self.cursor > self.end {
            0
        } else {
            self.end - self.cursor + 1
        }
    }

    /// Segment to'liq yuklanganmi.
    pub fn is_done(&self) -> bool {
        self.cursor > self.end
    }

    /// Yuklangan baytlar.
    pub fn downloaded(&self) -> u64 {
        self.cursor - self.start
    }
}

/// UI uchun segment ko'rinishi.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SegmentView {
    pub start: u64,
    pub end: u64,
    pub cursor: u64,
    pub active: bool,
}

/// Worker'ga berilgan topshiriq.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub seg_id: usize,
    /// Yuklashni boshlash nuqtasi (= segment cursor).
    pub from: u64,
    /// Oxirgi bayt (so'rov paytidagi; keyin qisqarishi mumkin).
    pub to: u64,
}

/// Butun fayl bo'yicha segmentlar jadvali.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct SegmentTable {
    pub total: u64,
    pub segments: Vec<Segment>,
    next_id: usize,
}

impl SegmentTable {
    /// `total` baytni `parts` ta teng segmentga bo'ladi.
    pub fn new(total: u64, parts: usize) -> Self {
        let mut table = Self {
            total,
            segments: Vec::new(),
            next_id: 0,
        };
        if total == 0 {
            return table;
        }
        let parts = (parts.max(1) as u64).min(total);
        let base = total / parts;
        let mut start = 0;
        for i in 0..parts {
            let len = if i == parts - 1 { total - start } else { base };
            table.push(start, start + len - 1);
            start += len;
        }
        table
    }

    /// Fayl hajmi va minimal bo'linish hajmiga qarab boshlang'ich bo'laklar soni.
    pub fn initial_parts(total: u64, connections: usize, min_split: u64) -> usize {
        let by_size = (total / (min_split / 2).max(1)).max(1);
        (connections as u64).min(by_size).max(1) as usize
    }

    fn push(&mut self, start: u64, end: u64) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.segments.push(Segment {
            id,
            start,
            end,
            cursor: start,
            owner: None,
        });
        id
    }

    fn get_mut(&mut self, id: usize) -> Option<&mut Segment> {
        self.segments.iter_mut().find(|s| s.id == id)
    }

    /// Jami yuklangan baytlar.
    pub fn downloaded(&self) -> u64 {
        self.segments.iter().map(Segment::downloaded).sum()
    }

    /// Hamma segment tugaganmi.
    pub fn is_complete(&self) -> bool {
        self.segments.iter().all(Segment::is_done) && self.downloaded() == self.total
    }

    /// Barcha egalarni tozalaydi (meta fayldan tiklanganda).
    pub fn release_all(&mut self) {
        for s in &mut self.segments {
            s.owner = None;
        }
    }

    /// Worker'ga ish beradi.
    ///
    /// 1. Egasiz va tugamagan segment bo'lsa — o'shani beradi.
    /// 2. Aks holda eng katta qolgan *band* segmentni o'rtasidan bo'ladi
    ///    (qolgan hajm `min_split` dan katta bo'lsa).
    /// 3. Ish yo'q bo'lsa — `None`.
    pub fn assign(&mut self, worker: usize, min_split: u64) -> Option<Assignment> {
        if let Some(seg) = self
            .segments
            .iter_mut()
            .filter(|s| s.owner.is_none() && !s.is_done())
            .min_by_key(|s| s.start)
        {
            seg.owner = Some(worker);
            return Some(Assignment {
                seg_id: seg.id,
                from: seg.cursor,
                to: seg.end,
            });
        }

        let min_split = min_split.max(4 * MAX_WRITE as u64);
        let (idx, _) = self
            .segments
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_done() && s.remaining() >= min_split)
            .max_by_key(|(_, s)| s.remaining())?;

        let victim = &mut self.segments[idx];
        // remaining >= 4*MAX_WRITE, demak half >= 2*MAX_WRITE —
        // yo'ldagi bo'lak (≤ MAX_WRITE) yangi segmentga tushmaydi.
        let half = victim.remaining() / 2;
        let mid = victim.cursor + half;
        let old_end = victim.end;
        victim.end = mid - 1;

        let id = self.push(mid, old_end);
        if let Some(s) = self.get_mut(id) {
            s.owner = Some(worker);
        }
        Some(Assignment {
            seg_id: id,
            from: mid,
            to: old_end,
        })
    }

    /// `pos` dan boshlab `len` bayt yozishga ruxsat so'raydi.
    ///
    /// Qaytaradi: haqiqatda yozish mumkin bo'lgan baytlar soni (0 — to'xtash).
    pub fn reserve(&self, seg_id: usize, pos: u64, len: usize) -> usize {
        let Some(seg) = self.segments.iter().find(|s| s.id == seg_id) else {
            return 0;
        };
        if seg.cursor != pos || seg.is_done() {
            return 0;
        }
        let room = seg.end - pos + 1;
        (len as u64).min(room) as usize
    }

    /// Yozilgan baytlarni tasdiqlaydi (cursor'ni suradi).
    pub fn advance(&mut self, seg_id: usize, n: u64) {
        if let Some(seg) = self.get_mut(seg_id) {
            seg.cursor = (seg.cursor + n).min(seg.end + 1);
        }
    }

    /// Joriy cursor (worker qayta urinishda shu yerdan davom etadi).
    pub fn cursor_of(&self, seg_id: usize) -> Option<(u64, u64)> {
        self.segments
            .iter()
            .find(|s| s.id == seg_id)
            .map(|s| (s.cursor, s.end))
    }

    /// Worker segmentni bo'shatadi.
    pub fn release(&mut self, seg_id: usize) {
        if let Some(seg) = self.get_mut(seg_id) {
            seg.owner = None;
        }
    }

    /// UI uchun tartiblangan ko'rinish.
    pub fn view(&self) -> Vec<SegmentView> {
        let mut v: Vec<SegmentView> = self
            .segments
            .iter()
            .map(|s| SegmentView {
                start: s.start,
                end: s.end,
                cursor: s.cursor,
                active: s.owner.is_some(),
            })
            .collect();
        v.sort_by_key(|s| s.start);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn covers_whole_file(t: &SegmentTable) -> bool {
        let mut segs: Vec<_> = t.segments.iter().collect();
        segs.sort_by_key(|s| s.start);
        let mut expected = 0;
        for s in segs {
            if s.start != expected {
                return false;
            }
            expected = s.end + 1;
        }
        expected == t.total
    }

    #[test]
    fn new_splits_evenly_and_covers_all_bytes() {
        let t = SegmentTable::new(10 * MB + 3, 4);
        assert_eq!(t.segments.len(), 4);
        assert!(covers_whole_file(&t));
    }

    #[test]
    fn new_with_more_parts_than_bytes_is_clamped() {
        let t = SegmentTable::new(3, 8);
        assert_eq!(t.segments.len(), 3);
        assert!(covers_whole_file(&t));
    }

    #[test]
    fn new_with_zero_total_has_no_segments_and_is_complete() {
        let t = SegmentTable::new(0, 8);
        assert!(t.segments.is_empty());
        assert!(t.is_complete());
    }

    #[test]
    fn initial_parts_respects_file_size() {
        assert_eq!(SegmentTable::initial_parts(100, 8, MB), 1);
        assert_eq!(SegmentTable::initial_parts(3 * MB, 8, MB), 6);
        assert_eq!(SegmentTable::initial_parts(100 * MB, 8, MB), 8);
    }

    #[test]
    fn assign_gives_unowned_segments_first() {
        let mut t = SegmentTable::new(8 * MB, 2);
        let a = t.assign(0, MB).unwrap();
        let b = t.assign(1, MB).unwrap();
        assert_eq!((a.from, b.from), (0, 4 * MB));
        assert_eq!(t.segments.len(), 2);
    }

    #[test]
    fn assign_splits_largest_remaining_segment_when_all_busy() {
        let mut t = SegmentTable::new(8 * MB, 1);
        let a = t.assign(0, MB).unwrap();
        t.advance(a.seg_id, 2 * MB); // 6 MB qoldi
        let b = t.assign(1, MB).unwrap();
        assert_eq!(b.from, 2 * MB + 3 * MB);
        assert_eq!(b.to, 8 * MB - 1);
        assert_eq!(t.cursor_of(a.seg_id), Some((2 * MB, 5 * MB - 1)));
        assert!(covers_whole_file(&t));
    }

    #[test]
    fn assign_returns_none_when_remaining_below_min_split() {
        let mut t = SegmentTable::new(2 * MB, 1);
        let a = t.assign(0, 4 * MB).unwrap();
        t.advance(a.seg_id, MB);
        assert_eq!(t.assign(1, 4 * MB), None);
    }

    #[test]
    fn reserve_is_limited_by_shrunk_end() {
        let mut t = SegmentTable::new(8 * MB, 1);
        let a = t.assign(0, MB).unwrap();
        let _b = t.assign(1, MB).unwrap(); // a ning oxiri 4MB-1 bo'ldi
        t.advance(a.seg_id, 4 * MB - 100);
        assert_eq!(t.reserve(a.seg_id, 4 * MB - 100, 1000), 100);
    }

    #[test]
    fn reserve_returns_zero_on_cursor_mismatch() {
        let mut t = SegmentTable::new(MB, 1);
        let a = t.assign(0, MB).unwrap();
        assert_eq!(t.reserve(a.seg_id, 5, 10), 0);
    }

    #[test]
    fn full_download_simulation_completes() {
        let mut t = SegmentTable::new(16 * MB + 7, 4);
        let mut active: Vec<Option<Assignment>> = vec![None; 6];
        let mut guard = 0;
        while !t.is_complete() {
            guard += 1;
            assert!(guard < 100_000, "cheksiz sikl");
            for (w, slot) in active.iter_mut().enumerate() {
                if slot.is_none() {
                    *slot = t.assign(w, MB);
                }
                if let Some(a) = *slot {
                    let (cur, _) = t.cursor_of(a.seg_id).unwrap();
                    let n = t.reserve(a.seg_id, cur, MAX_WRITE / (w + 1));
                    if n == 0 {
                        t.release(a.seg_id);
                        *slot = None;
                    } else {
                        t.advance(a.seg_id, n as u64);
                    }
                }
            }
        }
        assert!(covers_whole_file(&t));
        assert_eq!(t.downloaded(), 16 * MB + 7);
        assert!(t.segments.len() > 4, "dinamik bo'linish ishlamadi");
    }

    #[test]
    fn serde_round_trip_drops_owner() {
        let mut t = SegmentTable::new(4 * MB, 2);
        t.assign(0, MB);
        let json = serde_json::to_string(&t).unwrap();
        let back: SegmentTable = serde_json::from_str(&json).unwrap();
        assert!(back.segments.iter().all(|s| s.owner.is_none()));
        assert_eq!(back.total, t.total);
    }
}
