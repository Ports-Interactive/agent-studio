use super::{IndexMap, LimitUse};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitTotal {
    pub account: String,
    pub account_name: String,
    pub window: String,
    pub label: String,
    pub percent: f64,
    pub alone: f64,
    pub windows: usize,
}

impl LimitTotal {
    fn rank(&self) -> u8 {
        if self.window == "five_hour" || self.label == "5-hour" {
            0
        } else if self.window == "seven_day" || self.label == "Weekly" {
            1
        } else {
            2
        }
    }
    pub fn key(&self) -> String {
        format!("{} {}", self.account, self.window)
    }
    pub fn name(&self, multi: bool) -> String {
        let mut s = format!("{} limit used", self.label);
        if multi && !self.account_name.is_empty() {
            s.push_str(" · ");
            s.push_str(&self.account_name);
        }
        s
    }
    pub fn title(&self) -> Option<String> {
        (self.windows > 1).then(|| format!("Across {} windows", self.windows))
    }
    pub fn value(&self) -> String {
        share_label(self.percent)
    }
}

pub fn limit_totals(uses: &[LimitUse]) -> Vec<LimitTotal> {
    let mut accounts = IndexMap::<&str, IndexMap<&str, LimitTotal>>::new();
    for item in uses {
        let total = accounts
            .entry(&item.account)
            .or_default()
            .entry(&item.window)
            .or_insert_with(|| LimitTotal {
                account: item.account.clone(),
                account_name: item.account_name.clone(),
                window: item.window.clone(),
                label: item.label.clone(),
                percent: 0.,
                alone: 0.,
                windows: 0,
            });
        total.percent += item.percent;
        total.alone += item.alone;
        total.windows += 1;
    }
    let mut result = Vec::new();
    for mut limits in accounts.into_values() {
        limits.sort_by(|_, a, _, b| {
            a.rank()
                .cmp(&b.rank())
                .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
        });
        result.extend(limits.into_values());
    }
    result
}

pub fn share_label(percent: f64) -> String {
    if percent < 0.05 {
        return "<0.1%".to_owned();
    }
    format!(
        "≈ {}%",
        crate::cost::decimal(percent, usize::from(percent < 10.), false)
    )
}
