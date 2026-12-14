//! UTF-8 catalogs. UI language is also read by the offscreen scopes worker.
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub fn select(n: usize) {
    ACTIVE.store(n.min(3), Ordering::Relaxed);
}
pub fn language() -> usize {
    ACTIVE.load(Ordering::Relaxed)
}
type Table = HashMap<&'static str, [&'static str; 3]>;
fn catalog() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("locale.tsv")
            .lines()
            .filter(|s| !s.is_empty())
            .map(|row| {
                let mut it = row.split('\t');
                let k = it.next().unwrap();
                (
                    k,
                    [it.next().unwrap(), it.next().unwrap(), it.next().unwrap()],
                )
            })
            .collect()
    })
}
pub fn tr(text: &str) -> Cow<'_, str> {
    let n = language();
    if n == 0 || !text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
        return Cow::Borrowed(text);
    }
    let dict = catalog();
    if let Some(row) = dict.get(text) {
        return Cow::Borrowed(row[n - 1]);
    }
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    for (i, ch) in text.char_indices() {
        if !('\u{3400}'..='\u{9fff}').contains(&ch) {
            if start < i {
                let word = &text[start..i];
                out.push_str(dict.get(word).map_or(word, |r| r[n - 1]));
            }
            out.push(ch);
            start = i + ch.len_utf8();
        }
    }
    if start < text.len() {
        let word = &text[start..];
        out.push_str(dict.get(word).map_or(word, |r| r[n - 1]));
    }
    Cow::Owned(out)
}
#[cfg(test)]
mod tests {
    #[test]
    fn valid_catalog() {
        let rows = include_str!("locale.tsv").lines().collect::<Vec<_>>();
        for row in &rows {
            assert_eq!(
                row.split('\t').filter(|x| !x.is_empty()).count(),
                4,
                "{row}"
            );
        }
        assert_eq!(super::catalog().len(), rows.len());
    }
}
