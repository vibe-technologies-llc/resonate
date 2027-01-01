use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    AppleClient, Error, Result,
    model::{ResourceList, SongResource, StationFormat, StationResource},
    shim::Method,
};

const STATION_IDS_BEGIN: &str = "ra.";
const SONGS_ASKED_OF_A_STATION: u32 = 10;
const PAGE_NESTED_AT_MOST: usize = 64;
const SHOWS_LISTED_AT_MOST: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    OfSongs,
    Live,
    Show,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Created {
    results: CreatedStation,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct CreatedStation {
    station: Option<StationResource>,
}

pub fn is_a_station(id: &str) -> bool {
    id.starts_with(STATION_IDS_BEGIN)
}

fn stations_within(page: &Value, depth: usize, found: &mut Vec<StationResource>) {
    if depth > PAGE_NESTED_AT_MOST {
        return;
    }
    match page {
        Value::Object(fields) => {
            if fields.get("type").and_then(Value::as_str) == Some("stations") {
                found.extend(StationResource::deserialize(page).ok());
                return;
            }

            for field in fields.values() {
                stations_within(field, depth + 1, found);
            }
        }

        Value::Array(items) => {
            for item in items {
                stations_within(item, depth + 1, found);
            }
        }

        _ => {}
    }
}

pub fn kind_of(station: &StationResource) -> Kind {
    match (station.format(), station.attributes.is_live) {
        (StationFormat::Tracks, _) => Kind::OfSongs,
        (_, true) => Kind::Live,
        (_, false) => Kind::Show,
    }
}

pub fn stations_on(page: &Value) -> Vec<StationResource> {
    let mut stations = Vec::new();
    let mut known = HashSet::new();

    stations_within(page, 0, &mut stations);
    stations.retain(|station| station.is_playable() && known.insert(station.id.clone()));
    stations.sort_by_key(kind_of);

    let shows_begin = stations.partition_point(|station| kind_of(station) < Kind::Show);

    stations.truncate(shows_begin + SHOWS_LISTED_AT_MOST);
    stations
}

impl AppleClient {
    pub fn station(&self, id: &str) -> Result<StationResource> {
        let storefront = self.storefront();
        let mut list: ResourceList<StationResource> = self.request(
            Method::GET,
            &format!("/v1/catalog/{storefront}/stations/{id}"),
            &[("l", self.language())],
            true,
            None,
        )?;
        list.data
            .pop()
            .ok_or_else(|| Error::NoRendition(id.to_string()))
    }

    pub fn own_stations(&self) -> Result<Vec<StationResource>> {
        let storefront = self.storefront();
        let list: ResourceList<StationResource> = self.request(
            Method::GET,
            &format!("/v1/catalog/{storefront}/stations"),
            &[
                ("filter[identity]", "personal".to_string()),
                ("l", self.language()),
            ],
            true,
            None,
        )?;
        Ok(list.data)
    }

    pub fn radio_page(&self) -> Result<Vec<StationResource>> {
        let storefront = self.storefront();
        let page: Value = self.request(
            Method::GET,
            &format!("/v1/editorial/{storefront}/groupings"),
            &[
                ("name", "radio".to_string()),
                ("platform", "web".to_string()),
                ("l", self.language()),
            ],
            true,
            None,
        )?;
        Ok(stations_on(&page))
    }

    pub fn next_songs_of(&self, station: &str) -> Result<Vec<SongResource>> {
        let list: ResourceList<SongResource> = self.request(
            Method::POST,
            &format!("/v1/me/stations/next-tracks/{station}"),
            &[
                ("limit", SONGS_ASKED_OF_A_STATION.to_string()),
                ("l", self.language()),
            ],
            true,
            None,
        )?;
        Ok(list.data)
    }

    pub fn station_from_a_song(&self, song: &str) -> Result<StationResource> {
        let created: Created = self.request(
            Method::POST,
            "/v1/me/stations/continuous",
            &[("l", self.language())],
            true,
            Some(json!({ "data": [{ "id": song, "type": "songs" }] })),
        )?;
        created
            .results
            .station
            .ok_or_else(|| Error::NoRendition(song.to_string()))
    }

    pub fn station_of_an_artist(&self, artist: &str) -> Result<StationResource> {
        self.station(&format!("{STATION_IDS_BEGIN}{artist}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_station(id: &str, format: &str, live: bool, sent_by_apple: bool) -> Value {
        json!({
            "id": id,
            "type": "stations",
            "attributes": {
                "name": id,
                "isLive": live,
                "playParams": { "format": format, "hasDrm": sent_by_apple }
            }
        })
    }

    #[test]
    fn a_page_lists_each_station_once_with_those_of_songs_first_and_shows_last() {
        let page = json!({ "data": [{ "relationships": { "children": { "data": [
            a_station("ra.show", "stream", false, true),
            a_station("ra.live", "stream", true, true),
            a_station("ra.elsewhere", "stream", true, false),
            a_station("ra.pop", "tracks", false, false),
            a_station("ra.live", "stream", true, true),
            a_station("ra.video", "somethingNew", false, true),
        ] } } }] });

        let stations = stations_on(&page);
        let ids: Vec<&str> = stations.iter().map(|station| station.id.as_str()).collect();

        assert_eq!(ids, ["ra.pop", "ra.live", "ra.show"]);
    }

    #[test]
    fn songs_whose_next_page_is_an_object_are_still_read() {
        let list: ResourceList<SongResource> = serde_json::from_value(json!({
            "data": [{ "id": "1", "attributes": { "name": "One" } }],
            "next": { "href": "/v1/me/stations/next-tracks/ra.1" }
        }))
        .expect("a list");

        assert_eq!(list.data.len(), 1);
        assert_eq!(list.next, None);
    }
}
