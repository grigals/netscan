//! The device search: plain words keep matching rows, words starting with - drop them.

/// A search typed into the box, split into what to look for and what to leave out.
#[derive(Debug, Default, PartialEq)]
pub struct Query {
    /// The words without a leading -, kept together as one phrase so that
    /// "living room" still finds only "living room".
    want: String,
    /// Each word after a -, such as "uniview" from "-uniview".
    not: Vec<String>,
}

impl Query {
    pub fn parse(text: &str) -> Self {
        let mut want = Vec::new();
        let mut not = Vec::new();
        for word in text.split_whitespace() {
            match word.strip_prefix('-') {
                Some(rest) if !rest.is_empty() => not.push(rest.to_lowercase()),
                // A lone - is still being typed: it neither keeps nor drops anything.
                Some(_) => {}
                None => want.push(word.to_lowercase()),
            }
        }
        Self {
            want: want.join(" "),
            not,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.want.is_empty() && self.not.is_empty()
    }

    /// True when some cell holds the phrase and no cell holds a left-out word.
    pub fn matches(&self, cells: &[String]) -> bool {
        let lower: Vec<String> = cells.iter().map(|c| c.to_lowercase()).collect();
        let has = |w: &str| lower.iter().any(|c| c.contains(w));
        (self.want.is_empty() || has(&self.want)) && !self.not.iter().any(|w| has(w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_minus_word_drops_rows_that_contain_it() {
        let q = Query::parse("-uniview");
        assert!(!q.matches(&cells(&["Camera", "Uniview Technologies"])));
        assert!(q.matches(&cells(&["Printer", "HP"])));
    }

    #[test]
    fn plain_words_and_minus_words_work_together() {
        let q = Query::parse("camera -uniview");
        assert!(q.matches(&cells(&["Camera", "Hikvision"])));
        assert!(!q.matches(&cells(&["Camera", "Uniview"])));
        assert!(!q.matches(&cells(&["Printer", "HP"])));
    }

    #[test]
    fn plain_words_stay_one_phrase() {
        let q = Query::parse("living room");
        assert!(q.matches(&cells(&["Living room TV"])));
        assert!(!q.matches(&cells(&["Living", "Room"])));
    }

    #[test]
    fn several_minus_words_each_drop_rows() {
        let q = Query::parse("-hp -uniview");
        assert!(!q.matches(&cells(&["HP"])));
        assert!(!q.matches(&cells(&["Uniview"])));
        assert!(q.matches(&cells(&["Apple"])));
    }

    #[test]
    fn a_lone_minus_changes_nothing() {
        assert!(Query::parse(" - ").is_empty());
        assert!(Query::parse("tv -").matches(&cells(&["TV"])));
    }

    #[test]
    fn a_minus_inside_a_word_is_searched_for() {
        let q = Query::parse("wi-fi");
        assert!(q.matches(&cells(&["Wi-Fi plug"])));
        assert!(!q.matches(&cells(&["Wifi plug"])));
    }
}
