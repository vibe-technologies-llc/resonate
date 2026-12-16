#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaHosts {
    pub scheme: String,
    pub domain: String,
}

impl MediaHosts {
    pub fn new(scheme: &str, domain: &str) -> Self {
        Self {
            scheme: scheme.to_owned(),
            domain: domain.to_owned(),
        }
    }

    pub fn holds(&self, url: &str) -> bool {
        let Some((scheme, rest)) = url.split_once("://") else {
            return false;
        };

        if !scheme.eq_ignore_ascii_case(&self.scheme) {
            return false;
        }

        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();

        if authority.contains(['@', '[', '\\']) {
            return false;
        }

        let host = authority
            .rsplit_once(':')
            .map_or(authority, |(host, _)| host)
            .to_ascii_lowercase();
        let domain = self.domain.to_ascii_lowercase();
        host == domain
            || host
                .strip_suffix(&domain)
                .is_some_and(|below| below.ends_with('.') && below.len() > 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_is_taken_only_from_the_audio_hosts_over_https() {
        let hosts = MediaHosts::new("https", "audio.tidal.com");

        for held in [
            "https://sp-ad-fa.audio.tidal.com/mediatracks/1/0.mp4?token=a",
            "https://sp-ad-cf.audio.tidal.com/mediatracks/1/1.mp4",
            "https://lgf.audio.tidal.com/mediatracks/1.flac",
            "HTTPS://SP-AD-FA.AUDIO.TIDAL.COM/x",
            "https://audio.tidal.com:443/x",
        ] {
            assert!(hosts.holds(held), "{held} was refused");
        }

        for refused in [
            "http://sp-ad-fa.audio.tidal.com/x",
            "https://evil.example/x",
            "https://audio.tidal.com.evil.example/x",
            "https://notaudio.tidal.com/x",
            "https://xaudio.tidal.com/x",
            "https://.audio.tidal.com/x",
            "https://sp-ad-fa.audio.tidal.com@evil.example/x",
            "https://[::1]/x",
            "sp-ad-fa.audio.tidal.com/x",
        ] {
            assert!(!hosts.holds(refused), "{refused} was taken");
        }
    }
}
