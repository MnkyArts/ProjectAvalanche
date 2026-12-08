use super::remote::{Token, calls, tokens};
use super::{Finding, finding};
use crate::host::game::keys::{BINDABLE, bindable, read_by_the_game};

const KEY_CALLS: &[&str] = &["bindKey", "unbindKey"];

pub(super) fn check(path: &str, source: &str, out: &mut Vec<Finding>) {
    let toks = tokens(source);
    for func in KEY_CALLS {
        for c in calls(&toks, func) {
            let Some(Some(Token::Text(Some(key)))) = c.args.first() else { continue };
            if bindable(key).is_some() {
                continue;
            }
            let why = read_by_the_game(key)
                .unwrap_or_else(|| format!("{key:?} is not a key scripts may bind (one of {})", BINDABLE.join(", ")));
            out.push(finding("error", path, c.line, format!("{func}: {why}: refused when it runs")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_keys_the_scripts_may_not_bind_are_errors_with_their_reason() {
        let src = "bindKey('f2', 'down', f)\nbindKey(\"num_8\", 'down', f)\n-- bindKey('num_5', 'down', f)\n\
                   unbindKey('num_5')\nbindKey(key, 'down', f)\nbindKey('home', 'up', f)\nx.bindKey('num_2')\n\
                   local s = \"bindKey('num_4')\"\nunbindKey 'num_6'\n";
        let mut out = Vec::new();
        check("client/main.luau", src, &mut out);
        let got: Vec<_> = out.iter().map(|f| (f.severity, f.line)).collect();
        assert_eq!(got, [("error", 2), ("error", 6), ("error", 4), ("error", 9)]);
        let text: Vec<String> = out.iter().map(|f| f.message.to_string()).collect();
        assert_eq!(
            text[0],
            "bindKey: \"num_8\" is not a key scripts may bind: the game reads Numpad 8 as the right stick (up) in a \
             ride: refused when it runs"
        );
        assert!(text[1].starts_with("bindKey: \"home\" is not a key scripts may bind (one of f2, f3,"), "{text:?}");
        assert!(text[2].contains("\"num_5\"") && text[2].contains("the right stick's click"), "{text:?}");
        assert!(text[3].starts_with("unbindKey: \"num_6\""), "{text:?}");
    }
}
