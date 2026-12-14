#[derive(Debug, Default)]
pub struct FrameStats {
    samples: Vec<f64>,
}

impl FrameStats {
    const MAX_SAMPLES: usize = 18_000;

    pub fn record(&mut self, seconds: f64) {
        if self.samples.len() == Self::MAX_SAMPLES {
            self.samples.drain(..Self::MAX_SAMPLES / 2);
        }
        self.samples.push(seconds);
    }

    pub fn percentile(&self, percentile: f64) -> Option<f64> {
        if self.samples.is_empty() {
            return None;
        }
        let mut sorted = self.samples.clone();
        sorted.sort_by(f64::total_cmp);
        let p = if percentile.is_finite() {
            percentile.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let index = ((p * sorted.len() as f64).ceil().max(1.0) as usize - 1)
            .min(sorted.len() - 1);
        Some(sorted[index])
    }

    pub fn max(&self) -> Option<f64> {
        self.samples.iter().copied().reduce(f64::max)
    }
}

pub fn rss_bytes() -> Option<u64> {
    parse_rss_status(&std::fs::read_to_string("/proc/self/status").ok()?)
}

fn parse_rss_status(status: &str) -> Option<u64> {
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    let kib = line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
    Some(kib * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_percentiles_and_max() {
        let mut stats = FrameStats::default();
        for value in [0.010, 0.020, 0.030, 0.100] {
            stats.record(value);
        }
        assert_eq!(stats.percentile(0.50), Some(0.020));
        assert_eq!(stats.percentile(0.95), Some(0.100));
        assert_eq!(stats.max(), Some(0.100));
    }

    #[test]
    fn parses_linux_rss_status() {
        let status = "Name:	morse-pi1
VmRSS:	   12345 kB
";
        assert_eq!(parse_rss_status(status), Some(12345 * 1024));
    }
}
