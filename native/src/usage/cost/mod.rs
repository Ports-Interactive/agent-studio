//! The cost report (docs/USAGE.md, Cost report): what every account and model spent and when, in
//! dollars and in points of each limit.
mod chart;
pub mod choices;
pub mod clock;
pub mod colors;
pub mod facts;
mod heat;
mod lists;
pub mod page;
pub mod period;
pub mod picked;
#[cfg(test)]
mod report_tests;
pub mod rows;
#[cfg(test)]
mod tests;
mod tip;
pub mod view;
pub mod words;
