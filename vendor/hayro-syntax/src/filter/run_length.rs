use crate::reader::Reader;
use alloc::vec;
use alloc::vec::Vec;

pub(crate) fn decode(data: &[u8]) -> Option<Vec<u8>> {
    let mut reader = Reader::new(data);
    let mut decoded = vec![];

    loop {
        // PEEKEL: the end of the data ends the stream as the end-of-data byte (128) does. Many writers leave that byte out, and the
        // whole picture was thrown away (a scanned page whose picture is so coded drew white; other readers draw it).
        let Some(length) = reader.read_byte() else {
            break;
        };

        match length {
            128 => break,
            0..=127 => {
                // PDFBOX-3990, just abort early if stream is invalid.
                let Some(bytes) = reader.read_bytes(length as usize + 1) else {
                    break;
                };

                decoded.extend(bytes);
            }
            _ => {
                let length = 257 - length as usize;
                // PEEKEL: a run cut off by the end of the data ends the stream too
                let Some(byte) = reader.read_byte() else {
                    break;
                };
                decoded.reserve(length);
                decoded.resize(decoded.len() + length, byte);
            }
        }
    }

    Some(decoded)
}

#[cfg(test)]
mod tests {
    use crate::filter::run_length::decode;

    #[test]
    fn run_length() {
        let input = vec![4, 10, 11, 12, 13, 14, 253, 3, 128];
        assert_eq!(
            decode(&input).unwrap(),
            vec![10, 11, 12, 13, 14, 3, 3, 3, 3]
        );
    }

    #[test]
    fn consecutive_maximum_runs() {
        let output = decode(&[129, 3, 129, 4, 128]).unwrap();
        assert_eq!(output, [[3; 128], [4; 128]].concat());
    }

    // PEEKEL: a stream with no end-of-data byte, and one whose last run is cut off, give what they hold
    #[test]
    fn run_length_without_its_end() {
        assert_eq!(
            decode(&[4, 10, 11, 12, 13, 14, 253, 3]).unwrap(),
            vec![10, 11, 12, 13, 14, 3, 3, 3, 3]
        );
        assert_eq!(decode(&[1, 7, 8, 253]).unwrap(), vec![7, 8]);
    }
}
