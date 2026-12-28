//! Physical key correspondence between US QWERTY and Russian ЙЦУКЕН (PC).

const EN: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,./~QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<>?@#$^&|";
const RU: &str = "ёйцукенгшщзхъфывапролджэячсмитьбю.ЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,\"№;:?/";

/// The character the same key press yields in the Russian layout.
pub fn en_to_ru(c: char) -> char {
    EN.chars().zip(RU.chars()).find(|p| p.0 == c).map_or(c, |p| p.1)
}

/// The character the same key press yields in the US layout.
pub fn ru_to_en(c: char) -> char {
    EN.chars().zip(RU.chars()).find(|p| p.1 == c).map_or(c, |p| p.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_line_up() {
        assert_eq!(EN.chars().count(), RU.chars().count());
        let s: String = "ghbdtn? xt rfr".chars().map(en_to_ru).collect();
        assert_eq!(s, "привет, че как");
        assert!(EN.chars().all(|c| ru_to_en(en_to_ru(c)) == c));
    }
}
