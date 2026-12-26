use super::{KINDS, Store, StoreData, StoreItem, fits_rider};

// PORT(choice): a grant is not stocked while the store holds 3 360 items, as many as one feed sync can bring from the
// developer walls: 16 walls (MAX_DEV_WALLS) of 21 pages (the sync's MAX_DEV_PAGES) of 10 posts. An honest service
// keeps a wall's 0x409 within a limit of its own, so a sync's honest grants stay below this and leave the store's own
// offers room; a hostile service's grants stop here instead of growing the stock by a copy of every post
// at every sign-in. Below it every grant is stocked, the same post again too (one copy per read, as on the console).
// The console pushed each grant into its kind's vector (0x825216C8: +0xE4 + kind·0x10, grown by 0x82D47AE0) unbounded.
pub const MAX_GRANTED_STOCK: usize = 3_360;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantError {
    Kind(i64),
    Full,
}

impl Store {
    pub fn grant(&mut self, data: &StoreData, grant: &StoreItem, rider: u32) -> Result<u32, GrantError> {
        // PORT(choice): a kind that is not one of the five stock lists makes no item (hostile input from the service);
        // the console indexed its stock vectors (+0xE4 + kind·0x10, 0x82521724) and its shown lists (+0xC + kind·0x10,
        // 0x82521F58) with the post's `TYPE` byte unchecked, past the store's five lists for 5 to 255.
        let kind = usize::try_from(grant.kind).ok().filter(|&k| k < KINDS).ok_or(GrantError::Kind(grant.kind))?;
        if self.stock.iter().map(Vec::len).sum::<usize>() >= MAX_GRANTED_STOCK {
            return Err(GrantError::Full);
        }
        let mut item = StoreItem { id: self.next_id, special: true, mystery: false, made: None, ..grant.clone() };
        self.next_id = self.next_id.wrapping_add(1);
        if item.charlock != 0 && fits_rider(data, &mut item, rider) {
            item.charlock = rider;
        }
        let (id, shown) = (item.id, item.charlock == 0 || item.charlock == rider);
        self.stock[kind].push(item);
        if shown {
            self.offered[kind].push(id);
        }
        Ok(id)
    }
}
