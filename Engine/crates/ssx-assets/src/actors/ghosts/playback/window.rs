pub const WINDOW_ENTRIES: usize = 4;
pub const PAYLOAD_SIZE: usize = 0x124;
pub const NEAR_MATCH: f32 = f32::from_bits(0x3780_0000);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub time: f32,
    pub stream: usize,
    pub sample: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receipt {
    Accepted,
    NotAfterFirst,
    NearHeld,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Window {
    entries: [Option<Held>; WINDOW_ENTRIES],
    count: usize,
}

impl Window {
    pub fn held(&self) -> impl Iterator<Item = Held> + '_ {
        self.entries[..self.count].iter().flatten().copied()
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn receive(&mut self, time: f32, held: Held) -> Receipt {
        if let Some(first) = self.entries[0].filter(|_| self.count > 0)
            && time.partial_cmp(&first.time) != Some(std::cmp::Ordering::Greater)
        {
            return Receipt::NotAfterFirst;
        }
        if self.held().any(|h| (h.time - time).abs() < NEAR_MATCH) {
            return Receipt::NearHeld;
        }
        let held = Held { time, ..held };
        if self.count < WINDOW_ENTRIES {
            self.entries[self.count] = Some(held);
            self.count += 1;
        } else {
            self.entries[0] = Some(held);
        }
        self.sort();
        Receipt::Accepted
    }

    fn sort(&mut self) {
        for i in 1..self.count {
            let Some(x) = self.entries[i] else { continue };
            let mut j = i;
            while j > 0 && self.entries[j - 1].is_some_and(|e| x.time < e.time) {
                self.entries[j] = self.entries[j - 1];
                j -= 1;
            }
            self.entries[j] = Some(x);
        }
    }
}
