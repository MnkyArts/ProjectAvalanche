use super::value_names::ui_key;
use super::values::UiValues;

// PORT(choice): both values hold 64 bits (the table's `Long`, its 64-bit setter's type), as the balance has no cap
// (`Profile::add_credits`): every write is the balance or a sum that saturates, never one cut to a word. The console's
// slots are 32-bit ints (the setter 0x8239FE40 for 0x228, 0x823A00D0 for 0x93): 0x228 takes `BILL`'s word
// (0x82402070…0x8240208C) and 0x93 adds the amount in 32 bits (`add` at 0x82402050), which its 0…0x7FFFFFFF balance
// never wraps.
pub const USER_BANK: u16 = ui_key("USER_bank");
pub const ADJUSTMENT: u16 = ui_key("FE_BankAmount");

pub fn balance(values: &UiValues) -> i64 {
    values.long(USER_BANK)
}

pub fn set_balance(values: &mut UiValues, balance: i64) {
    values.set_long(USER_BANK, balance);
}

pub fn balance_word(values: &UiValues) -> i32 {
    word(balance(values))
}

pub fn word(balance: i64) -> i32 {
    i32::try_from(balance).unwrap_or(if balance < 0 { i32::MIN } else { i32::MAX })
}

pub fn adjustment(values: &UiValues) -> i64 {
    values.long(ADJUSTMENT)
}

pub fn adjust(values: &mut UiValues, amount: i64) {
    let now = adjustment(values);
    values.set_long(ADJUSTMENT, now.saturating_add(amount));
}

pub fn clear_adjustment(values: &mut UiValues) {
    values.set_long(ADJUSTMENT, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_values_hold_64_bits_and_saturate() {
        let mut v = UiValues::new();
        assert_eq!((balance(&v), adjustment(&v)), (0, 0));
        set_balance(&mut v, 5_000_000_000);
        assert_eq!((balance(&v), balance_word(&v)), (5_000_000_000, i32::MAX));
        adjust(&mut v, i64::from(u32::MAX));
        adjust(&mut v, i64::MAX);
        assert_eq!(adjustment(&v), i64::MAX);
        adjust(&mut v, i64::MIN);
        assert_eq!(adjustment(&v), -1);
        clear_adjustment(&mut v);
        assert_eq!(adjustment(&v), 0);
        v.set_int(USER_BANK, 7);
        assert_eq!(balance(&v), 7);
        assert_eq!(word(i64::MIN), i32::MIN);
    }
}
