//! Redacted, paginated history presentation. No additional private data.
use sharecraft::state::HistoryEntry;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    All,
    Sent,
    Received,
}
impl Direction {
    pub const ALL: [Self; 3] = [Self::All, Self::Sent, Self::Received];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All directions",
            Self::Sent => "Sent",
            Self::Received => "Received",
        }
    }
    fn matches(self, e: &HistoryEntry) -> bool {
        match self {
            Self::All => true,
            Self::Sent => e.outgoing,
            Self::Received => !e.outgoing,
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Outcome {
    #[default]
    All,
    Completed,
    Failed,
    Cancelled,
    Declined,
}
impl Outcome {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Completed,
        Self::Failed,
        Self::Cancelled,
        Self::Declined,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All results",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
            Self::Declined => "Declined",
        }
    }
    fn matches(self, e: &HistoryEntry) -> bool {
        match self {
            Self::All => true,
            Self::Completed => e.outcome == "completed",
            Self::Failed => e.outcome == "failed",
            Self::Cancelled => e.outcome == "cancelled",
            Self::Declined => e.outcome == "declined",
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    All,
    Day,
    Week,
    Month,
}
impl Period {
    pub const ALL: [Self; 4] = [Self::All, Self::Day, Self::Week, Self::Month];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All time",
            Self::Day => "24 hours",
            Self::Week => "7 days",
            Self::Month => "30 days",
        }
    }
    fn includes(self, timestamp: u64, now: u64) -> bool {
        let days = match self {
            Self::All => return true,
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 30,
        };
        timestamp <= now && now - timestamp <= days * 86400
    }
}
pub fn summary(entries: &[HistoryEntry]) -> String {
    let mut bytes = [0u64; 2];
    let mut count = 0;
    for e in entries.iter().filter(|e| e.outcome == "completed") {
        count += 1;
        let i = usize::from(e.outgoing);
        bytes[i] = bytes[i].saturating_add(e.done);
    }
    format!(
        "{count} of {} completed · {} sent · {} received",
        entries.len(),
        super::rates::bytes(bytes[1]),
        super::rates::bytes(bytes[0])
    )
}
const PAGE_SIZE: usize = 12;
#[derive(Default)]
pub struct View {
    pub oldest_first: bool,
    pub period: Period,
    pub remove: Option<HistoryEntry>,
    pub direction: Direction,
    pub outcome: Outcome,
    pub page: usize,
    pub confirm_clear: bool,
}
impl View {
    pub fn filtered(&self, entries: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut matching: Vec<_> = entries
            .into_iter()
            .filter(|e| {
                self.period.includes(e.timestamp, now)
                    && self.direction.matches(e)
                    && self.outcome.matches(e)
            })
            .collect();
        if !self.oldest_first { matching.reverse(); }
        matching
    }
    pub fn range(&self, count: usize) -> (usize, usize, std::ops::Range<usize>) {
        let pages = count.div_ceil(PAGE_SIZE).max(1);
        let page = self.page.min(pages - 1);
        (
            page,
            pages,
            page * PAGE_SIZE..((page + 1) * PAGE_SIZE).min(count),
        )
    }
    pub fn export(&self, entries: Vec<HistoryEntry>) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&self.filtered(entries))
    }
}
// Gregorian civil date from Unix days; bounded to dates through year 9999.
pub fn timestamp(seconds: u64) -> String {
    if seconds > 253402300799 {
        return format!("Unix time {seconds}");
    }
    let z = (seconds / 86400) as i64 + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    let time = seconds % 86400;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_and_clamped_pages() {
        let make = |outgoing, outcome: &str| HistoryEntry {
            session_id: Some(42),
            timestamp: 0,
            outgoing,
            outcome: outcome.into(),
            done: 0,
            total: 1,
        };
        let mut v = View {
            direction: Direction::Sent,
            outcome: Outcome::Failed,
            page: 99,
            ..Default::default()
        };
        let entries = vec![
            make(false, "failed"),
            make(true, "completed"),
            make(true, "failed"),
        ];
        let mut order=View::default();
        assert!(order.filtered(entries.clone())[0].outgoing);
        order.oldest_first=true;
        assert!(!order.filtered(entries.clone())[0].outgoing);
        assert_eq!(v.filtered(entries.clone()).len(), 1);
        assert_eq!(v.range(1), (0, 1, 0..1));
        assert!(
            v.export(entries)
                .unwrap()
                .contains("\"outcome\": \"failed\"")
        );
        assert!(
            !v.export(vec![make(true, "failed")])
                .unwrap()
                .contains("session_id")
        );
        assert!(Period::Day.includes(0, 86400));
        assert!(!Period::Day.includes(0, 86401));
        assert!(!Period::Week.includes(20, 10));
        v.page = 1;
        assert_eq!(v.range(13), (1, 2, 12..13));
        assert_eq!(v.range(0), (0, 1, 0..0));
    }
    #[test]
    fn utc_dates() {
        assert_eq!(timestamp(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(timestamp(951827696), "2000-02-29 12:34:56 UTC");
        assert_eq!(timestamp(253402300799), "9999-12-31 23:59:59 UTC");
    }
}
