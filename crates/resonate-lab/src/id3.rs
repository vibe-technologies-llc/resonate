const HEADER: &[u8; 3] = b"ID3";
const VERSION_FOUR: [u8; 2] = [4, 0];
const UTF_8: u8 = 3;
const FRONT_COVER: u8 = 3;
const PNG_TYPE: &[u8] = b"image/png";
const SEVEN_BITS: u32 = 0x7f;

#[derive(Default)]
pub(crate) struct Tag {
    frames: Vec<u8>,
}

fn sync_safe(size: u32) -> [u8; 4] {
    [
        ((size >> 21) & SEVEN_BITS) as u8,
        ((size >> 14) & SEVEN_BITS) as u8,
        ((size >> 7) & SEVEN_BITS) as u8,
        (size & SEVEN_BITS) as u8,
    ]
}

impl Tag {
    fn frame(&mut self, id: &[u8; 4], content: &[u8]) {
        self.frames.extend_from_slice(id);
        self.frames
            .extend_from_slice(&sync_safe(content.len() as u32));
        self.frames.extend_from_slice(&[0, 0]);
        self.frames.extend_from_slice(content);
    }

    pub(crate) fn text(&mut self, id: &[u8; 4], text: &str) {
        let mut content = vec![UTF_8];

        content.extend_from_slice(text.as_bytes());
        self.frame(id, &content);
    }

    pub(crate) fn lyrics(&mut self, language: &[u8; 3], text: &str) {
        let mut content = vec![UTF_8];

        content.extend_from_slice(language);
        content.push(0);
        content.extend_from_slice(text.as_bytes());
        self.frame(b"USLT", &content);
    }

    pub(crate) fn picture(&mut self, png: &[u8]) {
        let mut content = vec![UTF_8];

        content.extend_from_slice(PNG_TYPE);
        content.push(0);
        content.push(FRONT_COVER);
        content.push(0);
        content.extend_from_slice(png);
        self.frame(b"APIC", &content);
    }

    pub(crate) fn written(self) -> Vec<u8> {
        let mut tag = HEADER.to_vec();

        tag.extend_from_slice(&VERSION_FOUR);
        tag.push(0);
        tag.extend_from_slice(&sync_safe(self.frames.len() as u32));
        tag.extend_from_slice(&self.frames);
        tag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_written_seven_bits_to_a_byte() {
        assert_eq!(sync_safe(0), [0, 0, 0, 0]);
        assert_eq!(sync_safe(0x7f), [0, 0, 0, 0x7f]);
        assert_eq!(sync_safe(0x80), [0, 0, 1, 0]);
        assert_eq!(sync_safe(0x0fff_ffff), [0x7f, 0x7f, 0x7f, 0x7f]);
    }

    #[test]
    fn a_tag_opens_on_its_header_and_counts_what_follows_it() {
        let mut tag = Tag::default();

        tag.text(b"TIT2", "Slow Water");

        let written = tag.written();

        assert!(written.starts_with(b"ID3\x04\x00\x00"));
        assert_eq!(&written[6..10], &sync_safe((written.len() - 10) as u32));
    }
}
