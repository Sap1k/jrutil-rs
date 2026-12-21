//! `czptt-tracks.csv`: which passenger platform and track a CZPTT track is, per station
//! (jrunify-ext-geodata `rail/`, learned from SŽ station boards by `rail_tracks.py`).
//!
//! Headered, `sr70,name,czptt_track,platform,track,board,calls,share,status,note`; columns are
//! found by name and others are ignored. Values are returned as written, an empty one as
//! `None`. Only `sr70` and `status` are required.

/// One row of `czptt-tracks.csv`.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The station's five-digit SR70 code (the CZPTT primary location code).
    pub sr70: Box<str>,
    /// The CZPTT track (subsidiary code) the row maps; `None` for a stub.
    pub czptt_track: Option<Box<str>>,
    /// The passenger platform the board shows.
    pub platform: Option<Box<str>>,
    /// The passenger track the board shows.
    pub track: Option<Box<str>>,
    pub status: Status,
    /// The 1-based line the row starts on.
    pub line: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The CZPTT track is this platform and track.
    Confident,
    /// A value boards show that no confident CZPTT track covers.
    Stub,
    /// Anything else (`review`, `unclear`, `too_few`): not used.
    Other,
}

#[derive(Debug, thiserror::Error)]
pub enum CzpttTracksError {
    #[error("czptt-tracks.csv: {0}")]
    Csv(#[from] csv::Error),
    #[error("czptt-tracks.csv: no `{0}` column")]
    MissingColumn(&'static str),
    #[error("czptt-tracks.csv line {line}: empty `{column}`")]
    Empty { line: u64, column: &'static str },
}

/// Parses every row of `czptt-tracks.csv` (UTF-8, a leading byte-order mark is ignored).
pub fn parse(csv: &[u8]) -> Result<Vec<Row>, CzpttTracksError> {
    let csv = csv.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(csv);
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(csv);
    let headers = reader.headers()?.clone();
    let column = |name: &'static str| {
        headers
            .iter()
            .position(|header| header == name)
            .ok_or(CzpttTracksError::MissingColumn(name))
    };
    let (sr70, czptt_track, platform, track, status) = (
        column("sr70")?,
        column("czptt_track")?,
        column("platform")?,
        column("track")?,
        column("status")?,
    );
    let mut rows = Vec::new();
    let mut record = csv::StringRecord::new();
    while reader.read_record(&mut record)? {
        let line = record.position().map_or(0, csv::Position::line);
        let text = |index: usize| {
            record
                .get(index)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(Box::from)
        };
        let required = |index: usize, column: &'static str| {
            text(index).ok_or(CzpttTracksError::Empty { line, column })
        };
        rows.push(Row {
            sr70: required(sr70, "sr70")?,
            czptt_track: text(czptt_track),
            platform: text(platform),
            track: text(track),
            status: match &*required(status, "status")? {
                "confident" => Status::Confident,
                "stub" => Status::Stub,
                _ => Status::Other,
            },
            line,
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rows_by_column_name() {
        let csv = "\u{feff}sr70,name,czptt_track,platform,track,board,calls,share,status,note\n\
                   53289,Teplice v Čechách,2,2,3,platform+track,724,0.986,confident,\n\
                   33295,Brno hl.n.,,,2,platform+track,770,,stub,x\n\
                   53414,Kolín,114,5,,platform,247,0.518,review,\n";
        let rows = parse(csv.as_bytes()).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(&*rows[0].sr70, "53289");
        assert_eq!(rows[0].czptt_track.as_deref(), Some("2"));
        assert_eq!(rows[0].platform.as_deref(), Some("2"));
        assert_eq!(rows[0].track.as_deref(), Some("3"));
        assert_eq!(rows[0].status, Status::Confident);
        assert_eq!(rows[1].czptt_track, None);
        assert_eq!(rows[1].platform, None);
        assert_eq!(rows[1].status, Status::Stub);
        assert_eq!(rows[2].status, Status::Other);
        assert_eq!(rows[2].line, 4);
    }

    #[test]
    fn a_missing_column_is_an_error() {
        let error = parse(b"sr70,platform,track,status\n").unwrap_err();
        assert!(matches!(
            error,
            CzpttTracksError::MissingColumn("czptt_track")
        ));
    }
}
