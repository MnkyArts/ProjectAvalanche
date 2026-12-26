use std::collections::BTreeSet;

use crate::reader::Reader;
use crate::{Error, Result};

pub const MAGIC: &[u8; 4] = b"XDBF";
pub const VERSION: u32 = 0x0001_0000;
pub const HEADER_SIZE: usize = 24;
pub const ENTRY_SIZE: usize = 18;
pub const FREE_SIZE: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub section: u16,
    pub id: u64,
    pub offset: u32,
    pub size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreeSpan {
    pub offset: u32,
    pub size: u32,
}

#[derive(Clone, Debug)]
pub struct Xdbf<'a> {
    pub version: u32,
    pub entry_capacity: u32,
    pub entries: Vec<Entry>,
    pub free_capacity: u32,
    pub free: Vec<FreeSpan>,
    pub data: &'a [u8],
}

impl<'a> Xdbf<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        let mut r = Reader::be(bytes);
        r.expect(MAGIC)?;
        let version = r.u32()?;
        if version != VERSION {
            return Err(Error::invalid(format!("XDBF version {version:#x}, not {VERSION:#x}")));
        }
        let (entry_capacity, entry_used) = (r.u32()?, r.u32()?);
        let (free_capacity, free_used) = (r.u32()?, r.u32()?);
        if entry_used > entry_capacity || free_used > free_capacity {
            return Err(Error::invalid(format!(
                "XDBF uses {entry_used} of {entry_capacity} entries and {free_used} of {free_capacity} free spans"
            )));
        }
        let entry_table = r.bytes(table_len(entry_capacity, ENTRY_SIZE)?)?;
        let free_table = r.bytes(table_len(free_capacity, FREE_SIZE)?)?;
        let data = r.data().get(r.pos()..).unwrap_or_default();
        let (used, unused) = entry_table.split_at(entry_used as usize * ENTRY_SIZE);
        if unused.iter().any(|&b| b != 0) {
            return Err(Error::invalid("XDBF entry table: an unused slot is not zero"));
        }
        let mut t = Reader::be(used);
        let mut entries = Vec::with_capacity(entry_used as usize);
        let mut keys = BTreeSet::new();
        for _ in 0..entry_used {
            let e = Entry { section: t.u16()?, id: t.u64()?, offset: t.u32()?, size: t.u32()? };
            if !keys.insert((e.section, e.id)) {
                return Err(Error::invalid(format!("XDBF: section {} id {:#x} twice", e.section, e.id)));
            }
            entries.push(e);
        }
        let (used, unused) = free_table.split_at(free_used as usize * FREE_SIZE);
        if unused.iter().any(|&b| b != 0) {
            return Err(Error::invalid("XDBF free table: an unused slot is not zero"));
        }
        let mut t = Reader::be(used);
        let mut free = Vec::with_capacity(free_used as usize);
        for _ in 0..free_used {
            free.push(FreeSpan { offset: t.u32()?, size: t.u32()? });
        }
        let x = Xdbf { version, entry_capacity, entries, free_capacity, free, data };
        x.check_cover()?;
        Ok(x)
    }

    fn check_cover(&self) -> Result<()> {
        let mut spans: Vec<(u64, u64, String)> = self
            .entries
            .iter()
            .map(|e| (u64::from(e.offset), u64::from(e.size), format!("section {} id {:#x}", e.section, e.id)))
            .chain(self.free.iter().map(|f| (u64::from(f.offset), u64::from(f.size), "a free span".to_string())))
            .collect();
        spans.sort_by_key(|&(offset, size, _)| (offset, size));
        let mut at = 0u64;
        for (offset, size, what) in &spans {
            if *offset != at {
                let why = if *offset < at { "overlaps the one before it" } else { "leaves a gap before it" };
                return Err(Error::invalid(format!("XDBF: {what} at {offset:#x} {why} (data covered to {at:#x})")));
            }
            at = offset + size;
        }
        if at != self.data.len() as u64 {
            return Err(Error::invalid(format!(
                "XDBF: entries and free spans cover {at:#x} bytes of a {:#x}-byte data region",
                self.data.len()
            )));
        }
        Ok(())
    }

    pub fn entry(&self, section: u16, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.section == section && e.id == id)
    }

    pub fn bytes(&self, entry: &Entry) -> &'a [u8] {
        let start = entry.offset as usize;
        self.data.get(start..start + entry.size as usize).unwrap_or_default()
    }
}

fn table_len(count: u32, size: usize) -> Result<usize> {
    (count as usize).checked_mul(size).ok_or_else(|| Error::invalid(format!("XDBF table of {count} slots")))
}

#[cfg(test)]
mod tests;
