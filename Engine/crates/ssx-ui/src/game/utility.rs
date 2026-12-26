use super::loc::Localization;
use crate::avm1::Ctx;
use crate::avm1::value::Value;

// PORT(choice): a request is answered with at most MAX_STEPS steps, a call for at most MAX_REQUESTS requests and
// MAX_CALL_STEPS steps together (a request is a movie's, and a mod's movie is hostile). The disc's only caller, the
// exploreresults view's `_AnimGetCurrencyCountData`, asks per run for the bank (25 steps, 40 with the leaderboard), the
// goal (an increment of 5 below 400 credits, so at most 80 steps, else 80) and each bonus line (48), at most 6 bonus
// lines (`hud::results::bonus_lines`: first run or repeat, 3 track bonuses, the geotags, the rival): 8 requests and 408
// steps. The console bounds none of them: 0x825B8E48 takes the static length or the increment's count saturated to a
// word (an increment of 0: 0x7FFFFFFF) and appends a string per step (0x825B8F64…0x825B8F9C, 0x82F93E10), and
// 0x825B8FF8 answers every element of the array.
pub const MAX_STEPS: i32 = 1024;
pub const MAX_REQUESTS: usize = 64;
pub const MAX_CALL_STEPS: u32 = 4096;

fn plan(start: i64, end: i64, static_length: bool, length: i32) -> (i32, f32) {
    let range = end.saturating_sub(start) as f32;
    if static_length { (length, range / length as f32) } else { ((range / length as f32).ceil() as i32, length as f32) }
}

pub fn steps_of(start: i64, end: i64, static_length: bool, length: i32) -> Option<u32> {
    let (steps, _) = plan(start, end, static_length, length);
    (steps <= MAX_STEPS).then(|| steps.max(1).unsigned_abs())
}

// PORT(choice): the values are 64-bit (the bank's count starts at the whole balance, `RESULT_MoneyPrevious`; the
// balance has no cap) and the range their saturating difference; a count within the word's range keeps the console's
// single-precision sums truncated to a word, one past it sums in double precision (single precision's step at 2³¹ is
// 256 credits, which would hold the count still) truncated to 64 bits. The console's values and its `subf` range
// (0x825B8ED8) are words, its balance within 0 … 0x7FFFFFFF. The step count stays the console's word.
pub fn count_steps(start: i64, end: i64, static_length: bool, length: i32) -> Option<Vec<i64>> {
    let steps = steps_of(start, end, static_length, length)?;
    let (_, inc) = plan(start, end, static_length, length);
    let words = i32::try_from(start).is_ok() && i32::try_from(end).is_ok();
    let mut out = Vec::with_capacity(steps as usize + 1);
    out.push(start);
    let (mut single, mut double) = (start as f32, start as f64);
    for _ in 1..steps {
        if words {
            single += inc;
            out.push(i64::from(single as i32));
        } else {
            double += f64::from(inc);
            out.push(double as i64);
        }
    }
    out.push(end);
    Some(out)
}

pub fn count_list(
    loc: &mut Localization,
    start: i64,
    end: i64,
    static_length: bool,
    length: i32,
    symbol: bool,
) -> Option<Vec<String>> {
    Some(count_steps(start, end, static_length, length)?.into_iter().map(|v| loc.currency(v, symbol)).collect())
}

pub fn currency_count_anim_data(cx: &mut Ctx, loc: &mut Localization, requests: &Value) -> Value {
    let n = cx.get_member(requests, "length").map(|v| cx.to_number(&v)).unwrap_or(0.0) as usize;
    if n > MAX_REQUESTS {
        cx.vm.diag.note("currency count", &format!("a call of {n} requests refused (at most {MAX_REQUESTS})"));
        return Value::Object(cx.new_array(Vec::new()));
    }
    let mut left = MAX_CALL_STEPS;
    let mut items = Vec::with_capacity(n);
    for k in 0..n {
        let r = cx.get_member(requests, &k.to_string()).unwrap_or_default();
        let mut num = |name: &str| {
            let v = cx.get_member(&r, name).unwrap_or_default();
            cx.to_number(&v)
        };
        let (start, end, length) = (num("startValue") as i64, num("endValue") as i64, num("lengthOrIncrement") as i32);
        let flag = |cx: &mut Ctx, name: &str| {
            let v = cx.get_member(&r, name).unwrap_or_default();
            cx.to_bool(&v)
        };
        let (static_length, symbol) = (flag(cx, "isStaticLength"), flag(cx, "includeSymbol"));
        let id = cx.get_member(&r, "id").unwrap_or_default();
        let list = match steps_of(start, end, static_length, length) {
            Some(steps) if steps <= left => {
                left -= steps;
                count_list(loc, start, end, static_length, length, symbol).unwrap_or_default()
            }
            steps => {
                let why = match steps {
                    Some(s) => format!("{s} steps past the call's {left} left of {MAX_CALL_STEPS}"),
                    None => format!("more than {MAX_STEPS} steps"),
                };
                cx.vm.diag.note("currency count", &format!("request {k} refused: {why}"));
                Vec::new()
            }
        };
        let list: Vec<Value> = list.iter().map(|s| Value::str(s)).collect();
        let o = Value::Object(cx.new_object());
        let arr = Value::Object(cx.new_array(list));
        let _ = cx.set_member(&o, "countList", arr);
        let _ = cx.set_member(&o, "id", id);
        items.push(o);
    }
    Value::Object(cx.new_array(items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avm1::Vm;
    use crate::display::Player;

    #[test]
    fn steps_of_both_modes() {
        assert_eq!(count_steps(0, 100, true, 4), Some(vec![0, 25, 50, 75, 100]));
        assert_eq!(count_steps(0, 1000, false, 300), Some(vec![0, 300, 600, 900, 1000]));
        assert_eq!(count_steps(5, 5, true, 1), Some(vec![5, 5]));
        assert_eq!(count_steps(0, 10, true, 3), Some(vec![0, 3, 6, 10]));
    }

    #[test]
    fn a_count_past_the_word_moves() {
        let start = i64::from(i32::MAX) + 1;
        assert_eq!(
            count_steps(start, start + 100, true, 4),
            Some(vec![start, start + 25, start + 50, start + 75, start + 100])
        );
        let big = 5_000_000_000_000;
        assert_eq!(
            count_steps(big, big + 1000, false, 300),
            Some(vec![big, big + 300, big + 600, big + 900, big + 1000])
        );
        let all = count_steps(i64::MIN, i64::MAX, true, 2).unwrap();
        assert_eq!((all.len(), all[0], all[2]), (3, i64::MIN, i64::MAX));
        let mut loc = Localization::empty(crate::game::loc::Language::English);
        assert_eq!(count_list(&mut loc, 0, 0, true, 1, false).unwrap(), ["0", "0"]);
    }

    #[test]
    fn a_count_past_the_limit_is_refused() {
        assert_eq!(count_steps(0, 100, false, 0), None);
        assert_eq!(count_steps(0, 100, true, i32::MAX), None);
        assert_eq!(count_steps(i64::MIN, i64::MAX, false, 1), None);
        assert_eq!(count_steps(0, -1_000_000_000, false, -1), None);
        assert_eq!(count_steps(0, 100, true, -5), Some(vec![0, 100]));
        assert_eq!(count_steps(5, 5, false, 0), Some(vec![5, 5]));
        assert_eq!(steps_of(0, 100, true, MAX_STEPS), Some(1024));
        assert_eq!(steps_of(0, 100, true, MAX_STEPS + 1), None);
        assert_eq!(count_steps(0, i64::from(MAX_STEPS), false, 1).map(|v| v.len()), Some(1025));
    }

    struct Call {
        vm: Vm,
        lib: crate::library::Library,
        player: Player,
    }

    impl Call {
        fn new() -> Self {
            Call { vm: Vm::new(), lib: crate::display::tests::empty_lib(), player: Player::new() }
        }

        fn run(&mut self, requests: &[(&str, f64, f64, bool, f64)], length: Option<f64>) -> Vec<(String, Vec<String>)> {
            let mut loc = Localization::empty(crate::game::loc::Language::English);
            let mut cx = self.vm.ctx(&mut self.lib, &mut self.player);
            let mut items = Vec::new();
            for &(id, start, end, fixed, len) in requests {
                let o = Value::Object(cx.new_object());
                for (name, v) in [
                    ("id", Value::str(id)),
                    ("startValue", Value::Number(start)),
                    ("endValue", Value::Number(end)),
                    ("isStaticLength", Value::Bool(fixed)),
                    ("lengthOrIncrement", Value::Number(len)),
                    ("includeSymbol", Value::Bool(false)),
                ] {
                    cx.set_member(&o, name, v).unwrap();
                }
                items.push(o);
            }
            let arr = match length {
                None => Value::Object(cx.new_array(items)),
                Some(n) => {
                    let o = Value::Object(cx.new_object());
                    for (k, item) in items.into_iter().enumerate() {
                        cx.set_member(&o, &k.to_string(), item).unwrap();
                    }
                    cx.set_member(&o, "length", Value::Number(n)).unwrap();
                    o
                }
            };
            let out = currency_count_anim_data(&mut cx, &mut loc, &arr);
            let n = cx.get_member(&out, "length").map(|v| cx.to_number(&v)).unwrap() as usize;
            (0..n)
                .map(|k| {
                    let e = cx.get_member(&out, &k.to_string()).unwrap();
                    let id = cx.get_member(&e, "id").unwrap();
                    let id = cx.to_string(&id).unwrap().to_string();
                    let list = cx.get_member(&e, "countList").unwrap();
                    let len = cx.get_member(&list, "length").map(|v| cx.to_number(&v)).unwrap() as usize;
                    let texts = (0..len)
                        .map(|i| {
                            let v = cx.get_member(&list, &i.to_string()).unwrap();
                            cx.to_string(&v).unwrap().to_string()
                        })
                        .collect();
                    (id, texts)
                })
                .collect()
        }
    }

    #[test]
    fn the_discs_requests_are_answered_and_a_hostile_one_gets_an_empty_list() {
        let mut call = Call::new();
        let mut disc =
            vec![("mBankCountValues", 4500.0, 9000.0, true, 40.0), ("mPrimaryGoalCountValues", 0.0, 399.0, false, 5.0)];
        let bonus: Vec<String> = (0..6).map(|k| format!("mBonusCountValues{k}")).collect();
        for b in &bonus {
            disc.push((b.as_str(), 0.0, 500.0, true, 48.0));
        }
        let out = call.run(&disc, None);
        let lens: Vec<usize> = out.iter().map(|(_, l)| l.len()).collect();
        assert_eq!(lens, [41, 81, 49, 49, 49, 49, 49, 49]);
        assert_eq!((out[1].1[1].as_str(), out[1].1[80].as_str()), ("5", "399"));
        assert_eq!(out[7].0, "mBonusCountValues5");
        let hostile = [
            ("zero", 0.0, 100.0, false, 0.0),
            ("negative", 0.0, 100.0, true, -5.0),
            ("static", 0.0, 100.0, true, f64::from(i32::MAX)),
            ("range", -9.0e18, 9.0e18, false, 1.0),
            ("fine", 0.0, 10.0, true, 2.0),
        ];
        let out = call.run(&hostile, None);
        let got: Vec<(&str, usize)> = out.iter().map(|(id, l)| (id.as_str(), l.len())).collect();
        assert_eq!(got, [("zero", 0), ("negative", 2), ("static", 0), ("range", 0), ("fine", 3)]);
    }

    #[test]
    fn a_call_past_its_limits_is_refused() {
        let mut call = Call::new();
        let many: Vec<(&str, f64, f64, bool, f64)> = (0..=MAX_REQUESTS).map(|_| ("x", 0.0, 1.0, true, 1.0)).collect();
        assert!(call.run(&many, None).is_empty());
        assert_eq!(call.run(&many[..MAX_REQUESTS], None).len(), MAX_REQUESTS);
        assert!(call.run(&many[..1], Some(1.0e9)).is_empty());
        let heavy = [
            ("a", 0.0, 1.0, true, 1000.0),
            ("b", 0.0, 1.0, true, 1000.0),
            ("c", 0.0, 1.0, true, 1000.0),
            ("d", 0.0, 1.0, true, 1000.0),
            ("e", 0.0, 1.0, true, 1000.0),
            ("f", 0.0, 1.0, true, 96.0),
        ];
        let got: Vec<usize> = call.run(&heavy, None).iter().map(|(_, l)| l.len()).collect();
        assert_eq!(got, [1001, 1001, 1001, 1001, 0, 97]);
    }
}
