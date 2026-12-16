use resonate_core::folded_letters;

const DRAWN_APART_BY: &str = ", ";
const KEPT_APART_BY: &str = "\n";

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ArtistNames(Box<[String]>);

impl ArtistNames {
    pub fn of<S: AsRef<str>>(names: impl IntoIterator<Item = S>) -> Option<Self> {
        let mut kept: Vec<String> = Vec::new();

        for name in names {
            let name = name.as_ref().trim();

            if name.is_empty() || kept.iter().any(|held| held == name) {
                continue;
            }

            kept.push(name.to_owned());
        }
        (!kept.is_empty()).then(|| Self(kept.into_boxed_slice()))
    }

    pub fn one(name: &str) -> Option<Self> {
        Self::of([name])
    }

    pub fn read_kept(kept: &str) -> Option<Self> {
        Self::of(kept.split(KEPT_APART_BY))
    }

    pub fn kept(&self) -> String {
        self.0.join(KEPT_APART_BY)
    }

    pub fn lead(&self) -> &str {
        &self.0[0]
    }

    pub fn names(&self) -> &[String] {
        &self.0
    }

    pub fn joined(&self) -> String {
        self.0.join(DRAWN_APART_BY)
    }

    pub fn names_alike(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .zip(other.0.iter())
                .all(|(one, other)| folded_letters(one) == folded_letters(other))
    }

    pub fn credits(&self, name: &str) -> bool {
        let folded = folded_letters(name);
        folded == folded_letters(&self.joined()) || folded == folded_letters(self.lead())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_names_keeps_each_once_in_order_and_none_blank() {
        let names = ArtistNames::of(["  Ada ", "", "Grace", "Ada", "   "]).expect("two names");

        assert_eq!(names.names(), ["Ada", "Grace"]);
        assert_eq!(names.lead(), "Ada");
        assert_eq!(names.joined(), "Ada, Grace");
    }

    #[test]
    fn a_list_kept_reads_back_as_the_list_and_a_single_name_as_one_artist() {
        let both = ArtistNames::of(["Ada", "Grace"]).expect("two names");

        assert_eq!(ArtistNames::read_kept(&both.kept()), Some(both));
        assert_eq!(
            ArtistNames::read_kept("Ada, Grace"),
            ArtistNames::one("Ada, Grace")
        );
        assert_eq!(ArtistNames::read_kept("  "), None);
    }

    #[test]
    fn a_list_naming_nobody_is_no_list() {
        assert_eq!(ArtistNames::of(["", "  "]), None);
        assert_eq!(ArtistNames::of(Vec::<String>::new()), None);
        assert_eq!(ArtistNames::one(" "), None);
    }

    #[test]
    fn a_list_credits_its_lead_and_its_whole_line_however_spelled() {
        let names = ArtistNames::of(["Ada", "Grace"]).expect("two names");

        assert!(names.credits("ADA"));
        assert!(names.credits("ada, grace"));
        assert!(!names.credits("Grace"));
        assert!(names.names_alike(&ArtistNames::of(["ada", "GRACE"]).expect("two names")));
        assert!(!names.names_alike(&ArtistNames::one("Ada").expect("one name")));
    }
}
