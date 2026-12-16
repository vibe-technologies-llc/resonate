use resonate_library::LookupOp;
use serde::Deserialize;

use crate::{
    Client, Host, Result,
    query::{Params, escape_query},
    shared::on_host,
    wikidata::{self, EntityDoc},
};

const ENTITIES: &str = "/w/api.php";

const SUMMARY: &str = "/api/rest_v1/page/summary/";

const ENGLISH_WIKIPEDIA: &str = "enwiki";

const DISAMBIGUATION: &str = "disambiguation";

const WIKIPEDIA: &str = "wikipedia.org";

const MOBILE: &str = "m";

const A_SITE_OF_WIKIPEDIA: &str = "wiki";

pub(crate) fn pictured(client: &Client, url: &str) -> Result<Option<String>> {
    let Some(page) = page(url) else {
        tracing::debug!(url, "a Wikipedia link that names no article is passed over");
        return Ok(None);
    };
    let asked = Params::new()
        .with("action", "wbgetentities")
        .with("sites", &page.site)
        .with("titles", &page.title)
        .with("props", "claims")
        .with("format", "json")
        .finish();
    let Some(held) = client.json::<EntityDoc>(
        Host::Wikidata,
        LookupOp::Portrait,
        &format!("{ENTITIES}{asked}"),
    )?
    else {
        return Ok(None);
    };

    Ok(wikidata::pictured_among(&held))
}

#[derive(Deserialize)]
struct SummaryDoc {
    #[serde(rename = "type")]
    kind: Option<String>,
    extract: Option<String>,
}

pub(crate) fn summary(client: &Client, url: &str) -> Result<Option<String>> {
    let Some(page) = page(url).filter(|page| page.site == ENGLISH_WIKIPEDIA) else {
        return Ok(None);
    };
    let path = format!("{SUMMARY}{}", escape_query(&page.title.replace(' ', "_")));
    let Some(doc) = client.json::<SummaryDoc>(Host::Wikipedia, LookupOp::Biography, &path)? else {
        return Ok(None);
    };
    Ok(read_summary(&doc))
}

fn read_summary(doc: &SummaryDoc) -> Option<String> {
    if doc.kind.as_deref() == Some(DISAMBIGUATION) {
        return None;
    }
    doc.extract
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Page {
    site: String,
    title: String,
}

pub(crate) fn page(url: &str) -> Option<Page> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let (host, _) = rest.split_once('/')?;
    let path = on_host(&format!("https://{rest}"), WIKIPEDIA)?.to_owned();
    let language = host
        .strip_suffix(WIKIPEDIA)?
        .trim_end_matches('.')
        .split('.')
        .find(|label| *label != MOBILE)?;
    let usable = !language.is_empty()
        && language
            .chars()
            .all(|glyph| glyph.is_ascii_lowercase() || glyph == '-');

    if !usable {
        return None;
    }

    let title = path
        .strip_prefix("wiki/")?
        .split(['?', '#'])
        .next()
        .filter(|title| !title.is_empty())?;

    Some(Page {
        site: format!("{}{A_SITE_OF_WIKIPEDIA}", language.replace('-', "_")),
        title: unescaped(title)?,
    })
}

fn unescaped(title: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(title.len());
    let mut rest = title.as_bytes();

    while let [first, tail @ ..] = rest {
        if *first == b'%' {
            let [high, low, after @ ..] = tail else {
                return None;
            };

            let hex = std::str::from_utf8(&[*high, *low]).ok()?.to_owned();

            bytes.push(u8::from_str_radix(&hex, 16).ok()?);
            rest = after;
        } else {
            bytes.push(*first);
            rest = tail;
        }
    }
    String::from_utf8(bytes)
        .ok()
        .map(|title| title.replace('_', " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_of(site: &str, title: &str) -> Option<Page> {
        Some(Page {
            site: site.to_owned(),
            title: title.to_owned(),
        })
    }

    #[test]
    fn a_wikipedia_link_names_the_article_and_the_wiki_it_is_on() {
        assert_eq!(
            page("https://en.wikipedia.org/wiki/Example_Band"),
            page_of("enwiki", "Example Band")
        );
        assert_eq!(
            page("https://is.wikipedia.org/wiki/Bj%C3%B6rk#Early_life"),
            page_of("iswiki", "Björk")
        );
        assert_eq!(
            page("https://en.m.wikipedia.org/wiki/Slow_Water_(song)"),
            page_of("enwiki", "Slow Water (song)")
        );
        assert_eq!(
            page("https://zh-yue.wikipedia.org/wiki/Beyond"),
            page_of("zh_yuewiki", "Beyond")
        );

        assert_eq!(page("https://en.wikipedia.org/w/index.php?title=X"), None);
        assert_eq!(page("https://en.wikipedia.org/wiki/"), None);
        assert_eq!(page("https://www.wikidata.org/wiki/Q2306"), None);
        assert_eq!(page("https://en.wikipedia.org/wiki/Bad%ZZ"), None);
        assert_eq!(page("not a url"), None);
    }

    #[test]
    fn the_entity_an_article_is_about_names_the_picture_it_carries() {
        let held: EntityDoc =
            serde_json::from_str(include_str!("../tests/fixtures/wikipedia.json"))
                .expect("the captured entity reads back");

        assert_eq!(
            wikidata::pictured_among(&held),
            crate::commons::scaled("Pink Floyd, 1971 (HQ).jpg")
        );
    }

    #[test]
    fn a_wikipedia_summary_reads_its_extract_and_skips_disambiguation_pages() {
        let article: SummaryDoc = serde_json::from_str(
            r#"{"type":"standard","extract":"  Example Band are a synth-pop duo formed in 2018.  "}"#,
        )
        .expect("a summary document");
        let disambiguation: SummaryDoc =
            serde_json::from_str(r#"{"type":"disambiguation","extract":"Example may refer to:"}"#)
                .expect("a disambiguation document");
        let blank: SummaryDoc =
            serde_json::from_str(r#"{"type":"standard","extract":"   "}"#).expect("a blank doc");

        assert_eq!(
            read_summary(&article).as_deref(),
            Some("Example Band are a synth-pop duo formed in 2018.")
        );
        assert_eq!(read_summary(&disambiguation), None);
        assert_eq!(read_summary(&blank), None);
    }
}
