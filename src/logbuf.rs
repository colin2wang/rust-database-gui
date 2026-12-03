use std::collections::VecDeque;

use crate::model::{LogLevel, LogLine};

#[derive(Debug)]
pub struct LogBuffer {
    pub lines: VecDeque<LogLine>,
    pub cap: usize,
    pub auto_scroll: bool,
    pub filter: String,
    pub level_min: LogLevel,
}

impl LogBuffer {
    pub fn new(cap: usize) -> Self {
        Self {
            lines: VecDeque::with_capacity(cap),
            cap,
            auto_scroll: true,
            filter: String::new(),
            level_min: LogLevel::Raw,
        }
    }

    pub fn push(&mut self, line: LogLine) {
        if self.cap == 0 {
            return;
        }
        if self.lines.len() >= self.cap {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    /// 返回当前过滤条件下可见行的原始下标。
    pub fn visible(&self) -> Vec<usize> {
        let f = self.filter.trim().to_ascii_lowercase();
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                (f.is_empty() || l.text.to_ascii_lowercase().contains(&f))
                    && level_rank(l.level) >= level_rank(self.level_min)
            })
            .map(|(i, _)| i)
            .collect()
    }
}

fn level_rank(l: LogLevel) -> u8 {
    match l {
        LogLevel::Raw => 0,
        LogLevel::Info | LogLevel::System => 1,
        LogLevel::Warn => 2,
        LogLevel::Error => 3,
    }
}
