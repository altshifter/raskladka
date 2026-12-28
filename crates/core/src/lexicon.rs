//! Words added to the built-in dictionary at run time.

use crate::model::Lang;

/// Inflected forms worth knowing when only the base form is given. Some do
/// not exist; that is harmless, nobody types them.
pub fn forms(word: &str) -> Vec<String> {
    let c: Vec<char> = word.chars().collect();
    if c.len() < 4 || !c.iter().all(|c| Lang::Ru.code(*c).is_some()) {
        return vec![];
    }
    let cut = |n: usize| c[..c.len() - n].iter().collect::<String>();
    let with = |stem: String, ends: &str| ends.split(' ').map(|e| format!("{stem}{e}")).collect::<Vec<_>>();
    let i_after = |stem: &str| if stem.ends_with(['г', 'к', 'х', 'ж', 'ш', 'ч', 'щ']) { "и" } else { "ы" };
    let past = |n: usize| with(cut(n), "л ла ло ли");
    let mut v = if word.ends_with("нуть") {
        [past(2), with(cut(3), "у ет ёт ешь ем ут и ите")].concat()
    } else if word.ends_with("ить") {
        [past(2), with(cut(3), "ю у ит ишь им ите ят и")].concat()
    } else if ["ать", "ять", "еть"].iter().any(|e| word.ends_with(e)) {
        [past(2), with(cut(2), "ю ет ешь ем ете ют й йте")].concat()
    } else if word.ends_with("ться") || word.ends_with("тись") {
        vec![]
    } else if ["ый", "ий", "ой"].iter().any(|e| word.ends_with(e)) {
        with(cut(2), "ая ое ые ого ому ым ых ую ой ом о")
    } else {
        match c[c.len() - 1] {
            'а' => [with(cut(1), "е у ой ам ами ах"), vec![format!("{}{}", cut(1), i_after(&cut(1)))]].concat(),
            'я' => with(cut(1), "и е ю ей ям ями ях"),
            'й' => with(cut(1), "я ю ем е и ев ям ями ях"),
            'ь' => with(cut(1), "я ю ем е и ей ям ями ях"),
            'о' | 'у' | 'е' | 'и' | 'ы' | 'ю' | 'э' | 'ё' => vec![],
            _ => [with(word.into(), "а у ом е ов ам ами ах"), vec![format!("{word}{}", i_after(word))]].concat(),
        }
    };
    v.retain(|f| f != word);
    v
}

/// First word of every usable line, lower case. `#` starts a comment.
pub fn parse(text: &str) -> impl Iterator<Item = (Lang, String)> + '_ {
    text.trim_start_matches('\u{feff}').lines().filter_map(|line| {
        let word = line.split('#').next()?.split([' ', '\t', ',', ';']).find(|w| !w.is_empty())?.to_lowercase();
        let n = word.chars().count();
        let lang = [Lang::Ru, Lang::En].into_iter().find(|l| l.encode(&word).is_some())?;
        (2..=30).contains(&n).then_some((lang, word))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inflects() {
        let has = |w: &str, f: &str| assert!(forms(w).iter().any(|x| x == f), "{w} -> {f}: {:?}", forms(w));
        has("могнуть", "могнул");
        has("могнуть", "могнет");
        has("воздухан", "воздуханы");
        has("лоутаб", "лоутабе");
        has("скуф", "скуфа");
        has("газлайтить", "газлайтит");
        has("вайбкодить", "вайбкодил");
        has("кринжовый", "кринжово");
        has("катка", "катки");
        assert!(forms("имхо").is_empty() && forms("лол").is_empty());
    }

    #[test]
    fn parses_lists() {
        let v: Vec<_> = parse("# мои слова\nВоздухан\n  делулу, 5\nfoo bar\nдва_слова\n\nя\n").map(|x| x.1).collect();
        assert_eq!(v, ["воздухан", "делулу", "foo"]);
    }
}
