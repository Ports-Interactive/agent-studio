//! The cost report (docs/USAGE.md, Cost report): what every account and model spent and when, in
//! dollars and in points of each limit.
pub mod choices;
pub mod clock;
pub mod colors;
pub mod facts;
pub mod page;
pub mod period;
pub mod picked;
#[cfg(test)]
mod report_tests;
pub mod rows;
#[cfg(test)]
mod tests;
pub mod view;
pub mod words;
