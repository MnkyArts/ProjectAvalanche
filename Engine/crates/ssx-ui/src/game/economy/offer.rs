use super::Economy;
use super::dime::Answer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Queued,
    Purchase,
    Purchased,
    Refresh,
    Done(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfferOp {
    pub id: u32,
    pub user: i32,
    pub state: State,
}

#[derive(Clone, Debug, Default)]
pub struct OfferOps {
    pub ops: Vec<OfferOp>,
    // PORT(choice): a purchase op whose op 0x8249BF50 ended first (still waiting, or answered with its closure due at
    // the next step) ends and calls nothing. On the console its closure 0x82529110 entered 0x82529000 on the op
    // 0x8249BF50 that the processor had already destroyed and freed (ops are appended, 0x8241BAE8, and stepped from the
    // head, so the older op 0x8249BF50 goes first; 0x8241B960: slot +4, the destructor 0x82529118, then the node
    // returned to the pool), a use of freed memory.
    pub orphans: usize,
}

impl Economy {
    pub fn offer(&mut self, id: u32, user: i32) {
        self.offers.ops.push(OfferOp { id, user, state: State::Queued });
    }

    pub fn step_offers(&mut self, online: bool, notes: &mut Vec<String>) {
        let mut i = 0;
        while i < self.offers.ops.len() {
            let op = self.offers.ops[i];
            if !matches!(op.state, State::Done(_)) && !online {
                if op.state == State::Purchase {
                    self.offers.orphans += 1;
                }
                self.offers.ops[i].state = State::Done(3);
                notes.push(format!("op 0x8249BF50 {{{:#x}, {}}}: no 'onln' (0x82529218), result 3", op.id, op.user));
            }
            match self.offers.ops[i].state {
                State::Queued if (op.id as i32) >= 0 => {
                    self.offers.ops[i].state = State::Purchase;
                    notes.push(format!("op 0x8249BF50 {{{:#x}, {}}}: 0x8249BEF8 posts 0xDEA10008", op.id, op.user));
                    self.dime.clear_cart(op.user);
                    self.dime.purchase(op.id, op.user);
                }
                State::Queued | State::Purchased => {
                    self.offers.ops[i].state = State::Refresh;
                    notes.push(format!("op 0x8249BF50 {{{:#x}, {}}}: 0xDEA10006 {{{}}}", op.id, op.user, op.user));
                    self.dime.refresh();
                }
                State::Done(result) => {
                    self.offers.ops.remove(i);
                    notes.push(format!("op 0x8249BF50 {{{:#x}}}: result {result}, closure 0x82451938 (blr)", op.id));
                    continue;
                }
                State::Purchase | State::Refresh => {}
            }
            i += 1;
        }
    }

    pub fn offers_answer(&mut self, answer: &Answer) -> bool {
        let mut taken = false;
        match answer {
            Answer::Purchase { .. } => {
                taken = std::mem::take(&mut self.offers.orphans) > 0;
                for op in self.offers.ops.iter_mut().filter(|op| op.state == State::Purchase) {
                    op.state = State::Purchased;
                    taken = true;
                }
            }
            Answer::Refresh { code, .. } => {
                let result = match code {
                    0 => 0,
                    1 => 1,
                    _ => 2,
                };
                for op in self.offers.ops.iter_mut().filter(|op| !matches!(op.state, State::Done(_))) {
                    if op.state == State::Purchase {
                        self.offers.orphans += 1;
                    }
                    op.state = State::Done(result);
                    taken = true;
                }
            }
            Answer::Consume { .. } | Answer::CartCleared(_) => {}
        }
        taken
    }
}
