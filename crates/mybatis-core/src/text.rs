use std::ops::Range;

/// A source name's byte range, excluding quotes and delimiters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub value: String,
    pub span: Range<usize>,
}

/// Build once per document; conversions do not repeatedly scan the entire file.
pub struct LineMap<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineMap<'a> {
    pub fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(offset, _)| offset + 1));
        Self { text, starts }
    }

    pub fn position(&self, offset: usize) -> Option<(u32, u32)> {
        if !self.text.is_char_boundary(offset) {
            return None;
        }
        let line = self.starts.partition_point(|&start| start <= offset) - 1;
        Some((line as u32, self.text[self.starts[line]..offset].encode_utf16().count() as u32))
    }

    pub fn offset(&self, line: u32, character: u32) -> Option<usize> {
        let start = *self.starts.get(line as usize)?;
        let end = self.starts.get(line as usize + 1).copied().unwrap_or(self.text.len());
        let line_text = self.text[start..end].trim_end_matches(['\r', '\n']);
        let mut units = 0;
        for (offset, ch) in line_text.char_indices() {
            if units == character {
                return Some(start + offset);
            }
            units += ch.len_utf16() as u32;
            if units > character {
                return None;
            }
        }
        (units == character).then_some(start + line_text.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_handles_chinese_emoji_and_crlf() {
        let text = "中文😀x\r\nabc";
        let map = LineMap::new(text);
        assert_eq!(map.position(text.find('x').unwrap()), Some((0, 4)));
        assert_eq!(map.offset(0, 4), text.find('x'));
        assert_eq!(map.offset(0, 3), None);
        assert_eq!(map.offset(0, 6), None);
        assert_eq!(map.position(text.find("abc").unwrap()), Some((1, 0)));
        assert_eq!(map.position(text.len() + 1), None);
    }
}
